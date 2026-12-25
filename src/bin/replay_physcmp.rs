//! RocketSim against a Rocket League `.replay` that samples every actor on
//! the same ticks: puts each frame in the arena, steps to the next frame, and
//! prints the error. `replay_physcmp <file.replay>...`, from the repo root.
//!
//! - drive: on flat ground, with the replay's throttle, steer, powerslide and
//!   boost. Nothing is fitted.
//! - fly: in the air, clear of jumps and dodges. The replay has no pitch, yaw
//!   and roll, so they are solved to give the next angular velocity. Position,
//!   velocity and rotation are then the check, and so is whether the sticks
//!   needed are within the controller's range.
//! - touch: a car's fresh hit on the ball, sticks from the frame before.
//!
//! `--rlcal OUT PREFIX` also writes the clean touches (all the wheel-side ones,
//! the worst body ones and some good ones) as RLCal tests that start from the
//! replay's state, to record them in the game with known inputs.

use std::pin::Pin;

use rl_trainer::{
    import::{Held, Replay, State, Step},
    record::V3,
};
use rocketsim_rs::sim::{Arena, CarConfig, CarControls, CarState, Team};

fn sub(a: V3, b: V3) -> V3 {
    std::array::from_fn(|i| a[i] - b[i])
}

fn len(a: V3) -> f32 {
    a.iter().map(|x| x * x).sum::<f32>().sqrt()
}

struct Out {
    car: State,
    fwd: V3,
    ball_vel: V3,
    ball_spin: V3,
}

#[allow(clippy::too_many_arguments)]
fn run(arena: Pin<&mut Arena>, id: u32, s: &Step, h: &Held, stick: V3, slide: f32, ground: bool, ball: bool) -> Out {
    run_switch(arena, id, s, h, stick, slide, ground, ball, (0, h.steer))
}

/// [`run`] with the steer changing to `switch.1` after `switch.0` ticks.
#[allow(clippy::too_many_arguments)]
fn run_switch(mut arena: Pin<&mut Arena>, id: u32, s: &Step, h: &Held, stick: V3, slide: f32, ground: bool, ball: bool, switch: (u32, f32)) -> Out {
    let mut car = s.car[0].car(h);
    car.is_on_ground = ground;
    car.wheels_with_contact = [ground; 4];
    car.wheels_have_world_contact = ground;
    car.has_jumped = !ground;
    car.air_time = if ground { 0.0 } else { 1.0 };
    car.air_time_since_jump = car.air_time;
    car.is_jumping = false;
    car.is_flipping = s.dodge_ticks.is_some();
    car.has_flipped = car.is_flipping;
    car.flip_time = s.dodge_ticks.map_or(0.0, |t| t as f32 / 120.0);
    car.handbrake_val = slide;
    // Mid-boost, so past the start-up.
    car.boosting_time = if h.boosting { 1.0 } else { 0.0 };
    let controls = CarControls {
        throttle: h.throttle,
        steer: h.steer,
        pitch: stick[0],
        yaw: stick[1],
        roll: stick[2],
        boost: h.boosting,
        jump: false,
        handbrake: h.handbrake,
    };
    car.last_controls = controls.into();
    let mut b = s.ball[0].ball();
    if !ball {
        b.pos = [0.0, 0.0, 1000.0];
        if (0..2).all(|i| s.car[0].pos[i].abs() < 600.0) {
            b.pos = [3000.0, 3000.0, 1000.0];
        }
        b.vel = [0.0; 3];
    }
    if ball {
        // Hold both still for a tick, so that wheels already on the ball (or
        // the ground) count as last tick's contacts. Without it a car with a
        // wheel on the ball gets air damping on the first ticks, turns less,
        // and can meet the ball a tick late.
        let still = rl_trainer::record::Car { vel: [0.0; 3], ang_vel: [0.0; 3], last_controls: Default::default(), ..car };
        arena.as_mut().set_car(id, (&still).into()).expect("car exists");
        arena.as_mut().set_car_controls(id, CarControls::default()).expect("car exists");
        arena.as_mut().set_ball((&rl_trainer::record::Ball { vel: [0.0; 3], ang_vel: [0.0; 3], ..b }).into());
        arena.as_mut().step(1);
        let held = rl_trainer::record::Car::from(&arena.as_mut().get_car(id));
        car.wheels_with_contact = held.wheels_with_contact;
        car.wheels_have_world_contact = held.wheels_have_world_contact;
        car.is_on_ground = held.is_on_ground;
    }
    let state: CarState = (&car).into();
    arena.as_mut().set_car(id, state).expect("car exists");
    arena.as_mut().set_car_controls(id, controls).expect("car exists");
    arena.as_mut().set_ball((&b).into());
    arena.as_mut().step(switch.0);
    arena.as_mut().set_car_controls(id, CarControls { steer: switch.1, ..controls }).expect("car exists");
    arena.as_mut().step(s.ticks - switch.0);
    let c = rl_trainer::record::Car::from(&arena.as_mut().get_car(id));
    let b = rl_trainer::record::Ball::from(&arena.as_mut().get_ball());
    Out {
        car: State { pos: c.pos, quat: [0.0; 4], vel: c.vel, ang_vel: c.ang_vel },
        fwd: c.rot[0],
        ball_vel: b.vel,
        ball_spin: b.ang_vel,
    }
}

