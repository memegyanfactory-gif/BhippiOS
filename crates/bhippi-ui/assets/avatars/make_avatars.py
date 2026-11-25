"""Generates Bhippi's 50 project avatars (original artwork) as SVG files.

Five families of ten: planets, critters, bauhaus shapes, gems and glyph
badges. Every tile is a 64x64 rounded square with bold, simple forms so it
reads at 20 px and stays crisp at 48 px.
"""
import math
import os
import sys

OUT = sys.argv[1]
os.makedirs(OUT, exist_ok=True)

PAIRS = [
    ("#6D5DFC", "#B86BFF"),  # violet
    ("#FF6B6B", "#FFB36B"),  # coral
    ("#00C2A8", "#5BE7C4"),  # teal
    ("#3A8DFF", "#7FD8FF"),  # sky
    ("#FF4D8D", "#FF9A76"),  # pink
    ("#F5A400", "#FFD76B"),  # amber
    ("#1FBF5B", "#B4EC51"),  # lime
    ("#0EA5E9", "#6366F1"),  # cyan to indigo
    ("#F43F5E", "#A855F7"),  # rose to purple
    ("#14B8A6", "#3B82F6"),  # teal to blue
]
DARK = [("#1B1F2E", "#2C3350"), ("#1E1B2E", "#3A2D52"), ("#16252B", "#22404A"),
        ("#2A1C22", "#47283A"), ("#1C2419", "#2E4128")]
INK = "#121521"


