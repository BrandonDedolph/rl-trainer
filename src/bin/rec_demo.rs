//! Recordings from the command line:
//!
//! - `rec_demo [seed]` writes a scripted demo attempt (a kickoff
//!   speedflip-ish run through the app's input rules) to data/recordings/,
//!   for trying the replay without a controller;
//! - `rec_demo --check <file>...` prints each recording's header, markers
//!   and whether re-simulating it from its first frame reproduces it.
//!
//! Then: `cargo run --release -- --replay <file>`.

use std::path::Path;

use rl_trainer::{
    config::Config,
    input::InputMap,
    record::{
        CarInfo, Header, InputSettings, Kind, Recording, events,
        resim::{first_divergence, resimulate},
        script::{kickoff_attempt, speedflip_script},
    },
};
use rocketsim_rs::sim::CarConfig;

fn report(rec: &Recording) {
    let h = &rec.header;
    println!(
        "{:?} {:?}->{:?}, {} ticks ({:.2} s), {} v{} git {}, car {} dodge dz {}",
        h.kind,
        h.start,
        h.end,
        rec.ticks(),
        rec.duration_s(),
        h.game_mode,
        h.format_version,
        if h.git_commit.is_empty() { "?" } else { &h.git_commit },
        h.car.body,
        h.car.dodge_deadzone
    );
    for m in events::detect(&rec.frames) {
        println!("  tick {:4}  {:?}", m.frame, m.event);
    }
    match first_divergence(&rec.frames, &resimulate(rec)) {
        None => println!("  re-simulation: exact ({} ticks)", rec.ticks()),
        Some(t) => println!("  re-simulation: diverges at tick {t}"),
    }
}

fn main() {
    rocketsim_rs::init(Some("collision_meshes"), true);
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--check") {
        for path in &args[1..] {
            println!("{path}");
            match Recording::load(Path::new(path)) {
                Ok(rec) => report(&rec),
                Err(e) => println!("  {e}"),
            }
        }
        return;
    }

    let seed: u32 = args.first().map_or(0, |s| s.parse().expect("seed: a number"));
    let cfg = Config::load("config/controls.toml").unwrap_or_else(|e| panic!("{e}"));
    let map = InputMap::from_config(&cfg).unwrap_or_else(|e| panic!("{e}"));
    let mut car = *CarConfig::octane();
    car.dodge_deadzone = cfg.controls.dodge_deadzone;
    let header = Header::new(Kind::Scripted, CarInfo::new("Octane", &car), InputSettings::from_config(&cfg));

    let rec = kickoff_attempt(&map, header, seed, 300, 480, speedflip_script);
    report(&rec);
    let path = rec.default_path(seed);
    rec.save(&path).unwrap_or_else(|e| panic!("{e}"));
    println!("{}", path.display());
}
