<p align="center">
  <img src="crates/bhippi-ui/assets/brand/src/bhippi-logo.svg" width="128" alt="Bhippi OS logo">
</p>

<h1 align="center">Bhippi OS</h1>

<p align="center">
  <b>One desktop app for all your AI coding agents.</b><br>
  Run Claude Code, Codex, Gemini, Antigravity, OpenCode, Kimi and Grok side by side,<br>
  each in its own chat and its own git worktree, with a lead agent that runs the team.
</p>

<p align="center">
  <img alt="Windows 10/11" src="https://img.shields.io/badge/Windows-10%20%7C%2011-3BE47A?style=flat-square">
  <img alt="100% Rust" src="https://img.shields.io/badge/100%25-Rust-3BE47A?style=flat-square">
  <img alt="GPUI" src="https://img.shields.io/badge/UI-GPUI-3BE47A?style=flat-square">
  <img alt="No Electron" src="https://img.shields.io/badge/Electron-none-3BE47A?style=flat-square">
</p>

<p align="center">
  <img src="docs/screenshots/multi-chat.png" alt="Two chats from two projects working side by side, Background tasks on the right and the Orchestrator bar answering at the top" width="100%">
</p>

<p align="center"><sub>Pictures in this README are from the installed version 0.1.36, taken while working on real projects.</sub></p>

---

## Contents

