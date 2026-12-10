#!/usr/bin/env bash
# Build RLCal.dll on Linux. Needs clang-cl, lld-link, llvm-lib, ninja, cmake,
# and the MSVC CRT + Windows SDK from `xwin splat --output ~/.cache/xwin/splat`.
#
#   calibration/plugin/build.sh            # -> calibration/plugin/build/RLCal.dll
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
sdk="${BAKKESMOD_SDK:-$HOME/.cache/bakkesmodsdk}"
sdk_rev=479e8f571cf554b25f4eeb64d611dec4133edcaf

if [[ ! -d "$sdk/.git" ]]; then
  git clone -q https://github.com/bakkesmodorg/BakkesModSDK "$sdk"
fi
git -C "$sdk" fetch -q origin "$sdk_rev" 2>/dev/null || true
git -C "$sdk" checkout -q "$sdk_rev"

cmake -S "$here" -B "$here/build" -G Ninja \
  -DCMAKE_TOOLCHAIN_FILE="$here/cmake/clang-cl-xwin.cmake" \
  -DCMAKE_BUILD_TYPE=Release \
  -DBAKKESMOD_SDK="$sdk" >/dev/null
cmake --build "$here/build"
echo "built $here/build/RLCal.dll"
