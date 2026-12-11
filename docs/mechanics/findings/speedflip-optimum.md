# Findings: the optimal speedflip on the corrected dodge physics

Legend as in `docs/mechanics/README.md`: ✅ verified in game, 🧪 RocketSim
only, 💬 community claim. To be folded into the speedflip and kickoff pages
on merge. Physics: RocketSim with vendor/PATCHES.md #44 (flip cancel lag),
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
  stick-back tick of a pinned flip (others fixed, ms to ball):

  | flip | D+1 | D+2 | D+3 | D+4 | D+5 | D+6 |
  |---|---|---|---|---|---|---|
  | centre fastest | 2462.4 | 2462.3 | 2462.0 | 2461.8 | **2461.2** | broken |
  | centre coached | 2462.3 | **2461.7** | **2461.7** | broken | broken | broken |
  | diag_left left coached | 1892.4 | 1891.8 | **1891.6** | 1892.0 | 1892.8 | 1897.5 |
  | offcenter_right left coached | 2147.5 | 2147.6 | 2147.6 | 2147.6 | 2147.6 | broken |

  ("broken": no longer a clean speedflip; the nose comes over or it lands
  past 20°.)

  Pulling back anywhere from D+1 to D+5 costs at most about 1 ms. Later
  than D+5, the flip's pitch runs on and it fails. The one hard rule:
  **not on D itself**. A stick back on the press tick is read as the dodge
  direction (a back flip, 1–2 s lost).
- 🧪 That's why every coached flip pulls back at D+3: with ±2 ticks of human
  error the pull lands on D+1..D+5, all good. A fastest flip that pulls back
  on D+1 is just as fast but loses ~1–2 s about one time in five, when
  error moves the pull onto D.

## The optimum per spawn (🧪, landing ≤ 20°)

"Fastest" is done exactly; "coached" is the lowest mean time under ±2 ticks
per input interval and ±5° stick error (400 samples, seed 99), shown as
exact / mean. Sides are the flip's direction. Touch ticks are the tick the
car touches the ball (from go). Robustness is the mean loss under error and
the share of attempts that are still clean speedflips.

| spawn | best flip | fastest (touch) | its mean loss | coached exact / mean | coached loss, clean |
|---|---|---|---|---|---|
| centre | either (mirror) | 2461.2 ms (297) | 4.7 ms, 40% | 2461.7 / 2463.2 | 1.5 ms, 53% |
| diag_right | right | 1887.8 (228) | 751 ms, 31% | 1895.0 / 1898.0 | 3.0 ms, 42% |
| diag_left | left | 1886.1 (228) | 1271 ms, 14% | 1891.6 / 1895.8 | 4.2 ms, 99% |
| offcenter_right | left | 2137.5 (258) | 815 ms, 30% | 2147.6 / 2148.3 | 0.7 ms, 58% |
| offcenter_left | right | pending | | mirror of the above | |

Other side at each spawn (coached mean): diag_right left 1902.3 (+4),
diag_left right ≈1902 (+6), offcenter_right right 2175.0 (+27),
offcenter_left left 2172.3 (+24). The centre is symmetric.

The fastest flips' huge mean losses are the D-tick back-flip above, not a
slow flip: their median loss is small where the cancel isn't on D+1.

What the optima share (🧪):
- first jump held 4–12 ticks, dodge 7–14 ticks after the jump press;
- the cancel acts on D+5 and is held about 60–75 ticks, released over 0–40;
- air roll toward the flip, held through most of the flight;
- the dodge direction (stick + air roll) is 24–45° off forward.

## Technique: the stick angle vs the air roll

RL's dodge direction is the stick plus the air roll (`docs/SPEEDFLIP.md`).
Two styles reach the same direction:
- "classic": stick toward the flip (30–45°), air roll pressed after the dodge;
- "roll-held" (the user's): stick away from the flip, air roll toward it held
  at the dodge, so the roll turns the dodge diagonal.

🧪 Neither wins everywhere. Searched with each style held:

| spawn, flip | best style (coached mean) | roll-held best | its cost |
|---|---|---|---|
| centre | roll-held, 2463.2 | same | 0 |
| diag_right left | classic, 1902.3 | 1957.0 | +55 ms (a 2-tick-early cancel turns it over) |
| diag_right right | roll-held, 1898.0 | same | 0 |
| diag_left left | roll-held, 1895.8 | 1895.6 | 0 |
| offcenter_right left | roll-held, 2148.3 | same | 0 (classic 2155.4) |
| offcenter_right right | classic, 2175.0 | 2261.8 | +87 ms |
| offcenter_left left | classic, 2172.3 | 2272.8 | +100 ms |

## The user's gap

See `docs/SPEEDFLIP.md` (`speedflip_user`).

## Uncertainty

- RocketSim only, except the touch-tick checks above. The `speedflip_opt_*_v2`
  and `speedflip_coach_*` in-game tests (calibration/tests/tests.rlcal) check
  the new pins.
- Coordinate search from several starts: a good local optimum, not a proven
  global one.
- The error model is a default human (±2 ticks, ±5°), not the user's own
  measured spread.
- Off-centre: provisional (boost pad).
