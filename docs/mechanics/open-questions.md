# Open questions

Only what is still open, each with the test or recording that would settle
it. "Recording" means an RLCal test run in the game
([`calibration/tests/tests.rlcal`](../../calibration/tests/tests.rlcal);
batches in [`SESSION_NEXT.md`](../../calibration/tests/SESSION_NEXT.md));
"sweep" means a RocketSim search over one input, worth doing only where
RocketSim already matches the game for that group. Settled on 2026-12-10/11
and removed from this list: the cancel lag and flip window (#44, #45), jump
presses after a wall jump (#46), the pad pickup radius (#47), the wheels'
push and the touch cadence (#50–#58), the user's real kickoffs, the
`ballland_*` / `airroll_*` re-recordings, the `spin_*` analysis (#59), and
whether the cancel lag counts ticks or time (the game only runs at 120 Hz).

## Speedflip and kickoff

| question | settles it |
|---|---|
| Do the re-searched optima and coached flips hold in game? | record `speedflip_opt_*_v2` and `speedflip_coach_*` (10 tests, SESSION_NEXT), then `rlcal_kickoff` |
| The off-centre optima on #47 physics (the pins were searched without the game's pad radius) | `speedflip --search` for the off-centre spawns, then re-run `rlcal_kickoff` on the v2 off-centre tests before recording them |
| Is a right flip faster for the user on diag_right and offcenter_left? The sim says 63 / 131 ms; on offcenter_left the user's real left flip is only 4 ticks off the optimum | `speedflip_coach_diag_right_right` and `_offcenter_left_right` in game, then 20 user attempts per spawn flipping right (`speedflip_manual_*`) |
| A human error model fitted to the user: the ±2-tick / ±5° default overstates the real loss (67–483 ms predicted, 33–75 ms measured) | the spread of each interval across the 100 `speedflip_manual_*` attempts, fed to `labs::speedflip::robust` |
| The user's go → jump timing on real kickoffs | already recorded: summarise the `jump` column of `speedflip --fit` per spawn |
| The cost per tick of a late cancel, and of the sideways stick during the lag, on patched physics | a cancel-tick sweep on the coached centre flip (RocketSim matches the `speedflip` group, dav 0.005) |
| The kickoff against a real opponent | a two-car kickoff test, after the 50/50 rules below |

## Hitbox

| question | settles it |
|---|---|
| A car resting on its roof sits at z 40.45 in game vs 40.09 predicted (`hitbox_roof_rest`) | a test that rests the car on its roof with the roof's contact points logged; or a hitbox height 0.36 uu larger, checked against the #31 hit locations |
| The side of the hitbox (`hitbox_side_rest` rolled back onto its wheels) | a side-rest test that holds the car on its side (e.g. against a wall) |

## Boost pads

| question | settles it |
|---|---|
| Big-pad height limit (only small pads were flown over) | `boostpad_height_*` over a big pad |
| The pickup cylinder at other car rotations (all recordings level, facing ±y) | a pass at 45° yaw and one rolled on its side |
| Whether a full car that empties its tank while still on a pad takes it (RocketSim does) | park on a pad with 100 boost, then boost away from inside the radius |
| The pickup tick at other frame rates (recorded at 144 fps only; the game reads the drawn position) | the `boostpad_*` group at 60 and 240 fps |

## Dodge and air control

| question | settles it |
|---|---|
| The first ticks of a flip's spin: `flip_front` gives +1.87, +3.69, +5.47 rad/s (physics.md), the `flipcancel_front_*` table 1.90, 3.72, 5.50 (flip-cancel.md, from SESSION_NEXT). Different tests and possibly different axes (pitch rate vs total); not reconciled | read both from runs 20261209-204625 and 20261210-172410 in the car's frame and state which column each table uses |
| The flip window for holds between 3 and 24 ticks (H + 150 is the fit to the two edges) | `flipwindow_hold_*` at 6, 12, 18 ticks, each at H + 150 and H + 151 |

## Surfaces and walls

| question | settles it |
|---|---|
| Goal-post corner: body contact in `half_flip` and `goalpost_*` differs | PATCHES.md "Open questions (after #43)" |
| Ramp facets, `ground_parallel_into_wall`, `wall_to_ceiling` open-loop drift | same |
| A working wall dash in game | a RocketSim search for fixed timings (the `walldash` group matches since #46) or a script using `until onground`; then one recording |
| A chain dash timed off each landing, and the community's sideways powerslide chain dash | a reactive script (`until onground`) or the user on the controller |

## Zap dash

| question | settles it |
|---|---|
| Is the stick-centred press on the front wheels a double jump in game, and does the landing give the flip back? The pop-up and the 126–130 flip window; the too-early ground jumps; identical hops in a chain | record `zapdash2_*` (17 tests, about 2 min, SESSION_NEXT) |
| The zap dash off a speedflip landing with no flip left | a test that starts in the air with `carflags jumped doublejumped` |
| Whether the game's front suspension pops the nose up as RocketSim's does | `zapdash2_opt`'s wheel rows |

## Ball and goal

| question | settles it |
|---|---|
| Ball on the goal frame and the back-wall ramp: after #59 most post bounces match exactly; crossbar, corner and rolling-ramp ticks are still 100–2000 uu/s off (`frame_bar_m80_*`, `frame_bar_p0_*`, `ramp_roll_x1100_*`) | which contact points the game averages: Bullet 2.x's manifold point handling, checked on `frame_bar_m60_2500` vs `frame_bar_x500_m60_2500` and `ramp_roll_x1100_3000` tick 116 (PATCHES.md "Still open" under #59) |

## Ball and touches

| question | settles it |
|---|---|
| The ball's bounce rhythm on a car roof (about every 12 ticks in game, 8 in RocketSim) | `dribble_roof_*` with a stationary car; compare the first bounce's restitution and the roof's contact points |
| The flick and musty, connected in game | a flick timed to a ball that is on the roof, from the bounce rhythm above |
| The player-facing numbers for hits low and high on the ball | the `spin_*` runs (20261210-174647) match since #59: tabulate their exit speed and spin |
| Which dodge timing gives the strongest power shot | a sweep in RocketSim (shot groups match), then a recording |
| Pinches and pogos (94 tests, nothing recorded) | re-run `rlcal_sim` on them first (the predictions predate #44–#59), then batch P (SESSION_NEXT, [findings/pinch-pogo.md](findings/pinch-pogo.md)) |

## Air dribble and flip reset

| question | settles it |
|---|---|
| Slow 3- and 4-wheel resets in game (all slow passes reached only 2 wheels) | a RocketSim search (it has the push since #50) for a slow approach that does reach 3 wheels, then a recording |
| Does a body hit restart the wheels' 18-tick touch wait (RocketSim assumes yes, #58) | a pass where the body touches the ball and a wheel joins within 18 ticks without the ball being thrown off; none found in RocketSim yet |
| Leaning on the ball with no throttle, RocketSim settles faster and rolls 0.09 rad/s (`autoroll_ball_lean_0` ticks 191–212) | per-wheel suspension and brake impulses on those ticks against the game's (PATCHES #57–#58 results) |
| Does holding jump while the wheels touch the ball matter | `reset_jump_on_contact` with 3+ wheels |
| A recorded air dribble (ground and wall take-off) | `airdribble_search` and the `airdribble_reset_*` tests (unmerged branch), then a recording |
| When a boosted nose carry pops the ball | variants of `dribble_air_nose` with boost feathered |
| A car on the wall with wheels on the ball; a ball beside the car | no geometry found in RocketSim where the body stays off the ball: needs a new set-up |

## 50/50

| question | settles it |
|---|---|
| Why the mirror 50/50 isn't a draw in game, and the 35–1500 uu/s three-body errors (`fifty_*`, `fifty2_*`) | first check whether car2's recorded state (`c2_*`) is a tick out of step with ours (the game's ball changes a tick before RocketSim's in several `fifty2_` tests); then swap the cars' roles to test processing order ([fifty-fifty.md](fifty-fifty.md)) |

## Landings, half flip, wavedash

| question | settles it |
|---|---|
| Speed lost per degree of misaligned landing, at higher speed, on walls | a RocketSim sweep (`landing_*` matches), then a few recordings |
| The best half-flip cancel tick per jump height (8 too early, 20 and 35 work) | a sweep of K over 10–40, then one recording |
| The wavedash's early edge between 4 and 7 ticks | a dodge-tick sweep, then the edge recorded |

## Input

| question | settles it |
|---|---|
| Whether the user's DualSense gives exact ±1 at full deflection (stalls need an exact cancel) | `gamepad_*` (a virtual pad, `calibration/gamepad.py`, with the user's controller put down) checks the game's input chain; the DualSense itself needs one recording of the user holding full deflection on each axis (a manual stall would do) |
