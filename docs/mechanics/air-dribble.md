# Air dribble

Carrying the ball through the air on the car's nose or roof with boost,
touching it repeatedly, often into a [flip reset](flip-reset.md) or a
shot. It is the least verified page here: no air dribble has been
recorded in the real game yet.

## How it works physically

| Rule | evidence |
|---|---|
| A ball resting on the car is in contact within 1.905 uu of the hitbox, so it "touches" every tick | ✅ `ballhit_rest_on_car`, `ballhit_dribble_carry` (PATCHES #31) |
| During a continuous contact Psyonix's extra hit impulse fires at most every other tick | 🧪 `Ball::_OnHit`; consistent with matching dribble tests ✅ |
| The extra impulse depends on the **relative** speed: a ball carried at the car's speed gets almost none; the push comes from the contact itself | 🧪 formula ([physics.md](physics.md#carball-touches)) |
| Air boost +8.82 uu/s per tick along the car's nose | ✅ (#4) |
| Air roll and pitch rates, damping and the 5.5 rad/s cap | ✅ suite match ([physics.md](physics.md#air-control-and-air-roll)) |

## What the recordings show

`dribble_air_nose` (run 20261210-174647): car at z 500 pitched 50° up,
moving with the ball at 500 uu/s, ball resting on the nose, boost held.

| row | car (forward, up) uu/s | ball (forward, up) | centre distance |
|---|---|---|---|
| 20 | 415, 386 | 414, 384 | 166.8 |
| 40 | 510, 399 | 526, 392 | 166.1 |
| 56 | 590, 422 | **821**, 414 | 167.5 |
| 80 | 709, 467 | 816, 281 | 174.8 |

✅ The ball rode the nose for 56 ticks (a contact every row), then one
touch knocked it 230 uu/s ahead and the car lost it. `dribble_air_nose_coast`
(no boost) kept the ball on the nose for all 90 ticks while both slowed
together. ✅ RocketSim matches the dribble group on touch ticks
(SESSION_NEXT, one-step dv < 0.5).

Reading: with boost held, the car gains on the ball until a touch carries
enough relative speed to pop it off. Feathering boost to keep the ball's
and car's speed together is what keeps the carry. 🧪 (from the two
recordings; the exact pop condition is open)

## Inputs and timing

Not measured in game. 💬 Community technique: pop the ball up the wall or
off the ground, take off with a jump and boost so the nose meets the ball,
then feather boost and steer with pitch and yaw to keep the ball over the
nose. A search for scripted air dribbles into flip resets is in progress
on another branch (`airdribble_search` and the `airdribble_reset_*` tests,
not merged into main as of 2026-12-11; RocketSim-only so far): its results
should land here once recorded in game.

What already applies to an air dribble into a reset ✅: three wheels on the
ball on one tick give the flip back, and each wheel on the ball pushes it
1.667 uu/s per tick, so a slow, tilted wheel contact loses the ball at two
wheels ([flip-reset.md](flip-reset.md)). A ball resting on the wheels
counts as a new touch only when a wheel joins 18+ ticks after the last touch
([physics.md](physics.md#wheels-on-the-ball)), which matters for the
game's touch events, not for the physics.

## Common mistakes

| Mistake | Cost |
|---|---|
| Holding boost the whole carry | the car out-runs the ball and pops it (`dribble_air_nose`: lost after 56 ticks) ✅ for that start; general 🧪 |
| Slow wheel contact when going for a reset | the wheels push the ball away ([flip-reset.md](flip-reset.md)) ✅ |

## Verified vs open

- ✅ Contact and carry on the nose with and without boost, from one start.
- Open: everything else. A recorded air dribble from the ground and off
  the wall; the pop condition during a carry. (The wheel push an air
  dribble into a reset depends on is in RocketSim since PATCHES #50.) See
  [open-questions.md](open-questions.md#air-dribble-and-flip-reset).

## Tests

`dribble_air_nose`, `dribble_air_nose_coast`, `ballhit_dribble_carry`,
`ballhit_rest_on_car` in [`tests.rlcal`](../../calibration/tests/tests.rlcal).
