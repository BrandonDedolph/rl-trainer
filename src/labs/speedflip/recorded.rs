//! Speedflip attempts recorded in the real game with RLCal (see
//! calibration/tests/SPEEDFLIP_CAPTURE.md): conversion to metric [`Frame`]s,
//! and a [`SpeedflipParams`] seed read off an attempt so the ideal ghost can
//! be fitted to the player's best one.

use super::metrics::{Frame, FrameCar, FrameInput, SpeedflipMetrics};
use super::script::{LIMITS, Side, SpeedflipParams};
use crate::kickoff::Spawn;
use crate::rlcal::{Recording, axes_from_quat};

/// The spawn a capture test was run from, by its name
/// (`speedflip_manual_<spawn>_NN` or `speedflip_<spawn>_<side>`).
pub fn spawn_from_name(name: &str) -> Option<Spawn> {
    // Longest names first: "diag_right" before a shorter match.
    let mut all = Spawn::ALL;
    all.sort_by_key(|s| std::cmp::Reverse(s.name().len()));
    all.into_iter().find(|s| name.contains(s.name()))
}

/// The attempt as metric frames: frame `i` is row `i`'s input with row
/// `i + 1`'s state (the state after that tick). Wheel contacts are in the
/// game's own wheel order, which isn't checked against [`super::metrics::WHEEL_NAMES`]
/// yet (a tilted drop in game would settle it).
pub fn frames(rec: &Recording) -> Vec<Frame> {
    (0..rec.rows.len().saturating_sub(1))
        .map(|i| {
            let t = rec.input(i);
            let c = t.controls;
            let r = &rec.rows[i + 1];
            let [forward, right, up] = axes_from_quat(r["qx"], r["qy"], r["qz"], r["qw"]);
            let wheel = |k: usize| r.get(&format!("w{k}_contact")).is_some_and(|v| *v > 0.0);
            Frame {
                input: FrameInput {
                    throttle: c.throttle,
                    steer: c.steer,
                    pitch: c.pitch,
                    yaw: c.yaw,
                    roll: c.roll,
                    jump: c.jump,
                    boost: c.boost,
                    handbrake: c.handbrake,
                    dodge_forward: t.dodge.forward,
                    dodge_right: t.dodge.right,
                    dodge_roll: t.dodge.roll,
                },
                car: FrameCar {
                    pos: [r["x"], r["y"], r["z"]],
                    vel: [r["vx"], r["vy"], r["vz"]],
                    ang_vel: [r["avx"], r["avy"], r["avz"]],
                    forward,
                    right,
                    up,
                    on_ground: r["on_ground"] != 0.0,
                    wheels: [wheel(0), wheel(1), wheel(2), wheel(3)],
                    boost: r["boost_amount"] * 100.0,
                },
                ball_touch: rec.touched(i + 1),
            }
        })
        .collect()
}

/// A raw stick value giving `v` after a per-axis deadzone `dz` (the inverse
/// of `input::deadzone`), so a recorded (post-deadzone) stick can be scripted.
pub fn undeadzone(v: f32, dz: f32) -> f32 {
    if v == 0.0 { 0.0 } else { v.signum() * (dz + v.abs() * (1.0 - dz)) }
}

