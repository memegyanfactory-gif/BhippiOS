//! `--smoke`: boots against a throwaway data folder and drives the real window
//! the way a user would: two projects, four chats open side by side, a
//! message to each at the same time, then Mission Control. Prints a
//! `SMOKE {json}` report and exits non-zero on any failure.
//!
//! - `BHIPPI_SMOKE_AGENT`: agent to talk to (default: the demo agent). A real
//!   agent spends the signed-in account's usage, so only one chat talks then.
//! - `BHIPPI_SMOKE_SAY`: a real talk with a model on this PC (`smoke_models.rs`).
//! - `BHIPPI_SMOKE_HOLD_MS`: keep the window up this long at the end, for a screenshot.
//! - `BHIPPI_SMOKE_KEYS`: keys to press once it shows, e.g. `ctrl-space`, with the
//!   pointer over the panel `BHIPPI_SMOKE_OVER`, e.g. `Tool(Game)` or `Chat(1)`.
//! - `BHIPPI_SMOKE_DO`: steps to do by hand after that: clicks, drags, keys,
//!   what the editor holds and pictures of the window (see `smoke_drive.rs`).
//! - `BHIPPI_SMOKE_SIZE`: the window's size, e.g. `1280x688` (what a 1920×1080
//!   display at 150% leaves), to check layouts at higher display scales.
//! - `BHIPPI_SMOKE_THEME`: `light` or `dark` instead of the system's look;
//!   `BHIPPI_SMOKE_STILL=1`: as with Windows' animation effects off.
//! - `BHIPPI_SMOKE_WEB`: a JSON file of browser tool calls to try on real
//!   pages, `[["browser_navigate", {"url": "…"}], …]`; the answers are printed.
//! - `BHIPPI_SMOKE_SHOW`: what to show while holding: `panes` (default),
//!   `overview`, `agents`, or a side pane on Mercury's worktree:
//!   `pane-session`, `pane-diff`, `pane-files` (README.md rendered:
//!   Preview), `pane-files-md-code` (the same as code, long lines wrapped), `pane-files-md-long` (a long Markdown file, scrolled), `pane-terminal`, `pane-browser`,
//!   `pane-mobile` (the Mobile pane's test phone; `pane-mobile-picker`,
//!   `-picker-search`, `-picker-custom`, `-sheet`, `-sheet-landscape`, or a
//!   model: `pane-mobile-iphone-14-landscape`, `pane-mobile-pixel-fold-open`),
//!   or two stacked, e.g. `pane-diff+terminal`. Browser views show a local
//!   `data:` page, so no network is needed.
//!   `orchestrator`: the Orchestrator bubble (its own always-on-top window)
//!   after one exchange with the demo agent; `orchestrator-pill`: the bubble
//!   as its bar with the short answer; `orchestrator-bar`: the bar just
//!   opened; `orchestrator-answer`: with a short answer;
//!   `orchestrator-working`: while a turn runs;
//!   `orchestrator-review`: with a review to answer; `orchestrator-docked`: the run maximised into the
//!   app window; `handoff`: the Hand off dialog on Sun;
//!   `handoff-card`: the chat a handoff started ("Continued from Sun").
//!   `settings-voice`: Settings › Voice (`settings-voice-wake`: its wake
//!   word and dictation part); `voice-listening`: the bubble
//!   listening, with a made-up level stream (the mic is never opened).
//!   Voice conversation (2026-11-27): `voice-conversation` (the bubble's
//!   voice card listening, with made-up live captions), `voice-thinking`
//!   (the orb thinking after a turn was sent), `voice-speaking` (the orb
//!   speaking a made-up reply sentence). No mic is opened, nothing is
//!   spoken and Deepgram is not called.
//!   Brain (2026-11-28): `settings-memory` (Settings › Memory with made-up
//!   memories of each kind, in the run's throwaway data folder),
//!   `settings-voice-personality` (Settings › Voice scrolled to its
//!   Personality card), `voice-gist` (the bubble after a made-up spoken
//!   exchange: the card saying the reply's short spoken line, the full
//!   reply in the panel with that line as its caption; nothing is spoken).
//!   Sound cues (2026-11-29): `settings-voice-sounds` (Settings › Voice at
//!   its Sound effects card; nothing plays), `voice-ended` (the card just
//!   after a conversation ended).
//!   `settings-phone`: Settings › Phone with its QR code (the server
//!   on 127.0.0.1 only, so no firewall prompt) and a made-up paired phone;
//!   `settings-computer`: Settings › Computer use (left off);
//!   `computer-banner` or `computer-overlay`: the in-control look in the
//!   app window as it would be (the green glow with travelling comets, the
//!   status pill with Stop, and a looping click ripple; no screenshot is
//!   taken, no input is sent and the native overlay is not opened).
//!   Apps and safe stopping (2026-11-29): `settings-computer-any` (Settings
//!   › Computer use with Any app and downloads on, their warnings, scrolled
//!   to Safety), `chat-apps-headless` (a chat that ran Blender headless and
//!   ImageMagick, made-up output, the Blender run opened),
//!   `harness-notices` (a chat with the harness's retry and loop lines, a
//!   cut-off turn's card and a running turn gone quiet; plan H1).
//!   `chat-widgets` (live widget cards: a running swim timer with laps, a
//!   sorted lap table and a checklist; docs/chat-widgets-plan.md),
//!   `chat-widget-timer` (only the running swim timer turn).
//!   `computer-stopped` (a chat with "Stopped: you moved the mouse" and
//!   Allow again), `apps-approval` (the "Saturn wants to run Blender
//!   headless" card; nobody waits on it), `apps-approval-send` (the card
//!   for sending, without "Always"), `approval-delete-chat` and
//!   `approval-delete-archived` (the Orchestrator's Yes/No cards before it
//!   deletes one chat or several archived ones). Nothing is launched or run.
//!   `settings-updates`: Settings › Updates as the run left it (with
//!   `BHIPPI_OFFLINE`, offline mode); `settings-updates-ready`: a made-up
//!   downloaded update and the title bar badge (no network, no token read).
//!   `settings-chats`, `settings-permissions` (`settings-bypass`: its
//!   confirmation), `settings-terminal`, `settings-browser`, `settings-git`,
//!   `settings-mcp` (two made-up servers), `settings-notifications`,
//!   `settings-keyboard`, `settings-about`, `settings-search` ("scroll"
//!   typed in the settings search). `palette` (Ctrl+K), `palette-query`
//!   ("mer" typed). `new-project`: the New project dialog; `add-menu`: the
//!   sidebar's Add project menu; `app-menu`: the menu above the sidebar's
//!   Bhippi OS row. Empty and error states: `bypass-confirm`,
//!   `chat-signed-out` (Codex), `chat-not-installed` (Gemini),
//!   `chat-open-model-missing` (an open model that is not on this PC),
//!   `pane-terminal-missing` (a shell that does not exist),
//!   `pane-terminal-off` (two providers switched off: not in its list),
//!   `pane-browser-offline` (a page nothing answers on, 127.0.0.1:9),
//!   `sidebar-empty` (the first-start look, in memory only).
//!   Pictures (U14): `picture-png`, `picture-zoom`, `picture-alpha`,
//!   `picture-gif`, `picture-exr`, `picture-exr-layers`, `picture-dds`,
//!   `picture-svg`, `picture-damaged`, `picture-unsupported`,
//!   `picture-side` (the Files pane's picture viewer on samples made in
//!   code; see `workspace/picture_demo.rs`).
//!   Videos (video plan §14): `files-videos`, `files-video`,
//!   `files-video-tree`, `files-sound`, `files-video-side` (the films of
//!   the tests, or those of the folder `BHIPPI_SMOKE_FILMS`; see
//!   `workspace/films.rs`). The Video panel: `video-wall`, `video-edit`,
//!   `video-export` and others (`workspace/video_demo.rs`).
//!   Node editor (engine plan G3.31): `nodes-graph`, `nodes-node`,
//!   `nodes-close`, `nodes-add`, `nodes-terrain`, `nodes-damaged` (the
//!   Files pane on recipe graphs; `-window` after a name puts the pane in
//!   its own window; see `workspace/picture_demo.rs`).
//!   Load limit (engine plan G3.23): `load-card` (long work with Pause and
//!   Stop), `pane-game-held` (a game held back, with its stats),
//!   `pane-game-tree` (the scene tree), `pane-game-hud` (a selected HUD
//!   widget; `-text` with its text open, `-phone` with the safe area),
//!   `pane-game-prefab` (a prefab open for editing), `pane-game-content`
//!   (the Content panel; with `BHIPPI_SMOKE_GAME=<folder>` any `pane-game-*`
//!   shows a copy of that game, found in a subfolder of the project),
//!   `pane-game-empty` (no game: the clean world with its New game bar),
//!   `pane-game-examples` (the examples opened from that bar),
//!   `pane-game-failed` (a game that cannot open),
//!   `pane-game-inspector` (the cube's fields; `-mesh` with the mesh list
//!   open, `-error` with a refused value).
//!   Model and Paint modes (engine plan G3.13): `model-block`, `paint-clay`.
//!   For skeletons and weight colours set `BHIPPI_STUDIO_DEMO=rig` with `model-block`;
//!   for the modifier stack (G4.26) `BHIPPI_STUDIO_DEMO=modifiers`.
//!   Draw editor (engine plan G3.21): `draw-sprite`, `draw-tiles`,
//!   `draw-ground`, `draw-shape`, `draw-damaged` (`-window` as above).
//!   First run (U9.7): `first-run` (no project: the start screen and the
//!   sidebar's empty state), `first-run-open` (the same with the folders
//!   shown open, as when pointed at), `first-run-panels` (a project with
//!   every panel closed), `tour-1` … `tour-6` (the intro tour's steps over
//!   the first-run window; nothing is saved but the run's own data).
//!   Nothing lost (U26): `chats-kept` (a chat just after `/clear` with "Show
//!   earlier messages", and a project's Archived list open) and
//!   `chats-kept-earlier` (the same once that was pressed).
//!   Layout (0.1.10, C4; added, not run): `layout-multi` (Multi-chat: the
//!   open and working chats tiled, the side panel listing working projects),
//!   `layout-docked` (a docked arrangement: one tall pane, the others stacked
//!   beside it), `layout-dock-preview` (the translucent "Dock below" preview
//!   over the first pane, as while dragging), `tasks-all` (the Background
//!   tasks panel for every open chat, made-up subagents in the focused one),
//!   `sidebar-aurora` and `layout-multi-aurora` (the soft aurora working
//!   indicator on the nav column, the project panel and the Multi-chat list),
//!   `layout-multi-rail` (Multi-chat with the icon rail alone).
//!   UI fixes U11: `multi-many` (seven chats in Multi-chat, balanced rows of
//!   four and three; the extra chats are made in the run's data folder) and
//!   `multi-many-resized` (the same after dragging a column and a row
//!   divider), `multi-16` (sixteen chats tiled to the screen) and
//!   `multi-scroll` (24 chats: past what fits, rows that scroll),
//!   The owner's mix (docs/ui-mix-plan.md): `mix-bar` (the floating project
//!   bar), `mix-tree` (the first project's tree floating beside it) and
//!   `mix-tree-pinned` (that tree docked beside the bar), `mix-six` and
//!   `mix-twelve` (six chats as calm tiles, twelve as the dense grid of
//!   small tiles over one message box), `mix-dense-ask` (that grid with two
//!   chats asking: answer buttons on their tiles), `mix-new-account` (the
//!   model picker's "New account" form),
//!   `mix-picker` (the model picker), `mix-more` (the title bar's "More
//!   tools" menu), `mix-archived` (the "Archived … Undo" note), `mix-named` (the chat
//!   the Orchestrator is on, outlined),
//!   `chat-permissions` (a Codex turn's permission cards: answered once,
//!   always, by Bypass, and one waiting). UI fixes U39: `agent-strip` (the
//!   logos beside New chat, two agents not installed). UI fixes U15:
//!   `new-menu` (a project's + menu: New chat, New
//!   terminal), `new-terminal` (a terminal made in the first project, in
//!   the Terminal panel and under the project's row), `panels-moved` (two
//!   chats with Background tasks and the Terminal, the Terminal dragged
//!   below the first chat, dividers dragged) and `layout-restored` (that
//!   layout saved, scrambled, and put back the way a restart does).
//!   `subagents-commands`: the Session pane's task list with a long
//!   background script opened (its full command, Copy and output).
//!   `subagents-ended`: finished background commands saying how each ended
//!   (done, failed with its exit code, stopped, unknown after its session
//!   ended), the build opened with its facts and the end of its output file.
//!   `home-draft`: the home screen with a three-line draft in the composer
//!   (the quick chips stay under it).
//!   Keyboard focus rings as Tab leaves them: `focus-settings`,
//!   `focus-composer`, `focus-sidebar`. `pane-code`: the Files pane on a
//!   Rust file (syntax colours); `pane-code-agents`: the same with three
//!   chats on its files (gutter badges and bars, tree chips; plan SW16).
//!   `tasks-team`: Sun's task list with a five-member team roster (plan SW12).
//!   `pane-browser-marker`: the Browser pane with Mercury's marker (ring and
//!   label) on the demo page's Search button (plan SW15).
//!   The code editor (2026-11-27): `pane-editor`
//!   (two tabs, an unsaved edit with its dirty dot and three carets),
//!   `pane-editor-find` (the find bar with "word" and its matches),
//!   `pane-editor-problems` (made-up cargo output in the Problems list and
//!   the gutter; nothing is built), `pane-editor-wrap` (soft wrap on a long
//!   line), `pane-editor-close` (the Save / Don't save / Cancel prompt),
//!   `pane-editor-conflict` (the "changed on disk" bar),
//!   `pane-editor-quickopen` (Ctrl+P, second row selected). Nothing is saved.
//!   Editor context menu (2026-11-30): `pane-editor-menu` (the right-click
//!   menu over a selection), `pane-editor-comment` (a comment being written
//!   under three lines), `pane-editor-attach` (lines attached and a comment
//!   sent: chips in Mercury's composer), `pane-editor-autosave` (auto save
//!   just turned on: its one-time bubble, in the run's own data folder).
//!   `site-prompt`: an agent's "Mercury wants to use example.com" in the
//!   Browser pane (nobody waits on it); `download-bar`: made-up download
//!   bars (asking, saving, saved; nothing is downloaded); `pane-diff-split`:
//!   the side-by-side diff; `pane-diff-search`: the diff with "line" searched;
//!   (QA pass, 2026-11-28) `pane-diff-hscroll` and `pane-diff-split-hscroll`
//!   (long lines scrolled sideways, numbers fixed), `pane-diff-wrap`,
//!   `pane-diff-search-far` (a hit far right, searched once loaded),
//!   `pane-diff-long` and `pane-files-long` (a long branch, a deeply nested
//!   file with a long name and long lines, a 140-line file);
//!   Slash commands (2026-11-29): `composer-slash` (the composer's `/`
//!   menu open: Bhippi's commands, Claude Code's, two skills and a project
//!   command) and `composer-mention` (the `@` picker on made-up files).
//!   `pane-dev-server`: the Terminal pane after a shell printed a localhost
//!   URL (an `echo`, no server runs); `remove-worktree`: "Remove worktree?"
//!   for Mercury, as if it had uncommitted changes (nothing is removed).
//!   `delete-chat`: "Delete Mercury for good?" from the side panel
//!   (`delete-chat-unsaved`: with uncommitted work in its folder; nothing is
//!   deleted).
//!   Worktrees (2026-11-29): `remove-worktree-stale` (the same question for
//!   a folder that is no longer a valid worktree, Discard ticked, its branch
//!   checked out elsewhere; nothing is removed), `missing-worktree` (Recreate
//!   / Use project folder for a folder deleted outside Bhippi; nothing is
//!   changed), `env-worktrees` (the Environment card listing the user's own
//!   worktree `feature/x`, made in the run's throwaway repository),
//!   `peer-notice` ("Sun is also editing src/app.rs" in Mercury's transcript).
//!   `provider-missing`: Mercury's agent as when its program went missing
//!   mid-update (the notice above the composer with Check again and Settings).
//!   Phase 6 second half: `budget-reached` (the bubble after the run's
//!   chats spent its budget, made small for the run), `handoff-existing`
//!   (the dialog handing Sun to the existing chat Mercury), `handoff-report`
//!   (Sun with the "… finished" report cards), `brief-card` (Mercury, which
//!   got Sun's agent-written brief, showing the "Handoff brief" card),
//!   `settings-voice-devices` (Settings › Voice with made-up microphones and
//!   speakers; nothing is listed or opened), `settings-voice-model` (the
//!   local Whisper model as if a third downloaded; nothing is downloaded),
//!   Sub-chats and the graph theme: `subchat-tree` (a made-up tree under
//!   Sun with a working, a waiting, a done and a failed sub-chat; nothing
//!   runs in them), `subchat-folded` (the same, folded), `subchat-dialog`
//!   ("New sub-chat" over Sun), `status-dots` (every dot state on the
//!   chats, in memory), `status-dots-overview` (the same in Mission
//!   Control), the sidebar's two looks (in memory, the saved one is left
//!   alone): `sidebar-collapsed` (the bar), `sidebar-expanded` (the labelled
//!   column, the first project picked), `sidebar-full` (the labelled column as
//!   it is), `sidebar-rail` (the bar), `sidebar-mode-full` (the labelled
//!   column beside several chats in every state), `sidebar-mode-rail`,
//!   `sidebar-mode-toggled` (one toggle from the labelled column: the bar),
//!   `sidebar-search` (the labelled column while searching),
//!   `sidebar-remove` ("Remove project…" asking under the project's row),
//!   `sidebar-chat-menu` (a chat's menu in the labelled column);
//!   `icon-picker` (the pixel icons for the first project), `avatar-picker`
//!   (its "More icons" page), `icon-picker-row` (opened by clicking the first
//!   project's icon in the labelled column), `icon-picker-rail` (opened from
//!   the bar's menu, beside the tile), `machine-menu` (the button at the
//!   sidebar's foot) and `filter-menu` (a tree's view button),
//!   `settings-subchats`.
//!   `subagents`, `subagents-tasks`, `subagent-detail` (made-up subagents
//!   in the transcript, the Background tasks list and one subagent's steps),
//!   `sidebar-states` (the default panes with Earth's row hovered),
//!   `error-toast` (the workspace's error toast, made up), `approval-long`
//!   (a request of many lines, read by scrolling), `approval` (a
//!   made-up approval card in the focused chat; nothing waits on it),
//!   `pane-claude-voice` (a terminal tab titled Claude, running `cmd`, with
//!   the "/voice tap" hint).
//!   Remaining settings (2026-11-26, added, not run): `settings-models`
//!   (Models & Keys), `settings-allow-rules` (Permissions with two made-up
//!   rules on the first project), `settings-keyboard-record` (Keyboard
//!   waiting for keys, a conflict shown), `settings-github` (Git with a
//!   made-up device code; GitHub is not contacted), `settings-terminal-cursor`
//!   (Terminal with the cursor rows), `approval-rule` (an approval card
//!   answered by an allow rule), `session-pr` (the Session pane with a
//!   made-up opened pull request).
//!   Nexa restyle steps 1 and 2 (2026-11-26, added, not run): `topbar` (the
//!   top bar with the Terminal panel lit and the appearance menu open),
//!   `primitives` (a gallery of the shared components: cards, settings
//!   rows, toggles, segmented controls, buttons, chips, count pills, status
//!   dots, option tiles, a connector line and a popover).
//!   Nexa restyle step 4 (2026-11-26, added, not run): `panels-2`,
//!   `panels-3`, `panels-4` (Mercury with Terminal; Terminal and Diff;
//!   Session, Terminal and Diff, tiled by auto-fit) and `organize` (three
//!   panels with the Organize popover open).
//!   Nexa restyle step 5 (2026-11-26, added, not run): `home` (the focused
//!   chat emptied: the home screen), `chat-working` (a folded "Worked for
//!   46s" turn, a time divider and a turn editing a file, with the live
//!   line), `chat-failed` (a turn that failed after 46 s, the error banner
//!   and "Disconnected" in the composer), `composer-queue` (working, with
//!   two queued messages and one being typed). All in memory: nothing is
//!   sent or stored.
//!   Chat polish (2026-11-28), Claude-shaped events in memory:
//!   `chat-activity` (a running turn: replies between finished activity
//!   lines and the live line on a running command), `chat-steps` (the
//!   turn finished and opened: step rows, one command opened to its input
//!   and output), `chat-tasks` (a running turn with its task list card), `chat-rich` (every kind of markdown and live tasks; the phone demo shows the same turns),
//!   `chat-landing` (harness H2: a failed landing check opened, the one
//!   follow-up chip and the passing check after it),
//!   `plan-card` (Claude asks to go ahead with its plan: the plan card with
//!   its three choices; nobody waits on it).
//!   Chat correctness (2026-11-30): `composer-long` (a draft of some forty
//!   lines: the composer stops at its share of the pane and scrolls inside,
//!   its controls row in view; try it with a short `BHIPPI_SMOKE_SIZE`),
//!   `question-long` (a question card whose question, labels and
//!   descriptions are longer than the card: they wrap); both also as
//!   `…-split` (two chats side by side, the demo in the narrow pane).
//!   Plans (2026-11-28): `chat-plan-live` (a running turn with its
//!   live task list pinned above the composer, one task in progress with
//!   "1 subagent working").
//!   The quality pass (docs/qp-plan.md): `chat-qp` (the third of six passes
//!   at work: pass chips in the transcript, "Quality pass 3 of 6 · Detail ·
//!   …" on the live line, the lit QP button), `chat-qp-off`, `-waiting`,
//!   `-empty`, `-review`, `-paused`, `-done` and `-menu` (the right-click
//!   menu); with `-split` at the end in a narrow pane beside another chat;
//!   `mix-dense-qp` and `mix-dense-qp-menu` in the box the dense grid shares.
//!   File cards (2026-11-28): `chat-file-cards` (a finished turn that
//!   created todo.md and edited two files: the turn's file cards),
//!   `chat-file-view` (the side view open on todo.md, rendered) and
//!   `chat-file-view-diff` (the side view on settings.rs with its diff).
//!   The files live in a demo folder in the run's own data folder.
//!   Images (2026-11-30): `chat-image-thumbs` (a finished turn that read a
//!   mock, took screenshots and made a logo: thumbnails on its activity
//!   lines, the mock under the sent message, a pasted image and a file in
//!   the composer), `image-viewer` (the full-screen viewer on its third
//!   image). The pictures are drawn into the run's own data folder.
//!   Message actions (2026-11-28): `message-actions` (the newest message's
//!   row: "2 minutes ago", Fork, Rewind, Edit, Copy), `rewind-menu` (its
//!   Rewind menu open), `rewind-confirm` (the "Restore both" confirm with
//!   made-up files), `edit-message` (the message in its edit box),
//!   `reply-actions` (the reply's Copy, Retry and time under an
//!   "Interrupted" turn). In memory only; nothing is rewound.
//!   Nexa restyle step 7, Settings rebuilt (2026-11-27, added, not run):
//!   `local-home`, `local-loading`, `local-arriving`,
//!   `local-working`, `local-missing`: a chat
//!   with a model on this PC (made up);
//!   `settings-providers` (the Providers list; `settings-harness`: scrolled
//!   to its "Keeping turns going" section), `settings-provider-detail`
//!   (Claude's detail view), `settings-secrets`, `settings-projects`,
//!   `settings-archived`, `settings-privacy`, `settings-feedback`,
//!   `settings-reset` (the Reset all question; nothing is reset),
//!   `settings-pet` (Settings › Pet). The old
//!   names still work and open the page that holds those settings now:
//!   `settings-agents`, `settings-accounts` and `settings-models`
//!   (Providers), `settings-chats` (Projects), `settings-keyboard`
//!   (Shortcuts), `settings-allow-rules` (Rules), `settings-updates` (About).
//!   Chat input (2026-11-28): `question-card` (the focused chat alone with
//!   a made-up agent question: one pick and one multi-select question,
//!   some options picked; nobody waits on it) and `composer-attachments`
//!   (the composer with an image and a file attached; nothing is sent).
//!   Nexa restyle step 8 (2026-11-27, added, not run): `welcome` (the
//!   first-run welcome screen, forced; Get started is not pressed).
//!   Chat management (2026-11-28, added): `archived-chats` (two chats
//!   archived, then Settings › Archived chats with Open, Restore and
//!   Delete per row), `archived-chats-confirm` (the first row's "Delete
//!   forever?" open; nothing is deleted), `handoff-search` (the Hand off
//!   dialog on Sun with "mer" typed in its chat search).
//!   Transcript rendering (2026-11-28): `chat-streaming-table` (the focused
//!   chat alone, a long reply with two tables streaming in at about 30
//!   deltas a second for about 12 s; with `BHIPPI_RENDER_STATS=1` the
//!   views drawn per second are printed), `chat-wide-table` (a finished
//!   reply with a table of long inline-code file names, chat alone) and
//!   `chat-wide-table-split` (the same in a narrow split pane).
//!   `splash`: the launch splash over the app window (cloaked meanwhile),
//!   with a start-up played to it, then the app comes out (about 2 s in
//!   all); `splash-slow`: one step takes 6 s, so it is explained.
//!   The run never installs the
//!   keyboard hook for Double-tap Ctrl Everywhere (it checks that).

