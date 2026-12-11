# Stall

Hovering in the air for half a second: air roll one way and push the
stick sideways the other way so they cancel, then press jump. The game
treats it as a dodge with no direction. You get no kick and no spin, but
you get the dodge's slowed fall.

## How it works physically

- Dodge direction = normalize(forward, right + roll). With roll −1 and
  yaw +1 (or the mirror) the sum is exactly zero: a dodge with no
  direction. ✅ ([physics.md](physics.md#when-a-press-is-a-dodge-and-which-way))
- It still counts as your dodge: the flip is used (`dodging` 1,
  `double_jumped` 1), and a later press does nothing. ✅ `stall_then_jump`
- From 18 ticks after the press until 78 ticks (0.65 s) after it, the
  vertical speed is multiplied by 0.65 every tick while falling. A falling
  car settles at −15.5 uu/s. ✅ ([physics.md, The slowed fall](physics.md#the-slowed-fall))

## What the recordings show

`stall_roll_left_yaw_right` (run 20261210-173802): car at z 1200 falling at
−300 uu/s, roll −1 and yaw +1 for 30 ticks, then the press:

| tick (0 = the press) | vertical speed before → after |
|---|---|
| 0 | −467.7 → −473.1 (gravity only: no impulse) |
| 18 (first damped tick) | −565.1 → −372.7 |
| 19, 20, 21 | → −247.7, −166.4, −113.6 |
| 40 to 78 | −15.5, steady (−15.47 by 76) |
| 79 on | free fall again (−5.42 per tick) |

✅ Same in `stall_roll_right_yaw_left` (mirror), `stall_moving` (keeps its
1000 uu/s sideways throughout), `stall_after_jump` (after a ground jump).

`stall_partial` (yaw 0.6 with roll −1): **not** a stall. The sum is −0.4,
which normalizes to a full-strength sideways dodge: 500 uu/s. ✅

## Inputs and timing

| | requirement | evidence |
|---|---|---|
| Stick and roll | opposite and **exactly** equal on the raw bytes | ✅ `stall_partial` |
| On a controller | full deflection both ways (stick fully sideways, air roll button = 1) is the only reliable exact cancel | 🧪 from the rule; 0.05 deadzone rescales full deflection to exactly 1 ✅ |
| Forward/back on the stick | must also be zero, or it's a forward/back dodge | 🧪 (the dodge rule) |
| Press | any time you still have your flip (or after never jumping) | ✅ |
| Hover | starts 18 ticks (150 ms) after the press, lasts until 78 ticks (650 ms) | ✅ |

The useful hover is about 60 ticks (0.5 s), during which you drop about
8 uu. 🧪 (60 × 15.5 / 120)

## Common mistakes

| Mistake | Cost |
|---|---|
| Stick not fully sideways | a full sideways dodge instead (`stall_partial`) ✅ |
| Stick slightly up or down | a forward or back dodge 🧪 |
| Expecting a hover straight away | nothing changes for the first 18 ticks ✅ |
| Stalling when you need the flip later | the flip is gone ✅ |

## Verified vs open

- ✅ All the numbers above.
- Open: whether the user's DualSense gives an exact ±1 at full deflection on
  every axis (the input model says yes with deadzone 0.05; not recorded with
  the user's own pad).

## Tests

`stall_*` in [`tests.rlcal`](../../calibration/tests/tests.rlcal) (use run
20261210-173802, not -172410, whose flags were stale), `dodgeroll_stall`.
