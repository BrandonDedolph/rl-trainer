//! A Rocket League-style chase camera driven by the user's in-game settings
//! (FOV, distance, height, angle, stiffness, swivel speed, transition speed,
//! ball cam toggle/hold).
//!
//! RL's exact camera code isn't public, so this is a model of it:
//! - Car cam: behind the car along its heading, pitched by `angle`, raised by
//!   `height`, pulled back `distance` along the view direction.
//! - On the ground (3+ wheels touching), "up" follows the car, so the camera
//!   rides up walls with it; in the air, up is world up.
//! - Ball cam: heading points from the car toward the ball, pitched toward it.
//! - Stiffness: how tightly the camera's pivot tracks the car. Lower lets the
//!   car pull away at speed. `STIFFNESS_LAG_S` sets the scale and is a guess
//!   to tune against the real game.
//! - Swivel: right stick turns the view; rear view looks backward.

use std::f32::consts::PI;

use bevy::prelude::*;

use super::{BallVisual, CarVisual};
use crate::{
    Settings,
    pad::{self, BevyPad},
    sim::Sim,
};

/// Pivot lag at stiffness 0, in seconds (scaled by 1 - stiffness).
const STIFFNESS_LAG_S: f32 = 0.12;
/// How fast "up" re-aligns (1/s) when landing on a wall or going airborne.
const UP_RATE: f32 = 6.0;
/// How fast the car-cam heading follows the car (1/s).
const HEADING_RATE: f32 = 14.0;
/// Ball cam pitch limits (radians).
const BALL_PITCH_MIN: f32 = -0.6;
const BALL_PITCH_MAX: f32 = 0.8;
/// Full right-stick deflection swivels this far (radians).
const SWIVEL_YAW_MAX: f32 = PI;
const SWIVEL_PITCH_MAX: f32 = 1.0;

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct CameraSet;

pub struct RlCameraPlugin;

impl Plugin for RlCameraPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_camera).add_systems(Update, update_camera.in_set(CameraSet));
    }
}

#[derive(Component)]
pub struct RlCamera {
    pub ball_cam: bool,
    initialized: bool,
    pivot: Vec3,
    up: Vec3,
    car_heading: Vec3,
    /// 0 = car cam, 1 = ball cam.
    blend: f32,
    swivel: Vec2,
    ball_cam_was_down: bool,
}

impl Default for RlCamera {
    fn default() -> Self {
        Self {
            ball_cam: false,
            initialized: false,
            pivot: Vec3::ZERO,
            up: Vec3::Y,
            car_heading: Vec3::X,
            blend: 0.0,
            swivel: Vec2::ZERO,
            ball_cam_was_down: false,
        }
    }
}

