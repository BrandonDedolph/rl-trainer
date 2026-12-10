//! Speedflip metrics (brief §8): pure functions over a per-tick attempt.
//!
//! # Input format
//!
//! An attempt is a slice of [`Frame`]s, one per 120 Hz tick, starting at "go":
//! `frames[i]` holds the input applied on tick `i` and the car's state *after*
//! that tick. Before tick 0 the car sits at its spawn, on its wheels. Any
//! recording (M2's, an RLCal in-game recording) can be adapted to this by
//! filling these fields; nothing here depends on RocketSim.
//!
//! - [`FrameInput`]: the controls the car was given, after the input rules
//!   (deadzone, quantization, sensitivity; `rl_trainer::input`), plus RL's
//!   dodge stick (quantized, unscaled `DodgeInput`), which decides and aims
//!   dodges.
//! - [`FrameCar`]: rigid-body state and contacts.
//! - `ball_touch`: the car touched the ball during this tick.
//!
//! # Definitions
//!
//! Ticks are counted from go (tick 0 is the first tick inputs act); times in
//! ms are ticks × 1000/120.
//!
//! - **First jump**: the first tick jump is pressed (rising edge) with the car
//!   on the ground.
//! - **Steer before the jump**: mean and peak steer over ticks `0..first_jump`,
//!   and how far the car's heading turned by then (degrees, + = right).
//! - **Dodge**: the next jump press in the air whose dodge stick passes the
//!   dodge deadzone (|forward| + |right| + |roll| ≥ deadzone, RL's rule). A press under
//!   it is a double jump and is reported as such. **Dodge delay** = dodge tick −
//!   first jump tick. Three numbers, because the air-roll button is part of
//!   RL's dodge input (`DodgeInput`: right + roll): the **stick angle** =
//!   atan2(right, forward) of the stick alone; the **air roll** at the press
//!   (-1 left, +1 right, 0 none); and the **dodge direction** =
//!   atan2(right + roll, forward), where the car actually dodges. 0° =
//!   straight forward, + = right; as a clock face, 12 is forward, 1 o'clock
//!   is 30° right, 11 o'clock 30° left. A stick 15° right with air roll left
//!   held is a dodge 37° left.
//! - **Air roll**: the roll input around the dodge: its sign, the tick it was
//!   pressed and the tick it was released, relative to the dodge (negative =
//!   before), held without a gap of more than 2 ticks.
//! - **Cancel**: the first tick after the dodge whose pitch control opposes the
//!   dodge's pitch rotation by at least `cancel_min_pitch` (forward dodge:
//!   pitch > 0, stick back; RL and RocketSim then scale the dodge's pitch torque
//!   by 1 − |pitch|). **Cancel ticks** = cancel tick − dodge tick.
//!   **Cancel hold** = ticks from the cancel until the pitch drops under
//!   `cancel_min_pitch`; **cancel release** = ticks from then until it's
//!   back under 0.1 (0 = let go at once). **Cancel strength** = the mean
//!   |pitch| over the hold.
//! - **Did the cancel work**: the car's pitch (nose angle above the horizon)
//!   from the cancel to the landing. The cancel worked if the nose never went
//!   past `flat_pitch_deg` either way, i.e. the car stayed flat instead of
//!   front-flipping. The roll is reported too: its value at landing and the
//!   roll travel from the dodge to the landing (sum of per-tick |change|). In
//!   RL and RocketSim the dodge's roll torque isn't cancelled and outweighs air
//!   control for the 0.65 s the dodge torque lasts, so a speedflip rolls the
//!   car about a turn; air roll and timing decide how flat it comes down.
//! - **Landing**: the first tick after takeoff with any wheel touching.
//!   **Ticks airborne** = landing tick − first jump tick. **Landing angle** =
//!   angle between the car's up and world up at that tick, with its pitch and
//!   roll parts. **Wheel contact order**: which wheels touched first, in groups
//!   of wheels that touched on the same tick (RocketSim's wheel order, see
//!   [`WHEEL_NAMES`]), until all four touch or 30 ticks pass, and the tick
//!   all four touch.
//! - **Boost / throttle released**: ticks before the ball contact (or the end)
//!   without boost, or with throttle under `full_throttle`.
//! - **Result**: **time to ball** = ticks from go until the first ball touch
//!   (the touch on tick `i` counts as `i + 1` ticks); **speed at contact** =
//!   the car's speed going into the touch (state before the touching tick).

