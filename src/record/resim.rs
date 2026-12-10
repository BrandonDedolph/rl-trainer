//! Capture frames from an arena, and re-simulate a recording from its first
//! frame and its inputs (the determinism check; later, ghosts and
//! what-if runs, §8 and §14). Needs `rocketsim_rs::init` first.

use std::pin::Pin;

use rocketsim_rs::{
    cxx::UniquePtr,
    sim::{Arena, CarControls, Team},
};

use super::{Ball, Car, Frame, Input, Pad, RawPad, Recording};

/// A standard soccar arena with the recording's car, set up like the app's.
pub fn arena_for(rec: &Recording) -> (UniquePtr<Arena>, u32) {
    let mut arena = Arena::default_standard();
    let team = if rec.header.car.team == 0 { Team::Blue } else { Team::Orange };
    let id = arena.pin_mut().add_car(team, &rec.header.car.config());
    (arena, id)
}

/// The arena's state after a tick, as a frame (`tick` is left at 0 for the
/// recorder to number).
pub fn capture(mut arena: Pin<&mut Arena>, car_id: u32, controls: CarControls, input: Input, raw: RawPad) -> Frame {
    Frame {
        tick: 0,
        arena_tick: arena.as_mut().get_tick_count(),
        controls: controls.into(),
        input,
        raw,
        car: Car::from(&arena.as_mut().get_car(car_id)),
        ball: Ball::from(&arena.as_mut().get_ball()),
    }
}

/// Boost pad states, in arena order.
pub fn pads(arena: &Arena) -> Vec<Pad> {
    (0..arena.num_pads()).map(|i| Pad::from(&arena.get_pad_state(i))).collect()
}

/// Put an arena in a frame's state. `set_car` also sets RocketSim's hidden
/// last-tick wheel contact (RLCAL patch #8's gates) from the frame's
/// `wheels_with_contact` and `wheels_have_world_contact`, so stepping on
/// from here is exactly what followed the frame when it was recorded.
pub fn put(mut arena: Pin<&mut Arena>, car_id: u32, frame: &Frame, pads: &[Pad]) {
    arena.as_mut().set_car(car_id, (&frame.car).into()).expect("car exists");
    arena.as_mut().set_ball((&frame.ball).into());
    for (i, p) in pads.iter().enumerate() {
        arena.as_mut().set_pad_state(i, p.into());
    }
}

/// Call right after a reset (kickoff or goal), before recording the
/// attempt's first frame: puts the car and the ball back into their own
/// state, so that the first frame is a state `set_car` and `set_ball`
/// reproduce exactly.
///
/// `CarState` and `BallState` positions and velocities are in uu, Bullet's
/// in metres (`uu = m * 50`, `m = uu * (1/50)`), and that round trip isn't
/// the identity in f32: a spawn like the diagonal kickoff's y = -2560 reads
/// back as -2559.9998, which `set_car` puts a metre-ulp away from the
/// spawn. After one round trip the state is stable (a metre value that came
/// from `uu * (1/50)` survives the next one unchanged), so re-simulating
/// from the recorded first frame is bit for bit. This moves the spawn by at
/// most an ulp. (No tick is needed for RLCAL patch #8's last-tick wheel
/// contact: `set_car` and the reset set it from the state.)
pub fn snap(mut arena: Pin<&mut Arena>, car_id: u32) {
    let car = arena.as_mut().get_car(car_id);
    arena.as_mut().set_car(car_id, car).expect("car exists");
    let ball = arena.as_mut().get_ball();
    arena.as_mut().set_ball(ball);
}

/// Re-simulate `rec` in a fresh arena: frame 0's state, then every later
/// frame's controls. Returns the new frames (same length; frame 0 copied).
///
/// Bit for bit from an attempt's first frame (after [`snap`]). From a frame
/// in the middle (a clip) it matches to float rounding (~1e-4 uu/s): the
/// recorded uu state doesn't give back the exact metre state (see [`snap`]),
/// and the fresh arena lacks the original's other per-tick Bullet state.
pub fn resimulate(rec: &Recording) -> Vec<Frame> {
    let Some(first) = rec.frames.first() else {
        return Vec::new();
    };
    let (mut arena, id) = arena_for(rec);
    // Ball-hit bookkeeping compares against the arena's tick count: match it.
    // (Live attempts start at 0; only clips need this.)
    if first.arena_tick > 0 {
        arena.pin_mut().step(first.arena_tick as u32);
    }
    put(arena.pin_mut(), id, first, &rec.header.pads);

    let mut out = Vec::with_capacity(rec.frames.len());
    out.push(*first);
    for f in &rec.frames[1..] {
        let controls: CarControls = f.controls.into();
        arena.pin_mut().set_car_controls(id, controls).expect("car exists");
        arena.pin_mut().step(1);
        let mut g = capture(arena.pin_mut(), id, controls, f.input, f.raw);
        g.tick = f.tick;
        out.push(g);
    }
    out
}

/// The first frame whose car or ball state differs (bit for bit), if any.
pub fn first_divergence(a: &[Frame], b: &[Frame]) -> Option<usize> {
    let n = a.len().min(b.len());
    (0..n)
        .find(|&i| a[i].car != b[i].car || a[i].ball != b[i].ball || a[i].arena_tick != b[i].arena_tick)
        .or((a.len() != b.len()).then_some(n))
}
