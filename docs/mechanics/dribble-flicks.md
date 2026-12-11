# Dribble and flicks

Carrying the ball on the roof while driving, then launching it with a
flick: a jump and a dodge (or a backflip, the "musty") that hits the ball
from underneath.

## How it works physically

| Rule | evidence |
|---|---|
| The ball touches the car within 1.905 uu of the hitbox; a ball resting on the roof is "touching" | ✅ PATCHES #31 |
| Roof 40.08 uu above the car's origin | ✅ #31 |
| The extra hit impulse fires at most every other tick of a continuous contact | 🧪 `Ball::_OnHit`; consistent with the matching `dribble_*` touch ticks one step ✅ |
| `Car_TA.OnHitBall` fires on every contact tick; `Ball_TA.OnCarTouch` once per touch | ✅ `dribble_*` hit rows (run 20261210-174647) |
| A flick's power is a normal touch: relative speed × the factor, from the car's rotation and dodge | ✅ the touch formula, [shot-power.md](shot-power.md) |

## What the recordings show

Ball resting on the roof of a car driving at 400 uu/s with throttle 0.2
(run 20261210-174647):

| test | in game | RocketSim's prediction |
|---|---|---|
| ball on the roof while driving | bounces on the roof: contact on ticks 9–11, 22–24, 34–35, 43–44 | contact on ticks 9–10, 18–21, 26–27, 32–33, 39–40 |
| `dribble_roof_jump` (24-tick jump from tick 49) | last contact ticks 50–52, ball ends at 447 forward, −85 up | contact to tick 70, ends at 433, −166 |
| `dribble_roof_flick` (8-tick jump, forward dodge on tick 65) | **the dodge never touched the ball** (no contact after tick 52); ends at 448, −47, same as the plain jump | flick on tick 69; ball ends at 560 forward, +270 up, spin 5.3 |
| `dribble_musty` (ball toward the back, backflip on tick 65) | contact to tick 52, ends at 255 forward | 244 forward |

✅ game (`hit_n` rows, which count the tick before). One step at a time RocketSim matches each touch (SESSION_NEXT),
but over a full second the ball's bounce rhythm on the roof drifts (about a
12-tick period in game vs about 8 in RocketSim), so the scripted flick
missed in game. Open: why the bounce on the roof differs
([open-questions.md](open-questions.md#ball-and-touches)).

Reading for a player: a ball "resting" on the roof at constant throttle is
really bouncing, about every 12 ticks (100 ms) in the game. ✅ A flick has
to be timed to a moment the ball is down on the roof; a fixed rhythm off
the jump doesn't work. 🧪 (from the missed flick)

## Inputs and timing

| step | window | status |
|---|---|---|
| Carry | throttle to match the ball's speed | 💬 |
| Jump | the ball must be on the roof (in contact) when the jump starts | 🧪 |
| Dodge (flick) | ≥ 7 ticks after the jump press ✅; then as soon as possible so the nose rises into the ball | 🧪 |
| Musty | ball toward the back of the roof, backflip | 💬 |

## Common mistakes

| Mistake | Cost |
|---|---|
| Jumping while the ball is in the air above the roof | the flick misses (the scripted `dribble_roof_flick` in game) ✅ |
| Dodging within 6 ticks of the jump | nothing happens ✅ |

## Verified vs open

- ✅ The contact threshold, the every-tick hit events, the roof's bounce
  rhythm in game, and that the scripted flick missed.
- Open: the roof bounce (why RocketSim's rhythm differs); a flick that
  connects in game, and its power by dodge direction and timing.

## Tests

`dribble_*`, `ballhit_rest_on_car`, `ballhit_dribble_carry`,
`ballland_roof`, `ballland_nose` (re-recorded with clean flags in run
20261210-192021: car one-step 0.49 uu/s, ball 0.91, touch-tick ball 2.8) in
[`tests.rlcal`](../../calibration/tests/tests.rlcal).
