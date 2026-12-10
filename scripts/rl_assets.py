#!/usr/bin/env python3
"""Turn UModel's export of the user's Rocket League packages into the few
glTF files rl-trainer renders. Run by scripts/extract_assets.sh; see its
header for the whole pipeline. Everything this reads and writes is Psyonix
game data: it stays under data/ (gitignored) and is never committed.

    rl_assets.py layout <raw-stadium>                          # list placed meshes (debug)
    rl_assets.py check  <export-dir> <raw-stadium> <cmf-dir>   # alignment check only
    rl_assets.py build  <export-dir> <raw-stadium> <raw-body> <out-dir> [<cmf-dir>]

<export-dir> is `umodel -export -gltf -uncook` output; <raw-stadium> and
<raw-body> are `umodel -rawexports` output for Stadium_P and Body_Octane_SF
(the patched UModel that tools/umodel/build.sh builds); <cmf-dir> is
./collision_meshes/soccar, for the alignment check. <out-dir> receives:

    arena.glb   the standard soccar arena, one mesh per render group
                (floor, markings, walls, goals, stadium...), already placed
                in world space: Bevy axes (x, z, y of Rocket League), uu
    octane.glb  the Octane body, uu, Bevy axes, origin = the car's origin
    wheel.glb   the default wheel, uu, Bevy axes, centred on its hub
    ball.glb    the default ball, uu, Bevy axes, centred
    car.json    the game's wheel settings for the Octane (radius, width, hubs)
                and where its boost comes out (RocketBoost socket, boost mesh)
    report.json mesh bounds and the collision-mesh alignment check

Coordinates: UModel's glTF is (x, z, y) of Unreal's, in metres (uu / 100).
rl-trainer's Bevy world is (x, z, y) of Rocket League's, in uu (see
src/render/mod.rs `to_bevy`), so a glTF position times 100 is already in
Bevy's frame. Map placements are converted to that frame here.
"""
import json
import math
import struct
import sys
from pathlib import Path

try:
    import numpy as np
except ImportError:  # pragma: no cover
    sys.exit("rl_assets.py needs numpy (pacman -S python-numpy / pip install numpy)")

GLTF_TO_UU = 100.0

# ---------------------------------------------------------------------------
# UE3 package tables and tagged properties (from `umodel -rawexports`)
# ---------------------------------------------------------------------------


