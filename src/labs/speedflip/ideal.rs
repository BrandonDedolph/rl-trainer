//! The pinned speedflips per kickoff spawn and side: the fastest ([`ideal`])
//! and the one to coach ([`coached`], the most forgiving of human error),
//! found by the search in `labs::speedflip::robust` (`cargo run --release
//! --bin speedflip -- --search` redoes it) and pinned here so they are stable
//! ghosts and regression tests. Only the right-hand spawns and the centre are
//! searched; the left-hand spawns are their mirror images.
//!
//! Searched on RocketSim with the dodge-timing patches (vendor/PATCHES.md
//! #44–#46): the flip cancel acts only from 5 ticks after the dodge press,
//! so in every flip here the cancel starts on D+5 whatever tick the stick
//! comes back; that tick still matters through the stick's sideways part
//! (yaw air control during the lag). See
//! docs/mechanics/findings/speedflip-optimum.md.
//!
//! The off-centre flips are provisional: they were searched before
//! vendor/PATCHES.md #47, when RocketSim (pickup radius 144) missed the small
//! boost pad at (0, −2816) that the game picks up in the air with the car
//! 171 uu away, so the search may favour paths that happen to reach the pad.
//! #47 (radius 175.6) is in now; the off-centre search needs re-running.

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
/// docs/SPEEDFLIP.md). Most bring the stick back a tick after the dodge
/// (the cancel itself acts from D+5): a tick earlier and the dodge reads the
/// stick back, which a human under ±2 ticks of error hits often (see
/// [`coached`]). Cases not listed are mirror images.
fn fastest_table(spawn: Spawn, side: Side) -> Option<SpeedflipParams> {
    #[rustfmt::skip]
    let p = match (spawn, side) {
        (Spawn::Center, Side::Left) => SpeedflipParams { side, steer: 0.00, steer_ticks: 0, jump_tick: 59, jump_hold: 8, jump_yaw: -0.60, preaim: 0, dodge_delay: 9, dodge_angle_deg: -45.0, cancel_delay: 5, cancel_pitch: 0.90, cancel_hold: 62, cancel_release: 35, cancel_x: -0.50, roll_dir: 1, roll_start: -7, roll_ticks: 126, land_steer: 0.00, land_steer_start: 0, land_steer_ticks: 0 },
        (Spawn::DiagonalRight, Side::Left) => SpeedflipParams { side, steer: -0.25, steer_ticks: 42, jump_tick: 59, jump_hold: 10, jump_yaw: -0.30, preaim: 0, dodge_delay: 12, dodge_angle_deg: 32.5, cancel_delay: 5, cancel_pitch: 0.85, cancel_hold: 72, cancel_release: 1, cancel_x: -0.50, roll_dir: 1, roll_start: 1, roll_ticks: 114, land_steer: 0.00, land_steer_start: 120, land_steer_ticks: 0 },
        (Spawn::DiagonalRight, Side::Right) => SpeedflipParams { side, steer: 0.00, steer_ticks: 0, jump_tick: 59, jump_hold: 7, jump_yaw: 0.20, preaim: 0, dodge_delay: 8, dodge_angle_deg: -37.5, cancel_delay: 1, cancel_pitch: 0.85, cancel_hold: 70, cancel_release: 23, cancel_x: -0.50, roll_dir: 1, roll_start: -13, roll_ticks: 123, land_steer: 0.00, land_steer_start: 0, land_steer_ticks: 0 },
        (Spawn::OffCenterRight, Side::Left) => SpeedflipParams { side, steer: -0.20, steer_ticks: 8, jump_tick: 61, jump_hold: 6, jump_yaw: 0.00, preaim: 0, dodge_delay: 7, dodge_angle_deg: 30.0, cancel_delay: 1, cancel_pitch: 0.85, cancel_hold: 77, cancel_release: 1, cancel_x: -0.50, roll_dir: 1, roll_start: 1, roll_ticks: 109, land_steer: 0.00, land_steer_start: 120, land_steer_ticks: 0 },
        (Spawn::OffCenterRight, Side::Right) => SpeedflipParams { side, steer: -0.30, steer_ticks: 43, jump_tick: 70, jump_hold: 10, jump_yaw: -0.70, preaim: 4, dodge_delay: 11, dodge_angle_deg: 45.0, cancel_delay: 4, cancel_pitch: 0.80, cancel_hold: 53, cancel_release: 0, cancel_x: -0.50, roll_dir: 1, roll_start: 1, roll_ticks: 116, land_steer: 0.00, land_steer_start: 120, land_steer_ticks: 0 },
        // The user's left flip from the left-hand spawns, searched on its own
        // (RocketSim isn't exactly mirror-symmetric).
        (Spawn::DiagonalLeft, Side::Left) => SpeedflipParams { side, steer: 0.00, steer_ticks: 0, jump_tick: 55, jump_hold: 12, jump_yaw: -0.50, preaim: 0, dodge_delay: 14, dodge_angle_deg: -20.0, cancel_delay: 1, cancel_pitch: 1.00, cancel_hold: 74, cancel_release: 5, cancel_x: -0.50, roll_dir: 1, roll_start: -8, roll_ticks: 123, land_steer: 0.00, land_steer_start: 0, land_steer_ticks: 0 },
        (Spawn::OffCenterLeft, Side::Left) => SpeedflipParams { side, steer: -0.30, steer_ticks: 42, jump_tick: 73, jump_hold: 10, jump_yaw: -0.60, preaim: 1, dodge_delay: 13, dodge_angle_deg: 45.0, cancel_delay: 4, cancel_pitch: 0.95, cancel_hold: 44, cancel_release: 4, cancel_x: 0.50, roll_dir: 1, roll_start: 1, roll_ticks: 113, land_steer: 0.00, land_steer_start: 120, land_steer_ticks: 0 },
        // Searched on its own: the mirror of offcenter_right's left flip
        // lands at 21.7° here.
        (Spawn::OffCenterLeft, Side::Right) => SpeedflipParams { side, steer: 0.00, steer_ticks: 0, jump_tick: 59, jump_hold: 8, jump_yaw: -0.60, preaim: 0, dodge_delay: 11, dodge_angle_deg: -17.5, cancel_delay: 1, cancel_pitch: 0.90, cancel_hold: 63, cancel_release: 39, cancel_x: -0.50, roll_dir: 1, roll_start: -14, roll_ticks: 126, land_steer: 0.00, land_steer_start: 0, land_steer_ticks: 0 },
        _ => return None,
    };
    Some(p)
}

