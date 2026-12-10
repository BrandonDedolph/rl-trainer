//! Checks for the patches in vendor/PATCHES.md. They need the user's collision
//! meshes (never committed, brief §5), so they skip when those are missing.

use rocketsim_rs::{
    math::{RotMat, Vec3},
    sim::{Arena, BallState, CarConfig, CarControls, Team},
};

fn meshes() -> bool {
    let ok = std::fs::read_dir("collision_meshes/soccar").is_ok_and(|mut d| d.next().is_some());
    if ok {
        rocketsim_rs::init(Some("collision_meshes"), true);
    } else {
        eprintln!("skipping: no collision meshes");
    }
    ok
}

fn close(a: Vec3, b: Vec3) -> bool {
    (a.x - b.x).abs() < 1e-3 && (a.y - b.y).abs() < 1e-3 && (a.z - b.z).abs() < 1e-3
}

/// #2: ground normal on the floor, on the side wall, and in the air; the Rust
/// and C++ CarState layouts agree (fields survive a round trip).
#[test]
fn ground_normal_and_layout() {
    if !meshes() {
        return;
    }
    let mut arena = Arena::default_standard();
    let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());

    // Floor.
    let mut st = arena.pin_mut().get_car(id);
    st.pos = Vec3::new(0.0, 0.0, 17.0);
    st.rot_mat = RotMat { forward: Vec3::new(1.0, 0.0, 0.0), right: Vec3::new(0.0, 1.0, 0.0), up: Vec3::new(0.0, 0.0, 1.0) };
    st.last_controls = CarControls { throttle: 0.25, steer: -0.5, boost: true, ..Default::default() };
    st.boost = 42.0;
    arena.pin_mut().set_car(id, st).unwrap();
    let back = arena.pin_mut().get_car(id);
    assert_eq!(back.boost, 42.0);
    assert_eq!(back.last_controls.steer, -0.5);
    assert!(back.last_controls.boost);
    arena.pin_mut().step(30);
    let c = arena.pin_mut().get_car(id);
    assert!(c.is_on_ground);
    assert!(close(c.ground_normal, Vec3::new(0.0, 0.0, 1.0)), "{:?}", c.ground_normal);

    // On the +x side wall, nose up, wheels on the wall: normal points at -x.
    let mut st = c;
    st.pos = Vec3::new(4096.0 - 17.0, 0.0, 800.0);
    st.rot_mat = RotMat { forward: Vec3::new(0.0, 0.0, 1.0), right: Vec3::new(0.0, 1.0, 0.0), up: Vec3::new(-1.0, 0.0, 0.0) };
    st.vel = Vec3::new(0.0, 0.0, 0.0);
    st.ang_vel = Vec3::new(0.0, 0.0, 0.0);
    arena.pin_mut().set_car(id, st).unwrap();
    arena.pin_mut().set_car_controls(id, CarControls { throttle: 1.0, ..Default::default() }).unwrap();
    arena.pin_mut().step(5);
    let c = arena.pin_mut().get_car(id);
    assert!(c.wheels_with_contact.iter().all(|w| *w), "{:?}", c.wheels_with_contact);
    assert!(close(c.ground_normal, Vec3::new(-1.0, 0.0, 0.0)), "{:?}", c.ground_normal);

    // In the air: world up.
    let mut st = c;
    st.pos = Vec3::new(0.0, 0.0, 1000.0);
    arena.pin_mut().set_car(id, st).unwrap();
    arena.pin_mut().step(2);
    let c = arena.pin_mut().get_car(id);
    assert!(close(c.ground_normal, Vec3::new(0.0, 0.0, 1.0)), "{:?}", c.ground_normal);
}

