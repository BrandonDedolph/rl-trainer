//! `config/controls.toml`: bindings and sensitivities matching the user's
//! in-game Rocket League settings.

use serde::Deserialize;
use std::path::Path;

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    pub bindings: Bindings,
    pub controls: Controls,
    pub camera: CameraSettings,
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
