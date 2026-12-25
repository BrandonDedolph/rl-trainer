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

## #6 Ground jump: full jump acceleration, suspension damped by the jump

**Files:** `RocketSim/src/Sim/Car/Car.cpp` (`_UpdateJump`),
`RocketSim/src/Sim/btVehicleRL/btVehicleRL.cpp` (`updateSuspension`).

**Change:**

- `_UpdateJump` no longer scales the jump acceleration by
  `JUMP_PRE_MIN_ACCEL_SCALE` (0.62) for the first 0.025 s; the full
  `jumpAccel` applies from the press tick.
- `updateSuspension` recomputes each touching wheel's suspension relative
  velocity from the chassis velocity *after* this tick's impulses (the jump
  impulse above all) instead of using the one from the trace, taken before
  them. On a jump tick the relaxation damping then cancels the spring and the
  (non-negative) suspension force is 0.

**Why:** `jump_single` (run 20261209-204625), jump pressed at tick 307 while
driving at ~1000 uu/s, all four wheels on the floor through tick 313:

- the press tick gains exactly 291.67 + 4.02 uu/s in Z (jump impulse, plus
  jump accel 1458.3/120 = 12.15, minus gravity 5.42, minus the 0.5 g sticky
  force 2.71), then +4.02 every tick the wheels still touch. No suspension
  push on any of these ticks.
- Stock RocketSim's 0.62 scale gives +291.06 on the press tick and −0.6 on the
  next two (the scale stood in for a suspension that was pushing back); with
  the scale removed but the old damping velocity, the suspension adds +7.8 uu/s
  on the press tick (303.81 vs the game's 296.05).
- With both parts, every takeoff tick gains what the game's does: open loop
  stays within the 0.37 uu/s Z offset it had before the press, one-step
  within 0.01.

## #7 The wheel trace reaches the full suspension travel

**Files:** `RocketSim/src/Sim/btVehicleRL/btVehicleRL.cpp` (`rayCast`).

**Change:** the wheel ray length no longer subtracts
`SUSPENSION_SUBTRACTION` (0.05 BT units); the ray reaches rest length +
travel + radius. The pushback threshold still subtracts it.

**Why:** in `jump_single` the game's wheels hold the ground through tick 313
(forward speed still gains ~4.7 uu/s per tick from throttle) and let go on
tick 314. With the shorter ray RocketSim loses contact one tick early (tick
313: forward +0.09, Z +6.73 instead of +4.02), and the error carries through
the flight: `jump_single`'s last segment ends 13.2 uu off instead of 3.0.

## #8 Air control, air throttle and sticky force use last tick's wheel contact

**Files:** `RocketSim/src/Sim/Car/Car.cpp` (`_PreTickUpdate`, `_UpdateWheels`),
`Car.h` (`_prevNumWheelsInContact`, `_prevWheelsHaveWorldContact`).

**Change:** the gate for `_UpdateAirTorque` (air control, air throttle; fewer
than 3 wheels) and the gate for the sticky force (any wheel touching the world)
use the previous tick's wheel contact. The wheel forces themselves still use
this tick's trace.

**Why:** both transitions in `jump_single`:

- takeoff, tick 314 (first tick with no wheel contact): the game still applies
  the sticky force (Z +4.02, not +6.73) and no air throttle (forward +0.11).
  Gating on this tick's contact: errors 2.72 uu/s (sticky) and 0.53 (air
  throttle).
- landing, tick 506 (first tick with all wheels down): the game applies air
  throttle and no sticky force. Gating on this tick's contact: errors 0.55
  and 2.70 uu/s.

### #6–#8 together, whole suite (207 tests, run 20261209-204625)

| | after #3–#5 | after #6–#8 |
|---|---|---|
| one-step velocity error, rms of segment rms | 1.415 uu/s | 1.242 uu/s |
| one-step angular velocity error | 0.0208 rad/s | 0.0200 rad/s |
| final position error, median per test | 1.6 uu | 0.4 uu |
| open-loop position error, median of segment rms | 0.6 uu | 0.1 uu |

