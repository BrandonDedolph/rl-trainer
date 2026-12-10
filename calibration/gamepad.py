#!/usr/bin/env python3
"""Virtual Xbox 360 controller (Linux uinput) for measuring the game's stick
processing: deadzone, deadzone shape and how stick axes become car inputs.

RLCal's `manual` segments leave the game's own input alone and record it, and
`rlcal_mark <n>` tags the recorded rows. This script creates the controller,
starts a test, and sweeps stick values, marking each one so recorded output
can be paired with the raw value that produced it.

    calibration/gamepad.py sweep [--test gamepad_sweep] [--hold 0.12]
    calibration/gamepad.py hold LX 0.5 --seconds 5     # manual poke

Needs write access to /dev/uinput (stdlib only: ioctl + struct).
Marks: axis_index * 10 + value, value in [-1, 1]; axis_index from AXES.
"""
import argparse
import fcntl
import os
import struct
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import rcon  # noqa: E402

UI_SET_EVBIT, UI_SET_KEYBIT, UI_SET_ABSBIT = 0x40045564, 0x40045565, 0x40045567
UI_DEV_CREATE, UI_DEV_DESTROY = 0x5501, 0x5502
EV_SYN, EV_KEY, EV_ABS = 0, 1, 3
BUTTONS = [0x130, 0x131, 0x133, 0x134, 0x136, 0x137, 0x13A, 0x13B, 0x13C, 0x13D, 0x13E]
# name -> (evdev code, min, max, sign). Evdev stick Y is down-positive; we
# take +1 as stick up / right, so LY and RY are inverted.
AXES = {
    "LX": (0x00, -32768, 32767, 1),
    "LY": (0x01, -32768, 32767, -1),
    "RX": (0x03, -32768, 32767, 1),
    "RY": (0x04, -32768, 32767, -1),
    "LT": (0x02, 0, 255, 1),
    "RT": (0x05, 0, 255, 1),
}
AXIS_INDEX = {n: i for i, n in enumerate(AXES)}


class Pad:
    def __init__(self, name=b"Microsoft X-Box 360 pad"):
        self.fd = os.open("/dev/uinput", os.O_WRONLY | os.O_NONBLOCK)
        fcntl.ioctl(self.fd, UI_SET_EVBIT, EV_KEY)
        fcntl.ioctl(self.fd, UI_SET_EVBIT, EV_ABS)
        for b in BUTTONS:
            fcntl.ioctl(self.fd, UI_SET_KEYBIT, b)
        absmax, absmin, absfuzz, absflat = [0] * 64, [0] * 64, [0] * 64, [0] * 64
        for code, lo, hi, _ in AXES.values():
            fcntl.ioctl(self.fd, UI_SET_ABSBIT, code)
            absmin[code], absmax[code] = lo, hi
        for code in (0x10, 0x11):  # d-pad hat
            fcntl.ioctl(self.fd, UI_SET_ABSBIT, code)
            absmin[code], absmax[code] = -1, 1
        dev = struct.pack("80sHHHHi", name, 0x03, 0x045E, 0x028E, 0x0114, 0)
        dev += struct.pack("64i", *absmax) + struct.pack("64i", *absmin)
        dev += struct.pack("64i", *absfuzz) + struct.pack("64i", *absflat)
        os.write(self.fd, dev)
        fcntl.ioctl(self.fd, UI_DEV_CREATE)
        self.center()

    def _ev(self, typ, code, value):
        t = time.time()
        os.write(self.fd, struct.pack("llHHi", int(t), int((t % 1) * 1e6), typ, code, value))

    def axis(self, name, v):
        """v in [-1, 1] for sticks, [0, 1] for triggers."""
        code, lo, hi, sign = AXES[name]
        v *= sign
        raw = round(v * hi) if v >= 0 else round(-v * lo)
        if lo == 0:
            raw = round(max(0.0, min(1.0, v)) * hi)
        self._ev(EV_ABS, code, max(lo, min(hi, raw)))
        self._ev(EV_SYN, 0, 0)

    def button(self, code, down):
        self._ev(EV_KEY, code, 1 if down else 0)
        self._ev(EV_SYN, 0, 0)

    def center(self):
        for n in AXES:
            self.axis(n, 0.0)

    def close(self):
        self.center()
        fcntl.ioctl(self.fd, UI_DEV_DESTROY)
        os.close(self.fd)


class Rcon:
    def __init__(self):
        self.ws = rcon.WebSocket("127.0.0.1", int(rcon.cvar("rcon_port")))
        self.ws.send(f"rcon_password {rcon.cvar('rcon_password')}")
        if self.ws.recv(5) != "authyes":
            sys.exit("RCON auth failed")

    def __call__(self, cmd):
        self.ws.send(cmd)
        while self.ws.recv(0.02) is not None:
            pass


def sweep_values():
    """Dense near zero (deadzone edge), coarser elsewhere, both signs."""
    vals = [i / 100 for i in range(0, 101, 1)]
    return sorted(set([0.0] + vals + [-v for v in vals]))


def sweep(args):
    pad = Pad()
    try:
        time.sleep(3.0)  # let the game enumerate the controller
        for _ in range(2):  # a button press makes the game assign the pad to player 1
            pad.button(BUTTONS[0], True)
            time.sleep(0.15)
            pad.button(BUTTONS[0], False)
            time.sleep(0.4)
        r = Rcon()
        r(f"rlcal_run {args.test}")
        time.sleep(args.settle)
        plan = []
        for name in args.axes:
            for v in sweep_values():
                plan.append((name, v))
            plan.append((name, 0.0))
        # diagonals for deadzone shape: left stick at angles, several radii
        if args.diagonals:
            import math
            for deg in range(0, 360, 15):
                for rad in (0.1, 0.2, 0.3, 0.4, 0.5, 0.7, 1.0):
                    plan.append((("L", deg), rad))
        print(f"{len(plan)} steps, {len(plan) * args.hold:.0f}s", flush=True)
        for name, v in plan:
            if isinstance(name, tuple):
                import math
                a = math.radians(name[1])
                pad.axis("LX", v * math.cos(a))
                pad.axis("LY", v * math.sin(a))
                mark = 100 + name[1] + v  # 100 + angle + radius
            else:
                pad.center()
                pad.axis(name, v)
                mark = AXIS_INDEX[name] * 10 + v
            r(f"rlcal_mark {mark:.4f}")
            time.sleep(args.hold)
        pad.center()
        r("rlcal_mark nan")
        print("sweep sent; waiting for the test to end", flush=True)
        while not rcon.status().startswith(("done", "error", "stopped")):
            time.sleep(0.5)
        print(rcon.status())
    finally:
        pad.close()


def hold(args):
    pad = Pad()
    try:
        time.sleep(2.0)
        pad.axis(args.axis, args.value)
        time.sleep(args.seconds)
    finally:
        pad.close()


def main():
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)
    s = sub.add_parser("sweep")
    s.add_argument("--test", default="gamepad_sweep")
    s.add_argument("--axes", nargs="*", default=["LX", "LY", "RT", "LT"])
    s.add_argument("--diagonals", action="store_true")
    s.add_argument("--hold", type=float, default=0.1)
    s.add_argument("--settle", type=float, default=2.5)
    h = sub.add_parser("hold")
    h.add_argument("axis", choices=list(AXES))
    h.add_argument("value", type=float)
    h.add_argument("--seconds", type=float, default=5.0)
    args = ap.parse_args()
    {"sweep": sweep, "hold": hold}[args.cmd](args)


if __name__ == "__main__":
    main()
