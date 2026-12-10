#!/usr/bin/env bash
# Toggle Easy Anti-Cheat for Rocket League launches from Epic's Linux launcher,
# and launch the game. EAC off = offline/freeplay only, but BakkesMod and the
# collision dumper are safe to use. Turn it back on before playing online.
#
#   scripts/rl-noeac.sh on       # add -noeac to the launcher's per-game args
#   scripts/rl-noeac.sh off      # remove it (EAC back on)
#   scripts/rl-noeac.sh status
#   scripts/rl-noeac.sh launch   # start RL via the launcher (requires "on")
#   scripts/rl-noeac.sh verify   # check the running game has no EAC loaded
#
# The launcher reads its settings at startup, so quit it before on/off.
set -euo pipefail
EGL="${EGL:-$HOME/.local/share/com.epicgames.eglv2}"
SETTINGS="$EGL/settings/game-settings.json"
APPIMAGE="${EGL_APPIMAGE:-$HOME/.local/share/epic-games-launcher/EpicGamesLauncher-x86_64.AppImage}"
APP_ID="9773aa1aa54f4f7b80e44bef04986cea:530145df28a24424923f5828cc9031a1:Sugar"

# Match the process name (kernel truncates to 15 chars), not command lines,
# so shells that merely mention the launcher don't count.
launcher_running() { pgrep -x 'EpicGamesLaunch' >/dev/null; }

edit() {
  python3 - "$SETTINGS" "$APP_ID" "$1" <<'PY'
import json, sys
path, app, mode = sys.argv[1:]
d = json.load(open(path))
games = d.setdefault("games", {})
if mode == "on":
    games[app] = {"appId": app, "additionalCommandsEnabled": True, "additionalCommands": "-noeac"}
elif mode == "off":
    games.pop(app, None)
else:
    g = games.get(app, {})
    print("on" if g.get("additionalCommandsEnabled") and "-noeac" in g.get("additionalCommands", "") else "off")
    sys.exit(0)
json.dump(d, open(path, "w"), indent=2)
PY
}

case "${1:-}" in
  on|off)
    launcher_running && { echo "quit the Epic launcher first (it would overwrite the setting)" >&2; exit 1; }
    edit "$1"; echo "noeac: $(edit status)" ;;
  status) echo "noeac: $(edit status)" ;;
  launch)
    [[ "$(edit status)" == on ]] || { echo "refusing: -noeac is not set (run: $0 on)" >&2; exit 1; }
    launcher_running && { echo "quit the Epic launcher first so it rereads its settings" >&2; exit 1; }
    nohup "$APPIMAGE" "com.epicgames.launcher://apps/${APP_ID//:/%3A}?action=launch&silent=true" >/dev/null 2>&1 &
    echo "launching; run '$0 verify' once the game is up" ;;
  verify)
    pid=$(pgrep -f '^RocketLeague.exe' | head -1) || { echo "game not running" >&2; exit 1; }
    eac=$(grep -ci easyanticheat "/proc/$pid/maps" || true)
    noeac=0
    for p in $(pgrep -f 'Launcher.exe'); do tr '\0' ' ' < "/proc/$p/cmdline" | grep -q -- '-noeac' && noeac=1; done
    if [[ "$eac" == 0 && "$noeac" == 1 ]]; then echo "OK: EAC not loaded, launched with -noeac (pid $pid)"
    else echo "NOT SAFE: eac_modules=$eac noeac_flag=$noeac" >&2; exit 1; fi ;;
  *) sed -n '2,13p' "$0"; exit 2 ;;
esac
