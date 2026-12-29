# Bhippi OS — instructions for AI agents

Read `docs/HANDOFF.md` first. It has the project summary, the owner's rules and the checks to run before every commit.

**Finding code: read `docs/CODEMAP.md` before searching.** It lists every crate and every Rust file with its purpose and main public items, so you can go straight to the right file. It is generated: after adding, moving or renaming files run `cargo xtask codemap` and commit the result (`cargo xtask codemap --check` says whether it is stale).

## Plans: the source of truth for big work

| Plan | Read it when |
|---|---|
| `docs/game-engine-plan.md` | Any work on the game engine, the 3D/2D creation suite, the 3D file viewer, formats, or the Game pane. Start with its §0 rules and §17.0 phase table |
| `docs/mac-plan.md` | Anything on macOS: building Bhippi on a Mac, iOS apps, the iOS Simulator, signing, the engine on Mac, the load limit on Mac |
| `docs/ui-fixes-plan.md` | App polish and bug fixes listed by the owner |
| `docs/mobile-dev-plan.md` | The Mobile pane |
| `docs/ui-mix-plan.md` | The owner's mix: floating project bar, calm chat tiles, provider picker (design in `docs/ui-feel/`) |
| `docs/media-tools-plan.md` | Picture, video and sound tools for every agent (contact sheets, key poses, clips) |
| `docs/video-plan.md` | The Video section: timeline, preview, agents that edit, export. Its working mockup is `docs/video/index.html`. Not built yet: the owner looks at the mockup first |
| `docs/local-models-plan.md` | Open models on this PC (Qwen4 and others): loading, context, speed, tools, the glow, other apps' addresses |
| `docs/qp-plan.md` | QP, the quality pass (the chat's QP button): stages, benchmark, fresh reviewer |
| `PLAN.md` | The app overall |

Plans use checkboxes. `- [ ]` is not done; `- [x]` is done and has evidence (a test name, command output or screenshot) written after it. Tick boxes as you finish work, in the same commit.

## Rules that always apply

1. Build what the plan asks for. Missing from the plan? Add it to the plan first.
2. Never tick a box without evidence. Never invent crates, versions, APIs or results; write `[unverified]` instead.
3. Stuck? Write `BLOCKED:` with the reason under the task and move on. Do not fake it.
4. Do not edit agreed acceptance tests to make them pass.
5. Do not break Windows when working on macOS (and the reverse).
6. Weak power supply: at most 5 parallel helpers, `CARGO_BUILD_JOBS=3` each when parallel, no heavy GPU work on the owner's PC.
7. When something major is built, update the matching plan's checkboxes and `docs/mac-plan.md` §1 and §10 in the same commit.
8. Before committing: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and the smoke run in `docs/HANDOFF.md`.
9. Disk: build output must not pile up on drive C (it filled to 0 bytes once). In a worktree build through `cargo-slot.ps1`, which puts `target` on `D:\BhippiBuild\<worktree>`. When your work is merged, delete your build folder; Bhippi deletes a sub-chat's `target` itself after a clean merge.
10. Never put the owner's email, tokens or keys in code, logs, commits or outside requests.
11. Every piece of UI must look finished and clean (owner, 2026-12-10). Before calling any UI done:
    - Controls are **icon buttons with tooltips**, not rows of plain text buttons. Missing icons get added to `crates/bhippi-ui/src/icons.rs` (same line style).
    - Related controls sit in **grouped cards or pills** (raised surface, hairline border, rounded), with dividers between groups and even spacing from the theme constants.
    - Numbers and facts are shown as **label / value pairs** (muted label, clear value), never one long run-on line.
    - States are visible (pressed buttons, loading and error states with an icon and a short message).
    - It stays still and sharp while resizing, and does no work when nothing changes.
    - Take a **screenshot and look at it** before ticking the box; fix anything cramped, misaligned or noisy.
