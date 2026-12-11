//! Running scripted kickoffs in RocketSim, and the search for the ideal
//! speedflip's timing.

use std::{pin::Pin, sync::Once};

use rocketsim_rs::{
    cxx::UniquePtr,
    sim::{Arena, CarConfig, CarControls, CarState, Team},
};

use super::metrics::{Frame, FrameCar, FrameInput, MetricsConfig, SpeedflipMetrics, analyze};
use super::script::SpeedflipParams;
use crate::config::Controls;
use crate::input::{InputMap, ScriptPad, TickInput, rl_dodge_controls};
use crate::kickoff::{Spawn, setup_kickoff};

pub const MESH_DIR: &str = "collision_meshes";
/// Attempts end at ball contact or after 4 s.
pub const TIMEOUT_TICKS: u32 = 480;

/// Load the collision meshes once per process. False when they're missing
/// (never committed, brief §5), so tests can skip.
pub fn init_rocketsim() -> bool {
    static INIT: Once = Once::new();
    let ok = std::fs::read_dir(format!("{MESH_DIR}/soccar")).is_ok_and(|mut d| d.next().is_some());
    if ok {
        INIT.call_once(|| rocketsim_rs::init(Some(MESH_DIR), true));
    }
    ok
}

/// The user's input settings (config/controls.toml: deadzone 0.05, dodge
/// deadzone 0.40, sensitivities 1.35).
pub fn user_controls() -> Controls {
    Controls { steering_sensitivity: 1.35, aerial_sensitivity: 1.35, controller_deadzone: 0.05, dodge_deadzone: 0.40 }
}

/// A blue Octane at `spawn`, after the countdown: the next step is "go".
pub fn kickoff_arena(spawn: Spawn, controls: &Controls) -> (UniquePtr<Arena>, u32) {
    let mut arena = Arena::default_standard();
    let mut cfg = *CarConfig::octane();
    cfg.dodge_deadzone = controls.dodge_deadzone;
    let car = arena.pin_mut().add_car(Team::Blue, &cfg);
    setup_kickoff(arena.pin_mut(), car, spawn);
    (arena, car)
}

pub fn frame_car(s: &CarState) -> FrameCar {
    let v = |v: rocketsim_rs::math::Vec3| [v.x, v.y, v.z];
    FrameCar {
        pos: v(s.pos),
        vel: v(s.vel),
        ang_vel: v(s.ang_vel),
        forward: v(s.rot_mat.forward),
        right: v(s.rot_mat.right),
        up: v(s.rot_mat.up),
        on_ground: s.is_on_ground,
        wheels: s.wheels_with_contact,
        boost: s.boost,
    }
}

/// Play `script` (one pad state per tick from go; neutral pad after it) into
/// `arena` through the user's input rules, as the app's sim does, until the
/// car touches the ball or `max_ticks` pass.
///
/// Once the car is back on the ground after its jump (3+ wheels), the stick
/// is taken over by [`chase_steer`] (stick y centred, no jump or air roll;
/// throttle and boost stay the script's): every flip, scripted or the
/// user's own, gets the same drive to the ball after landing.
pub fn run_script(
    arena: &mut UniquePtr<Arena>,
    car: u32,
    script: &[ScriptPad],
    map: &InputMap,
    max_ticks: u32,
) -> Vec<Frame> {
    run_script_observed(arena, car, script, map, max_ticks, 0, |_, _, _, _| {})
}

