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

## #3 Dodge timing: torque on the press tick, Z damping from tick 18

**Files:** `RocketSim/src/Sim/Car/Car.cpp`, `Car.h` (`_UpdateFlipTime`).

**Change:** in `_PreTickUpdate`, `_UpdateJump`/`_UpdateAutoFlip`/
`_UpdateDoubleJumpOrFlip` run before `_UpdateAirTorque`, so a dodge started this
tick gets its torque this tick. The end of `_UpdateDoubleJumpOrFlip` (flip time
and the 0.65×-per-tick Z damping) moves to `_UpdateFlipTime`, after the air
torque, and checks the flip time *before* adding this tick.

**Why:** recorded per physics tick (run 20261209-204625, `dodgedz_50_fwd_75`,
press at tick 112): the game's angular velocity is already −1.88 rad/s on the
next row, where stock RocketSim has 0 (its air torque ran before the dodge
started; error 1.76 rad/s on every dodge's first tick). The game's Z damping
first acts 18 ticks after the press; stock's after 17 (74 uu/s one-tick error).
The torque still ends on the game's tick (`flip_front`: the spin starts to
decay at tick 411, −5.368 rad/s, in both).

## #4 Airborne boost replaces air throttle

**Files:** `RocketSim/src/Sim/Car/Car.cpp` (`_UpdateAirTorque`).

**Change:** the 200/3 uu/s² air throttle force is skipped on ticks the car is
boosting (same decision `_UpdateBoost` makes later in the tick).

**Why:** `half_flip` boosts with throttle held in the air: the game accelerates
8.82 uu/s per tick (3175/3 uu/s², BOOST_ACCEL_AIR alone); stock RocketSim
adds the throttle too (9.38; 0.56 uu/s error every tick, 0.01 after).
`aerial_boost` (boost, no throttle) already matched.

## #5 Air control stays on during a dodge

**Files:** `RocketSim/src/Sim/Car/Car.cpp` (`_UpdateAirTorque`).

**Change:** while flipping, yaw and roll air-control torque and all air damping
still apply (pitch torque stays locked by the existing pitchTorqueScale = 0).
Stock RocketSim turned air control off entirely during a non-cancelled dodge.

**Why:** `flip_diag_front_left` holds yaw −1 through the dodge: the game's yaw
rate grows 0.076 rad/s per tick (= yaw torque 95 × CAR_TORQUE_SCALE / 120)
until the 5.5 rad/s cap; stock's doesn't. With yaw 0.5 (`dodgedz_30_diag_50`)
the error is half that. Pitch damping during the dodge is real too: with it,
`flip_front`'s first ticks match exactly (−3.688 rad/s); variants without
damping, or with yaw damping only, were worse (0.0244 vs 0.0239 rad/s rms).
Over the 132 flip/dodge tests: angular one-step error 0.0414 → 0.0239 rad/s
rms; diagonal flips' final position error 76–120 → 6–24 uu.

### #3–#5 together, whole suite (207 tests, run 20261209-204625)

| | after #1–#2 | after #3–#5 |
|---|---|---|
| one-step velocity error, rms of segment rms | 3.56 uu/s | 1.42 uu/s |
| one-step angular velocity error | 0.262 rad/s | 0.021 rad/s |
| final position error, median per test | 2.4 uu | 1.6 uu |

Open-loop errors that remain are dominated by wall contact (wall_side_perp_*,
sweep_wall_*, ground_parallel_into_wall: 190–390 uu) and the half flip's
landing; the ground jump's first three ticks differ by ±4 uu/s (suspension
release) and are next.

`tests/rocketsim_patches.rs`: `dodge_torque_and_air_control_on_press_tick`,
`air_boost_ignores_air_throttle` (both fail on stock RocketSim).
