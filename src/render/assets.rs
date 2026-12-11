//! The real Rocket League models: the Octane, its wheels, the ball and the
//! standard soccar arena, extracted once from the user's own install by
//! `scripts/extract_assets.sh` into `[assets] path` (default `data/assets`,
//! gitignored: Psyonix game data, never committed; brief §5, §9).
//!
//! Each file is used when present; anything missing falls back to the
//! placeholder shapes in `render/mod.rs`.
//!
//! Placement matches the physics exactly:
//! - `arena.glb` is baked in world space by the script, from the map's own
//!   actor layout. The same layout puts the game's collision meshes within
//!   0.1 uu of RocketSim's dumped ones (see `report.json`).
//! - The Octane mesh's origin is RocketSim's car origin (its wheel joints sit
//!   on RocketSim's wheel connection points, to ~0.5 uu).
//! - Wheels follow the sim: suspension from the wheel contact state, steering
//!   from RocketSim's steer-angle curves, spin from the car's speed.
//!
//! The approach follows RLViser (<https://github.com/VirxEC/rlviser>, MIT,
//! Copyright (c) 2023 Eric Veilleux; licence in `LICENSES/RLViser.txt`):
//! UModel extraction from `TAGame/CookedPCConsole`, the Octane body
//! `Body_Octane` and the `WHEEL_Star` wheel, wheels placed from the car's
//! `WheelPairConfig` and spun from its speed. The file format and loader here
//! are our own.

use std::{
    fs,
    path::{Path, PathBuf},
};

use bevy::{
    asset::RenderAssetUsages,
    light::{NotShadowCaster, NotShadowReceiver},
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use rocketsim_rs::sim::{CarConfig, CarState};
use serde::Deserialize;

use super::{
    BallVisual, CarVisual, GHOST_ALPHA, GHOST_BODY, GhostBallVisual, GhostCarVisual, ghost_material, rot_to_bevy, to_bevy,
};
use crate::{Settings, view::ViewState};

pub struct GameAssetsPlugin;

impl Plugin for GameAssetsPlugin {
    fn build(&self, app: &mut App) {
        let settings = &app.world().resource::<Settings>().assets;
        let dir = PathBuf::from(&settings.path);
        let stadium = settings.stadium;

        let arena = load_glb(&dir.join("arena.glb"));
        let car = load_car(&dir);
        let ball = load_glb(&dir.join("ball.glb")).and_then(|m| m.into_iter().next());
        info!(
            "game assets in {}: arena {}, car {}, ball {}",
            dir.display(),
            found(arena.is_some()),
            found(car.is_some()),
            found(ball.is_some())
        );
        if arena.is_none() || car.is_none() {
            info!("run scripts/extract_assets.sh to use the real models (placeholders until then)");
        }

        if let Some(mut groups) = arena {
            if !stadium {
                groups.retain(|(name, _)| !matches!(name.as_str(), "stadium" | "crowd"));
            }
            app.insert_resource(RealArena(groups)).add_systems(Startup, spawn_arena);
        }
        if let Some(car) = car {
            app.insert_resource(car)
                .add_systems(Startup, (spawn_car, spawn_ghost_car))
                .add_systems(Update, update_wheels.after(super::interpolate).before(super::camera::CameraSet));
        }
        if let Some((_, mesh)) = ball {
            app.insert_resource(RealBall(mesh)).add_systems(Startup, (spawn_ball, spawn_ghost_ball));
        }
    }
}

fn found(b: bool) -> &'static str {
    if b { "found" } else { "missing" }
}

/// Arena render groups from `arena.glb` (names set by `scripts/rl_assets.py`).
#[derive(Resource)]
pub struct RealArena(Vec<(String, Mesh)>);

#[derive(Resource)]
pub struct RealBall(Mesh);

/// The Octane body and wheel meshes plus where the wheels go.
#[derive(Resource)]
pub struct RealCar {
    parts: Vec<(String, Mesh)>,
    wheel: Mesh,
    wheels: [WheelSetup; 4],
}

// --- glb reading -------------------------------------------------------------

