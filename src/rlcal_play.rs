//! Playing an RLCal script test (`rlcal::ScriptTest`) in RocketSim the way the
//! plugin plays it in game: car and ball held at their start positions (no
//! velocity) for the settle, then at "go" the start velocities and
//! `carflags`, and one tick with no input (the go tick, tick 0), then the
//! segments from tick 1. Input goes through the game's quantization and
//! sensitivity, and an air jump press through the dodge substitution, as
//! physcmp does for recordings.
//!
//! Used by `rlcal_sim` (predictions per test) and `airdribble_search` (input
//! search over many rollouts: [`prepare`] once, then [`play`] per candidate).

use crate::input::{DodgeInput, TickInput, quantize, rl_dodge_controls};
use crate::rlcal::{ScriptBody, ScriptSeg, ScriptTest, axes_from_rot_deg};
use rocketsim_rs::{
    cxx::UniquePtr,
    math::{RotMat, Vec3},
    sim::{Arena, BallState, BoostPadState, CarConfig, CarControls, CarState, Team},
};

pub const DT: f32 = 1.0 / 120.0;
pub const GRAVITY_Z: f32 = -650.0;
pub const BALL_DRAG: f32 = 0.03;
/// Game wheel names for RocketSim's wheel order (0 front right, 1 front
/// left, 2 back right, 3 back left; the game's order swaps left and right).
pub const WHEEL_NAMES: [&str; 4] = ["FR", "FL", "BR", "BL"];

/// Steering and air sensitivity and the dodge deadzone.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub steer_sens: f32,
    pub air_sens: f32,
    pub dodge_deadzone: f32,
}

impl Default for Settings {
    /// The user's settings.
    fn default() -> Self {
        Self { steer_sens: 1.35, air_sens: 1.35, dodge_deadzone: 0.40 }
    }
}

impl Settings {
    /// These settings with a test's `input` overrides.
    pub fn for_test(self, t: &ScriptTest) -> Self {
        let mut s = self;
        for (k, val) in &t.input {
            match k.as_str() {
                "steering_sensitivity" => s.steer_sens = *val,
                "air_sensitivity" => s.air_sens = *val,
                "dodge_threshold" => s.dodge_deadzone = *val,
                _ => {}
            }
        }
        s
    }
}

pub fn v(a: [f32; 3]) -> Vec3 {
    Vec3::new(a[0], a[1], a[2])
}
pub fn arr(a: Vec3) -> [f32; 3] {
    [a.x, a.y, a.z]
}
pub fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn norm(a: [f32; 3]) -> f32 {
    dot(a, a).sqrt()
}

fn rot_mat(rot: [f32; 3]) -> RotMat {
    let [f, r, u] = axes_from_rot_deg(rot);
    RotMat { forward: v(f), right: v(r), up: v(u) }
}

/// One simulated tick.
pub struct Tick {
    pub car0: CarState,
    pub car1: CarState,
    pub ball0: BallState,
    pub ball1: BallState,
    pub controls: CarControls,
    /// The input before the dodge substitution (as a recording's `input`).
    pub input: TickInput,
    pub jump_pressed: bool,
    /// Suspension rays (RocketSim order) that hit the ball this tick
    /// (`CarState::wheels_on_ball`, vendor/PATCHES.md #55).
    pub wheel_ball: [bool; 4],
    /// A body (hitbox) touch of the ball, not one the wheels explain.
    pub hit: bool,
    pub extra: bool,
    pub car2_hit: bool,
    pub car2_extra: bool,
    /// Index of the script segment this tick played (the go tick: 0; with a
    /// policy, scripted tick i is segment i - 1).
    pub seg: usize,
    /// The ball is in a goal after this tick (`Arena::is_ball_scored`).
    pub scored: bool,
    /// The arena's tick count after this tick.
    pub arena_tick: u64,
}

impl Tick {
    pub fn wheels_on_ball(&self) -> usize {
        self.wheel_ball.iter().filter(|w| **w).count()
    }

    /// No car touched the ball this tick (hitbox or wheels), yet its velocity
    /// changed by more than 1 uu/s beyond gravity and drag: it hit the world.
    pub fn ball_world(&self) -> bool {
        let car = self.hit || self.car2_hit || self.wheel_ball.iter().any(|w| *w);
        !car && norm(sub(arr(self.ball1.vel), free_ball_vel(&self.ball0))) > 1.0
    }
}

