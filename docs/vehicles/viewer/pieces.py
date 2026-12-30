"""Writes docs/vehicles/PIECES.md: every piece that is on the page, by category,
with its numbers. Run it after packing:  python docs/vehicles/viewer/pieces.py"""
import json
from pathlib import Path

HERE = Path(__file__).parents[1]
NAMES = dict(sports="Race and sports cars", cars="Sedans and everyday cars", offroad="SUVs and off-roaders",
             trucks="Trucks, vans and buses", bikes="Bikes and scooters", army="Tanks and army", planes="Planes",
             jets="Fighter jets", helicopters="Helicopters", space="Rockets, spaceships and UFOs", flying="Flying cars",
             boats="Boats and jet skis", ships="Ships and warships", machines="Work machines")


def main():
    text = (HERE / "data/index.js").read_text(encoding="utf-8")
    page = json.loads(text[text.index("["):text.rindex("]") + 1])
    rows = {k: [] for k in NAMES}
    cards = [json.loads((HERE / "data" / f"{e['id']}.card.json").read_text(encoding="utf-8")) for e in page]
    shelf = {c["id"]: c.get("category") or (c.get("facts") or {}).get("category") for c in cards}
    for card in cards:
        facts = card.get("facts") or {}
        size = facts.get("size") or facts.get("size_m") or []
        length = f"{max(size):.1f} m" if size else ""
        quads = facts.get("quads") or 0
        rows.setdefault(shelf[card["id"]] or shelf.get(card.get("pair")) or "?", []).append(
            f"| {card['id']} | {card['name']} | {card.get('kind', '')} | {quads:,} | {length} |")
    done = sum(len(v) for v in rows.values())
    out = ["# Every piece on the page", "",
           "Written by `python docs/vehicles/viewer/pieces.py` from what is packed; do not edit by hand. What is planned",
           f"stands in `FLEET.md`. {done} pieces now.", ""]
    for key, lines in rows.items():
        out += [f"## {NAMES.get(key, key)} (`{key}`): {len(lines)}", ""]
        if lines:
            out += ["| Id | Name | What | Quads | Longest side |", "|---|---|---|---|---|", *lines, ""]
    (HERE / "PIECES.md").write_text("\n".join(out).rstrip() + "\n", encoding="utf-8", newline="\n")
    print(done, "pieces:", ", ".join(f"{k} {len(v)}" for k, v in rows.items()))


main()
