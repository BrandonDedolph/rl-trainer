//! Car effects: the boost flame and the supersonic trail, modelled on the
//! game's own defaults and drawn from [`ViewState`] only, so they work the
//! same live and in replay.
//!
//! **Boost** (`[effects] boost_flame`). The default boost (`Boost_Standard`)
//! attaches its FX actor to the body's `RocketBoost` socket; on the Octane
//! that socket sits on `chassis_jnt` at (-48.5, 0, 9) uu (Unreal x, y, z),
//! i.e. (-48.5, 9, 0) in our car frame. `scripts/rl_assets.py` writes the
//! socket and the size of the body's boost mesh (`Octane_Boost`) into
//! `car.json`; without them the values below, read from the same files, are
//! used. What the game draws there, and what we copy:
//! - a mesh flame (`Octane_Boost`: ~32 uu long, ~15 uu radius, stretched
//!   along the car's velocity by its material): here a two-layer cone,
//!   additive, flickering, short for the first 0.1 s of a boost;
//! - glowing puffs (`Boost_Painted_PS`): 3 per 64 uu travelled, 1-1.5 s
//!   life, 50-100 uu, colour (3, 0.625, 0.1), 25% of the car's velocity
//!   (at most 128 uu/s), rising at 30 uu/s²; alpha and size over life from
//!   the emitter's curves.
//!
//! The flame shows while RocketSim's `is_boosting` is set, which already
//! follows RL's rules (0.1 s minimum, never with 0 boost).
//!
//! **Supersonic** (`[effects] supersonic_trail`). The default trail
//! (`ss_default`) puts one emitter per side at the rear wheels, each with two
//! ribbons living 0.1 s, colour 2 (overbright white), alpha 1 -> 0 over life:
//! one 12 uu wide lying across the trail's "up" (we use the car's up, so it
//! lies flat on whatever the car drives on, walls and ceiling included), one
//! 8 uu wide facing the camera. Driven by RocketSim's `is_supersonic` as is
//! (on at 2200 uu/s, held above 2100 for up to 1 s), faded in and out over a
//! few hundredths of a second so it never pops.
//!
//! **Cost.** Everything is one dynamic mesh with one unlit additive material:
//! one draw call, a few hundred vertices rebuilt on the CPU each frame. No
//! textures: soft edges come from vertex alpha. `RLT_PERF_LOG=<s>` prints
//! the CPU time of the update.
//!
//! **Ghost.** A ghost car ([`ViewState::ghost`]) gets its own flame, puffs
//! and trail, from its own state, drawn at [`GHOST_FX_ALPHA`] of the
//! strength so they read as the ghost's.
//!
//! **Cuts.** A reset, a replay scrub or a mode switch bumps
//! [`ViewState::cut`]; the trail and puffs are dropped then, and also if the
//! car jumps further in one frame than it can drive, so nothing ever
//! streaks across a discontinuity.

use std::{
    collections::VecDeque,
    path::Path,
    time::{Duration, Instant},
};

use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::NoFrustumCulling,
    light::{NotShadowCaster, NotShadowReceiver},
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
    transform::TransformSystems,
};
use rocketsim_rs::sim::CarConfig;
use serde::Deserialize;

use super::{CarVisual, GhostCarVisual, to_bevy};
use rl_trainer::config::EffectsSettings;

use crate::{Settings, view::ViewState};

// --- the game's values -------------------------------------------------------

/// Octane `RocketBoost` socket in the car frame (x forward, y up, z right),
/// from Body_Octane_SF (SkeletalMeshSocket on chassis_jnt), 2026-12-10.
const OCTANE_BOOST_SOCKET: Vec3 = Vec3::new(-48.51, 9.0, 0.0);
/// `Octane_Boost` mesh: length behind the socket and radius (uu).
const OCTANE_FLAME_LENGTH: f32 = 32.3;
const OCTANE_FLAME_RADIUS: f32 = 14.9;
/// RLConst::CAR_SPAWN_REST_Z: the car's height when settled on the floor.
const CAR_REST_Z: f32 = 17.0;
const SUPERSONIC_SPEED: f32 = 2200.0;

