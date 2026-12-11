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
//! touch) and RocketSim's (the car's `ball_hit_info`: every body-contact tick,
//! and since #58 a wheel tick only when a new wheel joins 18+ ticks after the
//! last touch, as the game's `touch_n`). With several recordings a ranked
//! ball summary follows.
//!
//! Extra lines, when the recording has the data (they never match
//! calibration/physscore.py's segment pattern):
//! - `boost:` when the recorder let the game use boost (`boost N` tests):
//!   the boost amount open loop and one step, and pickup ticks (boost going
//!   up) in game and in RocketSim, plus the game's pad events;
//! - `flags:` when the jump/flip state changes: the ticks each flag turns on
//!   (+) and off (-) in game and in RocketSim (open loop);
//! - `car2:` for two-car recordings (`c2_*` columns): the second car's error
//!   and the car-car hit ticks.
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
    /// The game used and picked up boost (`boost N` tests) instead of the
    /// recorder refilling it every tick.
    boost_tracked: bool,
    /// Two-car recording: the second car's team (from the `# car2` header).
    car2: Option<Team>,
    /// The second car's hitbox preset and where it came from.
    car2_hitbox: Hitbox,
    car2_hitbox_from: &'static str,
    /// Pads the game took before the first compared row (at go, or during
    /// the go tick): their position and how many ticks of their cooldown had
    /// passed by that row. The sim starts with them on cooldown.
    go_pads: Vec<(f32, f32, u32)>,
}

fn load(path: &Path) -> Recording {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let comments = || text.lines().take_while(|l| l.starts_with('#'));
    let meta = |prefix: &str, key: &str| -> Option<i64> {
        let line = comments().find(|l| l.starts_with(prefix))?;
        line.split_whitespace().find_map(|kv| kv.strip_prefix(key)?.strip_prefix('=')?.parse().ok())
    };
    let header_boost_tracked = comments().any(|l| l.starts_with("# boost=tracked"));
    let car_team = meta("# body=", "team");
    let car2_team = meta("# car2", "team");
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
    let go_pads = if header_boost_tracked { go_pads(&rows, meta("# boost=tracked", "start")) } else { Vec::new() };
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
    let boost_tracked = header_boost_tracked || boost_varies(&rows);
    let car2 = rows.first().is_some_and(|r| r.contains_key("c2_x")).then(|| {
        // Opposite teams unless the header says they're the same.
        if car2_team.is_some() && car2_team == car_team { Team::Blue } else { Team::Orange }
    });
    let (car2_hitbox, car2_hitbox_from) = match (hitbox_line(&text, 1), hitbox_line(&text, 2)) {
        (Some(ours), Some(theirs)) => (Hitbox::from_game_extent(ours, theirs), "header"),
        _ => (Hitbox::Octane, "default"),
    };
    Recording { name, rows, steer_sens, air_sens, dodge_deadzone, boost_tracked, car2, car2_hitbox, car2_hitbox_from, go_pads }
}

/// RocketSim's hitbox presets. The plugin's bot car (car2) gets one at
/// random whatever its body says (Octane, Dominus and Hybrid in three runs),
/// so physcmp has to know which.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hitbox {
    Octane,
    Dominus,
    Plank,
    Breakout,
    Hybrid,
    Merc,
}

impl Hitbox {
    const ALL: [Hitbox; 6] = [Self::Octane, Self::Dominus, Self::Plank, Self::Breakout, Self::Hybrid, Self::Merc];
    fn config(self) -> &'static CarConfig {
        match self {
            Self::Octane => CarConfig::octane(),
            Self::Dominus => CarConfig::dominus(),
            Self::Plank => CarConfig::plank(),
            Self::Breakout => CarConfig::breakout(),
            Self::Hybrid => CarConfig::hybrid(),
            Self::Merc => CarConfig::merc(),
        }
    }
    fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|h| format!("{h:?}").eq_ignore_ascii_case(s))
    }
    /// The preset nearest the second car's game-reported extent, scaled by
    /// ours (an Octane): the game reports a box a little larger than the
    /// simulated one, by about the same factor for every car.
    fn from_game_extent(ours: Vec3, theirs: Vec3) -> Self {
        let oct = CarConfig::octane().hitbox_size;
        let scaled = Vec3::new(theirs.x / ours.x * oct.x, theirs.y / ours.y * oct.y, theirs.z / ours.z * oct.z);
        let dist = |h: Hitbox| {
            let s = h.config().hitbox_size;
            (s.x - scaled.x).powi(2) + (s.y - scaled.y).powi(2) + (s.z - scaled.z).powi(2)
        };
        Self::ALL.into_iter().min_by(|a, b| dist(*a).total_cmp(&dist(*b))).unwrap()
    }
}

