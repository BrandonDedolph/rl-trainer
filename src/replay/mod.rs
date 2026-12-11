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
}

impl ReplayCam {
    pub fn name(self) -> &'static str {
        match self {
            Self::Player => "player",
            Self::Free => "free orbit",
            Self::Side => "side",
            Self::Top => "top",
        }
    }

    /// V cycles these.
    pub fn next_compare(self) -> Self {
        match self {
            Self::Player | Self::Free => Self::Side,
            Self::Side => Self::Top,
            Self::Top => Self::Player,
        }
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
    pub orbit: Orbit,
    pub ghost: Option<Ghost>,
    /// H: hide the windows (for recording a clip); the timeline stays.
    pub hide_panels: bool,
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
            ghost: None,
            hide_panels: false,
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
        pb.cam = old.cam;
        pb.side_left = old.side_left;
        pb.hide_panels = old.hide_panels;
        pb.speed = old.speed;
        pb.orbit = old.orbit;
        // The same ghost against the new recording.
        pb.ghost = old.ghost.as_ref().map(|g| g.realign(&pb.rec, &pb.name, Alignment::at_go(&pb.rec, &g.rec)));
    }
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

/// The side and top cameras: frame the car and its ghost (or just the car).
///
/// The path direction is fixed per recording (from the car's start toward
/// the ball's), so the camera doesn't swing with the car: it slides along
/// beside both, and backs off as they separate.
#[allow(clippy::type_complexity)]
fn compare_cam(
    pb: Res<Playback>,
    car: Query<&Transform, (With<CarVisual>, Without<Camera3d>, Without<GhostCarVisual>)>,
    ghost: Query<(&Transform, &Visibility), (With<GhostCarVisual>, Without<Camera3d>, Without<CarVisual>)>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut cam: Query<(&mut Transform, &mut Projection), With<Camera3d>>,
) {
    if !matches!(pb.cam, ReplayCam::Side | ReplayCam::Top) {
        return;
    }
    let (Ok(car), Ok((mut tf, mut proj))) = (car.single(), cam.single_mut()) else {
        return;
    };
    let other = ghost.single().ok().filter(|(_, v)| **v != Visibility::Hidden).map(|(t, _)| t.translation);
    let a = car.translation;
    let b = other.unwrap_or(a);
    let mid = (a + b) / 2.0;
    let path = path_dir(&pb.rec);
    let aspect = window.single().map(|w| w.width() / w.height().max(1.0)).unwrap_or(16.0 / 9.0);
    let vfov = COMPARE_FOV_DEG.to_radians();
    let hfov = 2.0 * ((vfov / 2.0).tan() * aspect).atan();
    // Half the extent to fit, along the path and across it.
    let d = b - a;
    let along = d.dot(path).abs() / 2.0 + COMPARE_MARGIN;
    let side = Vec3::Y.cross(path).normalize_or(Vec3::X);
    let across = d.dot(side).abs() / 2.0 + COMPARE_MARGIN;
    let (eye, up) = match pb.cam {
        ReplayCam::Side => {
            // Fit the path's extent across the screen and some height up it.
            let dist = (along / (hfov / 2.0).tan()).max(COMPARE_MARGIN / (vfov / 2.0).tan());
            let s = if pb.side_left { side } else { -side };
            (mid + s * dist + Vec3::Y * dist * 0.18, Vec3::Y)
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
