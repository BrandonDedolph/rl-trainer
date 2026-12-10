//! M2 recordings against the real simulation: a scripted attempt through the
//! app's input rules, saved and loaded, re-simulated from its first frame and
//! its inputs (also after resets and from mid-recording), and its markers. Needs the user's collision meshes (never
//! committed, brief §5); skips without them.

use rl_trainer::{
    config::Config,
    input::InputMap,
    record::{
        CarInfo, Frame, Header, InputSettings, Kind, Pad, Recording, Start,
        events::{self, Event},
        resim::{self, first_divergence, resimulate},
        script::{kickoff_attempt, speedflip_script},
    },
};
use rocketsim_rs::sim::{Arena, CarConfig, CarControls, Team};

fn meshes() -> bool {
    let ok = std::fs::read_dir("collision_meshes/soccar").is_ok_and(|mut d| d.next().is_some());
    if ok {
        rocketsim_rs::init(Some("collision_meshes"), true);
    } else {
        eprintln!("skipping: no collision meshes");
    }
    ok
}

fn setup() -> (InputMap, Header) {
    let cfg = Config::load("config/controls.toml").unwrap();
    let map = InputMap::from_config(&cfg).unwrap();
    let mut car = *CarConfig::octane();
    car.dodge_deadzone = cfg.controls.dodge_deadzone;
    let header = Header::new(Kind::Scripted, CarInfo::new("Octane", &car), InputSettings::from_config(&cfg));
    (map, header)
}

fn speedflip(seed: u32, history: u32) -> Recording {
    let (map, header) = setup();
    kickoff_attempt(&map, header, seed, history, 420, speedflip_script)
}

/// Re-simulating from frame 0 and the recorded controls gives back every
/// recorded state exactly, even though the recording arena had a past
/// (driving, jumping) before the reset and the re-simulation arena is new.
#[test]
fn resimulation_reproduces_every_state_exactly() {
    if !meshes() {
        return;
    }
    // Histories that end with the car on the ground and in the air (it jumps
    // every 90 ticks for 10 ticks).
    let mut touches = 0;
    for (seed, history) in [(0, 0), (3, 500), (7, 1234), (0, 300), (2, 275), (5, 95)] {
        let rec = speedflip(seed, history);
        assert_eq!(rec.frames.len(), 421);
        touches += events::detect(&rec.frames).iter().filter(|m| m.event == Event::Touch).count();
        let again = resimulate(&rec);
        assert_eq!(first_divergence(&rec.frames, &again), None, "seed {seed}, history {history}");
        // Through a file round trip too.
        let loaded = Recording::from_bytes(&rec.to_bytes().unwrap()).unwrap();
        assert_eq!(loaded, rec);
        assert_eq!(first_divergence(&loaded.frames, &resimulate(&loaded)), None);
    }
    // The runs include ball touches, the contact-heavy part.
    assert!(touches >= 3, "{touches}");
}

/// A changed input changes the outcome: the check can fail.
#[test]
fn resimulation_notices_a_changed_input() {
    if !meshes() {
        return;
    }
    let mut rec = speedflip(0, 0);
    rec.frames[100].controls.steer = 0.5;
    let again = resimulate(&rec);
    assert_eq!(first_divergence(&rec.frames, &again), Some(100));
}

#[test]
fn speedflip_markers() {
    if !meshes() {
        return;
    }
    let rec = speedflip(0, 300);
    let markers = events::detect(&rec.frames);
    let kinds: Vec<&str> = markers.iter().map(|m| m.event.short()).collect();
    assert_eq!(&kinds[..3], ["J", "D", "C"], "{markers:?}");
    assert!(kinds.contains(&"T"), "no ball touch: {markers:?}");
    // Jump on the first jump tick, dodge on the first jump press in the air,
    // cancel on the first stick-back tick.
    assert_eq!(markers[0].frame, 20);
    assert_eq!(markers[1].frame, 30);
    assert_eq!(markers[2].frame, 36);
    assert_eq!(markers[2].event, Event::Cancel { ticks_after_dodge: 6, pitch: 1.0 });
    let Event::Dodge { forward, right } = markers[1].event else { panic!() };
    // Stick (x -0.6, y 1.0) after the 0.05 deadzone, quantized: about 30 degrees left of forward.
    let angle = right.atan2(forward).to_degrees();
    assert!((angle + 30.0).abs() < 1.0, "{angle}");
}

/// The app's arena and tick (`sim::Sim`): after a reset, `resim::snap` and
/// the arena tick count restarted. Keeps the pads after every tick so any
/// frame can start a re-simulation.
struct Live {
    arena: rocketsim_rs::cxx::UniquePtr<Arena>,
    id: u32,
    header: Header,
    frames: Vec<Frame>,
    pads: Vec<Vec<Pad>>,
    snap: bool,
}

