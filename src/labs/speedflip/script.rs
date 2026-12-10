//! The scripted "ideal speedflip": a parameterized, tick-indexed input
//! sequence, written as what the player's hands do ([`ScriptPad`]), so it goes
//! through the same input rules as live play.
//!
//! Shape (ticks from go; `side` is the dodge side, every stick x and roll is
//! mirrored for a left flip):
//!
//! 1. Throttle and boost held from go (and through the countdown) to the end.
//! 2. A slight pre-angle: steer `steer` for `steer_ticks` (negative = away
//!    from the dodge side, which is what players do, so the dodge's sideways
//!    push points the car at the ball).
//! 3. First jump at `jump_tick`, held `jump_hold` ticks, with the stick at
//!    `jump_yaw` sideways until the pre-aim (players keep turning in the air).
//! 4. `preaim` ticks before the dodge, the stick goes to the dodge stick
//!    angle: full deflection at `dodge_angle_deg` off forward, positive
//!    toward `side`, negative away from it.
//! 5. Dodge: jump pressed again `dodge_delay` ticks after the first jump.
//!    Rocket League's dodge direction is the stick plus the air-roll button
//!    (`input::DodgeInput`: right + roll), so with air roll toward `side`
//!    held at the press, a stick slightly *away* from `side` still dodges
//!    toward it: the user's style is stick up-right (about +15° right) with
//!    air roll left, a dodge about 37° left.
//! 6. Cancel: `cancel_delay` ticks after the dodge the stick goes back to
//!    `cancel_pitch` (plus `cancel_x` sideways), held `cancel_hold` ticks,
//!    then eased back to centre over `cancel_release` ticks.
//! 7. Air roll (`roll_dir`: +1 toward `side`, 0 none) from `roll_start`
//!    ticks after the dodge (negative: before it, so it adds to the dodge
//!    direction) for `roll_ticks`, so the car lands flat.
//! 8. After landing, steer `land_steer` from `land_steer_start` for
//!    `land_steer_ticks` (the simulation's ball chase takes over at landing,
//!    see `sim::run_script`, so this is normally off).

use crate::input::{ScriptPad, TRIGGER_DEADZONE, deadzone};

/// Which way the car dodges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    /// +1 right, -1 left: multiplies stick x.
    pub fn sign(self) -> f32 {
        match self {
            Side::Left => -1.0,
            Side::Right => 1.0,
        }
    }
    pub fn other(self) -> Side {
        match self {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
        }
    }
}

/// Timing parameters of a speedflip. Stick x values are for `side` = right
/// and get mirrored for a left flip. Ticks are 120 Hz.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpeedflipParams {
    pub side: Side,
    /// Stick x from go, for `steer_ticks`.
    pub steer: f32,
    pub steer_ticks: u32,
    pub jump_tick: u32,
    pub jump_hold: u32,
    /// Stick x from the first jump until the pre-aim.
    pub jump_yaw: f32,
    /// Ticks before the dodge the stick moves to the dodge direction.
    pub preaim: u32,
    /// Ticks from the first jump press to the dodge press.
    pub dodge_delay: u32,
    /// The stick's angle off forward at the dodge, positive toward `side`.
    pub dodge_angle_deg: f32,
    /// Ticks from the dodge to stick back.
    pub cancel_delay: u32,
    /// How far back the stick goes (0..1).
    pub cancel_pitch: f32,
    pub cancel_hold: u32,
    /// Ticks to ease the stick from `cancel_pitch` back to centre after the hold.
    pub cancel_release: u32,
    pub cancel_x: f32,
    /// +1: air roll toward `side`; -1: away; 0: none.
    pub roll_dir: i8,
    /// Ticks after the dodge the air roll starts (negative: before it).
    pub roll_start: i32,
    pub roll_ticks: u32,
    pub land_steer: f32,
    pub land_steer_start: u32,
    pub land_steer_ticks: u32,
}

/// Ticks the second jump is held (only its press matters).
const DODGE_HOLD: u32 = 3;