/// Reads the meshes of a .glb written by `scripts/rl_assets.py`: float
/// positions (and normals, uv0 when present) and u32 indices, one primitive
/// per mesh, already in Bevy axes and uu. Returns None if the file is absent
/// or unreadable.
fn load_glb(path: &Path) -> Option<Vec<(String, Mesh)>> {
    let bytes = fs::read(path).ok()?;
    match parse_glb(&bytes) {
        Ok(meshes) => Some(meshes),
        Err(e) => {
            warn!("{}: {e}", path.display());
            None
        }
    }
}

fn parse_glb(bytes: &[u8]) -> Result<Vec<(String, Mesh)>, String> {
    let u32_at = |i: usize| -> Result<u32, String> {
        bytes.get(i..i + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).ok_or("truncated glb".into())
    };
    if u32_at(0)? != 0x4654_6C67 {
        return Err("not a glb file".into());
    }
    let json_len = u32_at(12)? as usize;
    let json = bytes.get(20..20 + json_len).ok_or("truncated json chunk")?;
    let bin_start = 20 + json_len + 8;
    let bin_len = u32_at(20 + json_len)? as usize;
    let bin = bytes.get(bin_start..bin_start + bin_len).ok_or("truncated bin chunk")?;
    let doc: serde_json::Value = serde_json::from_slice(json).map_err(|e| e.to_string())?;

    let accessor = |i: &serde_json::Value| -> Result<(&[u8], usize, usize), String> {
        let a = &doc["accessors"][i.as_u64().ok_or("bad accessor index")? as usize];
        let v = &doc["bufferViews"][a["bufferView"].as_u64().ok_or("bad bufferView")? as usize];
        let off = v["byteOffset"].as_u64().unwrap_or(0) as usize + a["byteOffset"].as_u64().unwrap_or(0) as usize;
        let count = a["count"].as_u64().ok_or("bad count")? as usize;
        let width = match a["type"].as_str() {
            Some("SCALAR") => 1,
            Some("VEC2") => 2,
            Some("VEC3") => 3,
            _ => return Err("unsupported accessor type".into()),
        };
        // Only float32 (5126) attributes and uint32 (5125) indices are written.
        if !matches!(a["componentType"].as_u64(), Some(5126 | 5125)) {
            return Err("unsupported component type".into());
        }
        let data = bin.get(off..off + count * width * 4).ok_or("accessor out of range")?;
        Ok((data, count, width))
    };
    let floats = |data: &[u8]| -> Vec<f32> {
        data.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect()
    };

    let mut out = Vec::new();
    for m in doc["meshes"].as_array().ok_or("no meshes")? {
        let name = m["name"].as_str().unwrap_or("").to_string();
        let prim = &m["primitives"][0];
        let attrs = &prim["attributes"];
        let (pos, n, _) = accessor(&attrs["POSITION"])?;
        let pos: Vec<[f32; 3]> = floats(pos).as_chunks::<3>().0.to_vec();
        let (idx, _, _) = accessor(&prim["indices"])?;
        let idx: Vec<u32> = idx.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect();
        if idx.iter().any(|&i| i as usize >= n) {
            return Err(format!("mesh {name}: index out of range"));
        }
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
            .with_inserted_indices(Indices::U32(idx));
        if attrs.get("NORMAL").is_some() {
            let (nrm, _, _) = accessor(&attrs["NORMAL"])?;
            let nrm: Vec<[f32; 3]> = floats(nrm).as_chunks::<3>().0.to_vec();
            mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nrm);
        } else {
            mesh.compute_smooth_normals();
        }
        if attrs.get("TEXCOORD_0").is_some() {
            let (uv, _, _) = accessor(&attrs["TEXCOORD_0"])?;
            let uv: Vec<[f32; 2]> = floats(uv).as_chunks::<2>().0.to_vec();
            mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
        }
        out.push((name, mesh));
    }
    Ok(out)
}

// --- the car's wheels --------------------------------------------------------

