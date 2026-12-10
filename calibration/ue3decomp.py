#!/usr/bin/env python3
"""Decompile UnrealScript bytecode dumped by RLCal (`rlcal_script`).

Reads functions.txt, objects.tsv and names.tsv from the dump folder and
prints readable pseudo-UnrealScript for the functions whose full name
contains any of the filters.

Rocket League's UE3 build differs from stock UE3 in a few tokens (found from
the dumped bytecode itself): the unused token range was compacted, so
OutVariable is 0x46, DefaultParameter 0x47, EndOfScript 0x4C; Context
and ClassContext carry an extra leading byte; 0x5E precedes context expressions; 0x2B is a local
variable; extended natives are 0x70-0x7F and single-byte natives start at
0x80.

    calibration/ue3decomp.py <dump-dir> CameraState_Car_TA.Update ...
    calibration/ue3decomp.py <dump-dir> --check      # parse every function, report failures
"""
import struct
import sys
from pathlib import Path

PTR = 8


class Syms:
    def __init__(self, d: Path):
        self.names = {}
        for line in open(d / "names.tsv", encoding="utf-8", errors="replace"):
            i, _, n = line.rstrip("\n").partition("\t")
            if n:
                self.names[int(i)] = n
        self.objs = {}
        self.natives = {}
        for line in open(d / "objects.tsv", encoding="utf-8", errors="replace"):
            f = line.rstrip("\n").split("\t")
            if f[0] == "index" or len(f) < 4:
                continue
            addr = int(f[1], 16)
            self.objs[addr] = (f[2], f[3])
            if f[2] == "Function" and len(f) > 4 and f[4] and int(f[4]) > 0:
                self.natives[int(f[4])] = f[3]

    def obj(self, a):
        if a == 0:
            return "None"
        o = self.objs.get(a)
        return o[1].split(".")[-1] if o else f"<0x{a:x}>"

    def obj_full(self, a):
        o = self.objs.get(a)
        return o[1] if o else f"<0x{a:x}>"

    def name(self, idx, num):
        n = self.names.get(idx, f"<name {idx}>")
        return n if num == 0 else f"{n}_{num - 1}"


OPERATORS = {
    # Core.Object operator natives -> infix symbol (by function short name prefix)
    "Add": "+", "Subtract": "-", "Multiply": "*", "Divide": "/", "Percent": "%",
    "Less": "<", "Greater": ">", "LessEqual": "<=", "GreaterEqual": ">=",
    "EqualEqual": "==", "NotEqual": "!=", "AndAnd": "&&", "OrOr": "||", "XorXor": "^^",
    "Dot": "dot", "Cross": "cross", "Concat": "$", "At": "@",
    "AddEqual": "+=", "SubtractEqual": "-=", "MultiplyEqual": "*=", "DivideEqual": "/=",
    "ComplementEqual": "~=", "And": "&", "Or": "|", "Xor": "^", "LessLess": "<<", "GreaterGreater": ">>",
    "ClockwiseFrom": "ClockwiseFrom",
}
PREFIX = {"Not": "!", "Subtract": "-", "Complement": "~", "AddAdd": "++", "SubtractSubtract": "--"}

CASTS = {
    0x36: "vector(rot)", 0x39: "rotator(vec)", 0x3A: "int(byte)", 0x3B: "bool(byte)", 0x3C: "float(byte)",
    0x3D: "byte(int)", 0x3E: "bool(int)", 0x3F: "float(int)", 0x40: "byte(bool)", 0x41: "int(bool)",
    0x42: "float(bool)", 0x43: "byte(float)", 0x44: "int(float)", 0x45: "bool(float)", 0x46: "interface(obj)",
    0x47: "bool(obj)", 0x48: "bool(name)", 0x49: "byte(string)", 0x4A: "int(string)", 0x4B: "bool(string)",
    0x4C: "float(string)", 0x4D: "vector(string)", 0x4E: "rotator(string)", 0x4F: "bool(vector)",
    0x50: "rotator(vector)", 0x51: "bool(rotator)", 0x52: "string(byte)", 0x53: "string(int)",
    0x54: "string(bool)", 0x55: "string(float)", 0x56: "string(object)", 0x57: "string(name)",
    0x58: "string(vector)", 0x59: "string(rotator)", 0x5A: "string(delegate)", 0x5B: "byte(name)?",
    0x60: "name(string)",
}


class ParseError(Exception):
    pass