/// [`run_script`], calling `observe(arena, pad, input, controls)` after
/// every tick (the arena already stepped), and carrying on `after_touch`
/// ticks past the touch (the ball chase still steering) before stopping.
/// The returned metric frames still end at the touch.
pub fn run_script_observed(
    arena: &mut UniquePtr<Arena>,
    car: u32,
    script: &[ScriptPad],
    map: &InputMap,
    max_ticks: u32,
    after_touch: u32,
    mut observe: impl FnMut(Pin<&mut Arena>, &ScriptPad, &TickInput, CarControls),
) -> Vec<Frame> {
    let dz = map.controls().dodge_deadzone;
    let mut frames = Vec::with_capacity(max_ticks as usize);
    let mut state = arena.pin_mut().get_car(car);
    let mut prev_jump = false;
    let mut last_hit = state.ball_hit_info.is_valid.then_some(state.ball_hit_info.tick_count_when_hit);
    let (mut airborne, mut landed) = (false, false);
    // Ticks still to run after the touch.
    let mut touched: Option<u32> = None;
    for t in 0..(max_ticks + after_touch) as usize {
        if touched.is_none() && t >= max_ticks as usize {
            break;
        }
        let mut pad = script.get(t).copied().unwrap_or_default();
        if landed {
            let ball = arena.pin_mut().get_ball().pos;
            pad = ScriptPad {
                stick_x: chase_steer(&state, [ball.x, ball.y]),
                stick_y: 0.0,
                jump: false,
                roll_left: false,
                roll_right: false,
                ..pad
            };
        }
        let input = map.read(&pad);
        let c = rl_dodge_controls(&input, prev_jump, state.is_on_ground, state.is_flipping, dz);
        prev_jump = c.jump;
        arena.pin_mut().set_car_controls(car, c).expect("car exists");
        arena.pin_mut().step(1);
        observe(arena.pin_mut(), &pad, &input, c);
        state = arena.pin_mut().get_car(car);
        if let Some(left) = touched.as_mut() {
            if *left == 0 {
                break;
            }
            *left -= 1;
            continue;
        }
        let wheels = state.wheels_with_contact.iter().filter(|w| **w).count();
        airborne |= wheels == 0;
        landed |= airborne && wheels >= 3;
        let hit = state.ball_hit_info.is_valid.then_some(state.ball_hit_info.tick_count_when_hit);
        let touch = hit.is_some() && hit != last_hit;
        last_hit = hit;
        frames.push(Frame {
            input: FrameInput {
                throttle: c.throttle,
                steer: c.steer,
                pitch: c.pitch,
                yaw: c.yaw,
                roll: c.roll,
                jump: c.jump,
                boost: c.boost,
                handbrake: c.handbrake,
                dodge_forward: input.dodge.forward,
                dodge_right: input.dodge.right,
                dodge_roll: input.dodge.roll,
            },
            car: frame_car(&state),
            ball_touch: touch,
        });
        if touch {
            if after_touch == 0 {
                break;
            }
            touched = Some(after_touch - 1);
        }
    }
    frames
}

/// Stick x that turns the car toward `target` (proportional on the heading
/// error, full lock past ~20°).
pub fn chase_steer(s: &CarState, target: [f32; 2]) -> f32 {
    let (dx, dy) = (target[0] - s.pos.x, target[1] - s.pos.y);
    let (f, r) = (s.rot_mat.forward, s.rot_mat.right);
    let err = (dx * r.x + dy * r.y).atan2(dx * f.x + dy * f.y);
    (err * 3.0).clamp(-1.0, 1.0)
}

/// Distance from the ball's centre at which [`approach_ticks`] stops the
/// clock: about the Octane's nose (73 uu ahead of its centre) plus the ball's
/// radius (91.25) plus a margin, so it's crossed before any touch.
pub const APPROACH_DIST: f32 = 200.0;

/// Time to ball with sub-tick resolution: ticks from go until the car's
/// centre is [`APPROACH_DIST`] from the resting ball's centre, interpolated
/// between the two ticks either side (a whole tick is 8.3 ms, too coarse to
/// compare techniques). `None` if it never gets there.
pub fn approach_ticks(frames: &[Frame]) -> Option<f32> {
    let b = [0.0, 0.0, crate::kickoff::BALL_REST_Z];
    let d = |f: &Frame| ((f.car.pos[0] - b[0]).powi(2) + (f.car.pos[1] - b[1]).powi(2) + (f.car.pos[2] - b[2]).powi(2)).sqrt();
    let i = frames.iter().position(|f| d(f) <= APPROACH_DIST)?;
    if i == 0 {
        return Some(1.0);
    }
    let (d0, d1) = (d(&frames[i - 1]), d(&frames[i]));
    Some(i as f32 + (d0 - APPROACH_DIST) / (d0 - d1).max(1e-6) + 0.0)
}

