# How buildings are made

The owner, 2026-12-30: "now go for buildings, different style and types of buildings, then go for trees and bushes, and they should be like modular so later on if needed they can be changed, and procedural too so it helps AI to do things." Plan: G3.50 to G3.53 in `docs/game-engine-plan.md`. The list of pieces: `BUILDINGS.md`. The quality bar is the cars: quads, photo-real materials, clean edges, realistic wear, an inside one can walk through.

## The idea in one paragraph

A building is a settings file of a few lines: a **style**, **blocks** (how large, how many floors, which roof) and what differs. The style says which **module** stands in which cell of a facade, what the walls are made of and how high a storey is. A module (a window, a door, a balcony, a cornice, a shop front, a chimney, a bed) is a **kit**: parts with **formulas**, so that it fits every width and height. The crate `bhippi-building` turns these three into the settings the maker of the vehicles already knows (`parts`, `nodes`, `views`, `inside`), and that one makes the model: unwrap, shade, wear, lamps, moving parts, file. So everything can be changed later: a number, one window, all windows, the style, the roof.

| Files | What |
|---|---|
| `crates/bhippi-building/buildings/<id>.building.json` | one building |
| `crates/bhippi-building/styles/<name>.style.json` | one style: modules, measures, materials |
| `crates/bhippi-building/kits/<name>.kit.json` | one module. Kits of the vehicles (`crates/bhippi-vehicle/vehicles/kits`) can be used too |
| `crates/bhippi-building/src` | formulas, walls, facades, roofs, rooms, stairs |

Metres. `y` is up, the ground is `y = 0`, the front looks to `+z`. Seen from outside, right is `+x` on the front.

## Building

```json
{
  "format": "bhippi-building", "version": 1,
  "name": "Maple Row 12", "kind": "Town house", "category": "homes", "order": 20100, "about": "One or two plain sentences.",
  "style": "brownstone", "seed": 7,
  "blocks": [
    {"n": "main", "at": [0, 0], "size": [6.4, 11.0], "floors": 4, "roof": {"kind": "flat"}},
    {"n": "annex", "at": [1.2, -7.4], "size": [4.0, 4.2], "floors": 2, "roof": {"kind": "shed"}}
  ],
  "rows": {"main.front": [["door", "window", "window"], "window*3"]},
  "cells": {"main.front.1.1": "bay_window", "*.back.*.0": "blank"},
  "rooms": {"kind": "home"},
  "wear": {"level": 0.8}, "colors": {"tone1": "#6b3a2a/0.85"},
  "parts": [], "nodes": [], "views": []
}
```

- `blocks`: `at` is the middle, `size` width and depth. Blocks of the same height that touch grow together: shared walls fall away. `shape`: `rect` (usual), `round`, `octagon`, or `poly` with `p`. `floors` may be a number or a list of heights. `up`: it starts on that floor.
- An **address** is `block.side.floor.bay`; sides are `front back left right` (for other shapes `s0 s1 ...`), floors count from 0, bays from the left as seen from outside, `*` fits all. The most exact address wins, the later one among equals.
- `rows` gives whole facades, `cells` single cells. What nothing is said about comes from the style.
- `from`, `parts-`, `parts~`, `parts+` work as for vehicles. Everything a vehicle's settings know can stand in `parts`, `nodes`, `views`, `colors`, `skin`, `wear`, `livery`.

## Style

```json
{
  "about": "New York brownstone, 1880", "storey": 3.3, "ground": 3.9, "bay": 2.1, "thick": 0.36,
  "wall": {"m": "tone1", "inner": "lining"},
  "cells": {"window": {"kit": "win_sash", "with": {"w2": 1.1, "h2": 2.0}}, "door": {"kit": "door_stoop"}, "blank": {}},
  "rows": {"front.0": ["door", "window*"], "front.*": "window*", "back.*": "window*", "left.*": "blank*", "right.*": "blank*"},
  "bands": [{"on": "eaves", "kit": "cornice_iron", "sides": "front"}, {"on": "foot", "kit": "plinth"}],
  "corners": {"kit": "quoin"},
  "roof": {"kind": "flat", "parapet": 0.5},
  "colors": {"tone1": "#6b3a2a/0.85"}, "skin": {"tone1": "brownstone"},
  "wear": {"level": 0.8, "streaks": 0.7}
}
```

`window*` fills the rest of the row, `window*3` are three. A row that is too long is cut, one that is too short is filled with its last cell. Bays are as wide as fits evenly (`bay` is the wish); `[1.4, 2.1, 1.4]` gives widths.