/// The coached flip per spawn and side (cases not listed are mirror
/// images): the lowest mean
/// time to ball under human error ([`super::robust::HUMAN`]: every interval
/// ±2 ticks, the dodge and cancel stick ±5°), landing within 20° of flat
/// when done exactly, in any style: the best of every search (`speedflip
/// --search`, which tries air roll on and off and any stick angle, and
/// `--user-style` as a check), not held to the user's technique (see
/// docs/SPEEDFLIP.md).
fn coached_table(spawn: Spawn, side: Side) -> Option<SpeedflipParams> {
    #[rustfmt::skip]
    let p = match (spawn, side) {
        (Spawn::Center, Side::Left) => SpeedflipParams { side, steer: 0.00, steer_ticks: 0, jump_tick: 58, jump_hold: 8, jump_yaw: -0.60, preaim: 0, dodge_delay: 9, dodge_angle_deg: -45.0, cancel_delay: 3, cancel_pitch: 0.90, cancel_hold: 62, cancel_release: 40, cancel_x: -0.50, roll_dir: 1, roll_start: -14, roll_ticks: 133, land_steer: 0.00, land_steer_start: 0, land_steer_ticks: 0 },
        // Classic style: the user's style's best is as fast done exactly but
        // 55 ms slower on average (a cancel 2 ticks early turns it over).
        (Spawn::DiagonalRight, Side::Left) => SpeedflipParams { side, steer: -0.30, steer_ticks: 36, jump_tick: 65, jump_hold: 4, jump_yaw: -0.30, preaim: 0, dodge_delay: 9, dodge_angle_deg: 32.5, cancel_delay: 3, cancel_pitch: 0.85, cancel_hold: 71, cancel_release: 16, cancel_x: -0.40, roll_dir: 1, roll_start: 3, roll_ticks: 107, land_steer: 0.00, land_steer_start: 120, land_steer_ticks: 0 },
        (Spawn::DiagonalRight, Side::Right) => SpeedflipParams { side, steer: 0.00, steer_ticks: 0, jump_tick: 61, jump_hold: 6, jump_yaw: -0.30, preaim: 0, dodge_delay: 9, dodge_angle_deg: -30.0, cancel_delay: 3, cancel_pitch: 0.90, cancel_hold: 63, cancel_release: 40, cancel_x: 0.40, roll_dir: 1, roll_start: -4, roll_ticks: 116, land_steer: 0.00, land_steer_start: 0, land_steer_ticks: 0 },
        // Roll-held style (the user's): 7 ms faster on average than the
        // classic style's best (stick toward the flip, air roll after the dodge).
        (Spawn::OffCenterRight, Side::Left) => SpeedflipParams { side, steer: 0.00, steer_ticks: 0, jump_tick: 63, jump_hold: 12, jump_yaw: -0.50, preaim: 0, dodge_delay: 13, dodge_angle_deg: -5.0, cancel_delay: 3, cancel_pitch: 0.85, cancel_hold: 116, cancel_release: 0, cancel_x: 0.30, roll_dir: 1, roll_start: -16, roll_ticks: 104, land_steer: 0.00, land_steer_start: 0, land_steer_ticks: 0 },
        // Classic style (stick toward the flip, air roll after the dodge).
        (Spawn::OffCenterRight, Side::Right) => SpeedflipParams { side, steer: -0.30, steer_ticks: 42, jump_tick: 78, jump_hold: 3, jump_yaw: -0.70, preaim: 4, dodge_delay: 13, dodge_angle_deg: 45.0, cancel_delay: 3, cancel_pitch: 0.85, cancel_hold: 53, cancel_release: 33, cancel_x: -0.20, roll_dir: 1, roll_start: 4, roll_ticks: 95, land_steer: 0.00, land_steer_start: 120, land_steer_ticks: 0 },
        (Spawn::DiagonalLeft, Side::Left) => SpeedflipParams { side, steer: 0.00, steer_ticks: 0, jump_tick: 59, jump_hold: 12, jump_yaw: -0.40, preaim: 0, dodge_delay: 15, dodge_angle_deg: -15.0, cancel_delay: 3, cancel_pitch: 1.00, cancel_hold: 122, cancel_release: 3, cancel_x: 0.50, roll_dir: 1, roll_start: -8, roll_ticks: 100, land_steer: 0.00, land_steer_start: 0, land_steer_ticks: 0 },
        // Classic style.
        (Spawn::OffCenterLeft, Side::Left) => SpeedflipParams { side, steer: -0.35, steer_ticks: 42, jump_tick: 75, jump_hold: 7, jump_yaw: -0.40, preaim: 0, dodge_delay: 9, dodge_angle_deg: 45.0, cancel_delay: 5, cancel_pitch: 1.00, cancel_hold: 44, cancel_release: 2, cancel_x: 0.20, roll_dir: 1, roll_start: 4, roll_ticks: 110, land_steer: 0.00, land_steer_start: 120, land_steer_ticks: 0 },
        // Searched on its own: 6 ms faster on average than the mirror of
        // offcenter_right's left flip.
        (Spawn::OffCenterLeft, Side::Right) => SpeedflipParams { side, steer: 0.00, steer_ticks: 0, jump_tick: 60, jump_hold: 10, jump_yaw: -0.40, preaim: 0, dodge_delay: 11, dodge_angle_deg: -17.5, cancel_delay: 3, cancel_pitch: 0.90, cancel_hold: 63, cancel_release: 40, cancel_x: -0.10, roll_dir: 1, roll_start: -15, roll_ticks: 135, land_steer: 0.00, land_steer_start: 0, land_steer_ticks: 0 },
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
    (Spawn::DiagonalRight, Side::Left, 230, 231),
    (Spawn::DiagonalRight, Side::Right, 229, 230),
    (Spawn::DiagonalLeft, Side::Left, 229, 230),
    (Spawn::DiagonalLeft, Side::Right, 230, 231),
    (Spawn::OffCenterRight, Side::Left, 259, 261),
    (Spawn::OffCenterRight, Side::Right, 261, 262),
    (Spawn::OffCenterLeft, Side::Left, 261, 261),
    (Spawn::OffCenterLeft, Side::Right, 259, 259),
    (Spawn::Center, Side::Left, 298, 298),
    (Spawn::Center, Side::Right, 298, 298),
];
