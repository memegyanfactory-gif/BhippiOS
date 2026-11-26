"""A tiny pixel-art puppet rig shared by Bhippi's pet generators.

A character is a head grid, a torso grid and four limbs (thick pixel lines
ending in a hand block or a boot). A pose places them: hip and body offsets,
hand positions relative to the shoulders, foot positions relative to the hip
(x) and the ground (lift). Every part gets its own dark outline, so limbs read
against the body, in the same sticker style as the project icons.

Colours are palette letters (see PAL) or literal '#rrggbb' strings.
"""
import math
from PIL import Image

PAL = {
    "k": "#191a24",  # outline
    "w": "#f6f4ee", "W": "#d6d2c8",  # white, white shade
    "g": "#b9c0cc", "G": "#6c7584", "H": "#3d4350",  # greys / steel
    "r": "#ec4141", "R": "#a82424",
    "o": "#ff8f2a", "O": "#c75f10",
    "y": "#ffd43e", "Y": "#d69c00",
    "l": "#86de58", "n": "#4fb446", "N": "#2a7a35",
    "b": "#3e8dff", "B": "#2052b8", "Q": "#16337a",
    "c": "#68d8ff", "C": "#2b9cc4",
    "p": "#a065ff", "P": "#6034b8",
    "m": "#ff7bb8",
    "t": "#f6c896", "s": "#d4955f",  # skin, skin shade
    "T": "#91592b", "U": "#5e3818",  # brown, dark brown
    "e": "#22c2a6", "f": "#13806f",  # teal
    "v": "#a8fff0",  # pale glow
    "x": "#3be47a", "X": "#1f9e50",  # Bhippi toxic green
    "a": "#f2f3f7", "A": "#b4bccd",  # white hair
    "z": "#2c2c3c", "Z": "#18181f",  # coat
    "h": "#2b2440", "j": "#7d8a3c", "J": "#54602a",  # dark hair, olive
    "i": "#4a4fa8", "I": "#2c3070",  # indigo
    "L": "#e8e8ea", "D": "#141416",  # Bhippi logo light / dark
    "u": "#e0b060", "q": "#a87a34",  # straw
}


def rgba(c):
    h = PAL.get(c, c)
    h = h.lstrip("#")
    a = int(h[6:8], 16) if len(h) == 8 else 255
    return (int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16), a)


class Canvas:
    def __init__(self, w, h):
        self.w, self.h = w, h
        self.px = {}

    def add(self, pix, outline=True, oc="k"):
        """outline: True (full), 'outer' (only onto empty pixels), False."""
        if outline:
            ring = set()
            for (x, y) in pix:
                for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                    q = (x + dx, y + dy)
                    if q not in pix:
                        ring.add(q)
            for q in ring:
                if outline == "outer" and q in self.px:
                    continue
                self.put(q, oc)
        for q, c in pix.items():
            self.put(q, c)

    def put(self, q, c):
        if 0 <= q[0] < self.w and 0 <= q[1] < self.h:
            self.px[q] = c

    def erase(self, fn):
        self.px = {q: c for q, c in self.px.items() if not fn(*q)}

    def shift(self, dx, dy):
        self.px = {(x + dx, y + dy): c for (x, y), c in self.px.items()
                   if 0 <= x + dx < self.w and 0 <= y + dy < self.h}

    def flipv(self):
        self.px = {(x, self.h - 1 - y): c for (x, y), c in self.px.items()}

    def image(self):
        im = Image.new("RGBA", (self.w, self.h), (0, 0, 0, 0))
        for q, c in self.px.items():
            im.putpixel(q, rgba(c))
        return im


def grid(rows, ox, oy, sub=None):
    d = {}
    for j, row in enumerate(rows):
        for i, ch in enumerate(row):
            if sub and ch in sub:
                ch = sub[ch]
            if ch in (".", " ", None):
                continue
            d[(ox + i, oy + j)] = ch
    return d


def line_pts(x0, y0, x1, y1):
    pts = []
    dx, dy = abs(x1 - x0), -abs(y1 - y0)
    sx, sy = (1 if x0 < x1 else -1), (1 if y0 < y1 else -1)
    err = dx + dy
    while True:
        pts.append((x0, y0))
        if x0 == x1 and y0 == y1:
            break
        e2 = 2 * err
        if e2 >= dy:
            err += dy
            x0 += sx
        if e2 <= dx:
            err += dx
            y0 += sy
    return pts