pub struct Run {
    pub ticks: Vec<Tick>,
    /// The arena's tick count and boost pads at go, before the go tick (for
    /// writing the run as a trainer recording).
    pub go_arena_tick: u64,
    pub go_pads: Vec<BoostPadState>,
}

/// How far the ball's surface is from the car's hitbox (uu, 0 inside), from
/// the state at the start of the tick. Since vendor/PATCHES.md #55 a wheel on
/// the ball can also set `ball_hit_info` (since #58 only when a new wheel joins
/// 18+ ticks after the last touch), so on a tick with wheels on the ball a
/// body hit is told apart by this gap: RocketSim's car-ball contacts form
/// within 1.905 uu of the box (#31).
pub fn hitbox_gap(cfg: &CarConfig, car0: &CarState, ball0: &BallState, radius: f32) -> f32 {
    let d = sub(arr(ball0.pos), arr(car0.pos));
    let axes = [arr(car0.rot_mat.forward), arr(car0.rot_mat.right), arr(car0.rot_mat.up)];
    let (half, off) = (arr(cfg.hitbox_size), arr(cfg.hitbox_pos_offset));
    let out: f32 = (0..3)
        .map(|k| {
            let local = dot(d, axes[k]) - off[k];
            (local.abs() - half[k] / 2.0).max(0.0).powi(2)
        })
        .sum();
    (out.sqrt() - radius).max(0.0)
}

/// Contact within this gap counts as a body hit (#31's 1.905 uu).
pub const HITBOX_GAP_MAX: f32 = 1.95;

/// The controls RocketSim gets, and the input before the dodge substitution.
pub fn controls(seg: &ScriptSeg, s: Settings, car: &CarState, ball: &BallState, prev_jump: bool) -> (CarControls, TickInput) {
    let sens = |x: f32, k: f32| (quantize(x) * k).clamp(-1.0, 1.0);
    let mut steer = seg.steer;
    let target = if seg.aim_ball { Some(arr(ball.pos)) } else { seg.aim };
    if let Some(t) = target {
        // The plugin's aim: the angle to the point in the car's own frame.
        let d = sub(t, arr(car.pos));
        let angle = dot(d, arr(car.rot_mat.right)).atan2(dot(d, arr(car.rot_mat.forward)));
        steer = (angle * seg.aim_gain).clamp(-1.0, 1.0);
    }
    let input = TickInput {
        controls: CarControls {
            throttle: quantize(seg.throttle),
            steer: sens(steer, s.steer_sens),
            pitch: sens(seg.pitch, s.air_sens),
            yaw: sens(seg.yaw, s.air_sens),
            roll: sens(seg.roll, s.air_sens),
            jump: seg.jump,
            boost: seg.boost,
            handbrake: seg.handbrake,
        },
        // The plugin's dodge stick: forward = -pitch, strafe = yaw.
        dodge: DodgeInput { forward: quantize(-seg.pitch), right: quantize(seg.yaw), roll: quantize(seg.roll) },
    };
    (rl_dodge_controls(&input, prev_jump, car.is_on_ground, car.is_flipping, s.dodge_deadzone), input)
}

fn place_car(arena: &mut UniquePtr<Arena>, id: u32, b: &ScriptBody, with_vel: bool) {
    let mut st = arena.pin_mut().get_car(id);
    st.pos = v(b.pos);
    st.rot_mat = rot_mat(b.rot);
    st.vel = v(if with_vel { b.vel } else { [0.0; 3] });
    st.ang_vel = v(if with_vel { b.angvel } else { [0.0; 3] });
    arena.pin_mut().set_car(id, st).unwrap();
}

fn place_ball(arena: &mut UniquePtr<Arena>, b: &ScriptBody, with_vel: bool) {
    let mut st = arena.pin_mut().get_ball();
    st.pos = v(b.pos);
    st.vel = v(if with_vel { b.vel } else { [0.0; 3] });
    st.ang_vel = v(if with_vel { b.angvel } else { [0.0; 3] });
    arena.pin_mut().set_ball(st);
}

fn set_boost(arena: &mut UniquePtr<Arena>, id: u32, amount: f32) {
    let mut st = arena.pin_mut().get_car(id);
    st.boost = amount;
    arena.pin_mut().set_car(id, st).unwrap();
}

/// A test's arena after the settle, just before go.
pub struct Prepared {
    arena: UniquePtr<Arena>,
    car: u32,
    car2: Option<u32>,
    cfg: CarConfig,
    settings: Settings,
    /// The settled states, to restore into a reused arena ([`play_in`]).
    car_state: CarState,
    car2_state: Option<CarState>,
    ball_state: BallState,
    pads: Vec<BoostPadState>,
}

