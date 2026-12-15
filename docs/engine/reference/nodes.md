# Nodes

Every node type a graph can hold; see topic `graphs` for the file and the commands. An unlinked input takes its typed-in value or the default. Links convert int → float, float → colour, and float or colour → texture.

## geometry

### `plane`
A flat square grid on the ground (XZ), facing up, centred on the origin.

- in `size`: float (default 2.0, 0.001 to 100000) — Width and depth in metres
- in `subdivisions`: int (default 1, 1 to 1024) — Cells along each side
- out `geometry`: geometry — The result

### `cube`
A box centred on the origin.

- in `size`: vec3 (default [1.0,1.0,1.0]) — Size along X, Y and Z in metres
- out `geometry`: geometry — The result

### `uv_sphere`
A sphere of rings and segments; its UVs wrap so tiling textures meet at the seam.

- in `radius`: float (default 1.0, 0.0001 to 100000) — Radius in metres
- in `segments`: int (default 16, 3 to 512) — Divisions around
- in `rings`: int (default 8, 2 to 256) — Divisions from pole to pole
- out `geometry`: geometry — The result

### `cross_quads`
Two upright crossed cards standing on the origin: grass, plants and other foliage.

- in `width`: float (default 0.5, 0.0001 to 1000) — Card width in metres
- in `height`: float (default 0.5, 0.0001 to 1000) — Card height in metres
- out `geometry`: geometry — The result

### `transform`
Scales, then rotates (X, Y, Z in degrees), then moves geometry.

- in `geometry`: geometry (default link) — Geometry to move
- in `translate`: vec3 (default [0.0,0.0,0.0]) — Move by, in metres
- in `rotate`: vec3 (default [0.0,0.0,0.0]) — Turn about X, Y, Z, in degrees
- in `scale`: vec3 (default [1.0,1.0,1.0]) — Scale along X, Y, Z
- out `geometry`: geometry — The result

### `merge`
Puts up to four geometries into one (they stay separate shells).

- in `a`: geometry (default link) — First
- in `b`: geometry (default link) — Second
- in `c`: geometry (default link) — Third
- in `d`: geometry (default link) — Fourth
- out `geometry`: geometry — The result

### `subdivide`
Splits every face into quads (each n-gon into n), `levels` times. Flat: the shape does not change, it gains detail for displacement.

- in `geometry`: geometry (default link) — Geometry to split
- in `levels`: int (default 1, 0 to 8) — How many times
- out `geometry`: geometry — The result

### `displace`
Moves each point by a height texture read at its UV: (height − midlevel) × strength, along its normal or straight up.

- in `geometry`: geometry (default link) — Geometry to displace
- in `height`: texture (default link) — Height texture (first channel)
- in `strength`: float (default 1.0, -100000 to 100000) — Metres per unit of height
- in `midlevel`: float (default 0.5, -100000 to 100000) — Height that does not move
- in `direction`: text (default "normal", one of normal | up) — Along each point's normal, or along +Y
- out `geometry`: geometry — The result

### `instance`
Places a copy of `instance` on every point: scaled, turned about the normal and (with `align`) stood along it. The copies are real geometry.

- in `points`: points (default link) — Where to place copies
- in `instance`: geometry (default link) — What to place (its origin goes on the point)
- in `align`: bool (default true) — Stand copies along the surface normal
- out `geometry`: geometry — The result

### `terrain`
A ground grid of `size` metres with `resolution` cells a side, raised by `height` metres times the height texture (read edge to edge, without wrapping, so image height maps fit exactly).

- in `height_map`: texture (default link) — Heights in 0–1 (noise or an image)
- in `size`: float (default 100.0, 0.01 to 100000) — Width and depth in metres
- in `resolution`: int (default 128, 1 to 2048) — Cells along each side
- in `height`: float (default 10.0, -100000 to 100000) — Metres at height 1
- out `geometry`: geometry — The ground mesh

