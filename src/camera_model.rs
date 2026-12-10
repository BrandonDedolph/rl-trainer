//! Rocket League's player camera, as the game computes it.
//!
//! A port of `calibration/camref.py`, which follows the game's own camera
//! script (CameraState_Car_TA, CameraState_BallCam_TA, CameraStateBlender_X,
//! Camera_X, Camera_TA), recovered from the running game with
//! `calibration/ue3decomp.py`, and its archetype constants read by reflection.
//! Validated against RLCal recordings with `cargo run --bin camcmp`.
//!
//! Everything here is in Rocket League's frame: Unreal units, Z up,
//! left-handed, rotators as integer Unreal angles (65536 per turn) truncated
//! the way the engine truncates them, because the camera accumulates them
//! frame by frame. Converting to the renderer's frame is the caller's job.

use bevy::math::Vec3;

// Archetype constants (Archetypes.Camera.CameraState_Car / Camera_Default).
const INTERP_TO_AIR_RATE: f32 = 4.0;
const INTERP_TO_GROUND_RATE: f32 = 2.0;
const FOCUS_RATE: f32 = 6.32;
const FOCUS_MAX_DIST: f32 = 100.0;
const FOCUS_OFFSET_RATE: f32 = 2.03;
const DISTANCE_RATE: f32 = 4.14;
const GROUND_ROT_RATE: f32 = 13.39;
const GROUND_ROT_RATE_WALL: f32 = 2.03;
const STIFFNESS_RATE_SCALE_MAX: f32 = 3.427;
const AIR_VEL_INFLUENCE: f32 = 35.0;
const AIR_VEL_INFLUENCE_MAX_SPEED: f32 = 10.0;
const DISTANCE_SPEED_SCALE: f32 = 0.05;
const DISTANCE_OFFSET_MIN: f32 = -50.0;
const MAX_SPEED_FOV: f32 = 5.0;
const FOV_INTERP_SPEED: f32 = 25.0;
const SUPERSONIC_FOV: f32 = 10.0;
const SUPERSONIC_FOV_INTERP_SPEED: f32 = 40.0;
const ROLL_SCALE: f32 = 0.1;
const BOUNCY_CHASSIS_SCALE: f32 = 0.065;
const GROUND_NORMAL_RATE: f32 = 10.46;
const BALLCAM_ROT_RATE: f32 = 8.59;
const BALLCAM_PITCH_SCALE: f32 = 0.8;
const BALLCAM_PITCH_FOCUS_Z: f32 = 0.005;
const BALLCAM_PITCH_EXTENT: (f32, f32) = (4000.0, 8000.0);
const CAR_MAX_SPEED: f32 = 2300.0;
/// Camera_TA.GroundClampZOffset above the pylon's GroundZ (0).
const GROUND_CLAMP_Z: f32 = 10.0;
/// Unreal angle units per radian.
pub const URR_PER_RAD: f32 = 32768.0 / std::f32::consts::PI;

/// An Unreal rotator: pitch, yaw, roll in Unreal angle units.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rot {
    pub pitch: i32,
    pub yaw: i32,
    pub roll: i32,
}

fn trunc(x: f32) -> i32 {
    x.trunc() as i32
}

fn norm_axis(a: i32) -> i32 {
    let a = a & 0xFFFF;
    if a > 32767 { a - 65536 } else { a }
}

impl Rot {
    pub const fn new(pitch: i32, yaw: i32, roll: i32) -> Self {
        Self { pitch, yaw, roll }
    }
    fn norm(self) -> Self {
        Self::new(norm_axis(self.pitch), norm_axis(self.yaw), norm_axis(self.roll))
    }
    fn add(self, o: Self) -> Self {
        Self::new(self.pitch + o.pitch, self.yaw + o.yaw, self.roll + o.roll)
    }
    fn sub(self, o: Self) -> Self {
        Self::new(self.pitch - o.pitch, self.yaw - o.yaw, self.roll - o.roll)
    }
    fn scale(self, s: f32) -> Self {
        Self::new(trunc(self.pitch as f32 * s), trunc(self.yaw as f32 * s), trunc(self.roll as f32 * s))
    }
    /// Object.RLerp with bShortestPath.
    fn lerp(self, to: Self, alpha: f32) -> Self {
        self.add(to.sub(self).norm().scale(alpha))
    }

