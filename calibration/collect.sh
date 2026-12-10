#!/usr/bin/env bash
# Gather the newest recording of every test into one suite folder outside the
# repo (recordings are game-derived data; never commit them).
# Only recordings made at 16:9 count, since the reported FOV depends on the
# window shape.
#
#   calibration/collect.sh [suite-name]   # -> ~/.local/share/rl-trainer/recordings/<suite>/
set -euo pipefail
prefix="${RL_PREFIX:-$HOME/.local/share/com.epicgames.eglv2/compat/compatdata/Sugar/pfx}"
runs="$prefix/drive_c/users/steamuser/AppData/Roaming/bakkesmod/bakkesmod/data/rlcal/runs"
suite="${1:-latest}"
out="${RL_RECORDINGS:-$HOME/.local/share/rl-trainer/recordings}/$suite"
mkdir -p "$out"

declare -A newest
for f in "$runs"/*/*.csv; do
  grep -q '^# screen=3840x2160\|^# screen=1920x1080\|^# screen=2560x1440' "$f" || continue
  name="$(basename "$f" .csv)"
  # Run folders are timestamps, so the lexically greatest path is the newest.
  [[ -z "${newest[$name]:-}" || "$f" > "${newest[$name]}" ]] && newest[$name]="$f"
done
for name in "${!newest[@]}"; do cp "${newest[$name]}" "$out/$name.csv"; done
echo "${#newest[@]} recordings -> $out"