impl Prepared {
    /// The arena as it is at go (before the go tick) and the car's id, to step
    /// a test by hand.
    pub fn start(&self, t: &ScriptTest) -> (UniquePtr<Arena>, u32) {
        let mut arena = self.arena.clone(false);
        go(&mut arena, self, t, &Perturb::default());
        (arena, self.car)
    }

    /// An arena to reuse with [`play_in`] (building one is the slow part of
    /// a run).
    pub fn workspace(&self) -> UniquePtr<Arena> {
        self.arena.clone(false)
    }
}

/// A change to the start state at go, for robustness checks: added to the
/// car's and the ball's position and velocity (uu, uu/s) after the settle.
#[derive(Clone, Copy, Debug, Default)]
pub struct Perturb {
    pub car_pos: [f32; 3],
    pub car_vel: [f32; 3],
    pub ball_pos: [f32; 3],
    pub ball_vel: [f32; 3],
}

/// Run the settle: car and ball held still every tick, no input.
pub fn prepare(t: &ScriptTest, base: Settings) -> Prepared {
    let s = base.for_test(t);
    let mut arena = Arena::default_standard();
    let mut cfg = *CarConfig::octane();
    cfg.dodge_deadzone = s.dodge_deadzone;
    let car = arena.pin_mut().add_car(Team::Blue, &cfg);
    let car2 = t.car2.map(|_| arena.pin_mut().add_car(Team::Orange, CarConfig::octane()));
    let start_boost = t.boost.unwrap_or(100.0);
    for _ in 0..(t.settle * 120.0).round() as u32 {
        place_car(&mut arena, car, &t.car, false);
        set_boost(&mut arena, car, start_boost);
        place_ball(&mut arena, &t.ball, false);
        if let (Some(id), Some(b)) = (car2, &t.car2) {
            place_car(&mut arena, id, b, false);
        }
        arena.pin_mut().set_car_controls(car, CarControls::default()).unwrap();
        if let Some(id) = car2 {
            arena.pin_mut().set_car_controls(id, CarControls::default()).unwrap();
        }
        arena.pin_mut().step(1);
    }
    let car_state = arena.pin_mut().get_car(car);
    let car2_state = car2.map(|id| arena.pin_mut().get_car(id));
    let ball_state = arena.pin_mut().get_ball();
    let pads = (0..arena.num_pads()).map(|i| arena.get_pad_state(i)).collect();
    Prepared { arena, car, car2, cfg, settings: s, car_state, car2_state, ball_state, pads }
}

/// Play a test from its prepared settle (the arena is cloned, so one
/// `Prepared` serves many runs). `t`'s segments may differ from the ones it
/// was prepared with; its start state and settle must not.
pub fn play(p: &Prepared, t: &ScriptTest, d: &Perturb) -> Run {
    let mut arena = p.arena.clone(false);
    run_from(&mut arena, p, t, d)
}

/// [`play`] in an arena from [`Prepared::workspace`], reused across runs: the
/// settled car and ball states are restored into it first. Faster than
/// `play`; matches it as long as nothing outside the car and ball states
/// matters (the arena's tick count; boost pads are restored too).
pub fn play_in(arena: &mut UniquePtr<Arena>, p: &Prepared, t: &ScriptTest, d: &Perturb) -> Run {
    restore(arena, p);
    run_from(arena, p, t, d)
}

fn run_from(arena: &mut UniquePtr<Arena>, p: &Prepared, t: &ScriptTest, d: &Perturb) -> Run {
    run_source(arena, p, t, d, None).0
}

/// A feedback policy: the segment input for scripted tick `i` (1 on), given
/// the car and ball before that tick. Returns `None` to end the run.
pub type Policy<'a> = &'a mut dyn FnMut(usize, &CarState, &BallState) -> Option<ScriptSeg>;

/// Play a test's start (its segments are ignored) with a policy choosing
/// each tick's input, in a reused arena as [`play_in`]. Returns the run and
/// the input of every scripted tick after the go tick: replaying those as
/// 1-tick segments (or merged runs of equal ones) gives the same run.
pub fn play_policy(arena: &mut UniquePtr<Arena>, p: &Prepared, t: &ScriptTest, d: &Perturb, f: Policy) -> (Run, Vec<ScriptSeg>) {
    restore(arena, p);
    run_source(arena, p, t, d, Some(f))
}

