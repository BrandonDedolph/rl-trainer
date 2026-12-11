# Shot power and the power shot

How hard the ball leaves the car, and how to make it leave harder. The
short version: shot power depends on the speed **difference** between car
and ball at the contact and on how centred the hit is. A dodge into the
ball raises the car's speed (and its nose's speed) right at the touch.

## How it works physically

A touch is a normal collision plus Psyonix's extra hit impulse
([physics.md, Car–ball touches](physics.md#carball-touches)):

- extra impulse = relative speed (capped at 4600) × a factor that falls
  from 0.65 (up to 500 uu/s) to 0.55 (2300) to 0.30 (4600);
- its direction is from the car to the ball, flattened (vertical part
  × 0.35) and with the part along the car's nose cut to 65 %;
- it uses the state at the start of the tick (patch #30). ✅

## What the recordings show

Car flying level in the air into a ball at its hitbox-centre height (run
20261210-174647). Ball speed change on the touch tick:

| relative speed | head on | 30° off centre | 60° off centre |
|---|---|---|---|
| 250 | 369 (1.48×) | | |
| 500 | 738 (1.48×) | 688 | |
| 1000 | 1448 (1.45×) | 1350 | 928 |
| 1500 | 2130 (1.42×) | | |
| 2000 | 2784 (1.39×) | 2590 | |
| 2300 | 3161 (1.37×) | | 1807 |
| 2800 | 3695 (1.32×) | | |
| 3000 | | 3610 | |
| 3400 | 4264 (1.25×) | | |
| 4000 | 4755 (1.19×) | | |
| 4600 | 5169 (1.12×) | 4759 | 2544 |

✅ game; RocketSim's predictions in `tests.rlcal` agree to under 1 uu/s on
every one (2800: 3694, 4600: 5168). Above 2300 relative, the ball was moving
toward the car (car 2300 + ball). At 60° the ball's spin hits the 6 rad/s
cap. ✅

Readings for a player:
- A centred hit on a still ball leaves at ~1.45× your speed at low speed,
  ~1.37× at 2300. ✅
- Meeting a ball coming at you adds its speed to the relative speed, but
  the factor drops: 4600 relative gives 5169, only 1.12×. ✅
- 30° off centre costs 7 % (1350 vs 1448); 60° costs 36 % and turns the
  rest into spin. ✅

### The power shot (dodge into the ball)

`shotpower_dodge_*`: driving on the ground, jump, front flip into a ball
resting on the floor.

| approach speed | car speed at the touch | ball Δv, game | RocketSim's prediction |
|---|---|---|---|
| 1400 | 1930 | 2717 | 2717 |
| 2000 | 2299 | 3057 | 3071 |
| 2300 | 2296 | 3215 | 3216 |

✅ game; RocketSim agrees to 14 uu/s or better, on the same touch ticks.

Readings:
- The dodge took the 1400 car to 1930 at the touch, and the ball left at
  2717: 1.41× the car's speed, about the ratio of a level hit at that speed
  (1.39–1.42×). The power shot's gain is the speed the dodge adds, not a
  special multiplier. ✅ (ratios from the rows)
- From 2000 and 2300 the car is at the 2300 cap at the touch either way
  ([physics.md](physics.md#the-kick)), yet the ball got 3057 vs 3215: the
  difference is where and how the rotating car met the ball, not speed. 🧪
  (the contact points weren't compared)

## Inputs and timing

| | what | evidence |
|---|---|---|
| Line up | hit through the ball's centre; every 30° off costs 7 %, 60° costs 36 % | ✅ |
| Dodge | front flip so the nose meets the ball during the flip's first ticks | 🧪 (timing per speed in the tests; not swept) |
| Speed | more is better, but the factor falls: each extra 500 uu/s of relative speed adds less | ✅ |

## Common mistakes

| Mistake | Cost |
|---|---|
| Off-centre hit | 7 % at 30°, 36 % at 60° ✅ |
| Dodging at top speed for power | the kick adds little at 2300 ✅ |

## Verified vs open

- ✅ The whole airborne table, incl. off-centre hits.
- ✅ The three dodge shots.
- ✅ RocketSim matches the recorded off-centre and spinning-ball tests
  (`spin_*`, run 20261210-174647) one step to 0.01 uu/s since
  [PATCHES #59](../../vendor/PATCHES.md#59-the-balls-averaged-world-contact-normal-is-a-unit-vector)
  (`spin_hit_side` was 79 uu/s off, from the ball's bounce off the
  floor-wall edge, not the hit).
- Open: the best dodge timing vs speed (which contact point gives the 3215);
  the player-facing numbers for hits low and high on the ball (the `spin_*`
  runs are recorded and match; their exit speeds and spins aren't
  tabulated here yet).

## Tests

`shotpower_*`, `spin_hit_*` in [`tests.rlcal`](../../calibration/tests/tests.rlcal);
`ball_hit_impulse_from_tick_start_state`, `hitbox_full_size_for_ball_contact`
in [`tests/rocketsim_patches.rs`](../../tests/rocketsim_patches.rs).
