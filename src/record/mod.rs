//! Recordings (brief §6 M2, §7 "record every tick"): every tick of an attempt,
//! with the controls as RocketSim got them, the input they came from, and the
//! full car and ball state after the tick.
//!
//! One schema for everything that replays: attempts, freeplay clips (§14),
//! ghosts (§8), and later in-game calibration runs (§12).
//!
//! Frame `k` holds the controls applied *during* tick `k` and the state
//! *after* it. Frame 0 is the start state (its controls are unused), so a
//! recording can be re-simulated from frame 0 and its inputs ([`resim`]).
//!
//! Files: `data/recordings/*.rlrec` (gitignored, never commit them), written
//! as the [`MAGIC`] bytes, a little-endian `u32` format version, then the
//! [`Recording`] in `postcard`. Postcard isn't self-describing: any change to
//! these types must bump [`FORMAT_VERSION`] (and keep a reader for the old
//! layout, as [`v1`] does).

pub mod events;
pub mod ghost;
pub mod recorder;
pub mod resim;
pub mod script;

use std::{
    fs,
    io::{self, Write as _},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use rocketsim_rs::{
    math::{RotMat, Vec3},
    sim::{
        BallHitInfo, BallState, BoostPadState, CarConfig, CarContact, CarControls, CarState, WheelPairConfig,
        WorldContact,
    },
};
use serde::{Deserialize, Serialize};

use crate::{
    config::Config,
    input::{DodgeInput, TickInput},
};

pub const MAGIC: &[u8; 8] = b"RLTRREC\0";
/// 2: [`Car::wheels_have_world_contact`]. Version 1 files still load.
pub const FORMAT_VERSION: u32 = 2;
pub const RECORDINGS_DIR: &str = "data/recordings";
pub const EXTENSION: &str = "rlrec";

pub type V3 = [f32; 3];

fn v3(v: Vec3) -> V3 {
    [v.x, v.y, v.z]
}

fn vec3(v: V3) -> Vec3 {
    Vec3::new(v[0], v[1], v[2])
}

// --------------------------------------------------------------------------
// Per-tick data
// --------------------------------------------------------------------------

/// `CarControls`, field for field.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Controls {
    pub throttle: f32,
    pub steer: f32,
    pub pitch: f32,
    pub yaw: f32,
    pub roll: f32,
    pub boost: bool,
    pub jump: bool,
    pub handbrake: bool,
}

impl From<CarControls> for Controls {
    fn from(c: CarControls) -> Self {
        let CarControls { throttle, steer, pitch, yaw, roll, boost, jump, handbrake } = c;
        Self { throttle, steer, pitch, yaw, roll, boost, jump, handbrake }
    }
}

impl From<Controls> for CarControls {
    fn from(c: Controls) -> Self {
        let Controls { throttle, steer, pitch, yaw, roll, boost, jump, handbrake } = c;
        Self { throttle, steer, pitch, yaw, roll, boost, jump, handbrake }
    }
}

/// The tick's input before RocketSim's dodge adaptation
/// (`input::rl_dodge_controls`): sensitivity-scaled controls, plus the
/// unscaled, quantized stick bytes Rocket League dodges with. Labs read
/// stick angles (e.g. the speedflip's dodge angle) from `dodge`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Input {
    pub controls: Controls,
    /// `DodgeInput` (forward, right, roll).
    pub dodge: V3,
}

impl From<&TickInput> for Input {
    fn from(t: &TickInput) -> Self {
        Self { controls: t.controls.into(), dodge: [t.dodge.forward, t.dodge.right, t.dodge.roll] }
    }
}

impl Input {
    pub fn dodge_input(&self) -> DodgeInput {
        DodgeInput { forward: self.dodge[0], right: self.dodge[1], roll: self.dodge[2] }
    }
}

/// The bound pad controls as read, before deadzones and sensitivity.
/// Sticks -1..1 (up/right positive), triggers 0..1.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct RawPad {
    pub steer: f32,
    pub pitch: f32,
    pub throttle: f32,
    pub reverse: f32,
    /// [`RawPad::JUMP`] etc.
    pub buttons: u8,
}

