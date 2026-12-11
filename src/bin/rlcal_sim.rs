//! Run RLCal script tests (calibration/tests/tests.rlcal) in RocketSim, without
//! the game, to get RocketSim's predictions before a test is recorded: touch
//! ticks, wheel contact with the ball, the jump/flip flags, and the ball's
//! velocity change from each contact.
//!
//! It plays a test as the plugin does: car and ball held at their start
//! positions (no velocity) for the settle, then at "go" the start velocities
//! and `carflags`, and one tick with no input (the go tick, tick 0), then the
//! segments from tick 1. Input goes through the game's quantization and
//! sensitivity (`--sens`), and an air jump press through the dodge
//! substitution, as physcmp does for recordings.
//!
//! Tick N here is the Nth scripted tick. In the recording, the state after
//! tick N is the phys.csv row N+1 after the go row (physcmp's first row is
//! after tick 0), and a touch during tick N shows as `hit_n`/`touch_n` there.
//!
//! Per test it prints:
//! - `hitbox`: ticks with a car-ball contact of the car's body
//!   (`ball_hit_info`), and the ticks the extra hit impulse was added;
//! - `wheels on ball`: ticks a wheel's suspension ray hit the ball (game
//!   wheel names FL FR BL BR), with the number of wheels;
//! - `flags`: ticks jumped / double_jumped_or_dodged / has_flip / flipping
//!   turn on (+) and off (-), as physcmp's `flags:` line;
//! - `reset`: ticks a car in the air (no wheel on the world) has its flip
//!   restored;
//! - `air jump`: what each jump press in the air did;
//! - `ball dv`: the ball's velocity change on each contact tick, minus
//!   gravity and drag (uu/s), and its spin change (rad/s);
//! - the ball's state at the end.
//!
//! `cargo run --release --bin rlcal_sim -- [--file F] [--ticks] [--sens S A D] <test|prefix*>...`
//! (`--sens`: steering and air sensitivity and dodge deadzone, default
//! 1.35 1.35 0.40, the user's settings; a test's `input` line overrides them.)

use rl_trainer::input::{DodgeInput, TickInput, quantize, rl_dodge_controls};
use rl_trainer::rlcal::{ScriptBody, ScriptSeg, ScriptTest, axes_from_rot_deg, parse_script};
use rocketsim_rs::{
    math::{RotMat, Vec3},
    sim::{Arena, BallState, CarConfig, CarControls, CarState, Team},
};
use std::fmt::Write as _;

const MESH_DIR: &str = "collision_meshes";
const DT: f32 = 1.0 / 120.0;
const GRAVITY_Z: f32 = -650.0;
const BALL_DRAG: f32 = 0.03;
/// Game wheel names for RocketSim's wheel order (0 front right, 1 front
/// left, 2 back right, 3 back left; the game's order swaps left and right).
const WHEEL_NAMES: [&str; 4] = ["FR", "FL", "BR", "BL"];

#[derive(Clone, Copy)]
struct Settings {
    steer_sens: f32,
    air_sens: f32,
    dodge_deadzone: f32,
}

fn v(a: [f32; 3]) -> Vec3 {
    Vec3::new(a[0], a[1], a[2])
}
fn arr(a: Vec3) -> [f32; 3] {
    [a.x, a.y, a.z]
}
fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn norm(a: [f32; 3]) -> f32 {
    dot(a, a).sqrt()
}

fn rot_mat(rot: [f32; 3]) -> RotMat {
    let [f, r, u] = axes_from_rot_deg(rot);
    RotMat { forward: v(f), right: v(r), up: v(u) }
}

/// One simulated tick.
struct Tick {
    car0: CarState,
    car1: CarState,
    ball0: BallState,
    ball1: BallState,
    controls: CarControls,
    jump_pressed: bool,
    /// Suspension rays (RocketSim order) that hit the ball this tick
    /// (`CarState::wheels_on_ball`, vendor/PATCHES.md #55).
    wheel_ball: [bool; 4],
    hit: bool,
    extra: bool,
    car2_hit: bool,
    car2_extra: bool,
}