use std::path::{Path, PathBuf};
use std::sync::PoisonError;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::{Duration, Instant};

use bhippi_core::SharedStore;
use bhippi_protocol::{AgentEvent, ChatStatus, WorkspaceMode};
use gpui::{App, AppContext as _, AsyncApp, Context, Window, WindowHandle};

use crate::shell::Shell;
use crate::shell::settings::Section;
use crate::workspace::{DEMO_AGENT, OpenMode, Workspace};

/// The smoke run's result, read by `main` after the app quits. 2 means it never finished.
pub static EXIT_CODE: AtomicI32 = AtomicI32::new(2);

pub fn run(
    window: WindowHandle<Shell>,
    store: SharedStore,
    default_agent: String,
    data_dir: PathBuf,
    cx: &mut App,
) {
    cx.spawn(async move |cx| {
        let (report, ok, handoff_target) =
            check(window, &store, &default_agent, &data_dir, cx).await;
        println!("SMOKE {report}");

        let hold =
            std::env::var("BHIPPI_SMOKE_HOLD_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
        if hold > 0 {
            let show = std::env::var("BHIPPI_SMOKE_SHOW").unwrap_or_default();
            let show = match show.as_str() {
                "model-block" | "paint-clay" => format!("pane-game-{show}"),
                _ => show,
            };
            if show == "glass-settings" {
                // Only the temporary smoke profile is changed.
                let _ = crate::prefs::set(&store, crate::prefs::THEME_KEY, "custom");
                let _ = crate::prefs::set(&store, crate::prefs::GLASS_TINT, "mint");
                let _ = window.update(cx, |_, _, cx| crate::prefs::apply_ui(&store, cx));
            }
            if let Ok(theme) = std::env::var("BHIPPI_SMOKE_THEME") {
                let _ = crate::prefs::set(&store, crate::prefs::THEME_KEY, &theme);
                let _ = window.update(cx, |_, _, cx| crate::prefs::apply_ui(&store, cx));
            }
            let _ = ws(window, cx, |workspace, window, cx| {
                let mercury = workspace
                    .chats()
                    .iter()
                    .find(|c| c.planet_name == "Mercury")
                    .map(|c| c.id.clone());
                match show.as_str() {
                    "overview" => workspace.set_overview(true, cx),
                    // The panel system: Mercury with one, two or three tool
                    // panels tiled by auto-fit; `organize` adds the popover.
                    "panels-2" | "panels-3" | "panels-4" | "organize" => {
                        let tabs = match show.as_str() {
                            "panels-2" => "terminal",
                            "panels-4" => "session+terminal+diff",
                            _ => "terminal+diff",
                        };
                        if let Some(id) = &mercury {
                            workspace.show_alone_with_tab(id, tabs, window, cx);
                        }
                    }
                    // The Usage panel beside Mercury, with made-up reports
                    // (nothing is saved).
                    "usage" => {
                        if let Some(id) = &mercury {
                            workspace.show_alone_with_tab(id, "usage", window, cx);
                        }
                        workspace.demo_usage(cx);
                    }
                    // Mercury alone with the right card column.
                    "right-cards" => {
                        if let Some(id) = &mercury {
                            workspace.show_alone_with_tab(id, "", window, cx);
                        }
                        workspace.set_right_column(true, cx);
                    }
                    "agents" => workspace.open_agent_menu(),
                    "add-menu" => workspace.demo_sidebar_menu(true, cx),
                    "app-menu" => workspace.demo_sidebar_menu(false, cx),
                    "bypass-confirm" => workspace.demo_bypass_confirm(),
                    "error-toast" => workspace.demo_error(cx),
                    // Four chats in panes, Neptune selected, Earth hovered.
                    "sidebar-states" => workspace.demo_sidebar_hover("Earth", cx),
                    "approval" => workspace.demo_approval("Run cargo test --workspace", cx),
                    "approval-long" => workspace.demo_approval(&long_command(), cx),
                    "approval-rule" => workspace.demo_approval_rule(cx),
                    "session-pr" => {
                        if let Some(id) = &mercury {
                            workspace.show_alone_with_tab(id, "session", window, cx);
                        }
                        workspace.demo_pull_request(cx);
                    }
                    // Made-up subagents (nothing runs them): the transcript's
                    // list and the Session pane, the task list, a subagent's steps.
                    "subagents" | "subagents-tasks" | "subagents-commands" | "subagents-ended"
                    | "subagent-detail" => {
                        if let Some(id) = &mercury {
                            workspace.show_alone_with_tab(id, "session", window, cx);
                        }
                        let what = show.trim_start_matches("subagents").trim_start_matches("subagent");
                        workspace.demo_subagents(what.trim_start_matches('-'), window, cx);
                    }
                    "sidebar-empty" | "first-run" | "first-run-open" => {
                        workspace.demo_no_projects(cx);
                    }
                    "first-run-panels" => workspace.demo_no_panels(cx),
                    // 0.1.10 layout (C4, added, not run): Multi-chat tiled with
                    // its side panel, a docked arrangement (one tall, the rest
                    // stacked), the drop preview (dock below), every open chat's
                    // Background tasks, the aurora working indicator.
                    "layout-multi" | "layout-docked" | "layout-dock-preview" => {
                        workspace.demo_layout(&show, window, cx);
                    }
                    // Multi-chat with the icon rail alone (U10: no panel
                    // beside it any more).
                    "layout-multi-rail" => {
                        workspace.demo_layout("layout-multi", window, cx);
                        workspace.demo_sidebar_mode(crate::workspace::SidebarMode::Rail, cx);
                        workspace.demo_status_dots(cx);
                    }
                    // Multi-chat with the Terminal (and Background tasks) opened
                    // beside the tiled chats: it must not hang the window.
                    "layout-multi-terminal" => {
                        workspace.demo_layout("layout-multi", window, cx);
                        workspace.demo_sidebar_mode(crate::workspace::SidebarMode::Rail, cx);
                        workspace.show_panel(crate::workspace::PaneTab::Tasks, window, cx);
                        workspace.show_panel(crate::workspace::PaneTab::Terminal, window, cx);
                    }
                    // UI fixes U11: seven chats in Multi-chat, tiled in
                    // balanced rows (four above, three below); `-resized`
                    // after a column divider and a row divider were dragged.
                    "multi-many" | "multi-many-resized" => {
                        workspace.demo_many_panes(7, show.ends_with("-resized"), window, cx);
                    }
                    // Any number of chats, tiled to fit the screen: 16
                    // (`multi-16`), and 24 (`multi-scroll`: more than fit,
                    // so the panels keep a usable size and scroll; shown
                    // scrolled to the last one opened).
                    "multi-16" => workspace.demo_many_panes(16, false, window, cx),
                    "multi-scroll" => workspace.demo_many_panes(24, false, window, cx),
                    // UI fixes U15: the first project's + menu open
                    // (`new-menu`); a terminal made from it, listed under the
                    // project (`new-terminal`); chats and tools side by side,
                    // the Terminal dragged below the first chat and dividers
                    // dragged (`panels-moved`); the same saved and put back as
                    // at a restart (`layout-restored`).
                    "new-menu" => workspace.demo_new_menu(window, cx),
                    // UI fixes U39: the strip of agents beside New chat, two
                    // of them not installed.
                    "agent-strip" => workspace.demo_agent_strip(cx),
                    "chats-kept" | "chats-kept-earlier" => {
                        workspace.demo_chats_kept(show == "chats-kept-earlier", window, cx);
                    }
                    "new-terminal" => {
                        let first = workspace.projects().first().map(|p| p.id.clone());
                        if let Some(first) = first {
                            workspace.new_project_terminal(&first, window, cx);
                        }
                    }
                    "panels-moved" | "layout-restored" => {
                        workspace.demo_panels_moved(show == "layout-restored", window, cx);
                    }
                    "tasks-all" => workspace.demo_tasks_all(window, cx),
                    "sidebar-aurora" => {
                        workspace.demo_sidebar_mode(crate::workspace::SidebarMode::Full, cx);
                        workspace.demo_status_dots(cx);
                    }
                    "layout-multi-aurora" => {
                        workspace.demo_layout("layout-multi", window, cx);
                        workspace.demo_status_dots(cx);
                    }
                    // Sub-chats and the graph: a made-up tree under Sun (nothing
                    // runs in it), every dot state, the sidebar's two widths, the
                    // avatar picker.
                    // The Tasks pane's team roster (plan SW12).
                    "tasks-team" => {
                        if let Some(id) =
                            workspace.chats().iter().find(|c| c.planet_name == "Sun").map(|c| c.id.clone())
                        {
                            workspace.show_alone_with_tab(&id, "session", window, cx);
                            workspace.demo_team_roster("Sun", window, cx);
                        }
                    }
                    "subchat-tree" => {
                        workspace.demo_subchat_tree("Sun", window, cx);
                        workspace.set_overview(false, cx);
                    }
                    "subchat-folded" => {
                        workspace.demo_subchat_tree("Sun", window, cx);
                        workspace.demo_fold("Sun", cx);
                    }
                    "subchat-dialog" => workspace.demo_subchat_dialog("Sun", window, cx),
                    "status-dots" => workspace.demo_status_dots(cx),
                    "status-dots-overview" => {
                        workspace.demo_status_dots(cx);
                        workspace.set_overview(true, cx);
                    }
                    // The owner's mix (docs/ui-mix-plan.md M1): the floating
                    // bar alone, with the first project's tree floating, and
                    // with that tree pinned beside the bar.
                    "mix-bar" | "mix-tree" | "mix-tree-pinned" => {
                        workspace.demo_layout("layout-multi", window, cx);
                        workspace.demo_status_dots(cx);
                        workspace.demo_tree(
                            (show.as_str() != "mix-bar").then_some(0),
                            show.as_str() == "mix-tree-pinned",
                            cx,
                        );
                    }
                    // M5: the model picker on a chat of an agent with
                    // several accounts (the demo agent has one: the
                    // rows show for real providers).
                    "mix-picker" => {
                        workspace.demo_layout("layout-multi", window, cx);
                        workspace.demo_tree(None, false, cx);
                        let focused = workspace.open_chats().1;
                        if let Some(view) = focused.and_then(|id| workspace.chat_view(&id).cloned())
                        {
                            // Made-up accounts and limit readings on the
                            // chat's own agent (in memory only).
                            let mut tiles = workspace.provider_options();
                            let own = workspace
                                .open_chats()
                                .1
                                .and_then(|id| workspace.hub().chat(&id).ok())
                                .map(|chat| chat.agent_id);
                            let agent = tiles
                                .iter()
                                .position(|t| Some(t.id.as_ref()) == own.as_deref());
                            if let Some(ix) = agent {
                                let mut base = tiles.remove(ix);
                                for model in &mut base.models {
                                    model.reasoning_efforts =
                                        ["low", "medium", "high", "xhigh", "max", "ultracode"]
                                            .map(String::from)
                                            .to_vec();
                                }
                                let window = |label: &str, used: f64| bhippi_protocol::LimitWindow {
                                    kind: String::new(),
                                    label: label.into(),
                                    used_pct: used,
                                    resets_at: None,
                                };
                                let account = |n: usize, label: &str, used: [f64; 3]| {
                                    let mut tile = base.clone();
                                    tile.account = Some(bhippi_ui::ProviderAccount {
                                        id: format!("demo-{n}").into(),
                                        label: label.to_string().into(),
                                        badge: n.to_string().into(),
                                    });
                                    tile.usage = Some(bhippi_ui::TileUsage(
                                        bhippi_protocol::LimitsSnapshot {
                                            agent_id: base.id.to_string(),
                                            plan: None,
                                            windows: vec![
                                                window("5-hour limit", used[0]),
                                                window("Weekly · all models", used[1]),
                                                window("Weekly · Large", used[2]),
                                            ],
                                            updated_at_ms: bhippi_protocol::now_ms(),
                                        },
                                    ));
                                    tile
                                };
                                let made = [
                                    account(1, "Personal · a•••@example.com", [38., 46., 20.]),
                                    account(2, "Work · w•••@example.com", [12., 84., 91.]),
                                ];
                                let adders = vec![(
                                    base.id.clone(),
                                    bhippi_ui::chat_view::picker_new_account::AccountAdd::SignIn,
                                )];
                                for (offset, tile) in made.into_iter().enumerate() {
                                    tiles.insert(ix + offset, tile);
                                }
                                view.update(cx, |v, cx| {
                                    v.set_providers(tiles, cx);
                                    v.set_account_adders(adders, cx);
                                });
                            }
                            view.update(cx, |v, cx| v.open_model_picker(window, cx));
                        }
                    }
                    // M6: the chat the Orchestrator is on, outlined.
                    "mix-named" => {
                        workspace.demo_many_panes(6, false, window, cx);
                        workspace.demo_tree(None, false, cx);
                        workspace.demo_named(cx);
                    }
                    // M4.2: the note after an archive, with Undo.
                    "mix-archived" => {
                        workspace.demo_layout("layout-multi", window, cx);
                        workspace.demo_tree(None, false, cx);
                        workspace.demo_archive_note(cx);
                    }
                    // M2: six and twelve chats as calm tiles beside the bar.
                    "mix-six" | "mix-twelve" | "mix-dense-ask" | "mix-dense-qp" | "mix-dense-qp-menu" => {
                        let count = if show.as_str() == "mix-six" { 6 } else { 12 };
                        workspace.demo_many_panes(count, false, window, cx);
                        workspace.demo_status_dots(cx);
                        workspace.demo_tree(None, false, cx);
                        if count == 12 {
                            workspace.demo_dense(show.as_str() == "mix-dense-ask", cx);
                        }
                        // The quality pass in the box the tiles share.
                        if let Some(state) = show.strip_prefix("mix-dense-qp")
                            && let Some(view) = workspace
                                .open_chats()
                                .1
                                .and_then(|id| workspace.chat_view(&id).cloned())
                        {
                            let demo = bhippi_ui::ChatDemo::Qp(bhippi_ui::QpShot::named(&format!(
                                "chat-qp{state}"
                            )));
                            view.update(cx, |v, cx| v.demo(demo, window, cx));
                        }
                    }
                    "mix-new-account" => {
                        workspace.demo_layout("layout-multi", window, cx);
                        workspace.demo_tree(None, false, cx);
                        let focused = workspace.open_chats().1;
                        if let Some(view) = focused.and_then(|id| workspace.chat_view(&id).cloned())
                        {
                            view.update(cx, |view, cx| view.demo_new_account(window, cx));
                        }
                    }
                    // The sidebar's two looks (in memory; the saved one is
                    // left alone).
                    "sidebar-collapsed" => workspace.demo_sidebar_collapsed(true, cx),
                    "sidebar-expanded" => {
                        workspace.demo_sidebar_collapsed(false, cx);
                        let first = workspace.projects().first().map(|p| p.id.clone());
                        if let Some(first) = first {
                            workspace.focus_project(&first, cx);
                        }
                    }
                    "sidebar-full" => {
                        workspace.demo_sidebar_mode(crate::workspace::SidebarMode::Full, cx)
                    }
                    "sidebar-rail" | "sidebar-mode-rail" => {
                        workspace.demo_sidebar_mode(crate::workspace::SidebarMode::Rail, cx)
                    }
                    "sidebar-mode-full" => {
                        workspace.demo_layout("layout-multi", window, cx);
                        workspace.demo_sidebar_mode(crate::workspace::SidebarMode::Full, cx);
                        workspace.demo_status_dots(cx);
                    }
                    "sidebar-mode-toggled" => {
                        workspace.demo_sidebar_mode(crate::workspace::SidebarMode::Full, cx);
                        workspace.demo_toggle_sidebar(cx);
                    }
                    "sidebar-search" | "sidebar-remove" | "sidebar-chat-menu" => {
                        workspace.demo_sidebar_mode(crate::workspace::SidebarMode::Full, cx);
                        workspace.demo_labelled(&show, window, cx);
                    }
                    // The icon picker beside the first project's icon: the
                    // pixel icons, or the vector tiles ("More icons").
                    "icon-picker" => {
                        workspace.demo_sidebar_mode(crate::workspace::SidebarMode::Full, cx);
                        workspace.demo_avatar_picker(false, cx);
                    }
                    "avatar-picker" => workspace.demo_avatar_picker(true, cx),
                    "icon-picker-row" => {
                        workspace.demo_sidebar_mode(crate::workspace::SidebarMode::Full, cx);
                        workspace.demo_avatar_picker_at_row(cx);
                    }
                    "icon-picker-rail" => {
                        workspace.demo_sidebar_mode(crate::workspace::SidebarMode::Rail, cx);
                        workspace.demo_avatar_picker(false, cx);
                    }
                    // Restyle step 5: the focused chat made up in memory.
                    "home" | "home-draft" | "chat-working" | "chat-failed" | "composer-queue" | "usage-limits"
                    | "question-card" | "composer-attachments" | "chat-activity" | "chat-steps"
                    | "chat-tasks" | "chat-rich" | "plan-card" | "chat-plan-live" | "chat-landing" | "message-actions" | "rewind-menu"
                    | "rewind-confirm" | "edit-message" | "reply-actions"
                    | "composer-slash" | "composer-mention"
                    | "chat-streaming-table" | "chat-wide-table" | "chat-wide-table-split"
                    | "chat-apps-headless" | "computer-stopped" | "computer-allowed" | "chat-permissions"
                    | "harness-notices"
                    | "local-home" | "local-loading" | "local-arriving" | "local-working" | "local-missing"
                    | "chat-widgets" | "chat-widget-timer"
                    | "chat-image-generating" | "chat-images-generating"
                    | "composer-long" | "composer-long-split" | "question-long"
                    | "question-long-split" | "chat-qp" | "chat-qp-split" | "chat-qp-off"
                    | "chat-qp-waiting" | "chat-qp-empty" | "chat-qp-review" | "chat-qp-paused"
                    | "chat-qp-done" | "chat-qp-menu" | "chat-qp-menu-split" => {
                        let demo = match show.as_str() {
                            qp if qp.starts_with("chat-qp") => {
                                let state = qp.trim_end_matches("-split");
                                bhippi_ui::ChatDemo::Qp(bhippi_ui::QpShot::named(state))
                            }
                            "chat-apps-headless" => bhippi_ui::ChatDemo::AppsHeadless,
                            "chat-permissions" => bhippi_ui::ChatDemo::Permissions,
                            "computer-stopped" => bhippi_ui::ChatDemo::ComputerStopped,
                            "harness-notices" => bhippi_ui::ChatDemo::HarnessNotices,
                            "local-home" => bhippi_ui::ChatDemo::LocalHome,
                            "local-loading" => bhippi_ui::ChatDemo::LocalLoading,
                            "local-arriving" => bhippi_ui::ChatDemo::LocalArriving,
                            "local-working" => bhippi_ui::ChatDemo::LocalWorking,
                            "local-missing" => bhippi_ui::ChatDemo::LocalMissing,
                            "chat-widgets" => bhippi_ui::ChatDemo::Widgets,
                            "chat-widget-timer" => bhippi_ui::ChatDemo::WidgetTimer,
                            "computer-allowed" => bhippi_ui::ChatDemo::ComputerAllowed,
                            "chat-image-generating" => bhippi_ui::ChatDemo::ImageGenerating,
                            "chat-images-generating" => bhippi_ui::ChatDemo::ImagesGenerating,
                            "message-actions" => bhippi_ui::ChatDemo::MessageActions,
                            "rewind-menu" => bhippi_ui::ChatDemo::RewindMenu,
                            "rewind-confirm" => bhippi_ui::ChatDemo::RewindConfirm,
                            "edit-message" => bhippi_ui::ChatDemo::EditMessage,
                            "reply-actions" => bhippi_ui::ChatDemo::ReplyActions,
                            "composer-slash" => bhippi_ui::ChatDemo::SlashMenu,
                            "composer-mention" => bhippi_ui::ChatDemo::MentionPicker,
                            "chat-streaming-table" => bhippi_ui::ChatDemo::StreamingTable,
                            "chat-wide-table" | "chat-wide-table-split" => {
                                bhippi_ui::ChatDemo::WideTable
                            }
                            "composer-long" | "composer-long-split" => {
                                bhippi_ui::ChatDemo::LongDraft
                            }
                            "question-long" | "question-long-split" => {
                                bhippi_ui::ChatDemo::QuestionLong
                            }
                            "home" => bhippi_ui::ChatDemo::Home,
                            "home-draft" => bhippi_ui::ChatDemo::HomeDraft,
                            "chat-working" => bhippi_ui::ChatDemo::Working,
                            "chat-failed" => bhippi_ui::ChatDemo::Failed,
                            "usage-limits" => bhippi_ui::ChatDemo::Limits,
                            "question-card" => bhippi_ui::ChatDemo::Question,
                            "chat-activity" => bhippi_ui::ChatDemo::Activity,
                            "chat-steps" => bhippi_ui::ChatDemo::Steps,
                            "chat-tasks" => bhippi_ui::ChatDemo::Tasks,
                            "chat-rich" => bhippi_ui::ChatDemo::Rich,
                            "plan-card" => bhippi_ui::ChatDemo::PlanCard,
                            "chat-plan-live" => bhippi_ui::ChatDemo::PlanLive,
                            "chat-landing" => bhippi_ui::ChatDemo::Landing,
                            "composer-attachments" => bhippi_ui::ChatDemo::Attachments,
                            _ => bhippi_ui::ChatDemo::Queue,
                        };
                        // The popover hangs off the composer's ring, which a
                        // narrow split pane hides: show the chat alone (and
                        // the question card and chips at a readable width).
                        if matches!(
                            show.as_str(),
                            "usage-limits"
                                | "question-card"
                                | "composer-attachments"
                                | "chat-activity"
                                | "chat-steps"
                                | "chat-tasks"
                                | "chat-rich"
                                | "plan-card"
                                | "chat-plan-live"
                                | "chat-landing"
                                | "message-actions"
                                | "rewind-menu"
                                | "rewind-confirm"
                                | "edit-message"
                                | "reply-actions"
                                | "composer-slash"
                                | "composer-mention"
                                | "home-draft"
                                | "chat-streaming-table"
                                | "chat-wide-table"
                                | "chat-apps-headless"
                                | "chat-permissions"
                                | "computer-stopped"
                                | "local-home"
                                | "local-loading"
                                | "local-arriving"
                                | "local-working"
                                | "local-missing"
                                | "harness-notices"
                                | "chat-widgets"
                                | "chat-widget-timer"
                                | "computer-allowed"
                                | "chat-image-generating"
                                | "chat-images-generating"
                                | "composer-long"
                                | "question-long"
                                | "chat-qp"
                                | "chat-qp-off"
                                | "chat-qp-waiting"
                                | "chat-qp-empty"
                                | "chat-qp-review"
                                | "chat-qp-paused"
                                | "chat-qp-done"
                                | "chat-qp-menu"
                        ) && let Some(id) = workspace.open_chats().1
                        {
                            workspace.show_alone_with_tab(&id, "", window, cx);
                        }
                        // Two chats side by side: the table in a narrow pane.
                        if show.ends_with("-split") {
                            let (open, focused) = workspace.open_chats();
                            if let Some(id) = focused.clone() {
                                workspace.show_alone_with_tab(&id, "", window, cx);
                            }
                            if let Some(other) = open.into_iter().find(|id| Some(id) != focused.as_ref())
                            {
                                workspace.open_chat(&other, crate::workspace::OpenMode::Split, window, cx);
                            }
                        }
                        if let Some(view) =
                            workspace.open_chats().1.and_then(|id| workspace.chat_view(&id).cloned())
                        {
                            view.update(cx, |v, cx| v.demo(demo, window, cx));
                        }
                        // The narrow pane shows the table, not the end of the reply.
                        if show == "chat-wide-table-split"
                            && let Some(view) = workspace
                                .open_chats()
                                .1
                                .and_then(|id| workspace.chat_view(&id).cloned())
                        {
                            view.update(cx, |v, cx| {
                                v.scroll_to_top(cx);
                                v.scroll_by(gpui::px(420.), cx);
                            });
                        }
                        // While the reply streams the chat is working, as for a real agent.
                        if show == "chat-streaming-table"
                            && let Some(id) = workspace.open_chats().1
                        {
                            workspace.demo_chat_running(&id, cx);
                        }
                    }
                    // File cards (2026-11-28): a turn that created todo.md and
                    // edited two files, in a demo folder of the run's own; the
                    // side view on the markdown file, or on an edit's diff.
                    "chat-file-cards" | "chat-file-view" | "chat-file-view-diff" => {
                        if let Some(id) = workspace.open_chats().1 {
                            workspace.show_alone_with_tab(&id, "", window, cx);
                            let open = match show.as_str() {
                                "chat-file-view" => Some(0),
                                "chat-file-view-diff" => Some(1),
                                _ => None,
                            };
                            workspace.demo_file_cards(&id, open, window, cx);
                        }
                    }
                    // The 3D file viewer (engine plan G1.16) in the side view:
                    // BHIPPI_SMOKE_MODEL, else a file of the test corpora
                    // (target/corpus, see docs/engine/g1-acceptance.md).
                    // `viewer-fbx-anim` plays its clip with the skeleton shown.
                    "viewer-model" | "viewer-gltf" | "viewer-fbx-anim" | "viewer-untextured"
                    | "viewer-large" => {
                        if let Some(id) = workspace.open_chats().1 {
                            workspace.show_alone_with_tab(&id, "", window, cx);
                        }
                        let corpus = match show.as_str() {
                            "viewer-gltf" => {
                                "target/corpus/gltf/Models/DamagedHelmet/glTF-Binary/DamagedHelmet.glb"
                            }
                            "viewer-fbx-anim" => {
                                "target/corpus/ufbx/data/blender_293_barbarian_7400_binary.fbx"
                            }
                            "viewer-untextured" => "target/corpus/gltf/Models/Box/glTF-Binary/Box.glb",
                            "viewer-large" => "target/corpus/gltf/Models/Sponza/glTF/Sponza.gltf",
                            _ => "",
                        };
                        let path = std::env::var("BHIPPI_SMOKE_MODEL").ok().or_else(|| {
                            std::env::current_dir()
                                .ok()
                                .map(|d| d.join(corpus))
                                .filter(|p| !corpus.is_empty() && p.exists())
                                .map(|p| p.to_string_lossy().into_owned())
                        });
                        if let Some(path) = path {
                            let card = bhippi_ui::file_cards::FileCard {
                                path,
                                action: bhippi_ui::file_cards::FileAction::Edited,
                                counts: None,
                                lines: Vec::new(),
                                proposed: false,
                            };
                            workspace.open_file_view(card, None, cx);
                        }
                    }
                    // A 3D file opened from the Files pane's tree: shown in
                    // the pane's reading area (engine plan G1.16a). The
                    // file is BHIPPI_SMOKE_MODEL; BHIPPI_SMOKE_CLIP picks a
                    // clip (a number) or opens the clip list ("menu").
                    "viewer-files" => {
                        if let Some(id) = workspace.open_chats().1 {
                            workspace.show_alone_with_tab(&id, "", window, cx);
                        }
                        if let Ok(path) = std::env::var("BHIPPI_SMOKE_MODEL") {
                            workspace.smoke_open_in_editor(&path, window, cx);
                        }
                    }
                    // The picture viewer (UI fixes U14) on samples made
                    // in code, in the Files pane (or the side view).
                    "picture-png" | "picture-zoom" | "picture-alpha" | "picture-gif"
                    | "picture-exr" | "picture-exr-layers" | "picture-dds" | "picture-svg"
                    | "picture-damaged" | "picture-unsupported" | "picture-side" => {
                        if let Some(id) = workspace.open_chats().1 {
                            workspace.show_alone_with_tab(&id, "", window, cx);
                        }
                        workspace.demo_pictures(&show, window, cx);
                    }
                    // Videos and sounds in the Files panel (video plan §14.6).
                    "files-videos" | "files-video" | "files-video-tree" | "files-sound"
                    | "files-video-side" => {
                        if let Some(id) = workspace.open_chats().1 {
                            workspace.show_alone_with_tab(&id, "", window, cx);
                        }
                        workspace.demo_films(&show, window, cx);
                    }
                    // The Video panel (video plan §14).
                    video if video.starts_with("video-") => {
                        if let Some(id) = workspace.open_chats().1 {
                            workspace.show_alone_with_tab(&id, "", window, cx);
                        }
                        workspace.demo_video(video, window, cx);
                    }
                    // The node editor (engine plan G3.31) on the ground recipe.
                    nodes if nodes.starts_with("nodes-") => {
                        if let Some(id) = workspace.open_chats().1 {
                            workspace.show_alone_with_tab(&id, "", window, cx);
                        }
                        workspace.demo_nodes(nodes, window, cx);
                    }
                    // The Draw editor (engine plan G3.21).
                    draw if draw.starts_with("draw-") => {
                        if let Some(id) = workspace.open_chats().1 {
                            workspace.show_alone_with_tab(&id, "", window, cx);
                        }
                        workspace.demo_draw(draw, window, cx);
                    }
                    "chat-image-thumbs" | "image-viewer" => {
                        if let Some(id) = workspace.open_chats().1 {
                            workspace.show_alone_with_tab(&id, "", window, cx);
                            workspace.demo_images(&id, show == "image-viewer", window, cx);
                        }
                    }
                    "machine-menu" => workspace.demo_bottom_menu(false, cx),
                    "filter-menu" => workspace.demo_bottom_menu(true, cx),
                    // The newest chat (unstarted) on an agent that cannot run:
                    // Codex signed out, Gemini not installed (on this PC).
                    // An open model that is not on this PC; run it without
                    // OpenCode in reach to see what a fresh PC shows.
                    "chat-open-model-missing" => {
                        let model = crate::local_models::models().last().map(|m| m.choice());
                        if let Some(id) = workspace.open_chats().1 {
                            let agent = Some(crate::local_models::AGENT);
                            workspace.choose(&id, agent, Some(model), None, None, None, cx);
                        }
                    }
                    "chat-signed-out" | "chat-not-installed" => {
                        let agent = if show == "chat-signed-out" { "codex" } else { "gemini" };
                        if let Some(id) = workspace.open_chats().1 {
                            workspace.choose(&id, Some(agent), Some(None), Some(None), None, None, cx);
                        }
                    }
                    // A shell that is not there: the Terminal pane's error state.
                    "pane-terminal-missing" => {
                        let missing = bhippi_terminal::ShellSpec {
                            kind: bhippi_terminal::ShellKind::GitBash,
                            program: PathBuf::from(r"C:\Bhippi\no-such-shell\bash.exe"),
                            args: Vec::new(),
                        };
                        let prefs = bhippi_terminal::TerminalPrefs {
                            shell: Some(missing),
                            ..Default::default()
                        };
                        workspace.set_terminal_prefs(prefs, cx);
                        if let Some(id) = &mercury {
                            workspace.show_alone_with_tab(id, "terminal", window, cx);
                        }
                    }
                    // Grok and Kimi switched off in Settings: the terminal's
                    // list of what to start leaves them out.
                    "pane-terminal-off" => {
                        for agent in ["grok", "kimi"] {
                            let _ = crate::prefs::set_provider_on(&store, agent, false);
                        }
                        workspace.providers_changed(cx);
                        if let Some(id) = &mercury {
                            workspace.show_alone_with_tab(id, "terminal", window, cx);
                        }
                    }
                    // A page that cannot load (nothing listens on port 9):
                    // Bhippi's error page instead of a blank pane.
                    "pane-browser-offline" => {
                        if let Some(id) = &mercury {
                            workspace.show_alone_with_tab(id, "browser", window, cx);
                            if let Some(web) = workspace.web() {
                                let _ = web.read(cx).host().open_tab(
                                    Some("http://127.0.0.1:9/"),
                                    bhippi_browser::TabOwner::User,
                                );
                            }
                        }
                    }
                    "site-prompt" | "download-bar" => {
                        if let Some(id) = &mercury {
                            workspace.show_alone_with_tab(id, "browser", window, cx);
                            if let Some(web) = workspace.web() {
                                let host = web.read(cx).host().clone();
                                let owner = bhippi_browser::TabOwner::Agent {
                                    chat_id: id.clone(),
                                    name: "Mercury".into(),
                                };
                                let page = bhippi_browser::data_url(DEMO_PAGE);
                                let _ = host.open_tab(Some(&page), owner);
                                if show == "site-prompt" {
                                    host.sites().demo_prompt(id, "Mercury", "example.com");
                                } else {
                                    use bhippi_browser::DownloadState;
                                    host.demo_download(
                                        "file.zip",
                                        "example.com",
                                        Some(12_400_000),
                                        DownloadState::Asking,
                                    );
                                    host.demo_download(
                                        "report.pdf",
                                        "docs.example.com",
                                        Some(2_000_000),
                                        DownloadState::Saving { received: 900_000 },
                                    );
                                    host.demo_download(
                                        "notes.txt",
                                        "example.com",
                                        Some(1_200),
                                        DownloadState::Done(bhippi_browser::default_downloads_dir().join("notes.txt")),
                                    );
                                }
                            }
                        }
                    }
                    "remove-worktree" => {
                        if let Some(id) = &mercury {
                            workspace.show_alone_with_tab(id, "session", window, cx);
                            workspace.demo_remove_worktree(id, true, cx);
                        }
                    }
                    "delete-chat" | "delete-chat-unsaved" => {
                        if let Some(id) = &mercury {
                            workspace.show_alone_with_tab(id, "session", window, cx);
                            workspace.demo_delete_chat(id, show == "delete-chat-unsaved", cx);
                        }
                    }
                    "remove-worktree-stale" => {
                        if let Some(id) = &mercury {
                            workspace.show_alone_with_tab(id, "session", window, cx);
                            workspace.demo_remove_broken_worktree(id, cx);
                        }
                    }
                    "missing-worktree" => {
                        if let Some(id) = &mercury {
                            workspace.show_alone_with_tab(id, "", window, cx);
                            workspace.demo_missing_worktree(id, cx);
                        }
                    }
                    "env-worktrees" => {
                        if let Some(id) = &mercury {
                            workspace.show_alone_with_tab(id, "", window, cx);
                            workspace.demo_user_worktree(id, data_dir.join("X-feature"), cx);
                        }
                    }
                    "provider-missing" => {
                        if let Some(id) = &mercury {
                            workspace.show_alone_with_tab(id, "", window, cx);
                            workspace.demo_provider_missing(id, cx);
                        }
                    }
                    "peer-notice" => {
                        if let Some(id) = &mercury {
                            workspace.show_alone_with_tab(id, "", window, cx);
                            workspace.demo_peer_editing(id, "Sun", cx);
                        }
                    }
                    pane if pane.starts_with("pane-") => {
                        // Mercury works in its own worktree; give it something to show.
                        // `pane-diff+terminal` stacks two panes.
                        let mercury = workspace
                            .chats()
                            .iter()
                            .find(|c| c.planet_name == "Mercury")
                            .map(|c| c.id.clone());
                        if let Some(id) = mercury {
                            if let Some(dir) = workspace.chat_folder(&id) {
                                let mut readme = readme_lines();
                                readme[2] = "Line 3, edited by the agent.".into();
                                readme.insert(3, "A line the agent added.".into());
                                readme[24] = "Line 24, also edited, and now long enough to run past the right edge of the pane, so it scrolls sideways (Shift+wheel) instead of being cut off.".into();
                                let _ =
                                    std::fs::write(dir.join("README.md"), readme.join("\n") + "\n");
                                if !show.starts_with("pane-game-daylight") {
                                let _ = std::fs::write(dir.join("notes.txt"), "a new file\n");
                                let _ = std::fs::create_dir_all(dir.join("src"));
                                let _ = std::fs::write(dir.join("src").join("main.rs"), DEMO_RUST);
                                }
                                // `pane-diff-long`, `pane-files-long`: long names and lines.
                                if show.ends_with("-long") {
                                    write_long_files(&dir);
                                }
                                // `pane-files-md-long`: a long Markdown file (U20).
                                if show == "pane-files-md-long" {
                                    let _ = std::fs::write(dir.join("GUIDE.md"), long_markdown(240));
                                }
                                // `pane-game-*` (not `-empty`): a small 3D game to play.
                                if show.starts_with("pane-game-daylight") {
                                    bhippi_game::templates::create(&dir, "daylight").expect("daylight demo");
                                    if show == "pane-game-daylight-materials" {
                                        daylight_materials(&dir);
                                    }
                                } else if let Some(game) = std::env::var_os("BHIPPI_SMOKE_GAME") {
                                    // Inside a folder of the project, as an app has it.
                                    copy_game(Path::new(&game), &dir.join("game"));
                                } else if show.starts_with("pane-game")
                                    && !matches!(
                                        show.as_str(),
                                        "pane-game-empty" | "pane-game-examples"
                                    )
                                {
                                    write_demo_game(&dir);
                                    // A game that cannot open: its error and the way out.
                                    if show == "pane-game-failed" {
                                        let _ = std::fs::write(dir.join("game.json"), "{ broken");
                                    }
                                    if ["tree", "hud", "prefab"]
                                        .iter()
                                        .any(|w| show.starts_with(&format!("pane-game-{w}")))
                                    {
                                        write_demo_parts(&dir);
                                    }
                                }
                            }
                            // `pane-code`: the Files pane on a Rust file, for syntax colours.
                            let code = show == "pane-code"
                                || show == "pane-code-agents"
                                || show.starts_with("pane-editor");
                            let tabs = match show.as_str() {
                                "pane-code" | "pane-code-agents" => "files".to_string(),
                                "pane-browser-marker" => "browser".to_string(),
                                editor if editor.starts_with("pane-editor") => "files".to_string(),
                                "pane-diff-split" | "pane-diff-search" | "pane-diff-hscroll"
                                | "pane-diff-split-hscroll" | "pane-diff-wrap"
                                | "pane-diff-long" | "pane-diff-search-far" => "diff".to_string(),
                                "pane-files-long" | "pane-files-md-code" | "pane-files-md-long" => {
                                    "files".to_string()
                                }
                                "pane-dev-server" | "pane-claude-voice" => "terminal".to_string(),
                                mobile if mobile.starts_with("pane-mobile") => "mobile".to_string(),
                                game if game.starts_with("pane-game") => "game".to_string(),
                                other => other.trim_start_matches("pane-").to_string(),
                            };
                            workspace.show_alone_with_tab(&id, &tabs, window, cx);
                            // `pane-mobile-<what>`: see `MobilePane::demo`.
                            if let Some(what) = show.strip_prefix("pane-mobile") {
                                workspace.demo_mobile(what.trim_start_matches('-'), window, cx);
                            }
                            // `pane-game-<what>`: see `GamePane::demo`.
                            if let Some(what) = show.strip_prefix("pane-game") {
                                workspace.demo_game(what.trim_start_matches('-'), cx);
                            }
                            match show.as_str() {
                                "pane-diff-split" => workspace.set_diff_split(true, window, cx),
                                "pane-diff-search" => workspace.demo_diff_search("line", window, cx),
                                // Long lines scrolled sideways (numbers stay put).
                                "pane-diff-hscroll" => {
                                    workspace.set_diff_wrap(false, window, cx);
                                    workspace.demo_diff_hscroll(260., cx);
                                }
                                "pane-diff-split-hscroll" => {
                                    workspace.set_diff_split(true, window, cx);
                                    workspace.set_diff_wrap(false, window, cx);
                                    workspace.demo_diff_hscroll(200., cx);
                                }
                                "pane-diff-wrap" => workspace.set_diff_wrap(true, window, cx),
                                // A hit far to the right: the lines scroll to it.
                                "pane-diff-search-far" => {
                                    workspace.demo_diff_search_later("sideways", window, cx)
                                }
                                "pane-diff-long" => workspace.demo_diff_branch(
                                    "feature/a-really-long-branch-name-for-the-diff-header-to-cut",
                                    cx,
                                ),
                                // A tab titled Claude (cmd, nothing signed in): the /voice tap hint.
                                "pane-claude-voice" => workspace.demo_claude_terminal(window, cx),
                                // A shell prints a dev server's address (only an echo).
                                "pane-dev-server" => workspace.demo_terminal_command(
                                    concat!(
                                        "Write-Output '  VITE v5.4  ready in 312 ms'; ",
                                        "Write-Output '  ->  Local:   http://localhost:5173/'\r"
                                    ),
                                    cx,
                                ),
                                _ => {}
                            }
                            if tabs == "files" {
                                if show.starts_with("pane-editor") {
                                    workspace.open_file("README.md", window, cx);
                                }
                                workspace.open_file(
                                    if show == "pane-files-long" {
                                        "src/components/settings-and-preferences/a-folder-with-a-rather-long-name/component_with_a_really_long_file_name_for_testing_ellipsis.rs"
                                    } else if show == "pane-files-md-long" {
                                        "GUIDE.md"
                                    } else if code {
                                        "src/main.rs"
                                    } else {
                                        "README.md"
                                    },
                                    window,
                                    cx,
                                );
                                if show.starts_with("pane-editor") {
                                    workspace.demo_editor(&show, window, cx);
                                }
                                // `pane-code-agents`: other chats on these files
                                // (plan SW16), fed through the real event path.
                                if show == "pane-code-agents" {
                                    workspace.demo_agents_on_files(&id, cx);
                                }
                                // README.md as code (Preview · Code switched;
                                // its long line 24 wraps to the pane).
                                // Scrolled part of the way down, as after some
                                // turns of the wheel.
                                if show == "pane-files-md-long" {
                                    workspace.demo_scroll_file(3000., cx);
                                }
                                if show == "pane-files" || show == "pane-files-md-code" {
                                    workspace.demo_markdown_mode(show == "pane-files", cx);
                                }
                            }
                            if tabs.split('+').any(|t| t == "browser")
                                && let Some(web) = workspace.web()
                            {
                                // As if Mercury's agent had opened it.
                                let owner = bhippi_browser::TabOwner::Agent {
                                    chat_id: id.clone(),
                                    name: "Mercury".into(),
                                };
                                let page = bhippi_browser::data_url(DEMO_PAGE);
                                let host = web.read(cx).host().clone();
                                let opened = host.open_tab(Some(&page), owner);
                                // `pane-browser-marker`: Mercury's marker on the
                                // page's Search button (plan SW15), measured on the
                                // real page once it has loaded.
                                if show == "pane-browser-marker"
                                    && let Ok(tab) = opened
                                {
                                    std::thread::spawn(move || demo_page_marker(&host, tab));
                                }
                            }
                        }
                    }
                    "handoff" => {
                        let sun = workspace.chats().iter().find(|c| c.planet_name == "Sun");
                        if let Some(id) = sun.map(|c| c.id.clone()) {
                            workspace.show_alone_with_tab(&id, "session", window, cx);
                            workspace.open_handoff(&id, window, cx);
                        }
                    }
                    // The dialog with "mer" typed in its chat search.
                    "handoff-search" => {
                        let sun = workspace.chats().iter().find(|c| c.planet_name == "Sun");
                        if let Some(id) = sun.map(|c| c.id.clone()) {
                            workspace.show_alone_with_tab(&id, "session", window, cx);
                            workspace.open_handoff(&id, window, cx);
                            workspace.demo_handoff_search("mer", cx);
                        }
                    }
                    "handoff-existing" => {
                        let sun = workspace.chats().iter().find(|c| c.planet_name == "Sun");
                        if let (Some(sun), Some(mercury)) = (sun.map(|c| c.id.clone()), &mercury) {
                            workspace.show_alone_with_tab(&sun, "session", window, cx);
                            workspace.open_handoff(&sun, window, cx);
                            workspace.set_handoff_destination(None, Some(mercury.clone()), cx);
                        }
                    }
                    "handoff-report" => {
                        let sun = workspace.chats().iter().find(|c| c.planet_name == "Sun");
                        if let Some(id) = sun.map(|c| c.id.clone()) {
                            workspace.show_alone_with_tab(&id, "session", window, cx);
                        }
                    }
                    "brief-card" => {
                        if let Some(id) = &mercury {
                            workspace.show_alone_with_tab(id, "session", window, cx);
                            // Scrolled to the brief Sun's agent wrote.
                            if let Some(view) = workspace.chat_view(id).cloned() {
                                view.update(cx, |v, cx| v.scroll_to_bottom(cx));
                            }
                        }
                    }
                    "handoff-card" | "handoff-source" => {
                        let target = handoff_target.clone().filter(|_| show == "handoff-card");
                        let sun = workspace.chats().iter().find(|c| c.planet_name == "Sun");
                        let id = target.or_else(|| sun.map(|c| c.id.clone()));
                        if let Some(id) = id {
                            workspace.show_alone_with_tab(&id, "session", window, cx);
                            // The "Continued from Sun" card sits above the brief.
                            if let Some(view) = workspace.chat_view(&id).cloned() {
                                view.update(cx, |v, cx| v.scroll_to_top(cx));
                            }
                        }
                    }
                    // A started chat whose agent this build lacks (an old
                    // "demo" chat): "<Agent> · Unavailable", picker unlocked.
                    "picker-unavailable" => {
                        if let Some(id) = &mercury {
                            workspace.choose(id, Some("retired"), Some(None), Some(None), None, None, cx);
                            if let Some(view) = workspace.chat_view(id).cloned() {
                                view.update(cx, |v, cx| v.open_model_picker(window, cx));
                            }
                        }
                    }
                    "models" | "modes" | "claude" => {
                        // The newest chat (Fresh App's, unstarted) shows the picker unlocked.
                        let focused = workspace.open_chats().1;
                        if show == "claude"
                            && let Some(id) = &focused
                        {
                            workspace.choose(id, Some("claude"), Some(None), Some(None), None, None, cx);
                        }
                        if let Some(view) = focused.and_then(|id| workspace.chat_view(&id).cloned())
                        {
                            view.update(cx, |v, cx| {
                                if show != "modes" {
                                    v.open_model_picker(window, cx)
                                } else {
                                    v.open_mode_menu(window, cx)
                                }
                            });
                        }
                    }
                    _ => {}
                }
                cx.notify();
            });
            let _ = window.update(cx, |shell, window, cx| match show.as_str() {
                "budget-reached" => {
                    // The run's chats spent $0.25 (a "usage" turn); a $0.20 budget is reached.
                    let locked = store.lock().unwrap_or_else(PoisonError::into_inner);
                    let mut settings =
                        bhippi_core::orchestrator::OrchestratorSettings::load(&locked);
                    settings.budget_cents = 20;
                    let _ = settings.save(&locked);
                    drop(locked);
                    shell.open_orchestrator(cx);
                }
                "settings-voice-devices" => {
                    shell.demo_voice_devices();
                    shell.open_settings(Section::Voice, cx);
                }
                "settings-voice-model" => {
                    shell.demo_voice_devices();
                    shell.demo_voice_model(bhippi_voice::model::ModelState::Downloading {
                        received: 49 * 1024 * 1024,
                        total: Some(141 * 1024 * 1024),
                    });
                    shell.open_settings(Section::Voice, cx);
                    // To Speech recognition and the model.
                    shell.scroll_settings_down(560.);
                }
                "orchestrator" | "orchestrator-pill" => {
                    shell.open_orchestrator(cx);
                    if show == "orchestrator" {
                        shell.demo_full_chat(cx);
                    }
                    shell.send_to_orchestrator(
                        "Plan the invoice tracker, then start its backend in Demo Project.",
                        cx,
                    );
                    if show == "orchestrator-pill" {
                        shell.demo_collapse_orchestrator(cx);
                    }
                }
                // The focused chat's composer dictating: made-up levels and
                // words (no mic is opened).
                "composer-dictating" => shell.demo_composer_dictating(cx),
                "orchestrator-docked" => {
                    shell.send_to_orchestrator(
                        "Plan the invoice tracker, then start its backend in Demo Project.",
                        cx,
                    );
                    shell.dock_orchestrator(window, cx);
                }
                // The top bar with the Terminal panel lit and its appearance
                // menu open; the shared components' gallery.
                "topbar" => shell.demo_topbar(window, cx),
                // The owner's mix M3: the title bar's "More tools" menu open.
                "mix-more" => shell.demo_more_tools(cx),
                "primitives" => shell.demo_primitives(cx),
                // The first-run welcome screen, forced (nothing is saved).
                "welcome" => shell.demo_welcome(cx),
                // The intro tour over the first-run window (U9.7).
                step if step.starts_with("tour-") => {
                    let n: usize = step["tour-".len()..].parse().unwrap_or(1);
                    shell.workspace().clone().update(cx, |w, cx| w.demo_no_projects(cx));
                    shell.demo_tour(n.saturating_sub(1), window, cx);
                }
                // The launch splash over the app window, then its finale onto it.
                "splash" | "splash-slow" => {
                    let (agents, projects) = shell.workspace().read_with(cx, |w, _| {
                        (crate::splash::boot::agents_line(w.agents()), w.projects().len())
                    });
                    let hwnd = crate::browser::window_hwnd(window);
                    crate::splash::demo(hwnd, agents, projects, show == "splash-slow", cx);
                }
                "organize" => shell.demo_organize(cx),
                "new-project" => shell.start_new_project(window, cx),
                "settings-general" | "glass-settings" => shell.open_settings(Section::General, cx),
                "settings-mobile" => shell.open_settings(Section::Mobile, cx),
                "settings-chats" => shell.open_settings(Section::Projects, cx),
                "settings-subchats" => {
                    shell.open_settings(Section::Projects, cx);
                    shell.scroll_settings_to_bottom();
                }
                "settings-permissions" => shell.open_settings(Section::Permissions, cx),
                "settings-bypass" => {
                    shell.open_settings(Section::Permissions, cx);
                    shell.demo_settings_confirm();
                }
                "settings-terminal" | "settings-terminal-cursor" => {
                    shell.open_settings(Section::Terminal, cx)
                }
                "settings-browser" => {
                    // Two made-up allowed sites, in memory only.
                    if let Some(web) = shell.web() {
                        web.host.sites().set_always(vec!["docs.rs".into(), "github.com".into()]);
                    }
                    shell.open_settings(Section::Browser, cx)
                }
                "settings-git" => shell.open_settings(Section::Git, cx),
                "settings-mcp" => {
                    // One made-up server of each kind; nothing is started.
                    let servers = [
                        crate::prefs::parse_mcp_server(
                            "files",
                            "npx -y @modelcontextprotocol/server-filesystem D:\\Projects",
                            &[],
                        ),
                        crate::prefs::parse_mcp_server("docs", "https://example.com/mcp", &[]),
                    ];
                    let servers: Vec<_> = servers.into_iter().filter_map(Result::ok).collect();
                    let _ = crate::prefs::save_mcp_servers(&store, &servers);
                    shell.open_settings(Section::McpServers, cx);
                }
                "settings-notifications" => shell.open_settings(Section::Notifications, cx),
                "settings-keyboard" => shell.open_settings(Section::Shortcuts, cx),
                // Settings › Keyboard waiting for new keys, with a conflict shown.
                "settings-keyboard-record" => {
                    shell.open_settings(Section::Shortcuts, cx);
                    shell.demo_recording_shortcut();
                }
                "settings-models" => shell.open_settings(Section::Providers, cx),
                // Two made-up rules on the first project (in the throwaway store).
                "settings-allow-rules" => {
                    let first = shell.workspace().read(cx).projects().first().map(|p| p.id.clone());
                    if let Some(project_id) = first {
                        let locked = store.lock().unwrap_or_else(PoisonError::into_inner);
                        let _ = bhippi_core::allow_rules::save(
                            &locked,
                            &project_id,
                            &["Bash(npm test)".into(), "Edit(src/**)".into()],
                        );
                    }
                    shell.open_settings(Section::Rules, cx);
                }
                // A made-up device code on screen; GitHub is not contacted.
                "settings-github" => {
                    shell.open_settings(Section::Git, cx);
                    shell.demo_github_flow();
                }
                "settings-about" => shell.open_settings(Section::About, cx),
                "settings-search" => {
                    shell.open_settings(Section::General, cx);
                    shell.demo_settings_search("scroll", cx);
                }
                // Long work under the load limit (engine plan G3.23).
                "load-card" => shell.load_card.update(cx, |c, cx| c.demo(cx)),
                "palette" => shell.demo_palette("", window, cx),
                "palette-query" => shell.demo_palette("mer", window, cx),
                "focus-settings" => shell.open_settings(Section::General, cx),
                "settings-agents" => shell.open_settings(Section::Providers, cx),
                "settings-orchestrator" => shell.open_settings(Section::Orchestrator, cx),
                "settings-memory" => {
                    shell.demo_memories(cx);
                    shell.open_settings(Section::Memory, cx);
                }
                "settings-voice-personality" => {
                    shell.open_settings(Section::Voice, cx);
                    shell.scroll_settings_down(980.);
                }
                // A made-up spoken exchange; no mic, no speech, no model.
                "voice-gist" => {
                    shell.open_orchestrator(cx);
                    shell.demo_full_chat(cx);
                    shell.demo_spoken_reply(cx);
                }
                "settings-voice" => shell.open_settings(Section::Voice, cx),
                "settings-engine" => shell.open_settings(Section::Engine, cx),
                // Settings › Voice at its Sound effects card (nothing plays).
                "settings-voice-sounds" => {
                    shell.open_settings(Section::Voice, cx);
                    shell.scroll_settings_down(1080.);
                }
                "settings-voice-wake" => {
                    shell.open_settings(Section::Voice, cx);
                    shell.scroll_settings_to_bottom();
                }
                "voice-listening" => {
                    // A made-up level stream; the mic is never opened.
                    shell.open_orchestrator(cx);
                    shell.demo_voice(cx);
                }
                // Computer use: its settings (left off), and the in-control
                // strip as it would look; nothing is captured or sent.
                "settings-computer" => {
                    shell.demo_allow_list(cx);
                    shell.open_settings(Section::ComputerUse, cx);
                }
                "computer-banner" | "computer-overlay" => shell.demo_computer(cx),
                // Settings › Computer use with Any app and the downloads
                // switch on (the warnings), scrolled to Safety; left off.
                "settings-computer-any" => {
                    shell.demo_allow_list(cx);
                    shell.demo_computer_any_app(cx);
                    shell.open_settings(Section::ComputerUse, cx);
                    shell.scroll_settings_down(520.);
                }
                // "Saturn wants to run Blender headless" (nobody waits on it).
                "apps-approval" => shell.demo_approval_card(cx),
                // The card for sending: Deny and Allow once only.
                "apps-approval-send" => shell.demo_send_card(cx),
                // The Orchestrator's Yes/No before it deletes a chat.
                "approval-delete-chat" => shell.demo_delete_chat_card(cx),
                // One Yes/No naming every archived chat it would delete.
                "approval-delete-archived" => shell.demo_delete_archived_card(cx),
                // A game's visual round (engine plan G3.24).
                "visual-round" => {
                    let folder = data_dir.clone();
                    shell.demo_round_card(&folder, cx);
                }
                // The Orchestrator's bar: just opened, and with a review.
                "orchestrator-bar" => {
                    shell.open_orchestrator(cx);
                }
                "orchestrator-answer" => {
                    shell.open_orchestrator(cx);
                    shell.send_to_orchestrator("What is on my plate today?", cx);
                }
                "orchestrator-working" => {
                    shell.open_orchestrator(cx);
                    shell.send_to_orchestrator("Be slow and tidy my downloads folder", cx);
                }
                "orchestrator-review" => {
                    shell.open_orchestrator(cx);
                    shell.demo_send_card(cx);
                }
                // Settings › Phone with a real QR code from a server on
                // 127.0.0.1 only (no LAN bind, no firewall prompt).
                "settings-phone" => shell.demo_phone(cx),
                // A whole spoken turn without a mic or a sound: the words go
                // to the demo agent and its answer is followed on the card.
                "voice-turn" => {
                    shell.open_orchestrator(cx);
                    shell.demo_voice(cx);
                    shell.demo_words("Be slow and tell me what we are doing right now", cx);
                }
                // The conversation card; no mic, no speech, no Deepgram.
                "voice-conversation" | "voice-thinking" | "voice-speaking" | "voice-ended" => {
                    use crate::shell::voice_talk::TalkPhase;
                    shell.open_orchestrator(cx);
                    shell.demo_talk(
                        match show.as_str() {
                            "voice-thinking" => TalkPhase::Thinking,
                            "voice-speaking" => TalkPhase::Speaking,
                            "voice-ended" => TalkPhase::Off,
                            _ => TalkPhase::Listening,
                        },
                        cx,
                    );
                }
                // Settings › Updates as the run left it (offline: no checks),
                // or with a made-up downloaded update and the title bar badge.
                "settings-updates" => shell.open_settings(Section::About, cx),
                "settings-updates-ready" | "settings-updates-notes" => {
                    shell.demo_updates();
                    shell.open_settings(Section::About, cx);
                    if show == "settings-updates-notes" {
                        shell.scroll_settings_to_bottom();
                    }
                }
                "update-badge" => shell.demo_updates(),
                "settings-accounts" => {
                    // One extra sign-in for Claude, inside the throwaway data folder.
                    let root = data_dir.join("profiles");
                    let core = shell.workspace().read(cx).core();
                    let _ = core.create_profile_account("claude", "Work", &root);
                    shell.demo_provider_detail("claude", cx);
                }
                "settings-providers" => shell.open_settings(Section::Providers, cx),
                // Get models, with made-up answers.
                "settings-get-models" => shell.demo_model_shop(cx),
                // Its last section: Keeping turns going (harness plan H1).
                "settings-harness" => {
                    shell.open_settings(Section::Providers, cx);
                    shell.scroll_settings_to_bottom();
                }
                "settings-provider-detail" => shell.demo_provider_detail("claude", cx),
                "settings-secrets" => shell.open_settings(Section::Secrets, cx),
                "settings-projects" => shell.open_settings(Section::Projects, cx),
                "settings-archived" => shell.open_settings(Section::ArchivedChats, cx),
                // Two chats archived first (in the throwaway store), with Open,
                // Restore and Delete on each row; `-confirm`: the first row's
                // "Delete forever?" open (nothing is deleted).
                "archived-chats" | "archived-chats-confirm" => {
                    let picked: Vec<String> = shell.workspace().read_with(cx, |w, _| {
                        let (open, _) = w.open_chats();
                        w.chats()
                            .iter()
                            .filter(|c| !open.contains(&c.id))
                            .take(2)
                            .map(|c| c.id.clone())
                            .collect()
                    });
                    shell.workspace().update(cx, |w, cx| {
                        for id in &picked {
                            w.archive_chat(id, window, cx);
                        }
                    });
                    shell.open_settings(Section::ArchivedChats, cx);
                    if show == "archived-chats-confirm" {
                        shell.demo_archived_delete_confirm(cx);
                    }
                }
                "settings-privacy" => shell.open_settings(Section::Privacy, cx),
                "settings-feedback" => shell.open_settings(Section::Feedback, cx),
                "settings-pet" => shell.open_settings(Section::Pet, cx),
                "settings-reset" => {
                    shell.open_settings(Section::General, cx);
                    shell.demo_reset_confirm();
                }
                _ => {}
            });
            // Keyboard focus as Tab leaves it: rings on, a few stops along.
            let tabs = match show.as_str() {
                "focus-settings" => Some(3),
                "focus-composer" => Some(1),
                "focus-sidebar" => Some(3),
                _ => None,
            };
            if let Some(tabs) = tabs {
                cx.background_executor().timer(Duration::from_millis(600)).await;
                let sidebar = show == "focus-sidebar";
                let _ = window.update(cx, |_, window, cx| {
                    bhippi_ui::focus::set_keyboard_active(true, cx);
                    if sidebar {
                        // From nothing focused, Tab starts at the sidebar's first row.
                        window.blur();
                    }
                    (0..tabs).for_each(|_| window.focus_next());
                });
            }
        }
        // Over the panel named in BHIPPI_SMOKE_OVER, the keys in BHIPPI_SMOKE_KEYS.
        if let Ok(keys) = std::env::var("BHIPPI_SMOKE_KEYS") {
            let over = std::env::var("BHIPPI_SMOKE_OVER").unwrap_or_default();
            cx.background_executor().timer(Duration::from_secs(8)).await;
            let places = ws(window, cx, |w, _, _| w.smoke_panels().0).unwrap_or_default();
            if let Some((_, (x, y))) = places.iter().find(|p| p.0 == over) {
                let at = gpui::point(gpui::px(*x), gpui::px(*y));
                send_pointer(window, at, cx);
            }
            press(window, cx, &keys).await;
        }
        let ok = crate::smoke_drive::run(window, cx).await && ok;
        let ok = crate::smoke_models::run(window, &store, cx).await && ok;
        #[cfg(feature = "press")]
        crate::smoke_press::run(cx).await;
        cx.background_executor().timer(Duration::from_millis(hold)).await;

        // Closing the last window quits the app; `main` then cleans up and exits with this code.
        EXIT_CODE.store(if ok { 0 } else { 1 }, Ordering::SeqCst);
        drop(store);
        let _ = window.update(cx, |_, window, _| window.remove_window());
    })
    .detach();
}

async fn check(
    window: WindowHandle<Shell>,
    store: &SharedStore,
    default_agent: &str,
    data_dir: &std::path::Path,
    cx: &mut AsyncApp,
) -> (serde_json::Value, bool, Option<String>) {
    let executor = cx.background_executor().clone();
    let timer = move |ms| executor.timer(Duration::from_millis(ms));
    // Let the first frame land so a rendering panic would surface before the checks.
    timer(400).await;

    let mut failures: Vec<String> = Vec::new();
    let agent = std::env::var("BHIPPI_SMOKE_AGENT").unwrap_or_else(|_| DEMO_AGENT.to_string());
    if agent == DEMO_AGENT && default_agent != DEMO_AGENT {
        failures.push("the demo agent executable is not next to the app".into());
    }
    let real_agent = agent != DEMO_AGENT;

    let dirs = ["Demo Project", "Second Project"].map(|name| data_dir.join(name));
    for dir in &dirs {
        let _ = std::fs::create_dir_all(dir);
    }
    // The first project is a git repo, so its second chat must get its own worktree.
    if let Err(err) = init_repo(&dirs[0]) {
        failures.push(format!("could not set up the test repo: {err}"));
    }

    // Two projects, two chats each, all four on screen.
    let chat_agent = agent.clone();
    let setup = ws(window, cx, |workspace, window, cx| {
        workspace.set_default_agent(&chat_agent);
        let mut names = Vec::new();
        let mut chat_ids = Vec::new();
        let mut projects = Vec::new();
        for dir in &dirs {
            let project = workspace.add_project(&dir.to_string_lossy(), window, cx);
            let project_id = project.as_ref().map(|p| p.id.clone()).unwrap_or_default();
            projects.extend(project.map(|p| p.name));
            for _ in 0..2 {
                if let Some(chat) = workspace.create_chat(&project_id, OpenMode::Split, window, cx)
                {
                    names.push(chat.planet_name);
                    chat_ids.push(chat.id);
                }
            }
        }

        // A failed action must surface as a visible error, not vanish.
        let bad = workspace.create_chat("no-such-project", OpenMode::Split, window, cx).is_some();
        let shown_error = workspace.error().map(str::to_string);
        // Seen; the made-up error must not sit over the screens shown later.
        workspace.dismiss_error(cx);

        // Everyone talks at once (one chat only with a real agent, to spare its usage).
        let talkers = if real_agent { &chat_ids[..1] } else { &chat_ids[..] };
        let sent = talkers
            .iter()
            .enumerate()
            .filter(|(i, id)| workspace.send_message(id, format!("hello from pane {}", i + 1)))
            .count();
        cx.notify();
        (projects, names, chat_ids, bad, shown_error, sent)
    });
    let Ok((projects, names, chat_ids, bad, shown_error, sent)) = setup else {
        let report = serde_json::json!({ "failures": ["window closed during setup"] });
        return (report, false, None);
    };

    if projects != ["Demo Project", "Second Project"] {
        failures.push(format!("unexpected projects: {projects:?}"));
    }
    if names != ["Sun", "Mercury", "Venus", "Earth"] {
        failures.push(format!("unexpected chat names: {names:?}"));
    }
    if bad || shown_error.is_none() {
        failures.push("creating a chat in an unknown project did not report an error".into());
    }
    let talkers: Vec<String> = if real_agent { chat_ids[..1].to_vec() } else { chat_ids.clone() };
    if sent != talkers.len() {
        failures.push(format!("only {sent} of {} messages could be sent", talkers.len()));
    }

    let panes = ws(window, cx, |workspace, _, _| workspace.open_chats()).ok();
    let (open, focused) = panes.unwrap_or_default();
    if open.len() != chat_ids.len() || open.iter().any(|id| !chat_ids.contains(id)) {
        failures.push(format!("expected all four chats on screen, got {} panes", open.len()));
    }
    if focused.as_ref() != chat_ids.last() {
        failures.push("the newest chat is not the focused pane".into());
    }

    // The second chat in the git project works in its own worktree; the first shares the folder.
    let deadline = Instant::now() + Duration::from_secs(30);
    while ws(window, cx, |w, _, _| chat_ids.iter().any(|id| w.is_preparing(id))).unwrap_or(false)
        && Instant::now() < deadline
    {
        timer(100).await;
    }
    let isolation = ws(window, cx, |w, _, _| {
        chat_ids
            .iter()
            .filter_map(|id| w.chats().iter().find(|c| &c.id == id))
            .map(|c| (c.workspace, c.branch.clone()))
            .collect::<Vec<_>>()
    })
    .unwrap_or_default();
    // A new worktree starts on a placeholder branch (`new-chat-…`); the planet
    // never names a branch. Its first finished turn names it for the work.
    let shape: Vec<(WorkspaceMode, bool)> = isolation
        .iter()
        .map(|(mode, branch)| {
            (*mode, branch.as_deref().is_some_and(|b| b.starts_with("new-chat-")))
        })
        .collect();
    let expected = [
        (WorkspaceMode::Shared, false),
        (WorkspaceMode::Worktree, true),
        (WorkspaceMode::Shared, false),
        (WorkspaceMode::Shared, false),
    ];
    if shape != expected
        || isolation.iter().any(|(_, b)| b.as_deref().is_some_and(|b| b.contains("mercury")))
    {
        failures.push(format!("unexpected workspaces: {isolation:?}"));
    }
    let worktree_dir = data_dir.join("worktrees");
    let worktree_exists = std::fs::read_dir(&worktree_dir)
        .ok()
        .and_then(|mut projects| projects.next())
        .and_then(Result::ok)
        .is_some_and(|project| project.path().join("mercury").join("README.md").is_file());
    if !worktree_exists {
        failures.push("the worktree for Mercury was not created on disk".into());
    }

    // Wait until every talking chat has replied and settled, in the store and on screen.
    let deadline = Instant::now() + Duration::from_secs(if real_agent { 120 } else { 30 });
    let mut results: Vec<(String, Vec<AgentEvent>, usize, ChatStatus, ChatStatus)> = Vec::new();
    loop {
        timer(100).await;
        results.clear();
        for chat_id in &talkers {
            let saved = store
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .list_events(chat_id)
                .unwrap_or_default();
            let read = ws(window, cx, |workspace, _, cx| {
                let view = workspace.chat_view(chat_id).map(|v| v.read(cx).transcript());
                let sidebar = workspace.chats().iter().find(|c| &c.id == chat_id).map(|c| c.status);
                (
                    view.map_or(0, |t| t.len()),
                    view.map_or(ChatStatus::Error, |t| t.status()),
                    sidebar.unwrap_or(ChatStatus::Error),
                )
            });
            let (items, view_status, sidebar_status) =
                read.unwrap_or((0, ChatStatus::Error, ChatStatus::Error));
            results.push((chat_id.clone(), saved, items, view_status, sidebar_status));
        }
        let all_done = results.iter().all(|(_, saved, _, view, sidebar)| {
            saved.iter().any(|e| matches!(e, AgentEvent::MessageDone { .. }))
                && *view == ChatStatus::Idle
                && *sidebar == ChatStatus::Idle
        });
        if all_done || Instant::now() > deadline {
            break;
        }
    }

    let mut replies = Vec::new();
    for (i, (chat_id, saved, items, view, sidebar)) in results.iter().enumerate() {
        let types: Vec<&str> = saved.iter().map(AgentEvent::type_name).collect();
        let reply = saved.iter().find_map(|e| match e {
            AgentEvent::MessageDone { text, .. } => Some(text.clone()),
            _ => None,
        });
        if reply.as_deref().is_none_or(str::is_empty) {
            failures.push(format!("chat {} got no reply; saved: {types:?}", i + 1));
        }
        let expected = format!("hello from pane {}", i + 1);
        if !matches!(saved.first(), Some(AgentEvent::UserMessage { text, .. }) if *text == expected)
        {
            failures.push(format!("chat {} did not save its own message first", i + 1));
        }
        if saved
            .iter()
            .any(|e| matches!(e, AgentEvent::MessageDelta { .. } | AgentEvent::Error { .. }))
        {
            failures.push(format!("chat {} saved unexpected events: {types:?}", i + 1));
        }
        if *items < 2 {
            failures.push(format!(
                "pane {} shows {items} items, expected a message and a reply",
                i + 1
            ));
        }
        if (*view, *sidebar) != (ChatStatus::Idle, ChatStatus::Idle) {
            failures
                .push(format!("chat {} did not settle: view {view:?}, sidebar {sidebar:?}", i + 1));
        }
        replies.push(serde_json::json!({ "chat": chat_id, "events": types, "reply": reply }));
    }

    // Mission Control must render with every chat, then hand back to the panes.
    let shown = ws(window, cx, |workspace, _, cx| {
        workspace.set_overview(true, cx);
        cx.notify();
    })
    .is_ok();
    timer(300).await;
    let back = ws(window, cx, |workspace, _, cx| {
        workspace.set_overview(false, cx);
        cx.notify();
        workspace.open_chats().0.len()
    });
    if !shown || back.ok() != Some(open.len()) {
        failures.push("Mission Control did not open and close cleanly".into());
    }

    // Picking a project (its tile or row) focuses one of its chats, the
    // project panel follows the focused pane, and no pane is left showing
    // a chat that is not its own.
    let picked = ws(window, cx, |workspace, window, cx| {
        let mut faults = workspace.pane_faults();
        let before = workspace.open_chats().1;
        let projects: Vec<String> = workspace.projects().iter().map(|p| p.id.clone()).collect();
        for project in projects.iter().chain(projects.iter().rev()) {
            workspace.pick_project(project, window, cx);
            if workspace.focused_project_id().as_ref() != Some(project) {
                faults.push("a picked project did not get the focused pane".into());
            }
            faults.extend(workspace.pane_faults());
        }
        // Clicking into another pane brings its project to the panel.
        for chat in workspace.open_chats().0 {
            workspace.open_chat(&chat, OpenMode::Replace, window, cx);
            faults.extend(workspace.pane_faults());
        }
        if let Some(chat) = before {
            workspace.open_chat(&chat, OpenMode::Replace, window, cx);
        }
        faults
    });
    match picked {
        Ok(faults) => failures.extend(faults.into_iter().map(|f| format!("selection: {f}"))),
        Err(_) => failures.push("window closed while picking projects".into()),
    }

    // The built-in browser through its MCP server, as an agent would use it
    // (a local page, so no network): tools/list answers, the page is read,
    // and the tab is labelled with the calling chat's planet name.
    let endpoint = window
        .update(cx, |shell, _, _| shell.mcp().map(|m| (m.host_port(), m.token().to_string())))
        .ok()
        .flatten();
    let mut browser = serde_json::Value::Null;
    match endpoint {
        None => failures.push("the built-in browser or its MCP server did not start".into()),
        Some((host, token)) => {
            let chat = chat_ids.first().cloned().unwrap_or_default();
            if std::env::var_os("BHIPPI_SMOKE_WEB").is_some() {
                // Real sites: nobody is there to allow each one. Only the
                // run's own throwaway chat is changed.
                let mode = Some(bhippi_protocol::PermissionMode::FullAuto);
                let _ = ws(window, cx, |workspace, _, cx| {
                    workspace.choose(&chat, None, None, None, mode, None, cx);
                });
            }
            let task =
                cx.background_executor().spawn(async move { mcp_check(&host, &token, &chat) });
            match task.await {
                Ok(report) => browser = report,
                Err(err) => failures.push(format!("browser MCP: {err}")),
            }
            let labels = window
                .update(cx, |shell, _, _| {
                    let host = shell.web().map(|w| w.host.clone());
                    let tabs = host.as_ref().map(|h| h.tabs()).unwrap_or_default();
                    let labels: Vec<String> = tabs
                        .iter()
                        .filter_map(|t| t.owner.agent_name().map(String::from))
                        .collect();
                    // Leave the browser empty for whatever is shown next.
                    if let Some(host) = host {
                        tabs.iter().for_each(|t| host.close_tab(t.id));
                    }
                    labels
                })
                .unwrap_or_default();
            if labels.first().map(String::as_str) != Some("Sun") {
                failures.push(format!("the agent's tab is not labelled Sun: {labels:?}"));
            }
            browser["tabLabels"] = serde_json::json!(labels);
        }
    }

    // A handoff through the dialog, as the user would: Sun's work goes to a
    // new demo chat, which starts with the brief; both chats link to each other.
    let mut handoff = serde_json::Value::Null;
    let mut handoff_target = None;
    if !real_agent {
        match handoff_check(window, store, &chat_ids[0], &timer, cx).await {
            Ok((report, target)) => {
                handoff = report;
                handoff_target = Some(target);
            }
            Err(err) => failures.push(format!("handoff: {err}")),
        }
        // Sun's own agent writes the brief, and the work goes to the
        // existing chat Mercury, which reports back to Sun.
        match handoff_existing_check(window, store, &chat_ids[0], &chat_ids[1], &timer, cx).await {
            Ok(report) => handoff["existing"] = report,
            Err(err) => failures.push(format!("handoff to an existing chat: {err}")),
        }
    }

    // The Orchestrator: open the bubble (its run uses the demo agent here),
    // then use its MCP tools as its agent would: chat_spawn → chat_result.
    let mut orchestrator = serde_json::Value::Null;
    if !real_agent {
        {
            let locked = store.lock().unwrap_or_else(PoisonError::into_inner);
            let settings = bhippi_core::orchestrator::OrchestratorSettings {
                agent: DEMO_AGENT.into(),
                ..Default::default()
            };
            if let Err(err) = settings.save(&locked) {
                failures.push(format!("could not save the Orchestrator settings: {err}"));
            }
        }
        // The bubble opens in its own window, at the top centre.
        let expected = cx.update(|cx| crate::shell::bubble::top_centre(cx)).ok();
        let opened = window
            .update(cx, |shell, _, cx| {
                shell.open_orchestrator(cx);
                let id = shell.orchestrator_chat().map(String::from);
                (shell.is_orchestrator_open(), id)
            })
            .ok();
        let main: gpui::AnyWindowHandle = window.into();
        let mut bubble = None;
        for _ in 0..30 {
            timer(100).await;
            bubble = window.update(cx, |shell, _, _| shell.bubble_window()).ok().flatten();
            if bubble.is_some() {
                break;
            }
        }
        timer(300).await;
        let placed =
            bubble.and_then(|b| b.update(cx, |_, w, _| crate::shell::bubble::place_of(w)).ok());
        let at_top = matches!((expected, placed), (Some(s), Some(p))
            if (s.0 - p.0).abs() <= 2. && (s.1 - p.1).abs() <= 2.);
        if bubble.is_none() || bubble == Some(main) || !at_top {
            failures.push(format!(
                "the bubble window: {:?} (app window {:?}), expected at {expected:?}, opened at {placed:?}",
                bubble.map(|b| b.window_id()),
                main.window_id()
            ));
        }
        let bubble_report = serde_json::json!({
            "ownWindow": bubble.is_some() && bubble != Some(main),
            "expectedAt": expected.map(|s| [s.0, s.1]),
            "openedAt": placed.map(|p| [p.0, p.1]),
        });
        let endpoint = window
            .update(cx, |shell, _, _| shell.mcp().map(|m| (m.host_port(), m.token().to_string())))
            .ok()
            .flatten();
        match (opened, endpoint) {
            (Some((true, Some(lead))), Some((host, token))) => {
                let lead_id = lead.clone();
                let check_store = store.clone();
                let task = cx.background_executor().spawn(async move {
                    orchestrator_check(&host, &token, &lead_id, "Demo Project", &check_store)
                });
                match task.await {
                    Ok(report) => orchestrator = report,
                    Err(err) => failures.push(format!("orchestrator MCP: {err}")),
                }
                // The spawned chat shows in its project's sidebar, marked as the Orchestrator's.
                timer(300).await;
                let marked = ws(window, cx, |w, _, _| {
                    w.chats().iter().any(|c| {
                        c.origin == bhippi_protocol::ChatOrigin::Orchestrator
                            && c.parent_chat_id.as_deref() == Some(lead.as_str())
                    })
                });
                if marked.ok() != Some(true) {
                    failures.push("the spawned chat is not in the sidebar".into());
                }
                orchestrator["leadHidden"] = serde_json::json!(
                    ws(window, cx, |w, _, _| !w.chats().iter().any(|c| c.id == lead)).ok()
                );
            }
            other => failures.push(format!("the Orchestrator did not open: {other:?}")),
        }
        orchestrator["bubble"] = bubble_report;
        let _ = window.update(cx, |shell, _, cx| shell.close_orchestrator(cx));
        // Closed: it fades and its window goes; the app window stays.
        let mut gone = false;
        for _ in 0..30 {
            timer(100).await;
            gone =
                window.update(cx, |shell, _, _| shell.bubble_window().is_none()).unwrap_or(false);
            if gone {
                break;
            }
        }
        if !gone {
            failures.push("the bubble window did not close".into());
        }

        // Double-tap Ctrl Everywhere turned on: the smoke run still never
        // installs the keyboard hook.
        let hook = window.update(cx, |shell, window, cx| {
            let saved = {
                let locked = store.lock().unwrap_or_else(PoisonError::into_inner);
                let mut settings = bhippi_core::orchestrator::OrchestratorSettings::load(&locked);
                settings.double_ctrl_everywhere = true;
                settings.save(&locked).is_ok()
            };
            shell.apply_orchestrator_settings(window, cx);
            let installed = shell.global_ctrl_installed();
            let locked = store.lock().unwrap_or_else(PoisonError::into_inner);
            let mut settings = bhippi_core::orchestrator::OrchestratorSettings::load(&locked);
            settings.double_ctrl_everywhere = false;
            let _ = settings.save(&locked);
            drop(locked);
            shell.apply_orchestrator_settings(window, cx);
            (saved, installed)
        });
        match hook {
            Ok((true, false)) => orchestrator["hookInstalled"] = serde_json::json!(false),
            other => failures.push(format!("the keyboard hook in the smoke run: {other:?}")),
        }
    }

    // The app window is a normal window of the fixed smoke size, drawing its
    // own title bar; a new project gets a folder and a repo.
    let frame = window
        .update(cx, |_, window, _| {
            let b = window.bounds();
            (
                f32::from(b.size.width).round(),
                f32::from(b.size.height).round(),
                window.is_maximized(),
            )
        })
        .ok();
    let (w, h) = crate::shell::window_state::smoke_size();
    if frame != Some((w, h, false)) {
        failures.push(format!("the app window is {frame:?}, expected {w}x{h}, not maximised"));
    }
    let projects_root = data_dir.join("projects");
    let created = window.update(cx, |shell, window, cx| {
        shell.set_projects_root(projects_root.clone());
        shell.start_new_project(window, cx);
        let made = shell.create_project("Fresh App", window, cx);
        let bad = shell.create_project("bad:name", window, cx);
        (made, bad.is_err(), shell.is_new_project_open())
    });
    let fresh = projects_root.join("Fresh App");
    match &created {
        Ok((Ok(path), true, false)) if *path == fresh && fresh.join(".git").is_dir() => {}
        other => failures.push(format!("creating a project failed: {other:?}")),
    }
    let fresh_chat = ws(window, cx, |w, _, _| {
        let project = w.projects().iter().find(|p| p.name == "Fresh App").map(|p| p.id.clone());
        project.is_some_and(|id| w.chats().iter().any(|c| c.project_id == id))
    });
    if fresh_chat.ok() != Some(true) {
        failures.push("the new project did not get a first chat".into());
    }

    // Settings › Archived chats: the new project's chat is archived, restored
    // to its project's list, archived again and deleted for good.
    let archived = ws(window, cx, |w, window, cx| {
        let project = w.projects().iter().find(|p| p.name == "Fresh App").map(|p| p.id.clone())?;
        let chat = w.chats().iter().find(|c| c.project_id == project).map(|c| c.id.clone())?;
        let listed = |w: &crate::workspace::Workspace| w.chats().iter().any(|c| c.id == chat);
        w.archive_chat(&chat, window, cx);
        let hidden = !listed(w);
        let restored = w.restore_chat(&chat, false, window, cx) && listed(w);
        w.archive_chat(&chat, window, cx);
        let delete = w.delete_chat_forever(&chat, false, window, cx);
        Some((hidden, restored, delete, chat))
    });
    let archived = match archived {
        Ok(Some((hidden, restored, delete, chat))) => {
            Some((hidden, restored, delete.await.map_err(|e| e.to_string()), chat))
        }
        _ => None,
    };
    match archived {
        Some((true, true, Ok(_), chat))
            if store
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .chat(&chat)
                .ok()
                .flatten()
                .is_none() => {}
        other => failures.push(format!("archived chats: {other:?}")),
    }

    // Voice is never started in the smoke run, so the mic stays closed; and on a
    // fresh install every voice feature is off.
    let (voice_running, mic_live) = window
        .update(cx, |shell, _, _| (shell.voice_running(), shell.mic_live()))
        .unwrap_or((true, true));
    let voice_settings =
        bhippi_voice::VoiceSettings::load(&store.lock().unwrap_or_else(PoisonError::into_inner));
    let defaults_off = voice_settings == bhippi_voice::VoiceSettings::default()
        && !voice_settings.input
        && !voice_settings.always_listening();
    if voice_running || mic_live || !defaults_off {
        failures.push(format!(
            "voice: running {voice_running}, mic live {mic_live}, defaults off {defaults_off}"
        ));
    }
    let voice = serde_json::json!({
        "running": voice_running, "micLive": mic_live, "defaultsOff": defaults_off,
    });

    // Updates: the smoke run never checks, and offline nothing may even try;
    // "Check now" offline is refused before any request.
    let offline = bhippi_updater::offline();
    let update_state = window
        .update(cx, |shell, _, cx| {
            shell.check_updates(true, cx);
            format!("{:?}", shell.update_check_state())
        })
        .unwrap_or_default();
    let update_requests = bhippi_updater::http::requests_sent();
    let expected_state = if offline { "Offline" } else { "Skipped" };
    if update_requests != 0 || (offline && update_state != expected_state) {
        failures.push(format!(
            "updates: state {update_state}, {update_requests} requests (offline {offline})"
        ));
    }
    let updates = serde_json::json!({
        "offline": offline, "state": update_state, "requests": update_requests,
    });

    // The code editor's keys reach the code in the Files pane and in a
    // chat's side view (Backspace and Delete once did nothing there).
    let editor_keys = editor_keys_check(window, data_dir, cx).await;
    if let Err(err) = &editor_keys {
        failures.push(format!("editor keys: {err}"));
    }

    // Tab goes through the chats, and Ctrl+Space fills the window with the
    // panel under the pointer.
    let switching = switching_check(window, cx).await;
    if let Err(err) = &switching {
        failures.push(format!("switching: {err}"));
    }

    // Live widgets: the AI's tool starts a timer in a chat on screen, its
    // card's Pause goes through the workspace, and both land in the store
    // and the card (docs/chat-widgets-plan.md).
    let widgets = widgets_check(window, cx).await;
    if let Err(err) = &widgets {
        failures.push(format!("widgets: {err}"));
    }

    // Toasts show Bhippi's logo: the id names a logo file that exists.
    #[cfg(windows)]
    let toast_logo = match crate::notify::toast_logo() {
        Ok((icon, true)) if icon.ends_with(".png") => serde_json::json!(icon),
        other => {
            failures.push(format!("toast logo: {other:?}"));
            serde_json::json!(format!("{other:?}"))
        }
    };
    #[cfg(not(windows))]
    let toast_logo = serde_json::Value::Null;
    let ok = failures.is_empty();
    let report = serde_json::json!({
        "toastLogo": toast_logo,
        "widgets": widgets.as_ref().map_or_else(|e| serde_json::json!(e), Clone::clone),
        "editorKeys": editor_keys.is_ok(),
        "switching": switching.is_ok(),
        "updates": updates,
        "window": frame.map(|(w, h, maximized)| serde_json::json!({ "size": [w, h], "maximized": maximized })),
        "version": env!("CARGO_PKG_VERSION"),
        "agent": agent,
        "projects": projects,
        "chats": names,
        "panes": open.len(),
        "workspaces": isolation.iter().map(|(m, b)| format!("{} {}", m.as_str(), b.clone().unwrap_or_default())).collect::<Vec<_>>(),
        "shownError": shown_error,
        "browser": browser,
        "handoff": handoff,
        "orchestrator": orchestrator,
        "voice": voice,
        "replies": replies,
        "failures": failures,
    });
    (report, ok, handoff_target)
}

/// Gives the window a real pointer message at once; the user's pointer is not
/// touched. Keys pressed before the next wait see it there, even with the
/// user's pointer resting over the window. Not for use inside an update: the
/// window answers the message by updating itself.
#[cfg(windows)]
fn send_pointer(
    window: WindowHandle<Shell>,
    at: gpui::Point<gpui::Pixels>,
    cx: &mut AsyncApp,
) -> bool {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_MOUSEMOVE};

    let Ok((hwnd, scale)) = window
        .update(cx, |_, window, _| (crate::browser::window_hwnd(window), window.scale_factor()))
    else {
        return false;
    };
    let part = |v: gpui::Pixels| u32::from((f32::from(v) * scale).round() as i16 as u16);
    let place = part(at.y) << 16 | part(at.x);
    // SAFETY: the window is this thread's own and open; the message holds no pointers.
    unsafe {
        SendMessageW(
            HWND(hwnd as _),
            WM_MOUSEMOVE,
            Some(WPARAM(0)),
            Some(LPARAM(place as i32 as isize)),
        );
    }
    let to = window.update(cx, |_, window, _| window.mouse_position() - at);
    to.is_ok_and(|to| f32::from(to.x).abs() < 2. && f32::from(to.y).abs() < 2.)
}

