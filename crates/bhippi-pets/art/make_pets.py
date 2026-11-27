#!/usr/bin/env python3
"""Draws Bhippi's ten animal desktop pets (original pixel art) as sprite strips.

Every pet is built from parts -- a body, legs, a tail, ears, wings and a
hand-drawn head (a text grid, one character per pixel, like the project's
pixel icons) -- posed per frame by small pose functions: sine bobbing,
squash and stretch, leg cycles, tails with follow-through, ears that lag.
Each part is drawn on its own layer, gets the icons' 1-px dark outline
(#191a24), and the layers are stacked back to front. Pixels are either fully
transparent or fully opaque (the engine hit-tests on alpha).

    python make_pets.py <out-dir> [preview-dir]

writes <out-dir>/<id>/pet.json plus one horizontal PNG strip per animation
and effect. Only the standard library is used for that. If a preview-dir is
given and Pillow is installed, it also writes a contact sheet and an
animated GIF per pet and all_idle.png there.
"""
import json
import math
import os
import struct
import sys
import zlib

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from carry import carry_for  # noqa: E402

TAU = math.tau


def rgb(h):
    h = h.lstrip("#")
    return (int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16))


# The pixel icons' palette, plus a few shades the pets need.
PALETTE = {
    "k": "#191a24",  # outline
    "w": "#f6f4ee",  # white
    "g": "#b9c0cc",  # light grey
    "G": "#6c7584",  # dark grey
    "r": "#ec4141",  # red
    "R": "#a82424",  # dark red
    "o": "#ff8f2a",  # orange
    "O": "#c75f10",  # dark orange
    "y": "#ffd43e",  # yellow
    "Y": "#d69c00",  # gold
    "l": "#86de58",  # lime
    "n": "#2fae55",  # green
    "N": "#1d6e38",  # dark green
    "b": "#3e8dff",  # blue
    "B": "#2052b8",  # dark blue
    "c": "#68d8ff",  # cyan
    "p": "#a065ff",  # purple
    "P": "#6034b8",  # dark purple
    "m": "#ff7bb8",  # pink
    "t": "#f0c08a",  # tan
    "T": "#91592b",  # brown
    "u": "#f2a744",  # bun
    "q": "#cf6a3e",  # terracotta
    "d": "#26304a",  # night
    "e": "#22c2a6",  # teal
    # extra shades for the pets
    "W": "#ffffff",  # pure white (highlights)
    "M": "#d94a8c",  # dark pink (tongue, mouth)
    "s": "#9aa0ad",  # smoke
    "S": "#c9ced8",  # light smoke
    "x": "#34364a",  # panda black
    "X": "#4a4d66",  # panda black, light
}
P = {k: rgb(v) for k, v in PALETTE.items()}
OUT = P["k"]


class Shade:
    """A body colour: light, base and shadow shade."""

    def __init__(self, l, b, d):
        self.l, self.b, self.d = (rgb(v) if isinstance(v, str) else v for v in (l, b, d))


def solid(col):
    return col.b if isinstance(col, Shade) else col


def rnd(v):
    return int(math.floor(v + 0.5))


def rot(x, y, a):
    """Rotates (x, y) by a degrees on screen (y down): + is clockwise."""
    r = math.radians(a)
    c, s = math.cos(r), math.sin(r)
    return x * c - y * s, x * s + y * c


def ease(t):
    t = max(0.0, min(1.0, t))
    return 0.5 - 0.5 * math.cos(math.pi * t)


def lerp(a, b, t):
    return a + (b - a) * t


# ------------------------------------------------------------------ canvas
class Canvas:
    def __init__(self, w, h):
        self.w, self.h = w, h
        self.px = [None] * (w * h)

    def copy(self):
        c = Canvas(self.w, self.h)
        c.px = self.px[:]
        return c

    def put(self, x, y, col):
        if col is None:
            return
        x, y = int(math.floor(x)), int(math.floor(y))
        if 0 <= x < self.w and 0 <= y < self.h:
            self.px[y * self.w + x] = solid(col)

    def get(self, x, y):
        if 0 <= x < self.w and 0 <= y < self.h:
            return self.px[y * self.w + x]
        return None

    def _box(self, x0, y0, x1, y1):
        return (range(max(0, int(math.floor(y0))), min(self.h, int(math.ceil(y1)) + 1)),
                range(max(0, int(math.floor(x0))), min(self.w, int(math.ceil(x1)) + 1)))

    def ellipse(self, cx, cy, rx, ry, col, ang=0.0, clip=None):
        """Filled ellipse; a Shade gets a light top-left and a shadowed bottom."""
        if rx <= 0.2 or ry <= 0.2:
            return
        R = max(rx, ry) + 1
        a = math.radians(ang)
        ca, sa = math.cos(a), math.sin(a)
        shade = isinstance(col, Shade)
        ys, xs = self._box(cx - R, cy - R, cx + R, cy + R)
        for y in ys:
            dy = y + 0.5 - cy
            for x in xs:
                i = y * self.w + x
                if clip is not None and clip.px[i] is None:
                    continue
                dx = x + 0.5 - cx
                u = (dx * ca + dy * sa) / rx
                v = (-dx * sa + dy * ca) / ry
                if u * u + v * v > 1.0 + 1e-6:
                    continue
                if shade:
                    nx = u * ca - v * sa
                    ny = u * sa + v * ca
                    s = 0.38 * nx + 0.92 * ny
                    c = col.d if s > 0.5 else (col.l if s < -0.52 else col.b)
                else:
                    c = col
                self.px[i] = c

    def disc(self, cx, cy, r, col, clip=None):
        self.ellipse(cx, cy, r, r, col, 0, clip)

    def capsule(self, x0, y0, x1, y1, r0, col, r1=None, clip=None):
        """A thick line with round ends (radius r0 -> r1)."""
        if r1 is None:
            r1 = r0
        col = solid(col)
        R = max(r0, r1) + 1
        ys, xs = self._box(min(x0, x1) - R, min(y0, y1) - R, max(x0, x1) + R, max(y0, y1) + R)
        vx, vy = x1 - x0, y1 - y0
        L2 = vx * vx + vy * vy
        for y in ys:
            py = y + 0.5
            for x in xs:
                i = y * self.w + x
                if clip is not None and clip.px[i] is None:
                    continue
                px = x + 0.5
                t = 0.0 if L2 == 0 else max(0.0, min(1.0, ((px - x0) * vx + (py - y0) * vy) / L2))
                qx, qy = x0 + vx * t - px, y0 + vy * t - py
                r = r0 + (r1 - r0) * t
                if qx * qx + qy * qy <= r * r + 1e-6:
                    self.px[i] = col

    def poly(self, pts, col, clip=None):
        col = solid(col)
        xs_ = [p[0] for p in pts]
        ys_ = [p[1] for p in pts]
        ys, xs = self._box(min(xs_), min(ys_), max(xs_), max(ys_))
        n = len(pts)
        for y in ys:
            py = y + 0.5
            for x in xs:
                i = y * self.w + x
                if clip is not None and clip.px[i] is None:
                    continue
                px = x + 0.5
                inside = False
                j = n - 1
                for k in range(n):
                    xk, yk = pts[k]
                    xj, yj = pts[j]
                    if (yk > py) != (yj > py) and px < (xj - xk) * (py - yk) / (yj - yk) + xk:
                        inside = not inside
                    j = k
                if inside:
                    self.px[i] = col

    def blit(self, grid, ox, oy, pal):
        for j, row in enumerate(grid):
            for i, ch in enumerate(row):
                if ch != ".":
                    self.put(ox + i, oy + j, pal[ch])

    def paste(self, other):
        for i, v in enumerate(other.px):
            if v is not None:
                self.px[i] = v

    def outlined(self):
        """Adds the dark outline round every filled shape (as the icons do)."""
        o = self.copy()
        w, h, px = self.w, self.h, self.px
        for y in range(h):
            for x in range(w):
                i = y * w + x
                if px[i] is not None:
                    continue
                for nx, ny in ((x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)):
                    if 0 <= nx < w and 0 <= ny < h:
                        v = px[ny * w + nx]
                        if v is not None and v != OUT:
                            o.px[i] = OUT
                            break
        return o

    def shifted(self, dx, dy):
        c = Canvas(self.w, self.h)
        for y in range(self.h):
            for x in range(self.w):
                v = self.px[y * self.w + x]
                if v is not None:
                    c.put(x + dx, y + dy, v)
        return c

    def bbox(self):
        xs, ys = [], []
        for y in range(self.h):
            for x in range(self.w):
                if self.px[y * self.w + x] is not None:
                    xs.append(x)
                    ys.append(y)
        if not xs:
            return None
        return min(xs), min(ys), max(xs), max(ys)


def autoground(c, lift=0):
    """Moves the drawing so its lowest pixel sits on the ground row."""
    bb = c.bbox()
    if not bb:
        return c
    return c.shifted(0, (c.h - 1) - bb[3] - rnd(lift))


def rot90ccw(c):
    """A quarter turn anticlockwise (lossless): the ground becomes a wall on the right."""
    o = Canvas(c.h, c.w)
    for y in range(c.h):
        for x in range(c.w):
            v = c.px[y * c.w + x]
            if v is not None:
                o.put(y, c.w - 1 - x, v)
    return o


def mirrored(c):
    o = Canvas(c.w, c.h)
    for y in range(c.h):
        for x in range(c.w):
            v = c.px[y * c.w + x]
            if v is not None:
                o.put(c.w - 1 - x, y, v)
    return o


def rotated(c, deg, cx=None, cy=None):
    """Turned clockwise by deg about (cx, cy), nearest neighbour."""
    cx = c.w / 2 if cx is None else cx
    cy = c.h / 2 if cy is None else cy
    a = math.radians(deg)
    ca, sa = math.cos(a), math.sin(a)
    o = Canvas(c.w, c.h)
    for y in range(c.h):
        for x in range(c.w):
            dx, dy = x + 0.5 - cx, y + 0.5 - cy
            sx = ca * dx + sa * dy + cx
            sy = -sa * dx + ca * dy + cy
            v = c.get(int(math.floor(sx)), int(math.floor(sy)))
            if v is not None:
                o.px[y * c.w + x] = v
    return o


def stamp(dst, src, dx=0, dy=0):
    """Pastes src onto dst moved by (dx, dy)."""
    for y in range(src.h):
        for x in range(src.w):
            v = src.px[y * src.w + x]
            if v is not None:
                dst.put(x + dx, y + dy, v)
    return dst


def opaque_bbox(c):
    """The box round the non-outline pixels."""
    xs, ys = [], []
    for y in range(c.h):
        for x in range(c.w):
            v = c.px[y * c.w + x]
            if v is not None and v != OUT:
                xs.append(x)
                ys.append(y)
    return (min(xs), min(ys), max(xs), max(ys)) if xs else None


class Stack:
    """Layers composited back to front, each outlined on its own."""

    def __init__(self, w, h):
        self.w, self.h = w, h
        self.out = Canvas(w, h)

    def layer(self):
        return Canvas(self.w, self.h)

    def add(self, L, outline=True):
        self.out.paste(L.outlined() if outline else L)


# ------------------------------------------------------------------ png
def png_bytes(w, h, px):
    raw = bytearray()
    for y in range(h):
        raw.append(0)
        for x in range(w):
            c = px[y * w + x]
            raw += bytes((c[0], c[1], c[2], 255)) if c is not None else b"\0\0\0\0"

    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(bytes(raw), 9)) + chunk(b"IEND", b""))


def strip(frames):
    w, h = frames[0].w, frames[0].h
    px = [None] * (w * len(frames) * h)
    W = w * len(frames)
    for f, c in enumerate(frames):
        for y in range(h):
            px[y * W + f * w: y * W + f * w + w] = c.px[y * w:(y + 1) * w]
    return W, h, px


# ------------------------------------------------------------------ faces
def eye(L, x, y, kind):
    """A 2x3 eye with its top-left at (x, y); a 1-px white highlight."""
    k, w = OUT, P["W"]
    pats = {
        "open": [(0, 0, w), (1, 0, k), (0, 1, k), (1, 1, k), (0, 2, k), (1, 2, k)],
        "half": [(0, 1, k), (1, 1, k), (0, 2, k), (1, 2, k), (-1, 1, k)],
        "closed": [(-1, 1, k), (0, 2, k), (1, 2, k), (2, 1, k)],
        "happy": [(0, 1, k), (1, 1, k), (-1, 2, k), (2, 2, k)],
        "sad": [(-1, 0, k), (0, 1, k), (1, 1, k), (0, 2, k), (1, 2, w)],
        "wide": [(0, -1, w), (1, -1, k), (0, 0, k), (1, 0, k), (0, 1, k), (1, 1, k), (0, 2, k), (1, 2, k)],
        "squint": [(-1, 1, k), (0, 1, k), (1, 2, k), (0, 2, k)],
    }
    for dx, dy, c in pats[kind]:
        L.put(x + dx, y + dy, c)


def mouth(L, x, y, kind):
    k, m, M = OUT, P["m"], P["M"]
    pats = {
        "open": [(0, 0, k), (1, 0, k), (0, 1, k), (1, 1, M)],
        "tongue": [(0, 0, k), (1, 0, k), (0, 1, M), (1, 1, m), (1, 2, m)],
        "smile": [(-1, 0, k), (0, 1, k), (1, 1, k), (2, 0, k)],
        "wide": [(0, 0, k), (1, 0, k), (2, 0, k), (0, 1, k), (1, 1, M), (2, 1, M), (0, 2, k), (1, 2, m), (2, 2, k)],
        "huge": [(0, 0, k), (1, 0, k), (2, 0, k), (3, 0, k), (0, 1, k), (1, 1, M), (2, 1, M), (3, 1, k),
                 (0, 2, k), (1, 2, M), (2, 2, m), (3, 2, m), (1, 3, k), (2, 3, k)],
        "o": [(0, 0, k), (1, 0, k), (0, 1, k), (1, 1, k)],
    }
    for dx, dy, c in pats[kind]:
        L.put(x + dx, y + dy, c)


def tear(L, x, y, i):
    """A tear sliding down the cheek; i is the frame step (no outline layer)."""
    c, w = P["c"], P["W"]
    yy = y + (i % 5)
    L.put(x, yy, w)
    L.put(x, yy + 1, c)


# ------------------------------------------------------------------ quadrupeds
def foot_cycle(ph, stride, lift):
    """A foot on a loop: planted and sliding back, then lifted and swung forward."""
    a = TAU * ph
    return stride * math.cos(a), -lift * max(0.0, -math.sin(a))


def ground_y(H, r):
    """Centre line of a foot of radius r whose lowest filled row is H-2."""
    return H - 1.5 - r


def quad_setup(sp):
    W, H = sp["size"]
    bx, by = sp["bpos"]
    sp["rest_hips"] = [(bx + sp["hipB"][0], by + sp["hipB"][1]), (bx + sp["hipF"][0], by + sp["hipF"][1])]
    sp["gy"] = ground_y(H, sp["leg_r"])
    sp["leg_len"] = sp["gy"] - sp["rest_hips"][0][1] + 0.6
    tl = sp.get("tail")
    if tl:
        tl.setdefault("lag", 0.7)
        tl.setdefault("sway", 6)
    return sp


def qpose(sp, t, **kw):
    p = dict(t=t, x=0.0, y=0.0, ang=0.0, sx=1.0, sy=1.0, hx=0, hy=0, ears=(0.0, 0.0),
             ta=0.0, tc=0.0, tsw=sp["tail"]["sway"] if sp.get("tail") else 0, tph=TAU * t,
             eyes="open", mouth=None, feet=[("g", 0, 0)] * 4, legs="stand", tail_front=False,
             fx=[], head_ground=False, x2={})
    p.update(kw)
    return p


def draw_leg(L, hip, foot, length, bend, r, col_up, col_low, paw):
    hx, hy = hip
    fx, fy = foot
    dx, dy = fx - hx, fy - hy
    d = math.hypot(dx, dy)
    kx, ky = hx + dx / 2, hy + dy / 2
    if 0.01 < d < length - 0.05:
        h = math.sqrt(max(0.0, (length / 2) ** 2 - (d / 2) ** 2))
        nx, ny = -dy / d, dx / d
        if nx * bend < 0:
            nx, ny = -nx, -ny
        kx, ky = kx + nx * h, ky + ny * h
    L.capsule(hx, hy, kx, ky, r + 0.35, col_up, r)
    L.capsule(kx, ky, fx, fy, r, col_low)
    if paw is not None:
        L.capsule(fx, fy, fx + 0.9, fy, r, paw)


