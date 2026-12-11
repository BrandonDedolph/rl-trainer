//! SimPlugin: owns the RocketSim arena and steps it at a fixed 120 Hz, and
//! records every tick (`attempts`).

pub mod attempts;

use std::time::Duration;

use bevy::prelude::*;
use rocketsim_rs::{
    cxx::UniquePtr,
    sim::{Arena, BallState, CarConfig, CarControls, CarState, Team},
};

use rl_trainer::{
    input::{TickInput, rl_dodge_controls},
    record::{self, End, Frame, RawPad, Start},
};

use crate::{
    Settings,
    pacing::Pacing,
    pad::Pads,
    view::{AppMode, ViewSet, ViewState},
};
use attempts::Attempts;

pub const TICK_RATE: f64 = 120.0;
/// A car moves at most ~20 uu per tick (2300 uu/s); a jump bigger than this is a reset.
const TELEPORT_UU: f32 = 500.0;
const MESH_DIR: &str = "collision_meshes";
pub const CAR_BODY: &str = "Octane";

pub struct SimPlugin;

impl Plugin for SimPlugin {
    fn build(&self, app: &mut App) {
        let has_meshes = std::fs::read_dir(format!("{MESH_DIR}/soccar")).is_ok_and(|mut d| d.next().is_some());
        assert!(has_meshes, "no collision meshes in ./{MESH_DIR}/soccar (see docs/BRIEF.md §5)");
        rocketsim_rs::init(Some(MESH_DIR), true);

        let settings = app.world().resource::<Settings>();
        let mut sim = Sim::new(settings.dodge_deadzone);
        let mut attempts = Attempts::new(sim.car_info(), settings.input_settings.clone());
        attempts.begin(Start::Kickoff, sim.pads(), sim.start_frame());
        app.insert_resource(Time::<Fixed>::from_hz(TICK_RATE))
            .insert_resource(sim)
            .insert_resource(attempts)
            .add_systems(FixedUpdate, step.run_if(in_state(AppMode::Live)))
            .add_systems(Update, publish_view.in_set(ViewSet).run_if(in_state(AppMode::Live)));
    }
}

/// Car and ball state after one tick.
#[derive(Clone, Copy, Default)]
pub struct Snapshot {
    pub car: CarState,
    pub ball: BallState,
}

impl From<&Frame> for Snapshot {
    fn from(f: &Frame) -> Self {
        Self { car: (&f.car).into(), ball: (&f.ball).into() }
    }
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
    car_config: CarConfig,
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
            prev: Snapshot::default(),
            curr: Snapshot::default(),
            controls: CarControls::default(),
            teleports: 0,
            reset_was_down: false,
            dodge_deadzone,
            car_config: car_cfg,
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
        self.settle();
        // No interpolation across a teleport.
        self.curr = self.snapshot();
        self.prev = self.curr;
        self.teleports += 1;
    }

    /// After a reset: snap the state to one a recording reproduces exactly
    /// (`record::resim::snap`), and restart the arena tick count at 0, as in
    /// the fresh arena an attempt is re-simulated in (RocketSim's ball-hit
    /// bookkeeping stores arena ticks; a reset clears the car's hit record,
    /// so this changes nothing else). The car's hidden last-tick wheel
    /// contact (RLCAL patch #8) needs nothing: the reset's `SetState` sets it
    /// from the spawn state.
    fn settle(&mut self) {
        rl_trainer::record::resim::snap(self.arena.pin_mut(), self.car_id);
        self.arena.pin_mut().reset_tick_count();
    }

    pub fn car_info(&self) -> record::CarInfo {
        record::CarInfo::new(CAR_BODY, &self.car_config)
    }

    pub fn pads(&self) -> Vec<record::Pad> {
        record::resim::pads(&self.arena)
    }

    /// The current state as an attempt's first frame.
    pub fn start_frame(&mut self) -> Frame {
        self.frame(CarControls::default(), &TickInput::default(), RawPad::default())
    }

    fn frame(&mut self, controls: CarControls, input: &TickInput, raw: RawPad) -> Frame {
        Frame {
            tick: 0,
            arena_tick: self.arena.get_tick_count(),
            controls: controls.into(),
            input: input.into(),
            raw,
            car: (&self.curr.car).into(),
            ball: (&self.curr.ball).into(),
        }
    }

    /// One tick. Returns its frame, and whether a goal reset the arena.
    fn tick(&mut self, input: TickInput, raw: RawPad) -> (Frame, bool) {
        let car = &self.curr.car;
        let controls =
            rl_dodge_controls(&input, self.controls.jump, car.is_on_ground, car.is_flipping, self.dodge_deadzone);
        self.controls = controls;
        self.arena.pin_mut().set_car_controls(self.car_id, controls).expect("car exists");
        self.arena.pin_mut().step(1);
        self.tick += 1;
        self.prev = self.curr;
        self.curr = self.snapshot();
        // A goal resets the arena to a kickoff inside `step`: no interpolation across it.
        let (p0, p1) = (self.prev.car.pos, self.curr.car.pos);
        let teleported = (p1.x - p0.x).hypot(p1.y - p0.y).hypot(p1.z - p0.z) > TELEPORT_UU;
        if teleported {
            self.settle();
            // The settled state starts the next attempt.
            self.curr = self.snapshot();
            self.prev = self.curr;
            self.teleports += 1;
        }
        (self.frame(controls, &input, raw), teleported)
    }
}

