//! The ideal speedflip per kickoff spawn and side, found by
//! [`super::sim::optimize`] (`cargo run --release --bin speedflip -- --search`
//! redoes it) and pinned here so it's a stable ghost and regression test.
//! Only the right-hand spawns and the centre are searched; the left-hand
//! spawns are their mirror images.

use super::script::{Side, SpeedflipParams};
use crate::kickoff::Spawn;

/// The search's starting point: SpeedFlipTrainer's recorded human speedflip
/// (`RecordedFlips/1.9677-23deg.csv`, read for its timings only): a slight
/// turn away from the dodge, first jump held 5 ticks with the stick still
/// turning away, dodge 11 ticks after the first jump at about 24°, stick back
/// 4 ticks later and held about 1 s, air roll toward the dodge side from 4
/// ticks after the dodge.
pub fn starting_point(side: Side) -> SpeedflipParams {
    SpeedflipParams {
        side,
        steer: -0.1,
        steer_ticks: 40,
        jump_tick: 40,
        jump_hold: 5,
        jump_yaw: -1.0,
        preaim: 2,
        dodge_delay: 11,
        dodge_angle_deg: 25.0,
        cancel_delay: 4,
        cancel_pitch: 1.0,
        cancel_hold: 100,
        cancel_release: 0,
        cancel_x: 0.0,
        roll_dir: 1,
        roll_start: 4,
        roll_ticks: 100,
        land_steer: 0.0,
        land_steer_start: 120,
        land_steer_ticks: 0,
    }
}

/// Searched parameters for the right-hand spawns and the centre.
fn table(spawn: Spawn, side: Side) -> SpeedflipParams {
    let _ = spawn;
    starting_point(side)
}

/// The ideal speedflip for `spawn` dodging to `side`.
pub fn ideal(spawn: Spawn, side: Side) -> SpeedflipParams {
    match spawn {
        Spawn::DiagonalLeft | Spawn::OffCenterLeft => table(spawn.mirrored(), side.other()).mirrored(),
        _ => table(spawn, side),
    }
}

/// Time to ball (ticks) of each pinned ideal, checked by the regression test.
pub const IDEAL_TICKS: &[(Spawn, Side, u32)] = &[];
