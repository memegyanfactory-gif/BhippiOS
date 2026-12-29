"""Puts finished .glb files of any maker into the vehicle viewer.

    python docs/vehicles/viewer/pack.py car.glb --id codex-suv --name "SUV" --kind "Luxury SUV" --maker codex --pair suv --order 101 --about "..."
    python docs/vehicles/viewer/pack.py --thumbs [id ...]     pictures for the list, taken with the viewer itself

Every number on a card is read from the file. Vehicles made by this
repository's own maker come from `cargo run -p bhippi-vehicle --example
vehicles -- <file> --viewer docs/vehicles/data` instead.
"""
import argparse, base64, gzip, json, struct, sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
DATA = HERE.parent / 'data'


def read(path):
    raw = Path(path).read_bytes()
    if raw[:4] != b'glTF':
        raise SystemExit(f'{path} is not a .glb')
    size, _ = struct.unpack_from('<II', raw, 12)
    doc = json.loads(raw[20:20 + size])
    return raw, doc, raw[20 + size + 8:]


def facts(doc, blob):
    import numpy as np
    kinds = {5121: np.uint8, 5123: np.uint16, 5125: np.uint32, 5126: np.float32}
    parts = {'SCALAR': 1, 'VEC2': 2, 'VEC3': 3, 'VEC4': 4}

    def get(i):
        a = doc['accessors'][i]
        v = doc['bufferViews'][a['bufferView']]
        n, t = parts[a['type']], np.dtype(kinds[a['componentType']])
        at = v.get('byteOffset', 0) + a.get('byteOffset', 0)
        step = v.get('byteStride', n * t.itemsize)
        if step == n * t.itemsize:
            return np.frombuffer(blob, t, a['count'] * n, at).reshape(a['count'], n)
        rows = np.frombuffer(blob, np.uint8, (a['count'] - 1) * step + n * t.itemsize, at)
        return np.stack([rows[k * step:k * step + n * t.itemsize] for k in range(a['count'])]).copy().view(t)

    lo, hi = np.full(3, 1e9), np.full(3, -1e9)
    quads = tris = verts = 0

    def turn(q):
        x, y, z, w = q
        return np.array([[1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)], [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)], [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)]])

    def walk(i, m):
        nonlocal lo, hi, quads, tris, verts
        n = doc['nodes'][i]
        own = np.eye(4)
        if 'matrix' in n:
            own = np.array(n['matrix']).reshape(4, 4).T
        else:
            own[:3, :3] = turn(n.get('rotation', [0, 0, 0, 1])) * np.array(n.get('scale', [1, 1, 1]))
            own[:3, 3] = n.get('translation', [0, 0, 0])
        m = m @ own
        if 'mesh' in n:
            for p in doc['meshes'][n['mesh']]['primitives']:
                v = get(p['attributes']['POSITION'])
                w = v @ m[:3, :3].T + m[:3, 3]
                lo, hi = np.minimum(lo, w.min(0)), np.maximum(hi, w.max(0))
                verts += len(v)
                f = get(p['indices']).reshape(-1, 3) if 'indices' in p else np.arange(len(v)).reshape(-1, 3)
                tris += len(f)
                # Quads: two triangles after each other that share their first
                # point and the diagonal.
                a, b, k = f[:-1], f[1:], 0
                pair = (a[:, 0] == b[:, 0]) & (a[:, 2] == b[:, 1])
                while k < len(pair):
                    if pair[k]:
                        quads += 1
                        k += 2
                    else:
                        k += 1
        for c in n.get('children', []):
            walk(c, m)

    for r in doc['scenes'][doc.get('scene', 0)]['nodes']:
        walk(r, np.eye(4))
    size = (hi - lo).tolist()
    return {'quads': int(quads), 'triangles': int(tris), 'vertices': int(verts), 'quad_share': round(2 * quads / max(tris, 1), 4),
            'size_m': [round(x, 3) for x in size], 'materials': len(doc.get('materials', [])), 'textures': len(doc.get('images', []))}


