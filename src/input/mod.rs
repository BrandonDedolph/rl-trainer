//! Gamepad -> `CarControls`, following Rocket League's controller settings.
//!
//! Backend-agnostic: anything implementing [`Pad`] works (gilrs, [`gilrs_pad`],
//! in both the `drive` binary and the app).

pub mod gilrs_pad;

use rocketsim_rs::sim::CarControls;

use crate::config::{Bindings, Config, Controls};

/// Gamepad buttons, named as in gilrs/Bevy (South = Cross/A, ...).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PadButton {
    South, East, North, West,
    LeftTrigger, LeftTrigger2, RightTrigger, RightTrigger2,
    Select, Start, Mode, LeftThumb, RightThumb,
    DPadUp, DPadDown, DPadLeft, DPadRight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PadAxis {
    LeftStickX, LeftStickY, RightStickX, RightStickY, LeftZ, RightZ,
}

/// Raw gamepad state, with no deadzone or snapping applied.
pub trait Pad {
    /// 0..1 (analog for triggers).
    fn button(&self, b: PadButton) -> f32;
    /// -1..1, up/right positive.
    fn axis(&self, a: PadAxis) -> f32;
}

/// One physical control a game action is bound to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Binding {
    None,
    Button(PadButton),
    Axis(PadAxis),
}

impl Binding {
    pub fn parse(name: &str) -> Result<Self, String> {
        use PadAxis as A;
        use PadButton as B;
        Ok(match name.trim() {
            "" => Self::None,
            "South" => Self::Button(B::South),
            "East" => Self::Button(B::East),
            "North" => Self::Button(B::North),
            "West" => Self::Button(B::West),
            "LeftTrigger" => Self::Button(B::LeftTrigger),
            "LeftTrigger2" => Self::Button(B::LeftTrigger2),
            "RightTrigger" => Self::Button(B::RightTrigger),
            "RightTrigger2" => Self::Button(B::RightTrigger2),
            "Select" => Self::Button(B::Select),
            "Start" => Self::Button(B::Start),
            "Mode" => Self::Button(B::Mode),
            "LeftThumb" => Self::Button(B::LeftThumb),
            "RightThumb" => Self::Button(B::RightThumb),
            "DPadUp" => Self::Button(B::DPadUp),
            "DPadDown" => Self::Button(B::DPadDown),
            "DPadLeft" => Self::Button(B::DPadLeft),
            "DPadRight" => Self::Button(B::DPadRight),
            "LeftStickX" => Self::Axis(A::LeftStickX),
            "LeftStickY" => Self::Axis(A::LeftStickY),
            "RightStickX" => Self::Axis(A::RightStickX),
            "RightStickY" => Self::Axis(A::RightStickY),
            "LeftZ" => Self::Axis(A::LeftZ),
            "RightZ" => Self::Axis(A::RightZ),
            other => return Err(format!("unknown gamepad control {other:?}")),
        })
    }

    /// Analog value: -1..1 for sticks, 0..1 for buttons/triggers.
    pub fn value(self, pad: &impl Pad) -> f32 {
        match self {
            Self::None => 0.0,
            Self::Button(b) => pad.button(b),
            Self::Axis(a) => pad.axis(a),
        }
    }

    pub fn pressed(self, pad: &impl Pad) -> bool {
        self.value(pad) > 0.5
    }
}

#[derive(Debug, Clone)]
pub struct InputMap {
    throttle: Binding,
    reverse: Binding,
    steer: Binding,
    pitch: Binding,
    jump: Binding,
    boost: Binding,
    powerslide: Binding,
    air_roll: Binding,
    air_roll_right: Binding,
    air_roll_left: Binding,
    pub reset: Binding,
    pub ball_cam: Binding,
    pub rear_view: Binding,
    pub swivel_x: Binding,
    pub swivel_y: Binding,
    pub replay: Binding,
    controls: Controls,
}

