//! Replay UI: transport bar and scrubbable timeline with event markers,
//! the tick readout (time, speed, inputs, markers), the attempts list and
//! the controls help.

use std::path::PathBuf;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};
use rl_trainer::record::{
    self, Frame,
    events::{Event, Marker},
};

use super::hud::FrameStats;
use crate::{
    replay::{OpenReplay, Playback, SPEEDS, Source},
    sim::{TICK_RATE, attempts::Attempts},
    view::AppMode,
};

pub struct ReplayUiPlugin;

impl Plugin for ReplayUiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FileList>()
            .add_systems(OnEnter(AppMode::Replay), refresh_files)
            .add_systems(EguiPrimaryContextPass, replay_ui.run_if(in_state(AppMode::Replay)));
    }
}

/// Recordings on disk, newest first (refreshed when the replay opens).
#[derive(Resource, Default)]
pub(super) struct FileList(Vec<PathBuf>);

fn refresh_files(mut files: ResMut<FileList>) {
    files.0 = record::list(std::path::Path::new(record::RECORDINGS_DIR));
}

fn marker_color(e: &Event) -> egui::Color32 {
    match e {
        Event::Jump => egui::Color32::from_rgb(255, 210, 60),
        Event::DoubleJump => egui::Color32::from_rgb(255, 150, 40),
        Event::Dodge { .. } => egui::Color32::from_rgb(255, 80, 80),
        Event::Cancel { .. } => egui::Color32::from_rgb(80, 220, 255),
        Event::Touch => egui::Color32::from_rgb(120, 255, 120),
    }
}

fn marker_detail(m: &Marker, frames: &[Frame]) -> String {
    let t = m.frame;
    match m.event {
        Event::Dodge { forward, right } => {
            if forward == 0.0 && right == 0.0 {
                format!("tick {t}: dodge (stall)")
            } else {
                format!("tick {t}: dodge {:+.0} deg off forward", right.atan2(forward).to_degrees())
            }
        }
        Event::Cancel { ticks_after_dodge, pitch } => {
            format!("tick {t}: cancel {ticks_after_dodge} ticks after the dodge (pitch {pitch:+.2})")
        }
        Event::Touch => {
            let speed = frames.get(t).map_or(0.0, |f| f.car.speed());
            format!("tick {t}: ball touch at {speed:.0} uu/s")
        }
        _ => format!("tick {t}: {}", m.event.name()),
    }
}

const HELP: &[(&str, &str, &str)] = &[
    ("play / pause", "Space", "Cross"),
    ("step 1 tick (hold)", "Left / Right (Shift: 10)", "D-pad left / right"),
    ("speed", "Down / Up", "D-pad down / up"),
    ("prev / next marker", ", / .", "L1 / R1"),
    ("rewind / forward", "", "L2 / R2"),
    ("start / end", "Home / End", ""),
    ("free orbit / player cam", "C", "Square"),
    ("ball cam", "B", "Triangle"),
    ("orbit car / ball", "F", "R3"),
    ("orbit, zoom", "drag, wheel", "right stick, left stick"),
    ("back to live", "R / Esc", "Options"),
];

