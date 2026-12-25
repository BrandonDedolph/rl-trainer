//! Rocket League `.replay` files as recordings (brief §13): one player's car
//! and the ball, filled in to 120 ticks/s, for the replay view and as a
//! reference path.
//!
//! A replay holds car and ball states about 30 times a second. Its frame
//! times are not exact, so the ticks between two states come from the motion
//! itself: distance moved over mean velocity is a whole number of ticks.
//! In some files every actor shares one clock; in others each car is sampled
//! on different ticks from the ball ([`Clip::in_step`]), and then the
//! car's place relative to the ball is off by several ticks.
//!
//! The states between samples are interpolated, and pitch, yaw and roll
//! inputs aren't in the file: re-simulating an import does not reproduce it.

use std::collections::{BTreeMap, HashMap};

use boxcars::{Attribute, HeaderProp, ParserBuilder, RigidBody};
use rocketsim_rs::sim::CarConfig;

use crate::record::{Ball, Car, CarInfo, Controls, End, Frame, Header, Input, InputSettings, Kind, RawPad, Recording, Start, V3};

/// A physics state from the file. Units: uu, uu/s, rad/s.
#[derive(Debug, Clone, Copy)]
pub struct State {
    pub pos: V3,
    pub quat: [f32; 4],
    pub vel: V3,
    pub ang_vel: V3,
}

impl From<&RigidBody> for State {
    fn from(b: &RigidBody) -> Self {
        let v = |v: Option<boxcars::Vector3f>, s: f32| v.map_or([0.0; 3], |v| [v.x * s, v.y * s, v.z * s]);
        Self {
            pos: [b.location.x, b.location.y, b.location.z],
            quat: [b.rotation.x, b.rotation.y, b.rotation.z, b.rotation.w],
            vel: v(b.linear_velocity, 1.0),
            ang_vel: v(b.angular_velocity, 0.01),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Held {
    pub throttle: f32,
    pub steer: f32,
    pub handbrake: bool,
    /// 0-100.
    pub boost: f32,
    pub boosting: bool,
    pub jumping: bool,
    pub dodging: bool,
    /// The dodge's torque over the game's (260, 224) for a full roll and
    /// pitch: a unit vector (RocketSim's `flip_rel_torque`).
    pub dodge_torque: V3,
}

#[derive(Default)]
struct Track {
    team: u8,
    states: BTreeMap<usize, State>,
    held: BTreeMap<usize, Held>,
    /// Frames where the game gave the player their flip back.
    refreshed: Vec<usize>,
}

pub struct Replay {
    times: Vec<f32>,
    ball: BTreeMap<usize, State>,
    players: BTreeMap<String, Track>,
    /// Goals: the frame and the scorer, from the file's header.
    goals: Vec<(usize, String)>,
}

/// One car and the ball from one replay frame to the next.
#[derive(Debug, Clone, Copy)]
pub struct Step {
    pub frame: usize,
    pub ticks: u32,
    pub car: [State; 2],
    pub ball: [State; 2],
    pub held: [Held; 2],
    /// Frames since this car last jumped or dodged.
    pub since_jump: usize,
    /// Ticks into the dodge, if dodging (to within a sample).
    pub dodge_ticks: Option<u32>,
    /// How far the powerslide is in (RocketSim's `handbrake_val`), followed
    /// from the button: in at 5/s, out at 2/s.
    pub slide: f32,
    /// The game gave the flip back in this step or the two after it.
    pub reset: bool,
    /// Distance to the nearest other car (uu).
    pub nearest_car: f32,
}

pub struct Clip {
    pub recording: Recording,
    /// Whether the car and the ball were sampled on the same ticks.
    pub in_step: bool,
    /// Recording ticks where the game gave the flip back.
    pub refreshed: Vec<u32>,
}

/// Ticks between two states, or `None` if the motion can't tell (slow, or a
/// hit in between).
fn ticks_between(a: &State, b: &State) -> Option<u32> {
    let (mut moved, mut speed2, mut dv2) = (0.0, 0.0, 0.0);
    for i in 0..3 {
        let v = 0.5 * (a.vel[i] + b.vel[i]);
        moved += (b.pos[i] - a.pos[i]) * v;
        speed2 += v * v;
        dv2 += (b.vel[i] - a.vel[i]).powi(2);
    }
    if speed2 < 300.0 * 300.0 || dv2 > 150.0 * 150.0 {
        return None;
    }
    let n = 120.0 * moved / speed2;
    ((n - n.round()).abs() < 0.12 && (0.5..40.0).contains(&n)).then(|| n.round() as u32)
}

/// As [`ticks_between`], but the nearest whole number for boosting, turning
/// and light touches too: for playing a clip smoothly, not for physics.
fn about_ticks_between(a: &State, b: &State) -> Option<u32> {
    let (mut moved, mut speed2, mut dv2) = (0.0, 0.0, 0.0);
    for i in 0..3 {
        let v = 0.5 * (a.vel[i] + b.vel[i]);
        moved += (b.pos[i] - a.pos[i]) * v;
        speed2 += v * v;
        dv2 += (b.vel[i] - a.vel[i]).powi(2);
    }
    let n = 120.0 * moved / speed2;
    // Where in the gap the speed changed moves `n` by up to n/2 * dv / speed.
    (speed2 > 300.0 * 300.0 && dv2 < 0.35 * 0.35 * speed2 && (0.5..40.0).contains(&n)).then(|| n.round() as u32)
}

fn rows(q: [f32; 4]) -> [V3; 3] {
    let [x, y, z, w] = q;
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w)],
        [2.0 * (x * y - z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + x * w)],
        [2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y)],
    ]
}