/// `# hitbox car=N extent=x,y,z ...` from the plugin (half extents or full,
/// only the ratio between the two cars is used).
fn hitbox_line(text: &str, car: u32) -> Option<Vec3> {
    let line = text.lines().take_while(|l| l.starts_with('#')).find(|l| l.starts_with(&format!("# hitbox car={car} ")))?;
    let e = line.split_whitespace().find_map(|kv| kv.strip_prefix("extent="))?;
    let v: Vec<f32> = e.split(',').filter_map(|x| x.parse().ok()).collect();
    (v.len() == 3).then(|| Vec3::new(v[0], v[1], v[2]))
}

/// Pads already taken when the compared rows start (`rows` still holds the
/// go row): one picked during the go tick is logged on the next row (its
/// cooldown started on that tick); one under the car when the recorder resets
/// the pads at go is taken at once, before the go row is read, and isn't
/// logged (the recorder clears the events after the reset): the go row shows
/// more boost than the test's start amount, and the pad is the one the car
/// stands on.
fn go_pads(rows: &[HashMap<String, f32>], start: Option<i64>) -> Vec<(f32, f32, u32)> {
    let (Some(go), Some(first)) = (rows.first(), rows.get(1)) else { return Vec::new() };
    let mut out = Vec::new();
    if first.get("pad_n").is_some_and(|n| *n > 0.0) && first.get("pad_picked") == Some(&1.0) {
        out.push((first["pad_x"], first["pad_y"], 0));
    }
    if let Some(start) = start
        && boost_of(go) - start as f32 > PICKUP_MIN
    {
        out.push((go["x"], go["y"], 1));
    }
    out
}

/// Recordings from before the `# boost=` header: the recorder kept boost at
/// 1.0 unless the test let the game use it.
fn boost_varies(rows: &[HashMap<String, f32>]) -> bool {
    rows.iter().any(|r| r.get("boost_amount").is_some_and(|b| (0.0..0.995).contains(b)))
}

/// Recorded boost, 0-100 like RocketSim's.
fn boost_of(r: &HashMap<String, f32>) -> f32 {
    r["boost_amount"] * 100.0
}

/// A boost increase above this between two ticks is a pickup (consumption
/// only lowers it, by 100/3/120 per tick).
const PICKUP_MIN: f32 = 0.5;
/// A drop below this between two recorded ticks is a state-set (`setboost`),
/// not consumption.
const SETBOOST_DROP: f32 = -1.0;

/// Ticks whose row shows more boost than the row before (a pad pickup).
fn boost_pickups(rows: &[HashMap<String, f32>]) -> Vec<f32> {
    rows.windows(2).filter(|w| boost_of(&w[1]) - boost_of(&w[0]) > PICKUP_MIN).map(|w| w[1]["tick"]).collect()
}

/// "+t"/"-t" for each tick where a flag turns on/off, from (tick, flag) pairs.
fn transitions(flags: impl IntoIterator<Item = (f32, bool)>) -> Vec<String> {
    let mut out = Vec::new();
    let mut prev: Option<bool> = None;
    for (t, f) in flags {
        if prev.is_some_and(|p| p != f) {
            out.push(format!("{}{t}", if f { '+' } else { '-' }));
        }
        prev = Some(f);
    }
    out
}

