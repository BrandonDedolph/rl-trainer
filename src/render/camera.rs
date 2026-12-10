//! The player camera: Rocket League's own camera algorithm
//! (`rl_trainer::camera_model`, recovered from the game's script and
//! validated against in-game recordings to ~0.1 uu), driven by the sim's car
//! and the user's in-game camera settings, then converted to Bevy's frame.
//!
//! The ground normal comes from RocketSim (vendor/PATCHES.md #2). The visual
//! chassis bounce the game's camera adds comes from `rl_trainer::chassis_spring`,
//! driven by the rendered car (`camcmp --spring` measures it).
//! Swivel and rear view are applied on top of the model's view and are not
//! validated against the game yet.

use std::f32::consts::PI;

use bevy::{prelude::*, window::PrimaryWindow};
use rl_trainer::camera_model::{self, CarSample, Rot, URR_PER_RAD};
use rl_trainer::chassis_spring::ChassisSpring;

use super::{BallVisual, CarVisual};
use crate::{
    Settings,
    pad::{self, BevyPad},
    sim::Sim,
};

/// Full right-stick deflection swivels this far (radians).
const SWIVEL_YAW_MAX: f32 = PI;
const SWIVEL_PITCH_MAX: f32 = 1.0;
/// Camera_TA.GroundClampZOffset (uu above the floor).
const GROUND_CLAMP_Z: f32 = 10.0;

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct CameraSet;

pub struct RlCameraPlugin;

impl Plugin for RlCameraPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_camera).add_systems(Update, update_camera.in_set(CameraSet));
    }
}

#[derive(Component, Default)]
pub struct RlCamera {
    pub ball_cam: bool,
    model: Option<camera_model::Camera>,
    chassis: ChassisSpring,
    swivel: Vec2,
    ball_cam_was_down: bool,
    /// `Sim::teleports` when the camera last started over.
    teleports: u64,
}

/// Horizontal FOV (degrees) for a view of `aspect` -> Bevy's vertical FOV (radians).
pub fn vertical_fov_for(horizontal_deg: f32, aspect: f32) -> f32 {
    2.0 * ((horizontal_deg.to_radians() / 2.0).tan() / aspect).atan()
}

/// RL's FOV setting is horizontal for a 16:9 view; Bevy wants vertical.
pub fn vertical_fov(horizontal_deg: f32) -> f32 {
    vertical_fov_for(horizontal_deg, 16.0 / 9.0)
}

