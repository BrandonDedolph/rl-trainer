//! gilrs view of a gamepad for the shared input mapping.

use gilrs::{Axis, Button, Gamepad};

use super::{Pad, PadAxis, PadButton};

pub struct GilrsPad<'a>(pub Gamepad<'a>);

impl Pad for GilrsPad<'_> {
    fn button(&self, b: PadButton) -> f32 {
        use PadButton as P;
        let b = match b {
            P::South => Button::South,
            P::East => Button::East,
            P::North => Button::North,
            P::West => Button::West,
            P::LeftTrigger => Button::LeftTrigger,
            P::LeftTrigger2 => Button::LeftTrigger2,
            P::RightTrigger => Button::RightTrigger,
            P::RightTrigger2 => Button::RightTrigger2,
            P::Select => Button::Select,
            P::Start => Button::Start,
            P::Mode => Button::Mode,
            P::LeftThumb => Button::LeftThumb,
            P::RightThumb => Button::RightThumb,
            P::DPadUp => Button::DPadUp,
            P::DPadDown => Button::DPadDown,
            P::DPadLeft => Button::DPadLeft,
            P::DPadRight => Button::DPadRight,
        };
        // Analog triggers report through button_data on gilrs.
        self.0.button_data(b).map_or(0.0, |d| d.value())
    }

    fn axis(&self, a: PadAxis) -> f32 {
        use PadAxis as P;
        self.0.value(match a {
            P::LeftStickX => Axis::LeftStickX,
            P::LeftStickY => Axis::LeftStickY,
            P::RightStickX => Axis::RightStickX,
            P::RightStickY => Axis::RightStickY,
            P::LeftZ => Axis::LeftZ,
            P::RightZ => Axis::RightZ,
        })
    }
}
