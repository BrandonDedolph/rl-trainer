# Kickoff

The first touch of every goal. All five spawns are fixed, the ball is
still, and both players get the same countdown, so the kickoff is the most
repeatable situation in the game, and the one where a few ticks decide
who gets the ball. The flip itself is [speedflip.md](speedflip.md).

## The setup

| | value | evidence |
|---|---|---|
| Blue spawns | diagonal (∓2048, −2560) yaw 45°/135°; off-centre (∓256, −3840) and centre (0, −4608) yaw 90° | 🧪 RocketSim `CAR_SPAWN_LOCATIONS_SOCCAR`, RLBot wiki; checked by `kickoff_setup_matches_rl` ([`docs/SPEEDFLIP.md`](../SPEEDFLIP.md#kickoff-setup)) |
| Car | z 17, 33.3 boost | 🧪 `BOOST_SPAWN_AMOUNT`; ✅ RLCal `kickoff` setup starts the same |
| Ball | at rest at (0, 0, 93.15) | 🧪 `BALL_REST_Z` |
| Countdown | 3 s, the car held; inputs during it do nothing, but held buttons count from go | ✅ RLCal `kickoff` (SPEEDFLIP_CAPTURE.md) |
| Boost pads on the way | the off-centre route passes the small pad at (0, −2816) | ✅ below |

## Time to the ball

Ticks from go to the first ball touch. Two counts are in use: the **touch
tick** (0-based step of the touch, what `rlcal_kickoff` and the lab print)
and **ttb** (touch tick + 1, what `speedflip --fit` prints). Compare like
with like.

The user's real kickoffs ✅ (100 attempts on the DualSense, runs
20261210-192621 to -193506;
[findings/user-kickoffs-2026-12-10.md](findings/user-kickoffs-2026-12-10.md)),
against the fastest flip RocketSim found, both as ttb:

| spawn | your best | your median | optimum 🧪 | median gap |
|---|---|---|---|---|
| centre | 299 (2.49 s) | 302 (2.52 s) | 298 | 4 ticks (33 ms) |
| diag_left | 230 | 235 | 229 | 6 (50 ms) |
| diag_right | 231 | 238 | 229 (a right flip) | 9 (75 ms) |
| offcenter_right | 262 | 266 | 259* | 7 (58 ms) |
| offcenter_left | 261 | 263 | 259* (a right flip) | 4 (33 ms) |

\* provisional: the off-centre optima were searched before the pad fix (#47).
The findings file gives each gap one tick larger because it sets the ttb
against the optimum's touch tick; see [speedflip.md](speedflip.md#your-real-kickoffs-2026-12-10-).

Scripted flips in game ✅ (touch tick; runs 20261210-172247, -173316,
-173351, all three identical):

| spawn | scripted flip | touch tick | RocketSim now |
|---|---|---|---|
| centre | user's median free-play speedflip | 305 | 305 |
| centre | `speedflip_opt_center_left` (old pin, stick back on D+1) | 310 | 309 |
| diagonal | `speedflip_opt_diag_*` (old pins) | 236 | 235–236 |
| off-centre | `speedflip_opt_offcenter_*` (old pins) | 260 | 260 |

The old pins were searched before the cancel lag was known and lose 3–14
ticks in game to it. The re-searched pins (`speedflip_opt_*_v2`,
`speedflip_coach_*`) touch on 297 / 228–229 / 258–260 in RocketSim and
haven't been played in game yet.

What a player takes from this: the kickoff is decided by ticks. A 4-tick
gap is 33 ms, roughly 75 uu at 2300 uu/s. Your best attempts are 1–3 ticks
off the optimum on every spawn, so the spread between attempts (best to
median 3–7 ticks) is as big as the technique gap. ✅

## Per spawn: which side to flip

| spawn | sim's best side 🧪 | you (always left) | verdict |
|---|---|---|---|
| centre | either | 4 ticks off | keep it |
| diag_left | left | 6 ticks off | keep it |
| diag_right | **right** | 9 ticks off, 6/20 no touch, landings 16° ✅ | flip right (your flip mirrored), or a classic left flip |
| offcenter_right | left | 7 ticks off | keep it |
| offcenter_left | **right** (131 ms over your style 🧪) | 4 ticks off, landings 7° ✅ | unsettled: the real data doesn't show the sim's cost; the off-centre pins predate #47 |

## The small pad on the off-centre route

The off-centre speedflip passes the small pad at (0, −2816) in the air. The
game takes a small pad when the car's centre is within 175.6 uu of the
pad's centre (in 2D) and less than 96 uu above it, read halfway through the
tick ✅ ([findings/boost-pads.md](findings/boost-pads.md)). The off-centre
flips pass it about 171 uu away at z ≈ 88, so they take it, but with only
about 5 uu to spare. Three recordings of the same kickoff took it 113, 111
and 112 ticks after go (the game reads the car's drawn position, so the
frame clock moves the pickup by a tick) and still touched the ball on the
same tick. ✅

RocketSim's old 144 uu radius missed it: its car ran out of boost and
touched 14 ticks late (274 vs 260). With #47 the touch is 260, the game's. ✅

For players: on the off-centre kickoff, take that pad. 33.3 boost lasts
1.0 s; the pad's 12 adds 0.36 s of boost, and missing it cost RocketSim's
car 14 ticks (117 ms) to the ball. 🧪 (the cost is a RocketSim comparison).
Don't drift wide of the centre line before the flip: the margin is a few uu.

## Inputs and timing

| step | what | evidence |
|---|---|---|
| Countdown | hold boost and throttle through it | ✅ held buttons act from go |
| Go → first jump | coached 58 ticks (5 ms window 47–70) on the centre | 🧪; your own: in the `--fit` table, not summarised |
| Speedflip | see [speedflip.md](speedflip.md) | |
| Off-centre | stay on the line that passes the (0, −2816) pad | ✅ the pad rule |

## Verified vs open

- ✅ The user's 100 real kickoffs; the scripted flips' touch ticks; the
  off-centre pad.
- 🧪 The optima per spawn, the side choice, the pad's cost when missed.
- Open ([open-questions.md](open-questions.md#speedflip)): the v2 and
  coached flips in game; the off-centre optima on #47 physics; whether
  a right flip beats the user's left on diag_right and offcenter_left;
  kickoff 50/50s against a real opponent ([fifty-fifty.md](fifty-fifty.md)).

## Tests

`speedflip_*` in [`tests.rlcal`](../../calibration/tests/tests.rlcal);
`cargo run --release --bin rlcal_kickoff -- <run dir> speedflip_`;
`cargo run --release --bin speedflip -- --fit <run dir>` for manual runs;
Rust `kickoff_setup_matches_rl`, `spawns_match_rocketsim_table`.
