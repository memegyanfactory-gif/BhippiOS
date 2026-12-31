# Bhippi OS — hand-off for the next AI

Written 2026-11-27, updated 2026-12-29. Read this first, then `PLAN.md` (§11 status), `docs/nexa-restyle-plan.md`,
`docs/pets-plan.md`, `docs/USER-GUIDE.md`.

## Plans to read (added 2026-12-10)

- `docs/game-engine-plan.md` — the game engine and creation suite (rules in §0, progress table in §17.0).
- `docs/mac-plan.md` — everything for macOS and iOS; read it first on a Mac.
- `docs/qp-plan.md` — QP, the quality pass (2026-12-26): the chat's QA button rebuilt; what is proven and what is open is in its §6.
- `docs/video-plan.md` — the Video section (2026-12-26): being built since 2026-12-27.
- `docs/media-tools-plan.md` — picture, video and sound tools for every agent; built in a chat of its own.
- `docs/ui-fixes-plan.md` — app polish and bug fixes the owner listed.
- `docs/vehicles/FLEET.md` — the 3D fleet: about 400 vehicles in fourteen groups, made by `crates/bhippi-vehicle`.
- `AGENTS.md` — the short rules every agent follows.

## This PC was formatted after 2026-12-31: how to go on

- Everything the app is built from is on GitHub (`main`). Clone it to `D:\Projects\Bhippi OS` and build as in README.
- A private backup was made on drive E, `E:\Bhippi-backup-2026-12-31`: `git/BhippiOS-all.bundle` (every branch, also the
  ones never pushed; unfinished edits of old worktrees are under `refs/safety/format/`), `BhippiWebsite` (the website's
  source, in no git), `BhippiBuild` (drafts, tools, the website's finished models in `website-3d`), `appdata` (chats
  database, media, library) and `claude` (memory, skills). The repository is public: none of this belongs in it.
- Not in the backup: the release signing key (`%USERPROFILE%\.bhippi\release-signing.key`). The owner copies it by hand.
  Without it no update can be signed that installed copies accept.
- Fonts (`D:\BhippiBuild\fonts`) are downloads and can be fetched again.

## START HERE: state on 2026-12-30, version 0.1.48

0.1.48 brings the whole 3D library into the program (engine plan G3.48 to G3.56; section "The 3D library" below):

- 416 vehicles, 27 buildings, 89 street pieces, 29 stones, 32 pieces of furniture, 74 plants and 486 layered materials on the
  Library panel's shelves, and for every agent: search, look from all sides, change any setting, add. The program carries
  what they are made from, not the finished models;
- any material on any part of any model (component `looks`), with its layers and settings: by an AI (`material_search`,
  `material_read`, `material_put`, `material_take_off`) or by hand from the Library panel, on the chosen object, on one
  part of it, or dragged onto a thing in the scene; every step can be undone (`Command::SceneLay`);
- the project template "Ready World": a harbour town with an airfield, a camp, a farm and a launch site, 500 kinds of
  pieces. Only what shows from where somebody is gets its model, the nearest first, while the world already runs; models
  nobody sees leave the video memory again;
- finished models from the owner's website, https://bhippi.com (live since 2026-12-30, 736 models): Download beside the
  turning model (`crates/bhippi-game/src/pieces/online.rs`, engine plan G3.56). Without a network every piece is made on the
  PC. The website is built in a chat of its own (`D:\Projects\BhippiWebsite`, its guide `BHIPPI-OS-LIBRARY.md`).

The owner's rules of that day: no more buildings, no more materials; no material or texture of a finished piece is changed;
no model made by Codex anywhere.

### 0.1.47

0.1.47 joins everything that was finished on other branches (`docs/ui-fixes-plan.md`):

- a new launch splash: a cursor draws it, a loop of lights, and a flight through it into the app (U50);
- `/compact` with the models on this PC, and room made by itself in time (U51), found in the owner's Mistral 5 Nano run;
- the faster git panel, the terminal switcher, Mission Control and the browser's new reading tools (U40 to U43);
- more picture, film and sound tools (`docs/media-tools-plan.md`);
- what held an AI back in the game engine: imports between scripts, time and memory, own folders, a ball over
  headlights, a HUD that fits every window (U52; what is still missing is U53);
