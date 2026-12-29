# Mobile — plan

Written 2026-12-09. Status: **Built and tried: setup, real Android in the pane (with each Pixel's true screen shape), the layout preview, Run for web, Expo, native Android, Capacitor, Flutter and React Native, release builds, thirteen agent tools, the user's own phone over USB. Sections 19 and 20 have the latest rounds and what is still open.**

Goal (the user's words, shortened): *add a mobile section so the user can make an app for mobile and see it side by side; a built-in Android environment or emulator by default, with screen sizes and phone models from Android to iPhones to tablets; install the app inside and check it properly; if something has to be installed, give a prompt the user can hand to the AI so it installs everything; everything interconnected so the AI can use the phone window itself, check things and do things inside it like a proper environment.*

Approach in one paragraph: a new **Mobile** pane sits beside the chat like Terminal and Browser do. It shows a phone or tablet, drawn by Bhippi, with a live screen inside it. The screen comes from one of three engines: a **web preview** (any device size, including iPhones and iPads, for web-based apps), a real **Android emulator** that Bhippi installs, starts and hides so it feels built in, or a **real device** plugged in by USB. Agents get a small set of `mobile_*` tools to look at the screen, tap, type, install, run and read logs, and the user watches every action and can take over at any time. A setup checklist installs what is missing, and anything Bhippi cannot do itself becomes a ready-made prompt for a chat.

---

## 0. Three things to be honest about first

1. **Bhippi does not write its own Android emulator.** Writing one is years of work. Bhippi downloads Google's official Android Emulator, runs it with no window of its own, and paints its screen inside the Mobile pane. To the user it is built in: no Android Studio, no separate window, one button.
2. **A real iPhone simulator cannot run on Windows.** Apple's simulator needs a Mac. What Bhippi can do for iPhone and iPad:
   - exact iPhone and iPad **screen sizes, notches and safe areas** in the web preview engine (correct for web apps, PWAs, Capacitor/Ionic, and Expo or Flutter apps run in their web mode);
   - a **real iPhone** on the same Wi-Fi through Expo Go (scan a QR code shown in the pane);
   - real iOS builds through a cloud build service (Expo EAS), which needs the user's own Apple Developer account.
   The pane must say this in plain words wherever an iPhone is picked, so nobody thinks they tested on iOS when they tested a layout.
3. **This is a second exception to "100% Rust, no web UI"** (PLAN.md §1). The pane, frames, toolbar and tools are all Rust and GPUI. The emulator itself is an outside program, in the same way WebView2 is for the browser. **Agreed by the user on 2026-12-09.** PLAN.md §1 gets this exception written in when building starts (M17 lists it).

What this PC has today (checked 2026-12-09): Node and npm installed; no Java, no Android SDK, no adb, no Flutter. Ryzen 9 5950X, 32 GB RAM, virtualization on in firmware and a hypervisor already running, so the emulator can run at full speed. So setup has real work to do on this machine, which makes it a good test of the setup flow.

---

## 1. Names, so nothing collides with Phone mode

"Phone mode" already exists and means *using Bhippi from your phone*. This feature is *building phone apps*. Keep them apart everywhere:

| Thing | Name |
|---|---|
| Pane | **Mobile** (`PaneTab::Mobile`, key `mobile`) |
| Crate | `crates/bhippi-mobile` |
| Settings page | **Settings › Mobile** (`Section::Mobile`) |
| Setting keys | `mobile.*` |
| Agent tools | `mobile_*` (seen by agents as `mcp__bhippi__mobile_*`) |
| Icon | a new `Devices` icon (phone in front of a tablet). `Smartphone` stays with Phone mode |
| Words in the UI | "device", "emulator", "preview". Never "phone mode", "pair", "paired" |

One fix to existing code: the Phone settings page lists "mobile" and "android" as search keywords. Move those to the new page so search lands in the right place.

---

## 2. Working alongside the other session

At the time of writing another session ("Multi-CLI orchestration platform plan") is editing this same folder on `main`, with these files changed and not yet committed:

`app/src/main.rs`, `crates/bhippi-protocol/src/adapter.rs`, `crates/bhippi-store/src/lib.rs`, `crates/bhippi-ui/src/chat_view.rs`, `chat_view/{file_cards,picker,plan_card,status_line}.rs`, `composer.rs`, `lib.rs`, `text_input/{element,mod}.rs`, and new `motion.rs`, `suggest.rs`.

Rules until that work is committed:

- This plan is the only file the mobile work adds. No source edits, no `cargo` runs, no commits, no branch switches from the mobile side.
- The other session has been told this and asked to say when it is done and which shared files it will keep changing.

Rules once building starts:

- Start from the other session's finished commit, never from a half-edited tree.
- Mobile work touches a few **shared files** that anyone may be editing. Keep each of those edits tiny (add one enum arm, one line in a list) and land them in one early commit so later work on both sides rebases cleanly:
  `Cargo.toml` (workspace member), `app/src/workspace.rs` (`PaneTab`), `app/src/workspace/panels.rs`, `app/src/shell/top_bar.rs`, `app/src/shell/settings.rs`, `crates/bhippi-core/src/app_nav.rs`, `crates/bhippi-ui/src/icons.rs`, `app/src/browser.rs` (`start_mcp`), `crates/bhippi-mcp/src/chats.rs` (`AllTools`), `crates/bhippi-store/src/lib.rs` (one new migration, appended), `crates/bhippi-editor/src/tasks.rs`, `app/src/smoke.rs`.
- Everything else lives in new files (`crates/bhippi-mobile/**`, `crates/bhippi-mcp/src/mobile.rs`, `app/src/mobile.rs`, `app/src/workspace/mobile_pane.rs`, `app/src/shell/settings_mobile.rs`), so two sessions can work without meeting.
- If helpers build in parallel: at most 5, `CARGO_BUILD_JOBS=3` each, and no two helpers on the same file.
- Power limit: the emulator draws its graphics on the CPU by default (section 7). The graphics card is opt-in.

---

## 3. Architecture

```
┌─────────────────────────── Bhippi (GPUI, Rust) ────────────────────────────┐
│  Chat pane            Mobile pane (app/src/workspace/mobile_pane.rs)       │
│  ┌──────────┐         ┌─ toolbar: device ▾  engine  ⟳ rotate  ▶ run  ⋯ ─┐  │
│  │ agent    │         │   ┌──────────────┐                              │  │
│  │ calls    │         │   │ device frame │  side strip: logs · apps ·   │  │
│  │ mobile_* │         │   │ + live screen│  device controls · inspect   │  │
│  └────┬─────┘         │   └──────────────┘                              │  │
│       │               └───────────────▲─────────────────────────────────┘  │
│       ▼                               │ frames, state, events              │
│  bhippi-mcp  ── MobileTools ──►  bhippi-mobile  (new crate, no UI)         │
│  (mobile.rs)   approvals         ├ catalog    device models and frames     │
│                                  ├ toolchain  find / download / verify     │
│                                  ├ avd        create, start, stop, snapshot│
│                                  ├ link       adb + emulator control       │
│                                  ├ screen     frame stream → BGRA images   │
│                                  ├ input      touch, keys, text, gestures  │
│                                  ├ apps       install, launch, clear, logs │
│                                  ├ project    detect Expo/Flutter/Gradle…  │
│                                  ├ run        build + run + hot reload     │
│                                  ├ sim        dark mode, locale, GPS, net… │
│                                  └ session    who is in control, stop      │
└──────────────────────────────────────┬─────────────────────────────────────┘
        web preview engine             │ adb / emulator control port
        (existing WebView2 +           ▼
         device metrics)        Android Emulator (headless)   real device (USB)
```

Key choices, each with the reason:

- **One crate with no UI in it** (`bhippi-mobile`), like `bhippi-browser` and `bhippi-computer`. The pane and the agent tools are two callers of the same `MobileHost`. That is what makes "the AI can do what the user can do" true by construction: there is one set of actions, not two.
- **One `MobileHost` per app, devices shared across projects.** An emulator is heavy (2–4 GB RAM). Each project remembers *which* device it uses and which app it installed; the device itself is shared. A second running emulator is allowed but off by default.
- **The screen is painted by GPUI, not by a child window.** The browser pane uses a native child window, which is why it cannot pop out and has to be hidden under every dialog. For the phone, frames arrive as raw pixels and are painted as a GPUI image inside the drawn device frame. That gives rounded screen corners, notches, tap ripples and overlays for free, and lets the pane pop out to its own window. M0 measured it and it works well (section 18.1), so this is settled; the child-window fallback is not needed.
- **Two ways to get frames, chosen in the spike.**
  - *Emulator control stream*: the emulator can hand out raw screen frames and take touch and key events over its local control port. No video decoding at all. Emulator only.
  - *Device mirror stream*: a small helper pushed to the device sends compressed video over adb, which works for real devices too but needs a video decoder. Windows' own decoder (through the `windows` crate already in the tree, set to CPU) keeps it Rust-only.
  **Settled by M0 (section 18.3): control stream for the emulator; mirror stream added in Phase M13 for real devices.**
- **Web preview reuses the existing browser engine** with a device size, pixel ratio, touch mode and user agent applied through the same DevTools channel the browser already uses for screenshots. No new engine.

---

## 4. What the user sees

### 4.1 The pane

```
┌ Mobile ─────────────────────────────────────────────── ⤢ pop out  ✕ ┐
│ [Pixel 8 ▾] [Android 15 ▾]  ⟳  ◐  100% ▾     ▶ Run   ⟲ Reload   ⋯  │
├──────────────────────────────────────────────┬─────────────────────┤
│                                              │ Logs │ Apps │ Device│
│            ╭───────────────╮                 │ ─────────────────── │
│            │  ● 9:41    ▂▄█│                 │ 12:01 app started   │
│            │               │                 │ 12:01 fetch /items  │
│            │   live app    │                 │ 12:02 ⚠ slow frame  │
│            │    screen     │                 │                     │
│            │               │                 │                     │
│            │  ◁    ○    □  │                 │                     │
│            ╰───────────────╯                 │                     │
│   ● running · my-app · hot reload on         │ [Send screen to chat]│
└──────────────────────────────────────────────┴─────────────────────┘
```

- **Toolbar**: device picker, system version (Android engine only), rotate, light/dark, zoom (Fit, 50, 75, 100 percent, "actual size"), Run, Reload, and a More menu (screenshot, record, install a file, restart device, wipe device, open in own window).
- **Device frame**: drawn by Bhippi from the catalogue: body, bezel, corner radius, camera cut-out, home bar. Generic shapes only, no maker logos or artwork (the "original art only" rule).
- **Side strip** with three tabs, foldable:
  - **Logs**: the app's own log lines, colour by level, crash blocks grouped with a "Fix this in chat" button.
  - **Apps**: what is installed on the device from this project, with Launch, Stop, Clear data, Uninstall.
  - **Device**: the simulation controls from section 9.
- **Status line** under the frame: a status dot in the existing colours (green running, amber building, red crashed, grey off), the app name, and the hot-reload state.
- **Drop a file on the frame**: an `.apk` installs it; an image or other file is copied to the device's Downloads.

### 4.2 States the pane must design for

| State | What shows |
|---|---|
| Never set up | Empty state with the checklist (section 6) and one big "Set up Mobile" button |
| Setting up | Checklist with live progress per item, sizes, and a Cancel |
| Ready, device off | The frame with a dark screen and a Start button on it |
| Starting | Frame with a quiet boot animation and "Starting Pixel 8… 12 s" |
| Running, no app | Device home screen, hint "Press Run or ask a chat to run the app" |
| Building | Amber dot, build step text, last log line |
| Running app | Live screen |
| App crashed | Red dot, crash summary card over the lower part of the frame, "Fix this in chat" |
| Agent in control | Green edge glow on the frame, pill "Saturn is using the device · Stop" |
| User took over | Pill "You took over · Allow again" |
| Device lost / emulator died | Frame greyed, reason in plain words, Restart |
| iPhone or iPad picked | A thin line under the frame: "Layout preview. Not a real iPhone." with a "What does this mean?" link |

### 4.3 Look and motion

Follow the current design reference (Nexa) and the shared tokens in `theme.rs`; no new colours. Toxic-green accent stays at 2–5 percent: the agent-control glow and the running dot are the only green. Motion through `bhippi-ui/src/motion.rs`: device change is a short cross-fade with the frame resizing, rotation is a real 90-degree turn of the frame, agent taps show a ripple at the touch point (same ripple idea as computer use). All motion respects the existing reduced-motion setting.

---

## 5. Device catalogue

A data file compiled into `bhippi-mobile` (`catalog.rs` + `devices.toml`). Each entry:

`id, name, maker, family (phone / foldable / tablet), system (android / ios / ipados), screen pixels, points (dp or pt), pixel ratio, diagonal inches, corner radius, cut-out (none / notch / island / punch-hole and its box), safe-area insets for portrait and landscape, home indicator, and for Android an emulator hardware profile.`

Starting list (about 40; every number checked against the makers' published specs during Phase M3 before it ships):

- **Android phones**: Pixel 6a, 7, 8, 8 Pro, 9, 9 Pro XL; Galaxy S23, S24, S24 Ultra, A54; OnePlus 12; Redmi Note 13; a "Small phone" (360 × 640) and a "Large phone" generic.
- **Foldables**: Pixel Fold, Galaxy Z Fold 5, Galaxy Z Flip 5, each with folded and open states.
- **Android tablets**: Pixel Tablet, Galaxy Tab S9, a generic 10-inch tablet.
- **iPhones**: SE (3rd gen), 13 mini, 14, 15, 15 Pro, 15 Pro Max, 16, 16 Pro, 16 Pro Max.
- **iPads**: mini, iPad (10th gen), Air 11 and 13, Pro 11 and 13.
- **Custom**: the user types width, height and pixel ratio; saved per project.

The picker groups by family, has a search box, shows size and resolution on each row, stars favourites, and has a "Compare" mode that lays two or three devices side by side in the web preview engine. Which engine a device can use is shown on its row: Android devices offer Emulator and Preview; iPhones and iPads offer Preview only.

---

## 6. Setup: installing what is missing

### 6.1 What is needed

| Item | Needed for | Size (about) | Who can do it |
|---|---|---|---|
| Android platform tools (adb) | everything Android | 15 MB | Bhippi |
| Android command-line tools | installing the rest | 150 MB | Bhippi |
| Android Emulator | emulator engine | 400 MB | Bhippi |
| One system image (default: latest stable Android, x86-64) | emulator engine | 1.5 GB download, 4–8 GB on disk | Bhippi |
| Android licence acceptance | all of the above | — | **the user** (Bhippi shows the text; the user presses Accept) |
| Windows Hypervisor Platform feature | fast emulator | — | **the user** (needs admin and maybe a restart) |
| Java 17 | building native Android, React Native, Flutter | 200 MB | Bhippi |
| Build tools + one platform | building | 500 MB | Bhippi |
| Node | Expo, React Native | — | already present here |
| Flutter | Flutter projects only | 1.5 GB | Bhippi, only when a Flutter project is opened |

Everything goes in one folder Bhippi owns (on this PC: `D:\BhippiMobile`, decided 2026-12-09; on any other PC the default is the drive with the most free space, and it is changeable in Settings). Nothing is added to the system PATH; Bhippi passes the paths to the commands it starts and to agents' terminals. If an Android SDK already exists on the PC, Bhippi offers to use it instead of downloading.

Downloads come only from the vendors' own servers, with the published checksum verified before anything is unpacked. A failed check deletes the file and says so.

### 6.2 The checklist

The empty pane and Settings › Mobile both show the same checklist. Each row has a state (found, missing, installing, needs you) and one action. A footer shows total download and disk size before anything starts. Setup is resumable: closing Bhippi mid-download continues next time.

Two levels so nobody downloads 8 GB by accident:

- **Preview only** (zero download): the web preview engine works at once.
- **Full Android**: everything in the table.

### 6.3 The ready-made prompt

This is the user's "give me a prompt for the AI" request. Wherever a step is not a one-click install, the row has two buttons:

- **Ask a chat to do this**: starts a chat (existing `ChatRequest::StartChat`) with a prompt Bhippi writes from the real state of the PC, for example: what is missing, where Bhippi's SDK folder is, which commands are safe to run, what to verify at the end, and "use the `mobile_setup` tool to check your work".
- **Copy prompt**: the same text on the clipboard, for any chat or any CLI.

The prompt is generated, not fixed text, so it never tells an agent to install something that is already there. The agent can also do setup directly through the `mobile_setup` tool (section 8); each install asks the user once.

Things no prompt can do, said plainly in the row: turning on virtualization in the BIOS, approving the Windows admin prompt, restarting the PC, accepting the licence, signing in to an Apple or Google developer account.

---

## 7. Engines

### 7.1 Web preview (works on day one)

- Uses a hidden tab of the existing browser engine, sized to the device's points, with pixel ratio, touch events, mobile user agent and safe-area values applied.
- Source: the project's dev server address. The Terminal already detects local addresses (`dev_url.rs`); the pane offers the detected one.
- Good for: web apps, PWAs, Capacitor/Ionic, Expo web, Flutter web. Not a real phone: no native modules, and iOS Safari quirks are not reproduced. The pane says so.
- Its frames come from the browser's screenshot path so the same GPUI frame painting is used; if that is too slow for smooth scrolling, the web preview falls back to placing the browser's child window inside the drawn frame.

### 7.2 Android emulator (the default once set up)

- **Devices**: Bhippi creates an emulator device from the catalogue entry (screen, density, RAM, storage) with one press. Stored in Bhippi's own folder, not mixed with Android Studio's.
- **Start**: headless, with a saved quick-boot snapshot so later starts take seconds. Cold boot is the fallback and is offered when a snapshot is broken.
- **Limits by default**, because of the power supply and so the PC stays usable: 4 CPU cores, 4 GB RAM, graphics drawn on the CPU. Settings can raise the cores and RAM and can switch graphics to the graphics card; that switch shows the power warning.
- **Lifecycle**: the device stops when Bhippi quits (state saved to the snapshot), pauses its screen stream when the pane is hidden, and can be set to stop after N minutes with no use. A crashed emulator is noticed and reported, never left as a zombie process.
- **Screen**: frames at the pane's zoom size, 30 per second by default (60 optional), only while something on screen changes.
- **Input**: section 7.4.

### 7.3 Real device (first round, phase M13)

- Android over USB or Wi-Fi debugging: appears in the device picker, same pane, same tools. The frame is drawn from the catalogue when the model is known, generic otherwise.
- iPhone through Expo Go: the pane shows a QR code and the address; there is no mirrored screen, and the pane says so.

### 7.4 Input mapping

| On the PC | On the device |
|---|---|
| Click, drag | tap, swipe |
| Wheel | scroll |
| Ctrl + drag | two-finger pinch around the centre |
| Typing while the frame has focus | text input |
| Esc / Backspace on an empty field | Back |
| Buttons under the frame | Back, Home, Recents, volume, power |
| Ctrl + ← / → | rotate |
| Ctrl + V | paste the PC clipboard as text |
| Ctrl + S | screenshot to the project |

Pointer positions are converted from pane pixels to device pixels through the zoom and rotation, with a test for every rotation.

---

## 8. Agents and the device

### 8.1 Tools

A new `MobileTools` set in `crates/bhippi-mcp/src/mobile.rs`, added in `start_mcp`. Few tools with short descriptions, because every description costs tokens in every chat (`budget.rs`); listed only when Mobile is switched on, and the screenshot tool only for models that can see images.

| Tool | Does |
|---|---|
| `mobile_status` | Devices, which is running, engine, installed project app, run state, setup gaps |
| `mobile_device` | Start, stop, pick a device model, rotate, set dark mode / locale / font size / network / location / battery |
| `mobile_screenshot` | PNG of the screen (long side capped as the other tools do), plus size and rotation |
| `mobile_ui` | The screen as a short text tree: each element's role, text, bounds and a ref. The cheap way to "see" without an image |
| `mobile_tap` | Tap or long-press by ref or by x, y |
| `mobile_swipe` | Swipe or scroll between two points, or "scroll down" on a ref |
| `mobile_type` | Type text into the focused field; optional submit |
| `mobile_key` | Back, Home, Recents, Enter, volume, power |
| `mobile_app` | Install a file, launch, stop, clear data, uninstall, open a deep link |
| `mobile_run` | Build and run the project on the device; reload; stop. Returns the build result and first errors |
| `mobile_logs` | The app's recent log lines or the last crash, filtered and trimmed |
| `mobile_setup` | Report what is missing; install one named item |

Standing guidance added to chats when Mobile is on (kept to a few lines): prefer `mobile_ui` over screenshots, check `mobile_logs` after every run, never claim an iPhone test from a preview.

Results follow the existing shape: an image block then a text block for screenshots; plain text otherwise. Coordinates in tool calls are in screenshot pixels and are mapped back to device pixels, as computer use does.

### 8.2 Sharing the device between user and agent

Copied from computer use, because users already know it:

- First `mobile_*` action in a chat asks: Once, Always for this chat, Deny (`Approvals::ask`, new kind `mobile`). Looking (`mobile_status`, `mobile_ui`, `mobile_logs`, `mobile_screenshot`) never asks on the emulator.
- While an agent acts: glow on the frame, a pill naming the chat with **Stop**, a ripple at each tap, and each action written as a step in the chat so there is a record.
- **The user touching the frame takes over at once.** The agent's next action fails with "the user took over" until the user presses Allow again.
- One chat controls the device at a time; a second chat is told who has it (the same idea as the peers overlap notice).
- Stricter rules for a **real device**, which holds real accounts and data: every chat asks, "Always" is not offered for installs or clearing data, and typing into password fields is refused.
- Installing from outside the project folder, wiping the device and uninstalling apps the project did not install always ask.

### 8.3 What the agent loop looks like

`mobile_run` → build errors come back as text → fix → `mobile_run` → `mobile_ui` to find the button → `mobile_tap` → `mobile_logs` for a crash → `mobile_screenshot` only when the look matters. The user sees all of it live in the pane.

---

## 9. Device controls (the "Device" tab)

Each is a row in the tab, a field in `mobile_device`, and saved per project:

- Rotation; fold state for foldables.
- Light / dark; font size; display size; bold text; high contrast.
- Language and region; right-to-left layout; 12 / 24-hour clock.
- Network: full, slow, very slow, offline; airplane mode.
- Location: a typed place, a point picked on a small map later, or a moving route.
- Battery level and charging; low-power mode.
- Incoming call and text message (emulator only); a test notification for the project's app.
- Time zone and a fixed clock, for store screenshots.
- Permissions for the project's app: grant, deny, reset.
- "Reset to a clean device" (asks first).

On the web preview engine the rows that make sense (size, rotation, dark mode, language, network speed, location) work through the browser; the rest are shown greyed with "emulator only".

---

## 10. Building and running the project

`bhippi-mobile/src/project.rs` reads the project folder and reports what it is:

| Project type | Detected by | Run | Fast reload |
|---|---|---|---|
| Expo | `app.json` / `expo` in package.json | start the dev server, open on the device | yes, automatic |
| React Native | `react-native` in package.json + `android/` | build and install, start the bundler | yes |
| Flutter | `pubspec.yaml` | `flutter run` on the device | yes, on save |
| Native Android | `settings.gradle(.kts)` + app module | build, install, launch | no; rebuild |
| Capacitor / Ionic | `capacitor.config.*` | web build, sync, install | web preview reloads |
| Web / PWA | a dev script, no native folder | dev server in the preview engine | yes |

- **Run** starts the commands in Terminal tabs (existing `TerminalTabs::new_program`), so the user sees real output and can stop them the normal way. The pane reads the same output for its status line.
- Build errors go to the editor's Problems list through the existing log path, with file and line.
- `bhippi-editor/src/tasks.rs` learns these project types too, so Run also appears in the normal Tasks list.
- **New mobile project**: the New Project dialog gains a "Mobile app" choice with a short picker (Expo recommended for beginners, Flutter, native Android, web app). Creating it runs the framework's own generator in a terminal and then opens the Mobile pane.
- Ports: when two projects or worktrees run dev servers at once, each gets its own port, and the device is pointed at the right one.

---

## 11. How it connects to the rest of Bhippi

| Part of Bhippi | Connection |
|---|---|
| Chat | "Send screen to chat" attaches the current screenshot to the composer. A crash produces a card with "Fix this in chat" that starts or continues a chat with the crash text. Agent actions appear as steps |
| Composer | `/mobile` commands: `/mobile run`, `/mobile screenshot`, `/mobile device Pixel 8`. `@screen` attaches the current screen |
| Terminal | Run commands live in terminal tabs; terminals opened from this project get the SDK paths so `adb` just works; detected dev addresses feed the preview |
| Browser | The web preview engine is a browser tab with a device applied; "Open in Browser" and "Open in Mobile" move an address between the two panes |
| Files and editor | Build errors in Problems; screenshots and recordings saved to a project folder and shown in Files |
| Tasks | Mobile run commands detected as tasks |
| Diff and checkpoints | After a rewind, the pane offers "Rebuild so the device matches the code" |
| Orchestrator | `app_state` includes the mobile status; `app_navigate` can open the pane and Settings › Mobile; the Orchestrator can ask a chat to run and test on the device |
| Sub-chats and handoffs | A handoff notes the device, engine and installed build, so the next chat does not start blind. Only one chat holds control |
| Worktrees | The installed build is labelled with the worktree it came from, shown in the status line, so nobody tests the wrong branch |
| Computer use | Separate. The emulator is not a Windows app to be clicked through computer use; agents are steered to `mobile_*` |
| Phone mode | Later: the phone web app shows "device running" and the latest screenshot. No live stream |
| Voice | "Run it on the phone", "take a screenshot", "rotate" map to the same actions |
| Usage | Screenshots count toward a chat's image budget as browser ones do |
| Settings | New page, section 12 |
| Command palette | Gets the pane for free; add "Mobile: run", "Mobile: pick device", "Mobile: screenshot" |
| Updater and installer | The SDK folder is outside the app folder, so updates never touch it; uninstall asks whether to remove it |
| Smoke screens | `pane-mobile` in every state from 4.2, using a fake device so no emulator is needed |

---

## 12. Settings › Mobile

- Mobile on / off (off removes the pane toggle and the tools).
- Setup checklist and level (Preview only / Full Android); SDK folder and its size; "Use an SDK already on this PC"; Remove downloads.
- Default device and system version; favourites.
- Emulator: CPU cores, RAM, graphics (CPU default / graphics card with power warning), frame rate (30 / 60), stop after idle, keep running when the pane is closed, allow a second device.
- Agents: tools on / off, ask before acting (always / once per chat / never for the emulator), real-device rules (locked to strict).
- Screenshots and recordings folder; include the device frame in saved screenshots.
- A row that explains iPhone and iPad support in two sentences.

Every row follows the existing `ROWS` pattern so the "every setting has a row" test passes, and the page name is added to `SETTINGS_SECTIONS` for the Orchestrator.

---

## 13. Data and storage

- Settings table: `mobile.*` keys for global choices; `mobile:<project_id>` for a project's device, engine, zoom, side-strip tab and simulation values.
- One appended store migration: a `mobile_devices` table (id, catalogue id, system version, engine, created, last used, snapshot state) and a `mobile_installs` table (project, worktree, device, package name, build time), so the pane can say what is installed and from where.
- The saved panel layout line already lists tools by key, so `mobile` is added there; a saved layout drops the pane when Mobile is off, as it does for Browser without an engine.

---

## 14. Phases

Each phase ends with something visible, its own tests, and a commit. Phases M1–M4 need no download at all, so the feature is useful early.

### M0. Spikes and decisions (no product code) — DONE 2026-12-09, see section 18
- Measure painting a changing full-screen image in GPUI 0.2.2 at 30 and 60 per second, with textures freed each frame; record CPU use and memory over ten minutes. Decide: GPUI image or child window.
- Start the emulator headless by hand on this PC; confirm fast virtualization works with the hypervisor that is already on; measure cold and snapshot boot, idle CPU and RAM with CPU graphics.
- Prove the emulator control stream gives frames and takes touches from Rust; note exact start flags and how its access token is read. If it cannot, switch the plan to the mirror stream for both.
- Read the vendors' download index and licence terms; confirm Bhippi may fetch and install on the user's behalf after the user accepts.
- Write the findings into this file under each decision.
- **Done when**: every "chosen in the spike" line in this plan has an answer and a number.

### M1. Skeleton and empty pane — MOSTLY DONE 2026-12-09

Built: `crates/bhippi-mobile` (catalogue of three models, `Device` trait, `FakeDevice`, `Fit` pointer mapping, `MobileHost`, 10 tests), `PaneTab::Mobile`, the `Devices` icon, the top-bar button, and `app/src/workspace/mobile_pane.rs` (toolbar, drawn device body, live screen painted as a GPUI image, status line). Seen working in a smoke screenshot (`BHIPPI_SMOKE_SHOW=pane-mobile`). Tests, formatter and linter pass.

Still open from M1: clicking the screen with a real mouse, pop-out and the saved layout have not been checked by eye; the Settings › Mobile stub is left for M4, where it gets real rows; nothing is committed.
- New crate `bhippi-mobile` with `MobileHost`, a `FakeDevice` engine (a test pattern that reacts to taps) and the event types.
- The tiny shared-file edits from section 2: `PaneTab::Mobile`, panel arms, top-bar toggle, `Devices` icon, settings section stub, smoke screen.
- The pane draws toolbar, a frame, the side strip, and the fake device.
- **Done when**: the pane opens, closes, pops out, saves in the layout, and shows the fake device at 30 frames a second without a leak.

### M2. Device catalogue and frames — BUILT 2026-12-09

Built: 40 models in `catalog.rs` (16 Android phones, 3 foldables with their second screen, 3 Android tablets, 11 iPhones, 6 iPads) plus a typed custom size; `screen.rs` (`Layout` = turned and/or other screen, `Screen` with bezel, camera hole / island / notch, swipe bar and fold line, all following the rotation); the test device turns and unfolds; the pane draws every body (including the old home-button iPhone), has Rotate, Fold, Zoom (Fit, 100, 75, 50%) and a picker with search, groups, favourites and custom size. Choice, favourites, custom size and zoom are saved (`mobile.device`, `mobile.favorites`, `mobile.custom`, `mobile.zoom`). Smoke screens: `pane-mobile-sheet`, `-sheet-landscape` (every model at once), `-picker`, `-picker-search`, `-picker-custom`, and any model id with `-open` / `-landscape`. All were looked at. 14 crate tests and 3 pane tests.

**Extended 2026-12-09 (models and look).** The catalogue now has 87 models: every iPhone that runs the current iOS (11 through 18 Pro Max, iPhone Air, 17e, and the foldable **iPhone Duo** with its cover and inner screens), Pixel 10 and 11 families, Galaxy S25 / S26 families and A56, OnePlus 13 and 15, Nothing Phone (3), Xiaomi 15, nine more foldables (Pixel 10 / 11 Pro Fold, Galaxy Z Fold 6, 7, 8, 8 Ultra, Z Flip 6, 7, 8), Galaxy Tab S11, OnePlus Pad 3 and the newer iPad mini. Numbers come from a web check on 2026-12-09 (iosref.com, useyourloaf.com, Apple's spec pages, Google's support page, Wikipedia); these are still estimates or unconfirmed: Android densities for Samsung, OnePlus, Nothing and Xiaomi models, the Pixel 11 densities (assumed equal to Pixel 10), the Galaxy S26 resolution, iPhone 17e and 18 Pro top insets, every iPhone Duo inset, and the place and size of the Duo's corner camera.

Bodies are now drawn as objects (`look.rs` and `paint_device`): a metal frame in the model's finish lit from the top left with a bright outer edge and a darker inner slope, side buttons in each maker's layout (action button and camera strip on the iPhones that have them), black glass with a rim of light, a camera lens with a glint, a soft shadow, and a sheen across a dark screen. It is all drawn from numbers, so it stays sharp at any size and turns with the device. No maker's logo or artwork is used. It is shading on a flat front view, not a tilted 3D model: the screen has to stay a flat rectangle for touches to land where they are seen.

Differences from the plan as first written:
- The list is a Rust table, not `devices.toml`: no new dependency, and the compiler checks it. Same data.
- Saved choices are per app for now; per-project memory comes with M12.
- "Preview only" is shown on the iPhone and iPad group titles, not on each row.
- Compare mode (two or three devices side by side) belongs to the web preview and moves to M3.
- At 100% zoom a device larger than the pane is shown at Fit; scrolling a zoomed device is not built.

Numbers: checked against published specs on 2026-12-09 (maker pages, iosref.com, useyourloaf.com, blisk.io, yesviz.com). One was wrong and is fixed (Galaxy S24 Ultra ratio 3.5 → 3.75). Still unconfirmed, as no source was found: Pixel 9a and Redmi Note 13 (all numbers); the densities of the three foldables, Pixel Tablet and Galaxy Tab S9; Pixel 9's density (one site says 3.0, we use 2.625). Corner radii, cut-out sizes and Android safe areas are drawing estimates by design: a running Android device reports its own.

Original scope:
- `devices.toml`, loader, validation test (no missing numbers, insets fit inside the screen).
- Frame drawing for phone, foldable, tablet; cut-outs; rotation; zoom levels; picker with search, groups, favourites, custom size.
- **Done when**: every catalogue device draws correctly in both rotations in a smoke screen, and numbers are checked against maker specs.

### M3. Web preview engine — CORE BUILT 2026-12-09

Built:
- `bhippi-browser`: hidden tabs (`open_hidden_tab`: not listed in the Browser pane, never the active tab) and `park` (a hidden tab kept painting out of sight at a given size).
- `app/src/mobile_preview.rs`: `PreviewDevice`, a `Device` like the others. A worker thread tells the page what device it is on (size in layout units, pixel ratio, touch, the model's browser name, safe areas, orientation), reads its picture about 14 times a second as a JPEG at the size the pane shows, and passes touches, Back, Home, Enter and typed text to it. Pictures that did not change are skipped, and nothing is read while the pane is hidden.
- **Engine choice**: Android models run in the emulator when the user wants real Android and it is set up; everything else (iPhones, iPads, and Android models with the switch on Preview) is the layout preview. The drawn test screen remains for screenshots, tests and PCs where the built-in browser cannot start.
- Pane: an address box and Reload under the toolbar, the Android / Preview switch, rotation and unfolding, and a status line that says "Layout preview, not a real Apple device" (or "not a real phone").
- Run on a preview starts a web project's dev server and shows its address in the preview; other project kinds are refused with a sentence saying to pick an Android model.
- Agents: `mobile_ui` lists what can be read or pressed on the page (passwords never read), `mobile_screenshot`, taps, swipes, typing and keys work as on Android, and `mobile_app open` shows an address.

Seen working (`BHIPPI_SMOKE_SHOW=pane-mobile-preview-<model>[-landscape]`): the page reported 393 × 852 at 3× with touch and an iPhone browser name on iPhone 15, 844 × 390 turned on iPhone 14, 820 × 1180 at 2× on iPad Air 11 and 411 × 914 at 2.625× on Pixel 8, and its header and tab bar kept clear of the island and the swipe bar (safe areas applied).

Not built or not proven: compare mode (two or three models side by side); the detected dev-server addresses offered in the address box; pinch and wheel scrolling; the explainer behind "not a real iPhone". Not checked: clicking and scrolling with a real mouse, a real dev server reloading on save inside the preview, and its CPU use while a page animates. It is this PC's browser engine, so Safari's own behaviour is not reproduced.

Original scope:
- Device metrics, touch, user agent and safe areas on a browser tab; address bar fed by detected dev addresses; reload; compare mode.
- "Layout preview. Not a real iPhone." line and its explainer.
- **Done when**: a local web app shows at iPhone, Pixel and iPad sizes side by side, responds to touch, and reloads on save.

### M4. Setup and toolchain — CORE BUILT 2026-12-09

Built:
- `crates/bhippi-mobile/src/toolchain.rs`: four items (platform tools, emulator, system image, Java 17). It reads Google's index (`repository2-3.xml`, `sys-img/google_apis/sys-img2-3.xml`) and Adoptium's, picks the newest **stable** release for this PC, downloads with resume (a `.part` file and a `Range` request), checks the published SHA-1 or SHA-256, unpacks into a scratch folder and moves the result into place (the old copy is moved aside first and put back on failure). A download that fails its check is deleted. A finished download from before is reused if it still checks out. Java is only accepted from Adoptium's own release host.
- `Setup`: installs a list of packages on a thread, with per-item progress, cancel, and what was downloaded kept for next time.
- The folder: where Android already is, else the `mobile.home` setting, else `BhippiMobile` on the fixed drive with the most free space.
- Fast-emulation check through the emulator's own `-accel-check`.
- Pane: a setup view (the "Set up Android" button when Android is missing, a gear when it is there) with a row per item (Installed / Missing and size / Downloading % / Checking / Unpacking), a Fast emulation row with plain steps for the Windows feature, the total download and folder, Install, Cancel, and **Copy prompt for an AI**.
- **Licence**: Install shows Google's licence text, fetched from Google's index, with "Accept and install". Acceptance is saved (`mobile.license_accepted`) only by that press. `mobile_setup install` refuses Android packages until then and tells the agent only the user can accept. Java (not Google's) needs no acceptance.
- The prompt is written from what is really missing: the folder, the items and their keys, the `mobile_setup` tool, not to download by hand or touch the PATH, the licence left to the user, and the admin steps for fast emulation when it is off.
- `mobile_setup` tool (status, install an item). Status never asks; install shows the approval card.
- Settings › Mobile: the state in a sentence, fast emulation, the folder, "Real Android in the Mobile pane", "Phone tools for agents". Also in `app_navigate`'s list of pages.
- After a first install finishes, the pane finds Android and switches to it without a restart.

Checked for real on 2026-12-09 (`cargo run -p bhippi-mobile --example setup_probe -- <folder> [items]`):

| Case | Result |
|---|---|
| Asking both vendors | 1.1 s; platform tools 37.0.3 (8 MB), emulator 37.3.10 (435 MB), system image API 36 r7 (1.8 GB), Java 17.0.21.1+2 (182 MB); 2.4 GB together |
| Java 17 into `D:\BhippiMobile\jdk` | downloaded, checked and unpacked in 23 s; `java -version` answers |
| Platform tools and emulator into a throwaway folder, from the files downloaded in M0 | found, checked, unpacked in 25 s; `adb version` answers; folder removed after |
| Tests with a local server | resume sends only the missing part; a wrong checksum deletes the file and unpacks nothing; cancel and an unreachable server fail with words |

Not built or not proven:
- **A full first-time Android install through the pane's Install button** has not been run end to end (the 1.8 GB system image was not downloaded again); each part of it was run as listed above.
- **Android platform and build tools** are not setup items yet, so native Android, React Native, Flutter and Capacitor builds still cannot be tried even with Java. Gradle's plugin would fetch them itself if the SDK's `licenses` folder recorded the acceptance; writing that record was left out because the hash it needs could not be confirmed.
- "Ask a chat to do this" (start a chat with the prompt) is not built; Copy prompt is.
- Changing the folder from Settings, an existing Android Studio SDK offered for reuse, the "Preview only" level, Flutter, and updating installed items when newer releases appear.
- Not checked by eye: pressing Install, Accept and Cancel with a real mouse.

Original scope:
- `toolchain.rs`: find existing tools, read the download index, download with resume, verify checksums, unpack, record versions.
- Checklist UI in the pane and in Settings; licence screen; size estimate; cancel and resume.
- Generated setup prompt with "Ask a chat to do this" and "Copy prompt"; `mobile_setup` tool.
- Hypervisor check with plain steps for the admin part.
- **Done when**: on this PC, starting from nothing, Full Android setup finishes with only the licence press and the Windows feature step done by hand; a corrupted download is caught; quitting mid-way resumes.

### M5 and M6. Emulator lifecycle and live screen — CORE BUILT 2026-12-09

Built in `crates/bhippi-mobile/src/emulator/` (`sdk.rs`, `process.rs`, `session.rs`, `mod.rs`, 5 tests) and wired into the pane:
- **Finding Android**: `Sdk::discover` looks in the `mobile.home` setting, then for a `BhippiMobile` folder at the top of any drive. The newest installed system image is used.
- **Virtual devices** are made from the catalogue model on first start (`bhippi_<id>`, the model's pixels and density, 4 cores, 4 GB, CPU-drawn graphics) and never overwritten afterwards.
- **Start**: hidden, no sound, control port on 127.0.0.1 with `-grpc-use-token`. **The token goes in an `authorization: Bearer <token>` header** (the open question from 18.3, now proven). Token and port are read from the emulator's own note in `%TEMP%vd
unning`.
- **No leftovers**: the launcher is started paused, put in a Windows job object set to end its processes when Bhippi ends, then let go, so the emulator and its helpers cannot outlive Bhippi even after a crash. Checked after every run: no emulator, qemu or netsimd process remained.
- **Stop** asks Android to shut down (it saves its state), waits up to 45 s, then ends it. Quitting Bhippi waits up to 15 s for that.
- **Live screen**: frames are asked for at the size the pane shows them, converted off the UI thread, newest wins. The stream stops while the pane is hidden and a new size is only asked for once the pane has held it for 150 ms.
- **Input**: mouse as one finger, Back and Home buttons. Recents, volume, power, Enter and typed text are mapped but not yet reachable from the pane.
- **Pane**: an Android / Test switch in the toolbar (shown when Android is set up and the model is an Android one; saved as `mobile.engine`), Start Android, "Starting Android…", "Saving the device's state…", and a plain message with Start again when it fails. The status line names the engine.

Measured on this PC through the real code (`cargo run -p bhippi-mobile --example emu_probe`):

| Case | Result |
|---|---|
| First start of a new device | 95 s to the home screen |
| Later starts (state saved by a normal stop) | 4 to 6 s |
| Start after a forced end (no saved state) | 47 s, works |
| Normal stop | 2.5 to 12 s |
| Swipe on the home screen | opened the app list; about 30 frames in 2.3 s at half size |
| Home button | returned to the home screen |
| In the app (smoke mode `pane-mobile-android`) | "Starting Android…", then the live Pixel 8 home screen in the pane |

Not built yet from M5 and M6: turning and unfolding the emulator (the pane hides those buttons for Android), idle stop, wipe, a restart button, starting from Settings; foldable models run with their main screen only. Not checked by eye: clicking the Android screen with a real mouse inside Bhippi (the same input path was exercised by the probe).

Leftover from M0: the hand-made `Pixel8` device in the `avd` folder of `D:\BhippiMobile` (5.6 GB) is no longer used; the engine made its own `bhippi_pixel_8`.

Original scope of M5:
- Create devices from the catalogue; start headless with limits; snapshot quick boot; stop on quit; idle stop; crash detection; restart; wipe.
- States from 4.2 (off, starting, running, lost).
- **Done when**: Start to home screen takes seconds on second launch, no emulator process is ever left behind after quitting Bhippi, and killing the emulator by hand is reported cleanly.

### M6. Live screen
- Frame stream into the pane at pane size; pause when hidden or popped-out window is minimised; rotation and fold changes follow the device.
- **Done when**: scrolling a list on the device looks smooth, and CPU use is near zero when the screen is still or the pane is hidden.

### M7. Input
- Tap, swipe, wheel, pinch, typing, keys, hardware buttons, clipboard paste, file drop.
- **Done when**: a person can use the device with mouse and keyboard without thinking about it; coordinate tests pass for all rotations and zooms.

### M8. Build and run — CORE BUILT 2026-12-09

Built:
- `crates/bhippi-mobile/src/project.rs`: `detect` reads a folder and says Expo, React Native, Flutter, Capacitor, Android (Gradle) or Web app, which package manager it uses (npm, pnpm, yarn, bun), whether its packages are installed, and the commands that put it on the phone. The frameworks' own tools do the building and installing; Bhippi starts them aimed at its device (`ANDROID_SERIAL`, `ANDROID_HOME`, adb on the path).
- `run.rs`: `Run` executes those steps hidden, keeps the last 400 lines of output with colour codes removed, and knows when the app is up. For a web project it finds the dev server's address in the output, forwards that port to the phone and opens it in the phone's browser. Each command has its own job-object guard, so stopping a run ends the dev server and everything it started.
- `app/src/mobile.rs`: `run_begin`, `run_stop`, `run_view`, and plain messages when Node, Java or Flutter is missing or the folder is not a mobile project.
- `mobile_run` tool (start, stop, status). Start waits up to four minutes and answers with the state and the error lines, or the newest lines. Status never asks; start and stop count as acting.
- Pane: a Run button (shown when Android is running) that builds the project of the chat in front, a run state in the status line ("Web app: running"), and the output in a drawer that opens on Run and toggles by clicking the state.

Checked on the real emulator (`cargo run -p bhippi-mobile --example run_probe -- <folder>`): a small web project went `npm install` → `npm run dev` → address found → opened on the phone in 4 to 7 seconds; stopping ended the dev server; nothing was left running.

Differences from the plan as first written, and what is not built:
- Commands run hidden with their output in the pane's drawer, not in Terminal tabs. Terminal tabs, the Problems feed and the Tasks list are not wired.
- Chrome on the emulator shows its own welcome and terms screen the first time. Bhippi does not skip it, because that would accept Chrome's terms for the user; the user gets past it once per device, and `mobile_run` says so.
- **Expo, tried for real on 2026-12-09** with a fresh `create-expo-app` project (Expo 58): `npm install` 32 s, then Expo fetched and installed Expo Go on the emulator and the app's first screen showed; later runs are ready in about 15 s; an edit saved to `App.js` showed on the phone within seconds. Three fixes came out of it: `CI` is no longer set for the commands (Expo turns reload off when it is), "ready" for Expo means the first bundle reached the phone ("Android Bundled"), and Expo Go is closed before a run so it does not keep showing an earlier run's code. Expo prints "This computer is not authorized for developing on <device>"; it is a warning and the run works.
- **Not tried yet**: React Native, Flutter, Capacitor and native Android. Their commands are covered by tests, but none has been run for real; they need Java 17 (and Flutter), which are not on this PC and belong to setup (M4).
- Not built: Reload (frameworks reload on save by themselves), per-project ports, "Mobile app" in New Project, fetching Java, build tools and Flutter.

Original scope:
- Project detection; Run, Reload, Stop for each project type; terminal tabs; status line; Problems feed; ports; Java and build tools fetched on first need; Flutter fetched only for Flutter projects.
- "Mobile app" in New Project.
- **Done when**: a new Expo project, a new Flutter project and a new native Android project each go from created to running on the device with one press, and a save reloads where the framework supports it.

### M9. Apps and logs
- Apps tab; install by drop; launch, stop, clear, uninstall, deep link.
- Logs tab: app-only filter, levels, search, crash grouping, "Fix this in chat", "Send screen to chat".
- **Done when**: a forced crash shows a readable crash card and one press puts it in a chat with the right lines.

### M10. Agent tools — CORE BUILT 2026-12-09

Built:
- `crates/bhippi-mcp/src/mobile.rs`: `MobileOps` and `MobileTools`, ten tools: `mobile_status`, `mobile_device` (start, stop, select a model), `mobile_screenshot`, `mobile_ui`, `mobile_tap`, `mobile_swipe`, `mobile_type`, `mobile_key`, `mobile_app` (install, launch, stop, clear, uninstall, open a link, list), `mobile_logs`. Their descriptions cost under 900 tokens together (tested).
- `app/src/mobile.rs`: `Mobile`, the one phone the pane and the tools share. Nothing slow runs while it is locked, so an agent reading the screen does not freeze the pane.
- `crates/bhippi-mobile`: `adb.rs` (apps, logs, typing, the screen dump), `ui.rs` (the dump cut down to one line per element with a ref and a point), screenshots on every engine.
- **One coordinate space**: screenshots are scaled so the long side is at most 1200 pixels, and `mobile_ui` points and all tool inputs use those same pixels.
- **Asking**: looking (`status`, `ui`, `screenshot`, `logs`, listing apps) never asks. The first action in a chat shows an approval card (kind `mobile`); "once" lasts while the chat keeps acting (10 minutes idle ends it); Bypass chats are not asked.
- **When chats get the tools**: from the start, for every provider (owner, 2026-12-28), unless `mobile.agent_tools` is "off". Projects that are phone apps list them; every other chat reaches them through `more_tools`. `mobile_screenshot` is only listed for models that can see images.
- The pane's status line says "<chat> is using the phone" for a few seconds after each agent action, and follows a model change made by an agent.
- Passwords typed into password boxes are never included in `mobile_ui`. Screen text and pictures are marked as untrusted content. App ids and typed text are checked and quoted so they cannot run commands on the device.

Checked on the real emulator (`emu_probe`): screen as text (16 elements on the home screen; 4.6 s the first time because adb's server starts, about a second after), screenshot 540 × 1200 in 0.03 to 0.15 s, launching Settings, typing "dark theme" into its search box and reading it back, logs, stopping the app, and a plain message for an app that is not installed. adb's background server is started under the same job-object guard and was gone after every run.

Not built yet from M10 and M11: `mobile_run` (build and run the project; that is M8) and `mobile_setup` (M4); the glow, the pill with Stop, tap ripples for agent taps, the user taking over by touching the screen, one-chat-at-a-time, stricter rules for real devices, and "always ask" for installs from outside the project. Typing on Android is plain ASCII only (Android's `input` command). No Settings switch for the tools yet (the setting exists). Not yet tried from a real chat: the tools were exercised through their own tests, the shared controller's tests on the test phone, and the probe on real Android, but no agent CLI has called them end to end.

Original scope:
- `MobileTools` with all twelve tools; UI tree from the device's accessibility data with stable refs; token-cost check; vision gating; standing guidance.
- **Done when**: with the fake agent and with one real CLI, a chat can build, run, find a button by text, tap it, read the result and read logs, without a screenshot.

### M11. Shared control and safety
- Approval kind, glow, pill with Stop, tap ripples, chat step records, take-over on user touch, Allow again, one controller at a time, real-device strict rules, always-ask actions.
- **Done when**: touching the frame mid-task stops the agent within one action, and every rule in 8.2 has a test.

### M12. Device controls
- Device tab and `mobile_device` fields from section 9; per-project memory; greyed rows on the preview engine.
- **Done when**: each control visibly changes the device and survives a restart.

### M13. Real devices
- USB and Wi-Fi Android devices in the picker; mirror stream with CPU video decoding; same input and tools; strict safety.
- Expo Go QR path for iPhone.
- **Done when**: a plugged-in Android phone can be used and driven like the emulator, and unplugging it is handled.

### M14. Capture and store assets
- Screenshot with or without frame; screen recording to a file (CPU encode); a "store screenshots" run that takes the same screens on a chosen set of devices, languages and light/dark.
- **Done when**: one press produces a folder of correctly sized images for a phone and a tablet.

### M15. Interconnections
- Everything in section 11 not already done: `/mobile` commands, `@screen`, Orchestrator state and navigation, handoff notes, worktree labels, rewind prompt, voice phrases, palette entries, Phone mode status line.
- **Done when**: each row of the table in section 11 can be shown working.

### M16. Release builds (first round)
- Signing key creation and safe storage; release build; install the release build on the device; a checklist for store upload. Cloud iOS builds through the user's own accounts, with the steps only they can do listed.

### M17. Polish, speed, tests, docs
- Reduced motion; keyboard reach for every control; high-contrast check; empty and error wording pass.
- Budgets: pane open to first frame under 1 s with the device running; touch to visible reaction under 100 ms; hidden pane under 1 percent CPU; no growth in memory over an hour.
- Tests: catalogue, coordinate mapping, toolchain with a fake download server, lifecycle with a fake emulator process, tools against `FakeDevice`, approvals, settings rows, smoke screens for every state.
- USER-GUIDE.md chapter; HANDOFF.md notes; PLAN.md §1 exception and §7 phase rows; QA pass on this PC from a clean setup.

Suggested order of value if time is short: M0 → M1 → M2 → M3 (useful with no download) → M4 → M5 → M6 → M7 → M8 → M10 → M11 (the full "AI builds and tests on a phone" loop) → M13 and M16 (real phones and release builds, both in the first round) → the rest.

---

## 15. Risks

| Risk | What we do |
|---|---|
| GPUI cannot paint video smoothly | M0 measures it; fallback is the browser's child-window method, at the cost of pop-out |
| Emulator too heavy with CPU graphics | Lower frame rate and resolution by zoom; graphics card is an opt-in setting with the power warning |
| Windows feature needs admin and a restart | Plain steps and a generated prompt; the slow no-acceleration mode is never offered silently |
| Download index or emulator flags change | All vendor specifics in one module with a version check; setup reports "this version is not known yet" instead of guessing |
| People think the iPhone preview is an iPhone | The line under the frame, the picker label, and the standing guidance to agents |
| Tool descriptions bloat every chat | Twelve short tools, listed only when Mobile is on; cost checked by `budget.rs` |
| Agent does damage on a real phone | Strict rules in 8.2, default off for real devices until the user turns it on |
| Disk fills up | Sizes shown before download; one folder; Remove downloads; old system images listed with sizes |
| Two sessions edit the same shared file | Section 2: one early small commit for shared files, everything else in new files |

---

## 16. Out of scope now

- A real iOS simulator on Windows (not possible).
- Wear, TV and car devices.
- Live stream of the device to the Phone mode web app.
- Cloud device farms.
- Performance profilers and layout inspectors beyond the UI tree (a later "Inspect" tab).
- Publishing to the stores from inside Bhippi.

---

## 17. Decisions needed from the user before M1

1. ~~Agree that the Android emulator is an allowed outside program, like WebView2 (section 0, point 3).~~ **Decided 2026-12-09: yes, allowed.**
2. ~~Where the SDK folder lives.~~ **Decided 2026-12-09: on D: (`D:\BhippiMobile`).**
3. ~~Which framework "New mobile app" recommends first.~~ **Decided 2026-12-09: Expo first** (Node is already installed and it also reaches a real iPhone through Expo Go). Flutter, native Android and web app stay as the other choices.
4. ~~Whether real-device support (M13) and release builds (M16) are wanted in the first round or later.~~ **Decided 2026-12-09: both are in the first round.** They are still built after the emulator loop (M5–M11), because they reuse its pane, input and tools.

All four decisions are settled. The only thing building waits for is the other session's commit (section 2).

---

## 18. M0 results (measured on this PC, 2026-12-09)

PC: Ryzen 9 5950X (32 threads), 32 GB RAM, Windows 11. Emulator 37.3.10, platform tools 37.0.3, Android 16 (API 36) Google APIs x86-64 image, all from Google's stable channel. Everything below ran with graphics on the CPU; the graphics card was not used by the emulator.

### 18.1 Painting a live screen in GPUI — works, decided

Test: `crates/bhippi-ui/examples/video_spike.rs` (not product code). A 1080 × 2400 picture replaced every frame by a new `RenderImage`, painted with `Window::paint_image` with rounded corners, the old texture freed with `Window::drop_image` on the next render. Debug build, 40 s each.

| Target | Painted | CPU | Memory |
|---|---|---|---|
| 30 per second | 30.0 per second | 12–15 % of one core (0.4 % of the PC) | flat, 107–117 MB |
| 60 per second | 59.8 per second | 22–27 % of one core (0.8 % of the PC) | flat, 91–101 MB |

**Decision: paint frames as GPUI images.** No child window, so the pane can pop out and dialogs draw over it normally. Freeing the old texture each frame is required and is enough; memory did not grow. Not measured: graphics-card load of the upload (10 MB per frame at full size), and a run longer than 40 s; M6 repeats this for an hour with the real stream. Sending half-size frames (see 18.3) cuts the upload by four.

### 18.2 Emulator on this PC — works without any admin step

- `emulator -accel-check`: "WHPX(10.0.26300) is installed and usable." **The Windows Hypervisor Platform step is not needed on this PC.** The checklist must still check it on others. (Asking Windows about the feature directly needs admin; asking the emulator does not, so setup uses the emulator's check.)
- No Java was needed. The three packages were fetched as plain zip files from the index (`repository2-3.xml` and `sys-img/google_apis/sys-img2-3.xml`), SHA-1 checked against the index, and unpacked into `sdk\platform-tools`, `sdk\emulator`, `sdk\system-images\android-36\google_apis\x86_64`. An empty `sdk\platforms` folder was added. The device was made by writing `avd\Pixel8.ini` and `avd\Pixel8.avd\config.ini` by hand. So **M4 and M5 need neither `sdkmanager` nor `avdmanager`, and Java moves to M8** (only building needs it).
- Download sizes: platform tools 8 MB, emulator 457 MB, system image 1.9 GB. On disk: SDK 5.4 GB, the device 5.6 GB after first boot, downloads 2.2 GB (can be deleted after unpacking). The plan's "4–8 GB" per image was right.
- Start flags that worked: `-avd Pixel8 -no-window -no-audio -no-boot-anim -no-metrics -gpu swiftshader_indirect -cores 4 -memory 4096 -grpc <port> -grpc-use-token -port <port>`, with `ANDROID_SDK_ROOT` and `ANDROID_AVD_HOME` set for that process only.
- **First boot ever: 74 s.** Restart from a saved snapshot: **18 s** until Android reports ready. Saving the snapshot took 20 s as seen from adb. The plan said "seconds" for a quick boot; the honest number here is about 18, so the Starting state needs a real progress line, and "keep running when the pane is closed" matters more than expected.
- Idle after settling: about 19 % of one core, 5.3 GB of memory in use by the emulator process (the 4 GB given to Android plus overhead). Right after the first boot it used 4.7 cores for a while (Android's first-run work). A second small process (`netsimd`, the radio simulator) used 45 % of one core at that time; M5 should check whether it can be turned off.
- Stop: `adb emu kill` ended the emulator within 8 s. The emulator leaves a small helper (`emulator -kill <pid> -sleep 20`) for about 20 s as its own safety net; that is expected, not a leak. M5's "no process left behind" check must allow for it.

### 18.3 Frames and touches from Rust — works, decided

Test: a small Rust program (tonic + prost, source kept in `D:\BhippiMobile\spikes\grpc_spike`) using the emulator's own interface file `sdk\emulator\lib\emulator_controller.proto`.

| Case | Result |
|---|---|
| Still screen | 1 frame, then nothing. Frames only come when the screen changes, which is what we want for idle CPU |
| Swiping, half size (540 × 1200) | 44.6 frames per second averaged over swipes and pauses; first frame after 2 ms |
| Swiping, full size (1080 × 2400) | 24–26 per second, longest gap 75 ms, about 250 MB per second of raw pixels |
| Touch | `sendTouch` drags scrolled the Settings screen; coordinates are device pixels, pressure 0 lifts the finger |

- **Decision: the emulator control stream (raw RGBA frames, no video decoding) for the emulator engine.** Ask for frames at the size the pane shows, not full size: it is faster and four times less data. Asking for a size needs **both** width and height; width alone is ignored.
- Frames arrive as RGBA and GPUI wants BGRA, so each frame needs one channel swap (cheap; done off the UI thread).
- **Safety finding:** started with plain `-grpc <port>`, the control port listened on every network interface with no password. With `-grpc-use-token` it listened on 127.0.0.1 only and refused calls without the token. **Bhippi must always pass `-grpc-use-token`.** The token and port are written to `%LOCALAPPDATA%\Temp\avd\running\pid_<pid>.ini` (`grpc.token`, `grpc.port`), which is how Bhippi finds them. Not yet proven: the exact header a client sends the token in; the first task of M5.
- New dependencies this brings to `bhippi-mobile`: `tonic` and `prost`, and a build-time protobuf compiler (`protoc-bin-vendored` worked, no system install). Tokio is already in the workspace. The spike built in under a minute.

### 18.4 Licence

The index marks all three packages with Google's "android-sdk-license" (the Android SDK License Agreement, a contract between the user and Google). The files download without any click-through, so Bhippi must show that text and get the user's Accept before it downloads, as section 6 says. For M0 the user approved the download in chat; the full text is inside `repository2-3.xml` and should be read.

### 18.5 Changes to the plan from M0

1. Painting: GPUI images, settled. Pop-out stays in scope.
2. Frames: control stream at pane size, settled. Real devices still need the mirror stream (M13).
3. Java leaves M4; `sdkmanager` and `avdmanager` are not used at all.
4. Always `-grpc-use-token`; add a test that the control port is not reachable from another machine.
5. Quick boot is about 18 s here, not a few seconds: design the Starting state for it and default "keep the device running while Bhippi is open" to on.
6. Look at turning off the radio simulator, and at a smaller memory setting (3 GB) as the default, in M5.


---

## 19. Round of 2026-12-09, evening

**Native Android builds.** Setup has two more items, the Android platform and the build tools (installed for real: platform API 36, build tools 37.0.0, 34 s). A hand-made Gradle project went through Run: built in 67 s, installed, opened, and its text was read back from the screen. One fix came out of it: the project's own `gradlew.bat` is started as `.\gradlew.bat`. Pressing Accept on Google's licence now also writes the record Android's build tools look for (`sdk\licenses\android-sdk-license`), so they can fetch a version a project asks for; that file's contents are a best guess and have not been proven against Gradle.

**Agent control (M11).** One chat at a time (a second is told who has the phone). While a chat acts: a green glow round the device, a pill "<chat> is using this device" with Stop, and a ring where it touches. Touching the phone, or Stop, takes it from the chat: its next action is refused with "the user took over" until Hand back is pressed. Looking is always allowed. Tested on the test phone.

**Pane layout.** Details on top (device, engine switch, setup, one line of facts and the run state); the device in the middle; all controls in one row under it with their own icons: Back, Home, Recent apps, Rotate, Fold, Zoom, Screenshot, Record, Apps and logs, Run, Power. Power turns the device fully off (the emulator shuts down and saves) and on.

**Screenshot and recording.** Screenshot takes the screen at full size. Record makes a video on real Android (Android's own recorder, left running on the phone and stopped cleanly: a 1.4 MB MP4 came back from the emulator) and an animated GIF on the preview and test engines (tested). Both end in a normal Save dialog, starting in the folder used last time; nothing is saved unless a place is chosen.

**Apps and logs.** A drawer under the phone lists installed apps with Open, Stop and Uninstall, and shows the recent log.

**Turning the emulator.** Rotate now works on real Android (the phone is turned as if by hand and auto-rotate switched on). In Settings the frames, screenshot and screen text came back 2400 wide. The launcher's home screen itself does not turn, as on a real phone.

**The user's own phone.** `usb.rs`: a connected Android phone is mirrored through adb alone (a picture or two a second; taps, swipes, keys and typing go back). The picker lists attached phones under "Your phones". The user's phone (CPH2467, 1080 × 2400) was found, connected in 1.2 s and mirrored; nothing was tapped on it. Agents see an attached phone in `mobile_status` and switch to it with `mobile_device select` and model "phone"; on a real phone every action asks the user, each time, with no "always".

**Release builds.** `mobile_run` with action `release` builds the store file: `bundleRelease` for native, React Native and Capacitor, `flutter build appbundle`, `npm run build` for web; Expo is told to use EAS with the user's account. The answer names the file and says it is unsigned unless the project sets up signing. Covered by tests of the commands; no release build has been run.

**Still open**
- Not run for real: React Native, Flutter (not installed) and Capacitor projects; a release build; the agent tools from a real chat; the tools on the user's own phone; a full first-time Android install through the Install button.
- Not built: "Mobile app" in New Project; side-by-side compare; faster mirroring of a real phone (it is slow by design for now); wireless pairing; unfolding on the emulator; the Problems feed and Terminal tabs for run output; "Ask a chat to do this" for setup; changing the Android folder in Settings.
- Cannot be done on this PC: any real iPhone or iPad run (needs a Mac); signing a release (needs the user's own key).
- Not checked by hand: everything clicked with a real mouse in the running app, including Save dialogs, recording from the pane and the taskbar fix.

---

## 20. Round of 2026-12-09, night

**Run, for every project kind, tried for real on the emulator**

| Kind | Result |
|---|---|
| Web | Works (4 to 7 s). |
| Expo | Works, reload on save included. |
| Native Android | Works: built in 67 s, installed, opened. Also on the user's own phone (25 s), then removed again. |
| Capacitor | Works with Capacitor 6. The newest Capacitor needs Node 24 (this PC has 22); Run reports that in Capacitor's own words. |
| Flutter | Works (Flutter 3.50.2 installed by setup; first build about 9 minutes). |
| React Native | Works (React Native 0.88): the bundler starts first and keeps running, then the app is built (2 min 13 s the first time), installed and opened, and it loads its code from the bundler. The project must sit in a short folder path: from a deep one the native build hits Windows' 260-character limit, and Run now says so. |
| Release build | Works for native Android: `app-release.aab` in 39 s. |

**Fetch what a project asks for.** Real projects name older Android versions than the newest one setup installs. When a build stops for want of an Android part (a platform, build tools, the NDK, CMake), Run reads which from the build's output, fetches it from Google (only if the user has accepted Google's licence in setup), and tries again, up to three times. Seen working twice: Capacitor asked for platform 34 and build tools 34.0.0, Flutter for build tools 36.0.0.

**Parts Android's tools recognise.** Every Android part Bhippi installs now gets the `package.xml` Android's own tools look for, written from Google's index; without it a platform with a point version (`android-37.0`) was installed but not seen. Archives with no folder of their own (CMake) are handled. Seen working: React Native asked for platform 37.0 and CMake 3.22.1.

**Failures that say what to do.** A run that fails for a known reason says so in a sentence: a folder path too deep for Windows, a Node.js too old for the project's tools, a phone that refused the install, no room on the phone, the wrong Java.

**Servers before builds.** A step that keeps running (React Native's bundler) can come before the build it serves; it runs beside the later steps and ends with the run, and only the last step can report the app as up.

**Sound.** The emulator was started with `-no-audio`, so a video in the phone was silent. It now starts with sound on and plays through the PC's speakers (measured: the emulator's audio session shows a level while a ringtone plays). The microphone stays off.

**Flutter in setup.** An optional item with its own Install button (1.4 GB download from Google's storage, checksum verified); "Install" for everything else leaves it out.

**New Project.** The dialog offers Empty, Mobile app (Expo's own generator) and Web app (a starter written by Bhippi, nothing to install), and opens the Mobile pane.

**Compare.** In the layout preview, a button shows two more models beside the main one on the same address (view only).

**Agent tools, 13 now.** New: `mobile_wait` (until text is on screen, or gone), `mobile_tap` by the words on an element, `mobile_device set` for dark mode, text size and location, `mobile_key` notifications and quick_settings, `mobile_run release`. Text in any language is pasted on the emulator when it cannot be typed. A test drives the whole tool path (tool set, checks, shared phone, device) the way a chat would.

**Pane.** A strip beside the phone (lock, volume up and down, notifications, quick settings, dark mode) and a Live indicator. After the row was called cluttered it was cut to Live, Back, Home, Recent apps, Screenshot, Record, More and Power; Run moved up beside the device name; rotate, unfold, zoom, apps and logs, and compare are in the More menu.

**True screen shape on real Android.** The emulator's system image carries each Pixel's own settings (camera cut-out, corner radius, status-bar height). Bhippi now switches on the ones for the model being emulated and draws the camera hole and corners from what Android itself reports (`dumpsys display`), so the picture and what an app is told are the same. Checked on Pixel 8: hole centred at 540 × 66 px, radius 36 px, status bar 132 px, corners 104 px. Models without their own settings borrow a Pixel's with the same screen width when their camera is also centred (1080, 1280 and 1344 px wide); others (1440 px wide Samsung and OnePlus models, foldables' inner screens) run with a plain screen for now. A connected phone's own shape is read the same way.

**Still open**
- Not clicked with a real mouse in the running app: every button added today.
- A real phone is mirrored at a picture or two a second; smooth mirroring needs a streaming helper on the phone, which is not built. Wireless pairing is not built.
- The emulator shows a foldable's main screen only.
- The exact camera cut-out is only known for models whose settings ship in the Android image (Pixels); the layout preview and the test screen use the catalogue's estimates.
- Signing a release needs the user's own key; iPhone and iPad runs need a Mac.