## points

### `scatter`
Scatters points on a surface: `density` per square metre (at most `max_points`), kept only where the slope, height and mask allow. Every candidate uses the same random numbers whatever the masks, so changing a mask never moves the other points.

- in `geometry`: geometry (default link) — Surface to scatter on
- in `density`: float (default 1.0, 0 to 1000000) — Points per square metre
- in `max_points`: int (default 100000, 0 to 10000000) — Upper limit
- in `seed`: int (default 0, 0 to 4294967295) — Seed: the same seed gives the same result
- in `slope_min`: float (default 0.0, 0 to 180) — Lowest slope kept, degrees from flat
- in `slope_max`: float (default 180.0, 0 to 180) — Steepest slope kept, degrees
- in `height_min`: float (default -100000.0, -100000 to 100000) — Lowest height kept (Y, metres)
- in `height_max`: float (default 100000.0, -100000 to 100000) — Highest height kept (Y, metres)
- in `mask`: texture (default link) — Keep chance read at the surface UV (white keeps all)
- in `scale_min`: float (default 1.0, 0 to 100000) — Smallest instance scale
- in `scale_max`: float (default 1.0, 0 to 100000) — Largest instance scale
- in `spacing`: float (default 0.0, 0 to 100000) — Least distance between points, metres (0: any)
- out `points`: points — The scattered points

### `randomize`
Seeded variation per point: scale, turn and a push along the normal. Each point's change depends only on its id and the seed.

- in `points`: points (default link) — Points to vary
- in `seed`: int (default 0, 0 to 4294967295) — Seed: the same seed gives the same result
- in `scale`: float (default 0.2, 0 to 1) — Scale varies by up to this share either way
- in `rotation`: float (default 180.0, 0 to 180) — Turn varies by up to this many degrees either way
- in `offset`: float (default 0.0, 0 to 100000) — Push along the normal by up to this many metres either way
- out `points`: points — The varied points

## texture

### `noise`
Fractal gradient noise in 0–1 (grey). Tiles seamlessly.

- in `size`: int (default 256, 1 to 4096) — Texture size in pixels (square)
- in `scale`: float (default 4.0, 1 to 1024) — Features across the texture (whole number)
- in `octaves`: int (default 4, 1 to 12) — Layers of finer detail
- in `roughness`: float (default 0.5, 0 to 1) — How strong each finer layer is
- in `seed`: int (default 0, 0 to 4294967295) — Seed: the same seed gives the same result
- out `texture`: texture — The result

### `voronoi`
Distance to the nearest random cell point (0 at the point, about 1 between): stones, cells, cracks.

- in `size`: int (default 256, 1 to 4096) — Texture size in pixels (square)
- in `scale`: float (default 8.0, 1 to 1024) — Cells across the texture
- in `seed`: int (default 0, 0 to 4294967295) — Seed: the same seed gives the same result
- out `texture`: texture — The result

### `gradient`
A ramp from 0 to 1: along U, along V, from the centre out, or a band across V (1 in the middle: paths, rivers).

- in `size`: int (default 256, 1 to 4096) — Texture size in pixels (square)
- in `shape`: text (default "u", one of u | v | radial | band) — Which ramp
- in `width`: float (default 0.2, 0 to 1) — Band width (band only)
- out `texture`: texture — The result