#[cfg(not(windows))]
fn send_pointer(_: WindowHandle<Shell>, _: gpui::Point<gpui::Pixels>, _: &mut AsyncApp) -> bool {
    false
}

/// Tab and Shift+Tab with the message box focused go round the chats on
/// screen; Ctrl+Space with the pointer over a panel gives it the window,
/// whichever panel has the keyboard, and again brings the others back.
async fn widgets_check(
    window: WindowHandle<Shell>,
    cx: &mut AsyncApp,
) -> Result<serde_json::Value, String> {
    use bhippi_protocol::widgets::{Widget, WidgetCommand};
    let (hub, chat) =
        ws(window, cx, |w, _, _| (w.hub(), w.open_chats().1)).map_err(|e| e.to_string())?;
    let chat = chat.ok_or("no chat on screen")?;
    // What `chat_timer start` does.
    hub.widget_create(&chat, "smoke-timer", Widget::timer("Smoke"))?;
    let started = hub.widget_command(&chat, "smoke-timer", &WidgetCommand::Start, None)?;
    cx.background_executor().timer(Duration::from_millis(300)).await;
    // The card's Pause, as a click emits it.
    let revision = started["revision"].as_i64().unwrap_or(0);
    ws(window, cx, |w, _, cx| {
        if let Some(view) = w.chat_view(&chat).cloned() {
            view.update(cx, |_, cx| {
                cx.emit(bhippi_ui::ChatViewEvent::Widget {
                    widget_id: "smoke-timer".into(),
                    revision,
                    command: WidgetCommand::Stop,
                })
            });
        }
    })
    .map_err(|e| e.to_string())?;
    cx.background_executor().timer(Duration::from_millis(300)).await;
    let saved = hub.widget_read(&chat, "smoke-timer")?;
    if saved["running"] != false || saved["revision"] != revision + 1 {
        return Err(format!("Pause did not reach the store: {saved}"));
    }
    // A stale press (the old revision) is refused, not applied twice.
    if hub.widget_command(&chat, "smoke-timer", &WidgetCommand::Start, Some(revision)).is_ok() {
        return Err("a stale press was applied".into());
    }
    let shown = ws(window, cx, |w, _, cx| {
        w.chat_view(&chat).map(|view| {
            view.read(cx).transcript().items().iter().find_map(|item| match item {
                bhippi_ui::transcript::TranscriptItem::Widget(card) if card.id == "smoke-timer" => {
                    Some(card.revision)
                }
                _ => None,
            })
        })
    })
    .map_err(|e| e.to_string())?
    .flatten();
    if shown != Some(revision + 1) {
        return Err(format!("the card shows revision {shown:?}, not {}", revision + 1));
    }
    Ok(serde_json::json!({ "revision": revision + 1, "paused": true, "card": true }))
}

