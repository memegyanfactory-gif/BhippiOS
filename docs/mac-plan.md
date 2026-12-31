# Bhippi on macOS — plan

**Status: PLAN ONLY. Bhippi runs on Windows only today. Nothing in this file is built yet.**
Written 2026-12-10. **Keep this file current:** whenever something major is built (on Windows or Mac), update §1, §10 and the change log in the same commit (rule M8).

If you are an AI on a Mac and someone asked you to "make Bhippi work on Mac", "build for iOS", or "do the game engine on Mac": read §0, then §1, then the phase you are in (§3.3). Companion plans: [`docs/game-engine-plan.md`](game-engine-plan.md), [`docs/mobile-dev-plan.md`](mobile-dev-plan.md), [`docs/ui-fixes-plan.md`](ui-fixes-plan.md).

Checkboxes show progress: `- [ ]` not done, `- [x]` done with evidence written after it.

---

## 0. Rules (binding)

- **M1** Do not break Windows. Every Mac change compiles and passes tests on Windows too. Platform code goes behind `#[cfg(target_os = "macos")]` / `#[cfg(windows)]` in small per-platform modules (`foo_win.rs`, `foo_mac.rs`), with one shared interface.
- **M2** One phase at a time (§3.3). Tick a box only with evidence (test name, command output, screenshot).
- **M3** Never invent APIs or crate versions. Check docs.rs, Apple docs, or `Cargo.lock`. Unsure → `[unverified]` + §12.
- **M4** 100% Rust stays the rule. Outside programs allowed as on Windows (system WebView, Android emulator, Xcode tools, iOS Simulator).
- **M5** Licences: same as the engine plan (no copyleft linked in).
- **M6** Before committing: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, smoke run (§9).
- **M7** Do not ask the user for their Apple ID password or certificates in chat. Signing happens in Xcode or Keychain Access by the user.
- **M8** Keep this file true: update §1 status, §10 register and §11 change log whenever something major lands.

---

## 1. What works where (keep current)

2026-12-29 launch splash (U50, new look; windows as in U32): on Windows the splash is a window and thread of its own, up before the
2026-12-29, 0.1.45: open models on this PC (llama.cpp, Windows Vulkan build) and the video editor's drawing on the
graphics card are in `main`, tried on Windows only. None of it was run on macOS [unverified].
2026-12-23 launch splash (U32): on Windows the splash is a window and thread of its own, up before the
start-up's work. On macOS there is none yet: the app opens without a splash [unverified on a Mac].

2026-12-21 merge and audit: the screener in tool-output spill with `screen_file`, the harder
HarnessBench tasks, the model editor follow-ups (G4.27) and rig posing (G5.1, G5.2) are merged;
inline-code file names are chat links, clicked live on Windows; Left and Right fold the Content
browser's folder tree; the Game pane's picture takes its new size after a layout change by a key
(F11). All 2,771 workspace tests pass on Windows. None of it was run on macOS [unverified].
Delete chat from the side panel (ui-fixes U29) uses no platform API; not run on macOS [unverified].
Compaction only when the model's own window is full (ui-fixes U37.4, before that 120k in U24.5) reads the account folder the same way on macOS; not run there [unverified].
Phone mode chat reliability (phone-mode-plan §14: newest-turns loading, retry and end states, reconnect) is Rust plus the web app, no platform API; tested on Windows and in headless Chrome only, not on macOS or a real phone [unverified].

2026-12-21 chat reliability follow-up: Windows unit tests cover peer and child messaging,
provider handoff context, late error retrieval and file link parsing. Live click checks
and macOS behavior remain [unverified]. See the failure log in `docs/harness-plan.md`.
The `video_frames` MCP tool passed Windows tests with a generated AVI and FFmpeg.
Mac needs FFmpeg on the app's PATH and a client that accepts MCP images [unverified].
Orchestrator submission and disconnected-worker recovery passed Windows core tests with
a scripted provider. The macOS bar and provider steering are [unverified].

Open Models uses OpenCode ACP with the shared MCP bridge. CPU and optional hybrid llama.cpp require an installed runtime. Mac launch and Metal acceleration [unverified]. Models load when picked and are ejected when left; the context follows the free graphics memory, read with `nvidia-smi`, so on a Mac it uses the normal size [unverified]. LM Studio, Ollama and added addresses go through the same relay (`docs/local-models-plan.md`).

Editor navigation and surface relief use portable Rust. The Windows-only CUDA driver probe is isolated under spikes/render/examples and adds no app dependency. Mac verification is pending.

Beacon Reach (2026-12-17) has Windows viewport and CPU renders in the comparison workflow under tools/coast. macOS rendering is [unverified].

