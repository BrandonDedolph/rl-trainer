//! Screenshots: F12 saves the window to `data/screenshots/<UTC time>.png`
//! (Bevy's screenshot API, so it works on a hidden workspace too).

use bevy::{
    prelude::*,
    render::view::screenshot::{Screenshot, save_to_disk},
};
use rl_trainer::record::{now_unix_ms, utc_stamp};

const DIR: &str = "data/screenshots";

pub struct ShotsPlugin;

impl Plugin for ShotsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, f12);
    }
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
