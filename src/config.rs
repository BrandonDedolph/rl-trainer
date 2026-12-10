//! `config/controls.toml`: bindings and sensitivities matching the user's
//! in-game Rocket League settings.

use serde::Deserialize;
use std::path::Path;

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    pub bindings: Bindings,
    pub controls: Controls,
    pub camera: CameraSettings,
    #[serde(default)]
    pub arena: ArenaSettings,
    #[serde(default)]
    pub assets: AssetSettings,
    #[serde(default)]
    pub display: DisplaySettings,
    #[serde(default)]
    pub effects: EffectsSettings,
}

/// Visual effects and the HUD (`[effects]`). They only change what's drawn,
/// never the physics; each works the same live and in replay.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct EffectsSettings {
    /// The boost flame (and its glowing smoke) at the Octane's exhaust while boosting.
    pub boost_flame: bool,
    /// The streaks behind the rear wheels while supersonic.
    pub supersonic_trail: bool,
    /// Speed (uu/s, km/h, supersonic) and boost meter, bottom right.
    pub speedometer: bool,
    /// Size of all on-screen UI text and panels: 1 = egui's default size,
    /// 0 = automatic (window height / 1080, so 2 on a 4K screen).
    pub hud_scale: f32,
}

impl Default for EffectsSettings {
    fn default() -> Self {
        Self { boost_flame: true, supersonic_trail: true, speedometer: true, hud_scale: 0.0 }
    }
}

impl EffectsSettings {
    /// The UI scale for a window `height` logical pixels tall.
    pub fn ui_scale(&self, height: f32) -> f32 {
        let s = if self.hud_scale > 0.0 { self.hud_scale } else { height / 1080.0 };
        s.clamp(0.5, 4.0)
    }
}

/// How frames are paced and presented (brief §6 M1b: keep input-to-display
/// latency low). Defaults measured on the user's setup: see config/controls.toml.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct DisplaySettings {
    /// "mailbox", "immediate", "fifo", "fifo_relaxed", "auto_vsync" or
    /// "auto_no_vsync" (unsupported modes fall back as Bevy decides).
    pub present_mode: String,
    /// Frames per second the app renders at most; 0 = uncapped.
    pub frame_cap: f32,
    /// Frames the GPU may queue ahead of the screen (1..=3; 1 = least lag).
    pub max_frame_latency: u32,
    /// Draw between the last two ticks (smooth). Off: draw the newest tick
    /// as is: changes show up to one tick (8.3 ms) sooner, but 120 Hz motion
    /// judders on a 144/160 Hz screen.
    pub interpolate: bool,
    /// Borderless fullscreen on the monitor the window opens on.
    pub fullscreen: bool,
}

impl Default for DisplaySettings {
    fn default() -> Self {
        Self { present_mode: "mailbox".into(), frame_cap: 240.0, max_frame_latency: 1, interpolate: true, fullscreen: false }
    }
}

/// Where the models extracted from the user's own Rocket League install live
/// (`scripts/extract_assets.sh`). Missing files fall back to placeholders.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct AssetSettings {
    /// Folder holding arena.glb, octane.glb, wheel.glb, ball.glb, car.json.
    pub path: String,
    /// Draw the stands around the field (false = just the field).
    pub stadium: bool,
}

impl Default for AssetSettings {
    fn default() -> Self {
        Self { path: "data/assets".into(), stadium: true }
    }
}

/// How the arena is drawn. The floor is always opaque; walls, ramps, goals
/// and the ceiling are see-through so the car stays visible from behind them.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct ArenaSettings {
    /// Opacity of walls, ramps, goals and ceiling: 0 = invisible, 1 = solid.
    pub wall_alpha: f32,
    /// Opacity of the lines outlining their edges and corners (0 = off).
    pub edge_alpha: f32,
}

impl Default for ArenaSettings {
    fn default() -> Self {
        Self { wall_alpha: 0.15, edge_alpha: 0.5 }
    }
}

/// Rocket League's camera settings, same names and units as the in-game menu.
#[derive(Debug, Clone, Deserialize)]
pub struct CameraSettings {
    /// "Toggle" or "Hold".
    pub ball_cam_mode: String,
    /// Horizontal FOV in degrees, as RL defines it (for a 16:9 view).
    pub fov: f32,
    pub distance: f32,
    pub height: f32,
    /// Degrees; negative looks down.
    pub angle: f32,
    pub stiffness: f32,
    pub swivel_speed: f32,
    pub transition_speed: f32,
}

