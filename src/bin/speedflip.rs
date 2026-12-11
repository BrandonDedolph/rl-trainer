//! Run the ideal speedflip headlessly from every kickoff spawn and print its
//! metrics and time to ball (brief §8, M3).
//!
//! Run from the repo root:
//! - `cargo run --release --bin speedflip`: the pinned ideal per spawn and side
//! - `cargo run --release --bin speedflip -- --search [--only <spawn side>]
//!   [--threads 6]`: redo the search with landings held to 20°: the fastest
//!   flip, then the coached one (the lowest mean time to ball under human
//!   timing and stick error, `labs::speedflip::robust`); prints both for
//!   src/labs/speedflip/ideal.rs with their robustness
//!   (`--user-style`: only flips in the user's style, stick away from the
//!   flip with air roll toward it held at the dodge; `--no-air-roll`: only
//!   flips without air roll)
//! - `cargo run --release --bin speedflip -- --ticks`: the pinned flips' times
//!   to ball (`PINNED_TICKS` in src/labs/speedflip/ideal.rs)
//! - `cargo run --release --bin speedflip -- --robust`: robustness and
//!   tolerance windows of the pinned flips
//! - `cargo run --release --bin speedflip -- --rlcal`: the same scripts as
//!   RLCal in-game tests (for calibration/tests/tests.rlcal)

use rl_trainer::input::InputMap;
use rl_trainer::kickoff::Spawn;
use rl_trainer::labs::speedflip::{
    ideal::{coached, ideal, starting_point},
    metrics::{self, MetricsConfig, SpeedflipMetrics, TICK_MS, WHEEL_NAMES, analyze, clock_label},
    script::{Side, SpeedflipParams, rlcal_seg, segments},
    robust::{self, Runner},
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

/// The cases searched: the right-hand spawns and the centre both ways, and
/// the user's left flip from the left-hand spawns (RocketSim isn't exactly
/// mirror-symmetric, and a flip near the landing limit can cross it when
/// mirrored), and offcenter_left's right flip for the same reason (the
/// mirror of offcenter_right's left flip lands at 21.7°). The rest are mirror
/// images (`ideal::PINNED_TICKS`).
const SEARCHED: [(Spawn, Side); 8] = [
    (Spawn::Center, Side::Left),
    (Spawn::DiagonalRight, Side::Left),
    (Spawn::DiagonalRight, Side::Right),
    (Spawn::DiagonalLeft, Side::Left),
    (Spawn::OffCenterRight, Side::Left),
    (Spawn::OffCenterRight, Side::Right),
    (Spawn::OffCenterLeft, Side::Left),
    (Spawn::OffCenterLeft, Side::Right),
];
/// The search holds the first wheel's landing to this many degrees off flat.
const LANDING_DEG: f32 = 20.0;
/// Error samples the coached search optimizes over, and the (different) ones
/// its robustness is reported on, so the report isn't fitted to them.
const SEARCH_SEED: u64 = 1;
const REPORT_SEED: u64 = 99;
const REPORT_SAMPLES: usize = 400;

fn flag<T: std::str::FromStr>(args: &[String], name: &str) -> Option<T> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)?.parse().ok())
}

/// Landing and robustness of each flip in `flips` from `run`'s kickoff.
fn report(run: &Runner, flips: &[(&str, SpeedflipParams)]) {
    for (label, p) in flips {
        let (arena, car) = kickoff_arena(run.spawn, run.controls);
        let frames = attempt(&arena, car, p, run.map);
        let m = analyze(&frames, run.cfg);
        let l = m.landing.as_ref();
        let r2 = run.robustness(p, &robust::samples(REPORT_SAMPLES, robust::HUMAN, REPORT_SEED));
        let r1 = run.robustness(p, &robust::samples(REPORT_SAMPLES, robust::HUMAN_TIGHT, REPORT_SEED + 1));
        println!(
            "  {label}: {:.1} ms, touch tick {}, dodge {:+.1}° (stick {:+.1}°), landing {:.1}° after {} ticks airborne",
            r2.nominal_ms,
            frames.len() - 1,
            m.dodge.map_or(f32::NAN, |d| d.angle_deg),
            m.dodge.map_or(f32::NAN, |d| d.stick_angle_deg),
            l.map_or(f32::NAN, |l| l.angle_deg),
            l.map_or(0, |l| l.airborne),
        );
        for (j, r) in [("±2 ticks ±5°", r2), ("±1 tick ±5°", r1)] {
            println!(
                "    {j}: loss mean {:.1} ms, median {:.1}, p90 {:.1}, worst {:.1}; clean {:.0}%",
                r.mean_loss_ms,
                r.median_loss_ms,
                r.p90_loss_ms,
                r.worst_loss_ms,
                r.proper * 100.0
            );
        }
        let w: Vec<String> = run
            .windows(p, 4, 10, 5.0)
            .iter()
            .map(|w| format!("{} {}..{} ({:+.1}/{:+.1})", w.name, w.lo, w.hi, w.early, w.late))
            .collect();
        println!("    5 ms windows (loss at -2/+2 ticks, ±5°): {}", w.join("; "));
        println!("    {}", p.code());
    }
}

