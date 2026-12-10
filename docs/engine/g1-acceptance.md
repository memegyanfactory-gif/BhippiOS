# G1 acceptance tests (3D file viewer)

Status: **approved by the owner on 2026-12-10** (engine plan task G0.10). After approval these are not edited to make them pass (engine plan rule 7).

Each line becomes an automated test unless marked *manual*.

## Opening files
- [x] A1 Every file in the Khronos glTF-Sample-Assets "glTF-Binary" and "glTF" sets opens without error or panic (corpus test). — evidence: `crates/bhippi-formats/tests/gltf_corpus.rs`, 276 of 276 open (2026-12-10).
- [x] A2 Every file in the ufbx public test set that ufbx itself loads opens in our viewer (corpus test). — evidence: `crates/bhippi-formats/tests/fbx_corpus.rs`, all 747 open with the same counts; placement 624/624; animation 145/145 (2026-12-10).
- [ ] A3 Every non-malformed file in usd-wg/assets opens; every malformed one gives a readable error, never a panic.
- [ ] A4 OBJ+MTL, STL (ASCII and binary), PLY (ASCII and binary), 3MF, VOX sample files open with correct triangle counts (golden numbers checked in).
- [ ] A5 A file with a wrong extension or garbage bytes shows "Could not read this file: <reason>" and the app stays responsive.

## Look (owner's rules R4)
- [ ] A6 Golden images: the HDRI is never visible in the background (background pixels equal the pane colour or transparent).
- [ ] A7 Golden images: a textured model rendered with the matte rule has no specular highlight above a threshold (max luminance difference between HDRI rotations < 3%).
- [ ] A8 Golden images: an untextured model renders as matte clay (same check as A7).
- [ ] A9 "True material" toggle shows metallic/roughness from the file (golden image differs from A7 on a metallic sample).
- [ ] A10 A soft contact shadow is present under the model (non-zero darkening under the bounding box).

## Interaction
- [ ] A11 Orbit, pan, zoom with damping; F refits; the model is auto-framed on open (bounding sphere fills 60–80% of the view).
- [ ] A12 Y-up/Z-up toggle rotates the model by 90° (camera-space check).
- [ ] A13 Animated files: clip list matches the file; play/pause/scrub change the pose (skinned vertex positions change between frames).
- [ ] A14 Details strip shows triangles, vertices, materials, textures, bones, clips, file size; numbers match the importer's report.
- [ ] A15 Toggles wireframe, normals, UV checker, skeleton, bounds each change the image (golden images).

## Performance and load (R13)
- [ ] A16 A 50 MB FBX: first frame < 1.5 s, then ≥ 55 fps while orbiting on the owner's PC (measured, recorded in §20).
- [ ] A17 A 200 MB file: the UI thread never blocks > 50 ms; a proxy appears < 2 s.
- [ ] A18 Idle viewer: no redraws (GPU ~0%) after 1 s without input.
- [ ] A19 Import worker respects the memory budget: a file that would exceed it stops with a clear message, the app keeps running.

## Integration
- [ ] A20 Clicking a 3D file in Files opens the viewer, not the code editor; a 3D file card in chat opens it in the side view.
- [ ] A21 Smoke keys `viewer-gltf`, `viewer-fbx-anim`, `viewer-untextured`, `viewer-large` render (manual check of screenshots by the owner).