/// Each value is a gilrs `Button` or `Axis` name (e.g. "South", "LeftStickX"),
/// or "" for unbound.
#[derive(Debug, Clone, Deserialize)]
pub struct Bindings {
    pub throttle: String,
    pub reverse: String,
    pub steer: String,
    pub pitch: String,
    pub jump: String,
    pub boost: String,
    pub powerslide: String,
    #[serde(default)]
    pub air_roll: String,
    #[serde(default)]
    pub air_roll_right: String,
    #[serde(default)]
    pub air_roll_left: String,
    #[serde(default)]
    pub reset: String,
    #[serde(default)]
    pub ball_cam: String,
    #[serde(default)]
    pub rear_view: String,
    #[serde(default)]
    pub camera_swivel_x: String,
    #[serde(default)]
    pub camera_swivel_y: String,
    /// Trainer-only: open the replay of the last attempt (and leave it).
    #[serde(default = "default_replay")]
    pub replay: String,
}

fn default_replay() -> String {
    "Start".to_owned()
}

impl Bindings {
    /// (action, control) for every binding, in declaration order.
    pub fn pairs(&self) -> Vec<(&'static str, &str)> {
        vec![
            ("throttle", &self.throttle),
            ("reverse", &self.reverse),
            ("steer", &self.steer),
            ("pitch", &self.pitch),
            ("jump", &self.jump),
            ("boost", &self.boost),
            ("powerslide", &self.powerslide),
            ("air_roll", &self.air_roll),
            ("air_roll_right", &self.air_roll_right),
            ("air_roll_left", &self.air_roll_left),
            ("reset", &self.reset),
            ("ball_cam", &self.ball_cam),
            ("rear_view", &self.rear_view),
            ("camera_swivel_x", &self.camera_swivel_x),
            ("camera_swivel_y", &self.camera_swivel_y),
            ("replay", &self.replay),
        ]
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Controls {
    pub steering_sensitivity: f32,
    pub aerial_sensitivity: f32,
    pub controller_deadzone: f32,
    pub dodge_deadzone: f32,
}

impl Config {
    pub fn load(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path).map_err(|e| format!("reading {}: {e}", path.display()))?;
        toml::from_str(&text).map_err(|e| format!("parsing {}: {e}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arena_section_is_optional() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/config/controls.toml")).unwrap();
        let without: String = text.split("[arena]").next().unwrap().into();
        let cfg: Config = toml::from_str(&without).unwrap();
        assert_eq!(cfg.arena.wall_alpha, ArenaSettings::default().wall_alpha);
    }

    #[test]
    fn shipped_display_settings_match_defaults() {
        let cfg = Config::load(concat!(env!("CARGO_MANIFEST_DIR"), "/config/controls.toml")).unwrap();
        let d = DisplaySettings::default();
        assert_eq!(cfg.display.present_mode, d.present_mode);
        assert_eq!(cfg.display.frame_cap, d.frame_cap);
        assert_eq!(cfg.display.max_frame_latency, d.max_frame_latency);
        assert_eq!(cfg.display.interpolate, d.interpolate);
    }

    #[test]
    fn effects_section_is_optional_and_shipped_on() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/config/controls.toml")).unwrap();
        let without: String = text.split("[effects]").next().unwrap().into();
        let cfg: Config = toml::from_str(&without).unwrap();
        assert!(cfg.effects.boost_flame && cfg.effects.supersonic_trail && cfg.effects.speedometer);
        let shipped = Config::load(concat!(env!("CARGO_MANIFEST_DIR"), "/config/controls.toml")).unwrap();
        assert!(shipped.effects.boost_flame && shipped.effects.supersonic_trail && shipped.effects.speedometer);
    }

    #[test]
    fn hud_scale_auto_follows_window_height() {
        let auto = EffectsSettings { hud_scale: 0.0, ..EffectsSettings::default() };
        assert_eq!(auto.ui_scale(2160.0), 2.0);
        assert_eq!(auto.ui_scale(1080.0), 1.0);
        let fixed = EffectsSettings { hud_scale: 1.5, ..EffectsSettings::default() };
        assert_eq!(fixed.ui_scale(2160.0), 1.5);
    }
}
