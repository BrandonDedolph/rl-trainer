//! Run the ideal speedflip headlessly from every kickoff spawn and print its
//! metrics and time to ball (brief §8, M3).
//!
//! Run from the repo root:
//! - `cargo run --release --bin speedflip`: the pinned ideal per spawn and side
//! - `cargo run --release --bin speedflip -- --search`: redo the timing search
//!   (prints a table for src/labs/speedflip/ideal.rs)
//! - `cargo run --release --bin speedflip -- --rlcal`: the same scripts as
//!   RLCal in-game tests (for calibration/tests/tests.rlcal)

use rl_trainer::input::InputMap;
use rl_trainer::kickoff::Spawn;
use rl_trainer::labs::speedflip::{
    ideal::{ideal, starting_point},
    metrics::{self, MetricsConfig, SpeedflipMetrics, TICK_MS, WHEEL_NAMES, analyze, clock_label},
    script::{Side, SpeedflipParams, rlcal_seg, segments},
    sim::{TIMEOUT_TICKS, attempt, dims, init_rocketsim, kickoff_arena, optimize, user_controls},
};

fn ms(ticks: u32) -> String {
    format!("{ticks} ({:.0} ms)", ticks as f32 * TICK_MS)
}

fn print_metrics(m: &SpeedflipMetrics) {
    let opt = |v: Option<String>| v.unwrap_or_else(|| "-".into());
    println!("  first jump      {}", opt(m.first_jump.map(ms)));
    if let Some(s) = m.steer_before_jump {
        println!("  steer before    mean {:+.2} peak {:.2}, heading {:+.1}°", s.mean, s.peak, s.heading_deg);
    }
    match m.dodge {
        Some(d) => println!(
            "  dodge           delay {}, direction {:+.1}° ({} o'clock) = stick {:+.1}° + air roll {:+.0}",
            ms(d.delay),
            d.angle_deg,
            clock_label(d.clock),
            d.stick_angle_deg,
            d.roll
        ),
        None => println!("  dodge           -{}", if m.double_jumped { " (double jump)" } else { "" }),
    }
    println!(
        "  cancel          {}",
        opt(m.cancel.map(|c| format!(
            "{} after dodge, strength {:.2} (mean {:.2}), held {} ticks, released over {}",
            ms(c.ticks),
            c.strength,
            c.mean_strength,
            c.hold,
            c.release
        )))
    );
    if let Some(r) = m.air_roll {
        println!("  air roll        {} from {:+} to {:+} ticks of the dodge", if r.dir < 0 { "left" } else { "right" }, r.press, r.release);
    }
    if let Some(o) = m.cancel_outcome {
        println!("  cancel worked   {} (max pitch {:.1}°)", if o.worked { "yes" } else { "NO" }, o.max_pitch_deg);
    }
    match &m.landing {
        Some(l) => {
            let order: Vec<String> = l
                .wheel_order
                .iter()
                .map(|g| g.iter().map(|&w| WHEEL_NAMES[w]).collect::<Vec<_>>().join("+"))
                .collect();
            println!(
                "  landing         tick {}, airborne {}, angle {:.1}° (pitch {:+.1}°, roll {:+.1}°), wheels {}",
                l.tick,
                ms(l.airborne),
                l.angle_deg,
                l.pitch_deg,
                l.roll_deg,
                order.join(" > ")
            );
        }
        None => println!("  landing         -"),
    }
    println!("  released        boost {} ticks, throttle {} ticks", m.boost_released, m.throttle_released);
    match m.contact {
        Some(c) => println!("  TIME TO BALL    {} ticks = {:.3} s, speed {:.0} uu/s", c.ticks, c.seconds(), c.speed),
        None => println!("  TIME TO BALL    no contact in {TIMEOUT_TICKS} ticks"),
    }
}

fn params_code(p: &SpeedflipParams) -> String {
    p.code()
}

/// The spawns that have to be searched: mirrored ones follow by symmetry.
const SEARCHED: [Spawn; 3] = [Spawn::DiagonalRight, Spawn::OffCenterRight, Spawn::Center];

