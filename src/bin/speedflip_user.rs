//! Is the user's speedflip optimal? Their recorded free-play speedflips (M2
//! `.rlrec`), measured part by part, transplanted onto RL kickoffs in
//! RocketSim, and compared with the searched optimum (brief §8).
//!
//! `cargo run --release --bin speedflip_user -- [dir] [--rlcal | --rlcal-pinned]
//! [--threads 6] [--max-landing 20] [--rlrec-out <dir>]` (default dir
//! `data/recordings`). Times to ball are [`approach_ticks`]: sub-tick, to
//! 200 uu from the ball's centre.
//!
//! `--rlrec-out <dir>` writes the centre kickoff (left flip) as replayable
//! recordings instead, for `rl-trainer --replay A --ghost B`:
//! `user_median_center.rlrec` (the user's median flip as a script, go→jump
//! searched), `user_attempt_center.rlrec` (the user's own pad from the
//! transplanted attempt with the median time), `coached_center.rlrec` and
//! `fastest_center.rlrec` (the pinned flips), and prints the comparisons.

use std::path::Path;

use rl_trainer::input::InputMap;
use rl_trainer::kickoff::Spawn;
use rl_trainer::labs::speedflip::{
    ideal::{coached, ideal, starting_point},
    metrics::{MetricsConfig, TICK_MS, analyze},
    rlrec::{self, Found, Measured},
    robust::{self, Runner},
    script::{Side, SpeedflipParams, rlcal_seg, segments},
    sim::{Dim, approach_ticks, attempt, dims, evaluate, init_rocketsim, kickoff_arena, optimize, score, sweep},
};
use rl_trainer::record::{self, Recording};

/// Within this many ms of the best counts as "in the window".
const WINDOW_MS: f32 = 5.0;

/// (value, score) for each grid value of one parameter.
type Sweep = Vec<(f32, f32)>;

fn pct(v: &[f32], q: f32) -> f32 {
    let mut s = v.to_vec();
    s.sort_by(f32::total_cmp);
    s[((s.len() - 1) as f32 * q).round() as usize]
}

fn ms(ticks: f32) -> f32 {
    ticks * TICK_MS
}

const PREJUMP: [&str; 3] = ["go->jump ticks", "pre-steer", "pre-steer ticks"];

fn prejump_dims() -> Vec<Dim> {
    dims().into_iter().filter(|d| PREJUMP.contains(&d.name)).collect()
}

struct Case {
    spawn: Spawn,
    side: Side,
}

struct CaseResult {
    pre: SpeedflipParams,
    median_script: f32,
    attempts: Vec<(f32, bool)>,
    /// The pinned coached flip (the most forgiving) and the fastest one.
    opt: SpeedflipParams,
    opt_t: f32,
    fast: SpeedflipParams,
    fast_t: f32,
    classic: SpeedflipParams,
    classic_t: f32,
    /// The pinned fastest and coached flips to the other side.
    other_fast: SpeedflipParams,
    other_fast_t: f32,
    other_opt: SpeedflipParams,
    other_opt_t: f32,
}