impl InputMap {
    pub fn from_config(cfg: &Config) -> Result<Self, String> {
        let Bindings {
            throttle, reverse, steer, pitch, jump, boost, powerslide,
            air_roll, air_roll_right, air_roll_left, reset,
            ball_cam, rear_view, camera_swivel_x, camera_swivel_y, replay,
        } = &cfg.bindings;
        Ok(Self {
            throttle: Binding::parse(throttle)?,
            reverse: Binding::parse(reverse)?,
            steer: Binding::parse(steer)?,
            pitch: Binding::parse(pitch)?,
            jump: Binding::parse(jump)?,
            boost: Binding::parse(boost)?,
            powerslide: Binding::parse(powerslide)?,
            air_roll: Binding::parse(air_roll)?,
            air_roll_right: Binding::parse(air_roll_right)?,
            air_roll_left: Binding::parse(air_roll_left)?,
            reset: Binding::parse(reset)?,
            ball_cam: Binding::parse(ball_cam)?,
            rear_view: Binding::parse(rear_view)?,
            swivel_x: Binding::parse(camera_swivel_x)?,
            swivel_y: Binding::parse(camera_swivel_y)?,
            replay: Binding::parse(replay)?,
            controls: cfg.controls.clone(),
        })
    }

    /// The bindings of `config/controls.toml` with the given settings: what a
    /// [`ScriptPad`] is read through. Only `controls` (deadzone, sensitivities)
    /// changes what reaches the car.
    pub fn scripted(controls: Controls) -> Self {
        use PadAxis as A;
        use PadButton as B;
        Self {
            throttle: Binding::Button(B::RightTrigger2),
            reverse: Binding::Button(B::LeftTrigger2),
            steer: Binding::Axis(A::LeftStickX),
            pitch: Binding::Axis(A::LeftStickY),
            jump: Binding::Button(B::South),
            boost: Binding::Button(B::RightTrigger),
            powerslide: Binding::Button(B::West),
            air_roll: Binding::None,
            air_roll_right: Binding::Button(B::East),
            air_roll_left: Binding::Button(B::LeftTrigger),
            reset: Binding::None,
            ball_cam: Binding::None,
            rear_view: Binding::None,
            swivel_x: Binding::None,
            swivel_y: Binding::None,
            replay: Binding::None,
            controls,
        }
    }

    pub fn controls(&self) -> &Controls {
        &self.controls
    }

    /// Read the pad once and build this tick's input.
    ///
    /// As in Rocket League: each axis is quantized to a signed byte
    /// ([`quantize`]) and then scaled by the steering or aerial sensitivity
    /// for driving and air control. The dodge decision and direction use the
    /// quantized axes *without* sensitivity ([`DodgeInput`]).
    pub fn read(&self, gp: &impl Pad) -> TickInput {
        let c = &self.controls;
        let dz = c.controller_deadzone;
        let stick_x = deadzone(self.steer.value(gp), dz);
        // Stick up is +1 in gilrs; RL's default "air pitch up" is stick down.
        let stick_y = deadzone(self.pitch.value(gp), dz);

        let throttle = quantize(
            deadzone(self.throttle.value(gp), TRIGGER_DEADZONE) - deadzone(self.reverse.value(gp), TRIGGER_DEADZONE),
        );
        let pitch_raw = -stick_y;
        let mut yaw_raw = stick_x;

        // Directional air roll buttons give full roll; free air roll turns yaw into roll.
        let mut roll_raw = f32::from(u8::from(self.air_roll_right.pressed(gp)))
            - f32::from(u8::from(self.air_roll_left.pressed(gp)));
        if self.air_roll.pressed(gp) {
            roll_raw = yaw_raw;
            yaw_raw = 0.0;
        }

        let controls = CarControls {
            throttle,
            steer: sens(quantize(stick_x), c.steering_sensitivity),
            pitch: sens(quantize(pitch_raw), c.aerial_sensitivity),
            yaw: sens(quantize(yaw_raw), c.aerial_sensitivity),
            roll: sens(quantize(roll_raw), c.aerial_sensitivity),
            jump: self.jump.pressed(gp),
            boost: self.boost.pressed(gp),
            handbrake: self.powerslide.pressed(gp),
        };
        // PlayerController_TA.PlayerMove: DodgeForward = -Pitch, DodgeRight = Yaw,
        // each replicated as its own byte.
        let dodge = DodgeInput {
            forward: quantize(-pitch_raw),
            right: quantize(yaw_raw),
            roll: quantize(roll_raw),
        };
        TickInput { controls, dodge }
    }

