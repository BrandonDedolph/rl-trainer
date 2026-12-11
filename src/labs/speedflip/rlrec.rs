//! Speedflips in the trainer's own recordings (M2 `.rlrec`, [`crate::record`]):
//! metric [`Frame`]s, speedflips found with M2's event markers, each one
//! measured as [`SpeedflipParams`] (from the raw pad: what the hands did), and
//! its inputs from the first jump on, ready to transplant onto a kickoff.
//!
//! Free play has no kickoff, so the user's flips are timed by transplanting
//! them: a kickoff from RL's spawn, a scripted pre-jump phase (throttle and
//! boost from go, a pre-steer, the jump tick: searched, since the data
//! doesn't have it), then the user's own pad tick for tick from the first
//! jump, then [`super::sim::run_script`]'s ball chase after landing.

use rocketsim_rs::sim::{Arena, CarControls};

use super::metrics::{Frame, FrameCar, FrameInput};
use super::script::{Side, SpeedflipParams};
use super::sim::{TIMEOUT_TICKS, kickoff_arena, run_script, run_script_observed};
use crate::config::Controls as InputControls;
use crate::input::{InputMap, ScriptPad};
use crate::kickoff::Spawn;
use crate::record::{self, RawPad, events, resim};

/// Ticks kept after the first jump (2 s: past every landing in the user's data).
pub const HORIZON: usize = 240;
/// Ticks of the attempt kept before the first jump.
pub const LEAD: usize = 30;

/// A metric frame from an M2 frame (its controls ran during that tick; its
/// state is after it).
pub fn frame(f: &record::Frame) -> Frame {
    let c = &f.input.controls;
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
            dodge_forward: f.input.dodge[0],
            dodge_right: f.input.dodge[1],
            dodge_roll: f.input.dodge[2],
        },
        car: FrameCar {
            pos: f.car.pos,
            vel: f.car.vel,
            ang_vel: f.car.ang_vel,
            forward: f.car.rot[0],
            right: f.car.rot[1],
            up: f.car.rot[2],
            on_ground: f.car.is_on_ground,
            wheels: f.car.wheels_with_contact,
            boost: f.car.boost,
        },
        ball_touch: false,
    }
}

/// Metric frames for M2 frames `from..to` (ball touches from the car's hit
/// info, as M2 marks them).
pub fn frames(rec: &record::Recording, from: usize, to: usize) -> Vec<Frame> {
    let mut last = rec.frames[from.saturating_sub(1)].car.ball_hit;
    (from..to.min(rec.frames.len()))
        .map(|k| {
            let mut out = frame(&rec.frames[k]);
            let h = rec.frames[k].car.ball_hit;
            out.ball_touch = h.is_valid && (!last.is_valid || h.tick_count_when_hit != last.tick_count_when_hit);
            last = h;
            out
        })
        .collect()
}

/// The player's pad on an M2 frame, as a script (sticks and triggers raw,
/// before deadzones). `None` with free air roll, which a [`ScriptPad`] can't
/// hold (the user has it unbound).
pub fn script_pad(raw: &RawPad) -> Option<ScriptPad> {
    let on = |b: u8| raw.buttons & b != 0;
    (!on(RawPad::AIR_ROLL)).then_some(ScriptPad {
        stick_x: raw.steer,
        stick_y: raw.pitch,
        throttle: raw.throttle,
        reverse: raw.reverse,
        jump: on(RawPad::JUMP),
        boost: on(RawPad::BOOST),
        handbrake: on(RawPad::POWERSLIDE),
        roll_left: on(RawPad::AIR_ROLL_LEFT),
        roll_right: on(RawPad::AIR_ROLL_RIGHT),
    })
}

/// The input rules the recording was made with.
pub fn input_map(rec: &record::Recording) -> InputMap {
    let s = &rec.header.input;
    InputMap::scripted(InputControls {
        steering_sensitivity: s.steering_sensitivity,
        aerial_sensitivity: s.aerial_sensitivity,
        controller_deadzone: s.controller_deadzone,
        dodge_deadzone: s.dodge_deadzone,
    })
}

