//! Kickoff setup in RocketSim, as Rocket League starts a soccar round.
//!
//! Spawns are RL's five soccar kickoff positions (RLBot wiki "Useful Game
//! Values", the same table as RocketSim's `CAR_SPAWN_LOCATIONS_SOCCAR`, checked
//! against `vendor/rocketsim_rs/RocketSim/src/RLConst.h` by a test): car on its
//! wheels at z = 17, boost 33.3 (RocketSim `BOOST_SPAWN_AMOUNT` = 100/3), ball
//! at rest at the centre spot. Orange spawns are blue's rotated 180° about the
//! centre.
//!
//! Then the countdown: in RL the car sits at its spawn for 3 s ("3, 2, 1,
//! GO!") and can't move, while the player already holds the inputs they want
//! at "go" (boost, throttle, steer). [`countdown`] reproduces that: the car is
//! pinned at its spawn while the suspension settles under it, and nothing the
//! player holds acts on it. The first tick after the countdown is "go" (tick
//! 0 of an attempt), and the inputs held through the countdown apply from it.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};
use std::pin::Pin;

use rocketsim_rs::{
    math::{Angle, Vec3},
    sim::{Arena, BallState, CarControls, CarState, Team},
};

/// Kickoff boost (RL and RocketSim: a third of a full tank).
pub const KICKOFF_BOOST: f32 = 100.0 / 3.0;
/// Car origin height at rest on its wheels at a kickoff spawn.
pub const CAR_SPAWN_Z: f32 = 17.0;
/// Ball rest height at the centre spot (RocketSim `BALL_REST_Z`: radius 91.25
/// plus the arena mesh's collision margin).
pub const BALL_REST_Z: f32 = 93.15;
/// RL's kickoff countdown: 3 s at 120 ticks/s.
pub const COUNTDOWN_TICKS: u32 = 360;

/// RL's soccar kickoff spawns, named from the blue player's seat as RLBot does
/// (blue faces +y, so its right is -x). "Diagonal" is the corner spawn,
/// "off-centre" the back spawn beside the centre one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Spawn {
    DiagonalRight,
    DiagonalLeft,
    OffCenterRight,
    OffCenterLeft,
    Center,
}

impl Spawn {
    pub const ALL: [Spawn; 5] =
        [Spawn::DiagonalRight, Spawn::DiagonalLeft, Spawn::OffCenterRight, Spawn::OffCenterLeft, Spawn::Center];

    /// Blue's spawn: x, y (uu) and yaw (radians; 0 faces +x, π/2 faces +y).
    pub fn blue(self) -> (f32, f32, f32) {
        match self {
            Spawn::DiagonalRight => (-2048.0, -2560.0, FRAC_PI_4),
            Spawn::DiagonalLeft => (2048.0, -2560.0, 3.0 * FRAC_PI_4),
            Spawn::OffCenterRight => (-256.0, -3840.0, FRAC_PI_2),
            Spawn::OffCenterLeft => (256.0, -3840.0, FRAC_PI_2),
            Spawn::Center => (0.0, -4608.0, FRAC_PI_2),
        }
    }

    /// The same spawn on the other side (left <-> right; the centre is its own mirror).
    pub fn mirrored(self) -> Spawn {
        match self {
            Spawn::DiagonalRight => Spawn::DiagonalLeft,
            Spawn::DiagonalLeft => Spawn::DiagonalRight,
            Spawn::OffCenterRight => Spawn::OffCenterLeft,
            Spawn::OffCenterLeft => Spawn::OffCenterRight,
            Spawn::Center => Spawn::Center,
        }
    }

    /// Short name, used in test names (`speedflip_<name>_<dir>`).
    pub fn name(self) -> &'static str {
        match self {
            Spawn::DiagonalRight => "diag_right",
            Spawn::DiagonalLeft => "diag_left",
            Spawn::OffCenterRight => "offcenter_right",
            Spawn::OffCenterLeft => "offcenter_left",
            Spawn::Center => "center",
        }
    }

    /// Position (x, y, z) and yaw (radians) for a team.
    pub fn pose(self, team: Team) -> ([f32; 3], f32) {
        let (x, y, yaw) = self.blue();
        match team {
            Team::Blue => ([x, y, CAR_SPAWN_Z], yaw),
            Team::Orange => ([-x, -y, CAR_SPAWN_Z], yaw + std::f32::consts::PI),
        }
    }

    /// Yaw in degrees, as the RLCal test format writes rotations.
    pub fn yaw_deg(self, team: Team) -> f32 {
        let deg = self.pose(team).1.to_degrees();
        if deg > 180.0 { deg - 360.0 } else { deg }
    }
}