/// Boost_Painted_PS: ParticleModuleColor constant, alpha over life, size over life.
const PUFF_COLOR: Vec3 = Vec3::new(3.0, 0.625, 0.1);
const PUFF_ALPHA: [f32; 20] = [
    0.175, 0.564, 0.943, 0.921, 0.862, 0.778, 0.679, 0.577, 0.483, 0.408, 0.363, 0.352, 0.329, 0.284, 0.227, 0.165,
    0.103, 0.051, 0.014, 0.0,
];
const PUFF_SIZE: [f32; 20] = [
    0.25, 0.695, 0.908, 0.975, 0.983, 1.013, 1.062, 1.113, 1.163, 1.213, 1.261, 1.307, 1.349, 1.388, 1.423, 1.452,
    1.475, 1.491, 1.5, 1.5,
];
/// ParticleModuleSpawnPerUnit: one per 32 uu plus one per 64 uu.
const PUFF_SPACING: f32 = 64.0 / 3.0;
/// MaxFrameDistance: moving further in one frame spawns nothing (a teleport).
const PUFF_MAX_FRAME_DISTANCE: f32 = 128.0;
const PUFF_LIFE: (f32, f32) = (1.0, 1.5);
const PUFF_SIZE_X: (f32, f32) = (50.0, 100.0);
const PUFF_SIZE_Y: f32 = 25.0;
const PUFF_INHERIT: f32 = 0.25;
const PUFF_MAX_INHERIT: f32 = 128.0;
const PUFF_RISE: f32 = 30.0;
const MAX_PUFFS: usize = 192;
/// The game's puff texture is a soft smoke sprite; our flat disc needs less
/// alpha to read the same.
const PUFF_ALPHA_SCALE: f32 = 0.16;
/// Puffs fade out between these distances from the camera (uu).
const PUFF_NEAR: (f32, f32) = (50.0, 200.0);

/// ss_default: ribbon life, colour, alpha over life, widths and size over life.
const TRAIL_LIFE: f32 = 0.1;
const TRAIL_COLOR: f32 = 2.0;
const TRAIL_ALPHA: [f32; 19] =
    [1.0, 0.998, 0.99, 0.978, 0.96, 0.936, 0.906, 0.87, 0.828, 0.779, 0.723, 0.66, 0.59, 0.512, 0.426, 0.333, 0.23, 0.12, 0.0];
const TRAIL_SIZE: (f32, f32) = (0.85, 1.22);
const TRAIL_FLAT_WIDTH: f32 = 12.0;
const TRAIL_FACING_WIDTH: f32 = 8.0;
/// Fades so the trail never pops on or off (seconds of game time).
const TRAIL_FADE_IN: f32 = 0.04;
const TRAIL_FADE_OUT: f32 = 0.1;
/// Farther than this in one frame is a jump, not driving.
const MAX_FRAME_MOVE: f32 = 300.0;

/// Our flame's look: how far speed stretches it, its startup and flicker.
const FLAME_STRETCH_AT_SUPERSONIC: f32 = 2.4;
const FLAME_STARTUP_S: f32 = 0.1;
const FLAME_FLICKER_HZ: f32 = 45.0;
const FLAME_SEGMENTS: usize = 12;
const FLAME_OUTER: Vec3 = Vec3::new(3.0, 0.8, 0.12);
const FLAME_CORE: Vec3 = Vec3::new(3.0, 2.4, 1.2);
/// The ghost's effects, this strong.
pub const GHOST_FX_ALPHA: f32 = 0.4;

pub struct EffectsPlugin;

impl Plugin for EffectsPlugin {
    fn build(&self, app: &mut App) {
        let settings = app.world().resource::<Settings>();
        let cfg = settings.effects.clone();
        if !cfg.boost_flame && !cfg.supersonic_trail {
            return;
        }
        let exhaust = Exhaust::load(Path::new(&settings.assets.path));
        info!("boost flame at {} ({})", exhaust.pos, exhaust.source);
        let log_every = std::env::var("RLT_PERF_LOG")
            .ok()
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|&s| s > 0.0)
            .map(Duration::from_secs_f64);
        let ghost = FxState::new(cfg.clone(), exhaust.clone());
        app.insert_resource(Effects { state: FxState::new(cfg, exhaust), ghost, stats: FxStats { log_every, ..default() } })
            .add_systems(Startup, spawn_fx_mesh)
            // After the car, camera and free orbit have moved this frame.
            .add_systems(PostUpdate, update_fx.before(TransformSystems::Propagate));
    }
}

/// Where the flame starts and how big the body's boost mesh is.
#[derive(Clone, Debug)]
pub struct Exhaust {
    /// Car frame (x forward, y up, z right), uu.
    pub pos: Vec3,
    pub length: f32,
    pub radius: f32,
    source: &'static str,
}

impl Default for Exhaust {
    fn default() -> Self {
        Self {
            pos: OCTANE_BOOST_SOCKET,
            length: OCTANE_FLAME_LENGTH,
            radius: OCTANE_FLAME_RADIUS,
            source: "Octane RocketBoost socket, built in",
        }
    }
}

/// `car.json` `boost`, written by `scripts/rl_assets.py`.
#[derive(Deserialize)]
struct BoostJson {
    pos: [f32; 3],
    mesh: Option<BoundsJson>,
}

#[derive(Deserialize)]
struct BoundsJson {
    min: [f32; 3],
    max: [f32; 3],
}

