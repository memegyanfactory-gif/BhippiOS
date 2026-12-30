# Making materials

A **material** is a small text file: up to eight **layers**, one lying on the other, as in a mixer.
Each layer is a **surface** (a small program that draws one seamless tile by sums, so it has no fixed
resolution) with its settings, colours and a **mask** that says where it lies. The page and the engine
read the same files. Nothing is a painted picture; everything can be changed with a slider, by a person
or by an AI.

| What | Where |
|---|---|
| Surfaces | `crates/bhippi-material/surfaces/<name>.glsl` |
| Helpers for surfaces | `tools.glsl` (always there), `wood_tools.glsl`, `cloth_tools.glsl` (`//! needs: cloth_tools`) |
| Materials | `crates/bhippi-material/library/<kind>/<id>.material.json` |
| Measured metals | `crates/bhippi-material/measured/metals.json`, worked out by `docs/materials/metals.py` |
| Preview shapes | `crates/bhippi-material/shapes/shape-*.building.json` |
| Painter, layers, page | `docs/vehicles/viewer/matgl.js`, `matlook.js`, `materials.js` |

## See what you make

```
python docs/materials/pack.py                                       # after every change; tells what is wrong
docs/materials/balls.sh 4 480 oak-oiled brick-old marble-white …     # balls in the studio, one sheet
python docs/materials/sheet.py out.png wood 'wood!knots:0.4!light:xc79a63' … --cols 4 --side 420   # flat tiles
```

`balls.sh` writes `m.png` (or `$OUT.png`) into `$OUTDIR` and prints for every material the seconds it
took, its mean colour, roughness and metal. After an id come other words of the page:
`'oak-oiled!env:sunny;view:35,12,0.6,0,0.15,0'`. Up to 12 balls go into one call; more need two calls.
**Look at the sheet beside photographs before you call something done** (Poly Haven, ambientCG and photos
of the real thing are for looking only: nothing is downloaded or copied from them).

## What makes it look real

1. **Muted colours.** Real things are far less colourful than one thinks. Mean colours of what is not
   metal lie between sRGB 45 (charcoal, black rubber) and 235 (fresh snow, white paint); soil 60–110,
   brick 110–150 in red, concrete 130–170, wood 90–180, leaves and moss 50–100, skin 150–220.
   Metals have no colour of their own beside what they mirror: name a measured one, `"metal": "copper"`.
2. **Three sizes of change.** Slow clouds over the whole tile (stains, tone), the thing itself (stones,
   threads, grain), and very fine grain (120 cells and more a tile). If one is missing it looks painted.