| Area | Windows | macOS |
|---|---|---|
| Media tools for every agent: pictures, drawing, poses, cut-outs, tracking, camera, sound (docs/media-tools-plan.md, 2026-12-27) | Accuracy tests of `bhippi-media` and `bhippi-draw`, and the same tool calls from a Claude and a Codex stand-in, passed | [unverified] Portable Rust, drawn on the CPU; film needs FFmpeg on the app's PATH. Run `cargo test -p bhippi-media -p bhippi-draw -p bhippi-mcp` on a Mac |
| Live chat widgets: timer, table, checklist (docs/chat-widgets-plan.md, 2026-12-21) | Protocol, store, core and MCP tests, smoke `widgets_check`, desktop smoke screens and a phone-sized headless Chrome check passed | [unverified] Portable Rust, GPUI and the phone web app; check the timer's redraw and card clicks on Mac |
| Smart pet: speech bubbles, message ledges, petting, learning (docs/pets-plan.md, 2026-12-21) | Pet engine tests (86), app pet tests, `pet_shots` frames | [unverified] The engine, speech and learning are portable Rust; keep-on-top and the overlay are Windows-only (the Mac overlay is not built) |
| Harness H1 (retry, fallback, watchdog, loops, lenient MCP arguments, sign-in card, cut-off turns) | Core fake-agent tests passed 2026-12-18; chat cards seen in the `harness-notices` smoke screen | [unverified] Portable Rust and tokio timers only; run `cargo test -p bhippi-core --test robust_fake` on a Mac |
| G4.1 Game pane selection, outlines and F framing | Renderer, player and coordinate tests passed. Smoke window inspected 2026-12-16 | [unverified] Check Metal R32Uint picking, Retina scaling and frame delivery |
| G4.2 Game pane move, rotate and scale | Parent transforms, cancellation, save conflicts and shortcuts checked 2026-12-16 | [unverified] Check dragging, keyboard focus and scene replacement |
| G4.3 transform history | Windows host tests and Game pane buttons and shortcuts checked 2026-12-16 | [unverified] Check Command+Z and Command+Shift+Z with viewport and text focus |
| G4.4 inspector | Engine, host and pane tests passed. Typing, mesh swap and undo checked in the smoke window 2026-12-16 | [unverified] Check text fields, Escape and focus changes |
| G4.5 to G4.10 scene tree, HUD editing, placing, Ask and prefabs | Player and pane tests passed. Every tool driven in the smoke window 2026-12-16 | [unverified] Check Command+D, Delete, dragging from Files and Library, and Retina HUD handles |
| Game editor refresh | GPUI folder picker, Daylight scene and toolbar | [unverified] Check the folder dialog, pop-out and Metal daylight rendering on Mac |
| Model editor follow-ups (2026-12-18): sharp edges split shading, paint carried through the modifier stack, bridge-loops twist, marking-menu list placement | Kernel (`carry.rs`), texture, game and UI tests passed on Windows | [unverified] Portable Rust and GPUI; check the Edges menu list beside the ring on a small Mac window |
| G4.26 modifier stack in the Model editor (2026-12-18) | Kernel, command and studio tests passed; panel built | [unverified] Check the Modifiers panel's value dragging and the cage-over-result drawing on Retina |
| G4.23 edge and vertex tools and edge marks | Kernel, command, texture and editor tests passed 2026-12-18; Edges menu and seam display looked at in the smoke window | [unverified] Portable Rust; check the target weld drag and the marking menu groups with a trackpad |
| G4.22 cutting tools (knife, loop cuts, multi-cut, bisect, slides) | Kernel and studio tests passed; knife cut driven by mouse in the smoke window 2026-12-18 | [unverified] Pure Rust kernel and GPUI; check K, Enter, Esc and Ctrl+click focus on Mac |
| G4.24/G4.25 model editor: soft selection, symmetry, snapping, typed values, point tools, choosing tools, hide (2026-12-18) | Kernel, studio and app tests passed; portable Rust, no platform code | [unverified] Check B + wheel, Alt+double click (Option), Ctrl+click (Command on Mac?) and Tab in the Game stage |
| G5.1 skeletons and weights | CPU geometry, GLB export, Model editor rig controls and weight colours | [unverified] Check joint placement, selection strokes, replay and export on Mac |
| G5.2 pose, IK/FK, constraints, shape keys, humanoid rig | CPU solver in `bhippi-geom` (`rig_pose`, `rig_ops`), model_run commands, morph targets in GLB, Pose group in the rig panel; tests passed on Windows | [unverified] Run `cargo test -p bhippi-geom rig_` and the shape-key GLB test on Mac |
| Eevee Plus contact shadows | Sun cascades and tiled spotlight shadows checked on Windows | [unverified] Check depth-array reads and comparisons on Metal |
| Bhippi Renderer glass, sized lights and traced glass shadows; Eevee Plus screen reflections and glass (2026-12-17) | Tests and comparison renders looked at on Windows | [unverified] Check the screen passes on Metal; the CPU renderer is portable Rust |
| G4.11 following changes on disk, G5.5a animated characters | Engine, player and Khronos sample tests passed. Fox seen walking in the smoke window 2026-12-16 | [unverified] Check the bone storage buffer and 16-bit joint attributes on Metal |
| CPU lighting prototype and CC0 model library | Probe and library tests passed 2026-12-16 | [unverified] |
| Project CLI launcher, compact activity and selected rail tile | Offline smoke inspected 2026-12-12 | [unverified] |
| App window, chat, agents, panes (GPUI) | Works | Not built (GPUI 0.2.2 has a macOS back end; port needed) |
| Inline chat previews and desktop turn ownership | Local MP4 decoding and turn lifecycle unit tests passed | FFmpeg discovery, audio, Finder and desktop input [unverified] |
| Terminal (`portable-pty`) | Works | Not built (crate is cross-platform; shell detection is Windows-only) |
| Browser pane (WebView2, DevTools automation) | Works | Not built — **biggest risk** (§3.2) |
| Mobile: Android emulator | Works | Not built (needs macOS SDK packages, arm64 images) |
| Mobile: iPhone/iPad | Layout preview only | **Real iOS Simulator and real iPhone possible** (§6) |
| Computer use | Works | Not built (needs Accessibility + Screen Recording) |
| Voice | Works | Not built |
| Orchestrator bubble, global hotkey | Works | Not built |
| Tray icon, notifications | Works | Not built (menu-bar item, notification center) |
| Updater, installer | Works | Not built (.app bundle, DMG) |
| First run: start screen, animated folder, intro tour (UI fixes U9) | Works | Not built (plain GPUI drawing, no Windows code; the sample project goes to the Projects folder, whose default `D:\Projects` is Windows-only) |
| Harness H4 (2026-12-18): tools listed by relevance with `more_tools`, guidance kept in the session, Claude's dynamic prompt sections moved out, big tool answers in a file, environment snapshot | Tests passed (fake agents, stub MCP measurement) | [unverified] Pure Rust in `bhippi-mcp`, `bhippi-core`, `bhippi-game`; the snapshot's PATH lookup checks `.exe/.cmd/.bat` on Windows and plain names elsewhere |
| Chat awareness (UI fixes U12): every chat's read-only `chat_list`, `chat_status`, `chat_result`, `app_state`; names in any case with did-you-mean; the standing "what is open" line | Works (fake agents and tests) | Not built (pure Rust in `bhippi-core` and `bhippi-mcp`, no Windows code) |
| Sidebar: two states, Full and Rail (UI fixes U10); any number of chat panels in balanced rows (U11); every panel movable, layout saved, New terminal in a project (U15) | Works | Not built (plain GPUI drawing, no Windows code) |
| Owner's fixes U18 (2026-12-11): project icon picker on the icon, Multi-chat any number of chats fitted to the screen and scrolling past it, composer pinned to the pane's bottom, Markdown Preview · Code in the Files editor, editor soft wrap by default, Game pane template grid | Works | Not built (plain GPUI drawing, no Windows code) |
| Picture viewer: every image and texture format in Files (UI fixes U14) | Built 2026-12-11, not yet tested (lead's combined pass): PNG/APNG, JPEG, GIF, WebP, BMP, ICO/CUR, TIFF, TGA, QOI, PNM, AVIF, HEIC, EXR, Radiance HDR, DDS, KTX/KTX2, Basis, `.bhdr`, SVG, PSD; decoded in a worker process in a job object (memory budget) | Not tried: the readers (`bhippi-formats::picture`) are pure Rust; the picture worker's memory limit is Windows-only (job object) and runs without a limit elsewhere [unverified on Mac] |
| Game engine | G1 nearly done: 3D viewer in the Files pane and the side view (glTF, OBJ, FBX, STL, PLY, 3MF, VOX, USD, Alembic, Blender; skins, blend shapes and animation; overlays; playback), import worker in a job object (memory budget), Settings › 3D & engine; G2 game runtime and HUD (text through swash with an embedded font) built on Windows; G3 node graphs (`bhippi-graph`, node editor in the Files pane) and asset tools for agents (`model_run`, `paint_run`, `asset_inspect`, `asset_render`, the asset gate, the asset library with its panel), Draw mode (`bhippi-draw`, `draw_run`, the Draw editor in the Files pane); the load governor (whole-PC limit, pacing, `game_perf`) and QA level 3; Model and Paint mode in the Game pane, baked light, asset review | Not tried: `bhippi-formats` and `bhippi-engine` are pure Rust + wgpu (Metal); the import worker's memory limit is Windows-only (job object) and runs without a limit elsewhere [unverified on Mac] |
| Blender bridge (`blender_run`, G3.26, 2026-12-16) | Asks on a card for every run, CPU only (unit test with a stand-in for Blender); held to the load limit on Windows | Not tried: finding Blender, and stopping a run that takes too long, are Windows-only today [unverified on Mac] |
| Harness H2 landing gates and H3 sub-chat tools (2026-12-18): checks after a turn (files named, plan boxes with evidence, claimed screenshots and test runs, optional `cargo check`), one follow-up, the pass/fail pill; working notes, fixed sub-chat reports, merge check, plain-search screener | Core and fake-agent tests passed on Windows | Not built (pure Rust in `bhippi-core`, `bhippi-git`, `bhippi-mcp`, `bhippi-ui`); battery reading for `cargo check` comes from `bhippi-governor` [unverified on Mac] |
| Reference pictures (`reference_image`, G3.39) and Poly Haven assets (`library_fetch`, G3.38), 2026-12-16 | Tool tested with a stand-in provider (Codex is the only maker); five assets fetched live | Not tried: no Windows code of their own; needs the Codex CLI to be found on the Mac [unverified] |
| HarnessBench (`bhippi-harness`, `cargo xtask harness-bench`/`harness-opt`, harness plan H0/H5.1/H6, 2026-12-18): per-turn metrics (Usage › Turns), dev and held-out task sets, raw traces, scores, optimiser runner; free mode on the fake agent | Works: fake-agent tests; real baseline with Claude Code 2.1.352 and Codex 0.178.0; harder dev set, hidden-test checks and `--recheck` (H0.8, 2026-12-19) | Not tried: finding the CLIs assumes npm's Windows layout (`claude.cmd`, native `claude.exe`, `node …/codex.js`); `BHIPPI_BENCH_CLAUDE`/`BHIPPI_BENCH_CODEX` override it [unverified on Mac] |
| Phone chat rendered with the desktop markdown parser, tasks card like the desktop (phone plan §15, 2026-12-21) | Windows: browser runs at 390×844, side-by-side screenshot | Pure Rust + web page: should work on Mac unchanged [unverified] |
| Orchestrator `app_action` with a Yes/No card before deleting a chat (orchestrator plan OS7, 2026-12-21) | Windows: unit tests, smoke screen `approval-delete-chat` | Shared UI and core code: should work on Mac [unverified] |
| QP, the quality pass (`docs/qp-plan.md`, 2026-12-26): engine in the core, button with moving squares (2026-12-27), menu, fresh reviewer | Windows: demo agent runs, unit tests, pictures of every state | Pure Rust in `bhippi-protocol`, `bhippi-core`, `bhippi-store`, `bhippi-ui`, no Windows code: should work on Mac unchanged; look at the squares on a Retina display, they sit on whole pixels of the screen (`bhippi-ui/src/pixels.rs`) [unverified] |
| Orchestrator `app_action` round 2: projects, settings, the Archived list, per-chat agent/model/mode, Mission Control, phone status and pairing (orchestrator plan OS8, 2026-12-21) | Windows: unit tests, smoke screen `approval-delete-archived` | Shared UI and core code: should work on Mac unchanged [unverified] |
| Voice cleanup: echo cancellation, noise suppression, voice-only barge-in, 0.8 s turns (`bhippi-voice/src/dsp`, 2026-12-21) | Windows: unit tests and synthetic clips (`voice_clips` example) | DSP is plain Rust; the speaker reference comes from the cpal callback, so it should work on Mac [unverified] |
| The 3D fleet (`crates/bhippi-vehicle`, `docs/vehicles/`, engine plan G3.48 to G3.49c, 2026-12-30): about 400 vehicles made from settings files; car paint, live wear, lamps, glare and moving parts in the engine; library shelves | Windows: fleet, engine and player tests; every piece looked at on its page | Pure Rust and WGSL, no Windows code: should work on Mac unchanged [unverified]; check the painted wear maps, the glare over lamps and the dents on Metal |
| Buildings, plants, roads, a world and the material library (`crates/bhippi-building`, `bhippi-plant`, `bhippi-material`, engine plan G3.50 to G3.55, 2026-12-30): pieces made from settings files, a world drawn from thousands of them, layered materials painted on the graphics card | Windows: unit tests; every piece and material looked at on its page | Pure Rust and WGSL; the materials' GLSL is turned into the card's own language by naga, so Metal should take it [unverified]. `docs/materials/photo.py` needs a ComfyUI, only to make new pictures |
| Finished models from the website and materials laid by hand (engine plan G3.55b, G3.56, 2026-12-31): list and downloads over HTTPS with a sum for each file, small models packed with meshopt opened by our own reader, a material dropped on a thing | Windows: tests of the reader, the downloads and the editor's command | [unverified] Portable Rust; downloads lie in the app's data folder (`models/`). Check the drop's marker on Retina |

---

## 2. What the Mac needs installed

Run each check; install what is missing. Bhippi's setup sheet should automate the checks later (phase P5).

| Item | Why | Check | Install |
|---|---|---|---|
| macOS 15 or newer (Apple Silicon preferred) | Current Xcode needs a recent macOS [unverified exact minimum: check Xcode release notes] | `sw_vers` | System Settings › Software Update |
| Xcode (full, from the App Store or developer.apple.com) | Metal shader compiler for GPUI, iOS SDK, Simulator, signing | `xcodebuild -version` | App Store; then `sudo xcode-select -s /Applications/Xcode.app` and `sudo xcodebuild -license accept` |
| iOS Simulator runtime | Running iOS apps | `xcrun simctl list runtimes` | `xcodebuild -downloadPlatform iOS` |
| Rust (rustup) | Building Bhippi | `rustc -V` | `curl https://sh.rustup.rs -sSf \| sh` |
| Rust targets | Mac, iOS, simulators | `rustup target list --installed` | `rustup target add aarch64-apple-darwin x86_64-apple-darwin aarch64-apple-ios aarch64-apple-ios-sim` |
| Homebrew | Tools below | `brew -v` | brew.sh |
| CMake, LLVM | whisper build (voice), some bindings | `cmake --version` | `brew install cmake llvm` |
| Git, GitHub CLI | Repo, releases | `git --version`, `gh --version` | `brew install git gh` |
| Node.js (only for user projects such as Expo/React Native) | Mobile project types | `node -v` | `brew install node` |
| CocoaPods (only for React Native/Flutter iOS projects that still use it) | iOS dependencies | `pod --version` | `brew install cocoapods` |
| Java 17, Android SDK, emulator | Android on Mac | — | Bhippi's own toolchain downloader (port in P4) |
| Agent CLIs (Claude Code, Codex, …) | Chats | `claude --version` etc. | their own installers |

---

## 3. Porting Bhippi to macOS

### 3.1 Per-area work (from the Windows-only code register, §10)

| Area / files | Windows today | macOS replacement | Phase |
|---|---|---|---|
| Single instance: `app/src/instance.rs` | named mutex + named pipe | lock file (`flock`) + Unix domain socket in `~/Library/Application Support/Bhippi` | P1 |
| Windows chrome: `app/src/shell.rs`, `app/src/splash/*` | HWND, DWM borders, iconic checks | GPUI's macOS window; native traffic lights; splash as a borderless window | P1 |
| Keychain: `bhippi-core` `keyring` feature `windows-native` | Credential Manager | add `apple-native` feature (Keychain) | P1 |
| Paths: many `APPDATA`/`LOCALAPPDATA`/`.exe` strings (58 files) | Windows paths | `dirs`-style helpers: `~/Library/Application Support/Bhippi`, `~/Library/Caches/Bhippi`, no `.exe` | P1 |
| Terminal shells: `bhippi-terminal/src/shells.rs`, `tabs.rs` | PowerShell, cmd, Git Bash | zsh (default), bash, fish; login shell from `$SHELL` | P1 |
| Finding CLIs: `bhippi-adapters/src/locate.rs`, `process.rs` | PATH, `.cmd` shims, registry | PATH from a login shell (`zsh -lc 'echo $PATH'`), `/opt/homebrew/bin`, `~/.local/bin`, `~/.npm-global/bin` | P1 |
| Notifications: `app/src/notify.rs` | WinRT toasts | `UNUserNotificationCenter` via `objc2-user-notifications` (needs a signed bundle) | P2 |
| Tray: `app/src/tray.rs` | notification-area icon | menu-bar item (`NSStatusItem`) | P2 |
| Orchestrator bubble: `app/src/shell/bubble.rs` | topmost layered window | floating `NSWindow` level (GPUI window options or `objc2-app-kit`) | P2 |
| Global double-tap hotkey: `app/src/shell/global_ctrl.rs`, `bhippi-voice/src/hotkey.rs` | low-level keyboard hook | `CGEventTap` listening for modifier flag changes (needs Input Monitoring/Accessibility) | P2 |
| Pets overlay: `bhippi-pets/src/overlay.rs` | layered click-through window | transparent, click-through `NSWindow` at floating level | P2 |
| Browser pane: `bhippi-browser` | `wry` + WebView2 + DevTools Protocol automation | `wry` on macOS uses WKWebView, which has **no DevTools Protocol**. Agent automation via `evaluateJavaScript` + snapshot APIs, or drive an installed Chrome over CDP as a managed window. Decide in P3 spike | P3 |
| Computer use: `bhippi-computer` (`control.rs`, `hooks.rs`, `monitor.rs`, `overlay.rs`, `win.rs`, `apps_win.rs`) | SendInput, UI Automation, GDI capture, registry app list | `CGEvent` input, `AXUIElement` accessibility tree, ScreenCaptureKit capture, `/Applications` scan; overlay `NSWindow` | P3 |
| Voice: `bhippi-voice` (`tts.rs`, `windows_stt.rs`, `typing.rs`) | WinRT speech, SAPI, SendInput | `AVSpeechSynthesizer`; whisper with Metal; Apple speech recognizer optional; typing via `CGEvent` | P3 |
| Mobile: `bhippi-mobile` (`emulator/process.rs`, `toolchain.rs`, `emulator/sdk.rs`) | job objects kill the emulator; Windows SDK packages | process groups + kill on exit; macOS SDK packages; arm64-v8a system images on Apple Silicon | P4 |
| Installer: `bhippi-installer` | per-user installer, shortcuts, registry | no installer: `.app` in a DMG | P6 |
| Updater: `bhippi-updater` (`apply.rs`) | replace exe, registry | download, verify signature (existing key), replace the `.app` bundle, relaunch | P6 |
| Packaging: `xtask` (`dist`, `.ico`), `scripts/publish.ps1` | Windows only | `.icns`, `Info.plist`, universal binary (`lipo`), codesign, notarize, DMG | P6 |
| CI: `.github/workflows/ci.yml`, `release.yml` | `windows-latest` only | add a `macos-latest` job (fmt, clippy, test, smoke) | P1 |

### 3.2 The biggest risks
1. **Browser automation** — WKWebView offers no DevTools Protocol; agent browser tools must be redesigned for Mac (P3 spike decides).
2. **Privacy permissions tied to the code signature** — unsigned or ad-hoc builds lose Accessibility/Screen Recording grants on every rebuild. Sign dev builds with a stable certificate (§4).
3. **Global hotkey and computer use** need Input Monitoring, Accessibility and Screen Recording, each granted by the user once.

### 3.3 Phases
- **P0 — Get it compiling**
  - [ ] P0.1 Install everything in §2; record versions in §11.
  - [ ] P0.2 `cargo check --workspace` on macOS; list every error by crate in this file.
  - [ ] P0.3 Stub Windows-only modules on macOS (compile-only stubs returning "not available on macOS yet").
  - [ ] P0.4 Add `macos-latest` CI job (check + test).
- **P1 — Core app runs** (window, chats, agents, terminal, files, editor, git)
  - [ ] P1.1 Paths and data folders · - [ ] P1.2 Single instance · - [ ] P1.3 Keychain · - [ ] P1.4 Shells and PTY · - [ ] P1.5 Finding CLIs with login-shell PATH · - [ ] P1.6 Window chrome and splash · - [ ] P1.7 Smoke run passes on Mac
- **P2 — Desktop integration**
  - [ ] P2.1 Menu-bar item · - [ ] P2.2 Notifications · - [ ] P2.3 Orchestrator bubble window · - [ ] P2.4 Double-tap hotkey via CGEventTap · - [ ] P2.5 Pets overlay
- **P3 — Browser, computer use, voice**
  - [ ] P3.1 Browser spike: WKWebView JS + snapshot vs managed Chrome over CDP; decide · - [ ] P3.2 Browser pane on Mac · - [ ] P3.3 Computer use (CGEvent, AX tree, ScreenCaptureKit, full-screen overlay) · - [ ] P3.4 Voice
- **P4 — Mobile pane on Mac** (§6)
  - [ ] P4.1 Android toolchain on macOS · - [ ] P4.2 Android emulator in the pane · - [ ] P4.3 iOS Simulator engine · - [ ] P4.4 Real iPhone · - [ ] P4.5 iOS project runs (Expo, React Native, Flutter, Capacitor, native) · - [ ] P4.6 `mobile_*` tools work on iOS
- **P5 — Setup sheet on Mac**: checks and installs from §2 with clear prompts
  - [ ] P5.1 Checks · - [ ] P5.2 Guided installs · - [ ] P5.3 Permission walkthrough (§4)
- **P6 — Packaging and updates**
  - [ ] P6.1 Bundle + icons · - [ ] P6.2 Universal binary · - [ ] P6.3 Signing and notarization (§5) · - [ ] P6.4 DMG · - [ ] P6.5 Self-update of the `.app` · - [ ] P6.6 Release workflow job on macOS
- **P7 — Game engine on Mac** (§7), follows the engine plan's phases
  - [ ] P7.1 Engine builds and viewer works (G1 on Mac) · - [ ] P7.2 Zero-copy frames via IOSurface · - [ ] P7.3 Load limit on Mac (§8) · - [ ] P7.4 iOS export · - [ ] P7.5 macOS export · - [ ] P7.6 Android export from Mac

---

## 4. Permissions and dev signing

macOS asks the user once per permission, in System Settings › Privacy & Security:

| Permission | Needed for |
|---|---|
| Accessibility | computer use input, global hotkey, reading other apps' UI |
| Input Monitoring | listening for the double-tap hotkey |
| Screen Recording | computer use screenshots, screen capture |
| Microphone | voice |
| Automation (Apple Events) | controlling other apps, if used |
| Local Network | phone over Wi-Fi, local dev servers |

- Grants are tied to the app's code signature. **Unsigned or ad-hoc dev builds lose grants on every rebuild.** Fix: sign debug builds with one stable certificate (a free "Apple Development" certificate from Xcode with a free Apple ID, or a self-signed code-signing certificate from Keychain Access) and always run from the same bundle path.
- `Info.plist` must carry usage strings (`NSMicrophoneUsageDescription`, `NSAppleEventsUsageDescription`, …) or macOS refuses the request.
- Bhippi should show which permissions are granted and a button that opens the right Settings page (P5.3).

---

## 5. Packaging, signing, updates

| Option | Cost | Result |
|---|---|---|
| Unsigned / ad-hoc signed `.app` | free | Runs on the owner's Mac. Downloaded copies are blocked by Gatekeeper; user must allow it in System Settings › Privacy & Security ("Open Anyway") or remove the quarantine attribute (`xattr -d com.apple.quarantine Bhippi.app`) |
| Developer ID signed + notarized | Apple Developer Program (paid yearly; check current price) | Opens normally on any Mac |

- Personal use: ad-hoc signing is enough; the updater must keep the bundle path stable.
- Self-update: download the new `.app` zip from the private release, verify with the existing release signature key, replace the bundle while not running (helper relaunches), keep permissions by keeping the same signing identity.
- Universal binary: build `aarch64-apple-darwin` and `x86_64-apple-darwin`, combine with `lipo`.

---

## 6. Mobile on Mac (iOS apps, the real thing)

On a Mac the Mobile pane can do what Windows cannot: run the **real iOS Simulator** and install on a **real iPhone**.

### 6.1 What a user needs to make an iOS app
| Need | Free Apple ID | Paid Apple Developer Program |
|---|---|---|
| Build and run in the Simulator | Yes | Yes |
| Install on their own iPhone | Yes, with a "Personal Team"; apps expire after about 7 days and must be reinstalled [verify current limits] | Yes, a year |
| TestFlight, App Store | No | Yes |
| Push notifications and some capabilities | Limited | Yes |

Steps for a user: install Xcode → sign in with Apple ID in Xcode › Settings › Accounts → on the iPhone enable Developer Mode (Settings › Privacy & Security) and trust the Mac → Bhippi builds with automatic signing.

App Store rules to know (2026): uploads must be built with **Xcode 26 or later** (since 2026-04-28) and target iOS 13 or later (since 2026-09-09); from April 2027 Xcode 27 / iOS 27 SDK and iOS 15+ minimum [check Apple's "Upcoming requirements" page before shipping]. Apps need a privacy manifest (`PrivacyInfo.xcprivacy`) and app icons.

### 6.2 iOS Simulator engine (P4.3)
- Lifecycle with `xcrun simctl`: `list`, `create`, `boot`, `shutdown`, `install`, `launch`, `terminate`, `openurl`, `io <id> screenshot`, `status_bar`, `privacy`, `push`, `location`, `ui appearance`, logs via `xcrun simctl spawn <id> log stream`.
- **Taps and typing:** simctl has none. Options to evaluate in P4.3: AXe (HID-level CLI), idb (reports say taps are dropped under newer Xcode — verify), XCUITest/WebDriverAgent, `CGEvent` into the Simulator window. Probe in that order; record results in §12.
- **Live frames into the pane:** ScreenCaptureKit capture of the Simulator window (needs Screen Recording), or `simctl io recordVideo` streaming; GPUI paints `CVPixelBuffer` directly on macOS (`surface()`), so frames can be zero-copy.
- The Simulator window itself can stay hidden off-screen, like the Android emulator on Windows.

### 6.3 Real iPhone (P4.4)
- `xcrun devicectl list devices`, `device install app`, `device process launch`; logs via `devicectl`.
- Screen in the pane: QuickTime-style capture of a USB-connected iPhone through AVFoundation screen-capture devices [unverified API details; spike].

### 6.4 Project types on iOS (P4.5)
| Project | Build on Mac |
|---|---|
| Native Swift/SwiftUI | `xcodebuild -scheme … -destination 'platform=iOS Simulator,name=…' build` then `simctl install/launch`; device builds with `-allowProvisioningUpdates` |
| Expo | `npx expo run:ios` (local) or EAS cloud |
| React Native | `npx react-native run-ios`; CocoaPods may still be needed |
| Flutter | `flutter run -d <simulator>`; CocoaPods or Swift Package Manager |
| Capacitor | `npx cap sync ios` then `xcodebuild` |

### 6.5 Android on Mac (P4.1, P4.2)
Same pane and gRPC control port as Windows. Use macOS SDK packages and **arm64-v8a** system images on Apple Silicon (hardware acceleration through Hypervisor.framework). Kill the emulator with its process group on exit (no job objects on macOS).

---

## 7. Game engine on Mac (P7)

| Topic | Plan |
|---|---|
| Build | Same crates; wgpu uses Metal. Needs full Xcode (Metal compiler) |
| Frames to the pane | **Zero-copy**: player renders into an IOSurface-backed texture, the host wraps it in a `CVPixelBuffer` and paints it with GPUI's `surface()` element (macOS only). Fallback: the same shared-memory ring as Windows |
| Script VM | QuickJS (interpreter, so App Store safe on iOS) via `rquickjs` with bindings generated for Apple targets |
| iOS export | Rust staticlib for `aarch64-apple-ios` (+ `-sim`), packaged in an XCFramework; a generated minimal Xcode project (UIKit + `CAMetalLayer` shell, touch, safe areas, audio session, GameController); built with `xcodebuild` and automatic signing; run with `simctl`/`devicectl` |
| macOS export | `.app` bundle, universal binary, optional notarization |
| Android export from Mac | `cargo-ndk` with the darwin NDK host; same Gradle packaging |
| Textures | ASTC on iOS/Apple Silicon; BC support on Apple Silicon Macs [verify via wgpu features on device] |

---

## 8. System-load limit on Mac

macOS has **no public API to hard-cap a process's CPU percentage**, and no enforced per-process memory limit for normal apps. So on Mac the limit is steered, and the UI says "target" rather than "cap".

| Resource | Windows | macOS | Hard or steered on Mac |
|---|---|---|---|
| CPU | job object hard cap + pool sizing | worker threads at utility/background QoS (background QoS runs on efficiency cores on Apple Silicon), pool sized from P-core/E-core counts (`sysctl hw.perflevel0.physicalcpu`, `hw.perflevel1.physicalcpu`), work pacing; last resort: pause/resume a worker process (SIGSTOP/SIGCONT) when far over target | Steered |
| RAM | job memory limit + notification | our own budget using the process footprint (`task_info` `phys_footprint`) and memory-pressure notifications (dispatch memory-pressure source: warn/critical) to evict caches and chunk work; workers restarted if over | Steered (self-enforced) |
| Video memory | DXGI budget + wgpu thresholds | unified memory: budget from Metal's recommended working-set size and current allocation | Self-enforced |
| GPU load | per-process GPU counters + control loop | no public per-process GPU utilisation API [unverified alternatives]; steer by frame timing (GPU time per frame from timestamp queries), frame cap, render scale | Steered |
| Heat, battery | power notifications, MhzLimit | `NSProcessInfo` thermal state + change notification, Low Power Mode, power source (IOKit) | Steered |

Measured accuracy goes to §12 and to the engine plan §20.

---

## 9. Test checklist on a Mac

- [ ] `cargo fmt --all --check` · - [ ] `cargo clippy --workspace --all-targets -- -D warnings` · - [ ] `cargo test --workspace`
- [ ] `cargo build -p bhippi -p bhippi-fake-agent` then `BHIPPI_OFFLINE=1 ./target/debug/bhippi --smoke` exits 0
- [ ] Open a project, start a chat with each installed agent CLI, run a command in the terminal
- [ ] Permissions page shows each permission state correctly
- [ ] Mobile: Android emulator boots and shows frames; iOS Simulator boots, installs a sample app, takes taps
- [ ] Engine (after P7): viewer opens the glTF/FBX corpus; load limit holds near target under a bake

---

## 10. Windows-only code register (keep current)

2026-12-27 git panel, Mission Control, terminal switcher and the browser's reading tools (UI fixes U40
to U43): no new Windows code. The browser tools are page scripts plus DevTools calls
(`crates/bhippi-mcp/src/reader.js`, `scripts.rs`); WebKit on macOS has no DevTools protocol, so keys,
hover and pictures need another way there [unverified].

2026-12-22 CLI updates: `update_with_npm` (`crates/bhippi-services/src/cli_updates.rs`) moves the
package's `.exe`/`.dll`/`.node` aside before npm runs, on Windows only (a running program cannot
be replaced there). macOS runs plain `npm install -g` [unverified].