def draw_tail(L, sp, p, base):
    ts = sp["tail"]
    x, y = base
    n, seg = ts["n"], ts["seg"]
    # long tails stream back less (keeps them in frame); wraps (sit/sleep) are kept
    k = ts.get("ta_k", 1.0) if abs(p["ta"]) < 100 else 1.0
    a0, curl = ts["a0"] + p["ta"] * k, ts["curl"] + p["tc"]
    pts = [(x, y)]
    for i in range(n):
        amp = 0.45 + 0.55 * i / max(1, n - 1)
        a = math.radians(a0 + curl * i + p["tsw"] * amp * math.sin(p["tph"] - ts["lag"] * i))
        x += -math.cos(a) * seg
        y += -math.sin(a) * seg
        pts.append((x, y))
    for i in range(n):
        r0 = ts["r0"] + (ts["r1"] - ts["r0"]) * i / n
        r1 = ts["r0"] + (ts["r1"] - ts["r0"]) * (i + 1) / n
        col = ts["col"](i, n) if callable(ts["col"]) else ts["col"]
        L.capsule(pts[i][0], pts[i][1], pts[i + 1][0], pts[i + 1][1], r0, col, r1)
    if ts.get("tip"):
        ts["tip"](L, pts, p)
    return pts


def draw_ear(L, e, gx, gy, delta):
    bx, by = gx + e["base"][0], gy + e["base"][1]
    a = math.radians(e["ang"] + delta)
    dx, dy = -math.sin(a), -math.cos(a)
    nx, ny = math.cos(a), -math.sin(a)
    if e.get("round"):
        r = e["r"]
        cx, cy = bx + dx * r * 0.45, by + dy * r * 0.45
        L.ellipse(cx, cy, r, r, e["col"])
        if e.get("inner"):
            L.ellipse(cx + 0.3, cy + 0.3, r * 0.5, r * 0.5, e["inner"])
        return
    ln, w = e["len"], e["w"]
    tip = (bx + dx * ln, by + dy * ln)
    L.poly([(bx - nx * w / 2 - dx * 1.5, by - ny * w / 2 - dy * 1.5), tip,
            (bx + nx * w / 2 - dx * 1.5, by + ny * w / 2 - dy * 1.5)], e["col"])
    if e.get("inner"):
        L.poly([(bx - nx * (w / 2 - 1.2), by - ny * (w / 2 - 1.2)),
                (bx + dx * (ln - 2.0), by + dy * (ln - 2.0)),
                (bx + nx * (w / 2 - 1.2), by + ny * (w / 2 - 1.2))], e["inner"])
    if e.get("tipcol"):
        L.poly([(bx + dx * (ln - 2.2) - nx * 1.2, by + dy * (ln - 2.2) - ny * 1.2), tip,
                (bx + dx * (ln - 2.2) + nx * 1.2, by + dy * (ln - 2.2) + ny * 1.2)], e["tipcol"])


def render_quad(sp, p):
    W, H = sp["size"]
    sx, sy, ang = p["sx"], p["sy"], p["ang"]
    cx = rnd(sp["bpos"][0] + p["x"])
    cy = rnd(sp["bpos"][1] + p["y"])

    def bp(lx, ly):
        X, Y = rot(lx * sx, ly * sy, ang)
        return cx + X, cy + Y

    rx, ry = sp["body"][0] * sx, sp["body"][1] * sy
    nx_, ny_ = bp(*sp["neck"])
    hw, hh = sp["head_size"]
    ax, ay = sp["head_anchor"]
    gx = rnd(nx_ + sp["head_off"][0] + p["hx"] - ax)
    gy = rnd(ny_ + sp["head_off"][1] + p["hy"] - ay)
    if p["head_ground"]:
        gy = H - 1 - hh + p["hy"]
        gx = rnd(nx_ + sp["head_off"][0] + p["hx"] - ax)
    g = dict(bp=bp, cx=cx, cy=cy, rx=rx, ry=ry, p=p, sp=sp, W=W, H=H, gx=gx, gy=gy)
    if sp.get("mouth"):
        g["mouth"] = (gx + sp["mouth"][0], gy + sp["mouth"][1])
    hooks = sp.get("hooks", {})
    st = Stack(W, H)

    # legs: 0 far back, 1 far front, 2 near back, 3 near front
    hips = [bp(*sp["hipB"]), bp(*sp["hipF"])]
    fd = sp.get("far_d", (1.0, -0.5))
    legs = []
    for i, (which, near) in enumerate(((0, False), (1, False), (0, True), (1, True))):
        hx, hy = hips[which]
        if not near:
            hx, hy = hx + fd[0], hy + fd[1]
        mode, dx, dy = p["feet"][i]
        if mode == "g":
            fx = sp["rest_hips"][which][0] + sp.get("foot_dx", (0, 0))[which] + (0 if near else fd[0]) + dx
            fy = sp["gy"] + dy
        else:
            fx, fy = hx + dx, hy + dy
        legs.append(((hx, hy), (fx, fy), 1 if which == 1 else -1, near, which))
    g["feet"] = [l[1] for l in legs]

    def draw_legs(L, near):
        for hip, foot, bend, nr, which in legs:
            if nr != near:
                continue
            up = sp["legcol"] if near else sp["farcol"]
            low = sp.get("lowcol", sp["legcol"]) if near else sp.get("farlow", sp["farcol"])
            paw = sp.get("paw") if near else sp.get("farpaw", sp.get("paw"))
            if p["legs"] == "stand":
                draw_leg(L, hip, foot, sp["leg_len"], bend, sp["leg_r"], up, low, paw)
            elif p["legs"] == "sit":
                if which == 1:
                    draw_leg(L, hip, foot, sp["leg_len"], bend, sp["leg_r"], up, low, paw)
                else:
                    r = sp["leg_r"]
                    if near:
                        L.ellipse(hip[0] + 0.5, hip[1] - 0.5, r * 2.3, r * 1.9, sp["fur"], -20)
                    L.capsule(foot[0], foot[1], foot[0] + 1.8, foot[1], r, paw or low)
            elif p["legs"] == "tuck":
                r = sp["leg_r"]
                if which == 1:
                    L.capsule(foot[0] - 1, foot[1], foot[0] + 1.5, foot[1], r, paw or low)
                elif near:
                    L.ellipse(hip[0], hip[1] - 0.5, r * 2.2, r * 1.7, sp["fur"])

    tailL = st.layer()
    if sp.get("tail"):
        g["tail_pts"] = draw_tail(tailL, sp, p, bp(*sp["tail"]["base"]))
    if not p["tail_front"]:
        st.add(tailL)
    if "back" in hooks:
        L = st.layer()
        hooks["back"](L, g)
        st.add(L)
    L = st.layer()
    draw_legs(L, False)
    st.add(L)
    L = st.layer()
    L.ellipse(cx, cy, rx, ry, sp["fur"], ang)
    if sp.get("belly"):
        bxl, byl, brx, bry = sp.get("belly_geo", (0.25, 0.5, 0.7, 0.55))
        bcx, bcy = bp(sp["body"][0] * bxl, sp["body"][1] * byl)
        L.ellipse(bcx, bcy, rx * brx, ry * bry, sp["belly"], ang, clip=L.copy())
    if "body" in hooks:
        hooks["body"](L, g)
    draw_legs(L, True)
    st.add(L)
    if p["tail_front"]:
        st.add(tailL)
    if "neck" in hooks:
        L = st.layer()
        hooks["neck"](L, g)
        st.add(L)
    for i, e in enumerate(sp.get("ears", [])):
        L = st.layer()
        draw_ear(L, e, gx, gy, p["ears"][i])
        st.add(L)
    L = st.layer()
    if "head" in hooks:
        hooks["head"](L, g)
    else:
        L.blit(p["x2"].get("grid", sp["head"]), gx, gy, sp["pal"])
    for ex, ey in sp["eyes"]:
        eye(L, gx + ex, gy + ey, p["eyes"])
    if p["mouth"]:
        mx, my = g["mouth"]
        mouth(L, mx, my, p["mouth"])
    if "face" in hooks:
        hooks["face"](L, g)
    st.add(L)
    if "front" in hooks:
        L = st.layer()
        hooks["front"](L, g)
        st.add(L)
    for fn, ol in p["fx"]:
        L = st.layer()
        fn(L, g)
        st.add(L, ol)
    return st.out, g


def lagged(seq, i, k=1):
    return seq[(i - k) % len(seq)]


# generic quadruped animations: each returns a list of poses
def q_idle(sp, n=8):
    out = []
    for i in range(n):
        t = i / n
        s = math.sin(TAU * t)
        p = qpose(sp, t, sy=1 + 0.05 * s, sx=1 - 0.02 * s, hy=rnd(-0.8 * math.sin(TAU * t - 1.1)))
        p["eyes"] = {5: "half", 6: "closed"}.get(i, "open") if n == 8 else ("closed" if i == n - 2 else "open")
        out.append(p)
    return out


def q_walk(sp, n=8):
    st, lf = sp.get("stride", 2.4), sp.get("lift", 1.8)
    ys = [rnd(-0.5 + 0.5 * math.cos(2 * TAU * i / n)) for i in range(n)]
    out = []
    for i in range(n):
        t = i / n
        ph = [t + 0.5, t + 0.75, t, t + 0.25]
        feet = [("g",) + foot_cycle(ph[k], st, lf) for k in range(4)]
        out.append(qpose(sp, t, feet=feet, y=ys[i], hy=lagged(ys, i) - ys[i], ang=1.2 * math.sin(TAU * t),
                         ears=(4 * math.sin(2 * TAU * t - 1.4), 4 * math.sin(2 * TAU * t - 1.9)),
                         tsw=sp["tail"]["sway"] * 1.4 if sp.get("tail") else 0))
    return out


def q_run(sp, n=6, low=0.0, ears=28, mouth_="open", eyes="open", stretch=1.0):
    st, lf = sp.get("stride", 2.4) * 1.5, sp.get("lift", 1.8) * 1.5
    ys = [rnd(-1.0 - 1.4 * math.sin(TAU * i / n) + low) for i in range(n)]
    out = []
    for i in range(n):
        t = i / n
        ph = [t + 0.1, t + 0.6, t, t + 0.5]
        feet = []
        for k in range(4):
            fx, fy = foot_cycle(ph[k], st, lf)
            feet.append(("g", fx, fy + max(0, -ys[i] - 1) * 0.5 * 0))
        out.append(qpose(sp, t, feet=feet, y=ys[i], hy=lagged(ys, i) - ys[i] + rnd(low * 0.6),
                         hx=rnd(low * 0.5),
                         ang=-7 * math.cos(TAU * t), sx=(1.02 + 0.04 * math.cos(TAU * t)) * stretch,
                         sy=(0.95 - 0.04 * math.cos(TAU * t)) / stretch,
                         ears=(ears + 6 * math.sin(TAU * t), ears + 6 * math.sin(TAU * t - 0.6)),
                         ta=-35, tc=-4, tsw=10, tph=TAU * t * 2, mouth=mouth_, eyes=eyes))
    return out


def q_sit(sp, n=4):
    out = []
    sit = sp.get("sit", {})
    for i in range(n):
        t = i / n
        s = math.sin(TAU * t)
        p = qpose(sp, t, legs="sit", ang=sit.get("ang", -30), x=sit.get("x", -2), y=sit.get("y", 1),
                  hx=sit.get("hx", -2), hy=sit.get("hy", 0) + rnd(-0.6 * math.sin(TAU * t - 1)),
                  sy=1 + 0.045 * s, tail_front=sit.get("tail_front", True),
                  ta=sit.get("ta", -150), tc=sit.get("tc", -30), tsw=3,
                  feet=[("g", 3.5, 0), ("g", sit.get("fdx", 0), 0), ("g", 2.0, 0), ("g", sit.get("fdx", 0) + 1, 0)])
        p["eyes"] = "half" if i == 2 else "open"
        out.append(p)
    return out


def q_sleep(sp, n=4):
    out = []
    H = sp["size"][1]
    sl = sp.get("sleep", {})
    for i in range(n):
        t = i / n
        s = math.sin(TAU * t)
        sy = 0.8 + 0.05 * s
        y = (H - 1.5) - sp["body"][1] * sy - sp["bpos"][1]
        out.append(qpose(sp, t, legs="tuck", sx=1.08 - 0.02 * s, sy=sy, y=y, x=sl.get("x", -1),
                         head_ground=True, hx=sl.get("hx", 1), hy=0,
                         ears=(sl.get("ears", 25),) * 2, eyes="closed", tail_front=True,
                         ta=sl.get("ta", -160), tc=sl.get("tc", -32), tsw=2,
                         feet=[("g", 0, 0), ("g", sl.get("paw", 4), 0), ("g", 0, 0), ("g", sl.get("paw", 4) + 1, 0)]))
    return out


def q_jump(sp, n=4):
    L = sp["leg_len"]
    return [
        qpose(sp, 0.0, y=1.5, sx=1.1, sy=0.88, hy=1, ears=(12, 12), ta=-15),
        qpose(sp, 0.25, y=3, sx=1.16, sy=0.8, hy=2, ang=3, ears=(22, 22), ta=-25, eyes="squint"),
        qpose(sp, 0.5, y=-2.5, ang=-18, sx=0.94, sy=1.1, hy=-1, ears=(30, 30), ta=-45, eyes="wide", mouth="open",
              feet=[("g", -3, 0), ("r", 3, L * 0.55), ("g", -2, 0), ("r", 3.5, L * 0.5)]),
        qpose(sp, 0.75, y=-3.5, ang=-12, sy=1.05, ears=(34, 34), ta=-50, eyes="wide", mouth="open",
              feet=[("r", -4, L * 0.6), ("r", 3, L * 0.5), ("r", -3.5, L * 0.65), ("r", 3.5, L * 0.45)]),
    ]


def q_fall(sp, n=4):
    out = []
    for i in range(n):
        t = i / n
        a = TAU * t
        feet = [("r", -3 + 1.5 * math.sin(a + 0.0), -1.5 + 1.5 * math.cos(a)),
                ("r", 3 + 1.5 * math.sin(a + 2.0), -1.5 + 1.5 * math.cos(a + 2.0)),
                ("r", -3.5 + 1.5 * math.sin(a + 1.0), -0.5 + 1.5 * math.cos(a + 1.0)),
                ("r", 3.5 + 1.5 * math.sin(a + 3.0), -0.5 + 1.5 * math.cos(a + 3.0))]
        out.append(qpose(sp, t, y=-2 + rnd(0.6 * math.sin(a)), ang=3 * math.sin(a), feet=feet,
                         ears=(-18 + 10 * math.sin(a * 2), -18 + 10 * math.sin(a * 2 - 0.8)),
                         ta=55, tsw=18, tph=a * 2, eyes="wide", mouth="o", hy=-1))
    return out


def q_dragged(sp, n=6):
    d = sp.get("drag", {})
    out = []
    L = sp["leg_len"]
    for i in range(n):
        t = i / n
        a = TAU * t
        feet = [("r", 1.6 * math.sin(a + k * 1.7), L * 0.95 - 0.8 * abs(math.cos(a + k))) for k in range(4)]
        out.append(qpose(sp, t, ang=d.get("ang", -78) + 7 * math.sin(a), x=d.get("x", 2), y=d.get("y", -1),
                         hx=d.get("hx", 0), hy=d.get("hy", 0),
                         feet=feet, ears=(14 + 6 * math.sin(a - 1), 14 + 6 * math.sin(a - 1.4)),
                         ta=d.get("ta", -60), tc=0, tsw=16, tph=a, eyes="open" if i % 3 else "half",
                         mouth=None))
    return out


def q_land(sp, n=4):
    return [
        qpose(sp, 0.0, y=3, sx=1.24, sy=0.76, hy=2, ears=(38, 38), ta=-30, eyes="squint",
              feet=[("g", -1.5, 0), ("g", 1.5, 0), ("g", -1.5, 0), ("g", 1.5, 0)]),
        qpose(sp, 0.25, y=2, sx=1.12, sy=0.86, hy=1, ears=(22, 22), ta=-15, eyes="half"),
        qpose(sp, 0.5, y=-1, sx=0.96, sy=1.07, hy=-1, ears=(-6, -6), ta=10),
        qpose(sp, 0.75, ears=(0, 0)),
    ]


def q_happy(sp, n=8):
    out = []
    ys = []
    for i in range(n):
        t = i / n
        ys.append(-3.5 * math.sin(math.pi * t))
    for i in range(n):
        t = i / n
        y = ys[i]
        squash = 1.0 if i else 0.0
        p = qpose(sp, t, y=y, sx=1.1 if i == 0 else (1.0 - 0.03 * math.sin(math.pi * t)),
                  sy=0.88 if i == 0 else (1.0 + 0.05 * math.sin(math.pi * t)),
                  hy=rnd(lagged(ys, i) - y) if i else 1,
                  feet=[("g", -0.5 * squash * math.sin(math.pi * t), y * 0.85)] * 2 +
                       [("g", 0.5 * math.sin(math.pi * t), y * 0.85)] * 2,
                  ears=(14 * math.sin(TAU * t - 1.2), 14 * math.sin(TAU * t - 1.6)),
                  ta=25, tsw=34, tph=TAU * t * 2, eyes="happy", mouth="open")
        out.append(p)
    return out


