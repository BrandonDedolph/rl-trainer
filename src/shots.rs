//! Screenshots: F12 saves the window to `data/screenshots/<UTC time>.png`
//! (Bevy's screenshot API, so it works on a hidden workspace too).
//!
//! `--export <dir>` saves a replay as numbered PNGs, one per tick, and quits.
//! The playhead moves one tick per drawn frame, so nothing is dropped however slow the
//! machine is; ffmpeg turns them into a clip at any speed.

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use bevy::{
    prelude::*,
    render::view::screenshot::{Screenshot, save_to_disk},
};
use rl_trainer::record::{now_unix_ms, utc_stamp};

use crate::{replay::Playback, view::ViewSet};

const DIR: &str = "data/screenshots";
/// Real time for the models to load before the first exported frame.
const EXPORT_WARMUP: Duration = Duration::from_secs(8);

pub struct ShotsPlugin;

impl Plugin for ShotsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, f12);
    }
}

/// `--export <dir>`: where the frames go, and the last tick to save. While
/// this exists the UI isn't drawn.
#[derive(Resource)]
pub struct Export {
    pub dir: PathBuf,
    /// `None`: to the end of the recording.
    pub end: Option<f64>,
}

pub struct ExportPlugin;

impl Plugin for ExportPlugin {
    fn build(&self, app: &mut App) {
        // Before the view is filled, so each frame shows the tick it's named for.
        app.add_systems(Update, export.before(ViewSet));
    }
}

#[allow(clippy::too_many_arguments)]
fn export(
    mut commands: Commands,
    export: Res<Export>,
    pb: Option<ResMut<Playback>>,
    pending: Query<(), With<Screenshot>>,
    mut opened: Local<Option<Instant>>,
    mut started: Local<bool>,
    mut done: Local<bool>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(mut pb) = pb else { return };
    if *done {
        // The last frames are still being read back and written.
        if pending.is_empty() {
            exit.write(AppExit::Success);
        }
        return;
    }
    let from = *opened.get_or_insert_with(|| {
        std::fs::create_dir_all(&export.dir).unwrap_or_else(|e| panic!("{}: {e}", export.dir.display()));
        Instant::now()
    });
    pb.playing = false;
    if from.elapsed() < EXPORT_WARMUP {
        return;
    }
    if std::mem::replace(&mut *started, true) {
        pb.pos = (pb.pos.floor() + 1.0).min(pb.last_tick());
    }
    let path = export.dir.join(format!("{:05}.png", pb.pos.round() as usize));
    commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
    *done = pb.pos >= export.end.unwrap_or(f64::MAX).min(pb.last_tick());
}

fn f12(mut commands: Commands, keys: Res<ButtonInput<KeyCode>>) {
    if keys.just_pressed(KeyCode::F12) {
        if let Err(e) = std::fs::create_dir_all(DIR) {
            error!("{DIR}: {e}");
            return;
        }
        let ms = now_unix_ms();
        let path = format!("{DIR}/{}-{:03}.png", utc_stamp(ms), ms % 1000);
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
    }
}
