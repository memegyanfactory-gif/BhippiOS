# How trees and bushes are made

Plan: G3.51 in `docs/game-engine-plan.md`. The list of pieces: `PLANTS.md`. The quality bar is a photo of the real plant, and quads.

A plant is a settings file: how it **grows** (trunk, orders of branches, crown), its **leaf**, its **bark**, flowers and fruit, and a seed. The crate `bhippi-plant` grows it and writes the model. Every part can be exchanged: another leaf, another bark, more age, another season, another seed, so one file is a whole wood.

| Files | What |
|---|---|
| `crates/bhippi-plant/plants/<id>.plant.json` | one plant |
| `crates/bhippi-plant/leaves/<name>.leaf.json` | one leaf or needle twig: outline, veins, colours by season, how much light comes through |
| `crates/bhippi-plant/barks/<name>.bark.json` | one bark: ridges, plates, rings, colours, moss |
| `crates/bhippi-plant/src` | growing, meshing, leaves, bark pictures, wind, writing |

Metres, `y` up, the foot of the trunk at the origin.

```json
{
  "format": "bhippi-plant", "version": 1,
  "name": "English oak", "kind": "Broadleaf tree", "category": "broadleaf", "order": 40100, "about": "One or two plain sentences.",
  "seed": 3, "age": 0.8, "height": 17,
  "crown": {"shape": "dome", "width": 15, "from": 0.22, "full": 0.8},
  "trunk": {"r": 0.52, "taper": 0.7, "lean": 3, "bend": 12, "flare": 0.6, "roots": 6, "fork": 0.45},
  "branches": [
    {"n": 14, "angle": [55, 80], "length": 0.55, "r": 0.45, "bend": 35, "up": 0.3, "gnarl": 0.5},
    {"n": 9, "angle": 45, "length": 0.5, "bend": 30, "up": 0.2},
    {"n": 7, "angle": 40, "length": 0.45}
  ],
  "bark": "oak", "leaf": {"kind": "oak", "size": 0.10, "n": 26000},
  "fruit": {"kind": "acorn", "n": 300}, "season": "summer", "wind": 1.0
}
```

- **Mesh:** trunk and branches are tubes of quads whose number of sides falls with their radius; a branch grows out of its parent with a collar, no hard seam; roots flare out. Leaves are real surfaces (quads, bent along the middle, outline cut in the mesh), no pictures of leaves on cards near by. Needles stand on twigs of quads.
- **Levels:** `near` as above, `middle` (a quarter of the leaves, larger), `far` (crossed pictures taken from the model itself), in one file as `MSFT_lod` or as three files; decided in G3.51e and written here.
- **Season:** `spring summer autumn winter` change colours, leaves fall by chance numbers of their own, blossom and fruit come and go, snow lies on top. It can be changed live without making the plant again.
- **Wind:** each point carries how far it is along the trunk, the branch and the leaf, and a phase; engine and page bend it with these. Off means exactly still.
- **Knobs:** `age`, `height`, `width`, `full`, `leaf`, `bark`, `season`, `seed`, `wind`.

## Before a plant goes on the page

1. Beside a photo of the real kind: outline, how the branches go, colour, leaf, bark. A person who knows trees names it at once.
2. Looked at from four sides, from below into the crown, near (leaf, bark, foot), in sun against the light (leaves glow), in every season, in wind.
3. No leaf in the air, no branch through the trunk's other side, no bald patch, not a ball of noise.
4. Three seeds and two ages look right.
