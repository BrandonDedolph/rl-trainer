# Next in-game calibration session

What to record next, and what the last session recorded. Recordings are game
data: they stay in the RLCal runs folder (or under `~/.local/share/rl-trainer/`),
never in the repo (brief §5, §9).

## Recorded on 2026-12-10

Every scripted test in `tests.rlcal` is now recorded at least once. Run ids
are folders under the RLCal runs folder
(`<prefix>/drive_c/users/steamuser/AppData/Roaming/bakkesmod/bakkesmod/data/rlcal/runs/`).
The game is deterministic: 64 of the 65 repeated batch 2 tests are identical
to 0.01 uu (only `wavedash_off_wall` differs, by up to 6.6 uu), and three
recordings of each `speedflip_user_median` / `speedflip_opt_*` test touch the
ball on the same tick. Any physcmp error above that is the model's.

| Run id | What | Notes |
|---|---|---|
| 20261210-171725 | batch 0, first try | old hooks: boost never fell, `pad_n`/`bump_n` stayed 0 (fixed, see below) |
| 20261210-172036, -172140, -172223 | batch 0 re-checks | hook probes, then the fixed pad and bump hooks |
| 20261210-172247 | batch 1: `hitbox_*`, `ballhit_wheels_on_ball*`, `ball_backwall_ramp_*`, `speedflip_user_median`, `speedflip_opt_*`, `goalpost_*` (17) | |
| 20261210-172410 | batch 2 (168) | `stall_*` and `flipwindow_air_nojump*` invalid: stale jump flags (re-recorded in -173802) |
| 20261210-173255 | batch 3: `carcar_*` (5) | |
| 20261210-173316, -173351 | `speedflip_user_median`, `speedflip_opt_*` repeats | identical touch ticks |
| 20261210-173425 | batch 4: batch 2's rows 1-3 again (65, noise floor) | `stall_*`/`flipwindow_air_nojump*` stale flags again |
| 20261210-173802 | `stall_*`, `flipwindow_air_nojump*` with clean flags (8) | use these, not -172410's |
| 20261210-174502 | `reset_4w_1000` (`wball_*` check) | passes: back pair (BL+BR) first |
| 20261210-174512 | batch 5: `reset_*`, `resetwin_*`, `push_*` (33) | |
| 20261210-174647 | batch 5: `dribble_*`, `shotpower_*`, `spin_*`, `post_*` (47) | |
| 20261210-174846 | batch 5: `fifty_*` (7) | |

## Recorded on 2026-12-10, second session (2026-12-10b)

Findings: `docs/mechanics/findings/session-2026-12-10b.md`. Tests: the
`session 2026-12-10b` section at the end of `tests.rlcal`.

| Run id | What | Notes |
|---|---|---|
| 20261210-191224 | batch 0 | all pass (boost falls, pad and bump events, clean flags, `wball_*` identical to -174502) |
| 20261210-191313 | `touchcad_*` (41), `autoroll_ball_*` (9) | wheel masks match RocketSim's to the tick in every test |
| 20261210-191529 | `frame_*` (117) | ball only; car parked |
| 20261210-191751 | `ramp_*` (51), `fifty2_*` (23) | |
| 20261210-192021 | `airroll_*` (7), `ballland_roof`, `ballland_nose` | clean flags: use these, not -172410's |
| 20261210-192210 | repeats (52 tests from all the groups above) | 50 identical; `autoroll_ball_onewheel*` diverge (body on the ball at the start) |
| 20261210-192621, -192832, -193044, -193255, -193506 | `speedflip_manual_diag_right`, `_diag_left`, `_offcenter_right`, `_offcenter_left`, `_center` (20 each), the user on the DualSense | 98 of 100 with input (`diag_right_01` empty, `_02` 10 ticks: the user was just picking up the pad), 91 hit the ball. Analysed with `speedflip --fit`: docs/mechanics/findings/user-kickoffs-2026-12-10.md |

The bot car2's hitbox differs between runs, whatever its body says
(docs/mechanics/fifty-fifty.md). Score these runs with physcmp's `--car2`:
-173255 Octane (the default), -174846 `--car2=dominus`, -191751
`--car2=hybrid`.

## Recorded on 2026-12-24

