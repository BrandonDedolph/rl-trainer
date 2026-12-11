# The user's 100 real kickoff speedflips (2026-12-10)

Source: in-game session 2. Five RLCal runs, one per spawn with 20 attempts
each, played by the user on a DualSense: 20261210-192621 (`diag_right`),
-192832 (`diag_left`), -193044 (`offcenter_right`), -193255
(`offcenter_left`) and -193506 (`center`). Analysed with
`speedflip --fit <run dir>` on main 27c4ea5, i.e. with patches #44–#47 and
#57/#58 in. The recordings themselves are game data and are not in the repo.

Time to ball (ttb) is the touch tick + 1, at 120 ticks/s. The optimum
column is the RocketSim touch tick of the fastest pinned flip (`ideal.rs`,
docs/SPEEDFLIP.md). On the spawns where the sim was checked against the
game, the patched sim reproduces the game's touch ticks to within 1 tick
(user median 305 = 305, diagonals 236/235 vs 236). Off-centre is
provisional: there the sim was 274 vs the game's 260 before the boost pad
patch (#47).

| spawn | attempts with a touch | ttb best | ttb median | optimum | median gap |
|---|---|---|---|---|---|
| centre | 19/20 | 299 | 302 | 297 | +5 ticks (42 ms) |
| diag_left | 20/20 | 230 | 235 | 228 | +7 (58 ms) |
| diag_right | 14/20 | 231 | 238 | 228 | +10 (83 ms) |
| offcenter_right | 19/20 | 262 | 266 | 258 | +8 (67 ms) |
| offcenter_left | 19/20 | 261 | 263 | 258 | +5 (42 ms) |

Medians over the proper flips (dodge within 40 ticks of the jump):

| spawn | jump → dodge | dodge direction | cancel after the dodge | landing angle |
|---|---|---|---|---|
| centre | 15 | −42° | 8 | 8° |
| diag_left | 14 | −39° | 8 | 11° |
| diag_right | 14 | −34° | 8 | 16° |
| offcenter_right | 14 | −39° | 9 | 13° |
| offcenter_left | 14 | −42° | 9 | 7° |

"Dodge direction" is the dodge's direction after the air roll, with left
negative. In every attempt the user flipped left, with the stick up-right
and air roll left.

## What it shows ✅ (game recordings)

- **Consistency is good.** On every spawn the median is within 5–10 ticks
  (42–83 ms) of the optimum, and the best attempt is within 2–4 ticks.
- **diag_right is the weak spawn:**
  - 6 of 20 attempts never touched. Two were empty: the user was just
    picking up the pad. Three were not proper flips: the dodge came
    141–151 ticks after the jump (attempts 08, 12, 16). One was a proper
    flip that missed the ball (20). Attempt 06 dodged 249 ticks after the
    jump and still touched, at 304.
  - It has the largest median gap (+10 ticks) and the worst landings
    (median 16°, up to 56°).
  - This fits the sim verdict: a left flip is the wrong side here, and a
    right flip is 63 ms faster (docs/SPEEDFLIP.md).
- **The cancel comes 8–9 ticks after the dodge** on every spawn, the same as
  in session 1. The sim's coached flip pulls back 3 ticks after the dodge,
  and the game only acts on it from 5 ticks after (findings/dodge-timing.md).
  A cancel at 8 is 3–4 ticks later than the earliest that works.
- **Jump → dodge is 14–15 ticks** on every spawn. The coached flip uses
  about 9 (range 9–11).

## The sim's gap is an overestimate 🧪

docs/SPEEDFLIP.md gives the user's gap as the *mean under ±2-tick / ±5°
noise* of the user's median parameters: 67–483 ms. The real attempts are
closer: a 42–83 ms median gap. The ±2-tick noise model is harsher than the
user's real spread, above all on diag_right, where it predicts 483 ms and
the game shows 83 ms. Treat the "user mean" column there as a sensitivity
measure, not the expected loss; the "exact" column (diag_right 2033 vs
1890 ms) is closer to what the recordings show.

## What to practise, in order

1. **Cancel sooner:** pull back about 3 ticks after the dodge, instead of 8.
   The game ignores the pull-back until 5 ticks after, so aiming at 3 puts
   the stick there in time without risk.
2. **Dodge sooner after the jump:** about 9–11 ticks instead of 14–15.
3. **Flip right on diag_right and offcenter_left** (the mirror of the
   current flip), or practise a classic left flip there.
4. **Hold the stick about 60% away from the flip during the first jump,**
   instead of centred (sim: −15 ms at centre).

Each fix is the sim's estimate for one change made on its own. They don't
add up exactly.

## Correction (2026-12-11): one tick off in the gap columns

The ttb columns are `Contact::ticks` (touch step + 1,
`src/labs/speedflip/metrics.rs`), while the optimum column is the lab's
touch tick (the 0-based step, `frames.len() - 1` in `speedflip`'s report,
the same as `rlcal_kickoff`'s). On one count the optimum ttb is 298 / 229 /
229 / 259 / 259, so the median gaps are **4, 6, 9, 7, 4 ticks** (33–75 ms)
and the best attempts 1–3 ticks off. The user's centre median, ttb 302,
is also 4 ticks better than the scripted free-play median
(`speedflip_user_median`, touch 305, ttb 306). Nothing else changes; the
conclusions above hold with the smaller numbers. Folded into
`speedflip.md` and `kickoff.md`.
