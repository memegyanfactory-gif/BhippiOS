"""Makes the library's ready people (engine plan G3.42): their settings files,
pictures and `people.json`. Each is a `<id>.character.json` of some lines, from
which library_add makes the model.

    cargo build -p bhippi-character --example look
    python tools/library/people.py
"""
import json
import re
import subprocess
import tempfile
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).parents[2]
LIBRARY = ROOT / "crates/bhippi-game/library"
LOOK = ROOT / "target/debug/examples/look"
FEATURES = {"african": [1, 0, 0], "asian": [0, 1, 0], "european": [0, 0, 1], "mixed": [1, 1, 1]}


def person(name, tags, gender, age, features, skin, **more):
    return dict(name=name, tags=tags, gender=gender, age=age, features=FEATURES[features], skin=skin, **more)


PEOPLE = [
    person("Student", "casual young", "female", 20, "asian", "light", face=31, hair="long-straight", hair_color="black",
           clothes=["t-shirt #d9c9b0", "skirt #39465e", "shoes"]),
    person("Runner", "sport athletic fit", "female", 27, "african", "brown", face=14, hair="ponytail", hair_color="black", muscle=0.75,
           weight=0.4, clothes=["tank-top #d2553a", "leggings #20242c", "shoes #e8e6e1"]),
    person("Office worker", "work smart", "male", 34, "european", "fair", face=52, hair="side-part", hair_color="brown", eyes="blue",
           clothes=["long-sleeve #b9cbdc", "trousers #2f3338", "shoes"]),
    person("Builder", "work strong craftsman", "male", 42, "mixed", "tan", face=7, hair="crop", beard="short", muscle=0.85, weight=0.6,
           clothes=["t-shirt #c98a2d", "trousers #5a4a38", "shoes #3a2a1c"]),
    person("Grandmother", "old elder senior", "female", 74, "european", "fair", face=23, hair="bun", hair_color="grey", eyes="grey",
           weight=0.6, height_m=1.58, clothes=["long-sleeve #7a5470", "skirt #4a4450", "shoes"]),
    person("Grandfather", "old elder senior", "male", 78, "african", "dark", face=40, hair="buzz", hair_color="white", beard="short",
           weight=0.55, clothes=["long-sleeve #8a7a5c", "trousers #4b4a46", "shoes"]),
    person("Barber", "stylish hipster", "male", 30, "european", "light", face=3, hair="quiff", hair_color="dark-brown", beard="full",
           eyes="green", clothes=["t-shirt #26292d", "trousers #37506e", "shoes #5b3a22"]),
    person("Dancer", "stylish slim", "female", 24, "african", "deep", face=21, hair="afro", hair_color="black", weight=0.35,
           clothes=["tank-top #e0b33c", "leggings #5a2f56", "shoes"]),
    person("Teacher", "work smart", "female", 45, "mixed", "medium", face=16, hair="bob", hair_color="dark-brown", eyes="hazel",
           clothes=["long-sleeve #476a5e", "trousers #33343a", "shoes"]),
    person("Boxer", "sport athletic strong fighter", "male", 26, "african", "brown", face=9, hair="buzz", hair_color="black", muscle=1.0,
           weight=0.6, height_m=1.86, clothes=["shorts #a8262b", "shoes #e8e6e1"]),
    person("Punk", "rebel music", "female", 22, "european", "porcelain", face=27, hair="mohawk", hair_color="#b0306a", eyes="green",
           lips="#6a2430", clothes=["tank-top #1d1d20", "trousers #2a2a30", "shoes"]),
    person("Guitarist", "music long hair", "male", 29, "asian", "olive", face=34, hair="long-wavy", hair_color="black", beard="stubble",
           clothes=["t-shirt #3c3f45", "trousers #46618a", "shoes"]),
    person("Redhead", "casual freckles", "female", 31, "european", "porcelain", face=4, hair="curly", hair_color="red", eyes="green",
           freckles=0.8, clothes=["long-sleeve #2f5a48", "trousers #3d4c66", "shoes"]),
    person("Fisherman", "work outdoors", "male", 58, "asian", "tan", face=45, hair="slick-back", hair_color="grey", beard="stubble",
           weight=0.65, clothes=["long-sleeve #40566b", "trousers #59543f", "shoes #2b2620"]),
    person("Swimmer", "sport athletic tall", "male", 23, "european", "light", face=18, hair="spiky", hair_color="blonde", eyes="blue",
           muscle=0.8, weight=0.45, height_m=1.92, clothes=["shorts #1f6f94"]),
    person("Shopkeeper", "work friendly heavy", "female", 52, "asian", "olive", face=38, hair="braid", hair_color="black", weight=0.85,
           height_m=1.6, expression="smile", clothes=["t-shirt #b55a4a", "trousers #3b3a40", "shoes"]),
]


def main():
    items = []
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        jobs = []
        for p in PEOPLE:
            p = dict(p)
            name, tags = p.pop("name"), p.pop("tags").split()
            item = name.lower().replace(" ", "-")
            text = json.dumps(p, indent=1).replace("\n ", "\n  ")
            (LIBRARY / f"{item}.character.json").write_text(text + "\n", encoding="utf8", newline="\n")
            jobs.append({"name": item, **p, "poses": [["idle", 0, "body", 18], ["idle", 0, "head", 18]]})
            items.append({
                "id": item, "name": name, "kind": "model", "category": "characters/people", "style": "realistic",
                "tags": ["character", "human", "person", "rigged", "animated", p["gender"],
                         "man" if p["gender"] == "male" else "woman", p["hair"], *tags],
                "files": [f"{item}.character.json"], "thumbnail": f"{item}.png",
            })
        # Four at a time, so that it does not take many minutes.
        runs = []
        for k in range(4):
            (tmp / f"{k}.json").write_text(json.dumps(jobs[k::4]))
            runs.append(subprocess.Popen([LOOK, tmp, tmp / f"{k}.json"], stdout=subprocess.PIPE, text=True))
        out = "\n".join(r.communicate()[0] for r in runs)
        if any(r.returncode for r in runs):
            raise SystemExit(out)
        print(out)
        for i in items:
            line = next(l for l in out.splitlines() if f' {i["id"]}: ' in f" {l}")
            i["triangles"] = int(re.search(r"(\d+) triangles", line)[1])
            i["size_m"] = [float(v) for v in re.search(r"size ([\d. ]+) m", line)[1].split()]
            sheet = Image.open(tmp / f"{i['id']}.png").convert("RGB")
            picture = Image.new("RGB", (256, 256))
            picture.paste(sheet.crop((160, 0, 352, 512)).resize((96, 256), Image.LANCZOS), (0, 0))
            picture.paste(sheet.crop((512 + 96, 0, 512 + 416, 512)).resize((160, 256), Image.LANCZOS), (96, 0))
            picture.save(LIBRARY / i["thumbnail"], optimize=True)
    pack = {
        "format": "bhippi-pack", "version": 1, "name": "People",
        "licence": "CC0 1.0 https://creativecommons.org/publicdomain/zero/1.0/",
        "source": "MakeHuman https://github.com/makehumancommunity/makehuman/tree/a8bc2d54ff0ac92e78ff71431b1023eda42bf482/makehuman/data"
                  " and its system assets (skins) https://static.makehumancommunity.org/assets/assetpacks/makehuman_system_assets.html",
        "items": items,
    }
    (LIBRARY / "people.json").write_text(json.dumps(pack, indent=2) + "\n", encoding="utf8", newline="\n")


main()
