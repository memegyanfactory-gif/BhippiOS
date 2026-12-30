"""Puts the material library on the page: every surface (crates/bhippi-material/surfaces/*.glsl)
and every material (crates/bhippi-material/library/<kind>/<id>.material.json) in one file.

    python docs/materials/pack.py

Writes docs/vehicles/data/materials.js. A surface says of itself in its first lines, after `//!`:
name, kind, about, size (metres one tile covers), deep (metres from its lowest to its highest place),
needs (another file with helpers), `set key value low..high words`, `color key #rrggbb words`,
`look key=value ...` (its physical nature where it is not the usual one).
"""
import json, re, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SRC = ROOT / 'crates' / 'bhippi-material'


def surface(path):
    text = path.read_text(encoding='utf-8')
    out = {'sets': [], 'colors': [], 'needs': [], 'look': {}}
    code = []
    for line in text.splitlines():
        if not line.startswith('//!'):
            code.append(line)
            continue
        m = re.match(r'//!\s*(\w+):?\s*(.*)', line)
        k, v = m.group(1), m.group(2).strip()
        if k == 'set':
            q = re.match(r'(\w+)\s+(-?[\d.]+)\s+(-?[\d.]+)\.\.(-?[\d.]+)\s+(.*)', v)
            if not q:
                raise SystemExit(f'{path.name}: cannot read "{line}"')
            out['sets'].append({'key': q[1], 'value': float(q[2]), 'low': float(q[3]), 'high': float(q[4]), 'about': q[5]})
        elif k == 'color':
            q = re.match(r'(\w+)\s+(#[0-9a-fA-F]{6})\s+(.*)', v)
            if not q:
                raise SystemExit(f'{path.name}: cannot read "{line}"')
            out['colors'].append({'key': q[1], 'value': q[2], 'about': q[3]})
        elif k == 'needs':
            out['needs'] += v.split()
        elif k == 'look':
            for part in v.split():
                a, b = part.split('=')
                out['look'][a] = [float(x) for x in b.split(',')] if ',' in b else b if b.startswith('#') else float(b)
        elif k in ('size', 'deep'):
            out[k] = float(v)
        else:
            out[k] = v
    out['code'] = '\n'.join(code).strip()
    if len(out['sets']) > 32 or len(out['colors']) > 6:
        raise SystemExit(f'{path.name}: too many settings')
    taken = {'col', 'h', 'rough', 'metal', 'ao', 'alpha', 'glow', 'spec', 'u', 's'}
    for q in out['sets']:
        if q['key'] in taken:
            raise SystemExit(f"{path.name}: the setting must not be called {q['key']}")
    return out


def main():
    folder = SRC / 'surfaces'
    parts = {p.stem: p.read_text(encoding='utf-8') for p in sorted(folder.glob('*.glsl')) if not p.read_text(encoding='utf-8').startswith('//!')}
    tools = parts.pop('tools')
    surfaces = {p.stem: surface(p) for p in sorted(folder.glob('*.glsl')) if p.stem != 'tools' and p.stem not in parts}
    materials = []
    for p in sorted((SRC / 'library').glob('*/*.material.json')):
        d = json.loads(p.read_text(encoding='utf-8'))
        if d.get('version', 1) < 2:
            continue
        d['id'] = p.name[:-len('.material.json')]
        for l in d.get('layers', []):
            if l['surface'] not in surfaces:
                raise SystemExit(f"{p.name}: there is no surface called {l['surface']}")
            known = {q['key'] for q in surfaces[l['surface']]['sets']}
            for k in l.get('set', {}):
                if k not in known:
                    raise SystemExit(f"{p.name}: {l['surface']} has no setting called {k}")
            known = {q['key'] for q in surfaces[l['surface']]['colors']}
            for k in l.get('colors', {}):
                if k not in known:
                    raise SystemExit(f"{p.name}: {l['surface']} has no colour called {k}")
        materials.append(d)
    out = ROOT / 'docs' / 'vehicles' / 'data' / 'materials.js'
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text('window.MATERIALS = ' + json.dumps({'tools': tools, 'parts': parts, 'surfaces': surfaces, 'materials': materials}, ensure_ascii=False, separators=(',', ':')) + ';\n', encoding='utf-8', newline='\n')
    print(f'{len(surfaces)} surfaces, {len(materials)} materials, {out.stat().st_size // 1024} KB')


if __name__ == '__main__':
    main()
