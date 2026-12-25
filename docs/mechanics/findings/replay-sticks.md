# Findings: a double reset goal, sticks rebuilt from the replay

2026-12-24. Legend as in `docs/mechanics/README.md`. A replay has no pitch, yaw
or roll. `src/bin/replay_sticks.rs` solves them so that RocketSim follows the
replay's car and ball. Clip: "pot 1" (the user's, local, never committed),
the opponent's play, frames 8391-8500: air dribble, flip reset, flip into a
second reset, flip, goal. The result is `rp_double_reset_goal` in
`calibration/tests/tests.rlcal`.

## Played in the real game (runs 20261224-201700, -201710, -201730)

| tick | RocketSim | game, runs 1 and 3 |
|---|---|---|
| first reset | 197 | 197 |
| flip | 293 | 293 |
| second reset | 341 | 340 |
| flip | 452 | 452 |
| last hit | 534 | 537 |
| goal | 687 | 700 |

- ✅ Both resets and the goal happen in the game in 2 of 3 runs. Those two are
  the same tick for tick. RocketSim's car is within 1.5 uu until tick 350, 30 uu
  off at the last hit.
- Run 2 failed before the first touch: same inputs, but its pitch differed from
  the first tick. The game's `dodge_idle_t` was 0.11 s at the start (13 s in run
  1), so a dodge had just ended: most likely state left over from the run
  before 🧪. RLCal doesn't clear it; check `dodge_idle_t` when repeating a test.
- It is one set of open-loop sticks, not a robust plan: how much start error it
  survives wasn't measured.
- They aren't proven to be the player's own sticks. The replay's path isn't
  matched exactly: at the last hit the car is about 70 uu from it.

## What it took

- The first set (`rp_double_reset`, run 20261224-200250) gave two resets and a
  goal in RocketSim, but only the first reset in the game. That led to PATCHES
  #64; with it (and #63) RocketSim also misses the second reset, and stays
  within 30 uu of the game for 600 ticks.
- The car has to follow the ball, not the replay's path: a ball 15 uu/s off
  after the first reset ruins the second one.
