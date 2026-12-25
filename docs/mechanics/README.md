# Mechanics knowledge base

What it takes to do each Rocket League mechanic, tick by tick, and how
sure we are of every number. The numbers come from three places: per-tick
recordings of the real game made by our BakkesMod plugin RLCal, RocketSim
(the simulator this trainer runs on, patched until it matches those
recordings), and the community. Each claim says which.

## Evidence levels

| mark | meaning | what a claim carries |
|---|---|---|
| ✅ | **Verified in the real game** | the RLCal test name, the run id, and the numbers |
| 🧪 | **RocketSim only**: a prediction, or a constant from RocketSim's source, not yet checked against a recording | the source file or the search that produced it |
| 💬 | **Community claim**: from guides, videos or other trainers; unverified, or contradicted by our data (the page says which) | the source |

Patch numbers (#1–#59) refer to [`vendor/PATCHES.md`](../../vendor/PATCHES.md),
where each RocketSim change has its full evidence; all of them are in this
repo's `vendor/`. The recordings themselves are game data and are never
committed; the run ids name folders in RLCal's data folder, listed in
[`calibration/tests/SESSION_NEXT.md`](../../calibration/tests/SESSION_NEXT.md).

Units: uu (Unreal units), uu/s, Z up. A tick is one 120 Hz
physics step, 8.33 ms.

## Start here

- [physics.md](physics.md): the shared rules every mechanic uses (ticks,
  hitbox, wheels, input, jump, flip window, dodge, cancel, air control,
  boost and pads, speeds, walls, ball, touches, wheels on the ball, bumps).
- [open-questions.md](open-questions.md): everything not yet verified, and
  the test that would settle it.

## Mechanics

| mechanic | page | how well verified |
|---|---|---|
| Speedflip | [speedflip.md](speedflip.md) | the cancel rule and the user's 100 real kickoffs ✅; the optima and coached flips 🧪 (re-searched on #44–#46, in-game check pending) |
| Kickoff | [kickoff.md](kickoff.md) | real and scripted touch ticks per spawn, the off-centre pad ✅ |
| Flip cancel / diagonal cancel | [flip-cancel.md](flip-cancel.md) | fully measured: acts from D+5, pitch only |
| Half flip | [half-flip.md](half-flip.md) | three cancel timings measured |
| Wavedash | [wavedash.md](wavedash.md) | press window measured (0–4 ticks before landing) |
| Zap dash / chain dash | [zap-chain-dash.md](zap-chain-dash.md) | zap dash: RocketSim optimum, `zapdash2_` not recorded; chain dash: fixed-rhythm scripts desync ✅ |
| Wall dash | [wall-dash.md](wall-dash.md) | pieces measured; no working wall dash recorded |
| Stall | [stall.md](stall.md) | fully measured |
| Flip reset | [flip-reset.md](flip-reset.md) | 3-wheel rule, no expiry, the wheels' push and the touch cadence measured; RocketSim matches every `reset_*` |
| Air dribble | [air-dribble.md](air-dribble.md) | one nose carry; mostly open |
| Dribble / flicks | [dribble-flicks.md](dribble-flicks.md) | roof bounce measured; the flick missed in game |
| Shot power / power shot | [shot-power.md](shot-power.md) | fully measured, RocketSim within 14 uu/s |
| 50/50 | [fifty-fifty.md](fifty-fifty.md) | game outcomes measured; RocketSim wrong |
| Landing / recovery | [landing-recovery.md](landing-recovery.md) | flat, nose-down, sideways, with and without powerslide |

### Evidence marks per page (2026-12-11)

Marks counted on the pages (a table row or bullet usually carries one;
community-claim tables carry one 💬 for the table, so 💬 is undercounted):

| page | ✅ | 🧪 | 💬 |
|---|---|---|---|
| physics.md | 132 | 42 | 1 |
| speedflip.md | 20 | 19 | 1 |
| kickoff.md | 14 | 9 | 0 |
| flip-reset.md | 23 | 1 | 1 |
| landing-recovery.md | 21 | 1 | 0 |
| flip-cancel.md | 16 | 3 | 0 |
| wavedash.md | 16 | 0 | 1 |
| shot-power.md | 15 | 2 | 0 |
| stall.md | 13 | 4 | 0 |
| half-flip.md | 12 | 1 | 1 |
| wall-dash.md | 12 | 3 | 2 |
| dribble-flicks.md | 11 | 4 | 2 |
| air-dribble.md | 10 | 4 | 1 |
| zap-chain-dash.md | 9 | 11 | 3 |
| fifty-fifty.md | 8 | 1 | 1 |
| **all pages** | **332** | **105** | **14** |

## Evidence logs

Dated findings, kept as written with update notes where later evidence
changed them; the pages above are the current picture.

- [findings/dodge-timing.md](findings/dodge-timing.md): flip cancel lag,
  flip window, presses after a wall jump (#44–#46).
- [findings/replay-sticks.md](findings/replay-sticks.md): a double
  reset goal rebuilt from a replay and scored in the game
- [findings/replay-physics.md](findings/replay-physics.md): RocketSim
  against real `.replay` files: flight, driving, powerslide, ball touches.
- [findings/boost-pads.md](findings/boost-pads.md): pickup cylinder, drawn
  position, respawn (#47).
- [findings/wheel-ball-contact.md](findings/wheel-ball-contact.md): the push,
  friction, resets (#50–#56).
- [findings/session-2026-12-10b.md](findings/session-2026-12-10b.md): touch
  cadence (#58), auto-roll on the ball (#57), goal frame and ramps (#59),
  50/50 data.
- [findings/speedflip-optimum.md](findings/speedflip-optimum.md): the
  re-searched optima per spawn.
- [findings/user-kickoffs-2026-12-10.md](findings/user-kickoffs-2026-12-10.md):
  the user's 100 real kickoffs.
- [findings/speedflip-comparison.md](findings/speedflip-comparison.md):
  superseded (pre-#44).
- [findings/pinch-pogo.md](findings/pinch-pogo.md): RocketSim predictions
  for pinches and pogos (pre-#44, nothing recorded).

## The findings that matter most

1. **The game ignores the flip cancel on the dodge's press tick and the 4
   ticks after it; it acts from D+5.** Stick back on D+1…D+4 does nothing to
   the pitch, stick back on D itself turns the dodge into a back flip. Stock
   RocketSim cancelled at once, which is why its "optimal" early-cancel
   speedflips were 3–14 ticks slower in the real game. For a speedflip,
   aim at about 3 ticks after the dodge. ([flip-cancel.md](flip-cancel.md))
2. **Three wheels on the ball reset your flip, and it never expires**, but
   each wheel on the ball pushes it 1.667 uu/s per tick, so none of the six
   slow contacts recorded reached a third wheel. Meet the ball fast and
   square. ([flip-reset.md](flip-reset.md))
3. **The flip window is 1.25 s from when the jump stops pushing**: 174
   ticks after the press of a full jump, 153 after a tap.
   ([physics.md](physics.md#the-flip-window))
4. **A jump press reads the previous tick's wheels**: a dodge is possible
   7 ticks after a jump at the earliest, and a press during the 6 ticks
   the wheels still touch is ignored (this broke every scripted wall dash).
   ([physics.md](physics.md#wheel-contact-and-on-the-ground))
5. **The user's real kickoffs are 4–9 ticks (33–75 ms) off the optimum at
   the median, 1–3 at best**; the cancel (8–9 ticks after the dodge instead
   of about 3) is the shared fix, diag_right the weak spawn.
   ([kickoff.md](kickoff.md), [speedflip.md](speedflip.md))
6. **Boost pads reach further than they look**: a small pad is taken with
   the car's centre 175.6 uu from it, a big one 207.8, and in the air up to
   96 uu above it. ([physics.md](physics.md#boost-pads))
7. **Shot power is predictable to 1 uu/s**: ~1.45× the relative speed at
   low speed, 1.37× at 2300, 1.12× at 4600; 30° off centre costs 7 %, 60°
   costs 36 %. ([shot-power.md](shot-power.md))

## How to add to this

Each new finding gets: the plain-language rule, the number, and its mark
with the test and run id. A RocketSim prediction stays 🧪 until a recording
confirms it. Long evidence belongs in `vendor/PATCHES.md` or the test's
comment in `tests.rlcal`; link it from here.