impl Live {
    fn new(header: &Header) -> Self {
        let mut arena = Arena::default_standard();
        let id = arena.pin_mut().add_car(Team::Blue, &header.car.config());
        arena.pin_mut().set_goal_scored_callback(|arena, _, _| arena.reset_to_random_kickoff(None), 0);
        Self { arena, id, header: header.clone(), frames: Vec::new(), pads: Vec::new(), snap: true }
    }

    fn car(&mut self) -> rocketsim_rs::sim::CarState {
        self.arena.pin_mut().get_car(self.id)
    }

    /// The app's reset button (`sim::Sim::reset_kickoff`), repeated until
    /// the car spawns at `x` (RocketSim's seeded kickoffs never pick the
    /// diagonal spots, so this uses unseeded ones, as the app does).
    fn reset_to(&mut self, x: f32) {
        for _ in 0..1000 {
            self.arena.pin_mut().reset_to_random_kickoff(None);
            if self.car().pos.x == x {
                self.settle();
                return;
            }
        }
        panic!("no kickoff at x {x}");
    }

    fn settle(&mut self) {
        if self.snap {
            resim::snap(self.arena.pin_mut(), self.id);
        }
        self.arena.pin_mut().reset_tick_count();
    }

    /// Start an attempt here (after a reset).
    fn begin(&mut self) {
        self.frames.clear();
        self.pads.clear();
        self.push(CarControls::default());
    }

    fn push(&mut self, c: CarControls) {
        let mut f = resim::capture(self.arena.pin_mut(), self.id, c, Default::default(), Default::default());
        f.tick = self.frames.len() as u32;
        self.frames.push(f);
        self.pads.push(resim::pads(&self.arena));
    }

    /// One tick; true if a goal reset the arena (the app then starts a new
    /// attempt from this tick's frame).
    fn tick(&mut self, c: CarControls) -> bool {
        let before = self.car().pos;
        self.arena.pin_mut().set_car_controls(self.id, c).unwrap();
        self.arena.pin_mut().step(1);
        let after = self.car().pos;
        let reset = (after.x - before.x).hypot(after.y - before.y).hypot(after.z - before.z) > 100.0;
        if reset {
            self.settle();
        }
        reset
    }

    /// Drive at the ball (throttle, boost, a jump now and then while far
    /// from it), recording.
    fn drive(&mut self, ticks: u32) {
        for t in 0..ticks {
            let (car, ball) = (self.car(), self.arena.pin_mut().get_ball());
            let to_ball = [ball.pos.x - car.pos.x, ball.pos.y - car.pos.y];
            let far = to_ball[0].hypot(to_ball[1]) > 1000.0;
            let (f, r) = (car.rot_mat.forward, car.rot_mat.right);
            let ahead = to_ball[0] * f.x + to_ball[1] * f.y;
            let side = to_ball[0] * r.x + to_ball[1] * r.y;
            let c = CarControls {
                throttle: 1.0,
                steer: (2.0 * side.atan2(ahead)).clamp(-1.0, 1.0),
                boost: t % 60 < 45,
                jump: far && t % 120 >= 110,
                ..Default::default()
            };
            assert!(!self.tick(c), "unexpected goal");
            self.push(c);
        }
    }

    /// The recording from frame `k` on, with the pads as they were there.
    fn from(&self, k: usize) -> Recording {
        let mut frames = self.frames[k..].to_vec();
        for (i, f) in frames.iter_mut().enumerate() {
            f.tick = i as u32;
        }
        let start = if k == 0 { Start::Kickoff } else { Start::Mid };
        Recording { header: Header { pads: self.pads[k].clone(), start, ..self.header.clone() }, frames }
    }

    /// The worst car or ball velocity error (uu/s) over the first `ticks`
    /// ticks re-simulated from each `step`-th frame after the first, and how
    /// many of those frames were in the air and after a ball touch.
    fn mid_errors(&self, step: usize, ticks: usize, flag: Option<bool>) -> (f32, usize, usize) {
        let d = |x: [f32; 3], y: [f32; 3]| ((x[0] - y[0]).powi(2) + (x[1] - y[1]).powi(2) + (x[2] - y[2]).powi(2)).sqrt();
        let (mut worst, mut air, mut touch) = (0f32, 0, 0);
        for k in (1..self.frames.len() - ticks).step_by(step) {
            let mut rec = self.from(k);
            rec.frames.truncate(ticks + 1);
            if let Some(f) = flag {
                rec.frames[0].car.wheels_have_world_contact = f;
            }
            for (a, b) in rec.frames.iter().zip(&resimulate(&rec)) {
                worst = worst.max(d(a.car.vel, b.car.vel)).max(d(a.ball.vel, b.ball.vel));
            }
            air += usize::from(!rec.frames[0].car.is_on_ground);
            touch += usize::from(rec.frames[0].car.ball_hit.is_valid);
        }
        (worst, air, touch)
    }
}