/// `s` of the way from `a` to `b`, `dt` seconds apart: a cubic through both
/// positions and velocities.
fn between(a: &State, b: &State, s: f32, dt: f32) -> State {
    let mix = |x: V3, y: V3| std::array::from_fn(|i| x[i] + s * (y[i] - x[i]));
    let (s2, s3) = (s * s, s * s * s);
    let pos = std::array::from_fn(|i| {
        (2.0 * s3 - 3.0 * s2 + 1.0) * a.pos[i]
            + (s3 - 2.0 * s2 + s) * dt * a.vel[i]
            + (3.0 * s2 - 2.0 * s3) * b.pos[i]
            + (s3 - s2) * dt * b.vel[i]
    });
    let dot: f32 = (0..4).map(|i| a.quat[i] * b.quat[i]).sum();
    let q: [f32; 4] = std::array::from_fn(|i| a.quat[i] + s * (b.quat[i] * dot.signum() - a.quat[i]));
    let len = q.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6);
    State { pos, quat: q.map(|x| x / len), vel: mix(a.vel, b.vel), ang_vel: mix(a.ang_vel, b.ang_vel) }
}

/// The header's goals: frame and scorer.
fn goals(props: &[(String, HeaderProp)]) -> Vec<(usize, String)> {
    let get = |p: &[(String, HeaderProp)], k: &str| p.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
    let Some(HeaderProp::Array(list)) = get(props, "Goals") else { return Vec::new() };
    list.iter()
        .filter_map(|g| match (get(g, "frame"), get(g, "PlayerName")) {
            (Some(HeaderProp::Int(f)), Some(HeaderProp::Str(who))) => Some((usize::try_from(f).ok()?, who)),
            _ => None,
        })
        .collect()
}