- `scripts/model-report.py`: one page on what an open model did in a chat (`docs/model-runs/`), for the owner's videos.

Not tried yet: U51 with a real model on the graphics card. Left out on purpose: `docs/new-readme` (waits for the owner's
pictures).

### 0.1.46

0.1.46 mends what the owner met in 0.1.45 (`docs/local-models-plan.md`, last section): OpenCode vanished because a trial
had updated it; Open Models listed OpenCode's online models; a chat failed on a signed-out account though others worked;
every message in a folder with 1.9 GB of new renders waited 20 s. **Never let a trial (`--smoke`) change this PC's
programs, and check the installed app itself after an install.**

### 0.1.45

0.1.45 brings the open models (`docs/local-models-plan.md`, `docs/local-models/HANDOFF.md`), the video editor
(`docs/video-plan.md`) and the picture, sound and 2D tools together in `main`. The owner said on 2026-12-29: push, commit
and install it. Next: the new README with pictures from the installed app (`docs/readme-plan.md`).

### What is new since 0.1.44

| Part | State |
|---|---|
| Open models on this PC: Get models (search and download from Hugging Face), Qwen4, Mistral 5 Nano and any GGUF model, with Bhippi's tools | nine real chats each with Qwen4, Mistral and Gemma 3 4B (table in the plan); Gemma is too weak for most of them |
| Every panel, the terminals and the phone reachable by every agent | tests; used in those chats |
| Video editor: timeline, preview, eleven tools for agents, export up to 4K on the graphics card | 4K project exported in 96 s instead of 1,130 s; playback stutters with eight full-size layers on each other |
| Downloads go on after a power cut | test; not yet seen to the end with a real damaged download |

### Checks on this version

0.1.46: `fmt`, `clippy -D warnings`, build and `--smoke` exit 0. Full suite 2026-12-29 at the lowest priority beside another
build: 137 programs, **3,946 passed, 2 failed**, 69 ignored. Both ran out of time (`gpu_turn::one_thread_at_a_time…`,
`mix::two_hundred_at_once`: 5 s allowed, 0.8 s alone); each passes by itself. Run `bhippi-film` with `--test-threads=10`.

`cargo test -p bhippi-core --test steering_live -- --ignored` tries Stop, messages meanwhile and monitors with the real
Claude Code on its smallest model (a few cents). Use it after every change to `lib.rs`' turn handling or the Claude adapter.

### The 3D library: fleet, buildings, plants, a world, materials (branch `feat/vehicles`, 2026-12-30)

The owner asked for 15 vehicles first, then for 300 to 400 of every kind, inside and outside, all at the cars' quality; then for
buildings, trees, roads, stones and one world made of all of it; then for a library of layered, procedural materials.

- **See them:** `python docs/vehicles/serve.py` in the branch's folder, then http://localhost:8731 (Python's own
  `http.server` turned some of the page's many questions away and left it black). The page's data (about 6 GB) is not in
  git: `vehicles FILE --viewer docs/vehicles/data` makes a piece again, `python docs/vehicles/viewer/pack.py --thumbs`
  its picture. How: `docs/vehicles/FLEET.md`.
- **Made by** `crates/bhippi-vehicle` from one settings file each (`vehicles/*.vehicle.json`, shared parts in
  `vehicles/kits/`). Guide `docs/vehicles/SETTINGS.md`, what a file holds `CONTRACT.md`, paint and wear `SHADING.md`,
  every piece with its numbers `PIECES.md`.
- **In the engine:** car paint, live mud, dust, scratches and dents, lamps, moving parts, places to sit; the pieces are in
  the library on fourteen shelves, made when they are added (engine plan G3.48 to G3.49c say what is proven and what is not).