/// The bounds that keep a script a speedflip (brief §8 targets, community
/// technique: see docs/SPEEDFLIP.md).
pub struct Limits {
    /// The first jump is a tap.
    pub max_jump_hold: u32,
    /// Ticks from the first jump to the dodge.
    pub max_dodge_delay: u32,
    /// The stick angle (negative: away from the dodge side).
    pub dodge_angle_deg: (f32, f32),
    /// Rocket League's dodge direction (stick plus air roll): a diagonal.
    pub dodge_direction_deg: (f32, f32),
    /// Ticks from the dodge to stick back ("immediate").
    pub max_cancel_delay: u32,
    /// The stick stays back at least this long (the dodge's pitch torque
    /// lasts 0.65 s = 78 ticks; it's cancelled only while held).
    pub min_cancel_hold: u32,
    /// The pre-angle steer is slight.
    pub max_pre_steer: f32,
}

pub const LIMITS: Limits = Limits {
    // SpeedFlipTrainer's human recording holds 5, its bot 11.
    max_jump_hold: 12,
    // Recording 11, FancyDuck "<= 115 ms" (14); the user 12-16 (median 14).
    max_dodge_delay: 20,
    // The user's stick is +3..+30° away from the dodge side (air roll makes
    // the dodge diagonal); stick-only styles put it 15-30° toward it.
    dodge_angle_deg: (-45.0, 45.0),
    // Tutorials: 15-30 (SpookyLuke), 20 (Helical), ~30 (MizuRL, SpeedFlipTrainer
    // target); the user's combined direction 26-44° (median 37).
    dodge_direction_deg: (10.0, 60.0),
    // SpeedFlipTrainer: green <= 6, yellow <= 9 ticks; the user 6-10.
    max_cancel_delay: 14,
    // Held "until almost touching the ground" (Kingpin); recording ~1 s.
    min_cancel_hold: 40,
    max_pre_steer: 0.5,
};

impl SpeedflipParams {
    pub fn dodge_tick(&self) -> u32 {
        self.jump_tick + self.dodge_delay
    }

    /// Whether the air-roll button is held on the dodge's tick.
    pub fn roll_at_dodge(&self) -> bool {
        self.roll_dir != 0 && self.roll_start <= 0 && self.roll_start + self.roll_ticks as i32 > 0
    }

    /// Rocket League's dodge direction in degrees off forward (positive
    /// toward `side`): the stick plus the air roll held at the press.
    pub fn dodge_direction_deg(&self) -> f32 {
        let a = self.dodge_angle_deg.to_radians();
        let roll = if self.roll_at_dodge() { f32::from(self.roll_dir) } else { 0.0 };
        (a.sin() + roll).atan2(a.cos()).to_degrees()
    }

    /// The same flip to the other side.
    pub fn mirrored(&self) -> Self {
        Self { side: self.side.other(), ..*self }
    }

    /// A speedflip's structure (see [`LIMITS`]): a short first jump released
    /// before the dodge, the dodge soon after, a diagonal stick, an immediate
    /// full cancel, a slight pre-angle that ends by the jump, and air roll
    /// toward the dodge side (what every measured source does; see
    /// docs/SPEEDFLIP.md).
    pub fn valid(&self) -> bool {
        let l = &LIMITS;
        (1..=l.max_jump_hold).contains(&self.jump_hold)
            && self.dodge_delay > self.jump_hold
            && self.dodge_delay <= l.max_dodge_delay
            && self.preaim <= self.dodge_delay
            && (l.dodge_angle_deg.0..=l.dodge_angle_deg.1).contains(&self.dodge_angle_deg)
            && (l.dodge_direction_deg.0..=l.dodge_direction_deg.1).contains(&self.dodge_direction_deg())
            && (1..=l.max_cancel_delay).contains(&self.cancel_delay)
            && (0.3..=1.0).contains(&self.cancel_pitch)
            && self.roll_start >= -(self.dodge_delay as i32) - 5
            && self.cancel_hold >= l.min_cancel_hold
            && self.steer.abs() <= l.max_pre_steer
            && self.steer_ticks <= self.jump_tick
            && self.cancel_x.abs() <= 0.5
            && self.jump_yaw.abs() <= 1.0
            && (self.roll_dir == 1 || self.roll_dir == 0)
    }

