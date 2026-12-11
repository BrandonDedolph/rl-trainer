# Findings: the optimal speedflip on the corrected dodge physics

Legend as in `docs/mechanics/README.md`: ✅ verified in game, 🧪 RocketSim
only, 💬 community claim. Folded into `speedflip.md` and `kickoff.md`
(2026-12-11). Update: #47 (the pad radius) is in now and the old off-centre
tests touch on the game's 260; the off-centre pins below were still searched
without it and stay provisional until a re-search. Physics: RocketSim with vendor/PATCHES.md #44 (flip cancel lag),
its amendment, #45 and #46 (see `dodge-timing.md`). Search:
`cargo run --release --bin speedflip -- --search` (logs in
`docs/speedflip-search/`), pins in `src/labs/speedflip/ideal.rs`. Times are
the lab's time to ball (car centre 200 uu from the ball, sub-tick) from go;
D is the dodge press tick.

## The patched sim reproduces the game's kickoffs

✅ `rlcal_kickoff` on run 20261210-172247 (touch tick, RocketSim / game):

| test | RocketSim | game |
|---|---|---|
| `speedflip_user_median` (cancel at D+8) | 305 | 305 |
| `speedflip_opt_center_left` (old pin, stick back at D+1) | 309 | 310 |
| `speedflip_opt_diag_right_right` | 236 | 236 |
| `speedflip_opt_diag_left_left` | 235 | 236 |
| `speedflip_opt_offcenter_*` | 274 | 260 |

Landing ticks (3+ wheels) match to the tick on all six, except one off by 1.
The off-centre gap is boost, not the flip: the game picks up the small pad at
(0, −2816) with the car 171 uu from it in the air; RocketSim misses it (151
uu) and runs dry. So every off-centre number below is 🧪 provisional until
the pad patch.

## What the cancel lag changes

- ✅ (from `dodge-timing.md`) Pulling back does nothing to pitch until D+5.
  So in every optimum the cancel acts on D+5, the first tick it can. The
  old pins' "cancel 1 tick after the dodge" was a RocketSim artefact: stock
  RocketSim cancelled from D+1, which no longer happens in game or sim.
- 🧪 **When the stick comes back still matters**, through its sideways part:
  yaw and roll air control are live during the lag (✅ `diagcancel_fr_2`),
  and the stick is no longer at the dodge angle. Sweeping only the
  stick-back tick of the first search's pins (others fixed, ms to ball):

  | flip | D+1 | D+2 | D+3 | D+4 | D+5 | D+6 |
  |---|---|---|---|---|---|---|
  | centre fastest | 2462.4 | 2462.3 | 2462.0 | 2461.8 | **2461.2** | broken |
  | centre coached | 2462.3 | **2461.7** | **2461.7** | broken | broken | broken |
  | diag_left left coached | 1892.4 | 1891.8 | **1891.6** | 1892.0 | 1892.8 | 1897.5 |
  | offcenter_right left coached | 2147.5 | 2147.6 | 2147.6 | 2147.6 | 2147.6 | broken |
  | diag_left left fastest | **1886.1** | 1914.5 | broken | broken | broken | broken |
  | offcenter_right left fastest | **2137.5** | broken | broken | broken | broken | broken |

  ("broken": no longer a clean speedflip; the nose comes over or it lands
  past 20°.)

  For the coached flips, pulling back anywhere in D+1..D+3 (often to
  D+5) costs about 1 ms or less; a few ticks later the flip's pitch runs
  on and it fails. Some fastest flips are tuned to a pull-back on D+1, and
  their sideways stick during the lag is part of the tuning: a tick later
  costs 28 ms or breaks them. The one hard rule: **not on D itself**. A
  stick back on the press tick is read as the dodge direction (a back
  flip, 1–2 s lost).
- 🧪 That's why the coached flips pull back at D+3 (one at D+5): with ±2
  ticks of human error the pull lands on D+1..D+5. A fastest flip that pulls
  back on D+1 loses 1–2 s whenever error moves the pull onto D (about one
  attempt in five), 0.75–1.3 s on average.

## The optimum per spawn (🧪, landing ≤ 20°)

Searched with nothing held to any style: either side, air roll on or off,
any stick angle, from several starts (`speedflip --search`). The pins are the
best of all searches, with the user's style searched only as a check.
"Fastest" is done exactly. "Coached" is the lowest mean time under ±2 ticks
per input interval and ±5° stick error (400 samples, seed 99), shown as
exact / mean. The side is the flip's direction. The touch tick is the tick
the car touches the ball (from go). Robustness is the mean loss under error
and the share of attempts that are still clean speedflips.

| spawn | best side | fastest (touch) | its mean loss, clean | coached exact / mean (touch) | coached loss, clean |
|---|---|---|---|---|---|
| centre | either | 2461.2 ms (297) | 4.7 ms, 40% | 2461.7 / 2463.2 (297) | 1.5 ms, 53% |
| diag_right | right | 1887.8 (228) | 751 ms, 31% | 1890.4 / 1893.9 (229) | 3.4 ms, 56% |
| diag_left | left | 1886.1 (228) | 1271 ms, 14% | 1889.7 / 1891.9 (229) | 2.2 ms, 42% |
| offcenter_right | left | 2137.5 (258) | 815 ms, 30% | 2147.6 / 2148.2 (260) | 0.7 ms, 58% |
| offcenter_left | right | 2134.5 (258) | 775 ms, 40% | 2137.3 / 2142.1 (258) | 4.8 ms, 81% |