- **The owner's rules for them:** the cars are the yardstick for every piece; no "Bhippi" on or in a model, so that people
  can use them freely; not too clean (grime, chips, skid marks); photos of real things are the measure, not Codex's cars;
  every lamp must switch on.
- **Buildings, streets, stones, furniture:** `crates/bhippi-building` (guide `docs/buildings/GUIDE.md`, streets `STREET.md`):
  modules with formulas, rooms, stairs, doors that open. 27 buildings, and no more (owner, 2026-12-30). **Plants:**
  `crates/bhippi-plant` (guide `docs/plants/GUIDE.md`). **The world:** section World of the page, only our own pieces.
- **Materials:** `crates/bhippi-material` (guide `docs/materials/GUIDE.md`): up to eight layers with masks, like Quixel Mixer,
  painted by formulas in true size, a few from photographs; a mixer on the page, any material laid on any piece to look at,
  maps saved for other programs. They stand apart: **the pieces keep the materials they have** (owner, 2026-12-30).
- **After a new Windows:** `docs/vehicles/FLEET.md` says how the page's data is made again and where the unfinished drafts are.
  Builds that leave the PC usable: `scripts/gentle/gentle.sh <log> <cargo arguments>`, one at a time over all chats.
- **Not done:** doors, bonnets and boots of the cars do not open yet (vans, buses, lorries, aircraft and ships do); colliders
  do not follow moving parts or dents; what else is set aside stands at the top of `docs/vehicles/FLEET.md`.

### Left open

1. U37.5: a monitor with the real Claude Code (its normal sign-in on this PC has run out: `claude`, then `/login`, the owner's own
   step), and a very long real chat with compacting.
2. The button presser (`tools/press/press.py`) has not gone over the new screens.
3. Slow buttons: those that open a window of their own (1 to 2 s on a busy PC); see U36.10.
4. A timer that counts down (`chat_timer` is a stopwatch); playback of many full-size layers.
5. U33.3, U34.4, U35.6, U35.8 (owner), U36.8 to U36.10, G3.47 b, d, e, f, h.
6. GitHub's own check of `main` has not been looked at (`gh` is not installed).
7. Ask before touching `bhippi.db.before-cleanup` (4.2 GB on C).
8. After the video section: the rest of the 3D library (G3.41 to G3.46), what is left of G4, then G5.
9. **This PC restarts by itself**: 12 times between 2026-11-25 and 2026-12-26. Ten left no crash report (power or a hard
   hang), two were Windows crashes at the same place in `dxgmms2` (graphics memory; 2026-12-11 and 2026-12-26 22:10), and
   the NVIDIA driver timed out on 2026-12-14. Commit in small steps. A newer graphics driver is worth trying (the owner's
   own step).

### Rules from the owner's latest messages

- No test games on any account until the owner asks. Prefer the demo agent over their accounts.
- Everything must work for every AI provider, not only Claude.
- What matters most to the owner: no button may crash the app; voice that answers at once and shows it; realistic people.
- The owner's own programs (ComfyUI, another project's builds) share this PC: never stop them; builds with
  `CARGO_BUILD_JOBS=3` and low priority. Only one test, build or run at a time where possible: several at once hung it.
- The owner writes short messages: answer in plain words, say what is not checked yet.

## What the project is

A private, personal Windows desktop app, **100% Rust** (GPUI 0.2.2 pinned, no Electron, ever),
that runs many AI coding CLIs (Claude Code, Codex, OpenCode, Gemini, Kimi, Grok, …) in many chats
and projects, with panels (terminal, editor, diff, browser, usage, tasks), an Orchestrator bubble
(double-tap Ctrl), voice (wake word "Chamunda"), pets, computer use, a notification-area icon and
self-updates from the GitHub repo `memegyanfactory-gif/BhippiOS` (public: no drafts, no private paths, no keys in it).

- Repo: `D:\Projects\Bhippi OS`. Last release on GitHub: **v0.1.42** (commit `6a595fb`, branch `main`). Installed on this
  PC at `%LOCALAPPDATA%\Programs\Bhippi OS`: see START HERE.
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