    /// Pad state on tick `t` after go.
    pub fn pad(&self, t: u32) -> ScriptPad {
        let s = self.side.sign();
        let d = self.dodge_tick();
        let in_ = |start: u32, len: u32| t >= start && t < start + len;
        let mut p = ScriptPad { throttle: 1.0, boost: true, ..Default::default() };
        if t < self.steer_ticks {
            p.stick_x = self.steer * s;
        }
        if t >= self.jump_tick && t + self.preaim < d {
            p.stick_x = self.jump_yaw * s;
        }
        p.jump = in_(self.jump_tick, self.jump_hold) || in_(d, DODGE_HOLD);
        if t + self.preaim >= d && t < d + self.cancel_delay {
            let a = self.dodge_angle_deg.to_radians();
            (p.stick_x, p.stick_y) = (a.sin() * s, a.cos());
        } else if in_(d + self.cancel_delay, self.cancel_hold) {
            (p.stick_x, p.stick_y) = (self.cancel_x * s, -self.cancel_pitch);
        } else if in_(d + self.cancel_delay + self.cancel_hold, self.cancel_release) {
            let k = t - (d + self.cancel_delay + self.cancel_hold) + 1;
            let f = 1.0 - k as f32 / (self.cancel_release + 1) as f32;
            (p.stick_x, p.stick_y) = (self.cancel_x * s * f, -self.cancel_pitch * f);
        } else if in_(self.land_steer_start, self.land_steer_ticks) {
            p.stick_x = self.land_steer * s;
        }
        let r0 = d as i32 + self.roll_start;
        if self.roll_dir != 0 && (t as i32) >= r0 && (t as i32) < r0 + self.roll_ticks as i32 {
            let right = f32::from(self.roll_dir) * s > 0.0;
            (p.roll_right, p.roll_left) = (right, !right);
        }
        p
    }

    /// The parameters as Rust source (for src/labs/speedflip/ideal.rs).
    pub fn code(&self) -> String {
        let p = self;
        format!(
            "SpeedflipParams {{ side, steer: {:.2}, steer_ticks: {}, jump_tick: {}, jump_hold: {}, jump_yaw: {:.2}, \
             preaim: {}, dodge_delay: {}, dodge_angle_deg: {:.1}, cancel_delay: {}, cancel_pitch: {:.2}, \
             cancel_hold: {}, cancel_release: {}, cancel_x: {:.2}, roll_dir: {}, roll_start: {}, roll_ticks: {}, \
             land_steer: {:.2}, land_steer_start: {}, land_steer_ticks: {} }}",
            p.steer, p.steer_ticks, p.jump_tick, p.jump_hold, p.jump_yaw, p.preaim, p.dodge_delay, p.dodge_angle_deg,
            p.cancel_delay, p.cancel_pitch, p.cancel_hold, p.cancel_release, p.cancel_x, p.roll_dir, p.roll_start,
            p.roll_ticks, p.land_steer, p.land_steer_start, p.land_steer_ticks
        )
    }

    /// The first `ticks` pad states.
    pub fn script(&self, ticks: u32) -> Vec<ScriptPad> {
        (0..ticks).map(|t| self.pad(t)).collect()
    }
}

/// A script as run-length segments: (ticks, pad).
pub fn segments(script: &[ScriptPad]) -> Vec<(u32, ScriptPad)> {
    let mut out: Vec<(u32, ScriptPad)> = Vec::new();
    for p in script {
        match out.last_mut() {
            Some((n, q)) if q == p => *n += 1,
            _ => out.push((1, *p)),
        }
    }
    out
}