/// `base` (a car's state after a reset) moved to a kickoff spawn: at rest, on
/// its wheels, with kickoff boost and no jump or flip used.
pub fn spawn_state(base: CarState, spawn: Spawn, team: Team) -> CarState {
    let ([x, y, z], yaw) = spawn.pose(team);
    let mut s = base;
    s.pos = Vec3::new(x, y, z);
    s.rot_mat = Angle { yaw, pitch: 0.0, roll: 0.0 }.to_rotmat();
    s.vel = Vec3::ZERO;
    s.ang_vel = Vec3::ZERO;
    s.boost = KICKOFF_BOOST;
    s.is_on_ground = true;
    s.wheels_with_contact = [true; 4];
    s.has_jumped = false;
    s.has_double_jumped = false;
    s.has_flipped = false;
    s.is_jumping = false;
    s.is_flipping = false;
    s.jump_time = 0.0;
    s.flip_time = 0.0;
    s.air_time = 0.0;
    s.air_time_since_jump = 0.0;
    s.is_boosting = false;
    s.boosting_time = 0.0;
    s.time_since_boosted = 0.0;
    s.is_supersonic = false;
    s.supersonic_time = 0.0;
    s.handbrake_val = 0.0;
    s
}

/// Reset the arena for a kickoff with `car_id` at `spawn`: ball at the centre
/// spot, boost pads up, the car placed by [`spawn_state`], then the countdown.
/// Other cars (if any) keep RocketSim's own kickoff placement. The next
/// [`Arena::step`] is "go".
pub fn setup_kickoff(mut arena: Pin<&mut Arena>, car_id: u32, spawn: Spawn) {
    // Resets the ball, boost pads and every car's state; then our car is moved.
    arena.as_mut().reset_to_random_kickoff(Some(0));
    let team = arena.get_car_team(car_id);
    let state = spawn_state(arena.as_mut().get_car(car_id), spawn, team);
    arena.as_mut().set_car(car_id, state).expect("car exists");
    arena.as_mut().set_ball(BallState::default());
    countdown(arena, car_id, spawn, COUNTDOWN_TICKS);
}

/// Step `ticks` countdown ticks: no input acts on the car, and it's put back at
/// its spawn (at rest, kickoff boost) after every tick, so only its suspension
/// settles, as in RL.
pub fn countdown(mut arena: Pin<&mut Arena>, car_id: u32, spawn: Spawn, ticks: u32) {
    let team = arena.get_car_team(car_id);
    arena.as_mut().set_car_controls(car_id, CarControls::default()).expect("car exists");
    for _ in 0..ticks {
        arena.as_mut().step(1);
        let state = spawn_state(arena.as_mut().get_car(car_id), spawn, team);
        arena.as_mut().set_car(car_id, state).expect("car exists");
    }
    // The ball doesn't move during the countdown either.
    arena.as_mut().set_ball(BallState::default());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Our table is RocketSim's (which cites the RLBot wiki).
    #[test]
    fn spawns_match_rocketsim_table() {
        let src = include_str!("../vendor/rocketsim_rs/RocketSim/src/RLConst.h");
        let start = src.find("CAR_SPAWN_LOCATIONS_SOCCAR[").unwrap();
        let table = &src[start..start + src[start..].find("};").unwrap()];
        let rows: Vec<(f32, f32, f32)> = table
            .lines()
            .filter_map(|l| {
                let l = l.trim().strip_prefix('{')?;
                let parts: Vec<&str> = l.trim_end_matches(['}', ',', ' ']).split(',').map(str::trim).collect();
                let yaw = match parts[2] {
                    "M_PI_4 * 1" => FRAC_PI_4,
                    "M_PI_4 * 2" => FRAC_PI_2,
                    "M_PI_4 * 3" => 3.0 * FRAC_PI_4,
                    other => panic!("yaw {other}"),
                };
                Some((parts[0].parse().ok()?, parts[1].parse().ok()?, yaw))
            })
            .collect();
        assert_eq!(rows.len(), 5);
        for s in Spawn::ALL {
            assert!(rows.contains(&s.blue()), "{s:?} not in RocketSim's table");
        }
        assert!(src.contains("BOOST_SPAWN_AMOUNT = BOOST_MAX / 3"));
        assert!(src.contains("CAR_SPAWN_REST_Z = 17.f"));
        assert!(src.contains("BALL_REST_Z = 93.15f"));
    }

    #[test]
    fn mirror_and_teams() {
        for s in Spawn::ALL {
            let (x, y, yaw) = s.blue();
            let (mx, my, myaw) = s.mirrored().blue();
            assert_eq!((mx, my), (-x, y));
            assert!((myaw - (std::f32::consts::PI - yaw)).abs() < 1e-6);
            let ([ox, oy, _], oyaw) = s.pose(Team::Orange);
            assert_eq!((ox, oy), (-x, -y));
            assert!((oyaw - yaw - std::f32::consts::PI).abs() < 1e-6);
        }
        assert_eq!(Spawn::DiagonalRight.yaw_deg(Team::Blue), 45.0);
    }
}
