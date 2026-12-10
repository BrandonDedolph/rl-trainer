//! The pinned speedflips per kickoff spawn and side: the fastest ([`ideal`])
//! and the one to coach ([`coached`], the most forgiving of human error),
//! found by the search in `labs::speedflip::robust` (`cargo run --release
//! --bin speedflip -- --search` redoes it) and pinned here so they are stable
//! ghosts and regression tests. Only the right-hand spawns and the centre are
//! searched; the left-hand spawns are their mirror images.
//!
//! Provisional: searched before RocketSim was patched for the real game's
//! cancel lag (about 4 ticks after a dodge with full flip torque whatever
//! the stick says), so the 1–3-tick cancels here over-rotate in game. To be
//! searched again on the patched physics (docs/SPEEDFLIP.md).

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

/// The fastest flip per spawn and side, with the first
/// wheel's landing held to 20° off flat (`speedflip --search`, see
/// docs/SPEEDFLIP.md). Every one cancels a tick after the dodge, which a
/// human can't repeat: a tick earlier and the dodge reads the stick back
/// (see [`coached`]). Cases not listed are mirror images.
fn fastest_table(spawn: Spawn, side: Side) -> Option<SpeedflipParams> {
    #[rustfmt::skip]
    let p = match (spawn, side) {
        (Spawn::Center, Side::Left) => SpeedflipParams { side, steer: -0.20, steer_ticks: 33, jump_tick: 56, jump_hold: 6, jump_yaw: -0.30, preaim: 0, dodge_delay: 7, dodge_angle_deg: 32.5, cancel_delay: 1, cancel_pitch: 0.65, cancel_hold: 76, cancel_release: 0, cancel_x: -0.50, roll_dir: 1, roll_start: 1, roll_ticks: 117, land_steer: 0.00, land_steer_start: 120, land_steer_ticks: 0 },
        (Spawn::DiagonalRight, Side::Left) => SpeedflipParams { side, steer: -0.25, steer_ticks: 46, jump_tick: 60, jump_hold: 7, jump_yaw: -0.40, preaim: 2, dodge_delay: 11, dodge_angle_deg: 37.5, cancel_delay: 1, cancel_pitch: 0.60, cancel_hold: 76, cancel_release: 0, cancel_x: -0.40, roll_dir: 1, roll_start: 1, roll_ticks: 95, land_steer: 0.00, land_steer_start: 120, land_steer_ticks: 0 },
        (Spawn::DiagonalRight, Side::Right) => SpeedflipParams { side, steer: 0.00, steer_ticks: 0, jump_tick: 51, jump_hold: 4, jump_yaw: -0.10, preaim: 0, dodge_delay: 13, dodge_angle_deg: -42.5, cancel_delay: 1, cancel_pitch: 0.70, cancel_hold: 75, cancel_release: 4, cancel_x: -0.10, roll_dir: 1, roll_start: -7, roll_ticks: 121, land_steer: 0.00, land_steer_start: 0, land_steer_ticks: 0 },
        (Spawn::OffCenterRight, Side::Left) => SpeedflipParams { side, steer: 0.00, steer_ticks: 0, jump_tick: 55, jump_hold: 1, jump_yaw: -0.50, preaim: 0, dodge_delay: 12, dodge_angle_deg: -22.5, cancel_delay: 1, cancel_pitch: 0.70, cancel_hold: 76, cancel_release: 3, cancel_x: -0.50, roll_dir: 1, roll_start: -17, roll_ticks: 118, land_steer: 0.00, land_steer_start: 0, land_steer_ticks: 0 },
        (Spawn::OffCenterRight, Side::Right) => SpeedflipParams { side, steer: -0.25, steer_ticks: 48, jump_tick: 76, jump_hold: 5, jump_yaw: -1.00, preaim: 3, dodge_delay: 11, dodge_angle_deg: 42.5, cancel_delay: 1, cancel_pitch: 0.60, cancel_hold: 73, cancel_release: 0, cancel_x: -0.20, roll_dir: 1, roll_start: 1, roll_ticks: 102, land_steer: 0.00, land_steer_start: 120, land_steer_ticks: 0 },
        // The user's left flip from the left-hand spawns, searched on its own
        // (diag_right's right flip mirrored lands 23° off flat here).
        (Spawn::DiagonalLeft, Side::Left) => SpeedflipParams { side, steer: 0.00, steer_ticks: 0, jump_tick: 50, jump_hold: 11, jump_yaw: -0.10, preaim: 0, dodge_delay: 12, dodge_angle_deg: -45.0, cancel_delay: 1, cancel_pitch: 1.00, cancel_hold: 75, cancel_release: 5, cancel_x: -0.50, roll_dir: 1, roll_start: -13, roll_ticks: 120, land_steer: 0.00, land_steer_start: 0, land_steer_ticks: 0 },
        (Spawn::OffCenterLeft, Side::Left) => SpeedflipParams { side, steer: -0.25, steer_ticks: 48, jump_tick: 75, jump_hold: 5, jump_yaw: -1.00, preaim: 3, dodge_delay: 11, dodge_angle_deg: 42.5, cancel_delay: 1, cancel_pitch: 0.60, cancel_hold: 72, cancel_release: 1, cancel_x: -0.10, roll_dir: 1, roll_start: 1, roll_ticks: 98, land_steer: 0.00, land_steer_start: 120, land_steer_ticks: 0 },
        _ => return None,
    };
    Some(p)
}