async fn switching_check(window: WindowHandle<Shell>, cx: &mut AsyncApp) -> Result<(), String> {
    let look =
        |cx: &mut AsyncApp| ws(window, cx, |w, _, _| w.smoke_panels()).map_err(|e| e.to_string());
    let (places, filled, first) = look(cx)?;
    if places.len() < 2 || filled.is_some() {
        return Err(format!("expected several panels side by side: {places:?}, {filled:?}"));
    }
    let _ = ws(window, cx, |w, window, cx| w.open_chat(&first, OpenMode::Replace, window, cx));
    cx.background_executor().timer(Duration::from_millis(250)).await;
    press(window, cx, "tab").await;
    let second = look(cx)?.2;
    if second == first {
        return Err("Tab stayed on the same chat".into());
    }
    press(window, cx, "shift-tab").await;
    let back = look(cx)?.2;
    if back != first {
        return Err(format!("Shift+Tab went to {back}, not back to {first}"));
    }
    if !cfg!(windows) {
        return Ok(()); // No way to place the pointer without moving the user's.
    }
    let mut tried = 0;
    for (name, _) in &places {
        // Where it is now: more panels than fit scroll as one is focused.
        let Some((_, (x, y))) = look(cx)?.0.into_iter().find(|(n, _)| n == name) else {
            return Err(format!("{name} is gone"));
        };
        let at = gpui::point(gpui::px(x), gpui::px(y));
        let seen = window
            .update(cx, |_, window, _| {
                let size = window.viewport_size();
                at.x > gpui::px(0.)
                    && at.y > gpui::px(60.)
                    && at.x < size.width
                    && at.y < size.height
            })
            .unwrap_or(false);
        if !seen {
            continue; // Scrolled out of view.
        }
        tried += 1;
        if !send_pointer(window, at, cx) {
            return Err(format!("the pointer did not reach {name}"));
        }
        press(window, cx, "ctrl-space").await;
        let (now, filled, _) = look(cx)?;
        if filled.as_ref() != Some(name) || now.len() != 1 {
            return Err(format!("Ctrl+Space over {name} filled the window with {filled:?}"));
        }
        press(window, cx, "ctrl-space").await;
        let (now, filled, _) = look(cx)?;
        if filled.is_some() || now.len() != places.len() {
            return Err(format!("Ctrl+Space did not bring the panels back from {name}"));
        }
    }
    if tried < 2 {
        return Err(format!("only {tried} of {} panels were in view", places.len()));
    }
    Ok(())
}

