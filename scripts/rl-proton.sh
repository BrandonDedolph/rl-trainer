#!/usr/bin/env bash
# Run a Windows exe inside the Rocket League Proton prefix that Epic's Linux
# launcher uses. Paths are overridable for other setups.
#
#   scripts/rl-proton.sh game              # RocketLeague.exe -noeac (offline, EAC off)
#   scripts/rl-proton.sh exec <file.exe> [args...]   # run another exe in the same prefix
set -euo pipefail

EGL="${EGL:-$HOME/.local/share/com.epicgames.eglv2}"
RL_DIR="${RL_DIR:-$HOME/Games/rocketleague}"
PROTON="${PROTON:-$EGL/compat/runtime/GE-Proton11-14/proton}"
export STEAM_COMPAT_DATA_PATH="${STEAM_COMPAT_DATA_PATH:-$EGL/compat/compatdata/Sugar}"
export STEAM_COMPAT_CLIENT_INSTALL_PATH="${STEAM_COMPAT_CLIENT_INSTALL_PATH:-$EGL/compat}"

[[ -x "$PROTON" ]] || { echo "proton not found: $PROTON" >&2; exit 1; }

case "${1:-}" in
  game)
    cd "$RL_DIR/Binaries/Win64"
    exec "$PROTON" run ./RocketLeague.exe -noeac "${@:2}"
    ;;
  exec)
    exe="$(realpath "$2")"
    cd "$(dirname "$exe")"
    # Full "run" (not "runinprefix"): it sets up the library paths Wine needs
    # for fonts (FreeType), otherwise GUIs draw as blank white windows. It
    # still joins the running game's wineserver, since the prefix is the same.
    exec "$PROTON" run "$exe" "${@:3}"
    ;;
  *)
    sed -n '2,7p' "$0"; exit 2 ;;
esac