struct Run {
    ticks: Vec<Tick>,
}

/// How far the ball's surface is from the car's hitbox (uu, 0 inside), from
/// the state at the start of the tick. Since vendor/PATCHES.md #55 a wheel on
/// the ball also sets `ball_hit_info`, so on a tick with wheels on the ball a
/// body hit is told apart by this gap: RocketSim's car-ball contacts form
/// within 1.905 uu of the box (#31).
fn hitbox_gap(cfg: &CarConfig, car0: &CarState, ball0: &BallState, radius: f32) -> f32 {
    let d = sub(arr(ball0.pos), arr(car0.pos));
    let axes = [arr(car0.rot_mat.forward), arr(car0.rot_mat.right), arr(car0.rot_mat.up)];
    let (half, off) = (arr(cfg.hitbox_size), arr(cfg.hitbox_pos_offset));
    let out: f32 = (0..3)
        .map(|k| {
            let local = dot(d, axes[k]) - off[k];
            (local.abs() - half[k] / 2.0).max(0.0).powi(2)
        })
        .sum();
    (out.sqrt() - radius).max(0.0)
}

/// Contact within this gap counts as a body hit (#31's 1.905 uu).
const HITBOX_GAP_MAX: f32 = 1.95;

fn controls(seg: &ScriptSeg, s: Settings, car: &CarState, ball: &BallState, prev_jump: bool) -> CarControls {
    let sens = |x: f32, k: f32| (quantize(x) * k).clamp(-1.0, 1.0);
    let mut steer = seg.steer;
    let target = if seg.aim_ball { Some(arr(ball.pos)) } else { seg.aim };
    if let Some(t) = target {
        // The plugin's aim: the angle to the point in the car's own frame.
        let d = sub(t, arr(car.pos));
        let angle = dot(d, arr(car.rot_mat.right)).atan2(dot(d, arr(car.rot_mat.forward)));
        steer = (angle * seg.aim_gain).clamp(-1.0, 1.0);
    }
    let input = TickInput {
        controls: CarControls {
            throttle: quantize(seg.throttle),
            steer: sens(steer, s.steer_sens),
            pitch: sens(seg.pitch, s.air_sens),
            yaw: sens(seg.yaw, s.air_sens),
            roll: sens(seg.roll, s.air_sens),
            jump: seg.jump,
            boost: seg.boost,
            handbrake: seg.handbrake,
        },
        // The plugin's dodge stick: forward = -pitch, strafe = yaw.
        dodge: DodgeInput { forward: quantize(-seg.pitch), right: quantize(seg.yaw), roll: quantize(seg.roll) },
    };
    rl_dodge_controls(&input, prev_jump, car.is_on_ground, car.is_flipping, s.dodge_deadzone)
}

fn place_car(arena: &mut rocketsim_rs::cxx::UniquePtr<Arena>, id: u32, b: &ScriptBody, with_vel: bool) {
    let mut st = arena.pin_mut().get_car(id);
    st.pos = v(b.pos);
    st.rot_mat = rot_mat(b.rot);
    st.vel = v(if with_vel { b.vel } else { [0.0; 3] });
    st.ang_vel = v(if with_vel { b.angvel } else { [0.0; 3] });
    arena.pin_mut().set_car(id, st).unwrap();
}

fn place_ball(arena: &mut rocketsim_rs::cxx::UniquePtr<Arena>, b: &ScriptBody, with_vel: bool) {
    let mut st = arena.pin_mut().get_ball();
    st.pos = v(b.pos);
    st.vel = v(if with_vel { b.vel } else { [0.0; 3] });
    st.ang_vel = v(if with_vel { b.angvel } else { [0.0; 3] });
    arena.pin_mut().set_ball(st);
}