def q_sad(sp, n=6):
    out = []
    ex, ey = sp["eyes"][1]
    for i in range(n):
        t = i / n
        s = math.sin(TAU * t)
        p = qpose(sp, t, y=1, sy=0.95 + 0.03 * s, hy=3 + rnd(0.6 * s), hx=-1,
                  ears=(sp.get("droop", 75),) * 2, ta=-75, tc=-4, tsw=3, eyes="sad")

        def tr(L, g, i=i):
            tear(L, g["gx"] + ex + 1, g["gy"] + ey + 3, i)
        p["fx"] = [(tr, False)]
        out.append(p)
    return out


def q_alert(sp, n=4):
    return [
        qpose(sp, 0.0, y=-2, sx=0.95, sy=1.08, hy=-2, ears=(-16, -16), ta=35, tsw=0, eyes="wide",
              feet=[("g", 0, -2)] * 4),
        qpose(sp, 0.25, y=-1, sy=1.04, hy=-2, ears=(-14, -14), ta=35, tsw=0, eyes="wide"),
        qpose(sp, 0.5, y=0, hy=-1, ears=(-12, -12), ta=30, tsw=2, eyes="wide"),
        qpose(sp, 0.75, y=0, hy=-1, ears=(-12, -12), ta=30, tsw=2, eyes="open"),
    ]


REQUIRED = [  # name, builder, fps, loop
    ("idle", q_idle, 8, True), ("walk", q_walk, 10, True), ("run", q_run, 14, True),
    ("sit", q_sit, 6, True), ("sleep", q_sleep, 4, True), ("jump", q_jump, 12, False),
    ("fall", q_fall, 10, True), ("dragged", q_dragged, 10, True), ("land", q_land, 12, False),
    ("happy", q_happy, 10, True), ("sad", q_sad, 6, True), ("alert", q_alert, 10, False),
]
ORDER = [r[0] for r in REQUIRED]


def quad_anims(sp):
    anims = {}
    for name, fn, fps, loop in REQUIRED:
        poses = fn(sp)
        fl = sp.get("flourish")
        for i, p in enumerate(poses):
            if fl:
                fl(name, p, i, len(poses))
        anims[name] = dict(poses=poses, fps=fps, loop=loop)
    return anims


def finish_quad(sp, anims):
    """Renders the poses of every animation."""
    out = {}
    for name, a in anims.items():
        if "frames" in a:  # drawn already (turned, composed)
            out[name] = a
            continue
        frames, geos = [], []
        for p in a["poses"]:
            c, g = render_quad(sp, p)
            frames.append(c)
            geos.append(g)
        out[name] = dict(a, frames=frames, geos=geos)
        out[name].pop("poses", None)
    return out


# ------------------------------------------------------------------ species
def head_pal(fur, sec, **extra):
    pal = dict(P)
    pal.update({"1": fur.l, "2": fur.b, "3": fur.d, "4": sec.l, "5": sec.b, "6": sec.d})
    pal.update({k: rgb(v) for k, v in extra.items()})
    return pal


def check_grid(name, grid):
    w = len(grid[0])
    for i, r in enumerate(grid):
        assert len(r) == w, f"{name} row {i}: {len(r)} != {w}: {r!r}"
    return w, len(grid)


# --- shiba ---------------------------------------------------------------
SHIBA_FUR = Shade("#ffb45c", "#f28a2e", "#b95a17")
SHIBA_CREAM = Shade("#fffdf6", "#f8e8cc", "#dcbf98")
SHIBA_HEAD = [
    "..111111111..",
    ".11222222221.",
    "1122222222221",
    "1225522255223",
    "1222222222223",
    "1222222222223",
    "2552222255553",
    "25552225555kk",
    "355555555k55.",
    ".35555555555.",
    "..333555553..",
]


def shiba():
    def tail_col(i, n):
        return SHIBA_CREAM.b if i >= n - 1 else SHIBA_FUR.b

    sp = dict(
        id="shiba", name="Shiba", personality="hyper", size=(32, 32),
        fur=SHIBA_FUR, belly=SHIBA_CREAM, belly_geo=(0.35, 0.55, 0.65, 0.55),
        body=(6.5, 4.5), bpos=(14, 22), hipB=(-3.5, 2.5), hipF=(3.5, 2.5), leg_r=1.5,
        legcol=SHIBA_FUR.b, farcol=SHIBA_FUR.d, lowcol=SHIBA_FUR.b, paw=SHIBA_CREAM.b, farpaw=SHIBA_CREAM.d,
        neck=(5, -3), head_off=(3, -5), head=SHIBA_HEAD, head_anchor=(6, 5),
        pal=head_pal(SHIBA_FUR, SHIBA_CREAM), eyes=[(4, 4), (8, 4)], mouth=(9, 9),
        ears=[dict(base=(3.5, 1.5), w=5, len=5.5, ang=10, col=SHIBA_FUR.d, inner=SHIBA_CREAM.d),
              dict(base=(9, 1.5), w=5, len=5.5, ang=-8, col=SHIBA_FUR.b, inner=SHIBA_CREAM.b)],
        tail=dict(base=(-5.5, -2), n=5, seg=2.1, r0=1.9, r1=1.4, a0=80, curl=42, sway=8, col=tail_col),
        stride=2.4, lift=1.8,
        sit=dict(ang=-32, x=-2, y=1, hx=-2, hy=0),
        drag=dict(),
    )
    sp["head_size"] = check_grid("shiba", SHIBA_HEAD)
    quad_setup(sp)

    def flourish(name, p, i, n):
        if name == "idle":  # curly tail wag
            p["tsw"] = 14
            p["tph"] = TAU * p["t"] * 2
        if name == "sit":
            p["ta"], p["tc"] = 0, 0  # tail stays curled up behind
            p["tail_front"] = False
    sp["flourish"] = flourish
    anims = quad_anims(sp)
    anims["zoomies"] = dict(poses=q_run(sp, n=6, low=1.5, ears=60, mouth_="tongue", eyes="wide", stretch=1.1),
                            fps=16, loop=True, motion="dash")
    for p in anims["zoomies"]["poses"]:
        p["ta"], p["tc"] = -60, -6
    anims["run"]["poses"] = [dict(p, mouth="tongue") for p in anims["run"]["poses"]]
    sp["signature"] = ["zoomies"]
    return sp, anims


# --- tabby ---------------------------------------------------------------
TABBY_FUR = Shade("#d3d9e3", "#a3abba", "#737b8c")
TABBY_WHITE = Shade("#ffffff", "#f1efe8", "#cfd2da")
TABBY_STRIPE = rgb("#5b6273")
TABBY_HEAD = [
    "..111111111..",
    ".11S2S2S2211.",
    "112S2S2S22221",
    "1222222222223",
    "1222222222223",
    "S222222222223",
    "S22222222444m",
    "2S2222244444.",
    "32222244k4k4.",
    ".3332244444..",
    "...33333333..",
]


def tabby():
    def tail_col(i, n):
        return TABBY_STRIPE if i % 2 == 1 or i == n - 1 else TABBY_FUR.b

    def stripes(L, g):
        bp = g["bp"]
        clip = L.copy()
        for lx in (-3.5, -0.5, 2.5):
            x0, y0 = bp(lx, -4.6)
            x1, y1 = bp(lx - 0.8, -1.2)
            L.capsule(x0, y0, x1, y1, 0.6, TABBY_STRIPE, clip=clip)

    sp = dict(
        id="tabby", name="Tabby", personality="lazy", size=(32, 32),
        fur=TABBY_FUR, belly=TABBY_WHITE, belly_geo=(0.4, 0.6, 0.6, 0.5),
        body=(6.5, 4), bpos=(14, 22.5), hipB=(-3.7, 2), hipF=(3.7, 2), leg_r=1.3,
        legcol=TABBY_FUR.b, farcol=TABBY_FUR.d, paw=TABBY_WHITE.b, farpaw=TABBY_WHITE.d,
        neck=(5.5, -2.5), head_off=(3, -5), head=TABBY_HEAD, head_anchor=(6, 5),
        pal=head_pal(TABBY_FUR, TABBY_WHITE, S="#5b6273", m="#ff8fbd"), eyes=[(4, 4), (8, 4)], mouth=(9, 9),
        ears=[dict(base=(3, 1.5), w=5, len=5, ang=4, col=TABBY_FUR.d, inner=rgb("#e88aac")),
              dict(base=(9, 1.5), w=5, len=5, ang=-6, col=TABBY_FUR.b, inner=rgb("#ff9cc4"))],
        tail=dict(base=(-6, -1.5), n=7, seg=1.7, r0=1.3, r1=1.1, a0=45, curl=10, ta_k=0.15, sway=10, col=tail_col),
        hooks=dict(body=stripes), stride=2.6, lift=1.6,
        sit=dict(ang=-34, x=-2, y=1, hx=-2),
    )
    sp["head_size"] = check_grid("tabby", TABBY_HEAD)
    quad_setup(sp)

    def flourish(name, p, i, n):
        if name == "idle":  # tail-tip flick and a slow blink
            p["tsw"] = 6 + 14 * max(0, math.sin(TAU * p["t"] * 2))
            p["eyes"] = {4: "half", 5: "closed", 6: "closed", 7: "half"}.get(i, "open")
            p["ears"] = (0, -10 if i == 2 else 0)
    sp["flourish"] = flourish
    anims = quad_anims(sp)
    # downward-dog stretch
    poses = []
    n = 8
    for i in range(n):
        t = i / (n - 1)
        s = math.sin(math.pi * t)
        poses.append(qpose(sp, t, ang=15 * s, y=1.2 * s, x=-0.5 * s, hx=rnd(2 * s), hy=rnd(3.2 * s),
                           feet=[("g", 0, 0), ("g", 4.5 * s, 0), ("g", 0, 0), ("g", 5 * s, 0)],
                           ears=(18 * s, 18 * s), ta=55 * s, tc=-6 * s, tsw=4,
                           eyes="closed" if s > 0.6 else ("half" if s > 0.3 else "open"),
                           mouth="open" if 0.85 < s else None))
    anims["stretch"] = dict(poses=poses, fps=8, loop=False)
    # kneading while sitting
    poses = []
    n = 6
    for i in range(n):
        t = i / n
        a = TAU * t
        p = qpose(sp, t, legs="sit", ang=-26 + 2 * math.sin(a), x=-2, y=1, hx=-1, hy=rnd(0.5 * math.sin(a)),
                  tail_front=True, ta=-150, tc=-30, tsw=5,
                  feet=[("g", 3.5, 0), ("g", 1, -2.5 * max(0, math.sin(a + math.pi))),
                        ("g", 2, 0), ("g", 2, -2.5 * max(0, math.sin(a)))],
                  eyes="happy", mouth=None)
        poses.append(p)
    anims["knead"] = dict(poses=poses, fps=8, loop=True)
    cat_climbing(sp, anims)
    sp["signature"] = ["stretch", "knead"]
    sp["moves"] = {"wall_climb": {"speed": 34, "slips": True, "look": True, "pull_dx": 9}}
    sp["carry"] = {"style": "limp"}
    return sp, anims


def claws(L, g):
    """Pale claw tips just past each planted paw (they grip the wall)."""
    for fx_, fy_ in g["feet"]:
        L.put(fx_ + 1.6, fy_ + 1.4, P["W"])


def cat_climbing(sp, anims):
    """A cat on a wall: climbing (a scramble on the "ground", turned a quarter
    so the wall is on the right), clinging and looking round, slipping,
    pulling up over a ledge, kicking off with a twist, and the limp scruff
    dangle when picked up."""
    L = sp["leg_len"]

    def wall_pose(t, feet, **kw):
        base = dict(y=1.2, sx=1.1, sy=0.9, ears=(16, 16), ta=-45, tc=4, tsw=12, tph=TAU * t)
        base.update(kw)
        p = qpose(sp, t, feet=feet, **base)
        p["fx"] = p["fx"] + [(claws, False)]
        return p

    def turned(poses):
        return [rot90ccw(render_quad(sp, p)[0]) for p in poses]

    # climbing: diagonal pairs reach up together, the body heaves with them
    poses = []
    n = 8
    for i in range(n):
        t = i / n
        ph = [t, t + 0.5, t + 0.5, t]
        feet = [("g",) + foot_cycle(ph[k], 3.4, 2.4) for k in range(4)]
        heave = 0.9 * math.sin(TAU * t * 2)
        poses.append(wall_pose(t, feet, x=heave, ang=2 * math.sin(TAU * t),
                               hx=rnd(0.6 * math.sin(TAU * t * 2 - 0.8)), eyes="open"))
    anims["climb_wall"] = dict(frames=turned(poses), fps=12, loop=True, anchor=[30, 16])
    # clinging: all four planted, a look round (the head lifts off the wall), ears and tail twitch
    poses = []
    for i in range(6):
        t = i / 6
        look = [0, 1, 2, 2, 1, 0][i]
        feet = [("g", -2.5, 0), ("g", 2.8, 0), ("g", -2, 0), ("g", 3.2, 0)]
        poses.append(wall_pose(t, feet, hy=-look, hx=-look // 2, ears=(8 - 6 * look, 12 - 8 * (i % 2)),
                               tsw=16, eyes="closed" if i == 5 else ("wide" if look == 2 else "open")))
    anims["wall_cling"] = dict(frames=turned(poses), fps=6, loop=True, anchor=[30, 16])
    # slipping: front paws stretched up stiff, back legs splayed, scrape lines above the paws
    poses = []
    for i in range(4):
        t = i / 4
        feet = [("g", -3.5 - (i % 2), 0), ("g", 4.5, -0.5), ("g", -4 + (i % 2), 0), ("g", 5, -0.5)]

        def scrape(Lr, g, i=i):
            for k, (fx_, fy_) in enumerate(g["feet"]):
                if k % 2:
                    for j in range(2 + i % 2):
                        Lr.put(fx_ + 2.5 + j, fy_ + 1.4, P["W"] if j == 0 else P["S"])
        p = wall_pose(t, feet, y=0.4, x=-1.2, sx=1.15, sy=0.88, ears=(34, 30), ta=-40, tsw=22,
                      eyes="wide", mouth="o", hy=-1)
        p["fx"] = p["fx"] + [(scrape, False)]
        poses.append(p)
    anims["wall_slip"] = dict(frames=turned(poses), fps=12, loop=True, anchor=[30, 16])

    # pulling up: the ledge corner is pixel (10, 8): hooked on with the front paws, a heave, hind legs scrabbling
    W, H = sp["size"]
    frames = []
    for i, (lift, scrab) in enumerate(((0, 0), (1, 1), (3, 2), (5, 3), (7, 2), (9, 1))):
        feet = [("g", -3 + scrab * 1.2 * (-1) ** i, 0), ("r", 6.5, L * 0.55), ("g", -2.4 - scrab * (-1) ** i, 0),
                ("r", 7.5, L * 0.5)]
        p = qpose(sp, i / 6, feet=feet, y=1.0, sx=1.06, sy=0.92, ears=(10, 10), ta=-45, tc=3, tsw=14,
                  tph=TAU * i / 6, eyes="squint" if i in (2, 3, 4) else "open", mouth="open" if i == 3 else None)
        c = rot90ccw(render_quad(sp, p)[0])
        # contact column 30 -> 10; head up past the ledge as it heaves
        fr = Canvas(W, H)
        stamp(fr, c, -20, 5 - lift)
        # forepaws hooked over the corner
        Lp = Canvas(W, H)
        for k, px in enumerate((12, 15)):
            Lp.capsule(9.5, 9.5 - lift * 0.3, px, 7.5, 1.2, TABBY_FUR.b if k else TABBY_FUR.d)
            Lp.capsule(px, 7.5, px + 0.8, 7.5, 1.2, TABBY_WHITE.b)
        stamp(fr, Lp.outlined())
        frames.append(fr)
    anims["pull_up"] = dict(frames=frames, fps=12, loop=False, anchor=[10, 8])

    # pulling over: now the corner is pixel (10, 23); chest on the ledge, a scramble, standing on it
    frames = []
    stand = render_quad(sp, qpose(sp, 0, ears=(4, 4)))[0]
    keys = [(-58, 4, -6, "squint"), (-38, 6, -4, "open"), (-18, 7, -2, "open"), (-6, 8, -1, "open")]
    for i, (ang, dx, dy, eyes) in enumerate(keys):
        feet = [("r", -1.5, L * (0.8 if i < 2 else 0.95)), ("g", 0, 0), ("r", -2.5 + i, L * 0.9), ("g", 1, 0)]
        if i >= 2:
            feet[0] = ("g", -0.5, 0)
            feet[2] = ("g", 0.5, 0)
        p = qpose(sp, i / 6, feet=feet, ang=ang, ears=(10, 10), ta=-20 + 15 * i, tsw=10, eyes=eyes,
                  x=-2 + i, y=-2 + i * 0.5)
        c = render_quad(sp, p)[0]
        fr = Canvas(W, H)
        stamp(fr, rotated(c, 0), dx, dy)
        frames.append(fr)
    frames.append(stand.shifted(3, -8))
    frames.append(stand.shifted(3, -8))
    anims["pull_over"] = dict(frames=frames, fps=12, loop=False, anchor=[10, 23])

    # kicking off: crouch into the wall, push, turn away in the air (facing away at the end)
    poses = [wall_pose(0, [("g", -1.5, 0), ("g", 1.5, 0), ("g", -1, 0), ("g", 2, 0)], y=2.5, sx=1.0, sy=0.84,
                       ears=(30, 30), eyes="squint"),
             wall_pose(0.2, [("g", -1, 0), ("g", 1, 0), ("g", -0.5, 0), ("g", 1.5, 0)], y=3.2, sx=0.96, sy=0.8,
                       ears=(34, 34), eyes="squint")]
    frames = turned(poses)
    jump = render_quad(sp, qpose(sp, 0.5, ang=-20, ears=(30, 30), ta=-50, eyes="wide", mouth="open",
                                 feet=[("r", -3, L * 0.6), ("r", 4, L * 0.45), ("r", -3.5, L * 0.6),
                                       ("r", 4.5, L * 0.4)]))[0]
    frames.append(rotated(rot90ccw(jump), -35).shifted(-4, 0))
    twist_poses = []
    for i, (ang, tw) in enumerate(((-30, 0), (10, 1), (20, 2))):
        a = TAU * i / 3
        feet = [("r", -3 + 1.5 * math.sin(a), L * 0.75), ("r", 3.5, L * 0.7),
                ("r", -3.5 + 1.5 * math.sin(a + 1), L * 0.8), ("r", 4, L * 0.75)]
        twist_poses.append(qpose(sp, i / 3, ang=ang, feet=feet, ears=(-10, -10), ta=40 - 20 * tw, tsw=20,
                                 tph=a, eyes="wide", hy=-1))
    for k, p in enumerate(twist_poses):
        c = mirrored(render_quad(sp, p)[0])
        frames.append(c.shifted(-6 + k, -2 + k))
    anims["wall_jump"] = dict(frames=frames, fps=12, loop=False, anchor=[30, 16])
    # twisting in the air: front half turns first, paws reach down for the landing
    poses = []
    for i in range(4):
        a = TAU * i / 4
        feet = [("r", -3.5 + 1.2 * math.sin(a), L * 0.85), ("r", 3.8 + 0.8 * math.sin(a + 2), L * 0.8),
                ("r", -4 + 1.2 * math.sin(a + 1), L * 0.9), ("r", 4.3, L * 0.85)]
        poses.append(qpose(sp, i / 4, ang=12 * math.sin(a), y=-1, feet=feet, ears=(-14, -10), ta=60, tsw=24, tph=a * 2,
                           eyes="wide", hy=-1))
    anims["twist"] = dict(poses=poses, fps=12, loop=True)
    # held by the scruff: hangs limp, paws dangling, a slow happy blink, the tail swishing
    d = sp.get("drag", {})
    poses = []
    for i in range(8):
        t = i / 8
        a = TAU * t
        feet = [("r", 0.6 * math.sin(a + k), L * 1.0) for k in range(4)]
        poses.append(qpose(sp, t, ang=d.get("ang", -80) + 4 * math.sin(a), x=d.get("x", 2), y=d.get("y", -1),
                           feet=feet, ears=(6, 6), ta=-60, tc=8, tsw=34, tph=a,
                           eyes={3: "half", 4: "closed", 5: "half"}.get(i, "open")))
    anims["dragged"] = dict(poses=poses, fps=8, loop=True)


