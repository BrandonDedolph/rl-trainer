# Zap dash and chain dash

**Zap dash**: land with the nose slightly down so the front wheels touch
first, press jump with the stick centred while only the front wheels touch,
then flip forward when the front pops back up. The flip's +500 uu/s kick is
kept because the wheels are back on the floor before the flip can rotate the
car. **Chain dash**: wavedashes back to back off small hops, usually
sideways with powerslide held.

Both rest on the [wavedash](wavedash.md) rules. The zap dash needs no
[flip cancel](flip-cancel.md): the floor stops the rotation.

> Correction (2026-12-10). This page used to call `zapdash_fr`/`_fl` zap
> dashes. Those tests are a **cancelled diagonal wavedash from a full hop**.
> Their results are kept below under that name. The zap dash itself is
> tested by `zapdash2_*`.

## What the community says it is 💬

| step | what the sources say | sources |
|---|---|---|
| Name | after Alexander "aZapatos" Franco (North American 1v1 player), who popularized it; also called the "donkey dash" | Dignitas; LearnRL |
| When | usually straight after a speedflip, "when they land without a flip", to win back speed; also off any jump or a wall transition | Dignitas; 0byte |
| First jump | "Tap jump" (or any landing) | LearnRL; 0byte |
| Nose | "Tip the nose down so your front wheels land first … a small tilt is enough"; "tilt the nose of your car slightly downwards" | LearnRL; Dignitas |
| Zap jump | "Jump while only the front wheels are touching … No direction + Jump"; "Immediately before the back wheels make contact, the player presses Jump. This action pops up the front of the car" | LearnRL; 0byte |
| Flip | "Wait for the nose to come up to roughly flat", then "Forward + Jump"; "a forward wavedash using the subsequent flip input" | LearnRL; 0byte |
| After the flip | nothing: no source mentions a cancel, holding the stick or air roll | all |
| Speed | "from a slow landing to top speed with no boost"; "more so than a traditional wavedash" | LearnRL; Dignitas |
| Mistakes | holding a direction on the zap jump ("you flip into the floor"); jumping after the back wheels land; too much nose down; flipping before the car levels out | LearnRL |

Where the sources disagree, or say nothing:

