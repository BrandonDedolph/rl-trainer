#!/usr/bin/env bash
# Build UE Viewer (UModel, https://github.com/gildor2/UEViewer, MIT licence,
# Copyright 2022 Konstantin Nosov) natively for Linux, with rl-trainer's patch:
#
#  - Rocket League packages since ~2025 carry 12 extra bytes per compressed
#    chunk entry; stock UModel misreads the chunk table and fails on maps such
#    as Stadium_P ("zlib uncompress ... returned -3"). The patch reads the new
#    layout (and falls back to the old one).
#  - `-rawexports` writes a package's name/import/export tables and every
#    export's (decrypted, decompressed) bytes, so scripts/rl_assets.py can read
#    the map's actor layout, which UModel has no classes for.
#
# The source and binary go to tools/umodel/{src,umodel} (gitignored); nothing
# from UModel is committed but this script and the patch.
#
# Needs: git, a C++ compiler, make, perl, SDL2, zlib, libpng (Arch: base-devel sdl2 libpng).
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
SRC="$HERE/src"
COMMIT=a0bfb468d42be831b126632fd8a0ae6b3614f981   # UEViewer master, 2024-02-23

if [[ -x "$HERE/umodel" && "${1:-}" != "--force" ]]; then
  echo "tools/umodel/umodel already built (--force to rebuild)"
  exit 0
fi

if [[ ! -d "$SRC/.git" ]]; then
  git clone https://github.com/gildor2/UEViewer.git "$SRC"
fi
git -C "$SRC" fetch -q origin "$COMMIT" 2>/dev/null || true
git -C "$SRC" checkout -q -f "$COMMIT"
git -C "$SRC" clean -qfdx -e obj
patch -d "$SRC" -p1 --binary < "$HERE/rl-trainer.patch"
(cd "$SRC" && ./build.sh)
cp "$SRC/umodel" "$HERE/umodel"
echo "built $HERE/umodel"
