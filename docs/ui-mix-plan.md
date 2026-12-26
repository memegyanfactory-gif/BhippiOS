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
- [x] **M2.3** Dense grid (tiles too short for a conversation): a tile shows the chat's name, project,
  provider mark, the last thing the agent said and the status line. One composer for the chat in
  focus runs along the bottom of the grid.
  Done: with more chats than fit as conversations (`dense.rs::dense_shown`), each chat is a small tile drawn by the workspace (`render_dense_tile`: provider mark, name, project and agent, the last line, the status and when) and the chat in focus shows as its message box alone under the grid (`ChatView::set_compose_only`, `render_shared_box`, "Writing to <chat>"). Tools keep a column of their own (`panel_layout::tree_dense`, test `a_dense_grid_keeps_the_tools_in_a_column_of_their_own`). A click focuses a tile, a double click opens the chat full size, and "All N chats" brings the grid back. Screenshots `mix-twelve.png`, `mix-chat-open.png`; focus by click seen in `mix-answered.png` ("Writing to Luna"). Not built: the grid scrolls past about thirty chats; it was not tried that far.
- [x] **M2.4** A chat that asks a question shows the answer buttons on its tile ("Needs you: …" in amber).
  Done: `chat_view/dense.rs` (`tile_state`, `answer_from_tile`; tests `chat_view::dense::tests`): a permission request shows Allow and Deny, a single question with up to four options shows them, anything longer shows "Open to answer". In calm tiles the quiet line reads "Needs you: <question>". Smoke `mix-dense-ask`, screenshot `mix-dense-ask.png`; a real click on "chrono" answered the question (`mix-answered.png`).
- [x] **M2.5** Smoke modes `mix-six`, `mix-twelve`; screenshots looked at; resizing stays still and sharp.
  Done: smoke modes `mix-six`, `mix-twelve`, each exits 0; pictures looked at. Twelve chats now show all at once as small tiles (M2.3).

### M3. Quiet title bar  (picture: mix-twelve, top right)

- [x] **M3.1** "N need you · N working" sits left of the tools; it shows only what is true (nothing at rest).
  Done: `top_bar.rs` (`bar-status`), `bar.rs::attention_counts`; visible in `mix-tree.png` ("1 needs you · 1 working"), absent in `mix-six.png` where nothing runs.
- [x] **M3.2** The tool buttons sit in one raised pill; the ones used rarely move into a "More tools" menu.
  Every tool stays reachable and keeps its shortcut.
  Done: `top_bar.rs` (the pill, `render_more_tools`, `MORE_PANELS`); screenshot `mix-more.png`. No shortcut changed.

### M4. Chat actions  (pictures: mix-chat-menu, mix-archived, mix-delete)

- [x] **M4.1** The chat menu gains Stop (only while working), Rename (F2), Keep on top, and Switch provider.
  The same menu opens from a tile's "…" button and by right-click on a tile or a tree row.
  Done: Stop, Rename, Keep on top (`store.set_chat_pinned`, test `tree::tests::chats_kept_on_top_come_first_with_their_sub_chats`) and Switch provider are in the row menu (`sidebar.rs::render_chat_menu`); it opens by right-click on a tree row, and on a small tile from "…" or right-click (`mix-tile-menu.png`). A calm tile's header opens its menu by its name or right-click (`mix-header-menu.png`). F2 renames the chat in focus (`RenameChat`, `mix-rename-f2.png`). All three were exercised with real clicks and keys in a test window.
- [x] **M4.2** Archive shows an Undo note for a few seconds.
  Done: `workspace/archive_note.rs`; smoke `mix-archived`, screenshot `mix-archived.png`. Undo calls `restore_chat`; the click itself was not exercised by a test.

### M5. Provider picker  (pictures: mix-providers, mix-switch-provider, mix-add-account, mix-local-models)

