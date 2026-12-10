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
    let mut st = arena.pin_mut().get_car(id);
    st.pos = Vec3::new(0.0, 0.0, 17.0);
    arena.pin_mut().set_car(id, st).unwrap();
    arena.pin_mut().step(120); // settle at rest
    arena.pin_mut().set_car_controls(id, CarControls { throttle: 1.0, ..Default::default() }).unwrap();
    arena.pin_mut().step(1);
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
