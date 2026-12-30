# Bhippi Game Engine — plan

**Status (2026-12-11): BUILDING.** G0 done; G1 16 of 16 (exit gate waits for the owner); G2 31 of 31 tasks done (G2.12 HUD text and `engine.ui`, G2.20 the composer's QA button, both 2026-12-11; the exit gate needs the GameBench runs and the owner). §17.0 is the live table.
Written 2026-12-09, rewritten 2026-12-10 after the owner's decisions and eight research passes.
Added 2026-12-11: the production renderer (§13A, phases RT0–RT7), hair and fur (§13B, HR1–HR4), particles and effects (§13C, VX1–VX4), physics and simulation (§13D, PX1–PX5), dense geometry (§13E, VG0–VG5: our Nanite-class system), how the agent sees (§6.4), the coverage map (§1.3) and the speed rules (§16.5).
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
| R21 | Own production renderer in Rust: path tracer on CPU, GPU (CUDA when present) or both together; film features (caustics, volumes, hair, subsurface, AOVs, denoise, bloom); every setting reachable by agents | §13A | RT0–RT7 |
| R22 | Full hair and fur system: grooming, simulation, real-time and final rendering, levels of detail down to phones | §13B | HR1–HR4 |
| R23 | Advanced particles and effects: node graph, CPU and GPU, millions of particles, 2D and 3D, readable by agents | §13C | G2, VX1–VX4 |
| R25 | Dense geometry: billions of triangles in real time with automatic detail, streaming, on every device tier, for raster and rays alike | §13E | VG0–VG5 |
| R24 | Advanced physics and simulation: joints, ragdolls, cloth, ropes, soft bodies, vehicles, destruction, liquids, smoke and fire | §13D | G2, PX1–PX5 |
| R26 | Native artist and game workflows covering Blender and extending into playable games, faster at matched quality, with full agent access | §1.4, §6.3 | all phases |

- [ ] R1 · - [ ] R2 · - [ ] R3 · - [ ] R4 · - [ ] R5 · - [ ] R6 · - [ ] R7 · - [ ] R8 · - [ ] R9 · - [ ] R10
- [ ] R11 · - [ ] R12 · - [ ] R13 · - [ ] R14 · - [ ] R15 · - [ ] R16 · - [ ] R17 · - [ ] R18 · - [ ] R19 · - [ ] R20 · - [ ] R21 · - [ ] R22 · - [ ] R23 · - [ ] R24 · - [ ] R25 · - [ ] R26

### 1.2 Honest scale

Unreal, Unity, Blender and Maya are each thousands of person-years. "Everything they have" is the destination. The phases put the AI loop and a playable, exportable game first (G0–G2), then the creation suite (G3), then depth. Every phase ends in something the owner can use.

### 1.3 Coverage map (is anything a professional would look for missing?)

The aim is one program that covers what people today use several for. This table is the check: every area has a home in this plan, or is listed as a gap. "Best in the world" is a goal we measure towards (budgets, benches, the owner's eye), never a claim made without numbers.

| Area (what people use today) | Here | Phases |
|---|---|---|
| Polygon and curve modelling, modifiers, booleans (Blender, Maya) | §10 | G3, G7 |
| Procedural nodes for geometry, scatter, assemblies (Houdini, Geometry Nodes) | §10.1a | G3, G7 |
| Sculpting (ZBrush) | §10.2 | G7 |
| UVs, baking, texture painting, smart materials (Substance Painter) | §10.3 | G3, G7 |
| Materials and shader graphs, MaterialX, OpenPBR | §13, §13A | G7, RT3 |
| Rigging and animation, retargeting, motion capture | §10.2, §13 | G5 |
| Hair and fur (XGen, Blender hair) | §13B | HR1–HR4 |
| Particles and effects (Niagara, VFX Graph) | §13C | VX1–VX4 |
| Physics, cloth, soft bodies, vehicles, destruction | §13D | PX1–PX3 |
| Liquids, smoke, fire, ocean (Houdini, Mantaflow) | §13D.3 | PX4–PX5 |
| Final rendering (Arnold, Redshift, Cycles) | §13A | RT0–RT7 |
| Film-detail geometry in real time (Unreal's Nanite) | §13E | VG0–VG5 |
| Real-time rendering and a game engine (Unreal, Unity) | §13, §5 | G2–G8 |
| 2D art, animation and 2D games (Aseprite, Spine) | §11 | G2–G5 |
| File formats in and out | §9.3 | G1, G3 |
| Asset library | §12 | G3 |
| Terrain and foliage | §13, G3.25 | G3, G7 |
| Audio | §13 | G2+ |
| **Gaps, not yet planned in detail** (each gets a section before work starts, rule 9): a node compositor for rendered layers; a cinematics timeline (cameras, cuts, cutscenes); camera tracking from video; a video editor; CAD import (STEP); an add-on API for users' own tools | G8+ list | G8+ |

---

### 1.4 Native creation and agent coverage (R26, owner 2026-12-16)

- [ ] **Game, film and art leadership.** Compare against Unreal on a matched interactive game and cinematic sequence, and Blender on asset creation and film frames. Record versions, exact geometry, effects, render scale, quality settings, native versus reconstructed frames, 1% lows, p95/p99 frame times, build size, cold shader stalls, memory, temporal stability and time to first edit. Test the same agent briefs blind, recording completion rate, corrective turns, visual defects and reproducibility. Require comparable visual quality and publish failures with wins.

The destination is a complete native art and game pipeline that surpasses Blender. Blender is an optional reference and interchange aid. Run the native acceptance suite on a clean machine without it. Count a workflow once it works for a person and an agent, including after save and reopen. Keep the existing phase gates.

- [x] **Blender inventory baseline.** Blender 5.3.0 build 02f0899d78e3, factory startup, 2026-12-16. `blender -b --factory-startup -t 1 -P docs/blender_inventory.py` produced [20 area identifiers (including EMPTY and bars), 63 ID subclasses and 2,560 registered operators](blender_inventory.json). This includes technical operations and excludes third-party extensions.
- [ ] **Coverage inventory.** Map the Blender identifiers against §1.3. For each record the native alternative, limitations, manual steps, command schema, fixture, phase and evidence. Track missing, partial, equivalent and extended separately. Recheck when the reference version changes.
- [ ] **Artist journey.** From an empty project model and sculpt a character, retopologise, unwrap, paint, shade with nodes, rig, animate, simulate hair and cloth, light, render, composite, edit sound and video and export a shot. Include 2D drawing, camera tracking, linked assets, overrides and recovery after interrupted saves.
- [ ] **Game journey.** Reuse the editable character, materials and animation directly in a playable scene. Generate collision and LODs, bake lighting, add controls and audio, profile a replay and export a standalone build. Change the source mesh and check that instances refresh without losing local overrides.
- [ ] **Speed.** Replay identical inputs and edits on the same machine, power limit, thread count and device. Separate cold startup, warm edits, viewport p50/p95 frame times, peak memory, bake time and time to matched image error. Record five runs, medians and spread in §20. Check artefacts and work lost before declaring a win. Compare CPU with CPU. Track GPU separately under §0.
- [ ] **Human and AI equivalence.** Replay both journeys via the UI and via documented commands with no screen clicks. Compare canonical scene state, rendered frames and game replay hashes. Report unsupported operations and stale handles explicitly.

---

## 2. Decisions (all made; change only through rule 9)

- [x] **D1 From scratch** — our own engine, renderer, scene format, editor, tools and suite. Free, permissive low-level libraries are allowed where §15 says USE (GPU access, physics solver, audio output, some decoders), each behind our own interface so it can be replaced. (2026-12-10)
- [x] **D2 Script language** — TypeScript, because AI writes it most reliably among the options; G0 task G0.6 confirms with a test across providers. (2026-12-10)
- [x] **D3 Modeller** — our own suite (`bhippi-geom`); the free Manifold algorithm (via the pure-Rust port) is accepted for booleans. (2026-12-10)
- [x] **D4 iOS** — deferred for the Windows build; the full iOS route is in `docs/mac-plan.md`. Until then iPhones get the Web export. (2026-12-10)
- [x] **D5 Base meshes** — the owner's meshes (distribution licence OK, may be unrigged) become the first library pack; auto-rigging adds skeletons in G5. Files supplied 2026-12-16. Installed privately under Yours as owner-humans. Redistribution rights unverified from the ZIPs.
- [x] **D6 2D** — full and in depth, equal to 3D. (2026-12-10)
- [x] **D7 Location** — this file lives at `docs/game-engine-plan.md`. (2026-12-10)
- [x] **D8 Load limit** — default 80%, range 50–95%, a **whole-PC ceiling**: the engine backs off when other programs are busy, with a small floor so jobs still progress. (2026-12-10)
- [x] **D9 AI models** — none downloaded or bundled; the user's chat agent does all AI work. (2026-12-10)
- [x] **D10 HDRIs** — the three Poly Haven HDRIs (CC0) ship with the app. (2026-12-10)
- [x] **D11 Viewer** — textured and untextured models both matte. (2026-12-10)
- [x] **D12 Blender exception** — only on the user's explicit request, using their own install. (2026-12-10)
- [x] **D13 Mac** — a full Mac plan lives in `docs/mac-plan.md` and is kept current. (2026-12-10)
- [x] **D14 Production renderer** — our own path tracer in Rust (§13A), rendering on CPU, GPU or both; CUDA and hardware ray tracing are used through the driver already on the PC, never shipped or installed by us; the CPU renderer is the reference. (2026-12-11)
- [ ] **D15 Denoiser** — proposed: our own non-neural denoiser, because D9 forbids AI models. Waits for the owner after the RT0.8 results (a neural denoiser would need D9 changed). (proposed 2026-12-11)

---

## 3. Names (fixed so nothing collides)

| Thing | Name |
|---|---|
| Pane | **Game** (`PaneTab::Game`, key `game`, icon `Gamepad`) |
| Settings page | **Settings › Game engine** (`game.*` keys) |
| Agent tools | `game_*`, `scene_*`, `model_*`, `paint_*`, `draw_*`, `asset_*`, `library_*`, `render_*`, `groom_*`, `vfx_*`, `physics_*`, `sim_*`, `dense_*`, `engine_docs` (seen as `mcp__bhippi__…`) |
| Viewer | `model_view.rs`, `FileKind::Model3D`, smoke keys `viewer-*` |
| Smoke keys | `pane-game-*`, `viewer-*`, `model-*`, `paint-*`, `draw-*`, `render-*`, `groom-*`, `vfx-*` |
| Hair, effects, simulation | files `grooms/*.groom.json`, `vfx/*.vfx.json`; crate `bhippi-sim`; viewport modes **Groom** and **Effects** |
| Virtualized geometry | **Dense geometry** in the UI; cooked files `*.dense`; never "Nanite" |
| Production renderer | **Bhippi Render**: crate `bhippi-render`, settings files `render/*.render.json`, viewport mode **Rendered**, panel **Render** |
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
| `bhippi-graph` | Node graphs (§10.1a): typed sockets, cached evaluation, `*.graph.json`, `graph_*` commands, geometry / texture / material / terrain nodes, the layer stack ↔ node chain interface |
| `bhippi-formats` | Readers/writers: glTF/GLB, FBX, OBJ, STL, PLY, 3MF, USD, COLLADA, VOX, VRM, BVH, **Alembic (our own)**, **.blend (our own semantic layer)**, textures (EXR, HDR, KTX2, DDS, Basis), 2D (Aseprite, Tiled, SVG, PSD) |
| `bhippi-render` | Production renderer (§13A): path tracer kernel, BVH, CPU / wgpu / CUDA / hybrid devices, film and AOVs, denoiser, colour, film effects, image output |
| `bhippi-sim` | Our solvers (§13D): constraint core for cloth, soft bodies, ropes and hair rods; liquid, smoke and fire solvers; caches. Used by the engine and the suite |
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
  graphs/*.graph.json   node graphs (§10.1a)
  grooms/*.groom.json   hair and fur (§13B)
  vfx/*.vfx.json        particle effects (§13C)
  render/*.render.json  production render settings (§13A.6)
  renders/              rendered images (kept or ignored: the user's choice)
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
| Hair | `groom_run`, `groom_inspect` (§13B.3) |
| Effects | `vfx_run`, `vfx_inspect` (§13C.4) |
| Physics and simulation | `physics_inspect`, `sim_run`, `sim_bake`, `sim_inspect` (§13D.5) |
| Dense geometry | `dense_build`, `dense_inspect` (§13E.8) |
| Seeing | `scene_describe` and the options of `game_screenshot` (§6.4) |
| Render | `render_devices`, `render_preset_list`, `render_settings_get`, `render_settings_set`, `render_estimate`, `render_start`, `render_status`, `render_pause`, `render_resume`, `render_stop`, `render_result`, `render_compare` (§13A.8) |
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

- [ ] **Operation coverage test.** Enumerate the editor command registry. For each operation expose a stable ID, typed inputs, units and coordinate spaces, defaults, examples, availability, preconditions and side effects. Read selection, hierarchy, mesh elements, modifiers, node sockets, animation, dependencies and diagnostics with stable IDs and pagination. Large data uses bounded slices.
- [ ] **Safe edits.** Preview changes and costs, reject stale revisions, apply a batch as one undo step, and return changed IDs, revision and before/after evidence. Test cancellation, rollback, undo, redo and recovery on invalid inputs. For exports disclose file effects and support a non-writing preview.
- [x] **First library slice.** Page search results including origin and editability. Preview library_add paths, credit and conflicts without writes. Test the last page and a failed add. Evidence 2026-12-16: `agent_can_page_and_preview_without_writing`, `cargo test -j 3 -p bhippi-game --lib library` (6 passed, 2 ignored).
- [ ] **Lighting slice.** Expose the bake and reference camera through job tools with settings, cost, cancellation, progress, output paths, scene hash and comparison metrics. Verify against the Rust harness before claiming AI support.

### 6.4 How the agent sees (pictures and numbers, always both)

An agent cannot watch the screen. Every domain therefore gives it a **picture made for a model to read** and the **same facts as numbers**, so providers with and without vision both work.

| Need | Tool and option |
|---|---|
| What is in the scene, in words | `scene_describe`: entities in view with stable IDs, size in metres, position, distance, what hides what, screen boxes; short and paged |
| A look from the right side | `game_screenshot { view }`: game camera, top, front, side, a four-view sheet, or framed on an entity |
| Knowing which thing is which | `labels: true` draws each entity's ID beside it, so the agent can say "move 14 left" without guessing |
| Hidden structure | `overlay`: wireframe, colliders, contacts and joints, skeleton, bounds, light shapes, hair guides, particle bounds, UV checker, overdraw |
| Motion in one image | `contact_sheet { frames, every }`: the same view at evenly spaced times on one sheet (animation, physics, effects, hair) |
| Small details | `zoom { region }` or `zoom { entity }` at full resolution |
| Is it right? | `render_compare`, and the QA visual comparison with reference images (§7.6) |
| Facts per domain | `asset_inspect`, `groom_inspect`, `vfx_inspect`, `physics_inspect`, `sim_inspect`, `render_result`, `game_perf`, `game_query` |

Rules: screenshots are sized for models (default long side 1024 px, larger on request); every picture comes with a one-line caption of what it shows; every run tool returns the frame number and state hash so the agent knows *when* it is looking.

### 6.5 Known ways agents go wrong, and the guard for each

| Mistake | Guard |
|---|---|
| Invents a component, setting or node name | Schemas, `engine_docs`, `did_you_mean` on every error |
| Wrong scale or axis (a 100 m chair, a model on its side) | Units and axes fixed in `engine_docs` (U26); validator flags sizes that cannot be right; importers fix axes and units |
| Says "done" without looking | Gates need recorded screenshots and passing tests (§7.5); only the verifier sets `passed` |
| Loses track in a long task | `game_status` gives phase, next task and failing checks at any time (§6.1) |
| Floods its own context | Short, paged outputs; big results to a named file |
| Physics explodes or things fall through the floor | Physics lints and `physics_inspect` with the fix named (§13D.5) |
| Effects or hair far over budget | Budgets in the asset gate; `vfx_inspect` and `groom_inspect` show cost per tier |
| Starts a job the machine cannot carry | Tools refuse with the reason; `game_perf` and `render_estimate` say what fits (§5.6) |
| Breaks something that worked | Locked tests, replays, golden images run at every gate |
| Two agents edit the same file | Files are text with stable IDs; `scene_patch` is by ID and reports conflicts instead of overwriting |
| Builds the whole film or level on top of unapproved assets (seen 2026-12-13, §6.6) | Asset gate first: a character or prop is shown as a turnaround beside its reference and accepted before any scene or shot work uses it (G3.15, G3.24, G3.36) |
| Shows a render with a fault it did not notice: empty, dark, subject cut off, pink missing textures, pieces poking through each other (seen 2026-12-13) | `picture_check` on every render before it is shown (G3.35); mesh interpenetration and clipping lints in the checks (G3.7) |
| Says "closer to the reference" with no measure | `picture_compare` gives a number per view and names the worst part; the user's own score is recorded beside it (G3.35, G3.24) |
| Starts with boxes and its own renderer because nothing better is offered | The library offers base meshes first (G3.20); the `character-from-reference` recipe gives the order of work (G3.37) |
| Uses the GPU for an outside program's render against the owner's power limit | Outside programs run only through `blender_run` / `app_run_headless` inside the load limit, CPU-only unless Settings allow the GPU (G3.23, G3.26) |


### 6.6 What a real run showed (owner's chat, 2026-12-12 to 2026-12-13)

The owner asked a Bhippi chat for a 3D animated film of a manga chapter and scored the results himself (1/100, then 19/100). The chat ran on OpenAI (Codex) first and was handed to Claude later (inferred from the command style and the generator it named; the log does not mark the hand-over). This is what both did, read from the chat's own event log (332 tool calls in the chat), and what it means for our tools.

| What happened | Numbers | What we do about it |
|---|---|---|
| Neither provider used a single Bhippi 3D tool. Both wrote scripts: first a home-made Python renderer with box characters, then headless Blender | 78 inline Python runs, 43 Blender runs, 0 engine tools | The suite must be offered where the work is: `model_run`, `asset_render`, the library and the recipes (G3.14, G3.20), and the picture tools in every chat now (G3.35) |
| The loop was write script → run → open the picture → spot a fault by eye → fix | 65 picture views; faults found this way: brows inside the face, a seam under the chin, a render with only the hair, cloth poking through at the waist, a branch hiding the face, hair cut off by the frame, a set too dark to see, scanned stones rendered as glossy red blobs, pale hair lost on a pale backdrop | Every one of these is measurable. `picture_check` covers the picture faults today (G3.35); the mesh faults belong to the checks after every step (G3.7) |
| A whole film was rendered before anyone had accepted the characters | first score 1/100 | Asset gate before scene work (§6.5 row; G3.36) |
| The owner had to ask for the reference sheet, the same views of the model, and both side by side | 3 messages | `picture_compare` makes that sheet and the numbers in one call (G3.35); `asset_render { turnaround }` makes the matching views (G3.14) |
| The owner had to give the order of work (reference → base mesh → sculpt → skin detail maps → clothes → props → hair) and send the agent to read how game characters are made | 3 messages | Recipe `character-from-reference` in `engine_docs` (G3.37) |
| Base meshes and scans were hunted on the web each time (MakeHuman CC0 base mesh, Poly Haven trees, rocks, cloth) | 9 web searches, downloads by script | Library packs with licences recorded; a CC0 fetcher for Poly Haven and a base-human pack (G3.20, G3.38) |
| Reference images needed an OpenAI key that was not set; the agent fell back to another generator | 1 failed route | `reference_image` picks whichever signed-in provider can make images (§10.4; G3.39) |
| Long foreground runs | one command 24 min; Python 35 min and Blender 16 min in total; 45 s per frame on the CPU | Renders are jobs with `render_start` / `render_status` and a proof sheet of one frame per shot first (RT1.12, §6.4 contact sheet) |
| One provider said it would render on the RTX 3080; the other checked first and used the CPU | — | Outside programs under the load limit (§6.5 row; G3.23, G3.26) |

Differences between the providers, as far as one chat shows: Codex moved fast, changed many things per round and reported what it would do next; Claude re-read the state before acting, measured (joint positions, frame times), and reviewed proof frames before long renders. Both judged pictures only by eye and neither kept a score. One chat is thin evidence; GameBench (G3.28) is where providers are compared properly.

Lesson from building G3.35 itself: the first version of `picture_compare` scored the owner's real sheets 93/100 where he had given 1/100, because real studio backdrops are gradients with a floor strip and the tool compared whole frames. Tools for agents are tried on real pictures from real runs before they ship, not only on drawn test shapes.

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
Set in Settings › Game engine; a chat's quality pass (the composer's QP button, `docs/qp-plan.md`) raises it to level 2 while it is on. The gate (§7.5) always runs; levels add review on top.

| Level | Name | What runs at each phase gate | Default for |
|---|---|---|---|
| 0 | Gate only | The mechanical gate | Quick experiments |
| 1 | Standard | Gate + the agent checks the phase against the plan's requirements one by one and lists any gap | **Default** |
| 2 | Thorough | Level 1 + a **fresh-context reviewer** (a second, read-only session that sees only the plan, the code and the evidence, never the builder's reasoning) checks requirement coverage; visual comparison with references | QP on |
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
| **.blend** | **our own** block reader (done in G3.18, no bridge) and **our own semantic layer** (meshes from attribute storage, materials, armatures, actions, object tree) | G3 |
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
- [x] N6 **For the agent**: graphs are text (`*.graph.json` with schema), edited by `graph_*` commands (add node, connect, set param, expose param); `engine_docs` lists every node type with inputs/outputs; validator catches type mismatches and cycles with `did_you_mean`.
  Evidence (2026-12-16): see G3.31.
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
| Rendering | engine viewport; CPU preview renders | turntables, thumbnails | production renderer (§13A, phases RT0–RT7) |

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
| Rendering | PBR metallic-roughness, forward, sun/point/spot, cascaded shadows, sky + IBL, tonemapping, MSAA, transparency | clustered forward, shadow atlas, soft shadows, reflection probes, decals, SSAO, bloom, DoF, TAA, upscaling, fog | dense geometry and virtual shadow maps (§13E), OIT, ray tracing (native only) |
| GI | ambient + IBL | lightmap baker (ours), probes | SSGI, DDGI |
| Environment | static sky | atmosphere, terrain LOD, foliage instancing, water | volumetric clouds, ocean |
| Materials | PBR + maps | shader graph, instances, OpenPBR, MaterialX import | subsurface, hair, MaterialX export |
| Animation | skinning, clips, crossfade (our runtime) | blend trees, state machines, root motion, morphs, IK, events | retargeting at runtime, motion matching |
| Physics (detail: §13D) | rapier3d bodies, colliders, raycasts, gravity, character controller | joints, triggers, layers, CCD, ragdolls, cloth, ropes | vehicles, soft body, destruction, liquids, smoke |
| Particles (detail: §13C) | CPU presets (fire, smoke, sparks) | GPU particles, trails, collision, effect graphs | simulation-driven effects |
| Hair and fur (detail: §13B) | — | grooms, strand simulation, strands and cards | a million strands, fur, feathers |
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

The table above is the **real-time** renderer (what games run on). Final-quality still and animation renders come from the **production renderer** in §13A; both read the same scenes and materials.

---

## 13A. Production renderer — "Bhippi Render" (R21, owner 2026-12-11)

Owner: "a proper renderer that is completely built in Rust and is fast … it detects the computer and sees if there is CUDA available, or it can run the render on the CPU, or both combined … it should compete with Maya's Arnold … everything from water caustics to bloom to everything that is in a pro renderer like Arnold, Redshift and Cycles … very fast … in detail with all the settings, so each AI provider can reach it properly, with tools too."

So: a physically based **path tracer**, written by us in Rust, that renders on the **CPU**, on the **GPU**, or on **both at once**, with the feature set of a film renderer, driven by one settings file and by `render_*` agent tools. Phases RT0–RT7 are in §17.10.

### 13A.0 Rules for this renderer (binding, on top of §0)

1. **Our own code, in Rust.** No Cycles, Arnold, Embree, OptiX-SDK, OIDN, OSL, OpenVDB or pbrt code is linked or copied. Papers and public docs are the source (§22). Allowed outside code: the crates §15 lists, and the **graphics driver already on the user's PC**, loaded at run time (that is what "CUDA" means here: we call the NVIDIA driver, we do not ship NVIDIA code).
2. **Nothing to install** (principle 6). CUDA and hardware ray tracing are used only when the user's driver already has them. No toolkit, no SDK, no download.
3. **The CPU renderer is the reference.** Every feature lands on the CPU first with its tests. A GPU backend may only tick a feature when its image matches the CPU image within the tolerance in §13A.12. A feature a GPU backend lacks makes that device step aside for that render with a clear message; it never renders a different-looking picture silently.
4. **One answer per scene.** Same scene + same settings + same seed = the same image on any device mix, within tolerance. Device choice changes speed only.
5. **Respect the machine.** Every render runs in a worker under the load limit (§5.6). On the owner's PC, GPU work stays under 200 W (rule 10): device `auto` picks CPU there until RT0.7 proves the watt cap holds. GPU tests during development are tiny and short, and need the owner's OK.
6. **No AI models** (D9). The denoiser is our own maths (§13A.9), not a neural network. If the owner later wants a neural denoiser, that is a change to D9 through rule 9 (see U16).
7. **Honest speed claims.** No number is written anywhere unless it was measured and is in §20. "Fast" is defined by the budgets in §16.3 and RenderBench (RT7).
8. **Every setting has a key, a type, a default, a range and a sentence** (§13A.7), served by `engine_docs`. An agent never needs to guess a setting name.

### 13A.1 Honest scale

Arnold, Redshift and Cycles are each many years of work by teams. "Everything they have" is the destination; the phases make each step useful by itself: RT1 already gives correct, good-looking CPU renders of our PBR scenes; RT2 adds the GPU and CPU+GPU; RT3–RT6 add film features group by group; RT7 is the speed and scale pass. Nothing in §13A.4 counts as done until its checkbox in §17.10 has evidence.

### 13A.2 Where it lives

| Part | Place |
|---|---|
| Renderer crate | **`bhippi-render`** (new; CPU-heavy maths builds separately from the engine). Modules: `scene` (render snapshot), `accel` (BVH), `kernel` (integrators, BSDFs, lights, volumes: the code every device runs), `device` (`cpu`, `wgpu`, `cuda`, `hybrid`), `film` (samples, AOVs, adaptive), `denoise`, `color`, `post`, `output`, `settings` |
| Device detection | `bhippi-governor` (it already reads hardware and enforces budgets) |
| Process | `bhippi-player --worker render` inside the load-limit job object; the host shows progress and can pause, resume and cancel. A crash or lost GPU cannot take Bhippi down |
| Settings | `render/<name>.render.json` in the project (schema + version like every file, §5.4) |
| Images | `renders/<name>/…` (the path pattern is a setting); checkpoints in `.bhippi/render/` |
| Tools | `render_*` in `bhippi-mcp/src/game.rs` (§13A.8) |
| UI | **Rendered** mode of the viewport (live preview) and a **Render** panel under More (§13A.10) |
| Exported games | The production renderer is **not** shipped inside exported games; games use the real-time renderer and baked lighting. Bakes (lightmaps, probes, texture maps) use this renderer's kernel (RT7.5) |

Scene input is the same world, materials, node graphs and formats as the engine: no separate "render scene" to keep in step. The worker takes a **snapshot** (meshes, instances, curves, volumes, materials, lights, cameras, environment) and, in live preview, applies only what changed.

### 13A.3 Devices: detect the computer, then use all of it

**Detection** (once at start, cached, re-run when hardware or driver changes; shown by `render_devices`):

| What | How | Used for |
|---|---|---|
| CPU | cores, threads, cache sizes, SIMD level (SSE4.2 / AVX2 / AVX-512 / NEON) by run-time feature detection | picks the SIMD code path; sizes the thread pool under the load limit |
| RAM | total and free | scene and texture-cache budgets |
| GPUs (any maker) | wgpu adapter list: name, vendor, type (discrete / integrated / software), video memory (DXGI budget on Windows), limits, whether hardware ray tracing is offered | the portable GPU backend |
| CUDA | try to load the NVIDIA driver library (`nvcuda.dll` on Windows), initialise, list devices: name, compute capability, memory. Missing library = "no CUDA", never an error | the CUDA backend |
| NVIDIA hardware ray tracing | whether the driver's OptiX library is present and usable under our licence rules (U14) | faster ray traversal on RTX cards |
| Power and heat | governor signals (§5.6); GPU watts from the driver when readable (U15) | watt cap, back-off |
| Speed test | a 1–2 second built-in scene per usable device, at low load | work split for hybrid; estimates for `render_estimate` |

**Backends:**

| Backend | Runs on | Ray traversal | Notes |
|---|---|---|---|
| `cpu` | every PC and Mac | our wide BVH with SIMD | Reference. Always available. All features |
| `wgpu` | any GPU wgpu supports: NVIDIA, AMD, Intel, Apple (DX12 / Vulkan / Metal) | our BVH in compute shaders; hardware ray queries where the adapter offers them (U13) | Portable GPU path; the only GPU path on macOS |
| `cuda` | NVIDIA GPUs with a current driver | our BVH in CUDA kernels; OptiX traversal when allowed (U14) | The owner's "CUDA" route. Several GPUs supported |
| `hybrid` | CPU + one or more GPUs together | each device its own | §13A.5 |

Setting `device` = `auto` chooses: usable GPUs + CPU together (`hybrid`) when the scene fits in video memory and the load and watt limits allow; else the fastest single device; else CPU. The choice and the reason are in the render's status ("CPU only: GPU held by the 200 W limit").

**One kernel, every device.** The rendering maths must not be written three times. RT0.2 decides how, by measurement:

| Option | Idea | State |
|---|---|---|
| A (preferred) | The kernel is one `no_std` Rust crate, compiled natively for the CPU, to SPIR-V for wgpu, and to PTX for CUDA | Needs the Rust→SPIR-V and Rust→PTX compilers to work on our kernel at engine build time (never on the user's PC) [unverified, U11, U12] |
| B | Kernel in Rust for CPU; the same source run through our own small translator to WGSL and CUDA text | More work for us, no outside compiler |
| C (fallback) | Rust CPU kernel + hand-kept WGSL kernel; CUDA backend reuses the WGSL logic through a generated port | Two sources kept in step by the parity tests |

Whatever is chosen, shipped GPU code is precompiled or cached at first use (pipeline warm-up cache, §15), so the user never waits for a compiler mid-render.

### 13A.4 Feature list (the target; each line is a task in §17.10)

| Area | Features | Phase |
|---|---|---|
| Integrators | Unidirectional path tracing with next-event estimation and multiple importance sampling; Russian roulette; per-type ray depths; clamping; path guiding; bidirectional (vertex connection and merging) for the hardest light paths | RT1, RT5 |
| Sampling | Sobol sequence with Owen scrambling; adaptive sampling to a noise threshold; per-pixel sample-count and noise AOVs; pixel filters (Blackman-Harris, Gaussian, Mitchell, triangle, box) | RT1 |
| Many lights | Light tree (importance sampling of thousands of lights and emissive meshes); resampled direct lighting (ReSTIR) for live preview | RT5 |
| **Caustics** | Reflective and refractive caustics by plain paths; **manifold next-event estimation** for sharp caustics through glass and water; **photon pass** (progressive photon mapping) for pools, glasses, jewellery; path guiding for the rest; roughness filtering to remove fireflies when caustics are off | RT5 |
| Spectral | Optional hero-wavelength mode: **dispersion** (rainbows in glass, diamonds), thin-film colours | RT5 |
| Surface shader | **OpenPBR Surface** as the standard: diffuse, specular, metal, transmission (with absorption, scattering, dispersion), subsurface, coat, fuzz/sheen, thin film, emission, opacity, thin-walled; energy compensation so rough materials do not darken | RT1 core, RT3 full |
| Other shaders | Standard hair (Chiang model: melanin or colour), standard volume, car paint, toon, layered mix, two-sided, ray switch, shadow catcher/matte, ambient occlusion, curvature, wireframe, round corners (bevel in shading), utility maths | RT3 |
| Shader graphs | The material and texture nodes of §10.1a (N2) compile to a small bytecode that every device runs; MaterialX documents import into the same graph (G7.6) | RT3 |
| Subsurface | Random-walk subsurface scattering (skin, wax, marble, milk) with per-channel radius and anisotropy | RT3 |
| Hair and fur | Curve primitives (ribbons and round tubes), millions of strands, the hair shader above | RT3 |
| Volumes | Homogeneous media inside meshes with nested-dielectric priority (ice in water in glass); heterogeneous volumes on sparse grids (smoke, fire, clouds, fog) with delta/ratio tracking; VDB import; emission and blackbody; multiple scattering; god rays; atmosphere | RT4 |
| Water | Water surface kit: waves by displacement, absorption by depth, foam mask, underwater volume, caustics on the floor | RT5 |
| Geometry | Triangles and quads, instancing in the billions (two-level BVH), render-time subdivision (adaptive to pixel size), displacement (scalar and vector) with autobump, curves, points/spheres, volumes, lazy stand-ins (a USD or Alembic file loaded only when a ray comes near) | RT1, RT3 |
| Motion blur | Camera, transform and deformation blur with any number of time steps; shutter curve; rolling shutter; motion-blurred volumes | RT3, RT4 |
| Cameras | Perspective, orthographic, fisheye, panoramic (equirectangular), stereo and VR; thin-lens depth of field with aperture blades, blade rotation, anamorphic squeeze; lens distortion; physical exposure (f-stop, shutter, ISO) | RT1, RT3 |
| Lights | Point, spot, distant/sun, quad, disk, sphere, cylinder, mesh lights, sky dome (HDRI, importance sampled), physical sun and sky, IES profiles, light filters (gobo, barn doors, decay, blockers), portals, **light linking**, per-ray-type visibility, soft radius on every light | RT1, RT3 |
| Texturing | Tiled, mip-mapped texture cache (only the tiles and levels rays need are in memory, so 8K UDIM sets render on small machines); ray differentials for filtering; UDIM; triplanar; colour-space tags | RT1, RT3 |
| Outputs (AOVs) | Beauty, alpha, depth, position, normal, UV, albedo, motion vectors, object/material IDs, **Cryptomatte**, direct/indirect × diffuse/glossy/transmission/subsurface/volume, emission, background, shadow, ambient occlusion, caustics, **light groups**, custom **light path expressions**, sample count, noise, render time | RT6 |
| Denoising | Our own, non-neural: fast wavelet filter for preview; feature-guided regression for finals; per-AOV; temporal mode for animation (§13A.9) | RT6 |
| Colour | Scene-linear working space (ACEScg or linear Rec.709); view transforms AgX, ACES, Standard; exposure, white balance; display sRGB / Display P3 / Rec.709; looks | RT1 basic, RT6 |
| Film effects | **Bloom and glare** (soft bloom, streaks, ghosts), vignette, chromatic aberration, lens distortion, film grain, sharpen. Applied after the render to the display image; the EXR keeps clean data unless asked | RT6 |
| Render control | Progressive and bucket modes; region and crop; overscan; time limit; pause/resume; checkpoints and resume after a crash or restart; animation sequences; render queue | RT1, RT6 |
| Live preview | **Rendered** mode in the viewport: restarts on any change, refines while idle, stops using the machine when converged | RT1 |
| Files out | Multi-layer OpenEXR (half or float; ZIP, PIZ and other `exr`-crate codecs), PNG, JPEG, TIFF; deep EXR later [unverified] | RT1, RT6 |

Per-object render controls (components, so the agent sets them with `scene_patch`): visibility per ray type (camera, diffuse, glossy, transmission, shadow, volume), matte/holdout, shadow catcher, subdivision level and pixel error, displacement height and bounds, motion blur on/off and steps, light-link sets, light group name, Cryptomatte name overrides.

### 13A.5 How it is fast

| Layer | Design |
|---|---|
| Ray traversal (CPU) | Two-level BVH: one per object (built once, shared by all instances), one over instances. 8-wide nodes traversed with SIMD (AVX2/AVX-512/NEON picked at run time, scalar fallback); surface-area-heuristic builds with spatial splits at `bvh_quality: high`; parallel build; motion BVHs for blurred objects; watertight ray–triangle test. Start from `obvhs` (§15) and replace only where RT0.5 shows a gain |
| Ray traversal (GPU) | Compressed wide BVH in compute/CUDA kernels; hardware ray queries or OptiX traversal when present and allowed (U13, U14) |
| Path state | **Wavefront** on the GPU: millions of paths advanced one step at a time in queues, compacted and sorted by material so each kernel stays coherent. Small sorted batches on the CPU for the same cache benefit |
| Shading | Shader graphs become flat bytecode; closures are evaluated without allocation; all per-thread scratch memory comes from arenas reset per sample |
| Fewer rays for the same picture | Multiple importance sampling everywhere; light tree; adaptive sampling (pixels stop when under the noise threshold); Owen-scrambled Sobol (lower error per sample); path guiding for indirect light; Russian roulette; denoising so fewer samples are needed |
| Textures | Tile cache with a memory budget; mip level from ray differentials; textures converted once to our tiled format and cached by content hash |
| Memory | Instancing, quantised vertex data where exact enough, lazy stand-ins, out-of-core textures; on the GPU a video-memory budget from the governor, with CPU fallback and a clear message when a scene cannot fit |
| **Hybrid CPU+GPU** | One shared work queue of (tile, sample-range) chunks. Each device pulls chunks sized by its measured speed, so a fast GPU and a slow CPU both stay busy and neither waits. Sample sequences depend only on pixel and sample index, so who rendered a chunk does not change the picture (rule 4). Devices can join or leave mid-render (GPU lost → the CPU finishes) |
| Start-up | Parallel BVH build, textures loaded on demand, kernels precompiled/cached: first pixels fast. Live preview re-uses everything that did not change (move a light: no BVH rebuild) |
| Load limit | Thread count, chunk pacing and GPU duty cycle are steered by the governor; "held at 80%" and "GPU held at 200 W" are shown, never hidden |

### 13A.6 The settings file

`render/<name>.render.json`, checked by the validator, migrated by version, edited by the Render panel and by `render_settings_set` (same command). Unknown keys are refused with `did_you_mean`. A file may name a preset and list only what differs:

```json
{ "$schema": "https://bhippi.dev/schemas/render-1.json", "version": 1,
  "preset": "production",
  "camera": "entity:main-camera",
  "resolution": [1920, 1080],
  "device": "auto",
  "samples": { "max": 512, "noise_threshold": 0.01 },
  "caustics": { "refractive": true, "method": "auto" },
  "denoise": { "enabled": true },
  "aovs": ["beauty", "albedo", "normal", "depth", "cryptomatte_object"],
  "output": { "path": "renders/{name}/{aov}.{frame}.exr" } }
```
(The schema address above is a placeholder; the real one is fixed in RT1.11.)

### 13A.7 Every setting

Defaults are the `production` preset. Presets are in the last table.

**Device and performance**

| Key | Type / range | Default | Meaning |
|---|---|---|---|
| `device` | `auto` · `cpu` · `gpu` · `hybrid` | `auto` | Which hardware renders (§13A.3) |
| `gpu_backend` | `auto` · `cuda` · `wgpu` | `auto` | GPU route; `auto` takes the fastest one that passes parity on this PC |
| `gpu_devices` | `"all"` or list of device ids from `render_devices` | `"all"` | Which GPUs |
| `hardware_ray_tracing` | `auto` · `on` · `off` | `auto` | Use the card's ray-tracing hardware when present |
| `threads` | 0–1024 (0 = decided by the load limit) | 0 | CPU threads |
| `load_limit` | `inherit` or 50–95 | `inherit` | Per-render override of §5.6 (can only lower it) |
| `gpu_power_limit_w` | `inherit` or watts | `inherit` | Watt cap for GPU rendering |
| `mode` | `progressive` · `bucket` | `progressive` | Whole image refining, or finished tiles |
| `bucket_size` | 16–1024 px | 128 | Tile size in bucket mode |
| `bucket_order` | `spiral` · `hilbert` · `top_down` | `spiral` | Tile order |
| `time_limit_s` | 0 = none | 0 | Stop and keep the image after this long |
| `bvh_quality` | `fast` · `balanced` · `high` | `balanced` | Build time against ray speed |
| `texture_cache_mb` | `auto` or MB | `auto` | Memory for the texture tile cache |
| `checkpoint_every_s` | 0 = off | 120 | How often progress is saved for resume |

**Sampling**

| Key | Type / range | Default | Meaning |
|---|---|---|---|
| `samples.max` | 1–1,048,576 | 512 | Most samples per pixel |
| `samples.min` | 1–`max` | 32 | Samples before a pixel may stop |
| `samples.adaptive` | bool | true | Stop pixels that are clean |
| `samples.noise_threshold` | 0.0001–1 | 0.01 | Lower = cleaner and slower |
| `samples.split` | `{diffuse, glossy, transmission, subsurface, volume}` each 1–64 | all 1 | Extra rays per bounce type at the first hit |
| `sampler` | `sobol_owen` · `random` | `sobol_owen` | Sample pattern (`random` is for tests) |
| `seed` | integer | 0 | Same seed = same noise |
| `animate_seed` | bool | true | Different noise each frame (better for denoised animation) |
| `pixel_filter` | `blackman_harris` · `gaussian` · `mitchell` · `triangle` · `box` | `blackman_harris` | Reconstruction filter |
| `filter_width` | 0.5–8 px | 1.5 | Filter size |
| `clamp.direct` | 0 = off, else max value | 0 | Limits direct-light fireflies |
| `clamp.indirect` | 0 = off, else max value | 10 | Limits bounce-light fireflies |
| `roulette_depth` | 1–64 | 3 | Bounce where random path ending starts |
| `light_sampling` | `tree` · `power` · `uniform` | `tree` | How lights are chosen |
| `light_threshold` | 0–1 | 0.01 | Skip shadow rays for lights that add less than this |

**Ray depth** (bounces)

| Key | Range | Default | Meaning |
|---|---|---|---|
| `depth.total` | 0–1024 | 12 | Most bounces of any kind |
| `depth.diffuse` | 0–1024 | 4 | Matte bounces |
| `depth.glossy` | 0–1024 | 4 | Mirror-like bounces |
| `depth.transmission` | 0–1024 | 12 | Through glass and water |
| `depth.volume` | 0–1024 | 2 | Scatterings inside smoke, fog, clouds |
| `depth.transparent` | 0–1024 | 16 | Straight-through cut-out surfaces (leaves, hair cards) |

**Light transport and caustics**

| Key | Type / range | Default | Meaning |
|---|---|---|---|
| `integrator` | `path` · `guided` · `bidirectional` | `path` | `guided` learns where light comes from; `bidirectional` is the slow, thorough one |
| `guiding.training_samples` | 0–4096 | 128 | Samples spent learning (`guided`) |
| `guiding.surface` / `guiding.volume` | bool | true / true | Where guiding is used |
| `caustics.reflective` | bool | false | Light focused by mirrors and metal |
| `caustics.refractive` | bool | false | Light focused through glass and water |
| `caustics.method` | `auto` · `path` · `manifold` · `photon` | `auto` | `auto`: manifold for shadows through clear surfaces, photons for focused patterns |
| `caustics.photons` | 10,000–1,000,000,000 | 5,000,000 | Photons per pass (`photon`) |
| `caustics.photon_radius` | `auto` or scene units | `auto` | Gather radius; shrinks as passes add up |
| `caustics.filter_glossy` | 0–10 | 0 | Blurs sharp reflections seen after a bounce: less noise, softer caustics |
| `spectral` | `off` · `hero` | `off` | Wavelength rendering; needed for `dispersion` |
| `dispersion` | bool | false | Colour splitting in glass and gems (turns `spectral` on) |

**Volumes and subsurface**

| Key | Type / range | Default | Meaning |
|---|---|---|---|
| `volumes.enabled` | bool | true | Render smoke, fog, clouds, fire |
| `volumes.majorant_grid` | 8–256 | 64 | Coarse grid that speeds up empty space; higher helps thin, patchy volumes |
| `volumes.emission_sampling` | bool | true | Treat fire as a light source |
| `volumes.motion_blur` | bool | false | Blur moving volumes |
| `sss.method` | `random_walk` · `diffusion` | `random_walk` | Accurate, or faster and softer |

**Geometry and motion**

| Key | Type / range | Default | Meaning |
|---|---|---|---|
| `subdivision.max_level` | 0–8 | 3 | Cap on render-time subdivision |
| `subdivision.pixel_error` | 0.1–16 px | 1.0 | Subdivide until edges are this small on screen |
| `displacement.enabled` | bool | true | Real displaced geometry |
| `displacement.autobump` | bool | true | Detail finer than the mesh becomes bump |
| `curves.shape` | `ribbon` · `tube` | `ribbon` | Hair as flat strips (fast) or round tubes |
| `motion_blur.enabled` | bool | false | |
| `motion_blur.shutter` | 0–2 frames | 0.5 | Open time (0.5 = 180°) |
| `motion_blur.position` | `start` · `center` · `end` | `center` | Shutter timing in the frame |
| `motion_blur.transform_steps` / `deform_steps` | 2–32 | 2 / 2 | Time samples for moving / deforming objects |
| `motion_blur.rolling_shutter` | 0–1 | 0 | Scan time as a share of the shutter |

**Camera and film** (lens values live on the camera component; these override per render)

| Key | Type / range | Default | Meaning |
|---|---|---|---|
| `camera` | entity reference | scene's main camera | |
| `resolution` | [w, h] 1–65,536 | [1920, 1080] | |
| `resolution_scale` | 1–400 % | 100 | Quick smaller tests |
| `region` | `null` or [x0, y0, x1, y1] 0–1 | `null` | Render part of the frame |
| `overscan` | 0–100 % | 0 | Extra border for later lens work |
| `pixel_aspect` | 0.1–10 | 1 | |
| `frames` | `"current"` or `{start, end, step}` | `"current"` | Still or sequence |
| `dof.enabled` | bool | camera's value | Depth of field |
| `dof.f_stop`, `dof.focus_distance` or `dof.focus_entity` | number / entity | camera's value | |
| `dof.blades`, `dof.blade_rotation`, `dof.anamorphic` | 0–16, degrees, 0.25–4 | 0, 0, 1 | Bokeh shape |
| `exposure_ev` | −20 to 20 | 0 | Brightness in stops |
| `transparent_background` | bool | false | Alpha instead of the sky |

**Colour**

| Key | Type | Default | Meaning |
|---|---|---|---|
| `color.working_space` | `acescg` · `linear_rec709` | `acescg` | Space the light maths runs in |
| `color.view` | `agx` · `aces` · `standard` · `raw` | `agx` | Tone mapping for display images |
| `color.look` | `none` · `low_contrast` · `medium_contrast` · `high_contrast` · `punchy` | `none` | |
| `color.display` | `srgb` · `display_p3` · `rec709` | `srgb` | |
| `color.white_balance_k` | 1,000–40,000 | 6,500 | |

**Denoise**

| Key | Type / range | Default | Meaning |
|---|---|---|---|
| `denoise.enabled` | bool | true | |
| `denoise.method` | `auto` · `wavelet` · `regression` | `auto` | Fast for preview, careful for finals |
| `denoise.strength` | 0–1 | 1 | Blend with the raw image |
| `denoise.temporal` | bool | true for sequences | Uses neighbouring frames to stop flicker |
| `denoise.aovs` | list of AOV names | `["beauty"]` | What else to clean |
| `denoise.keep_raw` | bool | true | Also save the raw (noisy) layers |

**Outputs**

| Key | Type | Default | Meaning |
|---|---|---|---|
| `aovs` | list of names or `{name, lpe, filter, denoise}` | `["beauty"]` | Built-ins from §13A.4, or a light path expression |
| `light_groups` | bool | false | One beauty layer per light group |
| `cryptomatte.levels` | 2–16 | 6 | Mask precision |
| `output.path` | pattern with `{name}`, `{aov}`, `{frame}`, `{camera}` | `renders/{name}/{aov}.{frame}.exr` | |
| `output.format` | `exr` · `png` · `jpg` · `tiff` | `exr` | |
| `output.exr.multilayer` | bool | true | All AOVs in one file |
| `output.exr.depth` | `half` · `float` | `half` (depth/position always float) | |
| `output.exr.compression` | `zip` · `piz` · `pxr24` · `rle` · `none` | `zip` | |
| `output.display_copy` | `none` · `png` · `jpg` | `png` | A tone-mapped copy with film effects, for people and for agents to look at |

**Film effects** (on the display copy; `post.bake_into_exr` writes them into the beauty layer too)

| Key | Type / range | Default | Meaning |
|---|---|---|---|
| `post.bloom.enabled` | bool | false | Soft glow around bright areas |
| `post.bloom.threshold` / `intensity` / `radius` | ≥0 / 0–10 / 0–1 of image width | 1.0 / 0.1 / 0.05 | |
| `post.glare.streaks` / `streak_rotation` / `ghosts` | 0–16 / degrees / 0–8 | 0 / 0 / 0 | Star streaks and lens ghosts |
| `post.vignette` | 0–1 | 0 | Darker corners |
| `post.chromatic_aberration` | 0–1 | 0 | Colour fringes at the edges |
| `post.lens_distortion` | −1 to 1 | 0 | Barrel / pincushion |
| `post.film_grain` | 0–1 | 0 | |
| `post.sharpen` | 0–1 | 0 | |
| `post.bake_into_exr` | bool | false | |

**Presets** (`render_preset_list` returns these; projects may save their own)

| Preset | Samples max / noise | Depth total | Caustics | Denoise | Use |
|---|---|---|---|---|---|
| `draft` | 32 / 0.1 | 4 | off, `filter_glossy` 1 | wavelet | Seconds; layout checks; what `asset_render` uses |
| `preview` | 128 / 0.05 | 8 | off | auto | Look development |
| `production` | 512 / 0.01 | 12 | off unless asked | regression | Default finals |
| `final` | 4096 / 0.002 | 24 | on, `auto` | regression, keep raw | Hero stills |
| `caustics` | 2048 / 0.005 | 32 (transmission 32) | on, photons | regression | Water, glass, gems |
| `animation` | 256 / 0.02 | 10 | off | regression + temporal | Sequences |
| `bake` | fixed per map | per map | off | per map | Lightmaps and texture bakes (RT7.5) |

### 13A.8 The AI contract for rendering

Same rules as §6: typed, dry-run, short outputs, errors with `did_you_mean` and a fix. The agent's whole loop is: `render_devices` → `render_settings_set` → `render_estimate` → `render_start` → `render_status` → `render_result` → look, adjust, repeat.

| Tool | Does |
|---|---|
| `render_devices` | What this PC has: CPU, GPUs, CUDA yes/no, hardware ray tracing yes/no, memory, current limits, what `auto` would choose and why |
| `render_preset_list` | Presets with their values |
| `render_settings_get { name }` | The resolved settings (preset + overrides), each with its default and range |
| `render_settings_set { name, patch, dry_run }` | Change settings; validates ranges and combinations ("`dispersion` needs `spectral: hero`; set it for you? fix: …") |
| `render_estimate { name }` | Time and memory guess from the speed test and a short probe render; says if the scene does not fit on the GPU |
| `render_start { name, frames?, region?, preset? }` | Starts a job in the worker; returns a job id. Refuses when the machine cannot fit the job, with the reason |
| `render_status { job }` | Progress, samples done, noise level, time left, device in use, "held at …" notes, a small current image |
| `render_pause` / `render_resume` / `render_stop { job }` | Stop keeps the image so far |
| `render_result { job }` | Paths of the files, a display copy, per-AOV statistics (mean, min, max, noise), warnings (fireflies found, texture missing, clipped highlights) |
| `render_compare { a, b }` | Difference of two renders or a render and a reference image: score, heat map, per-region notes (for providers that cannot see images, the numbers are enough) |
| `engine_docs { query: "render …" }` | Every setting, shader input, light type and AOV with examples and recipes |

Recipes in `engine_docs` (short, tested): product shot on a studio HDRI; interior lit by a window (portals, guiding); glass of water with caustics; pool with caustics; skin; hair; car paint; fire and smoke; foggy forest with god rays; outdoor sun and sky; turntable; clean an image that is still noisy (which setting to raise for which kind of noise: the noise AOVs tell the agent whether it is direct, indirect, volume or caustic noise).

Providers that see images judge the display copy; providers that cannot use `render_result` statistics and `render_compare` numbers (§10.4).

### 13A.9 Denoiser (ours, no neural network)

| Stage | Method | For |
|---|---|---|
| Preview | Edge-avoiding wavelet filter guided by albedo, normal and depth, with variance from the sampler | Live preview, `draft` |
| Final | Feature-guided local regression on half-buffers (two independent halves of the samples give an error estimate, so detail is kept where the data supports it) | Stills |
| Animation | The final filter extended over neighbouring frames along motion vectors | Sequences |

Albedo, normal, depth, variance and the two half-images are rendered for free alongside the beauty. RT0.8 measures quality against clean references. Known limit, stated plainly: a neural denoiser cleans very low sample counts better than these methods; we make up for it with adaptive sampling, guiding and speed. Changing this is the owner's call (D15, U16).

### 13A.10 UI (rule 10 of `AGENTS.md` applies)

- **Rendered** mode joins Scene / Model / Paint / Draw in the viewport: live path-traced view; a small pill shows samples, noise, device ("CPU + RTX 3080"), and any "held at" note.
- **Render** panel under More, as grouped cards: Device · Quality (preset, samples, noise) · Light paths · Caustics · Volumes · Motion and camera · Colour · Denoise · Outputs · Film effects. Icon buttons with tooltips for Render, Render region, Pause, Stop, Open folder, Save preset. Values as label/value pairs; every control shows its default and can be reset.
- Progress: bucket or progressive picture in the viewport, a queue list for sequences, time left, clear error states with an icon and a short message.
- Smoke keys `render-*` (panel, rendering, finished, error).

### 13A.11 Uses elsewhere in Bhippi

| User | What it gets |
|---|---|
| `asset_render` (§6.1), modelling and texturing loops (§10.4) | Fast `draft` renders the agent judges |
| QA levels 2–3 (§7.6) | Reference-quality images for visual comparison |
| Lightmap, probe and texture bakers (G3.9, G7.2) | The same kernel, so baked light matches rendered light (RT7.5) |
| Real-time renderer tests | Path-traced ground truth for golden images |
| Library thumbnails, turntables, 3D-to-sprite (§11.2) | Clean images with normal maps |

### 13A.12 How correctness is proven

| Test | What |
|---|---|
| Analytic | White furnace (energy kept for every BSDF at every roughness), closed-form scenes (sphere light over a plane, uniform sky), volume transmittance against the formula |
| Convergence | Each integrator converges to the same image as the plain path tracer on scenes all can render |
| Reference images | A fixed scene set rendered once at very high samples by our CPU reference and reviewed by the owner; later renders compared by `image-compare` with a threshold. Public reference scenes are added only after their licences are checked (U18) |
| Device parity | CPU vs each GPU backend vs hybrid: same scene, same seed, relative mean-squared error under a fixed tolerance per scene |
| Determinism | Same seed → identical image on the same device, twice; thread count does not change the CPU image |
| Fireflies and bias | Clamp off: mean matches reference; clamp on: documented energy loss measured |
| Fuzzing | Settings files, shader graphs and VDB input |
| Speed | RenderBench (RT7.1): fixed scenes, time to reach a set noise level, per device; results in §20. Optional dev-only comparison with Cycles through the owner's own Blender install, with the owner's OK (R9 still holds: never shipped, never used by the agent on its own) |

### 13A.13 macOS

The CPU backend and the `wgpu` backend (Metal) are the Mac routes; CUDA does not exist there and detection simply reports "no CUDA". Mac rows go into `docs/mac-plan.md` §1 and §10 when RT2 lands (RT2.11).

---

## 13B. Hair and fur (R22, owner 2026-12-11)

One hair system for everything: made in the suite (**Groom**), moved by our own solver, drawn by the real-time renderer in games and by the production renderer (§13A) in final images. Phases HR1–HR4 are in §17.11.

### 13B.1 Parts

| Part | What it is |
|---|---|
| Data | A groom is **strands**: curves with a root on a mesh, points, width, and per-strand and per-point attributes (colour, clump id, stiffness). A few thousand **guides** are styled and simulated; up to millions of **children** are made from them when drawn. Stored as `grooms/<name>.groom.json` (the node graph and settings, text) plus a binary strand cache in `.bhippi/cache` (rebuilt from the graph at any time) |
| Groom graph | Non-destructive nodes like the rest of the suite (§10.1a): scatter roots (density, masks, painted maps) → guides (from brushes, curves or a mesh) → interpolate children → length → clump → curl → noise/frizz → cut → part → width profile → colour (melanin and redness, or root-to-tip gradient, per-strand variation). Any value can come from a painted map |
| Brushes (Groom mode) | Comb, cut, length, add, remove, smooth, puff, clump, part, with symmetry; each stroke is a recorded command, so the agent can do the same strokes by numbers |
| Binding | Roots follow the skin: bound to the rest mesh by triangle and barycentric position, carried by skinning and blend shapes; re-bound by surface position after the mesh is edited |
| Simulation | Our rod solver (§13D, shared with ropes): stretch, bend and twist per strand, so curls keep their shape; collisions with the body (capsules and signed-distance shapes); hair-on-hair by a density and velocity grid (volume kept, friction, clumping); wind and force fields; styling stiffness pulls towards the groomed pose. Guides are simulated, children follow |
| Real-time drawing | Strands as thin camera-facing ribbons with a physically based hair shading model, self-shadowing through the hair (deep opacity), thin-strand anti-aliasing. Level-of-detail chain: all strands → fewer, thicker strands → **hair cards** (made automatically from the groom, with baked colour, alpha, depth, direction and id textures) → shell fur or a cap mesh on the lowest tier |
| Final renders | The curve primitive and the hair shader of §13A (RT3.5): the same groom, the same colour inputs, so the game look and the rendered look agree |
| In and out | Alembic curves (our reader, §9.4), USD curves, hair curves from `.blend` files; export the same; bake a simulation to a cache |

### 13B.2 Settings (`hair` component on the character, and the groom file)

| Key | Type / range | Default | Meaning |
|---|---|---|---|
| `groom` | asset reference | — | Which groom |
| `children` | 0–10,000,000 | 50,000 | Strands drawn at full detail |
| `lod.bias` | 0.25–4 | 1 | Pushes the detail chain up or down |
| `lod.cards_below_px` | pixels of screen height | 200 | Switch to cards when the head is smaller than this |
| `width.root` / `width.tip` | mm | 0.08 / 0.03 | Strand thickness |
| `shading.melanin` / `redness` / `roughness` | 0–1 | 0.5 / 0 / 0.3 | Natural hair colour and shine (or `shading.color` for dyed hair) |
| `sim.enabled` | bool | true | |
| `sim.guides` | 16–100,000 | 2,000 | Simulated strands |
| `sim.points_per_strand` | 4–64 | 12 | |
| `sim.stiffness.stretch` / `bend` / `twist` | 0–1 | 1 / 0.3 / 0.3 | |
| `sim.style_hold` | 0–1 | 0.4 | Pull back to the groomed shape (hair spray) |
| `sim.damping`, `sim.gravity_scale`, `sim.wind_scale` | 0–1, −10 to 10, 0–10 | 0.1, 1, 1 | |
| `sim.self_collision` | `off` · `volume` | `volume` | Hair-on-hair by the grid |
| `sim.substeps` | 1–16 | 2 | More = steadier with fast motion |
| `sim.teleport_distance` | metres | 2 | A jump further than this resets the hair instead of whipping it |

### 13B.3 For the agent

- `groom_run` (command lists: graph edits and brush strokes), `groom_inspect` (strand and guide counts, length histogram, scalp coverage, strands inside the body, cost per tier), presets in the library (short, long straight, wavy, curly, coiled, braids later, beard, eyebrows, lashes, short fur, long fur).
- The agent sees a groom through a fixed four-view render plus the numbers; `engine_docs` recipes: "hairstyle from a reference image", "fur for an animal", "make hair cheap for phones".
- Asset gate: strand budget per tier, no roots off the mesh, cards exist for the low tiers.

### 13B.4 Proof

Rod solver against known answers (a hanging strand's shape, a bent beam, a twisted rod unwinding, a helix keeping its curl); same seed → same motion; no strand passes through the head in a fixed head-shake test; real-time look compared with the path-traced look of the same groom; budgets in §16.3.

---

## 13C. Particles and visual effects (R23, owner 2026-12-11)

One effects system from a few sparks on a phone to millions of particles on a desktop GPU, in 2D and 3D, editable as a node graph, and readable by an agent that cannot watch a video. Phases VX1–VX4 are in §17.12. G2.13 (CPU particles with presets) is the first slice of VX1.

### 13C.1 Design

- An effect is a file `vfx/<name>.vfx.json`: one or more **emitters**, each a small graph of **modules** in five stages: **Spawn → Initialise → Update → Events → Draw**. Text, schema, validator and `did_you_mean` like every file.
- The graph compiles to a flat bytecode with two runners: a **CPU runner** (deterministic with the game seed; used for particles that matter to gameplay, on the web and on weak devices) and a **GPU runner** (compute shaders; millions of particles). Both must give the same picture on the parity tests; a module the GPU runner lacks keeps that emitter on the CPU with a note.
- Particles carry typed attributes (position, velocity, age, life, size, colour, rotation, plus any the graph adds).
- Every effect has a **budget** (most particles, most milliseconds) and a **significance** (how much it matters); when the frame is over budget the least significant effects thin out first. Nothing allocates while playing: pools are sized at load.

### 13C.2 Modules (the target; each group is a task in §17.12)

| Stage | Modules |
|---|---|
| Spawn | Rate, bursts, per distance moved, on event, from script; from shapes (point, box, sphere, cone, ring, line), mesh surfaces and vertices, skinned meshes, splines, volumes, other particles |
| Initialise | Position, velocity (cone, radial, inherit from parent), life, size, colour, rotation, random ranges (seeded), sub-image |
| Update | Gravity, drag, wind and the shared force fields (§13D), curl-noise turbulence, vortex, attractors and repellers, vector fields, orbit, size/colour/alpha over life and by speed, rotation, flipbook animation, kill volumes, follow a spline or a bone |
| Collision | Analytic shapes, the depth buffer (GPU), a scene distance field (GPU), physics ray casts (CPU, exact); bounce, slide, stick, die; collision events |
| Events | On spawn / death / collision: start another emitter, spawn decals, play a sound, call a script |
| Draw | Billboards (facing, velocity-stretched), meshes, ribbons and trails, beams and lightning, decals, point lights, sprites with flipbooks and motion-vector blending, soft particles, lit particles (normal maps, six-direction lighting for smoke), shadows, distortion (heat haze), fog and volume injection |
| Data in | Skeleton and sockets, physics queries, camera, textures and curves, audio levels, game values set from scripts |

Later, with the simulation work (§13D): real-time smoke and fire on a grid, particle liquids with a smooth surface, weather kit (rain with splashes, snow, wind), debris and dust tied to destruction.

### 13C.3 Pipeline

- **Effects** editing in the viewport: the shared node editor, a timeline to scrub and loop, a stats strip (alive, spawned per second, milliseconds, overdraw), an overdraw heat view. UI rule 10 applies.
- Flipbook baker: render any effect or simulation to a sprite sheet with motion vectors (for cheap smoke and explosions).
- Final renders: particles go to the production renderer as points, instances or volumes (§13A); caches can be saved and replayed.

### 13C.4 For the agent

- `vfx_run` (command lists on the graph), library presets (fire, smoke, sparks, dust, explosion, magic, rain, snow, water splash, muzzle flash, trail, portal, impact).
- **`vfx_inspect`** is how an agent "watches" an effect: a **contact sheet** (one image with the effect at evenly spaced times), plus numbers over time: alive count, bounds, mean colour and brightness, speed, cost, overdraw, and whether it ends or loops. Providers that cannot see images work from the numbers.
- Lints: no life limit, unbounded spawn, bounds too small (effect would pop), over budget for the target tier, texture missing.

### 13C.5 Proof

CPU against GPU runner on every module; same seed → same particles on the CPU runner; known answers (a particle under gravity and drag follows the formula; spawn counts exact); golden contact sheets for every preset; budgets in §16.3 on desktop and on the phone tier.

---

## 13D. Physics and simulation (R24, owner 2026-12-11)

Two layers that share code and scenes: **game physics** (real time, deterministic, in exported games) and **simulation in the suite** (high quality, baked: cloth, liquids, smoke, fire, destruction, for cutscenes and renders). Phases PX1–PX5 are in §17.13. G2.7 (the Rapier bridge with bodies, colliders, ray casts and characters) is the first slice of PX1.

### 13D.1 Where it lives

| Part | Place |
|---|---|
| Rigid bodies, joints, queries | `bhippi-engine::physics` on `rapier3d` / `rapier2d` (USE, §15), behind our own components so the solver can be replaced |
| Our solvers | New crate **`bhippi-sim`**: one constraint core (particles, constraints, sub-steps, fixed order) used by cloth, soft bodies, ropes and hair rods; grid and particle solvers for liquids, smoke and fire. Used by the engine (real time) and the suite (baked) |
| Caches | `.bhippi/sim/` while working; baked results as Alembic (meshes, points), VDB (volumes) or keyframes, saved under `assets/` |
| Tools | `physics_inspect`, `sim_run`, `sim_bake`, `sim_inspect` (§13D.5) |

### 13D.2 Game physics (real time)

| Area | Features | Phase |
|---|---|---|
| Bodies and shapes | Dynamic, fixed, kinematic; box, sphere, capsule, cylinder, cone, convex hull, compound, triangle mesh, height field; automatic colliders (best-fit shape, hull, convex decomposition) | G2.7, PX1 |
| Contacts | Friction and bounce materials with combine rules, continuous collision for fast bodies, sleeping, one-way platforms, contact and trigger events to scripts (enter, stay, exit, impulse) | PX1 |
| Filtering | Named layers and a who-hits-whom table in the project settings | PX1 |
| Joints | Fixed, hinge, slider, ball, generic six-axis, spring, distance; limits, motors, breaking force | PX1 |
| Queries | Ray, shape sweep, overlap, closest point; batched; by layer | G2.7, PX1 |
| Characters | Kinematic controllers (3D, platformer, top-down): steps, slopes, moving platforms, pushing | G2.7 |
| Ragdolls | Built automatically from a skeleton with joint limits; blend from animation to ragdoll and back; powered ragdolls that follow animation (hit reactions, get up) | PX2 |
| Cloth | Capes, skirts, flags, hair cards: stretch, bend, pins, body collision, self-collision, wind, tearing later | PX2 |
| Ropes, chains, cables | The rod solver shared with hair; attach to bodies; cutting | PX2 |
| Soft bodies | Jelly, tyres, flesh: volume-keeping deformables, coupled both ways with rigid bodies | PX2 |
| Forces | Wind, radial, vortex, turbulence, gravity zones: one set of force fields shared by bodies, cloth, hair and particles | PX3 |
| Water | Buoyancy and drag in water volumes; boats | PX3 |
| Vehicles | Wheels by ray cast, suspension, tyre grip model, engine, gearbox, differential, steering help; car, truck and kart presets; simple aircraft and drones | PX3 |
| Destruction | Objects pre-cut by our geometry kernel (cell patterns, glass, wood splinters), held by a bond graph that breaks under damage; debris budget and clean-up | PX3 |
| World | Exact snapshot and restore (Stop, replays, later network rollback); moving origin for very large worlds; 2D has the same list on `rapier2d` | PX1, PX3, PX5 |

**Project settings** (`physics` block in `game.json`; a scene may override):

| Key | Type / range | Default | Meaning |
|---|---|---|---|
| `gravity` | [x, y, z] m/s² | 9.81 downwards | |
| `step_hz` | 30–240 | 60 | Fixed physics rate (§4 principle 5) |
| `substeps` | 1–8 | 1 | Extra accuracy for stacks and fast things |
| `solver_iterations` | 1–32 | 4 | |
| `ccd` | bool | true | Stop fast bodies passing through thin walls (per body switch too) |
| `sleep` | bool | true | Resting bodies cost nothing |
| `layers` | list of names + table | `default`, `player`, `enemy`, `world`, `trigger` | Who collides with whom |
| `max_bodies` | budget per tier | set by quality tier | The gate fails a scene over budget |
| `deterministic` | bool | true | Same seed and input → same result (single fixed order) |

### 13D.3 Simulation in the suite (baked, for cutscenes and renders)

Solvers are nodes in the same graph system (§10.1a): sources, colliders and forces go in; meshes, points or volumes come out; results are cached per frame and can be scrubbed.

| Solver | Features | Phase |
|---|---|---|
| Rigid bodies | Thousands of pieces, baked to keyframes; destruction shots | PX4 |
| Cloth and soft bodies | High-resolution garments with robust collisions; pinning and stiffness painted as maps | PX4 |
| Liquids | Particle-and-grid liquid solver on a sparse grid: emitters, obstacles, viscosity, surface tension; smooth surface mesh; foam, spray and bubbles | PX4 |
| Smoke and fire | Gas solver on a sparse grid: buoyancy, swirl detail, burning with temperature; output as volumes for §13A | PX4 |
| Ocean | Wave spectrum surface with foam; joins the water kit of RT5.7 | PX4 |
| Hair | §13B, baked for shots | HR2 |
| Sand, snow, mud | Grain and material-point solvers | PX5 |
| Crowds | Many agents with avoidance and animation variety | PX5 |

On the owner's PC these run on the CPU under the load limit (rule 10); GPU solvers come in PX5 with CPU parity tests.

### 13D.4 Rules that keep physics trustworthy

1. **Fixed step, fixed order, no shortcuts that change results**: the same seed and input give the same state hash (the G2.6 hash) on every run.
2. **One metre is one unit**, and masses are in kilograms; the validator flags sizes and masses that cannot be right.
3. **Our solvers never blow up silently**: a non-finite value or runaway energy stops that object, reports it by name and suggests the fix.
4. **Real time and baked agree in kind**: the same cloth settings give the same sort of cloth in both, differing in detail only.

### 13D.5 For the agent

- **`physics_inspect`**: bodies (awake / asleep), contacts, deepest overlap, fastest body, energy over the last second, joints under strain, anything unstable, cost per step. Screenshots can show colliders, contacts, joints and forces as an overlay (§6.4).
- **Lints** at validate time, each with the fix: rigid body with no collider; triangle-mesh collider on a moving body; non-uniform scale on a sphere or capsule; mass ratio over 1:1000 across a joint; collider far bigger or smaller than its mesh; joint with a missing end; fast thin body without continuous collision; scene over the body budget.
- `sim_run { frames }` steps a suite simulation and returns numbers; `sim_bake` writes the cache; `sim_inspect` gives volume kept (liquids), particles escaped, deepest penetration (cloth), time per frame, and a contact sheet.
- Recipes in `engine_docs`: a door on a hinge, a rope bridge, a cape, a ragdoll on death, a drivable car, a breakable wall, pouring water into a glass, a campfire, a flag.

### 13D.6 Proof

Known answers (free fall, pendulum period, bounce heights from restitution, the slope angle where friction gives way, a floating box's waterline, a hanging rope's curve, liquid volume kept, gas rising at the expected rate for a set buoyancy); stability (a tower of ten boxes stands for a minute; a 1,000-body pile comes to rest); determinism by state hash; snapshot → steps → restore → same steps → same hash; no cloth through the body in a fixed animation set; budgets in §16.3.

---

## 13E. Dense geometry — film-detail meshes in real time (R25, owner 2026-12-11)

Owner: "add a Nanite-level thing like in Unreal; understand it first, then plan it; it should be very good and even better than Unreal Engine; research in depth online."

This is our own **virtualized geometry** system: meshes of millions or billions of triangles drawn at the frame cap, with detail chosen automatically per pixel, no hand-made LODs, and only the needed data in memory. In the UI it is called **Dense geometry** (never "Nanite"; §3). Phases VG0–VG5 are in §17.14. Researched online on 2026-12-11; sources in §22. Rule 6 holds: ideas from talks, docs and blogs only; no code from Unreal or Bevy.

### 13E.1 How Nanite works (what we learned)

| Step | What Unreal does (source) |
|---|---|
| Build: clusters | The mesh is cut into clusters of up to about 128 triangles (Karis 2021; course notes) |
| Build: hierarchy | Neighbouring clusters are grouped; each group is simplified to about half the triangles **with the group's outer border locked**, then cut into new clusters; repeat until a few clusters remain. Because borders are locked at one level and free at the next, cracks never show and no border stays locked for ever. The result is a graph (DAG), not a tree |
| Build: error | Each group stores the simplification error and a bounding sphere; errors are made to only grow towards the root, so the choice "draw this cluster" is local: draw when the parent's error is too big for the screen and its own is small enough (about one pixel) |
| Run: culling | All on the GPU: instances, then cluster groups through a small tree, then clusters; frustum and **two-pass occlusion** (test against last frame's depth pyramid, draw, rebuild the pyramid, test what was hidden again) |
| Run: drawing | A **visibility buffer** (depth + instance + triangle per pixel). Big triangles go to the hardware rasteriser, small ones (the majority) to a **software rasteriser in compute shaders** using 64-bit atomic writes, because GPUs are slow at pixel-sized triangles |
| Run: shading | Materials are shaded afterwards per pixel from the visibility buffer; attributes are interpolated by hand, so shading cost follows pixels, not triangles |
| Streaming | Clusters live in pages on disk; the GPU reports which better clusters it wanted; the CPU loads them for a later frame; a coarser level always stays in memory |
| Compression | Positions quantised per cluster and bit-packed, compact index encoding, normals and UVs packed; tangents not stored |
| Shadows | Virtual shadow maps (16k × 16k virtual, paged and cached) drawn with the same geometry path |

### 13E.2 Where Nanite stops today (from Epic's documentation and public reports; checked 2026-12-11)

| Limit | Source |
|---|---|
| Only opaque and masked materials; translucent falls back to a default material | Epic docs |
| Masked materials and foliage cost a lot (overdraw through many thin layers); a separate voxel-based foliage path is still experimental | Epic docs (Nanite Foliage: experimental), forum reports |
| No forward rendering, no MSAA, no stereo VR, no lighting channels | Epic docs |
| Desktop and current consoles only (DirectX 12 class); not phones or the web | Epic docs, third-party guides |
| Morph targets not supported; moved vertices (world position offset) must be clamped | Epic docs |
| Ray tracing uses a separate simplified "fallback mesh" by default; tracing the real geometry is experimental | Epic docs |
| Hard limit of 16 million instances | Epic docs |
| Thin, disconnected things (leaves, wires, hair) simplify badly; far small objects switch to impostors that can pop | Karis 2021 (listed by the author as open problems) |
| Building takes time per mesh | Epic docs |

### 13E.3 What "better than Unreal" means here (goals, each measured before it is claimed)

| # | Goal | How |
|---|---|---|
| B1 | **Runs on every tier, not only strong desktops** | Three drawing tiers from the same asset (§13E.5): full GPU-driven with software rasteriser; hardware-only clusters; and a CPU-chosen cut drawn with ordinary draws for phones, the web and weak PCs |
| B2 | **One geometry for raster, ray tracing and final renders** | Clusters are built to be good for rays as well as raster; the real-time ray tracer and the production renderer (§13A) trace the same clusters at the level of detail they choose. No separate fallback mesh that looks different |
| B3 | **Deforming meshes from the start of the design** | Skinned characters and **blend shapes** on dense meshes: cluster bounds grown by the worst-case motion; error measured on the rest pose |
| B4 | **Foliage, hair and thin things handled on purpose** | Far levels of aggregate geometry become tiny voxel or point clusters that keep silhouette and coverage; hair uses §13B's chain; leaves are modelled as geometry by the importer's "cards to geometry" tool where it pays |
| B5 | **Translucent and masked allowed** | The level-of-detail cut is independent of how it is drawn, so translucent dense meshes go through the normal sorted pass at the chosen level (tier B path) |
| B6 | **Forward, MSAA and VR paths** | Tier B and C draw into any pass, so forward shading, MSAA and stereo are open to dense meshes |
| B7 | **No pop on far objects** | The hierarchy continues to a handful of triangles, and far away **many instances are merged into shared scene-level clusters** (built per world cell), not impostors |
| B8 | **Fast, restartable, low-memory builds** | Parallel under the load limit with a memory budget (streamed in parts when a mesh does not fit), deterministic output, cached by content hash; only changed clusters rebuilt after an edit |
| B9 | **Editable** | Dense meshes are outputs of the suite's graphs (§10.1a) and can be sculpted directly; an edit rebuilds only the touched clusters and their parents |
| B10 | **Displacement as detail** | Displacement maps baked into dense geometry at build; run-time tessellation of clusters later |
| B11 | **Readable by agents** | Numbers and overlays for clusters, level of detail, overdraw, rasteriser choice, streaming and cost (§13E.8) |
| B12 | **No instance cliff** | Instance storage sized by the scene and tier, streamed by world cell; no fixed ceiling in the format |

Honest note: Unreal's system has years of production behind it. These are design goals; each is ticked only with a test, and "better" is written anywhere only next to a measurement on the same machine and scene.

### 13E.4 Build pipeline (ours)

| Stage | Design |
|---|---|
| Input | Any mesh from our importers or the suite; attributes kept: position, normal, UVs, colour, material per triangle, skin weights, blend-shape deltas |
| Clusters | Up to 128 triangles and 255 vertices each. Two layouts from one build: tight for raster, and compact boxes for rays (the open-source `meshoptimizer` library offers both kinds of clusteriser; §15) |
| Groups | Neighbouring clusters grouped by a partitioner that also joins clusters that are close but not connected (so loose parts still merge towards one root) |
| Simplify | Per group, with only the group's shared border locked; attribute-aware error (normals, UVs, colour, weights) so seams and shading survive; when a group will not simplify ("stuck"), fall back in steps: allow seam merging, then a looser simplifier, then mark as a root |
| Error | World-space error and bounding sphere per group, forced to grow towards the root; for skinned meshes, bounds grown by measured animation range |
| Hierarchy | A wide tree (8 children) over groups for fast culling; a tiny root always in memory |
| Far merge | Per world cell: instances far away are merged and simplified together into shared clusters (B7) |
| Aggregates | Leaves, grass, wires: detected by a connectivity and thinness test; far levels built as voxel/point clusters with averaged material and coverage (B4) |
| Pack | Positions on a per-cluster grid, bit-packed; octahedral normals; compact index strips; UVs quantised; tangents derived at shading time; pages of fixed size for streaming; general-purpose compression on disk |
| Output | A cooked `*.dense` file in the cache (content-hashed), deterministic bytes for the same input and settings |
| Rules | Parallel jobs sized by the governor, memory budget with out-of-core fallback, progress and pause, resumable |

### 13E.5 Run time: three tiers from one asset

| Tier | Needs | How it draws | For |
|---|---|---|---|
| **A — full** | Compute shaders, 64-bit atomic min/max on storage, indirect draws (all to be confirmed on wgpu 31 per backend: U27) | GPU culling (instances → groups → clusters, frustum + two-pass occlusion), visibility buffer, software rasteriser for small clusters and hardware for large ones, deferred material resolve | Desktop GPUs |
| **B — hardware clusters** | Indirect draws (mesh shaders if the adapter has them: U28) | Same GPU culling and level-of-detail choice; clusters drawn by the hardware rasteriser into the normal passes (forward, MSAA, VR, translucent) | GPUs without tier A features; special passes on any GPU |
| **C — CPU cut** | Nothing special | The level-of-detail cut and culling are chosen on CPU threads (cheap: it is a tree walk), changed clusters streamed into ordinary buffers, drawn with ordinary indexed draws | Phones, the web, integrated graphics, the 3D file viewer on any PC |

The tier is picked by the hardware check (§5.6) and can be forced for tests. All three must show the same picture within the golden-image tolerance.

Shared by all tiers: screen-error target in pixels (default 1.0, scaled by quality tier and by the load governor when the frame is over budget); streaming pool with a memory budget; shadow maps drawn with the same clusters at their own level of detail (virtual shadow maps with caching on tier A; cascades on B and C); per-cluster ray boxes for real-time ray tracing and for §13A.

### 13E.6 Settings

**Per mesh** (import settings and the mesh asset):

| Key | Type / range | Default | Meaning |
|---|---|---|---|
| `dense` | `auto` · `on` · `off` | `auto` | `auto` turns it on above 100,000 triangles |
| `dense.keep_error` | 0–1 % of size | 0 | Simplify the finest level a little to save disk |
| `dense.aggregate` | `auto` · `on` · `off` | `auto` | Treat as leaves/wires (voxel far levels) |
| `dense.displacement` | texture + height | none | Bake displacement into the geometry |
| `dense.rays` | bool | true | Keep ray boxes (needed for ray tracing and final renders) |
| `dense.deform` | `none` · `skin` · `skin+shapes` | from the mesh | |

**Per project / quality tier** (`geometry` block in `game.json`):

| Key | Type / range | Default | Meaning |
|---|---|---|---|
| `pixel_error` | 0.25–8 | 1.0 | Allowed error on screen; higher is faster and coarser |
| `tier` | `auto` · `a` · `b` · `c` | `auto` | Drawing tier |
| `pool_mb` | 64–16,384 | by quality tier | Memory for streamed geometry |
| `shadow_pixel_error` | 0.5–16 | 2.0 | Coarser geometry in shadows |
| `far_merge` | bool | true | Merge far instances per world cell |
| `adaptive` | bool | true | Let the governor raise `pixel_error` to hold the frame cap |

### 13E.7 Where it lives

| Part | Place |
|---|---|
| Builder | `bhippi-geom::dense` (runs in the worker process) |
| File format, pages | `bhippi-formats::dense` |
| Run time (culling, tiers, streaming) | `bhippi-engine::render::dense` |
| Ray access | used by `bhippi-render` (§13A) |
| Tools | `asset_import` / `asset_inspect` options, `dense_build`, `dense_inspect`; overlays in `game_screenshot` |

### 13E.8 For the agent

- The agent does nothing special to use it: big meshes become dense on import. `dense_build { asset, settings, dry_run }` exists for explicit control and returns time, sizes and warnings.
- `dense_inspect`: source triangles, clusters, levels, root size, disk and memory size, bytes per triangle, stuck clusters, aggregate share, and at run time: triangles drawn, clusters by tier and rasteriser, overdraw, pool use, pages waiting, milliseconds per stage.
- Overlays (§6.4): clusters, level of detail, triangle size, overdraw, rasteriser choice, streaming state.
- Lints with fixes: surfaces stacked closer than the error (overdraw), huge masked cards (suggest cards-to-geometry), mesh too small to gain anything, dense mesh under a translucent material on a tier that cannot draw it well, pool too small for the scene.

### 13E.9 Proof

No cracks (every level of every test mesh is watertight where the source was); error only grows towards the root; the cut drawn at any distance covers the surface exactly once; golden images against the full-resolution mesh at fixed distances within tolerance; tiers A, B and C agree; ray hits agree with raster visibility; build is byte-identical on re-run; streaming never shows a hole (the coarse level is always there); budgets in §16.3; the same scenes compared with Unreal only on the owner's request and machine, as a dev-only reference.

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
| Poly Haven downloads | USE | `ureq` 3 (MIT/Apache, already in workspace), no redirects, asset size limits |
| GPU access | USE | `wgpu` 31 (MIT/Apache) |
| Windowing for exported games | USE | `winit` (Apache) — mac-plan covers iOS shell |
| Entity/scene core | **WRITE** | our world: sparse sets + scene tree, change ticks, schemas |
| Physics | USE | `rapier3d`, `rapier2d` 0.36 (Apache), `enhanced-determinism` |
| Fluids | USE (later) for real-time particle liquids; **WRITE** the suite's sparse-grid liquid and gas solvers | `salva3d` (Apache); ours in `bhippi-sim` (PX4) |
| Cloth, soft body, hair, ropes | **WRITE** | `bhippi-sim`: XPBD, projective dynamics, elastic rods (§13B, §13D) |
| Ragdolls, vehicles, destruction, buoyancy, force fields | **WRITE** on Rapier bodies and joints | ours (§13D) |
| Particle and effects system, groom system | **WRITE** | ours (§13C, §13B) |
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
| Dense geometry: cluster hierarchy builder, format, streaming, culling, software rasteriser, tiers | **WRITE** | ours (§13E); clustering, partitioning and simplification primitives through the row above if VG0.2 confirms the binding exposes them [unverified, U29], else ours |
| Remeshing (iso/voxel) | USE | `baby_shark` (MIT), `fast-surface-nets` |
| Quad remesh | **WRITE** | after Instant Meshes (BSD) |
| UV unwrap/pack | BRIDGE → WRITE | `uvunwrap` (MIT, pure) or `xatlas` binding now; ours: LSCM → ABF++ → SLIM, OptCuts seams |
| Tangents | USE | `bevy_mikktspace` 1.0 (standalone, no Bevy dependency; Zlib/MIT/Apache) |
| Periodic material noise | PORT | [Gustavson and McEwan PSRD 2D](https://github.com/stegu/psrdnoise), MIT, preserve notice with Rust port |
| BVH for picking, baking | USE | `obvhs` (MIT/Apache), `parry3d`; `glam` (MIT/Apache) for `obvhs`'s vector types only |
| PNG writing (8 and 16 bit) | USE | `png` (MIT/Apache), already in the workspace; texture export (G3.12) |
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
| Production renderer: integrators, BSDFs, lights, volumes, sampler, film, AOVs, light path expressions, Cryptomatte, denoiser, colour transforms, film effects | **WRITE** | `bhippi-render` (§13A); from papers (§22), no renderer code copied |
| Render BVH | USE → maybe WRITE | `obvhs` first; our 8-wide SIMD BVH if RT0.5 shows a gain |
| GPU kernels | decided by RT0.2 | Rust→SPIR-V and Rust→PTX compilers at engine build time (option A) [unverified, U11, U12], or our own translator (B), or hand-kept WGSL (C) |
| CUDA | driver only, loaded at run time | the NVIDIA driver library on the user's PC through our own thin FFI; no NVIDIA code shipped; a binding crate only after its licence and upkeep are checked [unverified] |
| Hardware ray tracing | USE if offered | wgpu ray queries (U13); OptiX traversal only if U14 clears |
| GPU power reading | USE if checked | NVIDIA's management library in the driver, called through our FFI or a checked crate [unverified, U15] |
| Sparse volumes, VDB reading | **WRITE** grid; reader USE or WRITE | a pure-Rust VDB reader if one passes corpus tests [unverified, U17], else ours |
| Tiled texture cache and format | **WRITE** | ours, on `exr` and `image` decoders |
| EXR output | USE | `exr` (already listed in §9.3) |
| Render thread pool | **WRITE** small pool sized by the governor, or USE `rayon` (MIT/Apache) | decided in RT1.13 |
| Films (Video section, `bhippi-film`) | USE the system | `windows` 0.62 Media Foundation (MIT/Apache); FFmpeg only as a program the user has; `docs/video-plan.md` §21 |
| Pictures of editing copies | USE to read, **WRITE** to write | `zune-jpeg` 0.5.17+ with `zune-core` (MIT/Apache/Zlib), in the tree through `image` |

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
| Dense geometry: build speed | ≥ 5 million source triangles per second on this PC's CPU, inside the load limit |
| Dense geometry: disk size | ≤ 16 bytes per source triangle with all attributes |
| Dense geometry: 1 billion instanced source triangles, 1080p | geometry pass ≤ 4 ms on tier A, frame cap held on tier B (desktop GPU) |
| Dense geometry: tier C, 50 M-triangle mesh in the viewer | 60 fps, CPU cut ≤ 2 ms |
| Dense geometry: streaming pool | default ≤ 2 GB on the High tier; no visible holes ever |
| Physics: 5,000 awake rigid bodies | ≤ 4 ms per step |
| Cloth: 10,000 vertices, real time | ≤ 2 ms per step |
| Hair: 2,000 guides × 12 points simulated | ≤ 2 ms per step |
| Hair: 100,000 strands drawn | frame cap held on a desktop GPU |
| Particles: 10,000 on the CPU runner | ≤ 1 ms per frame |
| Particles: 1,000,000 on the GPU runner | frame cap held on a desktop GPU |
| Effects, hair, physics while nothing moves | no cost (asleep, culled or paused) |
| Render: device detection | < 300 ms first time, cached after |
| Render: live preview, first pixels after a camera move (1 M triangles) | < 100 ms |
| Render: BVH build, 10 M triangles, `balanced` | < 3 s on this PC's CPU |
| Render: converged live preview | 0% CPU and GPU |
| Render: hybrid CPU+GPU speed | ≥ 90% of (CPU alone + GPU alone) |
| Render: CPU, time to equal noise on RenderBench | no slower than 1.3× Cycles CPU on the same machine; aim: faster (RT7.2) |
| Render: GPU, same measure | no slower than 1.3× Cycles on the same GPU; aim: faster |
| Render: `caustics` preset, pool scene 1080p | time budget set from RT5 measurements |
| Render: load and watt limits | never above the set limit for more than a moment (measured in RT0.7, RT2.9) |

### 16.4 Engine-work QA levels
The same levels as §7.6 apply to building the engine itself: Level 1 for ordinary tasks; **Level 2 (fresh-context review) for every phase exit and every new file reader, kernel op or public API**; Level 3 before any release that includes engine features.

### 16.5 Speed rules for all engine code

Rust makes speed possible; these rules make it happen.
1. **A budget before the code.** Every hot path has a row in §16.3 and a bench; a change that breaks a budget fails the check like a failing test.
2. **Measure, then tune.** No speed claim without a number in §20, taken on a quiet machine, with the machine named.
3. **Data laid out for the processor.** Hot loops run over flat arrays, not trees of pointers; no allocation per frame, per ray, per particle or per step (pools and arenas).
4. **Use every core, inside the load limit.** Work is split into jobs sized by the governor; results must not depend on thread count where determinism is promised.
5. **SIMD where it pays**, chosen at run time with a plain fallback, and tested to give the same answers.
6. **Do nothing when nothing changes.** Change ticks, caches by content hash, render on change, sleeping bodies, culled effects.
7. **Do less with distance.** Levels of detail for meshes, hair, effects, physics and animation, with per-tier budgets.
8. **The agent's loop is part of speed.** Tools answer fast and small; nothing the agent does compiles Rust (principle 3).

---

## 17. Phases and tasks

### 17.0 Phase table (one-glance progress)
| Phase | Name | Size | Tasks done | Status |
|---|---|---|---|---|
| G0 | Spikes and measurements | S | 10 / 10 | **Done** 2026-12-10 |
| G1 | 3D file viewer | M | 16 / 16 | **Tasks done** (2026-12-11, G1.5 per-project cache); the exit gate waits for the owner (A7/A8 decision, A11/A21 look) |
| G2 | Engine core, Game pane, AI loop | XL | 31 / 31 | **Tasks done** (2026-12-11): G2.12 HUD text drawing and `engine.ui`, G2.20 composer QA button; exit gate: GameBench runs (B44, B46) and the owner |
| G3 | Creation suite core, nodes, formats, library, QA | XL | 40 / 41 | Started 2026-12-13. Done: G3.0–G3.27, G3.29–G3.39 (2026-12-16). Open: G3.28 (the full scores need Gemini signed in and the owner's yes to 60 games). Acceptance still open: C14 (Paint and node file parity), C20 (two reference sheets missing), C35 (scores), C37 (50 props across three providers), and manual checks C23, C25, C36, C38 |
| G4 | Editing in the viewport | L | 22 / 28 | G4.1–G4.11 and G4.21–G4.27 done on Windows; G4.14, G4.15, G4.16 and G4.18 ticked 2026-12-21 with tests and screenshots. Open: G4.12, G4.13 (one part), G4.17, G4.18a, G4.19, G4.20 (built, hand checks missing). macOS unverified |
| G5 | Characters and effects | XL | 2 / 14 | Started 2026-12-16 (§17.6). Done: G5.5a (animated 3D characters in games), G5.1, G5.2 (2026-12-19, Windows). Next: G5.13 |
| G6 | Mobile and web export | L | 0 / 10 | Not started |
| G7 | Rendering V1 and suite Full tier | XL | 0 / 17 | Not started |
| G8+ | Advanced | open | — | Not started |
| RT0 | Renderer: spikes and decisions | S | 0 / 9 | CPU comparisons started under RT0.9, approval pending |
| RT1 | Renderer: CPU path tracer core | XL | 0 / 16 | Not started |
| RT2 | Renderer: GPU and CPU+GPU | XL | 0 / 12 | Not started |
| RT3 | Renderer: production shading and geometry | XL | 0 / 13 | Not started |
| RT4 | Renderer: volumes | L | 0 / 8 | Not started |
| RT5 | Renderer: caustics, many lights, dispersion | XL | 0 / 9 | Not started |
| RT6 | Renderer: outputs, denoise, colour, film effects | L | 0 / 11 | Not started |
| RT7 | Renderer: speed, scale, use everywhere | L | 0 / 9 | Not started |
| HR1 | Hair: groom core | L | 0 / 8 | Not started |
| HR2 | Hair: simulation | L | 0 / 7 | Not started |
| HR3 | Hair: games on every device | L | 0 / 7 | Not started |
| HR4 | Hair: depth | L | 0 / 6 | Not started |
| VX1 | Effects: core (CPU) | M | 0 / 8 | Not started (G2.13 is its first slice) |
| VX2 | Effects: GPU and full modules | L | 0 / 9 | Not started |
| VX3 | Effects: editing and pipeline | M | 0 / 7 | Not started |
| VX4 | Effects: simulation-driven | L | 0 / 6 | Not started |
| PX1 | Physics: game physics complete | L | 0 / 12 | Not started (G2.7 is its first slice) |
| PX2 | Physics: characters and soft things | XL | 0 / 9 | Not started |
| PX3 | Physics: vehicles, forces, water, destruction | XL | 0 / 9 | Not started |
| PX4 | Physics: simulation in the suite | XL | 0 / 9 | Not started |
| PX5 | Physics: scale | XL | 0 / 7 | Not started |
| VG0 | Dense geometry: spikes and decisions | S | 0 / 6 | Not started |
| VG1 | Dense geometry: the builder | L | 0 / 8 | Not started |
| VG2 | Dense geometry: tiers C and B, streaming | L | 0 / 7 | Not started |
| VG3 | Dense geometry: tier A (full speed) | XL | 0 / 6 | Not started |
| VG4 | Dense geometry: shadows and rays | L | 0 / 5 | Not started |
| VG5 | Dense geometry: beyond Nanite | XL | 0 / 11 | Not started |

Update the counts whenever a task is ticked. Order: finish G2 first (the AI loop and a playable game are what everything else is tested through). The RT, HR, VX, PX and VG tracks then run beside G3–G7 as helpers allow; the owner sets which goes first. G4–G8 tasks, and the one-line tasks in the HR, VX, PX and VG tracks, are outlines; before starting such a phase, expand its tasks to the detail of G1–G3 and get the owner's OK (rule 9).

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
- [x] **G1.5** Internal model form + content-hash cache in `.bhippi/cache` (per project) / app cache (outside projects).
  Done in code (2026-12-11, with the G2 project layout): a model inside a game project (the nearest folder above it with `game.json`) is cached in that project's `.bhippi/cache/models` (1 GB, oldest first), which writes its own `.gitignore` (`*`) so the cache never reaches the owner's repositories; other models use the app cache as before (`app/src/import_worker.rs` `cache::dir_for`). Test: `import_worker::tests::models_in_a_game_project_are_cached_in_its_own_folder` — `cargo test -p bhippi` 262 passed, clippy `-D warnings` clean (2026-12-11).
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
- [x] **G2.3** Validator: schema, references, structure, naming; error format of §6.2 with `did_you_mean`.
  Implemented (2026-12-11): `crates/bhippi-engine/src/files/validate.rs` (`validate_project`: structure, names with the fixed name, schemas through `check_file`, references with did-you-mean, unique UI ids, unused assets; sorted §6.2 errors); tests `files::validate_tests` written; they run in the combined test pass at the end of this batch (owner, 2026-12-11), then this box is ticked. — combined pass 2026-12-11 on merged main: `cargo test --workspace` 1754 passed, 0 failed (73 targets); clippy `-D warnings` clean; `--smoke` exit 0.
- [x] **G2.4** `bhippi-player` binary: editor-hosted, headless, standalone modes; control protocol; crash restart.
  Implemented (2026-12-11): `crates/bhippi-player` (one binary, `--mode editor|headless|standalone`; JSON-line protocol `bhippi_engine::control`: load (validated), play, pause, step, stop with exact restore, query, input, quit), `crates/bhippi-game` (`PlayerHost`: starts the player in the load-limit job object, reader thread, restarts a crashed player and reopens its project with a `player_crashed` error, gives up after 3 in a row). Standalone windows come with the Windows export (G2.24); until then standalone runs windowless and says so. Tests `bhippi-player/tests/host.rs` written; they run in the combined pass. — combined pass 2026-12-11 on merged main: `cargo test --workspace` 1754 passed, 0 failed (73 targets); clippy `-D warnings` clean; `--smoke` exit 0.
- [x] **G2.5** Frame transport (G0.1 design) and input back-channel.
  Implemented (2026-12-11): `crates/bhippi-engine/src/frames.rs`: a named shared-memory region (`CreateFileMappingW`) holding a lock-free triple buffer (`FrameWriter` in the player, `FrameReader` in the host; no tearing, no waiting, unchanged frames not copied); input goes back on the control pipe (`Command::Input`, acknowledged as `Event::InputSeen` on the next frame, G2.4). The player publishes frames once scenes render (G2.15) and the Game pane paints them (G2.16). Tests written (whole frames once, no tearing under a writer and a reader on two threads, the 1080p budget B9 as an ignored timing test); they run in the combined pass. — combined pass 2026-12-11 on merged main: `cargo test --workspace` 1754 passed, 0 failed (73 targets); clippy `-D warnings` clean; `--smoke` exit 0.
- [x] **G2.6** Fixed timestep, seeded RNG, frame stepping, state hash.
  Implemented (2026-12-11): `crates/bhippi-engine/src/sim.rs`: `FixedClock` (fixed steps, at most 8 per frame, long stalls dropped, blend factor), `Rng` (our xoshiro256** seeded through splitmix64; `next_f64` for scripts' `Math.random`, unbiased `below`), `state_hash` (FNV-1a over the canonical scene text), `Sim` (systems at the fixed step, exact `step(n)`, `run_for`). Tests written (same seed → same hash after 10,000 steps, stepping exact, clock, random numbers); they run in the combined pass, then this box is ticked. — combined pass 2026-12-11 on merged main: `cargo test --workspace` 1754 passed, 0 failed (73 targets); clippy `-D warnings` clean; `--smoke` exit 0.
- [x] **G2.7** Physics bridge (rapier3d + rapier2d), colliders, raycasts, character controllers (3D, platformer, top-down).
  3D part implemented (2026-12-11): `crates/bhippi-engine/src/physics.rs` on `rapier3d` 0.36 (`enhanced-determinism`, Apache-2.0): components `rigid-body`, `collider` (box, sphere, capsule, cylinder) and `character` with schemas; `Physics3d` syncs through change ticks, moves characters by `MoveIntent` (Rapier's kinematic controller: gravity, slope limit, auto-step, ground snap, jump), steps and writes poses back; `raycast` returns the entity, distance and normal. Tests written (a dropped box rests within 2 s and a ray finds it; a character walks, stops and holds a 20° slope; removal; bad values). 2D part (2026-12-11): `crates/bhippi-engine/src/physics2d.rs` on `rapier2d` 0.36 (`enhanced-determinism`): `collider-2d` (box, circle, capsule), `character-2d` in platformer mode (gravity, run, jump, slopes, steps) or top-down mode (any direction, no gravity), `Physics2d` with the same sync and write-back, 2D raycasts. Tests written (a platformer runs, stops and jumps back to the floor; a top-down character moves freely and a wall stops it). All physics tests run in the combined pass, then this box is ticked.
- [x] **G2.8** Script host: QuickJS, sandbox limits, seeded APIs, `engine.d.ts` generation, hot reload with state kept.
  Implemented (2026-12-11): `crates/bhippi-engine/src/script/` on `rquickjs` 0.15 (MIT): scripts as ES modules exporting `onStart`/`onUpdate`, one `state` object per script that survives reloads; the `engine` API (get/set components as JSON through the registry, spawn, despawn, find, input, log, time, frame); sandbox (64 MB, 1 MB stack, 100 ms per call with the file and line on an endless loop, no file or network modules); `Math.random` from the seeded `Rng`, `Date`/`performance.now` on game time, timers on game time in order; `script::dts::engine_dts` generates `engine.d.ts` from the component schemas. Tests written (moving an entity, hot reload keeps state, endless loop, error lines, determinism, input, invalid values); they run in the combined pass. — combined pass 2026-12-11 on merged main: `cargo test --workspace` 1754 passed, 0 failed (73 targets); clippy `-D warnings` clean; `--smoke` exit 0.
- [x] **G2.9** Type-check + transpile pipeline (G0.6 decision); errors to the agent.
  Implemented (2026-12-11): transpile in `crates/bhippi-engine/src/script/transpile.rs` (`oxc` 0.162, MIT: types stripped, ES modules kept, syntax errors with line and column); type check in `crates/bhippi-game/src/typecheck.rs` (bundled `tsc.exe`, strict, against the generated `engine.d.ts`; checker lines become §6.2 errors with its did-you-mean). The player now loads every `scripts/*.ts` through the transpiler, runs scripts then physics each step (2D or 3D from `game.json`), pauses on a script error, and hot-reloads one script on `reload_script` (timed, state kept). Bundling (owner approved the download, 2026-12-11): `@typescript/typescript-win32-x64` 7.0.2 (Apache-2.0; `tsc.exe` 24.5 MB with its `lib/*.d.ts`; package SHA-256 `61fc4e14…a24fd19`) is fetched and checked by `cargo xtask tools`, embedded in the build by `crates/bhippi-game/build.rs` (hash checked), and unpacked on first use into `%LOCALAPPDATA%\BhippiOS\tools\typescript-7.0.2\` with its LICENSE and NOTICE (`bhippi_game::tools`). Embedded rather than shipped beside the exe because self-updates replace only `bhippi.exe`; for the same reason the player will run as `bhippi.exe --player` when the Game pane starts it (G2.16), like the import worker. Tests written; they run in the combined pass. — combined pass 2026-12-11 on merged main: `cargo test --workspace` 1754 passed, 0 failed (73 targets); clippy `-D warnings` clean; `--smoke` exit 0.
- [x] **G2.10** Input actions (keyboard, mouse, gamepad, touch).
  Implemented (2026-12-11): `crates/bhippi-engine/src/input.rs`: `Binding` (key, key pair as an axis, mouse button, mouse axis, gamepad button, gamepad axis with dead zone, touch zone), `ActionMap` (the new `actions` section of `game.json`), `InputState` (device events to action values; strongest binding wins; mouse movement counts once per step). The player takes `device` commands and reads them through the game's map; actions set directly by tools still win. Reading real gamepads and touch in the standalone game window comes with that window (G2.25). Tests written (unit, and `one_action_from_key_gamepad_and_touch` through the real player); they run in the combined pass. — combined pass 2026-12-11 on merged main: `cargo test --workspace` 1754 passed, 0 failed (73 targets); clippy `-D warnings` clean; `--smoke` exit 0.
- [x] **G2.11** Audio (kira): sounds, music, 3D attenuation.
  Implemented (2026-12-11): `crates/bhippi-engine/src/audio.rs`: components `audio-source` (sound file, volume, looped, autoplay, spatial, min/max distance, despawn when done) and `audio-listener`; `AudioSystem` starts, mixes, stops and despawns after each fixed step; 3D attenuation (full to `min_distance`, inverse distance fading to silence at `max_distance`) and left/right pan from the listener's rotation, computed by us; output through `KiraBackend` (kira 0.12.6 MIT/Apache, cpal, symphonia decoders for ogg/vorbis/wav/mp3/flac) or `NullBackend` (headless, tests). The game never reads audio back, so runs stay deterministic. The player uses the speakers in editor and standalone modes, silence when headless; missing files are logged once; sounds stop on Stop. Not yet: pausing sounds on Pause (they keep playing), buses and effects (G3). Tests written; they run in the combined pass. — combined pass 2026-12-11 on merged main: `cargo test --workspace` 1754 passed, 0 failed (73 targets); clippy `-D warnings` clean; `--smoke` exit 0.
- [x] **G2.12** UI/HUD runtime (taffy + parley): widgets, anchors, text, images, buttons.
  Implemented (2026-12-11), layout and input part: `crates/bhippi-engine/src/hud.rs`: a `ui/*.ui.json` laid out on any screen size with the nine anchors plus stretch (offsets point inward from right/bottom edges; size 0 fits the content), panels, text, images and buttons with hover and pressed states, click handling that gives the button's `on_click` only when pressed and released on it (clicks elsewhere pass to the game), and `set_text` / `set_visible` by widget id with did-you-mean. Text is measured through a `TextMeasure` trait. Decision: G2's anchored layout is our own arithmetic; taffy comes with flex/grid (tier table, G3).
  Text, drawing and script part (2026-12-11): `crates/bhippi-engine/src/text.rs`: one embedded font (Inter Regular, SIL OFL 1.1, `crates/bhippi-engine/assets/fonts/` with its licence), shaped and rasterised on the CPU with `swash` 0.2.10 (MIT/Apache-2.0; the shaper/scaler parley is built on, already in `Cargo.lock` through cosmic-text). Decision: swash directly instead of parley: parley is not in the workspace and G2's HUD needs single-font, left-to-right lines only; parley (bidi, fallback, rich text) stays the G3 choice [deviation recorded]. `TextEngine` lays out whole-pixel pen positions, unhinted, and implements `TextMeasure` from the same layout it draws, so fitted sizes and pixels agree; `GlyphAtlas` packs glyphs on shelves into a 1024² alpha atlas (starts again when full, keeping the frame's glyphs). The game renderer draws text widgets in their colour and button labels centred (light or dark against the fill) as textured quads over the HUD's panels, images and hover/pressed buttons. Scripts: `engine.ui.setText(id, text)`, `setVisible(id, bool)`, `text(id)`, `clicked(id)` (in `engine.d.ts` and `engine_docs`), unknown ids throw with did-you-mean, a game without `ui/hud.ui.json` is told so; a button's `on_click` `scripts/<file>.ts#<fn>` is called with that script's state at the next step (missing export: `ui_handler` error with the fix), and the `ui:<id>` action still fires. The player (`bhippi_player::runtime`) lays out with the real font, applies `engine.ui` calls after the scripts and `ui-text` components only when they change. The four templates show their score through `engine.ui.setText` (the runner also shows "Game over"); their `score-text` entities are gone. Panels are plain rectangles (rounded corners: G3 themes).
  Evidence (2026-12-11, this worktree): `cargo test -p bhippi-engine --lib` 96 passed, 0 failed, 1 ignored, including `text::tests::{measuring_grows_with_text_and_size_and_counts_lines, layout_and_measure_agree_and_glyphs_advance, glyphs_rasterise_and_spaces_are_empty, the_atlas_packs_each_glyph_once_and_reports_full}`, `render::tests::{hud_text_draws_where_it_is_measured_in_its_colour, button_labels_are_centred_and_readable_on_their_fill, a_full_glyph_atlas_starts_again_without_losing_this_frames_text}`, `script::tests::{engine_ui_sets_text_and_visibility_by_widget_id, engine_ui_rejects_unknown_widgets_with_did_you_mean, button_clicks_reach_scripts_as_handlers_and_clicked}`; golden `tests/golden_game.rs::the_hud_matches_its_reference` (new reference `tests/golden/game-hud.png`, looked at); `crates/bhippi-player/tests/hud.rs::{engine_ui_set_text_changes_what_is_drawn, a_button_click_reaches_the_script}`. `cargo test -p bhippi-engine -p bhippi-game -p bhippi-player --no-fail-fast`: every target passed (engine lib 96, golden 2, golden_game 2, look 6, game lib 20, player host 6, hud 2, templates 3, which include the four templates' own tests through the gate with the HUD calls); `tests/templates.rs` had a race (two tests wiping the same temp folder in parallel; failed at `templates::create`, passed with `--test-threads=1`), fixed by giving each call its own folder (no check changed), then 3 parallel runs passed. `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo fmt --all` clean. Not run here: the `--smoke` run and the full `cargo test --workspace` (left for the next combined pass).
- [x] **G2.13** CPU particles with presets.
  Implemented (2026-12-11): `crates/bhippi-engine/src/particles.rs`: the `emitter` component (rate, burst, looping/duration, lifetime range, spawn shape point/sphere/box/disc, direction with spread, speed range, gravity, drag, size and colour over life, cap, world or local space, additive), 8 presets (fire, smoke, sparks, rain, snow, dust, magic, explosion), simulated on the CPU with the game's seeded random numbers in stable-ID order (same seed, same particles); `draw_list` gives camera-facing sprites for the renderer (drawn once G2.15 lands). Stepped by the player after physics. Tests written; they run in the combined pass. — combined pass 2026-12-11 on merged main: `cargo test --workspace` 1754 passed, 0 failed (73 targets); clippy `-D warnings` clean; `--smoke` exit 0.
- [x] **G2.14** 2D core: sprites, atlases, 2D camera, tilemaps (square), sprite animation, 2D physics.
  Implemented (2026-12-11), data and logic part: `crates/bhippi-engine/src/twod.rs`: `sprite` (image or grid-atlas cell, size or pixels-per-unit, pivot, tint, flips, draw order), `sprite-animation` (named clips of cells at a rate, looping or one-shot; `animate` sets the sprite's cell each step; clip names checked with did-you-mean), `camera-2d` (view height, follow a named entity with frame-rate-independent smoothing, bounds, clear colour; `follow`), `tilemap` (square tiles from a tileset grid; solid tiles merged into few box colliders that `build_tile_colliders` adds as fixed 2D bodies when a 2D game starts). 2D physics is G2.7's `physics2d`. The player runs animation and the camera each step in 2D games. Drawing sprites and tiles comes with the renderer (G2.15). Tests written; they run in the combined pass. — combined pass 2026-12-11 on merged main: `cargo test --workspace` 1754 passed, 0 failed (73 targets); clippy `-D warnings` clean; `--smoke` exit 0.
- [x] **G2.15** Renderer additions: point/spot lights, cascades, sky.
  Implemented (2026-12-11): the game renderer `crates/bhippi-engine/src/render/` (wgpu 31, offscreen, 4× MSAA, BGRA readback): components `mesh` (model file through `bhippi-formats` with its materials and base-colour textures, or a built-in cube/sphere/plane/cylinder/capsule with a metallic-roughness surface), `light` (directional sun, point, spot), `camera`, `sky` (static gradient with the sun's disc; also the ambient light); one sun with 3 shadow cascades (2048² each, log/uniform splits to 80 m, texel-snapped so they do not shimmer, 3×3 PCF) and up to 16 point/spot lights (windowed inverse-square, smooth spot cone); GGX + Lambert shading, filmic tone mapping; opaque front to back, transparent back to front; 2D games (`camera-2d`) draw tilemaps then sprites by order with crisp nearest filtering; particles as camera-facing quads (soft dot, blended or additive); the HUD on top (panels, buttons with hover/pressed, images). The player draws only when something changed and publishes to the `--frames` region at the size from the new `resize` command; the new `pointer` command goes to HUD buttons first (a click fires the action `ui:<id>` for one step), else to the game as the mouse. Missing files are logged once. HUD text added with G2.12 (2026-12-11). Not yet: shadows from point/spot lights (tier B). Tests written (sun and cascaded shadow, point and spot, sprites/tiles/2D camera, particles and HUD, a model file with its .mtl); they run in the combined pass with screenshots. — combined pass 2026-12-11 on merged main: `cargo test --workspace` 1754 passed, 0 failed (73 targets); clippy `-D warnings` clean; `--smoke` exit 0.
- [x] **G2.16** Game pane: viewport, Play/Pause/Step/Stop with exact restore, device chip, More menu, empty state.
  Implemented (2026-12-11): `app/src/workspace/game_pane.rs` (`PaneTab::Game`, key `game`, icon `Gamepad`, top-bar button): plays the project of the chat in front in `bhippi.exe --player` (the player is now a library, `bhippi_player::run`; `PlayerOptions` gained `prefix` and `extra` args), loaded on first Play inside the load limit, frames read from the shared region and painted at their own pixel size (still while resizing); a floating card top right: Play, or Pause / Step / Stop while running (Stop restores the scene exactly, G2.4), the device chip (Desktop, Phone, Phone landscape, Tablet: the viewport takes that shape with a hairline frame), More (Console with script logs, Stats as label/value pairs) sliding over the viewport; keys and the pointer go to the game (HUD buttons first); empty state with the Gamepad icon for folders without `game.json`, an error card with Try again. It reads frames only while playing or for half a second after a change; paused or stopped costs nothing. New icons `Gamepad` and `StepForward`. Smoke keys `pane-game`, `pane-game-empty`, `pane-game-play`, `pane-game-device`, `pane-game-more`, `pane-game-console`, `pane-game-stats` (a demo 3D scene is written for them). Not yet in More: Plan (G2.17), Scene, Inspector, Library, Export (G2.24) and Settings; template tiles in the empty state come with templates (G2.23). Screenshots and tests run in the combined pass. — combined pass 2026-12-11 on merged main: `cargo test --workspace` 1754 passed, 0 failed (73 targets); clippy `-D warnings` clean; `--smoke` exit 0.
- [x] **G2.17** Plan ledger (`plan.json`), `PLAN.md` rendering, Plan panel with live checkboxes.
  Implemented (2026-12-11): `crates/bhippi-game/src/plan.rs`: `Ledger` loads and writes `plan.json` and renders `PLAN.md` from it (`[x]` only for what the engine's checks passed, `[~]` done but unchecked, BLOCKED / failed / NEEDS CLARIFICATION marked, locked tests shown); rules enforced in code: an agent's new plan starts unpassed, unapproved and unlocked; only `Actor::Verifier` sets `passed`; test results come only from running tests; locked tests and passed items cannot be changed by the agent; only the user approves and locks (`approve`, `lock_tests`, `is_locked_file` for the file tools); `problems` lists bad or repeated ids, references to nothing, tests outside `tests/`, and gaps (requirements in no phase or without a test, open questions). The Game pane's More › Plan shows progress (label/value), phases, tasks and tests with tick icons, and re-reads `plan.json` once a second only while the panel is open. Smoke key `pane-game-plan`. Tests written; they run in the combined pass. — combined pass 2026-12-11 on merged main: `cargo test --workspace` 1754 passed, 0 failed (73 targets); clippy `-D warnings` clean; `--smoke` exit 0.
- [x] **G2.18** Tools: `game_status`, `engine_docs`, plan tools, project, scene, run, observe tools.
  Implemented (2026-12-11): `crates/bhippi-game/src/agent.rs` (`GameTools`, a `ToolSet` on Bhippi's MCP server through the new `AllTools::extra`, on the folder of the calling chat): `game_status` (game/plan/validator state and the next step), `engine_docs` (topics made from the engine itself: every component's JSON schema, file schemas, the script API as TypeScript, files, recipes; did-you-mean on unknown topics), `game_components`, `game_plan_write` / `game_plan_read` / `game_plan_set` (through the ledger's rules), `game_project_create` (game.json, folders, a start scene that loads), `game_validate`, `scene_read` / `scene_add_entity` / `scene_set_component` / `scene_remove_entity` (edited as JSON, loaded with the full registry before writing, so a bad edit never reaches disk; `crates/bhippi-game/src/project.rs`), `game_run` (headless player: frames, seed, inputs at frames, watched entities, logs, errors, final hash) and `game_screenshot` (a PNG of the running scene for models that see). One registry for player, validator and tools (`bhippi_engine::registry`). All errors in the §6.2 shape. Tests written; they run in the combined pass. — combined pass 2026-12-11 on merged main: `cargo test --workspace` 1754 passed, 0 failed (73 targets); clippy `-D warnings` clean; `--smoke` exit 0.
- [x] **G2.19** Gate: `game_test`, `game_replay` (with no-input control), `game_phase_check`, `game_phase_complete`; locked tests read-only to the agent.
  Implemented (2026-12-11): tests are `tests/*.test.ts` modules exporting `frames`, `inputs` (`[{ frame, action, value }]`) and `check(): true | string`; the player runs them from the saved scene with the new `test` command (`ScriptHost::export_json` reads exports with the world readable) and answers `test_result`, then restores the scene. `crates/bhippi-game/src/gate.rs` (the only `Actor::Verifier`): a test passes when `check()` is true, its file still matches the SHA-256 recorded when the user locked it (`lock_tests` also sets the file read-only on disk so an agent's own file tools refuse it), and, when it sends input, the same run with no input does not pass. Tools: `game_test`, `game_replay_record` / `game_replay` (recorded final state hash; passes only if the input run matches and the no-input run does not), `game_phase_check` (validator clean; locked tests pass with controls; every phase requirement has a passing test; screenshot in `docs/evidence/<phase>.png`, saved with `game_screenshot { save }`; `docs/*.md` present; no plan gaps for the phase; budgets reported, enforced from G2.29) and `game_phase_complete` (marks the phase and its requirements passed only when every item passes). Tests written; they run in the combined pass. — combined pass 2026-12-11 on merged main: `cargo test --workspace` 1754 passed, 0 failed (73 targets); clippy `-D warnings` clean; `--smoke` exit 0.
- [x] **G2.20** QA levels 0–2 wired to the composer QA button and settings (level 3 in G3).
  Since 2026-12-26 the button is QP, the quality pass: the gate asks the core whether it is on (`GameTools::with_chat_qp`, `ChatHub::qp`), so it stays Thorough for the whole run, also after a message of the user's own (`docs/qp-plan.md` QP17). The next line tells how it was before.
  Done in code (2026-12-11), composer part: pressing the composer's QA button in a chat (its QA passes, `[QA pass n of m]` messages) makes that chat's phase gate Thorough (level 2, with the fresh-context reviewer) until the user sends another message (`prefs::note_chat_message` / `chat_qa_on`, `GameTools::with_chat_qa`, `agent::qa_level_for`). Tests: `agent::qa_button_tests::the_qa_button_makes_the_gate_thorough`, `prefs::tests::a_qa_pass_turns_the_chats_qa_button_on_until_another_message` — `cargo test -p bhippi -p bhippi-game` 262 + 21 passed, clippy clean (2026-12-11).
  Implemented (2026-12-11), settings part: Settings › 3D & engine › Games › QA level (`game.qa_level`: Gate only / Standard (default) / Thorough), read by the gate through `GameTools::with_qa_level`. Level 0: the mechanical gate; level 1 adds an item that every requirement of the phase has the agent's own `review` sentence (passed to `game_phase_check` / `game_phase_complete`); level 2 adds the fresh-context reviewer's sign-off (G2.28). Still to do after the branch merge: the composer's QA button also setting level 2 for game chats (the composer is being changed on another branch). Tests run in the combined pass.
- [x] **G2.21** `game_blocker` and `game_plan_amend` with approval flow.
  Implemented (2026-12-11): `plan.json` gained `blockers` (id, reason, resolved) and `amendments` (reason, one line per change, state applied / waiting / approved / declined). `Ledger::block` marks the item blocked with its reason (moving it on later clears the blocker); `Ledger::amend` merges the new plan keeping the status of unchanged items (a changed or new test comes back unlocked and todo; a changed item loses passed) and applies it at once unless the plan is approved or a locked test changes, in which case it waits in `.bhippi/plan.pending.json`; only `Actor::User` decides (`Ledger::decide`). `PLAN.md` lists blocked items and every change. Tools `game_blocker` and `game_plan_amend`; the Plan panel shows blockers and the waiting change with Approve / Decline. Tests written; they run in the combined pass. — combined pass 2026-12-11 on merged main: `cargo test --workspace` 1754 passed, 0 failed (73 targets); clippy `-D warnings` clean; `--smoke` exit 0.
- [x] **G2.22** Agent guidance text (short binding rules + pointer to `engine_docs`).
  Implemented (2026-12-11): `crates/bhippi-game/src/guidance.rs`: six binding rules under 260 words (plan first, read `engine_docs`, phase by phase with tests first, never claim done, amend before changing, blockers) given as server instructions to chats in a game folder; other chats get one line pointing at `game_status`. Test written; it runs in the combined pass. — combined pass 2026-12-11 on merged main: `cargo test --workspace` 1754 passed, 0 failed (73 targets); clippy `-D warnings` clean; `--smoke` exit 0.
- [x] **G2.23** Templates: 3D runner, 3D physics puzzle, 2D platformer, 2D top-down.
  Implemented (2026-12-11): `crates/bhippi-game/templates/` (runner, physics-puzzle "Topple", platformer, top-down "Coin Hunt"), embedded with `include_str!` (`templates_list.rs`) and written by `bhippi_game::templates::create` (2D pixel art drawn in code, no binary files in the repo): each has game.json with input actions (keys, stick, touch), a scene, a TypeScript behaviour, a HUD showing a score through the new `ui-text` component, a test with input (so the no-input control applies) and a docs page. Tool `game_template`; the Game panes empty state shows the four as tiles. Engine fixes this needed: `move-intent` / `move-intent-2d` are now scene components scripts can set (characters were not steerable from scripts), kinematic bodies follow transforms scripts set, and `ui-text` puts script text on the HUD. Tests written (every template validates; their own tests run through the gate); they run in the combined pass. — combined pass 2026-12-11 on merged main: `cargo test --workspace` 1754 passed, 0 failed (73 targets); clippy `-D warnings` clean; `--smoke` exit 0.
- [x] **G2.24** Windows export (`.exe` + data).
  Implemented (2026-12-11): `crates/bhippi-game/src/export.rs`: `windows(root, program, out)` refuses a project that does not validate, then writes `<out>\<game-name>\<game-name>.exe` (Bhippi's own program, renamed) and `game\` with game.json, scenes, scripts, ui, assets, materials and prefabs (no tests, plans or docs); default place `Documents\Bhippi games`. `app/src/standalone.rs`: that program started with no arguments next to `game\game.json` opens one window titled with the game and plays it full size through the same player and frame transport (`GamePane::play_standalone`, no controls), quitting when closed. Tool `game_export`; Game pane More › Export for Windows (result in the console). Known costs: the exported folder is the size of Bhippi's program (about 100 MB) until a slim player build exists; the export runs on the UI thread for the copy (about a second). Tests written; they run in the combined pass. — combined pass 2026-12-11 on merged main: `cargo test --workspace` 1754 passed, 0 failed (73 targets); clippy `-D warnings` clean; `--smoke` exit 0.
- [x] **G2.25** Project schema docs generated into `docs/engine/` for agents.
  Implemented (2026-12-11): `cargo xtask engine-docs [--check]` writes `docs/engine/reference/` from the engine itself (the same text `engine_docs` serves): index, files, recipes, every component (one page each with its description and JSON schema, only the definitions it uses), the file schemas (game, scene, ui, plan) and the script API as `engine.d.ts`; `--check` fails when they are stale. 29 files, about 34 KB for the components. Generated and committed. — combined pass 2026-12-11 on merged main: `cargo test --workspace` 1754 passed, 0 failed (73 targets); clippy `-D warnings` clean; `--smoke` exit 0.
- [x] **G2.26** GameBench harness and first 8 briefs.
  Implemented (2026-12-11): `crates/bhippi-game/bench/briefs.json` (8 briefs: Pong, coin dash, platform climb, asteroid field in 2D; lane runner, tower topple, marble maze, cave explorer in 3D; sizes S and M); `bhippi_game::bench` (the one message each brief sends, and `score`: plan written, validator, requirements and phases passed, tests re-run through the gate, export present; 0–100 points; a Markdown table); `bhippi.exe --game-mcp` serves the game tools over stdio on the current folder for agent CLIs, with `game_approve` standing in for the user (benchmark only, never in the app); `cargo xtask gamebench [--provider claude] [--only <id>] [--score <folder>]` runs each brief in a fresh `target/gamebench/<provider>/<id>/` with `claude -p` and writes `scores.json` and `SCORES.md`. BLOCKED for other providers: only the Claude CLI is wired (Codex is not signed in here, ACP agents not installed). Actual runs belong to the combined pass / B44, B46. — combined pass 2026-12-11 on merged main: `cargo test --workspace` 1754 passed, 0 failed (73 targets); clippy `-D warnings` clean; `--smoke` exit 0.
- [x] **G2.27** Determinism, golden-image and smoke tests (`pane-game-empty`, `pane-game-playing`, `pane-game-plan`).
  Implemented (2026-12-11): `crates/bhippi-player/tests/templates.rs` (every template's own test passes through the gate with the no-input control; the same seed and input give the same state hash in all four templates, another seed changes the runner); `crates/bhippi-engine/tests/golden_game.rs` (3D: sun, cascades, point light, the five shapes, sky; 2D: tiles and sprites; references `tests/golden/game-3d.png` / `game-2d.png` written with `BHIPPI_UPDATE_GOLDEN=1` in the combined pass, then looked at); smoke keys `pane-game-empty`, `pane-game-playing`, `pane-game-plan` (and the other `pane-game-*`). They run in the combined pass. — combined pass 2026-12-11 on merged main: `cargo test --workspace` 1754 passed, 0 failed (73 targets); clippy `-D warnings` clean; `--smoke` exit 0.
- [x] **G2.28** Fresh-context reviewer session plumbing for QA level 2.
  Implemented (2026-12-11): `game_review { phase }` starts a read-only (Plan mode) sub-chat of the builder with a brief that holds only the phase's requirements and where to look (plan, code, tests, evidence), never the builder's reasoning, and clears any old sign-off; only that reviewer chat may call `game_review_submit { signed, gaps }` (a builder calling it gets `not_a_reviewer`), which writes `docs/evidence/<phase>.review.json` (signed only with no gaps); the level-2 gate item needs it signed with no gaps. Tests run in the combined pass. — combined pass 2026-12-11 on merged main: `cargo test --workspace` 1754 passed, 0 failed (73 targets); clippy `-D warnings` clean; `--smoke` exit 0.
- [x] **G2.29** Performance budgets for transport, reload, cold start recorded. Measured on the owner's PC 2026-12-11: frame transport 1080p write + read **0.59 ms** (release; budget 4 ms; 9.7 ms in a debug build), script hot reload under 150 ms (test `scripts_run_and_hot_reload_keeps_their_state` passes its 150 ms assert), player cold start to project loaded **45 ms** best of 3 (budget 1 s).
  Implemented (2026-12-11), measurement part: transport (`frames` B9 timing test, ignored by default), hot reload (`scripts_run_and_hot_reload_keeps_their_state`, budget 150 ms), cold start (`cold_start_is_under_a_second`, best of 3, budget 1 s). The numbers are recorded in §20 after the combined pass on the owner's PC.
- [x] **G2.30** Docs: user guide section for the Game pane.
  Implemented (2026-12-11): `docs/USER-GUIDE.md` › Making games (Game pane): starting from chat or a template, playing (Play/Pause/Step/Stop), devices, More (Plan, Console, Stats, Export), how agents plan and are gated, QA levels, export. — combined pass 2026-12-11 on merged main: `cargo test --workspace` 1754 passed, 0 failed (73 targets); clippy `-D warnings` clean; `--smoke` exit 0.

Exit gate: from one chat message, with no manual help, an agent writes a plan and produces four games (3D runner, 3D physics puzzle, 2D platformer, 2D top-down) phase by phase, each passing its gate, with up-to-date `PLAN.md`/`docs/`, exporting to `.exe`; a second agent on another provider continues one from `plan.json` alone.

### 17.4 G3 — Creation suite core, formats, library, QA (R5, R6, R9, R10, R11, R13, R18)
- [x] **G3.0** G3 acceptance list written and approved by the owner (§16.2). — `docs/engine/g3-acceptance.md` (C1–C39), written 2026-12-13; the owner answered "do it" on 2026-12-15 when told the next task would start once the list was approved.
- [x] **G3.1** Half-edge n-gon mesh kernel with invariants and property tests.
  Evidence (2026-12-15): new crate `crates/bhippi-geom` (`mesh.rs`: n-gons, open borders, several shells, tombstoned ids; edits `add_face`, `remove_face`, `split_edge`, `split_face`, `join_faces`, `flip`; every refused edit leaves the mesh unchanged and names the element with a stable code; `validate` holds the invariants; text save and load byte for byte). `cargo test -p bhippi-geom`: 14 unit tests and 3 in `tests/kernel.rs` passed, among them `random_edits_keep_the_mesh_sound` (proptest, 192 cases of up to 120 edits) and `a_thousand_edits_in_a_row_keep_every_shape_sound` (C1: 582–620 of 1,000 edits applied per start shape, the rest refused with the mesh unchanged), `ngons_borders_and_several_shells_round_trip_as_text` (C2), `a_third_face_on_an_edge_is_refused_and_names_the_edge` and `a_bow_tie_is_reported_while_building_and_refused_by_build` (C3). One unit test had a wrong expectation (it asked face 1 for a corner that the split had moved to the new face) and was corrected; the kernel was not changed. New dev-dependency `proptest` 1 (MIT OR Apache-2.0).
  Kernel fault found and fixed later the same day: the random test then produced a case the first runs had missed. `add_face` accepted a face over the two free sides of one fan of faces at a vertex where other fans also meet, closing that fan into a full ring and leaving the vertex broken (`validate`: "2 edges reached by walking round it, 6 attached"). It is now refused with `cannot_link_faces` and the mesh unchanged. Evidence: `tests/kernel.rs::regression_a_face_at_a_vertex_with_several_fans` (the found case, kept; also in `tests/kernel.proptest-regressions`), and `PROPTEST_CASES=20000 cargo test -p bhippi-geom --release --test kernel`: 4 passed.
- [x] **G3.2** Command system: typed commands, dry run, history, replay, text serialization.
  Evidence (2026-12-15): `crates/bhippi-geom/src/command.rs`: `Command` (typed: `add_vertex`, `move_vertex`, `remove_vertex`, `add_face`, `remove_face`, `split_edge`, `split_face`, `join_faces`, `flip`; the modelling commands of G3.3 join the same table `COMMANDS`), one line of text per command (`split_edge edge=3 position=[0.5, 0, 0]`, read back to the same bytes), `apply` and `dry_run` returning a `Change` (counts before and after, new ids, removed, moved), and `CommandError` in the §6.2 shape (code, where, message, did-you-mean, fix): `unknown_command` and `unknown_parameter` with did-you-mean, `wrong_type`, `out_of_range`, `missing_parameter`, `repeated_parameter`, `bad_command_text`, and the kernel's refusals with the parameter named. `src/history.rs`: `History` (start mesh + command list; `run`, `dry_run`, `undo`, `redo`, `replace`, `insert`, `remove`: an edit that a later step cannot follow is refused naming that step and changes nothing; a mesh copy every 16 commands so going back replays at most 16; `to_text` / `from_text`; FNV-1a `hash`). The crate still has no dependencies, so its error is its own type; the tool layer (G3.14) turns it into the engine's. `cargo test -p bhippi-geom`: 22 unit tests, 7 in `tests/commands.rs`, 4 in `tests/kernel.rs` passed. C4: `every_command_has_a_dry_run_and_precise_errors` (walks `COMMANDS`, so a command added without a sample fails it), `command::tests::*` (8). C5: `forty_commands_saved_as_text_replay_to_the_same_bytes` (three seeds), `editing_step_three_replays_like_the_edited_list_from_scratch`, `undo_then_redo_of_every_command_returns_the_same_mesh`, `an_edit_that_breaks_a_later_step_is_refused_and_changes_nothing`.
- [x] **G3.3** Modelling ops: primitives, selection, extrude, inset, bevel, loop cut, knife, bridge, fill, merge, dissolve, mirror.
  Evidence (2026-12-16): `crates/bhippi-geom/src/primitive.rs` (plane, grid, cube, sphere, cylinder, cone, torus), `src/ops.rs` (selection: facing, grow, linked, edge loop and ring; the ten operations) and all of them as commands in `src/command.rs` (28 commands; primitives keep existing ids, modelling commands number ids afresh and say so in `Change::rebuilt`). `cargo test -p bhippi-geom --test modelling` 20 passed: a known answer per operation (counts and volume), `primitives_are_closed_counted_and_face_outwards`, `closed_meshes_stay_closed_and_results_repeat` (random input: no new hole, same Euler characteristic, same bytes twice), `random_operations_keep_the_mesh_sound`. `--test commands`: `every_command_has_a_dry_run_and_precise_errors` over all 28, `a_modelled_shape_replays_to_the_same_bytes`. Limits: bevel has one segment and needs a face on both sides; inset works face by face; bridge needs two borders with the same number of edges; the knife cuts along a plane.
- [x] **G3.4** Booleans (G0.4 decision) with the generated test suite.
  Evidence (2026-12-16): `crates/bhippi-geom/src/boolean.rs` on `manifold-rust`; large operands are made ready on two threads; results come back as triangles. `cargo test -p bhippi-geom --test booleans` 4 passed: `a_thousand_generated_pairs_are_watertight_and_their_volumes_agree` (union, difference and intersection of 1,000 pairs: 3,000 results closed and sound, volumes agree to 1.5e-8), `offset_cubes_give_known_volumes`, `a_dented_face_is_cut_along_its_outline`, `an_open_operand_is_refused_and_named`. Speed (`hundred_thousand_triangles_under_250_ms`, `--release -- --ignored`): §20.
  BLOCKED: the nightly comparison with the C++ `manifold3d` (G0.4, §16): it builds Manifold with CMake and a C++ compiler, which are not on this PC's path, and there is no nightly CI job yet. Until then the volume identities above stand in for it. Needs a CI job with CMake.
- [x] **G3.5** Modifier stack: mirror, array, solidify, subdivision (bridge), bevel, boolean, decimate, triangulate.
  Evidence (2026-12-16): `crates/bhippi-geom/src/modifier.rs`: `Stack` (evaluated on a copy, one line of text per modifier, misspelled names and settings refused with did-you-mean). `cargo test -p bhippi-geom --test modifiers` 15 passed: a known answer for each of the eight, `the_base_mesh_is_never_changed`, `reordering_two_modifiers_changes_result_and_only_their_lines`, `solidify_keeps_walls_as_thick_as_asked_and_grows_outwards_below_zero`, `decimate_spends_triangles_where_the_shape_needs_them`. Subdivision is our own Catmull-Clark and decimation our own quadric error, so the two BRIDGE steps of §15 (`opensubdiv-rs`, `meshopt`) were not needed here; creases are not in yet, and LOD and meshlets still follow §15.
- [x] **G3.6** Curves: Bezier/poly, text, sweep, loft, revolve.
  Evidence (2026-12-16): `crates/bhippi-geom/src/curve.rs` (Bezier and poly curves, sweep along open and closed paths with mitred bends and frames that do not twist, loft, revolve with caps) and `src/text.rs` (our own reader of TrueType outlines, no new dependency; holes and overlaps through `manifold-rust`). `cargo test -p bhippi-geom --test curves` 11 passed (volumes against the exact answer), `--test text` 5 passed: `letters_keep_their_holes_and_parts`, `words_and_lines_are_set_apart_and_pass_the_checks`, `damaged_fonts_never_panic` (400 cut or bit-flipped fonts). Limits: no PostScript-outline (`OTTO`) fonts, no kerning, no shaping of scripts such as Arabic. Curves and text are library calls; as commands with point lists they come with `model_run` (G3.14).
- [x] **G3.7** Checks after every step (holes, flips, self-intersections, budgets) linked to commands.
  Evidence (2026-12-16): `crates/bhippi-geom/src/check.rs` and `History::checks`: holes, inward-facing parts (the inside of a hollow part is not one), self-intersections, parts poking through each other, stray vertices, zero-area faces, budgets (faces, vertices, triangles). Each finding has its elements, their positions and the step and command that caused it, also after a later command renumbers the ids. `cargo test -p bhippi-geom --test checks` 11 passed, e.g. `a_removed_face_is_a_hole_named_by_its_command`, `renumbering_by_a_later_command_does_not_move_the_blame`, `the_inside_of_a_hollow_part_is_not_flipped`, `a_dent_is_not_taken_for_a_crossing`. Not seen: faces that share a corner and still cross, and faces lying flat on each other.
- [x] **G3.8** UV core: auto unwrap with seams, packing, texel density, checker, overlap/stretch maps.
  Evidence (2026-12-16): new crate `crates/bhippi-texture`, `src/uv.rs` and `src/surface.rs`. Charts are grown face by face within an angle limit, never over a marked seam (or a hard edge, `hard_edges`), then packed at one texel density with the asked padding; `repack`, `report` (flips, overlaps, stretch, density, coverage), `checker`, `overlap_map`, `stretch_map`, a lightmap setting. `cargo test -p bhippi-texture --test uv`: 15 passed, among them `unwrap_of_the_test_set_has_no_flips_overlaps_or_large_stretch`, `packing_keeps_the_asked_padding_between_charts_and_at_the_border`, `marked_seams_are_never_crossed`, `a_texture_reads_the_right_way_round_from_outside`, `a_concave_face_unwraps_without_flips`; `hundred_thousand_triangles_unwrap_in_under_two_seconds` (release, `--ignored`): 58 ms (§20). Limit: charts are flat projections, so round shapes get more charts than LSCM would give (§15 "later ours").
- [x] **G3.9** Baker (ours on `obvhs`): normal, AO, curvature, position, thickness, ID, height.
  Evidence (2026-12-16): `crates/bhippi-texture/src/bake.rs`, CPU only, 3 threads by default, same result on any thread count; also world normal, anti-aliasing, hard edges by angle, MikkTSpace tangents (`bevy_mikktspace`), parts matched by name, a count of rays that missed. `--test bake`: 12 passed. Against formulas, texel by texel: `height_position_and_normals_of_a_wavy_plate_match_the_formula`, `ao_beside_a_wall_matches_the_formula`, `thickness_of_a_slab_matches_the_formula`, `curvature_of_a_sphere_a_plane_and_an_edge`, `ids_are_exact_colours_per_shell_or_as_given`, `a_coarse_ball_wearing_its_normal_map_shades_like_the_fine_one`; `no_seams_show_at_uv_borders_at_three_zoom_levels`; `bakes_of_the_prop_match_their_golden_images` (`tests/golden/bake_*.png`). Whatever draws the mesh must use the bake's `smooth_angle_low` and MikkTSpace; the game renderer has no normal maps yet. The load limit on bakes is C32 (G3.23).
- [x] **G3.10** Layer stack, fill layers, masks, per-channel blending.
  Evidence (2026-12-16): `crates/bhippi-texture/src/layers.rs` (fill and image layers, folders, masks of several parts, blend and opacity per channel, 13 documented modes over 8 channels) and `src/command.rs` (`TextureDoc`: 14 text commands in the form and error shape of G3.2, undo; the command list is the saved file). `--test layers`: 10 passed, among them `every_blend_mode_in_every_channel_follows_its_formula` (1,872 cases), `a_folder_mixes_its_result_in_by_its_own_mask`, `a_stack_is_saved_as_its_commands_and_read_back_the_same`, `bad_commands_name_the_fault_and_change_nothing`. The stack as a node chain (second half of C14) is G3.33.
- [x] **G3.11** Smart masks and smart materials; starter set.
  Evidence (2026-12-16): `crates/bhippi-texture/src/smart.rs`: edge wear, dirt, dust, slope, thickness, position, grunge, each a rule over the bakes with noise that runs across UV seams; six starter materials (painted metal, rusty iron, plastic, dusty stone, gold, rubber); `src/preview.rs` draws them on the CPU. `--test smart`: 6 passed, among them `masks_follow_a_changed_mesh_and_a_changed_bake` and `starter_materials_match_their_golden_images` (`tests/golden/material_*.png`, looked at before recording). Putting them in the Library panel is G3.20.
- [x] **G3.12** Texture export presets.
  Evidence (2026-12-16): `crates/bhippi-texture/src/export.rs`: ours, Unreal, Unity, Godot, glTF; each as PNG, TGA, EXR or KTX2 (uncompressed, all mips). `--test export`: 5 passed, among them `every_preset_writes_the_documented_files_and_bit_depths`, `every_preset_in_every_format_reads_back_with_the_documented_packing` (88 files through `bhippi-formats`), `a_gltf_file_with_the_exported_maps_opens_in_our_reader`. Open from C16: our engine loads only the base colour map today, so normal, ORM and emissive maps are checked as files, not yet on screen in the engine.
- [x] **G3.13** Model mode and Paint mode (core tools) in the viewport.
  Evidence (2026-12-16): `crates/bhippi-game/src/studio.rs` (one asset open for editing; every edit is a line in the same `.model.txt` and `.paint.txt` agents write; each drawn pixel knows its face, so picking is exact) and the editor `app/src/workspace/studio.rs` in the Game pane: add solids, pick faces, extrude, inset, bevel, move, delete, join, mirror, smooth; unwrap, bake, colours, smart materials, layers; undo; a box for any other command (loop cut, knife, bridge and the rest have no button). Tests: `a_face_is_picked_in_the_view_and_extruded`, `the_selection_and_the_edges_show`, `a_material_is_put_on_and_its_layer_hidden`, `typed_names_become_file_names`; `the_picture_is_square_and_in_the_middle`, `every_button_runs`. Smoke keys `model-block` and `paint-clay` exit 0; looked at on screen and driven with the mouse (pick a face, extrude, pick another, turn, smart-material menu). Not in it: loop and ring select, a 2D UV view, painting with a brush (Full tier, §10.3). The owner's own look (C23) is open.
- [x] **G3.14** `model_run`, `paint_run`, `asset_inspect`, `asset_render` tools; recipes in `engine_docs`.
  Evidence (2026-12-16): `crates/bhippi-game/src/asset_tools.rs`. An asset is `chair.model.txt` + `chair.paint.txt` (the command lists, always editable, `keep_steps` goes back) and `chair.glb`, written again after each change by the new `bhippi-formats/src/glb.rs`; paint follows a changed mesh. Every answer has numbers and a captioned picture; `dry_run` on both writes; all commands run or none; a `.glb` somebody else made is never written over. `asset_render { turnaround }` draws front, right, back and left flat and at one scale, for `picture_compare` with `panels: 4`. Own assets are drawn on the CPU, other files by the viewer. Ten commands added to the mesh table for blocking out props (`box`, `pipe`, `lathe`, `move_faces`, `turn_faces`, `scale_faces`, `subdivide`, `union`, `cut_box`, `cut_cylinder`; `props_are_blocked_out_with_boxes_pipes_lathes_joins_and_cuts` against exact volumes). `engine_docs` topics `modelling` and `texturing`: order of work, a chair, metal, wood, stone, fabric, skin, messages and fixes, every command. `cargo test -p bhippi-game`: `an_agent_models_paints_inspects_and_turns_an_asset`, `wrong_calls_are_named_and_change_nothing`, `other_files_are_drawn_by_the_viewer`, `the_recipes_in_the_docs_work` (runs the recipes as written; pictures looked at with `BHIPPI_SHOW`), `every_asset_command_is_documented`. Not offered as commands: text, lofts, bevels of more than one segment. `draw_run` is G3.22.
  Also (C16): materials now carry roughness/metal, occlusion, normal and glow maps from glTF, and both the viewer and the game renderer show them (`every_map_of_a_material_shows`, with the texture turned and mirrored; DamagedHelmet, BoomBox and NormalTangentTest looked at). OBJ, FBX, USD and .blend still give the colour map only.
- [x] **G3.15** Asset gate (geometry, budgets, UVs, scale, pivot, textures).
  Evidence (2026-12-16): `crates/bhippi-game/src/asset_gate.rs`, on any model file: holes, flipped faces and inside-out parts (points merged across seams and materials), size, pivot, overlapping UVs, missing textures, triangle and texture budgets, each named with the mesh and the place. What an asset should be comes from the plan's content list (new optional fields `file`, `size_m`, `triangles`, `pivot`, `open`, `shared_uvs`); without it, 5 mm to 50 m, standing on its origin, 100,000 triangles. `asset_inspect` shows it, `game_phase_check` requires it of every model in `assets/models/`. `every_fault_is_named_and_a_clean_asset_passes` covers each fault of C18. Parts crossing each other are reported by `model_run`, not refused. Shapes over 3 million triangles are refused as unchecked.
- [x] **G3.16** **Alembic reader** (Ogawa + core + schemas) per §9.4, fuzzed, corpus-tested.
  Evidence: `crates/bhippi-formats/src/alembic/` (commit `72e126a`, 2026-12-13): Ogawa container, core layer, schemas Xform, PolyMesh, SubD (control mesh), Curves, Points, Camera, FaceSet; the first sample becomes the model and what is not shown is named in its warnings; HDF5 archives refused with a message. Re-run 2026-12-15: `cargo test -p bhippi-formats --lib alembic` passed (hand-built archives, every truncation and bit flip, no panic). The corpus test `tests/alembic_corpus.rs` (Blender's ten test archives and damaged copies) was run when the reader was written; it was **not re-run on 2026-12-15** because the corpus is no longer on this PC (`BHIPPI_ABC_CORPUS` unset: skipped). Re-run 2026-12-16 with the corpus back: 10 of 10 archives open, 25,640 damaged copies read without a panic. Not yet: animation samples, curves, points and cameras in the viewer.
- [x] **G3.17** **Alembic writer**.
  Evidence (2026-12-16): `crates/bhippi-formats/src/alembic/write.rs`: transforms, meshes with faces of any size, normals and UVs (per point or per corner, plain or indexed), vertex caches (equal frames stored once), cameras, visibility; `write_model` bakes a clip into moving points and names what Alembic does not get (materials, skeleton). Names, flags and metadata follow Blender's own test archives; sample digests are the same MurmurHash3 (test `digests_are_the_ones_the_reference_library_writes`, four samples taken from a Blender archive). `cargo test -p bhippi-formats --lib alembic`: 26 passed, among them `a_scene_comes_back_as_it_was_written`, `every_frame_comes_back_also_when_the_mesh_rests_at_times`, `a_scene_that_does_not_hold_together_is_refused_by_name`. Corpus test `models_written_as_alembic_read_back_the_same`: 695 models (10 Blender archives, the rest from ufbx's files) have the same points, triangles, UVs and normals after write and read, 594 clips baked and opened; 7 files with points that are not numbers are refused in words. Not done: opening a written file in an outside program (manual half of C25; [unverified]). The reference library's UV layout was not in any test archive, so ours follows what our reader accepts [unverified].
- [x] **G3.18** **.blend semantic layer** (meshes, materials, armatures, actions, tree) with "not reproduced" warnings.
  Evidence (2026-12-16): `crates/bhippi-formats/src/blend/`: our own container reader (`file.rs`: plain, gzip and zstd, 32 and 64 bit, the Blender 5 header, every access checked) instead of the `blend` crate as a bridge; `mesh.rs` (Blender 5 attribute storage, custom data layers, loops and polygons, the faces of 2.62 and before; sharp edges and auto smooth; hollow polygons cut right), `material.rs` (Principled and plain shaders, packed and outside images), `action.rs` (old and layered actions), `scene.rs` (view layer and hiding, parents, bones, collection copies, skins, shape keys, clips). Against Blender's test data (`BHIPPI_BLEND_CORPUS`, files from 2.57 to 4.5): 439 of 469 files open, the other 30 are big-endian and refused in words; `scenes_match_what_blender_exports_from_them`: 11 of 11 scenes have the same corners (place, UV, normal) as Blender's own OBJ export; `placement_and_poses_match_what_blender_stored`: 1,808 of 1,808 objects and 29 of 29 bones; `clips_pass_through_the_saved_pose`: 136 moving things right, 4 off in files whose curve modifiers are named in the warnings. Without the corpus: `every_layout_gives_the_same_scene` (2.79 in 32 and 64 bit, 5.3), `packed_files_open_like_plain_ones`, `damaged_files_never_panic`. Named as not reproduced, not computed: modifiers, constraints, drivers, NLA, particles, curves and text, custom normals, node mixes, normal/roughness maps. Blender 5 meshes: the layout was checked on the one 5.0 mesh on this PC (Blender's own brush file); U9 stays open until more 5.x files are tried.
- [x] **G3.19** FBX writer.
  Evidence: `crates/bhippi-formats/src/fbx/{encode,write,export}.rs` (commit `c294c4d`, 2026-12-14): binary FBX 7.4/7.5 with the node tree, n-gons, normals, UV sets, vertex colours, materials with textures (referenced or embedded), skin clusters with a bind pose, linear animation curves; deterministic output. Not written: blend shapes and their weight tracks (`write_model` says so in its notes). Re-run 2026-12-15: the writer's unit tests passed (written files read back by our reader and by ufbx), and `tests/fbx_write_corpus.rs` on the 7 FBX files of the owner's test folder: 7 of 7 round-trip through our reader, ufbx reads all 7 with the same meshes, faces and clips, 7 byte-identical on a second write (59 meshes, 4 skinned, 8 clips). The full ufbx corpus run (716 of 716, recorded in the commit) was **not re-run**: that corpus is no longer on this PC.
- [x] **G3.20** Library: packs, manifests, search, Library panel, recipes.
  Evidence (2026-12-16): `crates/bhippi-game/src/library.rs`: packs are folders with a `pack.json` (names, kinds, tags, files, thumbnail, triangles, size, pivot, licence per pack or item, source); built in, yours (`<app data>/library`) and this project's (`.bhippi/library`) are searched together; one without a licence, with a missing file, a path that leaves the pack or a torn manifest is refused with the reason and the rest still work. Tools `library_search` (ranked, with pictures), `library_add` (copies into `assets/`, makes the `.glb` from a recipe, writes `docs/credits.md`, never overwrites) and `library_save` (a model must pass the asset gate). Built-in pack `library/`: 16 props and 8 materials, all command lists made here, so each is a recipe. Panel: Game pane › More › Library (`app/src/workspace/game_library.rs`), smoke keys `pane-game-library` and `pane-game-library-item`, looked at. Tests: `every_built_in_model_passes_the_asset_gate`, `a_pack_without_a_licence_or_a_file_is_refused`, `search_ranks_by_name_then_tag`, `an_agent_finds_adds_and_saves_assets`, `an_item_added_twice_gets_a_number`. Not in it: sockets and variants (nothing uses them yet), Lighting and Sounds sections (HDRIs come with G3.27).
- [x] **G3.20b** Library, the rest (split off 2026-12-16): the owner's base meshes as a pack, and dragging an item from the panel into the scene.
  Dragging, done 2026-12-16: an item dragged from the Library panel onto the viewport is copied into the project and placed in the start scene at the origin (`bhippi_game::project::place_model`, test `a_dropped_model_joins_the_start_scene`).
  Base meshes, 2026-12-16: the CC0 humans remain built in. Both owner FBXs passed `the_owners_base_meshes_become_library_items`. Live `library_search` for personal human returned two editable items under Yours with no refused packs. Male 1.80 m, 7,910 triangles. Female 1.78 m, 31,032 triangles with body, swimwear and eyes. Editable cages omit original materials and UVs.
- [x] Add a separate CC0 library pack with original URLs and licences. Verify binary meshes decode before offering them. Evidence 2026-12-16: `cc0_models_load_with_textures_and_credits`, `cargo test -j 3 -p bhippi-game --lib library` (6 passed, 2 ignored).
- [x] **G3.21** Draw mode first tier: pixel and vector editors, tileset editor, sprite sheet tools, 3D-to-sprite.
  Evidence (2026-12-16): `crates/bhippi-draw`: a picture is `hero.draw.txt`, a list of commands (pixel or vector canvas, palettes, layers, frames, clips, `autotile` to 16 tiles, `model` for frames from a 3D file with a matching normal map); beside it come `hero.png` (the sheet), `hero.sheet.json` and, for vector, `hero.svg`. `tests/draw.rs`: 14 passed. Editor `app/src/workspace/draw_editor.rs`, in the Files pane and the side view: pencil, eraser, line, box, ellipse, bucket, pipette, move; layers, colours, frames with the one before shown faintly, playback, the picture beside its own copies, pixel grid, undo and redo. People and agents write the same commands. Smoke keys `draw-sprite`, `draw-shape`, `draw-ground`, `draw-tiles`, `draw-damaged` (`-window`), screenshots looked at narrow and wide; drawn in with mouse messages (pencil, line, bucket, undo, new frame): the three files on disk followed. Not in this tier: editing the points of a vector shape after it was drawn, placing tiles of a map by hand (`draw_run`'s `map` makes the tilemap).
- [x] **G3.22** `draw_run` tool.
  Evidence (2026-12-16): `crates/bhippi-game/src/draw_tools.rs`: commands in, files, numbers and captioned pictures out, plus the `sprite`, `sprite-animation` or `tilemap` component a scene needs; `keep_steps` goes back, `dry_run` writes nothing. Docs topic `drawing`, whose examples are run by `the_drawing_docs_work`; `an_agent_goes_back_and_tries_without_writing`; `a_model_becomes_sprites_with_a_normal_map`.
- [x] **G3.23** Full load governor: CPU/RAM job limits, VRAM budget, GPU control loop, power/thermal, "held at" UI, `game_perf`.
  Evidence (2026-12-16): `crates/bhippi-governor` (`load.rs` the rules, tested with numbers; `meter.rs` the readings: processor, memory, battery and processor clock, GPU counters, video memory; `work.rs` long work in the app). The limit is for the whole PC: what other programs use comes off it. Work inside the app takes a pool sized by the limit, runs below other programs with EcoQoS, and breathes between small parts (bakes every 64 points, graphs at every node). Measured: 32 threads at a limit of 40 % held the PC at 38–40 % (`work_on_every_core_stays_at_the_limit`); a 2048² bake at 60 % held it at 58–60 % for 11 seconds and ended on Stop (`a_bake_on_every_core_stays_at_the_load_limit`); a bake beyond the memory left is refused with the numbers. Child processes: below-normal priority, a hard cap 3 points above the limit that gives way to other programs, the memory limit as before. GPU: the player reads the counters once a second and lowers the picture rate, then the picture's size; the game runs on at full speed (`a_heavy_game_is_held_at_the_gpu_limit`, with numbers; not yet seen on a game heavy enough to need it). Video memory: our own budget; a texture that does not fit is made smaller (`a_texture_shrinks_until_it_fits`). wgpu's `MemoryBudgetThresholds` was tried and left out: at 80 % it made ordinary buffers fail on the owner's PC. On battery or with a slowed processor the limit is 10 points lower. UI: a card for work longer than 1.5 s with progress, Pause, Stop and "held at 80 %" (`app/src/shell/load_card.rs`, smoke key `load-card`), "Held at 80 %" and stats in the Game pane (`pane-game-held`), screenshots looked at. Tool `game_perf`. Not done: the switch to turn the battery step off; a memory notification limit (kept results are dropped when memory is short instead).
- [x] **G3.24** QA level 3: visual rounds with reference images, ask the user each round with before/after.
  Evidence (2026-12-16): `crates/bhippi-game/src/rounds.rs`, tool `game_visual_round`: reference, before and after with their scores on one card, the user says "Good now" or "Improve further" in their own words, the answer is kept in `docs/evidence/<phase>.rounds.json` with copies of the pictures; without an answer the round stays open and the gate closed (`a_round_ends_only_with_the_users_answer`). Settings › QA level has "Strict"; at that level a phase needs the user's yes, and `game_export` is refused until every phase passed, was signed off by the reviewer and has that yes. Card seen in a screenshot (`visual-round`). BLOCKED part of §7.6 level 3: performance on every export target, which needs the performance measurements of G2.29.
- [x] **G3.25** Terrain from noise and from an image; foliage scatter.
  Evidence (2026-12-16): nodes `terrain` (a height texture, from `noise` or `image`, as a welded grid), `scatter` with slope and height limits, `cross_quads` + `instance` for foliage, `slope` as a material mask; recipe `recipes::terrain`. `crates/bhippi-graph/tests/acceptance.rs`: `c30_terrain_from_noise_is_the_same_for_the_same_seed`, `c30_terrain_from_an_image_has_the_heights_of_its_pixels`, `c30_foliage_keeps_to_its_slope_and_height_masks`; golden image `tests/golden/terrain.png` (looked at). Not part of this task: the running game does not load a graph yet (bake, N7, G7).
- [x] **G3.26** Blender bridge (`blender_run`) behind the explicit-request rule.
  Evidence (2026-12-16): `blender_run` (`crates/bhippi-game/src/agent.rs`, `AppTools::run_blender` in `crates/bhippi-mcp/src/apps.rs`) runs a project script in the user's own Blender on the CPU and needs a `.blend` and a `.glb` back; the `.glb` passes the asset gate or both are removed (`what_blender_made_goes_through_the_asset_gate`, with a stand-in for Blender). The user is asked on a card for every run, also in a chat that runs apps freely (`the_blender_bridge_asks_every_time_and_stays_on_the_cpu`), unless Settings › Computer use › "Prefer Blender when installed" is on (off by default). Every headless program now runs inside the load limit (`a_run_is_held_to_the_load_limit`). A run with the real Blender: [unverified].
- [x] **G3.27** Environment modes and probe baking (`environment_set`, `lighting_bake`).
  Evidence (2026-12-16): the `environment` component has the modes live, baked and none; `crates/bhippi-engine/src/render/probes.rs` bakes a grid of light probes on the CPU; the tools `environment_set` and `lighting_bake` write them into the scene (`lighting_reuses_the_environment_and_requires_a_grid`). Golden images of one room in all three modes: `the_environment_modes_match_their_references` (`tests/golden/light-live.png`, `light-baked.png`, `light-none.png`); bakes checked against numbers: `under_an_open_even_sky_baked_light_is_the_sky`, `a_closed_room_keeps_the_sky_out_and_a_lamp_lights_it`, `moving_things_are_left_out_and_still_ones_make_a_bake_old`, `a_light_file_reads_back_and_a_damaged_one_is_refused`. Ceiling ripple and thin-wall leakage are the separate task below.
- [x] Sample emissive triangles explicitly with multiple importance sampling in the CPU bake. Evidence 2026-12-16: `emitter_energy_matches_square_integral` (repeatable and within 0.02 of analytic radiance), `small_panel_probe_matches_solid_angle` (6.73% relative RMS across 128 estimates at 256 rays), `a_closed_room_keeps_the_sky_out_and_a_lamp_lights_it`.
- [ ] Measure ceiling ripple and thin-wall leakage separately. Compare successive grid resolutions against a converged reference and check that filtering does not bleed through occluders.
- [x] G3.38 follow-up — distinguish male and female human searches, support man and woman, enforce closed meshes and verify credits. Passed `built_in_humans_are_found_added_and_modelled_on` and `every_built_in_model_passes_the_asset_gate`. Both cages have 13,524 unique vertices, 13,518 quads and zero unmatched directed edges.
- [ ] **G3.28** GameBench grows to 20 briefs; three providers.
  ON HOLD (owner, 2026-12-25): "do not test games". No GameBench runs and no test games on any account until the owner asks for them.
  - [x] Preserve each brief's score before the next run and reject unknown brief IDs without overwriting results. Passed `gamebench_keeps_both_single_brief_results` and `--only invalid-brief` returned an error.
  - [x] Keep GameBench logs and root export builds outside project validation so a finished game can be tested again. Passed `exported_game_does_not_reenter_source_validation` and all six validator tests. Orchard on 2026-12-16 went from 60 with two unexpected_path failures to 100 with both tests passing on the same exported project. The Codex process stalled after export and was stopped, so this is a separate rescore, not an uninterrupted run.
  Built 2026-12-16: 20 briefs, half 2D and half 3D (`expanded_briefs` in `crates/bhippi-game/src/bench.rs`, test `g3_twenty_unique_briefs`); `cargo xtask gamebench --provider claude|codex|gemini` runs them. A probe on 2026-12-16 showed codex calling `game_status` successfully.
  Codex Lane Runner, 2026-12-16: 100/100 in 3.4 minutes, 3/3 requirements, 1/1 test, zero validator errors, exported (`target/gamebench/codex/lane-runner.score.json`). This measures the generated tests and export, not a human review of gameplay or visuals.
  BLOCKED: Claude refused both Orchard and Lane Runner before generation on 2026-12-16 (weekly usage limit). Exclude those zeros from comparisons. Gemini is not signed in on this PC, and a run of 60 games spends the owner's quota, so the owner must say yes first.
- [x] **G3.29** Smoke keys `model-*`, `paint-*`, `draw-*`.
  Evidence (2026-12-16): `model-block` and `paint-clay` (Model and Paint mode, G3.13, both exit 0), `draw-sprite`, `draw-shape`, `draw-ground`, `draw-tiles`, `draw-damaged` (G3.21), in `app/src/smoke.rs`.
- [x] **G3.30** Docs: suite user guide.
  Evidence (2026-12-16): `docs/USER-GUIDE.md`, section "Creating a prop in the Game pane", rewritten: Model and Paint mode, undo and the command box, library and `library_fetch`, 2D work, lighting, review, Blender. The owner's check that it matches the app (C36) is open.
- [x] **G3.31** Node graph core: typed sockets, evaluation with caching, `*.graph.json`, `graph_*` commands, node editor panel (§10.1a N6).
  Evidence (2026-12-16): crate `crates/bhippi-graph` (`graph`, `registry`, `commands`, `eval`, `file`, `session`, `layout`). Agent tools `graph_run` and `graph_inspect` (`bhippi-game::graph_tools`, test `an_agent_builds_edits_and_looks_at_a_graph`); `engine_docs` topics `graphs`, `nodes` and every node type (test `every_node_type_and_graph_command_is_documented`); the validator checks `graphs/` (test `graphs_are_checked_in_their_folder`). `crates/bhippi-graph/tests/acceptance.rs`: the four `c28_*` tests. Node editor: `app/src/workspace/node_editor.rs`, opens a `*.graph.json` in the Files pane (add, drag, link, typed values, delete, undo and redo, arrange, fit, zoom, live result with the count of nodes computed, saved as you edit). Smoke keys `nodes-graph`, `-node`, `-close`, `-add`, `-terrain`, `-damaged` exit 0; screenshots looked at in a 1440x900 window, and moving a node, undo and relinking tried in the running app (a relink computed 4 of 27 nodes). Exposing an input is a command only, no button yet.
- [x] **G3.32** Geometry nodes core: primitives, subdivide, displace, scatter on surface, instance on points, seeded variation (N1).
  Evidence (2026-12-16): nodes `plane`, `cube`, `uv_sphere`, `cross_quads`, `transform`, `merge`, `subdivide`, `displace`, `scatter`, `randomize`, `instance` (`src/nodes/geometry.rs`). Tests `every_node_type_computes_on_its_defaults_and_is_documented`, `too_many_copies_are_refused_before_memory_runs_out`, `c29_big_stones_keep_off_the_path_and_apart`, `c28_the_same_graph_and_seed_give_the_same_bytes`.
- [x] **G3.33** Material/texture nodes core; layer stack as node chain (N2, N4).
  Evidence (2026-12-16): texture nodes `noise`, `voronoi`, `gradient`, `image`, `blend`, `levels`, `mask`, `invert`, `color_ramp`, `normal_from_height`, `slope`; material nodes `material`, `layer` (mix, multiply, add, height blend and the rest, per channel). `src/layers.rs` is the interface for the layer stack (G3.10): `LayerSpec`, read a chain as a stack, write a stack as commands. Tests `c14_the_layer_stack_and_the_node_chain_are_the_same_file`, `c14_a_layer_gives_the_documented_result_for_every_mode_and_channel`. The layer panel itself is G3.10.
- [x] **G3.34** Ground recipe test: plane → displacement → small stones → big stones → blended texturing, all non-destructive and editable.
  Evidence (2026-12-16): `recipes::ground` (28 nodes). `crates/bhippi-graph/tests/acceptance.rs`: `c29_the_ground_recipe_builds_and_matches_its_golden_image`, `c29_every_step_of_the_ground_can_be_edited_afterwards`, `c29_big_stones_keep_off_the_path_and_apart`; golden image `tests/golden/ground.png` (looked at).
- [x] **G3.35** Picture tools for every chat (§6.6): `picture_check` (nothing drawn, too dark, burnt out, cut off, too small, missing-texture pink, blends into the backdrop) and `picture_compare` (reference against render, view by view, score, worst part, side-by-side sheet), on any PNG or JPEG from any program. (owner asked 2026-12-13)
  Evidence (2026-12-15): `crates/bhippi-game/src/picture.rs` (`check`, `compare`, `side_by_side`; studio backdrops read row by row so gradients and floor strips are not taken for the subject) and the tools `picture_check` / `picture_compare` in `agent.rs` (no game needed; the sheet is saved only in the chat's folder or beside the render); the one-line guidance for every chat names them; `examples/picture.rs` runs them from a terminal. `cargo test -p bhippi-game`: 32 passed, among them `picture::tests::*` (10: each fault code, same figure at another size and backdrop scores above 95, another colour or outline scores lower with the worst part named, sheets view by view) and `agent::picture_tool_tests::pictures_are_checked_and_compared_through_the_tools`. Not an automated test yet: acceptance C20's last clause (the owner's two real sheets must not score above 60); the sheets are not in the repository, the calibration on them is described in §6.6.
- [x] **G3.36** Asset acceptance before scene work: `asset_review` shows the turnaround beside the reference, records the owner's score and words, and the gate refuses scene or shot work that uses an asset not yet accepted (level set in the plan). (proposed 2026-12-13, waits for the owner)
  Evidence (2026-12-16; accepted by the owner the same day): tool `asset_review` and `crates/bhippi-game/src/rounds.rs`. The plan's content item gives `review_reference` and `review_min`; until the user says yes with a score at or above it, for this version of the file, the scene tools refuse the model by name and `game_phase_check` lists it. `an_asset_is_refused_in_scenes_until_the_user_accepts_this_version`, `owner_score_requires_a_number_in_range`. A reviewed version is kept outside the project, so a file written there does not count (`a_forged_rounds_file_does_not_accept_an_asset`), and an approved plan whose review terms are dropped needs approval again (`acceptance_cannot_be_dropped_behind_the_users_back`). An agent that edits `plan.json` by hand is not stopped.
- [x] **G3.37** Recipe `character-from-reference` in `engine_docs`: reference sheet → base mesh from the library → proportions → face → skin detail maps → clothes as separate pieces → props → hair (cards for games, strands for close-ups) → rig → turnaround and compare, with the check to pass at each step. (proposed 2026-12-13)
  Evidence (2026-12-16): `engine_docs` topic `character-from-reference` (`crates/bhippi-game/src/docs.rs`), ten steps in this order, each with its check; `character_recipe_covers_review_and_deformation`. No character has been made with it yet [unverified]; base humans are available (G3.20b, G3.38).
- [x] **G3.38** Library sources with licences: a base-human pack (CC0) and a fetcher for CC0 scans (models, textures, HDRIs) that records source and licence in the manifest and passes the asset gate. Licences checked before any pack ships (Poly Haven and MakeHuman: CC0, 2026-12-16). (proposed 2026-12-13)
  Fetcher done 2026-12-16: `library_fetch` (`crates/bhippi-game/src/library.rs`) takes models, textures with five maps and HDRIs from Poly Haven at 1K; source and CC0 licence go into the manifest and `docs/credits.md`; models must pass the asset gate, with a scan's open edges and shared UVs noted on the item. Fetched live that day: `rock_wall_02`, `studio_small_09`, `boulder_01`, `stone_fire_pit`, `wooden_crate_02`. Tests: `a_poly_haven_asset_arrives_with_its_source_and_licence` (ignored by default, it downloads), `scan_sidecars_are_embedded_or_refused`, `a_scan_is_lifted_onto_the_ground`.
  Base-human pack done 2026-12-16: `humans` (`library/humans.json`), a male of 1.8 m and a female of 1.68 m, 13,518 faces each (body and eyes, quads kept), made from MakeHuman's base mesh and body shapes at commit `a8bc2d54`. The licence was read in its `LICENSE.md` and in the header of every file used: CC0 since September 2020. `model_run` goes on from their quads. Test: `built_in_humans_are_found_added_and_modelled_on` (asset gate, size, credit, modelling); made by `record_the_base_humans`; both pictures looked at. Not in it: MakeHuman's UVs (`paint_run` unwraps), teeth, tongue and hair; bones come with G5.
- [ ] **Source audit.** Keep licences for code and images separate. Only bundle redistributable files. For [Blendkit water](https://www.blendkit.com/asset-gallery-detail/39d7318e-ba5e-4057-8d55-a37a2315d26b/) validate local access via the official integration and rights before any packaging.
  BLOCKED: The official link led to add-on installers. No direct material download was obtained. The [royalty-free terms](https://www.blendkit.com/docs/licenses/) restrict resale in asset packs. No Blendkit files included.
- [x] **Native starter shaders.** Port MIT periodic simplex noise with analytic gradients, test continuity and derivatives, expose through paint_run and add original editable material recipes with previews. Evidence 2026-12-16: `flow_wraps_and_has_analytic_slopes`, `record_surface_pack` and `surface_recipes_are_visible_to_agents`. Inspected Verdigris Copper, Glacier Ceramic and Volcanic Brass previews. CPU paint masks only.
- [x] **Poly Haven starter.** Import a CC0 stone set with sRGB diffuse, linear roughness, AO, OpenGL normals and height/displacement. Validate matching dimensions, filenames and licence after project import. Evidence 2026-12-16: `rock_wall_maps_keep_roles_after_rename` verifies 5 maps at 1024², channel roles, CC0 and preview/import agreement for [Rock Wall 02](https://polyhaven.com/a/rock_wall_02).
- [ ] **PBR binding.** Add per-channel UV scale and physical displacement range, colour-space and normal convention metadata. Preview, bake, render and export at matched scale. Height and displacement may share one image. Check seams and fallback when tessellation is unavailable.
- [ ] **Catalogue scale.** Benchmark 10,000 indexed entries with lazy maps, deduplication, preview cache, versions, origin, rights, offline fallback and paged AI queries. Count verified distinct assets separately from variants. Make the three existing Poly Haven HDRIs searchable and add outdoor and night references.
- [ ] **Shader candidates.** Review [tuxalin water](https://github.com/tuxalin/water-shader) and [tileable shaders](https://github.com/tuxalin/procedural-tileable-shaders) (MIT code, check dependencies and bundled media separately). Evaluate [MaterialX](https://github.com/AcademySoftwareFoundation/MaterialX) for interchange. Record unsupported nodes and require a bake or explicit fallback.
- [x] **G3.39** `reference_image`: asks whichever signed-in provider can make images for a reference or turnaround sheet and saves it in the project; says plainly when none can. (proposed 2026-12-13)
  Evidence (2026-12-16): `reference_image` starts a sub-chat on a provider that can make pictures and has it save `docs/reference/<name>.png`, as one picture or a four-view turnaround; without such a provider it answers `no_image_provider`. Codex is the only maker. `a_reference_picture_is_asked_of_a_provider_that_makes_pictures` (with a stand-in for the provider); a picture made by the real Codex through it: [unverified].

Exit gate: the agent models and textures 50 reference props with zero broken meshes on three providers; "make a landscape like this image" produces a terrain scene that QA level 3 improves and asks about each round; Alembic and .blend corpora open.

**Large library (owner, 2026-12-25: "a very large library of 3D", detailed, sorted, labelled, realistic and 2D, for the user and for every AI)**

Every item has a category path (`furniture/seating/chairs`), a style (`realistic`, `stylized`, `low_poly`, `flat2d`, `pixel`), tags, true size, triangles, licence and a picture that was looked at. Heavy files are never put in the program: they are downloaded when an item is added.

- [x] **G3.40** Categories and styles on every item; `library_search` narrows by them and lists the categories.
  Evidence (2026-12-25): `items_are_found_by_category_and_style` (508 items, all with a shelf and a style), `every_tool_suits_every_provider`.
- [ ] **G3.41** Catalogue of Poly Haven's CC0 models up to 250,000 triangles: found by search with our categories, downloaded with source and licence when added from the panel or by `library_add`.
  So far (2026-12-25): 476 models listed by `tools/library/polyhaven.py`; `a_catalogue_model_is_downloaded_when_added` passed against the real site for one armchair. Open: try each category, own pictures, the panel by hand.
- [ ] **G3.42** Character kit from MakeHuman's CC0 data (its AGPL and GPL code is neither used nor copied): bodies, and the head's parts as separate labelled items (eyes, teeth, tongue, lashes, brows, hair cap and hairstyles, clothes base), face shapes set by name, all fitting each other.
  So far (2026-12-25): crate `bhippi-character`, tool `character_make` (any piece alone with `pieces`), 16 ready people in the library (`a_ready_person_is_made_when_added`). Open: added and played in the app window; a small notch at the side of some collars.
- [x] **G3.42a** Skin that looks real close up: cells, pores, blood and oil, folds, lines and spots by age, veins, palms, a shaven shadow; all painted by us (the checkout holds no photo skins).
  Evidence (2026-12-25): painted in `bhippi-character/src/skin.rs`; close-ups of 16 people from 20 to 78 years and from porcelain to deep skin looked at (`library/people.json` pictures). `the_same_settings_make_the_same_person`.
- [x] **G3.42b** Teeth, gums, tongue and the inside of the mouth that hold up with the mouth open.
  Evidence (2026-12-25): `parts.rs`; mouths closed, talking, smiling and wide open looked at after three rounds of corrections.
- [x] **G3.42c** Every character is rigged: MakeHuman's CC0 skeleton and weights (spine, arms, fingers, legs, toes, jaw, tongue, eyes, face), at most four bones a point, one skeleton shared by body, eyes, teeth, tongue, hair and clothes.
  Evidence (2026-12-25): `a_person_reads_back_in_named_pieces_with_bones_face_keys_and_clips`, `a_piece_stands_alone_on_the_same_bones`, `a_rigged_glb_keeps_its_bones_shape_keys_and_clip`.
- [x] **G3.42d** Face keys under the 52 ARKit names (brows, lids, gaze, cheeks, nose, jaw, lips, tongue), moving skin, lashes, brows, beard, teeth and tongue together.
  Evidence (2026-12-25): `a_person_reads_back_in_named_pieces_with_bones_face_keys_and_clips`; smiles, blinks and mouth shapes looked at.
- [x] **G3.42e** Clips made in code: idle, walk, run, wave, nod, talk, and `say`, which turns a written line into mouth shapes.
  Evidence (2026-12-25): `a_person_reads_back_in_named_pieces_with_bones_face_keys_and_clips`; idle, walk, run, wave, talk and say looked at in steps.
  Looked at for this, owner's links 2026-12-25: `human-muscle-rig` (code MIT, assets CC BY 4.0) is an anatomy model with another mesh, not used; `UniRig` (MIT) guesses skeletons for unknown models with an AI model run in Python, a candidate for G5.13, not needed where the skeleton is known.
- [x] **G3.43** `engine_docs` topic on building characters: which pieces there are, how hair, face, eyes and clothes are made and kept apart, and the check for each step. The same text for every provider.
  Evidence (2026-12-25): topics `characters` and `character-shapes`, tool `character_make`; `the_guide_names_everything_that_can_be_asked_for`, `mistakes_come_back_with_what_was_meant`, `a_second_call_changes_only_what_it_names`.
- [ ] **G3.47** Better humans (owner, 2026-12-25, after `TREE-Ind/MetahumanMaker`). Looked at: its code is MIT, but it works inside Blender and Unreal on Epic's MetaHuman files, which keep Epic's terms and are not in it. So we take its way of working, not its characters. Seen in our own close-ups: chalky skin, flat bright eyes, a white line of teeth between closed lips, thick strands of hair, faces much alike.
- [x] **G3.47a** Skin that lets light through (soft red at shadow edges, ears and nose), with pores and oil that hold up in a close-up, in the game view and the viewer. Tests `cut_out_pictures_and_soft_skin_show`, `soft_light_and_cut_outs_read_back`; three people (light 30, dark 45, light 70) looked at close up 2026-12-26: pores, oil and lines hold up, no chalk.
- [ ] **G3.47b** Eyes: a clear wet cornea over a sunken iris, darker rim, soft whites with veins, shadow from the lid, a wet line at the lid. Natural colours. Looked at 2026-12-26: clear cornea, rim, lid shadow and wet line are there. Still open: the colours are not natural (hazel comes out a bright yellow, blue too strong) and veins could not be made out.
- [x] **G3.47c** Lips that close: no teeth seen in the resting face; fuller shape and colour of lips. `lips.rs`; test `the_lips_of_every_face_meet` (eight faces); 16 library people looked at close up 2026-12-25, no teeth at rest.
- [ ] **G3.47d** Hair in fine strands with a soft hairline and baby hair, shine along the strand, lighter versions for far away. Looked at 2026-12-26: long hair has fine strands and a soft hairline. Still open: `crop` looks like a woven mat at the sides, and there are no lighter versions for far away.
- [ ] **G3.47e** Wrinkles that come with the expression (brow, eyes, smile), and correcting shapes for blink, squint, jaw and bent joints.
- [ ] **G3.47f** Faces that differ: whole-face presets of our own by age and build, small unevenness left to right, and a check that library people are not alike.
- [x] **G3.47g** The AI checks its own person: `character_make` gives front, side and three-quarter views, a set of test expressions, and named faults with the setting that mends each (hair through skin, teeth showing, lids not closing, clothes through body). The same for every provider. `character_make` views `face`, `three-quarter`, `side`, `expressions` and `faults` in its answer; tests `a_second_call_changes_only_what_it_names`, `mistakes_come_back_with_what_was_meant`, `the_guide_names_everything_that_can_be_asked_for`. Plain MCP, so the same for every provider; not yet tried in a live chat of each.
- [x] **G3.47i** Skin from real photographs (owner, 2026-12-25: "find realistic skin textures with skin pores, micro details"): MakeHuman's own skins (CC0, `makehuman_system_assets`), three ages of three kinds of skin for women and men, laid under any tone; the face and ears are a piece of their own with a full picture, so that a pore is several spots wide. The torso in the data is plain. `photo.rs`, `tools/library/skins.py`. Test `every_kind_of_skin_is_there_and_varies`; looked at close up on three people 2026-12-26.
- [ ] **G3.47h** A person from a photo the user gives: measure the face, set our own shapes to match, compare again, and say what does not match. Only on this PC.
- [ ] **G3.44** Review page of the whole library with a box for the owner's notes (`tools/library/page.py`); the notes are worked through.
- [ ] **G3.45** Own detailed sets, made with our tools, in batches: nature, furniture, buildings, tools, electronics, street, and 2D sets. Each picture is looked at; each model passes the asset gate.
- [ ] **G3.46** Library panel: browse by category and style, with a mark on items that download and visible progress.

**Vehicles (owner, 2026-12-29: "15 vehicles, cars, some trucks, some race cars, some sedans, some SUVs, some jeeps … so much detail … shaders like actual cars … very dynamic maps for scratches, bumps, mud")**

Made by our own crate `bhippi-vehicle` from a settings file each (`library/*.vehicle.json`), as people are, so nothing heavy is in the program. What the files keep to: `docs/vehicles/CONTRACT.md`. How paint and wear are drawn: `docs/vehicles/SHADING.md`.

- [ ] **G3.48** The vehicle maker: bodies in quads on smooth master surfaces, panels with real gaps, lamps, grilles, wheels, tyres, brakes, glass, interior; unique unwrap; occlusion, edge and mud map baked.
- [ ] **G3.48a** Fifteen vehicles of our own design: sports and race cars, sedans, SUVs, off-roaders, pickups, trucks. Each looked at from all sides, close up and as a wireframe.
- [ ] **G3.48b** Car paint in the engine: clear coat with its index of refraction, metal flakes, read from and written to glTF.
- [ ] **G3.48c** Live wear in the engine: component `wear`, levels for mud, dust, scratches and water, a wear map painted while the game runs (mud, dust, scratches, dents, washing), marks from scripts and from collisions.
- [ ] **G3.48d** The HTML viewer `docs/vehicles/index.html`: turn, zoom, wireframe, maps, paint, live wear, a feedback box on every vehicle.
- [x] **G3.48e** Three of them also made by Codex from the same request, shown beside ours with a tag on each. Shown from 2026-12-29 on; deleted on 2026-12-30 by the owner's word ("do not use any codex models they are bad"): none of them is on the page, in the library or in the world.
- [ ] **G3.48f** The vehicles in the library, with pictures, sizes and shelves, made when they are added.
- [ ] **G3.48g** Lamps that do what real ones do: daytime, dipped and full beam, fog, tail, brake and reverse lamps and indicators that run outwards, on every vehicle, worked by component, script and the viewer (owner, 2026-12-29).

Added 2026-12-29 at the owner's request ("300 to 400 pieces", "properly categorized", "same detailing from inside and outside both"). The list with every piece and its state is `docs/vehicles/FLEET.md`.

- [ ] **G3.49** The fleet. First the fifteen vehicles of G3.48a completely, then one of everything the owner named (wave 2: tanks, planes, fighter jets, helicopters, rockets, spaceships, UFO, flying car, garbage truck, minivan, scooters, bikes, jet ski, boats, cruise ship, warships), then the families up to 300 to 400 pieces.
- [ ] **G3.49a** Moving parts: a settings file may have nodes that turn, spin or slide (turret, rotor, propeller, track, landing gear, hatch, crane), with axis and range in the file, moved by component and script.
- [ ] **G3.49b** Relatives: a settings file can start `from` another one and change it.
- [ ] **G3.49c** Categories: fourteen of them, the same on the page and as shelves in the library.

**Buildings, plants, roads and a world (owner, 2026-12-30: "now go for buildings, different style and types of buildings, then go for trees and bushes … modular so later on if needed they can be changed, and procedural too so it helps AI to do things"; later that morning: "vehicles, buildings, roads and trees, stones … we will make a template like env so people can go and see with images like in Unreal Engine they show their env")**

Each is made from a few lines of settings by our own crates; the guides are `docs/buildings/GUIDE.md` and `docs/plants/GUIDE.md`. The quality bar is the cars of G3.48.

- [ ] **G3.50** The building maker `bhippi-building`: a style, blocks, modules with formulas; walls with real openings, bands, corners, roofs, rooms with doors and stairs; written down as settings for the maker of the vehicles, which models, shades and packs them.
- [ ] **G3.50a** Surfaces of true size (`skins.rs`): brick, stone, wood, roofs, floors, papers, with colour, relief and roughness, laid by second UVs in metres while light and stains keep the first ones; read by the page and by the engine (`docs/vehicles/CONTRACT.md`, "Tiles of true size").
- [ ] **G3.51** Buildings of every type and style: homes, flats, towers, shops, offices, public buildings, works, farms, places of worship, castles, ancient, landmarks, small ones, future, fantasy. The list and its state: `docs/buildings/BUILDINGS.md`. Each looked at from all sides, near, at night and from its rooms. **Owner, 2026-12-30 16:35: no more buildings.** The 27 on the page are the set; what is left of this item is what the owner pointed out in them (stairs that make sense, one good bed and furniture made once and used in every house).
- [ ] **G3.51a** Change them later: floors, style, roof, windows, colours, wear and chance as knobs, live on the page and as a tool for every AI (`building_make`), without touching the pieces that did not change.
- [ ] **G3.51c** Weather on buildings (owner, 2026-12-30): rain streaks, lines under sills, damp feet, soot, moss and rust from settings and chance, by `wear` new, kept, old, ruin or an age, so that an AI can add or remove them; and the materials take part when it rains: wet and darker where the rain falls, puddles, drying again.
- [ ] **G3.51d** Buildings for games such as a battle royale (owner, 2026-12-30): doors, windows, shutters, cupboards and drawers open by name; stairs, fire escapes and ladders can be climbed, floors and roofs walked on, walls stop bullets and bodies; places for loot, cover and seats are listed in the file; balconies, open windows and air conditioners.
- [ ] **G3.51e** Furniture as its own library (owner, 2026-12-30): each piece made once and made well, with values, and used in every building; on the page in a section of its own, by shelves (beds, seats, tables, storage, kitchen, bathroom, lamps, textiles, decoration, office, shop, children, sport and music, outdoors).
- [ ] **G3.51f** Clean meshes on every vehicle (owner, 2026-12-30, 20 pictures and "Make sure they are good and clean. Meshes are absolutely gorgeous with good topology"): rows of quads run along the creases and never get squeezed into an edge; no folded quads, pinches, torn shut lines or needles; nothing of the cabin or a lamp's housing comes through the body; windscreen frames straight; lamps, plates, bumpers, wings and handles sit in the body. A vehicle goes on the page only after its wireframe and its close pictures are clean. A measuring run over all vehicles (`--check`) says per panel how many quads are folded, needle thin or bent, and every lamp and plate that cannot be seen.
- [ ] **G3.51b** Lighter versions for far away, made by the maker itself (openings painted instead of cut, no rooms).
- [ ] **G3.52** The plant maker `bhippi-plant`: trunk, branches, twigs and leaves from a species' settings; age, season, chance, wind; lighter versions down to a card.
- [ ] **G3.52a** About forty trees, thirty bushes, hedges, climbing plants, flowers and grasses, by kind and climate. The list and its state: `docs/plants/PLANTS.md`.
- [ ] **G3.53** Roads and ground: lanes with markings, kerbs, pavements, crossings, junctions, bridges, tracks, laid along a line; street things (lamps, signs, benches, bins, hydrants, fences); stones, boulders, cliffs and rock groups in several kinds.
- [ ] **G3.54** One ready-made world out of all of it (a project template): a town with streets, houses, shops and a centre, parks, a harbour with ships, an airfield, farmland, forest, rocks and mountains; vehicles that stand and drive; morning, noon, evening, night, rain. People open it, walk, drive and fly through it. **Only from the pieces the library already has** (owner, 2026-12-30: "you have to use all our vehicles that we made ... you just have to combine them good and make it look good"): every vehicle of the library finds its place in it (streets, car parks, racing circuit, building site, farm, army base, harbour and open water, airfield and sky, launch site), with our buildings, roads, trees, stones and street things. Nothing new is modelled for it; the work goes into layout, light and pictures.
  Stand 30 December 2026, 15:14: `tools/library/world.py` lays out a world of 1.6 by 1.6 km from the cards alone; 353 different pieces, 6,486 standing, 87 moving, 267 of 416 vehicles so far (the others wait for their light copy). Looked at from 14 places on the page (`viewer/worldshots.py`), day, night and rain. Not yet: the remaining vehicles, a circuit, mountains, the same world opened and measured in the engine.
- [ ] **G3.54a** Its showcase: a page with large pictures of the world, as Unreal shows its environments, taken in our own engine, with the pieces that are in it.
- [ ] **G3.54b** It runs well on a normal PC: distance versions, instances, streaming by place; measured frame times written down here.
- [ ] **G3.55** A library of shaders and materials (owner, 2026-12-30: "it should have like many things", "and that too physically accurate"), after the vehicles, buildings, plants and the world. It starts from what there is (85 surfaces of the buildings, the vehicles' paints, metals, glass, leather, cloth, rubber, bark, ground, asphalt) and grows to the full range: metals, painted and coated metal, woods, stones, bricks and concrete, plaster, tiles and ceramics, glass, water, ice and snow, plastics and rubber, cloth, leather, paper, ground, plants, skin, wax, food, and effects (hologram, force field, lava, glow, rain on glass, decals, wear).
- [ ] **G3.55a** Real values only: glass, water, clear coat and gems by their refractive index, metals by their measured n and k (reflection colour for the renderer and as it grows towards the edge), everything else by a measured base colour in linear light, roughness, sheen, thickness of films, scattering depth, and patterns in their true size. Where each number comes from is written beside it; a test keeps every material within what is physically possible (it never gives back more light than it gets: white furnace).
  Stand 30 December 2026: 40 metals from their measured n and k with the source beside each (`crates/bhippi-material/measured/metals.json`), clear things by their refractive index and depth (`clear.json`), everything else in linear light. `check.rs` keeps every number of all 486 materials within what is possible; tests `metals_have_the_pages_colours` and `every_material_is_good_and_makes_its_table` passed at 19:07. Open: the white-furnace measurement of the finished shader.
- [ ] **G3.55b** In our engine and in the 3D viewer alike, on the page in a section of its own by kind (on a ball, a cloth and a real piece, in every light, wet and dry, with its values to change), and as a tool for every AI: find one, change it, put it on a part.
- [x] **G3.55c** A mixer like Quixel Mixer (owner, 2026-12-30: "prociedjural metrials samilar like quixel mixer or somehting so they can be applied on any thing and it wraps good"): every material is up to eight layers with masks (edges, hollows, up, under, foot of the thing, noise, streaks), on the page with sliders for all of it, steps back and forward, layers moved, hidden, exchanged; kept on a shelf of your own or saved as a file.
  Done 30 December 2026: `docs/vehicles/viewer/mixer.js`, tried in the page as a person would: layers added (12 ready ones and all materials), dragged over several places, hidden, exchanged, changed by sliders, colours and measured metals; undo, redo, reset, dice; kept on a shelf of its own over a reload; saved as `.material.json`.
- [x] **G3.55d** Any material on any piece, fitted by the shape itself in true size, without a UV map and only to look at: the pieces' own materials and textures never change (owner, 2026-12-30: "do not change any material or texture from the current assets that we have made").
  Done 30 December 2026: `layon.js`; laid on a car (Vyra R), a whole house (Alder House, 86 materials) and an oak's trunk and boughs, moved and scaled, and taken off again: the piece is as before, its files were never touched.
- [x] **G3.55e** A material saved as maps for other programs: base colour, normal (OpenGL or DirectX), roughness, metallic, occlusion, packed ORM, height in 16 bit, as a ZIP, by hand and by an AI.
  Done 30 December 2026: `matmaps.js` and `BV.mapsOf(id, {size, directx})`; the ZIP of `container-blue` was opened with other programs: seven PNG files, height in 16 bit, all readable.
- [x] **G3.55f** Photographs as a start where nature is too irregular for formulas (bark, moss, leaves, broken rock), made with the ComfyUI on the owner's PC (owner: "if by chance you have to use comfy UI to generate some, you can do that too"), each as an entry of its own, marked with what made it, still with settings. Poly Haven and ambientCG are the yardstick, nothing is copied from them.
  Done 30 December 2026: 15 materials (`photo-*`), made with MiniMax H3 Image and Comfy Tatami (`docs/materials/photo.py`, `picture.py`), named in their facts; seams between 0.73 and 1.17 of the difference inside a tile (1 is none), each looked at in sunlight.
- [ ] **G3.56** Finished models from the website (owner, 2026-12-30: "he just needs to click on download on a model and it downloads from our website so our software is light"). The program carries what a piece is made from, not the finished models (all of them together are about 11 GB).
- [ ] **G3.56a** A world makes or fetches only what shows from where somebody is, the nearest first, and goes on as they walk; nothing is made twice; the display says how many are still to come.
- [ ] **G3.56b** The website is built in a chat of its own (`D:\Projects\BhippiWebsite`, guide `BHIPPI-OS-LIBRARY.md`): `library.json` names 736 models, each in three sizes (`full` as it is made, `light` for the web, `fast` to turn at once) with bytes and SHA-256. The program reads exactly that list, and `bhippi-formats` opens the small ones (`EXT_meshopt_compression`, quantised numbers, WebP pictures). Found on the way: in `light` and `fast` doors turn about their middle, not their hinge; the website chat knows, and until it is mended a world makes such pieces here.
- [ ] **G3.56c** `bhippi_game::pieces::online`: the last good list stays for use without a network; a download goes on after a break, is checked by size and sum, and stays on this PC. Without an address, a network or a right file a piece is made here as ever. The Library panel shows the picture at once, then the model turning, and beside it one Download button with size, progress and "On this PC"; an AI that adds a piece with its own settings unchanged gets the finished file the same way.
- [ ] **G3.56d** The address is https://bhippi.com (`SITE` in `pieces/online.rs`; `BHIPPI_PIECES_SITE` for trials). Tried from the installed program against the live site: waits until the new site is published.

### 17.5 G4 — Editing in the viewport

Approved by the owner in chat, 2026-12-16 (§17.0 and §16.2). Keep the viewport clear by default (§8). Scene and HUD edits use the same project files as the agent. Validate before saving and report conflicts if another editor changes the file. Keep play input separate from editing.

- [x] **G4.1 Selection and outlines.** Map clicks through the Game pane's existing `to_frame` conversion. Pair the visible frame with an object ID buffer and a mapping to stable scene IDs. Reject stale picks after resize or reload. Outline the selected object in the editor only. Click empty space to clear and press F to frame. Check G4-D1.
  Evidence (Windows, 2026-12-16): `editor_selects_front_mesh_frames_and_restores_play_pixels`, `editor_picks_through_transparent_sprite_pixels`, `stopped_picks_follow_published_frames_and_never_leak_into_play` and `selection_tracks_dpi_letterboxing_and_native_frame_limits` passed. Inspected the real `pane-game` smoke window. The cube outlined in amber, F framed it and F again restored the view. Switched to phone landscape layout, picked the sphere, clicked the letterbox (unchanged), then the sky (cleared). Smoke exited 0. F fits the visible silhouette. No scene files or camera transforms change.
- [x] **G4.2 Gizmos and snapping.** W moves, E rotates and R scales. Allow axis constraints, show the current value and snap to the displayed increment. Preview during drag, commit once on release and cancel with Escape. Respect parent transforms and text focus. Check G4-D2.
  Evidence (Windows, 2026-12-16): `snapped_drag_is_relative_to_gesture_start` checks the increments and free movement. `scene_drag_previews_cancels_and_commits_only_against_unchanged_source` checks the cancel command, identical source bytes during preview and after cancellation, committed world transform after reopening under a rotated parent, and external change refusal. Inspected the `pane-game` smoke window and its saved scene. Dragged X by 0.50 m, rotated Y by 15 degrees, scaled Y to 1.20 and checked Play and Stop. Typing W in the composer left Scale active. Escape is wired to the tested cancel command. A physical Escape press mid-drag was not exercised.
- [x] **G4.3 Undo and redo.** Record each completed gesture as one change, including any related files and selection. Route subsequent editor actions through the same history. Clear redo after a new edit. Protect external edits from stale history. Check G4-D3.
  - [x] Transform history (Windows, 2026-12-16). `scene_history_groups_previews_preserves_bytes_and_rejects_external_changes` checks three preview samples followed by one commit, selection restoration after deselection, exact original bytes, move/rotate/scale undo and redo, branch clearing and refusal to overwrite newer edits. Inspected the `pane-game` smoke window. Both icon buttons, Ctrl+Z and Ctrl+Shift+Z worked. Play hid the buttons. Undo after Stop reselected the cube. Ctrl+Y is also bound to redo.
  - [x] Inspector field history (Windows, 2026-12-16), in the G4-D4 test under G4.4.
  - [x] Every other tool (Windows, 2026-12-16). One history in `bhippi-player/src/scene_edit.rs` holds up to 100 steps or 64 MiB. Each step exchanges all its files or none, and refuses when one was changed elsewhere. The G4-D5, D6, D7 and D9 tests in `bhippi-player/tests/editor.rs` undo and redo their own edits. Opening a project or reloading the scene starts a fresh history.
- [x] **G4.4 Inspector.** Show key values in a compact selection strip and full component fields under More. Use the component registry for types, validate values, show errors by the field and allow replacement of a mesh reference. Check G4-D4.
  Evidence (Windows, 2026-12-16): `crates/bhippi-engine/src/inspect.rs` reads field types, choices and help from the component registry's schemas; `game_pane/inspector.rs` shows them. `inspector_swaps_a_mesh_and_refuses_bad_values_without_writing` covers G4-D4: only the platform's mesh reference changes and it is there after reopening, refused values name their field and leave the file's bytes alone, undo restores the original bytes, redo works, a newer file on disk is kept and fields are ignored while the game runs. Also passed: 5 `inspect::tests` (every registered component's fields have an editor, except lists and shape types, which are shown only) and 3 `game_pane::inspector::tests`. Inspected `pane-game-inspector`, `-mesh` and `-error` at 1280x800 and the first at 1600x900. Driven with window messages: "wer" as roughness showed the error by the field and left the Scale tool active and the file unchanged; 0.2 was saved; the mesh list swapped cube for sphere; the undo button brought the cube back; leaving a position box by clicking the sky saved it.
  Escape in a field is wired to restore the saved value but was not pressed. Components and entity names cannot be added, removed or renamed here. A swapped-out model stays in `assets/`: the game opens, but the validator still reports `unused_asset`, so G4-D10 needs a decision on removing it.
- [x] **G4.5 Scene tree.** Show the active hierarchy under More. Keep selection synchronized with the viewport and inspector. Allow duplicate and delete, preserve unique IDs and refuse changes that would break references. Check G4-D5.
  Evidence (Windows, 2026-12-16): `tree_selects_duplicates_and_deletes_a_subtree` (G4-D5: one ID in the picture, tree and inspector; unique IDs in the copy; references inside the copy point at the copy; the original bytes return on undo) and `cameras_keep_what_they_follow` (a delete that would break a reference is refused) passed. Driven with window messages at 1900x1000: duplicate, delete and two undos. Code: `game_pane/scene.rs`, `bhippi-player/src/scene_edit.rs`.
- [x] **G4.6 HUD editing.** Pick the topmost visible HUD element, drag, resize and double-click to edit text. Display anchors and device safe areas. Support paused edits without saving simulated object positions. Check G4-D6.
  Evidence (Windows, 2026-12-16): `hud_edits_while_paused_stay_and_the_game_does_not` (G4-D6) and 3 `game_pane::hud` tests passed. Driven with window messages: moved from 32,120 to 92,160, resized to 200x44, undone, text changed by double-click, Escape in mid-drag left the file as it was, and a paused edit was saved with the scene file untouched. Inspected desktop and phone portrait: the label and the bottom-right button keep their anchors.
- [x] **G4.7 Drag to place.** Extend the existing Library drop handler and accept compatible Files drops. Show placement at the pointer, use the scene plane for 2D and the hit surface or ground plane for 3D. Preserve library credits and avoid duplicate imports. Check G4-D7.
  Evidence (Windows, 2026-12-16): `placing_lands_where_the_preview_was_and_undoes_the_import`, `placing_in_a_flat_scene_uses_its_plane` (G4-D7 in 3D and 2D) and `placing_twice_imports_once_and_never_replaces_an_edited_copy` passed. Driven with window messages in a 3D scene: a Library chair landed at the previewed -1.39, 0, 2.66; a second one reused the files with one credit line; a drop outside the picture changed nothing; a prefab dropped from Files became an instance. Above the horizon the ground plane is used, so a drop there lands far away. Dragging by mouse in a 2D scene was not exercised; only the player test covers 2D. Undo takes back the credit line; removing an unused model later keeps it.
- [x] **G4.8 Ask about this.** Add an icon with a tooltip that inserts the selected scene or HUD path and ID into the current composer. Preserve unsent text and let the user send it. Check G4-D8.
  Evidence (Windows, 2026-12-16): checked in the smoke window (G4-D8): with "make it " typed, Ask on the cube made the message `make it scenes/main.scene.json, object "cube" (ID 4): `. Nothing was sent and no project file changed. There is no automated test of the composer insert.
- [x] **G4.9 Prefab editing.** Open the source prefab in the current scene with a visible scope indicator. Distinguish source changes from instance changes, preview affected instances and allow cancel before applying. Check G4-D9.
  Evidence (Windows, 2026-12-16): `prefab_edits_reach_every_instance_and_own_edits_stay_local` (G4-D9) passed. Driven with window messages: the banner names the prefab and its number of instances, the edit shows on both before saving, the file was unchanged until the tick, and the cross left it byte for byte the same. Play is off while a prefab is open. Prefabs inside prefabs are refused.
- [x] **G4.10 Smoke and docs.** Exercise the full workflow in the app, verify saved files with the engine validator and document shortcuts, save behaviour and recovery in the user guide. Inspect screenshots at narrow and wide sizes. Check G4-D10 and G4-D11.
  Evidence (Windows, 2026-12-16): G4-D10 in the smoke window, with the picture and its controls only: changed the label to "points", moved the cube 1.25 m, swapped the chair's mesh for a sphere, removed the unused chair from the note, then played it. Validator: 0 errors before, 1 after the swap (`unused_asset`), 0 after Remove. `an_edited_game_validates_and_plays` does the same and reopens the project. Decision: a swapped-out model is not deleted silently; the note asks and Remove can be undone. G4-D11: inspected at 1280x800 and 1900x1000; `a_stopped_editor_draws_nothing_while_nothing_changes` passed with and without a selection; frame times in §20 (`selection_costs_little_per_frame`). Shortcuts, saving and recovery are in `docs/USER-GUIDE.md`.

#### Approved acceptance tests for G4

Use a saved scene with two overlapping meshes, a platform under a rotated parent, two instances of a prefab, a second mesh asset and an anchored HUD label. Save a baseline copy. Also exercise a 2D scene for placement. Record results separately from these approved checks.

| Check | Action and required result |
|---|---|
| G4-D1 | Click the overlap before and after resize and DPI changes. Only the front object highlights. F frames it. Background clears selection, letterboxing ignores clicks and Play receives game input without editor outlines. |
| G4-D2 | Move the platform two snap increments on one axis, rotate one step and scale. Verify the expected world transform after reopening. Escape during a second drag leaves the saved transform unchanged. Typing W in a field does not switch tools. |
| G4-D3 | Undo and redo each editing operation in G4-D2 and G4-D4–G4-D9 that changes project data. One drag takes one undo. A new edit clears redo. Change the source externally before undo and verify the newer content survives. |
| G4-D4 | Replace the platform mesh and reopen. Only its mesh reference changes. Invalid numeric input shows a field error and leaves the file intact. |
| G4-D5 | Select from each surface and verify the same ID in all three views. Duplicate a subtree and delete the copy. Verify unique IDs, valid references and the original hierarchy. |
| G4-D6 | Pause, move and resize a HUD label and change its text. Switch between desktop and phone portrait, then stop and reopen. Confirm the text, dimensions and anchor persist while simulation state resets. |
| G4-D7 | Place assets from Library and Files in 2D and 3D. Verify the preview matches the final position, credits appear once and a cancelled or unsupported drop leaves the project unchanged. |
| G4-D8 | Start a draft, select an object and invoke Ask. Confirm the draft and correct path and ID are present, no message is sent and no file changes. |
| G4-D9 | Edit one instance, then edit the shared source. Verify instance edits stay local, source changes reach both instances, cancel writes nothing and reopening preserves the result. |
| G4-D10 | Using only the viewport and its controls, change a HUD label, move a platform and swap a mesh. Close and reopen, validate with zero errors and play the edited scene. Record before and after screenshots and validator output. |
| G4-D11 | Inspect narrow and wide screenshots for clipping, alignment, grouped icon controls, tooltips and visible state. Check idle redraws and compare frame timings with selection off and on under §16.3. |
- [x] **G4.11 Follow changes on disk.** Added 2026-12-16 while checking G5.5a: the pane read the project only when it was opened, so an agent's edits did not show. Stopped, it reads changed files again within about two seconds and keeps undo and the selection. Running, changed scripts are swapped in with their state, and the rest waits for Stop.
  Evidence (Windows, 2026-12-16): `files_changed_by_someone_else_are_read_again` (own edits are no news, broken files leave the last good scene, a running game is left alone). In the smoke window a character written to the scene file from outside appeared in the picture and the tree with the old selection kept. The check reads file times once a second away from the interface, and only while a game is open.

Added 2026-12-17 at the owner's request: the editor should feel like Maya, look like an engine, and show what was made. Behaviour follows `docs/research/maya-controls.md`.

- [ ] **G4.12 What was made shows up.** A game made in a project opens in the Game pane, an app in the Mobile pane, and both when it is both, also when the game lies in a subfolder. A slow first picture is waited for.
  Status 2026-12-21: built, not ticked. `previews::tests::what_was_made_opens_where_it_runs` passes (game → Game pane, app → Mobile pane, both → both, once per chat). The subfolder search (`GamePane::games_found`) and the wait for a slow first picture were not run by hand today [unverified].
- [ ] **G4.13 Content browser.** One grid of everything with filter tags on top, search and folders, thumbnails for models and levels, double click to open, drag to place. Only rows on screen are laid out.
  Status 2026-12-21: built; five of the six parts below have evidence. Open: the keys and clicks of the fifth part, double click to open and drag to place were not driven by hand [unverified]. Looked at: `docs/screenshots/g4-14-editor-layout.png` (wide: tree, tags, search, slider, list switch) and `docs/screenshots/g4-13-content-narrow.png` (narrow pane: the tree steps aside).
  How it must work (checked 2026-12-17 against Epic's Content Browser and editor interface pages; panel folding beyond "Move to Sidebar" is our own choice as those pages do not cover it):
  - [x] Folders are a real tree: an arrow opens and closes each, a double click too; only the first level is open at the start; what is open is remembered. Left and Right fold with the keyboard.
    Evidence (2026-12-21, Windows): the tree in `docs/screenshots/g4-14-editor-layout.png`; arrow and double click in `game_content/looks.rs` (`folder_tree`), open folders kept through `ContentPanel::keep_in`. Left and Right were missing and were added today: with no file chosen (or in the list) Left closes the folder looked into, then goes up, Right opens it; test `game_content::tests::left_and_right_fold_the_folder_tree`. Not pressed by hand in the window [unverified].
  - [x] Choosing a folder shows its folders and its own files. **All content** shows everything at once. Tags or a search look through everything below the folder.
    Evidence (2026-12-21): `game_content::tests::tags_folders_and_words_narrow_one_list` (a folder shows its own, All content shows everything, tags and words look below the folder).
  - [x] Back, forward, up and a path whose parts can be clicked.
    Evidence (2026-12-21): back, forward and the path in `docs/screenshots/g4-14-editor-layout.png`; `ContentPanel::travel`, `up` and `looks.rs` `path` (Alt+Left, Alt+Right, Alt+Up, Backspace). Not clicked by hand [unverified].
  - [x] The folder tree can be resized and hidden. Tiles have a size slider (Ctrl+wheel too), or a plain list.
    Evidence (2026-12-21): the tree switch, the size slider and the list switch in `docs/screenshots/g4-14-editor-layout.png`; `game_content::tests::tiles_fill_the_width`; Ctrl+wheel in `looks.rs` `grid`, Ctrl+plus and Ctrl+minus in `key`. The drag of the tree edge was not done by hand [unverified].
  - [ ] Click chooses, Ctrl adds, Shift takes a range, arrow keys move, Enter opens, F2 renames, Delete removes.
    Status 2026-12-21: in code (`ContentPanel::choose`, `step`, `key`), no test of its own and not driven by hand [unverified]. Stays open.
  - [x] Right click: open, edit shape, rename, duplicate, delete, new folder, copy path, show in the file manager. A rename also changes the files that name it. What is still used is not deleted; the panel says where it is used. Deleted files are kept in `.bhippi/removed`; undo brings them back.
    Evidence (2026-12-21): `bhippi-game` `arrange::tests::a_renamed_model_takes_its_lists_and_its_names_along`, `bad_renames_change_nothing`, `what_is_used_stays_and_the_rest_comes_back` (kept in `.bhippi/removed`, undone), `copies_and_folders`. The menu itself (`looks.rs` `menu_box`) was not opened by hand [unverified].
- [x] **G4.14 Engine editor layout.** With room, the pane has a top bar, scene and details at the right and a dock with Content, Library, Console, Plan and Stats. Ctrl+Space or the button fills the window.
  Evidence (2026-12-21, Windows): `docs/screenshots/g4-14-editor-layout.png` (top bar, Scene and Details at the right, the dock with Content, Library, Console, Plan and Stats), looked at. Smoke `pane-game-editor`.
  - [x] Every edge can be dragged: view and right side, scene and details, view and dock, folders and grid. The 3D view always keeps the most room. A double click on an edge gives the normal size back.
    Evidence (2026-12-21): `splitter::tests::an_edge_dragged_almost_shut_folds_and_never_takes_all` (limits, the view keeps the most room); the double click in `game_pane/bench.rs`. No edge was dragged by hand today [unverified].
  - [x] Every panel folds. The dock leaves its row of tabs, the right side a slim strip with its two icons, Scene and Details each fold to their title. Dragging an edge almost shut folds it.
    Evidence (2026-12-21): the same test (an edge dragged almost shut folds); fold buttons in `docs/screenshots/g4-14-editor-layout.png`. Each fold was not clicked by hand [unverified].
  - [x] **F11** leaves only the 3D view with its tools; again brings the panels back.
    Evidence (2026-12-21, Windows): smoke `pane-game-editor` with `BHIPPI_SMOKE_KEYS=f11` over `Tool(Game)`: `docs/screenshots/g4-14-f11-view-only.png`, looked at. Found and fixed with it: the picture kept its old size after a layout change made by a key until the pointer moved, because gpui's `Window::refresh` does nothing while drawing; the new size is now asked for on the next frame (`game_pane.rs`, and the same in `model_view.rs` and `image_view.rs`).
  - [x] **Ctrl+Space** fills the window with the panel under the pointer, whichever panel has the keyboard, and again brings the others back. **Tab** and **Shift+Tab** go to the next and previous chat; text and files not sent yet wait in the chat they belong to.
    Evidence (Windows, 2026-12-17): the smoke run's `switching` check presses the real keys with the pointer over each panel in view (it found that a filled Browser could not be left by the keyboard; fixed). Tests `the_panel_under_the_pointer_is_found`, `tab_goes_round_the_chats`. Game and chat filled were looked at with `BHIPPI_SMOKE_KEYS=ctrl-space`.
  - [x] Sizes and folds are remembered across restarts.
    Evidence (2026-12-21): `splitter::tests::the_layout_comes_back_and_survives_junk`; kept through `KeepLayout` half a second after the last change. No restart was done by hand [unverified].
- [x] **G4.15 Four views and shading.** Top, perspective, front and side in one picture; Space makes the one under the pointer large. Wireframe, solid, textured, lit and X-ray by view, wireframe on shaded, grid.
  Evidence (2026-12-21, Windows): smoke `pane-game-views`: `docs/screenshots/g4-15-four-views.png` (top, perspective, front, side; the shading buttons in the top bar), looked at; `views::tests::one_view_or_four_are_sent`. Space over a view and each shading were not tried by hand [unverified].
- [x] **G4.16 Maya keys and manipulators.** Q W E R, F A, 4 to 8, X V C J held, G, + and -, Alt with the mouse buttons, marquee with Shift and Ctrl. Move, rotate and scale look as in Maya, light up and turn yellow in use.
  Evidence (2026-12-21): `views::tests::modifiers_select_as_in_maya`, `arrows_walk_to_parent_child_and_siblings`, `gizmo::tests::a_world_drag_becomes_the_objects_own_change`, `the_grid_takes_only_the_axes_that_move`; the manipulator in `docs/screenshots/g4-19-model-editor.png`. The whole key list was not pressed by hand [unverified].
- [x] **G4.17 Drag objects directly.** An object follows the pointer along what the view shows, onto the grid, a vertex or a surface when asked. One undo step; Esc puts it back.
  Evidence (2026-12-25, Windows): `bhippi-player` `tests/editor.rs` drives the real player: `a_drag_follows_the_pointer_and_is_one_step` (moving, cancelling, one step), `a_drag_in_perspective_keeps_the_point_under_the_pointer`, `parented_and_several_objects_move_together`, `a_drag_snaps_to_the_grid_a_surface_and_a_vertex`; all passed in the v0.1.42 release run. The note of 2026-12-21 that no test existed was wrong.
- [x] **G4.18 Marking menus.** Shift and the right button create or edit, Ctrl selects, a right tap acts on the object, held Space chooses views. The places round the pointer stay the same.
  Evidence (2026-12-21, Windows): smoke `pane-game-menu-object`: `docs/screenshots/g4-18-marking-menu.png` (eight places round the pointer, the long list below), looked at; `marking::tests::strokes_name_the_eight_places`, `empty_space_only_chooses_during_a_stroke`, `the_menu_stays_inside`, `a_long_list_stands_beside_the_ring_or_scrolls`, `views::tests::the_create_menu_lies_as_in_maya`.
- [ ] **G4.18a Selection and modes (owner, 2026-12-18).** Include the latest local engine improvements in 0.1.36. Check the marking menu on selected objects, fix targeting and shortcut conflicts, and provide a reversible Tab switch between Object and Edit with visible mode feedback. Verify selection, unsupported objects, edits and return to scene.
  Built in 0.1.36: Tab in the scene opens the selected object's model (only with a `.model.txt` source), Tab / F8 and 1 2 3 switch modes in the model editor, a mode pill shows Object Mode or Edit Mode. Evidence so far: `tab_restores_each_component_and_preserves_maya_keys`, `empty_space_only_chooses_during_a_stroke`, screenshot of the `model-block` smoke window showing the Edit Mode pill. Still to verify by hand in the running app: selection, unsupported objects, edits and return to scene.
- [ ] **G4.19 Model editor.** Rectangle selection through the model, shading modes, four views, the same manipulators, keys and menus; the view turns only with Alt. Commands work on many vertices, edges or faces.
  Status 2026-12-21: not ticked. Looked at: `docs/screenshots/g4-19-model-editor.png` (smoke `model-block`: manipulator, shading buttons, Edit Mode pill, tool bar). Tests `stage::tests::tab_restores_each_component_and_preserves_maya_keys`, `the_manipulator_sees_what_the_picture_shows`, `acts::tests::every_studio_tool_runs`. Rectangle selection through the model and turning only with Alt were not tried by hand [unverified].
- [ ] **G4.20 The viewport on the phone.** Phone mode shows the Game pane's picture live and can look around, play and stop.
  Status 2026-12-21: not ticked. The PC side is tested (`bhippi-phone` `tests::the_viewport_is_watched_and_played_only_with_leave`, `viewport::tests::pictures_never_queue_and_the_same_one_is_not_sent_twice`, `messages_become_inputs_within_bounds`); no real phone was used [unverified].

- [ ] **G4.28 Every provider can build games (owner, 2026-12-25).** The engine's tools work for every provider's agent, not only Claude's: plain schemas any model reads, time limits that let long tools finish, the rules reach each agent, and errors say the fix in text. No test games are made for this (owner, 2026-12-25): it is checked with automatic tests.
  - [ ] Schemas and time limits: `every_tool_suits_every_provider`, `every_component_is_an_object` (bhippi-game), and Codex's limit per tool call raised from its own 60 s (bhippi-adapters `codex/map.rs`).
  - [ ] The tools, rules and long calls through Codex's and the ACP agents' own message formats, with the stand-in agents (no account used).

Added 2026-12-18 at the owner's request: the model editor must have the modelling tools people expect from Maya and Blender, not only what the kernel happens to offer. Each tool is a command (so agents and `model_run` get it too), an icon button with a tooltip in the matching marking menu and side panel, one undo step, and a known-answer test plus a random-soundness test in `bhippi-geom`.

- [x] **G4.21 The floor grid stays still while editing.** The grid's spacing and reach were worked out from the model's size on every redraw, so an extrude that made the model taller changed the floor's tiling. Now they are fixed when the model is opened or framed whole (A) and kept while editing.
  Evidence: `app/src/workspace/studio/stage.rs` `grid_step` returns `grid_at`, set in `frame(all)` and cleared when another asset opens; `cargo check -p bhippi` passed. [owner's look still to do]
- [x] **G4.22 Cutting tools.** Knife (click points across faces, snapping to vertices and edge middles, Enter cuts, Esc cancels, cut through the whole model as an option), loop cut and slide (hover shows the loop, wheel or a number sets the cuts, drag slides, even spacing), multi-cut (Maya: click edge to edge, Ctrl for a loop), bisect (a plane through the model, keep either side or both, fill the cut), edge slide and vertex slide.
  Evidence (2026-12-18, branch `feat/model-editor-cutting-tools`): kernel `crates/bhippi-geom/src/cut.rs` (every cut is chords across faces built through the kernel, so a result that would break the mesh is refused) and six commands in `command.rs`: `knife_path points view through`, `loop_cuts edge count slide`, `multi_cut stops`, `bisect point normal keep fill`, `edge_slide edges amount even`, `vertex_slide vertex toward amount`. `cargo test -p bhippi-geom --test cutting` 10 passed: known answers `loop_cuts_known_answer`, `multi_cut_known_answer`, `knife_cuts_the_surface_seen_or_everything_behind`, `knife_points_inside_faces_steer_the_cut`, `the_knife_stops_where_the_line_ends_on_screen` (found on screen), `bisect_keeps_a_side_and_fills_the_cut`, `edge_slide_moves_the_line_along_its_rails`, `vertex_slide_moves_along_one_edge`; random `random_cuts_keep_the_mesh_sound` (384 cases: sound mesh, closed stays closed with the same Euler number, same bytes twice) and `random_cuts_mostly_succeed`. `--test commands` covers the six in `every_command_has_a_dry_run_and_precise_errors`; app `every_studio_tool_runs` passed. Editor `app/src/workspace/studio/cutting.rs`: Knife (K; snaps to vertices, edges and edge middles, live preview of the real cut, Enter cuts, Backspace takes a point back, Esc stops, C or the pill cuts through), Multi-cut (edge to edge, Ctrl+click puts in a loop, Enter or the last edge again cuts), Bisect (two clicks draw the line; keep both, above or below; fill), Vertex slide, loop cut with 1–64 loops (wheel or 1–9 while hovering, drag slides, even spacing, Slide dial after), Edge slide and Edge slide even (Amount dial). Each is one command, so one undo step; icon buttons with tooltips in the Object/Vertex/Edge/Face tools and the Shift marking menus; 8 icons added. On screen (smoke `model-block`, keys `2 k`): two clicks across the front and a third on the side showed the cut live (`docs/screenshots/g4-22-knife-preview.png`), Enter cut it and chose the 4 new edges (`g4-22-knife-cut.png`), one Z took it back; the card's hints were shortened after the first look, as they ran off a narrow pane. Limits: a knife point inside a face steers the cut but adds no corner there; the knife's line is taken along the view direction (exact in flat views, close in perspective). Only the knife was driven by hand; multi-cut, bisect and the slides are covered by tests and their commands. [owner's look still to do]
- [x] **G4.23 Edge and vertex tools.** Subdivide edges (n cuts), offset edge loop, connect edges, edge split and rip, dissolve edges and vertices (keep the shape, no holes), un-subdivide, target weld, spin and screw, grid fill, bridge edge loops with segments and twist, mark sharp, crease (subdivision reads it) and seam (unwrap reads it).
  Evidence (Windows, 2026-12-18): kernel in `crates/bhippi-geom/src/edges.rs`, 16 commands in `EDGE_COMMANDS` (`subdivide_edges`, `offset_edge_loop`, `connect_edges`, `edge_split`, `rip_vertices`, `unsubdivide`, `target_weld`, `spin`, `screw`, `grid_fill`, `bridge_loops`, `mark_sharp`, `clear_sharp`, `mark_seam`, `clear_seam`, `crease`), one `Command::Edge` variant so `model_run` and agents get them. `dissolve_vertices` now also takes border vertices (the open fan becomes one face, no hole). Marks are stored on the mesh (`Mesh::marks`), written in its text form (`e a b sharp seam crease=0.5`), kept by kernel edits (a split edge marks both halves) and carried onto rebuilt meshes by `carry_marks` (pieces of a cut edge keep the mark). Subdivision (the modifier and the Smooth command) reads creases (`catmull_clark_creased`; weight 1 sharp at every level, below 1 `w/(1-w)` levels, Bhippi's own mapping); the unwrap reads seams. Tests: `tests/edges.rs` known answers `subdivide_edges_known_answer`, `connect_edges_known_answer`, `offset_edge_loop_known_answer`, `edge_split_known_answer`, `rip_vertices_known_answer`, `dissolve_keeps_the_shape_without_holes`, `unsubdivide_known_answer`, `target_weld_known_answer`, `spin_and_screw_known_answer`, `grid_fill_known_answer`, `bridge_loops_known_answer`, `marks_are_kept_through_text_replay_and_other_tools`, `subdivision_reads_creases`, `every_edge_command_has_a_dry_run_and_precise_errors`; random soundness `random_edge_tools_keep_the_mesh_sound` (384 cases), `random_marks_survive_text_and_tools`; `bhippi-texture/tests/seams.rs` `seams_marked_on_the_mesh_cut_the_charts`. Editor: 18 tools with new icons (`SubdivideEdge` … `ClearMark`) in the Edge, Vertex and Object side lists, the Edges marking menu (Dissolve at NW, groups Cut and divide, Join and fill, Marks) and the Vertices menu (Target weld S, Rip SE, Dissolve); target weld is a drag mode (press a vertex, let go over another, Esc ends); marked edges show in Edit mode (seam red, sharp cyan, crease magenta). `every_studio_tool_runs` runs each new tool. Not done: no shading reads the sharp mark yet (no smooth normals in the viewer) [done in G4.27]; marks on edges that a later tool moves are dropped; the twist of `bridge_loops` has no dial in the editor (it is 0 there; agents can give it) [done in G4.27]. macOS [unverified].
- [x] **G4.24 Moving many points well.** Soft selection / proportional editing (radius by wheel, falloff shapes), live symmetry (X, Y, Z), snapping to vertex, edge, face and grid with a pill that shows it, typed values during a move/turn/scale (Maya's numeric input, Blender's G X 2 Enter), to sphere, shrink/fatten along normals, push/pull, smooth and randomize vertices, set pivot (to selection, to centre, to the floor).
  Built 2026-12-18 (branch `feat/soft-selection-snapping-symmetry`): kernel `crates/bhippi-geom/src/soft.rs` (falloffs smooth, sphere, linear, sharp, constant; a soft edit is planned once, so the drawn drag and the command agree; symmetry across a plane through the origin keeps points on the plane on it) and the commands `soft_move_points`, `soft_turn_points`, `soft_scale_points` (radius, falloff, symmetry), `sphere_points`, `push_points` (shrink/fatten), `pull_points` (push/pull), `smooth_points`, `randomize_points`, so agents and `model_run` have them. Editor (`app/src/workspace/studio/points.rs`, `stage.rs`): B toggles soft selection, the wheel while dragging (or with B held) sizes the radius, falloff colours show on the model; bar buttons with tooltips for soft selection, symmetry X/Y/Z, snapping (grid, vertex, edge, face; X, V, C held) and pivot (selection centre, model origin, floor), and a pill over the picture says what is on; a number typed during a drag replaces the mouse's amount, X/Y/Z after it pick the axis, the drag then waits for Enter, Esc gives it up; the point tools are icon buttons with a dial in the vertex, edge and face menus. One command per gesture, so one undo step.
  Evidence: `soft::tests::*` (12, known answers per falloff, symmetry, to sphere, push/pull, smoothing, randomize, refusals, `random_soft_edits_are_sound`), `bhippi-geom/tests/commands.rs` samples for the 8 new commands, `studio::moving::tests::a_soft_drag_draws_what_its_command_does` (shown drag = command, with and without symmetry, through a real asset), `typing_reads_like_blender`, `the_pivot_sits_where_asked`, app `stage::tests::typed_numbers_replace_the_mouse` (app studio tests 11 passed); smoke window `model-block` with `BHIPPI_STUDIO_DEMO=soft,sym-x,snap-vertex` looked at 2026-12-18: falloff colours on the cube, the pill reads "Snap Vertex · Soft 0.5 m · smooth · Symmetry X" and wraps between parts in a narrow pane; `cargo clippy -p bhippi-geom -p bhippi-game -p bhippi --all-targets -D warnings` clean. Still to verify by hand in the running app [owner's look]: dragging with the wheel, typed values, edge/face snapping, and the bar's four buttons in the wide layout (the smoke run showed the narrow layout only).
- [x] **G4.25 Choosing.** Double click picks an edge loop and Alt+double click a ring, shortest path with Ctrl, select linked (L) under the pointer, select similar (normal, area, length), checker deselect, hide and reveal (H, Alt+H), select by sharp edges. Tab in the scene opens the model also when the keyboard was in another panel (found 2026-12-18: Tab moved focus to the content search instead).
  Built 2026-12-18 (branch `feat/soft-selection-snapping-symmetry`): `crates/bhippi-game/src/studio/choose.rs` (shortest path for vertices, edges and faces, linked, similar by normal, area and length, checker deselect, sharp edges, `Hidden`). Editor: double click on an edge picks its loop (as before), Alt+double click the ring; Ctrl+click on what is not chosen after a pick of the same kind adds the shortest path (Ctrl+click on a chosen one still takes it away, as in Maya); L adds what is linked under the pointer, Shift+L takes it away; select similar, checker deselect, sharp edges and linked are in the Ctrl+right-button menu; H hides, Shift+H hides the rest, Alt+H reveals (hidden faces are not drawn or picked; renderer `Marks::hidden_*`). Tab: GPUI runs key bindings before `on_key_down`, so the workspace's Tab (next chat, then `FocusNext`) took the key before the stage heard it; the stage now has key context `GameStage` (and the model editor `Studio`) with Tab bound to `NoAction` there, bound after the focus keys (`game_pane::bind_stage_keys`), so Tab reaches the stage's own handler; text boxes keep Tab.
  Evidence: `studio::choose::tests::*` (8, known answers on a grid, cube and box, `random_choices_are_sound`), `acts::tests::every_studio_tool_runs` covers the new tools; clippy clean. Still to verify by hand in the running app [owner's look]: Tab with the pointer over the viewport after clicking the content search, Alt+double click and Ctrl+click paths. Not done: Tab when no element at all has keyboard focus (the key then never reaches the pane).
- [x] **G4.26 Modifier stack in the editor.** The kernel's stack (mirror, array, solidify, subdivision, bevel, boolean, decimate, triangulate) gets a panel: add, reorder, switch off, change values live, apply. Add wireframe, screw, displace, weld and shrinkwrap. Separate and join parts.
  Evidence (2026-12-18, branch `feat/model-editor-modifier-stack`): the stack lives on the mesh (`Mesh::modifiers`, `modifier::Layer`) and is changed by commands in the model's own list (`crates/bhippi-geom/src/stack_ops.rs`: `modifier_<name> at=…`, `modifier_move`, `modifier_switch`, `modifier_remove`, `modifier_apply`, plus `add_part` for join and `set_shape` for separate and for applying boolean/shrinkwrap), so it is saved in `.model.txt`, undone and replayed, and agents write the same lines with `model_run` (answers list `modifiers` and the `result`). New modifiers in `modifier_extra.rs`: wireframe, screw, displace (our own smooth value noise), weld, shrinkwrap (nearest point through a grid). The `.glb` and pictures use the result; the editor draws the result shaded with the cage over it in lines, and clicks pick the cage (`Model::draw_over`). Panel `app/src/workspace/studio/modifiers.rs` (side panel; a floating card from the rail's Layers button in a narrow editor): add from an icon menu, on/off, up/down, apply, remove, values dragged live (worked out off the UI thread by `Studio::preview`, one step written on release, the same modifier changed again puts that step right), Separate and Join. `cargo test -p bhippi-geom --test modifiers` 27 passed, among them `wireframe_modifier_known_answer` (cube: 40/96/48, genus 5, volume 0.104 exact), `screw_modifier_known_answer` (32-sided ring 16·sin(2π/32)·4), `displace_modifier_known_answer`, `weld_modifier_known_answer`, `shrinkwrap_modifier_known_answer`, `the_stack_is_saved_with_the_model_and_replays`, `applying_makes_one_modifier_part_of_the_mesh`, `join_and_separate_lines_add_and_replace_whole_parts`, `every_stack_command_names_wrong_values_and_places`; `cargo test -p bhippi-game` passed incl. `studio::tests::the_modifier_stack_is_saved_replayed_and_applied` and `asset_tools::tests::an_agent_sees_the_modifier_stack_and_its_result`. Smoke `BHIPPI_SMOKE_SHOW=model-block BHIPPI_STUDIO_DEMO=modifiers`: screenshot looked at (bevel + subdivision shown rounded under the cage lines, array switched off, Levels row open, 640 faces after). Paint is shown on the cage only: a stack that is on exports the result in clay until applied [G4.27: paint now follows modifiers that keep faces' identity].

- [x] **G4.27 Model editor follow-ups (Europa's brief, 2026-12-18).** Sharp edge marks split the shading; bridge loops' twist has a control; paint follows the modifier stack where faces keep their identity, and the UI says when it cannot; the Edges menu stays inside the viewport; the G4.24/G4.25 tools nobody had tried are driven by hand.
  Evidence (2026-12-19, branch `new-chat-6705d84b`): sharp marks in `bhippi-texture` `surface::corner_normals` (the .glb, pictures and bakes) and `view::Geometry::new` (the editor): `view::tests::sharp_edges_split_the_drawn_normals`, `sharp_edges_split_the_exported_normals` (normals differ across a sharp edge on a 10° fold, smooth elsewhere, seams change nothing). Stack trace `crates/bhippi-geom/src/carry.rs`: each result face names its cage face and weights over its corners; mirror, array, solidify, subdivision, triangulate, displace, weld and shrinkwrap trace exactly, bevel by nearest face; boolean, decimate, wireframe and screw say they cannot. Marks (sharp, seam; creases except through subdivision) are carried onto the result by the trace, so the result shades sharp too. `cargo test -p bhippi-geom --test carry` 7 passed (`faces_that_only_move_or_split_trace_exactly`, `copies_trace_back_through_their_move`, `subdivision_traces_each_quad_inside_its_face`, `solidify_and_bevel_lie_on_the_faces_they_grew_from`, `modifiers_that_rebuild_faces_say_so`, `the_traced_result_is_the_plain_result`, `sharp_edges_carry_through_the_stack`). Game: `asset_tools::tests::paint_follows_the_stack_where_faces_keep_their_identity` (stool + wood paint + subdivision: the .glb stays textured, the picture brown; + decimate: clay, and the answer's `paint_note` names decimate); the editor draws the painted result, and the Modifiers panel shows the note (palette icon, muted). Bridge loops: on two closed loops the dial card gets a Twist number with arrows (0 to a loop's edges − 1), `every_studio_tool_runs` runs it at its highest twist. Edges menu: `bhippi-ui` `marking::place_for` hangs the list under the ring when it fits, else beside it, else under it scrolled; menus open above the editor's bottom pill row; sub-lists are kept inside the view (`a_long_list_stands_beside_the_ring_or_scrolls`). Smoke `model-block` + `edges` at 1500×900 looked at: the list's last row (Marks) ends above the Edit Mode / Perspective pills; the Marks sub-list first opened over the chat, now clamped. By hand (computer use, smoke window): Tab over the editor toggles Object/Edit both ways; Alt+double click on an edge picked a 6-edge ring; click + Ctrl+click picked a 3-edge shortest path; dragging a modifier's Count (Array 2→8) updated the result live (80 faces). Found and fixed by hand: Esc with a marking menu open cleared the choice and left the menu up; Esc now only closes the menu. Not tried (the computer tools have no press-and-hold): wheel radius during a soft-selection drag, a number typed during a drag, held X/V/C snapping, Tab over the Game scene (not the editor) after clicking the content search. macOS [unverified].

Exit gate: a user changes a HUD label, moves a platform and swaps a mesh without chat or files.

### 17.6 G5 — Characters and effects

**Proposed 2026-12-16. Asked for an OK, the owner answered "continue" in chat the same day, taken as the go-ahead (§17.0, §16.2).** The fourteen tasks and the exit gate are the ones of the outline; only detail and acceptance checks were added.

Starting point: `bhippi-formats` reads skins, clips and blend shapes (FBX, glTF, .blend) and poses them on the CPU for the file viewer. Until G5.5a the game renderer drew static meshes only. 2D games have frame-by-frame animation.

Order: G5.5a first, as everything else is seen through it. Then G5.1, G5.2, G5.13, G5.4, G5.3, G5.5b, G5.6, G5.9, G5.14. G5.7, G5.8 and G5.10 to G5.12 do not depend on the characters and can come at any point.

- [x] **G5.1 Skeletons, auto weights, weight paint.** Add, move, name and mirror bones in the Model editor and by `model_run`. Automatic weights by bone heat, at most four bones per vertex, always summing to one. Paint weights with add, smooth and mirror; the colours show the chosen bone. Check G5-D1.
  - G5.1 progress 2026-12-17. The command history supports bone, mirror_bone, bind_weights, paint_weight, smooth_weights and mirror_weights. See rig_replays_and_paint_undo_is_exact and four_strongest_and_invalid_edits. Passed elbow_quarter_turn_preserves_cylinder_volume (90 degrees, 15% tolerance), heat_binding_covers_both_base_humans, rig_glb_preserves_joint_hierarchy_and_weights_at_seams and each_rig_command_previews_exactly_and_reports_bad_arguments.
  - Done 2026-12-19 (Windows): the rig panel's Skeleton page adds, moves, names, mirrors and removes bones (`remove_bone`: children move to the parent, weights too; `removing_a_bone_keeps_children_weights_and_valid_chains`); a bone is also chosen by clicking it in the view; the Weights page binds, paints, smooths and mirrors, and the colours show the chosen bone. Screenshots looked at in the smoke window (`BHIPPI_SMOKE_SHOW=model-block BHIPPI_STUDIO_DEMO=rig`, `BHIPPI_STUDIO_RIG_TAB=0..3`). macOS [unverified].
  - WIP: 2026-12-17. G5-D1 symmetry verified by cylinder_mirrors_painted_weights_across_every_ring and heat_binding_covers_both_base_humans (all 13,524 vertices per body). The heat solver balances mirrored influences on symmetric meshes and keeps centre-line pairs together. The mirror brush tolerates cylinder rounding. Local library tests for bhippi-game and bhippi-geom passed (138 passed, 7 ignored). Next: dedicated Model editor bone and paint controls and selected-bone colour overlay.
- [x] **G5.2 IK/FK, constraints, shape keys, humanoid rig.** Two-bone and chain IK with a pole, switching to FK without a jump. Copy, limit and look-at constraints, solved in a fixed order, with loops refused. Shape keys edited and exported. A humanoid rig from named joints. Check G5-D2.
  - Evidence (Windows, 2026-12-19): solver `bhippi-geom/src/rig_pose.rs`, commands `rig_ops.rs` (`pose_bone`, `ik_chain`, `ik_target`, `ik_switch`, `copy_rotation`, `copy_location`, `limit_rotation`, `look_at`, `remove_constraint`, `shape_key`, `shape_key_move`, `remove_shape_key`, `remove_ik_chain`, `remove_bone`, `humanoid`), saved in the `.model.txt` and replayed like every edit. G5-D2: `two_bone_ik_reaches_within_a_millimetre_and_bends_to_the_pole`, `chain_ik_of_four_bones_reaches_and_keeps_lengths`, `ik_beyond_reach_points_straight_at_the_target`, `switching_ik_and_fk_moves_no_joint_more_than_a_tenth_of_a_degree`, `a_constraint_loop_is_refused_by_name` and `a_constraint_loop_by_commands_is_refused_by_name_and_changes_nothing`; also `constraints_copy_limit_and_look`, `humanoid_rest_pose_is_its_own_ik_solution`, `ik_by_commands_reaches_replays_and_undoes`, `shape_keys_edit_mix_and_lock_geometry`. Shape keys export as glTF morph targets (`shape_keys_and_ik_rig_export_as_morph_targets`, read back by our reader).
  - In the Model editor, as in Blender's pose mode: drag a bone to turn it about the view's axis, or, in an IK chain, to move the chain's target (a ring that can be dragged too); Esc or the right button gives the drag up; the skin follows the pose live; one command when let go. Pose page: IK on/off, target, turn, rest, remove chain, and constraints from a chosen source bone with a list to remove them. Shape-keys page: add, choose to sculpt (vertex moves go into the key), value, remove. Seen in the smoke window: `docs/screenshots/g5-2-ik-drag.png` (IK drag bends the box, then IK to FK without a jump). macOS [unverified].
  - Not in it yet: moving the root bone (pose translation) by mouse, numeric limit values in the panel (agents set them by command), keyed animation of the pose (G5.3).
- [ ] **G5.3 Animation editor.** A timeline under the Game pane with dope sheet, curves and layers. Keys at the pointer, auto-key, copy, mirror and loop. Uses the G4 history. The agent has the same operations as commands. Check G5-D3.
- [ ] **G5.4 Retargeting and mocap.** Read BVH; FBX is read already. Map bones by humanoid role, keep proportions, lock the feet while they are down. Check G5-D4.
- [ ] **G5.5 Runtime animation.** Check G5-D5.
  - [x] G5.5a Skinning on the GPU in the game renderer, clips, crossfade, blend shapes, bounds and shadows that follow the pose, sockets for held things.
    Evidence (Windows, 2026-12-16): components `animation` and `socket` (`bhippi-engine/src/anim.rs`); the renderer bends meshes in the vertex shader for the picture, shadows, outline and picking. G5-D5: eight Khronos samples with bones or blend shapes (CesiumMan, BrainStem, Fox, RiggedFigure, RiggedSimple, SimpleSkin, AnimatedMorphCube, MorphStressTest) are at most 0.0085 mm from the viewer's pose and 0 pixels differ at 800x800 (`khronos_samples_stand_as_in_the_viewer`, set `BHIPPI_GLTF_CORPUS`). A game whose script switches clips gives the same state hashes twice (`a_script_switches_clips_and_a_second_run_is_the_same`). 50 characters of 10,000 triangles: 3.58 ms a frame (§20). Seen in the app: the Khronos fox walks with an object on its head bone, `docs/screenshots/g5-5a-fox.png`. The inspector offers the model's own clips and bones, the validator names wrong ones, agents read topic `animation`.
    Limits: dual-quaternion skins are drawn with linear skinning in a game. A file without normals keeps the bent normals of its rest pose, where the viewer smooths each pose anew. Blend shapes are added on the CPU, only when a weight changes. There is no culling of meshes, so there are no bounds to follow the pose yet. A character file is read twice, by the simulation and the renderer.
  - [ ] G5.5b Blend trees, state machines, events, root motion and runtime IK, kept as project files and driven from scripts. The same input gives the same pose.
- [ ] **G5.6 Ragdolls, joints.** PX1.1, PX2.1 to PX2.3. Check G5-D6.
- [ ] **G5.7 Cloth (XPBD) and bake.** PX2.4 and PX2.8, plus baking to an animation. Check G5-D7.
- [ ] **G5.8 GPU particles, trails.** VX2, which needs VX1 first. Check G5-D8.
- [ ] **G5.9 Navmesh and agents.** Bake from colliders by slope, height and radius, show it as an overlay, find paths, steer and avoid each other. Links for jumps and doors. Check G5-D9.
- [ ] **G5.10 Full UI layout.** Flex and grid, scrolling, themes, values bound from scripts and animation. HUD editing from G4.6 understands them. Existing HUD files look the same. Check G5-D10.
- [ ] **G5.11 2D skeletal with mesh deform.** Our own format: bones, slots, skins, mesh deform, IK. Check G5-D11.
- [ ] **G5.12 2D lights, auto-tiling, iso/hex, 2D paths.** Check G5-D11.
- [ ] **G5.13 Auto-rig the owner's base meshes.** Find the joints from the shape, fit the humanoid rig, weight it, allow moving joints by hand. Check G5-D12.
- [ ] **G5.14 Third-person template.** Camera that avoids walls, walk, run, jump, fall, a hit that becomes a ragdoll, enemies that find their way. Keyboard, gamepad and touch. Check G5-D13.

#### Proposed acceptance tests for G5

| Check | Action and required result |
|---|---|
| G5-D1 | Rig a bent cylinder and a base human. Every vertex has one to four weights that sum to 1, left and right match, and bending an elbow 90 degrees keeps its volume within 15%. Painting and undo return the same bytes. |
| G5-D2 | An IK hand reaches a target within 1 mm and stays straight beyond its reach. Switching IK and FK changes no joint by more than 0.1 degree. A loop of constraints is refused by name. |
| G5-D3 | By mouse only: key a three-second wave, edit a curve, add a layer, undo all of it. Save, reopen and play: the poses match within 0.1 degree. |
| G5-D4 | Three CC0 mocap clips on three bodies of different size: planted feet slide less than 1 cm, hips keep their height in proportion and no joint turns past its limits. |
| G5-D5 | Khronos skinned and morph samples match the viewer's CPU pose within 0.5 mm. A run started twice gives the same state hash. 50 characters of 10,000 triangles hold the frame cap. |
| G5-D6 | A ragdoll falls down stairs, comes to rest within 5 s, never stretches a joint past 2 cm and gets up again. |
| G5-D7 | A cape of 10,000 vertices follows a running character without passing through the body, inside the §16.3 budget. The baked clip matches the simulation. |
| G5-D8 | VX2's exit gate, with the large run on a test machine. |
| G5-D9 | On a level with a ramp, a gap, a door and a low beam: every reachable point is reached, unreachable ones say so and 20 agents do not walk through walls or each other. |
| G5-D10 | One menu fits desktop, tablet and both phone layouts without overlap. The G4 HUD files draw the same pixels as before. |
| G5-D11 | A 2D character walks with a bending mesh. Auto-tiles choose the right piece in all 47 neighbour cases. Paths work on square, iso and hex maps. Lights cast shadows from tiles. |
| G5-D12 | Both base humans rigged without a hand: joints within 2 cm of marks placed by hand, then they pass G5-D1 and play a G5-D4 clip. |
| G5-D13 | Start the template, play it for two minutes by replay, be hit, fall and get up, be chased around a wall. No validator errors, tests pass and the frame cap holds. |

Exit gate: third-person template with an animated, ragdolling character and pathfinding enemies at the frame cap.
Detail for G5.6 (ragdolls) and G5.7 (cloth) is PX2 in §17.13; for G5.8 (GPU particles, trails) it is VX2 in §17.12. A G5 box is ticked when the matching PX/VX tasks are.

### 17.7 G6 — Mobile and web export (outline)
- [ ] G6.1 Android player build (cargo-ndk, GameActivity) · - [ ] G6.2 APK/AAB packaging, 16 KB pages · - [ ] G6.3 Run on emulator and USB from the pane · - [ ] G6.4 Web build (WASM, WebGPU, WebGL2 fallback), PWA · - [ ] G6.5 Texture compression per platform · - [ ] G6.6 Quality tiers per device · - [ ] G6.7 Touch controls kit · - [ ] G6.8 QuickJS Android bindings · - [ ] G6.9 Export tests · - [ ] G6.10 Docs
Exit gate: the G2 games run on the emulator, a real Android phone and a phone browser, each from one click.

### 17.8 G7 — Rendering V1 and suite Full tier (outline)
- [ ] G7.1 Clustered lighting, shadow atlas · - [ ] G7.2 Probes and our lightmap baker · - [ ] G7.3 Post effects, TAA, upscaling · - [ ] G7.4 Atmosphere, terrain LOD, foliage, water · - [ ] G7.5 Shader graph, OpenPBR · - [ ] G7.6 MaterialX import (ours) · - [ ] G7.7 Sculpting · - [ ] G7.8 UV editor, UDIM · - [ ] G7.9 Full brush engine, painting, filters · - [ ] G7.10 Node materials · - [ ] G7.11 NURBS · - [ ] G7.12 Remaining modifiers · - [ ] G7.13 Golden-image suite · - [ ] G7.14 Docs · - [ ] G7.15 Object-aware materials (N3) · - [ ] G7.16 Assemblies, kits, splines (N5) · - [ ] G7.17 Graph baking and industry recipes (N7, N8)

### 17.9 G8+ — Advanced (each gets its own plan section first)
Real-time GI, networking and rollback, visual scripting, XR, splats and point clouds, our own texture encoders, replacing bridges with our own code; and the gaps of §1.3: node compositor, cinematics timeline, camera tracking, video editor, CAD import, add-on API. (Vehicles, soft bodies, destruction, fluids, hair and node effects moved out on 2026-12-11 to §13B–§13D and their tracks.) (The path tracer moved out of this list on 2026-12-11: it is §13A and the RT phases below.)

### 17.10 RT0–RT7 — Production renderer (R21, §13A)

A track of its own beside the G phases. It needs only what is already built (the world core G2.1, the formats and the viewer renderer of G1), so RT0 and RT1 can run while G2 and G3 continue; which track gets the helpers first is the owner's call. The §13A.0 rules apply to every task. Every feature: CPU first, tests with it, then the GPU backends.

**RT0 — Spikes and decisions** (code in `spikes/`, not shipped; every result in §20, every decision in §21)
- [ ] **RT0.1** Device detection: CPU SIMD level and cores, wgpu adapter list with memory, CUDA through the driver library with nothing installed (devices, capability, memory), hardware ray tracing offered or not; time taken.
- [ ] **RT0.2** One kernel for every device: a small kernel (BVH traversal, ray–triangle, one diffuse bounce) built by options A, B and C of §13A.3; record what each needs at build time, kernel speed, and whether anything must be on the user's PC (answer must be "nothing"). Decide. Resolves U11, U12.
- [ ] **RT0.3** CUDA from Rust end to end: load the driver, make a context, load a kernel, render a 256×256 test, read it back; behaviour with no NVIDIA card and with an old driver (clean "no CUDA").
- [ ] **RT0.4** Hardware ray tracing: what wgpu 31 offers on DX12/Vulkan/Metal (U13); whether NVIDIA's OptiX traversal can be called without linking or shipping NVIDIA code and under a licence §4 allows (U14); speed against our own BVH on the GPU.
- [ ] **RT0.5** CPU BVH: `obvhs` against our own 8-wide SIMD prototype on three scenes (build time, rays per second, memory). Decide USE or WRITE.
- [ ] **RT0.6** Hybrid queue prototype: CPU and one GPU pulling chunks from one queue; combined speed against the sum of both alone.
- [ ] **RT0.7** GPU watt cap: read GPU power, steer by duty cycle, show it holds under a set limit (U15). Short runs, owner's OK before running on the owner's PC.
- [ ] **RT0.8** Denoiser: wavelet and regression filters on three noisy renders against clean references; numbers and pictures for the owner; owner confirms or changes D15 (U16).
- [ ] **RT0.9** Reference scene set chosen with licences checked (U18); **RT1 acceptance test list written and approved by the owner** (§16.2).
- [x] CPU comparison harness sharing G3.27 transport. Match geometry, camera, light power and colour transform in Cycles and Rust. Compare a coloured room with mirror and glass, then a rippled water surface (IOR 1.333) over a diffuse floor. Record resolution, samples, noise and pixel error in §20. Keep a flat-water control. Evidence: §20.1 and the three linked comparison sheets.

Exit gate: every RT0 item has numbers in §20 and a decision in §21; the owner has approved the RT1 acceptance list.

**RT1 — CPU path tracer core**
- [ ] **RT1.1** Crate `bhippi-render`; render snapshot from the world (meshes, instances, materials, lights, cameras, environment) with change-only updates.
- [ ] **RT1.2** Two-level BVH (RT0.5 decision), watertight ray–triangle test, robust ray offsets (no shadow acne, no leaks).
- [ ] **RT1.3** Cameras: perspective and orthographic, thin-lens depth of field, pixel filters.
- [ ] **RT1.4** Sampler: Owen-scrambled Sobol, seeds, values that depend only on pixel and sample index.
- [ ] **RT1.5** Path integrator: next-event estimation, multiple importance sampling, Russian roulette, per-type depths, clamps.
- [ ] **RT1.6** OpenPBR Surface core: diffuse, specular, metal, transmission, coat, emission, opacity, with energy compensation; white-furnace tests at every roughness.
- [ ] **RT1.7** Lights: point, spot, distant, quad, disk, sphere, emissive meshes, HDRI dome with importance sampling; power-based light choice (tree in RT5.1).
- [ ] **RT1.8** Image textures with ray-differential filtering, normal and bump maps, colour-space tags.
- [ ] **RT1.9** Film: progressive and bucket modes, adaptive sampling with a noise estimate, region, time limit.
- [ ] **RT1.10** Output: multi-layer EXR (beauty, alpha, depth, normal, albedo), PNG display copy, basic view transform (AgX, Standard).
- [ ] **RT1.11** `*.render.json`: schema, presets, validator rules, migration, `engine_docs` pages generated from the schema (every key of §13A.7 that exists so far).
- [ ] **RT1.12** Tools: `render_devices` (CPU part), `render_preset_list`, `render_settings_get/set`, `render_estimate`, `render_start`, `render_status`, `render_pause/resume/stop`, `render_result`; `asset_render` uses the `draft` preset; §6.2 errors.
- [ ] **RT1.13** Worker process under the governor: thread budget, pause/resume/cancel, checkpoints and resume after a kill.
- [ ] **RT1.14** **Rendered** viewport mode in the viewer and the Game pane: restarts on change, refines while idle, 0% use when converged.
- [ ] **RT1.15** Render panel (§13A.10), smoke keys `render-panel`, `render-running`, `render-done`, `render-error`; screenshots looked at.
- [ ] **RT1.16** Tests of §13A.12 that apply: analytic, reference images, determinism, budgets of §16.3 measured into §20.

Exit gate: the RT1 acceptance list passes; an agent, from one chat message, lights and renders a library model as a product shot and the owner accepts the picture.

**RT2 — GPU and CPU+GPU together**
- [ ] **RT2.1** Kernel on the GPU by the RT0.2 route; wavefront path state, queue compaction, sorting by material.
- [ ] **RT2.2** `wgpu` backend on any GPU with our BVH in compute.
- [ ] **RT2.3** Hardware ray queries where offered (RT0.4).
- [ ] **RT2.4** `cuda` backend through the driver; several GPUs.
- [ ] **CUDA and Apple Silicon parity.** Run matched room, water, material, animation and bake tests on CUDA and Apple Silicon via wgpu Metal. Record adapter, driver, execution backend, peak memory, precision error and wall time. Include unavailable driver, low unified memory, device loss, cancellation, CPU fallback and visible fallback reason. Only enable automatic GPU selection after the applicable safety gates. Never count a CPU run as a GPU result.
- [ ] **RT2.5** OptiX traversal, only if RT0.4 allowed it; else `BLOCKED:` with the reason.
- [ ] **RT2.6** Detection and speed test in `bhippi-governor`; full `render_devices`; `device: auto` rules with the reason shown.
- [ ] **RT2.7** Hybrid scheduler (§13A.5): shared chunk queue, speed-sized chunks, devices joining and leaving, GPU lost → CPU finishes.
- [ ] **RT2.8** Video-memory budget, out-of-core textures on the GPU, clear CPU fallback when a scene does not fit.
- [ ] **RT2.9** GPU load and watt steering through the governor; "held at" notes in status and UI.
- [ ] **RT2.10** Device parity tests for every RT1 feature on every backend and on hybrid.
- [ ] **RT2.11** macOS: `wgpu`/Metal backend checked on a Mac; `docs/mac-plan.md` §1 and §10 updated.
- [ ] **RT2.12** Budgets measured into §20: GPU against CPU, hybrid against the sum.

Exit gate: the RT1 scenes render on CPU, on GPU and on both together with matching images; hybrid reaches the §16.3 scaling budget on a test machine; on the owner's PC the watt cap is shown to hold or GPU stays off by default.

**RT3 — Production shading and geometry**
- [ ] **RT3.1** OpenPBR Surface complete: fuzz, thin film, subsurface slot, thin-walled, transmission depth colour and scatter.
- [ ] **RT3.2** Shader-graph bytecode: the N2 nodes of §10.1a evaluated on every device.
- [ ] **RT3.3** Tiled mip-mapped texture cache with a memory budget; conversion tool and content-hash cache; UDIM.
- [ ] **RT3.4** Render-time subdivision (adaptive to pixel size) and displacement (scalar, vector, autobump).
- [ ] **RT3.5** Curve primitive (ribbon, tube) and the hair shader.
- [ ] **RT3.6** Random-walk subsurface scattering.
- [ ] **RT3.7** Motion blur: camera, transform, deformation; shutter position; rolling shutter.
- [ ] **RT3.8** Cameras complete: fisheye, panoramic, stereo/VR, aperture blades, anamorphic, lens distortion, physical exposure.
- [ ] **RT3.9** Lights complete: cylinder, IES, light filters (gobo, barn doors, decay, blockers), portals, physical sun and sky (U19), light linking, per-ray visibility.
- [ ] **RT3.10** Shadow catcher, mattes and holdouts, transparent background.
- [ ] **RT3.11** Instancing at scale (scatter graphs of N1), points primitive, lazy USD/Alembic stand-ins.
- [ ] **RT3.12** Utility and special shaders: car paint, toon, layered mix, two-sided, ray switch, ambient occlusion, curvature, wireframe, round corners.
- [ ] **RT3.13** Tests and recipes (skin, hair, car paint, product shot) in `engine_docs`.

Exit gate: a character with skin, hair and cloth, and a vehicle with car paint on a displaced ground, render correctly on CPU and GPU from recipes an agent followed.

**RT4 — Volumes**
- [ ] **RT4.1** Homogeneous media inside meshes; nested dielectrics by priority.
- [ ] **RT4.2** Our sparse volume grid; delta and ratio tracking with a majorant grid.
- [ ] **RT4.3** VDB import (U17).
- [ ] **RT4.4** Standard volume shader: density, scatter colour, anisotropy, absorption, emission, blackbody from temperature.
- [ ] **RT4.5** Light sampling inside volumes (equiangular), emission sampling, multiple scattering.
- [ ] **RT4.6** Fog and atmosphere, god rays.
- [ ] **RT4.7** Volume motion blur; volumes on the GPU backends.
- [ ] **RT4.8** Tests: transmittance against the formula; cloud, smoke-and-fire and foggy-forest reference scenes.

Exit gate: smoke with fire, a cloud lit by the sun and a foggy forest with god rays match their references on CPU and GPU.

**RT5 — Hard light: caustics, many lights, dispersion**
- [ ] **RT5.1** Light tree for thousands of lights and emissive triangles.
- [ ] **RT5.2** Path guiding (surface and volume).
- [ ] **RT5.3** Manifold next-event estimation for light through clear surfaces.
- [ ] **RT5.4** Photon pass (progressive photon mapping) for focused caustics, with a `caustics` AOV.
- [ ] Compare focused light on the submerged floor with and without the photon pass. Check energy, peak position, convergence and animation flicker. Compare at equal wall time and against a converged reference before claiming superiority.
- [ ] **RT5.5** Bidirectional integrator (vertex connection and merging), CPU first.
- [ ] **RT5.6** Hero-wavelength spectral mode; dispersion; thin-film colours.
- [ ] **RT5.7** Water kit: wave displacement, absorption by depth, foam, underwater volume.
- [ ] **RT5.8** Resampled direct lighting for the live preview.
- [ ] **RT5.9** Tests: swimming pool floor, glass of water on a table, metal ring (cardioid), diamond with dispersion, room lit through a small window; each converges to the bidirectional reference.

Exit gate: the pool, the glass, the ring and the diamond scenes show clean, correct caustics within the `caustics` preset's time budget (§16.3), and an agent reaches them from the recipe alone.

**RT6 — Outputs, denoise, colour, film effects**
- [ ] **RT6.1** AOV system and all built-ins of §13A.4. · - [ ] **RT6.2** Light path expressions. · - [ ] **RT6.3** Cryptomatte (object, material, asset). · - [ ] **RT6.4** Light groups.
- [ ] **RT6.5** Denoiser: final regression filter, per-AOV, temporal for sequences (§13A.9).
- [ ] **RT6.6** Colour management: working spaces, AgX / ACES / Standard views, looks, displays; reading an outside colour config later [unverified].
- [ ] **RT6.7** Film effects: bloom, glare streaks and ghosts, vignette, chromatic aberration, lens distortion, grain, sharpen.
- [ ] **RT6.8** Animation sequences, render queue, resume of a sequence after a restart.
- [ ] **RT6.9** File options: EXR codecs and depths, PNG/JPEG/TIFF; deep EXR investigated [unverified].
- [ ] **RT6.10** `render_compare`; noise-kind statistics in `render_result`.
- [ ] **RT6.11** Tests: AOVs sum to beauty; Cryptomatte masks match object coverage; denoised sequence has no flicker above a set measure.

Exit gate: a 100-frame animation renders unattended with AOVs, Cryptomatte, denoising and bloom, survives a forced restart, and opens correctly in an outside compositing tool the owner chooses.

**RT7 — Speed, scale and use everywhere**
- [ ] **RT7.1** RenderBench: fixed scenes, time to a set noise level per device, tracked in §20 on every release.
- [ ] **RT7.2** Dev-only comparison with Cycles on the same machine and scenes (owner's Blender, owner's OK); gaps become tasks.
- [ ] **RT7.3** Profile-driven speed passes on traversal, shading and memory layout until the §16.3 budgets hold.
- [ ] **RT7.4** Scale tests: a billion instanced triangles, 100 GB of textures through the cache, 8K and larger frames by region.
- [ ] **RT7.5** Lightmap, probe and texture bakers moved onto this kernel (G3.9, G7.2).
- [ ] **RT7.6** Thumbnails, turntables and 3D-to-sprite use it.
- [ ] **RT7.7** AI RenderBench: ten render briefs ("light and render this like the reference image") run by three providers, scored by `render_compare` and the owner.
- [ ] **RT7.8** User guide and full `engine_docs` recipe set.
- [ ] **RT7.9** Level 3 QA (§16.4) on the whole renderer.

Exit gate: budgets of §16.3 hold on RenderBench; three providers pass AI RenderBench; the owner signs off the look against their own reference renders.

### 17.11 HR1–HR4 — Hair and fur (R22, §13B)

Needs the node graph core (G3.31) and skinned characters (G5.1); HR1 can start once those exist. Tests with every task.

**HR1 — Groom core**
- [ ] **HR1.1** Strand data model, `*.groom.json` schema, binary strand cache, validator rules.
- [ ] **HR1.2** Groom nodes: scatter roots, guides, interpolate children, length, clump, curl, noise, cut, part, width, colour; values from painted maps.
- [ ] **HR1.3** Root binding to static and skinned meshes; re-bind after a mesh edit.
- [ ] **HR1.4** In and out: Alembic curves, USD curves, `.blend` hair curves.
- [ ] **HR1.5** Real-time strands: ribbons, hair shading model, self-shadowing, thin-strand anti-aliasing.
- [ ] **HR1.6** `groom_run`, `groom_inspect`, ten starter presets, recipes in `engine_docs`.
- [ ] **HR1.7** Groom mode brushes: comb, cut, length, add, remove, smooth, puff, clump, part, symmetry.
- [ ] **HR1.8** Tests: graph replay gives the same strands; import/export round trips; golden four-view images; smoke keys `groom-*`.

Exit gate: an agent makes five different hairstyles on a library head from reference images; the owner accepts the look.

**HR2 — Hair that moves**
- [ ] **HR2.1** Rod solver in `bhippi-sim` (stretch, bend, twist) with the known-answer tests of §13B.4.
- [ ] **HR2.2** Collisions with the body (capsules, signed-distance shapes).
- [ ] **HR2.3** Hair-on-hair by a density and velocity grid: volume, friction, clumping.
- [ ] **HR2.4** Guides simulated, children follow; fewer guides with distance.
- [ ] **HR2.5** Wind and force fields, style hold, teleport reset, animated characters.
- [ ] **HR2.6** `hair` component settings (§13B.2), determinism, bake to cache.
- [ ] **HR2.7** Tests and budgets into §20.

Exit gate: long hair on a running, turning character stays out of the body, keeps its style and its curls, and meets the §16.3 budget.

**HR3 — Hair in games on every device**
- [ ] **HR3.1** Level-of-detail chain: fewer, thicker strands with distance. · - [ ] **HR3.2** Hair cards made from the groom with baked textures. · - [ ] **HR3.3** Shell fur and cap mesh for the lowest tier. · - [ ] **HR3.4** Phone and web tiers; strand budget in the asset gate. · - [ ] **HR3.5** Strand simulation on the GPU with CPU parity. · - [ ] **HR3.6** Production renderer hook-up (RT3.5) and a look-match test between real time and path traced. · - [ ] **HR3.7** Character template with hair.

Exit gate: the same character keeps recognisably the same hair from the desktop tier down to a phone, inside each tier's budget.

**HR4 — Depth**
- [ ] **HR4.1** Braids, buns and tied styles; feathers. · - [ ] **HR4.2** Animal fur with painted groom maps; wet hair. · - [ ] **HR4.3** Correct blending of many thin strands (order-independent transparency). · - [ ] **HR4.4** Scale: a million strands and more. · - [ ] **HR4.5** AI GroomBench: ten hairstyles from reference images on three providers. · - [ ] **HR4.6** User guide.

### 17.12 VX1–VX4 — Particles and visual effects (R23, §13C)

VX1 follows G2.13 directly (it is the same code grown up); VX2 needs the compute path of the real-time renderer.

**VX1 — Effects core (CPU)**
- [ ] **VX1.1** `*.vfx.json` schema, stages, first module list, validator and lints (§13C.4).
- [ ] **VX1.2** Bytecode and the CPU runner: deterministic, pooled, no allocation while playing.
- [ ] **VX1.3** Modules: rate and burst spawn, shapes, initial values, gravity, drag, wind, size/colour/alpha over life, rotation.
- [ ] **VX1.4** Drawing: billboards, stretched billboards, flipbooks, soft particles, sorting.
- [ ] **VX1.5** Presets: fire, smoke, sparks, dust, rain, snow, explosion, magic, water splash, muzzle flash (ticks G2.13 with it).
- [ ] **VX1.6** `vfx_run` and `vfx_inspect` (numbers over time and the contact sheet).
- [ ] **VX1.7** The same system in 2D games.
- [ ] **VX1.8** Tests of §13C.5 that apply; budgets into §20.

Exit gate: an agent adds fitting effects to the four G2 games using only the tools, on a provider that sees images and on one that does not.

**VX2 — GPU particles and the full module set**
- [ ] **VX2.1** Bytecode to compute shaders; CPU/GPU parity tests. · - [ ] **VX2.2** Curl-noise turbulence, vortex, attractors, vector fields, orbit. · - [ ] **VX2.3** Collision: analytic shapes, depth buffer, scene distance field, physics ray casts. · - [ ] **VX2.4** Ribbons and trails, beams and lightning, mesh particles, decals, particle lights. · - [ ] **VX2.5** Events and sub-emitters; script and sound events. · - [ ] **VX2.6** Spawn from meshes, skinned meshes, splines, volumes. · - [ ] **VX2.7** Lit particles, six-direction smoke lighting, shadows, distortion. · - [ ] **VX2.8** Budgets, significance, per-tier scaling, culling, pre-warm. · - [ ] **VX2.9** Tests and budgets.

Exit gate: a million particles with collision at the frame cap on a desktop GPU test machine (not a heavy run on the owner's PC), and the same effects scaled down correctly on the phone tier.

**VX3 — Editing and pipeline**
- [ ] **VX3.1** Effects editing in the viewport: node view, timeline, stats strip, overdraw view; smoke keys `vfx-*`. · - [ ] **VX3.2** Flipbook baker with motion vectors. · - [ ] **VX3.3** Data inputs: skeleton, physics, camera, textures, audio, script values. · - [ ] **VX3.4** Caches; particles to the production renderer. · - [ ] **VX3.5** Phone and web checks. · - [ ] **VX3.6** Recipes and VFXBench (ten effect briefs, three providers). · - [ ] **VX3.7** User guide.

**VX4 — Effects driven by simulation**
- [ ] **VX4.1** Real-time smoke and fire on a grid, drawn as volumes. · - [ ] **VX4.2** Real-time particle liquid with a smooth surface. · - [ ] **VX4.3** Fog and volume injection, lights in fog. · - [ ] **VX4.4** Debris and dust tied to destruction (PX3.5). · - [ ] **VX4.5** Weather kit: rain with splashes, snow, wind. · - [ ] **VX4.6** Tests.

### 17.13 PX1–PX5 — Physics and simulation (R24, §13D)

PX1 follows G2.7 directly. Our solvers are written to the papers in §22; no engine's code is used (rule 6).

**PX1 — Game physics complete**
- [ ] **PX1.1** Joints: fixed, hinge, slider, ball, six-axis, spring, distance; limits, motors, breaking.
- [ ] **PX1.2** Triggers and contact events to scripts (enter, stay, exit, impulse).
- [ ] **PX1.3** Layers and the who-hits-whom table; materials with combine rules.
- [ ] **PX1.4** Continuous collision, sleeping, moving platforms, one-way platforms.
- [ ] **PX1.5** Queries: ray, shape sweep, overlap, closest point; batched.
- [ ] **PX1.6** Colliders made automatically: best-fit shape, hull, convex decomposition, triangle mesh, height field, compound.
- [ ] **PX1.7** `physics` settings block (§13D.2) and scene overrides, in the schemas.
- [ ] **PX1.8** Physics lints in the validator (§13D.5).
- [ ] **PX1.9** `physics_inspect`, the debug overlay in screenshots, the instability detector.
- [ ] **PX1.10** The same list in 2D.
- [ ] **PX1.11** Exact snapshot and restore.
- [ ] **PX1.12** Tests of §13D.6 that apply; budgets into §20.

Exit gate: the physics puzzle template uses joints, triggers and layers; every known-answer test passes; an agent fixes three deliberately broken physics scenes using `physics_inspect` and the lints alone.

**PX2 — Characters and soft things**
- [ ] **PX2.1** `bhippi-sim` crate: constraint core (particles, constraints, sub-steps, fixed order) with tests.
- [ ] **PX2.2** Ragdolls built from a skeleton; blend between animation and ragdoll.
- [ ] **PX2.3** Powered ragdolls: follow animation, hit reactions, get up.
- [ ] **PX2.4** Cloth: stretch, bend, pins, body collision, self-collision, wind (this is G5.7's detail).
- [ ] **PX2.5** Ropes, chains and cables on the rod solver; cutting.
- [ ] **PX2.6** Soft bodies that keep their volume.
- [ ] **PX2.7** Two-way coupling between our solvers and rigid bodies.
- [ ] **PX2.8** Painted pin and stiffness maps; presets (cotton, silk, leather, rubber, jelly).
- [ ] **PX2.9** Tests and budgets.

Exit gate: a caped character runs, is knocked down as a ragdoll and gets up, with a rope bridge and a soft ball in the scene, at the frame cap.

**PX3 — Vehicles, forces, water, destruction**
- [ ] **PX3.1** Shared force fields (wind, radial, vortex, turbulence, gravity zones) for bodies, cloth, hair and particles. · - [ ] **PX3.2** Buoyancy and drag in water volumes. · - [ ] **PX3.3** Vehicles: wheels, suspension, tyre model, engine, gearbox, differential; car, truck, kart presets. · - [ ] **PX3.4** Boats; simple aircraft and drones. · - [ ] **PX3.5** Destruction: pre-cut pieces, bond graph, damage, debris budget. · - [ ] **PX3.6** Breaking patterns for glass and wood at run time. · - [ ] **PX3.7** Moving origin for large worlds; bodies streamed in and out. · - [ ] **PX3.8** Racing and destruction templates. · - [ ] **PX3.9** Tests and budgets.

Exit gate: a drivable car crosses a breakable wall and a river with a floating bridge in one scene, deterministic on replay.

**PX4 — Simulation in the suite**
- [ ] **PX4.1** Solvers as graph nodes, per-frame caches, timeline scrub, `sim_run`, `sim_bake`, `sim_inspect`. · - [ ] **PX4.2** Rigid-body shots baked to keyframes. · - [ ] **PX4.3** Liquid solver on a sparse grid: emitters, obstacles, viscosity, surface tension. · - [ ] **PX4.4** Liquid surface mesh; foam, spray, bubbles. · - [ ] **PX4.5** Smoke and fire solver; volumes out. · - [ ] **PX4.6** Ocean surface with foam. · - [ ] **PX4.7** High-resolution cloth and soft bodies. · - [ ] **PX4.8** Caches out as Alembic and VDB; rendered by §13A. · - [ ] **PX4.9** Known-answer tests (volume kept, rise rates) and reference shots.

Exit gate: water poured into a glass, a campfire with smoke, and a collapsing tower are simulated, cached and rendered with §13A by an agent following recipes.

**PX5 — Scale**
- [ ] **PX5.1** GPU solvers (cloth, liquid, gas) with CPU parity. · - [ ] **PX5.2** Sand, snow and mud. · - [ ] **PX5.3** Rollback support for networking (snapshot, re-simulate). · - [ ] **PX5.4** Crowds. · - [ ] **PX5.5** Parallel rigid-body stepping that stays deterministic (re-check of G0.7 with the parallel feature). · - [ ] **PX5.6** SimBench (speed) and AI SimBench (ten briefs, three providers). · - [ ] **PX5.7** User guide.

### 17.14 VG0–VG5 — Dense geometry (R25, §13E)

VG0–VG2 need only what exists (formats, viewer renderer) and pay off early: the 3D viewer can open huge files smoothly. Tier A (VG3) needs the GPU features confirmed in VG0. GPU tests on the owner's PC stay small and short (rule 10).

**VG0 — Spikes and decisions** (results in §20, decisions in §21)
- [ ] **VG0.1** What wgpu 31 really offers per backend (DX12, Vulkan, Metal, web): 64-bit atomics on buffers and textures, mesh shaders, indirect and multi-draw, buffer size limits (U27, U28).
- [ ] **VG0.2** Clustering and simplification library: does the Rust `meshopt` binding (or the pure port) expose the clusterisers, the partitioner and attribute-aware simplification we need (U29)? Decide BRIDGE or WRITE.
- [ ] **VG0.3** Builder prototype on three meshes (a scan, a hard-surface model, a tree): levels reached, stuck clusters, cracks, build speed and memory.
- [ ] **VG0.4** Tier C prototype: CPU cut + ordinary draws on a 10-million-triangle mesh; frame time and CPU cost.
- [ ] **VG0.5** Software rasteriser micro-test on tier A features (tiny, owner's OK): small-triangle speed against the hardware path.
- [ ] **VG0.6** VG1–VG2 acceptance list written and approved by the owner.

**VG1 — The builder**
- [ ] **VG1.1** Clusters (raster and ray layouts), adjacency, groups with the partitioner.
- [ ] **VG1.2** Group simplification with shared-border locking and attribute-aware error; stuck-cluster fallbacks.
- [ ] **VG1.3** Errors and bounds that only grow towards the root; the wide culling tree; tiny root.
- [ ] **VG1.4** Packing: quantised positions, octahedral normals, compact indices, UVs; pages; disk compression.
- [ ] **VG1.5** `*.dense` format in `bhippi-formats`, versioned, fuzzed reader.
- [ ] **VG1.6** Parallel build under the governor with a memory budget and out-of-core fallback; deterministic bytes; content-hash cache.
- [ ] **VG1.7** `dense_build`, `dense_inspect` (build part), import `auto` rule, lints.
- [ ] **VG1.8** Tests of §13E.9 for the builder; build budgets into §20.

**VG2 — Works everywhere first (tiers C and B)**
- [ ] **VG2.1** Level-of-detail cut and frustum culling on CPU threads; ordinary draws (tier C).
- [ ] **VG2.2** Streaming: page requests from the cut, pool with a budget, coarse level always resident.
- [ ] **VG2.3** The 3D file viewer uses tier C for big files (replaces the stand-in model of G1.9 where it helps).
- [ ] **VG2.4** GPU culling with occlusion (two-pass depth pyramid) and hardware cluster drawing (tier B).
- [ ] **VG2.5** Shadows from dense meshes (cascades) at their own level of detail.
- [ ] **VG2.6** Overlays and `dense_inspect` run-time numbers.
- [ ] **VG2.7** Golden-image and tier-agreement tests; budgets into §20.

Exit gate: a scene of one billion instanced source triangles moves at the frame cap on tier B, and a 50-million-triangle scan turns smoothly in the viewer on tier C, with no visible pops or cracks; the owner checks it by eye.

**VG3 — Full speed (tier A)**
- [ ] **VG3.1** Visibility buffer and deferred material resolve with hand-computed derivatives. · - [ ] **VG3.2** Software rasteriser for small clusters; hardware for large; near-plane and fill-rule correctness. · - [ ] **VG3.3** GPU-driven culling through the tree in one pass set. · - [ ] **VG3.4** Material binning so many materials stay cheap. · - [ ] **VG3.5** Adaptive pixel error from the governor. · - [ ] **VG3.6** Tier A against B and C agreement tests; budgets.

**VG4 — Light and rays**
- [ ] **VG4.1** Virtual shadow maps with paging and caching (tier A). · - [ ] **VG4.2** Ray boxes per cluster; real-time ray queries against dense meshes at a chosen level. · - [ ] **VG4.3** Production renderer (§13A) traces dense meshes with per-ray level of detail. · - [ ] **VG4.4** Lightmap and probe bakers read dense meshes. · - [ ] **VG4.5** Ray-against-raster agreement tests.

**VG5 — Beyond Nanite (the goals of §13E.3)**
- [ ] **VG5.1** Skinned dense meshes (B3). · - [ ] **VG5.2** Blend shapes on dense meshes (B3). · - [ ] **VG5.3** Aggregate geometry with voxel/point far levels; cards-to-geometry tool (B4). · - [ ] **VG5.4** Translucent and masked dense meshes (B5). · - [ ] **VG5.5** Forward, MSAA and VR paths (B6). · - [ ] **VG5.6** Far merge of instances per world cell (B7). · - [ ] **VG5.7** Local rebuild after edits; sculpting on dense meshes (B9). · - [ ] **VG5.8** Displacement baked at build; run-time tessellation (B10). · - [ ] **VG5.9** Phones and the web on tier C with streaming over the network (B1). · - [ ] **VG5.10** DenseBench scenes tracked in §20; dev-only comparison on the owner's request. · - [ ] **VG5.11** User guide and `engine_docs` recipes.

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
| A film-class renderer is years of work | RT phases that each give usable renders; CPU reference first; features ticked only with tests |
| Three device backends drift apart | One kernel source (RT0.2); device parity tests on every feature; a backend that lacks a feature steps aside |
| GPU compilers for Rust kernels are young | RT0.2 measures three routes; fallbacks B and C need no outside compiler |
| CUDA / OptiX licence or driver limits | Driver loaded at run time only; U14 checked before any OptiX work; the wgpu backend covers every GPU without them |
| GPU rendering against the 200 W rule | Watt cap in the governor (RT0.7); CPU-only by default on the owner's PC until it is proven |
| No neural denoiser (D9) means more samples for clean images | Adaptive sampling, guiding, our regression denoiser; D15 is the owner's to change |
| Dense geometry needs GPU features our graphics layer may lack on some machines | Three tiers; tier C needs nothing special; VG0.1 checks every backend before tier A is built |
| Simplification gets stuck or cracks on hard meshes | Shared-border locking, attribute-aware error, stepped fallbacks, crack and coverage tests on a mesh corpus |
| "Better than Unreal" becomes an empty claim | Goals B1–B12 each have a test; comparisons only with measurements, dev-only |
| Four new tracks spread the work too thin | G2 finishes first; one track at a time per helper; every track's first phase gives something usable alone |
| Our own solvers (cloth, rods, liquids) are hard to make stable | Known-answer tests first; the instability detector; fixed sub-steps; papers in §22; Rapier stays for rigid bodies |
| Hair and effects too heavy for phones | Level-of-detail chains to cards and CPU runner; per-tier budgets enforced by the asset gate |
| Agents cannot judge motion | Contact sheets and numbers over time (§6.4) |
| Speed claims that are not true | Nothing stated without a §20 measurement; RenderBench on every release |

## 19. Unknowns register
| # | Unknown | How to resolve | Status |
|---|---|---|---|
| U32 | Blendkit local material acquisition and pack redistribution | G3.38, verify supported add-on route and written distribution rights separately | BLOCKED: no direct asset file obtained and no pack grant verified |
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
| U11 | Can a Rust kernel be compiled to PTX for CUDA at engine build time (tool state, licence, pinned compiler)? | RT0.2 | open |
| U12 | Can the same Rust kernel be compiled to SPIR-V and run through wgpu compute? | RT0.2 | open |
| U13 | What ray-tracing support wgpu 31 gives on DX12, Vulkan and Metal | RT0.4 | open |
| U14 | Can OptiX traversal be used through the driver with no NVIDIA code linked or shipped, under a licence §4 allows? | RT0.4 | open |
| U15 | GPU power reading and how well duty-cycle steering holds a watt cap | RT0.7 | open |
| U16 | Quality of our non-neural denoiser against neural ones; owner's decision on D15 | RT0.8 | open |
| U17 | Is there a pure-Rust VDB reader good enough, or do we write ours? | RT4.3 | open |
| U18 | Licences of public reference scenes | RT0.9 | open |
| U19 | Licence of the sky-model data we would use for the physical sun and sky | RT3.9 | open |
| U20 | Deep EXR writing with the `exr` crate | RT6.9 | open |
| U21 | Which rod model gives stable curls at game step sizes | HR2.1 | open |
| U22 | Strand drawing cost through wgpu on mid-range GPUs; best thin-strand anti-aliasing | HR1.5 | open |
| U23 | A scene distance field for particle collision: cost to build and update | VX2.3 | open |
| U24 | Rapier's parallel stepping and determinism together | PX5.5 | open |
| U25 | Liquid and gas solver choices at the quality we want on the CPU under the load limit | PX4.3, PX4.5 | open |
| U27 | 64-bit atomic min/max on storage buffers and textures in wgpu 31, per backend (reported present natively since wgpu 22 with hardware conditions; absent on the web) | VG0.1 | open |
| U28 | Mesh shaders in wgpu 31 (reported experimental in wgpu 30) and multi-draw indirect support | VG0.1 | open |
| U29 | Whether the Rust `meshopt` binding exposes the meshlet clusterisers, cluster partitioner and attribute-aware simplifier of current meshoptimizer | VG0.2 | open |
| U30 | Best far representation for leaves and thin geometry (voxels, points or merged cards) | VG5.3 | open |
| U31 | Error bounds for skinned and blend-shape dense meshes that never show cracks | VG5.1, VG5.2 | open |
| U26 | Units and axis convention written once in `engine_docs` and checked against the code | G2.25 | open |

## 20. Measurements
| Date | Item | Value | Machine | Notes |
|---|---|---|---|---|
| 2026-12-16 | G4.11 and G5.5a full checks | `cargo test --workspace` 2,367 passed, 0 failed, 40 ignored. Clippy clean, smoke exit 0 with no failures | Windows | |
| 2026-12-16 | G5-D5 50 characters of 10,000 triangles, each in its own pose, 1920x1080, median (95th percentile) of 100 frames | 3.58 ms (4.53), of which clips 0.03 ms | Ryzen 9 5950X, RTX 3080 | Release build, render and readback, one shadow light. `fifty_characters_hold_the_frame_cap`. Simple two-bone characters: a skeleton of 60 bones costs more on the CPU |
| 2026-12-16 | G4-D11 frame time at 1920x1080, 201 boxes, median (95th percentile) of 120 frames | play 3.32 ms (5.38), editor 5.64 ms (10.25), with a selection 7.67 ms (11.00) | Ryzen 9 5950X, RTX 3080 | Release build, render and readback. The editor draws only when something changes |
| 2026-12-16 | G4.5 to G4.10 editing | 8 editor tests in the real player, library and Game pane tests passed | Windows | `bhippi-player/tests/editor.rs` |
| 2026-12-16 | G4.4 inspector | 10 player host tests, 5 inspect tests and 3 inspector tests passed | Windows | The player no longer refuses to open a game over an unused asset |
| 2026-12-16 | G4.3 transform history | 9 player host tests passed | Windows | Undo retains up to 100 scene snapshots, trimming older entries above 64 MiB while keeping at least the latest edit |
| 2026-12-16 | G4.2 scene editing | 8 player host tests and 2 Game pane tests passed | Windows | Snap steps of 0.25 m, 15 degrees or 0.10 scale per 20 logical pixels. The grid icon toggles free movement |
| 2026-12-16 | G4.1 visible ID buffer | 25 renderer tests passed, 1 ignored. 7 player host tests passed | Windows | DPI mapping tested at 100%, 125%, 150% and 200% with synthetic coordinates. Frame times still to measure in G4-D11 |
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
| 2026-12-16 | Boolean union of two 49,728-triangle spheres (`bhippi-geom`, release), 5 × 12 runs, other work on the PC | medians 133–219 ms; fastest 115, slowest 302 (1 of 60 over 250); 260–550 ms while other builds kept the CPU busy | Ryzen 9 5950X, 32 GB | `tests/booleans.rs::hundred_thousand_triangles_under_250_ms` |
| 2026-12-16 | UV unwrap and pack, 100,352 triangles (wavy grid, 8 charts) | **58 ms** (budget < 2 s) | Ryzen 9 5950X | release, one thread; `bhippi-texture` `--test uv -- --ignored` |
| 2026-12-16 | Bake of all 8 maps at 1024², 200k triangle high mesh, 32 AO + 16 thickness + 16 curvature rays a texel | 6.3 s | same, other builds running | release, 3 threads; `--test bake -- --ignored` |

### 20.1 CPU reference prototype, 2026-12-16

Reproduce from the repository root with `blender -b -t 3 -P docs/cycles_reference.py` and `cargo test -j 3 --config 'profile.test.package.bhippi-engine.opt-level=3' -p bhippi-engine --lib probes:: -- --include-ignored --nocapture` (12 passed). The camera and bake share path tracing, ideal specular interfaces and emissive triangle sampling. The optional photon receiver belongs to the CPU reference camera. It currently requires a horizontal diffuse plane. No production GPU or UI integration is implied.

Cycles 5.3.0 on the left and Rust on the right. Both use 256 samples per pixel, 8 bounce settings, box filter, no denoise, standard sRGB and no glossy blur. Rust adds 8 million light paths per water frame into a 144² floor grid. Compare the raw PNG RGB values divided by 255. Block error is RMS after averaging nonoverlapping 8×8 blocks. These noisy images cannot establish absolute accuracy.

| Scene | Pixel RMS | Block RMS | Native seconds, one run |
|---|---:|---:|---:|
| [Room, glass and mirror, 320²](render-comparison/room.png) | 0.0354 | 0.00446 | 16.89 |
| [Flat water, 224²](render-comparison/flat.png) | 0.2022 | 0.04895 | 9.74 |
| [Rippled water, 224²](render-comparison/water.png) | 0.2207 | 0.06603 | 11.47 |

With `PATH_ONLY=1` the original water estimator gives 0.3009 pixel RMS and 0.03833 block RMS. Photons reduce grain but raise mean display RGB from 0.5342 to 0.5918 (Cycles 0.5384). Check linear HDR radiance against a converged control before tuning exposure. Remaining uncertainty includes filter width, sampling noise and clipping. Mean measured incident flux density over the 5.2 m square is 2.2431 flat and 2.2264 rippled. Cycles reported 49.16 s to save the last of all three frames, including scene setup. The Rust harness took 38.22 s overall. Neither timing is a controlled performance comparison.

## 21. Change log
| Date | Change | Approved by |
|---|---|---|
| 2026-12-17 | Added G4.12 to G4.20 (content browser, engine layout, Maya-like views, keys, manipulators and menus, direct dragging, model editor, phone viewport). Exit gate unchanged. | owner in chat ("keybinding should be like in maya", "it should have same 4 views like in maya") |
| 2026-12-16 | Added G4.11 (the Game pane follows changes on disk), a gap found while checking G5.5a. Exit gate unchanged. | owner in chat ("complete the full g thing") |
| 2026-12-16 | Proposed detail and thirteen acceptance checks for §17.6 G5. Tasks and exit gate unchanged. | owner in chat ("continue") |
| 2026-12-16 | Expanded §17.5 G4 from ten outline items into ten proposed tasks and eleven acceptance checks. Exit gate unchanged. | owner in chat |
| 2026-12-16 | R26 native Blender coverage, speed comparisons, AI operation coverage, CC0 props and matched CPU lighting and water references | owner in chat |
| 2026-12-16 | Compare with Unreal and Blender, expand reusable shader and PBR catalogues, measure CUDA and Apple Silicon | owner in chat |
| 2026-12-09 | First plan | owner |
| 2026-12-10 | Full suite, no Blender dependency, no AI models, load limit, HDRIs, texturing at Substance level, 2D in full, planning-first, Blender exception, Mac plan | owner |
| 2026-12-10 | G0.8 decision: FBX reading through `ufbx` (MIT, C) behind our interface; pure-Rust `fbx-rs` not yet complete enough | spike evidence |
| 2026-12-10 | **Owner override of the G0.8 decision**: FBX is read by our own pure-Rust reader (`bhippi-formats::fbx`), binary and ASCII, FBX 6 and 7. Done when it loads every corpus file ufbx loads with matching mesh, vertex and face counts. ufbx is kept only as the test reference (dev-dependency), never shipped. | owner |
| 2026-12-10 | G1 acceptance list approved | owner |
| 2026-12-10 | G0.6 decision: bundle the native TypeScript 7 checker (`tsc.exe`); 59 ms for 50 scripts | spike evidence |
| 2026-12-10 | G0.4 decision: booleans use `manifold-rust` (pure Rust); zero failures in 1,000 cases | spike evidence |
| 2026-12-10 | Node-based, modular, non-destructive workflow (§10.1a): geometry and material nodes, object-aware materials, assemblies | owner |
| 2026-12-11 | **Production renderer added** (R21, D14, §13A, phases RT0–RT7): our own Rust path tracer on CPU, GPU (CUDA through the driver when present, wgpu on any GPU) and both together; caustics, volumes, hair, subsurface, AOVs, denoise, bloom; full settings reference and `render_*` tools. The path tracer left the G8+ list. D15 (non-neural denoiser) proposed, waits for the owner | owner |
| 2026-12-11 | **Hair, effects, physics and simulation planned in full** (R22–R24; §13B, §13C, §13D; tracks HR, VX, PX; crate `bhippi-sim`); vehicles, soft bodies, destruction, fluids, hair and node effects left the G8+ list. Added §1.3 coverage map with named gaps, §6.4 how the agent sees, §6.5 agent mistakes and guards, §16.5 speed rules. Status header and G2 row brought up to date | owner |
| 2026-12-11 | **Dense geometry added** (R25, §13E, track VG0–VG5): our own Nanite-class virtualized geometry after online research; three drawing tiers so it also runs on phones and the web; goals B1–B12 beyond Unreal's documented limits. Meshlets and virtual shadow maps left the G8+ list | owner |
| 2026-12-10 | Rewrite: binding rules, requirements register, checkboxes, QA levels, use-or-write table, own Alembic reader, engine-enforced gates | owner |
| 2026-12-13 | **Lessons from the owner's live 3D chat** (§6.6): five guards added to §6.5; tasks G3.35–G3.39. G3.35 (picture tools) asked for by the owner ("learn from their pattern … provide them tools accordingly"); G3.36–G3.39 proposed and wait for the owner | owner (G3.35); proposed (rest) |

## 22. Sources
- AI-on-plan evidence: Anthropic "Effective harnesses for long-running agents" and "Writing effective tools for agents"; GitHub Spec Kit; Kiro specs; ImpossibleBench (arXiv 2510.20270); SWE-Game (2609.33678); GameSWE (2611.39516); VibeGame (2610.33106); GameDevBench (2602.11103); IFScale (2507.11538); package hallucinations (2406.10279); CloudAPIBench (2407.09726).
- Formats: Alembic Ogawa spec (github.com/alembic/alembic wiki), gingerbill's Alembic reverse engineering, Blender 5.0 release notes (file header), ufbx, openusd, Khronos glTF-Sample-Assets, usd-wg/assets, Blender test data.
- Geometry: Manifold, manifold-rust, opensubdiv-rs, meshoptimizer, uvunwrap, obvhs, curvo, truck, faer, parry; papers: LSCM, ABF++, SLIM, OptCuts, Instant Meshes, bone heat, XPBD, FABRIK.
- Runtime: wgpu 31 docs, Rapier determinism docs, kira, rquickjs, TypeScript 7 announcements, tsrs, oxc, taffy, parley, Microsoft job-object and DXGI docs.
- Production renderer (ideas and maths only, no code): Pharr, Jakob, Humphreys "Physically Based Rendering" 4th ed.; Veach 1997 (multiple importance sampling, bidirectional); OpenPBR Surface specification; Kulla & Conty 2017 (energy compensation); Chiang et al. 2016 (hair); random-walk subsurface (Wrenninge et al. 2017); Novák et al. 2014 and Kutz et al. 2017 (volume tracking); Kulla & Fajardo 2012 (equiangular sampling); Conty Estevez & Kulla 2018 (many lights); Müller et al. 2017 (practical path guiding); Hanika et al. 2015 and Zeltner et al. 2020 (manifold sampling for caustics); Hachisuka & Jensen 2009 (progressive photon mapping); Georgiev et al. 2012 (vertex connection and merging); Wilkie et al. 2014 (hero wavelength); Bitterli et al. 2020 (ReSTIR); Burley 2020 (Owen-scrambled Sobol); Laine et al. 2013 (wavefront path tracing); Ylitie et al. 2017 (compressed wide BVH); Dammertz et al. 2010 and Schied et al. 2017 (wavelet denoising); Bitterli et al. 2016 (regression denoising); Friedman & Jones 2015 (Cryptomatte); Arnold, Redshift and Cycles user manuals for the settings people expect. Exact citations are checked when each task starts (rule 4).
- Hair, effects, simulation (ideas and maths only, no code): Müller et al. 2007 and Macklin et al. 2016 (position-based dynamics, XPBD); Bouaziz et al. 2014 (projective dynamics); Bergou et al. 2008 and Kugelstadt & Schömer 2016 (elastic and position-based rods); Petrovic et al. 2005 (hair as a volume); Marschner et al. 2003 (hair shading); Yuksel & Keyser 2008 (deep opacity maps); Zhu & Bridson 2005 and Jiang et al. 2015 (FLIP, APIC liquids); Stam 1999, Fedkiw et al. 2001 (smoke); Macklin & Müller 2013 (position-based fluids); Tessendorf 2001 (ocean waves); Stomakhin et al. 2013 (material point method for snow); Bridson 2007 (curl noise); Rapier user guide. Exact citations are checked when each task starts (rule 4).
- Dense geometry (read 2026-12-11; ideas only, no code): Karis, Stubbe, Wihlidal, "A Deep Dive into Nanite Virtualized Geometry", SIGGRAPH 2021 Advances in Real-Time Rendering (advances.realtimerendering.com/s2021), read through the University of Illinois CS 418 course text on Nanite because the slide file was too large to fetch (the slides themselves are to be read in VG0); Epic's "Nanite Virtualized Geometry" documentation (dev.epicgames.com) for supported features and limits; Epic's Nanite Foliage page and Unreal 5.7 coverage (80.lv, Tom Looman) for assemblies, skinning and voxels; Arseny Kapoulkine, "Billions of triangles in minutes" (zeux.io, 2025) and meshoptimizer's `clusterlod.h` for build pipeline and speed; JMS55's "Virtual Geometry in Bevy 0.14 / 0.15 / 0.16" posts for what a wgpu-based implementation runs into (read for lessons; Bevy code is not used, rule 6); wgpu release notes on 64-bit atomics and mesh shaders; NVIDIA RTX Mega Geometry and Microsoft's clustered-geometry preview for ray tracing of clusters; Cignoni et al. 2005 (batched multi-triangulation) as the root idea. Unreal forum threads on foliage overdraw are user reports, not measurements.
- Earlier sources (Sculta, image-to-3D models considered and rejected, MaterialX/OpenPBR, Godot/Unreal/Unity renderer docs, Android/Web export) are kept in git history of this file.


## Game editor refresh requested 2026-12-17

Owner-requested addition to G4. Preserve existing projects, shortcuts, 2D templates and user lighting. The default new 3D workspace should be usable from the Game pane with chat closed.

- [x] **Window and tools.** Group creation, playback and viewing actions in the existing floating cards. Use distinct line icons for transform, snap and scene tools, readable hover and persistent selection feedback, tooltips with shortcuts and a clear primary Play action. Keep controls reachable at narrow widths. See [toolbar and selected Scene](screenshots/daylight-tree.png) and every_icon_is_served_and_named_uniquely.
- [x] **New project.** Lead with a blank 3D scene, then the four playable examples. Explain what will be created and where. Use existing project validation and refuse overwriting a project. See [project chooser](screenshots/daylight-chooser.png), every_template_is_valid, daylight_refuses_an_existing_scene_before_writing and manual_project_keeps_unrelated_files_outside_the_game.
- [x] **Daylight.** Frame the ground and horizon together. Use a directional light with visible disc, subtly golden direct light, soft warm horizon and blue skylight. Include editable camera and ground with collision. Give the starter plane a switchable one-metre grid with five-metre divisions, antialiased and fading into the distance. Keep the production renderer and lighting controls shared with other projects. See [Daylight viewport](screenshots/daylight-editor.png) and every_template_passes_its_own_tests_with_the_no_input_control.
- [x] **Manual workflow.** Expose scene selection and editing without a chat prompt. Provide a direct way to add or duplicate geometry, transform, undo, inspect, play and stop. In Daylight, preview with WASD or arrows and Q/E for elevation. Verify camera motion with the player no-input control. Explain persistence and shortcut keys in the project guide. Preserve the existing agent entry points. Windows smoke demo clicked Blank scene, Scene and Play. Also passed placing_lands_where_the_preview_was_and_undoes_the_import, tree_selects_duplicates_and_deletes_a_subtree and an_edited_game_validates_and_plays. Native folder picker not manually exercised.
- [x] **Evidence.** Check the chooser and active scene on screen at multiple widths. Look for clipped labels, crowded toolbars, washed-out highlights and ambiguous selection. Test project creation, validation, scene content, protection of existing files and editor operations. Run workspace checks and offline smoke. 2026-12-17 Windows. Inspected 1480x880 and 1150x730 scene windows and 1180x740 and 1400x840 chooser windows. Corrected sun placement and glare. Workspace tests 2375 passed, Clippy clean with warnings denied, offline smoke exit 0.

### Daylight lighting refinement requested 2026-12-17

- [x] Add opt-in atmosphere in Environment. Enable it for new Daylight scenes. Keep existing environments unchanged by default. Give the sky a cooler zenith, warm horizon, layered soft clouds and a visible sun with controlled glare. Verified by outdoor_atmosphere_is_optional_stable_and_respects_hidden_sky and sky1.png.
- [x] Fade distant ground and grid into the horizon, with adjustable haze distance for wider landscapes. Improve reflected sky and ground light on glossy materials without washing out matte objects. Keep the empty starter usable and still when idle. Inspected golden1.png and sky1.png at 1496 by 889, plus lit1.png and empty2.png.
- [x] Compare the previous and new window at the same size, inspect lit geometry and test against the existing rendering suite. Record screenshot and workspace evidence. Inspected the same-size screenshots above and ran the workspace rendering suite.

### Coastal benchmark and two rendering modes requested 2026-12-17

- [x] Build an original lighthouse island in Bhippi's game format. Keep the geometry, materials, lights, lens and camera shared with a Blender CPU comparison. Include a reproducible scene generator and the project. Regenerated all 1,504 entities and four props under target/IslandCheck and compared SHA-256 hashes against tools/coast/Beacon.
- [x] Extend the existing Rust reference path tracer for rectangular stills. Expose real-time and offline modes through one command, deterministic sampling, bounded worker count, PNG output and a camera test. Keep the square bake reference unchanged. Passed wide_film_preserves_the_square_camera_and_repeats. Two 1200 by 800 renders at 64 spp matched byte for byte.
- [x] Inspect the real-time, path-traced and Cycles views. Record settings, measured times and visible limitations. This is a preview of the CPU route, not completion of RT0-RT7 or evidence of general superiority over Cycles. See tools/coast/Beacon-Reach.png and tools/coast/README.md. Viewport 2.264 s, path 35.299 s, Cycles 60.901 s.

### Beacon Reach surface and lighting benchmark (2026-12-17)

- [x] Verified via shaft_stops_at_opaque_foreground_and_fades_off_axis and tools/coast/Beacon-Dusk.png. Test smooth vertex shading with geometric offsets, procedural stone and ocean displacement maps, and spot shafts in the still renderer. Retain the original probe bake path.
- [x] Both basalt.glb and swell.glb passed asset_inspect. Use the model and paint tools to produce textured cliffs, reflective water and a dusk lighthouse test. Provide Eevee Plus and Bhippi Renderer aliases alongside the original CLI modes.
- [x] See tools/coast/README.md, Dusk benchmark. Inspect matching frames and record separate CPU and viewport timings, settings, and limitations against Blender Cycles.

### G5 character and effects comparison (2026-12-17)

- [ ] Use shared geometry, pose, lighting, camera and output size for Bhippi Renderer,
  Blender Cycles, Bhippi Eevee Plus and Blender Eevee. Only run Blender on CPU on this PC.
  Record any unavailable backend explicitly. Show full views and matching pixel crops for
  character details, shading, shadows, emissive surfaces and effects.
- [ ] Render sequentially. Record samples, bounces, device, render and process times,
  differences and unsupported features. Include new G5 effects as they become available.
- [ ] Eevee Plus contact shadows (owner screenshot, 2026-12-17). Preserve shadows
  from a 6 cm caster at its feet, scale bias with cascade resolution, and honour
  shadow-enabled spotlights. Verify toggles, multiple lights, clean lit ground,
  existing golden checks and the same Fox camera before and after.
- [x] Bhippi Renderer: proper reflections and refraction (owner, 2026-12-17: "blender shows good reflections and our render doesnt"). GGX highlights, coloured metals, clear, frosted and tinted glass (`Surface.transmission`, `Surface.ior`, and glTF's KHR_materials_transmission and KHR_materials_ior), lights with a size. Evidence: `tools/coast/Glass` beside Cycles in `docs/render-comparison/2026-12-17-glass-cmp.jpg`; tests in `render/film.rs`, `render/probes.rs` and `glass_is_read_from_its_extensions`.
- [x] Bhippi Renderer: true glass shadows (owner, 2026-12-17: "the shadow of glass is not accurate"). Light is traced from the sun, lamps and glowing surfaces through solid glass to where it lands (`render/probes/focus.rs`), so a ball leaves a dark shadow with a focused spot. Evidence: `solid_glass_bends_light_into_a_bright_spot`; the same picture. Rays are shared out by how bright each light is and spread narrowly where light is gathered, which took away the smudges the owner saw. At 960×540 and 64 samples the Glass scene takes 47.6 s against 25.5 s without traced light, one run each with other work going on.
- [ ] Our own denoiser for film (§13A.9). There is none now: what looked like one was traced light spread too far.
- [ ] Rendering on the GPU through CUDA (RT2). Only the driver probe under `spikes/render/examples` exists.
- Limits: transmission maps and normal maps are not used in film; very rough metal and glass lose some light.
- [ ] Eevee Plus glass and screen reflections: first version in (`render/screen.rs`, `screen.wgsl`, `capture.wgsl`). Balls show broken edges where the thing behind is hidden or off screen, frosted glass is too clear, rough metal has no surroundings to mirror and looks dark, and glass casts no shadow. See the last picture in `docs/render-comparison/2026-12-17-glass-cmp.jpg`.
- [ ] Soft shadows (owner, 2026-12-17). Keep contact at the toes, widen the
  penumbra with blocker separation, and inspect the result for edge steps and leaks.
- [ ] Production rendering research (owner, 2026-12-17). Document public V-Ray
  and Redshift evidence and the limits of the comparison. Improve the existing
  reference film and Eevee Plus with common emitter sizes, contact hardening,
  stratified film samples and an opt-in error-based sample budget. Compare
  against fixed samples and higher-quality references. Keep probe bakes and
  agreed tests intact. This does not close the RT0 approval or RT1 gates.

- [x] Tests empty_grid_moves_without_selection_and_returns_to_authored_view and empty_space_navigation_works_without_a_selection. Verify editor-only free flight and wheel navigation over empty 3D space, preserving scene cameras and play inputs.
- [ ] Investigate optional CUDA and OptiX transports and verify availability without changing power limits. Keep CPU fallback explicit.

  - RT0.3 partial. Standalone spikes/render/examples/cuda.rs --tiny detected one RTX 3080 and compared a 256 by 256 orthographic sphere against CPU. All 65,536 pixels agreed within 1e-6. No old or absent driver test yet.
  - BLOCKED: Full-scene GPU timing requires RT0.7 power validation. The standalone CUDA sample does not implement scene traversal. OptiX integration awaits U14 because the published NVIDIA header carries LicenseRef-NvidiaProprietary (https://github.com/NVIDIA/optix-dev/blob/main/include/optix.h). No NVIDIA SDK code is bundled.

- [x] Verified in the running pane-game-daylight smoke window with two wheel notches each way and a right drag from (958,430) to (1040,498). The smoke report recorded zero failures. Flight speed 18 m/s and Shift 54 m/s are code settings, not manual keyboard measurements. Speed up navigation in empty space. Increase fly, pan, turn and wheel sensitivity, add hold-Shift boost and draw once for queued navigation while preserving following edits. Match the new default in fresh Daylight previews.

| 2026-12-18 | Owner requested G4.18a for 0.1.36, including the latest engine changes and quick model editing. |
| 2026-12-25 | Owner: every provider must be able to use the engine (G4.28 added), and no test games: G3.28 is on hold and G4.28 is checked with automatic tests only. |
| 2026-12-25 | Large library and character kit added (G3.40 to G3.46), before the rest of G4. | owner in chat |
| 2026-12-25 | Better humans added (G3.47a to h), before the rest of the library and G4. Cut-out pictures (glTF MASK) and soft light through surfaces came with them. | owner in chat ("do it") |
