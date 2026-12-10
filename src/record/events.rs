//! Event markers detected from recorded frames: jump, double jump, dodge,
//! cancel and ball touch. Pure functions of the data, so labs (§8), review
//! (§14) and the replay timeline all agree on when things happened.
//!
//! A marker's `frame` is the frame whose tick did it: the state after that
//! tick shows the event, and `frames[frame].controls` are the inputs that
//! caused it.
//!
//! Definitions (RocketSim's car state is the ground truth, not the stick):
//! - **Jump**: the car starts a jump from the ground (`is_jumping` turns on).
//! - **Double jump**: `has_double_jumped` turns on.
//! - **Dodge**: the flip starts (`has_flipped` turns on). The direction is
//!   Rocket League's dodge direction from the unscaled stick
//!   ([`crate::input::DodgeInput::direction`]): forward and right, each -1..1.
//! - **Cancel**: after a dodge that has a pitch component (front, back or
//!   diagonal; not a pure side flip or a stall), the first tick, while the
//!   dodge's torque is still running (flip time under 0.65 s), on which the
//!   pitch RocketSim gets is opposite to the dodge's pitch and at least
//!   [`CANCEL_MIN_PITCH`] strong. That is the tick the stick comes back: the
//!   dodge's pitch torque is scaled by `1 - |pitch|` from then on (RocketSim
//!   `Car::_UpdateAirTorque`), so at 0.5 at least half of it is cancelled.
//!   At most one cancel per dodge.
//! - **Touch**: the car touches the ball (`ball_hit_info.tick_count_when_hit`
//!   changes). Touches on consecutive ticks (a dribble, a push) are one
//!   marker at the first tick.

use super::Frame;

/// Pitch at least this strong, opposite the dodge, counts as the cancel.
pub const CANCEL_MIN_PITCH: f32 = 0.5;
/// RLConst::FLIP_TORQUE_TIME: how long a dodge's torque runs.
pub const FLIP_TORQUE_TIME: f32 = 0.65;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    Jump,
    DoubleJump,
    /// Rocket League's dodge direction (forward, right), unit length, or
    /// (0, 0) for a stall.
    Dodge { forward: f32, right: f32 },
    /// `ticks_after_dodge` from the dodge's frame; `pitch` is the cancelling
    /// pitch RocketSim got on that tick.
    Cancel { ticks_after_dodge: u32, pitch: f32 },
    Touch,
}

