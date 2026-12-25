# The shared rules: how Rocket League's car and ball work, tick by tick

Every mechanic page builds on these rules. Each rule comes first in plain
words, then the numbers, then the evidence. Legend and conventions:
[README.md](README.md).

Units are Rocket League's: uu (Unreal units), uu/s, Z up. "Tick" means one
120 Hz physics tick. "Row T" of a recording is the car's state before tick
T, with tick T's input (RLCal `phys.csv`). Run ids are folders of the RLCal
runs folder (see [`calibration/tests/SESSION_NEXT.md`](../../calibration/tests/SESSION_NEXT.md)).

Patch numbers (#1–#59) are RocketSim changes in
[`vendor/PATCHES.md`](../../vendor/PATCHES.md), each with its evidence; all
of them are in this repo's `vendor/`. The dated evidence behind the newer
rules is in [`findings/`](findings/): dodge timing (#44–#46), boost pads
(#47), wheels on the ball (#50–#58), and session 2026-12-10b (touch cadence,
auto-roll on the ball, goal frame, ramps).

Contents:
[ticks](#ticks-and-determinism) ·
[the car's body](#the-cars-body-hitbox-wheels-and-what-you-see) ·
[on the ground](#wheel-contact-and-on-the-ground) ·
[input](#how-your-controller-reaches-the-car) ·
[jump](#jump) ·
[flip window](#the-flip-window) ·
[dodge](#dodge-flip) ·
[flip cancel](#flip-cancel) ·
[air control](#air-control-and-air-roll) ·
[boost](#boost) ·
[pads](#boost-pads) ·
[throttle](#throttle-braking-and-top-speeds) ·
[supersonic](#supersonic) ·
[steering](#steering-and-powerslide) ·
[walls](#walls-ceiling-sticky-force-and-auto-roll) ·
[ball](#the-ball) ·
[car–ball](#carball-touches) ·
[wheels on the ball](#wheels-on-the-ball) ·
[car–car](#carcar-bumps-and-demolitions)

---

## Ticks and determinism

The game simulates physics in fixed steps of 1/120 s, whatever your frame
rate. Your input is read once per step. Everything in these pages is
counted in those steps.

| | value | evidence |
|---|---|---|
| Physics rate | 120 ticks/s, 8.33 ms per tick | ✅ RLCal records one row per `Car_TA.SetVehicleInput` call: 120 per game second in every run |
| Gravity | −650 uu/s², −5.417 uu/s per tick | ✅ every airborne row: vz falls 5.41 per tick (e.g. `flipwindow_air_nojump_dj`, run 20261210-173802) |
| Same input, same result | the game is deterministic | ✅ 64 of 65 repeated tests identical to 0.01 uu (run 20261210-173425 vs -172410; only `wavedash_off_wall` differs, up to 6.6 uu); three recordings of each `speedflip_*` kickoff touch the ball on the same tick (runs -172247, -173316, -173351) |

What determinism means for you: a mechanic done with the same inputs from
the same state always gives the same result. The variation you feel is in
your hands (and in the state you start from), not in the game.

The game's time only advances once per rendered frame, so a script timed in
seconds can land a tick early or late. RLCal times its segments in ticks
(`seg 12t`) for that reason ([`tests.rlcal`](../../calibration/tests/tests.rlcal) header).

## The car's body: hitbox, wheels and what you see

The car is one rigid box (the hitbox) riding on four suspension rays (the
wheels). The wheels are not solid: each is a ray cast down from the body.
When a ray hits a surface, a spring pushes the body up. The box rises and
sinks with the suspension, so the hitbox moves with the chassis.

The car you see is drawn on top of that and also bounces on a separate,
purely visual spring. That bounce never moves the hitbox.

### Octane hitbox

| | value | evidence |
|---|---|---|
| Size (length × width × height) | 120.507 × 86.6994 × 38.6591 uu | 🧪 RocketSim `CarConfig.cpp` (its author fitted these to the game's inertia; the values `GetLocalCollisionExtent` returns are slightly larger, per the same comment) |
| Centre relative to the car's origin | 13.8757 uu forward, 20.755 up | 🧪 `CarConfig.cpp` |
| Roof above the origin | 40.08 uu | ✅ hit locations of `Car_TA.OnHitBall` put the roof at 40.08 (20.755 + 19.33 = 40.085); [PATCHES #31](../../vendor/PATCHES.md#31-the-cars-hitbox-is-full-size) |
| Edges | rounded, radius ≈ 2 uu | ✅ edge hit locations fit a ≈ 2 uu rounded edge (#31) |
| Nose ahead of the origin | 74.13 uu | 🧪 13.8757 + 60.25 |
| Sides from the centre line | 43.35 uu | 🧪 half the width |
| Resting height of the origin | 17 uu | ✅ every grounded start row reads z 17.00 |
| Mass | car 180, ball 30 (Bullet units; ball = car / 6) | 🧪 `RLConst.h` |

Common hitbox tables online quote smaller Octane numbers. 💬 RocketSim's
author says those are the values `GetLocalCollisionExtent` returns, not the
ones the physics uses; the roof hit locations above agree with RocketSim's.

Open: the car lying on its roof came to rest at z 40.45 in game
(`hitbox_roof_rest`, run 20261210-172247), where the hitbox predicts 40.09.
`hitbox_side_rest` rolled back onto its wheels, so the side was never
measured. See [open-questions.md](open-questions.md#hitbox).

### Wheels and suspension (Octane)

| | front | back | evidence |
|---|---|---|---|
| Wheel radius | 12.5 uu | 15 uu | 🧪 `CarConfig.cpp` |
| Wheel position from origin (forward, side) | 51.25, ±25.9 | −33.75, ±29.5 | 🧪 `CarConfig.cpp` |
| Suspension rest length | 38.755 | 37.055 | 🧪 `CarConfig.cpp` |
| Travel | 12 uu (compresses further on hard landings, down to −19.8 uu seen) | | ✅ RLCal `w*_susp`, `drop_max_compression` (run 20261209-221220); [PATCHES #11](../../vendor/PATCHES.md#11-suspension-compresses-past-max-travel) |
| Stiffness, damping (compress / relax) | 500, 25 / 40 | | 🧪 `RLConst.h`; ✅ consistent: per-tick suspension offsets match the recordings to 0.01 uu on the ramps (#9, #11) |

A wheel ray reaches its full length (rest + travel + radius); the jump's
impulse damps the suspension on the takeoff tick so it doesn't push back
([PATCHES #6, #7](../../vendor/PATCHES.md#6-ground-jump-full-jump-acceleration-suspension-damped-by-the-jump)). ✅

A surface closer to the wheel's hardpoint than 17.08 uu isn't seen at all, so a
wheel pushed that deep has no contact for the tick (Octane;
[PATCHES #62](../../vendor/PATCHES.md#62-a-wheel-ray-doesnt-see-a-surface-within-1708-uu-of-the-hardpoint)). ✅

### The visual bounce and the camera

| | value | evidence |
|---|---|---|
| Visual chassis spring (Octane) | stiffness 200/50/100, damping 5/5/5, max displacement 75/20/50 uu, mass offset 100 uu up | ✅ read from the game's `SimpleSpringSettings` (run 20261209-220643); [`src/chassis_spring.rs`](../../src/chassis_spring.rs) |
| Largest visual lean | 1500 URR pitch (8.2°), 400 URR roll (2.2°) | ✅ recorded bone rotation, `chassis_spring.rs` |
| What the camera follows | the ground normal under the wheels, not the car's up axis | ✅ [PATCHES #2](../../vendor/PATCHES.md#2-expose-the-ground-normal-carstateground_normal) (0.08 uu camera error with it, 1.6 uu without) |

So when the car looks tilted on landing or under acceleration, the hitbox
isn't. Judge contact by the box, not the drawing. The camera's constants are
in [`src/camera_model.rs`](../../src/camera_model.rs).

## Wheel contact and "on the ground"

The car counts as **on the ground** when at least 3 of its 4 wheels touch a
surface. That one rule decides whether a jump press is a jump or a dodge,
whether you have your flip back, and whether air control works.

| Rule | evidence |
|---|---|
| On the ground = 3+ wheels touching | ✅ a car with 2 wheels down keeps its "jumped" flag (`chaindash_x3` rows 180–195, run 20261210-172410); 3 wheels on the ball give the flip back (`reset_3w_1t`, run 20261210-174512) |
| Air control, air throttle and sticky force use the **previous** tick's wheel contact | ✅ [PATCHES #8](../../vendor/PATCHES.md#8-air-control-air-throttle-and-sticky-force-use-last-ticks-wheel-contact): takeoff tick 314 of `jump_single` still gets the sticky force; landing tick 506 still gets air throttle |
| A jump press is a ground jump only if 3+ wheels touched **before** the tick; with fewer it's a dodge or double jump | ✅ `walldash_up_x3` tick 208, `walldodge_noseup_direct` (run 20261210-172410); [PATCHES #46](../../vendor/PATCHES.md#46-jump-presses-read-last-ticks-wheel-contact-a-jump-clears-on-landing) ([findings/dodge-timing.md](findings/dodge-timing.md#jump-or-dodge-just-after-a-wall-jump)) |
| "Has jumped" clears only on landing (3+ wheels this tick, fewer last tick) | ✅ `walldodge_noseup_direct` tick 196: a press 4 ticks after a wall jump, wheels still on the wall, does nothing; patch #46 |
| After a jump press the wheels keep touching for 6 more ticks; the car is airborne from the 7th | ✅ `jumptime_hold_1t`, `_6t`, `_30t` (rows 2–7 four wheels, row 8 none), `walldash_up_x3` (rows 22–27 / 28), `jump_single` (press 307, contact through 313) |

Consequence: the earliest a second press can be a dodge or double jump is
**7 ticks (58 ms) after the first jump press**. A press in ticks 1–6 does
nothing at all.

## How your controller reaches the car

Rocket League sends every analog axis as a signed byte, scales it by your
sensitivity, and decides dodges on the raw (unscaled) byte.

| Rule | evidence |
|---|---|
| Stick deadzone is per axis (square), rescaled so full deflection still gives 1.0 | ✅ virtual-pad sweeps, mean error 0.0004 over 168 positions (radial would be 0.029); commit a5ec37f; [`src/input/mod.rs`](../../src/input/mod.rs) `deadzone_matches_game` |
| Triggers: fixed 0.1 deadzone, same rescale | ✅ 0.2 → 0.111, 0.5 → 0.447 |
| Each axis is quantized to a byte: ×127 when positive, ×128 when negative | ✅ `sens_steer_100`: 0.05 → 0.04724, −0.05 → −0.04688; `quantize_matches_game` |
| Sensitivity multiplies the quantized value, then clamps to ±1 | ✅ `sens_*` tests (commit be7ab9b) |
| The dodge decision and direction use the unscaled bytes | ✅ `dodgedz_*`, `dodgerollsens_*` (run 20261209-204625); `dodge_rules_match_game` |

With the user's settings (stick deadzone 0.05, dodge deadzone 0.40,
steering and aerial sensitivity 1.35; [`config/controls.toml`](../../config/controls.toml))
a stick at 0.74 already gives full air control, but a dodge still sees 0.74.
The same 0.74 is also what a flip cancel's strength is computed from
([Flip cancel](#flip-cancel)).

## Jump

A ground jump gives an instant upward kick, then keeps pushing as long as
you hold the button, up to 0.2 s. A tap still pushes for 3 ticks.

| | value | evidence |
|---|---|---|
| Kick on the press tick | +291.67 uu/s along the car's up | ✅ `jump_single` press tick gains 291.67 + 4.02 uu/s (#6) |
| Push while held | 1458.3 uu/s² (+12.15 per tick) | ✅ |
| Net per tick while the wheels still touch | +4.02 uu/s (12.15 − 5.42 gravity − 2.71 sticky force) | ✅ `jump_single`, `jumptime_hold_*` |
| Net per tick once airborne, still holding | +6.73 uu/s | ✅ `jumptime_hold_12t` rows 8–12 |
| Shortest push | 3 ticks (a 1-tick tap) | ✅ `jumptime_hold_1t`: `jump_active` on 3 rows |
| Longest push | 24 ticks (0.2 s) | ✅ `jumptime_hold_30t`: `jump_active` on 24 rows |
| Double jump (no stick) | +291.67 uu/s along the car's up, once | ✅ `flipwindow_air_nojump_dj`: vz −1004.4 → −718.1 (+286.3 after one tick of gravity) |

Height and timing by hold length (from rest, flat floor; run
20261210-172410):

| hold (ticks) | push (ticks) | apex above rest | apex at | wheels down again at |
|---|---|---|---|---|
| 1 | 3 | 72 uu | +56 ticks (467 ms) | +109 (908 ms) |
| 6 | 6 | 89 uu | +63 | +123 |
| 12 | 12 | 127 uu | +77 | +149 |
| 18 | 18 | 169 uu | +90 | +175 |
| 24 or more | 24 | 215 uu | +104 (867 ms) | +200 (1.67 s) |

✅ `jumptime_hold_1t` … `_30t`.

## The flip window

After a jump you have **1.25 s from the moment the jump stops pushing** to
use your second jump (dodge or double jump). If you never jumped (you drove
off a ramp or the ceiling), there is no window: you keep the flip.

| | last tick that works (after the jump press) | evidence |
|---|---|---|
| Full jump (24-tick push) | **174** (175 fails) | ✅ `flipwindow_hold_174` / `_175`, `flipwindow_dj_174` (runs 20261210-172410, -173425) |
| One-tick tap (3-tick push) | **153** (154 fails) | ✅ `flipwindow_ceiltap_153` / `_154` |
| Any hold H between 3 and 24 | H + 150 | 🧪 the rule that fits both edges |
| No jump at all | no limit | ✅ `flipwindow_air_nojump` (dodge after 2 s), `resetwin_nojump_3p0` (dodge at 3.3 s; run 20261210-174512) |

The window is checked against the time as it stood at the start of the
tick. Stock RocketSim added the tick first and closed the window a tick
early (173 and 152); [PATCHES #45](../../vendor/PATCHES.md#45-flip-window-checked-before-this-ticks-timer-step) fixes it ([findings/dodge-timing.md](findings/dodge-timing.md#flip-window)). ✅ The game's
`jump_idle_t` equals RocketSim's `airTimeSinceJump` on every row.

## Dodge (flip)

A second jump press in the air with the stick past the dodge deadzone is a
dodge. It gives the car a sideways or forward kick, then spins it for 0.65 s.
It doesn't push you up: you keep your vertical speed, and after 0.15 s the
fall is slowed.

### When a press is a dodge, and which way

| Rule | evidence |
|---|---|
| Dodge if \|forward\| + \|right\| + \|roll\| ≥ dodge deadzone, on raw bytes; otherwise a double jump | ✅ deadzone 0.5: forward 0.45 jumps, 0.50 dodges; 45° at 0.35 jumps, 0.40 dodges; roll alone 0.4 jumps, 0.6 dodges (`dodgedz_50_*`, `dodgeroll_roll_only_*`, run 20261209-204625) |
| Direction = normalize(forward, right + roll) | ✅ `dodgerollsens_*`: yaw −0.3 with roll +0.3 is a full right dodge; yaw −0.36 with roll +0.3 is a full left dodge |
| Only an exact cancel gives no direction (a stall) | ✅ `dodgeroll_stall`, `stall_*` (run 20261210-173802) |
| The direction is always a unit vector: a dodge is full strength however little you push past the deadzone | ✅ the kicks below are the same at full and partial stick (`stall_partial`: yaw 0.6 with roll −1 gives a full 500 uu/s sideways dodge) |

Air roll is part of the dodge direction. Holding air roll left while the
stick points up-right gives a dodge to the left of where the stick points.
This is how the user's speedflip works ([speedflip.md](speedflip.md)).

### The kick

The kick is in the ground plane of the car's heading (horizontal), scaled
by your forward speed s (as a fraction of 2300):

| direction | kick | at 1050 uu/s (measured) | evidence |
|---|---|---|---|
| forward | 500 uu/s, any speed | +500.5 | ✅ `flip_front` (run 20261209-204625) |
| sideways | 500 × (1 + 0.9 s) | 705 (formula 706) | ✅ `flip_left`, `flip_right` |
| backward (against your motion) | 500 × (1 + 1.5 s) × 16/15 | −897.7 (formula 899) | ✅ `flip_back` |
| diagonal | the unit direction's parts, each scaled as above | 354 forward, 499 sideways | ✅ `flip_diag_front_left`, `flip_diag_back_left` (−635, −499) |
| back dodge while reversing | 500 (it counts as "forward" relative to the motion) | −500.6 at −676 uu/s | ✅ `halfflip_cancel_8` (run 20261210-172410) |
| back dodge from almost standing (< 100 uu/s) | 500 × 16/15 × (1 + 1.5 s) | −564 at −81 uu/s | ✅ `halfflip_from_rest_20` |
| vertical | none: vz only changes by gravity on the press tick | −5.4 | ✅ every dodge above |

The car can never exceed 2300 uu/s, so a dodge at top speed gains almost
nothing: `flip_front_boosting` dodged at 2282 uu/s and gained 6.6 uu/s
forward (and lost 58 uu/s of vertical speed to the speed cap). ✅

Formula source: 🧪 RocketSim `Car.cpp` (`FLIP_*` constants, from
RLUtilities); the measured kicks match it to about 1 uu/s.

### The spin

| | value | evidence |
|---|---|---|
| Spin-up | +1.87, +3.69, +5.47 rad/s on the press tick and the 2 after, then held at the 5.5 rad/s cap | ✅ `flip_front` (run 20261209-204625) |
| Torque starts | on the press tick | ✅ [PATCHES #3](../../vendor/PATCHES.md#3-dodge-timing-torque-on-the-press-tick-z-damping-from-tick-18) |
| Torque ends | 0.65 s after the press; the spin then decays (5.5 → 5.37 → 5.24 …) | ✅ `flip_front`: decay from 79 ticks after the press |
| Strength | pitch 224, roll 260 (`FLIP_TORQUE_Y/X`, scaled by inertia) | 🧪 `RLConst.h` |
| Yaw and roll air control stay on during the dodge; pitch torque is locked | ✅ [PATCHES #5](../../vendor/PATCHES.md#5-air-control-stays-on-during-a-dodge): yaw rate grows 0.076 rad/s per tick in `flip_diag_front_left` |
| Pitch stays locked 0.3 s after the torque ends | 🧪 `FLIP_PITCHLOCK_EXTRA_TIME`; consistent with the matching `flipcancel_*` recordings |

### The slowed fall

From 18 ticks after the press, the vertical speed is multiplied by 0.65
every tick: always on ticks 18–25, then only while falling, until 0.65 s
after the press. A falling car levels out at about −15.5 uu/s and hangs
there. This is what makes a stall hover and a flip feel floaty.

| | value | evidence |
|---|---|---|
| First damped tick | 18 ticks after the press | ✅ `dodgedz_50_fwd_75` (PATCHES #3); `flip_front` vz 187.0 → 115.7 on that tick |
| Factor | ×0.65 per tick (`FLIP_Z_DAMP_120` 0.35) | ✅ `stall_roll_left_yaw_right`: −565.1 → −372.7 → −247.7 → −166.4 … |
| Level it settles at | −15.47 uu/s (0.65 v − 5.42 = v) | ✅ `stall_roll_left_yaw_right` rows 70–110 (run 20261210-173802) |
| Ends | 0.65 s (78 ticks) after the press | ✅ same test: free fall again from row 111 (press on row 31) |

## Flip cancel

Pulling the stick against the flip's pitch stops the flip's pitch rotation.
**The real game ignores the stick for the first 5 ticks of the dodge** (the
press tick and the 4 after it). From the 5th tick after the press it reads
the stick every tick.

| Rule | evidence |
|---|---|
| Press tick D and D+1…D+4 get the full flip torque whatever the stick says; the cancel first acts on D+5 | ✅ `flipcancel_front_1`, `_2`, `_4`, `flipcancel_back_4`, `diagcancel_fr_2`, `diagcancel_fl_roll` (runs 20261210-172410, -173425); [PATCHES #44](../../vendor/PATCHES.md#44-flip-cancel-none-for-the-dodges-first-5-ticks-by-the-unscaled-stick) |
| Not latched: after the lag, the cancel acts on the tick the stick comes back | ✅ `flipcancel_front_8` cancels on D+8 |
| Only the pitch part is cancelled; a diagonal dodge keeps its roll torque | ✅ `diagcancel_fr_2`, `_6` |
| Strength = 1 − \|raw stick\| (not the sensitivity-scaled value) | ✅ `speedflip_opt_center_left` holds the stick 0.6842 back: per-tick error 0.000 rad/s with 1 − 0.6875 (its byte), 0.19 with the scaled 0.924 |
| Stock RocketSim cancelled from D itself, with the scaled pitch | 🧪 the source of the old speedflip advice, now withdrawn ([speedflip.md](speedflip.md#what-was-wrong-before)) |

In ms: the earliest cancel that does anything is 42 ms after the dodge
press. Stick back on D+1…D+4 is ignored for pitch (yaw and roll air control
still act during those ticks, so a sideways part of the stick does count).
Stick back on D itself is not a cancel at all: the press tick's stick sets
the dodge direction, so it becomes a back dodge. Evidence log:
[findings/dodge-timing.md](findings/dodge-timing.md#flip-cancel).

## Air control and air roll

In the air the stick turns the car. Each axis has a torque and a damping
that pulls its spin back toward zero when you let go. The spin is capped at
5.5 rad/s overall.

| | pitch | yaw | roll | evidence |
|---|---|---|---|---|
| Torque | 130 | 95 | 400 | 🧪 `CAR_AIR_CONTROL_TORQUE`; ✅ the 207-test suite (incl. `sens_air_*`, `air_roll_*`, `aerial_*`) matches one step to 0.017 rad/s rms (run 20261209-204625) |
| Damping | 30 × (1 − \|pitch input\|) | 20 × (1 − \|yaw input\|) | 50, always | 🧪 `CAR_AIR_CONTROL_DAMPING`; ✅ same suite |
| Spin cap | 5.5 rad/s total | | | ✅ `flip_front` holds exactly 5.5 |
| Air throttle (no boost) | 66.7 uu/s² forward | | | ✅ [PATCHES #4](../../vendor/PATCHES.md#4-airborne-boost-replaces-air-throttle), #8 |

Roll damping never weakens, so air roll always fights its own damping;
pitch and yaw damping fade as you push that axis and vanish at full stick.
🧪 (RocketSim `_UpdateAirTorque`.)

Air roll and the dodge: holding air roll on the press tick adds to the
dodge's direction (see [Dodge](#when-a-press-is-a-dodge-and-which-way))
and also applies its normal roll torque on that tick. ✅
`speedflip_opt_center_left` press tick roll rate +1.217 rad/s in game
(the trainer's input path since the #44 amendment).

## Boost

| | value | evidence |
|---|---|---|
| Acceleration with a wheel touching last tick | 991.7 uu/s² (+8.26 per tick) | ✅ `boost_taps` end rows; [PATCHES #42](../../vendor/PATCHES.md#42-boosts-groundair-rate-from-last-ticks-wheel-contact) (1 wheel on a wall counts) |
| Acceleration in the air | 1058.3 uu/s² (+8.82 per tick) | ✅ `aerial_boost`, `half_flip` (#4) |
| Boost and air throttle | boost replaces air throttle; they don't add | ✅ #4 |
| Boost and wheel throttle | boost counts as full throttle only if a wheel touched last tick; on a landing tick with no throttle the wheels coast | ✅ [PATCHES #43](../../vendor/PATCHES.md#43-boost-counts-as-throttle-only-if-a-wheel-touched-last-tick) (`aerial_boost` tick 445) |
| Use | 33.3 per second (0.278 per tick) | ✅ `boost_consume_ground`: 50 boost lasts 181 ticks (run 20261210-172410) |
| Minimum burn | 0.1 s (12 ticks) per press | ✅ `boost_min_time_tap`: a 1-tick press accelerates for 12 ticks and uses 3.3 boost |
| Running dry | thrust stops when the tank is empty, even inside the minimum burn | ✅ `boost_last_drop`: 2 boost thrust 8 ticks |
| Empty tank | no thrust | ✅ `boost_empty_hold` |
| Kickoff tank | 33.3 | 🧪 `BOOST_SPAWN_AMOUNT` (RLCal's `kickoff` setup uses it) |

So feathering boost costs at least 3.3 boost per press. Short taps don't
save boost below that.

## Boost pads

| | small pad | big pad | evidence |
|---|---|---|---|
| Boost given | 12 | 100 | ✅ `boostpad_small_*` +0.12, `boostpad_big_*` +1.0 (run 20261210-172410) |
| Respawn | 4 s | 10 s | ✅ `boostpad_small_respawn` (480 ticks), `boostpad_big_respawn` (1199 ticks; ±1 tick from the game's frame timing, RocketSim exactly 480 / 1200) |
| Pickup shape | the car's origin inside a vertical cylinder around the pad; the hitbox doesn't matter | | ✅ all 44 pickups and every miss in the boost-tracked recordings fit it ([findings/boost-pads.md](findings/boost-pads.md)); 🧪 rotation: every recording is level and facing ±y |
| Pickup radius, 2D, from the car's origin | **175.6 uu** (fit 174.7–176.0); RocketSim was 144 | **207.8 uu** (fit 206.7–208.0) | ✅ `boostpad_small_dx*`, `_big_dx*`, kickoff pickups; [PATCHES #47](../../vendor/PATCHES.md#47-boost-pad-pickup-as-measured-in-game) |
| Pickup height | origin less than **96.15 uu** above or below the pad (z 70 small, 72 big; fit 95.9–96.4); RocketSim was 95 | 🧪 same | ✅ `boostpad_height_*` (small pads only) |
| Which position | the car's *drawn* position, interpolated one tick behind the physics: the pickup tick moves ±1 with the frame clock | | ✅ frame log `car_x/y/z`; RocketSim tests halfway through the tick (#47) |
| Full tank | the pad isn't taken; it's taken later if you come back with room | | ✅ `boostpad_full_skip` |
| A pad under the car when it respawns or pads reset | taken at once | | ✅ `boostpad_small_respawn`, `_big_respawn` |

So a small pad reaches about 1.5 car lengths from the car's centre (you can
pass it with the pad 134 uu clear of your side), and in the air the car's
centre must be below z 166. Patched in RocketSim (#47): the off-centre
speedflip kickoffs now take the (0, −2816) pad as in game. Pad positions:
`RLConst.h` `LOCS_SMALL_SOCCAR` / `LOCS_BIG_SOCCAR` 🧪, with (±1788, ±2302)
and big pads at z 72 from the game's pickup events (#47).

## Throttle, braking and top speeds

| | value | evidence |
|---|---|---|
| Throttle from rest | 1600 uu/s² (+13.33 per tick, from the very first tick) | ✅ `throttle_reverse_from_rest`, [PATCHES #1](../../vendor/PATCHES.md#1-wheel-forces-use-this-ticks-input-not-the-previous-ticks) |
| Throttle force by speed | falls linearly to 10 % at 1400 uu/s and to 0 at 1410 | 🧪 `DRIVE_SPEED_TORQUE_FACTOR_CURVE`; ✅ consistent: `throttle_*` group matches one step |
| Top speed, throttle only | **1410 uu/s**, forward and in reverse | ✅ `throttle_reverse_from_rest` ends at 1410.0; `throttle_half_from_1400` (half throttle) also reaches 1409.9 |
| Partial throttle | proportional force (half throttle: +6.7 per tick from rest) | ✅ `throttle_half_from_rest` |
| Coasting (no throttle) | −525 uu/s² (−4.38 per tick) at every speed; a full stop below 25 uu/s | ✅ `throttle_coast_500`, `_1000`, `_2300` |
| Any throttle at all | switches the coasting brake off (0.02 throttle: +0.11 per tick) | ✅ `throttle_002_from_1000` |
| Braking (throttle against your motion) | −3500 uu/s² (−29.17 per tick) | ✅ `throttle_brake_1400` |
| Fewer than 3 wheels down | a quarter of the throttle force | 🧪 `_UpdateWheels` |
| Top speed, any means | **2300 uu/s** (velocity is clamped) | ✅ `flip_front_boosting` (above) |

Reaching 1410 from rest on throttle alone takes several seconds (the force
fades with speed). Boost on the ground adds 8.26 uu/s per tick on top.

## Supersonic

| | value | evidence |
|---|---|---|
| On | from 2200 uu/s (the flag shows on the next row) | ✅ `supersonic_enter`: off at 2201.2 on one row, on at 2209.5 on the next |
| Kept | while above 2100 uu/s, for at most 1 s | ✅ `supersonic_hold_2150`: dropped after 1.008 s at 2154 uu/s |
| Lost | at once below 2100 uu/s | ✅ `supersonic_coast_down` (off at 2094), `supersonic_hold_2050` |

Supersonic matters for demolitions (below) and the visual trail. It doesn't
change the physics of the car itself.

## Steering and powerslide

| forward speed (uu/s) | max steer angle (rad) | with full powerslide |
|---|---|---|
| 0 | 0.534 | 0.392 |
| 500 | 0.319 | |
| 1000 | 0.182 | |
| 1500 | 0.106 | |
| 1750 | 0.085 | |
| 2500 | | 0.126 |
| 3000 | 0.035 | |

🧪 `STEER_ANGLE_FROM_SPEED_CURVE`, `POWERSLIDE_STEER_ANGLE_FROM_SPEED_CURVE`
(linear between points); ✅ the `steer_full_*`, `steer_half_*`, drift and
`powerslide` tests match one step to 0.01–0.02 uu/s per tick after
[PATCHES #1](../../vendor/PATCHES.md#1-wheel-forces-use-this-ticks-input-not-the-previous-ticks).

| | value | evidence |
|---|---|---|
| Steer acts | on the tick you give it | ✅ #1 (`slalom` tick 381) |
| Powerslide ramps in | over 0.2 s (rate 5/s) and out over 0.5 s (rate 2/s) | 🧪 `POWERSLIDE_RISE_RATE`/`FALL_RATE`; ✅ drift tests match |
| Side grip while powersliding | 10 % of normal | 🧪 `HANDBRAKE_LAT_FRICTION_FACTOR_CURVE` |
| Holding powerslide | switches the coasting brake off | ✅ `landing_flat_powerslide` keeps 1500 uu/s for 60 ticks; `landing_flat` loses 267 |

## Walls, ceiling, sticky force and auto-roll

The car sticks to walls because a "sticky force" pushes it into whatever
its wheels touched last tick.

| Rule | evidence |
|---|---|
| Sticky force: 0.5 g into the surface whenever a wheel touched the world last tick | ✅ `jump_single` takeoff (−2.71 uu/s per tick, #8) |
| Extra (1 − \|surface normal z\|) g with throttle or above 25 uu/s: on a wall 1.5 g in total, on the floor and ceiling 0.5 g | 🧪 `_UpdateWheels`; ✅ wall tests match after #9–#11, #40–#43 |
| On a wall, at rest, no input: the car keeps its wheels on | ✅ `wallstick_nothrottle` (4 wheels for all 180 ticks) |
| On the ceiling: the car falls off after 28 ticks (0.23 s), with or without throttle, even at 1500 uu/s | ✅ `ceiling_rest_throttle`, `_nothrottle`, `ceiling_drive_fast` (wheels 4 → 2 at row 28, 0 at 30) |
| Auto-roll (rights the car onto the surface) only with throttle and 1–3 wheels down, or a body touching the world | ✅ [PATCHES #41](../../vendor/PATCHES.md#41-auto-roll-counts-only-touching-body-contacts) |
| Wheels on the ball don't count: they don't start the auto-roll, and neither the auto-roll nor the sticky force takes its direction from them (only the world wheels' normals) | ✅ `autoroll_ball_*` (car leaning on a resting ball, back pair on the floor, run 20261210-191313): before, RocketSim was off by (0, −4.2, 0) uu/s and 0.46 rad/s per tick whenever throttle was on; with both rules, 0.02 uu/s; [PATCHES #53](../../vendor/PATCHES.md#53-wheels-on-the-ball-dont-start-the-auto-roll), [#57](../../vendor/PATCHES.md#57-auto-roll-and-sticky-force-the-surface-normal-from-the-world-wheels-only) |
| Leaning on the ball with no throttle: RocketSim settles 2–3 uu/s per tick faster and adds a 0.09 rad/s roll the game doesn't have (ticks 191–212) | 🧪 open: `autoroll_ball_lean_0`; not the side friction or the stickiness of the ball wheels (PATCHES #57–#58 results) |
| Side friction acts along the wheel's tilted axle | ✅ [PATCHES #20](../../vendor/PATCHES.md#20-side-friction-along-the-wheels-axle), #40 |

The curved ramps between floor, walls and ceiling are where RocketSim was
most wrong; patches #9–#13, #40–#41 fixed most of it. The goal-post corner
still differs ([open-questions.md](open-questions.md#surfaces)).

## The ball

| | value | evidence |
|---|---|---|
| Radius | 91.25 uu | 🧪 `BALL_COLLISION_RADIUS_SOCCAR` |
| Resting height | 93.15 uu | 🧪 `BALL_REST_Z`; the kickoff spot |
| Contact threshold with the car | 1.905 uu (the ball counts as touching within 1.905 uu of the box) | ✅ `ballhit_rest_on_car`, `ballhit_dribble_carry`: touches on every tick starting ≤ 1.9045 uu, none from 1.9047 (#31) |
| Drag | × 0.97 per second (Bullet linear damping 0.03), then the per-tick rounding below | ✅ predicts recorded ball velocities to the last digit on 99.6% of 54,973 flight ticks; [PATCHES #63](../../vendor/PATCHES.md#63-every-bodys-state-is-rounded-each-tick) |
| Rounding, every tick (cars too) | position to 0.01 uu; velocity cut toward zero to 0.01 uu/s, plus 0.001; spin cut to 0.0001 rad/s, plus 0.00001. Costs a flying ball about 0.5 uu/s per second on each axis | ✅ position, velocity; 🧪 spin (from its digits); #63 |
| Bounce (restitution) | 0.6 | ✅ `ball_drop_lateral` tick 765: lands at −5.75, leaves at +3.44 = 0.6 × 5.75 |
| Slow bounces | still bounce; no minimum speed | ✅ [PATCHES #33](../../vendor/PATCHES.md#33-no-restitution-velocity-threshold) |
| A ball at rest | is not frozen: it gets gravity like any other | ✅ [PATCHES #32](../../vendor/PATCHES.md#32-a-ball-at-rest-isnt-frozen) |
| Friction with the world | 0.35 | 🧪 `BALL_FRICTION`; ✅ `spin_*`, `ball_roll_*` match |
| Top speed | 6000 uu/s | 🧪 `BALL_MAX_SPEED` |
| Top spin | 6 rad/s | 🧪 `BALL_MAX_ANG_SPEED`; ✅ `shotpower_4600_off60` spin lands exactly on −6.000 |

### Bounces off the goal frame and the ramps

The ball bounces off the world as **one** contact per tick: the game takes
every point where the ball touches the collision mesh that tick and bounces
it along the average of their normals, with the usual restitution 0.6 and
friction 0.35. On a flat wall that is just the wall. On an edge it is a
blend: hit the corner of a post and the ball comes off at an angle
between the post's front face and its side, not off a rounded surface.

| | value | evidence |
|---|---|---|
| Collision shape of the goal frame | Sharp edges with one small 45° bevel (8 uu): post inner face at x 896, front face y 5120 from x 904; crossbar underside z 640, front face from z 648. The rounded posts you see are visual only | ✅ the game's own collision meshes (`FieldCollision_Standard`, UModel export of Stadium_P) are the same triangles as RocketSim's dumped meshes; 🧪 cross-sections of the mesh |
| Edge bounce | Along the average of the touched faces' normals (made a unit vector), restitution 0.6 along it | ✅ 29 of 53 `frame_post` bounce ticks: the game's normal is RocketSim's mean to 0.1°; with [PATCHES #59](../../vendor/PATCHES.md#59-the-balls-averaged-world-contact-normal-is-a-unit-vector) the velocity and spin after the bounce match to 0.01 uu/s (`frame_post_p0_*`, `_p15_*`, `_p30_*`, `post_edge_3500`) |
| Spin off an edge | Friction along the face spins the ball against its slide, like a flat wall | ✅ `frame_post_p15_1500`: spin z −2.18 rad/s after the post corner (before #59 RocketSim spun it +1.40) |
| Which points count | Each place the ball touches counts once, however many triangles meet there (an edge or corner shared by 4 triangles is not weighted 4×) | ✅ with [PATCHES #61](../../vendor/PATCHES.md#61-ball-world-contacts-merge-per-point-a-vertex-contact-takes-the-later-edge) crossbar bounces match the game exactly at the seam in the middle of the bar (`frame_bar_m30_1500`, `post_bar_2000`) and at x = 500; `ramp_air` and `ramp_diag` exact; crossbar one-step error 62.7 → 17.5 uu/s rms |
| Still off | The goal's top corners (post meets crossbar) and some rolling ramp ticks: 250–1100 uu/s off on the bounce tick (`frame_corner_x60_z60_*`, `ramp_roll_x1100_3000`, `frame_bar_p30_*`) | 🧪 [PATCHES #61 "Still open"](../../vendor/PATCHES.md#still-open-after-61-) |
| Back-wall ramp beside the goal | An 8-facet curve (11.25° steps) from the floor to z 160 over y 4970–5120, flatter and shorter than the side wall's ramp (to z 355). The game's normals on flying shots match its facets to 1–2° | ✅ `ramp_air_*` (run 20261210-191751); the side ramp and the flat wall above z 200 match exactly |

What it means when you play:

- **Posts and crossbar.** A shot that clips the front corner of a post
  doesn't glance off a round post; it comes off a blend of the front face
  (straight back out) and the side (into or across the goal mouth). On the
  post's front corner (ball centre 15–30 uu outside the post line) the
  surface it bounces off is tilted 11° toward the goal mouth, so a ball
  coming straight in leaves about 24° off straight back, angled toward the
  middle of the field, at 1500–3500 uu/s alike (✅ `frame_post_p15_*`,
  `_p30_*`: v (−599, −1375) at 2500, (−842, −1929) at 3500). With its centre
  on the crossbar line the bounce surface is tilted 22.5° down (the front
  face and the bevel 1:1), and the ball leaves 50–53° below straight back,
  into the floor in front of the goal (✅ `frame_bar_p0_*`). That holds
  across the whole bar, including dead centre (x = 0), where the bar is two
  mesh pieces (✅ `frame_bar_m30_1500`, `post_bar_2000`, #61). A ball a
  little lower, centre 60 uu below the bar line, bounces off the bevel
  alone: 45° down, the same at x = 0 and x = 500 (✅
  `frame_bar_m60_2500`, `frame_bar_x500_m60_2500`).
- **Top corners of the goal.** Where the post meets the crossbar, the sim
  is still off by up to ~700 uu/s on the bounce tick, so don't trust a
  training replay's exact rebound off the top corner (🧪).
- **Where it meets the edge decides the angle.** Off the same spot a harder
  shot comes off on nearly the same line, just faster (the post corner: 23.7°
  at 2500, 23.6° at 3500).
- **Back-wall ramp reads.** Beside the goal the curve up the back wall is
  tight (160 uu high, the side wall's is 355). A ball flying into it with
  its centre under z ≈ 150 bounces up as well as back (✅ `ramp_air_x2000_*`:
  the bounce normal is 41° up at z 110, 28° at z 130, 7° at z 150, 4° at
  z 175, the flat wall from z 200). RocketSim still misses some rolling
  ramp ticks by 100–400 uu/s (`ramp_roll_*`), so don't trust a training
  replay's exact pop off that ramp yet.


## Car–ball touches

A touch has two parts. First, ordinary rigid-body collision (Bullet), with
car–ball friction 2.0 and no bounce (restitution 0). Second, Psyonix's
**extra hit impulse**, which is what makes shots fly.

The extra impulse, per touch:

1. Take the ball's position and velocity relative to the car's, **as they
   were at the start of the tick** ([PATCHES #30](../../vendor/PATCHES.md#30-extra-hit-impulse-from-the-state-at-the-start-of-the-tick)). ✅
2. Direction: the relative position with its vertical part scaled by 0.35,
   normalized; then its component along the car's forward axis is cut to
   65 %; normalized again. 🧪 `Ball::_OnHit`
3. Size: the relative speed (capped at 4600) × a factor:

| relative speed | factor | |
|---|---|---|
| 0–500 uu/s | 0.65 | |
| 2300 | 0.55 | linear between |
| 4600 | 0.30 | linear between |

4. In a continuous contact, the extra impulse is given at most every other
   tick (it waits until the last one is at least 2 ticks old). 🧪 `_OnHit`;
   ✅ consistent: car-on-ball carries match one step to 0.01 uu/s on touch
   ticks (`ballhit_dribble_carry`, #31, #33), and the `dribble_*` group
   matches (run 20261210-174647).

Measured in game ✅ (run 20261210-174647, `shotpower_*`: car flying level
into the ball at hitbox-centre height, head on; ball speed change on the
touch tick):

| relative speed | ball Δv in game | RocketSim's prediction |
|---|---|---|
| 250 | 369 | 369 |
| 500 | 738 | 738 |
| 1000 | 1448 | 1448 |
| 1500 | 2130 | 2130 |
| 2000 | 2784 | 2784 |
| 2300 | 3161 | 3161 |
| 2800 (ball coming at 500) | 3695 | 3694 |
| 4600 (both at 2300) | 5169 | 5168 |
| 1000, 30° off centre | 1350 | 1350 |
| 1000, 60° off centre | 928 | 928 |

Single-car shots match to under 1 uu/s. See [shot-power.md](shot-power.md).

## Wheels on the ball

The wheels are rays, not solids. When they rest on the ball:

| Rule | evidence |
|---|---|
| Each wheel on the ball pushes it 1.667 uu/s per tick along that wheel's contact normal, through the ball's centre (no spin), whatever the speed, compression, throttle or wheel; the car feels no reaction | ✅ fit over 681 wheel-only ticks, residual 0.007 uu/s (`reset_*`, `push_drop_wheels_*`, `push_pass_*`, run 20261210-174512); in RocketSim since [PATCHES #50](../../vendor/PATCHES.md#50-each-wheel-on-the-ball-pushes-it-with-a-fixed-impulse). Earlier rough per-test estimates (about 1.4–1.75 uu/s for one wheel; 3.2 for two, 5.6 for four, along different normals) are superseded by this fit ([findings/wheel-ball-contact.md](findings/wheel-ball-contact.md#the-push-)) |
| Four wheels hold a falling ball up against gravity | ✅ `push_drop_wheels_100` |
| Over a long contact that adds up to 20–210 uu/s, enough to keep the ball off the other wheels | ✅ `reset_4w_long`, `reset_3w_long`, `reset_upright_4w` reach only 2 wheels in game; RocketSim matches since #50 (2 wheels at most, wheel masks equal to the tick) |
| The wheels' friction treats the ball as a static surface, and a wheel on the ball is never sticky | ✅ PATCHES #51, #52 (`push_pass_upright`, `push_pass_throttle`) |
| The first wheel contact counts as a ball touch (`Ball_TA.OnCarTouch`, HitType 3, no `Car_TA.OnHitBall`), with no extra hit impulse | ✅ every `reset_*` / `push_*` test: a touch on the first wheel row; PATCHES #55 |
| Later wheel contact is a touch only on a tick a **new** wheel starts touching the ball, and only if **18+ ticks** (0.15 s) have passed since the car's last touch; a join inside the wait never fires later; wheels leaving and continuous contact never fire | ✅ `touchcad_*` (runs 20261210-191313, -192210): 17 ticks never, 19+ always, 18 in 5 of 6; 171 of the 172 joins in all recordings; [PATCHES #58](../../vendor/PATCHES.md#58-a-wheel-touch-fires-only-on-a-new-wheel-18-ticks-after-the-last-touch) |
| The wait counts from the last touch that fired, not the last join | ✅ `touchcad_seq_13_19`, `_seq_17_23`, `_seq3_1_20_25` |
| Body contact: `OnHitBall` on every tick of contact, `OnCarTouch` only on its first tick; each new body contact fires whatever the timer | ✅ `touchcad_body_drop` (rows 266–269), `touchcad_cont_lean`, `autoroll_ball_*` |
| Whether a body hit restarts the wheels' 18-tick wait | open: no recording has a wheel join within 18 ticks of a body hit (RocketSim assumes it does) |
| 3 wheels on the ball on one tick give the flip back, on that tick | ✅ `reset_3w_1t`, `reset_3w_1t_y`, `reset_3w_long_x`; RocketSim resets on the same tick |
| 2 wheels never do | ✅ `reset_2w_axles`, `reset_2w_fast`, `reset_2w_side`, `reset_1w` |
| A reset flip never expires | ✅ `resetwin_0p5`, `_1p5`, `_3p0`, `resetwin_dj_3p0` (dodge or double jump 3 s after the reset still works) |

Full mechanic: [flip-reset.md](flip-reset.md).

## Car–car: bumps and demolitions

| Rule | evidence |
|---|---|
| A bump needs your front bumper (contact more than 64.5 uu ahead of your origin) while you move toward the other car faster than it moves away | 🧪 `Arena.cpp` `BUMP_MIN_FORWARD_DIST`; ✅ bump and demo hit ticks match exactly (run 20261210-173255) |
| Supersonic + bumper + other team = demolition | ✅ `carcar_demo`: 2300 uu/s, supersonic, the bot (other team) demolished on the hit tick |
| Bump strength (ground) | 0 → 1100 uu/s at 1400 → 1530 at 2200, plus upward 278 at 1400, 417 at 2200 | 🧪 `BUMP_VEL_AMOUNT_*`; ✅ `carcar_bump_1000` (1297 uu/s): the parked car leaves at 1630 forward, 243 up (bump plus collision) |
| Bump cooldown | 0.25 s per pair | 🧪 `BUMP_COOLDOWN_TIME` |
| Demolished car respawns | after 3 s | 🧪 `DEMO_RESPAWN_TIME` |

Two cars and the ball at once (50/50s) is where RocketSim is still badly
off: [fifty-fifty.md](fifty-fifty.md).
