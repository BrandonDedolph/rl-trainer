//! Running scripted kickoffs in RocketSim, and the search for the ideal
//! speedflip's timing.

use std::sync::Once;

use rocketsim_rs::{
    cxx::UniquePtr,
    sim::{Arena, CarConfig, CarState, Team},
};

use super::metrics::{Frame, FrameCar, FrameInput, MetricsConfig, SpeedflipMetrics, analyze};
use super::script::SpeedflipParams;
use crate::config::Controls;
use crate::input::{InputMap, ScriptPad, rl_dodge_controls};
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
pub fn run_script(
    arena: &mut UniquePtr<Arena>,
    car: u32,
    script: &[ScriptPad],
    map: &InputMap,
    max_ticks: u32,
) -> Vec<Frame> {
    let dz = map.controls().dodge_deadzone;
    let mut frames = Vec::with_capacity(max_ticks as usize);
    let mut state = arena.pin_mut().get_car(car);
    let mut prev_jump = false;
    let mut last_hit = state.ball_hit_info.is_valid.then_some(state.ball_hit_info.tick_count_when_hit);
    for t in 0..max_ticks as usize {
        let pad = script.get(t).copied().unwrap_or_default();
        let input = map.read(&pad);
        let c = rl_dodge_controls(&input, prev_jump, state.is_on_ground, dz);
        prev_jump = c.jump;
        arena.pin_mut().set_car_controls(car, c).expect("car exists");
        arena.pin_mut().step(1);
        state = arena.pin_mut().get_car(car);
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
            break;
        }
    }
    frames
}

/// One attempt from a ready kickoff arena (cloned, so `base` is reusable).
pub fn attempt(base: &Arena, car: u32, params: &SpeedflipParams, map: &InputMap) -> Vec<Frame> {
    let mut arena = base.clone(false);
    run_script(&mut arena, car, &params.script(TIMEOUT_TICKS), map, TIMEOUT_TICKS)
}

/// Search objective, lower is better: time to ball in ticks, minus a little
/// for speed at contact (1 tick per 1000 uu/s, a tie-breaker).
///
/// Degenerate attempts are rejected (+1000) with a graded penalty on top, so
/// the search can climb back: no dodge or cancel; the nose past
/// `flat_pitch_deg` (a front flip); rolling more than [`MAX_ROLL_TRAVEL_DEG`]
/// (a wasted barrel roll); not landed before the touch; landing more than
/// [`MAX_LANDING_ANGLE_DEG`] off flat; all four wheels down more than
/// [`MAX_WHEELS_SPREAD`] ticks after the first; airborne longer than
/// [`MAX_AIRBORNE_TICKS`]. No contact at all scores by the distance left.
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
        penalty += (o.max_pitch_deg - cfg.flat_pitch_deg).max(0.0);
        penalty += (o.roll_travel_deg - MAX_ROLL_TRAVEL_DEG).max(0.0);
    }
    match &m.landing {
        Some(l) if l.tick < contact.tick => {
            penalty += (l.angle_deg - MAX_LANDING_ANGLE_DEG).max(0.0);
            penalty += l.airborne.saturating_sub(MAX_AIRBORNE_TICKS) as f32;
            let spread = l.all_wheels_tick.map_or(30, |t| t - l.tick);
            penalty += spread.saturating_sub(MAX_WHEELS_SPREAD) as f32 * 5.0;
        }
        _ => penalty += 300.0,
    }
    let s = contact.ticks as f32 - contact.speed / 1000.0;
    if penalty > 0.0 { s + 1000.0 + 20.0 * penalty } else { s }
}

/// Rejection limits for [`score`].
pub const MAX_ROLL_TRAVEL_DEG: f32 = 420.0;
pub const MAX_LANDING_ANGLE_DEG: f32 = 10.0;
pub const MAX_WHEELS_SPREAD: u32 = 6;
pub const MAX_AIRBORNE_TICKS: u32 = 150;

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