impl Event {
    pub fn short(&self) -> &'static str {
        match self {
            Self::Jump => "J",
            Self::DoubleJump => "DJ",
            Self::Dodge { .. } => "D",
            Self::Cancel { .. } => "C",
            Self::Touch => "T",
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::Jump => "jump",
            Self::DoubleJump => "double jump",
            Self::Dodge { .. } => "dodge",
            Self::Cancel { .. } => "cancel",
            Self::Touch => "ball touch",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Marker {
    pub frame: usize,
    pub event: Event,
}

/// All markers, in frame order (same-frame markers in the order jump,
/// double jump, dodge, cancel, touch).
pub fn detect(frames: &[Frame]) -> Vec<Marker> {
    let mut out = Vec::new();
    // The dodge whose cancel we're waiting for: (frame, sign of its pitch torque).
    let mut open_dodge: Option<(usize, f32)> = None;
    let mut last_touch: Option<u64> = None;
    if let Some(f) = frames.first()
        && f.car.ball_hit.is_valid
    {
        last_touch = Some(f.car.ball_hit.tick_count_when_hit);
    }

    for (i, w) in frames.windows(2).enumerate() {
        let (prev, cur) = (&w[0], &w[1]);
        let k = i + 1;
        let (p, c) = (&prev.car, &cur.car);

        if c.is_jumping && !p.is_jumping {
            out.push(Marker { frame: k, event: Event::Jump });
        }
        if c.has_double_jumped && !p.has_double_jumped {
            out.push(Marker { frame: k, event: Event::DoubleJump });
        }

        if let Some((dodge_frame, sign)) = open_dodge {
            // The dodge torque ran this tick iff it was still flipping at the
            // tick's start (RocketSim re-checks flip time first; flip time
            // only grows while flipping).
            if p.is_flipping && p.flip_time < FLIP_TORQUE_TIME {
                let pitch = cur.controls.pitch;
                if pitch.signum() == sign && pitch.abs() >= CANCEL_MIN_PITCH {
                    out.push(Marker {
                        frame: k,
                        event: Event::Cancel { ticks_after_dodge: (k - dodge_frame) as u32, pitch },
                    });
                    open_dodge = None;
                }
            } else {
                open_dodge = None;
            }
        }

        if c.has_flipped && !p.has_flipped {
            let (forward, right) = cur.input.dodge_input().direction();
            // flip_rel_torque.y is the dodge's pitch direction; RocketSim
            // cancels with pitch input of the same sign.
            let ty = c.flip_rel_torque[1];
            let stall = forward == 0.0 && right == 0.0;
            out.push(Marker { frame: k, event: Event::Dodge { forward: if stall { 0.0 } else { forward }, right } });
            open_dodge = (ty != 0.0).then_some((k, ty.signum()));
        }

        let hit = &c.ball_hit;
        if hit.is_valid && last_touch != Some(hit.tick_count_when_hit) {
            let continued = last_touch.is_some_and(|t| hit.tick_count_when_hit == t + 1);
            if !continued {
                out.push(Marker { frame: k, event: Event::Touch });
            }
            last_touch = Some(hit.tick_count_when_hit);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::Frame;

    /// A timeline of frames built tick by tick.
    struct Tl(Vec<Frame>);

    impl Tl {
        fn new() -> Self {
            let mut f = Frame::default();
            f.car.is_on_ground = true;
            Self(vec![f])
        }
        /// Copy the last frame forward with `edit` applied (controls reset).
        fn tick(&mut self, edit: impl FnOnce(&mut Frame)) -> &mut Self {
            let mut f = *self.0.last().unwrap();
            f.tick += 1;
            f.arena_tick += 1;
            f.controls = Default::default();
            f.input = Default::default();
            if f.car.is_flipping {
                f.car.flip_time += 1.0 / 120.0;
                f.car.is_flipping = f.car.flip_time < FLIP_TORQUE_TIME;
            }
            edit(&mut f);
            self.0.push(f);
            self
        }
        fn idle(&mut self, n: usize) -> &mut Self {
            for _ in 0..n {
                self.tick(|_| {});
            }
            self
        }
        fn jump(&mut self) -> &mut Self {
            self.tick(|f| {
                f.controls.jump = true;
                f.car.is_jumping = true;
                f.car.has_jumped = true;
                f.car.is_on_ground = false;
            })
            .tick(|f| f.car.is_jumping = false)
        }
        /// Dodge with stick (forward, right): pitch = -forward.
        fn dodge(&mut self, forward: f32, right: f32) -> &mut Self {
            self.tick(|f| {
                f.controls.jump = true;
                f.controls.pitch = -forward;
                f.controls.yaw = right;
                f.input.dodge = [forward, right, 0.0];
                f.car.has_flipped = true;
                f.car.is_flipping = true;
                f.car.flip_time = 0.0;
                let n = forward.hypot(right);
                f.car.flip_rel_torque = if n > 0.0 { [-right / n, forward / n, 0.0] } else { [0.0; 3] };
            })
        }
        fn pitch(&mut self, pitch: f32, n: usize) -> &mut Self {
            for _ in 0..n {
                self.tick(|f| f.controls.pitch = pitch);
            }
            self
        }
        fn touch(&mut self) -> &mut Self {
            self.tick(|f| {
                f.car.ball_hit.is_valid = true;
                f.car.ball_hit.tick_count_when_hit = f.arena_tick - 1;
            })
        }
        fn markers(&self) -> Vec<(usize, &'static str)> {
            detect(&self.0).iter().map(|m| (m.frame, m.event.short())).collect()
        }
    }

    #[test]
    fn jump_dodge_cancel_touch() {
        let mut t = Tl::new();
        t.idle(10).jump().idle(5).dodge(1.0, -0.5).idle(4).pitch(1.0, 10).idle(20).touch();
        // jump at 11; dodge at 11+2+5 = 18; cancel 5 ticks later; touch at 18+4+10+20+1.
        assert_eq!(t.markers(), vec![(11, "J"), (18, "D"), (23, "C"), (53, "T")]);
        let m = detect(&t.0);
        let Event::Dodge { forward, right } = m[1].event else { panic!() };
        assert!((forward - 0.894).abs() < 1e-3 && (right + 0.447).abs() < 1e-3, "{forward} {right}");
        assert_eq!(m[2].event, Event::Cancel { ticks_after_dodge: 5, pitch: 1.0 });
    }

    #[test]
    fn backflip_cancels_with_forward_stick() {
        let mut t = Tl::new();
        t.jump().dodge(-1.0, 0.0).pitch(1.0, 5).pitch(-0.6, 3);
        // Pitch +1 continues a backflip (pitch -forward = +1 started it); -0.6 cancels.
        assert_eq!(t.markers(), vec![(1, "J"), (3, "D"), (9, "C")]);
    }

    #[test]
    fn weak_or_same_direction_pitch_is_not_a_cancel() {
        let mut t = Tl::new();
        t.jump().dodge(1.0, 0.0).pitch(0.49, 10).pitch(-1.0, 10);
        assert_eq!(t.markers(), vec![(1, "J"), (3, "D")]);
    }

    #[test]
    fn no_cancel_after_the_flip_torque_ends() {
        let mut t = Tl::new();
        // 0.65 s = 78 ticks of torque; stick back on tick 80 is too late.
        t.jump().dodge(1.0, 0.0).idle(79).pitch(1.0, 5);
        assert_eq!(t.markers(), vec![(1, "J"), (3, "D")]);
        // ...while the last torque tick still counts.
        let mut t = Tl::new();
        t.jump().dodge(1.0, 0.0).idle(77).pitch(1.0, 1);
        assert_eq!(t.markers(), vec![(1, "J"), (3, "D"), (81, "C")]);
    }

    #[test]
    fn side_flips_and_stalls_have_no_cancel() {
        let mut t = Tl::new();
        t.jump().dodge(0.0, 1.0).pitch(1.0, 5).pitch(-1.0, 5);
        assert_eq!(t.markers(), vec![(1, "J"), (3, "D")]);
        let mut t = Tl::new();
        t.jump().dodge(0.0, 0.0).pitch(1.0, 5);
        assert_eq!(t.markers(), vec![(1, "J"), (3, "D")]);
        assert_eq!(detect(&t.0)[1].event, Event::Dodge { forward: 0.0, right: 0.0 });
    }

    #[test]
    fn one_cancel_per_dodge() {
        let mut t = Tl::new();
        t.jump().dodge(1.0, 0.0).pitch(1.0, 3).pitch(0.0, 3).pitch(1.0, 3);
        assert_eq!(t.markers(), vec![(1, "J"), (3, "D"), (4, "C")]);
    }

    #[test]
    fn double_jump() {
        let mut t = Tl::new();
        t.jump().idle(3).tick(|f| {
            f.controls.jump = true;
            f.car.has_double_jumped = true;
        });
        assert_eq!(t.markers(), vec![(1, "J"), (6, "DJ")]);
    }

    #[test]
    fn consecutive_touches_are_one_marker() {
        let mut t = Tl::new();
        t.idle(3).touch().touch().touch().idle(10).touch();
        assert_eq!(t.markers(), vec![(4, "T"), (17, "T")]);
    }

    #[test]
    fn a_touch_before_the_first_frame_is_not_a_marker() {
        let mut t = Tl::new();
        t.0[0].car.ball_hit = crate::record::BallHit { is_valid: true, tick_count_when_hit: 0, ..Default::default() };
        t.idle(5);
        assert_eq!(t.markers(), vec![]);
    }
}
