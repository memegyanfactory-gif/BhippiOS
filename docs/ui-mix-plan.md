# The owner's mix: build plan

The owner chose this design on 2026-12-22 and asked for it to be built ("start doing all the things").
The design is the clickable mockup in [`ui-feel/index.html`](ui-feel/index.html) (tab **Your mix**) and
the pictures `ui-feel/img/mix-*.png`. The review behind it is [`ui-feel/README.md`](ui-feel/README.md).

Branch: `claude/goofy-easley-ecef87`. Not merged to `main`, not published, until the owner says so.

## 0. Rules for this work

1. The mockup is the target look. Where the real app has something the mockup does not draw
   (tool panes, the machine button, updates, Mission Control), keep the feature and fit it in quietly.
   Never remove a feature to match a picture.
2. Colours are today's (`Theme`): no warm tint. Green `#3BE47A` only for live work, amber for "needs you".
3. Every new control is an icon button with a tooltip, grouped in a raised rounded surface (AGENTS.md rule 11).
4. Each phase ends with: tests for its pure rules, a smoke mode that shows it, a screenshot looked at,
   then `fmt`, `clippy -D warnings`, tests, smoke run. Tick the box only then, with the evidence.
5. Build with `CARGO_TARGET_DIR=D:\BhippiBuild\ui-mix` through
   `C:/Users/aayus/AppData/Roaming/BhippiOS/cargo-slot.ps1` (3 jobs). Delete that folder after the merge.
6. The splash screen belongs to another session: do not touch `app/src/splash/`.

## 1. What already exists (so it is restyled, not rebuilt)

| Mockup part | In the app today |
|---|---|
| Floating bar | The icon rail (`workspace/sidebar_collapsed.rs::render_rail`), one tile per project with an attention badge |
| Project tree | The project panel (`workspace/project_panel.rs`): header card, New chat, chats on git lines, Archived |
| Chat menu | `workspace/sidebar.rs`: Open beside, New sub-chat, Hand off, Archive, Remove worktree, Delete |
| Delete dialog | `workspace/delete_chat_ui.rs` |
| Many chats | Multi-chat panes (`workspace/panels.rs`, `panel_layout.rs`), each a full `ChatView` |
| Provider picker | `bhippi-ui/src/chat_view/picker.rs` + `composer.rs`; accounts in `bhippi-core/src/accounts.rs` |
| Usage ring | `bhippi-ui/src/chat_view/limits_popover.rs` |
| Orchestrator | `app/src/shell/{orb,orch_bar,notch,voice_talk}.rs` |

## 2. Phases

### M1. Floating project bar and tree  (pictures: mix-twelve, mix-tree, mix-tree-pinned)

- [x] **M1.1** The rail is drawn as a floating bar: a raised, rounded pill centred on the left edge with
  Search, Mission Control and New chat, a divider, the projects, then Add project and Settings.
  The logo (app menu) stays in the top-left corner. Machine and version stay reachable at the foot.
  Done: `sidebar_collapsed.rs::render_rail`; screenshot `docs/screenshots/mix-bar.png`.
