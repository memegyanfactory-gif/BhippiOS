# Bhippi OS user guide

Bhippi OS is a Windows desktop app (all Rust, GPUI) that runs your coding-agent CLIs side by side: Claude Code, Codex, Gemini, OpenCode, Kimi, Grok and others, each with your own sign-in. This guide covers everyday use; the design and status live in `PLAN.md`.

## Getting started

- **Install**: run `BhippiOS-Setup-<version>.exe`. It installs for your user only (no admin) into `%LOCALAPPDATA%\Programs\Bhippi OS`, adds a Start menu shortcut and an uninstall entry. A portable zip is published next to it.
- **First start**: Bhippi opens straight into the project window, a normal Windows window: drag the title bar to move it, drag an edge to resize, snap it, and use the minimise / maximise / close buttons at the top right. It opens again where you left it (size, place, maximised). (The desktop with wallpaper, widgets, menu bar and dock was removed on 2026-11-25.)
- **Your data**: `%APPDATA%\BhippiOS` (chats, settings, logs in `logs\bhippi.log`, the browser profile). Set `BHIPPI_DATA_DIR` to use another folder.
- **Quit / hide**: the close button, Ctrl+Q or Alt+F4 quit (also the sidebar's **Bhippi OS** menu at the bottom › Quit); Ctrl+H minimises.
- **One Bhippi at a time**: starting Bhippi again (the Start menu, a clicked notification) brings the running one forward instead of opening a second; clicking a "chat finished" or "needs your approval" notification opens that chat. (Bhippi registers a `bhippi://` link for your user the first time it shows a notification.)
- **Settings**: Ctrl+, , the ≡ button at the top left, the sidebar's **Bhippi OS** menu (Settings, Updates, Keyboard shortcuts, About) or the palette. Settings open over the window; Esc or × closes them.

## Agents and accounts

- Bhippi needs no agent of its own: it finds the CLIs you have installed. **Settings › Agents** lists each one as ready, not installed, signed out or out of date, with Install / Sign in / Update buttons. Nothing updates by itself.
- The **New** row's chevron in the sidebar picks the agent for new chats. Inside a chat, the composer's model button picks the model and reasoning effort; the mode button picks Auto, Manual, Accept edits, Plan or Bypass permissions (Bypass is opt-in and asks once).
- **Settings › Models & Keys** sets, per agent, the model and reasoning effort new chats start with (the same list as the composer's model button; "CLI default" leaves it to the CLI). API keys are kept as accounts: its **Open Accounts** button goes there.
- **Settings › Accounts** holds several accounts per agent (the CLI's own sign-in, extra sign-ins in their own folders, or API keys kept in Windows Credential Manager). When one hits a usage or rate limit, the chat continues on the next; when all are used up it waits and resumes at the earliest reset.

## Projects, chats and worktrees

- **Add project** (sidebar) › **Open folder…** adds a folder you have; **New project…** creates `<Projects folder>\<name>` with `git init` and opens a first chat (the Projects folder is in Settings › General). Both are also in the palette.
- Each chat gets a planet name. Click a chat to show it; **Ctrl+click** (or the split button) opens it beside the others, up to four (2x2). Ctrl+W closes a pane, Ctrl+Tab moves between panes, Esc stops a running agent.
- A second chat in the same git project gets its **own worktree** on branch `bhippi/<planet>` so two agents never edit the same files (Settings › Chats › default workspace; Settings › Git for the worktree folder and branch prefix). Worktrees are kept when a chat is archived.
- **Mission Control** (sidebar or Ctrl+Shift+O) shows every chat across projects, the ones that need you first. **Hand off…** (a chat's ⋯ menu, or `/handoff`) starts a new chat, on any agent, with a brief written from the conversation.
- **Sub-chats**: a chat can start sub-chats, other chats in the same project that work on one part of its task on their own and report back. Its agent does this itself when the work splits into independent parts (it plans first, picks a model per part, writes each sub-chat a brief and waits for them), or you start one: a chat's ⋯ menu › **New sub-chat…**, or type `/subchat <what to do>` in the composer. The dialog asks for the brief and whether the sub-chat shares the parent's folder or gets its own worktree and branch (for parallel edits in a git project). Sub-chats hang under their chat in the sidebar like branches of a commit graph; a sub-chat can have its own (two levels by default). When one finishes a turn, its parent shows a "Sub-chat Venus finished" card (click opens it); when the parent's agent started it, the result is also handed to that agent (as a message once it is idle), so it can check the work and carry on. **Settings › Chats › Sub-chats**: "Let chats start sub-chats" (on by default; off leaves only your own), how many per chat (4) and how deep (2). Sub-chats count against the cost budget of the whole tree (Settings › Orchestrator › Budget).
- **The chat graph and its dots**: chats with sub-chats show a rail from the parent's dot down through its sub-chats, with a curved branch into each; a new sub-chat's branch draws itself in. The chevron on a parent folds its sub-chats away (the number is how many). Every dot means the same everywhere (sidebar, Mission Control, pane headers, the Orchestrator's pill): a soft breathing grey dot while a chat works, amber when it needs you, green when it finished a turn you have not looked at yet, red when it failed, and a hollow ring (or nothing) when idle. A tree's lines turn green while any chat in it works. With Windows' animation effects off (Settings › Accessibility › Visual effects), dots stay still and branches appear at once.
- **Project avatars**: every project has a colourful avatar (50 built in; a new project gets one picked from its folder). Right-click a project's name (or its ⋯) › **Change avatar…** to pick another, **Upload image…** to use your own picture (PNG, JPEG or WebP; cropped to a square and saved in Bhippi's data folder under `avatars\`), or **Remove** to go back to the default. Avatars show next to each project in the sidebar, in the project rail, in Mission Control, in the palette and in the Orchestrator panel (the projects its run is working in).
- **Project rail**: a thin strip of project avatars at the sidebar's left edge (Settings › Chats › Sidebar turns it off). A small dot on an avatar says the project has a chat working, waiting or done. Click an avatar to jump to that project with all its chats and sub-chats unfolded; with "Focus one project" on (the default) the other projects fold away.
- **Ctrl+K** opens the command palette anywhere: chats, projects, actions and settings pages by fuzzy search. Arrows or Tab move, Enter opens, Esc closes.

## Permissions and allow rules

- **Settings › Permissions › Allow rules**: per project, tools and commands its chats may use without asking. Rules are written like Claude Code's: `Bash(npm test)` (exactly that command), `Bash(cargo test:*)` (that command with anything after it), `Bash(npm run *)` (a wildcard), `Edit(src/**)` (any file under `src`, relative to the chat's folder; `*` stays inside one folder, `**` crosses folders), `Read`, `WebFetch(domain:docs.rs)`, `mcp__github` (every tool of that MCP server). **Add rule…** checks the rule before saving it; × removes one.
- Claude gets the project's rules as `--allowedTools` when its session starts (a running Claude session picks up changes at its next start). For every other agent (Codex, Gemini, OpenCode, …) Bhippi answers a matching approval request itself with "allow once", and the approval card shows **Allowed by rule `Bash(npm test)`**.
- Rules are narrow on purpose: a rule only allows its own kind of request, and a command chained with `&&`, `;`, `|`, redirects or `$(…)` passes only a rule that matches it exactly.

## Panes

The title bar's icons open side panes on the right (two can stack; drag the divider or the column edge):

- **Session**: environment (this computer, project and folder, branch), context use with a small meter, connectors (MCP servers), changes, and background tasks. **Changes › Create PR** pushes the chat's branch to its GitHub `origin` and opens a pull request (title from the commits, base = the remote's main branch), then shows the link; it needs GitHub sign-in or a token (Settings › Git) and at least one commit on the branch (ask the agent to commit). Uncommitted changes are not part of the PR (it says so). If a PR for the branch is already open, it shows that one. Background tasks lists running subagents and background commands with their elapsed time and a stop button (when the agent can stop them), then "N finished · M failed". Click the heading for the full list (a card per running task with its steps, newest first, each step opening to its command and output), a subagent to see its own messages and grouped tool calls, or a terminal to see its output; the back arrow returns to the overview.
- **Subagents in the chat**: when Claude Code starts subagents, the chat shows "N subagents working" with one row per subagent (amber while it works, green when done, red if it failed), its files changed, +/− lines and time. Click a row to open its steps in the Session pane.
- **Diff**: base to working tree per file, with line numbers, folding of unchanged runs, syntax colours and per-file revert.
- **Files**: the project tree with change markers and a viewer with syntax colours (Rust, TypeScript/JavaScript, Python, JSON, TOML, Markdown).
- **Terminal**: real shells in tabs (PowerShell 7, Windows PowerShell, cmd or Git Bash; Settings › Terminal, which also sets the text size, scrollback and the **cursor**: block, bar or underline, blinking or not; programs like vim can still change it while they run). The header's "<agent> CLI" button opens the chat's agent in a terminal-mode tab.
- **Claude's own voice in the terminal**: in a terminal-mode Claude chat (or after typing `claude` in a shell tab), run `/voice tap` to dictate with Claude's own voice: tap Space to start recording and tap it again to send. Claude Code opens the microphone itself (Windows' microphone access for desktop apps must be on) and needs a claude.ai sign-in. Its default hold mode watches for key repeats while Space is held; Bhippi passes repeats through, but tap mode has no warm-up and does not depend on them. A small hint above the terminal says this while Claude runs (× hides it).
- **Browser**: see below.

## Browser

- The Browser pane (title bar's globe, or "Open browser" in the palette) uses WebView2 tabs with a persistent profile, so sign-ins survive restarts. Downloads are refused (with a notice), `file://` and internal pages are blocked.
- Agents use the browser through Bhippi's MCP server (navigate, read, click, type, screenshot); their tabs are labelled with the chat's planet name. Settings › Browser turns the agent tools off or clears browsing data.

## Orchestrator and voice

- **Double-tap Ctrl** opens the Orchestrator: a lead agent that can create and open projects, start chats on any agent, send them work and collect their results. It appears as a small bubble (a pill with a chat panel above it) in its own window on top of everything, even while Bhippi is minimised or another app is in front; Bhippi's window stays where it is. Click the Bhippi mark on the pill to show or hide the panel. Esc, another double-tap or × closes it; work keeps running.
- **Move it** by dragging the pill or the panel's header; it opens in the same place next time. The panel's maximise button shows the run full size in Bhippi's window (**Bubble** takes it back).
- The Orchestrator plans before it delegates: one chat per independent part, a model per part (cheaper ones for simple work), self-contained briefs with a definition of done, and it waits for its chats with `subchat_wait` instead of polling, then sums up what each did and what is left.
- Settings › Orchestrator sets its agent, model, how many chats a run may start, its budget, and where double-tap Ctrl works: **Everywhere** (the default; uses a keyboard hook that only looks at Ctrl) or **In Bhippi only**.
- **Voice** (Settings › Voice, everything off by default): the pill's mic records and sends after a pause. **Speech recognition** is **Automatic** by default: Deepgram if a Deepgram key is saved (Credential Manager; most accurate, sends audio to Deepgram), else **local Whisper** if its voice model is downloaded (runs on this PC, nothing leaves it), else Windows' built-in recogniser (offline, least accurate). The page says which engine Automatic is using right now and why; you can also force one. Local Whisper's model (ggml-base.en, about 148 MB, from huggingface.co/ggerganov/whisper.cpp) downloads only when you click **Download voice model**; it is checked against its SHA-256 and saved under Bhippi's data folder (`models\`); **Remove** deletes it. "Speak replies" reads answers aloud. The wake word "Chamunda" opens the Orchestrator and listens; "Chamunda end" closes it. Dictation ("start typing" / "stop typing", or Ctrl+Shift+Space) types into the focused app. A red mic pill in the title bar (and a red dot on the bubble's pill) shows whenever the mic is open; it is blue while dictation types.

## Keyboard shortcuts

- **Settings › Keyboard** lists every shortcut by where it works. Click one (the key cap), press the new keys, and it applies at once; Esc cancels. Keys that would type text are refused (add Ctrl or Alt; Esc and F-keys alone are fine), and so are keys another shortcut already uses in the same place (the page says which). **Reset to …** next to a changed shortcut, or **Reset all to defaults**, puts them back. Rebindable: command palette, Settings, Hide, Quit, Mission Control, close pane, next pane, search the diff, stop the agent, and the terminal's copy and paste. Greyed ones are fixed.

## GitHub

- **Settings › Git › GitHub** signs Bhippi in to GitHub, for **Create PR** and (when no update token is set) for updates.
- **Sign in with GitHub** uses GitHub's device flow: Bhippi shows a code like `WDJB-MJHT` and opens github.com/login/device in your browser; you sign in there, enter the code and approve. Bhippi never sees your password. The token goes to Windows Credential Manager and is only sent to GitHub.
- **It needs an OAuth App client id of your own** (Bhippi does not ship one). Until there is one, the page says "Add your GitHub OAuth app client id". To make one: github.com › your picture › Settings › Developer settings › OAuth Apps › **New OAuth App**; any name; homepage URL and callback URL can both be `http://localhost`; register it, tick **Enable Device Flow**, save, and copy its **Client ID** (no client secret is needed). Paste it in Settings › Git › OAuth app client id, or set the environment variable `BHIPPI_GITHUB_CLIENT_ID`. Bhippi asks for the `repo` scope (push and open pull requests in your repositories, private ones too).
- **Use a personal access token instead**: no OAuth App needed. Paste a classic token with the `repo` scope, or a fine-grained token with Contents and Pull requests set to Read and write on your repositories. Bhippi checks it with GitHub (who it belongs to) before keeping it; the field shows •••• while you type (the eye button shows it).
- **Sign out** removes the token from Credential Manager.

## Computer use safety

Computer use lets the Orchestrator see the screen and use the mouse and keyboard. It is **off by default** (Settings › Computer use) and only the Orchestrator ever gets it, never project chats.

- Only apps on your allow-list can be clicked or typed into; elevated windows, password fields and card numbers are refused.
- While an agent is in control a red frame and banner are on screen. **Esc three times**, saying "Chamunda end", or the Stop button ends control immediately and revokes it for that run; control also lapses after 45 s without an action.
- Agents are told that screen content is untrusted and that purchases, messages, deletions and system settings must be asked about first. Still, only allow apps you are comfortable having an agent drive.

## Updates and releases

- **Settings › Updates**: paste a fine-grained, read-only GitHub token for the private repo (stored in Credential Manager; the field shows •••• while you type, the eye button shows it; Test checks it), or sign in to GitHub in Settings › Git and leave the update token empty (the sign-in's token is used then). Pick Stable or Beta, and Bhippi checks at start and every 6 hours. Downloads are verified (SHA-256 and an ed25519 signature) before "Update and restart", which keeps the old version and rolls back if the new one does not start. **Install updates when Bhippi quits** (off by default) puts a downloaded update in place as Bhippi closes, so the next start runs the new version (that start is not watched by the roll-back guard; "Update and restart" is). `BHIPPI_OFFLINE=1` makes no requests at all.
- **Publishing from this PC** (the normal way): `.\scripts\publish.ps1 0.1.1` bumps the version, runs fmt, clippy and the tests, builds and signs with `%USERPROFILE%\.bhippi\release-signing.key`, pushes `main`, creates the GitHub release `v0.1.1` and uploads every file in `target\dist`. It uses the GitHub login Git already has (Git Credential Manager). A version with a `-` (e.g. `0.2.0-beta.1`) becomes a pre-release for the Beta channel. `-DryRun` changes nothing; `-SkipChecks` skips fmt, clippy and tests. Installed copies then show the update badge and "Update and restart".
- **Making a release on GitHub instead** (needs the secret below; the Release workflow skips any tag that already has a release, so the two never clash):
  1. Once: `cargo xtask keygen` writes the private signing key to `%USERPROFILE%\.bhippi\release-signing.key` (never commit it) and prints the public key to put in `crates/bhippi-updater/src/verify.rs` (`PUBLIC_KEY_HEX`).
  2. Once: add the key file's contents (64 hex characters) as the repo secret **`BHIPPI_SIGNING_KEY`**.
  3. `cargo xtask release X.Y.Z` (or `X.Y.Z-beta.N` for Beta): with a clean working tree, it writes the version into `Cargo.toml` (`[workspace.package]`) and `Cargo.lock`, runs `cargo fmt --all -- --check`, clippy and the tests (putting both files back if any fails), commits "Release vX.Y.Z" and creates the tag `vX.Y.Z` locally. It never pushes; it prints the command to run yourself (`git push origin main && git push origin vX.Y.Z`). `--dry-run` shows what would change and touches nothing; `--skip-checks` skips fmt, clippy and tests.
  4. Pushing the tag starts the Release workflow: it tests, runs `cargo xtask dist --sign` and publishes the installer, portable zip and `bhippi-x64.exe` with `.sha256`/`.sig` files.
  5. Locally, `cargo xtask dist [--sign]` builds the same files into `target\dist\`.
- **App icon**: `crates/bhippi-ui/assets/brand/bhippi.ico` (16, 24, 32, 48, 64 and 256 px) is rendered from `bhippi-mark.svg` by `cargo xtask icon` and checked in. The app's and the installer's `build.rs` embed it as the exe icon (resource 1, which GPUI also uses for the window and taskbar icon); building them needs the Windows SDK's `rc.exe` (installed with the VS Build Tools).

## Troubleshooting

- **An agent shows "not installed" or "signed out"**: install or sign in to the CLI itself (Settings › Agents has the buttons), then reopen the chat.
- **A chat says Queued**: the run limit is reached (Settings › Chats › chats running at once) or every account is at its limit; it starts by itself.
- **The browser pane is blank**: WebView2 must be installed (it ships with Windows 11). A page that cannot load shows Bhippi's own error page with Try again.
- **The terminal says the shell cannot start**: pick another shell in Settings › Terminal.
- **No sound or the mic does nothing**: voice is off by default; turn it on in Settings › Voice and check the Windows default input device.
- **Something looks slow**: run `bhippi.exe --perf` (about 25 s, a throwaway data folder, no agent tokens) and compare its `PERF` line with the numbers in `PLAN.md` §11.
- **Reporting a problem**: Settings › About › Export diagnostics writes a zip to Downloads (version, settings, logs; tokens and keys redacted, no chats).

## Developers

- Build: `cargo build -p bhippi -p bhippi-fake-agent` (builds are capped at 6 jobs in `.cargo/config.toml`; keep it that way on this PC).
- Checks: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, then `BHIPPI_OFFLINE=1 target\debug\bhippi.exe --smoke` (exits non-zero on failure). `BHIPPI_SMOKE_SHOW=<mode>` with `BHIPPI_SMOKE_HOLD_MS` holds a screen for screenshots (modes are listed in `app/src/smoke.rs`).
- Benchmark: `target\debug\bhippi.exe --perf` (or the release build): 10,000 stored messages, eight demo-agent chats streaming at once (four on screen); prints frame intervals and per-frame draw times for idle, scroll and stream phases. `BHIPPI_PERF_WORDS` and `BHIPPI_PERF_EVERY_MS` change the stream.
