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

Patch numbers (#1–#43) refer to [`vendor/PATCHES.md`](../../vendor/PATCHES.md),
where each RocketSim change has its full evidence. Patches #44–#46 (flip
cancel lag, flip window, jump presses after a wall jump) were measured on
2026-12-10 and sit on a branch that isn't merged yet: the game behaviour
they describe is ✅, only the fix to RocketSim is pending. The recordings
themselves are game data and are never committed; the run ids name
folders in RLCal's data folder, listed in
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
| Speedflip | [speedflip.md](speedflip.md) | the user's median flip in game (305 ticks to the touch); optima pending a re-search |
| Flip cancel / diagonal cancel | [flip-cancel.md](flip-cancel.md) | fully measured: 5-tick lag, pitch only |
| Half flip | [half-flip.md](half-flip.md) | three cancel timings measured |
| Wavedash | [wavedash.md](wavedash.md) | press window measured (0–4 ticks before landing) |
| Zap dash / chain dash | [zap-chain-dash.md](zap-chain-dash.md) | zap dash: RocketSim optimum, `zapdash2_` tests pending; chain dash scripts desynced |
| Wall dash | [wall-dash.md](wall-dash.md) | pieces measured; no working wall dash recorded |
| Stall | [stall.md](stall.md) | fully measured |
| Flip reset | [flip-reset.md](flip-reset.md) | 3-wheel rule and no expiry measured; wheel push not in RocketSim |
| Air dribble | [air-dribble.md](air-dribble.md) | one nose carry; mostly open |
| Dribble / flicks | [dribble-flicks.md](dribble-flicks.md) | roof bounce measured; the flick missed in game |
| Shot power / power shot | [shot-power.md](shot-power.md) | fully measured, RocketSim within 14 uu/s |
| 50/50 | [fifty-fifty.md](fifty-fifty.md) | game outcomes measured; RocketSim wrong |
| Kickoff | [kickoff.md](kickoff.md) | scripted touch ticks measured |
| Landing / recovery | [landing-recovery.md](landing-recovery.md) | flat, nose-down, sideways, with and without powerslide |

## The findings that matter most

1. **The game ignores the flip cancel for the first 5 ticks of a dodge.**
   Stick back on ticks 1–4 after the press does nothing; RocketSim used to
   cancel at once, which is why its "optimal" early-cancel speedflips were
   3–14 ticks slower in the real game. ([flip-cancel.md](flip-cancel.md))
2. **Three wheels on the ball reset your flip, and it never expires**, but
   the real game's wheels push the ball away (~1.75 uu/s per wheel per
   tick), so none of the six slow contacts recorded reached a third wheel. ([flip-reset.md](flip-reset.md))
3. **The flip window is 1.25 s from when the jump stops pushing**: 174
   ticks after the press of a full jump, 153 after a tap.
   ([physics.md](physics.md#the-flip-window))
4. **A jump press reads the previous tick's wheels**: a dodge is possible
   7 ticks after a jump at the earliest, and a press during the 6 ticks
   the wheels still touch is ignored (this broke every scripted wall dash).
   ([physics.md](physics.md#wheel-contact-and-on-the-ground))
5. **Shot power is predictable to 1 uu/s**: ~1.45× the relative speed at
   low speed, 1.37× at 2300, 1.12× at 4600; 30° off centre costs 7 %, 60°
   costs 36 %. ([shot-power.md](shot-power.md))

## How to add to this

Each new finding gets: the plain-language rule, the number, and its mark
with the test and run id. A RocketSim prediction stays 🧪 until a recording
confirms it. Long evidence belongs in `vendor/PATCHES.md` or the test's
comment in `tests.rlcal`; link it from here.