#[derive(Deserialize)]
struct CarBoostJson {
    boost: Option<BoostJson>,
}

impl Exhaust {
    fn load(dir: &Path) -> Self {
        let json = std::fs::read_to_string(dir.join("car.json")).ok();
        json.and_then(|t| Self::from_car_json(&t)).unwrap_or_default()
    }

    fn from_car_json(text: &str) -> Option<Self> {
        let b = serde_json::from_str::<CarBoostJson>(text).ok()?.boost?;
        let pos = Vec3::from_array(b.pos);
        let (length, radius) = match b.mesh {
            Some(m) => {
                let (min, max) = (Vec3::from_array(m.min), Vec3::from_array(m.max));
                // The mesh hangs behind the socket; its cross-section is about round.
                ((pos.x - min.x).max(1.0), ((max.y - min.y).max(max.z - min.z) / 2.0).max(1.0))
            }
            None => (OCTANE_FLAME_LENGTH, OCTANE_FLAME_RADIUS),
        };
        Some(Self { pos, length, radius, source: "car.json (RocketBoost socket)" })
    }
}

#[derive(Resource)]
struct Effects {
    state: FxState,
    ghost: FxState,
    stats: FxStats,
}

#[derive(Default)]
struct FxStats {
    log_every: Option<Duration>,
    since: Option<Instant>,
    total: Duration,
    worst: Duration,
    frames: u32,
}

impl FxStats {
    fn add(&mut self, took: Duration, verts: usize) {
        let Some(every) = self.log_every else { return };
        self.total += took;
        self.worst = self.worst.max(took);
        self.frames += 1;
        let since = *self.since.get_or_insert_with(Instant::now);
        if since.elapsed() >= every {
            let avg = self.total.as_secs_f64() * 1e6 / f64::from(self.frames.max(1));
            println!(
                "effects: cpu avg {avg:.0} us, worst {:.0} us per frame over {} frames ({verts} vertices now)",
                self.worst.as_secs_f64() * 1e6,
                self.frames
            );
            *self = Self { log_every: self.log_every, since: Some(Instant::now()), ..default() };
        }
    }
}

/// The effects mesh of the car (or, `ghost`, of the ghost car).
#[derive(Component)]
struct FxMesh {
    mesh: Handle<Mesh>,
    ghost: bool,
}

fn spawn_fx_mesh(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let material = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        unlit: true,
        alpha_mode: AlphaMode::Add,
        cull_mode: None,
        double_sided: true,
        fog_enabled: false,
        ..default()
    });
    for ghost in [false, true] {
        let mesh = meshes.add(Geo::default().into_mesh());
        commands.spawn((
            FxMesh { mesh: mesh.clone(), ghost },
            Mesh3d(mesh),
            MeshMaterial3d(material.clone()),
            Transform::default(),
            Visibility::Hidden,
            // The vertices are in world space and change every frame.
            NoFrustumCulling,
            NotShadowCaster,
            NotShadowReceiver,
        ));
    }
}

#[allow(clippy::type_complexity)]
fn update_fx(
    view: Res<ViewState>,
    mut fx: ResMut<Effects>,
    car: Query<&Transform, (With<CarVisual>, Without<Camera3d>, Without<GhostCarVisual>)>,
    ghost_car: Query<&Transform, (With<GhostCarVisual>, Without<Camera3d>, Without<CarVisual>)>,
    cam: Query<&Transform, (With<Camera3d>, Without<CarVisual>, Without<GhostCarVisual>)>,
    mut out: Query<(&FxMesh, &mut Visibility)>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let (Ok(car), Ok(cam)) = (car.single(), cam.single()) else {
        return;
    };
    let start = Instant::now();
    let fx = &mut *fx;
    let dt = view.dt.clamp(0.0, 0.1);
    let input = |tf: &Transform, prev: &rocketsim_rs::sim::CarState, curr: &rocketsim_rs::sim::CarState, a: f32| FxInput {
        pos: tf.translation,
        rot: tf.rotation,
        vel: to_bevy(prev.vel).lerp(to_bevy(curr.vel), a),
        boosting: curr.is_boosting && curr.boost > 0.0,
        boosting_time: curr.boosting_time,
        supersonic: curr.is_supersonic,
        cut: view.cut,
    };
    let main = input(car, &view.prev.car, &view.curr.car, view.alpha);
    let ghost = view.ghost.as_ref().zip(ghost_car.single().ok()).map(|(g, tf)| input(tf, &g.prev.car, &g.curr.car, g.alpha));
    let mut verts = 0;
    for (handle, mut vis) in &mut out {
        let geo = if handle.ghost {
            match &ghost {
                Some(i) => {
                    fx.ghost.update(i, dt);
                    let mut geo = fx.ghost.build(i, cam.translation, cam.rotation);
                    geo.fade(GHOST_FX_ALPHA);
                    Some(geo)
                }
                None => {
                    // Start over when a ghost comes back.
                    fx.ghost.cut = None;
                    None
                }
            }
        } else {
            fx.state.update(&main, dt);
            Some(fx.state.build(&main, cam.translation, cam.rotation))
        };
        let geo = geo.unwrap_or_default();
        verts += geo.pos.len();
        let visible = !geo.idx.is_empty();
        if visible && let Some(mesh) = meshes.get_mut(&handle.mesh) {
            geo.write_to(mesh);
        }
        vis.set_if_neq(if visible { Visibility::Inherited } else { Visibility::Hidden });
    }
    fx.stats.add(start.elapsed(), verts);
}

