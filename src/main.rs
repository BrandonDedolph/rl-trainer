//! RL Mechanics Trainer (M1b): RocketSim in-process, rendered with Bevy.
//!
//! Run from the repo root (needs ./collision_meshes and ./config/controls.toml):
//!   cargo run --release [-- [--fullscreen] [--replay data/recordings/<file>.rlrec [--ghost <file>.rlrec]]]
//!
//! For filming a replay without the keyboard, with `--replay`:
//! `--camera player|free|side|top|sideball`, `--hide-panels` (as H), `--replay-speed
//! <0.1-1>`, `--replay-start <tick>` and `--replay-end <tick>` (play from
//! the start tick to the end tick on a loop). `--angle <degrees behind>,<up>,
//! <room>` moves the sideball camera, `--ball-cam` starts with ball cam on, and `--export <dir>` saves every tick as
//! a PNG without the UI, then quits (`shots`).
//!
//! `--ghost` plays a second recording beside the replayed one, aligned at
//! the kickoff's go, with a comparison panel (e.g. the user's speedflip
//! against the coached one: `speedflip_user --rlrec-out` writes both).

mod pacing;
mod pad;
mod render;
mod replay;
mod shots;
mod sim;
mod ui;
mod view;

use std::num::NonZero;

use bevy::{
    prelude::*,
    window::PresentMode,
    winit::{UpdateMode, WinitSettings},
};
use bevy_egui::EguiPlugin;
use rl_trainer::{
    config::{ArenaSettings, AssetSettings, CameraSettings, Config, DisplaySettings, EffectsSettings},
    input::InputMap,
    record::InputSettings,
};

const CONFIG_PATH: &str = "config/controls.toml";

/// User settings loaded once at startup.
#[derive(Resource)]
pub struct Settings {
    pub input: InputMap,
    pub camera: CameraSettings,
    pub arena: ArenaSettings,
    pub assets: AssetSettings,
    pub display: DisplaySettings,
    pub effects: EffectsSettings,
    pub dodge_deadzone: f32,
    /// The input settings as recordings store them.
    pub input_settings: InputSettings,
}

fn present_mode(name: &str) -> Result<PresentMode, String> {
    Ok(match name.to_ascii_lowercase().replace('-', "_").as_str() {
        "mailbox" => PresentMode::Mailbox,
        "immediate" => PresentMode::Immediate,
        "fifo" => PresentMode::Fifo,
        "fifo_relaxed" => PresentMode::FifoRelaxed,
        "auto_vsync" => PresentMode::AutoVsync,
        "auto_no_vsync" => PresentMode::AutoNoVsync,
        other => return Err(format!("unknown present_mode {other:?}")),
    })
}

/// `--replay <file>`: open this recording at startup.
#[derive(Resource)]
struct StartupReplay(std::path::PathBuf);

