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
    // The ball spawns at the centre, over this car; asleep before #32, it
    // now lands on the roof. Park it.
    arena.pin_mut().set_ball(BallState { pos: Vec3::new(0.0, 3000.0, 93.15), ..Default::default() });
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

/// #64: the full throttle that boosting forces in the air follows last tick's
/// boost. Along the nose, from rp_double_reset (run 20261224-200250): 8.175 on
/// the first boosting tick with throttle -0.1575, 8.815 on the next ones, and
/// 0.554 on the tick after boost ends with throttle 0.9685.
#[test]
fn air_boost_throttle_lags_a_tick() {
    if !meshes() {
        return;
    }
    let mut arena = Arena::default_standard();
    let id = airborne(&mut arena);
    let mut v = arena.pin_mut().get_car(id).vel.x;
    let mut dv = |throttle: f32, boost: bool| {
        arena.pin_mut().set_car_controls(id, CarControls { throttle, boost, ..Default::default() }).unwrap();
        arena.pin_mut().step(1);
        let now = arena.pin_mut().get_car(id).vel.x;
        now - std::mem::replace(&mut v, now)
    };
    let mut check = |throttle, boost, want: f32| {
        let got = dv(throttle, boost);
        assert!((got - want).abs() < 0.03, "throttle {throttle} boost {boost}: {got}, want {want}");
    };
    check(-0.1575, false, -0.0875);
    check(-0.1575, true, 8.175);
    // BOOST_MIN_TIME keeps it boosting for 12 ticks.
    for _ in 1..12 {
        check(-0.1575, true, 8.815);
    }
    check(0.9685, false, 0.554);
    check(0.9685, false, 0.538);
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
        (([4080.71, 0.07, 203.70], [0.0033906, -0.6426225, 0.0050199, 0.766_159], [495.311, 5.201, 1748.351], [0.01381, -5.49961, -0.05871]), 0.0),
        (([4083.75, 0.12, 218.56], [0.0030292, -0.6576256, 0.0047231, 0.7533242], [364.381, 5.631, 1783.001], [0.00721, -4.73921, -0.10701]), -0.0105),
        (([4_085.92, 0.17, 233.55], [0.0026677, -0.6764264, 0.0043887, 0.7364923], [259.881, 5.681, 1798.7009], [0.01891, -5.49901, -0.10111]), -0.0105),
        (([4087.77, 0.22, 248.59], [0.0023602, -0.695_864, 0.0040596, 0.7181583], [222.471, 5.731, 1804.4009], [0.02661, -5.49921, -0.08651]), -0.0105),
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
    let row: Row = ([787.19, -1473.55, 36.53], [-0.1768178, -0.1566682, 0.679_863, 0.6942456], [686.931, 1122.451, -313.211], [-0.01721, 0.74651, 0.01361]);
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
        ([-877.22, -5062.14, 36.24], [0.245_154, 0.125_006, 0.807_516, -0.5217193], [-315.981, -764.481, 553.721], [-5.04501, 2.18331, -0.17451]),
    ];
    for r in &rows {
        step_from_row(&mut arena, id, r, CarControls::default());
    }
    let st = arena.pin_mut().get_car(id);
    let err = dist(st.vel, [-273.041, -637.521, 547.221]);
    eprintln!("half flip landing: {:?} ({err} uu/s off)", st.vel);
    assert!(err < 40.0, "{:?} ({err} uu/s off)", st.vel);
}