    /// The bound controls as the pad reports them, before any input rule
    /// (for recordings).
    pub fn raw(&self, gp: &impl Pad) -> crate::record::RawPad {
        use crate::record::RawPad as R;
        let bit = |b: Binding, flag: u8| if b.pressed(gp) { flag } else { 0 };
        R {
            steer: self.steer.value(gp),
            pitch: self.pitch.value(gp),
            throttle: self.throttle.value(gp),
            reverse: self.reverse.value(gp),
            buttons: bit(self.jump, R::JUMP)
                | bit(self.boost, R::BOOST)
                | bit(self.powerslide, R::POWERSLIDE)
                | bit(self.air_roll, R::AIR_ROLL)
                | bit(self.air_roll_left, R::AIR_ROLL_LEFT)
                | bit(self.air_roll_right, R::AIR_ROLL_RIGHT),
        }
    }
}

/// A scripted controller: what the player's hands do on one tick, as raw pad
/// values (before deadzone, quantization and sensitivity). Read it through
/// [`InputMap::scripted`] so scripts obey the same input rules as live play.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ScriptPad {
    /// Left stick, -1..1: right and up (forward) positive.
    pub stick_x: f32,
    pub stick_y: f32,
    /// Triggers, 0..1.
    pub throttle: f32,
    pub reverse: f32,
    pub jump: bool,
    pub boost: bool,
    pub handbrake: bool,
    pub roll_left: bool,
    pub roll_right: bool,
}

impl Pad for ScriptPad {
    fn button(&self, b: PadButton) -> f32 {
        let on = |v: bool| f32::from(u8::from(v));
        match b {
            PadButton::RightTrigger2 => self.throttle,
            PadButton::LeftTrigger2 => self.reverse,
            PadButton::South => on(self.jump),
            PadButton::RightTrigger => on(self.boost),
            PadButton::West => on(self.handbrake),
            PadButton::East => on(self.roll_right),
            PadButton::LeftTrigger => on(self.roll_left),
            _ => 0.0,
        }
    }

    fn axis(&self, a: PadAxis) -> f32 {
        match a {
            PadAxis::LeftStickX => self.stick_x,
            PadAxis::LeftStickY => self.stick_y,
            _ => 0.0,
        }
    }
}

/// One tick of input: what RocketSim drives with, plus what RL dodges with.
#[derive(Debug, Clone, Copy, Default)]
pub struct TickInput {
    pub controls: CarControls,
    pub dodge: DodgeInput,
}

/// The quantized, unscaled stick values Rocket League's dodge reads.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DodgeInput {
    pub forward: f32,
    pub right: f32,
    pub roll: f32,
}

impl DodgeInput {
    /// RL: a second jump in the air dodges iff
    /// |forward| + |right| + |roll| >= the dodge deadzone (measured in game).
    pub fn is_flip(&self, dodge_deadzone: f32) -> bool {
        self.forward.abs() + self.right.abs() + self.roll.abs() >= dodge_deadzone
    }

    /// RL's dodge direction (forward, right): normalize(forward, right + roll),
    /// zero only when both are exactly zero (a stall needs exact cancellation).
    pub fn direction(&self) -> (f32, f32) {
        let (f, r) = (self.forward, self.right + self.roll);
        let n = (f * f + r * r).sqrt();
        if n > 0.0 { (f / n, r / n) } else { (0.0, 0.0) }
    }
}

