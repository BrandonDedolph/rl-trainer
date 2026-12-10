//! The always-on recorder: a rolling buffer of the last few minutes of ticks,
//! cut into attempts.
//!
//! An **attempt** runs from a reset (kickoff reset, goal reset, app start, or
//! coming back from replay) to the next one. Its first frame is the state
//! right after the reset. When an attempt ends, [`Recorder::end_attempt`]
//! hands it back as a [`Recording`] for saving.
//!
//! The same buffer serves freeplay clips later (§14): [`Recorder::clip`] cuts
//! the last N ticks regardless of attempts. Pushing a frame is a copy into a
//! preallocated ring, so recording costs nothing noticeable per tick.

use std::collections::VecDeque;

use super::{End, Frame, Header, Kind, Pad, Recording, Start};

/// Five minutes at 120 Hz (~15 MB). Longer attempts keep their last five minutes.
pub const DEFAULT_CAPACITY: usize = 5 * 60 * 120;
/// Attempts shorter than this (e.g. a double-tapped reset) aren't saved.
pub const MIN_ATTEMPT_TICKS: u32 = 30;

pub struct Recorder {
    ring: VecDeque<Frame>,
    capacity: usize,
    /// Frames ever pushed; the ring holds the last `ring.len()` of them.
    pushed: u64,
    /// Index (in `pushed` numbering) of the current attempt's first frame.
    attempt_first: Option<u64>,
    attempt_start: Start,
    attempt_pads: Vec<Pad>,
    /// Header template: car, input settings, version.
    template: Header,
}

impl Recorder {
    pub fn new(template: Header, capacity: usize) -> Self {
        Self {
            ring: VecDeque::with_capacity(capacity),
            capacity,
            pushed: 0,
            attempt_first: None,
            attempt_start: Start::Kickoff,
            attempt_pads: Vec::new(),
            template,
        }
    }

    /// Start an attempt at `first` (the state right after the reset; its
    /// `tick` is renumbered to 0).
    pub fn begin_attempt(&mut self, start: Start, pads: Vec<Pad>, first: Frame) {
        self.attempt_first = Some(self.pushed);
        self.attempt_start = start;
        self.attempt_pads = pads;
        self.push(Frame { tick: 0, ..first });
    }

    /// Record one tick. `frame.tick` is set here (ticks since the attempt start).
    pub fn push(&mut self, mut frame: Frame) {
        if let Some(first) = self.attempt_first {
            frame.tick = (self.pushed - first) as u32;
        }
        if self.ring.len() == self.capacity {
            self.ring.pop_front();
        }
        self.ring.push_back(frame);
        self.pushed += 1;
    }

    /// Ticks in the current attempt so far.
    pub fn attempt_ticks(&self) -> u32 {
        self.attempt_first.map_or(0, |first| (self.pushed - first).saturating_sub(1) as u32)
    }

    /// The current attempt so far, without ending it.
    pub fn current_attempt(&self, end: End) -> Option<Recording> {
        let first = self.attempt_first?;
        let oldest = self.pushed - self.ring.len() as u64;
        let truncated = first < oldest;
        let skip = first.saturating_sub(oldest) as usize;
        let mut frames: Vec<Frame> = self.ring.iter().skip(skip).copied().collect();
        if frames.is_empty() {
            return None;
        }
        let mut header = self.header(Kind::Attempt, end);
        header.start = if truncated { Start::Mid } else { self.attempt_start };
        // The ring lost the pads' start state with the first frames.
        header.pads = if truncated { Vec::new() } else { self.attempt_pads.clone() };
        renumber(&mut frames);
        Some(Recording { header, frames })
    }

    /// End the current attempt. Returns it if it's long enough to keep.
    pub fn end_attempt(&mut self, end: End) -> Option<Recording> {
        let rec = self.current_attempt(end);
        self.attempt_first = None;
        rec.filter(|r| r.ticks() >= MIN_ATTEMPT_TICKS)
    }