fn restore(arena: &mut UniquePtr<Arena>, p: &Prepared) {
    arena.pin_mut().set_car(p.car, p.car_state).unwrap();
    if let (Some(id), Some(st)) = (p.car2, p.car2_state) {
        arena.pin_mut().set_car(id, st).unwrap();
    }
    arena.pin_mut().set_ball(p.ball_state);
    for (i, pad) in p.pads.iter().enumerate() {
        arena.pin_mut().set_pad_state(i, *pad);
    }
}

/// Go: a test's start positions, velocities and flags.
fn go(arena: &mut UniquePtr<Arena>, p: &Prepared, t: &ScriptTest, d: &Perturb) {
    let (car, car2) = (p.car, p.car2);
    let start_boost = t.boost.unwrap_or(100.0);
    let add = |a: [f32; 3], b: [f32; 3]| [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
    // Go: velocities and flags, then the go tick with no input.
    let car_b = ScriptBody { pos: add(t.car.pos, d.car_pos), vel: add(t.car.vel, d.car_vel), ..t.car };
    let ball_b = ScriptBody { pos: add(t.ball.pos, d.ball_pos), vel: add(t.ball.vel, d.ball_vel), ..t.ball };
    if d.car_pos == [0.0; 3] {
        // Keep the settled suspension state's position exactly.
        let mut st = arena.pin_mut().get_car(car);
        st.vel = v(car_b.vel);
        st.ang_vel = v(car_b.angvel);
        st.pos = v(car_b.pos);
        st.rot_mat = rot_mat(car_b.rot);
        arena.pin_mut().set_car(car, st).unwrap();
    } else {
        place_car(arena, car, &car_b, true);
    }
    place_ball(arena, &ball_b, true);
    if let (Some(id), Some(b)) = (car2, &t.car2) {
        place_car(arena, id, b, true);
    }
    {
        let mut st = arena.pin_mut().get_car(car);
        st.boost = start_boost;
        if t.flag_jumped {
            st.has_jumped = true;
        }
        if t.flag_double_jumped {
            st.has_double_jumped = true;
        }
        arena.pin_mut().set_car(car, st).unwrap();
    }
}

fn run_source(
    arena: &mut UniquePtr<Arena>,
    p: &Prepared,
    t: &ScriptTest,
    d: &Perturb,
    mut policy: Option<Policy>,
) -> (Run, Vec<ScriptSeg>) {
    let (car, car2, s) = (p.car, p.car2, p.settings);
    let c2_controls = CarControls {
        throttle: quantize(t.car2_input.throttle),
        steer: quantize(t.car2_input.steer),
        boost: t.car2_input.boost,
        handbrake: t.car2_input.handbrake,
        ..Default::default()
    };

    go(arena, p, t, d);

    let idle = ScriptSeg::default();
    let ball_radius = arena.get_ball_radius();
    let go_arena_tick = arena.get_tick_count();
    let go_pads = (0..arena.num_pads()).map(|i| arena.get_pad_state(i)).collect();
    let mut prev_jump = false;
    let mut ticks = Vec::new();
    let mut chosen = Vec::new();
    // The go tick (no input), then the segments; a segment ends when its
    // length runs out or, with `until`, on the first tick that starts with
    // its condition true (as the plugin's advance_segments). With a policy,
    // the policy chooses every tick after the go tick.
    let (mut seg_i, mut seg_ticks) = (0usize, 0u32);
    for i in 0.. {
        let go = i == 0;
        if !go && policy.is_none() {
            let c0 = arena.pin_mut().get_car(car);
            let b0 = arena.pin_mut().get_ball();
            while let Some(sg) = t.segments.get(seg_i) {
                let until = sg.until.is_some_and(|u| u.holds(c0.is_on_ground, arr(c0.pos), arr(b0.pos), b0.vel.z));
                if seg_ticks < sg.tick_count() && !until {
                    break;
                }
                seg_i += 1;
                seg_ticks = 0;
            }
            if seg_i >= t.segments.len() {
                break;
            }
        }
        let first = !go && policy.is_none() && seg_ticks == 0;
        if !go {
            seg_ticks += 1;
        }
        if first && let Some(b) = t.segments[seg_i].setboost {
            set_boost(arena, car, b);
        }
        if t.boost.is_none() {
            set_boost(arena, car, 100.0);
        }
        if let Some(id) = car2 {
            set_boost(arena, id, 100.0);
            arena.pin_mut().set_car_controls(id, c2_controls).unwrap();
        }
        let car0 = arena.pin_mut().get_car(car);
        let ball0 = arena.pin_mut().get_ball();
        let c2_0 = car2.map(|id| arena.pin_mut().get_car(id));
        let owned;
        let seg: &ScriptSeg = if go {
            &idle
        } else if let Some(f) = policy.as_mut() {
            let Some(sg) = f(i, &car0, &ball0) else { break };
            chosen.push(sg.clone());
            seg_i = i - 1;
            owned = sg;
            &owned
        } else {
            &t.segments[seg_i]
        };
        let (c, input) =
            if seg.manual { (CarControls::default(), TickInput::default()) } else { controls(seg, s, &car0, &ball0, prev_jump) };
        let jump_pressed = c.jump && !prev_jump;
        prev_jump = c.jump;
        arena.pin_mut().set_car_controls(car, c).unwrap();
        arena.pin_mut().step(1);
        let car1 = arena.pin_mut().get_car(car);
        let ball1 = arena.pin_mut().get_ball();
        let changed = |a: &CarState, b: &CarState| {
            (
                b.ball_hit_info.is_valid
                    && (!a.ball_hit_info.is_valid || a.ball_hit_info.tick_count_when_hit != b.ball_hit_info.tick_count_when_hit),
                // A wheel touch (#55) validates ball_hit_info without an extra
                // impulse, so compare the impulse's tick even on the first touch.
                b.ball_hit_info.is_valid
                    && a.ball_hit_info.tick_count_when_extra_impulse_applied
                        != b.ball_hit_info.tick_count_when_extra_impulse_applied,
            )
        };
        let (touch, extra) = changed(&car0, &car1);
        // A touch is a body hit unless the wheels on the ball explain it.
        let wheel_ball = car1.wheels_on_ball;
        let hit = touch
            && (extra || !wheel_ball.iter().any(|w| *w) || hitbox_gap(&p.cfg, &car0, &ball0, ball_radius) < HITBOX_GAP_MAX);
        let (car2_hit, car2_extra) = match (car2, c2_0) {
            (Some(id), Some(a)) => {
                let b = arena.pin_mut().get_car(id);
                let (t, e) = changed(&a, &b);
                let on_ball = b.wheels_on_ball.iter().any(|w| *w);
                (t && (e || !on_ball || hitbox_gap(CarConfig::octane(), &a, &ball0, ball_radius) < HITBOX_GAP_MAX), e)
            }
            _ => (false, false),
        };
        let scored = arena.is_ball_scored();
        let arena_tick = arena.get_tick_count();
        ticks.push(Tick {
            car0,
            car1,
            ball0,
            ball1,
            controls: c,
            input,
            jump_pressed,
            wheel_ball,
            hit,
            extra,
            car2_hit,
            car2_extra,
            seg: seg_i,
            scored,
            arena_tick,
        });
    }
    (Run { ticks, go_arena_tick, go_pads }, chosen)
}

/// Settle and play a test as the plugin does, in the settle's own arena: a
/// cloned arena (`play`) doesn't carry Bullet's contact state over, so a car
/// resting on a surface at go can play a little differently there.
pub fn simulate(t: &ScriptTest, base: Settings) -> Run {
    let mut p = prepare(t, base);
    let mut arena = std::mem::replace(&mut p.arena, UniquePtr::null());
    run_from(&mut arena, &p, t, &Perturb::default())
}

/// RocketSim's flip availability as physcmp's `has_flip`.
pub fn has_flip(s: &CarState) -> bool {
    s.is_on_ground || (!s.has_flipped && !s.has_double_jumped && s.air_time_since_jump < 1.25)
}

/// The ticks on which a car in the air (no wheel on the world) has its flip
/// restored.
pub fn reset_ticks(run: &Run) -> Vec<usize> {
    let lost = |s: &CarState| s.has_double_jumped || s.has_flipped || (s.has_jumped && !s.is_jumping);
    run.ticks
        .iter()
        .enumerate()
        .filter(|(_, x)| !x.car1.wheels_have_world_contact && lost(&x.car0) && !lost(&x.car1))
        .map(|(i, _)| i)
        .collect()
}

/// The ball's velocity after a tick with no contact: gravity, then Bullet's
/// linear damping.
pub fn free_ball_vel(b: &BallState) -> [f32; 3] {
    let k = (1.0 - BALL_DRAG).powf(DT);
    [b.vel.x * k, b.vel.y * k, (b.vel.z + GRAVITY_Z * DT) * k]
}