// --- state -------------------------------------------------------------------

/// What the effects need from the view each frame (Bevy frame, uu).
struct FxInput {
    pos: Vec3,
    rot: Quat,
    vel: Vec3,
    boosting: bool,
    boosting_time: f32,
    supersonic: bool,
    cut: u64,
}

struct Puff {
    pos: Vec3,
    vel: Vec3,
    age: f32,
    life: f32,
    size: f32,
}

#[derive(Clone, Copy)]
struct TrailPoint {
    pos: Vec3,
    up: Vec3,
    born: f32,
    strength: f32,
}

struct FxState {
    cfg: EffectsSettings,
    exhaust: Exhaust,
    /// Rear wheel hubs (left, right), car frame.
    rear_hubs: [Vec3; 2],
    /// Game time, seconds (stops while a replay is paused).
    time: f32,
    cut: Option<u64>,
    rng: u32,
    flame: f32,
    last_exhaust: Option<Vec3>,
    /// Distance travelled since the last puff.
    puff_carry: f32,
    puffs: VecDeque<Puff>,
    trail: f32,
    trails: [VecDeque<TrailPoint>; 2],
    last_pos: Option<Vec3>,
}

impl FxState {
    fn new(cfg: EffectsSettings, exhaust: Exhaust) -> Self {
        let back = &CarConfig::octane().back_wheels;
        let c = back.connection_point_offset;
        // Settled on flat ground the hub sits a wheel radius above the floor.
        let hub_y = back.wheel_radius - CAR_REST_Z;
        Self {
            cfg,
            exhaust,
            rear_hubs: [Vec3::new(c.x, hub_y, -c.y.abs()), Vec3::new(c.x, hub_y, c.y.abs())],
            time: 0.0,
            cut: None,
            rng: 0x9E37_79B9,
            flame: 0.0,
            last_exhaust: None,
            puff_carry: 0.0,
            puffs: VecDeque::new(),
            trail: 0.0,
            trails: Default::default(),
            last_pos: None,
        }
    }

    fn rand(&mut self) -> f32 {
        // xorshift32: cheap, deterministic, good enough for flicker.
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }

    fn exhaust_world(&self, i: &FxInput) -> Vec3 {
        i.pos + i.rot * self.exhaust.pos
    }

    fn reset(&mut self, i: &FxInput) {
        self.puffs.clear();
        self.trails.iter_mut().for_each(VecDeque::clear);
        self.last_exhaust = None;
        self.puff_carry = 0.0;
        self.flame = if i.boosting { 1.0 } else { 0.0 };
        self.trail = if i.supersonic { 1.0 } else { 0.0 };
    }

    fn update(&mut self, i: &FxInput, dt: f32) {
        let jumped = self.last_pos.is_some_and(|p| p.distance(i.pos) > MAX_FRAME_MOVE);
        self.last_pos = Some(i.pos);
        if self.cut != Some(i.cut) || jumped {
            self.cut = Some(i.cut);
            self.reset(i);
        }
        self.time += dt;

        if self.cfg.boost_flame {
            self.update_boost(i, dt);
        }
        if self.cfg.supersonic_trail {
            self.update_trail(i, dt);
        }
    }