/// #31 for the car body against the world (and #13 withdrawn): the car
/// body's front edge skims the side wall's ramp at 2300 uu/s (recorded:
/// wall_side_perp_fast, ticks 530-533 -> 534). The game counts the facet on
/// one side as a contact (32 uu/s along the ramp normal, a 0.85 rad/s yaw
/// kick) and not the one on the other side. The full-size box with Bullet's
/// own breaking threshold gets exactly that (0.03 uu/s off). On the shrunk box
/// RocketSim had no contact (33.7 uu/s, 0.90 rad/s off); a threshold 1.05x or
/// more on the full box takes in the other side too (15.7 uu/s, 0.90 rad/s).
#[test]
fn body_contact_breaking_threshold() {
    if !meshes() {
        return;
    }
    let mut arena = Arena::default_standard();
    let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
    let rows: [(Row, f32); 4] = [
        (([3999.98, -0.02, 71.71], [-0.0009738, -0.3388404, -0.0007526, 0.940_843], [1631.151, -1.201, 1232.6709], [0.01021, -5.49991, 0.00901]), -0.00626),
        (([4012.50, -0.03, 82.52], [-0.0009414, -0.3840652, -0.0008065, 0.9233053], [1502.4109, -1.411, 1297.641], [-0.00031, -5.50001, -0.00081]), -0.00397),
        (([4023.6199, -0.04, 94.42], [-0.0008713, -0.4155925, -0.0008173, 0.9095502], [1_334.341, -1.551, 1427.871], [0.00481, -5.49991, 0.00551]), -0.00328),
        (([4034.0598, -0.05, 106.78], [-0.0007957, -0.446_699, -0.0008011, 0.8946837], [1253.1709, -1.551, 1483.001], [0.00411, -5.49991, 0.00941]), -0.00271),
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

/// #13 withdrawn: Bullet's own car-world breaking threshold (Octane 2.03 uu),
/// not a larger one. Recorded: aerial_pitch_yaw, the car coming down tilted
/// onto the floor with no input (ticks 618-621 -> 622). The game has no body
/// contact on 622; a threshold 1.01x or more makes one (4.85 uu/s, 0.37 rad/s
/// off; 1.075x as #13 had it, the same).
#[test]
fn body_contact_stock_threshold() {
    if !meshes() {
        return;
    }
    let mut arena = Arena::default_standard();
    let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
    let rows: [Row; 4] = [
        ([-908.80, -290.31, 56.40], [-0.2071907, -0.2733042, 0.8077515, -0.4794941], [-332.611, 744.291, -177.981], [-2.44071, 0.99841, 1.19361]),
        ([-911.50, -284.15, 54.83], [-0.1978253, -0.2677475, 0.8084902, -0.4853043], [-324.611, 739.571, -188.411], [-2.49251, 0.83111, 1.37951]),
        ([-914.14, -278.03, 53.17], [-0.1886702, -0.2618078, 0.8086395, -0.4918967], [-316.611, 734.9109, -198.771], [-2.54101, 0.66791, 1.56811]),
        ([-916.71, -271.94, 51.44], [-0.1796771, -0.2553286, 0.8082398, -0.4992714], [-308.641, 730.3409, -207.531], [-2.62821, 0.49901, 1.75051]),
    ];
    for r in &rows {
        step_from_row(&mut arena, id, r, CarControls::default());
    }
    let st = arena.pin_mut().get_car(id);
    let err = dist(st.vel, [-300.731, 725.8909, -214.881]);
    let ang_err = dist(st.ang_vel, [-2.75251, 0.32501, 1.92641]);
    eprintln!("tilted landing, no body contact: {:?} {:?} ({err} uu/s, {ang_err} rad/s off)", st.vel, st.ang_vel);
    assert!(err < 1.0 && ang_err < 0.05, "{:?} {:?} ({err} uu/s, {ang_err} rad/s off)", st.vel, st.ang_vel);
}

/// #30: the car-ball extra hit impulse comes from the car and ball as they
/// were at the start of the tick. Recorded: ballhit_drop_on_roof, ball falling
/// onto the front of the roof of a car at rest (row 425); the game's impulse is
/// (0, 178.9, 116.0) uu/s (row 427 minus row 426, gravity added back; the
/// impulse lands after the next row is read, see physcmp's
/// hit_impulse_pending). Stock RocketSim: (0, 183.2, 118.7), taken after the
/// car's suspension impulses of the tick.
#[test]
fn ball_hit_impulse_from_tick_start_state() {
    if !meshes() {
        return;
    }
    let mut arena = Arena::default_standard();
    let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
    let ball = BallState {
        pos: Vec3::new(0.0, -2894.47, 143.12),
        vel: Vec3::new(0.0, 92.781, -314.441),
        ang_vel: Vec3::new(0.20721, 0.0, 0.0),
        ..Default::default()
    };
    arena.pin_mut().set_ball(ball);
    let row: Row = ([0.0, -2999.8499, 17.01], [-0.0034068, 0.0034122, 0.7071174, 0.7070798], [0.0, -0.011, 0.271], [0.00061, 0.0, 0.0]);
    step_from_row(&mut arena, id, &row, CarControls::default());
    let hit = arena.pin_mut().get_car(id).ball_hit_info;
    assert!(hit.is_valid, "no hit");
    let e = hit.extra_hit_vel;
    assert!(dist(e, [0.0, 178.9, 116.0]) < 0.3, "extra hit impulse {e:?}");
}

/// #31: the car's hitbox is full size, so the ball touches the roof from
/// 1.905 uu away (the contact breaking threshold) as in the game: over the
/// recorded roof touches (ballhit_rest_on_car, ballhit_dribble_carry) every
/// tick starting at most 1.9045 uu above the hitbox's top touches and none
/// from 1.9047 up. Stock RocketSim's box was 0.067 uu small on every face
/// (contact only below 1.838 uu).
#[test]
fn hitbox_full_size_for_ball_contact() {
    if !meshes() {
        return;
    }
    let mut arena = Arena::default_standard();
    let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
    let mut car = arena.pin_mut().get_car(id);
    car.pos = Vec3::new(0.0, 0.0, 300.0);
    car.rot_mat = RotMat { forward: Vec3::new(1.0, 0.0, 0.0), right: Vec3::new(0.0, 1.0, 0.0), up: Vec3::new(0.0, 0.0, 1.0) };
    // Top of the Octane hitbox: offset 20.755 + half height 19.32955.
    let top = 300.0 + 20.755 + 19.32955;
    for (gap, want) in [(1.85, true), (1.90, true), (1.91, false)] {
        arena.pin_mut().set_car(id, car).unwrap();
        let ball = BallState { pos: Vec3::new(13.0, 0.0, top + 91.25 + gap), vel: Vec3::new(0.0, 0.0, -1.0), ..Default::default() };
        arena.pin_mut().set_ball(ball);
        arena.pin_mut().step(1);
        assert_eq!(arena.pin_mut().get_car(id).ball_hit_info.is_valid, want, "gap {gap}");
    }
}

/// #32: a ball at rest isn't frozen. Placed in the air with zero velocity it
/// falls on the next tick (recorded: every RLCal test's first row, e.g.
/// ballhit_drop_on_roof: z 500 -> 499.95, vz -5.411); at rest on the floor
/// and hit by a car it gets that tick's gravity (ballhit_drive_1000, row 268
/// -> 269: game (0, 1716.67, 506.75); stock RocketSim, which slept the ball,
/// (0, 1715.4, 510.3)).
#[test]
fn ball_at_rest_is_not_frozen() {
    if !meshes() {
        return;
    }
    let mut arena = Arena::default_standard();
    let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());

    arena.pin_mut().set_ball(BallState { pos: Vec3::new(0.0, -2986.0, 500.0), ..Default::default() });
    arena.pin_mut().step(1);
    let b = arena.pin_mut().get_ball();
    assert!((b.vel.z + 5.4167).abs() < 0.01, "air: vz {}", b.vel.z);

    // The car drives a few ticks away from the ball first (suspension and
    // ball-floor contact as in a recording), then from the recorded row.
    let row: Row = ([0.0, -1659.2, 17.0], [-0.0033691, 0.0033744, 0.7071015, 0.707096], [0.0, 1288.2909, 0.371], [-0.00021, 0.0, 0.0]);
    let away: Row = ([0.0, -2659.2, 17.0], row.1, row.2, row.3);
    let throttle = CarControls { throttle: 1.0, ..Default::default() };
    for _ in 0..4 {
        arena.pin_mut().set_ball(BallState { pos: Vec3::new(0.0, -1500.0, 93.0), ..Default::default() });
        step_from_row(&mut arena, id, &away, throttle);
    }
    arena.pin_mut().set_ball(BallState { pos: Vec3::new(0.0, -1500.0, 93.0), ..Default::default() });
    step_from_row(&mut arena, id, &row, throttle);
    let b = arena.pin_mut().get_ball();
    assert!(dist(b.vel, [0.0, 1716.67, 506.75]) < 0.2, "hit: {:?}", b.vel);
}

/// #33: no restitution velocity threshold. Recorded: ball_drop_lateral row
/// 764, the ball settling on the floor at vz -5.75 bounces to +3.44 (0.6 x);
/// stock RocketSim stopped it (vz 0: Bullet 3 drops restitution below
/// 10 uu/s).
#[test]
fn slow_ball_still_bounces() {
    if !meshes() {
        return;
    }
    let mut arena = Arena::default_standard();
    let _ = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
    let ball = BallState {
        pos: Vec3::new(2870.43, 0.0, 93.11),
        vel: Vec3::new(506.671, 0.0, -5.751),
        ang_vel: Vec3::new(0.0, 5.55691, 0.0),
        ..Default::default()
    };
    arena.pin_mut().set_ball(ball);
    arena.pin_mut().step(1);
    let b = arena.pin_mut().get_ball();
    assert!(dist(b.vel, [506.691, 0.0, 3.441]) < 0.05, "{:?}", b.vel);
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
        ([3849.25, 1.22, 18.39], [-0.0000620, -0.0199527, 0.0141749, 0.9997004], [2297.941, 49.921, 83.281], [0.01031, -2.91391, 1.03211]),
        ([3868.15, 1.75, 20.07], [-0.0000620, -0.0493059, 0.0190896, 0.9986013], [2268.561, 63.161, 201.441], [0.05871, -5.42371, 0.91061]),
        ([3886.94, 2.40, 22.25], [0.0000459, -0.0822413, 0.0235727, 0.9963337], [2255.241, 78.261, 261.661], [0.08531, -5.44821, 0.74781]),
    ];
    for r in &rows {
        step_from_row(&mut arena, id, r, CarControls { throttle: 1.0, steer: 1.0, boost: true, ..Default::default() });
    }
    let st = arena.pin_mut().get_car(id);
    let err = dist(st.vel, [2208.461, 98.441, 409.321]);
    assert!(err < 1.0, "{:?} ({err} uu/s off)", st.vel);
}

