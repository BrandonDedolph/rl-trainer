//! Placeholder rendering: the arena from the user's collision meshes,
//! flat-shaded, plus a box car and a sphere ball. Real models come later via
//! UModel (brief §5).

pub mod camera;

use std::{fs, io, path::Path};

use bevy::{
    asset::RenderAssetUsages,
    color::palettes::css,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use rocketsim_rs::{math::RotMat, sim::CarConfig};

use crate::sim::{Sim, Snapshot};

/// RocketSim collision meshes are in Bullet units; 1 BT = 50 uu.
const BT_TO_UU: f32 = 50.0;
const ARENA_EXTENT_X: f32 = 4096.0;
const ARENA_EXTENT_Y: f32 = 5120.0;
const ARENA_HEIGHT: f32 = 2048.0;
const BALL_RADIUS: f32 = 91.25;

pub struct RenderPlugin;

impl Plugin for RenderPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(camera::RlCameraPlugin)
            .add_systems(Startup, (spawn_lights, spawn_arena, spawn_car_and_ball))
            .add_systems(Update, (interpolate, draw_field_lines).before(camera::CameraSet));
    }
}

#[derive(Component)]
pub struct CarVisual;

#[derive(Component)]
pub struct BallVisual;

// --- RocketSim (Z up, Unreal units) -> Bevy (Y up). Same mapping as RLViser. ---

pub fn to_bevy(v: rocketsim_rs::math::Vec3) -> Vec3 {
    Vec3::new(v.x, v.z, v.y)
}

/// Car/ball local frame in Bevy: +X forward, +Y up, +Z right.
/// Equivalent to RLViser's quaternion swap (x, z, y, -w).
pub fn rot_to_bevy(m: RotMat) -> Quat {
    Quat::from_mat3(&Mat3::from_cols(to_bevy(m.forward), to_bevy(m.up), to_bevy(m.right))).normalize()
}

fn interpolate(
    sim: Res<Sim>,
    fixed: Res<Time<Fixed>>,
    mut car: Query<&mut Transform, (With<CarVisual>, Without<BallVisual>)>,
    mut ball: Query<&mut Transform, (With<BallVisual>, Without<CarVisual>)>,
) {
    // How far we are between the last two ticks.
    let a = fixed.overstep_fraction();
    let Snapshot { car: c0, ball: b0 } = sim.prev;
    let Snapshot { car: c1, ball: b1 } = sim.curr;

    if let Ok(mut t) = car.single_mut() {
        t.translation = to_bevy(c0.pos).lerp(to_bevy(c1.pos), a);
        t.rotation = rot_to_bevy(c0.rot_mat).slerp(rot_to_bevy(c1.rot_mat), a);
    }
    if let Ok(mut t) = ball.single_mut() {
        t.translation = to_bevy(b0.pos).lerp(to_bevy(b1.pos), a);
        t.rotation = rot_to_bevy(b0.rot_mat).slerp(rot_to_bevy(b1.rot_mat), a);
    }
}

fn spawn_lights(mut commands: Commands) {
    // Bevy's default camera exposure is tuned for daylight-level lux.
    commands.insert_resource(GlobalAmbientLight { brightness: 1500.0, ..default() });
    commands.spawn((
        DirectionalLight { illuminance: bevy::light::light_consts::lux::OVERCAST_DAY, ..default() },
        Transform::from_xyz(2000.0, 4000.0, 1000.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.insert_resource(ClearColor(Color::srgb(0.45, 0.6, 0.8)));
}

/// A collision mesh: triangles (vertex indices) and vertices.
type CmfMesh = (Vec<[i32; 3]>, Vec<[f32; 3]>);

/// Read a RocketSim `.cmf`: i32 tri count, i32 vert count, tris (3 x i32), verts (3 x f32).
fn read_cmf(path: &Path) -> io::Result<CmfMesh> {
    let bytes = fs::read(path)?;
    let mut pos = 0;
    let mut i32_at = |bytes: &[u8]| -> io::Result<i32> {
        let v = bytes
            .get(pos..pos + 4)
            .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "truncated .cmf"))?;
        pos += 4;
        Ok(i32::from_le_bytes(v.try_into().unwrap()))
    };
    let n_tris = i32_at(&bytes)? as usize;
    let n_verts = i32_at(&bytes)? as usize;
    let tris = (0..n_tris)
        .map(|_| Ok([i32_at(&bytes)?, i32_at(&bytes)?, i32_at(&bytes)?]))
        .collect::<io::Result<Vec<_>>>()?;
    let verts = (0..n_verts)
        .map(|_| {
            let mut v = [0f32; 3];
            for c in &mut v {
                *c = f32::from_bits(i32_at(&bytes)? as u32);
            }
            Ok(v)
        })
        .collect::<io::Result<Vec<_>>>()?;
    Ok((tris, verts))
}

fn spawn_arena(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let mesh_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.55, 0.57, 0.62),
        perceptual_roughness: 0.9,
        // Swapping y/z flips winding, and we view the shell from inside: draw both sides.
        cull_mode: None,
        double_sided: true,
        ..default()
    });

    let mut paths: Vec<_> = fs::read_dir("collision_meshes/soccar")
        .expect("collision_meshes/soccar")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "cmf"))
        .collect();
    paths.sort();

    for path in paths {
        let (tris, verts) = match read_cmf(&path) {
            Ok(m) => m,
            Err(e) => {
                warn!("skipping {}: {e}", path.display());
                continue;
            }
        };
        let positions: Vec<[f32; 3]> = verts.iter().map(|[x, y, z]| [x * BT_TO_UU, z * BT_TO_UU, y * BT_TO_UU]).collect();
        let indices: Vec<u32> = tris.iter().flatten().map(|&i| i as u32).collect();
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
            .with_inserted_indices(Indices::U32(indices));
        mesh.duplicate_vertices();
        mesh.compute_flat_normals();
        commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(mesh_mat.clone())));
    }

    // RocketSim adds the floor and side walls as infinite planes, not meshes.
    let floor_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.18, 0.42, 0.2),
        perceptual_roughness: 1.0,
        ..default()
    });
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(ARENA_EXTENT_X * 2.0, ARENA_EXTENT_Y * 2.0))),
        MeshMaterial3d(floor_mat),
    ));
    let wall_mat = materials.add(StandardMaterial {
        base_color: Color::srgba(0.7, 0.75, 0.85, 0.25),
        alpha_mode: AlphaMode::Blend,
        cull_mode: None,
        double_sided: true,
        ..default()
    });
    let wall = meshes.add(Cuboid::new(2.0, ARENA_HEIGHT, ARENA_EXTENT_Y * 2.0));
    for side in [-1.0, 1.0] {
        commands.spawn((
            Mesh3d(wall.clone()),
            MeshMaterial3d(wall_mat.clone()),
            Transform::from_xyz(side * ARENA_EXTENT_X, ARENA_HEIGHT / 2.0, 0.0),
        ));
    }
}

