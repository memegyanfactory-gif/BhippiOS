"""Makes crates/bhippi-game/library/polyhaven.json, the catalogue of Poly
Haven's CC0 models the library downloads from when one is added (engine plan
G3.41). Facts only: name, shelf, tags, size, triangles; no pictures or files.

    python tools/library/polyhaven.py <models.json>

<models.json> is https://api.polyhaven.com/assets?t=models, saved.
"""
import json
import re
import sys
from pathlib import Path

OUT = Path(__file__).parents[2] / "crates/bhippi-game/library/polyhaven.json"
# Heavier ones are film assets: no game scene can carry them.
MOST_TRIANGLES = 250_000
SHELVES = {
    "Apparel & Personal Items": "apparel",
    "Containers & Storage": "containers",
    "Decor & Art": "decor",
    "Electronics & Appliances": "electronics",
    "Food & Kitchen": "food",
    "Industrial & Infrastructure": "industrial",
    "Office & Stationery": "office",
    "Tools & Equipment": "tools",
    "Vehicles & Transport": "vehicles",
}


def slug(text):
    return re.sub(r"[^a-z0-9]+", "-", text.lower()).strip("-")


def main():
    assets = json.loads(Path(sys.argv[1]).read_text(encoding="utf8"))
    items, ids = [], set()
    for key, a in sorted(assets.items()):
        if a["polycount"] > MOST_TRIANGLES or a.get("vault"):
            continue
        path = a["category"].split("/")
        shelf = "/".join([SHELVES.get(path[0], slug(path[0])), *map(slug, path[1:])]).replace("storage-furniture", "storage")
        item_id = slug(key)
        assert item_id not in ids, item_id
        ids.add(item_id)
        facts = [t for v in a.get("attributes", {}).values() if isinstance(v, list) for t in v]
        tags = list(dict.fromkeys(t.lower() for t in [*a["tags"], *facts]))[:12]
        # Millimetres, Z up: across, deep, up.
        x, y, z = (round(v / 1000, 3) for v in a["dimensions"])
        items.append({
            "id": item_id, "name": a["name"], "kind": "model", "category": shelf,
            "style": "realistic", "tags": tags, "online": key,
            "triangles": a["polycount"], "size_m": [x, z, y],
            "source": f"https://polyhaven.com/a/{key}",
        })
    head = {
        "format": "bhippi-pack", "version": 1, "name": "Poly Haven",
        "licence": "CC0 1.0 https://creativecommons.org/publicdomain/zero/1.0/",
        "source": "Poly Haven https://polyhaven.com",
    }
    lines = ",\n".join(json.dumps(i, ensure_ascii=False) for i in items)
    text = json.dumps(head, indent=2)[:-2] + ',\n  "items": [\n' + lines + "\n]}\n"
    json.loads(text)
    OUT.write_text(text, encoding="utf8", newline="\n")
    print(len(items), "of", len(assets), "models,", len(text), "bytes")


main()
