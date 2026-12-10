//! Gamepad -> `CarControls`, following Rocket League's controller settings.
//!
//! Backend-agnostic: anything implementing [`Pad`] works (gilrs in the `drive`
//! binary, Bevy's gamepads in the app).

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
    controls: Controls,
}

impl InputMap {
    pub fn from_config(cfg: &Config) -> Result<Self, String> {
        let Bindings {
            throttle, reverse, steer, pitch, jump, boost, powerslide,
            air_roll, air_roll_right, air_roll_left, reset,
            ball_cam, rear_view, camera_swivel_x, camera_swivel_y,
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
            controls: cfg.controls.clone(),
        })
    }

    pub fn controls(&self) -> &Controls {
        &self.controls
    }

    /// Read the pad once and build this tick's controls.
    pub fn read(&self, gp: &impl Pad) -> CarControls {
        let c = &self.controls;
        let dz = c.controller_deadzone;
        let stick_x = deadzone(self.steer.value(gp), dz);
        // Stick up is +1 in gilrs; RL's default "air pitch up" is stick down.
        let stick_y = deadzone(self.pitch.value(gp), dz);

        let throttle = self.throttle.value(gp) - self.reverse.value(gp);
        let steer = sens(stick_x, c.steering_sensitivity);
        let mut yaw = sens(stick_x, c.aerial_sensitivity);
        let pitch = sens(-stick_y, c.aerial_sensitivity);

        // Directional air roll buttons give full roll; free air roll turns yaw into roll.
        let mut roll = f32::from(u8::from(self.air_roll_right.pressed(gp)))
            - f32::from(u8::from(self.air_roll_left.pressed(gp)));
        if self.air_roll.pressed(gp) {
            roll = yaw;
            yaw = 0.0;
        }

        CarControls {
            throttle: throttle.clamp(-1.0, 1.0),
            steer,
            pitch,
            yaw,
            roll,
            jump: self.jump.pressed(gp),
            boost: self.boost.pressed(gp),
            handbrake: self.powerslide.pressed(gp),
        }
    }
}

/// Zero inside the deadzone, rescaled to reach 1.0 at full deflection.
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
}