2026-12-21 live chat widgets: no platform code. `examples/widget_look.mjs` looks for Chrome or Edge at Windows and macOS paths.
2026-12-21 smart pet: `keep_on_top` and the toast logo (`IconUri`) are Windows code behind `cfg(windows)`; speech, ledges, petting and `Bond` are portable.
2026-12-21 phone reliability: no new platform APIs (crates/bhippi-phone and its web app only).

2026-12-21 merge and audit: no new platform APIs. Opening a folder link starts `explorer.exe`
on Windows and `open` on macOS (`crates/bhippi-ui/src/chat_view.rs`); the macOS branch is
[unverified].

2026-12-21: the chat changes add no platform APIs. HarnessBench uses short per-workspace
Cargo target suffixes to limit Windows path length. Test drive, UNC, relative and file URL
handling separately on macOS [unverified].
`crates/bhippi-mcp/src/video.rs` uses a Windows-only hidden console flag and rejects
Windows device and share prefixes. Other systems use the same argument-based FFmpeg call.
Orchestrator submission and queue recovery use shared Rust and GPUI paths, with no new
Windows API calls.

Open Models resolves the native executable suffix and falls back to llama-server on PATH. The local Windows runtime DLLs are external to the app.

The CUDA experiment loads nvcuda.dll from System32 only on Windows. The Mac application has no CUDA dependency.