/// One RLCal `seg` line for a pad state held `ticks` ticks.
///
/// RLCal writes its values into the game's `ControllerInput` in
/// `SetVehicleInput`, which is after the game's stick and trigger deadzones
/// and before quantization and sensitivity. So the pad values are put through
/// the deadzones here (`controller_deadzone` for the stick, RL's trigger
/// deadzone for the triggers). RLCal's `pitch` is the air pitch (stick back =
/// +1), and it sends `DodgeForward = -pitch`, `DodgeStrafe = yaw`, as the
/// game derives them from the stick.
pub fn rlcal_seg(ticks: u32, p: &ScriptPad, controller_deadzone: f32) -> String {
    let x = deadzone(p.stick_x, controller_deadzone);
    let y = deadzone(p.stick_y, controller_deadzone);
    let throttle = deadzone(p.throttle, TRIGGER_DEADZONE) - deadzone(p.reverse, TRIGGER_DEADZONE);
    let roll = f32::from(u8::from(p.roll_right)) - f32::from(u8::from(p.roll_left));
    let mut s = format!("  seg {ticks}t");
    let mut num = |k: &str, v: f32| {
        if v != 0.0 {
            s += &format!(" {k} {}", fmt_num(v));
        }
    };
    num("throttle", throttle);
    num("steer", x);
    num("pitch", -y);
    num("yaw", x);
    num("roll", roll);
    for (k, on) in [("boost", p.boost), ("jump", p.jump), ("handbrake", p.handbrake)] {
        if on {
            s += &format!(" {k}");
        }
    }
    s
}

fn fmt_num(v: f32) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params() -> SpeedflipParams {
        SpeedflipParams {
            side: Side::Left,
            steer: 0.3,
            steer_ticks: 5,
            jump_tick: 10,
            jump_hold: 4,
            jump_yaw: -0.5,
            preaim: 2,
            dodge_delay: 8,
            dodge_angle_deg: 30.0,
            cancel_delay: 3,
            cancel_pitch: 1.0,
            cancel_hold: 40,
            cancel_release: 0,
            cancel_x: 0.0,
            roll_dir: 1,
            roll_start: 3,
            roll_ticks: 30,
            land_steer: 0.5,
            land_steer_start: 90,
            land_steer_ticks: 10,
        }
    }

    #[test]
    fn script_shape() {
        let p = params();
        assert!(p.valid());
        let sc = p.script(120);
        assert!(sc.iter().all(|q| q.throttle == 1.0 && q.boost));
        assert_eq!(sc[0].stick_x, -0.3);
        assert_eq!(sc[5].stick_x, 0.0);
        let jumps: Vec<usize> = (0..120).filter(|&t| sc[t].jump).collect();
        assert_eq!(jumps, vec![10, 11, 12, 13, 18, 19, 20]);
        // Pre-aim from 16, dodge at 18: 30° left.
        assert_eq!(sc[15].stick_y, 0.0);
        assert!((sc[16].stick_x + 0.5).abs() < 1e-6 && (sc[18].stick_y - 0.866).abs() < 1e-3);
        // During the first jump until the pre-aim: stick x away from the flip.
        assert_eq!((sc[10].stick_x, sc[15].stick_x), (0.5, 0.5));
        // Cancel at 21: stick back; roll toward the flip (left) from 21.
        assert_eq!((sc[21].stick_x, sc[21].stick_y), (0.0, -1.0));
        assert!(sc[21].roll_left && !sc[21].roll_right && !sc[20].roll_left);
        assert_eq!((sc[60].stick_y, sc[61].stick_y), (-1.0, 0.0));
        assert_eq!(sc[95].stick_x, -0.5);
        // Mirror: every stick x and roll flips.
        let m = p.mirrored().script(120);
        for (a, b) in sc.iter().zip(&m) {
            assert_eq!(a.stick_x, -b.stick_x);
            assert_eq!((a.stick_y, a.jump, a.roll_left), (b.stick_y, b.jump, b.roll_right));
            assert_eq!(a.roll_right, b.roll_left);
        }
    }

    #[test]
    fn rle_and_rlcal() {
        let sc = params().script(120);
        let segs = segments(&sc);
        assert_eq!(segs.iter().map(|s| s.0).sum::<u32>(), 120);
        assert!(segs.windows(2).all(|w| w[0].1 != w[1].1));
        let line = rlcal_seg(segs[0].0, &segs[0].1, 0.05);
        assert_eq!(line, "  seg 5t throttle 1 steer -0.2632 yaw -0.2632 boost");
        let back = ScriptPad { stick_y: -1.0, roll_right: true, throttle: 1.0, boost: true, ..Default::default() };
        assert_eq!(rlcal_seg(3, &back, 0.05), "  seg 3t throttle 1 pitch 1 roll 1 boost");
    }
}
