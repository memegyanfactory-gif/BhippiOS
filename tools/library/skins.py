"""Makes crates/bhippi-character/data/skins.bin: photographed skin for the character maker.

    python tools/library/skins.py <base.obj> <makehuman_system_assets_cc0.zip>

Source: MakeHuman's system assets (CC0), static.makehumancommunity.org/assets/assetpacks.
Three ages of three kinds of skin, for women and men. Of each: the face with the
ears close up, and the whole body small. The torso is left plain (no nipples,
navel or groin in the data). Layout: "BSKINS1\\0", u32 n, then n times: u8 name
length, name, f32 x 3 mean colour, u32 length + JPEG of the face, u32 + JPEG of the body.
"""
import io, struct, sys, zipfile
from PIL import Image, ImageDraw, ImageFilter, ImageStat

BOX = (0.76, 0.33, 1.0, 0.69)  # the face and ears in the UV map; FACE in lib.rs is the same
points, uvs, quads, group = [], [], [], None
for line in open(sys.argv[1]):
    w = line.split()
    if not w: continue
    if w[0] == "v": points.append([float(v) for v in w[1:4]])
    elif w[0] == "vt": uvs.append([float(v) for v in w[1:3]])
    elif w[0] == "g": group = w[1]
    elif w[0] == "f" and group == "body": quads.append([[int(i) - 1 for i in c.split("/")[:2]] for c in w[1:]])

def torso(q):
    x = max(abs(points[p][0]) for p, _ in q); y = sum(points[p][1] for p, _ in q) / len(q)
    return -2.2 < y < 5.0 and x < 2.0

SIDE = 2048
keep = Image.new("L", (SIDE, SIDE), 0)
draw = ImageDraw.Draw(keep)
for q in quads:
    if not torso(q): draw.polygon([(uvs[t][0] * SIDE, (1 - uvs[t][1]) * SIDE) for _, t in q], fill=255, outline=255)
keep = keep.filter(ImageFilter.MaxFilter(9))
for q in quads:
    if torso(q): ImageDraw.Draw(keep).polygon([(uvs[t][0] * SIDE, (1 - uvs[t][1]) * SIDE) for _, t in q], fill=0, outline=0)
soft = keep.filter(ImageFilter.GaussianBlur(5))
face = tuple(round(v * SIDE) for v in BOX)

pack, out = zipfile.ZipFile(sys.argv[2]), []
for kind in ("caucasian", "asian", "african"):
    for age in ("young", "middleage", "old"):
        for sex in ("female", "male"):
            name = f"{age}_{kind}_{sex}"
            file = next(n for n in pack.namelist() if n.startswith(f"skins/{name}/") and n.endswith(".png"))
            im = Image.open(io.BytesIO(pack.read(file))).convert("RGB").resize((SIDE, SIDE))
            # The cheeks, turned on their side in the map.
            mean = ImageStat.Stat(im.crop((1700, 940, 1880, 1000))).median
            near = ImageStat.Stat(im.crop((1700, 1130, 1880, 1190))).median
            mean = [(a + b) / 2 for a, b in zip(mean, near)]
            im = Image.composite(im, Image.new("RGB", im.size, tuple(map(round, mean))), soft)
            def jpeg(i, q):
                b = io.BytesIO(); i.save(b, "JPEG", quality=q, subsampling=0, optimize=True); return b.getvalue()
            a, b = jpeg(im.crop(face), 90), jpeg(im.resize((1024, 1024), Image.LANCZOS), 82)
            out.append(struct.pack("<B", len(name)) + name.encode() + struct.pack("<3f", *(m / 255 for m in mean))
                       + struct.pack("<I", len(a)) + a + struct.pack("<I", len(b)) + b)
            print(name, [round(m) for m in mean], len(a) // 1024, len(b) // 1024)
            if len(sys.argv) > 3: im.resize((700, 700)).save(f"{sys.argv[3]}/{name}.png")
data = b"BSKINS1\0" + struct.pack("<I", len(out)) + b"".join(out)
open("crates/bhippi-character/data/skins.bin", "wb").write(data)
print(len(data) // 1024, "KB")