fn drive_miss(s: &Step, o: &Out) -> f32 {
    len(sub(o.car.vel, s.car[1].vel)) + 50.0 * len(sub(o.car.ang_vel, s.car[1].ang_vel))
}

/// The best single steer change inside the step (when, to what): small errors
/// left mean the miss was an input the replay's samples don't show.
fn fit_steer(mut arena: Pin<&mut Arena>, id: u32, s: &Step) -> Out {
    let h = &s.held[0];
    let mut best = (f32::MAX, 0, h.steer);
    for (range, step) in [(1.0f32, 0.25f32), (0.2, 0.05), (0.04, 0.01)] {
        let mid = best;
        let n = (range / step).round() as i32;
        for t in 0..s.ticks {
            for i in -n..=n {
                let base = if range == 1.0 { 0.0 } else { mid.2 };
                let v = (base + i as f32 * step).clamp(-1.0, 1.0);
                let e = drive_miss(s, &run_switch(arena.as_mut(), id, s, h, [0.0; 3], s.slide, true, false, (t, v)));
                if e < best.0 {
                    best = (e, t, v);
                }
            }
        }
    }
    run_switch(arena, id, s, h, [0.0; 3], s.slide, true, false, (best.1, best.2))
}

/// The powerslide amount that fits the step best, and what's left.
fn fit_slide(mut arena: Pin<&mut Arena>, id: u32, s: &Step) -> (f32, Out) {
    let mut best = (f32::MAX, 0.0);
    for i in 0..=100 {
        let x = i as f32 / 100.0;
        let e = drive_miss(s, &run(arena.as_mut(), id, s, &s.held[0], [0.0; 3], x, true, false));
        if e < best.0 {
            best = (e, x);
        }
    }
    (best.1, run(arena, id, s, &s.held[0], [0.0; 3], best.1, true, false))
}

/// The rotator (pitch, yaw, roll in degrees) of a car's axes.
fn rotator(axes: [V3; 3]) -> V3 {
    let [f, r, u] = axes;
    [f[2].clamp(-1.0, 1.0).asin(), f[1].atan2(f[0]), (-r[2]).atan2(u[2])].map(f32::to_degrees)
}