/// `car.json`: the game's wheel settings for the body (`ProductAsset_Body_TA`
/// FrontAxle/BackAxle) and the wheel mesh's size, written by the script.
#[derive(Deserialize, Default)]
struct CarJson {
    #[serde(default)]
    front_axle: AxleJson,
    #[serde(default)]
    back_axle: AxleJson,
    wheel_mesh: MeshBounds,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase")]
struct AxleJson {
    wheel_mesh_radius: Option<f32>,
    wheel_width: Option<f32>,
    wheel_mesh_offset_side: Option<f32>,
}

#[derive(Deserialize, Default)]
struct MeshBounds {
    min: [f32; 3],
    max: [f32; 3],
}

/// One wheel, in the car's Bevy frame (x forward, y up, z right), uu.
#[derive(Clone, Copy, Debug)]
struct WheelSetup {
    front: bool,
    /// -1 on the car's left, +1 on its right.
    side: f32,
    /// RocketSim's suspension ray start (the wheel's `connection_point_offset`).
    hard_point: Vec3,
    /// Physics wheel radius.
    radius: f32,
    /// Suspension length when the wheel hangs free (RocketSim: rest + travel).
    free_length: f32,
    /// The wheel mesh's scale: radial (x, y) and width (z).
    scale: Vec3,
    /// Pushes the mesh outward (the game's WheelMeshOffsetSide).
    offset_side: f32,
}

/// RLConst::CAR_SPAWN_REST_Z: the car's height when settled on the floor.
const CAR_REST_Z: f32 = 17.0;

fn wheel_setups(cfg: &CarConfig, car: &CarJson) -> [WheelSetup; 4] {
    let mesh_radius = (car.wheel_mesh.max[0] - car.wheel_mesh.min[0]).max(1.0) / 2.0;
    let mesh_width = (car.wheel_mesh.max[2] - car.wheel_mesh.min[2]).max(1.0);
    // RocketSim's wheel order: front first; odd indices are the left wheels
    // (connection point y negated), as in Car.cpp.
    std::array::from_fn(|i| {
        let front = i < 2;
        let (pair, axle) = if front { (&cfg.front_wheels, &car.front_axle) } else { (&cfg.back_wheels, &car.back_axle) };
        let side = if i % 2 == 1 { -1.0 } else { 1.0 };
        let c = pair.connection_point_offset;
        // The back axle leaves WheelMeshRadius at its default; the physics radius matches it.
        let visual_radius = axle.wheel_mesh_radius.unwrap_or(pair.wheel_radius);
        let width = axle.wheel_width.unwrap_or(mesh_width);
        WheelSetup {
            front,
            side,
            hard_point: Vec3::new(c.x, c.z, c.y * side),
            radius: pair.wheel_radius,
            free_length: pair.suspension_rest_length,
            scale: Vec3::new(visual_radius / mesh_radius, visual_radius / mesh_radius, width / mesh_width),
            offset_side: axle.wheel_mesh_offset_side.unwrap_or(0.0),
        }
    })
}

/// RocketSim's STEER_ANGLE_FROM_SPEED_CURVE and POWERSLIDE_STEER_ANGLE_FROM_SPEED_CURVE.
fn piecewise(points: &[(f32, f32)], x: f32) -> f32 {
    let (first, last) = (points[0], points[points.len() - 1]);
    if x <= first.0 {
        return first.1;
    }
    for w in points.windows(2) {
        let ((x0, y0), (x1, y1)) = (w[0], w[1]);
        if x <= x1 {
            return y0 + (y1 - y0) * (x - x0) / (x1 - x0);
        }
    }
    last.1
}

const STEER_ANGLE_FROM_SPEED: [(f32, f32); 6] =
    [(0.0, 0.53356), (500.0, 0.31930), (1000.0, 0.18203), (1500.0, 0.10570), (1750.0, 0.08507), (3000.0, 0.03454)];
const POWERSLIDE_STEER_ANGLE_FROM_SPEED: [(f32, f32); 2] = [(0.0, 0.39235), (2500.0, 0.12610)];

/// The front wheels' steering angle in radians (positive = right), as Car.cpp computes it.
fn steer_angle(car: &CarState) -> f32 {
    let forward_speed = dot(car.vel, car.rot_mat.forward).abs();
    let mut angle = piecewise(&STEER_ANGLE_FROM_SPEED, forward_speed);
    if car.handbrake_val > 0.0 {
        angle += (piecewise(&POWERSLIDE_STEER_ANGLE_FROM_SPEED, forward_speed) - angle) * car.handbrake_val;
    }
    angle * car.last_controls.steer
}

fn dot(a: rocketsim_rs::math::Vec3, b: rocketsim_rs::math::Vec3) -> f32 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

/// Suspension length of one wheel. RocketSim doesn't expose it, so rebuild it:
/// a wheel without contact hangs at full length; one with contact sits where
/// its suspension ray meets the surface. The arena's flat surfaces are planes
/// (floor, ceiling, side and back walls), so trace those exactly; on the
/// curved ramps fall back to the settled length on flat ground.
fn suspension_length(w: &WheelSetup, car_pos: Vec3, car_rot: Quat, contact: bool) -> f32 {
    if !contact {
        return w.free_length;
    }
    let start = car_pos + car_rot * w.hard_point;
    let down = car_rot * -Vec3::Y;
    // Bevy axes: floor y=0, ceiling y=2044, side walls x=±4096, back walls z=±5120.
    let planes = [(Vec3::Y, 0.0), (-Vec3::Y, -2044.0), (Vec3::X, -4096.0), (-Vec3::X, -4096.0), (Vec3::Z, -5120.0), (-Vec3::Z, -5120.0)];
    let mut best = f32::INFINITY;
    for (n, d) in planes {
        // Plane n·p + d = 0, seen from inside the arena (n points in).
        let denom = n.dot(down);
        if denom < -0.5 {
            let t = -(n.dot(start) + d) / denom;
            if t > 0.0 {
                best = best.min(t);
            }
        }
    }
    let traced = best - w.radius;
    if (0.0..=w.free_length).contains(&traced) {
        traced
    } else {
        settled_length(w)
    }
}

/// Suspension length with the car at rest on flat ground.
fn settled_length(w: &WheelSetup) -> f32 {
    (CAR_REST_Z + w.hard_point.y - w.radius).clamp(0.0, w.free_length)
}

/// The wheel's hub in the car frame for a given suspension length.
fn hub(w: &WheelSetup, length: f32) -> Vec3 {
    w.hard_point - Vec3::Y * length + Vec3::Z * w.side * w.offset_side
}

#[derive(Component)]
struct WheelVisual {
    index: usize,
    /// A wheel of the ghost car (follows [`ViewState::ghost`]).
    ghost: bool,
    /// Rolling angle (radians) about the axle.
    spin: f32,
    /// Last rolling rate, kept while airborne.
    rate: f32,
}

fn load_car(dir: &Path) -> Option<RealCar> {
    let parts = load_glb(&dir.join("octane.glb"))?;
    let wheel = load_glb(&dir.join("wheel.glb"))?.into_iter().next()?.1;
    let json: CarJson = fs::read_to_string(dir.join("car.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).map_err(|e| warn!("car.json: {e}")).ok())?;
    Some(RealCar { parts, wheel, wheels: wheel_setups(CarConfig::octane(), &json) })
}

// --- spawning ------------------------------------------------------------------

fn spawn_car(
    mut commands: Commands,
    car: Res<RealCar>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // Plain, cheap materials: blue team paint, dark chassis, dark tyres.
    let body = materials.add(StandardMaterial {
        base_color: Color::srgb(0.06, 0.22, 0.75),
        perceptual_roughness: 0.45,
        metallic: 0.2,
        ..default()
    });
    let chassis = materials.add(StandardMaterial {
        base_color: Color::srgb(0.08, 0.08, 0.09),
        perceptual_roughness: 0.7,
        ..default()
    });
    let tyre = materials.add(StandardMaterial {
        base_color: Color::srgb(0.12, 0.12, 0.13),
        perceptual_roughness: 0.8,
        ..default()
    });
    commands
        .spawn((CarVisual, Transform::default(), Visibility::default()))
        .with_children(|parent| {
            for (name, mesh) in &car.parts {
                let mat = if name == "chassis" { chassis.clone() } else { body.clone() };
                parent.spawn((Mesh3d(meshes.add(mesh.clone())), MeshMaterial3d(mat)));
            }
            let wheel = meshes.add(car.wheel.clone());
            for (index, w) in car.wheels.iter().enumerate() {
                parent.spawn((
                    WheelVisual { index, ghost: false, spin: 0.0, rate: 0.0 },
                    Mesh3d(wheel.clone()),
                    MeshMaterial3d(tyre.clone()),
                    Transform::from_translation(hub(w, settled_length(w))).with_scale(w.scale),
                ));
            }
        });
}

/// The ghost: the same Octane and wheels, see-through, casting no shadow.
fn spawn_ghost_car(
    mut commands: Commands,
    car: Res<RealCar>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let body = materials.add(ghost_material(GHOST_BODY, GHOST_ALPHA));
    let dark = materials.add(ghost_material((0.35, 0.5, 0.55), GHOST_ALPHA));
    let ghost = || (NotShadowCaster, NotShadowReceiver);
    commands
        .spawn((GhostCarVisual, Transform::default(), Visibility::Hidden))
        .with_children(|parent| {
            for (name, mesh) in &car.parts {
                let mat = if name == "chassis" { dark.clone() } else { body.clone() };
                parent.spawn((Mesh3d(meshes.add(mesh.clone())), MeshMaterial3d(mat), ghost()));
            }
            let wheel = meshes.add(car.wheel.clone());
            for (index, w) in car.wheels.iter().enumerate() {
                parent.spawn((
                    WheelVisual { index, ghost: true, spin: 0.0, rate: 0.0 },
                    Mesh3d(wheel.clone()),
                    MeshMaterial3d(dark.clone()),
                    Transform::from_translation(hub(w, settled_length(w))).with_scale(w.scale),
                    ghost(),
                ));
            }
        });
}

fn spawn_ghost_ball(
    mut commands: Commands,
    ball: Res<RealBall>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        GhostBallVisual,
        Mesh3d(meshes.add(ball.0.clone())),
        MeshMaterial3d(materials.add(ghost_material(GHOST_BODY, GHOST_ALPHA * 0.7))),
        Transform::default(),
        Visibility::Hidden,
        NotShadowCaster,
        NotShadowReceiver,
    ));
}

fn spawn_ball(
    mut commands: Commands,
    ball: Res<RealBall>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.82, 0.82, 0.84),
        perceptual_roughness: 0.6,
        ..default()
    });
    commands.spawn((BallVisual, Mesh3d(meshes.add(ball.0.clone())), MeshMaterial3d(mat), Transform::default()));
}

