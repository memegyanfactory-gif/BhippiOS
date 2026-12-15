# G3 acceptance tests (creation suite core, nodes, formats, library, QA)

Status: **DRAFT, written 2026-12-13, waiting for the owner's approval** (engine plan task G3.0, §16.2). Until it is approved, lines may still change. After approval they are not edited to make them pass (engine plan rule 7); changes go through the owner.

Each line becomes an automated test unless marked *manual*. IDs are `C1…` (G1 used `A…`, G2 used `B…`).

## Mesh kernel and commands (G3.1, G3.2, G3.7)
- [ ] C1 Kernel invariants hold after every operation in a random sequence of 1,000 kernel edits on random closed and open meshes (property test): every half-edge has a twin or is a border, `next`/`prev` loops close, every face loop has ≥ 3 edges, no vertex, edge or face is referenced after it is removed, and the Euler characteristic matches the genus and border count.
- [ ] C2 N-gons, border edges and several separate shells in one mesh are stored and survive a save and load byte for byte.
- [ ] C3 A non-manifold input (three faces on one edge, a bow-tie vertex) is refused or split with an error in the §6.2 format naming the element; it never produces a broken mesh.
- [ ] C4 Every command has typed parameters, a dry run that reports what would change without changing it, and a precise error for a bad parameter (wrong type, out of range, unknown element) with `did_you_mean` for a misspelled command or parameter.
- [ ] C5 History: a list of 40 commands saved as text replays to a byte-identical mesh; editing step 3 and replaying gives the same result as running the edited list from scratch; undo then redo of every command returns the same mesh hash.
- [ ] C6 Checks run after every step and each finding names the command that caused it: holes, flipped faces, self-intersections, stray vertices, zero-area faces, a part poking through another part, budget overruns.

## Modelling (G3.3–G3.6)
- [ ] C7 Each primitive (plane, cube, sphere, cylinder, cone, torus) is closed where it should be, has the documented face count for its parameters, and correct outward normals.
- [ ] C8 Extrude, inset, bevel, loop cut, knife, bridge, fill, merge, dissolve and mirror each pass a known-answer test (vertex, edge and face counts and volume on a fixed input) and keep C1's invariants on random inputs.
- [ ] C9 Booleans: union, difference and intersection of 1,000 generated pairs give watertight results with plausible volume (within 1 % of the reference for the pairs with a known answer), zero panics; 100k-triangle operands finish in < 250 ms (§16.3, measured into §20).
- [ ] C10 Modifier stack (mirror, array, solidify, subdivision, bevel, boolean, decimate, triangulate): each known-answer test passes; the base mesh is never changed; reordering two modifiers changes the result and the saved text only in their order.
- [ ] C11 Curves: Bezier and poly curves, text, sweep, loft and revolve produce closed, correctly oriented meshes on fixed inputs (counts and volume).

## UVs, baking, texturing (G3.8–G3.12, G3.33)
- [ ] C12 Auto unwrap of the test set gives no flipped and no overlapping UV faces, stretch below a set limit, and packs with the asked padding; 100k triangles in < 2 s (§16.3).
- [ ] C13 Bakes (normal, AO, curvature, position, thickness, ID, height) match reference bakes pixel by pixel within a threshold; no seams visible at UV borders at three zoom levels (golden images).
- [ ] C14 Layer stack: fill layers, masks and per-channel blending give the documented result on fixed inputs for every blend mode and channel; the same stack is a node chain and both views save the same file.
- [ ] C15 Smart masks (edge wear, dirt, dust, slope, thickness) update when the mesh or its bake changes; each starter smart material renders within threshold of its golden image on the test props.
- [ ] C16 Texture export presets (ours, Unreal, Unity, Godot, glTF) write the documented files, channels packing and bit depths; our engine and a glTF viewer load the result (round trip).

