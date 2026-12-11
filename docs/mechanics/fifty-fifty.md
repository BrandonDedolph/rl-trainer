# 50/50

Two cars hitting the ball from opposite sides at about the same time.
Legend: ✅ verified against in-game recordings (RLCal), 🧪 RocketSim only,
💬 community advice.

**Summary:** RocketSim's car–ball rules already handle two cars on one tick.
The large mismatches we used to see (450–1530 uu/s) came from the recorder:
the plugin's second car, a bot, didn't have an Octane hitbox. With car2's
real hitbox, the two-car touches fit the game to within 0.1 uu/s on most
ticks. The ball's end state matches too, including who wins.

## The recorder artefact (resolved)

The plugin spawns its second car with `SpawnBot(23, ...)` (23 = Octane),
and `GetLoadoutBody()` reports 23, yet the bot's **hitbox** varies from
spawn to spawn ✅:

| run | tests | car2's hitbox (best fit) | ball dv on touch ticks, rms: Octane assumed → real hitbox |
|---|---|---|---|
| 20261210-173255 | `carcar_*` (no ball) | Octane (car2 dw 0.000 rad/s; any other preset 0.04–0.4) | n/a |
| 20261210-174846 | `fifty_*` (7) | Dominus | 658 → 12.4 uu/s |
| 20261210-191751 | `fifty2_*` (23) | Hybrid | 771 → 7.2 uu/s |

All six RocketSim presets were tried on each run. Plank, Breakout and Merc
fit worse than Octane; only one preset fits each run. A sweep that only
lengthened car2's Octane box found a sharp optimum at +4 uu at each end:
touch rms 180 at +3.5, 12 at +4, 150 at +4.5. That matches the Hybrid's
nose, whose ball reach is 4.1 uu longer. Shifting car2's position half a
tick ahead instead only got down to 320. So it is the hitbox, and car2's
recorded state is in step with ours: no tick offset ✅. The bot also has
the hitbox's wheels and suspension, so car2's own one-step error fell
from 48 to 11 uu/s.

What this explains ✅:
- **"The game's ball changes one tick before RocketSim's."** In
  `fifty2_same_1800` the cars start as exact mirror images (y ∓162.24, the
  same rotation to 1e-5). In game car2 hit the ball one tick before our car,
  from 162.24 uu away. An Octane's reach there is about 159.4 uu (contact
  within 1.9 uu of the hitbox). The Hybrid's is about 4 uu longer.
- **"The mirror-image 50/50 isn't a draw; our car won by 872."**
  (`fifty_same_tick`) The bot was a Dominus. Replayed open loop from the
  first row, RocketSim with car2 as a Dominus ends with the ball at
  (0, 872.1, 1280.8) uu/s; the game ends at (0, 871.6, 1281.9). With two
  Octanes RocketSim calls it a draw (+10) 🧪. It wasn't a mirror image at
  all: an Octane against a Dominus.
- `fifty_car2_early_2t` "flipping the winner" and the `fifty_dodge_vs_drive`
  margin are also matched open loop, at 1470 vs 1469 and 790 vs 775 uu/s.

Harness fixes (commits on this branch):
- **The RLCal plugin** now records three new things:
  - car2's `Car_TA.OnHitBall` calls (`c2_hit_n`, `c2_hit_x..nz`), which
    were dropped before;
  - which car each `Ball_TA.OnCarTouch` came from (`touch_car`: bit 0
    ours, bit 1 car2);
  - both cars' collision boxes (`# hitbox car=1|2 extent=... offset=...`).
- **physcmp:**
  - builds car2 from that header line, or from `--car2=<preset>` for older
    runs: `-174846 --car2=dominus`, `-191751 --car2=hybrid`;
  - tracks car2's RocketSim ball hits;
  - covers car2's impulse in the correction for a ball hit read in the
    same rendered frame (several physics ticks per frame). This correction
    alone took fifty2 from 771 to 728.

## How two cars on one ball work

