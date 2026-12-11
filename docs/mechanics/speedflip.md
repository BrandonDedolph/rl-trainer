# Speedflip

The fastest way to the ball on a kickoff: a jump, a diagonal dodge that is
stopped from rotating forward (cancelled), and air roll so the car lands
flat and keeps all the speed, with boost held the whole time.

Deeper detail on the lab, the metrics and the user's recorded flips:
[`docs/SPEEDFLIP.md`](../SPEEDFLIP.md). This page is the mechanic and what
the real game says about it.

## How it works physically

| What you do | The rule it uses ([physics.md](physics.md)) |
|---|---|
| Boost and throttle from go | ground boost +8.26 uu/s per tick, air boost +8.82 ([Boost](physics.md#boost)) |
| A short first jump | gets the wheels off; the earliest dodge is 7 ticks after the press ([On the ground](physics.md#wheel-contact-and-on-the-ground)) |
| A diagonal dodge forward | a forward kick of 500 × cos θ and a sideways kick of 500 × sin θ × (1 + 0.9 s), where s is speed / 2300 ([Dodge](physics.md#the-kick)) |
| Stick back (the cancel) | stops the dodge's pitch rotation from 5 ticks after the press; the roll part is never cancelled ([Flip cancel](physics.md#flip-cancel)) |
| Air roll toward the dodge | adds to the dodge's direction on the press tick, then fights the uncancelled roll so the car comes down on its wheels ([Air control](physics.md#air-control-and-air-roll)) |
| Landing flat | the dodge's kick is horizontal and kept on landing; a nose-first or sideways landing loses it to friction ([landing-recovery.md](landing-recovery.md)) |

The cancel only removes the pitch part of the diagonal dodge's torque; the
roll part keeps acting for the full 0.65 s, which is why air roll is needed
to land on the wheels. ✅ (`diagcancel_fr_2`, `_6`; [flip-cancel.md](flip-cancel.md))

## The direction rule players get wrong

The dodge direction is the stick **plus the air-roll button**: forward =
stick up, right = stick right + roll. ✅ (`dodgerollsens_*`; [physics.md](physics.md#when-a-press-is-a-dodge-and-which-way))

So the user's style, stick up and about 17° right with air roll left held,
is a dodge about 37° **left**: atan2(sin 17° − 1, cos 17°) ≈ −38°; the
measured median is 36.5° left. A player who thinks "my stick points right"
is dodging left.

## Inputs and timing

All ticks at 120 Hz; ms = ticks × 8.33. D = the dodge press tick.

| Step | User's median (p10–p90) | Window the game allows | Notes |
|---|---|---|---|
| Go → first jump | not measured (free play) | — | the lab searches it; SpeedFlipTrainer's green 55–69 ticks 💬 |
| First jump held | 7 ticks (5–10) | 1–24 | under 3 ticks still pushes 3 ✅ |
| Jump → dodge | 14 ticks (12–17), 117 ms | **≥ 7** ticks (a press in ticks 1–6 does nothing ✅) and ≤ 150 + push ticks | 💬 FancyDuck ≤ 115 ms |
| Stick at the dodge | up, 17° right (5–31°) | past the dodge deadzone (user's: 0.40 on \|fwd\| + \|right\| + \|roll\|) | any push past it is a full-strength dodge ✅ |
| Air roll | left, pressed at the first jump, released 102 ticks after D | | |
| Dodge direction (stick + roll) | 36.5° left (30–42°) | | 💬 guides say 15–30° off forward (SpookyLuke 15–30, Helical 20, MizuRL ~30) |
| Cancel | 8 ticks after D (6–10), raw stick 0.88 back | the cancel acts from **D+5**; earlier stick input is ignored ✅ | stick back **on D itself** turns the dodge into a back dodge (direction read on the press tick ✅) |
| Cancel held | 104 ticks (93–111) | | 💬 "about 1 s, until almost touching the ground" |
| Landing | 126 ticks after D, first wheel at 15° | | |

User data: 64 free-play speedflips from 10 recordings
([`docs/SPEEDFLIP.md`](../SPEEDFLIP.md#what-the-user-does-median-p10p90)).

## What the real game says (2026-12-10)

The user's median flip and the search's "optimal" flips were scripted and
played in the real game (`speedflip_user_median`, `speedflip_opt_*`;
runs 20261210-172247, -173316, -173351; all three recordings touch on the
same tick). Touch tick = ticks from go to the first ball touch:

| test | cancel after D | RocketSim on main | **real game** | RocketSim with #44 |
|---|---|---|---|---|
| `speedflip_user_median` (centre) | 8 ticks | 306 | **305** (2.54 s to the touch) | 305 |
| `speedflip_opt_center_left` | 1 tick | 296 | **310** | 309 |
| `speedflip_opt_diag_left_left` | 1 tick | 227 | **236** | 235 |
| `speedflip_opt_diag_right_right` | 1 tick | 227 | **236** | 236 |
| `speedflip_opt_offcenter_*` | 1 tick | 257 | **260** | 274 (misses a boost pad, see below) |

✅ **The user's own median speedflip beats the "optimal" centre speedflip in
the real game by 5 ticks (42 ms).** The optima were found in RocketSim
before it knew about the 5-tick cancel lag, so they relied on a cancel the
game doesn't give them.

✅ With the lag patched (#44, pending merge) RocketSim lands every one of
these kickoffs within a tick of the game's touch and landing ticks, except
off-centre.

✅ Off-centre differs because of the small boost pad at (0, −2816): the game
picks it up with the car about 171 uu away in the air; RocketSim's 144 uu
radius misses it and its car runs out of boost
([Boost pads](physics.md#boost-pads)).

### What was wrong before

`docs/SPEEDFLIP.md` once recommended cancelling within 1–3 ticks of the
dodge (worth "9 ms") and a softer cancel. 🧪 That came from stock RocketSim,
which cancelled from the press tick. In the game a cancel before D+5 does
nothing, so that advice is **withdrawn** ([`docs/SPEEDFLIP.md`](../SPEEDFLIP.md#verdict-pending-a-re-run-on-patched-physics)).
The per-part gains in that file are provisional until the search is re-run
on patched physics.

## Common mistakes and what they cost

| Mistake | Cost | Evidence |
|---|---|---|
| Stick back on the dodge tick itself | the dodge reads the stick back: a back flip, 1–2 s lost | 🧪 `speedflip --robust` (RocketSim); the rule that the press tick's stick sets the direction is ✅ |
| Dodging 1–6 ticks after the jump | nothing happens; you then dodge late or double jump | ✅ wheels still down ([physics](physics.md#wheel-contact-and-on-the-ground)) |
| Cancelling 1–4 ticks after the dodge "to be safe" | no gain: it only takes effect at D+5 | ✅ `flipcancel_front_1/_2/_4` |
| Cancel too late | the flip torque keeps pitching the car forward until the cancel; it lands nose first | ✅ the rule ([flip-cancel.md](flip-cancel.md)); the cost per tick on patched physics is open |
| Landing tilted | speed lost to friction on the first wheels | ✅ see [landing-recovery.md](landing-recovery.md) |
| Inconsistency | the user's centre spread p10–p90 was 2493–2640 ms, as much as the technique gap | 🧪 transplanted free-play flips in RocketSim before #44 (an earlier `docs/SPEEDFLIP.md`, commit 11e6cf9's parent) |
| Chasing the fastest scripted flip | the fastest flips lose 643–905 ms on average under ±2-tick human error; the "coached" (forgiving) ones lose 1.5–12 ms | 🧪 provisional (pre-#44), `labs::speedflip::robust` |

The method survives the patch even if the numbers don't: **coach the
forgiving flip, not the fastest one.**

## Verified vs open

✅ Verified:
- the cancel lag (5 ticks from the press), pitch-only cancel, strength from
  the raw stick;
- the dodge direction rule (stick + air roll);
- the user's median scripted flip in the real game: touch tick 305 at the
  centre, one tick from RocketSim;
- the earliest dodge after the jump (7 ticks).

Open ([open-questions.md](open-questions.md#speedflip)):
- the optimum and the forgiving ("coached") flip on patched physics;
- the user's real kickoffs (go → jump timing, boost held): the
  `speedflip_manual_*` capture needs the user on the controller
  ([`SPEEDFLIP_CAPTURE.md`](../../calibration/tests/SPEEDFLIP_CAPTURE.md));
- the small-pad radius (off-centre);
- the user's own error spread (the robustness model uses a default human).

## Tests

- In game: `speedflip_user_median`, `speedflip_opt_*`,
  `speedflip_manual_*` (pending); `flipcancel_*`, `diagcancel_*`,
  `dodgerollsens_*`, `dodgedz_*` ([`tests.rlcal`](../../calibration/tests/tests.rlcal)).
- Compare a kickoff with the game: `cargo run --release --bin rlcal_kickoff -- <run dir> speedflip_`.
- Rust: the pinned-flip regression and mirror tests in
  [`src/labs/speedflip/`](../../src/labs/speedflip/), `speedflip_markers` in
  [`tests/recording.rs`](../../tests/recording.rs).