Beacon Reach uses Rust, WGSL and a separate Blender comparison script. It adds no Windows APIs.

The Game editor uses the GPUI folder picker and portable Rust file operations. No new Windows API is required.

The modifier stack (G4.26: `bhippi-geom` modifiers and `stack_ops`, the Modifiers panel) is portable Rust and GPUI. It adds no Windows APIs.
G4.22 cutting tools are pure Rust (`bhippi-geom::cut`) and GPUI drawing. They add no Windows APIs.
The stack trace that carries paint and edge marks (`bhippi-geom::carry`) and the marking menu's list placement are portable Rust and GPUI; no Windows APIs.
Harness H4 adds no Windows API; `env_snapshot::on_path` only differs in the executable endings it tries.
Harness robustness (H1, 2026-12-18) is portable Rust (tokio timers, the store, JSON); no new Windows-only code.

G5.1 rig operations, GLB binding and the weight overlay use portable Rust. The rig panel uses GPUI. They add no Windows APIs. G5.2's pose solver, pose commands and morph-target export are portable Rust too.

Eevee Plus uses wgpu and WGSL for the shadow atlas. Only the standalone Blender
comparison used a Windows software Vulkan driver, outside the app.

The glass, reflection and chat history work of 2026-12-17 (UI fixes U26) adds no Windows APIs.