/// Controls applied on one tick. Pitch, yaw and roll are the sensitivity-scaled
/// values the car gets (pitch + = nose up, i.e. stick back).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FrameInput {
    pub throttle: f32,
    pub steer: f32,
    pub pitch: f32,
    pub yaw: f32,
    pub roll: f32,
    pub jump: bool,
    pub boost: bool,
    pub handbrake: bool,
    /// RL's dodge stick: quantized, before sensitivity; + = forward / right.
    pub dodge_forward: f32,
    pub dodge_right: f32,
    /// Roll as the dodge reads it (quantized, unscaled; + = right).
    pub dodge_roll: f32,
}

/// Car state after a tick. World axes are RL's (uu, Z up); `forward`, `right`
/// and `up` are the car's unit axes in world space.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FrameCar {
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub ang_vel: [f32; 3],
    pub forward: [f32; 3],
    pub right: [f32; 3],
    pub up: [f32; 3],
    pub on_ground: bool,
    /// Per wheel, in [`WHEEL_NAMES`] order.
    pub wheels: [bool; 4],
    pub boost: f32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Frame {
    pub input: FrameInput,
    pub car: FrameCar,
    pub ball_touch: bool,
}

/// RocketSim's wheel order (`wheels_with_contact`): front pair first, odd =
/// left; checked against RocketSim by a test (the car dropped tilted onto each
/// side and end).
pub const WHEEL_NAMES: [&str; 4] = ["front-right", "front-left", "back-right", "back-left"];

pub const TICK_MS: f32 = 1000.0 / 120.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MetricsConfig {
    /// RL's dodge deadzone (the user's: 0.40).
    pub dodge_deadzone: f32,
    /// Pitch (scaled, 0..1) that counts as pulling the stick back.
    pub cancel_min_pitch: f32,
    /// The cancel worked if |pitch| stayed under this until landing.
    pub flat_pitch_deg: f32,
    /// Throttle at or above this counts as held.
    pub full_throttle: f32,
    /// The lab's proper-flip check (`sim::score`): the first wheel contact
    /// no more than this off flat.
    pub max_landing_deg: f32,
}

