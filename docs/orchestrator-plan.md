# The Orchestrator, with the feel of Skydive

**Owner, 2026-12-15:** "make sure the orchestrator chat feels like how it worked in Codex / OpenAI Skydive, it should feel like that, make a plan then do it."

## What Skydive feels like (read 2026-12-15)

From OpenAI's [announcement](https://openai.com/index/meet-skydive/) and [help article](https://help.openai.com/articles/20001745), and [MacStories](https://www.macstories.net/stories/openais-skydive-redefines-computer-use-again/) (hands-on, brief):

- A small floating orb, not a chat window. It "opens at the top center of your screen" and can be dragged.
- One field: type, or press the microphone. New instructions can be given while it works.
- It starts on the first step at once and answers with a little on-screen text.
- Stop is always there while it works, and ends the task "without closing Skydive".
- It asks for a review before sending or deleting.

Not stated anywhere: sizes, exact shapes, how a running step is worded, whether it speaks, history. Those parts below are our own design, not a copy.

## What ours did

Double-tap Ctrl opened a 400 × 440 chat panel at the bottom: header, agent, chat count, cost, transcript with tool rows, full composer. The status of the work was a line inside that transcript. Approval cards for computer use showed only in the app window, so with Bhippi minimised nobody saw them.

## Tasks

- [x] **OS1 delivery follow-up, 2026-12-21.** The bar resolves a missing run before
  sending and clears input only on acceptance. The expanded composer preserves files
  and the steering flag. A rejected message to a disconnected worker starts a replacement
  with a fresh queue ticket. Evidence: `hub_recovers_a_disconnected_chat_actor`,
  `orchestrator_submission_preserves_files_and_immediate_steering`, both bar tests,
  and offline `orchestrator-answer` smoke exit 0. Inspected the screenshot with question
  and answer visible. The smoke verified helper launch, result, navigation and budget
  refusal. Real provider steering and interactive command errors [unverified].

- [x] **OS1 The bar.** Opening shows one slim bar: the orb (its colour and breathing say ready, working, needs you, listening), a text field with the keyboard ready, the microphone, and Send, which is Stop while a turn runs and nothing is typed. Sending while it works redirects it. Done 2026-12-15: `app/src/shell/orch_bar.rs`; smoke screens `orchestrator-bar` and `orchestrator-working` inspected. Redirecting uses the same send as the chat's own composer; it was not tried here with a real agent.
- [x] **OS2 The answer card.** Under the bar, only while there is something to say: what it is doing now in a few words, then the answer's short line. "Show the full answer" when there is more. It can be closed; opening the bar later starts clean. Done 2026-12-15: tests `the_card_tells_the_newest_exchange_only`, `long_answers_are_short_on_the_card_and_whole_in_the_chat`; smoke screens `orchestrator-answer`, `orchestrator-working` inspected.
- [x] **OS3 The full chat is one click away.** The chat button swaps the card for today's panel (history, model picker, tool rows). A question, plan or permission from the agent opens it by itself, as its buttons live there. Done 2026-12-15: smoke screen `orchestrator` inspected. The opening by itself is built but was not seen on screen.
- [x] **OS4 Review on the bar.** Computer-use approval cards of this run and its chats show under the bar too (Deny, Allow once), not only in the app window. Done 2026-12-15: smoke screen `orchestrator-review` inspected (a made-up card).
- [x] **OS5 Top centre.** A new bar opens at the top centre and its card grows down; dragged to the lower half it grows up the next time it opens. Places saved by older versions are dropped once. Done 2026-12-15: test `the_card_goes_to_where_there_is_room_and_the_bar_stays_put`; opened at the top centre of the 1920 px screen in the smoke run. Not dragged with a real mouse.
- [x] **OS6 It behaves like a quick partner.** The Orchestrator's instructions: do quick things on this PC itself at once, say in one short line what it is doing, end in one or two sentences, details only when asked. Done 2026-12-15 in `bhippi_core::orchestrator::PREAMBLE`; how well an agent keeps to it was not measured.
- [x] **OS7 Every app action, with Yes/No for what cannot be undone (owner, 2026-12-21).** New Orchestrator tool `app_action`: `new_chat`, `stop_chat`, `rename_chat`, `archive_chat`, `restore_chat`, `delete_chat`, `open_file`, `toggle_pane` (session, tasks, diff, files, terminal, browser, usage, mission control, mobile, game), `toggle_sidebar`, `switch_theme`, `reset_layout`, `open_browser` (with an address). Stopping and renaming are done by the core; the rest reach the window as `HubNotice::AppAction` and run the same code as the command palette and chat menus (`bhippi_core::app_actions`, `Workspace::run_app_action`). `delete_chat` is refused while the chat works and otherwise waits on a Yes/No card (kind `delete_chat`, "No" / "Yes, delete", asked every time, in the window and under the bar); work never committed in its folder opens the usual Delete dialog instead of going. Evidence: `app_action_does_what_the_palette_does_and_asks_before_deleting` (safe actions reach the UI, rename is stored, wrong names list the choices, no card means refused, No keeps the chat, Yes deletes it), `panes_are_found_by_their_names_and_a_few_others`, `only_deleting_is_risky`; smoke screen `approval-delete-chat` looked at (`docs/screenshots/orchestrator-delete-chat-card.png`: bin icon, "This cannot be undone.", No / Yes, delete). Not tried with a live agent; the card under the bar was not seen on screen.

Not possible here: a live video feed and starting while the user is still speaking; the agents are CLIs that take whole turns (see `docs/supercomputer-use-plan.md` §10).
