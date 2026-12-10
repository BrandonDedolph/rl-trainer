//! Replay mode (brief §6 M2): play back a recording's ticks at 0.1x-1x,
//! scrub, step tick by tick, jump between markers, with the player camera
//! (re-run from before the current tick, so scrubbing never jumps) or a free
//! orbit camera. Live simulation pauses while a replay is open.
//!
//! Playback shows the recorded states exactly. "Re-simulate" replays the
//! recording's inputs through RocketSim from its first frame instead
//! (`record::resim`), as a determinism check.

pub mod controls;

use std::{path::PathBuf, sync::Arc};

use bevy::prelude::*;
use rl_trainer::record::{
    End, Recording,
    events::{self, Marker},
    recorder::MIN_ATTEMPT_TICKS,
    resim,
};

use crate::{
    render::{BallVisual, CarVisual, camera::CameraSet},
    sim::{Sim, Snapshot, TICK_RATE, attempts::Attempts},
    view::{AppMode, ViewSet, ViewState},
};

pub const SPEEDS: [f32; 5] = [0.1, 0.25, 0.5, 0.75, 1.0];
/// Ticks the player camera re-runs before a scrub target (3 s: its slowest
/// smoothing rates are ~2/s, so it's within 0.3% of settled).
const CAMERA_WARMUP_TICKS: usize = 360;

pub struct ReplayPlugin;

impl Plugin for ReplayPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<OpenReplay>()
            .init_resource::<controls::OrbitInput>()
            .add_systems(Update, (controls::toggle_replay, open_replay).chain().before(ViewSet))
            .add_systems(
                Update,
                (controls::replay_controls, advance)
                    .chain()
                    .before(ViewSet)
                    .run_if(in_state(AppMode::Replay)),
            )
            .add_systems(Update, publish_view.in_set(ViewSet).run_if(in_state(AppMode::Replay)))
            .add_systems(Update, free_orbit.after(CameraSet).run_if(in_state(AppMode::Replay)))
            .add_systems(OnExit(AppMode::Replay), back_to_live);
    }
}

/// Where a replay comes from.
pub enum Source {
    /// The attempt that just ended (or a recent one), in memory.
    Memory(Arc<Recording>, PathBuf),
    File(PathBuf),
}

/// Ask to open a replay (from the live HUD, the attempts list, or the command line).
#[derive(Message)]
pub struct OpenReplay(pub Source);

/// The free orbit camera.
#[derive(Clone, Copy)]
pub struct Orbit {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    /// Orbit the ball instead of the car.
    pub ball: bool,
}

#[derive(Resource)]
pub struct Playback {
    pub rec: Arc<Recording>,
    /// What's shown: the recording's frames, or its re-simulation.
    pub frames: Arc<Vec<rl_trainer::record::Frame>>,
    pub name: String,
    pub markers: Vec<Marker>,
    /// Position in ticks (fractional between ticks).
    pub pos: f64,
    pub playing: bool,
    pub speed: f32,
    pub free_cam: bool,
    pub orbit: Orbit,
    /// The re-simulation check: None until run; then the first diverging
    /// frame (None inside: exact).
    pub resim: Option<Option<usize>>,
    pub showing_resim: bool,
    /// The position moved discontinuously: the camera must start over.
    pub jumped: bool,
    pub status: String,
}

impl Playback {
    pub fn new(rec: Arc<Recording>, name: String) -> Self {
        let markers = events::detect(&rec.frames);
        let frames = Arc::new(rec.frames.clone());
        Self {
            rec,
            frames,
            name,
            markers,
            pos: 0.0,
            playing: true,
            speed: 1.0,
            free_cam: false,
            orbit: Orbit { yaw: 0.0, pitch: 0.35, distance: 900.0, ball: false },
            resim: None,
            showing_resim: false,
            jumped: true,
            status: String::new(),
        }
    }

    pub fn last_tick(&self) -> f64 {
        self.frames.len().saturating_sub(1) as f64
    }

    pub fn tick(&self) -> usize {
        self.pos.floor() as usize
    }

    /// Move to `pos` (clamped); the camera re-settles there.
    pub fn seek(&mut self, pos: f64) {
        self.pos = pos.clamp(0.0, self.last_tick());
        self.jumped = true;
    }

    /// One tick forward or back, paused. Forward is continuous for the camera.
    pub fn step(&mut self, ticks: i64) {
        self.playing = false;
        let target = (self.pos.floor() + ticks as f64).clamp(0.0, self.last_tick());
        if ticks == 1 && target == self.pos.floor() + 1.0 {
            self.pos = target;
        } else {
            self.seek(target);
        }
    }

    pub fn toggle_play(&mut self) {
        if !self.playing && self.pos >= self.last_tick() {
            self.seek(0.0);
        }
        self.playing = !self.playing;
    }

    pub fn change_speed(&mut self, steps: i32) {
        let i = SPEEDS.iter().position(|&s| s >= self.speed - 1e-3).unwrap_or(SPEEDS.len() - 1) as i32;
        self.speed = SPEEDS[(i + steps).clamp(0, SPEEDS.len() as i32 - 1) as usize];
    }

    /// The next marker after (dir > 0) or before (dir < 0) the current tick.
    pub fn jump_marker(&mut self, dir: i32) {
        let t = self.tick();
        let m = if dir > 0 {
            self.markers.iter().find(|m| m.frame > t)
        } else {
            self.markers.iter().rev().find(|m| m.frame < t || (m.frame == t && self.pos.fract() > 0.0))
        };
        if let Some(m) = m {
            self.playing = false;
            self.seek(m.frame as f64);
        }
    }

    pub fn run_resim(&mut self) {
        let again = resim::resimulate(&self.rec);
        self.resim = Some(resim::first_divergence(&self.rec.frames, &again));
        if self.showing_resim {
            self.frames = Arc::new(again);
        }
    }