# --- lion ----------------------------------------------------------------
LION_FUR = Shade("#ffd27a", "#f2a744", "#c27424")
LION_MUZZLE = Shade("#fff8e6", "#ffe9bf", "#e4c48e")
LION_MANE = Shade("#e0773a", "#b9532a", "#87381c")
LION_HEAD = [
    "...1111111...",
    "..112222221..",
    ".11222222221.",
    ".12222222222.",
    "1222222222223",
    "1222222222223",
    "1222222244443",
    "222222244nn4.",
    "322222444k44.",
    ".3322444k4k..",
    "...3334443...",
]


def lion():
    def tail_col(i, n):
        return LION_FUR.b

    def tuft(L, pts, p):
        x, y = pts[-1]
        L.ellipse(x, y, 2.0, 2.0, LION_MANE)

    def mane(L, g):
        p = g["p"]
        puff = p["x2"].get("puff", 0.0)
        hx = g["gx"] + 6
        hy = g["gy"] + 5
        t = p["t"]
        R = 7.2 + 0.5 * puff
        L.ellipse(hx - 1, hy + 0.5, R, R * 0.98, LION_MANE)
        for k in range(12):
            a = TAU * k / 12 + 0.15 * math.sin(TAU * t + k)
            sway = 0.6 * math.sin(TAU * t * (2 if puff else 1) - k * 0.5)
            r = R + 0.6 + sway + 0.6 * puff
            x = hx - 1 + math.cos(a) * r
            y = hy + 0.5 + math.sin(a) * r
            if x > hx + 5 and y > hy:  # keep the muzzle clear
                continue
            L.disc(x, y, 1.6 + 0.3 * puff, LION_MANE.d if math.sin(a) > 0.3 else LION_MANE.b)

    sp = dict(
        id="lion", name="Lion", personality="proud", size=(32, 32),
        fur=LION_FUR, belly=LION_MUZZLE, belly_geo=(0.3, 0.6, 0.6, 0.45),
        body=(7, 4.8), bpos=(13, 21.5), hipB=(-4, 2.5), hipF=(4, 2.5), leg_r=1.7,
        legcol=LION_FUR.b, farcol=LION_FUR.d, paw=LION_FUR.l, farpaw=LION_FUR.d,
        neck=(5.5, -3), head_off=(3, -4), head=LION_HEAD, head_anchor=(6, 5),
        pal=head_pal(LION_FUR, LION_MUZZLE, n="#5a2e1e"), eyes=[(4, 4), (8, 4)], mouth=(8, 9),
        ears=[dict(round=True, base=(2.5, 1.5), r=2.0, ang=-20, col=LION_FUR.d, inner=LION_MANE.d),
              dict(round=True, base=(9.5, 1.0), r=2.0, ang=15, col=LION_FUR.b, inner=LION_MANE.d)],
        tail=dict(base=(-6.5, -1), n=3, seg=1.8, r0=1.1, r1=0.9, a0=70, curl=-14, ta_k=0.3, sway=8, col=tail_col, tip=tuft),
        hooks=dict(neck=mane), stride=2.6, lift=2.0, droop=40,
        sit=dict(ang=-30, x=-2, y=1, hx=-2),
    )
    sp["head_size"] = check_grid("lion", LION_HEAD)
    quad_setup(sp)

    def flourish(name, p, i, n):
        if name == "idle":
            p["tsw"] = 12
    sp["flourish"] = flourish
    anims = quad_anims(sp)
    # roar: rear back, then throw the head forward, mane puffs
    keys = [  # (hx, hy, ang, y, puff, mouth, eyes, ears)
        (-1, 0, -4, 0.5, 0.0, None, "open", 0),
        (-2, -1, -8, 1, 0.2, "open", "squint", 10),
        (-3, -2, -10, 1.5, 0.4, "open", "closed", 15),
        (0, 1, 4, 0, 1.0, "huge", "squint", 30),
        (0, 1, 4, 0, 1.1, "huge", "squint", 32),
        (0, 1, 3, 0, 0.9, "huge", "squint", 28),
        (0, 0, 1, 0, 0.6, "wide", "open", 15),
        (0, 0, 0, 0, 0.2, None, "open", 0),
    ]
    poses = []
    for i, (hx, hy, ang, y, puff, mo, ey, ea) in enumerate(keys):
        p = qpose(sp, i / 8, hx=hx, hy=hy, ang=ang, y=y, x=-1 if puff > 0.8 else 0, eyes=ey, mouth=mo, ears=(ea, ea),
                  sx=1 + 0.02 * puff, ta=20 * puff, tsw=8,
                  feet=[("g", -1 if puff > 1 else 0, 0), ("g", 1 if puff > 1 else 0, 0)] * 2)
        p["x2"] = dict(puff=puff)
        poses.append(p)
    anims["roar"] = dict(poses=poses, fps=10, loop=False)
    sp["signature"] = ["roar"]
    return sp, anims


# --- fox -----------------------------------------------------------------
FOX_FUR = Shade("#ff9a55", "#ec6a26", "#ad4317")
FOX_WHITE = Shade("#ffffff", "#f6f1e8", "#d6cdbf")
FOX_SOCK = rgb("#3b2d34")
FOX_HEAD = [
    "..11111111....",
    ".1122222221...",
    "112222222221..",
    "1222222222221.",
    "1222222222222.",
    "22222222222222",
    "442222222222kk",
    "4442222244444.",
    ".44444444k44..",
    "..444444444...",
    "...6666666....",
]


def fox():
    def tail_col(i, n):
        return FOX_WHITE.b if i >= n - 1 else (FOX_FUR.b if i < n - 2 else FOX_FUR.l)

    sp = dict(
        id="fox", name="Fox", personality="playful", size=(32, 32),
        fur=FOX_FUR, belly=FOX_WHITE, belly_geo=(0.45, 0.55, 0.55, 0.5),
        body=(6, 4), bpos=(15, 22.5), hipB=(-3.2, 2), hipF=(3.2, 2), leg_r=1.3,
        legcol=FOX_FUR.b, farcol=FOX_FUR.d, lowcol=FOX_SOCK, farlow=FOX_SOCK, paw=FOX_SOCK, farpaw=FOX_SOCK,
        neck=(4.5, -2.5), head_off=(2, -5), head=FOX_HEAD, head_anchor=(6, 5),
        pal=head_pal(FOX_FUR, FOX_WHITE), eyes=[(4, 4), (8, 4)], mouth=(9, 8),
        ears=[dict(base=(3, 1.5), w=5, len=6.5, ang=8, col=FOX_FUR.d, inner=FOX_WHITE.d, tipcol=FOX_SOCK),
              dict(base=(8.5, 1.5), w=5, len=6.5, ang=-6, col=FOX_FUR.b, inner=FOX_WHITE.b, tipcol=FOX_SOCK)],
        tail=dict(base=(-5, -1), n=5, seg=1.8, r0=1.7, r1=2.4, a0=38, curl=14, ta_k=0.2, sway=10, col=tail_col, lag=0.8),
        stride=2.5, lift=1.8,
        sit=dict(ang=-30, x=-2, y=1, hx=-2),
    )
    sp["head_size"] = check_grid("fox", FOX_HEAD)
    quad_setup(sp)

    def flourish(name, p, i, n):
        if name == "idle":  # big tail swish
            p["tsw"] = 16
    sp["flourish"] = flourish
    anims = quad_anims(sp)
    L = sp["leg_len"]
    keys = [  # crouch, wiggle, leap nose-first, land
        dict(y=1.5, x=-1, sx=1.06, sy=0.9, hy=1, hx=0, ears=(-14, -14), eyes="wide", ta=10),
        dict(y=2.5, sx=1.1, sy=0.84, hy=2, hx=1, ang=4, ears=(-16, -16), eyes="wide", ta=20, x=-1.5),
        dict(y=2.5, sx=1.1, sy=0.84, hy=2, hx=1, ang=2, ears=(-16, -16), eyes="wide", ta=30, x=-0.5, tsw=16),
        dict(y=2.5, sx=1.1, sy=0.84, hy=2, hx=1, ang=6, ears=(-16, -16), eyes="wide", ta=30, x=-1.5, tsw=16, tph=math.pi),
        dict(y=-2, x=-2, ang=-28, sx=1.12, sy=0.9, hy=-1, ears=(-4, -4), eyes="wide", mouth="open", ta=-40,
             feet=[("g", -3, 0), ("r", 4, L * 0.4), ("g", -2.5, 0), ("r", 4.5, L * 0.35)]),
        dict(y=-4, x=-2, ang=0, sx=1.12, sy=0.92, ears=(10, 10), eyes="wide", mouth="open", ta=-40,
             feet=[("r", -4, L * 0.4), ("r", 4, L * 0.4), ("r", -4, L * 0.45), ("r", 4.5, L * 0.35)]),
        dict(y=-4, x=-2, ang=32, sx=1.08, hy=1, hx=1, ears=(14, 14), eyes="squint", mouth="open", ta=40,
             feet=[("r", -3, L * 0.5), ("r", 3, L * 0.8), ("r", -3, L * 0.5), ("r", 3.5, L * 0.8)]),
        dict(y=1, x=-2, ang=18, sx=1.12, sy=0.88, hy=2, hx=1, ears=(-6, -6), eyes="happy", mouth="open", ta=50,
             feet=[("g", -1, -1.5), ("g", 1.5, 0), ("g", -1, -1.5), ("g", 2, 0)]),
    ]
    anims["pounce"] = dict(poses=[qpose(sp, i / 8, **k) for i, k in enumerate(keys)], fps=12, loop=False,
                           motion="leap")
    sp["signature"] = ["pounce"]
    return sp, anims


# --- panda ---------------------------------------------------------------
PANDA_W = Shade("#ffffff", "#f1f1ec", "#c6cad4")
PANDA_K = Shade("#4a4d66", "#34364a", "#26283a")
PANDA_HEAD = [
    "...1111111...",
    "..112222211..",
    ".11222222211.",
    "1122222222221",
    "12xx2222xx222",
    "1xxxx22xxxx22",
    "1xxxx22xxxx22",
    "12xx2222xx222",
    "2222222222kk2",
    "322222222k223",
    "..333333333..",
]
BAMBOO = Shade("#a6ec74", "#5fc44e", "#2f8a3d")


def panda():
    def band(L, g):  # black shoulders
        bp = g["bp"]
        clip = L.copy()
        x0, y0 = bp(3.5, -1)
        L.ellipse(x0, y0, 3.2 * g["p"]["sx"], 6.0 * g["p"]["sy"], PANDA_K.b, g["p"]["ang"] + 10, clip=clip)

    def bamboo(L, g):
        p = g["p"]
        if not p["x2"].get("bamboo"):
            return
        mx, my = g["mouth"]
        ch = p["x2"]["bamboo"]
        x0, y0 = mx + 0.5 + ch[0], my + 0.5 + ch[1]
        L.capsule(x0, y0, x0 + 4.5, y0 - 2.5 + ch[2], 0.6, BAMBOO.b)
        L.put(x0 + 2.3, y0 - 1.3 + ch[2] * 0.5, BAMBOO.d)
        L.capsule(x0 + 4.5, y0 - 2.5 + ch[2], x0 + 6, y0 - 4.5 + ch[2], 0.6, BAMBOO.l)

    sp = dict(
        id="panda", name="Panda", personality="lazy", size=(32, 32),
        fur=PANDA_W, body=(7.5, 5.5), bpos=(14, 21.5), hipB=(-4, 3), hipF=(4, 3), leg_r=1.9,
        legcol=PANDA_K.b, farcol=PANDA_K.d, paw=PANDA_K.l, farpaw=PANDA_K.d,
        neck=(5.5, -3.5), head_off=(2.5, -4), head=PANDA_HEAD, head_anchor=(6, 5),
        pal=head_pal(PANDA_W, PANDA_W), eyes=[(2, 5), (8, 5)], mouth=(10, 9),
        ears=[dict(round=True, base=(2.5, 1.5), r=2.3, ang=-25, col=PANDA_K.d),
              dict(round=True, base=(9.5, 1.0), r=2.3, ang=20, col=PANDA_K.b)],
        tail=dict(base=(-7, -1), n=1, seg=1.0, r0=1.5, r1=1.4, a0=20, curl=0, sway=4, col=PANDA_W.b),
        hooks=dict(body=band, front=bamboo), stride=2.2, lift=1.6, droop=30,
        sit=dict(ang=-34, x=-2, y=1, hx=-2), far_d=(1.2, -0.7),
    )
    sp["head_size"] = check_grid("panda", PANDA_HEAD)
    quad_setup(sp)

    def flourish(name, p, i, n):
        if name == "idle":  # chewing bamboo
            a = TAU * p["t"] * 2
            p["x2"] = dict(bamboo=(0, rnd(0.5 + 0.5 * math.sin(a)), rnd(0.7 * math.sin(a))))
            p["mouth"] = None
            p["hy"] = rnd(0.5 + 0.5 * math.sin(a + 0.5))
    sp["flourish"] = flourish
    anims = quad_anims(sp)
    sp["signature"] = ["roll"]
    return sp, anims


