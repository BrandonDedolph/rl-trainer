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
