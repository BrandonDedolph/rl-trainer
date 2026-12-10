//! Compare RocketSim against per-tick physics recorded in Rocket League by
//! RLCal (`<test>.phys.csv`, see calibration/plugin).
//!
//! Each row holds the car's rigid-body state as the game's SetVehicleInput
//! hook saw it (before that tick's physics) and the input it was given. For
//! every recording this replays the same inputs through RocketSim twice:
//!
//! - open loop: start from the first recorded state and never correct it, so
//!   the error is how far the trainer's car would end up from the game's;
//! - one step: put RocketSim in the recorded state before every tick, so the
//!   error is the model's own mistake on that tick, which can be traced to
//!   a mechanic (handbrake, steering, suspension...).
//!
//! The ball is compared the same way when it moves or is touched: open loop
//! from the first recorded ball state, and one step with the recorded car and
//! ball put back before every tick. The ball lines report touch ticks too:
//! the game's (RLCal's `hit_n`/`touch_n`, on the row whose state follows the
//! touch) and RocketSim's (the car's `ball_hit_info`). With several
//! recordings a ranked ball summary follows.
//!
//! Run from the repo root:
//! `cargo run --release --bin physcmp -- <run dir or .phys.csv>... [--ticks]`

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use rl_trainer::input::{DodgeInput, TickInput, quantize, rl_dodge_controls};
use rocketsim_rs::{
    math::{RotMat, Vec3},
    sim::{Arena, BallState, CarConfig, CarControls, CarState, Team},
};

const MESH_DIR: &str = "collision_meshes";

struct Recording {
    name: String,
    rows: Vec<HashMap<String, f32>>,
    /// Steering and aerial sensitivity the game applied (from the frame log's
    /// `# input` header); the recorded input is before sensitivity.
    steer_sens: f32,
    air_sens: f32,
    /// The dodge deadzone the game used (the PRI copy is the live one).
    dodge_deadzone: f32,
    /// RLCal kept the tank full (the default). Tests with their own start
    /// boost (`boost`, `kickoff`) let the game use it up instead.
    full_boost: bool,
}

fn load(path: &Path) -> Recording {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut lines = text.lines().filter(|l| !l.starts_with('#'));
    let header: Vec<String> = lines.next().unwrap_or_default().split(',').map(str::to_owned).collect();
    let rows: Vec<HashMap<String, f32>> = lines
        .filter(|l| !l.is_empty())
        .map(|l| {
            header
                .iter()
                .zip(l.split(','))
                .map(|(h, v)| (h.clone(), v.trim().parse::<f32>().unwrap_or(f32::NAN)))
                .collect()
        })
        .collect();
    // The first row is read in the "go" tick before the recorder applies the
    // test's start velocities; the run starts from the second.
    let rows: Vec<HashMap<String, f32>> = rows.into_iter().skip(1).collect();
    let name = path.file_name().unwrap().to_string_lossy().trim_end_matches(".phys.csv").to_owned();
    let frames = path.with_file_name(format!("{name}.csv"));
    let setting = |key: &str| {
        let text = std::fs::read_to_string(&frames).ok()?;
        let line = text.lines().find(|l| l.starts_with("# input"))?;
        line.split_whitespace().find_map(|kv| kv.strip_prefix(key)?.strip_prefix('=')?.parse().ok())
    };
    let steer_sens = setting("steering_sensitivity").expect("steering_sensitivity in the frame log header");
    let air_sens = setting("air_sensitivity").expect("air_sensitivity in the frame log header");
    let dodge_deadzone = setting("dodge_threshold_pri").expect("dodge_threshold_pri in the frame log header");
    // boost_amount is the game's 0..1 (-1 when unavailable).
    let full_boost = rows.iter().all(|r| r.get("boost_amount").is_none_or(|b| *b < 0.0 || *b > 0.99));
    Recording { name, rows, steer_sens, air_sens, dodge_deadzone, full_boost }
}