/// One sim tick. The pad is read here, once per tick (brief §7), right
/// before the tick uses it.
#[allow(clippy::too_many_arguments)]
fn step(
    mut sim: ResMut<Sim>,
    mut attempts: ResMut<Attempts>,
    settings: Res<Settings>,
    mut pads: ResMut<Pads>,
    real: Res<Time<Real>>,
    virt: Res<Time<Virtual>>,
    fixed: Res<Time<Fixed>>,
    mut pacing: ResMut<Pacing>,
) {
    // This tick was due when the fixed clock passed its end; the frame's
    // clock (`virt`) is ahead of that by the remaining overstep.
    let since_frame = real.last_update().map_or(Duration::ZERO, |t| t.elapsed());
    pacing.on_tick(virt.elapsed().saturating_sub(fixed.elapsed()) + since_frame);

    // The freshest input: everything gilrs has up to now.
    pads.poll();
    for t in pads.take_presses() {
        pacing.on_press(t, sim.tick + 1);
    }
    let (input, raw) = match pads.active() {
        Some(pad) => {
            let reset_down = settings.input.reset.pressed(&pad);
            if reset_down && !sim.reset_was_down {
                attempts.end(End::Reset);
                sim.reset_kickoff();
                let (pads, first) = (sim.pads(), sim.start_frame());
                attempts.begin(Start::Kickoff, pads, first);
            }
            sim.reset_was_down = reset_down;
            (settings.input.read(&pad), settings.input.raw(&pad))
        }
        None => (TickInput::default(), RawPad::default()),
    };
    let (frame, goal) = sim.tick(input, raw);
    if goal {
        attempts.end(End::Goal);
        let pads = sim.pads();
        attempts.begin(Start::GoalReset, pads, frame);
    } else {
        attempts.push(frame);
    }
}

/// Live: show the sim, between its last two ticks.
fn publish_view(
    sim: Res<Sim>,
    settings: Res<Settings>,
    fixed: Res<Time<Fixed>>,
    time: Res<Time>,
    mut view: ResMut<ViewState>,
    mut seen: Local<Option<u64>>,
) {
    if *seen != Some(sim.teleports) {
        *seen = Some(sim.teleports);
        view.cut(Vec::new());
    }
    view.prev = sim.prev;
    view.curr = sim.curr;
    view.ghost = None;
    // How far we are between the last two ticks; or the newest tick as is
    // ([display] interpolate = false).
    view.alpha = if settings.display.interpolate { fixed.overstep_fraction() } else { 1.0 };
    view.dt = time.delta_secs();
}