def thick(points, w, c):
    """A polyline of w x w blocks (block top-left on the line)."""
    d = {}
    for a, b in zip(points, points[1:]):
        for (x, y) in line_pts(int(a[0]), int(a[1]), int(b[0]), int(b[1])):
            for i in range(w):
                for j in range(w):
                    d[(x + i, y + j)] = c
    if len(points) == 1:
        x, y = points[0]
        for i in range(w):
            for j in range(w):
                d[(x + i, y + j)] = c
    return d


def rect(x, y, w, h, c):
    return {(x + i, y + j): c for i in range(w) for j in range(h)}


def ellipse(cx, cy, rx, ry, c, ring=None):
    """Filled ellipse; with ring=(inner colour, thickness) only the band."""
    d = {}
    for y in range(int(cy - ry) - 1, int(cy + ry) + 2):
        for x in range(int(cx - rx) - 1, int(cx + rx) + 2):
            v = ((x + 0.5 - cx) / max(rx, 0.1)) ** 2 + ((y + 0.5 - cy) / max(ry, 0.1)) ** 2
            if v <= 1.0:
                d[(x, y)] = c
    return d


# ---- glyphs (overlays above the head) --------------------------------------

GLYPHS = {
    "Z": ["wwww", "..w.", ".w..", "wwww"],
    "z": ["www", ".w.", "www"],
    "!": ["y", "y", "y", ".", "y"],
    "?": ["ww.", "..w", ".w.", "...", ".w."],
    "heart": [".m.m.", "mmmmm", "mmmmm", ".mmm.", "..m.."],
    "spark": [".y.", "yyy", ".y."],
    "spark_s": ["y"],
    "sweat": [".c", "cc", "cc"],
    "tear": ["c", "c"],
    "anger": ["r.r", ".r.", "r.r"],
    "dust": [".W.", "WwW", ".W."],
    "dust_s": ["W"],
    "note": [".yy", ".y.", "yy."],
}


def glyph(cv, name, x, y, outline=True):
    cv.add(grid(GLYPHS[name], x, y), outline=outline)


# ---- the rig ----------------------------------------------------------------

class Char:
    DEFAULTS = dict(
        size=32, hip=(16, 24), ground=30, s=1.0, L=6, A=5,
        head_overlap=1, neck_dx=0, limb_w=2, hand_w=2, leg_w=2, boot_h=2,
        boot_len=1, sh_f=(1, -6), sh_b=(-3, -6), leg_f=(-1, 0), leg_b=(-2, 0),
        rest_fa=(1, 5), rest_ba=(0, 5), rest_ff=(0, 0), rest_bf=(-2, 0),
        eye="k", lid="t", eye_line="k", face="t", mouth="R",
        arm_b=None, hand_b=None, leg_b_col=None, boot_b=None,
        hand_rows=None, kind="character", sub=None, facing="right",
    )

    def __init__(self, **kw):
        for k, v in self.DEFAULTS.items():
            setattr(self, k, v)
        for k, v in kw.items():
            setattr(self, k, v)
        self.arm_b = self.arm_b or self.arm
        self.hand_b = self.hand_b or self.hand
        self.leg_b_col = self.leg_b_col or self.leg
        self.boot_b = self.boot_b or self.boot

    def R(self, v):
        return int(round(v * self.s))


def head_pixels(c, rows, ox, oy, eyes, mouth):
    """Head grid with eye 'E' cells and mouth '@' cells resolved."""
    ecells = [(i, j) for j, r in enumerate(rows) for i, ch in enumerate(r) if ch == "E"]
    cols = {}
    for i, j in ecells:
        cols.setdefault(i, []).append(j)
    emap = {}
    for i, js in cols.items():
        top, bot = min(js), max(js)
        for j in js:
            if eyes in ("open", "wide", "glow"):
                col = c.eye
            elif eyes == "closed":
                col = c.eye_line if j == bot else c.lid
            elif eyes == "happy":
                col = c.eye_line if j == top else c.lid
            elif eyes == "sad":
                col = c.lid if j == top else c.eye
            else:
                col = c.eye
            emap[(i, j)] = col
    d = {}
    for j, row in enumerate(rows):
        for i, ch in enumerate(row):
            if ch == ".":
                continue
            if ch == "E":
                ch = emap[(i, j)]
            elif ch == "@":
                ch = c.mouth if mouth else c.face
            d[(ox + i, oy + j)] = ch
    return d


