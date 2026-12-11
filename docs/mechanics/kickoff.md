# Kickoff

The first touch of every goal. All five spawns are fixed, the ball is
still, and both players get the same countdown, so the kickoff is the most
repeatable situation in the game, and the one where a few ticks decide
who gets the ball.

## The setup

| | value | evidence |
|---|---|---|
| Blue spawns | diagonal (∓2048, −2560) yaw 45°/135°; off-centre (∓256, −3840) and centre (0, −4608) yaw 90° | 🧪 RocketSim `CAR_SPAWN_LOCATIONS_SOCCAR`, RLBot wiki; checked by `kickoff_setup_matches_rl` ([`docs/SPEEDFLIP.md`](../SPEEDFLIP.md#kickoff-setup)) |
| Car | z 17, 33.3 boost | 🧪 `BOOST_SPAWN_AMOUNT`; ✅ RLCal `kickoff` setup starts the same |
| Ball | at rest at (0, 0, 93.15) | 🧪 `BALL_REST_Z` |
| Countdown | 3 s, the car held; inputs during it do nothing, but held buttons count from go | ✅ RLCal `kickoff` (SPEEDFLIP_CAPTURE.md) |
| Boost pads on the way | the off-centre route passes the small pad at (0, −2816) | ✅ below |

## Time to the ball

Ticks from go to the first ball touch, in game (runs 20261210-172247,
-173316, -173351, all three identical):

| spawn | scripted flip | touch tick | time |
|---|---|---|---|
| centre | user's median speedflip | 305 | 2.54 s |
| centre | `speedflip_opt_center_left` | 310 | 2.58 s |
| diagonal | `speedflip_opt_diag_*` | 236 | 1.97 s |
| off-centre | `speedflip_opt_offcenter_*` | 260 | 2.17 s |

✅ The scripted "optimal" flips are provisional (searched before the cancel
lag was known, [speedflip.md](speedflip.md)); a re-search on patched
physics may lower these.

## The small pad on the off-centre route

The off-centre speedflip passes the small pad at (0, −2816) in the air. The
game gave the car the pad with its origin about 171 uu from the pad's
centre; RocketSim's 144 uu radius missed it, so in RocketSim the car ran
out of boost and touched 14 ticks late (274 vs 260). ✅ (`rlcal_kickoff`
comparison on the unmerged cancel-lag branch; pad reach tests in
[physics.md](physics.md#boost-pads)). Fixed by #47 (pad radius 175.6, tested
halfway through the tick): on the cancel-lag branch the touch is now 260, the
game's ([findings/boost-pads.md](findings/boost-pads.md)).

For players: on the off-centre kickoff, take that pad. 33.3 boost lasts
1.0 s; the pad's 12 adds 0.36 s of boost, and missing it cost RocketSim's
car 14 ticks (117 ms) to the ball. 🧪 (RocketSim-only comparison)

## Inputs and timing

| step | what | evidence |
|---|---|---|
| Countdown | hold boost and throttle through it | ✅ held buttons act from go |
| Speedflip | see [speedflip.md](speedflip.md) | |
| Go → first jump | not measured in game for the user | open: `speedflip_manual_*` |

## Verified vs open

- ✅ Touch ticks for the scripted flips above; the off-centre pad.
- Open: the user's real kickoffs (`speedflip_manual_*` needs the user on
  the controller); kickoff 50/50s against a real opponent
  ([fifty-fifty.md](fifty-fifty.md)); the re-searched optima.

## Tests

`speedflip_*` in [`tests.rlcal`](../../calibration/tests/tests.rlcal);
`cargo run --release --bin rlcal_kickoff -- <run dir> speedflip_`; Rust
`kickoff_setup_matches_rl`, `spawns_match_rocketsim_table`.