/// One attempt from a ready kickoff arena (cloned, so `base` is reusable).
pub fn attempt(base: &Arena, car: u32, params: &SpeedflipParams, map: &InputMap) -> Vec<Frame> {
    let mut arena = base.clone(false);
    run_script(&mut arena, car, &params.script(TIMEOUT_TICKS), map, TIMEOUT_TICKS)
}

/// Search objective, lower is better: time to ball in ticks
/// ([`approach_ticks`], fractional).
///
/// Degenerate attempts are rejected (+1000) with a graded penalty on top, so
/// the search can climb back: no dodge or cancel; the nose past
/// [`MAX_PITCH_DEG`] (a front flip); rolling more than [`MAX_ROLL_TRAVEL_DEG`]
/// (a wasted barrel roll); not landed before the touch; landing more than
/// `cfg.max_landing_deg` (default 40°) off flat; all four wheels down more than
/// [`MAX_WHEELS_SPREAD`] ticks after the first; airborne longer than
/// [`MAX_AIRBORNE_TICKS`]. No contact at all scores by the distance left.
/// The limits sit just outside the envelope of the user's own recorded
/// flips (landing angle p90 36°, wheel spread p90 16, nose p90 33°, airborne
/// p90 147): they reject broken flips; how flat a landing is otherwise
/// costs what it costs in time to ball.
pub fn score(frames: &[Frame], m: &SpeedflipMetrics, cfg: &MetricsConfig) -> f32 {
    let Some(contact) = m.contact else {
        let p = frames.last().map_or([0.0; 3], |f| f.car.pos);
        let dist = (p[0] * p[0] + p[1] * p[1] + (p[2] - 93.0).powi(2)).sqrt();
        return 10_000.0 + dist;
    };
    let mut penalty = 0.0;
    if m.dodge.is_none() || m.cancel.is_none() {
        penalty += 100.0;
    }
    if let Some(o) = m.cancel_outcome {
        penalty += (o.max_pitch_deg - MAX_PITCH_DEG).max(0.0);
        penalty += (o.roll_travel_deg - MAX_ROLL_TRAVEL_DEG).max(0.0);
    }
    match &m.landing {
        Some(l) if l.tick < contact.tick => {
            penalty += (l.angle_deg - cfg.max_landing_deg).max(0.0);
            penalty += l.airborne.saturating_sub(MAX_AIRBORNE_TICKS) as f32;
            let spread = l.all_wheels_tick.map_or(30, |t| t - l.tick);
            penalty += spread.saturating_sub(MAX_WHEELS_SPREAD) as f32 * 5.0;
        }
        _ => penalty += 300.0,
    }
    let s = approach_ticks(frames).unwrap_or(contact.ticks as f32);
    if penalty > 0.0 { s + 1000.0 + 20.0 * penalty } else { s }
}

/// Rejection limits for [`score`].
pub const MAX_ROLL_TRAVEL_DEG: f32 = 420.0;
pub const MAX_WHEELS_SPREAD: u32 = 16;
pub const MAX_AIRBORNE_TICKS: u32 = 160;
/// The nose past this either way after the cancel is a front (or back) flip.
pub const MAX_PITCH_DEG: f32 = 40.0;

/// A proper speedflip by [`score`]'s checks.
pub fn is_proper(frames: &[Frame], m: &SpeedflipMetrics, cfg: &MetricsConfig) -> bool {
    score(frames, m, cfg) < 1000.0
}

pub fn evaluate(base: &Arena, car: u32, params: &SpeedflipParams, map: &InputMap, cfg: &MetricsConfig) -> f32 {
    if !params.valid() {
        return f32::INFINITY;
    }
    let frames = attempt(base, car, params, map);
    score(&frames, &analyze(&frames, cfg), cfg)
}

