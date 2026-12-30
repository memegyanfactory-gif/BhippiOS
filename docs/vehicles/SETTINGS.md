# Settings files of the vehicle maker

One `crates/bhippi-vehicle/vehicles/<id>.vehicle.json` is one vehicle. `src/spec.rs` is the reference: every field, its
meaning and its default. This page says how the pieces work together and what to use for what. Lengths are metres: x to
the vehicle's **left**, y up, z to the **front**, the ground (or the waterline of a ship) at y 0. Angles are degrees.

## The order of things

1. **Masters**: one or more smooth surfaces. `body` (cars) or `loft` (sections one behind the other; anything else).
2. **Press**: ridges, hollows, flares worked into a master.
3. **Curves** laid on a master: seen from the side `s` (z, y), the top `t` (x, z), front `f` / rear `r` (x, y), or in
   space. A further number on a point makes a corner with that radius. `loop` takes the outline several curves enclose,
   `r` rounds its corners, `in` moves each side inwards: one clean ring for a whole side window.
4. **Panels** between four curves, with openings (`holes`), a rolled edge and a 4 mm gap to the next. Side endings `e`:
   `g` gap, `j` joined, `f` a free edge (rolled in, nothing dark behind it: the trailing edge of a spoiler). A side `~` ends a panel where its neighbours run together. `join: [["pillar", "side"]]` makes
   two panels one piece of metal. `rim: [0.012, "gloss"]` is a border inside a panel (glass in its trim).
   `only: "l"` or `"r"`: the panel is there on that side alone (a bus with its doors on the right): draw it on the left all the same.
5. **Parts**: everything that is no panel.
6. **Nodes**: parts that move.
7. **`cabin`** (cars, trucks) and **`inside`** (anything): what is inside.

`--gauge` lists every shut line: gap, unevenness, folds. Nothing may fold; unevenness stays under 1 mm.

## Parts, by `t`