/// #1: from standstill, the first throttle tick accelerates at the full
/// 1600 uu/s² (13.33 uu/s in one 120 Hz tick), as measured in game.
#[test]
fn throttle_acts_on_its_own_tick() {
    if !meshes() {
        return;
    }
    let mut arena = Arena::default_standard();
    let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
    // From the game's resting state before a test's first tick, as RLCal
    // records it (wall_side_perp_slow, tick 185). Was: RocketSim's own
    // 120-tick settle, which ends lower and pitched with a few uu/s of rest
    // jitter, so the result depended on the jitter phase (patch #9 moved it).
    let rest: Row = ([0.0, 0.0, 17.0], [0.0000027, 0.0002131, 0.0000027, 1.0], [0.0, 0.0, 0.131], [0.0, 0.05071, 0.0]);
    step_from_row(&mut arena, id, &rest, CarControls { throttle: 1.0, ..Default::default() });
    let v = arena.pin_mut().get_car(id).vel;
    let speed = (v.x * v.x + v.y * v.y).sqrt();
    assert!((speed - 1600.0 / 120.0).abs() < 0.2, "{speed}");
}

/// A car 500 uu up, level, facing +x, that has jumped and can still dodge.
fn airborne(arena: &mut rocketsim_rs::cxx::UniquePtr<Arena>) -> u32 {
    let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
    let mut st = arena.pin_mut().get_car(id);
    st.pos = Vec3::new(0.0, 0.0, 500.0);
    st.rot_mat = RotMat { forward: Vec3::new(1.0, 0.0, 0.0), right: Vec3::new(0.0, 1.0, 0.0), up: Vec3::new(0.0, 0.0, 1.0) };
    st.vel = Vec3::new(0.0, 0.0, 0.0);
    st.ang_vel = Vec3::new(0.0, 0.0, 0.0);
    st.is_on_ground = false;
    st.has_jumped = true;
    st.air_time_since_jump = 0.1;
    st.boost = 100.0;
    arena.pin_mut().set_car(id, st).unwrap();
    arena.pin_mut().step(1);
    id
}

/// #3 and #5: a dodge torques on its jump-press tick, and yaw held through a
/// diagonal dodge adds yaw rate (recorded: flip_diag_front_left, first tick
/// yaw rate 0.090 rad/s; stock RocketSim: none on that tick).
#[test]
fn dodge_torque_and_air_control_on_press_tick() {
    if !meshes() {
        return;
    }
    let mut arena = Arena::default_standard();
    let id = airborne(&mut arena);
    let c = CarControls { jump: true, pitch: -1.0, yaw: -1.0, ..Default::default() };
    arena.pin_mut().set_car_controls(id, c).unwrap();
    arena.pin_mut().step(1);
    let st = arena.pin_mut().get_car(id);
    assert!(st.has_flipped);
    let av = st.ang_vel;
    assert!((av.x * av.x + av.y * av.y).sqrt() > 1.5, "{av:?}");
    assert!((av.z + 0.09).abs() < 0.02, "{av:?}");
}

/// #4: airborne boost with throttle held accelerates at 3175/3 uu/s², not
/// 3375/3 (recorded: half_flip, 8.82 uu/s per tick).
#[test]
fn air_boost_ignores_air_throttle() {
    if !meshes() {
        return;
    }
    let mut arena = Arena::default_standard();
    let id = airborne(&mut arena);
    let v0 = arena.pin_mut().get_car(id).vel;
    arena.pin_mut().set_car_controls(id, CarControls { throttle: 1.0, boost: true, ..Default::default() }).unwrap();
    arena.pin_mut().step(1);
    let dvx = arena.pin_mut().get_car(id).vel.x - v0.x;
    assert!((dvx - 3175.0 / 3.0 / 120.0).abs() < 0.05, "{dvx}");
}

/// #6 and #8: a ground jump from rest gains 291.67 + 4.02 uu/s on the press
/// tick, then 4.02 per tick while the wheels still touch (full jump accel,
/// gravity and the 0.5 g sticky force; no suspension push), as recorded in
/// jump_single (ticks 307-310).
#[test]
fn ground_jump_first_ticks() {
    if !meshes() {
        return;
    }
    let mut arena = Arena::default_standard();
    let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
    let mut st = arena.pin_mut().get_car(id);
    st.pos = Vec3::new(0.0, 0.0, 17.0);
    st.rot_mat = RotMat { forward: Vec3::new(1.0, 0.0, 0.0), right: Vec3::new(0.0, 1.0, 0.0), up: Vec3::new(0.0, 0.0, 1.0) };
    arena.pin_mut().set_car(id, st).unwrap();
    // The ball spawns at the centre, on top of the car: park it away.
    let ball = BallState { pos: Vec3::new(0.0, 3000.0, 93.15), ..Default::default() };
    arena.pin_mut().set_ball(ball);
    arena.pin_mut().step(240);
    arena.pin_mut().set_car_controls(id, CarControls { jump: true, ..Default::default() }).unwrap();
    let mut vz = arena.pin_mut().get_car(id).vel.z;
    for (tick, want) in [(0, 291.667 + 4.02), (1, 4.02), (2, 4.02)] {
        arena.pin_mut().step(1);
        let c = arena.pin_mut().get_car(id);
        assert!(c.wheels_with_contact.iter().all(|w| *w), "tick {tick}");
        assert!((c.vel.z - vz - want).abs() < 0.05, "tick {tick}: {} (want {want})", c.vel.z - vz);
        vz = c.vel.z;
    }
}