def panda_roll_frames(sp, n=8):
    """Curled into a ball and rolling forward (drawn directly, not posed)."""
    frames = []
    for i in range(n):
        a = 360.0 * i / n
        st = Stack(32, 32)
        R = 8.5
        cx, cy = 16, 31 - 1 - R + (0.5 if i % 2 else 0)
        L = st.layer()
        L.ellipse(cx, cy, R + 0.4, R - 0.2 + (0.3 if i % 2 else 0), PANDA_W)

        def P_(dx, dy):
            x, y = rot(dx, dy, a)
            return cx + x, cy + y
        clip = L.copy()
        # black limbs wrapping the ball, ears and eye patches turn with it
        for (dx, dy, rr) in ((-5, 5, 3.0), (3, 6, 3.0), (6, -2, 2.6), (-6.5, -1, 2.6)):
            x, y = P_(dx, dy)
            L.disc(x, y, rr, PANDA_K.b, clip=clip)
        st.add(L)
        F = st.layer()
        for (dx, dy) in ((-3.5, -7.5), (3.0, -8.0)):
            x, y = P_(dx, dy)
            F.disc(x, y, 1.9, PANDA_K.b)
        st.add(F)
        L2 = st.layer()
        L2.paste(st.out)
        st2 = Stack(32, 32)
        st2.out = st.out
        face = st2.layer()
        for (dx, dy) in ((-2.5, -4.0), (2.0, -4.3)):
            x, y = P_(dx, dy)
            face.ellipse(x, y, 1.5, 2.0, PANDA_K.b, a)
            face.put(x - 0.5, y - 0.5, P["W"])
        x, y = P_(0, -2)
        face.put(x, y, OUT)
        st2.add(face, outline=False)
        frames.append(st2.out)
    return frames


# --- elephant (48 x 48) ----------------------------------------------------
ELE_SKIN = Shade("#c3cde0", "#93a1bb", "#67738f")
ELE_PINK = Shade("#ffc2da", "#ff9cc4", "#d9779f")
ELE_TUSK = rgb("#fffaf0")


def elephant():
    def head(L, g):
        p = g["p"]
        gx, gy = g["gx"], g["gy"]
        L.ellipse(gx + 9.5, gy + 8, 8.6, 7.8, ELE_SKIN)
        L.ellipse(gx + 4, gy + 11.5, 1.5, 1.0, ELE_PINK.b)
        L.ellipse(gx + 13.5, gy + 11.5, 1.5, 1.0, ELE_PINK.b)
        if p["mouth"]:
            mx, my = g["mouth"]
            mouth(L, mx, my, "wide")

    def ear(L, g):
        p = g["p"]
        f = p["x2"].get("flap", 0.0)
        gx, gy = g["gx"], g["gy"]
        cx, cy = gx + 3.5 - 2.0 * f, gy + 9
        L.ellipse(cx, cy, 6.0 + 2.2 * f, 7.2, ELE_SKIN, -8 - 12 * f)
        L.ellipse(cx + 0.8, cy + 0.5, 3.8 + 1.8 * f, 5.0, ELE_PINK, -8 - 12 * f)

    def trunk(L, g):
        p = g["p"]
        gx, gy = g["gx"], g["gy"]
        tr = p["x2"].get("trunk", (80, -14, 0))
        a0, curl, sway = tr
        x, y = gx + 15, gy + 10
        pts = [(x, y)]
        n = 6
        for i in range(n):
            a = math.radians(a0 + curl * i + sway * math.sin(TAU * p["t"] - 0.6 * i) * (i + 1) / n)
            x += math.cos(a) * 2.4
            y += math.sin(a) * 2.4
            pts.append((x, y))
        for i in range(n):
            r0 = 2.5 - 1.1 * i / n
            r1 = 2.5 - 1.1 * (i + 1) / n
            L.capsule(pts[i][0], pts[i][1], pts[i + 1][0], pts[i + 1][1], r0, ELE_SKIN.b, r1)
        for i in range(1, n):  # trunk wrinkles
            x0, y0 = pts[i]
            L.put(x0 - 0.5, y0 + 0.5, ELE_SKIN.d)
        tx, ty = pts[-1]
        L.disc(tx, ty, 1.5, ELE_SKIN.l)
        g["trunk_tip"] = (tx, ty)
        # tusk
        L.capsule(gx + 12.5, gy + 13.5, gx + 14.5, gy + 15.5, 1.0, ELE_TUSK, 0.8)

    def tail_col(i, n):
        return ELE_SKIN.d

    def tuft(L, pts, p):
        x, y = pts[-1]
        L.ellipse(x, y + 0.5, 1.2, 1.6, rgb("#4a4d66"))

    sp = dict(
        id="elephant", name="Elephant", personality="calm", size=(48, 48),
        fur=ELE_SKIN, body=(11, 8), bpos=(19, 30), hipB=(-6.5, 4.5), hipF=(6.5, 4.5), leg_r=2.8,
        legcol=ELE_SKIN.b, farcol=ELE_SKIN.d, paw=rgb("#e9edf4"), farpaw=ELE_SKIN.b,
        neck=(9, -4), head_off=(1, -5), head=None, head_anchor=(9, 8), head_size=(19, 16),
        pal=None, eyes=[(6, 6), (11, 6)], mouth=(11, 13),
        ears=[], hooks=dict(head=head, neck=ear, front=trunk),
        tail=dict(base=(-10.5, -2), n=4, seg=1.8, r0=0.8, r1=0.7, a0=-70, curl=-6, ta_k=0.3, sway=10, col=tail_col, tip=tuft),
        stride=3.0, lift=2.4, far_d=(1.5, -0.8),
        sit=dict(ang=-26, x=-3, y=2, hx=-3, hy=0), sleep=dict(paw=5, hx=1, ears=0),
        drag=dict(ang=-70, x=3, y=-2),
    )
    quad_setup(sp)

    def flourish(name, p, i, n):
        t = p["t"]
        tr = (84 + 5 * math.sin(TAU * t), -9 + 4 * math.sin(TAU * t - 1), 8)
        flap = 0.0
        if name == "idle":
            flap = max(0.0, math.sin(TAU * t * 2)) * 0.9
        elif name in ("walk", "run"):
            flap = 0.3 + 0.3 * math.sin(TAU * t * 2)
            tr = (85, -8, 12)
        elif name in ("happy", "alert"):
            flap = 0.8 if name == "alert" else 0.5 + 0.5 * math.sin(TAU * t * 2)
            tr = (-40, -22, 6) if name == "happy" else (40, -20, 2)
        elif name == "fall":
            flap = 1.0
            tr = (-60, 14, 10)
        elif name == "dragged":
            flap = 0.4 + 0.3 * math.sin(TAU * t)
            tr = (100, -6, 20)
        elif name == "sad":
            tr = (95, -4, 3)
            flap = -0.4
        elif name == "sleep":
            tr = (30, -30, 0)
            flap = -0.3
        elif name == "sit":
            tr = (85, -18, 6)
        elif name in ("jump", "land"):
            tr = (60, -14, 6)
            flap = 0.6
        p["x2"] = dict(p["x2"], flap=flap, trunk=tr)
    sp["flourish"] = flourish
    anims = quad_anims(sp)
    # trumpet: rear up, raise the trunk, spray
    poses = []
    n = 8
    for i in range(n):
        t = i / (n - 1)
        up = ease(min(1.0, t / 0.45)) * (1 - ease(max(0.0, (t - 0.75) / 0.25)))
        p = qpose(sp, t, ang=-10 * up, y=-1 * up, hy=-1 * rnd(up), hx=0,
                  feet=[("g", 0, 0), ("g", 0, -3 * up), ("g", 0, 0), ("g", 1, -4 * up)],
                  mouth="open" if up > 0.6 else None, eyes="squint" if 0.6 < up else "open", tsw=10)
        p["x2"] = dict(flap=0.3 + 0.7 * up, trunk=(lerp(80, -70, up), lerp(-14, -28, up), 4))
        poses.append(p)
    anims["trumpet"] = dict(poses=poses, fps=10, loop=False)
    sp["signature"] = ["trumpet"]
    return sp, anims


# --- dragon --------------------------------------------------------------
DRAGON_FUR = Shade("#a6ec74", "#5fc44e", "#2f8a3d")
DRAGON_BELLY = Shade("#fff4c4", "#ffe08a", "#e0b452")
WING = Shade("#c9a3ff", "#a065ff", "#6034b8")
HORN = rgb("#ffd43e")
DRAGON_HEAD = [
    "..1111111.....",
    ".112222221....",
    "11222222221...",
    "122222222221..",
    "1222222222221.",
    "12222222222221",
    "222222222222k2",
    "22222222222222",
    "34555555555553",
    ".344444444443.",
    "..333333333...",
]


def dragon():
    def tail_col(i, n):
        return DRAGON_FUR.b

    def spade(L, pts, p):
        (x0, y0), (x1, y1) = pts[-2], pts[-1]
        dx, dy = x1 - x0, y1 - y0
        d = math.hypot(dx, dy) or 1
        dx, dy = dx / d, dy / d
        nx, ny = -dy, dx
        L.poly([(x1 - dx * 0.5 + nx * 2.4, y1 - dy * 0.5 + ny * 2.4), (x1 + dx * 3, y1 + dy * 3),
                (x1 - dx * 0.5 - nx * 2.4, y1 - dy * 0.5 - ny * 2.4)], HORN)

    def spikes(L, g):
        bp = g["bp"]
        for lx in (-4, -1, 2):
            x0, y0 = bp(lx - 1.2, -4.2)
            x1, y1 = bp(lx + 1.2, -4.2)
            tx, ty = bp(lx - 0.6, -6.6)
            L.poly([(x0, y0), (tx, ty), (x1, y1)], HORN)

    def wing(L, g, far):
        p = g["p"]
        f = p["x2"].get("wing", 0.0) + (8 if far else 0)
        sx_, sy_ = g["bp"](-2.8, -3.6)
        if far:
            sx_, sy_ = sx_ + 1.5, sy_ - 0.5
        s = p["x2"].get("wscale", 0.85)
        shape = [(0, 0), (-1.5, -7.5), (-4.5, -7), (-5.5, -5.2), (-6.8, -4.8), (-6.4, -2.6), (-7.2, -1.6), (-4, 0.5)]
        pts = []
        for (x, y) in shape:
            X, Y = rot(x * s, y * s, f)
            pts.append((sx_ + X, sy_ + Y))
        L.poly(pts, WING.d if far else WING.b)
        bone = [pts[0], pts[1], pts[2]]
        L.capsule(bone[0][0], bone[0][1], bone[1][0], bone[1][1], 0.6, DRAGON_FUR.d if far else DRAGON_FUR.b)
        if not far:
            mx, my = (pts[0][0] + pts[5][0]) / 2, (pts[0][1] + pts[5][1]) / 2
            L.capsule(pts[1][0], pts[1][1], mx, my, 0.5, WING.l)

    def horns(L, g):
        gx, gy = g["gx"], g["gy"]
        L.blit(g["sp"]["head"], gx, gy, g["sp"]["pal"])
        g["nostril"] = (gx + 12, gy + 6)

    sp = dict(
        id="dragon", name="Baby dragon", personality="playful", size=(32, 32),
        fur=DRAGON_FUR, belly=DRAGON_BELLY, belly_geo=(0.4, 0.65, 0.5, 0.4),
        body=(5.5, 4.5), bpos=(14, 22), hipB=(-2.8, 2.5), hipF=(2.8, 2.5), leg_r=1.6,
        legcol=DRAGON_FUR.b, farcol=DRAGON_FUR.d, paw=DRAGON_FUR.l, farpaw=DRAGON_FUR.d,
        neck=(4.5, -3), head_off=(3, -5), head=DRAGON_HEAD, head_anchor=(6, 5),
        pal=head_pal(DRAGON_FUR, DRAGON_BELLY), eyes=[(3, 3), (7, 3)], mouth=(10, 8),
        ears=[dict(base=(2.5, 1.5), w=3, len=4.5, ang=30, col=rgb("#d69c00")),
              dict(base=(7.5, 1.0), w=3, len=4.5, ang=20, col=HORN)],
        tail=dict(base=(-4.5, 0), n=5, seg=1.6, r0=2.0, r1=0.9, a0=22, curl=12, ta_k=0.0, sway=8, col=tail_col, tip=spade),
        hooks=dict(back=lambda L, g: wing(L, g, True), body=spikes, front=lambda L, g: wing(L, g, False),
                   head=horns),
        stride=2.4, lift=1.8,
        sit=dict(ang=-30, x=-2, y=1, hx=-2),
    )
    sp["head_size"] = check_grid("dragon", DRAGON_HEAD)
    quad_setup(sp)

    def smoke(L, g, k):
        nx, ny = g["nostril"]
        for j, (dx, dy, c) in enumerate(((1, -1, "S"), (2, -3, "s"), (2, -5, "S"))):
            if j <= k:
                L.put(nx + dx - 1 + (k - j) % 2, ny + dy - (k - j), P[c])

    def flourish(name, p, i, n):
        t = p["t"]
        w = 6 * math.sin(TAU * t * 2)
        if name == "idle":  # wing flutter + nostril smoke
            w = 14 * math.sin(TAU * t * 2)
            if 3 <= i <= 6:
                p["fx"] = p["fx"] + [(lambda L, g, k=i - 3: smoke(L, g, k), False)]
        elif name in ("fall", "jump"):
            w = -30 + 25 * math.sin(TAU * t * 2)
        elif name == "happy":
            w = -20 + 30 * math.sin(TAU * t * 2)
        elif name == "sad":
            w = 25
        elif name == "sleep":
            w = 30
        elif name == "alert":
            w = -25
        p["x2"] = dict(p["x2"], wing=w)
    sp["flourish"] = flourish
    anims = quad_anims(sp)

    def flame(L, g, k):
        mx, my = g["mouth"]
        x, y = mx + 1.5, my + 0.5
        L.ellipse(x + 1, y, 2.2 + 0.4 * (k % 2), 1.5, P["o"])
        L.ellipse(x + 0.5, y, 1.2, 0.8, P["y"])

    keys = [  # rear back, inhale, breathe fire
        dict(hx=-1, hy=-1, ang=-5, y=0.5, eyes="open", w=-10),
        dict(hx=-2, hy=-2, ang=-10, y=1, sx=1.06, eyes="squint", w=-25, smoke=0),
        dict(hx=-3, hy=-3, ang=-12, y=1.5, sx=1.1, eyes="closed", w=-35, smoke=1),
        dict(hx=1, hy=1, ang=3, y=0, mouth="wide", eyes="squint", w=10, fire=0),
        dict(hx=1, hy=1, ang=3, y=0, mouth="wide", eyes="squint", w=6, fire=1),
        dict(hx=1, hy=1, ang=3, y=0, mouth="wide", eyes="squint", w=10, fire=0),
        dict(hx=1, hy=0, ang=1, y=0, mouth="open", eyes="open", w=0, smoke=0),
        dict(hx=0, hy=0, ang=0, y=0, eyes="happy", w=0, smoke=1),
    ]
    poses = []
    for i, k in enumerate(keys):
        w = k.pop("w")
        sm = k.pop("smoke", None)
        fi = k.pop("fire", None)
        p = qpose(sp, i / 8, **k)
        p["x2"] = dict(wing=w)
        if sm is not None:
            p["fx"] = [(lambda L, g, s=sm: smoke(L, g, s + 1), False)]
        if fi is not None:
            p["fx"] = [(lambda L, g, f=fi: flame(L, g, f), True)]
        poses.append(p)
    anims["fire"] = dict(poses=poses, fps=12, loop=False)
    # flying: legs tucked, wings beating
    poses = []
    n = 6
    L = sp["leg_len"]
    for i in range(n):
        t = i / n
        a = TAU * t
        w = 35 * math.cos(a)  # + is a down-stroke
        p = qpose(sp, t, y=-5 + rnd(1.2 * math.sin(a)), ang=-6, ta=-20, tsw=10, tph=a,
                  feet=[("r", -2, L * 0.55), ("r", 1.5, L * 0.5), ("r", -1.5, L * 0.6), ("r", 2, L * 0.55)],
                  hy=rnd(0.6 * math.sin(a - 1)), eyes="open", mouth=None)
        p["x2"] = dict(wing=10 + w * 1.6, wscale=1.3)
        poses.append(p)
    anims["fly"] = dict(poses=poses, fps=12, loop=True, motion="fly")
    sp["signature"] = ["fire", "fly"]
    return sp, anims


# ------------------------------------------------------------------ penguin
PEN_BODY = Shade("#5f76a8", "#3c4d78", "#28344f")
PEN_BELLY = Shade("#ffffff", "#f3f1ea", "#cfd3dc")
PEN_ORANGE = Shade("#ffb347", "#ff8f2a", "#c75f10")


def ppose(t, **kw):
    p = dict(t=t, x=0.0, y=0.0, sx=1.0, sy=1.0, ang=0.0, hx=0, hy=0, fl=(0.0, 0.0),
             feet=((0, 0), (0, 0)), eyes="open", mouth=None, piv=(16, 30), feet_local=False,
             lift=0, fx=[], slide=False)
    p.update(kw)
    return p


