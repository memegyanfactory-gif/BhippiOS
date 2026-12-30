"""Pictures of the world's views for the page (data/world/<view>.jpg), taken with the page itself.

    python docs/vehicles/viewer/worldshots.py               every view of data/world.js
    python docs/vehicles/viewer/worldshots.py 1 4           only these, counted from 1
    python docs/vehicles/viewer/worldshots.py --size 2560x1440 --out some/folder     larger ones, for showing
"""
import json, re, sys, tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from shot import PAGE, shots

args = sys.argv[1:]


def option(name, other):
    if name not in args:
        return other
    i = args.index(name)
    value = args[i + 1]
    del args[i:i + 2]
    return value


w, h = map(int, option('--size', '1600x900').split('x'))
other = option('--world', '')
out = Path(option('--out', PAGE.parent / 'data' / 'world'))
large = out != PAGE.parent / 'data' / 'world'
out.mkdir(parents=True, exist_ok=True)
text = (PAGE.parent / 'data' / f"world{'-' + other if other else ''}.js").read_text(encoding='utf-8')
views = json.loads(text[text.index('{'):text.rindex('}') + 1]).get('views', [])
some = [int(a) - 1 for a in args] or range(len(views))
slug = lambda n: re.sub(r'^-|-$', '', re.sub(r'[^a-z0-9]+', '-', n.lower()))
with tempfile.TemporaryDirectory() as t:
    jobs = [(f'{t}/{i}.png', f'sec=world&view={i}' + (f'&world={other}' if other else '')) for i in some]
    bad = shots(jobs, w, h, wait=180)
    from PIL import Image
    for i, (f, _) in zip(some, jobs):
        if Path(f).exists():
            im = Image.open(f).convert('RGB')
            im = im if large else im.resize((1280, round(1280 * h / w)), Image.LANCZOS)
            im.save(out / f'{slug(views[i]["n"])}.jpg', quality=93 if large else 86, optimize=True, progressive=True)
            print(out / f'{slug(views[i]["n"])}.jpg')
raise SystemExit(bad)
