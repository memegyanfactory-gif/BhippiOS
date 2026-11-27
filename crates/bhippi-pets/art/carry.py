"""How each built-in pet hangs when picked up and lands (pet.json "carry").

style: how it moves while held (the dragged strip shows it): limp, paddle,
flap, wriggle, struggle, flail, stiff, heavy.  weight: 1 = a cat; heavier
swings slower, overshoots less, is thrown less far and lands with a thump.
wriggle: how much it squirms (0..2).  hovers: flaps to stay up (swings
slower and lighter).  flip: somersaults when thrown.  hard_land /
smash_land: the animation of a hero landing / a smash.

Both generators (make_pets.py, make_characters.py) merge this into the
"carry" they write; apply_carry() updates shipped pet.json files in place
(without redrawing any art):  python carry.py [assets-dir]
"""
import json
import os
import sys

CARRY = {
    # animals
    "shiba": dict(style="paddle", weight=1.0, wriggle=0.7),
    "tabby": dict(style="limp", weight=0.9, wriggle=0.2),
    "dolphin": dict(style="wriggle", weight=1.3, wriggle=1.5),
    "penguin": dict(style="flap", weight=1.1, wriggle=0.6),
    "lion": dict(style="struggle", weight=1.7, wriggle=0.8),
    "elephant": dict(style="heavy", weight=3.0, wriggle=0.15),
    "fox": dict(style="wriggle", weight=0.8, wriggle=1.1),
    "panda": dict(style="limp", weight=2.0, wriggle=0.1),
    "owl": dict(style="flap", weight=0.6, wriggle=0.3, hovers=True),
    "dragon": dict(style="flap", weight=0.9, wriggle=0.5, hovers=True),
    # characters
    "webline": dict(style="flail", weight=0.8, wriggle=0.6, flip=True, hard_land="hero_land"),
    "ironclad": dict(style="flail", weight=1.5, wriggle=0.3, flip=True, hovers=True,
                     hard_land="hero_land"),
    "brute": dict(style="struggle", weight=2.6, wriggle=0.9, smash_land="smash_land"),
    "nightcape": dict(style="struggle", weight=1.0, wriggle=0.4, flip=True, hard_land="hero_land"),
    "shade_hunter": dict(style="limp", weight=1.0, wriggle=0.1, flip=True),
    "ronin": dict(style="limp", weight=1.0, wriggle=0.1, flip=True),
    "mecha": dict(style="stiff", weight=1.8),
    "professor_rift": dict(style="flail", weight=0.9, wriggle=0.8),
    "nephew": dict(style="flail", weight=0.8, wriggle=1.3),
    "bhippi_bot": dict(style="stiff", weight=1.2, wriggle=0.2),
    "pixel_knight": dict(style="heavy", weight=1.8, wriggle=0.3),
}


def carry_for(pet_id, base=None):
    """The pet's carry settings: the table's, over anything the generator set."""
    out = dict(base or {})
    out.update(CARRY.get(pet_id, {}))
    return out


def apply_carry(assets):
    for pet_id in sorted(os.listdir(assets)):
        path = os.path.join(assets, pet_id, "pet.json")
        if pet_id not in CARRY or not os.path.isfile(path):
            continue
        with open(path, encoding="utf-8") as f:
            doc = json.load(f)
        doc["carry"] = carry_for(pet_id, doc.get("carry"))
        with open(path, "w", encoding="utf-8") as f:
            json.dump(doc, f, indent=2)
            f.write("\n")
        print(pet_id, doc["carry"])


if __name__ == "__main__":
    here = os.path.dirname(os.path.abspath(__file__))
    apply_carry(sys.argv[1] if len(sys.argv) > 1 else os.path.join(here, "..", "assets", "pets"))
