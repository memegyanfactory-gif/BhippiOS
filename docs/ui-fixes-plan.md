# UI fixes — plan

Written 2026-12-10 from the owner's report (screenshots of the sidebar and a chat). Done before engine work starts.
Checkboxes: `- [ ]` not done, `- [x]` done, with evidence after it.

## U1. Sidebar: working projects
Owner: "the animation doesn't look nice … a light rotating around the projects … make the working projects panel sit underneath the project so it doesn't use that space … professional."
- [x] U1.1 Remove the light that rotates around a working project's tile. Replace it with a calm, professional signal: a small steady green status dot on the tile, with a slow, subtle breathing glow only while an agent is working.
- [x] U1.2 Remove the separate "Working projects" column beside the sidebar.
- [x] U1.3 Show a working project's running chats **underneath that project's row** in the Projects list (indented, with status dots and "› N more"), so no extra width is used.
- [x] U1.4 Connector lines: short, tidy git-graph lines from the project row to its chat rows, drawn once (no moving light).
- [x] U1.5 Motion follows the app's standard timing; respects "reduce motion".
- [ ] U1.6 Smoke screenshot of the sidebar with two working projects.

## U2. Computer use
Owner: "two computer uses at once, one inside the app and one outside … show it full screen, not inside the app … a glow behind the mouse … the AI can use the computer properly."
- [x] U2.1 Only one computer-use indicator ever shows: the full-screen overlay. Remove or suppress the in-app one while the full-screen overlay is active.
- [ ] U2.2 The overlay covers every monitor the AI acts on, is click-through, and never blocks input.
- [x] U2.3 A soft glow follows the cursor while the AI moves the mouse; the AI's mouse moves are smoothly animated so the user can follow them.
- [ ] U2.4 Computer-use reliability improvements (see code notes below).
- [ ] U2.5 Tests for overlay state (one active indicator) and cursor-glow lifecycle.

## U3. Chat transcript
Owner: "two task cards in a single chat … both become empty … when the upper one scrolls off, the lower one shows … scrolling should be very nice."
- [x] U3.1 Fix empty task cards when a chat has more than one task card.
- [ ] U3.2 Check the transcript scrolls smoothly with many cards; no blank frames.
- [x] U3.3 Regression test: two task cards in one transcript both render rows.

## U4. Orchestrator
Owner: "after some time it starts blinking … it didn't know my session limits."
- [x] U4.1 Find and fix the blinking.
- [x] U4.2 Give the Orchestrator a tool (and context) that returns current usage and limits per agent and account (5-hour, weekly, reset times).
- [ ] U4.3 Test: the tool returns the same numbers the usage ring shows.

## U5. Usage ring
Owner: "it shows the other Claude account's limit … whatever is running or switched automatically should show that account's limit."
- [x] U5.1 The ring shows the usage of the account the chat is actually using right now, including after automatic account switches.
- [ ] U5.2 Test: two accounts, switch, ring follows.
- [x] U5.3 Owner (2026-12-10): the ring is always shown, for **every** provider (Antigravity/Gemini, Codex, OpenCode, Grok, Kimi …), accurate to that provider. Where a provider exposes limits, show them like Claude's; where it exposes only token usage, show that; where nothing is available, the ring says so on hover instead of disappearing.
- [ ] U5.4 Test per provider: ring data source chosen correctly.

## U7. Background tasks for every provider
Owner (2026-12-10, screenshot of an Antigravity chat running `python -m pytest` while Background tasks showed only "Finished 4"): "for each provider it shows perfectly and works perfectly, like Claude."
- [x] U7.1 Commands an agent is running (any provider: ACP agents such as Antigravity, Codex, OpenCode …) show in Background tasks as running, with their command line and elapsed time, and move to Finished when they end.
- [x] U7.2 Test: an ACP-style in-progress command tool call appears as a running task and finishes with the tool result.

