//! Rebuilds the stick inputs behind a stretch of play in a `.replay` whose
//! car and ball are sampled in step (`import.rs`): a replay has throttle,
//! steer, boost and dodges, but no pitch, yaw or roll.
//!
//! `replay_sticks <file.replay> <player> <from> <to> <name> [out.rlcal]`, from
//! the repo root. RocketSim starts from frame `from` (in the air) and is never
//! put back on the replay's path: the sticks, constant over each replay step,
//! are solved a few steps ahead to follow the car. Throttle and each dodge's
//! direction are the replay's; the ticks the boost and the dodges change on
//! are searched, because the replay's buttons lag its motion. The
//! replay's steer isn't fitted, so it checks the result.
//!
//! The output is an RLCal test of the whole stretch. It takes 1-2 minutes for
//! 5 s of play. Environment: KEEP (runs kept), THREADS, BALL_MISS and
//! TURN_MISS (the misses that count as 1), PROGRESS (print each step).

use rl_trainer::{
    import::{Replay, State, Step},
    record::{Ball, Car, V3},
    rlcal::{ScriptSeg, parse_script},
    rlcal_play::{Prepared, Settings, controls, prepare, simulate},
};
use rocketsim_rs::{cxx::UniquePtr, sim::{Arena, BallState, CarState}};
use std::{fmt::Write as _, sync::mpsc};

/// Steps solved together; the first is kept.
const AHEAD: usize = 3;
/// Runs kept after every step: touches magnify small misses, so many nearly
/// equal runs go into one and the ones closest to the replay come out.
const KEEP: usize = 64;
/// Of those, at most this many from one run.
const CHILDREN: usize = 3;
/// Inputs tried on from each run.
const TRIES: usize = 6;

fn sub(a: V3, b: V3) -> V3 {
    std::array::from_fn(|i| a[i] - b[i])
}
fn len(a: V3) -> f32 {
    a.iter().map(|x| x * x).sum::<f32>().sqrt()
}
/// The rotation from `a` to `b` (rows of axes) as a vector (rad, small angles).
fn turn(a: &[V3; 3], b: &[V3; 3]) -> V3 {
    let mut w = [0.0; 3];
    for (x, y) in a.iter().zip(b) {
        w[0] += 0.5 * (x[1] * y[2] - x[2] * y[1]);
        w[1] += 0.5 * (x[2] * y[0] - x[0] * y[2]);
        w[2] += 0.5 * (x[0] * y[1] - x[1] * y[0]);
    }
    w
}

/// One replay step's input: constant sticks, and the ticks things change on.
#[derive(Clone, Copy, Debug)]
struct Plan {
    /// Pitch, yaw, roll.
    stick: V3,
    /// Boost at the start, and the ticks it flips on (up to two).
    boost: (bool, u32, u32),
    throttle: f32,
    /// The tick of a dodge press.
    dodge: Option<u32>,
}

impl Plan {
    fn boosting(&self, t: u32) -> bool {
        self.boost.0 ^ (t >= self.boost.1) ^ (t >= self.boost.2)
    }
}

#[derive(Clone)]
struct Sim {
    prev_jump: bool,
}

fn seg(s: &Step, p: &Plan, t: u32) -> ScriptSeg {
    let mut g = ScriptSeg { ticks: Some(1), throttle: p.throttle, ..Default::default() };
    [g.pitch, g.yaw, g.roll] = p.stick;
    g.boost = p.boosting(t);
    if p.dodge == Some(t) {
        // RocketSim's flip_rel_torque is (-right, forward).
        let d = s.held[1].dodge_torque;
        (g.pitch, g.yaw, g.roll, g.jump) = (-d[1], -d[0], 0.0, true);
    }
    g
}

