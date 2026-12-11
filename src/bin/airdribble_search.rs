//! Search open-loop RLCal input scripts for an air dribble into a flip reset
//! (and, for the ground variants, a reset flip into the ball and a goal),
//! in RocketSim, played exactly as `rlcal_sim` and the plugin play a test
//! (rl_trainer::rlcal_play). Writes the best script as an RLCal test.
//!
//! The candidate is a start state (chosen by the variant, some of it
//! searched) plus a list of constant-input segments in ticks, then the
//! reset's use (a dodge or a double jump) and a tail. Search: parallel
//! hill climbers with restarts (mutating one segment's stick, boost, length
//! or splitting/merging segments), scored lexicographically by phase: touches
//! in the dribble, the reset (3 or 4 wheels, quickly after the wheels
//! arrive, no hitbox on that tick), the dodge touching the ball, the goal
//! with no ball-world contact after the first touch, and the goal margin.
//! Then a robustness stage scores each candidate by its phases under
//! perturbations: every segment boundary moved ±1 tick, and the start state
//! moved ±1 uu / ±1 uu/s.
//!
//! `cargo run --release --bin airdribble_search -- <variant> [--secs S] [--seed N] [--out F] [--from F]`
//! Variants: see `Variant::from_name`. `--from F` starts from a test in an
//! RLCal file (named as the variant's test) instead of random segments;
//! `--check F` only prints the robustness of the variant's test in F.

use rl_trainer::rlcal::{ScriptBody, ScriptSeg, ScriptTest, parse_script};
use rl_trainer::rlcal_play::{Perturb, Prepared, Run, Settings, arr, dot, norm, play, play_in, play_policy, prepare, reset_ticks, simulate, sub};
use rocketsim_rs::{cxx::UniquePtr, sim::Arena};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MESH_DIR: &str = "collision_meshes";
const BALL_R: f32 = 91.25;
/// The goal mouth (uu): half width and height of the posts and crossbar.
const GOAL_HALF_W: f32 = 892.755;
const GOAL_H: f32 = 642.775;
const GOAL_Y: f32 = 5120.0;
/// A dribble touch or a reset counts with the ball above this (uu).
const AIR_Z: f32 = 300.0;
/// The pop: the ball this high after the first touch; from then on it must
/// not touch the world.
const POP_Z: f32 = 200.0;
/// A reset counts with the ball above this (a real air dribble, not a
/// skim over the floor).
const RESET_Z: f32 = 450.0;
/// The same from the ground (the dribble from a pop is lower).
const AIR_Z_GROUND: f32 = 250.0;
const RESET_Z_GROUND: f32 = 350.0;
/// The reset flip's touch must meet the ball at least this far from the
/// goal line (uu) for its goal to count.
const MIN_SHOT_DIST: f32 = 500.0;

// ------------------------------------------------------------------ simulation

/// A thread's simulator: the settle for the current start positions (redone
/// when they change) and a reused arena.
struct Sim {
    key: [f32; 6],
    prep: Prepared,
    work: UniquePtr<Arena>,
    exact: bool,
}

impl Sim {
    fn new(v: &Variant, c: &Cand) -> Sim {
        let prep = prepare(&c.test(&v.name), Settings::default());
        let work = prep.workspace();
        Sim { key: Self::key_of(c), prep, work, exact: false }
    }
    fn key_of(c: &Cand) -> [f32; 6] {
        [c.car.pos[0], c.car.pos[1], c.car.pos[2], c.ball.pos[0], c.ball.pos[1], c.ball.pos[2]]
    }
    fn run(&mut self, v: &Variant, c: &Cand, d: &Perturb) -> Run {
        if Self::key_of(c) != self.key {
            let exact = self.exact;
            *self = Sim::new(v, c);
            self.exact = exact;
        }
        let t = c.test(&v.name);
        if self.exact { play(&self.prep, &t, d) } else { play_in(&mut self.work, &self.prep, &t, d) }
    }
}

// ------------------------------------------------------------------ rng

#[derive(Clone)]
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn f(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f()
    }
    fn int(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn gauss(&mut self) -> f32 {
        let (u, v) = (self.f().max(1e-7), self.f());
        (-2.0 * u.ln()).sqrt() * (std::f32::consts::TAU * v).cos()
    }
    fn chance(&mut self, p: f32) -> bool {
        self.f() < p
    }
}

// ------------------------------------------------------------------ candidate

#[derive(Clone, Debug, PartialEq)]
struct Seg {
    ticks: u32,
    throttle: f32,
    pitch: f32,
    yaw: f32,
    roll: f32,
    boost: bool,
    jump: bool,
}

impl Seg {
    fn script(&self) -> ScriptSeg {
        ScriptSeg {
            ticks: Some(self.ticks),
            throttle: self.throttle,
            pitch: self.pitch,
            yaw: self.yaw,
            roll: self.roll,
            boost: self.boost,
            jump: self.jump,
            aim_gain: 3.0,
            ..Default::default()
        }
    }
    fn line(&self) -> String {
        let mut s = format!("  seg {}t", self.ticks);
        for (k, x) in [("throttle", self.throttle), ("pitch", self.pitch), ("yaw", self.yaw), ("roll", self.roll)] {
            if x != 0.0 {
                s += &format!(" {k} {}", fmt_num(x));
            }
        }
        if self.boost {
            s += " boost";
        }
        if self.jump {
            s += " jump";
        }
        s
    }
}

