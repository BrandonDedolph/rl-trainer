//! Gamepads, two ways:
//! - [`Pads`]: gilrs read directly, for the sim. Bevy's gamepads (bevy_gilrs)
//!   refresh once per frame in `PreUpdate`; the sim instead drains gilrs at
//!   the start of every 120 Hz tick, so a tick sees every event up to the
//!   moment it runs, and each press keeps its kernel timestamp (`pacing`).
//!   gilrs is set up exactly as bevy_gilrs does (no
//!   filtering except D-pad axes to buttons), so the values are the same.
//! - [`BevyPad`]: Bevy's gamepads, for the camera and replay controls
//!   (once per frame is fine there, and they use Bevy's just-pressed state).

use std::time::SystemTime;

use bevy::input::gamepad::{AxisSettings, ButtonAxisSettings, Gamepad, GamepadAxis, GamepadButton, GamepadSettings};
use bevy::{platform::cell::SyncCell, prelude::*};
use gilrs::{EventType, Filter, GamepadId, Gilrs, GilrsBuilder, ev::filter::axis_dpad_to_button};
use rl_trainer::input::{Pad, PadAxis, PadButton, gilrs_pad::GilrsPad};

pub struct PadPlugin;

impl Plugin for PadPlugin {
    fn build(&self, app: &mut App) {
        let gilrs = GilrsBuilder::new().with_default_filters(false).set_update_state(false).build();
        let mut pads = Pads { gilrs: gilrs.map_err(|e| error!("gilrs: {e}")).ok().map(SyncCell::new), active: None, presses: Vec::new() };
        pads.pick();
        app.insert_resource(pads)
            // Also once a frame, so its state stays current while the sim isn't ticking (replay).
            .add_systems(PreUpdate, (raw_pad_settings, |mut pads: ResMut<Pads>| pads.poll()));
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

/// gilrs, read directly (for the sim).
#[derive(Resource)]
pub struct Pads {
    gilrs: Option<SyncCell<Gilrs>>,
    active: Option<GamepadId>,
    /// Kernel timestamps of presses on the active pad since `take_presses`.
    presses: Vec<SystemTime>,
}

impl Pads {
    /// The pad to read: the first connected gamepad that isn't a motion-sensor device.
    fn pick(&mut self) {
        let Some(gilrs) = self.gilrs.as_mut().map(SyncCell::get) else { return };
        self.active =
            gilrs.gamepads().find(|(_, gp)| gp.is_connected() && !gp.name().contains("Motion")).map(|(id, _)| id);
    }

    /// Apply every pending gamepad event.
    pub fn poll(&mut self) {
        let Some(gilrs) = self.gilrs.as_mut().map(SyncCell::get) else { return };
        let mut repick = false;
        while let Some(ev) = gilrs.next_event().filter_ev(&axis_dpad_to_button, gilrs) {
            gilrs.update(&ev);
            match ev.event {
                EventType::Connected | EventType::Disconnected => repick = true,
                EventType::ButtonPressed(..) if Some(ev.id) == self.active => self.presses.push(ev.time),
                _ => {}
            }
        }
        if repick || self.active.is_some_and(|id| !gilrs.gamepad(id).is_connected()) {
            self.pick();
        }
    }

    /// Kernel timestamps of the presses since the last call.
    pub fn take_presses(&mut self) -> std::vec::Drain<'_, SystemTime> {
        self.presses.drain(..)
    }

    pub fn active(&mut self) -> Option<GilrsPad<'_>> {
        let id = self.active?;
        Some(GilrsPad(self.gilrs.as_mut()?.get().gamepad(id)))
    }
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
