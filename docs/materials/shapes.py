"""Preview shapes for materials that the building maker does not make: a stone in the round
brilliant cut, with flat facets and a true girdle, lying on its side as stones do; and a block
of water, its top so fine a net that waves really stand out of it.

    python docs/materials/shapes.py

Writes docs/vehicles/data/shape-gem.js and shape-pool.js and their cards.
"""
import json, struct, subprocess, sys, tempfile
from math import cos, pi, radians, sin, tan
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[2]
DATA = ROOT / 'docs' / 'vehicles' / 'data'


def brilliant(table=0.57, crown=34.5, pavilion=40.75, star=0.5, lower=0.77, girdle=0.05, steps=5):
    """The 57 facets of the round brilliant; every one a polygon, seen from outside."""
    ca, pa, g = tan(radians(crown)), tan(radians(pavilion)), girdle / 2
    at = lambda a, r, y: np.array([r * cos(a), y, r * sin(a)])
    top, deep = (1 - table) * ca + g, -pa - g
    c, w = cos(pi / 8), pi / 4
    rs = table * c + star * (1 - table * c)
    ys, rl = (1 - rs * c) * ca + g, 1 - lower
    yl = -(1 - rl * c) * pa - g
    faces = [[at(-k * w, table, top) for k in range(8)]]
    edge = {}

    def rim(a, b, tip, up):
        # Where the plane of a facet cuts the round girdle: a shallow arch.
        p, q = at(a, 1, g * up), at(b, 1, g * up)
        n = np.cross(q - p, tip - p)
        out = []
        for i in range(steps + 1):
            t = a + (b - a) * i / steps
            x, z = cos(t), sin(t)
            y = p[1] - (n[0] * (x - p[0]) + n[2] * (z - p[2])) / n[1]
            out.append(np.array([x, y, z]))
        edge[(round(a, 5), up)] = out
        return out

    for k in range(8):
        a, m, b = k * w, (k + 0.5) * w, (k + 1) * w
        t0, t1, s0, s1 = at(a, table, top), at(b, table, top), at(m, rs, ys), at(a - w / 2, rs, ys)
        faces.append([t0, t1, s0])
        faces.append([t0, s0, at(a, 1, g), s1])
        l0, l1, tip = at(m, rl, yl), at(a - w / 2, rl, yl), np.array([0, deep, 0])
        faces.append([tip, l1, at(a, 1, -g), l0])
        for u, v in ((a, m), (m, b)):
            faces.append([s0] + rim(u, v, s0, 1))
            faces.append([l0] + rim(u, v, l0, -1))
            for i in range(steps):
                p, q = edge[(round(u, 5), 1)], edge[(round(u, 5), -1)]
                faces.append([p[i], p[i + 1], q[i + 1], q[i]])
    out = []
    for f in faces:
        f = np.array(f)
        n = np.zeros(3)
        for i in range(len(f)):
            n += np.cross(f[i], f[(i + 1) % len(f)])
        if np.dot(n, f.mean(0) - np.array([0, -0.2, 0])) < 0:
            f, n = f[::-1], -n
        out.append((f, n / np.linalg.norm(n)))
    return out


def turned(faces, way):
    return [(f @ way.T, way @ n) for f, n in faces]


def about(axis, deg):
    a, (x, y, z) = radians(deg), axis
    c, s = cos(a), sin(a)
    k = np.array([[0, -z, y], [z, 0, -x], [-y, x, 0]])
    return np.eye(3) + s * k + (1 - c) * (k @ k)


def glb(faces, name):
    P, N, U, W, I = [], [], [], [], []
    for f, n in faces:
        base = len(P)
        x = np.cross([0, 1, 0] if abs(n[1]) < 0.9 else [1, 0, 0], n)
        x /= np.linalg.norm(x)
        y = np.cross(n, x)
        for p in f:
            P.append(p); N.append(n); U.append((np.dot(p, x), np.dot(p, y))); W.append((np.dot(p, x) * 0.5 + 0.5, np.dot(p, y) * 0.5 + 0.5))
        for i in range(1, len(f) - 1):
            I += [base, base + i, base + i + 1]
    return pack(*(np.array(a, np.float32) for a in (P, N, U, W)), np.array(I, np.uint32), name)


