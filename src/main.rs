//! RL Mechanics Trainer (M1b): RocketSim in-process, rendered with Bevy.
//!
//! Run from the repo root (needs ./collision_meshes and ./config/controls.toml):
//!   cargo run --release

mod pad;
mod render;
mod sim;
mod ui;

use bevy::{
    prelude::*,
    window::PresentMode,
    winit::{UpdateMode, WinitSettings},
};
use bevy_egui::EguiPlugin;
use rl_trainer::{
    config::{ArenaSettings, AssetSettings, CameraSettings, Config},
    input::InputMap,
};

const CONFIG_PATH: &str = "config/controls.toml";

/// User settings loaded once at startup.
#[derive(Resource)]
pub struct Settings {
    pub input: InputMap,
    pub camera: CameraSettings,
    pub arena: ArenaSettings,
    pub assets: AssetSettings,
    pub dodge_deadzone: f32,
}

fn main() {
    let cfg = Config::load(CONFIG_PATH).unwrap_or_else(|e| panic!("{e}"));
    let settings = Settings {
        input: InputMap::from_config(&cfg).unwrap_or_else(|e| panic!("{CONFIG_PATH}: {e}")),
        camera: cfg.camera.clone(),
        arena: cfg.arena.clone(),
        assets: cfg.assets.clone(),
        dodge_deadzone: cfg.controls.dodge_deadzone,
    };

    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "RL Trainer".into(),
                // Uncapped, no vsync: lowest input-to-display latency (brief §6 M1b).
                present_mode: PresentMode::AutoNoVsync,
                ..default()
            }),
            ..default()
        }))
        // Full rate even when unfocused: you drive with the pad, not the window
        // (Bevy's default drops unfocused windows to 60 Hz).
        .insert_resource(WinitSettings {
            focused_mode: UpdateMode::Continuous,
            unfocused_mode: UpdateMode::Continuous,
        })
        .add_plugins(EguiPlugin::default())
        .insert_resource(settings)
        .add_plugins((pad::PadPlugin, sim::SimPlugin, render::RenderPlugin, ui::HudPlugin))
        .run();
}
