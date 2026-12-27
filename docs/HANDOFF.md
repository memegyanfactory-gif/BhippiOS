# Bhippi OS — hand-off for the next AI

Written 2026-11-27, updated 2026-12-27. Read this first, then `PLAN.md` (§11 status), `docs/nexa-restyle-plan.md`,
`docs/pets-plan.md`, `docs/USER-GUIDE.md`.

## Plans to read (added 2026-12-10)

- `docs/game-engine-plan.md` — the game engine and creation suite (rules in §0, progress table in §17.0).
- `docs/mac-plan.md` — everything for macOS and iOS; read it first on a Mac.
- `docs/qp-plan.md` — QP, the quality pass (2026-12-26): the chat's QA button rebuilt; what is proven and what is open is in its §6.
- `docs/video-plan.md` — the Video section (2026-12-26): being built since 2026-12-27.
- `docs/media-tools-plan.md` — picture, video and sound tools for every agent; built in a chat of its own.
- `docs/ui-fixes-plan.md` — app polish and bug fixes the owner listed.
- `AGENTS.md` — the short rules every agent follows.

## START HERE: state on 2026-12-27, version 0.1.44

**0.1.44 is a step on the way**, built for the owner's own PC so that QP and the fixes can be used now. The owner: "go move
forward and do whatever you want … if you want to install QB [QP], you can do that too. But make sure everything is done and
built when the video thing and the audio and whatever I'm doing currently it is done, then only build properly." So:

1. The picture, sound and 2D tools are built in their own chat, on branch `claude/ai-media-tools-dcb721`, steered by the
   owner. **They are not in 0.1.44.** When they are finished: merge here, test everything together, commit, push this branch, install (0.1.45).
2. Until then the video section is built (`docs/video-plan.md`, phases in its §18; the page `docs/video/index.html` is the target).
3. **Not published on GitHub and not merged to `main`**: ask first. Everything is on `feat/engine-g4-providers`; 0.1.43
   (`fix/phone-app-reliability`) is merged into it, so that branch is no longer needed.

### What is new since 0.1.43

| Part | State |
|---|---|
| QP, the quality pass (the old QA button): 3, 6 or 12 passes, right-click menu, fresh reviewers (`docs/qp-plan.md`) | tests, 18 pictures and a run by hand with the demo agent; QP20 was one real trial |
| Side panel: only its two looks, one smooth movement, no frame of the old one (`docs/ui-mix-plan.md` M8) | measured frame by frame; with Windows' animations off only read in the code |
| Stop stops, messages are read at once, compacting only when the window is full (U37) | tests; Stop and messages also with the real Claude Code |
| The chat says at once that it works; a monitor's approval shows its command; small finds of the QP pictures (U38) | tests and pictures |
| Video section: plan and a mockup that really works | no part of it is in the app yet |

### Checks on this version

`fmt`, `clippy -D warnings`, build and `--smoke` exit 0. Full suite: 119 programs, **2,984 passed, 0 failed**, 54 ignored.

`cargo test -p bhippi-core --test steering_live -- --ignored` tries Stop, messages meanwhile and monitors with the real
Claude Code on its smallest model (a few cents). Use it after every change to `lib.rs`' turn handling or the Claude adapter.

### Left open

1. U37.5: a monitor with the real Claude Code (its normal sign-in on this PC has run out: `claude`, then `/login`, the owner's own
   step), and a very long real chat with compacting.
2. The button presser (`tools/press/press.py`) has not gone over the new screens.
3. Slow buttons: those that open a window of their own (1 to 2 s on a busy PC); see U36.10.
4. U33.3, U34.4, U35.6, U35.8 (owner), U36.8 to U36.10, G3.47 b, d, e, f, h.
5. GitHub's own check of `main` has not been looked at (`gh` is not installed).
6. Ask before touching `bhippi.db.before-cleanup` (4.2 GB on C).
7. After the video section: the rest of the 3D library (G3.41 to G3.46), what is left of G4, then G5.
8. **This PC restarts by itself**: 12 times between 2026-11-25 and 2026-12-26. Ten left no crash report (power or a hard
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
self-updates from the private GitHub repo `memegyanfactory-gif/BhippiOS`.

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