fn v3(r: &HashMap<String, f32>, a: &str, b: &str, c: &str) -> Vec3 {
    Vec3::new(r[a], r[b], r[c])
}

/// Rotation matrix columns (forward, right, up) from the rigid body's quaternion.
fn rot_from_quat(x: f32, y: f32, z: f32, w: f32) -> RotMat {
    let rot = |v: [f32; 3]| {
        // v' = v + 2w(q x v) + 2 q x (q x v)
        let q = [x, y, z];
        let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        let t = cross(q, v).map(|c| 2.0 * c);
        let u = cross(q, t);
        Vec3::new(v[0] + w * t[0] + u[0], v[1] + w * t[1] + u[1], v[2] + w * t[2] + u[2])
    };
    RotMat { forward: rot([1.0, 0.0, 0.0]), right: rot([0.0, 1.0, 0.0]), up: rot([0.0, 0.0, 1.0]) }
}

fn rot_of(r: &HashMap<String, f32>) -> RotMat {
    rot_from_quat(r["qx"], r["qy"], r["qz"], r["qw"])
}

/// What the trainer would hand RocketSim for a recorded row: the game's
/// quantization and sensitivity, and on a jump press in the air the
/// substitution that makes RocketSim dodge as the game does.
fn controls(rec: &Recording, r: &HashMap<String, f32>, prev_jump: bool, on_ground: bool) -> CarControls {
    let input = TickInput {
        controls: raw_controls(rec, r),
        dodge: DodgeInput { forward: quantize(r["dodge_fwd"]), right: quantize(r["dodge_strafe"]), roll: quantize(r["roll"]) },
    };
    rl_dodge_controls(&input, prev_jump, on_ground, rec.dodge_deadzone)
}

fn raw_controls(rec: &Recording, r: &HashMap<String, f32>) -> CarControls {
    let sens = |v: f32, s: f32| (quantize(v) * s).clamp(-1.0, 1.0);
    CarControls {
        throttle: quantize(r["throttle"]),
        steer: sens(r["steer"], rec.steer_sens),
        pitch: sens(r["pitch"], rec.air_sens),
        yaw: sens(r["yaw"], rec.air_sens),
        roll: sens(r["roll"], rec.air_sens),
        jump: r["jump"] != 0.0,
        boost: r["boost"] != 0.0,
        handbrake: r["handbrake"] != 0.0,
    }
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(a.x - b.x, a.y - b.y, a.z - b.z)
}
fn len(a: Vec3) -> f32 {
    (a.x * a.x + a.y * a.y + a.z * a.z).sqrt()
}
fn dot(a: Vec3, b: Vec3) -> f32 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

/// Angle in degrees between two orientations.
fn angle_between(a: &RotMat, b: &RotMat) -> f32 {
    let tr = dot(a.forward, b.forward) + dot(a.right, b.right) + dot(a.up, b.up);
    ((tr - 1.0) / 2.0).clamp(-1.0, 1.0).acos().to_degrees()
}

struct Sim {
    arena: rocketsim_rs::cxx::UniquePtr<Arena>,
    car: u32,
    prev_jump: bool,
}

