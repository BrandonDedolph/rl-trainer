# Next in-game calibration session

What to record next, in priority order, and what to check first. Recordings
are game data: they stay in the RLCal runs folder (or under
`~/.local/share/rl-trainer/`), never in the repo (brief §5, §9).

## Before the session

1. Build and deploy the plugin from this branch (`calibration/plugin/build.sh`,
   then `calibration/plugin/deploy.sh --reload`). Deploy also copies
   `tests.rlcal`. The plugin has new script features and phys.csv columns
   (listed at the end), so it must be rebuilt; the old DLL rejects the new
   tests (`unknown keyword 'boost'`).
2. Rocket League with EAC off, BakkesMod injected, Octane, freeplay, 16:9
   window. No other bots in the match.
3. Build physcmp from the `vendor/` you want to measure:
   `cargo build --release --bin physcmp`.

Run every batch with `calibration/rcon.py --wait "rlcal_run <names>"`. To list
a batch's names from prefixes:

```sh
names() { for p in "$@"; do grep -o "^test $p[^ ]*" calibration/tests/tests.rlcal | cut -d' ' -f2; done | tr '\n' ' '; }
```

Each `rlcal_run` writes one run folder; score it with
`calibration/physsuite.sh <label> <run id>` (or physcmp directly on the run
folder). A run that's cut short keeps every finished test, so each batch is in
priority order.

## Batch 0: check the new plugin features (about 1 min)

```sh
calibration/rcon.py --wait "rlcal_run boost_min_time_tap boostpad_small_dx0 flipreset_control flipwindow_hold_173 ceiling_rest_throttle reset_4w_1000 post_inside120_2000 post_edge_2000 carcar_bump_1000"
```

