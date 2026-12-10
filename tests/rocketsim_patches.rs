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
    arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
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
