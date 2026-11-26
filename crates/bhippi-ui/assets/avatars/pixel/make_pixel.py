"""Draws Bhippi's 50 pixel-art project icons (original artwork) as SVG files.

Each icon is a 16 x 16 pixel grid written out below as text: one character
per pixel, '.' transparent. Rows of 8 characters are mirrored into 16 (the
symmetric icons); a few are worked out from a formula (gear, planet,
globe, chart). A dark outline is added round every filled shape, then the
grid is written as crisp SVG rectangles (one per horizontal run of a
colour), so the icons stay sharp at 16, 32 and 48 px.

    python make_pixel.py <out-dir> [contact-sheet.png]
"""
import math
import os
import sys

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
}

ICONS = []


def icon(name, rows, quiet=""):
    """Adds an icon; `quiet` colours get no outline (steam)."""
    grid = [r if len(r) == 16 else r + r[::-1] for r in rows]
    grid += ["." * 16] * (16 - len(grid))
    assert len(grid) == 16, name
    for i, r in enumerate(grid):
        assert len(r) == 16, f"{name} row {i}: {len(r)} {r!r}"
        for ch in r:
            assert ch == "." or ch in PALETTE, f"{name}: {ch!r}"
    ICONS.append((name, outline(grid, quiet)))


def outline(grid, quiet):
    cells = [list(r) for r in grid]
    out = [row[:] for row in cells]
    for y in range(16):
        for x in range(16):
            if cells[y][x] != ".":
                continue
            for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                nx, ny = x + dx, y + dy
                if 0 <= nx < 16 and 0 <= ny < 16:
                    c = cells[ny][nx]
                    if c not in ".k" and c not in quiet:
                        out[y][x] = "k"
                        break
    return ["".join(r) for r in out]


def drawn(fn):
    """A grid from fn(x, y) -> colour, x and y measured from the centre."""
    return ["".join(fn(x + 0.5 - 8, y + 0.5 - 8) for x in range(16)) for y in range(16)]


icon("rocket", [
    "................",
    ".......rr.......",
    "......rrrr......",
    "......wwww......",
    ".....wwwwww.....",
    ".....wwbbww.....",
    ".....wbccbw.....",
    ".....wbbbbw.....",
    ".....wwwwwg.....",
    "....rwwwwwgr....",
    "...rrwwwwwgrr...",
    "...rr.wrrg.rr...",
    "......oyyo......",
    ".......yy.......",
    ".......o........",
])

icon("cat", [
    "........",
    "..o.....",
    "..oo....",
    "..omo...",
    "..ommooo",
    ".ooooooo",
    ".ooooooo",
    ".oonkooo",
    ".oonkooo",
    ".ooooooo",
    ".owwwwkw",
    "..owwwww",
    "...ooooo",
])

icon("robot", [
    ".......r",
    ".......G",
    "...ggggg",
    "...gccgg",
    "...gcbgg",
    "...ggggg",
    "..rgkkkk",
    "..rgkwkw",
    "...gkkkk",
    "...ggggg",
    "......GG",
    "....bbbb",
    "...bbybb",
    "...bbbbb",
    "...bbbbb",
])

icon("ghost", [
    "........",
    ".....www",
    "...wwwww",
    "..wwwwww",
    "..wwkkww",
    "..wwkbww",
    "..wmwwww",
    "..wwwwwk",
    "..gwwwww",
    "..gwwwww",
    "..gwwwww",
    "..gwwwww",
    "..g.ww.w",
])

icon("cactus", [
    ".......mm.......",
    "......nnnn......",
    "......nlnn......",
    "..nn..nlnn......",
    ".nlnn.nlnn..nn..",
    ".nlnn.nlnn.nlnn.",
    ".nnnnnnlnnnnlnn.",
    "..nnnnnlnnnnnn..",
    "......nlnn......",
    "......nlnn......",
    "......nlnn......",
    "....OOOOOOOO....",
    ".....qqqqqq.....",
    ".....qqqqqq.....",
    "......qqqq......",
])