/// How each arena group is drawn. Opaque groups get a depth bias so coplanar
/// layers (dark floor under the grass, lines on top) never fight.
fn arena_material(name: &str, settings: &Settings) -> Option<StandardMaterial> {
    let wall = settings.arena.wall_alpha.clamp(0.0, 1.0);
    let edge = settings.arena.edge_alpha.clamp(0.0, 1.0);
    let opaque = |rgb: (f32, f32, f32), bias: f32| StandardMaterial {
        base_color: Color::srgb(rgb.0, rgb.1, rgb.2),
        perceptual_roughness: 0.9,
        depth_bias: bias,
        ..default()
    };
    let clear = |rgb: (f32, f32, f32), alpha: f32, emissive: bool| -> Option<StandardMaterial> {
        (alpha > 0.0).then(|| StandardMaterial {
            base_color: Color::srgba(rgb.0, rgb.1, rgb.2, alpha),
            emissive: if emissive { LinearRgba::rgb(rgb.0, rgb.1, rgb.2) * 2.0 } else { LinearRgba::BLACK },
            perceptual_roughness: 0.9,
            alpha_mode: if alpha < 1.0 { AlphaMode::Blend } else { AlphaMode::Opaque },
            // Same look from both sides, like the placeholder walls.
            cull_mode: None,
            double_sided: true,
            ..default()
        })
    };
    Some(match name {
        "floor" => opaque((0.16, 0.38, 0.17), 0.0),
        "floor_dark" => opaque((0.10, 0.11, 0.14), -2.0),
        "floor_trim" => opaque((0.55, 0.57, 0.62), 1.0),
        "lines" => opaque((0.92, 0.92, 0.92), 4.0),
        "boost" => StandardMaterial {
            emissive: LinearRgba::rgb(1.0, 0.55, 0.05),
            ..opaque((0.95, 0.6, 0.1), 2.0)
        },
        "stadium" => opaque((0.32, 0.33, 0.36), 0.0),
        "crowd" => opaque((0.16, 0.16, 0.19), 0.0),
        "glass" => clear((0.7, 0.75, 0.85), wall, false)?,
        "glass_blue" => clear((0.35, 0.55, 1.0), wall, false)?,
        "glass_orange" => clear((1.0, 0.6, 0.25), wall, false)?,
        "frame" => clear((0.75, 0.78, 0.85), edge, false)?,
        "glow_blue" => clear((0.15, 0.4, 1.0), edge, true)?,
        "glow_orange" => clear((1.0, 0.45, 0.1), edge, true)?,
        other => {
            warn!("arena.glb: unknown group {other:?}, drawn grey");
            opaque((0.5, 0.5, 0.5), 0.0)
        }
    })
}