/// #41: a body contact with a gap (within Bullet's breaking threshold) doesn't
/// count as world contact for auto-roll. Climbing the side wall's ramp, the
/// body's front edge passes ~2 uu from the ramp with all four wheels down
/// (recorded: wall_to_ceiling, ticks 499-502 -> 503, game velocity (1604.94,
/// 111.21, 1225.99)). RocketSim applied auto-roll's 100 uu/s² pull toward the
/// ramp after such ticks (physcmp one step, tick 503: 1.19 uu/s off, 0.46
/// without it).
#[test]
fn auto_roll_needs_touching_body_contact() {
    if !meshes() {
        return;
    }
    let mut arena = Arena::default_standard();
    let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
    let rows: [(Row, f32); 4] = [
        (([3939.8298, 5.24, 36.56], [-0.0121572, -0.2008625, 0.0299277, 0.9790867], [1987.241, 126.851, 777.551], [-0.28651, -5.49041, 0.15211]), 1.0),
        (([3955.70, 6.41, 44.07], [-0.0121788, -0.237666, 0.0322475, 0.9707351], [1904.4309, 140.521, 901.4009], [0.07461, -5.48251, 0.43121]), -1.0),
        (([3971.17, 7.50, 52.12], [-0.0114019, -0.2728672, 0.0323176, 0.9614412], [1856.4409, 130.231, 965.601], [0.26591, -5.49151, 0.14821]), -1.0),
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
        ([3656.49, -377.90, 2008.4299], [0.99213, 0.1136337, 0.0501313, -0.0158850], [879.7809, -1666.4409, -47.201], [-0.34641, 0.67061, 5.44791]),
        ([3663.73, -391.54, 2007.8999], [0.989083, 0.1395396, 0.0444128, -0.0164623], [868.7709, -1637.3109, -63.221], [-0.27391, 1.06601, 5.38871]),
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
        ([0.0, -807.37, 32.08], [-0.0032504, 0.0032558, 0.7071027, 0.707096], [0.0, 2055.3909, -509.161], [0.00041, 0.0, 0.0]),
        ([0.0, -790.17, 27.79], [-0.0032504, 0.0032558, 0.7071027, 0.707096], [0.0, 2064.201, -514.6509], [0.00041, 0.0, 0.0]),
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

/// Put the car in a recorded state with no boost, then step `n` ticks with
/// the same input (open loop); the step indices on which boost went up.
fn pad_pickups(r: &Row, c: CarControls, n: usize) -> Vec<usize> {
    let mut arena = Arena::default_standard();
    let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
    let mut st = arena.pin_mut().get_car(id);
    st.pos = Vec3::new(r.0[0], r.0[1], r.0[2]);
    st.rot_mat = rot_from_quat(r.1[0], r.1[1], r.1[2], r.1[3]);
    st.vel = Vec3::new(r.2[0], r.2[1], r.2[2]);
    st.ang_vel = Vec3::new(r.3[0], r.3[1], r.3[2]);
    st.boost = 0.0;
    arena.pin_mut().set_car(id, st).unwrap();
    arena.pin_mut().set_car_controls(id, c).unwrap();
    let mut out = Vec::new();
    let mut boost = 0.0;
    for i in 0..n {
        arena.pin_mut().step(1);
        let b = arena.pin_mut().get_car(id).boost;
        if b > boost + 0.5 {
            out.push(i);
        }
        boost = b;
    }
    out
}

/// Facing +y on the floor, as the boostpad_* tests drive (quaternion as recorded).
const FACING_Y: [f32; 4] = [-0.0033691, 0.0033744, 0.7071015, 0.707096];

/// #47: a small pad is picked up with the car's origin 175.6 uu away in 2D
/// (stock: 144). Driving past (0, -2816) 160 uu to the side (recorded:
/// boostpad_small_dx160 from tick 274; the game picks it up during the
/// second tick, row 276). Stock RocketSim never picks it up.
#[test]
fn small_pad_pickup_radius() {
    if !meshes() {
        return;
    }
    let row: Row = ([160.0, -2894.37, 17.0], FACING_Y, [0.0, 1301.731, 0.371], [-0.00021, 0.0, 0.0]);
    assert_eq!(pad_pickups(&row, CarControls { throttle: 1.0, ..Default::default() }, 30), vec![1]);
}

/// #47: the height limit is |dz| < 96.15 above the pad's z, tested halfway
/// through the tick. Flying over (0, -1024) about 97 uu above it and coming
/// down (recorded: boostpad_height_168 from tick 200; the game picks it up
/// during the second tick, row 202, with the car 157-174 uu past the pad).
/// Stock RocketSim (|dz| < 95, end of the tick) never picks it up.
#[test]
fn pad_pickup_height_mid_tick() {
    if !meshes() {
        return;
    }
    let row: Row = ([0.0, -883.27, 166.87], [0.0, 0.0, std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2], [0.0, 2000.0, -55.871], [0.0, 0.0, 0.0]);
    assert_eq!(pad_pickups(&row, CarControls::default(), 10), vec![1]);
}

/// #47: big pad radius 207.8 at mid-tick: passing (3584, 0) 205 uu to the
/// side picks it up on the game's tick (boostpad_big_dx205 from tick 261,
/// row 263; stock one tick early), 215 uu never (boostpad_big_dx215).
#[test]
fn big_pad_pickup_edge() {
    if !meshes() {
        return;
    }
    let c = CarControls { throttle: 1.0, ..Default::default() };
    let at205: Row = ([3379.0, -44.56, 17.0], FACING_Y, [0.0, 1269.251, 0.371], [-0.00021, 0.0, 0.0]);
    assert_eq!(pad_pickups(&at205, c, 10), vec![1]);
    let at215: Row = ([3369.0, -97.24, 17.0], FACING_Y, [0.0, 1256.681, 0.371], [-0.00021, 0.0, 0.0]);
    assert_eq!(pad_pickups(&at215, c, 40), Vec::<usize>::new());
}

/// #47: a car parked on a pad takes it again when it respawns, through the
/// same cylinder (stock switched to an AABB box for the car on the pad):
/// 4 s for a small pad and 10 s for a big one (recorded: boostpad_small_respawn
/// 480-481 ticks, boostpad_big_respawn 1199-1200; the frame clock moves it a
/// tick). Stock gave 1202 for the big pad. Boost is emptied after
/// each pickup, as the big pad's recording does with `setboost 0`.
#[test]
fn pad_respawn_under_parked_car() {
    if !meshes() {
        return;
    }
    for (pos, respawn) in [([0.0, -2816.0, 17.0], 480), ([3584.0, 0.0, 17.0], 1200)] {
        let mut arena = Arena::default_standard();
        let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
        let mut st = arena.pin_mut().get_car(id);
        st.pos = Vec3::new(pos[0], pos[1], pos[2]);
        st.rot_mat = rot_from_quat(FACING_Y[0], FACING_Y[1], FACING_Y[2], FACING_Y[3]);
        st.boost = 0.0;
        arena.pin_mut().set_car(id, st).unwrap();
        let mut picks = Vec::new();
        for i in 0..respawn + 20 {
            arena.pin_mut().step(1);
            let mut st = arena.pin_mut().get_car(id);
            if st.boost > 0.5 {
                picks.push(i);
                st.boost = 0.0;
                arena.pin_mut().set_car(id, st).unwrap();
            }
        }
        assert_eq!(picks.len(), 2, "{pos:?}: {picks:?}");
        assert_eq!(picks[1] - picks[0], respawn, "{pos:?}: {picks:?}");
    }
}

/// A recorded ball row: pos, vel, angvel.
type BallRow = ([f32; 3], [f32; 3], [f32; 3]);

/// Car and ball put in a recorded state, the car touching only the ball with
/// the given wheels (RocketSim order: FR FL BR BL), then one tick. Returns
/// the car and ball after it and the tick it ran on.
fn step_on_ball(car: &Row, ball: &BallRow, wheels: [bool; 4], c: CarControls) -> (rocketsim_rs::sim::CarState, BallState, u64) {
    let mut arena = Arena::default_standard();
    let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
    let mut b = arena.pin_mut().get_ball();
    b.pos = Vec3::new(ball.0[0], ball.0[1], ball.0[2]);
    b.vel = Vec3::new(ball.1[0], ball.1[1], ball.1[2]);
    b.ang_vel = Vec3::new(ball.2[0], ball.2[1], ball.2[2]);
    // The wheel rays run before Bullet's step, against the broadphase bounds
    // of the last step: one step at this state first moves the ball's there.
    arena.pin_mut().set_ball(b);
    step_from_row(&mut arena, id, car, c);
    arena.pin_mut().set_ball(b);
    // Last tick's contact (#8's gates): these wheels, none on the world.
    // The warm-up tick's wheels and touch are forgotten, so the wheels join
    // the ball on the real tick (#58).
    let mut st = arena.pin_mut().get_car(id);
    st.wheels_with_contact = wheels;
    st.is_on_ground = wheels.iter().filter(|w| **w).count() >= 3;
    st.wheels_have_world_contact = false;
    st.wheels_on_ball = [false; 4];
    st.ball_hit_info.is_valid = false;
    st.ball_hit_info.tick_count_when_extra_impulse_applied = u64::MAX;
    arena.pin_mut().set_car(id, st).unwrap();
    let tick = arena.get_tick_count();
    step_from_row(&mut arena, id, car, c);
    (arena.pin_mut().get_car(id), arena.pin_mut().get_ball(), tick)
}

/// #50 and #55: upside-down car falling with the ball on its wheels
/// (push_drop_wheels_100, run 20261210-174512, rows 30 -> 31 with the back
/// pair, 60 -> 61 with all four). Every wheel on the ball gives it 1.667 uu/s
/// along the contact normal, through its centre (no spin); stock RocketSim's
/// ball just fell (3.16 and 5.53 uu/s off). The touch goes into
/// ball_hit_info without an extra hit impulse.
#[test]
fn wheels_push_the_ball() {
    if !meshes() {
        return;
    }
    let back: (Row, BallRow, [f32; 3]) = (
        ([0.0, -0.63, 979.2], [0.7071013, 0.707108, -0.001729, 0.0017344], [0.0, -13.901, -158.061], [-0.10701, 0.0, 0.0]),
        ([0.0, -8.32, 1086.03], [0.0, 9.171, -230.891], [0.0, 0.0, 0.0]),
        [0.0, 10.111, -233.241],
    );
    let all: (Row, BallRow, [f32; 3]) = (
        ([0.0, -8.3, 920.41], [0.7067561, 0.7067667, -0.0220945, 0.0220999], [0.0, -39.051, -302.891], [-0.19031, 0.0, 0.0]),
        ([0.0, -2.39, 1019.72], [0.0, 30.271, -284.561], [0.0, 0.0, 0.0]),
        [0.0, 29.941, -284.381],
    );
    for ((car, ball, want), wheels) in [(back, [false, false, true, true]), (all, [true; 4])] {
        let (c, b, tick) = step_on_ball(&car, &ball, wheels, CarControls::default());
        assert_eq!(c.wheels_on_ball, wheels);
        let err = dist(b.vel, want);
        assert!(err < 0.05, "ball vel {:?}, game {want:?} ({err} uu/s off)", b.vel);
        assert!(dist(b.ang_vel, [0.0; 3]) < 1e-4, "ball spin {:?}", b.ang_vel);
        let h = c.ball_hit_info;
        assert!(h.is_valid && h.tick_count_when_hit == tick, "{h:?}");
        assert!(dist(h.extra_hit_vel, [0.0; 3]) == 0.0 && h.tick_count_when_extra_impulse_applied != tick, "{h:?}");
    }
}

/// #63: the game's per-tick rounding. A ball in free flight has the recorded
/// velocity to the last digit: damp, gravity, cut to 0.01, add 0.001.
#[test]
fn state_is_rounded_every_tick() {
    if !meshes() {
        return;
    }
    let mut arena = Arena::default_standard();
    let mut b = arena.pin_mut().get_ball();
    b.pos = Vec3::new(0.0, 0.0, 1000.0);
    b.vel = Vec3::new(944.741, -1626.651, 304.641);
    arena.pin_mut().set_ball(b);
    let mut v = [944.741f64, -1626.651, 304.641];
    for _ in 0..60 {
        arena.pin_mut().step(1);
        for (i, x) in v.iter_mut().enumerate() {
            let y = *x * 0.97f64.powf(1.0 / 120.0) - if i == 2 { 650.0 / 120.0 } else { 0.0 };
            *x = y.signum() * ((y.abs() * 100.0).floor() / 100.0 + 0.001);
        }
        let now = arena.pin_mut().get_ball();
        let err = dist(now.vel, v.map(|x| x as f32));
        assert!(err < 0.02, "{:?}, want {v:?}", now.vel);
        let cents = now.pos.x * 100.0;
        assert!((cents - cents.round()).abs() < 0.02, "x {} isn't on 0.01 uu", now.pos.x);
    }
}

/// #62: a wheel ray doesn't see a surface closer than 17.0796 uu to the
/// hardpoint, ball or world, front or back (`raymin_*`, runs 20261224-193203,
/// -193254 and -193330: none at 17.078, all at 17.080).
#[test]
fn wheel_ray_minimum_distance() {
    if !meshes() {
        return;
    }
    let up = [0.0, 0.0, 0.0, 1.0];
    for (x, y, len) in [(51.25f32, 25.9f32, 51.255), (-33.75, 29.5, 52.055)] {
        for (d, seen) in [(4.0f32, false), (17.06, false), (17.1, true)] {
            let car: Row = ([0.0, 0.0, 1000.0], up, [0.0; 3], [0.0; 3]);
            let ball: BallRow = ([x, y, 1000.0 + 20.755 - d - 91.25], [0.0; 3], [0.0; 3]);
            let (c, ..) = step_on_ball(&car, &ball, [false; 4], CarControls::default());
            // The pair's other wheel is 16-22 uu further from the ball.
            let other = d + 91.25 - (91.25f32.powi(2) - (2.0 * y).powi(2)).sqrt();
            let want = usize::from(seen) + usize::from((17.08..len).contains(&other));
            let on = c.wheels_on_ball.iter().filter(|w| **w).count();
            assert_eq!(on, want, "ball {d} uu from the wheel at x {x}: {:?}", c.wheels_on_ball);
        }
    }
    for (d, want) in [(14.0, 0), (17.06, 0), (17.1, 4)] {
        let mut arena = Arena::default_standard();
        let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
        step_from_row(&mut arena, id, &([0.0, 0.0, d - 20.755], up, [0.0; 3], [0.0; 3]), CarControls::default());
        let on = arena.pin_mut().get_car(id).wheels_with_contact.iter().filter(|w| **w).count();
        assert_eq!(on, want, "floor {d} uu from the hardpoints");
    }
}

/// #62: a hard touch with a front wheel 13.3 uu from the ball (rp_pulsar_7029,
/// run 20261224-191930, rows 3 -> 4). Counting that wheel put the ball 74 uu/s
/// off.
#[test]
fn wheel_deep_in_the_ball_is_not_in_contact() {
    if !meshes() {
        return;
    }
    let car: Row = (
        [-3286.89, -3373.57, 496.23],
        [-0.1627374, 0.9766629, -0.1386927, -0.0202656],
        [-359.931, 868.5309, 431.171],
        [4.07111, -2.17911, -0.50751],
    );
    let ball: BallRow = ([-3321.29, -3405.38, 590.84], [-1889.971, -1743.381, -891.381], [-3.33601, 2.13391, -4.50741]);
    let (c, b, _) = step_on_ball(&car, &ball, [true, true, false, false], CarControls::default());
    assert_eq!(c.wheels_on_ball.iter().filter(|w| **w).count(), 1, "{:?}", c.wheels_on_ball);
    let err = dist(b.vel, [-2021.5509, -1696.771, 797.371]);
    assert!(err < 0.5, "ball vel {:?} ({err} uu/s off)", b.vel);
}

/// #51: upright car with the ball passing under its back wheels at 1000 uu/s
/// (push_pass_upright, rows 23 -> 24). The brake and side friction act as on
/// a static surface; stock RocketSim took them relative to the moving ball.
#[test]
#[allow(clippy::approx_constant)] // recorded quaternions
fn wheel_friction_treats_the_ball_as_static() {
    if !meshes() {
        return;
    }
    let car: Row = ([0.0, -0.2, 987.68], [-0.0012974, 0.0013028, 0.7071068, 0.7071044], [0.0, -15.851, -110.891], [-0.31191, 0.0, 0.0]);
    let ball: BallRow = ([0.0, -63.97, 887.47], [0.0, 990.921, -129.631], [0.0; 3]);
    let (c, b, _) = step_on_ball(&car, &ball, [false, false, true, true], CarControls::default());
    let err = dist(c.vel, [0.0, -18.281, -101.801]);
    assert!(err < 0.3, "car vel {:?} ({err} uu/s off)", c.vel);
    assert!(dist(b.vel, [0.0, 989.571, -137.971]) < 0.05, "ball vel {:?}", b.vel);
}

/// #52, #53, #54: throttle with the back wheels on the ball, upside down
/// (push_pass_throttle, rows 37 -> 38): the engine force takes the
/// non-sticky scale (0.1 for a contact facing down), and there's no
/// auto-roll and no air throttle.
#[test]
#[allow(clippy::approx_constant)] // recorded quaternions
fn throttle_on_the_ball() {
    if !meshes() {
        return;
    }
    let car: Row = ([0.0, 3.05, 968.27], [0.7071068, 0.7071068, -0.0000405, 0.0000459], [0.0, 19.091, -199.891], [-0.00691, 0.0, 0.0]);
    let ball: BallRow = ([0.0, -75.55, 1068.49], [0.0, 291.631, -191.601], [0.0; 3]);
    let (c, _, _) = step_on_ball(&car, &ball, [false, false, true, true], CarControls { throttle: 1.0, ..Default::default() });
    let err = dist(c.vel, [0.0, 19.231, -205.221]);
    assert!(err < 0.05, "car vel {:?} ({err} uu/s off)", c.vel);
    assert!(dist(c.ang_vel, [-0.00901, 0.0, 0.0]) < 0.005, "car ang vel {:?}", c.ang_vel);
}

/// #57: the car leans on a resting ball with throttle 0.5, front pair on the
/// ball and back pair on the floor (autoroll_ball_lean_05, run
/// 20261210-191313, rows 2 -> 3). The auto-roll and the sticky force take
/// their normal from the floor wheels only; with every touching wheel (#53)
/// RocketSim was 4.3 uu/s and 0.56 rad/s off.
#[test]
fn auto_roll_and_sticky_normal_from_world_wheels() {
    if !meshes() {
        return;
    }
    let car: Row = (
        [0.0, -2129.97, 39.2],
        [0.3589576, -0.3605707, 0.6094721, 0.6080148],
        [-0.021, 3.161, 47.911],
        [-0.73111, 0.16791, 0.30661],
    );
    let ball: BallRow = ([0.0, -1999.94, 93.0], [0.0, 4.391, 0.0], [-0.04821, 0.0, 0.0]);
    let c = CarControls { throttle: 0.5, ..Default::default() };
    let mut arena = Arena::default_standard();
    let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
    let mut b = arena.pin_mut().get_ball();
    b.pos = Vec3::new(ball.0[0], ball.0[1], ball.0[2]);
    b.vel = Vec3::new(ball.1[0], ball.1[1], ball.1[2]);
    b.ang_vel = Vec3::new(ball.2[0], ball.2[1], ball.2[2]);
    arena.pin_mut().set_ball(b);
    step_from_row(&mut arena, id, &car, c);
    arena.pin_mut().set_ball(b);
    // Last tick: all four wheels down, the back pair on the floor.
    let mut st = arena.pin_mut().get_car(id);
    st.wheels_with_contact = [true; 4];
    st.is_on_ground = true;
    st.wheels_have_world_contact = true;
    arena.pin_mut().set_car(id, st).unwrap();
    step_from_row(&mut arena, id, &car, c);
    let s = arena.pin_mut().get_car(id);
    assert_eq!(s.wheels_on_ball, [true, true, false, false]);
    let dv = dist(s.vel, [0.381, 6.351, 39.271]);
    let dav = dist(s.ang_vel, [-1.16291, 0.32921, 0.61031]);
    assert!(dv < 0.1, "car vel {:?} ({dv} uu/s off)", s.vel);
    assert!(dav < 0.01, "car ang vel {:?} ({dav} rad/s off)", s.ang_vel);
}

/// #58: a wheel on the ball is a touch only on a tick a new wheel joins, and
/// only 18+ ticks after the car's last touch (touchcad_*, runs
/// 20261210-191313 and -192210: 17 ticks never fired, 18 in 5 of 6 cases,
/// 19+ always). The upside-down car of `wheels_push_the_ball` with all four
/// wheels on the ball; before the tick, `before` were on it and the last
/// touch was `ago` ticks back.
#[test]
fn wheel_touch_cadence() {
    if !meshes() {
        return;
    }
    let car: Row = ([0.0, -8.3, 920.41], [0.7067561, 0.7067667, -0.0220945, 0.0220999], [0.0, -39.051, -302.891], [-0.19031, 0.0, 0.0]);
    let ball: BallRow = ([0.0, -2.39, 1019.72], [0.0, 30.271, -284.561], [0.0; 3]);
    let touch = |before: [bool; 4], ago: Option<u64>| {
        let mut arena = Arena::default_standard();
        let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
        arena.pin_mut().step(40);
        let mut b = arena.pin_mut().get_ball();
        b.pos = Vec3::new(ball.0[0], ball.0[1], ball.0[2]);
        b.vel = Vec3::new(ball.1[0], ball.1[1], ball.1[2]);
        b.ang_vel = Vec3::new(ball.2[0], ball.2[1], ball.2[2]);
        arena.pin_mut().set_ball(b);
        step_from_row(&mut arena, id, &car, CarControls::default());
        arena.pin_mut().set_ball(b);
        let tick = arena.get_tick_count();
        let mut st = arena.pin_mut().get_car(id);
        st.wheels_with_contact = [true; 4];
        st.wheels_have_world_contact = false;
        st.wheels_on_ball = before;
        st.ball_hit_info.is_valid = ago.is_some();
        st.ball_hit_info.tick_count_when_hit = tick - ago.unwrap_or(0);
        arena.pin_mut().set_car(id, st).unwrap();
        step_from_row(&mut arena, id, &car, CarControls::default());
        let s = arena.pin_mut().get_car(id);
        assert_eq!(s.wheels_on_ball, [true; 4]);
        s.ball_hit_info.is_valid && s.ball_hit_info.tick_count_when_hit == tick
    };
    let back = [false, false, true, true];
    assert!(touch([false; 4], None), "first contact");
    assert!(touch(back, Some(18)), "front pair joins 18 ticks after the touch");
    assert!(touch(back, Some(40)));
    assert!(!touch(back, Some(17)), "join 17 ticks after the touch");
    assert!(!touch(back, Some(1)));
    assert!(!touch([true; 4], Some(40)), "continuous contact never re-fires");
}

/// The car's pitch rate (about its right axis), rad/s.
fn pitch_rate(arena: &mut rocketsim_rs::cxx::UniquePtr<Arena>, id: u32) -> f32 {
    let c = arena.pin_mut().get_car(id);
    let (av, r) = (c.ang_vel, c.rot_mat.right);
    av.x * r.x + av.y * r.y + av.z * r.z
}

/// #44: a flip cancel only acts from the 5th tick after the dodge press.
/// Forward dodge, stick pulled back from the tick after the press (recorded:
/// flipcancel_front_1, run 20261210-172410): the pitch rate still grows 1.82
/// and 1.78 rad/s on the next two ticks and reaches the 5.5 cap; the first
/// cancelled tick, 5 after the press, only damps it (5.5 -> 5.368).
/// RocketSim cancelled from the first tick after the press.
#[test]
fn flip_cancel_waits_five_ticks() {
    if !meshes() {
        return;
    }
    let mut arena = Arena::default_standard();
    let id = airborne(&mut arena);
    arena.pin_mut().set_car_controls(id, CarControls { jump: true, pitch: -1.0, ..Default::default() }).unwrap();
    arena.pin_mut().step(1);
    let mut rates = vec![pitch_rate(&mut arena, id)];
    arena.pin_mut().set_car_controls(id, CarControls { pitch: 1.0, ..Default::default() }).unwrap();
    for _ in 0..5 {
        arena.pin_mut().step(1);
        rates.push(pitch_rate(&mut arena, id));
    }
    // Game: 1.899 3.720 5.497 5.500 5.500 5.368 (from 0.033 before the press).
    for (got, want) in rates.iter().zip([1.87, 3.69, 5.47, 5.5, 5.5, 5.368]) {
        assert!((got - want).abs() < 0.05, "{rates:?}");
    }
}

/// A car settled on the floor at (0, -3000), facing +y; the ball parked away.
fn on_floor(arena: &mut rocketsim_rs::cxx::UniquePtr<Arena>) -> u32 {
    let id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
    let mut st = arena.pin_mut().get_car(id);
    st.pos = Vec3::new(0.0, -3000.0, 17.0);
    st.rot_mat = RotMat { forward: Vec3::new(0.0, 1.0, 0.0), right: Vec3::new(-1.0, 0.0, 0.0), up: Vec3::new(0.0, 0.0, 1.0) };
    arena.pin_mut().set_car(id, st).unwrap();
    arena.pin_mut().set_ball(BallState { pos: Vec3::new(3000.0, 3000.0, 93.15), ..Default::default() });
    arena.pin_mut().step(120);
    id
}

/// #45: a full jump (held 24 ticks) still dodges 174 ticks after its press,
/// not 175 (recorded: flipwindow_hold_174 / _175, run 20261210-172410); a
/// one-tick jump 153 after, not 154 (flipwindow_ceiltap_153 / _154). RocketSim
/// stopped one tick earlier (173 and 152).
#[test]
fn flip_window_edge() {
    if !meshes() {
        return;
    }
    let dodges = |held: u32, after: u32| {
        let mut arena = Arena::default_standard();
        let id = on_floor(&mut arena);
        if held == 1 {
            // A long fall: on the ceiling, upside down (as flipwindow_ceiltap_*).
            let mut st = arena.pin_mut().get_car(id);
            st.pos = Vec3::new(0.0, 0.0, 2026.0);
            st.rot_mat = RotMat { forward: Vec3::new(0.0, 1.0, 0.0), right: Vec3::new(1.0, 0.0, 0.0), up: Vec3::new(0.0, 0.0, -1.0) };
            st.vel = Vec3::new(0.0, 500.0, 0.0);
            arena.pin_mut().set_car(id, st).unwrap();
            arena.pin_mut().set_car_controls(id, CarControls { throttle: 1.0, ..Default::default() }).unwrap();
            arena.pin_mut().step(4);
            assert!(arena.pin_mut().get_car(id).is_on_ground);
        }
        arena.pin_mut().set_car_controls(id, CarControls { jump: true, ..Default::default() }).unwrap();
        arena.pin_mut().step(held);
        arena.pin_mut().set_car_controls(id, CarControls::default()).unwrap();
        arena.pin_mut().step(after - held);
        assert!(!arena.pin_mut().get_car(id).is_on_ground);
        arena.pin_mut().set_car_controls(id, CarControls { jump: true, pitch: -1.0, ..Default::default() }).unwrap();
        arena.pin_mut().step(1);
        arena.pin_mut().get_car(id).has_flipped
    };
    assert!(dodges(24, 174));
    assert!(!dodges(24, 175));
    assert!(dodges(1, 153));
    assert!(!dodges(1, 154));
}

/// #46: a jump press is decided on last tick's wheel contact, and a jump is
/// only cleared by landing. Jump off the side wall (nose up, 2 ticks), then
/// press jump with the stick forward `wait` ticks later (recorded:
/// walldodge_noseup_direct, wait 4, the wheels still on the wall; walldash_up_x3,
/// wait 6, the wheels off the wall this tick but not last tick). The game
/// does nothing on either press; RocketSim jumped again (wait 4: vx -591
/// instead of -287) or dodged (wait 6).
#[test]
fn no_jump_or_dodge_just_after_wall_jump() {
    if !meshes() {
        return;
    }
    let press_after = |wait: u32| {
        let mut arena = Arena::default_standard();
        let id = on_floor(&mut arena);
        let mut st = arena.pin_mut().get_car(id);
        st.pos = Vec3::new(4079.0, 0.0, 600.0);
        st.rot_mat = RotMat { forward: Vec3::new(0.0, 0.0, 1.0), right: Vec3::new(0.0, 1.0, 0.0), up: Vec3::new(-1.0, 0.0, 0.0) };
        st.vel = Vec3::new(0.0, 0.0, 500.0);
        st.ang_vel = Vec3::new(0.0, 0.0, 0.0);
        arena.pin_mut().set_car(id, st).unwrap();
        let throttle = CarControls { throttle: 1.0, ..Default::default() };
        arena.pin_mut().set_car_controls(id, throttle).unwrap();
        arena.pin_mut().step(10);
        assert!(arena.pin_mut().get_car(id).is_on_ground);
        arena.pin_mut().set_car_controls(id, CarControls { jump: true, ..throttle }).unwrap();
        arena.pin_mut().step(2);
        arena.pin_mut().set_car_controls(id, throttle).unwrap();
        arena.pin_mut().step(wait - 2);
        let before = arena.pin_mut().get_car(id);
        arena.pin_mut().set_car_controls(id, CarControls { jump: true, pitch: -1.0, ..throttle }).unwrap();
        arena.pin_mut().step(1);
        (before, arena.pin_mut().get_car(id))
    };
    let (before, after) = press_after(4);
    assert!(before.is_on_ground && after.wheels_with_contact.iter().all(|w| *w));
    assert!(!after.has_flipped && !after.has_double_jumped);
    assert!((after.vel.x + 295.0).abs() < 15.0, "{:?}", after.vel); // game -295.35
    let (before, after) = press_after(6);
    assert!(before.is_on_ground && !after.is_on_ground);
    assert!(!after.has_flipped && !after.has_double_jumped);
    assert!((after.vel.x + 279.0).abs() < 15.0, "{:?}", after.vel); // game -279.6 -> -271.5
}

/// #59: the ball's averaged world-contact normal is normalized. A ball flying
/// at the left goal post's front corner touches the post's face and its
/// 45-degree chamfer; the mean of those normals is shorter than 1 and stock
/// RocketSim's friction then pushed the ball along the slide and spun it the
/// wrong way. Recorded rows (run 20261210-191529): `frame_post_p15_1500` tick
/// 92 -> 93 and `frame_post_p0_2500` 88 -> 89, game velocity and spin after
/// the bounce. Stock RocketSim gave (-492.0, -799.1, -109.2), spin z +1.4
/// (game -2.18) for the first, 142 uu/s off; the second was 87 uu/s off.
#[test]
fn ball_frame_contact_normal_is_unit() {
    if !meshes() {
        return;
    }
    let cases = [
        ([907.75, 5035.92, 298.84], [0.0, 1488.221, -85.761], [-359.271, -824.311, -64.971], [0.70011, -0.13341, -2.17821]),
        ([892.75, 5039.80, 299.05], [0.0, 2483.401, -72.011], [-1231.591, -928.221, -55.161], [0.40851, -0.18651, -5.98311]),
    ];
    for (pos, vel, game_v, game_w) in cases {
        let mut arena = Arena::default_standard();
        let ball = BallState {
            pos: Vec3::new(pos[0], pos[1], pos[2]),
            vel: Vec3::new(vel[0], vel[1], vel[2]),
            ..Default::default()
        };
        arena.pin_mut().set_ball(ball);
        arena.pin_mut().step(1);
        let b = arena.pin_mut().get_ball();
        assert!(dist(b.vel, game_v) < 0.5, "vel {:?}, game {game_v:?}", b.vel);
        assert!(dist(b.ang_vel, game_w) < 0.01, "spin {:?}, game {game_w:?}", b.ang_vel);
    }
}

/// #61: a ball hitting the crossbar's chamfer keeps one contact per point
/// (stock Bullet's manifold merge) and a vertex contact takes the later of
/// its two edges. At the seam between the goal's two mesh halves (x = 0)
/// the game's normal is the front face and the chamfer 1:1 (22.5 degrees);
/// at x = 500 it is the chamfer alone, the same as at x = 0. Game values
/// from frame_bar_m30_1500 tick 93, post_bar_2000 tick 221 and
/// frame_bar_x500_m60_2500 tick 89 (run 20261210-191529 / -174647).
#[test]
fn ball_crossbar_contacts_merge_per_point() {
    if !meshes() {
        return;
    }
    let cases = [
        ([0.0, 5035.92, 611.61], [0.0, 1488.221, -85.761], [0.0, -565.131, -739.391]),
        ([0.0, 5030.17, 646.26], [0.0, 1980.621, -89.021], [0.0, -764.231, -969.831]),
        ([500.0, 5060.49, 581.17], [0.0, 2482.771, -77.401], [-0.011, 194.611, -1637.471]),
    ];
    for (pos, vel, game_v) in cases {
        let mut arena = Arena::default_standard();
        let ball = BallState {
            pos: Vec3::new(pos[0], pos[1], pos[2]),
            vel: Vec3::new(vel[0], vel[1], vel[2]),
            ..Default::default()
        };
        arena.pin_mut().set_ball(ball);
        arena.pin_mut().step(1);
        let b = arena.pin_mut().get_ball();
        assert!(dist(b.vel, game_v) < 0.5, "pos {pos:?}: vel {:?}, game {game_v:?}", b.vel);
    }
}
