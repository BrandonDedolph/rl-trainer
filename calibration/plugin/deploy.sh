#!/usr/bin/env bash
# Install RLCal into BakkesMod (in the Rocket League Proton prefix):
# the DLL, the test definitions, autoload in plugins.cfg, and the RLCal
# commands in the RCON allowlist. With --reload, also hot-reload the plugin
# in the running game over RCON.
#
#   calibration/plugin/deploy.sh [--reload]
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
prefix="${RL_PREFIX:-$HOME/.local/share/com.epicgames.eglv2/compat/compatdata/Sugar/pfx}"
bm="$prefix/drive_c/users/steamuser/AppData/Roaming/bakkesmod/bakkesmod"
[[ -d "$bm/plugins" ]] || { echo "BakkesMod not found at $bm" >&2; exit 1; }

# Append a CRLF line to a BakkesMod file unless it's already there. The stock
# files use CRLF and may lack a trailing newline.
add_line() {
  local file="$1" line="$2"
  grep -qx "$line"$'\r\\?' "$file" 2>/dev/null && return 0
  [[ -s "$file" && -n "$(tail -c1 "$file")" ]] && printf '\r\n' >> "$file"
  printf '%s\r\n' "$line" >> "$file"
}

reload=0
[[ "${1:-}" == "--reload" ]] && reload=1

# The game may hold the DLL mapped: write a new file and rename over it, never
# truncate the loaded one in place.
cp "$here/build/RLCal.dll" "$bm/plugins/.RLCal.dll.new"
mv -f "$bm/plugins/.RLCal.dll.new" "$bm/plugins/RLCal.dll"

mkdir -p "$bm/data/rlcal"
cp "$here/../tests/tests.rlcal" "$bm/data/rlcal/tests.rlcal"

add_line "$bm/cfg/plugins.cfg" 'plugin load rlcal'
# load_freeplay lets a session reach free play from the main menu without
# anyone at the controls.
for c in rlcal_run rlcal_stop rlcal_list rlcal_ping rlcal_debug rlcal_reflect rlcal_script rlcal_mark load_freeplay; do
  add_line "$bm/data/rcon_commands.cfg" "$c"
done
echo "deployed RLCal to $bm"

if (( reload )); then
  "$here/../rcon.py" 'rcon_refresh_allowed' 'plugin unload rlcal' 'plugin load rlcal' 'rlcal_ping'
fi
