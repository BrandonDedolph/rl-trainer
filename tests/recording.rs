//! M2 recordings against the real simulation: a scripted attempt through the
//! app's input rules, saved and loaded, re-simulated from its first frame and
//! its inputs, and its markers. Needs the user's collision meshes (never
//! committed, brief §5); skips without them.

use rl_trainer::{
    config::Config,
    input::InputMap,
    record::{
        CarInfo, Header, InputSettings, Kind, Recording,
        events::{self, Event},
        End, Frame, Start,
        recorder::Recorder,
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

/// Why the app settles after a reset (`resim::settle_after_reset`): RocketSim
/// carries last tick's wheel contact across `reset_to_random_kickoff` and
/// `set_car` (RLCAL patch #8's gate, not in CarState). Reset an airborne car
/// without settling and its first tick differs from a fresh arena's.
#[test]
fn hidden_wheel_contact_needs_the_settle() {
    if !meshes() {
        return;
    }
    let (_, header) = setup();
    let record = |settle: bool| {
        let mut arena = Arena::default_standard();
        let id = arena.pin_mut().add_car(Team::Blue, &header.car.config());
        arena.pin_mut().reset_to_random_kickoff(Some(0));
        // Jump and still be in the air.
        arena.pin_mut().set_car_controls(id, CarControls { jump: true, ..Default::default() }).unwrap();
        arena.pin_mut().step(20);
        assert!(!arena.pin_mut().get_car(id).is_on_ground);
        arena.pin_mut().reset_to_random_kickoff(Some(0));
        if settle {
            resim::settle_after_reset(arena.pin_mut(), id);
        } else {
            arena.pin_mut().reset_tick_count();
        }
        let mut rec = Recorder::new(header.clone(), 100);
        let c = CarControls { throttle: 1.0, ..Default::default() };
        let first = resim::capture(arena.pin_mut(), id, CarControls::default(), Default::default(), Default::default());
        rec.begin_attempt(Start::Kickoff, resim::pads(&arena), first);
        for _ in 0..40 {
            arena.pin_mut().set_car_controls(id, c).unwrap();
            arena.pin_mut().step(1);
            rec.push(resim::capture(arena.pin_mut(), id, c, Default::default(), Default::default()));
        }
        rec.current_attempt(End::Open).unwrap()
    };
    // With #8's amendment `set_car`/kickoff resets set the gate themselves.
    let raw = record(false);
    assert_eq!(first_divergence(&raw.frames, &resimulate(&raw)), None);
    let settled = record(true);
    assert_eq!(first_divergence(&settled.frames, &resimulate(&settled)), None);
    // Settling changes nothing visible: same start state.
    let f0: &Frame = &settled.frames[0];
    assert_eq!(f0.car, raw.frames[0].car);
    assert_eq!(f0.ball, raw.frames[0].ball);
}