fn main() {
    if !init_rocketsim() {
        eprintln!("no collision meshes in ./collision_meshes/soccar (see docs/BRIEF.md §5)");
        std::process::exit(1);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let controls = user_controls();
    let map = InputMap::scripted(controls.clone());
    let cfg = MetricsConfig { dodge_deadzone: controls.dodge_deadzone, ..Default::default() };

    let threads: usize = flag(&args, "--threads").unwrap_or(6);
    if args.iter().any(|a| a == "--search") {
        let only: Option<String> = flag(&args, "--only");
        let rounds = flag(&args, "--rounds").unwrap_or(8);
        let n = flag(&args, "--samples").unwrap_or(48);
        let cfg = MetricsConfig { max_landing_deg: flag(&args, "--max-landing").unwrap_or(LANDING_DEG), ..cfg };
        let errors = robust::samples(n, robust::HUMAN, SEARCH_SEED);
        // --user-style: the user's flip (stick away from the flip side, air
        // roll toward it held at the dodge).
        // --no-air-roll: flips without air roll (what the air roll is worth).
        let user_style = args.iter().any(|a| a == "--user-style");
        let no_roll = args.iter().any(|a| a == "--no-air-roll");
        let allowed: &dyn Fn(&SpeedflipParams) -> bool = if user_style {
            &|p: &SpeedflipParams| p.roll_at_dodge() && p.dodge_angle_deg < 0.0
        } else if no_roll {
            &|p: &SpeedflipParams| p.roll_dir == 0
        } else {
            &|_| true
        };
        for (spawn, side) in SEARCHED {
            let name = format!("{} {}", spawn.name(), side.name());
            if only.as_ref().is_some_and(|o| !name.starts_with(o.as_str())) {
                continue;
            }
            let run = Runner { spawn, controls: &controls, map: &map, cfg: &cfg, threads };
            let t0 = std::time::Instant::now();
            // Fastest flat-landing flip, from several starts. The cancel
            // acts only from 5 ticks after the dodge (vendor/PATCHES.md #44),
            // so the pins with an earlier cancel also start from 6 and 8.
            let starts = [
                ideal(spawn, side),
                coached(spawn, side),
                SpeedflipParams { cancel_delay: 6, ..coached(spawn, side) },
                SpeedflipParams { cancel_delay: 8, ..ideal(spawn, side) },
                starting_point(side),
                SpeedflipParams { roll_dir: 0, ..starting_point(side) },
                SpeedflipParams { side, ..ideal(Spawn::Center, Side::Left) },
                SpeedflipParams { side, ..coached(Spawn::Center, Side::Left) },
            ];
            let mut fast: Vec<(SpeedflipParams, f32)> = starts
                .iter()
                .map(|&s| if no_roll { SpeedflipParams { roll_dir: 0, ..s } } else { s })
                .filter(|s| allowed(s))
                .map(|s| run.optimize(s, rounds, &dims(), &[], allowed))
                .collect();
            fast.sort_by(|a, b| a.1.total_cmp(&b.1));
            let (best, best_t) = fast[0];
            println!("{name}: fastest {:.1} ms ({:.0} s)\n  {}", best_t * TICK_MS, t0.elapsed().as_secs_f32(), best.code());
            // Most forgiving: the lowest mean time under human error, from the two fastest.
            let mut rob: Vec<(SpeedflipParams, f32)> = fast
                .iter()
                .take(2)
                .map(|&(s, _)| {
                    let (p, _) = run.optimize(s, rounds, &robust::coarse_dims(), &errors, allowed);
                    run.optimize(p, 2, &dims(), &errors, allowed)
                })
                .collect();
            rob.sort_by(|a, b| a.1.total_cmp(&b.1));
            let (coach, coach_t) = rob[0];
            println!(
                "  coached {:.1} ms mean under error ({:.0} s)\n  {}",
                coach_t * TICK_MS,
                t0.elapsed().as_secs_f32(),
                coach.code()
            );
            report(&run, &[("fastest", best), ("coached", coach)]);
        }
        return;
    }

    if args.iter().any(|a| a == "--ticks") {
        // PINNED_TICKS for src/labs/speedflip/ideal.rs.
        for spawn in Spawn::ALL {
            for side in [Side::Left, Side::Right] {
                let t = |p: SpeedflipParams| {
                    let (arena, car) = kickoff_arena(spawn, &controls);
                    analyze(&attempt(&arena, car, &p, &map), &cfg).contact.map_or(0, |c| c.ticks)
                };
                println!("    (Spawn::{spawn:?}, Side::{side:?}, {}, {}),", t(ideal(spawn, side)), t(coached(spawn, side)));
            }
        }
        return;
    }

    if args.iter().any(|a| a == "--robust") {
        let cfg = MetricsConfig { max_landing_deg: LANDING_DEG, ..cfg };
        let only: Option<String> = flag(&args, "--only");
        for spawn in Spawn::ALL {
            for side in [Side::Left, Side::Right] {
                let name = format!("{} {}", spawn.name(), side.name());
                if only.as_ref().is_some_and(|o| !name.starts_with(o.as_str())) {
                    continue;
                }
                let run = Runner { spawn, controls: &controls, map: &map, cfg: &cfg, threads };
                println!("{name}");
                report(&run, &[("fastest", ideal(spawn, side)), ("coached", coached(spawn, side))]);
            }
        }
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
