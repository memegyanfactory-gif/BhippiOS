# How trees and bushes are made

Plan: G3.52 in `docs/game-engine-plan.md`. The list of pieces and the knobs in short: `PLANTS.md`. The quality bar is a photo of the real plant, and quads.

A plant is a settings file: how it **grows** (trunk, orders of branches, crown), its **leaf**, its **bark**, flowers and fruit, and a seed. The crate `bhippi-plant` grows it and writes the model. Every part can be exchanged: another leaf, another bark, more age, another season, another seed, so one file is a whole wood.

| Files | What |
|---|---|
| `crates/bhippi-plant/plants/<id>.plant.json` | one plant |
| `crates/bhippi-plant/leaves/<name>.leaf.json` | one leaf, needle or petal: outline, veins, colours by season, how much light comes through |
| `crates/bhippi-plant/barks/<name>.bark.json` | one bark: its kind, sizes, colours, moss and lichen |
| `crates/bhippi-plant/src/spec.rs` | every setting with its meaning and what it is when left out |
| `crates/bhippi-plant/src` | growing, meshing, leaves, bark, wind, writing |

Metres, `y` up, the foot of the trunk at the origin. 100 % quads. A wrong word in a file is an error, not a silent default.

```
cargo run -p bhippi-plant --example plants -- crates/bhippi-plant/plants/oak.plant.json --out <folder>          one GLB
cargo run -p bhippi-plant --example plants -- --far --out <folder> crates/bhippi-plant/plants/*.plant.json      light versions
cargo run -p bhippi-plant --example plants -- <file> --viewer docs/vehicles/data                                onto the page
cargo run -p bhippi-plant --example plants -- --card --out <folder> crates/bhippi-plant/plants/*.plant.json     two crossed pictures of each, for far forests
python docs/vehicles/viewer/pack.py --thumbs oak                                                               its picture in the list
```

The oak as it is:

```json
{
  "format": "bhippi-plant",
  "version": 1,
  "name": "English oak",
  "kind": "Broadleaf tree",
  "category": "broadleaf",
  "order": 40100,
  "about": "An old oak in a meadow: a short heavy trunk, crooked limbs that reach far out, a crown wider than it is high.",
  "habit": "spread",
  "seed": 8,
  "age": 0.8,
  "height": 13.5,
  "crown": {"shape": "dome", "width": 16, "from": 0.17, "full": 0.8, "lumps": 0.95, "billows": 30, "shell": 0.5},
  "trunk": {"r": 0.58, "taper": 0.6, "lean": 3, "bend": 10, "flare": 0.75, "roots": 7, "fork": 0.3},
  "branches": [
    {"n": 9, "angle": [28, 80], "length": 0.8, "up": 0.1, "gnarl": 0.9},
    {"n": 6, "angle": [35, 65], "length": 0.8, "up": 0.15, "gnarl": 1.0},
    {"up": 0.1, "gnarl": 0.5}
  ],
  "bark": "oak",
  "leaf": {"kind": "oak", "size": 0.108, "n": 520000, "per": 9, "shoot": 0.48, "twigs": 5, "way": "alternate", "angle": 62, "droop": 0.18, "sky": 0.6, "fine": 0.0085},
  "season": "summer",
  "wind": 1.0
}
```

## Habits: how it grows

| `habit` | For | Its own settings |
|---|---|---|
| `spread` | broadleaf trees, pine, cypress, bushes | `crown`, `trunk`, `branches` (limbs, boughs, fine twigs). Limbs walk outwards, then twigs grow towards places in the crown that are still empty |
| `tiers` | spruce, fir, cedar, larch, redwood | boughs in rounds along one trunk; `branches[0].step` from round to round, `branches[1].step` from side twig to side twig |
| `fronds` | palms, fern, banana | `frond`: how many, how long, how far they bow, `pairs` of leaflets, `fan`, `dead` ones, `stubs` of old ones, `sheet` and `tears` (banana) |
| `canes` | bamboo | `trunk.stems` canes of radius `trunk.r`; twigs and leaves from `crown.from` upwards |
| `tuft` | grasses, reeds, wheat, maize, bulbs, small flowers, agave, mushrooms | `tuft`: `blades` from the ground (`thick` for those full of water), `stems` with leaves on them, `spread` or a `bed` |
| `fill` | hedges, clipped balls and cones | `fill`: `boxes`, `ball`, `cone`, `rough` (how uneven the shears left it) |
| `climb` | ivy, wisteria | grows up a wall that stands at z = 0 |
| `cactus` | cacti | `cactus`: ribs and arms, or `pads` |
| `log` | stumps and trunks on the ground | `log`: `long` (0: a stump), `torn` ends, `stubs`, `bare`, `cracks`, `weather` |

`broken` (0 to 1) breaks limbs off and takes all leaves: a tree that died.

## Leaves, flowers, fruit

- `leaf`: `kind`, `size`, `n` on the whole plant, `per` on one shoot, `shoot` (its length), `twigs` on it, `way` (`alternate opposite flat rosette brush tufts`), `angle`, `droop`, `sky`, `hang` and `hangs` (long shoots that hang: willow, birch).
- **Cut out or as a picture.** The share `fine` of the shoots, those low down and outside where one stands, has leaves cut out of quads, bent and waved, with their stalks. The others are *sprays*: one or two quads with a picture with holes, drawn by the maker from the very same leaves in the same light. A crown gets closed by larger shoots (`shoot`, `per` and `n` together), which costs no quads.
- **No two alike.** Each leaf takes one of eight looks: young and light (at the ends of shoots), five from the sunny side to the old and shady, one that dies yellow and brown from its rim, one that was eaten.
- `flower` is set out like `leaf`; ways `panicle` (a cone of florets: lilac, lavender, wisteria, reeds) and `ball` (hydrangea, cherry) with `wide`, the distance from the middle. `card: true` makes each floret one small quad with its picture.
- `head`: large flowers out of petals (tulip, poppy, rose, sunflower): rounds of `petals`, a turned `body` in two colours (`body_edge`: where one goes over into the other), `seeds` that stand on it. A mushroom is a stem with such a body.
- `fruit`: `ball` in bunches (apples, oranges, nuts), `cob` on a stem (maize) or `shelf` (bracket fungi). Very many small berries are a `flower` with the way `ball` (rowan).

