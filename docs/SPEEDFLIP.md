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

### Kickoff results (ms until the car is 200 uu from the ball)

| spawn, flip side | user best | user median | optimum | classic-style optimum |
|---|---|---|---|---|
| centre, left | 2468 | 2535 | **2451** (2453 with landings ≤ 20°) | 2460 (2481 ≤ 20°) |
| diagonal, right from diag_right | 1894 | 1909 | **1872** | 1874 |
| diagonal, left from diag_right | 1934 | 2062 | 1902 | 1897 |
| off-centre, left from offcenter_right | 2152 | 2237 | **2123** | 2117 |
| off-centre, right from offcenter_right | 2289 | 2458 | 2240 | 2210 |

The left-hand spawns are mirror images (checked by `mirror_symmetry`).

Gaps between the user and the optimum:
- **Centre:** the median attempt is 82 ms behind, the best attempt 15 ms.
- **Diagonal:** the median is 36 ms behind on its better side, the best 22 ms.
- **Off-centre:** the median is 114 ms behind, the best 29 ms.

The spread (centre p10–p90: 2493–2640 ms) is worth as much as the technique
gap.

**Style.** "Classic" here means stick toward the flip and air roll only after
the dodge. Tuned, the user's style is as fast:
- 8 ms faster at centre (28 ms with flat landings);
- a tie on the diagonals;
- 6–30 ms slower off-centre.

No reason to switch.

### Each part: gain from the user's median, sensitivity, window

Centre, others at the user's median (2534.9 ms). The window is the range
within 5 ms of the best. Each gain is for that part alone.

| part | user | best alone | gain ms | window at user | at the joint optimum |
|---|---|---|---|---|---|
| stick angle at the dodge | 17° right | 32° right | 28.5 (with landings ≤ 20°, only together with the cancel) | 32° | 30–40° right (dodge 26–31° left) |
| cancel strength (raw stick back) | 0.88 | 0.60 | 13.0 | 0.60–0.65 | 0.70 (pitch 0.92) |
| stick during the first jump | x −0.08 | −1.0 (away from the flip) | 10.9 | −1.0..−0.6 | −0.4..−1.0 |
| cancel timing | 8 ticks | 3 | 9.1 (about 3 ms a tick near 8) | 1–6 | 1 |
| air roll release | +102 | +119 | 3.3 | ≥ +100 | ≥ +110 |
| pre-aim | 12 | 14 | 2.4 | 11–14 | 0–2 |
| cancel hold | 104 | 116 | 2.3 | ≥ 102 | 75 |
| cancel release (sudden vs eased) | 2 | any | 2.3 | 0–40 | 0–12 |
| air roll press | −15 (at the jump) | −7 | 2.1 | −19..−7 | −17..0 |
| jump → dodge | 14 | 12 | 2.0 | 12–14 | 12–15 |
| cancel stick x | 0.47 | 0.5 | 1.5 | 0.5 | −0.5..0.2 |
| jump hold | 7 | 7 | 0 | 6–7 | 1–12 |
| go → jump (searched) | 72 | 72 | 0 | 67–76 | 44–67 |
| pre-steer | 0 | any | 0 | any (the chase corrects after landing) | any |

Joint optimum: 82 ms over the median. The single-part gains add to about
70 ms; the rest comes from combining them.

**Recommendations, biggest first:**
1. Dodge less diagonally. Push the stick further right (30–40°, about 1 to
   2 o'clock) while holding air roll left. The dodge then goes 26–31° left,
   not 37°.
2. Cancel earlier and softer:
   - within 1–3 ticks of the dodge (yours is 8);
   - the stick about 0.6–0.7 back, not fully back.

   With landings held flat, (1) pays only together with (2).
3. During the first jump, turn the stick right (away from the flip) until it
   goes to the dodge position (about 11 ms).
4. Keep doing the rest; it's within 5 ms:
   - air roll from the jump to about 100+ ticks after the dodge;
   - the first jump held 7 ticks;
   - 12–14 ticks jump to dodge;
   - holding the cancel about 0.9 s and letting go suddenly.
5. On a kickoff, hold boost through the flip (the free-play data can't show
   it).

### Uncertainty

- RocketSim is validated per tick against the real game (physcmp), but
  kickoff time to ball hasn't been compared yet. The in-game tests
  `speedflip_user_median` and `speedflip_opt_*` (calibration/tests/tests.rlcal)
  are there to compare the touch tick in game with RocketSim's, which is in
  each test's comment.
- These are free-play flips put on a kickoff:
  - the go→jump tick is searched, not the user's;
  - boost and throttle are held;
  - after landing a ball chase steers.
- The pinned optima other than the centre land 27–40° off flat on the first
  wheel. The user's real p90 is 36°, and the limit was 40°.
- The windows and gains come from one-dimensional sweeps around a coordinate
  search's result, not a proven global optimum.
