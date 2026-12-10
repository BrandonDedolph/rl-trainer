//! Bevy gamepads as a [`Pad`] for the shared input mapping.

use bevy::input::gamepad::{AxisSettings, ButtonAxisSettings, Gamepad, GamepadAxis, GamepadButton, GamepadSettings};
use bevy::prelude::*;
use rl_trainer::input::{Pad, PadAxis, PadButton};

pub struct PadPlugin;

impl Plugin for PadPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PreUpdate, raw_pad_settings);
    }
}

/// Bevy filters gamepad input by default (5% stick deadzone, trigger values
/// snapped below 0.05 and above 0.95). Our mapping applies the user's in-game
/// deadzone itself, so ask Bevy for raw values.
fn raw_pad_settings(mut commands: Commands, new_pads: Query<Entity, Added<Gamepad>>) {
    for entity in &new_pads {
        commands.entity(entity).insert(GamepadSettings {
            default_axis_settings: AxisSettings::new(-1.0, 0.0, 0.0, 1.0, 0.0).expect("valid axis settings"),
            default_button_axis_settings: ButtonAxisSettings { high: 1.0, low: 0.0, threshold: 0.0 },
            ..default()
        });
    }
}

/// The pad to read: the first connected gamepad that isn't a motion-sensor device.
pub fn active<'a>(pads: &'a Query<(&Gamepad, Option<&Name>)>) -> Option<&'a Gamepad> {
    pads.iter()
        .find(|(_, name)| !name.is_some_and(|n| n.as_str().contains("Motion")))
        .map(|(gp, _)| gp)
}

pub struct BevyPad<'a>(pub &'a Gamepad);

impl Pad for BevyPad<'_> {
    fn button(&self, b: PadButton) -> f32 {
        use PadButton as P;
        let b = match b {
            P::South => GamepadButton::South,
            P::East => GamepadButton::East,
            P::North => GamepadButton::North,
            P::West => GamepadButton::West,
            P::LeftTrigger => GamepadButton::LeftTrigger,
            P::LeftTrigger2 => GamepadButton::LeftTrigger2,
            P::RightTrigger => GamepadButton::RightTrigger,
            P::RightTrigger2 => GamepadButton::RightTrigger2,
            P::Select => GamepadButton::Select,
            P::Start => GamepadButton::Start,
            P::Mode => GamepadButton::Mode,
            P::LeftThumb => GamepadButton::LeftThumb,
            P::RightThumb => GamepadButton::RightThumb,
            P::DPadUp => GamepadButton::DPadUp,
            P::DPadDown => GamepadButton::DPadDown,
            P::DPadLeft => GamepadButton::DPadLeft,
            P::DPadRight => GamepadButton::DPadRight,
        };
        self.0.get(b).unwrap_or(0.0)
    }

    fn axis(&self, a: PadAxis) -> f32 {
        use PadAxis as P;
        let a = match a {
            P::LeftStickX => GamepadAxis::LeftStickX,
            P::LeftStickY => GamepadAxis::LeftStickY,
            P::RightStickX => GamepadAxis::RightStickX,
            P::RightStickY => GamepadAxis::RightStickY,
            P::LeftZ => GamepadAxis::LeftZ,
            P::RightZ => GamepadAxis::RightZ,
        };
        self.0.get(a).unwrap_or(0.0)
    }
}