/// Script parameters read off an attempt: where its jump, dodge, cancel, air
/// roll and steering happened, clamped into the speedflip limits. `None`
/// without a jump and a dodge. A seed for [`super::sim::optimize`].
pub fn seed_params(frames: &[Frame], m: &SpeedflipMetrics, controller_deadzone: f32) -> Option<SpeedflipParams> {
    let j = m.first_jump? as usize;
    let d = m.dodge?;
    let side = if d.angle_deg < 0.0 { Side::Left } else { Side::Right };
    let s = side.sign();
    let run = |from: usize, f: &dyn Fn(&Frame) -> bool| frames[from.min(frames.len())..].iter().take_while(|x| f(x)).count() as u32;
    let stick_x = |f: &Frame| undeadzone(f.input.dodge_right, controller_deadzone);

    let jump_hold = run(j, &|f| f.input.jump).clamp(1, LIMITS.max_jump_hold);
    let dodge_delay = d.delay.clamp(jump_hold + 1, LIMITS.max_dodge_delay);
    let dt = d.tick as usize;
    let preaim = (1..=dt.saturating_sub(j))
        .take_while(|k| frames[dt - k].input.dodge_forward > 0.5)
        .count() as u32;
    let cancel_delay = m.cancel.map_or(2, |c| c.ticks).clamp(1, LIMITS.max_cancel_delay);
    let ct = dt + cancel_delay as usize;
    let cancel_hold = run(ct, &|f| f.input.pitch > 0.5).max(LIMITS.min_cancel_hold);
    let held: Vec<f32> = frames[ct.min(frames.len())..].iter().take(cancel_hold as usize).map(stick_x).collect();
    let cancel_x = (held.iter().sum::<f32>() / held.len().max(1) as f32 * s).clamp(-0.5, 0.5);

    // Air roll: held at the dodge (back to its press), else the first press after it.
    let held_at = |i: usize| frames.get(i).is_some_and(|f| f.input.dodge_roll != 0.0 || f.input.roll != 0.0 && i > dt);
    let (roll_dir, roll_start, roll_ticks) = match (dt..frames.len()).find(|&i| held_at(i)) {
        Some(mut i) => {
            let sign = if frames[i].input.dodge_roll != 0.0 { frames[i].input.dodge_roll } else { frames[i].input.roll };
            while i > j && frames[i - 1].input.dodge_roll != 0.0 {
                i -= 1;
            }
            let n = run(i, &|f| f.input.dodge_roll != 0.0 || f.input.roll != 0.0);
            (if sign * s > 0.0 { 1 } else { -1 }, i as i32 - dt as i32, n)
        }
        None => (0, 0, 0),
    };

    // Stick x during the first jump, until the stick goes to the dodge.
    let during: Vec<f32> = frames[j..dt - preaim.min((dt - j) as u32) as usize].iter().map(stick_x).collect();
    let jump_yaw = (during.iter().sum::<f32>() / during.len().max(1) as f32 * s).clamp(-1.0, 1.0);

    // Pre-angle: the stick x before the jump.
    let before: Vec<f32> = frames[..j].iter().map(stick_x).collect();
    let steer_ticks = before.iter().rposition(|x| *x != 0.0).map_or(0, |i| i as u32 + 1);
    let nonzero: Vec<f32> = before.iter().copied().filter(|x| *x != 0.0).collect();
    let steer = (nonzero.iter().sum::<f32>() / nonzero.len().max(1) as f32 * s).clamp(-LIMITS.max_pre_steer, LIMITS.max_pre_steer);

    // After landing: the first stretch of steering.
    let after = m.landing.as_ref().map_or(frames.len(), |l| l.tick as usize);
    let (land_steer, land_steer_start, land_steer_ticks) = match (after..frames.len()).find(|&i| stick_x(&frames[i]) != 0.0) {
        Some(i) => {
            let n = run(i, &|f| stick_x(f) != 0.0);
            let mean = frames[i..i + n as usize].iter().map(stick_x).sum::<f32>() / n as f32;
            (mean * s, i as u32, n)
        }
        None => (0.0, 120, 0),
    };

    Some(SpeedflipParams {
        side,
        steer,
        steer_ticks: steer_ticks.min(j as u32),
        jump_tick: j as u32,
        jump_hold,
        jump_yaw,
        preaim: preaim.min(dodge_delay - jump_hold),
        dodge_delay,
        dodge_angle_deg: (d.stick_angle_deg * s).clamp(LIMITS.dodge_angle_deg.0, LIMITS.dodge_angle_deg.1),
        cancel_delay,
        cancel_pitch: 1.0,
        cancel_hold,
        cancel_release: 0,
        cancel_x,
        roll_dir,
        roll_start,
        roll_ticks,
        land_steer,
        land_steer_start,
        land_steer_ticks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::deadzone;
    use crate::labs::speedflip::ideal::starting_point;
    use crate::labs::speedflip::metrics::{MetricsConfig, analyze};

    #[test]
    fn names() {
        assert_eq!(spawn_from_name("speedflip_manual_diag_right_03"), Some(Spawn::DiagonalRight));
        assert_eq!(spawn_from_name("speedflip_offcenter_left_left"), Some(Spawn::OffCenterLeft));
        assert_eq!(spawn_from_name("speedflip_center_right"), Some(Spawn::Center));
        assert_eq!(spawn_from_name("flip_front"), None);
    }

    #[test]
    fn undeadzone_inverts() {
        for v in [0.0, 0.3, -0.7, 1.0] {
            assert!((deadzone(undeadzone(v, 0.05), 0.05) - v).abs() < 1e-6);
        }
    }

    /// A scripted attempt (made by hand, no physics) reads back to its own
    /// parameters.
    #[test]
    fn seed_reads_script_back() {
        let p = SpeedflipParams { cancel_x: 0.2, roll_start: 3, roll_ticks: 30, steer_ticks: 0, ..starting_point(Side::Left) };
        let map = crate::input::InputMap::scripted(crate::labs::speedflip::sim::user_controls());
        let mut frames: Vec<Frame> = p
            .script(200)
            .iter()
            .map(|pad| {
                let t = map.read(pad);
                let c = t.controls;
                Frame {
                    input: FrameInput {
                        throttle: c.throttle,
                        steer: c.steer,
                        pitch: c.pitch,
                        yaw: c.yaw,
                        roll: c.roll,
                        jump: c.jump,
                        boost: c.boost,
                        handbrake: c.handbrake,
                        dodge_forward: t.dodge.forward,
                        dodge_right: t.dodge.right,
                        dodge_roll: t.dodge.roll,
                    },
                    car: FrameCar { on_ground: true, wheels: [true; 4], up: [0.0, 0.0, 1.0], ..Default::default() },
                    ball_touch: false,
                }
            })
            .collect();
        // In the air from the jump until tick 150.
        for f in &mut frames[p.jump_tick as usize + 1..150] {
            f.car.on_ground = false;
            f.car.wheels = [false; 4];
        }
        let m = analyze(&frames, &MetricsConfig::default());
        let q = seed_params(&frames, &m, 0.05).unwrap();
        assert_eq!(q.side, Side::Left);
        assert_eq!((q.jump_tick, q.jump_hold, q.dodge_delay, q.preaim), (p.jump_tick, p.jump_hold, p.dodge_delay, p.preaim));
        assert!((q.dodge_angle_deg - p.dodge_angle_deg).abs() < 1.5, "{}", q.dodge_angle_deg);
        assert_eq!((q.cancel_delay, q.cancel_hold), (p.cancel_delay, p.cancel_hold));
        assert!((q.cancel_x - 0.2).abs() < 0.02, "{}", q.cancel_x);
        assert_eq!((q.roll_dir, q.roll_start, q.roll_ticks), (p.roll_dir, p.roll_start, p.roll_ticks));
        assert!((q.jump_yaw - p.jump_yaw).abs() < 0.02, "{}", q.jump_yaw);
    }
}
