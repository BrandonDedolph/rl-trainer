//! Run RLCal's scripted kickoff tests (`kickoff <spawn>` with `seg Nt ...`
//! segments, e.g. `speedflip_user_median`, `speedflip_opt_*`) in RocketSim
//! the way the plugin runs them in game, and compare the kickoff timings with
//! a game recording of the same test.
//!
//! The plugin gives the game the segment's stick values (after the deadzone,
//! before sensitivity) and, in `aim ball` segments, steer = clamp(heading
//! error x gain) from the car's state each tick. This does the same in
//! RocketSim, through physcmp's input path (quantization, sensitivity 1.35,
//! RL's dodge rules), so the two runs differ only by the physics. physcmp's
//! open loop can't do this: it replays the game's recorded steering, which no
//! longer aims at the ball once the sim's car is elsewhere.
//!
//! Ticks are steps from go: step 0 is the first tick with input (the game's
//! second phys.csv row; the first row is the state at go). The touch tick is
//! the step during which the car first touches the ball; landing is the
//! first step after takeoff that ends with 3+ wheels down; `approach` is the
//! speedflip lab's time to ball (car centre 200 uu from the resting ball,
//! fractional ticks).
//!
//! `cargo run --release --bin rlcal_kickoff -- [--tests tests.rlcal] [RUN_DIR] TEST...`

use std::path::{Path, PathBuf};

use rl_trainer::input::{DodgeInput, TickInput, quantize, rl_dodge_controls};
use rl_trainer::kickoff::{BALL_REST_Z, Spawn};
use rl_trainer::labs::speedflip::sim::{init_rocketsim, kickoff_arena, user_controls};
use rl_trainer::rlcal::Recording;
use rocketsim_rs::sim::CarControls;

const SENS: f32 = 1.35;
const DODGE_DEADZONE: f32 = 0.40;
const APPROACH_DIST: f32 = 200.0;

#[derive(Default, Clone)]
struct Seg {
    ticks: u32,
    throttle: f32,
    steer: f32,
    pitch: f32,
    yaw: f32,
    roll: f32,
    jump: bool,
    boost: bool,
    handbrake: bool,
    aim_gain: Option<f32>,
}

struct Test {
    spawn: Spawn,
    segs: Vec<Seg>,
}

fn parse(text: &str, name: &str) -> Result<Test, String> {
    let mut lines = text.lines().map(str::trim);
    lines
        .find(|l| l.split_whitespace().collect::<Vec<_>>() == ["test", name])
        .ok_or(format!("no test {name}"))?;
    let mut spawn = None;
    let mut segs = Vec::new();
    for l in lines {
        let w: Vec<&str> = l
            .split('#')
            .next()
            .unwrap_or("")
            .split_whitespace()
            .collect();
        match w.first().copied() {
            Some("end") => break,
            Some("kickoff") => {
                let s = w.get(1).ok_or("kickoff without a spawn")?;
                spawn = Spawn::ALL.into_iter().find(|x| x.name() == *s);
            }
            Some("seg") => {
                let t = w.get(1).ok_or("seg without a length")?;
                let ticks = t
                    .strip_suffix('t')
                    .ok_or(format!("{name}: only `seg Nt` segments are supported"))?;
                let mut s = Seg {
                    ticks: ticks.parse().map_err(|_| format!("bad seg length {t}"))?,
                    ..Seg::default()
                };
                let mut i = 2;
                let num = |i: usize| -> Result<f32, String> {
                    w.get(i)
                        .and_then(|v| v.parse().ok())
                        .ok_or(format!("{name}: number expected after {}", w[i - 1]))
                };
                while i < w.len() {
                    match w[i] {
                        "throttle" => {
                            s.throttle = num(i + 1)?;
                            i += 1;
                        }
                        "steer" => {
                            s.steer = num(i + 1)?;
                            i += 1;
                        }
                        "pitch" => {
                            s.pitch = num(i + 1)?;
                            i += 1;
                        }
                        "yaw" => {
                            s.yaw = num(i + 1)?;
                            i += 1;
                        }
                        "roll" => {
                            s.roll = num(i + 1)?;
                            i += 1;
                        }
                        "jump" => s.jump = true,
                        "boost" => s.boost = true,
                        "handbrake" => s.handbrake = true,
                        "aim" if w.get(i + 1) == Some(&"ball") => {
                            s.aim_gain = Some(1.0);
                            i += 1;
                        }
                        "gain" => {
                            s.aim_gain = Some(num(i + 1)?);
                            i += 1;
                        }
                        other => return Err(format!("{name}: unsupported seg keyword {other}")),
                    }
                    i += 1;
                }
                segs.push(s);
            }
            Some(_) | None => {}
        }
    }
    Ok(Test {
        spawn: spawn.ok_or(format!("{name}: not a kickoff test"))?,
        segs,
    })
}

/// Per step from go: car position after the step, wheels down, touch.
#[derive(Default)]
struct Run {
    pos: Vec<[f32; 3]>,
    wheels: Vec<usize>,
    touch: Option<usize>,
}

impl Run {
    fn landing(&self) -> Option<usize> {
        let up = self.wheels.iter().position(|w| *w == 0)?;
        (up..self.wheels.len()).find(|&k| self.wheels[k] >= 3)
    }
    fn approach(&self) -> Option<f32> {
        let d = |p: &[f32; 3]| (p[0].powi(2) + p[1].powi(2) + (p[2] - BALL_REST_Z).powi(2)).sqrt();
        let i = self.pos.iter().position(|p| d(p) <= APPROACH_DIST)?;
        if i == 0 {
            return Some(1.0);
        }
        let (d0, d1) = (d(&self.pos[i - 1]), d(&self.pos[i]));
        Some(i as f32 + (d0 - APPROACH_DIST) / (d0 - d1).max(1e-6))
    }
}

