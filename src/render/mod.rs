//! Rendering. With the models extracted from the user's install (`assets`,
//! `scripts/extract_assets.sh`) it draws the real Octane, ball and arena;
//! without them, placeholders: the arena from the user's collision meshes
//! (floor opaque; walls, ramps, goals and ceiling see-through, `[arena]` in
//! config), flat-shaded, plus a box car and a sphere ball.

pub mod assets;
pub mod camera;
mod effects;

use std::{fs, io, path::Path};

use bevy::{
    asset::RenderAssetUsages,
    color::palettes::css,
    light::{NotShadowCaster, NotShadowReceiver},
    mesh::PrimitiveTopology,
    prelude::*,
};
use rocketsim_rs::{math::RotMat, sim::CarConfig};

use crate::{
    Settings,
    sim::Snapshot,
    view::{ViewSet, ViewState},
};

/// RocketSim collision meshes are in Bullet units; 1 BT = 50 uu.
const BT_TO_UU: f32 = 50.0;
const ARENA_EXTENT_X: f32 = 4096.0;
const ARENA_EXTENT_Y: f32 = 5120.0;
const ARENA_HEIGHT: f32 = 2048.0;
const BALL_RADIUS: f32 = 91.25;

pub struct RenderPlugin;

impl Plugin for RenderPlugin {
    fn build(&self, app: &mut App) {
        use assets::{RealArena, RealBall, RealCar};
        app.add_plugins((camera::RlCameraPlugin, assets::GameAssetsPlugin, effects::EffectsPlugin))
            .add_systems(
                Startup,
                (
                    spawn_lights,
                    spawn_arena.run_if(not(resource_exists::<RealArena>)),
                    spawn_car.run_if(not(resource_exists::<RealCar>)),
                    spawn_ball.run_if(not(resource_exists::<RealBall>)),
                    spawn_ghost_car.run_if(not(resource_exists::<RealCar>)),
                    spawn_ghost_ball.run_if(not(resource_exists::<RealBall>)),
                ),
            )
            .add_systems(
                Update,
                (interpolate, draw_field_lines.run_if(not(resource_exists::<RealArena>))).after(ViewSet).before(camera::CameraSet),
            );
    }
}

#[derive(Component)]
pub struct CarVisual;

#[derive(Component)]
pub struct BallVisual;

/// The ghost car (a second recording beside the replayed one, brief §1):
/// see-through, no shadows, hidden unless [`ViewState::ghost`] is set.
#[derive(Component)]
pub struct GhostCarVisual;

/// The ghost's ball, shown once it's somewhere else than the real one.
#[derive(Component)]
pub struct GhostBallVisual;

/// The ghost's look: pale cyan at about a third opacity, glowing a little
/// so it reads in the shade too.
pub fn ghost_material(rgb: (f32, f32, f32), alpha: f32) -> StandardMaterial {
    StandardMaterial {
        base_color: Color::srgba(rgb.0, rgb.1, rgb.2, alpha),
        emissive: LinearRgba::rgb(rgb.0, rgb.1, rgb.2) * 0.4,
        perceptual_roughness: 0.5,
        alpha_mode: AlphaMode::Blend,
        ..default()
    }
}
pub const GHOST_BODY: (f32, f32, f32) = (0.6, 0.92, 1.0);
pub const GHOST_ALPHA: f32 = 0.35;

// --- RocketSim (Z up, Unreal units) -> Bevy (Y up). Same mapping as RLViser. ---

pub fn to_bevy(v: rocketsim_rs::math::Vec3) -> Vec3 {
    Vec3::new(v.x, v.z, v.y)
}

/// Car/ball local frame in Bevy: +X forward, +Y up, +Z right.
/// Equivalent to RLViser's quaternion swap (x, z, y, -w).
pub fn rot_to_bevy(m: RotMat) -> Quat {
    Quat::from_mat3(&Mat3::from_cols(to_bevy(m.forward), to_bevy(m.up), to_bevy(m.right))).normalize()
}

type Ghosts<'w, 's> = Query<
    'w,
    's,
    (&'static mut Transform, &'static mut Visibility, Has<GhostCarVisual>),
    (Or<(With<GhostCarVisual>, With<GhostBallVisual>)>, Without<CarVisual>, Without<BallVisual>),
>;

