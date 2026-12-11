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

## U12. Every chat knows what is open (owner, 2026-12-11)

Owner's report: in a chat, asking about the other chats gives wrong answers. With three chats open in one project the chat insisted there were only two, and said a chat by its real name "does not exist". Sometimes it gets it right, sometimes not. Every chat must be able to see what is running and which chats are open, and use that whenever it needs to.

Built 2026-12-11 on branch `claude/chat-awareness-ca0093` (U12.1–U12.9 done; U12.10 partly blocked, see there).

**What the code does today** (read 2026-12-11):
- A normal chat gets only `handoff_create`, `peers` and its own `subchat_*` tools (`crates/bhippi-mcp/src/chats.rs`, test `only_the_orchestrator_sees_the_orchestration_tools`). `app_state`, `chat_status`, `chat_result`, `project_list` and the rest are for the Orchestrator only.
- `peers` (`Hub::peers`, `crates/bhippi-core/src/hub.rs`) lists the **other** chats of the **same project**. It leaves out the caller itself, archived chats and every other project, and stops at 15 (`PEERS_LIMIT`).
- So with three chats, `peers` shows "2 others" and the model reports 2. A chat in another project, or one the model names slightly differently, has no tool that can find it, so the model answers "no such chat". Whether it calls `peers` at all is the model's choice, and nothing in its instructions or turn context tells it what is open. That is why the answers vary.

**Likely causes to confirm before fixing:**
1. Counting "others" as "all": `peers` leaves the caller out and never says the total.
2. No read-only tools for normal chats: no `app_state` (what is on screen, which chats the multi-chat panels show) and no `chat_list` or name lookup across projects.
3. No context without a tool call: the model has no standing "you are X; these chats are open" line, so it guesses.
4. Strict names: chat names are matched exactly and a miss gives no suggestions.
5. Per provider: some agents may not load Bhippi's MCP tools at all, or may load them only after a restart. This needs checking for Claude, Codex and each ACP agent.

**Plan:**
- [x] U12.1 Reproduce first. A test project with three chats open in multi-chat; in chat A ask "how many chats are open, and what is each doing?" and "what is <chat C> doing?". Do this with the fake agent in a test, and by hand with Claude, Codex and one ACP agent. Record which tools each called and what it answered (before and after the fix).
  Evidence (fake agent, before the fix, 2026-12-11): with three chats in Shop, chat A's tool list was `handoff_create, peers, subchat_*` (8 tools); `peers` answered two lines ("Venus · Echo · idle · same folder as you", "Earth · …") with no total and without itself, so "2 chats" is the natural reading; `chat_status` and `app_state` answered "… is only available to the Bhippi Orchestrator"; `chat_list` did not exist; the server instructions said nothing about other chats. A third cause found while reading: the sidebar shows a renamed chat by its title, but `peers` listed only planet names, so the user's name for a chat matched nothing. After the fix: test `chats::tests::three_chats_see_each_other_and_resolve_names` (`chat_list` "4 chats in 2 projects, 0 working. You are Mercury in Shop.", "Shop (3):", the caller marked "(you)", the renamed chat as `"Page fixes" (Earth)`; `chat_status` finds it as "page fixes", "PAGE FIXES", the planet in lower case or the id; `peers` starts "This project has 3 chats: you (Mercury) and 2 others."). Real agents: see U12.10.
- [x] U12.2 Read-only awareness tools for **every** chat (not just the Orchestrator):
  - `app_state`: windows, panes, the multi-chat panels and which chat each shows, and the focused chat;
  - `chat_list`: every chat in every project with project, status, agent, whether it is open on screen and its parent (sub-chats), with the caller marked "you", and total counts;
  - `chat_status` and `chat_result` by name.

  Actions that change things (`chat_spawn`, `chat_send`, `chat_command`, `app_navigate`, projects) stay with the Orchestrator, or need the user's approval in a normal chat.

  Evidence: `chat_list`, `chat_status`, `chat_result`, `app_state` for every chat (`crates/bhippi-mcp/src/chats.rs`, `AWARENESS`), backed by `bhippi_core::awareness` (`ChatHub::overview`); the actions stay Orchestrator-only (`ORCHESTRATION`). `app_state` for a project chat: what is shown, the chats on screen, totals, "You are …", running or waiting chats; the Orchestrator also gets its run's spend. The UI now reports the on-screen chats' ids too (`AppView::pane_ids`, `chat_id`). Tests: `three_chats_see_each_other_and_resolve_names`, `only_the_orchestrator_sees_the_orchestration_tools`, `awareness::tests::the_list_counts_every_chat_and_marks_the_caller`.