/// The coached flip per spawn and side (cases not listed are mirror
/// images): the lowest mean
/// time to ball under human error ([`super::robust::HUMAN`]: every interval
/// ±2 ticks, the dodge and cancel stick ±5°), landing within 20° of flat
/// when done exactly, in the user's style (stick away from the flip, air roll
/// toward it held at the dodge) wherever that is within 10 ms of the best
/// style on average (`speedflip --search [--user-style]`, see
/// docs/SPEEDFLIP.md).
fn coached_table(spawn: Spawn, side: Side) -> Option<SpeedflipParams> {
    #[rustfmt::skip]
    let p = match (spawn, side) {
        (Spawn::Center, Side::Left) => SpeedflipParams { side, steer: 0.00, steer_ticks: 0, jump_tick: 57, jump_hold: 9, jump_yaw: -0.40, preaim: 0, dodge_delay: 10, dodge_angle_deg: -45.0, cancel_delay: 3, cancel_pitch: 0.65, cancel_hold: 65, cancel_release: 29, cancel_x: -0.40, roll_dir: 1, roll_start: -9, roll_ticks: 130, land_steer: 0.00, land_steer_start: 0, land_steer_ticks: 0 },
        (Spawn::DiagonalRight, Side::Left) => SpeedflipParams { side, steer: 0.00, steer_ticks: 0, jump_tick: 53, jump_hold: 11, jump_yaw: -1.00, preaim: 0, dodge_delay: 20, dodge_angle_deg: -45.0, cancel_delay: 3, cancel_pitch: 0.70, cancel_hold: 119, cancel_release: 1, cancel_x: 0.40, roll_dir: 1, roll_start: -20, roll_ticks: 115, land_steer: 0.00, land_steer_start: 0, land_steer_ticks: 0 },
        (Spawn::DiagonalRight, Side::Right) => SpeedflipParams { side, steer: 0.00, steer_ticks: 0, jump_tick: 56, jump_hold: 6, jump_yaw: 0.20, preaim: 0, dodge_delay: 8, dodge_angle_deg: -35.0, cancel_delay: 3, cancel_pitch: 0.65, cancel_hold: 70, cancel_release: 20, cancel_x: -0.30, roll_dir: 1, roll_start: -3, roll_ticks: 120, land_steer: 0.00, land_steer_start: 0, land_steer_ticks: 0 },
        // User style: 6 ms slower on average than the classic style's best
        // (stick 35° toward the flip, air roll from 3 ticks after the dodge)
        // and more forgiving.
        (Spawn::OffCenterRight, Side::Left) => SpeedflipParams { side, steer: 0.00, steer_ticks: 0, jump_tick: 66, jump_hold: 11, jump_yaw: -0.30, preaim: 0, dodge_delay: 12, dodge_angle_deg: -12.5, cancel_delay: 3, cancel_pitch: 0.50, cancel_hold: 108, cancel_release: 6, cancel_x: 0.20, roll_dir: 1, roll_start: -16, roll_ticks: 105, land_steer: 0.00, land_steer_start: 0, land_steer_ticks: 0 },
        // Classic style (stick toward the flip, air roll after the dodge):
        // the user's style is 85 ms slower on average here.
        (Spawn::OffCenterRight, Side::Right) => SpeedflipParams { side, steer: -0.25, steer_ticks: 48, jump_tick: 87, jump_hold: 8, jump_yaw: -0.50, preaim: 1, dodge_delay: 13, dodge_angle_deg: 45.0, cancel_delay: 3, cancel_pitch: 0.55, cancel_hold: 64, cancel_release: 2, cancel_x: 0.00, roll_dir: 1, roll_start: 3, roll_ticks: 109, land_steer: 0.00, land_steer_start: 120, land_steer_ticks: 0 },
        (Spawn::DiagonalLeft, Side::Left) => SpeedflipParams { side, steer: 0.00, steer_ticks: 0, jump_tick: 55, jump_hold: 3, jump_yaw: 0.20, preaim: 0, dodge_delay: 8, dodge_angle_deg: -32.5, cancel_delay: 3, cancel_pitch: 0.65, cancel_hold: 72, cancel_release: 16, cancel_x: -0.20, roll_dir: 1, roll_start: -4, roll_ticks: 130, land_steer: 0.00, land_steer_start: 0, land_steer_ticks: 0 },
        // Classic style: the user's style is 105 ms slower on average here.
        (Spawn::OffCenterLeft, Side::Left) => SpeedflipParams { side, steer: -0.25, steer_ticks: 51, jump_tick: 84, jump_hold: 8, jump_yaw: -0.30, preaim: 0, dodge_delay: 12, dodge_angle_deg: 42.5, cancel_delay: 3, cancel_pitch: 0.55, cancel_hold: 64, cancel_release: 6, cancel_x: 0.00, roll_dir: 1, roll_start: 3, roll_ticks: 109, land_steer: 0.00, land_steer_start: 120, land_steer_ticks: 0 },
        _ => return None,
    };
    Some(p)
}

