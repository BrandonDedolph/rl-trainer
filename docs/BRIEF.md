# RL Mechanics Trainer — Project Brief (Rust)

Hand-off brief for a Claude Code session. Written 2026-12-09 from a planning conversation. Read the whole thing before writing code.

---

## 1. Goal

A **standalone native desktop app (Linux-first, written in Rust)** for practicing Rocket League mechanics: a 3D car on screen does exactly what your controller does, using a realistic simulation of Rocket League physics, with drills that measure and coach each attempt.

The model is [RL Mechanics Lab](https://github.com/Rotzbube/rl-mechanics-trainer) (browser trainers for speedflip, wall dash, chain dash, half flip, wave dash and stall), which **only analyzes inputs**. It can't show what the car actually did. Adding that is the whole point:

- A car driven live by the controller, with real RL physics
- A ghost car doing the ideal version of the mechanic
- A slow-motion replay of each attempt with a scrubbable timeline, comparing you with the ghost
- Per-attempt metrics plus one plain-language "biggest mistake" line
- Session stats and history

Beyond mechanics drills, the long-term scope (later milestones) is: freeplay with clip review and habit detection (§14), a mechanic optimizer and pro replay import (§13), a 50/50 mode with a real-time bot and levels (§15), and game sense/rotation training learned from high-level replays (§16). Two shared foundations sit under all of it: a situation library and a **human execution model** (humans can't do ms-perfect inputs) (§17). The first sessions focus **only** on M0–M1a.

## 2. Decisions already made (don't relitigate)

| Decision | Choice | Why |
|---|---|---|
| Language | **Rust** (2024 edition) | Hard requirement: fast and native. Rust preferred over C++ |
| Where it runs | Native desktop app, not browser, not inside the game | Low input latency, real game assets and collision meshes loaded locally (nothing redistributed) |
| Physics | [rocketsim-rs](https://github.com/VirxEC/rocketsim-rs) (MIT): Rust bindings to [RocketSim](https://github.com/ZealanL/RocketSim) (MIT, C++/Bullet) via `cxx` | RocketSim is the de facto standard RL physics recreation; the bindings are maintained by the same author as RLViser |
| Engine/render | [Bevy](https://bevyengine.org/) (match RLViser's version, currently 0.18.x) | RLViser already renders RocketSim in Bevy, so we can borrow its code (MIT). Built-in gamepad support (gilrs) and fixed-timestep scheduling |
| UI | `bevy_egui` | Menus, sliders, stats, replay timeline (same as RLViser) |
| Visual reference/base | [RLViser](https://github.com/VirxEC/rlviser) (MIT) | Already loads the **real stadium, car and ball models from your local RL install** via UModel, and has cameras, pause and game speed |
| Platform | Linux primary; keep it portable but don't spend time on other platforms | User is on Linux full-time |

**Rejected, for context:** a BakkesMod plugin *as the trainer itself* (Windows/MSVC, only runs in-game with EAC off, breaks on patches); BakkesMod is still used, but only for the automated calibration track in section 12; our own game hook (months of reverse engineering); browser/WASM (possible later; not now); C++ with raylib (fine, but the user prefers Rust, and the Rust ecosystem here is better: rocketsim-rs plus RLViser).

## 3. User environment

- Linux, full-time. Rocket League installed through **Epic's native Linux launcher preview** (the game itself runs through a Windows compatibility layer the launcher manages, so a Windows-layout install, including `TAGame/CookedPCConsole`, exists somewhere in a Wine prefix).
- Developer strongest in Python, TypeScript and Go; has done C and SDL2 (bare-metal iPod firmware plus a simulator). Rust: assume intermediate. Keep the code idiomatic but readable, and explain Bevy ECS patterns and `Pin`/`cxx` quirks when they come up.
- Controller: **not confirmed yet. Ask.** Bindings must be remappable to match the user's in-game settings.
- Toolchain needs: stable Rust (the 2024 edition needs a recent rustc), a C++20 compiler (g++ or clang) for RocketSim through `cxx`, and Bevy's Linux system deps (alsa, udev, Vulkan, X11/Wayland dev packages).

## 4. rocketsim-rs essentials

Cloned and read on 2026-12-09 (v0.37, last commit June 2026).

```rust
use rocketsim_rs::sim::{Arena, CarConfig, CarControls, Team};

rocketsim_rs::init(None, true);              // loads ./collision_meshes (or pass Some("path"))
let mut arena = Arena::default_standard();   // soccar, 120 ticks/sec
let car_id = arena.pin_mut().add_car(Team::Blue, CarConfig::octane());
arena.pin_mut().reset_to_random_kickoff(None);  // Option<u32> seed

arena.pin_mut().set_car_controls(car_id, CarControls {
    throttle: 1.0, steer: 0.0, pitch: 0.0, yaw: 0.0, roll: 0.0,
    boost: true, jump: false, handbrake: false,
}).unwrap();
arena.pin_mut().step(1);                     // advance one tick

let car = arena.pin_mut().get_car(car_id);   // CarState: pos, rot_mat, vel, ang_vel, is_on_ground,
                                             // wheels_with_contact, has_jumped, has_double_jumped,
                                             // has_flipped, is_flipping, flip_time, jump_time, boost, ...
let ball = arena.pin_mut().get_ball();
let gs = arena.pin_mut().get_game_state();   // whole snapshot; `.to_glam()` with the "glam" feature
let ghost = arena.clone(false);              // independent copy (ghost / what-if runs)
```

Verify these against the actual crate source; the API changes between versions. Also look at the crate's `examples/` (`basic_loop.rs`, `rlviser_socket.rs`, `init_from_bin.rs`).

**Coordinates:** RocketSim uses Unreal units with **Z up**. Bevy is **Y up**. Put the conversion in one place, including rotations, and copy RLViser's conversion rather than reinventing it.

**Accuracy:** the author says it's close but not perfect, and small errors build up over long runs. Our drills are 2–5 s, which is its best case. Contact-heavy situations (car-car, ball-on-car) are the least certain.

**Terms:** RocketSim's author discourages building and selling a playable RL clone. This is a free, personal training tool, which is fine. Don't market it as a game.

## 5. Local game data (user does this once; never commit any of it)

Two different extractions from the user's own install:

1. **Collision meshes (physics), required.** Dump them with [RLArenaCollisionDumper](https://github.com/ZealanL/RLArenaCollisionDumper) into `./collision_meshes/soccar/`. Note that the copies in the rocketsim-rs repo are **GPG-encrypted** (`.cmf.gpg`, for their CI); we can't use them. The dumper is a Windows tool, so run it against the installed game inside the Epic launcher's Wine/Proton prefix. **Expect friction.** Help the user find the prefix (look under `~/.local/share` / `~/.config` for the Epic launcher's data). Heroic Games Launcher is a known-good fallback for running RL under Proton.
2. **Visual assets (rendering), optional but great.** RLViser uses **UModel** to extract the real stadium, car and ball models from `rocketleague/TAGame/CookedPCConsole`. It looks for a `./umodel` binary on Linux and an `assets.path` file holding that folder's path, and caches the converted meshes under `./cache/`. Reuse this approach. Until it works, render simple placeholder geometry (the collision meshes flat-shaded, a box car with a nose marker, a sphere ball).

Add `collision_meshes/`, `cache/`, `assets.path`, `umodel` and `data/` to `.gitignore`.

**Fallback so development isn't blocked:** if the collision dump isn't ready, investigate whether RocketSim accepts a simple floor mesh we generate ourselves (ground mechanics only need a floor). Read RocketSim's mesh loading code; don't guess at the format.

## 6. Milestones

### M0: environment check
`cargo build` works for a hello-world that depends on `rocketsim_rs` (proves the C++ toolchain). The user's collision meshes load (`rocketsim_rs::init`) and a headless arena steps.

### M1a: fastest route to "drive it" ← first session target
Don't build the full app yet. Write a small binary: **gilrs gamepad → rocketsim-rs at 120 Hz → UDP → stock RLViser**, using the crate's `rlviser_socket.rs` example as the template. Run RLViser unmodified for visuals.
- Map the controller to `CarControls`: throttle and reverse on the triggers, steer, pitch/yaw/roll on the sticks, jump, boost, powerslide/handbrake, air roll. Use deadzones. Make the bindings a config file.
- Run the sim loop at a steady 120 Hz (sleep plus catch-up timing), reading input once per tick.
- Reset to kickoff on a controller button.
- **Acceptance:** the user drives, jumps, flips, boosts and hits the ball, and says it feels like RL. **Stop and get that feedback.** The point of M1a is to test feel in an evening before investing in our own renderer.

### M1b: our own app
A Bevy app with the sim **in the same process**:
- A sim resource owning the `Arena`, stepped in `FixedUpdate` at 120 Hz (`Time::<Fixed>::from_hz(120.0)`). Gamepad read inside the fixed step.
- Render-side interpolation between the last two sim states.
- Rendering and asset loading adapted from RLViser (MIT; keep its license notice and credit it). Chase/ball camera plus free camera.
- egui debug panel: tick, speed, on-ground, has-flip, live input readout.
- Measure input-to-display latency early and keep it low (vsync settings, frame pacing); timing practice only transfers if the app isn't laggier than the game.

### M2: recording and replay
Record every tick of every attempt (controls plus car and ball state; `serde`, plus `bincode` or `postcard` for files). Replay with play/pause, 0.1×–1× speed, and a scrubbable egui timeline with markers at jump, dodge, cancel and ball touch. Free-orbit camera in replay.

### M3: Speedflip Lab (see section 8)

### M4+: more labs
Half flip, wave dash, chain dash, wall dash, stall, air-roll control. Later: a defense lab, a flip-reset detector, musty and breezi helpers.

### M5: Freeplay, clips and review (see section 14)
A free sandbox with an always-on rolling recording. Clip any moment, say what you were trying to do, and get a review: what went wrong, bad habits, and the closest better version shown as a ghost from your exact starting point.

### M6: Mechanic optimizer and pro replay import (see section 13)
Search RocketSim for the most forgiving way to execute a mechanic (e.g. a backwall double), and import pro replays as inspiration and ghosts. M5's "closest better version" uses the same optimizer engine, so build the core optimizer as part of M5 and extend it here.

### M7: 50/50 mode (see section 15)
- **M7a:** opponent interface, scripted bot, scenario library, outcome scoring.
- **M7b:** real-time planning bot (Phase A) with difficulty levels, the ladder and ratings.
- **M7c:** high-level 1v1 dataset (Champ+ Duels); "what wins high-level 50s" report checked in simulation; win maps; replay-driven opponents.
- **M7d (optional):** learned RL bot (Phase B), trained in Python/RLGym and run in the app via ONNX.

### M8: Game sense and rotation (see section 16)
- **M8a:** import your own replays; state value model and decision-point detection for Duels; replay game-sense review.
- **M8b:** freeze-frame quizzes and situational drills vs the bot.
- **M8c:** Doubles/Standard datasets, rotation rule detectors, positioning/ideal-zone overlays.

### Calibration track (parallel, after M1a): automated real-game tests
A BakkesMod plugin runs scripted tests inside the real Rocket League with no controller or human involved. A Rust harness replays the same tests in RocketSim, measures the differences, and we tune RocketSim until they agree. **Full spec in section 12.** Run it alongside M1b–M3; the drills get more trustworthy as this matures.

## 7. Architecture (M1b onward)

```
rl-trainer/
  Cargo.toml                 # bevy, bevy_egui, rocketsim_rs (glam feature), serde, gilrs (via bevy)
  src/
    main.rs                  # App setup, plugins
    sim/        mod.rs       # SimPlugin: Arena resource, FixedUpdate step, snapshots, prev/curr state
    input/      mod.rs       # gamepad -> CarControls; bindings (config file), deadzones
    render/     mod.rs       # arena, car, ball, ghost meshes; sim->Bevy transforms; interpolation
                camera.rs    # ball cam / car cam / free orbit
                assets.rs    # UModel extraction + cache (adapted from RLViser), placeholder fallback
    record/     mod.rs       # per-tick {controls, CarState, BallState}; save/load
    labs/       mod.rs       # Lab trait: setup(), on_tick(), evaluate(), ui()
                speedflip.rs
    ui/         hud.rs, replay_timeline.rs, stats.rs
    freeplay/   mod.rs       # sandbox mode, rolling buffer, clip capture (M5)
    review/     mod.rs       # phase segmentation, habit detectors, report (M5)
                habits/      # one module per detector
    optimize/   mod.rs       # objective + robustness scoring, search (CEM/CMA-ES), parallel rollouts (M5/M6)
    import/     replay.rs    # .replay -> recording via subtr-actor; input reconstruction (M6)
    fifty/      mod.rs       # scenario library, outcome scoring, win maps (M7)
    bots/       mod.rs       # Opponent trait: act(&Observation) -> CarControls
                scripted.rs, replay.rs, planner.rs (MPC, Phase A), policy.rs (ONNX via `ort`, Phase B)
    gamesense/  mod.rs       # value/decision/positioning model inference, rotation detectors, quizzes (M8)
    human/      mod.rs       # human execution model: personal profile, calibration mini-game, noise sampling (§17.2)
    situations/ mod.rs       # shared situation→action→outcome schema + mechanic detectors (§17.1)
    progress/   mod.rs       # levels, unlocks, Elo-style ratings, adaptive difficulty (shared by all modes)
  tools/
    mine_decisions/          # Python: build per-mode decision/state datasets, train value & positioning models -> ONNX (M8)
    train_bot/               # Python: RLGym v2 + rlgym-ppo on RocketSim; exports ONNX (M7d)
    mine_fifties/            # CLI: fetch Champ+ Duels replays (ballchasing), parse, detect 50s, features + labels -> parquet (M7)
  collision_meshes/  cache/  data/   # gitignored, user-local
```

**Loop rules:**
- **Fixed 120 Hz simulation tick**, separate from the render frame rate. Read the gamepad once per sim tick.
- **Record every tick.** Replay, ghost, metrics and export all come from recordings, so metrics are computed from data, not live guesses.
- Ghost = a recording (scripted ideal input or the user's best attempt) played into a cloned arena from the same start state.
- Slow motion = render-time scaling of recorded playback. Never change the sim tick rate.

## 8. Speedflip Lab spec

**Setup:** kickoff spawn (center, plus off-center and diagonal later; mirrored left and right), ball at center, countdown, then the attempt runs until ball contact or a timeout.

**Metrics per attempt** (ticks at 120 Hz; show both ticks and ms):
- First-jump timing: ticks from "go" to the first jump
- Steer before the jump
- Dodge delay: ticks from the first jump to the dodge
- Dodge angle: stick direction at the dodge (degrees off forward; also clock-face style)
- Cancel speed: ticks from the dodge to stick-back
- **Did the cancel work:** car pitch and roll after the cancel (did it stay flat?), not just stick position
- Landing: ticks airborne, landing angle, wheel contact order
- Boost and throttle held throughout (count ticks released)
- **Result:** time to ball and speed at contact. This is the headline score; everything else explains it.

**Starting target defaults.** These come from the existing open-source BakkesMod speedflip trainer (tynidev/SpeedFlipTrainer, GPL-3; use as a reference only, don't copy its code): first jump between ticks 40 and 90, dodge angle about ±30°, cancel within 13 ticks of the dodge. Make all targets configurable, and also offer **adaptive targets** based on the user's own best attempts.

**Feedback:**
- Traffic-light display per metric
- One "biggest mistake" line ranked by estimated time lost (e.g. "Late cancel cost ~0.04 s")
- Ghost of the best attempt (or a scripted ideal) during live play and replay
- Rolling average and consistency (mean and spread over the last N attempts), not just a personal best
- Session history saved locally under `data/` (SQLite through `rusqlite`, or JSON/CSV), with export

Note: a scripted "ideal speedflip" input sequence makes a good first ghost and a regression test. If RocketSim's time to ball for it lands near known real-game kickoff times, that's a useful sanity check.

## 9. Licensing

| Thing | License | Rule |
|---|---|---|
| RocketSim, rocketsim-rs | MIT | Use freely; keep the notices |
| RLViser | MIT | Borrowing or adapting code is fine; keep the notice and credit it |
| Stadium/car/ball models extracted with UModel | Psyonix game data | Local cache only; never commit or redistribute |
| Arena collision meshes | Psyonix game data | Local only; never commit or redistribute |
| tynidev/SpeedFlipTrainer | GPL-3 | Reference only (input override, per-tick measuring); copying code would make ours GPL |
| BakkesMod SDK | Check its license before publishing anything | Needed only for the calibration plugin |
| Rotzbube/rl-mechanics-trainer | No license (all rights reserved) | Inspiration only; copy no code or assets |
| subtr-actor, boxcars | MIT | Replay parsing (M6/M7) |
| Replay files from ballchasing / other players | Their data | Local analysis; don't republish bulk datasets |
| renatoehzproyectos/rocketsim-web | No license | Proof that RocketSim compiles to WASM; reference only |

If an Octane model is ever needed without game assets (e.g. to share the app), "Octane – Rocket League Car" by Jako on Sketchfab is CC BY 4.0 (credit required).

## 10. References

- rocketsim-rs: https://github.com/VirxEC/rocketsim-rs (see `examples/`)
- RocketSim: https://github.com/ZealanL/RocketSim · docs: https://zealanl.github.io/RocketSimDocs/
- RLViser: https://github.com/VirxEC/rlviser (Bevy renderer, UModel asset pipeline, cameras)
- Arena dumper: https://github.com/ZealanL/RLArenaCollisionDumper
- Input-only trainer we're improving on: https://github.com/Rotzbube/rl-mechanics-trainer · live: https://rotzbube.github.io/rl-mechanics-trainer/
- BakkesMod speedflip plugin (metrics reference; also shows input override and per-tick hooks): https://github.com/tynidev/SpeedFlipTrainer
- Replay parsing: https://github.com/rlrml/subtr-actor (Rust, MIT; also has a JS replay player) · https://github.com/nickbabcock/boxcars
- ballchasing.com API wrapper: https://github.com/Rolv-Arild/python-ballchasing
- RL bot training: https://github.com/lucas-emery/rocket-league-gym (RLGym v2) · https://github.com/AechPro/rlgym-ppo
- ONNX runtime for Rust: https://github.com/pykeio/ort
- BakkesMod SDK: https://github.com/bakkesmodorg/BakkesModSDK
- BakkesMod on Linux: https://github.com/CrumblyLiquid/BakkesLinux
- Cross-compiling MSVC-ABI on Linux: https://github.com/Jake-Shadle/xwin · fallback https://github.com/mstorsjo/msvc-wine

## 11. Risks and unknowns

1. **Running the collision dumper (and UModel) against the Epic Linux launcher's Wine install.** Untested path. Fallbacks: Heroic, or our own floor mesh.
2. **Feel.** The sim may be accurate while the app still feels off because of the camera, deadzones, input timing or interpolation. M1a exists to find this early.
3. **Gamepad mapping.** gilrs mappings vary by controller. Verify axis and trigger ranges with a live input readout.
4. **Bevy version churn.** Pin Bevy to RLViser's version so its code ports cleanly; upgrade later, deliberately.
5. **`cxx`/C++ build issues** on the user's distro. Check the C++ compiler first in M0.
6. **Calibration: BakkesMod under Wine with Epic's Linux launcher** is unproven, and the MSVC-ABI cross-compile has to be set up first. Hidden sim state (suspension compression, internal timers) can't be state-set exactly, so start tests from settled, recorded in-game ticks and compare against the noise floor rather than demanding exact matches. Game patches can break the plugin's hooks until BakkesMod updates.
7. **Real-time planning bot performance.** Rollout budgets are estimates; profile early and cut down replan rate, horizon or candidate count to fit. The learned bot (Phase B) needs GPU training time and could end up superhuman or twitchy; regularize it with human data and cap it with the difficulty knobs.
8. **Game engine changes.** One unconfirmed report says Rocket League may move to Unreal Engine 6. If the physics changes, RocketSim will lag behind. Out of our control; just note it.

## 12. Calibration track: automated real-game tests

### Purpose
Get **real Rocket League data** to measure and tune RocketSim, so the trainer's physics is as close to the game as we can make it. Everything is **automated**: tests are scripted input sequences from defined start states. The plugin plays them in the real game; nobody touches a controller. Claude Code should be able to run the whole loop: define tests, trigger them in-game, collect results, compare against RocketSim, propose tuning, and re-run.

(Rocket League's official Stats API was checked and isn't enough: no position, rotation, velocity or input data. A plugin is required.)

### Pieces
```
calibration/
  specs/            # test definitions (JSON), shared by plugin and harness
  plugin/           # C++ BakkesMod plugin "RLCal" (Windows DLL, cross-compiled on Linux)
  harness/          # Rust crate: drives the plugin, runs the same tests in RocketSim, diffs, reports
  results/          # gitignored: raw in-game recordings + comparison reports
```

**Test spec (JSON), one file per test or suite:**
- `id`, `description`, `tags` (e.g. `ground`, `jump`, `dodge`, `air`, `ball`, `contact`)
- `setup`: car state (pos, rotation, vel, ang_vel, boost) and ball state, or `"kickoff": <spawn>`, plus `settle_ticks` (ticks with zero input before the script starts so the suspension settles)
- `inputs`: a per-tick timeline of `CarControls` (run-length encoded, e.g. `{ "ticks": 12, "throttle": 1, "boost": true }`)
- `duration_ticks`, `repeat` (N runs in-game to measure the game's own run-to-run variance)

**Plugin (RLCal), C++ on the BakkesMod SDK:**
- Runs only in **freeplay with EAC off** (`-noeac`). Refuses to run anywhere else.
- Loads a suite, then for each test: state-sets car and ball (`SetLocation` / `SetRotation` / `SetVelocity` / `SetAngularVelocity`, or a kickoff reset), waits `settle_ticks`, then **overrides the player car's inputs** every physics tick from the script by hooking `Function TAGame.Car_TA.SetVehicleInput` and writing the `ControllerInput`. tynidev/SpeedFlipTrainer's bot and replay modes do exactly this; read it as a reference, don't copy it (GPL).
- **Records every physics tick**, keyed by the engine physics frame number: the inputs actually applied; car pos, rotation, vel, ang_vel, on-ground, wheel contacts, jumped/double-jumped/flipped/dodging flags and boost; ball pos, vel, ang_vel; and events (ball touch, landing, dodge start).
- Writes one result file per run (JSON lines or CSV) to a known folder, then moves to the next test automatically.
- **Remote control so no one has to type commands:** expose `rlcal_run <suite>`, `rlcal_status` and `rlcal_abort` as console commands, and trigger them from the harness over **BakkesMod's remote console (RCON over WebSocket; verify the current port and password config)**. Fallback: the plugin watches a drop folder for suite files.
- Game speed 1.0, fixed settings, and the same car (Octane) for every test.

**Harness (Rust, in the same workspace as the app):**
- `rlcal run <suite>`: sends the suite to the plugin, waits, and collects the result files from the Wine prefix path.
- `rlcal sim <suite>`: runs the same tests in rocketsim-rs, starting each test from the **first recorded in-game tick** (not the spec's nominal state), so state-setting imprecision doesn't count as sim error.
- `rlcal diff`: per test, compares position, rotation, velocity and angular velocity error over time, and **event timing deltas** (when the dodge started, landing tick, contact tick, contact speed). Also reports the in-game variance across repeats (the "noise floor"): sim error below the noise floor counts as matching.
- `rlcal report`: summary table plus plots (worst tests first), saved as HTML or Markdown.
- Reuse the app's recording schema, so in-game recordings can also be played back in the trainer's viewer (useful for eyeballing differences, and real recordings make good ghosts).

**Tuning loop:**
- RocketSim is MIT and rocketsim-rs vendors it as a git submodule. Keep a **fork/patch set** of RocketSim for any tuned constants (most live in `RLConst.h`) or logic fixes, and record every change with the test evidence behind it.
- Change one thing at a time, re-run the full suite, and keep a change only if total error drops and no test gets worse past the noise floor.
- Treat this suite as a regression suite: re-run it after Rocket League patches to catch physics changes.

### Starting test catalog (expand over time)
- **Ground:** throttle from a standstill (no boost), boost to supersonic, braking, coasting, steering circles at several speeds, powerslide turns
- **Jumps:** tap jump, held jump (full height), double jump at several delays
- **Dodges:** front, back, side and diagonal (8 directions), dodge timing after the jump, **flip cancel** at several delays, half flip, wave dash landing
- **Air:** pitch, yaw and roll rates with each held alone, air roll plus boost, aerial ascent at several pitches
- **Ball:** drop from height (bounce), rolling ball deceleration, the car hitting the ball at several speeds and angles, a 50/50 between two cars (later; needs a second car, so a bot or splitscreen)
- **Surfaces:** wall transition, wall driving, ceiling contact
- **Composite:** scripted speedflip kickoff (time to ball is the headline number), scripted half flip
- **Variants:** each mechanic at both 120 and 60 tick input rates, if relevant

### Build and setup notes for the plugin
- The BakkesMod SDK and plugins are **MSVC C++**, so the DLL must use the MSVC ABI. **Don't use MinGW**: it compiles, then crashes when it loads. Cross-compile on Linux with **clang-cl + lld-link + xwin** (xwin fetches the MSVC CRT and Windows SDK) and a CMake toolchain file. **msvc-wine** (the real MSVC under Wine) is the fallback.
- Link against the BakkesMod SDK (`bakkesmodorg/BakkesModSDK`: headers plus `pluginsdk.lib`). Replace the Visual Studio template project with CMake.
- BakkesMod itself has to run on Linux, in the same Wine/Proton prefix as Rocket League (community guides: CrumblyLiquid/BakkesLinux, plus Heroic/Proton gists). **This is the biggest environment risk**, especially with Epic's new Linux launcher; Heroic is the fallback.
- Deploy script: copy the DLL into BakkesMod's `plugins/` folder inside the prefix, then `plugin unload rlcal` / `plugin load rlcal` over RCON so changes load without restarting the game.
- One-time human steps: launch Rocket League with EAC off, with BakkesMod injected, and sit in freeplay. Everything after that is automated.

### Calibration milestones
- **C0:** toolchain proof: a "hello" plugin built on Linux that loads in-game and logs to the console.
- **C1:** RCON round-trip: the harness sends a command and the plugin replies.
- **C2:** a single test end to end: straight boost from a standstill, recorded in-game, replayed in RocketSim, diffed.
- **C3:** full starting catalog, the noise floor measured with repeats, and the first report.
- **C4:** the tuning loop, with the RocketSim fork and a regression suite.

## 13. Mechanic optimizer and pro replay import (M6)

### Idea
Pros learned their mechanics by feel and are tuned for winning matches, not for physically ideal execution, so **they may be flawed**. Use them as inspiration and a reality check. Use the optimizer to find the **most forgiving correct execution** in RocketSim.

### Optimizer engine (shared with M5 review)
- **Objective** per mechanic, defined in code. Backwall double example: first touch hits the backboard, second touch scores, starting from a realistic setup (ball state after a setup touch, car state at takeoff).
- **Search** over input sequences (takeoff tick, approach angle, pitch/yaw/roll timelines, air-roll windows, boost windows, the second touch). Use gradient-free methods (CEM or CMA-ES), with rollouts run in parallel through `rayon` on cloned arenas. RocketSim runs about 100k+ ticks/sec per thread, so thousands of rollouts per second are realistic.
- **Robustness is the score, not just success.** Evaluate each candidate under randomized human error from the **human execution model (§17.2)**: the user's personal profile when available, otherwise default ranges (timing jitter of a few ticks per input event, stick-angle noise of a few degrees), plus slight variation in the start state. Rank by **success rate under noise**, then by secondary goals (shot speed, time, boost used).
- **Tolerance windows:** for the winning sequence, measure how far each input can shift before success drops, then show it in the UI (e.g. "takeoff ±5 ticks, second touch ±1 tick → drill the second touch"). This is the key output a pro can't give you.
- **Simplicity penalty:** prefer fewer, simpler inputs (no unnecessary air roll or stick waggling). This keeps results learnable and doubles as the habit-detection baseline in M5.
- Output: an optimized recording, which becomes a **ghost** plus a generated drill (same setup, repeatable).

### Pro replay import
- Source: ballchasing.com (API needs a key; Python wrapper `python-ballchasing` exists) or the user's own replay files.
- Parse with **subtr-actor** (Rust, MIT, built on `boxcars`). Replays give car position, rotation and velocity, throttle, steer, handbrake, jump/double-jump/dodge-active, dodge direction (torque) and boost, at **about 30 Hz** network rate. Replays don't include **pitch/yaw/roll stick or air roll inputs**.
- **Input reconstruction** (inverse dynamics): load the replay state into RocketSim at frame *k*, search for the per-tick air-control inputs over the next ~4 sim ticks that best reproduce frame *k+1*'s rotation and angular velocity, then step forward, resyncing state from the replay each frame. Report confidence per segment.
- Use: clip a pro's mechanic, reconstruct it, and play it as a ghost in the trainer at slow speed, showing their likely stick inputs; seed the optimizer with it; compare "pro vs optimized vs you".
- Don't reuse third-party pre-parsed datasets without a license (e.g. an unlicensed RLCS per-frame dump on GitHub). Parse replays ourselves.

### Caveats
- Results are only as good as RocketSim's accuracy. Backboard bounces and car-ball contact are exactly where errors pile up, so this depends on the calibration track (section 12).
- "Optimal in a drill" isn't "optimal in a match." The output trains the movement, not game sense.

## 14. Freeplay, clips and review (M5)

### Freeplay sandbox
- An open arena (ball, boost, a reset-to-spot button, ball launcher presets), driven by your controller in RocketSim.
- **An always-on rolling buffer**: the last ~60 s of every tick (controls plus full car and ball state) in a ring buffer. Cheap: ~7,200 ticks.
- **Clip capture**: a controller button or hotkey saves the last N seconds (default 10 s). In replay, trim the in/out points on the timeline.
- **Tag intent** when saving (optional but improves review): pick from a list (backwall double, air dribble, musty, breezi, flip reset, ceiling shot, recovery, 50/50, …) or "auto-detect".
- Clips use the same recording schema as everything else. Also accept **clips from the real game**: from the calibration plugin's recorder (full inputs) or from the user's own `.replay` files (inputs reconstructed as in section 13).

### Review pipeline (runs on a clip)
1. **Segment into phases**: setup, approach, takeoff, air phase(s), each touch, landing/recovery. Use events (jumps, dodges, touches, wheel contact).
2. **Classify the mechanic** if not tagged (rule-based first; a learned classifier only if the rules aren't enough).
3. **Habit detectors**, one module each, each producing findings with tick ranges and an estimated cost. Starting set:
   - **Unnecessary air roll**: held air roll that didn't contribute. Test it counterfactually: re-simulate from the same state with that air-roll segment removed or shortened. If the outcome is the same or better, flag it.
   - **Stick oscillation and over-correction**: high-frequency direction reversals in pitch/yaw/roll.
   - **Wasted boost**: boosting at supersonic, boosting while facing away from the target, or boost that the counterfactual shows wasn't needed.
   - **Early or late takeoff** relative to the optimizer's tolerance window for that setup.
   - **Excess flips or jumps**, unused flip availability, and double jumps that weren't needed.
   - **Poor landings**: not on wheels, no powerslide landing, lost speed.
   - **Reaction delay**: time from a ball event to the first meaningful input.
4. **Closest better version**: with your start state fixed, run the optimizer (section 13) with an **edit-distance penalty** against your own inputs, so it finds the *smallest changes* that achieve what you were trying to do. Show it as a ghost from your exact starting point, and list the edits in plain words ("jump 6 ticks later; release air roll at 0.42 s; no boost after 0.8 s").
5. **Report**: the timeline with findings marked, the **top 3 fixes ranked by impact**, side-by-side or overlaid replay of you and the ghost, and a **generated drill** that recreates your clip's setup so you can repeat it.

### Habit tracking over time
Store findings per clip under `data/`. Aggregate them into a habits view (e.g. "unnecessary air roll in 7 of your last 10 aerial clips"), with trends.

### Optional: natural-language coaching
The numbers come from code. Optionally, send the structured review JSON (not raw ticks) to an LLM for a short coaching summary in plain language. Keep it optional, off by default, and clearly separate from the measured findings.

## 15. 50/50 mode (M7)

### Goal
Practice winning 50/50s in many situations, and **understand what actually decides a 50**. That understanding is measured from simulation sweeps and from mining real replays, not from folklore.

### Opponents (second car in the arena)
1. **Scripted bot** (early, for isolated drills): drives to a target point and challenges at a chosen moment with a chosen method (drive-through, jump, front flip, diagonal flip, delay/fake). All parameters can be randomized so you learn to read, not memorize.
2. **Replay-driven opponent**: a real player's approach taken from a replay (section 13 import), played back as the opponent. **"Play the other side of a real pro 50"**: the mined 50 becomes a scenario where one car is them and the other is you.
3. **Real-time 50s bot**, the main opponent (see below): understands 50s in general and reacts to you live, rather than replaying a fixed plan.

### Real-time 50s bot
The bot plays the 50 live, every tick, against whatever you do. Same car, same physics, same rules as you. **No cheating**: it observes only the game state (never your controller inputs or future inputs), and it has a configurable reaction delay.

**Phase A: planning bot (no training needed; build first).** A planner that re-plans while it runs:
- Every few ticks (start at 10–30 Hz), predict the ball's path in RocketSim and predict **your** approach. Start simple: assume your current controls continue, plus a few plausible variations (you jump, you flip, you slow down).
- Generate candidate challenge plans: method (drive-through, jump, front flip, diagonal flip, half-flip recovery, delay/fake, shadow back) × timing × approach angle × boost use.
- Roll each plan forward in cloned arenas against each predicted version of you. Score it with the 50 outcome scoring below (win/neutral/lose, weighted by follow-up advantage), take the **best worst-case or expected** result, and execute its next inputs.
- Run rollouts in parallel (`rayon`), and prune candidates early when they're clearly losing. Budget roughly: 50 plans × 3 versions of you × 240-tick horizon × 10 Hz ≈ 360k ticks/s, which fits on a few cores at RocketSim's speed. Measure and tune.
- Pros: understandable (you can show *why* it chose its plan), difficulty is easy to tune, and it works on day one.

**Phase B: learned bot (later, optional).** Train a policy with reinforcement learning on 50/50 scenarios in RocketSim, using self-play and the scenario library as starting conditions.
- Training in Python with the RLGym ecosystem (RLGym v2 + rlgym-ppo run on RocketSim) plays to the user's Python strength. Export the policy to **ONNX** and run it in the Rust app with `ort` (or `tract`/`candle`).
- Seed or regularize it with mined human 50s (section 15 replay mining) so it plays like a human, not a twitchy superhuman bot.
- Expect GPU hours of training. Keep it behind the same opponent interface as Phase A so the two are interchangeable.

**Opponent interface** (shared by all opponents): `fn act(&mut self, obs: &Observation) -> CarControls`, called every tick. The scripted bot, replay opponent, planner and learned policy all implement it.

### Levels and progression
**Bot difficulty levels** are built from explicit knobs, not hidden cheats:
- Reaction delay (e.g. 300 ms at the lowest level, down to ~80 ms at the top)
- Input noise: timing jitter and stick-angle error
- Decision quality: number of candidate plans, planning horizon and replan rate (Phase A), or policy checkpoint (Phase B)
- Move set, unlocked level by level: drive-through → jump → front flip → diagonal flip → delay/fake → shadow/bait → full mix
- Speed and boost management, plus aggression

**Ladder:** named levels (e.g. 1–10, or rank-themed). Beat a level with a win rate of at least X% (default 60%) over the last N 50s (default 20) to unlock the next.

**Rating:** keep an Elo-style rating for you and for each bot level. Offer an **adaptive mode** that picks the opponent level to keep your win rate around 50%, the most efficient zone for learning.

**Scenario campaign:** scenario packs (kickoff, rolling, bouncing, aerial, wall, goal-line) each have their own levels, mixing harder scenario parameters with higher bot levels.

**Progression across the whole app:** the same level/rating/unlock model applies to the mechanic labs (e.g. speedflip levels by time-to-ball and consistency targets) so the app has one progression system.

### Scenario library (parameterized)
Kickoff 50s (each spawn); rolling-ball ground 50s; bouncing-ball 50s; aerial 50s; wall 50s; goal-line and shadow-defense 50s; delayed and fake challenges. Parameters: both cars' speed, angle and distance, ball state, opponent method and timing jitter.

### Scoring an outcome
After contact, classify the 50 from the ball's resulting velocity and position against both goals:
- **Win**: ball goes toward the opponent's half or net, or stays with you.
- **Neutral**: ball goes up or sideways with no clear advantage.
- **Lose**: ball goes toward your half or net, or past you.

Also record the follow-up: who reaches the ball next, who still has a flip, and who's still on their wheels. Show the score per attempt plus streaks.

### What decides a 50 (measured per contact)
Contact point on each car (nose, bumper, roof, side), each car's speed and direction at contact, **arrival-time difference**, dodge or flip into the ball (the dodge impulse adds power), jump height versus ball height, angle of attack relative to the ball's center, hitbox, and boost state.

### Understanding it two ways
1. **Simulation sweeps**: for a given opponent approach, sweep your contact timing, approach angle and method in RocketSim, then render **win maps** (e.g. heatmaps of timing vs angle colored by win/neutral/lose). These show where the winning region is and how wide it is, the same tolerance-window idea as section 13.
2. **Replay mining**: see "High-level 50s dataset" below.

### High-level 50s dataset (replay mining)

**Scope: high-level 1v1 only.** At lower ranks, a 50 is often won because the opponent doesn't understand 50s at all, which teaches nothing. We care about how 50s are won when **both** players know what they're doing.
- **Playlist:** ranked **Duels (1v1)** first. There are no teammates, so every 50 is a clean two-player contest, and the consequences of losing one are clear (often an open net). Pro/tournament 1v1 replays are a bonus tier. 2s/3s can come later as a separate dataset with separate models.
- **Rank filter:** **Champion 1 and up** (Champ, GC, SSL), with **both players** in range and within about one rank tier of each other. Mismatched games get dropped. Keep the rank as a feature so results can be compared across Champ vs GC vs SSL. That comparison is itself a key output: what changes as skill goes up.
- **Recency:** prefer recent seasons. Record the game version and season on every sample, so physics or meta changes can be checked.

**Collection:**
- The ballchasing.com API, filtered by playlist, rank range and date. Verify the current filter parameter names, rate limits and terms in their API docs, and respect them: throttle, cache everything locally, and never re-download.
- Rank comes from replay metadata (player ranks at match time). Where it's missing, drop the replay rather than guess.
- Target size: **tens of thousands of 50s** (on the order of 5–20k duel replays; measure the yield of 50s per replay early and adjust).
- Store raw `.replay` files plus parsed output locally (`data/replays/`, gitignored). Don't republish the dataset.

**Detecting a 50:**
- Both players touch the ball within a short window (start at ≤150 ms; tune it). Parse with subtr-actor (Rust), which already derives touch events.
- Classify the situation: **kickoff 50** vs **open-play 50**; ground, bouncing, aerial, wall or goal-line (by ball height, nearby surfaces and field position).
- Exclude ambiguous cases: demos, a third touch in the window, and replay gaps.

**Features per 50** (at contact and in the ~1 s approach before it):
- Arrival-time difference; each car's speed, speed toward the ball and approach angle relative to the ball's center
- Contact point on each car (nose/bumper/roof/side), from relative positions and orientation at the touch
- Method: drive-through, jump, flip (direction, and how many ticks before contact), delay/fake (decelerated, then committed)
- Car height vs ball height; whether each car was on the ground, wall or in the air
- Boost amount and boost use during the approach; supersonic or not
- Field position, and distance to each goal (in 1s, being last back matters for both)
- Rank of each player and the rank difference

**Labelling the outcome** (1s-specific):
- Immediate: the ball's velocity after the 50 relative to both goals (win/neutral/lose as above).
- **Consequence** (the label that matters most in 1s): who touches next, whether a shot or goal follows within ~3–5 s, and recovery state (who still has a flip and is on their wheels, and who's closer to their own net). Fit models for both labels; consequence is the main one.

**Analysis:**
- Interpretable models first: logistic regression and gradient-boosted trees with SHAP/feature importance, overall and per situation type and per rank band.
- Output a **"what wins high-level 50s" report**: ranked factors, effect sizes, typical winning values (e.g. "at GC+, the player arriving X–Y ms later but with a flip timed Z ticks before contact wins N% of open-play ground 50s"), plus Champ vs GC vs SSL contrasts.
- **Check causation in simulation.** Replay statistics show correlation; RocketSim can test causation. For a sample of mined 50s, load the contact-moment state into RocketSim, change one factor at a time (e.g. flip timing, contact point), and see whether the outcome changes as the model predicts. Factors that hold up in both the data and the simulation are the ones the trainer teaches.

**Feeding back into the app:**
- Mined high-level 50s become **playable scenarios** (one side played by the real player's reconstructed approach).
- They become training and evaluation data for the 50s bot: Phase A's opponent predictions and Phase B's human-likeness regularization. The bot's top levels should play like GC/SSL duelers.
- Review findings in section 14 can cite the dataset (e.g. "GC+ players flip later than you in this situation").

### Review
50 attempts go through the section 14 review pipeline: phase breakdown, findings (e.g. "arrived 40 ms late", "contact on roof, not nose", "flipped too early, so no power at contact") and the closest better version as a ghost.

### Accuracy caveat
Car-car-ball contact at the same moment is where RocketSim is **least certain**. Before trusting win maps, add 50/50 tests to the calibration suite (section 12), with a second car in-game spawned through BakkesMod (`ServerWrapper::SpawnBot`) and its inputs scripted the same way as the player car's. Treat 50 results as approximate until those tests pass.

## 16. Game sense and rotation (M8)

### Goal
Teach **decision-making**: when to challenge, shadow, fake, grab boost or rotate back, and where to be when you're not on the ball. In 1s that's positioning, shadow defense and boost control; in 2s and 3s it's also teammate rotation (first/second/third man, back post, not double committing, not cutting rotation). Learned from **high-level replays (Champ+, as in section 15)**, never from low ranks, and taught through review, quizzes and drills.

### Datasets
- Same pipeline as the 50s dataset (ballchasing API → subtr-actor → local parquet), **one dataset per mode**: Duels first (it shares data with section 15), then Doubles and Standard. Champ 1+ only, with both teams in a similar rank range, rank kept as a feature, and recent seasons preferred.
- **The user's own ranked replays** are imported automatically from the game's replay folder inside the Wine prefix (normally `Documents/My Games/Rocket League/TAGame/Demos`; confirm the exact path), so game sense can be reviewed on real matches, not just sim sessions.

### Models (interpretable first)
1. **State value model ("expected goal difference")**: given a game state (car positions, velocities and boost for every player, ball state, field position, time), predict the goal difference over the next ~5–10 s. It's the Rocket League version of soccer's xT/VAEP models, trained on high-level replays (gradient-boosted trees first; a small neural net only if needed).
2. **Decision model**: at **decision points** (ball contested, opponent about to touch, after your touch, after a kickoff), classify what the player did (challenge, shadow, fake, rotate back, boost grab, pass/leave it to a teammate) and use the value model to estimate **how much each alternative was worth**. A "bad decision" means the chosen option scored clearly lower than what high-level players usually do in similar states, beyond a confidence margin.
3. **Positioning model**: given the ball and the other cars, where high-level players tend to be (a density per role: first/second/third man in 2s/3s, attacker/defender in 1s). Show it as an "ideal zone" overlay.
4. **Rotation rule detectors** (2s/3s), rule-based and checked against the data: double commits, cutting rotation, ball-chasing, last man committing without cover, not rotating back post, being boost-starved at a critical moment. For each rule, report how often GC+ players break it and what it costs them, so the rules reflect real high-level play and not folklore.

### In the app
- **Replay game-sense review**: for an imported real match, a timeline of decision points with flags ranked by value lost, positioning heatmaps compared with high-level players in the same situations, rotation violations, boost-management stats, and a "top 3 game-sense fixes" summary. Same report style as section 14.
- **Freeze-frame quizzes**: pause on a real high-level decision point (or one of the user's own). Ask "what do you do?" (challenge / shadow / fake / boost / rotate), then reveal what the high-level player did, the value of each option, and what happened next. Track accuracy per situation type, with levels in the app-wide progression system.
- **Situational drills vs the bot**: scenarios set up from real states (e.g. "you're last back, opponent dribbling at half speed with 60 boost"). The 50s bot (section 15) extends to dribble/shoot/challenge behaviour for these, with the ideal-zone overlay and live hints optional.
- **2s/3s teammates and opponents in the sim**: later and optional, using the same opponent interface. Start with 1s, where no teammates are needed.

### Caveats
- Game sense depends on context; the models capture *tendencies* of strong players, not laws. Phrase feedback as "GC+ players in similar spots usually…", show confidence, and don't flag close calls.
- Replay data is correlational and self-selected (who uploads). Where possible, check key findings with counterfactual simulation, as in section 15, keeping in mind that RocketSim can't simulate human opponents' reactions.
- Keep per-mode models separate; 1s habits don't transfer directly to 3s.

## 17. Shared foundations (used by sections 8 and 13–16)

Build these once and have every mode use them, instead of separate pipelines per feature.

### 17.1 Situation library
One dataset shape everywhere: **situation → action → outcome**.
- **Situation:** full state of the ball and every car (position, velocity, rotation, boost, on-ground/wall/air, flip available) plus context (field position, score/time, mode, rank).
- **Action:** a detected mechanic or decision (speedflip, musty, air dribble, double tap, flip reset, wall play, challenge/shadow/fake/rotate, …), each from its own **detector module**, with reconstructed inputs where replays lack them (section 13).
- **Outcome:** immediate result plus consequence (next touch, shot or goal within N seconds, recovery state).
- Sources: high-level replays (Champ+), the user's own replays, the user's sim sessions and clips, and in-game calibration recordings. Same schema; record the source on every row.
- Mining tells us **when** a mechanic or decision works (which situations, how often, at what rank). Counterfactual simulation in RocketSim tells us **why**: vary one thing in the same situation and see what changes. Correct for **selection bias**: players only attempt a mechanic when they expect it to work, so compare against what players did *instead* in similar situations, plus simulated alternatives. Rare mechanics will lean more on simulation.

### 17.2 Human execution model
**Humans can't hit ms-perfect inputs.** Every "optimal" answer must be one a human can actually execute, ideally *this* human.

Model a human as an input pipeline with measurable limits:
- **Reaction time:** delay from a visual event (ball bounce, opponent jump, touch) to the first input change. Separate *reactive* responses (unexpected events, slower) from *anticipated* ones (timed from a cue you saw coming, much faster).
- **Timing jitter:** spread of an input's timing when you try to repeat it, per input type (jump, dodge, release, air-roll on/off). Repeated rhythms are tighter than one-off reactions.
- **Stick precision:** angle and magnitude error, stick drift/deadzone effects, and how fast you can move from one stick position to another.
- **Sequence limits:** minimum realistic gap between consecutive distinct inputs, and how much error accumulates over long sequences.
- **Hardware/display latency:** controller polling, the app's input-to-photon latency, and the real game's lag. Measure the app's own latency and keep it low, so practice timing transfers to the game.

Start from sensible human ranges, then **personalize from the user's own data**:
- A short **calibration mini-game**: reaction tests (visual cue → button), rhythm tests (repeat a jump→dodge gap), and stick-accuracy tests (flick to a target angle). Re-run it occasionally.
- **Learn passively** from lab attempts: e.g. the spread of first-jump and cancel timing over the last 50 speedflips. Keep a **personal human profile** in `data/`, updated over time.

Used everywhere:
- **Optimizer (§13):** score candidates by success rate under **your** noise profile, not perfect inputs. Prefer sequences **timed off visual cues** (e.g. "jump when the ball hits the backboard") over absolute tick counts, because humans time relative to events.
- **Tolerance windows:** show each window next to your measured spread. If a window is ±1 tick and your spread is ±4, say so plainly and suggest a more forgiving setup or alternative mechanic, instead of telling you to practice the impossible.
- **Review (§14):** don't flag deviations that fall within your normal spread. Separate "wrong plan" (a decision or setup error) from "right plan, execution noise", and from "consistently early/late" (a habit you can fix).
- **Bots and levels (§15):** bot difficulty knobs (reaction delay, jitter, stick error) use the same model, so bot levels correspond to realistic human skill levels and the top bot isn't superhuman.
- **Targets and progression:** lab targets are expressed as consistency goals (e.g. "80% of attempts within window") rather than single perfect reps, and they tighten as your profile improves.

## 18. First session checklist

1. Ask which controller the user has and whether the collision meshes are dumped yet. If not, help dump them (section 5).
2. M0: verify the toolchain (`rustc`, C++ compiler, Bevy deps); build a tiny binary that inits rocketsim-rs and steps an arena headless.
3. M1a: gamepad → rocketsim-rs at 120 Hz → UDP → stock RLViser. Help the user build and run RLViser, including its UModel asset step if possible.
4. Have the user drive it and give feedback on feel. Don't start M1b until they've said it feels right.
5. Commit in small steps with clear messages.
6. Calibration track (section 12) starts after M1a, in a later session unless the user asks sooner. First step is C0: get BakkesMod running on the user's setup and build a hello plugin on Linux.