    fn update_boost(&mut self, i: &FxInput, dt: f32) {
        // The flame comes on at once and dies within a couple of frames.
        self.flame = if i.boosting { 1.0 } else { (self.flame - dt / 0.03).max(0.0) };

        for p in &mut self.puffs {
            p.age += dt;
            p.pos += p.vel * dt;
            p.vel.y += PUFF_RISE * dt;
        }
        self.puffs.retain(|p| p.age < p.life);

        // Puffs are laid along the exhaust's path.
        let here = self.exhaust_world(i);
        let from = self.last_exhaust.replace(here);
        if !i.boosting || dt <= 0.0 {
            self.puff_carry = 0.0;
            return;
        }
        let Some(from) = from else { return };
        let step = here - from;
        let dist = step.length();
        if dist > PUFF_MAX_FRAME_DISTANCE {
            return;
        }
        let mut inherit = i.vel * PUFF_INHERIT;
        if inherit.length() > PUFF_MAX_INHERIT {
            inherit = inherit.normalize() * PUFF_MAX_INHERIT;
        }
        let mut d = PUFF_SPACING - self.puff_carry;
        while d <= dist {
            let f = d / dist;
            let (life, size) = (
                PUFF_LIFE.0 + (PUFF_LIFE.1 - PUFF_LIFE.0) * self.rand(),
                PUFF_SIZE_X.0 + (PUFF_SIZE_X.1 - PUFF_SIZE_X.0) * self.rand(),
            );
            // Spawned partway through the frame: already a little old.
            let age = (1.0 - f) * dt;
            self.puffs.push_back(Puff { pos: from + step * f + inherit * age, vel: inherit, age, life, size });
            if self.puffs.len() > MAX_PUFFS {
                self.puffs.pop_front();
            }
            d += PUFF_SPACING;
        }
        self.puff_carry = PUFF_SPACING - (d - dist);
    }

    fn update_trail(&mut self, i: &FxInput, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        self.trail = if i.supersonic {
            (self.trail + dt / TRAIL_FADE_IN).min(1.0)
        } else {
            (self.trail - dt / TRAIL_FADE_OUT).max(0.0)
        };
        let up = i.rot * Vec3::Y;
        for (k, hub) in self.rear_hubs.into_iter().enumerate() {
            let t = &mut self.trails[k];
            while t.front().is_some_and(|p| self.time - p.born > TRAIL_LIFE) {
                t.pop_front();
            }
            if self.trail > 0.0 {
                t.push_back(TrailPoint { pos: i.pos + i.rot * hub, up, born: self.time, strength: self.trail });
            }
        }
    }

    // --- geometry ------------------------------------------------------------

    fn build(&mut self, i: &FxInput, cam_pos: Vec3, cam_rot: Quat) -> Geo {
        let mut g = Geo::default();
        if self.cfg.supersonic_trail {
            for k in 0..2 {
                trail_ribbons(&mut g, &self.trails[k], self.time, cam_pos);
            }
        }
        if self.cfg.boost_flame {
            let (right, up) = (cam_rot * Vec3::X, cam_rot * Vec3::Y);
            for p in &self.puffs {
                let t = p.age / p.life;
                let alpha = curve(&PUFF_ALPHA, t) * PUFF_ALPHA_SCALE;
                // The sprite is size x 25 uu with only x growing; draw it round.
                let radius = 0.25 * (p.size * curve(&PUFF_SIZE, t) + PUFF_SIZE_Y);
                // The game's sprites fade where they meet a surface and near
                // the camera. Instead: draw each one a radius nearer the
                // camera (so a wall or the floor doesn't cut a hard edge
                // through it), and fade it out close to the camera (so the
                // camera passing through the smoke doesn't wash the screen).
                let to_cam = cam_pos - p.pos;
                let dist = to_cam.length();
                let near = ((dist - PUFF_NEAR.0) / (PUFF_NEAR.1 - PUFF_NEAR.0)).clamp(0.0, 1.0);
                let centre = p.pos + to_cam / dist.max(1.0) * radius.min(dist * 0.5);
                g.disc(centre, right, up, radius, PUFF_COLOR, alpha * smoothstep(near), 8);
            }
            if self.flame > 0.0 {
                self.flame_cone(&mut g, i, right, up, cam_pos);
            }
        }
        g
    }

    fn flame_cone(&mut self, g: &mut Geo, i: &FxInput, cam_right: Vec3, cam_up: Vec3, cam_pos: Vec3) {
        let base = self.exhaust_world(i);
        let fwd = i.rot * Vec3::X;
        let (u, r) = (i.rot * Vec3::Y, i.rot * Vec3::Z);
        // Short for the first moments of a boost, stretched by speed.
        let startup = 0.3 + 0.7 * smoothstep((i.boosting_time / FLAME_STARTUP_S).clamp(0.0, 1.0));
        let speed = i.vel.dot(fwd).max(0.0);
        let stretch = 1.0 + (FLAME_STRETCH_AT_SUPERSONIC - 1.0) * (speed / SUPERSONIC_SPEED).min(1.2);
        // Flicker: value noise on game time (frozen while paused, like the car).
        let phase = self.time * FLAME_FLICKER_HZ;
        let n = |seed: u32| noise(phase, seed);
        let len = self.exhaust.length * startup * stretch * (0.8 + 0.35 * n(1));
        let radius = self.exhaust.radius * (0.88 + 0.2 * n(2)) * (0.6 + 0.4 * startup);
        let bright = self.flame * (0.8 + 0.3 * n(3));
        let axis = -fwd;
        // Outer flame: orange, from the socket's full radius to a point.
        g.cone(base, axis, u, r, radius * 0.75, len, FLAME_OUTER, bright * 0.55, cam_pos);
        // Hot core: shorter, narrower, white-yellow.
        g.cone(base, axis, u, r, radius * 0.4, len * 0.55, FLAME_CORE, bright * 0.8, cam_pos);
        // The exhaust's glow, seen from any side.
        g.disc(base + axis * 2.0, cam_right, cam_up, radius * 1.5, FLAME_OUTER, bright * 0.35, 12);
        // Keep the rng moving so successive boosts differ.
        self.rand();
    }
}