fn main() {
    if !init_rocketsim() {
        eprintln!("no collision meshes in ./collision_meshes/soccar (see docs/BRIEF.md §5)");
        std::process::exit(1);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let controls = user_controls();
    let map = InputMap::scripted(controls.clone());
    let cfg = MetricsConfig { dodge_deadzone: controls.dodge_deadzone, ..Default::default() };

    if args.iter().any(|a| a == "--search") {
        let rounds = 6;
        let from_ideal = args.iter().any(|a| a == "--from-ideal");
        std::thread::scope(|s| {
            let handles: Vec<_> = SEARCHED
                .iter()
                .flat_map(|&spawn| [Side::Left, Side::Right].map(|side| (spawn, side)))
                .map(|(spawn, side)| {
                    let (map, controls, cfg) = (&map, &controls, &cfg);
                    s.spawn(move || {
                        let (arena, car) = kickoff_arena(spawn, controls);
                        let start = if from_ideal { ideal(spawn, side) } else { starting_point(side) };
                        let (p, score) = optimize(&arena, car, start, map, cfg, rounds, &dims(), &|_| true);
                        (spawn, side, p, score)
                    })
                })
                .collect();
            for h in handles {
                let (spawn, side, p, score) = h.join().unwrap();
                println!("{:?} {:?}: score {score:.3}\n  {}", spawn, side, params_code(&p));
            }
        });
        return;
    }

    if let Some(i) = args.iter().position(|a| a == "--trace") {
        // --trace <spawn name> <left|right>: per-tick input and car state.
        let spawn = Spawn::ALL.into_iter().find(|s| Some(s.name()) == args.get(i + 1).map(String::as_str));
        let side = if args.get(i + 2).map(String::as_str) == Some("left") { Side::Left } else { Side::Right };
        let spawn = spawn.unwrap_or(Spawn::Center);
        let (arena, car) = kickoff_arena(spawn, &controls);
        let frames = attempt(&arena, car, &ideal(spawn, side), &map);
        println!("tick  thr  str   pit   yaw   rol J B | pitch°  roll°   yaw°     z   speed  wheels");
        for (t, f) in frames.iter().enumerate() {
            let (i, c) = (f.input, f.car);
            let speed = (c.vel[0].powi(2) + c.vel[1].powi(2) + c.vel[2].powi(2)).sqrt();
            let w: String = c.wheels.iter().map(|w| if *w { '1' } else { '0' }).collect();
            println!(
                "{t:4} {:4.1} {:+.2} {:+.2} {:+.2} {:+.2} {} {} | {:+6.1} {:+6.1} {:+6.1} {:5.1} {:7.1}  {w}{}",
                i.throttle, i.steer, i.pitch, i.yaw, i.roll, u8::from(i.jump), u8::from(i.boost),
                metrics::pitch_deg(&c), metrics::roll_deg(&c), c.forward[1].atan2(c.forward[0]).to_degrees(),
                c.pos[2], speed, if f.ball_touch { " TOUCH" } else { "" }
            );
        }
        return;
    }

    if args.iter().any(|a| a == "--rlcal") {
        for spawn in Spawn::ALL {
            let side = best_side(spawn, &map, &cfg, &controls);
            let p = ideal(spawn, side);
            println!("test speedflip_{}_{}", spawn.name(), side.name());
            println!("  kickoff {}", spawn.name());
            let (arena, car) = kickoff_arena(spawn, &controls);
            let frames = attempt(&arena, car, &p, &map);
            // Run a second past the sim's contact.
            let ticks = frames.len() as u32 + 120;
            for (n, pad) in segments(&p.script(ticks)) {
                println!("{}", rlcal_seg(n, &pad, controls.controller_deadzone));
            }
            println!("end\n");
        }
        return;
    }

    if let Some(i) = args.iter().position(|a| a == "--fit") {
        let Some(dir) = args.get(i + 1) else {
            eprintln!("usage: speedflip --fit <RLCal run dir>");
            std::process::exit(2);
        };
        fit(std::path::Path::new(dir), &map, &controls);
        return;
    }

    for spawn in Spawn::ALL {
        for side in [Side::Left, Side::Right] {
            let p = ideal(spawn, side);
            let (arena, car) = kickoff_arena(spawn, &controls);
            let m = analyze(&attempt(&arena, car, &p, &map), &cfg);
            println!("{} ({:?}), {} speedflip", spawn.name(), spawn.blue(), side.name());
            print_metrics(&m);
        }
    }
}

/// The side the ideal is faster from (ties: right).
fn best_side(spawn: Spawn, map: &InputMap, cfg: &MetricsConfig, controls: &rl_trainer::config::Controls) -> Side {
    let t = |side| {
        let (arena, car) = kickoff_arena(spawn, controls);
        let m = analyze(&attempt(&arena, car, &ideal(spawn, side), map), cfg);
        m.contact.map_or(u32::MAX, |c| c.ticks)
    };
    if t(Side::Left) < t(Side::Right) { Side::Left } else { Side::Right }
}

/// `--fit <run dir>`: the user's in-game speedflip attempts (RLCal
/// `speedflip_manual_*` recordings, see calibration/tests/SPEEDFLIP_CAPTURE.md):
/// metrics for each, then per spawn the best attempt is read into script
/// parameters, replayed in RocketSim, and the search refines it into a ghost
/// fitted to the player.
fn fit(dir: &std::path::Path, map: &InputMap, controls: &rl_trainer::config::Controls) {
    use rl_trainer::labs::speedflip::{metrics::Frame, recorded, sim};
    use rl_trainer::rlcal::Recording;
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.to_string_lossy().ends_with(".phys.csv") && p.to_string_lossy().contains("speedflip"))
        .collect();
    paths.sort();
    // Per spawn, the best attempt: (score, name, frames, metrics).
    type Best = (f32, String, Vec<Frame>, SpeedflipMetrics);
    let mut best: Vec<(Spawn, Best)> = Vec::new();
    println!(
        "{:34} {:>5} {:>5} {:>7} {:>6} {:>7} {:>8} {:>6} {:>6}",
        "attempt", "jump", "delay", "angle", "cancel", "pitch", "airborne", "land", "ttb"
    );
    for p in &paths {
        let rec = match Recording::load(p) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("{e}");
                continue;
            }
        };
        let Some(spawn) = recorded::spawn_from_name(&rec.name) else { continue };
        let frames = recorded::frames(&rec);
        let cfg = MetricsConfig { dodge_deadzone: rec.dodge_deadzone, ..Default::default() };
        let m = analyze(&frames, &cfg);
        let f = |v: Option<String>| v.unwrap_or_else(|| "-".into());
        println!(
            "{:34} {:>5} {:>5} {:>7} {:>6} {:>7} {:>8} {:>6} {:>6}",
            rec.name,
            f(m.first_jump.map(|v| v.to_string())),
            f(m.dodge.map(|d| d.delay.to_string())),
            f(m.dodge.map(|d| format!("{:+.1}", d.angle_deg))),
            f(m.cancel.map(|c| c.ticks.to_string())),
            f(m.cancel_outcome.map(|o| format!("{:.1}", o.max_pitch_deg))),
            f(m.landing.as_ref().map(|l| l.airborne.to_string())),
            f(m.landing.as_ref().map(|l| format!("{:.1}", l.angle_deg))),
            f(m.contact.map(|c| c.ticks.to_string())),
        );
        let score = sim::score(&frames, &m, &cfg);
        let entry = (score, rec.name.clone(), frames, m);
        match best.iter_mut().find(|(s, _)| *s == spawn) {
            Some((_, b)) if b.0 <= score => {}
            Some((_, b)) => *b = entry,
            None => best.push((spawn, entry)),
        }
    }
    let cfg = MetricsConfig { dodge_deadzone: controls.dodge_deadzone, ..Default::default() };
    for (spawn, (score, name, frames, m)) in best {
        let proper = if score >= 1000.0 { ", not a proper speedflip" } else { "" };
        println!("\nbest {} attempt: {name} (score {score:.1}){proper}", spawn.name());
        print_metrics(&m);
        let Some(seed) = recorded::seed_params(&frames, &m, controls.controller_deadzone) else { continue };
        let (arena, car) = kickoff_arena(spawn, controls);
        println!("  read as a script, in RocketSim:\n    {}", params_code(&seed));
        print_metrics(&analyze(&attempt(&arena, car, &seed, map), &cfg));
        // The ghost keeps the speedflip structure (air roll toward the dodge).
        let start = SpeedflipParams { roll_dir: 1, ..seed };
        let (p, s) = optimize(&arena, car, start, map, &cfg, 3, &sim::dims(), &|_| true);
        println!("  fitted ghost (score {s:.1}):\n    {}", params_code(&p));
        print_metrics(&analyze(&attempt(&arena, car, &p, map), &cfg));
    }
}