class Package:
    def __init__(self, d: Path):
        self.names = [l.rstrip("\n").split("\t", 1)[1] for l in open(d / "names.tsv", encoding="utf-8", errors="replace")]
        self.imports = {}
        for l in open(d / "imports.tsv", encoding="utf-8", errors="replace"):
            i, cls, name, outer = l.rstrip("\n").split("\t")
            self.imports[int(i)] = (cls, name, int(outer))
        self.exports = {}
        for l in open(d / "exports.tsv", encoding="utf-8", errors="replace"):
            i, cls, name, outer, off, size = l.rstrip("\n").split("\t")
            self.exports[int(i)] = (cls, name, int(outer), int(off), int(size))
        self.data = open(d / "exports.bin", "rb").read()
        self._props = {}

    def name_of(self, i):
        if i > 0:
            return self.exports[i][1]
        if i < 0:
            return self.imports[i][1]
        return None

    def class_of(self, i):
        if i > 0:
            return self.exports[i][0]
        if i < 0:
            return self.imports[i][0]
        return None

    def outer_of(self, i):
        if i > 0:
            return self.exports[i][2]
        if i < 0:
            return self.imports[i][2]
        return 0

    def full_name(self, i):
        parts = []
        while i:
            parts.append(self.name_of(i))
            i = self.outer_of(i)
        return ".".join(reversed(parts))

    def _fname(self, b, p):
        idx, num = struct.unpack_from("<ii", b, p)
        if not 0 <= idx < len(self.names) or num < 0:
            raise ValueError("bad name")
        n = self.names[idx]
        return (n if num == 0 else f"{n}_{num - 1}"), p + 8

    def _parse(self, b, p):
        props = {}
        while p < len(b):
            name, p = self._fname(b, p)
            if name == "None":
                return props
            typ, p = self._fname(b, p)
            size, aidx = struct.unpack_from("<ii", b, p)
            p += 8
            if size < 0 or p + size > len(b):
                raise ValueError("bad size")
            extra = None
            if typ == "StructProperty":
                extra, p = self._fname(b, p)
            elif typ == "BoolProperty":
                extra = bool(b[p])
                p += 1
            elif typ == "ByteProperty":
                extra, p = self._fname(b, p)
            props[(name, aidx)] = (typ, extra, b[p : p + size])
            p += size
        raise ValueError("no terminator")

    def props(self, i):
        """Tagged properties of export i: {(name, index): (type, extra, bytes)}.

        The property block starts after a NetIndex and, for actors with
        script state, a variable-size state frame, so find the first offset
        that parses cleanly to the terminating None."""
        if i in self._props:
            return self._props[i]
        _, _, _, off, size = self.exports[i]
        b = self.data[off : off + size]
        result = {}
        for start in range(4, min(len(b), 128)):
            try:
                result = self._parse(b, start)
                break
            except (ValueError, struct.error, IndexError):
                continue
        self._props[i] = result
        return result

    # typed getters
    def obj(self, props, name, idx=0):
        v = props.get((name, idx))
        return struct.unpack("<i", v[2])[0] if v and v[0] == "ObjectProperty" else 0

    def vec(self, props, name, default):
        v = props.get((name, 0))
        return struct.unpack("<fff", v[2]) if v and v[0] == "StructProperty" and len(v[2]) == 12 else default

    def rot(self, props, name):
        v = props.get((name, 0))
        return struct.unpack("<iii", v[2]) if v and v[0] == "StructProperty" and len(v[2]) == 12 else (0, 0, 0)

    def flt(self, props, name, default):
        v = props.get((name, 0))
        return struct.unpack("<f", v[2])[0] if v and v[0] == "FloatProperty" else default

    def boolean(self, props, name, default=False):
        v = props.get((name, 0))
        return v[1] if v and v[0] == "BoolProperty" else default

    def obj_array(self, props, name):
        v = props.get((name, 0))
        if not v or v[0] != "ArrayProperty":
            return []
        n = struct.unpack_from("<i", v[2])[0]
        if len(v[2]) != 4 + 4 * n:
            return []
        return list(struct.unpack_from(f"<{n}i", v[2], 4))


# ---------------------------------------------------------------------------
# Unreal transforms (row vectors: v' = v * M), as UE3 builds them
# ---------------------------------------------------------------------------


def rotation_matrix(pitch, yaw, roll):
    """FRotationMatrix: rotator units are 65536 per turn."""
    k = 2 * math.pi / 65536
    sp, cp = math.sin(pitch * k), math.cos(pitch * k)
    sy, cy = math.sin(yaw * k), math.cos(yaw * k)
    sr, cr = math.sin(roll * k), math.cos(roll * k)
    m = np.identity(4)
    m[0, :3] = [cp * cy, cp * sy, sp]
    m[1, :3] = [sr * sp * cy - cr * sy, sr * sp * sy + cr * cy, -sr * cp]
    m[2, :3] = [-(cr * sp * cy + sr * sy), cy * sr - cr * sp * sy, cr * cp]
    return m


def scale_matrix(s):
    m = np.identity(4)
    m[0, 0], m[1, 1], m[2, 2] = s
    return m


def translation_matrix(t):
    m = np.identity(4)
    m[3, :3] = t
    return m


# Unreal (x, y, z) <-> Bevy/glTF axes (x, z, y): a swap of y and z.
SWAP = np.array([[1, 0, 0, 0], [0, 0, 1, 0], [0, 1, 0, 0], [0, 0, 0, 1]], dtype=float)


# ---------------------------------------------------------------------------
# Placements in Stadium_P
# ---------------------------------------------------------------------------

ACTOR_CLASSES = {
    "StaticMeshActor",
    "StaticMeshCollectionActor",
    "DynamicMeshActor_TA",
    "DecalBlockingActor_TA",
    "InterpActor",
    "KActor",
}


