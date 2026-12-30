"""Looks at surfaces while they are written: all, or some, flat beside each other in one picture.

    python docs/materials/sheet.py out.png [name name!set:value!color:xrrggbb ...] [--cols 4] [--side 400] [--zoom 1] [--size 1024]
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'vehicles' / 'viewer'))
import shot  # noqa: E402

args = sys.argv[1:]
opt = {'cols': 4, 'side': 400, 'zoom': 1, 'size': 1024}
names = []
i = 1
while i < len(args):
    if args[i].startswith('--'):
        opt[args[i][2:]] = args[i + 1]
        i += 2
    else:
        names.append(args[i])
        i += 1
n = len(names)
if not n:
    import json
    text = (Path(__file__).resolve().parents[1] / 'vehicles' / 'data' / 'materials.js').read_text(encoding='utf-8')
    n = len(json.loads(text[text.index('{'):text.rindex(';')])['surfaces'])
cols = int(opt['cols'])
side = int(opt['side'])
shot.PAGE = Path(__file__).resolve().parent / 'sheet.html'
q = '&'.join(f'{k}={v}' for k, v in opt.items()) + ('&show=' + ','.join(names) if names else '')
sys.exit(shot.shots([(args[0], q)], cols * side, -(-n // cols) * side))