impl RawPad {
    pub const JUMP: u8 = 1;
    pub const BOOST: u8 = 2;
    pub const POWERSLIDE: u8 = 4;
    pub const AIR_ROLL: u8 = 8;
    pub const AIR_ROLL_LEFT: u8 = 16;
    pub const AIR_ROLL_RIGHT: u8 = 32;
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct BallHit {
    pub is_valid: bool,
    pub relative_pos_on_ball: V3,
    pub ball_pos: V3,
    pub extra_hit_vel: V3,
    /// Arena tick of the touch ([`Frame::arena_tick`] counts the same way).
    pub tick_count_when_hit: u64,
    pub tick_count_when_extra_impulse_applied: u64,
}

/// Every field of RocketSim's `CarState`, so a frame can be put back exactly.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Car {
    pub pos: V3,
    /// forward, right, up.
    pub rot: [V3; 3],
    pub vel: V3,
    pub ang_vel: V3,
    pub tick_count_since_update: u64,
    pub is_on_ground: bool,
    pub wheels_with_contact: [bool; 4],
    pub has_jumped: bool,
    pub has_double_jumped: bool,
    pub has_flipped: bool,
    pub flip_rel_torque: V3,
    pub jump_time: f32,
    pub flip_time: f32,
    pub is_flipping: bool,
    pub is_jumping: bool,
    pub air_time: f32,
    pub air_time_since_jump: f32,
    pub boost: f32,
    pub time_since_boosted: f32,
    pub is_boosting: bool,
    pub boosting_time: f32,
    pub is_supersonic: bool,
    pub supersonic_time: f32,
    pub handbrake_val: f32,
    pub is_auto_flipping: bool,
    pub auto_flip_timer: f32,
    pub auto_flip_torque_scale: f32,
    pub world_contact: bool,
    pub world_contact_normal: V3,
    pub car_contact_id: u32,
    pub car_contact_cooldown: f32,
    pub is_demoed: bool,
    pub demo_respawn_timer: f32,
    pub ball_hit: BallHit,
    pub last_controls: Controls,
    pub ground_normal: V3,
    /// Whether a wheel touched the world (not a car or the ball) on this
    /// tick. `set_car` takes it, with `wheels_with_contact`, as the last
    /// tick's contact (RLCAL patch #8's gates), so a frame put back steps
    /// exactly as it did when recorded.
    pub wheels_have_world_contact: bool,
}

impl From<&CarState> for Car {
    fn from(c: &CarState) -> Self {
        let h = &c.ball_hit_info;
        Self {
            pos: v3(c.pos),
            rot: [v3(c.rot_mat.forward), v3(c.rot_mat.right), v3(c.rot_mat.up)],
            vel: v3(c.vel),
            ang_vel: v3(c.ang_vel),
            tick_count_since_update: c.tick_count_since_update,
            is_on_ground: c.is_on_ground,
            wheels_with_contact: c.wheels_with_contact,
            has_jumped: c.has_jumped,
            has_double_jumped: c.has_double_jumped,
            has_flipped: c.has_flipped,
            flip_rel_torque: v3(c.flip_rel_torque),
            jump_time: c.jump_time,
            flip_time: c.flip_time,
            is_flipping: c.is_flipping,
            is_jumping: c.is_jumping,
            air_time: c.air_time,
            air_time_since_jump: c.air_time_since_jump,
            boost: c.boost,
            time_since_boosted: c.time_since_boosted,
            is_boosting: c.is_boosting,
            boosting_time: c.boosting_time,
            is_supersonic: c.is_supersonic,
            supersonic_time: c.supersonic_time,
            handbrake_val: c.handbrake_val,
            is_auto_flipping: c.is_auto_flipping,
            auto_flip_timer: c.auto_flip_timer,
            auto_flip_torque_scale: c.auto_flip_torque_scale,
            world_contact: c.world_contact.has_contact,
            world_contact_normal: v3(c.world_contact.contact_normal),
            car_contact_id: c.car_contact.other_car_id,
            car_contact_cooldown: c.car_contact.cooldown_timer,
            is_demoed: c.is_demoed,
            demo_respawn_timer: c.demo_respawn_timer,
            ball_hit: BallHit {
                is_valid: h.is_valid,
                relative_pos_on_ball: v3(h.relative_pos_on_ball),
                ball_pos: v3(h.ball_pos),
                extra_hit_vel: v3(h.extra_hit_vel),
                tick_count_when_hit: h.tick_count_when_hit,
                tick_count_when_extra_impulse_applied: h.tick_count_when_extra_impulse_applied,
            },
            last_controls: c.last_controls.into(),
            ground_normal: v3(c.ground_normal),
            wheels_have_world_contact: c.wheels_have_world_contact,
        }
    }
}