    /// FRotationMatrix axes: (forward, right, up).
    pub fn axes(self) -> (Vec3, Vec3, Vec3) {
        let [p, y, r] = [self.pitch, self.yaw, self.roll].map(|v| v as f32 / URR_PER_RAD);
        let (sp, cp, sy, cy, sr, cr) = (p.sin(), p.cos(), y.sin(), y.cos(), r.sin(), r.cos());
        let f = Vec3::new(cp * cy, cp * sy, sp);
        let rt = Vec3::new(sr * sp * cy - cr * sy, sr * sp * sy + cr * cy, -sr * cp);
        let up = Vec3::new(-(cr * sp * cy + sr * sy), cy * sr - cr * sp * sy, cr * cp);
        (f, rt, up)
    }
    pub fn forward(self) -> Vec3 {
        self.axes().0
    }

    /// The rotator of an orthonormal frame (forward, right, up), as FMatrix::Rotator.
    pub fn from_axes(f: Vec3, right: Vec3, up: Vec3) -> Self {
        let pitch = f.z.atan2(f.x.hypot(f.y));
        let yaw = f.y.atan2(f.x);
        let roll = (-right.z).atan2(up.z);
        Self::new(trunc(pitch * URR_PER_RAD), trunc(yaw * URR_PER_RAD), trunc(roll * URR_PER_RAD))
    }
}

/// FVector::Rotation (no roll).
fn vrot(v: Vec3) -> Rot {
    let yaw = trunc(v.y.atan2(v.x) * URR_PER_RAD);
    let pitch = trunc(v.z.atan2(v.x.hypot(v.y)) * URR_PER_RAD);
    Rot::new(pitch, yaw, 0)
}