fn rlcal_test(name: &str, note: &str, s: &Step, stick: V3, ground: bool) -> String {
    let (c, b, h) = (&s.car[0], &s.ball[0], &s.held[0]);
    let axes = c.car(h).rot;
    let rot = rotator(axes);
    let back = rl_trainer::rlcal::axes_from_rot_deg(rot);
    assert!((0..3).all(|i| len(sub(axes[i], back[i])) < 2e-3), "rotator of {axes:?}: {back:?}");
    let v = |v: V3| v.map(|x| format!("{x:.4}")).join(" ");
    let mut t = format!("# {note}\ntest {name}\n  car {} rot {} vel {} angvel {}\n", v(c.pos), v(rot), v(c.vel), v(c.ang_vel));
    if !ground {
        t += "  carflags jumped doublejumped\n";
    }
    t += &format!("  ball {} vel {} angvel {}\n  settle 0.5\n", v(b.pos), v(b.vel), v(b.ang_vel));
    t += &format!("  seg 24t throttle {:.3} steer {:.3} pitch {:.3} yaw {:.3} roll {:.3}{}{}\nend\n\n", h.throttle, h.steer, stick[0], stick[1], stick[2], if h.boosting { " boost" } else { "" }, if h.handbrake { " handbrake" } else { "" });
    t
}

/// The constant sticks that give the step's angular velocity (Newton steps
/// with a numeric Jacobian; not clamped to the controller's range).
fn solve_sticks(mut arena: Pin<&mut Arena>, id: u32, s: &Step) -> V3 {
    let mut x = [0.0f32; 3];
    for _ in 0..3 {
        let base = sub(s.car[1].ang_vel, run(arena.as_mut(), id, s, &s.held[0], x, 0.0, false, false).car.ang_vel);
        let mut j = [[0.0f32; 3]; 3];
        for c in 0..3 {
            let step = if x[c] > 0.0 { -0.2 } else { 0.2 };
            let mut y = x;
            y[c] += step;
            let e = sub(s.car[1].ang_vel, run(arena.as_mut(), id, s, &s.held[0], y, 0.0, false, false).car.ang_vel);
            for r in 0..3 {
                j[r][c] = (base[r] - e[r]) / step;
            }
        }
        let det = |m: [[f32; 3]; 3]| {
            m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
                + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
        };
        let d = det(j);
        if d.abs() < 1e-9 {
            break;
        }
        for c in 0..3 {
            let mut m = j;
            for r in 0..3 {
                m[r][c] = base[r];
            }
            x[c] = (x[c] + det(m) / d).clamp(-3.0, 3.0);
        }
    }
    x
}

#[derive(Default)]
struct Errors(Vec<(usize, [f32; 4])>);

impl Errors {
    fn print(&mut self, name: &str, cols: [&str; 4]) {
        print!("  {name:22} n={:5}", self.0.len());
        for (c, col) in cols.iter().enumerate().filter(|(_, c)| !c.is_empty()) {
            let mut v: Vec<f32> = self.0.iter().map(|e| e.1[c]).collect();
            v.sort_by(f32::total_cmp);
            let q = |p: f32| v.get(((v.len().max(1) - 1) as f32 * p) as usize).copied().unwrap_or(f32::NAN);
            print!(" | {col} {:.2}/{:.2}/{:.2}", q(0.5), q(0.9), q(0.99));
        }
        println!();
    }

    fn worst(&mut self, n: usize) {
        self.0.sort_by(|a, b| b.1[1].total_cmp(&a.1[1]));
        println!("      worst frames: {:?}", self.0.iter().take(n).map(|e| (e.0, e.1[1].round())).collect::<Vec<_>>());
    }
}

