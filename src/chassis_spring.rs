//! The car's visual chassis bounce (CarMeshComponent_TA.ChassisSpringComponent,
//! a SimpleSpringComponent_TA, read by the ChassisSpringControl bone, a
//! SkelControlRotationSpring_TA), which the camera adds to its rotation
//! (`camera_model::CarSample::chassis`).
//!
//! Both classes are native, so this is fitted to RLCal recordings of the
//! bone's rotation (`calibration/chassis_fit.py`), not ported. The form that
//! fits is a point mass on a damped spring, simulated in world space:
//!
//! - the spring's anchor rides on the car, `MASS_OFFSET` from its origin;
//! - the spring force and the damping are per local axis, and the damping
//!   acts on the mass's world velocity, so the body holds a lean
//!   proportional to speed (≈0.5 URR of pitch per uu/s), not only to
//!   acceleration;
//! - the displacement is clamped per local axis to `MAX_DISP`, and the bone
//!   rotation is the displacement normalised by that clamp, times
//!   `TO_PITCH` / `TO_ROLL` (`SpringToPitch` / `SpringToRoll`; yaw is
//!   always 0 in the recordings);
//! - the step is semi-implicit Euler with the frame's DeltaTime capped at
//!   `MAX_DT` (the game's spring visibly caps it on long frames).
//!
//! The forward axis is pinned down well: the free ring after a teleport
//! gives stiffness 200.4 and damping 5.05 (taken as 200 and 5), and
//! straight-line driving then fits to ~15 URR rms. The
//! lateral and vertical constants and the offset are a least-squares fit
//! over ground and air recordings (on held-out runs: ground pitch ≈ 80 and
//! roll ≈ 57 URR rms, against 620 and 234 for no bounce at all; air pitch
//! ≈ 130 URR rms of ±1500, where the camera ignores the bounce anyway).
//! `calibration/plugin` logs the spring's real settings for the
//! next recording, which should replace them.
//!
//! Units are Rocket League's (uu, Z up, left-handed); the result is an
//! Unreal rotator. Stiffness and damping are per unit mass.

use bevy::math::Vec3;

use crate::camera_model::Rot;

/// Spring stiffness / mass per local axis (forward, right, up), 1/s².
pub const STRENGTH: Vec3 = Vec3::new(200.0, 94.4, 228.0);
/// Damping / mass per local axis, 1/s, on the mass's world velocity.
pub const DAMPING: Vec3 = Vec3::new(5.0, 5.3, 6.5);
/// Displacement clamp per local axis, uu.
pub const MAX_DISP: Vec3 = Vec3::new(75.0, 22.2, 56.0);
/// Spring anchor relative to the car's origin, local uu.
pub const MASS_OFFSET: Vec3 = Vec3::new(-3.0, 0.0, 100.0);
/// Bone pitch per unit normalised displacement on (forward, right, up).
pub const TO_PITCH: Vec3 = Vec3::new(-1500.0, 0.0, 0.0);
/// Bone roll per unit normalised displacement on (forward, right, up).
pub const TO_ROLL: Vec3 = Vec3::new(0.0, 400.0, 0.0);
/// The bone's rotation limits (pitch, roll), Unreal units: the recorded
/// extremes, reached exactly when the displacement is at its clamp.
pub const ROT_MAX: (i32, i32) = (1500, 400);
/// Longest step the spring takes, s.
pub const MAX_DT: f32 = 0.05;

/// The spring's state: the mass relative to its anchor (world) and the
/// mass's world velocity.
#[derive(Debug, Clone, Copy, Default)]
pub struct ChassisSpring {
    state: Option<State>,
}

#[derive(Debug, Clone, Copy)]
struct State {
    /// Mass minus anchor, world uu.
    rel: Vec3,
    /// Mass velocity, world uu/s.
    vel: Vec3,
    anchor: Vec3,
}

fn local(axes: (Vec3, Vec3, Vec3), v: Vec3) -> Vec3 {
    Vec3::new(axes.0.dot(v), axes.1.dot(v), axes.2.dot(v))
}

fn world(axes: (Vec3, Vec3, Vec3), v: Vec3) -> Vec3 {
    axes.0 * v.x + axes.1 * v.y + axes.2 * v.z
}

impl ChassisSpring {
    pub fn new() -> Self {
        Self::default()
    }

    /// Forget the state: the next update starts settled at that frame's speed.
    pub fn reset(&mut self) {
        self.state = None;
    }

