//! The car's visual chassis bounce (CarMeshComponent_TA.ChassisSpringComponent,
//! a SimpleSpringComponent_TA, read by the ChassisSpringControl bone), which
//! the camera adds to its rotation
//! (`camera_model::CarSample::chassis`).
//!
//! Both classes are native, so the update rule is reconstructed from RLCal
//! recordings of the spring's own state (Displacement, MassLocation,
//! MassVelocity), while the constants are the game's: the `# chassis_spring`
//! header of RLCal's frame logs reads them from the car's
//! SimpleSpringSettings (Octane, run 20261209-220643: Strength 200/50/100,
//! Damping 5/5/5, MaxDisplacement 75/20/50, Mass 1, MassOffset 0/0/100,
//! MaxSpeed 3000, no MinDisplacement). Once per rendered frame, with the
//! frame's DeltaTime `h`:
//!
//! - the spring's anchor rides on the car, `MASS_OFFSET` from its origin;
//! - the force is per local axis (last frame's axes) on the stored, clamped
//!   displacement, and the damping acts on the mass's world velocity, so the
//!   body holds a lean proportional to speed (≈0.5 URR of pitch per uu/s);
//!   gravity (-650 uu/s²) pulls the mass too (a 6.5 uu sag at rest);
//! - semi-implicit Euler: velocity, then position;
//! - the displacement from the new anchor is clamped per local axis to
//!   `MAX_DISP` and the mass moved there; its velocity becomes the distance it
//!   actually moved over `h`, capped at `MAX_SPEED` (a teleport drags the mass
//!   at 3000 uu/s);
//! - the bone rotation is the displacement normalised by `MAX_DISP`, times
//!   `TO_PITCH` / `TO_ROLL` (−1500 URR per unit forward, 400 per unit right),
//!   truncated. ChassisSpringControl is a plain SkelControlSingleBone, so the
//!   mapping is native; it matches the recorded bone rotation to the unit.
//!
//! Replaying the recorded mass state one frame ahead, this gives the mass
//! velocity to 0.7 uu/s median (2.9 mean; clamped frames ≈50).
//!
//! Units are Rocket League's (uu, Z up, left-handed); the result is an
//! Unreal rotator. Stiffness and damping are per unit mass (Mass is 1).

use bevy::math::Vec3;

use crate::camera_model::Rot;

/// Spring stiffness / mass per local axis (forward, right, up), 1/s².
pub const STRENGTH: Vec3 = Vec3::new(200.0, 50.0, 100.0);
/// Damping / mass per local axis, 1/s, on the mass's world velocity.
pub const DAMPING: Vec3 = Vec3::new(5.0, 5.0, 5.0);
/// Displacement clamp per local axis, uu.
pub const MAX_DISP: Vec3 = Vec3::new(75.0, 20.0, 50.0);
/// Spring anchor relative to the car's origin, local uu.
pub const MASS_OFFSET: Vec3 = Vec3::new(0.0, 0.0, 100.0);
/// The mass's speed limit, uu/s.
pub const MAX_SPEED: f32 = 3000.0;
/// Gravity on the mass, world uu/s².
pub const GRAVITY: Vec3 = Vec3::new(0.0, 0.0, -650.0);
/// Bone pitch per unit normalised displacement on (forward, right, up).
pub const TO_PITCH: Vec3 = Vec3::new(-1500.0, 0.0, 0.0);
/// Bone roll per unit normalised displacement on (forward, right, up).
pub const TO_ROLL: Vec3 = Vec3::new(0.0, 400.0, 0.0);
/// The bone's rotation limits (pitch, roll), Unreal units: the recorded
/// extremes, reached exactly when the displacement is at its clamp.
pub const ROT_MAX: (i32, i32) = (1500, 400);

/// The spring's state: the mass's world location and velocity, and the
/// clamped displacement in the car's axes at the last update.
#[derive(Debug, Clone, Copy, Default)]
pub struct ChassisSpring {
    state: Option<State>,
}

#[derive(Debug, Clone, Copy)]
struct State {
    /// Mass location, world uu.
    mass: Vec3,
    /// Mass velocity, world uu/s.
    vel: Vec3,
    /// Displacement from the anchor in the car's axes, uu (clamped).
    disp: Vec3,
    /// The car's axes at the last update.
    axes: (Vec3, Vec3, Vec3),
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
            // Settled: the lean and sag that hold this velocity, mass moving with the car.
            let disp = ((local(axes, GRAVITY) - DAMPING * local(axes, vel)) / STRENGTH).clamp(-MAX_DISP, MAX_DISP);
            State { mass: anchor + world(axes, disp), vel, disp, axes }
        });
        if dt > 0.0 {
            let force = -STRENGTH * s.disp - DAMPING * local(s.axes, s.vel);
            let vel = s.vel + (world(s.axes, force) + GRAVITY) * dt;
            let disp = local(axes, s.mass + vel * dt - anchor).clamp(-MAX_DISP, MAX_DISP);
            let mass = anchor + world(axes, disp);
            s.vel = ((mass - s.mass) / dt).clamp_length_max(MAX_SPEED);
            s.mass = mass;
            s.disp = disp;
            s.axes = axes;
        }
        bone_rotation(s.disp)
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