/// A speedflip found in a recording.
#[derive(Debug, Clone)]
pub struct Found {
    /// M2 frame of the window's first tick ([`LEAD`] before the jump).
    pub start: usize,
    /// M2 frames of the jump, dodge and cancel markers.
    pub jump: usize,
    pub dodge: usize,
    pub cancel: usize,
    /// The side RL dodged to (stick plus air roll).
    pub side: Side,
    /// The window (to the next jump or [`HORIZON`] after this one) as metric frames.
    pub frames: Vec<Frame>,
}

/// Speedflip-like sequences, by M2's markers: a jump from the ground, a
/// forward diagonal dodge 15–60° off forward (RL's direction, air roll
/// included) within 30 ticks, cancelled within 20 ticks.
pub fn find(rec: &record::Recording) -> Vec<Found> {
    let markers = events::detect(&rec.frames);
    let mut out = Vec::new();
    for (i, m) in markers.iter().enumerate() {
        if m.event != events::Event::Jump || m.frame < LEAD + 1 {
            continue;
        }
        let j = m.frame;
        let rest = &markers[i + 1..];
        let Some((d, fwd, right)) = rest.iter().take_while(|n| n.frame <= j + 30).find_map(|n| match n.event {
            events::Event::Dodge { forward, right } => Some((n.frame, forward, right)),
            _ => None,
        }) else {
            continue;
        };
        let angle = right.atan2(fwd).to_degrees();
        if fwd <= 0.0 || !(15.0..=60.0).contains(&angle.abs()) {
            continue;
        }
        let Some(c) = rest.iter().find_map(|n| match n.event {
            events::Event::Cancel { ticks_after_dodge, .. } if n.frame > d && ticks_after_dodge <= 20 => Some(n.frame),
            _ => None,
        }) else {
            continue;
        };
        if c > d + 20 {
            continue;
        }
        let next_jump = rest.iter().find(|n| n.event == events::Event::Jump && n.frame > c).map_or(usize::MAX, |n| n.frame);
        let start = j - LEAD;
        let end = (j + HORIZON + 1).min(next_jump).min(rec.frames.len());
        out.push(Found {
            start,
            jump: j,
            dodge: d,
            cancel: c,
            side: if angle < 0.0 { Side::Left } else { Side::Right },
            frames: frames(rec, start, end),
        });
    }
    out
}

/// What the user did on one speedflip, measured from the raw pad.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measured {
    /// Jump, dodge, stick angle, cancel and air roll as script parameters
    /// (pre-jump fields zero: free play doesn't have them).
    pub params: SpeedflipParams,
    /// Ticks without boost / under full throttle from the jump to the landing.
    pub boost_off: u32,
    pub throttle_off: u32,
    /// Landing (3+ wheels) ticks after the dodge, the car's up.z and roll
    /// (degrees, + = right side down) there.
    pub land_after_dodge: Option<u32>,
    pub land_up_z: f32,
    pub land_roll_deg: f32,
    /// Mean raw stick x and throttle over the 20 ticks after landing.
    pub land_steer: f32,
    pub land_throttle: f32,
    /// RL's dodge direction (stick plus air roll), degrees, + = toward `side`.
    pub direction_deg: f32,
}

