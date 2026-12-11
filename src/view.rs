//! What the renderer shows, whoever produces it: the live sim or a replay.
//!
//! Each frame one producer fills [`ViewState`] (in [`ViewSet`]); the car,
//! ball and camera systems read only that. Live play and replay are the two
//! [`AppMode`]s.

use bevy::prelude::*;

use crate::sim::Snapshot;

#[derive(States, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AppMode {
    #[default]
    Live,
    Replay,
}

/// Systems that fill [`ViewState`] run in this set, before rendering reads it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ViewSet;

#[derive(Resource, Default)]
pub struct ViewState {
    /// The two ticks to draw between, and how far between them (0..1).
    pub prev: Snapshot,
    pub curr: Snapshot,
    pub alpha: f32,
    /// Game time since the last frame, in seconds (replay: scaled by the
    /// playback speed, zero while paused). Drives the camera's smoothing.
    pub dt: f32,
    /// Changes on every discontinuity (a reset, a scrub, switching modes),
    /// so the camera starts over instead of smoothing across the jump.
    pub cut: u64,
    /// After a cut: the ticks leading up to `prev` (oldest first, ending
    /// with `prev`), for the camera to re-run at the tick rate so it arrives
    /// already settled. Empty: start fresh.
    pub warmup: Vec<Snapshot>,
    /// A ghost car to draw beside the car (replay with a ghost loaded), cut
    /// along with the main view.
    pub ghost: Option<GhostView>,
}

/// The ghost's two ticks to draw between (its own alpha: a nudged
/// alignment can put it between ticks differently from the car).
#[derive(Clone, Copy, Default)]
pub struct GhostView {
    pub prev: Snapshot,
    pub curr: Snapshot,
    pub alpha: f32,
    /// The ghost's ball is somewhere else than the real one (after either
    /// car touched it): draw it too.
    pub show_ball: bool,
}

impl ViewState {
    pub fn cut(&mut self, warmup: Vec<Snapshot>) {
        self.cut = self.cut.wrapping_add(1);
        self.warmup = warmup;
    }
}

pub struct ViewPlugin;

impl Plugin for ViewPlugin {
    fn build(&self, app: &mut App) {
        app.init_state::<AppMode>().init_resource::<ViewState>();
    }
}
