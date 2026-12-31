"""Turns the five maps of a photograph (photo.py) into what a surface of ours needs.

    python docs/materials/picture.py oak_bark [moss_cushion ...] [--px 1536]

Writes crates/bhippi-material/pictures/<name>/: color.jpg (its colour without light), shape.jpg (slope
along, slope up, height), touch.jpg (roughness, how open it lies) and about.json. The depth is measured,
not guessed: it is the one at which the slopes of the height agree with the normals. Then both are made
one: the wide shape comes from the height, the fine one from the normals, and the two always fit.
"""
import json, sys
from pathlib import Path

import numpy as np
from PIL import Image

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import photo  # noqa: E402

OUT = HERE.parents[1] / 'crates' / 'bhippi-material' / 'pictures'
FFT = np.fft


def grad(h):
    """Slope along and up, in steps of the net; the picture closes on itself."""
    gx = (np.roll(h, -1, 1) - np.roll(h, 1, 1)) * 0.5
    gy = (np.roll(h, 1, 0) - np.roll(h, -1, 0)) * 0.5  # up is where the picture is up
    return gx, gy


def blur(a, sigma):
    """A soft one of a picture that closes on itself."""
    n, m = a.shape[:2]
    fy, fx = np.meshgrid(FFT.fftfreq(n), FFT.rfftfreq(m), indexing='ij')
    k = np.exp(-2 * (np.pi * sigma) ** 2 * (fx * fx + fy * fy))
    one = lambda x: FFT.irfft2(FFT.rfft2(x) * k, s=(n, m))
    return one(a) if a.ndim == 2 else np.stack([one(a[..., i]) for i in range(a.shape[2])], -1)


def seam(a):
    """How much harder the step over the edge is than the steps inside: 1 is no seam at all."""
    a = a if a.ndim == 2 else a.mean(-1)
    inside = np.abs(np.diff(a, axis=1)).mean(), np.abs(np.diff(a, axis=0)).mean()
    over = np.abs(a[:, 0] - a[:, -1]).mean(), np.abs(a[0] - a[-1]).mean()
    return max(over[0] / inside[0], over[1] / inside[1])


def load(name):
    p = lambda m: photo.WORK / f'{name}.{m}.png'
    col = np.asarray(Image.open(p('color')).convert('RGB'), np.float32) / 255
    nor = np.asarray(Image.open(p('normal')).convert('RGB'), np.float32) / 255 * 2 - 1
    hi = np.asarray(Image.open(p('height')), np.float32)
    hi = hi / (65535 if hi.max() > 255 else 255)
    one = lambda m: np.asarray(Image.open(p(m)).convert('L'), np.float32) / 255
    return col, nor, hi, one('rough')


def fuse(nor, hi, soft):
    """One height from the two, and how deep it is for a tile that is 1 wide."""
    n = hi.shape[0]
    z = np.maximum(nor[..., 2], 0.12)
    sx, sy = -nor[..., 0] / z, -nor[..., 1] / z
    gx, gy = grad(blur(hi, 2.0))
    bx, by = blur(sx, 2.0), blur(sy, 2.0)
    # Which way the green of the normals points is seen from the height itself.
    flip = 1.0 if (by * gy).sum() >= 0 else -1.0
    sy, by = sy * flip, by * flip
    side = 1.0 if (bx * gx).sum() >= 0 else -1.0
    sx, bx = sx * side, bx * side
    fit = ((bx * gx).sum() + (by * gy).sum()) / max((gx * gx).sum() + (gy * gy).sum(), 1e-9)  # in steps of the net
    agree = ((bx * gx).sum() + (by * gy).sum()) / np.sqrt(max(((bx ** 2).sum() + (by ** 2).sum()) * ((gx ** 2).sum() + (gy ** 2).sum()), 1e-9))
    H = hi * fit
    # The shape whose slopes come nearest to the normals, held to the height where it is wide.
    fy, fx = np.meshgrid(FFT.fftfreq(n), FFT.rfftfreq(n), indexing='ij')
    dx, dy = 1j * np.sin(2 * np.pi * fx), -1j * np.sin(2 * np.pi * fy)
    k2 = np.abs(dx) ** 2 + np.abs(dy) ** 2
    hold = (2 * np.pi * soft / n) ** 2
    F = (np.conj(dx) * FFT.rfft2(sx) + np.conj(dy) * FFT.rfft2(sy) + hold * FFT.rfft2(H)) / (k2 + hold)
    # What the net is too fine for is only noise.
    F *= np.exp(-((np.hypot(fx, fy) / 0.42) ** 8))
    return FFT.irfft2(F, s=(n, n)), {'agree': round(float(agree), 3), 'flip': [side, flip]}


def small(a, px):
    """Smaller by means, closing on itself."""
    n = a.shape[0]
    if px >= n:
        return a
    b = blur(a, 0.42 * n / px)
    w = lambda x: np.asarray(Image.fromarray(x.astype(np.float32)).resize((px, px), Image.BOX if n % px == 0 else Image.BICUBIC))
    return w(b) if a.ndim == 2 else np.stack([w(b[..., i]) for i in range(a.shape[2])], -1)


