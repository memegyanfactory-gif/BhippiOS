"""Draws Bhippi's 10 hero/anime-style pets (original characters) as sprite strips.

Each character is a puppet (char_rig.py): a head grid, a torso grid and four
thick-line limbs, posed frame by frame. Shared animations (idle, walk, run,
sit, sleep, jump, fall, dragged, land, happy, sad, alert) come from
char_rig.generic(); each character adds its signature moves and effects.

    python make_characters.py [assets-dir] [preview-dir]

Writes assets/pets/<id>/pet.json + one PNG strip per animation and effect
(see docs/pets-plan.md, "Sprite format"). With a preview dir it also writes
<id>_sheet.png (every strip at 4x) and <id>.gif (idle, walk, signatures).
"""
import json
import math
import os
import sys

from PIL import Image, ImageDraw

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from char_rig import (Canvas, Char, G, PAL, ellipse, generic, glyph, grid,  # noqa: E402
                      head_pixels, line_pts, rect, render, rgba, thick)
from carry import carry_for  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
DEFAULT_ASSETS = os.path.normpath(os.path.join(HERE, "..", "assets", "pets"))

CHARS = []


def character(fn):
    CHARS.append(fn)
    return fn


def line_fx(pts, col, w=1, outline="outer"):
    """A prop drawn as a polyline (web line, beam...)."""
    def f(cv, ctx):
        cv.add(thick(pts(ctx) if callable(pts) else pts, w, col), outline=outline)
    return f


def fx(fn):
    """Wraps fn(cv, ctx) so it can sit in a pose's pre/mid/post lists."""
    return fn


# =============================================================================
# Webline: a red-and-blue wall-crawler with a goggle visor and a slash stripe
# =============================================================================

@character
def webline():
    c = Char(
        id="webline", name="Webline", personality="playful",
        head=[
            "....rrrr....",
            "..rrrrrrrr..",
            ".Rrrrrrrrrr.",
            ".Rrrrrrrrrrr",
            ".RrrQQQQQQQr",
            ".RrQQEQQQEQr",
            ".RrQQEQQQEQr",
            ".RrrQQQQQQrr",
            ".RRrrrrrrrr.",
            "..RRrrrrrr..",
            "....RRrr....",
        ],
        neck_col=6,
        torso=[
            ".BBrrrw.",
            "BBrrrwrr",
            "Bbrrwrrr",
            "Bbrwrrrb",
            "Bbbrrrbb",
            ".bbbbbb.",
            ".BbbbbB.",
        ],
        hip_col=4, hip_row=7,
        arm="r", arm_b="R", hand="b", hand_b="B",
        leg="b", leg_b_col="B", boot="r", boot_b="R",
        eye="w", lid="Q", eye_line="w", face="r",
    )
    an = generic(c)
    R, A, L = c.R, c.A, c.L

    # climb: facing a wall on the right, hands and feet alternate upwards
    fr = []
    for i in range(6):
        a = 2 * math.pi * i / 6
        s = math.sin(a)
        fr.append(dict(
            x=2, y_all=-round(1 + s), tx=1, hx=1,
            fa=(2, -A - 1 + round(2 + 2 * s)), fe=(2, -1),
            ba=(2, -A - 1 + round(2 - 2 * s)), be=(1, -1),
            ff=(3, round(3 - 2 * s)), fk=(3, -1),
            bf=(2, round(3 + 2 * s)), bk=(2, -1),
        ))
    an["climb"] = (10, True, fr)

    # hang: upside down from a web line attached to the top of the frame
    def web_down(cv, ctx):  # drawn before the flip: from the feet to the bottom
        fx_, fy_ = ctx["foot_f"]
        cv.add(thick([(fx_, fy_ + 1), (fx_, c.size - 1)], 1, "w"), outline="outer")

    fr = []
    for i in range(8):
        sw = round(math.sin(2 * math.pi * i / 8) * 1.2)
        fr.append(dict(
            ff=(0, 0), bf=(-1, 0), tx=sw, hx=sw, fa=(1 + sw, -A + 1), ba=(-1 + sw, -A + 1),
            eyes="closed" if i == 6 else "open", flipv=True, pre=[web_down],
        ))
    an["hang"] = (8, True, fr)

    # web_shoot: raise the wrist, the line flies to the top-right corner
    def web_to(frac, splat=False):
        def f(cv, ctx):
            hx_, hy_ = ctx["hand_f"]
            tx_, ty_ = c.size - 2, 1
            ex, ey = round(hx_ + (tx_ - hx_) * frac), round(hy_ + (ty_ - hy_) * frac)
            cv.add(thick([(hx_ + 1, hy_), (ex, ey)], 1, "w"), outline="outer")
            if splat:
                cv.add(grid(["w.w", ".w.", "w.w"], tx_ - 1, ty_ - 1), outline="outer")
        return f

    an["web_shoot"] = (12, False, [
        dict(fa=(2, -1), fe=(2, 1), eyes="open"),
        dict(tx=-1, fa=(3, -A), ba=(-2, 3)),
        dict(tx=-1, fa=(3, -A), ba=(-2, 3), post=[web_to(0.35)]),
        dict(tx=-1, fa=(3, -A), ba=(-2, 3), post=[web_to(0.75)]),
        dict(tx=-1, fa=(3, -A), ba=(-2, 3), post=[web_to(1.0, True)]),
        dict(tx=0, x=1, fa=(3, -A), ba=(-1, 3), ff=(1, 0), post=[web_to(1.0, True)]),
    ])

    # web_swing: pendulum under an anchor above the frame, legs trailing
    fr = []
    ax, ay, r = 16, -14, 22
    base_hand = (c.hip[0] + c.sh_f[0] + 4, c.hip[1] + c.sh_f[1] - A)
    for i in range(8):
        th = 0.24 * math.sin(2 * math.pi * i / 8)
        vel = math.cos(2 * math.pi * i / 8)  # >0 moving right
        hx_, hy_ = ax + r * math.sin(th), ay + r * math.cos(th)
        dx, dy = round(hx_ - base_hand[0]), round(hy_ - base_hand[1])
        trail = -round(2 * vel)
        fr.append(dict(
            x=dx, y_all=dy, fa=(4, -A), ba=(-1, -A + 2), be=(1, -2), fa_behind=False,
            ff=(1 + trail, 1), fk=(1, 3), bf=(-1 + trail, 2), bk=(1, 2),
            eyes="happy" if abs(th) < 0.15 else "open",
            pre=[line_fx(lambda ctx: [(ctx["hand_f"][0] + 1, ctx["hand_f"][1]), (ax, ay)], "w")],
        ))
    an["web_swing"] = (10, True, fr)

    effects = {}
    web = Canvas(8, 3)
    web.add({(i, 1): "w" for i in range(8)}, outline=False)
    web.add({(i, 2): "A" for i in range(8)}, outline=False)
    effects["web"] = ([web.image()], dict(fps=1, loop=True, tile=True,
                                          note="1px web line tile; stretch/tile along the line"))
    sp = []
    for k in range(4):
        cv = Canvas(11, 11)
        rr = [1, 3, 4, 5][k]
        pts = {}
        for ang in range(8):
            a = ang * math.pi / 4
            for t in range(rr + 1):
                pts[(5 + round(math.cos(a) * t), 5 + round(math.sin(a) * t))] = "w"
        if k >= 2:
            for ang in range(8):
                a = (ang + 0.5) * math.pi / 4
                pts[(5 + round(math.cos(a) * (rr - 1)), 5 + round(math.sin(a) * (rr - 1)))] = "A"
        cv.add(pts, outline="outer")
        sp.append(cv.image())
    effects["web_splat"] = (sp, dict(fps=12, loop=False, anchor=[5, 5]))

    # wall run: the run on its side, feet on a wall to the right
    turn = Image.ROTATE_90
    an["climb_wall"] = (14, True, [rendered(c, p, turn) for p in an["run"][2]])
    an["wall_jump"] = (12, False, [rendered(c, p, turn) for p in an["jump"][2][:3]])
    # ceiling crawl: the walk upside down, feet on the top edge
    an["ceiling"] = (12, True, [dict(p, flipv=True) for p in an["walk"][2]])
    # swinging on a line the engine draws, the hand at the top of the frame
    an["swing"] = (10, True, [hang_from_hand(c, i, 8, 16, 1) for i in range(8)])
    an["tuck"] = tuck(c)
    an["hero_land"] = hero_land(c)

    meta = dict(signature=["web_shoot", "web_swing", "climb", "hang"],
                anchors={"hang": [16, 0], "web_swing": [16, 0], "climb_wall": wall_anchor(c),
                         "wall_jump": wall_anchor(c), "ceiling": [16, 0], "swing": [16, 1]},
                moves={"wall_climb": {"speed": 90, "slips": False, "look": False, "ceiling": True,
                                      "ceiling_speed": 70},
                       "web_swing": {}},
                carry={"style": "flail", "flip": True, "hard_land": "hero_land"})
    return c, an, effects, meta


# =============================================================================
# shared helpers for props and effects
# =============================================================================

def at(key, dx=0, dy=0):
    def f(ctx):
        x, y = ctx[key]
        return (x + dx, y + dy)
    return f


def put_grid(rows, key, dx=0, dy=0, outline=True, sub=None):
    """A prop grid placed relative to a rig point (hand_f, foot_b, head...)."""
    def f(cv, ctx):
        x, y = ctx[key]
        cv.add(grid(rows, x + dx, y + dy, sub), outline=outline)
    return f