impl Replay {
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let r = ParserBuilder::new(bytes).must_parse_network_data().parse().map_err(|e| format!("parsing replay: {e}"))?;
        let net = r.network_frames.as_ref().ok_or("the replay has no network data")?;
        let (mut class, mut names, mut teams) = (HashMap::new(), HashMap::new(), HashMap::new());
        let (mut car_pri, mut comp_car) = (HashMap::new(), HashMap::new());
        let (mut held, mut refreshes): (HashMap<i32, Held>, HashMap<i32, i32>) = Default::default();
        let mut out = Self { times: Vec::new(), ball: BTreeMap::new(), players: BTreeMap::new(), goals: goals(&r.properties) };
        for (k, f) in net.frames.iter().enumerate() {
            out.times.push(f.time);
            for a in &f.deleted_actors {
                class.remove(&a.0);
                car_pri.remove(&a.0);
                comp_car.remove(&a.0);
                held.remove(&a.0);
                refreshes.remove(&a.0);
            }
            for a in &f.new_actors {
                class.insert(a.actor_id.0, r.objects[a.object_id.0 as usize].as_str());
            }
            for u in &f.updated_actors {
                let a = u.actor_id.0;
                let attr = r.objects[u.object_id.0 as usize].as_str();
                let cls = class.get(&a).copied().unwrap_or("");
                let player = |car: i32| car_pri.get(&car).and_then(|p| names.get(p)).cloned();
                match (attr, &u.attribute) {
                    ("Engine.PlayerReplicationInfo:PlayerName", Attribute::String(s)) => {
                        names.insert(a, s.clone());
                    }
                    ("Engine.PlayerReplicationInfo:Team", Attribute::ActiveActor(t)) => {
                        teams.insert(a, u8::from(class.get(&t.actor.0).is_some_and(|c| c.ends_with('1'))));
                    }
                    ("Engine.Pawn:PlayerReplicationInfo", Attribute::ActiveActor(p)) => {
                        car_pri.insert(a, p.actor.0);
                    }
                    ("TAGame.CarComponent_TA:Vehicle", Attribute::ActiveActor(c)) => {
                        comp_car.insert(a, c.actor.0);
                    }
                    ("TAGame.RBActor_TA:ReplicatedRBState", Attribute::RigidBody(b)) => {
                        if cls.contains("Ball") {
                            out.ball.insert(k, b.into());
                        } else if let Some(p) = player(a) {
                            let team = car_pri.get(&a).and_then(|p| teams.get(p)).copied().unwrap_or(0);
                            let t = out.players.entry(p).or_default();
                            t.team = team;
                            t.states.insert(k, b.into());
                            t.held.insert(k, held.get(&a).copied().unwrap_or_default());
                        }
                    }
                    ("TAGame.Car_TA:DodgesRefreshedCounter", Attribute::Int(n)) => {
                        let old = refreshes.insert(a, *n).unwrap_or(0);
                        if let Some(p) = player(a) {
                            for _ in old..*n {
                                out.players.entry(p.clone()).or_default().refreshed.push(k);
                            }
                        }
                    }
                    ("TAGame.Vehicle_TA:ReplicatedThrottle", Attribute::Byte(b)) => {
                        held.entry(a).or_default().throttle = (f32::from(*b) - 128.0).clamp(-127.0, 127.0) / 127.0;
                    }
                    ("TAGame.Vehicle_TA:ReplicatedSteer", Attribute::Byte(b)) => {
                        held.entry(a).or_default().steer = (f32::from(*b) - 128.0).clamp(-127.0, 127.0) / 127.0;
                    }
                    ("TAGame.Vehicle_TA:bReplicatedHandbrake", Attribute::Boolean(b)) => {
                        held.entry(a).or_default().handbrake = *b;
                    }
                    ("TAGame.CarComponent_Boost_TA:ReplicatedBoost", Attribute::ReplicatedBoost(b)) => {
                        if let Some(c) = comp_car.get(&a) {
                            held.entry(*c).or_default().boost = f32::from(b.boost_amount) * 100.0 / 255.0;
                        }
                    }
                    ("TAGame.CarComponent_Dodge_TA:DodgeTorque", Attribute::Location(t)) => {
                        if let Some(c) = comp_car.get(&a) {
                            held.entry(*c).or_default().dodge_torque = [t.x / 2.6, t.y / 2.24, 0.0];
                        }
                    }
                    ("TAGame.CarComponent_TA:ReplicatedActive", Attribute::Byte(b)) => {
                        if let Some(c) = comp_car.get(&a) {
                            let h = held.entry(*c).or_default();
                            let on = b % 2 == 1;
                            if cls.contains("Boost") {
                                h.boosting = on;
                            } else if cls.contains("Dodge") {
                                h.dodging = on;
                            } else if cls.contains("Jump") {
                                h.jumping = on;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(out)
    }

    pub fn goals(&self) -> &[(usize, String)] {
        &self.goals
    }

    pub fn frames(&self) -> usize {
        self.times.len()
    }

    /// Player names, and the frames where each got their flip back.
    pub fn players(&self) -> impl Iterator<Item = (&str, &[usize])> {
        self.players.iter().map(|(n, t)| (n.as_str(), t.refreshed.as_slice()))
    }

    /// Whether `track` was sampled on the ball's ticks.
    fn in_step(&self, track: &Track) -> bool {
        let (mut same, mut all) = (0, 0);
        for (k, a) in &track.states {
            let next = |m: &BTreeMap<usize, State>| m.get(&(k + 1)).copied();
            if let (Some(a1), Some(b), Some(b1)) = (next(&track.states), self.ball.get(k), next(&self.ball))
                && let (Some(n), Some(m)) = (ticks_between(a, &a1), ticks_between(b, &b1))
            {
                all += 1;
                same += usize::from(n == m);
            }
        }
        all > 0 && same * 10 > all * 9
    }

    /// Every pair of consecutive frames of `player`'s car and the ball; `None`
    /// for an unknown player or a file that isn't in step.
    pub fn steps(&self, player: &str) -> Option<Vec<Step>> {
        let track = self.players.get(player).filter(|t| self.in_step(t))?;
        let mut last_jump = 0;
        let mut dodge_start: Option<f32> = None;
        let (mut slide, mut last_time) = (0.0f32, 0.0);
        let mut sliding = false;
        let mut out = Vec::new();
        for (&k, c0) in &track.states {
            let h0 = track.held[&k];
            if h0.jumping || h0.dodging {
                last_jump = k;
            }
            let dt = self.times[k] - last_time;
            slide = (slide + if sliding { 5.0 } else { -2.0 } * dt).clamp(0.0, 1.0);
            (sliding, last_time) = (h0.handbrake, self.times[k]);
            dodge_start = if h0.dodging { dodge_start.or(Some(self.times[k])) } else { None };
            let dodge_ticks = dodge_start.map(|t| ((self.times[k] - t) * 120.0).round() as u32);
            let reset = track.refreshed.iter().any(|&r| (k..k + 3).contains(&r));
            let (Some(c1), Some(b0), Some(b1)) = (track.states.get(&(k + 1)), self.ball.get(&k), self.ball.get(&(k + 1)))
            else {
                continue;
            };
            // Any actor tells the ticks: they share the clock.
            let others = || self.players.values().filter(|t| !std::ptr::eq(*t, track));
            let Some(ticks) = ticks_between(b0, b1).or_else(|| ticks_between(c0, c1)).or_else(|| {
                others().find_map(|t| ticks_between(t.states.get(&k)?, t.states.get(&(k + 1))?))
            }) else {
                continue;
            };
            let gap = |t: &Track| t.states.get(&k).map(|o| (0..3).map(|i| (o.pos[i] - c0.pos[i]).powi(2)).sum::<f32>().sqrt());
            let nearest_car = others().filter_map(gap).fold(f32::MAX, f32::min);
            let held = [h0, track.held[&(k + 1)]];
            out.push(Step { frame: k, ticks, car: [*c0, *c1], ball: [*b0, *b1], held, since_jump: k - last_jump, dodge_ticks, slide, reset, nearest_car });
        }
        Some(out)
    }

    /// The tick each of `keys`' samples of one actor was taken on. Files that
    /// aren't in step sample each actor on ticks of its own, several off the
    /// network frame's time, but its motion tells the ticks between its
    /// samples (`also`: another actor on the same ticks, for when it can't).
    /// Each run of known gaps is placed on the frame times by its average.
    fn clock(&self, m: &BTreeMap<usize, State>, keys: &[usize], also: Option<&BTreeMap<usize, State>>) -> Vec<i64> {
        let time = |i: usize| f64::from(self.times[keys[i]] - self.times[keys[0]]) * 120.0;
        let gap = |m: &BTreeMap<usize, State>, i: usize| {
            let (a, b) = (&m[&keys[i]], &m[&keys[i + 1]]);
            ticks_between(a, b).or_else(|| also.is_none().then(|| about_ticks_between(a, b))?)
        };
        let mut out: Vec<i64> = Vec::new();
        let mut i = 0;
        while i < keys.len() {
            let mut run = vec![0i64];
            while i + run.len() < keys.len()
                && let Some(n) = gap(m, i + run.len() - 1).or_else(|| gap(also?, i + run.len() - 1))
            {
                run.push(run[run.len() - 1] + i64::from(n));
            }
            let off = run.iter().enumerate().map(|(k, &t)| time(i + k) - t as f64).sum::<f64>() / run.len() as f64;
            // Later than the sample before it.
            let first = (off.round() as i64).max(out.last().map_or(i64::MIN, |t| t + 1));
            i += run.len();
            out.extend(run.iter().map(|t| first + t));
        }
        out
    }

    /// `player`'s car and the ball from replay frame `from` to `to`.
    pub fn clip(&self, player: &str, from: usize, to: usize) -> Result<Clip, String> {
        let track = self.players.get(player).ok_or_else(|| format!("no player {player:?}"))?;
        let keys: Vec<usize> =
            track.states.range(from..=to).map(|(k, _)| *k).filter(|k| self.ball.contains_key(k)).collect();
        if keys.len() < 2 {
            return Err(format!("no car and ball states in frames {from}..{to}"));
        }
        let mut header = Header::new(Kind::Clip, CarInfo::new("octane", CarConfig::octane()), InputSettings::default());
        header.start = Start::Mid;
        header.car.team = track.team;
        let in_step = self.in_step(track);
        let ball_at = self.clock(&self.ball, &keys, in_step.then_some(&track.states));
        let car_at = if in_step { ball_at.clone() } else { self.clock(&track.states, &keys, None) };
        // The stretch both cover, from tick 0.
        let start = car_at[0].max(ball_at[0]);
        let end = car_at[keys.len() - 1].min(ball_at[keys.len() - 1]);
        let mut frames = Vec::new();
        for t in start..=end {
            // The samples around `t`, and the state there.
            let at = |clock: &[i64], m: &BTreeMap<usize, State>| {
                let i = clock.partition_point(|&x| x <= t).clamp(1, keys.len() - 1) - 1;
                let n = (clock[i + 1] - clock[i]) as f32;
                (i, between(&m[&keys[i]], &m[&keys[i + 1]], (t - clock[i]) as f32 / n, n / 120.0))
            };
            let ((i, car), (_, ball)) = (at(&car_at, &track.states), at(&ball_at, &self.ball));
            frames.push(frame(frames.len() as u32, &car, &ball, &track.held[&keys[i]]));
        }
        if frames.len() < 2 {
            return Err(format!("the car and the ball don't overlap in frames {from}..{to}"));
        }
        let refreshed = track
            .refreshed
            .iter()
            .filter(|k| (from..=to).contains(k))
            .filter_map(|k| keys.iter().rposition(|i| i <= k).map(|i| (car_at[i] - start).clamp(0, end - start) as u32))
            .collect();
        let recording = Recording { header: Header { end: End::Open, ..header }, frames };
        Ok(Clip { recording, in_step, refreshed })
    }
}

impl State {
    pub fn car(&self, h: &Held) -> Car {
        frame(0, self, self, h).car
    }

    pub fn ball(&self) -> Ball {
        frame(0, self, self, &Held::default()).ball
    }
}

fn frame(tick: u32, c: &State, b: &State, h: &Held) -> Frame {
    let controls = Controls {
        throttle: h.throttle,
        steer: h.steer,
        boost: h.boosting,
        jump: h.jumping || h.dodging,
        handbrake: h.handbrake,
        ..Controls::default()
    };
    let car = Car {
        pos: c.pos,
        rot: rows(c.quat),
        vel: c.vel,
        ang_vel: c.ang_vel,
        // Close enough for display: the file has no wheel contacts.
        is_on_ground: c.pos[2] < 20.0,
        boost: h.boost,
        is_boosting: h.boosting,
        is_jumping: h.jumping,
        is_flipping: h.dodging,
        has_flipped: h.dodging,
        flip_rel_torque: h.dodge_torque,
        last_controls: controls,
        ..Car::default()
    };
    let ball = Ball { pos: b.pos, rot: rows(b.quat), vel: b.vel, ang_vel: b.ang_vel, ..Ball::default() };
    Frame { tick, arena_tick: tick.into(), controls, input: Input { controls, dodge: [0.0; 3] }, raw: RawPad::default(), car, ball }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn falling(t: f32) -> State {
        State {
            pos: [600.0 * t, 0.0, 1000.0 + 900.0 * t - 325.0 * t * t],
            quat: [0.0, 0.0, 0.0, 1.0],
            vel: [600.0, 0.0, 900.0 - 650.0 * t],
            ang_vel: [0.0; 3],
        }
    }

    #[test]
    fn actors_off_step_still_move_evenly() {
        // A car and a ball at constant speed, sampled on ticks of their own.
        let at = |t: f32, v: f32| State { pos: [0.0, v * t / 120.0, 500.0], vel: [0.0, v, 0.0], quat: [0.0, 0.0, 0.0, 1.0], ang_vel: [0.0; 3] };
        let mut r = Replay { times: Vec::new(), ball: BTreeMap::new(), players: BTreeMap::new(), goals: Vec::new() };
        let mut track = Track::default();
        for k in 0..60usize {
            let t = k as f32 * 5.0;
            r.times.push(t / 120.0);
            track.states.insert(k, at(t + [0.0, 2.0, -1.0, 1.0][k % 4], 1200.0));
            track.held.insert(k, Held::default());
            r.ball.insert(k, at(t + [1.0, -2.0, 0.0][k % 3], 1500.0));
        }
        r.players.insert("p".into(), track);
        let clip = r.clip("p", 0, 59).unwrap();
        assert!(!clip.in_step);
        for w in clip.recording.frames.windows(2) {
            let (c, b) = (w[1].car.pos[1] - w[0].car.pos[1], w[1].ball.pos[1] - w[0].ball.pos[1]);
            assert!((c - 10.0).abs() < 0.05 && (b - 12.5).abs() < 0.05, "car {c}, ball {b}");
        }
    }

    #[test]
    fn ticks_come_from_the_motion() {
        for n in 1..=9 {
            assert_eq!(ticks_between(&falling(0.1), &falling(0.1 + n as f32 / 120.0)), Some(n));
        }
        let mut hit = falling(0.2);
        hit.vel[0] += 1000.0;
        assert_eq!(ticks_between(&falling(0.1), &hit), None);
    }

    #[test]
    fn interpolation_follows_a_free_fall() {
        let (a, b) = (falling(0.0), falling(5.0 / 120.0));
        for t in 0..=5 {
            let s = between(&a, &b, t as f32 / 5.0, 5.0 / 120.0);
            let want = falling(t as f32 / 120.0);
            for i in 0..3 {
                assert!((s.pos[i] - want.pos[i]).abs() < 1e-2 && (s.vel[i] - want.vel[i]).abs() < 1e-2);
            }
        }
    }

    #[test]
    fn a_quarter_yaw_points_the_car_along_y() {
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let [f, r, u] = rows([0.0, 0.0, h, h]);
        assert!((f[1] - 1.0).abs() < 1e-6 && (r[0] + 1.0).abs() < 1e-6 && (u[2] - 1.0).abs() < 1e-6);
    }
}
