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
| Clean ball touch, body | 296 | median 1.4-3.0 uu/s; 59% within 5, 82% within 20, 93% within 50 |
| Clean ball touch, wheels | 10 | 5 within 20 uu/s, worst 137 |

- ✅ Flight matches. Position and velocity are independent of the fit.
- ✅ Powerslide matches once its amount is free: the replay's button is
  about 5-8 ticks late.
- Most driving misses go away with one steer change inside the step (median
  0.3-1.5 uu/s left), so they are inputs the samples don't show. A tail
  remains (p90 6-12 uu/s) and is not explained.
- "Clean" leaves out 33 touches where a jump or dodge changed near the step.

## Still open

- Wheel touches, which flip resets need: 5 of 10 are over 20 uu/s off. Too few
  to say why. Pulsar 4236 and 7029, pot 1 2642, 8889 and 8911; in 8889
  RocketSim has no contact at all.
- The worst body touches (7% over 50 uu/s) are not separated into physics
  errors and unseen inputs.
- Two bad ball bounces at the foot of the side wall (Pulsar 9539, 9540), as in
  `vendor/PATCHES.md` #61 "still open".
- `tests/rocketsim_patches.rs` crashed once (SIGSEGV in `calloc` under
  `Arena::Create`, so memory was already corrupt), then passed about 60 times.
  Cause unknown.
