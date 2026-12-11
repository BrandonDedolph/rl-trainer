//! A ghost: a second recording played on the same timeline as the one being
//! replayed (brief §1, §8), aligned at the kickoff's "go".
//!
//! Every kickoff recording starts at go: the live app's attempts start on
//! the reset tick, which is go (it has no countdown), and the simulated
//! kickoffs (`labs::speedflip::rlrec::kickoff_recording`) start right after
//! the countdown. So [`go_frame`] is frame 0 for those, and the ghost's
//! frame for the replay's frame `k` is `k + offset`, the offset starting at
//! the difference of the two go frames (and nudgeable by hand, e.g. to line
//! up two clips).

use std::path::Path;

use super::{Frame, Recording, Start};

/// The frame of "go" (the first tick inputs act, kickoff tick 0 is the
/// next frame). Frame 0 for every recording this app makes: a kickoff
/// attempt or simulated kickoff starts at go, and a clip or a goal reset has
/// no go, so it aligns at its start.
pub fn go_frame(rec: &Recording) -> usize {
    match rec.header.start {
        Start::Kickoff | Start::GoalReset | Start::Mid => 0,
    }
}

/// How a ghost lines up with the replayed recording: ghost frame = replay
/// frame + `offset`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Alignment {
    pub offset: i64,
}

impl Alignment {
    /// Both at their go.
    pub fn at_go(main: &Recording, ghost: &Recording) -> Self {
        Self { offset: go_frame(ghost) as i64 - go_frame(main) as i64 }
    }

    /// The ghost's position (fractional frame) at the replay's `pos`,
    /// clamped to its frames: before its start it waits on its first frame,
    /// after its end it holds its last.
    pub fn ghost_pos(&self, pos: f64, ghost_frames: usize) -> f64 {
        (pos + self.offset as f64).clamp(0.0, ghost_frames.saturating_sub(1) as f64)
    }

    /// The ghost's frame at the replay's frame `k`, clamped as [`Self::ghost_pos`].
    pub fn ghost_frame(&self, k: usize, ghost_frames: usize) -> usize {
        self.ghost_pos(k as f64, ghost_frames) as usize
    }

    /// The replay frame showing ghost frame `g` (may be past either end).
    pub fn main_frame(&self, g: usize) -> i64 {
        g as i64 - self.offset
    }

    /// Frames on the shared timeline: long enough for both.
    pub fn timeline_frames(&self, main_frames: usize, ghost_frames: usize) -> usize {
        main_frames.max((ghost_frames as i64 - self.offset).max(0) as usize)
    }
}

/// Load a recording to show as a ghost. Fails on files that can't serve as
/// one: unreadable, empty, or at another tick rate.
pub fn load(path: &Path) -> Result<Recording, String> {
    let rec = Recording::load(path)?;
    check(&rec).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(rec)
}

pub fn check(rec: &Recording) -> Result<(), String> {
    if rec.frames.len() < 2 {
        return Err("no ticks to show".into());
    }
    if (rec.header.tick_rate - 120.0).abs() > 1e-3 {
        return Err(format!("recorded at {} Hz, not 120", rec.header.tick_rate));
    }
    Ok(())
}

/// The ghost's frame at the replay's frame `k`.
pub fn frame_at<'a>(ghost: &'a [Frame], align: &Alignment, k: usize) -> Option<&'a Frame> {
    ghost.get(align.ghost_frame(k, ghost.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::{CarInfo, Header, InputSettings, Kind};
    use rocketsim_rs::sim::CarConfig;

    fn rec(n: usize, start: Start) -> Recording {
        let mut header = Header::new(Kind::Scripted, CarInfo::new("Octane", CarConfig::octane()), InputSettings::default());
        header.start = start;
        let frames = (0..n).map(|i| Frame { tick: i as u32, ..Default::default() }).collect();
        Recording { header, frames }
    }

    #[test]
    fn aligned_at_go_and_clamped() {
        let (a, b) = (rec(300, Start::Kickoff), rec(250, Start::Kickoff));
        let al = Alignment::at_go(&a, &b);
        assert_eq!(al.offset, 0);
        assert_eq!(al.ghost_frame(10, 250), 10);
        assert_eq!(al.ghost_frame(299, 250), 249);
        assert_eq!(al.timeline_frames(300, 250), 300);
        assert_eq!(frame_at(&b.frames, &al, 120).unwrap().tick, 120);

        // Nudged: the ghost runs 5 ticks behind.
        let al = Alignment { offset: -5 };
        assert_eq!(al.ghost_frame(3, 250), 0);
        assert_eq!(al.ghost_frame(10, 250), 5);
        assert!((al.ghost_pos(10.5, 250) - 5.5).abs() < 1e-9);
        assert_eq!(al.main_frame(5), 10);
        assert_eq!(al.timeline_frames(200, 250), 255);
    }

    #[test]
    fn loader_checks() {
        assert!(check(&rec(1, Start::Kickoff)).is_err());
        let mut r = rec(10, Start::Kickoff);
        assert!(check(&r).is_ok());
        r.header.tick_rate = 60.0;
        assert!(check(&r).is_err());

        let dir = std::env::temp_dir().join(format!("rlt-ghost-{}", std::process::id()));
        let path = dir.join("g.rlrec");
        let r = rec(40, Start::Kickoff);
        r.save(&path).unwrap();
        assert_eq!(load(&path).unwrap(), r);
        assert!(load(&dir.join("missing.rlrec")).is_err());
        std::fs::write(&path, b"not a recording").unwrap();
        assert!(load(&path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
