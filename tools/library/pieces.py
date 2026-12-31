"""Lists what the library has beside its vehicles (engine plan G3.48f, G3.50 to
G3.55): buildings, roads and street things, stones, furniture, plants and
materials. For each shelf it writes `library/<shelf>.json`, a pack like
`vehicles.json`, and a small picture of every piece in `library/<shelf>/`, from
what the page has of them (docs/vehicles/data). What the pieces are made from
is packed into the program by the build.

    cargo run -p bhippi-building --example buildings -- --viewer docs/vehicles/data crates/bhippi-building/buildings/*.building.json
    cargo run -p bhippi-plant --example plants -- --viewer docs/vehicles/data crates/bhippi-plant/plants/*.plant.json
    python docs/materials/pack.py
    python docs/materials/thumbs.py     (their pictures)
    python tools/library/pieces.py

A piece that the page does not have yet, or whose settings are not in git, is
left out, and named.
"""
import json
import re
import subprocess
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).parents[2]
LIBRARY = ROOT / "crates/bhippi-game/library"
PAGE = ROOT / "docs/vehicles/data"
BUILDINGS = ROOT / "crates/bhippi-building/buildings"
PLANTS = ROOT / "crates/bhippi-plant/plants"
MATERIALS = ROOT / "crates/bhippi-material/library"
WIDE = 256

SMALL_WORDS = {"a", "an", "and", "as", "at", "by", "for", "from", "in", "is", "it", "its", "of", "off", "on", "one",
               "or", "out", "that", "the", "their", "then", "there", "to", "up", "with", "where", "which", "while"}

# The page's shelves: where they stand in the library, and words that people
# look for what stands there by.
SHELVES = {
    "homes": ("buildings/homes", "building house home"),
    "apartments": ("buildings/apartments", "building flats apartments block house"),
    "shops": ("buildings/shops", "building shop store"),
    "offices": ("buildings/offices", "building office tower skyscraper"),
    "public": ("buildings/public", "building public"),
    "churches": ("buildings/churches", "building church religious"),
    "industry": ("buildings/industry", "building industrial factory warehouse"),
    "farm": ("buildings/farm", "building farm rural"),
    "roads": ("street/roads", "road street"),
    "stones": ("stones/rocks", "stone rock nature"),
    "beds": ("furniture/beds", "furniture bed sleep indoor"),
    "sofas and chairs": ("furniture/sofas-and-chairs", "furniture seat indoor"),
    "tables": ("furniture/tables", "furniture table desk indoor"),
    "storage": ("furniture/storage", "furniture storage indoor"),
    "broadleaf": ("plants/broadleaf", "plant tree broadleaf deciduous nature"),
    "fruit": ("plants/fruit", "plant tree fruit orchard nature"),
    "conifers": ("plants/conifers", "plant tree conifer evergreen nature"),
    "palms": ("plants/palms", "plant tree palm tropical nature"),
    "bushes": ("plants/bushes", "plant bush shrub nature"),
    "hedges": ("plants/hedges", "plant hedge garden nature"),
    "flowers": ("plants/flowers", "plant flower garden nature"),
    "grasses": ("plants/grasses", "plant grass fern reed nature"),
    "climbing": ("plants/climbing", "plant climber ivy vine nature"),
    "cacti": ("plants/cacti", "plant cactus desert succulent nature"),
    "dead wood": ("plants/dead-wood", "plant wood log stump dead nature"),
    "mushrooms": ("plants/mushrooms", "plant mushroom fungus forest nature"),
}
# The page has all street things on one shelf; here the kind tells which.
STREET = [
    (r"lamp|signal|sign", "street/lamps-and-signs", "street city traffic"),
    (r"bench|bin|letterbox|phone|hydrant|dumpster|stand", "street/city", "street city outdoor"),
    (r"fence|gate|bollard|barrier|^wall", "street/fences-and-walls", "fence wall outdoor border"),
    (r"obstacle|cover|ruin|rubble|tyres|pipes", "street/cover", "cover battlefield military outdoor"),
    (r"", "street/goods", "container goods storage outdoor"),
]
STONES = [(r"cliff", "stones/cliffs", "cliff stone rock mountain nature"),
          (r"patch|path|pebbles|scree", "stones/ground", "ground stone gravel nature")]
MATERIAL = {
    "metals": "metal", "paints": "paint coating", "woods": "wood", "stones": "stone rock", "masonry": "wall building",
    "ceramics": "tile ceramic", "ground": "ground terrain nature", "cloth": "cloth fabric textile", "leather": "leather hide",
    "fur": "fur feathers", "skin": "skin creature", "paper": "paper card", "plastics": "plastic rubber",
    "composites": "composite", "glass": "glass transparent", "liquids": "liquid water", "gems": "gem crystal",
    "food": "food wax", "effects": "effect glow",
}


def words(*texts):
    """Those worth looking for, each once."""
    all = (w for t in texts for w in re.findall(r"[a-z][a-z0-9-]*", t.lower()))
    return list(dict.fromkeys(w for w in all if len(w) > 1 and w not in SMALL_WORDS))


