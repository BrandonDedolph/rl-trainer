//! UI: the live debug HUD, the replay timeline, the speedometer (stats come
//! in M3), and the scale they are all drawn at.

mod hud;
mod replay_timeline;
mod speedo;

use bevy::{prelude::*, window::PrimaryWindow};
use bevy_egui::EguiContextSettings;
pub use hud::HudPlugin;
pub use replay_timeline::ReplayUiPlugin;
pub use speedo::SpeedoPlugin;

use crate::Settings;

/// `[effects] hud_scale`: every egui window, panel and text is drawn this
/// many physical pixels per egui point. Auto (0) is the window's height /
/// 1080, so the UI covers the same share of a 4K screen as of a 1080p one.
pub struct UiScalePlugin;

impl Plugin for UiScalePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PreUpdate, ui_scale);
    }
}

fn ui_scale(
    settings: Res<Settings>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut egui: Query<&mut EguiContextSettings>,
) {
    let Ok(window) = window.single() else { return };
    let ppp = settings.effects.ui_scale(window.physical_height() as f32);
    // egui multiplies this by the window's own scale factor.
    let want = ppp / window.scale_factor().max(0.1);
    for mut s in &mut egui {
        if (s.scale_factor - want).abs() > 1e-4 {
            s.scale_factor = want;
        }
    }
}