/// The controls to hand RocketSim this tick so its dodge logic reproduces
/// Rocket League's.
///
/// RocketSim decides on the sensitivity-scaled pitch/yaw/roll, takes the
/// direction from (-pitch, yaw + roll) and zeroes it when both parts are under
/// 0.1. RL decides and steers the dodge with the unscaled bytes
/// ([`DodgeInput`]). On the tick jump is pressed in the air, pitch/yaw/roll are
/// replaced by values that make RocketSim reach RL's outcome, keeping that
/// tick's yaw and roll air control where it can ([`flip_press_controls`]).
///
/// While the car is flipping (`flipping`: RocketSim's `is_flipping` after
/// the last tick), pitch is the unscaled stick (`-dodge.forward`): RL scales
/// a flip cancel by the unscaled DodgeForward (1 - |forward|), RocketSim by
/// its pitch, and during a flip RocketSim uses pitch for nothing else (pitch
/// torque is locked, pitch damping is full). Measured in game
/// (`speedflip_opt_*`, run 20261210-172247): pitch 0.6842 at sensitivity 1.35
/// leaves 1 - 0.6842 of the flip's pitch torque, not 1 - 0.924. See
/// vendor/PATCHES.md #44.
pub fn rl_dodge_controls(
    input: &TickInput,
    prev_jump: bool,
    on_ground: bool,
    flipping: bool,
    dodge_deadzone: f32,
) -> CarControls {
    let mut c = input.controls;
    if flipping {
        c.pitch = -input.dodge.forward;
    }
    if !c.jump || prev_jump || on_ground {
        return c;
    }
    if input.dodge.is_flip(dodge_deadzone) {
        let (f, r) = input.dodge.direction();
        if f == 0.0 && r == 0.0 {
            // Stall: a flip with no direction.
            (c.pitch, c.yaw, c.roll) = (0.0, 1.0, -1.0);
        } else {
            (c.pitch, c.yaw, c.roll) = flip_press_controls(&c, f, r, dodge_deadzone);
        }
    } else {
        let sum = c.pitch.abs() + c.yaw.abs() + c.roll.abs();
        if sum >= dodge_deadzone {
            // RocketSim would flip; RL double-jumps. Shrink below the deadzone.
            let k = 0.99 * dodge_deadzone / sum;
            (c.pitch, c.yaw, c.roll) = (c.pitch * k, c.yaw * k, c.roll * k);
        }
    }
    c
}

/// Pitch, yaw and roll for a dodge press in RL's direction (`f`, `r`), a unit
/// vector, that keep as much of the tick's air control as RocketSim allows.
///
/// RocketSim flips along (-pitch, yaw + roll), normalized, and on the press
/// tick also applies yaw and roll air control (pitch torque is locked while
/// flipping, so pitch only steers the dodge). Keeping the player's yaw and
/// roll and choosing pitch to give the direction makes that tick's torque
/// RL's; when that can't be done within the stick's range, roll alone is kept
/// (roll torque is the larger), and failing that the plain unit direction
/// (no air control on that tick). Measured in game (`speedflip_opt_*`, run
/// 20261210-172247): roll held through a dodge press adds the full air-roll
/// torque on that tick (0.32 rad/s).
fn flip_press_controls(c: &CarControls, f: f32, r: f32, dodge_deadzone: f32) -> (f32, f32, f32) {
    // RocketSim: a flip input, and a direction it doesn't zero (both parts < 0.1).
    let ok = |p: f32, y: f32, ro: f32| {
        p.abs() <= 1.0
            && y.abs() <= 1.0
            && p.abs() + y.abs() + ro.abs() >= dodge_deadzone
            && (p.abs() >= 0.1 || (y + ro).abs() >= 0.1)
    };
    // (-pitch, yaw + roll) = s (f, r) with s > 0.
    let side = c.yaw + c.roll;
    if r != 0.0 && side / r > 0.0 {
        let p = -f * side / r;
        if ok(p, c.yaw, c.roll) {
            return (p, c.yaw, c.roll);
        }
    } else if r == 0.0 && side == 0.0 && ok(-f, c.yaw, c.roll) {
        return (-f, c.yaw, c.roll);
    }
    let y = r - c.roll;
    if ok(-f, y, c.roll) {
        return (-f, y, c.roll);
    }
    // A unit vector: |f| + |r| >= 1 >= deadzone, and max(|f|, |r|) >= 0.7.
    (-f, r, 0.0)
}

/// Rocket League's input compression: each analog axis is sent as a signed
/// byte, scaled by 127 when positive and 128 when negative (measured in game:
/// steer -0.05 arrives as -6/128, +0.05 as 6/127).
pub fn quantize(v: f32) -> f32 {
    let v = v.clamp(-1.0, 1.0);
    if v >= 0.0 { (v * 127.0).round() / 127.0 } else { (v * 128.0).round() / 128.0 }
}

