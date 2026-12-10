//! Replay RLCal camera recordings (`<test>.csv`) through the Rust camera model
//! (`rl_trainer::camera_model`) and report how far it is from the game's
//! camera, like `calibration/camref.py` does for the Python reference.
//!
//! The chassis bounce the camera adds (`CarSample::chassis`) comes from:
//! - default: the recorded bone rotation;
//! - `--trainer`: zero (no chassis bounce at all);
//! - `--spring`: `rl_trainer::chassis_spring`, driven by the recorded car
//!   motion, as the trainer does.
//!
//! `cargo run --release --bin camcmp -- <run dir or test.csv>... [--trainer | --spring]`

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use bevy::math::Vec3;
use rl_trainer::camera_model::{Camera, CarSample, Rot, Settings};
use rl_trainer::chassis_spring::ChassisSpring;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Chassis {
    Recorded,
    Zero,
    Spring,
}

struct Recording {
    name: String,
    meta: HashMap<String, String>,
    rows: Vec<HashMap<String, String>>,
}

fn load(path: &Path) -> Recording {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut meta = HashMap::new();
    for l in text.lines().filter(|l| l.starts_with('#')) {
        for tok in l[1..].split_whitespace() {
            if let Some((k, v)) = tok.split_once('=') {
                meta.insert(k.to_owned(), v.to_owned());
            }
        }
    }
    let mut lines = text.lines().filter(|l| !l.starts_with('#'));
    let header: Vec<&str> = lines.next().unwrap_or_default().split(',').collect();
    let rows = lines
        .filter(|l| !l.is_empty())
        .map(|l| header.iter().zip(l.split(',')).map(|(h, v)| ((*h).to_owned(), v.to_owned())).collect())
        .collect();
    let name = path.file_stem().unwrap().to_string_lossy().into_owned();
    Recording { name, meta, rows }
}

fn f(r: &HashMap<String, String>, k: &str) -> f32 {
    r.get(k).and_then(|v| v.parse().ok()).unwrap_or(f32::NAN)
}

fn i(r: &HashMap<String, String>, k: &str) -> i32 {
    f(r, k) as i32
}

fn v3(r: &HashMap<String, String>, a: &str, b: &str, c: &str) -> Vec3 {
    Vec3::new(f(r, a), f(r, b), f(r, c))
}

struct Errors {
    pos: Vec<f32>,
    dir: Vec<f32>,
    roll: Vec<f32>,
    fov: Vec<f32>,
}

