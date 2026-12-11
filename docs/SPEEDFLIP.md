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
never committed). 64 speedflip-like sequences from 11 free-play recordings
(jump, forward diagonal dodge within 30 ticks, cancel within 20), all to the
left. Each one is measured from the raw pad, then **transplanted** onto RL's
kickoffs in RocketSim:
1. throttle and boost from go;
2. the first jump at a searched go→jump tick (free play has no kickoff
   timing);
3. the user's own pad tick for tick from the jump (throttle and boost held);
4. after landing, the same ball chase every run gets.

The user's flip measured as parameters (the median of each part) and replayed
as a script is the "user median" below. On the centre kickoff it touches the
ball on tick 304 in RocketSim. The in-game test of it (`speedflip_user_median`,
run 20261210-172247, with go→jump 72 from an earlier pre-jump search)
touches on 305 in the game and 305 in the patched RocketSim. The 64 attempts transplanted
one by one give a median 30 ms slower than the median script (2552 vs 2522
ms), because 27 of them aren't clean speedflips.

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


## Verdict (RocketSim with the dodge-timing patches)

Searched again after the physics was fixed to match the game's flip cancel
(vendor/PATCHES.md #44–#46). The patched sim reproduces the game's kickoff
touch ticks to within one tick (your median flip 305 vs 305, the old centre
optimum 309 vs 310). The off-centre numbers are **provisional**: this
search ran before the pad patch (#47), when RocketSim missed the small boost
pad at (0, −2816) that the game takes in the air, which can move an
off-centre time by 10–14 ticks. #47 is in now (the old off-centre tests
touch on the game's 260); the off-centre search still has to be re-run on
it.

**Checked against the user's real kickoffs** (100 attempts, 2026-12-10;
`docs/mechanics/findings/user-kickoffs-2026-12-10.md`): the real median gaps
to the optimum are 4–9 ticks (33–75 ms) on the same count (ttb against the
optimum's ttb, touch tick + 1), against the 67–483 ms "your gap (mean)"
column below. The ±2-tick / ±5° noise model, applied to the free-play
median, overstates the real loss, most on diag_right (483 ms predicted,
75 ms real) and offcenter_left (309 vs 33). Read the "mean" columns for
the user as a sensitivity measure, not an expected loss; the coached flips'
own robustness numbers are unaffected. See
`docs/mechanics/speedflip.md` for the combined picture.

All times are ms from go until the car is 200 uu from the ball. Your flips
are the 64 you recorded in free play, put on each kickoff. "Mean" is the
average under normal human error: every timing ±2 ticks and the stick ±5°.

### The best flip per spawn, against yours

The best flip is searched with nothing held to any style: either side, air
roll on or off, any stick angle. Your technique (left flip, stick up-right
with air roll left held through the dodge) is judged against it, not used to
define it.

| spawn | best flip | fastest, done exactly | coached: exact / mean | your median: exact / mean | your gap (mean) |
|---|---|---|---|---|---|
| centre | either side | 2461 | 2462 / **2463** | 2522 / 2531 | **67 ms** |
| diag_right | **right** | 1888 | 1890 / **1894** | 2033 / 2377 | **483 ms** |
| diag_left | left | 1886 | 1890 / **1892** | 1912 / 1989 | **97 ms** |
| offcenter_right* | left | 2138 | 2148 / **2148** | 2159 / 2234 | **86 ms** |
| offcenter_left* | **right** | 2135 | 2137 / **2142** | 2441 / 2451 | **309 ms** |

\* provisional (boost pad).

**Learn the coached flip, not the fastest.** The fastest flips are only
1–10 ms quicker when done perfectly. Except on the centre, they pull the
stick back one tick after the dodge. A human pulling back a tick or two
early then hits the dodge tick itself, which turns the flip into a back flip.
That costs them 0.75–1.3 s on average. The coached flips lose 1–6 ms on
average.

Your own flips, by spawn:
- **Centre**: a clean flip, 61 ms slower done exactly. The fixes are below.
- **diag_left**: close done exactly (20 ms), but it falls apart under small
  timing errors (77 ms lost on average).
- **offcenter_right**: close done exactly (11 ms), but 75 ms lost on average.
- **diag_right**: none of your 64 flips lands as a clean speedflip from here
  (they land more than 20° off flat).
- **offcenter_left**: 300 ms off; see the next section.

### Your technique, per spawn

Your technique's best version ("best version of your current technique") is
the fastest-on-average flip that keeps your style: a left flip, stick away
from the flip, air roll toward it held at the dodge.

| spawn | best version of your technique (mean) | best flip (mean) | what your technique costs |
|---|---|---|---|
| centre | 2463 | 2463 | nothing: it *is* the best flip |
| diag_left | 1892 | 1892 | nothing: it is the best flip |
| offcenter_right* | 2148 | 2148 | nothing: it is the best flip |
| diag_right | 1957 | 1894 (right flip) | **63 ms** |
| offcenter_left* | 2273 | 2142 (right flip) | **131 ms** |

So your style is right for three spawns and wrong for two:
- **diag_right**: flip **right** instead. The best flip here is your
  technique mirrored: stick up-left, air roll right held through the dodge.
  If you keep a left flip, use the classic style instead: stick 32° toward
  the flip (up-left), air roll pressed 3 ticks after the dodge (1902 mean,
  8 ms behind the right flip). Your roll-held left flip here goes over
  whenever the cancel comes a tick or two early.
- **offcenter_left***: flip **right**, again your technique mirrored: stick
  about 17° up-left, air roll right held from before the first jump (2142
  mean). A classic left flip is next best (stick 45° up-left, air roll from
  4 ticks after the dodge: 2160 mean, +18 ms). Your roll-held left flip is
  131 ms slower than the best flip here.

The air roll itself is worth keeping. No optimum turned it off. On the
centre, the best flip without air roll is 2731 ms, about 270 ms slower.

### Your flip part by part (centre kickoff)

Each row changes one part of your median flip with the rest kept as you do
it. "Gain alone" is the ms that part is worth by itself. "Forgiveness" is the
range that stays within 5 ms of the best, with the rest of the flip
coached. For your left flip, "right" means away from the flip.

| part | you | coached | gain alone | forgiveness (coached flip) |
|---|---|---|---|---|
| first jump held | 7 ticks | 8 | 12 ms | 6–8 ticks |
| jump → dodge | 14 ticks | 9 | 5 ms | 9–11 ticks |
| stick during the first jump | centred (−0.08) | 60% right | 15 ms | 40–100% right |
| when the stick goes up to the dodge position | 12 ticks before the dodge | on the dodge press | 3 ms | 0–9 ticks before |
| stick angle at the dodge | 17° right | 45° right | 20 ms | 40–45° right |
| air roll left, pressed | 15 ticks before the dodge | 14 before | 1 ms | 2–14 before |
| air roll held | 117 ticks | 133 | 7 ms | 128–160 |
| stick back (cancel) | 8 ticks after the dodge | 3 after | 11 ms | 1–3 after |
| how far back | 88% | 90% | 4 ms | 90% |
| how long it's held back | 104 ticks | 62 | 6 ms | 50–62 ticks |
| letting go of it | over 2 ticks (sudden) | over 40 ticks | 3 ms | 17–40 ticks |
| stick sideways while held back | half left (toward the flip) | half right | 2 ms | 10–50% right |
| first jump, ticks after go | 66 (searched, not yours) | 58 | 0 | 47–70 |

The single-part gains don't add up: some parts only pay off together. The
order below is what to fix first.

### Fixes in order (centre)

From your median flip, one change at a time, each time the one worth the most
given the fixes before it. ms are done exactly / on average under error.

| # | change | ms saved (exact) | your time after (exact / mean) |
|---|---|---|---|
| | your median | | 2522 / 2531 |
| 1 | during the first jump, hold the stick 60% **right** (away from the flip) instead of centred | 15 | 2507 / 2526 |
| 2 | keep it there until the dodge press: don't push it up right after the jump | 11 | 2496 / 2505 |
| 3 | pull back **3 ticks** after the dodge instead of 8 | 13 | 2484 / 2485 |
| 4 | let go of the stick back gradually (over about 40 ticks), not all at once | 3 | 2481 / 2484 |
| 5 | first jump 8 ticks earlier after go (58) | 2 | 2480 / 2481 |
| 6–9 | jump held 8, air roll 133 ticks, roll press, cancel 90% | ~0 | 2479 / 2481 |
| 10 | dodge stick 45° right instead of 17° | 4 | 2475 / 2479 |
| 11 | hold the stick back 62 ticks instead of 104 | 6 | 2470 / 2473 |
| 12 | while holding back, push it half right instead of half left | 8 | 2462 / 2468 |
| 13 | dodge 9 ticks after the jump instead of 14 | 0 | 2462 / 2463 |

The top three save 38 ms done exactly and 46 ms on average, two thirds of
the gap.

Why the cancel time matters now: the game ignores pulling back for the
dodge's first 5 ticks (the full flip spin runs whatever the stick says), and
the cancel acts from the 5th. Pulling back anywhere 1–5 ticks after the dodge
gives that same cancel; the coached 3 ticks keeps a ±2-tick slip inside that
range. Your 8 ticks lets the spin run 3 ticks too long. Never pull back on
the dodge tick itself: the game reads that as the dodge direction (a back
flip).

### How the search works

- `cargo run --release --bin speedflip -- --search [--threads 6]` searches
  every spawn and side: the fastest flip, then the coached one (the lowest
  mean under human error), from several starts. Landings are held within 20°
  of flat. Air roll on/off and every stick angle are searched.
  - `--user-style`: only your style (to measure what it costs).
  - `--no-air-roll`: only flips without air roll.
- The pins are in `src/labs/speedflip/ideal.rs`: `ideal()` is the fastest,
  `coached()` the coached flip. Each is the best of all searches.
- `speedflip --robust` reports both pins' robustness and their 5 ms windows.
- `speedflip_user` gives this verdict; `speedflip_user --rlcal-pinned` writes
  the in-game tests.
- Search logs: `docs/speedflip-search/`. Findings with evidence:
  `docs/mechanics/findings/speedflip-optimum.md`.

### Robustness

`labs::speedflip::robust` replays each flip 400 times. Each attempt shifts
every input interval by a random −2..+2 ticks and turns the stick at the
dodge and the cancel by up to ±5°. It reports:
- the mean, p90 and worst time lost;
- the share of attempts that are still clean speedflips;
- per input, the shift that loses at most 5 ms.

A flip a few ms slower done exactly can be hundreds of ms faster on average,
so coach the most forgiving flip, not the fastest.

### Still to check

- In game: the `speedflip_opt_*_v2` and `speedflip_coach_*` tests
  (calibration/tests/SESSION_NEXT.md) check the new flips on the real game.
- Off-centre: re-run the search now that the boost-pad patch (#47) is in.
- These are free-play flips put on a kickoff:
  - the go→jump tick is searched, not yours;
  - boost and throttle are held;
  - after landing, a ball chase steers.
- The error model is a default human (±2 ticks, ±5°), not your own measured
  spread. Your 100 real kickoffs show a smaller loss than it predicts (above);
  the spread per input interval in those runs would give a fitted model.
- The part-by-part numbers are for the centre kickoff only.
- Coordinate search from several starts: a good optimum, not a proven global
  one.
