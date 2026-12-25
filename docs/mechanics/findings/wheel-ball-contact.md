# Wheel–ball contact

What the real game does when a car's wheels touch the ball, from the
2026-12-10 recordings. Legend as in `docs/mechanics/README.md`: ✅ verified
in game, 🧪 RocketSim only, 💬 community claim. RocketSim patches:
`vendor/PATCHES.md` #50–#56.

Recordings: run 20261210-174512 (batch 5: `reset_*`, `push_*`, `resetwin_*`
in `calibration/tests/tests.rlcal`), 20261210-174502 (`reset_4w_1000`, the
`wball_*` check), 20261210-172247 (`ballhit_wheels_on_ball`, `_throttle`).
phys.csv columns `wball_n`, `wball_mask`, `wworld_mask` give which wheels'
rays hit the ball or the world.

## When a wheel is on the ball ✅

A wheel is on the ball when its suspension ray, cast from the state at the
start of the tick, hits the ball. The ray is RocketSim's: Bullet rest length
(config rest − 12 uu) plus the wheel radius (#7). With exact ray–sphere
hits this gives the recorded wheel mask on every tick of all three runs.

A hit within 17.08 uu of the hardpoint doesn't count, on the ball or the world
(`raymin_*`, 2026-12-24; Octane; PATCHES #62). In a hard touch the ball can get
that deep: the wheel then lets go for a tick, with no push and no suspension
force.

## The push ✅

- Every wheel on the ball gives the ball a fixed impulse each tick:
  **1.667 uu/s** on the ball (1 BT on 30 kg) along the hit normal, through
  the ball's centre. Fit: 1.00103 BT over 681 ticks, residual rms
  0.007 uu/s, max 0.016.
- It doesn't depend on suspension compression, relative speed (passes from
  100 to 2000 uu/s give the same push), throttle or which wheel.
- It adds no spin. Ball dw rms is 0.00076 with an off-centre impulse and
  0.00002 with a central one.
- The car gets no reaction from it. Its suspension force is the normal one.
  Adding the reaction makes both errors worse: ball 0.10 → 0.11, car
  1.29 → 1.34 uu/s.
- Suspension damping uses the car's **absolute** velocity, not its velocity
  relative to the ball. With relative damping the car error was 7.11 uu/s
  instead of 1.29. `reset_falling_4w` (car and ball falling at 700) resets
  in game and `reset_rising_4w` (both rising at 700) doesn't, which only
  absolute damping gives.

## Friction and engine on the ball ✅

- Brake and side friction act as if the ball were a static surface. The
  ball's velocity is ignored and the ball gets no friction impulse. Against
  a static body the car error is 0.66 uu/s; solved against the moving ball
  (stock RocketSim) it is 1.29; with no friction, 1.34.
- A wheel on the ball is never "sticky". With throttle, the engine force
  takes the non-sticky scale of the contact normal's z: 0.924 upright
  (curve 0.93) and 0.10 upside down (curve 0.1).
- Wheels on the ball don't start the auto-roll (`push_pass_throttle`
  angular error 0.047 → 0.006 rad/s).
- There's no air throttle while any wheel touched last tick, whether ball
  or world. This held on the car suite too: 12 tests better, none worse.

## Wheel contact as a touch ✅

- Wheel contact fires `Ball_TA.OnCarTouch` (HitType 3) and never
  `Car_TA.OnHitBall`.
- There's no extra hit impulse. The first wheel tick's ball dv is the plain
  push.
- It doesn't use up the extra impulse's 2-tick cadence. A body hit right
  after wheel contact still gets the impulse on its first tick
  (`push_drop_wheels_200` hit on tick 33, `_400` on tick 24, in game and
  patched).
- RocketSim (#55) records every wheel tick as a touch in `ballHitInfo`. The
  game re-fires OnCarTouch only on some later ticks: after 25–33 ticks with
  a new wheel joining, but not after 10. That isn't modelled (open).
  Update: settled by the 2026-12-10b `touchcad_*` runs, a new wheel 18+
  ticks after the last touch (`session-2026-12-10b.md`, PATCHES #58).

## Flip resets: what stalls and what resets ✅

The push lifts the ball off slow passes before the second pair of wheels
arrives, so long slow passes stall at 2 wheels. Stock RocketSim (no push)
reset on all of them. Scripted tick numbers:

| test | game | stock RocketSim | patched |
|---|---|---|---|
| `reset_3w_1t`, `reset_3w_1t_y` | reset 24 | reset 24 | reset 24 |
| `reset_3w_long_x` | reset 59 | reset 55 | reset 59 |
| `reset_4w_1000`, `reset_falling_4w` | reset 31 | reset 31 | reset 31 |
| `reset_4w_fast`, `reset_4w_1t` | reset 23 | reset 23 | reset 23 |
| `reset_4w_long`, `reset_dj_4w`, `reset_jump_on_contact` | none, 2 wheels at most | reset 71 | none |
| `reset_3w_long` | none, 2 wheels at most | reset 66 | none |
| `reset_upright_4w` | none, 2 wheels at most | reset 31 | none |
| `reset_1w`, `reset_2w_*`, `reset_rising_4w` | none | none | none |

3 wheels on the ball reset the flip: `reset_3w_*` reset without ever having
4 wheels on the ball. ✅ The "you need all 4 wheels" claim 💬 is wrong.

## Accuracy after #50–#56 🧪

One-step error (main → patched, uu/s rms):

| tests | ball | car |
|---|---|---|
| batch 5 | 1.329 → 0.010 | — |
| `push_pass_upright` | — | 4.08 → 0.29 |
| `reset_upright_4w` | — | 2.67 → 0.19 |
| `ballhit_wheels_on_ball_throttle` | 3.96 → 0.07 | 3.02 → 0.29 |

No test in any suite got worse one step. Full tables are in
`vendor/PATCHES.md`.

Open: when OnCarTouch re-fires during long contact, and auto-roll with
wheels on the ball and the world at the same time (not recorded).
Update: both recorded and settled on 2026-12-10b (#58: the 18-tick rule;
#57: the auto-roll and sticky normal from the world wheels only;
`session-2026-12-10b.md`).
