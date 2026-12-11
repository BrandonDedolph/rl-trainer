# Speedflip

The fastest way to the ball on a kickoff: a jump, a diagonal dodge that is
stopped from rotating forward (cancelled), and air roll so the car lands
flat and keeps all the speed, with boost held the whole time.

Deeper detail on the lab, the metrics and the search:
[`docs/SPEEDFLIP.md`](../SPEEDFLIP.md). This page is the mechanic, what the
real game says about it, and what to practise. The kickoff as a whole
(spawns, pads, touch ticks per spawn) is [kickoff.md](kickoff.md). Evidence
logs: [findings/dodge-timing.md](findings/dodge-timing.md),
[findings/speedflip-optimum.md](findings/speedflip-optimum.md),
[findings/user-kickoffs-2026-12-10.md](findings/user-kickoffs-2026-12-10.md),
[findings/boost-pads.md](findings/boost-pads.md).

## The short version

1. **Pull back about 3 ticks after the dodge (25 ms), not 8.** The game
   ignores the pull-back's pitch until 5 ticks after the dodge, so anything
   from 1 to 5 ticks after gives the same cancel; 3 keeps a 2-tick slip
   inside that range. Never on the dodge tick itself (that makes a back
   flip). ✅ the rule; 🧪 the 13 ms it's worth at the centre.
2. **Dodge 9–11 ticks after the first jump**, not 14–15. 🧪
3. **During the first jump hold the stick about 60 % away from the flip**
   (right, for a left flip) and keep it there until the dodge press. 🧪
   15 + 11 ms at the centre.
