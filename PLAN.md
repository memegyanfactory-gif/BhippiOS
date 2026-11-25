# Bhippi OS — Build Plan

A desktop app that runs many AI coding CLIs (Claude Code, Codex, OpenCode, Gemini/Antigravity, Grok, Kimi and others) side by side, across many projects at once, through one clean chat + terminal + browser + files interface, with handoffs between chats and automatic updates from GitHub.

Repo: `https://github.com/memegyanfactory-gif/BhippiOS` (default remote, release source for updates)

---

## 1. Things to settle before coding

| # | Item | Status / decision needed |
|---|------|--------------------------|
| 1 | **Repo visibility** | **Decided: private, always, personal use only.** Source and releases both live in the private repo. The app updates itself from private GitHub Releases using a read-only GitHub token that you paste once in Settings → Updates; it is stored in the OS keychain, never in the installer or the code (details in section 6). |
| 0 | **Language** | **Decided: 100% Rust, including the UI. No Electron, no web UI (no HTML/CSS/JS for the app's own screens).** The one unavoidable exception is the built-in browser pane, which must embed Windows' WebView2 to display websites, because no Rust browser engine is usable yet; it shows web pages only, never the app's interface. |
| 2 | **Tooling on this PC** | Git is installed. Rust (rustup, stable MSVC toolchain) and the Visual Studio C++ Build Tools are required to compile. Node and pnpm were installed for the abandoned Electron attempt and are no longer needed. |
| 3 | **Look and feel** | Since this is a private, personal tool, the interface follows Claude Code desktop closely: same layout, spacing, sidebar, chat style, composer and pane behavior. It still carries the Bhippi name and its own logo and icons (no Anthropic logos or artwork bundled). If it is ever shared or made public, the visual identity must be changed first. |
| 4 | **Code signing** | Not needed for personal use on Windows: SmartScreen warns once on first install ("More info → Run anyway") and updates then work unsigned. Only macOS would require signing for auto-update. |
| 5 | **Platforms** | Windows only for now (your machine). macOS/Linux builds can be added to CI later if you need them. |
| 6 | **CLI support facts to verify** | Each CLI's headless/JSON mode changes often. Phase 0 includes a one-day spike that verifies the exact flags per CLI (table in section 4) before adapters are written. Antigravity is primarily an IDE; whether it exposes a drivable CLI is unverified. Fallback for any CLI without a structured mode is the PTY adapter. |

---

## 2. Product in one page

**Layout (three zones, all resizable):**

```
┌──────────────┬──────────────────────────────────┬───────────────────┐
│ SIDEBAR      │ CHAT (or split: 2–4 chats)       │ SIDE PANE (tabs)  │
│ + New chat   │  header: ☉ Saturn · Codex · proj │  Files │ Diff     │
│ Search       │  ─────────────────────────────── │  Terminal         │
│ ▾ Project A  │  messages, tool cards, diffs,    │  Browser          │
│   ☉ Sun    ● │  approvals, plan/task list       │  Context          │
│   ♄ Saturn ◐ │                                  │  Tasks            │
│ ▾ Project B  │  ─────────────────────────────── │                   │
│   ♂ Mars   ✓ │  composer: text, @files, /cmds,  │                   │
│ Settings  ⬆  │  agent·model·mode pickers, send  │                   │
└──────────────┴──────────────────────────────────┴───────────────────┘
```

- **Sidebar**: projects (folders) as groups; chats under each with a planet name, agent icon and live status dot (running, waiting for you, done, error). Pin, rename, archive, drag to split view. Update badge at the bottom.
- **Chat**: streaming markdown, collapsible tool-call cards (command, file edit with inline diff, web fetch), approval prompts (Allow once / Always / Deny), a pinned task list, thinking sections collapsed by default.
- **Composer**: multi-line, `@` file mentions, `/` commands, image paste, agent picker, model picker, permission mode picker (Ask / Auto-edit / Plan / Full auto), stop button, queue-while-running.
- **Terminal pane**: real shell tabs per project. Also a "raw CLI" mode: open any agent's own TUI directly in a terminal tab, so everything can be done by chat *or* terminal.
- **Browser pane**: built-in Chromium tabs with address bar; agents can drive it (navigate, click, type, read, screenshot) and you watch it happen and can take over.
- **Files pane**: project tree, file viewer, and a "Changed in this chat" list with per-file diff, accept/revert.
- **Context pane**: context-window meter (used / limit, split by system, files, conversation, tools), token and cost totals, files currently in context, a Compact button, MCP servers and tools active, session/loop status.
- **Split view**: up to 4 chats visible at once; a "Mission Control" grid shows every running chat with last line of activity and pending approvals.

**Chat names**: auto-assigned from a pool in order — Sun, Mercury, Venus, Earth, Mars, Jupiter, Saturn, Uranus, Neptune, Pluto, then moons and stars (Luna, Titan, Europa, Io, Ganymede, Callisto, Triton, Sirius, Vega, Orion, Rigel, Altair, Polaris…). Unique among active chats; reused only after archive; user can rename.

---

## 2a. The OS shell (what you see when the app opens)

> **Removed on 2026-11-25 at the user's request.** Bhippi now opens straight into the project window (section 2) as a normal, resizable Windows window with its own Claude-style title bar; there is no desktop, wallpaper, widgets, menu bar, dock, intro or full-screen mode. The Orchestrator bubble moved into its own always-on-top window (section 2b). What follows is kept as the record of what was built and removed.

Bhippi OS opens full-window into a **desktop**, not a chat. Projects open as Claude-style workspaces on top of it.

```
┌──────────────────────────────────────────────────────────────────────┐
│  Bhippi   Projects  Window          ◐ 3 running   ☁ 24°   Sun 9:41   │  menu bar
│                                                                      │
│   ░░░░░░░░░░░░░ live wallpaper (looping video) ░░░░░░░░░░░░░░░░░░░   │
│                                                                      │
│   ┌─ Now working on ───────┐  ┌─ ARR ─────────┐  ┌─ Weather ──────┐  │
│   │ ♄ Saturn · api-server  │  │ $48,200       │  │ 24° Clear      │  │
│   │   running · 12 min     │  │ ▲ 6% · goal   │  │ H 29°  L 18°   │  │
│   │ ♂ Mars · needs you     │  │ ████████░ 80% │  │ Rain at 6 PM   │  │
│   └────────────────────────┘  └───────────────┘  └────────────────┘  │
│   ┌─ Today ────────────────┐  ┌─ Recent projects ─────────────────┐  │
│   │ 7 chats · 4 done       │  │ api-server   web-app   landing    │  │
│   │ 1.2M tokens · $3.10    │  │ + New project                     │  │
│   └────────────────────────┘  └───────────────────────────────────┘  │
│                                                                      │
│              ╭──────────────────────────────────────╮                │
│              │ ⌂   ▣ api-server ●  ▣ web-app   ⚙   │   dock         │
│              ╰──────────────────────────────────────╯                │
└──────────────────────────────────────────────────────────────────────┘
```

- **Look**: macOS-style, built from our own components: translucent menu bar and dock (blur), rounded windows with soft shadows, traffic-light style window controls, spring animations. No Apple logos, icons, fonts or wallpapers are bundled.
- **Live wallpaper**: a looping, muted video behind the desktop (decoded natively and painted as the bottom layer). You choose the file in Settings → Desktop (mp4/webm); a still image and a plain color are fallbacks. It pauses when the window is hidden, when a project window covers it, and on battery, so it costs nothing while you work.
- **Widgets** (drag to arrange, each can be hidden):
  - *Now working on*: every running or waiting chat across all projects, with status and a click-through.
  - *ARR*: current value, change, and progress to a goal. Needs a data source (see open questions): manual entry, or a connector such as Stripe that computes it from subscriptions.
  - *Weather*: current conditions and today's forecast from Open-Meteo (free, no key). Location is a city you set in Settings; it is not auto-detected.
  - *Today*: chats run, finished, tokens and cost across all agents.
  - *Recent projects*: open, continue last chat, or create new.
- **Dock**: Home, one icon per open project (dot when an agent is running, badge when it needs you), Settings.
- **Projects as windows**: opening a project animates a window over the desktop that contains the Claude-style workspace from section 2 (sidebar, chat, side panes). It can be maximized (default), tiled side by side with another project, or minimized to the dock.
- **Projects root folder** (kept): one setting (Settings → General → Projects folder). New projects are created as sub-folders there (sidebar → Add project → New project…); any other folder can still be added as a project (Add project → Open folder…).

## 2b. The Orchestrator and voice (double-tap Ctrl)

**The Orchestrator** is one always-available main agent that sits above every project.

- **Summon**: double-tap Ctrl. A small floating bubble (dictation-pill style) appears in its own borderless, always-on-top window, even while Bhippi is minimised or behind other apps; the app window is left where it is. Double-tap again, Esc or × dismiss it; running work continues. The global trigger is a low-level keyboard hook and is the default (Settings → Orchestrator → Where: Everywhere / In Bhippi only).
- **Position** (2026-11-25): drag the pill, or the panel by its header, anywhere on any monitor; the place is saved and the bubble reappears there (pulled back on screen if that monitor is gone). The panel's maximise button shows the run full size in the app window (restoring it if minimised), with a "Bubble" button back.
- **Flow**: your speech is transcribed live into a small chat panel above the bubble → sent automatically when you stop speaking (or on Enter; you can also just type) → the Orchestrator acts → it replies in text and speaks the reply. Speaking while it talks interrupts it.
- **Model switcher**: the Bhippi logo at the top of the panel opens a picker for the Orchestrator's agent, model and account.
- **What it can do** (through the same local MCP tools as section 4.7, plus app-level ones):
  - `project_create(name, template?)`: makes a folder under the Projects root, runs `git init`, registers it, opens it.
  - `project_list`, `project_open`, `project_continue` (reopens the last active chat of a project and resumes it).
  - `chat_spawn`, `chat_send`, `chat_status`, `chat_result`, `handoff_create`: start work in any project with any agent/model, check on it, pass work along.
  - `app_state`: what is running, what is waiting for approval, today's usage; `app_navigate`: show a project, a chat, Mission Control, settings, or "home" (the plain projects window; the old "desktop" target was removed with the desktop).
  - Example: "make a new app called invoice tracker and start building the backend with Codex" → creates the folder, opens the project, spawns a Codex chat with a brief, and tells you it has started.
- **Guard rails**: it works only inside the Projects root and registered projects; deleting anything, pushing to git, and full-auto mode always ask first; spoken confirmation ("yes, do it") is accepted only for the question it just asked.

**Voice pipeline**

| Stage | Default (local, no key) | Optional (cloud, faster) |
|-------|-------------------------|--------------------------|
| Voice activity / end-of-speech | Silero VAD in the app | same |
| Speech → text | whisper.cpp (small/turbo model, GPU if available) | Deepgram streaming (your key in Settings → Voice; lowest latency, live partial words) |
| Text → speech | Kokoro or Piper (local neural voices, streamed sentence by sentence) | Deepgram Aura or another provider if you add a key |

- Local models are downloaded on first use (a few hundred MB), not shipped in the installer.
- Target: first transcribed words within 300 ms and first spoken word of the reply within about 1 s of the model starting to answer. Fully local speed depends on this PC's GPU; the exact local models are chosen by a latency test on this machine at the start of the voice phase.
- "Runs locally" covers the voice models and the app. The agent models themselves (Claude, Codex, etc.) are still cloud services reached through their CLIs.
- Settings → Voice: mic and speaker choice, engine per stage, Deepgram key (keychain), voice and speed, auto-send delay, speak replies on/off, push-to-talk vs hands-free.

## 2c. Clean desktop, browser, apps, wake word, computer use

> **Partly removed on 2026-11-25 at the user's request:** the desktop, the wallpapers, the widgets, the dock's full browser window and the Windows apps in the dock (and their launcher) are gone. The browser stays as the project window's Browser pane; the wake word, dictation and computer use stay as described below. The visual rule (clean, few borders, one accent) still applies to every screen.

**Visual rule: very clean.** *(Desktop part removed 2026-11-25.)* The desktop is the live wallpaper plus a few quiet widgets and the dock. No notes, no sticky panels, no dense dashboards, no clutter. Widgets are small, translucent, and hideable; with all of them hidden the desktop is just wallpaper, clock and dock. Every screen follows the same rule: generous spacing, few borders, one accent color, nothing on screen that is not needed right now.

**Wallpapers** — *Removed on 2026-11-25 at the user's request.*
- **First launch looks like macOS**: full-screen live wallpaper, slim translucent menu bar on top, centred dock at the bottom, nothing else until you add widgets.
- **Presets**: 10–15 live wallpapers, all 4K (3840×2160), seamless loops of 10–30 seconds, in a mix of styles including anime-style scenes, plus about 10 still images in 4K. One is selected by default.
- **Your own**: Settings → Desktop → Wallpaper has three tabs: *Live presets*, *Still presets*, *Custom*. Custom accepts any video (mp4/webm/mov; non-looping videos simply restart) or any single image (jpg/png/webp), with fit options (fill, fit, centre) and a dim slider so widgets stay readable. The picker shows thumbnails and a live preview before applying.
- **Where presets come from**: wallpapers taken from actual anime shows or from artists' pages are copyrighted and are not bundled. Presets are sourced only from files whose license allows it (CC0 or equivalent free-use libraries, checked per file and recorded in `assets/wallpapers/LICENSES.md`) or made for Bhippi. Anything else you like, you add yourself through Custom for your own use.
- **Delivery**: fifteen 4K loops are roughly 1–2 GB, so they are not inside the installer. The app ships with one live and three still wallpapers; the rest download on demand from the private repo's releases the first time you pick them (same token as updates), and are cached under the data folder.
- **Performance**: 4K video is decoded on the GPU (Windows Media Foundation hardware decoding, H.264 so no extra codec is needed) at up to 30 fps; it pauses when a project window covers the desktop, when Bhippi is minimized, and on battery. A "Reduce wallpaper quality" switch plays a 1080p version on weaker hardware. This replaces the earlier 1080p cap.

**Browser as a real app**
- *(Removed on 2026-11-25 at the user's request: the dock's full browser window. The browser is the project window's Browser pane.)* A full browser window opened from the dock (tabs, address bar, back/forward, downloads, history), not only a side pane inside projects. The same engine serves both.
- Chromium-based: it runs on WebView2, which is Microsoft's embedded Chromium (the Edge engine). Cookies and logins persist in a Bhippi-owned profile folder, so signing in once stays signed in across restarts.
- **Google sign-in risk**: Google often refuses logins from embedded browsers ("This browser or app may not be secure"). This is tested first in the browser phase. If WebView2 is refused, the fallback is to drive a real Chrome or Edge with a dedicated Bhippi profile over the DevTools protocol, shown as a managed window instead of an embedded one.
- Agents use this same browser for anything web-related (research, testing your app, filling forms), in a tab you can watch and take over, with the safety rules in section 4.6. Tabs opened by an agent are labelled with the chat's planet name.

**Apps in the dock** — *Removed on 2026-11-25 at the user's request* (with the launcher grid and Start-menu reading).
- Settings → Desktop → Apps: add any installed Windows program (pick from the Start menu list or browse to an `.exe`/shortcut). Its real icon appears in the dock and in a launcher grid.
- Clicking it launches the program and Bhippi tracks its window (running dot in the dock, click to focus, close from the dock).
- "Opens inside Bhippi": true embedding of another program's window is only possible for some programs (classic desktop apps); Store apps, elevated apps and many GPU apps refuse it. The plan is best-effort framing: Bhippi places and sizes the app's window over its own work area and keeps it there while Bhippi is in front, so it feels inside; apps that cannot be handled this way simply open as normal windows.

**Wake word and voice modes** (Settings → Voice, all off by default)
- **Wake word**: say "Chamunda" to open the Orchestrator and start listening, like double-tap Ctrl; say "Chamunda end" to stop. Detection runs fully on this PC with a small always-on model trained for that word (openWakeWord-style, through ONNX Runtime); audio is discarded unless the wake word fires. A mic indicator is always visible while it is on.
- **Dictation**: say "start typing" (or use a shortcut) and your speech is typed into whatever app has focus, inside or outside Bhippi; "stop typing" ends it.
- A custom wake word needs recorded samples of you saying it for good accuracy; false triggers and misses are tuned with a sensitivity slider.

**Computer use** (Settings → Computer use, off by default)
- When on, the Orchestrator can operate the PC itself for tasks that have no better route: it takes screenshots, moves the mouse, clicks and types, using a model that supports computer control. Preferred order stays: project tools → built-in browser → computer use last.
- Guard rails: a visible border and banner while it is in control; pressing Esc three times or saying "Chamunda end" stops it instantly; it never types passwords, payment details or one-time codes; purchases, sending messages, deleting files and system settings always ask first; an allow-list of apps it may touch.
- Windows blocks simulated input into elevated (administrator) windows and the secure desktop; those stay manual.

## 3. Tech stack

| Layer | Choice | Why |
|-------|--------|-----|
| Language | **Rust** (stable, MSVC target), one Cargo workspace | Your requirement; one language end to end |
| UI toolkit | **GPUI** (the GPU-accelerated Rust UI framework behind the Zed editor) + the `gpui-component` widget library | The only Rust toolkit proven on exactly this kind of app: Zed is a Rust desktop app with chat panels, terminals, diffs and agent sessions. Gives smooth animation, rounded translucent surfaces and virtualized lists. Alternatives considered: Iced (less polished text and animation), egui (fast to build but not pixel-precise) |
| Async | Tokio for processes, sockets and timers; GPUI's executor for UI | Standard |
| Agent protocol | `agent-client-protocol` Rust crate (ACP is maintained by the Zed team, Rust-first) | Covers most CLIs with one adapter |
| Terminal | `portable-pty` (ConPTY) + `alacritty_terminal` for emulation, drawn by a GPUI element | Same approach Zed uses |
| Markdown / code | `pulldown-cmark` + `syntect` or tree-sitter highlighting, rendered to GPUI text | Rich chat without a web view |
| Diff | `similar` crate + a custom side-by-side / inline diff element | |
| Storage | SQLite via `rusqlite` (bundled); secrets in Windows Credential Manager via `keyring` | Durable history, safe keys |
| Built-in browser | `wry` (WebView2) hosted as a child surface inside the Browser pane, controlled over the Chrome DevTools Protocol | Displays websites only |
| ~~Video wallpaper~~ | Removed on 2026-11-25 with the desktop (the `bhippi-media` crate is gone) | |
| Voice | `cpal` (mic/speaker), Silero VAD and Kokoro/Piper TTS through `ort` (ONNX Runtime), `whisper-rs` (whisper.cpp), Deepgram over `tokio-tungstenite` | All native Rust bindings, runs locally |
| Global hotkey | `windows` crate low-level keyboard hook for double-tap Ctrl | |
| HTTP | `reqwest` (weather, GitHub Releases, Deepgram) | |
| MCP server | `rmcp` (official Rust MCP SDK) on localhost | Browser, handoff and orchestrator tools |
| Updates | Own updater: GitHub Releases API with your token → download → SHA-256 check → swap on restart | Small, no framework needed |
| Installer | Inno Setup or WiX (via `cargo-packager`), single `.exe` around 30–50 MB | |
| Tests | `cargo test` (unit + integration with a scripted fake agent), GPUI test harness for views, a `--smoke` flag that boots the app, exercises it and saves a screenshot | CI without real API keys |

**What 100% Rust costs, honestly:** GPUI has far fewer ready-made widgets than the web. Rich chat rendering, the diff view, settings forms, drag-to-arrange widgets and the video wallpaper are each hand-built. In-app background blur (frosted glass behind the dock and menu bar over a moving video) is not something GPUI offers today; the plan uses a pre-blurred copy of the wallpaper frame under those surfaces, or solid translucent tints if that proves too slow. GPUI's API also changes between releases, so the version is pinned. Expect roughly double the UI time of the web approach.

---

## 4. Internal architecture

### 4.1 Processes

One native process, `bhippi.exe`, with two halves that talk over channels:

```
UI thread (GPUI)
   ├─ App window: title bar, Settings sheet, palette, dialogs (the desktop shell was removed 2026-11-25)
   ├─ Project workspace: sidebar, chat, composer, side panes
   └─ Orchestrator bubble (its own always-on-top window) + voice panel
        ▲ state snapshots / events        │ commands
        │ (bounded channels)              ▼
Core runtime (Tokio, background threads)
   ├─ SessionManager ── one AgentSession task per chat
   ├─ Adapters ── spawn and drive each CLI as a child process
   ├─ AccountRouter ── profiles, limits, auto-switch
   ├─ PtyManager ── ConPTY terminals
   ├─ GitService ── worktrees, diff, status
   ├─ HandoffService + Orchestrator tools
   ├─ VoiceEngine ── mic, VAD, STT, TTS
   ├─ BrowserHost ── WebView2 tabs + DevTools control
   ├─ Updater
   └─ Bhippi MCP server (127.0.0.1) ── tools exposed to agents
SQLite (single writer in the core; UI reads through the core)
```

The UI thread never blocks on a CLI, the disk or the network: it only renders the latest state and sends commands. Each CLI runs as its own child process, so a crashing or flooding agent cannot take the window down.

### 4.2 Repo layout

```
Cargo.toml                 workspace
crates/bhippi-protocol/    normalized events, commands, records (serde)
crates/bhippi-store/       SQLite schema, migrations, queries
crates/bhippi-core/        sessions, account router, scheduler, handoff, git
crates/bhippi-adapters/    claude, codex, acp, pty
crates/bhippi-mcp/         local MCP server: browser, handoff, orchestrator tools
crates/bhippi-voice/       audio I/O, VAD, STT, TTS engines
crates/bhippi-browser/     WebView2 host + DevTools protocol client
crates/bhippi-ui/          design tokens, components, views
crates/bhippi-fake-agent/  scripted ACP agent for tests
app/                       the `bhippi` binary: wiring, updater, smoke mode
.github/workflows/         ci.yml  release.yml
```

### 4.3 The adapter layer (the core of the product)

Every CLI is wrapped by an adapter that implements one interface and emits one normalized event stream. The UI never knows which CLI it is talking to.

```rust
#[async_trait]
pub trait AgentAdapter: Send + Sync {
    fn id(&self) -> &str;                              // "claude" | "codex" | ...
    async fn detect(&self) -> Option<Install>;         // path, version, logged in?
    fn capabilities(&self) -> Capabilities;            // models, modes, images, resume, mcp, usage, plan
    async fn start(&self, opts: StartOptions) -> Result<SessionHandle>;
}

pub struct SessionHandle {
    pub commands: mpsc::Sender<SessionCommand>,        // Send, Approve, Interrupt, SetModel, SetMode, Dispose
    pub events: mpsc::Receiver<AgentEvent>,
}

pub enum AgentEvent {
    MessageDelta { .. }, MessageDone { .. }, ThinkingDelta { .. },
    ToolStart { .. }, ToolUpdate { .. }, ToolEnd { .. },   // kind: Bash | Edit | Read | Search | Web | Mcp | Other
    ApprovalRequest { .. },
    PlanUpdate { .. },                                     // task list
    FileChanged { .. },
    Usage { .. },                                          // tokens in/out, cache, cost, context used/limit
    Status(ChatStatus),                                    // Idle | Running | Waiting | Error | Done
    AccountExhausted { reason, resets_at },
    Error { message, fatal },
}
```

**Adapters, as confirmed by the Phase 0 research** (full detail and sources in [docs/cli-spike.md](docs/cli-spike.md); the research read vendor docs, so exact field names still need a check against each CLI's `--help` when its adapter is written):

| Adapter | Used for | Transport |
|---------|----------|-----------|
| `claude` | Claude Code | The Agent SDK is TypeScript/Python only, so the Rust adapter drives the `claude` binary directly in its stream-JSON mode (`claude -p --input-format stream-json --output-format stream-json`), which carries permissions, resume, usage and MCP config. Fallback: the `claude-agent-acp` adapter executable through the generic ACP adapter |
| `codex` | OpenAI Codex CLI | `codex app-server` (JSON-RPC over stdio, marked experimental); reports token usage, rate limits and reset times |
| `acp` (generic) | OpenCode (`opencode acp`), Antigravity (`agy acp`), Grok Build (`grok agent stdio`), Kimi Code (`kimi acp`), legacy Gemini CLI (`gemini --acp`), and any other CLI speaking **Agent Client Protocol** v1 | JSON-RPC over stdio via `@agentclientprotocol/sdk`. One adapter, many agents; adding a new ACP agent is a config entry (command + args), no code |
| `pty` (fallback) | Aider and anything without a structured mode; also the "raw CLI" terminal view for every agent | Runs the CLI's own TUI inside a terminal tab. No tool cards or approvals, but works with every CLI |

Findings that change the plan:
- **Gemini CLI was retired for consumer accounts (June 2026)**; Antigravity's `agy` CLI replaces it and is not IDE-only.
- **Antigravity's FAQ says wrapping `agy` in third-party apps is unsupported on consumer plans** (policy risk), and piped output was reported broken on Windows. Treated as best-effort.
- **Kimi CLI is archived**; Kimi Code CLI (`kimi`) replaces it. **Grok's official CLI is Grok Build** (`grok`), in beta.
- **OpenCode**: no documented native Windows install was found; may need WSL.
- **Account profiles**: a config-directory variable is confirmed for Claude (`CLAUDE_CONFIG_DIR`), Codex (`CODEX_HOME`), Kimi (`KIMI_CODE_HOME`) and Gemini (`GEMINI_CLI_HOME`). None is documented for Grok, Antigravity or OpenCode, so multi-account for those is limited to API keys until proven otherwise.
- **Limit signals for auto-switch**: documented for Claude and Codex (with reset times). Not documented for OpenCode, Antigravity, Grok or Kimi, so auto-switch starts on Claude and Codex and stays manual for the rest until tested live.

**Custom agents**: Settings → Agents → Add lets the user register any command as ACP or PTY type. This is how "and others" stays true without new releases.

**Detection**: on launch and on demand, each adapter looks up its binary on PATH (plus common npm/pnpm/scoop/homebrew locations), reads the version and login state, and Settings shows Installed / Not installed (with install command) / Needs login (with a button that opens the CLI's login in a terminal tab). Bhippi uses each CLI's own login; it does not handle or store their credentials.

### 4.3a Multiple accounts per provider, with automatic switching

**What it does**: add as many accounts as you want for each provider (Anthropic, OpenAI, Google, xAI, Moonshot, and any custom agent). When the account a chat is using runs out (usage limit, rate limit, quota, or expired login), the chat moves to the next available account on its own and carries on.

**Account model**: `accounts(id, provider, label, kind, profile_dir, priority, enabled, status, exhausted_until, last_used_at)`
- `kind = subscription` — a CLI login (Claude Pro/Max, ChatGPT plan, etc.). Each account gets its own isolated profile folder under `%APPDATA%/BhippiOS/profiles/<provider>/<account>/`, and the CLI is launched pointing at it through that CLI's config-directory environment variable (for example `CLAUDE_CONFIG_DIR`, `CODEX_HOME`; the exact variable per CLI is confirmed in the Phase 0 spike). "Add account" opens that CLI's normal login in a terminal tab inside the fresh profile, so Bhippi never sees the password.
- `kind = api_key` — a key stored in the OS keychain and injected as an environment variable when the CLI starts.

**Switching logic (AccountRouter in the Agent Host)**
1. Each adapter maps its CLI's "limit reached" signals (structured error events, HTTP 429/quota errors, known limit messages, auth failures) to one normalized event: `account.exhausted { reason, resetsAt? }`.
2. The router marks that account exhausted until `resetsAt` (or a default cool-down when the CLI gives no reset time) and picks the next enabled account for the same provider by the chosen strategy: **Priority order** (default), **Round robin**, or **Least recently used**.
3. The chat's CLI process is restarted under the new profile. It resumes the native session where the CLI allows it across accounts; otherwise the app replays an automatic handoff brief (same mechanism as section 4.7) so the work continues from where it stopped. The interrupted turn is re-sent once.
4. The chat shows a small inline note: "Switched from Anthropic · Personal to Anthropic · Work (usage limit, resets 6:00 PM)". The chat header always shows which account is active.
5. If every account for that provider is exhausted, the chat pauses with the earliest reset time and offers: wait and auto-resume, or hand off to another provider's agent. Optional setting: fall back to another provider automatically.
6. Exhausted accounts return to the pool on their own when the reset time passes.

**Settings → Accounts** (new section, between Agents and Models & Keys): per provider, a reorderable list of accounts with label, type, status (Active / Available / Exhausted until … / Needs login), usage where the CLI reports it, enable switch, Re-login, Remove; plus global options: Auto-switch on/off, strategy, cross-provider fallback on/off, notify on switch.

**Caveats**
- Which signals each CLI emits when a limit is hit, and whether a session can resume under a different account, are unverified and go into the Phase 0 spike. Where a CLI gives no clear signal, auto-switch for it stays off and switching is manual.
- Providers' terms differ on holding several accounts and rotating between them to get past plan limits; some consumer plans prohibit it and can suspend accounts. API keys and separately paid plans you are entitled to use are the safe case. Check each provider's terms for the accounts you add.

### 4.4 Sessions, concurrency, isolation

- One OS process (or connection) per chat. Many chats run simultaneously; a scheduler caps concurrent *running* turns (default 6, configurable) and queues the rest.
- **Workspace mode per chat**: `Shared folder` (default for a single chat in a project) or `Git worktree` (auto-suggested when a second writing chat starts in the same project, so two agents never overwrite each other). Worktree chats get a branch `bhippi/<planet>-<slug>`, with Merge / Open PR / Discard actions.
- Every event is appended to SQLite (`events` table) as it arrives; the UI is a projection of that log. Restarting the app restores every chat, and adapters that support resume reattach to their native session id.
- Crash handling: a dead CLI process marks the chat `error` with a Restart button that resumes from the stored native session id or, failing that, replays a summary.

### 4.5 Data model (SQLite)

`projects(id, name, path, default_agent, settings_json)`
`chats(id, project_id, planet_name, title, agent_id, model, mode, workspace_mode, worktree_path, branch, native_session_id, status, parent_chat_id, pinned, archived, created_at, updated_at)`
`events(id, chat_id, seq, type, payload_json, ts)`
`handoffs(id, from_chat_id, to_chat_id, brief_md, files_json, status, created_at)`
`usage(chat_id, turn, input_tokens, output_tokens, cache_tokens, cost_usd, context_used, context_limit)`
`settings(key, value_json)` · `agents(id, type, command, args_json, env_json, enabled)`

### 4.6 Built-in browser

- Each browser tab is a WebView2 instance (via `wry`) placed as a child surface over the Browser pane's rectangle, with its own user-data folder, separate from your real browser. It is the only web view in the app and never renders the app's own UI. Because it is a native child surface, GPUI popovers cannot draw on top of it; menus near it are positioned to avoid overlap.
- Agents control it through the **Bhippi MCP server**, which the core injects into every adapter that supports MCP. Tools: `browser_navigate`, `browser_read_text`, `browser_snapshot` (accessibility tree with element refs), `browser_click`, `browser_type`, `browser_screenshot`, `browser_console`, `browser_network`, `browser_tabs`. Implemented over WebView2's Chrome DevTools Protocol interface.
- Each chat owns its own tabs; the pane shows a "Saturn is using this tab" banner with a Take over button.
- Safety: per-site allow prompts on first visit by an agent, downloads always ask, no access to `file://` or app-internal URLs, page content is treated as data for the agent and never as user instructions.
- Dev-server preview: detect `localhost` URLs printed in a terminal and offer "Open in browser pane".

### 4.7 Handoff between chats

A handoff passes work from one chat to another (same or different agent, same or different project).

1. Trigger: `/handoff` in the composer, the Handoff button in the chat header, or the agent itself calling the MCP tool `handoff_create`.
2. The source chat's agent is asked to write a **brief** in a fixed template: goal, what is done, what is left, key files, decisions made, how to verify. The app attaches changed-file list and diff summary automatically.
3. User picks the target: a new chat (choose agent, model, project, workspace mode) or an existing chat. The brief is editable before sending.
4. Target chat receives the brief as its first message, shown as a Handoff card linking back to the source. The source shows "Handed off to ♂ Mars".
5. When the target finishes a turn, an optional short report is posted back to the source chat.

**Sub-chats (2026-11-26)**: every chat's MCP path has `subchat_spawn(brief, agent?, model?, effort?, mode?, workspace: shared|worktree)`, `subchat_send`, `subchat_status`, `subchat_result`, `subchat_list` and `subchat_wait(ids, timeout_s, mode)`; children are planet-named chats in the same project with `parent_chat_id`, within a depth limit, a limit per chat and the cost budget per tree (section 11).

**Orchestrator mode (Phase 5)**: a lead chat gets extra MCP tools — `chat_spawn(agent, model, brief)`, `chat_send`, `chat_status`, `chat_result` — so one agent (for example Fable as lead) can fan work out to cheaper models and other CLIs and collect results. Guard rails: max child chats, per-run cost budget, every spawn visible in the sidebar under its parent.

### 4.8 Context pane data

Fed by `usage` and `tool` events: context used vs limit as a segmented bar, per-turn tokens and cost, session total, cache hit rate, list of files read/edited, active MCP servers and tool count, current mode, running loops or background tasks, and a Compact action where the adapter supports it. Adapters that do not report usage show "not reported by this CLI" instead of guessed numbers.

### 4.9 Security

- The app's own UI is native Rust, so there is no script-injection surface in it. The browser pane's WebView2 gets no bridge into the app: no host objects, no custom protocols, no IPC handler.
- API keys and tokens only in Windows Credential Manager (`keyring`); never in SQLite or logs.
- Permission modes map to each CLI's native approval system; "Full auto" requires an explicit per-project opt-in.
- Bhippi MCP server binds to `127.0.0.1` with a per-launch random token.
- Updates verified by signature (section 6).

---

## 5. Design system (external look and feel)

- **Tone**: simple, sober, clean. Warm off-white / near-black backgrounds, one accent color (Bhippi's own), generous spacing, no gradients or glow.
- **Tokens** (a Rust `Theme` struct, light and dark): bg, bg_raised, border, text, text_muted, accent, success, warn, danger; 4px spacing scale; radii 6/10/14; one sans family for UI, one serif option for assistant prose, one mono for code.
- **Components** (each built once in the `bhippi-ui` crate as GPUI elements, with hover, focus, disabled, loading states): Button (primary / secondary / ghost / danger, 3 sizes), IconButton, Input, Textarea, Select, Switch, Tabs, Tooltip, Dialog, Popover, Command palette (Ctrl+K), Toast, Sidebar item, Chat bubble, Tool card, Diff block, Approval card, Task list, Status dot, Meter, Split handle.
- **Behavior details**: streaming text without layout jump, sticky scroll-to-bottom with "new messages" pill, keyboard-first (Ctrl+N new chat, Ctrl+1..9 switch, Ctrl+\ split, Ctrl+` terminal, Ctrl+B browser, Esc stop), every pane remembers its size per project, light/dark/system themes.
- **Accessibility**: full keyboard navigation, visible focus rings, 4.5:1 contrast, reduced-motion support.

### Settings (left-nav layout, searchable)

1. **General** — theme, font size, language, launch on startup, default project folder, send key
2. **Agents** — per CLI: detected path and version, login status, default model, default mode, extra args, env vars; Add custom agent (ACP or PTY)
2a. **Accounts** — unlimited accounts per provider, drag to set priority, status and reset times, auto-switch toggle and strategy, cross-provider fallback (section 4.3a)
3. **Models & Keys** — default model per agent; API keys are managed as accounts
4. **Chats** — naming theme (planets default), default workspace mode, concurrency limit, auto-archive
5. **Permissions** — default mode, per-project allow rules, full-auto opt-in
6. **Terminal** — shell, font, scrollback, cursor
7. **Browser** — homepage, allowed sites, clear data, downloads folder
8. **Git** — worktree location, branch prefix, GitHub sign-in (device flow)
9. **MCP servers** — add/remove servers shared with all agents that support MCP
10. **Notifications** — chat finished, approval needed, update available
11. **Keyboard** — rebindable shortcuts
12. **Updates** — current version, channel (Stable / Beta), auto-download toggle, Check now, release notes
13. ~~**Desktop**~~ — removed on 2026-11-25 with the desktop; the Projects folder is under General
14. **Voice & Orchestrator** — double-tap Ctrl (in-app / global), mic and speaker, speech-to-text engine, Deepgram key, voice and speed, speak replies, default orchestrator model
15. **About** — version, licenses, logs folder, export diagnostics

---

## 6. Updates and releases

**How users get updates**

0. One-time setup: create a fine-grained GitHub token limited to the `BhippiOS` repo with **Contents: Read-only**, and paste it in Settings → Updates. It is saved in the OS keychain and sent only to GitHub's API. If it expires or is missing, Settings shows "Update check failed: token needed" instead of failing silently. Every PC you install the app on needs this token once.
1. On launch and every 6 hours, the built-in Rust updater asks the GitHub Releases API for the private repo (`memegyanfactory-gif/BhippiOS`) using that token, and compares the latest release tag with its own version.
2. If a newer version exists it downloads in the background (toggle in Settings).
3. A toast and the sidebar badge show "Update v1.2.0 ready — Restart to update", with a link to release notes.
4. The update installs on restart, or silently on next quit. The app never restarts on its own while any chat is running.
5. Channels: `latest` (stable) and `beta` (pre-releases).
6. After updating, a "What's new" dialog shows the release notes once.

**How releases are made**

- Conventional commits; `cargo xtask release` bumps the version and pushes a `vX.Y.Z` tag.
- `release.yml` (GitHub Actions, runs inside the private repo with its built-in token) runs `cargo build --release`, packages the Windows installer (x64), and uploads it plus a `SHA256SUMS` file to a GitHub Release in the same private repo. Private-repo Actions minutes are limited on the free plan (Windows runners count double, and Rust release builds are slow), so releases build only on tags; a local `cargo xtask release` fallback builds and uploads from this PC.
- `ci.yml` on every push: `cargo fmt --check`, `cargo clippy`, `cargo test`, smoke run.
- The updater verifies each download against the SHA-256 hash published with the release and an ed25519 release signature (public key built into the app; private key outside the repo), downloads to a temp folder, and swaps on restart (a running Windows exe can be renamed but not overwritten, so the old one is renamed, the new one moved in, and the old one deleted on next start; a version that does not confirm it started within 90 s is rolled back). The exe has no Authenticode signature, which is acceptable because the only source is your own private repo.

**Repo setup (Phase 0)**: `git init`, set `origin` to the BhippiOS URL, `main` protected, releases from tags only. Pushing is done by you or with your explicit go-ahead each time.

---

## 7. Phases and acceptance criteria

| Phase | Scope | Done when |
|-------|-------|-----------|
| **0. Foundation** (1 wk) | Rust toolchain; Cargo workspace; GPUI window; protocol and store crates; design tokens and first components; smoke mode; CI; repo connected. *CLI research is already done (docs/cli-spike.md).* | `cargo run` opens the app; `cargo test` and the smoke run pass; a project and planet-named chats persist across restarts |
| **1. Single chat, one agent** (2–2.5 wk) | Core runtime, generic `acp` adapter + fake agent, `claude` adapter, chat view (streaming markdown, code blocks, tool cards, approvals, task list), composer | A full coding task runs in one chat with approvals; history survives restart; integration tests pass on the fake agent |
| **2. Many chats, many projects** (1.5 wk) | Sidebar, planet naming, status dots, split view, Mission Control, scheduler, worktree mode | 4 chats across 2 projects run at once without UI lag; two writers in one repo are isolated |
| **3. OS shell** (2 wk) — *removed on 2026-11-25 at the user's request, except the Projects root folder* | Desktop, menu bar, dock, project window frames and animations, widgets (Now working on, Today, Recent, Weather, ARR), video wallpaper, Projects root folder | App opens to the desktop with the wallpaper playing; widgets show live data; opening a project animates into the workspace; wallpaper pauses when covered |
| **4. More agents and accounts** (1.5 wk) | `codex` adapter; ACP configs for OpenCode, Antigravity, Grok, Kimi; `pty` fallback; detection; multi-account profiles + AccountRouter auto-switch | Each installed CLI starts from the New Chat picker; with two Claude or Codex accounts, a simulated limit on the first moves the chat to the second and the task continues |
| **5. Panes** (2.5 wk) | Terminal tabs + raw CLI mode, Files tree + diff + accept/revert, Context pane, built-in browser + MCP browser tools | An agent opens a page, reads it, clicks and screenshots while you watch; context meter matches CLI-reported usage |
| **6. Orchestrator and voice** (2.5 wk) | Handoff flow, orchestrator tools, double-tap Ctrl bubble, mic + VAD, local and Deepgram speech-to-text, local text-to-speech, model switcher, budgets | Double-tap Ctrl, say "create a new project called X and start the backend with Codex": the folder appears, a chat starts, and the reply is spoken; a Claude chat hands a task to a Codex chat and gets its report |
| **6a. Browser app, apps dock, wake word, computer use** (2.5 wk) | Full browser window with persistent profile and Google sign-in test; add-app flow, dock icons, window tracking and framing; "Chamunda" wake word and dictation; computer-use tools with guard rails | Google login survives a restart (or the Chrome/Edge fallback is in place); a Windows app launches from the dock; "Chamunda" opens the Orchestrator and "Chamunda end" closes it; with computer use on, it completes a simple task in another app and stops instantly on triple Esc |
| **7. Settings, updates, release** (1.5 wk) | All settings pages, updater with token field, release workflow, Windows installer, "What's new" | Installing v0.9.0 then publishing v0.9.1 produces the update notification and a successful update |
| **8. Polish** (1.5 wk) | Command palette, shortcuts, notifications, empty/error states, performance pass (10k-message chat, 8 live chats, wallpaper on), accessibility pass, docs | No dropped frames while streaming in 4 panes |

Total: roughly 19–21 weeks of focused work to v1.0 (about double the web-UI estimate, because every widget is hand-built in Rust). A usable build with real chats across projects exists after Phase 2 (about 5 weeks).

---

## 8. Team plan (this session as lead)

| Role | Model | Work |
|------|-------|------|
| **Lead / architect** (this session) | Fable 5.2 | Owns `bhippi-protocol`, `bhippi-core`, the adapter trait, UI architecture and state flow, orchestrator design, security review, integration of every phase, final verification in the running app |
| **Feature engineers** | Opus 5.5 | One crate each: adapters (codex, acp, claude), browser host + MCP tools, voice engine, git worktree service, updater + release pipeline, video wallpaper |
| **UI and tests** | Sonnet 5.5 | `bhippi-ui` components, settings pages, sidebar, widgets, Files/Context panes, fake-agent scripts, integration tests |

Working rules: the lead writes the protocol types first, so parallel workers code against a fixed contract; each worker owns one crate (no two writers on the same files); every piece returns to the lead for review and is run in the real app before a phase is marked done; nothing is pushed to GitHub without your go-ahead.

---

## 9. Main risks

| Risk | Mitigation |
|------|------------|
| GPUI is young: API changes between releases, thin documentation, few ready-made widgets | Pin the exact version; isolate toolkit code in `bhippi-ui`; Phase 0 proves window, text, lists, input and images before anything else is built on it. If GPUI cannot do something essential on Windows, Iced is the fallback and only `bhippi-ui` is rewritten |
| Frosted-glass blur over a moving video is not available in GPUI | Pre-blurred wallpaper frame under dock and menu bar, or translucent tint |
| Video decoding and upload each frame costs GPU/CPU | Cap wallpaper at 30 fps and 1080p, pause when covered, hidden or on battery |
| Native WebView2 surface cannot be overlapped by app UI | Lay out menus and popovers away from the browser pane; hide the surface while a modal is open |
| Local voice speed depends on this PC's GPU | Latency test picks the models; Deepgram is the fast path when a key is present |
| A global keyboard hook sees every key press | In-app double-tap by default; global hook is opt-in and only inspects the Ctrl key |
| CLI output formats change between versions | Adapters pin a tested version range, warn on unknown versions, and fall back to PTY mode |
| Vendor terms (Antigravity wrapping on consumer plans; multi-account rotation) | Flagged in Settings next to the affected agent/account; your choice to enable |
| Windows PTY quirks (ConPTY, path quoting, PowerShell vs cmd) | Windows is the only target; dedicated integration tests |
| Two agents editing the same files | Worktree mode auto-suggested; shared-folder conflict detection on file-change events |
| Runaway cost in orchestrator mode | Concurrency cap, per-run budget, child limit, visible spend in Context pane |
| Update token expires or leaks | Fine-grained, read-only, single-repo token in Credential Manager; clear error in Settings; rotate from GitHub at any time |
| Web page content steering an agent | Site allow prompts, page text delivered to agents as tool data, downloads always ask |
| Rust compile times slow iteration | Split crates, incremental dev builds, `cargo check` during development, release builds only for packaging |

---

## 10. Open questions for you

Answered:
- **ARR widget**: shows Watchfiwn's ARR first. The connection details come later; until then the widget takes a manually entered number. It is built as a list of **revenue sources** (one per app or site), each with its own connector, so more apps can be added over time and the widget shows the per-source numbers and the total.
- **Weather**: default city is Delhi, India. An "Use my current location" switch (Settings → Desktop → Weather) detects the location through Windows Location Services, which asks for Windows permission once; if permission is off or detection fails it falls back to the chosen city. IP-based lookup is not used, because it sends your address to a third party and is often wrong.
- **Wallpapers**: no files of your own; presets are sourced from free-licence video libraries (see `assets/wallpapers/LICENSES.md`). YouTube is not used as a source: downloading from it breaks its terms and almost everything there is copyrighted.

- **Projects root folder**: `D:\Projects`. A new project named X is created at `D:\Projects\X` (next to the app's own source folder, never inside it). Changeable in Settings → General → Projects folder.

- **Agents are bring-your-own**: Bhippi supports every listed CLI but needs none of them. Each user signs in to whichever CLIs and plans they already have (Claude, Codex, Antigravity, Grok, Kimi, OpenCode…); nothing requires buying a subscription. Agents that are not installed or not signed in are shown as such, with an install or sign-in action, and never block the rest of the app. The owner currently uses Claude only; Codex is supported but not signed in.
- **CLI updates**: Bhippi checks each installed CLI's version against its published latest version on start and every few hours, shows "Update available" next to that agent, and can run the CLI's own update with one click. It never updates a CLI on its own.
- **Composer model picker** (modelled on T3 Code's chat panel, see `docs/t3code-notes.md`): the chat box has a provider + model selector; each provider lists its own models; picking a model applies to that chat.

Still open:
1. **Watchfiwn ARR source**: which system holds the subscriptions (payment provider or your own database)?

## 11. Status

- Done: plan; CLI research (docs/cli-spike.md); Git, Rust and C++ build tools installed.
- Done (Phase 0, Rust): Cargo workspace; `bhippi-protocol` (events, records, planet names); `bhippi-store` (SQLite, migrations, event log); `bhippi` app with a GPUI window showing the project workspace shell (projects, planet-named chats, add/remove/archive, light/dark theme); 13 unit tests; `--smoke` run; CI workflow.
- Done (Phase 1, first slice): adapter contract in `bhippi-protocol`; `bhippi-core` session runtime (one actor per chat, events saved before they reach the UI, status and native session id tracked, failed starts and mid-turn deaths reported); `bhippi-adapters` generic ACP adapter with built-in configs for OpenCode, Antigravity, Grok Build, Kimi Code and Gemini; `bhippi-fake-agent` scripted demo agent; `bhippi-ui` (theme, transcript model, markdown, multi-line text input, chat view with tool cards, approvals, task list); the app window wired to all of it. 97 tests; the smoke run holds a real conversation with the demo agent.
- Wallpaper pack downloaded (14 live 4K, 10 stills; sources in `assets/wallpapers/LICENSES.md`); no anime-style clips found on free libraries.
- Abandoned: the Electron scaffold built first was removed when the all-Rust decision was made.
- Done (Phase 1, second slice): `ClaudeAdapter` drives the `claude` CLI in stream-JSON mode (permissions over stdio control requests, interrupt, model and mode switches, usage, limit and sign-in signals), tested against a scripted stand-in; agent detection and a default-agent picker in the sidebar. 139 tests.
- Verified against a signed-in Claude account (ignored-by-default tests in `crates/bhippi-adapters/tests/claude_live.rs`, plus one chat through the app window): login recognised, streamed reply, usage numbers, resume in a new process, a file write denied then allowed, interrupt mid-turn.
- Not done yet in Phase 1: for Claude, a real usage-limit turn, "always allow" persisting, thinking streams and the task list are still untested against the real CLI; no other real CLI is installed; the Codex adapter; typing, clicking and IME in the composer were exercised by code paths and demo flags, not by hand; the cursor does not blink and the message list has no scrollbar.
- Not done at all: pushing to GitHub (needs your sign-in and go-ahead).
- Done (Phase 2): up to 4 chats on screen (side by side, or 2x2), each with its own live view; Ctrl+click, the + button or the split button opens a chat beside the others; Mission Control (every chat across projects, needs-you first, last activity line); a run limit (6 turns at once by default, the rest Queued in order); a second chat in the same git project gets its own worktree on branch `bhippi/<planet>` (kept when the chat is archived); live updates already loaded from history are skipped by sequence number. The smoke run opens 2 projects and 4 chats, messages all four at once, and checks the worktree. 169 tests.
- Not done yet in Phase 2: a settings control for the run limit (the core supports changing it; no UI yet); the demo agent does not report its working folder, so the smoke run checks that the worktree exists and is recorded, not that the agent ran inside it (the core's tests cover the folder being passed through).
- Done (Phase 3): the app opens to a desktop: live video wallpaper (default: misty lake) that pauses behind the projects window, menu bar with clock and live temperature, widgets (Now working on, Today, ARR entered by hand, Weather from Open-Meteo with device location and Delhi as fallback, Recent projects), a dock with one tile per project (busy dot, needs-you badge), the projects window over the desktop (close, hide, zoom, slide-in), "+ New project" creating `D:Projects<name>` with git init, and a wallpaper picker (14 live and 10 still presets with thumbnails, or your own video or image). Video is decoded on the GPU (about 0.5% CPU) but the player uses about 365 MB of memory.
- Fixed in Phase 3: the smoke run always exited with success (closing its window quit the app before the result was returned) and left its temp folder behind; it now exits non-zero on any failure and cleans up.
- Not done yet in Phase 3: arranging or hiding widgets; Windows apps in the dock; a frosted blur behind glass surfaces (translucent tint only); the wallpaper does not pause when the app is minimised or in the background, only behind the projects window; the weather widget says "Current location" rather than a place name.
- Done: `CodexAdapter` drives `codex app-server` (checked against codex-cli 0.172.0's own schema and a signed-out handshake): streaming, reasoning, command and file-change approvals, plan, token usage, interrupt, usage-limit and sign-in signals. Ask maps to `untrusted` (asks before every edit) because `on-request` lets Codex edit inside the workspace without asking. Codex is listed in the agent picker. 262 tests.
- Not done for Codex: no turn has run against a signed-in account (Codex is installed but not signed in); `crates/bhippi-adapters/tests/codex_live.rs` holds the live checks to run after sign-in. On Windows, Codex quietly runs `workspace-write` as read-only until its Windows sandbox is set up.
- Done: composer model picker (modelled on T3 Code): a model chip and a permission-mode chip in every chat's composer; a popover with a provider rail (two-letter marks), search across providers, each provider's real models (Claude 14 and Codex 11, asked from the CLIs without sending a prompt), the default marked, and reasoning effort per model. Providers that are not installed, signed out or out of date are dimmed with Install / Sign in / Update actions; npm-published CLIs update with one click. Once a chat has started, its provider is locked (models and effort can still change). Each chat saves its agent, model, effort and mode; model and mode switch a live session in place, effort restarts it with resume. 297 tests.
- Not done for the picker: clicking outside to close and mouse use were only reasoned through (screenshots drove it by keyboard and code); "Use model id…" only appears for providers without a model list; switching provider mid-chat needs handoff (Phase 6).
- Done (Phase 4): several accounts per agent (the CLI's own sign-in, separate sign-ins in their own config folders, API keys in Windows Credential Manager where the CLI accepts one); automatic switching when an account hits a usage, rate or quota limit, continuing the conversation on the next account with a summary of it, and coming back once the account resets; when every account is used up the chat waits (Queued) and resumes by itself at the earliest reset. Settings window (menu bar or dock): General (projects folder, chats at once), Agents (status, versions, Install / Update / Sign in), Accounts, Desktop (wallpaper, weather city, location), About. Provider logos (Claude, OpenAI for Codex, Gemini, Antigravity, Kimi, OpenCode). 318 tests.
- Verified for accounts: Codex's app-server ignores API-key variables, so Codex supports separate sign-ins only. Gemini, Kimi and Grok account variables come from their docs, untested. A real usage-limit switch has not happened yet (no account has hit a limit); it is covered by tests with a scripted agent.
- Power: the PC lost power once under full 32-thread builds plus GPU load. Builds are capped at 6 jobs (`.cargo/config.toml`), one helper compiles at a time, and the wallpaper pauses when Bhippi is not the active window and plays at 24 fps.
- Done (Phase 5, first slice): side panes for terminal (real PTY), files and diff (changed files, per-file diff, revert), and context; the project window restyled after the Claude desktop Code tab (docs/design-reference.md); model and effort as one button with the version always shown; mode menu Auto (recommended, the default for new chats), Manual, Accept edits, Plan, Bypass permissions.
- Done (OS layer): borderless full screen with no window buttons; Bhippi menu (About, Settings, Hide Ctrl+H, Quit Ctrl+Q); a ~1.8 s startup intro; dock with redrawn icons on one tile system, magnification, labels, running dots, badges and launch bounce; per-project icons; motion for windows and popovers.
- Not done yet in the OS layer: follows the primary monitor only; no real blur behind glass; window open uses a resize rather than a true scale; hover colours switch rather than fade.
- Done (Phase 5, panes): diff viewer (base → working tree, file list with counts, line numbers, add/remove bars, foldable unchanged runs, revert), file browser (filtered tree, change markers, open-file tabs, empty state), session overview (Environment, Context, Changes, Background tasks); two panes stack on the right with a drag handle, and the column width drags. 382 tests.
- Not done yet in the panes: drag handles and fold expansion not yet tried by hand (syntax colouring, side-by-side diff, diff search and sideways scrolling are done, see below).
- Done (Phase 5, browser): WebView2 tabs through `wry` on their own browser thread, as child windows of the app window placed over the Browser pane (and the dock's full browser window, same tabs); persistent profile in `<data>/browser-profile`; tabs, back/forward/reload/stop, address bar (URL or search), title and loading state; `file://`, internal pages and the MCP server's own port blocked; new windows open as tabs; downloads refused with a notice. GPUI's DirectComposition is turned off (`GPUI_DISABLE_DIRECT_COMPOSITION=1`) because its surface draws above child windows. Bhippi MCP server (`bhippi-mcp`, streamable HTTP on 127.0.0.1, per-run token, one path per chat) with `browser_navigate`, `browser_read_text`, `browser_snapshot`, `browser_click`, `browser_type`, `browser_screenshot`, `browser_tabs`, `browser_console`; injected into Claude (`--mcp-config`), Codex (thread `config.mcp_servers`) and ACP (HTTP, or a stdio bridge `bhippi --mcp-bridge`); Settings › General can turn it off. 402 tests.
- Not done yet in the browser: Google sign-in in WebView2 is untested (needs a real account). Per-site prompts, `browser_network`, the download prompt, dev-server detection and the rounded corner are done (see below).
- Done (Phase 6, first half: handoff and the Orchestrator, text only): **Handoff** from a chat's ⋯ menu ("Hand off…") or `/handoff` in the composer: a dialog to pick any installed agent (switching provider is fine) and model, keep the same folder and branch (default) or not, add a note, and edit the brief Bhippi drafts from the transcript (first goal, latest requests, last reply, decision sentences, plan tasks, changed files from git and the agent's reports); the new planet-named chat in the same project gets the brief as its first message, a `handoffs` row (from, to, brief, files, status sent → done/failed after its first turn) and link cards in both chats ("Handed off to Mars" / "Continued from Sun", click to open). MCP `handoff_create` for every chat. **Orchestrator**: double-tap Ctrl (two lone taps within 350 ms, no key between; Esc or double-tap again closes, work keeps running) opens a pill at the bottom centre with a chat panel above it; the lead agent (Claude with its default model unless changed; the composer's model button switches it) works in `<data>/orchestrator`, a hidden project; "New run" starts a fresh one. Its MCP path adds `project_list`, `project_create` (Projects folder + `git init`), `project_open`, `chat_spawn`, `chat_send`, `chat_status`, `chat_result` and the Orchestrator role as server instructions; at most N chats per run (default 6); spawned chats show in their project's sidebar marked "from Orchestrator". `VoiceInput` trait with a `NoVoice` stub behind the bubble's mic. Settings › Orchestrator: agent, model, chats per run, double-tap Ctrl. Store migration 4 (`handoffs`, `chats.origin`, hidden projects). The MCP server now starts even without the browser. Smoke: a handoff through the dialog between two demo chats, and `chat_spawn` → `chat_result` over HTTP on the Orchestrator's path; `BHIPPI_SMOKE_SHOW=orchestrator`, `handoff`, `handoff-card`, `settings-orchestrator`. Double-tap Ctrl checked with real key events. 431 tests.
- Done (Phase 6, second half): **Double-tap Ctrl everywhere**: Settings › Orchestrator › Where: "In Bhippi only" (default) or "Everywhere"; Everywhere installs a low-level keyboard hook (`WH_KEYBOARD_LL`) on its own thread that only looks at Ctrl down/up and whether some other key went down (never which one; nothing logged or stored; injected input ignored; a Ctrl held over 500 ms is not a tap), feeds the same double-tap rule, and on a double tap brings Bhippi forward with the Orchestrator open (closes it when Bhippi is in front with it open); while installed the in-app path stands down so nothing counts twice; the hook is removed when the setting is turned off or the app quits. **Orchestrator tools**: `project_continue(project)` (shows the project's most recent chat, returns its status and latest reply; a project without chats gets a new one), `app_state` (what is showing: desktop / projects window / Mission Control / settings page / browser, focused project and chat, chats and side panes on screen, whether Bhippi is in front; chats running or waiting; this run's chat count and spending), `app_navigate(target)` ("desktop", "mission control", "settings", "settings <page>", "project <name>", "chat <name>"; unknown names are refused with the choices). **Per-run cost budget**: Settings › Orchestrator › Budget per run (default $5, 0 = no limit), the sum of the `Usage` costs of the run's spawned chats; once reached, `chat_spawn` and `chat_send` are refused with a "Budget reached …" message, and the bubble shows "Budget reached" in its header and pill. **Handoff**: "Let <agent> write the brief" asks the source chat's agent (when idle) in a one-off turn in that chat for a brief with Goal / Done / Left to do / Key files / Decisions / How to verify, adds git's changed files and the note when the reply leaves them out, and keeps Bhippi's draft on failure or after 120 s (the turn is then interrupted); the dialog picks a project and then "New chat" or one of its chats, so work can go to an existing chat (refused while it is busy) or to a new chat in another project (its own folder); `handoff_create` takes `to_chat` and `project` too. When the receiving chat finishes its first turn, the source chat gets a report card ("Venus finished" + the first lines of its reply, or "stopped with an error"; click opens it). The brief shows in the receiving chat as a "Handoff brief" card with formatted markdown instead of a plain bubble. **Voice devices**: Settings › Voice › Microphone and Speaker list the cpal input and output devices ("System default" plus each; a saved device that is unplugged is shown as "not connected" and the default is used); the mic opens the chosen device; spoken replies play on the chosen speaker through cpal (Windows' `PlaySound` can only use the default output, so Bhippi plays the synthesised WAV itself, resampled to the device), the default still uses `PlaySound`. The MCP server now ends each answered connection with a FIN, so a child process that inherited the socket can no longer reset it before the client reads the answer (seen as `os error 10054` in the smoke run). Smoke: Sun's demo agent writes a brief, the handoff goes to the existing chat Mercury, Mercury shows the brief card and Sun the report card; over HTTP on the Orchestrator's path: `app_navigate` (project, settings voice, desktop, a bad target), `app_state` following each, `project_continue`, and a $0.20 budget stopping `chat_spawn` and `chat_send` after a $0.25 "usage" turn; Double-tap Ctrl Everywhere switched on leaves no hook installed in the smoke run. `BHIPPI_SMOKE_SHOW=budget-reached`, `handoff-existing`, `handoff-report`, `brief-card`, `settings-voice-devices`. 641 tests.
- Not done yet in Phase 6: the keyboard hook was installed and removed by a test, and its tap logic is unit-tested with made-up edges, but no real double tap in another app was pressed by hand (whether Windows lets Bhippi come forward every time is unverified; GPUI's activate uses the usual Alt-key trick); the agent-written brief runs as a visible turn in the source chat (not a hidden side session) and was only tried with the demo agent; no live Orchestrator run with Claude (only the demo agent; spawning by a real lead agent is untested); the budget counts only what agents report as cost (the demo agent's $0.25; agents that report no cost count as $0), and the lead's own spending is not part of it; the handoff dialog shows up to 8 projects and 8 chats per project.
- Done (Phase 6, voice): new crate `bhippi-voice`. Mic through `cpal` (Windows default input, shared mode, resampled to 16 kHz mono); energy VAD with an adaptive noise floor (learns steady noise like a fan); speech-to-text behind one trait with two engines: **Windows built-in** (default; SAPI's in-process desktop recogniser fed each VAD segment, offline, no download, no key) and **Deepgram** (pre-recorded REST, Nova-3, key in Windows Credential Manager, wake phrases sent as key terms). The Orchestrator pill's mic records, shows a live level waveform, sends after a pause (0.3–3 s, default 0.8 s) or when the mic is pressed again; "Listen when the Orchestrator opens"; "Speak replies" reads finished replies aloud with Windows speech synthesis (markdown and code stripped, long replies shortened; talking or pressing the mic stops it). **Wake word**: always-on listener that transcribes only VAD segments, with the wake phrases as a small constrained grammar next to dictation, then a phonetic fuzzy match with a sensitivity setting; "Chamunda" opens the Orchestrator and listens, "Chamunda end" stops and closes; other audio is dropped. **Dictation**: "start typing" / "stop typing" (and "new line", "new paragraph") or Ctrl+Shift+Space (a system hotkey, not a keyboard hook) types into the focused app with SendInput. A mic indicator in the menu bar whenever the mic is open (red; blue "Typing" during dictation). Settings › Voice with everything off by default. The smoke run never starts voice and checks the mic stayed closed and the defaults are off; `BHIPPI_SMOKE_SHOW=settings-voice`, `settings-voice-wake`, `voice-listening` (made-up level stream). 481 tests.
- Not done yet in voice: local Whisper (whisper-rs needs CMake and libclang on PATH; both exist only inside VS Build Tools here, so it was skipped and no model download is offered); `Windows.Media.SpeechRecognition` is not used because it records from the mic itself (no VAD segments) and its free dictation needs the "Online speech recognition" privacy switch, so the built-in engine is SAPI, whose free dictation is poor (synthesised "Open the browser and check the weather" came back as "Although and a browser and take the beta"; wake phrases and "start typing" were recognised correctly), so Deepgram is the practical engine for talking to the Orchestrator; no live partial words (segments are transcribed after the pause); no Deepgram streaming, and Deepgram is untested against the real service (no key used); playing replies on a chosen speaker and opening a chosen mic were not tried with real devices (the device list was read on this PC: one headset mic, three outputs; screenshots use a made-up list); the wake word and dictation were checked end to end with Windows-synthesised speech through VAD, recogniser and matcher (no human voice), and the real mic only by a one-second capture (frames arrive at 16 kHz); the listening bubble, waveform and menu indicator were seen only with the made-up level stream; typing into other apps and the Ctrl+Shift+Space hotkey were not exercised by hand; speaking replies was not listened to; the composer's own mic icon inside the bubble still does nothing (the pill's mic is the one).
- Done (Phase 6a, apps and computer use): new crate `bhippi-computer`. **Apps in the dock**: Settings › Desktop › Apps adds any Windows program from the Start menu (all-users and current-user `.lnk` files resolved with `IShellLink`; uninstallers, help, read-mes, web links and duplicates dropped) or by browsing to an `.exe`/`.lnk`; real icons from the shell (`IShellItemImageFactory`, 96 px); apps sit in the dock after a divider and before the projects, and in a launcher grid (new Apps icon in the dock; Esc closes it); click opens the app (`ShellExecuteEx`) or brings its window forward; open windows are looked up every 1.5 s by exe (running dot); right-click: Open/Show, Quit (`WM_CLOSE`, the app may ask to save), Remove from dock; the list is saved (`dock.apps`). **Computer use** (Settings › Computer use, off by default): the Orchestrator's MCP path gains `computer_screenshot` (primary monitor, GDI, scaled to 1280 px PNG), `computer_click`, `computer_move`, `computer_scroll`, `computer_type`, `computer_key` (`SendInput`; coordinates are screenshot pixels); project chats never get them. Guard rails: a red frame and banner in a topmost click-through window left out of screen captures, plus an in-app strip with Stop; Esc ×3 within 1.5 s, "Chamunda end" or Stop ends control and revokes it for that run; an allow-list of exe names checked against the window under the pointer (mouse) or in front (keys) before every action; elevated or unreadable processes refused; typing refused in UI Automation password fields and for card numbers; tool descriptions say screen content is untrusted and that purchases, messages, deleting and system settings must be asked first. **Voice**: the Orchestrator composer's mic now starts and stops the same capture as the pill's. Smoke: computer tools absent and refused while off; `BHIPPI_SMOKE_SHOW=settings-apps`, `apps-launcher`, `apps-menu` (made-up lists, nothing launched), `settings-computer`, `computer-banner` (no capture, no input). 498 tests.
- Not done yet in Phase 6a: "opens inside Bhippi" framing of app windows (apps open as normal windows); Store apps added by shortcut launch but get no running dot (no exe to match); the computer tools have not driven a real task with a live agent, and no real click or keystroke was sent during development (only a probe that took one screenshot and checked that clicks and typing were refused for apps not on the list); the overlay's look was not seen in a screenshot (it is excluded from captures by design); primary monitor only; a second Bhippi window or multi-monitor coordinates are not handled; Esc ×3 is watched only while an agent is in control (control lapses after 45 s without an action). Local Whisper was tried once as a `local-whisper` feature: whisper.cpp built with VS Build Tools' CMake (about 70 s at 6 jobs), but the bundled bindings are generated for Linux and fail on Windows, and regenerating them needs libclang, which is not installed; dropped, no model download offered.
- Next: a live computer-use task with a signed-in agent on an allow-listed app, app window framing, and a human-voice pass over voice.
- Done (Phase 7, updates and releases): new crate `bhippi-updater`: GitHub REST with the user's token (`/repos/{o}/{r}` token test, `/releases/latest` for Stable, `/releases` for Beta), semver comparison, asset download via the API URL with the redirect fetched without the token (the token is only ever sent to api.github.com), SHA-256 from the `.sha256` asset plus an ed25519 signature (`.sig`) checked against a public key built into the app; apply renames `bhippi.exe` → `bhippi.old.exe`, copies the new one in, writes `bhippi.update.json`, and restarts through a guard (the old exe with `--update-guard`) that rolls back if the new version exits or does not confirm within 90 s; the next start deletes `bhippi.old.exe` and fixes the Add/Remove Programs version. Development builds in `target\` are never replaced. Settings › Updates: token Add/Replace/Remove/Test in Credential Manager ("Token works: can read …"), Stable/Beta, auto-download, current version, last check and Check now, download progress, release notes, "Update and restart" (refused while a chat is running), "What's new" after an update; a blue menu bar badge and a dot in the Settings list when an update is ready. Checks on start and every 6 h; `BHIPPI_OFFLINE` makes no requests (the smoke run checks the request counter stays 0). New crate `bhippi-installer`: a per-user setup exe (Rust stub + appended zip, no admin, no WiX) installing to `%LOCALAPPDATA%\Programs\Bhippi OS` with the default live and three still wallpapers, a Start menu shortcut, optional start at sign-in, and an HKCU uninstall entry; `uninstall.exe` runs from a temp copy, keeps chats unless asked. `cargo xtask dist [--sign]` builds `target/dist/` (setup, portable zip, `bhippi-x64.exe`, `.sha256`/`.sig` each, `SHA256SUMS`); `cargo xtask keygen`, `cargo xtask sign`. `.github/workflows/release.yml` on `v*` tags: test, fetch wallpapers from a `media` release, dist with the `BHIPPI_SIGNING_KEY` secret, `gh release create` (pre-release when the tag has `-`). The setup exe was built once and installed, launched (live wallpaper from the install folder) and silently uninstalled in a temp folder with a test registry name, leaving nothing behind. 536 tests.
- Not done yet in Phase 7: no real release exists yet, so no check, download or swap has run against GitHub (all from fixtures and temp folders; the guard's process launching was not run with real exes); the acceptance test (install v0.9.0, publish v0.9.1, update) is still open; `cargo xtask release` (bump, tag, upload) is not built; installing silently on quit; the other wallpapers downloading on demand (only the four bundled ones show after install); the token field shows the pasted token until Enter; the exe has no icon resource or Authenticode signature; the release workflow has never run; most other settings pages in section 5 are not built.
- Done (Phase 7, settings pages): a search box above the settings list (filters sections by name and keywords, and the rows of the page shown); **General**: theme System/Light/Dark (the project window, chats and panes; the desktop glass stays dark), chat text size, send with Enter or Ctrl+Enter (Ctrl+Enter always sends), launch at sign-in (HKCU Run value), Projects folder; **Chats**: default workspace (Automatic = old behaviour, Shared folder, Own worktree), chats running at once (`Core::set_max_running`, moved from General), auto-archive after 7/14/30/90 days (skips pinned, running, queued and waiting chats; at start, every 6 h, and "Archive now"); **Permissions**: default mode (moved from General) and Bypass permissions as an opt-in: off by default, choosing Bypass in the composer or as the default asks once ("Turn on Bypass permissions?"); **Terminal**: shell detected among PowerShell 7, Windows PowerShell, cmd and Git Bash (PATH, Program Files, `git.exe` location), text size (open tabs too), scrollback; **Browser**: homepage for tabs you open (agents' tabs stay blank), browser tools for agents (moved from General), clear browsing data (WebView2 `ClearBrowsingDataAll`, after a confirmation); **Git**: worktree location (folder picker, reset) and branch prefix (default `bhippi/`, cleaned of characters git refuses); **MCP servers**: add/remove extra servers by name plus a command line or an http(s) URL, given to every session next to Bhippi's own (Claude `--mcp-config` stdio/http, Codex `config.mcp_servers` command/url, ACP stdio/http); **Notifications**: Windows toasts (WinRT `ToastNotificationManager`, app id registered under HKCU on first toast) for chat finished, approval needed and update ready, only when Bhippi is in the background, the projects window is closed or the chat is not on screen; a test button; **Keyboard**: every shortcut by scope (read only); **About**: licenses, open logs folder (`<data>/logs/bhippi.log`, new), export a diagnostics zip to Downloads (version, settings, agents, counts, logs; token-, key-, password- and bearer-looking values redacted; no database, chats or browser profile).
- Done (Phase 8, first items): **command palette** (Ctrl+K anywhere, desktop or project window): fuzzy search over every project's chats, projects, actions (new chat, new project, Mission Control, Orchestrator, switch theme, toggle sidebar, toggle each pane, open browser, show desktop) and each settings page; arrow keys, Enter, Esc, mouse; matched letters highlighted; weak scattered matches dropped. **Empty and error states**: sidebar with no projects (card with Add a folder / New project); a chat whose agent is not installed, signed out or broken shows a notice above the composer with Install / Sign in; a page that cannot load shows Bhippi's own error page (offline, unknown host, refused, timed out, certificate) with Try again, keeping the failed address; a terminal shell that cannot start says which and how to fix it. New smoke show modes: `settings-chats`, `settings-permissions`, `settings-bypass`, `settings-terminal`, `settings-browser`, `settings-git`, `settings-mcp`, `settings-notifications`, `settings-keyboard`, `settings-about`, `settings-search`, `palette`, `palette-query`, `palette-desktop`, `bypass-confirm`, `chat-signed-out`, `chat-not-installed`, `pane-terminal-missing`, `pane-browser-offline`, `sidebar-empty`. 572 tests.
- Not done yet in Phases 7 and 8: no toast has been shown on this PC (the smoke run never sends one, and the test button was not pressed), so toast display, the HKCU app-id registration and clicking a toast (does nothing yet) are unverified; launch at sign-in, clear browsing data, export diagnostics and the folder pickers were not clicked (code paths only); extra MCP servers have not been used by a live agent (mapping covered by tests); `chat-signed-out` shows no notice here because Codex's sign-in state is unknown after detection (the notice itself is unit-tested); the palette was driven by the smoke run, not by hand; light theme was not screenshotted; settings still missing from section 5: language, default project folder per chat, Models & Keys page, per-project allow rules, terminal cursor, GitHub sign-in, rebinding shortcuts; the settings window keeps its dark glass look in light theme.
- Done (Phase 8, performance pass): `bhippi --perf` benchmark (throwaway data folder, ~25 s): a chat with 10,000 stored messages, 8 demo-agent chats streaming 4,000 words each at once (4 on screen, 2x2), live wallpaper kept playing; prints vsync-to-vsync intervals and per-frame draw time (render to end of paint) for idle, scroll and stream phases. Demo agent: `stream N [every M ms]`. Measured on this PC (144 Hz, 6.94 ms vsync), "over" = frames over 16.7 ms:
  - Before (debug): streaming froze the UI: 2 frames drawn in 100 s of streaming (every delta re-ran Today's store query, which read every event since midnight); idle draw p50 4.8 ms, scroll max 20.3 ms.
  - After (debug): stream draw p50 3.5 / p95 5.9 / max 7.4 ms, 0 draws over budget, 1 interval of 17.5 ms in 1,164; scroll draw p95 4.7 ms; idle p95 3.0 ms; the 10k chat loads in 161 ms.
  - After (release): stream draw p50 2.2 / p95 4.4 / max 6.4 ms, interval max 14.4 ms, 0 over 16.7 ms in any phase; scroll draw max 4.6 ms; 10k chat loads in 139 ms. Acceptance ("no dropped frames while streaming in 4 panes") met in release.
  - Fixes: core updates applied in batches with each chat's text deltas joined; the workspace redraws only for status/activity changes, not streamed text; chat panes and the workspace are cached views (one pane streaming leaves the others and the wallpaper alone); Today's counts refresh once, 0.5 s after a burst, through a new `events(type, ts)` index (store migration 5) with the type filter in SQL; markdown is parsed once per message and only the unfinished tail re-parsed while streaming (`StreamingMarkdown`, checked equal to a full parse at every step); live replies are list rows per markdown block, so a long reply only lays out the blocks on screen; `Store::append_events` for batches.
- Done (Phase 8, polish): command palette sizes to its content; sidebar hover backgrounds fade (90 ms in, 180 ms out); the composer caret blinks (solid while typing); transcript scrollbar (row-based, drag and click-to-jump); the window opens on the monitor under the pointer and refits itself when moved to another monitor; syntax colours in the diff and file viewers (Rust, TS/JS, Python, JSON, TOML, Markdown; small built-in highlighter, no new dependency).
- Done (Phase 8, accessibility): Tab / Shift+Tab move focus (the terminal keeps Tab), Enter/Space click the focused control, focus rings shown only after keyboard use (settings nav, buttons and toggles; sidebar rows and project headers; composer input, model and mode chips, send, mic, close pane; Tab moves through palette rows); the focused composer has a visible 3:1 edge; muted and faint text raised to at least 4.5:1 on every surface in both themes (test `text_meets_aa_on_every_surface`), syntax colours likewise. `docs/USER-GUIDE.md`. Smoke show modes `focus-settings`, `focus-composer`, `focus-sidebar`, `pane-code`. 589 tests.
- Not done yet in Phase 8: the monitor follow was only run on one monitor (moving between two is untested) and computer-use screenshots still use the primary monitor; hover fades cover the sidebar only (other hovers still switch); no screen-reader support (GPUI has no accessibility tree on Windows); tab order follows paint order, not hand-tuned; dock, desktop widgets and side panes are not Tab stops; focus rings are a 1 px border (GPUI shadows cannot draw an outline); messages loaded from history are still one row each (only live replies are split per block); the benchmark runs at the smoke run's 1360x860 window, not full screen on a 4K monitor; there is no README (the guide is `docs/USER-GUIDE.md`).
- Done (browser, panes and worktrees): **Per-site allow prompts**: the first time a chat's browser tool call opens or acts on a site (registrable domain from a built-in suffix list: `docs.example.com` → `example.com`, `bbc.co.uk`, `me.github.io`; `localhost` and IPs are their own site, data:/blank pages are on none), the call waits up to 2 min while the Browser pane shows "Mercury wants to use example.com — Allow once / Always allow / Deny" (the pane opens itself if it was closed); calls for the same chat and site share one prompt; Allow once lasts for that chat until the app quits; Always allow is saved (`browser.allowed_sites`) and listed in Settings › Browser › Allowed sites with Remove; Deny and the timeout come back to the agent as errors; the user's own navigation never asks. **`browser_network`**: each tab records its last 300 requests from DevTools `Network.*` events (method, URL, status, type, size, failures, redirects); `request_id` returns a response body (`Network.getResponseBody`, cut to 20 000 characters, binary bodies not shown), marked untrusted. **Downloads ask**: WebView2's DownloadStarting is held with a deferral and its own flyout hidden; the pane shows "Save file.zip (12 MB) from host?" Save / Cancel, then progress with Cancel, then "Saved" with Show in folder (Explorer with the file selected); files go to Settings › Browser › Downloads folder (default the user's Downloads) under a safe, free name; no tool can accept one. **Dev-server chip**: terminal output is scanned (colour codes stripped, so Vite's coloured port works) for `localhost`/`127.0.0.1`/`0.0.0.0`/`[::1]` URLs; the Terminal pane header shows "Open localhost:5173 in browser" for the active tab, which opens it in a new tab of the Browser pane. **Rounded corners**: the tab's native window is clipped with a window region (`SetWindowRgn` of rectangles plus an ellipse) to the project window's rounded bottom-right corner when the Browser pane is the bottom side pane, and to both bottom corners in the dock's browser window. **Diff**: Unified / Split toggle in the header (side by side pairs each run of removed lines with the added lines after it); search (Ctrl+F in the pane or the header's search button; every hit highlighted, the current one in blue, Enter/F3 next, Shift+F3 or ↑ previous, Esc closes; jumping opens the file and its fold and scrolls to the hit, sideways too); long lines scroll sideways (Shift+wheel) in the diff and the file viewer instead of being cut or wrapped. **Worktrees**: a chat's ⋯ menu has "Remove worktree…" for idle (or finished/errored) chats with a worktree, and each project lists "Archived with worktrees (N)" whose ⋯ menu has only that; the dialog says the branch is kept unless "Also delete branch" is ticked, checks the worktree first and, when it has uncommitted changes, keeps Remove disabled until "Discard them" is ticked. Smoke show modes `site-prompt`, `download-bar`, `pane-diff-split`, `pane-diff-search`, `pane-dev-server`, `remove-worktree` (screenshots `.smoke/a-*.png`). 611 tests.
- Not done yet in this slice: no real agent has answered a site prompt or called `browser_network` through a live CLI (MCP tool tests use a fake browser; the gate's waiting is unit-tested with threads); no real file was downloaded (the bars in screenshots are made-up states; Save, progress and Show in folder have not run against WebView2); the registrable-domain list is a short built-in one, not the full public suffix list, so rare suffixes may group too much or too little; the region corner is stepped (regions are not anti-aliased); the dev-server chip only looks at the active terminal tab; the search's sideways jump estimates character width (7.2 px); removing a worktree was checked by the core's tests and the dialog's screenshot, not clicked by hand; Ctrl+F needs focus inside the Diff pane (a click in it), it does not reach the pane from the composer. One smoke run (of nine) reported "browser MCP: connection forcibly closed" while another window held the foreground; three further plain smoke runs passed.
- **Removed on 2026-11-25 at the user's request: the OS layer.** Everything above about the desktop (live/still wallpapers and the picker, the menu bar and Bhippi menu, the intro, borderless full screen and monitor following, the dock with project icons, bounce and magnification, the widgets Now working on, Today, ARR, Weather and Recent projects, the dock's browser window, Windows apps in the dock and the launcher, Settings › Desktop) is gone, with the `bhippi-media` crate, the weather and location half of `bhippi-services`, the Start-menu and app-icon half of `bhippi-computer`, the dock artwork, and the installer's and release workflow's wallpaper bundling. Bhippi opens straight into the project window as a normal Windows window: Bhippi draws the Claude-style title bar while Windows handles move, snap, resize, minimise, maximise and close (verified with real hit tests); size, place and maximised state are remembered between runs; closing it quits. Settings open as a sheet inside the window (title bar ≡, the sidebar's Bhippi OS menu, Ctrl+, or the palette; Esc closes); the mic/typing indicator and the "update ready" badge sit on the right of the title bar; the sidebar's Add project offers Open folder… and New project… (a dialog that makes the folder in the Projects folder, now under General). `app_navigate` "desktop" became "home".
- **The Orchestrator in its own window (2026-11-25):** the bubble (pill, Whisperflow-style listening waveform, chat panel) is a borderless, always-on-top, taskbar-less window cut to its shapes with a window region (the app renders without DirectComposition, so it cannot be see-through). Double-tap Ctrl Everywhere is now the default, so it opens while Bhippi is minimised or behind other apps without bringing the app window forward. Drag the pill or the panel's header anywhere; the place is saved and the bubble comes back there (pulled back on screen if its monitor is gone). The panel's maximise button shows the run full size in the app window (restoring it if minimised), with a Bubble button back. The smoke run checks that the bubble opens in its own window at a saved place and closes again.
- Not done yet after the removal: no real double tap in another app or with Bhippi minimised was pressed by hand (the hook ignores injected keys, so it cannot be scripted); dragging the bubble was not done with a real mouse (the drag areas are Windows caption areas, so Windows moves it); the bubble's region has hard (not anti-aliased) edges and no shadow; when the hook opens the bubble from another app, Windows may refuse it the keyboard until it is clicked.
- **Speech engines, Claude's own voice, local Whisper (2026-11-25):** Settings › Voice's engine is **Automatic** by default (Deepgram if a key is saved, else local Whisper if its model is installed, else Windows' built-in recogniser); the page says which engine Automatic uses right now and why, and any engine can still be forced. A saved "windows" from older versions (which always wrote the default) reads as Automatic; a choice saved now is kept (`voice.engine_v2`). Local Whisper is back: LLVM was installed with winget, `.cargo/config.toml` `[env]` sets `LIBCLANG_PATH` and `CMAKE` (VS Build Tools' copy) for this PC, and `whisper-rs` 0.16 builds behind the `local-whisper` feature (on by default for the app; about 45 s at 6 jobs; `--no-default-features` builds without it). It runs on the CPU (4 threads at most), greedy decoding, English, one VAD segment at a time (short segments padded to 1.1 s; "[BLANK_AUDIO]"-style markers dropped; the wake and command phrases go in as the initial prompt). The model (ggml-base.en, about 148 MB, from huggingface.co/ggerganov/whisper.cpp) downloads only when the user clicks **Download voice model**: it streams to `<data>/models/ggml-base.en.bin.part` while hashing, shows progress and Cancel, and is moved into place only if its SHA-256 matches (`a03779c8…d002`, from the file's LFS details); Remove deletes it. Tests cover engine choice (Automatic's order, forced engines kept, availability from the key and the model file, the old-default migration, the voice thread rebuilding its engine only when what it is made from changes) and the download state machine (progress, a checksum mismatch leaves nothing behind and keeps an installed model, cancel, a huge file refused, late events ignored), all without network. In a terminal-mode Claude chat, Claude Code's own `/voice` works: the PTY child opens the mic itself, and its hold mode watches for key repeats (not key-up), which Bhippi's terminal passes through; `/voice tap` needs neither, and a dismissible hint over a terminal running Claude says so (docs/USER-GUIDE.md too). Claude Code's dictation has no API for other programs, so Bhippi does not use it.
- **Panel consistency (2026-11-25):** shared tokens in `bhippi_ui::theme` (`RADIUS` 8, `RADIUS_SM` 6, `RADIUS_LG` 10, `PANE_HEADER_H` 44, `TOOLBAR_H` 36, `TAB_H` 26, `BUTTON_H` 28, `TEXT_UI` 13, `TEXT_META` 12, `TEXT_HEADING` 14), one dialog look (`bhippi_ui::dialog`: popover card, 1 px border, 8 px corners, icon and 16 px title, muted body, 28 px buttons; used by New project, Hand off, Remove worktree and Bypass), one empty state (`bhippi_ui::empty`), and the Session, Terminal, Diff, Browser and Files panes, Mission Control, the palette, the model and mode menus, approval cards and both error toasts moved onto them (about 35 literal colours, 50 odd radii and 110 ad-hoc text sizes gone; colours that ignored the Light theme now follow it). The workspace error toast moved to the top like the shell's, so it no longer covers the composer; long paths and browser tab titles end in "…". Sidebar: chat rows have no fill at rest (only the selected row has one; hover fades in and out), chats open in other panes get brighter text instead of a fill, unselected names are a brighter secondary, rows are 32 px, and a hover left behind when a row became selected no longer sticks. Windows 11's own 1 px window border is turned off (DWM `DWMWA_BORDER_COLOR` = none), so the sidebar runs flush to the edge. `BHIPPI_SMOKE_SIZE=1280x688` runs the smoke at the logical size a 1920×1080 display at 150% leaves (GPUI on Windows takes its scale from the monitor's DPI and has no override, so higher scales were emulated by window size, not by changing the system setting).
- **Subagents and background tasks (2026-11-25):** new events `TaskStarted`, `TaskEvent` (a subagent's own events, timestamped) and `TaskEnded`, stored like the others, and `SessionCommand::StopTask` (`Core::stop_task`). The Claude adapter maps an `Agent` (or older `Task`) tool call to a subagent (its tool result ends it), routes messages carrying its `parent_tool_use_id` into its own steps (nested subagents too), maps `Bash` with `run_in_background` to a command task, and reads the CLI's `task_started` (its own task id, so `stop_task` can stop it) and `task_notification` (how a background task ended) system messages (shapes read from the 2.1.331 binary; tested with a doc-derived fixture). Codex (subagent threads arrive as other-thread items and are still dropped) and ACP (no such notion in the protocol) map nothing yet. The transcript shows "N subagents working/finished" (hover: blue text on a subtle blue pill) with a row per subagent on a rail of status dots (amber, green, red), files changed, +/− lines (edit counts now also come from Edit/Write JSON input) and time; a click opens its steps in the Session pane. The Session pane follows Claude's layout (Environment, Context with a meter, Connectors, Changes, Background tasks with live elapsed times, stop squares and "N finished · M failed") and has a Background tasks list (running cards with steps grouped by state, newest first, 10 then Show more/less, each step opening to `$ command` and its output, a live one showing its last 10 lines; Finished folded, failed in red; trash clears finished), a subagent view (status, model, type, files, time, then its messages and grouped tool calls in a read-only chat view) and a terminal output view, each with a back arrow. Smoke modes `subagents`, `subagents-tasks` and `subagent-detail` feed made-up events.
- Not done yet in this round: no real Whisper transcription was run (the model was not downloaded; only loading a broken file was tested) and the download was not run against huggingface.co; Claude's `/voice` in Bhippi's terminal was not tried (it needs a claude.ai sign-in and a mic); the subagent mapping was not checked against a live Claude Code run (fixture only) and the stop square's `stop_task` is untested; the Background tasks pane's expand button and Create PR are left out; the transcript's rail has no pulse; step durations exist only for steps seen with timestamps. Screenshots of the subagent views, the sidebar and the 150% runs were taken once; then the user asked for no more app launches, so later layout tweaks (the hover pill's width, the path ellipsis in the Session pane, the terminal hint on one line) were compiled but not looked at, and the final `--smoke` runs were left to the user. The screenshot loop's "smoke-not-ok" was its own bug (it looked for an `"ok":true` field the report does not have, and read exit codes before caching the process handle); read correctly, runs exited 0 with no failures, except `BHIPPI_SMOKE_SIZE` runs, which failed the smoke's window-size check until that check learned the override, and two later runs (`subagents`, `bypass-confirm`) that printed no SMOKE line before launches were stopped (not investigated further).
- **Sub-chats, smarter orchestration, the graph theme and project avatars (2026-11-26):** **Sub-chats**: every chat's MCP path (not only the Orchestrator's) has `subchat_spawn` (brief, agent, model, effort, mode, workspace `shared` = the parent's folder and branch, or `worktree` = its own), `subchat_send`, `subchat_status`, `subchat_result`, `subchat_list` and `subchat_wait(ids, timeout_s, mode all|any)`, which sleeps on a condition variable bumped by every status change (no polling; at most 600 s, default 180 s). Children are planet-named chats in the same project with `parent_chat_id` and origin `subchat` (started by an agent) or `subchat-user` (by the user); a chat can only drive chats below it (the Orchestrator can wait on its `chat_spawn` chats too; it starts project chats with `chat_spawn`, not sub-chats). Limits in Settings › Chats › Sub-chats: "Let chats start sub-chats" (default on; off hides `subchat_spawn` and the guidance), sub-chats open per chat (default 4) and nesting depth (default 2; a sub-chat's own sub-chat is depth 2); the Orchestrator's budget now applies per tree (every chat below the top chat, the Orchestrator's run included). A sub-chat's first message frames the brief (who asked, its folder or branch, end with Done / Files / Checks / Left). When a sub-chat ends a turn the core writes a `sub-chat-report` event in the parent (a "Sub-chat Venus finished" card with the first lines of its reply and a green check; a click opens it). For an agent's sub-chat the result is also marked pending; when the parent is idle (or as soon as its current turn ends) every pending result goes to the parent's agent in one "[Bhippi] Results from your sub-chats" message, unless the agent already read it with `subchat_result` or `subchat_wait` (then it is "collected"). User-started sub-chats leave only the card; a parent that stopped with an error is not restarted by a result. By hand: a chat's ⋯ › New sub-chat… (a dialog with the brief and the workspace choice, which says up front when a limit is hit) or `/subchat <brief>` in the composer. Store migration 6 (`chats.result_state`, an index on `chats.parent_chat_id`, `projects.avatar`).
  **Orchestration guidance**: one text (`bhippi_core::subchats::guide`, with the user's limits filled in) is every chat's MCP `instructions`, and the Orchestrator's preamble was rewritten in the same spirit: plan first; split only truly independent parts; pick agent, model and effort per part (cheaper for mechanical work); self-contained briefs with a definition of done; worktrees when several edit at once; `subchat_wait` instead of polling; check results and retry or hand off; finish with a synthesized summary. The tool descriptions repeat the key points.
  **Graph theme**: theme tokens `accent_green` (dark #3BE47A, about 10:1 on the sidebar; light #087F3D, at least 4.5:1 on every light surface; both tested) and `graph_line` for resting lines. The green is used sparingly: done dots, the lines of a tree while any chat in it works, the selected row's edge tick and the rail's selected project, the send button's hover ring, the context meter and download progress bars, sub-chat cards and the sub-chat dialog's radio buttons. Sidebar chats are ordered by `workspace::tree` (parents, then their sub-chats oldest first; folding hides whole subtrees) and drawn by `bhippi_ui::graph` (pure geometry: lanes by depth, rails passing through rows that have later siblings, a quarter-curve branch into each child's dot, a parent's rail down to its children; each row strokes its own part with GPUI paths). A new sub-chat's branch draws itself in (250 ms, ease-out; the dot fades in at the end); a parent folds its sub-chats by height (200 ms, reversible) with a chevron and the hidden count.
  **Status dots** (`bhippi_ui::status`) look the same in the sidebar, Mission Control, pane headers and the Orchestrator's pill: working = a neutral dot breathing (raised-cosine opacity 0.3–1, 1.2 s), waiting amber, done green (a turn finished while the user looked elsewhere; cleared when the chat is opened; not kept across restarts), failed red, idle a hollow ring in the graph or nothing. The breathing does not ask for frames at the display rate: the views that drew a working dot are woken by a shared ticker about 30 times a second, which stops once no working dot was drawn. GPUI redraws a woken view's ancestors too, so the workspace re-renders at that rate while a chat works (cached chat panes are skipped). Windows' "Animation effects" off (read at start and every 30 s) keeps dots solid and shows branches and folds at once.
  **Avatars**: 50 original SVG tiles in `crates/bhippi-ui/assets/avatars/` (planets, critters, bauhaus shapes, gems, glyph badges; generated by `make_avatars.py` in that folder), served as `avatars/NN.svg` through the asset source and drawn with `img` (full colour). A test renders each with resvg at 20 and 48 px and checks it is filled and not flat; a contact sheet was checked by eye. A new project's default is FNV-1a of its folder path. A project's ⋯ or right-click › Change avatar… opens a picker with the 50 tiles, Upload image… (PNG, JPEG or WebP, cropped to a centred square, at most 256 px, saved as `<data>/avatars/<project>-<time>.png`; the previous own picture is deleted) and Remove (back to the default); a picture that went missing falls back to the default. Avatars show by each project header, in the project rail, on Mission Control cards (which also say "under <parent>" for sub-chats), on the palette's project rows and in the Orchestrator panel's header (the projects its run works in, each with its strongest dot).
  **Project rail**: a 44 px strip at the sidebar's left (Settings › Chats › Sidebar, default on) with one avatar per project, a status badge and a green tick for the focused project; a click scrolls to the project and unfolds it and its sub-chats and, with "Focus one project" (default on), folds the others. Smoke show modes `subchat-tree`, `subchat-folded`, `subchat-dialog`, `status-dots`, `status-dots-overview`, `project-rail`, `avatar-picker`, `settings-subchats` (added, not run). 640 tests pass (18 ignored).
- Not done yet in this round: nothing was launched (no `--smoke`, screenshots or `--perf`; the user asked for no windows), so the sidebar graph, the fold and draw-in motion, the breathing dots, the rail, the picker, the dialog and the new cards compile and their geometry, rules and colours are unit-tested, but none has been seen; the avatars were only looked at as a resvg contact sheet. No live agent has used the sub-chat tools (the core and MCP tests use scripted agents), so how well a real Claude or Codex follows the guidance is untested. The "done" (unseen) state is kept in memory only. `subchat_wait` holds the MCP request open; a CLI with a short tool timeout may cut it off (Claude Code's is long; others unknown). GPUI 0.2's file dialog cannot filter by type, so a wrong file is refused after it is picked. Sub-chats live in their parent's project only.
