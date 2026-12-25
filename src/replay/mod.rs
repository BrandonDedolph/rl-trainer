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
use rl_trainer::labs::speedflip::compare::Comparison;
use rl_trainer::record::{
    End, Recording,
    events::{self, Marker},
    ghost::{self, Alignment},
    recorder::MIN_ATTEMPT_TICKS,
    resim,
};

use crate::{
    render::{BallVisual, CarVisual, GhostCarVisual, camera::CameraSet},
    sim::{Sim, Snapshot, TICK_RATE, attempts::Attempts},
    view::{AppMode, GhostView, ViewSet, ViewState},
};

/// The ghost's ball is drawn once it's this far from the real one (uu).
const GHOST_BALL_APART: f32 = 2.0;

pub const SPEEDS: [f32; 5] = [0.1, 0.25, 0.5, 0.75, 1.0];
/// Ticks the player camera re-runs before a scrub target (3 s: its slowest
/// smoothing rates are ~2/s, so it's within 0.3% of settled).
const CAMERA_WARMUP_TICKS: usize = 360;

pub struct ReplayPlugin;

impl Plugin for ReplayPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<OpenReplay>()
            .init_resource::<controls::OrbitInput>()
            .init_resource::<PendingGhost>()
            .init_resource::<StartupView>()
            .add_systems(Update, (controls::toggle_replay, open_replay, load_ghost).chain().before(ViewSet))
            .add_systems(
                Update,
                (controls::replay_controls, advance)
                    .chain()
                    .before(ViewSet)
                    .run_if(in_state(AppMode::Replay)),
            )
            .add_systems(Update, publish_view.in_set(ViewSet).run_if(in_state(AppMode::Replay)))
            .add_systems(Update, (free_orbit, compare_cam).after(CameraSet).run_if(in_state(AppMode::Replay)))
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

/// A recording to load as the ghost of whatever is replayed (from the
/// command line's `--ghost` or the replay UI), once a replay is open.
#[derive(Resource, Default)]
pub struct PendingGhost(pub Option<PathBuf>);

/// How the first replay opens (command-line flags, for recording clips
/// without touching the keyboard): camera, panels, speed, and a stretch of
/// ticks to play on a loop.
#[derive(Resource, Default, Clone, Debug, PartialEq)]
pub struct StartupView {
    /// `--camera player|free|side|top`.
    pub cam: Option<ReplayCam>,
    /// `--hide-panels`: as H.
    pub hide_panels: bool,
    /// `--replay-speed <x>` (0.1-1).
    pub speed: Option<f32>,
    /// `--replay-start <tick>`: start playing here.
    pub start: Option<f64>,
    /// `--replay-end <tick>`: on reaching it, play again from the start tick.
    pub end: Option<f64>,
    /// `--angle <behind>,<up>,<room>`: the side + ball camera's view.
    pub angle: Option<Angle>,
}

impl StartupView {
    pub fn is_set(&self) -> bool {
        *self != Self::default()
    }

    pub fn apply(&self, pb: &mut Playback) {
        if let Some(c) = self.cam {
            pb.cam = c;
        }
        pb.hide_panels |= self.hide_panels;
        if let Some(s) = self.speed {
            pb.speed = s.clamp(0.1, 1.0);
        }
        if let Some(t) = self.start {
            pb.seek(t);
        }
        if let Some(a) = self.angle {
            pb.angle = a;
        }
        pb.loop_range = self.end.map(|e| (self.start.unwrap_or(0.0), e));
    }
}

/// A second recording on the same timeline (brief §1: you against the ghost).
pub struct Ghost {
    pub rec: Arc<Recording>,
    pub name: String,
    pub markers: Vec<Marker>,
    pub align: Alignment,
    /// The speedflip comparison of the replayed recording against this one.
    pub compare: Comparison,
    pub visible: bool,
}

impl Ghost {
    pub fn new(main: &Recording, main_name: &str, rec: Arc<Recording>, name: String) -> Self {
        let align = Alignment::at_go(main, &rec);
        Self::aligned(main, main_name, rec, name, align)
    }

    fn aligned(main: &Recording, main_name: &str, rec: Arc<Recording>, name: String, align: Alignment) -> Self {
        let compare = Comparison::new(main, main_name, &rec, &name, align);
        let markers = events::detect(&rec.frames);
        Self { rec, name, markers, align, compare, visible: true }
    }