#[allow(clippy::too_many_arguments)]
/// Runs one step; `go` leaves the first tick without input, as RLCal does.
fn play(arena: &mut UniquePtr<Arena>, id: u32, set: Settings, sim: &mut Sim, s: &Step, p: &Plan, go: bool, mut out: Option<&mut Vec<ScriptSeg>>) -> (CarState, Ball) {
    for t in 0..s.ticks {
        let g = if go && t == 0 { ScriptSeg { ticks: Some(1), ..Default::default() } } else { seg(s, p, t) };
        let mut st = arena.pin_mut().get_car(id);
        st.boost = 100.0;
        arena.pin_mut().set_car(id, st).unwrap();
        let ball = arena.pin_mut().get_ball();
        let (c, _) = controls(&g, set, &st, &ball, sim.prev_jump);
        sim.prev_jump = c.jump;
        arena.pin_mut().set_car_controls(id, c).unwrap();
        arena.pin_mut().step(1);
        if let Some(o) = out.as_mut().filter(|_| !(go && t == 0)) {
            o.push(g);
        }
    }
    (arena.pin_mut().get_car(id), (&arena.pin_mut().get_ball()).into())
}

/// The run so far, to try inputs from: the car, the ball and the arena's tick.
#[derive(Clone)]
struct From {
    car: CarState,
    ball: BallState,
    tick: u64,
}

/// Puts `from` in a work arena, whose own tick count differs: the ball hit's
/// ticks (the extra impulse's cadence) move with it.
fn restore(work: &mut UniquePtr<Arena>, id: u32, from: &From) {
    let mut car = from.car;
    let now = work.get_tick_count();
    for t in [&mut car.ball_hit_info.tick_count_when_hit, &mut car.ball_hit_info.tick_count_when_extra_impulse_applied] {
        if *t <= from.tick {
            *t = (now + *t).saturating_sub(from.tick);
        }
    }
    work.pin_mut().set_car(id, car).unwrap();
    work.pin_mut().set_ball(from.ball);
}

/// A run up to some step.
#[derive(Clone)]
struct Run {
    at: From,
    sim: Sim,
    boosting: bool,
    plans: Vec<Plan>,
    cost: f32,
    /// Which run of the step before it came from.
    parent: usize,
}

struct Fit<'a> {
    /// The ball miss (uu, uu/s) that counts as 1.
    ball_miss: f32,
    /// The turn miss (rad) that counts as 1.
    turn_miss: f32,
    id: u32,
    set: Settings,
    steps: &'a [Step],
}

