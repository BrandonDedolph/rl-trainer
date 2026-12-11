# Pinches and pogos: what RocketSim predicts

Status: **RocketSim only**, nothing recorded in game yet.

> Update (2026-12-11): the predictions below were made on patches #1–#43.
> RocketSim has since gained the wheels' push on the ball and the other
> wheel-ball rules (#50–#58), the dodge timing (#44–#46), the pads (#47) and
> the unit ball-world normal (#59). The wheel-contact tests
> (`pogo_ontop_wheels*`, `pogo_trapped_wheels_*`, `pinch_ground_wheels_*`)
> and the goal-frame ones (`pinch_post_*`) are the likeliest to have moved:
> re-run `rlcal_sim` on them before the batch is recorded. The tests are the
`pinch_*` and `pogo_*` section at the end of `calibration/tests/tests.rlcal`
(94 tests; batch in `calibration/tests/SESSION_NEXT.md`). Every number here
comes from `cargo run --release --bin rlcal_sim -- <test>` on this repo's
patched RocketSim (vendor/, patches #1–#43), and each test's comment holds
its full prediction.

Legend: 🧪 = RocketSim's prediction, still to be checked in game (the test
that checks it is named). 💬 = community claim (source linked), also to be
checked. ✅/❌ will replace them once a recording settles a claim.

## Definitions used

- **Pinch:** the ball squeezed between the car and a surface (floor, wall,
  ceiling, goal frame) or a second car, in one or a few ticks.
- **Pogo:** the community's meaning is the car bouncing off the floor on
  its **corner** to spring back up at the ball, usually after a flip reset
  or a drop from the ceiling, best "hitting the ground at the same time as
  the ball bounces"; a **ceiling pogo** is the same off the ceiling
  ("touching it with the corner of your car for a sudden jolt downwards").
  💬 [Dignitas, five new mechanics](https://dignitas.gg/articles/five-new-mechanics-to-spice-up-your-game),
  [Dignitas, ceiling](https://dignitas.gg/articles/use-the-ceiling-to-raise-your-skill-ceiling-in-rocket-league).
  The tests cover that (`pogo_corner_*`) and three other bouncing
  contacts: the keep-up (car under the ball, jumping or flipping into it
  each time it falls: `pogo_keepup_*`, `pogo_flip_*`), the car riding a
  ball down to the floor (`pogo_ontop_*`), and a ball trapped under a slow
  landing (`pogo_trapped_*`).

The yardstick is a free hit in the air (`shotpower_*`, already recorded and
matching to < 1 uu/s): the ball's velocity change over the relative speed,
**dv/rel, is 1.37–1.47** for relative speeds 250–2300 (3156 uu/s from a car
at 2300 into a ball at rest).

## How RocketSim pinches

🧪 Three rules in RocketSim decide every pinch below (check with any
two-extra-impulse test, e.g. `pinch_wall_air50_2300_dzm30`, and the
head-on `pinch_wall_air0_2300`):

1. **The extra hit impulse is added after Bullet's solver**
   (`Ball::_OnHit` puts it in `_velocityImpulseCache`, applied at the end
   of the tick). The solver resolves car, ball and surface together
   without it, so the car's own contact impulse is held by the surface,
   and the extra impulse alone moves the ball into the surface. On the next
   tick the surface returns it at the ball's restitution 0.6
   (`pinch_wall_air0_2300`: on tick 12 the ball gets +1262 uu/s into the
   wall; on tick 13 the wall turns that into −757, 0.6 × 1262).
2. **Car-ball restitution is 0** (`CARBALL_COLLISION_RESTITUTION`), so a
   head-on pinch is an inelastic stop: the car loses its speed and the ball
   keeps little (`pinch_wall_air0_2300`: car 2299 → 759 in one tick, ball
   leaves at 755).
3. **The extra impulse never fires on consecutive ticks** (patch #30's rule:
   only if the last was at least 2 ticks earlier). A pinch keeps the ball in
   contact for 3–4 ticks, so it can collect a **second** extra impulse
   (ticks 12 and 14); that second one is all of RocketSim's pinch
   amplification (`pinch_wall_air50_2300_dzm30`: 3261 along the wall after
   tick 12, the wall bounce on 13, 3909 after the second extra impulse on
   14). A ball that sits in contact for many ticks gets one every
   other tick (`pinch_ground_nose45_*`: 3–5 of 5–10 contact ticks;
   `pinch_car_roofstack_*`: our car and car2 alternate ticks, 18 extra
   impulses in 20).

So in RocketSim a pinch is at best ~25 % faster than a free hit, never
anywhere near the game's reputed 6000.

## Headline predictions

| | RocketSim | test |
|---|---|---|
| fastest pinch | **3913 uu/s**, dv/rel 1.70 (free hit at the same 2300: 3156, 1.37: **+24 %**) | `pinch_wall_air50_2300_dzm30` |
| its geometry | car flying level at 2300 into a ball touching the side wall, **50° off the wall normal**, ball 30 uu below the hitbox centre; 3 contact ticks, extra impulse on 2 (ticks 12, 14); exits along the wall | |
| head-on wall pinch | 755 uu/s, dv/rel 0.35 (the ball dies) | `pinch_wall_air0_2300` |
| back wall / corner at 50° | 3804 / 2859 | `pinch_wall_back50_2300`, `pinch_wall_corner50_2300` |
| ceiling, best | 3337, dv/rel 1.46 (rising 20° above horizontal) | `pinch_ceiling_rise20_2300` |
| ground, best | 3100, dv/rel 1.35 = a plain hit (diving 10°) | `pinch_ground_dive10_2300` |
| team pinch (two cars at 1400, right angles) | 2698–2770, dv/rel 1.9–2.0 on one car's speed | `pinch_car_perp_*` |
| keep-up | dies after 2–3 touches | `pogo_keepup_*` |
| corner pogo | no bounce: vz −1538 → −1028 at the corner, then never above +47 | `pogo_corner_floor_1500` |

### Wall: the angle curve 🧪

Car at 2300 into a ball against the side wall (`pinch_wall_air*_2300`),
angle off the wall normal → exit speed (dv/rel): 0° 755 (0.35), 20° 1423
(0.63), 30° 2189 (0.95), 40° 3171 (1.39), **50° 3735 (1.63)**, 60° 2781
(1.21), 80° 3021 (1.31). Below 50° the pinch holds the ball against the
wall for 4 ticks and the car takes speed back off it; from 60° there is
only one extra impulse (a glancing free hit). At 50° the speed curve is
flat in dv/rel: 1000 → 1727 (1.73), 1500 → 2555 (1.71), 2000 → 3356
(1.68), 2300 → 3735 (1.63) (`pinch_wall_air50_*`), so the pinch gain
doesn't grow with speed in RocketSim. The ball's height on the nose matters
little (dz −30: 3913, +30: 3633). The same holds on the back wall
(`pinch_wall_back0/50_2300`: 277 / 3804) and the 45° corner (759 / 2859).

On the floor near the wall, a ball on the foot of the curve gets a plain
hit (`pinch_wall_base_*`, dv/rel 1.04–1.23), and so does a car driving
down the wall onto it (`pinch_wall_down_*`, 1.04–1.13) or along the wall
into it (`pinch_wall_along_*`, 1.24–1.29: the nose's top edge meets the
ball below its centre and pushes it off the wall). The kuxir from the wall
(`pinch_wall_kuxir_d*`, jump off the wall and front flip back into a ball
rolling along it) is also a plain hit, dv/rel 1.16–1.35, 2228–2998 uu/s:
the flip's nose meets the ball's side, not its outer face.
💬 "The method works best when the ball rolls just above the curved edge
of the wall", hit "with the corner of your car"
([Dignitas, the art of the pinch](https://dignitas.gg/articles/the-art-of-the-pinch-a-rocket-league-guide)):
checked by `pinch_wall_kuxir_d*` and `pinch_wall_air*_2300`.

### Ground 🧪

The more the car presses the ball into the floor, the slower it leaves:

- nose 45° down falling at 500 / 1000 / 1500 / 2000: 1005 / 1043 / 1356 /
  1492 uu/s (dv/rel 2.01 / 1.04 / 0.90 / 0.75; 3–4 extra impulses each:
  the slow one is the only floor pinch that beats a free hit, because its
  extra impulses add up while the contact impulse is small)
  (`pinch_ground_nose45_*`);
- wheels, side or roof down onto the ball: the ball barely moves (dv/rel
  0.04–0.38) (`pinch_ground_wheels_*`, `_side_2000`, `_roof_2000`);
- diving at 2300, angle below horizontal → exit: 10° 3100, 30° 2938, 50°
  2341, 70° 1692 (`pinch_ground_dive*_2300`);
- driving into a ball as it lands: a plain hit (`pinch_ground_bounce_*`,
  1.37–1.44);
- front flip into a ball rolling at the car: 1908–2630 uu/s at rel ~2780,
  dv/rel 0.99–1.27, worse than not flipping (`pinch_ground_flip_d*`).

💬 The ground pinch is "your car ... falling on top of the ball, pinching
between your car and the ground"; contact with the front end gives "the
most power" ([Dignitas, the art of the pinch](https://dignitas.gg/articles/the-art-of-the-pinch-a-rocket-league-guide)):
checked by `pinch_ground_nose45_*` against `_wheels_*`/`_roof_*`/`_side_*`.

### Ceiling 🧪

Rising at 2300 into a ball touching the ceiling: 20° above horizontal 3337
(1.46, two extra impulses), 40° 2747, 60° 1215, straight up nose first 1299
(0.67), roof first 611 (0.31) (`pinch_ceiling_rise*`, `_nose90_*`,
`_roof_2000`). Driving on the ceiling into it: a plain hit (1.36–1.42,
`pinch_ceiling_drive_*`). Jumping down off the ceiling and front-flipping
back up into a ball 250 uu ahead: 2255 at rel 1280, dv/rel **1.77**, the
best ratio of any single-car ceiling test (`pinch_ceiling_flip_d250`).
The side wall–ceiling junction kills the ball (0.09 head-on, 0.62 from
below; `pinch_ceiling_junction*`).
💬 Ceiling pinch: "accelerate alongside the ball to hit it as it is in
contact with the ceiling"
([Dignitas, ceiling](https://dignitas.gg/articles/use-the-ceiling-to-raise-your-skill-ceiling-in-rocket-league)):
checked by `pinch_ceiling_rise20_2300`, `pinch_ceiling_drive_*`.

### Goal frame 🧪

A ball on the floor against the post's rounded edge, hit at 1400: 2138
(1.52, two extra impulses, heading 131° and 39° up)
(`pinch_post_ground_x863_1400`); at 2200 the car hits the post itself and
the ball gets 2063–2998 (0.90–1.31). A ball under the crossbar's rounded
edge (`pinch_post_bar_z598_2000`): 2960 (1.46, two extra impulses, driven
down at 28°); on the bar line it meets the flat back wall above: 981 (0.46);
against the goal roof from below: 420 (0.28). These ball-on-mesh-edge
contacts are where the ball-only `post_*` tests already found 10–60 uu/s
one-step errors, so expect the largest differences here.

### Two cars 🧪

- At right angles, both at 1400 reaching the ball on the same tick: 2698
  uu/s at 45° between them, one extra impulse from each car on the same
  tick; 2 ticks apart either way: 2770, each car's extra impulse on its own
  tick (`pinch_car_perp_*`). 💬 "contact must be simultaneous"
  ([Dignitas](https://dignitas.gg/articles/the-art-of-the-pinch-a-rocket-league-guide)):
  RocketSim says 2 ticks early or late is slightly *better*.
- Against a parked car2: 1000 → 1569 (1.45), 1400 → 1354 (0.96, straight
  up), 2200 → 2646 (1.15) (`pinch_car_parked_*`): no better than the
  floor; car2's suspension and tyres give way.
- Ball between two roofs (`pinch_car_roofstack_*`): the two cars' extra
  impulses alternate tick by tick (ours on odd ticks, car2's on even), 12–18
  in one long contact; 799 / 2045 uu/s.
- Head-on 50/50s are the `fifty_*` tests (recorded: one-step ball dv on
  touch ticks 35–1470 uu/s off, SESSION_NEXT finding 5); RocketSim gives
  `fifty_boost_vs_drive` (2000 against 1400) a 3014 uu/s ball dv on one tick.

### Pogos 🧪

- **Corner pogo, no ball:** a car falling front corner first at 1000 /
  1500 hits the floor and loses 350 / 510 uu/s of its fall in one tick,
  spins up to 5.5 rad/s and lands on its wheels: its vz never goes above
  +30 / +47, so **no pogo in RocketSim** (`pogo_corner_floor_*`). A dodge
  pressed on the impact tick doesn't change that (`pogo_corner_floor_dodge_1500`).
  Off the ceiling rising at 1000: 896 → 614 at the corner, no rebound
  (`pogo_corner_ceiling_1000`). With the ball bouncing beside the nose: the
  ball gets a plain hit (1093 uu/s, 1.48) (`pogo_corner_ball_1000`).
  💬 the pogo springs the car "back up to act on the ball"
  ([Dignitas](https://dignitas.gg/articles/five-new-mechanics-to-spice-up-your-game)):
  if the game's car does bounce, the car-world contact (restitution 0.3,
  `CARWORLD_COLLISION_RESTITUTION`, and #13/#41's contact handling) is the
  place to look.
- **Keep-up:** the ball leaves each hit with about 0.65 × the relative
  speed (the extra impulse's factor below 500 uu/s) plus nothing from the
  contact (restitution 0), and a jump timed at the same ball height meets
  it nearer the car's apex each time, so the bounce decays: tap jumps give
  269 → 147 uu/s up, then the third touch pushes it down
  (`pogo_keepup_tap`); held jumps 2 touches (`_hold4`, `_hold8`).
- **What ends a keep-up:** besides the decay, the extra impulse's direction
  is from the car's **origin**, with z scaled by 0.35 and the forward part
  by 0.65, not from the hitbox centre 13.88 uu ahead. A ball over the
  hitbox centre gets 71 uu/s forward on the first hit and lands on the nose
  next time (`pogo_keepup_tap_centre`, second touch elev 9°); 20 uu to the
  side gets 130 uu/s sideways (`pogo_keepup_tap_side20`). Over the origin
  the ball drifts 1–4 uu/s per touch (`pogo_keepup_tap`).
- **Flip into it:** a back or front flip into a dropped ball sends it up at
  541 / 472 uu/s (`pogo_flip_back`, `pogo_flip_front`; the front flip's
  touch gets 2 extra impulses).
- **Car riding the ball:** both falling together, the ball meets the floor
  with the car on it and leaves at 300–470 uu/s after 4–6 contact ticks
  (`pogo_ontop_wheels*`); upside down, the roof stays on the ball for 105
  ticks with an extra impulse every other tick (`pogo_ontop_roof`).
- **Trapped ball:** a slow landing (200) on a resting ball leaves it at
  9–46 uu/s (146 with the car moving forward at 300); the roof-first one keeps touching for 139 ticks
  (`pogo_trapped_*`). These depend on the wheels' push on the ball, which
  RocketSim lacked when they were made (in since #50; see the note at the
  top).

## Patch candidates, if the game disagrees

1. **The extra impulse and the surface in one tick.** If the game's pinch
   is much faster than RocketSim's ~+25 %, check whether the game applies
   the extra impulse before (or with) the contact solve, or lets the
   surface contact see it on the same tick; the per-tick ball dv on ticks
   12–14 of `pinch_wall_air50_2300_dzm30` and `pinch_wall_air0_2300` shows
   which. In RocketSim it is `Ball::_OnHit` → `_velocityImpulseCache`.
2. **Extra impulses per pinch.** phys.csv's `hit_n` on consecutive ticks of
   one pinch says whether the game's every-other-tick rule (#30) holds there
   too, or fires on every contact tick.
3. **Car-ball restitution** (0 in RocketSim): `pinch_wall_air0_2300` and
   `pinch_ground_wheels_*` are nearly pure tests of it.
4. **Bullet's penetration recovery** (split impulse, ERP) on a ball crushed
   between car and wall: if the game's ball comes out fast from the
   head-on tests, the push-out of the overlap is the suspect.
5. **Wheels push the ball**: in since #50 (1.667 uu/s per wheel per tick).
   `pogo_ontop_wheels*`, `pogo_trapped_wheels_*` and
   `pinch_ground_wheels_*` need their predictions re-run.
6. **Car corner against the floor:** if `pogo_corner_floor_*` bounce in
   game, the car-world restitution or the contact point handling at the
   hitbox corners (see the goal-post corner open question after #43).
7. **The extra impulse's origin:** if the keep-up ball doesn't drift forward
   in `pogo_keepup_tap_centre`, the game measures it from the hitbox centre.