fn set_boost(arena: &mut rocketsim_rs::cxx::UniquePtr<Arena>, id: u32, amount: f32) {
    let mut st = arena.pin_mut().get_car(id);
    st.boost = amount;
    arena.pin_mut().set_car(id, st).unwrap();
}

fn simulate(t: &ScriptTest, base: Settings) -> Run {
    let mut s = base;
    for (k, val) in &t.input {
        match k.as_str() {
            "steering_sensitivity" => s.steer_sens = *val,
            "air_sensitivity" => s.air_sens = *val,
            "dodge_threshold" => s.dodge_deadzone = *val,
            _ => {}
        }
    }
    let mut arena = Arena::default_standard();
    let mut cfg = *CarConfig::octane();
    cfg.dodge_deadzone = s.dodge_deadzone;
    let car = arena.pin_mut().add_car(Team::Blue, &cfg);
    let car2 = t.car2.map(|_| arena.pin_mut().add_car(Team::Orange, CarConfig::octane()));
    let c2_controls = CarControls {
        throttle: quantize(t.car2_input.throttle),
        steer: quantize(t.car2_input.steer),
        boost: t.car2_input.boost,
        handbrake: t.car2_input.handbrake,
        ..Default::default()
    };
    let start_boost = t.boost.unwrap_or(100.0);

    // Settle: held still every tick, no input.
    for _ in 0..(t.settle * 120.0).round() as u32 {
        place_car(&mut arena, car, &t.car, false);
        set_boost(&mut arena, car, start_boost);
        place_ball(&mut arena, &t.ball, false);
        if let (Some(id), Some(b)) = (car2, &t.car2) {
            place_car(&mut arena, id, b, false);
        }
        arena.pin_mut().set_car_controls(car, CarControls::default()).unwrap();
        if let Some(id) = car2 {
            arena.pin_mut().set_car_controls(id, CarControls::default()).unwrap();
        }
        arena.pin_mut().step(1);
    }

    // Go: velocities and flags, then the go tick with no input.
    place_car(&mut arena, car, &t.car, true);
    place_ball(&mut arena, &t.ball, true);
    if let (Some(id), Some(b)) = (car2, &t.car2) {
        place_car(&mut arena, id, b, true);
    }
    {
        let mut st = arena.pin_mut().get_car(car);
        st.boost = start_boost;
        if t.flag_jumped {
            st.has_jumped = true;
        }
        if t.flag_double_jumped {
            st.has_double_jumped = true;
        }
        arena.pin_mut().set_car(car, st).unwrap();
    }

    let idle = ScriptSeg::default();
    let mut plan: Vec<(&ScriptSeg, bool)> = vec![(&idle, false)];
    for seg in &t.segments {
        for i in 0..seg.tick_count() {
            plan.push((seg, i == 0));
        }
    }
    let ball_radius = arena.get_ball_radius();
    let mut prev_jump = false;
    let mut ticks = Vec::with_capacity(plan.len());
    for (seg, first) in plan {
        if first && let Some(b) = seg.setboost {
            set_boost(&mut arena, car, b);
        }
        if t.boost.is_none() {
            set_boost(&mut arena, car, 100.0);
        }
        if let Some(id) = car2 {
            set_boost(&mut arena, id, 100.0);
            arena.pin_mut().set_car_controls(id, c2_controls).unwrap();
        }
        let car0 = arena.pin_mut().get_car(car);
        let ball0 = arena.pin_mut().get_ball();
        let c2_0 = car2.map(|id| arena.pin_mut().get_car(id));
        let c = if seg.manual { CarControls::default() } else { controls(seg, s, &car0, &ball0, prev_jump) };
        let jump_pressed = c.jump && !prev_jump;
        prev_jump = c.jump;
        arena.pin_mut().set_car_controls(car, c).unwrap();
        arena.pin_mut().step(1);
        let car1 = arena.pin_mut().get_car(car);
        let ball1 = arena.pin_mut().get_ball();
        let changed = |a: &CarState, b: &CarState| {
            (
                b.ball_hit_info.is_valid
                    && (!a.ball_hit_info.is_valid || a.ball_hit_info.tick_count_when_hit != b.ball_hit_info.tick_count_when_hit),
                // A wheel touch (#55) validates ball_hit_info without an extra
                // impulse, so compare the impulse's tick even on the first touch.
                b.ball_hit_info.is_valid
                    && a.ball_hit_info.tick_count_when_extra_impulse_applied
                        != b.ball_hit_info.tick_count_when_extra_impulse_applied,
            )
        };
        let (touch, extra) = changed(&car0, &car1);
        // A touch is a body hit unless the wheels on the ball explain it.
        let wheel_ball = car1.wheels_on_ball;
        let hit = touch
            && (extra || !wheel_ball.iter().any(|w| *w) || hitbox_gap(&cfg, &car0, &ball0, ball_radius) < HITBOX_GAP_MAX);
        let (car2_hit, car2_extra) = match (car2, c2_0) {
            (Some(id), Some(a)) => {
                let b = arena.pin_mut().get_car(id);
                let (t, e) = changed(&a, &b);
                let on_ball = b.wheels_on_ball.iter().any(|w| *w);
                (t && (e || !on_ball || hitbox_gap(CarConfig::octane(), &a, &ball0, ball_radius) < HITBOX_GAP_MAX), e)
            }
            _ => (false, false),
        };
        ticks.push(Tick { car0, car1, ball0, ball1, controls: c, jump_pressed, wheel_ball, hit, extra, car2_hit, car2_extra });
    }
    Run { ticks }
}

