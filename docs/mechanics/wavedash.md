# Wavedash

A dodge pressed just before the wheels land. The dodge's horizontal kick
(500 uu/s forward) is kept because the car lands on its wheels before the
flip can rotate it, and landing gives you your jump back at once.

## How it works physically

- A dodge's kick is horizontal and instant; its rotation takes ticks to
  build (1.9, 3.7, 5.5 rad/s) ([physics.md, The spin](physics.md#the-spin)). ✅
- The press is a dodge as long as fewer than 3 wheels touched on the tick
  **before** it ([physics.md](physics.md#wheel-contact-and-on-the-ground)). ✅
  So you can press on the tick the first wheels touch.
- Landing (3+ wheels after fewer) clears "has jumped": you can jump again
  straight away. ✅ (patch #46's rule, `chaindash_x3`)
- The kick is capped by the 2300 uu/s top speed, like any dodge. ✅

## What the recordings show

Car at 1078 uu/s forward, a 2-tick jump with the nose tilted up for 8
ticks, then the forward dodge (run 20261210-172410). Horizontal speed:

| test | press, relative to the 3rd–4th wheel landing | before | +1 tick | +10 | +40 |
|---|---|---|---|---|---|
| `wavedash_fwd_early` | 7 ticks before (first wheels at +7) | 1075 | 1575 | 1578 | **1342** |
| `wavedash_fwd_mid` | 4 ticks before | 1078 | 1578 | 1580 | **1580** |
| `wavedash_fwd_late` | on the first tick 2 wheels show | 1080 | 1580 | 1580 | **1580** |
| `wavedash_side_right` | 4 ticks before | 1078 | 1289 | 1196 | 1027 |
| `wavedash_from_rest` | 4 ticks before | 54 | 554 | 614 | 828 (throttle) |
| `wavedash_off_wall` | on a wall, 2 wheels down | 1010 | 1486 | 1458 | 1446 |

✅ all from the same run; RocketSim matches the group (SESSION_NEXT).

Readings:
- A forward wavedash gains a clean **+500 uu/s** if pressed 0–4 ticks
  before the landing. ✅
- 7 ticks early, the flip has rotated the car enough that it lands nose
  down and loses 240 uu/s within 40 ticks. ✅
- A side wavedash gains 211 at first (sideways kick at 1078 uu/s is
  500 × (1 + 0.9 × 0.47) = 711, but it is mostly sideways) and the car then
  scrubs sideways speed: 1027 after 40 ticks, slower than before. ✅ Its
  use is changing direction, not speed.
- `wavedash_off_wall` is the one test in the suite that isn't repeatable:
  up to 6.6 uu between recordings (SESSION_NEXT determinism check). ✅

## Inputs and timing

| step | window | ms | evidence |
|---|---|---|---|
| Hop | any jump; tilt the nose up a little so the back wheels land first | | 💬 common technique; the scripts tilt 8 ticks |
| Dodge press, optimal | 0–4 ticks before the wheels land | 0–33 ms | ✅ |
| Dodge press, latest | the tick the first wheels touch, while the tick before had < 3 | | ✅ `wavedash_fwd_late` |
| Too early | 7 ticks before landing costs 240 uu/s over 40 ticks | 58 ms | ✅ |
| Stick | forward (or diagonal); full stick isn't needed past the dodge deadzone | | ✅ |

## Common mistakes

| Mistake | Cost |
|---|---|
| Dodging too early | the car lands rotated: −240 uu/s over 40 ticks at 7 ticks early ✅ |
| Pressing after 3 wheels have landed | it's a ground jump instead of a dodge ✅ (3+ wheels last tick) |
| Landing with the nose down | see [landing-recovery.md](landing-recovery.md) |

## Verified vs open

- ✅ The forward window (0–4 ticks before landing is lossless, 7 is not),
  the late limit, the gain, and the side wavedash's loss.
- Open: the exact edge between 4 and 7 ticks early, and how the tilt of the
  hop moves it. A sweep of the dodge tick in RocketSim (this group matches)
  answers it.

## Tests

`wavedash_*` in [`tests.rlcal`](../../calibration/tests/tests.rlcal).