/// Both ribbons of one wheel's trail, oldest point first.
fn trail_ribbons(g: &mut Geo, pts: &VecDeque<TrailPoint>, now: f32, cam_pos: Vec3) {
    let n = pts.len();
    if n < 2 {
        return;
    }
    for facing in [false, true] {
        let mut prev: Option<[u32; 3]> = None;
        for j in 0..n {
            let p = pts[j];
            let a = pts[j.saturating_sub(1)].pos;
            let b = pts[(j + 1).min(n - 1)].pos;
            let Some(tangent) = (b - a).try_normalize() else { continue };
            let t = ((now - p.born) / TRAIL_LIFE).clamp(0.0, 1.0);
            let alpha = curve(&TRAIL_ALPHA, t) * p.strength;
            let size = TRAIL_SIZE.0 + (TRAIL_SIZE.1 - TRAIL_SIZE.0) * t;
            let (width, normal) = if facing {
                (TRAIL_FACING_WIDTH, cam_pos - p.pos)
            } else {
                // Across the car's up: flat on the floor, a wall, the ceiling.
                (TRAIL_FLAT_WIDTH, p.up)
            };
            let Some(side) = tangent.cross(normal).try_normalize() else { continue };
            let half = side * width * size / 2.0;
            let c = Vec3::splat(TRAIL_COLOR);
            let row = [g.vert(p.pos - half, c, 0.0), g.vert(p.pos, c, alpha), g.vert(p.pos + half, c, 0.0)];
            if let Some(q) = prev {
                g.quad(q[0], q[1], row[1], row[0]);
                g.quad(q[1], q[2], row[2], row[1]);
            }
            prev = Some(row);
        }
    }
}

/// Piecewise-linear lookup over [0, 1].
fn curve(table: &[f32], t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0) * (table.len() - 1) as f32;
    let k = (x as usize).min(table.len() - 2);
    table[k] + (table[k + 1] - table[k]) * (x - k as f32)
}