fn interpolate(
    view: Res<ViewState>,
    mut car: Query<&mut Transform, (With<CarVisual>, Without<BallVisual>)>,
    mut ball: Query<&mut Transform, (With<BallVisual>, Without<CarVisual>)>,
    mut ghosts: Ghosts,
) {
    for (mut t, mut vis, is_car) in &mut ghosts {
        let want = match &view.ghost {
            Some(g) if is_car || g.show_ball => {
                let (s0, s1) = (g.prev, g.curr);
                let (p0, p1, r0, r1) = if is_car {
                    (s0.car.pos, s1.car.pos, s0.car.rot_mat, s1.car.rot_mat)
                } else {
                    (s0.ball.pos, s1.ball.pos, s0.ball.rot_mat, s1.ball.rot_mat)
                };
                t.translation = to_bevy(p0).lerp(to_bevy(p1), g.alpha);
                t.rotation = rot_to_bevy(r0).slerp(rot_to_bevy(r1), g.alpha);
                Visibility::Inherited
            }
            _ => Visibility::Hidden,
        };
        vis.set_if_neq(want);
    }
    let a = view.alpha;
    let Snapshot { car: c0, ball: b0 } = view.prev;
    let Snapshot { car: c1, ball: b1 } = view.curr;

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
    commands.insert_resource(ClearColor(Color::srgb(0.08, 0.09, 0.12)));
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

/// Flat side wall between the corners (RL y) and between the side ramps (RL z):
/// RocketSim models it as a plane, not a mesh, so we draw that part ourselves.
const SIDE_WALL_HALF_LEN: f32 = 3326.0;
const SIDE_WALL_Z: (f32, f32) = (355.0, 1424.0);
/// Goal mouth half-width and the goal's back wall (RL y), from the meshes.
const GOAL_HALF_WIDTH: f32 = 893.0;
const GOAL_BACK_Y: f32 = 6000.0;
/// A collision-mesh triangle counts as floor (drawn opaque) if it faces up
/// within ~18 degrees and stays this close to the ground: the goal floors and
/// the first sliver of each ramp.
const FLOOR_MAX_HEIGHT: f32 = 40.0;
const FLOOR_MIN_NORMAL_Y: f32 = 0.95;
/// Adjacent faces bending more than this get an outline. The curved ramps
/// are tessellated in ~11 degree steps, so they stay smooth.
const EDGE_MIN_ANGLE_DEG: f32 = 20.0;

/// Arena geometry in Bevy space, split into the opaque floor and the see-through rest.
#[derive(Default)]
struct ArenaGeometry {
    floor: Vec<[f32; 3]>,
    clear: Vec<[f32; 3]>,
    /// Outline segments: creases and open edges of the collision meshes.
    edges: Vec<[Vec3; 2]>,
}

fn is_floor(tri: [Vec3; 3]) -> bool {
    let n = (tri[1] - tri[0]).cross(tri[2] - tri[0]).normalize_or_zero();
    n.y.abs() >= FLOOR_MIN_NORMAL_Y && tri.iter().all(|v| v.y < FLOOR_MAX_HEIGHT)
}

impl ArenaGeometry {
    /// Adds one collision mesh (RocketSim frame, Bullet units).
    fn add_cmf(&mut self, (tris, verts): &CmfMesh) {
        use std::collections::HashMap;
        let verts: Vec<Vec3> = verts.iter().map(|&[x, y, z]| Vec3::new(x, z, y) * BT_TO_UU).collect();
        // Edges keyed by welded (rounded) endpoints: the meshes repeat vertices.
        let key = |v: Vec3| (v * 4.0).round().as_ivec3().to_array();
        // Welded endpoints -> (endpoints, normals of the faces sharing the edge).
        type EdgeFaces = HashMap<([i32; 3], [i32; 3]), (Vec3, Vec3, Vec<Vec3>)>;
        let mut edges = EdgeFaces::new();
        for t in tris {
            let Some(tri) = t.iter().map(|&i| verts.get(i as usize).copied()).collect::<Option<Vec<_>>>() else {
                continue;
            };
            let tri = [tri[0], tri[1], tri[2]];
            let out = if is_floor(tri) { &mut self.floor } else { &mut self.clear };
            out.extend(tri.map(|v| v.to_array()));
            let n = (tri[1] - tri[0]).cross(tri[2] - tri[0]).normalize_or_zero();
            for k in 0..3 {
                let (a, b) = (tri[k], tri[(k + 1) % 3]);
                let (ka, kb) = (key(a), key(b));
                let id = if ka < kb { (ka, kb) } else { (kb, ka) };
                edges.entry(id).or_insert_with(|| (a, b, Vec::new())).2.push(n);
            }
        }
        let crease = EDGE_MIN_ANGLE_DEG.to_radians().cos();
        // Winding isn't consistent across the meshes, so compare normals up to sign.
        self.edges.extend(
            edges
                .into_values()
                .filter(|(_, _, ns)| ns.len() != 2 || ns[0].dot(ns[1]).abs() < crease)
                .map(|(a, b, _)| [a, b]),
        );
    }

    /// The planes RocketSim adds itself, where no mesh covers them: the flat
    /// part of each side wall, the ceiling, and the floor inside each goal
    /// (the field's own floor is drawn separately).
    fn add_planes(&mut self) {
        let (z0, z1) = SIDE_WALL_Z;
        let l = SIDE_WALL_HALF_LEN;
        for x in [-ARENA_EXTENT_X, ARENA_EXTENT_X] {
            let c = [Vec3::new(x, z0, -l), Vec3::new(x, z0, l), Vec3::new(x, z1, l), Vec3::new(x, z1, -l)];
            quad(&mut self.clear, c);
        }
        let (x, y, h) = (ARENA_EXTENT_X, ARENA_EXTENT_Y, ARENA_HEIGHT);
        quad(&mut self.clear, [Vec3::new(-x, h, -y), Vec3::new(x, h, -y), Vec3::new(x, h, y), Vec3::new(-x, h, y)]);
        let (gx, gy) = (GOAL_HALF_WIDTH, GOAL_BACK_Y);
        for (y0, y1) in [(-gy, -y), (y, gy)] {
            quad(&mut self.floor, [Vec3::new(-gx, 0.0, y0), Vec3::new(gx, 0.0, y0), Vec3::new(gx, 0.0, y1), Vec3::new(-gx, 0.0, y1)]);
        }
    }
}

fn quad(out: &mut Vec<[f32; 3]>, c: [Vec3; 4]) {
    out.extend([c[0], c[1], c[2], c[0], c[2], c[3]].map(|v| v.to_array()));
}

fn flat_mesh(positions: Vec<[f32; 3]>) -> Mesh {
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.compute_flat_normals();
    mesh
}

fn spawn_arena(
    mut commands: Commands,
    settings: Res<Settings>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut gizmo_assets: ResMut<Assets<GizmoAsset>>,
) {
    let mut paths: Vec<_> = fs::read_dir("collision_meshes/soccar")
        .expect("collision_meshes/soccar")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "cmf"))
        .collect();
    paths.sort();

    let mut geo = ArenaGeometry::default();
    for path in paths {
        match read_cmf(&path) {
            Ok(m) => geo.add_cmf(&m),
            Err(e) => warn!("skipping {}: {e}", path.display()),
        }
    }
    geo.add_planes();

    // Opaque floor: RocketSim's floor plane plus the floor parts of the meshes
    // (goal floors, ramp feet), in the same color so overlaps don't show.
    let floor_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.18, 0.42, 0.2),
        perceptual_roughness: 1.0,
        // Swapping y/z flips winding: draw both sides.
        cull_mode: None,
        double_sided: true,
        ..default()
    });
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(ARENA_EXTENT_X * 2.0, ARENA_EXTENT_Y * 2.0))),
        MeshMaterial3d(floor_mat.clone()),
    ));
    commands.spawn((Mesh3d(meshes.add(flat_mesh(geo.floor))), MeshMaterial3d(floor_mat)));

    // Everything else is see-through, so the car and ball stay visible from
    // behind a wall or the ceiling. One mesh, one draw call. The car and ball
    // are opaque and drawn first, so the blended walls never hide them; the
    // walls all share one tint, so their blend order doesn't matter.
    let arena = &settings.arena;
    let wall_alpha = arena.wall_alpha.clamp(0.0, 1.0);
    if wall_alpha > 0.0 {
        let wall_mat = materials.add(StandardMaterial {
            base_color: Color::srgba(0.7, 0.75, 0.85, wall_alpha),
            perceptual_roughness: 0.9,
            alpha_mode: if wall_alpha < 1.0 { AlphaMode::Blend } else { AlphaMode::Opaque },
            // Looks the same from outside the arena as from inside.
            cull_mode: None,
            double_sided: true,
            ..default()
        });
        commands.spawn((
            Mesh3d(meshes.add(flat_mesh(geo.clear))),
            MeshMaterial3d(wall_mat),
            // Glass walls shouldn't shade the floor.
            NotShadowCaster,
        ));
    }

    // Outlines, so the surfaces still read when they're nearly invisible.
    let edge_alpha = arena.edge_alpha.clamp(0.0, 1.0);
    if edge_alpha > 0.0 {
        let mut lines = GizmoAsset::new();
        let color = Color::srgba(0.85, 0.9, 1.0, edge_alpha);
        for [a, b] in geo.edges {
            lines.line(a, b, color);
        }
        commands.spawn(Gizmo {
            handle: gizmo_assets.add(lines),
            line_config: GizmoLineConfig { width: 1.5, ..default() },
            // Pull the lines just in front of the floor they lie on.
            depth_bias: -0.0001,
        });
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

fn spawn_car(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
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
}

fn spawn_ball(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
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

fn spawn_ghost_car(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let cfg = CarConfig::octane();
    let size = Vec3::new(cfg.hitbox_size.x, cfg.hitbox_size.z, cfg.hitbox_size.y);
    let offset = Vec3::new(cfg.hitbox_pos_offset.x, cfg.hitbox_pos_offset.z, cfg.hitbox_pos_offset.y);
    let mat = materials.add(ghost_material(GHOST_BODY, GHOST_ALPHA));
    commands.spawn((GhostCarVisual, Transform::default(), Visibility::Hidden)).with_children(|car| {
        car.spawn((
            Mesh3d(meshes.add(Cuboid::from_size(size))),
            MeshMaterial3d(mat),
            Transform::from_translation(offset),
            NotShadowCaster,
            NotShadowReceiver,
        ));
    });
}

fn spawn_ghost_ball(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    commands.spawn((
        GhostBallVisual,
        Mesh3d(meshes.add(Sphere::new(BALL_RADIUS).mesh().uv(48, 24))),
        MeshMaterial3d(materials.add(ghost_material(GHOST_BODY, GHOST_ALPHA * 0.7))),
        Transform::default(),
        Visibility::Hidden,
        NotShadowCaster,
        NotShadowReceiver,
    ));
}