    /// The same ghost against another replayed recording, or nudged.
    pub fn realign(&self, main: &Recording, main_name: &str, align: Alignment) -> Self {
        Self { visible: self.visible, ..Self::aligned(main, main_name, self.rec.clone(), self.name.clone(), align) }
    }
}

/// How the replay is filmed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplayCam {
    /// The game's camera on the replayed car.
    Player,
    /// Orbit the car or the ball by hand.
    Free,
    /// Broadcast-style, from the side of the path, framing the car and its
    /// ghost (for watching them diverge).
    Side,
    /// From above, travel pointing up the screen.
    Top,
    /// Side-on like `Side`, but framing the car and the ball (for air
    /// dribbles and shots), looking across the line from the car's start to
    /// where the ball ends up.
    SideBall,
}

impl ReplayCam {
    pub fn name(self) -> &'static str {
        match self {
            Self::Player => "player",
            Self::Free => "free orbit",
            Self::Side => "side",
            Self::Top => "top",
            Self::SideBall => "side + ball",
        }
    }

    /// The command line's `--camera` names.
    pub fn parse(name: &str) -> Result<Self, String> {
        Ok(match name {
            "player" => Self::Player,
            "free" => Self::Free,
            "side" => Self::Side,
            "top" => Self::Top,
            "sideball" => Self::SideBall,
            other => return Err(format!("unknown camera {other:?} (player, free, side, top or sideball)")),
        })
    }

    /// V cycles these.
    pub fn next_compare(self) -> Self {
        match self {
            Self::Player | Self::Free => Self::Side,
            Self::Side => Self::Top,
            Self::Top => Self::SideBall,
            Self::SideBall => Self::Player,
        }
    }
}

/// Where the side + ball camera looks from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Angle {
    /// How far it swings behind square to the path (radians; past pi/2 it
    /// comes round to the other side).
    pub behind: f32,
    /// How high it sits, as a share of its distance.
    pub up: f32,
    /// Room around the car and the ball (uu).
    pub room: f32,
}

impl Default for Angle {
    fn default() -> Self {
        Self { behind: SIDE_BALL_BEHIND, up: 0.18, room: SIDE_BALL_MARGIN }
    }
}