### `image`
A PNG or JPEG file (path relative to the game project, or to the graph's folder outside one). 16-bit greys keep their precision for height maps.

- in `path`: text (default "") — Image file
- in `srgb`: bool (default false) — A colour picture: turn its sRGB colours into linear ones (leave off for heights and masks)
- out `texture`: texture — The result

### `blend`
Blends `b` over `a` by `factor` (a number or a mask texture) with a blend mode.

- in `a`: texture (default link) — Below
- in `b`: texture (default link) — On top
- in `factor`: texture (default link) — How much of `b` (white: all)
- in `mode`: text (default "mix", one of mix | multiply | add | subtract | screen | overlay | max | min) — How they combine
- out `texture`: texture — The result

### `levels`
Maps `in_min`–`in_max` onto `out_min`–`out_max` (clamped), with a gamma in between.

- in `texture`: texture (default link) — Input
- in `in_min`: float (default 0.0, -100000 to 100000) — Input black
- in `in_max`: float (default 1.0, -100000 to 100000) — Input white
- in `gamma`: float (default 1.0, 0.01 to 100) — Midtone curve
- in `out_min`: float (default 0.0, -100000 to 100000) — Output black
- in `out_max`: float (default 1.0, -100000 to 100000) — Output white
- out `texture`: texture — The result

### `mask`
A soft threshold: 0 below `low`, 1 above `high`, smooth in between.

- in `texture`: texture (default link) — Input (first channel)
- in `low`: float (default 0.4, -100000 to 100000) — Where the mask starts
- in `high`: float (default 0.6, -100000 to 100000) — Where it is full
- out `texture`: texture — The result

### `invert`
1 − value on the colour channels.

- in `texture`: texture (default link) — Input
- out `texture`: texture — The result

### `color_ramp`
Colours a grey texture: 0 becomes `low`, 1 becomes `high`.

- in `texture`: texture (default link) — Grey input
- in `low`: color (default [0.0,0.0,0.0,1.0]) — Colour at 0
- in `high`: color (default [1.0,1.0,1.0,1.0]) — Colour at 1
- out `texture`: texture — The result

### `normal_from_height`
A tangent-space normal map (RGB in 0–1) from a height texture.

- in `height`: texture (default link) — Height (first channel)
- in `strength`: float (default 1.0, 0 to 1000) — Steepness
- out `texture`: texture — The result

### `slope`
Slope of a height texture as a grey mask: 0 flat, 1 at `max_degrees` or steeper. `height_scale` is metres per unit of height over the texture's width in metres (`extent`).

- in `height`: texture (default link) — Height (first channel)
- in `height_scale`: float (default 1.0, 0 to 100000) — Metres per unit of height
- in `extent`: float (default 1.0, 0.001 to 100000) — Width the texture covers, metres
- in `max_degrees`: float (default 45.0, 0.1 to 90) — Slope that gives 1
- in `wrap`: bool (default true) — The texture tiles; off for height-map images, whose edges do not meet
- out `texture`: texture — The result

## material

### `material`
A PBR material from channels. Unlinked channels are flat: grey 0.8 colour, roughness 0.5, metallic 0, height 0.5. The normal comes from the height when not linked.

- in `base_color`: texture (default link) — Colour
- in `roughness`: texture (default link) — Roughness
- in `metallic`: texture (default link) — Metalness
- in `height`: texture (default link) — Height
- in `normal`: texture (default link) — Normal map
- in `normal_strength`: float (default 1.0, 0 to 1000) — Steepness of the normal made from height
- out `material`: material — The material

### `layer`
One layer of a layer stack: `fill` over `base` through `mask` × `opacity`, per channel with `mode`. `channels` is `all` or a comma list (base_color, roughness, metallic, height, normal). Chain layers to make a stack.

- in `base`: material (default link) — What is below
- in `fill`: material (default link) — This layer's material
- in `mask`: texture (default link) — Where it shows (white: everywhere)
- in `opacity`: float (default 1.0, 0 to 1) — How much it shows
- in `mode`: text (default "mix", one of mix | multiply | add | subtract | screen | overlay | max | min | height) — How it combines
- in `channels`: text (default "all") — Which channels it changes
- in `contrast`: float (default 8.0, 0 to 1000) — Sharpness of the height mode's edge
- out `material`: material — The material with this layer on top

## output

### `output`
The graph's result: the geometry and the material on it.

- in `geometry`: geometry (default link) — The finished mesh
- in `material`: material (default link) — Its material