Files with Windows-specific code as of 2026-12-10 (from `cfg(windows)` and Windows API use). When a file gets a macOS path, mark it.

| File / crate | Windows feature | macOS status |
|---|---|---|
| `bhippi-player/tests/host.rs` | G4.1 stopped selection test uses the Windows shared frame transport | Run the same test when shared frames are available on macOS. Selection rendering uses wgpu |
| `bhippi-player/tests/host.rs` | G4.2 transform integration test uses the same Windows frame reader to pick the platform | Enable with the macOS shared frame transport. The scene writer uses Rust filesystem APIs |
| `bhippi-player/tests/host.rs` | G4.3 history test uses shared frames to select the box | Enable when the macOS frame reader is available. The history stacks use standard Rust collections |
| `bhippi-player/tests/host.rs` | None: the G4.4 inspector test needs no shared frames | Should run as it is [unverified] |
| `bhippi-player/tests/editor.rs` | G4.5 to G4.10 tests read pictures through the Windows shared frames | Enable with the macOS shared frame transport. The edit code itself uses Rust filesystem APIs |
| `bhippi-engine/src/anim_tests.rs` | None: wgpu and Rust filesystem APIs only | Should run as it is [unverified] |
| `bhippi-adapters/src/claude/long_command.rs` | Long commands run from a file on Windows only | Nothing to do: macOS takes about 1 MB on one command line |
| `bhippi-ui/src/chat_view.rs`, `chat_view/media.rs` | Explorer folder links and hidden FFmpeg subprocesses | Uses open for directories. Check FFmpeg, FFprobe and FFplay from the app environment [unverified] |
| `app/src/workspace/terminal_pane.rs`, `file_view.rs` | Uses existing CLI resolution and file reveal helpers | Check executable discovery and Finder reveal [unverified] |
| `app/src/instance.rs` | mutex, named pipe | not started |
| `app/src/notify.rs` | WinRT toasts | not started |
| `app/src/shell.rs`, `app/src/splash/window.rs`, `app/src/splash/win.rs` | HWND, DWM, layered window | not started. The splash has its own native window on its own thread (U32). Elsewhere `splash::open` returns nothing and the app opens without one [unverified on a Mac]. The picture, words and timing (`card.rs`, `entity.rs`, `glow.rs`, `team.rs`, `steps.rs`, `timeline.rs`) are plain Rust; the fonts in `text.rs` are read from the system's folder (Bahnschrift on Windows, the system font on a Mac [unverified]) |
| `app/src/shell/bubble.rs` | topmost window | not started |
| `app/src/shell/global_ctrl.rs` | keyboard hook | not started |
| `app/src/shell/settings_pages.rs`, `app/src/terminal_launch.rs`, `app/src/browser.rs`, `app/src/private_browser.rs`, `app/src/main.rs` | Windows paths/launch | not started |
| `app/src/tray.rs` | tray icon | not started |
| `crates/bhippi-adapters` (`locate.rs`, `process.rs`) | CLI discovery, process | not started |
| `crates/bhippi-browser` | WebView2 | not started |
| `crates/bhippi-computer` | input, capture, UIA, registry | not started |
| `crates/bhippi-core` (`keyring` windows-native, `checkpoints.rs`) | Credential Manager | not started |
| `crates/bhippi-git/src/lib.rs` | process flags | not started |
| `crates/bhippi-installer` | installer | replaced by DMG |
| `crates/bhippi-mcp/src/computer.rs` | computer tools | not started |
| `crates/bhippi-mobile` (`emulator/process.rs`, `toolchain.rs`, `emulator/sdk.rs`) | job objects, SDK packages | not started |
| `crates/bhippi-pets` | overlay window | not started |
| `crates/bhippi-phone/src/input.rs` | input | not started |
| `crates/bhippi-services/src/cli_updates.rs` | paths | not started |
| `crates/bhippi-terminal` (`shells.rs`, `tabs.rs`) | shells | not started |
| `crates/bhippi-formats`, `crates/bhippi-engine` | none (pure Rust, wgpu) | should build as is [unverified] |
| `crates/bhippi-vehicle`, `crates/bhippi-game/src/library_vehicles.rs`, `render/paint.rs`, `render/wear.rs`, `render/glare.rs` (the 3D fleet, 2026-12-30) | none (pure Rust, wgpu); the page and its packing scripts are plain HTML and Python | should build as is [unverified] |
| `crates/bhippi-building`, `crates/bhippi-plant`, `crates/bhippi-material` (buildings, plants, materials, 2026-12-30) | none (pure Rust, wgpu); the page and its scripts are plain HTML and Python | should build as is [unverified] |
| `render/probes.rs` and CC0 library pack | No new OS API, native CPU. Optional reference scripts use Blender | [unverified] |
| `crates/bhippi-graph`, `app/src/workspace/node_editor.rs` (node graphs, G3.31–G3.34, 2026-12-16) | none (pure Rust, drawn on the CPU) | should build as is [unverified] |
| `crates/bhippi-game/src/studio.rs`, `app/src/workspace/studio.rs` (Model and Paint mode, G3.13, 2026-12-16) | none (drawn on the CPU) | should build as is; Cmd for Ctrl shortcuts and trackpad zoom to check [unverified] |
| `crates/bhippi-mcp/src/apps.rs`, `crates/bhippi-computer/src/apps.rs` (Blender bridge, G3.26, 2026-12-16) | `%ProgramFiles%` paths, `CREATE_NO_WINDOW`, `taskkill` to end the process tree | not started: needs paths in `/Applications` and a way to end child processes (`kill_tree` does nothing outside Windows) [unverified] |
| `crates/bhippi-game/src/agent.rs` (`reference_image`, G3.39), `library.rs` (`library_fetch`, G3.38), 2026-12-16 | none (a sub-chat; HTTPS through `ureq`) | should build as is [unverified] |
| `crates/bhippi-core/src/landing.rs`, `report.rs` (harness H2/H3, 2026-12-18) | `CREATE_NO_WINDOW` on the `cargo check` and `git cat-file` runs; battery through `bhippi-governor` | should build as is (flags are `cfg(windows)`) [unverified] |
| `crates/bhippi-harness/src/agent.rs` (HarnessBench, 2026-12-18) | npm's Windows layout for the agent CLIs (`claude.cmd` next to `node_modules/@anthropic-ai/claude-code/bin/claude.exe`, `codex.cmd`) | Mac: set `BHIPPI_BENCH_CLAUDE`/`BHIPPI_BENCH_CODEX` or teach `npm_dir` the Unix layout [unverified] |
| `app/src/shell/tour.rs`, `app/src/workspace/start.rs`, `crates/bhippi-ui/src/folder_art.rs` (first run, 2026-12-10) | none | should build as is [unverified] |
| `crates/bhippi-core/src/awareness.rs` (chat awareness, U12, 2026-12-11) | none | should build as is [unverified] |
| `crates/bhippi-media` (media tools, 2026-12-27) | `CREATE_NO_WINDOW` on the FFmpeg runs (`src/clip.rs`); network folders (`\\server\share`) are refused by their name (`src/files.rs`); both behind `cfg(windows)` | should build as is; FFmpeg must be found from the app's environment, and mounted shares under `/Volumes` look like local folders [unverified] |
| `app/src/import_worker.rs` | job object memory limit, GlobalMemoryStatusEx | Mac: no limit yet (needs setrlimit / a memory watchdog) |
| `app/src/picture_worker.rs` (U14, 2026-12-11) | job object memory limit (through `bhippi-governor`), `CREATE_NO_WINDOW` | Mac: no limit yet (same as the import worker) |
| `crates/bhippi-formats/src/picture/`, `app/src/workspace/image_view.rs` (U14) | none (pure Rust; SVG text uses the system's fonts) | should build as is [unverified] |
| `crates/bhippi-ui` (`file_cards.rs`, `image_viewer.rs`) | paths/open | not started |
| `crates/bhippi-updater/src/apply.rs` | exe replace | not started |
| `crates/bhippi-voice` (`hotkey.rs`, `tts.rs`, `stt.rs`, `typing.rs`, `windows_stt.rs`, `service.rs`) | speech, hooks | not started |
| `xtask`, `scripts/publish.ps1`, `.github/workflows/*` | packaging, CI | not started |

---

- 2026-12-21: no new Windows-only code. The voice cleanup (`dsp/`) and the phone markdown renderer are portable; `voice_clips` uses Windows speech synthesis when present and falls back to a synthetic voice elsewhere.

## 11. Change log

| Date | Change |
|---|---|
| 2026-12-29 | 0.1.47: new launch splash, `/compact` and room in time for open models, faster git panel, terminal switcher, browser reading tools [not built on a Mac] |
| 2026-12-29 | 0.1.46: the next account when one is signed out, code snapshots without masses of big new files, Open Models' own list; no new Windows-only code |
| 2026-12-27 | The QP button is a pill with moving squares and answers at once; long chats are read on a second, read-only SQLite connection (`Store::reader`); new pictures for empty cards and panes, drawn in code; the New chat menu is a strip of logos. In `vendor/gpui`, all portable: colours of logos right (`platform.rs`), tooltips stand beside small elements and stay away after a press (`div.rs`, `window.rs`). Demo runs on Windows no longer follow the real mouse (`smoke_drive.rs`, Windows-only like the whole of it) |
| 2026-12-27 | 0.1.44: the chat says at once that it works, a monitor's approval shows its command, QP finds; no new Windows-only code |
| 2026-12-26 | QP, the quality pass, replaces the chat's QA button; no new Windows-only code |
| 2026-12-29 | A new launch splash (ui-fixes U50); as before only its windows (`splash/window.rs`, `splash/win.rs`) are behind `cfg(windows)`, the drawing is portable |
| 2026-12-26 | The sidebar moves smoothly between its two looks (ui-mix M8); Stop, messages in a running turn and compacting mended (ui-fixes U37); no new Windows-only code |
| 2026-12-26 | 0.1.43: the Orchestrator's own messages can be retried, edited and taken back; long chats are read in part; saves with `synchronous = NORMAL`; no new Windows-only code |
| 2026-12-28 | Drawings that live (parts inside others, shadows, pen lines, shapes that change, hair that swings), written as a film with sound, and a mouth held against its voice: pure Rust and the installed FFmpeg; no new Windows-only code |
| 2026-12-27 | Depth maps with a built-in model, flicker maps, sheets of takes: pure Rust on the processor; the crate `matrixmultiply` chooses the processor's own instructions, on Apple chips NEON [unverified] |
| 2026-12-27 | Media tools for every agent (new crate `bhippi-media`): pure Rust and the installed FFmpeg; the only Windows part is hiding FFmpeg's console window |
| 2026-12-23 | Launch splash "The Entity" and a start-up that no longer waits for the typing suggestions; the window part (`splash/window.rs`, `splash/win.rs`) is behind `cfg(windows)`, the drawing and the start-up order are portable |
| 2026-12-22 | Provider Update works under working Claude chats (Windows move-aside), newer CLIs install by themselves hourly; no Mac-only code |
| 2026-12-21 | Live chat widgets (timer, table, checklist) on desktop and phone; no new Windows-only code |
| 2026-12-21 | Smart pet (speech, ledges, petting, learning, layout re-sync) and Windows toast logo; Windows-only parts behind `cfg(windows)` |
| 2026-12-18 | Model editor follow-ups: sharp-edge shading, paint through the modifier stack, bridge twist, marking list beside the ring; no new Windows-only code |
| 2026-12-18 | Harness H1: retries, fallback agent, turn watchdog, loop nudge, lenient MCP arguments, sign-in card, cut-off turns offered again; no new Windows-only code |
| 2026-12-14 | Chat galleries, local player, provider checklists and turn-scoped computer access. Windows-only process flags are gated. |
| 2026-12-18 | Harness H4: context and prompt cache (tools by relevance, `more_tools`, environment snapshot); no new Windows-only code |
| 2026-12-18 | Harness H2 landing gates and H3 sub-chat results, notes, merge check: no new Windows-only code beyond `cfg(windows)` process flags |
| 2026-12-19 | HarnessBench H0.8: 18 hard dev tasks, hidden test files and `lines_equal` in checks, `harness-bench --recheck`; no new Windows-only code (the hidden-file test uses `git hash-object`) |
| 2026-12-10 | First Mac plan |
| 2026-12-10 | First run (UI fixes U9): start screen, drawn folder, intro tour; no new Windows-only code |
| 2026-12-11 | Chat awareness (UI fixes U12): read-only chat tools for every chat, name lookup, standing line; no new Windows-only code |
| 2026-12-11 | UI fixes U18 and engine G1.5 (per-project model cache in `.bhippi/cache`, plain file I/O) and G2.20 (composer QA button raises the game gate); no new Windows-only code |
| 2026-12-11 | Sidebar back to two states (UI fixes U10); any number of chat panels (U11); movable panels, saved layout, project terminals (U15); no new Windows-only code |
| 2026-12-11 | Picture viewer (UI fixes U14): pure-Rust readers for every image and texture format; a picture worker process with the same Windows-only memory limit as the import worker |
| 2026-12-11 | Game HUD text and `engine.ui` (engine plan G2.12): one embedded font shaped and rasterised by pure-Rust swash, drawn by the wgpu game renderer; no new Windows-only code |
| 2026-12-30 | The 3D fleet: vehicle maker, car paint, live wear, lamps, moving parts, vehicle shelves in the library (engine plan G3.48 to G3.49c); no new Windows-only code |
| 2026-12-30 | Buildings, plants, roads, one world and the library of layered materials (engine plan G3.50 to G3.55); no new Windows-only code |

## 12. Unknowns to measure on a real Mac

| # | Unknown | Phase | Result |
|---|---|---|---|
| MU1 | Exact `cargo check` error list on macOS | P0.2 | — |
| MU2 | Browser automation route | P3.1 | — |
| MU3 | Reliable Simulator tap method under current Xcode | P4.3 | — |
| MU4 | Simulator frame rate via ScreenCaptureKit | P4.3 | — |
| MU5 | Real-iPhone screen capture API | P4.4 | — |
| MU6 | Load-limit accuracy with QoS + pacing | P7.3 | — |
| MU7 | Free Apple ID limits in late 2026 | P4.4 | — |

## 13. Sources
- Apple Developer "Upcoming requirements" (SDK minimums, 2026); Xcode release notes; `simctl`/`devicectl` help output.
- GPUI 0.2.2 source (macOS back end, `surface()` with `CVPixelBuffer`).
- QoS on Apple Silicon: Apple WWDC energy sessions; eclecticlight.co articles on QoS and efficiency cores.
- iOS Simulator automation community tools: AXe, idb, ios-simulator-mcp.
