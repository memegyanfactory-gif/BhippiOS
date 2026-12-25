"""Packs MakeHuman's CC0 character data into crates/bhippi-character/
data/human.bin for `character_make` (engine plan G3.42).

    python tools/library/makehuman.py <makehuman checkout>/makehuman/data

Only data under LICENSE.ASSETS.md (CC0) is read: base.obj, the .target
files and the default skeleton with its weights, each of which says so itself. None of the program's code is used.
Adults only: no child or baby shapes, and none of the intimate ones.

Layout, little endian, zlib: "BHUMAN1\\0"; u32 n, n x 3 f32 points
(decimetres, Y up, front +Z); u32 n, n x 2 f32 UVs; u32 groups: name, u32 n,
n x 4 x (u16 point, u16 uv); u32 shapes: name, f32 step, u32 n, n u16 point
steps, then n i16 for x, for y and for z; u32 bones, parents first: name,
i16 parent, then the points its head and its tail lie amid, each u16 n and
n u16; then for every point 4 u8 bones and 4 u8 weights that sum to 255. A
name is u8 length and ASCII.
"""
import json
import re
import struct
import sys
import zlib
from array import array
from pathlib import Path

OUT = Path(__file__).parents[2] / "crates/bhippi-character/data/human.bin"
FREE = "explicitly released as CC0"
# Two tenths of a millimetre for bodies, a fiftieth for faces.
COARSE, FINE = 0.002, 0.0004
FACE = ["head", "forehead", "eyebrows", "eyes", "nose", "mouth", "cheek", "chin", "ears", "neck"]
BODY = ["torso", "hip", "stomach", "armslegs"]


def packed(kind, values):
    a = array(kind, values)
    if sys.byteorder == "big":
        a.byteswap()
    return a.tobytes()


def name_of(text):
    return struct.pack("<B", len(text)) + text.encode("ascii")


def deltas(path):
    text = path.read_text(encoding="utf8")
    assert FREE in text, path
    out = {}
    for line in text.splitlines():
        if line.strip() and not line.startswith("#"):
            i, x, y, z = line.split()
            out[int(i)] = (float(x), float(y), float(z))
    return out


def shape(name, moves, step):
    rows = []
    for i in sorted(moves):
        q = tuple(round(v / step) for v in moves[i])
        if any(q):
            assert all(abs(v) < 32768 for v in q), name
            rows.append((i, q))
    before, steps = 0, []
    for i, _ in rows:
        steps.append(i - before)
        before = i
    body = packed("H", steps) + b"".join(packed("h", [q[k] for _, q in rows]) for k in range(3))
    return name_of(name) + struct.pack("<fI", step, len(rows)) + body


def skeleton(data, count):
    rig = json.loads((data / "rigs/default.mhskel").read_text(encoding="utf8"))
    held = json.loads((data / "rigs/default_weights.mhw").read_text(encoding="utf8"))
    assert rig["license"] == held["license"] == "CC0"
    bones, joints = rig["bones"], rig["joints"]
    # Those two hang with the chest.
    drop = {n: b["parent"] for n, b in bones.items() if n.startswith("breast")}
    order = []

    def visit(parent):
        for n in sorted(b for b in bones if bones[b]["parent"] == parent and b not in drop):
            order.append(n)
            visit(n)

    visit(None)
    index = {n: i for i, n in enumerate(order)}
    out = struct.pack("<I", len(order))
    for n in order:
        b = bones[n]
        out += name_of(n) + struct.pack("<h", index.get(b["parent"], -1))
        for end in ("head", "tail"):
            ids = joints[b[end]]
            out += struct.pack("<H", len(ids)) + packed("H", ids)
    shares = [{} for _ in range(count)]
    for n, points in held["weights"].items():
        i = index[drop.get(n, n)]
        for p, w in points:
            shares[p][i] = shares[p].get(i, 0) + w
    who, much = [], []
    for s in shares:
        best = sorted(s.items(), key=lambda x: -x[1])[:4] or [(index["head"], 1)]
        total = sum(w for _, w in best)
        q = [round(w / total * 255) for _, w in best]
        q[0] += 255 - sum(q)
        who += [i for i, _ in best] + [0] * (4 - len(best))
        much += q + [0] * (4 - len(best))
    return out + packed("B", who) + packed("B", much)


def main():
    data = Path(sys.argv[1])
    obj = (data / "3dobjs/base.obj").read_text(encoding="utf8")
    assert FREE in obj
    points, uvs, groups, now = [], [], {}, None
    for line in obj.splitlines():
        w = line.split()
        if not w:
            continue
        if w[0] == "v":
            points += map(float, w[1:4])
        elif w[0] == "vt":
            uvs += map(float, w[1:3])
        elif w[0] == "g":
            now = groups.setdefault(w[1], [])
        elif w[0] == "f":
            corners = [tuple(int(x) - 1 for x in c.split("/")[:2]) for c in w[1:]]
            corners += [corners[-1]] * (4 - len(corners))
            now += [x for c in corners for x in c]
    groups.pop("helper-genital", None)
    shapes = {}
    macro = data / "targets/macrodetails"
    for f in sorted(macro.glob("*.target")):
        if "baby" not in f.stem and "child" not in f.stem:
            shapes[f"macro/{f.stem}"] = (deltas(f), COARSE)
    for folder in FACE + BODY:
        for f in sorted((data / "targets" / folder).glob("*.target")):
            side = re.match(r"[lr]-(.*)", f.stem)
            name = side[1] if side else f.stem
            into = shapes.setdefault(f"{folder}/{name}", ({}, FINE if folder in FACE else COARSE))[0]
            for i, d in deltas(f).items():
                old = into.get(i, (0, 0, 0))
                into[i] = tuple(a + b for a, b in zip(old, d))
    for f in sorted((data / "targets/expression/units/caucasian").glob("*.target")):
        shapes[f"expression/{f.stem}"] = (deltas(f), FINE)
    raw = b"BHUMAN1\0" + struct.pack("<I", len(points) // 3) + packed("f", points)
    raw += struct.pack("<I", len(uvs) // 2) + packed("f", uvs)
    raw += struct.pack("<I", len(groups))
    for g, f in groups.items():
        raw += name_of(g) + struct.pack("<I", len(f) // 8) + packed("H", f)
    raw += struct.pack("<I", len(shapes))
    for n, (d, step) in shapes.items():
        raw += shape(n, d, step)
    raw += skeleton(data, len(points) // 3)
    done = zlib.compress(raw, 9)
    OUT.write_bytes(done)
    print(len(shapes), "shapes,", len(raw) // 1024, "KB, packed", len(done) // 1024, "KB")
    print(" ".join(n for n in shapes if not n.startswith("macro")))


main()