/// RL's FOV setting is horizontal for a 16:9 view; Bevy wants vertical.
pub fn vertical_fov(horizontal_deg: f32) -> f32 {
    2.0 * ((horizontal_deg.to_radians() / 2.0).tan() * 9.0 / 16.0).atan()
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

/// Move `from` toward `to` (both unit vectors) by an exponential step.
fn approach_dir(from: Vec3, to: Vec3, rate: f32, dt: f32) -> Vec3 {
    let t = 1.0 - (-rate * dt).exp();
    from.slerp(to, t).normalize_or(to)
}

/// Remove the `up` component of `v`; None if `v` is (nearly) parallel to up.
fn flatten(v: Vec3, up: Vec3) -> Option<Vec3> {
    let flat = v - up * v.dot(up);
    (flat.length_squared() > 0.04).then(|| flat.normalize())
}

fn update_camera(
    time: Res<Time>,
    settings: Res<Settings>,
    sim: Res<Sim>,
    pads: Query<(&Gamepad, Option<&Name>)>,
    car: Query<&Transform, (With<CarVisual>, Without<RlCamera>)>,
    ball: Query<&Transform, (With<BallVisual>, Without<RlCamera>)>,
    mut cam: Query<(&mut RlCamera, &mut Transform)>,
) {
    let (Ok(car), Ok(ball), Ok((mut cam, mut tf))) = (car.single(), ball.single(), cam.single_mut()) else {
        return;
    };
    let s = &settings.camera;
    let dt = time.delta_secs().min(0.1);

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
        swivel_target = Vec2::new(-sx * SWIVEL_YAW_MAX, sy * SWIVEL_PITCH_MAX);
        rear = input.rear_view.pressed(&pad);
    }

    let car_pos = car.translation;
    let car_fwd = car.rotation * Vec3::X;
    let car_up = car.rotation * Vec3::Y;
    let ball_pos = ball.translation;
    let grounded = sim.curr.car.wheels_with_contact.iter().filter(|w| **w).count() >= 3;

    if !cam.initialized {
        cam.pivot = car_pos;
        cam.up = Vec3::Y;
        cam.car_heading = flatten(car_fwd, Vec3::Y).unwrap_or(Vec3::X);
        cam.initialized = true;
    }

    // Up: follow the car on surfaces, world up in the air.
    let target_up = if grounded { car_up } else { Vec3::Y };
    cam.up = approach_dir(cam.up, target_up, UP_RATE, dt);
    let up = cam.up;

    // Car-cam heading: the car's forward, flattened against up.
    if let Some(h) = flatten(car_fwd, up) {
        let current = flatten(cam.car_heading, up).unwrap_or(h);
        cam.car_heading = approach_dir(current, h, HEADING_RATE, dt);
    }
    let car_heading = flatten(cam.car_heading, up).unwrap_or(cam.car_heading);

    // Ball-cam heading: from the car toward the ball, also flattened.
    let to_ball = ball_pos - car_pos;
    let ball_heading = flatten(to_ball, up).unwrap_or(car_heading);

    // Blend between car cam and ball cam at the transition speed.
    let target_blend = if cam.ball_cam { 1.0 } else { 0.0 };
    let step = s.transition_speed * dt;
    cam.blend += (target_blend - cam.blend).clamp(-step, step);
    let b = cam.blend * cam.blend * (3.0 - 2.0 * cam.blend); // smoothstep
    let heading = car_heading.slerp(ball_heading, b).normalize_or(car_heading);

    // Pitch: fixed angle for car cam; toward the ball for ball cam.
    let car_pitch = s.angle.to_radians();
    let pivot_h = car_pos + up * s.height;
    let ball_dir = (ball_pos - pivot_h).normalize_or(heading);
    let ball_pitch = ball_dir.dot(up).clamp(-1.0, 1.0).asin().clamp(BALL_PITCH_MIN, BALL_PITCH_MAX);
    let pitch = car_pitch + (ball_pitch - car_pitch) * b;

    // Swivel (right stick) and rear view.
    let k = 1.0 - (-s.swivel_speed * dt).exp();
    cam.swivel = cam.swivel.lerp(swivel_target, k);
    let yaw_extra = cam.swivel.x + if rear { PI } else { 0.0 };

    let right = heading.cross(up).normalize_or(Vec3::Z);
    let look = Quat::from_axis_angle(up, yaw_extra) * (Quat::from_axis_angle(right, pitch + cam.swivel.y) * heading);

    // Stiffness: the pivot trails the car; 1.0 = rigid.
    let tau = (1.0 - s.stiffness).max(0.0) * STIFFNESS_LAG_S;
    cam.pivot = if tau > 1e-4 { car_pos + (cam.pivot - car_pos) * (-dt / tau).exp() } else { car_pos };

    let eye = cam.pivot + up * s.height - look * s.distance;
    *tf = Transform::from_translation(eye).looking_to(look, up);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fov_110_horizontal_is_about_77_vertical() {
        let v = vertical_fov(110.0).to_degrees();
        assert!((v - 77.3).abs() < 0.5, "{v}");
    }
}