/// Rotation matrix from a rigid-body quaternion as RLCal records it.
fn rot_from_quat(x: f32, y: f32, z: f32, w: f32) -> RotMat {
    let rot = |v: [f32; 3]| {
        let q = [x, y, z];
        let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        let t = cross(q, v).map(|c| 2.0 * c);
        let u = cross(q, t);
        Vec3::new(v[0] + w * t[0] + u[0], v[1] + w * t[1] + u[1], v[2] + w * t[2] + u[2])
    };
    RotMat { forward: rot([1.0, 0.0, 0.0]), right: rot([0.0, 1.0, 0.0]), up: rot([0.0, 0.0, 1.0]) }
}

/// A recorded RLCal row: pos, quaternion (x y z w), vel, angvel.
type Row = ([f32; 3], [f32; 4], [f32; 3], [f32; 3]);

/// Put the car in a recorded state and run one tick with the given input.
fn step_from_row(arena: &mut rocketsim_rs::cxx::UniquePtr<Arena>, id: u32, r: &Row, c: CarControls) {
    let mut st = arena.pin_mut().get_car(id);
    st.pos = Vec3::new(r.0[0], r.0[1], r.0[2]);
    st.rot_mat = rot_from_quat(r.1[0], r.1[1], r.1[2], r.1[3]);
    st.vel = Vec3::new(r.2[0], r.2[1], r.2[2]);
    st.ang_vel = Vec3::new(r.3[0], r.3[1], r.3[2]);
    st.boost = 100.0;
    arena.pin_mut().set_car(id, st).unwrap();
    arena.pin_mut().set_car_controls(id, c).unwrap();
    arena.pin_mut().step(1);
}

fn dist(a: Vec3, b: [f32; 3]) -> f32 {
    ((a.x - b[0]).powi(2) + (a.y - b[1]).powi(2) + (a.z - b[2]).powi(2)).sqrt()
}

/// #9 and #11: driving up the side wall's ramp at 2300 uu/s, rear wheels
/// compressed past max travel (recorded: wall_side_perp_fast, ticks 540-543
/// -> 544, game vx 86.88; stock RocketSim 55.3, without #11 93.2). The earlier
/// ticks warm up RocketSim's contact state.
#[test]
fn wall_ramp_pushback_and_deep_compression() {
    if !meshes() {
        return;
    }
    let mut arena = Arena::default_standard();
    let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
    let rows: [(Row, f32); 4] = [
        (([4080.71, 0.07, 203.70], [0.0033906, -0.6426225, 0.0050199, 0.7661590], [495.311, 5.201, 1748.351], [0.01381, -5.49961, -0.05871]), 0.0),
        (([4083.75, 0.12, 218.56], [0.0030292, -0.6576256, 0.0047231, 0.7533242], [364.381, 5.631, 1783.001], [0.00721, -4.73921, -0.10701]), -0.0105),
        (([4085.9199, 0.17, 233.55], [0.0026677, -0.6764264, 0.0043887, 0.7364923], [259.881, 5.681, 1798.7009], [0.01891, -5.49901, -0.10111]), -0.0105),
        (([4087.77, 0.22, 248.59], [0.0023602, -0.6958640, 0.0040596, 0.7181583], [222.471, 5.731, 1804.4009], [0.02661, -5.49921, -0.08651]), -0.0105),
    ];
    for (r, steer) in &rows {
        step_from_row(&mut arena, id, r, CarControls { throttle: 1.0, steer: *steer, boost: true, ..Default::default() });
    }
    let st = arena.pin_mut().get_car(id);
    let err = dist(st.vel, [86.881, 5.561, 1818.6609]);
    assert!(err < 3.0, "{:?} ({err} uu/s off)", st.vel);
}