impl Fit<'_> {
    /// Weighted misses of the car at the end of each step.
    fn miss(&self, work: &mut UniquePtr<Arena>, from: &From, sim: &Sim, i: usize, plans: &[Plan], last: V3) -> Vec<f32> {
        restore(work, self.id, from);
        let mut sim = sim.clone();
        let (ball_miss, turn_miss) = (self.ball_miss, self.turn_miss);
        let mut e = Vec::new();
        let mut before = last;
        for (k, p) in plans.iter().enumerate() {
            let s = &self.steps[i + k];
            let (st, b) = play(work, self.id, self.set, &mut sim, s, p, i + k == 0, None);
            let c = Car::from(&st);
            let real = &s.car[1];
            let r = real.car(&s.held[1]);
            // Later steps' boost is a guess, so their position counts less.
            let w = if k == 0 { 1.0 } else { 0.3 };
            // Follow the ball, as a player would: once it is off the replay's
            // path, the car's path moves with it.
            let (dp, dv) = (sub(b.pos, s.ball[1].pos), sub(b.vel, s.ball[1].vel));
            e.extend(sub(sub(c.pos, real.pos), dp).map(|x| w * x / 0.3));
            e.extend(sub(sub(c.vel, real.vel), dv).map(|x| w * x / 3.0));
            // Nothing puts right a ball that left a touch wrong.
            e.extend(dp.map(|x| w * x / ball_miss));
            e.extend(dv.map(|x| w * x / ball_miss));
            e.extend(sub(c.ang_vel, real.ang_vel).map(|x| x / (5.0 * turn_miss)));
            e.extend(turn(&r.rot, &c.rot).map(|x| x / turn_miss));
            e.extend(sub(p.stick, before).map(|x| x * 0.1));
            before = p.stick;
        }
        e
    }

    #[allow(clippy::too_many_arguments)]
    /// Solve the sticks of `plans` (Levenberg-Marquardt); returns the cost.
    fn solve(&self, work: &mut UniquePtr<Arena>, from: &From, sim: &Sim, i: usize, plans: &mut [Plan], last: V3, iters: usize) -> f32 {
        let n = plans.len() * 3;
        let cost = |e: &[f32]| e.iter().map(|x| x * x).sum::<f32>();
        let mut e = self.miss(work, from, sim, i, plans, last);
        let mut c = cost(&e);
        let mut damp = 1e-2;
        for _ in 0..iters {
            let mut jac = vec![vec![0.0f32; e.len()]; n];
            for (j, col) in jac.iter_mut().enumerate() {
                let mut q = plans.to_vec();
                let x = &mut q[j / 3].stick[j % 3];
                let d = if *x > 0.0 { -0.06 } else { 0.06 };
                *x += d;
                for (a, (b, o)) in col.iter_mut().zip(self.miss(work, from, sim, i, &q, last).iter().zip(&e)) {
                    *a = (b - o) / d;
                }
            }
            let mut better = false;
            for _ in 0..4 {
                let mut a = vec![vec![0.0f64; n + 1]; n];
                for r in 0..n {
                    for q in 0..n {
                        a[r][q] = jac[r].iter().zip(&jac[q]).map(|(x, y)| f64::from(x * y)).sum();
                    }
                    a[r][r] = a[r][r] * (1.0 + damp) + 1e-3;
                    a[r][n] = -jac[r].iter().zip(&e).map(|(x, y)| f64::from(x * y)).sum::<f64>();
                }
                let dx = gauss(a);
                if dx.iter().any(|d| !d.is_finite()) {
                    return f32::MAX;
                }
                let mut q = plans.to_vec();
                for (j, d) in dx.iter().enumerate() {
                    let x = &mut q[j / 3].stick[j % 3];
                    *x = (*x + *d as f32).clamp(-1.0, 1.0);
                }
                let e2 = self.miss(work, from, sim, i, &q, last);
                let c2 = cost(&e2);
                if c2 < c * 0.999 {
                    plans.copy_from_slice(&q);
                    (e, c, better) = (e2, c2, true);
                    damp *= 0.2;
                    break;
                }
                damp *= 8.0;
            }
            if !better {
                break;
            }
        }
        c
    }

    /// The best inputs for step `i` after `run`, each played on.
    fn next(&self, work: &mut UniquePtr<Arena>, i: usize, parent: usize, run: &Run) -> Vec<Run> {
        let (steps, n, boosting) = (self.steps, self.steps.len(), run.boosting);
        let last = run.plans.last().map_or([0.0; 3], |p| p.stick);
        let h = AHEAD.min(n - i);
        let s = steps[i];
        let ticks = s.ticks;
        let mut found: Vec<(f32, Plan)> = Vec::new();
        // The boost flag near this step, and whether it could change here.
        let near = i.saturating_sub(1)..(i + 3).min(n);
        let may = steps[near].iter().any(|s| s.held.iter().any(|h| h.boosting != boosting));
        let mut boosts = vec![(boosting, ticks, ticks)];
        if may {
            boosts.extend((0..ticks).flat_map(|a| (a + 1..=ticks).map(move |b| (boosting, a, b))));
        }
        let mut throttles = vec![s.held[0].throttle];
        if (s.held[1].throttle - throttles[0]).abs() > 0.1 {
            throttles.push(s.held[1].throttle);
        }
        let press = |s: &Step| s.held[1].dodging && !s.held[0].dodging;
        let dodges: Vec<Option<u32>> = if press(&s) { (0..ticks).map(Some).collect() } else { vec![None] };
        // In a dodge small stick changes can do nothing (a pitch that doesn't
        // cancel it), so start from full deflections too; and in touches, for
        // variety.
        let mut starts = vec![last];
        if s.held.iter().any(|h| h.dodging) || run.at.car.wheels_on_ball.iter().any(|w| *w) {
            for pitch in [-1.0, 0.0, 1.0] {
                for roll in [-1.0, 0.0, 1.0] {
                    starts.push([pitch, 0.0, roll]);
                }
            }
        }
        let plan = |stick: V3, throttle: f32, dodge: Option<u32>, boost: (bool, u32, u32)| {
            let mut plans = vec![Plan { stick, boost, dodge, throttle }];
            for k in 1..h {
                // Later boost changes aren't known yet: follow the flag.
                let l = &steps[i + k];
                let was = plans[k - 1].boosting(steps[i + k - 1].ticks);
                let flip = if was == l.held[1].boosting { l.ticks } else { 0 };
                plans.push(Plan { stick, boost: (was, flip, l.ticks), dodge: press(l).then_some(l.ticks / 2), throttle: l.held[0].throttle });
            }
            plans
        };
        let e2 = |e: Vec<f32>| e.iter().map(|x| x * x).sum::<f32>();
        for (n_start, start) in starts.into_iter().enumerate() {
            // Solve the sticks once, then only for the buttons that do best
            // with those sticks.
            let mut warm = plan(start, throttles[0], dodges[dodges.len() / 2], boosts[0]);
            self.solve(work, &run.at, &run.sim, i, &mut warm, last, if n_start == 0 { 8 } else { 4 });
            let mut tries: Vec<(f32, Vec<Plan>)> = Vec::new();
            for &throttle in &throttles {
                for &dodge in &dodges {
                    // The other starts try the sticks only, not every boost change.
                    for &boost in &boosts[..if n_start == 0 { boosts.len() } else { 1 }] {
                        let mut plans = plan(start, throttle, dodge, boost);
                        plans.iter_mut().zip(&warm).for_each(|(p, w)| p.stick = w.stick);
                        tries.push((e2(self.miss(work, &run.at, &run.sim, i, &plans, last)), plans));
                    }
                }
            }
            tries.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (_, mut plans) in tries.into_iter().take(if n_start == 0 { TRIES } else { 1 }) {
                let c = self.solve(work, &run.at, &run.sim, i, &mut plans, last, 5);
                found.push((c, plans[0]));
            }
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        found.truncate(TRIES);
        found
            .into_iter()
            .map(|(cost, plan)| {
                restore(work, self.id, &run.at);
                let mut sim = run.sim.clone();
                play(work, self.id, self.set, &mut sim, &s, &plan, i == 0, None);
                let at = From { car: work.pin_mut().get_car(self.id), ball: work.pin_mut().get_ball(), tick: work.get_tick_count() };
                let mut plans = run.plans.clone();
                plans.push(plan);
                Run { at, sim, boosting: plan.boosting(ticks), plans, cost, parent }
            })
            .collect()
    }
}