    pub fn show_resim(&mut self, on: bool) {
        self.showing_resim = on;
        self.frames = Arc::new(if on { resim::resimulate(&self.rec) } else { self.rec.frames.clone() });
        self.seek(self.pos);
    }
}

/// Load the requested replay and switch to replay mode.
fn open_replay(
    mut commands: Commands,
    mut requests: MessageReader<OpenReplay>,
    mode: Res<State<AppMode>>,
    mut next: ResMut<NextState<AppMode>>,
    mut playback: Option<ResMut<Playback>>,
) {
    let Some(OpenReplay(source)) = requests.read().last() else {
        return;
    };
    let (rec, path) = match source {
        Source::Memory(rec, path) => (rec.clone(), path.clone()),
        Source::File(path) => match Recording::load(path) {
            Ok(rec) => (Arc::new(rec), path.clone()),
            Err(e) => {
                error!("{e}");
                if let Some(pb) = playback.as_mut() {
                    pb.status = e;
                }
                return;
            }
        },
    };
    let name = path.file_stem().map_or_else(|| "recording".to_owned(), |s| s.to_string_lossy().into_owned());
    let mut pb = Playback::new(rec, name);
    if let Some(old) = playback {
        // Keep the viewer's camera and speed choices across recordings.
        pb.free_cam = old.free_cam;
        pb.speed = old.speed;
        pb.orbit = old.orbit;
    }
    commands.insert_resource(pb);
    if *mode.get() != AppMode::Replay {
        next.set(AppMode::Replay);
    }
}

/// Live -> replay: end the current attempt and open it (or, if it was too
/// short to keep, the last saved one).
pub fn open_last_attempt(attempts: &mut Attempts, open: &mut MessageWriter<OpenReplay>) -> bool {
    let long_enough = attempts.recorder.attempt_ticks() >= MIN_ATTEMPT_TICKS;
    if !long_enough && attempts.recent.is_empty() {
        // Nothing to show yet: keep recording.
        return false;
    }
    attempts.end(End::Replay);
    let Some(last) = attempts.recent.back() else {
        return false;
    };
    open.write(OpenReplay(Source::Memory(last.rec.clone(), last.path.clone())));
    true
}

/// Replay -> live: a new attempt from a kickoff.
fn back_to_live(mut sim: ResMut<Sim>, mut attempts: ResMut<Attempts>) {
    sim.reset_kickoff();
    let (pads, first) = (sim.pads(), sim.start_frame());
    attempts.begin(rl_trainer::record::Start::Kickoff, pads, first);
}

/// Advance the playhead in game time.
fn advance(time: Res<Time>, mut pb: ResMut<Playback>) {
    if pb.playing {
        let last = pb.last_tick();
        pb.pos += f64::from(time.delta_secs() * pb.speed) * TICK_RATE;
        if pb.pos >= last {
            pb.pos = last;
            pb.playing = false;
        }
    }
}

fn publish_view(mut pb: ResMut<Playback>, mut view: ResMut<ViewState>, mut last_pos: Local<f64>) {
    let frames = &pb.frames;
    let Some(last) = frames.len().checked_sub(1) else {
        return;
    };
    let i = (pb.pos.floor() as usize).min(last);
    let j = (i + 1).min(last);
    view.prev = Snapshot::from(&frames[i]);
    view.curr = Snapshot::from(&frames[j]);
    view.alpha = (pb.pos - i as f64).clamp(0.0, 1.0) as f32;
    if pb.jumped {
        let from = i.saturating_sub(CAMERA_WARMUP_TICKS);
        view.cut(frames[from..=i].iter().map(Snapshot::from).collect());
        view.dt = 0.0;
        pb.jumped = false;
    } else {
        // Game time moved by however far the playhead moved (play or step).
        view.dt = ((pb.pos - *last_pos).max(0.0) / TICK_RATE) as f32;
    }
    *last_pos = pb.pos;
}

/// Free orbit: around the car (or ball), mouse drag / right stick to turn,
/// wheel / left stick to zoom.
#[allow(clippy::type_complexity)]
fn free_orbit(
    mut pb: ResMut<Playback>,
    input: Res<controls::OrbitInput>,
    car: Query<&Transform, (With<CarVisual>, Without<Camera3d>, Without<BallVisual>)>,
    ball: Query<&Transform, (With<BallVisual>, Without<Camera3d>, Without<CarVisual>)>,
    mut cam: Query<&mut Transform, With<Camera3d>>,
    mut was_free: Local<bool>,
) {
    let started = pb.free_cam && !*was_free;
    *was_free = pb.free_cam;
    if !pb.free_cam {
        return;
    }
    let (Ok(car), Ok(ball), Ok(mut tf)) = (car.single(), ball.single(), cam.single_mut()) else {
        return;
    };
    let o = &mut pb.orbit;
    if started {
        // Start behind the car, looking the way it faces.
        let f = car.rotation * Vec3::X;
        o.yaw = (-f.z).atan2(-f.x);
    }
    o.yaw += input.turn.x;
    o.pitch = (o.pitch + input.turn.y).clamp(-0.2, 1.5);
    o.distance = (o.distance * input.zoom).clamp(150.0, 6000.0);
    let focus = if o.ball { ball.translation } else { car.translation };
    // Bevy frame: Y up. Yaw 0 looks along +X.
    let dir = Vec3::new(o.yaw.cos() * o.pitch.cos(), o.pitch.sin(), o.yaw.sin() * o.pitch.cos());
    let mut eye = focus + dir * o.distance;
    eye.y = eye.y.max(20.0);
    *tf = Transform::from_translation(eye).looking_at(focus, Vec3::Y);
}
