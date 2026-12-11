# Zap dash and chain dash

**Zap dash**: a diagonal wavedash cancelled straight away, so the car
lands flat with a diagonal kick. **Chain dash**: wavedashes one after
another, each landing giving the jump back for the next.

Both rest on the [wavedash](wavedash.md) rules and the
[flip cancel](flip-cancel.md).

## Zap dash: what the recordings show

`zapdash_fr` and `zapdash_fl` (run 20261210-172410): car at 1078 uu/s, the
same hop as the wavedash tests, dodge forward-right 4 ticks before landing,
stick back on the next tick for 20 ticks.

| | before | +1 tick | +10 | +40 |
|---|---|---|---|---|
| `zapdash_fr` horizontal speed | 1078 | 1517 | 1462 | 1409 |
| `wavedash_fwd_mid`, for comparison | 1078 | 1578 | 1580 | 1580 |

✅ The zap dash gained 439 at first and kept 331 after 40 ticks: less than a
straight wavedash, because part of its kick is sideways and the car lands
on one wheel first (wheels 1, 2, 2, 3 on the landing ticks).

Reading: the cancel "on the next tick" did nothing for 4 ticks
([flip-cancel.md](flip-cancel.md)), but at 4 ticks before landing the flip
can barely rotate the car anyway. 🧪 The zap dash's gain over a plain
diagonal wavedash, if any, is untested.

## Chain dash: what the recordings show

`chaindash_x3` and `chaindash_flat_x3` script three wavedashes in a row on
fixed timings. In the real game they **went out of sync**: the second hop
landed on 2 wheels at row 180 and on 4 at 198, before the scripted dodge,
so the next press was a ground jump (has-jumped held 299–380). ✅ (run
20261210-172410)

Reading: each hop's flight time depends on the speed and the tilt it
lands with, so a chain dash can't be done on a fixed rhythm. Each press has
to be timed off that hop's landing. ✅ (the scripts' failure shows it)

## Inputs and timing

| step | window | evidence |
|---|---|---|
| Zap: dodge | diagonal, 0–4 ticks before landing (as a wavedash) | ✅ wavedash window |
| Zap: cancel | stick back; acts from 5 ticks after the press | ✅ cancel lag |
| Chain: next hop | the tick after landing (3+ wheels) or later: it's a ground jump | ✅ #46 rule |
| Chain: each dodge | 0–4 ticks before that hop lands | ✅ wavedash window |

## Verified vs open

- ✅ Zap dash speeds; that a fixed-rhythm chain dash desyncs.
- Open: a chain dash timed off each landing (needs a script that reacts to
  wheel contact, which RLCal's fixed segments can't do; or the user on the
  controller), and whether a zap dash is faster than a diagonal wavedash
  without the cancel.

## Tests

`zapdash_fr`, `zapdash_fl`, `chaindash_x3`, `chaindash_flat_x3` in
[`tests.rlcal`](../../calibration/tests/tests.rlcal).