/// Level car at the field's centre with the given height and vertical
/// velocity, no input, one tick; returns the vertical velocity after it.
fn floor_tick(arena: &mut rocketsim_rs::cxx::UniquePtr<Arena>, id: u32, z: f32, vz: f32) -> f32 {
    step_from_row(arena, id, &([0.0, 0.0, z], [0.0, 0.0, 0.0, 1.0], [0.0, 0.0, vz], [0.0; 3]), CarControls::default());
    arena.pin_mut().get_car(id).vel.z
}

/// #10: a wheel back above the pushback threshold (the resting ~2 uu
/// compression) gets no pushback left over from a compressed tick. With the
/// stale value, a car put at rest after one compressed tick was kicked up by
/// 15-91 uu/s (recorded symptom: wall_side_45deg ticks 651-663, 0.22 rad/s
/// one-step error per tick).
#[test]
fn no_stale_wheel_pushback() {
    if !meshes() {
        return;
    }
    let mut fresh = Arena::default_standard();
    let id = fresh.pin_mut().add_car(Team::Blue, CarConfig::octane());
    let rest = floor_tick(&mut fresh, id, 17.0, 0.0);
    for (z, vz) in [(15.0, -50.0), (13.0, -300.0)] {
        let mut arena = Arena::default_standard();
        let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
        floor_tick(&mut arena, id, z, vz);
        let after = floor_tick(&mut arena, id, 17.0, 0.0);
        assert!((after - rest).abs() < 1.0, "compressed from z {z}: vz {after}, fresh {rest}");
    }
}

/// #20: side friction along the wheel's axle. A side flip lands rolled ~27°
/// on its two left wheels, sliding sideways at 687 uu/s (recorded: flip_left,
/// tick 466 -> 467, game velocity (667.27, 1123.17, -314.64)). With the
/// friction along the axle projected onto the floor, RocketSim was 11.4 uu/s
/// off (vx 662.0, vz -304.5: all the side impulse horizontal). The first
/// step only sets last tick's wheel contact (patch #8's gates).
#[test]
fn side_friction_along_tilted_axle() {
    if !meshes() {
        return;
    }
    let mut arena = Arena::default_standard();
    let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
    let row: Row = ([787.19, -1473.55, 36.53], [-0.1768178, -0.1566682, 0.6798630, 0.6942456], [686.931, 1122.451, -313.211], [-0.01721, 0.74651, 0.01361]);
    let c = CarControls { throttle: 1.0, ..Default::default() };
    step_from_row(&mut arena, id, &row, c);
    step_from_row(&mut arena, id, &row, c);
    let st = arena.pin_mut().get_car(id);
    assert_eq!(st.wheels_with_contact.iter().filter(|w| **w).count(), 2);
    let err = dist(st.vel, [667.271, 1123.171, -314.641]);
    assert!(err < 1.0, "{:?} ({err} uu/s off)", st.vel);
}