def pack(P, N, U, W, I, name):
    blob, views, acc = b'', [], []
    for a, kind, target in ((P, 'VEC3', 34962), (N, 'VEC3', 34962), (U, 'VEC2', 34962), (W, 'VEC2', 34962), (I, 'SCALAR', 34963)):
        raw = a.tobytes()
        views.append({'buffer': 0, 'byteOffset': len(blob), 'byteLength': len(raw), 'target': target})
        q = {'bufferView': len(views) - 1, 'componentType': 5125 if kind == 'SCALAR' else 5126, 'count': len(a), 'type': kind}
        if a is P:
            q |= {'min': P.min(0).tolist(), 'max': P.max(0).tolist()}
        acc.append(q)
        blob += raw + b'\0' * (-len(raw) % 4)
    doc = {'asset': {'version': '2.0', 'generator': 'shapes'}, 'scene': 0, 'scenes': [{'nodes': [0]}], 'nodes': [{'name': name, 'mesh': 0}],
           'meshes': [{'name': name, 'primitives': [{'attributes': {'POSITION': 0, 'NORMAL': 1, 'TEXCOORD_0': 2, 'TEXCOORD_1': 3}, 'indices': 4, 'material': 0}]}],
           'materials': [{'name': 'subject', 'pbrMetallicRoughness': {'baseColorFactor': [0.6, 0.6, 0.6, 1], 'metallicFactor': 0, 'roughnessFactor': 0.4}}],
           'accessors': acc, 'bufferViews': views, 'buffers': [{'byteLength': len(blob)}]}
    text = json.dumps(doc, separators=(',', ':')).encode()
    text += b' ' * (-len(text) % 4)
    return struct.pack('<4sII', b'glTF', 2, 28 + len(text) + len(blob)) + struct.pack('<I4s', len(text), b'JSON') + text + struct.pack('<I4s', len(blob), b'BIN\0') + blob


def pool(wide=0.42, high=0.15, n=230):
    """A block with a fine top. Its sides go up into the top, so the waves close with them."""
    P, N, U, I = [], [], [], []
    g = np.linspace(-0.5, 0.5, n + 1) * wide
    for z in g:
        for x in g:
            P.append((x, high, z)); N.append((0, 1, 0)); U.append((x, -z))
    for j in range(n):
        for i in range(n):
            a = j * (n + 1) + i
            I += [a, a + n + 1, a + n + 2, a, a + n + 2, a + 1]
    rows = 40
    for k in range(4):
        base, c, s = len(P), [1, 0, -1, 0][k], [0, 1, 0, -1][k]
        for j in range(rows + 1):
            for x in g:
                q = np.array([x, high * j / rows, wide / 2])
                P.append((c * q[0] + s * q[2], q[1], -s * q[0] + c * q[2])); N.append((s, 0, c)); U.append((x, q[1]))
        for j in range(rows):
            for i in range(n):
                a = base + j * (n + 1) + i
                I += [a, a + 1, a + n + 2, a, a + n + 2, a + n + 1]
    base, h = len(P), wide / 2
    for x, z in ((-h, -h), (h, -h), (h, h), (-h, h)):
        P.append((x, 0, z)); N.append((0, -1, 0)); U.append((x, z))
    I += [base, base + 1, base + 2, base, base + 2, base + 3]
    P, N, U = (np.array(a, np.float32) for a in (P, N, U))
    return pack(P, N, U, U / wide * 0.5 + 0.5, np.array(I, np.uint32), 'block')


def put(id_, name, words, raw):
    card = DATA / f'{id_}.card.json'
    was = json.loads(card.read_text(encoding='utf-8')) if card.exists() else {}
    card.write_text(json.dumps({**was, 'id': id_, 'section': 'buildings', 'category': 'shapes'}), encoding='utf-8')
    with tempfile.TemporaryDirectory() as d:
        p = Path(d) / f'{id_}.glb'
        p.write_bytes(raw)
        subprocess.run([sys.executable, str(ROOT / 'docs' / 'vehicles' / 'viewer' / 'pack.py'), str(p), '--id', id_, '--name', name, '--kind', 'Shape for materials', '--maker', 'claude', '--order', '90010', '--about', words], check=True)


def main():
    faces = brilliant()
    # Lying on its side: on one lower main facet, the crown turned to the front left.
    way = about((0, 1, 0), 32) @ about((1, 0, 0), 90 - 40.75 - 6) @ about((0, 1, 0), 0)
    faces = turned(faces, way)
    low = min(f[:, 1].min() for f, _ in faces)
    faces = [((f - np.array([0, low, 0])) * 0.15, n) for f, n in faces]
    put('shape-pool', 'Block of water', 'A block whose top is a fine net, for what has waves.', pool())
    put('shape-gem', 'Cut stone', 'A stone in the round brilliant cut: 57 flat facets and a girdle.', glb(faces, 'stone'))


if __name__ == '__main__':
    main()
