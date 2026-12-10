#!/usr/bin/env bash
# Copy RLCal.dll into BakkesMod (in the Rocket League Proton prefix) and make
# it load automatically. Reloading a running game comes with RCON (C1).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
prefix="${RL_PREFIX:-$HOME/.local/share/com.epicgames.eglv2/compat/compatdata/Sugar/pfx}"
bm="$prefix/drive_c/users/steamuser/AppData/Roaming/bakkesmod/bakkesmod"

[[ -d "$bm/plugins" ]] || { echo "BakkesMod not found at $bm" >&2; exit 1; }
cp "$here/build/RLCal.dll" "$bm/plugins/RLCal.dll"
cfg="$bm/cfg/plugins.cfg"
if ! grep -qx $'plugin load rlcal\r\\?' "$cfg" 2>/dev/null; then
  # The stock file uses CRLF and has no trailing newline; don't glue onto its last line.
  [[ -s "$cfg" && -n "$(tail -c1 "$cfg")" ]] && printf '\r\n' >> "$cfg"
  printf 'plugin load rlcal\r\n' >> "$cfg"
fi
echo "deployed to $bm/plugins/RLCal.dll"