def render_penguin(p):
    W = H = 32
    pv = p["piv"]

    def T(x, y):
        X, Y = (x - pv[0]) * p["sx"], (y - pv[1]) * p["sy"]
        X, Y = rot(X, Y, p["ang"])
        return pv[0] + X + p["x"], pv[1] + Y + p["y"]

    st = Stack(W, H)
    hx, hy = p["hx"], p["hy"]
    A = p["ang"]

    def flipper(L, sx_, sy_, a, col):
        X, Y = rot(0, 3.6, a + A)
        x, y = T(sx_, sy_)
        L.ellipse(x + X * p["sx"], y + Y * p["sy"], 1.7, 4.3, col, a + A)

    def feet(L):
        for k, fx0 in enumerate((13.5, 18.0)):
            dx, dy = p["feet"][k]
            if p["feet_local"]:
                x, y = T(fx0 + dx, 30 + dy)
                L.ellipse(x + 1, y, 2.4, 1.0, PEN_ORANGE.b if k else PEN_ORANGE.d, A)
            else:
                x = fx0 + dx + p["x"]
                y = 30.0 + dy + min(0.0, p["y"])
                L.ellipse(x + 1, y, 2.4, 0.9, PEN_ORANGE.b if k else PEN_ORANGE.d)

    L = st.layer()
    feet(L)
    st.add(L)
    L = st.layer()
    flipper(L, 21.5, 18, -p["fl"][0], PEN_BODY.d)
    st.add(L)
    B = st.layer()
    bx, by = T(15.5, 22)
    B.ellipse(bx, by, 7 * p["sx"], 7.6 * p["sy"], PEN_BODY, A)
    body_only = B.copy()
    hcx, hcy = T(16.5 + hx, 13 + hy)
    B.ellipse(hcx, hcy, 6.2, 5.6, PEN_BODY, A)
    x, y = T(17.6, 22.6)
    B.ellipse(x, y, 5 * p["sx"], 6.6 * p["sy"], PEN_BELLY, A, clip=body_only)
    head_only = Canvas(W, H)
    head_only.ellipse(hcx, hcy, 6.2, 5.6, PEN_BODY, A)
    # the face keeps upright when lying down (sleep, slide), so it looks ahead
    fa = 0.0 if p.get("face_up") else A

    def F(x, y):
        if not p.get("face_up"):
            return T(x, y)
        return hcx + (x - 16.5 - hx), hcy + (y - 13 - hy) - 0.5

    x, y = F(18.6 + hx, 14 + hy)
    B.ellipse(x, y, 4.4, 3.5, PEN_BELLY.b, fa, clip=head_only)
    # face
    for ex in (15.8, 19.6):
        x, y = F(ex + hx, 11.6 + hy)
        eye(B, rnd(x), rnd(y), p["eyes"])
    for cx_ in (15.0, 21.4):
        x, y = F(cx_ + hx, 15.4 + hy)
        B.put(x, y, P["m"])
    b0 = F(21.6 + hx, 13.6 + hy)
    if p["mouth"]:
        pts = [F(21.4 + hx, 13.2 + hy), F(25.2 + hx, 13.0 + hy), F(22.5 + hx, 14.4 + hy),
               F(24.6 + hx, 16.0 + hy), F(21.4 + hx, 15.6 + hy)]
        B.poly(pts, PEN_ORANGE.b)
        B.put(*F(22.6 + hx, 14.4 + hy), P["M"])
    else:
        B.poly([F(21.2 + hx, 13.4 + hy), F(25.4 + hx, 14.6 + hy), F(21.2 + hx, 15.8 + hy)], PEN_ORANGE.b)
    st.add(B)
    L = st.layer()
    flipper(L, 10.8, 18, p["fl"][1], PEN_BODY.b)
    st.add(L)
    for fn, ol in p["fx"]:
        L = st.layer()
        fn(L, p)
        st.add(L, ol)
    out = st.out
    if p.get("ground", True):
        out = autoground(out, p["lift"])
    return out, dict(p=p, beak=b0)


def penguin():
    anims = {}
    n = 8
    poses = []
    for i in range(n):  # waddle sway in place
        t = i / n
        a = TAU * t
        s = math.sin(a)
        poses.append(ppose(t, ang=3.5 * s, hx=rnd(0.8 * math.sin(a - 0.9)), sy=1 + 0.03 * math.cos(2 * a),
                           fl=(6 + 6 * math.sin(a - 1), 6 - 6 * math.sin(a - 1)),
                           feet=((0, -1 if s > 0.5 else 0), (0, -1 if s < -0.5 else 0)),
                           eyes={5: "half", 6: "closed"}.get(i, "open")))
    anims["idle"] = dict(poses=poses, fps=7, loop=True)
    poses = []
    for i in range(n):  # waddle walk
        t = i / n
        a = TAU * t
        s = math.sin(a)
        poses.append(ppose(t, ang=9 * s, hx=rnd(0.8 * math.sin(a - 0.9)), lift=0,
                           fl=(22 + 10 * s, 22 - 10 * s),
                           feet=((2 * math.cos(a), -2 * max(0, s)), (-2 * math.cos(a), -2 * max(0, -s)))))
    anims["walk"] = dict(poses=poses, fps=10, loop=True)
    poses = []
    n = 6
    for i in range(n):  # hurried run, flippers flapping
        t = i / n
        a = TAU * t
        s = math.sin(a)
        poses.append(ppose(t, ang=10 + 7 * s, hx=1, lift=rnd(1.2 * abs(math.cos(a))),
                           fl=(70 + 35 * math.sin(2 * a), 70 + 35 * math.sin(2 * a + 1)),
                           feet=((2.5 * math.cos(a), -2.5 * max(0, s)), (-2.5 * math.cos(a), -2.5 * max(0, -s))),
                           mouth="open"))
    anims["run"] = dict(poses=poses, fps=14, loop=True)
    poses = []
    for i in range(4):
        t = i / 4
        s = math.sin(TAU * t)
        poses.append(ppose(t, sy=0.86 + 0.03 * s, sx=1.06, ang=-5, hy=rnd(0.6 * math.sin(TAU * t - 1)),
                           feet=((3, -0.5), (3.5, 0)), fl=(10, 18), eyes="half" if i == 2 else "open"))
    anims["sit"] = dict(poses=poses, fps=6, loop=True)
    poses = []
    for i in range(4):
        t = i / 4
        s = math.sin(TAU * t)
        poses.append(ppose(t, ang=90, piv=(16, 21), sx=1 + 0.04 * s, sy=1.0, feet_local=True, eyes="closed", face_up=True,
                           fl=(-15, 8), hx=0, hy=0))
    anims["sleep"] = dict(poses=poses, fps=4, loop=True)
    anims["jump"] = dict(poses=[
        ppose(0, sy=0.9, sx=1.08, fl=(20, 20)),
        ppose(0.25, sy=0.8, sx=1.14, fl=(30, 30), eyes="squint"),
        ppose(0.5, sy=1.12, sx=0.92, fl=(110, 110), lift=3, feet=((0, -1), (0, -1)), eyes="wide", mouth="open"),
        ppose(0.75, sy=1.06, sx=0.96, fl=(130, 125), lift=5, feet=((-1, -1), (1, -1)), eyes="wide", mouth="open"),
    ], fps=12, loop=False)
    poses = []
    for i in range(4):
        t = i / 4
        a = TAU * t
        poses.append(ppose(t, lift=5 + rnd(0.6 * math.sin(a)), fl=(120 + 30 * math.sin(2 * a), 120 + 30 * math.sin(2 * a + 1.5)),
                           feet=((-1.5 + math.sin(a), -1 + math.cos(a)), (1.5 - math.sin(a), -1 - math.cos(a))),
                           ang=4 * math.sin(a), eyes="wide", mouth="open"))
    anims["fall"] = dict(poses=poses, fps=10, loop=True)
    poses = []
    for i in range(6):
        t = i / 6
        a = TAU * t
        poses.append(ppose(t, piv=(16, 8), ang=9 * math.sin(a), lift=2, fl=(35 + 15 * math.sin(a * 2), 35 + 15 * math.sin(a * 2 + 1)),
                           feet=((-1 + 1.2 * math.sin(a), -0.5), (1 + 1.2 * math.sin(a + 2), 0)),
                           eyes="half" if i % 3 == 0 else "open", feet_local=True))
    anims["dragged"] = dict(poses=poses, fps=10, loop=True)
    anims["land"] = dict(poses=[
        ppose(0, sy=0.76, sx=1.2, fl=(60, 60), eyes="squint"),
        ppose(0.25, sy=0.88, sx=1.1, fl=(35, 35), eyes="half"),
        ppose(0.5, sy=1.06, sx=0.96, fl=(10, 10)),
        ppose(0.75, fl=(6, 6)),
    ], fps=12, loop=False)
    poses = []
    for i in range(8):
        t = i / 8
        h = math.sin(math.pi * t)
        poses.append(ppose(t, lift=rnd(4.5 * h), sy=0.88 if i == 0 else 1 + 0.05 * h, sx=1.08 if i == 0 else 1,
                           fl=(80 + 40 * math.sin(TAU * t * 2), 80 + 40 * math.sin(TAU * t * 2 + 0.6)),
                           eyes="happy", mouth="open", hy=0 if i else 1))
    anims["happy"] = dict(poses=poses, fps=10, loop=True)
    poses = []
    for i in range(6):
        t = i / 6
        s = math.sin(TAU * t)

        def tr(L, p, i=i):
            x, y = 21 + p["hx"], 14 + p["hy"] + p["y"]
            tear(L, rnd(x), rnd(y) + (31 - 30), i)
        poses.append(ppose(t, hy=2 + rnd(0.5 * s), hx=1, ang=4, sy=0.97 + 0.02 * s, fl=(-12, -8), eyes="sad",
                           fx=[(tr, False)]))
    anims["sad"] = dict(poses=poses, fps=6, loop=True)
    anims["alert"] = dict(poses=[
        ppose(0, lift=2, sy=1.08, sx=0.95, fl=(45, 45), eyes="wide", hy=-1),
        ppose(0.25, lift=1, sy=1.04, fl=(40, 40), eyes="wide", hy=-1),
        ppose(0.5, fl=(30, 30), eyes="wide", hy=-1),
        ppose(0.75, fl=(25, 25), eyes="open", hy=-1),
    ], fps=10, loop=False)

    def snow(L, p):
        k = int(p["t"] * 6)
        for j in range(3):
            x = 5 - ((k + j * 2) % 6)
            y = 29 - (j % 2)
            L.put(x + 2, y, P["W"])
            L.put(x + 3, y + (j % 2), P["c"])
    poses = []
    for i in range(6):
        t = i / 6
        a = TAU * t
        poses.append(ppose(t, ang=90, piv=(16, 21), feet_local=True, fl=(-150, 160), x=0, face_up=True,
                           hy=-1, sx=1.02, sy=1.0 + 0.02 * math.sin(a), eyes="happy", mouth="open",
                           feet=((-1.0 * math.sin(a), 0), (1.0 * math.sin(a), 0)), fx=[(snow, False)]))
    anims["slide"] = dict(poses=poses, fps=12, loop=True, motion="dash")

    out = {}
    for name, a in anims.items():
        frames, geos = [], []
        for p in a["poses"]:
            c, g = render_penguin(p)
            frames.append(c)
            geos.append(g)
        out[name] = dict(frames=frames, fps=a["fps"], loop=a["loop"], motion=a.get("motion"), geos=geos)
    meta = dict(id="penguin", name="Penguin", personality="calm", size=(32, 32), signature=["slide"])
    return meta, out


# ------------------------------------------------------------------ owl
OWL_BODY = Shade("#d49a62", "#a86d3c", "#75452a")
OWL_FACE = Shade("#fff6e2", "#f6e2c0", "#dcc09a")
OWL_WING = Shade("#b07a4a", "#8a5532", "#5f3720")


def opose(t, **kw):
    p = dict(t=t, sx=1.0, sy=1.0, ang=0.0, tilt=0.0, face=0.0, hy=0, eyes="open", beak=False,
             wings=("fold", 0.0), lift=0, tufts=0.0, fx=[], feet=True)
    p.update(kw)
    return p


def owl_eye(L, cx, cy, kind):
    k, w, y = OUT, P["W"], P["y"]
    cx, cy = rnd(cx), rnd(cy)
    if kind in ("open", "wide", "sad", "half"):
        r = 2.7 if kind == "wide" else 2.2
        L.disc(cx, cy, r, y)
        L.disc(cx, cy, r - 0.9, P["Y"]) if kind == "wide" else None
        L.put(cx - 1, cy - 1, w)
        L.put(cx, cy - 1, k)
        L.put(cx - 1, cy, k)
        L.put(cx, cy, k)
        if kind == "half":
            for dx in range(-2, 2):
                L.put(cx + dx, cy - 2, OWL_FACE.d)
                L.put(cx + dx, cy - 1, k)
        if kind == "sad":
            for dx in range(-2, 2):
                L.put(cx + dx, cy - 2, OWL_FACE.d)
            L.put(cx - 2, cy - 1, k)
            L.put(cx + 1, cy - 2, k)
    elif kind in ("closed", "squint"):
        for dx in range(-2, 2):
            L.put(cx + dx, cy, k)
    elif kind == "happy":
        L.put(cx - 2, cy + 1, k)
        L.put(cx - 1, cy, k)
        L.put(cx, cy, k)
        L.put(cx + 1, cy + 1, k)


def render_owl(p):
    W = H = 32
    piv = (16, 30)

    def T(x, y):
        X, Y = (x - piv[0]) * p["sx"], (y - piv[1]) * p["sy"]
        X, Y = rot(X, Y, p["ang"])
        return piv[0] + X, piv[1] + Y

    st = Stack(W, H)
    A = p["ang"]
    mode, flap = p["wings"]

    def spread_wing(L, far):
        sx_, sy_ = T(14.5 if not far else 16.5, 19 if not far else 18)
        shape = [(0, 0), (1, -4), (-1, -9), (-4, -11), (-7, -10), (-9, -7), (-8, -6), (-9, -4),
                 (-7, -3), (-7.5, -1), (-4, 1)]
        pts = [(sx_ + X, sy_ + Y) for (X, Y) in (rot(x, y, flap + A - 10) for (x, y) in shape)]
        L.poly(pts, OWL_WING.d if far else OWL_WING.b)
        if not far:
            for j in (4, 6, 8):
                x0, y0 = pts[j]
                L.capsule(x0, y0, (x0 + pts[0][0] * 2) / 3, (y0 + pts[0][1] * 2) / 3, 0.4, OWL_WING.l)

    if mode == "spread":
        L = st.layer()
        spread_wing(L, True)
        st.add(L)
    else:
        L = st.layer()
        x, y = T(21.5, 21)
        L.ellipse(x, y, 2.8, 5.8, OWL_WING.d, A - 12 - flap)
        st.add(L)
    if p["feet"]:
        L = st.layer()
        for fx in (13.5, 18):
            x, y = T(fx, 30)
            for d in (-1, 0.5, 2):
                L.capsule(x, y - 1, x + d, y, 0.6, P["Y"] if fx < 15 else P["y"])
        st.add(L)
    B = st.layer()
    bx, by = T(16, 22.5)
    B.ellipse(bx, by, 7.2 * p["sx"], 7.4 * p["sy"], OWL_BODY, A)
    clip = B.copy()
    x, y = T(17, 24)
    B.ellipse(x, y, 4.8 * p["sx"], 5.4 * p["sy"], OWL_FACE, A, clip=clip)
    for (dx, dy) in ((-2, -3), (1, -3), (-0.5, -1), (2.5, -1), (-2, 1), (1, 1), (-0.5, 3)):
        X, Y = T(17 + dx, 24 + dy)
        B.put(X, Y, OWL_WING.b)
        B.put(X + 1, Y + 1, OWL_WING.b)
    st.add(B)
    # near wing: in front of the body, behind the head so the face stays clear
    if mode == "spread":
        L = st.layer()
        spread_wing(L, False)
        st.add(L)
    else:
        L = st.layer()
        x, y = T(10.5, 22.5)
        L.ellipse(x, y, 3.0, 5.6, OWL_WING, A + 10 + flap)
        st.add(L)
    # head (own layer so its tilt reads)
    tl = st.layer()
    hcx, hcy = T(16.5, 12.5 + p["hy"])
    tilt = p["tilt"]
    f = p["face"]
    for side, (tx, ty, ta) in enumerate(((-4.5, -4.0, -28), (4.5, -4.0, 28))):
        X, Y = rot(tx + f * 0.4, ty, tilt + A)
        a = math.radians(ta + tilt + A + (p["tufts"] if side == 0 else -p["tufts"]))
        bxx, byy = hcx + X, hcy + Y
        tip = (bxx + math.sin(a) * 4.0, byy - math.cos(a) * 4.0)
        tl.poly([(bxx - 2.0, byy + 1.0), tip, (bxx + 2.0, byy + 1.0)], OWL_BODY.d if side == 0 else OWL_BODY.b)
    st.add(tl)
    Hd = st.layer()
    Hd.ellipse(hcx, hcy, 7.4, 6.2, OWL_BODY, tilt + A)
    hclip = Hd.copy()
    eyes = []
    for dx in (-3.2, 3.0):
        X, Y = rot(dx + f, 0.6, tilt + A)
        Hd.ellipse(hcx + X, hcy + Y, 3.6, 3.6, OWL_FACE, clip=hclip)
        eyes.append((hcx + X, hcy + Y))
    for (ex, ey) in eyes:
        owl_eye(Hd, ex, ey, p["eyes"])
    X, Y = rot(f * 1.1 - 0.2, 3.0, tilt + A)
    bx_, by_ = hcx + X, hcy + Y
    if p["beak"]:
        Hd.ellipse(bx_, by_ + 0.5, 1.6, 1.8, P["O"])
        Hd.put(bx_, by_ + 0.5, OUT)
        Hd.put(bx_ - 1, by_ + 0.5, OUT)
    else:
        Hd.poly([(bx_ - 1.4, by_ - 0.8), (bx_ + 1.4, by_ - 0.8), (bx_, by_ + 2.0)], P["o"])
    st.add(Hd)
    for fn, ol in p["fx"]:
        L = st.layer()
        fn(L, dict(p=p, beak=(bx_, by_), eyes=eyes))
        st.add(L, ol)
    out = autoground(st.out, p["lift"])
    return out, dict(p=p, beak=(bx_, by_))