impl Sim {
    fn new(rec: &Recording, first: &HashMap<String, f32>) -> Self {
        let mut arena = Arena::default_standard();
        let mut cfg = *CarConfig::octane();
        cfg.dodge_deadzone = rec.dodge_deadzone; // as the trainer does from its config
        let car = arena.pin_mut().add_car(Team::Blue, &cfg);
        let mut s = Self { arena, car, prev_jump: false };
        s.set_ball(first);
        let mut st = s.state();
        set_kinematics(&mut st, first);
        st.boost = if rec.full_boost { 100.0 } else { first["boost_amount"] * 100.0 };
        s.arena.pin_mut().set_car(car, st).unwrap();
        s
    }
    fn state(&mut self) -> CarState {
        self.arena.pin_mut().get_car(self.car)
    }
    fn ball(&mut self) -> BallState {
        self.arena.pin_mut().get_ball()
    }
    fn set_ball(&mut self, r: &HashMap<String, f32>) {
        let mut b = self.ball();
        b.pos = v3(r, "bx", "by", "bz");
        b.vel = v3(r, "bvx", "bvy", "bvz");
        b.ang_vel = v3(r, "bavx", "bavy", "bavz");
        self.arena.pin_mut().set_ball(b);
    }
    /// The car's last ball hit tick, if any.
    fn hit_tick(&mut self) -> Option<u64> {
        let h = self.state().ball_hit_info;
        h.is_valid.then_some(h.tick_count_when_hit)
    }
    fn step(&mut self, rec: &Recording, row: &HashMap<String, f32>) {
        let c = controls(rec, row, self.prev_jump, self.state().is_on_ground);
        self.prev_jump = c.jump;
        // The recorder keeps boost full, unless the test has its own.
        if rec.full_boost {
            let mut st = self.state();
            st.boost = 100.0;
            self.arena.pin_mut().set_car(self.car, st).unwrap();
        }
        self.arena.pin_mut().set_car_controls(self.car, c).unwrap();
        self.arena.pin_mut().step(1);
    }
}

fn set_kinematics(st: &mut CarState, r: &HashMap<String, f32>) {
    st.pos = v3(r, "x", "y", "z");
    st.rot_mat = rot_of(r);
    st.vel = v3(r, "vx", "vy", "vz");
    st.ang_vel = v3(r, "avx", "avy", "avz");
}

#[derive(Default, Clone, Copy)]
struct Acc {
    n: u32,
    pos: f32,
    vel: f32,
    ang: f32,
    angvel: f32,
    max_pos: f32,
}

impl Acc {
    fn add(&mut self, pos: f32, vel: f32, ang: f32, angvel: f32) {
        self.n += 1;
        self.pos += pos * pos;
        self.vel += vel * vel;
        self.ang += ang * ang;
        self.angvel += angvel * angvel;
        self.max_pos = self.max_pos.max(pos);
    }
    fn rms(&self) -> [f32; 4] {
        let n = self.n.max(1) as f32;
        [(self.pos / n).sqrt(), (self.vel / n).sqrt(), (self.ang / n).sqrt(), (self.angvel / n).sqrt()]
    }
}

/// Ball errors over a recording.
#[derive(Default)]
struct BallAcc {
    n: u32,
    pos: f32,
    vel: f32,
    angvel: f32,
    /// Worst tick: (error, tick, sim, real).
    worst: Option<(f32, f32, Vec3, Vec3)>,
}

impl BallAcc {
    fn add(&mut self, pos: f32, vel: f32, angvel: f32, tick: f32, sim: Vec3, real: Vec3) {
        self.n += 1;
        self.pos += pos * pos;
        self.vel += vel * vel;
        self.angvel += angvel * angvel;
        if self.worst.is_none_or(|w| vel > w.0) {
            self.worst = Some((vel, tick, sim, real));
        }
    }
    fn rms(&self) -> [f32; 3] {
        let n = self.n.max(1) as f32;
        [(self.pos / n).sqrt(), (self.vel / n).sqrt(), (self.angvel / n).sqrt()]
    }
}

/// One recording's ball results, for the summary.
struct BallResult {
    name: String,
    one_dv: f32,
    touch_dv: f32,
    open_pos: f32,
    end_pos: f32,
}

fn ball_errs(b: &BallState, real: &HashMap<String, f32>) -> (f32, f32, f32) {
    (
        len(sub(b.pos, v3(real, "bx", "by", "bz"))),
        len(sub(b.vel, v3(real, "bvx", "bvy", "bvz"))),
        len(sub(b.ang_vel, v3(real, "bavx", "bavy", "bavz"))),
    )
}

fn fmt_v(v: Vec3) -> String {
    format!("({:.1} {:.1} {:.1})", v.x, v.y, v.z)
}

