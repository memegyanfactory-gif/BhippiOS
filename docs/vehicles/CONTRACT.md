# Vehicle files: what every vehicle `.glb` keeps to

The same for every maker, so that the viewer (`docs/vehicles/index.html`), the engine and any other glTF program show
them alike.

## File

- glTF 2.0 binary (`.glb`), one file per vehicle, textures inside it (PNG or JPEG).
- Metres, +Y up, the vehicle's front towards **+Z**, its left side at **+X**. Middle of the vehicle at x = 0, tyres
  standing on y = 0.
- True size: a sedan is about 4.8 m long.
- 60,000 to 550,000 triangles; up to 900,000 for the largest ships.

## Mesh

- Modelled in **quads**. Each quad is written as two triangles one after the other that share their first vertex:
  `(a, b, c) (a, c, d)`. The viewer reads that order to draw the quad wireframe.
- Smooth normals on every vertex; edges that should look sharp are bevelled or split.

## Nodes

- `body`: everything that does not turn.
- `wheel_fl`, `wheel_fr`, `wheel_rl`, `wheel_rr` (more axles: `wheel_ml`, `wheel_mr`, `wheel_r2l`, …): rim, tyre and
  disc, with the node's origin at the middle of the hub and the axle along X.
- `hub_fl`, `hub_fr`, `hub_rl`, … (same endings, same origins): what steers with the wheel and moves with its spring
  but does not spin, which is the brake caliper and what is bolted to it. A game turns the wheel's node about Y for
  steering and then about X for rolling; the hub's node only about Y.
- Other moving parts may have their own node with the origin at the hinge.

## Materials

Metallic-roughness, with these extensions where they apply:

| What | How |
|---|---|
| Clear coat over paint, lacquered carbon | `KHR_materials_clearcoat` (factor, roughness) |
| Index of refraction | `KHR_materials_ior`: clear coat and glass about 1.5, polycarbonate lamp covers 1.58 |
| Glass and lamp covers | `KHR_materials_transmission`, or `alphaMode: BLEND` |
| Lamps | `emissiveFactor` with `KHR_materials_emissive_strength` |

Every material also says what it is, for the live wear (mud, dust, scratches, dents, water), in its `extras`:

```json
"extras": { "dynamic": { "surface": "paint", "flakes": 0.7, "flake_size_mm": 0.35, "wear_uv": 1.0 } }
```

| `surface` | For | Live wear on it |
|---|---|---|
| `paint` | painted panels | mud, dust, water, scratches through coat and colour to metal, dents |
| `metal` | bare or chromed metal, rims | mud, dust, water, scratches |
| `plastic` | trim, bumpers, carbon | mud, dust, water, pale scratches |
| `glass` | windows, lamp covers | mud, dust, water |
| `rubber` | tyres, seals | mud, dust, water |
| `none` | interior, light sources | none |

- `flakes` (0 to 1): how much metal flake lies in the paint. 0 is a solid colour.
- `wear_uv`: `TEXCOORD_0` times this gives the place in the vehicle's one wear map. 1 when the UVs are not tiled.

## Lamps

Every material that gives light says which lamp it is and what it can do:

```json
"extras": { "dynamic": { "surface": "none", "wear_uv": 1.0,
  "lamp": { "side": "left", "day": [6.0, 5.8, 5.5], "turn": [9.0, 1.7, 0.05] } } }
```

- `side`: `left` (+x), `right` (-x) or `both`.
- Every other key is a function it has, with the light it gives then: linear RGB, already times its strength. One
  material may have several, as the strips of today's cars do: white by day, amber while the car turns.

| Function | What | On when `lights` is | or |
|---|---|---|---|
| `day` | daytime strips, position lights in front | `day`, `low`, `high` | |
| `beam` | dipped beam: the light in a projector and the bowl behind it | `low`, `high` | |
| `high` | full beam | `high` | |
| `fog` | fog lamps | | `fog` |
| `tail` | red at the rear | `low`, `high` | |
| `brake` | brake lamps, also the third one up high | | `brake` over 0, times it |
| `reverse` | white at the rear | | `reverse` |
| `turn` | indicators | | `turn` is its side, or `hazard` |
| `flash` | emergency lights, strobes, beacons | | `flash` |
| `engine` | the glow in nozzles and thrusters | | `engine` over 0, times it (0 to 1) |

- A material gives, for each colour, the most of all its functions that are on.
- **Indicators.** `TEXCOORD_0.x` of a material with `turn` is the way along the strip from the middle of the vehicle
  outwards, 0 to 1; a part with less than 0 never blinks. While the signal runs on its side, every place with 0 or
  more gives `turn` or nothing, whatever else is on: the strip belongs to the signal. 90 flashes a minute (`rate`);
  lit for 55% of each. In the first `sweep` seconds of a flash (0.2; 0 is all at once) the lit part grows outwards
  from 0 to 1. A signal starts lit, and both sides of `hazard` flash together.