/// Exact re-simulation after resets, with no settle tick: RocketSim's
/// `set_car` (and so a kickoff or goal reset) sets RLCAL patch #8's hidden
/// last-tick wheel contact from the state (vendor/PATCHES.md, #8
/// amendment), and `resim::snap` makes the first frame a state `set_car`
/// reproduces. For every kickoff spot: a kickoff reset of a car in the air,
/// then a goal reset (random kickoff, as in the app) with the car in the
/// air; each attempt drives into the ball, jumps and lands.
///
/// From a frame in the middle of an attempt, re-simulation matches to float
/// rounding only (`resim::resimulate`): within 1e-3 uu/s over 10 ticks;
/// without `wheels_have_world_contact` it was the sticky force, 2.7 uu/s.
#[test]
fn resimulation_is_exact_after_resets() {
    if !meshes() {
        return;
    }
    let (_, header) = setup();
    let jump = CarControls { jump: true, throttle: 1.0, ..Default::default() };
    // Every kickoff spot, by x.
    for (round, x) in [-2048.0, 2048.0, -256.0, 256.0, 0.0].into_iter().enumerate() {
        let mut live = Live::new(&header);
        // Some history, then a kickoff reset while airborne.
        live.reset_to(x);
        for _ in 0..200 {
            live.tick(CarControls { throttle: 1.0, boost: true, ..Default::default() });
        }
        for _ in 0..15 {
            live.tick(jump);
        }
        assert!(!live.car().is_on_ground);
        live.reset_to(x);
        live.begin();
        live.drive(480);
        let rec = live.from(0);
        assert_eq!(first_divergence(&rec.frames, &resimulate(&rec)), None, "after a kickoff reset (x {x})");
        let step = if round == 0 { 5 } else { 40 };
        let (worst, air, touch) = live.mid_errors(step, 10, None);
        assert!(worst < 1e-3, "from mid-recording after a kickoff reset: {worst} uu/s");
        assert!(air >= 1 && touch >= 1, "air {air}, touch {touch}");

        // A goal reset while airborne: the ball put in front of the goal,
        // the car jumping when it goes in. The app starts the attempt from
        // the goal tick's frame.
        let ball = rocketsim_rs::sim::BallState {
            pos: rocketsim_rs::math::Vec3::new(0.0, 5000.0, 300.0),
            vel: rocketsim_rs::math::Vec3::new(0.0, 1500.0, 0.0),
            ..Default::default()
        };
        live.arena.pin_mut().set_ball(ball);
        let mut goal = false;
        for _ in 0..60 {
            if live.tick(jump) {
                goal = true;
                break;
            }
        }
        assert!(goal, "no goal");
        live.begin();
        live.drive(480);
        let rec = live.from(0);
        assert_eq!(first_divergence(&rec.frames, &resimulate(&rec)), None, "after a goal reset (x {x})");
        let (worst, air, touch) = live.mid_errors(step, 10, None);
        assert!(worst < 1e-3, "from mid-recording after a goal reset: {worst} uu/s");
        assert!(air >= 1 && touch >= 1, "air {air}, touch {touch}");
    }
}

/// The check can fail. Without `resim::snap` after a diagonal kickoff (its
/// spawn doesn't survive the uu/metre round trip), the attempt diverges.
/// And `wheels_have_world_contact` is load-bearing: a car on its wheels put
/// back as if they had touched only the ball or a car gets no sticky force
/// on its first tick.
#[test]
fn resimulation_needs_the_snap_and_the_world_contact_flag() {
    if !meshes() {
        return;
    }
    let (_, header) = setup();
    let record = |snap: bool| {
        let mut live = Live::new(&header);
        live.snap = snap;
        live.reset_to(-2048.0);
        live.begin();
        live.drive(120);
        live
    };
    let raw = record(false);
    let rec = raw.from(0);
    assert!(first_divergence(&rec.frames, &resimulate(&rec)).is_some(), "no divergence without the snap");
    let live = record(true);
    let rec = live.from(0);
    assert_eq!(first_divergence(&rec.frames, &resimulate(&rec)), None);

    let (with, _, _) = live.mid_errors(3, 1, None);
    let (without, _, _) = live.mid_errors(3, 1, Some(false));
    assert!(with < 1e-3 && without > 2.0, "with the flag {with} uu/s, without {without}");
}