fn main() {
    let cfg = Config::load(CONFIG_PATH).unwrap_or_else(|e| panic!("{e}"));
    let settings = Settings {
        input: InputMap::from_config(&cfg).unwrap_or_else(|e| panic!("{CONFIG_PATH}: {e}")),
        camera: cfg.camera.clone(),
        arena: cfg.arena.clone(),
        assets: cfg.assets.clone(),
        display: cfg.display.clone(),
        effects: cfg.effects.clone(),
        dodge_deadzone: cfg.controls.dodge_deadzone,
        input_settings: InputSettings::from_config(&cfg),
    };
    let mut args = std::env::args().skip(1);
    let mut startup_replay = None;
    let mut startup_ghost = None;
    let mut fullscreen = cfg.display.fullscreen;
    let mut view = replay::StartupView::default();
    let mut export = None;
    let mut ball_cam = false;
    let num = |flag: &str, v: Option<String>| -> f64 {
        v.and_then(|v| v.parse().ok()).unwrap_or_else(|| panic!("{flag} <number>"))
    };
    while let Some(a) = args.next() {
        match a.as_str() {
            "--camera" => {
                view.cam = Some(replay::ReplayCam::parse(&args.next().expect("--camera <name>")).unwrap_or_else(|e| panic!("{e}")));
            }
            "--angle" => {
                view.angle = Some(replay::Angle::parse(&args.next().expect("--angle <degrees behind>,<up>,<room>")).unwrap_or_else(|e| panic!("{e}")));
            }
            "--ball-cam" => ball_cam = true,
            "--export" => export = Some(std::path::PathBuf::from(args.next().expect("--export <dir>"))),
            "--hide-panels" => view.hide_panels = true,
            "--replay-speed" => view.speed = Some(num(&a, args.next()) as f32),
            "--replay-start" => view.start = Some(num(&a, args.next())),
            "--replay-end" => view.end = Some(num(&a, args.next())),
            "--replay" => startup_replay = Some(args.next().expect("--replay <file>").into()),
            "--ghost" => startup_ghost = Some(std::path::PathBuf::from(args.next().expect("--ghost <file>"))),
            "--fullscreen" => fullscreen = true,
            other => panic!(
                "unknown argument {other:?} (usage: rl-trainer [--fullscreen] [--replay <file> [--ghost <file>] [--camera player|free|side|top|sideball] [--hide-panels] [--replay-speed <x>] [--replay-start <tick>] [--replay-end <tick>] [--ball-cam] [--angle <degrees behind>,<up>,<room>] [--export <dir>]])"
            ),
        }
    }

    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "RL Trainer".into(),
            // Frame pacing: [display] in config/controls.toml (and `pacing`).
            present_mode: present_mode(&cfg.display.present_mode).unwrap_or_else(|e| panic!("{CONFIG_PATH}: {e}")),
            desired_maximum_frame_latency: NonZero::new(cfg.display.max_frame_latency.clamp(1, 3)),
            mode: if fullscreen {
                bevy::window::WindowMode::BorderlessFullscreen(bevy::window::MonitorSelection::Current)
            } else {
                bevy::window::WindowMode::Windowed
            },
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
    .add_plugins((view::ViewPlugin, pacing::PacingPlugin, pad::PadPlugin, sim::SimPlugin, render::RenderPlugin))
    .add_plugins((replay::ReplayPlugin, ui::HudPlugin, ui::ReplayUiPlugin, ui::SpeedoPlugin, ui::UiScalePlugin, shots::ShotsPlugin));
    if let Some(path) = startup_replay {
        app.insert_resource(StartupReplay(path)).add_systems(Startup, open_startup_replay);
    }
    assert!(startup_ghost.is_none() || app.world().contains_resource::<StartupReplay>(), "--ghost needs --replay");
    assert!(!view.is_set() || app.world().contains_resource::<StartupReplay>(), "the replay view flags need --replay");
    if ball_cam {
        app.add_systems(PostStartup, |mut cams: Query<&mut render::camera::RlCamera>| cams.iter_mut().for_each(|mut c| c.ball_cam = true));
    }
    if let Some(dir) = export {
        assert!(app.world().contains_resource::<StartupReplay>(), "--export needs --replay");
        // The export stops at the end tick itself: no loop.
        app.insert_resource(shots::Export { dir, end: view.end.take() }).add_plugins(shots::ExportPlugin);
    }
    app.insert_resource(replay::PendingGhost(startup_ghost)).insert_resource(view);
    app.run();
}

fn open_startup_replay(path: Res<StartupReplay>, mut open: MessageWriter<replay::OpenReplay>) {
    open.write(replay::OpenReplay(replay::Source::File(path.0.clone())));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn present_mode_names() {
        assert_eq!(present_mode("mailbox"), Ok(PresentMode::Mailbox));
        assert_eq!(present_mode("Auto-No-Vsync"), Ok(PresentMode::AutoNoVsync));
        assert!(present_mode("vsync please").is_err());
    }
}