def actor_matrix(pkg, actor):
    if actor <= 0 or pkg.class_of(actor) == "StaticMeshCollectionActor":
        return np.identity(4)  # its components carry world transforms
    p = pkg.props(actor)
    draw = pkg.flt(p, "DrawScale", 1.0)
    s3 = pkg.vec(p, "DrawScale3D", (1.0, 1.0, 1.0))
    prepivot = pkg.vec(p, "PrePivot", (0.0, 0.0, 0.0))
    return (
        translation_matrix([-c for c in prepivot])
        @ scale_matrix([draw * c for c in s3])
        @ rotation_matrix(*pkg.rot(p, "Rotation"))
        @ translation_matrix(pkg.vec(p, "Location", (0.0, 0.0, 0.0)))
    )


def placements(pkg):
    """Every StaticMeshComponent that names its mesh and belongs to a placed
    actor: (mesh full name, material overrides, 4x4 Unreal matrix, info)."""
    out = []
    for i, (cls, name, outer, _, _) in pkg.exports.items():
        if cls != "StaticMeshComponent":
            continue
        actor = outer
        if pkg.class_of(actor) not in ACTOR_CLASSES:
            continue
        p = pkg.props(i)
        mesh = pkg.obj(p, "StaticMesh")
        if not mesh:
            continue
        hidden = pkg.boolean(p, "HiddenGame") or pkg.boolean(pkg.props(actor), "bHidden")
        scale = pkg.flt(p, "Scale", 1.0)
        s3 = pkg.vec(p, "Scale3D", (1.0, 1.0, 1.0))
        local = (
            scale_matrix([scale * c for c in s3])
            @ rotation_matrix(*pkg.rot(p, "Rotation"))
            @ translation_matrix(pkg.vec(p, "Translation", (0.0, 0.0, 0.0)))
        )
        mats = [pkg.full_name(m) if m else "" for m in pkg.obj_array(p, "Materials")]
        out.append(
            {
                "mesh": pkg.full_name(mesh),
                "mesh_name": pkg.name_of(mesh),
                "materials": mats,
                "matrix": local @ actor_matrix(pkg, actor),
                "hidden": hidden,
                "actor": pkg.full_name(actor),
                "actor_class": pkg.class_of(actor),
            }
        )
    return out


# ---------------------------------------------------------------------------
# glTF in (UModel's files) and out (our .glb)
# ---------------------------------------------------------------------------

COMPONENT = {5120: np.int8, 5121: np.uint8, 5122: np.int16, 5123: np.uint16, 5125: np.uint32, 5126: np.float32}
WIDTH = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT4": 16}


class Prim:
    """One glTF primitive: positions/normals (glTF frame, metres), uv0, triangles."""

    def __init__(self, pos, nrm, uv, idx, joints=None, weights=None):
        self.pos, self.nrm, self.uv, self.idx = pos, nrm, uv, idx
        self.joints, self.weights = joints, weights


def read_gltf(path: Path):
    """Returns (list of (mesh name, [Prim per section]), gltf json, binary)."""
    g = json.loads(path.read_text())
    blob = (path.parent / g["buffers"][0]["uri"]).read_bytes()

    def acc(i):
        a = g["accessors"][i]
        v = g["bufferViews"][a["bufferView"]]
        dt = COMPONENT[a["componentType"]]
        n = a["count"] * WIDTH[a["type"]]
        off = v.get("byteOffset", 0) + a.get("byteOffset", 0)
        arr = np.frombuffer(blob, dtype=dt, count=n, offset=off)
        return arr.reshape(a["count"], WIDTH[a["type"]]) if WIDTH[a["type"]] > 1 else arr

    meshes = []
    for m in g["meshes"]:
        prims = []
        for p in m["primitives"]:
            at = p["attributes"]
            pos = acc(at["POSITION"]).astype(np.float64)
            nrm = acc(at["NORMAL"]).astype(np.float64) if "NORMAL" in at else None
            uv = acc(at["TEXCOORD_0"]).astype(np.float32) if "TEXCOORD_0" in at else None
            idx = acc(p["indices"]).astype(np.uint32).reshape(-1, 3)
            joints = acc(at["JOINTS_0"]) if "JOINTS_0" in at else None
            weights = acc(at["WEIGHTS_0"]) if "WEIGHTS_0" in at else None
            prims.append(Prim(pos, nrm, uv, idx, joints, weights))
        meshes.append((m.get("name", ""), prims))
    return meshes, g, blob