/// One searchable parameter: its name, grid, and how to read and set it.
pub struct Dim {
    pub name: &'static str,
    pub grid: Vec<f32>,
    pub get: fn(&SpeedflipParams) -> f32,
    pub set: fn(&mut SpeedflipParams, f32),
}

/// Every parameter of the speedflip, each with its grid inside the
/// speedflip [`LIMITS`] (the post-landing stick is [`chase_steer`]'s).
///
/// [`LIMITS`]: super::script::LIMITS
pub fn dims() -> Vec<Dim> {
    let ticks = |lo: i32, hi: i32| (lo..=hi).map(|v| v as f32).collect::<Vec<f32>>();
    let steps = |lo: f32, hi: f32, step: f32| {
        let n = ((hi - lo) / step).round() as i32;
        (0..=n).map(|i| lo + i as f32 * step).collect::<Vec<f32>>()
    };
    let l = &super::script::LIMITS;
    macro_rules! dim {
        ($name:literal, $grid:expr, $f:ident, u32) => {
            Dim { name: $name, grid: $grid, get: |p| p.$f as f32, set: |p, v| p.$f = v.round() as u32 }
        };
        ($name:literal, $grid:expr, $f:ident, i32) => {
            Dim { name: $name, grid: $grid, get: |p| p.$f as f32, set: |p, v| p.$f = v.round() as i32 }
        };
        ($name:literal, $grid:expr, $f:ident) => {
            Dim { name: $name, grid: $grid, get: |p| p.$f, set: |p, v| p.$f = v }
        };
    }
    vec![
        dim!("go->jump ticks", ticks(0, 100), jump_tick, u32),
        dim!("pre-steer", steps(-l.max_pre_steer, l.max_pre_steer, 0.05), steer),
        dim!("pre-steer ticks", ticks(0, 100), steer_ticks, u32),
        dim!("jump hold ticks", ticks(1, l.max_jump_hold as i32), jump_hold, u32),
        dim!("jump->dodge ticks", ticks(2, l.max_dodge_delay as i32), dodge_delay, u32),
        dim!("stick during jump", steps(-1.0, 1.0, 0.1), jump_yaw),
        dim!("pre-aim ticks", ticks(0, 20), preaim, u32),
        dim!("stick angle deg", steps(l.dodge_angle_deg.0, l.dodge_angle_deg.1, 2.5), dodge_angle_deg),
        // Air roll toward the flip, or none: the search isn't held to the
        // user's (or any) style.
        Dim { name: "air roll on", grid: vec![0.0, 1.0], get: |p| f32::from(p.roll_dir), set: |p, v| p.roll_dir = v.round() as i8 },
        dim!("air roll press (rel dodge)", ticks(-20, 30), roll_start, i32),
        dim!("air roll ticks", ticks(0, 160), roll_ticks, u32),
        dim!("cancel ticks", ticks(1, l.max_cancel_delay as i32), cancel_delay, u32),
        dim!("cancel strength", steps(0.3, 1.0, 0.05), cancel_pitch),
        dim!("cancel hold ticks", ticks(l.min_cancel_hold as i32, 160), cancel_hold, u32),
        dim!("cancel release ticks", ticks(0, 40), cancel_release, u32),
        dim!("cancel stick x", steps(-0.5, 0.5, 0.1), cancel_x),
    ]
}