- [ ] **M5.1** One compact panel: a slim column of provider marks (ring = what is left this week, dot =
  update available, dim = not signed in), then small account rows (name, plan, 5-hour left, week
  left), then large model rows with their own ring, then Effort.
  Partly done: one mark per agent, small account rows with what is left and a ring, large model rows with a ring where the provider reports that model's limit, Effort (`picker.rs`, `picker_accounts.rs`); screenshot `mix-picker.png` (made-up accounts on the demo agent). The plan name is not shown on the account row. Not yet seen with real signed-in accounts.
- [ ] **M5.2** Add account on every provider that supports several accounts, in the panel itself (name,
  then sign-in or API key). Providers that cannot: the row explains why instead of failing.
  Mostly done: "+ Account" turns the picker into a form (`picker_new_account.rs`, test `an_account_name_is_tidied_and_may_be_left_out`; smoke `mix-new-account`, screenshot `mix-new-account.png`): a name, and an API key for providers that take one. A key account is saved from the panel and nothing else opens. An account that signs in is made from the panel and its sign-in starts at once, but the progress of that sign-in shows in Settings › Providers, because the CLI's login runs in the terminal there. A provider with a single sign-in shows "One account" with the reason on hover. Not tried with a real second account (that would sign in to the owner's providers).
  BLOCKED (the last step only): showing the sign-in's progress inside the picker needs the login terminal moved out of Settings; not done here.
- [x] **M5.3** Rings show only limits the provider reported; no reading, no ring. Amber at 20 % left or less.
  Done: `picker_accounts.rs::model_window` and `left_text`, tests `chat_view::picker_accounts::tests`; colours come from `limits::level_color` as elsewhere.
- [ ] **M5.4** Picking a model switches at once (provider switches keep the existing hand-over summary).
  Already so before this work (picking a model row applies it and closes the picker); not changed.

### M6. The Orchestrator names a chat

- [x] **M6.1** When the Orchestrator speaks about or acts on a chat, that chat's tile and bar icon light up
  softly until it moves on.
  Done: `workspace/named.rs` (test `named::tests`), tile outline in `panels.rs`, icon outline in `render_rail`; smoke `mix-named`, screenshot `mix-named.png`. Seen with demo data only: not yet watched with the real Orchestrator calling a chat tool.

### M7. Wrap-up

- [x] **M7.1** `docs/USER-GUIDE.md` and `docs/CODEMAP.md` updated; `docs/mac-plan.md` §1 and §10 if a
  platform-specific part was touched.
  USER-GUIDE and CODEMAP updated; `docs/mac-plan.md` not touched (no platform-specific code).
- [x] **M7.2** Full checks green; a walk through every smoke mode above with screenshots.
  Done: see the Log's second entry (2857 tests passed, 0 failed; lint clean; smoke exit 0); pictures in `docs/screenshots/mix-*.png`.

### M8. The sidebar button has two looks  (the owner's two pictures, 2026-12-26)

"make sure there are only these two when I press the hide and show button on top; it glitches and adds a long
line of a panel which was in the previous edition for 1 frame … make sure opening it or collapsing it is smooth"

What was wrong, filmed in the demo window: closing set the state to the bar at once, and with that the old project
column (220 px wide, with its header, groups and list buttons) came back for the length of the movement. The sidebar
went 196 → 416 → 64 px. The chats beside it got so narrow for that moment that they flipped to small tiles and back.
The chats under the projects vanished on the first frame, and the buttons at the foot changed places half-way.

- [x] **M8.1** Two looks only, in every layout (one chat, many chats, while searching, without projects): the
  floating bar, and the labelled column with each project's chats under its row. The old project column and its
  connector line are gone from the code.
  Done: test `there_is_no_third_look_on_the_way`; films with one chat, four chats, a pinned tree and at 1000 px.