fn smoothstep(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// Smooth value noise in [0, 1].
fn noise(x: f32, seed: u32) -> f32 {
    let hash = |i: i64| {
        let mut h = (i as u32).wrapping_mul(0x9E37_79B1) ^ seed.wrapping_mul(0x85EB_CA77);
        h ^= h >> 15;
        h = h.wrapping_mul(0x2C1B_3C6D);
        h ^= h >> 12;
        (h >> 8) as f32 / (1u32 << 24) as f32
    };
    let i = x.floor();
    let f = smoothstep(x - i);
    let i = i as i64;
    hash(i) + (hash(i + 1) - hash(i)) * f
}

/// World-space triangles with linear RGBA vertex colours (alpha scales the
/// additive colour).
#[derive(Default)]
struct Geo {
    pos: Vec<[f32; 3]>,
    col: Vec<[f32; 4]>,
    idx: Vec<u32>,
}

impl Geo {
    fn vert(&mut self, p: Vec3, c: Vec3, a: f32) -> u32 {
        self.pos.push(p.to_array());
        self.col.push([c.x, c.y, c.z, a]);
        (self.pos.len() - 1) as u32
    }

    fn quad(&mut self, a: u32, b: u32, c: u32, d: u32) {
        self.idx.extend([a, b, c, a, c, d]);
    }

    /// A soft round sprite: bright centre, transparent rim.
    #[allow(clippy::too_many_arguments)]
    fn disc(&mut self, centre: Vec3, right: Vec3, up: Vec3, radius: f32, c: Vec3, alpha: f32, segments: usize) {
        if alpha <= 0.001 {
            return;
        }
        let mid = self.vert(centre, c, alpha);
        let first = self.pos.len() as u32;
        for s in 0..segments {
            let (sin, cos) = (s as f32 / segments as f32 * std::f32::consts::TAU).sin_cos();
            self.vert(centre + (right * cos + up * sin) * radius, c, 0.0);
        }
        for s in 0..segments as u32 {
            self.idx.extend([mid, first + s, first + (s + 1) % segments as u32]);
        }
    }

    /// A cone from `base` along `axis`: full colour at the base ring and its
    /// centre, fading to nothing at the tip.
    #[allow(clippy::too_many_arguments)]
    fn cone(&mut self, base: Vec3, axis: Vec3, u: Vec3, r: Vec3, radius: f32, len: f32, c: Vec3, alpha: f32, cam: Vec3) {
        if alpha <= 0.001 || len <= 0.0 {
            return;
        }
        // Soft silhouette: a ring vertex fades as its side turns edge-on to
        // the camera; looking down the axis (from behind) nothing fades.
        let view = cam - base;
        let across = view - axis * view.dot(axis);
        let side_on = (across.length() / view.length().max(1e-3)).min(1.0);
        let across = across.normalize_or_zero();
        let ring = |g: &mut Self, at: f32, rad: f32, a: f32| -> u32 {
            let first = g.pos.len() as u32;
            for s in 0..FLAME_SEGMENTS {
                let (sin, cos) = (s as f32 / FLAME_SEGMENTS as f32 * std::f32::consts::TAU).sin_cos();
                let d = u * cos + r * sin;
                let facing = 1.0 - side_on * (1.0 - d.dot(across).abs());
                g.vert(base + axis * at + d * rad, c, a * facing * facing);
            }
            first
        };
        let rings = [ring(self, 0.0, radius, alpha), ring(self, len * 0.35, radius * 0.8, alpha * 0.7)];
        let tip = self.vert(base + axis * len, c, 0.0);
        let n = FLAME_SEGMENTS as u32;
        for s in 0..n {
            let t = (s + 1) % n;
            self.quad(rings[0] + s, rings[0] + t, rings[1] + t, rings[1] + s);
            self.idx.extend([rings[1] + s, rings[1] + t, tip]);
        }
        // Close the base, so it reads as a bright disc from behind.
        let mid = self.vert(base + axis * 0.5, c, alpha);
        for s in 0..n {
            self.idx.extend([mid, rings[0] + s, rings[0] + (s + 1) % n]);
        }
    }

    /// Scale every vertex's alpha (the additive strength).
    fn fade(&mut self, k: f32) {
        for c in &mut self.col {
            c[3] *= k;
        }
    }

    fn into_mesh(self) -> Mesh {
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        // A placeholder triangle: the mesh's vertex layout is fixed from the start.
        let mut g = self;
        if g.idx.is_empty() {
            g.vert(Vec3::ZERO, Vec3::ZERO, 0.0);
            g.vert(Vec3::X, Vec3::ZERO, 0.0);
            g.vert(Vec3::Y, Vec3::ZERO, 0.0);
            g.idx.extend([0, 1, 2]);
        }
        g.write_to(&mut mesh);
        mesh
    }

    fn write_to(self, mesh: &mut Mesh) {
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.pos);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.col);
        mesh.insert_indices(Indices::U32(self.idx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> EffectsSettings {
        EffectsSettings::default()
    }

    fn input(pos: Vec3, rot: Quat, vel: Vec3) -> FxInput {
        FxInput { pos, rot, vel, boosting: false, boosting_time: 0.0, supersonic: false, cut: 0 }
    }

    /// Drives straight along the car's forward axis at `speed` for `secs`.
    fn drive(fx: &mut FxState, i: &mut FxInput, speed: f32, secs: f32) {
        let dt = 1.0 / 240.0;
        let fwd = i.rot * Vec3::X;
        for _ in 0..(secs / dt) as usize {
            i.pos += fwd * speed * dt;
            i.vel = fwd * speed;
            fx.update(i, dt);
        }
    }

    #[test]
    fn exhaust_from_car_json() {
        let e = Exhaust::from_car_json(
            r#"{"hubs":{},"boost":{"socket":"RocketBoost","pos":[-48.51,9.0,0.0],"mesh":{"min":[-80.77,-5.82,-14.46],"max":[-48.77,23.98,14.83]}}}"#,
        )
        .unwrap();
        assert_eq!(e.pos, OCTANE_BOOST_SOCKET);
        assert!((e.length - OCTANE_FLAME_LENGTH).abs() < 0.1, "{e:?}");
        assert!((e.radius - OCTANE_FLAME_RADIUS).abs() < 0.1, "{e:?}");
        // An older car.json without it: no override.
        assert!(Exhaust::from_car_json(r#"{"hubs":{}}"#).is_none());
    }

    #[test]
    fn no_flame_without_boosting() {
        let mut fx = FxState::new(cfg(), Exhaust::default());
        let mut i = input(Vec3::new(0.0, 17.0, 0.0), Quat::IDENTITY, Vec3::ZERO);
        drive(&mut fx, &mut i, 1500.0, 0.5);
        let g = fx.build(&i, Vec3::new(-300.0, 100.0, 0.0), Quat::IDENTITY);
        assert!(g.idx.is_empty());
        i.boosting = true;
        drive(&mut fx, &mut i, 1500.0, 0.5);
        assert!(!fx.puffs.is_empty());
        assert!(!fx.build(&i, Vec3::new(-300.0, 100.0, 0.0), Quat::IDENTITY).idx.is_empty());
        // Boost stops: the flame is gone within a few frames; puffs drift out over their life.
        i.boosting = false;
        drive(&mut fx, &mut i, 1500.0, 0.05);
        assert_eq!(fx.flame, 0.0);
        drive(&mut fx, &mut i, 1500.0, PUFF_LIFE.1 + 0.1);
        assert!(fx.puffs.is_empty());
        assert!(fx.build(&i, Vec3::ZERO, Quat::IDENTITY).idx.is_empty());
    }

    #[test]
    fn puffs_follow_the_spawn_rate() {
        let mut fx = FxState::new(cfg(), Exhaust::default());
        let mut i = input(Vec3::new(0.0, 17.0, 0.0), Quat::IDENTITY, Vec3::ZERO);
        i.boosting = true;
        drive(&mut fx, &mut i, 1000.0, 0.64);
        // 640 uu at three per 64 uu.
        assert!((fx.puffs.len() as i32 - 30).abs() <= 1, "{}", fx.puffs.len());
    }

    #[test]
    fn trail_fades_and_resets_on_a_cut() {
        let mut fx = FxState::new(cfg(), Exhaust::default());
        let mut i = input(Vec3::new(0.0, 17.0, 0.0), Quat::IDENTITY, Vec3::ZERO);
        i.supersonic = true;
        drive(&mut fx, &mut i, 2250.0, 0.3);
        // About the ribbon's life worth of points.
        let n = fx.trails[0].len();
        assert!((20..=26).contains(&n), "{n}");
        // Supersonic ends: the trail fades out instead of vanishing.
        i.supersonic = false;
        drive(&mut fx, &mut i, 2150.0, 0.05);
        assert!(fx.trail > 0.0 && !fx.trails[0].is_empty());
        drive(&mut fx, &mut i, 2150.0, 0.3);
        assert!(fx.trails.iter().all(VecDeque::is_empty));

        // A scrub: nothing from before the jump survives.
        i.supersonic = true;
        drive(&mut fx, &mut i, 2250.0, 0.2);
        i.cut += 1;
        i.pos += Vec3::new(50.0, 0.0, 0.0);
        fx.update(&i, 0.0);
        assert!(fx.trails.iter().all(VecDeque::is_empty));
        assert!(fx.puffs.is_empty());
    }

    #[test]
    fn a_teleport_without_a_cut_breaks_the_trail() {
        let mut fx = FxState::new(cfg(), Exhaust::default());
        let mut i = input(Vec3::new(0.0, 17.0, 0.0), Quat::IDENTITY, Vec3::ZERO);
        i.supersonic = true;
        drive(&mut fx, &mut i, 2250.0, 0.2);
        i.pos = Vec3::new(3000.0, 17.0, 3000.0);
        fx.update(&i, 1.0 / 240.0);
        assert!(fx.trails.iter().all(|t| t.len() <= 1));
    }

    #[test]
    fn trail_lies_flat_on_a_wall() {
        // On the right side wall (+x in Bevy), nose up: the car's up points into the arena (-x).
        let rot = Quat::from_mat3(&Mat3::from_cols(Vec3::Y, -Vec3::X, Vec3::Z));
        let mut fx = FxState::new(cfg(), Exhaust::default());
        let mut i = input(Vec3::new(4079.0, 600.0, 0.0), rot, Vec3::ZERO);
        i.supersonic = true;
        drive(&mut fx, &mut i, 2250.0, 0.2);
        let g = fx.build(&i, Vec3::new(3500.0, 200.0, 0.0), Quat::IDENTITY);
        // The flat ribbons (drawn first per wheel) stay at the hub's distance from the wall.
        let hub_x = (i.pos + rot * fx.rear_hubs[0]).x;
        let n = fx.trails[0].len() * 3;
        for p in &g.pos[..n] {
            assert!((p[0] - hub_x).abs() < 0.01, "{p:?} vs wall-parallel x {hub_x}");
        }
    }

    #[test]
    fn curves() {
        assert_eq!(curve(&TRAIL_ALPHA, 0.0), 1.0);
        assert_eq!(curve(&TRAIL_ALPHA, 1.0), 0.0);
        assert!((curve(&[0.0, 1.0], 0.25) - 0.25).abs() < 1e-6);
        for k in 0..100 {
            let v = noise(k as f32 * 0.37, 7);
            assert!((0.0..=1.0).contains(&v));
        }
    }
}