/// Up to 6 items, then a count of the rest.
fn fmt_ticks<T: std::fmt::Display>(v: &[T]) -> String {
    let mut s: Vec<String> = v.iter().take(6).map(|t| format!("{t}")).collect();
    if v.len() > 6 {
        s.push(format!("..+{}", v.len() - 6));
    }
    format!("[{}]", s.join(" "))
}

/// RocketSim's flip-or-jump availability (CarState::HasFlipOrJump).
fn sim_has_flip(s: &CarState) -> bool {
    s.is_on_ground || (!s.has_flipped && !s.has_double_jumped && s.air_time_since_jump < 1.25)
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
fn controls(rec: &Recording, r: &HashMap<String, f32>, prev_jump: bool, car: &CarState) -> CarControls {
    let input = TickInput {
        controls: raw_controls(rec, r),
        dodge: DodgeInput { forward: quantize(r["dodge_fwd"]), right: quantize(r["dodge_strafe"]), roll: quantize(r["roll"]) },
    };
    rl_dodge_controls(&input, prev_jump, car.is_on_ground, car.is_flipping, rec.dodge_deadzone)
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

fn add(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(a.x + b.x, a.y + b.y, a.z + b.z)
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
    boost_tracked: bool,
    car2: Option<u32>,
}

impl Sim {
    fn new(rec: &Recording, first: &HashMap<String, f32>) -> Self {
        let mut arena = Arena::default_standard();
        let mut cfg = *CarConfig::octane();
        cfg.dodge_deadzone = rec.dodge_deadzone; // as the trainer does from its config
        let car = arena.pin_mut().add_car(Team::Blue, &cfg);
        let c2cfg = *rec.car2_hitbox.config();
        let car2 = rec.car2.map(|team| arena.pin_mut().add_car(team, &c2cfg));
        let mut s = Self { arena, car, prev_jump: false, boost_tracked: rec.boost_tracked, car2 };
        s.set_ball(first);
        // The wheel rays run before Bullet's step, against the broadphase
        // bounds of the last step: one tick with the ball in place and the car
        // high up away from it (no pads, no contact) moves the ball's bounds
        // there, so the first tick's rays see a ball under the wheels.
        let base = s.state();
        let base2 = car2.map(|id| s.arena.pin_mut().get_car(id));
        let side = if first.get("bx").is_some_and(|x| *x > 0.0) { -3500.0 } else { 3500.0 };
        let mut away = base;
        away.pos = Vec3::new(side, 0.0, 1800.0);
        s.arena.pin_mut().set_car(car, away).unwrap();
        if let (Some(id), Some(mut st)) = (car2, base2) {
            st.pos = Vec3::new(side, 1000.0, 1800.0);
            s.arena.pin_mut().set_car(id, st).unwrap();
        }
        s.arena.pin_mut().step(1);
        if let (Some(id), Some(st)) = (car2, base2) {
            s.arena.pin_mut().set_car(id, st).unwrap();
        }
        s.set_go_pads(&rec.go_pads);
        s.set_ball(first);
        let mut st = base;
        set_kinematics(&mut st, first);
        st.boost = if rec.boost_tracked { boost_of(first) } else { 100.0 };
        // A car placed in the air with its flags set (`carflags`).
        st.has_jumped = first.get("jumped").is_some_and(|v| *v == 1.0);
        st.has_double_jumped = first.get("double_jumped").is_some_and(|v| *v == 1.0);
        // Wheels already on the ball at go (from the settle): not a new
        // contact, so not a touch (#58). The game's wheel order swaps left
        // and right (bit 0 FL, 1 FR, 2 BL, 3 BR).
        if let Some(m) = first.get("wball_mask") {
            let m = *m as u32;
            st.wheels_on_ball = [1, 0, 3, 2].map(|bit| m & (1 << bit) != 0);
        }
        s.arena.pin_mut().set_car(car, st).unwrap();
        s.set_car2(first);
        s
    }
    /// Put the second car in the recorded state (when the row has it).
    fn set_car2(&mut self, r: &HashMap<String, f32>) {
        let Some(id) = self.car2 else { return };
        if r.get("c2_valid") != Some(&1.0) {
            return;
        }
        let mut st = self.arena.pin_mut().get_car(id);
        st.pos = v3(r, "c2_x", "c2_y", "c2_z");
        st.rot_mat = rot_from_quat(r["c2_qx"], r["c2_qy"], r["c2_qz"], r["c2_qw"]);
        st.vel = v3(r, "c2_vx", "c2_vy", "c2_vz");
        st.ang_vel = v3(r, "c2_avx", "c2_avy", "c2_avz");
        st.boost = 100.0;
        self.arena.pin_mut().set_car(id, st).unwrap();
    }
    /// Put the pads the game took before the first row on cooldown: the pad
    /// nearest each (x, y), within 250 uu (for a go pickup, the car's
    /// position).
    fn set_go_pads(&mut self, pads: &[(f32, f32, u32)]) {
        for &(x, y, ticks_ago) in pads {
            let n = self.arena.num_pads();
            let dist = |i: usize| {
                let p = self.arena.get_pad_config(i).position;
                (p.x - x).hypot(p.y - y)
            };
            let Some(i) = (0..n).min_by(|a, b| dist(*a).total_cmp(&dist(*b))) else { continue };
            if dist(i) > 250.0 {
                continue;
            }
            let big = self.arena.get_pad_config(i).is_big;
            let mut st = self.arena.get_pad_state(i);
            st.is_active = false;
            st.cooldown = if big { 10.0 } else { 4.0 } - ticks_ago as f32 / 120.0;
            self.arena.pin_mut().set_pad_state(i, st);
        }
    }
    fn car2_state(&mut self) -> Option<CarState> {
        let id = self.car2?;
        Some(self.arena.pin_mut().get_car(id))
    }
    fn set_boost(&mut self, boost: f32) {
        let mut st = self.state();
        st.boost = boost;
        self.arena.pin_mut().set_car(self.car, st).unwrap();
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
    /// Each car's last ball hit tick (ours, then the second car's), if any.
    fn hit_ticks(&mut self) -> [Option<u64>; 2] {
        let tick = |s: &CarState| s.ball_hit_info.is_valid.then_some(s.ball_hit_info.tick_count_when_hit);
        let ours = tick(&self.state());
        [ours, self.car2_state().and_then(|s| tick(&s))]
    }
    /// Which cars hit the ball since `before` (from `hit_ticks`), and the
    /// sum of their extra hit impulses this tick.
    fn new_hits(&mut self, before: [Option<u64>; 2]) -> ([bool; 2], Vec3) {
        let now = self.hit_ticks();
        let hit = [now[0] != before[0], now[1] != before[1]];
        let mut v = Vec3::new(0.0, 0.0, 0.0);
        if hit[0] {
            v = add(v, self.state().ball_hit_info.extra_hit_vel);
        }
        if hit[1]
            && let Some(s) = self.car2_state()
        {
            v = add(v, s.ball_hit_info.extra_hit_vel);
        }
        (hit, v)
    }
    fn step(&mut self, rec: &Recording, row: &HashMap<String, f32>) {
        let c = controls(rec, row, self.prev_jump, &self.state());
        self.prev_jump = c.jump;
        // The recorder keeps boost full unless the test tracks it.
        if !self.boost_tracked {
            self.set_boost(100.0);
        }
        self.arena.pin_mut().set_car_controls(self.car, c).unwrap();
        if let Some(id) = self.car2 {
            // The recorder keeps the second car's boost full too.
            let mut st = self.arena.pin_mut().get_car(id);
            st.boost = 100.0;
            self.arena.pin_mut().set_car(id, st).unwrap();
            let c2 = CarControls {
                throttle: row.get("c2_throttle").copied().unwrap_or(0.0),
                steer: row.get("c2_steer").copied().unwrap_or(0.0),
                boost: row.get("c2_boost").is_some_and(|v| *v != 0.0),
                handbrake: row.get("c2_handbrake").is_some_and(|v| *v != 0.0),
                ..Default::default()
            };
            self.arena.pin_mut().set_car_controls(id, c2).unwrap();
        }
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

/// RMS and worst absolute value of a scalar error.
#[derive(Default)]
struct ScalarAcc {
    n: u32,
    sq: f32,
    max: f32,
}

impl ScalarAcc {
    fn add(&mut self, e: f32) {
        self.n += 1;
        self.sq += e * e;
        self.max = self.max.max(e.abs());
    }
    fn rms(&self) -> f32 {
        (self.sq / self.n.max(1) as f32).sqrt()
    }
}

/// The game's and RocketSim's jump/flip flags after each tick.
#[derive(Default)]
struct Flags {
    game: Vec<(f32, [Option<bool>; 4])>,
    sim: Vec<(f32, [bool; 4])>,
}

impl Flags {
    // The game sets bDoubleJumped on a dodge as well (run 20261209-221613: it
    // turns on the tick RocketSim starts the flip), so it's compared with
    // RocketSim's has_double_jumped || has_flipped.
    const NAMES: [&str; 4] = ["jumped", "double_jumped_or_dodged", "has_flip", "flipping"];
    const GAME_COLS: [&str; 4] = ["jumped", "double_jumped", "has_flip", "dodging"];

    fn add(&mut self, real: &HashMap<String, f32>, s: &CarState) {
        let tick = real["tick"];
        let g = Self::GAME_COLS.map(|c| real.get(c).filter(|v| !v.is_nan()).map(|v| *v != 0.0));
        self.game.push((tick, g));
        self.sim.push((tick, [s.has_jumped, s.has_double_jumped || s.has_flipped, sim_has_flip(s), s.is_flipping]));
    }

    /// One line, or None when no flag changes in either.
    fn line(&self) -> Option<String> {
        let mut parts = Vec::new();
        let mut any = false;
        for k in 0..4 {
            let g = transitions(self.game.iter().filter_map(|(t, f)| f[k].map(|v| (*t, v))));
            let s = transitions(self.sim.iter().map(|(t, f)| (*t, f[k])));
            any |= !g.is_empty() || !s.is_empty();
            let game = if self.game.iter().any(|(_, f)| f[k].is_some()) { fmt_ticks(&g) } else { "n/a".into() };
            parts.push(format!("{} game {game} sim {}", Self::NAMES[k], fmt_ticks(&s)));
        }
        any.then(|| format!("  flags (+on -off, open loop): {}", parts.join(" | ")))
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

/// Which cars touched the ball in game during the tick before this row: bit
/// 0 ours, bit 1 the second car (OnCarTouch's car, `touch_car`, and either
/// car's OnHitBall).
fn touch_mask(r: &HashMap<String, f32>) -> i32 {
    let mut m = r.get("touch_car").map_or(0, |v| *v as i32);
    if r.get("hit_n").is_some_and(|v| *v > 0.0) {
        m |= 1;
    }
    if r.get("c2_hit_n").is_some_and(|v| *v > 0.0) {
        m |= 2;
    }
    m
}

/// For the per-tick lines: "0" no touch, "1" a touch by a car the recorder
/// didn't name, "o" / "2" / "b" ours, the second car's, both.
fn touch_who(r: &HashMap<String, f32>) -> &'static str {
    if !touched(r) {
        return "0";
    }
    match touch_mask(r) {
        1 if r.contains_key("touch_car") => "o",
        2 => "2",
        3 => "b",
        _ => "1",
    }
}

/// Rows whose state follows a touch in the game.
fn touched(r: &HashMap<String, f32>) -> bool {
    r.get("hit_n").is_some_and(|v| *v > 0.0)
        || r.get("touch_n").is_some_and(|v| *v > 0.0)
        || r.get("c2_hit_n").is_some_and(|v| *v > 0.0)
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
    let mut open_hits2: Vec<f32> = Vec::new();
    let mut boost_open = ScalarAcc::default();
    let mut boost_end = (0.0, 0.0);
    let mut open_pickups: Vec<f32> = Vec::new();
    let mut flags = Flags::default();
    let mut car2_open = Acc::default();
    let mut car2_end = (0.0, 0.0);
    let mut car2_bumps: Vec<f32> = Vec::new();
    for i in 0..rows.len() - 1 {
        let hit_before = sim.hit_ticks();
        let boost_before = sim.state().boost;
        let bump_before = sim.car2.map(|_| sim.state().car_contact.cooldown_timer);
        sim.step(rec, &rows[i]);
        let mut s = sim.state();
        let real = &rows[i + 1];
        if rec.boost_tracked {
            if s.boost - boost_before > PICKUP_MIN {
                open_pickups.push(real["tick"]);
            }
            if boost_of(real) - boost_of(&rows[i]) < SETBOOST_DROP {
                // `setboost`: the recorder set it; follow.
                sim.set_boost(boost_of(real));
                s = sim.state();
            }
            let e = s.boost - boost_of(real);
            boost_open.add(e);
            boost_end = (s.boost, boost_of(real));
        }
        flags.add(real, &s);
        if let Some(c2) = sim.car2_state() {
            // RocketSim restarts the bump cooldown on each car-car hit.
            if bump_before.is_some_and(|b| s.car_contact.cooldown_timer > b) {
                car2_bumps.push(real["tick"]);
            }
            if real.get("c2_valid") == Some(&1.0) {
                let e = (
                    len(sub(c2.pos, v3(real, "c2_x", "c2_y", "c2_z"))),
                    len(sub(c2.vel, v3(real, "c2_vx", "c2_vy", "c2_vz"))),
                    angle_between(&c2.rot_mat, &rot_from_quat(real["c2_qx"], real["c2_qy"], real["c2_qz"], real["c2_qw"])),
                    len(sub(c2.ang_vel, v3(real, "c2_avx", "c2_avy", "c2_avz"))),
                );
                car2_open.add(e.0, e.1, e.2, e.3);
                car2_end = (e.0, e.1);
            }
        }
        if ball_moves {
            let (hit, extra) = sim.new_hits(hit_before);
            let sim_hit = hit[0] || hit[1];
            if hit[0] {
                open_hits.push(real["tick"]);
            }
            if hit[1] {
                open_hits2.push(real["tick"]);
            }
            let mut b = sim.ball();
            if sim_hit && hit_impulse_pending(rows, i + 1) {
                b.vel = sub(b.vel, extra);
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
    let mut one_hits2: Vec<f32> = Vec::new();
    let mut boost_one = ScalarAcc::default();
    let mut one_pickups: Vec<f32> = Vec::new();
    let mut car2_one = Acc::default();
    // The game's hit impulse missing from the current row (hit_impulse_pending).
    let mut pending = Vec3::new(0.0, 0.0, 0.0);
    for i in 0..rows.len() - 1 {
        let mut st = sim.state();
        set_kinematics(&mut st, &rows[i]);
        if rec.boost_tracked {
            st.boost = boost_of(&rows[i]);
        }
        sim.arena.pin_mut().set_car(sim.car, st).unwrap();
        sim.set_car2(&rows[i]);
        if ball_moves {
            sim.set_ball(&rows[i]);
            let mut b = sim.ball();
            b.vel = Vec3::new(b.vel.x + pending.x, b.vel.y + pending.y, b.vel.z + pending.z);
            sim.arena.pin_mut().set_ball(b);
        }
        pending = Vec3::new(0.0, 0.0, 0.0);
        let hit_before = sim.hit_ticks();
        sim.step(rec, &rows[i]);
        let s = sim.state();
        let real = &rows[i + 1];
        if ball_moves {
            let (hit, extra) = sim.new_hits(hit_before);
            let sim_hit = hit[0] || hit[1];
            if hit[0] {
                one_hits.push(real["tick"]);
            }
            if hit[1] {
                one_hits2.push(real["tick"]);
            }
            let mut b = sim.ball();
            if sim_hit && hit_impulse_pending(rows, i + 1) {
                pending = extra;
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
                    "  ball one  {:5} dv {:7.2} dw {:6.3} touch real {} sim {}{} | sim v {} w {} | real v {} w {}{}",
                    real["tick"], e.1, e.2, touch_who(real), u8::from(hit[0]), u8::from(hit[1]), fmt_v(b.vel),
                    fmt_v(b.ang_vel), fmt_v(rv), fmt_v(v3(real, "bavx", "bavy", "bavz")),
                    if sim_hit { format!(" | sim hit impulse {}", fmt_v(extra)) } else { String::new() }
                );
            }
        }
        if rec.boost_tracked {
            let real = &rows[i + 1];
            if s.boost - boost_of(&rows[i]) > PICKUP_MIN {
                one_pickups.push(real["tick"]);
            }
            if boost_of(real) - boost_of(&rows[i]) >= SETBOOST_DROP {
                boost_one.add(s.boost - boost_of(real));
            }
        }
        if let Some(c2) = sim.car2_state() {
            let real = &rows[i + 1];
            if real.get("c2_valid") == Some(&1.0) && rows[i].get("c2_valid") == Some(&1.0) {
                car2_one.add(
                    len(sub(c2.pos, v3(real, "c2_x", "c2_y", "c2_z"))),
                    len(sub(c2.vel, v3(real, "c2_vx", "c2_vy", "c2_vz"))),
                    0.0,
                    len(sub(c2.ang_vel, v3(real, "c2_avx", "c2_avy", "c2_avz"))),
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
        let ticks = |v: &[f32]| fmt_ticks(v);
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
        if rec.car2.is_some() {
            // Who touched in game, when the recorder says (`touch_car`, `c2_hit_n`).
            let game_by = |bit: i32| -> String {
                if !rows[0].contains_key("touch_car") {
                    return "n/a".into();
                }
                let t: Vec<f32> = rows[1..].iter().filter(|r| touch_mask(r) & bit != 0).map(|r| r["tick"]).collect();
                ticks(&t)
            };
            let _ = writeln!(
                out,
                "  ball touches by car: ours game {} RocketSim one step {} | car2 game {} RocketSim open loop {} one step {}",
                game_by(1),
                ticks(&one_hits),
                game_by(2),
                ticks(&open_hits2),
                ticks(&one_hits2)
            );
        }
        balls.push(BallResult { name: rec.name.clone(), one_dv: v1, touch_dv: tv, open_pos: p, end_pos: ball_end.0 });
    }
    if rec.boost_tracked {
        // Pad events from the recorder: tick:x,y and + (picked up) or - (respawned).
        let pads: Vec<String> = rows[1..]
            .iter()
            .filter(|r| r.get("pad_n").is_some_and(|n| *n > 0.0))
            .map(|r| {
                let picked = r["pad_picked"];
                let state = if picked == 1.0 { "+" } else if picked == 0.0 { "-" } else { "?" };
                format!("{}:{:.0},{:.0}{state}", r["tick"], r["pad_x"], r["pad_y"])
            })
            .collect();
        let _ = writeln!(
            out,
            "  boost: open loop rms {:5.2} max {:5.2}, final sim {:5.1} game {:5.1} | one step rms {:5.3} max {:5.3} | pickups game {} RocketSim open loop {} one step {} | pad events {}",
            boost_open.rms(), boost_open.max, boost_end.0, boost_end.1, boost_one.rms(), boost_one.max,
            fmt_ticks(&boost_pickups(rows)), fmt_ticks(&open_pickups), fmt_ticks(&one_pickups),
            if rows[0].contains_key("pad_n") { fmt_ticks(&pads) } else { "n/a".into() }
        );
    }
    if let Some(line) = flags.line() {
        let _ = writeln!(out, "{line}");
    }
    if rec.car2.is_some() {
        let [p, v, a, _] = car2_open.rms();
        let [_, v1, _, av1] = car2_one.rms();
        let game_bumps: Vec<f32> =
            rows[1..].iter().filter(|r| r.get("bump_n").is_some_and(|n| *n > 0.0)).map(|r| r["tick"]).collect();
        let demoed: Vec<f32> = rows[1..].iter().filter(|r| r.get("c2_valid") == Some(&0.0)).map(|r| r["tick"]).collect();
        let _ = writeln!(
            out,
            "  car2: open loop rms pos {p:7.1} vel {v:6.1} ang {a:5.1}, final pos {:7.1} vel {:6.1} | one step rms car2 dv {v1:6.2} dw {av1:6.3} | car-car hits game {} RocketSim open loop {} | car2 missing (demolished) from {} | hitbox {:?} ({})",
            car2_end.0, car2_end.1, fmt_ticks(&game_bumps), fmt_ticks(&car2_bumps),
            demoed.first().map_or("never".to_owned(), |t| format!("tick {t}")),
            rec.car2_hitbox, rec.car2_hitbox_from
        );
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
        eprintln!("usage: physcmp <run dir | test.phys.csv>... [--ticks] [--car2=octane|dominus|plank|breakout|hybrid|merc]");
        std::process::exit(2);
    }

    // The quaternion convention must give RocketSim's axes: yaw 90 faces +y.
    let r = rot_from_quat(0.0, 0.0, std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2);
    assert!((r.forward.y - 1.0).abs() < 1e-5, "quaternion convention");

    rocketsim_rs::init(Some(MESH_DIR), true);
    let mut balls = Vec::new();
    // `--car2=<preset>`: the second car's hitbox for recordings from before
    // the plugin wrote it (`# hitbox` header), e.g. --car2=dominus.
    let car2_override = args.iter().find_map(|a| a.strip_prefix("--car2=")).map(|s| {
        Hitbox::parse(s).unwrap_or_else(|| panic!("--car2: one of {:?}", Hitbox::ALL))
    });
    for f in files {
        let mut rec = load(&f);
        if let Some(h) = car2_override {
            rec.car2_hitbox = h;
            rec.car2_hitbox_from = "--car2";
        }
        print!("{}", compare(&rec, per_tick, &mut balls));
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

#[cfg(test)]
mod tests {
    use super::*;

    fn row(tick: f32, boost: f32) -> HashMap<String, f32> {
        HashMap::from([("tick".to_owned(), tick), ("boost_amount".to_owned(), boost)])
    }

    #[test]
    fn boost_tracking_and_pickups() {
        // Refilled every tick: always 1.0 (or -1 with no boost component).
        assert!(!boost_varies(&[row(1.0, 1.0), row(2.0, 1.0), row(3.0, -1.0)]));
        // Consumption, a small pad (+12), then a setboost drop: one pickup.
        let rows = [row(1.0, 0.50), row(2.0, 0.4972), row(3.0, 0.6172), row(4.0, 0.6144), row(5.0, 0.0)];
        assert!(boost_varies(&rows));
        assert_eq!(boost_pickups(&rows), vec![3.0]);
    }

    #[test]
    fn flag_transitions() {
        let t = transitions([(1.0, false), (2.0, true), (3.0, true), (4.0, false)]);
        assert_eq!(t, vec!["+2", "-4"]);
        assert!(transitions([(1.0, true), (2.0, true)]).is_empty());
        assert_eq!(fmt_ticks(&[1, 2, 3, 4, 5, 6, 7, 8]), "[1 2 3 4 5 6 ..+2]");
    }

    #[test]
    fn flags_line_only_on_change() {
        let mut f = Flags::default();
        assert!(f.line().is_none());
        f.game.push((1.0, [Some(false), Some(false), None, None]));
        f.game.push((2.0, [Some(true), Some(false), None, None]));
        f.sim.push((1.0, [false; 4]));
        f.sim.push((2.0, [true, false, false, false]));
        let line = f.line().unwrap();
        assert!(line.contains("jumped game [+2] sim [+2]"), "{line}");
        assert!(line.contains("has_flip game n/a"), "{line}");
        // physscore.py's segment pattern must not match the extra lines.
        assert!(!line.contains("open rms pos"));
    }
}