def merge(prims):
    """Concatenate primitives into one."""
    pos, nrm, uv, idx, base = [], [], [], [], 0
    for p in prims:
        pos.append(p.pos)
        nrm.append(p.nrm if p.nrm is not None else np.zeros_like(p.pos))
        uv.append(p.uv if p.uv is not None else np.zeros((len(p.pos), 2), np.float32))
        idx.append(p.idx + base)
        base += len(p.pos)
    if not pos:
        return None
    return Prim(np.concatenate(pos), np.concatenate(nrm), np.concatenate(uv), np.concatenate(idx))


def transform(prim, m_bevy):
    """Apply a 4x4 row-vector matrix (Bevy axes, uu) to a primitive in glTF metres."""
    pos = np.hstack([prim.pos * GLTF_TO_UU, np.ones((len(prim.pos), 1))]) @ m_bevy
    lin = m_bevy[:3, :3]
    nrm = None
    if prim.nrm is not None:
        nrm = prim.nrm @ np.linalg.inv(lin).T
        nrm /= np.maximum(np.linalg.norm(nrm, axis=1, keepdims=True), 1e-12)
    idx = prim.idx
    if np.linalg.det(lin) < 0:  # mirrored placement: keep faces pointing out
        idx = idx[:, [0, 2, 1]]
    return Prim(pos[:, :3], nrm, prim.uv, idx)


def write_glb(path: Path, meshes):
    """meshes: list of (name, Prim). One node per mesh, no materials (the app
    assigns its own), positions in Bevy axes and uu."""
    bin_parts, views, accessors, gmeshes, nodes = [], [], [], [], []
    offset = 0

    def add(arr, target, typ, ctype, minmax=False):
        nonlocal offset
        data = np.ascontiguousarray(arr).tobytes()
        pad = (-len(data)) % 4
        views.append({"buffer": 0, "byteOffset": offset, "byteLength": len(data), "target": target})
        bin_parts.append(data + b"\0" * pad)
        offset += len(data) + pad
        a = {"bufferView": len(views) - 1, "componentType": ctype, "count": len(arr), "type": typ}
        if minmax:
            a["min"] = [float(x) for x in arr.min(axis=0)]
            a["max"] = [float(x) for x in arr.max(axis=0)]
        accessors.append(a)
        return len(accessors) - 1

    for name, p in meshes:
        if p is None or len(p.idx) == 0:
            continue
        attrs = {"POSITION": add(p.pos.astype(np.float32), 34962, "VEC3", 5126, True)}
        if p.nrm is not None:
            attrs["NORMAL"] = add(p.nrm.astype(np.float32), 34962, "VEC3", 5126)
        if p.uv is not None:
            attrs["TEXCOORD_0"] = add(p.uv.astype(np.float32), 34962, "VEC2", 5126)
        ind = add(p.idx.astype(np.uint32).reshape(-1), 34963, "SCALAR", 5125)
        gmeshes.append({"name": name, "primitives": [{"attributes": attrs, "indices": ind}]})
        nodes.append({"name": name, "mesh": len(gmeshes) - 1})
    blob = b"".join(bin_parts)
    doc = {
        "asset": {"version": "2.0", "generator": "rl-trainer scripts/rl_assets.py"},
        "scene": 0,
        "scenes": [{"nodes": list(range(len(nodes)))}],
        "nodes": nodes,
        "meshes": gmeshes,
        "buffers": [{"byteLength": len(blob)}],
        "bufferViews": views,
        "accessors": accessors,
    }
    js = json.dumps(doc, separators=(",", ":")).encode()
    js += b" " * ((-len(js)) % 4)
    out = struct.pack("<III", 0x46546C67, 2, 12 + 8 + len(js) + 8 + len(blob))
    out += struct.pack("<II", len(js), 0x4E4F534A) + js
    out += struct.pack("<II", len(blob), 0x004E4942) + blob
    path.write_bytes(out)


def bounds(prim):
    return {"min": [round(float(x), 2) for x in prim.pos.min(axis=0)], "max": [round(float(x), 2) for x in prim.pos.max(axis=0)]}


def find_mesh(export_dir: Path, full_name: str):
    """UModel -uncook writes <top package>/StaticMesh3/<name>.gltf."""
    parts = full_name.split(".")
    p = export_dir / parts[0] / "StaticMesh3" / f"{parts[-1]}.gltf"
    if p.exists():
        return p
    hits = sorted(export_dir.glob(f"**/{parts[-1]}.gltf"))
    return hits[0] if hits else None