/// "a-b" ranges of consecutive ticks, and "a-b/2" for every other tick (3 or
/// more, the extra impulse's cadence in continuous contact).
fn ranges(ticks: &[usize]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < ticks.len() {
        let step = if i + 1 < ticks.len() { ticks[i + 1] - ticks[i] } else { 1 };
        let mut j = i;
        if step <= 2 {
            while j + 1 < ticks.len() && ticks[j + 1] == ticks[j] + step {
                j += 1;
            }
        }
        if step == 2 && j - i < 2 {
            j = i;
        }
        out.push(match (j - i, step) {
            (0, _) => format!("{}", ticks[i]),
            (_, 1) => format!("{}-{}", ticks[i], ticks[j]),
            _ => format!("{}-{}/2", ticks[i], ticks[j]),
        });
        i = j + 1;
    }
    if out.is_empty() { "none".into() } else { out.join(" ") }
}

fn has_flip(s: &CarState) -> bool {
    s.is_on_ground || (!s.has_flipped && !s.has_double_jumped && s.air_time_since_jump < 1.25)
}

fn transitions(run: &Run, f: impl Fn(&CarState) -> bool) -> String {
    let mut out = Vec::new();
    for (n, t) in run.ticks.iter().enumerate() {
        let (a, b) = (f(&t.car0), f(&t.car1));
        if a != b {
            out.push(format!("{}{n}", if b { '+' } else { '-' }));
        }
    }
    if out.is_empty() { "-".into() } else { out.join(" ") }
}

/// The ball's velocity after a tick with no contact: gravity, then Bullet's
/// linear damping.
fn free_ball_vel(b: &BallState) -> [f32; 3] {
    let k = (1.0 - BALL_DRAG).powf(DT);
    [b.vel.x * k, b.vel.y * k, (b.vel.z + GRAVITY_Z * DT) * k]
}

