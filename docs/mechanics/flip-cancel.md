# Flip cancel and diagonal cancel

Stopping a dodge from rotating the car by pulling the stick against it.
It is the core of the speedflip and the half flip (not of the zap dash: there
the floor stops the flip; see [zap-chain-dash.md](zap-chain-dash.md)). The kick
of the dodge is kept; only the spin is stopped.

## How it works physically

- A dodge spins the car for 0.65 s with a fixed torque (pitch 224 for
  front/back, roll 260 for sideways) up to the 5.5 rad/s cap
  ([physics.md, The spin](physics.md#the-spin)).
- Stick against the flip's pitch scales the pitch torque down to
  1 − |raw stick|: full stick back on a front flip removes it entirely.
- **The game ignores the stick for the first 5 ticks of the dodge.** The
  press tick D and D+1…D+4 always get full flip torque. ✅
- Only pitch is cancelled. The roll part of a diagonal dodge keeps its full
  torque, so a diagonal cancel always leaves the car rolling. ✅
- The cancel is not a one-time latch: it reads the stick on every tick
  from D+5 on, so you can cancel late, or let go and the flip resumes. ✅

Evidence: `flipcancel_front_1/_2/_4/_8`, `flipcancel_back_4`,
`diagcancel_fr_2/_6`, `diagcancel_fl_roll`, `speedflip_opt_center_left`
(runs 20261210-172410, -173425); in RocketSim since
[PATCHES #44](../../vendor/PATCHES.md#44-flip-cancel-none-for-the-dodges-first-5-ticks-by-the-unscaled-stick)
(see [physics.md, Flip cancel](physics.md#flip-cancel)). Evidence log:
[findings/dodge-timing.md](findings/dodge-timing.md#flip-cancel).

## What the recordings show

Spin rate (rad/s) on the rows after a front dodge pressed on row D
(run 20261210-172410). Row D+k is the state after tick D+k−1:

| row | D+1 | D+2 | D+3 | D+4 | D+5 | D+6 | D+7 | D+9 | D+11 |
|---|---|---|---|---|---|---|---|---|---|
| `flipcancel_front_1` (stick back from D+1) | 1.90 | 3.72 | 5.50 | 5.50 | 5.50 | **5.37** | 5.24 | 4.99 | 4.76 |
| `flipcancel_front_8` (stick back from D+8) | 1.90 | 3.72 | 5.50 | 5.50 | 5.50 | 5.50 | 5.50 | **5.37** | 5.11 |

The two are identical until each one's cancel acts. The cancel stops the
flip torque; it doesn't stop the spin the car already has. The car is at
the 5.5 rad/s cap after 3 ticks, and after a cancel that spin decays only
about 2.5 % per tick. ✅ The earliest possible full cancel of a front flip
still leaves the car pointing nose straight down 56 ticks (0.47 s) after the
press, and past vertical after that (`flipcancel_front_1`: forward-axis z
−0.35 at D+8, −0.79 at D+24, −1.00 at D+56). An uncancelled flip
(`flipcancel_front_80`) makes a full turn in 80 ticks. ✅ So a flip cancel
alone can't keep the car level. 🧪 What brings it back is pitch air control
once the pitch lock ends (0.95 s after the press), or the ground.

## Inputs and timing

| | ticks after D | ms | evidence |
|---|---|---|---|
| Stick input that does anything | from D+5 | from 42 ms | ✅ |
| Stick back on D itself | changes the dodge's direction (reads the stick on the press tick) | 0 | ✅ [physics.md](physics.md#when-a-press-is-a-dodge-and-which-way) |
| Stick back D+1…D+4 | ignored | 8–33 ms | ✅ |
| Cancel lasts | until you release, up to the end of the flip (0.65 s) | | ✅ `flipcancel_front_80` vs `_16`, `_32` |

Forgiving vs optimal: for the pitch, a stick back anywhere from D+1 to D+5
gives the same cancel, acting on D+5. ✅ That makes the cancel far more
forgiving than stock RocketSim suggested. Two things still depend on the
exact tick:

- **Not on D.** The press tick's stick is the dodge direction; stick back
  there makes a back dodge. ✅
- **The sideways part of the stick** acts as yaw air control during the
  lag, so in a diagonal dodge (speedflip) *when* you pull back still moves
  the result slightly. 🧪 For the coached speedflips, pulling back on
  D+1…D+3 costs about 1 ms or less; some "fastest" flips are tuned to D+1
  and lose 28 ms or fail one tick later
  ([findings/speedflip-optimum.md](findings/speedflip-optimum.md#what-the-cancel-lag-changes)).

So aim at about D+3: an early or late slip of 2 ticks stays inside D+1…D+5.
Every tick past D+5 lets the flip pitch on for one more tick. The user
cancels 8 ticks after D (p10–p90 6–10) in free play and 8–9 ticks on real
kickoffs, 3–4 ticks later than needed ([speedflip.md](speedflip.md)).

## Common mistakes

| Mistake | Effect |
|---|---|
| Stick back on the press tick | a back or diagonal-back dodge instead ✅ |
| Releasing the cancel too early | the flip torque resumes for the rest of the 0.65 s ✅ (not latched) |
| Partial stick back (e.g. 0.68) | cancels only 68 %; the raw value counts, not your sensitivity-boosted one ✅ |
| Expecting the cancel to stop the roll of a diagonal | it can't; use air roll ✅ |

## Verified vs open

- ✅ The lag, the pitch-only rule, the per-tick (not latched) reading and
  the raw-stick strength.
- 🧪 The cost per tick of a late cancel on a speedflip, and how the
  sideways stick during the lag matters (RocketSim sweeps only).
- Not open: whether the lag counts ticks or time. The game's physics only
  runs at 120 Hz, and the lag is 5/120 s on the flip timer, so the two are
  the same thing.

## Tests

`flipcancel_front_1/2/4/8/16/32/80`, `flipcancel_front_half`,
`flipcancel_back_4`, `flipcancel_side_pitch`, `diagcancel_fr_2/6/12`,
`diagcancel_fl_roll` in [`tests.rlcal`](../../calibration/tests/tests.rlcal);
regression tests `flip_cancel_waits_five_ticks`
([`tests/rocketsim_patches.rs`](../../tests/rocketsim_patches.rs)),
`flip_cancel_reads_unscaled_stick` (`src/input/mod.rs`).