icon("coffee", [
    "................",
    ".....g...g......",
    "......g...g.....",
    ".....g...g......",
    "................",
    "..TTTTTTTTTT....",
    "..wwwwwwwwww....",
    "..wwwrrwrrww.ww.",
    "..wwwrrrrrww..w.",
    "..wwwwrrrwww.ww.",
    "..wwwwwrwwwwww..",
    "..wwwwwwwwww....",
    "...wwwwwwww.....",
    ".GGGGGGGGGGGG...",
    "..GGGGGGGGGG....",
], quiet="g")

icon("lightbulb", [
    "................",
    ".....yyyyyy.....",
    "....yyyyyyyy....",
    "...yywyyyyyyy...",
    "...ywyyyyyyyy...",
    "...yyyyyyyyyy...",
    "...yyyYyyYyyy...",
    "....yyYYYYyy....",
    ".....yyyyyy.....",
    ".....gggggg.....",
    ".....GGGGGG.....",
    ".....gggggg.....",
    ".....GGGGGG.....",
    "......GGGG......",
])


def gear(x, y):
    r = math.hypot(x, y)
    step = math.pi / 3
    a = math.atan2(y, x) + step / 2
    tooth = abs((a % step) - step / 2) < 0.3
    if r < 1.6:
        return "."
    if r < 2.8:
        return "G"
    if r < 4.9:
        return "g"
    if r < 7.0 and tooth:
        return "g"
    return "."


icon("gear", drawn(gear))

icon("book", [
    "................",
    "...BBBBBBBBBB...",
    "...Bbbbbbbbbb...",
    "...Bbbbbbbbbb...",
    "...Bbbyyyyybb...",
    "...Bbbbbbbbbb...",
    "...Bbbyyyybbb...",
    "...Bbbbbbbbbb...",
    "...Bbbbbbbbbb...",
    "...Bbbbbbbbbb...",
    "...Bbbbbbbbbb...",
    "...Bbbbbbbbbb...",
    "...Bwwwwwwwww...",
    "...Bwwwwwwwww...",
    "...BBBBBBBrBB...",
    "..........r.....",
])

icon("palette", [
    "................",
    "................",
    ".....tttttt.....",
    "...tttttttttt...",
    "..ttrrttttbbtt..",
    ".tttrrttttbbttt.",
    ".tttttttttttttt.",
    ".tyyttt..tttnnt.",
    ".tyyttt..tttnnt.",
    ".ttttttttttttt..",
    "..tmmttttttt....",
    "..tmmtttt.......",
    "...ttttt........",
    "....ttt.........",
])

icon("terminal", [
    "................",
    "................",
    ".GGGGGGGGGGGGGG.",
    ".GrGyGnGGGGGGGG.",
    ".dddddddddddddd.",
    ".dldddddddddddd.",
    ".ddlddddddddddd.",
    ".dldddllllddddd.",
    ".dddddddddddddd.",
    ".dddddddddddddd.",
    ".dddddddddddddd.",
    ".dddddddddddddd.",
    ".dddddddddddddd.",
])

icon("bug", [
    "........",
    "....k...",
    ".....k..",
    "......kk",
    ".....kwk",
    "...rrrrk",
    "..rrkrrk",
    "krrkkrrk",
    ".rrrrrrk",
    ".rkrrrrk",
    "krkkrrrk",
    "..rrrkrk",
    "...rrrrk",
    ".....rrk",
])


def planet(x, y):
    v = y + 0.4 * x
    body = x * x + y * y < 5.1 ** 2
    if abs(v) < 0.85 and (body or 5.0 < abs(x) < 7.8):
        return "c" if not body or y > -0.3 else "o"
    if body:
        if x < -1.2 and y < -1.8:
            return "y"
        return "o" if y < 0.5 else "O"
    return "."


icon("planet", drawn(planet))