_mesh_cache = {}


def placed(export_dir: Path, pl):
    """A placement's sections, transformed into the Bevy world (uu)."""
    path = find_mesh(export_dir, pl["mesh"])
    if path is None:
        return None
    if path not in _mesh_cache:
        _mesh_cache[path] = read_gltf(path)[0][0][1]
    m = SWAP @ pl["matrix"] @ SWAP
    return [transform(prim, m) for prim in _mesh_cache[path]]


def read_cmf(path: Path):
    b = path.read_bytes()
    nt, nv = struct.unpack_from("<ii", b)
    tris = np.frombuffer(b, np.int32, nt * 3, 8).reshape(-1, 3)
    verts = np.frombuffer(b, np.float32, nv * 3, 8 + nt * 12).reshape(-1, 3).astype(np.float64)
    return tris, verts


def check_collision(export_dir: Path, pkg, cmf_dir: Path):
    """Place the game's own collision meshes with the parsed layout and
    measure how far they are from RocketSim's dumped .cmf files: proves the
    layout parser and the axis/unit conversion (BT = uu / 50)."""
    ours = []
    for pl in placements(pkg):
        if pl["mesh"].startswith("FieldCollision_Standard."):
            secs = placed(export_dir, pl)
            if secs:
                ours.extend(p.pos for p in secs)
    if not ours:
        return None
    ours = np.concatenate(ours)
    theirs = np.concatenate([read_cmf(f)[1] for f in sorted(cmf_dir.glob("*.cmf"))])
    theirs = theirs[:, [0, 2, 1]] * 50.0  # RocketSim (x, y, z) BT -> Bevy (x, z, y) uu
    # Nearest-vertex distance through a coarse hash grid.
    cell = 64.0
    grid = {}
    for i, k in enumerate(map(tuple, np.floor(theirs / cell).astype(int))):
        grid.setdefault(k, []).append(i)
    dists = []
    for v in ours:
        c = np.floor(v / cell).astype(int)
        best = math.inf
        for dx in (-1, 0, 1):
            for dy in (-1, 0, 1):
                for dz in (-1, 0, 1):
                    for j in grid.get((c[0] + dx, c[1] + dy, c[2] + dz), ()):
                        best = min(best, float(np.sum((theirs[j] - v) ** 2)))
        dists.append(math.sqrt(best))
    d = np.array(dists)
    return {
        "vertices": int(len(d)),
        "median_uu": round(float(np.median(d)), 3),
        "p99_uu": round(float(np.percentile(d, 99)), 3),
        "max_uu": round(float(d.max()), 3),
        "ours_min": [round(float(x), 1) for x in ours.min(axis=0)],
        "ours_max": [round(float(x), 1) for x in ours.max(axis=0)],
        "cmf_min": [round(float(x), 1) for x in theirs.min(axis=0)],
        "cmf_max": [round(float(x), 1) for x in theirs.max(axis=0)],
    }


# ---------------------------------------------------------------------------
# Arena: which placed sections to draw, and in which render group
# ---------------------------------------------------------------------------

# Render groups written to arena.glb (the app gives each its own material):
#   floor, floor_dark, lines, floor_trim, boost   opaque, on the floor
#   glass, glass_blue, glass_orange       see-through walls/ceiling ([arena] wall_alpha)
#   frame, glow_blue, glow_orange         see-through wall frames ([arena] edge_alpha)
#   stadium, crowd                        the stands outside the field (opaque)