#[allow(clippy::too_many_arguments)]
pub(super) fn replay_ui(
    mut contexts: EguiContexts,
    mut pb: ResMut<Playback>,
    attempts: Res<Attempts>,
    files: Res<FileList>,
    stats: Res<FrameStats>,
    mut open: MessageWriter<OpenReplay>,
    mut next: ResMut<NextState<AppMode>>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    let frames = pb.frames.clone();
    let last = frames.len().saturating_sub(1);
    let t = pb.tick().min(last);
    let f = &frames[t];

    egui::TopBottomPanel::bottom("replay_timeline").resizable(false).show(ctx, |ui| {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button("|<").on_hover_text("start (Home)").clicked() {
                pb.playing = false;
                pb.seek(0.0);
            }
            if ui.button("<").on_hover_text("previous marker (, / L1)").clicked() {
                pb.jump_marker(-1);
            }
            if ui.button("-1").on_hover_text("back one tick (Left / D-pad left)").clicked() {
                pb.step(-1);
            }
            let label = if pb.playing { "Pause" } else { "Play" };
            if ui.add(egui::Button::new(label).min_size(egui::vec2(56.0, 0.0))).clicked() {
                pb.toggle_play();
            }
            if ui.button("+1").on_hover_text("forward one tick (Right / D-pad right)").clicked() {
                pb.step(1);
            }
            if ui.button(">").on_hover_text("next marker (. / R1)").clicked() {
                pb.jump_marker(1);
            }
            if ui.button(">|").on_hover_text("end (End)").clicked() {
                pb.playing = false;
                let end = pb.last_tick();
                pb.seek(end);
            }
            ui.separator();
            ui.label("speed");
            for s in SPEEDS {
                if ui.selectable_label((pb.speed - s).abs() < 1e-3, format!("{s}x")).clicked() {
                    pb.speed = s;
                }
            }
            ui.add(egui::Slider::new(&mut pb.speed, 0.1..=1.0).fixed_decimals(2).suffix("x"));
            ui.separator();
            let cam = if pb.free_cam { "camera: free orbit" } else { "camera: player" };
            if ui.button(cam).on_hover_text("C / Square").clicked() {
                pb.free_cam = !pb.free_cam;
            }
            ui.separator();
            if ui.button("Back to live").on_hover_text("R / Esc / Options").clicked() {
                next.set(AppMode::Live);
            }
        });
        ui.add_space(2.0);
        timeline(ui, &mut pb, &frames);
        ui.add_space(4.0);
    });

    egui::Window::new("Replay").default_pos([10.0, 10.0]).resizable(false).show(ctx, |ui| {
        let car = &f.car;
        let c = &f.controls;
        ui.monospace(&pb.name);
        ui.monospace(format!(
            "tick {t:>5} / {last}   {:6.3} s / {:.3} s   {:.2}x   fps {:3.0}",
            pb.pos / TICK_RATE,
            last as f64 / TICK_RATE,
            pb.speed,
            stats.fps
        ));
        let speed = car.speed();
        ui.monospace(format!(
            "speed {speed:5.0} uu/s ({:3.0} km/h){}   boost {:3.0}",
            speed * 0.036,
            if car.is_supersonic { " SUPERSONIC" } else { "" },
            car.boost
        ));
        let wheels: String = car.wheels_with_contact.iter().map(|&w| if w { '●' } else { '○' }).collect();
        ui.monospace(format!(
            "{}  wheels {wheels}{}{}",
            if car.is_on_ground { "ground" } else { "air   " },
            if car.is_flipping { "  FLIPPING" } else { "" },
            if car.has_double_jumped { "  double-jumped" } else { "" },
        ));
        ui.separator();
        ui.label("inputs on this tick (as RocketSim got them)");
        ui.monospace(format!("throttle {:+.2}  steer {:+.2}", c.throttle, c.steer));
        ui.monospace(format!("pitch {:+.2}  yaw {:+.2}  roll {:+.2}", c.pitch, c.yaw, c.roll));
        let on = |b: bool, s: &'static str| if b { s } else { "-" };
        ui.monospace(format!("{} {} {}", on(c.jump, "JUMP"), on(c.boost, "BOOST"), on(c.handbrake, "SLIDE")));
        let [fw, rt, rl] = f.input.dodge;
        ui.monospace(format!("dodge stick  fwd {fw:+.2}  right {rt:+.2}  roll {rl:+.2}"));
        ui.monospace(format!("raw stick    x {:+.3}  y {:+.3}", f.raw.steer, f.raw.pitch));
        ui.separator();
        let here: Vec<String> = pb.markers.iter().filter(|m| m.frame == t).map(|m| m.event.name().to_uppercase()).collect();
        ui.monospace(if here.is_empty() { "markers:".to_owned() } else { format!("markers:  << {} >>", here.join(", ")) });
        let mut seek = None;
        for m in &pb.markers {
            let text = egui::RichText::new(marker_detail(m, &frames)).monospace().color(marker_color(&m.event));
            if ui.selectable_label(m.frame == t, text).clicked() {
                seek = Some(m.frame);
            }
        }
        if pb.markers.is_empty() {
            ui.small("(none: no jump, dodge or touch)");
        }
        if let Some(s) = seek {
            pb.playing = false;
            pb.seek(s as f64);
        }
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("Re-simulate").on_hover_text("replay the inputs through RocketSim from tick 0 and compare").clicked() {
                pb.run_resim();
            }
            match pb.resim {
                None => ui.small("determinism check"),
                Some(None) => ui.colored_label(egui::Color32::LIGHT_GREEN, "exact: every tick matches"),
                Some(Some(d)) => ui.colored_label(egui::Color32::LIGHT_RED, format!("diverges at tick {d}")),
            };
        });
        if pb.resim.is_some() {
            let mut show = pb.showing_resim;
            if ui.checkbox(&mut show, "show the re-simulation").changed() {
                pb.show_resim(show);
            }
        }
        if !pb.status.is_empty() {
            ui.colored_label(egui::Color32::LIGHT_RED, &pb.status);
        }
    });

    egui::Window::new("Attempts").default_pos([10.0, 560.0]).default_open(false).show(ctx, |ui| {
        egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            ui.label("this session (newest first)");
            for a in attempts.recent.iter().rev() {
                let name = a.path.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
                let label = format!("{name}  {:.1} s", a.rec.duration_s());
                if ui.selectable_label(name == pb.name, label).clicked() {
                    open.write(OpenReplay(Source::Memory(a.rec.clone(), a.path.clone())));
                }
            }
            ui.separator();
            ui.label(format!("{} (newest first)", record::RECORDINGS_DIR));
            for path in &files.0 {
                let name = path.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
                if ui.selectable_label(name == pb.name, &name).clicked() {
                    open.write(OpenReplay(Source::File(path.clone())));
                }
            }
        });
    });

    egui::Window::new("Replay controls").default_pos([10.0, 640.0]).default_open(false).show(ctx, |ui| {
        egui::Grid::new("help").striped(true).show(ui, |ui| {
            ui.strong("");
            ui.strong("keyboard");
            ui.strong("gamepad");
            ui.end_row();
            for (what, key, pad) in HELP {
                ui.label(*what);
                ui.monospace(*key);
                ui.monospace(*pad);
                ui.end_row();
            }
        });
        ui.small("Markers: J jump, DJ double jump, D dodge, C cancel (stick back), T ball touch.");
    });
    Ok(())
}