fn report(t: &ScriptTest, run: &Run, per_tick: bool) -> String {
    let mut o = String::new();
    let n = run.ticks.len() - 1;
    let _ = writeln!(o, "{}: {} scripted ticks ({:.2} s after go)", t.name, n, n as f32 / 120.0);
    let hits: Vec<usize> = run.ticks.iter().enumerate().filter(|(_, x)| x.hit).map(|(i, _)| i).collect();
    let extra: Vec<usize> = run.ticks.iter().enumerate().filter(|(_, x)| x.extra).map(|(i, _)| i).collect();
    let _ = writeln!(o, "  hitbox: {}; extra impulse on {}", ranges(&hits), ranges(&extra));
    if t.car2.is_some() {
        let h2: Vec<usize> = run.ticks.iter().enumerate().filter(|(_, x)| x.car2_hit).map(|(i, _)| i).collect();
        let e2: Vec<usize> = run.ticks.iter().enumerate().filter(|(_, x)| x.car2_extra).map(|(i, _)| i).collect();
        let _ = writeln!(o, "  car2 hitbox: {}; extra impulse on {}", ranges(&h2), ranges(&e2));
    }
    // Wheels on the ball, grouped by the set of wheels.
    let mut groups: Vec<(usize, usize, [bool; 4])> = Vec::new();
    for (i, x) in run.ticks.iter().enumerate() {
        if !x.wheel_ball.iter().any(|w| *w) {
            continue;
        }
        match groups.last_mut() {
            Some(g) if g.1 + 1 == i && g.2 == x.wheel_ball => g.1 = i,
            _ => groups.push((i, i, x.wheel_ball)),
        }
    }
    let wb_ticks = run.ticks.iter().filter(|x| x.wheel_ball.iter().any(|w| *w)).count();
    let max_w = run.ticks.iter().map(|x| x.wheel_ball.iter().filter(|w| **w).count()).max().unwrap_or(0);
    let g: Vec<String> = groups
        .iter()
        .map(|(a, b, m)| {
            let names: Vec<&str> = (0..4).filter(|i| m[*i]).map(|i| WHEEL_NAMES[i]).collect();
            let span = if a == b { format!("{a}") } else { format!("{a}-{b}") };
            format!("{span} {}", names.join("+"))
        })
        .collect();
    let _ = writeln!(
        o,
        "  wheels on ball: {} tick(s), at most {} wheel(s){}{}",
        wb_ticks,
        max_w,
        if g.is_empty() { "" } else { ": " },
        g.join(", ")
    );
    let _ = writeln!(
        o,
        "  flags: jumped {} | double_jumped_or_dodged {} | has_flip {} | flipping {} | on_ground {}",
        transitions(run, |s| s.has_jumped),
        transitions(run, |s| s.has_double_jumped || s.has_flipped),
        transitions(run, has_flip),
        transitions(run, |s| s.is_flipping),
        transitions(run, |s| s.is_on_ground),
    );
    let resets: Vec<usize> = run
        .ticks
        .iter()
        .enumerate()
        .filter(|(_, x)| {
            let lost = |s: &CarState| s.has_double_jumped || s.has_flipped || (s.has_jumped && !s.is_jumping);
            let air = !x.car1.wheels_have_world_contact;
            air && lost(&x.car0) && !lost(&x.car1)
        })
        .map(|(i, _)| i)
        .collect();
    let _ = writeln!(o, "  reset (flip restored in the air): {}", ranges(&resets));
    let presses: Vec<String> = run
        .ticks
        .iter()
        .enumerate()
        .filter(|(_, x)| x.jump_pressed && !x.car0.is_on_ground)
        .map(|(i, x)| {
            let what = if x.car1.has_flipped && !x.car0.has_flipped {
                "flip"
            } else if x.car1.has_double_jumped && !x.car0.has_double_jumped {
                "double jump"
            } else if x.car1.is_jumping && !x.car0.is_jumping {
                "jump"
            } else {
                "nothing"
            };
            format!("{i} {what} (air time since jump {:.3} s)", x.car0.air_time_since_jump)
        })
        .collect();
    if !presses.is_empty() {
        let _ = writeln!(o, "  air jump: {}", presses.join(", "));
    }
    let mut total = [0.0f32; 3];
    let mut lines = Vec::new();
    // Ticks with only wheels on the ball: count, largest |dv| and its tick.
    let mut wheel_only = (0usize, 0.0f32, 0usize);
    for (i, x) in run.ticks.iter().enumerate() {
        if !(x.hit || x.car2_hit || x.wheel_ball.iter().any(|w| *w)) {
            continue;
        }
        let dv = sub(arr(x.ball1.vel), free_ball_vel(&x.ball0));
        let dw = sub(arr(x.ball1.ang_vel), arr(x.ball0.ang_vel));
        total = [total[0] + dv[0], total[1] + dv[1], total[2] + dv[2]];
        let mut kind = match (x.hit || x.car2_hit, x.wheel_ball.iter().any(|w| *w)) {
            (true, true) => "hitbox+wheels",
            (true, false) => "hitbox",
            _ => "wheels",
        }
        .to_owned();
        // The floor's push is in dv too.
        if x.ball0.pos.z < 95.0 {
            kind += "+floor";
        }
        if !(x.hit || x.car2_hit) {
            wheel_only.0 += 1;
            if norm(dv) >= wheel_only.1 {
                wheel_only = (wheel_only.0, norm(dv), i);
            }
            continue;
        }
        lines.push(format!(
            "    {i:4} {kind:19} dv ({:8.2} {:8.2} {:8.2}) |{:7.2}|{} dw ({:6.3} {:6.3} {:6.3})",
            dv[0],
            dv[1],
            dv[2],
            norm(dv),
            if x.extra || x.car2_extra { " +extra" } else { "       " },
            dw[0],
            dw[1],
            dw[2]
        ));
    }
    if !lines.is_empty() || wheel_only.0 > 0 {
        let _ = writeln!(
            o,
            "  ball dv on contact ticks (minus gravity and drag), total ({:.2} {:.2} {:.2}) |{:.2}|:",
            total[0],
            total[1],
            total[2],
            norm(total)
        );
        if wheel_only.0 > 0 {
            let _ = writeln!(
                o,
                "    wheels only on {} tick(s), largest |dv| {:.2} on tick {}",
                wheel_only.0, wheel_only.1, wheel_only.2
            );
        }
        // Hitbox contacts: the first 40 and the last 4.
        if lines.len() > 44 {
            let rest = lines.len() - 44;
            let tail = lines.split_off(lines.len() - 4);
            lines.truncate(40);
            lines.push(format!("    ... {rest} more"));
            lines.extend(tail);
        }
        for l in lines {
            let _ = writeln!(o, "{l}");
        }
    }
    // The ball against the world (no car contact): floor, walls, posts, ceiling.
    let mut world: Vec<String> = Vec::new();
    let mut prev_world = false;
    for (i, x) in run.ticks.iter().enumerate() {
        let car_contact = x.hit || x.car2_hit || x.wheel_ball.iter().any(|w| *w);
        let dv = sub(arr(x.ball1.vel), free_ball_vel(&x.ball0));
        let now = !car_contact && norm(dv) > 1.0;
        // A rolling or resting ball touches the floor every tick: report the
        // first tick of each run of world contacts.
        if now && !prev_world {
            let p = arr(x.ball0.pos);
            world.push(format!(
                "{i} at ({:.0} {:.0} {:.0}) dv ({:.0} {:.0} {:.0}) spin ({:.2} {:.2} {:.2}) -> ({:.2} {:.2} {:.2})",
                p[0],
                p[1],
                p[2],
                dv[0],
                dv[1],
                dv[2],
                x.ball0.ang_vel.x,
                x.ball0.ang_vel.y,
                x.ball0.ang_vel.z,
                x.ball1.ang_vel.x,
                x.ball1.ang_vel.y,
                x.ball1.ang_vel.z
            ));
        }
        prev_world = now;
    }
    if !world.is_empty() {
        let more = world.len().saturating_sub(6);
        world.truncate(6);
        let _ = writeln!(
            o,
            "  ball-world contacts (first tick of each): {}{}",
            world.join("; "),
            if more > 0 { format!("; ..+{more}") } else { String::new() }
        );
    }
    let last = &run.ticks[n];
    let (b, c) = (&last.ball1, &last.car1);
    let _ = writeln!(
        o,
        "  end: ball pos ({:.0} {:.0} {:.0}) vel ({:.1} {:.1} {:.1}) |{:.1}| spin ({:.2} {:.2} {:.2}); car pos ({:.0} {:.0} {:.0}) vel |{:.0}|",
        b.pos.x,
        b.pos.y,
        b.pos.z,
        b.vel.x,
        b.vel.y,
        b.vel.z,
        norm(arr(b.vel)),
        b.ang_vel.x,
        b.ang_vel.y,
        b.ang_vel.z,
        c.pos.x,
        c.pos.y,
        c.pos.z,
        norm(arr(c.vel))
    );
    if per_tick {
        let _ = writeln!(
            o,
            "  tick   car x y z            car vel             ball x y z           ball vel            wheels(gnd/ball) hit jmp dj flp  in"
        );
        for (i, x) in run.ticks.iter().enumerate() {
            let (c, b) = (&x.car1, &x.ball1);
            let wg: String = c.wheels_with_contact.iter().map(|w| if *w { '1' } else { '0' }).collect();
            let wb: String = x.wheel_ball.iter().map(|w| if *w { '1' } else { '0' }).collect();
            let _ = writeln!(
                o,
                "  {i:4} {:6.0} {:6.0} {:6.1} {:6.0} {:6.0} {:6.0} {:6.0} {:6.0} {:6.1} {:7.1} {:7.1} {:7.1} {wg}/{wb} {:3} {:3} {:2} {:3}  {}{}{}",
                c.pos.x,
                c.pos.y,
                c.pos.z,
                c.vel.x,
                c.vel.y,
                c.vel.z,
                b.pos.x,
                b.pos.y,
                b.pos.z,
                b.vel.x,
                b.vel.y,
                b.vel.z,
                if x.hit { "H" } else { "" },
                c.has_jumped as u8,
                c.has_double_jumped as u8,
                c.has_flipped as u8,
                if x.controls.jump { "J" } else { "" },
                if x.controls.boost { "B" } else { "" },
                if x.controls.pitch != 0.0 { format!(" p{:.2}", x.controls.pitch) } else { String::new() },
            );
        }
    }
    o
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mut file = "calibration/tests/tests.rlcal".to_owned();
    let mut per_tick = false;
    let mut s = Settings { steer_sens: 1.35, air_sens: 1.35, dodge_deadzone: 0.40 };
    let mut names = Vec::new();
    while let Some(a) = args.next() {
        let mut num = |what: &str| -> f32 {
            args.next().and_then(|x| x.parse().ok()).unwrap_or_else(|| panic!("--sens needs {what}"))
        };
        match a.as_str() {
            "--file" => file = args.next().expect("--file needs a path"),
            "--ticks" => per_tick = true,
            "--sens" => {
                s.steer_sens = num("steering sensitivity");
                s.air_sens = num("air sensitivity");
                s.dodge_deadzone = num("dodge deadzone");
            }
            _ => names.push(a),
        }
    }
    let text = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{file}: {e}"));
    let tests = parse_script(&text).unwrap_or_else(|e| panic!("{file}: {e}"));
    let selected: Vec<&ScriptTest> = tests
        .iter()
        .filter(|t| names.iter().any(|n| n.strip_suffix('*').map_or(t.name == *n, |p| t.name.starts_with(p))))
        .collect();
    if selected.is_empty() {
        eprintln!("usage: rlcal_sim [--file F] [--ticks] [--sens S A D] <test|prefix*>...  (no test matched)");
        std::process::exit(2);
    }
    rocketsim_rs::init(Some(MESH_DIR), true);
    for t in selected {
        print!("{}", report(t, &simulate(t, s), per_tick));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tick_ranges() {
        assert_eq!(ranges(&[]), "none");
        assert_eq!(ranges(&[3, 4, 5, 9]), "3-5 9");
        assert_eq!(ranges(&[0, 2, 4, 6, 9, 11]), "0-6/2 9 11");
    }
}