- [x] **M1.2** Every project tile shows its number of chats (not archived). The number's dot is amber when
  a chat needs the owner, green when one works, none otherwise. Pure rule + test.
  Done: `bar.rs::project_count`, test `bar::tests` (two tests); the badge shows in `mix-bar.png`. The dot is red when a chat failed (the app's own dot colours, see §4).
- [x] **M1.3** Clicking a project opens its tree as a floating card beside the bar (the project panel's
  content: header, counts "2 working · 1 finished", chats on git lines, Archived). A click outside,
  Esc, or a second click on the tile closes it. Opening a chat from it closes it.
  Done: `bar.rs::render_tree_card`, `toggle_rail_tree`, Esc in `shell/orchestrator.rs`; screenshot `mix-tree.png`.
- [x] **M1.4** Pin: a button in the tree's header docks it as a column beside the bar and remembers that
  (`sidebar.tree_pinned`). Unpin floats it again.
  Done: `bar.rs::set_tree_pinned`, key `sidebar.tree_pinned`; screenshot `mix-tree-pinned.png`.
- [x] **M1.5** The bar is the default sidebar state (moved once, key `sidebar.mix`); Ctrl+B still switches
  to the labelled sidebar and back.
  Done: `bar.rs::load_bar_prefs` (key `sidebar.mix`); showing a project from a menu, the palette or the Orchestrator opens its tree and no longer switches the bar back to the labelled sidebar (`select_project`).
- [x] **M1.6** Smoke modes `mix-bar`, `mix-tree`, `mix-tree-pinned`; screenshots looked at.
  Done: smoke modes `mix-bar`, `mix-tree`, `mix-tree-pinned`, each exits 0; pictures looked at.

### M2. Calm tiles for many chats  (pictures: mix-six, mix-twelve, mix-tools)

- [x] **M2.1** Panes are tiles: rounded, a 12 px gap between them, on the window's base colour. The tile
  in focus is raised (lighter fill, hairline border); the others are flat. Dividers still drag.
  Done: `panels.rs::render_panel_frame` (tile branch, `TILE_GAP` 10 px), `theme::tile_rest`; screenshot `mix-six.png`. Dividers are the same code as before; dragging them was not re-tested by hand.
- [x] **M2.2** With two or more chats on screen, only the chat in focus shows its composer. The others end
  in a quiet status line (dot, what it is doing or "Finished", how long ago). Clicking a tile
  focuses it and its composer appears.
  Done: `chat_view/quiet.rs` (`quiet_words` test `chat_view::quiet::tests`), `panels.rs::sync_tiles`; an empty chat beside others shows "Empty chat" until clicked. Screenshot `mix-six.png`.
- [ ] **M2.3** Dense grid (tiles too short for a conversation): a tile shows the chat's name, project,
  provider mark, the last thing the agent said and the status line. One composer for the chat in
  focus runs along the bottom of the grid.
  Not done. Tiles keep the panels' least size, so many chats scroll instead of shrinking into a dense grid with one shared message box.
- [ ] **M2.4** A chat that asks a question shows the answer buttons on its tile ("Needs you: …" in amber).
  Not done as drawn. A question card stays in the tile's own conversation and can be answered there, and the quiet line says "Needs you"; no separate buttons on the tile.
- [x] **M2.5** Smoke modes `mix-six`, `mix-twelve`; screenshots looked at; resizing stays still and sharp.
  Done: smoke modes `mix-six`, `mix-twelve`, each exits 0; pictures looked at. Twelve chats tile three across and scroll (the panels' least size is unchanged), not all twelve at once as in the mockup: that needs M2.3.

### M3. Quiet title bar  (picture: mix-twelve, top right)

- [x] **M3.1** "N need you · N working" sits left of the tools; it shows only what is true (nothing at rest).
  Done: `top_bar.rs` (`bar-status`), `bar.rs::attention_counts`; visible in `mix-tree.png` ("1 needs you · 1 working"), absent in `mix-six.png` where nothing runs.
- [x] **M3.2** The tool buttons sit in one raised pill; the ones used rarely move into a "More tools" menu.
  Every tool stays reachable and keeps its shortcut.
  Done: `top_bar.rs` (the pill, `render_more_tools`, `MORE_PANELS`); screenshot `mix-more.png`. No shortcut changed.

### M4. Chat actions  (pictures: mix-chat-menu, mix-archived, mix-delete)

- [ ] **M4.1** The chat menu gains Stop (only while working), Rename (F2), Keep on top, and Switch provider.
  The same menu opens from a tile's "…" button and by right-click on a tile or a tree row.
  Partly done: Stop, Rename, Keep on top (`store.set_chat_pinned`, test `tree::tests::chats_kept_on_top_come_first_with_their_sub_chats`) are in the row menu; right-click on a tree row opens it; the chat's name at the top of a tile opens Stop, Rename, New chat, Keep on top, Switch provider, Archive, Delete (`chrome.rs::render_title_menu`). Missing: F2 for Rename, a menu on right-click of a tile, Switch provider in the row menu. Not screenshot-checked with the menus open.
- [x] **M4.2** Archive shows an Undo note for a few seconds.
  Done: `workspace/archive_note.rs`; smoke `mix-archived`, screenshot `mix-archived.png`. Undo calls `restore_chat`; the click itself was not exercised by a test.

### M5. Provider picker  (pictures: mix-providers, mix-switch-provider, mix-add-account, mix-local-models)

- [ ] **M5.1** One compact panel: a slim column of provider marks (ring = what is left this week, dot =
  update available, dim = not signed in), then small account rows (name, plan, 5-hour left, week
  left), then large model rows with their own ring, then Effort.
  Partly done: one mark per agent, small account rows with what is left and a ring, large model rows with a ring where the provider reports that model's limit, Effort (`picker.rs`, `picker_accounts.rs`); screenshot `mix-picker.png` (made-up accounts on the demo agent). The plan name is not shown on the account row. Not yet seen with real signed-in accounts.
- [ ] **M5.2** Add account on every provider that supports several accounts, in the panel itself (name,
  then sign-in or API key). Providers that cannot: the row explains why instead of failing.
  Partly done: "+ Account" shows for agents that support another account and opens Settings › Providers on that agent with the form started (`add_account_from_picker`); the sign-in itself stays in Settings (it needs the terminal there), not in the panel. Agents that cannot take another account show no button rather than an explanation.
- [x] **M5.3** Rings show only limits the provider reported; no reading, no ring. Amber at 20 % left or less.
  Done: `picker_accounts.rs::model_window` and `left_text`, tests `chat_view::picker_accounts::tests`; colours come from `limits::level_color` as elsewhere.
- [ ] **M5.4** Picking a model switches at once (provider switches keep the existing hand-over summary).
  Already so before this work (picking a model row applies it and closes the picker); not changed.

### M6. The Orchestrator names a chat

- [x] **M6.1** When the Orchestrator speaks about or acts on a chat, that chat's tile and bar icon light up
  softly until it moves on.
  Done: `workspace/named.rs` (test `named::tests`), tile outline in `panels.rs`, icon outline in `render_rail`; smoke `mix-named`, screenshot `mix-named.png`. Seen with demo data only: not yet watched with the real Orchestrator calling a chat tool.

### M7. Wrap-up

- [ ] **M7.1** `docs/USER-GUIDE.md` and `docs/CODEMAP.md` updated; `docs/mac-plan.md` §1 and §10 if a
  platform-specific part was touched.
  USER-GUIDE and CODEMAP updated; `docs/mac-plan.md` not touched (no platform-specific code).
- [ ] **M7.2** Full checks green; a walk through every smoke mode above with screenshots.

## 3. Log

- 2026-12-23: M1, M2.1, M2.2, M2.5, M3, M4.2, M5.3, M6 built and checked (see each box). Checks on the branch:
  Checks (2026-12-23): `cargo fmt --all`; `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo test --workspace --no-fail-fast`: 2829 passed, 22 failed, 51 ignored, all 22 in crates this work does not touch (`bhippi-engine` gpu_turn timeout, `bhippi-game` graph_tools, 20 "no picture" tests in `bhippi-player` tests/editor.rs) while another session was building; run again alone, all 22 pass (`-- gpu_turn graph_tools`: 2 passed; `--test editor`: 20 passed); `cargo build -p bhippi -p bhippi-fake-agent` passes; `BHIPPI_OFFLINE=1 bhippi.exe --smoke` exit 0; the nine `mix-*` screens each exit 0 and were looked at.

## 4. Open choices for the owner

- **Dot colours.** The mockup drew a working chat in green. The app's rule (set earlier by the owner) is:
  working = neutral and pulsing, finished = green, needs you = amber, failed = red. The build keeps the app's rule.
- **Twelve at once.** Twelve chats scroll (three across) instead of all fitting; see M2.3.