- [x] **M8.2** One movement between them: the width goes straight from one to the other, one look fades out before the
  other fades in, Bhippi's mark stays lit, nothing jumps, a pinned tree moves with it. At once with animations off.
  The cards on the right slide with it, and dividers cannot light up on the way.
  Done: 240 ms, `docs/screenshots/sidebar-close-after.png`, `sidebar-open-after.png`; tests
  `the_movement_is_smooth_from_frame_to_frame`, `a_press_half_way_turns_round_from_where_it_is`. Animations off: read
  in the code only (`set_sidebar_mode` starts no movement then), neither filmed nor tested, as that needs the owner's
  Windows setting changed.
- [x] **M8.3** The chats are arranged for where the sidebar is going, so they never pass through a layout that neither
  look has.
  Done: in the films the chats go straight to their new places; before, they turned into small tiles on the way
  (`docs/screenshots/sidebar-close-before.png`, 1146 to 1250 ms).
- [x] **M8.4** Nothing is lost with the old column: the list view and the state filter are in the project's tree, "Show
  in Explorer" is in the project's menu, a chat's menu opens by right-click in the labelled column too, and "Remove
  project…" asks there (it asked nowhere before). "Focus one project" only changed the old column and goes with it.
  Done: demo screens `sidebar-remove`, `sidebar-chat-menu`, `sidebar-search`, each looked at; lint finds no dead code.
- [x] **M8.5** Project and chat names in the labelled column use the whole row until the pointer is on it.
  Done: seen in the films and in `sidebar-chat-menu`.
- [x] **M8.6** Filmed before and after, every frame looked at; tests, lint, smoke.
  Done 2026-12-26: `bhippi` 347 passed, `bhippi-ui` 319 passed, 0 failed; strict lint of both clean; smoke exit 0 (16 s;
  the build before the change 17 s). Pictures: `docs/screenshots/sidebar-*.png`.

## 3. Log

- 2026-12-23: M1, M2.1, M2.2, M2.5, M3, M4.2, M5.3, M6 built and checked (see each box). Checks on the branch:
  Checks (2026-12-23): `cargo fmt --all`; `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo test --workspace --no-fail-fast`: 2829 passed, 22 failed, 51 ignored, all 22 in crates this work does not touch (`bhippi-engine` gpu_turn timeout, `bhippi-game` graph_tools, 20 "no picture" tests in `bhippi-player` tests/editor.rs) while another session was building; run again alone, all 22 pass (`-- gpu_turn graph_tools`: 2 passed; `--test editor`: 20 passed); `cargo build -p bhippi -p bhippi-fake-agent` passes; `BHIPPI_OFFLINE=1 bhippi.exe --smoke` exit 0; the nine `mix-*` screens each exit 0 and were looked at.
- 2026-12-23 (second commit): M2.3, M2.4, M4.1 built and M5.2 built up to the sign-in's progress view (see each box). The Browser pane no longer draws its empty picture over its address bar when short (`bhippi-ui/src/empty.rs` clips), and tools keep their own column beside small tiles.
  Checks: `cargo fmt --all`; `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo test --workspace --no-fail-fast`: 2857 passed, 0 failed, 51 ignored; `cargo build -p bhippi -p bhippi-fake-agent` passes; `BHIPPI_OFFLINE=1 bhippi.exe --smoke` exit 0; eleven `mix-*` screens each exit 0 and were looked at; answer button, tile focus, tile right-click, double click, F2 and header right-click were each done with real clicks or keys in a test window and the result looked at (`mix-answered`, `mix-tile-menu`, `mix-chat-open`, `mix-rename-f2`, `mix-header-menu`).

## 4. Open choices for the owner

- **Dot colours.** The mockup drew a working chat in green. The app's rule (set earlier by the owner) is:
  working = neutral and pulsing, finished = green, needs you = amber, failed = red. The build keeps the app's rule.
- **Tools beside many chats.** With the small tiles, open tools (Browser, Terminal) take a third of the width in a column of their own. Say if they should instead hide until asked for.