/// The scrubbable timeline: one-second ticks, markers, playhead.
fn timeline(ui: &mut egui::Ui, pb: &mut Playback, frames: &[Frame]) {
    let last = frames.len().saturating_sub(1).max(1) as f32;
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 54.0), egui::Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    let bar = egui::Rect::from_min_max(rect.min + egui::vec2(0.0, 18.0), rect.max - egui::vec2(0.0, 6.0));
    painter.rect_filled(bar, 3.0, egui::Color32::from_gray(40));
    let x_of = |tick: f32| bar.left() + bar.width() * (tick / last);

    // Seconds.
    let secs = (last / TICK_RATE as f32).floor() as u32;
    let step = if secs > 30 { 5 } else { 1 };
    for s in (0..=secs).step_by(step as usize) {
        let x = x_of(s as f32 * TICK_RATE as f32);
        painter.line_segment([egui::pos2(x, bar.top()), egui::pos2(x, bar.bottom())], (1.0, egui::Color32::from_gray(70)));
        painter.text(
            egui::pos2(x + 2.0, bar.bottom() - 2.0),
            egui::Align2::LEFT_BOTTOM,
            format!("{s}s"),
            egui::FontId::monospace(10.0),
            egui::Color32::from_gray(130),
        );
    }

    // Markers, with labels staggered so neighbours don't overlap.
    let mut last_label_x = [f32::NEG_INFINITY; 2];
    let mut hovered: Option<String> = None;
    for m in &pb.markers {
        let x = x_of(m.frame as f32);
        let color = marker_color(&m.event);
        painter.line_segment([egui::pos2(x, bar.top()), egui::pos2(x, bar.bottom())], (2.0, color));
        let row = if x - last_label_x[0] > 18.0 { 0 } else { 1 };
        last_label_x[row] = x;
        painter.text(
            egui::pos2(x, rect.top() + 1.0 + row as f32 * 8.0),
            egui::Align2::CENTER_TOP,
            m.event.short(),
            egui::FontId::monospace(10.0),
            color,
        );
        if let Some(p) = resp.hover_pos()
            && (p.x - x).abs() < 4.0
        {
            hovered = Some(marker_detail(m, frames));
        }
    }

    // Playhead.
    let x = x_of(pb.pos as f32);
    painter.line_segment([egui::pos2(x, rect.top() + 14.0), egui::pos2(x, rect.bottom())], (2.0, egui::Color32::WHITE));

    if (resp.clicked() || resp.dragged())
        && let Some(p) = resp.interact_pointer_pos()
    {
        let tick = ((p.x - bar.left()) / bar.width() * last).round();
        pb.playing = false;
        pb.seek(f64::from(tick));
    }
    if let Some(text) = hovered {
        resp.on_hover_text(text);
    }
}