- **Flashing lights.** `TEXCOORD_0.x` of a material with `flash` is its place in the round, 0 to 1. One round lasts 0.8 s;
  with `t` in rounds a place `p` is lit while `fract(t - p)` is under 0.10 or between 0.16 and 0.26: two short flashes.
  Blue at 0 and red at 0.5 take turns.
- Lamp materials whose only function is `day` also make a ship's or an airliner's windows glow (`lamp_window`) and its
  position lights: red to the left, green to the right, white behind.
- The plain glTF emission (`emissiveFactor`, `KHR_materials_emissive_strength`) is the vehicle with its lights on:
  `day`, `beam` and `tail`, nothing else. Programs that know nothing of the above show that.
- The node `body` lists the places where light leaves the lamps, for real lights in a scene:

```json
"extras": { "dynamic": { "lights": [
  { "kind": "beam", "group": "beam", "p": [[0.71, 0.66, 2.05]], "r": 0.027, "dir": [0.05, 0, 1] },
  { "kind": "strip", "group": "turn", "p": [[0.62, 0.7, 2.1], [0.8, 0.72, 1.98]], "r": 0.003, "dir": [0.05, 0, 1] } ] } }
```

  `kind` is `beam`, `spot` or `strip` (a line of points), `group` one of the functions above; the side is the sign of x.

A `beam` light's `dir` is the way its lens looks, often 20 degrees outwards and a little up. The light of a head lamp falls
straight ahead all the same: a game takes only forwards or backwards from it.

## Parts that move

A node that moves by itself says how:

```json
"extras": { "dynamic": { "move": { "kind": "turn", "axis": [0, 1, 0], "range": [-180, 180], "name": "Turret" } } }
```

- `turn`: degrees about `axis` through the node's own origin, right-hand rule. `slide`: metres along `axis`. `spin`: turns
  by itself, `range` is turns a second at rest and at full speed. `run`: a belt, below. The model shows it at 0; `range` are its
  ends.
- `axis` is a unit vector in the coordinates of the parent. Nodes nest: a barrel hangs on its turret.
- The two of a pair are named `…_l` and `…_r`; one value moves both, their axes are already mirrored.
- `"move": {…, "follow": { "node": "bucket", "table": [[0, 0], [45, -18], [90, -61]] }}`: it does not move by itself but goes
  by another part: pairs of where that one is, rising, and where this one is then, straight between them (the links of a
  bucket, the sections of a ladder). It has no slider of its own.