impl From<&Car> for CarState {
    fn from(c: &Car) -> Self {
        let h = &c.ball_hit;
        Self {
            pos: vec3(c.pos),
            rot_mat: RotMat { forward: vec3(c.rot[0]), right: vec3(c.rot[1]), up: vec3(c.rot[2]) },
            vel: vec3(c.vel),
            ang_vel: vec3(c.ang_vel),
            tick_count_since_update: c.tick_count_since_update,
            is_on_ground: c.is_on_ground,
            wheels_with_contact: c.wheels_with_contact,
            has_jumped: c.has_jumped,
            has_double_jumped: c.has_double_jumped,
            has_flipped: c.has_flipped,
            flip_rel_torque: vec3(c.flip_rel_torque),
            jump_time: c.jump_time,
            flip_time: c.flip_time,
            is_flipping: c.is_flipping,
            is_jumping: c.is_jumping,
            air_time: c.air_time,
            air_time_since_jump: c.air_time_since_jump,
            boost: c.boost,
            time_since_boosted: c.time_since_boosted,
            is_boosting: c.is_boosting,
            boosting_time: c.boosting_time,
            is_supersonic: c.is_supersonic,
            supersonic_time: c.supersonic_time,
            handbrake_val: c.handbrake_val,
            is_auto_flipping: c.is_auto_flipping,
            auto_flip_timer: c.auto_flip_timer,
            auto_flip_torque_scale: c.auto_flip_torque_scale,
            world_contact: WorldContact { has_contact: c.world_contact, contact_normal: vec3(c.world_contact_normal) },
            car_contact: CarContact { other_car_id: c.car_contact_id, cooldown_timer: c.car_contact_cooldown },
            is_demoed: c.is_demoed,
            demo_respawn_timer: c.demo_respawn_timer,
            ball_hit_info: BallHitInfo {
                is_valid: h.is_valid,
                relative_pos_on_ball: vec3(h.relative_pos_on_ball),
                ball_pos: vec3(h.ball_pos),
                extra_hit_vel: vec3(h.extra_hit_vel),
                tick_count_when_hit: h.tick_count_when_hit,
                tick_count_when_extra_impulse_applied: h.tick_count_when_extra_impulse_applied,
            },
            last_controls: c.last_controls.into(),
            ground_normal: vec3(c.ground_normal),
            wheels_have_world_contact: c.wheels_have_world_contact,
            // Output only (vendor/PATCHES.md #55); not recorded.
            wheels_on_ball: [false; 4],
        }
    }
}

impl Car {
    pub fn speed(&self) -> f32 {
        let [x, y, z] = self.vel;
        x.hypot(y).hypot(z)
    }
}

/// RocketSim's `BallState` for soccar (the heatseeker and dropshot extras
/// aren't recorded; they're unused in soccar and restored as defaults).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Ball {
    pub pos: V3,
    /// forward, right, up.
    pub rot: [V3; 3],
    pub vel: V3,
    pub ang_vel: V3,
    pub tick_count_since_update: u64,
}

impl From<&BallState> for Ball {
    fn from(b: &BallState) -> Self {
        Self {
            pos: v3(b.pos),
            rot: [v3(b.rot_mat.forward), v3(b.rot_mat.right), v3(b.rot_mat.up)],
            vel: v3(b.vel),
            ang_vel: v3(b.ang_vel),
            tick_count_since_update: b.tick_count_since_update,
        }
    }
}

impl From<&Ball> for BallState {
    fn from(b: &Ball) -> Self {
        Self {
            pos: vec3(b.pos),
            rot_mat: RotMat { forward: vec3(b.rot[0]), right: vec3(b.rot[1]), up: vec3(b.rot[2]) },
            vel: vec3(b.vel),
            ang_vel: vec3(b.ang_vel),
            tick_count_since_update: b.tick_count_since_update,
            ..BallState::default()
        }
    }
}