3. **Roughness changes with everything**: stains, wear, wet, polish. It is what the eye believes.
4. **Every piece is another one**: tone, turn, size, height (use the cell's id: `r4(b.id, 13)`).
   But only a little: 5–15 % for most, one in ten far off.
5. **Fine detail is small.** Grain, threads, pores and scratches are thinner and longer than one first
   draws them. Check the true size: a brick is 215 × 65 mm, a linen thread 0.5 mm, denim 0.4 mm, oak
   pores 0.2 × 5 mm, a leather pebble 1–2 mm.
6. **No grid, no waves, no noodles.** Bend (`bend`) what is cell-shaped, shift every line by its own random
   number, never use a bare `sin`, and keep noise off things that are straight in reality.
7. **It wraps.** `u` runs 0..1 over one tile and every count is a whole number. Look at the tile twice
   side by side.
8. **It is quick.** A surface paints a 2048 tile in under a second and compiles in under two. `cel` and
   `cracks` are dear (34 and more looks each); three of them are enough. No loops in loops of your own.

## A surface

```glsl
//! name: Brickwork
//! kind: masonry
//! about: Fired bricks in lime mortar.
//! size: 0.96                 metres one tile covers
//! deep: 0.011                metres from its lowest to its highest place
//! lay: up                    any (as it comes) | up (rows run level, upwards) | grain (along the longest side of each part) | own (follows the model's own map: cloth)
//! look: ior=1.5              its physical nature, where it is not the usual one (see below)
//! set old 0.4 0..1 Chipped corners and worn faces
//! color main #8a4b38 The bricks
void surface(vec2 u,inout Surf s){
 … s.col  linear colour   s.h  height 0..1 of `deep`   s.rough 0..1   s.metal 0|1
   s.ao 1 = open   s.alpha 0 = nothing there (cut out, or a wear layer's gaps)   s.glow 0..1   s.spec 1
}
```

A setting is a word of the program (`old`), a colour is `c_<key>` in linear light (`c_main`), `uSize` the
tile's size in metres. Up to 32 settings and 6 colours. A setting must not be called like a helper or
`col h rough metal ao alpha glow spec u s`. Shading, light, slopes and how shut the hollows are come from
`s.h` by themselves. WebGL 2 and the engine read the same text: no textures, no `dFdx`, no pictures.

Helpers (see `tools.glsl`): `vn gn fbm fb ridge belly bend cel dents spots scratch cracks block rimOf strand
ramp3 ramp4 heat r1 r2 r4 wr sat sq lin lum rot`; `wood(...)`, `yarn(...)`, `twist(...)`.

## A material

```json
{
 "format": "bhippi-material", "version": 2,
 "name": "Old brick wall", "kind": "masonry", "family": "brick", "order": 500,
 "about": "Fired bricks in lime mortar, soot and a little green.",
 "layers": [
  {"surface": "brick", "set": {"old": 0.7}, "colors": {"main": "#80503f"}, "vary": 0.3},
  {"surface": "grime", "size": 1.6,
   "mask": {"amount": 0.2, "hollows": 0.5, "noise": 0.9, "noise_size": 1.2, "streaks": 0.6, "contrast": 0.6}}
 ],
 "show": {"shape": "sphere", "size": 1.1, "rise": 1}
}
```

The file's name is its id, with the most general word first (`brick-old`, `oak-oiled`). `kind` is the shelf (folder);
`family` groups a shelf. In a layer:

| Word | Meaning |
|---|---|
| `metal` | a measured metal: gives `main` and the way it fades at the rim. Names: `python docs/materials/metals.py` |
| `size`, `turn` | metres a tile covers here; degrees |
| `tint` | colour times this |
| `rough` | `[add, times]` or one number to add |
| `bump` | how strong its relief shades (1 = true) ; `deep` its relief in metres |
| `vary` | 0..1: tone changes slowly over many tiles, so a big wall does not repeat |
| `lay` | `any`, `up`, `grain`, `own`: instead of the surface's own |
| `look` | see below |
| `mask` | where it lies: `amount` everywhere, `edges` on edges, `hollows` in corners, `up` on what looks up, `under` below, `foot` near the ground (all may be negative: `"amount": 1, "edges": -0.9` = everywhere but worn off at edges); `noise` 0..1 breaks it up, `noise_size` metres, `contrast` 0.05 sharp … 1 soft, `streaks` 0..1 runs down walls |
| `blend` | `fill` >0 lies in the low places of what is under it, <0 on the high ones; `own` lies where its own height is high; `lift` thickness of its edge in millimetres (paint 0.1–0.4, moss 3–8) |

The base layer has no mask. `look`, the physics of it:

| Word | Meaning | Values |
|---|---|---|
| `ior` | what is not metal | plastic, stone, cloth 1.5 · water 1.33 · paint 1.5 · porcelain 1.55 · diamond 2.42 · leather 1.5 · skin 1.4 |
| `coat`, `coat_rough`, `coat_bump` | clear lacquer over it, and how much of the relief it shows (0.35; 1 follows all of it, 0 lies flat over it) | varnish 1 / 0.05, glaze 1 / 0.02, resin over carbon 1 / 0.02 / 0 |
| `sheen`, `sheen_color` | fine hairs that catch light at the rim | velvet 1, wool 0.4, cotton 0.12, dust 0.1 |
| `aniso` | brushed one way along the tile's u: 0..1 | brushed steel 0.8, satin 0.6 |
| `scatter`, `scatter_color` | light goes in and comes out again | wax 0.8, skin 0.5, marble 0.25, leaf 0.4, snow 0.35, cheese 0.6 |
| `film` | clear film, nanometres (rainbow) | soap 200–600, heat colours, oil 300 |
| `glow` | gives light by itself where `s.glow` says so | |

`show`: `shape` (`ball`, `sphere` a plain ball with a fine net, `cube`, `panel`, `cloth`), `size` how many metres
wide the shape stands for, `rise` 1 really raises the relief (use `sphere` with it: stones, bark, bricks, ground).

## Wear layers that go on anything

`dust`, `dirt`, `grime`, `rust`, `scratches`, `paint_old`; also `strands` as moss, `sand`, `mud_dry`, `gravel`. Two or
three thin layers make a clean thing real: a little dust that lies on top (`up` 0.6), grime in the hollows
(`hollows` 0.8), bare or bright edges (`edges` 0.9).