def tile(i, body, bg, defs=""):
    a, b = bg
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width="64" height="64">
<defs>
<linearGradient id="bg" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="{a}"/><stop offset="1" stop-color="{b}"/></linearGradient>
<clipPath id="tile"><rect width="64" height="64" rx="15"/></clipPath>
{defs}
</defs>
<g clip-path="url(#tile)">
<rect width="64" height="64" fill="url(#bg)"/>
{body}
<rect width="64" height="64" rx="15" fill="none" stroke="#ffffff" stroke-opacity="0.10" stroke-width="2"/>
</g>
</svg>
'''


def grad(id_, a, b, x2=1, y2=1):
    return (f'<linearGradient id="{id_}" x1="0" y1="0" x2="{x2}" y2="{y2}">'
            f'<stop offset="0" stop-color="{a}"/><stop offset="1" stop-color="{b}"/></linearGradient>')


def radial(id_, a, b, cx=0.35, cy=0.3):
    return (f'<radialGradient id="{id_}" cx="{cx}" cy="{cy}" r="0.8">'
            f'<stop offset="0" stop-color="{a}"/><stop offset="1" stop-color="{b}"/></radialGradient>')


def planets():
    out = []
    for n in range(10):
        a, b = PAIRS[n]
        bg = DARK[n % len(DARK)]
        angle = [-24, -18, -30, 20, -12, 28, -35, 15, -22, 32][n]
        stars = "".join(
            f'<circle cx="{x}" cy="{y}" r="{r}" fill="#ffffff" fill-opacity="{o}"/>'
            for x, y, r, o in [(10 + 7 * n % 13, 11, 1.2, .8), (52, 12 + n % 5, 1, .6),
                               (8, 50 - n % 7, 1, .5), (55, 52, 1.4, .7), (30 + n, 7, .9, .5)]
        )
        defs = radial("pl", b, a) + grad("ring", "#ffffff", b, 1, 0)
        ring_back = (f'<ellipse cx="32" cy="33" rx="27" ry="7.5" fill="none" stroke="url(#ring)" '
                     f'stroke-width="3.5" stroke-opacity="0.55" transform="rotate({angle} 32 33)"/>')
        planet = '<circle cx="32" cy="33" r="15" fill="url(#pl)"/>'
        # Bands on some planets.
        bands = ""
        if n % 3 == 1:
            bands = (f'<path d="M18 30 Q32 26 46 30" stroke="{a}" stroke-width="3" fill="none" '
                     f'stroke-opacity="0.7"/><path d="M18.5 37 Q32 33 45.5 37" stroke="{b}" '
                     f'stroke-width="2.5" fill="none" stroke-opacity="0.6"/>')
        # The front half of the ring passes over the planet.
        front = (f'<path d="M5 33 A27 7.5 0 0 0 59 33" fill="none" stroke="url(#ring)" '
                 f'stroke-width="3.5" stroke-linecap="round" transform="rotate({angle} 32 33)"/>')
        moon = ""
        if n % 2 == 0:
            mx, my = [(51, 17), (13, 18), (50, 49), (14, 48), (52, 22)][n // 2]
            moon = f'<circle cx="{mx}" cy="{my}" r="3.6" fill="#ffffff" fill-opacity="0.92"/>'
        shine = '<ellipse cx="26" cy="26" rx="5" ry="3" fill="#ffffff" fill-opacity="0.35" transform="rotate(-35 26 26)"/>'
        if n % 3 == 2:
            # A cratered moon-planet without rings, with an orbit line.
            craters = "".join(
                f'<circle cx="{x}" cy="{y}" r="{r}" fill="{a}" fill-opacity="0.55"/>'
                for x, y, r in [(26, 38, 4), (38, 28, 3), (36, 41, 2.4), (27, 27, 2)])
            orbit = (f'<circle cx="32" cy="33" r="24" fill="none" stroke="#ffffff" stroke-opacity="0.22" '
                     f'stroke-width="1.6" stroke-dasharray="3 4"/>')
            sat = f'<circle cx="{[52, 12, 49][n // 3]}" cy="{[24, 40, 49][n // 3]}" r="3.2" fill="{b}"/>'
            body = stars + orbit + '<circle cx="32" cy="33" r="16" fill="url(#pl)"/>' + craters + shine + sat
        else:
            body = stars + ring_back + planet + bands + shine + front + moon
        out.append(tile(len(out), body, bg, defs))
    return out


def critters():
    out = []
    shapes = [
        "M32 10 C46 10 54 20 54 34 C54 47 44 55 32 55 C20 55 10 47 10 34 C10 20 18 10 32 10Z",
        "M14 22 Q14 12 24 12 L40 12 Q50 12 50 22 L52 46 Q52 54 44 54 L20 54 Q12 54 12 46Z",
        "M32 8 L54 50 Q56 55 50 55 L14 55 Q8 55 10 50Z",
        "M32 12 C44 12 52 22 52 34 L52 54 L46 49 L40 54 L34 49 L28 54 L22 49 L16 54 L12 50 L12 34 C12 22 20 12 32 12Z",
        "M32 10 L52 22 L52 44 L32 56 L12 44 L12 22Z",
    ]
    for n in range(10):
        a, b = PAIRS[(n * 3 + 2) % 10]
        bg = ("#F4F1EA", "#E6E1F5") if n % 2 == 0 else DARK[(n + 2) % len(DARK)]
        defs = grad("body", b, a, 0.3, 1)
        shape = shapes[n % len(shapes)]
        body = f'<path d="{shape}" fill="url(#body)"/>'
        ey = 31 if n % 5 != 2 else 38
        spread = 8 if n % 4 else 6
        eyes = ""
        if n % 3 == 2:
            # One big eye.
            eyes = (f'<circle cx="32" cy="{ey}" r="8" fill="#ffffff"/>'
                    f'<circle cx="{33 + (n % 2)}" cy="{ey + 1}" r="4" fill="{INK}"/>'
                    f'<circle cx="{34.5 + (n % 2)}" cy="{ey - 0.5}" r="1.4" fill="#ffffff"/>')
        else:
            for dx in (-spread, spread):
                eyes += (f'<circle cx="{32 + dx}" cy="{ey}" r="5" fill="#ffffff"/>'
                         f'<circle cx="{32 + dx + 1}" cy="{ey + 1}" r="2.6" fill="{INK}"/>')
        mouth_y = ey + 10
        mouth = (f'<path d="M26 {mouth_y} Q32 {mouth_y + 5} 38 {mouth_y}" stroke="{INK}" '
                 f'stroke-width="2.6" fill="none" stroke-linecap="round"/>') if n % 4 != 3 else (
                 f'<ellipse cx="32" cy="{mouth_y + 1}" rx="3" ry="2.4" fill="{INK}"/>')
        extra = ""
        if n % 5 == 0:
            extra = (f'<path d="M24 12 L20 4" stroke="{a}" stroke-width="3" stroke-linecap="round"/>'
                     f'<circle cx="20" cy="4" r="3" fill="{b}"/>'
                     f'<path d="M40 12 L44 4" stroke="{a}" stroke-width="3" stroke-linecap="round"/>'
                     f'<circle cx="44" cy="4" r="3" fill="{b}"/>')
        elif n % 5 == 1:
            extra = (f'<path d="M14 24 L8 12 L22 16Z" fill="{a}"/><path d="M50 24 L56 12 L42 16Z" fill="{a}"/>')
        elif n % 5 == 4:
            extra = f'<path d="M26 10 Q32 0 38 10" stroke="{b}" stroke-width="3.5" fill="none" stroke-linecap="round"/>'
        cheeks = (f'<circle cx="{32 - spread - 3}" cy="{ey + 7}" r="2.6" fill="#ff7aa8" fill-opacity="0.55"/>'
                  f'<circle cx="{32 + spread + 3}" cy="{ey + 7}" r="2.6" fill="#ff7aa8" fill-opacity="0.55"/>'
                  ) if n % 3 == 0 else ""
        out.append(tile(0, extra + body + cheeks + eyes + mouth, bg, defs))
    return out


def bauhaus():
    out = []
    for n in range(10):
        a, b = PAIRS[(n * 7 + 1) % 10]
        c, d = PAIRS[(n * 7 + 5) % 10]
        bg = DARK[n % len(DARK)] if n % 2 else ("#FBF6EE", "#EFE6D8")
        defs = grad("ga", a, b) + grad("gb", c, d, 1, 0)
        k = n % 5
        if k == 0:
            body = ('<circle cx="24" cy="26" r="15" fill="url(#ga)"/>'
                    '<rect x="30" y="30" width="24" height="24" rx="4" fill="url(#gb)" fill-opacity="0.92"/>')
        elif k == 1:
            body = ('<path d="M8 56 L32 12 L56 56Z" fill="url(#ga)"/>'
                    '<circle cx="44" cy="22" r="9" fill="url(#gb)"/>')
        elif k == 2:
            body = ('<path d="M8 32 A24 24 0 0 1 56 32Z" fill="url(#ga)"/>'
                    '<path d="M8 38 A24 24 0 0 0 56 38Z" fill="url(#gb)"/>')
        elif k == 3:
            body = "".join(
                f'<path d="M6 {y} Q19 {y - 8} 32 {y} T58 {y}" stroke="url(#{g})" stroke-width="6" fill="none" stroke-linecap="round"/>'
                for y, g in [(20, "ga"), (33, "gb"), (46, "ga")])
        else:
            body = ('<rect x="10" y="10" width="20" height="44" rx="10" fill="url(#ga)"/>'
                    '<rect x="34" y="10" width="20" height="20" rx="10" fill="url(#gb)"/>'
                    '<rect x="34" y="34" width="20" height="20" rx="4" fill="url(#ga)" fill-opacity="0.7"/>')
        if n >= 5:
            # A second take of each layout, turned.
            body = f'<g transform="rotate({[90, 180, 45, 270, 135][k]} 32 32)">{body}</g>'
        out.append(tile(0, body, bg, defs))
    return out


def gems():
    out = []
    for n in range(10):
        a, b = PAIRS[(n * 3) % 10]
        bg = DARK[(n + 1) % len(DARK)]
        defs = grad("g1", b, a, 0.2, 1) + grad("g2", a, "#ffffff", 1, 0)
        sides = [6, 5, 8, 4, 3, 7, 6, 5, 4, 8][n]
        r = 22
        rot = [-90, -90, -67.5, -45, -90, -90, 0, -54, 0, -22.5][n]
        pts = [(32 + r * math.cos(math.radians(rot + i * 360 / sides)),
                33 + r * math.sin(math.radians(rot + i * 360 / sides))) for i in range(sides)]
        poly = " ".join(f"{x:.1f},{y:.1f}" for x, y in pts)
        inner = [(32 + (x - 32) * 0.5, 33 + (y - 33) * 0.5) for x, y in pts]
        facets = ""
        for i in range(sides):
            x1, y1 = pts[i]
            x2, y2 = inner[i]
            facets += f'<line x1="{x1:.1f}" y1="{y1:.1f}" x2="{x2:.1f}" y2="{y2:.1f}" stroke="#ffffff" stroke-opacity="0.35" stroke-width="1.4"/>'
        ipoly = " ".join(f"{x:.1f},{y:.1f}" for x, y in inner)
        top = " ".join(f"{x:.1f},{y:.1f}" for x, y in [pts[0], pts[1 % sides], inner[1 % sides], inner[0]])
        body = (f'<polygon points="{poly}" fill="url(#g1)"/>'
                f'<polygon points="{top}" fill="#ffffff" fill-opacity="0.28"/>'
                f'<polygon points="{ipoly}" fill="url(#g2)" fill-opacity="0.45"/>' + facets +
                f'<polygon points="{poly}" fill="none" stroke="#ffffff" stroke-opacity="0.5" stroke-width="1.6" stroke-linejoin="round"/>')
        spark = (f'<path d="M50 10 L51.6 14.4 L56 16 L51.6 17.6 L50 22 L48.4 17.6 L44 16 L48.4 14.4Z" fill="#ffffff" fill-opacity="0.9"/>'
                 if n % 2 == 0 else
                 '<path d="M13 46 L14.2 49.3 L17.5 50.5 L14.2 51.7 L13 55 L11.8 51.7 L8.5 50.5 L11.8 49.3Z" fill="#ffffff" fill-opacity="0.85"/>')
        out.append(tile(0, body + spark, bg, defs))
    return out


GLYPHS = [
    # bolt
    '<path d="M35 8 L17 36 L30 36 L27 56 L47 26 L34 26Z" fill="#ffffff"/>',
    # leaf
    '<path d="M14 50 C14 26 30 12 52 12 C52 36 38 50 14 50Z" fill="#ffffff"/><path d="M16 48 L42 22" stroke="{a}" stroke-width="3" stroke-linecap="round"/>',
    # flame
    '<path d="M32 8 C40 20 48 26 48 38 C48 48 41 55 32 55 C23 55 16 48 16 38 C16 30 22 26 24 18 C28 24 30 26 32 28 C34 22 34 14 32 8Z" fill="#ffffff"/><path d="M32 34 C36 40 39 42 39 46 C39 50 36 53 32 53 C28 53 25 50 25 46 C25 42 29 40 32 34Z" fill="{a}"/>',
    # mountain and sun
    '<circle cx="44" cy="20" r="7" fill="#ffffff"/><path d="M6 54 L24 26 L34 40 L40 32 L58 54Z" fill="#ffffff"/>',
    # crescent and star
    '<path d="M38 10 A22 22 0 1 0 54 42 A17 17 0 1 1 38 10Z" fill="#ffffff"/><path d="M46 20 L47.4 23.6 L51 25 L47.4 26.4 L46 30 L44.6 26.4 L41 25 L44.6 23.6Z" fill="#ffffff"/>',
    # code brackets
    '<path d="M24 18 L12 32 L24 46" stroke="#ffffff" stroke-width="6" fill="none" stroke-linecap="round" stroke-linejoin="round"/><path d="M40 18 L52 32 L40 46" stroke="#ffffff" stroke-width="6" fill="none" stroke-linecap="round" stroke-linejoin="round"/><path d="M35 14 L29 50" stroke="#ffffff" stroke-opacity="0.7" stroke-width="4.5" stroke-linecap="round"/>',
    # rocket
    '<path d="M32 6 C42 14 44 28 40 42 L24 42 C20 28 22 14 32 6Z" fill="#ffffff"/><circle cx="32" cy="24" r="5" fill="{a}"/><path d="M24 34 L14 46 L24 44Z M40 34 L50 46 L40 44Z" fill="#ffffff" fill-opacity="0.8"/><path d="M27 46 L32 58 L37 46Z" fill="{b}"/>',
    # wave
    '<path d="M6 36 C14 22 22 22 30 34 C38 46 46 46 58 30" stroke="#ffffff" stroke-width="6.5" fill="none" stroke-linecap="round"/><path d="M6 50 C14 40 22 40 30 48 C38 56 46 56 58 44" stroke="#ffffff" stroke-opacity="0.55" stroke-width="5" fill="none" stroke-linecap="round"/>',
    # spark star
    '<path d="M32 6 L37 26 L58 32 L37 38 L32 58 L27 38 L6 32 L27 26Z" fill="#ffffff"/>',
    # branch graph (commits)
    '<path d="M20 12 L20 52 M20 34 C20 26 44 30 44 20" stroke="#ffffff" stroke-width="4.5" fill="none" stroke-linecap="round"/><circle cx="20" cy="12" r="5.5" fill="#ffffff"/><circle cx="20" cy="52" r="5.5" fill="#ffffff"/><circle cx="44" cy="18" r="5.5" fill="{a}" stroke="#ffffff" stroke-width="3.5"/>',
]


def badges():
    out = []
    for n in range(10):
        a, b = PAIRS[(n * 9 + 4) % 10]
        defs = grad("pat", "#ffffff", "#ffffff")
        # Background pattern under the glyph.
        k = n % 4
        if k == 0:
            pattern = "".join(f'<circle cx="{x}" cy="{y}" r="1.6" fill="#ffffff" fill-opacity="0.16"/>'
                              for x in range(6, 64, 9) for y in range(6, 64, 9))
        elif k == 1:
            pattern = "".join(f'<path d="M{x} 0 L{x - 64} 64" stroke="#ffffff" stroke-opacity="0.12" stroke-width="4"/>'
                              for x in range(8, 140, 14))
        elif k == 2:
            pattern = "".join(f'<circle cx="32" cy="32" r="{r}" fill="none" stroke="#ffffff" stroke-opacity="0.12" stroke-width="3"/>'
                              for r in range(8, 50, 9))
        else:
            pattern = "".join(f'<path d="M0 {y} L16 {y - 8} L32 {y} L48 {y - 8} L64 {y}" stroke="#ffffff" stroke-opacity="0.13" stroke-width="3" fill="none"/>'
                              for y in range(10, 74, 12))
        glyph = GLYPHS[n].replace("{a}", a).replace("{b}", b)
        shadow = f'<g transform="translate(0 2)" opacity="0.18">{glyph.replace("#ffffff", INK)}</g>'
        out.append(tile(0, pattern + shadow + glyph, (a, b), defs))
    return out


def main():
    all_tiles = []
    # Interleave the families so neighbouring defaults look different.
    families = [planets(), critters(), bauhaus(), gems(), badges()]
    for i in range(10):
        for fam in families:
            all_tiles.append(fam[i])
    assert len(all_tiles) == 50
    for i, svg in enumerate(all_tiles, start=1):
        with open(os.path.join(OUT, f"{i:02}.svg"), "w", encoding="utf-8", newline="\n") as f:
            f.write(svg)
    print("wrote", len(all_tiles))


main()
