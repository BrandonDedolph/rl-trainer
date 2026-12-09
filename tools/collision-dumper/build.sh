#!/usr/bin/env bash
# Build ZealanL/RLArenaCollisionDumper (MIT) for Wine/Proton with zig, then
# dump the arena collision meshes from a running Rocket League.
#
# wine-mingw.patch makes it work under Wine and MinGW:
#  - find the game with a Toolhelp snapshot (Wine stubs WTSEnumerateProcessesA)
#  - alignas() instead of MSVC-only __declspec(align()), which MinGW ignores
#    and which silently broke every Bullet struct offset; static_asserts guard it
#  - lowercase Windows header names and a missing <list> include
#
# Usage: tools/collision-dumper/build.sh [workdir]
#   then start RL with EAC off, load Freeplay (unpaused), and run:
#   scripts/rl-proton.sh exec <workdir>/RLArenaCollisionDumper.exe
#   Output: <workdir>/collision_meshes/soccar/mesh_*.cmf -> copy to ./collision_meshes/
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
work="${1:-${TMPDIR:-/tmp}/rl-collision-dumper}"
base=ea405ae76aef01efd6487ce3619b59f8409f99a0

[[ -d "$work/.git" ]] || git clone -q https://github.com/ZealanL/RLArenaCollisionDumper "$work"
cd "$work"
git checkout -q "$base" -- . && git reset -q --hard "$base"
git apply "$here/wine-mingw.patch"
zig c++ -target x86_64-windows-gnu -std=c++20 -O2 $(find src -name '*.cpp') -o RLArenaCollisionDumper.exe
echo "built $work/RLArenaCollisionDumper.exe"