/// Deterministic coordinate search from `start`: each round tries every value
/// of each parameter's grid (inside the speedflip [`LIMITS`]) with the others
/// fixed and keeps the best, until a round improves nothing (or `rounds` run
/// out). Returns the best and its score.
///
/// [`LIMITS`]: super::script::LIMITS
pub fn optimize(
    base: &Arena,
    car: u32,
    start: SpeedflipParams,
    map: &InputMap,
    cfg: &MetricsConfig,
    rounds: u32,
) -> (SpeedflipParams, f32) {
    type Setter = fn(&mut SpeedflipParams, f32);
    let ticks = |lo: u32, hi: u32| (lo..=hi).map(|v| v as f32).collect::<Vec<f32>>();
    let steps = |lo: f32, hi: f32, step: f32| {
        let n = ((hi - lo) / step).round() as i32;
        (0..=n).map(|i| lo + i as f32 * step).collect::<Vec<f32>>()
    };
    let l = &super::script::LIMITS;
    let dims: Vec<(Vec<f32>, Setter)> = vec![
        (ticks(0, 100), |p, v| p.jump_tick = v as u32),
        (ticks(1, l.max_jump_hold), |p, v| p.jump_hold = v as u32),
        (steps(-1.0, 1.0, 0.1), |p, v| p.jump_yaw = v),
        (ticks(2, l.max_dodge_delay), |p, v| p.dodge_delay = v as u32),
        (steps(l.dodge_angle_deg.0, l.dodge_angle_deg.1, 2.5), |p, v| p.dodge_angle_deg = v),
        (ticks(0, 6), |p, v| p.preaim = v as u32),
        (ticks(1, l.max_cancel_delay), |p, v| p.cancel_delay = v as u32),
        (ticks(l.min_cancel_hold, 140), |p, v| p.cancel_hold = v as u32),
        (steps(-0.5, 0.5, 0.1), |p, v| p.cancel_x = v),
        (ticks(0, 40), |p, v| p.roll_start = v as u32),
        (ticks(0, 140), |p, v| p.roll_ticks = v as u32),
        (steps(-l.max_pre_steer, l.max_pre_steer, 0.05), |p, v| p.steer = v),
        (ticks(0, 100), |p, v| p.steer_ticks = v as u32),
        (steps(-1.0, 1.0, 0.05), |p, v| p.land_steer = v),
        (ticks(40, 200), |p, v| p.land_steer_start = v as u32),
        (ticks(0, 60), |p, v| p.land_steer_ticks = v as u32),
    ];
    let mut best = start;
    let mut best_score = evaluate(base, car, &best, map, cfg);
    for _ in 0..rounds {
        let before = best_score;
        for (grid, set) in &dims {
            for &v in grid {
                let mut p = best;
                set(&mut p, v);
                if p == best {
                    continue;
                }
                let s = evaluate(base, car, &p, map, cfg);
                if s < best_score {
                    (best, best_score) = (p, s);
                }
            }
        }
        if best_score >= before {
            break;
        }
    }
    (best, best_score)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kickoff::KICKOFF_BOOST;
    use crate::labs::speedflip::{
        ideal::{IDEAL_TICKS, ideal},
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

    /// Each spawn's ideal speedflip, run through the metrics: the events land
    /// where the script put them, it's a proper speedflip, and the time to
    /// ball is the pinned one.
    #[test]
    fn ideal_speedflips_regression() {
        let Some((map, cfg)) = setup() else { return };
        for &(spawn, side, ticks) in IDEAL_TICKS {
            let p = ideal(spawn, side);
            let (arena, car) = kickoff_arena(spawn, &user_controls());
            let frames = attempt(&arena, car, &p, &map);
            let m = analyze(&frames, &cfg);
            let name = format!("{spawn:?} {side:?}");
            assert_eq!(m.first_jump, Some(p.jump_tick), "{name}");
            let d = m.dodge.unwrap_or_else(|| panic!("{name}: no dodge"));
            assert_eq!((d.tick, d.delay), (p.dodge_tick(), p.dodge_delay), "{name}");
            assert_eq!(d.angle_deg.signum(), side.sign(), "{name}");
            let c = m.cancel.unwrap_or_else(|| panic!("{name}: no cancel"));
            assert_eq!(c.ticks, p.cancel_delay, "{name}");
            assert!(m.cancel_outcome.unwrap().worked, "{name}");
            let l = m.landing.clone().unwrap_or_else(|| panic!("{name}: no landing"));
            let k = m.contact.unwrap_or_else(|| panic!("{name}: no contact"));
            assert!(l.tick < k.tick && l.angle_deg < 20.0, "{name}: {l:?}");
            assert_eq!((m.boost_released, m.throttle_released), (0, 0), "{name}");
            assert_eq!(k.ticks, ticks, "{name}: time to ball");
            assert!(score(&frames, &m, &cfg) < 1000.0, "{name}");
        }
    }

    /// Mirrored spawn and flip: the same time to ball.
    #[test]
    fn mirror_symmetry() {
        let Some((map, cfg)) = setup() else { return };
        let t = |spawn: Spawn, side: Side| {
            let (arena, car) = kickoff_arena(spawn, &user_controls());
            analyze(&attempt(&arena, car, &ideal(spawn, side), &map), &cfg).contact.map(|c| c.ticks)
        };
        for spawn in [Spawn::DiagonalRight, Spawn::OffCenterRight, Spawn::Center] {
            for side in [Side::Left, Side::Right] {
                let (a, b) = (t(spawn, side), t(spawn.mirrored(), side.other()));
                assert!(a.zip(b).is_some_and(|(a, b)| a.abs_diff(b) <= 1), "{spawn:?} {side:?}: {a:?} vs {b:?}");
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

    /// The same attempt twice gives the same frames.
    #[test]
    fn deterministic() {
        let Some((map, _)) = setup() else { return };
        let (arena, car) = kickoff_arena(Spawn::Center, &user_controls());
        let p = ideal(Spawn::Center, Side::Right);
        assert_eq!(attempt(&arena, car, &p, &map), attempt(&arena, car, &p, &map));
    }
}
