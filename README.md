# rl-trainer

A native Linux desktop app, written in Rust, for practicing Rocket League mechanics. A 3D car follows your controller using [RocketSim](https://github.com/ZealanL/RocketSim) physics (through [rocketsim-rs](https://github.com/VirxEC/rocketsim-rs)), with a ghost of the ideal attempt, slow-motion replay and per-attempt coaching. It's built on Bevy, and its rendering is adapted from [RLViser](https://github.com/VirxEC/rlviser).

Status: planning. See [docs/BRIEF.md](docs/BRIEF.md) for the full spec, milestones and decisions.

## Game data

The collision meshes and models come from your own Rocket League install and stay on your machine. They are gitignored and never redistributed.
