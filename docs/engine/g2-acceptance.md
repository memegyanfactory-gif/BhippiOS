# G2 acceptance tests (engine core, Game pane, AI loop)

Status: **approved by the owner on 2026-12-10** (engine plan task G2.0, §16.2). After approval these are not edited to make them pass (engine plan rule 7); changes go through the owner.

Each line becomes an automated test unless marked *manual*. IDs are `B1…` (G1 used `A1…`).

## World core and project files (G2.1–G2.3, G2.25)
- [ ] B1 Entities keep stable IDs across save, load and hot reload; a scene saved and loaded again is byte-identical (round-trip test on every template scene).
  Progress (2026-12-10): save and load part done in G2.1 (`scenes_round_trip_byte_for_byte`, `deep_trees_round_trip`); hot reload waits for G2.8, template scenes for G2.23.
- [x] B2 Change ticks: a system that reads a component sees exactly the entities changed since its last run (unit tests with add, change and remove in one frame). — evidence: `world::tests::readers_see_exactly_the_changes_since_their_last_read`, `removed_then_added_again_is_a_change_and_a_flash_is_nothing` (2026-12-10).
- [ ] B3 Every project file kind (`game.json`, `*.scene.json`, `*.prefab.json`, `*.ui.json`, `*.mat.json`, `plan.json`) has a JSON Schema produced by `schemars`, and every template file validates against it.
  Progress (2026-12-10): every kind has its schema (G2.2, `every_kind_has_a_valid_schema`, `examples_pass_the_check_and_the_schema`); the template files come with G2.23.
- [x] B4 A file one version older than the engine is migrated forward automatically; a file from a newer version is refused with a clear message naming both versions. — evidence: `files::tests::older_files_migrate_forward_and_newer_ones_are_refused` (a version-1 file brought to a version 2 by a migration step; a version-2 file refused by version-1 checks, naming both) (2026-12-10). Every kind is still at version 1, so no real migration exists yet; the framework is what G2.2 delivers.
- [ ] B5 Validator: a misspelled component, a dangling reference, a file in the wrong folder, a wrong file name and an unused asset each give one error in the §6.2 format (`code`, `where`, `message`, `did_you_mean`, `fix`); the misspelled component's `did_you_mean` names the right one.
- [ ] B6 The generated schema docs in `docs/engine/` match the code (`cargo xtask` check fails when they are stale).

## Player, frames and determinism (G2.4–G2.6, G2.29)
- [ ] B7 `bhippi-player` runs in editor-hosted, headless and standalone modes from the same binary; headless runs with no window and no GPU surface.
- [ ] B8 A player that crashes (a test script calls an abort) is restarted by the host, the error is shown in the pane, and Bhippi keeps running.
- [x] B9 Frame transport at 1080p: ≤ 4 ms per frame end to end on the owner's PC, measured and recorded in §20. — 0.59 ms (release, 2026-12-11, `frames` timing test).
- [ ] B10 Input sent from the pane (keys, mouse, touch) reaches the game within one frame (round-trip test with a script that echoes input).
- [ ] B11 Determinism: the same seed and the same recorded input give the same state hash after 10 000 fixed steps, in three runs and across a player restart, for every template.
- [ ] B12 Frame stepping: `game_step { frames: n }` advances exactly n fixed steps; the state hash equals that of n steps of a normal run.
- [x] B13 Player cold start in the editor < 1 s (measured, §20). — 45 ms best of 3 (`cold_start_is_under_a_second`, 2026-12-11).

## Engine systems (G2.7, G2.10–G2.15)
- [ ] B14 Physics: a dropped box comes to rest on the ground within 2 s of game time; a raycast down from above it hits it; 3D character, platformer and top-down controllers each walk, stop and stay on a slope (scripted tests, 3D and 2D).
- [ ] B15 Input actions: one action bound to a key, a gamepad button and a touch zone fires from each (simulated devices).
- [ ] B16 Audio: a sound plays, music loops, and a 3D sound's volume falls with distance as configured (measured from the mixer output in a headless test).
- [ ] B17 UI/HUD: an anchored label, image and button keep their anchors at three window sizes and in phone portrait; a button click runs its script (golden images and a scripted click).
- [ ] B18 Particles: the fire, smoke and sparks presets emit, move and die as configured (particle counts over time) and render (golden images).
- [ ] B19 2D: sprites, an atlas, a square tilemap, sprite animation and 2D physics work in the 2D template (golden images and scripted tests).
- [ ] B20 Renderer: point and spot lights light a scene, cascaded shadows cover near and far objects, and the sky shows (golden images, threshold as in G1.15).