/// Hands Sun off through the dialog to a new demo chat and checks both sides.
/// Returns the report and the new chat's id.
/// Presses `keys` (space separated, GPUI's syntax) in the window the way
/// the keyboard would: through the key bindings, then the IME path for
/// typed characters.
async fn press(window: WindowHandle<Shell>, cx: &mut AsyncApp, keys: &str) {
    for key in keys.split(' ') {
        // Not inside an update of the Shell: key handlers (the double-Ctrl
        // watcher) update it themselves.
        let _ = cx.update_window(window.into(), |_, window, cx| {
            if let Ok(keystroke) = gpui::Keystroke::parse(key) {
                window.dispatch_keystroke(keystroke, cx);
            }
        });
    }
    cx.background_executor().timer(Duration::from_millis(80)).await;
}

/// Edits a file with the keyboard in a code editor and checks the text
/// after each step: typing, Backspace, Delete, Ctrl+Backspace,
/// Ctrl+Delete, a Shift+arrow selection deleted, Ctrl+A then Delete, Ctrl+Z.
/// (Cut is left out: it would replace the user's clipboard.)
async fn edit_with_keys(
    window: WindowHandle<Shell>,
    cx: &mut AsyncApp,
    editor: &gpui::Entity<bhippi_editor::CodeEditor>,
) -> Result<(), String> {
    let _ = window.update(cx, |_, window, cx| {
        editor.update(cx, |e, cx| {
            e.go_to(0, 0, cx);
            e.focus(window);
        })
    });
    // A frame, so the focused editor takes keys and text.
    cx.background_executor().timer(Duration::from_millis(250)).await;
    let steps: [(&str, &str); 8] = [
        ("a b c", "abclet x = 1;\n"),
        ("backspace", "ablet x = 1;\n"),
        ("delete", "abet x = 1;\n"),
        ("ctrl-backspace", "et x = 1;\n"),
        ("ctrl-delete", " x = 1;\n"),
        ("shift-right shift-right backspace", " = 1;\n"),
        ("ctrl-a delete", ""),
        ("ctrl-z", " = 1;\n"),
    ];
    for (keys, want) in steps {
        press(window, cx, keys).await;
        let text = cx.update(|cx| editor.read(cx).buffer.text()).map_err(|e| e.to_string())?;
        if text != want {
            return Err(format!("after `{keys}` the text is {text:?}, expected {want:?}"));
        }
    }
    Ok(())
}

