# rl-trainer

A native Linux desktop app, written in Rust, for practicing Rocket League mechanics. A 3D car follows your controller using [RocketSim](https://github.com/ZealanL/RocketSim) physics (through [rocketsim-rs](https://github.com/VirxEC/rocketsim-rs)). The car, ball and stadium are the real models from your own install. Every attempt is recorded so you can scrub through it in slow-motion replay. The app is built on Bevy, and its rendering is adapted from [RLViser](https://github.com/VirxEC/rlviser).

[docs/BRIEF.md](docs/BRIEF.md) holds the full spec, milestones and decisions.

![Two of the author's speedflips in replay, at real speed](docs/screenshots/speedflips.gif)

![The author's speedflip against the coached one on the centre kickoff, from above at half speed](docs/screenshots/speedflip-ghost.gif)

*Centre kickoff from above at half speed: the solid blue Octane is the author's own speedflip (pad inputs from the median-time attempt), the see-through one is the coached flip as a ghost. The ghost reaches the ball 91 ms sooner (2462 ms against 2553 ms).*

![Two flip resets in one air dribble, then a flip into the ball and a goal, with slow motion at each reset](docs/screenshots/double-reset-goal.gif)

*Two flip resets in one air dribble, then a goal. The stick inputs were rebuilt from a replay of an online game and played in the simulator. The same inputs also got both resets and the goal in the real game, in 2 of 3 tries ([how](docs/mechanics/findings/replay-sticks.md)).*

![An air dribble into a flip reset, carried into the top corner](docs/screenshots/wall-reset-goal.gif)

*The author's own flip reset goal, imported from a Rocket League replay file.*

![A flick from a ground dribble, followed up in the air for the goal](docs/screenshots/pulsar-flick-aerial.gif)

*Pulsar flicks the ball, then follows it up and finishes it in the air, imported from the replay of a 1v3 LAN game. In imported replays the motion is the replay's, not the simulator's.*

## Status

| Milestone | State |
|---|---|
| M0/M1: live car and ball, real controls, RL camera, remappable bindings | done |
| Physics calibrated against the real game | done (see below) |
| Real Octane, wheels, ball and stadium from your install | done |
| See-through walls and ceiling | done |
| 240 fps frame pacing locked to the 120 Hz sim, latency stats | done |
| M2: attempt recording, slow-motion replay with timeline and markers | done |
| M3: Speedflip Lab, with ideal speedflips per kickoff spawn, metrics and analysis of your own recordings ([docs/SPEEDFLIP.md](docs/SPEEDFLIP.md)) | groundwork done; lab UI next |
| Boost flame, supersonic trail, speedometer | in progress (branch `worktree-agent-a6f10b73dcea2b13a`) |

### Physics fidelity

The vendored RocketSim (`vendor/rocketsim_rs/RocketSim`) is patched to match the real game tick for tick. The reference is per-tick recordings of the real game made with a BakkesMod plugin (`calibration/plugin`), run through an automated test catalog (`calibration/tests/tests.rlcal`). Each patch, its evidence and its score are in [vendor/PATCHES.md](vendor/PATCHES.md), and each has a regression test in `tests/rocketsim_patches.rs`.

Over the full car suite, the one-step velocity error is about 0.30 uu/s RMS per tick (1 uu ≈ 1 cm), down from 3.56 with stock RocketSim. Ball-only motion matches to within 0.01 uu/s, and car–ball touches to about 0.5 uu/s.

### Mechanics knowledge base

[docs/mechanics](docs/mechanics/README.md): what each mechanic takes, tick by tick (speedflip, flip reset, wavedash, half flip and more), with every number marked as verified in the real game, RocketSim only, or community claim.

## Setup

You need:
- stable Rust (2024 edition);
- a C++20 compiler (for RocketSim through `cxx`);
- Bevy's Linux dependencies (alsa, udev, Vulkan, Wayland/X11).

Game data comes from your own Rocket League install. It stays on your machine, is gitignored and is never committed or redistributed.

1. **Collision meshes (required).** Dump them with [RLArenaCollisionDumper](https://github.com/ZealanL/RLArenaCollisionDumper) into `collision_meshes/soccar/` (brief §5).
2. **Models (optional).** Run `scripts/extract_assets.sh`. It builds a patched UModel and writes the Octane, wheels, ball and stadium to `data/assets/` in about 2 minutes, without launching the game. It reads `~/Games/rocketleague`; set `RL_DIR` to use another path. It needs python3 with numpy, SDL2, zlib and libpng. Without it, the app draws placeholder shapes.

## Running

```sh
cargo run --release                                    # live play
cargo run --release -- --fullscreen                    # borderless fullscreen
cargo run --release -- --replay data/recordings/<file>.rlrec
cargo run --release --bin replay_import -- <file>.replay   # list goals and flip resets; cut one into an .rlrec
cargo run --release -- --replay <file>.rlrec --camera sideball --export <dir>   # every tick as a PNG, for clips
```

All settings are in `config/controls.toml` and are read at startup:
- **`[bindings]`** for your controller layout;
- **`[controls]`** for sensitivity and deadzones, matching your in-game settings;
- **`[camera]`** for the in-game camera settings;
- **`[arena]`** for wall transparency (`wall_alpha`, `edge_alpha`);
- **`[display]`** for frame cap, present mode, interpolation and `fullscreen`.

### Controls (defaults)

All the in-game bindings apply, plus these trainer buttons:
- **Create (Select):** reset to kickoff. This also ends the attempt and saves it to `data/recordings/`.
- **Options (Start):** replay the last attempt, or go back to live play.

In replay:

| Action | Controller | Keyboard |
|---|---|---|
| Play/pause | A | Space |
| Speed up/down | D-pad up/down | ↑/↓ |
| Step a tick (hold to repeat) | D-pad left/right | ←/→ |
| Previous/next marker (jump, dodge, cancel, touch) | LB/RB | , / . |
| Start/end | — | Home/End |
| Free camera | X | C |
| Orbit the ball or the car | RS click | F |
| Ball cam | — | B |
| Back to live | Options | R / Esc |

## Tools

- `cargo run --release --bin rec_demo -- --check <file.rlrec>`: lists a recording's markers (jump, dodge direction, cancel timing, touches).
- `cargo run --release --bin speedflip_user`: measures every speedflip in `data/recordings`, replays it on real kickoff spawns, and compares it with the optimum.
- `cargo run --release --bin physcmp -- <run>`: compares RocketSim with an in-game recording, one-step and open-loop.
- `calibration/physsuite.sh` and `calibration/physscore.py`: score the whole test catalog and compare two builds.
- `scripts/rl-noeac.sh on|off|status|verify`: adds or removes the Epic launcher's `-noeac` launch argument. The calibration plugin (BakkesMod) can only load with Easy Anti-Cheat off, so the game is started this way **offline only**, to record reference physics in free play and exhibition. It is a testing tool, not a cheat: it gives no advantage, and online play requires EAC. **Run `off` and restart the game before playing online.**

## Licenses

This project is MIT-licensed (see [LICENSE](LICENSE)). RocketSim, rocketsim-rs, RLViser and UModel are MIT-licensed. RLViser's licence is in `LICENSES/` because its rendering code is adapted here; UModel is downloaded and built locally, never committed. Rocket League's assets belong to Psyonix and are only read from your local install.