/// Measure `found` from the raw pad (stick values before deadzones).
pub fn measure(rec: &record::Recording, found: &Found) -> Measured {
    let f = &rec.frames;
    let raw = |k: usize| f.get(k).map_or(RawPad::default(), |x| x.raw);
    let (j, d, c) = (found.jump, found.dodge, found.cancel);
    let s = found.side.sign();
    let jump_hold = (j..d).take_while(|&k| raw(k).buttons & RawPad::JUMP != 0).count() as u32;
    let stick = raw(d).steer.atan2(raw(d).pitch);
    let preaim = (1..=(d - j))
        .take_while(|&k| {
            let r = raw(d - k);
            r.steer.hypot(r.pitch) > 0.7 && (r.steer.atan2(r.pitch) - stick).abs() < 10f32.to_radians()
        })
        .count() as u32;
    let during: Vec<f32> = (j..d - preaim as usize).map(|k| raw(k).steer).collect();
    let jump_yaw = during.iter().sum::<f32>() / during.len().max(1) as f32 * s;
    // Cancel: stick back at least 0.4 (0.5 pitch after the 0.05 deadzone and
    // 1.35 sensitivity), then the ease back to under 0.1.
    let back = |k: usize| -raw(k).pitch;
    let start = (c.saturating_sub(3)..=c).find(|&k| back(k) >= 0.4).unwrap_or(c);
    let hold = (start..f.len()).take_while(|&k| back(k) >= 0.4).count();
    let release = (start + hold..f.len()).take_while(|&k| back(k) >= 0.1).count();
    let mut held: Vec<f32> = (start..start + hold).map(back).collect();
    held.sort_by(f32::total_cmp);
    let cancel_pitch = held.get(held.len() / 2).copied().unwrap_or(1.0).min(1.0);
    let cancel_x = (start..start + hold).map(|k| raw(k).steer).sum::<f32>() / hold.max(1) as f32 * s;
    // Air roll toward the dodge side: the span (gaps of 2 bridged) held at the
    // dodge, or else the first one after it.
    let bit = if found.side == Side::Left { RawPad::AIR_ROLL_LEFT } else { RawPad::AIR_ROLL_RIGHT };
    let on = |k: usize| raw(k).buttons & bit != 0;
    let (roll_dir, roll_start, roll_ticks) = match (d..d + 60).find(|&k| on(k)) {
        Some(k0) => {
            let mut a = k0;
            while let Some(g) = (1..=3).find(|&g| a >= g && on(a - g)) {
                a -= g;
            }
            let mut b = k0;
            while let Some(g) = (1..=3).find(|&g| on(b + g)) {
                b += g;
            }
            (1, a as i32 - d as i32, (b + 1 - a) as u32)
        }
        None => (0, 0, 0),
    };
    let params = SpeedflipParams {
        side: found.side,
        steer: 0.0,
        steer_ticks: 0,
        jump_tick: 0,
        jump_hold: jump_hold.max(1),
        jump_yaw,
        preaim,
        dodge_delay: (d - j) as u32,
        dodge_angle_deg: stick.to_degrees() * s,
        cancel_delay: (start - d) as u32,
        cancel_pitch,
        cancel_hold: hold as u32,
        cancel_release: release as u32,
        cancel_x,
        roll_dir,
        roll_start,
        roll_ticks,
        land_steer: 0.0,
        land_steer_start: 0,
        land_steer_ticks: 0,
    };
    let three = |k: usize| f[k].car.wheels_with_contact.iter().filter(|w| **w).count() >= 3;
    let land = (d + 1..(d + HORIZON).min(f.len())).find(|&k| three(k));
    let to = land.unwrap_or((d + 130).min(f.len()));
    let boost_off = (j..to).filter(|&k| raw(k).buttons & RawPad::BOOST == 0).count() as u32;
    let throttle_off = (j..to).filter(|&k| raw(k).throttle < 0.99).count() as u32;
    let (mut up_z, mut roll, mut ls, mut lt) = (0.0, 0.0, 0.0, 0.0);
    if let Some(k) = land {
        let r = f[k].car.rot;
        up_z = r[2][2];
        roll = (-r[1][2]).atan2(r[2][2]).to_degrees();
        let n = 20.min(f.len() - k);
        ls = (k..k + n).map(|q| raw(q).steer).sum::<f32>() / n as f32;
        lt = (k..k + n).map(|q| raw(q).throttle).sum::<f32>() / n as f32;
    }
    Measured {
        params,
        boost_off,
        throttle_off,
        land_after_dodge: land.map(|k| (k - d) as u32),
        land_up_z: up_z,
        land_roll_deg: roll,
        land_steer: ls,
        land_throttle: lt,
        direction_deg: params.dodge_direction_deg(),
    }
}