def owl():
    anims = {}
    poses = []
    n = 8
    for i in range(n):  # breathing, a curious head tilt, a blink
        t = i / n
        a = TAU * t
        tilt = 14 * math.sin(a) if 2 <= i <= 6 else 0
        tilt = [0, 0, 8, 14, 14, 8, 0, 0][i]
        poses.append(opose(t, sy=1 + 0.03 * math.sin(a), sx=1 - 0.015 * math.sin(a), tilt=tilt,
                           face=[0, 0, 0.5, 1, 1, 0.5, 0, 0][i], eyes={6: "half", 7: "closed"}.get(i, "open")))
    anims["idle"] = dict(poses=poses, fps=7, loop=True)
    poses = []
    for i in range(n):  # side-to-side hop-walk
        t = i / n
        a = TAU * t
        s = math.sin(a)
        poses.append(opose(t, ang=8 * s, lift=rnd(1.5 * abs(math.sin(a))), tilt=-4 * s,
                           wings=("fold", 6 * abs(s)), sy=1 - 0.05 * abs(math.cos(a))))
    anims["walk"] = dict(poses=poses, fps=10, loop=True)
    poses = []
    n = 6
    for i in range(n):
        t = i / n
        a = TAU * t
        poses.append(opose(t, ang=12, lift=rnd(2.5 * abs(math.sin(a))), wings=("spread", -20 + 60 * math.cos(a)),
                           sy=1 - 0.06 * abs(math.cos(a)), feet=True))
    anims["run"] = dict(poses=poses, fps=14, loop=True)
    poses = []
    for i in range(4):
        t = i / 4
        s = math.sin(TAU * t)
        poses.append(opose(t, sy=0.9 + 0.03 * s, sx=1.08, feet=False, eyes="half" if i != 2 else "closed",
                           hy=1))
    anims["sit"] = dict(poses=poses, fps=6, loop=True)
    poses = []
    for i in range(4):
        t = i / 4
        s = math.sin(TAU * t)
        poses.append(opose(t, sy=0.84 + 0.04 * s, sx=1.1, feet=False, eyes="closed", hy=2, tilt=-10,
                           tufts=-25, wings=("fold", 4)))
    anims["sleep"] = dict(poses=poses, fps=4, loop=True)
    anims["jump"] = dict(poses=[
        opose(0, sy=0.9, sx=1.06, wings=("fold", 10)),
        opose(0.25, sy=0.8, sx=1.12, wings=("fold", 16), eyes="squint"),
        opose(0.5, sy=1.1, sx=0.94, lift=3, wings=("spread", -40), eyes="wide"),
        opose(0.75, sy=1.05, lift=4, wings=("spread", 30), eyes="wide"),
    ], fps=12, loop=False)
    poses = []
    for i in range(4):
        t = i / 4
        a = TAU * t
        poses.append(opose(t, lift=6, wings=("spread", -60 + 25 * math.sin(a)), eyes="wide", beak=True,
                           tufts=-15, ang=5 * math.sin(a)))
    anims["fall"] = dict(poses=poses, fps=10, loop=True)
    poses = []
    for i in range(6):
        t = i / 6
        a = TAU * t
        poses.append(opose(t, lift=1, ang=8 * math.sin(a), tilt=-6 * math.sin(a - 0.8),
                           wings=("fold", 14 + 10 * math.sin(2 * a)), eyes="half" if i % 3 == 0 else "open",
                           feet=True))
    anims["dragged"] = dict(poses=poses, fps=10, loop=True)
    anims["land"] = dict(poses=[
        opose(0, sy=0.76, sx=1.2, wings=("spread", 40), eyes="squint"),
        opose(0.25, sy=0.88, sx=1.1, wings=("fold", 20), eyes="half"),
        opose(0.5, sy=1.06, sx=0.96, wings=("fold", 6)),
        opose(0.75),
    ], fps=12, loop=False)
    poses = []
    for i in range(8):
        t = i / 8
        h = math.sin(math.pi * t)
        poses.append(opose(t, lift=rnd(3 * h), sy=0.88 if i == 0 else 1 + 0.05 * h, sx=1.08 if i == 0 else 1,
                           wings=("spread", -30 + 50 * math.sin(TAU * t * 2)), eyes="happy",
                           tilt=8 * math.sin(TAU * t), beak=i in (3, 4, 5)))
    anims["happy"] = dict(poses=poses, fps=10, loop=True)
    poses = []
    for i in range(6):
        t = i / 6
        s = math.sin(TAU * t)

        def tr(L, g, i=i):
            ex, ey = g["eyes"][1]
            tear(L, rnd(ex), rnd(ey) + 2, i)
        poses.append(opose(t, hy=2, tilt=-8, tufts=-30, sy=0.95 + 0.02 * s, eyes="sad", wings=("fold", -4),
                           fx=[(tr, False)]))
    anims["sad"] = dict(poses=poses, fps=6, loop=True)
    anims["alert"] = dict(poses=[
        opose(0, lift=2, sy=1.08, sx=0.94, eyes="wide", tufts=15, wings=("fold", 14)),
        opose(0.25, lift=1, sy=1.05, eyes="wide", tufts=15, wings=("fold", 8)),
        opose(0.5, eyes="wide", tufts=12, face=1),
        opose(0.75, eyes="wide", tufts=12, face=1),
    ], fps=10, loop=False)
    poses = []
    n = 6
    for i in range(n):  # flying
        t = i / n
        a = TAU * t
        poses.append(opose(t, ang=14, lift=6 + rnd(1.5 * math.sin(a + 1)), wings=("spread", -35 + 70 * math.cos(a)),
                           feet=False, sy=0.95))
    anims["fly"] = dict(poses=poses, fps=12, loop=True, motion="fly")
    poses = []
    keys = [(0, 0, False, 0), (-1.5, -6, False, 0), (-2.5, -10, False, 0), (-2.5, -10, True, 1), (-2.5, -10, True, 1),
            (0, 0, False, 0), (2, 6, True, 1), (0, 0, False, 0)]
    for i, (f, tilt, beak, puff) in enumerate(keys):
        poses.append(opose(i / 8, face=f, tilt=tilt, beak=beak, sx=1 + 0.06 * puff, sy=1 - 0.03 * puff,
                           eyes="closed" if beak else "open", hy=-puff))
    anims["hoot"] = dict(poses=poses, fps=8, loop=False)
    out = {}
    for name, a in anims.items():
        frames, geos = [], []
        for p in a["poses"]:
            c, g = render_owl(p)
            frames.append(c)
            geos.append(g)
        out[name] = dict(frames=frames, fps=a["fps"], loop=a["loop"], motion=a.get("motion"), geos=geos)
    meta = dict(id="owl", name="Owl", personality="calm", size=(32, 32), signature=["fly", "hoot"])
    return meta, out


# ------------------------------------------------------------------ dolphin
DOL = Shade("#8fd8ff", "#4ba8e8", "#2f74b8")
DOL_BELLY = Shade("#ffffff", "#e6f6ff", "#b8dcf2")
RADII = [1.0, 1.6, 2.6, 3.3, 3.7, 3.9, 3.8, 3.5, 3.0, 2.4, 1.8, 1.3, 1.0]


def dpose(t, **kw):
    p = dict(t=t, head=(22, 8), a0=180.0, curv=None, eyes="open", mouth=False, lift=0, fin=0.0,
             ground=True, center=None, fx=[], seg=1.9)
    p.update(kw)
    return p


UPRIGHT = [0, -6, -14, -20, -22, -16, -10, -2, 0, 0, 2, 4]


def render_dolphin(p):
    W = H = 32
    curv = p["curv"] or UPRIGHT
    x, y = p["head"]
    a = p["a0"]
    pts = [(x, y)]
    dirs = []
    for i in range(len(RADII) - 1):
        a += curv[i] if i < len(curv) else 0
        r = math.radians(a)
        x += math.cos(r) * p["seg"]
        y += math.sin(r) * p["seg"]
        pts.append((x, y))
        dirs.append(a)
    dirs.append(dirs[-1])
    if p["center"]:
        mx = sum(q[0] for q in pts) / len(pts)
        my = sum(q[1] for q in pts) / len(pts)
        ox, oy = p["center"][0] - mx, p["center"][1] - my
        pts = [(q[0] + ox, q[1] + oy) for q in pts]

    def nrm(i, sign):  # sign +1 dorsal, -1 belly
        r = math.radians(dirs[i] + 90 * sign)
        return math.cos(r), math.sin(r)

    st = Stack(W, H)
    # pectoral fin behind (far side)
    F = st.layer()
    i = 4
    bx_, by_ = nrm(i, -1)
    dx, dy = math.cos(math.radians(dirs[i])), math.sin(math.radians(dirs[i]))
    px_, py_ = pts[i]
    fin = p["fin"]
    tipx, tipy = px_ + bx_ * (RADII[i] + 2.6) + dx * 2.2, py_ + by_ * (RADII[i] + 2.6) + dy * 2.2
    tipx, tipy = rot(tipx - px_, tipy - py_, fin)
    B = st.layer()
    for k in range(len(pts) - 1):
        B.capsule(pts[k][0], pts[k][1], pts[k + 1][0], pts[k + 1][1], RADII[k], DOL.b, RADII[k + 1])
    # dorsal fin
    j = 6
    nx, ny = nrm(j, 1)
    dx, dy = math.cos(math.radians(dirs[j])), math.sin(math.radians(dirs[j]))
    B.poly([(pts[5][0] + nx * (RADII[5] - 0.8), pts[5][1] + ny * (RADII[5] - 0.8)),
            (pts[j][0] + nx * (RADII[j] + 3.0) + dx * 2.0, pts[j][1] + ny * (RADII[j] + 3.0) + dy * 2.0),
            (pts[8][0] + nx * (RADII[8] - 0.6), pts[8][1] + ny * (RADII[8] - 0.6))], DOL.d)
    # flukes
    ex, ey = pts[-1]
    nx, ny = nrm(len(pts) - 1, 1)
    dx, dy = math.cos(math.radians(dirs[-1])), math.sin(math.radians(dirs[-1]))
    B.poly([(ex - dx * 1.0, ey - dy * 1.0), (ex + nx * 3.6 + dx * 1.8, ey + ny * 3.6 + dy * 1.8),
            (ex + dx * 0.8, ey + dy * 0.8), (ex - nx * 3.6 + dx * 1.8, ey - ny * 3.6 + dy * 1.8)], DOL.b)
    body = B.copy()
    for k in range(1, len(pts) - 2):
        bx2, by2 = nrm(k, -1)
        B.disc(pts[k][0] + bx2 * RADII[k] * 0.55, pts[k][1] + by2 * RADII[k] * 0.55, RADII[k] * 0.62,
               DOL_BELLY.b, clip=body)
    for k in range(2, len(pts) - 3):
        nx2, ny2 = nrm(k, 1)
        B.disc(pts[k][0] + nx2 * RADII[k] * 0.62, pts[k][1] + ny2 * RADII[k] * 0.62, RADII[k] * 0.28,
               DOL.l, clip=body)
    # eye and smile
    nx2, ny2 = nrm(2, 1)
    exx, eyy = pts[2][0] + nx2 * 0.6, pts[2][1] + ny2 * 0.6
    eye(B, rnd(exx - 1), rnd(eyy - 1.5), p["eyes"])
    bx2, by2 = nrm(1, -1)
    mx, my = pts[1][0] + bx2 * 0.9, pts[1][1] + by2 * 0.9
    if p["mouth"]:
        B.put(mx, my, OUT)
        B.put(mx + bx2, my + by2, P["M"])
        B.put(mx - math.cos(math.radians(dirs[1])), my - math.sin(math.radians(dirs[1])), OUT)
    else:
        B.put(mx, my, OUT)
        B.put(mx + math.cos(math.radians(dirs[1])), my + math.sin(math.radians(dirs[1])) - 0.4, OUT)
    F.poly([(px_ + bx_ * (RADII[i] - 1), py_ + by_ * (RADII[i] - 1)),
            (px_ + tipx, py_ + tipy),
            (px_ + bx_ * (RADII[i] - 1) + dx * 2.6, py_ + by_ * (RADII[i] - 1) + dy * 2.6)], DOL.d)
    st.add(B)
    st.add(F)
    for fn, ol in p["fx"]:
        L = st.layer()
        fn(L, dict(p=p, pts=pts))
        st.add(L, ol)
    out = st.out
    if p["ground"]:
        out = autoground(out, p["lift"])
    return out, dict(p=p, pts=pts)