# Meshes left out: effects, sky, far city, and props of other arena variants.
SKIP_PREFIXES = (
    "FX_General.", "FX_Lighting.", "Proto_World01.", "City.", "Trees.", "Classy.", "TrainStation_Assets.",
    "Adverts.Meshes.Billboard", "Park_Assets.Meshes.Park_Banner", "Park_Assets.Park_Banner",
    "Stadium_Assets.", "FieldCollision_Standard.", "CollisionMeshes.",
)
SKIP_MESHES = {
    "FF_Side", "FF_Goal", "FF_Roof",  # flat Beach net-fence planes; FFCage_Full is the real force field
    "FogMesh_01", "Stadium_LightCones", "Stadium_Lights", "Stadium_Glass", "Stadium_Glass_02",
    "Stadium_Base_Glass", "Stadium_TVStrips", "Stadium_TVStrips_02", "CrowdSpawnerMesh",
}
STADIUM_MESHES = {
    "Stadium_Base", "Stadium_Base_Outer", "Stadium_Base_Seats", "Stadium_Top", "Stadium_Trim",
    "Stadium_Supports", "Stadium_GlassSupports", "Stadium_HandRail",
}
# A triangle counts as floor (opaque) when it faces up and stays this low,
# the same rule the placeholder arena uses for the collision meshes.
FLOOR_MAX_HEIGHT = 40.0
FLOOR_MIN_NORMAL_Y = 0.95


def section_group(mesh_name, material):
    """Render group for one mesh section."""
    m = material.split(".")[-1]
    if mesh_name in STADIUM_MESHES:
        return "stadium"
    if mesh_name.startswith("Crowd_"):
        return "crowd"
    if "Grass_Base" in m:
        return "floor"
    if "Reflective_Floor" in m:
        return "floor_dark"
    if "PaintedLine" in m:
        return "lines"
    if "BoostPad" in m:
        return "boost"
    if "HexGlass" in m:
        return "glass_team"
    if "TrimLight_Glow" in m or "GoalGenerator" in m:
        return "glow_team"
    if any(k in m for k in ("ForceField", "CrossHatched", "SeeThru", "Advert", "4x1_", "NetFence")):
        return "glass"
    return "frame"


def split_section(group, prim):
    """Split a placed section into final groups: team colour by side of the
    field (blue goal at -Y in Rocket League = -z in Bevy), and the flat,
    low parts of wall frames into the opaque floor trim."""
    out = {}
    tri = prim.pos[prim.idx]  # (n, 3, 3)
    centre_z = tri[:, :, 2].mean(axis=1)
    if group in ("glass_team", "glow_team"):
        base = group.split("_")[0]
        for name, sel in ((f"{base}_blue", centre_z < 0), (f"{base}_orange", centre_z >= 0)):
            if sel.any():
                out[name] = prim.idx[sel]
        return out
    if group == "frame":
        n = np.cross(tri[:, 1] - tri[:, 0], tri[:, 2] - tri[:, 0])
        n /= np.maximum(np.linalg.norm(n, axis=1, keepdims=True), 1e-12)
        flat = (np.abs(n[:, 1]) >= FLOOR_MIN_NORMAL_Y) & (tri[:, :, 1].max(axis=1) < FLOOR_MAX_HEIGHT)
        for name, sel in (("floor_trim", flat), ("frame", ~flat)):
            if sel.any():
                out[name] = prim.idx[sel]
        return out
    out[group] = prim.idx
    return out


def build_arena(export_dir: Path, pkg):
    groups = {}
    for pl in placements(pkg):
        if pl["hidden"] or pl["mesh"].startswith(SKIP_PREFIXES) or pl["mesh_name"] in SKIP_MESHES:
            continue
        secs = placed(export_dir, pl)
        if secs is None:
            print(f"  (no export for {pl['mesh']})")
            continue
        for i, prim in enumerate(secs):
            mat = pl["materials"][i] if i < len(pl["materials"]) else ""
            group = section_group(pl["mesh_name"], mat)
            for name, idx in split_section(group, prim).items():
                groups.setdefault(name, []).append(Prim(prim.pos, prim.nrm, prim.uv, idx))
    out = []
    for name in sorted(groups):
        merged = merge(groups[name])
        # Drop vertices no triangle uses (split sections share their vertex arrays).
        used = np.unique(merged.idx)
        remap = np.full(len(merged.pos), -1, np.int64)
        remap[used] = np.arange(len(used))
        out.append((name, Prim(merged.pos[used], merged.nrm[used], merged.uv[used], remap[merged.idx].astype(np.uint32))))
    return out


# ---------------------------------------------------------------------------
# Car, wheel, ball
# ---------------------------------------------------------------------------


