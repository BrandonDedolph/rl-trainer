//! M0 environment check: prove the C++ toolchain builds RocketSim, load the
//! user's collision meshes, and step a headless arena.
//!
//! Run from the repo root: `cargo run --release --bin m0_check`

use std::path::Path;
use std::time::Instant;

use rocketsim_rs::sim::{Arena, CarConfig, CarControls, Team};

const MESH_DIR: &str = "collision_meshes";

fn main() {
    let soccar = Path::new(MESH_DIR).join("soccar");
    let mesh_count = std::fs::read_dir(&soccar)
        .map(|it| it.filter_map(Result::ok).count())
        .unwrap_or(0);
    if mesh_count == 0 {
        eprintln!(
            "warning: no collision meshes in ./{}; the arena will have no walls/floor mesh",
            soccar.display()
        );
    } else {
        println!("found {mesh_count} mesh files in ./{}", soccar.display());
    }

    rocketsim_rs::init(Some(MESH_DIR), false);

    let mut arena = Arena::default_standard();
    let car_id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
    arena.pin_mut().reset_to_random_kickoff(Some(0));

    let start = arena.pin_mut().get_car(car_id);
    println!("kickoff pos: {:?}", start.pos);

    // Two seconds of full throttle + boost at 120 ticks/s.
    arena
        .pin_mut()
        .set_car_controls(
            car_id,
            CarControls { throttle: 1.0, boost: true, ..Default::default() },
        )
        .unwrap();

    let t0 = Instant::now();
    arena.pin_mut().step(240);
    let elapsed = t0.elapsed();

    let car = arena.pin_mut().get_car(car_id);
    let ball = arena.pin_mut().get_ball();
    println!("after 240 ticks: car pos {:?}, vel {:?}, on_ground {}", car.pos, car.vel, car.is_on_ground);
    println!("ball pos {:?}", ball.pos);
    println!("stepped 240 ticks in {elapsed:?}");
}