Then check in the run folder (and physcmp's output for it):

| Test | Feature | Check |
|---|---|---|
| `boost_min_time_tap` | `boost N` | phys.csv header says `# boost=tracked start=50`; `boost_amount` starts at 0.5 and falls while boosting (not refilled). If it never falls, freeplay has unlimited boost on: turn it off and re-run. physcmp prints a `boost:` line. |
| `boostpad_small_dx0` | `ResetPickups`, pad hook | `boost_amount` jumps 0 → 0.12 near y −2960, and that row (or the next) has `pad_n` 1, `pad_picked` 1 and the pad's location (0, −2816). If `pad_n` stays 0 the `VehiclePickup_TA.SetPickedUp` hook doesn't fire: the boost jump still marks the pickup (physcmp uses it), but respawns can't be seen; try another hook name. If there is no pickup at all, `ResetPickups` didn't make the pad available. |
| `flipreset_control` | `carflags` | first rows have `jumped` 1 and `double_jumped` 1; the dodge press at tick 51 does nothing (`dodging` stays 0, no rotation). If it flips, setting the flags doesn't remove the game's flip and the `flipreset_` tests need another way in. |
| `flipwindow_hold_173` | `seg Nt` | `jump` is 1 on exactly 24 rows, then the dodge press is on the row 173 after the first jump row. `has_flip`, `jump_active`, `jump_t`, `jump_idle_t`, `dodge_active`, `dodge_t` hold plausible values (not all nan or 0); note what `jump_idle_t` counts. |
| `ceiling_rest_throttle` | ceiling placement | the car starts with `wheels` 4 (ceiling contact) and falls off later. |
| `reset_4w_1000` | `wball_n`, `wball_mask`, `wworld_mask` (wheel contact with the ball) | the ball passes across the upside-down car's wheels around tick 21-43 after go: `wball_n` goes 2, (4), 2 there, with `w<i>_contact` 1 on the same wheels and `wworld_mask` 0 (nothing touches the world). Which bits light first says the game's wheel order (back pair first; PATCHES.md expects 0 FL, 1 FR, 2 BL, 3 BR). If `wball_n` stays 0 while `w<i>_contact` is 1, the contact's `Actor` isn't the ball's address (maybe its collision component): the w*_contact columns still tell, since the car is in the air. |
| `post_inside120_2000` | `goal_n` (`Ball_TA.OnHitGoal`) | the ball goes in off nothing (RocketSim: in the goal on tick 49): `goal_n` is 1 on one row around row 50 after go and 0 everywhere else. If it stays 0 the hook name is wrong; the goal still shows in the ball's y (past 5124 + 91), which batch 6 can use instead. |
| `post_edge_2000` | `bworld_n`, `bworld_nx/ny/nz` (`Ball_TA.EventHitWorld`) | the ball hits the post (RocketSim: tick 38): `bworld_n` > 0 on that row with a normal pointing out of the post (mostly −y, some −x), and on no row before it. If it never fires, the hook name is wrong: batch 6 then reads ball-world contact from the ball's velocity jumps (as rlcal_sim does). |
| `carcar_bump_1000` | `car2` | a bot spawns (once, takes a few seconds), sits still at (0, −1000) during the settle, `c2_valid` is 1, `bump_n` > 0 around the hit, and the bot is gone after the run. The phys.csv header's `# car2 ... team=` says which team it joined (`carcar_demo` only demolishes across teams). If the bot drives on its own while running, its `SetVehicleInput` override isn't taking: the c2_* input columns then don't describe what it did. If `SpawnBot` fails the run stops with `error: no second car`; skip batch 3. |

Fix whatever fails before batch 2 (only the affected group needs to wait).

## Batch 1: pending tests from other branches (about 1 min)

Already in `tests.rlcal`, never recorded:

```sh
calibration/rcon.py --wait "rlcal_run hitbox_roof_rest hitbox_side_rest hitbox_nose_wall ballhit_wheels_on_ball ballhit_wheels_on_ball_throttle ball_backwall_ramp_goalside ball_backwall_ramp_roll $(names speedflip_)"
```

`speedflip_*` are added by the M3 branch; if none are merged yet, `names
speedflip_` is empty. Allow about 10 s per speedflip test.

## Batch 2: mechanics, ground, boost, surfaces (about 10 min)

One run, highest priority first (M4 labs, then the trainer's ground and boost
model, then walls and the ceiling, then ball contact):

```sh
calibration/rcon.py --wait "rlcal_run $(names flipwindow_ jumptime_ flipcancel_ diagcancel_ zapdash_ halfflip_ wavedash_ chaindash_ stall_ airroll_ \
  throttle_ steer_ handbrake_ supersonic_ landing_ boost_ boostpad_ \
  wallstick_ walljump_ walldodge_ walldash_ wallslide_ ceiling_ surftrans_ flipreset_ ballland_)"
```

If RCON truncates the long command, run it as the four lines' groups
separately (same order).

| Order | Groups | Tests | Run time |
|---|---|---|---|
| 1 | `flipwindow_` `jumptime_` | 20 | 69 s |
| 2 | `flipcancel_` `diagcancel_` `zapdash_` `halfflip_` | 23 | 73 s |
| 3 | `wavedash_` `chaindash_` `stall_` `airroll_` | 22 | 68 s |
| 4 | `throttle_` `steer_` `handbrake_` `supersonic_` `landing_` | 37 | 119 s |
| 5 | `boost_` `boostpad_` | 27 | 84 s |
| 6 | `wallstick_` `walljump_` `walldodge_` `walldash_` `wallslide_` | 21 | 58 s |
| 7 | `ceiling_` `surftrans_` | 11 | 30 s |
| 8 | `flipreset_` `ballland_` | 7 | 19 s |
| | total | 168 | 520 s ≈ 9 min |

Run time is settle (1.5 s) plus the scripted segments; add a fraction of a
second per test for the hand-over.

## Batch 3: car-car (about 30 s)

Last, because spawning a bot is the least proven feature:

```sh
calibration/rcon.py --wait "rlcal_run $(names carcar_)"
```

## Batch 4 (optional): repeat for the noise floor (about 3.5 min)

Run batch 2's first three rows again (65 tests). Two recordings of the same
test give the game's own run-to-run spread (brief §12), which tells later
agents what physcmp error counts as matching.

## Batch 5: ball contact, flip resets first (about 4.5 min)

87 tests in the last section of `tests.rlcal` ("ball contact: flip resets,
pushes, shots"), none recorded yet. They answer how the game handles a
flip reset from the ball (3 or 4 wheels? one tick enough?), whether
wheel-only contact pushes the ball, whether a reset flip expires, the
extra hit impulse's cadence in continuous contact, shot power against
relative speed, spin and bounces, the goal frame, and 50/50s. Each test's
comment gives RocketSim's prediction (reset tick, ball dv, touch ticks);
reproduce one with `cargo run --release --bin rlcal_sim -- <test>`.
Needs batch 0's `reset_4w_1000` check (the `wball_*` columns). Three runs,
so a cut-short run still keeps the resets:

```sh
calibration/rcon.py --wait "rlcal_run $(names reset_ resetwin_ push_)"
calibration/rcon.py --wait "rlcal_run $(names dribble_ shotpower_ spin_ post_)"
calibration/rcon.py --wait "rlcal_run $(names fifty_)"
```

| Order | Groups | Tests | Run time |
|---|---|---|---|
| 1 | `reset_` (3 vs 4 wheels, 1 tick vs many, speeds, upright, rising/falling) | 17 | 49 s |
| 2 | `resetwin_` (dodge 0.5/1.5/3 s after a reset; controls) | 8 | 34 s |
| 3 | `push_` (wheel-only vs hitbox drops) | 8 | 22 s |
| 4 | `dribble_` (roof, flick, musty, air dribble) | 5 | 15 s |
| 5 | `shotpower_` (0-4600 head on, 30/60 deg, dodge shots) | 21 | 52 s |
| 6 | `spin_` (off-centre hits, spin into floor/wall) | 8 | 28 s |
| 7 | `post_` (posts, crossbar, corner, ceiling) | 13 | 37 s |
| 8 | `fifty_` (car2; same tick, ±1, ±2 ticks) | 7 | 25 s + bot spawn |
| | total | 87 | 262 s ≈ 4.5 min |

What to read first, per group (physcmp's `flags:` line and the phys.csv
columns `wball_n`, `wball_mask`, `hit_n`, `touch_n`, `jumped`,
`double_jumped`, `has_flip`, `dodging`, and the ball's velocity):

- `reset_`: does the dodge after the contact flip? RocketSim resets every
  test with 3+ wheels on one tick and none of the 2- and 1-wheel ones;
  `reset_3w_long` (3 wheels for 18 ticks, never 4) and `reset_3w_1t`
  settle "3" against "4". Check `wball_n` reached the wheel count the comment
  expects: the game's suspension or wheel positions may differ by a few uu,
  so read the reset against the recorded count, not the comment's.
  `reset_falling_4w`/`reset_rising_4w` show whether the game's suspension
  damping uses the car's absolute velocity, as RocketSim's does (only the
  falling one resets there). (The older `flipreset_*` tests drop the ball
  onto the wheels at 1000; in RocketSim that reaches the hitbox on ticks
  26-27, so they don't isolate wheel contact.)
- `push_` and every `reset_`: the ball's velocity change on ticks with
  `wball_n` > 0 and `hit_n` 0 is exactly 0 in RocketSim. Anything else is a
  push from the wheels (suspension: along the contact normal; friction:
  `push_pass_throttle`, `push_pass_upright`) that RocketSim lacks.
- `resetwin_`: RocketSim flips at 0.5, 1.5 and 3.0 s (the reset flip never
  expires), like the never-jumped car (`resetwin_nojump_3p0`).
- `dribble_`: `hit_n` per tick, and the ball dv on each: RocketSim adds the
  extra impulse every other tick of a continuous contact.

## Batch 6: air dribble into a flip reset (about 1 min)

7 tests in the last section of `tests.rlcal` ("air dribble into a flip
reset"), none recorded yet. Needs batch 0's `reset_4w_1000` (`wball_*`),
`post_inside120_2000` (`goal_n`) and `post_edge_2000` (`bworld_n`) checks.
Ground test first (the one the user asked for), then the mid-air ones that
isolate the reset:

```sh
calibration/rcon.py --wait "rlcal_run $(names airdribble_reset_)"
```

| Test | What it isolates | Run time |
|---|---|---|
| `airdribble_reset_ground_goal` | flat ground: hood pop, air dribble, 3-wheel reset, dodge, goal with no ball-world contact | 1.5 + 4.6 s |
| `airdribble_reset_4w` | 4 wheels on one tick after a dribble | 1.5 + 3.2 s |
| `airdribble_reset_3w` | tilted, 3 wheels (by the ray check) | 1.5 + 3.3 s |
| `airdribble_reset_dodge` | reset, dodge 15 ticks later into the ball | 1.5 + 2.1 s |
| `airdribble_reset_held` | reset, dodge 1.55 s later (no expiry) | 1.5 + 3.5 s |
| `airdribble_reset_dj` | reset, then a double jump | 1.5 + 2.1 s |
| `airdribble_reset_graze` | control: 2 wheels graze, no reset; the press does nothing | 1.5 + ~3 s |
| | total | about 32 s of game time, under a minute with hand-overs |

These are open-loop and chaotic (each comment gives the margin: about half
the ±1-tick timing shifts keep every phase in RocketSim, but a start error
of 0.1 uu already loses the reset), so the in-game run will likely diverge
from the prediction somewhere in the dribble. That still scores: compare
per tick one-step (physcmp), and read the phases off the recording:

- touches: `hit_n` rows against the comment's hitbox ticks, and the ball's
  dv on them;
- the reset: the first row with `wball_n` >= 3 (and `wworld_mask` 0), then
  `has_flip` 1 and `double_jumped` 0; compare with RocketSim given the
  recorded state (one step), not the open-loop tick;
- the use: `dodging` / `double_jumped` on the press row, and the next
  `hit_n`;
- score (ground test): `goal_n` 1 (or the ball's y past 5215) with
  `bworld_n` 0 on every row from the pop to the goal. RocketSim: goal on
  tick 550, 204 uu under the crossbar.

The wheels' push on the ball (in game, not in RocketSim yet) acts on every
`wball_n` > 0 row without `hit_n`: the ground test has 23 such rows after
its reset, `_dodge` 35, so expect its dodge touch to land a few uu off.
Re-run `rlcal_sim -- 'airdribble_reset_*'` after the push and the
post-dodge stick patches to refresh the predictions.

## Session time

| | Time |
|---|---|
| Setup (game, BakkesMod, deploy, physcmp build) | 5–10 min |
| Batch 0 and checking it | 5 min |
| Batches 1–3 | 12 min |
| Batch 4 | 4 min |
| Batch 5 | 5 min |
| Batch 6 | 1–2 min |
| **Total** | **about 37 min** (27 without batch 4 and with a quick setup) |

## After the session

```sh
calibration/physsuite.sh next-b2 <batch 2 run id>
```

physcmp's per-segment lines and physscore.py's score are as before. New lines
per test, when there is data:

- `boost:` (tests with `boost N`): boost error open loop and one step, and
  the pickup ticks in game vs RocketSim, plus the game's pad events
  (`tick:x,y+` picked up, `-` respawned).
- `flags (+on -off, open loop):` the ticks jumped, double-jumped-or-dodged
  (the game sets `bDoubleJumped` on a dodge too), has_flip and flipping turn
  on and off, game vs RocketSim. The `flipwindow_` tests are about these
  ticks, not positions.
- `car2:` (two-car tests): the second car's error and car-car hit ticks.

What each group should settle is in the comment above each test in
`tests.rlcal`; where a comment quotes a RocketSim tick (window edges, pad
radii, landing ticks), that's RocketSim's current value, the thing to check.

## Plugin changes behind these tests (RLCal.cpp)

Script (parser and runner):

- `seg 12t ...`: a segment's length in physics ticks (SetVehicleInput calls)
  instead of seconds. Game time only advances once per rendered frame, so a
  time-based segment can end a tick early or late when a frame holds several
  ticks.
- `boost N` (test): hold N (0–100) during the settle, call
  `ServerWrapper::ResetPickups` at go, and leave boost to the game. Without it
  boost is refilled every tick as before.
- `seg ... setboost N`: set the boost amount when the segment starts.
- `carflags jumped doublejumped` (test): `SetbJumped` / `SetbDoubleJumped`
  at go.
- `car2 X Y Z [rot] [vel] [angvel]` and `car2input [throttle] [steer] [boost]
  [handbrake]` (test): a bot Octane (`SpawnBot(23, "RLCal2")`) spawned when a
  test needs one, held at its state during the settle (the settle waits for
  it, up to 15 s), given the constant input while running (in its own
  SetVehicleInput call and through `SetInput`), boost kept full, removed with
  `RemovePlayer` when the next test has no car2 or the run ends. Between, a
  leftover second car is parked at (−3600, 4700).

phys.csv:

- New columns after `touch_type`, in every test: `has_flip` (`HasFlip`),
  `can_jump` (`bCanJump`), `on_wall`, `dodging` (`IsDodging`),
  `jump_active`/`jump_t`/`jump_idle_t`, `djump_active`/`djump_t`,
  `dodge_active`/`dodge_t`/`dodge_idle_t` (the components' `bActive`,
  `GetActiveTime`, `GetInactiveTime`), `time_off_ground`, `time_below_ss`;
  pad events (`pad_n`, `pad_x/y/z`, `pad_picked`, from a post-hook on
  `VehiclePickup_TA.SetPickedUp`); car-car impacts (`bump_n`, `bump_car`
  1 = ours / 2 = other, `bump_x/y/z`, `bump_nx/ny/nz`, from
  `Car_TA.ApplyCarImpactForces`).
- With `car2`: `c2_valid`, `c2_x..c2_avz` (rigid body), `c2_on_ground`,
  `c2_wheels`, its input (`c2_throttle`, `c2_steer`, `c2_boost`,
  `c2_handbrake`) and `c2_supersonic`.
- Header lines: `# body=23 team=N max_time_for_dodge=...`, `# boost=tracked
  start=N` or `# boost=refilled every tick`, and `# car2 body=... team=...`.
- The four wheel groups are always written (nan without a VehicleSim), so a
  missing VehicleSim no longer shifts the columns after them.
- Wheel contact with the ball, after the bump columns (before the c2_*
  ones): `wball_n` (wheels whose `WheelContactData.Actor` is the ball),
  `wball_mask` (bit i = wheel i, as the w<i>_* columns) and `wworld_mask`
  (wheels with `bHasContactWithWorldGeometry`). For the flip-reset tests,
  where the existing `w<i>_contact` can't tell the ball from the world.
- `goal_n` (`Ball_TA.OnHitGoal` calls since the last row), `bworld_n` and
  `bworld_nx/ny/nz` (`Ball_TA.EventHitWorld`: the ball touched world
  geometry, and that hit's normal), after `wworld_mask` (before the c2_*
  columns). For the air dribble tests: the goal, and that the ball touched
  nothing on the way.