def struct_floats(pkg, export, prop):
    """Float members of a tagged struct property (e.g. FrontAxle)."""
    v = pkg.props(export).get((prop, 0))
    out = {}
    if not v or v[0] != "StructProperty":
        return out
    b, p = v[2], 0
    try:
        while p < len(b):
            name, p = pkg._fname(b, p)
            if name == "None":
                break
            typ, p = pkg._fname(b, p)
            size = struct.unpack_from("<i", b, p)[0]
            p += 8
            if typ == "FloatProperty":
                out[name] = struct.unpack_from("<f", b, p)[0]
            p += size
    except (ValueError, struct.error):
        pass
    return out


def body_info(raw_body: Path):
    """The Octane's product asset: which skeletal mesh the game uses and the
    per-axle wheel settings (WheelMeshRadius, WheelWidth, WheelMeshOffsetSide)."""
    pkg = Package(raw_body)
    for i, (cls, name, *_rest) in pkg.exports.items():
        if cls == "ProductAsset_Body_TA" and name == "Body_Octane":
            p = pkg.props(i)
            return {
                "mesh": pkg.full_name(pkg.obj(p, "Mesh")),
                "front_axle": struct_floats(pkg, i, "FrontAxle"),
                "back_axle": struct_floats(pkg, i, "BackAxle"),
            }
    return {}


def boost_socket(raw_body: Path, mesh_name: str, gltf_doc, export_dir: Path):
    """Where the default boost attaches on this body: the skeletal mesh's
    `RocketBoost` socket (Bevy car frame, uu), plus the bounds of the body's
    boost mesh (`Octane_Boost`, the flame the game draws there) if exported.
    None if the socket isn't found."""
    pkg = Package(raw_body)
    names = {n.get("name"): n for n in gltf_doc["nodes"]}

    def name_prop(p, key):
        v = p.get((key, 0))
        return pkg._fname(v[2], 0)[0] if v and v[0] == "NameProperty" else None

    for i, (cls, *_rest) in pkg.exports.items():
        if cls != "SkeletalMeshSocket" or not pkg.full_name(pkg.outer_of(i)).endswith(mesh_name):
            continue
        p = pkg.props(i)
        if name_prop(p, "SocketName") != "RocketBoost":
            continue
        bone = name_prop(p, "BoneName")
        node = names.get(bone)
        # Every socket on these bodies hangs off chassis_jnt, which sits at
        # the origin unrotated; anything else would need the bone's transform.
        if node is None or any(abs(a) > 1e-4 for a in node.get("translation", [0, 0, 0])) or any(
            abs(a - b) > 1e-4 for a, b in zip(node.get("rotation", [0, 0, 0, 1]), [0, 0, 0, 1])
        ):
            print(f"RocketBoost socket on {bone}: bone not at the origin, skipped")
            return None
        x, y, z = pkg.vec(p, "RelativeLocation", (0.0, 0.0, 0.0))
        out = {"socket": "RocketBoost", "bone": bone, "pos": [round(v, 2) for v in (x, z, y)]}
        mesh = next(export_dir.glob("**/Octane_Boost.gltf"), None)
        if mesh:
            prims = [Prim(pr.pos * GLTF_TO_UU, pr.nrm, pr.uv, pr.idx) for pr in read_gltf(mesh)[0][0][1]]
            out["mesh"] = {"name": "Octane_Boost", **bounds(merge(prims))}
        return out
    return None


