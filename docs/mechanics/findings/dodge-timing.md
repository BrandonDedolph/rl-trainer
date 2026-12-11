# Findings: dodge timing (flip cancel, flip window, jump after a wall jump)

Legend as in `docs/mechanics/README.md`: ✅ verified in game, 🧪 RocketSim
only, 💬 community claim. Patches: `vendor/PATCHES.md` #44, #44 amendment,
#45, #46, all merged. Folded into `physics.md`, `flip-cancel.md`,
`speedflip.md`, `wall-dash.md` and `wavedash.md` (2026-12-11); this file
stays as the dated evidence.

All ticks are 120 Hz physics ticks. D is the dodge press tick. Recordings
are RLCal `phys.csv` runs (row T = state before tick T, with tick T's input).
Runs: 20261210-172247 (speedflips), 20261210-172410 (batch 2),
20261210-173425 (batch 2 repeat), 20261209-204625 (older car suite).
Scores below are physcmp one-step rms: dv in uu/s, dav in rad/s.

## Flip cancel

- ✅ **Lag of 5 ticks.** Stick back does nothing on D and D+1..D+4: the car
  gets the full flip pitch torque. The cancel first acts on D+5.
  - `flipcancel_front_1` (stick back from D+1): pitch rate +1.87, +1.82,
    +1.78 rad/s per tick, then held at the 5.5 cap through D+4; at D+5 only
    damping (5.500 → 5.368, −0.132).
  - Same first-cancel tick (D+5) when the stick comes back on D+2
    (`flipcancel_front_2`, `diagcancel_fr_2`) or D+4 (`flipcancel_front_4`,
    `flipcancel_back_4`, `diagcancel_fl_roll`).
- ✅ **Counted from the dodge press** (the flip timer is 5/120 s before the
  first cancelled tick). In the air the press tick and flip start are the
  same tick, so these can't be told apart.
- ✅ **Not latched.** After the lag the stick is read every tick:
  `flipcancel_front_8` cancels on D+8, the tick the stick goes back.
- ✅ **Pitch only.** The roll part of a diagonal dodge keeps its full torque
  through the cancel (`diagcancel_fr_2`, `diagcancel_fr_6`), and yaw/roll air
  control stays live during the lag (`diagcancel_fr_2` releases yaw on D+2;
  the yaw rate drops on D+2).
- ✅ **Strength = 1 − |raw stick|**, not the aerial-sensitivity-scaled pitch.
  `speedflip_opt_center_left` holds stick 0.6842 back (scaled by 1.35: 0.924).
  One-step pitch/roll rate error per tick from D+5: −0.19/+0.16 rad/s with
  1 − 0.924; 0.000/0.001 with 1 − 0.6875 (the stick byte, −88/128).
- 🧪 Stock RocketSim cancelled from D itself and used the scaled pitch.
- ✅ **Dodge press tick keeps air control.** Roll held through the press adds
  the full air-roll torque on that tick (`speedflip_opt_center_left`: roll
  rate +1.217 in game vs +0.901 in the old trainer path, which dropped yaw/roll
  on the press tick; now 0.002 off).

Effect of the fix (main → after #44 and its amendment):

| Group / test | Run | Before | After |
|---|---|---|---|
| `flipcancel_front_1`, flip segment | 172410 | dav 0.279 | 0.000 |
| `speedflip` group | 172247 | dav 0.3277 | 0.0054 |
| `diagcancel` group | 172410, 173425 | dav 0.0588 | 0.0015 |
| `dodgeroll` group | 204625 | dav 0.0446 | 0.0054 |

Speedflip touch tick, RocketSim (main → now) vs game: `speedflip_user_median`
306 → 305 vs 305; `speedflip_opt_center_left` 296 → 309 vs 310;
`speedflip_opt_diag_left_left` 227 → 235 vs 236; `_diag_right_right` 227 →
236 vs 236. Landing ticks now match within 1 on all six tests. The
`speedflip_opt_offcenter_*` tests (274 vs 260) differ because of boost
pads, not the dodge: the game picks up the small pad at (0, −2816) with the
car 171 uu away while airborne; RocketSim passes 151 uu away, misses it, and
runs out of boost.

## Flip window

- ✅ **The dodge or double jump is allowed while the time since the jump
  ended, as it stood at the start of the tick, is under 1.25 s** (150 ticks;
  1.2499992 in float, so `<` vs `<=` doesn't matter).
  - After a full jump (24 ticks held): a press 174 ticks after the jump press
    dodges, 175 doesn't (`flipwindow_hold_174` / `_175`).
  - After a one-tick ceiling jump: 153 dodges, 154 doesn't
    (`flipwindow_ceiltap_153` / `_154`).
  - The double jump has the same window (`flipwindow_dj_174`).
- ✅ The timer starts on the tick the jump ends, and counts exactly like
  RocketSim's `airTimeSinceJump`: the game's `jump_idle_t` equals it every
  row. On the row before the last allowed press it reads 1.25. On the next
  row it reads 1.2583 and `has_flip` is already 0.
- 🧪 **The cause was the order of the timer update.** Stock RocketSim added
  this tick's 1/120 s before comparing, so its window was 173 / 152.
- Effect: the `flipwindow` group (runs 172410 and 173425) went from dv 30.33
  to 1.00 and end position mean 37.5 → 2.2 uu. Every flag transition now
  matches the game.

## Jump or dodge just after a wall jump

- **Verdict: a real game difference, not the physcmp harness.** physcmp's
  per-tick contact reset (#8) only seeds RocketSim's own previous-tick
  contact, and one-step mode carries it from RocketSim's state. With that
  state RocketSim still disagreed with the recordings.
- ✅ **The press is decided on the previous tick's wheel contact.** With 3+
  wheels before the tick, a press is a ground jump (if allowed). With fewer,
  it's a dodge or double jump.
  - `walldash_up_x3`, tick 208: the game had 4 wheels on the wall before the
    tick and ignored the press. RocketSim saw 0 wheels that tick and dodged,
    then re-jumped off the wall twice more. `walldash_horizontal_x3` is the
    same.
- ✅ **"Has jumped" clears only on landing** (3+ wheels this tick, fewer last
  tick). A ground jump needs it cleared.
  - `walldodge_noseup_direct`, tick 196, 4 ticks after the wall jump with all
    wheels still on the wall: the game does nothing (vx −295). Stock
    RocketSim had already cleared the flag (0.05 s pad) and jumped again
    (vx −591).
  - `chaindash_x3`: the game keeps `jumped` from tick 299 to 380 while on
    the ground. RocketSim cleared it at 305, and at 363 after the patch.
- ✅ The landing reset uses this tick's contact: `flipwindow_hold_175` lands
  at 384 in both.
- Effect on run 172410: `walldash` dv 50.96 → 0.011 (end position mean 521 →
  0.6 uu); `walldodge` 4.79 → 0.235; whole run 28.82 → 25.43.

## Regression tests

- `tests/rocketsim_patches.rs`: `flip_cancel_waits_five_ticks`,
  `flip_window_edge`, `no_jump_or_dodge_just_after_wall_jump`.
- `src/input/mod.rs`: `flip_cancel_reads_unscaled_stick`,
  `rocketsim_reaches_rl_dodge` (speedflip press case).

## Open

- The speedflip lab's pinned ideals (`src/labs/speedflip/ideal.rs`) were
  searched without the cancel lag. Their times to ball are re-pinned, but
  they need a new search. The centre ideal now lands with its wheels spread
  over 27 ticks (the game shows the same), so it's exempt from the
  regression test's score gate until then.
- Small-pad pickup radius while airborne (offcenter speedflips), as above.
  Settled 2026-12-10 by #47 (radius 175.6, tested halfway through the tick;
  `findings/boost-pads.md`): the off-centre tests touch on 260 in RocketSim
  as in game. The speedflip pins were re-searched after #44–#46
  (`findings/speedflip-optimum.md`), the off-centre ones before #47.
