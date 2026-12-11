# Air dribble into a flip reset (and a goal)

Findings from designing the `airdribble_reset_*` calibration tests
(`calibration/tests/tests.rlcal`, batch A in `SESSION_NEXT.md`). None of it
is verified in game yet: every claim is 🧪 (RocketSim, this repo's patched
`vendor/`) unless marked otherwise, and names the test that will check it.
Tools: `airdribble_search` (finds the scripts) and `rlcal_sim` (plays one,
prints touches, wheels on the ball, flags, goal; `--rlrec` writes a replay).
Tick N is the Nth scripted tick after go.

Already measured in game (other agents' batch 5 run, for context): ✅ 3
wheels on the ball reset the flip, on the first tick with 3; 2 never do.
✅ The wheels push the ball (~1.4 uu/s per wheel per tick), and a wheel
contact counts as a touch. ✅ For ~4 ticks after a dodge the game ignores
the stick. All three are now in RocketSim (vendor/PATCHES.md #44, #50-#58),
and the numbers below are on that physics plus #59 (main 8c6894b).

## On the patched physics (#50-#59)

- 🧪 The old ground-to-goal script (found before #50-#56) no longer
  resets: its wheels reach the ball as before, but only 2 at a time
  (FR+FL 483-519), so the press at 493 does nothing. The dribble's touches
  are unchanged to the tick (they're hitbox touches), and the ball still
  drifts into the goal at tick 553 without the flip.
- 🧪 Re-searched (`airdribble_search airdribble_reset_ground_goal --from
  tests.rlcal`, segment hill climbing from the old script, 15 min, 6
  threads): moving the start 43 uu back and retiming the roll under the
  ball gives a 4-wheel reset on the second wheel tick (BR 484, all four
  485), dodge 501, touch 503 (694 uu out), goal 561. The pop and the
  dribble are the old script's to the tick.
- 🧪 The search's first answer scored by carrying the ball to the goal
  mouth on the dribble and touching it with the dodge 3 ticks before the
  line. The objective now also requires the dodge's touch at least 500 uu
  from the goal line (`MIN_SHOT_DIST`).
- 🧪 The mid-air tests keep their resets on the new physics (ticks move by
  at most one: `_dodge`/`_held`/`_dj` reset on 172, `_4w` 325, `_3w` 326);
  #57-#59 change none of their outputs beyond a tick of hitbox contact.
- 🧪 On a tick the wheels land on the ball the car loses far more speed
  than the ball gains: `airdribble_reset_4w` tick 325, all four wheels,
  the car's velocity changes by (0, -288, 74) uu/s, the ball's by 5.5. Car
  mass 180 against the ball's 30 would give the ball ~1700 if momentum
  were exchanged; the suspension pushes against the ball as against a
  static object (#51) and the push itself is the small #50 term. Not yet
  checked in game (`_4w` and `reset_4w_1t` recordings: the car's dv on
  the first `wball_n` 4 row).

## How the sequences were found

- 🧪 Blind search over constant-input segments (hill climbing on stick,
  boost and lengths) doesn't find a ground-to-goal sequence: it makes
  scripts with 50+ segments that touch the ball a few times far apart and
  let it bounce. What works is tuning a feedback controller (25 parameters:
  pop timing, aim lead, boost gates, reset approach, dodge trigger) and
  writing its per-tick input out as `seg Nt` lines, which RocketSim then
  replays exactly. The air phase becomes ~30-50 segments of 1-12 ticks.
- 🧪 The objective has to forbid shortcuts, or the search takes them: the
  car rolling the ball along the floor and "resetting" by driving over it;
  carrying the ball into the goal before the reset; resetting just above
  the floor. The final rules: dribble touches count only with the ball
  above 250 uu (ground) / 300 uu (mid-air) and the car off the world; the
  reset only with the ball above 350 / 450 uu; no ball-world contact from
  the pop to the use (to the goal for the ground test); no car-world
  contact (wheels or body) from takeoff to the use; a goal only after the
  reset flip's touch.

## The pop (ground test)

- 🧪 A consistent pop from flat ground, in RocketSim: car at rest, ball
  400 uu ahead rolling toward it at ~290 uu/s, full throttle, no boost. The
  nose meets the ball after 54 ticks and sends it forward (dv ~1100, mostly
  +y, 353 up); the car keeps driving under it, and the ball bounces on the
  hood/roof four times (ticks 167-230, dv 60-500, car on the ground: a hood
  dribble). A full 24-tick jump at tick 234 with the stick almost centred
  then pops it (touch 235, dv 377, mostly up). Test:
  `airdribble_reset_ground_goal` (rows `hit_n` 54-237).
- 🧪 This is the least robust phase: moving the drive-to-jump boundary or
  the jump's release by one tick loses the reset later (0/8 of those
  shifts survive), and a start error of 1 uu in the car's or ball's
  position usually loses the dribble before its second air touch.

## Touch patterns that keep the ball

- 🧪 On the nose with boost held and the stick pulling up, the ball stays
  on for a continuous contact (`dribble_air_nose`: 56 ticks) or, steered by
  the controller, as a train of 1-4-tick touches every 15-40 ticks, each
  with dv 60-370 uu/s; the extra hit impulse lands on every other tick of
  a contact (Ball.cpp `_OnHit`, see `dribble_*`). Ground test: air touches
  at 265, 298, 313, 366, 401 with the ball 220-414 uu up and the car
  ~100 uu below and behind it; mid-air tests: 10-15 touches in 2 s.
- 🧪 The dribble's input boundaries are the sensitive ones after the pop:
  in the ground test 5/22 of the ±1-tick shifts there keep every phase; in
  `airdribble_reset_dodge` every shift of its dribble boundaries 4-11
  loses the reset.

## Getting the wheels on the ball

- 🧪 What reset quickly (on the first or second wheel-contact tick, with
  closing speed, so the in-game push shouldn't have time to break it up):
  - ground test: the car rolls upside down under the ball while both fly
    toward the goal at ~1820 uu/s, and its wheels come up into it: BR on
    484, all four on 485 (reset on 485), ball 100 uu above the car's
    origin;
  - `airdribble_reset_4w`: the car comes down on a ball falling faster
    than it (car −799, ball −928 uu/s): all four wheels on one tick (325);
  - `airdribble_reset_dodge`/`_held`/`_dj`: both rising slowly at ~1300
    uu: FR on 170, FR+FL 171, FR+FL+BR on 172 (reset).
- 🧪 Approaches that rested the wheels on the ball for a long time
  (dozens of ticks) were penalised: in game the push (≈1.4 uu/s per wheel
  per tick) separates them, and long-contact tests stalled at 2 wheels
  there (✅ batch 5). The ground test still has 16 wheel-only ticks after
  its reset before the dodge.
- 🧪 `airdribble_reset_3w` gets 3 wheels (FL+BR+BL on 326), by
  RocketSim's own `wheels_on_ball` (#55); the old ray-sphere stand-in
  agreed, while the plain wheel-contact flags showed four. Read `wball_n`
  in game; `reset_3w_*` settles 3 vs 4 more cleanly.
- 🧪 The reset in the middle of a dodge: in `airdribble_reset_4w` the
  wheels land on the ball again 2 ticks after the dodge and restore the
  flip a second time (tick 330).

## Timing windows

- 🧪 The reset flip doesn't expire: `airdribble_reset_held` dodges 185
  ticks (1.54 s) after its reset and flips (RocketSim clears `hasJumped` on
  the reset, so the 1.25 s double-jump window never starts; also
  `resetwin_*`). A plain jump after a reset double-jumps
  (`airdribble_reset_dj`).
- 🧪 Sensitivity (fraction of ±1-tick shifts of one boundary that keep
  every phase): ground test 39/70 (the drive, jump and pop boundaries all
  fail), mid-air `_dodge` 31/56.
- 🧪 Start errors: 0/64 samples of ±1 uu / ±1 uu/s keep the reset in the
  ground test (1/64 in the mid-air ones), and 0/12 at ±0.1. Each touch
  multiplies an error, so open-loop scripts can't be robust to the start;
  in game they're for per-tick one-step comparison, and a missed reset is
  expected.

## Reset → flip → goal geometry

- 🧪 Ground test: at the reset the car is upside down ~100 uu under the
  ball (ball at z 354), 965 uu from the goal line, both moving toward the
  goal at ~1820 uu/s. 16 ticks later a forward-left dodge (stick pitch
  −0.55, yaw −0.85, held after the press: no cancel) hits the ball 2 ticks
  after the press, 694 uu out (dv 980 over 503-505: +815 x, then 1678 y,
  224 z), and it crosses the goal line 56 ticks later at x 367, z 349:
  202 uu under the crossbar and 434 inside the post. The ball touches
  nothing else from the pop at tick 235 to the goal (tick 561). Will be
  checked with `goal_n` and `bworld_n` (new phys.csv columns; batch A0
  checks them with `post_inside120_2000` and `post_edge_2000`).
- 🧪 The dribble is low (ball under ~420 uu): with the reset required
  above 450 uu the search found no goal in 7 minutes, and the dodge's touch
  lifts the ball (+484 uu/s here), so a higher reset needs a shot aimed
  down to stay under the crossbar (642 uu). Not explored further.

## Files

- Tests: `airdribble_reset_ground_goal`, `airdribble_reset_4w`,
  `_3w`, `_dodge`, `_held`, `_dj`, `_graze` (control).
- Replay of the ground test in RocketSim: `rlcal_sim --rlrec
  data/recordings/airdribble_reset_goal.rlrec airdribble_reset_ground_goal`
  (`rec_demo --check` re-simulates it exactly, with tracked boost).
- Search: `cargo run --release --bin airdribble_search -- <test>
  --controller --secs S [--robust-n 6] [--car-y Y --ball-ahead D]
  [--params ...]`; `--check <file>` scores a script's robustness.
