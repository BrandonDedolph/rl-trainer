#!/bin/sh
# Run physcmp over every <test>.phys.csv of an RLCal run, in parallel, and
# score the result with physscore.py.
#
#   calibration/physsuite.sh NAME [RUN] [PHYSCMP]
#
#   NAME     label for this suite run; outputs go to target/physsuite/NAME/:
#              tests/<test>.txt  physcmp's output per test
#              all.txt           every test's output, concatenated
#              summary.txt       physscore.py's one-line score
#              run.txt           the run directory that was scored
#   RUN      run directory, or a run id (e.g. 20261209-204625) under the RLCal
#            runs folder; default (or "-"): the newest run there
#   PHYSCMP  physcmp binary; default $CARGO_TARGET_DIR/release/physcmp, else
#            target/release/physcmp. Build it first (cargo build --release
#            --bin physcmp) from the vendor/ RocketSim you want to measure.
#
# Compare two suite runs with:
#   calibration/physscore.py --compare target/physsuite/A target/physsuite/B
#
# Environment: JOBS (default: nproc) parallel physcmp processes.
set -eu

RUNS="$HOME/.local/share/com.epicgames.eglv2/compat/compatdata/Sugar/pfx/drive_c/users/steamuser/AppData/Roaming/bakkesmod/bakkesmod/data/rlcal/runs"

[ $# -ge 1 ] && [ $# -le 3 ] || { sed -n '2,21p' "$0" | sed 's/^# \{0,1\}//'; exit 2; }
name=$1
run=${2:--}
repo=$(cd "$(dirname "$0")/.." && pwd)

if [ "$run" = - ]; then
    run=$(ls -d "$RUNS"/*/ 2>/dev/null | sort | tail -n 1)
    [ -n "$run" ] || { echo "no runs under $RUNS" >&2; exit 1; }
elif [ ! -d "$run" ] && [ -d "$RUNS/$run" ]; then
    run=$RUNS/$run
fi
run=$(cd "$run" && pwd)

if [ $# -ge 3 ]; then
    physcmp=$3
    case $physcmp in /*) ;; *) physcmp=$(pwd)/$physcmp ;; esac
else
    # Cargo resolves a relative CARGO_TARGET_DIR against the repo root.
    physcmp=${CARGO_TARGET_DIR:-target}/release/physcmp
    case $physcmp in /*) ;; *) physcmp=$repo/$physcmp ;; esac
fi
[ -x "$physcmp" ] || { echo "no physcmp binary at $physcmp" >&2; exit 1; }

out=$repo/target/physsuite/$name
rm -rf "$out"
mkdir -p "$out/tests"
echo "$run" > "$out/run.txt"

# physcmp loads ./collision_meshes, so run from the repo root.
cd "$repo"
n=$(ls "$run"/*.phys.csv 2>/dev/null | wc -l)
[ "$n" -gt 0 ] || { echo "no .phys.csv files in $run" >&2; exit 1; }
echo "physsuite $name: $n tests from $run with $physcmp" >&2
# RocketSim logs lines starting with '[' to stdout; drop them.
ls "$run"/*.phys.csv | xargs -P "${JOBS:-$(nproc)}" -I{} sh -c '
    t=$(basename "$1" .phys.csv)
    "$2" "$1" 2>"$3/tests/$t.err" | grep -v "^\[" > "$3/tests/$t.txt" || true
    [ -s "$3/tests/$t.err" ] || rm -f "$3/tests/$t.err"' _ {} "$physcmp" "$out"

if ls "$out"/tests/*.err >/dev/null 2>&1; then
    echo "physcmp wrote errors for:" >&2
    ls "$out"/tests/*.err | sed 's|.*/||; s|\.err$||; s|^|  |' >&2
fi
cat "$out"/tests/*.txt > "$out/all.txt"
python3 -I "$repo/calibration/physscore.py" "$out" | tee "$out/summary.txt"