class Decoder:
    def __init__(self, code: bytes, syms: Syms):
        self.c = code
        self.p = 0
        self.s = syms

    # -- primitives
    def u8(self):
        if self.p >= len(self.c):
            raise ParseError("eof")
        v = self.c[self.p]
        self.p += 1
        return v

    def u16(self):
        v = struct.unpack_from("<H", self.c, self.p)[0]
        self.p += 2
        return v

    def i32(self):
        v = struct.unpack_from("<i", self.c, self.p)[0]
        self.p += 4
        return v

    def f32(self):
        v = struct.unpack_from("<f", self.c, self.p)[0]
        self.p += 4
        return v

    def ptr(self):
        v = struct.unpack_from("<Q", self.c, self.p)[0]
        self.p += PTR
        return v

    def fname(self):
        idx, num = struct.unpack_from("<ii", self.c, self.p)
        self.p += 8
        return self.s.name(idx, num)

    def zstr(self):
        e = self.c.index(b"\0", self.p)
        v = self.c[self.p:e].decode("latin1")
        self.p = e + 1
        return v

    def zwstr(self):
        out = []
        while True:
            ch = struct.unpack_from("<H", self.c, self.p)[0]
            self.p += 2
            if ch == 0:
                return "".join(out)
            out.append(chr(ch))

    def params(self):
        args = []
        while True:
            if self.c[self.p] == 0x16:
                self.p += 1
                return args
            args.append(self.expr())

    # -- expressions
    def expr(self):
        t = self.u8()
        S = self.s
        # Rocket League: extended natives are 0x70-0x7F, single-byte natives
        # start at 0x80 (stock UE3: 0x60-0x6F and 0x70).
        if t >= 0x70:
            idx = t if t >= 0x80 else ((t & 0x0F) << 8) | self.u8()
            fn = S.natives.get(idx, f"native{idx}")
            args = self.params()
            short = fn.split(".")[-1]
            op = short.split("_")[0]
            if len(args) == 2 and op in OPERATORS:
                return f"({args[0]} {OPERATORS[op]} {args[1]})"
            if len(args) == 1 and op in PREFIX and short.endswith(("PreBool", "PreInt", "PreFloat", "PreVector", "PreByte")) or (len(args) == 1 and short.startswith("Not_")):
                return f"{PREFIX.get(op, op)}{args[0]}"
            return f"{short}({', '.join(args)})"
        if t == 0x00: return S.obj(self.ptr())
        if t == 0x01: return S.obj(self.ptr())
        if t == 0x02: return "default." + S.obj(self.ptr())
        if t == 0x03: return "state." + S.obj(self.ptr())
        if t == 0x04: return f"return {self.expr()}"
        if t == 0x05:
            prop = self.ptr(); size = self.u8()
            return f"switch ({self.expr()})"
        if t == 0x06: return f"goto L{self.u16():04x}"
        if t == 0x07:
            off = self.u16()
            return f"if (!{self.expr()}) goto L{off:04x}"
        if t == 0x08: return "stop"
        if t == 0x09:
            line = self.u16(); dbg = self.u8()
            return f"assert({self.expr()})"
        if t == 0x0A:
            off = self.u16()
            if off == 0xFFFF:
                return "default:"
            return f"case {self.expr()}: (next L{off:04x})"
        if t == 0x0B: return "nothing"
        if t == 0x0C:
            labels = []
            while True:
                n = self.fname(); o = self.i32()
                if n == "None": break
                labels.append(f"{n}=L{o:04x}")
            return "labels " + ", ".join(labels)
        if t == 0x0D: return f"goto {self.expr()}"
        if t == 0x0E:
            self.ptr()
            return self.expr()
        if t == 0x0F:
            a = self.expr(); b = self.expr()
            return f"{a} = {b}"
        if t == 0x10:
            i = self.expr(); a = self.expr()
            return f"{a}[{i}]"
        if t == 0x11:
            parts = [self.expr() for _ in range(5)]
            return f"new({parts[0]}, {parts[1]}, {parts[2]}) {parts[3]}({parts[4]})"
        if t == 0x12:
            self.u8()  # Rocket League: extra flag byte, as in Context
            o = self.expr(); self.u16(); self.ptr(); self.u8()
            return f"{o}.static.{self.expr()}"
        if t == 0x13:
            cls = S.obj(self.ptr())
            return f"class<{cls}>({self.expr()})"
        if t == 0x14:
            a = self.expr(); b = self.expr()
            return f"{a} = {b}"
        if t == 0x15: return "<endparm>"
        if t == 0x16: return "<endparms>"
        if t == 0x17: return "self"
        if t == 0x18:
            self.u16()
            return self.expr()
        if t == 0x19:
            self.u8()  # Rocket League: extra flag byte
            o = self.expr(); self.u16(); self.ptr(); self.u8()
            return f"{o}.{self.expr()}"
        if t == 0x1A:
            i = self.expr(); a = self.expr()
            return f"{a}[{i}]"
        if t == 0x1B:
            n = self.fname()
            return f"{n}({', '.join(self.params())})"
        if t == 0x1C:
            f = S.obj(self.ptr())
            return f"{f}({', '.join(self.params())})"
        if t == 0x1D: return str(self.i32())
        if t == 0x1E: return repr(self.f32())
        if t == 0x1F: return '"' + self.zstr() + '"'
        if t == 0x20: return S.obj_full(self.ptr())
        if t == 0x21: return "'" + self.fname() + "'"
        if t == 0x22: return "rot(%d,%d,%d)" % (self.i32(), self.i32(), self.i32())
        if t == 0x23: return "vect(%g,%g,%g)" % (self.f32(), self.f32(), self.f32())
        if t == 0x24: return str(self.u8())
        if t == 0x25: return "0"
        if t == 0x26: return "1"
        if t == 0x27: return "true"
        if t == 0x28: return "false"
        if t == 0x29: return "nativeparm " + S.obj(self.ptr())
        if t == 0x2A: return "None"
        if t == 0x2B: return self.s.obj(self.ptr())  # RL: local variable (float/struct params)
        if t == 0x2C: return str(self.u8())
        if t == 0x2D: return self.expr()
        if t == 0x2E:
            cls = S.obj(self.ptr())
            return f"{cls}({self.expr()})"
        if t == 0x2F:
            e = self.expr(); off = self.u16()
            return f"foreach {e} (end L{off:04x})"
        if t == 0x30: return "iteratorpop"
        if t == 0x31: return "iteratornext"
        if t in (0x32, 0x33):
            self.ptr(); a = self.expr(); b = self.expr()
            return f"({a} {'==' if t == 0x32 else '!='} {b})"
        if t == 0x34: return '"' + self.zwstr() + '"'
        if t == 0x35:
            m = S.obj(self.ptr()); self.ptr(); self.u8(); self.u8()
            return f"{self.expr()}.{m}"
        if t == 0x36: return f"{self.expr()}.Length"
        if t == 0x37:
            n = self.fname()
            return f"global.{n}({', '.join(self.params())})"
        if t == 0x38:
            ct = self.u8()
            return f"{CASTS.get(ct, f'cast{ct:x}')}({self.expr()})"
        if t == 0x39:
            a = self.expr(); i = self.expr(); n = self.expr()
            return f"{a}.Insert({i}, {n})"
        if t == 0x3A:
            self.ptr()
            return "return"
        if t in (0x3B, 0x3C):
            a = self.expr(); b = self.expr(); self.u8()
            return f"({a} {'==' if t == 0x3B else '!='} {b})"
        if t in (0x3D, 0x3E):
            a = self.expr(); b = self.ptr(); self.u8()
            return f"({a} {'==' if t == 0x3D else '!='} {S.obj(b)})"
        if t == 0x3F: return "EmptyDelegate"
        if t == 0x40:
            a = self.expr(); i = self.expr(); n = self.expr()
            return f"{a}.Remove({i}, {n})"
        if t == 0x41:
            self.i32(); self.i32(); self.i32(); self.u8()
            return "debuginfo"
        if t == 0x42:
            self.u8(); d = S.obj(self.ptr()); n = self.fname()
            return f"{d}({', '.join(self.params())})"
        if t == 0x43:
            n = self.fname(); self.ptr()
            return n
        if t == 0x44:
            a = self.expr(); b = self.expr()
            return f"{a} = {b}"
        if t == 0x45:
            c = self.expr(); self.u16(); a = self.expr(); self.u16(); b = self.expr()
            return f"({c} ? {a} : {b})"
        if t == 0x46: return S.obj(self.ptr())  # OutVariable (RL; stock 0x48)
        if t == 0x47:  # DefaultParameter (RL; stock 0x49)
            self.u16(); e = self.expr(); end = self.u8()
            return f"<default {e}>"
        if t == 0x48: return ""  # EmptyParm
        if t == 0x49:
            n = self.fname()
            return n
        if t == 0x4A: return self.expr()  # InterfaceContext
        if t == 0x4B:
            cls = S.obj(self.ptr())
            return f"{cls}({self.expr()})"
        if t == 0x4C: return "<end>"
        if t == 0x4D:
            a = self.expr(); n = self.expr(); self.u8()
            return f"{a}.Add({n})"
        if t == 0x4E:
            a = self.expr(); self.u16(); it = self.expr(); self.u8()
            return f"{a}.AddItem({it})"
        if t == 0x4F:
            a = self.expr(); self.u16(); it = self.expr(); self.u8()
            return f"{a}.RemoveItem({it})"
        if t == 0x50:
            a = self.expr(); self.u16(); i = self.expr(); it = self.expr(); self.u8()
            return f"{a}.InsertItem({i}, {it})"
        if t == 0x51:
            a = self.expr(); it = self.expr(); has = self.u8(); idx = self.expr(); off = self.u16()
            return f"foreach {a}({it}, {idx}) (end L{off:04x})"
        if t == 0x52:
            a = self.expr(); self.u16(); f = self.expr(); self.u8()
            return f"{a}.Sort({f})"
        if t == 0x53:
            self.u16()
            return "filtereditoronly"
        if t == 0x5E: return self.expr()  # RL: precedes context expressions
        if t == 0x56:  # RL: none-coalescing (a ?? b), with a temp local
            self.ptr(); a = self.expr(); self.u16(); b = self.expr()
            return f"({a} ?? {b})"
        if t == 0x57:  # RL: dynamic array iterator
            self.u8(); a = self.expr(); it = self.expr(); idx = self.expr(); off = self.u16()
            return f"foreach {a}({it}{', ' + idx if idx else ''}) (end L{off:04x})"
        if t == 0x5B:  # RL: cast with a type byte
            ct = self.u8()
            return f"cast{ct:x}({self.expr()})"
        raise ParseError(f"unknown token 0x{t:02x} at {self.p - 1:#x}")