/// Rows whose state follows a touch in the game.
fn touched(r: &HashMap<String, f32>) -> bool {
    r.get("hit_n").is_some_and(|v| *v > 0.0) || r.get("touch_n").is_some_and(|v| *v > 0.0)
}

/// The game adds the car-ball "extra hit" impulse when it handles the hit
/// event, which is after the hook that reads a row: in the next frame, or
/// in the same frame before the next physics tick. When the row after a
/// touch was read in the same frame (same game time `t_s`, several physics
/// ticks in one rendered frame), its ball velocity is missing that impulse
/// although the next tick's physics already has it (the ball's position on
/// the following row moves with it). RocketSim adds it at the end of the
/// tick, which is the same physics. Such rows are compared with RocketSim's
/// impulse taken out, and one-step runs put it back before the next tick.
fn hit_impulse_pending(rows: &[HashMap<String, f32>], i: usize) -> bool {
    i > 0 && touched(&rows[i]) && rows[i]["t_s"] == rows[i - 1]["t_s"]
}

fn compare(rec: &Recording, per_tick: bool, balls: &mut Vec<BallResult>) -> String {
    let mut out = String::new();
    let rows = &rec.rows;
    if rows.len() < 2 {
        return format!("{}: too few rows\n", rec.name);
    }
    let segs = rows.iter().map(|r| r["seg"] as usize).max().unwrap_or(0) + 1;

    // The ball is compared when it moves or is touched.
    let ball_moves = rows.iter().any(|r| len(v3(r, "bvx", "bvy", "bvz")) > 1.0 || touched(r));

    // Open loop.
    let mut sim = Sim::new(rec, &rows[0]);
    let mut open = vec![Acc::default(); segs];
    let mut end_err = Vec::new();
    let mut ball_open = BallAcc::default();
    let mut ball_end = (0.0, 0.0, 0.0);
    let mut open_hits: Vec<f32> = Vec::new();
    for i in 0..rows.len() - 1 {
        let hit_before = sim.hit_tick();
        sim.step(rec, &rows[i]);
        let s = sim.state();
        let real = &rows[i + 1];
        if ball_moves {
            let sim_hit = sim.hit_tick() != hit_before;
            if sim_hit {
                open_hits.push(real["tick"]);
            }
            let mut b = sim.ball();
            if sim_hit && hit_impulse_pending(rows, i + 1) {
                b.vel = sub(b.vel, s.ball_hit_info.extra_hit_vel);
            }
            let e = ball_errs(&b, real);
            ball_open.add(e.0, e.1, e.2, real["tick"], b.vel, v3(real, "bvx", "bvy", "bvz"));
            ball_end = e;
            if per_tick {
                let _ = writeln!(
                    out,
                    "  ball open {:5} pos {:7.2} vel {:7.2} angvel {:5.2} | sim p {} v {} | real p {} v {}",
                    real["tick"], e.0, e.1, e.2, fmt_v(b.pos), fmt_v(b.vel),
                    fmt_v(v3(real, "bx", "by", "bz")), fmt_v(v3(real, "bvx", "bvy", "bvz"))
                );
            }
        }
        let e = (
            len(sub(s.pos, v3(real, "x", "y", "z"))),
            len(sub(s.vel, v3(real, "vx", "vy", "vz"))),
            angle_between(&s.rot_mat, &rot_of(real)),
            len(sub(s.ang_vel, v3(real, "avx", "avy", "avz"))),
        );
        let seg = real["seg"] as usize;
        open[seg].add(e.0, e.1, e.2, e.3);
        if i + 2 == rows.len() || rows[i + 2]["seg"] as usize != seg {
            end_err.push(e);
        }
        if per_tick {
            let _ = writeln!(
                out,
                "  open {:5} seg {seg} pos {:7.2} vel {:7.2} ang {:6.2} | sim v ({:8.2} {:8.2} {:6.2}) real ({:8.2} {:8.2} {:6.2}) hb {:.2}",
                real["tick"], e.0, e.1, e.2, s.vel.x, s.vel.y, s.vel.z, real["vx"], real["vy"], real["vz"], s.handbrake_val
            );
        }
    }

    // One step: the recorded state before every tick, RocketSim's own
    // internal state (handbrake ramp, jump timers) carried along.
    let mut sim = Sim::new(rec, &rows[0]);
    let mut one = vec![Acc::default(); segs];
    let mut ball_one = BallAcc::default();
    let mut ball_touch = BallAcc::default();
    let mut one_hits: Vec<f32> = Vec::new();
    // The game's hit impulse missing from the current row (hit_impulse_pending).
    let mut pending = Vec3::new(0.0, 0.0, 0.0);
    for i in 0..rows.len() - 1 {
        let mut st = sim.state();
        set_kinematics(&mut st, &rows[i]);
        if !rec.full_boost {
            st.boost = rows[i]["boost_amount"] * 100.0;
        }
        sim.arena.pin_mut().set_car(sim.car, st).unwrap();
        if ball_moves {
            sim.set_ball(&rows[i]);
            let mut b = sim.ball();
            b.vel = Vec3::new(b.vel.x + pending.x, b.vel.y + pending.y, b.vel.z + pending.z);
            sim.arena.pin_mut().set_ball(b);
        }
        pending = Vec3::new(0.0, 0.0, 0.0);
        let hit_before = sim.hit_tick();
        sim.step(rec, &rows[i]);
        let s = sim.state();
        let real = &rows[i + 1];
        if ball_moves {
            let sim_hit = sim.hit_tick() != hit_before;
            if sim_hit {
                one_hits.push(real["tick"]);
            }
            let mut b = sim.ball();
            if sim_hit && hit_impulse_pending(rows, i + 1) {
                pending = s.ball_hit_info.extra_hit_vel;
                b.vel = sub(b.vel, pending);
            }
            let e = ball_errs(&b, real);
            let rv = v3(real, "bvx", "bvy", "bvz");
            ball_one.add(e.0, e.1, e.2, real["tick"], b.vel, rv);
            if touched(real) || sim_hit {
                ball_touch.add(e.0, e.1, e.2, real["tick"], b.vel, rv);
            }
            if per_tick {
                let _ = writeln!(
                    out,
                    "  ball one  {:5} dv {:7.2} dw {:6.3} touch real {} sim {} | sim v {} w {} | real v {} w {}{}",
                    real["tick"], e.1, e.2, u8::from(touched(real)), u8::from(sim_hit), fmt_v(b.vel),
                    fmt_v(b.ang_vel), fmt_v(rv), fmt_v(v3(real, "bavx", "bavy", "bavz")),
                    if sim_hit { format!(" | sim hit impulse {}", fmt_v(s.ball_hit_info.extra_hit_vel)) } else { String::new() }
                );
            }
        }
        // Errors per tick, scaled to per-second rates for readability.
        let e = (
            len(sub(s.pos, v3(real, "x", "y", "z"))),
            len(sub(s.vel, v3(real, "vx", "vy", "vz"))),
            angle_between(&s.rot_mat, &rot_of(real)),
            len(sub(s.ang_vel, v3(real, "avx", "avy", "avz"))),
        );
        one[real["seg"] as usize].add(e.0, e.1, e.2, e.3);
        if per_tick {
            let _ = writeln!(
                out,
                "  one  {:5} dv {:6.2} dav {:6.3} | sim v ({:8.2} {:8.2} {:6.2}) real ({:8.2} {:8.2} {:6.2}) wheels {:?}/{} | sim av ({:6.3} {:6.3} {:6.3}) real ({:6.3} {:6.3} {:6.3})",
                real["tick"], e.1, e.3, s.vel.x, s.vel.y, s.vel.z, real["vx"], real["vy"], real["vz"],
                s.wheels_with_contact.iter().filter(|w| **w).count(), real["wheels"],
                s.ang_vel.x, s.ang_vel.y, s.ang_vel.z, real["avx"], real["avy"], real["avz"]
            );
        }
    }

    let _ = writeln!(out, "{}", rec.name);
    for seg in 0..segs {
        let [p, v, a, av] = open[seg].rms();
        let [_, v1, _, av1] = one[seg].rms();
        let (ep, ev, ea, _) = end_err.get(seg).copied().unwrap_or_default();
        let _ = writeln!(
            out,
            "  seg {seg}: open rms pos {p:7.1} vel {v:6.1} ang {a:5.1} angvel {av:5.2} | at end pos {ep:7.1} vel {ev:6.1} ang {ea:5.1} | one-step rms dv {v1:6.2} dav {av1:6.3}"
        );
    }
    if ball_moves {
        // Worded so calibration/physscore.py's segment pattern skips these lines.
        let [p, v, w] = ball_open.rms();
        let [_, v1, w1] = ball_one.rms();
        let [_, tv, _] = ball_touch.rms();
        let real_hits: Vec<f32> = rows[1..].iter().filter(|r| touched(r)).map(|r| r["tick"]).collect();
        let ticks = |v: &[f32]| {
            let mut s: Vec<String> = v.iter().take(6).map(|t| format!("{t}")).collect();
            if v.len() > 6 {
                s.push(format!("..+{}", v.len() - 6));
            }
            format!("[{}]", s.join(" "))
        };
        let _ = writeln!(
            out,
            "  ball: open loop rms pos {p:7.1} vel {v:6.1} spin {w:5.2}, final pos {:7.1} vel {:6.1} | one step rms ball dv {v1:6.2} dw {w1:6.3}, on touch ticks dv {tv:6.2} (n {})",
            ball_end.0, ball_end.1, ball_touch.n
        );
        for (label, acc) in [("open loop", &ball_open), ("one step", &ball_one)] {
            if let Some((e, t, sv, rv)) = acc.worst {
                let _ = writeln!(out, "  ball worst {label}: tick {t} dv {e:.2} sim v {} real v {}", fmt_v(sv), fmt_v(rv));
            }
        }
        let _ = writeln!(
            out,
            "  ball touches: game {} | RocketSim open loop {} one step {}",
            ticks(&real_hits),
            ticks(&open_hits),
            ticks(&one_hits)
        );
        balls.push(BallResult { name: rec.name.clone(), one_dv: v1, touch_dv: tv, open_pos: p, end_pos: ball_end.0 });
    }
    out
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let per_tick = args.iter().any(|a| a == "--ticks");
    let mut files: Vec<PathBuf> = Vec::new();
    for a in args.iter().filter(|a| !a.starts_with("--")) {
        let p = PathBuf::from(a);
        if p.is_dir() {
            let mut v: Vec<PathBuf> = std::fs::read_dir(&p)
                .unwrap()
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.to_string_lossy().ends_with(".phys.csv"))
                .collect();
            v.sort();
            files.extend(v);
        } else {
            files.push(p);
        }
    }
    if files.is_empty() {
        eprintln!("usage: physcmp <run dir | test.phys.csv>... [--ticks]");
        std::process::exit(2);
    }

    // The quaternion convention must give RocketSim's axes: yaw 90 faces +y.
    let r = rot_from_quat(0.0, 0.0, std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2);
    assert!((r.forward.y - 1.0).abs() < 1e-5, "quaternion convention");

    rocketsim_rs::init(Some(MESH_DIR), true);
    let mut balls = Vec::new();
    for f in files {
        print!("{}", compare(&load(&f), per_tick, &mut balls));
    }
    if balls.len() > 1 {
        balls.sort_by(|a, b| b.open_pos.total_cmp(&a.open_pos));
        println!("ball summary ({} recordings, worst open loop first)", balls.len());
        println!("  {:32} {:>10} {:>10} {:>12} {:>14}", "test", "open pos", "final pos", "one-step dv", "touch-tick dv");
        for b in &balls {
            println!("  {:32} {:10.1} {:10.1} {:12.2} {:14.2}", b.name, b.open_pos, b.end_pos, b.one_dv, b.touch_dv);
        }
    }
}