def dolphin():
    anims = {}

    def bend(k, extra=0.0, wave=0.0, ph=0.0):
        return [c * k + extra + wave * math.sin(ph - 0.7 * i) for i, c in enumerate(UPRIGHT)]

    poses = []
    n = 8
    for i in range(n):  # bob on the tail
        t = i / n
        a = TAU * t
        s = math.sin(a)
        poses.append(dpose(t, head=(23 + 0.4 * s, 8), curv=bend(1 + 0.12 * s, wave=2.5, ph=a), fin=12 * math.sin(a - 1),
                           eyes={5: "half", 6: "closed"}.get(i, "open")))
    anims["idle"] = dict(poses=poses, fps=7, loop=True)

    def hops(n, big, lean):
        out = []
        for i in range(n):
            t = i / n
            a = TAU * t
            h = max(0.0, math.sin(a))
            c = max(0.0, -math.sin(a))
            out.append(dpose(t, head=(23 + lean + 1.0 * h, 8 + 1.5 * c), curv=bend(1 + 0.35 * c - 0.15 * h, extra=-1.0 * lean),
                             lift=rnd(big * h), fin=-30 * h + 20 * c, mouth=big > 5))
        return out
    anims["walk"] = dict(poses=hops(8, 4, 0.5), fps=10, loop=True)
    anims["run"] = dict(poses=hops(6, 6.5, 1.5), fps=14, loop=True)
    poses = []
    for i in range(4):  # resting low, tail curled forward
        t = i / 4
        s = math.sin(TAU * t)
        poses.append(dpose(t, head=(22, 12), curv=[0, -8, -16, -22, -26, -22, -16, -10, -6, 0, 4, 8],
                           fin=6 * s, eyes="half" if i == 2 else "open", lift=0))
        poses[-1]["seg"] = 1.75 + 0.03 * s
    anims["sit"] = dict(poses=poses, fps=6, loop=True)
    poses = []
    for i in range(4):  # lying on the belly
        t = i / 4
        s = math.sin(TAU * t)
        poses.append(dpose(t, head=(27, 24), a0=178, curv=[0, 0, 0, 0, 1, 1, 0, -2 - s, -6 - s, -8, -8, -6],
                           eyes="closed", fin=-30))
    anims["sleep"] = dict(poses=poses, fps=4, loop=True)
    anims["jump"] = dict(poses=[
        dpose(0, curv=bend(1.25), head=(23, 9)),
        dpose(0.25, curv=bend(1.45), head=(23, 11), eyes="squint"),
        dpose(0.5, curv=bend(0.6, extra=1.0), head=(24, 5), lift=3, eyes="wide", mouth=True, fin=-40),
        dpose(0.75, curv=bend(0.5, extra=1.5), head=(24, 4), lift=6, eyes="wide", mouth=True, fin=-50),
    ], fps=12, loop=False)
    poses = []
    for i in range(4):
        t = i / 4
        a = TAU * t
        poses.append(dpose(t, head=(25, 10), a0=200, curv=[6 * math.sin(a - 0.6 * k) for k in range(12)],
                           ground=False, center=(16, 15), eyes="wide", mouth=True, fin=-60 + 30 * math.sin(a * 2)))
    anims["fall"] = dict(poses=poses, fps=10, loop=True)
    poses = []
    for i in range(6):
        t = i / 6
        a = TAU * t
        poses.append(dpose(t, head=(19, 5), a0=110, curv=[12 * math.sin(a - 0.5 * k) * (k / 11) for k in range(12)],
                           ground=False, center=(16, 17), eyes="half" if i % 3 == 0 else "open", fin=20 * math.sin(a)))
    anims["dragged"] = dict(poses=poses, fps=10, loop=True)
    anims["land"] = dict(poses=[
        dpose(0, curv=bend(1.5), head=(24, 12), eyes="squint", fin=40),
        dpose(0.25, curv=bend(1.3), head=(23.5, 10), eyes="half", fin=20),
        dpose(0.5, curv=bend(0.9), head=(23, 7)),
        dpose(0.75, curv=bend(1.0), head=(23, 8)),
    ], fps=12, loop=False)
    poses = []
    for i in range(8):
        t = i / 8
        h = math.sin(math.pi * t)
        poses.append(dpose(t, curv=bend(1 - 0.2 * h, wave=4, ph=TAU * t * 2), head=(23, 8 + (2 if i == 0 else 0)),
                           lift=rnd(5 * h), eyes="happy", mouth=True, fin=-50 + 40 * math.sin(TAU * t * 2)))
    anims["happy"] = dict(poses=poses, fps=10, loop=True)
    poses = []
    for i in range(6):
        t = i / 6
        s = math.sin(TAU * t)

        def tr(L, g, i=i):
            x, y = g["pts"][2]
            tear(L, rnd(x), rnd(y) + 1, i)
        poses.append(dpose(t, a0=215, head=(22, 13), curv=[-4, -10, -14, -16, -14, -10, -4, 0, 2, 2, 2, 2],
                           eyes="sad", fin=30 + 5 * s, fx=[(tr, False)]))
        poses[-1]["seg"] = 1.85 + 0.03 * s
    anims["sad"] = dict(poses=poses, fps=6, loop=True)
    anims["alert"] = dict(poses=[
        dpose(0, curv=bend(0.8), head=(23, 5), lift=2, eyes="wide", fin=-40),
        dpose(0.25, curv=bend(0.85), head=(23, 5), lift=1, eyes="wide", fin=-30),
        dpose(0.5, curv=bend(0.9), head=(23, 6), eyes="wide", fin=-20),
        dpose(0.75, curv=bend(0.9), head=(23, 6), eyes="open", fin=-15),
    ], fps=10, loop=False)
    poses = []
    for i in range(8):  # swimming: a wave travels head to tail
        t = i / 8
        a = TAU * t
        poses.append(dpose(t, head=(27, 16), a0=180, curv=[9 * math.sin(a - 0.75 * k) for k in range(12)],
                           ground=False, center=(16, 17 + 1.2 * math.sin(a)), fin=25 * math.sin(a)))
    anims["swim"] = dict(poses=poses, fps=10, loop=True)
    poses = []
    for i in range(8):  # leap: launch up-right, flip over, dive
        t = i / 8
        ang = 135 + 360 * t
        poses.append(dpose(t, head=(0, 0), a0=ang, curv=[-9] * 12, ground=False,
                           center=(16, 16), eyes="happy" if 2 <= i <= 5 else "open", mouth=2 <= i <= 5,
                           fin=-30))
    anims["leap"] = dict(poses=poses, fps=12, loop=False, motion="leap")
    out = {}
    for name, a in anims.items():
        frames, geos = [], []
        for p in a["poses"]:
            c, g = render_dolphin(p)
            frames.append(c)
            geos.append(g)
        out[name] = dict(frames=frames, fps=a["fps"], loop=a["loop"], motion=a.get("motion"), geos=geos)
    meta = dict(id="dolphin", name="Dolphin", personality="playful", size=(32, 32), signature=["swim", "leap"])
    return meta, out


# ------------------------------------------------------------------ effects
def fx_droplet(size, n, light, base, dark):
    frames = []
    for i in range(n):
        w = size
        st = Stack(w, w)
        L = st.layer()
        c = w / 2
        sq = [(1.0, 1.0), (0.9, 1.15), (1.1, 0.9), (1.0, 1.05)][i % 4]
        r = (w / 2 - 1.6)
        L.ellipse(c, c + 0.6, r * sq[0], r * sq[1], Shade(light, base, dark))
        L.poly([(c - r * 0.7, c), (c + 0.2, c - r * 1.9 * sq[1]), (c + r * 0.7, c)], base)
        L.put(c - 1, c, P["W"])
        st.add(L)
        frames.append(st.out)
    return frames


def fx_fire(n=4):
    frames = []
    for i in range(n):
        st = Stack(16, 16)
        L = st.layer()
        j = [0, 1, 0, -1][i]
        L.ellipse(9, 8 + j * 0.5, 5.2 + 0.4 * (i % 2), 4.6, P["r"])
        L.disc(4.5, 8 - j, 2.2, P["r"])
        L.disc(2.5, 8 + j, 1.3, P["o"])
        L.ellipse(9.5, 8, 3.8, 3.2, P["o"])
        L.ellipse(10, 7.5 + j * 0.4, 2.2, 1.8, P["y"])
        L.put(10, 7, P["W"])
        st.add(L)
        frames.append(st.out)
    return frames


def fx_roar(n=4):
    frames = []
    for i in range(n):
        st = Stack(16, 16)
        L = st.layer()
        for R, col in ((7 + i * 0.8, P["W"]), (3.6 + i * 0.6, P["y"])):
            for y in range(16):
                for x in range(16):
                    dx, dy = x + 0.5 - 1, y + 0.5 - 8
                    d = math.hypot(dx, dy)
                    if abs(d - R) <= 0.75 and dx > 0 and abs(dy) <= 0.62 * dx + 0.5 and abs(dy) < 6.5:
                        L.put(x, y, col)
        st.add(L)
        frames.append(st.out)
    return frames


# ------------------------------------------------------------------ pets
def quad_pet(builder, roll=None):
    sp, anims = builder()
    out = finish_quad(sp, anims)
    if roll:
        out["roll"] = dict(frames=roll(sp), fps=12, loop=True, motion="dash", geos=None)
    meta = dict(id=sp["id"], name=sp["name"], personality=sp["personality"], size=sp["size"],
                signature=sp["signature"])
    for k in ("moves", "carry", "reactions"):
        if k in sp:
            meta[k] = sp[k]
    return meta, out


def fit_anims(meta, anims, max_shift=3):
    """Keeps each animation inside the frame with one constant shift for all of
    its frames (so the motion is untouched): no filled pixel on the border, and
    grounded art keeps its outline on the bottom row."""
    W, H = meta["size"]
    for a in anims.values():
        xs, ys = [], []
        for c in a["frames"]:
            for y in range(H):
                for x in range(W):
                    v = c.px[y * W + x]
                    if v is not None and v != OUT:
                        xs.append(x)
                        ys.append(y)
        dx = dy = 0
        if xs:
            lo, hi = min(xs), max(xs)
            if lo < 1 and hi > W - 2:
                dx = rnd(((W - 1) - (lo + hi)) / 2)
            elif lo < 1:
                dx = min(1 - lo, (W - 2) - hi)
            elif hi > W - 2:
                dx = max((W - 2) - hi, 1 - lo)
            lo, hi = min(ys), max(ys)
            if hi > H - 2:
                dy = (H - 2) - hi
            elif lo < 1:
                dy = min(1 - lo, (H - 2) - hi)
        dx = max(-max_shift, min(max_shift, dx))
        dy = max(-max_shift, min(max_shift, dy))
        if a.get("anchor"):
            # Placed by its own anchor (against a wall, on a ledge): keep it exact.
            dx = dy = 0
        if dx or dy:
            a["frames"] = [c.shifted(dx, dy) for c in a["frames"]]
        a["shift"] = (dx, dy)


def build_all():
    pets = []
    m, a = quad_pet(shiba)
    pets.append((m, a, {}))

    m, a = quad_pet(tabby)
    pets.append((m, a, {}))

    m, a = dolphin()
    pets.append((m, a, {"splash": dict(type="projectile", frames=fx_droplet(8, 4, P["W"], P["c"], P["b"]),
                                       fps=10, loop=True, size=[8, 8], anim="leap", at_frame=0, origin=[13, 28],
                                       speed=60, range=40, count=5, gravity=True)}))
    m, a = penguin()
    pets.append((m, a, {}))

    m, a = quad_pet(lion)
    at = 3
    mx, my = a["roar"]["geos"][at]["mouth"]
    pets.append((m, a, {
        "roar_wave": dict(type="projectile", frames=fx_roar(), fps=10, loop=True, size=[16, 16], anim="roar",
                          at_frame=at, origin=[min(31, mx + 3), my + 1], speed=70, range=80, count=3, gravity=False),
        "roar_shake": dict(type="shake", anim="roar", at_frame=at + 1),
    }))
    m, a = quad_pet(elephant)
    at = 5
    tx, ty = a["trumpet"]["geos"][at]["trunk_tip"]
    pets.append((m, a, {"water_spray": dict(
        type="projectile", frames=fx_droplet(8, 4, P["W"], P["c"], P["b"]), fps=10, loop=True, size=[8, 8],
        anim="trumpet", at_frame=at, origin=[rnd(tx), rnd(ty)], speed=80, range=50, count=6, gravity=True)}))

    m, a = quad_pet(fox)
    pets.append((m, a, {}))

    m, a = quad_pet(panda, roll=panda_roll_frames)
    pets.append((m, a, {}))

    m, a = owl()
    pets.append((m, a, {}))

    m, a = quad_pet(dragon)
    at = 3
    mx, my = a["fire"]["geos"][at]["mouth"]
    pets.append((m, a, {"fire_breath": dict(
        type="projectile", frames=fx_fire(), fps=12, loop=True, size=[16, 16], anim="fire", at_frame=at,
        origin=[min(31, mx + 3), my + 1], speed=90, range=60, count=3, gravity=False)}))
    for meta, anims, effects in pets:
        fit_anims(meta, anims)
        W, H = meta["size"]
        for e in effects.values():
            if "origin" in e:
                dx, dy = anims[e["anim"]]["shift"]
                e["origin"] = [max(0, min(W - 1, rnd(e["origin"][0] + dx))),
                               max(0, min(H - 1, rnd(e["origin"][1] + dy)))]
    return pets


def write_pet(root, meta, anims, effects):
    d = os.path.join(root, meta["id"])
    os.makedirs(d, exist_ok=True)
    W, H = meta["size"]
    doc = dict(id=meta["id"], name=meta["name"], kind="animal", personality=meta["personality"],
               facing="right", size=[W, H], anchor=[W // 2, H - 1], animations={}, signature=meta["signature"], effects={})
    names = ORDER + [n for n in anims if n not in ORDER]
    for name in names:
        a = anims[name]
        w, h, px = strip(a["frames"])
        with open(os.path.join(d, name + ".png"), "wb") as f:
            f.write(png_bytes(w, h, px))
        entry = dict(file=name + ".png", frames=len(a["frames"]), fps=a["fps"], loop=a["loop"])
        if a.get("motion"):
            entry["motion"] = a["motion"]
        if a.get("anchor"):
            entry["anchor"] = list(a["anchor"])
        if a.get("afterimages"):
            entry["afterimages"] = True
        doc["animations"][name] = entry
    meta["carry"] = carry_for(meta["id"], meta.get("carry"))
    for k in ("moves", "carry", "reactions"):
        if meta.get(k):
            doc[k] = meta[k]
    for ename, e in effects.items():
        entry = {"type": e["type"]}
        if e.get("frames"):
            fn = "fx_" + ename + ".png"
            w, h, px = strip(e["frames"])
            with open(os.path.join(d, fn), "wb") as f:
                f.write(png_bytes(w, h, px))
            entry.update(file=fn, frames=len(e["frames"]), fps=e["fps"], loop=e["loop"], size=e["size"])
        entry.update(anim=e["anim"], at_frame=e["at_frame"])
        for k in ("origin", "speed", "range", "count", "gravity"):
            if k in e:
                entry[k] = e[k]
        doc["effects"][ename] = entry
    if not doc["effects"]:
        del doc["effects"]
    with open(os.path.join(d, "pet.json"), "w", encoding="utf-8", newline="\n") as f:
        json.dump(doc, f, indent=2)
        f.write("\n")
    return names


def lint(meta, anims):
    """Warns about clipped art: a filled (non-outline) pixel on the frame border."""
    W, H = meta["size"]
    msgs = []
    for name, a in anims.items():
        for i, c in enumerate(a["frames"]):
            if not c.bbox():
                msgs.append(f"{meta['id']}/{name}[{i}] empty")
                continue
            sides = []
            for side, cells in (("L", [(0, y) for y in range(H)]), ("R", [(W - 1, y) for y in range(H)]),
                                ("T", [(x, 0) for x in range(W)]), ("B", [(x, H - 1) for x in range(W)])):
                if any(c.get(x, y) not in (None, OUT) for x, y in cells):
                    sides.append(side)
            if sides:
                msgs.append(f"{meta['id']}/{name}[{i}] clipped {''.join(sides)}")
    return msgs


# ------------------------------------------------------------------ preview
def previews(pdir, pets):
    try:
        from PIL import Image, ImageDraw
    except ImportError:
        print("Pillow not installed: no previews")
        return
    os.makedirs(pdir, exist_ok=True)
    S = 4
    idle_rows = []

    def to_img(c):
        im = Image.new("RGBA", (c.w, c.h), (0, 0, 0, 0))
        im.putdata([(v[0], v[1], v[2], 255) if v else (0, 0, 0, 0) for v in c.px])
        return im

    def bg(w, h, cell=8):
        im = Image.new("RGBA", (w, h), (206, 208, 214, 255))
        d = ImageDraw.Draw(im)
        for y in range(0, h, cell):
            for x in range(0, w, cell):
                if (x // cell + y // cell) % 2:
                    d.rectangle([x, y, x + cell - 1, y + cell - 1], fill=(190, 192, 199, 255))
        return im

    for meta, anims, effects in pets:
        W, H = meta["size"]
        names = ORDER + [n for n in anims if n not in ORDER]
        maxf = max(len(anims[n]["frames"]) for n in names)
        lab = 90
        sheet = bg(lab + maxf * W * S, len(names) * H * S)
        d = ImageDraw.Draw(sheet)
        for r, n in enumerate(names):
            a = anims[n]
            d.text((4, r * H * S + 4), f"{n}\n{len(a['frames'])}f {a['fps']}fps", fill=(20, 20, 30, 255))
            d.line([(0, (r + 1) * H * S - 1), (sheet.width, (r + 1) * H * S - 1)], fill=(150, 150, 160, 255))
            for i, c in enumerate(a["frames"]):
                im = to_img(c).resize((W * S, H * S), Image.NEAREST)
                sheet.alpha_composite(im, (lab + i * W * S, r * H * S))
        sheet.save(os.path.join(pdir, f"{meta['id']}_sheet.png"))
        # GIF cycling all animations (each looped twice)
        gif, durs = [], []
        for n in names:
            a = anims[n]
            reps = 2 if a["loop"] else 1
            for _ in range(reps):
                for c in a["frames"]:
                    fr = bg(W * S, H * S, 16)
                    fr.alpha_composite(to_img(c).resize((W * S, H * S), Image.NEAREST))
                    ImageDraw.Draw(fr).text((3, 2), n, fill=(20, 20, 30, 255))
                    gif.append(fr.convert("RGB"))
                    durs.append(int(1000 / a["fps"]))
        gif[0].save(os.path.join(pdir, f"{meta['id']}.gif"), save_all=True, append_images=gif[1:],
                    duration=durs, loop=0)
        idle_rows.append((meta, anims["idle"]["frames"]))
    # all idle
    S2 = 4
    rowh = 48 * S2
    maxf = max(len(f) for _, f in idle_rows)
    sheet = bg(90 + maxf * 48 * S2, len(idle_rows) * rowh)
    d = ImageDraw.Draw(sheet)
    for r, (meta, frames) in enumerate(idle_rows):
        W, H = meta["size"]
        d.text((4, r * rowh + 4), meta["id"], fill=(20, 20, 30, 255))
        for i, c in enumerate(frames):
            im = to_img(c).resize((W * S2, H * S2), Image.NEAREST)
            sheet.alpha_composite(im, (90 + i * 48 * S2, r * rowh + rowh - H * S2))
    sheet.save(os.path.join(pdir, "all_idle.png"))


def main():
    if len(sys.argv) < 2:
        print(__doc__)
        sys.exit(2)
    root = sys.argv[1]
    pets = build_all()
    warns = []
    for meta, anims, effects in pets:
        names = write_pet(root, meta, anims, effects)
        rows = ", ".join("%s(%d)" % (n, len(anims[n]["frames"])) for n in names)
        print(f"{meta['id']}: {rows}" + (f"  fx: {', '.join(effects)}" if effects else ""))
        warns += lint(meta, anims)
    for w in warns:
        print("warning:", w)
    if len(sys.argv) > 2:
        previews(sys.argv[2], pets)


if __name__ == "__main__":
    main()