/// #12: the half flip's landing, nose first into the curve at the back wall,
/// no input (recorded: half_flip, ticks 608-612 -> 613, game velocity
/// (-273.0, -637.5, 547.2)). Stock RocketSim keeps every tick's body contact
/// points next to the older ones and takes out 376 uu/s instead of the game's
/// 133 (251 uu/s off).
#[test]
fn body_contact_points_are_matched() {
    if !meshes() {
        return;
    }
    let mut arena = Arena::default_standard();
    let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
    let rows: [Row; 5] = [
        ([-862.40, -5024.51, 18.07], [0.0162141, 0.0018531, 0.8099136, -0.5863222], [-698.151, -2150.321, 110.261], [-3.10361, 3.01031, -0.33981]),
        ([-867.30, -5038.02, 22.26], [0.1032272, 0.0377449, 0.8197636, -0.5620564], [-605.551, -1677.751, 430.971], [-4.52381, 2.78121, -1.43151]),
        ([-871.05, -5047.15, 26.91], [0.1742283, 0.0798244, 0.8197929, -0.5396408], [-454.361, -1109.211, 546.221], [-4.93721, 2.16961, -1.08001]),
        ([-874.84, -5056.37, 31.39], [0.1929915, 0.0908298, 0.8184798, -0.5334746], [-454.311, -1106.491, 537.301], [-4.87841, 2.20271, -0.94181]),
        ([-877.22, -5062.14, 36.24], [0.2451540, 0.1250060, 0.8075160, -0.5217193], [-315.981, -764.481, 553.721], [-5.04501, 2.18331, -0.17451]),
    ];
    for r in &rows {
        step_from_row(&mut arena, id, r, CarControls::default());
    }
    let st = arena.pin_mut().get_car(id);
    let err = dist(st.vel, [-273.041, -637.521, 547.221]);
    eprintln!("half flip landing: {:?} ({err} uu/s off)", st.vel);
    assert!(err < 40.0, "{:?} ({err} uu/s off)", st.vel);
}

/// #13: the car body's front edge 2.1 uu from the side wall's ramp at
/// 2300 uu/s (recorded: wall_side_perp_fast, ticks 530-533 -> 534). The game
/// counts it as a contact: 32 uu/s along the ramp normal and a 0.85 rad/s
/// yaw kick. With Bullet's 2.03 uu threshold RocketSim has no contact there
/// (33.7 uu/s, 0.90 rad/s off).
#[test]
fn body_contact_breaking_threshold() {
    if !meshes() {
        return;
    }
    let mut arena = Arena::default_standard();
    let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
    let rows: [(Row, f32); 4] = [
        (([3999.98, -0.02, 71.71], [-0.0009738, -0.3388404, -0.0007526, 0.9408430], [1631.151, -1.201, 1232.6709], [0.01021, -5.49991, 0.00901]), -0.00626),
        (([4012.50, -0.03, 82.52], [-0.0009414, -0.3840652, -0.0008065, 0.9233053], [1502.4109, -1.411, 1297.641], [-0.00031, -5.50001, -0.00081]), -0.00397),
        (([4023.6199, -0.04, 94.42], [-0.0008713, -0.4155925, -0.0008173, 0.9095502], [1334.3409, -1.551, 1427.871], [0.00481, -5.49991, 0.00551]), -0.00328),
        (([4034.0598, -0.05, 106.78], [-0.0007957, -0.4466990, -0.0008011, 0.8946837], [1253.1709, -1.551, 1483.001], [0.00411, -5.49991, 0.00941]), -0.00271),
    ];
    for (r, steer) in &rows {
        step_from_row(&mut arena, id, r, CarControls { throttle: 1.0, steer: *steer, boost: true, ..Default::default() });
    }
    let st = arena.pin_mut().get_car(id);
    let err = dist(st.vel, [1171.771, -1.561, 1512.131]);
    let ang_err = dist(st.ang_vel, [0.31121, -5.42451, 0.85291]);
    eprintln!("ramp body contact: {:?} {:?} ({err} uu/s, {ang_err} rad/s off)", st.vel, st.ang_vel);
    assert!(err < 3.0 && ang_err < 0.1, "{:?} {:?} ({err} uu/s, {ang_err} rad/s off)", st.vel, st.ang_vel);
}

/// #40: side friction solved after the suspension. Driving onto the side
/// wall's ramp at 2300 uu/s, steering, the left wheels reach a steeper facet
/// than the right ones and the uneven pushback rolls the car 1.6 rad/s in one
/// tick (recorded: wall_to_ceiling, ticks 494-496 -> 497, game velocity
/// (2208.46, 98.44, 409.32)). With the side friction from the velocity before
/// the suspension, RocketSim missed the sideways reaction to that roll
/// (vy 94.51, 3.9 uu/s off).
#[test]
fn side_friction_after_suspension() {
    if !meshes() {
        return;
    }
    let mut arena = Arena::default_standard();
    let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
    let rows: [Row; 3] = [
        ([3849.25, 1.22, 18.39], [-0.0000620, -0.0199527, 0.0141749, 0.9997004], [2297.9409, 49.921, 83.281], [0.01031, -2.91391, 1.03211]),
        ([3868.1499, 1.75, 20.07], [-0.0000620, -0.0493059, 0.0190896, 0.9986013], [2268.561, 63.161, 201.441], [0.05871, -5.42371, 0.91061]),
        ([3886.9399, 2.40, 22.25], [0.0000459, -0.0822413, 0.0235727, 0.9963337], [2255.241, 78.261, 261.661], [0.08531, -5.44821, 0.74781]),
    ];
    for r in &rows {
        step_from_row(&mut arena, id, r, CarControls { throttle: 1.0, steer: 1.0, boost: true, ..Default::default() });
    }
    let st = arena.pin_mut().get_car(id);
    let err = dist(st.vel, [2208.4609, 98.441, 409.321]);
    assert!(err < 1.0, "{:?} ({err} uu/s off)", st.vel);
}