## Tools, asset gate, the agent (G3.13–G3.15, G3.24, G3.35–G3.39)
- [ ] C17 `model_run`, `paint_run`, `draw_run`, `asset_inspect` and `asset_render` answer in the §6.2 format, return pictures sized for models with a caption, and the same facts as numbers.
- [ ] C18 Asset gate: an asset with a hole, a flipped face, a wrong scale (a 100 m chair), a pivot off the ground, overlapping UVs, a missing texture or a budget overrun fails with the item named; a clean asset passes.
- [ ] C19 `picture_check` reports each of: nothing drawn, too dark, burnt out, subject cut off (edge named), too small, missing-texture pink, blends into the backdrop; and reports no problem on a well-lit, well-framed render on a flat or a graded studio backdrop.
- [ ] C20 `picture_compare`: the same subject at another size, position and backdrop scores above 95; a different colour or outline scores lower and the worst part is named; sheets are compared view by view; on the owner's two real sheets of 2026-12-13 (scored 1/100 by him) the tool does not score above 60.
- [ ] C21 Asset acceptance (G3.36): scene or shot work that uses an asset the user has not accepted is refused by the gate with the asset named, when the plan asks for acceptance.
- [ ] C22 QA level 3: each visual round shows before and after beside the reference, asks the user, and records the answer; the round does not end without it.
- [ ] C23 Model mode and Paint mode core tools work in the viewport (smoke keys `model-*`, `paint-*`, `draw-*`; *manual* look by the owner, rule 10 of `AGENTS.md`).

## Formats (G3.16–G3.19)
- [ ] C24 Alembic reader: every archive in Blender's Alembic test data opens with the right object tree, schemas and counts; truncated and bit-flipped copies of every small archive never panic and never allocate from a size in the file without a bound; HDF5 archives are refused with a clear message.
- [ ] C25 Alembic writer: write → read with our reader gives the same model; a file we write opens in an outside tool the owner chooses (*manual*).
- [ ] C26 .blend semantic layer: meshes, materials, armatures, actions and the object tree of the Blender test files open; everything not reproduced is listed as a warning, never dropped silently.
- [ ] C27 FBX writer: write → read with our reader and with `ufbx` (test reference) gives the same node tree, transforms, counts, normals, UVs and materials, including n-gons and non-ASCII names; output is byte-identical between two writes.

## Nodes, terrain, library (G3.20, G3.25, G3.31–G3.34, G3.38)
- [ ] C28 Graphs: a `*.graph.json` with a type mismatch, a cycle or an unknown node is refused with `did_you_mean`; evaluation recomputes only nodes downstream of a change (counted); the same graph and seed give the same bytes.
- [ ] C29 Ground recipe: plane → subdivide → displace → small stones → big stones → blended texturing builds from one graph, every step can be edited afterwards and the result updates; golden image.
- [ ] C30 Terrain from noise and from an image, with foliage scatter by slope and height masks; the same seed gives the same terrain.
- [ ] C31 Library: packs with manifests (name, tags, thumbnail, triangles, size in metres, pivot, licence), search by name and tag, `library_search` and `library_add`; a pack with a missing licence or a missing file is refused.

## Load limit, bridge, benchmark, docs (G3.23, G3.26–G3.30)
- [ ] C32 Load governor: a bake asked to use every core stays inside the set CPU and memory limits (measured); the "held at" note shows in the UI; `game_perf` reports it.
- [ ] C33 Blender bridge: `blender_run` works only when the user asked for Blender in their own words (or the setting is on), runs inside the load limit, CPU-only unless Settings allow the GPU, and its result passes the same asset gate.
- [ ] C34 Environment modes and probe baking: `environment_set` and `lighting_bake` give the documented result on the test scene (golden images).
- [ ] C35 GameBench has 20 briefs and scores from three providers.
- [ ] C36 The suite user guide matches the shipped suite (*manual* check by the owner).

## Exit gate
- [ ] C37 An agent models and textures 50 reference props with zero broken meshes (asset gate) on three providers.
- [ ] C38 "Make a landscape like this image" produces a terrain scene that QA level 3 improves and asks about each round (*manual* review by the owner).
- [ ] C39 The Alembic and .blend corpora open (C24, C26).
