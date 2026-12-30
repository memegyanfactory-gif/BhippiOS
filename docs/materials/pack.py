"""Puts the material library on the page: every surface (crates/bhippi-material/surfaces/*.glsl)
and every material (crates/bhippi-material/library/<kind>/<id>.material.json) in one file.

    python docs/materials/pack.py

Writes docs/vehicles/data/materials.js. A surface says of itself in its first lines, after `//!`:
name, kind, about, size (metres one tile covers), deep (metres from its lowest to its highest place),
needs (another file with helpers), `set key value low..high words`, `color key #rrggbb words`,
picture (a photograph it is painted from, crates/bhippi-material/pictures/<name>; its size, its depth and
a colour that says `auto` come from there),
`look key=value ...` (its physical nature where it is not the usual one). In a material a layer
can name a measured metal, `"metal": "copper"`, and gets its colour from metals.py.
"""
import base64, json, re, sys
from pathlib import Path

import metals

ROOT = Path(__file__).resolve().parents[2]
SRC = ROOT / 'crates' / 'bhippi-material'


def picture(name, path):
    """A photograph for the page, as one script; only written when it changed."""
    folder = SRC / 'pictures' / name
    if not (folder / 'about.json').exists():
        raise ValueError(f'{path.name}: there is no picture called {name}')
    files = {k: folder / f'{k}.jpg' for k in ('color', 'shape', 'touch')}
    to = ROOT / 'docs' / 'vehicles' / 'data' / 'pic' / f'{name}.js'
    if not to.exists() or to.stat().st_mtime < max(f.stat().st_mtime for f in files.values()):
        to.parent.mkdir(parents=True, exist_ok=True)
        to.write_text(f"window.MATPICS['{name}'] = " + json.dumps({k: base64.b64encode(f.read_bytes()).decode() for k, f in files.items()}, separators=(',', ':')) + ';\n', encoding='utf-8', newline='\n')
    return json.loads((folder / 'about.json').read_text(encoding='utf-8'))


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
                raise ValueError(f'{path.name}: cannot read "{line}"')
            out['sets'].append({'key': q[1], 'value': float(q[2]), 'low': float(q[3]), 'high': float(q[4]), 'about': q[5]})
        elif k == 'color':
            q = re.match(r'(\w+)\s+(#[0-9a-fA-F]{6}|auto)\s+(.*)', v)
            if not q:
                raise ValueError(f'{path.name}: cannot read "{line}"')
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
    if 'picture' in out:
        a = picture(out['picture'], path)
        out['mean'] = a['main']
        out['made'] = a['made_with']
        out.setdefault('size', a['size'])
        out.setdefault('deep', a['deep'])
        for q in out['colors']:
            if q['value'] == 'auto':
                q['value'] = a['main']
    out['code'] = '\n'.join(code).strip()
    if len(out['sets']) > 32 or len(out['colors']) > 6:
        raise ValueError(f'{path.name}: too many settings')
    taken = {'col', 'h', 'rough', 'metal', 'ao', 'alpha', 'glow', 'spec', 'u', 's'}
    for q in out['sets']:
        if q['key'] in taken:
            raise ValueError(f"{path.name}: the setting must not be called {q['key']}")
    return out


def material(p, surfaces, measured):
    d = json.loads(p.read_text(encoding='utf-8'))
    if d.get('version', 1) < 2:
        return None
    d['id'] = p.name[:-len('.material.json')]
    if not d.get('layers'):
        raise ValueError(f'{p.name}: there is no layer in it')
    for l in d['layers']:
        # A measured metal gives its colour, straight on and near the rim.
        if 'metal' in l:
            if l['metal'] not in measured:
                raise ValueError(f"{p.name}: {l['metal']} is not a measured metal ({', '.join(measured)})")
            q = measured[l['metal']]
            l['colors'] = {'main': q['f0'], **l.get('colors', {})}
            l['look'] = {'f82': q['f82'], **l.get('look', {})}
        if l['surface'] not in surfaces:
            raise ValueError(f"{p.name}: there is no surface called {l['surface']}")
        s = surfaces[l['surface']]
        for word, list_ in (('set', 'sets'), ('colors', 'colors')):
            known = {q['key'] for q in s[list_]}
            for k in l.get(word, {}):
                if k not in known:
                    raise ValueError(f"{p.name}: {l['surface']} knows no {word} {k} (it has {', '.join(sorted(known))})")
        for word, known in KNOWN.items():
            for k in l.get(word, {}):
                if k not in known:
                    raise ValueError(f"{p.name}: {word} has no {k} (it has {', '.join(sorted(known))})")
    return d


KNOWN = {
    'mask': {'amount', 'edges', 'hollows', 'up', 'under', 'foot', 'noise', 'noise_size', 'contrast', 'streaks'},
    'blend': {'fill', 'own', 'soft', 'lift'},
    'look': {'ior', 'f0', 'coat', 'coat_rough', 'coat_bump', 'sheen', 'sheen_color', 'aniso', 'scatter', 'scatter_color', 'film', 'film_vary', 'film_ior', 'f82', 'glow', 'glass', 'glass_depth', 'disperse', 'cloudy', 'cloud_color', 'veil', 'veil_size', 'veil_color', 'veil_dense', 'bounces', 'thin'},
}


def main():
    folder = SRC / 'surfaces'
    parts = {p.stem: p.read_text(encoding='utf-8') for p in sorted(folder.glob('*.glsl')) if not p.read_text(encoding='utf-8').startswith('//!')}
    tools = parts.pop('tools')
    surfaces, bad = {}, []
    for p in sorted(folder.glob('*.glsl')):
        if p.stem != 'tools' and p.stem not in parts:
            try:
                surfaces[p.stem] = surface(p)
            except ValueError as e:
                bad.append(str(e))
    measured = metals.all_()
    materials = []
    for p in sorted((SRC / 'library').glob('*/*.material.json')):
        try:
            m = material(p, surfaces, measured)
        except ValueError as e:
            bad.append(str(e) if p.name in str(e) else f'{p.name}: {e}')
            continue
        if m:
            materials.append(m)
    # Every piece of the page is known by its id alone: no two may share one.
    seen, index = {}, ROOT / 'docs' / 'vehicles' / 'data' / 'index.js'
    if index.exists():
        seen = {i: 'another piece of the page' for i in re.findall(r'"id":\s*"([^"]+)"', index.read_text(encoding='utf-8'))}
    for m in materials:
        if m['id'] in seen:
            bad.append(f"{m['kind']}/{m['id']}: {seen[m['id']]} has the same id")
        seen[m['id']] = f"the shelf {m['kind']}"
    out = ROOT / 'docs' / 'vehicles' / 'data' / 'materials.js'
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text('window.MATERIALS = ' + json.dumps({'metals': measured, 'tools': tools, 'parts': parts, 'surfaces': surfaces, 'materials': materials}, ensure_ascii=False, separators=(',', ':')) + ';\n', encoding='utf-8', newline='\n')
    print(f'{len(surfaces)} surfaces, {len(materials)} materials, {out.stat().st_size // 1024} KB')
    for b in bad:
        print('wrong:', b)
    if bad:
        sys.exit(1)


if __name__ == '__main__':
    main()
