"""Lists the library's vehicles (engine plan G3.48f): `library/vehicles.json` and
a small picture of each, from what the vehicle page has of them. The settings
files themselves are packed into the program by the build.

    cargo run -p bhippi-vehicle --example vehicles -- --viewer docs/vehicles/data crates/bhippi-vehicle/vehicles/*.vehicle.json
    (the page draws their pictures: docs/vehicles/data/<id>.png)
    python tools/library/vehicles.py

A vehicle that the page does not have yet, or whose settings are not in git, is
left out, and named.
"""
import json
import re
import subprocess
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).parents[2]
LIBRARY = ROOT / "crates/bhippi-game/library"
SETTINGS = ROOT / "crates/bhippi-vehicle/vehicles"
PAGE = ROOT / "docs/vehicles/data"
ENDING = ".vehicle.json"
WIDE = 256

# The shelves in the order of docs/vehicles/FLEET.md, and words that people
# look for what stands there by, beside those of its own kind.
SHELVES = {
    "sports": "car sports racing fast",
    "cars": "car",
    "offroad": "car suv off-road 4x4",
    "trucks": "truck",
    "bikes": "bike two-wheeler",
    "army": "army military",
    "planes": "plane airplane aircraft",
    "jets": "jet fighter plane airplane aircraft military",
    "helicopters": "helicopter aircraft rotor",
    "space": "space spacecraft sci-fi",
    "flying": "flying car hover sci-fi",
    "boats": "boat watercraft",
    "ships": "ship boat",
    "machines": "machine construction work",
}
SMALL_WORDS = {"a", "and", "for", "in", "of", "on", "the", "with"}


def words(card):
    """`vehicle`, those of its kind and the shelf's, each once."""
    own = [w for w in card["kind"].lower().replace(",", " ").split() if w not in SMALL_WORDS]
    return list(dict.fromkeys(["vehicle", *own, *SHELVES[card["category"]].split()]))


def moves(facts):
    """What moves on it, a pair by the name of both."""
    names = (re.sub(r" (left|right|middle)$", "", m["name"]) for m in facts.get("moves", []))
    return list(dict.fromkeys(names))


def item(card):
    facts = card["facts"]
    out = {
        "id": card["id"], "name": card["name"], "kind": "model", "category": f"vehicles/{card['category']}",
        "style": "realistic", "tags": words(card), "files": [card["id"] + ENDING],
        "thumbnail": f"vehicles/{card['id']}.jpg", "triangles": facts["triangles"],
        "size_m": [round(v, 2) for v in facts["size_m"]],
        # Panels end at their gaps; trim and lamps share places in their pictures.
        "open": True, "shared_uvs": True,
    }
    if facts.get("waterline") is not None:
        # Boats float at height 0, they do not stand on it.
        out["pivot"] = "any"
    for key, names in [("moves", moves(facts)), ("views", [v["n"] for v in facts.get("views", [])])]:
        if names:
            out[key] = names
    return out


def in_git():
    """The settings files that git has: others may still be at work on the rest."""
    listed = subprocess.run(["git", "ls-files", "."], cwd=SETTINGS, capture_output=True, text=True, check=True)
    return set(listed.stdout.split())


def main():
    cards, missing, known = [], [], in_git()
    for settings in sorted(SETTINGS.glob("*" + ENDING)):
        id = settings.name.removesuffix(ENDING)
        card, picture = PAGE / f"{id}.card.json", PAGE / f"{id}.png"
        ready = settings.name in known and card.is_file() and picture.is_file()
        card = json.loads(card.read_text(encoding="utf8")) if ready else {}
        if card.get("category") in SHELVES:
            cards.append((list(SHELVES).index(card["category"]), card["order"], id, card))
        else:
            missing.append(id)
    pictures = LIBRARY / "vehicles"
    pictures.mkdir(exist_ok=True)
    items = []
    for _, _, id, card in sorted(cards, key=lambda c: c[:3]):
        picture = Image.open(PAGE / f"{id}.png").convert("RGB")
        picture = picture.resize((WIDE, round(picture.height * WIDE / picture.width)), Image.LANCZOS)
        picture.save(pictures / f"{id}.jpg", quality=86, optimize=True)
        items.append(item(card))
    for old in pictures.glob("*.jpg"):
        if all(i["id"] != old.stem for i in items):
            old.unlink()
    pack = {"format": "bhippi-pack", "version": 1, "name": "Vehicles", "licence": "CC0-1.0", "items": []}
    # A line for each: a change shows as one.
    lines = ",\n".join("    " + json.dumps(i, ensure_ascii=False) for i in items)
    text = json.dumps(pack, indent=2).replace('"items": []', f'"items": [\n{lines}\n  ]')
    (LIBRARY / "vehicles.json").write_text(text + "\n", encoding="utf8", newline="\n")
    print(f"{len(items)} vehicles in the library")
    if missing:
        print("not in git or on the page yet, or without a category or a picture:", ", ".join(missing))


main()
