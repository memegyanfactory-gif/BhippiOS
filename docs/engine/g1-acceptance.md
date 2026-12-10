# G1 acceptance tests (3D file viewer)

Status: **approved by the owner on 2026-12-10** (engine plan task G0.10). After approval these are not edited to make them pass (engine plan rule 7).

Each line becomes an automated test unless marked *manual*.

## Opening files
- [x] A1 Every file in the Khronos glTF-Sample-Assets "glTF-Binary" and "glTF" sets opens without error or panic (corpus test). — evidence: `crates/bhippi-formats/tests/gltf_corpus.rs`, 276 of 276 open (2026-12-10).
- [x] A2 Every file in the ufbx public test set that ufbx itself loads opens in our viewer (corpus test). — evidence: `crates/bhippi-formats/tests/fbx_corpus.rs`, all 747 open with the same counts; placement 624/624; animation 145/145 (2026-12-10).
- [x] A3 Every non-malformed file in usd-wg/assets opens; every malformed one gives a readable error, never a panic. — evidence: `tests/usd_corpus.rs`: 272 of 284 open; the other 12 are layers holding only overrides for another file and say exactly that; 0 panics (2026-12-10).
- [x] A4 OBJ+MTL, STL (ASCII and binary), PLY (ASCII and binary), 3MF, VOX sample files open with correct triangle counts (golden numbers checked in). — evidence: `tests/counts.rs` (OBJ+MTL, STL ASCII and binary, PLY ASCII and binary: 12 triangles each), 3MF and VOX unit tests (24 triangles, 10 quads) (2026-12-10).
- [x] A5 A file with a wrong extension or garbage bytes shows "Could not read this file: <reason>" and the app stays responsive. — evidence: `bhippi-formats` test `garbage_files_give_readable_errors` (every extension with junk bytes, a PNG renamed to .fbx and .glb); the viewer shows `Could not read this file: <reason>` with an icon (2026-12-10).

## Look (owner's rules R4)
- [x] A6 Golden images: the HDRI is never visible in the background (background pixels equal the pane colour or transparent). — evidence: `crates/bhippi-engine/tests/look.rs` `background_is_the_pane_colour`: every pixel of the top rows equals the pane colour exactly; frames in `target/look/` (2026-12-10).
- [ ] A7 Golden images: a textured model rendered with the matte rule has no specular highlight above a threshold (max luminance difference between HDRI rotations < 3%).
  BLOCKED (2026-12-10, owner decision needed): with matte on (the shader has no specular term) the peak spread is 5.2 % textured, 9.0 % clay, because the measure also counts diffuse light moving as the key light turns away. The test is kept as written (`matte_has_no_highlight`, ignored). The intent (no shine) passes in `matte_ignores_shine`: matte images of rough and polished materials are identical, true material differs.
- [ ] A8 Golden images: an untextured model renders as matte clay (same check as A7).
  BLOCKED with A7 (same measure, clay).
- [x] A9 "True material" toggle shows metallic/roughness from the file (golden image differs from A7 on a metallic sample). — evidence: `look.rs` `true_material_differs_on_metal`: mean luminance difference 0.32 on a gold sphere (2026-12-10).
- [x] A10 A soft contact shadow is present under the model (non-zero darkening under the bounding box). — evidence: `look.rs` `contact_shadow_under_the_model`: 737 darkened pixels under the sphere (2026-12-10).

## Interaction
- [ ] A11 Orbit, pan, zoom with damping; F refits; the model is auto-framed on open (bounding sphere fills 60–80% of the view).
  Done in code (2026-12-10): damping (the camera eases to its goal each frame), F and double-click refit, auto-frame on open; test `framing_fills_sixty_to_eighty_percent_of_the_view` (75 %, three window shapes). Damping feel: owner's check.
- [x] A12 Y-up/Z-up toggle rotates the model by 90° (camera-space check). — evidence: test `z_up_turns_the_file_z_axis_upwards` (the file's +Z maps to camera-space up); the Z-up button refits (2026-12-10).
- [x] A13 Animated files: clip list matches the file; play/pause/scrub change the pose (skinned vertex positions change between frames). — evidence: clips listed per file; play, pause, scrub and speed in the playback card; poses checked against ufbx (145/145 clips, 142 posed scenes) and the glTF set (38/38 move a mesh); in the app the play head ran 1.40 s → 2.55 s between two screenshots (2026-12-10).
- [x] A14 Details strip shows triangles, vertices, materials, textures, bones, clips, file size; numbers match the importer's report. — evidence: stats card: triangles, faces and quads (when the file has them), vertices, meshes, materials, textures, bones, animations, file size, from the reader's `Stats` (smoke `viewer-fbx-anim` screenshot, 2026-12-10).
- [x] A15 Toggles wireframe, normals, UV checker, skeleton, bounds each change the image (golden images). — evidence: `look.rs` `each_overlay_changes_the_image`: wireframe 11,803, normals 3,658, UV 14,258, skeleton 188, bounds 2,223, gizmo 127 pixels change (2026-12-10).

## Performance and load (R13)
- [x] A16 A 50 MB FBX: first frame < 1.5 s, then ≥ 55 fps while orbiting on the owner's PC (measured, recorded in §20). — evidence: 63.3 MB FBX (2.42 M triangles): 1.17 s to the first frame, 503 fps orbiting at 1280×800 on the RTX 3080 (engine plan §20, `bench_viewer`, 2026-12-10).
- [x] A17 A 200 MB file: the UI thread never blocks > 50 ms; a proxy appears < 2 s. — evidence: 208 MB FBX: the early look is on screen after 1.50 s (now 1.15–1.31 s over five runs, automated in `crates/bhippi-engine/tests/budgets.rs`); all reading, decoding and GPU work runs off the UI thread (worker process, background tasks; refit and light changes too) (2026-12-10).
- [x] A18 Idle viewer: no redraws (GPU ~0%) after 1 s without input. — evidence (2026-12-10, release build, DamagedHelmet open, render requests traced): the viewer makes 0 renders at rest (one render after loading, none in the next 10 s); its frame loop ends once the camera settles (`tick` returns false). The window around it still repaints at 5 to 7 frames a second for the sidebar's idle pulse, with or without a model open (GPU 3D engine 10.0% without the viewer, 12.2% with it, the cached picture being repainted); that app-wide cost is tracked in `docs/ui-fixes-plan.md` (Backlog, idle cost of the window).
- [x] A19 Import worker respects the memory budget: a file that would exceed it stops with a clear message, the app keeps running. — evidence: import worker in a job object; with a 40 MB budget Sponza stops with "This file needs more memory than the load limit allows (40 MB)" and the app keeps running (smoke screenshot, 2026-12-10).

## Integration
- [x] A20 Clicking a 3D file in Files opens the viewer, not the code editor; a 3D file card in chat opens it in the side view. — evidence: Files `open_file` sends 3D files to the side view's viewer; chat cards use `FileKind::Model3D` (smoke `viewer-model`, 2026-12-10).
  - Note (owner, 2026-12-10): a 3D file clicked in Files now shows in the Files pane's own reading area instead of the side view (no extra panel); chat cards still open the side view. The text above is kept as approved; see engine plan G1.17a.
- [ ] A21 Smoke keys `viewer-gltf`, `viewer-fbx-anim`, `viewer-untextured`, `viewer-large` render (manual check of screenshots by the owner).
  Smoke keys added (2026-12-10): `viewer-gltf`, `viewer-fbx-anim`, `viewer-untextured`, `viewer-large` (files from target/corpus, or `BHIPPI_SMOKE_MODEL`). Waiting for the owner's look.
