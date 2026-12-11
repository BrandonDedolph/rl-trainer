# Landing and recovery

Getting back on your wheels after a jump, flip or bump without losing
speed, and getting your jump back as early as possible.

## How it works physically

| Rule | evidence |
|---|---|
| Landing = 3+ wheels touching after a tick with fewer; it clears "has jumped", so the next press is a ground jump | ✅ patch #46's rule (`chaindash_x3`, `walldodge_noseup_direct`) |
| Air control and air throttle still act on the landing tick (they use last tick's contact) | ✅ [PATCHES #8](../../vendor/PATCHES.md#8-air-control-air-throttle-and-sticky-force-use-last-ticks-wheel-contact) (`jump_single` tick 506) |
| Boosting on the landing tick with no throttle: the wheels coast that tick | ✅ [PATCHES #43](../../vendor/PATCHES.md#43-boost-counts-as-throttle-only-if-a-wheel-touched-last-tick) |
| Without throttle, rolling wheels coast at −525 uu/s² | ✅ [physics.md](physics.md#throttle-braking-and-top-speeds) |
| Holding powerslide turns the coasting brake off and cuts side grip to 10 % | ✅ below; 🧪 the 10 % (`RLConst.h`) |
| Sideways motion on landing is lost to the tyres' side friction | ✅ below |
| With throttle and 1–3 wheels or the body touching, auto-roll rights the car onto the surface | ✅ [PATCHES #41](../../vendor/PATCHES.md#41-auto-roll-counts-only-touching-body-contacts) |
| Hard landings compress the suspension past its travel (down to −19.8 uu seen) | ✅ [PATCHES #11](../../vendor/PATCHES.md#11-suspension-compresses-past-max-travel) |

## What the recordings show

Car moving at 1500 uu/s, falling onto flat ground, **no input**, unless
powerslide is held (run 20261210-172410). Horizontal speed after the first
wheel touches:

| landing | first contact | +10 ticks | +30 | +60 |
|---|---|---|---|---|
| flat, facing the motion | 1496 | 1452 | 1364 | 1233 |
| flat, powerslide held | 1500 | 1500 | 1500 | 1500 |
| nose 20° down | 1498 | 1461 | 1373 | 1242 |
| nose 20° down, powerslide | 1500 | 1500 | 1500 | 1500 |
| sideways (car across its motion) | 1460 | **1011** | **497** | **174** |
| sideways, powerslide | 1496 | 1444 | 1343 | 1190 |

✅ `landing_*`; RocketSim matches the group (SESSION_NEXT).

Readings:
- A flat or slightly nose-down landing in line with your motion costs
  nothing beyond normal coasting (−4.4 uu/s per tick). With throttle or
  boost held it costs nothing. ✅
- Powerslide on landing keeps every bit of speed, even 20° nose down. ✅
- Landing **sideways** throws away 1000 uu/s in 30 ticks (a quarter of a
  second). Holding powerslide as you land sideways keeps 1343 instead
  of 497 at +30. ✅ This is the measured reason for the "powerslide on
  landing" habit.
- The 20° nose-down landing touched 2 wheels for 4 ticks first, then 4. ✅

## Inputs and timing

| goal | what | evidence |
|---|---|---|
| Keep speed | land wheels-down, aligned with your motion | ✅ |
| Landing at an angle to your motion | hold powerslide through the first ticks of contact | ✅ |
| Get the jump back | 3 wheels down; the press on the next tick is a ground jump | ✅ |
| Wavedash out of it | see [wavedash.md](wavedash.md) | ✅ |
| Recover from upside down | air roll / pitch (rates in [physics.md](physics.md#air-control-and-air-roll)); on the ground throttle + auto-roll | ✅ rules; no recovery recording |

## Common mistakes

| Mistake | Cost |
|---|---|
| Landing sideways without powerslide | ~1000 uu/s in 30 ticks ✅ |
| Releasing throttle in the air | the coast brake from the first landed tick (−4.4 per tick) ✅ |

## Verified vs open

- ✅ All landings in the table.
- Open: landings at larger angles (45°, 90°, on the roof), at higher
  speed, onto walls and curved ramps; the speed lost per degree of
  misalignment (a sweep in RocketSim, which matches this group, then a few
  recordings).

## Tests

`landing_*`, `drop_*`, `wall_to_ground` in
[`tests.rlcal`](../../calibration/tests/tests.rlcal).
