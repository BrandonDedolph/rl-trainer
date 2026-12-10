# Speedflip capture: recording your own speedflips in game

Goal: 15–20 real speedflip kickoffs per spawn, done by you on the DualSense,
recorded per physics tick by RLCal. They give the Speedflip Lab real timings
to fit its ideal ghost to (`speedflip --fit`), and they show how close
RocketSim gets to the game on a full kickoff (`physcmp`).

Recordings are game data: they stay in the BakkesMod data folder or under
`~/.local/share/rl-trainer/`. Never commit them.

## What the plugin does

The `speedflip_manual_<spawn>` tests in `tests.rlcal` use RLCal's `manual`
segments: RLCal leaves your controller input alone and records it (the
game's processed `ControllerInput`, after deadzones, before sensitivity) with
the car and ball state on every physics tick (`<test>_NN.phys.csv`, plus the
frame log `<test>_NN.csv` whose `# input` header has your sensitivities and
dodge deadzone).

Each attempt is a kickoff setup (`kickoff <spawn>`): car at the spawn with
33.3 boost, ball on the centre spot, then a 3 s countdown on screen
("3, 2, 1, GO") during which the car is held and your input does nothing, as
in a real kickoff. Hold boost and throttle through the countdown like you
would in a match. At GO recording starts; you have 3.5 s, then the next
attempt sets up by itself. `repeat 20` gives 20 attempts per spawn, saved as
`speedflip_manual_<spawn>_01` … `_20`.

## Before the session

1. Build and deploy the current plugin (it needs the `kickoff`, `boost`,
   `repeat`, `seg Nt` support and the countdown HUD added for the lab):
   `calibration/plugin/build.sh && calibration/plugin/deploy.sh --reload`.
   `deploy.sh` also copies `tests.rlcal`.
2. In game: Rocket League with EAC off, BakkesMod injected, free play, the
   Octane, game speed 100%, your usual controls (deadzone 0.05, dodge
   deadzone 0.40, sensitivities 1.35). Check with `calibration/rcon.py rlcal_ping`.
3. Ball cam: the tests turn ball cam **on** before each countdown (most
   players kickoff on ball cam). If you kickoff without it, change
   `ballcam on` to `ballcam off` in the `speedflip_manual_*` tests first.

## The session

One spawn at a time, so you can settle into it:

```sh
calibration/rcon.py --wait 'rlcal_run speedflip_manual_diag_right'
calibration/rcon.py --wait 'rlcal_run speedflip_manual_diag_left'
calibration/rcon.py --wait 'rlcal_run speedflip_manual_offcenter_right'
calibration/rcon.py --wait 'rlcal_run speedflip_manual_offcenter_left'
calibration/rcon.py --wait 'rlcal_run speedflip_manual_center'
```

- Speedflip every attempt the way you would in a match, including your
  usual flip side for that spawn. Don't redo bad ones: misses are data too
  (they measure your spread, brief §17.2).
- `rlcal_stop` aborts a spawn; attempts already finished are kept.
- Each spawn's run goes to its own `data/rlcal/runs/<timestamp>/` folder.

Then, in the same session, the scripted ideal speedflips (no hands on the
controller):

```sh
calibration/rcon.py --wait 'rlcal_run speedflip_diag_right_left speedflip_diag_left_right speedflip_offcenter_right_left speedflip_offcenter_left_right speedflip_center_right'
```

(Use the names in `tests.rlcal`; they're the ideal's side per spawn.)

## Afterwards

```sh
cargo build --release --bin speedflip --bin physcmp
# Your attempts: metrics per attempt, the best per spawn, and a ghost fitted to it.
cargo run --release --bin speedflip -- --fit <run dir>
# The game vs RocketSim on the scripted ideal (time to ball, landing, contact).
cargo run --release --bin physcmp -- <run dir of the scripted tests>
```

`<run dir>` is
`~/.local/share/com.epicgames.eglv2/compat/compatdata/Sugar/pfx/drive_c/users/steamuser/AppData/Roaming/bakkesmod/bakkesmod/data/rlcal/runs/<timestamp>`.

## Known gaps

- Wheel contacts in the recordings are in the game's wheel order, which
  hasn't been checked against RocketSim's (front-right, front-left,
  back-right, back-left). A tilted drop test in game would settle it; until
  then the in-game "wheel contact order" names may be swapped.
- In freeplay the kickoff is emulated (state set at the spawn, car held for
  3 s) rather than the game's own round start. The suspension settles the
  same way, but anything the real countdown does beyond holding the car
  isn't reproduced.