- **Is there a second jump?** LearnRL and 0byte require a separate
  stick-centred jump on the front wheels. Dignitas only describes the nose
  "bouncing" up ("tilt … slightly downwards, and then it will bounce upwards
  immediately allowing you to wavedash"), with no button named.
- **When is that jump?** LearnRL says "while only the front wheels are
  touching", 0byte "immediately before the back wheels make contact". Both
  fit the same window: after the front wheels touch, before the back ones do.
- **Direction.** Every source says forward. None says diagonal.
- **Who.** Only Dignitas names aZapatos; 0byte lists "Zap" as proponent.
- **Chaining.** No source describes repeated zap dashes. 0byte lists a "Curve
  Dash", a zap dash off the curve of a wall.
- No source gives timings in ms or frames.

So the brief this page was first written from was wrong twice. It described
a diagonal dodge pressed as the front wheels touch, and it treated the
cancelled diagonal wavedash as the zap dash.

Sources: [Dignitas, "Five New Mechanics"](https://dignitas.gg/articles/five-new-mechanics-to-spice-up-your-game);
[LearnRL, Zap Dash](https://learnrl.com/mechanics/zap-dash);
[0byte mechanics database](https://0byte-coding.github.io/rocket_league_mechanics/)
([data](https://github.com/0byte-coding/rocket_league_mechanics), `zap-dash`).
Reddit wouldn't load. The YouTube tutorials (Flitz's, linked from Dignitas,
and "Zap Dash like aZapatos") were seen only by title.

## Why it works: the physics 🧪

RocketSim with patches #44–#46, on `zapdash2_opt` (car at 1000 uu/s, tap
jump on tick 1, pitch −1 on ticks 20–27):

1. **Nose-down landing.** The front wheels touch on 102 and the back on 111.
   For those 9 ticks the car has 2 wheels down, so it is still "in the air"
   (fewer than 3 wheels; [physics.md](physics.md#wheel-contact-and-on-the-ground)).
2. **Zap jump = a double jump.** A press while the tick before had fewer than
   3 wheels is a dodge or double jump. With the stick centred it is a double
   jump: +291.67 uu/s along the car's up. The car is pitched about 13° nose
   down, so that up points forward: on 110, vy 1080 → 1138 (+58) and vz
   −233 → +37. The fall stops, and the car floats on its front wheels.
3. **The landing gives everything back.** The back wheels come down (4
   wheels on 114). Landing clears the jump and the double jump, so the car
   now has a flip with no jump used.
4. **The front pops up.** The front suspension, compressed by the landing,
   lifts the nose. From 122 only the back wheels touch.
5. **The flip.** Forward + jump on 128 sees fewer than 3 wheels on the tick
   before, so it is a dodge, with the full +500 kick (1170 → 1670). The
   front wheels are back down on 131, 3 ticks later, while the flip has
   barely started rotating. The floor ends it, and the landing clears the
   flip.

Speed sources over the dash: +58 from the zap jump's tilted impulse, about
+32 of throttle while the wheels are down (114–127), +500 from the flip.
The airtime is the 9 ticks before the zap jump and the 9 between the pop-up
and the flip landing. The car never rises above z 29 (17 at rest).

A wavedash off the same hop (`zapdash2_wavedash_ref`, dodge on 109, 2 ticks
before the back wheels) gets the +500 but not the +58. A dodge while only
the front wheels touch (`zapdash2_wavedash_front`, 104) is what the old brief
called a zap dash: the flip drives the nose into the floor, and the car
tumbles and ends at 1305.

The flip cancel plays no part. The wheels are down 3 ticks after the flip
press, and the cancel only acts from 5 ticks after it
([flip-cancel.md](flip-cancel.md)). In the search, cancel, holding the stick
and letting go gave the same result to 1 uu/s.

### The brief's version doesn't exist 🧪

A tap jump from flat ground, with the nose pushed down at once and a dodge 7–15
ticks after the press (the earliest a dodge can come, #46): none of 800
variants got the front wheels back down. Hold 1/3/6, pitch 0/0.5/1 for
6/12 ticks, forward and diagonal, cancel or not all failed. At 7–15 ticks
the car is 86–93 uu up and still rising, and pitch air control turns it
about 0.1 rad in that time. Each variant is just a low flip that hasn't
landed 130 ticks later. A zap dash needs a landing to start from.

## The RocketSim optimum 🧪

Search (scratch scripts over `rlcal_sim`, about 3700 variants). Search space:
nose-down pulse length 4–16 ticks, zap press tick 100–115, zap hold 1/8,
flip 2–25 ticks after the press, forward and four diagonal directions, and
after the flip cancel/hold/neutral. Objective: horizontal speed at tick 300
(the dash's speed kept), then the airtime, then the worst neighbour at ±1
tick.

| | inputs (from 1000 uu/s) | speed kept | ticks < 3 wheels after the zap press |
|---|---|---|---|
| **Zap dash** (`zapdash2_opt`) | tap; pitch −1 on 20–27; jump, stick centred, on 110; forward + jump on 128 | **1670** | 9 |
| Plain wavedash, same hop (`_wavedash_ref`) | dodge forward on 109 | 1580 | – |
| Wavedash on the classic nose-up hop (`wavedash_fwd_mid`) | 2-tick jump, nose up 8 ticks, dodge on 106 | 1581 (✅ 1580 in game) | – |
| Diagonal flip instead (`_diag_right`/`_left`) | forward-right/left + jump on 128 | 1555 | 9 |
| Hop, nothing else (`_hop_only`) | | 1371 (throttle) | |
| Just driving | | 1410 (throttle top speed) | |

So the zap dash is **+90 uu/s over a wavedash** from the same landing, and
+590 over the speed it started with. Forward beats diagonal by 115: a
diagonal flip's forward part is 354, not 500, and the car lands on 3 wheels
and scrubs.

Robustness (all `zapdash2_*`, forward flip):

| change | result |
|---|---|
| flip 2 or 1 tick early / late (126–130) | 1669–1671: a 5-tick window, any tick the front is up |
| zap jump 1 early (109) | 1676 (the best seen; 109–110 is the sweet spot) |
| zap jump 1 late (111, the tick the back wheels land) | 1669. The press reads the tick before (2 wheels), so it still double jumps, and the landing clears it on the same tick |
| zap jump 2 late (112, 4 wheels down) | 1663: a ground jump instead, the car barely leaves the floor, then the flip on 128 is a dodge (fewer than 3 wheels on 127). Works too |
| zap jump 2 early (108) | **fails**: 1235. The double jump comes too early, the car floats over the landing and there's no flip left |
| flip 6 or 10 ticks after the zap jump (116, 120) | **fails**: 1212, 1147. 4 wheels are down, so the press is a ground jump |

Timing for a player: the zap jump has a 4-tick window (109–112, 33 ms),
from 2 ticks before the back wheels land to 1 after. The flip has a 5-tick
window (42 ms) once the nose is up, about 18 ticks (150 ms) after the zap
jump.

The ground-jump variant (`_press_p2`) also covers the speedflip landing
"without a flip" that Dignitas describes. With no flip left, a press on the
front wheels does nothing, but a press 1–2 ticks after the back wheels
land is a ground jump, and the flip after it still works. 🧪 (`zapdash2_press_p2`
uses a hop that still has its flip; the no-flip landing isn't scripted yet.)

## Old tests: the cancelled diagonal wavedash ✅

`zapdash_fr` and `zapdash_fl` (run 20261210-172410) are a **cancelled
diagonal wavedash from a full hop**, not a zap dash. Car at 1078 uu/s, the
wavedash tests' nose-up hop, dodge forward-right 4 ticks before landing,
stick back from the next tick for 20 ticks.

| | before | +1 tick | +10 | +40 |
|---|---|---|---|---|
| `zapdash_fr` (cancelled diagonal wavedash), horizontal speed | 1078 | 1517 | 1462 | 1409 |
| `wavedash_fwd_mid`, for comparison | 1078 | 1578 | 1580 | 1580 |

✅ The cancelled diagonal wavedash gained 439 at first and kept 331 after 40
ticks. That is less than a straight wavedash, because part of its kick is
sideways and the car lands on one wheel first (wheels 1, 2, 2, 3 on the
landing ticks). The cancel did nothing: it acts from 5 ticks after the
press, and the car had landed by then.

## Chain dash

### What the community says it is 💬

Wavedashes chained over small hops: tap jump, wavedash, tap jump again at
once. Usually sideways or diagonal, with powerslide held throughout.

- Dignitas (wavedashing overview): repeated tap-jump and wavedash,
  "immediately tapping the jump button again", with powerslide, mostly
  sideways.
- GamePress: "rapid double-tap jumps followed by an air roll", "generally …
  sideways or diagonal", "constantly keep your powerslide held down";
  claims "supersonic by the second chain dash".
- The Spike: "Chain dashes link multiple wavedashes across small hops."
- Disagreements: GamePress adds air roll, Dignitas doesn't. One YouTube title
  ("Wall Dash/Chain Dash") uses the name for the wall version. The
  supersonic claim is unmeasured (Dignitas's traversal guide says three
  wavedashes or front flips).
- Related, from 0byte: Double Dash (two wavedashes "without an additional
  jump input"), Haon Dash, Horse Dash, Back Dashes.

So this page's earlier definition ("wavedashes one after another, each
landing giving the jump back") was right in substance. It missed that the
usual chain dash is sideways with powerslide. Our scripts are forward and
without powerslide.

Sources: [Dignitas, wavedashing overview](https://dignitas.gg/articles/wavedashing-in-rocket-league-a-comprehensive-overview);
[GamePress wavedash tutorial](https://www.gamepressunited.com/rocket-league-blog/complete-wavedash-tutorial/);
[The Spike](https://www.thespike.gg/rocket-league/beginner-guides/how-to-wave-dash-guide).

### What the recordings show ✅

`chaindash_x3` and `chaindash_flat_x3` script three forward wavedashes in a
row on fixed timings. In the real game they **went out of sync**. The second
hop landed on 2 wheels at row 180 and on 4 at 198, before the scripted
dodge, so the next press was a ground jump (has-jumped held 299–380). ✅ (run
20261210-172410)

Reading: each hop's flight time depends on the speed and the tilt it lands
with, so an open-loop script has to make every hop start from the same
state. `zapdash2_chain_x3` does that for zap dashes. Each zap starts 200
ticks after the last, so the car has sat on 4 wheels for about 70 ticks.
In RocketSim the three hops are then identical tick for tick (on the ground
again on 114, 314, 514). Speed: 1001 → 1670 → 2281 → 2300 (the cap, so the
third zap gains nothing). 🧪 A player times each press off that hop's
landing instead.

## Inputs and timing

| step | window | evidence |
|---|---|---|
| Zap: landing | nose a little down (RocketSim: pitch −1 for 8 ticks of a tap; front wheels 9 ticks before the back) | 💬 LearnRL; 🧪 |
| Zap: zap jump | stick centred, 2 ticks before the back wheels land to 1 after (4 ticks) | 🧪 `zapdash2_press_*` |
| Zap: flip | forward (not diagonal), while the front is popped up; 16–20 ticks after the zap jump | 🧪 `zapdash2_flip_*` |
| Zap: too early | flip while 4 wheels are down: a ground jump | 🧪 `zapdash2_flip_early_*` |
| Zap: cancel | not needed (the floor stops the flip before the cancel could act) | 🧪; ✅ 5-tick cancel lag |
| Chain: next hop | the tick after landing (3+ wheels) or later: it's a ground jump | ✅ #46 rule |
| Chain: each dodge | 0–4 ticks before that hop lands | ✅ wavedash window |

## What the new tests will verify

The `zapdash2_` batch ([SESSION_NEXT](../../calibration/tests/SESSION_NEXT.md)):

- that a stick-centred press on the front wheels is a double jump in the
  game, and that the landing gives the flip back (`_opt`, `_press_m1`);
- the press on the landing tick itself (`_press_p1`): RocketSim applies it
  and clears the flags on the same tick;
- the pop-up and the flip window, 126–130 (`_flip_m2` … `_flip_p2`);
- forward vs diagonal (`_diag_*`), and the +90 over a wavedash
  (`_wavedash_ref`);
- the too-early ground jumps (`_flip_early_6`, `_10`) and the failed early
  zap jump (`_press_m2`);
- identical hops in an open-loop chain (`_chain_x3`).

## Verified vs open

- ✅ The cancelled diagonal wavedash's speeds (`zapdash_fr/fl`); that a
  fixed-rhythm chain dash desyncs.
- 🧪 Everything about the real zap dash, until the `zapdash2_` batch is
  recorded.
- Open: the zap dash off a flipless speedflip landing (needs a test that
  starts in the air with `carflags jumped doublejumped`); the sideways,
  powerslide chain dash; whether the game's front suspension pops the nose
  as RocketSim's does.

## Tests

`zapdash2_*` (the zap dash), `zapdash_fr`, `zapdash_fl` (cancelled diagonal
wavedash), `chaindash_x3`, `chaindash_flat_x3` in
[`tests.rlcal`](../../calibration/tests/tests.rlcal).