/// #41: a body contact with a gap (within #13's breaking threshold) doesn't
/// count as world contact for auto-roll. Climbing the side wall's ramp, the
/// body's front edge passes ~2 uu from the ramp with all four wheels down
/// (recorded: wall_to_ceiling, ticks 499-502 -> 503, game velocity (1604.94,
/// 111.21, 1225.99)). RocketSim applied auto-roll's 100 uu/s² pull toward the
/// ramp after such ticks (1.34 uu/s off, 0.59 without it).
#[test]
fn auto_roll_needs_touching_body_contact() {
    if !meshes() {
        return;
    }
    let mut arena = Arena::default_standard();
    let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
    let rows: [(Row, f32); 4] = [
        (([3939.8298, 5.24, 36.56], [-0.0121572, -0.2008625, 0.0299277, 0.9790867], [1987.241, 126.851, 777.551], [-0.28651, -5.49041, 0.15211]), 1.0),
        (([3955.70, 6.41, 44.07], [-0.0121788, -0.2376660, 0.0322475, 0.9707351], [1904.4309, 140.521, 901.4009], [0.07461, -5.48251, 0.43121]), -1.0),
        (([3971.1699, 7.50, 52.12], [-0.0114019, -0.2728672, 0.0323176, 0.9614412], [1856.4409, 130.231, 965.601], [0.26591, -5.49151, 0.14821]), -1.0),
        (([3985.3098, 8.50, 61.54], [-0.0138889, -0.3105661, 0.0289728, 0.9500086], [1697.121, 120.371, 1130.1709], [-0.05441, -5.48281, -0.43021]), -1.0),
    ];
    for (r, steer) in &rows {
        step_from_row(&mut arena, id, r, CarControls { throttle: 1.0, steer: *steer, boost: true, ..Default::default() });
    }
    let st = arena.pin_mut().get_car(id);
    let err = dist(st.vel, [1604.9409, 111.211, 1225.991]);
    assert!(err < 1.0, "{:?} ({err} uu/s off)", st.vel);
}

/// #42: boost accelerates at the ground rate (2975/3 uu/s²) when any wheel
/// touched last tick. Driving along the ceiling's edge on two wheels while
/// boosting (recorded: ground_parallel_into_wall, ticks 768-769 -> 770, game
/// velocity (850.28, -1607.76, -91.57)). RocketSim used the air rate
/// (3175/3) for fewer than three wheels: 0.56 uu/s too fast along the car.
#[test]
fn boost_rate_from_last_ticks_wheel_contact() {
    if !meshes() {
        return;
    }
    let mut arena = Arena::default_standard();
    let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
    let rows: [Row; 2] = [
        ([3656.49, -377.90, 2008.4299], [0.9921300, 0.1136337, 0.0501313, -0.0158850], [879.7809, -1666.4409, -47.201], [-0.34641, 0.67061, 5.44791]),
        ([3663.73, -391.54, 2007.8999], [0.9890830, 0.1395396, 0.0444128, -0.0164623], [868.7709, -1637.3109, -63.221], [-0.27391, 1.06601, 5.38871]),
    ];
    for r in &rows {
        step_from_row(&mut arena, id, r, CarControls { throttle: 1.0, steer: -1.0, boost: true, ..Default::default() });
    }
    let st = arena.pin_mut().get_car(id);
    assert_eq!(st.wheels_with_contact.iter().filter(|w| **w).count(), 2);
    let err = dist(st.vel, [850.2809, -1607.761, -91.571]);
    assert!(err < 0.3, "{:?} ({err} uu/s off)", st.vel);
}