icon("bolt", [
    "................",
    ".........yyyy...",
    "........yyyy....",
    ".......yyyy.....",
    "......yyyy......",
    ".....yyyyyyyy...",
    "....yyyyyyyY....",
    "........yyY.....",
    ".......yyY......",
    "......yyY.......",
    ".....yyY........",
    "....yY..........",
    "...Y............",
])

LAND = [
    "................",
    "................",
    "......nn........",
    "....nnnnn..nn...",
    "...nnnnn...nnn..",
    "..nnnnnn....nn..",
    "..nnnnn.........",
    "...nnn.....nn...",
    "....nn....nnnn..",
    ".....n...nnnnn..",
    "......n..nnnn...",
    "..........nn....",
    "...........n....",
]


def globe(x, y):
    if x * x + y * y >= 6.4 ** 2:
        return "."
    col, row = int(x + 8), int(y + 8)
    if row < len(LAND) and LAND[row][col] == "n":
        return "n"
    return "c" if x + y < -6 else "b"


icon("globe", drawn(globe))


def chart(x, y):
    col, row = int(x + 8), int(y + 8)
    if not (1 <= col <= 14 and 1 <= row <= 14):
        return "."
    if (col in (1, 14)) and (row in (1, 14)):
        return "."
    if row == 13 and 2 <= col <= 13:
        return "G"
    for left, top, colour in ((2, 10, "b"), (5, 8, "e"), (8, 5, "o"), (11, 3, "r")):
        if left <= col <= left + 1 and top <= row <= 12:
            return colour
    return "w"


icon("chart", drawn(chart))

icon("trophy", [
    "........",
    "..yyyyyy",
    "yyyyyyyy",
    "y.yywyyy",
    "y.yyyyyy",
    ".yyyyyyy",
    "..yyyyyy",
    "...yyyyy",
    "....yyyY",
    "......yY",
    ".......Y",
    "......yy",
    ".....TTT",
    "....TTTT",
    "....TTTT",
])

icon("gem", [
    "................",
    "................",
    "....mmmmmmmm....",
    "...mwwmmmmpmm...",
    "..mwwmmmmmmpmm..",
    ".pppppppppppppp.",
    "..mmmmmmmmmppp..",
    "...mmmmmmmmpp...",
    "....mmmmmmpp....",
    ".....mmmmpp.....",
    "......mmpp......",
    ".......mp.......",
])

icon("frog", [
    "........",
    "........",
    "..lll...",
    ".lwwwl..",
    ".lwkwl..",
    ".lllllll",
    "llllllll",
    "lmllllll",
    "llkkkkkk",
    "llllllll",
    ".lllllll",
    ".nllllll",
    "..nnnnnn",
    ".nnn.nnn",
    "nnn.....",
])

icon("fox", [
    "........",
    ".o......",
    ".oo.....",
    ".oTo....",
    ".oTTo...",
    ".ooooooo",
    "oooooooo",
    "ookooooo",
    "oooooooo",
    "wwoooooo",
    ".wwwoooo",
    "..wwwwww",
    "...wwwww",
    "....wwwk",
    "......ww",
])

icon("burger", [
    "........",
    "........",
    "........",
    "....uuuu",
    "..uuuuuu",
    ".uuwuuwu",
    "uuuuuuuu",
    "lnlnlnln",
    "yyyyyyyy",
    "TTTTTTTT",
    "TTTTTTTT",
    "rrrrrrrr",
    "uuuuuuuu",
    ".uuuuuuu",
])

icon("whale", [
    "................",
    "............c.c.",
    ".............c..",
    "................",
    ".....bbbbb......",
    "...bbbbbbbbb...b",
    "..bbbbbbbbbbb.bb",
    ".bbwkbbbbbbbbbb.",
    ".bbkkbbbbbbbbbb.",
    "bbbbbbbbbbbbbb..",
    "cccccccbbbbbbb..",
    ".ccccccccbbbb...",
    "..cccccccccb....",
    "....ccccc.......",
])

