# Patches to vendored code

`vendor/rocketsim_rs` is rocketsim-rs 0.37.0 from crates.io (MIT, includes
RocketSim and Bullet), wired in through `[patch.crates-io]` in the root
`Cargo.toml`. Every change is marked `RLCAL PATCH (#n)` in the source and
listed here with the evidence behind it (brief §12). To see a patch, diff
against the pristine crate:

    diff -ru ~/.cargo/registry/src/*/rocketsim_rs-0.37.0 vendor/rocketsim_rs

To re-measure, record in game with RLCal (see `calibration/`), then:

    cargo run --release --bin physcmp -- <run dir>

## #1 Wheel forces use this tick's input, not the previous tick's

**Files:** `RocketSim/src/Sim/Car/Car.cpp`, `Car.h`

**Change:** `Car::_PreTickUpdate` called `btVehicleRL::updateVehicleFirst`,
which builds the wheel transforms (and with them the steer angle) and computes
the friction impulses, *before* `_UpdateWheels` set this tick's steer angle,
engine force, brake and friction factors. So every ground force reacted to
input one tick late. Now:

- the handbrake ramp and steer angle are set first (`_UpdateHandbrakeAndSteer`,
  moved out of `_UpdateWheels` unchanged);
- after `_UpdateWheels`, `calcFrictionImpulses` runs again with the current
  engine force, brake and friction factors.

**Evidence** (RLCal per-physics-tick recordings, run 20261209-203713, 32
tests: 26 drift tests, plus slalom, circles, accel/boost/brake and powerslide;
Octane; state read in `Car_TA.SetVehicleInput`):

- In game, the tick a steer reversal is given, `VehicleSim.OutputSteer` and the
  wheels' `Steer2` flip on that tick and the car's velocity responds on that
  tick. Stock RocketSim kept turning the old way for one tick: a one-step
  velocity error of 23.7 uu/s at each reversal (slalom tick 381) where
  every other tick was within 0.05.
- From standstill, the first throttle tick gives +13.33 uu/s in game
  (1600 uu/s² / 120). Stock RocketSim gave +1.77 because last tick's
  full coasting brake was still applied.
- Feeding stock RocketSim steer one tick early removed the reversal spikes;
  shifting steer, throttle and handbrake halved the remaining error. Input
  shifting can't fix boost (it forces wheel throttle inside the same stale
  block while its thrust is on time), hence the patch.

| all 32 tests | stock | patched |
|---|---|---|
| one-step velocity error, rms of segment rms | 1.22 uu/s | 0.11 uu/s |
| open-loop position error, rms of segment rms | 15.2 uu | 4.7 uu |
| open-loop heading error, rms of segment rms | 1.42° | 0.55° |

After the patch, drift, driving and handbrake ticks are within 0.01–0.02 uu/s
per tick, the size of the game's own state rounding. What's left: the first tick
after the recorder teleports the car (~1 uu/s; suspension not settled in
RocketSim) and driving onto the curved ramp at the field's edge (~1 uu/s,
vertical), which needs its own tests.

## #2 Expose the ground normal (`CarState::ground_normal`)

**Files:** `RocketSim/src/Sim/Car/Car.h`, `Car.cpp`; bindings `src/sim/car_state.rs`,
`ext.rs`, `glam_ext.rs`, `flat_ext.rs`, `serde_utils.rs` (the field is appended
to the end of `CarState` on both sides; `Vec` is 16-byte aligned on both).

**Change:** output only. Each tick, the average contact normal of the wheels
touching the world, or world up when none are. Not serialized; setting it
does nothing. Physics output is byte-identical with and without it (physcmp
over run 20261209-203713).

**Why:** Rocket League's car camera follows Vehicle_TA.GetGroundNormal, not
the car's up axis (the car body pitches on its suspension; the ground
doesn't). Recorded in game: exactly (0, 0, 1) on the floor, (-0.707, 0,
-0.707) on the 45° wall-to-ceiling curve, (-1, 0, 0) on the side wall, and
(0, 0, 1) in the air. Feeding the camera model the car's up axis instead
cost 1.6 uu mean, 4.8 uu max over the camera validation recordings
(run 20261209-195440); with the recorded normal it is 0.08 uu.

`tests/rocketsim_patches.rs` checks floor, wall and air normals, a
Rust-to-C++ round trip of other CarState fields (layout), and patch #1's
first-tick throttle.