fn fmt_num(x: f32) -> String {
    let s = format!("{x:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// Stick values on a 0.05 grid.
fn grid(x: f32) -> f32 {
    ((x.clamp(-1.0, 1.0) * 20.0).round() / 20.0).clamp(-1.0, 1.0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Use {
    /// A dodge (stick pitch, yaw) on the jump press.
    Dodge { pitch: f32, yaw: f32 },
    /// A plain jump (stick centred): a double jump.
    DoubleJump,
    /// Nothing (the near-miss control: a dodge press still checks no reset).
    None,
}

#[derive(Clone, Debug)]
struct Cand {
    car: ScriptBody,
    ball: ScriptBody,
    flags_jumped: bool,
    /// `boost N` (tracked from N) or refilled every tick.
    boost: Option<f32>,
    segs: Vec<Seg>,
    /// Segments after `segs` that come after the reset: the wait before the
    /// use (ticks of straight flight with the last stick, boost off).
    wait: Seg,
    use_: Use,
    tail: u32,
}

impl Cand {
    fn test(&self, name: &str) -> ScriptTest {
        let mut segs: Vec<ScriptSeg> = self.segs.iter().map(Seg::script).collect();
        if self.wait.ticks > 0 {
            segs.push(self.wait.script());
        }
        match self.use_ {
            Use::Dodge { pitch, yaw } => {
                segs.push(Seg { ticks: 1, throttle: 0.0, pitch, yaw, roll: 0.0, boost: false, jump: true }.script());
                segs.push(Seg { ticks: self.tail, throttle: 0.0, pitch, yaw, roll: 0.0, boost: false, jump: false }.script());
            }
            Use::DoubleJump => {
                segs.push(Seg { ticks: 3, throttle: 0.0, pitch: 0.0, yaw: 0.0, roll: 0.0, boost: false, jump: true }.script());
                segs.push(Seg { ticks: self.tail, throttle: 0.0, pitch: 0.0, yaw: 0.0, roll: 0.0, boost: false, jump: false }.script());
            }
            Use::None => {
                segs.push(Seg { ticks: 1, throttle: 0.0, pitch: -1.0, yaw: 0.0, roll: 0.0, boost: false, jump: true }.script());
                segs.push(Seg { ticks: self.tail, throttle: 0.0, pitch: -1.0, yaw: 0.0, roll: 0.0, boost: false, jump: false }.script());
            }
        }
        ScriptTest {
            name: name.to_owned(),
            car: self.car,
            ball: self.ball,
            settle: 1.5,
            segments: segs,
            input: Vec::new(),
            boost: self.boost,
            flag_jumped: self.flags_jumped,
            flag_double_jumped: self.flags_jumped,
            car2: None,
            car2_input: ScriptSeg::default(),
        }
    }

    /// Ticks to the use's jump press (the first tick of the use segment).
    fn use_tick(&self) -> u32 {
        1 + self.segs.iter().map(|s| s.ticks).sum::<u32>() + self.wait.ticks
    }

    fn total_ticks(&self) -> u32 {
        self.use_tick() + if self.use_ == Use::DoubleJump { 3 } else { 1 } + self.tail
    }
}

fn body_line(kw: &str, b: &ScriptBody) -> String {
    let t = |a: [f32; 3]| a.iter().map(|x| fmt_num(*x)).collect::<Vec<_>>().join(" ");
    let mut s = format!("  {kw} {}", t(b.pos));
    if b.rot != [0.0; 3] {
        s += &format!(" rot {}", t(b.rot));
    }
    if b.vel != [0.0; 3] {
        s += &format!(" vel {}", t(b.vel));
    }
    if b.angvel != [0.0; 3] {
        s += &format!(" angvel {}", t(b.angvel));
    }
    s
}

// ------------------------------------------------------------------ variants

#[derive(Clone, Copy, Debug, PartialEq)]
enum ResetGoal {
    /// At least this many wheels on the reset tick (4: all four).
    Wheels(usize),
    /// Exactly 3 wheels at most on the ball throughout (never 4), and a reset.
    Three,
    /// Wheels graze with at most 2, no reset.
    NearMiss,
}

#[derive(Clone, Debug)]
struct Variant {
    name: String,
    ground: bool,
    touches: usize,
    reset: ResetGoal,
    /// The use: dodge into the ball (true) or just any flip/double jump.
    use_must_hit: bool,
    use_kind: UseKind,
    /// Ticks between the reset and the use's press (min, max).
    wait: (u32, u32),
    goal: bool,
    max_ticks: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum UseKind {
    Dodge,
    DoubleJump,
    None,
}

impl Variant {
    fn from_name(n: &str) -> Option<Variant> {
        let mut v = Variant {
            name: n.to_owned(),
            ground: false,
            touches: 3,
            reset: ResetGoal::Wheels(4),
            use_must_hit: true,
            use_kind: UseKind::Dodge,
            wait: (1, 40),
            goal: false,
            max_ticks: 540,
        };
        match n {
            // From a pop on the ground: dribble, reset, dodge, goal.
            "airdribble_reset_ground_goal" => {
                v.ground = true;
                v.touches = 2;
                v.reset = ResetGoal::Wheels(3);
                v.goal = true;
                // Room for a dribble of ~500 ticks, the dodge and its tail.
                v.max_ticks = 640;
            }
            "airdribble_reset_ground_4w" => {
                v.ground = true;
                v.touches = 2;
                v.reset = ResetGoal::Wheels(4);
                v.goal = false;
            }
            // Mid-air start, ball on the nose.
            "airdribble_reset_4w" => {}
            "airdribble_reset_3w" => v.reset = ResetGoal::Three,
            "airdribble_reset_dodge" => {
                v.reset = ResetGoal::Wheels(3);
                v.wait = (1, 12);
            }
            "airdribble_reset_held" => {
                v.reset = ResetGoal::Wheels(3);
                v.use_must_hit = false;
                v.wait = (175, 185);
                v.max_ticks = 600;
            }
            "airdribble_reset_dj" => {
                v.reset = ResetGoal::Wheels(3);
                v.use_kind = UseKind::DoubleJump;
                v.use_must_hit = false;
                v.wait = (5, 30);
            }
            "airdribble_reset_graze" => {
                v.reset = ResetGoal::NearMiss;
                v.use_kind = UseKind::None;
                v.use_must_hit = false;
            }
            _ => return None,
        }
        Some(v)
    }
}

// ------------------------------------------------------------------ evaluation

/// What a run achieved, phase by phase.
#[derive(Clone, Debug, Default)]
struct Outcome {
    score: f32,
    touches: Vec<usize>,
    reset: Option<usize>,
    reset_wheels: usize,
    reset_hitbox: bool,
    /// Ticks the wheels were on the ball before the reset tick (in that
    /// contact).
    reset_lead: usize,
    max_wheels: usize,
    max_wheels_before_reset: usize,
    use_tick: usize,
    use_flip: bool,
    use_dj: bool,
    use_hit: Option<usize>,
    use_dv: f32,
    world_contact: Option<usize>,
    goal: Option<usize>,
    margin: f32,
    // Phase flags for the robustness stage.
    ok_touches: bool,
    ok_reset: bool,
    ok_use: bool,
    ok_goal: bool,
}

fn evaluate(v: &Variant, c: &Cand, run: &Run) -> Outcome {
    let mut o = Outcome::default();
    let ticks = &run.ticks;
    let use_tick = c.use_tick() as usize;
    o.use_tick = use_tick;
    // Touches: hitbox contact groups (a new one after 4+ ticks without).
    let mut last_hit: Option<usize> = None;
    for (i, t) in ticks.iter().enumerate() {
        if t.hit {
            if last_hit.is_none_or(|l| i > l + 4) {
                o.touches.push(i);
            }
            last_hit = Some(i);
        }
    }
    let first_touch = o.touches.first().copied();
    let resets = reset_ticks(run);
    // A reset in the air: the ball well off the floor.
    o.reset = resets.iter().copied().find(|r| *r < use_tick && ticks[*r].ball0.pos.z > if v.ground { RESET_Z_GROUND } else { RESET_Z });
    o.max_wheels = ticks.iter().take(use_tick).map(|t| t.wheels_on_ball()).max().unwrap_or(0);
    let reset_end = o.reset.unwrap_or(use_tick);
    o.max_wheels_before_reset = ticks.iter().take(reset_end + 1).map(|t| t.wheels_on_ball()).max().unwrap_or(0);
    if let Some(r) = o.reset {
        o.reset_wheels = ticks[r].wheels_on_ball();
        o.reset_hitbox = ticks[r].hit;
        let mut k = r;
        while k > 0 && ticks[k - 1].wheels_on_ball() > 0 {
            k -= 1;
        }
        o.reset_lead = r - k;
    }
    // World contact after the first touch (only matters for the goal).
    // From the pop: the first tick after the first touch with the ball off
    // the floor (a ball rolled up the nose touches both for a while).
    // No pop (the ball never gets 200 uu up) counts as contact at the touch.
    if let Some(f) = first_touch {
        match (f..ticks.len()).find(|&i| ticks[i].ball1.pos.z > POP_Z) {
            Some(pop) => {
                o.world_contact = ticks.iter().enumerate().skip(pop).find(|(_, t)| t.ball_world()).map(|(i, _)| i)
            }
            None => o.world_contact = Some(f),
        }
    }
    // The car must stay off the world after leaving the ground, too: a
    // ground touch would reset the flip without the ball.
    let end = use_tick.min(ticks.len());
    let takeoff = (first_touch.unwrap_or(0)..end).find(|&i| !ticks[i].car1.wheels_have_world_contact && !ticks[i].car1.is_on_ground);
    let car_landed = takeoff.and_then(|k| (k + 1..end).find(|&i| ticks[i].car1.wheels_have_world_contact || ticks[i].car1.world_contact.has_contact));
    if use_tick < ticks.len() {
        let t = &ticks[use_tick];
        o.use_flip = t.car1.has_flipped && !t.car0.has_flipped;
        o.use_dj = t.car1.has_double_jumped && !t.car0.has_double_jumped;
        o.use_hit = ticks.iter().enumerate().skip(use_tick).take(45).find(|(_, t)| t.hit).map(|(i, _)| i);
        if let Some(h) = o.use_hit {
            // The ball's speed change over the dodge touch's contact group.
            let mut e = h;
            while e + 1 < ticks.len() && ticks[e + 1].hit {
                e += 1;
            }
            o.use_dv = norm(sub(arr(ticks[e].ball1.vel), arr(ticks[h].ball0.vel)));
        }
    }
    o.goal = ticks.iter().position(|t| t.scored);
    if let Some(g) = o.goal {
        // Where it crossed the goal line (y = 5120).
        let k = (1..=g).rev().find(|&k| ticks[k].ball0.pos.y < GOAL_Y).unwrap_or(g);
        let b = &ticks[k].ball1;
        o.margin = (GOAL_HALF_W - b.pos.x.abs() - BALL_R).min(GOAL_H - b.pos.z - BALL_R);
    }

    // ---- score
    let mut s = 0.0;
    // Dribble touches: in the air (ball above AIR_Z, car off the world).
    let n_t = o
        .touches
        .iter()
        .filter(|t| **t < reset_end && ticks[**t].ball0.pos.z > if v.ground { AIR_Z_GROUND } else { AIR_Z } && !ticks[**t].car0.wheels_have_world_contact)
        .count();
    s += 100.0 * n_t.min(v.touches + 1) as f32;
    // A goal before the reset flip's touch (the dribble carried it in) is
    // a miss: in game the ball explodes there.
    // So is a dodge touch with the ball already at the goal mouth: the shot
    // has to come from the reset flip, at least MIN_SHOT_DIST out.
    let carried = o.use_hit.is_some_and(|h| ticks[h].ball0.pos.y > GOAL_Y - MIN_SHOT_DIST);
    if o.goal.is_some_and(|g| carried || o.use_hit.is_none_or(|h| g <= h)) {
        s -= 1500.0;
        o.goal = None;
    }
    o.ok_touches = n_t >= v.touches;
    // Keep the ball near the car through the dribble: ticks before the reset
    // (or the use) with the ball within 260 uu.
    let near = ticks
        .iter()
        .take(reset_end)
        .skip(first_touch.unwrap_or(reset_end))
        .filter(|t| norm(sub(arr(t.ball1.pos), arr(t.car1.pos))) < 260.0)
        .count();
    s += 0.5 * near.min(240) as f32;
    if car_landed.is_some() {
        s -= 300.0;
        o.ok_touches = false;
    }
    // The ball off the world from the pop (or the start) to the use.
    if o.world_contact.is_some_and(|w| w < use_tick) {
        s -= 300.0;
        o.ok_touches = false;
    }
    if !o.ok_touches {
        o.score = s;
        return o;
    }
    // Reset point: the ball's centre about 100 uu below the car's origin
    // along its up axis, i.e. on the wheels.
    let reset_dist = |from: usize, to: usize| {
        ticks
            .iter()
            .take(to)
            .skip(from)
            .map(|t| {
                let target: Vec<f32> = (0..3).map(|k| arr(t.car1.pos)[k] - arr(t.car1.rot_mat.up)[k] * 100.0).collect();
                norm(sub(arr(t.ball1.pos), [target[0], target[1], target[2]]))
            })
            .fold(f32::MAX, f32::min)
    };
    let after_touches = o.touches.get(v.touches - 1).copied().unwrap_or(0);
    match v.reset {
        ResetGoal::NearMiss => {
            // Wheels graze with exactly 2 (some tick with 2), never a reset.
            let two = ticks.iter().take(use_tick).filter(|t| t.wheels_on_ball() == 2).count();
            if o.reset.is_none() && o.max_wheels == 2 && two > 0 {
                s += 1000.0 + 20.0 * two.min(5) as f32;
                o.ok_reset = true;
            } else if o.reset.is_none() && o.max_wheels < 2 {
                s -= reset_dist(after_touches, use_tick);
            } else {
                s += 200.0;
            }
            // The press must do nothing (no flip): checked, not scored.
            o.ok_use = !o.use_flip && !o.use_dj;
            o.score = s;
            return o;
        }
        _ => {
            let Some(_) = o.reset else {
                s -= reset_dist(after_touches, use_tick);
                o.score = s;
                return o;
            };
            let wheels_ok = match v.reset {
                ResetGoal::Wheels(n) => o.reset_wheels >= n,
                ResetGoal::Three => o.max_wheels_before_reset == 3 && o.max_wheels <= 3,
                ResetGoal::NearMiss => unreachable!(),
            };
            s += 1000.0;
            if wheels_ok {
                s += 300.0;
            }
            s += 50.0 * o.reset_wheels as f32;
            if !o.reset_hitbox {
                s += 100.0;
            }
            // Quick: the reset on the first or second tick of wheel contact.
            s -= 40.0 * o.reset_lead.saturating_sub(1) as f32;
            // Short wheel contact: in game the wheels push the ball (about
            // 1.4 uu/s per wheel per tick, RocketSim 0), so a long contact
            // after the reset plays differently there.
            let r0 = o.reset.unwrap();
            let held = (r0..use_tick.min(ticks.len())).filter(|&i| ticks[i].wheels_on_ball() > 0).count();
            s -= 3.0 * held.saturating_sub(8) as f32;
            // Out of the dribble: the reset within 0.75 s of the last touch.
            let r = o.reset.unwrap();
            let gap = o.touches.iter().filter(|t| **t < r).max().map_or(r, |t| r - t);
            s -= 5.0 * gap.saturating_sub(90) as f32;
            o.ok_reset = wheels_ok && o.reset_lead <= 2 && gap <= 120;
        }
    }
    if !o.ok_reset {
        o.score = s;
        return o;
    }
    let r = o.reset.unwrap();
    // The use.
    let used = match v.use_kind {
        UseKind::Dodge => o.use_flip,
        UseKind::DoubleJump => o.use_dj,
        UseKind::None => true,
    };
    // The flip must be the ball's: no landing between the reset and the use.
    let landed = (r + 1..use_tick.min(ticks.len())).any(|i| ticks[i].car1.wheels_have_world_contact);
    if !used || landed {
        o.score = s;
        return o;
    }
    s += 300.0;
    if v.use_must_hit {
        match o.use_hit {
            Some(_) => {
                s += 700.0 + o.use_dv.min(2500.0) * 0.1;
                o.ok_use = true;
            }
            None => {
                let d = ticks
                    .iter()
                    .skip(use_tick)
                    .take(45)
                    .map(|t| norm(sub(arr(t.ball1.pos), arr(t.car1.pos))))
                    .fold(f32::MAX, f32::min);
                s -= d;
            }
        }
    } else {
        o.ok_use = true;
        s += 700.0;
    }
    let _ = r;
    if !(v.goal && o.ok_use) {
        o.score = s;
        return o;
    }
    // Goal, with no ball-world contact before it.
    let clean = match (o.world_contact, o.goal) {
        (None, Some(_)) => true,
        (Some(w), Some(g)) => w > g,
        _ => false,
    };
    if clean {
        s += 2000.0 + 2.0 * o.margin.clamp(-100.0, 200.0);
        o.ok_goal = o.margin > 0.0;
    } else {
        // Shaping: how close the ball's path gets to the goal mouth's centre
        // before it hits the world.
        let hit = o.use_hit.unwrap_or(use_tick);
        let stop = o.world_contact.unwrap_or(ticks.len()).min(ticks.len());
        let d = ticks
            .iter()
            .take(stop)
            .skip(hit)
            .map(|t| norm(sub(arr(t.ball1.pos), [0.0, GOAL_Y + 100.0, 300.0])))
            .fold(f32::MAX, f32::min);
        s -= d * 0.5;
    }
    o.score = s;
    o
}

// ------------------------------------------------------------------ start states

/// The fixed start for the mid-air variants: the car pitched 50° up, flying
/// toward +y at 500 uu/s along its nose, the ball on its nose (as
/// dribble_air_nose but 400 uu higher, so a reset above RESET_Z fits), no
/// flip left.
fn air_start(c: &mut Cand) {
    c.car = ScriptBody { pos: [0.0, -1500.0, 900.0], rot: [50.0, 90.0, 0.0], vel: [0.0, 321.39, 383.02], angvel: [0.0; 3] };
    c.ball = ScriptBody { pos: [0.0, -1409.27, 1040.41], rot: [0.0; 3], vel: [0.0, 321.39, 383.02], angvel: [0.0; 3] };
    c.flags_jumped = true;
}

/// Ground start: car at rest facing the orange goal; the ball rolling toward
/// it or still, in front (searched within limits).
fn ground_start(c: &mut Cand, r: &mut Rng) {
    let y = r.range(-1500.0, 1500.0);
    let ahead = r.range(300.0, 1200.0);
    c.car = ScriptBody { pos: [0.0, y, 17.0], rot: [0.0, 90.0, 0.0], vel: [0.0; 3], angvel: [0.0; 3] };
    c.ball = ScriptBody { pos: [0.0, y + ahead, 93.15], rot: [0.0; 3], vel: [0.0, -r.range(0.0, 600.0), 0.0], angvel: [0.0; 3] };
    c.flags_jumped = false;
}

fn random_seg(r: &mut Rng, ground_first: bool) -> Seg {
    Seg {
        ticks: 2 + r.int(25) as u32,
        throttle: if ground_first { 1.0 } else { 0.0 },
        pitch: grid(r.range(-1.0, 1.0)),
        yaw: if r.chance(0.3) { grid(r.range(-0.5, 0.5)) } else { 0.0 },
        roll: if r.chance(0.3) { grid(r.range(-1.0, 1.0)) } else { 0.0 },
        boost: r.chance(0.6),
        jump: false,
    }
}

fn random_cand(v: &Variant, r: &mut Rng) -> Cand {
    let mut c = Cand {
        car: ScriptBody::default(),
        ball: ScriptBody::default(),
        flags_jumped: false,
        boost: if v.ground { Some(100.0) } else { None },
        segs: Vec::new(),
        wait: Seg { ticks: 0, throttle: 0.0, pitch: 0.0, yaw: 0.0, roll: 0.0, boost: false, jump: false },
        use_: match v.use_kind {
            UseKind::Dodge => Use::Dodge { pitch: -1.0, yaw: 0.0 },
            UseKind::DoubleJump => Use::DoubleJump,
            UseKind::None => Use::None,
        },
        tail: 60,
    };
    if v.ground {
        ground_start(&mut c, r);
        // Drive at the ball, then the jump (held), then air segments.
        c.segs.push(Seg { ticks: 20 + r.int(60) as u32, throttle: 1.0, pitch: 0.0, yaw: 0.0, roll: 0.0, boost: r.chance(0.5), jump: false });
        c.segs.push(Seg { ticks: 3 + r.int(20) as u32, throttle: 1.0, pitch: grid(r.range(-0.3, 1.0)), yaw: 0.0, roll: 0.0, boost: r.chance(0.5), jump: true });
        for _ in 0..(6 + r.int(6)) {
            c.segs.push(random_seg(r, false));
        }
    } else {
        air_start(&mut c);
        for _ in 0..(5 + r.int(6)) {
            c.segs.push(random_seg(r, false));
        }
    }
    c.wait.ticks = v.wait.0 + r.int((v.wait.1 - v.wait.0 + 1) as usize) as u32;
    fit_length(v, &mut c);
    c
}

/// Keep the script within the variant's length.
fn fit_length(v: &Variant, c: &mut Cand) {
    while c.total_ticks() > v.max_ticks && c.segs.len() > 1 {
        let last = c.segs.len() - 1;
        if c.segs[last].ticks > 2 {
            c.segs[last].ticks -= 1;
        } else {
            c.segs.pop();
        }
    }
    c.wait.ticks = c.wait.ticks.clamp(v.wait.0, v.wait.1);
}

fn mutate(v: &Variant, c: &Cand, r: &mut Rng) -> Cand {
    let mut m = c.clone();
    let n_mut = 1 + r.int(3);
    for _ in 0..n_mut {
        let n = m.segs.len();
        // Later segments more often (the earlier phases are usually settled).
        let i = if r.chance(0.6) { n - 1 - r.int(n.min(4)) } else { r.int(n) };
        let first_air = if v.ground { 2 } else { 0 };
        match r.int(12) {
            0 | 1 => m.segs[i].pitch = grid(m.segs[i].pitch + 0.3 * r.gauss()),
            2 => m.segs[i].yaw = grid(m.segs[i].yaw + 0.2 * r.gauss()),
            3 => m.segs[i].roll = grid(m.segs[i].roll + 0.3 * r.gauss()),
            4 => {
                if i >= first_air || i == 0 {
                    m.segs[i].boost = !m.segs[i].boost
                }
            }
            5 | 6 => {
                let d = (r.gauss() * 3.0).round() as i32;
                m.segs[i].ticks = (m.segs[i].ticks as i32 + d).clamp(1, 120) as u32;
            }
            7 => {
                // Split.
                if m.segs[i].ticks >= 4 && i >= first_air {
                    let a = 1 + r.int(m.segs[i].ticks as usize - 1) as u32;
                    let mut b = m.segs[i].clone();
                    b.ticks = m.segs[i].ticks - a;
                    m.segs[i].ticks = a;
                    b.pitch = grid(b.pitch + 0.4 * r.gauss());
                    m.segs.insert(i + 1, b);
                }
            }
            8 => {
                // Merge with the next.
                if i + 1 < m.segs.len() && i >= first_air && m.segs.len() > first_air + 2 {
                    let t = m.segs[i + 1].ticks;
                    m.segs[i].ticks += t;
                    m.segs.remove(i + 1);
                }
            }
            9 => {
                let d = (r.gauss() * 3.0).round() as i32;
                m.wait.ticks = (m.wait.ticks as i32 + d).max(0) as u32;
                if r.chance(0.3) {
                    m.wait.pitch = grid(m.wait.pitch + 0.3 * r.gauss());
                }
            }
            10 => {
                if let Use::Dodge { pitch, yaw } = m.use_ {
                    let a = (yaw.atan2(-pitch) + 0.3 * r.gauss()).clamp(-1.2, 1.2);
                    m.use_ = Use::Dodge { pitch: grid(-a.cos()), yaw: grid(a.sin()) };
                } else {
                    m.segs[i].pitch = grid(m.segs[i].pitch + 0.15 * r.gauss());
                }
            }
            _ => {
                if v.ground && r.chance(0.5) {
                    // The start: the ball's distance and roll speed, the car's y.
                    match r.int(3) {
                        0 => m.ball.pos[1] = (m.ball.pos[1] + 30.0 * r.gauss()).max(m.car.pos[1] + 250.0),
                        1 => m.ball.vel[1] = (m.ball.vel[1] + 60.0 * r.gauss()).clamp(-800.0, 0.0).round(),
                        _ => {
                            let d = (200.0 * r.gauss()).round();
                            m.car.pos[1] += d;
                            m.ball.pos[1] += d;
                        }
                    }
                    m.ball.pos[1] = m.ball.pos[1].round();
                    m.car.pos[1] = m.car.pos[1].round();
                } else {
                    m.segs[i].pitch = grid(m.segs[i].pitch + 0.1 * r.gauss());
                }
            }
        }
    }
    fit_length(v, &mut m);
    m
}

// ------------------------------------------------------------------ robustness

/// The perturbation set: each segment boundary (and the use press) moved
/// one tick early and late, and the start state moved by ±1 uu / ±1 uu/s
/// along each axis for the car and the ball (sampled).
fn perturbations(c: &Cand, r: &mut Rng, n_start: usize) -> (Vec<Cand>, Vec<Perturb>) {
    let mut timing = Vec::new();
    let mut bounds: Vec<usize> = (0..c.segs.len()).collect();
    bounds.push(c.segs.len()); // the boundary before the use (wait length)
    for &b in &bounds {
        for d in [-1i32, 1] {
            let mut m = c.clone();
            if b < c.segs.len() {
                // Move the end of segment b: it gets d ticks, the next one -d,
                // so later boundaries stay put.
                let t = m.segs[b].ticks as i32 + d;
                let next = if b + 1 < m.segs.len() { m.segs[b + 1].ticks as i32 } else { m.wait.ticks as i32 };
                if t < 1 || next - d < 0 || (b + 1 < m.segs.len() && next - d < 1) {
                    continue;
                }
                m.segs[b].ticks = t as u32;
                if b + 1 < m.segs.len() {
                    m.segs[b + 1].ticks = (next - d) as u32;
                } else {
                    m.wait.ticks = (next - d) as u32;
                }
            } else {
                let t = m.wait.ticks as i32 + d;
                if t < 0 {
                    continue;
                }
                m.wait.ticks = t as u32;
            }
            timing.push(m);
        }
    }
    let mut start = Vec::new();
    for _ in 0..n_start {
        let mut p = Perturb::default();
        let pick = |r: &mut Rng| [0, 1, 2].map(|_| if r.chance(0.5) { r.range(-1.0, 1.0) } else { 0.0 });
        p.car_pos = pick(r);
        p.car_vel = pick(r);
        p.ball_pos = pick(r);
        p.ball_vel = pick(r);
        start.push(p);
    }
    (timing, start)
}

#[derive(Clone, Copy, Debug, Default)]
struct Robust {
    n: usize,
    touches: usize,
    reset: usize,
    use_: usize,
    goal: usize,
    timing_n: usize,
    timing_reset: usize,
    timing_goal: usize,
    start_n: usize,
    start_reset: usize,
    start_goal: usize,
    mean_score: f32,
}

fn robustness(v: &Variant, c: &Cand, sim: &mut Sim, n_start: usize, seed: u64) -> Robust {
    let mut r = Rng(seed);
    let (timing, start) = perturbations(c, &mut r, n_start);
    let mut out = Robust::default();
    let add = |o: &Outcome, out: &mut Robust| {
        out.n += 1;
        out.touches += o.ok_touches as usize;
        out.reset += (o.ok_touches && o.ok_reset) as usize;
        out.use_ += (o.ok_touches && o.ok_reset && o.ok_use) as usize;
        out.goal += (o.ok_touches && o.ok_reset && o.ok_use && o.ok_goal) as usize;
        out.mean_score += o.score;
    };
    for m in &timing {
        let o = evaluate(v, m, &sim.run(v, m, &Perturb::default()));
        add(&o, &mut out);
        out.timing_n += 1;
        out.timing_reset += (o.ok_touches && o.ok_reset) as usize;
        out.timing_goal += (o.ok_touches && o.ok_reset && o.ok_use && (o.ok_goal || !v.goal)) as usize;
    }
    for p in &start {
        let o = evaluate(v, c, &sim.run(v, c, p));
        add(&o, &mut out);
        out.start_n += 1;
        out.start_reset += (o.ok_touches && o.ok_reset) as usize;
        out.start_goal += (o.ok_touches && o.ok_reset && o.ok_use && (o.ok_goal || !v.goal)) as usize;
    }
    out.mean_score /= out.n.max(1) as f32;
    out
}

/// The robust stage's score: the nominal run must succeed; then the mean
/// phase score under perturbation.
fn robust_score(nominal: &Outcome, rb: &Robust) -> f32 {
    nominal.score * 0.3 + rb.mean_score * 0.7
}

// ------------------------------------------------------------------ output

fn describe(v: &Variant, c: &Cand, o: &Outcome, run: &Run) -> String {
    let mut s = String::new();
    s += &format!(
        "touches {:?}; reset {:?} with {} wheels (hitbox {}, wheels on {} tick(s) before); max wheels {}; use press {} flip {} dj {}; use hit {:?} ball dv {:.0}",
        o.touches, o.reset, o.reset_wheels, o.reset_hitbox, o.reset_lead, o.max_wheels, o.use_tick, o.use_flip, o.use_dj, o.use_hit, o.use_dv
    );
    if v.goal || o.goal.is_some() {
        s += &format!("; world contact {:?}; goal {:?} margin {:.0}", o.world_contact, o.goal, o.margin);
    }
    s += &format!("; score {:.1}; {} ticks", o.score, run.ticks.len() - 1);
    let _ = c;
    s
}

fn script_text(v: &Variant, c: &Cand) -> String {
    let t = c.test(&v.name);
    let mut s = format!("test {}\n", v.name);
    s += &body_line("car", &c.car);
    s += "\n";
    if c.flags_jumped {
        s += "  carflags jumped doublejumped\n";
    }
    if let Some(b) = c.boost {
        s += &format!("  boost {}\n", fmt_num(b));
    }
    s += &body_line("ball", &c.ball);
    s += "\n";
    for seg in &t.segments {
        let line = Seg {
            ticks: seg.ticks.unwrap(),
            throttle: seg.throttle,
            pitch: seg.pitch,
            yaw: seg.yaw,
            roll: seg.roll,
            boost: seg.boost,
            jump: seg.jump,
        }
        .line();
        s += &line;
        s += "\n";
    }
    s += "end\n";
    s
}

/// Read a candidate back from an RLCal test: all segments before the use
/// (the last jump press) are `segs`, the last of them the wait if the
/// variant has one.
fn cand_from_test(v: &Variant, t: &ScriptTest) -> Cand {
    let use_i = t.segments.iter().rposition(|s| s.jump).expect("no jump segment");
    let seg = |s: &ScriptSeg| Seg {
        ticks: s.tick_count(),
        throttle: s.throttle,
        pitch: s.pitch,
        yaw: s.yaw,
        roll: s.roll,
        boost: s.boost,
        jump: s.jump,
    };
    let mut segs: Vec<Seg> = t.segments[..use_i].iter().map(seg).collect();
    // Ground variants hold jump for the pop: that's a segment, not the use.
    let wait = segs.pop().unwrap();
    let u = &t.segments[use_i];
    let use_ = match v.use_kind {
        UseKind::Dodge => Use::Dodge { pitch: u.pitch, yaw: u.yaw },
        UseKind::DoubleJump => Use::DoubleJump,
        UseKind::None => Use::None,
    };
    Cand {
        car: t.car,
        ball: t.ball,
        flags_jumped: t.flag_jumped,
        boost: t.boost,
        segs,
        wait,
        use_,
        tail: t.segments.get(use_i + 1).map_or(60, |s| s.tick_count()),
    }
}

// ------------------------------------------------------------------ main

fn main() {
    let mut args = std::env::args().skip(1);
    let mut variant = None;
    let mut secs = 300.0f32;
    let mut seed = 1u64;
    let mut out_path = None;
    let mut from = None;
    let mut check = None;
    let mut threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let mut robust_secs = None;
    let mut controller = false;
    let mut robust_n = 0usize;
    let mut init: Option<Vec<f32>> = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--controller" => controller = true,
            "--car-y" => GROUND_POS.lock().unwrap().0 = args.next().unwrap().parse().unwrap(),
            "--ball-ahead" => GROUND_POS.lock().unwrap().1 = args.next().unwrap().parse().unwrap(),
            "--robust-n" => robust_n = args.next().unwrap().parse().unwrap(),
            "--params" => {
                init = Some(args.next().unwrap().split(',').map(|x| x.trim().parse().unwrap()).collect());
            }
            "--secs" => secs = args.next().unwrap().parse().unwrap(),
            "--robust-secs" => robust_secs = Some(args.next().unwrap().parse::<f32>().unwrap()),
            "--seed" => seed = args.next().unwrap().parse().unwrap(),
            "--out" => out_path = args.next(),
            "--from" => from = args.next(),
            "--check" => check = args.next(),
            "--threads" => threads = args.next().unwrap().parse().unwrap(),
            _ => variant = Some(a),
        }
    }
    let v = Variant::from_name(variant.as_deref().unwrap_or("")).unwrap_or_else(|| {
        eprintln!("usage: airdribble_search <variant> [--secs S] [--robust-secs S] [--seed N] [--out F] [--from F] [--check F]");
        std::process::exit(2)
    });
    rocketsim_rs::init(Some(MESH_DIR), true);
    let load = |path: &str| -> Cand {
        let text = std::fs::read_to_string(path).unwrap();
        let tests = parse_script(&text).unwrap();
        let t = tests.iter().find(|t| t.name == v.name).unwrap_or_else(|| panic!("no test {} in {path}", v.name));
        cand_from_test(&v, t)
    };
    if let Some(path) = check {
        let c = load(&path);
        report(&v, &c, 64);
        return;
    }
    if controller {
        let g = measure_gains();
        let Some((s, x, mut c)) = controller_search(&v, secs, seed, threads, g, robust_n, init) else {
            eprintln!("the controller never reached the use");
            std::process::exit(1);
        };
        let xs: Vec<String> = x.iter().map(|v| format!("{v:.4}")).collect();
        eprintln!("controller score {s:.1}, --params {}", xs.join(","));
        if let Some(rs) = robust_secs {
            c = robust_climb(&v, c, rs, seed, threads);
        }
        report(&v, &c, 64);
        if let Some(p) = out_path {
            std::fs::write(&p, script_text(&v, &c)).unwrap();
            eprintln!("wrote {p}");
        }
        return;
    }
    let seeds: Option<Cand> = from.as_deref().map(load);
    let best: Arc<Mutex<Option<(f32, Cand)>>> = Arc::new(Mutex::new(None));
    let deadline = Instant::now() + Duration::from_secs_f32(secs);
    let evals = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    std::thread::scope(|sc| {
        for k in 0..threads {
            let (v, best, seeds, evals) = (&v, best.clone(), seeds.clone(), evals.clone());
            sc.spawn(move || {
                let mut r = Rng(seed.wrapping_mul(0x9E3779B97F4A7C15).wrapping_add(k as u64 * 7919 + 1) | 1);
                let mut sim: Option<Sim> = None;
                let mut eval = |c: &Cand| -> f32 {
                    evals.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let sim = sim.get_or_insert_with(|| Sim::new(v, c));
                    evaluate(v, c, &sim.run(v, c, &Perturb::default())).score
                };
                while Instant::now() < deadline {
                    // A restart: random (or the seed, mutated), then climb.
                    let mut cur = match &seeds {
                        Some(s) if k == 0 || r.chance(0.5) => s.clone(),
                        Some(s) => mutate(v, s, &mut r),
                        None => random_cand(v, &mut r),
                    };
                    let mut cur_s = eval(&cur);
                    let mut stale = 0;
                    while stale < 3000 && Instant::now() < deadline {
                        let m = mutate(v, &cur, &mut r);
                        let s = eval(&m);
                        if s >= cur_s {
                            if s > cur_s + 1e-3 {
                                stale = 0;
                            } else {
                                stale += 1;
                            }
                            cur = m;
                            cur_s = s;
                        } else {
                            stale += 1;
                        }
                    }
                    let mut b = best.lock().unwrap();
                    if b.as_ref().is_none_or(|(s, _)| cur_s > *s) {
                        eprintln!("[{:>5.0}s t{k}] best {cur_s:.1}", secs - (deadline - Instant::now()).as_secs_f32());
                        *b = Some((cur_s, cur));
                    }
                }
            });
        }
    });
    let (_, mut c) = best.lock().unwrap().clone().expect("no candidate");
    eprintln!("evaluations: {}", evals.load(std::sync::atomic::Ordering::Relaxed));
    // Robustness stage: climb on the perturbed score.
    if let Some(rs) = robust_secs {
        c = robust_climb(&v, c, rs, seed, threads);
    }
    report(&v, &c, 64);
    let text = script_text(&v, &c);
    if let Some(p) = out_path {
        std::fs::write(&p, &text).unwrap();
        eprintln!("wrote {p}");
    }
}

fn robust_climb(v: &Variant, start: Cand, secs: f32, seed: u64, threads: usize) -> Cand {
    let deadline = Instant::now() + Duration::from_secs_f32(secs);
    let best: Arc<Mutex<(f32, Cand)>> = Arc::new(Mutex::new((f32::MIN, start.clone())));
    std::thread::scope(|sc| {
        for k in 0..threads {
            let (best, start) = (best.clone(), start.clone());
            sc.spawn(move || {
                let mut r = Rng(seed.wrapping_mul(31).wrapping_add(k as u64 * 104729 + 7) | 1);
                let mut sim = Sim::new(v, &start);
                let mut score = |c: &Cand| {
                    let o = evaluate(v, c, &sim.run(v, c, &Perturb::default()));
                    // The same perturbation sample for every candidate (seeded).
                    let rb = robustness(v, c, &mut sim, 12, seed);
                    robust_score(&o, &rb)
                };
                let mut cur = start.clone();
                let mut cur_s = score(&cur);
                while Instant::now() < deadline {
                    // Small moves only: stick and lengths.
                    let m = mutate(v, &cur, &mut r);
                    let s = score(&m);
                    if s >= cur_s {
                        cur = m;
                        cur_s = s;
                        let mut b = best.lock().unwrap();
                        if s > b.0 {
                            eprintln!("[robust t{k}] {s:.1}");
                            *b = (s, cur.clone());
                        }
                    }
                }
            });
        }
    });
    best.lock().unwrap().1.clone()
}

fn report(v: &Variant, c: &Cand, n_start: usize) {
    // The report plays every run exactly (a fresh arena clone each time).
    let mut sim = Sim::new(v, c);
    sim.exact = true;
    let run = sim.run(v, c, &Perturb::default());
    let o = evaluate(v, c, &run);
    let fast = Sim::new(v, c).run(v, c, &Perturb::default());
    let same = fast.ticks.len() == run.ticks.len()
        && fast.ticks.iter().zip(&run.ticks).all(|(a, b)| arr(a.car1.pos) == arr(b.car1.pos) && arr(a.ball1.pos) == arr(b.ball1.pos));
    if !same {
        println!("note: the reused-arena run differs from the exact one");
    }
    // The written script must play the same run.
    let parsed = parse_script(&script_text(v, c)).unwrap();
    // As rlcal_sim and the replay play it: in the settle's own arena.
    let back = simulate(&parsed[0], Settings::default());
    if back.ticks.len() != run.ticks.len()
        || back.ticks.iter().zip(&run.ticks).any(|(a, b)| arr(a.car1.pos) != arr(b.car1.pos) || arr(a.ball1.pos) != arr(b.ball1.pos))
    {
        let k = back.ticks.iter().zip(&run.ticks).position(|(a, b)| arr(a.car1.pos) != arr(b.car1.pos) || arr(a.ball1.pos) != arr(b.ball1.pos));
        println!("WARNING: the script as written plays a different run in rlcal_sim (from tick {k:?})");
    }
    println!("{}", script_text(v, c));
    println!("nominal: {}", describe(v, c, &o, &run));
    let rb = robustness(v, c, &mut sim, n_start, 12345);
    println!(
        "robustness: timing ±1 tick: reset {}/{}, all phases {}/{}; start ±1 uu, ±1 uu/s: reset {}/{}, all phases {}/{}",
        rb.timing_reset, rb.timing_n, rb.timing_goal, rb.timing_n, rb.start_reset, rb.start_n, rb.start_goal, rb.start_n
    );
    println!(
        "phases over all {} perturbed runs: touches {}, reset {}, use {}, goal {}",
        rb.n, rb.touches, rb.reset, rb.use_, rb.goal
    );
    // Per-boundary timing sensitivity.
    let mut r = Rng(1);
    let (timing, _) = perturbations(c, &mut r, 0);
    let mut sens = Vec::new();
    for m in &timing {
        let o = evaluate(v, m, &sim.run(v, m, &Perturb::default()));
        let phase = if o.ok_touches && o.ok_reset && o.ok_use && (o.ok_goal || !v.goal) {
            "ok"
        } else if o.ok_touches && o.ok_reset && o.ok_use {
            "no-goal"
        } else if o.ok_touches && o.ok_reset {
            "no-use"
        } else if o.ok_touches {
            "no-reset"
        } else {
            "no-touches"
        };
        sens.push(phase);
    }
    println!("timing perturbations in order (boundary k -1, +1, ...): {}", sens.join(" "));
    // The start, one quantity at a time: the furthest phase each run
    // reaches (t touches, r reset, u use, g goal / all).
    let mut r = Rng(99);
    for (name, k) in [("car pos", 0), ("car vel", 1), ("ball pos", 2), ("ball vel", 3)] {
        let mut marks = String::new();
        for _ in 0..12 {
            let mut p = Perturb::default();
            let d = [0, 1, 2].map(|_| r.range(-1.0, 1.0));
            match k {
                0 => p.car_pos = d,
                1 => p.car_vel = d,
                2 => p.ball_pos = d,
                _ => p.ball_vel = d,
            }
            let o = evaluate(v, c, &sim.run(v, c, &p));
            marks.push(if !o.ok_touches {
                '-'
            } else if !o.ok_reset {
                't'
            } else if !o.ok_use {
                'r'
            } else if v.goal && !o.ok_goal {
                'u'
            } else {
                'g'
            });
        }
        println!("start {name} ±1 only (12 runs; furthest phase - none, t touches, r reset, u use, g all): {marks}");
    }
    // The same at 0.1 uu, 0.1 uu/s.
    let mut marks = String::new();
    for _ in 0..12 {
        let mut p = Perturb::default();
        let d = |r: &mut Rng| [0, 1, 2].map(|_| r.range(-0.1, 0.1));
        p.car_pos = d(&mut r);
        p.car_vel = d(&mut r);
        p.ball_pos = d(&mut r);
        p.ball_vel = d(&mut r);
        let o = evaluate(v, c, &sim.run(v, c, &p));
        marks.push(if !o.ok_touches {
            '-'
        } else if !o.ok_reset {
            't'
        } else if !o.ok_use {
            'r'
        } else if v.goal && !o.ok_goal {
            'u'
        } else {
            'g'
        });
    }
    println!("start all ±0.1 (12 runs): {marks}");
    let _ = dot;
}

// ------------------------------------------------------------------ feedback controller

/// A feedback controller that does the mechanic in RocketSim; its per-tick
/// input, run-length encoded, becomes the open-loop script. Its parameters
/// (all in 0..1, mapped by `P`) are what the controller search tunes.
const N_PARAMS: usize = 25;

/// Parameter `i` mapped from 0..1 to its range.
fn par(x: &[f32], i: usize) -> f32 {
    const R: [(f32, f32); N_PARAMS] = [
        (250.0, 1200.0), // 0 ball ahead of the car (ground)
        (-700.0, 0.0),   // 1 ball rolling toward the car (uu/s)
        (-2500.0, 1500.0), // 2 car y
        (0.0, 1.0),      // 3 drive: throttle 0.3..1 below 0.8, throttle 1 and boost above
        (150.0, 700.0),  // 4 jump when the ball is this close
        (2.0, 24.0),     // 5 jump held (ticks)
        (-0.5, 1.0),     // 6 pitch during the jump
        (0.0, 20.0),     // 7 ticks after the jump before air control
        (0.0, 0.4),      // 8 lead: aim at ball + rel vel * this (s)
        (-60.0, 60.0),   // 9 aim the nose this far below the ball (uu)
        (0.0, 0.6),      // 10 steer the push toward the goal
        (130.0, 320.0),  // 11 boost while farther than this from the ball
        (-300.0, 300.0), // 12 ... or while the ball recedes faster than this
        (60.0, 380.0),   // 13 earliest reset attempt (tick)
        (-0.7, 0.7),     // 14 tilt (roll) of the wheels toward the ball (3 wheels)
        (0.0, 900.0),    // 15 boost in the reset while closing slower than this
        (30.0, 160.0),   // 16 reset attempt timeout (ticks)
        (110.0, 320.0),  // 17 dodge when the ball is this close
        (0.3, 0.99),     // 18 ... and the nose this well aligned
        (-0.7, 0.7),     // 19 dodge yaw (stick)
        (0.0, 1.3),      // 20 aim the dodge at the ball's far side from the goal (radii)
        (8.0, 80.0),     // 21 orientation P gain
        (1.0, 14.0),     // 22 orientation D gain
        (1.0, 4.99),     // 23 decision period (ticks)
        (0.0, 1.0),      // 24 reset approach: pitch back (< 0.5) or roll over
    ];
    let (a, b) = R[i];
    a + (b - a) * x[i].clamp(0.0, 1.0)
}

/// Air control response: the local angular velocity change per tick (rad/s)
/// for full pitch, yaw and roll, along (forward, right, up).
#[derive(Clone, Copy, Debug)]
struct Gains {
    pitch: f32,
    yaw: f32,
    roll: f32,
}

fn local(v3: [f32; 3], s: &rocketsim_rs::sim::CarState) -> [f32; 3] {
    [dot(v3, arr(s.rot_mat.forward)), dot(v3, arr(s.rot_mat.right)), dot(v3, arr(s.rot_mat.up))]
}

fn unit(a: [f32; 3]) -> [f32; 3] {
    let n = norm(a).max(1e-6);
    [a[0] / n, a[1] / n, a[2] / n]
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn add3(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    [a[0] + k * b[0], a[1] + k * b[1], a[2] + k * b[2]]
}

/// Measure the air control response (`Gains`) of a car at rest in the air.
fn measure_gains() -> Gains {
    let mut t = ScriptTest {
        name: "gains".into(),
        car: ScriptBody { pos: [0.0, 0.0, 1000.0], ..Default::default() },
        ball: ScriptBody { pos: [3000.0, 0.0, 93.15], ..Default::default() },
        settle: 0.1,
        segments: Vec::new(),
        input: Vec::new(),
        boost: None,
        flag_jumped: true,
        flag_double_jumped: true,
        car2: None,
        car2_input: ScriptSeg::default(),
    };
    let prep = prepare(&t, Settings::default());
    let mut work = prep.workspace();
    let mut one = |seg: ScriptSeg| -> [f32; 3] {
        t.segments = vec![ScriptSeg { ticks: Some(1), ..seg }];
        let run = play_in(&mut work, &prep, &t, &Perturb::default());
        let x = &run.ticks[1];
        local(sub(arr(x.car1.ang_vel), arr(x.car0.ang_vel)), &x.car0)
    };
    let p = one(ScriptSeg { pitch: 1.0, ..Default::default() });
    let y = one(ScriptSeg { yaw: 1.0, ..Default::default() });
    let r = one(ScriptSeg { roll: 1.0, ..Default::default() });
    // With the air sensitivity (1.35) a stick of 1/1.35 is full input.
    let g = Gains { pitch: p[1], yaw: y[2], roll: r[0] };
    eprintln!("air control per tick: pitch {p:?} yaw {y:?} roll {r:?}");
    g
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Drive,
    Jump(u32),
    Air,
    Reset(u32),
    Post(u32),
    Tail(u32),
}

/// The controller's run: the candidate (segments run-length encoded from its
/// input) and whether it reached the use.
fn controller_cand(v: &Variant, x: &[f32], g: Gains, sim: &mut Sim) -> Option<Cand> {
    let mut c = Cand {
        car: ScriptBody::default(),
        ball: ScriptBody::default(),
        flags_jumped: false,
        boost: None,
        segs: Vec::new(),
        wait: Seg { ticks: 0, throttle: 0.0, pitch: 0.0, yaw: 0.0, roll: 0.0, boost: false, jump: false },
        use_: match v.use_kind {
            UseKind::Dodge => Use::Dodge { pitch: -1.0, yaw: 0.0 },
            UseKind::DoubleJump => Use::DoubleJump,
            UseKind::None => Use::None,
        },
        tail: 60,
    };
    if v.ground {
        let y = ground_pos().0;
        c.car = ScriptBody { pos: [0.0, y, 17.0], rot: [0.0, 90.0, 0.0], ..Default::default() };
        c.ball = ScriptBody {
            pos: [0.0, y + ground_pos().1, 93.15],
            vel: [0.0, par(x, 1).round(), 0.0],
            ..Default::default()
        };
        c.boost = Some(100.0);
    } else {
        air_start(&mut c);
    }
    let t = c.test(&v.name);
    if Sim::key_of(&c) != sim.key {
        *sim = Sim::new(v, &c);
    }
    let period = par(x, 23) as usize;
    let goal = [0.0, GOAL_Y, 320.0];
    let mut phase = if v.ground { Phase::Drive } else { Phase::Air };
    let mut last = ScriptSeg { aim_gain: 3.0, ..Default::default() };
    let mut touches = 0usize;
    let mut last_hit_tick: u64 = u64::MAX;
    let mut use_tick = None;
    let mut use_seg = None;
    let max = v.max_ticks as usize;
    let mut policy = |i: usize, car: &rocketsim_rs::sim::CarState, ball: &rocketsim_rs::sim::BallState| -> Option<ScriptSeg> {
        if i >= max {
            return None;
        }
        let h = &car.ball_hit_info;
        if h.is_valid && h.tick_count_when_hit != last_hit_tick {
            if last_hit_tick == u64::MAX || h.tick_count_when_hit > last_hit_tick + 4 {
                touches += 1;
            }
            last_hit_tick = h.tick_count_when_hit;
        }
        let (cp, bp) = (arr(car.pos), arr(ball.pos));
        let d = sub(bp, cp);
        let dist = norm(d);
        let dh = unit(d);
        let rv = sub(arr(ball.vel), arr(car.vel));
        let mut seg = ScriptSeg { aim_gain: 3.0, ..Default::default() };
        // Orientation control toward a forward f* and an up u*.
        let orient = |seg: &mut ScriptSeg, f_t: [f32; 3], u_t: [f32; 3]| {
            let (f, u) = (arr(car.rot_mat.forward), arr(car.rot_mat.up));
            let e = add3(cross(f, unit(f_t)), cross(u, unit(u_t)), 1.0);
            let el = local(e, car);
            let wl = local(arr(car.ang_vel), car);
            let (kp, kd) = (par(x, 21), par(x, 22));
            let acc = |k: usize| kp * el[k] - kd * wl[k];
            // Inputs are stick values: the game scales them by the air
            // sensitivity (1.35), so 1/1.35 is full.
            let q = |a: f32, gain: f32| ((a / 120.0 / gain / 1.35).clamp(-1.0, 1.0) * 10.0).round() / 10.0;
            seg.pitch = q(acc(1), g.pitch);
            seg.yaw = q(acc(2), g.yaw);
            seg.roll = q(acc(0), g.roll);
        };
        let up = [0.0, 0.0, 1.0];
        let decide = i % period == 1 || period == 1;
        match phase {
            Phase::Drive => {
                seg.throttle = (((0.3 + par(x, 3)) * 20.0).round() / 20.0).min(1.0);
                seg.boost = par(x, 3) > 0.8;
                if dist < par(x, 4) {
                    phase = Phase::Jump(0);
                }
                return Some(seg);
            }
            Phase::Jump(n) => {
                seg.throttle = (((0.3 + par(x, 3)) * 20.0).round() / 20.0).min(1.0);
                seg.jump = (n as f32) < par(x, 5).round();
                seg.pitch = (par(x, 6) * 10.0).round() / 10.0;
                seg.boost = par(x, 3) > 0.8;
                let total = par(x, 5).round() as u32 + par(x, 7).round() as u32;
                phase = if n + 1 >= total { Phase::Air } else { Phase::Jump(n + 1) };
                if !seg.jump && n + 1 < total {
                    seg.pitch = 0.0;
                }
                return Some(seg);
            }
            Phase::Air => {
                if !decide {
                    return Some(last.clone());
                }
                let lead = add3(d, rv, par(x, 8));
                let to_goal = unit([goal[0] - bp[0], goal[1] - bp[1], 0.0]);
                let f_t = add3(add3(unit(lead), up, -par(x, 9) / 100.0), to_goal, par(x, 10));
                orient(&mut seg, f_t, up);
                seg.boost = dist > par(x, 11) || dot(rv, dh) > par(x, 12);
                let ready = i as f32 >= par(x, 13) && touches >= v.touches;
                if ready {
                    phase = Phase::Reset(0);
                }
            }
            Phase::Reset(n) => {
                if !car.has_double_jumped && !car.has_flipped && !car.has_jumped && !car.is_on_ground {
                    phase = Phase::Post(0);
                    return Some(last.clone());
                }
                if n as f32 > par(x, 16) {
                    phase = Phase::Post(0);
                }
                if decide {
                    // Wheels toward the ball: up = -d (tilted by a roll about
                    // the forward axis); forward perpendicular, along the
                    // car's current forward (pitch back) or its right (roll).
                    let base = if par(x, 24) < 0.5 { arr(car.rot_mat.forward) } else { arr(car.rot_mat.right) };
                    let f_t = unit(add3(base, dh, -dot(base, dh)));
                    let side = cross(f_t, dh);
                    let u_t = add3([-dh[0], -dh[1], -dh[2]], side, par(x, 14));
                    orient(&mut seg, f_t, u_t);
                    seg.boost = -dot(rv, dh) < par(x, 15) && dot(arr(car.rot_mat.forward), dh) > 0.0;
                } else {
                    seg = last.clone();
                }
                if let Phase::Reset(_) = phase {
                    phase = Phase::Reset(n + 1);
                }
            }
            Phase::Post(n) => {
                let to_goal = unit(sub(goal, bp));
                let aim = add3(bp, to_goal, -BALL_R * par(x, 20));
                let f_t = sub(aim, cp);
                if decide || n == 0 {
                    orient(&mut seg, f_t, up);
                } else {
                    seg = last.clone();
                    seg.jump = false;
                }
                seg.boost = false;
                let aligned = dot(arr(car.rot_mat.forward), unit(f_t)) > par(x, 18);
                let (lo, hi) = (v.wait.0, v.wait.1);
                let fire = match v.use_kind {
                    UseKind::Dodge if v.use_must_hit => n >= lo && ((dist < par(x, 17) && aligned) || n >= hi),
                    _ => n >= (lo + hi) / 2,
                };
                if fire {
                    let s = match v.use_kind {
                        UseKind::Dodge => ScriptSeg {
                            ticks: Some(1),
                            pitch: -1.0,
                            yaw: (par(x, 19) * 20.0).round() / 20.0,
                            jump: true,
                            aim_gain: 3.0,
                            ..Default::default()
                        },
                        UseKind::DoubleJump => ScriptSeg { jump: true, aim_gain: 3.0, ..Default::default() },
                        UseKind::None => ScriptSeg { pitch: -1.0, jump: true, aim_gain: 3.0, ..Default::default() },
                    };
                    use_tick = Some(i);
                    use_seg = Some(s.clone());
                    phase = Phase::Tail(0);
                    last = s.clone();
                    return Some(s);
                }
                phase = Phase::Post(n + 1);
            }
            Phase::Tail(n) => {
                let total = c.tail + if v.use_kind == UseKind::DoubleJump { 3 } else { 1 };
                if n + 1 >= total {
                    return None;
                }
                phase = Phase::Tail(n + 1);
                let mut s = use_seg.clone().unwrap();
                s.jump = v.use_kind == UseKind::DoubleJump && n + 1 < 3;
                return Some(s);
            }
        }
        last = seg.clone();
        Some(seg)
    };
    let (_run, chosen) = play_policy(&mut sim.work, &sim.prep, &t, &Perturb::default(), &mut policy);
    let ut = use_tick?;
    // Run-length encode ticks 1..ut (chosen[0] is tick 1).
    let seg_of = |s: &ScriptSeg| Seg {
        ticks: 1,
        throttle: s.throttle,
        pitch: s.pitch,
        yaw: s.yaw,
        roll: s.roll,
        boost: s.boost,
        jump: s.jump,
    };
    for s in &chosen[..ut - 1] {
        let n = seg_of(s);
        match c.segs.last_mut() {
            Some(l) if Seg { ticks: l.ticks, ..n.clone() } == *l => l.ticks += 1,
            _ => c.segs.push(n),
        }
    }
    if c.segs.is_empty() {
        return None;
    }
    if let Use::Dodge { .. } = c.use_ {
        let u = &chosen[ut - 1];
        c.use_ = Use::Dodge { pitch: u.pitch, yaw: u.yaw };
    }
    Some(c)
}

/// The controller search's best: score, parameters, candidate.
type ControllerBest = (f32, Vec<f32>, Cand);

fn controller_search(
    v: &Variant,
    secs: f32,
    seed: u64,
    threads: usize,
    g: Gains,
    robust_n: usize,
    init: Option<Vec<f32>>,
) -> Option<(f32, Vec<f32>, Cand)> {
    let best: Arc<Mutex<Option<ControllerBest>>> = Arc::new(Mutex::new(None));
    let deadline = Instant::now() + Duration::from_secs_f32(secs);
    let evals = std::sync::atomic::AtomicUsize::new(0);
    let init = &init;
    std::thread::scope(|sc| {
        for k in 0..threads {
            let (best, evals) = (best.clone(), &evals);
            sc.spawn(move || {
                let mut r = Rng(seed.wrapping_mul(0x9E3779B97F4A7C15).wrapping_add(k as u64 * 7919 + 1) | 1);
                let mut sim: Option<Sim> = None;
                let mut eval = |x: &[f32]| -> (f32, Option<Cand>) {
                    evals.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let mut c0 = random_cand(v, &mut Rng(1));
                    if v.ground {
                        c0.car.pos[1] = ground_pos().0;
                        c0.ball.pos[1] = c0.car.pos[1] + ground_pos().1;
                    }
                    let sim = sim.get_or_insert_with(|| Sim::new(v, &c0));
                    match controller_cand(v, x, g, sim) {
                        Some(c) => {
                            let o = evaluate(v, &c, &sim.run(v, &c, &Perturb::default()));
                            if robust_n == 0 || o.score < 1000.0 {
                                return (o.score, Some(c));
                            }
                            // Open-loop under perturbation: the same sample
                            // for every candidate.
                            let mut pr = Rng(seed | 1);
                            let (timing, start) = perturbations(&c, &mut pr, robust_n);
                            let mut sum = 0.0;
                            let mut n = 0;
                            for p in &start {
                                sum += evaluate(v, &c, &sim.run(v, &c, p)).score;
                                n += 1;
                            }
                            for _ in 0..robust_n {
                                let m = &timing[pr.int(timing.len())];
                                sum += evaluate(v, m, &sim.run(v, m, &Perturb::default())).score;
                                n += 1;
                            }
                            (0.3 * o.score + 0.7 * sum / n as f32, Some(c))
                        }
                        None => (-5000.0, None),
                    }
                };
                while Instant::now() < deadline {
                    let mut x: Vec<f32> = match init {
                        Some(x0) if k == 0 || r.chance(0.3) => x0.clone(),
                        _ => (0..N_PARAMS).map(|_| r.f()).collect(),
                    };
                    // Start from the best so far half the time.
                    if r.chance(0.5)
                        && let Some((_, bx, _)) = best.lock().unwrap().as_ref()
                    {
                        x = bx.clone();
                        for xi in x.iter_mut() {
                            if r.chance(0.3) {
                                *xi = (*xi + 0.1 * r.gauss()).clamp(0.0, 1.0);
                            }
                        }
                    }
                    let (mut s, mut c) = eval(&x);
                    let mut stale = 0;
                    let mut sigma = 0.08;
                    while stale < 400 && Instant::now() < deadline {
                        let mut y = x.clone();
                        let n = 1 + r.int(4);
                        for _ in 0..n {
                            let i = r.int(N_PARAMS);
                            y[i] = (y[i] + sigma * r.gauss()).clamp(0.0, 1.0);
                        }
                        let (sy, cy) = eval(&y);
                        if sy >= s && cy.is_some() {
                            stale = if sy > s + 1e-3 { 0 } else { stale + 1 };
                            x = y;
                            s = sy;
                            c = cy;
                        } else {
                            stale += 1;
                            if stale % 100 == 99 {
                                sigma = (sigma * 0.6f32).max(0.01);
                            }
                        }
                    }
                    if let Some(c) = c {
                        let mut b = best.lock().unwrap();
                        if b.as_ref().is_none_or(|(bs, _, _)| s > *bs) {
                            eprintln!("[{:>5.0}s t{k}] controller best {s:.1}", secs - (deadline - Instant::now()).as_secs_f32());
                            *b = Some((s, x, c));
                        }
                    }
                }
            });
        }
    });
    eprintln!("controller evaluations: {}", evals.load(std::sync::atomic::Ordering::Relaxed));
    best.lock().unwrap().clone()
}

/// The ground variants' start (car y, ball ahead of it), fixed per search
/// run so every rollout shares one settle: `--car-y`, `--ball-ahead`.
static GROUND_POS: Mutex<(f32, f32)> = Mutex::new((0.0, 300.0));
fn ground_pos() -> (f32, f32) {
    *GROUND_POS.lock().unwrap()
}
