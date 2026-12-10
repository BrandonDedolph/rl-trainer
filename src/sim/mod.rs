//! SimPlugin: owns the RocketSim arena and steps it at a fixed 120 Hz.

use bevy::prelude::*;
use rocketsim_rs::{
    cxx::UniquePtr,
    sim::{Arena, BallState, CarConfig, CarControls, CarState, Team},
};

use rl_trainer::input::{TickInput, rl_dodge_controls};

use crate::{
    Settings,
    pad::{self, BevyPad},
};

pub const TICK_RATE: f64 = 120.0;
/// A car moves at most ~20 uu per tick (2300 uu/s); a jump bigger than this is a reset.
const TELEPORT_UU: f32 = 500.0;
const MESH_DIR: &str = "collision_meshes";

pub struct SimPlugin;

impl Plugin for SimPlugin {
    fn build(&self, app: &mut App) {
        let has_meshes = std::fs::read_dir(format!("{MESH_DIR}/soccar")).is_ok_and(|mut d| d.next().is_some());
        assert!(has_meshes, "no collision meshes in ./{MESH_DIR}/soccar (see docs/BRIEF.md §5)");
        rocketsim_rs::init(Some(MESH_DIR), true);

        let dodge_deadzone = app.world().resource::<Settings>().dodge_deadzone;
        app.insert_resource(Time::<Fixed>::from_hz(TICK_RATE))
            .insert_resource(Sim::new(dodge_deadzone))
            .add_systems(FixedUpdate, step);
    }
}

/// Car and ball state after one tick.
#[derive(Clone, Copy)]
pub struct Snapshot {
    pub car: CarState,
    pub ball: BallState,
}

/// The arena plus the last two states, so rendering can interpolate between ticks.
#[derive(Resource)]
pub struct Sim {
    arena: UniquePtr<Arena>,
    pub car_id: u32,
    pub tick: u64,
    pub prev: Snapshot,
    pub curr: Snapshot,
    /// Controls applied on the last tick (for the debug panel).
    pub controls: CarControls,
    /// Bumped whenever the car is teleported (kickoff reset, goal reset), so
    /// the camera can start over instead of smoothing across the jump.
    pub teleports: u64,
    reset_was_down: bool,
    dodge_deadzone: f32,
}

// SAFETY: rocketsim-rs marks Arena `Send` but not `Sync`. Every Arena method
// takes `Pin<&mut Arena>`, and `arena` is private, so the only way to touch it
// is through `&mut Sim`. A shared `&Sim` (what `Sync` permits across threads)
// can only read the plain-data snapshots, never the arena.
unsafe impl Sync for Sim {}

impl Sim {
    fn new(dodge_deadzone: f32) -> Self {
        let mut arena = Arena::default_standard();
        let mut car_cfg = *CarConfig::octane();
        car_cfg.dodge_deadzone = dodge_deadzone;
        let car_id = arena.pin_mut().add_car(Team::Blue, &car_cfg);
        arena.pin_mut().set_goal_scored_callback(|arena, _, _| arena.reset_to_random_kickoff(None), 0);

        let mut sim = Self {
            arena,
            car_id,
            tick: 0,
            prev: Snapshot { car: CarState::default(), ball: BallState::default() },
            curr: Snapshot { car: CarState::default(), ball: BallState::default() },
            controls: CarControls::default(),
            teleports: 0,
            reset_was_down: false,
            dodge_deadzone,
        };
        sim.reset_kickoff();
        sim
    }

    fn snapshot(&mut self) -> Snapshot {
        Snapshot {
            car: self.arena.pin_mut().get_car(self.car_id),
            ball: self.arena.pin_mut().get_ball(),
        }
    }

    pub fn reset_kickoff(&mut self) {
        self.arena.pin_mut().reset_to_random_kickoff(None);
        // No interpolation across a teleport.
        self.curr = self.snapshot();
        self.prev = self.curr;
        self.teleports += 1;
    }

    fn tick(&mut self, input: TickInput) {
        let on_ground = self.curr.car.is_on_ground;
        let controls = rl_dodge_controls(&input, self.controls.jump, on_ground, self.dodge_deadzone);
        self.controls = controls;
        self.arena.pin_mut().set_car_controls(self.car_id, controls).expect("car exists");
        self.arena.pin_mut().step(1);
        self.tick += 1;
        self.prev = self.curr;
        self.curr = self.snapshot();
        // A goal resets the arena to a kickoff inside `step`: no interpolation across it.
        let (p0, p1) = (self.prev.car.pos, self.curr.car.pos);
        if (p1.x - p0.x).hypot(p1.y - p0.y).hypot(p1.z - p0.z) > TELEPORT_UU {
            self.prev = self.curr;
            self.teleports += 1;
        }
    }
}

/// One sim tick. The pad is read here, once per tick (brief §7).
fn step(mut sim: ResMut<Sim>, settings: Res<Settings>, pads: Query<(&Gamepad, Option<&Name>)>) {
    let controls = match pad::active(&pads) {
        Some(gp) => {
            let pad = BevyPad(gp);
            let reset_down = settings.input.reset.pressed(&pad);
            if reset_down && !sim.reset_was_down {
                sim.reset_kickoff();
            }
            sim.reset_was_down = reset_down;
            settings.input.read(&pad)
        }
        None => TickInput::default(),
    };
    sim.tick(controls);
}
