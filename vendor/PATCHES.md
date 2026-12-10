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

## #9 Wheel pushback: half the penetration correction

**Files:** `RocketSim/src/Sim/btVehicleRL/btVehicleRL.cpp` (`rayCast`).

**Change:** when a wheel is compressed more than 2.5 uu (SUSPENSION_SUBTRACTION)
against static geometry, RocketSim adds an "extra pushback" impulse from
Bullet's `resolveSingleCollision`: a velocity part (stop the contact point
moving into the surface) plus a penetration part, ERP × depth / dt with
Bullet's default ERP 0.2. The penetration part now uses half that ERP (0.1);
the velocity part is unchanged.

**Why:** on the curved ramps between floor, walls and ceiling the wheels
compress 6–14 uu and this impulse dominates (larger than the suspension
spring). Per tick, the recorded suspension compressions and contact normals
match RocketSim's to 0.01 uu (same facets of the ramp mesh), but RocketSim
deflected the car too hard: `wall_side_perp_fast` at 2300 uu/s, ticks
522–545, one-step error 6–33 uu/s every tick, always too much velocity taken
out along the ramp normal (tick 532: sim vx 1310.7, game 1334.3). With the
penetration part halved those ticks are within 0.3–3 uu/s (tick 532: 1336.6).

Fitting the two parts separately over the 11 wall tests (one-step velocity
error, sum of squares, ramp ticks only): velocity part ×0.9 or ×1.1, or
suspension damping ×0.9 or ×1.1, are all worse than ×1; penetration part
×0.45 / 0.48 / **0.50** / 0.52 / 0.55 give 12.9k / 10.1k / **8.9k** / 8.2k /
8.1k on the ramps and 271 / 122 / **82** / 102 / 257 on the walls (base:
160k ramps, 26.8k walls). Moving the 2.5 uu threshold instead of scaling is
much worse: at ×0.5 (with #10, #11 and a full-length wheel ray), ±0.5 uu
gives 12k–21k on the ramps and 2.2k–3.9k on the walls instead of 6.9k and
79; at ×1, a threshold 1–4 uu deeper gives 87k–276k on the ramps.

| one-step velocity error rms, 11 wall tests, by phase | before | after |
|---|---|---|
| floor-to-wall ramp, lower half (contact normal z > 0) | 13.1 uu/s | 3.9 uu/s |
| ramp, upper half (wall-to-ceiling and steeper) | 10.3 | 1.6 |
| on the wall (normal z = 0) | 4.2 | 0.23 |
| on the floor (incl. the approach) | 0.22 | 0.03 |

Whole suite (207 tests, run 20261209-204625): one-step velocity error
1.415 → 1.229 uu/s (rms of segment rms), angular 0.0208 → 0.0202 rad/s;
median final position error 1.6 uu (unchanged). Final position error:
`wall_side_perp_fast` 343 → 168 uu, `sweep_wall_stiffness_0/1` 364/348 →
146/130, `wall_to_ceiling` 113 → 25, `wall_to_ground` 64 → 48,
`half_flip` (landing) 213 → 93. One-step error got worse in 2 of 207
tests, by 0.008 uu/s (`air_roll_*_jump`).

Independent of the jump/suspension patches being worked on in parallel
(relative velocity recomputed after impulses, full-length wheel ray): with
those emulated, ×0.5 is still the best fit (×0.45 and ×0.55 worse), and
recomputing the relative velocity changes nothing on these tests (no jumps).

## #10 No stale wheel pushback

**Files:** `RocketSim/src/Sim/btVehicleRL/btVehicleRL.cpp` (`rayCast`).

**Change:** `m_extraPushback` is cleared on every ray hit before the
threshold check. It was only cleared when the ray missed, so a wheel that
stayed in contact but relaxed above the 2.5 uu threshold kept last tick's
pushback impulse and got it again every tick until it was compressed or left
the ground.

**Why:** `wall_side_45deg` climbs the ramp at an angle; one wheel sits just
above the threshold for ticks 651–663 and kept a pushback of 14.9 (Bullet
units) from tick 650. One-step error on those ticks was 4–5 uu/s and
0.22 rad/s every tick, now 0.1–3 uu/s and 0.013 rad/s. `half_flip`'s landing
(tick 610): 71.5 → 13.5 uu/s.

Whole suite after #9: one-step velocity error 1.229 → 1.208 uu/s, angular
0.0202 → 0.0200 rad/s; 3 tests change (`wall_side_45deg` 0.62 → 0.32 uu/s,
`half_flip` 8.62 → 8.34, `wall_back_perp` 0.42 → 0.41), none get worse.
Final position error: `half_flip` 93 → 55 uu.

## #11 Suspension compresses past max travel

**Files:** `RocketSim/src/Sim/btVehicleRL/btVehicleRL.cpp` (`rayCast`).

**Change:** the suspension length from the wheel ray is clamped only at full
extension (rest + MAX_SUSPENSION_TRAVEL). It was also clamped at full
compression (rest − 12 uu), so the spring force stopped growing there.

**Why:** RLCal records each wheel's suspension offset from rest (`w{i}_susp`;
it equals RocketSim's suspension length − rest length to 0.01 uu tick for tick
on the ramps). In game it goes past −12: 228 wheel-ticks of the run, down to
−14.47 (`wall_side_perp_fast` tick 545, rear wheels on the ramp at
2300 uu/s). On those ticks (with #9 and #10) RocketSim's one-step error was
4–7 uu/s and up to 0.14 rad/s per tick, now 0.1–2 uu/s and under 0.005 rad/s
(`sweep_wall_stiffness_0` ticks 537–545, `wall_to_ceiling` 511–519). Any lower limit at or below −14.5 uu fits the same (2 uu below is
already identical); the run doesn't show where the game stops, if it does.

| | after #10 | after #11 |
|---|---|---|
| one-step error, 84 ticks where the game is past −12 uu | 8.23 uu/s, 0.251 rad/s | 7.06, 0.242 |
| one-step error on the ramps, sum of squares (11 wall tests) | 8.7k | 7.2k |
| whole suite, one-step velocity error | 1.208 uu/s | 1.207 |

The 4 tests that change all improve one step (`wall_side_perp_fast`,
`sweep_wall_stiffness_0/1`, `wall_to_ceiling`: 2.47/2.54/2.45/1.46 →
2.33/2.40/2.30/1.33 uu/s) and none get worse. **Open loop it is mixed:** final
position error `wall_side_perp_fast` 168 → 121 uu, but
`sweep_wall_stiffness_0/1` 146/130 → 180/164 and `wall_to_ceiling` 25 → 135.
The open-loop runs split on the ramp at the ticks where the car body itself
hits the ramp mesh (one-step errors of 15–35 uu/s and ~0.9 rad/s that no
patch here touches: `sweep_wall_stiffness_0` tick 533, `wall_side_perp_fast`
528 and 534, `wall_to_ceiling` 499); without this patch the clamp happened to
offset some of that. The body-ramp contact is the next thing to fix on the
ramps, and this patch should be re-checked once it is.

New in-game tests in `calibration/tests/tests.rlcal`: `drop_max_compression`
and `_slow` land the car flat at 2000 and 1200 uu/s, deep enough to show a
lower limit if the game has one before the body touches the floor;
`wall_side_perp_1500` enters the ramp between the slow and fast tests, for
the body-ramp contact.

### #9–#11 tests

`tests/rocketsim_patches.rs`: `wall_ramp_pushback_and_deep_compression`
(four recorded ramp ticks of `wall_side_perp_fast`; fails on stock RocketSim,
31.7 uu/s off, and without #11, 6.3 off) and `no_stale_wheel_pushback` (a
resting car after one compressed tick; stock RocketSim kicks it up 16.7 uu/s).
`throttle_acts_on_its_own_tick` (#1) now starts from the game's recorded rest
state instead of RocketSim's own 120-tick settle: that settle ends with a few
uu/s of rest jitter, and #9 shifted its phase (12.77 instead of 13.33 uu/s,
main gives 12.57 after a 360-tick settle). From the recorded state
it is 13.33 with and without #9–#11.
