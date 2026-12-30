"""The little pictures of the materials in the list, taken with the page itself.

    python docs/materials/thumbs.py            those that are missing or whose material changed
    python docs/materials/thumbs.py id id ...  just these

They lie in docs/vehicles/data/mat/<id>.jpg. Twenty-four share one browser; what each was taken of is
written down beside them, so that nothing is drawn twice.
"""
import hashlib, json, sys, tempfile
from pathlib import Path

from PIL import Image

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / 'vehicles' / 'viewer'))
import shot  # noqa: E402

DATA = HERE.parent / 'vehicles' / 'data'
W, H, COLS, MANY = 400, 225, 4, 24


def main():
    text = (DATA / 'materials.js').read_text(encoding='utf-8')
    lib = json.loads(text[text.index('{'):text.rindex(';')])
    out = DATA / 'mat'
    out.mkdir(exist_ok=True)
    book = out / 'taken.json'
    taken = json.loads(book.read_text(encoding='utf-8')) if book.exists() else {}
    say = lambda m: hashlib.sha1(json.dumps([m['layers'], m.get('show'), [lib['surfaces'][l['surface']]['code'] for l in m['layers']]], sort_keys=True).encode()).hexdigest()[:16]
    marks = {m['id']: say(m) for m in lib['materials']}
    ids = sys.argv[1:] or [i for i, k in marks.items() if taken.get(i) != k or not (out / f'{i}.jpg').exists()]
    print(len(ids), 'to take', flush=True)
    for at in range(0, len(ids), MANY):
        some = ids[at:at + MANY]
        rows = -(-len(some) // COLS)
        png = Path(tempfile.gettempdir()) / f'materials-thumbs-{at}.png'
        png.unlink(missing_ok=True)
        # What it gives back says little here: the page also tells how long each took.
        for again in range(3):
            try:
                shot.shots([(str(png), f"grid={','.join(some)}&cols={COLS}&cell={W}&tall={H}&names=0&ui=0")], COLS * W, rows * H, wait=600)
                break
            except SystemExit as e:
                print(e, 'Once more.', flush=True)
        if not png.exists():
            print('these did not work:', *some, flush=True)
            continue
        with Image.open(png) as im:
            im = im.convert('RGB')
            for i, k in enumerate(some):
                x, y = i % COLS * W, i // COLS * H
                one = im.crop((x, y, x + W, y + H))
                # Red where one could not be made, one single tone where nothing came.
                mid = one.crop((W // 4, H // 4, W * 3 // 4, H * 3 // 4)).convert('L').getextrema()
                if one.getpixel((3, 3)) == (68, 0, 0) or mid[1] - mid[0] < 3:
                    print('no picture of', k, flush=True)
                    continue
                one.save(out / f'{k}.jpg', quality=86, optimize=True)
                taken[k] = marks[k]
        png.unlink(missing_ok=True)
        book.write_text(json.dumps(taken, indent=0, sort_keys=True), encoding='utf-8')
        print(at + len(some), 'of', len(ids), flush=True)
    for f in out.glob('*.jpg'):
        if f.stem not in marks:
            f.unlink()


if __name__ == '__main__':
    main()