fn main() -> Result<(), String> {
    let dir = std::env::var("RL_MESH_DIR").unwrap_or_else(|_| "collision_meshes".to_owned());
    rocketsim_rs::init(Some(&dir), true);
    let mut arena = Arena::default_standard();
    let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
    let mut args = std::env::args().skip(1).peekable();
    let mut rlcal = None;
    if args.peek().is_some_and(|a| a == "--rlcal") {
        args.next();
        rlcal = Some((args.next().ok_or("--rlcal OUT PREFIX")?, args.next().ok_or("--rlcal OUT PREFIX")?));
    }
    for file in args {
        let mut tests: Vec<(bool, f32, String)> = Vec::new();
        let replay = Replay::parse(&std::fs::read(&file).map_err(|e| format!("reading {file}: {e}"))?)?;
        let names: Vec<String> = replay.players().map(|(n, _)| n.to_owned()).collect();
        println!("{file}  (errors p50/p90/p99)");
        let (mut coast, mut drive, mut dboost, mut slide) = (Errors::default(), Errors::default(), Errors::default(), Errors::default());
        let (mut fly, mut fboost, mut dodge, mut dfit) = (Errors::default(), Errors::default(), Errors::default(), Errors::default());
        let (mut tground, mut tair, mut tdodge, mut tjump) = (Errors::default(), Errors::default(), Errors::default(), Errors::default());
        let mut resets = Vec::new();
        let mut fade = Errors::default();
        let mut off = Vec::new();
        let (mut lag_in, mut lag_out) = (Vec::<i32>::new(), Vec::<i32>::new());
        let mut sfit = Errors::default();
        let mut hits = Vec::new();
        let (mut body, mut wheel, mut unclear) = (Errors::default(), Errors::default(), 0);
        let mut wheel_hits = Vec::new();
        for name in &names {
            let Some(steps) = replay.steps(name) else {
                println!("  {name}: not in step, skipped");
                continue;
            };
            let mut prev: Option<(usize, V3)> = None;
            for (i, s) in steps.iter().enumerate() {
                let c = &s.car[0];
                let up = c.car(&s.held[0]).rot[2][2];
                let steady = s.held[0] == Held { boost: s.held[0].boost, ..s.held[1] } && i > 0 && {
                    let p = steps[i - 1].held[0];
                    p == Held { boost: p.boost, ..s.held[0] }
                };
                let to_ball = len(sub(s.ball[0].pos, c.pos));
                let inside = c.pos[0].abs() < 3700.0 && c.pos[1].abs() < 4700.0 && c.pos[0].abs() + c.pos[1].abs() < 7200.0;
                let clear = s.nearest_car > 500.0 && inside;
                let car_err = |o: &Out| {
                    let f1 = s.car[1].car(&s.held[1]).rot[0];
                    let cos: f32 = (0..3).map(|i| f1[i] * o.fwd[i]).sum();
                    [len(sub(o.car.pos, s.car[1].pos)), len(sub(o.car.vel, s.car[1].vel)), len(sub(o.car.ang_vel, s.car[1].ang_vel)), cos.clamp(-1.0, 1.0).acos().to_degrees()]
                };
                let flat = c.pos[2] < 18.0 && s.car[1].pos[2] < 18.0 && up > 0.999 && s.since_jump > 45;
                let air = c.pos[2] > 150.0 && s.car[1].pos[2] > 150.0 && c.pos[2] < 1850.0 && s.since_jump > 25;
                if flat && clear && steady && to_ball > 500.0 && len(c.vel) > 100.0 {
                    let o = run(arena.pin_mut(), id, s, &s.held[0], [0.0; 3], s.slide, true, false);
                    let h = s.held[0];
                    let bucket = if h.handbrake { &mut slide } else if s.slide > 0.0 { &mut fade } else if h.boosting { &mut dboost } else if h.throttle.abs() < 0.01 { &mut coast } else { &mut drive };
                    let e = car_err(&o);
                    bucket.0.push((s.frame, e));
                    if e[1] > 5.0 {
                        let local = |v: V3| c.car(&h).rot.map(|a| (0..3).map(|i| a[i] * v[i]).sum::<f32>().round());
                        off.push((e[1], format!("{name} {} t{} v{:?} real dv{:?} err{:?} thr {:.2} steer {:.2} boost {} slide {:.2} z {:.2} since {} spin {:.2}->{:.2}", s.frame, s.ticks, local(c.vel), local(sub(s.car[1].vel, c.vel)), local(sub(o.car.vel, s.car[1].vel)), h.throttle, h.steer, h.boosting, s.slide, c.pos[2], s.since_jump, c.ang_vel[2], s.car[1].ang_vel[2])));
                    }
                    if s.slide > 0.0 || h.handbrake {
                        let (x, o) = fit_slide(arena.pin_mut(), id, s);
                        sfit.0.push((s.frame, car_err(&o)));
                        // In ticks: how much later the button would have to be.
                        let rate = if h.handbrake { -5.0 } else { 2.0 };
                        if x > 0.0 && x < 1.0 && s.slide < 1.0 {
                            (if h.handbrake { &mut lag_in } else { &mut lag_out }).push(((x - s.slide) / rate * 120.0).round() as i32);
                        }
                    } else if e[1] > 1.0 {
                        dfit.0.push((s.frame, car_err(&fit_steer(arena.pin_mut(), id, s))));
                    }
                }
                let dodging = s.dodge_ticks.is_some() && s.held[1].dodging && !s.held[0].jumping;
                if (air || dodging && c.pos[2] > 150.0) && clear && steady && to_ball > 300.0 {
                    let x = solve_sticks(arena.pin_mut(), id, s);
                    let o = run(arena.pin_mut(), id, s, &s.held[0], x, 0.0, false, false);
                    let mut e = car_err(&o);
                    // Stick beyond the range, in place of the fitted angular velocity.
                    e[2] = x.iter().fold(0.0f32, |m, v| m.max(v.abs() - 1.0));
                    (if dodging { &mut dodge } else if s.held[0].boosting { &mut fboost } else { &mut fly }).0.push((s.frame, e));
                    prev = Some((s.frame, x));
                }
                let mut dv = sub(s.ball[1].vel, s.ball[0].vel);
                dv[2] += 650.0 * s.ticks as f32 / 120.0;
                let fresh = i > 0 && {
                    let p = &steps[i - 1];
                    let mut d = sub(p.ball[1].vel, p.ball[0].vel);
                    d[2] += 650.0 * p.ticks as f32 / 120.0;
                    p.frame + 1 == s.frame && len(d) < 25.0
                };
                let in_play = s.ball.iter().all(|b| b.pos[1].abs() < 5000.0) && len(sub(s.ball[1].pos, s.ball[0].pos)) < 60.0 * s.ticks as f32;
                if in_play && to_ball < 420.0 && s.nearest_car > 1000.0 && len(dv) > 60.0 && fresh {
                    let x = prev.filter(|p| p.0 + 4 >= s.frame).map_or([0.0; 3], |p| p.1.map(|v| v.clamp(-1.0, 1.0)));
                    let o = run(arena.pin_mut(), id, s, &s.held[0], x, s.slide, flat, true);
                    let e = [len(dv), len(sub(o.ball_vel, s.ball[1].vel)), len(sub(o.ball_spin, s.ball[1].ang_vel)), 0.0];
                    let l = c.car(&s.held[0]).rot.map(|a| (0..3).map(|i| a[i] * (s.ball[0].pos[i] - c.pos[i])).sum::<f32>().round());
                    let r = |v: V3| v.map(f32::round);
                    // Clean: no jump, and no dodge starting or ending, that
                    // this test would have to guess the tick of.
                    let clean = s.held.iter().all(|h| !h.jumping) && s.held[0].dodging == s.held[1].dodging && (s.dodge_ticks.is_some() || s.since_jump > 2);
                    let under = l[2] < -60.0 && l[0].abs() < 110.0 && l[1].abs() < 110.0;
                    if clean && s.dodge_ticks.is_none() && let Some((_, prefix)) = &rlcal {
                        let note = format!("{} ticks later the replay's ball vel is {:?}; RocketSim was {:.1} off", s.ticks, s.ball[1].vel, e[1]);
                        tests.push((under, e[1], rlcal_test(&format!("{prefix}_{}", s.frame), &note, s, x, flat)));
                    }
                    if !clean {
                        unclear += 1;
                    } else if under {
                        wheel.0.push((s.frame, e));
                        wheel_hits.push(format!("{name} {} real {:?} sim {:?} at {l:?}", s.frame, r(sub(s.ball[1].vel, s.ball[0].vel)), r(sub(o.ball_vel, s.ball[0].vel))));
                    } else {
                        body.0.push((s.frame, e));
                    }
                    hits.push((e[1], format!("{name} {} t{} err {:.0} real {:?} sim {:?} ball {:?} in car frame {l:?} dodge {:?} jump {} near {:.0}", s.frame, s.ticks, e[1], r(sub(s.ball[1].vel, s.ball[0].vel)), r(sub(o.ball_vel, s.ball[0].vel)), r(s.ball[0].pos), s.dodge_ticks, s.since_jump, s.nearest_car)));
                    if s.reset {
                        resets.push((name.clone(), s.frame, e));
                    }
                    (if s.dodge_ticks.is_some() { &mut tdodge } else if flat { &mut tground } else if s.since_jump < 6 { &mut tjump } else { &mut tair })
                        .0
                        .push((s.frame, e));
                }
            }
        }
        if let Some((out, _)) = &rlcal {
            tests.sort_by(|a, b| (b.0, b.1).partial_cmp(&(a.0, a.1)).expect("finite errors"));
            let wheels = tests.iter().filter(|t| t.0).count();
            let picked = tests.iter().take(wheels + 12).chain(tests.iter().rev().step_by(6).take(5));
            let text: String = picked.map(|t| t.2.as_str()).collect();
            std::fs::write(out, text).map_err(|e| format!("writing {out}: {e}"))?;
        }
        let cols = ["pos uu", "vel uu/s", "spin rad/s", "nose deg"];
        coast.print("drive: coast", cols);
        drive.print("drive: throttle", cols);
        dboost.print("drive: boost", cols);
        slide.print("drive: powerslide", cols);
        fade.print("drive: slide fading", cols);
        let n = [&coast, &drive, &dboost].map(|e| (e.0.iter().filter(|e| e.1[1] < 1.0).count(), e.0.len()));
        println!("  drive within 1 uu/s (coast, throttle, boost): {n:?}");
        off.sort_by(|a, b| b.0.total_cmp(&a.0));
        for o in off.iter().take(3) {
            println!("  off {}", o.1);
        }
        for (n, v) in [("in", &mut lag_in), ("out", &mut lag_out)] {
            v.sort_unstable();
            let q = |p: usize| v.get(v.len() * p / 100);
            println!("  drive slide {n}: button later by (ticks p10/25/50/75/90) {:?} {:?} {:?} {:?} {:?} n={}", q(10), q(25), q(50), q(75), q(90), v.len());
        }
        hits.sort_by(|a: &(f32, String), b| b.0.total_cmp(&a.0));
        for (n, e) in [("clean touch: body", &mut body), ("clean touch: wheels", &mut wheel)] {
            e.print(n, ["real change uu/s", "ball vel uu/s", "ball spin rad/s", ""]);
            let within = [1.0, 5.0, 20.0, 50.0].map(|x| e.0.iter().filter(|e| e.1[1] < x).count());
            println!("  clean within 1/5/20/50 uu/s: {within:?} of {}", e.0.len());
        }
        println!("  clean: {unclear} touches left out (jump or dodge change)");
        for w in &wheel_hits {
            println!("  clean wheel {w}");
        }
        for h in hits.iter().take(12) {
            println!("  off touch {}", h.1);
        }
        let cols = ["pos uu", "vel uu/s", "stick beyond 1", "nose deg"];
        fly.print("fly: no boost", cols);
        fboost.print("fly: boost", cols);
        dodge.print("fly: dodging", cols);
        let cols = ["real change uu/s", "ball vel uu/s", "ball spin rad/s", ""];
        for (n, e) in [("touch: driving", &mut tground), ("touch: jumping", &mut tjump), ("touch: flying", &mut tair), ("touch: dodging", &mut tdodge)] {
            e.print(n, cols);
            e.worst(5);
        }
        sfit.print("drive slide, fitted", ["pos uu", "vel uu/s", "spin rad/s", "nose deg"]);
        dfit.print("drive >1, steer fitted", ["pos uu", "vel uu/s", "spin rad/s", "nose deg"]);
        dfit.worst(6);
        println!("  reset touches (player, frame, [real change, vel error, spin error]): {resets:?}");
    }
    Ok(())
}
