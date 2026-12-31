//! `engine_docs` (G2.18): the engine's reference for agents, made from the
//! engine itself (schemas, the script API) so it cannot drift from the code.

use bhippi_engine::files::{FileKind, schema};
use schemars::SchemaGenerator;
use schemars::generate::SchemaSettings;
use serde_json::Value;

const FILES: &str = "\
# Project files

game.json                 name, dimension (2d/3d), start_scene, targets, quality, input actions
plan.json, PLAN.md        the plan ledger (write with game_plan_write; PLAN.md is generated)
scenes/*.scene.json       entities in tree order: { id, name, parent?, components { name: value } }
prefabs/*.prefab.json     reusable entity trees: one root, plain entities. A scene entity
                          { id, name, prefab: \"prefabs/x.prefab.json\" } is an instance; its components
                          hold only what differs on the root, overrides: { \"<id in the prefab>\": { … } } the rest
scripts/*.ts              TypeScript behaviours: export onStart(state) / onUpdate(state, dt). They import each other
                          (import { lap } from \"./track\"), .js libraries and .json data; an imported file is shared
ui/hud.ui.json            the HUD: anchored panels, text, images, buttons; with \"screen\": [1920, 1080] it is laid out
                          for that size and fits every window; \"font\": \"assets/fonts/<family>\" and \"font_weight\" set
                          a text's font (font_find finds one and puts it there); scripts use engine.ui.setText(id, text),
                          engine.ui.setVisible(id, bool), engine.ui.clicked(id); a button's on_click
                          \"scripts/<file>.ts#<fn>\" calls that export with the script's state
materials/*.material.json surface looks
graphs/*.graph.json       node graphs: meshes, scatter, textures, materials (topic `graphs`)
assets/                   pictures, models, sounds (lowercase-hyphenated names)
tests/*.test.ts           acceptance tests (locked once the user approves them)
docs/                     one page per system you touch

Other folders at the root (tools/, build/, source art) are yours: they do not stop the game, and an
export takes from them only what the game names.
Names: lowercase, hyphenated, no spaces. Every file has a version and validates (game_validate).";

/// Topic `tests`. Its example is checked by a test.
const TESTS: &str = r#"# Tests (tests/<name>.test.ts)

A test loads the saved start scene, runs a number of fixed steps (60 a second) with the inputs it
names, then calls check(). Run one with game_test. Scripts' API (engine.*) works in check().

```ts
// Pressing right moves the player to the right.
export const frames = 120;                                        // how many steps to run
export const inputs = [{ frame: 10, action: "move_x", value: 1 }]; // optional; actions of game.json

export function check(): true | string {
  const p = engine.find("player");                                 // an entity by name
  const t = p === undefined ? undefined : engine.get(p, "transform");
  if (!t) return "no player";
  return t.translation[0] > 1 ? true : `the player is at x ${t.translation[0].toFixed(2)}`;
}
```

- check() returns true, or a sentence that says what was wrong with the numbers seen.
- A test of input must fail when run with no input (game_test no_input: true), else it proves nothing.
- A scene with no controls (a camera drift, a flickering light) has no inputs: compare with the
  values the scene starts with.
- Write them before the phase; once the user approves them they are locked. plan.json names each in
  phases[].tests[].file."#;

const RECIPES: &str = "\
# Recipes

Player that walks (3D): an entity with transform, mesh (capsule), rigid-body { kind: kinematic },
  collider { shape: { type: capsule, half_height: 0.5, radius: 0.25 } } and character {};
  a script reads engine.input(\"move_x\") / (\"move_z\") and sets the character's intent.
Platformer (2D): sprite + collider-2d + character-2d { mode: platformer }; a tilemap with solid tiles
  gives the level its floors (colliders are built for you).
Coin pickup: a sensor collider (sensor: true); in a script, when the player is near, despawn the coin
  and add to the score; show it with engine.ui.setText(\"score\", `Coins: ${n}`) on a HUD text widget.
Sounds: spawn an entity with audio-source { sound: \"assets/coin.ogg\", despawn_when_done: true }.
Explosion: an entity with emitter (start from the explosion preset values).
Check behaviour: game_run with inputs at frames and watch the entities that should change; the same
  run with no input must not pass (that proves the test checks real behaviour).";

/// Topic `animation`. Its scene is run by a test.
const ANIMATION: &str = "\
# Animated characters (3D)

A .glb with a skeleton and clips moves when its entity has an `animation` component. asset_inspect
lists the file's clips, bones and blend shapes; game_validate names a clip, shape or bone the model
does not have (unknown_clip, unknown_shape, unknown_bone).

The hero plays `idle`; what it holds hangs under an entity with a `socket`, which follows the bone:
```scene
{ \"version\": 1, \"entities\": [
  { \"id\": 1, \"name\": \"hero\", \"components\": {
    \"transform\": {}, \"mesh\": { \"model\": \"assets/models/hero.glb\" }, \"animation\": { \"clip\": \"idle\" } } },
  { \"id\": 2, \"name\": \"right hand\", \"parent\": 1, \"components\": { \"socket\": { \"bone\": \"hand_r\" } } },
  { \"id\": 3, \"name\": \"lamp\", \"parent\": 2, \"components\": {
    \"transform\": { \"scale\": [0.1, 0.1, 0.1] }, \"mesh\": { \"primitive\": \"cube\" } } } ] }
```
A script switches clips by setting the name; the old one fades out over `fade` seconds. Set it every
frame if that is simpler: the same name changes nothing.
```script
export function onUpdate(state, dt) {
  const hero = engine.find(\"hero\");
  const walking = engine.input(\"move_x\") !== 0;
  const now = engine.get(hero, \"animation\");
  engine.set(hero, \"animation\", { ...now, clip: walking ? \"walk\" : \"idle\" });
}
```
- One-off moves (jump, hit): looping false; when `finished` is true, set the next clip.
- The same clip again from its start: time 0.   Faces: shapes { \"smile\": 0.6 }.
- Match `speed` to how fast the character moves, or the feet slide.
- The collider does not bend with the pose: use one capsule for the whole character.";

/// Topic `graphs`: the file, the commands, and the order of work.
const GRAPHS: &str = "\
# Node graphs

A `*.graph.json` describes an asset as nodes: mesh, placement and material are its outputs, computed
again when an input changes, so every step stays editable. Edit it with graph_run (a list of commands,
all or none) and look with graph_inspect (numbers and a picture; `node` shows one node). Node types and
their inputs: topic `nodes`, or a node's name.

{ \"format\": \"bhippi-graph\", \"version\": 1, \"seed\": 0,
  \"nodes\": [ { \"id\": \"ground\", \"kind\": \"plane\", \"params\": { \"size\": 10 }, \"pos\": [0, 0] } ],
  \"links\": [ { \"from\": \"ground.geometry\", \"to\": \"out.geometry\" } ],
  \"exposed\": [], \"output\": \"out\" }

Commands (`node.socket` names a link's end):
  { op: graph_add_node, kind, id?, pos? }      { op: graph_remove_node, node }
  { op: graph_connect, from, to }              { op: graph_disconnect, to }
  { op: graph_set_param, node, input, value }  value null goes back to the default
  { op: graph_expose_param, node, input, name }
  { op: graph_move_node, node, pos }           { op: graph_set_output, node }
  { op: graph_set_seed, seed }                 one number varies everything random

Units are metres, Y is up. Colours are linear RGBA, 0 to 1. Image paths start at the project's root.

Work in this order: large forms (plane or terrain, subdivide, displace), small stones, then big stones
(scatter, randomize, instance; keep paths clear with a mask), then material (color_ramp, material,
layer), then foliage (scatter with slope_max and height limits; instance of cross_quads).
`recipe: ground` and `recipe: terrain` in graph_run start from a finished example.
A layer stack is a chain of `layer` nodes: base at the bottom, each layer's fill and mask linked in.";

/// Topic `modelling`: the files, the order of work, a worked prop. The
/// command list is added from the commands themselves.
const MODELLING: &str = "\
# Modelling 3D assets

An asset is assets/models/<name>.model.txt, a list of commands; model_run edits it and writes
<name>.glb beside it, which scenes use: mesh { model: assets/models/<name>.glb }.
Rig after finishing geometry. Use bone with consecutive indices from 0. Repeat an index to move or rename it. Set parent=0 for a root or parent=1 for the first bone. Use single-word labels. Adding or moving bones clears weights. Run bind_weights before painting or exporting. Example after modelling a symmetric body:
bone index=0 label=spine parent=0 head=[0,0,0.9] tail=[0,0,1.5]
bone index=1 label=arm.L parent=1 head=[0.2,0,1.5] tail=[0.6,0,1.5]
mirror_bone index=1 label=arm.R parent=1
bind_weights
Paint by vertex id with paint_weight, smooth_weights or mirror_weights. For a selection use one undoable stroke:
weight_paint vertices=[0,1] index=0 delta=0.25
weight_smooth vertices=[0,1]
weight_mirror vertices=[0,1]
Mirror from the selected side to the opposite X vertices. Bone endpoints must reflect exactly. Vertex positions allow floating-point rounding.
A humanoid in one line: humanoid joints=[14 points: hips, spine, chest, neck, head, head_end, then the left (+X) shoulder, elbow, wrist, hand_end, hip, knee, ankle, toe] makes 19 bones (Hips, Spine, Chest, Neck, Head, Shoulder/UpperArm/LowerArm/Hand/UpperLeg/LowerLeg/Foot .L and .R) and IK chains ArmIK.L/.R and LegIK.L/.R; then bind_weights.
Pose and drive it (bones by index from 0; chains by index; constraints and shape keys by label):
pose_bone index=1 rotation=[0,0,30]
ik_chain index=0 label=arm tip=2 length=2 target=[0.6,0,1.2] pole=[0.4,0.3,1.4]
ik_target index=0 target=[0.5,0.1,1.1]
ik_switch index=0 ik=0
copy_rotation label=c bone=3 from=1 / copy_location label=c bone=3 from=1 / look_at label=aim bone=4 to=2
limit_rotation label=elbow bone=2 min=[-10,0,-150] max=[10,0,0] / remove_constraint label=aim
shape_key label=smile value=0.5 then shape_key_move label=smile vertices=[0,1] by=[0,0,0.01]
ik_switch keeps every joint where it is (FK takes the solved rotations; IK takes the tip's place as target). Constraints run after IK, each after those that move its bone or what it reads; a loop is refused by name. Shape keys and bones lock the faces, and shape keys export as glTF morph targets.

Units are metres. While modelling Z is up, the ground is z = 0 and the front faces -Y. (The .glb is Y up.)

Work in this order, looking at the picture after each call:
1. Size first. Know the real size (a chair is 0.45 m to the seat, 0.9 m in all) and write it in the
   plan: content { name, kind, source: make, file, size_m: [across, up, deep], triangles }.
2. Block out with whole parts: box, cylinder, pipe, lathe, sphere. Stand it on z = 0, centred on x = y = 0.
3. `union` parts that poke into each other, so no faces hide inside. Let them overlap by a few
   millimetres: parts that only touch do not join.
4. Shape: cut_box and cut_cylinder for holes and notches, extrude and inset for panels, bevel for edges
   that catch light. Get ids from asset_inspect { faces: \"+z\" }.
5. Check with asset_render { turnaround: true } and picture_compare against the reference.

Modifier stack (non-destructive, like Blender's): modifier_<name> at=<n> … adds a modifier at the
stack's end (at = its length) or changes the one at n; modifier_switch, modifier_move, modifier_remove
and modifier_apply arrange it. The commands' mesh stays the editable cage; the .glb, the pictures and
`result` in the answer show what the stack makes. Example: modifier_subdivision at=0 levels=2.
add_part brings whole points and faces in at once (join); set_shape replaces the whole mesh.

Ids: adding a part, moving, turning and scaling keep every id, and new_faces names the new part.
Commands that rebuild the mesh (extrude, bevel, cuts, union, mirror, …) renumber: look again before
using ids. keep_steps: n goes back to step n.

A chair, whole (model_run, 0.45 x 0.94 x 0.45 m):
```model
cylinder position=[0.19, 0.19, 0.22] radius=0.02 depth=0.44 segments=12
mirror axis=x merge=0.0001
mirror axis=y merge=0.0001
box position=[0, 0, 0.45] size=[0.45, 0.45, 0.04]
box position=[-0.19, 0.2, 0.69] size=[0.035, 0.03, 0.5]
box position=[0.19, 0.2, 0.69] size=[0.035, 0.03, 0.5]
box position=[0, 0.2, 0.88] size=[0.41, 0.025, 0.1]
box position=[0, 0.2, 0.7] size=[0.41, 0.02, 0.06]
union
```

What the checks say, and the fix:
- hole: an open border. `fill edge=…` closes it; or it is a sheet (leaf, cloth): say open: true in the plan.
- flipped_face: a face looks inwards. `flip` turns the whole mesh; a part mirrored by scale_faces
  with one negative factor is inside out.
- poking_through, self_intersection: parts cross. Use union, or move them apart.
- zero_area_face: corners in one place. merge_by_distance distance=0.0001.
- stray_vertex: remove_vertex.
- wrong_scale: 1 unit is 1 m. scale_faces every face, or redo the sizes.
- pivot_off_ground: the lowest point is not at z = 0. move_faces every face by the difference; things that
  hang or spin: pivot: any or center in the plan.
- over_budget: fewer segments, or no subdivide.

Commands (one a line; lists are flat):
";

/// Topic `texturing`.
const TEXTURING: &str = "\
# Texturing 3D assets

<name>.paint.txt beside the model is a list of commands; paint_run edits it and puts the maps into
<name>.glb. It runs again when the mesh changes, so paint follows the model.

Order: uv_unwrap, then bake (smart masks read it), then layers from the base up. Each layer has a
colour, roughness, metallic; a mask says where it shows. Colours are display (sRGB), 0 to 1. Real surfaces are not one flat
value: vary colour and roughness with a grunge mask, wear edges, gather dirt in corners.
Metal is metallic=1 or 0, never between; nothing is pure black or white.

Every recipe starts with:
```start
uv_unwrap resolution=1024
bake resolution=512 curvature_radius=0.006
```
curvature_radius is how wide worn edges are, in metres: 3 to 8 mm on furniture and tools, 2 to 5 cm on
buildings and rocks. Left out it is 2.5 % of the model, which covers thin parts whole.
Metal, painted and worn (the bare metal shows at the edges):
```metal
layer_add_fill name=paint base_color=[0.16, 0.3, 0.42] roughness=0.45
layer_add_fill name=faded base_color=[0.22, 0.36, 0.47] roughness=0.6
mask_generator layer=faded kind=grunge amount=0.45 softness=0.4 scale=5
layer_add_fill name=bare base_color=[0.66, 0.65, 0.63] metallic=1 roughness=0.32
mask_generator layer=bare kind=edge_wear amount=0.45 noise_scale=24 noise_strength=0.5
layer_add_fill name=grime base_color=[0.1, 0.08, 0.06] roughness=0.9
mask_generator layer=grime kind=dirt amount=0.3 softness=0.3
```
Wood, oiled (worn paler at the edges):
```wood
layer_add_fill name=wood base_color=[0.45, 0.28, 0.16] roughness=0.55
layer_add_fill name=dark base_color=[0.33, 0.19, 0.1] roughness=0.65
mask_generator layer=dark kind=grunge amount=0.5 softness=0.45 scale=9
layer_add_fill name=worn base_color=[0.64, 0.46, 0.3] roughness=0.7
mask_generator layer=worn kind=edge_wear amount=0.4 noise_scale=20 noise_strength=0.4
layer_add_fill name=crevices base_color=[0.14, 0.08, 0.05] roughness=0.85
mask_generator layer=crevices kind=dirt amount=0.35 softness=0.3
```
Stone, with dust on top:
```stone
layer_add_fill name=stone base_color=[0.46, 0.44, 0.41] roughness=0.88
layer_add_fill name=patches base_color=[0.35, 0.34, 0.33] roughness=0.95
mask_generator layer=patches kind=grunge amount=0.5 softness=0.35 scale=7
layer_add_fill name=chipped base_color=[0.62, 0.6, 0.56] roughness=0.8
mask_generator layer=chipped kind=edge_wear amount=0.5 noise_scale=14 noise_strength=0.6
layer_add_fill name=dust base_color=[0.6, 0.56, 0.48] roughness=1
mask_generator layer=dust kind=dust amount=0.35 softness=0.4
```
Fabric (no shine, faded where it is rubbed):
```fabric
layer_add_fill name=cloth base_color=[0.3, 0.12, 0.14] roughness=0.95
layer_add_fill name=faded base_color=[0.4, 0.2, 0.2] roughness=1
mask_generator layer=faded kind=grunge amount=0.5 softness=0.5 scale=12
layer_add_fill name=rubbed base_color=[0.5, 0.3, 0.29] roughness=1
mask_generator layer=rubbed kind=edge_wear amount=0.35 softness=0.3
layer_add_fill name=folds base_color=[0.16, 0.06, 0.08] roughness=1
mask_generator layer=folds kind=dirt amount=0.4 softness=0.4
```
Skin (soft red where it is thin, darker in folds):
```skin
layer_add_fill name=skin base_color=[0.74, 0.54, 0.44] roughness=0.5
layer_add_fill name=blotches base_color=[0.7, 0.45, 0.37] roughness=0.55
mask_generator layer=blotches kind=grunge amount=0.45 softness=0.5 scale=6
layer_add_fill name=thin base_color=[0.8, 0.4, 0.33] roughness=0.45
mask_generator layer=thin kind=thickness level=0.2 softness=0.3
layer_set layer=thin opacity=0.4
layer_add_fill name=folds base_color=[0.5, 0.29, 0.23] roughness=0.6
mask_generator layer=folds kind=dirt amount=0.35 softness=0.4
```
Or start from a finished material: material_apply name=rusty_iron (also worn_plastic, dusty_stone, polished_gold, rubber).

Messages and fixes:
- no_bake: a mask needs `bake` earlier in the list. Changing UVs clears the bake: bake again after it.
- overlapping_uvs: uv_unwrap again. Stretch over 2: lower angle_limit, or give seams.
- texels_per_metre far apart, or under 256 on a hero prop: raise resolution, or give texel_density.
- Dust on the sides or under it: `up` is [0, 1, 0], Y up like the .glb.

Commands (parameters in round brackets may be left out):
";

/// Topic `drawing`. Its examples are run by a test.
const DRAWING: &str = "\
# Drawing 2D art

hero.draw.txt is a list of commands; draw_run edits it and writes hero.png beside it (the frames or
tiles in one sheet), hero.sheet.json (grid and clips) and, for vector pictures, hero.svg.
The list is plain text, one command a line, # for notes: long ones are quicker written and changed as
a file with your own tools; then call draw_run with `file` alone.
The answer's `use` holds the sprite, sprite-animation or tilemap component for a scene.

x runs right, y runs down, from [0, 0] at the top left corner. Frames and cells count from 0.
Sizes that work: characters 16 to 64 pixels, tiles 16 or 32, icons as vector on a canvas of 64.

Order for a sprite: canvas, palette (8 to 16 colours), the outline of the body as big shapes, then
light from the top left (one lighter, one darker colour), then details with `pixels`, then outline.
Keep parts that move on their own layer: copy the frame, then `move` that layer.
A sprite of two frames with a clip:
```sprite
canvas size=[16, 16]
palette colors=[#1b1420, #7a3b2e, #c8643c, #f0b060, #2f6b66, #58a08c, #f7e8c8]
color_define name=k color=p0
color_define name=s color=p6
color_define name=t color=p4
color_define name=l color=p5
layer_add name=body
rect at=[5, 7] size=[6, 5] color=p2
rect at=[5, 7] size=[2, 5] color=p3
rect at=[5, 11] size=[6, 1] color=p1
layer_add name=head
pixels at=[4, 2] rows=.tttttt./tllttttt/tsssssst/.sksksst/.sssssss/..sssss.
layer_add name=legs under=body
rect at=[5, 12] size=[2, 3] color=p1
rect at=[9, 12] size=[2, 3] color=p1
outline color=p0 layer=legs
outline color=p0 layer=body
outline color=p0 layer=head
frame_add copy=0
move by=[0, 1] layer=head
move by=[0, 1] layer=body
clip name=idle from=0 to=1 fps=3
```
Walking: 4 to 8 frames; the feet pass on the same lowest row, the body rises one pixel when they pass.

Ground tiles: draw the inner tile and what lies on its open top side (grass) in the top left corner of
two layers; `autotile` turns them into all 16 tiles, and draw_run's `map` gives the tilemap:
```ground
canvas size=[64, 64]
palette colors=[#3b2a24, #5a3d2e, #7b5638, #2f5d3a, #4f8f46, #8cc252]
rect at=[0, 0] size=[16, 16] color=p1
speckle color=p0 amount=0.12 seed=3
speckle color=p2 amount=0.1 seed=8
layer_add name=grass
rect at=[0, 0] size=[16, 3] color=p4
line points=[0, 0, 15, 0] color=p5
dots points=[1, 3, 2, 3, 5, 3, 6, 3, 6, 4, 10, 3, 13, 3, 14, 3, 14, 4] color=p4
dots points=[1, 4, 5, 4, 10, 4, 13, 4] color=p3
layer_add name=tiles
autotile base=main edge=grass
```
A tile that lies next to its own copies should have a seam near 0; `move by=[8, 8] wrap=true` brings
its borders to the middle, where they can be drawn over.

Smooth and exact: kind=vector (shapes, sharp at any size) or kind=paint (pixels with soft edges, for
paintings and photos). circle, arc, curve (goes through every point), path and text land where you
say. Read places off the picture instead of guessing: the answer has rulers; `area` enlarges a part,
`grid` draws lines, `frames` shows several beside each other. After another picture: `reference file=…` shows it under the drawing and never
gets into the result; the answer then tells how many pixels the outlines are off, for each layer. For
the exact outline of a thing in a picture, picture_trace gives a `path` to use here.

A figure that moves: one layer for each part, drawn at rest. `part` gives it a joint and what it hangs
on; `pose` or `poses` turn it, and the frames between are filled in. Nothing comes off when the joint
lies on both parts. Here an arm waves and the hand follows; `reach` brings a tip to a place instead:
```figure
canvas size=[256, 256] kind=vector
layer_add name=body
rect at=[100, 104] size=[56, 92] radius=22 color=#3a5a9c stroke=#1d2b53 width=3
layer_add name=head
circle center=[128, 72] radius=28 color=#f2c9a0 stroke=#1d2b53 width=3
layer_add name=arm
curve points=[150, 118, 172, 130, 190, 146] stroke=#1d2b53 width=20
curve points=[150, 118, 172, 130, 190, 146] stroke=#5c93d1 width=14
layer_add name=forearm
line points=[190, 146, 214, 120] color=#1d2b53 width=17
line points=[190, 146, 214, 120] color=#f2c9a0 width=11
part layer=arm joint=[150, 118] on=body tip=[190, 146]
part layer=forearm joint=[190, 146] on=arm tip=[214, 120]
frame_add count=11 copy=0
poses layer=arm turns=[0, -30, -34, 0]
poses layer=forearm turns=[0, -20, 35, -20, 35, 0]
part layer=head joint=[128, 100] on=body
poses layer=head turns=[0, -5, 0]
clip name=wave from=0 to=11 fps=12
```
`export` writes a picture at any `scale`, or each frame as its own .png, such as poses for a picture
maker. Two layers for a cel look: the flat colour, and a shadow with layer_set blend=multiply.

A figure that lives. `inside` keeps a layer within others and moves it with them: an iris in an eye, a
tongue in a mouth. `widths` makes a pen line that swells and thins out. `shadow` throws the outline of
layers onto another one. `morph` turns a layer's shapes into those of a second layer, drawn with the
same commands and other numbers. `copy` with `mirror` is the other eye, its movement too; a shape with
`mirror` is both halves of a collar. `swing` comes last: hair, tails and ear-rings follow late and
spring back. What does the same takes one line: layer=[eye, lash]. A layer with nothing on it can be a
part that carries others: hang eyes, nose and mouth on it, and the whole face looks up. Movements at
uneven times: frames=[0, 9, 11, 12] says where each value goes; the way between them is smooth:
```face
canvas size=[256, 256] kind=vector
layer_add name=face
path d=\"M 60 120 C 58 172 78 214 128 222 C 178 214 198 172 196 120 C 194 48 62 48 60 120 Z\" color=#ffe9dc to=#ffd9c4 stroke=#5a3434 width=3
layer_add name=eye
path d=\"M 142 138 C 146 108 178 104 188 130 C 186 160 152 162 142 138 Z\" color=#ffffff
layer_add name=eye_shut
path d=\"M 144 146 C 152 132 176 130 187 146 C 176 133 152 135 144 146 Z\" color=#ffffff
layer_add name=iris inside=eye
ellipse center=[165, 136] radius=[13, 19] color=#6b3a1e to=#d08a48
ellipse center=[165, 137] radius=[6, 9] color=#1e0d08
circle center=[160, 127] radius=5 color=#ffffff
layer_add name=lash
path d=\"M 139 141 C 146 105 178 102 193 126\" stroke=#1a1216 widths=[1, 5, 6, 1.5]
layer_add name=lash_shut
path d=\"M 141 148 C 152 130 176 128 193 149\" stroke=#1a1216 widths=[1, 5, 5, 1.5]
layer_add name=mouth
path d=\"M 104 180 C 116 188 140 188 152 180 C 140 190 116 190 104 180 Z\" color=#7c2431 stroke=#4a1d26 width=2.5
layer_add name=mouth_open
path d=\"M 100 174 C 114 180 142 180 156 174 C 156 220 100 220 100 174 Z\" color=#7c2431 stroke=#4a1d26 width=2.5
layer_add name=tongue inside=mouth
ellipse center=[128, 211] radius=[17, 10] color=#e66b73
layer_add name=fringe
path d=\"M 54 134 C 44 40 212 40 202 134 C 198 112 188 98 176 90 C 172 104 162 114 148 120 C 150 108 148 98 142 90 C 128 112 104 122 84 122 C 90 112 92 104 90 96 C 74 104 60 118 54 134 Z\" color=#3b4a7a to=#28335a stroke=#141a33 width=3
path d=\"M 78 82 C 104 64 150 64 178 82 C 150 74 104 74 78 82 Z\" color=#7f92cf inside=true
shadow name=shade of=fringe color=#eeb09a by=[3, 9] inside=face under=eye
part layer=face joint=[128, 222]
part layer=eye joint=[165, 134] on=face
part layer=lash joint=[165, 134] on=face
part layer=mouth joint=[128, 182] on=face
part layer=fringe joint=[128, 60] tip=[128, 122] on=face
frame_add count=11 copy=0
morph layer=[eye, lash] to=[eye_shut, lash_shut] amounts=[0, 1, 1, 0] frames=[0, 3, 8, 11]
morph layer=mouth to=mouth_open amounts=[0, 1, 0.1, 1, 0.1, 0.7, 0]
layer_add name=eye_2 copy=eye mirror=true under=fringe
layer_add name=iris_2 copy=iris mirror=true inside=eye_2 under=fringe
layer_add name=lash_2 copy=lash mirror=true under=fringe
poses layer=face by=[0, 0, 0, -8, 0, 2, 0, -8, 0, 2, 0, -5, 0, 0]
swing layers=fringe speed=4
clip name=laugh from=0 to=11 fps=12
```
A film: canvas size=[1280, 720] kind=vector, up to 2880 frames, `clip … fps=24`; `export` to a .mp4 with
`sound` and `sound_at` writes it with its sound. For a voice, sound_look with `fps` gives `mouth.open`, one
number for every frame: morph … amounts=[…] from=12 step=1 when it begins in frame 12.
A lock of hair with an outline that ends at its root: path … Z stroke=… widths=[0, 2, 3, 2, 0, 0].

Icons and HUD art as smooth shapes, sharp at any size:
```icon
canvas size=[64, 64] kind=vector
path d=\"M32 56 C 8 40 6 24 14 15 C 21 8 30 12 32 20 C 34 12 43 8 50 15 C 58 24 56 40 32 56 Z\" color=#ff6a5c to=#b3203a stroke=#4d0f1f width=3
path d=\"M18 22 C 19 18 22 16 26 17\" stroke=#ffd0c8 width=3
```

Sprites from 3D: model file=assets/models/chair.glb pitch=25 turn=8 fills 8 frames, turned once round,
feet on the bottom row; clip=Walk count=8 plays an animation. Then `quantize colors=16` and
`outline` make it pixel art. look=normal gives the normal map of the same frames (another file).
Pictures from outside (image generators, scans): image file=… size=[32, 32], then quantize.

Messages and fixes:
- off_palette: a colour that is no palette colour; write p0, p1 and so on, or run quantize.
- empty_frame, still_clip: a frame was added and not drawn; frame_add copy=0, then change it.
- pixel_only: the canvas is kind=vector; fill, speckle, outline and pixels need kind=pixel.
- loose_joint: a joint lies beside its part or beside what it hangs on, so it comes off; move it.
- cannot_change: a layer and the one it becomes need the same commands, and paths the same letters.
- outside: nothing shows, as it lies beside what it is `inside` of; move it.
- one_pose: a part with one pose stands in it in every frame; say where it begins too:
  pose layer=… turn=0 by=[0, 0] frame=0. What a pose leaves out stays as it is in that frame.
- nothing_moves: `swing` follows what the parts hang on; pose that first.

Every setting of these commands is in engine_docs topic `drawing_commands`:
";

/// Topic `drawing_commands`: on its own, as an answer may only be so long.
const DRAWING_COMMANDS: &str = "\
# Commands of a drawing

One a line: name key=value key=value. Parameters in round brackets may be left out; commands marked *
also take layer, frame and every=true for all frames. How they work together: topic `drawing`.

";

/// Topic `library`.
const LIBRARY: &str = "\
# The asset library

Ready props and materials for any project. Three sources are searched together: built_in, yours
(kept on this PC for every project) and project (.bhippi/library in the project).

- library_search { query: \"wood chair\" }: size, triangles, licence and pictures. Every word must fit.
  An empty search lists the categories. Narrow with category (nature, furniture/seating, chairs) and
  style (realistic, stylized, low_poly, flat2d, pixel); keep one scene to one style.
- Items with download: true are detailed CC0 models of Poly Haven. library_add downloads them with their
  credit (needs the internet); look with dry_run: true first. They have no command list to edit.
- Vehicles, buildings, roads, street things, stones, furniture and plants are made when they are added, and can
  be changed before: another colour, one more floor, autumn. library_look shows them from all sides. Topics
  `vehicles`, `buildings`, `plants`.
- Materials for any part of any thing, in layers one can change, have tools of their own; topic `materials`.
- library_add { item: \"furniture/furniture-chair-slats\", name: \"kitchen-chair\" }: copies it into assets/ and writes its
  licence in docs/credits.md. Items with a .model.txt are recipes: change them with model_run and
  paint_run (keep_steps goes back to an earlier step), as if you had made them.
- A material is a .paint.txt: run uv_unwrap and bake on your model, then its lines with paint_run.
- library_save { file, name, tags, licence }: keeps an asset for later projects. A model must pass the
  asset gate. licence is \"Own work\" for what was made here; for anything else the licence it came with.

A pack is a folder with pack.json and the files it names:
```json
{ \"format\": \"bhippi-pack\", \"version\": 1, \"name\": \"Garden\", \"licence\": \"CC0-1.0\",
  \"items\": [{ \"id\": \"oak-tree\", \"name\": \"Oak tree\", \"kind\": \"model\", \"tags\": [\"tree\", \"nature\"],
    \"files\": [\"oak-tree.glb\"], \"thumbnail\": \"oak-tree.png\", \"triangles\": 5200,
    \"size_m\": [4, 7, 4], \"pivot\": \"base\" }] }
```
kind is model, material, texture, sprite, tiles, sound, font or graph. size_m is across, up, deep.
A pack with no licence, or with a file missing, is refused; library_search says why.
";

const EDITOR: &str = "\
# The editor the user works in

What the user sees in the Game pane, so that you can tell them where things are and read what they say.
It edits the same files you do: every finished edit of theirs is saved to the scene at once, and your
changes to files show up there within about two seconds. Read the scene again before you change it.

Views: one, or four (top, persp, front, side; tap Space over one to make it large). Top looks down -Y,
front along -Z, side along -X; Y is up, units are metres. Each view has its own shading.
Looking: Alt+left orbits, middle (or Alt+middle) pans, wheel or Alt+right goes nearer; right held looks
around and W A S D Q E flies. F frames the selection, A everything (with Shift in all views).
Selecting: click; drag over empty space for a rectangle; Shift toggles, Ctrl removes, Ctrl+Shift adds.
Tools: Q select, W move, E rotate, R scale, + and - size of the handles. Dragging an object by its body
moves it along what the view shows: over the ground when looking down, across the view when level.
Held while dragging: X grid (0.5 m), V nearest vertex, C stands on the surface below, J even steps
(0.5 m, 15 degrees, 0.1). Shift+drag on a handle moves a copy.
Shading: 4 wireframe, 5 solid, 6 textured, 7 lit as in the game, 8 X-ray, Alt+5 wireframe on shaded.
Menus: Shift+right creates (cube below, sphere right, cylinder left, plane up left ...) or edits what is
selected; Ctrl+right selects; a right click acts on the object; Space held chooses views.
Editing: Ctrl+D duplicate, Del delete, H hide or show (mesh.visible), arrow keys walk the tree,
Z or Ctrl+Z undo, Shift+Z redo, G repeats the last creation.
Ctrl+Space fills the window: scene tree and details at the right, content and console below.

The same with your tools: scene_read, scene_add_entity and scene_set_component place and change objects
(\"move it half a metre left\" is translation x - 0.5 seen from the front); game_screenshot shows the result.
Model mode (the cube button) edits a model as the command list model_run uses: the user's clicks become
lines of <name>.model.txt, so read that file before you run more commands on the model.
";

/// Topic `vehicles`. Its scene and its script are run by a test.
const VEHICLES: &str = r##"# Vehicles that get muddy, wet, scratched and dented

library_search { category: "vehicles" } lists the shelves of those that come with Bhippi: vehicles/sports, jets,
ships ... library_look shows one from all sides and from its seats, what moves on it, its lamps, and what can be
changed: colours, wear, letters, parts away or added. { "item": "vehicles/van-police", "changes": { "paint":
{ "color": "#f2f2f0" }, "livery~": [[{ "text": "POLICE" }, { "text": "RANGER" }]] } } shows that one, and library_add
with the same item and changes puts it in the project; the same name again changes it again. Making one takes some
ten seconds. pictures: 1024 makes them smaller, for traffic and weak PCs. Any .glb made the same way
works as well: metres, the front towards +Z, the left side at +X, the tyres on y = 0, a boat's waterline too.
- Parts go by name: body; wheel_fl, wheel_fr, wheel_rl, wheel_rr (more axles: wheel_ml, wheel_r2l, ...),
  each with its middle at the hub and the axle along X; hub_fl and so on steer with their wheel but do not
  roll (the brake caliper).
- Each material says in its extras what it is: { "dynamic": { "surface": "paint", "flakes": 0.7,
  "flake_size_mm": 0.35, "wear_uv": 1 } }. surface is paint, metal, plastic, glass, rubber or none (no wear
  on it). Clear coat, glass and lamps are the usual glTF extensions.

`wear` on the entity with the model is for all of it, child entities too. With a rigid-body and a collider
it goes on by itself: hard hits leave dents and scratches where they land, and `ground` on what it drives
over (kind mud, dust, snow, water or clean; that entity has a collider) makes it dirty, wet or clean by
the metres driven. from_hits, from_ground and dents switch that off.
```scene
{ "version": 1, "entities": [
  { "id": 1, "name": "car", "components": {
    "transform": {}, "mesh": { "model": "assets/models/sedan.glb" },
    "wear": { "mud": 0.2, "dust": 0.3, "scratches": 0.1, "water": 0 }, "lamps": {}, "moves": {} } },
  { "id": 2, "name": "mud hole", "components": {
    "transform": {}, "mesh": { "primitive": "plane" }, "ground": { "kind": "mud" },
    "collider": { "shape": { "type": "box", "half_extents": [4, 0.1, 4] } } } } ] }
```
A script sets the levels (0 to 1) and leaves marks at places in the world (metres; radius and strength may be
left out); this one steers as well.
```script
export function onStart() {
  const car = engine.find("car")!, wear = engine.wear;
  wear.set(car, { mud: 0.8, water: 0.4 });              // wear.levels(car) reads them
  wear.splash(car, [0.9, 0.5, 1.4], 0.3);               // mud; a fifth argument "dust" throws dust
  wear.scratch(car, [0.9, 0.8, 0.5], [0.9, 0.7, 1.5]);
  wear.dent(car, [0.9, 0.8, 0.9], 0.35, 0.8);
  wear.wash(car, [0.9, 0.5, 1.4], 0.3);                 // wash(car): mud and dust off all of it
}                                                       // repair(car): as new
export function onUpdate(state: any, dt: number) {
  const goal = 32 * engine.input("steer"), was = state.angle ?? 0;       // degrees, left is +
  state.angle = was + Math.max(-90 * dt, Math.min(90 * dt, goal - was)); // 90 of them a second
  engine.moves.steer(engine.find("car")!, state.angle);                  // rolling goes by itself
}
```
- Dents and turned parts change the picture; colliders keep their shape. Marks are not saved in scenes.
- Wear that does not show: no material of the model says what surface it is. The console tells it once.
- `paint` of `mesh`, [r, g, b] from 0 to 1, gives the vehicle another colour. Windows, lamps, trim and a second
  colour keep theirs, and the dirt, streaks and signs in its pictures stay on it.

# What moves on them: wheels, turrets, landing gear, rotors

`moves` on the same entity, `{}` is enough; in scripts engine.moves.steer, set, engine and get:
- Wheels roll by themselves, as far as the car goes, however it is moved.
- steer(id, degrees): the front wheels, left is +, the inner one a little further; a rudder or a nose wheel too.
- set(id, "Turret", 40, 1.5): there within 1.5 seconds, gently off and gently in; without seconds at once.
  Degrees for what turns, metres for what slides, 0 to 1 for the speed of what spins or runs, never beyond its ends.
  null lets go of it. The name is the one the file gives the part, or that of its node: "flap_l", "flap" for the
  left and the right one, "gear" for all whose node begins with gear_. A wrong one throws and says which there are.
- engine(id, 0 to 1): rotors and propellers speed up and run down. `engine` of `lamps` does it as well and makes
  the nozzles glow.
- get(id): the settings, and by name where each part is `now` and the `ends` it moves between; 0 is as the file
  has it. With [a, b] the ends of "Landing gear", set(plane, "Landing gear", a + b, 4) folds it up, since one of
  them is 0, and 0 puts it down again. All that share a name go along, each its own way.
- set(car, "wheel_r", 1) spins the rear wheels on the spot; after null they roll again.
- Tracks run by themselves as well, link by link, each as far as its side of the vehicle goes: against each
  other when a tank turns on the spot. set(tank, "Track", 1) runs both, "track_l" the left one, with their wheels.
- A child entity with `socket` { "bone": "turret_gun" } goes along with a part: a camera, a muzzle flash. "bone"
  can also be a place to look from that the file lists, such as "Bridge" or "Driver"; a camera there looks the
  right way.
- `parts` ({ moved: { door_fl: { rotation: [0, 0.38, 0, 0.92] } } }) moves a node by hand when the file does not
  say how it moves; it goes before `moves`.
A tank: A and D turn the turret, W and S lift the gun, and the gun jumps back at each shot (Space).
```scripts/turret.ts
export function onUpdate(state: any, dt: number) {
  const tank = engine.find("tank")!, moves = engine.moves, { now } = moves.get(tank)!;
  const aim = engine.input("steer"), lift = engine.input("drive"), fire = engine.input("fire");
  if (aim !== 0) moves.set(tank, "Turret", now.Turret + 40 * dt * aim);    // 40 degrees a second
  if (lift !== 0) moves.set(tank, "Gun", now.Gun + 15 * dt * lift);
  if (fire && !state.fire) moves.set(tank, "Barrel", 0.3);                 // 30 cm, at once ...
  else if (now.Barrel === 0.3) moves.set(tank, "Barrel", 0, 0.8);          // ... and slowly out again
  state.fire = fire;
}
```
What the file needs: a node that moves says how in its extras: { "dynamic": { "move": { "kind": "turn",
"axis": [0, 1, 0], "range": [-180, 180], "name": "Turret" } } }. kind is turn (degrees about the axis through the
node's origin, right-hand rule), slide (metres along it) or spin (range: turns a second at rest and at full
speed); the axis is in the coordinates of the parent. Nodes hang on each other, a gun on its turret. The wheels
and hubs named above need none; a node called steer goes by the steering, rotor..., prop... and ..._fan with spin
by the engine. Places to look from are listed on the node `body`, in the vehicle's metres: { "dynamic": { "views":
[{ "n": "Bridge", "at": [0, 31, 40], "to": [0, 30, 90] }] } }.

# Their lamps: beams, brake lamps, indicators

`lamps` on the same entity, `{}` is enough; in scripts engine.lamps.get, set, lights, turn, flash, brake,
reverse and engine:
- lights: off; day, the strips in front; low, the dipped beam and the red tail lamps; high, the full beam too.
- turn: left, right or hazard (both) flashes until it is off, `rate` times a minute; each flash runs outwards
  within `sweep` seconds (0: all at once). The same strips are white again after it.
- brake: 0 to 1. reverse and fog: true or false. With `auto` brake and reversing lamps also come on by
  themselves when the car slows down or rolls back, however it is moved; the signal is always the game's.
- flash: true for emergency lights, strobes and beacons, each twice and in turns. engine: 0 to 1, the glow in
  the nozzles of a jet or a spaceship.
- real_lights: in the dark they light up the road and flash on it, the nearest vehicles first. In daylight that
  is too faint to see. false for traffic far away saves work; its lamps shine all the same.
- glare: how much they dazzle who looks into them, 1 in clear air, 2 or 3 in fog, rain or behind a dirty
  windscreen, 0 not at all. It tells a brake lamp from a tail lamp by day, and high beams from dipped ones.
This one signals with Q and E or by itself when A and D steer, and ends it when the wheel is straight again;
H is hazard, S brakes, L goes from the day's lamps to dipped, full and back.
```game.json
{ "actions": { "steer": [{ "device": "key_axis", "positive": "a", "negative": "d" }],
  "drive": [{ "device": "key_axis", "positive": "w", "negative": "s" }],
  "signal": [{ "device": "key_axis", "positive": "q", "negative": "e" }],
  "hazard": [{ "device": "key", "key": "h" }], "lights": [{ "device": "key", "key": "l" }] } }
```
```scripts/lamps.ts
export function onUpdate(state: any) {
  const car = engine.find("car")!, lamps = engine.lamps, now = lamps.get(car)!;
  const pressed = (action: string) => {          // its value, on the step it goes down
    const is = engine.input(action), was = state[action] ?? 0;
    state[action] = is;
    return was === 0 ? is : 0;
  };
  const side = (v: number) => (v > 0 ? "left" : "right");
  const signal = pressed("signal"), steer = engine.input("steer");
  if (signal !== 0) lamps.turn(car, now.turn === side(signal) ? "off" : side(signal));
  else if (steer !== 0 && now.turn === "off") lamps.turn(car, side(steer));
  else if (steer === 0 && state.steered && now.turn !== "hazard") lamps.turn(car, "off");
  state.steered = steer !== 0;
  if (pressed("hazard")) lamps.turn(car, now.turn === "hazard" ? "off" : "hazard");
  if (pressed("lights")) lamps.lights(car, now.lights === "day" ? "low" : now.lights === "low" ? "high" : "day");
  lamps.brake(car, engine.input("drive") < 0 && !now.reversing ? 1 : 0);
  if (now.lit !== state.lit) {
    state.lit = now.lit;                         // the relay's tick, and its tock when a flash ends: the place
  }                                              // to spawn an audio-source, if the game has a sound for it
}
```
What the file needs, as the library's vehicles have it: every lamp is a material that says in its extras which
side it is on (left is +X) and what light it gives for what: { "dynamic": { "lamp": { "side": "left",
"day": [6, 5.8, 5.5], "turn": [9, 1.7, 0.05] } } }, linear RGB, any of day, beam, high, fog, tail, brake,
reverse, turn, flash and engine. For `turn` its U runs from the middle of the car outwards, 0 to 1; for `flash`
it is the light's place in the round, 0 to 1: 0 and 0.5 take turns. The node `body` lists where the light leaves,
for real lights: { "dynamic": { "lights": [{ "kind": "beam", "group": "beam", "p": [[0.7, 0.66, 2.05]],
"r": 0.03, "dir": [0, 0, 1] }] } }; kind is beam, spot or strip, group what it is for."##;

/// Topic `buildings`: all that is put together from kits. What it shows is
/// run by a test.
const BUILDINGS: &str = r##"# Houses, roads, street things, stones and furniture

These come with the engine, already finished, and are made when you add them. Shelves: buildings (homes, apartments,
shops, offices, public, churches, industry, farm), street (roads, lamps-and-signs, city, fences-and-walls, goods,
cover), stones (rocks, ground, cliffs), furniture (beds, sofas-and-chairs, tables, storage). Take one as it is,
change it, or make your own: whatever suits the game.

- library_search { category: "buildings/homes" }, or words: { query: "victorian house" }.
- library_look { item: "buildings/house-victorian" } shows it from all sides and inside, with size, triangles,
  what moves (doors, drawers) and what can be changed, each with its value now.
- The same with changes shows the changed one; library_add with the same item and changes puts it into the project,
  with its settings in <name>.building.json. The same name again changes that one. The library's own stays as it is.

Changes are the paths of what differs. Some that work:
```json
{ "blocks.0.floors": [3.2, 3.0, 2.9, 2.7], "rows": { "front.3": ["window", "window", "window"] } }
{ "mats": { "wall": "brick #8a4632/0.85" }, "wear": { "level": 0.3 } }
{ "parts.0.with.w": 1.8 }
```
- blocks: size [across, deep] in metres; floors is how many, or the height of each. rows says what stands on a
  face of a floor (front.0 is the ground floor's front, front.* every other one): window, door, blank, window* as
  often as it fits, window*3. A new floor of a house whose rows name each floor needs its own row.
- style (can_change lists them) changes walls, windows, roof and colours at once; mats one of them: surface, colour,
  roughness. Furniture and street things have knobs and parts with their measures: a bed's width, a fence's length.
- seed makes another one of its kind.

In a scene:
```json
{ "format": "bhippi-scene", "version": 1, "entities": [
  { "id": 1, "name": "house", "components": { "transform": { "translation": [0, 0, -12] },
    "mesh": { "model": "assets/models/house.glb" },
    "collider": { "shape": { "type": "model" } } } } ] }
```
- The front faces +Z, the middle is at x = 0, z = 0, the ground at y = 0. Roads lie on y = 0 and join end to end.
- `collider` with shape model is solid just as it is drawn: one walks in through the door, up the stairs and round
  the furniture. Its doors are shut: const d = engine.moves.at(eye, way) finds the one a player looks at, and
  engine.moves.set(d.id, d.part, d.ends[1], 0.8) opens it (d.ends[0] shuts it). With a rigid-body it is the hull round the model, for what falls.
- Many of them: pictures: 1024 or 512 in library_add makes a model smaller; one model may stand in many places.
"##;

/// Topic `plants`.
const PLANTS: &str = r##"# Trees, bushes, flowers and grass

They come with the engine and grow when you add them: library_search { category: "plants" } has the shelves
broadleaf, fruit, conifers, palms, bushes, hedges, flowers, grasses, climbing, cacti, dead-wood and mushrooms.
library_look { item: "plants/oak" } shows one with all that can be changed; library_add takes it, with the same
changes if you like. The library's own stays as it is.

```json
{ "season": "autumn" }
{ "age": 0.3, "seed": 4 }
{ "height": 9, "crown.width": 7, "bark": "birch" }
```
- season: spring, summer, autumn, winter. age: 0 a sapling, 1 as old as it gets. seed: another one of its kind, so
  two or three seeds, turned and scaled a little, make a wood that does not repeat itself.
- light: true gives one under 8,000 triangles. A full tree has some hundred thousand: good for the few one stands
  before, light ones for the many behind.
- They move in the wind by themselves. The foot of the trunk is at 0, 0, 0; climbing ones grow up a wall at z = 0.
- To stop at the trunk but not at the leaves: "collider": { "shape": { "type": "model" } }, or a slim cylinder,
  which costs less where many stand.
"##;

const INDEX: &str = "\
engine_docs topics: editor (how the user looks, selects and moves things, with every key), components (every component), <component name> (its JSON schema), files,
scripts (the script API as TypeScript), plan (the plan.json schema), scene, ui, game (file schemas),
tests (acceptance tests), recipes, animation (characters that move), modelling and texturing (3D assets with model_run and paint_run), drawing and drawing_commands (2D art with draw_run), library (ready assets and packs), materials (metal, paint, wood, stone, cloth ... for any part of a thing, and how to change them), buildings (houses one can walk into, roads, street things, stones, furniture), plants (trees, bushes, flowers, grass), characters (people with hair, faces, clothes and movement), vehicles (cars, trucks, tanks, planes, ships: mud, scratches, dents, lamps, indicators, wheels, turrets, landing gear), graphs (node graphs), nodes (every node type), <node type>. Read the schema before writing a component; errors name the field and the fix.";

fn generator() -> SchemaGenerator {
    SchemaGenerator::new(SchemaSettings::draft2020_12())
}

/// The definitions `schema` refers to, and the ones those refer to.
fn referenced(
    schema: &Value,
    defs: &serde_json::Map<String, Value>,
) -> serde_json::Map<String, Value> {
    fn refs(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::Object(o) => {
                if let Some(r) =
                    o.get("$ref").and_then(Value::as_str).and_then(|r| r.strip_prefix("#/$defs/"))
                {
                    out.push(r.to_string());
                }
                o.values().for_each(|x| refs(x, out));
            }
            Value::Array(a) => a.iter().for_each(|x| refs(x, out)),
            _ => {}
        }
    }
    let mut todo = Vec::new();
    refs(schema, &mut todo);
    let mut used = serde_json::Map::new();
    while let Some(name) = todo.pop() {
        if used.contains_key(&name) {
            continue;
        }
        if let Some(d) = defs.get(&name) {
            refs(d, &mut todo);
            used.insert(name, d.clone());
        }
    }
    used
}

/// The first line of a schema's description, for the component list.
fn first_line(v: &Value) -> String {
    v.get("description")
        .and_then(Value::as_str)
        .and_then(|d| d.lines().next())
        .unwrap_or("")
        .to_string()
}

/// One topic as text.
pub fn topic(name: &str) -> String {
    let registry = bhippi_engine::registry();
    let pretty = |v: &Value| serde_json::to_string_pretty(v).unwrap_or_default();
    let name = name.trim().to_ascii_lowercase();
    let mut generator = generator();
    let raw = registry.component_schemas(&mut generator);
    let defs: serde_json::Map<String, Value> =
        generator.definitions().clone().into_iter().collect();
    // Each component as a whole schema: its own definition, with the
    // definitions it refers to alongside.
    let schemas: Vec<(&str, Value)> = raw
        .into_iter()
        .map(|(n, s)| {
            let own = s
                .get("$ref")
                .and_then(Value::as_str)
                .and_then(|r| r.strip_prefix("#/$defs/"))
                .and_then(|k| defs.get(k).cloned())
                .unwrap_or(s);
            let mut whole = own;
            let used = referenced(&whole, &defs);
            if let Some(o) = whole.as_object_mut()
                && !used.is_empty()
            {
                o.insert("$defs".into(), Value::Object(used));
            }
            (n, whole)
        })
        .collect();
    match name.as_str() {
        "" | "index" => INDEX.to_string(),
        "files" => FILES.to_string(),
        "tests" | "test" | "testing" => TESTS.to_string(),
        "editor" | "viewport" | "keys" => EDITOR.to_string(),
        "recipes" => format!("{RECIPES}\n\nSee character-from-reference for the character workflow."),
        "character-from-reference" => r#"Character from a reference
1. Reference sheet. Use the supplied sheet, or ask for one with reference_image (turnaround true): front, right, back and left views in one pose. When it answers no_image_provider, ask the user for a sheet. Check consistent height, ground line and camera scale. Save the approved sheet in the project.
2. Base mesh. Use library_search and library_add. Check licence, topology and dimensions. Imported GLBs without command lists cannot be edited with model_run.
3. Proportions. Compare head count, shoulder and hip widths, hand and knee heights in all four views. Save a revision.
4. Face. Check brow, eye spacing, nose profile, jaw and ears in front and profile crops. Confirm likeness first.
5. Skin. Unwrap and bake. Keep pigment in base colour and pores in normal and roughness maps. Check seams, texel density and grazing light.
6. Clothing. Build separate garments. Check hems, thickness and clearance in a bent pose.
7. Props. Check scale against the hand, grip alignment and pivot in motion.
8. Hair. Use cards for games and strands for close-ups when supported. Check the hairline, silhouette and triangle budget.
9. Rig. Test joint placement and weights with elbow and knee bends and a shoulder lift. Report unsupported tools. Only use Blender on explicit request.
10. Review. Pass asset_inspect. Run asset_render with turnaround true and picture_compare with panels 4. Inspect the sheet. Set review_reference and review_min in plan content and use asset_review. Wait for owner approval of this version before scene work."#.into(),
        "scripts" => bhippi_engine::script::dts::engine_dts(&registry),
        "components" => {
            let mut out = String::from("# Components\n\n");
            for (n, s) in &schemas {
                out.push_str(&format!("- {n}: {}\n", first_line(s)));
            }
            out.push_str("\nRead one with engine_docs topic <name>.");
            out
        }
        // "animation" alone is the component's schema; it comes along.
        "animation" => {
            let own = schemas.iter().find(|(n, _)| *n == "animation").map(|(_, s)| pretty(s));
            format!("{ANIMATION}\n\n```json\n{}\n```", own.unwrap_or_default())
        }
        "graphs" => GRAPHS.to_string(),
        "modelling" | "modeling" => {
            let mut out = MODELLING.to_string();
            for c in bhippi_geom::command::all_commands() {
                let takes: Vec<String> =
                    c.params.iter().map(|p| format!("{}: {}", p.name, p.about)).collect();
                out.push_str(&format!("- {}: {}", c.name, c.about));
                if !takes.is_empty() {
                    out.push_str(&format!(" ({})", takes.join("; ")));
                }
                out.push('\n');
            }
            out
        }
        "texturing" => {
            let mut out = TEXTURING.to_string();
            for c in bhippi_texture::command::COMMANDS {
                out.push_str(&format!("- {}: {}\n", c.name, c.about));
                for p in c.params {
                    let name =
                        if p.required { p.name.to_string() } else { format!("({})", p.name) };
                    out.push_str(&format!("    {name}: {}\n", p.about));
                }
            }
            out
        }
        "library" => LIBRARY.to_string(),
        "materials" => crate::materials::guide(),
        "vehicles" | "vehicle" | "cars" | "car" | "blinkers" | "indicators" | "headlights" => {
            VEHICLES.to_string()
        }
        "buildings" | "building" | "houses" | "house" | "furniture" | "roads" | "road" | "street"
        | "stones" | "rocks" => BUILDINGS.to_string(),
        "plants" | "plant" | "trees" | "tree" | "bushes" => PLANTS.to_string(),
        "characters" | "character" => crate::character_tools::guide(),
        "character-shapes" => crate::character_tools::shapes_guide(),
        "drawing" | "draw" => {
            let names: Vec<&str> = bhippi_draw::COMMANDS.iter().map(|c| c.name).collect();
            format!("{DRAWING}{}.\n", names.join(", "))
        }
        "drawing_commands" | "drawing-commands" => {
            let mut out = DRAWING_COMMANDS.to_string();
            for c in bhippi_draw::COMMANDS {
                out.push_str(&format!(
                    "- {}{}: {}\n",
                    c.name,
                    if c.draws { "*" } else { "" },
                    c.about
                ));
                for p in c.params {
                    let name =
                        if p.required { p.name.to_string() } else { format!("({})", p.name) };
                    out.push_str(&format!("    {name}: {}\n", p.about));
                }
            }
            out
        }
        "nodes" => bhippi_graph::docs_markdown(),
        "plan" => pretty(&schema(FileKind::Plan, &registry)),
        "scene" => pretty(&schema(FileKind::Scene, &registry)),
        "ui" => pretty(&schema(FileKind::Ui, &registry)),
        "game" => pretty(&schema(FileKind::Game, &registry)),
        other => {
            if let Some((_, s)) = schemas.iter().find(|(n, _)| *n == other) {
                let about = s.get("description").and_then(Value::as_str).unwrap_or("");
                return format!("# {other}\n\n{about}\n\n```json\n{}\n```", pretty(s));
            }
            if let Some(n) = bhippi_graph::spec(other) {
                return bhippi_graph::node_markdown(n);
            }
            let mut known: Vec<&str> = schemas.iter().map(|(n, _)| *n).collect();
            known.extend([
                "components",
                "files",
                "scripts",
                "plan",
                "scene",
                "ui",
                "game",
                "tests",
                "recipes",
                "character-from-reference",
                "graphs",
                "nodes",
                "modelling",
                "texturing",
                "library",
                "materials",
                "vehicles",
                "buildings",
                "plants",
                "characters",
                "character-shapes",
                "drawing",
                "drawing_commands",
            ]);
            known.extend(bhippi_graph::specs().iter().map(|s| s.kind));
            let near = bhippi_engine::world::did_you_mean(other, known.iter().copied());
            match near.first() {
                Some(n) => format!("No topic \"{other}\". Did you mean \"{n}\"?\n\n{INDEX}"),
                None => format!("No topic \"{other}\".\n\n{INDEX}"),
            }
        }
    }
}

/// The lines of a worked example in a topic, by the word after its fence.
#[cfg(test)]
pub(crate) fn example(topic: &str, name: &str) -> Vec<String> {
    topic
        .lines()
        .skip_while(|l| *l != format!("```{name}"))
        .skip(1)
        .take_while(|l| *l != "```")
        .map(str::to_string)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// G3.14: every modelling and texturing command is in the docs.
    #[test]
    fn character_recipe_covers_review_and_deformation() {
        let recipe = topic("character-from-reference");
        for check in [
            "reference_image",
            "library_search",
            "Proportions",
            "Face",
            "Skin",
            "Clothing",
            "Props",
            "cards",
            "strands",
            "weights",
            "panels 4",
            "asset_review",
        ] {
            assert!(recipe.contains(check), "{check}");
        }
    }

    #[test]
    fn every_asset_command_is_documented() {
        let (m, t) = (topic("modelling"), topic("texturing"));
        for c in bhippi_geom::command::all_commands() {
            assert!(m.contains(&format!("\n- {}: ", c.name)), "{}", c.name);
        }
        for c in bhippi_texture::command::COMMANDS {
            assert!(t.contains(&format!("\n- {}: ", c.name)), "{}", c.name);
        }
        assert!(topic("texturng").contains("Did you mean \"texturing\""));
    }

    /// What is longer than 16,000 letters reaches an agent in pieces
    /// (`bhippi-mcp`, `spill`), so the drawing reference comes in two topics.
    #[test]
    fn the_drawing_reference_is_whole_in_two_answers() {
        let (how, all) = (topic("drawing"), topic("drawing_commands"));
        assert!(how.len() < 16_000 && all.len() < 16_000, "{} {}", how.len(), all.len());
        assert!(how.contains("topic `drawing_commands`") && INDEX.contains("drawing_commands"));
        for c in bhippi_draw::COMMANDS {
            assert!(how.contains(c.name), "{}", c.name);
            let line = [format!("\n- {}: ", c.name), format!("\n- {}*: ", c.name)];
            assert!(line.iter().any(|l| all.contains(l)), "{}", c.name);
        }
        assert!(topic("drawing_command").contains("Did you mean \"drawing_commands\""));
    }

    /// The tests topic's example has what a test needs, and names real calls.
    #[test]
    fn the_test_example_is_a_test() {
        let text = topic("tests");
        assert_eq!(text, topic("testing"));
        let code = example(TESTS, "ts").join("\n");
        for part in ["export const frames", "export const inputs", "export function check()"] {
            assert!(code.contains(part), "{part}");
        }
        let api = topic("scripts");
        for call in ["find(", "get<"] {
            assert!(api.contains(call), "{call}");
        }
        assert!(INDEX.contains("tests ("));
    }

    /// The animation topic's scene loads, and its script's calls exist.
    #[test]
    fn the_animation_example_loads() {
        let scene = example(ANIMATION, "scene").join("\n");
        let w = bhippi_engine::world::load_scene(&scene, &bhippi_engine::registry(), "s").unwrap();
        assert_eq!(w.query::<bhippi_engine::anim::Socket>().count(), 1);
        let api = topic("scripts");
        for call in ["find(", "input(", "get<", "set<"] {
            assert!(api.contains(call), "{call}");
        }
        assert!(topic("animation").contains("\"looping\""), "its schema comes along");
    }

    /// The scene of the buildings topic loads, and every change that the two
    /// topics show can be made to a piece it is meant for.
    #[test]
    fn the_examples_for_pieces_can_be_made() {
        let blocks = |text: &'static str| -> Vec<&str> {
            text.split("```json\n").skip(1).map(|b| b.split("```").next().unwrap()).collect()
        };
        let [changes, scene] = blocks(BUILDINGS)[..] else { panic!("two blocks") };
        let registry = bhippi_engine::registry();
        let w = bhippi_engine::world::load_scene(scene, &registry, "s").unwrap();
        let (_, solid) = w.query::<bhippi_engine::physics::Collider>().next().unwrap();
        assert_eq!(solid.shape, bhippi_engine::physics::Shape::Model);
        let house = "buildings/house-victorian";
        let pieces = [house, house, "furniture/furniture-bed-boards"];
        let plants = blocks(PLANTS)[0].lines().map(|l| ("plants/oak", l));
        let all: Vec<_> = pieces.into_iter().zip(changes.lines()).chain(plants).collect();
        assert_eq!(all.len(), 6);
        let library = crate::library::Library::open(None, None);
        for (item, change) in all {
            let (pack, item) = library.find(item).unwrap();
            assert!(pack.is_made(item), "{}", item.id);
            let change = serde_json::from_str(change).unwrap();
            crate::library_made::can_be(&item.files[0], &change)
                .unwrap_or_else(|e| panic!("{}: {e:?}", item.id));
        }
        for name in ["buildings", "plants"] {
            assert!(INDEX.contains(&format!("{name} (")) && topic(name).len() < 16_000);
        }
    }

    /// The vehicles topic's scene loads, and its script passes the checker
    /// and does what it says.
    #[test]
    fn the_vehicles_example_runs() {
        use bhippi_engine::script::{ScriptHost, transpile::transpile};
        use bhippi_engine::{moves::Moves, wear::Wear};
        let registry = bhippi_engine::registry();
        let scene = example(VEHICLES, "scene").join("\n");
        let mut w = bhippi_engine::world::load_scene(&scene, &registry, "s").unwrap();
        let script = example(VEHICLES, "script").join("\n");
        let mut host = ScriptHost::new(1).unwrap();
        host.load("scripts/car.ts", &transpile("scripts/car.ts", &script).unwrap()).unwrap();
        let keys = [("steer".to_string(), 1.0)].into();
        for _ in 0..8 {
            host.update(&mut w, &registry, &keys, 1.0 / 60.0).unwrap();
        }
        let (_, wear) = w.query::<Wear>().next().unwrap();
        assert_eq!(wear.levels(), [0.8, 0.3, 0.1, 0.4]);
        let (_, moves) = w.query::<Moves>().next().unwrap();
        assert!((moves.steer - 12.0).abs() < 0.01, "90 degrees a second: {moves:?}");
        assert!(INDEX.contains("vehicles (") && topic("vehicls").contains("\"vehicles\""));

        let Some(tsc) = crate::typecheck::find_tsc() else { return };
        let dir = std::env::temp_dir().join(format!("bhippi-vehicles-doc-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("scripts")).unwrap();
        std::fs::write(dir.join("scripts/car.ts"), script).unwrap();
        for script in ["scripts/lamps.ts", "scripts/turret.ts"] {
            std::fs::write(dir.join(script), example(VEHICLES, script).join("\n")).unwrap();
        }
        let errors = crate::typecheck::check(&dir, &registry, Some(&tsc)).unwrap();
        std::fs::remove_dir_all(dir).ok();
        assert!(errors.is_empty(), "{errors:?}");
    }

    /// Its tank aims, lifts its gun and fires, with a file made as it says.
    #[test]
    fn the_turret_example_aims_and_fires() {
        use bhippi_engine::script::{ScriptHost, transpile::transpile};
        use bhippi_engine::world::{Name, Transform, World};
        use bhippi_engine::{anim::Rigs, moves, render::MeshRenderer};
        use serde_json::json;
        let part =
            |name: &str, on: u32, kind: &str, axis: [f32; 3], range: [f32; 2], called: &str| {
                json!({ "name": name, "children": [on], "extras": { "dynamic": { "move":
                { "kind": kind, "axis": axis, "range": range, "name": called } } } })
            };
        let file = json!({ "asset": { "version": "2.0" }, "scene": 0, "scenes": [{ "nodes": [0] }],
            "nodes": [{ "name": "body", "children": [1] },
                part("turret", 2, "turn", [0.0, 1.0, 0.0], [-180.0, 180.0], "Turret"),
                part("turret_gun", 3, "turn", [-1.0, 0.0, 0.0], [-8.0, 20.0], "Gun"),
                part("turret_barrel", 4, "slide", [0.0, 0.0, -1.0], [0.0, 0.5], "Barrel"),
                { "name": "muzzle" }] });
        let dir = std::env::temp_dir().join(format!("bhippi-turret-doc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("tank.gltf"), file.to_string()).unwrap();
        let mut w = World::new();
        let tank = w.spawn();
        w.insert(tank, Name("tank".into()));
        w.insert(tank, Transform::default());
        w.insert(tank, MeshRenderer { model: Some("tank.gltf".into()), ..Default::default() });
        w.insert(tank, moves::Moves::default());
        let (registry, mut rigs) = (bhippi_engine::registry(), Rigs::new(&dir));
        let script = example(VEHICLES, "scripts/turret.ts").join("\n");
        let mut host = ScriptHost::new(1).unwrap();
        host.load("scripts/turret.ts", &transpile("scripts/turret.ts", &script).unwrap()).unwrap();
        moves::step(&mut w, &mut rigs, 0.0);
        // Some steps with these actions; then where the turret, the gun and
        // the barrel are.
        let mut held = |steps: u32, actions: &[(&str, f32)]| {
            let actions = actions.iter().map(|(name, v)| (name.to_string(), *v)).collect();
            for _ in 0..steps {
                host.update(&mut w, &registry, &actions, 1.0 / 60.0).unwrap();
                moves::step(&mut w, &mut rigs, 1.0 / 60.0);
            }
            let now = moves::now(&w, tank).unwrap().now;
            ["Turret", "Gun", "Barrel"].map(|part| (now[part] * 100.0).round() / 100.0)
        };
        assert_eq!(held(60, &[("steer", 1.0), ("drive", 1.0)]), [40.0, 15.0, 0.0]);
        assert_eq!(held(60, &[("steer", -1.0), ("drive", 1.0)]), [0.0, 20.0, 0.0]);
        assert_eq!(held(1, &[("fire", 1.0)]), [0.0, 20.0, 0.3]);
        assert_eq!(held(24, &[("fire", 1.0)]), [0.0, 20.0, 0.15]);
        assert_eq!(held(24, &[]), [0.0, 20.0, 0.0]);
        assert!(rigs.errors.is_empty(), "{:?}", rigs.errors);
        std::fs::remove_dir_all(dir).ok();
        assert!(topic("vehicles").len() < 16_000, "it reaches an agent in one piece");
    }

    /// Its lamps do on each key what the text says.
    #[test]
    fn the_lamps_example_signals_brakes_and_lights() {
        use bhippi_engine::input::{ActionMap, DeviceEvent, InputState};
        use bhippi_engine::lamps::{self, Lamps, Lights, Turn};
        use bhippi_engine::script::{ScriptHost, transpile::transpile};
        let registry = bhippi_engine::registry();
        let scene = example(VEHICLES, "scene").join("\n");
        let mut w = bhippi_engine::world::load_scene(&scene, &registry, "s").unwrap();
        let game: Value = serde_json::from_str(&example(VEHICLES, "game.json").join("\n")).unwrap();
        let actions: ActionMap = serde_json::from_value(game["actions"].clone()).unwrap();
        let script = example(VEHICLES, "scripts/lamps.ts").join("\n");
        let mut host = ScriptHost::new(1).unwrap();
        host.load("scripts/lamps.ts", &transpile("scripts/lamps.ts", &script).unwrap()).unwrap();
        let mut keys = InputState::default();
        // Some steps with these keys held; then what the car's lamps are.
        let mut held = |keys_down: &[&str]| -> Lamps {
            for key in ["a", "d", "s", "w", "q", "e", "h", "l"] {
                let key = key.to_string();
                keys.apply(&match keys_down.contains(&key.as_str()) {
                    true => DeviceEvent::KeyDown { key },
                    false => DeviceEvent::KeyUp { key },
                });
            }
            for _ in 0..5 {
                host.update(&mut w, &registry, &keys.actions(&actions), 1.0 / 60.0).unwrap();
                lamps::step(&mut w, 1.0 / 60.0);
            }
            *w.query::<Lamps>().next().unwrap().1
        };
        let signals: [(&[&str], Turn); 16] = [
            (&["q"], Turn::Left),
            (&[], Turn::Left),
            (&["q"], Turn::Off),
            (&[], Turn::Off),
            (&["e"], Turn::Right),
            (&[], Turn::Right),
            (&["d"], Turn::Right),
            (&[], Turn::Off),
            (&["a"], Turn::Left),
            (&[], Turn::Off),
            (&["h"], Turn::Hazard),
            (&["a"], Turn::Hazard),
            (&[], Turn::Hazard),
            (&["h"], Turn::Off),
            (&["h", "s"], Turn::Off),
            (&[], Turn::Off),
        ];
        for (i, (keys, turn)) in signals.into_iter().enumerate() {
            let lamps = held(keys);
            assert_eq!(
                (lamps.turn, lamps.brake > 0.0),
                (turn, keys.contains(&"s")),
                "{i} {keys:?}"
            );
        }
        for lights in [Lights::Low, Lights::High, Lights::Day] {
            assert_eq!(held(&["l"]).lights, lights);
            assert_eq!(held(&[]).lights, lights);
        }
        for word in ["blinkers", "lamps"] {
            assert!(topic(word).contains("hazard"), "{word}");
        }
    }

    #[test]
    fn every_component_has_a_schema_topic() {
        let list = topic("components");
        for n in ["transform", "mesh", "light", "rigid-body", "sprite", "emitter", "audio-source"] {
            assert!(list.contains(&format!("- {n}:")), "{n} listed");
            assert!(
                topic(n).contains("\"properties\"")
                    || topic(n).contains("\"oneOf\"")
                    || topic(n).contains("\"type\""),
                "{n} has a schema"
            );
        }
        assert!(topic("ligth").contains("Did you mean \"light\""));
        assert!(topic("scripts").contains("engine"));
    }

    /// Node graphs (§10.1a N6): every node type with its sockets, and every
    /// command, are in the docs.
    #[test]
    fn every_node_type_and_graph_command_is_documented() {
        let (nodes, graphs) = (topic("nodes"), topic("graphs"));
        for s in bhippi_graph::specs() {
            assert!(nodes.contains(&format!("### `{}`", s.kind)));
            for i in &s.inputs {
                assert!(bhippi_graph::node_markdown(s).contains(&format!("- in `{}`", i.name)));
            }
        }
        for c in bhippi_graph::commands::COMMAND_NAMES {
            assert!(graphs.contains(&format!("op: {c}")), "{c}");
        }
        assert!(topic("scatter").contains("slope_max"));
        assert!(topic("vornoi").contains("Did you mean \"voronoi\""));
    }
}