/// #43: boost stands in for full throttle only if a wheel touched last tick.
/// Landing flat while boosting with no throttle at 2064 uu/s (recorded:
/// aerial_boost, ticks 443-444 -> 445, game velocity (0, 2068.64, -449.63)):
/// the game gains only 4.44 uu/s along the car, the boost's 8.82 minus the
/// coasting brake on four wheels (4.37). RocketSim counted the boost as
/// throttle, so no brake (4.38 uu/s off).
#[test]
fn boost_throttle_on_landing_tick() {
    if !meshes() {
        return;
    }
    let mut arena = Arena::default_standard();
    let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
    let rows: [Row; 2] = [
        ([0.0, -807.37, 32.08], [-0.0032504, 0.0032558, 0.7071027, 0.7070960], [0.0, 2055.3909, -509.161], [0.00041, 0.0, 0.0]),
        ([0.0, -790.17, 27.79], [-0.0032504, 0.0032558, 0.7071027, 0.7070960], [0.0, 2064.2009, -514.6509], [0.00041, 0.0, 0.0]),
    ];
    for r in &rows {
        step_from_row(&mut arena, id, r, CarControls { boost: true, ..Default::default() });
    }
    let st = arena.pin_mut().get_car(id);
    assert_eq!(st.wheels_with_contact.iter().filter(|w| **w).count(), 4);
    let err = dist(st.vel, [0.0, 2068.6409, -449.631]);
    assert!(err < 0.3, "{:?} ({err} uu/s off)", st.vel);
}

/// #8 amendment: `set_car` sets the previous-tick contact gates from the new
/// state, so a car put into a state steps the same as a fresh car put into
/// it, whatever it did before (here: airborne, which left the gates at zero
/// wheels and turned off the first tick's sticky force).
#[test]
fn set_car_resets_previous_tick_contact() {
    if !meshes() {
        return;
    }
    let one_tick = |airborne_first: bool, state: Option<rocketsim_rs::sim::CarState>, kickoff: bool| {
        let mut arena = Arena::default_standard();
        let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
        if airborne_first {
            let mut st = arena.pin_mut().get_car(id);
            st.pos = Vec3::new(0.0, 0.0, 800.0);
            st.is_on_ground = false;
            st.wheels_with_contact = [false; 4];
            arena.pin_mut().set_car(id, st).unwrap();
            arena.pin_mut().step(20);
        }
        if kickoff {
            arena.pin_mut().reset_to_random_kickoff(Some(3));
        }
        if let Some(st) = state {
            arena.pin_mut().set_car(id, st).unwrap();
        }
        let before = arena.pin_mut().get_car(id);
        arena.pin_mut().step(1);
        (before, arena.pin_mut().get_car(id))
    };

    // A mid-drive state, four wheels down (sticky force on).
    let mut arena = Arena::default_standard();
    let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
    arena.pin_mut().set_car_controls(id, CarControls { throttle: 1.0, ..Default::default() }).unwrap();
    arena.pin_mut().step(60);
    let mid = arena.pin_mut().get_car(id);
    assert!(mid.wheels_with_contact.iter().all(|w| *w));
    assert!(mid.wheels_have_world_contact);
    // The new field survives a round trip (C++ and Rust layouts agree).
    let mut st = mid;
    st.wheels_have_world_contact = false;
    arena.pin_mut().set_car(id, st).unwrap();
    assert!(!arena.pin_mut().get_car(id).wheels_have_world_contact);

    let (_, fresh) = one_tick(false, Some(mid), false);
    let (_, reset) = one_tick(true, Some(mid), false);
    assert_eq!((fresh.pos, fresh.vel, fresh.ang_vel), (reset.pos, reset.vel, reset.ang_vel));

    // Kickoff after flying: same first tick as a kickoff in a fresh arena.
    let (_, fresh) = one_tick(false, None, true);
    let (_, reset) = one_tick(true, None, true);
    assert_eq!((fresh.pos, fresh.vel, fresh.ang_vel), (reset.pos, reset.vel, reset.ang_vel));
}