def moves(facts):
    """What moves on it, a pair by the name of both."""
    names = (re.sub(r" (left|right|middle)$", "", m["name"]) for m in facts.get("moves", []))
    return list(dict.fromkeys(names))


def shelf(card):
    kind = card["kind"].lower()
    for named, all in [("street", STREET), ("stones", STONES)]:
        if card["category"] == named:
            for test, path, more in all:
                if re.search(test, kind):
                    return path, more
    return SHELVES[card["category"]]


def piece(card, top, ending):
    facts = card["facts"]
    path, more = shelf(card)
    out = {
        "id": card["id"], "name": card["name"], "kind": "model", "category": path, "style": "realistic",
        "tags": words(card["kind"].split(",")[0], more), "files": [card["id"] + ending],
        "thumbnail": f"{top}/{card['id']}.jpg", "triangles": facts["triangles"],
        "size_m": [round(v, 2) for v in facts["size_m"]],
        # Panels end at their edges, leaves and cloth are thin; parts share
        # places in their pictures.
        "open": True, "shared_uvs": True,
    }
    if top != "furniture":
        # Height 0 is the ground; footings, roots and kerbs reach below it.
        out["pivot"] = "any"
    names = {"moves": moves(facts), "views": list(dict.fromkeys(v["n"] for v in facts.get("views", [])))}
    out.update({k: v for k, v in names.items() if v})
    return out


def material(file, card):
    return {
        "id": card["id"], "name": card["name"], "kind": "material", "category": f"materials/{card['kind']}",
        "style": "realistic", "tags": words("material", MATERIAL[card["kind"]], card["family"], card["about"])[:16],
        "files": [f"{card['kind']}/{file.name}"], "thumbnail": f"materials/{card['id']}.jpg",
    }


def in_git(folder):
    """The settings files that git has: others may still be at work on the rest."""
    listed = subprocess.run(["git", "ls-files", "."], cwd=folder, capture_output=True, text=True, check=True)
    return set(listed.stdout.split())


def small(picture, to):
    picture = Image.open(picture).convert("RGB")
    picture = picture.resize((WIDE, round(picture.height * WIDE / picture.width)), Image.LANCZOS)
    picture.save(to, quality=86, optimize=True)


def write(top, name, items, pictures):
    """The pack of a shelf, and its small pictures."""
    folder = LIBRARY / top
    folder.mkdir(exist_ok=True)
    for item in items:
        small(pictures[item["id"]], folder / f"{item['id']}.jpg")
    for old in folder.glob("*.jpg"):
        if old.stem not in pictures:
            old.unlink()
    pack = {"format": "bhippi-pack", "version": 1, "name": name, "licence": "CC0-1.0", "items": []}
    # A line for each: a change shows as one.
    lines = ",\n".join("    " + json.dumps(i, ensure_ascii=False) for i in items)
    text = json.dumps(pack, indent=2).replace('"items": []', f'"items": [\n{lines}\n  ]')
    (LIBRARY / f"{top}.json").write_text(text + "\n", encoding="utf8", newline="\n")
    print(f"{len(items)} in {top}.json")


def main():
    tops = {"buildings": "Buildings", "street": "Roads and street", "stones": "Stones and ground",
            "furniture": "Furniture", "plants": "Trees and bushes"}
    found, missing = {top: [] for top in tops}, []
    for folder, ending in [(BUILDINGS, ".building.json"), (PLANTS, ".plant.json")]:
        known = in_git(folder)
        for settings in sorted(folder.glob("*" + ending)):
            id = settings.name.removesuffix(ending)
            card, picture = PAGE / f"{id}.card.json", PAGE / f"{id}.png"
            if settings.name not in known or not card.is_file() or not picture.is_file():
                missing.append(id)
                continue
            card = json.loads(card.read_text(encoding="utf8"))
            # What carries the materials on the page is no piece.
            if card["category"] == "shapes" or id.startswith("shape-"):
                continue
            item = piece(card, "", ending)
            top = item["category"].split("/")[0]
            found[top].append((card["order"], id, piece(card, top, ending), picture))
    for top, name in tops.items():
        all = sorted(found[top], key=lambda f: f[:2])
        write(top, name, [f[2] for f in all], {f[1]: f[3] for f in all})
    cards, pictures = [], {}
    known = in_git(MATERIALS)
    for file in sorted(MATERIALS.glob("*/*.material.json")):
        card = json.loads(file.read_text(encoding="utf8"))
        card["id"] = file.name.removesuffix(".material.json")
        picture = PAGE / "mat" / f"{card['id']}.jpg"
        if f"{file.parent.name}/{file.name}" not in known or not picture.is_file():
            missing.append(card["id"])
            continue
        cards.append((list(MATERIAL).index(card["kind"]), card["order"], card["id"], material(file, card)))
        pictures[card["id"]] = picture
    write("materials", "Materials", [c[3] for c in sorted(cards, key=lambda c: c[:3])], pictures)
    if missing:
        print("not in git or on the page yet, or without a picture:", ", ".join(missing))


main()