/// One tick.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    /// Ticks since the recording's first frame.
    pub tick: u32,
    /// The arena's own tick count after this tick (the live app restarts it
    /// at every kickoff reset, so it matches a fresh arena's).
    pub arena_tick: u64,
    /// What RocketSim got on this tick (after the input rules). Unused on frame 0.
    pub controls: Controls,
    pub input: Input,
    pub raw: RawPad,
    pub car: Car,
    pub ball: Ball,
}

// --------------------------------------------------------------------------
// Header
// --------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    /// From a reset to the next (see [`recorder`]).
    Attempt,
    /// Cut from the rolling buffer (§14).
    Clip,
    /// Made by code (tests, scripted ghosts).
    Scripted,
}

/// Why the recording starts where it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Start {
    /// Right after a kickoff reset (the reset button or app start).
    Kickoff,
    /// Right after a goal reset.
    GoalReset,
    /// Wherever the car was (e.g. a clip, or an attempt longer than the buffer).
    Mid,
}

/// Why the recording ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum End {
    Reset,
    Goal,
    /// The user opened the replay.
    Replay,
    /// Still running (a snapshot of the attempt in progress) or cut from a buffer.
    Open,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Wheels {
    pub wheel_radius: f32,
    pub suspension_rest_length: f32,
    pub connection_point_offset: V3,
}

impl From<&WheelPairConfig> for Wheels {
    fn from(w: &WheelPairConfig) -> Self {
        Self {
            wheel_radius: w.wheel_radius,
            suspension_rest_length: w.suspension_rest_length,
            connection_point_offset: v3(w.connection_point_offset),
        }
    }
}

impl From<&Wheels> for WheelPairConfig {
    fn from(w: &Wheels) -> Self {
        Self {
            wheel_radius: w.wheel_radius,
            suspension_rest_length: w.suspension_rest_length,
            connection_point_offset: vec3(w.connection_point_offset),
        }
    }
}

/// The car's body: name and RocketSim `CarConfig`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CarInfo {
    pub body: String,
    /// 0 blue, 1 orange.
    pub team: u8,
    pub hitbox_size: V3,
    pub hitbox_pos_offset: V3,
    pub front_wheels: Wheels,
    pub back_wheels: Wheels,
    pub three_wheels: bool,
    pub dodge_deadzone: f32,
}

impl CarInfo {
    pub fn new(body: &str, cfg: &CarConfig) -> Self {
        Self {
            body: body.to_owned(),
            team: 0,
            hitbox_size: v3(cfg.hitbox_size),
            hitbox_pos_offset: v3(cfg.hitbox_pos_offset),
            front_wheels: (&cfg.front_wheels).into(),
            back_wheels: (&cfg.back_wheels).into(),
            three_wheels: cfg.three_wheels,
            dodge_deadzone: cfg.dodge_deadzone,
        }
    }

    pub fn config(&self) -> CarConfig {
        CarConfig {
            hitbox_size: vec3(self.hitbox_size),
            hitbox_pos_offset: vec3(self.hitbox_pos_offset),
            front_wheels: (&self.front_wheels).into(),
            back_wheels: (&self.back_wheels).into(),
            three_wheels: self.three_wheels,
            dodge_deadzone: self.dodge_deadzone,
        }
    }
}

/// The app's input settings when this was recorded (config/controls.toml).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct InputSettings {
    pub steering_sensitivity: f32,
    pub aerial_sensitivity: f32,
    pub controller_deadzone: f32,
    pub dodge_deadzone: f32,
    pub trigger_deadzone: f32,
    /// (action, control) pairs, e.g. ("jump", "South").
    pub bindings: Vec<(String, String)>,
}

