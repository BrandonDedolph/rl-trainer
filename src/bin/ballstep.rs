//! One RocketSim tick of a lone ball from given states: for checking
//! ball-world bounces (goal frame, ramps) against recorded ticks.
//!
//! Reads lines `x y z vx vy vz wx wy wz` (uu, uu/s, rad/s) on stdin and
//! prints the ball's velocity and angular velocity after one tick, one line
//! per input line. The car is parked far from the ball (a soccar arena
//! needs no car, but RocketSim's arena keeps one at the origin otherwise).
//!
//! Run from the repo root (it loads ./collision_meshes):
//! `echo "0 5036 642 0 1488 -86 0 0 0" | cargo run --release --bin ballstep`

use std::io::BufRead;

use rocketsim_rs::{math::Vec3, sim::Arena};

fn main() {
    // RL_MESH_DIR: another mesh folder (e.g. one written from the game's own
    // collision meshes) instead of ./collision_meshes.
    let dir = std::env::var("RL_MESH_DIR").unwrap_or_else(|_| "collision_meshes".to_owned());
    rocketsim_rs::init(Some(&dir), true);
    let mut arena = Arena::default_standard();
    for line in std::io::stdin().lock().lines() {
        let line = line.expect("stdin");
        let v: Vec<f32> = line.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        if v.len() < 9 {
            continue;
        }
        // A fresh arena per state, so no contact persists from the last one
        // (BALLSTEP_KEEP=1: keep the arena, as physcmp's one-step does).
        if std::env::var_os("BALLSTEP_KEEP").is_none() {
            arena = Arena::default_standard();
        }
        let mut b = arena.pin_mut().get_ball();
        b.pos = Vec3::new(v[0], v[1], v[2]);
        b.vel = Vec3::new(v[3], v[4], v[5]);
        b.ang_vel = Vec3::new(v[6], v[7], v[8]);
        arena.pin_mut().set_ball(b);
        eprintln!("STATE");
        arena.pin_mut().step(1);
        let b = arena.pin_mut().get_ball();
        println!(
            "{:.3} {:.3} {:.3} {:.4} {:.4} {:.4}",
            b.vel.x, b.vel.y, b.vel.z, b.ang_vel.x, b.ang_vel.y, b.ang_vel.z
        );
    }
    drop(arena);
}