    /// The last `ticks` ticks (plus the frame before them as the start state),
    /// across attempt boundaries.
    pub fn clip(&self, ticks: u32) -> Option<Recording> {
        let n = (ticks as usize + 1).min(self.ring.len());
        if n == 0 {
            return None;
        }
        let mut frames: Vec<Frame> = self.ring.iter().skip(self.ring.len() - n).copied().collect();
        renumber(&mut frames);
        let mut header = self.header(Kind::Clip, End::Open);
        header.start = Start::Mid;
        Some(Recording { header, frames })
    }

    fn header(&self, kind: Kind, end: End) -> Header {
        Header { kind, end, created_unix_ms: super::now_unix_ms(), ..self.template.clone() }
    }
}

fn renumber(frames: &mut [Frame]) {
    for (i, f) in frames.iter_mut().enumerate() {
        f.tick = i as u32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::{CarInfo, InputSettings};
    use rocketsim_rs::sim::CarConfig;

    fn recorder(cap: usize) -> Recorder {
        let h = Header::new(Kind::Attempt, CarInfo::new("Octane", CarConfig::octane()), InputSettings::default());
        Recorder::new(h, cap)
    }

    fn frame(x: f32) -> Frame {
        let mut f = Frame::default();
        f.car.pos[0] = x;
        f
    }

    #[test]
    fn attempts_run_from_reset_to_reset() {
        let mut r = recorder(1000);
        r.begin_attempt(Start::Kickoff, vec![], frame(0.0));
        for i in 1..=40 {
            r.push(frame(i as f32));
        }
        assert_eq!(r.attempt_ticks(), 40);
        let a = r.end_attempt(End::Reset).unwrap();
        assert_eq!(a.frames.len(), 41);
        assert_eq!((a.frames[0].car.pos[0], a.frames[40].car.pos[0]), (0.0, 40.0));
        assert_eq!(a.frames[40].tick, 40);
        assert_eq!((a.header.start, a.header.end), (Start::Kickoff, End::Reset));

        r.begin_attempt(Start::GoalReset, vec![], frame(100.0));
        for i in 1..=35 {
            r.push(frame(100.0 + i as f32));
        }
        let b = r.end_attempt(End::Replay).unwrap();
        assert_eq!(b.frames[0].car.pos[0], 100.0);
        assert_eq!(b.frames.iter().map(|f| f.tick).collect::<Vec<_>>(), (0..=35).collect::<Vec<_>>());
        assert_eq!(b.header.start, Start::GoalReset);
    }

    #[test]
    fn short_attempts_are_dropped() {
        let mut r = recorder(1000);
        r.begin_attempt(Start::Kickoff, vec![], frame(0.0));
        r.push(frame(1.0));
        assert!(r.end_attempt(End::Reset).is_none());
        assert_eq!(r.attempt_ticks(), 0);
    }

    #[test]
    fn long_attempts_keep_their_end() {
        let mut r = recorder(100);
        r.begin_attempt(Start::Kickoff, vec![], frame(0.0));
        for i in 1..=250 {
            r.push(frame(i as f32));
        }
        let a = r.end_attempt(End::Reset).unwrap();
        assert_eq!(a.frames.len(), 100);
        assert_eq!(a.frames[0].car.pos[0], 151.0);
        assert_eq!(a.frames[0].tick, 0);
        assert_eq!(a.header.start, Start::Mid);
    }

    #[test]
    fn clips_cross_attempts() {
        let mut r = recorder(1000);
        r.begin_attempt(Start::Kickoff, vec![], frame(0.0));
        for i in 1..=50 {
            r.push(frame(i as f32));
        }
        r.end_attempt(End::Reset);
        r.begin_attempt(Start::Kickoff, vec![], frame(1000.0));
        for i in 1..=5 {
            r.push(frame(1000.0 + i as f32));
        }
        let c = r.clip(10).unwrap();
        assert_eq!(c.frames.len(), 11);
        assert_eq!(c.frames[0].car.pos[0], 46.0);
        assert_eq!(c.frames[10].car.pos[0], 1005.0);
        assert_eq!(c.header.kind, Kind::Clip);
    }
}
