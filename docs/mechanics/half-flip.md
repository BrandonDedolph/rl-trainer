# Half flip

Turning around fast: while reversing, jump, back-dodge (which pushes you
the way you're moving), cancel the flip at the top and air roll so the car
lands upright facing the other way, then drive off.

## How it works physically

- A back dodge while reversing counts as a dodge **along** your motion, so
  its kick is the plain 500 uu/s, not the 2.5× back-dodge bonus. ✅
  `halfflip_cancel_8`: −500.6 at −676 uu/s ([physics.md, The kick](physics.md#the-kick)).
- From almost standing (below about 100 uu/s) it counts as a back dodge:
  −564 at −81 uu/s. ✅ `halfflip_from_rest_20`.
- The cancel stops the flip torque partway through the backflip (the spin
  it already has keeps decaying for a while, [flip-cancel.md](flip-cancel.md#what-the-recordings-show));
  air roll then turns the car from its roof back onto its wheels. The roll axis is free during a
  dodge (air control yaw and roll stay on, [physics.md](physics.md#the-spin)). ✅
- Landing upright, the car keeps its speed; then full throttle forward
  plus boost picks up from there.

## What the recordings show

Script: reverse 60 ticks, jump held 12 ticks, wait 6, back dodge (stick
fully back) and keep the stick back; at K ticks after the dodge push the
stick fully forward (the cancel); 20 ticks later add air roll right, with
throttle forward, for 60 ticks; then throttle and boost (run
20261210-172410):

| cancel K | landing (ticks after the dodge) | speed at landing | 60 ticks later |
|---|---|---|---|
| 8 | **no landing**: the car ends on its tail, nose 68–86° up | — | — |
| 20 | 141 | 1320 | 1790 |
| 35 | 126 | 1238 | 1713 |
| 20, from rest | | 857 | 1350 |
| 20, reversing fast (1317) | | 1884 | 2300 |
| 20, diagonal (yaw 0.4) | **no landing** in the recording | | |

✅ `halfflip_cancel_8/_20/_35`, `halfflip_from_rest_20`,
`halfflip_fast_reverse_20`, `halfflip_diag_20`. RocketSim matches this group
one step (dv < 0.5; SESSION_NEXT).

Readings:
- With the 5-tick cancel lag, a cancel "as early as possible" (8) lets
  through too little rotation for the roll to finish: the car never comes
  down on its wheels. Cancelling at 20–35 ticks works. ✅ for this script;
  the best K for other jump heights is 🧪.
- The later cancel (35) landed sooner (126 vs 141) but 82 uu/s slower.

## Inputs and timing

| step | this script | notes |
|---|---|---|
| Jump | 12 ticks held | the dodge must come ≥ 7 ticks after the press ✅ |
| Back dodge | 18 ticks after the jump | stick fully back (toward your motion) |
| Stick back until the cancel | (no effect during a dodge: pitch air control is locked) | |
| Cancel | stick forward 20–35 ticks after the dodge | 8 is too early ✅; anything before D+5 does nothing ✅ |
| Air roll | 20 ticks after the cancel, with the stick still forward, either direction | `halfflip_cancel_20_rollleft` rolls left |

💬 Guides say to cancel "right away" and roll at the top. The game data says
"right away" is too early for a 12-tick jump.

## Common mistakes

| Mistake | Cost |
|---|---|
| Cancel too early | the car stays nose up and lands on its back wheels or tail ✅ (K = 8) |
| Diagonal stick on the dodge | adds a sideways kick and a roll; the scripted one never landed ✅ |
| Half flip from a standstill | it's a real back dodge (−564), but the car leaves at only 857 ✅ |

## Verified vs open

- ✅ The kick (500 while reversing), the three cancel timings above, and the
  speeds at landing.
- Open: the fastest K for each jump height, and how far the car travels
  before landing. A sweep of K over 10–40 in RocketSim (which now matches
  this group) would settle it, then one recording to confirm.

## Tests

`half_flip`, `halfflip_*` in [`tests.rlcal`](../../calibration/tests/tests.rlcal).
`half_flip` also crosses a goal-post corner, which is still an open RocketSim
mismatch ([PATCHES.md](../../vendor/PATCHES.md#open-questions-after-43)).