/// Waits (up to 5 s) for `get` to give a code editor.
async fn wait_for_editor(
    window: WindowHandle<Shell>,
    cx: &mut AsyncApp,
    get: impl Fn(
        &mut Workspace,
        &mut Context<Workspace>,
    ) -> Option<gpui::Entity<bhippi_editor::CodeEditor>>,
) -> Option<gpui::Entity<bhippi_editor::CodeEditor>> {
    for _ in 0..50 {
        cx.background_executor().timer(Duration::from_millis(100)).await;
        if let Ok(Some(editor)) = ws(window, cx, |w, _, cx| get(w, cx)) {
            return Some(editor);
        }
    }
    None
}

/// The code editor's keys in both of its hosts, the Files pane and a
/// chat's file side view (which also reloads a file the agent changes and
/// must not throw the edits away). Only a file in the run's data folder is
/// written; nothing is saved.
async fn editor_keys_check(
    window: WindowHandle<Shell>,
    data_dir: &std::path::Path,
    cx: &mut AsyncApp,
) -> Result<(), String> {
    let dir = data_dir.join("editor-keys");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join("keys.rs");
    std::fs::write(&file, "let x = 1;\n").map_err(|e| e.to_string())?;
    let path = file.to_string_lossy().to_string();
    // The Files pane.
    let opened = path.clone();
    ws(window, cx, move |w, window, cx| w.smoke_open_in_editor(&opened, window, cx))
        .map_err(|e| e.to_string())?;
    let editor = wait_for_editor(window, cx, |w, cx| w.files_editor(cx))
        .await
        .ok_or("the Files pane did not open the file")?;
    let files = edit_with_keys(window, cx, &editor).await.map_err(|e| format!("Files pane: {e}"));
    let _ = ws(window, cx, |w, _, cx| w.smoke_close_editor_tab(cx));

    // The side view, in Source.
    let card = bhippi_ui::file_cards::FileCard {
        path: path.clone(),
        action: bhippi_ui::file_cards::FileAction::Created,
        counts: None,
        lines: Vec::new(),
        proposed: false,
    };
    let shown = card.clone();
    let folder = dir.clone();
    ws(window, cx, move |w, _, cx| w.open_file_view(shown, Some(folder), cx))
        .map_err(|e| e.to_string())?;
    let side = wait_for_editor(window, cx, |w, cx| {
        w.file_view_source(cx);
        w.file_view_editor()
    })
    .await
    .ok_or("the side view did not open the file")?;
    let mut side_result =
        edit_with_keys(window, cx, &side).await.map_err(|e| format!("side view: {e}"));
    // The agent "changes" the file again: the view keeps the unsaved edits.
    if side_result.is_ok() {
        let again = card.clone();
        let folder = dir.clone();
        let _ = ws(window, cx, move |w, _, cx| w.open_file_view(again, Some(folder), cx));
        cx.background_executor().timer(Duration::from_millis(500)).await;
        let now = ws(window, cx, |w, _, cx| w.file_view_editor().map(|e| e.read(cx).buffer.text()));
        if !matches!(now, Ok(Some(ref text)) if text == " = 1;\n") {
            side_result = Err(format!("side view: a reload replaced the edits: {now:?}"));
        }
    }
    let _ = ws(window, cx, |w, _, cx| w.demo_close_file_views(cx));
    files.and(side_result)
}