/// The user's pads from the first jump on ([`HORIZON`] ticks), mirrored if
/// `side` isn't the side they flipped to.
pub fn pads_from_jump(rec: &record::Recording, found: &Found, side: Side) -> Vec<ScriptPad> {
    let mirror = side != found.side;
    (found.jump..found.jump + HORIZON)
        .map(|k| {
            let mut p = rec.frames.get(k).and_then(|f| script_pad(&f.raw)).unwrap_or_default();
            if mirror {
                p.stick_x = -p.stick_x;
                (p.roll_left, p.roll_right) = (p.roll_right, p.roll_left);
            }
            p
        })
        .collect()
}

/// The user's flip on a kickoff: `pre`'s pre-jump phase (throttle, boost and
/// pre-steer from go until `pre.jump_tick`), then `pads` from the jump on.
pub fn transplant(base: &Arena, car: u32, pre: &SpeedflipParams, pads: &[ScriptPad], map: &InputMap) -> Vec<Frame> {
    let mut script = pre.script(pre.jump_tick);
    script.extend_from_slice(pads);
    let mut arena = base.clone(false);
    run_script(&mut arena, car, &script, map, TIMEOUT_TICKS)
}

/// Parameter-wise median of measured flips (the user's typical flip as a script).
pub fn median_params(all: &[SpeedflipParams]) -> Option<SpeedflipParams> {
    let mut out = *all.first()?;
    for d in super::sim::dims() {
        let mut v: Vec<f32> = all.iter().map(|p| (d.get)(p)).collect();
        v.sort_by(f32::total_cmp);
        (d.set)(&mut out, v[v.len() / 2]);
    }
    let mut roll: Vec<i8> = all.iter().map(|p| p.roll_dir).collect();
    roll.sort();
    out.roll_dir = roll[roll.len() / 2];
    Some(out)
}

/// Ticks a simulated kickoff recording runs on after the touch (1.5 s: the
/// ball's flight off the hit).
pub const AFTER_TOUCH: u32 = 180;

/// The input settings a recording stores, for the scripted `controls`.
pub fn input_settings(controls: &InputControls) -> record::InputSettings {
    record::InputSettings {
        steering_sensitivity: controls.steering_sensitivity,
        aerial_sensitivity: controls.aerial_sensitivity,
        controller_deadzone: controls.controller_deadzone,
        dodge_deadzone: controls.dodge_deadzone,
        trigger_deadzone: crate::input::TRIGGER_DEADZONE,
        bindings: Vec::new(),
    }
}

/// A kickoff run in RocketSim as an M2 recording (`.rlrec`), so the replay
/// can show it (and a ghost of it) with the live app's markers.
///
/// The lab's kickoff ([`kickoff_arena`]: RL's spawn, the ball at rest on the
/// centre spot, the 3 s countdown with the car held), then the live app's
/// reset steps (`resim::snap`, the arena tick count restarted at 0) so
/// frame 0 is a state the recording reproduces exactly. Frame 0 is "go":
/// frame `k` holds tick `k - 1` of `script`, run through
/// [`run_script_observed`] (the lab's input rules and its ball chase after
/// landing) and captured as the live app captures a tick, until
/// [`AFTER_TOUCH`] ticks past the touch.
///
/// Re-simulates bit for bit (`record::resim::resimulate`).
pub fn kickoff_recording(spawn: Spawn, script: &[ScriptPad], map: &InputMap) -> record::Recording {
    let controls = map.controls().clone();
    let (mut arena, car) = kickoff_arena(spawn, &controls);
    resim::snap(arena.pin_mut(), car);
    arena.pin_mut().reset_tick_count();
    let cfg = arena.get_car_config(car);
    let header = record::Header {
        start: record::Start::Kickoff,
        end: record::End::Open,
        pads: resim::pads(&arena),
        ..record::Header::new(record::Kind::Scripted, record::CarInfo::new("Octane", &cfg), input_settings(&controls))
    };
    let first = resim::capture(arena.pin_mut(), car, CarControls::default(), Default::default(), Default::default());
    let mut frames = vec![first];
    run_script_observed(&mut arena, car, script, map, TIMEOUT_TICKS, AFTER_TOUCH, |a, pad, input, c| {
        let mut f = resim::capture(a, car, c, input.into(), map.raw(pad));
        f.tick = frames.len() as u32;
        frames.push(f);
    });
    record::Recording { header, frames }
}