Ablations (everything else of #6–#8 kept):

| without | one-step dv rms | final pos median | open rms median |
|---|---|---|---|
| (none) | 1.242 | 0.40 | 0.10 |
| #6 full jump accel (0.62 scale back) | 1.372 | 7.60 | 4.20 |
| #6 suspension damping velocity | 1.376 | 5.00 | 2.90 |
| #6 both parts | 1.355 | 3.50 | 1.90 |
| #7 | 1.305 | 2.40 | 1.10 |
| #8 sticky gate | 1.250 | 1.60 | 0.90 |
| #8 air gate | 1.243 | 0.40 (mean 11.5 → 12.6) | 0.10 |

The two halves of #6 only work together: the 0.62 scale approximated the
suspension push that the new damping removes.

`tests/rocketsim_patches.rs`: `ground_jump_first_ticks` settles a car at rest,
holds jump and checks +295.69, +4.02, +4.02 uu/s with all wheels down. It parks
the ball first: `Arena::default_standard` spawns the ball at the centre, on
top of a car placed at the origin; settling knocks it up and it lands on the
roof on the second jump tick (−40 uu/s). That was a test artefact, not physics;
physcmp places the recorded ball.

### #8 amendment: `set_car` resets the last-tick contact

**Files:** `RocketSim/src/Sim/Car/Car.cpp` (`SetState`, `_UpdateWheels`),
`Car.h`; bindings `src/sim/car_state.rs`, `ext.rs`, `glam_ext.rs`,
`flat_ext.rs`, `serde_utils.rs` (`CarState::wheels_have_world_contact`,
appended after `ground_normal` on both sides, as #2 did).

**Change:** #8's gates (`Car::_prevNumWheelsInContact`,
`_prevWheelsHaveWorldContact`) weren't part of `CarState`, so `SetState`
left them alone: after `set_car` or a kickoff reset they still held the
car's contact from before the teleport. Now `SetState` sets them from the
new state as if it were the tick just simulated: the number of
`wheels_with_contact`, and whether one of them touched the world (the new
field). A state that says `is_on_ground` with fewer than three wheels
touching (a default `CarState`: spawns, kickoffs) counts as four wheels on
the world, as a fresh car starts. The new field is written each tick; it
defaults to true and isn't serialized.

**Why:** a car put into a state must step the same as a fresh car put into
it (M2 re-simulation). Before, a car that was
airborne before a reset skipped the first tick's sticky force: vz 3.09 vs
0.38 uu/s on the first tick after a kickoff reset (M2 measured 2.84 vs 0.14).
The world-contact flag is needed: with `wheels_with_contact` alone, a car
riding on the ball (`ballhit_jump` ticks 276-283, run 20261209-221613)
counted as on the world and got the sticky force: one-step sum of squares
31.1 → 148.9.

physcmp's one-step numbers are unchanged on every run (it reads the state
back from the sim before setting the recorded kinematics, so the gates
already held the sim's own last tick).

M2 (`src/record`): recordings store the new field (format v2; v1 files load
with it taken from `wheels_with_contact`), and the app's settle tick after
resets (`resim::settle_after_reset`, one tick stepped and the state put
back) is gone. What remains of it is `resim::snap`, the put-back without
the tick: `CarState` is in uu and Bullet in metres, and `x * 50 / 50` isn't
`x` in f32 (the diagonal kickoff's y = -2560 reads back as -2559.9998), so a
spawn put back from its recorded frame landed a metre-ulp away and the
attempt diverged; after one round trip the state is stable.
`tests/recording.rs`: from every kickoff spot, attempts after a kickoff reset
of an airborne car and after a goal reset with the car in the air
re-simulate bit for bit. From a frame in the middle of an attempt they
match to 1e-4 uu/s, not bit for bit (the uu round trip, and Bullet state
the fresh arena doesn't have); without the new field that first tick was
2.7 uu/s off.

`tests/rocketsim_patches.rs`: `set_car_resets_previous_tick_contact` (a
mid-drive state, and a kickoff, set after 20 airborne ticks step exactly as
in a fresh arena; the new field round-trips).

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

### #1–#11 together (merged), whole suite (207 tests, run 20261209-204625)

| | #1–#8 | #1–#11 |
|---|---|---|
| one-step velocity error, rms of segment rms | 1.242 uu/s | 0.996 uu/s |
| one-step angular velocity error | 0.0200 rad/s | 0.0191 rad/s |
| final position error per test, median / mean | 0.40 / 11.5 uu | 0.40 / 7.7 uu |

With #7's full-length trace, #11 no longer worsens sweep_wall_stiffness_0/1
open-loop (283/268 → 112/100 uu). Still worse open-loop: wall_to_ceiling
(107 → 128), ground_parallel_into_wall (349 → 405), wall_to_wall_corner
(10 → 17); their divergence starts at single ticks where the car body hits a
ramp (open question under #11).

### #11 re-checked after #40-#43

Reverting #11 on top of #40-#43 (run 20261209-204625): one step, the four
ramp tests get about 10× worse (`wall_to_ceiling` sum of squares 21.9 → 261;
`wall_side_perp_fast`, `sweep_wall_stiffness_0/1` alike). Open loop it is now
mixed the other way: `wall_to_ceiling` 112 → 61 uu, but
`wall_side_perp_fast` 32 → 72 and `sweep_wall_stiffness_1` 18 → 37. Its
earlier open-loop cost came from the body-on-ramp ticks that #40-#41 fixed.
**Kept.**

## #20 Side friction along the wheel's axle

**Files:** `RocketSim/src/Sim/btVehicleRL/btVehicleRL.cpp` (`calcFrictionImpulses`).

**Change:** the side (lateral) friction impulse is solved and applied along
the wheel's axle as it is: steered, and tilted with the chassis. It was the
axle projected onto the ground plane and renormalized (as in Bullet's
`btRaycastVehicle`), so it was always horizontal on the floor. The rolling
direction (engine, brake) still lies in the ground plane.

**Why:** the "suspension pushes back too much after a landing" symptom. Flat
landings already match on main (`jump_single` ticks 506–530, and both new
drops below: within 0.01–0.8 uu/s per tick); the error is in landings where the
car is tilted and sliding sideways. `flip_left` tick 466: the car lands rolled
27° (contact·up 0.886) on its two left wheels, 687 uu/s sideways. Per tick,
RocketSim's suspension compressions equal the recorded ones (10.82/10.30 uu)
and its suspension adds +10.8 uu/s up; the game's total, after gravity, is
+0.9 up and −18.8 sideways where RocketSim's friction gives −24.0 sideways.
The game's extra (−18.8, −9.9) has exactly the friction impulse's direction
tilted by the roll (atan(9.9/18.8) = 27.7°) and its size times cos 27.7°
(21.3 = 0.886 × 24.0): the same bilateral solve along the tilted axle. The
same tilt happens without a landing whenever the body rolls on its
suspension in a turn (`slalom`) or on a ramp.

Alternatives tested on the same suite (one-step error on the 600 ticks after
the 15 floor landings, dv sum of squares; base 4840):

| variant | landings | whole suite dv rms |
|---|---|---|
| **side friction along the raw axle (this patch)** | **342** | **0.968** |
| + rolling friction along the raw (tilted) wheel forward | 362 | 0.971 (161 tests worse) |
| suspension force along chassis up instead of the contact normal | 91071 | 1.273 |
| spring without the 1/(normal·up) factor | 4908 | 0.999 |
| damping velocity not divided by normal·up | 17147 | 1.028 |
| suspension impulse at the contact point minus its up part | 7862 | 1.001 |
| suspension impulse at the hardpoint | 17503 | 1.027 |
| no wheel pushback | 51891 | 2.020 |
| pushback also when the suspension force is 0 | 4840 | 0.996 |
| damping velocity from before this tick's impulses (#6 off) | 4840 | 1.159 |
| no clamp on downward suspension force | 4867 | 21.5 |
| no auto-roll | 5077 | 0.998 |

So the spring, damping, force scales and clamp are right as they are; only the
friction direction changes.

| whole suite (207 tests, run 20261209-204625) | before | after |
|---|---|---|
| one-step velocity error, rms of segment rms | 0.996 uu/s | 0.968 |
| one-step angular velocity error | 0.0191 rad/s | 0.0182 |
| final position error per test, median / mean | 0.40 / 7.7 uu | 0.40 / 7.6 |
| landing ticks (15 floor landings, 40 ticks each): dv rms / dav rms | 2.84 / 0.075 | 0.76 / 0.0135 |

21 tests improve one-step, none get worse: `flip_left/right` 1.09 → 0.18 uu/s
(final position 46/21 → 9/8 uu), `air_roll_*_jump` 0.65 → 0.21, the four
diagonal flips 0.43–0.52 → 0.13–0.19, `slalom` 0.42 → 0.12 (final 23 → 3 uu),
`ground_parallel_into_wall` 1.69 → 0.52 (final 405 → 215),
`wall_side_perp_slow` 0.89 → 0.27 (final 164 → 20). **Open loop worse:**
`wall_to_wall_corner` 17 → 65 uu and `_fast` 10 → 147, `half_flip` 85 → 346
(one-step better in all three). `half_flip` splits where its body hits the
floor (ticks 612–613, 38–251 uu/s one-step, unchanged); the corner tests split
on the corner ramp, where 1–5 uu/s one-step residuals remain.

Run 20261209-221220's `drop_max_compression` (flat drop at 2000 uu/s) and
`_slow` (1200 uu/s): the suspension reaches −19.77 uu (rear) and −11.46 uu
from rest, and RocketSim (with #11, no lower limit) follows it: one-step error
0.55–0.79 uu/s on the two deepest ticks (sim slightly less push-up), 0.01
after; with this patch the fast drop's slight roll also matches better (ticks 198–200:
0.31–0.90 → 0.01–0.08 uu/s; tick 197 0.15 → 0.20). No sign of a hard compression limit down to
−19.8 uu; at 2000 uu/s the body also touches the floor (z 1.01, tick 196).

`tests/rocketsim_patches.rs`: `side_friction_along_tilted_axle` (flip_left
tick 466 → 467; without the patch 11.4 uu/s off, with it within 1).

## #12 Car-world contact points are matched across ticks

**Files:** `RocketSim/libsrc/bullet3-3.24/BulletCollision/NarrowPhaseCollision/btPersistentManifold.cpp`
(`getCacheEntry`).

**Change:** RocketSim made `getCacheEntry` always return -1 (a ROCKETSIM
CHANGE for ball-arena bounces), so a new contact point never replaces the
manifold's matching point from the previous tick. Manifolds between a car and
the world now match points as stock Bullet does; ball, car-car and everything
else keep RocketSim's behaviour.

**Why:** without matching, each tick's car body points are added next to the
previous ticks' points, which Bullet only drops once they drift past the
breaking threshold. When the body rotates into a surface, these stale points
(old positions and normals) push the car too. `half_flip` lands nose first in
the curve at the back wall (no input, ticks 612-618): one-step velocity error
at tick 613 is 251 uu/s (the game takes out 133 uu/s, RocketSim 376), 616-617
36-38 uu/s. With matching: 23.6, 0.3 and 0.7. Warm starting, which matching also
turns on, makes no difference here (the same numbers with the warm-start
impulse zeroed for car contacts); the gain comes from not keeping stale points.

Whole suite (207 tests, run 20261209-204625): only `half_flip` changes,
one-step velocity error 8.28 → 2.75 uu/s, final position error 84.7 → 53.6 uu.
Suite one-step velocity error 0.996 → 0.604 uu/s, angular 0.0191 → 0.0185 rad/s,
final position error median/mean 0.40/7.7 → 0.40/7.6 uu.

`tests/rocketsim_patches.rs`: `body_contact_points_are_matched` (half flip
landing, ticks 608-613; stock 251 uu/s off, patched 23.6).

## #13 Car-world contact breaking threshold ×1.075 (withdrawn)

**Withdrawn after #31** (see "#13 re-fit with #31" at the end): the open
question below is answered. The game's box is the full hitbox, which #31
builds, and with it Bullet's own threshold (×1.00) fits best; ×1.075 on the
full box overshoots (`wall_side_perp_fast` tick 534: 0.03 → 15.7 uu/s off).
The code is removed; the text below is the original evidence, measured on
the box that was 0.067 uu short per face.

**Files:** `RocketSim/libsrc/bullet3-3.24/BulletCollision/CollisionDispatch/btCollisionDispatcher.cpp`
(`getNewManifold`).

**Change:** manifolds between a car and the world get a contact breaking
threshold 1.075 times Bullet's relative one (0.02 × the shape's angular motion
disc; Octane 2.03 → 2.18 uu). Contacts within it are added and solved; further
ones are dropped.

**Why:** this is the body-ramp contact from the open question under #11. The
car body's front bottom edge skims the curved ramps at 1.9-2.3 uu (a rounded
box edge against a faceted curve), so whether a facet counts as a contact is
decided right at the threshold. Each ramp facet gives one point, so dropping
one side's point gives a one-sided impulse and a roll/yaw kick. Per tick
(`wall_side_perp_fast`, with #12; the same ticks recur in
`sweep_wall_stiffness_0/1`):

- tick 528: candidate points at 1.96 and 2.00 uu (y > 0) and 2.08 and 2.16 uu
  (y ≤ 0). Stock keeps only the y > 0 pair: 0.63 rad/s roll and 0.66 yaw kick,
  14.6 uu/s off. The game's impulse is symmetric (no kick, 72 uu/s along the
  ramp normal).
- tick 534: candidates at 2.11 (y = +41) and 2.29 uu (y = −36). Stock keeps
  neither. The game gets 32 uu/s along the normal (with friction 0.3, i.e.
  sliding) and a one-sided kick of 0.31/0.85 rad/s: the 2.11 point only.

So the game's threshold is between 2.16 and 2.29 uu. Over the whole suite the
best values are 2.18-2.20 (sum of squared one-step velocity errors over all
ticks: 2.03 uu 68.8k, 2.10 22.1k, 2.15 20.6k, **2.18 18.8k**, 2.20 18.9k,
2.21 19.6k, 2.25 20.3k). Above 2.20 the 534 point at y = −36 comes in again
(15.6 uu/s off), and half flip landings get kicks the game doesn't have.
With the threshold at 1.075× (2.183 uu), `wall_side_perp_fast` tick 534 is
0.8 uu/s and 0.004 rad/s off. The restitution (0.3) and friction (0.3) of
these contacts are right: 0, 0.1 or 0.5 restitution and 0.2, 0.45 or 0.6
friction are all worse on the same ticks (tick 526, a symmetric contact:
1.2 uu/s off at 0.3/0.3, 12-42 at the others).

Things tried that don't fit: Bullet's speculative contacts (old Bullet lets a
contact with a gap approach by gap/dt; RocketSim commented that out): 528 gets
65 uu/s off. A smaller box margin (sharper edges): much worse.

**Open, and an in-game test for it:** a box 0.15-0.2 uu bigger per side with the
stock threshold fits the recordings about as well (sum of squares 17.6k-18.5k,
same ticks fixed), because it moves the same edge distances by about the same
amount. The recordings can't tell them apart. `hitbox_roof_rest` and
`hitbox_side_rest` (new in `calibration/tests/tests.rlcal`) put the car at
rest on its roof and on its side: the rest height measures the box directly
(RocketSim: 40.09 and 43.35 uu), with no threshold involved. `hitbox_nose_wall`
pushes the nose into the back wall. If the game's box is bigger, replace this
patch with the bigger box. Whether the factor holds for other hitboxes is also
untested (all recordings are Octane).

Whole suite (207 tests, run 20261209-204625):

| | #1-#11 | + #12 | + #13 | #13 alone |
|---|---|---|---|---|
| one-step velocity error, rms of segment rms | 0.996 uu/s | 0.604 | 0.380 | 0.931 |
| one-step angular velocity error | 0.0191 rad/s | 0.0185 | 0.0180 | 0.0197 |
| final position error per test, median / mean | 0.40 / 7.7 uu | 0.40 / 7.6 | 0.40 / 7.6 | 0.40 / 7.7 |

("#13 alone" measured with the threshold at 2.19 uu.)

Tests that change with #13 (one-step velocity error, final position error):
`aerial_pitch_yaw` 5.56 → 0.27 uu/s (a 212 uu/s landing tick, 586, to 0.2),
`wall_side_perp_fast` 1.59 → 0.57, `sweep_wall_stiffness_0/1` 1.63/1.62 →
0.66/0.65 (final 112/100 → 114/99 uu), `wall_to_ceiling` 1.31 → 0.41 (tick
499: 33.7 → 2.0 uu/s), `half_flip` 2.75 → 2.80 (final 53.6 → 52.0). The new
`wall_side_perp_1500` (run 20261209-221220) has no body contact and is the same
with and without.

**Open loop is unchanged** for `wall_to_ceiling` (128 uu),
`ground_parallel_into_wall` and `wall_to_wall_corner`: their runs don't diverge
at body contacts. `wall_to_ceiling` drifts from tick 497 (one-step 5 uu/s
sideways, wheels on the ramp, no body contact); the other two have no body
contact at all (3-12 uu/s per tick while driving along the wall).

`tests/rocketsim_patches.rs`: `body_contact_breaking_threshold`
(`wall_side_perp_fast` ticks 530-534; without #13 33.7 uu/s and 0.90 rad/s
off, with it 0.8 and 0.004).

**#11 re-checked with #12-#13** (as #11 asked): without #11 the suite's
one-step error is 0.384 instead of 0.380 uu/s (`wall_side_perp_fast`,
`sweep_wall_stiffness_0/1`, `wall_to_ceiling`: 0.57/0.66/0.65/0.41 →
0.93/0.99/0.98/0.72), so per tick #11 still fits better. Open loop is the
reverse: final position error 78/114/99/128 uu with #11, 26/58/50/15 without
(suite mean 7.6 → 6.2). The body contact no longer explains that; something
on the ramps still compensates for #11 open loop (for the suspension work).

### #1–#13 and #20 together (merged), whole suite (207 tests, run 20261209-204625)

| | #1–#11, #20 | + #12, #13 |
|---|---|---|
| one-step velocity error, rms of segment rms | 0.968 uu/s | 0.324 uu/s |
| one-step angular velocity error | 0.0182 rad/s | 0.0170 rad/s |
| final position error per test, median / mean | 0.40 / 7.6 uu | 0.40 / 5.7 uu |

half_flip, which #20 alone pushed to 346 uu open-loop, ends 84 uu off with the
body contact fixed. Open loop, wall_to_ceiling (124 uu) and
ground_parallel_into_wall still diverge while driving on the wall/ramp
without body contact (3–12 uu/s per tick): next to investigate.


## Car-ball contact (#30–)

Measured on runs 20261209-221613 (25 ball and car-ball tests) and
20261209-221849 (`ballhit_jump_late`). Since `physcmp` commit "put back the
game's ball hit impulse missing from mid-frame rows", the comparison
accounts for a recorder artefact first: the game adds the extra hit impulse
when it handles the hit event, after the row of the next tick has been read
if that tick falls in the same rendered frame (`t_s` unchanged). All 5
touches of that kind show the impulse a row late, none of the other 41 do,
and the ball's position on the following row already moves with it, so the
game's physics adds it at the end of the touch tick like RocketSim does.
That alone took `ballhit_drop_on_roof` tick 426 from a 218 uu/s one-step
error to 0.08 ("RocketSim resolves the roof contact a tick early" was this).

## #30 Extra hit impulse from the state at the start of the tick

**Files:** `RocketSim/src/Sim/Arena/Arena.cpp` (`Step`),
`RocketSim/src/Sim/Ball/Ball.cpp` (`_OnHit`), `Ball.h`, `Car.h`.

**Change:** `Arena::Step` keeps each car's and the ball's position and
velocity from before `_PreTickUpdate`; `Ball::_OnHit` computes the
car-ball extra impulse (BALL_CAR_EXTRA_IMPULSE: relative position, relative
speed, its factor curve) from those. It used the state at the time of
Bullet's contact callback, after the car's suspension, throttle and sticky
impulses of the tick had changed the car's velocity.

**Why:** the 5 mid-frame touches above isolate the game's impulse (the row
after shows it alone, no contact impulse, nothing else but gravity).
RocketSim's formula on the recorded state before the touch tick gives it to
0.1 uu/s in all five; on the callback-time state it was 2–3 % too large:

| | game | stock | #30 |
|---|---|---|---|
| `ballhit_drop_on_roof` 425 | (0, 178.9, 116.0) | (0, 183.2, 118.7) | (0, 179.0, 116.0) |
| one-step ball error on the row after the touch, drop_on_roof 427 / rest_on_car 310 / 326 | | 5.0 / 1.8 / 1.6 uu/s | 0.03 / 0.02 / 0.01 |