impl Default for MetricsConfig {
    fn default() -> Self {
        Self { dodge_deadzone: 0.40, cancel_min_pitch: 0.5, flat_pitch_deg: 30.0, full_throttle: 0.99, max_landing_deg: 40.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SteerBeforeJump {
    /// Mean steer over the ticks before the jump (+ = right).
    pub mean: f32,
    /// Largest |steer| before the jump.
    pub peak: f32,
    /// Heading change from go to the jump, degrees (+ = turned right).
    pub heading_deg: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dodge {
    pub tick: u32,
    /// Ticks from the first jump to the dodge.
    pub delay: u32,
    /// RL's dodge direction (stick plus air roll), degrees off forward (+ = right).
    pub angle_deg: f32,
    /// The stick alone, degrees off forward (+ = right).
    pub stick_angle_deg: f32,
    /// The air-roll input in the dodge (-1 left .. +1 right).
    pub roll: f32,
    /// The same as a clock face: 12 = forward, 3 = right (fractional hours).
    pub clock: f32,
}

/// The air roll around the dodge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AirRoll {
    /// -1 left, +1 right.
    pub dir: i8,
    /// Ticks relative to the dodge (negative = before it).
    pub press: i32,
    pub release: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cancel {
    pub tick: u32,
    /// Ticks from the dodge to the cancel.
    pub ticks: u32,
    /// |pitch| on the cancel tick: 1 cancels the dodge's pitch rotation fully.
    pub strength: f32,
    /// Mean |pitch| over the hold.
    pub mean_strength: f32,
    /// Ticks the pitch stays at `cancel_min_pitch` or more.
    pub hold: u32,
    /// Ticks from the end of the hold until the pitch is under 0.1.
    pub release: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CancelOutcome {
    /// Largest |pitch| from the cancel (or the dodge, with no cancel) to the landing.
    pub max_pitch_deg: f32,
    /// |pitch| stayed under `flat_pitch_deg`.
    pub worked: bool,
    /// How far the car rolled from the dodge to the landing, degrees (sum
    /// of |change| per tick): a speedflip's cancelled diagonal dodge rolls
    /// it about one turn; much more is a wasted barrel roll.
    pub roll_travel_deg: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Landing {
    pub tick: u32,
    /// Ticks from the first jump to the landing.
    pub airborne: u32,
    /// Angle between the car's up and world up, degrees.
    pub angle_deg: f32,
    /// Nose above the horizon, degrees.
    pub pitch_deg: f32,
    /// + = rolled right (right side down), degrees.
    pub roll_deg: f32,
    /// Wheel indices ([`WHEEL_NAMES`]) grouped by the tick they touched.
    pub wheel_order: Vec<Vec<usize>>,
    /// First tick with all four wheels touching (within 30 ticks of landing).
    pub all_wheels_tick: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Contact {
    /// Tick of the touch.
    pub tick: u32,
    /// Time to ball in ticks (tick + 1).
    pub ticks: u32,
    /// Car speed going into the touch, uu/s.
    pub speed: f32,
}

impl Contact {
    pub fn seconds(&self) -> f32 {
        self.ticks as f32 / 120.0
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpeedflipMetrics {
    pub first_jump: Option<u32>,
    pub steer_before_jump: Option<SteerBeforeJump>,
    pub dodge: Option<Dodge>,
    /// The second jump was under the dodge deadzone: a double jump, no dodge.
    pub double_jumped: bool,
    pub cancel: Option<Cancel>,
    pub air_roll: Option<AirRoll>,
    pub cancel_outcome: Option<CancelOutcome>,
    pub landing: Option<Landing>,
    pub boost_released: u32,
    pub throttle_released: u32,
    pub contact: Option<Contact>,
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Nose angle above the horizon, degrees.
pub fn pitch_deg(c: &FrameCar) -> f32 {
    c.forward[2].clamp(-1.0, 1.0).asin().to_degrees()
}

/// Roll, degrees, + = right side down; ±180 = upside down.
pub fn roll_deg(c: &FrameCar) -> f32 {
    (-c.right[2]).atan2(c.up[2]).to_degrees()
}

/// Heading (yaw), degrees, in RL's frame: 0 = +x, 90 = +y.
fn heading_deg(c: &FrameCar) -> f32 {
    c.forward[1].atan2(c.forward[0]).to_degrees()
}

/// Clock-face hour for a stick angle (0° = 12, 30° = 1, -30° = 11).
pub fn clock_face(angle_deg: f32) -> f32 {
    let h = (angle_deg / 30.0).rem_euclid(12.0);
    if h < 0.5 / 60.0 { 12.0 } else { h }
}

/// "11:00"-style clock face (to the nearest 5 minutes).
pub fn clock_label(clock: f32) -> String {
    let total = (clock * 12.0).round() as i32; // 5-minute steps
    let (mut h, m) = (total / 12, (total % 12) * 5);
    if h == 0 {
        h = 12;
    }
    format!("{h}:{m:02}")
}

fn wrap_deg(d: f32) -> f32 {
    (d + 180.0).rem_euclid(360.0) - 180.0
}

/// All the metrics for one attempt.
pub fn analyze(frames: &[Frame], cfg: &MetricsConfig) -> SpeedflipMetrics {
    let on_ground_before = |i: usize| i == 0 || frames[i - 1].car.on_ground;
    let pressed = |i: usize| frames[i].input.jump && (i == 0 || !frames[i - 1].input.jump);

    let first_jump = (0..frames.len()).find(|&i| pressed(i) && on_ground_before(i));
    let steer_before_jump = first_jump.map(|j| {
        let before = &frames[..j];
        let n = before.len().max(1) as f32;
        let ref_car = frames[0].car;
        let at_jump = if j == 0 { ref_car } else { frames[j - 1].car };
        SteerBeforeJump {
            mean: before.iter().map(|f| f.input.steer).sum::<f32>() / n,
            peak: before.iter().map(|f| f.input.steer.abs()).fold(0.0, f32::max),
            // RL's frame is left-handed: turning right raises the heading angle.
            heading_deg: wrap_deg(heading_deg(&at_jump) - heading_deg(&ref_car)),
        }
    });

    // Second jump press in the air.
    let second = first_jump.and_then(|j| (j + 1..frames.len()).find(|&i| pressed(i) && !on_ground_before(i)));
    let mut double_jumped = false;
    let dodge = first_jump.zip(second).and_then(|(j, d)| {
        let inp = frames[d].input;
        if inp.dodge_forward.abs() + inp.dodge_right.abs() + inp.dodge_roll.abs() < cfg.dodge_deadzone {
            double_jumped = true;
            return None;
        }
        // RL aims the dodge at (forward, right + roll).
        let angle = (inp.dodge_right + inp.dodge_roll).atan2(inp.dodge_forward).to_degrees();
        Some(Dodge {
            tick: d as u32,
            delay: (d - j) as u32,
            angle_deg: angle,
            stick_angle_deg: inp.dodge_right.atan2(inp.dodge_forward).to_degrees(),
            roll: inp.dodge_roll,
            clock: clock_face(angle),
        })
    });

    // Air roll: the stretch of roll input held at the dodge, or else the
    // first one after it (gaps up to 2 ticks bridged).
    let air_roll = dodge.and_then(|d| {
        let dt = d.tick as usize;
        let roll = |i: usize| {
            let f = &frames[i].input;
            if f.dodge_roll != 0.0 { f.dodge_roll } else if i > dt && !frames[i].car.on_ground { f.roll } else { 0.0 }
        };
        let start = if roll(dt) != 0.0 { dt } else { (dt..frames.len()).find(|&i| roll(i) != 0.0)? };
        let sign = roll(start).signum();
        let same = |i: usize| roll(i) * sign > 0.0;
        let mut a = start;
        while let Some(k) = (1..=3).find(|&k| a >= k && same(a - k)) {
            a -= k;
        }
        let mut b = start;
        while let Some(k) = (1..=3).find(|&k| b + k < frames.len() && same(b + k)) {
            b += k;
        }
        Some(AirRoll { dir: sign as i8, press: a as i32 - dt as i32, release: b as i32 + 1 - dt as i32 })
    });

    let cancel = dodge.and_then(|d| {
        let fwd = frames[d.tick as usize].input.dodge_forward;
        (d.tick as usize + 1..frames.len()).find_map(|i| {
            let p = frames[i].input.pitch;
            (p * fwd.signum() >= cfg.cancel_min_pitch && fwd != 0.0).then(|| {
                let back = |k: usize| frames[k].input.pitch * fwd.signum();
                let hold = (i..frames.len()).take_while(|&k| back(k) >= cfg.cancel_min_pitch).count();
                let release = (i + hold..frames.len()).take_while(|&k| back(k) >= 0.1).count();
                let mean = (i..i + hold).map(|k| back(k).min(1.0)).sum::<f32>() / hold.max(1) as f32;
                Cancel {
                    tick: i as u32,
                    ticks: i as u32 - d.tick,
                    strength: p.abs().min(1.0),
                    mean_strength: mean,
                    hold: hold as u32,
                    release: release as u32,
                }
            })
        })
    });

    // Landing: the first wheel contact after the car has left the ground.
    let takeoff = first_jump.and_then(|j| (j..frames.len()).find(|&i| !frames[i].car.wheels.iter().any(|w| *w)));
    let landing = first_jump.zip(takeoff).and_then(|(j, t)| {
        let l = (t + 1..frames.len()).find(|&i| frames[i].car.wheels.iter().any(|w| *w))?;
        let c = &frames[l].car;
        let mut order: Vec<Vec<usize>> = Vec::new();
        let mut seen = [false; 4];
        let all_wheels_tick = (l..frames.len().min(l + 30)).find(|&i| frames[i].car.wheels.iter().all(|w| *w));
        for f in frames.iter().skip(l).take(30) {
            let new: Vec<usize> = (0..4).filter(|&w| f.car.wheels[w] && !seen[w]).collect();
            for &w in &new {
                seen[w] = true;
            }
            if !new.is_empty() {
                order.push(new);
            }
            if seen.iter().all(|s| *s) {
                break;
            }
        }
        Some(Landing {
            tick: l as u32,
            airborne: (l - j) as u32,
            angle_deg: c.up[2].clamp(-1.0, 1.0).acos().to_degrees(),
            pitch_deg: pitch_deg(c),
            roll_deg: roll_deg(c),
            wheel_order: order,
            all_wheels_tick: all_wheels_tick.map(|i| i as u32),
        })
    });

    let cancel_outcome = dodge.map(|d| {
        let from = cancel.map_or(d.tick, |c| c.tick) as usize;
        let to = landing.as_ref().map_or(frames.len(), |l| l.tick as usize + 1);
        let max_pitch_deg = frames[from..to.max(from)].iter().map(|f| pitch_deg(&f.car).abs()).fold(0.0, f32::max);
        let dt = d.tick as usize;
        let roll_travel_deg = frames[dt..to.max(dt)]
            .windows(2)
            .map(|w| wrap_deg(roll_deg(&w[1].car) - roll_deg(&w[0].car)).abs())
            .sum();
        CancelOutcome { max_pitch_deg, worked: max_pitch_deg < cfg.flat_pitch_deg, roll_travel_deg }
    });

    let contact = frames.iter().position(|f| f.ball_touch).map(|i| {
        let before = if i == 0 { frames[0].car } else { frames[i - 1].car };
        Contact { tick: i as u32, ticks: i as u32 + 1, speed: dot(before.vel, before.vel).sqrt() }
    });
    let end = contact.map_or(frames.len(), |c| c.tick as usize + 1);
    let boost_released = frames[..end].iter().filter(|f| !f.input.boost).count() as u32;
    let throttle_released = frames[..end].iter().filter(|f| f.input.throttle < cfg.full_throttle).count() as u32;

    SpeedflipMetrics {
        first_jump: first_jump.map(|j| j as u32),
        steer_before_jump,
        dodge,
        double_jumped,
        cancel,
        air_roll,
        cancel_outcome,
        landing,
        boost_released,
        throttle_released,
        contact,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLAT: FrameCar = FrameCar {
        pos: [0.0; 3],
        vel: [0.0, 1000.0, 0.0],
        ang_vel: [0.0; 3],
        forward: [0.0, 1.0, 0.0],
        right: [-1.0, 0.0, 0.0],
        up: [0.0, 0.0, 1.0],
        on_ground: true,
        wheels: [true; 4],
        boost: 33.3,
    };

    fn driving() -> Frame {
        Frame {
            input: FrameInput { throttle: 1.0, boost: true, ..Default::default() },
            car: FLAT,
            ball_touch: false,
        }
    }

    /// A hand-made speedflip: jump at 10, dodge 30° left at 16, cancel at 20,
    /// a pitched-up landing at 60 (back wheels first), touch at 90.
    fn synthetic() -> Vec<Frame> {
        let mut f = vec![driving(); 100];
        for x in &mut f[..10] {
            x.input.steer = 0.2;
        }
        for x in &mut f[10..13] {
            x.input.jump = true;
        }
        for x in &mut f[10..60] {
            x.car.on_ground = false;
            x.car.wheels = [false; 4];
        }
        let (s, c) = (30f32.to_radians().sin(), 30f32.to_radians().cos());
        f[16].input = FrameInput { jump: true, dodge_forward: c, dodge_right: -s, pitch: -c, yaw: -s, ..f[16].input };
        f[17].input.jump = true;
        for x in &mut f[18..20] {
            x.input.pitch = 0.3; // not enough to count
        }
        for x in &mut f[20..55] {
            x.input.pitch = 1.0;
            x.input.dodge_forward = -1.0;
        }
        // Nose up 12° at worst, rolled 8° left at landing.
        f[40].car.forward = [0.0, 12f32.to_radians().cos(), 12f32.to_radians().sin()];
        let r = 8f32.to_radians();
        let tilted = FrameCar { right: [-r.cos(), 0.0, r.sin()], up: [r.sin(), 0.0, r.cos()], ..FLAT };
        f[60].car = FrameCar { wheels: [false, false, true, true], ..tilted };
        f[61].car = FrameCar { wheels: [true, false, true, true], ..tilted };
        f[62].car.wheels = [true; 4];
        for x in &mut f[70..73] {
            x.input.boost = false;
        }
        f[75].input.throttle = 0.5;
        f[89].car.vel = [0.0, 1800.0, 0.0];
        f[90].ball_touch = true;
        f
    }

    #[test]
    fn synthetic_speedflip() {
        let m = analyze(&synthetic(), &MetricsConfig::default());
        assert_eq!(m.first_jump, Some(10));
        let s = m.steer_before_jump.unwrap();
        assert!((s.mean - 0.2).abs() < 1e-6 && (s.peak - 0.2).abs() < 1e-6 && s.heading_deg == 0.0);
        let d = m.dodge.unwrap();
        assert_eq!((d.tick, d.delay), (16, 6));
        assert!((d.angle_deg + 30.0).abs() < 1e-3);
        assert!((d.clock - 11.0).abs() < 1e-3);
        assert_eq!(clock_label(d.clock), "11:00");
        assert!(!m.double_jumped);
        let c = m.cancel.unwrap();
        assert_eq!((c.tick, c.ticks), (20, 4));
        assert_eq!(c.strength, 1.0);
        let o = m.cancel_outcome.unwrap();
        assert!((o.max_pitch_deg - 12.0).abs() < 1e-3 && o.worked);
        let l = m.landing.unwrap();
        assert_eq!((l.tick, l.airborne), (60, 50));
        assert!((l.angle_deg - 8.0).abs() < 1e-3);
        assert!((l.roll_deg + 8.0).abs() < 1e-3, "rolled left: {}", l.roll_deg);
        assert!(l.pitch_deg.abs() < 1e-3);
        assert_eq!(l.wheel_order, vec![vec![2, 3], vec![0], vec![1]]);
        assert_eq!(l.all_wheels_tick, Some(62));
        assert!((o.roll_travel_deg - 8.0).abs() < 1e-3, "{}", o.roll_travel_deg);
        assert_eq!(m.boost_released, 3);
        assert_eq!(m.throttle_released, 1);
        let k = m.contact.unwrap();
        assert_eq!((k.tick, k.ticks), (90, 91));
        assert!((k.speed - 1800.0).abs() < 1e-3);
    }

    #[test]
    fn double_jump_is_not_a_dodge() {
        let mut f = synthetic();
        f[16].input.dodge_forward = 0.2;
        f[16].input.dodge_right = -0.15; // 0.35 < 0.40
        let m = analyze(&f, &MetricsConfig::default());
        assert!(m.double_jumped && m.dodge.is_none() && m.cancel.is_none());
    }

    #[test]
    fn failed_cancel_and_turning() {
        let mut f = synthetic();
        // The nose goes over: a front flip, not a speedflip.
        f[45].car.forward = [0.0, 0.0, -1.0];
        // Turned left before the jump: heading from 90° to 80° (toward +x,
        // which is the car's left when it faces +y).
        let h = 80f32.to_radians();
        f[9].car.forward = [h.cos(), h.sin(), 0.0];
        let m = analyze(&f, &MetricsConfig::default());
        assert!(!m.cancel_outcome.unwrap().worked);
        assert!((m.steer_before_jump.unwrap().heading_deg + 10.0).abs() < 1e-3);
    }

    #[test]
    fn no_events() {
        let f = vec![driving(); 50];
        let m = analyze(&f, &MetricsConfig::default());
        assert!(m.first_jump.is_none() && m.dodge.is_none() && m.landing.is_none() && m.contact.is_none());
        assert_eq!((m.boost_released, m.throttle_released), (0, 0));
        assert!(analyze(&[], &MetricsConfig::default()).contact.is_none());
    }

    #[test]
    fn clock() {
        assert_eq!(clock_face(0.0), 12.0);
        assert!((clock_face(30.0) - 1.0).abs() < 1e-6);
        assert!((clock_face(-45.0) - 10.5).abs() < 1e-6);
        assert_eq!(clock_label(clock_face(-45.0)), "10:30");
        assert_eq!(clock_label(clock_face(90.0)), "3:00");
        assert_eq!(clock_label(clock_face(-3.0)), "11:55");
        assert_eq!(clock_label(clock_face(-1.0)), "12:00");
    }
}