fn simulate(t: &Test) -> Run {
    let (mut arena, car) = kickoff_arena(t.spawn, &user_controls());
    let mut run = Run::default();
    let mut prev_jump = false;
    let mut state = arena.pin_mut().get_car(car);
    let mut last_hit = state
        .ball_hit_info
        .is_valid
        .then_some(state.ball_hit_info.tick_count_when_hit);
    let sens = |v: f32| (quantize(v) * SENS).clamp(-1.0, 1.0);
    for seg in &t.segs {
        for _ in 0..seg.ticks {
            let mut steer = seg.steer;
            if let Some(gain) = seg.aim_gain {
                let b = arena.pin_mut().get_ball().pos;
                let (dx, dy, dz) = (b.x - state.pos.x, b.y - state.pos.y, b.z - state.pos.z);
                let (f, r) = (state.rot_mat.forward, state.rot_mat.right);
                let err = (dx * r.x + dy * r.y + dz * r.z).atan2(dx * f.x + dy * f.y + dz * f.z);
                steer = (err * gain).clamp(-1.0, 1.0);
            }
            let input = TickInput {
                controls: CarControls {
                    throttle: quantize(seg.throttle),
                    steer: sens(steer),
                    pitch: sens(seg.pitch),
                    yaw: sens(seg.yaw),
                    roll: sens(seg.roll),
                    jump: seg.jump,
                    boost: seg.boost,
                    handbrake: seg.handbrake,
                },
                // The plugin's dodge direction: DodgeForward = -pitch, DodgeStrafe = yaw.
                dodge: DodgeInput {
                    forward: quantize(-seg.pitch),
                    right: quantize(seg.yaw),
                    roll: quantize(seg.roll),
                },
            };
            let c = rl_dodge_controls(&input, prev_jump, state.is_on_ground, state.is_flipping, DODGE_DEADZONE);
            prev_jump = c.jump;
            arena
                .pin_mut()
                .set_car_controls(car, c)
                .expect("car exists");
            arena.pin_mut().step(1);
            state = arena.pin_mut().get_car(car);
            run.pos.push([state.pos.x, state.pos.y, state.pos.z]);
            run.wheels
                .push(state.wheels_with_contact.iter().filter(|w| **w).count());
            let hit = state
                .ball_hit_info
                .is_valid
                .then_some(state.ball_hit_info.tick_count_when_hit);
            if run.touch.is_none() && hit.is_some() && hit != last_hit {
                run.touch = Some(run.pos.len() - 1);
            }
            last_hit = hit;
        }
    }
    run
}

/// The game's run from a recording: row 0 is the state at go, row k + 1 the
/// state after step k.
fn game_run(rec: &Recording) -> Run {
    let mut run = Run::default();
    for (i, r) in rec.rows.iter().enumerate().skip(1) {
        run.pos.push([r["x"], r["y"], r["z"]]);
        run.wheels.push(r["wheels"] as usize);
        if run.touch.is_none() && rec.touched(i) {
            run.touch = Some(i - 1);
        }
    }
    run
}

fn fmt<T: std::fmt::Display>(v: Option<T>) -> String {
    v.map_or("-".into(), |v| v.to_string())
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut tests_path = PathBuf::from("calibration/tests/tests.rlcal");
    if let Some(i) = args.iter().position(|a| a == "--tests") {
        tests_path = PathBuf::from(args.remove(i + 1));
        args.remove(i);
    }
    let run_dir = args.first().filter(|a| Path::new(a).is_dir()).cloned();
    if run_dir.is_some() {
        args.remove(0);
    }
    if args.is_empty() {
        eprintln!("usage: rlcal_kickoff [--tests tests.rlcal] [RUN_DIR] TEST...");
        std::process::exit(2);
    }
    if !init_rocketsim() {
        eprintln!("no collision meshes in ./collision_meshes");
        std::process::exit(1);
    }
    let text = std::fs::read_to_string(&tests_path).expect("tests.rlcal");
    println!(
        "{:36} {:>11} {:>11} {:>6} {:>15} {:>9}",
        "test", "touch sim", "game", "diff", "approach sim", "game"
    );
    let mut lands = Vec::new();
    for name in &args {
        let t = match parse(&text, name) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("{e}");
                continue;
            }
        };
        let sim = simulate(&t);
        let game = run_dir
            .as_ref()
            .and_then(|d| Recording::load(&Path::new(d).join(format!("{name}.phys.csv"))).ok())
            .map(|r| game_run(&r));
        let gt = game.as_ref().and_then(|g| g.touch);
        let diff = sim
            .touch
            .zip(gt)
            .map(|(s, g)| format!("{:+}", g as i64 - s as i64));
        let ga = game.as_ref().and_then(Run::approach);
        println!(
            "{:36} {:>11} {:>11} {:>6} {:>15} {:>9}",
            name,
            fmt(sim.touch),
            fmt(gt),
            diff.unwrap_or("-".into()),
            sim.approach().map_or("-".into(), |a| format!("{a:.1}")),
            ga.map_or("-".into(), |a| format!("{a:.1}")),
        );
        lands.push((
            name.clone(),
            sim.landing(),
            game.as_ref().and_then(Run::landing),
        ));
    }
    println!(
        "\n{:36} {:>11} {:>11}",
        "landing (3+ wheels)", "sim", "game"
    );
    for (n, s, g) in lands {
        println!("{:36} {:>11} {:>11}", n, fmt(s), fmt(g));
    }
}