def skeleton_hubs(gltf_doc):
    """Positions (Bevy car frame: x forward, y up, z right; uu) of the four
    *_Disc_jnt joints: where the game puts the wheel hubs on this body."""
    nodes = gltf_doc["nodes"]
    parent = {}
    for i, n in enumerate(nodes):
        for c in n.get("children", []):
            parent[c] = i

    def world(i):
        t = np.zeros(3)
        while i is not None:
            n = nodes[i]
            x, y, z, w = n.get("rotation", [0, 0, 0, 1])
            r = np.array([
                [1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
                [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
                [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)],
            ])
            t = r @ t + np.array(n.get("translation", [0, 0, 0]))
            i = parent.get(i)
        return t * GLTF_TO_UU

    return {
        n["name"][:2]: [round(float(c), 2) for c in world(i)]
        for i, n in enumerate(nodes)
        if n.get("name", "").endswith("_Disc_jnt")
    }


def cmd_build(export_dir, raw_stadium, raw_body, out_dir, cmf_dir=None):
    export_dir, out_dir = Path(export_dir), Path(out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    report = {}

    pkg = Package(Path(raw_stadium))
    arena = build_arena(export_dir, pkg)
    write_glb(out_dir / "arena.glb", arena)
    report["arena"] = {name: {"triangles": int(len(p.idx)), **bounds(p)} for name, p in arena}
    print(f"arena.glb: {sum(len(p.idx) for _, p in arena)} triangles in {len(arena)} groups")

    body = body_info(Path(raw_body))
    report["octane_asset"] = body
    mesh_name = body.get("mesh", "Body_Octane_Premium.Body_Octane_PremiumSkin_SK").split(".")[-1]
    car_path = next(export_dir.glob(f"**/{mesh_name}.gltf"))
    meshes, doc, _ = read_gltf(car_path)
    mats = [m.get("name", "") for m in doc.get("materials", [])]
    car = []
    for i, prim in enumerate(meshes[0][1]):
        name = "chassis" if i < len(mats) and "Chassis" in mats[i] else "body"
        car.append((name, Prim(prim.pos * GLTF_TO_UU, prim.nrm, prim.uv, prim.idx)))
    write_glb(out_dir / "octane.glb", car)
    report["octane"] = {name: {"triangles": int(len(p.idx)), **bounds(p)} for name, p in car}
    report["octane_hubs"] = skeleton_hubs(doc)
    report["octane_boost"] = boost_socket(Path(raw_body), mesh_name, doc, export_dir)

    wheel = read_gltf(next(export_dir.glob("**/WHEEL_Star_SM.gltf")))[0][0][1][0]
    wheel = Prim(wheel.pos * GLTF_TO_UU, wheel.nrm, wheel.uv, wheel.idx)
    write_glb(out_dir / "wheel.glb", [("wheel", wheel)])
    report["wheel"] = {"triangles": int(len(wheel.idx)), **bounds(wheel)}

    ball_path = next(export_dir.glob("**/Ball_DefaultBall00.gltf"), None)
    if ball_path:
        ball = read_gltf(ball_path)[0][0][1][0]
        ball = Prim(ball.pos * GLTF_TO_UU, ball.nrm, ball.uv, ball.idx)
        write_glb(out_dir / "ball.glb", [("ball", ball)])
        report["ball"] = {"triangles": int(len(ball.idx)), **bounds(ball)}

    # Besides the meshes, the app reads the game's wheel settings for this body.
    car_json = {
        "front_axle": body.get("front_axle", {}),
        "back_axle": body.get("back_axle", {}),
        "hubs": report["octane_hubs"],
        "wheel_mesh": report["wheel"],
    }
    if report["octane_boost"]:
        car_json["boost"] = report["octane_boost"]
    (out_dir / "car.json").write_text(json.dumps(car_json, indent=1))

    if cmf_dir and Path(cmf_dir).is_dir():
        report["collision_check"] = check_collision(export_dir, pkg, Path(cmf_dir))
        print(f"collision check: {report['collision_check']}")
    (out_dir / "report.json").write_text(json.dumps(report, indent=1))
    print(f"wrote {out_dir}: arena/octane/wheel/ball .glb, car.json, report.json")


def cmd_layout(raw):
    pkg = Package(Path(raw))
    rows = {}
    for pl in placements(pkg):
        key = (pl["mesh"], pl["hidden"])
        r = rows.setdefault(key, [0, set(), set()])
        r[0] += 1
        r[1].update(m for m in pl["materials"] if m)
        r[2].add(pl["actor_class"])
    for (mesh, hidden), (n, mats, classes) in sorted(rows.items()):
        print(f"{'H' if hidden else ' '} {n:3d} {mesh:70s} {','.join(sorted(classes))} {' '.join(sorted(mats))}")


if __name__ == "__main__":
    if len(sys.argv) >= 3 and sys.argv[1] == "layout":
        cmd_layout(sys.argv[2])
    elif len(sys.argv) in (6, 7) and sys.argv[1] == "build":
        cmd_build(*sys.argv[2:])
    elif len(sys.argv) == 5 and sys.argv[1] == "check":
        print(json.dumps(check_collision(Path(sys.argv[2]), Package(Path(sys.argv[3])), Path(sys.argv[4])), indent=1))
    else:
        sys.exit(__doc__)