impl InputSettings {
    pub fn from_config(cfg: &Config) -> Self {
        let c = &cfg.controls;
        Self {
            steering_sensitivity: c.steering_sensitivity,
            aerial_sensitivity: c.aerial_sensitivity,
            controller_deadzone: c.controller_deadzone,
            dodge_deadzone: c.dodge_deadzone,
            trigger_deadzone: crate::input::TRIGGER_DEADZONE,
            bindings: cfg.bindings.pairs().into_iter().map(|(a, b)| (a.to_owned(), b.to_owned())).collect(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Pad {
    pub is_active: bool,
    pub cooldown: f32,
    pub cur_locked_car_id: u32,
    pub prev_locked_car_id: u32,
}

impl From<&BoostPadState> for Pad {
    fn from(p: &BoostPadState) -> Self {
        Self {
            is_active: p.is_active,
            cooldown: p.cooldown,
            cur_locked_car_id: p.cur_locked_car_id,
            prev_locked_car_id: p.prev_locked_car_id,
        }
    }
}

impl From<&Pad> for BoostPadState {
    fn from(p: &Pad) -> Self {
        Self {
            is_active: p.is_active,
            cooldown: p.cooldown,
            cur_locked_car_id: p.cur_locked_car_id,
            prev_locked_car_id: p.prev_locked_car_id,
        }
    }
}

/// Everything about a recording that isn't per tick.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Header {
    pub format_version: u32,
    pub app_version: String,
    /// `git describe --always --dirty` at build time, or "" if unknown.
    pub git_commit: String,
    pub created_unix_ms: u64,
    pub tick_rate: f32,
    pub game_mode: String,
    pub kind: Kind,
    pub start: Start,
    pub end: End,
    pub car: CarInfo,
    pub input: InputSettings,
    /// Boost pad states at frame 0, in arena order.
    pub pads: Vec<Pad>,
}

impl Header {
    pub fn new(kind: Kind, car: CarInfo, input: InputSettings) -> Self {
        Self {
            format_version: FORMAT_VERSION,
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            git_commit: option_env!("RL_TRAINER_GIT").unwrap_or("").to_owned(),
            created_unix_ms: now_unix_ms(),
            tick_rate: 120.0,
            game_mode: "soccar".to_owned(),
            kind,
            start: Start::Kickoff,
            end: End::Open,
            car,
            input,
            pads: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Recording {
    pub header: Header,
    pub frames: Vec<Frame>,
}

impl Recording {
    /// Ticks after the first frame.
    pub fn ticks(&self) -> u32 {
        self.frames.len().saturating_sub(1) as u32
    }

    pub fn duration_s(&self) -> f32 {
        self.ticks() as f32 / self.header.tick_rate
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, String> {
        let mut out = Vec::with_capacity(16 + self.frames.len() * 400);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
        postcard::to_io(self, &mut out).map_err(|e| format!("encoding recording: {e}"))?;
        Ok(out)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let rest = bytes.strip_prefix(MAGIC.as_slice()).ok_or("not an rl-trainer recording")?;
        let (version, body) = rest.split_at_checked(4).ok_or("truncated recording")?;
        let version = u32::from_le_bytes(version.try_into().expect("4 bytes"));
        let decoded = match version {
            FORMAT_VERSION => postcard::from_bytes(body),
            1 => postcard::from_bytes::<v1::Recording>(body).map(Self::from),
            _ => return Err(format!("recording format v{version}; this build reads v1-v{FORMAT_VERSION}")),
        };
        decoded.map_err(|e| format!("decoding recording: {e}"))
    }

    /// Write atomically (temp file, then rename).
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let bytes = self.to_bytes()?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
        }
        let tmp = path.with_extension("tmp");
        let write = || -> io::Result<()> {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(&bytes)?;
            f.sync_all()?;
            fs::rename(&tmp, path)
        };
        write().map_err(|e| format!("writing {}: {e}", path.display()))
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let bytes = fs::read(path).map_err(|e| format!("reading {}: {e}", path.display()))?;
        Self::from_bytes(&bytes).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// `data/recordings/<kind>-<UTC time>-<n>.rlrec`.
    pub fn default_path(&self, n: u32) -> PathBuf {
        let kind = match self.header.kind {
            Kind::Attempt => "attempt",
            Kind::Clip => "clip",
            Kind::Scripted => "scripted",
        };
        let stamp = utc_stamp(self.header.created_unix_ms);
        PathBuf::from(RECORDINGS_DIR).join(format!("{kind}-{stamp}-{n:03}.{EXTENSION}"))
    }
}

/// Recording files under `dir`, newest first (names sort by time).
pub fn list(dir: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .map(|d| {
            d.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|x| x == EXTENSION))
                .collect()
        })
        .unwrap_or_default();
    paths.sort();
    paths.reverse();
    paths
}

pub fn now_unix_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// `YYYYMMDDTHHMMSSZ` for a Unix time in ms.
pub fn utc_stamp(unix_ms: u64) -> String {
    let secs = unix_ms / 1000;
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}{m:02}{d:02}T{:02}{:02}{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// Format version 1: [`Car`] without `wheels_have_world_contact`.
pub mod v1 {
    use serde::{Deserialize, Serialize};

    use super::{Ball, BallHit, Controls, Header, Input, RawPad, V3};

    #[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
    pub struct Car {
        pub pos: V3,
        pub rot: [V3; 3],
        pub vel: V3,
        pub ang_vel: V3,
        pub tick_count_since_update: u64,
        pub is_on_ground: bool,
        pub wheels_with_contact: [bool; 4],
        pub has_jumped: bool,
        pub has_double_jumped: bool,
        pub has_flipped: bool,
        pub flip_rel_torque: V3,
        pub jump_time: f32,
        pub flip_time: f32,
        pub is_flipping: bool,
        pub is_jumping: bool,
        pub air_time: f32,
        pub air_time_since_jump: f32,
        pub boost: f32,
        pub time_since_boosted: f32,
        pub is_boosting: bool,
        pub boosting_time: f32,
        pub is_supersonic: bool,
        pub supersonic_time: f32,
        pub handbrake_val: f32,
        pub is_auto_flipping: bool,
        pub auto_flip_timer: f32,
        pub auto_flip_torque_scale: f32,
        pub world_contact: bool,
        pub world_contact_normal: V3,
        pub car_contact_id: u32,
        pub car_contact_cooldown: f32,
        pub is_demoed: bool,
        pub demo_respawn_timer: f32,
        pub ball_hit: BallHit,
        pub last_controls: Controls,
        pub ground_normal: V3,
    }

    #[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
    pub struct Frame {
        pub tick: u32,
        pub arena_tick: u64,
        pub controls: Controls,
        pub input: Input,
        pub raw: RawPad,
        pub car: Car,
        pub ball: Ball,
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct Recording {
        pub header: Header,
        pub frames: Vec<Frame>,
    }

    /// v1 didn't store whether the wheels touched the world rather than only
    /// a car or the ball: any wheel contact is taken as world contact. That
    /// is exact except on frames whose wheels touched only the ball or a
    /// car, where re-simulating from that frame can differ on its first tick.
    impl From<Car> for super::Car {
        fn from(c: Car) -> Self {
            let Car {
                pos,
                rot,
                vel,
                ang_vel,
                tick_count_since_update,
                is_on_ground,
                wheels_with_contact,
                has_jumped,
                has_double_jumped,
                has_flipped,
                flip_rel_torque,
                jump_time,
                flip_time,
                is_flipping,
                is_jumping,
                air_time,
                air_time_since_jump,
                boost,
                time_since_boosted,
                is_boosting,
                boosting_time,
                is_supersonic,
                supersonic_time,
                handbrake_val,
                is_auto_flipping,
                auto_flip_timer,
                auto_flip_torque_scale,
                world_contact,
                world_contact_normal,
                car_contact_id,
                car_contact_cooldown,
                is_demoed,
                demo_respawn_timer,
                ball_hit,
                last_controls,
                ground_normal,
            } = c;
            Self {
                pos,
                rot,
                vel,
                ang_vel,
                tick_count_since_update,
                is_on_ground,
                wheels_with_contact,
                has_jumped,
                has_double_jumped,
                has_flipped,
                flip_rel_torque,
                jump_time,
                flip_time,
                is_flipping,
                is_jumping,
                air_time,
                air_time_since_jump,
                boost,
                time_since_boosted,
                is_boosting,
                boosting_time,
                is_supersonic,
                supersonic_time,
                handbrake_val,
                is_auto_flipping,
                auto_flip_timer,
                auto_flip_torque_scale,
                world_contact,
                world_contact_normal,
                car_contact_id,
                car_contact_cooldown,
                is_demoed,
                demo_respawn_timer,
                ball_hit,
                last_controls,
                ground_normal,
                wheels_have_world_contact: wheels_with_contact.iter().any(|w| *w),
            }
        }
    }

    impl From<Recording> for super::Recording {
        /// The header keeps `format_version` 1, where the data came from.
        fn from(r: Recording) -> Self {
            let frames = r
                .frames
                .into_iter()
                .map(|f| super::Frame {
                    tick: f.tick,
                    arena_tick: f.arena_tick,
                    controls: f.controls,
                    input: f.input,
                    raw: f.raw,
                    car: f.car.into(),
                    ball: f.ball,
                })
                .collect();
            Self { header: r.header, frames }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn header() -> Header {
        Header::new(Kind::Scripted, CarInfo::new("Octane", CarConfig::octane()), InputSettings::default())
    }

    #[test]
    fn utc_stamp_known_dates() {
        assert_eq!(utc_stamp(0), "19700101T000000Z");
        // 2026-12-09 20:37:13 UTC
        assert_eq!(utc_stamp(1_796_848_633_000), "20261209T203713Z");
        assert_eq!(utc_stamp(951_782_400_000), "20000229T000000Z");
    }

    #[test]
    fn bytes_round_trip_exactly() {
        let mut frames = Vec::new();
        for i in 0..50u32 {
            let mut f = Frame { tick: i, arena_tick: u64::from(i) + 7, ..Frame::default() };
            f.car.pos = [i as f32 * 0.1, -3.0e-7, 17.01];
            f.car.vel = [f32::MIN_POSITIVE, 1.0 / 3.0, -2300.0];
            f.car.ball_hit.tick_count_when_hit = u64::MAX;
            f.controls.pitch = -1.0 / 128.0 * 3.0;
            f.controls.jump = i % 3 == 0;
            f.input.dodge = [0.5, -0.25, 0.0];
            f.raw.buttons = RawPad::JUMP | RawPad::AIR_ROLL_LEFT;
            f.ball.ang_vel = [6.0, -5.9999995, 0.0];
            frames.push(f);
        }
        let rec = Recording { header: header(), frames };
        let back = Recording::from_bytes(&rec.to_bytes().unwrap()).unwrap();
        assert_eq!(back, rec);
        // Bit-exact floats, not just ==.
        assert_eq!(back.frames[3].car.pos[1].to_bits(), rec.frames[3].car.pos[1].to_bits());
    }

    #[test]
    fn rejects_other_versions_and_garbage() {
        let rec = Recording { header: header(), frames: vec![Frame::default()] };
        let mut bytes = rec.to_bytes().unwrap();
        bytes[MAGIC.len()] = 99;
        assert!(Recording::from_bytes(&bytes).unwrap_err().contains("v99"));
        assert!(Recording::from_bytes(b"hello").is_err());
    }

    #[test]
    fn reads_version_1() {
        let mut f = v1::Frame { tick: 3, arena_tick: 9, ..Default::default() };
        f.car.pos = [1.0, 2.0, 17.0];
        f.car.wheels_with_contact = [true, true, false, true];
        f.car.boost = 33.0;
        f.ball.pos = [0.0, 0.0, 93.15];
        let air = v1::Frame { tick: 4, ..Default::default() };
        let old = v1::Recording { header: Header { format_version: 1, ..header() }, frames: vec![f, air] };
        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(&postcard::to_allocvec(&old).unwrap());
        let rec = Recording::from_bytes(&bytes).unwrap();
        assert_eq!(rec.header, old.header);
        let (a, b) = (&rec.frames[0], &rec.frames[1]);
        assert_eq!((a.tick, a.arena_tick, a.car.pos, a.car.boost, a.ball.pos), (3, 9, f.car.pos, 33.0, f.ball.pos));
        assert_eq!(a.car.wheels_with_contact, f.car.wheels_with_contact);
        assert!(a.car.wheels_have_world_contact);
        assert!(!b.car.wheels_have_world_contact);
    }

    #[test]
    fn car_state_round_trip() {
        let mut st = CarState { pos: Vec3::new(1.0, 2.0, 3.0), boost: 33.3, ..Default::default() };
        st.ball_hit_info.tick_count_when_hit = 12;
        st.last_controls.steer = -0.5;
        st.wheels_with_contact = [true, false, true, false];
        st.wheels_have_world_contact = false;
        let rec = Car::from(&st);
        assert!(!rec.wheels_have_world_contact);
        let back = Car::from(&CarState::from(&rec));
        assert_eq!(back, rec);
    }
}
