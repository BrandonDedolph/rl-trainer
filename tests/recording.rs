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
        resim::{first_divergence, resimulate},
        script::{kickoff_attempt, speedflip_script},
    },
};
use rocketsim_rs::sim::CarConfig;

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
    for (seed, history) in [(0, 0), (3, 500), (7, 1234)] {
        let rec = speedflip(seed, history);
        assert_eq!(rec.frames.len(), 421);
        // The run includes a dodge and ball touches, the contact-heavy part.
        let markers = events::detect(&rec.frames);
        assert!(markers.iter().any(|m| m.event == Event::Touch), "seed {seed}: {markers:?}");
        let again = resimulate(&rec);
        assert_eq!(first_divergence(&rec.frames, &again), None, "seed {seed}, history {history}");
        // Through a file round trip too.
        let loaded = Recording::from_bytes(&rec.to_bytes().unwrap()).unwrap();
        assert_eq!(loaded, rec);
        assert_eq!(first_divergence(&loaded.frames, &resimulate(&loaded)), None);
    }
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
