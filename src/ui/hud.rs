//! egui debug panel: tick, speed, ground/flip state, live input readout.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};

use crate::{
    Settings,
    pacing::Pacing,
    render::camera::RlCamera,
    sim::{Sim, attempts::Attempts},
    view::AppMode,
};

/// RocketSim/RL: after the first jump you have this long to flip or double jump.
const FLIP_WINDOW_S: f32 = 1.25;

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FrameStats>()
            .add_systems(Update, frame_stats)
            .add_systems(EguiPrimaryContextPass, hud.run_if(in_state(AppMode::Live)));
    }
}

#[derive(Resource, Default)]
pub struct FrameStats {
    pub fps: f32,
    sim_hz: f32,
    last_tick: u64,
    window: f32,
    frames: u32,
}

fn frame_stats(time: Res<Time>, sim: Res<Sim>, mut stats: ResMut<FrameStats>) {
    stats.window += time.delta_secs();
    stats.frames += 1;
    if stats.window >= 0.5 {
        stats.fps = stats.frames as f32 / stats.window;
        stats.sim_hz = (sim.tick - stats.last_tick) as f32 / stats.window;
        stats.last_tick = sim.tick;
        stats.window = 0.0;
        stats.frames = 0;
    }
}

fn hud(
    mut contexts: EguiContexts,
    sim: Res<Sim>,
    attempts: Res<Attempts>,
    stats: Res<FrameStats>,
    pacing: Res<Pacing>,
    settings: Res<Settings>,
    cam: Query<&RlCamera>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    let car = &sim.curr.car;
    let c = &sim.controls;
    let speed = car.vel.x.hypot(car.vel.y).hypot(car.vel.z);
    // Approximation: RocketSim doesn't expose "has flip" directly.
    let has_flip = !car.has_flipped
        && !car.has_double_jumped
        && (car.is_on_ground || !car.has_jumped || car.air_time_since_jump < FLIP_WINDOW_S);
    let wheels: String = car.wheels_with_contact.iter().map(|&w| if w { '●' } else { '○' }).collect();
    let ball_cam = cam.single().is_ok_and(|c| c.ball_cam);

    egui::Window::new("Debug").default_pos([10.0, 10.0]).resizable(false).show(ctx, |ui| {
        ui.monospace(format!("tick {:>8}   sim {:5.1} Hz   fps {:5.0}", sim.tick, stats.sim_hz, stats.fps));
        ui.monospace(format!(
            "speed {:5.0} uu/s ({:3.0} km/h){}",
            speed,
            speed * 0.036,
            if car.is_supersonic { "  SUPERSONIC" } else { "" }
        ));
        ui.monospace(format!("boost {:3.0}", car.boost));
        ui.monospace(format!(
            "{}  wheels {wheels}  {}",
            if car.is_on_ground { "ground" } else { "air   " },
            if has_flip { "HAS FLIP" } else { "no flip " },
        ));
        ui.separator();
        ui.monospace(format!("throttle {:+.2}  steer {:+.2}", c.throttle, c.steer));
        ui.monospace(format!("pitch {:+.2}  yaw {:+.2}  roll {:+.2}", c.pitch, c.yaw, c.roll));
        let on = |b: bool, s: &'static str| if b { s } else { "-" };
        ui.monospace(format!(
            "{} {} {}   cam: {}",
            on(c.jump, "JUMP"),
            on(c.boost, "BOOST"),
            on(c.handbrake, "SLIDE"),
            if ball_cam { "ball" } else { "car" }
        ));
        ui.separator();
        let d = &settings.display;
        let cap = if d.frame_cap > 0.0 { format!("cap {:.0}", d.frame_cap) } else { "uncapped".into() };
        ui.monospace(format!(
            "{}, {cap}, queue {}, interp {}",
            d.present_mode,
            d.max_frame_latency,
            if d.interpolate { "on" } else { "off" }
        ));
        for line in pacing.hud.lines() {
            ui.monospace(line);
        }
        ui.separator();
        let ticks = attempts.recorder.attempt_ticks();
        ui.monospace(format!("REC attempt {:5.1} s   ({} saved this session)", ticks as f64 / crate::sim::TICK_RATE, attempts.recent.len()));
        ui.small("Create: reset kickoff   Triangle: ball cam   R3: rear view");
        ui.small("Options or R: replay this attempt");
    });
    Ok(())
}