/// Lines for orientation: midfield, center circle, goal lines (blue goal at -Y).
fn draw_field_lines(mut gizmos: Gizmos) {
    let y = 1.0;
    let white = Color::from(css::WHITE);
    gizmos.line(Vec3::new(-ARENA_EXTENT_X, y, 0.0), Vec3::new(ARENA_EXTENT_X, y, 0.0), white);
    gizmos.circle(Isometry3d::new(Vec3::new(0.0, y, 0.0), Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)), 1000.0, white);
    for (z, color) in [(-ARENA_EXTENT_Y, css::DODGER_BLUE), (ARENA_EXTENT_Y, css::ORANGE)] {
        gizmos.line(Vec3::new(-893.0, y, z), Vec3::new(893.0, y, z), Color::from(color));
    }
}

fn spawn_car_and_ball(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    // Octane hitbox. RocketSim gives (length, width, height); Bevy local is (forward, up, right).
    let cfg = CarConfig::octane();
    let size = Vec3::new(cfg.hitbox_size.x, cfg.hitbox_size.z, cfg.hitbox_size.y);
    let offset = Vec3::new(cfg.hitbox_pos_offset.x, cfg.hitbox_pos_offset.z, cfg.hitbox_pos_offset.y);

    let body_mat = materials.add(StandardMaterial { base_color: Color::from(css::DODGER_BLUE), ..default() });
    let nose_mat = materials.add(StandardMaterial { base_color: Color::from(css::YELLOW), ..default() });
    let roof_mat = materials.add(StandardMaterial { base_color: Color::from(css::WHITE), ..default() });

    commands
        .spawn((CarVisual, Transform::default(), Visibility::default()))
        .with_children(|car| {
            car.spawn((
                Mesh3d(meshes.add(Cuboid::from_size(size))),
                MeshMaterial3d(body_mat),
                Transform::from_translation(offset),
            ));
            // Nose marker at the front, so facing direction is obvious.
            car.spawn((
                Mesh3d(meshes.add(Cuboid::new(12.0, size.y * 0.6, size.z * 0.5))),
                MeshMaterial3d(nose_mat),
                Transform::from_translation(offset + Vec3::new(size.x / 2.0 + 6.0, 0.0, 0.0)),
            ));
            // Roof stripe, so upside-down is obvious.
            car.spawn((
                Mesh3d(meshes.add(Cuboid::new(size.x * 0.5, 4.0, size.z * 0.3))),
                MeshMaterial3d(roof_mat),
                Transform::from_translation(offset + Vec3::new(-size.x * 0.1, size.y / 2.0 + 2.0, 0.0)),
            ));
        });

    let ball_mat = materials.add(StandardMaterial { base_color: Color::srgb(0.85, 0.85, 0.85), ..default() });
    let marker_mat = materials.add(StandardMaterial { base_color: Color::from(css::RED), ..default() });
    commands
        .spawn((
            BallVisual,
            Mesh3d(meshes.add(Sphere::new(BALL_RADIUS).mesh().uv(48, 24))),
            MeshMaterial3d(ball_mat),
            Transform::default(),
        ))
        .with_children(|ball| {
            // Markers on the surface make spin visible.
            for dir in [Vec3::X, -Vec3::X, Vec3::Y] {
                ball.spawn((
                    Mesh3d(meshes.add(Sphere::new(14.0))),
                    MeshMaterial3d(marker_mat.clone()),
                    Transform::from_translation(dir * BALL_RADIUS),
                ));
            }
        });
}