fn spawn_camera(mut commands: Commands, settings: Res<Settings>) {
    commands.spawn((
        RlCamera::default(),
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            fov: vertical_fov(settings.camera.fov),
            near: 5.0,
            far: 30_000.0,
            ..default()
        }),
        Transform::from_xyz(0.0, 500.0, -6000.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

/// Bevy (Y up) <-> Rocket League (Z up): swapping Y and Z is its own inverse.
fn swap_yz(v: Vec3) -> Vec3 {
    Vec3::new(v.x, v.z, v.y)
}

fn model_settings(s: &rl_trainer::config::CameraSettings) -> camera_model::Settings {
    camera_model::Settings {
        fov: s.fov,
        height: s.height,
        pitch: s.angle,
        distance: s.distance,
        stiffness: s.stiffness,
        swivel_speed: s.swivel_speed,
        transition_speed: s.transition_speed,
    }
}

#[allow(clippy::too_many_arguments)]
fn update_camera(
    time: Res<Time>,
    fixed: Res<Time<Fixed>>,
    settings: Res<Settings>,
    sim: Res<Sim>,
    pads: Query<(&Gamepad, Option<&Name>)>,
    window: Query<&Window, With<PrimaryWindow>>,
    car: Query<&Transform, (With<CarVisual>, Without<RlCamera>)>,
    ball: Query<&Transform, (With<BallVisual>, Without<RlCamera>)>,
    mut cam: Query<(&mut RlCamera, &mut Transform, &mut Projection)>,
) {
    let (Ok(car), Ok(ball), Ok((mut cam, mut tf, mut proj))) = (car.single(), ball.single(), cam.single_mut()) else {
        return;
    };
    let s = &settings.camera;
    let dt = time.delta_secs().min(0.1);
    let aspect = window.single().map(|w| w.width() / w.height().max(1.0)).unwrap_or(16.0 / 9.0);

    // Camera inputs (read every frame, not per tick: they don't affect physics).
    let (mut swivel_target, mut rear) = (Vec2::ZERO, false);
    if let Some(gp) = pad::active(&pads) {
        let pad = BevyPad(gp);
        let input = &settings.input;
        let down = input.ball_cam.pressed(&pad);
        if s.ball_cam_mode.eq_ignore_ascii_case("hold") {
            cam.ball_cam = down;
        } else if down && !cam.ball_cam_was_down {
            cam.ball_cam = !cam.ball_cam;
        }
        cam.ball_cam_was_down = down;
        let dz = 0.1;
        let sx = rl_trainer::input::deadzone(input.swivel_x.value(&pad), dz);
        let sy = rl_trainer::input::deadzone(input.swivel_y.value(&pad), dz);
        swivel_target = Vec2::new(sx * SWIVEL_YAW_MAX, sy * SWIVEL_PITCH_MAX);
        rear = input.rear_view.pressed(&pad);
    }

    // The car as the camera sees it, in Rocket League's frame. Position and
    // rotation are the rendered (interpolated) ones.
    let a = fixed.overstep_fraction();
    let (c0, c1) = (&sim.prev.car, &sim.curr.car);
    let vel = |c: &rocketsim_rs::sim::CarState| Vec3::new(c.vel.x, c.vel.y, c.vel.z);
    let up = swap_yz(car.rotation * Vec3::Y);
    let loc = swap_yz(car.translation);
    let rot = Rot::from_axes(swap_yz(car.rotation * Vec3::X), swap_yz(car.rotation * Vec3::Z), up);
    let vel = vel(c0).lerp(vel(c1), a);
    // After a reset the game's camera starts fresh behind the car; don't
    // carry smoothing (or chassis bounce) across the teleport.
    if cam.teleports != sim.teleports {
        cam.teleports = sim.teleports;
        cam.model = None;
        cam.chassis.reset();
    }
    // The game's chassis spring runs on the rendered car each frame too.
    let chassis = cam.chassis.update(loc, rot, vel, dt);
    let sample = CarSample {
        loc,
        rot,
        vel,
        on_ground: c1.is_on_ground && !c1.is_jumping,
        ground_normal: Vec3::new(c1.ground_normal.x, c1.ground_normal.y, c1.ground_normal.z),
        supersonic: c1.is_supersonic,
        chassis,
    };
    let ball_loc = swap_yz(ball.translation);

    let ms = model_settings(s);
    let model = cam.model.get_or_insert_with(|| camera_model::Camera::new(ms, Some(aspect)));
    model.settings = ms;
    model.aspect = Some(aspect);
    let ball_cam = cam.ball_cam;
    let model = cam.model.as_mut().expect("inserted above");
    model.set_ballcam(ball_cam, &sample);
    let mut pov = model.update(&sample, ball_loc, dt);

    // Swivel (right stick) and rear view turn the view around the focus.
    let k = 1.0 - (-s.swivel_speed * dt).exp();
    cam.swivel = cam.swivel.lerp(swivel_target, k);
    let yaw_extra = cam.swivel.x + if rear { PI } else { 0.0 };
    pov.rot = Rot::new(
        pov.rot.pitch + (cam.swivel.y * URR_PER_RAD) as i32,
        pov.rot.yaw + (yaw_extra * URR_PER_RAD) as i32,
        pov.rot.roll,
    );
    let (fwd, _, up) = pov.rot.axes();
    let mut loc = pov.focus - fwd * pov.distance;
    loc.z = loc.z.max(GROUND_CLAMP_Z);

    *tf = Transform::from_translation(swap_yz(loc)).looking_to(swap_yz(fwd), swap_yz(up));
    if let Projection::Perspective(p) = proj.as_mut() {
        p.fov = vertical_fov_for(pov.fov, aspect);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fov_110_horizontal_is_about_77_vertical() {
        let v = vertical_fov(110.0).to_degrees();
        assert!((v - 77.3).abs() < 0.5, "{v}");
    }

    #[test]
    fn bevy_axes_round_trip_to_rl_rotator() {
        // A car facing +y in RL (yaw 90) is facing +z in Bevy.
        let q = Quat::from_mat3(&Mat3::from_cols(Vec3::Z, Vec3::Y, -Vec3::X));
        let r = Rot::from_axes(swap_yz(q * Vec3::X), swap_yz(q * Vec3::Z), swap_yz(q * Vec3::Y));
        assert_eq!((r.pitch, r.yaw, r.roll), (0, 16384, 0));
    }
}