def open_(H):
    """How much of the sky each spot of a closed height sees: 1 all of it. Twelve ways, near and far."""
    seen = np.zeros_like(H)
    for i in range(12):
        a, up = 2 * np.pi * i / 12, np.zeros_like(H)
        for r in (1.5, 3, 6, 11, 20, 36, 64):
            x, y = int(round(np.cos(a) * r)), int(round(np.sin(a) * r))
            up = np.maximum(up, (np.roll(H, (y, x), (0, 1)) - H) / np.hypot(x, y))
        seen += 1 / (1 + up * up)  # cos squared of where the sky begins
    return seen / 12


def make(name, want, px):
    q = want['photos'][name]
    col, nor, hi, rough = load(name)
    H, seen = fuse(nor, hi, q.get('soft', 14))
    n = H.shape[0]
    size = q['size']
    lo, top = np.percentile(H, [0.05, 99.95])
    deep = (top - lo) / n * size
    # Photographs from straight above look flatter than the thing is: up to twice as deep, towards the true depth.
    relief = q.get('relief', float(np.clip(q['deep'] / deep, 0.8, 2.0)))
    deep *= relief
    # Large light and dark places would be seen again and again: most of them go.
    lin = np.where(col <= 0.04045, col / 12.92, ((col + 0.055) / 1.055) ** 2.4)
    lum = lin @ np.array([0.2126, 0.7152, 0.0722], np.float32)
    wide = blur(lum, n / 7)
    lin = lin * ((lum.mean() / np.maximum(wide, 1e-4)) ** q.get('even', 0.7))[..., None]
    # A camera sets its own brightness: `mean` is how light the real thing is, as the sRGB grey (0..255) of its luminance.
    if 'mean' in q:
        lin = lin * ((q['mean'] / 255 + 0.055) / 1.055) ** 2.4 / float((lin @ np.array([0.2126, 0.7152, 0.0722], np.float32)).mean())
    lin, H, rough = small(lin, px), small(H, px), small(rough, px)
    gx, gy = grad(H)
    k = px / n  # the net is wider now, the heights are not
    gx, gy = gx * k * relief, gy * k * relief
    e = lambda g: 0.5 + 0.5 * g / np.sqrt(1 + g * g)
    h = np.clip((H - lo) / (top - lo), 0, 1)
    ao = open_(H * k * relief)
    out = OUT / name
    out.mkdir(parents=True, exist_ok=True)
    shown = np.where(lin <= 0.0031308, lin * 12.92, 1.055 * np.clip(lin, 0, 1) ** (1 / 2.4) - 0.055)
    say = lambda a, f, qu, sub: Image.fromarray((np.clip(a, 0, 1) * 255 + 0.5).astype(np.uint8)).save(out / f, quality=qu, subsampling=sub, optimize=True)
    say(shown, 'color.jpg', 86, 2)
    say(np.stack([e(gx), e(gy), h], -1), 'shape.jpg', 86, 0)
    t = rough * q.get('rough', [0, 1])[1] + q.get('rough', [0, 1])[0]
    say(np.stack([t, ao, np.zeros_like(t)], -1), 'touch.jpg', 72, 2)
    mean = lin.reshape(-1, 3).mean(0)
    m = np.where(mean <= 0.0031308, mean * 12.92, 1.055 * mean ** (1 / 2.4) - 0.055)
    src = photo.WORK / f"{name}-{q.get('pick', 1)}.txt"
    made = json.loads(src.read_text(encoding='utf-8')) if src.exists() else {}
    about = {'size': size, 'deep': round(float(deep), 5), 'main': '#' + ''.join(f'{int(round(float(x) * 255)):02x}' for x in m), 'made_with': {'minimax': 'MiniMax H3 Image, Comfy Tatami', 'flux': 'FLUX.2 klein 4B, Comfy Tatami'}.get(made.get('made_with'), 'Comfy Tatami'), 'seed': made.get('seed'), 'px': px}
    (out / 'about.json').write_text(json.dumps(about, indent=1) + '\n', encoding='utf-8', newline='\n')
    kb = sum(p.stat().st_size for p in out.glob('*.jpg')) // 1024
    print(f"{name}: {deep * 1000:.0f} mm deep in {size} m (relief {relief:.2f}), normals and height agree {seen['agree']}, flip {seen['flip']}, seams colour {seam(shown):.2f} height {seam(H):.2f}, mean {about['main']}, rough {t.mean():.2f}, {kb} KB")


def main():
    args, px = [], 1536
    it = iter(sys.argv[1:])
    for a in it:
        if a == '--px':
            px = int(next(it))
        else:
            args.append(a)
    want = json.loads(photo.LIST.read_text(encoding='utf-8'))
    for name in args:
        make(name, want, want['photos'][name].get('out_px', px))


if __name__ == '__main__':
    main()