def render(c, p):
    """Renders pose p (a dict) of character c into a Canvas."""
    cv = Canvas(c.size, c.size)
    ya = p.get("y_all", 0)
    hx0 = c.hip[0] + p.get("x", 0)
    hy0 = c.hip[1] + p.get("y", 0) + ya
    ground = c.ground + ya
    ub, tx = p.get("ub", 0), p.get("tx", 0)
    torso = p.get("torso", c.torso)
    tox, toy = hx0 + tx - c.hip_col, hy0 + ub - c.hip_row
    shf = (hx0 + tx + c.sh_f[0], hy0 + ub + c.sh_f[1])
    shb = (hx0 + tx + c.sh_b[0], hy0 + ub + c.sh_b[1])
    head = p.get("head", c.head)
    neck = (hx0 + tx + c.neck_dx + p.get("hx", 0), toy + c.head_overlap + p.get("hy", 0))
    hox, hoy = neck[0] - c.neck_col, neck[1] - len(head)
    fa, ba = p.get("fa", c.rest_fa), p.get("ba", c.rest_ba)
    ff, bf = p.get("ff", c.rest_ff), p.get("bf", c.rest_bf)
    hand_f = (shf[0] + fa[0], shf[1] + fa[1])
    hand_b = (shb[0] + ba[0], shb[1] + ba[1])
    foot_f = (hx0 + ff[0], ground - ff[1])
    foot_b = (hx0 + bf[0], ground - bf[1])
    ctx = dict(c=c, p=p, hip=(hx0, hy0), shf=shf, shb=shb, hand_f=hand_f,
               hand_b=hand_b, foot_f=foot_f, foot_b=foot_b, head=(hox, hoy),
               head_w=len(head[0]), head_h=len(head), neck=neck, headl=(hox, hoy),
               torso=(tox, toy), ground=ground)
    hide = p.get("hide", ())

    def arm(sh, hand, elbow, col, hcol):
        pts = [sh] + ([(sh[0] + elbow[0], sh[1] + elbow[1])] if elbow else []) + [hand]
        cv.add(thick(pts, c.limb_w, col))
        hw = c.hand_w
        off = (c.limb_w - hw) // 2
        cv.add(rect(hand[0] + off, hand[1] + off, hw, hw, hcol))

    def leg(top, foot, knee, col, bcol, fwd=1):
        bh = c.boot_h
        end = (foot[0], foot[1] - bh + 1)
        pts = [top] + ([(top[0] + knee[0], top[1] + knee[1])] if knee else []) + [end]
        d = thick(pts, c.leg_w, col)
        bx0 = foot[0] if fwd > 0 else foot[0] - c.boot_len
        d.update(rect(bx0, foot[1] - bh + 1, c.leg_w + c.boot_len, bh, bcol))
        cv.add(d)

    for f in p.get("pre", ()):
        f(cv, ctx)
    if "ba" not in hide:
        arm(shb, hand_b, p.get("be"), c.arm_b, c.hand_b)
    if "bl" not in hide:
        leg((hx0 + c.leg_b[0], hy0 + c.leg_b[1]), foot_b, p.get("bk"), c.leg_b_col, c.boot_b,
            p.get("bfwd", 1))
    if "fl" not in hide:
        leg((hx0 + c.leg_f[0], hy0 + c.leg_f[1]), foot_f, p.get("fk"), c.leg, c.boot,
            p.get("ffwd", 1))
    for f in p.get("mid", ()):
        f(cv, ctx)
    if "torso" not in hide:
        sk = p.get("skirt", 0)
        tp = {}
        for (x, y), col in grid(torso, tox, toy).items():
            if y >= hy0 + ub and sk:
                x += sk if y >= hy0 + ub + 2 else (sk // 2 if abs(sk) > 1 else 0)
            tp[(x, y)] = col
        cv.add(tp)
    # a front hand raised above the shoulders passes behind the head
    fa_behind = p.get("fa_behind", hand_f[1] < hoy + 3)
    if "fa" not in hide and fa_behind:
        arm(shf, hand_f, p.get("fe"), c.arm, c.hand)
    if "head" not in hide:
        cv.add(head_pixels(c, head, hox, hoy, p.get("eyes", "open"), p.get("mouth", False)))
    for f in p.get("head_fx", ()):
        f(cv, ctx)
    if "fa" not in hide and not fa_behind:
        arm(shf, hand_f, p.get("fe"), c.arm, c.hand)
    for f in p.get("post", ()):
        f(cv, ctx)
    if p.get("flipv"):
        cv.flipv()
    if p.get("clip"):
        cv.erase(p["clip"])
    for f in p.get("after", ()):
        f(cv, ctx)
    if p.get("shift"):
        cv.shift(*p["shift"])
    return cv


# ---- generic animations -----------------------------------------------------

def G(name, x=0, y=0, rel="head"):
    """A glyph placed relative to the head's top-right corner (or 'hip')."""
    def f(cv, ctx):
        if rel == "head":
            bx, by = ctx["head"][0] + ctx["head_w"], ctx["head"][1]
        else:
            bx, by = ctx[rel]
        glyph(cv, name, bx + x, by + y)
    return f


def lerp(a, b, t):
    return a + (b - a) * t


def generic(c):
    """The twelve required animations, scaled to the character."""
    R, L, A = c.R, c.L, c.A
    fa0, ba0, ff0, bf0 = c.rest_fa, c.rest_ba, c.rest_ff, c.rest_bf
    an = {}

    # idle: slow breath, one blink
    fr = []
    for i, ub in enumerate([0, 0, 0, 1, 1, 1, 1, 0]):
        fr.append(dict(ub=ub, eyes="closed" if i == 5 else "open"))
    an["idle"] = (8, True, fr)

    # walk
    fr = []
    for i in range(8):
        a = 2 * math.pi * i / 8
        sf, cf = math.sin(a), math.cos(a)
        fr.append(dict(
            y=-R(1) if abs(sf) < 0.5 else 0,
            ff=(ff0[0] + R(3 * sf), R(2 * max(0, cf))),
            bf=(bf0[0] - R(3 * sf), R(2 * max(0, -cf))),
            fa=(fa0[0] - R(2 * sf), fa0[1]),
            ba=(ba0[0] + R(2 * sf), ba0[1]),
        ))
    an["walk"] = (10, True, fr)

    # run: lean, long stride, pumping bent arms
    fr = []
    for i in range(6):
        a = 2 * math.pi * i / 6
        sf, cf = math.sin(a), math.cos(a)
        fr.append(dict(
            y=-R(1) if abs(sf) < 0.6 else 0, tx=R(1), hx=R(1),
            ff=(ff0[0] + R(4 * sf), R(3 * max(0, cf))),
            bf=(bf0[0] - R(4 * sf), R(3 * max(0, -cf))),
            fa=(R(2) - R(3 * sf), A - R(2)), fe=(R(-1), R(3)),
            ba=(R(1) + R(3 * sf), A - R(2)), be=(R(-1), R(3)),
        ))
    an["run"] = (12, True, fr)

    sit = dict(y=L - R(1), ff=(R(5), 0), fk=(R(3), -R(3)), bf=(R(3), 0), bk=(R(1), -R(3)),
               fa=(R(2), A - R(1)), ba=(R(2), A - R(1)))
    an["_sit"] = sit
    fr = []
    for i, ub in enumerate([0, 0, 0, 1, 1, 1]):
        fr.append(dict(sit, ub=ub, eyes="closed" if i == 4 else "open"))
    an["sit"] = (8, True, fr)

    fr = []
    for i, ub in enumerate([0, 0, 1, 1, 1, 1, 0, 0]):
        zx, zy = i // 2, -(i // 2)
        post = [G("z", 0 + zx, -1 + zy)]
        if i >= 4:
            post.append(G("Z", 3 + (i - 4) // 2, -5 - (i - 4) // 2))
        fr.append(dict(sit, ub=ub + R(1), hy=1, hx=1, eyes="closed",
                       fa=(R(2), A - R(1) - ub), post=post))
    an["sleep"] = (8, True, fr)

    an["jump"] = (12, False, [
        dict(y=R(2), tx=R(1), fa=(-R(1), A - R(1)), ba=(-R(2), A - R(1)), ff=(R(1), 0)),
        dict(y=R(3), tx=R(1), hy=1, fa=(-R(2), A - R(2)), ba=(-R(3), A - R(2)), ff=(R(1), 0), eyes="closed"),
        dict(y=-R(1), y_all=-R(1), fa=(R(4), -R(4)), ba=(-R(4), -R(4)), ff=(0, 0), bf=(-R(1), 0)),
        dict(y_all=-R(2), fa=(R(5), -R(3)), ba=(-R(5), -R(3)), ff=(R(2), R(2)), bf=(-R(1), R(1))),
        dict(y_all=-R(2), fa=(R(3), -R(2)), ba=(-R(3), -R(2)), ff=(R(1), R(1)), bf=(-R(2), R(1))),
        dict(y_all=-R(1), fa=(R(3), 0), ba=(-R(3), 0), ff=(R(1), 0), bf=(-R(2), 0)),
    ])

    fr = []
    for i in range(4):
        sw = 1 if i % 2 == 0 else -1
        fr.append(dict(y_all=-R(1), fa=(R(4) + sw, -R(4) + (i % 2)), ba=(-R(4) - sw, -R(3) - (i % 2)),
                       ff=(R(1) + sw, R(1)), bf=(-R(2) - sw, R(2)), eyes="wide", mouth=True))
    an["fall"] = (10, True, fr)

    fr = []
    for i, d in enumerate([0, 1, 2, 1, 0, -1, -2, -1]):
        fr.append(dict(y_all=-R(3), fa=(R(4), -R(4)), ba=(-R(4), -R(4)), hy=1,
                       ff=(ff0[0] + R(d) + 1, 0), bf=(bf0[0] + R(d), 0), skirt=d // 2,
                       eyes="sad", post=[G("sweat", 0, 2)] if i in (2, 3, 4) else []))
    an["dragged"] = (8, True, fr)

    an["land"] = (12, False, [
        dict(y=R(3), hy=1, fa=(R(3), A - R(2)), ba=(-R(3), A - R(2)), ff=(R(2), 0), bf=(-R(3), 0),
             eyes="closed", post=[G("dust_s", 0, 0, "foot_f"), G("dust_s", -3, 0, "foot_b")]),
        dict(y=R(2), fa=(R(2), A - R(1)), ba=(-R(2), A - R(1)), ff=(R(1), 0), bf=(-R(3), 0)),
        dict(y=R(1), fa=(R(1), A), ba=(-R(1), A)),
        dict(),
    ])

    fr = []
    for i, (ya, y) in enumerate([(0, R(1)), (-R(2), 0), (-R(3), 0), (-R(2), 0), (0, 0), (0, R(1))]):
        up = ya < 0
        post = [G("spark", 1, -2 if i % 2 else 0), G("spark_s", -2, 1 + (i % 2), "headl")]
        fr.append(dict(y_all=ya, y=y, eyes="happy", mouth=True,
                       fa=(R(5), -R(4)) if up else (R(3), R(1)),
                       ba=(-R(5), -R(4)) if up else (-R(3), R(1)),
                       ff=(ff0[0], R(1)) if up else ff0, post=post))
    an["happy"] = (10, True, fr)

    fr = []
    for i in range(8):
        post = []
        if i >= 2:
            post.append(G("tear", -3, 6 + (i - 2)))
        fr.append(dict(ub=R(1), hy=1, hx=0, eyes="sad", fa=(0, A + R(1)), ba=(0, A + R(1)),
                       y=R(1) if i in (3, 4, 5) else 0, post=post))
    an["sad"] = (8, True, fr)

    ex = [G("!", 1, -6)]
    an["alert"] = (12, False, [
        dict(),
        dict(y=R(1), eyes="closed"),
        dict(y=-R(1), y_all=-R(2), eyes="wide", fa=(R(3), A - R(3)), ba=(-R(3), A - R(3)), post=ex),
        dict(y_all=-R(1), eyes="wide", fa=(R(2), A - R(2)), ba=(-R(2), A - R(2)), post=ex),
        dict(y=R(1), eyes="wide", post=ex),
        dict(eyes="wide", post=ex),
    ])
    return an