/// Gaussian elimination with pivoting on an augmented matrix.
fn gauss(mut a: Vec<Vec<f64>>) -> Vec<f64> {
    let n = a.len();
    for c in 0..n {
        let p = (c..n).max_by(|&x, &y| a[x][c].abs().total_cmp(&a[y][c].abs())).unwrap();
        a.swap(c, p);
        let row = a[c].clone();
        for (r, line) in a.iter_mut().enumerate() {
            if r != c {
                let k = line[c] / row[c];
                line.iter_mut().zip(&row).for_each(|(x, y)| *x -= k * y);
            }
        }
    }
    (0..n).map(|r| a[r][n] / a[r][r]).collect()
}

/// The rotation an RLCal test takes: degrees of pitch, yaw, roll.
fn rotator(r: [V3; 3]) -> V3 {
    let deg = |x: f32| x.to_degrees();
    [deg(r[0][2].clamp(-1.0, 1.0).asin()), deg(r[0][1].atan2(r[0][0])), deg((-r[1][2]).atan2(r[2][2]))]
}

fn body(s: &State) -> String {
    let j = |v: V3| v.map(|x| format!("{x:.4}")).join(" ");
    format!("vel {} angvel {}", j(s.vel), j(s.ang_vel))
}

fn main() -> Result<(), String> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [file, player, from, to, name, rest @ ..] = &a[..] else {
        return Err("replay_sticks <file.replay> <player> <from> <to> <name> [out.rlcal]".into());
    };
    let num = |x: &str| x.parse::<usize>().map_err(|e| format!("{x}: {e}"));
    let (from, to) = (num(from)?, num(to)?);
    let dir = std::env::var("RL_MESH_DIR").unwrap_or_else(|_| "collision_meshes".to_owned());
    rocketsim_rs::init(Some(&dir), true);
    let replay = Replay::parse(&std::fs::read(file).map_err(|e| format!("reading {file}: {e}"))?)?;
    let all = replay.steps(player).ok_or("no such player, or not sampled in step")?;
    let mut steps: Vec<Step> = Vec::new();
    let mut gaps = Vec::new();
    for s in all.into_iter().filter(|s| (from..=to).contains(&s.frame)) {
        // A step with a hit in it has no known length (filled in below).
        if let Some(p) = steps.last().filter(|p| p.frame + 2 == s.frame) {
            let mut g = *p;
            g.frame += 1;
            (g.car, g.ball, g.held) = ([p.car[1], s.car[0]], [p.ball[1], s.ball[0]], [p.held[1], s.held[0]]);
            g.ticks = 0;
            gaps.push(steps.len());
            steps.push(g);
        }
        steps.push(s);
    }
    // 22 samples a second: any 11 steps in a row take 60 ticks.
    for &i in &gaps {
        let near = steps.get(i.saturating_sub(5)..i + 6).filter(|n| n.len() == 11).ok_or("a hit too near the end")?;
        steps[i].ticks = 60 - near.iter().map(|s| s.ticks).sum::<u32>();
    }
    let s0 = steps.first().ok_or("no steps in that range")?;
    let c0 = s0.car[0].car(&s0.held[0]);
    let j = |v: V3| v.map(|x| format!("{x:.4}")).join(" ");
    let head = format!(
        "test {name}\n  input air_sensitivity 1 steering_sensitivity 1 dodge_threshold 0.5\n  car {} rot {} {}\n  carflags jumped doublejumped\n  ball {} {}\n  settle 0.5\n",
        j(s0.car[0].pos), j(rotator(c0.rot)), body(&s0.car[0]), j(s0.ball[0].pos), body(&s0.ball[0]),
    );
    let stub = parse_script(&format!("{head}  seg 1t\nend\n"))?.remove(0);
    let set = Settings::default().for_test(&stub);
    let (tx, rx) = mpsc::channel();
    let env = |k: &str, d: f32| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let (keep, ball_miss, turn_miss) = (env("KEEP", KEEP as f32) as usize, env("BALL_MISS", 1.0), env("TURN_MISS", 0.04));
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().saturating_sub(4).clamp(1, 12)).min(env("THREADS", 12.0) as usize);
    let runs = std::thread::scope(|scope| {
        let mut workers = Vec::new();
        for _ in 0..threads {
            let (to, tasks) = mpsc::channel::<(usize, usize, Run)>();
            let (tx, steps, stub) = (tx.clone(), &steps, &stub);
            scope.spawn(move || {
                let p: Prepared = prepare(stub, Settings::default());
                let (mut work, id) = p.start(stub);
                let fit = Fit { ball_miss, turn_miss, id, set, steps };
                for (i, k, run) in tasks {
                    if tx.send(fit.next(&mut work, i, k, &run)).is_err() {
                        break;
                    }
                }
            });
            workers.push(to);
        }
        let p: Prepared = prepare(&stub, Settings::default());
        let (mut arena, id) = p.start(&stub);
        let at = From { car: arena.pin_mut().get_car(id), ball: arena.pin_mut().get_ball(), tick: arena.get_tick_count() };
        let t0 = std::time::Instant::now();
        let mut runs = vec![Run { at, sim: Sim { prev_jump: false }, boosting: s0.held[0].boosting, plans: Vec::new(), cost: 0.0, parent: 0 }];
        for (i, step) in steps.iter().enumerate() {
            let n = runs.len();
            for (k, run) in runs.drain(..).enumerate() {
                workers[k % threads].send((i, k, run)).expect("a worker");
            }
            runs = (0..n).flat_map(|_| rx.recv().expect("a worker")).collect();
            runs.sort_by(|a: &Run, b| a.cost.total_cmp(&b.cost));
            let mut children = vec![0; n];
            let mut kept: Vec<Run> = Vec::new();
            for r in runs.drain(..) {
                let same = |q: &Run| {
                    let (a, b, x, y) = (Car::from(&q.at.car), Car::from(&r.at.car), Ball::from(&q.at.ball), Ball::from(&r.at.ball));
                    len(sub(a.pos, b.pos)) < 0.02 && len(sub(a.vel, b.vel)) < 0.2 && len(sub(a.ang_vel, b.ang_vel)) < 0.01 && len(sub(x.vel, y.vel)) < 0.2
                };
                if kept.len() < keep && children[r.parent] < CHILDREN && !kept.iter().any(same) {
                    children[r.parent] += 1;
                    kept.push(r);
                }
            }
            runs = kept;
            if std::env::var_os("PROGRESS").is_some() {
                eprintln!("{} {:?} {n} runs, best {:.1}", step.frame, t0.elapsed(), runs[0].cost);
            }
        }
        runs
    });
    // The runs above put the car and ball back before every try; play the best
    // straight through, and keep the one that ends closest.
    let p: Prepared = prepare(&stub, Settings::default());
    let mut best: Option<(f32, String, Vec<ScriptSeg>)> = None;
    for run in &runs {
        let (mut arena, id) = p.start(&stub);
        let mut sim = Sim { prev_jump: false };
        let mut segs = Vec::new();
        let mut table = String::new();
        let (mut tick, mut total) = (0, 0.0);
        for (i, (s, plan)) in steps.iter().zip(&run.plans).enumerate() {
            let (st, b) = play(&mut arena, id, set, &mut sim, s, plan, i == 0, Some(&mut segs));
            let c = Car::from(&st);
            tick += s.ticks;
            let real = s.car[1].car(&s.held[1]);
            let on = st.wheels_on_ball.iter().filter(|w| **w).count();
            let e = [sub(c.pos, s.car[1].pos), sub(c.vel, s.car[1].vel), sub(c.ang_vel, s.car[1].ang_vel), sub(b.pos, s.ball[1].pos), sub(b.vel, s.ball[1].vel)].map(len);
            total += e[0] + e[3];
            let _ = writeln!(
                table,
                "{} {tick:4}  {:6.2} {:6.1} {:5.2} {:5.1} | {:6.1} {:6.1} | {:5.2} {:5.2} {:5.2} | {:5.2}{}{}{}{}",
                s.frame + 1, e[0], e[1], e[2], len(turn(&real.rot, &c.rot)).to_degrees(), e[3], e[4],
                plan.stick[0], plan.stick[1], plan.stick[2], s.held[1].steer,
                if plan.boosting(s.ticks) { " boost" } else { "" },
                plan.dodge.map_or(String::new(), |d| format!(" dodge at {}", tick - s.ticks + d)),
                if on > 0 { format!(" {on} wheels on ball") } else { String::new() },
                if s.reset { " (reset near here)" } else { "" },
            );
        }
        if best.as_ref().is_none_or(|b| total < b.0) {
            best = Some((total, table, segs));
        }
    }
    let (_, table, segs) = best.ok_or("no run")?;
    println!("frame tick  pos uu  vel uu/s  spin  turn deg | ball pos  vel | pitch yaw roll | steer in the replay");
    print!("{table}");
    let mut text = head;
    let mut k = 0;
    while k < segs.len() {
        let same = |a: &ScriptSeg, b: &ScriptSeg| (a.throttle, a.pitch, a.yaw, a.roll, a.boost, a.jump) == (b.throttle, b.pitch, b.yaw, b.roll, b.boost, b.jump);
        let m = segs[k..].iter().take_while(|g| same(g, &segs[k])).count();
        let g = &segs[k];
        let _ = writeln!(text, "  seg {m}t throttle {:.4} pitch {:.4} yaw {:.4} roll {:.4}{}{}", g.throttle, g.pitch, g.yaw, g.roll, if g.boost { " boost" } else { "" }, if g.jump { " jump" } else { "" });
        k += m;
    }
    text += "  seg 150t\nend\n";
    if let Some(out) = rest.first() {
        std::fs::write(out, &text).map_err(|e| format!("writing {out}: {e}"))?;
    }
    let run = simulate(&parse_script(&text)?.remove(0), Settings::default());
    println!("as a test: resets at ticks {:?}, goal {:?}", rl_trainer::rlcal_play::reset_ticks(&run), run.ticks.iter().position(|t| t.scored));
    Ok(())
}
