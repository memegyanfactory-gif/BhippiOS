# Bhippi OS — hand-off for the next AI

Written 2026-11-27. Read this first, then `PLAN.md` (§11 status), `docs/nexa-restyle-plan.md`,
`docs/pets-plan.md`, `docs/USER-GUIDE.md`.

## What the project is

A private, personal Windows desktop app, **100% Rust** (GPUI 0.2.2 pinned, no Electron, ever),
that runs many AI coding CLIs (Claude Code, Codex, OpenCode, Gemini, Kimi, Grok, …) in many chats
and projects, with panels (terminal, editor, diff, browser, usage, tasks), an Orchestrator bubble
(double-tap Ctrl), voice (wake word "Chamunda"), pets, computer use, a notification-area icon and
self-updates from the private GitHub repo `memegyanfactory-gif/BhippiOS`.

- Repo: `D:\Projects\Bhippi OS`, branch `main`. Last release: **v0.1.5** (commit `bc8f586`),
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
- Publishing from this PC is approved: `.\scripts\publish.ps1 <version>` (runs fmt, clippy,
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

## Work in progress when this was written (4 helpers, each in its own git worktree)

**All four were STOPPED partway on 2026-11-27 (account change).** None committed. Their
unfinished, uncompiled changes are still in their worktree folders (not in git history):

| Worktree folder (`.claude\worktrees\…`) | Changed files | Stopped while |
|---|---|---|
| `agent-a6aa92f7415a43077` (pets; based on v0.1.4) | 31 | writing a preview tool for the new pet art |
| `agent-a573ea4a55d39308d` (accounts) | 33 | rewriting `crates/bhippi-core/src/accounts.rs` |
| `agent-a0cad56506a514495` (voice + computer-use overlay) | 9 | rewriting the speaker in `crates/bhippi-voice/src/tts.rs` |
| `agent-a93e208c199afc1a7` (code editor) | 3 | checking tree-sitter APIs (barely started) |

To continue one: `git -C "<folder>" status` and `git -C "<folder>" diff` to see what's there,
finish it in that folder (it's on its own branch), run the checks, commit, then merge into
`main`. If the half-done changes look wrong, discard them and redo the item from the table below.

| Work | Branch / worktree |
|---|---|
| Pets: cat climbs walls; hero moves (Webline wall-run, web-swing, superhero landing; Ironclad flight + 3-point landing; Brute super-smash with fading glass-crack decal; new original caped hero "Nightcape"); all pets stay inside the 4 screen edges (work areas, all monitors; dragon no longer cut at top); much better pick-up (pendulum dangle per character), throw and landing | `worktree-agent-a6aa92f7415a43077` (`.claude\worktrees\agent-a6aa92f7415a43077`) |
| Several Claude Code accounts: each profile account gets its own `CLAUDE_CONFIG_DIR` under the data dir for sign-in, sessions, models and limits; sign-in link opens in Bhippi's browser with a fresh per-account profile (so the browser doesn't auto-approve the first email); identity shown per account, duplicate warning; auto-switch to next account on limit and the active account shown in header/composer/Environment; same for Codex via `CODEX_HOME` | `worktree-agent-a573ea4a55d39308d` |
| Voice as a conversation (like ChatGPT voice): 1.5 s pre-roll so words after "Chamunda" aren't lost; patient endpointing (1.6–2.5 s), 12 s no-speech cap (setting), 90 s max; listen→answer→listen loop; speak sentence by sentence (Deepgram Aura); barge-in with echo cancellation; gentle "chime in"; orb visual (listening/thinking/speaking) + live captions. Computer-use overlay redesign: travelling glow border, status pill with Stop, click ripples | `worktree-agent-a0cad56506a514495` |
| Real code editor (VS Code feel): editable rope buffer, selection, multi-cursor, undo, IME, horizontal + vertical smooth scroll, syntax (tree-sitter if it builds), tabs with dirty dot, Ctrl+S, find/replace, Ctrl+P, find in files, status bar, build/run (cargo/npm/python/go) in Terminal with a clickable Problems list | `worktree-agent-a93e208c199afc1a7` |

Older worktrees (`a4ad3d…`, `a8e31c…`, `a936dd…`, `a963e3…`, `aa4df6…`, `aea578…`, `aeed58…`) are
already merged into `main`; they can be removed with `git worktree remove`.

## Plan for the next steps

1. For each of the 4 branches above that has a finished commit: `git merge --no-edit <branch>`
   into `main` (one at a time; resolve conflicts keeping BOTH sides' features — composer,
   settings and `main.rs` are the usual conflict spots), `cargo check -p bhippi` after each.
   Unfinished ones: redo from the table's description.
2. Run all checks; take screenshots of: pets settings, accounts list, voice conversation bubble,
   computer-use overlay preview, editor (normal, find, problems), and fix anything broken.
3. Publish **0.1.6** with `.\scripts\publish.ps1 0.1.6 -Notes "…"`, then install it as above and
   confirm the window opens.
4. Tell the user what to try by hand: a pet (Settings › Pet), adding a 2nd Claude account
   (Settings › Providers › Claude Code › Add account → open the sign-in link in Bhippi's fresh
   browser), a voice conversation ("Chamunda"), the editor.

## Known open items

- Taskbar pin may still show the old planet icon (Windows cache): unpin and re-pin.
- Codex usage limits were only built from its schema (Codex not signed in here).
- Agent features (sub-chats, subagents, usage) mostly tested with the demo agent.
- User still to do: add a read-only GitHub token in Settings › Secrets so in-app updates work;
  optionally download the Whisper model in Settings › Voice.