Findings: `docs/mechanics/findings/replay-physics.md`. Game build
261215.33795.537503, which needs BakkesMod 231 (229 stops at "Unable to verify
epic version").

| Run id | What | Notes |
|---|---|---|
| 20261224-191916 | `reset_4w_1000`, `shotpower_1000` | identical to 2026-12-10 |
| 20261224-191930 | `rp_*` (58) | touches from replays; RocketSim within 1 uu/s in 55 |
| 20261224-193203, -193254, -193330 | `raymin_*` (88) | shortest wheel ray that counts: 17.08 uu (PATCHES #62) |

## Next batch: 50/50 re-record with car2's hitbox and hits (`fifty_*` 7, `fifty2_*` 23, `carcar_*` 5)

The plugin now writes `# hitbox car=1|2` header lines (both cars'
`GetLocalCollisionExtent`/`Offset`), car2's `Car_TA.OnHitBall`
(`c2_hit_*`) and which car each `OnCarTouch` came from (`touch_car`).
Rebuild and deploy it first (`calibration/plugin/build.sh`, `deploy.sh`).

```sh
calibration/rcon.py --wait "rlcal_run $(names fifty_) $(names fifty2_) $(names carcar_)"
cargo run --release --bin physcmp -- <run id>   # no --car2: from the header
```

About 2 minutes of game time. Check, in this order:

1. The `# hitbox car=2` line: which preset physcmp picked (the `car2:` line
   says `hitbox X (header)`). If it isn't Octane, the bot is still random.
   Then try removing and re-spawning the bot until its extent matches ours
   (a plugin change), so every 50/50 is Octane against Octane.
2. `ball touches by car`: the game's per-car touch ticks should equal
   RocketSim's one-step ticks for each car.
3. With two Octanes: `fifty_same_tick` and `fifty2_same_1800` should be a
   draw (RocketSim: ball straight up, vy about 0). That is the 🧪 claim in
   fifty-fifty.md.
4. The residual both-cars-hit ticks (20–50 uu/s in `fifty2_sideflip`,
   `fifty_boost_vs_drive`, `fifty2_same_1000`, `fifty2_early_halft`):
   still there with the hits attributed?
## Next batch: zap dash (`zapdash2_*`, 17 tests)

The zap dash as the community defines it (docs/mechanics/zap-chain-dash.md):
nose-down landing on the front wheels, a stick-centred jump while only they
touch, then a forward flip as the front pops up. The scripts are open loop
and start from flat ground, so no one needs to be at the controls.

```sh
calibration/rcon.py --wait "rlcal_run $(names zapdash2_)"
calibration/physsuite.sh zapdash2 <run id>
```

Game time: about 60 s (16 tests of 1.5 s settle + 220 ticks, and
`zapdash2_chain_x3` at 1.5 s + 570 ticks), about 2 minutes with the
plugin's teleports. What to check, per test, is in its comment: the ticks of
each press (double jump, flip, or a ground jump in `jumped`), the 3+-wheel
ticks, and the end speed (RocketSim: 1670 for `zapdash2_opt`, 1580 for
`zapdash2_wavedash_ref`). The questions the run settles:

1. Is a stick-centred press with only the front wheels down a double jump in
   the game, and does the landing a few ticks later clear it (so the flip
   works)? `zapdash2_opt`, `_press_m1`.
2. A press on the landing tick (`zapdash2_press_p1`, tick 111): RocketSim
   applies the press and then clears the flags on the same tick, so it
   reports "nothing" while the car still gets the impulse. Same as the
   game?
3. The front pop-up: the front wheels leave on 122 and the flip window is
   126-130 in RocketSim (`_flip_m2` … `_flip_p2`).
4. Too early: `zapdash2_flip_early_6`/`_10` must be ground jumps (`jumped`
   +116 / +120), not dodges.
5. The chain's three hops identical (on_ground +114/+314/+514).
## Next speedflip batch: the re-searched optima (v2)

`speedflip_opt_*_v2` (fastest) and `speedflip_coach_*` (coached), 10 tests at
the end of `tests.rlcal`, searched on RocketSim with #44-#46. Run:

```sh
calibration/rcon.py --wait "rlcal_run speedflip_opt_center_left_v2 speedflip_coach_center_left speedflip_opt_diag_right_right_v2 speedflip_coach_diag_right_right speedflip_opt_diag_left_left_v2 speedflip_coach_diag_left_left speedflip_opt_offcenter_right_left_v2 speedflip_coach_offcenter_right_left speedflip_opt_offcenter_left_right_v2 speedflip_coach_offcenter_left_right"
cargo run --release --bin rlcal_kickoff -- <run dir> <the same names>
```

RocketSim's touch ticks (game should match within 1). These were computed
before #47 (the pad pickup); the off-centre ones may move with it, so re-run
`rlcal_kickoff` on them (no game needed) before comparing:

| test | touch | landing (3+ wheels) |
|---|---|---|
| `speedflip_opt_center_left_v2` | 297 | 192 |
| `speedflip_coach_center_left` | 297 | 191 |
| `speedflip_opt_diag_right_right_v2` | 228 | 192 |
| `speedflip_coach_diag_right_right` | 229 | 192 |
| `speedflip_opt_diag_left_left_v2` | 228 | 194 |
| `speedflip_coach_diag_left_left` | 229 | 200 |
| `speedflip_opt_offcenter_right_left_v2` | 258 | 192 |
| `speedflip_coach_offcenter_right_left` | 260 | 205 |
| `speedflip_opt_offcenter_left_right_v2` | 258 | 191 |
| `speedflip_coach_offcenter_left_right` | 258 | 193 |

This settles whether the new optima hold in game (the old ones lost 3-14
ticks to the cancel lag). Results go in
docs/mechanics/findings/speedflip-optimum.md.

## Still pending

- `gamepad_*`: driven by `calibration/gamepad.py` (a virtual uinput pad), so
  run them with the user's controller put down.
- Done: the auto-roll and sticky force with wheels on the ball (PATCHES
  #57: 191313 one-step 0.643 → 0.290 uu/s, other runs unchanged) and the
  OnCarTouch cadence (#58: ≥ 18 ticks since the last touch, only on a
  wheel join; touch ticks now match in 46 of 50 191313 tests). Still open:
  `autoroll_ball_lean_0`'s leftover roll (no throttle, 2–3 uu/s on ticks
  191–212; not the ball wheels' side friction or stickiness), and whether
  a body hit restarts the wheels' 18-tick wait. That needs a pass where
  the body touches the ball before a wheel joins without throwing it off;
  none found in RocketSim yet.
- Goal frame and back-wall ramp: dense ball-only data in -191529 and -191751
  for a mesh fix (post, crossbar, corner and ramp sweeps; side-wall ramp
  matches). Spin hardly matters, so check the mesh's edge geometry first.
- 50/50s: `fifty2_*` in -191751 isolate the two-car case (same-tick and
  half-tick sweeps, offsets, pinned ball). Check first whether car2's
  recorded state is a tick out of step with ours: the game's ball changes
  velocity a tick before RocketSim's in several of them.
- A car on the wall with wheels on the ball, and a ball beside the car
  (one side's wheels on it): no geometry found in RocketSim where the body
  stays off the ball.
- The decisive 3-wheel reset run is `reset_3w_1t`, `reset_3w_1t_y` and
  `reset_3w_long_x`, not `reset_3w_long`: in the game the wheels push the
  ball away and `reset_3w_long` never gets past 2 wheels (RocketSim reaches
  3). A variant that keeps 3 wheels on the ball for many ticks needs a
  slower approach, designed against the game's push.
- Batch 4's noise run covers batch 2's mechanics rows only; walls, pads and
  ball contact have one recording each (the determinism above makes more
  repeats low value, except for wall contacts).

## Batch P: pinches and pogos (not recorded yet)

94 tests, `pinch_*` and `pogo_*` (the last section of `tests.rlcal`; what
RocketSim predicts and what each should settle:
`docs/mechanics/findings/pinch-pogo.md`). About 3.6 min of game time with
the settles (216 s; the `pinch_car_*` ones also spawn the bot). Needs the
plugin rebuilt and deployed: segments can now end early with `until`.
`names` is the helper under "Re-running a group" below.

```sh
# P0 (6 s): check `until`. In phys.csv the `seg` column must step where
#   `rlcal_sim --ticks` says (its `seg` column): pogo_keepup_tap jumps on
#   ticks 1, 112 and 193 (`until ballbelow 300` ends segments 0, 4 and 8;
#   segment 3's `until onground` runs to its 40-tick limit), and
#   pinch_ground_flip_d600 jumps on tick 36 (`until balldist 600`) and dodges
#   on 44. A few ticks off is the game's physics; segments that never end
#   early mean the condition isn't firing.
calibration/rcon.py --wait "rlcal_run pogo_keepup_tap pinch_ground_flip_d600"
# P1 (24 s, most informative): the wall pinch angle and speed sweeps. The
#   head-on test and the 50 deg ones decide how the game stacks the extra
#   impulse and the wall (per-tick ball dv and hit_n on ticks 12-15).
calibration/rcon.py --wait "rlcal_run $(names pinch_wall_air)"
# P2 (80 s): ground, ceiling and the corner pogos.
calibration/rcon.py --wait "rlcal_run $(names pinch_ground_ pinch_ceiling_ pogo_corner_)"
# P3 (113 s): the rest of the wall, the goal frame, two cars, the other pogos.
calibration/rcon.py --wait "rlcal_run $(names pinch_wall_base pinch_wall_down pinch_wall_along pinch_wall_kuxir pinch_wall_back pinch_wall_corner pinch_post_ pinch_car_ pogo_keepup pogo_flip pogo_ontop pogo_trapped)"
```

Score each run with `calibration/physsuite.sh <label> <run id>`; the
pinch numbers to compare are the ball's speed after each touch and the
ticks with `hit_n` (how many extra impulses the game gives per pinch).

## Batch A: air dribble into a flip reset (not recorded yet)

7 tests, `airdribble_reset_*` (the "air dribble into a flip reset" section
of `tests.rlcal`; findings: `docs/mechanics/findings/air-dribble-reset.md`).
Needs the plugin rebuilt and deployed: phys.csv gains `goal_n` and
`bworld_n*` (see "Plugin changes" below). Check those two first, then the
ground test (the one the user asked for), then the mid-air ones that
isolate the reset:

```sh
# A0 (5 s): check goal_n and bworld_n.
#   post_inside120_2000: the ball goes in off nothing (RocketSim: in the goal
#   on tick 49): goal_n is 1 on one row around row 50 after go, 0 elsewhere.
#   If it stays 0 the hook name is wrong; the goal still shows in the ball's
#   y (past 5124 + 91).
#   post_edge_2000: the ball hits the post (RocketSim: tick 38): bworld_n > 0
#   on that row with a normal pointing out of the post (mostly -y, some -x),
#   and on no row before it. If it never fires, read ball-world contact from
#   the ball's velocity jumps instead (as rlcal_sim does).
calibration/rcon.py --wait "rlcal_run post_inside120_2000 post_edge_2000"
# A1 (about 32 s of game time):
calibration/rcon.py --wait "rlcal_run $(names airdribble_reset_)"
```

| Test | What it isolates | Run time |
|---|---|---|
| `airdribble_reset_ground_goal` | flat ground: hood pop, air dribble, 4-wheel reset, dodge, goal with no ball-world contact | 1.5 + 4.7 s |
| `airdribble_reset_4w` | 4 wheels on one tick after a dribble | 1.5 + 3.2 s |
| `airdribble_reset_3w` | tilted, 3 wheels | 1.5 + 3.3 s |
| `airdribble_reset_dodge` | reset, dodge 14 ticks later into the ball | 1.5 + 2.1 s |
| `airdribble_reset_held` | reset, dodge 1.54 s later (no expiry) | 1.5 + 3.5 s |
| `airdribble_reset_dj` | reset, then a double jump | 1.5 + 2.1 s |
| `airdribble_reset_graze` | control: 2 wheels graze, no reset; the press does nothing | 1.5 + 2.7 s |

These are open-loop and chaotic (each comment gives the margin: a start
error of 0.1 uu already loses the reset), so the in-game run will likely
diverge from the prediction somewhere in the dribble. That still scores:
compare per tick one-step (physcmp), and read the phases off the recording:

- touches: `hit_n` rows against the comment's hitbox ticks, and the ball's
  dv on them;
- the reset: the first row with `wball_n` >= 3 (and `wworld_mask` 0), then
  `has_flip` 1 and `double_jumped` 0; compare with RocketSim given the
  recorded state (one step), not the open-loop tick;
- the use: `dodging` / `double_jumped` on the press row, and the next
  `hit_n`;
- score (ground test): `goal_n` 1 (or the ball's y past 5215) with
  `bworld_n` 0 on every row from the pop to the goal. RocketSim: reset on
  tick 485 (4 wheels), dodge 501, its touch 503, goal on tick 561, 202 uu
  under the crossbar.

## What the 2026-12-10 recordings say (against main's RocketSim)

Historical: this is what the first session found against the RocketSim of
that day. Since then 1 is #44 (the lag is 5 ticks: the press tick and D+1…D+4
get the full flip torque, the cancel acts from D+5), 2 is #50–#56, 3 is #45,
4 is #47, 7 is #46, and 6 is partly #59. 5 (50/50s) is still open. The
current rules are in docs/mechanics/.

Patch candidates, biggest effect first (numbers from physsuite/physcmp,
rlcal_kickoff and rlcal_sim on the runs above):

1. Flip cancel lag: after a dodge the game keeps the full flip torque for
   the press tick and the 4 after it whatever the stick says (first read as
   "about 4 ticks"; #44 measured it) (pitch rate −1.90, −3.72, −5.50
   rad/s with or without an opposing stick); RocketSim cancels from the
   first tick (`flipcancel_front_1`: one-step dav 1.87 on each of the 2
   ticks after the dodge; `flipcancel_front_4`: the cancel shows 1 tick
   later in game). It's why every `speedflip_opt_*` (cancel 1 tick after the
   dodge) is slower in game than in RocketSim: touch +14 ticks (center),
   +9 (diagonals), +3 (off-centre), while the user's median (cancel 8 ticks
   after) is 1 tick faster in game.
2. Wheels push the ball: every tick a wheel's suspension ray is on the ball,
   the ball gets a fixed push per wheel along the contact normal (first
   estimated at ~1.4 uu/s; the fit is 1.667, #50) (4 wheels hold
   a falling ball against gravity); RocketSim's push was exactly 0 (fixed:
   PATCHES #50, 1.667 uu/s per wheel per tick). Over a
   contact that's 20-210 uu/s, enough to keep long contacts at 2 wheels in
   game where RocketSim reaches 3-4 (`reset_4w_long`, `reset_3w_long`,
   `reset_upright_4w`). The first wheel contact also fires
   `Ball_TA.OnCarTouch` (HitType 3) in game.
3. Flip window 1 tick short in RocketSim: full jump, dodge or double jump at
   174 ticks after the press works in game (175 doesn't), RocketSim stops at
   173; one-tick jump off the ceiling: 153 works in game, RocketSim stops at
   152.
4. Boost pads: small pads are picked up 2-6 ticks earlier and further to
   the side in game (dx 148 and 160 picked up, RocketSim misses them); the
   height edge differs (z 158: RocketSim picks up, the game doesn't; z 168:
   the game does, late). Big pads match to a tick.
5. 50/50s (`fifty_*`): one-step ball dv on touch ticks 35-1470 uu/s, car-car
   hit ticks off by up to 13; single-car shots (`shotpower_*`) match to
   < 1 uu/s.
6. Ball on the goal frame and the back-wall ramp beside the goal: one-step
   ball dv up to 325 uu/s on the bounce tick (`ball_backwall_ramp_*`),
   10-60 on the crossbar/posts (`post_bar_3500` 60, `post_corner_2000` 22).
7. A dodge pressed while the wheels still touch the wall just after a wall
   jump (6 ticks): the game ignores it, RocketSim dodges (`walldash_up_x3`,
   `walldodge_noseup_direct`, one-step dv 300-500). Check first whether
   physcmp's set_car (#8 amendment) causes it.

Matches (one-step dv rms < 0.5 uu/s): throttle, steer, handbrake,
supersonic, landing, jumptime, halfflip, diagcancel, wallstick, walljump,
wallslide, ceiling, surftrans, boost use, car-car bumps and demos (hit ticks
exact), stalls, shot power, spin, dribble touches, flip resets with 3+
wheels on one tick (game and RocketSim reset on the same tick), the reset
flip's window (0.5, 1.5, 3 s all flip in both).

## Session setup that worked without anyone at the controls

1. `scripts/rl-noeac.sh on` (the Epic launcher must not be running), then
   launch through the launcher with the window rule below; `rl-proton.sh
   game` on its own exits at once (no Epic auth).
2. Hyprland: `hyprctl repl 'o.window({ class = "^(rocketleague.exe|EpicGamesLauncher|bakkesmod.exe)$" }, { workspace = "11 silent", no_initial_focus = true, focus_on_activate = false })'`,
   then start `scripts/rl-noeac.sh launch` with
   `hl.dsp.exec_cmd(..., { workspace = "11 silent" })`. Undo the rule with
   `hyprctl reload config-only` afterwards. The game still took monitor focus
   (DP-2) once while starting.
3. BakkesMod's GUI stops at "unsupported version of Rocket League, inject
   anyway?" (Yes/No) on every start, and keys sent to it without focus don't
   reach it. Inject with its helper instead, once the game is at the title
   screen: `64bitbminjector.exe <wine pid> 'C:\users\steamuser\AppData\Roaming\bakkesmod\bakkesmod\dll\bakkesmod.dll'`
   run through `scripts/rl-proton.sh exec`; the wine pid of RocketLeague.exe
   is the injector log's "Rocket league process ID" (376 both times).
4. `calibration/plugin/deploy.sh --reload`, then
   `calibration/rcon.py load_freeplay` (deploy now allows it over RCON).
5. Afterwards: close the game window (on 2026-12-10b the process kept running
   after its window closed and needed a SIGTERM), quit the launcher, `scripts/rl-noeac.sh
   off`.

## Re-running a group

Run a group with `calibration/rcon.py --wait "rlcal_run <names>"`; score it
with `calibration/physsuite.sh <label> <run id>`. For the kickoff tests,
`cargo run --release --bin rlcal_kickoff -- <run dir> <tests>` gives the
touch tick, time to ball and landing tick, RocketSim against the recording;
`cargo run --release --bin rlcal_sim -- <test|prefix*>` gives RocketSim's
prediction for any test. To list a group's names from prefixes:

```sh
names() { for p in "$@"; do grep -o "^test $p[^ ]*" calibration/tests/tests.rlcal | cut -d' ' -f2; done | tr '\n' ' '; }
```

## Reading physcmp's output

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
  `ServerWrapper::ResetPickups` at go, zero the boost component's
  `UnlimitedBoostRefCount` (free play's unlimited boost, 1 there) until the
  test ends, and leave boost to the game. Without it boost is refilled every
  tick as before. A pad already under the car at go is taken at once: the go
  row already shows its boost (`boostpad_small_respawn`, `_big_respawn`;
  an earlier note here said otherwise, docs/mechanics/findings/boost-pads.md).
- `seg ... setboost N`: set the boost amount when the segment starts.
- `carflags jumped doublejumped` (test): `SetbJumped` / `SetbDoubleJumped`
  at go; without it both are cleared at go (teleporting keeps the previous
  test's). A car given `carflags jumped` has no flip in the game: its window
  runs from the jump component's last jump, not from the flag
  (`resetwin_jumped_144t`).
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
  pad events (`pad_n`, `pad_x/y/z`, `pad_picked` 1 picked up / 0
  respawned, from post-hooks on `VehiclePickup_TA.OnPickUp` and `OnSpawn`);
  car-car impacts (`bump_n`, `bump_car` 1 = ours bumped / 2 = the other,
  `bump_x/y/z`, `bump_nx/ny/nz`, from `Car_TA.BumpCar`; a demolition from
  `Car_TA.Demolish` counts too, `bump_car` −1 ours / −2 the other, no
  location). `SetPickedUp` and `ApplyCarImpactForces` never reach a hook.
- Probe hooks: `# probe <function> calls=N first_tick=T` header lines for
  `Car_TA.EventHitCar`, `Car_TA.OnRigidBodyCollision` and
  `VehiclePickup_TA.EventPickedUp`, for the next hook hunt.
- With `car2`: `c2_valid`, `c2_x..c2_avz` (rigid body), `c2_on_ground`,
  `c2_wheels`, its input (`c2_throttle`, `c2_steer`, `c2_boost`,
  `c2_handbrake`) and `c2_supersonic`.
- Header lines: `# body=23 team=N max_time_for_dodge=...`, `# boost=tracked
  start=N (pads reset at go) unlimited_refcount_was=K` or `# boost=refilled every tick`, and `# car2 body=... team=...`.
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
