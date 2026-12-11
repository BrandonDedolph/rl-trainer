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

/// The joint optimum per right-hand spawn, centre and side, in the user's
/// style (stick away from the flip, air roll toward it held from the first
/// jump), searched from their median flip by `speedflip_user` (see
/// docs/SPEEDFLIP.md). Centre-right is centre-left mirrored.
fn table(spawn: Spawn, side: Side) -> SpeedflipParams {
    let p = |steer_ticks: u32, jump_tick, jump_hold, jump_yaw, preaim, dodge_delay, dodge_angle_deg| {
        move |cancel_delay, cancel_pitch, cancel_hold, cancel_release, cancel_x, roll_start, roll_ticks| SpeedflipParams {
            side,
            steer: 0.0,
            steer_ticks,
            jump_tick,
            jump_hold,
            jump_yaw,
            preaim,
            dodge_delay,
            dodge_angle_deg,
            cancel_delay,
            cancel_pitch,
            cancel_hold,
            cancel_release,
            cancel_x,
            roll_dir: 1,
            roll_start,
            roll_ticks,
            land_steer: 0.0,
            land_steer_start: 0,
            land_steer_ticks: 0,
        }
    };
    match (spawn, side) {
        // Searched with first-wheel landings held to 20° (`--max-landing 20`): 1.7 ms
        // slower than the 40° optimum, landing at 16° instead of 38°.
        (Spawn::Center, Side::Left) => p(0, 54, 1, -0.70, 0, 14, -40.0)(1, 0.70, 75, 2, 0.0, -6, 121),
        (Spawn::Center, Side::Right) => table(Spawn::Center, Side::Left).mirrored(),
        (Spawn::DiagonalRight, Side::Left) => p(0, 45, 6, -0.08, 12, 12, -45.0)(1, 0.70, 101, 4, 0.40, -15, 115),
        (Spawn::DiagonalRight, Side::Right) => p(0, 54, 8, -0.40, 0, 12, -30.0)(1, 0.80, 126, 1, 0.50, -17, 107),
        (Spawn::OffCenterRight, Side::Left) => p(0, 53, 11, -0.08, 12, 12, -27.5)(1, 0.80, 129, 2, 0.30, -17, 104),
        (Spawn::OffCenterRight, Side::Right) => p(0, 52, 10, -1.0, 0, 20, -45.0)(6, 0.85, 69, 2, 0.47, -17, 134),
        _ => starting_point(side),
    }
}

/// The ideal speedflip for `spawn` dodging to `side`.
pub fn ideal(spawn: Spawn, side: Side) -> SpeedflipParams {
    match spawn {
        Spawn::DiagonalLeft | Spawn::OffCenterLeft => table(spawn.mirrored(), side.other()).mirrored(),
        _ => table(spawn, side),
    }
}

/// Time to ball (ticks) of each pinned ideal, checked by the regression test.
/// Re-pinned after vendor/PATCHES.md #44 (the flip cancel's 5-tick lag, which
/// the search above didn't have): the parameters are unchanged and no longer
/// searched optima (was 231, 228, 228, 231, 258, 272, 272, 258, 297, 297).
pub const IDEAL_TICKS: &[(Spawn, Side, u32)] = &[
    (Spawn::DiagonalRight, Side::Left, 247),
    (Spawn::DiagonalRight, Side::Right, 237),
    (Spawn::DiagonalLeft, Side::Left, 237),
    (Spawn::DiagonalLeft, Side::Right, 247),
    (Spawn::OffCenterRight, Side::Left, 275),
    (Spawn::OffCenterRight, Side::Right, 279),
    (Spawn::OffCenterLeft, Side::Left, 279),
    (Spawn::OffCenterLeft, Side::Right, 275),
    (Spawn::Center, Side::Left, 310),
    (Spawn::Center, Side::Right, 310),
];