/// `table`'s entry, or else the mirror image of the mirrored case's. The
/// user's left flip from the left-hand spawns is searched on its own:
/// RocketSim isn't exactly mirror-symmetric, and the mirror of a flip near
/// the 20° landing limit can land past it.
fn by_mirror(table: fn(Spawn, Side) -> Option<SpeedflipParams>, spawn: Spawn, side: Side) -> SpeedflipParams {
    table(spawn, side).unwrap_or_else(|| {
        let m = table(spawn.mirrored(), side.other()).expect("the table has one of each mirror pair");
        m.mirrored()
    })
}

/// The fastest speedflip for `spawn` dodging to `side` (landing within 20°
/// of flat), done exactly.
pub fn ideal(spawn: Spawn, side: Side) -> SpeedflipParams {
    by_mirror(fastest_table, spawn, side)
}

/// The speedflip to coach for `spawn` and `side`: nearly as fast as
/// [`ideal`] and far more forgiving of human timing and stick error.
pub fn coached(spawn: Spawn, side: Side) -> SpeedflipParams {
    by_mirror(coached_table, spawn, side)
}

/// Touch tick + 1 (ticks from go) of each pinned flip: (spawn, side, [`ideal`],
/// [`coached`]), checked by the regression test.
pub const PINNED_TICKS: &[(Spawn, Side, u32, u32)] = &[
    (Spawn::DiagonalRight, Side::Left, 230, 230),
    (Spawn::DiagonalRight, Side::Right, 228, 229),
    (Spawn::DiagonalLeft, Side::Left, 227, 230),
    (Spawn::DiagonalLeft, Side::Right, 230, 230),
    (Spawn::OffCenterRight, Side::Left, 258, 261),
    (Spawn::OffCenterRight, Side::Right, 261, 263),
    (Spawn::OffCenterLeft, Side::Left, 261, 262),
    (Spawn::OffCenterLeft, Side::Right, 258, 261),
    (Spawn::Center, Side::Left, 297, 298),
    (Spawn::Center, Side::Right, 297, 298),
];
