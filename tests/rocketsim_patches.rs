//! Checks for the patches in vendor/PATCHES.md. They need the user's collision
//! meshes (never committed, brief §5), so they skip when those are missing.

use rocketsim_rs::{
    math::{RotMat, Vec3},
    sim::{Arena, CarConfig, CarControls, Team},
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