/// Object.GetSmoothInterpLerpValue.
fn smooth_alpha(rate: f32, dt: f32) -> f32 {
    1.0 - (-rate * dt).exp()
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// CameraState_Car_TA.UpdateInterpVector (the frame-rate independent path).
#[derive(Debug, Clone, Copy)]
struct InterpVector {
    rate: f32,
    max_distance: f32,
    loc: Option<Vec3>,
}

impl InterpVector {
    const fn new(rate: f32, max_distance: f32) -> Self {
        Self { rate, max_distance, loc: None }
    }
    fn update(&mut self, target: Vec3, dt: f32) -> Vec3 {
        let Some(loc) = self.loc else {
            self.loc = Some(target);
            return target;
        };
        let mut loc = loc.lerp(target, smooth_alpha(self.rate, dt));
        let delta = target - loc;
        if self.max_distance > 0.0 && delta.length_squared() > self.max_distance * self.max_distance {
            loc = target - delta.normalize_or_zero() * self.max_distance;
        }
        self.loc = Some(loc);
        loc
    }
    fn get(&self) -> Vec3 {
        self.loc.unwrap_or(Vec3::ZERO)
    }
}

/// The user's camera settings, as in the game's menu.
#[derive(Debug, Clone, Copy)]
pub struct Settings {
    /// Horizontal degrees for a 16:9 view.
    pub fov: f32,
    pub height: f32,
    /// Degrees; negative looks down.
    pub pitch: f32,
    pub distance: f32,
    pub stiffness: f32,
    pub swivel_speed: f32,
    pub transition_speed: f32,
}

/// Camera_X.CameraOrientation.
#[derive(Debug, Clone, Copy)]
pub struct Pov {
    pub focus: Vec3,
    pub rot: Rot,
    pub distance: f32,
    /// Horizontal degrees.
    pub fov: f32,
    pub loc: Vec3,
}

impl Default for Pov {
    fn default() -> Self {
        Self { focus: Vec3::ZERO, rot: Rot::default(), distance: 0.0, fov: 90.0, loc: Vec3::ZERO }
    }
}

impl Pov {
    /// Camera_X.FinalizeOrientation.
    fn finalize(&mut self) {
        self.rot = self.rot.norm();
        self.loc = self.focus - self.rot.forward() * self.distance;
    }
}

/// What the camera reads from the car each frame.
#[derive(Debug, Clone, Copy)]
pub struct CarSample {
    pub loc: Vec3,
    pub rot: Rot,
    pub vel: Vec3,
    /// CameraState_CarRef_TA.IsOnGround: on the ground and the jump
    /// component not active.
    pub on_ground: bool,
    /// Vehicle_TA.GetGroundNormal.
    pub ground_normal: Vec3,
    pub supersonic: bool,
    /// ChassisSpringControl bone rotation (the visual suspension bounce).
    pub chassis: Rot,
}

/// CameraState_Car_TA, with the CameraState_BallCam_TA overrides when `ballcam`.
#[derive(Debug, Clone)]
struct CarCamera {
    s: Settings,
    ballcam: bool,
    focus_interp: InterpVector,
    focus_offset_interp: InterpVector,
    distance_interp: InterpVector,
    first: bool,
    on_ground: bool,
    air_ground_blend: f32,
    ground_normal: Vec3,
    rot_ground: Rot,
    rot_wall: Rot,
    ball_loc: Vec3,
    vo_focus_z: f32,
    vo_pitch: i32,
    vo_distance: f32,
}

impl CarCamera {
    fn new(s: Settings, ballcam: bool) -> Self {
        Self {
            s,
            ballcam,
            focus_interp: InterpVector::new(FOCUS_RATE, FOCUS_MAX_DIST),
            focus_offset_interp: InterpVector::new(FOCUS_OFFSET_RATE, 0.0),
            distance_interp: InterpVector::new(DISTANCE_RATE, 0.0),
            first: true,
            on_ground: false,
            air_ground_blend: 0.0,
            ground_normal: Vec3::Z,
            rot_ground: Rot::default(),
            rot_wall: Rot::default(),
            ball_loc: Vec3::ZERO,
            vo_focus_z: 0.0,
            vo_pitch: 0,
            vo_distance: 0.0,
        }
    }

    /// BeginCameraState.
    fn begin(&mut self, car: &CarSample) {
        self.update_view_offset();
        self.on_ground = car.on_ground;
        self.air_ground_blend = if self.on_ground { 1.0 } else { 0.0 };
        self.ground_normal = car.ground_normal;
        self.first = true;
        self.focus_interp.loc = None;
        self.distance_interp.loc = None;
        self.focus_offset_interp.loc = None;
    }

    fn update_view_offset(&mut self) {
        self.vo_focus_z = self.s.height;
        self.vo_pitch = trunc(self.s.pitch * 182.0444);
        self.vo_distance = self.s.distance; // CameraStartDistance 0, car scale 1
    }

    fn update_air_ground_blend(&mut self, car: &CarSample, dt: f32) {
        if self.on_ground != car.on_ground {
            self.on_ground = car.on_ground;
            if self.on_ground {
                self.ground_normal = car.ground_normal;
            }
        }
        self.air_ground_blend += if self.on_ground { INTERP_TO_GROUND_RATE * dt } else { -INTERP_TO_AIR_RATE * dt };
        self.air_ground_blend = self.air_ground_blend.clamp(0.0, 1.0);
    }

    fn update_focus_world_offset(&mut self, car: &CarSample, dt: f32) {
        if self.ballcam {
            self.focus_offset_interp.loc = Some(Vec3::new(0.0, 0.0, self.vo_focus_z));
            return;
        }
        let target =
            if self.air_ground_blend >= 1.0 { car.rot.axes().2 * self.vo_focus_z } else { Vec3::new(0.0, 0.0, self.vo_focus_z) };
        self.focus_offset_interp.update(target, dt);
    }

    fn update_focus(&mut self, car: &CarSample, pov: &mut Pov, dt: f32) {
        self.focus_interp.max_distance = if self.ballcam { 0.001 } else { FOCUS_MAX_DIST };
        let focus = car.loc + self.focus_offset_interp.get();
        let interp = self.focus_interp.update(focus, dt);
        let fwd = pov.rot.forward();
        let mut off = interp - pov.loc;
        off -= fwd * fwd.dot(off);
        off += fwd * fwd.dot(focus - pov.loc);
        pov.focus = (pov.loc + off).lerp(focus, self.s.stiffness);
    }

    fn add_pitch_offset(&self, r: Rot) -> Rot {
        Rot::new(r.pitch + self.vo_pitch.min(16384 - r.pitch), r.yaw, r.roll)
    }

    fn update_ground_pov(&mut self, car: &CarSample, pov: &mut Pov, dt: f32) {
        self.ground_normal =
            self.ground_normal.lerp(car.ground_normal, smooth_alpha(GROUND_NORMAL_RATE, dt)).normalize_or_zero();
        let u = self.ground_normal;
        let r = u.cross(car.rot.forward());
        let f = r.cross(u);
        let car_pitch = vrot(f).pitch as f32;
        let blend = (car_pitch.abs() / 48000.0).min(1.0);
        let cam_dir = f.lerp(if car_pitch > 0.0 { -u } else { u }, blend);
        let new_rot = self.add_pitch_offset(vrot(cam_dir));
        if self.first {
            pov.rot = new_rot;
            return;
        }
        let scale = lerp(1.0, STIFFNESS_RATE_SCALE_MAX, self.s.stiffness);
        self.rot_ground = if self.s.stiffness < 1.0 {
            pov.rot.lerp(new_rot, smooth_alpha(GROUND_ROT_RATE * scale, dt))
        } else {
            new_rot
        };
        self.rot_wall = pov.rot.lerp(new_rot, smooth_alpha(GROUND_ROT_RATE_WALL * scale, dt));
        pov.rot = self.rot_ground.lerp(self.rot_wall, 1.0 - u.z.abs());
    }

    fn update_air_pov(&self, car: &CarSample, pov: &mut Pov) {
        if self.first {
            let speed2d = car.vel.x.hypot(car.vel.y);
            let yaw = car.rot.lerp(vrot(car.vel), (speed2d / 500.0).min(1.0)).yaw;
            pov.rot = self.add_pitch_offset(Rot::new(0, yaw, 0));
            return;
        }
        let speed = car.vel.length();
        let rate = lerp(AIR_VEL_INFLUENCE, AIR_VEL_INFLUENCE_MAX_SPEED, (speed / CAR_MAX_SPEED).min(1.0));
        let mut new_rot = pov.rot.lerp(vrot(pov.focus - pov.loc), (rate / 60.0).min(1.0));
        let speed2d = car.vel.x.hypot(car.vel.y) / CAR_MAX_SPEED;
        if car.vel.dot(new_rot.forward()) < 0.0 {
            // ScalePitch
            new_rot.pitch = trunc(new_rot.pitch as f32 * (1.0 - speed2d));
        }
        pov.rot = new_rot;
    }

    fn update_air_and_ground(&mut self, car: &CarSample, pov: &mut Pov, dt: f32) {
        if self.ballcam {
            self.update_ballcam_rotation(pov, dt);
        } else if self.air_ground_blend >= 1.0 {
            self.update_ground_pov(car, pov, dt);
        } else if self.air_ground_blend <= 0.0 {
            self.update_air_pov(car, pov);
        } else {
            let (mut air, mut ground) = (*pov, *pov);
            self.update_ground_pov(car, &mut ground, dt);
            self.update_air_pov(car, &mut air);
            // Camera_X.BlendCameraOrientations(Air, Ground, Blend)
            let a = self.air_ground_blend;
            pov.distance = lerp(air.distance, ground.distance, a);
            pov.focus = air.focus.lerp(ground.focus, a);
            pov.rot = air.rot.lerp(ground.rot, a);
            pov.fov = lerp(air.fov, ground.fov, a);
            pov.finalize();
        }
    }

    fn update_ballcam_rotation(&self, pov: &mut Pov, dt: f32) {
        let ball = self.ball_loc;
        let to_ball = vrot(ball - pov.focus);
        pov.focus += Vec3::new(0.0, 0.0, (to_ball.pitch as f32).abs() * BALLCAM_PITCH_FOCUS_Z);
        let to_ball = vrot(ball - pov.focus);
        let (lo, hi) = BALLCAM_PITCH_EXTENT;
        let strength = (((to_ball.pitch as f32).abs() - lo) / (hi - lo)).clamp(0.0, 1.0);
        let pitch = trunc(lerp(self.vo_pitch as f32, to_ball.pitch as f32, BALLCAM_PITCH_SCALE * strength));
        let target = Rot::new(pitch, to_ball.yaw, to_ball.roll);
        pov.rot = if self.first { target } else { pov.rot.lerp(target, smooth_alpha(BALLCAM_ROT_RATE, dt)) };
    }

    fn update_distance(&mut self, car: &CarSample, pov: &mut Pov, dt: f32) {
        let dir = pov.rot.forward();
        let d = self.vo_distance
            + (car.vel.dot(dir) * DISTANCE_SPEED_SCALE * (1.0 - self.s.stiffness)).max(DISTANCE_OFFSET_MIN);
        pov.distance = self.distance_interp.update(Vec3::new(d, 0.0, 0.0), dt).x;
    }

    fn update_fov(&self, car: &CarSample, pov: &mut Pov, dt: f32) {
        let (new_fov, speed) = if car.supersonic {
            (self.s.fov + SUPERSONIC_FOV, SUPERSONIC_FOV_INTERP_SPEED)
        } else {
            (lerp(self.s.fov, self.s.fov + MAX_SPEED_FOV, car.vel.length() / CAR_MAX_SPEED), FOV_INTERP_SPEED)
        };
        if self.first {
            pov.fov = new_fov;
        } else {
            let m = speed * dt;
            pov.fov += (new_fov - pov.fov).clamp(-m, m);
        }
    }

    fn update_rotation_modifiers(&self, car: &CarSample, pov: &mut Pov, dt: f32) {
        if self.ballcam || self.air_ground_blend <= 0.0 {
            return;
        }
        let right = car.rot.axes().1;
        pov.rot.roll = trunc(vrot(right).pitch as f32 * -ROLL_SCALE * self.air_ground_blend);
        if dt > 0.0 {
            pov.rot = pov.rot.add(car.chassis.scale(BOUNCY_CHASSIS_SCALE).scale(60.0 / (1.0 / dt)));
        }
    }

    /// UpdateValidPOV.
    fn update(&mut self, car: &CarSample, pov: &mut Pov, dt: f32) {
        self.update_view_offset();
        self.update_air_ground_blend(car, dt);
        self.update_focus_world_offset(car, dt);
        self.update_focus(car, pov, dt);
        self.update_air_and_ground(car, pov, dt);
        self.update_distance(car, pov, dt);
        self.update_fov(car, pov, dt);
        self.update_rotation_modifiers(car, pov, dt);
        self.first = false;
    }
}

/// CameraState_Car_TA.StaticOverrideBlendParams: seconds to blend between
/// car cam and ball cam.
fn blend_time(s: &Settings) -> f32 {
    let t = s.transition_speed.clamp(1.0, 2.0);
    lerp(0.5, 0.0, (t - 1.0).clamp(0.0, 1.0))
}

/// A state change being blended in (CameraStateBlender_X).
#[derive(Debug, Clone)]
struct Transition {
    total: f32,
    remaining: f32,
    old: CarCamera,
    snapshot: Pov,
    started: bool,
    /// (focus, rot, distance, fov) of old minus new at the start.
    delta: Option<(Vec3, Rot, f32, f32)>,
}

/// Camera_X.UpdateCamera with a CameraStateBlender_X between car cam and ball cam.
#[derive(Debug, Clone)]
pub struct Camera {
    pub settings: Settings,
    /// Window width / height; None for the game's 16:9 reference.
    pub aspect: Option<f32>,
    pre: Pov,
    state: Option<CarCamera>,
    transition: Option<Transition>,
}

impl Camera {
    pub fn new(settings: Settings, aspect: Option<f32>) -> Self {
        Self { settings, aspect, pre: Pov::default(), state: None, transition: None }
    }

    pub fn ballcam(&self) -> bool {
        self.state.as_ref().is_some_and(|s| s.ballcam)
    }

    /// Seconds left in a car cam / ball cam transition.
    pub fn transition_remaining(&self) -> f32 {
        self.transition.as_ref().map_or(0.0, |t| t.remaining)
    }

    /// Switch between car cam and ball cam (blended at the transition speed).
    pub fn set_ballcam(&mut self, ballcam: bool, car: &CarSample) {
        if self.state.as_ref().is_some_and(|s| s.ballcam == ballcam) {
            return;
        }
        let mut new = CarCamera::new(self.settings, ballcam);
        let Some(old) = self.state.take() else {
            new.begin(car);
            self.state = Some(new);
            return;
        };
        let t = blend_time(&self.settings);
        if t > 0.0 {
            self.transition =
                Some(Transition { total: t, remaining: t, old, snapshot: self.pre, started: false, delta: None });
        } else {
            new.begin(car);
        }
        self.state = Some(new);
    }

    /// Advance one frame; returns the final view (horizontal FOV, adjusted
    /// for `aspect` the way the game does).
    pub fn update(&mut self, car: &CarSample, ball: Vec3, dt: f32) -> Pov {
        if self.state.is_none() {
            self.set_ballcam(false, car);
        }
        let st = self.state.as_mut().expect("state set above");
        st.ball_loc = ball;
        let mut blending = false;
        if let Some(tr) = self.transition.as_mut() {
            tr.remaining -= dt;
            if tr.remaining <= 0.0 && !tr.started {
                st.begin(car);
                tr.started = true;
            }
            if tr.remaining > 0.0 {
                blending = true;
                if tr.started {
                    st.update(car, &mut self.pre, dt);
                } else {
                    tr.started = true;
                    let snap = &mut tr.snapshot;
                    let rot_last = snap.rot;
                    tr.old.ball_loc = ball;
                    tr.old.update(car, snap, dt);
                    snap.rot = rot_last;
                    st.begin(car);
                    st.update(car, &mut self.pre, dt);
                    tr.delta = Some((
                        snap.focus - self.pre.focus,
                        snap.rot.sub(self.pre.rot).norm(),
                        snap.distance - self.pre.distance,
                        snap.fov - self.pre.fov,
                    ));
                }
            }
        }
        if !blending {
            self.transition = None;
            st.update(car, &mut self.pre, dt);
        }
        self.pre.finalize();
        let mut post = self.pre;
        if let Some(Transition { total, remaining, delta: Some((f, r, d, fov)), .. }) = &self.transition {
            let pct = (remaining / total).powi(2); // BlendFunction 2 (ease in), BlendExp 2
            post.focus += *f * pct;
            post.rot = post.rot.add(r.scale(pct));
            post.distance += d * pct;
            post.fov += fov * pct;
            post.finalize();
        }
        if let Some(aspect) = self.aspect {
            // CameraUtils_X.UpdateAspectRatioFOV
            post.fov = 2.0 * (aspect * 0.5625 * (post.fov.to_radians() * 0.5).tan()).atan().to_degrees();
        }
        post.loc.z = post.loc.z.max(GROUND_CLAMP_Z); // Camera_TA.ClipToField
        post
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> Settings {
        Settings { fov: 110.0, height: 100.0, pitch: -5.0, distance: 270.0, stiffness: 0.4, swivel_speed: 6.5, transition_speed: 1.8 }
    }

    fn parked() -> CarSample {
        CarSample {
            loc: Vec3::new(0.0, 0.0, 17.0),
            rot: Rot::new(0, 16384, 0),
            vel: Vec3::ZERO,
            on_ground: true,
            ground_normal: Vec3::Z,
            supersonic: false,
            chassis: Rot::default(),
        }
    }

    #[test]
    fn parked_car_settles_behind_and_above() {
        let mut cam = Camera::new(settings(), None);
        let car = parked();
        let mut pov = Pov::default();
        for _ in 0..600 {
            pov = cam.update(&car, Vec3::new(0.0, 3000.0, 93.0), 1.0 / 144.0);
        }
        // Facing +y, pitched down 5 degrees, 270 back from a focus 100 above the car.
        assert!((pov.focus - Vec3::new(0.0, 0.0, 117.0)).length() < 0.01, "{:?}", pov.focus);
        assert_eq!(pov.rot.yaw, 16384);
        assert_eq!(pov.rot.pitch, trunc(-5.0 * 182.0444));
        assert!((pov.distance - 270.0).abs() < 1e-3);
        assert!((pov.fov - 110.0).abs() < 1e-4);
        assert!((pov.loc.y + 270.0 * (5.0f32).to_radians().cos()).abs() < 0.1, "{:?}", pov.loc);
    }

    #[test]
    fn rotator_axes_roundtrip() {
        for r in [Rot::new(1000, -20000, 3000), Rot::new(-8000, 30000, -12000), Rot::new(0, 16384, 0)] {
            let (f, rt, up) = r.axes();
            let back = Rot::from_axes(f, rt, up);
            assert!((back.pitch - r.pitch).abs() <= 1 && (back.yaw - r.yaw).abs() <= 1 && (back.roll - r.roll).abs() <= 1, "{r:?} {back:?}");
        }
    }
}
