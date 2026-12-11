//! Scripted attempts: a virtual pad driven through the same input rules and
//! recorder as the app, for tests, demo recordings and (later) scripted
//! ghosts (§8). Needs `rocketsim_rs::init` first.

use rocketsim_rs::sim::{Arena, CarControls, Team};

use super::{Frame, Header, Kind, Recording, Start, recorder::Recorder, resim};
use crate::input::{InputMap, Pad, PadAxis, PadButton, rl_dodge_controls};

/// A pad whose controls are set by code.
#[derive(Debug, Clone, Default)]
pub struct ScriptPad {
    buttons: Vec<(PadButton, f32)>,
    axes: Vec<(PadAxis, f32)>,
}

impl ScriptPad {
    pub fn clear(&mut self) {
        self.buttons.clear();
        self.axes.clear();
    }
    pub fn set_button(&mut self, b: PadButton, v: f32) {
        self.buttons.retain(|(x, _)| *x != b);
        self.buttons.push((b, v));
    }
    pub fn set_axis(&mut self, a: PadAxis, v: f32) {
        self.axes.retain(|(x, _)| *x != a);
        self.axes.push((a, v));
    }
}

impl Pad for ScriptPad {
    fn button(&self, b: PadButton) -> f32 {
        self.buttons.iter().find(|(x, _)| *x == b).map_or(0.0, |(_, v)| *v)
    }
    fn axis(&self, a: PadAxis) -> f32 {
        self.axes.iter().find(|(x, _)| *x == a).map_or(0.0, |(_, v)| *v)
    }
}

/// An arena set up like the app's, with `history` ticks already played
/// (so the physics engine has a past, as it does live), then reset to the
/// kickoff `seed` the way the app resets, then `ticks` ticks of `script`
/// recorded as an attempt. `script(tick, last frame, pad)` sets the pad
/// for tick 1..=ticks (the pad starts each tick cleared).
pub fn kickoff_attempt(
    map: &InputMap,
    header: Header,
    seed: u32,
    history: u32,
    ticks: u32,
    mut script: impl FnMut(u32, &Frame, &mut ScriptPad),
) -> Recording {
    let dodge_deadzone = header.car.dodge_deadzone;
    let mut arena = Arena::default_standard();
    let id = arena.pin_mut().add_car(Team::Blue, &header.car.config());
    arena.pin_mut().set_goal_scored_callback(|arena, _, _| arena.reset_to_random_kickoff(None), 0);
    let mut recorder = Recorder::new(Header { kind: Kind::Scripted, ..header }, ticks as usize + 1);
    let mut pad = ScriptPad::default();

    // Some history: drive and jump around.
    arena.pin_mut().reset_to_random_kickoff(Some(seed.wrapping_add(1)));
    for t in 0..history {
        let c = CarControls { throttle: 1.0, steer: 0.3, jump: t % 90 < 10, boost: t % 50 < 20, ..Default::default() };
        arena.pin_mut().set_car_controls(id, c).unwrap();
        arena.pin_mut().step(1);
    }

    // The app's reset (sim::Sim::reset_kickoff).
    arena.pin_mut().reset_to_random_kickoff(Some(seed));
    resim::snap(arena.pin_mut(), id);
    arena.pin_mut().reset_tick_count();
    let first = resim::capture(arena.pin_mut(), id, CarControls::default(), Default::default(), Default::default());
    let pads = resim::pads(&arena);
    recorder.begin_attempt(Start::Kickoff, pads, first);

    // The app's tick (sim::Sim::tick).
    let mut last: Frame = first;
    for t in 1..=ticks {
        pad.clear();
        script(t, &last, &mut pad);
        let input = map.read(&pad);
        let controls =
            rl_dodge_controls(&input, last.controls.jump, last.car.is_on_ground, last.car.is_flipping, dodge_deadzone);
        arena.pin_mut().set_car_controls(id, controls).unwrap();
        arena.pin_mut().step(1);
        last = resim::capture(arena.pin_mut(), id, controls, (&input).into(), map.raw(&pad));
        recorder.push(last);
    }
    let mut rec = recorder.current_attempt(super::End::Open).expect("an attempt");
    rec.header.kind = Kind::Scripted;
    rec
}

/// A kickoff speedflip-ish attempt on the user's bindings: full throttle and
/// boost, jump at tick 20, diagonal dodge at tick 30 (stick forward and
/// left), stick pulled back from tick 36 to 60 (the cancel), then steering
/// at the ball once back on the ground.
pub fn speedflip_script(t: u32, last: &Frame, pad: &mut ScriptPad) {
    pad.set_button(PadButton::RightTrigger2, 1.0); // throttle
    pad.set_button(PadButton::RightTrigger, 1.0); // boost
    if (20..26).contains(&t) {
        pad.set_button(PadButton::South, 1.0);
    }
    if (29..32).contains(&t) {
        pad.set_axis(PadAxis::LeftStickY, 1.0);
        pad.set_axis(PadAxis::LeftStickX, -0.6);
    }
    if (30..32).contains(&t) {
        pad.set_button(PadButton::South, 1.0);
    }
    if (36..60).contains(&t) {
        pad.set_axis(PadAxis::LeftStickY, -1.0);
    }
    if t >= 60 && last.car.is_on_ground {
        // Steer toward the ball: the sign of its angle off the car's nose.
        let c = &last.car;
        let to_ball = [last.ball.pos[0] - c.pos[0], last.ball.pos[1] - c.pos[1]];
        let (fwd, right) = (c.rot[0], c.rot[1]);
        let ahead = to_ball[0] * fwd[0] + to_ball[1] * fwd[1];
        let side = to_ball[0] * right[0] + to_ball[1] * right[1];
        pad.set_axis(PadAxis::LeftStickX, (2.0 * side.atan2(ahead)).clamp(-1.0, 1.0));
    }
}