icon("owl", [
    "........",
    ".t......",
    ".tt.....",
    ".ttttttt",
    "ttkkkktt",
    "tkwwwwkT",
    "tkwykwky",
    "tkwwwwky",
    "ttkkkktt",
    "ttTtTtTt",
    "tTtTtTtT",
    ".ttTtTtT",
    "..tttttt",
    "...y..y.",
])

icon("alien", [
    "........",
    "........",
    "....l...",
    ".....p..",
    "...ppppp",
    "..pppppp",
    ".ppppppp",
    ".ppwwkpp",
    ".ppwwkpp",
    ".ppppppp",
    ".ppppkkk",
    "p.pppppp",
    "p..ppp..",
    "...p.p..",
])

icon("flower", [
    "........",
    "......mm",
    ".....mmm",
    "..mm.mmm",
    ".mmmm.yy",
    ".mmmmyyy",
    ".mmmmyyy",
    ".mmmm.yy",
    "..mm.mmm",
    ".....mmm",
    "......mm",
    ".......n",
    "..nnn..n",
    "...nnn.n",
    ".....nnn",
])


# ---- Second set (26-50): animals, robots and pixel characters ----

icon("monkey", [
    "................",
    "........",
    ".....TTT",
    "....TTTT",
    ".tt.TTTT",
    "tttTTttt",
    "tttTtkkt",
    ".ttTtkwt",
    "...Ttttt",
    "...Tttkk",
    "...TTttt",
    "....TTTT",
    ".....TTT",
])

icon("lion", [
    "................",
    "...OOOOO",
    "..OOoOOO",
    ".OOoooOO",
    ".OOyyyyy",
    "OOyyyyyy",
    "OOyykyyy",
    "OOyyyyyy",
    "OOyyyyyt",
    ".OOyyytk",
    ".OOOyytt",
    "..OOOyyy",
    "...OOOOO",
])

icon("tiger", [
    "................",
    "..o.....",
    ".ooo....",
    ".oooookk",
    "..oooooo",
    ".kooooko",
    ".ooookwo",
    ".kooooko",
    ".oowwwww",
    ".kowwwkk",
    "..owwwwm",
    "...owwww",
    "....oooo",
])

icon("panda", [
    "................",
    "..kk....",
    ".kkk....",
    ".kkwwwww",
    "..wwwwww",
    ".wwwwwww",
    ".wwkkkww",
    ".wkkwkww",
    ".wwkkkww",
    ".wwmwwwk",
    "..wwwwwk",
    "...wwwww",
    "....wwww",
])

icon("bear", [
    "................",
    "..TT....",
    ".TtT....",
    ".TTTTTTT",
    "..TTTTTT",
    ".TTTTTTT",
    ".TTTkTTT",
    ".TTTTTTT",
    ".TTTTttt",
    ".TTTttkk",
    "..TTtttt",
    "...TTTTT",
    "....TTTT",
])

icon("rabbit", [
    "...ww...",
    "...wm...",
    "...wm...",
    "...wm...",
    "...ww...",
    "..wwwwww",
    ".wwwwwww",
    ".wwwkwww",
    ".wwwwwww",
    ".wmwwwmm",
    "..wwwwwk",
    "...wwwww",
    "....wwww",
])

icon("penguin", [
    "................",
    ".....ddd",
    "....dddd",
    "...ddddw",
    "...ddkdw",
    "...dddwo",
    "..ddwwwo",
    "..dwwwww",
    ".ddwwwww",
    ".ddwwwww",
    "..dwwwww",
    "...dwwww",
    "...oo...",
])

icon("elephant", [
    "................",
    ".gggg...",
    "ggggggGG",
    "gggggGGG",
    "ggggGGGG",
    "ggggGkGG",
    "gggGGGGG",
    ".ggGGGww",
    "..gGGGGG",
    "...GGG.G",
    "......GG",
    "......GG",
    ".......G",
])

