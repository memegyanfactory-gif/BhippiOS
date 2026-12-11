# Bhippi Game Engine — plan

**Status: PLANNING DONE, BUILDING NOT STARTED.** Phase G0 is next (§17).
Written 2026-12-09, rewritten 2026-12-10 after the owner's decisions and eight research passes.
Companion plans: [`docs/mac-plan.md`](mac-plan.md) (everything about macOS and iOS), [`docs/ui-fixes-plan.md`](ui-fixes-plan.md) (app polish done before engine work).

How progress is shown: every piece of work in this file is a checkbox. `- [ ]` is not done, `- [x]` is done and verified (§0.3 says what "verified" means). The phase table in §17.0 is the one-glance summary. Open this file at any time to see exactly what is finished.

---

## 0. Read this first — rules for whoever builds this (human or AI)

These rules are binding. They are short on purpose. Everything else in the file is reference you look up when you need it.

### 0.1 The rules

1. **This file is the source of truth.** Build only what a checkbox here asks for. If something is missing, add it here first (rule 9), then build it.
2. **One task at a time.** Pick the first unticked task of the current phase whose dependencies are ticked. Finish it, verify it, tick it, commit it. Then the next.
3. **Never tick a box without evidence.** Evidence is a test name that passes, a command and its output, a screenshot, or a measurement written into §20. Put the evidence reference after the box: `- [x] G1.4 … — test: import::fbx::corpus_opens_all`.
4. **Never invent.** No made-up crate names, versions, APIs, file paths or results. Check `Cargo.lock`, docs.rs, or the source. If you cannot check something, write `[unverified]` and add it to §19.
5. **Use what exists in Rust when it is good; write it ourselves when it is not.** §15 says which, item by item. Do not add a dependency that §15 does not list without adding a row first. No GPL, LGPL, AGPL or "source-available" code is ever linked in. MPL-2.0 only unmodified and listed.
6. **No code from other game engines** (Unreal, Unity, Godot, Bevy, Fyrox, Blender). Reading their docs for ideas is fine. Copying code is not.
7. **Tests are written before or with the feature, never after it is "done".** Once a phase's acceptance tests are agreed (§16.2), do not edit them to make them pass. If a test is wrong, say so in the change log (§21) and get the owner's OK.
8. **Stuck? Report, do not fake.** If a task cannot be done as written, stop, write a `BLOCKED:` line under the task saying why and what you tried, add it to §19, and move to the next independent task. A blocked task is honest; a faked one is a failure.
9. **Change control.** Changing scope, a decision (§2) or a phase's "done when" needs the owner's approval. Log every change in §21 with date and reason. Fixing typos and adding detail that does not change scope needs no approval.
10. **Respect the machine.** Max 5 parallel helpers, `CARGO_BUILD_JOBS=3` each when parallel, GPU under 200 W (CPU-only renders and bakes on the owner's PC), engine work obeys the system-load limit (§5.6).
11. **Keep the companion plans true.** When something major lands, update this file's checkboxes, §20 measurements, and `docs/mac-plan.md` §10 (Windows-only code register) in the same commit.
12. **Before every commit**: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and the smoke run from `docs/HANDOFF.md`. All must pass.

### 0.2 Session ritual

Start of a session:
1. Read §0, §17.0 (phase table) and the current phase's task list.
2. `git log --oneline -15` and `git status` to see what changed.
3. Run the tests for the current phase. If any fail, fixing them is the first task.

End of a session:
1. Every task you finished is ticked with evidence.
2. Anything half-done has a `WIP:` note under it saying exactly where it stopped.
3. Measurements go in §20, discoveries in §19, scope changes in §21.
4. Commit.

### 0.3 What "done" means

A task is done only when all of these hold:
- the code is merged on `main` and the build is green (rule 12);
- its tests exist, run in CI, and pass;
- anything visible has a smoke screenshot key (`pane-game-*`, `viewer-*`, …);
- the evidence reference is written after the checkbox.

A phase is done when every task is ticked, the phase's **exit gate** (listed with each phase) passes, and the owner has seen the result.

---

## 1. What we are building

A game engine and a full 2D/3D creation suite inside Bhippi, made so that the user's own AI agent can build complete games from a chat message, and so that a person can do everything by hand too.

### 1.1 The owner's goals (requirements register)

Each requirement has an ID. Phases refer to these IDs; a requirement is ticked only when every phase item serving it is ticked.

| ID | Requirement | Where | Lands in |
|---|---|---|---|
| R1 | From a chat message the agent plans, builds, tests and finishes a game, phase by phase | §7 | G2 |
| R2 | Game pane is just a viewport with Play; everything else hidden until asked for | §8 | G2 |
| R3 | Clicking any 3D file in Files shows a rotatable, well-lit preview (all common formats) | §9 | G1 |
| R4 | Viewer: HDRI lights but is not shown; textured and untextured models matte; dark/transparent background | §9.1 | G1 |
| R5 | Own full 3D suite at Blender/Maya level; no other software needed | §10 | G3, G5, G7 |
| R6 | Texturing and UVs at Substance Painter level | §10.3 | G3, G7 |
| R7 | Full, in-depth 2D alongside full 3D | §11 | G2, G3, G5 |
| R8 | The only AI is the user's chat agent; no downloaded AI models | §10.4 | all |
| R9 | Blender used only when the user explicitly asks, using their own install | §10.5 | G3 |
| R10 | Asset library: owner's base meshes, generated assets, recipes, HDRIs, smart materials | §12 | G3 |
| R11 | QA mode with levels; visual comparison with reference images; asks the user after each round | §7.6 | G3 |
| R12 | Planning first; fixed folder structure; documented; phases with gates | §7 | G2 |
| R13 | System-load limit, default 80%, adjustable | §5.6 | G1, G3 |
| R14 | Physics, gravity, particles, animation, ragdolls, all major engine systems | §13 | G2–G8 |
| R15 | Own render engine; PBR; MaterialX/OpenPBR | §13 | G1, G7 |
| R16 | Export: Windows, Android, Web; iOS and macOS via the Mac plan | §14 | G2, G6 |
| R17 | Play in a built-in simulator (pane, phone presets, Android emulator) | §14 | G2, G6 |
| R18 | Read and write Alembic with our own Rust reader | §9.3 | G3 |
| R19 | Fast, AI-understandable, reliable; each piece the best we can make | §4, §16 | all |
| R20 | Free, nothing extra to install | §4 | all |

- [ ] R1 · - [ ] R2 · - [ ] R3 · - [ ] R4 · - [ ] R5 · - [ ] R6 · - [ ] R7 · - [ ] R8 · - [ ] R9 · - [ ] R10
- [ ] R11 · - [ ] R12 · - [ ] R13 · - [ ] R14 · - [ ] R15 · - [ ] R16 · - [ ] R17 · - [ ] R18 · - [ ] R19 · - [ ] R20

### 1.2 Honest scale

Unreal, Unity, Blender and Maya are each thousands of person-years. "Everything they have" is the destination. The phases put the AI loop and a playable, exportable game first (G0–G2), then the creation suite (G3), then depth. Every phase ends in something the owner can use.

---

## 2. Decisions (all made; change only through rule 9)

- [x] **D1 From scratch** — our own engine, renderer, scene format, editor, tools and suite. Free, permissive low-level libraries are allowed where §15 says USE (GPU access, physics solver, audio output, some decoders), each behind our own interface so it can be replaced. (2026-12-10)
- [x] **D2 Script language** — TypeScript, because AI writes it most reliably among the options; G0 task G0.6 confirms with a test across providers. (2026-12-10)
- [x] **D3 Modeller** — our own suite (`bhippi-geom`); the free Manifold algorithm (via the pure-Rust port) is accepted for booleans. (2026-12-10)
- [x] **D4 iOS** — deferred for the Windows build; the full iOS route is in `docs/mac-plan.md`. Until then iPhones get the Web export. (2026-12-10)
- [x] **D5 Base meshes** — the owner's meshes (distribution licence OK, may be unrigged) become the first library pack; auto-rigging adds skeletons in G5. Files still to be supplied. (2026-12-10)
- [x] **D6 2D** — full and in depth, equal to 3D. (2026-12-10)
- [x] **D7 Location** — this file lives at `docs/game-engine-plan.md`. (2026-12-10)
- [x] **D8 Load limit** — default 80%, range 50–95%, a **whole-PC ceiling**: the engine backs off when other programs are busy, with a small floor so jobs still progress. (2026-12-10)
- [x] **D9 AI models** — none downloaded or bundled; the user's chat agent does all AI work. (2026-12-10)
- [x] **D10 HDRIs** — the three Poly Haven HDRIs (CC0) ship with the app. (2026-12-10)
- [x] **D11 Viewer** — textured and untextured models both matte. (2026-12-10)
- [x] **D12 Blender exception** — only on the user's explicit request, using their own install. (2026-12-10)
- [x] **D13 Mac** — a full Mac plan lives in `docs/mac-plan.md` and is kept current. (2026-12-10)

---

## 3. Names (fixed so nothing collides)

| Thing | Name |
|---|---|
| Pane | **Game** (`PaneTab::Game`, key `game`, icon `Gamepad`) |
| Settings page | **Settings › Game engine** (`game.*` keys) |
| Agent tools | `game_*`, `scene_*`, `model_*`, `paint_*`, `draw_*`, `asset_*`, `library_*`, `engine_docs` (seen as `mcp__bhippi__…`) |
| Viewer | `model_view.rs`, `FileKind::Model3D`, smoke keys `viewer-*` |
| Smoke keys | `pane-game-*`, `viewer-*`, `model-*`, `paint-*`, `draw-*` |
| Project marker | `game.json` at the project root |
| Words in the UI | "game", "scene", "play", "asset", "library". Never "level editor", "Unity", "Unreal" |

---

## 4. Principles

1. **AI-first.** Every capability is a typed command with a schema, a dry-run, and an error that says what to do next. A person's click and the agent's tool call run the same command.
2. **Rust-first: use what exists, write what is missing** (§15). Where Rust has nothing good, we write it ourselves, to the standard of the best tool in that field.
3. **Fast.** The agent never compiles Rust. Engine and suite are precompiled; scripts hot-reload in milliseconds.
4. **Text projects.** Scenes, prefabs, UI, materials and plans are versioned JSON with published schemas. Nothing lives only in editor memory.
5. **Deterministic.** Fixed timestep, seeded randomness, frame stepping, so tests and replays give the same result every run.
6. **Nothing to install.** No Blender, no Node, no AI models. Bundled helpers are fine.
7. **Simple UI.** Viewport first, everything else behind "More".
8. **Gentle on the machine.** Render only when needed, frame caps, the load limit (§5.6).
9. **Licences clean.** MIT, Apache-2.0, BSD, Zlib, CC0, 0BSD, Unlicense, BSL-1.0 linked; MPL-2.0 only unmodified; copyleft never.

---

## 5. Architecture

### 5.1 Crates

Kept to a few crates so the workspace stays fast to build on a weak machine; each is split into modules.

| Crate | Contents |
|---|---|
| `bhippi-engine` | Runtime: world (our own entity/component store and scene tree), renderer (wgpu), physics bridge, animation runtime, particles, audio, input, UI (taffy + parley), script host (QuickJS), 2D systems, save, networking later |
| `bhippi-geom` | Creation suite core: n-gon mesh kernel, modifiers, booleans, subdivision, curves, sculpt, UVs, bake, paint layers, rigging, 2D raster/vector, command system and history, checks |
| `bhippi-formats` | Readers/writers: glTF/GLB, FBX, OBJ, STL, PLY, 3MF, USD, COLLADA, VOX, VRM, BVH, **Alembic (our own)**, **.blend (our own semantic layer)**, textures (EXR, HDR, KTX2, DDS, Basis), 2D (Aseprite, Tiled, SVG, PSD) |
| `bhippi-governor` | Hardware detection, live load sampling, budgets, job objects, power/thermal (Windows now; macOS in mac-plan) |
| `bhippi-player` | Binary: runs a game. Modes: editor-hosted (frames to the pane), headless (tests), standalone (exported games) |
| `bhippi-game` | Host side, no UI: project detection, plan ledger, player and worker processes, frame transport, library, export, the Blender bridge |
| `bhippi-mcp/src/game.rs` | Agent tools (§6) |
| `app/src/workspace/game_pane.rs`, `model_view.rs`, `app/src/game.rs` | Pane, viewer, shared host (like `mobile.rs`) |

### 5.2 Processes

```
Bhippi (GPUI host)  ── control (JSON lines over a local pipe) ──►  bhippi-player   (game, editor view)
      ▲                ◄── frames (shared-memory ring) ─────────
      │                                                     ──►  bhippi-player --worker   (imports, bakes, sims, exports)
  agent tools (MCP) and the user's clicks call the same host      (both inside a Windows job object: §5.6)
```

- The GPUI host is never inside the job and never throttled.
- A crashing game or import cannot take Bhippi down; the host restarts the child and reports the error.

### 5.3 Frame transport

- The player renders offscreen with wgpu, reads back BGRA, writes into a shared-memory ring (`CreateFileMappingW`; the `shared_memory` crate is stale since 2022, so we write ours), the pane paints it as a GPUI image exactly like `mobile_pane.rs`.
- Readback cost is about 2–3 ms per 1080p frame on desktop GPUs (third-party numbers); G0.1 measures it here.
- Plan B if too slow: unsafe wgpu-hal shared texture (DX12 shared handles). On macOS, IOSurface + GPUI `surface()` gives zero-copy (mac-plan §7).
- Editor idle: render only on change. Playing: 30 or 60 fps cap.

### 5.4 Project layout (enforced by the validator)

```
my-game/
  PLAN.md               human-readable plan (generated from plan.json, plus notes)
  plan.json             the plan ledger: requirements, phases, tasks, tests, evidence, status (§7.3)
  docs/                 one short page per system
  game.json             name, 2D/3D, start scene, targets, quality tier, engine version
  scenes/*.scene.json   entity trees
  prefabs/*.prefab.json
  scripts/*.ts          gameplay code
  ui/*.ui.json          HUD and menus
  materials/*.mat.json
  assets/models|textures|audio|sprites|tiles|fonts/
  tests/*.test.ts       acceptance tests (locked after approval, §7.4) and unit tests
  .bhippi/              cache, evidence, run logs (not committed)
```

- Every JSON file carries `"$schema"` and `"version"`; the engine migrates old versions forward and refuses unknown future ones with a clear message.
- Names: lowercase, hyphenated, one prefab/script per file. Wrong folder, unused asset, dangling reference: validator error with the fix.

### 5.5 Scripting stack

| Part | Choice | Notes |
|---|---|---|
| VM | QuickJS-NG through `rquickjs` | Same VM on Windows, Android, iOS (interpreter only, App Store safe), Web. ~5× faster than Boa. Android/iOS bindings generated at engine build (`bindgen`) |
| Type check | TypeScript 7 native checker, bundled helper, kept alive in LSP mode | No Node. G0.6 compares with the Rust port `tsrs` in-process and picks one |
| Transpile | `oxc_transformer` | TS → JS, source maps, `.d.ts` checks |
| API | `engine.d.ts` generated from Rust (`schemars` + `ts-rs`) | Small, typed, documented with examples |
| Sandbox | memory limit, stack limit, interrupt handler per frame; seeded `Math.random`, `Date`, timers; no file/network access | Deterministic |
| Hot reload | per-file, keeps entity state | Errors return file, line, column, message, suggested fix |

### 5.6 System-load limit (`bhippi-governor`)

Setting: **Settings › Game engine › System load limit**, default **80%**, range 50–95%, whole-PC ceiling (D8). Applies to the player, workers, imports, bakes, sims, renders, exports. Not to exported games on players' devices.

| Resource | Windows mechanism | Hard or steered |
|---|---|---|
| CPU | Job object `HARD_CAP` as a backstop a few points above the target; the real target is met by sizing worker pools and pacing work; below-normal priority; EcoQoS for background jobs | Hard backstop + steered target |
| RAM | Job memory limit as a backstop; a lower notification limit triggers cache eviction and chunking; a child that hits the backstop is restarted with a clear message | Hard backstop + steered |
| Video memory | No OS cap: our own budget = min(limit × VRAM, DXGI budget); wgpu `MemoryBudgetThresholds` makes creation fail early; textures stream down | Self-enforced |
| GPU load | No OS cap exists: a control loop on per-process GPU-engine counters adjusts frame cap, render scale and work per frame | Steered only (hovers near the limit) |
| Heat, battery | Power-status notifications; processor `MhzLimit` polled; on battery or throttling the limit tightens one step (switchable) | Steered |

- Hardware read on first run picks a quality tier (Low/Medium/High).
- Long jobs show progress, Pause, and "held at 80%" when slowed.
- `game_perf` tells the agent current load and headroom; tools refuse jobs that cannot fit, with the reason.
- macOS: mac-plan §8 (no hard CPU cap exists there; steered by QoS and pacing).

---

## 6. The AI contract (how agents use the engine without guessing)

### 6.1 Tools

| Group | Tools |
|---|---|
| Status | `game_status` — current project, phase, next task, its rules, failing checks. **Agents call this first and after every few steps** (just-in-time context) |
| Docs | `engine_docs { query }` — searches the engine API, component schemas, commands and recipes; returns exact signatures and examples. Unknown names return "did you mean …" |
| Plan | `game_plan_get`, `game_plan_write` (draft only), `game_plan_amend` (logged; scope changes need user approval), `game_blocker` (report a blocker honestly) |
| Project | `game_new` (from template; refuses without an approved plan), `game_validate` |
| Scene | `scene_get` (compact tree, paged), `scene_patch` (by stable ID; `dry_run` option) |
| Run | `game_run`, `game_stop`, `game_step { frames, seed }`, `game_input` (semantic actions), `game_query`, `game_screenshot`, `game_logs`, `game_perf` |
| Test | `game_test` (runs tests, records evidence), `game_replay` (recorded input; also run with no input as a control) |
| Gate | `game_phase_check` (runs the gate, §7.5) and `game_phase_complete` (only succeeds if the check passed) |
| Assets | `model_run`, `paint_run`, `draw_run` (command lists), `asset_import`, `asset_inspect`, `asset_render`, `library_search`, `library_add`, `blender_run` (only after the user asked, §10.5) |
| Lighting | `environment_set`, `lighting_bake` |
| Ship | `game_export { target }` |

### 6.2 Error format (every tool)

```json
{ "ok": false,
  "error": { "code": "unknown_component", "where": "scenes/level-1.scene.json:/entities/14/components/rigidbdy",
             "message": "No component named 'rigidbdy'.",
             "did_you_mean": ["rigidbody"], "fix": "Rename the key to 'rigidbody'." } }
```

### 6.3 Guarantees

- Schemas for every file and command, served by `engine_docs` and as JSON Schema files.
- `dry_run` on every write.
- Same seed + same input = same result (physics `enhanced-determinism`, seeded scripts).
- Outputs are short by default and paged; big results go to a file the tool names.
- The agent edits scripts and JSON with its normal file tools; the engine validates on save and reports errors on the next tool call.

---

## 7. Planning first, gates and QA levels (for games the user asks for)

Research shows the main ways AI game builds fail: requirements silently dropped, "done" claimed when it is not, tests edited to pass, invented APIs. Each step below exists to stop one of those, and the important ones are **enforced by the engine's tools**, not by instructions alone.

### 7.1 Step 1 — Understand
The agent reads the request and any images. It asks only what it cannot sensibly decide (2D or 3D, platform, style, session length), at most a few short questions. Anything left unclear is written as `NEEDS CLARIFICATION` in the plan, never guessed.

### 7.2 Step 2 — Write the plan
`game_plan_write` creates `plan.json` and renders `PLAN.md` from a fixed outline:

| Part | Contents |
|---|---|
| Summary | Three sentences, platforms, controls |
| Requirements | Numbered `G-R1…`, each written as a testable sentence ("When the player touches a coin, the score increases by 1") |
| Content list | Every scene, character, prop, HUD screen, sound and effect: library / to make / provided |
| Art and lighting | Style, palette, materials, HDRI or lighting mode |
| Structure | Exact folder tree and file names; which script owns which behaviour |
| Budgets | Frame rate, triangles, texture memory per target |
| Phases | Each with tasks, the requirements it serves, its acceptance tests, its gate |
| Open questions | Items still `NEEDS CLARIFICATION` |

Plan size scales with the request: **S** (one screen, one phase, e.g. Pong), **M** (3–4 phases), **L** (6 phases). This keeps small games quick.

### 7.3 The plan ledger (`plan.json`)
Machine-readable state next to the prose. Every requirement, task and test has an ID and a status. **Only the engine's verifier sets `passed`**; the agent cannot write it. The Plan panel in the pane shows these as ticking checkboxes, live.

### 7.4 Step 3 — Approve, then lock the tests
- The plan opens beside the chat. Size S starts after it is shown; M and L wait for the user's approval.
- For each phase the agent first writes the acceptance tests (`tests/*.test.ts`), the user (or QA level ≥2 reviewer) approves them, and they become **read-only to the agent**. Changing a locked test needs `game_plan_amend` with a reason and the user's OK.

### 7.5 Step 4 — Build phase by phase, behind a gate
Default phases: 1 Skeleton (grey boxes, core loop playable) · 2 Gameplay · 3 Assets · 4 UI/HUD · 5 Polish · 6 Performance and export.

`game_phase_complete` succeeds only when `game_phase_check` passes:
- [ ] validator clean (structure, references, names, schemas)
- [ ] the phase's locked tests pass, and every requirement of the phase maps to at least one passing test
- [ ] replays pass, and the same replay with **no input** does not pass (proves the test checks real behaviour)
- [ ] budgets hold on the target quality tier
- [ ] screenshots recorded as evidence
- [ ] `docs/` pages for touched systems exist
- [ ] the ledger shows no unmapped requirement and no open `NEEDS CLARIFICATION` for this phase

A failed check returns the exact failing items. The agent fixes them inside the phase.

### 7.6 QA levels
Shown on the composer's QA button and in Settings › Game engine. The gate (§7.5) always runs; levels add review on top.

| Level | Name | What runs at each phase gate | Default for |
|---|---|---|---|
| 0 | Gate only | The mechanical gate | Quick experiments |
| 1 | Standard | Gate + the agent checks the phase against the plan's requirements one by one and lists any gap | **Default** |
| 2 | Thorough | Level 1 + a **fresh-context reviewer** (a second, read-only session that sees only the plan, the code and the evidence, never the builder's reasoning) checks requirement coverage; visual comparison with references | QA button on |
| 3 | Strict | Level 2 + visual rounds that ask the user after each round ("Good now, or improve further?" with before/after images); performance checked on every export target; reviewer must sign off before export | Final builds |

The reviewer reports gaps as tasks; it cannot tick anything itself.

### 7.7 Keep the plan true
User changes their mind → `game_plan_amend` first, then the game. A blocked item → `game_blocker` (shows in the Plan panel; the agent moves to the next independent task). Because the plan holds the whole state, a new chat or a different provider continues from `plan.json` alone.

---

## 8. The Game pane

- Default: **only the viewport**. Top right: **Play**; when playing, Pause / Step / Stop (stop restores the scene exactly).
- Device chip: Desktop, Phone portrait/landscape, Tablet (safe areas, touch emulation).
- **More**: Plan (live checklist), Scene, Inspector, Library, Console, Stats, Export, Settings. Panels slide over the viewport edge; none open by default.
- Empty state: "Describe a game in chat, or open a project", plus template tiles (3D and 2D).

### 8.1 Editing in the viewport
- Click to select (outline), floating strip with key values, full inspector under More.
- Gizmos W/E/R, snapping, F to frame, duplicate, delete, undo/redo for everything.
- **HUD editing**: click a HUD element, drag/resize, double-click to edit text, anchors, safe-area guides; works while paused.
- Drag from Library or Files to place. "Ask about this" puts the selection into the chat composer.
- Modes of the same viewport: **Scene**, **Model** (§10), **Paint** (§10.3), **Draw** (§11.2). Every edit writes the same files the agent edits.

---

## 9. 3D file viewer

Click a 3D file in Files or a 3D file card in chat: orbit/pan/zoom, auto-frame, studio HDRI lighting, clip picker with play/scrub for animated files. Hidden details strip: triangles, vertices, materials, textures, bones, clips, size, warnings. Toggles in More: wireframe, normals, UV checker, skeleton, bounds, true material. Same renderer and importer as the engine.

### 9.1 Look and HDRIs
| File (source: Poly Haven, CC0) | Use |
|---|---|
| `studio_small_09_4k.exr` (17.7 MB) | Default viewer light |
| `ferndale_studio_11_4k.exr` (78.4 MB) | Stronger highlights |
| `historic_cloister_passage_4k.exr` (22.0 MB) | Daylight |

- Originals go to `assets/hdri/src/` (copied from the owner's Downloads in G1); the app ships pre-filtered irradiance + specular maps, a few MB each.
- HDRI lights but is never shown; background transparent or dark; soft contact shadow.
- Textured models: reflections near zero (matte). Untextured: neutral matte clay. "True material" toggle shows real values.

### 9.2 HDRIs in games
Library section "Lighting". Scene `environment` modes: **Live** (lights every frame, shown or hidden), **Baked** (lightmaps/probes, then not needed at runtime), **None**. Tools `environment_set`, `lighting_bake`. QA and preview renders use the default studio HDRI so results are judged under the same light.

### 9.3 Formats
Everything converts to our cached internal form (glTF-compatible, content-hashed); viewer and engine read only that.

| Format | How (see §15 for the verdict) | Phase |
|---|---|---|
| glTF/GLB | `gltf` + our GLB writer; Draco via `draco-core` after validation; meshopt decoder ours | G1 |
| OBJ+MTL, STL, PLY, 3MF, VOX | `tobj`, `stl_io`, `ply-rs-bw`, `threemf`, `dot_vox` | G1 |
| FBX (binary + ASCII) | `ufbx` bridge now; evaluate pure-Rust `fbx-rs` against ufbx on the corpus; our own FBX writer | G1 / G3 |
| USD/USDA/USDC/USDZ | `openusd` + `openusd-schemas` | G1 |
| COLLADA | `dae-parser` + our scene interpretation | G2 |
| VRM, BVH, 3DS, X3D | VRM types + our runtime; our BVH and 3DS readers; X3D low priority | G3+ |
| **Alembic** | **Our own reader/writer** (`bhippi-formats::alembic`), §9.4 | G3 |
| **.blend** | `blend` crate for the raw block layer as a bridge; **our own semantic layer** (meshes from attribute storage, materials, armatures, actions, object tree); later our own hardened parser | G3 |
| Splats, point clouds | LAS/LAZ, PCD crates; our `.splat` and SPZ v4 | G8 |
| Textures | `exr`, `image`/HDR, `ktx2` (+ our writer), `dds`, Basis transcode bridge; BC6H/ASTC/ETC2 encoders bridged, later ours | G1 / G6 |
| MaterialX | **our own** document model and WGSL generation | G7 |

### 9.4 Our Alembic implementation (R18)
- **Container (Ogawa):** magic `Ogawa`, frozen byte, version, root offset; groups of u64 child offsets (top bit = data); data = size + bytes; little-endian. Memory-mapped, lazy, bounds-checked on every offset (upstream fixed fuzzer overruns as late as 2026).
- **Core layer:** archive metadata, time samplings, indexed metadata, object and property headers (bit-packed), 16-byte sample digests, first/last-changed sample mapping, scalar-or-array duality, array samples with optional dims.
- **Schemas:** Xform (ops, inherits, animated channels), PolyMesh (P, face indices/counts, uv, N, velocities, topology changing per frame), SubD (creases, corners, holes, scheme), Curves, Points, Camera, FaceSet, GeomParams (indexed or plain), visibility.
- **Not supported:** legacy HDF5 archives (rare since 2013); the viewer says so.
- **Writer:** Ogawa writer for meshes, transforms, cameras and vertex caches (export from our suite).
- **Size:** about 4–6k lines with tests.
- **Proof:** Blender test-data Alembic files and archives generated by the reference tools on our side, compared sample by sample; fuzzing with `cargo-fuzz`.

---

## 10. The 3D creation suite (`bhippi-geom`)

### 10.1 Design rules
- **Every operation is a command** with typed parameters and precise errors (`bevel { edges, width, segments }`). Tools, shortcuts and the agent call the same commands.
- **Non-destructive:** base shape + modifier stack + command history, saved as text; edit step 3 of 40 and the rest replays.
- **Checked after every step:** holes, flipped faces, self-intersections, stray vertices, UV overlap/stretch, weight errors, budgets, each linked to the command that caused it.
- **Game-ready by construction:** scale, pivot, budgets, LODs, collision shapes, materials match the engine.

### 10.1a Node-based and modular (owner, 2026-12-10)
Owner: "it should work like nodes, understand how Blender works … add a plane, then a normal map, then a displacement map so pebbles show on the ground … connecting a node adds a layer, so nothing is destructive … modular is the way to go … like Quixel for texturing and Blender for nodes … it may not create the mesh, it can be created through nodes."

So the suite is **graph-first**: every asset is a node graph, and the mesh, textures and placement are its outputs, recomputed on change.

- [ ] N1 **Geometry nodes** (Blender Geometry Nodes / Houdini style): primitives, transforms, booleans, subdivide, displace (from any texture node), scatter on surface (density from masks, slope, height, curvature), instance on points, random variation (seeded), realize, merge, LOD, collision. A ground can be: Plane → Subdivide → Displace(height map) → Scatter small stones (instances) → Scatter big stones (mask: avoid paths) → output.
- [ ] N2 **Material and texture nodes**: image, noise, voronoi, gradients, blends, masks, normal-from-height, height blend, layer stacks as nodes; output PBR channels. Displacement drives real geometry (tessellated or via geometry nodes) or parallax/normal in the game.
- [ ] N3 **Object-aware materials (Quixel-style)**: roughness, wetness, dirt, moss and wear come from the object and scene (curvature, AO, world height, slope, contact with ground, distance to other objects), not baked into a single texture. Blending stones into ground (height blend at contact, moss on top faces, dirt in crevices) happens in nodes and updates when objects move.
- [ ] N4 **Layers = nodes**: the Paint mode layer stack (§10.3) is a view of a node chain; adding a layer adds a node; hand-painted masks are image nodes. Nothing is destructive.
- [ ] N5 **Assemblies**: scenes built from modular pieces (kits, scatter systems, splines for paths/roads/walls) with parameters, each a reusable graph saved in the library.
- [ ] N6 **For the agent**: graphs are text (`*.graph.json` with schema), edited by `graph_*` commands (add node, connect, set param, expose param); `engine_docs` lists every node type with inputs/outputs; validator catches type mismatches and cycles with `did_you_mean`.
- [ ] N7 **Bake when needed**: any graph can be baked to static meshes/textures for export and phones, keeping the graph for later edits.
- [ ] N8 **Industry order** encoded as recipes: terrain base → large forms → medium rocks → small debris → texture/paint blending → foliage → lighting; recipes in `engine_docs`.

Phasing: N2, N4 core and N6 land with G3 (texturing core); N1 scatter/instance/displace core lands in G3 as well (terrain and ground recipe is G3's exit test); N3, N5, N7, N8 complete in G7. Tasks are added to G3 (G3.31–G3.34) and G7 (G7.15–G7.17).

### 10.2 Feature tiers
| Area | Core (G3) | Full (G5, G7) | Beyond (G8+) |
|---|---|---|---|
| Polygon modelling | n-gon half-edge kernel (ours), primitives, loop/ring select, extrude, inset, bevel, loop cut, knife, bridge, fill, merge, dissolve, mirror, booleans | snapping, proportional editing, creases, custom normals, retopology | quad remesh from sculpt |
| Modifiers | mirror, array, solidify, subdivision, bevel, boolean, decimate, triangulate | lattice, curve deform, shrinkwrap, displace, weld, skin, screw, remesh, data transfer | procedural geometry node graph |
| Curves/surfaces | Bezier, poly, text, sweep, loft, revolve | NURBS (curvo), curve-to-mesh | trims, STEP import |
| Sculpting | — | brushes, masks, symmetry, multires, dynamic topology | layers, voxel remesh, cloth/pose brushes |
| UVs | auto unwrap, seams, packing, texel density, checker | full UV editor, UDIM | — |
| Materials/texturing | §10.3 core | §10.3 full | film-quality layering |
| Rigging | — | skeletons, auto weights (bone heat), weight paint, IK/FK, constraints, shape keys, one-click humanoid | muscles, facial rigs |
| Animation | — | keys, timeline, curves, dope sheet, layers, retargeting, mocap (FBX, BVH) | procedural, crowds |
| Simulation | — | rigid bodies, cloth (XPBD), bake to animation | soft bodies, fluids (salva), smoke, hair |
| Scene tools | collections, instances, measure, pivots, align | scatter, LODs, collision shapes, lightmap UVs | USD editing |
| Rendering | engine viewport; CPU preview renders | turntables, thumbnails | offline path tracer |

### 10.3 Texturing and UVs — Substance Painter level (R6)
**Paint mode** of the viewport with an optional 2D UV view.

| Part | Includes | Tier |
|---|---|---|
| Layer stack | paint/fill layers, folders, masks on anything, per-channel blend and opacity (base colour, metallic, roughness, normal, height, emissive, opacity, AO) | Core |
| Smart masks | edge wear (curvature), dirt (AO), dust (world position), thickness, slope, noise, grunge; update when the mesh or bake changes | Core |
| Smart materials | reusable layer groups adapting via masks; starter set in the library; save your own | Core |
| Baking | normal, world normal, AO, curvature, position, thickness, ID, height; cage, ray distance, anti-aliasing, match by name | Core |
| UV tools | good automatic seams, packing with padding/rotation, texel density, overlap/stretch heat maps, lightmap UV set | Core |
| Painting | on model or UV view, seamless across UV borders, full brush engine (size, flow, hardness, spacing, jitter, alphas, stencils, pressure), symmetry, lazy mouse, projection, clone/smudge/blur, fills | Full |
| Procedurals, filters | tileable noises, blur, sharpen, levels, HSL, gradient map, warp, tri-planar, anchors | Full |
| Resolution | work at 1K, export 4K/8K from the same layers; sparse tiles | Full |
| Export | presets for our engine, Unreal, Unity, Godot, glTF; padding/dilation; 8/16-bit; PNG, TGA, EXR, KTX2 | Core |
| Agent | every item is a command (`layer_add_fill`, `mask_generator`, `bake`, `uv_pack`) | Core |

Tests: bakes compared pixel by pixel with reference bakes; seam tests at every zoom; packing efficiency and overlap; round-trips into our engine and glTF viewers.

### 10.4 How the AI models and textures (R8)
No downloaded AI models. The agent decides and composes; the suite does exact geometry and pixels.
- **Modelling:** command lists → lint report + 4-view render → correct. Library items and recipes first.
- **Texturing:** unwrap/pack → bake mesh maps → smart material per part → mask-driven wear, dirt, dust, variation → render, compare, adjust.
- **Adapting to the provider:** sees images → judges renders and references by eye; cannot see images → numeric reports (colour per part, layer coverage, checks); can generate images → tileable surfaces, decals, references brought in as layers (made seamless and turned into maps by plain image maths); cannot → procedurals and smart materials.
- **Recipes:** short written guides served by `engine_docs` (block out a prop; texture metal, wood, stone, fabric, skin; common lint messages and fixes).
- **Limit stated plainly:** unique hand-painted detail depends on the provider generating images or on the user painting.

### 10.5 Blender exception (R9)
Only when the user asks in their own words. Uses the user's installed Blender as a separate process (`blender_run`: script in, `.blend` + GLB out). Never bundled or auto-downloaded; never chosen by the agent itself; missing features are reported, not routed to Blender. Result passes the same asset gate; the `.blend` is kept. Applies to that task only, unless Settings › "Prefer Blender when installed" (off by default). Load limit applies.

---

## 11. 2D in full (R7)

### 11.1 2D engine
| Area | First playable (G2) | V1 (G3–G5) | Advanced (G7+) |
|---|---|---|---|
| Rendering | sprites, atlases, layers, sort order, 2D camera (zoom, follow, shake), pixel-perfect, 9-slice, text | parallax, 2D lights/shadows, normal-mapped sprites, blend modes, sprite shaders, vector shapes (lyon) | distortion, 2D GI, streaming worlds |
| Tilemaps | square grids, layers, tile collision | auto-tiling (IntGrid of terrain ids + Wang-style per-tile table), animated tiles, iso/hex, chunks | procedural maps |
| Physics | rapier2d bodies, colliders, raycasts, one-way platforms, platformer and top-down controllers | joints, triggers, layers, CCD, 2D ragdolls, moving platforms | soft bodies, liquids, destructible terrain |
| Animation | frame-by-frame, tweens | state machines, blends, events, **our own 2D skeletal format** with mesh deform and IK | physics bones |
| Effects | 2D particle presets | trails, GPU particles, screen effects | node VFX |
| Navigation | — | grid and navmesh paths, steering | crowds |

### 11.2 Draw mode (2D art tools)
Pixel/raster editor (layers, palettes, onion skin, tile preview) at Aseprite level · vector drawing · tileset and tilemap editor · sprite sheet and atlas tools · 2D rigging and animation at Spine level (our own format; Spine runtimes need a per-user licence, so we do not use them) · **3D to 2D**: render models/animations to sprite sheets with normal maps. All commands, all agent-usable. Agent route: library → drawing commands → 3D-to-sprite → provider image generation if available, cleaned up by tools.

Templates: 2D platformer, top-down adventure, endless runner, match-three, tower defence, card game, visual novel; 3D third-person, first-person, racing, physics puzzle.

---

## 12. Library (R10)
- Packs with manifests: name, tags, thumbnail, tris, size in metres, pivot, sockets, licence, variants.
- Sources shown together: Built-in, Yours (global), This project.
- Owner's base meshes = first pack (static first; auto-rigged in G5).
- Items made in our suite keep command history and layer stack: a library item is also a **recipe**.
- Sections: Models, Materials (smart materials), Lighting (HDRIs), Sprites/Tiles, Sounds, Templates.
- Agent: `library_search`, `library_add`; user: thumbnail grid, search, drag to place.

---

## 13. Engine features (R14, R15)
| Subsystem | First playable (G2) | V1 (G4–G7) | Advanced (G8+) |
|---|---|---|---|
| Rendering | PBR metallic-roughness, forward, sun/point/spot, cascaded shadows, sky + IBL, tonemapping, MSAA, transparency | clustered forward, shadow atlas, soft shadows, reflection probes, decals, SSAO, bloom, DoF, TAA, upscaling, fog | virtual shadow maps, meshlets, OIT, ray tracing (native only) |
| GI | ambient + IBL | lightmap baker (ours), probes | SSGI, DDGI |
| Environment | static sky | atmosphere, terrain LOD, foliage instancing, water | volumetric clouds, ocean |
| Materials | PBR + maps | shader graph, instances, OpenPBR, MaterialX import | subsurface, hair, MaterialX export |
| Animation | skinning, clips, crossfade (our runtime) | blend trees, state machines, root motion, morphs, IK, events | retargeting at runtime, motion matching |
| Physics | rapier3d bodies, colliders, raycasts, gravity, character controller | joints, triggers, layers, CCD, ragdolls | vehicles, soft body, destruction |
| Particles | CPU presets (fire, smoke, sparks) | GPU particles, trails, collision | node VFX |
| Audio | kira playback, 3D attenuation | buses, effects, streaming | HRTF (our node on `hrtf`), occlusion, adaptive music |
| UI/HUD | widgets, anchors, text, images, buttons (taffy + parley) | flex/grid, themes, data binding, animation | rich text, world-space UI, accessibility |
| Input | keyboard, mouse, gamepad, touch, action map | rebinding, gestures, haptics | — |
| Navigation | — | rerecast bake + landmass agents + our tiles | crowds, dynamic navmesh |
| Scene | entity tree, prefabs | nested prefabs, overrides, streaming | world partition |
| Scripting | TS, hot reload | debugger, breakpoints | visual scripting |
| Networking | — | renet/quinn transport + RPC | our replication, prediction, rollback |
| Save/text | basic save | slots, localisation | right-to-left shaping |
| Assets | import, hot reload | texture compression, LODs, asset DB | build cache |
| Tools | logs, frame stats, debug draw | CPU/GPU profiler (puffin/tracy, timestamp queries), frame debugger | memory/network profilers |
| XR | — | — | OpenXR |

Mobile and weak-PC default: forward, 2–4 cascades, baked lighting, MSAA, render scale.

---

## 14. Play and export (R16, R17)
| Target | Play inside Bhippi | Export | Phase |
|---|---|---|---|
| Desktop | pane | Windows `.exe` + data | G2 |
| Phone layout | pane device presets | — | G2 |
| Android | existing hidden emulator and USB phone | APK, AAB (prebuilt player + Gradle, 16 KB pages) | G6 |
| Web | — | WASM + WebGPU (WebGL2 fallback), PWA | G6 |
| iOS, macOS | see `docs/mac-plan.md` §7 | from a Mac | Mac plan |

Exports pack assets and scripts next to a prebuilt player. No compile step for the user.

---

## 15. Use or write — every dependency

USE = use as is. BRIDGE = use now behind our interface, replace later. WRITE = ours. Licence in brackets. Young crates (first released 2026) are differential-tested against their reference before we rely on them.

| Area | Verdict | Choice |
|---|---|---|
| GPU access | USE | `wgpu` 31 (MIT/Apache) |
| Windowing for exported games | USE | `winit` (Apache) — mac-plan covers iOS shell |
| Entity/scene core | **WRITE** | our world: sparse sets + scene tree, change ticks, schemas |
| Physics | USE | `rapier3d`, `rapier2d` 0.36 (Apache), `enhanced-determinism` |
| Fluids | USE (later) | `salva3d` (Apache) |
| Cloth, soft body, hair | **WRITE** | XPBD, projective dynamics, discrete elastic rods |
| Audio | USE | `kira` 0.12, `cpal` 0.18 (MIT/Apache); decoding `symphonia` (MPL, unmodified) |
| HRTF, Doppler | **WRITE** node on `hrtf` (MIT) | |
| Animation runtime + compression | **WRITE** | own sampler, blend trees, state machines; curve compression after ACL (MIT) ideas |
| IK | **WRITE** | FABRIK + analytic two-bone |
| Auto skin weights, retargeting | **WRITE** | bone heat (paper), weight transfer (MIT sample code); avoid patented geodesic voxel binding |
| Navigation | USE + WRITE | `rerecast` bake, `landmass` agents (MIT/Apache) + our tile/obstacle management |
| Networking | USE + WRITE | `renet`, `quinn` + our replication/prediction |
| Script VM | USE | `rquickjs` (QuickJS-NG, MIT); Boa / quickjs-oxide as fallbacks |
| TS checker | USE (bundled helper) | TypeScript 7 native (Apache) or `tsrs` crates — G0.6 decides |
| TS transpile | USE | `oxc_transformer` (MIT) |
| Schemas, `.d.ts` | USE | `schemars`, `ts-rs` |
| UI layout, text | USE | `taffy` (MIT), `parley` + `harfrust` + `fontique` (MIT/Apache) |
| 2D vector | USE | `lyon` (MIT/Apache); `kurbo`, `i_overlay`, `earcut`, `spade` |
| MSDF text | USE then WRITE | `fdsm` |
| Accessibility | USE | `accesskit` |
| Mesh kernel (n-gon, BMesh-class) | **WRITE** | half-edge after OpenMesh/pmp (MIT) design; Blender's code not used |
| Edit ops (bevel, inset, loop cut, knife) | **WRITE** | ours |
| Booleans | USE + test | `manifold-rust` (Apache, pure Rust), differential-tested against `manifold3d`; non-manifold input later via our exact arrangement code (geogram BSD ideas) |
| Robust predicates | USE | `robust` (MIT/Apache) |
| Subdivision | BRIDGE | `opensubdiv-rs` (MIT + TOST) → ours |
| Decimation, LOD, meshlets | BRIDGE | `meshopt` → pure port `meshoptimizer-rs` after validation |
| Remeshing (iso/voxel) | USE | `baby_shark` (MIT), `fast-surface-nets` |
| Quad remesh | **WRITE** | after Instant Meshes (BSD) |
| UV unwrap/pack | BRIDGE → WRITE | `uvunwrap` (MIT, pure) or `xatlas` binding now; ours: LSCM → ABF++ → SLIM, OptCuts seams |
| Tangents | USE | `bevy_mikktspace` 1.0 (standalone, no Bevy dependency; Zlib/MIT/Apache) |
| BVH for picking, baking | USE | `obvhs` (MIT/Apache), `parry3d` |
| Texture/lightmap baker | **WRITE** | on `obvhs` |
| Sculpting, multires | **WRITE** | dynamic topology after Stanculescu 2011; SculptGL (MIT) as reference |
| NURBS, B-rep | USE | `curvo` (MIT), truck family (Apache) |
| Convex decomposition | USE | `parry3d` VHACD |
| Sparse solvers | USE | `faer` (MIT) |
| 2D skeletal format/runtime | **WRITE** | ours |
| Tilemap auto-tiling | **WRITE** | ours |
| Formats | see §9.3 | Alembic, .blend semantics, FBX writer, MaterialX, GLB/KTX2 writers, meshopt decoder, 3DS, BVH: **WRITE** |
| Texture encoders BC6H/ASTC/ETC2 | BRIDGE → WRITE | `ctt`/`intel_tex_2`/`astcenc` bindings → ours |
| Serialization | USE | `serde_json`, `rkyv` (cooked), `lz4_flex`, `blake3`, `notify` |
| Load governor | **WRITE** | §5.6, on `sysinfo` + `windows` |
| Frame transport | **WRITE** | shared-memory ring |
| Pipeline warm-up cache | **WRITE** | wgpu's cache is Vulkan-only |
| Golden-image harness | **WRITE** on `image-compare` (MIT); `dssim` is AGPL, not used |
| Testing tools | USE | `insta`, `cargo-fuzz`, `cargo-nextest`, `criterion` |
| Profiling | USE | `profiling` + `puffin`/`tracy-client` |

---

## 16. Quality system for building the engine (R19)

### 16.1 Kinds of tests
| Kind | What | Where |
|---|---|---|
| Unit | every module | `cargo test` |
| Property | mesh kernel invariants (Euler characteristic, manifoldness after ops), booleans watertight, UV no flips | `proptest` |
| Conformance corpora | Khronos glTF samples, ufbx public set, usd-wg/assets (incl. malformed), Blender test data (.blend, Alembic) | `tests/corpus/`, downloaded by `cargo xtask corpus` (not committed) |
| Differential | our Alembic vs reference archives; booleans vs manifold3d; FBX vs ufbx; bakes vs reference | CI nightly |
| Fuzzing | one target per file reader and per command parser | `cargo-fuzz`, 10 min per target nightly |
| Golden images | renderer, viewer look, bakes; perceptual diff with threshold | `image-compare` |
| Determinism | same seed + input → same state hash, across runs | headless player |
| Performance | budgets in §16.3 | `criterion`, headless benches; results in §20 |
| AI benchmark ("GameBench") | 20 fixed game briefs (10 2D, 10 3D, sizes S/M/L) run by at least three providers; scored by the gate | `cargo xtask gamebench` |
| Smoke | every pane state has a screenshot key | `bhippi.exe --smoke` |

### 16.2 Phase acceptance tests
Before a phase starts, its exit-gate tests are written and listed under the phase; after the owner approves the list they are not edited to pass (rule 7).

### 16.3 Budgets (initial targets; measured values go to §20)
| Item | Target |
|---|---|
| Viewer: open a 50 MB FBX | first frame < 1.5 s, interactive 60 fps on this PC |
| Viewer: 200 MB file | never freezes the UI; proxy shown < 2 s |
| Frame transport 1080p | ≤ 4 ms per frame end to end |
| Script hot reload | < 150 ms from save to running |
| Type check (50 files) | < 1 s warm |
| Player cold start (editor) | < 1 s |
| Boolean on 100k-tri meshes | < 250 ms |
| Auto-unwrap 100k tris | < 2 s |
| Idle editor | 0% GPU (no redraws) |

### 16.4 Engine-work QA levels
The same levels as §7.6 apply to building the engine itself: Level 1 for ordinary tasks; **Level 2 (fresh-context review) for every phase exit and every new file reader, kernel op or public API**; Level 3 before any release that includes engine features.

---

## 17. Phases and tasks

### 17.0 Phase table (one-glance progress)
| Phase | Name | Size | Tasks done | Status |
|---|---|---|---|---|
| G0 | Spikes and measurements | S | 10 / 10 | **Done** 2026-12-10 |
| G1 | 3D file viewer | M | 15 / 16 | **In progress**: G1.5 waits for the G2 project layout; the exit gate waits for the owner (A7/A8 decision, A11/A21 look) |
| G2 | Engine core, Game pane, AI loop | XL | 3 / 31 | **In progress** |
| G3 | Creation suite core, nodes, formats, library, QA | XL | 0 / 34 | Not started |
| G4 | Editing in the viewport | L | 0 / 10 | Not started |
| G5 | Characters and effects | XL | 0 / 14 | Not started |
| G6 | Mobile and web export | L | 0 / 10 | Not started |
| G7 | Rendering V1 and suite Full tier | XL | 0 / 17 | Not started |
| G8+ | Advanced | open | — | Not started |

Update the counts whenever a task is ticked. G4–G8 tasks are outlines; before starting such a phase, expand its tasks to the detail of G1–G3 and get the owner's OK (rule 9).

### 17.1 G0 — Spikes and measurements
Goal: answer the unknowns with numbers before committing to designs. Spike code lives in `spikes/` and is not shipped.
- [x] **G0.1** wgpu offscreen → shared-memory ring → GPUI image: fps and CPU cost at 720p/1080p on this PC (§20). — evidence: `spikes/render`, §20. The GPUI image step was measured in `docs/mobile-dev-plan.md` §18.1 (30/60 fps).
- [x] **G0.2** wgpu device in a child process beside GPUI's DirectX renderer; WARP fallback speed. — evidence: `spikes/render` runs its own device in its own process while Bhippi runs; WARP numbers in §20.
- [x] **G0.3** Load limiter prototype: job object CPU hard cap and memory limit on a child; per-process GPU counter sampling; DXGI budget read (§20). — evidence: `spikes/governor`, §20 rows of 2026-12-10. Finding: GPU counters must take the max per engine type for our process ids, not a sum.
- [x] **G0.4** Booleans: `manifold-rust` vs `manifold3d` on 1,000 generated cases (watertight rate, speed). — evidence: `spikes/booleans`, §20. Decision (§21): use `manifold-rust`; the C++ comparison is not needed to start (zero failures), it joins the nightly differential tests in G3.4.
- [x] **G0.5** QuickJS (`rquickjs`): per-frame script cost with 1,000 scripted entities; interrupt and memory limits work. — evidence: `spikes/quickjs`, §20.
- [x] **G0.6** TypeScript: bundled native checker in LSP mode vs `tsrs` in-process: cold/warm check time on 50 files, size; the same three gameplay tasks written by three providers in TS (and in Luau as control): compile-clean rate. Decide (log in §21). — evidence: `spikes/tscheck/README.md`, §20. Decision: bundle the native `tsc.exe`. The provider comparison moves to GameBench (G2.26), since it needs live agent sessions.
- [x] **G0.7** Rapier determinism: same seed and inputs → identical state hash over 10,000 steps, twice, and with the parallel feature. — evidence: `spikes/physics`, §20 (single-threaded; the parallel feature is checked again in G2.6).
- [x] **G0.8** FBX: `fbx-rs` vs `ufbx` on the ufbx public corpus; decide BRIDGE or switch. — evidence: `spikes/fbx`, §20. Decision (§21): BRIDGE with `ufbx`; `fbx-rs` misses 93 files ufbx opens and is 2× slower; re-check later.
- [x] **G0.9** Alembic: read the Ogawa container and one PolyMesh from a Blender test file in a throwaway spike. — evidence: `spikes/alembic`: 10 of 10 Blender test archives read with our own code, object trees and schemas (PolyMesh, Xform, Camera) found; sample arrays (positions) are G3.16.
- [x] **G0.10** Write the G1 acceptance test list and get the owner's OK. — `docs/engine/g1-acceptance.md`, approved by the owner on 2026-12-10.

G0 exit gate: passed 2026-12-10 (every item has a number in §20 and a decision in §21).

Exit gate: every G0 item has a number in §20 and a decision logged in §21.

### 17.2 G1 — 3D file viewer (R3, R4, R13 part)
- [x] **G1.1** Create crates `bhippi-engine` (render module only), `bhippi-formats`, `bhippi-governor` (skeleton); workspace builds. Evidence (2026-12-10): all three in the workspace; `bhippi-governor` holds the load-limit budgets and the Windows job object (memory + hard CPU cap), test `a_held_process_stops_at_its_memory_budget`; the import worker uses it.
- [x] **G1.2** Renderer core: PBR metallic-roughness, IBL from HDRI (irradiance + prefiltered specular + BRDF LUT), directional shadow, tonemapping, MSAA, transparent background. Evidence (2026-12-10): `crates/bhippi-engine/src/viewer.rs` + `viewer.wgsl`: SH irradiance, mip-chain specular with the analytic env BRDF (Karis) in place of a LUT, key-light shadow map from the HDRI's strongest direction (2048², 3×3 PCF), ACES, 4× MSAA, `View::transparent` (test `transparent_background_is_clear`); shader validated by naga in `the_shader_parses_and_validates`.
- [x] **G1.3** HDRI pipeline: copy the three EXRs into `assets/hdri/src/`, `cargo xtask hdri` bakes shipped maps; CC0 notice in `assets/hdri/LICENSES.md`. Evidence: `assets/hdri/*.bhdr` (3 × 524,300 bytes) baked by `cargo xtask hdri`; `assets/hdri/LICENSES.md` (Poly Haven, CC0); originals in the gitignored `assets/hdri/src`.
- [x] **G1.4** Viewer look rules: HDRI hidden, matte override (textured: specular ~0; untextured: matte clay), contact shadow, "True material" toggle. Evidence (2026-12-10): `tests/look.rs`: background is the pane colour, matte ignores shine, true material differs on metal, contact shadow present. Acceptance A7/A8 as written are BLOCKED for the owner (see the acceptance list).
- [ ] **G1.5** Internal model form + content-hash cache in `.bhippi/cache` (per project) / app cache (outside projects).
  WIP (2026-12-10): internal model form `bhippi_formats::wire` and a content-hash cache in the app's cache folder (%LOCALAPPDATA%\BhippiOS\cache\models, 2 GB, oldest first) are done (`app/src/import_worker.rs`). Not yet: the per-project `.bhippi/cache` (it would put files in the owner's repositories; to be decided with the G2 project layout).
- [x] **G1.6** Readers: glTF/GLB, OBJ+MTL, STL, PLY, 3MF, VOX. Evidence (2026-12-10): 3MF (zip + our XML scanner: meshes, components, build transforms, units, colours) and VOX (chunks, palette, scene graph, face-culled quads) added; `tests/counts.rs` and unit tests; glTF 276/276.
  WIP (2026-12-10): glTF is now our own reader (JSON + GLB, every accessor kind incl. sparse and normalised, strips and fans, texture transforms, spec-gloss fallback, WebP, skins, animation incl. cubic and step); the `gltf` crate refused 36 valid sample files. Evidence: `tests/gltf_corpus.rs`: all 276 Khronos sample files (glTF + glTF-Binary) open, 38 of 38 animated ones move a mesh (5.9 s). OBJ+MTL, STL, PLY done earlier. Remaining: 3MF, VOX.
- [x] **G1.7** FBX reader (per G0.8 decision): meshes, materials, skins, blend shapes, animation; axis/unit fixes. Evidence (2026-12-10): `tests/fbx_corpus.rs` against ufbx: counts 747/747, placement 624/624, **animation 222 of 222 clips** (FBX 7 stacks and FBX 5/6 takes), **blend shapes 26 of 26 files** corner by corner; FBX 6 take `blender_279_sausage_6100_ascii.fbx` plays in the app (screenshots at 0.08 s and 0.47 s show the bend).
  WIP (2026-12-10): our own pure-Rust reader (`bhippi-formats::fbx`, binary + ASCII, FBX 3–7, big-endian, compressed arrays, damaged files) is done for geometry, transforms (pivots, pre/post rotation, rotation orders, geometric transforms, ufbx's inherit model for RrSs/Rrs, templates, FBX 5 takes), axes and units, materials and textures, **skins** (clusters, bind poses, linear, dual-quaternion and blended skinning) and **animation** (FBX 7 stacks: every layer with its blend mode and animated weight, cubic/auto/weighted/TCB/stepped keys, all extrapolation modes; sampled at 30 fps plus every key). Evidence: `tests/fbx_corpus.rs` against ufbx on 1,557 files: counts agree on all 747 ufbx opens, world placement agrees on all 624 valid files, and **145 of 145 animated clips match ufbx's evaluation** (400 bone positions and 142 posed-mesh scenes). **Blend shapes** (2026-12-10): FBX 7 BlendShape channels with in-between shapes (ufbx's rule), Blender's per-offset FullWeights, the DeformPercent field, shapes kept inside FBX 7.1/6 geometry, animated DeformPercent through every layer; glTF morph targets with node/mesh weights and LINEAR/STEP/CUBICSPLINE weight animation; applied before skinning in `pose::pose_mesh` (model: `Morph`, `MorphChannel`, `WeightTrack`). Vertices without skin weights now follow their mesh's node (as ufbx does). Evidence: `blend_shapes_match_ufbx_on_the_corpus`: 26 of 26 files match ufbx corner by corner (27 meshes; at a moment of each animated clip, else at rest); `animation_matches_ufbx_on_the_corpus` still 145/145; glTF corpus 43/43 animated files move (5 morph-only added); unit tests `morph_targets_follow_their_animated_weight`, `in_between_shapes_blend_like_ufbx`; screenshots: `blender_331_static_blend_shape` shown squashed at rest, stats card "Blend shapes". **FBX 5/6 takes** (2026-12-10): each `Take` plays as a clip (ufbx's rules): `Transform` T/R/S channels and shape-weight channels, legacy keys (`Curve::legacy`: linear, constant prev/next, cubic with every slope and weight mode, auto tangents), `LocalTime`/`ReferenceTime` ranges; FBX 5 skins (`Link` nodes inside the mesh model) are read as clusters. Evidence: animation now 222 of 222 clips match ufbx (was 145: 77 take clips added, incl. the skinned `max7_skin_5000_binary.fbx`); unit test `legacy_take_keys`.
- [x] **G1.8** USD reader (`openusd`): meshes, materials, skeleton, animation. Evidence (2026-12-10): `crates/bhippi-formats/src/usd.rs` on openusd 0.9; `tests/usd_corpus.rs` on usd-wg/assets: 284 files, 272 open, 12 override-only layers with a clear message, 0 panics, 39/39 animated files move, 7 skinned; CesiumMan USD vs glTF render the same pose and texture.
- [x] **G1.9** Import runs in a worker process with memory budget; large-file proxy; never blocks the UI. Evidence (2026-12-10): `app/src/import_worker.rs` + `bhippi-governor` (job object: memory + CPU share); the worker sends an early look first (a 500k-triangle stand-in for very big models, or the shapes before their textures, which `Model::decode_textures` then decodes on several threads), the viewer starts its renderer while the file is read; 208 MB FBX: early look on screen after 1.50 s (A17 < 2 s), full model 3.1 s, 258 fps; refit and light changes run off the UI thread; meshes beyond the GPU's largest buffer are drawn in parts (the 208 MB file crashed before).
- [x] **G1.10** `model_view.rs`: orbit/pan/zoom with damping, auto-frame, F to refit, axis gizmo, Y/Z-up toggle. Evidence (2026-12-10): `app/src/workspace/model_view.rs` (easing frame loop that stops when still, F/double-click refit, gizmo with X/Y/Z labels drawn by the renderer, Z-up button); tests `framing_fills_sixty_to_eighty_percent_of_the_view`, `z_up_turns_the_file_z_axis_upwards`, `gizmo_y_tip_points_up_on_screen`. Resizing keeps the picture still (frames drawn at their own size, stale drags ended).
- [x] **G1.11** Animation playback: clip picker, play/pause, scrub, speed. Evidence (2026-12-10): playback card (play/pause icon, clip menu, scrub bar, time, 0.25–2×, Space key); poses from `bhippi_formats::pose` checked against ufbx (145/145) and glTF samples (38/38); smoke `viewer-fbx-anim` play head 1.40 s → 2.55 s.
- [x] **G1.12** Details strip and toggles (wireframe, normals, UV checker, skeleton, bounds). Evidence (2026-12-10): stats card (with faces/quads), icon toolbar; `look.rs` `each_overlay_changes_the_image`.
- [x] **G1.13** `FileKind::Model3D`; Files pane `open_file` sends 3D files to the viewer; chat file cards too. Evidence (2026-12-10): smoke key `viewer-model` (`BHIPPI_SMOKE_MODEL`) shows `blender_293_barbarian_7400_binary.fbx` in the side view, drawn by `bhippi-engine` with its details strip ("3,285 triangles · 9,855 vertices · 52 meshes · 27 materials · 2 textures · 60 bones · 1 animation"); cube icon on chat cards; test `FileKind::of("hero.FBX") == Model3D`. Orbit, pan, zoom and double-click reset are in `app/src/workspace/model_view.rs` (G1.10 still needs damping, F key, axis gizmo, Y/Z-up toggle).
- [x] **G1.14** First load-limit pieces: frame cap, render on change, worker memory budget, setting page with the 80% default. Evidence (2026-12-10): Settings › 3D & engine (load limit 50–90 %, default 80 %, shows the budget "25.6 GB of 31.9 GB"; frame cap 30/60/120 fps, default 60) — smoke `settings-engine` screenshot; the viewer renders only while easing or playing; the worker's job object enforces the budget.
- [x] **G1.15** Tests: corpus opens (glTF samples, ufbx public set, usd-wg), golden images for the look rules, budgets from §16.3. Evidence (2026-12-10): corpora: `gltf_corpus.rs` 276/276, `fbx_corpus.rs` 747/747 (+ placement 624/624, animation 222/222, blend shapes 26/26), `usd_corpus.rs` 272/284 with clear errors for the 12 override-only layers; golden images: `crates/bhippi-engine/tests/golden.rs`, 11 scenes (clay, textured and metal matte, true material, each overlay, transparent background) against `tests/golden/*.png` by `image-compare`'s hybrid score, threshold 0.98, all 1.00000 on this PC (another GPU's score [unverified]); references are written only with `BHIPPI_BLESS_GOLDEN=1`; `the_golden_measure_tells_scenes_apart`; budgets: `crates/bhippi-engine/tests/budgets.rs` (ignored by default, release): 50 MB FBX first frame 0.39–0.41 s, orbit 495–515 fps; 200 MB FBX early look 1.15–1.31 s (five runs each on a quiet machine). Getting there: FBX corners share their control point's vertex when no layer differs per corner (15.2 M → 3.8 M vertices on the grid), and big ASCII arrays are read on up to 8 threads.
- [x] **G1.16** Smoke keys `viewer-gltf`, `viewer-fbx-anim`, `viewer-untextured`, `viewer-large`. Evidence: `app/src/smoke.rs` (2026-12-10); screenshots of `viewer-fbx-anim` checked.
- [x] **G1.17** Owner's test pass fixes (2026-12-10):
  - [x] **G1.17a** A 3D file clicked in the Files pane's tree shows in the Files pane's own reading area (header with name, Copy path, Show in Explorer, Close; the hint line under it), not in the side view; chat file cards keep the side view. Smoke key `viewer-files` (`BHIPPI_SMOKE_MODEL`, `BHIPPI_SMOKE_CLIP`). Evidence: `files.rs` `ShownModel` / `render_model`; smoke screenshots of Fox.glb and sphere.usda in the Files pane, no side view opened (2026-12-10).
  - [x] **G1.17b** Dragging a panel divider or the side view's edge never turns the model (grips block presses behind them; a GPUI drag in progress ends any orbit). Evidence: `occlude()` on `divider_grip` and the side view's grip, `has_active_drag` in `ModelView::mouse_move`; real mouse drags of the chat/Files divider (168 px left, 250 px back across the viewer) left the camera unchanged, a drag on the picture still turns it (screenshots, 2026-12-10).
  - [x] **G1.17c** The playback bar is a centred card, at most 520 px wide, as far from the right edge as the gizmo takes on the left; a narrow viewer lifts it above the gizmo and leaves out the time, then the speed; the toolbar wraps and the stats card moves under it, then hides. Evidence: screenshots at 1900×1000 (centred, 520 px), 1500×900 and 1000×800 (lifted) (2026-12-10).
  - [x] **G1.17d** Picking a clip in the clip list switches the pose and the duration; a playing clip keeps playing, a paused one shows the new clip's first pose. Cause: the picture's mouse-down closed the list before the row's click landed; cards now keep their presses (`own_presses`). Evidence: a real click on "Run" in Fox.glb's list switched to Run, 0:01.16 (screenshot, 2026-12-10).
  - [x] **G1.17e** USD: UsdGeom primitive shapes (Sphere, Cube, Cylinder, Cone, Capsule) become meshes with their size, axis, transforms and display colour (`sphere.usda` from usd-wg opens). Evidence: `usd.rs` `shape`; tests `a_sphere_of_radius_two`, `primitive_defaults_follow_the_schema`, `primitive_sizes_and_axes`, `primitives_take_transforms_and_display_colour`, `the_test_folder_sphere_opens`; usd-wg corpus 284 files: 272 open (258 with meshes), 12 override-only errors, 0 panics; sphere.usda shown in the app (screenshot, 2026-12-10). Also fixed: a prim's own xformOps were applied twice (openusd's `ancestors()` includes the prim), and the model cache key now includes `bhippi_formats::READERS_TAG` so a reader fix is never hidden by a cached old result.

Exit gate: the G1 acceptance list passes; owner checks the look on their own models.

### 17.3 G2 — Engine core, Game pane, AI loop (R1, R2, R7 part, R12, R16 part, R17 part)
- [x] **G2.0** Write the G2 acceptance test list and get the owner's OK (§16.2). — `docs/engine/g2-acceptance.md` (B1–B47), approved by the owner on 2026-12-10.
- [x] **G2.1** World core (ours): entities, components, scene tree, change ticks, stable IDs. Evidence (2026-12-10): `crates/bhippi-engine/src/world/`: entities as index + generation (a stale handle never reaches a reused slot), stable IDs (1 to 2^53−1) kept through save and load, one sparse set per component type, change ticks read through `ChangeCursor` (net change per entity since that reader's last read: added, changed, removed; each write seen once by every reader), an ordered scene tree (cycles refused, subtrees despawned), `world_matrix`; scenes as flat JSON in tree order with `parent` (no depth limit, entries in any order on load, byte-identical save → load → save, components checked through `SceneComponent`); errors in the §6.2 format with `did_you_mean`. 14 tests in `world::tests` and `world::error` (incl. 20,000 random operations against a plain map, a 500-level tree, remove-then-add in one frame). Level 2 fresh-context review: 2 high, 2 medium and 4 low findings, all fixed with a test each.
- [x] **G2.2** Schemas for every file kind; `schemars` JSON Schema output; migration framework. Evidence (2026-12-10): `crates/bhippi-engine/src/files/`: `FileKind` from file names (`game.json`, `plan.json`, `*.scene.json`, `*.prefab.json`, `*.ui.json`, `*.mat.json`); version-1 Rust types for game, UI, material and plan files (unknown fields refused) and draft 2020-12 schemas from them through `schemars` 1.2; scene and prefab schemas built from the component registry (every registered component's own schema); `Migrations` brings older files forward step by step and refuses newer ones naming both versions; `check_file` reads, migrates and checks any project file with §6.2 errors (lines where it can). Tests `files::tests` (7): schemas valid by the JSON Schema meta-schema (`jsonschema` 0.65, dev only), one example per kind passes both the engine's check and its schema, ten broken files fail both alike, migration forward and refusal.
- [ ] **G2.3** Validator: schema, references, structure, naming; error format of §6.2 with `did_you_mean`.
  Implemented (2026-12-11): `crates/bhippi-engine/src/files/validate.rs` (`validate_project`: structure, names with the fixed name, schemas through `check_file`, references with did-you-mean, unique UI ids, unused assets; sorted §6.2 errors); tests `files::validate_tests` written; they run in the combined test pass at the end of this batch (owner, 2026-12-11), then this box is ticked.
- [ ] **G2.4** `bhippi-player` binary: editor-hosted, headless, standalone modes; control protocol; crash restart.
  Implemented (2026-12-11): `crates/bhippi-player` (one binary, `--mode editor|headless|standalone`; JSON-line protocol `bhippi_engine::control`: load (validated), play, pause, step, stop with exact restore, query, input, quit), `crates/bhippi-game` (`PlayerHost`: starts the player in the load-limit job object, reader thread, restarts a crashed player and reopens its project with a `player_crashed` error, gives up after 3 in a row). Standalone windows come with the Windows export (G2.24); until then standalone runs windowless and says so. Tests `bhippi-player/tests/host.rs` written; they run in the combined pass.
- [ ] **G2.5** Frame transport (G0.1 design) and input back-channel.
  Implemented (2026-12-11): `crates/bhippi-engine/src/frames.rs`: a named shared-memory region (`CreateFileMappingW`) holding a lock-free triple buffer (`FrameWriter` in the player, `FrameReader` in the host; no tearing, no waiting, unchanged frames not copied); input goes back on the control pipe (`Command::Input`, acknowledged as `Event::InputSeen` on the next frame, G2.4). The player publishes frames once scenes render (G2.15) and the Game pane paints them (G2.16). Tests written (whole frames once, no tearing under a writer and a reader on two threads, the 1080p budget B9 as an ignored timing test); they run in the combined pass.
- [ ] **G2.6** Fixed timestep, seeded RNG, frame stepping, state hash.
  Implemented (2026-12-11): `crates/bhippi-engine/src/sim.rs`: `FixedClock` (fixed steps, at most 8 per frame, long stalls dropped, blend factor), `Rng` (our xoshiro256** seeded through splitmix64; `next_f64` for scripts' `Math.random`, unbiased `below`), `state_hash` (FNV-1a over the canonical scene text), `Sim` (systems at the fixed step, exact `step(n)`, `run_for`). Tests written (same seed → same hash after 10,000 steps, stepping exact, clock, random numbers); they run in the combined pass, then this box is ticked.
- [ ] **G2.7** Physics bridge (rapier3d + rapier2d), colliders, raycasts, character controllers (3D, platformer, top-down).
- [ ] **G2.8** Script host: QuickJS, sandbox limits, seeded APIs, `engine.d.ts` generation, hot reload with state kept.
- [ ] **G2.9** Type-check + transpile pipeline (G0.6 decision); errors to the agent.
- [ ] **G2.10** Input actions (keyboard, mouse, gamepad, touch).
- [ ] **G2.11** Audio (kira): sounds, music, 3D attenuation.
- [ ] **G2.12** UI/HUD runtime (taffy + parley): widgets, anchors, text, images, buttons.
- [ ] **G2.13** CPU particles with presets.
- [ ] **G2.14** 2D core: sprites, atlases, 2D camera, tilemaps (square), sprite animation, 2D physics.
- [ ] **G2.15** Renderer additions: point/spot lights, cascades, sky.
- [ ] **G2.16** Game pane: viewport, Play/Pause/Step/Stop with exact restore, device chip, More menu, empty state.
- [ ] **G2.17** Plan ledger (`plan.json`), `PLAN.md` rendering, Plan panel with live checkboxes.
- [ ] **G2.18** Tools: `game_status`, `engine_docs`, plan tools, project, scene, run, observe tools.
- [ ] **G2.19** Gate: `game_test`, `game_replay` (with no-input control), `game_phase_check`, `game_phase_complete`; locked tests read-only to the agent.
- [ ] **G2.20** QA levels 0–2 wired to the composer QA button and settings (level 3 in G3).
- [ ] **G2.21** `game_blocker` and `game_plan_amend` with approval flow.
- [ ] **G2.22** Agent guidance text (short binding rules + pointer to `engine_docs`).
- [ ] **G2.23** Templates: 3D runner, 3D physics puzzle, 2D platformer, 2D top-down.
- [ ] **G2.24** Windows export (`.exe` + data).
- [ ] **G2.25** Project schema docs generated into `docs/engine/` for agents.
- [ ] **G2.26** GameBench harness and first 8 briefs.
- [ ] **G2.27** Determinism, golden-image and smoke tests (`pane-game-empty`, `pane-game-playing`, `pane-game-plan`).
- [ ] **G2.28** Fresh-context reviewer session plumbing for QA level 2.
- [ ] **G2.29** Performance budgets for transport, reload, cold start recorded.
- [ ] **G2.30** Docs: user guide section for the Game pane.

Exit gate: from one chat message, with no manual help, an agent writes a plan and produces four games (3D runner, 3D physics puzzle, 2D platformer, 2D top-down) phase by phase, each passing its gate, with up-to-date `PLAN.md`/`docs/`, exporting to `.exe`; a second agent on another provider continues one from `plan.json` alone.

### 17.4 G3 — Creation suite core, formats, library, QA (R5, R6, R9, R10, R11, R13, R18)
- [ ] **G3.1** Half-edge n-gon mesh kernel with invariants and property tests.
- [ ] **G3.2** Command system: typed commands, dry run, history, replay, text serialization.
- [ ] **G3.3** Modelling ops: primitives, selection, extrude, inset, bevel, loop cut, knife, bridge, fill, merge, dissolve, mirror.
- [ ] **G3.4** Booleans (G0.4 decision) with the generated test suite.
- [ ] **G3.5** Modifier stack: mirror, array, solidify, subdivision (bridge), bevel, boolean, decimate, triangulate.
- [ ] **G3.6** Curves: Bezier/poly, text, sweep, loft, revolve.
- [ ] **G3.7** Checks after every step (holes, flips, self-intersections, budgets) linked to commands.
- [ ] **G3.8** UV core: auto unwrap with seams, packing, texel density, checker, overlap/stretch maps.
- [ ] **G3.9** Baker (ours on `obvhs`): normal, AO, curvature, position, thickness, ID, height.
- [ ] **G3.10** Layer stack, fill layers, masks, per-channel blending.
- [ ] **G3.11** Smart masks and smart materials; starter set.
- [ ] **G3.12** Texture export presets.
- [ ] **G3.13** Model mode and Paint mode (core tools) in the viewport.
- [ ] **G3.14** `model_run`, `paint_run`, `asset_inspect`, `asset_render` tools; recipes in `engine_docs`.
- [ ] **G3.15** Asset gate (geometry, budgets, UVs, scale, pivot, textures).
- [ ] **G3.16** **Alembic reader** (Ogawa + core + schemas) per §9.4, fuzzed, corpus-tested.
- [ ] **G3.17** **Alembic writer**.
- [ ] **G3.18** **.blend semantic layer** (meshes, materials, armatures, actions, tree) with "not reproduced" warnings.
- [ ] **G3.19** FBX writer.
- [ ] **G3.20** Library: packs, manifests, search, Library panel, recipes, owner's base meshes imported.
- [ ] **G3.21** Draw mode first tier: pixel and vector editors, tileset editor, sprite sheet tools, 3D-to-sprite.
- [ ] **G3.22** `draw_run` tool.
- [ ] **G3.23** Full load governor: CPU/RAM job limits, VRAM budget, GPU control loop, power/thermal, "held at" UI, `game_perf`.
- [ ] **G3.24** QA level 3: visual rounds with reference images, ask the user each round with before/after.
- [ ] **G3.25** Terrain from noise and from an image; foliage scatter.
- [ ] **G3.26** Blender bridge (`blender_run`) behind the explicit-request rule.
- [ ] **G3.27** Environment modes and probe baking (`environment_set`, `lighting_bake`).
- [ ] **G3.28** GameBench grows to 20 briefs; three providers.
- [ ] **G3.29** Smoke keys `model-*`, `paint-*`, `draw-*`.
- [ ] **G3.30** Docs: suite user guide.
- [ ] **G3.31** Node graph core: typed sockets, evaluation with caching, `*.graph.json`, `graph_*` commands, node editor panel (§10.1a N6).
- [ ] **G3.32** Geometry nodes core: primitives, subdivide, displace, scatter on surface, instance on points, seeded variation (N1).
- [ ] **G3.33** Material/texture nodes core; layer stack as node chain (N2, N4).
- [ ] **G3.34** Ground recipe test: plane → displacement → small stones → big stones → blended texturing, all non-destructive and editable.

Exit gate: the agent models and textures 50 reference props with zero broken meshes on three providers; "make a landscape like this image" produces a terrain scene that QA level 3 improves and asks about each round; Alembic and .blend corpora open.

### 17.5 G4 — Editing in the viewport (outline)
- [ ] G4.1 Selection with ID buffer and outlines · - [ ] G4.2 Gizmos and snapping · - [ ] G4.3 Undo/redo for everything · - [ ] G4.4 Inspector · - [ ] G4.5 Scene tree · - [ ] G4.6 HUD click-to-edit · - [ ] G4.7 Drag to place · - [ ] G4.8 "Ask about this" · - [ ] G4.9 Prefab edit in context · - [ ] G4.10 Smoke and docs
Exit gate: a user changes a HUD label, moves a platform and swaps a mesh without chat or files.

### 17.6 G5 — Characters and effects (outline)
- [ ] G5.1 Skeletons, auto weights, weight paint · - [ ] G5.2 IK/FK, constraints, shape keys, humanoid rig · - [ ] G5.3 Animation editor (timeline, curves, dope sheet, layers) · - [ ] G5.4 Retargeting, BVH/FBX mocap · - [ ] G5.5 Runtime blend trees, state machines, root motion · - [ ] G5.6 Ragdolls, joints · - [ ] G5.7 Cloth (XPBD) and bake · - [ ] G5.8 GPU particles, trails · - [ ] G5.9 Navmesh and agents · - [ ] G5.10 Full UI layout · - [ ] G5.11 2D skeletal with mesh deform · - [ ] G5.12 2D lights, auto-tiling, iso/hex, 2D paths · - [ ] G5.13 Auto-rig the owner's base meshes · - [ ] G5.14 Third-person template
Exit gate: third-person template with an animated, ragdolling character and pathfinding enemies at the frame cap.

### 17.7 G6 — Mobile and web export (outline)
- [ ] G6.1 Android player build (cargo-ndk, GameActivity) · - [ ] G6.2 APK/AAB packaging, 16 KB pages · - [ ] G6.3 Run on emulator and USB from the pane · - [ ] G6.4 Web build (WASM, WebGPU, WebGL2 fallback), PWA · - [ ] G6.5 Texture compression per platform · - [ ] G6.6 Quality tiers per device · - [ ] G6.7 Touch controls kit · - [ ] G6.8 QuickJS Android bindings · - [ ] G6.9 Export tests · - [ ] G6.10 Docs
Exit gate: the G2 games run on the emulator, a real Android phone and a phone browser, each from one click.

### 17.8 G7 — Rendering V1 and suite Full tier (outline)
- [ ] G7.1 Clustered lighting, shadow atlas · - [ ] G7.2 Probes and our lightmap baker · - [ ] G7.3 Post effects, TAA, upscaling · - [ ] G7.4 Atmosphere, terrain LOD, foliage, water · - [ ] G7.5 Shader graph, OpenPBR · - [ ] G7.6 MaterialX import (ours) · - [ ] G7.7 Sculpting · - [ ] G7.8 UV editor, UDIM · - [ ] G7.9 Full brush engine, painting, filters · - [ ] G7.10 Node materials · - [ ] G7.11 NURBS · - [ ] G7.12 Remaining modifiers · - [ ] G7.13 Golden-image suite · - [ ] G7.14 Docs · - [ ] G7.15 Object-aware materials (N3) · - [ ] G7.16 Assemblies, kits, splines (N5) · - [ ] G7.17 Graph baking and industry recipes (N7, N8)

### 17.9 G8+ — Advanced (each gets its own plan section first)
Real-time GI, meshlets, networking and rollback, vehicles, soft bodies, destruction, node VFX, visual scripting, XR, procedural geometry graph, fluids, hair, path tracer, splats and point clouds, our own texture encoders, replacing bridges with our own code.

---

## 18. Risks
| Risk | Handling |
|---|---|
| Scope is enormous | Phases that each ship; outlines expanded only when started |
| AI drops requirements or claims false "done" | Ledger, locked tests, engine-enforced gates, no-input replay control, fresh-context reviewer |
| AI invents APIs | `engine_docs`, schemas, `did_you_mean` errors, typed TS API |
| Booleans, subdivision, UV unwrap hardest to get exact | Differential tests vs references; property tests; fallbacks in §15 |
| Young 2026 crates | Differential tests and fuzzing before reliance; BRIDGE verdicts |
| `.blend` changes every Blender version | Semantic layer on stored data only; corpus per version; honest warnings |
| Weak PC | Load limit, render on change, CPU-only bakes on this PC, small crate count |
| Frame readback too slow | Measured in G0; shared texture plan B; IOSurface on Mac |
| Quality varies by provider | Recipes, smart materials, numeric checks, QA levels, hand editing |
| iOS needs a Mac | Mac plan; Web export meanwhile |

## 19. Unknowns register
| # | Unknown | How to resolve | Status |
|---|---|---|---|
| U1 | Frame transport cost on this PC | G0.1 | open |
| U2 | WARP speed | G0.2 | open |
| U3 | GPU-load steering accuracy | G0.3 | open |
| U4 | `manifold-rust` reliability | G0.4 | open |
| U5 | QuickJS per-frame cost | G0.5 | resolved: 0.29 ms / 1,000 entities |
| U6 | TS checker choice | G0.6 | resolved: bundled native tsc.exe |
| U7 | Rapier determinism on this PC | G0.7 | resolved: deterministic (single-threaded) |
| U8 | `fbx-rs` quality | G0.8 | resolved: not yet; use ufbx |
| U9 | Exact 5.x `.blend` mesh storage changes | G3.18 corpus | open |
| U10 | GPUI external-texture hook on Windows | G0.1 reading | open |

## 20. Measurements
| Date | Item | Value | Machine | Notes |
|---|---|---|---|---|
| 2026-12-10 | Job-object CPU hard cap 50%, child burning all 32 threads | 51.8% of the machine (88.0% uncapped) | Ryzen 9 5950X, 32 GB | `spikes/governor` |
| 2026-12-10 | Job memory limit 1024 MB | allocation refused at 960 MB; child kept running | same | 64 MB steps |
| 2026-12-10 | PDH `GPU Engine(*)` utilisation summed over all instances | 100% (saturates) | same | wrong method: take max per engine type, per process id |
| 2026-12-10 | DXGI local video-memory budget | 7375 MB | same | readable without admin |
| 2026-12-10 | QuickJS (rquickjs 0.15), 1,000 scripted entities | mean 0.293 ms, p99 0.468 ms per frame | same | 600 frames |
| 2026-12-10 | QuickJS memory limit, interrupt handler | runaway allocation stopped; endless loop stopped after 51 ms | same | |
| 2026-12-10 | Rapier 0.36.1 enhanced-determinism, 400 awake bodies, 10,000 steps, twice | identical hash; 0.27 ms per step | same | single-threaded |
| 2026-12-10 | manifold-rust 0.19.6, 1,000 random booleans (cube/sphere/cylinder, union/difference/intersection) | 957 watertight + plausible volume, 43 valid empty, 0 errors, 0 leaks; p50 0.80 ms, p99 6.95 ms | same | `spikes/booleans` |
| 2026-12-10 | wgpu 31 offscreen 720p: render + readback + copy to shared memory | 1.45 ms/frame | RTX 3080, DX12 | `spikes/render` |
| 2026-12-10 | same at 1080p | 3.37 ms/frame (budget ≤ 4 ms met) | RTX 3080 | readback 1.39 ms, copy 1.98 ms |
| 2026-12-10 | same on WARP (software) 720p / 1080p | 1.76 / 5.98 ms/frame | CPU | trivial scene; real scenes cost more on WARP |
| 2026-12-10 | ufbx 0.11.7 vs fbx-rs 0.1.4 on the ufbx corpus (1,557 .fbx) | ufbx loads 747, fbx-rs 657; where both load, counts agree 654/654; fbx-rs misses 93 incl. Blender ASCII; load time 2.0 s vs 4.3 s | Ryzen 9 5950X | 807 load in neither (deliberately broken/fuzz files) |
| 2026-12-10 | Our Ogawa/Alembic core reader (spike) on Blender's 10 test archives | 10 of 10 read; object trees and schemas correct | same | `spikes/alembic` |
| 2026-12-10 | Native TypeScript 7 `tsc.exe` (23.4 MB), 50 scripts, strict | 138 ms first, 59 ms second; typo found with "Did you mean" | Ryzen 9 5950X | `spikes/tscheck` |
| 2026-12-10 | Viewer, 63.3 MB ASCII FBX (2.42 M triangles): read / hand-off / GPU setup / first frame | 391 / 180 / 565 / 27 ms: **1.17 s to the first frame** (A16 ≤ 1.5 s); orbit 1280×800 **503 fps** incl. read-back (A16 ≥ 55) | RTX 3080, Ryzen 9 5950X | `examples/bench_viewer`, file from `make_big_fbx 1100`; before the fixes: 2.57 s and 57 fps |
| 2026-12-10 | Viewer, ABeautifulGame.glb 41 MB (1.50 M triangles) | 1.80 s to the first frame; orbit 219 fps | same | glTF reader |
| 2026-12-10 | ASCII FBX parse of the 63 MB file | 1,011 → 182 ms (arrays read in one pass, exact fast number path); full read 1,218 → 388 ms | Ryzen 9 5950X | ufbx corpus still 747/624/145 |
| 2026-12-10 | Budgets test (`tests/budgets.rs`), 52 MB / 208 MB ASCII FBX | 50 MB: first frame 0.39–0.41 s, orbit 495–515 fps; 200 MB: early look 1.15–1.31 s | RTX 3080, Ryzen 9 5950X, quiet machine | FBX full read of 208 MB 1825 → 1220 ms (shared vertices, parallel arrays); with another build using 17 cores the early look took up to 4 s |
| 2026-12-10 | Viewer, 208 MB ASCII FBX (7.6 M triangles) | early look (475k triangles) after **1.50 s** (A17 < 2 s); full model 3.09 s; orbit 258 fps | RTX 3080, Ryzen 9 5950X | renderer started during the read; was a crash (buffer over 256 MB) |
| 2026-12-10 | ABeautifulGame.glb read with textures decoded on 8 threads | 686 → 212 ms | same | |
| 2026-12-10 | glTF sample set, 276 files, our reader | 5.9 s for all; 0 fail | same | was 24.3 s and 36 failures with the `gltf` crate |
| 2026-12-10 | ufbx corpus, our FBX reader: full builds | 2.2 s for 747 files; animation 145/145 clips match ufbx | same | |

## 21. Change log
| Date | Change | Approved by |
|---|---|---|
| 2026-12-09 | First plan | owner |
| 2026-12-10 | Full suite, no Blender dependency, no AI models, load limit, HDRIs, texturing at Substance level, 2D in full, planning-first, Blender exception, Mac plan | owner |
| 2026-12-10 | G0.8 decision: FBX reading through `ufbx` (MIT, C) behind our interface; pure-Rust `fbx-rs` not yet complete enough | spike evidence |
| 2026-12-10 | **Owner override of the G0.8 decision**: FBX is read by our own pure-Rust reader (`bhippi-formats::fbx`), binary and ASCII, FBX 6 and 7. Done when it loads every corpus file ufbx loads with matching mesh, vertex and face counts. ufbx is kept only as the test reference (dev-dependency), never shipped. | owner |
| 2026-12-10 | G1 acceptance list approved | owner |
| 2026-12-10 | G0.6 decision: bundle the native TypeScript 7 checker (`tsc.exe`); 59 ms for 50 scripts | spike evidence |
| 2026-12-10 | G0.4 decision: booleans use `manifold-rust` (pure Rust); zero failures in 1,000 cases | spike evidence |
| 2026-12-10 | Node-based, modular, non-destructive workflow (§10.1a): geometry and material nodes, object-aware materials, assemblies | owner |
| 2026-12-10 | Rewrite: binding rules, requirements register, checkboxes, QA levels, use-or-write table, own Alembic reader, engine-enforced gates | owner |

## 22. Sources
- AI-on-plan evidence: Anthropic "Effective harnesses for long-running agents" and "Writing effective tools for agents"; GitHub Spec Kit; Kiro specs; ImpossibleBench (arXiv 2510.20270); SWE-Game (2609.33678); GameSWE (2611.39516); VibeGame (2610.33106); GameDevBench (2602.11103); IFScale (2507.11538); package hallucinations (2406.10279); CloudAPIBench (2407.09726).
- Formats: Alembic Ogawa spec (github.com/alembic/alembic wiki), gingerbill's Alembic reverse engineering, Blender 5.0 release notes (file header), ufbx, openusd, Khronos glTF-Sample-Assets, usd-wg/assets, Blender test data.
- Geometry: Manifold, manifold-rust, opensubdiv-rs, meshoptimizer, uvunwrap, obvhs, curvo, truck, faer, parry; papers: LSCM, ABF++, SLIM, OptCuts, Instant Meshes, bone heat, XPBD, FABRIK.
- Runtime: wgpu 31 docs, Rapier determinism docs, kira, rquickjs, TypeScript 7 announcements, tsrs, oxc, taffy, parley, Microsoft job-object and DXGI docs.
- Earlier sources (Sculta, image-to-3D models considered and rejected, MaterialX/OpenPBR, Godot/Unreal/Unity renderer docs, Android/Web export) are kept in git history of this file.