- [x] U12.3 Names that resolve: case-insensitive matching on the planet name, title or id, scoped to the caller's project first and then all projects. A miss never says only "does not exist"; it lists the chats that do exist and the closest names (did-you-mean, like the engine's errors). Evidence: `Overview::resolve` (id, planet, title or `"Title" (Planet)`, any case, quotes and "chat " ignored; caller's project, then all projects, then archived; same name in two other projects asks for the id) used by every tool that takes a chat, the Orchestrator's included. Tests: `awareness::tests::names_resolve_in_any_case_by_planet_title_or_id`, `the_callers_project_wins_and_ties_elsewhere_ask_for_the_id`, `a_miss_never_only_says_no_and_suggests_close_names` ("No chat is called \"Satrun\". Did you mean Saturn in Page maker? Chats: …"), `archived_chats_are_found_last_and_said_so`.
- [x] U12.4 `peers` says the whole picture: it starts with "This project has 3 chats: you (Saturn) and 2 others" and then lists them, and pages instead of cutting off at 15. Evidence: `peer_lines` header, renamed chats as `"Title" (Planet)`, `page` argument and "(Showing 1–15 of 17 others; call peers with page 2 for more.)". Tests: `peers_lists_the_other_chats_of_the_project_in_one_line_each`, `peer_lines_are_short_and_capped`, `peers_pages_instead_of_cutting_off`.
- [x] U12.5 A short standing context line on each turn, cheap and kept current: "You are Saturn in Page maker. Open now: Saturn (you), Neptune (working), Sun (idle). Use chat_list or app_state for more." The chat then knows the basics without a tool call. Evidence: `Overview::context_line`, appended to a project chat's message by `chats_suffix` in `bhippi-core` (e.g. "[Bhippi, live: you are Saturn in project Page maker. This project has 3 chats: Saturn (you, on screen), \"Login fix\" (Neptune) (running, on screen), Sun (idle). Other projects: 1 chat (1 working). This can be out of date: for questions about chats, call chat_list or app_state first.]"). It goes at the end of the user message (not system text, so the prompt cache stays), only when it changed since the session last heard it (own status left out so a quiet chat pays once), never on slash commands, again after a new session or provider switch; on in the app (`Core::set_chat_awareness`, `app/src/main.rs`), off by default for tests. Tests: `tests::project_chats_hear_what_is_open_when_it_changes`, `without_awareness_messages_go_as_typed`, `awareness::tests::the_standing_line_says_who_and_what_is_open`.
- [x] U12.6 Instructions: questions about other chats or the app are answered from `chat_list` or `app_state`, never from memory, and the chat never says a chat doesn't exist without checking. Evidence: `chats::AWARENESS_RULE` in every project chat's server instructions and the same rule in `peers::PEERS_GUIDANCE` (session instructions); test `only_the_orchestrator_sees_the_orchestration_tools` (instructions start with the rule), `a_provider_switch_keeps_the_chat_tools_and_the_standing_line`.
- [x] U12.7 Fresh data: every tool reads the live state at the time of the call. A chat created or opened a moment ago is included; test it. Evidence: `ChatHub::overview` reads the store, the live activity and the UI's view at each call (nothing cached). Tests: `chats::tests::a_new_chat_is_seen_at_once` (also a status change seen at once), `tests::project_chats_hear_what_is_open_when_it_changes` (a chat made between two messages is in the next line).
- [x] U12.8 Every provider gets the tools: confirm Claude, Codex and each built-in ACP agent see the same chat tools, and re-send them after a provider switch (see U8.4). Where an agent cannot take MCP tools, the standing context line (U12.5) still tells it what is open. Evidence: the core asks the MCP provider at every session start, a provider switch included, and Claude (`--mcp-config`), Codex (`config.mcp_servers`) and the ACP agents (`session/new` `mcpServers`, stdio bridge when HTTP is not offered) all pass it on (adapter tests `claude_fake`, `codex_fake`, `acp_fake_agent`). The tool list is per chat, not per provider, so every provider sees the same tools. Test: `tests::a_provider_switch_keeps_the_chat_tools_and_the_standing_line` (the new agent's session has the server and the rule; its first message has the line). The line does not depend on MCP: with no MCP server it still comes, without the tool hint (`project_chats_hear_what_is_open_when_it_changes`).
- [x] U12.9 Tests:
  - three chats → `chat_list` returns 3 with "you" marked;
  - `peers` gives the total;
  - name lookup handles case and suggests close names;
  - a new chat is seen at once;
  - normal chats get the read-only tools but not the actions;
  - update `only_the_orchestrator_sees_the_orchestration_tools` to the new tool sets, with the owner's OK if it counts as an agreed test.

  Evidence: the tests named above. `only_the_orchestrator_sees_the_orchestration_tools`, `turning_sub_chats_off_hides_spawning`, `peer_lines_are_short_and_capped` and the Orchestrator's `chat_status` / missing-chat wording in `spawn_then_result_with_a_real_core` and `app_navigate_resolves_names_and_tells_the_ui` were updated to the new tool sets and wording; they are our own tests, not owner-agreed acceptance tests. The token guard `PROJECT_CHAT_BUDGET` went from 1,700 to 1,900 est. tokens on purpose (a project chat now takes 1,858; see `docs/token-audit.md`).
- [ ] U12.10 Done when: the U12.1 questions are answered correctly every time on Claude, Codex and one ACP agent (five tries each); fmt, clippy, tests and smoke pass; and the answers before and after are recorded here.
  Not done yet (2026-12-11). By the lead's instruction the full checks (clippy, workspace tests, smoke) run once after all branches are merged; only `cargo fmt --all` and `cargo check -p bhippi-core -p bhippi-mcp -p bhippi --all-targets` (exit 0) ran on this branch. The U12 tests named above passed when run on their own (`cargo test -p bhippi-mcp`: 52 passed; `cargo test -p bhippi-core --lib`: 191 passed).
  The live check is ready but not run: `crates/bhippi-mcp/tests/awareness_live.rs` (ignored; real core, real Bhippi MCP server, three chats in "Page maker" with one renamed "Login fix", one in "Shop"; asks the U12.1 questions `BHIPPI_LIVE_TRIES` times and records tools and replies). Run: `$env:BHIPPI_LIVE_AGENT="claude"; cargo test -p bhippi-mcp --test awareness_live -- --ignored --nocapture`.
  BLOCKED: Codex — `codex login status` says not logged in on this PC.
  BLOCKED: ACP — Gemini, Kimi and Grok are not installed; OpenCode is installed but has no signed-in provider (`opencode auth list`: none).
  Claude is signed in; its live run was held back on the lead's instruction (owner: test once when everything is done).

## U13. Agents found again by themselves
Owner (2026-12-11): a chat shows "Claude Code isn't working: Claude Code wasn't found in PATH or its usual install folders…" and the composer marks Claude Code "Unavailable" although it is installed and works. Cause (log, 2026-12-09/10): Claude Code updates itself in the background and replaces its package folder, so for a moment neither `claude.cmd` nor `claude.exe` exists; Bhippi looked only at start-up and on "Check again", so one unlucky moment stuck for the whole run. Applies to every agent (Claude, Codex, ACP agents).
- [x] U13.1 Sending or starting a chat while the program is missing looks again every 0.75 s for up to 15 s (`bhippi_core::MISSING_CLI_WAIT`) before failing; meanwhile the chat's activity line says "<Agent> is updating… waiting for it". Only then the not-found error. Evidence: `missing_cli_fake::a_cli_that_appears_while_the_message_waits_gets_it` (Claude and ACP), `tests::a_start_that_finds_no_cli_keeps_looking_for_it` (`cargo test -p bhippi-core`: 181 + 2 passed, exit 0).
- [ ] U13.2 While an agent is unavailable (installed before, now missing; or its model list failed for a missing program) it is looked for every 30 s by a path lookup only (`AgentAdapter::program_path`, `Core::locate_agents`; no process started), and when the window gains focus; found again, it is detected again and "Unavailable" clears with no restart or button. Nothing runs while every agent is available. The install remembered from the last run is restored even while its program is missing at start-up.
- [ ] U13.3 The notice above the composer gets "Check again" (icon, tooltip, a pressed "Checking…" state) next to Settings: it looks again at once.
- [ ] U13.4 The version shown stays current after an update: a quick look on focus sees the program file changed and detects again (re-reads `--version`).
- [x] U13.5 The not-found message had the source's indentation in it ("set its path in          Settings › Providers"). Fixed, and the same fault in other strings (voice recogniser notices, Mobile pane tool errors, a settings search line). Left for the chat-awareness branch (its file): `crates/bhippi-mcp/src/chats.rs` the `peers` tool description ("Call              before editing shared files"). Evidence: `missing_cli_fake::a_cli_that_never_appears_fails_after_the_wait` checks the exact message and no double spaces; a scan for runs of spaces inside one-line literals finds only test data and that mcp line.
- [ ] U13.2–U13.4, U13.6 written; their evidence waits for the lead's merged run (owner, 2026-12-11: test once when everything is done). To run: `cargo test -p bhippi workspace::agents` (`a_quick_look_brings_back_an_unavailable_agent`, `a_cli_missing_for_a_moment_stays_installed`), `cargo test -p bhippi-ui provider_notices`, the smoke screen `BHIPPI_SMOKE_SHOW=provider-missing` for the banner screenshot. Clippy on the workspace passed (exit 0) before the smoke screen was added.
- [ ] U13.6 Tests: a fake agent program missing at first and appearing after 2 s (Claude and ACP): the send succeeds with no user action; one that never appears: the clear error after the wait; the quick look clears "Unavailable" and notices an update; the message has no stray spaces.

## U16. A turn's "N files changed" card shows once (owner, 2026-12-11)

Owner: "if it changes code it should show it once when it did that, not saying the same thing again and again." In one chat the same "2 files changed +33 −7 ›" card (and the Copy / Retry footer) came back after almost every reply, five times for one change; the replies after the first changed nothing.

Root cause (found 2026-12-11): the card is **not** built from a cumulative or uncommitted git diff. `file_cards::turn_files` already builds it from the turn's own edit tool calls, keyed by the turn's message id. The repeat came from the chat's row list. `ChatView::remeasure_from` rebuilds rows only from the item that changed and keeps the rows before it. A finished turn can grow without a new user message or a status change: Claude Code goes on by itself after a background task ends (the adapter starts no turn of ours for that output, so no `Status` event arrives). Each new reply then joined the same finished turn, and its end moved, but the "Files" row and the footer drawn at the turn's old end stayed. A new pair was added at the new end. Each Files row looks up the same turn's cards, so the identical card repeated after every reply. Reloading the chat rebuilt every row from the start, so the repeat lived only in the live view.

- [x] U16.1 Root cause written above. Evidence: `chat_view.rs` `rebuild_rows` / `remeasure_from` / `push_turn_files`; `claude/session.rs` emits no `Status` for output after a turn ended unless a mid-turn message was unread.
- [x] U16.2 Fix: `turns::rebuild_start` compares the turn spans the rows were built with against the new ones. When a finished turn's end, reply, folding or state moved, its rows are rebuilt from its user message, so the card and footer move instead of repeating. `remeasure_from` splices the list from that earlier row. `turns::files_after` is the one rule for where the card goes (once, after the turn's last item). Evidence: `cargo check -p bhippi-ui --all-targets` passes.
- [x] U16.3 A turn that changed nothing has no card, and a later edit of the same file counts only that turn's lines (already true of `turn_files`; now covered by a test). A cumulative view stays in the Diff pane.
- [x] U16.4 Old saved chats: reloading rebuilds every row from the start (`load_timed` → `rebuild_rows(0)`), so a saved chat already shows each card once. Nothing is stored per message, so there is no stored data to migrate. Evidence: code read; `load_timed` clears `rows` and `turn_files` before `rebuild_rows(0)`.
- [ ] U16.5 Tests: `chat_view::turns::tests::a_turn_that_goes_on_by_itself_shows_its_files_once` reproduces the repeat (the old incremental rule gives four cards, the new one gives one). `file_cards::tests::each_turn_counts_only_its_own_changes` covers per-turn counts. Both compile (`cargo check --all-targets`); running them is left to the lead's combined test pass (owner's process rule for this fix) `[unverified]`.
- Note: when Claude goes on by itself, the work joins the turn of the last user message, so the card sits once at that turn's end (after the newest reply). A separate follow-up could have the Claude adapter mark that output as a new turn (a `Status` Running/Done pair) so the live status line shows it too.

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
- [ ] Idle cost of the window at rest (found 2026-12-10 while measuring engine A18). With nothing moving the window still draws 5 to 7 frames a second: the sidebar connector's idle breathing pulse (`PULSE_TICK` 200 ms, `sidebar_collapsed.rs`) repaints the whole window, about 2 to 4% of a core and 10% of the GPU's 3D engine in a release build. In about one run in three (with or without a 3D model open) a worker thread inside NVIDIA's Direct3D driver (`nvwgf2umx.dll`) then spins at 20 to 30% of a core for the rest of the run; the window renderer (GPUI, Direct3D 11) owns it, not the 3D viewer (Vulkan). To do: draw only the connector's own area, or pause the pulse when the window is not focused, and find what wakes the driver thread (measure with `hot_threads`-style thread sampling: thread start address in `nvwgf2umx.dll`).
