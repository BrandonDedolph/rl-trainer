//! The live recording: every tick goes into the rolling recorder; each
//! attempt is saved to `data/recordings/` when it ends (on a background
//! thread, so the tick never waits on the disk) and kept in memory for the
//! replay.

use std::{collections::VecDeque, path::PathBuf, sync::Arc};

use bevy::prelude::*;
use rl_trainer::record::{
    CarInfo, End, Frame, Header, InputSettings, Kind, Pad, Recording, Start,
    recorder::{DEFAULT_CAPACITY, Recorder},
};

/// Ended attempts kept in memory (all of them are on disk too).
const RECENT: usize = 30;

/// An ended attempt, and where it was saved.
pub struct Attempt {
    pub rec: Arc<Recording>,
    pub path: PathBuf,
}

#[derive(Resource)]
pub struct Attempts {
    pub recorder: Recorder,
    /// Oldest first.
    pub recent: VecDeque<Attempt>,
    saved: u32,
}

impl Attempts {
    pub fn new(car: CarInfo, input: InputSettings) -> Self {
        let template = Header::new(Kind::Attempt, car, input);
        Self { recorder: Recorder::new(template, DEFAULT_CAPACITY), recent: VecDeque::new(), saved: 0 }
    }

    pub fn begin(&mut self, start: Start, pads: Vec<Pad>, first: Frame) {
        self.recorder.begin_attempt(start, pads, first);
    }

    pub fn push(&mut self, frame: Frame) {
        self.recorder.push(frame);
    }

    /// End the current attempt; save it unless it's too short to keep.
    pub fn end(&mut self, end: End) -> Option<Arc<Recording>> {
        let rec = Arc::new(self.recorder.end_attempt(end)?);
        self.saved += 1;
        let path = rec.default_path(self.saved);
        let (to_save, target) = (rec.clone(), path.clone());
        std::thread::spawn(move || match to_save.save(&target) {
            Ok(()) => info!("saved {} ({} ticks)", target.display(), to_save.ticks()),
            Err(e) => error!("{e}"),
        });
        if self.recent.len() == RECENT {
            self.recent.pop_front();
        }
        self.recent.push_back(Attempt { rec: rec.clone(), path });
        Some(rec)
    }
}