- **Each car's touch** is a normal Bullet contact plus that car's own extra
  hit impulse ([physics.md](physics.md#carball-touches)). The extra
  impulse is computed from the state at the start of the tick (PATCHES #30).
  ✅ for one car (`shotpower_*`, `fifty2_solo`, `fifty2_car2_solo` 0.0 / 0.1
  uu/s).
- **Two cars on the same tick: both extra impulses come from the same
  start-of-tick ball state and are added together** (RocketSim's rule).
  ✅ Ball one-step dv on ticks where both cars hit: 0.1 uu/s in
  `fifty2_same_1800`, `late_halft`, `early_3t`, `off20` and
  `fifty_same_tick`. Applying them in turn fits worse: had the second car's
  impulse used the ball velocity after the first one's, `fifty2_same_1000`
  would be off by ±364 uu/s. The remaining error there is 21.
- **Each car keeps its own every-other-tick cadence** for the extra impulse
  (PATCHES #30's 2-tick rule, per car). ✅ In `fifty2_early_halft` at tick
  315 our car's impulse applies and car2's (hit on 314) doesn't, as in the
  game. `fifty_boost_vs_drive` 313 is the reverse.
- **Bullet solves the three-body contact (car, ball, car) simultaneously.**
  It reproduces the game's pinned-ball squeezes: `fifty2_pin_*` touch dv
  0.0–8.9 uu/s, and open-loop end velocity within 2 uu/s at 1400 and 2000.
  The game's "extra touch 4–5 ticks after the squeeze" is car2's own
  touch; RocketSim had it too, but the old physcmp only listed our car's.
  ✅
- **Car–car bumps** during a 50/50 hit on the game's tick ✅ (`car-car hits`
  are identical open loop in 21 of 23 `fifty2_` tests; `pin_push` 319 vs
  328, and one test misses a second bump at 370). One recorder artefact remains: when
  the row after a bump is read in the same rendered frame, the game's bump
  impulse on our car shows a row late. This is the same artefact as the
  ball's extra impulse (`fifty2_early_3t` 303/304, `off40_early_1t`
  329/330: about 850 / 570 uu/s one-step on those two rows). physcmp
  doesn't correct it yet.

Still open 🧪:
- **Residual error where both cars hit** on a few ticks, 20–50 uu/s:
  - `fifty2_sideflip` 315 (49, mostly x);
  - `fifty_boost_vs_drive` 313 (40, y);
  - `fifty2_same_1000` 329 (21);
  - `fifty2_early_halft` 315 (24).

  Neither applying the impulses in turn nor computing them from the
  pre-impulse ball velocity explains all four.
- **Open-loop drift:** `fifty2_same_1000` and `fifty2_pin_push` still
  drift open loop. The contacts are borderline (a ball touched by both
  cars at once, a long push), so small differences grow.

## Who wins a 50/50 (player takeaways)

All from the recordings above, matched by RocketSim once each car has its
real hitbox ✅ unless marked.

- **Touch first.** At 1400 uu/s each car closes about 12 uu per tick. A
  car that reaches the ball one tick earlier wins clearly: ±770–950 uu/s
  of ball speed toward the other side (`fifty_car2_early_1t`,
  `fifty_car2_late_1t`, `fifty2_late_2t`). Arriving 2+ ticks late you're
  simply hitting a ball that's already moving at you
  (`fifty2_late_3t`/`_5t`).
- **Hitbox reach decides "same-time" 50/50s on a ball on the ground.**
  For a ball at rest (centre 93 uu up), the reach from the car's origin
  where contact starts is about:
  - Hybrid ~161 uu;
  - Octane ~157 uu;
  - Dominus ~154 uu.

  The Hybrid's longer box wins against an Octane, and the Octane's taller
  front edge wins against a Dominus. Both happened in game:
  `fifty2_same_1800` against a Hybrid, ball −981 uu/s (we lost);
  `fifty_same_tick` against a Dominus, +872 (we won). At 1800 uu/s
  (15 uu/tick), 4 uu is a quarter tick: enough to touch a tick earlier
  some of the time. Two identical cars arriving on the same tick give a
  draw, the ball going straight up 🧪 (no Octane-vs-Octane recording yet).
- **Speed matters less than timing.** `fifty_boost_vs_drive` (we boost
  from 2000 into a 1400 drive) wins by +1456 uu/s, but most of that is
  arriving earlier.
- **Contact point:** a 20 uu sideways offset already sends the ball off
  sideways (`fifty2_off20`: (−318, −813) uu/s); at 40–90 uu the ball
  squirts out to the side and nobody "wins" forward (`fifty_offset_40`:
  18 forward, 624 sideways).
- **Dodging into it:**
  - A front flip timed to land its nose on the ball wins strongly
    (`fifty2_dodge_late` +1338 uu/s, `fifty_dodge_vs_drive` +775).
  - A plain jump into a driving car also wins (`fifty2_jump` +1446 forward,
    1045 up).
  - A side flip pushes it sideways (`fifty2_sideflip` 1152 sideways, 959
    forward).

  These are single recordings against a constant-throttle bot; flip timing
  wasn't swept. 💬 Common advice, "flip into a 50/50 for more power", is
  consistent with them.
- **A ball pinned against a stationary car** leaves high and back toward the
  hitter at low speed (`fifty2_pin_1400` −317, 722 up), or over the car at
  2000 (`pin_2000` −94, 1307 up). Hitting harder doesn't push it through.

## Tests

`fifty_*`, `fifty2_*`, `carcar_*` in
[`tests.rlcal`](../../calibration/tests/tests.rlcal); runs as in the table
above. Compare with
`cargo run --release --bin physcmp -- <run dir> --car2=<preset>` (only for
runs before the `# hitbox` header). To re-record with the new columns, see
`calibration/tests/SESSION_NEXT.md`.