icon("dog", [
    "................",
    "........",
    ".TT.tttt",
    "TTTttttt",
    "TTTttttt",
    "TTTtkttt",
    "TTTttttt",
    ".TTtttww",
    "..ttttwk",
    "...tttwk",
    "...ttwwm",
    "....twwm",
    ".....ttt",
])

icon("pig", [
    "................",
    "..mm....",
    ".mmmm...",
    "..mmmmmm",
    ".mmmmmmm",
    ".mmmkmmm",
    ".mmmmmmm",
    ".mmmmmRR",
    ".mmmmmRk",
    ".mmmmmRR",
    "..mmmmmm",
    "...mmmmm",
    "....mmmm",
])

icon("koala", [
    "................",
    "gg......",
    "gwgg....",
    "gwwggggg",
    "gggggggg",
    ".ggggggg",
    ".gggkggg",
    ".ggggggd",
    ".gggggdd",
    ".gggggdd",
    "..gggggd",
    "...ggggg",
    "....gggg",
])

icon("mech", [
    "................",
    "....GGGG",
    "...Gggggg"[:8],
    "...Ggrrr",
    "...Ggrry",
    "...Ggggg",
    ".GGGGGGG",
    "GggGgbbg",
    "GggGgbcg",
    "GggGgggg",
    ".G.GGgGG",
    "...Gg.Gg",
    "..GGG.GG",
])

icon("droid", [
    "................",
    ".....www",
    "....wwww",
    "...wbbbw",
    "...wbkcw",
    "...wwwww",
    "....wbbb",
    "...wwwww",
    "...wbwww",
    "...wbwbb",
    "...wwwww",
    "....GG.G",
    "...GGG.G",
])

icon("boxbot", [
    "................",
    ".......y",
    ".......G",
    "..rrrrrr",
    "..rwwwww",
    "..rwkkww",
    "..rwkcww",
    "..rwwwww",
    "..rrrrrr",
    ".GGrRRRR",
    ".GGrRyRR",
    "...rRRRR",
    "...GG..G",
])

icon("antenna bot", [
    "..e.....",
    "..ee....",
    "...e....",
    "...eeeee",
    "..eccccc",
    "..ecdddd",
    "..ecdlld",
    "..ecdddd",
    "..eccccc",
    "...eeeee",
    "....GGGG",
    "...eeeee",
    "...e..ee",
])

icon("crab bot", [
    "................",
    "........",
    "rr......",
    "r.r.....",
    "rr...w..",
    ".r...k..",
    ".rrrrrrr",
    "..rRRRRR",
    ".rRRwRRR",
    "r.RRRRRR",
    "..rrrrrr",
    ".r.r..r.",
    "r..r..r.",
])

icon("knight", [
    "................",
    ".......r",
    "......rr",
    "....gggg",
    "...ggggg",
    "...gGGGG",
    "...gkkkk",
    "...gGGGG",
    "...ggggg",
    "..bbbbbb",
    ".bbbyyyy",
    ".bbbbbbb",
    "..bbbbbb",
])

icon("wizard", [
    ".......p",
    "......pp",
    "......py",
    ".....ppp",
    "....pppp",
    "..pppppp",
    "....tttt",
    "....tktt",
    "....wwww",
    "...wwwww",
    "...pwwww",
    "..ppwwww",
    "..pppppp",
])

icon("astronaut", [
    "................",
    ".....www",
    "....wwww",
    "...wwccc",
    "...wcccc",
    "...wccbc",
    "...wwccc",
    "....wwww",
    "...wwwww",
    "..wwwrbw",
    "..wwwwww",
    "...www.w",
    "...GG..G",
])

icon("ninja", [
    "................",
    ".....ddd",
    "....dddd",
    "...ddddd",
    "...ddddd",
    "...dtttt",
    "...dtktt",
    "r..ddddd",
    "rr.ddddd",
    ".rdddddd",
    "..ddrrrr",
    "...ddddd",
    "...dd..d",
])