def strip_frames(n, w, h, draw):
    out = []
    for i in range(n):
        cv = Canvas(w, h)
        draw(cv, i)
        out.append(cv.image())
    return out


def dust_puffs(key, spread, size=1):
    def f(cv, ctx):
        x, y = ctx[key] if isinstance(key, str) else key
        for dx in spread:
            glyph(cv, "dust" if size > 1 else "dust_s", x + dx, y - (1 if size > 1 else 0))
    return f


# =============================================================================
# shared hero moves (the engine's scripted moves need these strips)
# =============================================================================

def rendered(c, p, turn=None):
    """A frame drawn later (build() calls it), optionally turned a quarter."""
    def f():
        im = render(c, p).image()
        return im.transpose(turn) if turn is not None else im
    return f


def wall_anchor(c):
    """Where the feet touch the wall in a frame turned a quarter anticlockwise."""
    return [c.ground, c.size - 1 - c.hip[0]]


def hero_land(c, extra=(), cape=None):
    """A superhero landing: one knee down, a fist on the ground, the other
    arm back; it holds the pose, looks up and stands."""
    R, A = c.R, c.A

    def pose(y, ub, look, dust, **kw):
        shy = c.hip[1] + y + ub + c.sh_f[1]
        fa = (R(5), c.ground - shy - c.hand_w + 1)
        p = dict(y=y, ub=ub, tx=R(1), hx=R(1), hy=0 if look else 1,
                 ff=(R(4), 0), fk=(R(3), -R(2)), bf=(-R(4), 0), bk=(-R(1), R(2)),
                 fa=fa, fe=(R(3), R(1)), ba=(-R(4), -R(1)), be=(-R(2), R(1)),
                 fa_behind=False, eyes="open" if look else "closed")
        p.update(kw)
        post = list(extra) if dust else []
        if dust:
            post += [dust_puffs("hand_f", (-R(2), R(3))), dust_puffs("foot_b", (-R(3),))]
        p["post"] = post
        if cape:
            p["pre"] = [cape(R(6), 0)]
        return p

    deep = R(3)
    return (10, False, [
        pose(deep, R(1), False, True),
        pose(deep, R(1), False, True, shift=(0, 1)),
        pose(deep, R(1), False, False),
        pose(deep, R(1), True, False),
        pose(deep, 0, True, False),
        pose(deep, 0, True, False, eyes="wide"),
        dict(y=R(2), fa=(R(2), A - R(1)), ba=(-R(2), A - R(1)), ff=(R(2), 0), bf=(-R(3), 0),
             pre=[cape(R(3), 0)] if cape else []),
        dict(y=R(1), pre=[cape(R(1), 0)] if cape else []),
    ])


def tuck(c, cape=None):
    """Curled into a ball for a somersault (the engine spins it)."""
    R, A = c.R, c.A
    fr = []
    for i in range(4):
        fr.append(dict(y=-R(1), y_all=-R(3), ub=R(1), hy=1, tx=R(1), hx=R(1),
                       ff=(R(3), R(5)), fk=(R(4), -R(1)), bf=(R(1), R(5)), bk=(R(3), -R(1)),
                       fa=(R(3), A - R(1) + (i % 2)), ba=(R(2), A - R(1)), fa_behind=False,
                       eyes="closed", pre=[cape(R(2), R(5))] if cape else []))
    return (12, True, fr)


def hang_from_hand(c, i, n, hx, hy, cape=None, **kw):
    """Hanging from the front hand held at (hx, hy) (a web line or a
    grapple line), legs trailing with the swing."""
    R, A = c.R, c.A
    fa = (R(1), -A - R(1))
    x = hx - (c.hip[0] + c.sh_f[0] + fa[0])
    ya = hy - (c.hip[1] + c.sh_f[1] + fa[1])
    sw = math.sin(2 * math.pi * i / n)
    p = dict(x=x, y_all=ya, fa=fa, fa_behind=False, ba=(-R(2), R(1) + round(sw)), be=(-R(1), R(2)),
             ff=(R(1) + round(sw * R(2)), R(1)), fk=(R(1), R(2)),
             bf=(-R(1) - round(sw * R(2)), R(2)), bk=(R(1), R(2)), eyes="open")
    if cape:
        p["pre"] = [cape(R(2) + round(sw * R(2)), 0)]
    p.update(kw)
    return p


# =============================================================================
# Ironclad: an armoured flier in steel, teal and Bhippi green
# =============================================================================

@character
def ironclad():
    c = Char(
        id="ironclad", name="Ironclad", personality="proud",
        head=[
            "....eeee....",
            "..ggeeeegg..",
            ".Gggggeeggg.",
            ".Gggggggggg.",
            ".GgHHHHHHHHg",
            ".GgHHEHHHEHg",
            ".GgHHHHHHHHg",
            ".Gggggggggg.",
            ".GGgggggGgg.",
            "..GGggggGG..",
            "....GGGG....",
        ],
        neck_col=6,
        torso=[
            "eGgggge.",
            "GgggggGg",
            "GggxXggg",
            "GggXxggg",
            "Gggggggg",
            ".eeeeee.",
            ".GgggggG",
        ],
        hip_col=4, hip_row=7,
        arm="g", arm_b="G", hand="G", hand_b="H",
        leg="g", leg_b_col="G", boot="e", boot_b="f",
        eye="x", lid="H", eye_line="x", face="g",
    )
    an = generic(c)
    A = c.A

    def jet(n, key):
        def f(cv, ctx):
            x, y = ctx[key]
            d = {}
            for j in range(n):
                cols = ["w", "x", "x", "X", "X", "X"]
                col = cols[min(j, len(cols) - 1)]
                d[(x, y + 1 + j)] = col
                if j < n - 1:
                    d[(x + 1, y + 1 + j)] = col if j < 2 else "X"
            cv.add(d, outline="outer")
        return f

    fr = []
    for i in range(6):
        bob = round(math.sin(2 * math.pi * i / 6))
        n1, n2 = [4, 5, 3, 5, 4, 3][i], [3, 4, 5, 3, 4, 5][i]
        fr.append(dict(
            y_all=-4 + bob, tx=1, fa=(-1, A), ba=(-2, A - 1), ff=(-1, 0), bf=(-3, 1),
            post=[jet(n1, "foot_f")], pre=[jet(n2, "foot_b")],
        ))
    an["fly"] = (10, True, fr)

    def glow(r):
        def f(cv, ctx):
            x, y = ctx["hand_f"]
            cx, cy = x + 3, y + 1
            if r == 1:
                cv.add({(cx, cy): "v", (cx, cy - 1): "x", (cx, cy + 1): "x", (cx + 1, cy): "x"}, outline=False)
            else:
                cv.add(ellipse(cx, cy + 0.5, r, r, "x"), outline="outer")
                cv.add(ellipse(cx, cy + 0.5, r - 1, r - 1, "v"), outline=False)
        return f

    def beam(th):
        def f(cv, ctx):
            x, y = ctx["hand_f"]
            cy = y + 1
            d = {}
            for xx in range(x + 2, c.size):
                for k in range(-th, th + 1):
                    d[(xx, cy + k)] = "w" if abs(k) < max(1, th - 1) else "x"
            cv.add(d, outline="outer")
            cv.add(ellipse(x + 3, cy + 0.5, th + 1.5, th + 1.5, "x"), outline=False)
            cv.add(ellipse(x + 3, cy + 0.5, th + 0.5, th + 0.5, "w"), outline=False)
        return f

    aim = dict(fa=(4, -1), fe=(2, 0), ba=(-2, A - 1), fa_behind=False)
    an["beam"] = (12, False, [
        dict(ba=(-1, A)),
        dict(aim, tx=-1),
        dict(aim, tx=-1, post=[glow(1)]),
        dict(aim, tx=-1, y=1, post=[glow(2)], eyes="wide"),
        dict(aim, tx=-2, y=1, post=[beam(2)], eyes="wide"),
        dict(aim, tx=-2, y=1, post=[beam(1)], eyes="wide"),
        dict(aim, tx=-1, post=[beam(0)]),
        dict(ba=(-1, A), fa=(2, 3)),
    ])

    effects = {}

    def jet_fx(cv, i):
        n = [6, 7, 5, 8][i]
        for j in range(n):
            col = ["w", "w", "x", "x", "X", "X", "X", "X"][j]
            for xx in range(4):
                if j > n - 3 and xx in (0, 3):
                    continue
                if j < 1 and xx in (0, 3):
                    continue
                cv.put((xx, j), col)
    effects["jet"] = (strip_frames(4, 4, 8, jet_fx), dict(fps=12, loop=True, anchor=[2, 0]))

    def beam_fx(cv, i):
        th = [2, 3, 2, 3][i]
        for x in range(16):
            for k in range(-th, th + 1):
                wob = (x + i * 2) % 5 == 0
                col = "w" if abs(k) < th - 1 or (wob and abs(k) < th) else "x"
                if abs(k) == th:
                    col = "X"
                cv.put((x, 3 + k), col)
    effects["beam"] = (strip_frames(4, 16, 7, beam_fx), dict(fps=12, loop=True, tile=True,
                                                             anchor=[0, 3]))
    # takeoff: crouch, the boot jets light, up it goes
    crouch = dict(y=2, hy=1, fa=(-1, A - 1), ba=(-2, A - 1), ff=(1, 0), eyes="closed")
    an["takeoff"] = (12, False, [
        dict(crouch),
        dict(crouch, y=3, post=[jet(1, "foot_f")], pre=[jet(1, "foot_b")]),
        dict(crouch, y=3, eyes="open", post=[jet(2, "foot_f")], pre=[jet(2, "foot_b")]),
        dict(y=1, y_all=-1, fa=(-1, A), ba=(-2, A), ff=(0, 1), bf=(-2, 1),
             post=[jet(3, "foot_f")], pre=[jet(3, "foot_b")]),
        dict(y_all=-3, tx=1, fa=(-1, A), ba=(-2, A - 1), ff=(-1, 0), bf=(-3, 1),
             post=[jet(4, "foot_f")], pre=[jet(5, "foot_b")]),
        dict(y_all=-4, tx=1, fa=(-1, A), ba=(-2, A - 1), ff=(-1, 0), bf=(-3, 1),
             post=[jet(5, "foot_f")], pre=[jet(4, "foot_b")]),
    ])
    # cruising: leaning into it, arms back, legs stretched out behind
    fr = []
    for i in range(6):
        bob = round(math.sin(2 * math.pi * i / 6))
        fr.append(dict(
            y_all=-4 + bob, tx=2, hx=2, fa=(-3, A - 2), fe=(-1, 2), ba=(-4, A - 3), be=(-1, 2),
            ff=(-3, 1), bf=(-5, 2), fa_behind=False,
            post=[jet([5, 6, 4][i % 3], "foot_f")], pre=[jet([4, 5, 6][i % 3], "foot_b")],
        ))
    an["fly_dash"] = (12, True, fr)

    def fist_glow(cv, ctx):
        x, y = ctx["hand_f"]
        cv.add({(x + 2, y): "x", (x + 2, y - 1): "v", (x - 1, y + 1): "x"}, outline=False)
    an["hero_land"] = hero_land(c, extra=[fist_glow])
    an["tuck"] = tuck(c)

    meta = dict(signature=["fly", "beam"],
                moves={"flight": {"kind": "jet", "takeoff": "takeoff", "hover": "fly",
                                  "cruise": "fly_dash", "beam": "beam"}},
                carry={"style": "flail", "flip": True, "hovers": True, "hard_land": "hero_land"})
    return c, an, effects, meta