The other side, coached mean: diag_right left 1902.3 (+8 ms), diag_left
right 1902.1 (+10), offcenter_right right 2169.5 (+21), offcenter_left left
2159.9 (+18). The centre is symmetric. Off-centre rows are provisional (boost
pad, above).

The fastest flips' large mean losses come from the D-tick back flip above,
not from a slow flip.

What the optima share (🧪):
- **air roll toward the flip in every optimum**. The search could turn it off
  at every step and never did. On the centre, the best flip without air roll
  (`speedflip --search --no-air-roll`) is 2730.5 ms, 269 ms slower (that run
  covered the centre only);
- first jump held 3–12 ticks, dodge 7–15 ticks after the jump press;
- the cancel acts on D+5 and is held 44–122 ticks, released over 0–40;
- the dodge direction (stick + air roll) is 24–45° off forward.

### RocketSim isn't mirror-symmetric at a pad edge (🧪)

offcenter_right's fastest right flip picks up the small pad at (0, −2816)
at 144 uu from its centre (tick 117), which is RocketSim's pickup radius.
Its exact mirror from offcenter_left misses the pad, runs dry at tick 119,
and touches 12 ticks later (272 vs 260). Every other pin and its mirror touch
on the same tick. The game's in-air pickup reaches 171 uu (above), so this
flip's real time depends on the pad patch. `mirror_symmetry` exempts this
one case.

## Technique: the stick angle vs the air roll

RL's dodge direction is the stick plus the air roll (`docs/SPEEDFLIP.md`).
Two styles reach the same direction:
- "classic": stick toward the flip (30–45°), air roll pressed after the dodge;
- "roll-held" (the user's): stick away from the flip, air roll toward it held
  at the dodge, so the roll turns the dodge diagonal.

🧪 Neither wins everywhere. The best of each style, coached mean:

| spawn, flip | best style | classic | roll-held | roll-held's cost |
|---|---|---|---|---|
| centre | roll-held | 2470.8 exact (not searched for the mean) | 2463.2 | 0 |
| diag_right right | roll-held | - | 1893.9 | 0 |
| diag_right left | classic | 1902.3 | 1957.0 | +55 ms (a cancel 2 ticks early turns it over) |
| diag_left left | roll-held | 1896.4 exact | 1891.9 | 0 |
| offcenter_right left | roll-held | 2155.4 | 2148.2 | 0 |
| offcenter_right right | classic | 2169.5 | 2261.8 | +92 ms |
| offcenter_left right | roll-held | - | 2142.1 | 0 |
| offcenter_left left | classic | 2159.9 | 2272.8 | +113 ms |

## The user's gap (🧪, from the user's recorded flips)

`speedflip_user` (log: `docs/speedflip-search/speedflip-user.txt`): the 64
recorded left flips, measured and put on each kickoff. The user median is
replayed as a script (exact / mean under the same error model).

| spawn | user median | best flip, coached | gap (mean) | user's technique costs |
|---|---|---|---|---|
| centre | 2522.0 / 2530.6 | 2463.2 | 67 ms | 0 (it's the best style here) |
| diag_right | 2033.1 / 2376.7 (0 of 64 clean) | 1893.9 (right) | 483 ms | 63 ms (left roll-held 1957.0) |
| diag_left | 1911.8 / 1989.2 | 1891.9 | 97 ms | 0 |
| offcenter_right | 2159.3 / 2234.3 | 2148.2 | 86 ms | 0 |
| offcenter_left | 2441.3 / 2450.6 | 2142.1 (right) | 309 ms | 131 ms (left roll-held 2272.8) |

✅ The centre user median matches the game: `speedflip_user_median` touches
on 305 in game and in the patched RocketSim.

Centre, fixes in order from the user median (exact, each given the ones
before):
1. stick 60% away from the flip during the first jump instead of centred: −14.7 ms;
2. keep it there until the dodge press instead of moving it up 12 ticks
   early: −10.9 ms;
3. pull back 3 ticks after the dodge instead of 8: −12.6 ms.

These three give 38 ms done exactly and 46 ms on average. The remaining
22 ms are mostly the dodge stick at 45° instead of 17°, a shorter hold back
(62 vs 104 ticks), and the sideways part of the held-back stick away from
the flip instead of toward it. The full table is in `docs/SPEEDFLIP.md`.

## Uncertainty

- RocketSim only, except the touch-tick checks above. The `speedflip_opt_*_v2`
  and `speedflip_coach_*` in-game tests (calibration/tests/tests.rlcal,
  SESSION_NEXT.md) check the new pins.
- Coordinate search from several starts: a good local optimum, not a proven
  global one. Two runs of the search found different coached flips at six
  cases (up to 12 ms apart on the mean); the pins keep the better one.
- The error model is a default human (±2 ticks, ±5°), not the user's own
  measured spread.
- Off-centre: provisional (boost pad).