fn replay(rec: &Recording, chassis_mode: Chassis) -> Option<Errors> {
    let m = |k: &str| rec.meta.get(k).and_then(|v| v.parse::<f32>().ok());
    let s = Settings {
        fov: m("fov")?,
        height: m("height")?,
        pitch: m("pitch")?,
        distance: m("distance")?,
        stiffness: m("stiffness")?,
        swivel_speed: m("swivel_speed")?,
        transition_speed: m("transition_speed")?,
    };
    let aspect = rec.meta.get("screen").and_then(|v| {
        let (w, h) = v.split_once('x')?;
        Some(w.parse::<f32>().ok()? / h.parse::<f32>().ok()?)
    });
    let full = rec.rows.first()?.contains_key("gn_x");
    if !full {
        return None; // recorded before the camera's own inputs were logged
    }
    let mut cam = Camera::new(s, aspect);
    let mut e = Errors { pos: vec![], dir: vec![], roll: vec![], fov: vec![] };
    let mut prev_wall: Option<f32> = None;
    let mut spring = ChassisSpring::new();
    for (n, r) in rec.rows.iter().enumerate() {
        let rot = Rot::new(i(r, "car_pitch"), i(r, "car_yaw"), i(r, "car_roll"));
        let on_ground = f(r, "on_ground") > 0.0 && f(r, "jump_active") == 0.0;
        // The trainer has the ground normal (RocketSim patch #2).
        let ground_normal = v3(r, "gn_x", "gn_y", "gn_z");
        let loc = v3(r, "car_x", "car_y", "car_z");
        let vel = v3(r, "car_vx", "car_vy", "car_vz");
        let ball = v3(r, "ball_x", "ball_y", "ball_z");
        let ballcam = r.get("cam_state").is_some_and(|s| s.starts_with("CameraState_BallCam"));
        // The camera's DeltaTime when logged; otherwise the 144 fps frame cap
        // unless the wall clock shows a dropped frame.
        let wall = f(r, "wall_s");
        let dt = match f(r, "dt") {
            d if d.is_finite() => d,
            _ => match prev_wall {
                Some(p) if wall - p >= 1.5 / 144.0 => wall - p,
                _ => 1.0 / 144.0,
            },
        };
        prev_wall = Some(wall);
        let chassis = match chassis_mode {
            Chassis::Recorded => Rot::new(i(r, "chassis_pitch"), i(r, "chassis_yaw"), i(r, "chassis_roll")),
            Chassis::Zero => Rot::default(),
            Chassis::Spring => spring.update(loc, rot, vel, dt),
        };
        let car = CarSample { loc, rot, vel, on_ground, ground_normal, supersonic: f(r, "supersonic") > 0.0, chassis };
        if n == 0 {
            cam.set_ballcam(ballcam, &car);
            for _ in 0..600 {
                // The run starts after the car sat pinned: settle.
                cam.update(&car, ball, 1.0 / 144.0);
            }
        }
        cam.set_ballcam(ballcam, &car);
        let pov = cam.update(&car, ball, dt);
        if r.get("running").map(String::as_str) != Some("1") {
            continue;
        }
        let rec_rot = Rot::new(i(r, "cam_pitch"), i(r, "cam_yaw"), i(r, "cam_roll"));
        e.pos.push((pov.loc - v3(r, "cam_x", "cam_y", "cam_z")).length());
        e.dir.push(pov.rot.forward().dot(rec_rot.forward()).clamp(-1.0, 1.0).acos().to_degrees());
        let droll = ((pov.rot.roll - rec_rot.roll) & 0xFFFF) as i16;
        e.roll.push(f32::from(droll).abs() * 360.0 / 65536.0);
        e.fov.push((pov.fov - f(r, "cam_fov")).abs());
    }
    (!e.pos.is_empty()).then_some(e)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let chassis = if args.iter().any(|a| a == "--trainer") {
        Chassis::Zero
    } else if args.iter().any(|a| a == "--spring") {
        Chassis::Spring
    } else {
        Chassis::Recorded
    };
    let mut files: Vec<PathBuf> = Vec::new();
    for a in args.iter().filter(|a| !a.starts_with("--")) {
        let p = PathBuf::from(a);
        if p.is_dir() {
            let mut v: Vec<PathBuf> = std::fs::read_dir(&p)
                .unwrap()
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| {
                    let s = p.to_string_lossy();
                    s.ends_with(".csv") && !s.ends_with(".phys.csv")
                })
                .collect();
            v.sort();
            files.extend(v);
        } else {
            files.push(p);
        }
    }
    if files.is_empty() {
        eprintln!("usage: camcmp <run dir | test.csv>... [--trainer | --spring]");
        std::process::exit(2);
    }
    println!("{:34} {:>8} {:>7} {:>7}  {:>8} {:>6}  {:>8}  {:>7}", "test", "pos mean", "p95", "max", "dir mean", "max", "roll max", "fov max");
    let mut all = Vec::new();
    for path in files {
        let rec = load(&path);
        let Some(mut e) = replay(&rec, chassis) else { continue };
        let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
        let max = |v: &[f32]| v.iter().copied().fold(0.0, f32::max);
        all.extend_from_slice(&e.pos);
        e.pos.sort_by(f32::total_cmp);
        let p95 = e.pos[(e.pos.len() as f32 * 0.95) as usize];
        println!(
            "{:34} {:8.2} {:7.2} {:7.2}  {:8.3} {:6.2}  {:8.2}  {:7.3}",
            rec.name,
            mean(&e.pos),
            p95,
            max(&e.pos),
            mean(&e.dir),
            max(&e.dir),
            max(&e.roll),
            max(&e.fov)
        );
    }
    if !all.is_empty() {
        all.sort_by(f32::total_cmp);
        println!(
            "all: {} frames, pos mean {:.2} median {:.2} p95 {:.2} max {:.2}",
            all.len(),
            all.iter().sum::<f32>() / all.len() as f32,
            all[all.len() / 2],
            all[(all.len() as f32 * 0.95) as usize],
            all[all.len() - 1]
        );
    }
}
