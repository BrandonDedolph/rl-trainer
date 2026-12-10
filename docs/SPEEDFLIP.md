# Speedflip Lab: technique, metrics, and the user's speedflip

Companion to brief §8. Code: `src/labs/speedflip/`, `src/kickoff.rs`,
`src/bin/speedflip.rs` (scripted ideal), `src/bin/speedflip_user.rs` (the
user's recorded flips against the optimum).

## Kickoff setup

RL's five soccar spawns for blue (RLBot wiki "Useful Game Values", identical
to RocketSim's `CAR_SPAWN_LOCATIONS_SOCCAR`): diagonal (∓2048, −2560) yaw
45°/135°, off-centre (∓256, −3840) and centre (0, −4608) yaw 90°; car z 17,
boost 100/3 (`BOOST_SPAWN_AMOUNT`), ball at rest at (0, 0, 93.15), 3 s
countdown with the car held (`kickoff::countdown`). `kickoff_setup_matches_rl`
and `spawns_match_rocketsim_table` check these against the vendored
`RLConst.h`.

## Technique (sources)

- Air roll toward the dodge side, held through the flip: SpeedFlipTrainer's
  recorded human flip (roll −1 from 4 ticks after a ~24° left dodge, 122
  ticks), its bot, the RLBot bots Botimus, Otter, Element and Puffy; chimneyrl,
  thespike.gg, keymap.io guides. Only trophi.ai says the opposite.
- Dodge angle: SpeedFlipTrainer targets ±30° (green ±8°); SpookyLuke 15–30°,
  Helical 20°, MizuRL ~30°; FancyDuck −23 to −37°.
- First jump: a tap (SpeedFlipTrainer recording 5 ticks, its bot 11); dodge
  ≤ ~14 ticks later (FancyDuck ≤ 115 ms); SpeedFlipTrainer's go→jump window
  40–90 ticks, green 55–69.
- Cancel: SpeedFlipTrainer counts pitch > 0.8, green ≤ 6 ticks; FancyDuck
  < 50 ms; held about 1 s, "until almost touching the ground".
- No source gives credible per-spawn kickoff times to ball.

RL's dodge direction is the stick *plus* the air-roll button
(`input::DodgeInput`: forward, right + roll). So "stick up-right + air roll
left", the user's style, is a left diagonal dodge: a stick 15° right with roll
left gives atan2(sin 15° − 1, cos 15°) ≈ −37°.

## Metric definitions

See the module docs of `src/labs/speedflip/metrics.rs` for the full list.
The key ones:

- **Dodge**: the second jump press in the air past the dodge deadzone.
  Reported as the **stick angle** (stick alone), the **air roll** in the dodge
  input, and the **dodge direction** (RL's: stick + roll).
- **Air roll**: press and release ticks relative to the dodge (negative =
  before), gaps up to 2 ticks bridged.
- **Cancel**: first tick after the dodge with pitch opposing the dodge's at
  ≥ 0.5 (RocketSim then scales the dodge pitch torque by 1 − |pitch|).
  **Hold**: ticks the pitch stays ≥ 0.5; **release**: ticks from then to
  < 0.1; **strength**: mean |pitch| over the hold.
- **Did the cancel work**: the nose never passed ±30° from cancel to landing.
- **Landing**: first wheel contact after takeoff; angle, pitch, roll, wheel
  order and the tick all four are down.
- **Time to ball**: the touch tick + 1; for comparisons the lab uses
  `sim::approach_ticks`, the sub-tick time the car's centre reaches 200 uu
  from the ball's centre (just before any touch), because a tick (8.3 ms) is
  too coarse to rank techniques.

## How the user's flips are judged

`cargo run --release --bin speedflip_user` (data: `data/recordings/*.rlrec`,
never committed). 64 speedflip-like sequences from 10 free-play recordings
(jump, forward diagonal dodge within 30 ticks, cancel within 20), all to the
left. Each one is measured from the raw pad, then **transplanted** onto RL's
kickoffs in RocketSim:
1. throttle and boost from go;
2. the first jump at a searched go→jump tick (free play has no kickoff
   timing);
3. the user's own pad tick for tick from the jump (throttle and boost held);
4. after landing, the same ball chase every run gets.

The user's flip measured as parameters and replayed as a script gives the same
centre time as the median of the 64 transplanted attempts (2534.9 vs
2534.8 ms). That checks the measuring and the transplant against each other.

### What the user does (median, p10–p90)

| part | user |
|---|---|
| first jump held | 7 ticks (5–10) |
| jump → dodge | 14 (12–17) |
| stick during the jump | about centred (x −0.08); at the dodge position 12 ticks before the dodge, i.e. right after the jump press |
| stick at the dodge | up and 17° right (5–31°) |
| air roll | left, 64/64; pressed at the first jump (−4..+2 ticks), so 15 before the dodge; released 102 after it (95–110) |
| dodge direction (stick + roll) | 36.5° left (30–42) |
| cancel | 8 ticks after the dodge (6–10); back-left (x 0.47 toward the flip); raw stick 0.88 (0.81–0.98), which is full pitch after the 1.35 sensitivity |
| drag | held 104 ticks (93–111), let go in 2 ticks (1–3, sudden). Profile: 0.6 on the cancel tick, 1.0 from +10 to +30, a dip to about 0.7 at +50..+60, 0.9 by +90 |
| landing (3 wheels) | 126 ticks after the dodge (124–136); up.z 0.99; roll +5° (−10..+10). First wheel at 15° (7–36°), all four within 7 ticks (4–16) |
| after landing | full throttle; steering left (free-play targets) |
| boost | mostly off in these flips (tank 29 at the jump, button off at the jump in most). Not representative of a kickoff, so the transplant holds boost |

## Verdict: pending a re-run on patched physics

**Don't act on the earlier recommendations about cancelling early.** The
in-game run of the `speedflip_*` tests (calibration/tests/tests.rlcal) found
a RocketSim error that the searched optima all exploit:

| test | RocketSim touch tick | real game |
|---|---|---|
| `speedflip_user_median` (cancel 8 ticks after the dodge) | 306 | 305 |
| `speedflip_opt_center_left` (cancel 1 tick after) | 296 | 310 (+14) |
| `speedflip_opt_diag_*` | 227 | 236 (+9) |
| `speedflip_opt_offcenter_*` | 257 | 260 (+3) |

For about 4 ticks after a dodge, the real game applies the full flip torque
whatever the stick says. RocketSim lets a cancel act from the first tick
(`flipcancel_front_1`: 1.87 rad/s error on each of the 2 ticks after the
dodge). So a cancel 1–3 ticks after the dodge looks best in RocketSim, but
in the game it over-rotates and lands badly. The user's own 8-tick cancel
matches the game. A physics patch for this lag is being made. The optima,
the per-part table and the fixes will be searched again on the patched
physics.

What still stands:
- the measurements of what the user does (above);
- the user's median on the centre kickoff (in-game touch tick within one of
  RocketSim's);
- the search method and the robustness measure below.

### Search, with landings held flat

`cargo run --release --bin speedflip -- --search` (`--user-style`, `--only
<spawn side>`, `--threads 6`) now:
- holds the first wheel's landing within 20° of flat (it was 40°, and the
  non-centre optima landed 27–40° off flat);
- searches the user's left flip from the left-hand spawns on its own, because
  RocketSim isn't exactly mirror-symmetric (diag_right's right flip, mirrored
  to diag_left, lands at 23°);