def decompile(code: bytes, syms: Syms, partial=None):
    d = Decoder(code, syms)
    lines = partial if partial is not None else []
    while d.p < len(code):
        at = d.p
        if code[at] == 0x4C:
            d.p += 1
            break
        lines.append((at, d.expr()))
    if d.p != len(code):
        raise ParseError(f"stopped at {d.p:#x} of {len(code):#x}")
    return lines


def read_functions(d: Path):
    cur = None
    for line in open(d / "functions.txt", encoding="utf-8", errors="replace"):
        if line.startswith("FUNCTION "):
            parts = line.split()
            cur = {"addr": parts[1], "name": parts[2], "meta": " ".join(parts[3:]), "locals": [], "code": b""}
        elif line.startswith("  LOCAL ") and cur:
            p = line.split()
            cur["locals"].append(f"{p[3]} {p[2]}" if len(p) > 3 else p[2])
        elif line.startswith("  CODE") and cur:
            h = line[6:].strip()
            cur["code"] = bytes.fromhex(h) if h and len(h) % 2 == 0 else b""
            yield cur
            cur = None


def main():
    d = Path(sys.argv[1]).expanduser()
    args = sys.argv[2:]
    syms = Syms(d)
    funcs = list(read_functions(d))
    if args == ["--check"]:
        ok = bad = 0
        for f in funcs:
            try:
                decompile(f["code"], syms)
                ok += 1
            except (ParseError, struct.error, ValueError, IndexError) as e:
                bad += 1
                if bad <= 15:
                    print(f"FAIL {f['name']}: {e}")
        print(f"{ok} ok, {bad} failed of {len(funcs)}")
        return
    seen = set()
    for f in funcs:
        if not any(a in f["name"] for a in args) or f["name"] in seen:
            continue
        seen.add(f["name"])
        print(f"\n// {f['name']}  [{f['meta']}]")
        if f["locals"]:
            print("//   locals: " + ", ".join(f["locals"]))
        lines = []
        try:
            decompile(f["code"], syms, lines)
        except (ParseError, struct.error, ValueError, IndexError) as e:
            lines.append((-1, f"!! parse error: {e}"))
        for at, s in lines:
            print(f"  L{at:04x}: {s}" if at >= 0 else f"  {s}")


if __name__ == "__main__":
    main()
