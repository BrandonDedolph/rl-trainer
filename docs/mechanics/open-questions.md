# Open questions

Everything in these pages that isn't verified in the real game yet, and
what would settle it. "Recording" means an RLCal test run in the game
([`calibration/tests/tests.rlcal`](../../calibration/tests/tests.rlcal));
"sweep" means a RocketSim search over one input, worth doing only where
RocketSim already matches the game for that group.

## RocketSim patches waiting to merge

| question | status | settles it |
|---|---|---|
| Flip cancel lag (#44), flip window (#45), jump press after a wall jump (#46) | game behaviour ✅; the patches and their regression tests are on an unmerged branch | merge, then re-run `physcmp` on the suite |
| Speedflip optima and coached flips | provisional: searched before #44 | `speedflip --search` on patched physics, then record the new `speedflip_opt_*` in game |

## Speedflip

| question | settles it |
|---|---|
| The user's real kickoffs (go → jump, boost and throttle through the countdown, spread per spawn) | `speedflip_manual_*`, the user on the controller ([`SPEEDFLIP_CAPTURE.md`](../../calibration/tests/SPEEDFLIP_CAPTURE.md)) |
| The user's own error spread (the robustness model assumes ±2 ticks, ±5°) | the same capture: the spread of each interval across 20 attempts |
| Whether the cancel lag is 5 ticks at other frame rates | the game runs physics at 120 Hz only; a recording at a different frame cap would confirm it's per tick |
| How much a late or early cancel costs per tick on patched physics | a cancel sweep on patched physics |

## Hitbox

| question | settles it |
|---|---|
| A car resting on its roof sits at z 40.45 in game vs 40.09 predicted (`hitbox_roof_rest`) | a test that rests the car on its roof with the roof's contact points logged; or a hitbox height 0.36 uu larger, checked against the #31 hit locations |
| The side of the hitbox (`hitbox_side_rest` rolled back onto its wheels) | a side-rest test that holds the car on its side (e.g. against a wall) |

## Boost pads

| question | settles it |
|---|---|
| Big-pad height limit (only small pads were flown over); the pickup cylinder at other car rotations (all recordings level, facing ±y) | `boostpad_height_*` over a big pad; a pass at 45° yaw and one rolled on its side ([findings/boost-pads.md](findings/boost-pads.md)) |
| Whether a full car that empties its tank while still on a pad takes it | park on a pad with 100 boost, then boost away from inside the radius |
| The pickup tick at other frame rates (recorded at 144 fps only) | the `boostpad_*` group at 60 and 240 fps |

## Surfaces

| question | settles it |
|---|---|
| Goal-post corner: body contact in `half_flip` and `goalpost_*` differs | PATCHES.md "Open questions (after #43)" |
| Ramp facets, `ground_parallel_into_wall`, `wall_to_ceiling` open-loop drift | same |
| A working wall dash in game | a fixed-timing wall dash found by a RocketSim search (wall groups match after #46), then one recording |
| A chain dash timed off each landing | a reactive script, or the user on the controller |

## Ball and goal

| question | settles it |
|---|---|
| Ball on the goal frame and the back-wall ramp: after PATCHES #59 most post bounces match exactly; crossbar, corner and rolling-ramp ticks still 100–2000 uu/s off (`frame_bar_m80_*`, `frame_bar_p0_*`, `ramp_roll_x1100_*`) | which contact points the game averages: Bullet 2.x's manifold point handling (PATCHES.md "Still open" under #59) |

## Ball and touches

| question | settles it |
|---|---|
| The ball's bounce rhythm on a car roof (about every 12 ticks in game, 8 in RocketSim) | `dribble_roof_*` with a stationary car; compare the first bounce's restitution and the roof's contact points |
| The flick and musty, connected in game | a flick timed to a ball that is on the roof, from the bounce rhythm above |
| Off-centre hits low and high on the ball, and the spinning ball's bounce (`spin_*`) | already recorded (run 20261210-174647): analyse with `physcmp` |
| Which dodge timing gives the strongest power shot | a sweep in RocketSim (shot groups match), then a recording |

## Air dribble and flip reset

| question | settles it |
|---|---|
| ~~The wheels' push on the ball~~ settled: 1.667 uu/s per wheel per tick along its contact normal, in RocketSim since PATCHES #50 | ✅ [physics.md](physics.md#wheels-on-the-ball) |
| Slow 3- and 4-wheel resets in game (all reached only 2 wheels) | a RocketSim search (it has the push now, #50) for a slow approach that does reach 3 wheels, then a recording |
| Does a body hit restart the wheels' 18-tick touch wait (PATCHES #58) | a pass where the body touches the ball and a wheel joins within 18 ticks without the ball being thrown off; none found in RocketSim yet |
| Leaning on the ball with no throttle, RocketSim settles faster and rolls 0.09 rad/s (`autoroll_ball_lean_0` ticks 191–212) | per-wheel suspension and brake impulses on those ticks against the game's; PATCHES #57–#58 results |
| Does holding jump while the wheels touch the ball matter | `reset_jump_on_contact` with 3+ wheels |
| A recorded air dribble (ground and wall take-off) | `airdribble_search` (unmerged branch) then a recording |
| When a boosted nose carry pops the ball | variants of `dribble_air_nose` with boost feathered |

## 50/50

| question | settles it |
|---|---|
| Why the mirror 50/50 isn't a draw in game | record the bot car's state per tick (`car2` columns in `phys.csv`), then `physcmp` each car; then test whether the cars' processing order matters (swap the cars' roles) |
| Three-body contact errors of 35–1470 uu/s | the same |

## Landings and half flip

| question | settles it |
|---|---|
| Speed lost per degree of misaligned landing, at higher speed, on walls | a RocketSim sweep (`landing_*` matches), then a few recordings |
| The best half-flip cancel tick per jump height (8 too early, 20 and 35 work) | a sweep of K over 10–40, then one recording |
| The wavedash's early edge between 4 and 7 ticks | a dodge-tick sweep, then the edge recorded |

## Input

| question | settles it |
|---|---|
| Whether the user's DualSense gives exact ±1 at full deflection (stalls need an exact cancel) | `gamepad_*`, the user on the controller |
| Re-record `airroll_*`, `ballland_roof`, `ballland_nose` with clean jump flags | any later batch (SESSION_NEXT) |