- starts from several points;
- then searches the **coached** flip: the lowest *mean* time to ball under
  human error.

The pinned flips are in `src/labs/speedflip/ideal.rs`: `ideal()` for the
fastest, `coached()` for the coached one. `speedflip --robust` reports both
for every spawn and side.

### Robustness: how much a flip forgives

Humans can't hit inputs to the tick (brief §17.2). `labs::speedflip::robust`
replays each flip 400 times with:
- each interval of the input (go → jump, the jump's length, jump → dodge,
  dodge → cancel, the cancel's length, the air roll's press and length)
  shifted by a random −2..+2 ticks (or −1..+1);
- the stick angle at the dodge and at the cancel off by up to ±5°.

It reports:
- the mean, p90 and worst time lost;
- the share that were still clean speedflips;
- per input, the shift that loses at most 5 ms (its forgiveness window).

**Provisional results** (RocketSim before the cancel-lag patch, so the early
cancels in them are suspect):

| spawn, flip | fastest | its mean loss (±2 ticks) | coached | its mean loss |
|---|---|---|---|---|
| centre | 2452 ms | 643 ms | 2459 ms | 3 ms |
| diag_left, left | 1868 | 905 | 1891 | 12 |
| diag_right, left | 1889 | 736 | 1896 | 6 |
| offcenter_right, left | 2129 | 781 | 2153 | 1.5 |
| offcenter_left, left | 2152 | 711 | 2164 (classic style) | 5 |

Every fastest flip cancels 1 tick after the dodge. One tick earlier, the
cancel lands on the dodge's own tick, and the dodge reads the stick back
(a back-flip, 1–2 s lost). The coached flips all cancel at 3 ticks. Under
the real game's 4-tick lag both are probably wrong: expect the re-run to put
the cancel at 5 ticks or later.

The method is the result that carries over. A flip that is a few ms slower
done exactly can be hundreds of ms faster on average for a human. Coach the
most forgiving flip, not the fastest one.

### Uncertainty

- These are free-play flips put on a kickoff:
  - the go→jump tick is searched, not the user's;
  - boost and throttle are held;
  - after landing, a ball chase steers.
- The error model is a default human (±2 ticks per interval, ±5°), not yet the
  user's own measured spread.
- The windows and gains come from coordinate searches and one-dimensional
  sweeps, not a proven global optimum.