# =============================================================================
# Brute: a huge green strongman with a dark crest and torn grey trousers
# =============================================================================

@character
def brute():
    c = Char(
        id="brute", name="Brute", personality="hyper",
        size=48, hip=(23, 37), ground=46, s=1.5, L=9, A=9,
        head=[
            "....hhhhh....",
            "...hhhhhhh...",
            "..nlhhhhhll..",
            ".nlllllllllll",
            ".nllllNNNNNNl",
            ".nllllEllllEl",
            ".nllllEllllEl",
            ".nllllllllnll",
            ".nlllll@@@@ll",
            "..nllllllllll",
            "...nnllllll..",
        ],
        neck_col=6, neck_dx=1, head_overlap=1,
        torso=[
            "....nnllllll......",
            "..nnllllllllllll..",
            ".nlllllllllllllll.",
            "nllllllnlllllllnll",
            "nllllllnnllllllnnl",
            "nlllllllllllllllll",
            "nllllllllnlllllll.",
            ".nlllllllnllllll..",
            ".nllllllnlnlllll..",
            "..nlllllllllllll..",
            "..nllllnlnlllll...",
            "..UTTTTTTTTTTTTU..",
            "..GgggggggggggggG.",
            "..GgggggggggggggG.",
        ],
        hip_col=9, hip_row=14,
        sh_f=(5, -11), sh_b=(-8, -12), limb_w=4, hand_w=6,
        leg_w=5, boot_h=3, boot_len=2, leg_f=(-1, -2), leg_b=(-6, -2),
        rest_fa=(2, 8), rest_ba=(-1, 9), rest_ff=(0, 0), rest_bf=(-6, 0),
        arm="l", arm_b="n", hand="l", hand_b="n",
        leg="g", leg_b_col="G", boot="l", boot_b="n",
        eye="k", lid="l", eye_line="k", face="l", mouth="N",
    )
    an = generic(c)
    A = c.A

    def torn(cv, ctx):  # ragged trouser hems above the bare feet
        for key, col in (("foot_f", "g"), ("foot_b", "G")):
            x, y = ctx[key]
            cv.add({(x - 1, y - 3): col, (x + 2, y - 3): col, (x + 4, y - 3): col}, outline=False)

    for name in list(an):
        if name.startswith("_"):
            continue
        fps, loop, poses = an[name]
        for p in poses:
            p["mid"] = list(p.get("mid", [])) + [torn]

    # smash: fists up overhead, slam the ground, shock lines
    def quake(cv, ctx):
        g = ctx["ground"]
        x, _ = ctx["hand_f"]
        for dx, h in ((-7, 2), (-4, 3), (9, 3), (12, 2)):
            cv.add({(x + dx, g - j): "W" for j in range(h)}, outline="outer")
        glyph(cv, "dust", x - 3, g - 2)
        glyph(cv, "dust", x + 6, g - 2)

    up = dict(fa=(2, -A - 3), fe=(3, -4), ba=(-1, -A - 3), be=(-2, -4))
    slam = dict(y=4, ub=2, tx=2, hy=1, fa=(8, A + 4), fe=(6, 3), ba=(6, A + 4), be=(3, 3),
                ff=(2, 0), bf=(-8, 0), eyes="closed", mouth=True)
    an["smash"] = (12, False, [
        dict(),
        dict(y=2, fa=(4, 2), ba=(2, 3)),
        dict(up, y=-1, y_all=-1, mouth=True),
        dict(up, y=-2, y_all=-2, mouth=True, eyes="wide"),
        dict(slam, post=[quake]),
        dict(slam, shift=(1, 0), post=[quake]),
        dict(slam, shift=(-1, 0), y=3),
        dict(y=1, fa=(4, A), ba=(1, A)),
    ])

    fr = []
    for i in range(6):
        pump = [0, 1, 1, 0, 1, 1][i]
        fr.append(dict(
            fa=(5, -5 - pump), fe=(7, 0), ba=(-5, -5 - pump), be=(-6, 0), fa_behind=False,
            y=pump, mouth=True, eyes="happy" if i in (1, 2, 4) else "closed",
            post=[G("spark", 2, -2 if i % 2 else 2)] if i in (1, 2, 4, 5) else [],
        ))
    an["flex"] = (8, True, fr)

    an["stomp"] = (12, False, [
        dict(),
        dict(tx=-1, ff=(3, 5), fk=(5, 2), fa=(5, 5), ba=(-3, 6)),
        dict(tx=-2, y=-1, ff=(4, 10), fk=(6, 1), fa=(6, 3), ba=(-4, 4), mouth=True),
        dict(tx=-2, y=-1, ff=(4, 11), fk=(6, 0), fa=(6, 2), ba=(-4, 3), mouth=True, eyes="wide"),
        dict(y=3, ub=1, ff=(4, 0), fa=(5, A), ba=(-2, A), eyes="closed",
             post=[dust_puffs("foot_f", (-4, 6), 2)], shift=(0, 1)),
        dict(y=2, ff=(4, 0), fa=(4, A), post=[dust_puffs("foot_f", (-6, 8), 2)], shift=(1, 0)),
        dict(y=1, ff=(3, 0), shift=(-1, 0)),
        dict(),
    ])

    def shock(cv, i):
        r = [3, 7, 12, 16, 20, 23][i]
        d = {}
        for x in range(48):
            dx = abs(x - 24)
            if r - 3 <= dx <= r:
                h = max(1, 4 - (dx - (r - 3)) - i // 2)
                for j in range(h):
                    d[(x, 11 - j)] = "w" if j == h - 1 else "W"
        if i < 3:
            for x in range(24 - 2 * i - 2, 24 + 2 * i + 3):
                d[(x, 11)] = "W"
        cv.add(d, outline="outer")
    effects = {"shockwave": (strip_frames(6, 48, 12, shock),
                             dict(fps=12, loop=False, anchor=[24, 11]))}
    # the smash leap: a deep crouch, a huge jump with both fists up, a crash landing
    an["leap_crouch"] = (10, False, [
        dict(y=2, fa=(4, 2), ba=(2, 3), mid=[torn]),
        dict(y=4, ub=1, hy=1, fa=(-2, A), ba=(-4, A), ff=(2, 0), bf=(-7, 0), eyes="closed", mid=[torn]),
        dict(y=5, ub=2, hy=1, fa=(-4, A - 1), ba=(-6, A - 1), ff=(2, 0), bf=(-7, 0), mouth=True,
             mid=[torn]),
        dict(y=5, ub=2, hy=1, fa=(-4, A - 1), ba=(-6, A - 1), ff=(2, 0), bf=(-7, 0), mouth=True,
             eyes="wide", mid=[torn], shift=(1, 0)),
    ])
    fr = []
    for i in range(4):
        wob = i % 2
        fr.append(dict(up, y=-2, y_all=-3, mouth=True, eyes="wide", fa_behind=False,
                       ff=(3, 5 + wob), fk=(5, 1), bf=(-5, 4 - wob), bk=(-2, 3), mid=[torn]))
    an["leap"] = (10, True, fr)
    an["smash_land"] = (12, False, [
        dict(slam, post=[quake], mid=[torn]),
        dict(slam, shift=(1, 0), post=[quake], mid=[torn]),
        dict(slam, shift=(-1, 0), post=[quake], mid=[torn]),
        dict(slam, y=3, mid=[torn]),
        dict(slam, y=3, eyes="open", mid=[torn]),
        dict(y=2, fa=(4, A), ba=(1, A), mouth=True, mid=[torn]),
        dict(y=1, fa=(4, A), ba=(1, A), mid=[torn]),
    ])

    meta = dict(signature=["smash", "flex", "stomp"],
                moves={"smash_leap": {"apex": 2.6, "crouch": "leap_crouch", "air": "leap"}},
                carry={"style": "struggle", "smash_land": "smash_land"})
    return c, an, effects, meta


# =============================================================================
# Shade Hunter: a dark-coated hunter with glowing teal eyes and shadow minions
# =============================================================================

MINION = [
    "..ZZZ..",
    ".ZPPPZ.",
    ".PvPvP.",
    ".ZPPPZ.",
    "..ZPZ..",
    ".ZPPPZ.",
    "ZZPPPZZ",
    "Z.PPP.Z",
]


def minion_frame(cv, x, y, step=0):
    """A tiny shadow soldier with its feet at (x+3, y)."""
    cv.add(grid(MINION, x, y - 11))
    legs = {0: ((2, 4), (4, 2)), 1: ((2, 3), (4, 3)), 2: ((1, 4), (5, 2)), 3: ((2, 3), (4, 3))}[step % 4]
    d = {}
    for (lx, fx_) in [legs[0], legs[1]]:
        for j in range(3):
            xx = lx + (fx_ - lx) * j // 2
            d[(x + xx, y - 3 + j)] = "Z"
    cv.add(d)


@character
def shade_hunter():
    c = Char(
        id="shade_hunter", name="Shade Hunter", personality="calm",
        head=[
            "...hhh.h....",
            "..hhhhhhhh..",
            ".hhhhhhhhhh.",
            "hhhhhhhhhhhh",
            ".hhhhthhhthh",
            ".hhhhtttttth",
            ".hhhtEtttEtt",
            ".hhhtEtttEtt",
            "..hhtttttts.",
            "...hstt@ts..",
            "....sssss...",
        ],
        neck_col=6,
        torso=[
            ".zzzzzz.",
            "zZzzzwzz",
            "zZzzwezz",
            "zZzzzzzz",
            "zZzzzzzz",
            "zZzzzzzz",
            "zZTTTTTz",
            "zZzzz.zz",
            "zZzz..zz",
            "Zzz...Zz",
            "ZZ.....Z",
        ],
        hip_col=4, hip_row=7,
        arm="z", arm_b="Z", hand="t", hand_b="s",
        leg="H", leg_b_col="Z", boot="Z", boot_b="Z",
        eye="e", lid="t", eye_line="f", face="t",
    )
    an = generic(c)
    A = c.A
    # coat tails trail behind when moving
    for name, k in (("walk", -1), ("run", -2), ("fall", 1), ("jump", 1)):
        for i, p in enumerate(an[name][2]):
            p["skirt"] = k if (name in ("walk", "run") and i % 2 == 0) else (k // 2 if name in ("walk", "run") else k)

    def rising(x, h, step=0):
        def f(cv, ctx):
            g = ctx["ground"]
            tmp = Canvas(c.size, c.size)
            minion_frame(tmp, x, g + 1 + (11 - h), step)
            for q, col in tmp.px.items():
                if q[1] <= g:
                    cv.put(q, col)
            cv.add({(x + i, g): "P" for i in range(-1, 8)}, outline=False)
        return f

    def ring(r):
        def f(cv, ctx):
            g = ctx["ground"]
            d = {}
            for q in ellipse(16, g + 0.5, r, max(1, r / 4), "P"):
                d[q] = "P"
            for q in ellipse(16, g + 0.5, r - 1.5, max(0.5, r / 4 - 0.8), "P"):
                d.pop(q, None)
            cv.add(d, outline=False)
        return f

    raise_ = dict(fa=(3, -A - 1), fe=(3, -2), fa_behind=False, ba=(-2, A - 1), eyes="glow")
    an["summon"] = (10, False, [
        dict(eyes="glow"),
        dict(fa=(3, 0), eyes="glow", pre=[ring(4)]),
        dict(raise_, skirt=-1, pre=[ring(8)]),
        dict(raise_, skirt=1, pre=[ring(11), rising(-1, 4), rising(23, 3)]),
        dict(raise_, skirt=-1, pre=[ring(12), rising(-1, 8), rising(23, 7)]),
        dict(raise_, skirt=1, pre=[ring(12), rising(-1, 11), rising(23, 11)]),
        dict(raise_, skirt=0, pre=[ring(10), rising(-1, 11, 1), rising(23, 11, 1)]),
        dict(fa=(2, 4), eyes="glow", pre=[rising(-1, 11, 2), rising(23, 11, 2)]),
    ])

    kneel = dict(y=3, ff=(3, 0), fk=(3, -2), bf=(-6, 0), bk=(-2, 4), fa=(2, A - 2), ba=(1, A - 1),
                 hy=1, eyes="closed")
    fr = []
    for i, ub in enumerate([0, 0, 1, 1, 1, 0]):
        fr.append(dict(kneel, ub=ub, skirt=-1 if i in (2, 3) else 0,
                       eyes="glow" if i == 5 else "closed"))
    an["kneel"] = (8, True, fr)

    effects = {}
    effects["shadow_soldier"] = (
        strip_frames(4, 9, 14, lambda cv, i: minion_frame(cv, 1, 13 - (1 if i % 2 else 0), i)),
        dict(fps=8, loop=True, anchor=[4, 13], note="walks right; flip for left"))

    def ring_fx(cv, i):
        r = [3, 6, 9, 12, 14, 15][i]
        d = ellipse(16, 5, r, max(1.2, r / 3), "P" if i < 4 else "I")
        inner = ellipse(16, 5, r - 1.6, max(0.4, r / 3 - 1), "P")
        for q in inner:
            d.pop(q, None)
        for q in list(d)[:: 3]:
            d[q] = "e" if i < 5 else "P"
        cv.add(d, outline=False)
    effects["summon_ring"] = (strip_frames(6, 32, 10, ring_fx), dict(fps=10, loop=False, anchor=[16, 5]))
    meta = dict(signature=["summon", "kneel"])
    return c, an, effects, meta


# =============================================================================
# Ronin: a calm swordsman under a wide straw hat
# =============================================================================

def sword(dx, dy, length=9, key="hand_f", sheath=False):
    """A katana from the hand along (dx, dy)."""
    def f(cv, ctx):
        x, y = ctx[key]
        n = math.hypot(dx, dy)
        ux, uy = dx / n, dy / n
        hx, hy = x + 1, y + 1
        d = {}
        for t in range(-2, length + 1):
            q = (round(hx + ux * t), round(hy + uy * t))
            d[q] = "T" if t < 1 else ("w" if t < length else "g")
        g = (round(hx + ux * 1 - uy * 1), round(hy + uy * 1 + ux * 1))
        g2 = (round(hx + ux * 1 + uy * 1), round(hy + uy * 1 - ux * 1))
        d[g] = "y"
        d[g2] = "y"
        cv.add(d, outline="outer")
    return f


@character
def ronin():
    c = Char(
        id="ronin", name="Ronin", personality="calm",
        head=[
            "......uuuu......",
            "....uuuuuuuu....",
            "..uuuquuuuuuuu..",
            "qqqqqqqqqqqqqqqq",
            "..hhhssssssss...",
            ".hhhhtEtttEtt...",
            "hhhhttEtttEtt...",
            ".hhhttttttttt...",
            "...hhttttt@ts...",
            "....hsssssss....",
        ],
        neck_col=8,
        torso=[
            "..iwwi..",
            ".iiiwiii",
            "iIiiwiii",
            "iIiiiwii",
            "iIiiiiiiyT",
            "eeeeeeeeyT",
            "iIiiiiiiTU",
        ],
        hip_col=4, hip_row=7,
        arm="i", arm_b="I", hand="t", hand_b="s",
        leg="I", leg_b_col="I", boot="q", boot_b="U", leg_w=3,
        leg_f=(-1, 0), leg_b=(-3, 0), rest_bf=(-3, 0),
        eye="k", lid="t", eye_line="k", face="t",
    )
    an = generic(c)
    A = c.A
    no_hilt = [r[:8] for r in c.torso]

    def crescent(a0, a1, w, col="w"):
        def f(cv, ctx):
            cx, cy = ctx["shf"][0] - 1, ctx["shf"][1] + 2
            d = {}
            for a10 in range(a0, a1 + 1, 2):
                a = math.radians(a10)
                mid = (a10 - a0) / max(1, a1 - a0)
                ww = max(1, round(w * math.sin(math.pi * mid)))
                for k in range(ww):
                    r = 11 - k
                    d[(round(cx + r * math.cos(a)), round(cy + r * math.sin(a)))] = col if k == 0 else "A"
            cv.add(d, outline=False)
        return f

    an["slash"] = (12, False, [
        dict(fa=(3, 3)),
        dict(fa=(5, 2), y=1, tx=-1, ff=(2, 0), eyes="closed"),
        dict(torso=no_hilt, fa=(6, -2), fe=(4, 1), fa_behind=False, y=1, ff=(3, 0), bf=(-4, 0),
             post=[sword(1, -1.4, 9)], eyes="wide"),
        dict(torso=no_hilt, fa=(6, 1), fe=(4, 0), y=2, tx=2, ff=(4, 0), bf=(-4, 0),
             post=[sword(1, 0.2, 10), crescent(-80, 50, 3)]),
        dict(torso=no_hilt, fa=(5, 4), fe=(4, 2), y=2, tx=2, ff=(4, 0), bf=(-4, 0),
             post=[sword(1, 1.2, 9), crescent(-40, 70, 1, "A")]),
        dict(torso=no_hilt, fa=(5, 4), fe=(4, 2), y=1, tx=1, ff=(3, 0), bf=(-4, 0),
             post=[sword(1, 1.2, 9)], eyes="closed"),
        dict(fa=(3, 3), y=1, eyes="closed"),
        dict(fa=(3, 3)),
    ])

    sit = dict(y=c.L - 1, ff=(3, 0), fk=(4, -2), bf=(-1, 0), bk=(-3, -1),
               fa=(2, A - 2), fe=(2, 2), ba=(3, A - 2), eyes="closed")
    fr = []
    for i, ub in enumerate([0, 0, 1, 1, 1, 0]):
        post = []
        if i in (2, 3):
            post.append(G("spark_s", 1, 2 - i))
        fr.append(dict(sit, ub=ub, post=post))
    an["meditate"] = (8, True, fr)

    def arc(cv, i):
        r = [5, 9, 10, 10][i]
        d = {}
        for a10 in range(-60, 61, 3):
            a = math.radians(a10)
            for k in range(3 if i < 3 else 1):
                rr = r - k
                q = (round(12 + rr * math.cos(a) - 6), round(12 + rr * math.sin(a)))
                thick_ = 2 - abs(a10) / 40
                if k <= thick_:
                    d[q] = "w" if k == 0 else ("A" if i < 3 else "A")
        cv.add(d, outline=False)
    effects = {"slash_arc": (strip_frames(4, 24, 24, arc), dict(fps=12, loop=False, anchor=[6, 12]))}
    meta = dict(signature=["slash", "meditate"])
    return c, an, effects, meta


# =============================================================================
# Mecha: a little pilot robot that folds into a car
# =============================================================================

def car(cv, x0, ground, w=22, roof=1.0, phase=0, bob=0, head=None):
    top = ground - 6 + bob
    if roof > 0:
        rh = max(1, round(4 * roof))
        d = {}
        for j in range(rh):
            y = top - rh + j
            a, b = x0 + 5 - min(j, 2) + (0 if j else 1), x0 + w - 7 + min(j, 1)
            for x in range(a, b + 1):
                win = j >= 1 and x not in (a, b, (a + b) // 2 + 1)
                d[(x, y)] = "c" if win else "w"
        cv.add(d)
    d = {}
    for x in range(x0, x0 + w):
        d[(x, top)] = "w"
        d[(x, top + 1)] = "b"
        d[(x, top + 2)] = "b" if x not in (x0 + w // 2,) else "B"
        d[(x, top + 3)] = "B"
    d[(x0 + w - 1, top + 1)] = "y"
    d[(x0 + w - 2, top + 1)] = "y"
    d[(x0, top + 1)] = "r"
    for x in range(x0 + 3, x0 + w - 3):
        d[(x, top)] = "w"
    cv.add(d)
    for wx in (x0 + 2, x0 + w - 7):
        wd = {}
        for j in range(4):
            for i in range(4):
                wd[(wx + i, ground - 3 + j)] = "H"
        spin = [(1, 1), (2, 1), (2, 2), (1, 2)][phase % 4]
        wd[(wx + spin[0], ground - 3 + spin[1])] = "g"
        cv.add(wd)


@character
def mecha():
    c = Char(
        id="mecha", name="Mecha", personality="playful",
        head=[
            "......y.....",
            "......G.....",
            "..wwwwwwww..",
            ".Wwwwwwwwwww",
            ".WwQQQQQQQQw",
            ".WwQcEccEcQw",
            ".WwQcEccEcQw",
            ".WwQQQQQQQQw",
            ".Wwwwwwwwwww",
            ".WWwGgGgGww.",
            "..WWWWWWWW..",
        ],
        neck_col=6,
        torso=[
            ".wwwwww.",
            "Wwbbbbww",
            "WbbyybbW",
            "WbbyybbW",
            "Wwbbbbww",
            ".GGGGGG.",
            ".GgggggG",
        ],
        hip_col=4, hip_row=7,
        arm="w", arm_b="W", hand="G", hand_b="H",
        leg="w", leg_b_col="W", boot="b", boot_b="B", boot_len=2,
        eye="v", lid="c", eye_line="Q", face="w",
    )
    an = generic(c)
    A = c.A
    g = c.ground

    def head_at(dx, dy, eyes="open"):
        def f(cv, ctx):
            cv.add(head_pixels(c, c.head, 10 + dx, 6 + dy, eyes, False))
        return f

    def car_frame(w, roof, phase=0, bob=0, head=None, puff=None):
        def draw():
            cv = Canvas(32, 32)
            x0 = 16 - w // 2
            if head:
                head(cv, None)
            car(cv, x0, g, w, roof, phase, bob)
            if puff:
                for (dx, dy, n) in puff:
                    glyph(cv, n, x0 + dx, g - 3 + dy)
            return cv.image()
        return draw

    an["transform"] = (12, False, [
        dict(),
        dict(y=2, fa=(1, 3), ba=(0, 3), eyes="happy"),
        dict(y=4, ub=1, hy=2, fa=(2, 1), ba=(1, 1), ff=(2, 0), bf=(-3, 0)),
        car_frame(12, 0, head=head_at(0, 10)),
        car_frame(17, 0, head=head_at(0, 13, "happy")),
        car_frame(22, 0.5, 1),
        car_frame(22, 1.0, 2, bob=-1),
        car_frame(22, 1.0, 3),
    ])
    fr = []
    for i in range(6):
        puff = [(-2 - i // 2, -1, "dust_s")] if i % 3 != 2 else [(-4, -2, "dust")]
        fr.append(car_frame(22, 1.0, i, bob=-1 if i in (1, 4) else 0, puff=puff))
    an["drive"] = (12, True, fr)

    def scan(spread_c):
        def f(cv, ctx):
            hx_, hy_ = ctx["head"]
            ex, ey = hx_ + ctx["head_w"], hy_ + 5
            d = {}
            for x in range(ex, c.size):
                t = (x - ex) / max(1, c.size - ex)
                cy = ey + spread_c * t
                half = 0.5 + 3 * t
                for y in range(round(cy - half), round(cy + half) + 1):
                    edge = abs(y - cy) > half - 1
                    d[(x, y)] = "#68d8ffaa" if not edge else "#a8fff0dd"
            cv.add(d, outline=False)
        return f

    fr = []
    sweep = [-4, -2, 1, 4, 2, -1]
    for i, s in enumerate(sweep):
        fr.append(dict(fa=(3, 2), fe=(2, 1), hy=0 if i else -1, head_fx=[scan(s)],
                       eyes="wide", tx=-1 if s > 2 else 0))
    an["scan"] = (10, True, fr)

    def scan_fx(cv, i):
        for x in range(20):
            t = x / 19
            half = 0.5 + 5 * t
            for y in range(round(6 - half), round(6 + half) + 1):
                edge = abs(y - 6) > half - 1
                lit = (x + i * 3) % 6 < 2
                cv.put((x, y), "#a8fff0ee" if edge or lit else "#68d8ff99")
    effects = {"scan_beam": (strip_frames(4, 20, 12, scan_fx), dict(fps=10, loop=True, anchor=[0, 6]))}
    meta = dict(signature=["transform", "drive", "scan"])
    return c, an, effects, meta


# =============================================================================
# Professor Rift: a wild-haired, moustached scientist with a portal gadget
# =============================================================================

def portal_px(cx, cy, rx, ry, phase):
    d = {}
    for y in range(int(cy - ry) - 1, int(cy + ry) + 2):
        for x in range(int(cx - rx) - 1, int(cx + rx) + 2):
            u, v = (x + 0.5 - cx) / max(rx, 0.3), (y + 0.5 - cy) / max(ry, 0.3)
            r = math.hypot(u, v)
            if r > 1:
                continue
            if r > 0.8:
                col = "X"
            elif r > 0.6:
                col = "x"
            else:
                ang = math.atan2(v, u)
                col = "v" if math.sin(ang * 2 + r * 7 - phase) > 0.2 else "x"
                if r < 0.2:
                    col = "w"
            d[(x, y)] = col
    return d


@character
def professor_rift():
    c = Char(
        id="professor_rift", name="Professor Rift", personality="lazy",
        head=[
            "a..a.aa.a...",
            "aa.aaaaaaa..",
            "aaaaaaaaaaa.",
            "aAaaaaaaaaaa",
            "aAaHHoOHoOH.",
            "aAattOOtOOt.",
            "aAAttttttttt",
            "aAAtEtttEttt",
            ".AAttttttts.",
            ".AAAtaaaaaa.",
            "..Attt@tta..",
            "....ssss....",
        ],
        neck_col=6,
        torso=[
            ".wwppww.",
            "WwwpyywW",
            "WwwppwwW",
            "WwwppwwW",
            "WwwppwwW",
            "Wwwwwwww",
            "WwwwwWww",
            "WWwww.ww",
            "WWww..Ww",
            ".W.....W",
        ],
        hip_col=4, hip_row=7,
        arm="w", arm_b="W", hand="t", hand_b="s",
        leg="H", leg_b_col="H", boot="U", boot_b="U",
        eye="k", lid="t", eye_line="k", face="t",
    )
    an = generic(c)
    A = c.A
    # lazy: half-lidded most of the time
    for p in an["idle"][2]:
        if p.get("eyes") == "open":
            p["eyes"] = "sad"

    gadget = put_grid(["Gxx", "GGG"], "hand_f", 1, -1)
    px = 26

    def portal(rx, ry, phase):
        def f(cv, ctx):
            cv.add(portal_px(px, 19, rx, ry, phase), outline="outer")
        return f

    def blob(x):
        def f(cv, ctx):
            cv.add({(x, 19): "x", (x + 1, 19): "v", (x, 20): "x"}, outline="outer")
        return f

    aim = dict(fa=(4, 0), fe=(2, 1), fa_behind=False, eyes="open", post=[gadget])
    cl = lambda edge: (lambda x, y: x >= edge)  # noqa: E731
    an["portal"] = (12, False, [
        dict(aim),
        dict(aim, post=[gadget, blob(23)]),
        dict(aim, after=[portal(1.5, 6, 0)]),
        dict(aim, after=[portal(3.5, 10, 1)]),
        dict(dict(aim, x=2, ff=(2, 0), bf=(-3, 1)), clip=cl(px), after=[portal(4, 11, 2)]),
        dict(dict(aim, x=8), clip=cl(px), after=[portal(4, 11, 4)]),
        dict(hide=("fa", "ba", "fl", "bl", "torso", "head"), after=[portal(3, 9, 5)]),
        dict(hide=("fa", "ba", "fl", "bl", "torso", "head"), after=[portal(1, 4, 6)]),
    ])

    bubbles = [["#?!", "y"], ["%&", "r"], ["~@", "p"], ["!!", "y"]]

    def bubble(i):
        def f(cv, ctx):
            hx_, hy_ = ctx["head"]
            bx, by = hx_ + 7, max(0, hy_ - 9)
            d = {}
            for x in range(bx, bx + 11):
                for y in range(by, by + 6):
                    if (x in (bx, bx + 10)) and (y in (by, by + 5)):
                        continue
                    d[(x, y)] = "w"
            d[(bx + 2, by + 6)] = "w"
            d[(bx + 1, by + 7)] = "w"
            cv.add(d)
            glyphs, col = bubbles[(i // 2) % 4]
            sym = {
                "#": [".k.k", "kkkk", ".k.k"], "?": ["kk", ".k", "k."], "!": ["k", "k", "."],
                "%": ["k.k", ".k.", "k.k"], "&": [".k.", "k.k", ".kk"], "~": ["....", ".k.k", "k.k."],
                "@": ["kkk", "kRk", "kk."],
            }
            x = bx + 2
            for ch in glyphs:
                g_ = sym[ch]
                for j, row in enumerate(g_):
                    for k_, cc in enumerate(row):
                        if cc != ".":
                            cv.put((x + k_, by + 1 + j + (1 if (i + x) % 2 else 0)), col if cc == "k" else cc)
                x += len(g_[0]) + 1
        return f

    fr = []
    for i in range(8):
        fr.append(dict(eyes="sad", mouth=i % 2 == 0, fa=(3, 1 + (i % 4 == 1) * -2), fe=(3, 2),
                       hy=1 if i in (4, 5) else 0, post=[bubble(i)]))
    an["mutter"] = (10, True, fr)

    effects = {}
    effects["portal_open"] = (strip_frames(4, 12, 24, lambda cv, i: cv.add(
        portal_px(6, 12, [1, 2.5, 4, 5][i], [3, 6, 9, 11][i], i), outline="outer")),
        dict(fps=12, loop=False, anchor=[6, 12]))
    effects["portal"] = (strip_frames(4, 12, 24, lambda cv, i: cv.add(
        portal_px(6, 12, 5 - (i % 2) * 0.4, 11, i * 1.5), outline="outer")),
        dict(fps=10, loop=True, anchor=[6, 12]))
    effects["portal_close"] = (strip_frames(4, 12, 24, lambda cv, i: cv.add(
        portal_px(6, 12, [4.5, 3, 1.5, 0.6][i], [10, 7, 4, 1.5][i], i), outline="outer")),
        dict(fps=12, loop=False, anchor=[6, 12]))
    meta = dict(signature=["portal", "mutter"])
    return c, an, effects, meta


# =============================================================================
# Nephew: the professor's nervous sidekick in a yellow hoodie and round glasses
# =============================================================================

@character
def nephew():
    c = Char(
        id="nephew", name="Nephew", personality="hyper",
        head=[
            "...o.oo.o...",
            "..ooooooooo.",
            ".oooooooooo.",
            "oOoooooooooo",
            "oOooooottooo",
            ".OoottttHHHt",
            ".OottHHHHEwH",
            ".OottHEwHEwH",
            "..ottHEwHHHH",
            "..sttHHHt@t.",
            "...stttttt..",
            "....ssss....",
        ],
        neck_col=6,
        torso=[
            "YYyyyy..",
            "YYyyywy.",
            "Yyyyywyy",
            "Yyyyyyyy",
            "Yyyyyyyy",
            ".YyYYYyy",
            ".YYYYYYY",
        ],
        hip_col=4, hip_row=7,
        arm="y", arm_b="Y", hand="t", hand_b="s",
        leg="j", leg_b_col="J", boot="w", boot_b="W", boot_len=2,
        eye="k", lid="w", eye_line="k", face="t",
    )
    # glasses: lenses need two-row eyes; tidy the grid
    c.head = [
        "...o.oo.o...",
        "..ooooooooo.",
        ".oooooooooo.",
        "oOoooooooooo",
        "oOooooottoot",
        ".OoottHHHHHH",
        ".OottHwEHwEH",
        ".OottHwEHwEH",
        "..ottHHHHHHH",
        "..sttttt@t..",
        "...sttttts..",
        "....ssss....",
    ]
    an = generic(c)
    A = c.A
    # nervous: idle glances with a sweat drop now and then
    for i, p in enumerate(an["idle"][2]):
        if i in (2, 3):
            p["post"] = [G("sweat", 0, 3)]

    fr = []
    for i in range(8):
        a = 2 * math.pi * i / 4
        s = math.sin(a)
        post = [G("sweat", 1 + (i % 2), 1 - (i % 4)), G("sweat", -16 - (i % 2), 2 - (i % 3))]
        fr.append(dict(
            x=(1 if i % 2 else -1), y=-1 if i % 2 else 0,
            fa=(3, -A - round(s)), fa_behind=False, ba=(-3, -A + round(s)),
            ff=(1 + round(2 * s), 2 if s > 0 else 0), bf=(-2 - round(2 * s), 0 if s > 0 else 2),
            eyes="wide", mouth=True, post=post,
        ))
    an["panic"] = (12, True, fr)

    fr = []
    for i, (ya, y) in enumerate([(0, 2), (-2, 0), (-4, 0), (-3, 0), (-1, 0), (0, 1)]):
        up = ya < 0
        fr.append(dict(
            y_all=ya, y=y, eyes="happy", mouth=True,
            fa=(1, -A - 1) if up else (3, -A + 2), ba=(-1, -A - 1) if up else (-2, -A + 2),
            ff=(1, 2) if up else (0, 0), bf=(-2, 1) if up else (-2, 0),
            post=[G("spark", 1 - i, -2), G("spark", -15 + i, 0)] if up else [G("spark_s", 0, 0)],
        ))
    an["cheer"] = (10, True, fr)
    meta = dict(signature=["panic", "cheer"])
    return c, an, {}, meta


# =============================================================================
# Bhippi Bot: the house mascot built from the Branch B mark
# =============================================================================

def node_px(x, y, r=1):
    """A Bhippi node: dark core, green ring (r=1: 3x3, r=2: 5x5)."""
    if r == 1:
        d = {(x + i, y + j): "x" for i in range(3) for j in range(3)}
        d[(x + 1, y + 1)] = "D"
    else:
        d = {(x + i, y + j): "x" for i in range(5) for j in range(5)
             if not (i in (0, 4) and j in (0, 4))}
        for i in range(1, 4):
            for j in range(1, 4):
                d[(x + i, y + j)] = "D"
    return d


@character
def bhippi_bot():
    c = Char(
        id="bhippi_bot", name="Bhippi Bot", personality="playful",
        head=[
            "...xxxxx...",
            ".xxxXXXxxx.",
            ".xxDDDDDxx.",
            "xxDDDDDDDxx",
            "xxDDDEDDEDx",
            "xxDDDEDDEDx",
            "xxDDDDDDDxx",
            ".xxDDDDDxx.",
            ".xxxDDDxxx.",
            "...xxxxx...",
        ],
        neck_col=3, neck_dx=-3, head_overlap=1,
        torso=[
            "LLLLLL...",
            "LLDDDLL..",
            "LLDDDDLL.",
            "LLDDDLL..",
            "LLLLLLL..",
            "LLDDDDLL.",
            "LLDDDDDLL",
            "LLDDDDLL.",
            "LLLLLLLL.",
        ],
        hip_col=3, hip_row=9,
        sh_f=(5, -6), sh_b=(-3, -6), rest_fa=(1, 4), rest_ba=(-1, 4), A=4, limb_w=1, hand_w=2,
        arm="A", arm_b="G", hand="x", hand_b="X",
        leg="L", leg_b_col="A", boot="L", boot_b="A", leg_f=(-1, 0), leg_b=(-3, 0),
        rest_ff=(-1, 0), rest_bf=(-3, 0),
        eye="x", lid="D", eye_line="x", face="D",
    )
    an = generic(c)
    A = c.A

    fr = []
    for i in range(8):
        w = round(2 * math.sin(2 * math.pi * i / 8))
        fr.append(dict(fa=(3 + w, -A - 3), fe=(3, -1), fa_behind=False, eyes="happy" if i in (2, 3, 4) else "open",
                       hx=1 if w > 0 else 0, ub=1 if i in (5, 6) else 0))
    an["wave"] = (10, True, fr)

    # branch: a node pops out, runs right, then splits like a git branch
    def br(stage):
        def f(cv, ctx):
            g = ctx["ground"]
            y0 = g - 2
            x0 = 19
            d = {}
            if stage >= 1:
                run = min(stage, 3) * 2
                for x in range(x0, x0 + run):
                    d[(x, y0)] = "x"
            if stage >= 4:
                up = min(stage - 3, 3)
                for k in range(up):
                    d[(x0 + 6 + k, y0 - 1 - k)] = "x"
                for x in range(x0 + 6, x0 + 6 + up):
                    d[(x, y0)] = "x"
            cv.add(d, outline="outer")
            if 1 <= stage <= 3:
                cv.add(node_px(x0 + stage * 2 - 1, y0 - 1))
            if stage >= 4:
                up = min(stage - 3, 3)
                cv.add(node_px(x0 + 5 + up, y0 - up - 1))
                cv.add(node_px(x0 + 6 + up, y0 - 1))
                cv.add(node_px(x0 - 2, y0 - 1))
            if stage == 0:
                cv.add(node_px(x0 - 2, y0 - 1))
        return f

    point = dict(fa=(4, 3), fe=(3, 1), eyes="open")
    fr = [dict(point, post=[br(-1)]), dict(point, y=1, post=[br(0)], eyes="happy")]
    for st in (1, 2, 3, 4, 6):
        fr.append(dict(point, post=[br(st)], eyes="happy" if st >= 5 else "open"))
    fr.append(dict(post=[br(7)], fa=(3, -A - 2), fa_behind=False, eyes="happy"))
    an["branch"] = (10, False, fr)

    def node_fx(cv, i):
        r = 2 if i in (1, 2) else 1
        cv.add(node_px(3 - r, 3 - r, r), outline="outer")
        if i == 2:
            for q in ((3, 0), (0, 3), (6, 3), (3, 6)):
                cv.put(q, "v")
    effects = {"node": (strip_frames(4, 7, 7, node_fx), dict(fps=8, loop=True, anchor=[3, 3]))}
    meta = dict(signature=["wave", "branch"])
    return c, an, effects, meta


# =============================================================================
# Pixel Knight: a small knight with a round-top shield and a short sword
# =============================================================================

SHIELD = [
    ".ggggg.",
    "gbbbbbg",
    "gbbxbbg",
    "gbxxxbg",
    "gbbxbbg",
    ".gbbbg.",
    "..gbg..",
    "...g...",
]


@character
def pixel_knight():
    c = Char(
        id="pixel_knight", name="Pixel Knight", personality="proud",
        head=[
            "rr..........",
            "rrrr.gggg...",
            ".rrrggggggg.",
            "..gggggggggg",
            ".Gggggggggwg",
            ".GggHHHHHHHg",
            ".GggHEHHHEHg",
            ".GgggggggggG",
            ".GGgggGgGgG.",
            "..GGggggGG..",
            "....GGGG....",
        ],
        neck_col=6,
        torso=[
            ".gbbbbg.",
            "gGbbbbbg",
            "Gbbbybbb",
            "Gbbyyybb",
            "Gbbbybbb",
            ".TTTTTT.",
            ".gGgggGg",
        ],
        hip_col=4, hip_row=7,
        arm="g", arm_b="G", hand="G", hand_b="H",
        leg="g", leg_b_col="G", boot="H", boot_b="H",
        eye="y", lid="H", eye_line="Y", face="g",
    )
    an = generic(c)
    A = c.A
    shield = put_grid(SHIELD, "hand_f", -1, -3)

    def blade(dx, dy, n=6):
        def f(cv, ctx):
            x, y = ctx["hand_b"]
            d = {}
            for t in range(n):
                d[(x + 1 + round(dx * t), y + round(dy * t))] = "w" if t > 0 else "T"
            d[(x, y + 1)] = "y"
            d[(x + 2, y + 1)] = "y"
            cv.add(d, outline="outer")
        return f

    for name, spec in an.items():
        if name.startswith("_") or name in ("sleep",):
            continue
        poses = spec[2]
        for p in poses:
            p["post"] = [shield] + list(p.get("post", []))
            p["pre"] = list(p.get("pre", [])) + [blade(0.3, -1)]
    # sleeping: shield leans on the knight, sword set down
    for p in an["sleep"][2]:
        p["post"] = [put_grid(SHIELD, "foot_f", 1, -8)] + list(p.get("post", []))

    up = dict(fa=(4, -3), fe=(3, 0), fa_behind=False, y=1, tx=-1, hy=1)
    an["shield"] = (10, False, [
        dict(post=[shield], pre=[blade(0.3, -1)]),
        dict(fa=(3, 1), post=[shield], pre=[blade(0.3, -1)]),
        dict(up, post=[shield], pre=[blade(-0.3, -1)], eyes="wide"),
        dict(up, shift=(-1, 0), post=[shield], pre=[blade(-0.3, -1)], eyes="wide"),
        dict(up, post=[shield, G("spark", 2, 4)], pre=[blade(-0.3, -1)]),
        dict(up, post=[shield], pre=[blade(-0.3, -1)]),
    ])

    fr = []
    for i in range(6):
        a = 2 * math.pi * i / 6
        sf, cf = math.sin(a), math.cos(a)
        fr.append(dict(
            y=-1 if abs(sf) < 0.6 else 0, tx=2, hx=1,
            ff=(round(4 * sf), round(3 * max(0, cf))), bf=(-2 - round(4 * sf), round(3 * max(0, -cf))),
            fa=(5, 0), fe=(3, 1), fa_behind=False, ba=(-4, -2), be=(-3, 1), eyes="wide",
            post=[shield] + ([dust_puffs("foot_b", (-3,))] if i % 3 == 0 else []),
            pre=[blade(-0.5, -1, 6)],
        ))
    an["charge"] = (12, True, fr)
    meta = dict(signature=["shield", "charge"])
    return c, an, {}, meta


# =============================================================================
# Nightcape: a hooded night watcher in charcoal and indigo, a long cape with a
# violet lining, a gold crescent on the chest and a gold visor slit
# =============================================================================

@character
def nightcape():
    c = Char(
        id="nightcape", name="Nightcape", personality="calm",
        head=[
            "....IIII....",
            "..IIiiiiII..",
            ".Iiiiiiiiii.",
            ".Iiiiiiiiiii",
            ".IiiZZZZZZZi",
            ".IiZZEZZZEZi",
            ".IiiZZZZZZii",
            ".Iiitttttti.",
            ".IIitt@ttti.",
            "..IIitttiI..",
            "....IIii....",
        ],
        neck_col=6,
        torso=[
            "IizzzziI",
            "Izzyyzzz",
            "Izyzzzzz",
            "Izzyyzzz",
            "zzzzzzzz",
            ".YYyYYY.",
            ".zzzzzzZ",
        ],
        hip_col=4, hip_row=7,
        arm="z", arm_b="Z", hand="H", hand_b="H",
        leg="z", leg_b_col="Z", boot="H", boot_b="H",
        eye="y", lid="Z", eye_line="y", face="t", mouth="s",
    )
    R, A = c.R, c.A

    def cape(back, lift, wide=0):
        """The cape behind the body: from the shoulders to a hem `back` px
        behind the hips, `lift` px above the ground (negative: raised)."""
        def f(cv, ctx):
            nx, ny = ctx["neck"]
            top_y = ny + 1
            hem_y = ctx["ground"] - 2 - lift
            l0, r0 = nx - 4, nx + 1
            l1, r1 = nx - 6 - back - wide, nx - back + 1
            d = {}
            lo, hi = sorted((top_y, hem_y))
            for y in range(lo, hi + 1):
                t = (y - top_y) / (hem_y - top_y) if hem_y != top_y else 1
                xl = round(l0 + (l1 - l0) * t)
                xr = round(r0 + (r1 - r0) * t)
                for x in range(min(xl, xr), max(xl, xr) + 1):
                    d[(x, y)] = "p" if x == min(xl, xr) else "I"
            # a ragged hem
            for x in range(min(l1, r1), max(l1, r1) + 1, 2):
                d[(x, hem_y + (1 if hem_y >= top_y else -1))] = "I"
            cv.add(d)
        return f

    an = generic(c)
    flows = {"idle": (1, 0), "walk": (2, 0), "run": (5, 2), "sit": (2, -1), "sleep": (2, -1),
             "jump": (4, 3), "fall": (3, 6), "dragged": (0, 2), "land": (3, 0), "happy": (2, 0),
             "sad": (1, 0), "alert": (2, 0)}
    for name, (back, lift) in flows.items():
        for i, p in enumerate(an[name][2]):
            wave = (i % 2) if name in ("walk", "run", "fall", "dragged") else 0
            p["pre"] = [cape(back + wave, lift)] + list(p.get("pre", []))

    # grapple: aim up and ahead, the hook flies off the top of the frame
    def line(frac):
        def f(cv, ctx):
            hx, hy = ctx["hand_f"]
            tx, ty = c.size - 3, 0
            ex, ey = round(hx + (tx - hx) * frac), round(hy + (ty - hy) * frac)
            cv.add(thick([(hx + 1, hy), (ex, ey)], 1, "H"), outline=False)
            cv.add(grid(["y.y", ".y."], ex - 1, ey - 1), outline="outer")
        return f

    aim = dict(fa=(R(3), -A - 1), fe=(R(2), -R(1)), fa_behind=False, ba=(-R(2), A - 1), eyes="open")
    an["grapple"] = (12, False, [
        dict(pre=[cape(1, 0)]),
        dict(aim, tx=-1, pre=[cape(2, 0)]),
        dict(aim, tx=-1, pre=[cape(2, 0)], post=[line(0.3)]),
        dict(aim, tx=-1, pre=[cape(3, 0)], post=[line(0.65)]),
        dict(aim, tx=-1, pre=[cape(3, 0)], post=[line(1.0)]),
        dict(aim, y=1, pre=[cape(3, 0)], post=[line(1.0)]),
    ])
    # zip: reeled up the line, the hand where the engine draws the line from
    an["zip"] = (12, True, [hang_from_hand(c, i, 4, 19, 3, cape=cape, eyes="open") for i in range(4)])

    # perch: crouched on a corner, cape wrapped round, the visor glinting now and then
    def wrap(cv, ctx):
        hx, hy = ctx["hip"]
        nx, ny = ctx["neck"]
        d = {}
        for y in range(ny + 2, ctx["ground"] + 1):
            k = y - ny - 2
            for x in range(hx - 5 - k // 3, hx + 2 + k // 4):
                d[(x, y)] = "I"
            d[(hx + 2 + k // 4, y)] = "p"
        cv.add(d, outline="outer")

    crouch = dict(y=R(4), ff=(R(3), 0), fk=(R(3), -R(3)), bf=(-R(2), 0), bk=(R(1), -R(3)),
                  fa=(R(3), A - R(2)), ba=(R(2), A - R(2)), hy=1, tx=R(1), hx=R(1))
    fr = []
    for i in range(6):
        fr.append(dict(crouch, ub=1 if i in (2, 3) else 0, eyes="glow" if i == 4 else "open",
                       pre=[cape(2, -1)], post=[wrap]))
    an["perch"] = (6, True, fr)

    # glide: arms out holding the cape open like wings, legs trailing
    def wings(sway):
        def f(cv, ctx):
            fx_, fy_ = ctx["hand_f"]
            bx_, by_ = ctx["hand_b"]
            nx, ny = ctx["neck"]
            d = {}
            for x in range(min(bx_, fx_) - 1, max(bx_, fx_) + 2):
                # the top edge runs between the hands, through the shoulders
                t = (x - bx_) / max(1, fx_ - bx_)
                top = round(by_ + (fy_ - by_) * t) - 1
                bottom = ny + 7 + round(2 * math.sin(x * 0.9 + sway)) - abs(x - nx) // 3
                for y in range(top, max(top, bottom) + 1):
                    d[(x, y)] = "p" if y == top else "I"
            cv.add(d)
        return f

    fr = []
    for i in range(4):
        fr.append(dict(y_all=-R(3), tx=R(2), hx=R(2), fa=(R(6), -R(2) + (i % 2)), ba=(-R(5), -R(2) - (i % 2)),
                       ff=(-R(2), R(2)), bf=(-R(4), R(3)), fk=(-R(1), R(1)), fa_behind=False,
                       eyes="open", pre=[wings(i * 1.6)]))
    an["glide"] = (8, True, fr)

    an["tuck"] = tuck(c, cape=cape)
    an["hero_land"] = hero_land(c, cape=cape)

    meta = dict(signature=["grapple", "perch"],
                moves={"grapple": {"rope": "#3d4350"}, "glide": {"land": "hero_land"}},
                carry={"style": "struggle", "flip": True, "hard_land": "hero_land"})
    return c, an, {}, meta


# =============================================================================
# writer + previews
# =============================================================================

ORDER = ["idle", "walk", "run", "sit", "sleep", "jump", "fall", "dragged", "land",
         "happy", "sad", "alert"]


def strip(frames):
    w, h = frames[0].size
    im = Image.new("RGBA", (w * len(frames), h), (0, 0, 0, 0))
    for i, f in enumerate(frames):
        im.paste(f, (i * w, 0))
    return im


def build(fn):
    c, an, effects, meta = fn()
    an = {k: v for k, v in an.items() if not k.startswith("_")}
    imgs = {}
    for name, (fps, loop, poses) in an.items():
        frames = []
        for p in poses:
            if callable(p):
                frames.append(p())
            else:
                frames.append(render(c, p).image())
        imgs[name] = (fps, loop, frames)
    return c, imgs, effects, meta


def write_pet(c, imgs, effects, meta, assets):
    d = os.path.join(assets, c.id)
    os.makedirs(d, exist_ok=True)
    for f in os.listdir(d):
        if f.endswith(".png") or f == "pet.json":
            os.remove(os.path.join(d, f))
    anims = {}
    names = ORDER + [k for k in imgs if k not in ORDER]
    for name in names:
        fps, loop, frames = imgs[name]
        strip(frames).save(os.path.join(d, name + ".png"))
        a = {"file": name + ".png", "frames": len(frames), "fps": fps, "loop": loop}
        if name in meta.get("anchors", {}):
            a["anchor"] = meta["anchors"][name]
        anims[name] = a
    fx = {}
    for name, (frames, info) in effects.items():
        fname = "fx_" + name + ".png"
        strip(frames).save(os.path.join(d, fname))
        e = {"file": fname, "frames": len(frames), "size": list(frames[0].size)}
        e.update(info)
        fx[name] = e
    pet = {
        "id": c.id, "name": c.name, "kind": c.kind, "personality": c.personality,
        "size": [c.size, c.size], "anchor": [c.hip[0], c.ground], "facing": c.facing,
        "animations": anims, "signature": meta["signature"], "effects": fx,
    }
    meta["carry"] = carry_for(c.id, meta.get("carry"))
    for k in ("moves", "carry", "reactions"):
        if meta.get(k):
            pet[k] = meta[k]
    with open(os.path.join(d, "pet.json"), "w", encoding="utf-8") as f:
        json.dump(pet, f, indent=2)
        f.write("\n")
    return pet


BG = (44, 47, 58, 255)
BG2 = (52, 56, 68, 255)


def checker(w, h, cell=8):
    im = Image.new("RGBA", (w, h), BG)
    dr = ImageDraw.Draw(im)
    for y in range(0, h, cell):
        for x in range(0, w, cell):
            if (x // cell + y // cell) % 2:
                dr.rectangle([x, y, x + cell - 1, y + cell - 1], fill=BG2)
    return im


def preview(c, imgs, effects, meta, out, scale=4):
    rows = [(n, imgs[n][2]) for n in ORDER + [k for k in imgs if k not in ORDER]]
    rows += [("fx:" + n, fr) for n, (fr, _) in effects.items()]
    fw = c.size * scale
    width = 110 + max(len(f) * max(fr.size[0] for fr in f) * scale + 8 * len(f) for _, f in rows)
    heights = [max(fr.size[1] for fr in f) * scale + 10 for _, f in rows]
    sheet = Image.new("RGBA", (width, sum(heights) + 10), (30, 32, 40, 255))
    dr = ImageDraw.Draw(sheet)
    y = 5
    for (name, frames), hgt in zip(rows, heights):
        dr.text((6, y + 4), name, fill=(220, 220, 230, 255))
        x = 110
        for f in frames:
            w, h = f.size[0] * scale, f.size[1] * scale
            bg = checker(w, h)
            big = f.resize((w, h), Image.NEAREST)
            bg.alpha_composite(big)
            sheet.paste(bg, (x, y))
            if not name.startswith("fx:"):
                gy = y + c.ground * scale + scale
                dr.line([x, gy, x + w - 1, gy], fill=(90, 200, 120, 255))
            x += w + 8
        y += hgt
    sheet.save(os.path.join(out, c.id + "_sheet.png"))

    seq = ["idle", "idle", "walk", "walk", "run"] + meta["signature"]
    seq += [s for s in ("jump", "fall", "land", "happy", "sad", "alert") if s not in seq]
    gframes, durs = [], []
    for name in seq:
        if name not in imgs:
            continue
        fps, loop, frames = imgs[name]
        reps = 2 if loop and len(frames) <= 6 else 1
        for _ in range(reps):
            for f in frames:
                bg = Image.new("RGBA", (fw, fw + 14), BG)
                bg.alpha_composite(f.resize((fw, fw), Image.NEAREST), (0, 0))
                ImageDraw.Draw(bg).text((4, fw + 1), name, fill=(220, 220, 230, 255))
                gframes.append(bg.convert("RGB"))
                durs.append(int(1000 / fps))
    gframes[0].save(os.path.join(out, c.id + ".gif"), save_all=True,
                    append_images=gframes[1:], duration=durs, loop=0, disposal=2)


def main():
    assets = sys.argv[1] if len(sys.argv) > 1 else DEFAULT_ASSETS
    out = sys.argv[2] if len(sys.argv) > 2 else None
    only = sys.argv[3].split(",") if len(sys.argv) > 3 else None
    for fn in CHARS:
        if only and fn.__name__ not in only:
            continue
        c, imgs, effects, meta = build(fn)
        write_pet(c, imgs, effects, meta, assets)
        if out:
            os.makedirs(out, exist_ok=True)
            preview(c, imgs, effects, meta, out)
        print(c.id, len(imgs), "animations,", len(effects), "effects")


if __name__ == "__main__":
    main()
