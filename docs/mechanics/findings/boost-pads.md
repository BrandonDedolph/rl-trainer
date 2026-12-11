# Findings: boost pads (pickup shape, timing, respawn)

What the real game does when a car drives or flies over a boost pad, from the
2026-12-10 recordings. Legend as in `docs/mechanics/README.md`: ✅ verified
in game, 🧪 RocketSim only, 💬 community claim. RocketSim patch:
[`vendor/PATCHES.md` #47](../../../vendor/PATCHES.md#47-boost-pad-pickup-as-measured-in-game).

Recordings: run 20261210-172410 (`boostpad_*` in
`calibration/tests/tests.rlcal`, one recording each), 20261210-172223
(`boostpad_small_dx0` again), and the kickoff runs 20261210-172247,
-173316 and -173351 (`speedflip_user_median`, `speedflip_opt_*`, three
recordings each). Columns used: the phys.csv rigid
body (`x y z`), `boost_amount`, the pad hook columns (`pad_n`, `pad_x/y/z`,
`pad_picked`, from `VehiclePickup_TA.OnPickUp` / `OnSpawn`), and the frame
log's `car_x/y/z` (the car actor's Location on each rendered frame) and `tick`.

## The rule

- ✅ **A pad is taken when the car's origin is inside a vertical cylinder
  around the pad**: within **175.6 uu (small)** or **207.8 uu (big)** of the
  pad's centre in 2D, and **less than 96.15 uu above or below the pad's
  z** (70 small, 72 big). The hitbox plays no part (all recordings have the
  car level and facing ±y, so other rotations are 🧪).
  - Fitted ranges, all recordings at once: small radius 174.72–176.00, big
    206.70–208.00 (RocketSim uses 175.6 and 207.8: inside both, and the
    pair that misses no pickup when tested halfway through the tick, below),
    height 95.92–96.38 (only measured on small pads; 🧪 the same for big
    ones).
  - Origin, not hitbox: passing a small pad 160 uu to the side
    (`boostpad_small_dx160`, the hitbox's side 118 uu from the pad) and head
    on (`boostpad_small_dx0`, the nose 92–103 uu away) only fit one shape:
    a circle around the origin. A box around the hitbox would need the
    pad to reach 118 uu sideways but less than 103 uu ahead.
- ✅ **The point tested is the car's rendered position, not its physics
  position.** Rocket League draws the car (and moves its actor Location)
  interpolated one physics tick behind the rigid body: on a frame drawn
  during tick k the Location is between the rigid body's start and end of
  tick k (`car_y` in the frame log against the phys.csv rows; at 144 fps the
  fraction drops by 1/6 each frame). Touch events, and so pickups, use that
  Location. With it, one cylinder fits all 90 small-pad constraints (every
  frame before each pickup outside, a frame of the pickup tick inside, every
  frame of a pad never taken outside) and all 12 big-pad ones. With the
  rigid body at the end of the tick (what RocketSim used) no cylinder fits:
  - `boostpad_height_168` flies over the pad at 96.4–99.5 uu above it,
    is not taken on the way over, and is taken on the way down with the car
    already 174 uu past the pad (end of tick), while 157 uu past it at the
    start of that tick and 96.36 above. Read at the rendered Location the
    car was 170.6 uu past and 95.91 above: inside.
  - `boostpad_small_fast` (2300 uu/s) is taken with the origin 189 uu away
    at the start of the tick, but `boostpad_small_dx0` (1300 uu/s) isn't
    taken at 186: the start of the tick doesn't fit either.
- ✅ **So the pickup tick depends on the frame clock, by up to a tick.**
  Three recordings of the same kickoff took the (0, −2816) pad 113, 111
  and 112 ticks after go (`speedflip_opt_offcenter_right_left` in runs
  -172247, -173316, -173351), though the game is otherwise deterministic to
  0.01 uu and all three touch the ball on the same tick. A frame that holds two
  physics ticks skips a sample (-172247, ticks 473-474).
- 🧪 **RocketSim (#47) tests the car's position halfway through the tick**,
  `lerp(start, end, 0.5)`, the frame-rate-independent middle. Over the 44
  pickups in the recordings, one step (physcmp): 28 on the game's tick, 16
  one tick off, none further, none missed or extra. Before: 3 on the tick,
  6 one off, 19 two to six ticks late, 20 missed or extra.
- ✅ **One rule for a car already on the pad.** A car parked on a small pad
  takes it again on the tick it respawns (`boostpad_small_respawn`), on the
  same cylinder. 🧪 Stock RocketSim switched to an AABB box test for the car
  that touched the pad on the previous tick; its box (pad z to z + 64) sits
  above a car on the floor, so a parked car dropped in and out of "touching"
  every tick, and a respawned big pad came back 2 ticks late (1202 ticks).
- ✅ **A full tank doesn't take the pad**, and coming back with room takes
  it as normal (`boostpad_full_skip`, taken on the game's tick, 393, once
  the car reverses over it with 0 boost). 🧪 Whether a full car that empties
  its tank while still inside takes the pad hasn't been recorded; RocketSim
  takes it.
- ✅ **A pad under the car when pads reset is taken at once.** When RLCal
  resets the pads at go with the car parked on one, the go row already shows
  the boost (`boostpad_small_respawn`: 12, `boostpad_big_respawn`: 100).
  (An earlier note said such a pad isn't taken until the car leaves and
  comes back; these recordings show otherwise.)

## Boost and respawn

- ✅ Small pads give 12 boost, big pads fill the tank to 100
  (`boost_amount` +0.12, +1.0). The boost is there on the row after the
  pickup tick, the same tick RocketSim adds it.
- ✅ **Respawn: 4 s small, 10 s big**, ±1 tick: a small pad taken at go came
  back 480 ticks later (`boostpad_small_respawn`: taken before tick 182,
  back during tick 662), a big one 1199 (`boostpad_big_respawn`: before tick
  181, back during 1380). The ±1 tick is probably the game's timer running
  on frame time (not checked). 🧪 RocketSim: exactly 480 and 1200
  (#47 makes the float cooldown end on the exact tick; it gave 1201 for big
  pads before). Through physcmp, which now starts pads taken at go on
  cooldown: small 662 vs game 663, big 1381 vs 1381.

## Pad positions

- ✅ The game's pad locations (from `OnPickUp`): (0, −4240, 70),
  (0, −2816, 70), (0, −1024, 70), (±1788, **−2302**, 70) and big
  (3584, 0, **72**). RocketSim had (±1788, −2300) and big pads at z 73.
  🧪 #47 also moves (±1788, +2302) and the other five big pads to z 72, by
  symmetry; not recorded.

## What it means in play

- **Reach.** A small pad is taken with the car's centre up to about 176 uu
  (about 1.5 car lengths; the Octane hitbox is 118 long) from the pad's
  centre: you can pass a small pad with the whole car beside it, the pad
  134 uu clear of your side, and still get it. A big pad reaches 208.
  RocketSim had 144 for small pads, so the trainer used to make you drive
  32 uu closer than the game does.
- **In the air.** The car's centre must be under z 166 (small pads) to take
  one: about 150 uu off the floor for a car flying level (a car on the
  floor has its centre at z 17). The first jump of a kickoff speedflip
  (centre at z 80–90) stays well inside; a car 2 car heights up doesn't.
  Off-centre kickoffs pass (0, −2816) about 171 uu away in the air and take
  it in game; with RocketSim's 144 uu the trainer's car missed it, ran out of
  boost and reached the ball 14 ticks late (`rlcal_kickoff` on the #44
  branch: touch 274 vs game 260; with #47: 260, the game's).
- **Timing.** Pickups land up to a tick later than the physics position
  says, because the game uses the car's drawn position, one tick behind.
  At 2300 uu/s that is up to 19 uu of travel; the trainer splits the
  difference (half a tick, ~10 uu).
- **Respawns** are 4 s and 10 s to the tick (±1 from the game's frame
  timing). A car parked on a pad takes it the moment it respawns.

## Still open

- The height limit of big pads (only small pads were flown over), and the
  pickup cylinder at other car rotations (all recordings are level and
  facing ±y; the rule says rotation doesn't matter): a `boostpad_height_*`
  over a big pad and a 45° yaw pass would confirm both.
- The frame rate behind the ±1 tick: recordings at 144 fps only. At another
  frame rate the game's average pickup point within the tick moves
  (60 fps: two ticks per frame); RocketSim's halfway point is
  frame-rate-free.
- A full car emptying its tank while still on a pad (see above).
