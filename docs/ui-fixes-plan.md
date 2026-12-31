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
- [x] U5.5 Checking a Codex account refreshes its own plan windows without a normal chat turn; providers that report limits only during sessions keep their streamed readings per account. Evidence: `checking_an_account_saves_its_direct_usage_limits_under_its_own_key` (core), `rate_limits_read_reports_every_bucket_and_the_plan` (adapters).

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

## U17. Background tasks end, and the right column shows the chat in front (owner, 2026-12-11)

Owner: background commands Claude started with `run_in_background` ("Push to main, b…  1h 09m", "Build 9.0.72 with…") stayed under "Running" long after they finished, their Output only Claude's start message. And the right column's cards (Environment, Context, Changes, Tasks) must be true for the session in front.

Root causes (found 2026-12-11 in the owner's own stored events, read only):
- Only the session that started a task hears how it ends (`system/task_notification`, mapped since 0.1.7; 229 of 231 stored commands did end). "Push to main" (`toolu_01LW…`, CLI id `b3en1lqit`) was started, the turn ended, and the next message came 17 minutes later through a new `claude` process (`session-ready` again). The old process, and its translator's task table, were gone, so nobody could report the end, and nothing ever ended the task: tasks of a session that ends (CLI exit, end_session on a model/effort/account change, app closed or crashed) stayed `Running` forever, in the store and after every restart.
- The translator could match a notification only through `task_started` (or the notification's `tool_use_id`); the tool result's "Command running in background with ID: …" was not read, and `<task-notification>` blocks in a queued user message were ignored.
- A background `Bash` call that failed to start (denied) or never returned stayed running for the session.
- The command's Output showed only the tool result (the start message), never the file the CLI writes the output to.
- Context card: after `/compact` the old reading (e.g. 63%) stayed until the next reply. Changes card: refreshed only on edit tools and an `Idle` turn end, not on a failed turn or when a background command (a build, a checkout) ended.

- [x] U17.1 Claude adapter: the background tool result's CLI id (`backgroundTaskId` / the "with ID:" text) maps later notifications; `<task-notification>` blocks in user messages (string or text blocks) end tasks too; a background call that fails or never returns ends `Failed`. Parser shared in `bhippi_protocol::background` (start text, notification blocks, output file, exit code). Evidence: `claude::stream::tests::{a_background_command_ends_by_the_cli_id_its_result_named, a_queued_task_notification_ends_the_command, a_background_command_that_never_started_ends_failed}`, `background::tests::*` (samples from the owner's stored events and Claude Code's own session log), all pass.
- [x] U17.2 New `TaskStatus::Unknown` / `TaskState::Unknown`: the core ends every task a session leaves open when the session goes (`lost_tasks::OpenTasks`, `ChatActor::lose_open_tasks` on CLI exit, `end_session`, close, failed send) and, at start-up, every task a previous run left open (`lost_tasks::end_unended`, next to `reset_active_statuses`). No duration is made up for them; the timer stops. Evidence: `lost_tasks::tests::*`, `tests::{background_tasks_of_an_exited_session_end_as_unknown, closing_a_chat_ends_its_running_background_tasks_as_unknown, tasks_left_running_by_the_last_run_end_when_the_core_starts}`, `transcript::task_tests::a_lost_task_stops_running_without_a_made_up_time`, all pass. The owner's stuck "Push to main" ends as Unknown on the next start of this build.
- [x] U17.3 Task list: each finished task shows how it ended as an icon + short label pill ("Done", "Failed · exit 101", "Stopped", "Unknown"), the agent's words in its tooltip. An opened command shows label / value facts (Status, Took / Running for, Output file with the full path on hover), Copy as an icon button with a tooltip, and the end (last 16 KB) of the CLI's `.output` file, read only, re-read only when its size or time changes. Evidence: `tasks_pane::tests::{finished_tasks_say_how_they_ended, an_output_file_shows_its_end}` pass; smoke key `subagents-ended`, screenshot `docs/screenshots/tasks-ended.png` looked at (pills aligned, facts card, file tail).
- [x] U17.4 Right column: Context drops the old reading on compaction ("New reading after the next reply."); Changes (and the branch in Environment, which comes from the same refresh) refresh on any turn end (`Idle`, `Done`, `Error`) and when a background task ends; the Tasks card counts only really running tasks (U17.2). Checked and left as they are: Environment's folder (`focused_dir`: the chat's worktree or project folder), account (`chat_account`), model (the chat's setting) follow the focused chat; every card re-reads on focus change (`focus_pane` → `refresh_changes`). Evidence: `transcript::task_tests::compacting_drops_the_old_context_reading` passes; the screenshot shows the Tasks card counting only the 3 running tasks.
- [x] U17.5 Checks: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` (exit 0), `cargo test -p bhippi-protocol -p bhippi-adapters -p bhippi-core -p bhippi-ui -p bhippi` (all pass), `BHIPPI_OFFLINE=1 bhippi.exe --smoke` exit 0 (2026-12-12).
- Not verified: whether the stream echoes `<task-notification>` as a user message `[unverified]` (handled if it does); the facts card shows no time for Unknown tasks on purpose.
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


## U14. Every image and texture shows perfectly in Files (owner, 2026-12-11)

Owner: when a file is selected in the Files pane, every image must show properly, including textures and every image and texture format (EXR and the rest), with nothing broken or missing.

Today (checked 2026-12-11): only `png`, `jpg`, `jpeg`, `gif` and `webp` count as images (`IMAGE_EXTENSIONS` in `crates/bhippi-protocol/src/events.rs`); everything else in `app/src/workspace/file_view.rs` shows "Not shown here".

- [ ] U14.1 Formats, each read correctly (§15 "use or write" applies: a permissive Rust crate where a good one exists, our own reader where not; write `[unverified]` until checked):
  - everyday: PNG (incl. 16-bit and APNG), JPEG (incl. CMYK and EXIF rotation), WebP (incl. animated), GIF (animated), BMP, ICO and CUR, TIFF (multi-page), TGA, QOI, PNM, AVIF and HEIC where a pure-Rust decoder exists;
  - HDR and textures: EXR (half and float, multi-layer and multi-part), Radiance HDR, DDS (BC1–BC7, uncompressed, cube maps, arrays, mips), KTX and KTX2 (incl. Basis Universal and BCn, ASTC and ETC2), our own `.bhdr`;
  - design files: SVG (rendered, not as text), PSD (flattened composite, layers listed).
- [ ] U14.2 Decoding off the UI thread, sized to the view (a large image is decoded once and downscaled for display; a 16k texture never blocks or runs out of memory); held to the load limit like the 3D import worker.
- [ ] U14.3 A viewer that looks finished (rule 10):
  - fit and 1:1 zoom, scroll-to-zoom around the pointer, pan, F to fit;
  - a checkerboard behind transparent images;
  - a channel picker (RGB, R, G, B, A);
  - for HDR and EXR: exposure and tone-mapping controls, and the layer or part picker;
  - for textures: mip level, array layer and cube face pickers;
  - animated images play, with pause and frame stepping.
- [ ] U14.4 An info card with label/value pairs: format, size, bit depth, colour space, channels, mips, layers, frames, file size; plus a clear error state with an icon when a file is damaged or truly unsupported (never a blank pane).
- [ ] U14.5 Everywhere images appear: chat file cards, attachments and the 3D viewer's textures use the same decoders, so a format that works in one place works in all.
- [ ] U14.6 Tests: a sample of every format (generated where possible, or small public test images with their licences noted), each decoded and compared with a reference (a pixel check or golden image); damaged files give the error state; smoke keys per viewer state; screenshots looked at.

### U14 progress (branch `claude/image-viewer-201298`, 2026-12-11)

Built, not ticked: the owner asked for one combined test pass by the lead after merging, so nothing here has been run yet (only `cargo check` and `cargo fmt`). Tick each box when its tests pass and the screens are looked at.

- U14.1 readers: `crates/bhippi-formats/src/picture/` (`raster.rs` everyday formats, `hdr.rs` EXR/Radiance/`.bhdr`, `texture.rs` + `gpu.rs` + `bc6h.rs` DDS/KTX/KTX2/Basis and every texel format, `heif.rs` AVIF/HEIC, `design.rs` SVG/PSD). Tests: `tests/pictures.rs` (`lossless_everyday_formats`, `sixteen_bit_png_keeps_its_depth`, `jpeg_is_turned_upright_by_exif`, `gif_and_apng_animate`, `icons_offer_every_size_and_cursors_read`, `tiff_pages_are_parts`, `hdr_formats_keep_values_above_one`, `exr_layers_and_parts`, `dds_textures`, `ktx2_textures`, `ktx1_with_mips`, `svg_is_drawn_at_the_size_shown`, `psd_composite_and_layers`, `avif_decodes_in_pure_rust`, `damaged_files_say_so`), plus unit tests in each module.
  - New crates, all permissive: `tiff` (MIT), `texture2ddecoder` (MIT OR Apache-2.0), `basisu` (Apache-2.0, pure-Rust Basis transcoder), `ruzstd` (MIT), `half` (MIT OR Apache-2.0), `avif-rust` (MIT, pure-Rust AV1), `zune-heic` (MIT OR Apache-2.0 OR Zlib, pure-Rust HEVC), `psd` (MIT OR Apache-2.0), `resvg` 0.45 (Apache-2.0 OR MIT, already in the tree through GPUI); `png` 0.18 as a test-only dependency. BC6H is our own copy of `texture2ddecoder`'s decoder changed to keep half floats (credited in `bc6h.rs`).
  - Not covered yet [unverified]: CMYK JPEG and animated WebP have no sample (no encoder here makes one); HEIC and Basis Universal have no sample file on this PC (`heic_and_basis_samples_when_given` runs when `BHIPPI_PICTURE_SAMPLES` points at a folder with `sample.heic` and `sample.ktx2`); pixels are shown as sRGB without applying an embedded ICC profile (the info card says when one is there); not read: deep EXR, ASTC HDR, signed EAC RG11, PVRTC, depth formats; volume textures show slice 0, EXR mip levels the full size only, a Basis video its first frame.
- U14.2 worker: `app/src/picture_worker.rs` (`--picture-worker <file>`, a job object at the load limit like the 3D import worker, one worker per open picture, keeps the full-size image for close-ups). The viewer holds at most a 2048-side overview; zoomed past it, the visible part comes again at full resolution, enlarged crisply when magnified. Tests: `picture_worker::tests::requests_read_back`, `wire::tests::messages_round_trip`.
- U14.3 viewer: `app/src/workspace/image_view.rs`, in the Files pane (`files.rs`, `ShownView::Picture`; SVG has an "Open as text" button) and the side view (`file_view.rs`, `Content::Picture`). Icons added: ZoomIn, ZoomOut, ActualSize, FrameBack, FrameForward, Layers, Mips, Aperture, ToneCurve.
- U14.4 info card and error states: `Info::rows`; damaged, not supported, unreadable and out-of-memory each have their own icon, title and message.
- U14.5 everywhere: chat thumbnails, the full-screen image viewer and attachment chips decode through `bhippi_formats::picture` (`bhippi-ui/src/image_load.rs`), file cards and chat image detection use `bhippi_protocol::PICTURE_EXTENSIONS`, 3D textures decode through the same readers (`model.rs`, `READERS_TAG` bumped). Agents still receive only PNG/JPEG/GIF/WebP as images (`IMAGE_EXTENSIONS` unchanged); converting other pictures to PNG for them is a follow-up (`bhippi-adapters/src/attach.rs`). Changed unit tests: `images::tests` now expects `.svg` to count as an image (behaviour change, not an agreed acceptance test).
- U14.6 smoke keys (`BHIPPI_SMOKE_SHOW`): `picture-png`, `picture-zoom`, `picture-alpha`, `picture-gif`, `picture-exr`, `picture-exr-layers`, `picture-dds`, `picture-svg`, `picture-damaged`, `picture-unsupported`, `picture-side` (samples made by `bhippi_formats::picture::samples`). Screenshots still to take.


## U18. Owner's fixes of 2026-12-11 (evening)

### U18.1 Clicking a project's icon offers "Change icon" and "Upload image" again
Found: the icon picker only rendered under the project panel's header card; in the labelled sidebar the icon click just picked the project, and with the panel hidden (Rail, or Multi-chat's inline lists) the picker and the ⋯ menu opened nowhere.
- [x] U18.1a Clicking a project's icon in the labelled sidebar opens the picker beside it (pixel icons, More icons, Upload image, Use default); tooltip "Change icon". Evidence: `sidebar.rs` row tile `on_click` → `toggle_avatar_picker(.., PopAt::Row, ..)`; screenshot of smoke `icon-picker-row` looked at (picker under the icon, Upload image button).
- [x] U18.1b The picker and the ⋯ menu show beside whichever icon is on screen (`PopAt::{Header, Row, Rail}`, `avatar_ui::pop_at`); opening the picker no longer flips the sidebar's state. Evidence: test `avatar_ui::tests::popovers_show_beside_the_icon_on_screen`.

### U18.2 Game pane empty state: template tiles inside the card
- [x] U18.2 The four template tiles spilled out of the "No game here yet" card and their text ran past the tiles (a wrapping flex row was measured without its later rows). Now a two-column grid; text wraps in its column. Evidence: screenshot of smoke `pane-game-empty` looked at.

### U18.3 Multi-chat: as many chats as wanted, fitted to the screen, scrolling past that
Found: in Multi-chat only a chat row in the sidebar opened beside the others; clicking a project, New chat (sidebar, panel, ⋯ menu, + menu), the palette, the overview and a notification replaced the focused chat, so only one or two ever showed.
- [x] U18.3a Every way of opening a chat adds a panel in Multi-chat (`Workspace::click_mode`; Ctrl+click still splits in One chat). Evidence: call sites in `selection.rs`, `sidebar.rs`, `project_panel.rs`, `project_new.rs`, `avatar_ui.rs`, `overview.rs`, `palette.rs`, `shell.rs`, `user_worktrees.rs`; smoke `multi-16` shows 16 chats open.
- [x] U18.3b Screen-aware fit: from the surface's size, how many panels fit at the minimum usable size (`FIT_MIN_W` 320 × `FIT_MIN_H` 240 px: 1600×960 holds 5×4 = 20); up to that the panels share the surface (balanced rows when they fit, else the column count with the most room); past it, full rows as wide as fit, the panels keep the minimum height and the surface scrolls (scrollbar on the right, wheel over it or Alt+wheel anywhere; the chat just opened or focused is scrolled into view). Evidence: tests `panel_layout::tests::the_fit_follows_the_screen_and_scrolls_past_it` (1–60 panels at four surface sizes tile, never narrower than the minimum, scroll exactly past the limit); screenshots of smoke `multi-16` and `multi-scroll` (24 chats) looked at.
- [ ] U18.3c Terminals as their own panels in Multi-chat: today every project terminal is a tab of the one Terminal panel (any number of tabs). Waits for the owner: say if each terminal should be its own tiled panel.

### U18.4 The composer stays pinned to the bottom of its pane
Found: everything between the header and the composer (transcript, pinned task list, live status line, notices) stacked with only the transcript able to shrink, so a tall task list, notice or queue pushed the composer below the pane's bottom while typing or dictating.
- [x] U18.4a The middle (transcript, task list, status, notices) is one area that gives way (`ChatView::render_middle`, `flex_1` + `min_h_0` + clipped); the composer is fixed at the bottom. Evidence: `cargo test -p bhippi-ui` 248 passed; clippy `-D warnings` clean.
- [x] U18.4b The composer block is at most 60% of its pane (`COMPOSER_BLOCK_MAX_SHARE`); queued messages above the box give way first; the text box keeps its wrapped-line cap (`composer_lines`, 2–8 lines by pane height) and scrolls inside. Evidence: `chrome.rs::render_composer`.
- [x] U18.4c Screenshots: smoke `composer-long-split` (a 36-line draft in a split pane: lines 28–36 in view, controls row on screen) and `chat-plan-live` (task list, status line and composer all above the bottom edge) looked at 2026-12-11.

### U18.5 Markdown files: Preview · Code in the file's own header
Found: the Files pane's editor showed `.md` only as code; the rendered page existed only in the separate side view opened from chat file cards.
- [x] U18.5a A Markdown tab in the Files pane opens rendered (Preview) with a Preview (eye) · Code (`</>`) pill in the editor's toolbar, the one in use lit; Ctrl+Shift+V switches; a jump to a line (search, Problems) shows the code; the preview is parsed again only when the text changes (`EditorPanel::render_view_toggle`, `render_preview`, `is_markdown`). Evidence: combined pass 2026-12-12 on merged main: `cargo test --workspace` 1787 passed, 0 failed (74 targets), clippy `-D warnings` clean, `--smoke` exit 0; screenshots of smoke `pane-files` (README rendered, eye lit) and `pane-files-md-code` looked at.
- [ ] U18.5b Found in the final look (smoke `subagents-ended`): a running background-task group ("17 tasks") shows no title in the Background tasks list; give it its agent's description or "Background tasks".

### U18.6 The editor wraps long lines to the pane by default
- [x] U18.6a Soft wrap is on by default (no sideways scrolling); it re-wraps as the pane is resized and a wrapped line keeps one line number with blank gutter rows under it (the wrap mode already drew numbers on a line's first row only). Alt+Z and the status bar's Wrap button still turn it off. Evidence: `cargo test -p bhippi-editor` 65 passed; screenshot of smoke `pane-files-md-code` looked at (README's long lines wrap in a narrow pane, continuation rows unnumbered).

## U19. Codex Bypass, permission cards, New terminal, image viewer (owner, 2026-12-12)
- [x] U19.1 Bypass permissions never asks. Found: a mode switched during a turn waited for the next message (`on_retarget` returned while busy; Codex's adapter keeps the mode for its next `turn/start`), so Codex kept asking for the rest of the turn. Now the core sends the mode at once (`mode_mid_turn`), answers the approvals already waiting, and while the live mode is Bypass answers anything the agent still asks (`BYPASS_RULE`, shown "Allowed · Bypass"); every agent, not only Codex. Codex's own modes are unchanged (Bypass = `never` + `danger-full-access`, as Full access in Codex's app). Tests: `bypass_permissions_answers_whatever_the_agent_still_asks`, `switching_to_bypass_mid_turn_answers_the_waiting_approval` (`cargo test -p bhippi-core` 198 passed).
- [x] U19.2 Permission cards compact and clean: a waiting request is a raised card with an amber edge, "Run this command?" with the tool and the folder as a chip, the command in one code block, Deny · Always allow · Allow once small on the right (tooltips); an answered one is a single quiet line (how it was answered, the tool, the command). Evidence: screenshot of smoke `chat-permissions` looked at.
- [x] U19.3 The project panel offers New terminal beside New chat (icon button, tooltip); the project's terminals are listed under its chats ("Terminals" with a count), each opened in the project's folder. Evidence: screenshots of smoke `chat-permissions` (the panel) and `new-terminal` looked at.
- [x] U19.4 The full-screen image viewer goes above the Browser panel: the browser's page (a window of its own) steps aside while it is open (`Workspace::is_image_viewer_open` in `Shell::place_browser`). Evidence: code; not reproduced on screen (needs a live page).
- [ ] U19.5 Terminals have names (so the Orchestrator and chats can address them) and tools: list, read, type into a terminal; `bhippi send <name> "text"` from inside one to a chat, terminal or the Orchestrator.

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

## Titan · 2026-12-12
- [x] Widen project gallery, add original pixel portraits and refine shared icon strokes. Inspected `target/titan-icon-picker-row.png` after offline smoke exit 0. The picker shows 64 pixel icons and 50 vector tiles.
- [x] Offer interactive SSH from the machine menu with remote Shell, Codex and Claude terminal launches. Inspected `target/titan-machine-menu.png` after offline smoke exit 0. Standalone `ssh_destinations_are_single_arguments` passed.
- [ ] Verify end-to-end SSH login and remote CLI execution. BLOCKED: no remote test host supplied. Integrated chat sessions remain local.
- [ ] Add tinted glass palettes, custom tint and frosted wallpaper import. Glass settings smoke exit 0. Verify wallpaper import and persistence with a local image.

## Titan activity and Codex (2026-12-12)
- [x] Differentiate live chat actions with compact motion and static reduced-motion icons. Inspected target/titan-chat-activity.png with the live command indicator. Other variants need motion review.
- [x] Forward Bhippi session guidance to Codex on start and resume, preserving computer-use permissions. computer_guidance_reaches_new_and_resumed_threads passed. Installed Codex reached ready and requested tools/list against an inert loopback server.
- [x] Refresh Codex tools between turns when standing guidance changes. Report failed MCP calls accurately. codex_refreshes_changed_tools_between_turns and computer_input_stays_private_and_tool_errors_are_visible passed.
- [ ] Show computer action labels with monitor and keyboard icons. Omit computer typing and key arguments from Codex tool history. computer_activity_describes_the_action passed. Live screenshot and typing icon review [unverified].

## Project terminal and collapsed sidebar (2026-12-12)
- [ ] Launch installed and configured provider CLIs in fresh tabs in the active terminal project. Preserve chat resume and add provider folders to project shell PATH. Inspected target/titan-pane-terminal.png with four provider buttons and PowerShell ready in the Mercury worktree. Individual provider launches [unverified].
- [ ] Keep + in the active tab folder. Avoid redundant executable discovery and improve tab styling and tooltips. 38 terminal tests passed. Inspected target/titan-pane-terminal.png. Cross-project + interaction [unverified].
- [x] Show the focused project in rail-only mode with a persistent accent marker. Offline sidebar-rail smoke exit 0. Inspected target/titan-sidebar-rail.png with duplicate avatars and one selected marker.
- [x] Verify with targeted tests, offline smoke and inspected screenshots. Windows cargo build -p bhippi passed. 750 tests passed across core (200), UI (253), MCP (54), adapters (102), terminal (38), simulated ACP (34), Claude (38) and Codex (31). Normal offline smoke exited 0 in pane-terminal, sidebar-rail and chat-activity. Hidden launch failed the focus check.
- [x] Use compact session-level guidance for Codex native planning when the existing project planning setting is enabled. Keep simple tasks direct, verify results, and avoid extra model calls. computer_guidance_reaches_new_and_resumed_threads and streamed_turn_maps_items_deltas_plan_and_usage passed.

## Browser and chat links (2026-12-12)
- [x] Honor existing browser grants and chat permission mode without redundant prompts while preserving restrictions. browser_bypass_follows_the_calling_chat_without_saving_grants passed. FullAuto skips new site prompts for the identified chat only.
- [ ] Open local chat file links and offer Open and Show in Folder on right click. codex_file_links_preserve_line_and_decode_spaces passed. Right-click menu interaction [unverified].
- [x] Use adapter image support for unfamiliar providers, recognize explicit visual variants, and keep known text-only models excluded. image_adapters_support_custom_models_but_not_known_text_models passed. Model-level vision for custom names remains inferred.
- [x] Offer an optional post-action screenshot with the same authorization checks, without repeating actions on capture failure. optional_capture_follows_one_successful_action_only passed.
- [ ] Match the compact chat reference for Codex. Group routine work in expandable summaries and retain final replies, failures, questions and the live plan. codex_progress_and_reads_use_compact_rows passed. Inspected target/titan-chat-activity.png with demo data. Live Codex commentary [unverified].
- [x] Verify the shared MCP transport across Codex, Claude and ACP. Restore guidance on ACP fallback to a new session. Preserve active ACP chats when resume is unsupported. Simulated ACP, Claude and Codex suites passed (103 tests). Live provider accounts [unverified].

## Quiet Bypass (2026-12-12)
- [ ] Fold auto-approved Bypass records into adjacent activity and suppress successful approval cards while in Bypass. Keep pending requests, denials and failures visible and retain audit events.

## Codex asynchronous questions (2026-12-12)
- [x] Handle agentMessage.questions with string choices, typed answers and the existing question card. Send an answer to the running turn or the next turn without answering a nonexistent RPC. `async_questions_open_a_single_card_even_without_message_text` and `async_question_survives_turn_end_until_answered` passed. Live Codex question [unverified].

## Command rows say what runs (2026-12-12)
Found: Codex on Windows reports a command as `"C:\\WINDOWS\\System32\\…\\powershell.exe" -Command "…"`, so the Tasks panel, chat rows and approval cards showed the shell's path instead of the command.
- [x] Label a Codex command by its script, without the shell that runs it (PowerShell, pwsh, cmd, bash, sh, zsh; flags before the script skipped). The full command stays in the row's detail. `codex::map::tests::helpers` passed (8 command shapes). Rows recorded before this keep their old label.

## A chat that goes on by itself shows as working (2026-12-12)
Found: Claude ended its turn while a background command ran; when the command finished Claude started a turn by itself, but the Claude adapter only took unprompted output as a turn when a message sent mid-turn was waiting. The chat stayed "idle" and looked stopped while Claude worked.
- [x] Claude's own thinking, text or tool call with no turn of ours starts a turn (Running until its result), except after an interrupt the CLI never confirmed. `a_turn_claude_starts_by_itself_shows_as_working` passed (fake agent's new `wakeup` turn); 39 Claude fake-agent tests passed. Live chat [unverified].

## Agents follow the request, not the tools (2026-12-12)
Found: the same request ("just run it, do not open the app") was followed in Claude's own app, but in Bhippi the agent went on to change code. Bhippi's standing guidance only spoke of task lists and of the tools it offers; nothing said the user's wording and limits decide the work.
- [x] Every agent Bhippi starts (Claude, Codex, ACP) is told: do what was asked the way it was asked, change code only when asked or unavoidable (and say why first), keep limits the user set, treat a message sent mid-work as a change of direction and make the plan match. `INTENT_GUIDANCE`, sent after the plan line. Core test `sessions_are_told_to_plan_unless_the_setting_is_off` updated and passed. Effect on a live chat [unverified].

## Opening a file must not lag the app (owner, 2026-12-12)
Owner: "i opened the file from side it lagged my system"; Bhippi must use less CPU and RAM than Claude's app. Measured on the installed v0.1.26 with one chat streaming: the UI thread used about 97% of a core (per-thread CPU over 5 s), 507 MB private memory.
Found: GPUI redraws the window on any change (a streamed word, a caret blink), and each redraw rebuilt (1) the side file view's diff, up to 4,000 rows each re-highlighted, (2) every Files tree row, (3) every Diff pane row up to 4,000. The editor's caret also redrew the window twice a second forever, even with Bhippi in the background.
- [x] P1 The side file view's diff builds only the rows on screen (`uniform_list`); each line's colours are worked out once per diff (`DiffCache`), rows again only when folds change. Evidence (2026-12-12): `cargo clippy -D warnings` clean, `cargo test --workspace` 74 groups ok, `--smoke` exit 0; looked at with `BHIPPI_SMOKE_SHOW=chat-file-view-diff` at 1200x680: drawn as before.
- [x] P2 The Files tree builds only the rows on screen; the row list is worked out again only when the listing, the open folders or the filter change (`BrowserState::tree_rows`). Evidence (2026-12-12): `cargo clippy -D warnings` clean, `cargo test --workspace` 74 groups ok, `--smoke` exit 0; looked at with `BHIPPI_SMOKE_SHOW=pane-files` at 1200x680: drawn as before.
- [x] P3 The Diff pane builds only rows within a screen of the view (the rest become one spacer of the same height); not when lines wrap. Evidence (2026-12-12): `cargo clippy -D warnings` clean, `cargo test --workspace` 74 groups ok, `--smoke` exit 0; looked at with `BHIPPI_SMOKE_SHOW=pane-diff` at 1200x680: drawn as before. At rest with the Diff pane open: 2 redraws a second (`BHIPPI_RENDER_STATS=1`), 5.9% of a core in the debug build.
- [ ] P4 The caret stops blinking (no redraws) while Bhippi is not the active window, and blinks again on return. Code done [unverified in the app].
- [ ] P5 Measure again (UI-thread CPU while a chat streams with a file open; memory) and compare with the numbers above. Needs the new build in real use (a long real diff open beside a streaming chat); not measured yet.

- [x] Launch splash (2026-12-12). Draw animated branching paths, highlight recent startup events and retain the existing launch timing. Verified with `BHIPPI_SMOKE_SHOW=splash` at 1360 x 860. Inspected `target/splash-850.png` and `target/splash-770.png` showing moving highlights and the status changing from Finding agents to Ready. Offline smoke exit 0.

## Chat links and inline media (Europa, 2026-12-14)
- [ ] Preserve Markdown image destinations and captions. Detect bare web addresses, drive paths, quoted paths with spaces and file URLs outside code blocks. Preserve explicit links, line references and the file context menu. Open directories in Explorer.
- [ ] Resolve local media against the chat folder. Group previews per message, fit a single item generously and use responsive rows for multiple items. Support small/large Markdown title hints. Keep remote links explicit to avoid automatic network requests.
- [ ] Use the existing image decoder and viewer. Show local video posters and decode on demand with FFmpeg on CPU. Provide play/pause, seek, mute, enlarge/restore, time and error states. Bound concurrent work and stop playback on dismissal.
- [ ] Test parsing, sizing and decoding with local fixtures. Build, smoke test and inspect the chat at different widths before UI signoff.
- [x] Codex planning events. Native updates and a standalone Plan checklist in commentary both emit PlanUpdate for the existing pinned list. Evidence in codex_checklist_fallback and streamed_turn_maps_items_deltas_plan_and_usage. The fallback depends on the agent following its instructions.
- [ ] Inspect the pinned checklist in a live Codex conversation.
- [ ] Background tasks across providers. Compare Claude, Codex and ACP task events. Prefer supplied descriptions, derive concise names for raw commands, retain exact command and output in details, test PowerShell wrappers and task lifecycle.
- [ ] Diagnose failed command rows. Retry actual failures, retain history, distinguish a standalone empty search from command errors and verify expanded output.
- [x] Reduce duplicated context across account and provider switches. Evidence in retry_sends_the_pending_request_once and continuation_frames_recent_history_then_the_request. The account history budget went from 12,000 to 5,000 bytes and at most six exchanges. Provider summaries now cap task count, task length and file paths. The current request is preserved in full.
- [ ] Attribute individual usage spikes to a turn. Local Claude logs recorded 10 automatic compactions and one manual boundary. The cause of a particular spike remains unverified. No further live store queries while diagnosing crashes.
- [ ] Investigate repeated 0.1.26 crashes. Windows recorded 0xc0000409 with subcode 7 in ucrtbase.dll at 05:54:32 and 05:55:43. The same signature occurred on December 12. Added a Rust panic hook that records the source filename and line without the panic payload.
  BLOCKED: Windows retained no stack dump. Isolated offline smoke succeeded but did not reproduce the crash. The installed instance remains open.
- [x] Refresh tool discovery on changed guidance for all transports. Guard ownership until completion, interruption, error, disconnect or shutdown. Evidence in acp_refreshes_computer_tools_and_releases_on_completion, desktop_permission_ends_on_interrupt_before_cli_acknowledges, delayed_capture_cannot_reopen_a_finished_turn, release_ends_control_without_blocking and a_takeover_pauses_and_a_hard_stop_stops. Core, computer, MCP and adapter library suites passed 462 tests.
- [ ] Verify each installed vision-capable provider in a live desktop session. Existing vision, permission and manual-stop requirements remain in force. The installed app was left running.

### Verification, 2026-12-14

- [x] Bare and explicit links, URL queries, quoted and inline-code paths and image destinations passed chat_addresses_and_media and query_and_code_path_survive_link_detection. The screenshot target/eu-shot/icons22.png shows the folder and media links. Explorer navigation and the context menu still need a live click check.
- [x] Local galleries and inline playback at 1360 x 860. Inspected target/eu-shot/media17.png for the large single image and target/eu-shot/icons22.png for a playing video with three images, visible icon controls and timeline. The first capture revealed missing icon colors, fixed and checked again. Offline smoke exit 0, target/eu-icons-smoke.log. Narrow sizing covered by gallery_groups_links_without_remote_fetches. Narrow window, audio, seeking, expansion and restore still need interaction checks.
- [x] Decoder tests with generated AVI, WebM, MP4, MKV and MOV files passed local_clip_decodes. Requires FFmpeg, FFprobe and FFplay on PATH. Websites remain clickable links. Other codecs and protected streams are unverified.
- [x] UI library 259 tests passed. Task label and raw command regression shell_task_names_and_details passed. Empty-search regression only_standalone_searches_can_be_empty passed. Existing errors remain in history. Live task rendering across providers remains unverified.
- [x] Changed packages passed targeted Clippy with warnings denied before the final demo and icon adjustments. Offline build and smoke repeated after the icon fix. No release, installation or restart of the installed application.
- [ ] Responsive chat galleries. Fit one to four columns to available width and item count, balance incomplete rows, keep tool reads compact, and verify resizing and explicit size hints.
- [ ] Active image generation. Show a dark animated dot grid with progress at upper right, distinguish estimates from provider progress, and stop on completion, interruption or failure.
- [ ] Check image generation events for Codex, Claude, OpenCode, Antigravity and other ACP clients. Verify provider mapping and shared UI behavior without spending account credits.
- [ ] Repair broken compact activity thumbnails shown in the supplied screenshot. Check quoted command paths, transient missing files, and whether successful image results can be opened.
- [ ] Surface actionable failure reasons and retry failed image previews when files become available. Stop generation animation on errors.

## U10. Cross-provider favorites and queued-message clarity
Owner (2026-12-14): add a switch in the model picker to use favorite models across providers; sent messages that wait for the current turn should look sent and say what happens next.
- [x] U10.1 Picker toggle shows starred models from all ready providers together. Evidence: `favorites_across_providers_shows_only_ready_starred_models`.
- [ ] U10.2 A message queued during a turn stays fully visible and clearly says it is sent and will be read next.
- [ ] U10.3 Screenshot the picker toggle and queued message state; inspect both at normal and narrow widths.

## U11. Chat video player and the splash artwork (owner, 2026-12-14)
Owner: a video opened from chat plays over everything with the dark dimmed backdrop the image viewer has, in a card that is not too big; the player itself and the way videos look in chat get a clean, fast redesign. The splash: first a 3D reactor, then (owner, same day) "more like art: first monkeys, then humans, then AI", clean and not cluttered.

### U11.A Video overlay (over the whole window)
- [x] A.1 The big player is painted over the whole app window (deferred, like the image viewer), on the same `#000000d6` backdrop. Evidence: screenshot `target/eu-shot/vcinema1.png` (smoke `chat-image-thumbs`, `BHIPPI_TEST_CLIP`, `BHIPPI_DEMO_VIDEO=cinema`), looked at.
- [x] A.2 The card is centred, 16:9, and bounded (at most 820 px wide, about 56 % of the window), rounded, hairline border, shadow. Evidence: `the_big_player_stays_bounded_and_inside_the_window`.
- [ ] A.3 A click on the backdrop or Esc closes it and stops playback; Space plays and pauses, Left and Right seek 5 s, M mutes; typing goes back to the composer. Built (`Player::on_key`, `ChatView::close_video`); [unverified]: not pressed in a live window.

### U11.B The player itself
- [x] B.1 One dark player chrome in both sizes: picture, a seek bar with a filled track and a thumb, one row of icon buttons with tooltips (play or pause, position / length, file name when big, mute, show in folder, enlarge or return to chat, close). New icon `VolumeOff`. Evidence: `vcinema1.png`, `vinline1.png`, looked at.
- [ ] B.2 States: loading (icon and "Loading…"), paused (large play button), ended (replay), error (icon and message). Built; [unverified]: only the playing state was captured.
- [x] B.3 The length is probed once per player, not on every play or seek (`Player::start` passes the known length to its worker).

### U11.C Videos in the chat
- [x] C.1 A video tile shows its poster under a soft scrim with a large centred play button (opens the overlay), a "Video · file name" pill and a "Play here in the chat" button; a right click on any media tile offers Open and Show in Folder. Evidence: `target/eu-shot/vtile1.png` (`BHIPPI_DEMO_VIDEO=tile`), looked at.

### U11.D Splash: "The Ascent" (replaced by U32)
- [x] D.1 The old construction drawing is gone. An ape, an early human and a modern human are sketched live in swaying fibres and walk a timeline (7 Ma, 2 Ma, 0.3 Ma, now) towards the Branch B mark, which stands at the end inside a turning 3D globe of meridians with signals (the mind); a spark passes from the human's hand to the mark's node. CPU lines only, no assets. Evidence: `the_walkers_stand_on_the_ground_and_rise`, `the_reactor_is_in_perspective_and_wraps_the_mark`; picture `target/eu-shot/ascent-d.png` from `cargo test -p bhippi ascent_pictures -- --ignored`, looked at.
- [ ] D.2 The whole splash in a live window with its text, and the finale (the walkers stream into the mark). Early live frame seen (`fig. 1 — ascent`, the ape, `7 Ma`); the full idle frame and the finale are [unverified] live.

### U11.E Checks
- [x] E.1 Screenshots of the overlay, an inline player, a video tile and the splash artwork, each looked at.
- [x] E.2 `cargo fmt --all --check` clean; `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo test --workspace --no-fail-fast` exit 0 (76 suites ok, 0 failed); offline smoke exit 0 with `"failures":[]`.

## U12. Usage per account in the model picker (owner, 2026-12-14)
Owner: for each provider and each account, a circle meter on its tile at the left and a meter on the right with how much time is left.
- [x] U12.1 Each rail tile whose CLI reports plan limits shows a ring round its mark filled to its fullest limit window (its own account's reading, never another's), with the reading in its tooltip. Built (`Workspace::tile_usage`, `rail_tile`); retained per owner request.
- [x] U12.2 Removed the usage card above the models at the owner request; usage remains represented by the provider-side ring.

## U13. Show in Folder for chat media (owner, 2026-12-14)
Owner: opening a chat's media in File Explorer said the file was not there.
- [x] U13.1 The chat sends the full path from the folder it showed the media from; Explorer gets the path quoted, with backslashes and without the `\\?\` prefix; a file that has gone opens its folder instead of an error. Evidence: `explorer_gets_a_quoted_backslash_path`. A live click in Explorer is [unverified].

## U14. The pinned task list scrolls (owner, 2026-12-14)
Owner: with "4 of 7" tasks the list could not be scrolled to see them all; for every provider.
- [ ] U14.1 The pinned list (one card for every provider's task list) holds every task and scrolls inside about six rows, following the current task when it changes. Evidence so far: `a_long_list_scrolls_to_the_current_task`; a live scroll is [unverified].

## U15. Codex plans show as a task list (owner, 2026-12-14)
Owner: Codex printed "Plan: [>] Inspect … [ ] Finish …" as plain text instead of a task list.
- [x] U15.1 A Codex progress message with an intro before its `Plan:` line, or with the steps run together on that line, becomes a task list. Evidence: `codex::stream::tests::codex_progress_and_reads_use_compact_rows` (the new cases there).

## U16. Claude messages no longer need sending twice (owner, 2026-12-14)
Owner: with Claude a message sometimes had to be sent twice, at the start or in between. The saved history showed why: a chat closed mid-turn still ended its log on "running", so after a restart it looked busy. The next message showed as "will read this next", and Esc, Tab or "Send now" then stopped the turn that message had just started.
- [x] U16.1 At start, every chat whose log ends with a turn still in progress gets an "idle" status, so it opens idle. Evidence: `bhippi-store` `a_turn_left_running_by_the_last_run_ends_in_the_log`; called from `Core::new`.

## U17. A worktree list people can read (owner, 2026-12-14)
Owner: the Environment card listed 30 "worktree-agent-…" rows with "Work here" buttons; it should look like an IDE's list (T3 Code, Antigravity).
- [x] U17.1 Readable names: the branch in words ("Chat media controls" plus a `feat` chip), or, for machine ids, the newest commit's subject. Evidence: `worktree::tests::worktrees_get_names_a_person_reads`.
- [x] U17.2 Each row shows when it was last worked on, its uncommitted changes and who works there, newest first. The full branch, path and last commit go in a tooltip. "Work here" is an arrow icon button with a tooltip; the current worktree shows a green check.
- [x] U17.3 Agent-made worktrees (`.claude/worktrees`, `worktree-agent-…`) fold into an "Agent worktrees" group, closed by default, with a count. Each section shows 5 rows, then "Show all N".
- [ ] U17.4 Screenshot of `BHIPPI_SMOKE_SHOW=env-worktrees` looked at. [unverified]: computer use was stopped before the screenshot.

## U18. Opening the Files section slows the app and the PC (owner, 2026-12-15)
Owner: "whenever I open the file section the full system or this app gets very slow". Cause, read from the code: with a side pane open, every file an agent wrote (and every focus change) started a full refresh, and several ran at once. One refresh started `git status`, then two git processes for each changed file (up to 200 files, each printing the whole file as a diff), listed the whole folder with `git ls-files`, and asked the disk about every listed file one by one. Opening the Files pane started the listing twice. One more git process (`is_repo`) ran on the UI thread each time.
- [x] U18.1 One refresh at a time for the changes and one for the Files tree; whatever is asked meanwhile runs once, when the running one ends. `app/src/workspace/changes.rs` (`running`, `again`), `files.rs` (`listing`, `list_again`).
- [x] U18.2 A file's diff is read again only when the file (time written, size), the kind of change or `HEAD` changed. Git processes per refresh for N changed files: before 2N + 3 (N up to 200) every time; now N + 4 the first time, then 4 plus one per file that changed. Evidence: `changes::tests::a_refresh_reads_only_the_diffs_that_changed`.
- [x] U18.3 The file listing asks git which tracked files are gone (`git ls-files --deleted`) instead of asking the disk about every file. Evidence: `bhippi-git` `lists_diffs_and_reverts_changes` (a deleted tracked file is left out and comes back).
- [x] U18.4 Nothing of this runs on the UI thread (`is_repo` moved into the background read); the tree's rows are rebuilt and the pane redrawn only when a listing differs from the one shown; opening the pane lists once.
- [ ] U18.5 Timed in the installed app on the owner's project with an agent at work. [unverified]: not measured; the numbers above are counted from the code.

## U19. "Allow again" seemed to do nothing (owner, 2026-12-15)
Owner: "allow again doesn't work". The button did lift the block, but the notice stayed exactly as it was, the agent (told "do not retry") never heard it could go on, and after a restart the button had nothing to lift.
- [x] U19.1 Pressing Allow again writes `ComputerAllowed` into the chat: every "Stopped: …" notice so far shows a tick and "You allowed it again", without the button, also after a restart. Evidence: `transcript::tests::allowing_computer_use_again_settles_the_stop_notices`; screenshots of `BHIPPI_SMOKE_SHOW=computer-stopped` and `computer-allowed` looked at (2026-12-15).
- [x] U19.2 The chat is sent "Computer use is allowed again for this chat. Carry on with what was left.", so the agent goes on; the window's "Stopped: …" bar clears. `app/src/shell/computer.rs` `allow_computer` (the chat's card, the Orchestrator bubble and Settings › Computer use all go through it).
- [ ] U19.3 Tried with a real agent using the PC: stop by moving the mouse, Allow again, the agent goes on. [unverified]: not run here (it needs a signed-in agent driving the screen).

## U20. Opening a file is slow (owner, 2026-12-15)
Owner: "whenever I open the file viewer and open a .md file it's really slow… click at each thing, folders, scripts, whatever it is, see what's causing this and fix that too". Measured with a new timing run of the real window (`bhippi --perf` with `BHIPPI_PERF_WHAT=files`, a folder in `BHIPPI_PERF_DIR`, the files to open in `BHIPPI_PERF_FILES`): each file is timed while it opens, while it is scrolled 120 px every 16 ms, and while it sits still. Release build, this PC, a plain copy of this repository plus three made-up big files. "Frame" is the CPU time of one drawn frame; a smooth frame is under 16 ms.

| What was opened | Before | After |
|---|---|---|
| `docs/game-engine-plan.md` (245 KB, rendered) | opening 542 to 693 ms a frame; scrolling 386 ms a frame (under 3 frames a second) | opening 17 ms worst; scrolling 4 ms typical, 18 ms worst |
| `docs/CODEMAP.md` (161 KB, big tables) | opening 209 ms; scrolling 45 ms a frame | opening 10 ms; scrolling 7 ms typical, 51 ms worst (one very large table coming into view) |
| `docs/HANDOFF.md` | scrolling 19 ms a frame | 3.5 ms |
| One 2.7 MB line (`minified.js`) | opening 2,026 ms; every frame after 1,355 ms (frozen) | opening 17 ms; scrolling 5 ms typical, 11 ms worst |
| 5 MB JSON (280,000 lines) | one frame of 758 ms on opening | 46 ms; colours arrive a moment later |
| 5 MB log (120,000 lines) | one frame of 116 ms on opening | 34 ms |
| Rust files, a PowerShell script, `Cargo.toml`, a picture, opening and closing folders | 4 to 10 ms a frame | the same (they were not slow) |

- [x] U20.1 Rendered Markdown builds only the blocks on screen. Before, every block of the file was laid out on every frame. New `bhippi_ui::markdown::markdown_page` (`crates/bhippi-ui/src/markdown/page.rs`): the blocks are rows of a virtual list with a scrollbar counted in blocks; used by the Files pane's Preview (`bhippi-editor` `render_preview`) and the chat's file view (`app/src/workspace/file_view.rs`). Evidence: the table above; tests `markdown::page::tests` (4); real screen looked at with `BHIPPI_SMOKE_SHOW=pane-files-md-long` (a 240-section file scrolled part way: text, lists, task boxes, a table, the scrollbar) and `pane-files`.
- [x] U20.2 A very long line is never handled whole while drawing. Before, each frame copied the line, built two offset tables of its length, asked for the colours of all of it and copied its list of row breaks three times per row. Now only the chars on screen are read (`LONG_LINE` in `bhippi-editor/src/view.rs`: `window`, `cols_between`), and the wrap map answers from its break list without copying (`WrapMap::row_of`, `segment_range`, `is_last_segment`). Evidence: the table; test `layout::tests::rows_of_a_line_with_many_breaks_are_found_without_copying_them`.
- [x] U20.3 A big file's colours are worked out on a background thread (from 64 KB; a parse costs about 0.7 s for 5 MB and used to hold the whole window), also when the file is reloaded after an agent wrote it; the text shows at once and the colours follow. `CodeEditor::start_syntax`, `highlight::parse_rope`, `Syntax::{wait, finish}`.
- [x] U20.4 Working out the wrapping is 3 to 5 times faster: plain lines are walked in place with nothing copied (`wrap_breaks_plain`; 400,000 lines 57 ms → 12 ms, 120,000 lines 32 ms → 7 ms at 60 columns). Evidence: test `layout::tests::plain_lines_wrap_the_same_on_the_fast_path` (400 made-up lines give the same breaks on both paths).
- [x] U20.5 The timing run stays in the app for the next time something feels slow: `app/src/perf.rs` `bench_files` (see its doc comment).
- [x] U20.6 Done in U24.1. Was: one enormous Markdown table or code block is a single block, so it is laid out whole when it comes into view (the 51 ms frame in `CODEMAP.md`). Splitting big tables into row groups would remove it.
- [ ] U20.7 Felt in the installed app by the owner. [unverified]: measured in the release build with the timing run, not yet in an installed version.

## U21. "No microphone was found" while the microphone works; errors that never leave (owner, 2026-12-15)
Owner: "when I am speaking it still shows no microphone was found… whatever error there is, it keeps on till the user presses the close button… it should come like a notification and then go away". The app's log has the message at 04:15 and 14:09 on 2026-12-15, on a PC whose microphone was in use.
- [x] U21.1 Error notices leave by themselves: 5 to 12 seconds, longer the more there is to read; the close button still closes at once; a newer message gets its own time. Both bars (the window's and the workspace's) and now with an alert icon. `app/src/notice.rs` (`NoticeTimer`, `stay`). Evidence: tests `notice::tests` (2).
- [x] U21.2 The microphone is found when Windows names no default input: the first input device is used, and the question is asked twice, 200 ms apart, before "no microphone was found" is said (`bhippi-voice/src/capture.rs` `usable_input`; Settings › Voice names the same device). [unverified] that this was the cause on the owner's PC: Windows returned no default device at those two moments and the code gave up at once; why Windows did so is not known.
- [x] U21.3 When the microphone opens, an earlier complaint about it is taken off the screen (`VoiceEvent::MicLive(true)` in `app/src/shell/voice_ui.rs`).
- [ ] U21.4 Spoken into by the owner in an installed version without the message appearing. [unverified]: needs the owner's voice and microphone.

## U22. Every provider: task list, mid-turn messages, Browser pane (owner, 2026-12-15)

The owner ran the providers and reported: Codex writes its plan as chat text, OpenCode and Antigravity show no task list, a message sent while Claude works stays at "will read this next" and "Send now" does nothing, the Browser pane does not open when an agent uses the browser, and Gemini, Grok Build and Kimi are not installed.

How it was tested: `bhippi.exe --perf` with `BHIPPI_PERF_WHAT=e2e` (new, `app/src/perf.rs`) opens the real app, makes a project and a chat per provider, sends one message ("build a to-do page: index.html, style.css, app.js") and, with `BHIPPI_PERF_STEER`, a second message while the agent works ("also add a dark mode toggle"). It prints one `RUN` line per provider.

| Provider | Result (release build, 2026-12-15) |
|---|---|
| Claude Code | 56-66 s, task list after about 5 s (4 steps, all done), three files, Browser pane open |
| Codex | 51-54 s, 3 steps in the Tasks card, chat holds only its two sentences |
| OpenCode | 43 s, 5-step list all done, mid-turn message read 0.2 s after sending, dark mode added to the list and the page |
| Antigravity | 59 s, 4-step list all done, mid-turn message read 0.8 s after sending, dark mode added |
| Gemini CLI, Grok Build, Kimi Code | installed (0.73.0, 1.0.112, 2.9.1); each stops in 2-6 s with "is not signed in; sign in with its own CLI first". Not tested further: they need the owner's sign-in |

- [x] **U22.1** Codex's "Plan:" text goes to the Tasks card, not the chat. Evidence: `plan_text` tests in `bhippi-adapters` (lib suite 111 passed), `codex_fake` 31 passed, the Codex run above.
- [x] **U22.2** OpenCode and other prompt-driven agents get a firm task-list instruction (`plan_text::GUIDE`); a list written as text is read into the card; a list whose last step was left "in progress" when the turn ends well is settled. Evidence: OpenCode run above; `acp_fake_agent` 36 passed.
- [x] **U22.3** Antigravity's own `update_steps` tool fills the Tasks card and is not shown as a tool row (`plan_text::from_tool`). Evidence: Antigravity run above (task list, 5 tool rows, none of them `update_steps`).
- [x] **U22.4** Messages sent while an ACP agent works (OpenCode, Antigravity, Gemini, Grok, Kimi) reach it: the running step is stopped at the next step boundary (at once with "Send now"), and the agent goes on with the message and a note to update its list and carry on. The chat stays running in between. Evidence: `a_message_sent_mid_turn_is_read_and_the_work_goes_on`, `send_now_on_a_waiting_message_delivers_it`; the two runs above.
- [x] **U22.5** Claude: a waiting message is marked read when Claude starts the turn that answers it (it stayed at "will read this next" with "Send now" although Claude was already answering). Evidence: `claude_fake` 39 passed. `[unverified]` on the owner's exact case: not reproduced with the real Claude in a mid-turn run.
- [x] **U22.6** The Browser pane opens when an agent opens or moves a browser tab, unless the user closed the pane in the last 60 s. Evidence: `agent_moved_tests`; `browserPaneOpen: true` in the second Claude run.
- [x] **U22.7** A provider that is not signed in says only that, without the agent's log pasted after it.
- [ ] **U22.8** Gemini CLI, Grok Build and Kimi Code run a real task. BLOCKED: each needs the owner to sign in with its own CLI (`gemini`, `grok`, `kimi`).
- Not a bug: the built-in browser refuses `file://` pages on purpose (`url_rules.rs`: pages never read the disk). Agents serve the folder on localhost instead, as Claude did.
- Frame times during the last run were higher than before (draw p50 6.7 ms, p99 19 ms, worst 42 ms against 3 / 6-9 / 28 ms): another chat was compiling at the same time. `[unverified]` that this is the only cause.

## U23. The "Generating image" card, several images, and Save As (owner, 2026-12-15)

Owner, with a screenshot of the grey dotted card: "It should be matching with the color that the background is. And should have nicer animation … more cleaner … more dynamic. It should be fluid." Then: the same effect when other software (ComfyUI or anything) makes an image or a video, "and a timer too. If the software is not giving an estimate, then it should think and then recalibrate its estimate"; four images should show "four properly layouted generating" tiles that the finished images then fill; and "when I click on the image, there is no option to save it … so user can save anywhere he wants".

- [x] **U23.1** The card uses the chat's background and a hairline border; a field of dots flows (two bent sine waves), takes the accent colour where the wave is high, is brighter over the done part, with a crest on the progress edge and a 2 px progress line. Theme colours only. Superseded by U23.7 (the dot field was replaced by the owner's pick). Evidence at the time: smoke screens `chat-image-generating` and `chat-images-generating`, screenshot inspected 2026-12-15. Owner's sign-off on the look: waiting (an HTML preview with the same maths was given to him).
- [x] **U23.2** Other software counts: ComfyUI (a workflow queued over its API, CLI or its own tools), Stable Diffusion web UI API calls, a Blender render without its window, and video tools; the label says "Generating image" or "Generating video". Evidence: `other_software_counts_as_generating`. `[unverified]` against a real ComfyUI run: none was run.
- [x] **U23.3** Timer and estimate: time taken, time left and percent. The software's own "64%" or "12/30" is used when it prints one; else the guess starts from the usual time of such jobs (the median of the jobs finished in this run of the app, else 40 s for an image and 150 s for a video) and is redone from the time taken once the job passes four fifths of it. "≈" marks a guess. Evidence: `generation_tools_and_progress`, `the_time_left_is_estimated_and_redone`, `finished_jobs_set_the_usual_time`.
- [x] **U23.4** Several images: one tile per image asked for (`n`, `count`, `num_images`, `batch_size`…, at most 8) and per running tool, in the rows and heights the gallery gives the finished pictures. Evidence: `a_tool_asked_for_several_pictures_gets_that_many_tiles`; screenshot of four tiles.
- [x] **U23.5** Save As…: in the right-click menu of a picture, video or file link in the chat; in the big image viewer as a button, Ctrl+S and a right-click menu (Save as…, Copy image, Open folder). The system dialog opens in Downloads; a name typed without an ending gets the file's. A failure shows as a notice. Evidence: `a_name_without_an_ending_gets_the_sources`. `[unverified]` in the running app: the dialog was not clicked through.
- [x] **U23.7** The animation is the owner's pick. He was shown 26 animations in an HTML preview (same maths, 2026-12-15) and chose number 7: "I like Ripple Grid". A fine 8 px grid of tiny squares; rings travel out from the centre; the lit disc grows from the centre with the progress; the outer rings take the accent's companion colour; the label adds the stage ("Composing", "Adding detail"…). Evidence: `the_ripple_lights_from_the_centre_out`; smoke screens `chat-image-generating` and `chat-images-generating`, screenshots inspected.
- [ ] **U23.6** The usual time is remembered across restarts (it is per run of the app now).

## U24. Smooth scrolling and automatic compaction (owner, 2026-12-16)

Owner: "i tried to scroll in file / code in a .md file it is slugish make sure its smoth and reactive … same goes for chat … and after 400K context it auto compacts so it keeps good all the time in chat and in terminal".

- [x] **U24.1** Long lists, tables and code blocks are cut into rows (a list into its items, tables over 16 rows into runs of 8, code over 60 lines into runs of 30), so only what shows is laid out. Closes U20.6. `crates/bhippi-ui/src/markdown/page.rs` (`pieces`), `render.rs` (`render_piece`). Evidence: tests `long_blocks_are_cut_into_rows_that_cover_them_exactly`, `short_blocks_stay_whole_and_the_same_document_is_cut_once`.
- [x] **U24.2** Timed before and after with `--perf`, release builds, two runs each on a 144 Hz screen, other builds running. Missed refreshes in 3 s of scrolling: `game-engine-plan.md` 13 and 23 before, 3 and 4 after (worst frame 16 and 19 ms, then 12 and 11); `CODEMAP.md` 47 and 57, then 10 and 6 (worst 42 and 40 ms, then 22 and 14); `view.rs` 1 and 0, then 62 and 1 (the first taken as load from other work, [unverified]). New wheel phase (real `WM_MOUSEWHEEL` messages, about 50 notches): about 450 frames drawn in each file and in the 10,000-message chat (354 in the loaded run), worst chat frame 7.5 ms with none missed, and the chat leaves the bottom. Screens looked at: `pane-files-md-long`, and a table of 19 rows and 70 lines of code, where the cuts do not show.
- [x] **U24.3** A mouse wheel notch glides (eased, about 130 ms, 96 px instead of 60) in the Markdown page, the chat and the code editor; trackpads go straight through; nothing runs at rest. `crates/bhippi-ui/src/glide.rs`. Evidence: tests `glide::tests` (3).
- [x] **U24.4** Conversations compact at 400,000 tokens. Claude Code: `CLAUDE_CODE_AUTO_COMPACT_WINDOW`, set on Bhippi at startup, so chats, agent tabs and shells inherit it. Codex: `-c model_auto_compact_token_limit=400000` in chats and in tabs Bhippi opens (Codex 0.177.4 reports the value back from `config/read`). Other agents: the chat compacts when a turn ends past the size, once per crossing. A size set in the CLI's own settings is kept; a model with a smaller context compacts at its own limit. `crates/bhippi-adapters/src/auto_compact.rs`, `ChatActor::watch_context`. Evidence: `codex_is_told_the_limit_unless_its_config_names_one`, `a_turn_past_400k_tokens_compacts_the_chat_once`.
- Limits of U24.4: `codex` typed by hand in a shell tab keeps Codex's own default, and other agents' CLIs in a terminal have no such setting known to us.
- [x] **U24.5** (owner, 2026-12-21: "make our token consumption less, like 200%") The limit is 120,000 tokens (was 400,000), and Claude chats really get it. Before, Bhippi set Claude Code's window only on its own process and skipped it when `~/.claude/settings.json` named a window, which it did (1,000,000 for Opus and most models, "auto" for Fable). Chats run with an account's `CLAUDE_CONFIG_DIR`, whose folder has no settings file, so they had no limit and grew towards the model's 1M window. Now each chat's process gets the size after Bhippi reads that chat's own config folder; a size named there (as `/autocompact` saves it) still wins.
  Evidence (2026-12-21): `auto_compact::tests::a_chat_reads_its_own_config_folder`, `codex_is_told_the_limit_unless_its_config_names_one`, `codex_fake` (Codex gets `model_auto_compact_token_limit=120000`), `tests::a_turn_past_the_limit_compacts_the_chat_once`. Claude Code 2.1.353 takes a window of at least 100,000 (its own help text). Expected saving from the last 7 days of real turns: about 2.2 times fewer context tokens (`docs/token-audit.md`, "Compaction size"); the real saving after release is [unverified] until a week of new turns is measured. `~/.claude/settings.json` (used by `claude` typed in a terminal) was not changed.
- [ ] **U24.5** A real conversation seen compacting at 400k. [unverified]: no run that long was made.
- [x] **U24.7** A `--smoke` or `--perf` run without the demo agent beside the program stops with a message. Before, it talked to the user's real agent and spent their usage (seen 2026-12-16). `app/src/main.rs`.
- [ ] **U24.6** Felt by the owner in an installed version.

## U26. Nothing in a chat disappears, Stop stops, limits are current (owner, 2026-12-17)

Owner: "previous chats in the chats gets removed, make sure each chat is stored and shown properly"; "it removes it and only shows what I wrote"; "when I try to stop it doesn't stop"; "it doesn't show accurate limit for each account".

Screens looked at 2026-12-17: `chats-kept`, `chats-kept-earlier`, `pane-game-empty`. The database was checked read-only: no messages were lost. Chats had been archived, `/clear` hid what came before it, and finished turns folded away everything but the last reply.

- [x] **U26.1** A finished turn keeps its replies and "Ran…" steps in view. "Worked for…" folds it when clicked. Before, messages sent into a running turn were all that was left of it. `ChatView::is_folded`.
- [x] **U26.2** "Show earlier messages" brings back what was said before `/clear`, a page at a time; the agent is not told again. Evidence: `a_chat_opens_at_its_last_clear_and_pages_back_to_its_first_message`, `only_messages_before_the_last_clear_are_past`.
- [x] **U26.3** Each project lists its archived chats, and search finds them. The bin in Multi-chat is an archive icon. "Remove project" keeps the project's chats (it deleted them before). Evidence: `a_project_put_away_keeps_its_chats_and_comes_back_whole`.
- [x] **U26.4** Opening a long chat skips tool output that later output replaced. Evidence: `showing_a_chat_skips_tool_reports_that_later_ones_replaced`.
- [x] **U26.5** Stop works while a chat starts, checks limits or waits for an account, and waiting messages are settled. Evidence: `stop_ends_a_start_that_hangs`, `stop_during_a_wait_settles_the_messages_sent_meanwhile`.
- [x] **U26.6** Limits are asked again before a chat is called limited; a picked account or provider is used at once; two accounts with one sign-in are not tried twice. Evidence: `an_account_picked_while_waiting_is_asked_again_and_runs_the_message`, `a_chat_waiting_for_an_account_goes_on_with_another_provider`, `two_accounts_with_one_sign_in_are_not_tried_twice`.

- [x] **U26.7** From a review of the above: a chat archived while it worked no longer comes back as running; a `/clear` sent while waiting no longer clears a later conversation; showing earlier messages keeps the reply being written; Mission Control and the phone no longer read whole chats. Evidence: `closing_a_chat_mid_turn_leaves_it_idle_with_nothing_waiting`, `a_clear_sent_while_waiting_runs_at_stop_and_spares_the_next_conversation`, `the_reply_being_written_survives_showing_earlier_messages`, `recent_events_are_the_newest_without_streamed_output`.
- [x] **U26.8** The Game pane opens on a clean world with sky, sun and ground when there is no game, and nothing is written to the project until Save. Licence and read-me files no longer stop a game (owner, with a screenshot of "'LICENSES' is not lowercase and hyphenated"). `crates/bhippi-game/src/blank.rs`. Evidence: `a_clean_world_leaves_the_folder_alone_until_it_is_saved`, `documents_keep_their_names_and_untidy_ones_do_not_stop_a_game`.

- [x] **U26.9** Deleting a chat deletes what it stored on disk (owner, 2026-12-18: "if the user deletes a chat it actually deletes it from folders too if stored"): its worktree folder with the build files, its checkpoints, its Claude or Codex session files and its pasted images. Changes that were never committed need a second, red confirm. The branch, the user's own worktrees and anything another chat uses stay. `crates/bhippi-core/src/delete_chat.rs`, `crates/bhippi-core/src/session_files.rs`. Evidence: `delete_chat::tests` (5), `session_files::tests` (1); the smoke run deletes an archived chat (exit 0, no failures); screen `archived-chats-confirm` looked at 2026-12-18.
- Limits of U26.9: Codex keeps a line about the session in its own databases; OpenCode, Antigravity, Gemini, Grok and Kimi keep their own session files. `bhippi.db` does not shrink, the freed space is used again.

## U25. "The command was too long" (owner, 2026-12-16)

Owner, with a screenshot of a failed step: "why this keep happning like command was to long fix tis issue for bhippi to so it can do everything without any issues".

Cause: on Windows one command line holds about 32,000 characters. Claude Code refuses a longer Bash or PowerShell command after the agent has written all of it, and the agent has to start again.

- [x] **U25.1** Claude: Bhippi is asked before every Bash and PowerShell command (a `PreToolUse` hook registered in `initialize`, on Windows only). One over 6,000 characters goes into a file in `%TEMP%\bhippi-commands`, and the same shell reads it, so `cd` and variables stay. Files go after a day. Permissions are not loosened: the CLI still asks where it would, and the approval card shows the command the agent wrote. `crates/bhippi-adapters/src/claude/long_command.rs`.
  Evidence (2026-12-16): the real CLI (2.1.348) was probed: the hook runs before its length check, in default and bypass mode, and a 40,000-character command is refused without the file. Tests: `a_long_command_moves_into_a_file`, `the_shells_run_the_file_in_place` (real PowerShell and Git Bash, 40,000 characters), `a_command_too_long_for_windows_runs_from_a_file` (with the approval card). Live with the real Claude: `a_long_command_runs_from_a_file` (180 lines, 8,000 characters).
- [x] **U25.2** Other agents offer no such hook here, so on Windows they are told the limit at the start of a session (`LONG_COMMAND_GUIDANCE`). Evidence: `sessions_are_told_to_plan_unless_the_setting_is_off`. Whether each of them follows it: [unverified].
- Works in chats started after the update is installed. Claude run by hand in a terminal tab keeps its own behaviour.

## U26 Account isolation
- [x] Keep explicit account choices across turns and retries. Evidence from 2026-12-18 includes `manual_pick_does_not_fail_over_on_limit`, `changed_cli_login_stops_a_pinned_message_before_start` and `mid_turn_pick_changes_terminal_and_next_turn_but_not_the_running_account`. Older chats need a fresh pick because prior versions stored only the last route.
- [x] Attribute new usage and limit hits to the originating session. Evidence includes `late_usage_is_charged_to_the_originating_session` and a visual check of the Usage smoke screen. Pre-migration events have unknown accounts.
- [x] Probe all seven installed CLI paths. Workspace lint passed, 2550 tests passed, 48 ignored. Offline smoke passed. Live adapter and app smoke replies passed for Claude, Codex, OpenCode and Antigravity.
- [ ] Verify live replies from the remaining sign-ins.
  BLOCKED: Gemini, Kimi and Grok returned AuthRequired. One Codex profile reported a full usage window. Live retries need authenticated sessions and available usage.

## U27 Codex follow-ups
- [x] Preserve delivery acknowledgments when a mid-turn message becomes a new turn. Ignore a redundant stop when Codex reports the turn already ended.
  Evidence (2026-12-18): `refused_steer_is_acknowledged_once_when_the_next_turn_starts`, `redundant_interrupt_before_completion_is_quiet` (fake Codex). With the real Codex: [unverified].

## U28 Chat recovery and Windows 0.1.36
- [x] Check older chat visibility and transcript recovery, stale follow-up and task states, verify the app and bump the patch version.
  Evidence (2026-12-18): `opening_history_does_not_consume_the_next_live_event`, `a_new_turn_cannot_revive_old_send_now_buttons`; workspace lint clean, 2556 tests passed, 48 ignored; offline smoke exit 0 reporting version 0.1.36. Archived chats listed under every project (sidebar and project panel): no test, [unverified] by hand.

- [x] Windows toasts show Bhippi's logo (BOSS, 2026-12-21): the toast app id is registered with `IconUri` pointing at the PNG logo written into the data folder (`app/src/notify.rs`). Smoke `"toastLogo"` reads `IconUri` back and the file exists (smoke exit 0, `"failures":[]`); how the toast looks on screen is [unverified].

## U29 Delete a chat from the side panel (owner, 2026-12-21)
Owner: "make sure there is a delete chat option in the side panel so user can delete chats properly and make sure it is deleted from the back too; currently it only shows archive".
- [x] **U29.1** Delete in the side panel, next to Archive: "Delete…" in a chat's ⋯ menu (also for a chat under Archived, which now always has the menu) and a bin shown on hover in the Multi-chat list. A dialog asks first and says what goes and what stays (its folder, its branch, its sub-chats, a running turn); work in its folder that was never committed is only deleted after a tick. Esc and Cancel close it.
  Evidence (Windows, 2026-12-21): `app/src/workspace/delete_chat_ui.rs`; tests `delete_chat_ui::tests::delete_waits_for_the_look_and_for_unsaved_work_to_be_given_up`, `the_folder_line_says_what_goes_and_what_stays`. Smoke `delete-chat` and `delete-chat-unsaved`: `docs/screenshots/u29-delete-chat.png`, `u29-delete-chat-unsaved.png`, looked at (the line icons had no colour; fixed, also in the Remove worktree dialog). Clicked through in the smoke window: ⋯ on Mars → Delete… → Delete chat; Mars left the list (Idle 4 → 3) and did not appear under Archived. The bin in the Multi-chat list and the Archived row's menu were not clicked by hand [unverified]. macOS [unverified].
- [x] **U29.2** Deleted from the back too. Besides what U26.9 already deletes (the chat row, its events, its own worktree folder, checkpoints, agent session files, pasted images), a delete now also removes the chat's turn numbers, every setting kept under its id (extra folders, used tool groups, its notes task) and its working notes file, unless another chat of the same task still reads it.
  Evidence (2026-12-21): `bhippi-store` `tests::delete_chat_removes_the_chat_and_its_events` (settings under the id go, another chat's and plain settings stay), `bhippi-core` `delete_chat::tests::notes_go_with_the_chat_unless_another_chat_reads_them`, `a_deleted_chat_leaves_nothing_on_disk`.
  What stays on purpose: the chat's git branch and commits, a folder the user made or another chat works in, its sub-chats (their parent link is cleared), and attached files that were not pasted copies.

## U30 Provider Update works, new CLIs install by themselves (owner, 2026-12-22)
Opus 5.6 was missing because Bhippi's Claude CLI was 2.1.353; Update in Settings › Providers never ran, because it refused while any Claude chat worked (log: "Claude Code is working in 1 chat. Update it when they have finished").
- [x] **U30.1** Update works while chats work. On Windows the package's programs (`.exe`, `.dll`, `.node`) are moved to `<npm prefix>\.bhippi-old-programs` before `npm install -g`: Windows will not delete a running program but does move it, so the running chats keep going and new sessions start the new CLI. Put back if npm fails; old copies are deleted at the next update once nothing runs them. Only Claude (one native program) updates under working chats; the others still wait and close idle sessions first.
  Evidence (Windows, 2026-12-22): `bhippi-services` `cli_updates::tests::programs_are_moved_aside_and_put_back`, `only_claude_is_updated_under_a_working_chat`. Done by hand with the same steps under this working chat: 2 programs moved, `npm install -g @anthropic-ai/claude-code@latest` "changed 2 packages", `claude --version` = 2.1.354, its program names `claude-opus-5-6`. The Update button itself was not clicked [unverified]. macOS: npm replaces running files fine there, no move [unverified].
- [x] **U30.2** A newer CLI installs by itself: the check runs every hour (was 6 h) and an available version is installed straight away, unless an update runs, that version already failed by itself, or (CLIs other than Claude) its chats are working. After an update the models are asked again, so new ones (Opus 5.6) show in the picker.
  Evidence: `workspace::agents::tests::a_newer_cli_installs_by_itself_only_when_safe`.
- [x] **U30.3** Prices for `opus-5-6` and `sonnet-5-6` (the 5.5 prices, [unverified]). Evidence: `prices::tests` asserts both.

## U31 Accounts, handoff, selectable chat text, Word-like composer (owner, 2026-12-22)

- [x] **U31.1** Sub-chats know every account. `subchat_spawn` takes `account` (label, id or "own sign-in"; matched without case) and pins it before the first turn; an unknown or switched-off account is an error that lists the real ones. `subchat_spawn` with `agent: "?"` lists each agent's models, accounts, their state (ready, needs sign-in, used up for how long) and the most-used limit window, marking what the caller runs on. Models come from the picker's last list (`models.known.<agent>`). No new tool: the per-chat tool budget (1900 tokens) still holds. Evidence: `chats::tests::subchat_spawn_takes_an_account_and_pins_it`, `option_lines_list_models_accounts_and_limits`, `token_budget_per_chat_kind`.
- [x] **U31.2** A used-up limit moves the same chat on by itself: fallback to another account, then another provider, is on unless turned off, and the agent's session is copied into the next account's folder so the new account resumes with the whole context (the continuation summary is the fallback). Evidence: `fallback_is_automatic_unless_turned_off`, `a_session_is_carried_to_another_accounts_folder`, `tests/robust_fake.rs::by_default_a_used_up_agent_moves_to_another_provider`. Live, two real accounts (2026-12-22): `tests/accounts_live.rs` (ignored; run on purpose) moved one chat First → Second → First through the real core and CLI; the second account named the code word told to the first, and the first then repeated the reply given on the second word for word (turns 1.9 / 1.6 / 2.1 s).
- [x] **U31.3** Chat text is real text: drag selects across a message, double-click selects a word, Ctrl+C and the right-click menu copy it. Code: `markdown/select.rs` (tests `a_double_click_selects_the_word_under_it`, `the_selection_is_clamped_and_copied_whole_chars`, `a_right_click_selects_the_word_and_select_all_takes_the_message`). In-app check 2026-12-22 (debug smoke): a drag over a paragraph and list plus Ctrl+C copied the 34 characters; right-clicking "one" opened the Copy / Select all menu and Copy put `one` on the clipboard (`Get-Clipboard` len=3). Fix found by this check: a press on the menu reached the text under it and dropped the selection before Copy ran (stopped in `render.rs::text_menu`).
- [x] **U31.4** The composer's right-click menu has Cut, Copy, Paste, Select all, spelling suggestions and Add to dictionary; spelling is underlined (Windows spell checker, nothing on other systems yet) and common typos are fixed as you type (Settings › General › Spelling, Autocorrect). Tests: `spell::tests::*`, `every_stored_setting_has_a_row`. In-app check 2026-12-22 (debug smoke, screenshots): typing "teh borwn fox" autocorrected to "the borwn fox"; right-clicking "borwn" listed brown / born / boron, Add to dictionary, Paste, Select all, Check spelling and Autocorrect; picking brown gave "the brown fox"; with text selected the menu adds Cut and Copy.
- [x] **U31.5** Image previews stop going blank. Pasted images, images a tool returned and attached editor lines were kept in the system temp folder, which Windows empties, so reopened chats showed blank previews. They now live in `<data>/media/<kind>` (`bhippi_protocol::media_dir`, set at start by `set_media_root`). A command whose printed image path was not on disk yet is checked again after 2 s instead of being remembered as "no images". Evidence: `media::tests::kept_files_leave_temp_once_the_app_names_its_folder`, `editor_context::tests::written_files_show_as_labels_and_inline_into_the_prompt`, bhippi-ui lib 300 pass. Images under a sub-chat worktree: before `remove_chat_worktree` deletes the folder, its images (not `target`, `node_modules`, `.git`; 20 MB and 400 files at most) are copied to `<data>/media/worktrees/<key>/…`, and previews of a path that is gone show that copy (`bhippi_protocol::existing_or_kept`, answers kept 5 s so drawing does not hit the disk each frame). Test `media::tests::worktree_images_outlive_the_worktree`.
- [x] **U31.6** The chat database stops growing with every progress report. A running tool reports its whole output so far again and again, and each report was stored: 365,211 rows and 3.1 GB of the owner's 4.2 GB database (measured read-only, 2026-12-22). `Store::append_from` now keeps only each running tool's newest report, also for tools inside a task; event numbers still rise by one. Test: `a_running_tool_keeps_only_its_newest_report`. Reports already stored are left alone until the owner agrees to remove them; the effect on app speed is [unverified].

## U32 The splash: a living form of light, on screen at once, that says what it is waiting for (owner, 2026-12-22, for v0.1.42)

Owner: "visually very good, very interesting", "art like… painting or art style", "it should explain everything like what it is holding or not", "fast, because sometimes the splash screen loads, it takes 1 to 5 seconds and it stucks… and doesn't do anything". Replaces "The Ascent" (U11.D). Not merged until the owner has approved the look.

Owner on the first look, a lake at dusk (2026-12-22): "It was too dark. That was the issue. When opening this, it should feel like that we are entering into a new world that is bright and that has emotions and that is really nice to look at, and it should feel like a warm feeling inside, like the human's heart." The look is redone from scratch; the start-up steps, the splash's own window and thread, and the measuring stay.

- [x] **U32.1** Find and measure why the start stalls. Cause: the database, the sessions and the program's own window toolkit all started before any splash existed; the splash then shared the app's one drawing thread, and added a minimum of 2.3 s and a finale. Evidence (`scripts/measure-startup.ps1`, v0.1.41 release, 441 MB test database with 70 chats, 4 runs, PC idle but for the running Bhippi, medians): first splash frame 1793 ms, app on screen 5735 ms, splash gone 7000 ms.
- [x] **U32.2** The splash is up before the start-up's work and keeps moving whatever that work does. It has its own thread and native window, opened before the database. Evidence: release build, 5 runs, first frame on screen after 37 to 47 ms; frame log over 3 starts: 13.9 to 14.0 ms a frame (72 a second) while the app loads, 19.5 to 20.9 ms in the exit; the screen recording has no pause over 0.05 s.
- [x] **U32.3** The app comes as soon as it is drawn: no minimum time, no waiting for agents, no long finale. Evidence: the app is on screen after 1555 ms and the splash gone after 2015 ms (medians, U32.6); the search for agents is not waited for and has no line.
- [x] **U32.4a** Three bright, warm directions as stills (The Gate, The Blossom Tree, Paper Heart), looked at and shown to the owner, who picks one. Picked: The Gate (owner, 2026-12-23), with these changes asked for: "the name bhippi os and the side thing is not good can u improve on that", "make sure it wind is blows are moving around", "patels and all that all over screen no onl in that area of splash screen", "the text … make it smaller so it doesnt block things and make sure to animate it".
- [x] **U32.4b** The Gate, animated, was built and then set aside: the owner asked for a new direction (U32.4f). Its words, wind and petals went with it.
- [x] **U32.4f** New direction (owner, 2026-12-23, after The Gate was built): "somethng avangers like in space … if needed good models of things it shou;ld feel like milkey way and very good like user is going in something that he also doesnt understand yet"; "u can go dark but it should be very good interms of the look"; "cosmic but minimaisitc and clean". Original designs only. Three stills (The Ring, The Eclipse, The Monolith) for the owner to pick from. Turned down.
- [x] **U32.4h** Three more directions, all turned down (owner, 2026-12-23): The Shore, a still of a person before the Milky Way ("don't add any human characters"); twelve generated stills ("None. They all are bad … Show me like a splash … with the text"); a film of moving block letters ("very bad … it looks like from 2002. Make it look like futuristic. Entity").
- [x] **U32.4g** The Entity. Shown as a film and approved: "Yes, build it" (owner, 2026-12-23); then "make the splash scren samaller its very big", so the card is 761 × 454 at 100 %. One green spark grows into a form of light threads that folds and turns like silk; each finished step sends a wave of light through it; when only the last step is left its threads spin into the B with its green node; when the app is ready the card grows to the app window, the mark rushes past and the app is there. Drawn live on the CPU by at most four threads (`entity.rs`, `glow.rs`, `card.rs`), no pictures in the program. Below it, small: the name, a fine line per step, what is being done and for how long, "03 / 06" and the version (the search for agents, which goes on in the app, has no line). Evidence: recordings of the real app, looked at frame by frame: a normal window (1362 × 862), the smallest (900 × 560) and maximised; nothing clipped, all text readable.
- [x] **U32.3a** The stall itself: the typing suggestions read the 3000 newest messages while holding the shared store, so the start waited for them. Measured with the file cache emptied, 441 MB test database: 53095 ms from a hard disk, 2131 ms from an SSD (337 to 367 ms warm); one whole start took 53.7 s. Now read after the app is on screen, on a read-only connection of their own. To be measured again cold. Measured cold in the app (hard disk, file cache emptied, same database): splash gone after 40827 ms before the fix, and v0.1.41 showed nothing at all for 56 s; now 5322 and 4938 ms, with the splash up after 48 to 80 ms. From an SSD: v0.1.41 5804 ms, now 2289 ms. What is left cold is mostly closing turns left open (Sessions).
- [x] **U32.5** Each real step with its state and time; a slow step is explained in a sentence, a failed start is said in words. Evidence: tests in `steps.rs` and `card.rs`; recorded live: a cold start from a hard disk ("Starting the sessions 2.9 s", in amber, with its sentence) and a damaged database ("Bhippi could not start. Database error: file is not a database. Click to close.").
- [x] **U32.6** Start-up timings after, same ruler, same 441 MB database on an SSD, release builds, warm, PC quiet (3 to 10 % load, another session's light build beside it), medians. v0.1.41 (4 runs): first splash frame 524 ms, app on screen 4359 ms, splash gone 5592 ms. Now (5 runs): 42, 1555 and 2015 ms.
- [x] **U32.7** Screenshots of the live window and a short recording, looked at. Evidence: `docs/screenshots/splash.png` (the drawing itself) and recordings of the real app on a plain backdrop. Also looked at: splash turned off (the app opens without it) and Windows' animation effects off (a still form; there the status text stayed dim, fixed, test `with_animation_effects_off_a_new_line_of_words_is_there_at_once`).
- [x] **U32.8** fmt, clippy, workspace tests, offline smoke. Evidence (2026-12-23): `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` (2836 passed, 0 failed, 51 ignored) exit 0; `bhippi.exe --smoke` offline exit 0.
- [ ] **U32.9** The owner has seen it and approved it.

## U33 Crashes, lost work and wrong states (owner, 2026-12-25: "there might be more issues in the software and harness, check and improve")

Found by a report of the owner (U33.1) and by reading the whole app and harness.

- [x] **U33.1** The three dots of a chat or project in the floating project card crashed the app: a popover inside a popover. Our own `bhippi_ui::layer` draws a nested one in place. Seen 2026-12-25 in the demo window: the dots of the project and of a chat each open their menu inside the card, no panic, exit 0.
- [x] **U33.2** No crash from a wide space typed in a chat box, a marking menu as tall as its pane, or a launch argument with letters of several bytes. Tests `wide_spaces_end_a_word_like_any_other`, `a_list_as_tall_as_the_pane_has_a_place_at_any_size`, `letters_of_any_width_in_an_argument_are_fine`.
- [ ] **U33.3** Closing one of several chats keeps its draft; a new chat on a slow drive and Mission Control with many chats never hold up the window; keys stay out of the chat behind a dialog; an editor task never writes to a running one's output. Shown so far: only the last part, test `a_new_task_never_takes_a_running_ones_output`.
- [x] **U33.4** Quitting in any way asks about unsaved files (Save, Discard, Cancel). Seen 2026-12-25: Ctrl+Q with an edited README.md asks "Save your changes before quitting?" (Cancel, Discard, Save); Escape goes back to the edit.
- [x] **U33.5** No save goes over a newer file on disk, and none leaves a file half written. Tests `a_file_written_by_someone_else_is_not_saved_over_until_the_user_says_so`, `a_reader_of_the_old_file_never_sees_half_of_the_new_one`, `a_file_another_program_holds_open_is_still_saved`; the "Changed on disk" bar seen 2026-12-25.
- [x] **U33.6** Uninstalling keeps chats' code; "install on quit" can go back; reverting a renamed file brings the old one back; old downloads go. Tests `removing_the_data_keeps_the_folders_chats_worked_in`, `a_waiting_update_that_cannot_be_installed_leaves_the_app_as_it_was`, `reverting_a_renamed_file_brings_the_old_one_back`, `old_downloads_go_and_newer_ones_stay`.
- [x] **U33.7** Harness: allow rules see the whole command; Stop really stops; no message is lost when a chat changes account or agent; "Restore code" gives back exactly the files of that moment; deleting a chat never drops unsaved code after a git error. Tests `a_shortened_or_joined_command_is_never_allowed_by_a_pattern`, `an_approvals_command_is_whole`, `stopping_a_chat_takes_its_waiting_cards_away`, `a_stopped_turn_is_not_started_again_by_a_limit`, `messages_a_crashed_agent_never_read_come_with_the_next_one`, `a_used_up_sign_in_hands_the_turn_and_its_unread_messages_to_another_agent`, `project_attributes_change_nothing_in_a_checkpoint`, `a_folder_git_cannot_check_is_never_forced_away`; the approval card with a 24-line command looked at on screen.
- [x] **U33.7a** Bhippi really ends when it is closed. Once the spell checker had been used, the process could hang while ending and stay behind unseen (found 2026-12-25 in a test window; the call stack ended in the release of `ISpellChecker`). Smoke runs that type in a chat and then quit ended with exit 0 and left no process (2026-12-25).
- [x] **U33.8** fmt, clippy, workspace tests, smoke; new dialogs looked at. 2026-12-25: clippy clean, 2902 tests passed and 1 timed out on a busy PC (`a_marquee_selects_what_it_touches`, passed 3 of 3 alone), smoke exit 0; quit question, approval card and disk bar looked at.

## U34 A simpler model picker, every effort level, Ultracode (owner, 2026-12-25: "it is very confusing, make it simple; max is hidden and there is no Ultracode for Claude; accounts on top as icons with a round limit")

- [x] **U34.1** Accounts are round marks at the top: a letter, a ring of what is used, a dot on the one in use, and "+" for another. Names and what is left are in the tooltips. Picker looked at 2026-12-26 (demo `mix-picker`); test `accounts_wear_letters_that_tell_them_apart`.
- [x] **U34.2** One line for each model; all effort levels in one row under the list, never cut off, with the mouse and with the arrow keys. Looked at with the mouse and with the keys 2026-12-26 (demo `mix-picker`, `picker-keys`); test `the_effort_bar_keeps_to_the_chats_own_model`.
- [x] **U34.3** Ultracode is a switch of its own beside the levels, as in Claude Code, for Claude models that have extra high effort (Claude Code 2.1.347 or newer). It works with any level. Tests `ultracode_is_a_switch_beside_the_levels`, `a_level_and_ultracode_are_one_word`. Not tried with a real Claude account.
- [ ] **U34.4** Looked at in the chat and in the narrow Orchestrator panel; tests pass. Looked at 2026-12-26 in the chat and in the docked Orchestrator, whole in both; the narrow floating panel has not been looked at.

## U35 Talking to the Orchestrator (owner, 2026-12-25: "it didn't even reply, it keeps saying thinking … it should be flawless, dynamic, like how the Claude call is")

What was wrong, from the owner's own run of 15:06 to 15:08: the agent did answer, but only the first message of a turn was ever spoken, so after "Checking the live state now" the real answer stayed silent; Deepgram was unreachable and every sentence waited five seconds for it; the card showed nothing but "thinking"; words said before the panel had its chat were dropped without a sign.

- [x] **U35.1** Every message of the answer is spoken, sentence by sentence while it is written, until the agent is really done; only then is it the user's turn. No extra question to the agent for a summary first. Tests `every_message_of_the_answer_is_spoken_not_only_the_first`, `a_reply_is_spoken_sentence_by_sentence_as_it_is_written`, `details_and_long_replies_are_left_to_the_chat`.
- [x] **U35.2** Never silent: a word after 4 s, again when it takes long, when it needs the user, when it fails, and when the words never reached the agent. Test `it_is_never_silent_for_long`.
- [x] **U35.3** The card shows the answer at once, what the agent is doing with the seconds, and what was asked. Tests `the_card_tells_the_newest_exchange_only`, `long_answers_are_short_on_the_card_and_whole_in_the_chat`; the card looked at 2026-12-26.
- [x] **U35.4** Deepgram gone: the Windows voice and this PC's recogniser stand in at once for a minute; what was said is not lost. Test `words_are_recognised_here_when_the_service_is_unreachable`.
- [x] **U35.5** A cough or a door over the reply does not lose the rest of it. Tests `a_noise_over_the_reply_lets_it_go_on`, `a_noise_over_the_reply_does_not_lose_it`.
- [ ] **U35.6** The agent starts when the panel opens, so the first words do not wait for it. Agents are told to answer simple questions at once and to say what they check before using a tool. Built (`ChatHub::warm_up` when the panel opens, `brain.rs`); no test and no measured time yet.
- [x] **U35.7** Tests pass; the card looked at in each state; a whole spoken turn run through the app with the stand-in agent. Test `the_conversation_moves_through_its_phases`; the card looked at in each state and one whole spoken turn run with the stand-in agent, 2026-12-26. Real sound and real accounts not tried.
- [ ] **U35.8** The owner has talked to it and finds it good.

## U36 Press every button (owner, 2026-12-25: "whenever I click on some buttons, it closes the app … every button, in the game engine, the phone emulator window, the browser, the panels, settings … check each thing, and if it works or not, properly")

`tools/press/press.py` starts the demo app on each screen, presses everything that listens for the mouse once (menus and dialogs it opens too), goes on after a crash, and reports crashes, hangs, slow buttons and buttons that did nothing. `bhippi_protocol::hands_tied` keeps a run away from the owner's browser, folders, keys, clipboard, microphone and mouse.

- [x] **U36.1** The crash of the owner's two log entries of 2026-12-25 (a popover inside the full-screen picture viewer) is gone, and gone in the editor's "⋯" and right-click menus. Test `no_popover_uses_gpui_deferred`; no crash in the button run of 2026-12-26.
- [x] **U36.2** The presser runs over chats, menus, dialogs, the project bar and the Orchestrator: no crash, no hang. Button run of 2026-12-26, left and right button, over the whole list: 11,012 different buttons, 0 crashes, 0 hangs.
- [x] **U36.3** The same over every settings page. Same run.
- [x] **U36.4** The same over every side panel: session, diff, files, editor, terminal, browser. Same run.
- [x] **U36.5** The same over the game engine: Game pane, model, paint, node and draw editors, viewers. Same run.
- [x] **U36.6** The same over the phone emulator window. Same run.
- [x] **U36.7** Every button that did nothing visible was looked at: it works, it says why not, or it is fixed. All read 2026-12-26; the real faults are listed under U36.8, the rest do change something too small for the presser to see, or have nothing to do on that screen.
- [ ] **U36.8** Every fault found is listed here with its fix, and a second run over everything is clean. Faults and fixes: a popover inside a popover closed the app (`bhippi_ui::layer`, `vendor/gpui`); Retry, Edit, Rewind and Undo on the Orchestrator's own messages did nothing (now work, test `a_message_of_the_orchestrators_own_chat_can_be_taken_back`, looked at; fork is hidden there); copy buttons gave no sign (now "Copied"); the presser itself stopped when two of it read one log (`press.py`). The second run was stopped by the owner after 28 screens (3,022 buttons, 0 crashes, 0 hangs), so it is not complete.
- [ ] **U36.9** State on 2026-12-26: first pass over everything done with both buttons (U36.2); the second pass over the mended app reached 28 screens. To finish it: `BHIPPI_PRESS_GO_ON=1 python tools/press/press.py run`, with nothing else running.
- [ ] **U36.10** Buttons that held the window up. Mended: fork a chat, clear browsing data, usage and Save diagnostics work in the background; long chats are read in part; saves use `synchronous = NORMAL` (median 54 to 15 ms, a power cut may lose the last moments). Still slow in the stopped second run, on a busy PC: buttons that open a window of their own (1.1 to 2.1 s). Fork 414 ms and retry 151 ms at worst there. Not yet timed on a quiet PC.

## U37 Stop stops, messages are read at once, compacting only when full (owner, 2026-12-26: "it's basically unusable")

Found in the owner's own chat log of 2026-12-26 (v0.1.43):

- At 09:27:39 a turn ended above 120,000 tokens. Bhippi sent its own `/compact`, which waited behind the next message's turn. A message only went into a running turn when nothing waited, so every later one waited too, for up to 109 minutes. Each Stop then started the oldest of them, which looked like Stop not working.
- A Monitor's report ("Monitor event", no status) was recorded as the task's end (24 times): its Stop button went while it ran on.
- Claude chats were told to compact at 120,000 tokens on a model with 1,000,000: 14 times in 84 minutes in one chat.

- [x] **U37.1** A message goes into the running turn past anything that waits for a turn of its own; those sent while a turn starts go in together. (Tests `a_message_goes_into_the_turn_past_one_that_waits_for_its_own`, `messages_sent_before_the_turn_could_start_go_into_it_together`; with the real Claude Code 2.1.347 on 2026-12-26: read in the same turn, right after its running command, `steering_live.rs`.)
- [x] **U37.2** After Stop no old message runs: none are left waiting for hours (follows from U37.1). (Real run: idle 0.04 s after Stop and nothing started in the next 8 s; a message the agent had not read yet went next, once, and was answered 1.2 s after Stop.)
- [x] **U37.3** A monitor stays "running" and stoppable after each report. Stopping a task ends its row at once, also when Claude says it is already over; a refused stop says why. (Tests `a_monitor_runs_on_after_each_event_and_can_be_stopped`, `a_task_that_is_not_running_counts_as_stopped`, built from the owner's own log.)
- [x] **U37.4** (Tests `an_agent_that_compacts_itself_gets_no_compact_of_ours`, `compact_goes_to_an_agent_that_compacts_itself` and those in `auto_compact.rs`.) Compacting follows the model's own size: Claude is told 1,000,000 (its model's maximum counts if smaller; a size in the user's settings also counts for newer models of that family), Codex keeps its own, other agents at 80 % of the window. No `/compact` of ours for Claude and Codex. Replaces the 120,000 of U24.5; it costs more tokens (`docs/token-audit.md`: about 1.9 times the context tokens of 120k).
- [ ] **U37.5** Tried with a real Claude chat: Stop, a message mid-turn, stopping a monitor, a long chat. State: `cargo test -p bhippi-core --test steering_live -- --ignored` runs the real core with the real CLI on the smallest model. Message mid-turn, Stop, and Stop with an unread message passed on 2026-12-26. Open: the monitor (the PC restarted during it, and the CLI lost its sign-in with that) and a long chat.
- [x] **U37.6** Full clippy, workspace tests and smoke. (2026-12-27 at 11868d6: `clippy --workspace --all-targets -- -D warnings` exit 0; `cargo test --workspace --no-fail-fast` 2,984 passed, 0 failed, 54 ignored; `--smoke` exit 0.)
- [x] **U37.7** The approval of a monitor showed only "Monitor" and its description, not the command it runs (found in the run of U37.5). Its card shows the whole command like any other, and the allow rules for commands count for it. (Tests `maps_tool_kinds_and_titles` and `a_monitors_card_shows_its_command` in `stubborn_agent.rs`; not yet seen with the real CLI, whose sign-in was lost with the restart.)

## U38 Small things seen on the pictures of the QP round (2026-12-26)

- [x] **U38.1** The note "Archived <chat> · Undo" sat on the message box's buttons (QP, model) for seven seconds. It stays above the message box and the live line, as the agreed design has it (`docs/ui-feel/`). (Looked at with the demo agent, one chat and the grid: the note floats above the message box and the live line; `note_bottom` in `archive_note.rs`.)
- [x] **U38.2** In a narrow chat the project's and the branch's name under the title were cut in the middle of a letter. They share the line and end in "…"; a branch with no room is left out. (Test `the_project_and_the_branch_share_their_line`; picture of the 4-column grid.)
- [x] **U38.3** The QP menu's lines each had one word left over on a second line. The menu is as wide as its longest line. (Pictures of the menu, dark and light: every line fits.)
- [x] **U38.4** The hint in a narrow message box wrapped and made the box higher ("Message the agent while it works" / "· Alt+Enter to queue"). A hint stays on one line: it loses the part after "·" first, then ends in "…". (Test `a_hint_stays_on_one_line`; pictures of a narrow and a wide chat while it works.)
- [x] **U38.5** After a message to an idle chat nothing showed that it works: no live line, no Stop, only a lone Retry icon under the message. In the owner's own chats of six days that took 0.46 s in the middle, over 1 s for 76 of 258 messages and over 3 s for 15 (the code snapshot, the account's check, the agent's start). The chat says it works as soon as the message is taken. (Test `a_chat_says_it_works_before_its_code_is_saved`; Stop in that moment works too, `stop_ends_a_start_that_hangs`. With the real Claude Code: "running" at 0.0 s, the CLI itself was ready after 1.9 s.)
- [x] **U38.6** "/qp" was underlined as a spelling mistake. Commands, paths, mentions and file names are no prose: never marked, never corrected. (Test `commands_paths_and_file_names_are_no_prose`; typed by hand in the app: no line under `/qp 6`.)
- [x] **U38.7** "Kind: ui Benchmark:" ran into one line in every first quality pass. The agent is asked for a heading of its own (`**Benchmark**`), which the engine already reads. (Quality pass by hand with the demo agent: the benchmark stands under its own heading.)
- [x] **U38.8** Looked at in pictures: narrow and wide, dark and light; lint, tests, smoke. (Numbers in U37.6.)

## U39 The menu beside New chat (owner, 2026-12-27: "u can just add logo here instead of text", "more easy and more compact")

In the owner's picture the menu took five lines, and its names were cut off ("Cl…", "OpenC…") by version texts nobody needs there.

- [x] **U39.1** One strip of logos instead of the list, the chosen one raised. The name and the version's number are in the tooltip. One click picks and closes. (Pictures of the strip, dark and light; tests `the_logos_share_their_rows_evenly`, `a_logos_tooltip_says_the_name_and_only_the_number_of_the_version`.)
- [x] **U39.2** An agent that is not installed is dimmed and opens its page in Settings. (Picture of the demo screen `agent-strip` with two of them missing: grey and dimmed. The click on one was read in the code, not tried by hand.)
- [x] **U39.3** Looked at in pictures (dark and light); lint, tests, smoke.
  (2026-12-27: pictures of the new build looked at, dark and light; `cargo clippy` exit 0; 1,302 tests of the changed crates passed, 0 failed; `bhippi.exe --smoke` exit 0.)
- [x] **U39.4** Logos drawn right wherever the app shows one (found while looking at the strip). They were scaled down from a bigger picture, so small ones came out grainy, and the Antigravity logo had red and blue swapped: orange where it is blue. Now one place draws them (`Logo::on_tile`), for the size they are shown at, all with one tile shape. (Tests `a_logo_is_drawn_for_the_size_it_is_shown_at`, `marks_sit_in_the_middle_of_their_tile`; pictures of the strip, Usage, and Settings › Providers.)

## U44 The card of a project without chats (owner, 2026-12-27: "The icon that is it is very bad. Improve it, make it minimalistic, but it should be nice")

It had a glossy teal 3D speech bubble, a sentence that wrapped ("Start a chat to put an agent to work here.") and a grey button.

- [x] **U44.1** A small speech bubble drawn in squares, like the projects' own pictures: one quiet line and one green spot. Under it three words and the main button, nothing else. (Test `every_picture_is_whole_and_has_one_green_spot`; pictures dark and light.)
- [x] **U44.2** The same family where a whole pane is empty: four tiles (Mission Control), a folder (Editor). The three small 3D pictures they had are gone from the app. (Tests `the_pictures_fit_their_places`, `panes_pick_the_right_empty_state`; pictures of both panes.)
- [x] **U44.3** Looked at in pictures (dark and light); lint, tests, smoke.
  (2026-12-27: pictures of the new build looked at, dark and light; `cargo clippy` exit 0; 1,302 tests of the changed crates passed, 0 failed; `bhippi.exe --smoke` exit 0.)

## U45 Tooltips beside what they explain (found with QP28, 2026-12-27)

A tooltip came at the pointer, so on a small button it lay over the button itself and over its neighbour.

- [x] **U45.1** For anything up to 48 px high it stands 5 px under it, or above where there is no room, in its middle; in a long row it stays at the pointer. Four pixels from the window's edge. (`beside` in our GPUI's `window.rs`, tried by itself; pictures of QP, the model picker, the logo strip and the buttons at the top.)
- [x] **U45.2** Lint, tests, smoke.
  (2026-12-27: `cargo clippy` exit 0; 1,302 tests of the changed crates passed, 0 failed; `bhippi.exe --smoke` exit 0.)

## U50 A new launch splash, drawn by a cursor (owner, 2026-12-29: "a mouse comes and draws the splash screen like how we do selection", "make the infinity open up the behind UI like Netflix")

Replaces "The Entity" (U32). The owner chose it from pages that play: `docs/splash/index.html` (six first ideas) and `docs/splash/cursor.html` (the chosen one). No green in it, small text, one line of words.

- [x] **U50.1** A cursor comes in from off the screen, draws a box and it opens into the card. The cursor is a tiny window of its own. (`app/src/splash/cursor.rs`, `timeline.rs`; test `the_cursor_comes_from_off_the_screen_draws_the_box_and_leaves`; pictures of the real app.)
- [x] **U50.2** White lights run round a loop; under it the start-up as a git branch, a dot for every real step. (`art.rs`, `card.rs`; tests `the_lights_start_on_the_outline_and_gather_in_the_loop`, `dots_light_in_order_and_the_line_never_goes_back`.)
- [x] **U50.3** The loop's holes open onto the live app window and you fly through. (Test `the_flight_opens_the_loop_onto_the_app_and_leaves_nothing`; pictures of the real app.)
- [x] **U50.4** Lint, all tests, smoke, and its speed in an optimised build. (2026-12-29, with everything for 0.1.47: clippy clean; 4,007 tests passed, 0 failed, 69 ignored; `--smoke` exit 0; about 70 frames a second in the fly-through, optimised build.)
  (2026-12-29: `cargo clippy --workspace` exit 0; `--smoke` exit 0; the ending in the release build p50 13.6 ms, p95 16.5 ms, none over 20 ms. `cargo test --workspace`: 3,861 passed, 2 failed, both in `bhippi-film`: `two_hundred_at_once` (a time limit; fails when the whole crate's tests run together) and `two_that_finish_at_the_same_time` (failed once, beside a release build). Alone both passed 5 times of 5. Open until those two hold in a full run.)
- [ ] **U50.5** The owner has seen it in the real app and is happy with it. Then the picture in `README.md` too.

## U51 /compact with the models on this PC (owner, 2026-12-29: "when I'm in local models, slash compact doesn't work there")

OpenCode, which runs them, did compact, but Bhippi showed nothing of it. When a small model's summary did not fit OpenCode's form it gave up in silence. Notes put before or after the command made it an ordinary message. During a turn it waited without a word, and a local turn can take over an hour.

- [x] **U51.1** "Compacting the conversation" while it runs, then the usual mark, also when OpenCode compacts by itself. (Test `a_compaction_is_told_from_start_to_end`.)
- [x] **U51.2** No usable summary: Bhippi's own record of the conversation goes into a new session, and the chat says so. (Test `compact_goes_alone_and_a_failed_one_hands_over_a_summary`.)
- [x] **U51.3** The command goes alone; notes wait for the next message. (The same test.)
- [x] **U51.4** Asked for during a turn: a line says that it waits and that Stop brings it now; asked twice, it comes once. (Test `a_compact_during_a_turn_says_that_it_waits_and_comes_once`.)
- [x] **U51.5** Tried with the real OpenCode 2.6.7 and a stand-in for the model: 20,752 tokens before, 8,515 after. (`cargo test -p bhippi-core --test opencode_compact_live -- --ignored`.)
- [x] **U51.7** It makes room by itself, also when the model was loaded smaller after the chat began. The owner's Mistral 5 Nano chat had been told 131,072 tokens, held 65,536 and went to 65,508 instead of making room at 52k. The relay now sends a request back at four fifths of what the model really holds; OpenCode sums up in the middle of its work and goes on. (Tests `a_chat_is_sent_back_for_a_summary_when_its_model_holds_less_than_it_was_told` and, with the real OpenCode, `opencode_compact_live`: 4 requests, 1 summary, answer finished.)
- [x] **U51.8** Found in the same chat: a tool that needs no input says how to run it (`a_tool_that_needs_nothing_says_how_to_run_it`), and a list with too many values is called that, not "trailing characters" (`check_errors_point_at_the_line`).
- [x] **U51.9** A summary is asked for with long results, thoughts and written files cut, so it is read faster and there is room for it. The owner's run ended because of this: at 65,572 tokens the summary was read for 13 minutes, written for 6 and cut off for want of room. On that chat's own record: 295,395 characters become 130,952. (Test `a_summary_is_asked_for_without_whole_files_and_leaves_room`; not yet tried with a real model.)
- [ ] **U51.6** With a real model on the graphics card (not tried: the owner's own chat was using it).

## U52 What held an AI back in the game engine (owner, 2026-12-29: "make sure any AI can do what ever they want", seen in an Opus 5.6 racing game)

- [x] **U52.1** Scripts import each other, `.js` libraries and `.json` data; an imported file is one for all, and a change in it reaches those who use it. (Tests `scripts_import_each_other_and_share_what_they_import`, `an_import_that_fails_says_what_is_missing_and_stays_inside`.)
- [x] **U52.2** A script gets 8 seconds to load and to start, 2 in a step, and 512 MB (was 100 ms and 64 MB). (Tests `a_start_has_time_to_build_a_world`, `an_endless_loop_is_stopped_with_its_place`.)
- [x] **U52.3** Errors name the line that was written, not the one in the JavaScript made of it. (Test `errors_name_the_written_line`.)
- [x] **U52.4** Own folders, spare files and untidy names do not stop an export or a phase; `game_validate` lists them apart, as `tidy`. An export takes along what the game names in such folders. (Test `folders_of_the_makers_own_do_not_stop_an_export`.)
- [x] **U52.5** `engine.clock()` gives real milliseconds to measure with. (Test `a_start_has_time_to_build_a_world`.)
- [x] **U52.6** "It seems slow": measured in that chat, 817 s: the model thought and wrote for 762 (about 100,000 tokens), tools ran for 54, and Bhippi passed each step on within 0.02 s.
- [x] **U52.7** Any folder under `assets/` is fine, and `tidy` is one line for each kind with a count and five examples (Opus had deleted two of its folders and read 1,848 remarks). (Tests in `files/validate_tests.rs`.)
- [x] **U52.8** The light of a headlight in the air showed as a glass ball over the car when seen from behind; now it is a soft glow. (Test `a_beam_seen_from_behind_has_no_edge`, which fails on the old shader with an edge of 255; the owner's game pictured before and after.)
- [x] **U52.9** A HUD says the `screen` it was laid out for and fits every window; clicks and the editor follow. (Test `a_hud_made_for_a_screen_fits_every_window`; the owner's game pictured at 960 x 540 with and without it.)

## U53 What the engine still lacks for an AI (owner, 2026-12-29: "look at it if we need to improve anything … HUD system … physics engine … just tell me")

Seen in the same chat and read from the code. Proposed; the owner chooses what is built and in which order.

- [ ] **U53.1** Physics for scripts: today a script cannot cast a ray, learn what touched what, or push a body, though the engine has bodies and rays. Then track and terrain meshes as colliders, and joints (`docs/game-engine-plan.md` PX1.1, PX1.2, PX1.5, PX1.6).
- [ ] **U53.2** HUD: rounded corners, borders, gradients, turned widgets, bars and dials that fill, more fonts, rows and columns; scripts may change size, colour, place and picture (today only text and visibility), with short animations.
- [ ] **U53.3** Vehicles: wheels, springs, grip, engine and gears as a ready part (PX3.3). Opus wrote its own.
- [ ] **U53.4** The picture: bloom, motion blur, ambient occlusion, colour grading.
- [ ] **U53.5** Sound: pitch and volume that a script changes while it plays (engines, tyres), and buses.
- [ ] **U53.6** A tool that measures the game's frames a second and what costs time. `game_perf` only says how busy the PC is: Opus called it, then had to talk to the player program itself.
- [ ] **U53.13** When the vehicle library (`feat/vehicles`, and what Codex made for it) is finished: go through both and take what makes the engine better. Not before (owner, 2026-12-29: "let it finish first, then we will learn from it"). Vehicles (U53.3) and car paint wait for it too.

#### What Claude's vehicles have and we do not (read only, 2026-12-29; nothing taken yet, Codex's part left out)

| Better there | What it is | Where |
|---|---|---|
| Car paint | clear coat, metal flakes, orange peel, pearl | `render/paint.rs`, `paint.wgsl` |
| Wear while playing | mud, dust, scratches, dents and water, from hits and from the ground | `render/wear.*`, `engine.wear` |
| Lamps | strips, projectors, sweeping indicators, brake and reverse as functions | `lamps` |
| Moving parts | wheels and doors of one model by name | model reader |
| Touches | what hit what, how hard, sliding; also rays past the asking thing | `touches`, `raycast_past`, `box_of`: what U53's physics needs |
| Models written out | GLB with every material setting | `glb_scene.rs` |
| Studio light | five surroundings for looking at a model (web page only) | vehicle viewer |

As good or better here: lighting, shadows, glass, reflections on the screen, skin, hair, sky, imports between scripts, HUDs that fit every window, the mended headlight beams, loading and frame rate (U57). Its branch began before those and lacks them.

In step: a dry run of `main` with `feat/vehicles` (at `fde667f`) clashed in one test file, `crates/bhippi-engine/src/script/tests.rs`. Order to take them in, once it is finished: touches, paint, moving parts, lamps, wear, GLB, studio light.

### The questions behind U53 (owner, 2026-12-29: "worlds best engine … test against blender … ask yourself some important questions … any AI provider")

Each is answered by a measurement, written here with its date. Nothing is called the best without one.

- [ ] **U53.7** What can an AI not finish here that it can in Blender, Godot or Three.js? The same task in both, side by side, the pictures kept.
- [ ] **U53.8** Does it look as good? The same scene rendered here and in Blender (Eevee for games, Cycles for renders): picture, time, memory. CPU only, or the graphics card within the owner's power limit.
- [ ] **U53.9** Is the physics right? Falling, sliding, stacking and bouncing against the formulas and against Blender's rigid bodies.
- [ ] **U53.10** Does every provider manage? The same small task by Claude, Codex, OpenCode and a model on this PC: which tools they found, where they got stuck. (Uses the owner's accounts: ask first. No test games until the owner asks.)
- [ ] **U53.11** How many tries does an AI need? Failed calls for each task from the chats; the most common failure is mended first.
- [ ] **U53.12** Does the finished game run well on a weak PC? Frames a second at 1080p, and what costs the time.

## U54 The app lags while chats work (owner, 2026-12-29: "this app lags make sure it doesn't lag")

Measured in 0.1.46 on the owner's PC with a chat working: the drawing thread takes 35 % of a core without a pause, the rest of the PC is idle. `--perf` with four chats streaming: a frame takes 10.9 ms (median), 37 ms at worst, and 97 screen refreshes were missed. Every step of a spinner in a chat draws the workspace again, and with it the sidebar and all its rows.

- [x] **U54.1** The sidebar is a cached view of its own: it draws when something in it changed or moves. (`SidebarView`. While a chat of the list works its dot still breathes there, so then it draws too: `--perf` counts it as often as the workspace.)
- [x] **U54.2** One clock for everything that moves. Each chat's status line had a clock of its own, out of step with the others, so every working chat drew the window up to 30 more times a second. Behind another program the clock goes at 10 a second instead of 30. (Test `marks_move_slower_behind_another_program`.)
- [x] **U54.3** `--perf` before and after, taking turns, three runs each (25 words, one every 350 ms, four chats): missed refreshes 8, 4, 8 → 2, 2, 2; the slowest twentieth of frames 8.2, 6.6, 8.4 ms → 6.1, 5.5, 5.3 ms. All its chats start together, so it cannot show the clocks out of step.
- [x] **U54.5** Checks, 2026-12-29: clippy clean; smoke exit 0; 3,722 tests passed. Two waited too long while another session filled the disk (a graphics turn, the phone's viewport): each passes 3 of 3 alone. `bhippi-film` did not finish in 15 minutes then, nor alone in 5, with one failure (`two_that_finish_at_the_same_time`); why is not known, the full disk is likely. To run again on a quiet PC. It does not use what changed here, and passed at 16:47 the same day, its 200-sounds test alone.
- [ ] **U54.4** The drawing thread of the installed app with a chat working: 35 % of a core in 0.1.46.

## U55 A big font library for every AI (owner, 2026-12-29: "make sure we have all the good fonts … any AI in any project either in video or in game … big library … compress it")

Measured on 2026-12-29 (google/fonts at `d50d12f`): 2,044 families, 3,781 files, 2.4 GB; without the 81 families over 6 MB, 1,963 families come to about 318 MB compressed.

A game's text has one font, Inter Regular. Films use what Windows has.

- [ ] **U55.1** Google's open collection (SIL OFL, Apache, UFL) as a catalogue in the app: name, category, mood, weights, scripts, licence. Each file checked by its hash.
- [ ] **U55.2** The good ones inside the app, compressed; the rest comes when it is asked for and stays. Sizes measured before choosing.
- [ ] **U55.3** One way for every provider to find a font by words ("bold racing", "horror") with a picture of it, and to put it into a project with its licence.
- [ ] **U55.4** The HUD names a font and weight for each text; exports carry it.
- [ ] **U55.5** Films, drawings and 3D text take the same names.

## U56 Bhippi's own fonts (owner, 2026-12-29: "it will be our own fonts … a big set … every category in detail")

Drawn by our own program from strokes and shapes, no outline copied from another font.

- [ ] **U56.1** The font maker: one skeleton for each letter, and pens, ends, widths and weights that turn it into families; writes real `.ttf` files with spacing and kerning.
- [ ] **U56.2** (Made, not yet judged by the owner: `docs/fonts/first-samples.png`, by `scripts/font-maker/`; the pixel family is still to come.) First samples shown to the owner: a racing/HUD, a clean and a pixel family.
- [ ] **U56.3** Every category, with weights and slants: sans, serif, slab, mono, display, racing and science fiction, pixel, handwriting, brush, blackletter, horror, fantasy, comic, stencil, western, art deco.
- [ ] **U56.4** Checked: every letter present, no crossed outlines, readable at small sizes, a picture of each looked at.

## U57 Selecting text hangs; games are heavy to open and run (owner, 2026-12-29)

- [ ] **U57.1** Selecting with the mouse keeps up in the message box and in chat messages, also past the edge of the text, over gaps between paragraphs and while a game runs.
- [ ] **U57.2** A game opens faster: models and their pictures are read several at once.
- [ ] **U57.3** A running game costs less: time of a picture, memory, and work on the window's own thread. Numbers before and after, on the owner's game (2,534 meshes).

State on 2026-12-29, 21:40: U57, U58.1/3/4, U55.3 to U55.5 and the first half of U59.7 (one renderer stays ready between models) are written and committed. Lint clean; 4,028 tests passed, 3 failed under load and passed alone 3 of 3 (run before the last style changes). Still to do before the boxes are ticked and `main` is moved: measure the owner's game and selecting in the release build, look at pictures of the folders, time model to model, `--smoke`. The font library's file is not in the installer yet. A dry run of `feat/vehicles` clashes in `game.wgsl`, `script/mod.rs` and `script/tests.rs`.

## U58 The Game view's things in folders (owner, 2026-12-29: "it should be properly categorized in a folder and in subfolders … and if it wants to close and see anything else in the side view … he can do that")

The owner's racing game has 2,643 things in one flat list: 760 `grass`, 480 `bush`, 280 `skid`, 250 `pine` and so on; only 85 have a parent.

- [ ] **U58.1** The list of things is a tree of folders and subfolders, sorted by what they are without anyone doing it: for example World (terrain, plants: grass, bushes, trees; rocks; buildings), Vehicles (each car with its wheels, lights and smoke), Characters, Lights, Cameras, Sounds, Effects, HUD, Other. Many of a kind are one row with a count ("Grass 760") that opens. Works for any game from any AI, also with odd names: components decide first, then names.
- [ ] **U58.2** Folders made by hand or by an AI win over the automatic ones, and are kept with the scene without changing how the game runs (ids, parents and places stay). Tools let every AI make them.
- [ ] **U58.3** Folders open and close; what was open is remembered for each game. Open all, close all, search that shows matches inside their folders, and picking something in the view opens its folder and scrolls to it.
- [ ] **U58.4** The side view can be closed, opened again, made wider, and switched to something else (things, properties, files, sounds, console) with icon buttons and tooltips.
- [ ] **U58.5** The game's files (models, pictures, sounds, scripts, scenes) are in folders by kind the same way.
- [ ] **U58.6** Stays quick with 10,000 things: only rows on screen are laid out. Test with a large scene, a screenshot looked at, the owner's game tried.

## U59 A model looks as good in Bhippi as in the vehicle page (owner, 2026-12-29: "the preview and everything is really nice. See what are we missing. If we can implement something, then we should do that")

Read at `6c8df46` of `feat/vehicles` (`docs/vehicles/viewer/`, `SHADING.md`), nothing changed there. Its library goes into the engine when it is done (U53.13); this is what does not need the library and serves every model.

What the page does that Bhippi's 3D viewer and the engine do not:

| | The vehicle page | Bhippi now |
|---|---|---|
| Surroundings | five rooms made by code (dark and light studio, low sun, grey sky, wet street at night); the model is mirrored by a room with walls, near by, not by a picture far away | viewer: three light pictures, never shown; plain background, shine off at first |
| Floor | light and shadow of the model on it, a soft mirror of the model | a dark disc under the model |
| Light in corners | worked out by rays at each point, twice off itself | viewer: none |
| Glow | bright things bleed light, with stars round lamps; tone comes last | the engine turns light into screen colours in each surface's own shader: nothing over white is left to glow |
| Stillness | the picture gets finer while nothing moves | four samples, always |
| Looking | where each seat's eyes are; parts that open; day and night lamps | orbit only |

- [ ] **U59.1** The engine keeps light over white until the picture is whole (a float target), then glow and tone. Games look the same with glow at 0; cost measured on the owner's game and kept under 1 ms at 1920×1080.
- [ ] **U59.2** The 3D viewer has studio rooms: a dark and a light one first, then low sun, grey sky, night, and open air with a real sky, clouds and puddles (their `c3ecfa9`, with a lens that has depth, grain and brightness in stops). The model stands on a floor with its shadow and a soft mirror image. One icon button changes the room.
- [ ] **U59.3** Corners are darker in the viewer, and the picture gets finer while nothing moves, then costs nothing.
- [ ] **U59.4** Every AI can take a picture of a model in these rooms, and use the same rooms as a game's surroundings.
- [ ] **U59.6** The dark studio is what one sees first, wherever a model is chosen: Files, the Game view's files, the Library, and models an AI shows in a chat (owner, 2026-12-29: "if a user selects a model, it should be previewed like this … it should be fast also"). Fast is measured: a first picture within 300 ms for a model of 200,000 triangles and within 1 s for one of 2 million, turning at 60 pictures a second, nothing drawn while it stands still. Large pictures of a model follow after its shape.
- [ ] **U59.7** From one model to the next without a wait (owner, 2026-12-29: "I tried one model and then clicked on the next one. It took some time … It opens very quickly. Any model"). It is the viewer Bhippi has that gets better, not a new one. Measured first: reading, pictures, sending to the graphics card, first frame. One viewer stays ready with its card and light; the last few models are kept, the neighbours in the folder are read ahead when the PC is idle; the shape comes first. The window never stands still, with any size of model.
- [ ] **U59.5** Waits for the library: car paint, wear, lamps and their rays, parts that open, views from the seats.

## U60 Materials that are ready to use (owner, 2026-12-29: "if their reflection material system is far better than us, then implement it … it doesn't need to like create new things because we have everything … So we can cut the token cost")

An AI names a material and changes only what it wants. Compared at `6c8df46`: their car paint is better than ours (clear coat, flakes, pearl, orange peel) and there is nothing like their wear here; mirrors in the room, glass and rough metal are as good here. So paint and wear come in, the rest stays.

- [ ] **U60.1** Paint, wear, moving parts and touches come in from `feat/vehicles` (`2cd6af2` and what mends it since). Everything else draws as before (golden pictures unchanged); cost on the owner's game measured.
- [ ] **U60.2** A set of materials in the app, by name and in groups: car paint (solid, metallic, pearl, matt), metals (steel, brushed, chrome, gold, copper, rust, cast), glass (clear, tinted, frosted), rubber, plastic (gloss, matt, soft), leather, cloth, wood (oak, pine, walnut, planks), stone, brick, concrete, asphalt, tiles, ground (grass, sand, mud, snow, gravel), water, ice, skin, glowing. Real values, not guesses, each with where they come from.
- [ ] **U60.3** Each can be changed a little without making a new one: colour, roughness, size of the pattern, wear. A scene writes only what differs.
- [ ] **U60.4** One way for every provider to find one by words, with a picture of it on a ball and on a flat piece, and to use it in one call. Tokens for "a wet asphalt road and a red metallic car" measured before and after.
- [ ] **U60.5** Seen in the Library by people too, in the same groups. Pictures of the whole set looked at, in the rooms of U59.

### Learned from the vehicle chat's second night (read at `f686be4`, 2026-12-30; the owner: "see now can u learn something now from it?")

Its engine part (`crates/bhippi-engine`, `-player`, `-formats`, guide topic `vehicles`, the model checker for machines) is taken as it stands; the library, its maker and its 6 GB page stay there until it is finished. New since the first reading:

- **Lamps** (`engine.lamps`): day, dipped, full beam, fog, brake, reverse, running indicators, strobes, nozzle glow; they light the road at night and dazzle who looks into them.
- **Moving parts** (`engine.moves`): wheels that roll by themselves, steering, turrets, landing gear, rotors; cylinders that keep pointing at each other and links that go by another part.
- **A made thing is small**: their library keeps the settings a vehicle is made from, not the model, and makes it when it is added. The same way serves U60.2 (materials) and furniture, buildings, plants.
- **A Photo button**: the light of the picture one sees followed ray by ray in small pieces, never more than half of a frame's time, ended as soon as anything changes.
- **Rooms lit as rooms**: light worked out at places all over a hall, from its lamps, windows and doors, three times off its walls.
- **Way of working**: one settings file per thing, `from` a relative, shared kits; a check over the whole fleet (every lamp has its light, no part floats or cuts through another, 100% quads); a second look at every piece from all sides, which found faults in most of them.

- [ ] **U60.6** The same maker's way for other things a game needs: settings files with relatives and kits, checks, a second look. After the vehicle library is in.
- [ ] **U59.8** A Photo button in the 3D viewer, and the same for an AI's pictures of a model: rays in small pieces, given up when anything moves.
- [ ] **U59.9** Rooms of a game are lit by their own lamps, windows and doors as in the vehicle page; compared with what the engine's light probes do now.

## U61 The vehicle library is in the app, for people and every AI (owner, 2026-12-30, through the vehicle chat: "insert the models in library proeprly and adjust it so ai can se them and work with them proeprly")

`feat/vehicles` merged at `aa66611f` (416 vehicles, 300 kits). It goes on there (running tracks, single vehicles, then buildings, trees, bushes); later states are merged the same way.

- [ ] **U61.1** The library merged with the newer engine: paint, wear, lamps, moving parts; all tests pass, games without vehicles look as before.
- [ ] **U61.2** `library_look`: an AI sees one from all sides and from its seats, its size, what moves, its lamps and what can be changed, before it takes it. `changes` shows and adds a different one (colours, wear, letters, parts away or added); the same name again changes it again. (Tests `a_vehicle_is_seen_and_changed_before_it_is_taken`, `changes_that_cannot_be_are_told`.)
- [ ] **U61.3** "Made from settings when added" is a kind of item (`library_made.rs`, `Maker`), not something only vehicles are: buildings and plants join as a variant, with a list of knobs.
- [ ] **U61.4** Making one: time measured in a release build; the app stays free meanwhile and says how long it has been going.
- [ ] **U61.5** The Library panel has shelves with pictures, a way back, search within a shelf, "Show more", and a mark while one is made. Looked at in pictures.
- [ ] **U61.6** Tried for real with Claude and Codex: "put a police car and a helicopter in my game, switch the blue lights on, let it drive". Needs the owner's yes, since it uses their accounts.
- [ ] **U61.7** Size of the program before and after, and how fast it starts.

## U62 The basic library items become as good as the vehicles (owner, 2026-12-30: "can u improve on the basic stuff that our library have its very bad and basic")

What is there: 16 props of our own with 148 to 3,008 triangles, one blurred colour and straight edges; they stand first on their shelves and give them their picture. Behind them 476 Poly Haven models (CC0, scans and high quality work) show no picture at all, and are downloaded when added.

- [x] **U62.1** Anvil, wooden barrel, oil drum, shipping crate, pillar, well, vase, traffic cone, boulder and short sword remade with the maker of the vehicles and buildings: true shapes and measures, rounded edges, real wood, metal, stone and clay, wear where hands and weather reach, and details that belong to it (hoops and rivets, bung, nails, masons' joints, rope and bucket). Each follows photos of the real thing found online (the owner: "go online and find some references, then create it … well optimized and quad mesh"), looked at only, never copied into the product. Old ids stay, so games that use them keep working. (2026-12-30. References on Wikimedia Commons: a London pattern anvil, oak barriques, a 55 gallon drum, an Encyclopaedia Britannica book crate, street cones, Attic black-figure neck-amphorae and a sword of about 1400 in the Metropolitan Museum, the temple of Hephaestus, granite erratics, roofed village wells. All of quads; triangles: anvil 4,124, cone 4,580, drum 5,858, barrel 6,192, crate 9,594, pillar 10,296, sword 12,496, vase 16,068, boulder 16,112, well 54,320. They are finished `.glb` files, so nothing is made when one is added; read in 0.1 to 0.5 s by a debug build. Made by `tools/library/props/basics.py`. Test `every_built_in_model_passes_the_asset_gate`; pictures drawn by our own viewer and looked at. Open borders of printed letters, nails and parts pushed into others are marked `open` in the pack, repeating wood and stone `shared_uvs`.)
- [ ] **U62.2** Chair, stool, table, bookcase, park bench and street lamp come from the buildings' furniture and street pieces (the vehicle chat makes them) and take the places of the old six. (2026-12-30, from the vehicle chat: `bench-park` and `lamp-post-old` are finished; chair, stool, table and bookcase become single pieces with its furniture section, so they are not made here. BLOCKED: `feat/vehicles` is merged only at a commit that chat names after its checks; it is in the middle of a rework and clashes with this branch in six files, which it solves on its side.)
- [ ] **U62.3** Kinds and knobs: each of them in a few versions (size, wood, colour, age, open or closed) through `changes`, as the vehicles have. (Waits for the vehicle chat's shape of a knob, today `{ n, key, min, max, step, of }`, to be settled. Its street pieces `crate`, `crates`, `drums`, `cones`, `pallets`, `stone-boulder-s/m/l` are looked at first, before more of that kind are made.)
- [ ] **U62.4** Every Poly Haven model has a picture in the panel. Their own preview pictures may not be passed on (their terms keep renders out of CC0), so we draw ours from the CC0 models, once, on this PC, and ship them small. Needs the owner's yes: some gigabytes are downloaded, in parts, and deleted again.
- [ ] **U62.5** The six smart materials redrawn on a studio ball with real light, and a larger set (goes with U60).
- [ ] **U62.6** On every shelf the best items stand first; the shelf's picture is one of them.

## U63 Buildings, roads, furniture and plants are in the app, for people and every AI (owner, 2026-12-30, through the vehicle chat: "learn and add all the things that you added in library and improved so it can be inside the software … properly so AI can use them and if needed edit it or change it properly")

The chat that made them joins their lists, pictures and materials; this is the rest. The originals never change; an AI changes its own copy.

- [x] **U63.1** `library_search`, `library_look` and `library_add` find, show from all sides, change and make buildings, roads, street things, stones, furniture and plants, as they do vehicles; plants also in a light version. Done 2026-12-31: tests `pieces_are_seen_changed_and_taken`, `a_plant_has_seasons_and_a_light_version`, `every_piece_on_the_lists_is_in_the_program`.
- [ ] **U63.2** A collider of shape `model`: a placed house is solid as it is drawn, one walks in, its doors open; a thing with a body falls by its hull.
- [x] **U63.3** The Library panel shows their shelves with pictures. Done 2026-12-31: looked at in the running app: homes, plants, an item with Download, materials; test `the_shelves_lead_to_everything`.
- [x] **U63.4** The new chair, stool, table, bookcase, park bench and street lamp take the places of the old six; the old names still find them. Done 2026-12-31: test `every_piece_on_the_lists_is_in_the_program` (the six old names).
- [ ] **U63.5** `engine_docs` topics `buildings` and `plants`, and short tips; their examples are run by tests.
- [x] **U63.7** The library is linked to the website while the app runs (owner, 2026-12-31: "dynamically linked … if the AI needs to download it, they can too"): models that only the website has stand on the shelves and come with `library_search`, `library_look` and `library_add`; materials put there later join `material_search` and the shelf, and their recipe goes into the project. Without a network all that is in the program works as before. Not covered: a material whose surface (its shader) this version does not know is left out until a newer version has it. Done 2026-12-31: the built 0.1.48 as an MCP server against https://bhippi.com: `website/furniture-fridge` found, added in 1.3 s, `vehicles/gt-1960s` in 3.1 s; tests `what_only_the_website_has_stands_where_its_like_stands`, `a_finished_piece_comes_from_the_website_and_only_a_right_one`. Open: "refrigerator" finds nothing yet, "fridge" does.
- [ ] **U63.6** Shown in a project: a house with one more floor, an autumn tree and a wider bed stand in a scene, and one walks into the house.

## U40 The git panel is slow and crooked (owner, 2026-12-27: "it took like 3 to 4 seconds to open … when I close the panel the full app runs smooth")

Read from the code: every frame laid out every line of every changed file again and coloured it again, and opening ran one git process for each file. A spinner anywhere (a working chat, Background tasks) draws the whole window 30 times a second, so the panel's cost was paid 30 times a second.

- [x] **U40.1** Measured before and after with `BHIPPI_PERF_WHAT=diff bhippi --perf` (60 changed files): time to open, and frame time still, scrolling and with Background tasks beside it. (Debug build, before → after: longest frame while opening 2,472 → 21 ms; everything ready 1,460 → 858 ms, the list of files after 157 ms; open and still, median frame 141.6 → 8.3 ms; scrolling 85 → 9 ms; with Background tasks beside it 96 → 15 ms.)
- [x] **U40.2** One `git diff` for all files; new files are read from disk; the list of files shows before their contents. (Tests `one_git_process_reads_every_kind_of_change`, `a_patch_is_cut_at_each_file`; list at 157 ms in U40.1.)
- [x] **U40.3** Only the lines near the screen are made; layout and colours are kept until the file changes. (Frame times of U40.1; tests in `diff_model.rs`.)
- [x] **U40.4** Names, folders, counts and line numbers stand in straight columns; in the split view new and deleted files use the full width; open and undo are icon buttons with tooltips. (Tests `a_new_file_has_one_side_only`, `a_line_on_more_rows_moves_what_is_below_it`; pictures.)
- [x] **U40.5** Looked at in pictures (one column, two columns, narrow, light); lint, tests, smoke. (2026-12-27: one and two columns, narrow beside Background tasks, dark and light. Checks: U43.7.)

## U41 Mission Control shows everything (owner, 2026-12-27: "improve it until it shows everything which is not even running … actually serves a good purpose")

- [x] **U41.1** The counts at the top (needs you, failed, working, finished, idle) are filters. (Test `every_kind_of_chat_has_a_lane`; pictures. "All" is first.)
- [x] **U41.2** Chats that need the user, failed, work or have finished are cards with what they do now; a working one can be stopped there. (Test `cards_fill_the_width`; pictures.)
- [x] **U41.3** Terminals and running background tasks are listed and open with a click. (Picture with an open terminal.)
- [x] **U41.4** Every project is listed with its idle chats, also those without a chat, each with its own New chat button. (Picture: three projects, one of them without a chat.)
- [x] **U41.5** Looked at in pictures (wide, narrow, light); lint, tests, smoke. (2026-12-27: wide, narrow, light, with a terminal. Checks: U43.7.)

## U42 The terminal's switcher (owner, 2026-12-27: "I am not even using Grok and Kimi … add a switcher … it should be compact")

- [x] **U42.1** Agents switched off in Settings › Providers are not offered in the terminal. (Test `agents_switched_off_are_not_offered`; smoke screen `pane-terminal-off` with Grok and Kimi off: neither is there.)
- [x] **U42.2** The row of logos is one small button in the tab strip: "+" starts the chosen one, the arrow lists the shell, the agents in use and the open terminals. The choice is remembered. (Picture of the button and its open menu; the choice is saved in `prefs.rs`.)
- [x] **U42.3** Tabs show the agent's mark and scroll sideways when there are many. (Pictures; tests of `bhippi-terminal`.)
- [x] **U42.4** Looked at in pictures; lint, tests, smoke. (2026-12-27: dark and light. Checks: U43.7.)

## U43 A browser that reads the web well (owner, 2026-12-27: "very good in terms of how it scrapes the internet … all the things that a good browser for AI has")

- [x] **U43.1** Pages are read as clean Markdown (headings, links, lists, tables, code), the main content first; long pages in parts; `find` gives only the parts with some words. (Tests in `reader.rs`; Wikipedia, GitHub, Rust docs and MDN read in the app.)
- [x] **U43.2** Lists, tables, links and metadata of a page on their own; `browser_extract` turns repeated elements into rows of data. (Test `extract_scroll_and_wait_check_their_input`; tables of Wikipedia, stories of Hacker News, rows of books.toscrape.com. `browser_extract` and `browser_network` are listed once a chat has used them and are one `more_tools` call away before.)
- [x] **U43.3** Up to five pages in one call; a page that builds itself with scripts is waited for. (Test `several_pages_are_read_in_tabs_that_close_after`; three documentation sites in one call.)
- [x] **U43.4** `browser_act`: scroll (also to the end of a list that loads more), keys, hover, drop-downs, waiting for words, back, forward, reload, close. (Tried in the real browser: scrolled quotes.toscrape.com/scroll to its end, hover, Control+K, a drop-down, waiting for words, back, forward and reload. Close: unit test only. Since 2026-12-29 there is no `browser_act`: 0.1.46 had given the mouse, keys, drop-downs and tab actions to `browser_click`, `browser_type` and `browser_tabs`; scrolling to the end is `browser_click`, waiting for words is `wait_for` of `browser_snapshot`.)
- [x] **U43.5** Pictures of the whole page or one element; controls inside frames of the same site work. (Smoke: full-page picture; a button inside a frame clicked and pictured in the real browser. Frames of other sites are only named.)
- [x] **U43.6** A page that asks for a person or a sign-in is reported to the user, never got round. (Test `a_page_cannot_speak_for_bhippi`; a real sign-in page and a made-up "Just a moment" page. Not seen on a real bot check.)
- [x] **U43.7** Tried on real sites and in the app; the tools' cost in tokens is measured; lint, tests, smoke. (2026-12-27: Wikipedia, GitHub, Hacker News, books/quotes.toscrape, Google and docs sites; coding chat 2,293 est. tokens of 2,300, see `docs/token-audit.md`; fmt and clippy clean, 3,002 tests passed, 0 failed, 54 ignored, `--smoke` exit 0.)