## Bark

First how high each place lies; colour, shade, roughness and relief come out of that height, never a drawn line. The large ridges also stand in the trunk's shape. One picture goes once round the trunk, so one side of it can be the damp one; the first turn above the ground has its own picture with moss and splashed earth. Up the trunk and along the boughs it gets finer.

| `kind` | For | What the main values do |
|---|---|---|
| `furrowed` | oak, linden, willow, poplar, chestnut | `gap` ridge to ridge and length, `deep`, `furrow` share, `join` (ridges run together), `cross` and `block` (cracks across) |
| `plated` | pine, larch, cedar | `layers` in the side of a plate, `flake`, `slant` |
| `scaly` | spruce, apple, upper pine | `tilt` (scales stand off), `bare` (fresh patches) |
| `smooth` | beech, fir, green stems | `wrinkle` round the stem, `lumps` |
| `banded` | birch, cherry | `black` rough places, `marks` (pores across the stem) |
| `flaking` | plane, eucalyptus | `patches`: colours by age |
| `ringed` | palms, bamboo | `gap` ring to ring |
| `stringy` | cypress, redwood, juniper, dead wood | `fibre`, `knots` |

For all: `color second inner fresh` (backs, their second tone, the bottom of furrows, new breaks), `motley`, `wear`, `lichen`, `algae`, `moss` with their colours; 0 takes each away. `young` names the bark of the boughs, `foot` in the plant's file another bark at the foot (old birch), `upper` another one higher up (Scots pine).

Read off photographs of real bark (only looked at and measured), so that these are not guesses:

| | Oak | Pine | Birch | Beech |
|---|---|---|---|---|
| Ridge to ridge | 3.5 to 4 cm | plates 5 to 9 cm | | |
| Share of dark furrows | 0.28 | 0.3 | | |
| Colour of the backs, linear | 0.17 0.15 0.14 | 0.14 to 0.38, 0.12 to 0.31, 0.12 to 0.25; upper bark 0.66 0.26 0.13 | 0.47 to 0.71, neutral; marks 0.03 to 0.10 | 0.19 to 0.25, neutral to greenish |
| Furrows against backs | a tenth, redder | | | |
| Contrast by size | nearly the same from a millimetre to several ridges | | stronger along than across | low, 0.35 to 0.5 |

## Where limbs leave

Skins of strong limbs and of the trunk are both drawn onto one smooth surface near the joint (`joint.rs`), and the limb's foot runs down inside the wood it comes from. So it flows into the trunk like a root into the ground and no edge shows; the change of bark is a ragged line.

## What the file carries

1. **Material** `extras.dynamic.plant`: `kind` (`leaf`, `petal`, `wood`), `through` (light that comes through from behind, by colour), `under` (how much paler the underside is), `seasons` (rows in its picture: 4, or 1 for evergreens and heads), `season` (the one it was made in: 0 spring, 1 summer, 2 autumn), `gone` (share of its leaves that is gone in spring, summer, autumn, late autumn, winter), `wind`.
2. **Sprays** are `alphaMode: MASK`, cutoff 0.4, both sides seen.
3. **Wind** in `TEXCOORD_1` (x, y): `floor(x) / 8` how far the point flutters with its leaf; `fract(x)` how far it goes with its bough; `floor(y) / 64` which bough (its phase); `fract(y)` the leaf's own number. The trunk leans by (height / total)². With wind 0 everything is exactly still.
4. **Season** without making it again: the colour picture has rows for spring, summer, autumn, late autumn from the top; add (wanted − made) / seasons to v. A leaf is gone when `fract(y)` is below `gone[season]`. In winter that leaves the limbs and boughs; for a world in winter make the plant with `season: "winter"`: it then has its fine twigs, some 60,000 narrow strips, which stand against the sky as a haze.

## Levels

- **Near:** the file itself. A tree 60,000 to 250,000 triangles, a bush up to 60,000, a tuft of grass up to 3,000, beds of flowers up to 30,000.
- **`<id>.far`** (`--far`): the same plant from the same seed for a world: at most forty strong boughs with few sides and up to 2,300 large sprays. All stay under 8,000 triangles, grasses and flowers under 7,500, stumps and logs under 1,000. The page makes its own steps in between.
- **`<id>.card`** (`--card`): for forests far away, 8 triangles: two crossed quads with a picture of the plant from two sides, drawn by the maker from the light version, with the shade inside the crown (how much leaf the light has to pass) and five seasons, the fifth bare. From about 250 m.

## Before a plant goes on the page

1. Beside a photo of the real kind: outline, how the branches go, colour, leaf, bark. A person who knows trees names it at once.
2. Looked at from four sides, from below into the crown, near (leaf, bark, foot), in sun against the light (leaves glow), in every season, in wind.
3. No leaf in the air, no branch through the trunk's other side, no bald patch, not a ball of noise.
4. Three seeds and two ages look right.
