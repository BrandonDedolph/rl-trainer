# Flip reset

Getting your flip back in the air by touching the ball with your wheels.
The game counts it as landing: three wheels on the ball is "on the ground"
for one tick, and you get a fresh jump that never runs out.

## How it works physically

| Rule | evidence |
|---|---|
| **3 wheels** touching the ball on one tick give the flip back, on that tick | ✅ `reset_3w_1t`, `reset_3w_1t_y`, `reset_3w_long_x` (run 20261210-174512): `has_flip` turns on the row 3 wheels touch; the later dodge works |
| 4 wheels do too | ✅ `reset_4w_1000`, `reset_4w_1t`, `reset_4w_fast`, `reset_falling_4w` |
| 1 or 2 wheels never do, however long | ✅ `reset_1w`, `reset_2w_axles`, `reset_2w_fast`, `reset_2w_side` |
| The reset flip never expires | ✅ `resetwin_0p5`, `_1p5`, `_3p0` (a dodge 0.5, 1.5 and 3 s after the reset all work); `resetwin_dj_3p0` (a double jump at 3 s) |
| Why it never expires: a reset clears "has jumped", so the 1.25 s window (which runs from a jump) never starts | 🧪 RocketSim `Car.cpp` (`HasFlipReset` = not on ground and not jumped); consistent with ✅ above |
| A car that never jumped has the same unlimited flip | ✅ `resetwin_nojump_3p0` |
| Touching the ball with the wheels counts as a touch | ✅ the first wheel contact fires `Ball_TA.OnCarTouch` (type 3) without a `Car_TA.OnHitBall` |
| Later wheel contacts are touches only when a new wheel joins 18+ ticks (0.15 s) after the last touch | ✅ `touchcad_*` (runs 20261210-191313, -192210); RocketSim since PATCHES #58 ([physics.md](physics.md#wheels-on-the-ball)) |
| RocketSim resets on the same tick as the game | ✅ (SESSION_NEXT finding: same tick in all 3+-wheel tests) |

💬 Common advice says "all four wheels", and `tests.rlcal` listed "you need
all 4" as one hypothesis. The game says three is enough, which is also what
RocketSim does (`isOnGround = numWheelsInContact >= 3`, `Car.cpp`).

## The hard part: the wheels push the ball away

The wheels are suspension rays, not solids, but in the real game they push
the ball: each wheel on it adds 1.667 uu/s per tick along its own contact
normal, through the ball's centre, whatever the speed or compression. ✅
fit over 681 ticks, residual 0.007 uu/s (`reset_1w`,
`reset_2w_*`, `reset_4w_*`, `push_drop_wheels_*`). Four wheels hold a
falling ball up against gravity. ✅ `push_drop_wheels_100`.

RocketSim pushes the same way since PATCHES #50 (with #51–#56 for the
friction, stickiness, auto-roll and touches): ✅ every `reset_*` wheel mask
and reset tick matches the game's.

Consequence: a slow approach that keeps two wheels on the ball pushes it
off before the third arrives. `reset_4w_long`, `reset_3w_long`,
`reset_upright_4w`, `reset_rising_4w`, `reset_dj_4w` and
`reset_jump_on_contact` all reached only 2 wheels in game and got no reset,
though stock RocketSim reached 3–4 and reset (patched RocketSim: 2 wheels,
no reset, as in game). ✅ The resets that worked in game
were the ones where the ball arrived fast (2000 uu/s across the wheels,
`reset_3w_1t`) or the car met it squarely.

## Inputs and timing

| | window | evidence |
|---|---|---|
| Contact | 3+ wheels on the ball on the **same** tick | ✅ |
| Approach | fast and square: wheels meet the ball together; slow, tilted contacts lose the ball before the third wheel lands | ✅ (the 2-wheel failures above) |
| Using the reset | any time later: no limit | ✅ up to 3 s tested |
| Dodge after the reset | the usual dodge rules; it's a full dodge | ✅ |
| Jump on contact (holding jump while touching) | no reset in the scripted test (2 wheels only) | ✅ `reset_jump_on_contact`; whether holding jump matters at all is open |

## Common mistakes

| Mistake | Cost |
|---|---|
| Two wheels only (ball off-centre under the car) | no reset ✅ |
| Slowly settling onto the ball | the wheels push it away before 3 touch ✅ |
| Waiting too long | not a mistake: the reset never expires ✅ |
| Using the reset for a double jump | works ✅ (`resetwin_dj_3p0`) |

## Verified vs open

- ✅ The 3-wheel rule, no expiry, the push per wheel (in RocketSim since
  #50), the touch cadence (#58), and that RocketSim matches the reset tick
  and the wheel masks in every `reset_*` test.
- Open: whether a body hit restarts the 18-tick touch wait; the user-style
  reset (an air dribble into the reset): see [air-dribble.md](air-dribble.md).

Evidence logs: [findings/wheel-ball-contact.md](findings/wheel-ball-contact.md)
(the push, friction, the reset table) and
[findings/session-2026-12-10b.md](findings/session-2026-12-10b.md#oncartouch-re-fire-during-wheel-contact-)
(the touch cadence).

## Tests

`reset_*`, `resetwin_*`, `push_*`, `ballhit_wheels_on_ball*` in
[`tests.rlcal`](../../calibration/tests/tests.rlcal). The decisive 3-wheel
runs are `reset_3w_1t`, `reset_3w_1t_y` and `reset_3w_long_x`.