## Module (kit)

```json
{
  "with": {"w": 2.1, "h": 3.3, "thick": 0.36, "w2": 1.0, "h2": 1.8, "sill": 0.8, "m": "tone4"},
  "holes": [{"x": 0, "y": "=sill", "w": "=w2", "h": "=h2", "arch": 0.12, "reveal": "tone2"}],
  "parts":  [{"t": "box", "at": [0, "=sill-0.05", 0.03], "size": ["=w2+0.2", 0.10, 0.12], "m": "tone2"},
             {"t": "repeat", "n": "=ceil(h2/0.45)-1", "as": "i", "parts": [{"t": "box", "at": [0, "=sill+(i+1)*h2/(n)", -0.10], "size": ["=w2", 0.03, 0.03], "m": "$m"}]}],
  "inside": [],
  "nodes":  [{"n": "sash", "at": [0, "=sill", -0.1], "parts": [], "move": {"kind": "slide", "axis": [0, 1, 0], "range": [0, 0.7], "name": "Window"}}]
}
```

- Its place: `x` right as seen from outside, `y` up from the floor of its storey, `z` out of the wall. The origin is the middle of the cell, on the floor, on the outer face of the wall. The room side is at `z = -thick`.
- The maker always gives `w`, `h` (the cell), `thick`, `floor`, `bay`, `last` (1 in the last bay), `top` (1 on the top floor), `seed`.
- `holes` are cut through the wall with clean edges and lined with `reveal`. `arch` is the height of the arch above `h` (0 flat, half the width round); `point: true` makes it pointed.
- `inside` stands on the room side and gets the room's light. `nodes` move, as in `docs/vehicles/SETTINGS.md`.

## Formulas

A number may be a word that begins with `=`: `+ - * / ^ ( )`, `< > <= >= == !=`, `min max round floor ceil abs sqrt sin cos tan atan2 mod if(c, a, b) mix(a, b, t) rnd(k)`. Angles in degrees. Names are the kit's values and the counters of the repeats round it (`i`, and `n` for how many). `rnd(k)` is a chance number from 0 to 1, always the same for the same cell and `k`. `"$m"` puts a value in as it is (a word, a list).

- `{"t": "repeat", "n": "=...", "as": "i", "parts": [...]}` repeats parts; in `nodes` it is written without `t`: `{"repeat": "=...", "as": "i", "nodes": [...]}`.
- `{"t": "if", "is": "=...", "parts": [...], "else": [...]}` chooses.

They work in every kit, in styles and in buildings, for vehicles too.

## Materials

`skin` lays a true-scale surface (colour, relief and roughness) over a `tone`; the tone's colour tints it. Courses run through round corners and past windows because walls carry a second set of texture coordinates in metres. The names: `SKINS.md` beside this file, with a picture of each.

## Rooms

`rooms.kind`: `home flat shop cafe office school hotel ward hall barn works none`. The floor is divided along the bays, so that no wall ends in a window; stairs keep one place on all floors; every room gets its door, its furniture along the walls, lamps that switch on, and a place to look from. `rooms.floors` says which floors are furnished (`"all"`, `"ground"`, a list); the others get shallow rooms behind their windows. `rooms.plan` gives rooms by hand: `[{"floor": 0, "n": "Kitchen", "at": [x, z], "size": [w, d], "kind": "kitchen"}]`.

## Knobs

What the page and an AI can turn: `floors`, `style`, `roof`, widths, `seed`, colours, wear, and what a piece adds: `"knobs": [{"n": "Floors", "key": "blocks.0.floors", "min": 1, "max": 9, "step": 1}, {"n": "Style", "key": "style", "of": ["brownstone", "haussmann"]}]`.

## Before a building goes on the page

1. Looked at from all four sides, from above, near (a window, the door, a corner, the eaves), from the street at eye height, at night with its lamps, and from every room.
2. No open edge, no gap to the sky from inside, no part in the air, nothing through a window, no two surfaces fighting.
3. It is not too clean: streaks under sills, a dark foot, soot under eaves, moss where it is wet, repairs, worn steps. Not dirty for its own sake.
4. Its proportions are those of real buildings: a step 0.17 m, a door 2.1 m, a rail 1.0 m, a brick 0.215 x 0.065 m, a storey 2.6 to 4 m.
5. Two sizes of it (one floor less, a third wider) still look right: the modules fit.
6. No name of ours and no real brand on it or in it.