## U8. Every provider as good as Claude
Owner (2026-12-10): "if there are other issues like this for any provider — Codex, Antigravity, Claude, Grok, OpenCode — make sure everything is fixed and works accurately, from planning to thinking to background tasks to creating PRs."
Audit result (2026-12-10), what was fixed now and what remains:
- Fixed: ACP agents' quota and rate-limit errors now trigger account switching (`limit_reason`); MCP tools from ACP agents are labelled MCP; ACP image capability reported correctly; Plan mode on an ACP agent without its own plan mode is enforced by Bhippi (edits and commands refused, with a notice); Codex compaction is marked in the transcript; Background tasks no longer says ACP agents report nothing; "open in terminal" resumes Antigravity, Gemini, Grok and Kimi sessions; commands of Codex and ACP agents show as background tasks.
- Remaining (protocol support unverified or larger work): Codex rewind/fork (`thread/revert`, `thread/fork`); a Codex slash-command list; ACP steering (ACP allows one prompt at a time; messages are queued, shown as queued); ACP plan-limit readings (no documented method); stopping a single running command for Codex/ACP; Claude-only extras (activity line, turn summary, plan approval card, question tool).

- [x] U8.1 Parity audit: a matrix of every feature × provider (plans, thinking, tools, diffs, background tasks, usage, limits, permissions, models, resume/stop, commands, images, errors, PRs) with gaps listed below.
- [x] U8.2 Fix every gap the provider's protocol allows; where a CLI does not offer the data, the UI says so instead of showing nothing.
- [ ] U8.3 Tests per adapter for each fixed gap.
- [x] U8.4 Switching provider in a chat works every time and is quick. Owner (2026-12-10): "when i change the ai provider it sometimes gives some issues fix that and make sure it is fast too". Found and fixed: a message sent mid-turn after a switch went into the old agent's turn (steered) instead of waiting and going to the new agent; the Orchestrator's context was not sent again to the new agent (also after a CLI exited between turns); the old CLI kept running until the next message. Now the picker tells the core at once (`Core::retarget`): an idle chat stops the old CLI and starts the new one in the background, so the first message does not wait for a cold start, and it still carries the summary of the conversation. Evidence: `picking_another_agent_starts_it_before_the_next_message`, `picking_a_model_on_an_idle_chat_changes_it_in_place`, `a_message_for_another_agent_is_not_steered_into_the_running_turn` (bhippi-core, 181 passed).

## U9. First run that invites
Owner (2026-12-10): after Get started the window is "plain and uninviting" (a small "No projects yet" in the sidebar, "No panels open" in the middle). Make it good-looking, clean and minimal so people start doing things; add a short intro tour. Inspiration: reactbits.dev's Folder (a folder that opens on hover with papers peeking out), done natively in GPUI.
- [x] U9.1 A native animated folder (`bhippi_ui::folder_art`): back, tab, three papers with git-graph lines (the green start node), a front flap that tilts open on hover; eased, about 0.3 s, still when idle, no motion with "motion off". Evidence: `folder_art::tests::the_folder_opens_smoothly_and_settles`, `with_motion_off_it_jumps_and_never_asks_for_frames`; `first-run-open-small.png` (open), `first-run-small.png` (closed).
- [x] U9.2 The centre with no project yet is a start screen: the folder, one headline, a clear main action (Open a folder) next to New project, and quiet secondary tiles (Try a sample, Ask the Orchestrator, Take the tour). Try a sample makes a small starter project in the Projects folder. Evidence: `first-run-small.png`, `first-run-large.png`; `shell::new_project::sample_tests::the_sample_gets_a_free_name_and_its_files`. The tile descriptions are fixed at two lines (a wrapped line in a flex row was measured as one and drawn over the title at 1920×1040).
- [x] U9.3 The sidebar's "No projects yet" uses the small folder and stays quiet (the centre leads). Evidence: `first-run-small.png` (folder, "No projects yet", no repeated buttons; the nav keeps Add project).
- [x] U9.4 "No panels open" matches: a smaller hero with New chat and a pill of tool buttons (Files, Terminal, Browser, Git, Mission Control) with tooltips. Evidence: `first-run-panels-small.png`, `first-run-panels-large.png`; `workspace::start::tests::the_launcher_offers_each_tool_once_with_a_tooltip`.
- [x] U9.5 Intro tour: six steps (what Bhippi is, projects, chats and agents, side tools, Mission Control and the Orchestrator, settings and the load limit), each one idea with a small drawn visual; step dots, Back / Next / Skip, arrows, Enter and Esc. Shown once after Get started (then on to Providers or home as before), saved as `tour_done`. Evidence: `tour-1-small.png` … `tour-6-small.png`, `tour-3-large.png`; `shell::tour::tests::next_back_and_skip_move_through_the_steps`, `the_tour_is_six_short_steps_with_one_idea_each` (checks the shortcuts it names are the defaults). The card keeps one height on every step. Not yet clicked through by hand from a fresh data folder (Get started → tour → Providers) [unverified].
- [x] U9.6 The tour can be opened again: Settings › About, the command palette and the start screen. Evidence: Settings › About › Getting started › Take the tour, palette item "Intro tour", the start screen's Take the tour tile (code in `settings_pages.rs`, `palette.rs`, `start.rs`); not screenshotted.
- [x] U9.7 Smoke keys: `first-run` (the empty start state), `first-run-panels` (no panels open with a project), `tour-1` … `tour-6`; screenshots looked at at a small (1100×680) and a large (1920×1040) window. Evidence: `BHIPPI_SMOKE_SHOW=first-run|first-run-open|first-run-panels|tour-1…tour-6`, every one looked at; `--smoke` exit 0.
- [x] U9.8 Tests: tour steps and navigation (pure), `tour_done` saved once, folder opening curve. Evidence: `shell::tour::tests::the_tour_shows_once` and the tests above; `cargo test --workspace` exit 0, clippy exit 0. Light theme not screenshotted (no smoke switch) [unverified].