- [What it is](#what-it-is)
- [Highlights](#highlights)
- [Install](#install)
- [A tour](#a-tour)
  - [First launch](#first-launch)
  - [Chats and agents](#chats-and-agents)
  - [Projects, worktrees and sub-chats](#projects-worktrees-and-sub-chats)
  - [Many chats, many projects](#many-chats-many-projects)
  - [Mission Control](#mission-control)
  - [The Orchestrator](#the-orchestrator)
  - [Side panes](#side-panes)
  - [Mobile: a phone beside your chat](#mobile-a-phone-beside-your-chat)
  - [Game engine and creation tools](#game-engine-and-creation-tools)
  - [Voice](#voice)
  - [Phone mode](#phone-mode)
  - [Computer use and other apps](#computer-use-and-other-apps)
  - [Memory](#memory)
  - [Usage](#usage)
  - [Pets](#pets)
- [Settings, page by page](#settings-page-by-page)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [Safety and privacy](#safety-and-privacy)
- [How it is built](#how-it-is-built)
- [Building from source](#building-from-source)
- [Status and limits](#status-and-limits)

---

## What it is

Bhippi OS is a Windows desktop app, written entirely in Rust, that runs the coding-agent command-line tools you already have. It does not ship an AI of its own and needs no account of its own: it finds the CLIs installed on your PC, uses your own sign-in for each, and gives them one shared workspace.

You get many chats at once, across many projects. Each chat can use a different agent and model. A second chat in the same repository gets its own git worktree, so two agents never edit the same files. Above them sits the **Orchestrator**, a lead agent that plans work, starts chats, hands them briefs and collects the results.

Around the chats are the tools you need while they work: a diff viewer, a code editor, real terminals, a browser the agents can drive, and a phone (a real Android emulator, or a layout preview of any iPhone, iPad or Android model) that both you and the agents can use.

## Highlights

| | |
|---|---|
| **Every agent, one window** | Claude Code, Codex, Gemini CLI, Antigravity, OpenCode, Kimi Code, Grok Build, plus custom agents that speak the Agent Client Protocol. Switch agent or model in the middle of a chat. |
| **Orchestration** | A lead agent (double-tap <kbd>Ctrl</kbd>) plans, splits work, picks a model per part, starts chats and sub-chats, waits for them and sums up. |
| **Safe parallel work** | Each chat gets its own git worktree and a branch named for the work. Chats can see what their peers are doing. |
| **Code checkpoints** | Every message snapshots the folder. Rewind the conversation, the code, or both, with a preview of exactly what changes. |
| **A phone in the app** | A real Android phone with its true screen shape, 87 device models, Run for six project types, and thirteen tools so agents can tap, type and read the screen. |
| **A game engine in the app** | Bhippi's own engine in the Game pane: a scene editor, a model editor, texture painting, and tools so agents can build, run and test a game. |
| **Voice** | Wake word, voice conversations with the Orchestrator, spoken replies, dictation into any app. Speech recognition can run fully on your PC. |
| **Use it from your phone** | A small web app on your Wi-Fi: chats, approvals, the Orchestrator by voice, and a trackpad and keyboard for the PC. |
| **Computer use** | Agents can see the screen and use mouse and keyboard, off by default, with five ways to stop them instantly. |
| **Native and fast** | No Electron. GPU-drawn UI with GPUI, a signed installer of about 65 MB, signed self-updates with roll-back. |

## Install

1. Download `BhippiOS-Setup-<version>.exe` from the [latest release](../../releases/latest) (currently **0.1.36**). A portable zip is published beside it, and every file has a `.sha256` and a signature.
2. Run it. It installs for your user only (no administrator rights) into `%LOCALAPPDATA%\Programs\Bhippi OS` and adds a Start menu shortcut.
3. Install and sign in to at least one agent CLI (for example Claude Code or Codex). **Settings › Providers** shows each one's state with Install, Sign in and Update buttons.

Your chats, settings and logs live in `%APPDATA%\BhippiOS`. Set `BHIPPI_DATA_DIR` to use another folder.

**Requirements:** Windows 10 or 11 (64-bit). WebView2 for the Browser pane (it ships with Windows 11). The Android phone needs hardware virtualisation and about 12 GB of disk for Android's tools.

## A tour

### First launch

Bhippi opens with a living form of light. It grows out of one green spark and folds and turns like silk; every start-up step that finishes sends a wave of light through it. The line under it says what is starting, for how long, and why if it takes long. When the app is ready the threads spin into the Bhippi B, it rushes past, and Bhippi is open behind it.

<p align="center"><img src="docs/screenshots/splash.png" alt="The launch splash: a glowing form of fine blue, white, orange and red light threads on a dark card, with the name Bhippi OS, six thin progress lines and what is starting below it" width="80%"></p>

On a fresh install, with no project yet, the start screen offers a folder to open, a new project, a sample to try and a six-step tour.

<p align="center"><img src="docs/screenshots/first-run.png" alt="The start screen with no project: Open a folder, New project, Try a sample, Just ask, Take the tour" width="100%"></p>

### Chats and agents

<p align="center"><img src="docs/screenshots/chat.png" alt="A chat with a finished turn" width="100%"></p>

- **Pick any agent and model** from the composer. One icon per agent, its models and reasoning efforts beside it. You can switch agents in a chat that has already started; the new agent picks up with a summary of the conversation.

  <p align="center"><img src="docs/screenshots/model-picker.png" alt="The model picker" width="100%"></p>

- **Several accounts per agent.** Add more Claude Code or Codex accounts (or API keys, kept in Windows Credential Manager). When one hits its usage limit, the chat continues on the next.
- **Permission modes:** Auto, Manual, Accept edits, Plan, and Bypass (opt-in, asks once).
- **Slash commands** (`/`): Bhippi's own (`/clear`, `/compact`, `/model`, `/rewind`, `/fork`, `/export`, `/add-dir`, `/usage`, `/handoff`, `/subchat`, `/qp`), the agent's own commands, skills, and your project's commands.
- **@ mentions** for files and folders, with a fuzzy picker.
- **Attachments:** files, dragged files and pasted images.
- **Task lists** pinned above the composer while a turn runs, so you always see the plan and the step in progress.
- **Question cards** when an agent asks you to choose, and **approval cards** when it wants to run something.
- **Message actions:** Fork, Rewind, Edit and Copy on your messages; Copy and Retry on replies.
- **Rewind** restores the conversation, the code, or both. Bhippi snapshots the chat's folder before every message in its own hidden repository; your git history, index and stash are never touched.
- **QP, the quality pass:** one click, at any moment, and the agent takes its result from working to really good. The first pass sets a benchmark for exactly your request, every later one lifts the weakest points stage by stage (for a 3D object: form, detail, materials, light) and shows what got better. A click runs 3 passes, a right-click offers 6 or 12; the longer runs also get a fresh reviewer who did not make it. Works with every agent.
- **Find in chat** (<kbd>Ctrl</kbd>+<kbd>F</kbd>), jump between your messages (<kbd>Alt</kbd>+<kbd>↑</kbd>/<kbd>↓</kbd>).

### Projects, worktrees and sub-chats

- **Projects** are folders. Open one or create a new one (with `git init` and a first chat). New Project can also start an Expo mobile app or a web app.
- **Chats are named after planets** (Mercury, Venus, …) and can be shown up to four at a time in a 2×2 grid.
- **Worktrees:** a second chat in the same git project gets its own worktree and branch. The branch is named from the task once the first turn is over, for example `fix/hook-reads-file-path`.
- **Peers:** chats can ask what the other chats in the project are doing, and you are told when two chats edit the same file.
- **Sub-chats:** a chat can split its task into parts and start sub-chats, each with its own brief, model and (optionally) worktree. They hang under their parent in the sidebar like branches of a commit graph and report back when done.
- **Hand off:** start a new chat on any agent with a brief written from the current conversation.
- **Status dots** mean the same everywhere: breathing grey while working, amber when it needs you, green when finished and unseen, red when failed.
- **Project avatars** (50 built in, or upload your own), a collapsible sidebar, and a command palette (<kbd>Ctrl</kbd>+<kbd>K</kbd>) over chats, projects, actions and settings.

### Many chats, many projects

The side panel lists every project with its chats under it, each with its status dot, so you see at a glance which project is working, which chat needs you and which has finished.

<p align="center"><img src="docs/screenshots/projects-and-chats.png" alt="Eight projects in the side panel with their chats, two chats from different projects open side by side, and Background tasks on the right" width="100%"></p>

**Multi-chat** tiles the open and working chats to fit the window, whichever projects they belong to. Each pane names its agent, account, project and branch, and shows the account's usage limits.

**Background tasks** shows what every open chat is running in the background, grouped by project: subagents and long commands, how long each has run, a Stop button for each, and the command with the end of its output when you open one.

<p align="center"><img src="docs/screenshots/background-tasks.png" alt="Background tasks grouped by project: one running command opened to show its status, command line and live output" width="100%"></p>

### Mission Control

Every chat across every project at a glance, the ones that need you first.

<p align="center"><img src="docs/screenshots/mission-control.png" alt="Mission Control beside two open chats: one card per chat with its agent, state and latest line" width="100%"></p>

### The Orchestrator

Double-tap <kbd>Ctrl</kbd> anywhere, even while Bhippi is minimised, and a slim bar drops from the top edge of the screen, over whatever you are doing. Ask in it, by typing or by voice, and the short answer appears under it and is read aloud when voice is on:

<p align="center"><img src="docs/screenshots/orchestrator-bar.png" alt="The Orchestrator bar at the top of the screen, speaking its answer about which chats are working" width="478"></p>

Longer answers keep to a few lines with a link to the full one, and the bar opens into a window with the whole conversation. The picture at the top of this page shows the bar over the app while two projects work.

It is a lead agent above every project:

- creates and opens projects, starts chats on any agent, sends them work and collects results;
- plans before it delegates: one chat per independent part, a cheaper model for simple parts, self-contained briefs with a definition of done;
- waits for its chats instead of polling, then sums up what each did and what is left;
- has a personality you can set (Calm, Friendly or Playful) and answers aloud with a short spoken line when voice is on;
- can be given a budget and a limit on how many chats one run may start (both optional).

### Side panes

Icons in the title bar open panes beside the chat. Two can stack.

| Pane | What it does |
|---|---|
| **Session** | Environment, branch, context use, MCP connectors, changes with **Create PR**, and background tasks and subagents with their steps. |
| **Diff** | Base to working tree per file, unified or split, with line numbers, folding, syntax colours, search and per-file revert. |
| **Files** | The project tree and a code editor: tabs, multiple cursors, find and replace, quick open, find in files, go to line, Build/Run with a Problems list. |
| **Terminal** | Real shells in tabs: PowerShell 7, Windows PowerShell, cmd or Git Bash. One click opens the chat's agent CLI in a tab. |
| **Browser** | WebView2 tabs with a persistent profile. Agents can navigate, read, click, type and screenshot through Bhippi's tools. |
| **Mobile** | A phone beside your chat. See below. |
| **Usage** | Tokens, requests, plan limits and estimated API value per provider and account. |

<p align="center"><img src="docs/screenshots/diff.png" alt="The Diff pane with the phone below the chat" width="100%"></p>
<p align="center"><img src="docs/screenshots/terminal.png" alt="The Terminal pane" width="100%"></p>

### Mobile: a phone beside your chat

Build phone apps without leaving the window.

<p align="center"><img src="docs/screenshots/android-phone.png" alt="The Mobile pane with a running Android emulator (Pixel 8) on its home screen, beside two working chats" width="100%"></p>

- **A real Android phone.** The Android emulator runs hidden; its screen is drawn inside the pane and your clicks, keys and scrolls go back to it. Sound plays through your speakers. Each Pixel model has its true screen shape: camera cut-out, rounded corners and status bar exactly as Android reports them.
- **87 device models** in a searchable picker with favourites: Pixels, Galaxy phones, foldables, tablets, every current iPhone and iPad, and custom sizes.

  <p align="center"><img src="docs/screenshots/device-picker.png" alt="The device picker" width="100%"></p>

- **Layout preview** for any model, including iPhones and iPads: your web app at that device's exact size, with touch, the device's browser identity and safe areas. (This is a layout preview, not a real Apple device; real iOS needs a Mac.)
- **Compare:** the same page on three models side by side.
- **Run:** one button builds, installs and opens your project. It works for **web, Expo, React Native, Flutter, Capacitor and native Android** projects, and can make a release build for the store. Failures with a known cause say what to do.
- **Setup built in:** Bhippi downloads Android's tools, a system image, Java 17 and (optionally) Flutter from their vendors, verifies checksums, and resumes interrupted downloads. You accept Google's licence yourself. If a build asks for another Android part, Bhippi fetches it and retries.
- **Your own phone:** plug in an Android phone with USB debugging and it appears in the pane, mirrored through adb.
- **Controls:** Back, Home, Recent apps, Screenshot, Screen record (MP4 or GIF, saved where you choose), rotate, fold, zoom, lock, volume, notifications, quick settings, dark mode, and a power button that shuts the phone down completely.
- **Thirteen tools for agents:** read the screen as text, tap by reference or by the words on screen, wait for text, swipe, type, press keys, install and run apps, read logs, change settings. One chat uses the phone at a time; the pane shows who, and you can take over with one click.

### Game engine and creation tools

The **Game** pane holds Bhippi's own engine, written in Rust. You and your agents build a game in the same window as the chat.

<p align="center"><img src="docs/screenshots/game-scene.png" alt="The Game pane: a sunlit level with sky, floor grid, a table, two chairs, a vase, a ball and a crate; the table selected with the move manipulator, the scene tree and its details" width="100%"></p>

- **Scene editor:** select, move, rotate and scale objects in the view, with a scene tree, an inspector for every field, a content panel and prefabs. A daylight sky and ground are there from the first frame.

- **Play** runs the game in the pane; HUD text and buttons are part of the scene.
- **Model editor:** edit a model by vertex, edge or face with the same manipulators. <kbd>Tab</kbd> on a selected object opens its model, <kbd>Tab</kbd> again switches between Object and Edit mode, and a pill in the corner always says which mode you are in.

  <p align="center"><img src="docs/screenshots/model-editor.png" alt="The model editor in Edit Mode: the chair model with its seat face selected and the face tools beside it" width="100%"></p>

- **Paint:** texture a model in layers with ready materials, straight on the 3D view.

- **Content browser:** levels, models, HUDs and scripts of the project with previews; a double-click opens one.
- **Tools for agents:** a chat can plan a game, write its scenes and scripts, make models and textures, run it, take pictures of it and run its tests, all through Bhippi's own tools.
- **Kind to the PC:** long work shows a card with Pause and Stop, and heavy work is held back when the machine is under load.

The engine is under active development; see [docs/game-engine-plan.md](docs/game-engine-plan.md) for what is done and what is next.

### Voice

Everything is off until you turn it on.

- **Wake word** (your own words; "Chamunda" by default) opens the Orchestrator and starts a voice conversation: you talk, it answers aloud and listens again, until you say the stop phrase.
- **Speech recognition** is your choice: Deepgram (most accurate, cloud), **local Whisper** (runs on your PC, nothing leaves it) or Windows' built-in recogniser.
- **Dictation** types what you say into any focused app (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Space</kbd>), and the chat composer has its own mic (<kbd>Ctrl</kbd>+<kbd>M</kbd>).
- **Sound cues** for listening, sent and ended, made by Bhippi itself.
- A red pill in the title bar shows whenever the microphone is open.

### Phone mode

Use Bhippi from your phone on the same Wi-Fi. There is no app to install: Bhippi serves a small web app to the phone's browser.

- every project and chat live, with messages, approvals, questions and task lists;
- the Orchestrator by voice, hands-free;
- a trackpad and keyboard for the PC.

Pairing is by QR code plus an **Allow** prompt on the PC. Bhippi listens on private network addresses only, never the internet.

### Computer use and other apps

- **Computer use** lets agents see the screen and use mouse and keyboard, for any model with vision. It is off by default and limited to an allow-list of apps unless you say otherwise.
- **Stop it any time:** move the mouse, click, press <kbd>Esc</kbd> twice, say the stop phrase, or press Stop. A green border runs round the screen while an agent is in control.
- **Other apps:** agents can find installed apps and run their headless modes (Blender, ffmpeg, ImageMagick, LibreOffice, Inkscape, 7-Zip, Python, Node), with a card showing the exact command first.

### Memory

The Orchestrator remembers who you are, your preferences, your projects and what each chat finished. Memories stay on your PC, are listed in Settings where you can edit or forget each one, and never hold passwords, keys, card numbers or email addresses.

### Usage

Tokens, requests, plan limits and estimated API value for every provider and account, over the last 30 days.

<p align="center"><img src="docs/screenshots/usage.png" alt="The Usage panel" width="100%"></p>

### Pets

An optional pixel-art companion that walks on Bhippi's panels, reacts to your chats (runs to one that starts, cheers when one finishes) and can be picked up and dropped. Original characters, several personalities, any size.

## Settings, page by page

Open with <kbd>Ctrl</kbd>+<kbd>,</kbd>. Every page is searchable.

<p align="center"><img src="docs/screenshots/settings-general.png" alt="Settings › General" width="100%"></p>

| Page | What you set there |
|---|---|
| **General** | Theme (System, Light, Dark), accent (toxic green or neutral), chat text size, send key, launch animation, start with Windows, keep running when closed, minimise to the notification area. |
| **Projects** | Projects folder, when chats get a worktree, how many chats run at once, task lists, quality passes (QP), sub-chat limits, sidebar focus. |
| **Archived chats** | Open, restore or permanently delete archived chats. |
| **Providers** | Every agent CLI with its state, version, sign-in, accounts, default model and effort, program path and **Use in chats**. |
| **MCP servers** | The MCP servers your agents get. |
| **Computer use** | The master switch, chats' access, the app allow-list, "Any app", password and administrator protections, app launching. |
| **Orchestrator** | Its agent and model, chats per run, budget per run, where double-tap Ctrl works. |
| **Memory** | The switch, every memory by kind, add, edit, forget, forget everything. |
| **Voice** | Microphone and speaker, speech engine, voice input, spoken replies, personality, wake word and stop phrase, sound effects, dictation. |
| **Phone** | Phone mode, the pairing QR code, paired phones, whether phones may control mouse and keyboard, port. |
| **Pet** | Show it, where it roams, size, reactions, personality, which pet. |
| **Browser** | Agent browser tools, clear browsing data. |
| **Mobile** | Android's state on this PC, the Android folder, real Android in the pane, phone tools for agents. |
| **Terminal** | Shell, text size, scrollback, cursor shape and blink. |
| **Git** | Worktree location, branch prefix, GitHub sign-in (device flow or a personal access token). |
| **Notifications** | Which events notify you. |
| **Permissions** | Per-project allow rules in Claude Code's syntax, such as `Bash(cargo test:*)` or `Edit(src/**)`; Bypass mode. |
| **Secrets** | Keys kept in Windows Credential Manager. |
| **Rules** | Standing instructions for your agents. |
| **Shortcuts** | Every shortcut, rebindable, with conflict checks. |
| **Privacy & Security** | What leaves your PC and what does not. |
| **Feedback** | Save a diagnostics zip (tokens and keys redacted, no chats). |
| **About** | Version, update channel (Stable or Beta), update and restart. |

<p align="center"><img src="docs/screenshots/settings-providers.png" alt="Settings › Providers" width="100%"></p>
<p align="center"><img src="docs/screenshots/settings-orchestrator.png" alt="Settings › Orchestrator" width="100%"></p>
<p align="center"><img src="docs/screenshots/settings-voice.png" alt="Settings › Voice" width="100%"></p>
<p align="center"><img src="docs/screenshots/settings-computer-use.png" alt="Settings › Computer use" width="100%"></p>
<p align="center"><img src="docs/screenshots/settings-mobile.png" alt="Settings › Mobile" width="100%"></p>
<p align="center"><img src="docs/screenshots/settings-pet.png" alt="Settings › Pet" width="100%"></p>

## Keyboard shortcuts

| Keys | Action |
|---|---|
| Double-tap <kbd>Ctrl</kbd> | Open or close the Orchestrator |
| <kbd>Ctrl</kbd>+<kbd>K</kbd> | Command palette |
| <kbd>Ctrl</kbd>+<kbd>,</kbd> | Settings |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>O</kbd> | Mission Control |
| <kbd>Ctrl</kbd>+<kbd>B</kbd> | Collapse or expand the sidebar |
| <kbd>Ctrl</kbd>+click a chat | Open it beside the others |
| <kbd>Ctrl</kbd>+<kbd>Tab</kbd> / <kbd>Ctrl</kbd>+<kbd>W</kbd> | Next pane / close pane |
| <kbd>Esc</kbd> | Stop the running agent |
| <kbd>Esc</kbd> <kbd>Esc</kbd> | Rewind menu of your last message |
| <kbd>Ctrl</kbd>+<kbd>F</kbd> | Find in chat |
| <kbd>Ctrl</kbd>+<kbd>M</kbd> | Composer microphone |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Space</kbd> | Dictate into any app |
| <kbd>Tab</kbd> (Game pane) | Open the selected object's model; switch Object / Edit mode |
| <kbd>Ctrl</kbd>+<kbd>Q</kbd> | Quit |

Most can be changed in **Settings › Shortcuts**.

## Safety and privacy

- **Your sign-ins stay yours.** Bhippi uses each CLI's own login. API keys and tokens are kept in Windows Credential Manager, never in files or logs.
- **Nothing is on by default that reaches outside:** voice, phone mode and computer use are all off until you switch them on.
- **Approvals** for commands and edits, with narrow per-project allow rules.
- **Agents are told** that screen and web content is untrusted, and that purchases, messages, deletions and system settings must be asked about first.
- **Updates are verified** with SHA-256 and an ed25519 signature before they install, and roll back if the new version does not start.
- **Diagnostics** redact tokens and keys and never include chats.

## How it is built

100% Rust, one workspace, about thirty crates:

| Crate | Role |
|---|---|
| `app` | The window, workspace, panes and settings (GPUI). |
| `bhippi-core` | Projects, chats, worktrees, orchestration, memory, accounts. |
| `bhippi-adapters` | One adapter per agent: Claude Code, Codex, and ACP agents. |
| `bhippi-mcp` | The tool server agents talk to: chats, browser, computer, apps, mobile. |
| `bhippi-ui` | Shared components, icons, chat view, pickers. |
| `bhippi-editor` · `bhippi-terminal` · `bhippi-browser` | The editor, terminals and WebView2 browser. |
| `bhippi-mobile` | Device catalogue, Android emulator over gRPC, USB phones, toolchain setup, project runs, recording. |
| `bhippi-engine` · `bhippi-game` · `bhippi-player` | The game engine, game projects and their checks, and the player that runs a game. |
| `bhippi-geom` · `bhippi-texture` · `bhippi-draw` · `bhippi-graph` · `bhippi-formats` | Modelling, texturing, 2D drawing, node graphs and 3D file formats. |
| `bhippi-voice` · `bhippi-phone` · `bhippi-computer` · `bhippi-pets` | Voice, phone mode, computer use, pets. |
| `bhippi-git` · `bhippi-github` | Git, worktrees, checkpoints, pull requests. |
| `bhippi-store` · `bhippi-services` · `bhippi-protocol` | Database, background services, shared types. |
| `bhippi-installer` · `bhippi-updater` · `xtask` | Installer, signed self-update, release tooling. |

## Building from source

You need Rust (stable), the Visual Studio Build Tools with the Windows SDK, and Git.

```powershell
cargo build -p bhippi -p bhippi-fake-agent
```

```powershell
cargo test --workspace
```

```powershell
cargo clippy --workspace --all-targets -- -D warnings
```

A smoke run drives the real window against a throwaway data folder and a built-in demo agent, with no tokens spent:

```powershell
$env:BHIPPI_OFFLINE = "1"; target\debug\bhippi.exe --smoke
```

More for developers and users: [docs/USER-GUIDE.md](docs/USER-GUIDE.md), [PLAN.md](PLAN.md), [docs/mobile-dev-plan.md](docs/mobile-dev-plan.md).

## Status and limits

Bhippi OS is a personal project under active development. It works day to day, and these are the known limits:

- **Windows only.**
- **iPhones and iPads are a layout preview.** Running a real iOS app needs a Mac and is not built yet.
- **Exact camera cut-outs on the emulator exist for Pixel models.** Other Android models borrow the closest Pixel shape or run with a plain screen.
- **A USB phone mirrors at one or two pictures a second.** Smooth and wireless mirroring are not built yet.
- **Phone mode works on your own network only.** There is no internet relay.
- **Usage limits** are reported by Claude Code and Codex only; other agents do not report them.
- **GitHub sign-in** needs your own OAuth App client id or a personal access token.

---

<p align="center">
  <img src="crates/bhippi-ui/assets/brand/src/bhippi-logo-small.svg" width="40" alt=""><br>
  <sub>Built in Rust. No Electron, ever.</sub>
</p>
