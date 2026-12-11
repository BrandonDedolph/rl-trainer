# Speedflip: the user's flip against the coached one, side by side

> **Superseded (2026-12-11).** This comparison predates the cancel-lag
> patch. Its "about 4 ticks" is wrong: the game ignores the cancel on the
> press tick and D+1…D+4 and acts from D+5 (`dodge-timing.md`, #44). The
> verdict on the corrected physics is in `docs/SPEEDFLIP.md` and
> `docs/mechanics/speedflip.md`; the user's real kickoffs are in
> `user-kickoffs-2026-12-10.md`. Kept as the dated record.

**Provisional.** Simulated on RocketSim before the flip-cancel-lag patch
(the real game applies the full flip torque whatever the stick says on the
press tick and the 4 ticks after it; RocketSim didn't then). The coached flip
cancels 3 ticks after the dodge, inside that window, so in the game it
would over-rotate. The coached flip will be searched again on the patched
physics. Regenerate everything below with the command at the end; nothing
here is tuned by hand.

## What is compared

Both on RL's centre kickoff (blue, left flip, the user's side), from the
same go tick, with the same countdown, ball and boost (33), simulated in
RocketSim and recorded through the live app's capture:

- **you** (`user_median_center`): the user's median speedflip from 64
  free-play flips (`speedflip_user`), as a script. Free play has no kickoff,
  so its go→jump tick (71) is the one that is fastest *for this flip*, not
  the user's own kickoff timing. The transplanted real attempt with the
  median time (`user_attempt_center`) gives the same picture (76.0 ms
  behind).
- **ghost** (`coached_center`): `ideal::coached(Center, Left)`, the flip
  with the lowest mean time to ball under human timing and stick error.

Times to ball: from go until the car's centre is 200 uu from the ball's
centre (sub-tick), as in the lab.

## Result

The ghost gets to the ball **77 ms sooner**: 2535 ms against 2459 ms
(touch on tick 306 against 297; 2222 against 2300 uu/s at the touch).

| part | you | ghost | difference |
|---|---|---|---|
| first jump | tick 71 | tick 57 | 14 ticks later (searched for each flip) |
| jump → dodge | 14 ticks | 10 | 4 longer |
| dodge direction | stick 15° right + air roll left = 38° left | stick 45° right + air roll left = 24° left | 14° more to the side |
| cancel | 8 ticks after the dodge, 1.00 | 3 ticks, 0.82 | 5 later (the ghost's 3 is inside the game's cancel lag) |
| air roll | −15 to +102 from the dodge (117 ticks) | −9 to +121 (130) | 13 shorter |
| landing | tick 201, 18° off flat | tick 193, 5° | 8 later, 13° less flat |
| speed at landing | 2299 uu/s | 2300 | same |
| off the straight line to the ball at landing | 344 uu left | 57 uu left | 287 uu further |
| boost pads picked up | 1 | 3 | 2 fewer |

Where the 77 ms goes (how far behind the ghost you fall, measured at your
own markers):

| stretch of your attempt | lost |
|---|---|
| go to your jump | 11.8 ms (the ghost jumps and dodges first) |
| your jump to your dodge | 26.1 ms |
| your dodge to your landing | 6.7 ms |
| your landing to the ball | 32.1 ms |

## What it shows

1. **The flip's direction costs the most, after the landing.** The
   38°-left dodge (stick 15° right plus air roll left) carries the car
   344 uu left of the straight line to the ball; the ghost's 24° keeps it
   within 57 uu. Both come out of the flip at full speed (2300), but the
   user's car must then turn back to the ball, which sheds speed (2222 at
   the touch, no boost left to recover it). It also misses the small boost
   pads on the centre line that the ghost drives over (3 against 1). That
   is 32 ms.
2. **The flip starts later.** With this flip's shape, the best go→jump tick
   is 71 against the ghost's 57, and the dodge comes 4 ticks later after
   the jump: 38 ms behind by the time the user dodges. The jump tick is
   searched for each flip, so it follows from the rest of the flip's
   shape; this comparison doesn't separate which part sets it (the
   per-part sweeps in `speedflip_user` do).
3. **In the air it nearly keeps pace** (7 ms), despite cancelling 5 ticks
   later and landing 13° less flat. The later cancel isn't where the time
   goes; with the game's cancel lag it may well be right.

So the change most likely to carry over once the physics is patched is the
**dodge direction**: a dodge closer to 24° than 38° (less stick away from
the flip with the air roll held, or the air roll later), so the car lands on
the line to the ball. The cancel timing should wait for the re-search.

## Viewing it

    cargo run --release --bin speedflip_user -- --rlrec-out data/recordings/compare
    cargo run --release -- --replay data/recordings/compare/user_median_center.rlrec \
        --ghost data/recordings/compare/coached_center.rlrec

V switches between the player, side and top cameras (the top camera shows
the two lines best), G hides the ghost, H hides the panels, `[` / `]` move
the ghost a tick. The "You vs ghost" panel shows the table above, the gap
on every tick, and the verdict.

Code: `src/labs/speedflip/compare.rs` (the comparison),
`src/labs/speedflip/rlrec.rs` (`kickoff_recording`), `src/record/ghost.rs`
(alignment), `src/bin/speedflip_user.rs` (`--rlrec-out`).