/// Rocket League's fixed trigger deadzone (TAInput.ini GamepadDeadzones, the
/// same for every controller type); measured in game to rescale like the
/// stick deadzone: 0.2 -> 0.111, 0.5 -> 0.447.
pub const TRIGGER_DEADZONE: f32 = 0.1;

/// Zero inside the deadzone, rescaled to reach 1.0 at full deflection.
/// Applied per axis (a cross/square deadzone, not radial), as measured in
/// game with a virtual pad: at 45deg, radius 0.1 and deadzone 0.05 the game
/// gives 0.022 on each axis (radial would give 0.037).
pub fn deadzone(v: f32, dz: f32) -> f32 {
    let mag = v.abs();
    if mag <= dz { 0.0 } else { v.signum() * ((mag - dz) / (1.0 - dz)).min(1.0) }
}

fn sens(v: f32, s: f32) -> f32 {
    (v * s).clamp(-1.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadzone_rescales() {
        assert_eq!(deadzone(0.04, 0.05), 0.0);
        assert_eq!(deadzone(-0.05, 0.05), 0.0);
        assert!((deadzone(1.0, 0.05) - 1.0).abs() < 1e-6);
        assert!((deadzone(-0.525, 0.05) + 0.5).abs() < 1e-6);
    }

    #[test]
    fn deadzone_matches_game() {
        // Virtual-pad sweeps in game (deadzone 0.05; triggers 0.1).
        for (raw, game) in [(0.06, 0.0105), (0.3, 0.2632), (-0.6, -0.5789), (0.05, 0.0)] {
            assert!((deadzone(raw, 0.05) - game).abs() < 6e-4);
        }
        // Trigger values arrive in 1/255 steps.
        for (raw, game) in [(51.0 / 255.0, 0.111), (128.0 / 255.0, 0.447), (0.08, 0.0)] {
            assert!((deadzone(raw, TRIGGER_DEADZONE) - game).abs() < 1e-3);
        }
    }

    #[test]
    fn quantize_matches_game() {
        // Pairs measured in game (RLCal sens_steer_100).
        for (raw, game) in [(0.05, 0.04724), (0.5, 0.50394), (0.7, 0.70079), (-0.05, -0.04688),
                            (-0.3, -0.29688), (-0.8, -0.79688), (-1.0, -1.0), (1.0, 1.0), (0.0, 0.0)] {
            assert!((quantize(raw) - game).abs() < 5e-5, "{raw}: {} vs {game}", quantize(raw));
        }
    }

    #[test]
    fn dodge_rules_match_game() {
        let d = |f: f32, r: f32, roll: f32| DodgeInput { forward: quantize(f), right: quantize(r), roll: quantize(roll) };
        // Deadzone 0.5 (RLCal dodgedz_50_*): forward 0.45 jumps, 0.5 flips;
        // 45deg at 0.35 jumps, at 0.40 flips.
        assert!(!d(0.45, 0.0, 0.0).is_flip(0.5));
        assert!(d(0.5, 0.0, 0.0).is_flip(0.5));
        let c = std::f32::consts::FRAC_1_SQRT_2;
        assert!(!d(0.35 * c, -0.35 * c, 0.0).is_flip(0.5));
        assert!(d(0.40 * c, -0.40 * c, 0.0).is_flip(0.5));
        // Roll counts (dodgeroll_roll_only_40 / _60).
        assert!(!d(0.0, 0.0, -0.4).is_flip(0.5));
        assert!(d(0.0, 0.0, 0.6).is_flip(0.5));
        // Direction (dodgerollsens_*): yaw -0.3 + roll 0.3 leaves +1/... -> full right;
        // full yaw against full roll is a stall.
        assert_eq!(d(0.0, -0.3, 0.3).direction(), (0.0, 1.0));
        assert_eq!(d(0.0, -0.36, 0.3).direction(), (0.0, -1.0));
        assert_eq!(d(0.0, 1.0, -1.0).direction(), (0.0, 0.0));
        let (f, r) = d(0.3, 0.3, -0.3).direction();
        assert!((f - 1.0).abs() < 1e-3 && (r - 0.0079).abs() < 1e-3);
    }

    #[test]
    fn rocketsim_reaches_rl_dodge() {
        let mk = |pitch: f32, yaw: f32, roll: f32, sens_: f32| TickInput {
            controls: CarControls {
                pitch: super::sens(quantize(pitch), sens_),
                yaw: super::sens(quantize(yaw), sens_),
                roll: super::sens(quantize(roll), sens_),
                jump: true,
                ..Default::default()
            },
            dodge: DodgeInput { forward: quantize(-pitch), right: quantize(yaw), roll: quantize(roll) },
        };
        let rs_flip = |c: &CarControls, dz: f32| c.pitch.abs() + c.yaw.abs() + c.roll.abs() >= dz;
        // Forward 0.4 with aerial sensitivity 1.35: RocketSim alone would flip, RL double-jumps.
        let t = mk(-0.4, 0.0, 0.0, 1.35);
        assert!(rs_flip(&t.controls, 0.5));
        assert!(!rs_flip(&rl_dodge_controls(&t, false, false, false, 0.5), 0.5));
        // Yaw -0.3 + roll 0.3: RocketSim alone stalls (both parts < 0.1); RL dodges right.
        let c = rl_dodge_controls(&mk(0.0, -0.3, 0.3, 1.35), false, false, false, 0.5);
        assert!(rs_flip(&c, 0.5) && (c.yaw + c.roll - 1.0).abs() < 1e-6 && c.pitch == 0.0);
        // Not a jump press, or on the ground: untouched.
        let t = mk(-0.4, 0.0, 0.0, 1.35);
        let same = |c: CarControls| (c.pitch, c.yaw, c.roll) == (t.controls.pitch, t.controls.yaw, t.controls.roll);
        assert!(same(rl_dodge_controls(&t, true, false, false, 0.5)));
        assert!(same(rl_dodge_controls(&t, false, true, false, 0.5)));

        // A speedflip's dodge press (speedflip_opt_center_left): yaw and roll
        // stay as given (that tick's air control), pitch gives RL's direction.
        let t = mk(-0.7537, 0.624, -1.0, 1.35);
        let c = rl_dodge_controls(&t, false, false, false, 0.4);
        assert_eq!((c.yaw, c.roll), (t.controls.yaw, t.controls.roll));
        let (f, r) = t.dodge.direction();
        let n = (c.pitch * c.pitch + (c.yaw + c.roll).powi(2)).sqrt();
        assert!((-c.pitch / n - f).abs() < 1e-5 && ((c.yaw + c.roll) / n - r).abs() < 1e-5, "{c:?}");
        // Forward with full roll: RL dodges diagonally (roll adds to right);
        // yaw 0 and roll 1 kept, pitch -1.
        let c = rl_dodge_controls(&mk(-1.0, 0.0, 1.0, 1.35), false, false, false, 0.4);
        let (f, r) = mk(-1.0, 0.0, 1.0, 1.35).dodge.direction();
        let n = (c.pitch * c.pitch + (c.yaw + c.roll).powi(2)).sqrt();
        assert_eq!(c.roll, 1.0);
        assert!((-c.pitch / n - f).abs() < 1e-5 && ((c.yaw + c.roll) / n - r).abs() < 1e-5, "{c:?}");
    }

    /// While flipping, RocketSim's pitch is the unscaled stick, which RL's flip
    /// cancel reads (speedflip_opt_*: 0.6842 at sensitivity 1.35).
    #[test]
    fn flip_cancel_reads_unscaled_stick() {
        let t = TickInput {
            controls: CarControls { pitch: super::sens(quantize(0.6842), 1.35), roll: -1.0, ..Default::default() },
            dodge: DodgeInput { forward: quantize(-0.6842), right: 0.0, roll: quantize(-1.0) },
        };
        assert!(t.controls.pitch > 0.92);
        let c = rl_dodge_controls(&t, false, false, true, 0.4);
        assert_eq!(c.pitch, 88.0 / 128.0);
        assert_eq!(c.roll, -1.0);
        assert_eq!(rl_dodge_controls(&t, false, false, false, 0.4).pitch, t.controls.pitch);
    }

    #[test]
    fn sensitivity_clamps() {
        assert!((sens(0.5, 1.35) - 0.675).abs() < 1e-6);
        assert_eq!(sens(0.9, 1.35), 1.0);
        assert_eq!(sens(-0.9, 1.35), -1.0);
    }

    #[test]
    fn user_config_parses() {
        let cfg = Config::load(concat!(env!("CARGO_MANIFEST_DIR"), "/config/controls.toml")).unwrap();
        InputMap::from_config(&cfg).unwrap();
    }

    /// The trainer's settings are the user's in-game ones, which the RLCal
    /// recordings physcmp checks against were made with.
    #[test]
    fn user_config_matches_game_settings() {
        let cfg = Config::load(concat!(env!("CARGO_MANIFEST_DIR"), "/config/controls.toml")).unwrap();
        let c = &cfg.controls;
        assert_eq!(c.controller_deadzone, 0.05);
        assert_eq!(c.dodge_deadzone, 0.40);
        assert_eq!(c.steering_sensitivity, 1.35);
        assert_eq!(c.aerial_sensitivity, 1.35);
    }

    /// A script read through `InputMap::scripted` gives what the user's own
    /// bindings would give for the same hands.
    #[test]
    fn scripted_map_matches_user_bindings() {
        let cfg = Config::load(concat!(env!("CARGO_MANIFEST_DIR"), "/config/controls.toml")).unwrap();
        let user = InputMap::from_config(&cfg).unwrap();
        let scripted = InputMap::scripted(cfg.controls.clone());
        let pads = [
            ScriptPad { stick_x: -0.5, stick_y: 0.866, throttle: 1.0, boost: true, jump: true, ..Default::default() },
            ScriptPad { stick_x: 0.3, stick_y: -1.0, throttle: 0.4, roll_right: true, ..Default::default() },
            ScriptPad { stick_x: 0.04, stick_y: 0.2, reverse: 1.0, roll_left: true, handbrake: true, ..Default::default() },
        ];
        for p in pads {
            let (a, b) = (user.read(&p), scripted.read(&p));
            assert_eq!(a.dodge, b.dodge);
            let c = |t: TickInput| {
                let c = t.controls;
                (c.throttle, c.steer, c.pitch, c.yaw, c.roll, c.jump, c.boost, c.handbrake)
            };
            assert_eq!(c(a), c(b));
        }
    }

    /// Stick deadzone, quantization and sensitivity, end to end through
    /// [`InputMap::read`], as physcmp applies them to recorded input.
    #[test]
    fn read_applies_game_input_rules() {
        struct P(std::collections::HashMap<PadAxis, f32>, Vec<PadButton>);
        impl Pad for P {
            fn button(&self, b: PadButton) -> f32 {
                if self.1.contains(&b) { 1.0 } else { 0.0 }
            }
            fn axis(&self, a: PadAxis) -> f32 {
                self.0.get(&a).copied().unwrap_or(0.0)
            }
        }
        let cfg = Config::load(concat!(env!("CARGO_MANIFEST_DIR"), "/config/controls.toml")).unwrap();
        let map = InputMap::from_config(&cfg).unwrap();
        let pad = P(
            [(PadAxis::LeftStickX, 0.3), (PadAxis::LeftStickY, -0.6)].into(),
            vec![PadButton::South, PadButton::RightTrigger, PadButton::West, PadButton::RightTrigger2],
        );
        let t = map.read(&pad);
        let x = quantize(deadzone(0.3, 0.05));
        let y = quantize(deadzone(-0.6, 0.05));
        assert_eq!(t.controls.steer, sens(x, 1.35));
        assert_eq!(t.controls.yaw, sens(x, 1.35));
        // Stick down is pitch up.
        assert_eq!(t.controls.pitch, sens(quantize(-deadzone(-0.6, 0.05)), 1.35));
        assert_eq!(t.controls.throttle, quantize(deadzone(1.0, TRIGGER_DEADZONE)));
        assert!(t.controls.jump && t.controls.boost && t.controls.handbrake);
        assert_eq!(t.dodge, DodgeInput { forward: y, right: x, roll: 0.0 });
    }
}