icon("pirate", [
    "................",
    "....dddd",
    "...ddddd",
    "..dddddw",
    "..dddddd",
    "...ttttt",
    "...tkkkt",
    "...tkkkk",
    "...ttttt",
    "...TTTTT",
    "..rrrrrr",
    "..rwrwrw",
    "..rrrrrr",
])

icon("viking", [
    "................",
    "w.......",
    "w.......",
    "ww..gggg",
    ".wwggggg",
    "...ggggg",
    "...ttttt",
    "...tkttt",
    "..oooooo",
    "..oooooo",
    "..oOoooo",
    "...ooooo",
    "....oooo",
])

icon("dino", [
    "................",
    "........nnnnn...",
    ".......nnnnnnn..",
    ".......nnkwnnn..",
    ".......nnnnnnn..",
    ".......nnnnwww..",
    ".n....nnnnnn....",
    ".n...nnnnnnnn...",
    ".nn.nnnnnnnn....",
    "..nnnnnnnnnn....",
    "...nnnnnnnn.....",
    "....nnn.nnn.....",
    "....nn...nn.....",
])

icon("octopus", [
    "................",
    ".....ppp",
    "....pppp",
    "...ppppp",
    "...ppppp",
    "...pwkpp",
    "...ppppp",
    "...ppppp",
    "..pppppp",
    ".pp.pp.p",
    ".p.pp.pp",
    "p..p..p.",
])

icon("chick", [
    "................",
    "........",
    ".....yyy",
    "....yyyy",
    "...yyyyy",
    "...yykyy",
    "...yyyyo",
    "..yyyyyo",
    "..yyyyyy",
    "...yyyyy",
    "...yyyyy",
    "....yyyy",
    ".....o.o",
])


def svg(grid):
    rects = []
    for y, row in enumerate(grid):
        x = 0
        while x < 16:
            ch = row[x]
            run = 1
            while x + run < 16 and row[x + run] == ch:
                run += 1
            if ch != ".":
                rects.append(
                    f'<rect x="{x}" y="{y}" width="{run}" height="1" fill="{PALETTE[ch]}"/>'
                )
            x += run
    body = "".join(rects)
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16" '
        f'shape-rendering="crispEdges">{body}</svg>\n'
    )


def main():
    out = sys.argv[1]
    os.makedirs(out, exist_ok=True)
    assert len(ICONS) == 50, len(ICONS)
    for ix, (_, grid) in enumerate(ICONS, start=1):
        with open(os.path.join(out, f"{ix:02}.svg"), "w", encoding="utf-8", newline="\n") as f:
            f.write(svg(grid))
    if len(sys.argv) > 2:
        from PIL import Image, ImageDraw

        scale, pad = 4, 8
        cell = 16 * scale + 2 * pad
        rows = (len(ICONS) + 4) // 5
        sheet = Image.new("RGB", (5 * cell * 2, rows * cell), (31, 31, 31))
        draw = ImageDraw.Draw(sheet)
        for half, bg in ((0, (42, 42, 42)), (1, (236, 236, 236))):
            for ix, (_, grid) in enumerate(ICONS):
                ox = half * 5 * cell + (ix % 5) * cell + pad
                oy = (ix // 5) * cell + pad
                draw.rounded_rectangle(
                    (ox - 4, oy - 4, ox + 16 * scale + 4, oy + 16 * scale + 4), 10, fill=bg
                )
                for y, row in enumerate(grid):
                    for x, ch in enumerate(row):
                        if ch != ".":
                            x0, y0 = ox + x * scale, oy + y * scale
                            draw.rectangle(
                                (x0, y0, x0 + scale - 1, y0 + scale - 1), fill=PALETTE[ch]
                            )
        sheet.save(sys.argv[2])


if __name__ == "__main__":
    main()