fn spawn_arena(
    mut commands: Commands,
    arena: Res<RealArena>,
    settings: Res<Settings>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // One entity (one draw call) per group.
    for (name, mesh) in &arena.0 {
        let Some(mat) = arena_material(name, &settings) else { continue };
        let see_through = mat.alpha_mode != AlphaMode::Opaque;
        let mut e = commands.spawn((Mesh3d(meshes.add(mesh.clone())), MeshMaterial3d(materials.add(mat)), Name::new(name.clone())));
        if see_through {
            // Glass walls shouldn't shade the floor.
            e.insert(NotShadowCaster);
        }
    }
}

// --- per frame -------------------------------------------------------------------

/// Places each wheel from the sim: suspension, steering and rolling.
fn update_wheels(
    view: Res<ViewState>,
    car: Res<RealCar>,
    time: Res<Time>,
    mut wheels: Query<(&mut Transform, &mut WheelVisual)>,
) {
    let dt = time.delta_secs();
    for (mut tf, mut wv) in &mut wheels {
        let state = if wv.ghost {
            match &view.ghost {
                Some(g) => &g.curr.car,
                None => continue,
            }
        } else {
            &view.curr.car
        };
        let steer = steer_angle(state);
        let forward_speed = dot(state.vel, state.rot_mat.forward);
        let (pos, rot) = (to_bevy(state.pos), rot_to_bevy(state.rot_mat));
        let w = &car.wheels[wv.index];
        let contact = state.wheels_with_contact[wv.index];
        let length = suspension_length(w, pos, rot, contact);
        // Rolling: the tread moves with the ground under it; airborne wheels keep turning.
        if contact {
            wv.rate = forward_speed / w.radius;
        }
        wv.spin = (wv.spin - wv.rate * dt).rem_euclid(std::f32::consts::TAU);
        let steer_rot = if w.front { Quat::from_rotation_y(-steer) } else { Quat::IDENTITY };
        // The mesh's outer face is +z: turn the left wheels around (which also
        // reverses their spin axis).
        let side_rot = if w.side < 0.0 { Quat::from_rotation_y(std::f32::consts::PI) } else { Quat::IDENTITY };
        tf.translation = hub(w, length);
        tf.rotation = steer_rot * side_rot * Quat::from_rotation_z(wv.spin * w.side);
        tf.scale = w.scale;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RLConst::BTVehicle::MAX_SUSPENSION_TRAVEL.
    const MAX_SUSPENSION_TRAVEL: f32 = 12.0;

    fn octane() -> [WheelSetup; 4] {
        let json = CarJson {
            front_axle: AxleJson { wheel_mesh_radius: Some(12.5), wheel_width: Some(11.5), wheel_mesh_offset_side: Some(0.25) },
            back_axle: AxleJson { wheel_mesh_radius: None, wheel_width: Some(13.0), wheel_mesh_offset_side: Some(0.25) },
            wheel_mesh: MeshBounds { min: [-16.31, -16.31, -7.26], max: [16.31, 16.31, 7.26] },
        };
        wheel_setups(CarConfig::octane(), &json)
    }

    #[test]
    fn wheels_sit_on_the_floor_at_rest() {
        let car_pos = Vec3::new(0.0, CAR_REST_Z, 0.0);
        for w in octane() {
            let len = suspension_length(&w, car_pos, Quat::IDENTITY, true);
            let hub_world = car_pos + hub(&w, len);
            // The tyre touches the floor: hub height = physics radius.
            assert!((hub_world.y - w.radius).abs() < 1e-3, "{w:?}: hub at {hub_world}");
            assert!((len - settled_length(&w)).abs() < 1e-3);
        }
    }

    #[test]
    fn wheel_hubs_match_the_game_skeleton() {
        // The Octane skeleton's *_Disc_jnt joints (car.json `hubs`, extracted
        // 2026-12-09): x forward, y up, z right. Their height is the free
        // (hanging) wheel in RocketSim's terms, minus MAX_SUSPENSION_TRAVEL.
        let game = [(51.28, -5.97, 26.11), (51.28, -5.97, -26.46), (-34.32, -4.32, 29.4), (-34.32, -4.32, -29.4)];
        for (w, (x, y, z)) in octane().iter().zip(game) {
            let h = hub(w, w.free_length - MAX_SUSPENSION_TRAVEL);
            assert!((h.x - x).abs() < 0.7, "{h} vs {x}");
            assert!((h.y - y).abs() < 0.1, "{h} vs {y}");
            assert!((h.z - z).abs() < 0.7, "{h} vs {z}");
        }
    }

    #[test]
    fn steer_curve_endpoints() {
        assert!((piecewise(&STEER_ANGLE_FROM_SPEED, 0.0) - 0.53356).abs() < 1e-6);
        assert!((piecewise(&STEER_ANGLE_FROM_SPEED, 750.0) - (0.31930 + 0.18203) / 2.0).abs() < 1e-6);
        assert!((piecewise(&STEER_ANGLE_FROM_SPEED, 5000.0) - 0.03454).abs() < 1e-6);
    }

    #[test]
    fn glb_round_trip() {
        // A one-triangle glb in the layout scripts/rl_assets.py writes.
        let pos: [f32; 9] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let idx: [u32; 3] = [0, 1, 2];
        let mut bin: Vec<u8> = pos.iter().flat_map(|f| f.to_le_bytes()).collect();
        bin.extend(idx.iter().flat_map(|i| i.to_le_bytes()));
        let json = br#"{"asset":{"version":"2.0"},"meshes":[{"name":"floor","primitives":[{"attributes":{"POSITION":0},"indices":1}]}],"buffers":[{"byteLength":48}],"bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":12}],"accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"},{"bufferView":1,"componentType":5125,"count":3,"type":"SCALAR"}]}"#;
        let mut json = json.to_vec();
        while !json.len().is_multiple_of(4) {
            json.push(b' ');
        }
        let mut glb = Vec::new();
        glb.extend(0x4654_6C67u32.to_le_bytes());
        glb.extend(2u32.to_le_bytes());
        glb.extend(((12 + 8 + json.len() + 8 + bin.len()) as u32).to_le_bytes());
        glb.extend((json.len() as u32).to_le_bytes());
        glb.extend(0x4E4F_534Au32.to_le_bytes());
        glb.extend(&json);
        glb.extend((bin.len() as u32).to_le_bytes());
        glb.extend(0x004E_4942u32.to_le_bytes());
        glb.extend(&bin);
        let meshes = parse_glb(&glb).unwrap();
        assert_eq!(meshes.len(), 1);
        assert_eq!(meshes[0].0, "floor");
        assert_eq!(meshes[0].1.count_vertices(), 3);
        assert!(parse_glb(&glb[..30]).is_err());
    }
}
