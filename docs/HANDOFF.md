# Bhippi OS — hand-off for the next AI

Written 2026-11-27, updated 2026-12-26. Read this first, then `PLAN.md` (§11 status), `docs/nexa-restyle-plan.md`,
`docs/pets-plan.md`, `docs/USER-GUIDE.md`.

## Plans to read (added 2026-12-10)

- `docs/game-engine-plan.md` — the game engine and creation suite (rules in §0, progress table in §17.0).
- `docs/mac-plan.md` — everything for macOS and iOS; read it first on a Mac.
- `docs/qp-plan.md` — QP, the quality pass (2026-12-26): the chat's QA button rebuilt; what is proven and what is open is in its §6.
- `docs/ui-fixes-plan.md` — app polish and bug fixes the owner listed.
- `AGENTS.md` — the short rules every agent follows.

## START HERE: state on 2026-12-26, 03:50 (paused by the owner)

The owner paused all work to change the account. Nothing of ours is running. Wait for the owner to say go on.

Everything is committed and pushed to `main` (`6ce1f3d`, then handoff notes in `8ab7233`), by the owner's word,
**before the full tests had run**. Branch `feat/engine-g4-providers` is at the same commit.

**Do not publish or install until the owner says yes** ("when everything is done wait for my approval for
installing"). The owner's app has "install on quit" on, so publishing alone could install it. Committing and pushing
the branch is fine. Installed today: v0.1.42, which still has the crashes below.

### What is new since v0.1.42

| Part | State |
|---|---|
| Crashes: a popover inside a popover (picture viewer right-click, editor menus); shortened text with letters of several bytes (gpui itself, mended in `vendor/gpui`, see its `BHIPPI.md`) | fixed; the second is rechecked, the first is waiting for the right-click pass |
| Model picker: round accounts with limit rings, every effort level in one row, Ultracode switch (U34) | built, looked at in the chat; still to look at in the narrow Orchestrator panel |
| Orchestrator voice (U35): each sentence spoken as it is written, never silent, the last answer stays on the card | built, a spoken turn run with the demo agent; real sound and real accounts not tried |
| Saves no longer wait for the disk (`synchronous = NORMAL`): median button 54 to 15 ms. A power cut may lose the last moments: tell the owner | measured on 4 screens |
| Clear browsing data froze the window 20 s (window and browser waited for each other): now in the background | built, not tried by itself |
| Chosen options in Settings ringed in blue; New project and sub-chat say what is missing | built, looked at |
| People: skin from CC0 photographs, own hair system, 16 library people remade, `docs/library-review.html` renewed | built, looked at; G3.47 boxes not ticked yet |

Checks so far: fmt and clippy clean on the pushed code. The app, screen, editor, voice and store tests passed
before the last small edits. **The full tests never ran**: they were stopped while still compiling. GitHub's own
check of `main` was not looked at.

### Where the two stopped jobs are

- **Every test**: start again with `cargo test --workspace --no-fail-fast` (`CARGO_BUILD_JOBS=3`). Test result files
  from 2026-12-25 in old scratch folders are out of date: five failures named there were mended since.
- **The button presser**, second pass with right-clicks, demo data only: 116 of about 250 screens done, no crash, no
  hang. Go on with `BHIPPI_PRESS_GO_ON=1 python tools/press/press.py run` (it does only the unfinished screens), read
  with `python tools/press/press.py report`. Results: `D:\BhippiBuild\press\out`; first pass in `out-1` (7,877
  buttons on 250 screens, one crash, mended). Its app is older than the "Chosen options" row above.

### Next, in this order

1. Run every test and mend what fails; look at the check of `main` on GitHub.
2. Finish the button run and read it: crashes, hangs, slow and dead buttons. Mend them, press those screens again. Look again at
   `nav-project` (3.3 s once on `panes`, 0.04 s before).
3. Tick U33.3, U34, U35 (not U35.8, that is the owner's), U36 and G3.47 a to i in the plans, each only with evidence.
4. `cargo xtask codemap`, fmt, clippy, tests, smoke. Commit the mends and push.
5. Tell the owner what is in it and **ask before** merging to `main`, publishing and installing. Then: back up
   `%APPDATA%\BhippiOS\bhippi.db`, check no chat is working, publish, install, confirm the version.
6. After the install: delete `D:\BhippiBuild\press`. Ask before touching `bhippi.db.before-cleanup` (4.2 GB on C).
7. Then `docs/media-tools-plan.md` (picture, video and sound tools for every agent), the rest of the 3D library
   (G3.41 to G3.46), what is left of G4, then G5.

### Rules from the owner's latest messages

- No test games on any account until the owner asks. Prefer the demo agent over their accounts.
- Everything must work for every AI provider, not only Claude.
- What matters most to the owner: no button may crash the app; voice that answers at once and shows it; realistic people.
- The owner's own programs (ComfyUI, another project's builds) share this PC: never stop them; builds with
  `CARGO_BUILD_JOBS=3` and low priority.
- The owner writes short messages: answer in plain words, say what is not checked yet.

## What the project is

A private, personal Windows desktop app, **100% Rust** (GPUI 0.2.2 pinned, no Electron, ever),
that runs many AI coding CLIs (Claude Code, Codex, OpenCode, Gemini, Kimi, Grok, …) in many chats
and projects, with panels (terminal, editor, diff, browser, usage, tasks), an Orchestrator bubble
(double-tap Ctrl), voice (wake word "Chamunda"), pets, computer use, a notification-area icon and
self-updates from the private GitHub repo `memegyanfactory-gif/BhippiOS`.

- Repo: `D:\Projects\Bhippi OS`. Last release: **v0.1.42** (commit `6a595fb`, branch `main`),
  installed on this PC at `%LOCALAPPDATA%\Programs\Bhippi OS`.
- Look: copy the friend's app **Nexa** in layout/motion, keep Bhippi's colours; toxic-green accent
  #3BE47A used sparingly (2–5%); logo "Branch B" (`crates/bhippi-ui/assets/brand/src/`).
- No OS-desktop layer (wallpapers/dock/widgets were removed on purpose).

## Rules the user set (keep them)

- **Weak power supply.** `.cargo/config.toml` has `jobs = 6`. When several builds run in
  parallel, prefix each cargo command with `CARGO_BUILD_JOBS=3`. Never more than 5 helpers.
  GPU must stay under 200 W: no GPU work; Blender renders CPU-only. Ask before changing system
  power settings.
- Characters/pets are **original designs** (no Marvel/DC/anime/Rick and Morty likenesses).
- Never put the user's email/tokens into logs, commits or external requests. Keys live in Windows
  Credential Manager.
- Commit messages end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` (or the
  model you are).
- Don't leave windows popping up while the user works; do one visual check at the end of a batch.
- Publishing from this PC (**on hold: ask first**, see START HERE): `.\scripts\publish.ps1 <version>` (runs fmt, clippy,
  tests, builds, signs with `%USERPROFILE%\.bhippi\release-signing.key`, pushes, uploads the
  release). It needs a clean working tree. Then install: quit Bhippi
  (`bhippi.exe --quit`, it hides to the tray otherwise), run
  `target\dist\BhippiOS-Setup-<v>.exe --silent`, start it from the Start menu, check the window
  is visible.

## Checks before any commit

```powershell
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --no-fail-fast
cargo build -p bhippi -p bhippi-fake-agent
$env:BHIPPI_OFFLINE="1"; .\target\debug\bhippi.exe --smoke   # must exit 0
```

`bhippi.exe --smoke` with `BHIPPI_SMOKE_SHOW=<mode>` shows a screen for screenshots (modes are
listed at the top of `app/src/smoke.rs`). Screenshot helper scripts lived in the old session's
scratchpad; `scripts/record-window.ps1` records a window.

## State (updated 2026-11-28, v0.1.6)

All four stopped helpers were finished and merged into `main`, plus an audit pass:
pets (wall-climbing cat, hero moves, Nightcape, per-pet carry weight/wriggle, all pets kept
inside every monitor's work area), several Claude/Codex accounts (own `CLAUDE_CONFIG_DIR` /
`CODEX_HOME`, fresh-profile sign-in, auto-switch on limits, one picker tile per account),
voice conversation + computer-use overlay, the real code editor (tree-sitter, multi-cursor,
find/replace, Ctrl+P, find in files, Problems, wrap, reload on disk change), the model picker
letting a started chat switch provider (hand-over with a summary), ACP adapter fixes (Gemini
models, Grok `authenticate`, Antigravity `--process-per-session`, cached model probes, a
"Not working" provider state), agent questions (Claude AskUserQuestion, Codex user input),
attachments/images, archived chat restore/delete, Hand off search, "Focus one project",
Codex sub-agents in Tasks and a cost estimate for the Orchestrator budget.

0.1.7 (2026-11-28): the chat behaves like Claude's app (see `docs/chat-plan.md`: labelled steps,
live activity line from Claude's own `task_summary`, messages sent mid-turn, task and plan cards);
second accounts sign in through a private browser window with the resolved CLI path; Bypass can be
switched on in a running chat; compact background tasks; errors are logged.

Brain (2026-11-28, branch work after 0.1.8): the Orchestrator has a memory (`bhippi-store`
`memories` table, rules in `crates/bhippi-core/src/brain.rs`, Settings › Memory), learns after
each exchange through its own agent (`ask_agent`), records chat activity, and gets a personality
(Settings › Voice › Personality). Spoken replies are a short `<say>` gist
(`crates/bhippi-protocol/src/spoken.rs`); the bubble shows it as a caption over the full answer.

0.1.8: branches named for the work by the chat's own provider/model after its first turn
(placeholder `new-chat-…` until then; planets are only chat names).
0.1.9 (2026-11-28): Orchestrator brain (Settings › Memory), personality, short spoken gists,
custom wake/stop phrases ("Chamunda stop"); no default Orchestrator budget or chat cap; file
cards + side file view; message hover actions (Fork / Rewind with code checkpoints / Edit /
Copy, reply Copy/Retry, Ctrl+F, Esc Esc); auto plans with a pinned live task card + QA passes
button; Diff sideways scroll + a full UI quality pass (`docs/qa-pass.md`); tables sized to
content with sideways scroll; steady scrollbar while streaming; looping animations on the
~30 fps ticker; Phone mode (`docs/phone-mode-plan.md`, crate `bhippi-phone`) — not yet tried
with a real phone.

Token overhead (2026-11-29, `docs/token-audit.md`): Bhippi's MCP tools and instructions per
request cut by about half (project chat 3,065 → 1,465 est. tokens), Claude runs with
`ENABLE_TOOL_SEARCH=true`, and `chats::tests::token_budget_per_chat_kind` fails when a project
chat's tools pass 1,600 est. tokens. New tools: one-sentence descriptions, shared rules in the
server instructions, gated by settings.

Smoke data folders are now unique per run (no more PID reuse); `%TEMP%hippi-smoke-*` were
cleaned on 2026-11-28.

## Known open items

- Engine tests: `point_and_spot_lights_light_the_dark` once spun for 19 minutes in a full run (2026-12-18).
  Reproduced the same day: the engine's unit tests at default threads stalled past 5 minutes (every
  render test and even CPU-only script tests "running for over 60 seconds") while many tests opened a
  GPU device at once. Fixed with one device per test process at a time
  (`crates/bhippi-engine/src/gpu_turn.rs`, test builds and the `gpu-test-turns` feature only): the
  same run now ends in about 2 minutes.

- Taskbar pin may still show the old planet icon (Windows cache): unpin and re-pin.
- Not tried with real signed-in CLIs yet: Codex turns and limits, a real second Claude
  account and its auto-switch, Grok/Gemini/Kimi through ACP, agent questions and image
  attachments against the real CLIs, the voice conversation with a real mic and Deepgram.
- The Orchestrator bubble has no attach button; ACP agents can't ask questions (client
  doesn't offer that ACP feature).
- Codex usage limits were only built from its schema (Codex not signed in here).
- Agent features (sub-chats, subagents, usage) mostly tested with the demo agent.
- User still to do: add a read-only GitHub token in Settings › Secrets so in-app updates work;
  optionally download the Whisper model in Settings › Voice.
