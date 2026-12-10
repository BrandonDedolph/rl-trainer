#!/usr/bin/env python3
"""Fit the car's chassis spring (src/chassis_spring.rs) to RLCal recordings.

The recordings log the ChassisSpringControl bone rotation (chassis_pitch,
chassis_roll; yaw is always 0) with the car's location, rotation and velocity
each rendered frame. SimpleSpringComponent_TA and SkelControlRotationSpring_TA
are native, so the spring is fitted, not ported:

    anchor  = car location + R * MASS_OFFSET
    acc     = R * (-STRENGTH * d - DAMPING * (R^T v_mass))    d = R^T (mass - anchor)
    v_mass += acc * h;  mass += v_mass * h                    h = min(dt, MAX_DT)
    d       = clamp(R^T (mass - anchor), -MAX_DISP, MAX_DISP)
    pitch   = TO_PITCH . d / MAX_DISP,  roll = TO_ROLL . d / MAX_DISP

Usage: python3 calibration/chassis_fit.py [--fit] <run dir>...
Without --fit it prints the RMS error of the constants below per test.
--fit refits the lateral / vertical constants (needs scipy); the forward
axis (200, 5, 75, -1500) comes from the free ring after a teleport and the
straight-line runs, where it fits to a few URR.
"""
import glob
import os
import sys

import numpy as np

URR = 32768 / np.pi
P = dict(
    strength=[200.0, 94.4, 228.0],
    damping=[5.0, 5.3, 6.5],
    max_disp=[75.0, 22.2, 56.0],
    mass_offset=[-3.0, 0.0, 100.0],
    to_pitch=[-1500.0, 0.0, 0.0],
    to_roll=[0.0, 400.0, 0.0],
    max_dt=0.05,
)


def load(path):
    rows = [l for l in open(path).read().splitlines() if l and not l.startswith("#")]
    hdr = rows[0].split(",")
    if "chassis_pitch" not in hdr:
        return None
    cols = {h: i for i, h in enumerate(hdr)}

    def col(name):
        if name not in cols:
            return np.full(len(rows) - 1, np.nan)
        out = []
        for r in rows[1:]:
            try:
                out.append(float(r.split(",")[cols[name]]))
            except (ValueError, IndexError):
                out.append(np.nan)
        return np.array(out)

    d = {k: col(k) for k in ["car_x", "car_y", "car_z", "car_pitch", "car_yaw", "car_roll",
                             "car_vx", "car_vy", "car_vz", "dt", "running", "on_ground",
                             "chassis_pitch", "chassis_roll"]}
    d["name"] = os.path.basename(path)[:-4]
    return d


def axes(p, y, r):
    """Rows: the car's forward, right, up in world (FRotationMatrix)."""
    p, y, r = p / URR, y / URR, r / URR
    sp, cp, sy, cy, sr, cr = np.sin(p), np.cos(p), np.sin(y), np.cos(y), np.sin(r), np.cos(r)
    f = np.stack([cp * cy, cp * sy, sp], -1)
    rt = np.stack([sr * sp * cy - cr * sy, sr * sp * sy + cr * cy, -sr * cp], -1)
    up = np.stack([-(cr * sp * cy + sr * sy), cy * sr - cr * sp * sy, cr * cp], -1)
    return np.stack([f, rt, up], -2)


def simulate(d, p):
    k, c, D = (np.array(p[x]) for x in ("strength", "damping", "max_disp"))
    off = np.array(p["mass_offset"])
    A = axes(d["car_pitch"], d["car_yaw"], d["car_roll"])
    P = np.stack([d["car_x"], d["car_y"], d["car_z"]], -1)
    V = np.stack([d["car_vx"], d["car_vy"], d["car_vz"]], -1)
    dt = np.where(np.isfinite(d["dt"]), d["dt"], 1 / 144)
    anchor = P + np.einsum("tij,i->tj", A, off)
    rel = A[0].T @ np.clip(-c * (A[0] @ V[0]) / k, -D, D)
    vel = V[0].copy()
    out = np.zeros((len(P), 2))
    for t in range(len(P)):
        R = A[t]
        h = min(dt[t], p["max_dt"])
        vel = vel + R.T @ (-k * (R @ rel) - c * (R @ vel)) * h
        rel = rel + vel * h - (anchor[t] - anchor[t - 1] if t else 0)
        dl = np.clip(R @ rel, -D, D)
        rel = R.T @ dl
        n = dl / D
        out[t] = [np.clip(np.trunc(np.dot(p["to_pitch"], n)), -1500, 1500),
                  np.clip(np.trunc(np.dot(p["to_roll"], n)), -400, 400)]
    return out


def errors(ds, p):
    e = []
    for d in ds:
        o = simulate(d, p)
        m = (d["running"] == 1) & np.isfinite(d["chassis_pitch"])
        e.append((o[m, 0] - d["chassis_pitch"][m], o[m, 1] - d["chassis_roll"][m], d["on_ground"][m] == 1))
    return e


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    paths = []
    for a in args:
        paths += sorted(glob.glob(os.path.join(a, "*.csv"))) if os.path.isdir(a) else [a]
    ds = [d for d in (load(f) for f in paths if not f.endswith(".phys.csv")) if d is not None]
    if not ds:
        sys.exit("no recordings with chassis columns")
    p = dict(P)
    if "--fit" in sys.argv:
        from scipy.optimize import least_squares

        keys = [("strength", 1), ("strength", 2), ("damping", 1), ("damping", 2), ("max_disp", 1),
                ("max_disp", 2), ("mass_offset", 0), ("mass_offset", 2), ("to_pitch", 2), ("to_roll", 2)]

        def unpack(x):
            q = {k: list(v) if isinstance(v, list) else v for k, v in P.items()}
            for (k, i), v in zip(keys, x):
                q[k][i] = v
            return q

        def resid(x):
            q = unpack(x)
            return np.concatenate([np.concatenate([ep / 1500, er / 400]) for ep, er, _ in errors(ds, q)])

        x0 = [P[k][i] for k, i in keys]
        p = unpack(least_squares(resid, x0, diff_step=1e-3, max_nfev=80).x)
        print({k: np.round(v, 3) for k, v in p.items()})
    rms = lambda v: np.sqrt(np.mean(v ** 2)) if len(v) else 0.0
    allp, allr = [], []
    for d, (ep, er, g) in zip(ds, errors(ds, p)):
        print(f"{d['name']:32s} pitch {rms(ep):7.1f} roll {rms(er):6.1f}   ground pitch {rms(ep[g]):7.1f} roll {rms(er[g]):6.1f}")
        allp.append(ep)
        allr.append(er)
    print(f"all: pitch rms {rms(np.concatenate(allp)):.1f} roll rms {rms(np.concatenate(allr)):.1f}")


if __name__ == "__main__":
    main()
