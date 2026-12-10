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

/// Put an arena in a frame's state.
pub fn put(mut arena: Pin<&mut Arena>, car_id: u32, frame: &Frame, pads: &[Pad]) {
    arena.as_mut().set_car(car_id, (&frame.car).into()).expect("car exists");
    arena.as_mut().set_ball((&frame.ball).into());
    for (i, p) in pads.iter().enumerate() {
        arena.as_mut().set_pad_state(i, p.into());
    }
}

/// Call right after a reset (kickoff or goal), before recording the
/// attempt's first frame, so the attempt re-simulates exactly.
///
/// RocketSim keeps state that `CarState` doesn't carry and `set_car`
/// doesn't reset: RLCAL patch #8's last-tick wheel contact
/// (`Car::_prevNumWheelsInContact`, `_prevWheelsHaveWorldContact`), which
/// gates the first tick's sticky and air forces. After a reset it still
/// holds the car's pre-reset contact (e.g. airborne), where a fresh arena
/// has 4 wheels down, so the first tick differed (e.g. 2.8 vs 0.14 uu/s
/// vertical). This runs one tick in place and puts the state back: the
/// gate then holds the spawn's own contact, as a fresh car's does, and
/// nothing else changes.
pub fn settle_after_reset(mut arena: Pin<&mut Arena>, car_id: u32) {
    let first = capture(arena.as_mut(), car_id, CarControls::default(), Input::default(), RawPad::default());
    let pads = pads(&arena);
    arena.as_mut().set_car_controls(car_id, CarControls::default()).expect("car exists");
    arena.as_mut().step(1);
    put(arena.as_mut(), car_id, &first, &pads);
    arena.as_mut().reset_tick_count();
}

/// Re-simulate `rec` in a fresh arena: frame 0's state, then every later
/// frame's controls. Returns the new frames (same length; frame 0 copied).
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