def index():
    cards = [json.loads(p.read_text(encoding='utf-8')) for p in DATA.glob('*.card.json')]
    cards.sort(key=lambda c: (c.get('order') or 99, c.get('maker') or '', c['id']))
    (DATA / 'index.js').write_text('window.VEHICLES = ' + json.dumps(cards, indent=2, ensure_ascii=False) + ';\n', encoding='utf-8', newline='\n')
    print(f'{len(cards)} vehicles in the viewer')


def paint(doc):
    for m in doc.get('materials', []):
        own = m.get('extras', {}).get('dynamic') or m.get('extras', {}).get('bhippi', {})
        if own.get('surface') == 'paint':
            c = m.get('pbrMetallicRoughness', {})
            rgb = c.get('baseColorFactor', [1, 1, 1, 1])[:3]
            line = lambda v: round(255 * (12.92 * v if v <= 0.0031308 else 1.055 * v ** (1 / 2.4) - 0.055))
            coat = m.get('extensions', {}).get('KHR_materials_clearcoat', {})
            return {'color': '#' + ''.join(f'{line(v):02x}' for v in rgb), 'flakes': own.get('flakes', 0), 'flake_mm': own.get('flake_size_mm', 0.35), 'roughness': c.get('roughnessFactor', 0.4),
                    'coat': coat.get('clearcoatFactor', 0), 'coat_roughness': coat.get('clearcoatRoughnessFactor', 0)}
    return None


def add(o):
    raw, doc, blob = read(o.glb)
    text = base64.b64encode(gzip.compress(raw, 6)).decode()
    body = f'vehicleData({json.dumps(o.id)},"{text}");\n'
    DATA.mkdir(exist_ok=True)
    (DATA / f'{o.id}.js').write_text(body, encoding='utf-8', newline='\n')
    old = DATA / f'{o.id}.card.json'
    was = json.loads(old.read_text(encoding='utf-8')) if old.exists() else {}
    card = {'id': o.id, 'name': o.name or was.get('name') or o.id, 'kind': o.kind or '', 'maker': o.maker, 'pair': o.pair, 'about': o.about or '', 'facts': facts(doc, blob),
            'file': f'data/{o.id}.js', 'bytes': len(raw), 'paint': paint(doc) or was.get('paint'), 'thumb': f'data/{o.id}.png' if (DATA / f'{o.id}.png').exists() else None, 'order': o.order}
    old.write_text(json.dumps(card, indent=2, ensure_ascii=False), encoding='utf-8', newline='\n')
    print(o.id, card['facts'])


def thumbs(ids):
    sys.path.insert(0, str(HERE))
    import shot
    cards = [json.loads(p.read_text(encoding='utf-8')) for p in DATA.glob('*.card.json')]
    want = [c for c in cards if not ids or c['id'] in ids]
    if shot.shots([(str(DATA / f"{c['id']}.png"), f"id={c['id']}&view=front34&env=studio") for c in want], 480, 270):
        print('some pictures had a complaint, see above', file=sys.stderr)
    for c in want:
        c['thumb'] = f"data/{c['id']}.png"
        (DATA / f"{c['id']}.card.json").write_text(json.dumps(c, indent=2, ensure_ascii=False), encoding='utf-8', newline='\n')


if __name__ == '__main__':
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument('glb', nargs='?')
    a.add_argument('--thumbs', nargs='*')
    for k in ('id', 'name', 'kind', 'pair', 'about'):
        a.add_argument('--' + k)
    a.add_argument('--maker', default='codex')
    a.add_argument('--order', type=int, default=99)
    o = a.parse_args()
    if o.glb:
        o.id = o.id or Path(o.glb).stem
        add(o)
    if o.thumbs is not None:
        thumbs(o.thumbs)
    index()
