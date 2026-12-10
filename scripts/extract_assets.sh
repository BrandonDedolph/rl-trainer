#!/usr/bin/env bash
# One-time: extract the real Octane, wheels, ball and standard arena from YOUR
# Rocket League install for rl-trainer to draw. Psyonix game data: it stays on
# this machine (data/, gitignored) and is never committed (brief §5, §9).
#
#   scripts/extract_assets.sh            # then just run the app
#
# What it does (the pipeline RLViser uses, plus a layout step):
#   1. tools/umodel/build.sh builds UModel (UE Viewer, MIT) natively with
#      rl-trainer's patch, into tools/umodel/ (gitignored).
#   2. UModel exports glTF from TAGame/CookedPCConsole:
#        Body_Octane_SF.upk     Body_Octane_PremiumSkin_SK (the Octane in game)
#        Startup.upk            WHEEL_Star_SM (the Octane's default wheel)
#        GameInfo_Soccar_SF.upk Ball_DefaultBall00
#        Stadium_P.upk          every static mesh of the standard soccar arena
#      plus the raw actor tables of Stadium_P and Body_Octane_SF.
#   3. scripts/rl_assets.py places the arena meshes with the map's own layout,
#      groups them for rendering (floor/lines opaque, walls see-through) and
#      writes data/assets/{arena,octane,wheel,ball}.glb, car.json, report.json.
#      With ./collision_meshes/soccar present it also checks the arena against
#      RocketSim's collision meshes (report.json "collision_check").
#
# The app reads `[assets] path` in config/controls.toml (default data/assets)
# and falls back to placeholder shapes for anything missing.
#
# Overrides: RL_DIR (default ~/Games/rocketleague), OUT (default data/assets),
# WORK (intermediate UModel output, default data/umodel; safe to delete after).
# Needs python3 with numpy.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
RL_DIR="${RL_DIR:-$HOME/Games/rocketleague}"
PKGS="$RL_DIR/TAGame/CookedPCConsole"
OUT="${OUT:-$ROOT/data/assets}"
WORK="${WORK:-$ROOT/data/umodel}"
UMODEL="$ROOT/tools/umodel/umodel"

[[ -d "$PKGS" ]] || { echo "no $PKGS (set RL_DIR to your rocketleague folder)" >&2; exit 1; }
python3 -c "import numpy" 2>/dev/null || { echo "python3 numpy is required" >&2; exit 1; }

"$ROOT/tools/umodel/build.sh"
mkdir -p "$WORK" "$OUT"
EXP="$WORK/export"
RAW="$WORK/raw"

um() { (cd "$WORK" && "$UMODEL" -path="$PKGS" -game=rocketleague "$@" > "$WORK/umodel.log" 2>&1) || { tail -5 "$WORK/umodel.log" >&2; exit 1; }; }

echo "exporting the Octane, wheel and ball..."
um -export -gltf -nolightmap -uncook -out="$EXP" Body_Octane_SF.upk Body_Octane_PremiumSkin_SK
um -export -gltf -nolightmap -uncook -out="$EXP" Body_Octane_SF.upk Octane_Boost
um -export -gltf -nolightmap -uncook -out="$EXP" Startup.upk WHEEL_Star_SM
um -export -gltf -nolightmap -uncook -out="$EXP" GameInfo_Soccar_SF.upk Ball_DefaultBall00
um -rawexports -out="$RAW" Body_Octane_SF.upk
echo "exporting the standard arena (Stadium_P)..."
um -export -gltf -nolightmap -notex -uncook -out="$EXP" Stadium_P.upk
um -rawexports -out="$RAW" Stadium_P.upk

python3 -I "$ROOT/scripts/rl_assets.py" build "$EXP" "$RAW/Stadium_P" "$RAW/Body_Octane_SF" "$OUT" "$ROOT/collision_meshes/soccar"
echo "done: $OUT"