/// Deterministic coordinate search from `start` over `dims`: each round
/// tries every grid value of each parameter with the others fixed and keeps
/// the best, until a round improves nothing (or `rounds` run out). Only
/// parameter sets `allowed` accepts are tried. Returns the best and its score.
#[allow(clippy::too_many_arguments)] // the search space is three of them; a struct would only rename them
pub fn optimize(
    base: &Arena,
    car: u32,
    start: SpeedflipParams,
    map: &InputMap,
    cfg: &MetricsConfig,
    rounds: u32,
    dims: &[Dim],
    allowed: &dyn Fn(&SpeedflipParams) -> bool,
) -> (SpeedflipParams, f32) {
    let mut best = start;
    let mut best_score = evaluate(base, car, &best, map, cfg);
    for _ in 0..rounds {
        let before = best_score;
        for d in dims {
            for &v in &d.grid {
                let mut p = best;
                (d.set)(&mut p, v);
                if p == best || !allowed(&p) {
                    continue;
                }
                let s = evaluate(base, car, &p, map, cfg);
                if s < best_score {
                    (best, best_score) = (p, s);
                }
            }
        }
        if best_score >= before - 1e-4 {
            break;
        }
    }
    (best, best_score)
}

/// Score of `p` with `dim` set to each grid value (others as in `p`;
/// invalid values skipped).
pub fn sweep(base: &Arena, car: u32, p: &SpeedflipParams, dim: &Dim, map: &InputMap, cfg: &MetricsConfig) -> Vec<(f32, f32)> {
    dim.grid
        .iter()
        .filter_map(|&v| {
            let mut q = *p;
            (dim.set)(&mut q, v);
            let s = evaluate(base, car, &q, map, cfg);
            s.is_finite().then_some(((dim.get)(&q), s))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kickoff::KICKOFF_BOOST;
    use crate::labs::speedflip::{
        ideal::{PINNED_TICKS, coached, ideal},
        metrics::WHEEL_NAMES,
        script::Side,
    };
    use rocketsim_rs::math::{Angle, Vec3};

    fn setup() -> Option<(InputMap, MetricsConfig)> {
        if !init_rocketsim() {
            eprintln!("skipping: no collision meshes");
            return None;
        }
        let c = user_controls();
        let cfg = MetricsConfig { dodge_deadzone: c.dodge_deadzone, ..Default::default() };
        Some((InputMap::scripted(c), cfg))
    }

    /// WHEEL_NAMES: drop the car tilted onto each side and end; the wheels
    /// that touch first are the low ones.
    #[test]
    fn wheel_names_match_rocketsim() {
        if setup().is_none() {
            return;
        }
        for (pitch, roll, low) in [(0.0, 0.6, "right"), (0.0, -0.6, "left"), (0.5, 0.0, "back"), (-0.5, 0.0, "front")] {
            let (mut arena, car) = kickoff_arena(Spawn::Center, &user_controls());
            let mut s = arena.pin_mut().get_car(car);
            s.pos = Vec3::new(1500.0, -1500.0, 120.0); // clear of the ball
            s.rot_mat = Angle { yaw: 0.0, pitch, roll }.to_rotmat();
            s.is_on_ground = false;
            s.wheels_with_contact = [false; 4];
            arena.pin_mut().set_car(car, s).unwrap();
            let fc = frame_car(&s);
            // Which side is down is read from the car's axes, not assumed
            // from the angle convention.
            let low = match low {
                "right" | "left" if fc.right[2] < 0.0 => "right",
                "right" | "left" => "left",
                _ if fc.forward[2] < 0.0 => "front",
                _ => "back",
            };
            let first = (0..120)
                .find_map(|_| {
                    arena.pin_mut().step(1);
                    let w = arena.pin_mut().get_car(car).wheels_with_contact;
                    w.iter().any(|x| *x).then_some(w)
                })
                .expect("lands");
            let touched: Vec<&str> = (0..4).filter(|&i| first[i]).map(|i| WHEEL_NAMES[i]).collect();
            assert!(!touched.is_empty() && touched.iter().all(|n| n.contains(low)), "{low}: {touched:?}");
        }
    }

    #[test]
    fn kickoff_setup_matches_rl() {
        if setup().is_none() {
            return;
        }
        for spawn in Spawn::ALL {
            let (mut arena, car) = kickoff_arena(spawn, &user_controls());
            let s = arena.pin_mut().get_car(car);
            let ([x, y, z], yaw) = spawn.pose(Team::Blue);
            assert!((s.pos.x - x).abs() < 1e-3 && (s.pos.y - y).abs() < 1e-3 && (s.pos.z - z).abs() < 1e-3);
            assert!((s.rot_mat.forward.y.atan2(s.rot_mat.forward.x) - yaw).abs() < 1e-4);
            assert!((s.boost - KICKOFF_BOOST).abs() < 1e-4);
            assert!(s.is_on_ground && s.wheels_with_contact == [true; 4] && !s.has_jumped);
            let b = arena.pin_mut().get_ball();
            assert_eq!((b.pos.x, b.pos.y, b.pos.z), (0.0, 0.0, crate::kickoff::BALL_REST_Z));
            assert_eq!((b.vel.x, b.vel.y, b.vel.z), (0.0, 0.0, 0.0));
            // Settled: a tick at rest barely moves it.
            arena.pin_mut().step(1);
            let s2 = arena.pin_mut().get_car(car);
            assert!((s2.pos.z - s.pos.z).abs() < 0.05, "{spawn:?} not settled: {} -> {}", s.pos.z, s2.pos.z);
        }
    }

    /// Each spawn's pinned speedflips (fastest and coached), run through the
    /// metrics: the events land where the script put them, it's a proper
    /// speedflip landing within 20° of flat, and the time to ball is the
    /// pinned one.
    #[test]
    fn ideal_speedflips_regression() {
        let Some((map, cfg)) = setup() else { return };
        let cfg = MetricsConfig { max_landing_deg: 20.0, ..cfg };
        let cases = PINNED_TICKS.iter().flat_map(|&(spawn, side, fast, coach)| {
            [("fastest", ideal(spawn, side), fast), ("coached", coached(spawn, side), coach)].map(move |c| (spawn, side, c))
        });
        for (spawn, side, (label, p, ticks)) in cases {
            let (arena, car) = kickoff_arena(spawn, &user_controls());
            let frames = attempt(&arena, car, &p, &map);
            let m = analyze(&frames, &cfg);
            let name = format!("{spawn:?} {side:?} {label}");
            assert_eq!(m.first_jump, Some(p.jump_tick), "{name}");
            let d = m.dodge.unwrap_or_else(|| panic!("{name}: no dodge"));
            assert_eq!((d.tick, d.delay), (p.dodge_tick(), p.dodge_delay), "{name}");
            assert_eq!(d.angle_deg.signum(), side.sign(), "{name}");
            let c = m.cancel.unwrap_or_else(|| panic!("{name}: no cancel"));
            assert_eq!(c.ticks, p.cancel_delay, "{name}");
            assert!(m.cancel_outcome.unwrap().max_pitch_deg < MAX_PITCH_DEG, "{name}");
            let l = m.landing.clone().unwrap_or_else(|| panic!("{name}: no landing"));
            let k = m.contact.unwrap_or_else(|| panic!("{name}: no contact"));
            assert!(l.tick < k.tick && l.angle_deg <= cfg.max_landing_deg, "{name}: {l:?}");
            assert_eq!((m.boost_released, m.throttle_released), (0, 0), "{name}");
            assert_eq!(k.ticks, ticks, "{name}: time to ball");
            assert!(score(&frames, &m, &cfg) < 1000.0, "{name}");
        }
    }

    /// Mirrored spawn and flip: the same time to ball (each pin against its
    /// own mirror image; the left-hand cases are pinned on their own).
    #[test]
    fn mirror_symmetry() {
        let Some((map, cfg)) = setup() else { return };
        for pinned in [ideal, coached] {
            let t = |spawn: Spawn, p: &SpeedflipParams| {
                let (arena, car) = kickoff_arena(spawn, &user_controls());
                analyze(&attempt(&arena, car, p, &map), &cfg).contact.map(|c| c.ticks)
            };
            for spawn in Spawn::ALL {
                for side in [Side::Left, Side::Right] {
                    let p = pinned(spawn, side);
                    let (a, b) = (t(spawn, &p), t(spawn.mirrored(), &p.mirrored()));
                    // offcenter_right's fastest right flip passes the small pad at
                    // (0, -2816) right on RocketSim's pickup edge: its mirror misses
                    // the pad and runs dry, 12 ticks later. Off-centre times are
                    // provisional until they are re-searched on the pad patch
                    // (#47, ideal.rs).
                    if a != b && spawn == Spawn::OffCenterRight && side == Side::Right && p == ideal(spawn, side) {
                        continue;
                    }
                    assert!(a.zip(b).is_some_and(|(a, b)| a.abs_diff(b) <= 1), "{spawn:?} {side:?}: {a:?} vs {b:?}");
                }
            }
        }
    }

    /// Sign conventions the script relies on: air roll right (the user's B /
    /// `roll_right`) rolls the car right (`roll_deg` grows), and a dodge to
    /// the right rolls it right too.
    #[test]
    fn roll_signs() {
        let Some((map, _)) = setup() else { return };
        let air = |pad: ScriptPad, jump_first: bool| {
            let (mut arena, car) = kickoff_arena(Spawn::Center, &user_controls());
            let mut script = vec![ScriptPad { jump: true, ..Default::default() }; 3];
            script.extend(vec![ScriptPad::default(); 5]);
            if jump_first {
                script.push(ScriptPad { jump: true, ..pad });
            }
            script.extend(vec![pad; 20]);
            let frames = run_script(&mut arena, car, &script, &map, script.len() as u32);
            crate::labs::speedflip::metrics::roll_deg(&frames.last().unwrap().car)
        };
        let r = air(ScriptPad { roll_right: true, ..Default::default() }, false);
        assert!(r > 10.0, "air roll right: {r}");
        let r = air(ScriptPad { stick_x: 1.0, ..Default::default() }, true);
        assert!(r > 10.0, "dodge right: {r}");
    }

    /// The user's style: stick up and 15° right with air roll left held from
    /// the jump. The metrics report the stick, the air roll and RL's combined
    /// direction (left) separately, and the air roll's press and release.
    #[test]
    fn air_roll_changes_dodge_direction() {
        let Some((map, cfg)) = setup() else { return };
        let p = SpeedflipParams {
            dodge_angle_deg: -15.0,
            dodge_delay: 14,
            jump_hold: 7,
            preaim: 7,
            cancel_delay: 8,
            cancel_pitch: 1.0,
            cancel_hold: 100,
            cancel_x: 0.0,
            roll_start: -14,
            roll_ticks: 116,
            ..ideal(Spawn::Center, Side::Left)
        };
        assert!(p.valid() && p.roll_at_dodge());
        assert!((p.dodge_direction_deg() - 37.2).abs() < 0.5, "{}", p.dodge_direction_deg());
        let (arena, car) = kickoff_arena(Spawn::Center, &user_controls());
        let m = analyze(&attempt(&arena, car, &p, &map), &cfg);
        let d = m.dodge.expect("dodge");
        assert!(d.stick_angle_deg > 10.0 && d.stick_angle_deg < 20.0, "stick {d:?}");
        assert_eq!(d.roll, -1.0);
        assert!(d.angle_deg < -30.0 && d.angle_deg > -45.0, "direction {d:?}");
        let r = m.air_roll.expect("air roll");
        assert_eq!((r.dir, r.press, r.release), (-1, -14, 102));
        let c = m.cancel.expect("cancel");
        assert_eq!(c.ticks, 8);
        assert!(c.hold >= 90 && c.strength == 1.0, "{c:?}");
    }

    /// The same attempt twice gives the same frames.
    #[test]
    fn deterministic() {
        let Some((map, _)) = setup() else { return };
        let (arena, car) = kickoff_arena(Spawn::Center, &user_controls());
        let p = ideal(Spawn::Center, Side::Right);
        assert_eq!(attempt(&arena, car, &p, &map), attempt(&arena, car, &p, &map));
    }
}