fn main() {
    if !init_rocketsim() {
        eprintln!("no collision meshes in ./collision_meshes/soccar");
        std::process::exit(1);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The first argument that isn't a flag or a flag's value.
    let valued = ["--max-landing", "--threads", "--rlrec-out"];
    let dir = (0..args.len())
        .find(|&i| !args[i].starts_with("--") && (i == 0 || !valued.contains(&args[i - 1].as_str())))
        .map_or(record::RECORDINGS_DIR, |i| args[i].as_str());
    let rlcal = args.iter().any(|a| a == "--rlcal");
    let threads: usize = args.iter().position(|a| a == "--threads").and_then(|i| args.get(i + 1)?.parse().ok()).unwrap_or(6);

    // ---------------------------------------------------------------- data
    let recs: Vec<Recording> = record::list(Path::new(dir)).iter().filter_map(|p| Recording::load(p).ok()).collect();
    let mut flips: Vec<(usize, Found, Measured)> = Vec::new();
    for (i, rec) in recs.iter().enumerate() {
        for f in rlrec::find(rec) {
            let m = rlrec::measure(rec, &f);
            flips.push((i, f, m));
        }
    }
    let lefts = flips.iter().filter(|f| f.1.side == Side::Left).count();
    println!("{} recordings, {} speedflips ({} left)", recs.len(), flips.len(), lefts);
    let s = &recs[0].header.input;
    println!(
        "input: steer sens {}, air sens {}, deadzone {}, dodge deadzone {}",
        s.steering_sensitivity, s.aerial_sensitivity, s.controller_deadzone, s.dodge_deadzone
    );
    let map: InputMap = rlrec::input_map(&recs[0]);
    let controls = map.controls().clone();
    // Landings held to 20° off flat, as the pinned optima were searched.
    let mut cfg = MetricsConfig { dodge_deadzone: controls.dodge_deadzone, max_landing_deg: 20.0, ..Default::default() };
    if let Some(v) = args.iter().position(|a| a == "--max-landing").and_then(|i| args.get(i + 1)?.parse().ok()) {
        cfg.max_landing_deg = v;
    }
    let cfg = cfg;

    // Measured parts (right-positive angles; ticks relative to the dodge unless said).
    let col = |f: &dyn Fn(&Measured, &Found) -> Option<f32>| -> Vec<f32> { flips.iter().filter_map(|(_, fd, m)| f(m, fd)).collect() };
    let rows: Vec<(&str, Vec<f32>)> = vec![
        ("jump hold ticks", col(&|m, _| Some(m.params.jump_hold as f32))),
        ("jump->dodge ticks", col(&|m, _| Some(m.params.dodge_delay as f32))),
        ("stick during jump (x, toward flip +)", col(&|m, _| Some(m.params.jump_yaw))),
        ("pre-aim ticks", col(&|m, _| Some(m.params.preaim as f32))),
        ("stick angle at dodge deg (right +)", col(&|m, f| Some(m.params.dodge_angle_deg * f.side.sign()))),
        ("dodge direction deg (right +)", col(&|m, f| Some(m.direction_deg * f.side.sign()))),
        ("air roll toward flip (1 yes)", col(&|m, _| Some(m.params.roll_dir as f32))),
        ("air roll press rel jump", col(&|m, _| (m.params.roll_dir != 0).then(|| (m.params.roll_start + m.params.dodge_delay as i32) as f32))),
        ("air roll press rel dodge", col(&|m, _| (m.params.roll_dir != 0).then_some(m.params.roll_start as f32))),
        ("air roll release rel dodge", col(&|m, _| (m.params.roll_dir != 0).then(|| (m.params.roll_start + m.params.roll_ticks as i32) as f32))),
        ("cancel ticks after dodge", col(&|m, _| Some(m.params.cancel_delay as f32))),
        ("cancel strength (raw stick back)", col(&|m, _| Some(m.params.cancel_pitch))),
        ("cancel hold ticks (back >= 0.4)", col(&|m, _| Some(m.params.cancel_hold as f32))),
        ("cancel release ticks (to < 0.1)", col(&|m, _| Some(m.params.cancel_release as f32))),
        ("stick x during cancel (toward flip +)", col(&|m, _| Some(m.params.cancel_x))),
        ("landing (3 wheels) ticks after dodge", col(&|m, _| m.land_after_dodge.map(|v| v as f32))),
        ("landing up.z", col(&|m, _| m.land_after_dodge.map(|_| m.land_up_z))),
        ("landing roll deg (+ right down)", col(&|m, _| m.land_after_dodge.map(|_| m.land_roll_deg))),
        ("stick x 20 ticks after landing", col(&|m, _| m.land_after_dodge.map(|_| m.land_steer))),
        ("throttle 20 ticks after landing", col(&|m, _| m.land_after_dodge.map(|_| m.land_throttle))),
        ("boost off ticks jump..landing", col(&|m, _| Some(m.boost_off as f32))),
        ("throttle < full ticks jump..landing", col(&|m, _| Some(m.throttle_off as f32))),
    ];
    let mut rows = rows;
    let at = |k: usize, i: usize| recs[i].frames.get(k).copied().unwrap_or_default();
    let fl = &flips;
    let col2 = |f: &dyn Fn(usize, &Found) -> f32| -> Vec<f32> { fl.iter().map(|(i, fd, _)| f(*i, fd)).collect() };
    // The proper-flip checks of `sim::score`, on the real recorded flips.
    let am: Vec<_> = fl.iter().map(|(_, f, _)| analyze(&f.frames, &cfg)).collect();
    let col3 = |f: &dyn Fn(&rl_trainer::labs::speedflip::metrics::SpeedflipMetrics) -> Option<f32>| -> Vec<f32> { am.iter().filter_map(f).collect() };
    rows.push(("[real] landing angle at 1st wheel deg", col3(&|m| m.landing.as_ref().map(|l| l.angle_deg))));
    rows.push(("[real] all-wheels spread ticks", col3(&|m| m.landing.as_ref().map(|l| l.all_wheels_tick.map_or(30, |t| t - l.tick) as f32))));
    rows.push(("[real] airborne ticks (jump..1st wheel)", col3(&|m| m.landing.as_ref().map(|l| l.airborne as f32))));
    rows.push(("[real] max |pitch| after cancel deg", col3(&|m| m.cancel_outcome.map(|o| o.max_pitch_deg))));
    rows.push(("[real] roll travel dodge..landing deg", col3(&|m| m.cancel_outcome.map(|o| o.roll_travel_deg))));
    rows.push(("car boost at jump (0-100)", col2(&|i, f| at(f.jump, i).car.boost)));
    rows.push(("boost pressed at jump (1 yes)", col2(&|i, f| f32::from(at(f.jump, i).raw.buttons & record::RawPad::BOOST != 0))));
    rows.push(("boost pressed 30 before jump", col2(&|i, f| f32::from(at(f.jump - 30, i).raw.buttons & record::RawPad::BOOST != 0))));
    rows.push(("boost pressed at dodge", col2(&|i, f| f32::from(at(f.dodge, i).raw.buttons & record::RawPad::BOOST != 0))));
    rows.push(("boost pressed dodge+60", col2(&|i, f| f32::from(at(f.dodge + 60, i).raw.buttons & record::RawPad::BOOST != 0))));
    rows.push(("speed at jump uu/s", col2(&|i, f| {
        let v = at(f.jump, i).car.vel;
        v[0].hypot(v[1])
    })));
    rows.push(("ticks on ground before jump", col2(&|i, f| {
        (1..f.jump).take_while(|&k| at(f.jump - k, i).car.is_on_ground).count() as f32
    })));
    println!("\n{:40} {:>8} {:>8} {:>8} {:>5}", "measured (all flips)", "p10", "median", "p90", "n");
    for (name, v) in &rows {
        if v.is_empty() {
            println!("{name:40} -");
            continue;
        }
        println!("{name:40} {:8.2} {:8.2} {:8.2} {:5}", pct(v, 0.1), pct(v, 0.5), pct(v, 0.9), v.len());
    }

    // Cancel stick profile: median raw stick back per tick after the cancel.
    print!("\ncancel stick-back profile (median raw, every 10 ticks from the cancel):");
    for k in (0..140).step_by(10) {
        let v: Vec<f32> = flips
            .iter()
            .map(|(i, f, _)| recs[*i].frames.get(f.dodge + f.cancel.saturating_sub(f.dodge) + k).map_or(0.0, |x| -x.raw.pitch))
            .collect();
        print!(" {k}:{:.2}", pct(&v, 0.5));
    }
    println!();

    let all_params: Vec<SpeedflipParams> = flips.iter().map(|f| f.2.params).collect();
    let median = rlrec::median_params(&all_params).expect("speedflips");
    println!("\nuser median flip as a script: {}", median.code());
    if args.iter().any(|a| a == "--measure") {
        return;
    }
    if args.iter().any(|a| a == "--rlcal-pinned") {
        // In-game tests from the pinned ideals (no search): the user's median
        // flip on the centre kickoff (pre-jump searched) and each ideal.
        let (arena, car) = kickoff_arena(Spawn::Center, &controls);
        let med = SpeedflipParams { side: Side::Left, jump_tick: 30, steer: 0.0, steer_ticks: 0, ..median };
        let (user, _) = optimize(&arena, car, med, &map, &cfg, 4, &prejump_dims(), &|_| true);
        // `_v2`: the optima re-searched with landings held to 20° (the
        // first set, without the suffix, stays as it was for in-game runs
        // already under way); `speedflip_coach_*`: the coached flips.
        let mut tests = vec![("speedflip_user_median".to_string(), Spawn::Center, user)];
        for (spawn, side) in [
            (Spawn::Center, Side::Left),
            (Spawn::DiagonalRight, Side::Right),
            (Spawn::DiagonalLeft, Side::Left),
            (Spawn::OffCenterRight, Side::Left),
            (Spawn::OffCenterLeft, Side::Right),
        ] {
            tests.push((format!("speedflip_opt_{}_{}_v2", spawn.name(), side.name()), spawn, ideal(spawn, side)));
            tests.push((format!("speedflip_coach_{}_{}", spawn.name(), side.name()), spawn, coached(spawn, side)));
        }
        emit_rlcal(&tests, &map, &controls);
        return;
    }
    if let Some(out) = args.iter().position(|a| a == "--rlrec-out").and_then(|i| args.get(i + 1)) {
        write_compare_recordings(Path::new(out), &median, &flips, &recs, &map, &cfg);
        return;
    }
    let centre_only = args.iter().any(|a| a == "--centre-only");

    // ------------------------------------------------------------ kickoffs
    // The user flips left: every spawn with a left flip, their own pads unmirrored.
    let cases = [
        Case { spawn: Spawn::Center, side: Side::Left },
        Case { spawn: Spawn::DiagonalRight, side: Side::Left },
        Case { spawn: Spawn::DiagonalLeft, side: Side::Left },
        Case { spawn: Spawn::OffCenterRight, side: Side::Left },
        Case { spawn: Spawn::OffCenterLeft, side: Side::Left },
    ];
    let cases: Vec<Case> = cases.into_iter().filter(|c| !centre_only || c.spawn == Spawn::Center).collect();
    let results: Vec<CaseResult> = std::thread::scope(|sc| {
        let hs: Vec<_> = cases
            .iter()
            .map(|c| {
                let (map, cfg, controls, flips, recs) = (&map, &cfg, &controls, &flips, &recs);
                sc.spawn(move || {
                    let (arena, car) = kickoff_arena(c.spawn, controls);
                    let med = SpeedflipParams { side: c.side, jump_tick: 30, steer: 0.0, steer_ticks: 0, ..median };
                    let (pre, _) = optimize(&arena, car, med, map, cfg, 4, &prejump_dims(), &|_| true);
                    let median_script = evaluate(&arena, car, &pre, map, cfg);
                    let attempts = flips
                        .iter()
                        .map(|(i, f, _)| {
                            let pads: Vec<_> = rlrec::pads_from_jump(&recs[*i], f, c.side).into_iter().map(|p| rl_trainer::input::ScriptPad { throttle: 1.0, reverse: 0.0, boost: true, ..p }).collect();
                            let frames = rlrec::transplant(&arena, car, &pre, &pads, map);
                            let m = analyze(&frames, cfg);
                            let t = approach_ticks(&frames).unwrap_or(f32::INFINITY);
                            (t, score(&frames, &m, cfg) < 1000.0)
                        })
                        .collect();
                    let (opt, fast) = (coached(c.spawn, c.side), ideal(c.spawn, c.side));
                    let (opt_t, fast_t) = (evaluate(&arena, car, &opt, map, cfg), evaluate(&arena, car, &fast, map, cfg));
                    // Classic style: stick toward the flip, air roll only after the dodge.
                    let classic_ok = |p: &SpeedflipParams| p.roll_start >= 1 && p.dodge_angle_deg >= 0.0;
                    let cstart = SpeedflipParams { jump_tick: pre.jump_tick, steer: pre.steer, steer_ticks: pre.steer_ticks, ..starting_point(c.side) };
                    let (classic, classic_t) = optimize(&arena, car, cstart, map, cfg, 6, &dims(), &classic_ok);
                    let (other_opt, other_fast) = (coached(c.spawn, c.side.other()), ideal(c.spawn, c.side.other()));
                    let other_opt_t = evaluate(&arena, car, &other_opt, map, cfg);
                    let other_fast_t = evaluate(&arena, car, &other_fast, map, cfg);
                    CaseResult { pre, median_script, attempts, opt, opt_t, fast, fast_t, classic, classic_t, other_fast, other_fast_t, other_opt, other_opt_t }
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });

    println!("\nkickoff results (ms to 200 uu from the ball; pre-jump searched for the user's median flip)");
    for (c, r) in cases.iter().zip(&results) {
        let ok: Vec<f32> = r.attempts.iter().filter(|a| a.0.is_finite()).map(|a| ms(a.0)).collect();
        let proper = r.attempts.iter().filter(|a| a.1).count();
        println!(
            "{} {} flip: pre-jump go->jump {} ticks, steer {:+.2} x {} ticks",
            c.spawn.name(),
            c.side.name(),
            r.pre.jump_tick,
            r.pre.steer * c.side.sign(),
            r.pre.steer_ticks
        );
        println!(
            "  user attempts: best {:.1}, p10 {:.1}, median {:.1}, p90 {:.1} ({} of {} proper)",
            pct(&ok, 0.0),
            pct(&ok, 0.1),
            pct(&ok, 0.5),
            pct(&ok, 0.9),
            proper,
            r.attempts.len()
        );
        println!("  user median as a script: {:.1}", ms(r.median_script));
        let run = Runner { spawn: c.spawn, controls: &controls, map: &map, cfg: &cfg, threads };
        let errors = robust::samples(400, robust::HUMAN, 99);
        let rob = |p: &SpeedflipParams| {
            let r = run.robustness(p, &errors);
            format!("mean {:.1} under ±2 ticks ±5° (loss {:.1}, p90 {:.1}, clean {:.0}%)", r.mean_ms(), r.mean_loss_ms, r.p90_loss_ms, r.proper * 100.0)
        };
        println!("  user median as a script, {}", rob(&r.pre));
        println!("  fastest (pinned): {:.1}, {}", ms(r.fast_t), rob(&r.fast));
        println!("  coached (pinned): {:.1}, {}", ms(r.opt_t), rob(&r.opt));
        println!("  classic-style optimum (stick toward flip, roll after dodge): {:.1}  {}", ms(r.classic_t), r.classic.code());
        let o = c.side.other().name();
        println!("  fastest {o} flip (pinned): {:.1}, {}", ms(r.other_fast_t), rob(&r.other_fast));
        println!("  coached {o} flip (pinned): {:.1}, {}", ms(r.other_opt_t), rob(&r.other_opt));
    }

    // ------------------------------------------------- per-part sensitivity
    let (c, r) = (&cases[0], &results[0]);
    let (arena, car) = kickoff_arena(c.spawn, &controls);
    let user = r.pre;
    let user_t = ms(evaluate(&arena, car, &user, &map, &cfg));
    println!("\nper part, centre kickoff, others at the user's median ({user_t:.1} ms) / at the coached optimum ({:.1} ms):", ms(r.opt_t));
    println!(
        "{:28} {:>7} {:>7} {:>8} {:>7} {:>9} {:>14} {:>14}",
        "part", "user", "best", "gain ms", "ms/unit", "opt value", "5ms window@user", "5ms window@opt"
    );
    let ds = dims();
    let sweeps: Vec<(Sweep, Sweep)> = std::thread::scope(|sc| {
        let hs: Vec<_> = ds
            .iter()
            .map(|d| {
                let (map, cfg, controls, opt) = (&map, &cfg, &controls, r.opt);
                sc.spawn(move || {
                    let (arena, car) = kickoff_arena(c.spawn, controls);
                    (sweep(&arena, car, &user, d, map, cfg), sweep(&arena, car, &opt, d, map, cfg))
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let window = |sw: &[(f32, f32)]| -> String {
        let proper: Vec<&(f32, f32)> = sw.iter().filter(|x| x.1 < 1000.0).collect();
        let Some(best) = proper.iter().map(|x| x.1).reduce(f32::min) else { return "-".into() };
        let bi = sw.iter().position(|x| x.1 == best).unwrap();
        let near = |k: usize| sw[k].1 < 1000.0 && ms(sw[k].1 - best) <= WINDOW_MS;
        let (mut a, mut b) = (bi, bi);
        while a > 0 && near(a - 1) {
            a -= 1;
        }
        while b + 1 < sw.len() && near(b + 1) {
            b += 1;
        }
        format!("{:.2}..{:.2}", sw[a].0, sw[b].0)
    };
    let mut ranked: Vec<(f32, String)> = Vec::new();
    for (d, (su, so)) in ds.iter().zip(&sweeps) {
        let uv = (d.get)(&user);
        let proper: Vec<&(f32, f32)> = su.iter().filter(|x| x.1 < 1000.0).collect();
        let Some(&&(bv, bt)) = proper.iter().min_by(|a, b| a.1.total_cmp(&b.1)) else {
            println!("{:28} {uv:7.2} (no proper value)", d.name);
            continue;
        };
        let gain = user_t - ms(bt);
        // Slope: mean |change| per grid unit over the neighbours of the user's value.
        let ui = su.iter().position(|x| (x.0 - uv).abs() < 1e-3);
        let slope = ui.map_or(f32::NAN, |i| {
            let nb: Vec<f32> = [i.wrapping_sub(1), i + 1]
                .iter()
                .filter_map(|&k| su.get(k))
                .filter(|x| x.1 < 1000.0)
                .map(|x| ms(x.1 - su[i].1) / (x.0 - su[i].0))
                .collect();
            if nb.is_empty() { f32::NAN } else { nb.iter().sum::<f32>() / nb.len() as f32 }
        });
        println!(
            "{:28} {uv:7.2} {bv:7.2} {gain:8.1} {slope:7.2} {:9.2} {:>14} {:>14}",
            d.name,
            (d.get)(&r.opt),
            window(su),
            window(so)
        );
        ranked.push((gain, d.name.to_string()));
    }
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!("\nranked by ms the user gains moving that part alone to its best:");
    for (g, n) in &ranked {
        println!("  {g:6.1}  {n}");
    }

    // Fixes in order: from the user's median, move one part at a time to the
    // coached flip's value, each time the one that gains most given the
    // fixes before it (single-part gains don't add up: some parts pay only
    // together).
    let run = Runner { spawn: c.spawn, controls: &controls, map: &map, cfg: &cfg, threads };
    let errors = robust::samples(200, robust::HUMAN, 99);
    let mean_ms = |p: &SpeedflipParams| run.robustness(p, &errors).mean_ms();
    println!(
        "\nfixes in order, centre (ms done exactly / mean under ±2 ticks ±5°): user median {:.1} / {:.1}",
        user_t,
        mean_ms(&user)
    );
    let mut cur = user;
    let mut todo: Vec<&Dim> = ds.iter().filter(|d| ((d.get)(&cur) - (d.get)(&r.opt)).abs() > 1e-3).collect();
    let mut prev = user_t;
    while !todo.is_empty() {
        let cands: Vec<SpeedflipParams> = todo
            .iter()
            .map(|d| {
                let mut q = cur;
                (d.set)(&mut q, (d.get)(&r.opt));
                q
            })
            .collect();
        let scores = run.objective(&cands, &[]);
        let k = (0..cands.len()).min_by(|&a, &b| scores[a].total_cmp(&scores[b])).unwrap();
        let d = todo.remove(k);
        let t = if scores[k] < 1000.0 { ms(scores[k]) } else { f32::NAN };
        println!(
            "  {:28} {:7.2} -> {:7.2}: {:.1} ({:+.1}) / {:.1}{}",
            d.name,
            (d.get)(&cur),
            (d.get)(&r.opt),
            t,
            t - prev,
            mean_ms(&cands[k]),
            if scores[k] < 1000.0 { "" } else { "  (not a clean speedflip yet)" }
        );
        cur = cands[k];
        if t.is_finite() {
            prev = t;
        }
    }

    // The proper-flip checks on the optimum and the user median.
    for (name, p) in [("user median", user), ("coached optimum", r.opt), ("fastest", r.fast)] {
        let frames = attempt(&arena, car, &p, &map);
        let m = analyze(&frames, &cfg);
        let l = m.landing.as_ref();
        println!(
            "{name}: dodge {:?} ({:+.1}° = stick {:+.1}° + roll {:+.0}), cancel {:?}, landing tick {:?} ({:.1}°), airborne {:?}, touch tick {:?} at {:.0} uu/s",
            m.dodge.map(|d| d.tick),
            m.dodge.map_or(0.0, |d| d.angle_deg),
            m.dodge.map_or(0.0, |d| d.stick_angle_deg),
            m.dodge.map_or(0.0, |d| d.roll),
            m.cancel.map(|c| c.ticks),
            l.map(|l| l.tick),
            l.map_or(0.0, |l| l.angle_deg),
            l.map(|l| l.airborne),
            m.contact.map(|c| c.tick),
            m.contact.map_or(0.0, |c| c.speed),
        );
    }

    if rlcal {
        let mut tests: Vec<(String, Spawn, SpeedflipParams)> = vec![("speedflip_user_median".into(), Spawn::Center, user)];
        for (c, r) in cases.iter().zip(&results) {
            tests.push((format!("speedflip_coach_{}_{}", c.spawn.name(), c.side.name()), c.spawn, r.opt));
        }
        emit_rlcal(&tests, &map, &controls);
    }
}

/// RLCal tests for `tests`: the script up to the landing, then RLCal's `aim
/// ball` (gain 3, the same law as the sim's `chase_steer`) to past the touch.
fn emit_rlcal(tests: &[(String, Spawn, SpeedflipParams)], map: &InputMap, controls: &rl_trainer::config::Controls) {
    for (name, spawn, p) in tests {
        let (arena, car) = kickoff_arena(*spawn, controls);
        let frames = attempt(&arena, car, p, map);
        let wheels = |k: usize| frames[k].car.wheels.iter().filter(|w| **w).count();
        let up = (0..frames.len()).find(|&k| wheels(k) == 0).unwrap_or(0);
        let land = (up..frames.len()).find(|&k| wheels(k) >= 3).map_or(frames.len(), |k| k + 1) as u32;
        let t = approach_ticks(&frames).unwrap_or(f32::NAN);
        println!("# {} flip. RocketSim: {:.1} ms to 200 uu from the ball, touch on tick {}.", p.side.name(), ms(t), frames.len() - 1);
        println!("# {}", p.code());
        println!("test {name}");
        println!("  kickoff {}", spawn.name());
        for (k, pad) in segments(&p.script(land)) {
            println!("{}", rlcal_seg(k, &pad, controls.controller_deadzone));
        }
        println!("  seg {}t throttle 1 boost aim ball gain 3", frames.len() as u32 - land + 60);
        println!("end\n");
    }
}

/// `--rlrec-out`: the centre kickoff's flips as recordings (see the module
/// docs), all from the same spawn, go and ball, and the comparisons.
fn write_compare_recordings(
    dir: &Path,
    median: &SpeedflipParams,
    flips: &[(usize, Found, Measured)],
    recs: &[Recording],
    map: &InputMap,
    cfg: &MetricsConfig,
) {
    use rl_trainer::labs::speedflip::{compare::Comparison, sim::TIMEOUT_TICKS};
    use rl_trainer::record::ghost::Alignment;

    let (spawn, side) = (Spawn::Center, Side::Left);
    let (arena, car) = kickoff_arena(spawn, map.controls());
    // The user's median as a script, with the go->jump tick searched (free
    // play has no kickoff timing): the in-game test `speedflip_user_median`.
    let med = SpeedflipParams { side, jump_tick: 30, steer: 0.0, steer_ticks: 0, ..*median };
    let (user, _) = optimize(&arena, car, med, map, cfg, 4, &prejump_dims(), &|_| true);

    // The user's own pad: the transplanted attempt with the median time.
    let mut timed: Vec<(f32, Vec<rl_trainer::input::ScriptPad>)> = flips
        .iter()
        .filter(|(_, f, _)| f.side == side)
        .map(|(i, f, _)| {
            let pads: Vec<_> = rlrec::pads_from_jump(&recs[*i], f, side)
                .into_iter()
                .map(|p| rl_trainer::input::ScriptPad { throttle: 1.0, reverse: 0.0, boost: true, ..p })
                .collect();
            let t = approach_ticks(&rlrec::transplant(&arena, car, &user, &pads, map)).unwrap_or(f32::INFINITY);
            (t, pads)
        })
        .collect();
    timed.sort_by(|a, b| a.0.total_cmp(&b.0));
    let attempt_script = timed.get(timed.len() / 2).map(|(_, pads)| {
        let mut s = user.script(user.jump_tick);
        s.extend_from_slice(pads);
        s.resize(TIMEOUT_TICKS as usize, rl_trainer::input::ScriptPad { throttle: 1.0, boost: true, ..Default::default() });
        s
    });

    let mut out: Vec<(&str, Recording)> = vec![
        ("user_median_center", rlrec::params_recording(spawn, &user, map)),
        ("coached_center", rlrec::params_recording(spawn, &coached(spawn, side), map)),
        ("fastest_center", rlrec::params_recording(spawn, &ideal(spawn, side), map)),
    ];
    if let Some(s) = attempt_script {
        out.push(("user_attempt_center", rlrec::kickoff_recording(spawn, &s, map)));
    }
    println!("\nuser median on the centre kickoff: {}", user.code());
    for (name, rec) in &out {
        let path = dir.join(format!("{name}.{}", record::EXTENSION));
        rec.save(&path).unwrap_or_else(|e| panic!("{e}"));
        println!("wrote {} ({} ticks)", path.display(), rec.ticks());
    }
    let get = |n: &str| out.iter().find(|(k, _)| *k == n).map(|(_, r)| r);
    for (a, b) in [("user_median_center", "coached_center"), ("user_attempt_center", "coached_center"), ("user_median_center", "fastest_center")] {
        if let (Some(ra), Some(rb)) = (get(a), get(b)) {
            println!("\n{}", Comparison::new(ra, a, rb, b, Alignment::at_go(ra, rb)).report());
        }
    }
}