/// [`kickoff_recording`] of a scripted flip.
pub fn params_recording(spawn: Spawn, p: &SpeedflipParams, map: &InputMap) -> record::Recording {
    kickoff_recording(spawn, &p.script(TIMEOUT_TICKS), map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::labs::speedflip::{
        ideal::{coached, ideal},
        metrics::{MetricsConfig, analyze},
        sim::{attempt, init_rocketsim, user_controls},
    };
    use crate::record::events::Event;

    /// Simulated kickoff recordings: they re-simulate bit for bit, survive a
    /// save and load, carry the live app's markers where the lab's metrics
    /// put the events, and are the lab's own attempt tick for tick.
    #[test]
    fn simulated_kickoffs_resimulate_exactly() {
        if !init_rocketsim() {
            eprintln!("skipping: no collision meshes");
            return;
        }
        let map = InputMap::scripted(user_controls());
        let cfg = MetricsConfig { dodge_deadzone: 0.40, ..Default::default() };
        let user_style = SpeedflipParams { jump_tick: 60, dodge_angle_deg: -17.0, cancel_delay: 8, ..coached(Spawn::Center, Side::Left) };
        for (name, p) in [("coached", coached(Spawn::Center, Side::Left)), ("fastest", ideal(Spawn::Center, Side::Left)), ("user-like", user_style)] {
            let rec = params_recording(Spawn::Center, &p, &map);
            assert_eq!(record::resim::first_divergence(&rec.frames, &record::resim::resimulate(&rec)), None, "{name}");
            let back = record::Recording::from_bytes(&rec.to_bytes().unwrap()).unwrap();
            assert_eq!(back, rec, "{name}");

            // The lab's attempt: the same states from go to the touch.
            let (arena, car) = kickoff_arena(Spawn::Center, &user_controls());
            let lab = attempt(&arena, car, &p, &map);
            let ours = frames(&rec, 1, rec.frames.len());
            assert!(ours.len() >= lab.len() + AFTER_TOUCH as usize, "{name}: runs on past the touch");
            for (i, (a, b)) in lab.iter().zip(&ours).enumerate() {
                let d = (0..3).map(|k| (a.car.pos[k] - b.car.pos[k]).abs()).fold(0.0, f32::max);
                assert!(d < 0.01, "{name}: tick {i} off by {d} uu");
            }
            let (m, ml) = (analyze(&ours, &cfg), analyze(&lab, &cfg));
            assert_eq!(m.contact.map(|c| c.tick), ml.contact.map(|c| c.tick), "{name}");

            // Markers: jump, dodge, cancel, touch, on the frames the metrics say.
            let markers = events::detect(&rec.frames);
            let at = |e: fn(&Event) -> bool| markers.iter().find(|x| e(&x.event)).map(|x| x.frame);
            assert_eq!(at(|e| *e == Event::Jump), m.first_jump.map(|t| t as usize + 1), "{name}");
            assert_eq!(at(|e| matches!(e, Event::Dodge { .. })), m.dodge.map(|d| d.tick as usize + 1), "{name}");
            assert_eq!(at(|e| matches!(e, Event::Cancel { .. })), m.cancel.map(|c| c.tick as usize + 1), "{name}");
            assert_eq!(at(|e| *e == Event::Touch), m.contact.map(|c| c.tick as usize + 1), "{name}");
            assert_eq!(rec.header.start, record::Start::Kickoff);
            assert_eq!(rec.frames[0].arena_tick, 0);
        }
    }
}
