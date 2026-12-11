# Wall dash

Climbing or crossing a wall fast with repeated small jumps and dodges
back into the wall, each landing giving the jump back. It is a
[wavedash](wavedash.md) on a wall, or in the community's words "a
variation of the chaindash that takes place … on the wall" 💬
([Dignitas, wavedashing overview](https://dignitas.gg/articles/wavedashing-in-rocket-league-a-comprehensive-overview);
see [zap-chain-dash.md](zap-chain-dash.md#chain-dash)). **No scripted wall
dash has worked in the real game yet**: the tests named `walldash_*` are
attempts that failed (below), not wall dashes. This page has the pieces that
were measured and why the scripts failed.

## The pieces, measured

Car on the side wall (x 4079, the wall at 4096), wheels on the wall (run
20261210-172410):

| what | result | test |
|---|---|---|
| Wall jump (press with 4 wheels on the wall) | +295.7 uu/s **away from the wall**, along the car's up ✅ | `walljump_tap_noseup`, `walljump_tap_horizontal` |
| Wheels after the jump press | stay on the wall 6 more ticks (as on the floor) ✅ | `walldash_up_x3` rows 22–27 |
| A second press in those 6 ticks | ignored: no dodge, no jump, flip kept ✅ | `walldash_up_x3` tick 27, `walldodge_noseup_direct` (patch #46) |
| Forward dodge 12 ticks after the jump, nose up | +500 uu/s **into the wall** ✅ | `walldodge_noseup_fwd` |
| Back dodge, nose up | −713 away from the wall | `walldodge_noseup_back` |
| Left dodge, nose up | 601 sideways along the wall | `walldodge_noseup_left` |
| Driving along the wall: forward / back / left dodge | +500 along / −905 / +709 into the wall | `walldodge_horiz_*` |
| Wall at rest, no input | the car stays on 4 wheels (sticky force 1.5 g into a wall with throttle or speed, 0.5 g without) ✅ | `wallstick_nothrottle` |

Why the dodge kick lands where it does on a wall comes from RocketSim's
dodge rule (the kick is in the plane of the car's heading) 🧪; the numbers
above are ✅.

## Why the scripts failed

1. `walldash_up_x3` and `walldash_up_quick_x3` pressed the dodge 4 and 2
   ticks after the wall jump. The wheels were still on the wall, so the
   game ignored it. The next press, ~40 ticks later in the air, was a
   double jump (−291 away from the wall). ✅
2. `walldodge_noseup_fwd` dodged into the wall 12 ticks after the jump: two
   wheels touched the wall for about 12 ticks (rows 32–44), but never
   three, so the car never "landed" and never got its jump back; the
   flip's rotation peeled it off. ✅

## Inputs and timing (what the rules imply)

| step | window | status |
|---|---|---|
| Wall jump | a tap (3-tick push) keeps the car closest to the wall | 🧪 |
| Dodge into the wall | **at least 7 ticks after the jump press** | ✅ #46 |
| Dodge timing vs re-contact | like a wavedash: 0–4 ticks before 3 wheels are back on the wall | 🧪 by analogy with [wavedash](wavedash.md) |
| Next wall jump | only once 3+ wheels are back on the wall | ✅ landing rule |

💬 Community guides describe it as jumping off the wall and dodging back
into it as the wheels touch again (Dignitas, above; no source gives
timings). The data above says the dodge must still come 7 ticks or more
after the wall jump: a press while the wheels are still on the wall is
ignored ✅.

## Verified vs open

- ✅ The wall jump, the ignored early press, the dodge kicks on a wall.
- Open: a working wall dash in game. It needs a script that dodges a few
  ticks before re-contact. RLCal segments can now end on a condition
  (`until onground`), or a RocketSim search (the `walldash` group matches
  one step to 0.011 uu/s since #46) can find fixed timings; then one
  recording. Or the user on the controller.

## Tests

`walljump_*`, `walldodge_*`, `walldash_*`, `wallstick_*`, `wallslide_*` in
[`tests.rlcal`](../../calibration/tests/tests.rlcal); regression
`no_jump_or_dodge_just_after_wall_jump` in
[`tests/rocketsim_patches.rs`](../../tests/rocketsim_patches.rs). Evidence
log: [findings/dodge-timing.md](findings/dodge-timing.md#jump-or-dodge-just-after-a-wall-jump).
