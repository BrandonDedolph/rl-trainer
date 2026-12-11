# 50/50

Two cars hitting the ball from opposite sides at about the same time.
Who wins depends on who touches first, how fast, and where on the ball.
**This is the part of the game RocketSim still gets most wrong**, so treat
every RocketSim-only number here with suspicion.

## How it works physically

- Each car's touch is a normal collision plus its own extra hit impulse
  ([physics.md](physics.md#carball-touches)). ✅ for one car
  (`shotpower_*` match to < 1 uu/s).
- The two cars also hit each other: bumps and demolitions follow their
  own rules ([physics.md](physics.md#carcar-bumps-and-demolitions)); bump
  and demo hit ticks match the game exactly when no ball is involved. ✅
  (run 20261210-173255)
- With car, car and ball in one contact, RocketSim and the game diverge:
  one-step ball errors of 35–1470 uu/s on the touch ticks, car–car hit
  ticks off by up to 13. ✅ (SESSION_NEXT finding 5, run 20261210-174846)

## What the recordings show

Both cars at 1400 uu/s with throttle, from 1000 uu either side of a ball
at rest on the centre spot. The second car is the plugin's bot Octane
(constant throttle, can't jump). Ball velocity at the end (forward = toward
the bot's side, i.e. our car winning):

| test | game: ball forward, up | RocketSim's prediction |
|---|---|---|
| `fifty_same_tick` | **+872**, 1282 | +10, 1121 (a draw) |
| `fifty_car2_early_1t` (bot 1 tick early) | −768, 1493 (bot wins) | −891, 1479 |
| `fifty_car2_late_1t` | +952, 1281 (we win) | +890, 1480 |
| `fifty_car2_early_2t` | **+1469**, 1235 (we win) | −950, 1458 (bot wins) |
| `fifty_offset_40` (bot 40 uu to the side) | 18, 760 (and 624 sideways) | 57, 889 (740 sideways) |
| `fifty_boost_vs_drive` (we boost from 2000) | +1456, 1550 | +1346, 1766 |
| `fifty_dodge_vs_drive` (we front flip in) | +775, 96 | +170, 297 |

✅ game end states; touch counts from `Ball_TA.OnCarTouch`.

Readings:
- In game the mirror-image 50/50 was **not** a draw: our car won by 872.
  RocketSim calls it a draw. ✅ What breaks the symmetry is open: the order
  the game processes the two cars in, or the bot's own input/state, which
  RLCal doesn't record. 🧪
- `fifty_car2_early_2t` flips the winner between game and RocketSim. ✅
- The flip into a 50/50 (`fifty_dodge_vs_drive`) won much more clearly in
  game (+775) than in RocketSim (+170). ✅

No player advice is drawn from these yet: the bot's state isn't recorded,
so the game's results can't be separated from what the bot did.

## Inputs and timing

Not measured beyond the table. 💬 Common advice: touch first, hit through
the ball's centre, and flip into the ball for more power; the
`fifty_dodge_vs_drive` result is consistent with the last part.

## Verified vs open

- ✅ Single-car touches; car–car bumps and demos without the ball; the
  game's 50/50 outcomes above.
- Open: almost everything about the three-body contact. First step: record
  the bot car's state per tick (a `car2` row in `phys.csv`) so `physcmp`
  can compare each car on its own; then look at contact ordering
  ([open-questions.md](open-questions.md#5050)).

## Tests

`fifty_*`, `carcar_*` in [`tests.rlcal`](../../calibration/tests/tests.rlcal).