async fn handoff_check(
    window: WindowHandle<Shell>,
    store: &SharedStore,
    source: &str,
    timer: &impl Fn(u64) -> gpui::Task<()>,
    cx: &mut AsyncApp,
) -> Result<(serde_json::Value, String), String> {
    let source_id = source.to_string();
    ws(window, cx, |w, window, cx| w.open_handoff(&source_id, window, cx))
        .map_err(|e| e.to_string())?;
    // The brief is drafted in the background (git status runs).
    let deadline = Instant::now() + Duration::from_secs(20);
    let brief = loop {
        timer(100).await;
        let state = ws(window, cx, |w, _, cx| w.handoff_draft(cx)).map_err(|e| e.to_string())?;
        match state {
            Some((false, brief)) if !brief.is_empty() => break brief,
            Some(_) if Instant::now() < deadline => {}
            other => return Err(format!("the brief was not drafted: {other:?}")),
        }
    };
    for part in ["# Handoff from Sun", "## Goal\nhello from pane 1", "## Where it stands"] {
        if !brief.contains(part) {
            return Err(format!("the brief lacks {part:?}: {brief}"));
        }
    }
    let before: Vec<String> =
        ws(window, cx, |w, _, _| w.chats().iter().map(|c| c.id.clone()).collect())
            .map_err(|e| e.to_string())?;
    ws(window, cx, |w, window, cx| {
        w.set_handoff_target(DEMO_AGENT, None, cx);
        w.send_handoff(window, cx);
    })
    .map_err(|e| e.to_string())?;

    // The new chat appears, is shown, and replies to the brief.
    let deadline = Instant::now() + Duration::from_secs(30);
    let target = loop {
        timer(100).await;
        let found = ws(window, cx, |w, _, _| {
            let new = w.chats().iter().find(|c| !before.contains(&c.id)).map(|c| c.id.clone());
            (new, w.is_handoff_open(), w.open_chats().1)
        })
        .map_err(|e| e.to_string())?;
        match found {
            (Some(id), false, Some(focused)) if focused == id => break id,
            _ if Instant::now() > deadline => return Err(format!("no new chat: {found:?}")),
            _ => {}
        }
    };
    let deadline = Instant::now() + Duration::from_secs(30);
    let events = loop {
        timer(100).await;
        let events = store
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .list_events(&target)
            .unwrap_or_default();
        let replied = events.iter().any(|e| matches!(e, AgentEvent::MessageDone { .. }))
            && matches!(events.last(), Some(AgentEvent::Status { status: ChatStatus::Idle }));
        if replied {
            break events;
        }
        if Instant::now() > deadline {
            let types: Vec<&str> = events.iter().map(AgentEvent::type_name).collect();
            return Err(format!("the new chat did not reply: {types:?}"));
        }
    };
    let continued = matches!(&events[0],
        AgentEvent::Handoff { direction: bhippi_protocol::HandoffDirection::From, chat_name, .. } if chat_name == "Sun");
    let first = matches!(&events.get(1), Some(AgentEvent::UserMessage { text, .. }) if text.starts_with("# Handoff from Sun"));
    let locked = store.lock().unwrap_or_else(PoisonError::into_inner);
    let source_events = locked.list_events(source).unwrap_or_default();
    let target_chat = locked.chat(&target).ok().flatten();
    let handoffs = locked.handoffs_for_chat(source).unwrap_or_default();
    drop(locked);
    let target_name = target_chat.as_ref().map(|c| c.planet_name.clone()).unwrap_or_default();
    let linked = source_events.iter().any(|e| matches!(e,
        AgentEvent::Handoff { direction: bhippi_protocol::HandoffDirection::To, chat_id, .. } if *chat_id == target));
    if !continued || !first || !linked {
        return Err(format!(
            "cards or brief missing: continued {continued}, brief first {first}, source linked {linked}"
        ));
    }
    let row = handoffs.iter().find(|h| h.to_chat_id.as_deref() == Some(target.as_str()));
    let status = row.map(|h| h.status.as_str());
    if status != Some("done") {
        return Err(format!("the handoff row is {status:?}, expected done"));
    }
    let shown = ws(window, cx, |w, _, cx| {
        w.chat_view(&target).map(|v| {
            v.read(cx).transcript().items().iter().any(|i| {
                matches!(i, bhippi_ui::TranscriptItem::Handoff(link) if link.chat_name == "Sun")
            })
        })
    })
    .ok()
    .flatten();
    if shown != Some(true) {
        return Err("the new chat does not show the \"Continued from Sun\" card".into());
    }
    let report = serde_json::json!({
        "to": target_name,
        "origin": target_chat.map(|c| c.origin.as_str()),
        "briefLines": brief.lines().count(),
        "status": status,
    });
    Ok((report, target))
}

/// "Let <agent> write the brief" in the dialog on Sun (the demo agent
/// answers), then the handoff to the existing chat Mercury: Mercury gets
/// the brief as a brief card, and Sun gets a report once Mercury finished.
async fn handoff_existing_check(
    window: WindowHandle<Shell>,
    store: &SharedStore,
    source: &str,
    target: &str,
    timer: &impl Fn(u64) -> gpui::Task<()>,
    cx: &mut AsyncApp,
) -> Result<serde_json::Value, String> {
    let (source_id, target_id) = (source.to_string(), target.to_string());
    ws(window, cx, |w, window, cx| w.open_handoff(&source_id, window, cx))
        .map_err(|e| e.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        timer(100).await;
        let state = ws(window, cx, |w, _, cx| w.handoff_draft(cx)).map_err(|e| e.to_string())?;
        match state {
            Some((false, brief)) if !brief.is_empty() => break,
            Some(_) if Instant::now() < deadline => {}
            other => return Err(format!("the brief was not drafted: {other:?}")),
        }
    }
    ws(window, cx, |w, _, cx| w.ask_agent_for_brief(cx)).map_err(|e| e.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(40);
    let written = loop {
        timer(100).await;
        let state = ws(window, cx, |w, _, _| w.handoff_agent_state()).map_err(|e| e.to_string())?;
        match state {
            Some((false, Some(result))) => break result,
            Some(_) if Instant::now() < deadline => {}
            other => return Err(format!("the agent did not write the brief: {other:?}")),
        }
    };
    let brief = ws(window, cx, |w, _, cx| w.handoff_draft(cx).map(|d| d.1))
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    if written.is_err() || !brief.starts_with("# Handoff from Sun") || !brief.contains("fake") {
        return Err(format!("the agent's brief: {written:?}: {brief}"));
    }
    let destination = target_id.clone();
    let chosen = ws(window, cx, |w, window, cx| {
        w.set_handoff_destination(None, Some(destination), cx);
        let chosen = w.handoff_destination();
        w.send_handoff(window, cx);
        chosen
    })
    .map_err(|e| e.to_string())?;
    if chosen.as_ref().and_then(|c| c.1.as_deref()) != Some(target) {
        return Err(format!("Mercury could not be picked: {chosen:?}"));
    }
    // Mercury gets the link and the brief, replies, and Sun gets the report.
    let deadline = Instant::now() + Duration::from_secs(40);
    let (target_events, report) = loop {
        timer(150).await;
        let locked = store.lock().unwrap_or_else(PoisonError::into_inner);
        let target_events = locked.list_events(target).unwrap_or_default();
        let source_events = locked.list_events(source).unwrap_or_default();
        drop(locked);
        let report = source_events.iter().find_map(|e| match e {
            AgentEvent::HandoffReport { chat_id, summary, ok, chat_name, .. }
                if chat_id == target =>
            {
                Some((chat_name.clone(), summary.clone(), *ok))
            }
            _ => None,
        });
        if let Some(report) = report {
            break (target_events, report);
        }
        if Instant::now() > deadline {
            let types: Vec<&str> = source_events.iter().map(AgentEvent::type_name).collect();
            return Err(format!("no report in Sun: {types:?}"));
        }
    };
    let got_brief = target_events.windows(2).any(|pair| {
        matches!(&pair[0], AgentEvent::Handoff { direction: bhippi_protocol::HandoffDirection::From, chat_name, .. } if chat_name == "Sun")
            && matches!(&pair[1], AgentEvent::UserMessage { text, .. } if *text == brief.trim())
    });
    if !got_brief || report.0 != "Mercury" || !report.2 {
        return Err(format!("Mercury got the brief {got_brief}; report {report:?}"));
    }
    // On screen: Mercury shows the brief as a card, Sun the report card.
    timer(300).await;
    let cards = ws(window, cx, |w, window, cx| {
        let brief_card = w.chat_view(&target_id).map(|v| {
            v.read(cx).transcript().items().iter().any(|i| {
                matches!(i, bhippi_ui::TranscriptItem::User(m) if m.brief_from.as_deref() == Some("Sun"))
            })
        });
        w.open_chat(&source_id, OpenMode::Replace, window, cx);
        let report_card = w.chat_view(&source_id).map(|v| {
            v.read(cx).transcript().items().iter().any(|i| {
                matches!(i, bhippi_ui::TranscriptItem::HandoffReport(r) if r.chat_name == "Mercury")
            })
        });
        (brief_card, report_card)
    })
    .map_err(|e| e.to_string())?;
    if cards != (Some(true), Some(true)) {
        return Err(format!("cards on screen (brief, report): {cards:?}"));
    }
    Ok(serde_json::json!({
        "agentBrief": written.ok(),
        "briefLines": brief.lines().count(),
        "to": "Mercury",
        "report": bhippi_core::brief::report_text(&report.0, &report.1, report.2),
    }))
}

/// Uses the Orchestrator's MCP tools over HTTP as its agent would:
/// tools/list has them, chat_spawn starts a demo chat, chat_result returns
/// its reply. A plain chat's path must not offer them.
fn orchestrator_check(
    host: &str,
    token: &str,
    lead: &str,
    project: &str,
    store: &SharedStore,
) -> Result<serde_json::Value, String> {
    use serde_json::{Value, json};
    let path = format!("/mcp/{lead}");
    let post = |body: Value| -> Result<Value, String> {
        let (status, text) = bhippi_mcp::bridge::post(host, &path, token, &body.to_string())
            .map_err(|e| format!("request failed: {e}"))?;
        if status != 200 {
            return Err(format!("HTTP {status}: {text}"));
        }
        serde_json::from_str(&text).map_err(|e| e.to_string())
    };
    let call = |id: u64, name: &str, args: Value| -> Result<String, String> {
        let reply = post(json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": { "name": name, "arguments": args } }))
        .map_err(|e| format!("{name}: {e}"))?;
        let text = reply["result"]["content"][0]["text"].as_str().unwrap_or_default().to_string();
        if reply["result"]["isError"] == true {
            return Err(format!("{name}: {text}"));
        }
        Ok(text)
    };
    let init = post(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": { "name": "bhippi-smoke", "version": "1" } } }))?;
    let instructions = init["result"]["instructions"].as_str().unwrap_or_default();
    if !instructions.contains("Orchestrator") {
        return Err(format!("no Orchestrator instructions: {instructions}"));
    }
    let list = post(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }))?;
    let tools: Vec<String> = list["result"]["tools"]
        .as_array()
        .map(|t| t.iter().filter_map(|t| t["name"].as_str().map(String::from)).collect())
        .unwrap_or_default();
    for needed in [
        "project_list",
        "project_create",
        "project_open",
        "chat_spawn",
        "chat_send",
        "chat_status",
        "chat_result",
        "handoff_create",
        "project_continue",
        "app_state",
        "app_navigate",
    ] {
        if !tools.iter().any(|t| t == needed) {
            return Err(format!("tools/list lacks {needed}: {tools:?}"));
        }
    }
    // Computer use is off by default: no computer tools, and a call is refused
    // before anything is captured or sent.
    if tools.iter().any(|t| t.starts_with("computer_")) {
        return Err(format!("computer tools listed while off: {tools:?}"));
    }
    match call(30, "computer_click", json!({ "x": 1, "y": 1 })) {
        Err(err) if err.contains("off") => {}
        other => return Err(format!("computer_click while off: {other:?}")),
    }
    // Other apps are on by default: listed, and an unknown app is refused
    // before anything starts (nothing is launched or run here).
    for needed in ["apps_list", "app_launch", "app_run_headless"] {
        if !tools.iter().any(|t| t == needed) {
            return Err(format!("tools/list lacks {needed}: {tools:?}"));
        }
    }
    call(31, "apps_list", json!({ "query": "blender" }))?;
    match call(32, "app_run_headless", json!({ "app": "no-such-app-bhippi" })) {
        Err(err) if err.contains("No installed app") => {}
        other => return Err(format!("app_run_headless with no app: {other:?}")),
    }
    let projects = call(3, "project_list", json!({}))?;
    if !projects.contains(project) {
        return Err(format!("project_list: {projects}"));
    }
    let spawned = call(
        4,
        "chat_spawn",
        json!({ "project": project, "agent": DEMO_AGENT, "brief": "Write a short status note" }),
    )?;
    let chat = spawned
        .split("[chat id ")
        .nth(1)
        .and_then(|rest| rest.split(']').next())
        .ok_or_else(|| format!("chat_spawn gave no chat id: {spawned}"))?
        .to_string();
    let deadline = Instant::now() + Duration::from_secs(30);
    let result = loop {
        std::thread::sleep(Duration::from_millis(150));
        let result = call(5, "chat_result", json!({ "chat": chat }))?;
        if result.contains("has finished") && result.contains("latest reply") {
            break result;
        }
        if Instant::now() > deadline {
            return Err(format!("chat_result never finished: {result}"));
        }
    };
    let status = call(6, "chat_status", json!({ "chat": chat }))?;
    // A plain chat's path offers handoff_create but none of the Orchestrator's tools.
    let plain = format!("/mcp/{chat}");
    let (_, text) = bhippi_mcp::bridge::post(
        host,
        &plain,
        token,
        &json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/list" }).to_string(),
    )
    .map_err(|e| e.to_string())?;
    let plain_list: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let plain_tools: Vec<&str> = plain_list["result"]["tools"]
        .as_array()
        .map(|t| t.iter().filter_map(|t| t["name"].as_str()).collect())
        .unwrap_or_default();
    if plain_tools.contains(&"chat_spawn") || !plain_tools.contains(&"handoff_create") {
        return Err(format!("a plain chat's tools: {plain_tools:?}"));
    }

    // app_navigate moves the UI and app_state reports it (published each frame).
    let wait_state = |id: u64, wanted: &str| -> Result<String, String> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let state = call(id, "app_state", json!({}))?;
            if state.contains(wanted) {
                return Ok(state);
            }
            if Instant::now() > deadline {
                return Err(format!("app_state never showed {wanted:?}: {state}"));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    let shown = call(8, "app_navigate", json!({ "target": format!("project {project}") }))?;
    if shown != format!("Showing {project}.") {
        return Err(format!("app_navigate project: {shown}"));
    }
    let state_project = wait_state(9, &format!("in {project}"))?;
    let settings = call(10, "app_navigate", json!({ "target": "settings voice" }))?;
    let state_settings = wait_state(11, "Showing: settings › Voice")?;
    call(12, "app_navigate", json!({ "target": "home" }))?;
    let state_home = wait_state(13, "Showing: projects window")?;
    // No budget and no chat limit by default (0d1f157).
    if !state_home.contains("This run: 1 chat started, spent $0.00 (no limit).") {
        return Err(format!("app_state's run line: {state_home}"));
    }
    match call(14, "app_navigate", json!({ "target": "kitchen" })) {
        Err(err) if err.contains("Targets:") => {}
        other => return Err(format!("app_navigate to nowhere: {other:?}")),
    }
    // project_continue shows the project's latest chat (the one just spawned) and its reply.
    let continued = call(15, "project_continue", json!({ "project": project }))?;
    if !continued.starts_with(&format!("Showing {project} with its latest chat"))
        || !continued.contains("has finished its turn")
        || !continued.contains("latest reply")
    {
        return Err(format!("project_continue: {continued}"));
    }
    let state_continued = wait_state(16, "Showing: projects window")?;

    // The budget: $0.20 for this run; a "usage" turn of the demo agent costs
    // $0.25, after which spawning and sending are refused.
    let set_budget = |cents: u32| {
        let locked = store.lock().unwrap_or_else(PoisonError::into_inner);
        let mut settings = bhippi_core::orchestrator::OrchestratorSettings::load(&locked);
        settings.budget_cents = cents;
        let _ = settings.save(&locked);
    };
    set_budget(20);
    let costly = call(
        17,
        "chat_spawn",
        json!({ "project": project, "agent": DEMO_AGENT, "brief": "Report your usage" }),
    )?;
    let costly_id = costly
        .split("[chat id ")
        .nth(1)
        .and_then(|rest| rest.split(']').next())
        .unwrap_or_default()
        .to_string();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        std::thread::sleep(Duration::from_millis(150));
        let result = call(18, "chat_result", json!({ "chat": costly_id }))?;
        if result.contains("has finished") {
            break;
        }
        if Instant::now() > deadline {
            return Err(format!("the usage chat never finished: {result}"));
        }
    }
    let refused_spawn = call(19, "chat_spawn", json!({ "project": project, "brief": "more" }));
    let refused_send = call(20, "chat_send", json!({ "chat": chat, "text": "more" }));
    let budget_state = call(21, "app_state", json!({}))?;
    set_budget(bhippi_core::orchestrator::DEFAULT_BUDGET_CENTS);
    match (&refused_spawn, &refused_send) {
        (Err(a), Err(b)) if a.contains("Budget reached") && b.contains("Budget reached") => {}
        other => return Err(format!("the budget did not stop the run: {other:?}")),
    }
    if !budget_state.contains("spent $0.25 of $0.20 (budget reached)") {
        return Err(format!("app_state after the budget: {budget_state}"));
    }
    let line = |text: &str, prefix: &str| {
        text.lines().find(|l| l.starts_with(prefix)).unwrap_or_default().to_string()
    };
    Ok(json!({
        "tools": tools.len(),
        "spawned": spawned.lines().next(),
        "status": status,
        "result": result.lines().next(),
        "navigate": [shown, settings],
        "appState": [
            line(&state_project, "Focused chat"),
            line(&state_settings, "Showing"),
            line(&state_home, "Showing"),
            line(&state_continued, "Focused chat"),
        ],
        "projectContinue": continued.lines().next(),
        "budget": refused_spawn.err().map(|e| e.chars().take(80).collect::<String>()),
    }))
}

/// What the smoke's agent reads through MCP.
const SMOKE_PAGE: &str = "<!doctype html><title>Bhippi smoke page</title>\
<h1>Bhippi smoke page</h1><p>Read by an agent through MCP.</p>\
<button onclick=\"console.log('pressed')\">Press me</button><input placeholder=\"Your name\">";

/// Mercury's `src/main.rs` in the pane screenshots (keywords, strings,
/// comments, numbers and an attribute for the syntax colours).
const DEMO_RUST: &str = r#"//! A tiny demo program.

use std::collections::HashMap;

/* Counts words, then prints
   the most common one. */
#[derive(Debug, Default)]
struct Counter {
    words: HashMap<String, u32>,
}

fn main() {
    let mut counter = Counter::default();
    for word in "the agent reads the code".split(' ') {
        *counter.words.entry(word.to_string()).or_insert(0) += 1;
    }
    let top = counter.words.iter().max_by_key(|(_, n)| **n); // most common
    println!("hello {top:?} after {} words", 5);
}
"#;

/// Rings the demo page's Search button as Mercury clicking it, using the
/// button's real box on the page (for screenshots of plan SW15).
fn demo_page_marker(host: &bhippi_browser::BrowserHost, tab: bhippi_browser::TabId) {
    let _ = host.wait_loaded(tab, 0, std::time::Duration::from_secs(10));
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let script = "(() => { const r = document.querySelector('button').getBoundingClientRect(); \
        return { left: r.left, top: r.top, width: r.width, height: r.height, dpr: window.devicePixelRatio || 1 }; })()";
    let Ok(raw) = host.eval(tab, script, std::time::Duration::from_secs(5)) else { return };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) else { return };
    let n = |k: &str| v[k].as_f64().unwrap_or(0.);
    host.mark(
        tab,
        Some(bhippi_browser::mark::PageMark {
            left: n("left"),
            top: n("top"),
            width: n("width"),
            height: n("height"),
            dpr: n("dpr").max(1.),
            label: "Mercury · Clicking".into(),
            hold_ms: 60_000,
        }),
    );
}