    /// Advance one rendered frame with the car's location, rotation and
    /// velocity; returns the chassis bone rotation.
    pub fn update(&mut self, loc: Vec3, rot: Rot, vel: Vec3, dt: f32) -> Rot {
        let axes = rot.axes();
        let anchor = loc + world(axes, MASS_OFFSET);
        let s = self.state.get_or_insert_with(|| {
            // Settled: the lean that holds this velocity, mass moving with the car.
            let d = (-DAMPING * local(axes, vel) / STRENGTH).clamp(-MAX_DISP, MAX_DISP);
            State { rel: world(axes, d), vel, anchor }
        });
        let h = dt.clamp(0.0, MAX_DT);
        let d = local(axes, s.rel);
        let acc = -STRENGTH * d - DAMPING * local(axes, s.vel);
        s.vel += world(axes, acc) * h;
        s.rel += s.vel * h - (anchor - s.anchor);
        s.anchor = anchor;
        let d = local(axes, s.rel).clamp(-MAX_DISP, MAX_DISP);
        s.rel = world(axes, d);
        bone_rotation(d)
    }
}

/// SkelControlRotationSpring_TA: normalised displacement to the bone's rotator.
fn bone_rotation(d: Vec3) -> Rot {
    let n = d / MAX_DISP;
    let (pmax, rmax) = ROT_MAX;
    let pitch = (TO_PITCH.dot(n).trunc() as i32).clamp(-pmax, pmax);
    let roll = (TO_ROLL.dot(n).trunc() as i32).clamp(-rmax, rmax);
    Rot::new(pitch, 0, roll)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 144.0;

    fn drive(spring: &mut ChassisSpring, loc: &mut Vec3, vel: Vec3, frames: usize) -> Rot {
        let mut out = Rot::default();
        for _ in 0..frames {
            *loc += vel * DT;
            out = spring.update(*loc, Rot::default(), vel, DT);
        }
        out
    }

    #[test]
    fn parked_car_is_level() {
        let mut s = ChassisSpring::new();
        let r = drive(&mut s, &mut Vec3::new(0.0, 0.0, 17.0), Vec3::ZERO, 300);
        assert_eq!(r, Rot::default());
    }

    #[test]
    fn steady_speed_leans_back_in_proportion() {
        // Damping on world velocity: at a steady speed the mass trails by
        // DAMPING/STRENGTH * v, i.e. pitch ≈ 0.5 URR per uu/s, as recorded.
        let mut s = ChassisSpring::new();
        let mut loc = Vec3::ZERO;
        let r = drive(&mut s, &mut loc, Vec3::new(1000.0, 0.0, 0.0), 600);
        let want = -TO_PITCH.x * DAMPING.x / STRENGTH.x * 1000.0 / MAX_DISP.x;
        assert!((r.pitch as f32 - want).abs() < 2.0, "{r:?} vs {want}");
        assert_eq!(r.roll, 0);
    }

    #[test]
    fn braking_rocks_forward_then_settles() {
        let mut s = ChassisSpring::new();
        let mut loc = Vec3::ZERO;
        drive(&mut s, &mut loc, Vec3::new(1000.0, 0.0, 0.0), 600);
        // Stop dead: the mass carries on forward (nose down), then rings out.
        let first = drive(&mut s, &mut loc, Vec3::ZERO, 20);
        assert!(first.pitch < -300, "{first:?}");
        let settled = drive(&mut s, &mut loc, Vec3::ZERO, 1500);
        assert!(settled.pitch.abs() <= 1, "{settled:?}");
    }

    #[test]
    fn free_ring_matches_recorded_frequency() {
        // Recorded after a teleport: pitch rings with a ~0.45 s period.
        let mut s = ChassisSpring::new();
        let mut loc = Vec3::ZERO;
        drive(&mut s, &mut loc, Vec3::new(500.0, 0.0, 0.0), 600);
        let mut prev = drive(&mut s, &mut loc, Vec3::ZERO, 1).pitch;
        let mut crossings = vec![];
        for i in 0..288 {
            let p = drive(&mut s, &mut loc, Vec3::ZERO, 1).pitch;
            if (p > 0) != (prev > 0) && p != 0 && prev != 0 {
                crossings.push(i);
            }
            prev = p;
        }
        assert!(crossings.len() >= 2, "{crossings:?}");
        let half = (crossings[1] - crossings[0]) as f32 * DT;
        assert!((half - 0.225).abs() < 0.02, "half period {half}");
    }

    #[test]
    fn clamps_to_the_bone_limits() {
        let mut s = ChassisSpring::new();
        let mut loc = Vec3::ZERO;
        drive(&mut s, &mut loc, Vec3::ZERO, 10);
        // A teleport backwards leaves the mass far ahead: it is dragged to its
        // displacement limit and the nose dips by the full bone limit.
        loc += Vec3::new(-3000.0, 0.0, 0.0);
        let r = s.update(loc, Rot::default(), Vec3::ZERO, DT);
        assert_eq!(r.pitch, -ROT_MAX.0);
        // Sideways to the right: the mass is left on the car's left.
        let mut s = ChassisSpring::new();
        s.update(Vec3::ZERO, Rot::default(), Vec3::ZERO, DT);
        let r = s.update(Vec3::new(0.0, 3000.0, 0.0), Rot::default(), Vec3::ZERO, DT);
        assert_eq!(r.roll.abs(), ROT_MAX.1);
    }
}