The ordinary hits (driving into the ball) move by up to 1 uu/s toward the
game's (ball one-step error on touch ticks, `ballhit_drive_500` 2.96 → 2.78,
`ballhit_boost_from_rest` 2.84 → 1.97); the rest of their error is the
contact itself (#31–). No ball-only test and no car-suite number changes
(207 tests, run 20261209-204625: dv 0.996, dav 0.0191, end pos median 0.40,
mean 7.7, open median 0.10).

Open loop: `ballhit_dribble_carry` ball position rms 20.3 → 2.0 uu (the
dribble now keeps the game's touches), `ballhit_rest_on_car` 9.9 → 17.8 and
`ballhit_drop_on_roof` 9.6 → 103: both now track the game to 0.6 uu through
the first hits, but the ball arrives 0.4 uu low at drop_on_roof tick 427
(an offset that is there before any touch, tick 300: 0.2 uu) and is still
within contact range of the roof edge, so it gets a second extra impulse the
game's ball (2.1 uu from the edge) does not. Stock RocketSim only avoided it
by hitting two ticks late.

`tests/rocketsim_patches.rs`: `ball_hit_impulse_from_tick_start_state`
(drop_on_roof tick 425; stock RocketSim gives (0, 183.2, 118.7)).

## #31 The car's hitbox is full size

**Files:** `RocketSim/src/Sim/Car/Car.cpp` (`_BulletSetup`).

**Change:** after building the hitbox `btBoxShape`, its core (implicit
dimensions) is set to half the hitbox size minus the margin the shape ended
up with. Bullet 3.24's `btBoxShape` constructor sizes the core with the
default 0.04 margin and only then lowers the margin to 0.1 × the smallest
half extent (`setSafeMargin`; Octane 0.0387, the margin correction of
`btBoxShape::setMargin` doesn't run there), so every face sat 0.00134 BT
(0.067 uu) inside the configured hitbox. Bullet 2, which Rocket League
uses, lowers the margin first. The inertia now also comes from the full box
(+0.2 %; keeping the old inertia gives the same one-step numbers, car suite
end position mean 8.0 instead of 7.2).

**Why:** the recorded hit locations (Car_TA.OnHitBall) put the roof at
40.08 uu above the car's origin in its frame (the hitbox: 20.755 + 19.33 =
40.085; RocketSim's box was at 40.018), and edge hits fit a rounded edge of
radius ≈ 2 uu on that full box. With the ball resting and bouncing on the
roof (`ballhit_rest_on_car`, `ballhit_dribble_carry`: 284 ticks over the flat
roof, 86 with a touch), the game reports one on every tick that starts with the ball at
most 1.9045 uu above the full box and on none from 1.9047 up: exactly
RocketSim's car-ball contact breaking threshold (0.02 × the ball's bounding
radius 91.25 + 4 uu = 1.905 uu, measured in RocketSim by bisection). On the
shrunk box RocketSim needed the ball within 1.838 uu, so it missed most of
the light touches that keep a dribbled ball up.

| one-step ball error, rms (on touch ticks) | after #30 | #31 |
|---|---|---|
| `ballhit_rest_on_car` | 5.03 (17.19) uu/s | 0.27 (0.01) |
| `ballhit_dribble_carry` | 8.87 (27.86) | 0.20 (0.01) |
| `ballhit_drop_on_roof` | 0.28 (0.05) | 0.28 (0.02) |
| driving/boost hits (7 tests) | 0.20–2.02 (1.97–2.83) | 0.19–2.02 (1.89–2.78) |

Ball-only tests unchanged. Car suite (207 tests, run 20261209-204625),
because the body's contact with the ramps changes too:

| | after #30 | #31 |
|---|---|---|
| one-step velocity error, rms of segment rms | 0.996 uu/s | 0.881 |
| one-step angular velocity error | 0.0191 rad/s | 0.0187 |
| final position error per test, median / mean | 0.40 / 7.7 uu | 0.40 / 7.2 |
| open-loop position error, median of segment rms | 0.10 uu | 0.10 |

Biggest final-position changes: `wall_to_ceiling` 128 → 83 uu,
`wall_side_perp_fast` 78 → 49, `sweep_wall_stiffness_1` 100 → 87; worst
`sweep_circle_stiffness_0/1` and `circle_boost_left` 4.6 → 6.8.

Open loop on the roof is chaotic either way: the ball hovers at the
threshold, `ballhit_rest_on_car`'s third touch (tick 196) comes from 1.89 uu,
0.015 uu inside it, and a 0.02 uu open-loop car offset decides it. Ball
open-loop position rms `ballhit_rest_on_car` 17.8 → 125, `ballhit_dribble_carry`
2.0 → 26; every one-step tick of both is within 0.3 uu/s.

`tests/rocketsim_patches.rs`: `hitbox_full_size_for_ball_contact` (ball
1.85 and 1.90 uu above the roof touches, 1.91 doesn't; stock RocketSim
touches only below 1.838).

## #32 A ball at rest isn't frozen

**Files:** `RocketSim/src/Sim/Arena/Arena.cpp` (`Step`).

**Change:** `Arena::Step` put the ball to sleep (`ISLAND_SLEEPING`: no
gravity, no contact with the static world) on every tick it started with
exactly zero linear and angular velocity. Now the ball is always active.

**Why:**

- Every RLCal test places the ball with zero velocity; on the next row it
  has fallen one tick (`ballhit_drop_on_roof`: z 500 → 499.95, vz −5.411).
  Asleep it would have hovered.
- The ball tests that hit a ball at rest on the floor (all driving, boost,
  dodge and jump hits) were all off by the same amount whatever the speed:
  ball (−1.4, +3.6) uu/s along the contact's tangent, car (+0.23, +0.30)
  (finding 3, "4 uu/s too much vz, car vy 0.23 too high", at 500–2200
  uu/s). That is the tick's gravity on the ball, which the sleeping ball
  didn't get, redistributed by the contact. `ballhit_dodge_front` tick 264,
  where the car lands its dodge on top of the ball: ball vz 3.1 → 19.3,
  game 19.2 (finding 2).

| one-step ball error on the hit tick | after #31 | #32 |
|---|---|---|
| `ballhit_drive_500` / `1000` / `1400` | 3.8 / 3.8 / 3.8 uu/s | 0.02 / 0.01 / 0.01 |
| `ballhit_boost_2200` / `_from_rest` | 3.5 / 3.8 | 0.13 / 0.01 |
| `ballhit_dodge_front` / `_diag` | 16.2 / 2.6 (touch rms) | 0.10 / 0.06 |
| `ballhit_jump_late` (car in the air) | 7.2 | 0.01 |
| car one-step on the hit tick, `ballhit_drive_1000` | 0.37 | 0.00 |

Ball touch-tick rms over the 7 driving/boost tests 1.89–2.78 → 0.01–0.13;
ball open-loop position rms 2.4–4.5 → 0.6–2.8 uu. Ball-only tests and the
car suite unchanged (207 tests: dv 0.881, dav 0.0187, end pos median 0.40,
mean 7.2, open median 0.10).

`tests/rocketsim_patches.rs`: `ball_at_rest_is_not_frozen` (stock RocketSim:
vz 0 after a tick in the air).

## #33 No restitution velocity threshold

**Files:** `RocketSim/src/Sim/Arena/Arena.cpp` (solver setup).

**Change:** `btContactSolverInfo::m_restitutionVelocityThreshold` = 0. Bullet
2.83 added the threshold (default 0.2 BT = 10 uu/s): contacts approaching
slower than that get no restitution. Rocket League's Bullet predates it
(RocketSim already tunes the solver "closer to older Bullet" there).

**Why:** a ball settling on the floor (`ball_drop_lateral` tick 765,
`ball_drop_spin` 764) lands at vz −5.75 and leaves at +3.44 = 0.6 × 5.75
(BALL_RESTITUTION 0.6, pre-gravity velocity); RocketSim stopped it dead
(finding 6, "vz 0 in the sim vs 3.4 real"). The same small bounces happen
when the ball sits on the roof after a touch:

| one-step ball error rms | after #32 | #33 |
|---|---|---|
| `ball_drop_lateral` / `ball_drop_spin` | 0.14 / 0.14 uu/s | 0.01 / 0.01 |
| `ballhit_rest_on_car` / `dribble_carry` / `drop_on_roof` | 0.27 / 0.20 / 0.28 | 0.01 / 0.01 / 0.01 |
| `ballhit_dodge_diag` / `jump_late` | 0.20 / 0.28 | 0.01 / 0.01 |

Car suite: one-step velocity error 0.881 → 0.882 (`half_flip`'s landing
segment 24.88 → 24.90 uu/s, `wall_to_wall_corner_fast` 0.80 → 0.79; car-world
restitution only acts when the body itself hits the world); the rest
unchanged.

`tests/rocketsim_patches.rs`: `slow_ball_still_bounces` (ball_drop_lateral
row 764; stock RocketSim: vz 0). `throttle_acts_on_its_own_tick` now parks
the ball: `Arena::default_standard` spawns it over a car at the origin, and
since #32 it no longer hangs there asleep.

## #13 re-fit with #31 (car body against the world)

#13 (threshold ×1.075) and #31 (full-size box) were each fitted without the
other, and both move the car body's distance-to-contact on the ramps: #13
noted that a slightly bigger box with the stock threshold fit about as well.
Together they double-correct. Re-fit with #12, #20 and #30–#33 in, sweeping
the car-world threshold factor on the full box, and re-checking #12 (car
suite: 207 tests, run 20261209-204625; ball: runs 20261209-221613 and
-221849, rms over the 15 car-ball tests of the per-test one-step ball error
and of the touch-tick error, and the worst of the 11 ball-only tests):

| #31 | #13 factor | #12 | one-step dv | dav | end pos mean | car-ball one-step / touch | ball-only max |
|---|---|---|---|---|---|---|---|
| no | 1.075 | yes | 0.325 uu/s | 0.0170 | 5.7 uu | 2.68 / 8.47 | 0.01 |
| no | 1.00 | yes | 0.572 | 0.0175 | 6.2 | | |
| yes | 1.075 (merged main) | yes | 0.338 | 0.0176 | 4.6 | 0.53 / 0.54 | 0.01 |
| yes | 1.06 | yes | 0.325 | 0.0173 | 4.6 | same | same |
| yes | 1.05 | yes | 0.315 | 0.0171 | 4.7 | | |
| yes | 1.02–1.04 | yes | 0.312 | 0.0169–0.0170 | 4.6–4.7 | | |
| yes | 1.01 | yes | 0.309 | 0.0168 | 4.7 | | |
| **yes** | **1.00 (no #13)** | **yes** | **0.311** | **0.0168** | **4.8** | **0.53 / 0.54** | **0.01** |
| yes | 0.98 | yes | 0.318 | 0.0170 | 4.9 | | |
| yes | 0.95 | yes | 0.564 | 0.0175 | 5.2 | | |
| yes | 1.00 | no | 0.853 | 0.0177 | 5.1 | 0.53 / 0.54 | 0.01 |
| yes | 1.075 | no | 0.856 | 0.0180 | 4.8 | | |

(The threshold only acts on car-world manifolds, so the ball numbers don't
move with it; the drops run 20261209-221220 is 0.181 uu/s with and without.)

Per tick the window is narrow and the stock threshold sits in it:

- `wall_side_perp_fast` tick 534 (the one-sided ramp kick #13 was fitted
  on; `sweep_wall_stiffness_0/1` tick 533 the same): 0.03 uu/s off at
  ×1.00–1.03, 0.72 at ×1.04, 15.7 uu/s and 0.90 rad/s from ×1.05 (the far
  side's facet comes in). Tick 528: 0.69 at ×1.00, 0.60 from ×1.02. Below
  ×1.00 the near-side point drops out (×0.98: segment 0.50 → 1.45 uu/s).
- `aerial_pitch_yaw` tick 622 (coming down tilted onto the floor, no input):
  0.01 uu/s at ×1.00, 4.85 uu/s and 0.37 rad/s at ×1.01 and above (a body
  contact the game doesn't have). The landing tick 586 that #13 fixed is
  0.00 with #31 alone.
- `wall_to_ground` tick 620: 1.88 at ×1.00, 8.31 uu/s from ×1.03.
- `half_flip` (landing nose first in the back wall's curve; the worst
  segment of the suite either way): segment 8.63 → 7.78 uu/s, dav 0.203 →
  0.150. Tick 612 is better with the larger threshold (27 vs 52 uu/s), 618,
  635, 659-660, 712 are much worse with it (e.g. 660: 0.1 → 20.8). Its
  remaining error isn't the threshold.

So the game uses Bullet's own breaking threshold on a full-size box: ×1.01
is a hair better in the suite rms only through half_flip, while
`aerial_pitch_yaw` 622 rules out anything above ×1.00. #13 is withdrawn
(its code removed); its evidence was the 0.067 uu the box was short.
Final position errors change by open-loop chaos only (suite mean 4.6 → 4.8;
`wall_side_perp_fast` 73 → 58, `sweep_wall_stiffness_0/1` 26/40 → 33/47,
`aerial_pitch_yaw` 4 → 29, `half_flip` 57 → 64 uu).

**#12 still needed:** without it the suite's one-step error is 0.853 uu/s
instead of 0.311 (`half_flip` segment 7.78 → 24.7 uu/s, final 64 → 98 uu;
`wall_to_ceiling` final 87 → 125 uu).

`hitbox_roof_rest`/`hitbox_side_rest` (#13's proposed in-game test) would
still confirm the box size directly; #31's roof hit locations (40.08 uu)
already do for the roof.

`tests/rocketsim_patches.rs`: `body_contact_breaking_threshold` (tick 534,
kept, now passing on #31 alone: 0.06 uu/s off) and
`body_contact_stock_threshold` (aerial_pitch_yaw 618-621 → 622: 0.01 uu/s
off at ×1.00).

## #40 Side friction is solved after the suspension impulses

**Files:** `RocketSim/src/Sim/btVehicleRL/btVehicleRL.cpp` (`updateVehicleSecond`,
`calcFrictionImpulses`), `btVehicleRL.h`.

**Change:** `updateVehicleSecond` now (1) computes the friction impulses from
the velocity at that point, after this tick's jump impulse; (2) applies the
suspension and pushback impulses; (3) solves the side friction again from the
velocity after them, keeping the rolling friction of step 1; (4) applies the
friction. Before, both parts came from the velocity at the start of the tick
(`updateVehicleFirst`, and #1's recompute, which #40 now overrides). The
rolling direction, the friction factors and the side friction direction (#20)
are unchanged.

**Why:** the "wheels on the ramp, no body contact" drift. Tick by tick, the
recorded wheel columns match RocketSim's on these ticks: suspension offset,
contact normal z and friction curve input (`w*_susp`, `w*_nz`, `w*_fric`; the
game's wheel order is RocketSim's with left and right swapped). What differs
is the side friction whenever the suspension impulses change the car's spin:

- `wall_to_ceiling` tick 497: the left wheels reach a steeper ramp facet (normal
  z 0.879) than the right ones (0.955); their pushback rolls the car by
  1.6 rad/s in one tick. The game's sideways velocity grows 20.18 uu/s, RocketSim's
  16.25 (the friction impulse from the pre-roll velocity); the roll itself
  matched (−1.042 vs −1.043 rad/s). Tick 498 rolls back (+0.8 rad/s) and the
  error flips sign (−1.5 uu/s). Solving the side friction after the
  suspension: 0.42 and 0.29 uu/s. Same on every pushback tick with uneven
  wheels (`wall_to_wall_corner*`, `ground_parallel_into_wall`), and on landings.
- The rolling (brake) friction is not solved again: a car at rest whose
  suspension pitches it (`ball_drop_*` ticks 186-205, coasting brake) is
  0.01 uu/s off with it from before the suspension, up to 0.68 after. But it
  does see the jump impulse: a ground jump from rest (`dodge_thr_*`,
  `dodgedz_*` ticks 65/186) is 0.16 uu/s off along the car without, 0.01 with.

Variants (one-step velocity error, sum of squares over every tick of run
20261209-204625; `half_flip` listed apart, its body contacts dominate):

| variant | 11 wall tests | other tests | `half_flip` | ticks > 1 uu/s (excl. half_flip) |
|---|---|---|---|---|
| before | 1265.5 | 599.6 | 8303.5 | 325 |
| side and rolling friction after the suspension | 345.8 | 324.4 | 8236.0 | 88 |
| side after; rolling from the start of the tick | 345.8 | 324.6 | 8235.6 | 88 |
| **side after; rolling after the jump (this patch)** | **345.8** | **321.5** | **8235.6** | **88** |
| friction before the spring, after the pushback | 561.4 | 524.2 | 8271.8 | 221 |
| friction before the pushback, after the spring | 592.3 | 360.4 | 8248.1 | 178 |

So the friction comes after both the spring and the pushback. The pushback's
ERP scale (#9) was fitted again on top of this: 0.48 / **0.50** / 0.52 / 0.55
give 9399 / **8903** / 8999 / 10261 over the whole run, so it stays.

Whole suite (207 tests, run 20261209-204625):

| | before | after |
|---|---|---|
| one-step velocity error, rms of segment rms | 0.324 uu/s | 0.317 |
| one-step angular velocity error | 0.0170 rad/s | 0.0170 |
| final position error per test, median / mean | 0.40 / 5.7 uu | 0.40 / 4.8 |
| one-step velocity error rms, 11 wall tests, per tick | 0.430 uu/s | 0.225 |

Per tick, 148 tests improve one step (all wall tests, the flips and side
landings, `slalom` 0.118 → 0.045 uu/s, the jumps from rest); 8 driving-circle
tests get slightly worse (`circle_*`, `sweep_circle_*`, `ballcam_toggle_drive`:
some ticks 0.06 → 0.07 uu/s, +1-4% of their small sums of squares).
Final position: `wall_to_wall_corner_fast` 147 → 8 uu, `wall_to_wall_corner`
65 → 4, `wall_side_45deg` 29 → 6, `sweep_wall_stiffness_0` 29 → 14. **Open
loop worse** although one step is better on every tick that changes:
`ground_parallel_into_wall` 215 → 263, `wall_to_ceiling` 124 → 131,
`air_roll_*_jump` 17 → 24, `slalom` 3 → 8 uu. Run 20261209-220643's
`wall_side_45deg` (the other recording of it): 59.9 → 4.6 (sum of squares);
the drift, drop and ball runs (20261209-221236, -221220, -221613) are unchanged
or better.

`tests/rocketsim_patches.rs`: `side_friction_after_suspension`
(`wall_to_ceiling` ticks 494-497; without the patch 4.0 uu/s off, with it 0.4).

## #41 Auto-roll counts only touching body contacts

**Files:** `RocketSim/src/Sim/Arena/Arena.cpp` (`_BtCallback_OnCarWorldCollision`).

**Change:** a car-world contact point sets the car's world-contact flag (used
by auto-roll, and auto-flip) only if its distance is ≤ 0. Contacts with a gap,
which Bullet's breaking threshold (2.03 uu for the Octane) keeps and the
solver still resolves, no longer turn auto-roll on. Friction and restitution are still set on every contact.

**Why:** with four wheels down, auto-roll (100 uu/s² toward the ground plus a
torque) only runs when the body has world contact. On the wall ramps the
body's front edge passes 1.5-2.2 uu from the ramp for many ticks, inside the
contact threshold, and RocketSim applied auto-roll on the following tick.
The game doesn't: on those ticks the one-step error was 0.7-0.8 uu/s larger,
along the auto-roll force (`wall_to_ceiling` 500/503/505/508/512: 1.27/1.34/
1.70/2.21/1.26 → 0.52/0.59/0.96/1.49/0.51 uu/s; `wall_side_perp_fast` 527-535,
`wall_back_perp` 535-542 the same). Even a gap contact the solver does push
on counts as no contact (`wall_to_ceiling` 499: 2.07 uu gap, 107 uu/s impulse;
tick 500 is 0.52 uu/s off without auto-roll, 1.27 with).

Variants (one-step velocity error, sum of squares over run 20261209-204625,
with #40):

| world contact for auto-roll when | sum of squares | 11 wall tests |
|---|---|---|
| any contact point (before) | 8903.0 | 345.8 |
| a contact got a solver impulse last tick | 8863.8 | 306.6 |
| **distance ≤ 0 (this patch)** | **8819.7** | **262.6** |
| distance ≤ −0.3 / −1 uu | 8819.1 / 8819.1 | |
| distance ≤ 0.3 / 0.6 uu | 8821.9 / 8847.8 | |
| never (no auto-roll at all) | 8965.4 | 341.9 |

Turning auto-roll off altogether fixes the same ramp ticks but breaks the
ticks with 1-3 wheels down (landings, wall transitions): `flip_*` 3-4 → 8-10,
`wall_side_perp_slow` 27.5 → 57.7, `ground_parallel_into_wall` 23.5 → 61.2.

Whole suite (207 tests): one-step velocity error 0.317 → 0.317 uu/s (rms of
segment rms; per tick, the 11 wall tests 0.225 → 0.196 uu/s rms), angular
0.0170. 7 tests improve one step, none get worse (one tick, `wall_back_perp`
541, 0.76 → 1.05). Final position: `wall_to_ceiling` 131 → 112 uu,
`wall_side_perp_fast` 45 → 32, `sweep_wall_stiffness_0` 14 → 33 (open loop).

`tests/rocketsim_patches.rs`: `auto_roll_needs_touching_body_contact`
(`wall_to_ceiling` ticks 499-503; tick 503 one step without the patch
1.19 uu/s off, with it 0.46; 1.34 and 0.59 with #13).

## #42 Boost's ground/air rate from last tick's wheel contact

**Files:** `RocketSim/src/Sim/Car/Car.cpp` (`_PreTickUpdate`, `_UpdateBoost`), `Car.h`.

**Change:** boosting accelerates at the ground rate (2975/3 uu/s²) when at
least one wheel touched on the previous tick, else at the air rate (3175/3).
It was the ground rate only with 3+ wheels on this tick (`isOnGround`). Same
"last tick's wheels" gate as #8's sticky force and air control.

**Why:** with one or two wheels on a wall or ceiling the game boosts at the
ground rate: `ground_parallel_into_wall` ticks 742-779 (boosting along the
ceiling's edge on 1-2 wheels, 2000-2300 uu/s) were 0.57-0.97 uu/s off every
tick, along the car, = 8.82 − 8.26 uu/s per tick; with the patch 0.06-0.09.
The transitions pick last tick over this tick: `flip_front_boosting` tick 375
(first tick off the ground after a jump) gains 8.38 uu/s along the car in the
game: ground rate (0.03 uu/s off; this tick's wheels: 0.53). `half_flip` tick
440 (first tick back on one wheel): air rate (0.01 off; this tick's: 0.53).

| boost rate is the ground one when | sum of squares (run 20261209-204625, with #40-#41) | 11 wall tests |
|---|---|---|
| 3+ wheels this tick (before) | 8819.7 | 262.6 |
| 3+ wheels last tick | 8823.7 | 261.9 |
| 1+ wheels this tick | 8800.2 | 245.2 |
| **1+ wheels last tick (this patch)** | **8803.3** | **244.3** |

"1+ wheels last tick" is 3.1 worse in total than "this tick" only because of
`aerial_boost` tick 445, a landing that is 3.8-4.4 uu/s off either way (the
game loses 4.4 uu/s along the car on that tick for a reason not found yet).

Whole suite (207 tests): one-step velocity error 0.317 → 0.317 uu/s (rms of
segment rms; per tick, the 11 wall tests 0.196 → 0.189 uu/s rms), angular
0.0170; final position median/mean 0.40/4.8 → 0.40/5.2 uu, all of it
`half_flip` (78 → 178 uu open loop; one step it improves, 8235.6 → 8233.1:
its open loop is decided by the chaotic body contacts in the back-wall corner,
see the open questions below).

`tests/rocketsim_patches.rs`: `boost_rate_from_last_ticks_wheel_contact`
(`ground_parallel_into_wall` ticks 768-770, two wheels on the ceiling;
without the patch 0.59 uu/s off, with it under 0.1).

## #43 Boost counts as throttle only if a wheel touched last tick

**Files:** `RocketSim/src/Sim/Car/Car.cpp` (`_UpdateWheels`).

**Change:** boosting replaces the wheels' throttle with full throttle only if
a wheel touched on the previous tick (as #42). On the tick a boosting car
lands with no throttle held, its wheels coast (coasting brake) instead.

**Why:** `aerial_boost` lands flat at 2064 uu/s, boosting, throttle 0 (tick
445, first tick on four wheels). The game gains 4.44 uu/s along the car:
the air boost's 8.82 minus 4.37, which is exactly the coasting brake's limit
on four wheels (the brake clamp 0.15 × BRAKE_TORQUE_AMOUNT, times the
friction scale mass/3, over one tick: 1.094 uu/s per wheel).
RocketSim counted the boost as throttle (no brake): 4.38 uu/s off; with the
patch 0.01. On the next tick (446) the game is back to no brake (8.26 uu/s,
the ground rate), which RocketSim already matched. With throttle held, or
boost already on the ground, nothing changes.

Whole suite: only `aerial_boost` changes (one-step sum of squares 19.6 → 0.4,
final position 3.6 → 2.6 uu). Suite one-step velocity error 0.317 → 0.316 uu/s.

`tests/rocketsim_patches.rs`: `boost_throttle_on_landing_tick`
(`aerial_boost` ticks 443-445; without the patch 4.38 uu/s off).

## Open questions (after #43)

- **Goal-post corner body contact** (`half_flip` ticks 612-618 and 684-705,
  ~8200 of the remaining 8780 one-step sum of squares in run
  20261209-204625; 7376 of 7834 after the re-check below). The game pushes the body off the rounded vertical edge
  where the back wall meets the post (impulse along about (+0.74, +0.60,
  +0.27): the edge's 45° normal plus friction), while RocketSim's box is
  4.3-4.6 uu from that mesh edge and gets no contact; tick 618 is 48 uu/s
  off. Raising the breaking threshold to 3× fixes part of it and breaks
  other ticks, so it is not a threshold. The arena mesh, or the car's
  collision box near its corners, may differ from the game's there.
  In-game tests `goalpost_corner_*` / `goalpost_wall_slide_past` isolate it.
- **Ramp facet changes**: on ticks where a wheel's contact moves to the next
  mesh facet the game pushes 1-2% more (0.5-1.5 uu/s); no single scale on
  the spring, pushback, friction or sticky force explains it (regression
  84 → 77).
- `ground_parallel_into_wall` and `wall_to_ceiling` open loop still diverge
  (263, 112 uu) from these small per-tick errors; one step they are at
  0.05-0.1 uu/s on most ticks.

## #40–#43 re-checked without #13, with #31 (merge onto main)

#40–#43 were fitted with #13's ×1.075 threshold and the 0.067 uu short
hitbox; main had since withdrawn #13 and made the hitbox full size (#31).
Ablated on the merged code (everything else in; `RLCAL_OFF` toggles, not
committed). Car suite, run 20261209-204625, 207 tests: one-step velocity
error per tick, sum of squares (whole run; `half_flip`; the 11 wall tests of
#40; the rest), ticks over 1 uu/s outside `half_flip`, and physscore's line:

| | sum of squares | `half_flip` | 11 wall | other | ticks > 1 | dv rms | dav | end pos median / mean |
|---|---|---|---|---|---|---|---|---|
| main (none of #40–#43) | 9171.8 | 7419.4 | 1197.1 | 555.3 | 313 | 0.311 | 0.0168 | 0.40 / 4.8 |
| **merged (all four)** | **7833.8** | **7375.9** | **195.3** | **262.7** | **57** | **0.303** | **0.0168** | **0.40 / 7.2** |
| without #40 | 9073.9 | 7416.9 | 1116.6 | 540.4 | 292 | 0.310 | 0.0168 | 0.40 / 6.4 |
| without #41 | 7896.6 | 7375.9 | 258.0 | 262.7 | 73 | 0.303 | 0.0168 | 0.40 / 5.6 |
| without #42 | 7854.7 | 7378.4 | 213.1 | 263.3 | 60 | 0.303 | 0.0168 | 0.40 / 8.5 |
| without #43 | 7853.0 | 7375.9 | 195.3 | 281.9 | 58 | 0.303 | 0.0168 | 0.40 / 7.2 |

Each still helps and none makes any test worse one step (no test's sum of
squares drops by more than 0.05 when one is removed). Without #40:
`ground_parallel_into_wall` +235, `wall_to_ground` +113,
`wall_side_perp_fast` +109; without #41: `sweep_wall_stiffness_0/1`,
`wall_side_perp_fast` +12.5 each, `wall_back_perp` +11.4; without #42:
`ground_parallel_into_wall` +11.2; without #43: `aerial_boost` +19.2.

**#41 without #13:** still needed. The gap contacts it ignores are inside
Bullet's own breaking threshold too: `wall_to_ceiling` ticks 500/503/505/
507/508/512 are 1.09/1.19/1.51/1.20/1.98/1.13 uu/s off without it, 0.38/
0.46/0.80/0.68/1.29/0.41 with it.

Ball runs 20261209-221613 and -221849 (rms over the 15 car-ball tests of the
per-test one-step ball error and of the touch-tick error; worst of the 11
ball-only tests): 0.53 / 0.54 / 0.01 with all four, without any one of them,
and on main.

The final position mean (4.8 → 7.2 uu) is open-loop chaos in a few tests
whose one step improves, as #40 and #41 reported: `ground_parallel_into_wall`
38 → 295 uu (from #40, which takes 235 off its one-step sum of squares),
`sweep_wall_stiffness_0/1` 33/47 → 166/150 (from #41), `half_flip` 64 → 178
(106 without #40, 456 without #42); better: `wall_to_wall_corner_fast` 145 → 5,
`wall_to_wall_corner` 71 → 5, `wall_side_45deg` 29 → 6 (#40). Kept all four.

## Wheels on the ball (#50–#56)

Recorded 2026-12-10: batch 5 (run 20261210-174512, the `reset_*`, `push_*`
and `resetwin_*` tests of calibration/tests/tests.rlcal), run
20261210-174502 (`reset_4w_1000` alone, the `wball_*` check) and
`ballhit_wheels_on_ball` / `_throttle` (run 20261210-172247). phys.csv now
has `wball_n`, `wball_mask` and `wworld_mask`: which wheels' rays hit the ball
or the world. Over the three runs RocketSim's ray hits (from the state at the
start of the tick, Bullet rest length = config rest − 12 uu, ray length per
#7) give the recorded masks on every tick.

Stock RocketSim treated the ball like any other body under the wheels: the
suspension pushed only the car, the friction was solved against the moving
ball, the sticky force and the auto-roll were on, and nothing counted as a
touch. In the game the slow passes are thrown off at 2 wheels and never
reset; stock RocketSim reset all of them.

## #47 Boost pad pickup as measured in game

**Files:** `RocketSim/src/RLConst.h` (`BoostPads`), `RocketSim/src/Sim/BoostPad/BoostPad.cpp`
(`_CheckCollide`, `_PreTickUpdate`). Uses #30's `Car::_tickStartPos`.

**Change:**

- The pad is taken when the car's origin is inside a vertical cylinder
  around the pad: radius **175.6** (small; was 144) / **207.8** (big; was
  208) in 2D, and |dz| < **96.15** (was 95) from the pad's z.
- The point tested is the car's position **halfway through the tick**,
  `lerp(tick start, tick end, 0.5)` (`PICKUP_TICK_FRACTION`), not the end
  of the tick.
- The same cylinder for every car. Stock RocketSim tested an AABB box (pad
  z to z + 64, ±120 / ±160) against the car's AABB when the car had touched
  the pad on the previous tick; that box is above a car on the floor, so a
  parked car's "touch" flickered every tick.
- A pad's cooldown ends on the exact tick: under 1% of a tick left counts as
  0 (1200 float subtractions of 1/120 left ~1e-5 s of a big pad's 10 s, and
  it came back on tick 1201).
- Pad positions from the game's `OnPickUp` locations: (±1788, ±2302), not
  ±2300 (the −y pair recorded, +y by symmetry); big pads at z 72, not 73
  ((3584, 0) recorded, the rest by symmetry).

physcmp (not RocketSim): pads the game took before the first compared row
start on cooldown in the sim (one taken during the go tick is on the next
row's pad columns; one under the car when RLCal resets the pads at go shows
as go-row boost above the test's start amount). Before, the sim took them a
second time (`boostpad_big_respawn` at tick 303, `boostpad_height_158/163`).

**Evidence** (RLCal, 2026-12-10; runs 20261210-172410 `boostpad_*`,
-172223 `boostpad_small_dx0`, -172247 / -173316 / -173351 the kickoff tests;
full write-up in `docs/mechanics/findings/boost-pads.md`):

- The game tests the car actor's **Location**, which RL interpolates one
  tick behind the rigid body for drawing: on a frame drawn during tick k the
  frame log's `car_x/y/z` lies between phys.csv rows k and k+1. Fitting a
  cylinder on those per-frame positions (every frame before a pickup
  outside, a frame of the pickup tick inside, pads never taken never inside;
  frames with a full tank skipped) fits all 90 small-pad and 12 big-pad
  constraints: small radius 174.72–176.00, big 206.70–208.00, height
  95.92–96.38.
- No cylinder fits the rigid body at the end of the tick (stock's point):
  `boostpad_height_168` is not taken at (157.4 uu past the pad, 96.36 above)
  but taken at (174.07, 95.80) one tick later; nor at the start of the tick:
  `boostpad_small_fast` is taken at 189.2 uu, `boostpad_small_dx0` isn't at
  186.0. The origin, not the hitbox: head on the nose is 92–103 uu from the
  pad at the pickup, side on (`dx160`) the hitbox's side is 118 uu away.
- The frame clock moves the game's pickup by up to a tick: the same
  kickoff (`speedflip_opt_offcenter_right_left`) took (0, −2816) 113, 111 and
  112 ticks after go in three runs. With no frames, RocketSim tests a fixed
  point of the tick. Over the 44 pickups (one step, sizes inside the ranges
  above): fraction 0.0 (start): 3 missed/extra; 0.4: 1; **0.5: 0 missed,
  29 on the tick, 15 one off**; 0.6 and later: 15+ one tick early; 1.0
  (end): 28 early. 175.6 / 207.8 are the radii inside the ranges that miss
  nothing at 0.5 (207.4 misses `boostpad_big_dx195`).
- Respawn ✅ 4 s / 10 s ±1 tick (the game's timer lands on a frame): small
  480 ticks (`boostpad_small_respawn`), big 1199 (`boostpad_big_respawn`).

**Results.** physcmp one step, pickup ticks against the game over every
boost-tracked recording (44 pickups):

| | on the game's tick | 1 tick off | 2–6 off | missed or extra |
|---|---|---|---|---|
| main | 3 | 6 | 19 | 20 |
| #47 | 28 | 16 | 0 | 0 |

| test (run 172410) | game | main | #47 |
|---|---|---|---|
| `boostpad_small_dx0` / `_dx100` | 266 / 269 | 268 / 272 | 266 / 269 |
| `boostpad_small_dx130` / `_dx140` | 272 / 274 | 276 / 280 | 271 / 273 |
| `boostpad_small_dx148` / `_dx160` | 275 / 276 | missed | 275 / 276 |
| `boostpad_small_fast` | 234 | 236 | 235 |
| `boostpad_big_dx150` / `_dx205` | 252 / 263 | 251 / 262 | 252 / 263 |
| `boostpad_big_dx0` / `_dx195` / `_fast`, `_dx215` / `_dx230` (none) | 245 / 259 / 266 | same | same |
| `boostpad_height_158` / `_163` (taken in the go tick) | before row 1 | again at 184 / 183 | not again |
| `boostpad_height_168` | 202 | missed | 202 |
| `boostpad_height_175` | none | none | none |
| `boostpad_full_skip` | 393 | 398 | 393 |
| `boostpad_small_respawn` (open loop) | 663 | 184, 664 | 662 |
| `boostpad_big_respawn` (open loop) | 1381 | 303 | 1381 |
| `speedflip_user_median` (×3 runs) | 412 / 414 / 412 | +4 | 0 |
| `speedflip_opt_offcenter_*` (×3 runs, 2 pads) | | both pads missed | 0 or ±1 |

`rlcal_kickoff` touch ticks (steps from go; game 260 for both off-centre
tests): on main 257 → 257 (main lacks #44's cancel lag, so its car is fast
and early anyway); on the #44–#46 branch (worktree-agent-a6260fd781d89a43f)
**274 → 260**, approach 271.9 → 258.5 (game 258.6), and open-loop end
position 190.0 → 11.0 uu (`_left_right`) and 177.7 → 36.2 (`_right_left`);
the other four kickoff tests unchanged.

Whole suite, against main a42aae0 (with #50–#56): physscore's line is
unchanged on every run (car suite 20261209-204625 and all thirteen 2026-12-10
runs), and physscore --compare finds 0 tests worse on every run; only the
boostpad and speedflip tests' boost lines change. (On the older main 21c7cc0
it flagged `speedflip_opt_offcenter_right_left` 330.9 → 331.0 uu end
position: open-loop noise in a run already 330 uu off without #44.)

`tests/rocketsim_patches.rs`: `small_pad_pickup_radius` (`dx160`, taken on
the game's tick; stock never), `pad_pickup_height_mid_tick` (`height_168`),
`big_pad_pickup_edge` (`dx205` on the game's tick, stock a tick early;
`dx215` never), `pad_respawn_under_parked_car` (480 / 1200 ticks; stock 1202
for the big pad). All four fail on stock.

**Not done:** the game's frame clock (pickups ±1 tick in game, see above);
the big-pad height and other car rotations aren't recorded.

## #50 Each wheel on the ball pushes it with a fixed impulse

**Files:** `btVehicleRL.cpp` (`updateSuspension`, `isBallContact`),
`btVehicleRL.h`, `RLConst.h` (`BTVehicle::WHEEL_BALL_PUSH_IMPULSE`).

**Change:** at the end of the suspension pass, every wheel whose ray hits the
ball applies a central impulse of 1 BT (1.667 uu/s on the 30 kg ball) along
−(contact normal). The car gets no reaction; its suspension force is
unchanged.

**Why:** the ball's velocity change on wheel-only ticks (minus gravity and
drag) is n × 1.667 uu/s along the hit normals: fit 1.00103 BT over 681
ticks, residual rms 0.007 uu/s, max 0.016. It does not depend on the
compression, on the relative velocity (pushes from 100 to 2000 uu/s give the
same), on throttle or on the wheel. It adds no spin (central: ball dw rms
0.00076 → 0.00002). Giving the car the reaction makes both worse (ball
0.10 → 0.11, car 1.29 → 1.34 uu/s rms on the ticks). The suspension's
damping stays on the car's absolute velocity: damping on the velocity
relative to the ball made the car 7.11 uu/s off instead of 1.29, and
`reset_falling_4w` resets in game while `reset_rising_4w` doesn't, which
only absolute damping gives.

## #51 The wheels' friction treats the ball as static

**Files:** `btVehicleRL.cpp` (`calcFrictionImpulses`).

**Change:** for a wheel on the ball, the brake and side friction impulses
are solved against a fixed body instead of the ball (ball velocity ignored,
no impulse on the ball).

**Why:** after #50 the car's one-step error on wheel-ball ticks lay along the
contact plane, as large as RocketSim's friction impulse and opposite to it.
Against a static body: car 1.29 → 0.66 uu/s rms over those ticks; no
friction at all: 1.34.

## #52 A wheel on the ball is never sticky

**Files:** `Car.cpp` (`_UpdateWheels`).

**Change:** `isContactSticky` is false for a wheel on the ball, so with
throttle its friction (the engine force too) takes the non-sticky scale of
the contact normal's z (NON_STICKY_FRICTION_FACTOR_CURVE).

**Why:** the engine force the game applies through ball-contact wheels is the
non-sticky fraction: 0.924 of full upright (curve 0.93 at that normal),
0.10 upside down (curve 0.1). `push_pass_throttle` car 0.00–0.02 uu/s per
tick after it.

## #53 Wheels on the ball don't start the auto-roll

**Files:** `Car.cpp` (`_PreTickUpdate`).

**Change:** the auto-roll's wheel count leaves out wheels on the ball.

**Why:** `push_pass_throttle` angular error 0.047 → 0.006 rad/s rms;
`ballhit_wheels_on_ball_throttle` 0.84 → 0 uu/s on z.

## #54 No air throttle while a wheel touched last tick

**Files:** `Car.cpp` (`_UpdateAirTorque`).

**Change:** air throttle needs `!_boostGroundGate` (#42's "no wheel touched
last tick"); it was: fewer than 3 wheels in contact.

**Why:** with 1–2 wheels on the ball the game adds no air throttle. On the
car suite (20261209-204625) it also takes 12 tests closer and none further
(the ticks around landings with 1–2 wheels down): end position mean
7.2 → 6.9 uu, `flip_diag_front_left` 9.6 → 2.2; dv rms 0.303 either way.

## #55 Wheel contact with the ball is a touch, without the extra impulse

**Files:** `Arena.cpp` (`Step`), `Car.cpp` (`_PreTickUpdate`), `Car.h`
(`CarState::wheelsOnBall`, output only), Rust `CarState::wheels_on_ball`.

**Change:** a tick with wheels on the ball sets the car's `ballHitInfo`
(valid, this tick, contact point = mean of those wheels' ray hits, no extra
hit velocity); a body hit later in the tick overwrites it. The extra hit
impulse and its 2-tick cadence are untouched.

**Why:** in game wheel contact fires Ball_TA.OnCarTouch (HitType 3) and
never Car_TA.OnHitBall; the first wheel tick's ball dv is the plain #50 push
(no extra impulse); and a body hit right after wheel contact gets the extra
impulse on its first tick, so wheel ticks don't use up the cadence
(`push_drop_wheels_200` hit 33, `_400` hit 24, as recorded). Which wheel
ticks are touches: #58.

## #56 Exact ray hit on the ball

**Files:** `btVehicleRL.cpp` (`rayCast`).

**Change:** a wheel ray that hits the ball (sphere) takes the exact
ray-sphere intersection point, normal and fraction; Bullet's
btSubsimplexConvexCast result was approximate (normals off by up to a few
degrees).

**Why:** the push (#50) and friction (#51) follow the exact normal: on the
35 tests below ball one-step 0.040 → 0.018 uu/s rms, spin 0.00015 → 0,
`ballhit_wheels_on_ball_throttle` car 0.65 → 0.29, `push_pass_upright` car
0.35 → 0.29.

## #50–#56 results

One-step rms per test (physsuite, main → patched), car / ball, uu/s:

| test | car | ball | ball on touch ticks |
|---|---|---|---|
| `push_drop_wheels_100` | 1.58 → 0.21 | 2.42 → 0.01 | 4.50 → 0.01 |
| `push_drop_wheels_200` | 1.16 → 0.26 | 2.21 → 0.01 | 4.07 → 0.01 |
| `push_drop_wheels_400` | 0.99 → 0.30 | 1.85 → 0.01 | 4.06 → 0.01 |
| `push_pass_throttle` | 1.14 → 0.24 | 1.65 → 0.01 | 3.16 → 0.01 |
| `push_pass_upright` | 4.08 → 0.29 | 1.50 → 0.01 | 3.15 → 0.01 |
| `reset_upright_4w` | 2.67 → 0.19 | 1.35 → 0.01 | 3.15 → 0.01 |
| `reset_4w_1000` | 0.70 → 0.19 | 1.55 → 0.01 | 3.16 → 0.01 |
| `reset_falling_4w` | 0.66 → 0.17 | 1.48 → 0.01 | 3.16 → 0.01 |
| other 14 `reset_*` | 0.17–0.60 → 0.13–0.21 | 0.68–1.67 → 0.01 | 1.67–3.23 → 0.01 |
| `ballhit_wheels_on_ball` | 0.28 → 0.20 | 2.67 → 0.06 | 4.83 → 0.01 |
| `ballhit_wheels_on_ball_throttle` | 3.02 → 0.29 | 3.96 → 0.07 | 5.04 → 0.01 |

What's left on the car (~0.2) is the go tick of each test. Every suite run
(car 20261209-204625; ball 20261209-221613, -221849; the 11 runs of
2026-12-10), main → patched: no test worse one step. Batch 5 ball one-step
1.329 → 0.010, open-loop position rms 42.4 → 3.4 uu; car suite dv rms 0.303
→ 0.303, end pos mean 7.2 → 6.9; 20261209-221613 ball touch 0.418 → 0.042
(`ballhit_jump` 2.08 → 0.01); 20261210-172410 ball 1.022 → 0.488
(`flipreset_dj`/`_dodge`/`_late` 1.28/1.30/0.81 → 0.01, `ballland_rolling`
car 2.96 → 0.25). One open-loop-only change: `goalpost_wall_slide_past`
end position 784 → 895 uu, a test already 650 uu off after its first segment
on main (the goal-post corner, open question above), one step identical.

Flip resets (physcmp open loop, run 20261210-174512):

| test | game | main | patched |
|---|---|---|---|
| `reset_3w_1t`, `_3w_1t_y` | reset (tick 24) | reset 24 | reset 24 |
| `reset_3w_long_x` | reset 59 | reset 55 | reset 59 |
| `reset_4w_1000`, `reset_falling_4w` | reset 31 | reset 31 | reset 31 |
| `reset_4w_fast`, `reset_4w_1t` | reset 23 | reset 23 | reset 23 |
| `reset_4w_long`, `reset_dj_4w`, `reset_jump_on_contact` | none (2 wheels at most) | reset 71 | none, 2 wheels at most |
| `reset_3w_long` | none (2 wheels at most) | reset 66 | none |
| `reset_upright_4w` | none (2 wheels at most) | reset 31 | none |
| `reset_1w`, `_2w_axles`, `_2w_fast`, `_2w_side`, `reset_rising_4w` | none | none | none |

All wheel masks per tick match the recording (e.g. `reset_4w_long` 33-69
back pair only, `reset_3w_long_x` 34-45 FL, 46-58 FL+BL, 59-63 FR+FL+BL,
64-77 FR+FL, 78-82 FR).

`tests/rocketsim_patches.rs`: `wheels_push_the_ball` (#50, #55,
`push_drop_wheels_100` rows 30 and 60), `wheel_friction_treats_the_ball_as_static`
(#51, `push_pass_upright` row 23), `throttle_on_the_ball` (#52–#54,
`push_pass_throttle` row 37).

Open questions after #56: when the game's OnCarTouch re-fires during long
wheel contact; the auto-roll with wheels on both the ball and the world at
once. Both open questions are answered by the 2026-12-10b recordings: #57 and #58
below.

## #57 Auto-roll and sticky force: the surface normal from the world wheels only

**Files:** `btVehicleRL.cpp`, `btVehicleRL.h`
(`getUpwardsDirFromWheelContacts(worldOnly)`), `Car.cpp` (`_UpdateWheels`,
`_UpdateAutoRoll`).

**Change:** the sticky force's direction and the auto-roll's "ground up"
direction average the contact normals of the wheels on the world only. A
wheel on the ball adds nothing. With no world wheel touching, the direction is
the car's up vector, as before. #53 already counted only the world wheels
to decide whether the auto-roll runs. Now it also takes its direction from
them. Was: every touching wheel's normal, the ball's included.

**Why** (`autoroll_ball_*`, run 20261210-191313, repeated in -192210):
the car leans on a resting ball, pitched 62–70°, with the back pair on the
floor and the front pair (or one front wheel) on the ball, and throttle 0,
±0.5 or 1. On the ticks with wheels on both the ball and the floor, RocketSim
missed the game by a fixed amount whenever throttle was non-zero: (game −
RocketSim) ≈ (0, −4.2, 0) uu/s and −0.46 rad/s about x per tick (one wheel on
the ball: −2.1 uu/s, −0.31 rad/s). Both parts are needed. One-step rms on the
clean mixed ticks (session-2026-12-10b.md):

| variant | `lean_05` dv / dav | `lean70` | `onewheel` | `off20` |
|---|---|---|---|---|
| #53 (before) | 4.32 / 0.555 | 4.82 / 0.593 | 2.07 / 0.421 | 2.97 / 0.508 |
| auto-roll normal from world wheels only | 3.68 / 0.001 | 3.47 / 0.001 | 1.68 / 0.001 | 2.49 / 0.001 |
| sticky normal from world wheels only | 0.73 / 0.555 | 2.47 / 0.593 | 0.44 / 0.421 | 0.55 / 0.508 |
| **both (this patch)** | **0.02 / 0.001** | **0.02 / 0.000** | **0.03 / 0.001** | **0.03 / 0.001** |

Turning the auto-roll off whenever a wheel is on the ball is worse (`lean_05`
3.92 / 0.562).

## #58 A wheel touch fires only on a new wheel, 18+ ticks after the last touch

**Files:** `Arena.cpp` (`Step`, the #55 wheel touch), `Car.cpp`
(`_PreTickUpdate`), `Car.h` (`Car::_newWheelOnBall`), `RLConst.h`
(`WHEEL_BALL_TOUCH_MIN_TICKS` = 18).

**Change:** #55's wheel touch (setting `ballHitInfo`) now happens only on a
tick when a wheel starts touching the ball, meaning its `wheelsOnBall` bit
was clear the tick before. It also needs at least 18 ticks since the car's
last touch (`ballHitInfo.tickCountWhenHit`), or no valid touch yet. A join
inside the wait never fires later. Wheels leaving and continuous contact
never fire. Body hits are unchanged: they set `ballHitInfo` on every contact
tick, as `Car_TA.OnHitBall` fires. Was (#55): every tick with a wheel on the
ball.

**Rule found** (`touchcad_*`, 41 tests in run 20261210-191313 and the
repeats in -192210; then every wheel join in every run that records
`wball_mask`, from 20261210-174502 on):

- `Ball_TA.OnCarTouch` fires on a wheel join (a new bit in `wball_mask`) if
  at least 18 ticks have passed since the car's last OnCarTouch. Joins 1–17
  ticks after it never fired: `join13`–`join17`, `xjoin14`, `xjoin16`,
  `seq_12_15`, `seq_13_17`, `gap15`, and the first joins of the `seq_`
  tests. Joins 19 or more ticks after it always fired: `join19`–`join28`,
  `xjoin20`/`24`/`31`, `gap19`–`gap30`, and every second join of `seq_`.
- Exactly 18 ticks fired in 5 of 6 cases: `join18` ×2, `seq_17_23` ×2, and
  `body_after` in the repeat but not in its first run. Over all 172 joins
  after go, "fire at ≥ 18 ticks" matches 171. The one miss isn't a
  game-time threshold. The frame time (`t_s`) across the 18-tick cases
  overlaps: 0.149048 s fired (`body_after`, repeat) and 0.149597 s didn't
  (`body_after`, first run). So the boundary is 18 ticks, and the miss is
  probably float rounding at exactly 0.15 s in the game's timer, which isn't
  recorded (`rb_time` is 0).
- The wait counts from the last touch that fired, not the last join:
  `seq_13_19` (13 no, then 19 yes), `seq_17_23` (18 yes, then 7 no),
  `seq3_1_20_25`.
- Continuous contact never re-fires: `cont_ontop` has 163 ticks of contact,
  `cont_frontaxle` 70 ticks after its touch.
- Body contact: `OnHitBall` (`hit_n`) fires on every tick of contact, but
  `OnCarTouch` only on the episode's first tick (`touchcad_body_drop` rows
  266–269: `hit_n` on all 4, `touch_n` on 266).

**Open:** does a body hit restart the wheels' 18-tick wait? No recording has
a wheel join less than 18 ticks after a body hit. The only join after a body
hit is `dribble_air_nose`, run 20261210-174647, 54 ticks later; it fired.
RocketSim can't set one up either, because the body hit throws the ball off
the wheels. The patch lets a body hit restart the wait, since it sets
`ballHitInfo`. If the game's timer only counts `OnCarTouch`, a body contact
longer than one tick would start the wait from its first tick, not its last.

**Measurement fix (physcmp only):** RocketSim's wheel rays run before the
Bullet step, against the broadphase bounds of the last step. physcmp's first
tick therefore missed a ball that was already under the wheels at go: the
`autoroll_ball_*` tests had 2 wheels instead of 4 and no push. physcmp now
runs one tick with the car parked far away to move the ball's bounds, then
puts everything back. The car also starts with the recorded `wball_mask` as
its wheels on the ball, so a contact that was there from the settle doesn't
count as new. This changes only the first tick of tests with wheels on the
ball at go. Every number below uses it on both sides.

## #57–#58 results

physsuite, main (8d3124c) → patched, both with the physcmp fix. Car one-step
dv rms / dav rms, end position mean:

| run | before | after |
|---|---|---|
| 20261210-191313 (`touchcad_*`, `autoroll_ball_*`) | 0.643 / 0.0653, 48.9 uu | **0.290 / 0.0062, 4.3 uu** |
| 20261210-192210 (repeats) | 42.873 / 0.4338, 49.5 uu | 42.870 / 0.4300, 27.2 uu |
| the other 16 runs (car suite 20261209-204625, ball runs 20261209-221613, -221849, 20261210-172247 to -192021) | | identical, every test |

End position, before → after: `touchcad_cont_lean` 1097 → 12.9 uu,
`autoroll_ball_lean_1` 403 → 17.3, `_onewheel_1` 240 → 21.0, `_lean_05` 134 →
2.0, `_lean66` 133 → 6.6, `_lean70` 140 → 14.3, `_off20` 80 → 3.7,
`_lean_rev05` 68 → 3.9. Worse: `autoroll_ball_lean_0` (no throttle, so no
auto-roll) 0.5 → 0.9 uu, with one-step dv 1.30 → 1.04 and dav 0.035 → 0.038.

Ball one-step: `autoroll_ball_*` 0.84–1.62 → 0.10–0.18 uu/s (dw 0.024 →
0.002). No ball test is worse one-step except one tick of
`autoroll_ball_onewheel` in -192210. That test starts with the body on the
ball, and a body-hit tick there goes from dw 0.046 to 0.510 rad/s, while its
dv improves from 6.08 to 5.66.

Touch ticks: tests whose one-step RocketSim touch ticks equal the game's
`hit_n`/`touch_n` ticks.

| run | before | after |
|---|---|---|
| 20261210-191313 | 0 / 50 | 46 / 50 |
| 20261210-192210 | 27 / 50 | 45 / 50 |
| 20261210-174512 (`reset_*`, `push_*`) | 3 / 29 | 29 / 29 |
| 20261210-172410 | 3 / 7 | 7 / 7 |
| 20261209-221613, -174647, -174502, -191224 | 24/25, 46/47, 0/1, 1/2 | all |

The touch ticks that still differ:

- In `touchcad_body_after` (first run), RocketSim fires the 18-tick join the
  game didn't.
- In `touchcad_seq_14_19` and `_seq_17_23`, physcmp's one step sees the
  first wheel contact a tick late. The ball is set to the recorded state
  between ticks, and the stale broadphase bounds hide it from the rays; open
  loop gets the tick right. In `_seq_17_23` the late first touch then shifts
  the second.
- The two-car `fifty*` runs and the body-on-ball start of
  `autoroll_ball_onewheel*` also differ, but that isn't the wheel rule.

`tests/rocketsim_patches.rs`: `auto_roll_and_sticky_normal_from_world_wheels`
(#57, `autoroll_ball_lean_05` rows 2 → 3) and `wheel_touch_cadence` (#58: a
first contact fires; a join 18 or 40 ticks after the last touch fires; 17 and
1 don't; continuous contact doesn't). `step_on_ball` now clears the warm-up
tick's wheels and touch, so its tick is a new contact.

Still open 🧪: `autoroll_ball_lean_0` (no throttle). Ticks 184–190 match to
0.01 uu/s, but on ticks 191–212 RocketSim is 2–3 uu/s off. It falls toward
the ball faster (vz −7.0 against −4.9 at tick 191) and has a roll rate of
about 0.09 rad/s about world y that the game doesn't. This starts on the tick
the car's vertical velocity turns negative. These variants left it unchanged
or made it worse:

- no brake on the ball wheels: dv 1.04 → 1.51;
- no side friction on the ball wheels: unchanged;
- ball wheels sticky: 4.41;
- floor wheels sticky with no throttle: unchanged.

With the side friction ruled out, it is probably the suspension or the brake
on the ball wheels as the car settles onto the ball.

## Ball against the world (#59–)

Measured on runs 20261210-191529 (117 `frame_*` goal-frame tests),
20261210-191751 (51 `ramp_*` back-wall ramp tests), 20261210-172247
(`ball_backwall_ramp_*`) and 20261210-174647 (`post_*`, `spin_*`), all
ball-only and deterministic in game. The game's contact normal on each
bounce tick comes from the ball's velocity and spin change: with the impulse
J at the contact point (centre − R n), Δω = −(2.5/R) n × J, so the friction
part is J_t = 0.4 R (n × Δω) and the normal is the direction of Δv − J_t
(after gravity and drag). The scripts are diagnostics, not committed; the
`ballstep` binary steps a lone ball from given states for the same check.

How RocketSim resolves the ball against the world (RocketSim's own change to
Bullet, `convertContactSpecial`): every ball-world contact point of the tick
is marked "special" and they are solved as one contact along the **mean of
their normals**, at the mean distance, with the ball's world restitution and
friction. The meshes are not the problem: the game's normals on the goal
post and crossbar are exactly such means (post front corner at +15 to +30 uu
outside the post line: (−0.187, −0.982), the mean of three points on the
front face and one on the 45° chamfer; crossbar on the bar line: (−0.924,
−0.383), front face and chamfer 1:1), and on 29 of the 53 `frame_post` bounce ticks
RocketSim's mean normal is the game's to 0.1°.

## #59 The ball's averaged world-contact normal is a unit vector

**Files:** `libsrc/bullet3-3.24/BulletDynamics/ConstraintSolver/btSequentialImpulseConstraintSolver.cpp`
(`convertContactSpecial`).

**Change:** the mean normal is normalized before the contact is set up.

**Why:** the mean of unit normals at an angle is shorter than 1 (cos 22.5° =
0.92 for a face and a 45° chamfer). Bullet's contact setup takes the normal as
unit length: the restitution comes out the same, but the friction direction is
`v − n (n·v)`, which with a short n keeps part of the normal velocity, and the
lever arm is `−distance · n`. The friction then pushed the ball along its
slide and spun it the wrong way. `frame_post_p15_1500` tick 93 (ball at the
post's front corner, 1488 uu/s): game v (−359.3, −824.3, −65.0), spin z
−2.18; stock RocketSim (−492.0, −799.1, −109.2), spin z +1.40; #59
(−359.3, −824.3, −65.0), −2.18. Flat bounces (one face, unit mean) don't
change.

One-step ball dv per tick (uu/s): rms over all ticks / median and max of each
test's worst tick, every RLCal run with a moving ball (1061 tests):

| group | n | before | #59 |
|---|---|---|---|
| `frame_post` | 61 | 27.8 / 87.4 / 1207 | 20.6 / **0.0** / 859 |
| `frame_bar` | 50 | 63.7 / 182.6 / 2068 | 62.7 / 145.6 / 2079 |
| `frame_corner` | 16 | 39.6 / 270 / 624 | 42.3 / 255 / 733 |
| `post_*` (run -174647) | 13 | 19.0 / 96.3 / 653 | 26.2 / 2.2 / 942 |
| `ramp_air` | 17 | 12.1 / 0.0 / 372 | 11.1 / 0.0 / 374 |
| `ramp_diag` | 6 | 36.0 / 120 / 669 | 35.6 / 87.2 / 663 |
| `ramp_roll` | 35 | 25.7 / 144 / 401 | 25.8 / 144 / 401 |
| `ramp_side` | 3 | 0.03 / 0.1 / 0.5 | 0.01 / 0.0 / 0.0 |
| `ball_backwall_ramp_*` | 2 | 21.2 / 289 / 325 | 20.8 / 282 / 313 |
| `spin_*` | 8 | 2.73 / 0.0 / 79 | 0.01 / 0.0 / 0.0 |
| `ballhit_*` | 18 | 0.48 / 0.0 / 38 | 0.06 / 0.0 / 4.8 |
| all 1061 | | 34.5 / 3.8 / 3701 | 34.3 / 0.2 / 3701 |

33 tests go from > 1 uu/s to exact (< 0.05), among them `frame_post_p0_*`,
`_p15_1500/2500`, `_p30_*`, `_p60_3500`, `post_edge_3500`, `spin_hit_side*`
(79 → 0.0: the ball spun into the wall rolled off the floor-wall edge),
`ramp_air_x2000_z130/z175`, `ramp_diag_x1000/x1300`,
`ballhit_boost_2200_off35` (38 → 0.2). 79 tests improve by more than 1 uu/s
and 51 get worse (25 of those by less than 15): all of those are bounces
where RocketSim already has a different set of contact points from the game's
(below), so its mean normal was wrong before and the friction error happened
to offset part of it. The worst: `post_bar_3500` 653 → 942, `frame_bar_p0_*`
470 → 647 (2500), `frame_corner_x30_z30_*`. Car suite unchanged to the last
digit (runs 20261209-204625, 20261210-172410, -174512, -191313).

`tests/rocketsim_patches.rs`: `ball_frame_contact_normal_is_unit`
(`frame_post_p15_1500` tick 93, `frame_post_p0_2500` tick 89).

### Still open: which contact points the game averages 🧪

The remaining frame and ramp errors are all ticks where the set of points in
RocketSim's mean differs from the game's (Bullet keeps at most 4 points per
manifold, one manifold per mesh piece; 1–42 contact callbacks per bounce).
Tried, measured on the same runs (one-step, physcmp):

- (Applied with a tie rule in #61.) Bullet's stock manifold point merging
  for ball-world contacts (RocketSim's `getCacheEntry` returns −1 for
  everything but car-world contacts, #12):
  `ramp_air` and `ramp_diag` go to 0.00 on every test (from 12/36 rms),
  `frame_post` rms 20.6 → 13.2, but `frame_bar` median 146 → 368,
  `ramp_roll` max 401 → 1113, `post_*` 26 → 36 rms. Not applied. On the
  crossbar at x = 0 (the seam between two goal-half meshes) RocketSim then
  keeps a bottom-face point whose normal `btAdjustInternalEdgeContacts` snaps
  to (0, 0, −1); the game's bounce there is the pure chamfer normal.
- Without `btAdjustInternalEdgeContacts` for the ball: far worse everywhere
  (`frame_post` rms 85, `ramp_side` 17 from 0.01).
- The game's own collision meshes from Stadium_P (UModel export of
  `FieldCollision_Standard`, placed with the map's actor table): the same
  triangles as the dumped meshes (983 per goal half, every triangle matched),
  in another order. The map also places full-width pieces (`Goal_STD_Collision`
  1966 triangles, `Field_STD_Collision_SideBot/SideTop`) beside the halves
  the dumper captured. Built into .cmf (gitignored, never committed) and
  loaded instead, both sets match the game worse (frame_bar rms 388/347 vs
  438, frame_corner 693/676 vs 309, ramp 152/140 vs 106 on a one-tick
  `ballstep` check): the triangle order changes which 4 points survive, and
  the dumped order is the closer one.
- Rules over the raw contact callbacks (all points, penetrating only, merged
  by position or normal, adjusted or raw normals): none beats RocketSim's own
  manifold (it gets 57 % of frame bounces within 1°, the best rule 28 %).

Next: the game's manifold handling, from Bullet 2.x's `btPersistentManifold`
and RL's contact-added callback (which points are kept and merged), checked on
the crossbar seam (`frame_bar_m60_2500`, x = 0 vs `frame_bar_x500_m60_2500`)
and the rolling ramp ticks (`ramp_roll_x1100_3000` tick 116).

## #61 Ball-world contacts merge per point; a vertex contact takes the later edge

Files: `btPersistentManifold.cpp` (`getCacheEntry`), `btInternalEdgeUtility.{h,cpp}`
(new flag `BT_TRIANGLE_RLCAL_LAST_NEAREST_EDGE`), `Arena.cpp` (passes it for
the ball's world contacts only). Builds on #59; answers part of its "Still
open".

Which points the game averages, found on the crossbar:

- **One point per place, not one per triangle.** Where the ball touches an
  edge or vertex, every triangle sharing it reports the same contact point.
  RocketSim kept all of them (`getCacheEntry` returned −1 for everything but
  car-world, #12), so a vertex shared by 4 triangles weighed 4×. With stock
  Bullet's merge (new point within the breaking threshold of an existing one
  replaces it) the game's normals come out: `ramp_air` and `ramp_diag` go
  exact. Old-tick points never matter here (merging only against points from
  earlier ticks changes nothing), so this is all within one tick.
- **A vertex contact takes the later of its two edges.** A contact exactly
  at a vertex is at distance 0 from both edges meeting there;
  `btAdjustInternalEdgeContacts` clamps the normal against the nearest edge
  only, and on the tie stock Bullet picks the first (`<`). With the merge
  alone, at the seam between the two goal-half meshes (x = 0, where there is
  no internal-edge info across the meshes) the merged points keep the wrong
  edge and the bounce misses by 200–900 uu/s. Taking the last tied edge
  (`<=`) makes all three seam/bar checks exact (below). Cars keep stock `<`:
  applied to them it moves `half_flip` (one-step dv rms 0.30 → 7.2).

Game vs RocketSim on single ticks (fresh arena, one step, uu/s):

| tick | game v (y, z) | before | after |
|---|---|---|---|
| `frame_bar_m30_1500` t93, x = 0 seam (front face + bevel 1:1, 22.5°) | −565.13, −739.39 | wrong mix | −565.14, −739.39 |
| `post_bar_2000` t221, x = 0 seam (22.5°) | −764.23, −969.83 | wrong mix | −764.25, −969.83 |
| `frame_bar_x500_m60_2500` t89, x = 500 (pure bevel, same as x = 0) | 194.61, −1637.47 | −184, −355 | 194.57, −1637.48 |

Ball one-step, every ball test (441, physcmp `--ticks`), dv rms / median of
worst tick / max worst tick:

| group | n | before (#59) | after |
|---|---|---|---|
| frame_post | 61 | 20.63 / 0.0 / 859 | 13.24 / 0.0 / 859 |
| frame_bar | 50 | 62.73 / 145.6 / 2078 | 17.47 / 0.0 / 578 |
| frame_corner | 16 | 42.26 / 254.7 / 733 | 49.56 / 313.0 / 732 |
| post_ | 13 | 26.16 / 2.2 / 942 | 8.08 / 0.0 / 315 |
| ramp_air | 17 | 11.06 / 0.0 / 374 | 0.01 / 0.0 / 0 |
| ramp_diag | 6 | 35.59 / 87.2 / 663 | 2.68 / 0.0 / 72 |
| ramp_roll | 35 | 25.78 / 144.4 / 401 | 29.44 / 114.3 / 1113 |
| ball_backwall_ramp | 2 | 20.81 / 281.6 / 313 | 21.82 / 220.0 / 440 |
| ramp_side, spin_, ballhit_, other | 241 | unchanged | unchanged |
| all | 441 | 43.18 | 40.62 |

Worst tick per test: 89 better, 17 worse, 62 to exact. Best:
`frame_bar_m80_3500` 2078 → 578, `post_bar_3500` 942 → 46, `frame_bar_p0_3500`
906 → 30, `ramp_diag_x1150` 663 → 0. Worse (the trade-off, not hidden):

| test | before | after | from |
|---|---|---|---|
| `ramp_roll_x1100_3000` | 325 | 1113 | merge |
| `frame_corner_x60_z60_2500` | 64 | 706 | tie rule |
| `frame_corner_x45_z45_2500` | 241 | 587 | |
| `frame_bar_p30_3500` / `_2500` / `_1500` | 70 / 213 / 128 | 374 / 401 / 241 | merge |
| `frame_corner_x60_z60_1500` | 65 | 368 | |
| `frame_corner_x20_z60_2500` | 0 | 247 | tie rule |
| `ball_backwall_ramp_roll` | 250 | 440 | |
| `frame_corner_x15_z15_2500` | 217 | 352 | |

Car suite (physsuite, runs 20261209-204625, 20261210-172410, -174512,
-191313): unchanged to the last digit.

Tried and rejected on the same runs: Bullet 2.82's sphere-triangle edge test
(last edge in the capsule, not the nearest point; `frame_post_p15/p30_3500`
0 → 934), dropping vertex contacts, keeping only the deepest point, keeping
the first of merged points (seam misses again), a flat-edge-wins tie rule
(71 better / 34 worse), pre-2.78 `btAdjustInternalEdgeContacts` that clamps
against every near edge (`frame_bar` rms 129, `post_bar_3500` 2641), joining
the goal halves into one mesh (fixes the seam, breaks `ramp_side` and
`frame_bar_m30_1500`), other merge thresholds (0.05–3 uu: no change on the
key ticks), triangle winding or vertex order rotations (worse or the same).

`tests/rocketsim_patches.rs`: `ball_crossbar_contacts_merge_per_point` (the
three ticks above).

### Still open after #61 🧪

- Corners (`frame_corner_x60_z60_2500` t89): the game's normal fits
  (−0.501, −0.779, −0.377); with the stock (first) tie the merged mean is
  (−0.509, −0.784, −0.354), close; the last-edge tie snaps triangle 253 to
  the post's side face (−0.995, 0, −0.101) and 251 to (−0.621, −0.707,
  −0.338), mean (−0.614, −0.625, −0.482). So the game's tie choice is not
  simply first or last edge; it may depend on the triangle's vertex order
  in the game's own (Bullet 2.x) mesh, which the dumped mesh may not keep.
- `ramp_roll_x1100_3000` t116: the ball touches 27 facets of the curved ramp
  about 9 uu deep; the game's normal fits (−0.071, −0.811, 0.580). No mean
  over all, penetrating-only or depth-weighted points matches; several
  3-point subsets do. Unresolved.
- `frame_bar_p30_*`: worse with the merge; not examined tick by tick.

## #62 A wheel ray doesn't see a surface within 17.08 uu of the hardpoint

**Files:** `btVehicleRL.cpp` (`rayCast`), `RLConst.h`
(`BTVehicle::WHEEL_RAY_MIN_DIST` = 17.0796).

**Change:** a wheel ray's hit closer to the hardpoint than 17.0796 uu is
dropped and the rest of the ray cast from there. Was: any hit from the
hardpoint on.

**Why:** in `rp_pulsar_7029` (run 20261224-191930, row 4) a front wheel's ray
met the ball at 13.3 uu and the game has no contact there; RocketSim's extra
wheel put the ball 74 uu/s off in one step. `raymin_*` (runs 20261224-193203,
-193254, -193330) place the ball or the floor at a set distance: nothing counts
up to 17.078, everything from 17.080, the same for front and back wheels, and
for ball and floor.

17.0796 is half the Octane's 36.1591 uu hitbox height less 1 uu, so the ray
probably starts 1 uu inside the bottom of the hitbox. That reading is a guess
🧪: only the Octane was measured, and the constant is used for every car.

**Before → after:** of 1209 recordings, 23 change, 21 of them `raymin_*`. One
step, car / ball, uu/s rms: `rp_pulsar_7029` 4.08 → 0.63 / 15.5 → 0.01;
`goalpost_wall_slide_past` (2026-12-10, no ball) 10.16 → 0.48.

**Still open:** five `raymin_*` tests whose ball starts deep inside the car
(`b_600`, `f_400`, `f_800`, `f_1100`, `f_1240`) keep a ball error of 8–14 uu/s
that isn't the wheels'.

`tests/rocketsim_patches.rs`: `wheel_ray_minimum_distance`,
`wheel_deep_in_the_ball_is_not_in_contact`.

## #63 Every body's state is rounded each tick

**Files:** `Math.{h,cpp}` (`QuantizeBodyState`), `Ball.cpp` and `Car.cpp`
(end of `_FinishPhysicsTick`).

**Change:** after a tick's velocity limits, positions are rounded to 0.01 uu,
velocities cut toward zero to 0.01 uu/s with 0.001 added back, and spins cut to
0.0001 rad/s with 0.00001 added back. Less than one step is 0. Was: full float
precision.

**Why:** the ball in replays lost speed faster than RocketSim's (1.6 uu/s in
194 ticks). Cutting takes about 0.47 uu/s per second off each axis whatever the
speed, which one-step errors (0.01) hide. In the recordings (2026-12-10 on):

| state | rule | exact |
|---|---|---|
| ball velocity in flight, 54,973 ticks | damp, gravity, cut + 0.001 | 99.6% xy, 99.7% z (no rounding: 47%, 25%) |
| car velocity in flight without input, 23,846 | gravity, cut + 0.001 | 99.8% |
| ball / car position | round | 99.4% / 99.8% |

Every recorded velocity ends in 1 thousandth and every spin in 1e-5, and the
smallest nonzero ones are 0.011 and 0.00011. For spin only the digits were
checked, not the rule tick by tick 🧪.

**Before → after:** all 1209 recordings, open loop (errors at the end, medians):
car position 0.9 → 0.1 uu, velocity 1.3 → 0.2 uu/s; ball position 1.9 → 0.95
uu, velocity 3.8 → 3.2 uu/s. One step: none worse. Open loop, 554 recordings
end with a better car position and 200 with a worse one. The two largest ball
changes looked at (`rp_bot_9479`, a graze; `fifty2_pin_2000`, a pinned 50/50)
have the same one-step errors as before; the rest weren't looked at one by one.

`tests/rocketsim_patches.rs`: `state_is_rounded_every_tick`. In
`tests/recording.rs`, re-simulating from mid-recording is now exact to a few
rounding steps, not to 1e-3 uu/s.

## #64 In the air, boost's full throttle comes one tick late

**Files:** `RocketSim/src/Sim/Car/Car.cpp` (`_UpdateAirTorque`). Refines #4.

**Change:** BOOST_ACCEL_AIR (3175/3) is the ground rate (2975/3) plus a full
air throttle (200/3). That throttle is now set by last tick's boost: on the
first boosting tick it is still the stick's, and it stays full for one tick
after boost ends.

**Why:** `rp_double_reset` (run 20261224-200250) boosts in short taps with the
throttle partly held. Acceleration along the nose, uu/s per tick:

| tick | stick throttle | game | before | after |
|---|---|---|---|---|
| first boosting tick | -0.1575 | 8.175 | 8.82 | 8.18 |
| first boosting tick | 0.8583 | 8.739 | 8.82 | 8.74 |
| boosting | any | 8.81 | 8.82 | 8.82 |
| first tick after | 0.9685 | 0.554 | 0.538 | 0.556 |

**Before → after:** 17 of 1210 recordings change; no segment's one-step error
gets worse. Summed over segments: `rp_double_reset` 12.81 → 5.97 uu/s (most of
the rest is its first segment), `aerial_air_roll` 0.16 → 0.02,
`aerial_pitch_yaw` 0.15 → 0.02, `aerial_boost` 0.06 → 0.03.

`tests/rocketsim_patches.rs`: `air_boost_throttle_lags_a_tick`.

## Dodge timing (#44–)

Fitted on the 2026-12-10 recordings (runs 20261210-172247 speedflips,
-172410 batch 2, -173425 its repeat, -173802 re-recorded `stall_*` and
`flipwindow_air_nojump*`); see calibration/tests/SESSION_NEXT.md.

## #44 Flip cancel: none for the dodge's first 5 ticks, by the unscaled stick

**Files:** `RocketSim/src/Sim/Car/Car.cpp` (`_UpdateAirTorque`); input path
`src/input/mod.rs` (`rl_dodge_controls`, new `flipping` argument) and its
callers.

**Change:**

- RocketSim: the cancel (pitch torque × (1 − |pitch|) when the stick opposes
  the dodge) only acts once the flip time before the tick is 5 ticks
  (`RLCAL_FLIP_CANCEL_DELAY`, 5/120 s): the press tick and the 4 after it get
  the full flip torque whatever the stick says. Was: from the press tick.
- Input path: while RocketSim's car is flipping (`is_flipping` after the last
  tick), the trainer hands it pitch = the unscaled stick (−DodgeForward)
  instead of the sensitivity-scaled pitch. During a flip RocketSim uses pitch
  only for the cancel (pitch torque is locked, pitch damping is full), so
  nothing else changes.

**Rule found** (per physics tick; D is the dodge press tick, angular rates in
the car's frame):

- Lag: 5 ticks, D to D+4; the first cancelled tick is D+5, whether the stick
  goes back on D+1 (`flipcancel_front_1`: +1.866, +1.821, +1.777, then the
  5.5 rad/s cap through D+4; damping only, −0.132, from D+5), D+2
  (`flipcancel_front_2`, `diagcancel_fr_2`) or D+4 (`flipcancel_front_4`,
  `flipcancel_back_4`, `diagcancel_fl_roll`: still no cancel on D+4).
- It is tied to the dodge (the flip time, `dodge_t`, which counts from the
  press: 5/120 s before tick D+5); in the air the two are the same tick.
- Not latched: after the lag the stick is read every tick
  (`flipcancel_front_8` cancels on D+8, the tick the stick goes back).
- Pitch only: the roll part of a diagonal dodge keeps its full torque through
  and after the cancel (`diagcancel_fr_2`/`_6`: at D+5 pitch −0.654, roll
  rate still growing), and yaw/roll air control is live during the lag
  (`diagcancel_fr_2` releases yaw on D+2: yaw rate falls on D+2).
- The cancel's strength is 1 − |DodgeForward|, the unscaled stick: the
  `speedflip_opt_*` cancels hold pitch 0.6842 (aerial sensitivity 1.35, so
  RocketSim's pitch was 0.924). From D+5, `speedflip_opt_center_left`'s
  one-step pitch/roll rate errors are −0.19/+0.16 rad/s per tick with
  1 − 0.924, 0.000/0.001 with 1 − 0.6875 (the DodgeForward byte, −88/128).

**Before → after** (one-step dav rms of the segment after the dodge):
`flipcancel_front_1` 0.279 → 0.000; `flipcancel_front_4`, `flipcancel_back_4`
0.014 → 0.000; `diagcancel_fr_2` 0.254 → 0.022; `speedflip_opt_*` group 0.328
→ 0.071 (end position mean 566 → 104 uu). Per group, every run (main →
#44): `speedflip` (-172247) dav 0.3277 → 0.0705; `diagcancel` 0.0588 →
0.0058, `flipcancel` 0.1342 → 0.1266, `zapdash` 0.2315 → 0.1225 (-172410 and
-173425 alike). No group changes on any other run; dv rms unchanged
everywhere. What's left in `flipcancel_*` is the landing segment (body on the
floor, 0.435), not the flip.

rlcal_kickoff, touch tick RocketSim / game (main → #44):
`speedflip_user_median` 306 → 305 / 305, `speedflip_opt_center_left` 296 →
309 / 310, `speedflip_opt_diag_*` 227 → 235 / 236. `speedflip_opt_offcenter_*`
257 → 274 / 260 is boost, not the flip: the game picks up the small pad at
(0, −2816) with the car's centre 171 uu from it (in the air, z 88), RocketSim
(radius 144) passes 151 uu away and runs dry 10 ticks later; on main its
other path took the pad. That's the boost-pad mismatch in SESSION_NEXT.md.

`tests/rocketsim_patches.rs`: `flip_cancel_waits_five_ticks` (the
`flipcancel_front_1` pitch rates). `src/input/mod.rs`:
`flip_cancel_reads_unscaled_stick`.

### #44 amendment (input path only): the dodge press keeps that tick's air control

**Files:** `src/input/mod.rs` (`flip_press_controls`, used by
`rl_dodge_controls`). No RocketSim change.

**Change:** on a dodge press the trainer replaced pitch/yaw/roll with RL's
unit direction (−f, r, 0) so RocketSim would dodge the game's way; that
dropped the tick's yaw and roll air control (RocketSim applies air control on
the press tick since #5). Now it keeps the player's yaw and roll and picks
pitch so that RocketSim's (−pitch, yaw + roll) points along RL's direction
(pitch torque is locked while flipping, so pitch only steers the dodge);
where that would need |pitch| > 1, or RocketSim would zero or not flip it, it
keeps roll alone (yaw = r − roll), and failing that the old unit direction.

**Why:** `speedflip_opt_center_left` presses with roll −1 held: the game's
roll rate grows 1.217 rad/s on the press tick, RocketSim's 0.901 (one-step
error 0.32, the full air-roll torque; yaw 0.11). With the patch 0.002.

Per group (after #44 → with this): run 20261209-204625 `dodgeroll` dav
0.0446 → 0.0054, `dodgerollsens` 0.0406 → 0.0284, `dodge` 0.0028 → 0.0012,
`dodgedz` 0.0024 → 0.0011, `flip` 0.0028 → 0.0023 (whole run 0.0168 →
0.0108); -172247 `speedflip` 0.0705 → 0.0054; -172410/-173425 `diagcancel`
0.0058 → 0.0015. Nothing worse; dv unchanged. Touch ticks (RocketSim /
game): `speedflip_user_median` 305 / 305, `speedflip_opt_center_left` 309 /
310, `speedflip_opt_diag_left_left` 235 / 236, `_diag_right_right` 236 / 236;
landing ticks now all within 1 (center 231 / 231, was 189 on main). The
remaining tick comes from the boost pads (RocketSim picks up the
(0, −4240) pad 4 ticks late, 416 vs 412) and 1-wheel landing contact
(0.56 uu/s per tick), not the dodge: the flight matches to 0.7 uu open loop
from the press to the landing.

`src/input/mod.rs`: `rocketsim_reaches_rl_dodge` (speedflip press).

## #45 Flip window: checked before this tick's timer step

**Files:** `RocketSim/src/Sim/Car/Car.cpp` (`_UpdateDoubleJumpOrFlip`).

**Change:** a dodge or double jump is allowed if the time since the jump
ended, as of the start of the tick, is under 1.25 s (`DOUBLEJUMP_MAX_DELAY`).
RocketSim added this tick's 1/120 s first and then compared, so its window
closed one tick early. `airTimeSinceJump` itself (and `HasFlipOrJump`,
which reads it after the tick) is unchanged.

**Rule found:** it's the order of the timer update, not `<` vs `<=` nor when
the timer starts. The game's jump component deactivates on the tick its
jump ends (after 24 ticks held, or the 3-tick minimum) and its inactive time
(`jump_idle_t`) then counts exactly as RocketSim's `airTimeSinceJump` does:
both are 1/120 s on the row after the jump's last tick. On the row before
the edge dodge (`flipwindow_hold_174`, `flipwindow_ceiltap_153`) the game's
`jump_idle_t` is 1.25 (150 ticks: 1.2499992 in float, so `<` and `<=` agree),
and the dodge works; one tick later (`_175`, `_154`) it is 1.2583 and the
press does nothing, while `has_flip` already went to 0 on that row. The
double jump has the same window (`flipwindow_dj_174`).

**Before → after:** every `flipwindow_*` test's flag ticks (jumped,
dodged, has_flip, flipping) now match the game's. Group `flipwindow` (runs
-172410 and -173425): one-step dv rms 30.33 → 1.00 uu/s, dav 0.129 → 0.022,
end position mean 37.5 → 2.2 uu. What's left (`flipwindow_hold_173` 6.7)
is the car's landing after the flip. No other group changes on any run.

`tests/rocketsim_patches.rs`: `flip_window_edge` (174/175 after a full jump,
153/154 after a one-tick jump off the ceiling).

## #46 Jump presses read last tick's wheel contact; a jump clears on landing

**Files:** `RocketSim/src/Sim/Car/Car.cpp` (`_UpdateJump`,
`_UpdateDoubleJumpOrFlip`).

**Change:**

- A jump press starts a ground jump only if the car had 3+ wheels in contact
  before the tick (`_prevNumWheelsInContact`) and hasn't jumped since it last
  landed. It is a dodge or double jump only if it had fewer than 3 then. Was:
  this tick's contact (`isOnGround`), which the suspension updates before
  the jump.
- `hasJumped` (and `jumpTime`) clear only on landing: 3+ wheels this tick,
  fewer last tick. Was: whenever on the ground and 0.05 s past the jump's
  minimum time (`JUMP_RESET_TIME_PAD`, which the original code marked as
  approximate).
- The air timers still follow this tick's contact. The on-ground reset of
  `hasDoubleJumped`, `hasFlipped`, `airTime`, `airTimeSinceJump`, `flipTime`
  is the same, but now runs after the press decision, not before it.

**Why (the wall-jump investigation):** this was not physcmp. Its per-tick
contact reset (#8 gates) only seeds RocketSim's own previous-tick contact,
which one step carries from RocketSim's state. With that state the
recordings still disagree, in two ways:

- `walldash_up_x3`, tick 208, the second press 6 ticks after the wall jump:
  the game's row 208 has 4 wheels on the wall (the contact before the tick)
  and the press does nothing. RocketSim's suspension saw 0 wheels that tick,
  so it dodged; then it re-jumped from the wall twice more. Same in
  `walldash_horizontal_x3`.
- `walldodge_noseup_direct`, tick 196, 4 ticks after the jump with all
  wheels still on the wall: RocketSim's pad had expired, so it jumped again
  (vx −591 instead of the game's −295). `chaindash_x3`: the game keeps
  `jumped` from 299 to 380 while the car is on the ground the whole time
  (RocketSim cleared it at 305).
- The landing reset reads this tick's contact: `flipwindow_hold_175` lands at
  384 in both.

**Before → after** (run 20261210-172410, after #45 → with this): group
`walldash` one-step dv rms 50.96 → 0.011 uu/s, end position mean 521 → 0.6
uu; `walldodge` 4.79 → 0.235, 30.4 → 2.5 uu. Whole run dv 28.82 → 25.43, end
mean 37.6 → 26.9 uu; mismatched flag transitions 48 → 43 (every `walldash_*`
flag now matches). `chaindash_x3`'s `jumped` now clears at 363 (game 380,
was 305). No group worse on any run; the other runs don't change.

`tests/rocketsim_patches.rs`: `no_jump_or_dodge_just_after_wall_jump`.
