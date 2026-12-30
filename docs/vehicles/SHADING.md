# Car paint and live wear: one model for the engine and the viewer

`crates/bhippi-engine/src/render/` (WGSL) and `docs/vehicles/viewer.js` (GLSL) do the same sums. Change both together.

## Car paint, from the outside in

1. **Clear coat**: smooth lacquer, index of refraction 1.5, so `F0 = ((ior - 1) / (ior + 1))^2 = 0.04`, roughness 0.02 to
   0.08, with a very fine waviness (orange peel). It reflects the surroundings like a dark mirror and takes its share of
   the light away from everything below: `below *= (1 - F(view)) * (1 - F(light))`.
2. **Flakes**: aluminium platelets, `F0 = (0.91, 0.92, 0.92)` times the paint's colour, 0.2 to 0.5 mm, each tilted up to
   about 15 degrees off the surface. Near by each is a spark of its own; far away they add up to a broad metallic shine
   (roughness about 0.4). The cell grid is on the object's own place in metres, on the axis it faces most; when a cell
   gets smaller than a pixel the next grid (twice as big) takes over and the sparks get weaker, so nothing shimmers.
3. **Colour**: pigment, scattering evenly.

`flakes` 0 is a solid colour under lacquer; 1 is all flake.

## Wear

Two things say how worn a place is, and they add up:

- **Levels** (four numbers, 0 to 1, for the whole vehicle): `mud`, `dust`, `scratches`, `water`.
- **The wear map** (one picture for each vehicle, painted while the game runs, at `uv * wear_uv`): red mud, green dust,
  blue scratches, alpha dents.

Two pictures say where wear goes first:

- **The guide** (the vehicle's `occlusionTexture`): red sky light, green edges, blue mud thrown by the wheels.
- **The detail** (one tiling picture, the same for all, made by code): red mud clumps, green fine grain, blue scratches
  (the value is how soon a place is scratched), alpha drops. Sampled by the object's place in metres on the axis it
  faces most, so that it does not stretch.

| Layer | How much | What it looks like |
|---|---|---|
| Scratches | `s = map.b + scratches * (0.25 + edge)`; a place is scratched where `detail.b > 1 - s` | light: only the clear coat is dull there; deeper: pale primer; deepest: bare steel `F0 (0.56, 0.57, 0.58)`, roughness 0.35. Edges chip first |
| Dents | `map.a`, up to 6 cm deep | the vertices move in, and the normal follows the slope of the map |
| Dust | `map.g + dust * (0.35 + 0.65 * facing up)`, times the grain | colour (0.42, 0.36, 0.29) laid over; the clear coat gets dull (`coat *= 1 - 0.9 d`), roughness goes to 0.9 |
| Mud | `a = map.r + mud * (0.2 + 1.5 * guide.b)`; there is mud where `a > 1 - clump` | thick, with its own normal from the clump heights; dry (0.28, 0.20, 0.13) roughness 0.95, wet (0.10, 0.065, 0.04) roughness 0.35; it hides coat, flakes and glass |
| Water | `water` | a film of index 1.333 darkens mud and dust and makes them shine; drops stand on paint and glass and run down |

Mud hides what is under it, so it comes last but for water. Surfaces take only what `CONTRACT.md` lists for them.

## Marks

What happens in the game puts marks into the wear map. A mark is a place on the vehicle (its own coordinates), a radius
and a strength:

| Mark | Shape in the map |
|---|---|
| `mud` | a splash: a blob with a ragged edge and drops round it; adds to red |
| `dust` | a soft cloud; adds to green |
| `scratch` | from one place to another, in fine parallel lines; the higher value stays in blue |
| `dent` | a round hollow, deepest in the middle; the higher value stays in alpha |
| `wash` | takes mud and dust away |

They are drawn by the graphics card: the mesh is laid out flat by its `uv * wear_uv`, and every texel knows its place on
the vehicle, so a mark crosses seams as if they were not there.
