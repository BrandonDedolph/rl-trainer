#!/usr/bin/env python3
"""Send console commands to BakkesMod over its RCON websocket (stdlib only).

The password is read from BakkesMod's config.cfg inside the Rocket League
Proton prefix and never printed.

    calibration/rcon.py 'rlcal_ping'
    calibration/rcon.py 'plugin reload rlcal' 'rlcal_run all'
    calibration/rcon.py --wait 'rlcal_run all'   # then poll status.txt until done
"""
import argparse
import base64
import os
import re
import socket
import struct
import sys
import time
from pathlib import Path

PREFIX = Path(os.environ.get(
    "RL_PREFIX",
    Path.home() / ".local/share/com.epicgames.eglv2/compat/compatdata/Sugar/pfx"))
BM = PREFIX / "drive_c/users/steamuser/AppData/Roaming/bakkesmod/bakkesmod"


def cvar(name: str) -> str:
    text = (BM / "cfg/config.cfg").read_text(errors="replace")
    m = re.search(rf'^{re.escape(name)}\s+"([^"]*)"', text, re.M)
    if not m:
        sys.exit(f"{name} not found in config.cfg")
    return m.group(1)


class WebSocket:
    """Minimal RFC 6455 client: text frames only, enough for BakkesMod RCON."""

    def __init__(self, host: str, port: int, timeout: float = 5.0):
        self.sock = socket.create_connection((host, port), timeout=timeout)
        key = base64.b64encode(os.urandom(16)).decode()
        self.sock.sendall((
            f"GET / HTTP/1.1\r\nHost: {host}:{port}\r\nUpgrade: websocket\r\n"
            f"Connection: Upgrade\r\nSec-WebSocket-Key: {key}\r\n"
            "Sec-WebSocket-Version: 13\r\n\r\n").encode())
        resp = b""
        while b"\r\n\r\n" not in resp:
            chunk = self.sock.recv(4096)
            if not chunk:
                raise ConnectionError("closed during handshake")
            resp += chunk
        if b" 101 " not in resp.split(b"\r\n", 1)[0]:
            raise ConnectionError(resp.split(b"\r\n", 1)[0].decode(errors="replace"))
        self.buf = resp.split(b"\r\n\r\n", 1)[1]

    def send(self, text: str):
        data = text.encode()
        head = bytearray([0x81])
        n = len(data)
        if n < 126:
            head.append(0x80 | n)
        elif n < 65536:
            head.append(0x80 | 126)
            head += struct.pack(">H", n)
        else:
            head.append(0x80 | 127)
            head += struct.pack(">Q", n)
        mask = os.urandom(4)
        head += mask
        self.sock.sendall(bytes(head) + bytes(b ^ mask[i % 4] for i, b in enumerate(data)))

    def _read(self, n: int) -> bytes:
        while len(self.buf) < n:
            chunk = self.sock.recv(4096)
            if not chunk:
                raise ConnectionError("closed")
            self.buf += chunk
        out, self.buf = self.buf[:n], self.buf[n:]
        return out

    def recv(self, timeout: float) -> str | None:
        self.sock.settimeout(timeout)
        try:
            b0, b1 = self._read(2)
        except (socket.timeout, TimeoutError):
            return None
        n = b1 & 0x7F
        if n == 126:
            n = struct.unpack(">H", self._read(2))[0]
        elif n == 127:
            n = struct.unpack(">Q", self._read(8))[0]
        payload = self._read(n)
        if b0 & 0x0F == 0x8:
            raise ConnectionError("server closed")
        return payload.decode(errors="replace")


def status() -> str:
    try:
        return (BM / "data/rlcal/status.txt").read_text().strip()
    except FileNotFoundError:
        return "(no status)"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("commands", nargs="+")
    ap.add_argument("--wait", action="store_true", help="poll RLCal status until done/error")
    args = ap.parse_args()

    ws = WebSocket("127.0.0.1", int(cvar("rcon_port")))
    ws.send(f"rcon_password {cvar('rcon_password')}")
    reply = ws.recv(5)
    if reply != "authyes":
        sys.exit(f"RCON auth failed: {reply!r}")
    for cmd in args.commands:
        ws.send(cmd)
        while (msg := ws.recv(0.5)) is not None:
            print(msg)
    if args.wait:
        last = None
        while True:
            s = status()
            if s != last:
                print(s, flush=True)
                last = s
            if s.startswith(("done", "error", "stopped", "idle")) and last is not None and s != "idle":
                break
            time.sleep(0.5)


if __name__ == "__main__":
    main()
