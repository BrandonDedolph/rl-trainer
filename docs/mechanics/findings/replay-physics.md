# Findings: RocketSim against real replay files

Three `.replay` files stepped through RocketSim (2026-12-24): each frame's car
and ball put in an arena, run to the next frame (4-6 ticks), compared. Legend
as in `docs/mechanics/README.md`. Tool: `src/bin/replay_physcmp.rs`; import:
`src/import.rs`. Files (local, never committed): the Pulsar 1v3 LAN game
(ballchasing 641d15aa) and two of the user's online games, "pot 1" and "bot".

## Which replays can be used

- ✅ The network frame times are not exact. Distance moved over mean velocity
  gives the ticks between samples as a whole number.
- ✅ In some files every car and the ball are sampled on the same ticks (the
  three above). In the others looked at (two 3v3 series, "breezi",
  "double reset", "ok") cars and ball run on different ticks; the offset
  typically wanders 4-6 ticks and up to 13, so a car is tens of uu from its
  true place relative to the ball. Those are for technique, not touches.
- ✅ In those files each actor's own motion still gives the ticks between its
  samples. Clips (`replay_import`) time the car and the ball separately that
  way; using the ball's ticks for both made the car shake (median speed change
  per tick 51 uu/s, now 6.4, as in an in-step file). The offset between the two
  is only set from the frame times' average, so it's approximate.
- ✅ `Car_TA:DodgesRefreshedCounter` counts flip resets. `AirActivateCount`
  going to 0 misses resets where the flip was unused.
- Pitch, yaw and roll are not in the file. Button and steer values lag the
  motion by a few ticks.

## Results

| | n | Error over one step |
|---|---|---|
| Ball, free flight | 4713 | 0.01 uu, 0.03 uu/s (median; Pulsar game) |
| Car, flying | 449 | median 0.01 uu, 0.03-0.05 uu/s, sticks fitted to the rotation |
| Car, driving | 3558 | 80% within 1 uu/s, nothing fitted |
| Powerslide, amount fitted | 564 | median 0.02-0.03 uu, 0.3-0.7 uu/s |
| Clean ball touch, body | 296 | median 0.8-2.7 uu/s; 60% within 5, 83% within 20, 93% within 50 |
| Clean ball touch, underside | 10 | 8 within 20 uu/s, 7 within 14 |

- ✅ Flight matches. Position and velocity are independent of the fit.
- ✅ Powerslide matches once its amount is free: the replay's button is
  about 5-8 ticks late.
- Most driving misses go away with one steer change inside the step (median
  0.3-1.5 uu/s left), so they are inputs the samples don't show. A tail
  remains (p90 6-12 uu/s) and is not explained.
- "Clean" leaves out 33 touches where a jump or dodge changed near the step.

## The same touches in the game, with known inputs ✅

58 of the clean touches (every underside one not in a dodge, the worst body
ones, some good ones) recorded in the game from the replay's own state: run
20261224-191930, `rp_*` in `calibration/tests/tests.rlcal` (written by
`replay_physcmp --rlcal`), game build 261215.33795.537503.

| Ball velocity | median | within 1 uu/s | worst |
|---|---|---|---|
| RocketSim against the game, at the replay's next frame | 0.12 | 56 of 58 | 210 |
| RocketSim against the game, worst tick in 0.2 s | 0.24 | 55 of 58 | 210 |
| The game against the replay | 17.8 | 18 of 58 | 396 |

- RocketSim and the game agree. Where RocketSim misses the replay, the game
  started from the same state usually misses it by the same amount: the replay's
  player did something its samples don't show.
- The 1.667 uu/s wheel push (`wheel-ball-contact.md`) can't make the large
  changes in the "underside" touches: those are the body.
- The 15 December game update left the physics alone: `reset_4w_1000` and
  `shotpower_1000` (run 20261224-191916) are identical to 2026-12-10.
- To step a replay frame, wheels already on the ball must be set as last
  tick's contacts (hold the state for a tick first). Without it the car gets
  air damping for a tick or two and can meet the ball a tick late; that made
  pot 1 2642 and 8911 and Pulsar 4236 and 6083 look like physics errors.

## The three that differed, explained ✅

- `rp_pulsar_7029` (74 uu/s) was a RocketSim error: a wheel ray that meets the
  ball within 17.08 uu of the hardpoint has no contact in the game. Fixed in
  `vendor/PATCHES.md` #62; one step is now 0.01 uu/s off, and the replay's own
  touch matches too.
- `rp_bot_7359` (210) is the test's start. Car and ball overlap at go, so they
  touch during the hold, and the extra hit impulse comes every other tick: a
  hold one tick longer in `rlcal_sim` gives the game's result. From the
  recorded states `physcmp` is within 0.02 uu/s.
- `rp_pulsar_2809` (161) is a graze: with the ball 0.005 uu lower `rlcal_sim`
  gives the game's second hit. `physcmp` is within 0.02 uu/s.

## Still open

- `replay_physcmp` still misses pot 1 8889, which `rlcal_sim` gets right.
- Two bad ball bounces at the foot of the side wall (Pulsar 9539, 9540), as in
  `vendor/PATCHES.md` #61 "still open".
- `tests/rocketsim_patches.rs` crashed once (SIGSEGV in `calloc` under
  `Arena::Create`, so memory was already corrupt), then passed about 60 times.
  Cause unknown.