4. **On diag_right, flip right** (the mirror of your left flip). It is your
   worst spawn in game (✅ 6 of 20 attempts didn't touch, landings 16°) and
   the sim's best flip there is a right flip (🧪 63 ms).
5. **Learn the forgiving flip, not the fastest one.** 🧪 The fastest flips
   are 1–10 ms quicker done perfectly and lose 0.75–1.3 s on average to a
   2-tick slip.

Your real kickoffs are already within 4–9 ticks (33–75 ms) of the
optimum at the median, and 1–3 ticks at your best ✅ (below).

## How it works physically

| What you do | The rule it uses ([physics.md](physics.md)) |
|---|---|
| Boost and throttle from go | ground boost +8.26 uu/s per tick, air boost +8.82 ([Boost](physics.md#boost)) |
| A short first jump | gets the wheels off; the earliest dodge is 7 ticks after the press ([On the ground](physics.md#wheel-contact-and-on-the-ground)) |
| A diagonal dodge forward | a forward kick of 500 × cos θ and a sideways kick of 500 × sin θ × (1 + 0.9 s), where s is speed / 2300 ([Dodge](physics.md#the-kick)) |
| Stick back (the cancel) | stops the dodge's pitch rotation from 5 ticks after the press; the roll part is never cancelled ([Flip cancel](physics.md#flip-cancel)) |
| Air roll toward the dodge | adds to the dodge's direction on the press tick, then fights the uncancelled roll so the car comes down on its wheels ([Air control](physics.md#air-control-and-air-roll)) |
| Landing flat | the dodge's kick is horizontal and kept on landing; a nose-first or sideways landing loses it to friction ([landing-recovery.md](landing-recovery.md)) |
| The small pad on the way (off-centre) | the car takes it in the air with its centre up to 175.6 uu from the pad ([Boost pads](physics.md#boost-pads)) |

The cancel only removes the pitch part of the diagonal dodge's torque; the
roll part keeps acting for the full 0.65 s, which is why air roll is needed
to land on the wheels. ✅ (`diagcancel_fr_2`, `_6`; [flip-cancel.md](flip-cancel.md))

Air roll is worth about 270 ms: on the centre the best flip without it is
2730.5 ms against 2461.2 ms, and no optimum turned it off. 🧪 (`speedflip
--search --no-air-roll`, centre only)

## The direction rule players get wrong

The dodge direction is the stick **plus the air-roll button**: forward =
stick up, right = stick right + roll. ✅ (`dodgerollsens_*`; [physics.md](physics.md#when-a-press-is-a-dodge-and-which-way))

So the user's style, stick up and about 17° right with air roll left held,
is a dodge about 37° **left**: atan2(sin 17° − 1, cos 17°) ≈ −38°; the
measured median is 36.5° left in free play and 34–42° left on the real
kickoffs ✅. A player who thinks "my stick points right" is dodging left.

Two styles reach the same dodge direction 🧪
([findings/speedflip-optimum.md](findings/speedflip-optimum.md#technique-the-stick-angle-vs-the-air-roll)):

- **roll-held** (the user's): stick away from the flip, air roll toward it
  held through the press. The best style on the centre, diag_left left,
  offcenter_right left and the right flips of diag_right and offcenter_left.
- **classic**: stick toward the flip (30–45°), air roll pressed a few ticks
  after the dodge. Better when you flip to the "wrong" side of a spawn:
  diag_right left 1902 vs 1957 ms roll-held, because the roll-held left flip
  there turns over when the cancel comes a tick or two early.

## Inputs and timing

All ticks at 120 Hz; ms = ticks × 8.33. D = the dodge press tick. "Coached"
is the sim's most forgiving flip on the centre kickoff, with the range that
stays within 5 ms of it (🧪, `docs/SPEEDFLIP.md` part-by-part table).

| Step | You, free play (p10–p90) | You, real kickoffs (median per spawn) | Coached (range) 🧪 | What the game allows ✅ |
|---|---|---|---|---|
| Go → first jump | not in free play | not summarised yet | 58 ticks (47–70) | held buttons act from go ✅ |
| First jump held | 7 ticks (5–10) | | 8 (6–8) | 1–24; under 3 still pushes 3 |
| Stick during the jump | about centred | | 60 % away from the flip (40–100 %) | |
| Jump → dodge | 14 ticks (12–17) | 14–15 | **9 (9–11)** | **≥ 7** (a press in ticks 1–6 does nothing) and within the flip window (150 ticks after the jump stops pushing) |
| Stick at the dodge | up, 17° away (5–31°) | | 45° away (40–45°) | past the dodge deadzone (user's 0.40 on \|fwd\| + \|right\| + \|roll\|); any push past it is a full-strength dodge |
| Air roll toward the flip | pressed at the jump, released 102 ticks after D | | pressed 14 before D (2–14), held 133 (128–160) | |
| Dodge direction (stick + roll) | 36.5° left (30–42°) | 34–42° left | 24–45° off forward in the optima | |
| Cancel (stick back) | 8 ticks after D (6–10), raw 0.88 | 8–9 | **3 after D (1–3)**, 90 % | acts from **D+5**; D+1…D+4 ignored for pitch; **on D itself it is a back dodge** |
| Cancel held | 104 ticks (93–111) | | 62 (50–62) | read every tick, not latched |
| Letting go of it | over 2 ticks | | over 40 ticks (17–40) | |
| Stick sideways while held back | half toward the flip | | half away (10–50 %) | |
| Landing | 126 ticks after D, first wheel at 15° | 7–16° | flat | |

💬 for comparison: SpeedFlipTrainer's go→jump green 55–69 ticks and cancel
green ≤ 6 ticks; FancyDuck dodge ≤ 115 ms after the jump, cancel < 50 ms;
guides put the dodge 15–30° off forward (SpookyLuke 15–30, Helical 20,
MizuRL ~30) and hold the cancel "about 1 s, until almost touching the
ground". The game's cancel lag fits "cancel < 50 ms": anything up to 42 ms
lands on the same tick.

User data: 64 free-play flips from 10 recordings
([`docs/SPEEDFLIP.md`](../SPEEDFLIP.md#what-the-user-does-median-p10p90))
and 100 real kickoffs, 20 per spawn
([findings/user-kickoffs-2026-12-10.md](findings/user-kickoffs-2026-12-10.md)).

## What the real game says

### Your real kickoffs (2026-12-10, ✅)

Five runs of 20 kickoffs each, the user on the DualSense (runs
20261210-192621 to -193506). Time to ball (ttb) = ticks from go to the
first touch, counting the touch tick (touch tick + 1), against the fastest
pinned flip in RocketSim on the same count:

| spawn | touched | your best | your median | optimum (🧪) | median gap | best gap |
|---|---|---|---|---|---|---|
| centre | 19/20 | 299 | 302 | 298 | 4 ticks (33 ms) | 1 |
| diag_left | 20/20 | 230 | 235 | 229 | 6 (50 ms) | 1 |
| diag_right | 14/20 | 231 | 238 | 229 | 9 (75 ms) | 2 |
| offcenter_right | 19/20 | 262 | 266 | 259* | 7 (58 ms) | 3 |
| offcenter_left | 19/20 | 261 | 263 | 259* | 4 (33 ms) | 2 |

\* The off-centre optima were searched before RocketSim had the game's pad
radius (#47) and are provisional.

The findings file compares the ttb with the optimum's touch tick (297,
228, 258) and so gives gaps one tick larger (5–10 ticks, 42–83 ms). The
lab's "touch tick" is the 0-based step of the touch, the `--fit` ttb is that
plus one (`src/labs/speedflip/metrics.rs`, `Contact::ticks`); the table
above puts both on the ttb count.

What they show ✅:
- **The cancel comes 8–9 ticks after the dodge on every spawn.** That is
  3–4 ticks later than the first tick the game acts on (D+5).
- **Jump → dodge is 14–15 ticks** on every spawn.
- **diag_right is the weak spawn**: 6 of 20 didn't touch (2 empty, 3 not
  proper flips, 1 missed the ball), median landing 16° (up to 56°), the
  largest gap. Every attempt was a left flip.
- Your real median beats the scripted free-play median: ttb 302 against the
  `speedflip_user_median` script's 306 (touch 305) at the centre. The script
  is a free-play flip with a searched go→jump tick; your real kickoffs are
  better than it.

### The noise model overstates your loss

`docs/SPEEDFLIP.md` gives your gap as the mean under ±2 ticks on every
input and ±5° on the stick: 67 ms (centre) to 483 ms (diag_right). The real
median gaps are 33–75 ms. Even the "done exactly" free-play gaps (61, 145,
26, 21, 306 ms) don't track the real ones: offcenter_left, predicted 306 ms
exact and 309 ms mean, is 33 ms in game. Two reasons, both visible in the
data: your real spread is tighter than ±2 ticks on every input, and your
free-play flips are not your kickoff flips. Read the sim's "your mean" as a
sensitivity measure (which parts break under error), not as the loss to
expect. The per-part gains (below) are differences between scripts and
don't depend on the noise model.

### Scripted flips in the real game (✅)

The user's median free-play flip and the first search's "optimal" flips,
scripted and played in game (`speedflip_user_median`, `speedflip_opt_*`;
runs 20261210-172247, -173316, -173351, all three identical). Touch tick
(0-based step from go, as `rlcal_kickoff` prints it):

| test | cancel after D | stock RocketSim | **real game** | RocketSim now (#44–#47) |
|---|---|---|---|---|
| `speedflip_user_median` (centre) | 8 ticks | 306 | **305** (2.54 s) | 305 |
| `speedflip_opt_center_left` | 1 tick | 296 | **310** | 309 |
| `speedflip_opt_diag_left_left` | 1 tick | 227 | **236** | 235 |
| `speedflip_opt_diag_right_right` | 1 tick | 227 | **236** | 236 |
| `speedflip_opt_offcenter_*` | 1 tick | 257 | **260** | 260 (274 before the pad fix #47) |

- ✅ **The old "optimal" centre flip was 5 ticks (42 ms) slower in game than
  the user's median.** It was found in stock RocketSim, which cancelled
  from the press tick, so it relied on a cancel the game doesn't give.
- ✅ With #44–#47, RocketSim lands every one of these kickoffs within a tick
  of the game's touch and landing ticks.
- ✅ Off-centre differed because of the small pad at (0, −2816): the game
  takes it with the car about 171 uu away in the air; RocketSim's old 144 uu
  radius missed it and its car ran out of boost. Fixed by #47.

### The optimum on the corrected physics (🧪)

Re-searched on RocketSim with #44–#46, any side and style
([findings/speedflip-optimum.md](findings/speedflip-optimum.md#the-optimum-per-spawn--landing--20)).
ms from go to 200 uu from the ball; "coached" = lowest mean under ±2 ticks /
±5°:

| spawn | best side | fastest, exact (touch) | its mean loss | coached exact / mean (touch) | coached mean loss |
|---|---|---|---|---|---|
| centre | either | 2461.2 (297) | 4.7 ms | 2461.7 / 2463.2 (297) | 1.5 ms |
| diag_right | right | 1887.8 (228) | 751 ms | 1890.4 / 1893.9 (229) | 3.4 ms |
| diag_left | left | 1886.1 (228) | 1271 ms | 1889.7 / 1891.9 (229) | 2.2 ms |
| offcenter_right* | left | 2137.5 (258) | 815 ms | 2147.6 / 2148.2 (260) | 0.7 ms |
| offcenter_left* | right | 2134.5 (258) | 775 ms | 2137.3 / 2142.1 (258) | 4.8 ms |

\* searched before #47: provisional.

In every optimum the cancel acts on D+5. The fastest flips (except the
centre's) pull back on D+1, so a 1–2-tick early slip lands the pull-back on
D, a back flip: that is their 0.75–1.3 s mean loss. The coached flips pull
back on D+3 (one on D+5) and lose 1–5 ms. These pins are in game as
`speedflip_opt_*_v2` and `speedflip_coach_*`, not recorded yet
([open-questions.md](open-questions.md#speedflip)).

## What to fix, in order (centre, 🧪)

From the user's median flip, one change at a time, each the most valuable
given the ones before (`docs/SPEEDFLIP.md`, "Fixes in order"); ms done
exactly:

| # | change | saves |
|---|---|---|
| 1 | during the first jump, stick 60 % **away** from the flip instead of centred | 15 ms |
| 2 | keep it there until the dodge press (don't push it up right after the jump) | 11 ms |
| 3 | pull back **3 ticks** after the dodge instead of 8 | 13 ms |
| 4 | let go of the stick back over about 40 ticks, not at once | 3 ms |
| 10–12 | dodge stick 45° instead of 17°; hold back 62 ticks, not 104; sideways part of the held-back stick away from the flip | 18 ms together |
| 13 | dodge 9 ticks after the jump instead of 14 | 0 once the rest is fixed |

The top three are 38 ms done exactly, about two thirds of the sim's gap.
The gains don't add up part by part: some only pay off together. The
findings file's practice list puts the cancel first, because it is the
one that the real kickoffs show on every spawn and the game's rule makes
safe: aim at 3 and a slip to 1 or 5 still cancels on D+5.

Per spawn 🧪 (`docs/SPEEDFLIP.md`, "Your technique, per spawn"):
- **centre, diag_left, offcenter_right**: your style (left, roll-held) is
  the best style there.
- **diag_right**: flip right, your technique mirrored (stick up-left, air
  roll right held). If you keep a left flip, use the classic style (stick
  32° up-left, air roll 3 ticks after the dodge). The real data agrees that
  this spawn is your worst.
- **offcenter_left**: the sim says flip right (131 ms over your roll-held
  left flip). The real data doesn't show that cost: your left flip there is
  4 ticks off the optimum, with 7° landings. Off-centre pins predate #47;
  treat this one as unsettled until the re-search
  ([open-questions.md](open-questions.md#speedflip)).

## Common mistakes and what they cost

| Mistake | Cost | Evidence |
|---|---|---|
| Stick back on the dodge tick itself | the dodge reads the stick back: a back flip, 1–2 s lost | the rule ✅ (the press tick's stick is the direction); the cost 🧪 `speedflip --robust` |
| Dodging 1–6 ticks after the jump | nothing happens; you then dodge late or double jump | ✅ wheels still down ([physics](physics.md#wheel-contact-and-on-the-ground)) |
| Cancelling 1–4 ticks after the dodge "to be safe" | no loss and no gain for the pitch: it acts on D+5 either way. This is the safe target, not a mistake | ✅ `flipcancel_front_1/_2/_4` |
| Cancelling late (8–9, as now) | the flip pitches on for every tick past D+5; at 8 instead of 3, about 13 ms at the centre; a few ticks later still and the nose comes over | ✅ the rule ([flip-cancel.md](flip-cancel.md)); 🧪 the cost |
| Landing tilted | speed lost to friction on the first wheels | ✅ [landing-recovery.md](landing-recovery.md) |
| Chasing the fastest scripted flip | the fastest flips lose 751–1271 ms on average under ±2-tick error (centre 4.7); the coached ones 0.7–4.8 ms | 🧪 `labs::speedflip::robust`, on #44–#46 physics |
| Missing the small pad on an off-centre kickoff | RocketSim's car ran dry and touched 14 ticks later | 🧪 ([kickoff.md](kickoff.md#the-small-pad-on-the-off-centre-route)) |

### What was wrong before

`docs/SPEEDFLIP.md` once recommended cancelling within 1–3 ticks of the
dodge because it was "worth 9 ms", and a softer cancel. 🧪 That came from
stock RocketSim, which cancelled from the press tick. In the game a cancel
before D+5 acts on D+5, so the reason was wrong. The new advice also says
"about 3 ticks", but for a different reason: it is the earliest you can
aim without risking the dodge tick, and it costs nothing because the game
waits for D+5 anyway. An older comparison
([findings/speedflip-comparison.md](findings/speedflip-comparison.md)) was
made before the cancel lag was known and is superseded by the verdict in
[`docs/SPEEDFLIP.md`](../SPEEDFLIP.md#verdict-rocketsim-with-the-dodge-timing-patches).

## Verified vs open

✅ Verified:
- the cancel lag (acts from D+5, the press tick and D+1…D+4 ignored for
  pitch), pitch-only cancel, strength from the raw stick, read every tick;
- the dodge direction rule (stick + air roll);
- the earliest dodge after the jump (7 ticks);
- the small pad's in-air pickup on the off-centre route;
- the scripted flips' touch ticks (RocketSim now within a tick);
- the user's 100 real kickoffs: gaps, cancel and dodge timings per spawn.

🧪 RocketSim only: the optima, the coached flips and their forgiveness,
the per-part gains, the per-spawn side choice.

Open ([open-questions.md](open-questions.md#speedflip)):
- the v2 and coached flips in game (`speedflip_opt_*_v2`, `speedflip_coach_*`);
- the off-centre optima on #47 physics;
- whether a right flip on diag_right (and offcenter_left) is faster for the
  user in game;
- the user's go → jump timing on real kickoffs (in the `--fit` table, not
  summarised).

## Tests

- In game: `speedflip_user_median`, `speedflip_opt_*`, `speedflip_manual_*`
  (recorded), `speedflip_opt_*_v2`, `speedflip_coach_*` (not recorded);
  `flipcancel_*`, `diagcancel_*`, `dodgerollsens_*`, `dodgedz_*`
  ([`tests.rlcal`](../../calibration/tests/tests.rlcal)).
- Compare a kickoff with the game: `cargo run --release --bin rlcal_kickoff -- <run dir> speedflip_`.
- The user's real attempts: `cargo run --release --bin speedflip -- --fit <run dir>`.
- Rust: the pinned-flip regression and mirror tests in
  [`src/labs/speedflip/`](../../src/labs/speedflip/), `speedflip_markers` in
  [`tests/recording.rs`](../../tests/recording.rs).