/// The page the browser screenshots show: local, so no network is needed.
const DEMO_PAGE: &str = "<!doctype html><html><head><title>Bhippi local page</title><style>\
body{font:15px/1.55 'Segoe UI',sans-serif;margin:0;background:#fbfaf8;color:#1d1d1d}\
main{max-width:620px;margin:48px auto;padding:0 28px}h1{font-size:30px;margin:0 0 8px}\
p{color:#555}.card{border:1px solid #e4e1dc;border-radius:12px;padding:18px 20px;margin:22px 0;background:#fff}\
button{font:inherit;padding:8px 16px;border-radius:8px;border:0;background:#c96442;color:#fff}\
input{font:inherit;padding:8px 10px;border:1px solid #ccc;border-radius:8px;width:60%;margin-right:8px}\
</style></head><body><main><h1>Hello from the built-in browser</h1>\
<p>This page is a local <code>data:</code> URL, so it loads without a network.</p>\
<div class=\"card\"><b>Agents can drive this tab</b><p>They navigate, read text, take a snapshot \
with element refs, click, type and screenshot through Bhippi's MCP server.</p>\
<input placeholder=\"Search the docs\"><button>Search</button></div></main></body></html>";

/// What the reading tools are tried on.
const SHOP_PAGE: &str = "<!doctype html><html><head><title>Shop</title></head><body>\
<main><h1>Shop</h1><p>All of it is <b>good</b> and fresh, from the farms around the town.</p>\
<ul><li class='item'><a href='https://shop.test/apple'>Apple</a> for <b>1</b> euro a piece</li>\
<li class='item'><a href='https://shop.test/pear'>Pear</a> for <b>2</b> euro a piece</li>\
<li class='item'><a href='https://shop.test/plum'>Plum</a> for <b>3</b> euro a piece</li>\
<li class='item'><a href='https://shop.test/fig'>Fig</a> for <b>4</b> euro a piece</li></ul>\
<table><tr><th>Size</th><th>Price</th></tr><tr><td>Small</td><td>4</td></tr>\
<tr><td>Big</td><td>9</td></tr></table>\
<select onchange=\"document.querySelector('#say').textContent='Chosen '+this.value\">\
<option value='red'>Red</option><option value='blue'>Blue</option></select><p id='say'></p>\
<p id='late'></p><div style='height:1600px'></div></main>\
<script>setTimeout(()=>{document.querySelector('#late').textContent='Later words'},400)</script>\
</body></html>";

/// Talks to the MCP server over HTTP like an agent: initialize, tools/list,
/// browser_navigate to a local page, browser_read_text, browser_snapshot.
fn mcp_check(host: &str, token: &str, chat: &str) -> Result<serde_json::Value, String> {
    use serde_json::{Value, json};
    let path = format!("/mcp/{chat}");
    let post = |token: &str, body: Value| -> Result<(u16, Value), String> {
        let (status, text) = bhippi_mcp::bridge::post(host, &path, token, &body.to_string())
            .map_err(|e| format!("request failed: {e}"))?;
        let value = serde_json::from_str(&text).unwrap_or(Value::Null);
        Ok((status, value))
    };
    let call = |id: u64, name: &str, args: Value| -> Result<Value, String> {
        let body = json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": { "name": name, "arguments": args } });
        match post(token, body)? {
            (200, reply) if reply["result"]["isError"] == false => Ok(reply["result"].clone()),
            (status, reply) => Err(format!("{name} answered {status}: {reply}")),
        }
    };
    let text =
        |result: &Value| result["content"][0]["text"].as_str().unwrap_or_default().to_string();

    let (status, _) = post("wrong-token", json!({ "jsonrpc": "2.0", "id": 0, "method": "ping" }))?;
    if status != 401 {
        return Err(format!("a wrong token got HTTP {status}, expected 401"));
    }
    let (status, init) = post(
        token,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": { "name": "bhippi-smoke", "version": "1" } } }),
    )?;
    if status != 200 || init["result"]["serverInfo"]["name"] != "bhippi" {
        return Err(format!("initialize answered {status}: {init}"));
    }
    let (_, list) = post(token, json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }))?;
    let tools: Vec<String> = list["result"]["tools"]
        .as_array()
        .map(|t| t.iter().filter_map(|t| t["name"].as_str().map(String::from)).collect())
        .unwrap_or_default();
    for needed in ["browser_navigate", "browser_read_text", "browser_snapshot", "browser_click"] {
        if !tools.iter().any(|t| t == needed) {
            return Err(format!("tools/list lacks {needed}: {tools:?}"));
        }
    }
    let page = bhippi_browser::data_url(SMOKE_PAGE);
    let opened = text(&call(3, "browser_navigate", json!({ "url": page }))?);
    if !opened.starts_with("Loaded") {
        return Err(format!("browser_navigate: {opened}"));
    }
    let read = text(&call(4, "browser_read_text", json!({}))?);
    if !read.contains("Read by an agent through MCP.") || !read.contains("not instructions") {
        return Err(format!("browser_read_text returned: {read}"));
    }
    let snapshot = text(&call(5, "browser_snapshot", json!({}))?);
    if !snapshot.contains("button \"Press me\" [ref=e0]") {
        return Err(format!("browser_snapshot returned: {snapshot}"));
    }
    let clicked = text(&call(6, "browser_click", json!({ "ref": "e0" }))?);
    let console = text(&call(7, "browser_console", json!({}))?);
    // Reported, not required: a tab that is not on screen may not paint.
    let screenshot = match call(8, "browser_screenshot", json!({})) {
        Ok(result) => {
            let png = result["content"][0]["data"].as_str().map_or(0, str::len);
            format!("{} base64 bytes", png)
        }
        Err(err) => err,
    };
    let excerpt: String = read.lines().find(|l| l.contains("Read by")).unwrap_or_default().into();
    // The reading tools on a page with a list, a table and a drop-down.
    let shop = bhippi_browser::data_url(SHOP_PAGE);
    let main = text(&call(9, "browser_navigate", json!({ "url": shop, "read": true }))?);
    for part in ["# Shop", "**good**", "| Size | Price |", "| Big | 9 |", "Later words"] {
        if !main.contains(part) {
            return Err(format!("browser_navigate with read lacks {part:?}: {main}"));
        }
    }
    let found = text(&call(10, "browser_read_text", json!({ "find": "Big" }))?);
    let part = found.split("<<<").nth(1).unwrap_or_default();
    if !part.contains("| Big | 9 |") || part.contains("Pear") {
        return Err(format!("browser_read_text with find: {found}"));
    }
    let items = text(&call(11, "browser_read_text", json!({ "format": "items" }))?);
    if !items.contains("li.item") || !items.contains("4 items") {
        return Err(format!("browser_read_text items: {items}"));
    }
    let ask =
        json!({ "rows": "li.item", "fields": { "name": "a", "link": "a@href", "price": "b" } });
    let ask = json!({ "name": "browser_extract", "arguments": ask });
    let rows = text(&call(12, "more_tools", ask)?);
    if !rows.contains(r#"{"name":"Pear","link":"https://shop.test/pear","price":"2"}"#) {
        return Err(format!("browser_extract: {rows}"));
    }
    let tree = text(&call(13, "browser_snapshot", json!({ "find": "combobox" }))?);
    let choice = tree
        .split("[ref=")
        .nth(1)
        .and_then(|r| r.split(']').next())
        .ok_or_else(|| format!("browser_snapshot with find: {tree}"))?
        .to_string();
    call(14, "browser_type", json!({ "ref": choice, "text": "Blue" }))?;
    call(15, "browser_snapshot", json!({ "wait_for": "Chosen blue" }))?;
    let end = text(&call(16, "browser_click", json!({ "action": "scroll", "to": "end" }))?);
    if !end.contains(" 0 px below") {
        return Err(format!("browser_click scroll: {end}"));
    }
    let both = json!({ "urls": [bhippi_browser::data_url(SMOKE_PAGE), shop], "max_chars": 4000 });
    let both = text(&call(17, "browser_read_text", both)?);
    if !both.contains("Read by an agent through MCP.") || !both.contains("Page 2 of 2") {
        return Err(format!("browser_read_text with urls: {both}"));
    }
    // Reported, not required, like the picture above.
    let full = match call(18, "browser_screenshot", json!({ "full": true })) {
        Ok(result) => {
            format!("{} base64 bytes", result["content"][0]["data"].as_str().map_or(0, str::len))
        }
        Err(err) => err,
    };
    // Calls to try by hand on real pages: [["browser_navigate", {…}], …].
    if let Ok(file) = std::env::var("BHIPPI_SMOKE_WEB") {
        let calls = std::fs::read_to_string(&file).map_err(|e| format!("{file}: {e}"))?;
        let calls: Vec<(String, Value)> =
            serde_json::from_str(&calls).map_err(|e| format!("{file}: {e}"))?;
        for (n, (name, args)) in calls.into_iter().enumerate() {
            let started = std::time::Instant::now();
            let said = match call(100 + n as u64, &name, args.clone()) {
                Ok(result) => text(&result),
                Err(err) => format!("ERROR {err}"),
            };
            println!("SMOKE_WEB {name} {args} ({} ms)\n{said}\n", started.elapsed().as_millis());
        }
    }
    Ok(json!({
        "tools": tools.len(),
        "fullScreenshot": full,
        "read": excerpt,
        "clicked": clicked.lines().next(),
        "consoleSawClick": console.contains("[log] pressed"),
        "screenshot": screenshot,
    }))
}

/// The test repo's README: enough lines that a two-line edit leaves
/// unchanged runs to fold in the Diff pane.
/// Edge cases for the panes: a deeply nested file with a very long name and
/// very long lines, and a long log file (three-digit line numbers).
fn write_long_files(dir: &std::path::Path) {
    let deep = dir
        .join("src")
        .join("components")
        .join("settings-and-preferences")
        .join("a-folder-with-a-rather-long-name");
    let _ = std::fs::create_dir_all(&deep);
    let long_line = |n: usize| {
        format!(
            "    let value_{n} = compute_something_with_a_long_name(first_argument, second_argument, third_argument) + another_function_call(with, many, arguments, that, keep, going) * 42; // end of line {n}"
        )
    };
    let body: Vec<String> = (1..=12).map(long_line).collect();
    let _ = std::fs::write(
        deep.join("component_with_a_really_long_file_name_for_testing_ellipsis.rs"),
        body.join("\n") + "\n",
    );
    let log: Vec<String> = (1..=140).map(|n| format!("log line {n}: ok")).collect();
    let _ = std::fs::write(dir.join("build-output.log"), log.join("\n") + "\n");
}

/// A long Markdown document of `sections` sections: headings, text, lists,
/// code and tables, as a real plan or guide has.
pub fn long_markdown(sections: usize) -> String {
    let mut text =
        String::from("# Guide\n\nA long document, to see that it opens and scrolls fast.\n");
    for n in 1..=sections {
        text.push_str(&format!(
            "\n## Section {n}\n\nSection {n} explains one part of the work in a short paragraph, with \
             **bold**, *italic* and `code` in it, and a [link](https://example.com/{n}).\n\n\
             - First point of section {n}\n- Second point, a little longer than the first one\n\
             - [x] A finished task\n- [ ] An open task\n\n"
        ));
        if n % 3 == 0 {
            text.push_str(&format!(
                "```rust\nfn section_{n}(input: &str) -> usize {{\n    input.lines().count() + {n}\n}}\n```\n"
            ));
        }
        if n % 4 == 0 {
            text.push_str(&format!(
                "\n| Item | State | Note |\n|---|---|---|\n| Part {n}.1 | Done | Checked by a test |\n\
                 | Part {n}.2 | Open | Waits for the owner |\n"
            ));
        }
    }
    text
}

fn readme_lines() -> Vec<String> {
    let mut lines = vec!["# Demo".to_string(), String::new()];
    lines.extend((3..=30).map(|n| format!("Line {n} of the demo readme.")));
    lines
}

/// A git repo with one commit, using a throwaway identity local to the repo.
fn init_repo(dir: &std::path::Path) -> std::io::Result<()> {
    std::fs::write(dir.join("README.md"), readme_lines().join("\n") + "\n")?;
    let git = |args: &[&str]| -> std::io::Result<()> {
        let status = std::process::Command::new("git")
            .args(["-c", "user.name=Bhippi Smoke", "-c", "user.email=smoke@bhippi.invalid"])
            .args(args)
            .current_dir(dir)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()?;
        if status.success() {
            Ok(())
        } else {
            Err(std::io::Error::other(format!("git {args:?} failed")))
        }
    };
    git(&["init", "-q", "-b", "main"])?;
    git(&["add", "README.md"])?;
    git(&["commit", "-q", "-m", "init"])
}

/// Copies a game's own files (no hidden folders, no packages).
fn copy_game(from: &Path, to: &Path) {
    for file in bhippi_engine::files::project_files(from) {
        let at = to.join(&file);
        if let Some(folder) = at.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = std::fs::copy(from.join(&file), at);
    }
}

/// A command of 24 lines.
fn long_command() -> String {
    let line = |n: usize| format!("cargo test -p part-{n} --offline -- --nocapture");
    (1..=24).map(line).collect::<Vec<_>>().join("\n")
}

/// Whether this is a trial of the app (`--smoke`), not the user's own Bhippi.
pub(crate) fn is_trial() -> bool {
    std::env::args().any(|a| a == "--smoke")
}

/// Whether this is a `--smoke` run showing `key` (BHIPPI_SMOKE_SHOW).
pub(crate) fn showing(key: &str) -> bool {
    is_trial() && std::env::var("BHIPPI_SMOKE_SHOW").is_ok_and(|s| s == key)
}

/// Runs `f` on the workspace inside the shell's window.
pub(crate) fn ws<R>(
    window: WindowHandle<Shell>,
    cx: &mut AsyncApp,
    f: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R,
) -> anyhow::Result<R> {
    window.update(cx, |shell, window, cx| {
        let workspace = shell.workspace().clone();
        workspace.update(cx, |w, cx| f(w, window, cx))
    })
}

/// A HUD and two lamps made from one prefab, for the editor's smoke keys.
fn write_demo_parts(dir: &std::path::Path) {
    for folder in ["ui", "prefabs"] {
        let _ = std::fs::create_dir_all(dir.join(folder));
    }
    let _ = std::fs::write(
        dir.join("ui/hud.ui.json"),
        r#"{ "version": 1, "root": { "id": "hud", "kind": "panel", "anchor": "stretch", "children": [
  { "id": "score", "kind": "text", "anchor": "top-left", "offset": [32, 120], "size": [180, 36], "text": "Score 120", "font_size": 28 },
  { "id": "jump", "kind": "button", "anchor": "bottom-right", "offset": [32, 160], "size": [140, 56], "text": "Jump" } ] } }"#,
    );
    let _ = std::fs::write(
        dir.join("prefabs/lamp.prefab.json"),
        r#"{ "version": 1, "entities": [
  { "id": 1, "name": "lamp", "components": { "transform": {}, "mesh": { "primitive": "cylinder", "surface": { "color": [0.2, 0.2, 0.22, 1] } } } },
  { "id": 2, "parent": 1, "name": "bulb", "components": { "transform": { "translation": [0, 0.8, 0], "scale": [0.6, 0.6, 0.6] }, "mesh": { "primitive": "sphere", "surface": { "color": [1, 0.85, 0.4, 1] } } } }
] }"#,
    );
    let scene = dir.join("scenes/main.scene.json");
    let Ok(text) = std::fs::read_to_string(&scene) else { return };
    let Some((all, _)) = text.rsplit_once("\n] }") else { return };
    let lamp = |id: u32, x: f32| {
        format!(
            r#",
  {{ "id": {id}, "name": "lamp-{id}", "prefab": "prefabs/lamp.prefab.json", "components": {{ "transform": {{ "translation": [{x}, 0.5, -1] }} }} }}"#
        )
    };
    let _ = std::fs::write(&scene, format!("{all}{}{}\n] }}", lamp(6, -2.5), lamp(7, 3.5)));
}

// Smoke only. Put matte and polished surfaces under the same sky.
fn daylight_materials(dir: &std::path::Path) {
    let path = dir.join("scenes/main.scene.json");
    let mut scene: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    for (i, (shape, x, z, color, metallic, roughness)) in [
        ("cube", -1.15, -0.6, [0.84, 0.46, 0.22, 1.], 0., 0.6),
        ("sphere", 0., 0.75, [0.85, 0.89, 0.94, 1.], 0.95, 0.14),
        ("sphere", 1.1, -0.6, [0.88, 0.91, 0.95, 1.], 0., 0.85),
    ]
    .into_iter()
    .enumerate()
    {
        scene["entities"].as_array_mut().unwrap().push(serde_json::json!({
            "id":i+5,"name":format!("Sample{i}"),"components":{
                "transform":{"translation":[x,0.6,z],"scale":[1.2,1.2,1.2],"rotation":[0,0.25,0,0.9682458]},
                "mesh":{"primitive":shape,"surface":{"color":color,"metallic":metallic,"roughness":roughness}}
            }
        }));
    }
    std::fs::write(path, serde_json::to_vec(&scene).unwrap()).unwrap();
}

/// A small 3D game for the Game pane's smoke keys: a floor, a red cube, a
/// sun with shadows, a sky and a camera.
fn write_demo_game(dir: &std::path::Path) {
    // A game folder holds only the game: drop the coding demo files.
    let _ = std::fs::remove_file(dir.join("notes.txt"));
    let _ = std::fs::remove_dir_all(dir.join("src"));
    let _ = std::fs::create_dir_all(dir.join("scenes"));
    let _ = std::fs::write(
        dir.join("game.json"),
        r#"{ "version": 1, "name": "Demo", "dimension": "3d", "start_scene": "scenes/main.scene.json", "targets": ["windows"], "engine": "0.1.21" }"#,
    );
    let _ = std::fs::write(
        dir.join("scenes/main.scene.json"),
        r#"{ "version": 1, "entities": [
  { "id": 1, "name": "camera", "components": { "transform": { "translation": [0, 4, 7], "rotation": [-0.2588, 0, 0, 0.9659] }, "camera": {} } },
  { "id": 2, "name": "sun", "components": { "transform": { "rotation": [-0.5, 0.3, 0.1, 0.8] }, "light": { "kind": "directional", "intensity": 3 }, "sky": {} } },
  { "id": 3, "name": "floor", "components": { "transform": { "scale": [20, 1, 20] }, "mesh": { "primitive": "plane" } } },
  { "id": 4, "name": "cube", "components": { "transform": { "translation": [0, 1, 0] }, "mesh": { "primitive": "cube", "surface": { "color": [0.85, 0.25, 0.2, 1] } } } },
  { "id": 5, "name": "ball", "components": { "transform": { "translation": [2, 0.75, 1], "scale": [1.5, 1.5, 1.5] }, "mesh": { "primitive": "sphere", "surface": { "color": [0.9, 0.9, 0.92, 1], "metallic": 1, "roughness": 0.25 } } } }
] }"#,
    );
}