- `"aim": { "node": "boom", "at": [0, 0.2, 1.5] }` beside `move`: it turns about its own origin, the short way, so that it
  keeps pointing at a place on another node (in that node's own coordinates), as it does at rest. Hydraulic cylinders are two
  such nodes: the barrel on one part and the rod on the other, each pointing at the other's eye.
- Known names: `steer` follows the steering; `wheel_…` with `spin` follows the speed; `rotor…` and `prop…` with `spin` follow
  the engine; `gear…` is landing gear.
- **Belts that run** (tracks of tanks, diggers, snow vehicles): `"move": { "kind": "run", "axis": [1, 0, 0], "range": [0, 14],
  "name": "Track", "length": 9.31, "path": [[y, z, deg], …] }` on a node that has no mesh of its own (`track_l`, `track_r`; `track`
  when there is one). Its children `track_l_000 …` are the links, one joint each, in the order they follow each other, each where
  it lies at rest: a translation and a turn about x. One mesh with all links hangs on them as an ordinary glTF **skin**: every
  corner belongs wholly to one joint (`JOINTS_0`, `WEIGHTS_0` 1 0 0 0). The mesh node with that skin is a node of the scene's top
  (`track_l_links`), as glTF wants it.
  - `length`: once round, in metres. `path`: the way the joints go, at least four places to a link, evenly spaced along it, seen
    from the node: y, z and the turn about x in degrees, which runs on (0 to ±360) without jumps. The first place is joint 0 at
    rest; the last one is followed by the first. It is written the way the belt goes when the vehicle drives **forward**: below
    from the front to the rear.
  - Joint `i` of `n` after `d` metres stands at `(i / n + d / length) mod 1` of the path, straight between its places. `d`
    follows the speed as wheels do: where the vehicle has two belts, each one that of its side, so in a turn they run at
    different speeds and on the spot against each other. `range` is metres a second at rest and at full speed.
  - The file carries one glTF animation for each belt, named like its node, that moves every link on to the next one's place in
    `length / n / 1` seconds (a metre a second), with five keys (its own place, three on the way, the next one's), so other
    programs can run it too: played on and on it has no seam. A program that runs the belts itself passes over them.
  - Wheels inside the belt (`wheel_sprocket`, `wheel_idler`, `wheel_road…`) have
    `"move": { "kind": "spin", …, "belt": { "node": "track_l", "around": 2.142 } }`: such a wheel turns once while that belt goes
    `around` metres, so after `d` metres it has turned `d / around` times, by hand as well as when driving. It has no speed and
    no slider of its own. For the wheels the belt bends round it is a whole number of links, which keeps the teeth of a sprocket
    between them; the others roll on their rims.
- The node `body` may list places to look from, inside and out: `"views": [{ "n": "Bridge", "at": [0, 31.5, 40], "to": [0, 30.5,
  90] }]`, in the vehicle's coordinates.
- The livery of a vehicle with a skin (rivets, plates) is sampled with `KHR_texture_transform` on `baseColorTexture`: a scale
  only, the same as `wear_uv`.

## Wear that is baked in

Every vehicle has lived a little before a game starts: film, grime in the corners, streaks under seams, chips at edges, rust,
soot, tyre marks on landing decks. That is painted into two pictures, both in the vehicle's one unwrap (`TEXCOORD_0` times
`wear_uv`, which the file writes as `KHR_texture_transform` with a scale only):

| Picture | Where | What |
|---|---|---|
| `color` | `baseColorTexture`, sRGB JPEG, 4096 pixels a side (2048 when the whole map is under 2.5 m) | the finished colour: paint, livery, dirt, rust, bare metal. `baseColorFactor` is 1 |
| `coat_rough_metal` | `metallicRoughnessTexture`, and the same picture as `clearcoatTexture`, linear JPEG, half that size | red: how much lacquer is left; green: roughness; blue: metal. Both factors are 1 |

- `extras.dynamic.paint` is the clean colour as linear RGB. To paint a vehicle anew under its dirt, a program sets
  `baseColorFactor` to new colour divided by `paint`.
- Where red is 0 there is neither lacquer nor flakes.
- Carbon, teak decks and solar cells keep their own tiled colour and take only the second picture. Glass, lamps and everything
  indoors take neither.
- This is what the vehicle looks like at rest. Mud, dust, water, scratches and dents of a running game come on top of it (see
  `SHADING.md`).
- How much of what a vehicle gets is written in its settings under `wear` (see `SETTINGS.md`).

## Texture coordinates

- `TEXCOORD_0` of outer surfaces (paint, glass, trim) is a **unique unwrap**: no two places share a texel once it is
  multiplied by `wear_uv`, because mud and scratches are painted into that map while the game runs. All of the
  vehicle shares the one 0 to 1 square.
- The `occlusionTexture`, when there is one, uses the same map: red is how much sky light reaches the place, green how
  exposed an edge is (0 flat, 1 sharp edge, where paint chips first), blue how much mud the wheels throw there.

## Tiles of true size

The brick of a wall, the slates of a roof: their colour, roughness and relief
are tiles that lie by the **second** UVs, so one brick is as large on every
wall. It is plain glTF: `TEXCOORD_1` in the mesh, `"texCoord": 1` in the
material's `baseColorTexture`, `metallicRoughnessTexture` and `normalTexture`.
The second UVs count tiles: metres along and up, divided by the tile's width.
The relief's tangents go by the same UVs.

By the first UVs lie, as on every piece, the sky light (`occlusionTexture`), the
game's live wear, and what weather left: `extras.dynamic.stain` of the material,
`{ "index": <texture> }`, a colour picture. The base colour is multiplied by it
as linear light and divided by 0.8, so that 0.8 (231 of 255) is a clean place,
less is dirt and more is bleached. A program that does not know it shows a clean
wall.

`extras.dynamic.paint` is the colour the tiles were drawn in: another colour for
the material is `baseColorFactor` = the new one divided by this, as with paint.

## Rain

Nothing in a file speaks of rain; how a thing takes it follows from its material.
The scene holds one number, `wet`, from 0 (dry) to 1 (soaked), as `mud` is one,
and a second one for how hard it rains. A game or an AI may set both. The rules
of the page (`viewer/rain.js`, and the parts under `#ifdef WET` in `viewer/glsl.js`
and `viewer/worldgl.js`), for the engine too:

- **What gets wet.** `got = wet x open`. `open` is the share of the rain that gets
  there: it falls a little aslant to all sides (20 degrees) and does not pass a
  roof, a balcony or a pane. A piece alone looks that up in four depth pictures
  from above; in a world the sky light of the point is enough (0.14 dry, 0.40 and
  more open). The lowest 40 cm of a wall get splashes wherever they stand.
- **Porous** is what is rough (0.42 not at all, 0.66 fully), no metal, no glass
  and without lacquer. It gets darker, `base x 0.44 / (1 - 0.56 base)`: about half
  for dark stone, two thirds for pale one. Its roughness goes to 0.35, its
  reflection to that of water under water (0.024). High places of the relief stay
  dry longest and are the first to dry.
- **Film and puddles** are a second shine over it, as lacquer is on a car: index
  1.33, roughness 0.12 for the film and 0.02 for standing water. Puddles stand on
  what is level (within 8 degrees), first in joints and where the relief is low;
  drops make rings in them while it rains.
- **Smooth things** (glass, paint, metal) keep their colour. Drops stand on them,
  and thin lines run down upright ones.
- **Leaves** get darker by a sixth and shine.
- **Time.** All is soaked after ten seconds of rain and dry a minute after it.

## World

One scene of many pieces: a town with its streets, plants and traffic. The page
shows it as its fourth section, the engine loads the same file. It is
`docs/vehicles/data/world.js`: one call, `window.worldData({ ... });`, and what
stands between the brackets is plain JSON. Metres and degrees; y is up, x east,
z south; the middle of the ground is x 0, z 0; north is −z.

```json
{ "name": "Test town", "about": "one line",
  "size": [800, 800], "water": 0.0,
  "ground": { "step": 10, "heights": [2.6, 2.6], "cell": 0.5,
    "paint": [ {"kind": "lawn"}, {"kind": "asphalt", "rect": [-240, -5.6, 240, 5.6]}, {"kind": "sand", "poly": [[-400, 150], [400, 150], [400, 400]]} ] },
  "sets": [ {"id": "test-house", "at": [[-225, null, -19, 0], [31, 2.6, 12.5, 180, 1.05, "#7a1218"]]} ],
  "moving": [ {"id": "taxi", "p": [[-160, 2.63, 0], [0, 2.63, 0]], "speed": 9, "loop": true, "start": 60} ],
  "views": [ {"n": "Main street, morning", "at": [-60, 4.3, 1.9], "to": [40, 4.6, -1], "time": 8.2} ] }
```

| Field | What |
|---|---|
| `size` | width (x) and depth (z) of the ground |
| `water` | height of the water, everywhere the ground lies lower; left out: none |
| `ground.step` | metres between two heights |
| `ground.heights` | `size[0]/step + 1` heights from west to east, then the next row to the south; the first is the north-west corner. Each square is two triangles, cut from its north-west corner to its south-east one; what "stands on the ground" stands on these |
| `ground.paint` | shapes, one over the other, the later on top: a `kind` with `rect` [x0, z0, x1, z1], `poly` [[x, z], …], `circle` [x, z, radius] or `line` [[x, z], …] with `wide`; without a shape: everywhere. `cell` is how fine they are kept (0.5 m when left out) |
| kinds | `lawn` (also `grass`), `meadow`, `field`, `forest`, `earth`, `sand`, `rock`, `gravel`, `paving`, `concrete`, `asphalt`; `none` is a hole, for a piece that brings its own ground |
| `sets` | pieces that stand still: `id` from the library, `at` one entry each: [x, y, z, yaw, scale, colour]. y `null` puts it on the ground. Yaw turns about y: 0 leaves the front looking south (+z), 90 looks east (+x). Scale and colour (`"#rrggbb"`, for the main paint) may be left out |
| `moving` | a way `p` through points, its corners rounded, a `speed` in metres a second, a `start` in metres along it. `loop` closes it. The piece looks along the way; its wheels turn and steer, aircraft lean into the bend, boats rock. Points [x, z] without a height follow the ground |
| `cards` | cards of pieces that are not in the library's list yet, only for tests; may be left out |
| `views` | `n` name, `at` where the eye is, `to` what it looks at, `time` hour of the day (0 to 24), `rain` true, `lens` degrees from top to bottom (55 when left out). `at` with y `null` is a person's eye, 1.7 m above the ground |

The sun rises in the east at 6, stands highest in the south at 13 and sets in the
west at 20. Below that it is evening, then night: windows, street lamps and
headlights are lit.

**Order of what lies on the ground.** The ground gives way to a piece that lies on
exactly its height: a road may lie at the height of the ground under it.

**Light versions.** The page draws no full piece in the world. `viewer/far.py
<id> …` (or `--world`) makes them beside the data: `data/light/<id>.js` with three
steps and `data/light/<id>.near.js` with the finest one. The steps are off by at
most 5 mm, 28 mm, 12 cm and 45 cm; which one is drawn follows from what that is
in pixels (1.3 at most).