impl Angle {
    /// `<degrees behind>,<up>,<room>`.
    pub fn parse(s: &str) -> Result<Self, String> {
        let v: Vec<f32> = s.split(',').map(|x| x.trim().parse().map_err(|e| format!("--angle {s}: {e}"))).collect::<Result<_, _>>()?;
        let [behind, up, room] = v[..] else { return Err(format!("--angle {s}: want <degrees behind>,<up>,<room>")) };
        Ok(Self { behind: behind.to_radians(), up, room })
    }
}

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
    pub cam: ReplayCam,
    /// The side camera looks from the left of the path (else the right).
    pub side_left: bool,
    /// The side + ball camera's view.
    pub angle: Angle,
    pub orbit: Orbit,
    pub ghost: Option<Ghost>,
    /// H: hide the windows (for recording a clip); the timeline stays.
    pub hide_panels: bool,
    /// Play this stretch (from, to) on a loop (`--replay-end`).
    pub loop_range: Option<(f64, f64)>,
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
            cam: ReplayCam::Player,
            side_left: true,
            angle: Angle::default(),
            ghost: None,
            hide_panels: false,
            loop_range: None,
            orbit: Orbit { yaw: 0.0, pitch: 0.35, distance: 900.0, ball: false },
            resim: None,
            showing_resim: false,
            jumped: true,
            status: String::new(),
        }
    }

    /// The timeline's last tick: long enough for the ghost too.
    pub fn last_tick(&self) -> f64 {
        let n = match &self.ghost {
            Some(g) => g.align.timeline_frames(self.frames.len(), g.rec.frames.len()),
            None => self.frames.len(),
        };
        n.saturating_sub(1) as f64
    }

    /// Show `rec` as the ghost, aligned at go.
    pub fn set_ghost(&mut self, rec: Arc<Recording>, name: String) {
        self.ghost = Some(Ghost::new(&self.rec, &self.name, rec, name));
        self.jumped = true;
    }

    /// Move the ghost `ticks` later (+) or earlier on the timeline.
    pub fn nudge_ghost(&mut self, ticks: i64) {
        if let Some(g) = &self.ghost {
            let align = Alignment { offset: g.align.offset - ticks };
            self.ghost = Some(g.realign(&self.rec, &self.name, align));
            self.jumped = true;
        }
    }

    pub fn free_cam(&self) -> bool {
        self.cam == ReplayCam::Free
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

    /// Playing: move the playhead `secs` of real time on (at the replay's
    /// speed), stopping at the end or looping over `loop_range`.
    pub fn play_for(&mut self, secs: f32) {
        if !self.playing {
            return;
        }
        let last = self.last_tick();
        self.pos += f64::from(secs * self.speed) * TICK_RATE;
        if let Some((from, to)) = self.loop_range
            && self.pos >= to.min(last)
        {
            self.seek(from);
        } else if self.pos >= last {
            self.pos = last;
            self.playing = false;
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
    mut startup: ResMut<StartupView>,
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
        pb.cam = old.cam;
        pb.side_left = old.side_left;
        pb.angle = old.angle;
        pb.hide_panels = old.hide_panels;
        pb.speed = old.speed;
        pb.orbit = old.orbit;
        // The same ghost against the new recording.
        pb.ghost = old.ghost.as_ref().map(|g| g.realign(&pb.rec, &pb.name, Alignment::at_go(&pb.rec, &g.rec)));
    }
    // The command line's view, for the first replay only.
    std::mem::take(&mut *startup).apply(&mut pb);
    commands.insert_resource(pb);
    if *mode.get() != AppMode::Replay {
        next.set(AppMode::Replay);
    }
}

/// Load the pending ghost into the open replay.
fn load_ghost(mut pending: ResMut<PendingGhost>, playback: Option<ResMut<Playback>>) {
    let Some(mut pb) = playback else { return };
    let Some(path) = pending.0.take() else { return };
    match ghost::load(&path) {
        Ok(rec) => {
            let name = path.file_stem().map_or_else(|| "ghost".to_owned(), |s| s.to_string_lossy().into_owned());
            info!("ghost {}: {} ticks", path.display(), rec.ticks());
            pb.set_ghost(Arc::new(rec), name);
            if let Some(g) = &pb.ghost {
                info!("\n{}", g.compare.report());
            }
        }
        Err(e) => {
            error!("{e}");
            pb.status = e;
        }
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
    let secs = time.delta_secs();
    pb.play_for(secs);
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
    view.ghost = pb.ghost.as_ref().filter(|g| g.visible).map(|g| {
        let gf = &g.rec.frames;
        let gpos = g.align.ghost_pos(pb.pos, gf.len());
        let gi = gpos.floor() as usize;
        let gj = (gi + 1).min(gf.len() - 1);
        let (a, b) = (gf[gj].ball.pos, frames[j].ball.pos);
        let apart = ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
        GhostView {
            prev: Snapshot::from(&gf[gi]),
            curr: Snapshot::from(&gf[gj]),
            alpha: (gpos - gi as f64).clamp(0.0, 1.0) as f32,
            show_ball: apart > GHOST_BALL_APART,
        }
    });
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
    let free = pb.free_cam();
    let started = free && !*was_free;
    *was_free = free;
    if !free {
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

/// Vertical field of view of the side and top cameras (narrow, like a
/// broadcast camera, so the cars stay big from a distance).
const COMPARE_FOV_DEG: f32 = 30.0;
/// Room around the two cars in the side and top views (uu each way).
const COMPARE_MARGIN: f32 = 260.0;
/// The side + ball camera's room: wider, so the goal shows as the ball goes in.
const SIDE_BALL_MARGIN: f32 = 420.0;
/// How far the side + ball camera swings behind square (radians).
const SIDE_BALL_BEHIND: f32 = 0.9;

/// The side and top cameras: frame the car and its ghost (or just the car);
/// the side + ball camera frames the car and the ball.
///
/// The path direction is fixed per recording (from the car's start toward
/// the ball's, or toward the ball's end for side + ball), so the camera
/// doesn't swing with the car: it slides along beside both, and backs off
/// as they separate.
#[allow(clippy::type_complexity)]
fn compare_cam(
    pb: Res<Playback>,
    car: Query<&Transform, (With<CarVisual>, Without<Camera3d>, Without<GhostCarVisual>)>,
    ghost: Query<(&Transform, &Visibility), (With<GhostCarVisual>, Without<Camera3d>, Without<CarVisual>)>,
    ball: Query<&Transform, (With<BallVisual>, Without<Camera3d>, Without<CarVisual>, Without<GhostCarVisual>)>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut cam: Query<(&mut Transform, &mut Projection), With<Camera3d>>,
) {
    if !matches!(pb.cam, ReplayCam::Side | ReplayCam::Top | ReplayCam::SideBall) {
        return;
    }
    let (Ok(car), Ok((mut tf, mut proj))) = (car.single(), cam.single_mut()) else {
        return;
    };
    let other = if pb.cam == ReplayCam::SideBall {
        ball.single().ok().map(|t| t.translation)
    } else {
        ghost.single().ok().filter(|(_, v)| **v != Visibility::Hidden).map(|(t, _)| t.translation)
    };
    let a = car.translation;
    let b = other.unwrap_or(a);
    let mid = (a + b) / 2.0;
    let path = if pb.cam == ReplayCam::SideBall { ball_path_dir(&pb.rec) } else { path_dir(&pb.rec) };
    let aspect = window.single().map(|w| w.width() / w.height().max(1.0)).unwrap_or(16.0 / 9.0);
    let vfov = COMPARE_FOV_DEG.to_radians();
    let hfov = 2.0 * ((vfov / 2.0).tan() * aspect).atan();
    // Half the extent to fit, along the path and across it.
    let margin = if pb.cam == ReplayCam::SideBall { pb.angle.room } else { COMPARE_MARGIN };
    let d = b - a;
    let along = d.dot(path).abs() / 2.0 + margin;
    let side = Vec3::Y.cross(path).normalize_or(Vec3::X);
    let across = d.dot(side).abs() / 2.0 + margin;
    let (eye, up) = match pb.cam {
        ReplayCam::Side | ReplayCam::SideBall => {
            // Fit the path's extent across the screen and some height up it.
            // Side + ball: the car can be far below the ball too.
            let high = if pb.cam == ReplayCam::SideBall { (d.y.abs() / 2.0 + 0.6 * margin).max(margin) } else { margin };
            let dist = (along / (hfov / 2.0).tan()).max(high / (vfov / 2.0).tan());
            let s = if pb.side_left { side } else { -side };
            // Side + ball: from behind the side a little, so the goal mouth
            // the ball heads for is in view.
            let back = if pb.cam == ReplayCam::SideBall { pb.angle.behind } else { 0.0 };
            let up = if pb.cam == ReplayCam::SideBall { pb.angle.up } else { 0.18 };
            let dir = (s * back.cos() - path * back.sin()).normalize_or(s);
            let mut eye = mid + dir * dist + Vec3::Y * dist * up;
            eye.y = eye.y.max(30.0);
            (eye, Vec3::Y)
        }
        _ => {
            // Travel up the screen: the path's extent fits the height.
            let dist = (along / (vfov / 2.0).tan()).max(across / (hfov / 2.0).tan());
            (mid + Vec3::Y * dist - path * dist * 0.2, path)
        }
    };
    *tf = Transform::from_translation(eye).looking_at(mid, up);
    if let Projection::Perspective(p) = proj.as_mut() {
        p.fov = vfov;
    }
}

/// The horizontal direction (Bevy frame) from the car's first position to
/// the ball's: down the kickoff's path.
pub fn path_dir(rec: &Recording) -> Vec3 {
    let Some(f) = rec.frames.first() else { return Vec3::Z };
    let (c, b) = (f.car.pos, f.ball.pos);
    // RL (x, y) -> Bevy (x, z).
    let d = Vec3::new(b[0] - c[0], 0.0, b[1] - c[1]);
    d.try_normalize().unwrap_or_else(|| {
        let fwd = f.car.rot[0];
        Vec3::new(fwd[0], 0.0, fwd[1]).normalize_or(Vec3::Z)
    })
}

/// The horizontal direction (Bevy frame) from the car's first position to
/// the ball's last: across the field toward where the ball ends up (the
/// goal, for a shot), for the side + ball camera.
pub fn ball_path_dir(rec: &Recording) -> Vec3 {
    let (Some(f), Some(l)) = (rec.frames.first(), rec.frames.last()) else { return Vec3::Z };
    let (c, b) = (f.car.pos, l.ball.pos);
    Vec3::new(b[0] - c[0], 0.0, b[1] - c[1]).try_normalize().unwrap_or_else(|| path_dir(rec))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rl_trainer::record::{CarInfo, Frame, Header, InputSettings, Kind};
    use rocketsim_rs::sim::CarConfig;

    fn playback(n: usize) -> Playback {
        let header = Header::new(Kind::Scripted, CarInfo::new("Octane", CarConfig::octane()), InputSettings::default());
        let frames = (0..n).map(|i| Frame { tick: i as u32, ..Default::default() }).collect();
        Playback::new(Arc::new(Recording { header, frames }), "test".into())
    }

    #[test]
    fn angle_flag() {
        let a = Angle::parse("90,0.5,200").unwrap();
        assert!((a.behind - std::f32::consts::FRAC_PI_2).abs() < 1e-6 && (a.up, a.room) == (0.5, 200.0));
        assert!(Angle::parse("90,0.5").is_err() && Angle::parse("a,b,c").is_err());
    }

    #[test]
    fn camera_names() {
        assert_eq!(ReplayCam::parse("top"), Ok(ReplayCam::Top));
        assert_eq!(ReplayCam::parse("side"), Ok(ReplayCam::Side));
        assert_eq!(ReplayCam::parse("sideball"), Ok(ReplayCam::SideBall));
        assert!(ReplayCam::parse("drone").is_err());
    }

    #[test]
    fn side_ball_looks_across_the_line_to_the_ball_at_the_end() {
        let mut pb = playback(3);
        let rec = Arc::make_mut(&mut pb.rec);
        rec.frames[0].car.pos = [0.0, -4000.0, 17.0];
        rec.frames[0].ball.pos = [0.0, -3800.0, 93.0];
        rec.frames[2].ball.pos = [800.0, 1999.0, 400.0];
        let d = ball_path_dir(rec);
        // RL (x, y) is Bevy (x, z); ends 800 across and 5999 up the field.
        let want = Vec3::new(800.0, 0.0, 5999.0).normalize();
        assert!((d - want).length() < 1e-5, "{d}");
        // No travel: falls back to the kickoff path (car start -> ball start).
        rec.frames[2].ball.pos = [0.0, -4000.0, 93.0];
        assert!((ball_path_dir(rec) - Vec3::Z).length() < 1e-5);
    }

    #[test]
    fn startup_view_sets_camera_panels_speed_and_start() {
        let mut pb = playback(400);
        assert!(!StartupView::default().is_set());
        let v = StartupView { cam: Some(ReplayCam::Top), hide_panels: true, speed: Some(0.5), start: Some(60.0), ..default() };
        assert!(v.is_set());
        v.apply(&mut pb);
        assert_eq!((pb.cam, pb.hide_panels, pb.speed, pb.pos), (ReplayCam::Top, true, 0.5, 60.0));
        assert!(pb.playing && pb.jumped && pb.loop_range.is_none());
        // Half speed: one second of real time is 60 ticks.
        pb.jumped = false;
        pb.play_for(1.0);
        assert!((pb.pos - 120.0).abs() < 1e-6 && !pb.jumped);
        // Out-of-range values are clamped.
        StartupView { speed: Some(4.0), start: Some(1e6), ..default() }.apply(&mut pb);
        assert_eq!((pb.speed, pb.pos), (1.0, 399.0));
    }

    #[test]
    fn replay_end_loops_back_to_the_start() {
        let mut pb = playback(400);
        StartupView { start: Some(60.0), end: Some(310.0), speed: Some(1.0), ..default() }.apply(&mut pb);
        assert_eq!(pb.loop_range, Some((60.0, 310.0)));
        pb.play_for(2.0); // 60 + 240 = 300: not there yet
        assert!((pb.pos - 300.0).abs() < 1e-6);
        pb.play_for(0.1); // 312: back to 60, still playing
        assert_eq!(pb.pos, 60.0);
        assert!(pb.playing);
        // Without a loop it stops at the end.
        let mut pb = playback(100);
        pb.play_for(10.0);
        assert_eq!(pb.pos, 99.0);
        assert!(!pb.playing);
    }
}
