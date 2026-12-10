#!/usr/bin/env python3
"""Score physcmp output over a suite of RLCal tests (see physsuite.sh).

    physscore.py SUITE
        One line: one-step dv/dav rms over every segment, the median and mean
        end-position error per test (the last segment's), and the median
        open-loop position rms over every segment.

    physscore.py --compare BEFORE AFTER [-n N]
        Both scores, then the N tests (default 10) whose end-position error
        improved most and the N that got worse most, AFTER minus BEFORE.

SUITE, BEFORE and AFTER are physcmp output files (concatenated over tests) or
physsuite.sh output directories (target/physsuite/<name>/, read via all.txt).

Parses physcmp's summary lines (src/bin/physcmp.rs): a test name on its own
line, then per segment
  "  seg N: open rms pos P vel .. | at end pos E vel .. | one-step rms dv DV dav DAV".
"""

import argparse
import math
import os
import re
import statistics
import sys

SEG = re.compile(r"open rms pos\s+([\d.]+).*at end pos\s+([\d.]+).*dv\s+([\d.]+) dav\s+([\d.]+)")


def load(path):
    """Per segment (dv, dav, open pos rms) lists and per-test end pos error."""
    name = os.path.basename(os.path.normpath(path))
    if os.path.isdir(path):
        path = os.path.join(path, "all.txt")
    one, dav, op, end = [], [], [], {}
    test = None
    with open(path) as f:
        for line in f:
            if not line.startswith(" "):
                test = line.strip()
                continue
            m = SEG.search(line)
            if m:
                p, e, dv, da = map(float, m.groups())
                one.append(dv)
                dav.append(da)
                op.append(p)
                end[test] = e  # the last segment's
    if not end:
        sys.exit(f"{path}: no physcmp segment lines")
    return {"name": name, "one": one, "dav": dav, "open": op, "end": end}


def rms(xs):
    return math.sqrt(sum(x * x for x in xs) / len(xs))


def score(s):
    e = list(s["end"].values())
    return (
        f"{s['name']} {len(e)} one-step dv rms {rms(s['one']):.3f} dav rms {rms(s['dav']):.4f}"
        f" | end pos median {statistics.median(e):.2f} mean {statistics.mean(e):.1f}"
        f" | open rms median {statistics.median(s['open']):.2f}"
    )


def compare(a, b, n):
    print("before", score(a))
    print("after ", score(b))
    common = sorted(set(a["end"]) & set(b["end"]))
    for label, only in (("only in before", set(a["end"]) - set(b["end"])),
                        ("only in after", set(b["end"]) - set(a["end"]))):
        if only:
            print(f"{label}: {' '.join(sorted(only))}")
    delta = sorted(((b["end"][t] - a["end"][t], t) for t in common))
    width = max((len(t) for t in common), default=4)
    for title, rows in (("better", [r for r in delta if r[0] < 0][:n]),
                        ("worse", [r for r in reversed(delta) if r[0] > 0][:n])):
        print(f"\n{title} (end pos error, before -> after):")
        if not rows:
            print("  none")
        for d, t in rows:
            print(f"  {t:<{width}} {a['end'][t]:8.2f} -> {b['end'][t]:8.2f}  {d:+8.2f}")
    same = sum(1 for d, _ in delta if d == 0)
    print(f"\n{len(common)} tests in both: {sum(d < 0 for d, _ in delta)} better, "
          f"{sum(d > 0 for d, _ in delta)} worse, {same} unchanged")


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("suite", nargs="?", help="physcmp output file or physsuite directory")
    ap.add_argument("--compare", nargs=2, metavar=("BEFORE", "AFTER"))
    ap.add_argument("-n", type=int, default=10, help="tests to list each way in --compare")
    args = ap.parse_args()
    if args.compare:
        compare(load(args.compare[0]), load(args.compare[1]), args.n)
    elif args.suite:
        print(score(load(args.suite)))
    else:
        ap.error("give a SUITE or --compare BEFORE AFTER")


if __name__ == "__main__":
    main()
