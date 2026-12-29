# Vehicle files: what every vehicle `.glb` keeps to

The same for every maker, so that the viewer (`docs/vehicles/index.html`), the engine and any other glTF program show
them alike.

## File

- glTF 2.0 binary (`.glb`), one file per vehicle, textures inside it (PNG or JPEG).
- Metres, +Y up, the vehicle's front towards **+Z**, its left side at **+X**. Middle of the vehicle at x = 0, tyres
  standing on y = 0.
- True size: a sedan is about 4.8 m long.
- 60,000 to 400,000 triangles.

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
"extras": { "bhippi": { "surface": "paint", "flakes": 0.7, "flake_size_mm": 0.35, "wear_uv": 1.0 } }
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

## Texture coordinates

- `TEXCOORD_0` of outer surfaces (paint, glass, trim) is a **unique unwrap**: no two places share a texel once it is
  multiplied by `wear_uv`, because mud and scratches are painted into that map while the game runs. All of the
  vehicle shares the one 0 to 1 square.
- The `occlusionTexture`, when there is one, uses the same map: red is how much sky light reaches the place, green how
  exposed an edge is (0 flat, 1 sharp edge, where paint chips first), blue how much mud the wheels throw there.