| Part | For |
|---|---|
| `tube` `bar` `box` `blob` `lathe` `loft` `sheet` | basic shapes. `lathe` turns `[x, radius]` about its own X axis: `rot [0,-90,0]` points it forward, `[0,90,0]` back, `[0,0,90]` up; `arc: [from, to]` makes a part of the round only (half a fairing), and an outline that comes back to its beginning gets an edge at both ends. `loft` joins rounded rectangles `[x,y,z, width, height, corner]` along `x`, `y` or `z` |
| `slab` | a plate cut to an outline `p` (`[a, b]` or `[a, b, corner radius]` as seen from `v`), `thick`, `at` its middle on the way through it, `r` its rounded edges, `holes` `[a, b, radius]` that go through: frames, gussets, brackets, booms and arms (thick ones are box beams), armour, the sides of a bucket. `c`: which four points are the corners of its grid, if it says that it folds |
| `pillow` | something filled, closed on all sides: `size` [width, depth], `high`, lying with its underside at the origin's height. `soft` 0.2 firm to 1 feathers, `foam` 0 to 1 how much it keeps to its form, `side` the height of a band round it (mattress, box cushion), `corner`, `pipe` a cord in its seams of colour `m2`, `tuft` buttons, `quilt` [fields, fields] with `pull` the thickness at the seams, `press` [[x, y, z, r]] a ball that dents it, `board` its back is flat. With `over` (boxes: `at`, `size`, `rot`, `r`) or `upon` (parts) it is thrown: `at` and `rot` say how it stands, and it gives way to what it lies on. `few` 0.014: only as many quads as keep its form within so many metres (0: all of them) |
| `drape` | cloth that falls until it lies: `size`, laid at `off`, `yaw`, onto `over`, `upon` and `ground`; `thick` 0.002 a sheet, 0.008 a blanket, 0.05 with `puff` 0.9 and `quilt` a down quilt; `back` the length folded back at its -z end, `skew` that fold's slant; `ruck` how much it is pushed together, `stiff`, `fringe`, `q` the size of its quads, `m2` its under side. With `hang` [the width it takes, pleats] it hangs from the origin's height instead: curtains. `few` as with a pillow; 0.006 for thin cloth. (`BHIPPI_CLOTH=<folder>` in the environment keeps what has come to rest between runs: packing again takes a quarter of the time) |
| `group` | parts drawn once, put up many times: `n [6,1,1]` with `step`, or `round: 12` about `axis`; `at`, `rot`, `scale`, `both` |
| `wheel` | a wheel in its own measures (landing gear, bikes, trailers): `r`, `w`, `rim`, `wheel` (one of `wheels`), `disc`. One of `wheels` can also have a white band on its tyre (`white [from, to]`, shares of the wall's height; `white_m`) and a pressed cover instead of nuts (`cover [share of the rim, bulge]`, `cover_m`, `ribs`) |
| `rail` | a railing along points: `h`, `step`, `rails` |
| `ladder` | `from`, `to`, `out` (where the climber stands), `cage` |
| `blade` `wing` | aerofoils: race wings, vanes, rotor and propeller blades |
| `strip` | a bar along a curve |
| `rock` | grown stone in even quads, its middle at `at` on the ground. `i` says which: `boulder` (round from ice), `block` (broken faces), `lump` (lava), `pebble`; `layers` (a stone or a crag in beds), `columns` (basalt), `cliff` (a wall that looks to +z and joins the next one at both ends, whatever its seed), `arch`, `heap` (many stones, `n` of `scale` [from, to] and of the kind `of`, on a slope `size[1]` high or flat on the ground). `size`, `seed`, `faces` and `round` (planes it broke along, how round their edges are), `rough` in metres, `layer` and `step` (beds or columns: how thick, how far they stand out), `taper` [foot, middle, top], `flat` (its top cut at this share), `sink` (how deep it stands in the ground), `moss` 0 to 1 in `m2`, `foot` (earth against it, in `m3`; for a cliff `m3` is what lies on top). Stone surfaces: `rock_granite rock_slate rock_sand rock_basalt rock_lava rock_lime rock_chalk pebble moss` |
| `lamp` | a lamp with depth: `items` are projector, bulb, ring, led, cells, block, fins, each with `f` (its function). A `bulb` stands in a bowl of mirror facets that is full of light while it is on; with `f: "bulb"` it has two threads, low and high beam in one: the round lamps of old cars |
| `spot` | a round lamp: `at`, `dir`, `r`, `f` (`spot`, `beam`, `high`, `fog` …), `style` `rally` (deep mirror, bulb behind a cap), `classic` (domed, cut glass), `led` (projector in a ring of light), `button` (a high dome that lies on the skin and needs no hole), `cells`; `deep` gives it a case |
| `grille` | hex, slats, louvres (`turn`), bars, mesh, cells, none (a recess, with walls of `m`), frame |
| `decal` | a disc or a ring of foil on a master: `at`, `r [inner, outer]`: a start number's field with a clean edge |
| `mirror` `handle` `wiper` `exhaust` `plate` `text` `floor` `seat` `spare` `steering` | what they say. `text` with `flat: true` is printed foil, with `at3` it stands in space (`both`: readable on either side). `|` in a `plate`'s text begins a second line. `seat` in style `"lux low"` (any style and ` low`) has no headrest. `sheet` with `round` has round corners; with `row: 8` it goes through a net of points, 8 in a row, as many rows as there are: bent plates, funnels, bands round a drum, heaps (`thick: 0`: an upper side only) |
| `screen` | a display that is on: `at` (its middle), `size`, `rot` (it looks to the front, `[0, 180, 0]` back), `edge` (width of its frame), `show`: `radar` `chart` `conning` `engine` `status` `depth` `camera` `targets` `stars` `hull` `orbit` `power` `dials` `route` `works` (cranes, machines) `rear` (reversing camera) |

`both: true` puts it on the other side too. A `group` with `flip: true` draws its parts on the left and puts them up on the right alone, as their mirror image.

### Two-wheelers: `{"t": "cycle", "i": "…"}`

| `i` | For |
|---|---|
| `wheel` | a round tyre on its wheel, the hub at `at`: `r`, `w`, `rim` (radius), `rim_w`, `crown` (how round it is across), `tread` `sport` `cruiser` `city` `knob` `trail` `slick` `bicycle`; `style` `cast` (`n` spokes, split in pairs by `fork` degrees, `lean`), `wire` (`n` wires, `cross`), `disc`, `ring` (tyre and rim alone, no hub: for hubless wheels and one-wheelers; the rim shows its inner side) |
| `disc` `caliper` `sprocket` `chain` | brake discs with real holes, a caliper at `turn` degrees from the front over the top, teeth, links. `chain`: `a` and `b` are `[z, y, teeth]`; a belt or gears of a bicycle go over `jockey` wheels |
| `frame` `beam` `fork` `shock` | welded tubes (`tubes: [{"p": …, "r": …}]`), beams with a width and height at each point, forks `usd` and `tele` with clamps and stem, springs round a damper |
| `cylinder` `cover` `pipe` `can` `radiator` `bolts` `crank` `mech` | engine and gears: finned cylinders, covers with screws, exhausts with clamps, silencers (`tip` `round` `slash` `twin`), coolers, rows of screws, bicycle cranks and gear mechanisms |
| `saddle` `grip` `tape` `peg` `guard` `dial` `dash` | what the rider touches and sees: padded seats, grips with switches, lever and cup, wound tape, foot rests (`sport` `rubber` `dirt` `board`) with a pedal, mudguards, round and flat instruments |

Every field and what it is when left out: `src/parts/cycle.rs`. The front end goes into a node `steer` that turns about the tilted
steering axis, the front wheel into `wheel_front` with `of: "steer"`, the rear one into `wheel_rear`.


## Materials

`paint`, `paint2`; plain enamel `tone1` to `tone18` (7 to 18 for loads of many colours: containers, crates, sails); `carbon gloss plastic dark rubber tire letter`; metals `chrome satin
steel brass copper hot disc caliper rim rim_dark`; `glass privacy frit mirror lens lens_red lens_amber`; `foil` (gold film
of a spacecraft), `solar` (cells), `deck` (teak), `belt mesh wood screen glow leather leather2 leather_perf leather_quilt
stitch fabric lining trim carpet`.

`"colors": {"tone1": "#d8dcde", "steel": "#3a3c3e/0.5/1"}`: any material's colour, and after slashes how rough and how much
of a metal it is.

**Lamps** are materials too, for plain parts. Every lamp a vehicle carries lights in some step. `lamp_spot` (a bulb) and
`lamp_spot_bowl` (the mirror round it) are for roof bars, rally lamps and work lamps: on with the high beam, and with the
switch for fog and spot lamps. The others: `lamp_day lamp_beam lamp_high lamp_fog lamp_tail lamp_brake lamp_third
lamp_reverse lamp_turn lamp_marker` and the joined ones; `lamp_nav_red` (left), `lamp_nav_green` (right),
`lamp_nav_white` (tail, mast); `lamp_window` (a lit room behind a pane: ships, airliners, trains);
`lamp_flash_blue _red _amber _white` (emergency lights, strobes, beacons: `lamp_flash_red@0.5` flashes half a round
later); `lamp_engine`, `lamp_engine2` (inside nozzles and thrusters: dark until the engine runs). `colors` changes their
light: `"lamp_engine": "#40ff90"`, and that of strips in a cabin: `"glow": "#ffe9d0"`. A colour for `screen`, `avionics` or
`readout` switches those displays off, as in a wreck: `"screen": "#1c1816/0.9"`.

**Skin**: a fine relief over a material: `"skin": {"paint": "flush"}`; `"plates:0.5"` is half as large. There are `rivets`
(round heads: old aircraft, buses, trains), `flush` (sunk rivets: jets, airliners), `plates` (a ship's welded side),
`cast` (tank armour), `tread` (chequer plate), `corrugated` (containers), `planks`, `tiles` (heat shield), `panels`
(spacecraft plating), `canvas` (doped fabric over ribs), `grip` (rough walkway), `net` (netting of knotted twine in folds), `rope` (rope wound side by side). With a skin give the paint `coat: 0`,
`flakes: 0` and a roughness of 0.3 (gloss) to 0.7 (matt army paint): lacquer would hide it.

**Surfaces of true size** have a colour and a relief of their own: `"skin": {"tone1": "rust:1:#8c4c2a"}` is name, scale and
second colour; in a building's `mats` it is `"rust #64473a/0.93 #8c4c2a"`. All names stand in `NAMES` in `src/skins.rs`: walls,
roofs, floors, wood, cloth, stone and ground. For things in the open: `rust` (burnt or bare steel, fresh rust in the second
colour), `burlap` (sacks), `tarpaulin` (a dense weave: flags, covers), `awning` (stripes of both colours, 0.1 m wide), `gravel`
(broken stones of 1 to 2 cm), `ballast` (of 3 to 6 cm), `earth` (crumbs, clods and half-sunk pebbles; the second colour is
damp soil), `turf` (short grass seen from above, dead blades in the second colour), `concrete_old` (rained on for a
lifetime: its skin gone in patches down to the stones in it, dark runs, lichen, hair cracks), `concrete_broken` (where it
broke: stones in rough mortar), `fired_clay` (one brick or pot; smoke of the kiln in the second colour), `rubber_old` (tyres
from the yard), `straw` (stalks along x, for bales) and `zinc` (galvanised sheet: crystals, dull patches, rust in the second
colour). Beams, trunks and stones of up to 0.7 m, and all that is of `concrete_old`, each show another part of the picture,
so a row of them does not repeat.

**Livery** is painted from sides: `area`, line `p` with `w`, `text` (its middle lies at `at`; `turn`: degrees, 90 stands it upright on a rocket's side), `disc`, `check`, `stripe [width, slant]`, `star` (points;
`disc` is its radius), `camo [patch size, share, any number]`, `pixel` for square camouflage; `v` left out: from everywhere.
`depth [a, b]` keeps a layer between two depths along the look: z for `f` and `r`, y for `t`, x from the middle for `s`; `only`
to one side. `m` gives whole quads another material instead of painting them: an edge as sharp as the mesh, for stripes along
a guide; `panels` keeps such a layer to some panels. A crease in a panel needs a `guide` on the same curve.

## Parts that move: `nodes`

```json
"nodes": [
  { "n": "turret", "local": true, "at": [0, 1.62, 0.2], "parts": [ … ],
    "move": { "kind": "turn", "axis": [0, 1, 0], "range": [-180, 180], "name": "Turret" } },
  { "n": "gun", "of": "turret", "local": true, "at": [0, 0.25, 0.9], "parts": [ … ],
    "move": { "kind": "turn", "axis": [-1, 0, 0], "range": [-8, 20], "name": "Gun" } },
  { "n": "flap", "both": true, "at": [2.1, 1.3, -1.0], "take": ["flap"],
    "move": { "kind": "turn", "axis": [1, 0, 0.12], "range": [0, 40], "name": "Flap" } } ]
```

- `kind`: `turn` (degrees about `axis`, right-hand rule), `slide` (metres along it), `spin` (turns by itself; `range` is
  turns a second at rest and at full speed). It is drawn as it stands at 0.
- `at` is where it turns. **`local: true`**: its parts are drawn as seen from `at`, and it may have its own `masters`,
  `curves`, `panels`, `press`, `join`; `rot` (as for a part) and then `yaw` turn it all. **Without `local`** its parts are drawn where they stand on the
  vehicle and may lie on the vehicle's masters; `take` gives it panels of the vehicle (a door, a hatch, a canopy, an
  aileron), which keep their even gaps. What lines those panels (`lined`) and what lies behind the lines between them goes
  along: a tipping body stays whole.
- **A thing made like a whole vehicle** (`local`): a node may have `air` (its own hull, lids, engine, fins), `nodes` of its own
  that move on it, and a `room` (what `inside` is for the vehicle). An engine pod, a booster, a capsule is drawn once, as
  seen from itself, and put up turned, on both sides or many times. Its nodes are called `pod_fan` after it; names that
  programs know (below) stay as they are while they are free.
- **`like`: `"pod_l"`** is an earlier node once more, with all that is fixed to it, at another `at`, `rot`, `yaw`: `{"n":
  "booster3", "local": true, "at": [0, 0, 2.9], "rot": [0, 0, 180], "like": "booster_l"}`. It lies on the same places in the
  pictures, so it costs triangles but no sharpness.
- `of`: the node it is fixed to (written before it); it moves along with that one.
- `both`: also on the other side; the names get `_l` and `_r`. What turns turns the mirrored way.
- **Cylinders:** `"aim": {"node": "boom", "at": [0.2, 1.9, 1.4]}` turns a node about its `at` so that it keeps pointing at that
  place on another node (where that is at rest, on the vehicle; with `local` as seen from the other node's `at`). A hydraulic
  cylinder is two nodes: the barrel fixed `of` one part, the rod `of` the other, each with the other's eye as its `aim`. Draw
  the rod nearly as long as the barrel: it lies inside while the cylinder is short.
- **Belts:** `{"n": "track", "both": true, "local": true, "at": [1.28, 0, 0], "move": {"kind": "run", "axis": [1, 0, 0], "range": [0, 14],
  "name": "Track"}, "parts": [ … ]}`: every part of the list is one link, in the order they follow each other round the wheels,
  each where it lies at rest (`{"t": "kit", "kit": "army_link_a", "at": [0, 0.04, 1.2], "rot": [-12, 0, 0]}`). The maker finds the
  way they go, turns the order round if it would run backwards, and binds each link to a joint of its own. A belt runs with the
  wheels: by the speed in a game, by "Drive" on the page. Rubber belts (snow scooters) are cut into short links that touch.
- **Links and telescopes:** `"follow": {"node": "bucket", "table": [[0, 0], [45, -18]]}` beside `move`: it goes by where
  another node is, by pairs (the other's value, its own), and has no slider of its own.
- `free: true` on what goes far from where it is drawn (a crane's boom, a ladder, a tank's turret): it paints no shade on what it stands over. Nodes that stand on it (a turret's gun and hatches) go with it; they and it shade each other.
- Names that programs know: `steer` (handlebar and fork, a ship's wheel: driven by the steering), `wheel_…` with `spin`
  (driven by the speed), `gear…` (landing gear), `rotor…` and `prop…` with `spin` (driven by the engine).
- What spins shades only itself. Everything else is shaded as it stands at 0.
- Look at it with `--pose turret=40,gun=12,gear=1`.

A range of a hundred turrets is one kit (below), not a hundred copies.

`"upright": true` for the whole vehicle: it is drawn lying down, its nose to the front, as an aircraft is, and then stood on its
tail; what was its top looks ahead. All words, lamps, axes and views turn along. For rockets, boosters, capsules, and for
saucers, which are nothing but a very short, very wide hull.

## Room for wheels

Nothing that does not turn with a wheel may stand inside its tyre: not at rest, not steered, not while a gear folds.

- **Cars:** `lock` on an axle (degrees) gives its well room for the tyre turned that far; the page turns front wheels by up to
  34. The lining stays over the tyre by itself where the skin is low. Splitters, dive planes and pipes are yours to keep clear.
- **Landing gear** (`gear` in `air`): `at` is the hinge, `to` the middle of the wheels. The leg stands beside a single tyre or
  between a pair by itself, a bogie's beam and rods too. `range` is how far it folds; `trim` turns a bogie level again on
  the way (the opposite of `range` for one that folds to the front or the rear).
- Its doors open further than `open` if the wheels need it to get past, and ribs and pipes in the bay leave out what folds in.
- Once up, wheels lie between the outer skin and the cabin's floor: that takes twice their radius if they stay upright, `apart`
  and their width if they lie flat. Raise the hinge or turn a little further if a tyre comes through a door.

## Wear: `wear`

Nothing leaves the maker spotless. Grime in corners, streaks below what stands out, chipped edges, rust, faded tops,
scratches, soot and tyre marks are painted into the model's own pictures, so they show in every program. How much of each
comes from the category: little on `sports` and `cars` (their silver and black parts stay clean), much on `trucks`, `army`,
`ships` and `machines`. Live dust, mud, scratches and dents of a game come on top.

```
"wear": { "level": 1, "dirt": "#8a7a62", "marks": [
  { "t": "skid", "p": [[0, 20], [0, -10]], "w": 0.35, "track": 4.2, "n": 12, "spread": 1.6, "bend": 0.3, "k": 0.6 },
  { "t": "oil", "at": [0.4, 0.9, -1.2], "r": 0.3 } ] }
```

| Key | What it does |
| --- | --- |
| `level` | All of it together: 0 fresh from the factory, 1 used and looked after, 1.5 neglected |
| `film`, `grime`, `streaks`, `rust`, `chips`, `fade`, `scuffs`, `soot` | One kind by itself, 0 to 1. Left out: what is usual for the category. On things of plastic `scuffs` leaves pale strokes and rubbed edges. `film` (dust) up to 2: a rally car after its stage |
| `dirt`, `primer` | Colour of the dust of its road, and of what shows under chipped paint |
| `seed` | Another number, another pattern: give every relative its own |
| `smoke` | `[[x,y,z, dx,dy,dz, r, length]]` soot blown along the skin. Exhausts and glowing engines get theirs by themselves |
| `marks` | Lie on faces that look up, `y: [low, high]` limits them to one deck. `skid`: tyres, `p` the way they rolled, `track` the distance between two wheels. `scorch`, `oil`, `rust`: a place `at` with radius `r`. `walk`: a path feet have worn. `n` of them, `spread` metres apart, `k` how strong |
| `road` | What traffic, frost and repairs leave of asphalt that looks up (skins `asphalt`, `asphalt_fine`, `asphalt_coarse`, and `road_paint` for its lines). `age`, `cracks`, `sealed` (how many of the cracks were closed with bitumen), `patches` and `dirt`, each 0 to 1; `seed` lays them otherwise, so that two pieces side by side do not repeat. `lanes` are the ways of the wheels as lines `[[x, z], …]` in the direction one drives, `lane` how wide each is; `joints` the seams between two strips, where long cracks begin; `edges` the kerbs, where sand gathers. A lane that ends at the rim of the piece goes on in the next one; one that ends inside loses its tracks there. All of it is colour, roughness and relief of the surface itself, drawn stone for stone. The first colour of `asphalt` is the one it has from afar |

An enamel (`tone1` to `tone18`) as rough as 0.9 or more is taken for stone, earth, cardboard or cloth: it does not
chip, rust or show scratches.

Look at the first picture and ask: would this one stand in a street, a harbour, a field like that? Too clean looks like
plastic, too dirty hides the shape. A thing with wheels on its deck needs skid marks where they touch down and turn.

## Relatives: `from`

`{"from": "sedan-sport", "name": "…", …}` says only what is different. Objects are merged, `null` takes something away, lists
are replaced; or changed with a key that ends in a sign:

- `"parts-": [{"t": "text"}, "door"]` takes away all that fit (a word fits an element's `n`, `c`, `t` or `at`),
- `"parts~": [[{"t": "exhaust"}, {"r": 0.05}]]` changes all that fit,
- `"parts+": [ … ]` adds.

The same for `panels`, `press`, `axles`, `nodes`, `livery`, `inside`. A pattern that fits nothing is an error.

`"stretch": {"z": [[-0.8, -0.35, 0.6]]}` makes everything between z -0.8 and -0.35 longer by 0.6 and moves what lies
beyond along; `y` raises (a high roof), `x` widens (counted from the middle). Masters, curves, axles, parts, cabin, nodes
and livery follow; the sizes of parts stay. A relative is a **different vehicle**, not another colour: other proportions
and a different job, and never less finished than its base.

## Kits

`vehicles/kits/<name>.kit.json` is used by many vehicles:

- `{"with": {"m": "gloss"}, "parts": [ … "m": "$m" … ]}`; used as `{"t": "kit", "kit": "police_bar", "at": …, "with": {"m":
  "paint2"}}` among `parts` or `inside`. It takes `at`, `rot`, `scale`, `n`, `step`, `both` like a `group`.
- `{"nodes": [{"parts": …, "move": …}, {"n": "barrel", …}]}`; used as `{"kit": "gun_turret", "n": "turret_a", "at": …, "yaw":
  180}` among `nodes`. The first node takes the name and the place, the others hang on it (`turret_a_barrel`).

## Inside

Everything has an inside that can be looked at: a cockpit with instruments, seats and controls; a bridge; crew places in a
tank; a hold. `cabin` makes it for cars and trucks. For all else put parts into `inside` (it stays with the body) and say
where to look from:

`"views": [{"n": "Bridge", "at": [0, 31.5, 40], "to": [0, 30.5, 90]}]`: eyes at a seated or standing height; the page offers
each as a place to stand.

More of `cabin`: the style `classic` is for old cars: round dials in chrome on wood or paint (`decor`), a radio with knobs, a crank for the window, a lever on the tunnel (on the column where three sit in front) and one of three steering wheels (`helm`: `ring` with a horn ring, `three` slotted spokes, `pad`). `low` is seats without headrests (old cars), `alone` has neither steering wheel nor pedals (it drives itself), `cage` a roll cage, `right_hand` the wheel on the right, `letter` what stands on it (else the first of the name).

`wells` are boxes over wheels that reach into the tub, for a cab that stands over its axle: `"wells": [[z, y, radius, x]]`, the
wheel's middle, the box's radius (outside the wheel house) and x of its inner side, on both sides at once. Floor, walls, door
linings and mats go round them.

A cabin whose body lies on a master of its own says so: `"cabin": {"on": "cab", …}`; then roof, pillars, doors and window
openings of all panels on it are lined. Any other room gets its walls from the bodywork too, round its doors and windows:

`"lined": [{"panels": ["sleeper", "sleeper_back"], "m": "leather_quilt", "deep": 0.045, "from": 1.98}, {"panels": ["roof"]}]`:
`deep` under the skin, nothing below the height `from`, nothing outside of `ends` (front, rear).

## On the water

Boats and ships are drawn with the waterline at y 0: the keel lies below it. `"water": 0.4` says something else (a car that
swims). An open boat has an inner lining or a closed deck, so that no water shows inside.

**`hull`** makes the ship itself from a few curves, each a list of `[z, value]` from stern to bow: `keel` (its lowest
point), `deck` (how high the side reaches), `wide` (half the breadth up there), `water` and `flat` (half the breadth at the
waterline and of the flat bottom), `flare` (2 is a hollow bow), `full` (1 a V, 2 a round bilge, 4 a tanker), `sunk` with
`thick` (a bulwark, a boat's sole lying lower than its side), `boot` (the stripe at the waterline), `stem`, `over` (the
stern hangs over), `n` (columns, rows below and above the water). Decks inside it, their walls and their caps are part
`hull` again (`decks`, `wall`, `cap`, `m`).

**`house`** is a deckhouse, a cabin, a turret: `plan` (corners at the foot `[x, z, radius]`, the left half from the front
middle to the rear middle, or with `whole` all the way round), `h` and `levels` (storeys), `back` and `lean` (how far
each storey stands back and the walls lean in: front, sides, rear), `rows` of windows (`on` `front side rear left right`,
`y w h step`, `round`), `doors`, `rail` round the roof. Walls with openings are `thick` and get a `lining`, a `ceiling`
and a `floor`; `roof: "none"` leaves the walls without a roof, `"open"` without a ceiling too.

**`along`** sets a group of parts up many times on a line of points: `p`, how many (`n`) or how far apart (`step`), on a
master seen from `v`, or in space with `up`. Balconies, lifeboats, track links, port-holes and rivets are made that way.

## Shells, nets and wheels of machines

- `{"t": "cycle", "i": "shell"}` is a skin through a net of points: `p` rows of points, `mid` (only the left half is
  given, up to the middle line), `cut` `[[rows], [columns]]` keeps those lines sharp, `face` (which way its outer side
  looks), `thick`, `round` (its four corners), `q` (the size of its quads), `m`, `inner`. Two shells that meet need the
  same points along their common edge and the same `q`, or the gap between them is uneven.
- `sheet` with `row` goes through a net too: bent plates, funnels, heaps of gravel.
- `wheels`: `heavy` is a work machine's wheel (broad rim, lock ring, a deep disc on its nuts, the case of the final
  drive). `tread` knows `slick sport road all mud truck tractor loader rock turf solid` (any other word is `road`). `cover` with `ribs` is a
  pressed cap, `white` a band on the tyre, `nuts: 0` with `lock: true` a single nut in the middle.
- `wear.alloy` names materials that never rust: aluminium, stainless steel, carbon.

## The kits there are

By the first word of their name: `air_` (a V12, a radial, a turbine, hoists, stretchers), `army_` and `tank_` (helmets,
periscopes, track links, ammunition, radios), `boat_` (outboards, winches, cleats, compasses), `bus_`, `coach_` and
`school_` (seats, berths), `cargo_` and `load_` (what is carried), `cruise_`, `deck_` (what stands on decks, with a
helicopter and a jet), `gear_` (rescue and fire gear), `gun_` (turrets and mounts of warships), `mach_` (cab, lamps, seat
and levers of work machines), `medic_`, `open_` (engines, seats, lamps and mirrors of cars without bodywork), `room_`
(furniture), `ship_` (bridge, engine room, masts, boats), `space_` (thrusters, dishes, racks), `sub_` (periscopes,
valves, berths). `ls crates/bhippi-vehicle/vehicles/kits` shows all.

## Numbers to keep

- 60,000 to 400,000 triangles; up to 900,000 for the largest ships. Quads only. Round things get enough sides: 24 for a wheel hub,
  48 and more for a jet engine's lip or a hull.
- Every road vehicle: beam, day, tail, brake, reverse, and indicators on both sides, front and rear. Aircraft: red left,
  green right, white tail, strobes, a beacon, a landing light. Ships: red left, green right, white mast and stern.
- `category` is one of the 14 of `FLEET.md`, `order` lies in its range, names are our own: no real makers, models, flags
  or insignia.