## Scripting (G2.8–G2.9, G2.29)
- [ ] B21 Scripts run sandboxed: no file or network access, a memory and stack limit, and an endless loop interrupted within one frame with a clear error naming file and line.
- [ ] B22 `Math.random`, `Date` and timers are seeded, so scripts are deterministic (covered by B11).
- [ ] B23 `engine.d.ts` is generated from the Rust API and type-checks every template script with zero errors.
- [ ] B24 A type error reaches the agent as file, line, column, message and a suggested fix, in the §6.2 format.
- [ ] B25 Hot reload: saving a script applies in < 150 ms from save to running, and the entities keep their state (position, a counter) across the reload.
- [ ] B26 Type check of 50 files < 1 s warm (measured, §20).

## Game pane (G2.16, G2.27)
- [ ] B27 The pane shows only the viewport and Play by default; Pause, Step and Stop appear while playing; More holds the other panels, none open by default (smoke `pane-game-playing` screenshot).
- [ ] B28 Stop restores the scene exactly: the state hash after Stop equals the one before Play.
- [ ] B29 Device chip: Desktop, Phone portrait and landscape, and Tablet show the right size with safe areas; touch emulation works in phone mode.
- [ ] B30 Empty state ("Describe a game in chat, or open a project", template tiles) and the Plan panel render cleanly (smoke `pane-game-empty`, `pane-game-plan`; *manual* look by the owner, rule 10).
- [ ] B31 Idle editor: 0 % GPU from the pane after 1 s without input (no redraws), measured like G1 A18.

## Plan, tools and gate (G2.17–G2.22, G2.28)
- [ ] B32 `game_plan_write` creates `plan.json` and renders `PLAN.md` with every part of the §7.2 outline; requirements are numbered `G-R…`.
- [ ] B33 Only the verifier sets `passed`: an agent's edit that marks a test or task passed in `plan.json` is rejected and reported.
- [ ] B34 `game_new` refuses to start without an approved plan (size M and L), and starts at once for size S after the plan is shown.
- [ ] B35 Locked tests are read-only to the agent: writing a locked `tests/*.test.ts` fails with a message pointing to `game_plan_amend`; an amend without the user's OK does not unlock it.
- [ ] B36 `game_phase_complete` fails unless `game_phase_check` passed, and the failed check lists the exact failing items from §7.5.
- [ ] B37 Replay control: a replay that passes with its recorded input fails when run with no input; a test that also passes with no input makes the gate fail ("this test checks nothing").
- [ ] B38 Every requirement of a phase must map to at least one passing test; an unmapped requirement or an open `NEEDS CLARIFICATION` fails the gate.
- [ ] B39 `game_status` returns the project, phase, next task, its rules and failing checks; `engine_docs` answers an unknown name with `did_you_mean`.
- [ ] B40 QA levels 0–2 run what §7.6 lists; at level 2 a fresh-context reviewer session sees only the plan, code and evidence, and can report gaps but cannot tick anything.
- [ ] B41 `game_blocker` shows the blocker in the Plan panel and the agent can move on; `game_plan_amend` of scope waits for the user's approval.

## Templates and export (G2.23–G2.24)
- [ ] B42 The four templates (3D runner, 3D physics puzzle, 2D platformer, 2D top-down) open, pass the validator, and are playable (a scripted replay reaches the end of their first loop).
- [ ] B43 Windows export: each template exports to `.exe` + data; the exported game starts on this PC without Bhippi or any install, and its first frame matches the in-pane frame (golden image).

## The AI loop end to end (exit gate)
- [ ] B44 From one chat message each and no manual help, an agent writes a plan and produces the four games (3D runner, 3D physics puzzle, 2D platformer, 2D top-down) phase by phase, each passing its gate, with up-to-date `PLAN.md` and `docs/`, exported to `.exe`. Run with at least one provider; the GameBench harness (G2.26) records the runs. (*manual* review of the four games by the owner.)
- [ ] B45 A second agent on another provider continues one of those games from `plan.json` alone, in a fresh chat, and passes its next gate.
- [ ] B46 GameBench: the harness runs its first 8 briefs headless and writes a score per brief and provider (G2.26).

## Documentation (G2.30)
- [ ] B47 The user guide has a Game pane section that matches the shipped pane (*manual* check by the owner).
