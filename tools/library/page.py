"""Writes docs/library-review.html: every item of the built-in library on one
page, by shelf and style, with a box for notes on each (engine plan G3.44).

    python tools/library/page.py [<models.json>]

With the Poly Haven list (see polyhaven.py) the page shows that site's own
pictures of its models, loaded from there when they scroll into view.
"""
import base64
import html
import io
import json
import sys
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).parents[2]
LIBRARY = ROOT / "crates/bhippi-game/library"
OUT = ROOT / "docs/library-review.html"


def inline(path):
    out = io.BytesIO()
    Image.open(path).convert("RGB").save(out, "WEBP", quality=88)
    return "data:image/webp;base64," + base64.b64encode(out.getvalue()).decode()


def main():
    site = json.loads(Path(sys.argv[1]).read_text(encoding="utf8")) if len(sys.argv) > 1 else {}
    items = []
    for name in ("pack", "cc0", "surfaces", "people", "humans", "polyhaven"):
        pack = json.loads((LIBRARY / f"{name}.json").read_text(encoding="utf8"))
        for i in pack["items"]:
            online = i.get("online")
            if online:
                picture = site.get(online, {}).get("thumbnail_url", "")
            else:
                picture = inline(LIBRARY / i["thumbnail"])
            items.append({
                "id": i["id"], "n": i["name"], "c": i["category"], "s": i["style"],
                "k": i["kind"], "t": i.get("triangles"), "z": i.get("size_m"),
                "g": i.get("tags", []), "o": bool(online), "p": picture,
                "w": "Poly Haven" if online else pack["name"],
            })
    data = json.dumps(items, ensure_ascii=False).replace("</", "<\\/")
    page = (Path(__file__).parent / "page.html").read_text(encoding="utf8")
    OUT.write_text(page.replace("/*ITEMS*/[]", data), encoding="utf8", newline="\n")
    print(html.escape(str(OUT.relative_to(ROOT))), len(items), "items,", OUT.stat().st_size // 1024, "KB")


main()