## U10. Sidebar: two states, not three
Owner (2026-12-10, after trying v0.1.21): the sidebar button (Ctrl+B) cycles three layouts: (a) the full labelled sidebar, (b) the icon rail alone, (c) the icon rail plus a "Working projects" panel with animated connector lines. Keep (a) and (b); remove (c).
- [x] U10.1 The toggle goes back and forth between Full and Rail only; the rail's » opens Full; a project's menu opened from the rail no longer opens (c). Evidence: `SidebarMode` has two variants (`sidebar_collapsed.rs`); test `the_toggle_goes_between_two_states_and_round_trips` (`cargo check -p bhippi -p bhippi-ui --tests` exit 0; the tests are written and run in the lead's full pass, by the owner's process of 2026-12-11).
- [x] U10.2 Remove the code only (c) used: the `RailPanel` state, the "Working projects" panel (`render_multi_panel`), the one-line-per-project connectors and their lanes (`kit::link_lanes`, `kit::lane_x`). Evidence: removed with `render_multi_project`, `multi_links`, `multi_panel_shown`, `link_probe`/`LinkEnd`, the anchors' `tiles`/`heads`/`panel` and their test; nothing else used them (cargo check exit 0, no dead-code warnings).
- [x] U10.3 A saved `sidebar.mode` of `rail-panel` opens as the rail (b). Evidence: `SidebarMode::from_key`; test `a_saved_rail_beside_the_panel_opens_as_the_rail` (`cargo check -p bhippi -p bhippi-ui --tests` exit 0; the tests are written and run in the lead's full pass, by the owner's process of 2026-12-11).
- [ ] U10.4 The connector's redraw timer runs only while a connector is drawn (it ticked at 5 a second in the rail and in Multi-chat's Full state, where nothing was drawn); measure the idle redraws before and after.
  - Done in code: `ensure_connector_tick` asks for frames only while the connector is drawn (`connector_shown`: Full with the panel taking width) **and** a chat of its project works; at rest the line is still (no breathing pulse, `PULSE_TICK` removed; test `the_connector_glows_while_working_and_is_still_at_rest`).
  - Before (v0.1.21 code, debug build, `BHIPPI_RENDER_STATS=1`, 1100×680, smoke at rest, 8 one-second samples): Multi-chat with the labelled sidebar (`layout-multi`, no connector drawn at all) `workspace` 6–8 renders a second, each also redrawing 3 of the 4 chat views; one chat in Full (`right-cards`) 6–7 a second.
  - After: not measured here (the owner's process of 2026-12-11 leaves runs to the lead). Expected 0 a second from the sidebar at rest [unverified]. To measure: `BHIPPI_RENDER_STATS=1`, `BHIPPI_SMOKE_SHOW=layout-multi` and `right-cards`, `BHIPPI_SMOKE_HOLD_MS=15000`.
- [ ] U10.5 Smoke keys for both states; screenshots looked at, small and large window. Keys added: `sidebar-mode-full`, `sidebar-mode-rail`, `sidebar-mode-toggled` (`layout-multi-rail`, `layout-multi-terminal` and `sidebar-rail` now show the rail). Screenshots not taken: left to the lead's pass.

## U11. Multi-chat: any number of panels, balanced, resizable
Owner (2026-12-10): open as many chat windows as wanted in Multi-chat; each new one re-arranges the others to fit; then any of them can be resized by dragging the borders between them.
- [x] U11.1 Find what stops it (a cap, missing or dead dividers, a layout that snaps back) and write it down here. Found (2026-12-11, reading the code):
  - A hard cap: `MAX_PANES = 4` in `workspace.rs`. `open_chat` with Split *replaced* the focused chat once four were open, `dock_chat` made a fifth drop take the target pane, and the Multi-chat preset closed chats above four.
  - Past four, the tiling was not balanced: `Dock::auto` put two in the first row and all the rest in the second, and a docked tree gave each new pane half of the largest one.
  - The dividers were not the problem: every split has a grip (`divider_grip`, drag and double-click to even), and dragged sizes stay until the set of panels changes (`sync_panels`).
- [x] U11.2 No cap on chat panels opened by the user (the Multi-chat preset still fills at most four by itself). Evidence: `MAX_PANES` is gone; `AUTO_PANES = 4` only limits what the preset and the benchmark open by themselves, and the preset keeps every chat already on screen (`history::tests`, seven on screen kept) (`cargo check -p bhippi --tests` exit 0; tests run in the lead's full pass).
- [x] U11.3 Balanced arrangement by count (rows of columns, rows differing by at most one panel) whenever a chat panel is added or closed; the docked arrangement and dragged sizes are kept until then. **Decision:** a new or closed panel resets to the balanced layout with even dividers (a drop onto a pane keeps the user's docked arrangement, since that is a placement). Evidence: `panel_layout::balanced_rows` (2/3/4 columns up to eight, then about square: 9 → 3·3·3, 10 → 4·3·3), used by auto-fit and `Dock::auto`; `drop_stale_dock` in `sync_panels`; tests `any_number_of_panels_tiles_in_balanced_rows` (1 to 40 panels tile the surface), `dock_auto_tiles_any_number_in_balanced_rows` (`cargo check -p bhippi --tests` exit 0; tests run in the lead's full pass).
- [ ] U11.4 Dividers drag in both directions with the panel minimums; still and sharp while dragging, no work at rest; 3D views in panels do not turn while a divider is dragged. Unchanged code that already does this: `drag_divider` clamps to `PANEL_MIN_W`/`PANEL_MIN_H` (`set_boundary`), a drag lays out at once (`snap`, no easing), nothing ticks at rest, the grip `occlude()`s so a 3D view under it never gets the press. Not looked at on screen yet with many panels.
- [ ] U11.5 Smoke key: several panels after a divider drag; screenshots looked at, small and large window. Keys added: `multi-many` (seven chats, rows of four and three), `multi-many-resized` (after a column and a row divider were dragged; `Workspace::demo_many_panes`). Screenshots left to the lead's pass.

## U15. New terminal in a project, every window movable, the layout remembered (owner, 2026-12-11)

Owner:
- A terminal can't be created inside a project today. The **+** under a project should offer a choice, **Chat** or **Terminal**, and create that inside the project.
- Every window must be movable and resizable the way chats are: terminal, background tasks, editor, usage, browser, mobile and the rest.
- The layout is saved: when the user closes the app it remembers the layout and uses it as the default next time; when the user changes it and closes again, the new layout is remembered. Whatever the user arranges becomes the saved default.

Builds on U11 (any number of multi-chat panels, balanced, resizable; branch `claude/sidebar-multichat-6be114`, not finished).

- [ ] U15.1 The project's **+** opens a small menu (icon rows with short labels, keyboard reachable): **New chat** and **New terminal**, with room for more later. A terminal made there starts in the project's folder (or the chat's worktree when made from a chat), belongs to the project, and shows under it like a chat does (name, icon, running or stopped). Closing the menu with Esc or a click outside does nothing.
  - Built (2026-12-11, `project_new.rs`): a **+** on each project row (on hover, beside ⋯; lit while open) opens New chat / New terminal (icon rows, Tab between them, Esc or a click outside closes it and makes nothing). New terminal opens a shell tab in the Terminal panel in the project's folder and lists it under the project's row (terminal icon, its title, a green dot while it runs; a click brings its tab forward). Tests `a_project_terminal_starts_in_its_folder_and_is_listed_under_it`, `the_new_menu_offers_a_chat_and_a_terminal` (`cargo check -p bhippi --tests` exit 0; tests run in the lead's full pass).
  - Not done: a terminal made from a chat starting in the chat's worktree; the rail shows no terminal rows; project terminals are not kept across a restart (shells end with the app).
- [ ] U15.2 Every panel kind is a first-class window in the layout: chat, terminal, background tasks, editor, files, diff, usage, browser, mobile, Mission Control and the Game pane later. Each can be opened beside the others, dragged to another place (drop zones like the chat's), resized by its dividers, and closed, all the same way.
  - Built: every tool panel's header drags like a chat's (`PanelDrag`), onto the same drop zones (edges dock beside, above or below; the middle swaps); a chat from the sidebar can dock beside a tool but not take its place. One dock tree holds chats and tools (`dock_uid`: a chat's pane id or a fixed id per tool); a drop starts from what is on screen (`Dock::from_node`). Tests `every_panel_kind_has_its_own_dock_id`, `a_layout_tree_becomes_a_dock_tree` (`cargo check -p bhippi --tests` exit 0; tests run in the lead's full pass). Not tried by hand on screen yet; the Game pane does not exist yet.
- [ ] U15.3 Resizing behaves the same everywhere: draggable dividers in both directions, sensible minimum sizes per kind (a terminal keeps at least 20 columns, a browser stays usable), still and sharp while dragging (rule 10), and no work when nothing moves.
  - Built: a divider keeps the largest minimum of the panels its split holds (`panel_min`: browser 360×220, phone 300×360, usage 320 wide, the rest the theme's 240×140, which keeps a terminal well over 20 columns); a drag lays out at once with no easing and nothing ticks at rest. Test `every_panel_kind_keeps_a_usable_minimum` (`cargo check -p bhippi --tests` exit 0; tests run in the lead's full pass). Not looked at on screen.
- [ ] U15.4 The layout is saved: which panels are open, their places, sizes and order, which one has focus, and the sidebar state, per project, plus the window's size and position. It is written when it changes (debounced, never on every pixel of a drag) and on quit.
  - Built: the project's saved panel line (`panels:<project>`) now also holds the arrangement by name (`;dock=R(c:<chat>,C(t:terminal,…))`, `dock::encode_dock`) next to the open tools, layout and divider sizes; the open chats and the focused one (`open-chats`), the sidebar state (`sidebar.mode`) and the window's size and place (`window.bounds`) were already saved. A line is written only when it changed and never during a drag (`sync_panels` skips while a drag is active), and settings are written at once, so a quit keeps the last one. Not saved: which tool panel had the focus.
- [x] U15.5 Opening the app (or a project) restores the saved layout. A panel whose content is gone (a deleted chat, a closed worktree) is dropped quietly, and the rest re-flows. The first run uses a clean default. Evidence: `decode_dock` drops leaves it cannot name and closes up the rest; the sizes come back only when the arrangement came back whole; at launch `restore_saved_layout` runs once the saved chats are open again; a project with nothing saved starts with the default (`SavedPanels::default`). Test `the_dock_saves_by_name_and_drops_what_is_gone` (`cargo check -p bhippi --tests` exit 0; tests run in the lead's full pass); the launch path not run by hand.
- [x] U15.6 The saved layout is the default from then on. A "Reset layout" action (command palette and View menu) goes back to the clean default. Evidence: `Workspace::reset_layout`, the palette's "Reset layout" and a row in the app menu under Bhippi's mark (there is no View menu): tools close, the chats on screen stay and tile by count with even dividers, the right card column shows, the sidebar goes Full, and that is saved as the project's layout (`cargo check -p bhippi --tests` exit 0; tests run in the lead's full pass).
- [ ] U15.7 Tests: the layout's save and load round-trip (every panel kind); a missing chat is dropped on restore; a new terminal from **+** starts in the project folder; dividers keep minimum sizes; a smoke key per state (the menu open, several panel kinds side by side after a resize, the layout restored after a restart); screenshots looked at.
  - Tests written (above) and smoke keys added: `new-menu`, `new-terminal`, `panels-moved`, `layout-restored` (saved, thrown away and put back the way a restart does). Not run and no screenshots: the owner's process of 2026-12-11 leaves them to the lead's pass.


## U6. Ship
- [x] U6.1 fmt, clippy, tests, smoke pass.
- [x] U6.2 Commit and push.

## Code notes
- **U1** `app/src/workspace/aurora.rs`: the orbiting lights and flowing bands are gone; the tile ring and guide line now only breathe slowly (2.6 s). `sidebar.rs`: the flowing line linking working projects is removed; in Multi-chat with the labelled sidebar, `render_inline_chats` (`multi_panel.rs`) puts each project's busy chats under its row, and `render_sidebar` gives the panel no width (`multi_inline`). Beside the icon rail the old panel still shows (the rail has no room for names).
- **U2** Root cause of the double indicator: `app/src/shell/computer.rs` drew an in-window copy of the overlay whenever an agent was in control, on top of the native full-screen overlay. It now draws only for the smoke preview. `crates/bhippi-computer/src/control.rs`: the pointer glides (eased, ≤320 ms) instead of teleporting; clicks get a settle and human gaps (double-clicks register reliably). `overlay.rs`: a soft green halo follows the pointer while in control. Still open for later: overlay covers the primary monitor only; screenshots are GDI; no UI Automation element targeting (listed in the engine-independent backlog below).
- **U3** Root cause: one `PlanMotion` per chat view; two live task lists in a turn reset it every frame, so every row stayed at opacity 0. Now one per list (`plan_motion_for`, `plan_card.rs`), with a regression test.
- **U4** Blinking: the same task-list bug inside the Orchestrator's compact view (it draws every live list in the transcript). Limits: new Orchestrator tool `usage_limits` (`crates/bhippi-mcp/src/chats.rs`) reading every stored reading with account names and reset times.
- **U5** `app/src/workspace.rs` `chat_limits`: between turns, if the chat's stored account is used up or signed out, the ring shows the account the next turn will use (the automatic switch). `limits_popover.rs` + `bhippi-protocol::known_context_window`: providers that report tokens but no window size (Antigravity, other ACP agents) now show context use in the ring and popover; providers that report no plan limits say so in the popover.

## Backlog found while fixing (not yet planned in detail)
- [ ] Computer use on every monitor (overlay and screenshots), per-monitor DPI.
- [ ] Faster capture (DXGI desktop duplication) and an optional screenshot after each action.
- [ ] UI Automation element tree and click-by-name tools; drag, hold-key, region zoom tools.
- [ ] Antigravity quota: read real plan quota if the CLI exposes it (`agy` `/usage`, `/credits`) [unverified].
- [ ] Idle cost of the window at rest (2026-12-11, U10.4: the sidebar connector no longer breathes and its timer runs only while a drawn connector's project works; before-numbers there, after-numbers still to measure; the driver-thread spin below is not looked at.) (found 2026-12-10 while measuring engine A18). With nothing moving the window still draws 5 to 7 frames a second: the sidebar connector's idle breathing pulse (`PULSE_TICK` 200 ms, `sidebar_collapsed.rs`) repaints the whole window, about 2 to 4% of a core and 10% of the GPU's 3D engine in a release build. In about one run in three (with or without a 3D model open) a worker thread inside NVIDIA's Direct3D driver (`nvwgf2umx.dll`) then spins at 20 to 30% of a core for the rest of the run; the window renderer (GPUI, Direct3D 11) owns it, not the 3D viewer (Vulkan). To do: draw only the connector's own area, or pause the pulse when the window is not focused, and find what wakes the driver thread (measure with `hot_threads`-style thread sampling: thread start address in `nvwgf2umx.dll`).
