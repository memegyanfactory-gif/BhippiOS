# QP, the quality pass

Started 2026-12-26. The chat's QA button becomes **QP** and becomes a main part of the app: one click,
and the agent keeps improving what it made, stage by stage, until it is really good. Replaces the QA
passes of `docs/chat-plan.md` §3.3a. Works with every provider.

Boxes: `- [ ]` is not done, `- [x]` is done with its evidence after it.

## 1. What the owner asked for

- Switch it on **at any time**. It never answers "later".
- **3x** with a click; right-click for **3x, 6x or 12x**.
- Work **in stages**: first hold the result against the request, then improve it more and more (for a 3D
  object: form, height and displacement, separate textures for each area, light) until it is complete.
- It **sets a benchmark** and does all the passes properly.
- A **small, clean animation** while it is on. Simple to use.

### What was wrong with QA

| Problem | Why |
|---|---|
| It refused while the agent worked | `start_qa` returned when the chat was busy, and the button was dimmed |
| It ended without a word | The run lived in the chat's view: another chat in that pane, a reload or a restart dropped it |
| Bhippi's own follow-ups ended it | A `[Landing check]` message after a pass counted as "a message of the user's own" |
| It did little | The same prompt each time, and the first "No issues found" ended it |
| It could not be seen everywhere | Hidden on an empty chat and in a narrow message box |

## 2. What good self-improvement loops do

Read 2026-12-26. Numbers come from other models than today's: a direction, not a promise.

| Finding | Source | What QP does |
|---|---|---|
| Checks written **before** the work, as 2 to 8 yes/no questions, make refining work; refining without them made results worse in the same test | [TICK, 2410.03608](https://arxiv.org/html/2410.03608v1) | Pass 1 writes 5 to 8 yes/no checks: the benchmark |
| Makers praise their own work; a separate, sceptical judge that uses the real thing finds what they miss | [Anthropic, harness design](https://www.anthropic.com/engineering/harness-design-long-running-apps), [self-bias, 2402.11436](https://arxiv.org/abs/2402.11436) | 6x and 12x get a fresh reviewer who is not told how or why it was made |
| Models rarely fix themselves by thinking alone; tools and real output do it | [2310.01798](https://arxiv.org/abs/2310.01798), [CRITIC, 2305.11738](https://arxiv.org/pdf/2305.11738) | Every pass starts by looking at the real result, and a box is ticked only with proof |
| Feedback must name the place and the change; "make it better" is weaker | [Self-Refine, 2303.17651](https://arxiv.org/html/2303.17651) | The reviewer lists where, what and how; passes get the open checks |
| Most of the gain comes in the first 3 or 4 rounds, cost grows evenly | Self-Refine; [optimal stopping, 2608.10729](https://arxiv.org/html/2608.10729) | 3x is the click. 6x and 12x change the subject of each pass instead of repeating it |
| After many rounds things can get worse unnoticed | [2603.08520](https://arxiv.org/html/2603.08520) | Each pass checks that nothing got worse and undoes what did; the landing check (H2) runs after each pass |
| Sometimes a new direction beats polishing | Anthropic, as above | "Rework a part that polishing cannot save" |
| Skin looks real through separate areas, layers, uneven shine, light passing through, and colour without painted shadows | [Anatomy for Sculptors](https://anatomy4sculptors.com/blog/realistic-human-3d-model-skin/), [80.lv](https://80.lv/articles/001agt-tutorial-skin-texturing-for-real-time-characters), [Epic](https://dev.epicgames.com/documentation/en-us/unreal-engine/creating-human-skin-in-unreal-engine) | The character guide (§4) |

## 3. How it behaves

### The button

A pill with round ends, and small squares in it (owner, 2026-12-27: "actual like rounded corners … small square
pixels inside … something interesting, simplistic but still interesting"). Its mark is a ring of twelve squares,
one for each of the most passes there are.

| State | Looks like | A click |
|---|---|---|
| Off | quiet pill, grey ring, "QP" | on, 3x |
| Waiting | green, "3x"; a light walks round the ring, single squares glimmer behind the words | off |
| Working | the ring is filled as far as it is, "2/3"; the light runs, a soft wave crosses the button | off (the running pass finishes) |
| Fresh reviewer looks | the light is white and runs the other way; the tooltip and the live line say so | off (the reviewer is stopped) |
| Paused | two bars of squares, "2/6", still | goes on from there |
| Done | the ring becomes a check, "3/3"; back to off with your next message | a new run |

A press sends squares out from the pointer through the whole button; switched off, they go out one after another.
With Windows' animation effects off every state is a still picture.

The press never waits: the button changes at once, whatever else Bhippi does (QP24, QP25).

Right-click: 3x, 6x, 12x with a few words each, and "Switch off" while it is on. Picking another number
during a run changes how many passes it has.

### What happens when

| Event | What QP does |
|---|---|
| Click in an empty chat | Waits; the passes start when the first request is done. Small talk or a question back is nothing to improve: it goes on waiting |
| Click while the agent works | On at once; the passes start when that turn ends |
| Click after a finished turn | Pass 1 starts right away on the last request |
| You send a message meanwhile | It goes first and becomes part of the goal. After a question or a small change the passes go on; after a big piece of new work (two minutes or more) they start again at 1 on both |
| A queued message | The same: it goes first |
| Bhippi's own follow-ups (landing check, sub-chat results, `/compact`) | The passes wait for them and go on |
| The agent's sub-chats or subagents still work | The next pass waits for them |
| Stop during a pass | Paused; one click goes on with that pass. Stop during your own request: it stays on and waits for your next message |
| An error ends a pass | Paused, with the reason. Bhippi's own retries come first |
| A plan limit | Bhippi waits for the reset or changes account as always, and the same pass goes on. A provider without managed accounts ends with an error: paused |
| Another provider or model | The next pass goes there; each pass carries the goal and the open checks |
| Another chat in the pane, a reload | Nothing changes: the core runs the passes |
| Bhippi is closed | Paused at that pass; nothing starts by itself. One click goes on |
| `/clear`, going back to an earlier message | What is on stays lit and starts over with the next request; a paused or finished run is forgotten |
| The chat is archived | Paused; a reviewer that still looks is put away |
| The chat is deleted | Its run and its proof pictures go with it |
| A narrow message box | The button shrinks to its mark, never disappears |

After its passes QP switches itself off: every later message would otherwise cost four times as much. For
passes after every big task there is the setting.

### When it ends early

Only when the agent says nothing is left **and** every box is ticked, and then not on its word alone: 6x
and 12x ask a fresh reviewer; 3x needs two passes in a row that say so.

## 4. The stages

Pass 1 is always **Benchmark**: look at the real result, write the checks, fix what does not match the
request. The agent names the kind of work, and the later passes follow the guide of that kind, weakest
points first. The last pass is also the final check and tells the user what got better.

| Passes | Stages | Fresh reviews |
|---|---|---|
| 3x | Benchmark, stages 1 to 3, stages 4 and 5 | none; the last pass looks as a stranger |
| 6x | Benchmark, then one stage each | before pass 4 |
| 12x | Benchmark, five stages, five again a level higher, final check | before passes 4, 7 and 10 |

| Kind | 1 | 2 | 3 | 4 | 5 |
|---|---|---|---|---|---|
| Code | Works | Solid | Clear | Fast | Finish |
| UI | Flow | Layout | Style | States | Finish |
| Picture, 2D | Composition | Form | Colour | Detail | Finish |
| 3D object | Form | Detail | Materials | Light | Finish |
| Character | Anatomy | Detail | Skin | Eyes and hair | Finish |
| Video | Story | Picture | Motion | Sound | Finish |
| Sound | Idea | Timing | Tone | Mix | Finish |
| Text | Purpose | Structure | Clarity | Voice | Finish |
| Game | Play | Feel | Look | Content | Finish |
| Other | Request | Substance | Craft | Detail | Finish |

The guides themselves are in `crates/bhippi-core/src/qp/guides.rs`, each stage in one to three lines.

## 5. How it is built

- `bhippi-protocol/src/qp.rs`: what core, chat view and demo agent share: the pass numbers, the message tag
  (`[Quality pass 2 of 6 · Detail]`, and the old `[QA pass 1 of 2]`), the state the button shows.
- `bhippi-core/src/qp.rs`: the engine. One `Run` per chat, kept in the store (`qp:<chat id>`). Pure rules
  (`absorb` a turn, what is `next`) and the small part that sends messages and starts reviewers. It learns
  what happens from the events the core records, so it works for chats that are on no screen.
- `bhippi-core/src/qp/guides.rs`: kinds, stages, the texts for agents. `qp/reply.rs`: reads kind, benchmark
  and verdict back.
- The fresh reviewer is a normal sub-chat (same provider, model and account rules), shown under the chat,
  put into the archive when it is done. It may look and run things, never waits for the user, and is told
  only the request, the checks and where the result is.
- `bhippi-ui/src/chat_view/qp.rs`: button, menu, chip, words of the live line.
- `bhippi-ui/src/chat_view/qp/squares.rs`: what moves in the button, a small view of its own with its own clock
  (like `status_line.rs`): no redraw of the transcript, no clock when it is off. What a square shows is a function
  of state and time; `bhippi-ui/src/pixels.rs` puts every square on whole pixels of the display.
- The window's thread only changes the run in memory (`change_now`); storing it and reading the chat follow on
  another thread (`keep`, `begin`). Whether the agent works is known in memory too. Long reads of a chat, here and
  at the end of every turn, use a connection of their own (`read_long`), so nobody waits for them.
- The game's gate reads the same state ("Thorough while QP is on", engine plan §7.6).

## 6. Checklist

### Engine
Evidence: 2026-12-26. "Full run" means `crates/bhippi-core/tests/qp_fake.rs`: the real core and adapters with
the demo agent, 21 tests, all passed (22 s); 23 since 2026-12-27 (35 s). Unit tests are in the files named in §5 (30 passed).

- [x] QP1 Shared types: pass numbers, tag old and new, state (`bhippi-protocol/src/qp.rs`, 5 unit tests)
- [x] QP2 Rules: absorb a turn, what is next, ends early only with proof (`qp/run.rs`, 17 unit tests)
- [x] QP3 Texts and guides for all ten kinds; each message short (`qp/guides.rs`, `messages_stay_short`)
- [x] QP4 Reading the reply: kind, benchmark, verdict; fallback when the agent ignores the format (`qp/reply.rs`)
- [x] QP5 The core runs it: turn ends, landing check first, queued and own messages first (full runs
  `a_click_after_a_finished_turn_runs_three_passes`, `a_landing_follow_up_goes_first`,
  `a_message_in_between_is_answered_and_kept_in_mind`)
- [x] QP6 Stop, error, limit, restart, `/clear`, rewind, archive, delete (full runs `a_stop_pauses…`,
  `an_error_pauses…`, `a_plan_limit_is_waited_out…`, `after_a_restart…`, `clearing_the_chat…`,
  `going_back_ends_a_paused_run_and_archiving_stops_a_running_one`; delete: unit test
  `proof_pictures_and_the_run_of_a_quality_pass_go_with_the_chat`)
- [x] QP7 Fresh reviewer for 6x and 12x: read-only by instruction, never waits for the user, time limit, archived
  after (full runs `on_while_the_agent_works_six_passes_follow_with_one_fresh_review`,
  `a_reviewer_that_asks_is_refused_and_one_that_dawdles_left_behind`)
- [x] QP8 By itself after big tasks (the old setting), also for chats on no screen (full run
  `big_work_gets_its_passes_by_itself_when_the_user_wants_that`)
- [x] QP9 In a sub-chat: the result goes to its parent after the last pass, not after each one (full run
  `a_sub_chats_result_waits_for_its_last_pass`)

### In the app
Evidence: 2026-12-26, all with the demo agent. "Pictures" are smoke runs of the screens in §7, each looked at; "by
hand" are real clicks and keys in the running app (`BHIPPI_SMOKE_DO`, screen `right-cards`), a picture after each step.

- [x] QP10 Button: every state of §3, always there, small form when narrow (pictures of all eight states; by hand: on,
  off, stopped at 2/3, on again, finished 3/3, 6/6 and 12/12; unit test `the_button_says_where_it_is`)
- [x] QP11 Animation in its own small view; still with motion off; no work when off (pictures with
  `BHIPPI_SMOKE_STILL=1`; unit tests `it_moves_only_while_it_is_on`,
  `every_state_has_a_picture_of_its_own_without_motion`). The look was replaced on 2026-12-27: QP26
- [x] QP12 Right-click menu with keyboard (by hand: arrows and Enter chose 12x and "Switch off", key 2 chose 6x, Esc
  closed it)
- [x] QP13 Chip per pass, live line with stage, checks met in the button's tooltip, one line when it ends or an error
  pauses it (by hand: "Quality pass 2 of 6 · Flow", "Quality pass finished: 12 of 12 passes, all 5 checks met."; tooltip
  looked at with the real pointer; full run `an_error_pauses_and_a_click_goes_on`). After your own Stop only the button
  says so
- [x] QP14 `/qp`, `/qp 6`, `/qp 12`, `/qp off`; `/qa` still works (by hand: `/qp 6`, `/qp off`, `/qa`; unit test
  `slash_qp_takes_a_number_or_off`)
- [x] QP15 Settings: passes per click, by itself after big tasks; old settings carry over (picture `settings-projects`;
  unit test `the_quality_pass_settings_carry_over_from_qa`)
- [x] QP16 One notification at the end instead of one per pass (unit test
  `a_quality_pass_tells_once_when_all_its_passes_are_done`; the Windows notification itself was not looked at)
- [x] QP17 Game gate follows QP (`the_qp_button_makes_the_gate_thorough`)

### Fast, and a better look (owner, 2026-12-27)

"Pressing QP button is slow sometimes. Make sure it is fast and does everything properly, and the animation is not
that good." The cause, found with the owner's own chats (up to 28,000 entries, 49 MB): the first press read the whole
chat with the database locked, and so did the end of every turn; the window needs that database to draw. In a test
with a chat like that the window waited 4.0 s, and four presses while something else had the database took 0.61 s.

- [x] QP24 The press changes the button at once, whatever else goes on; storing it and reading the chat follow in the
  background; the last of several quick presses wins; nothing is lost when Bhippi closes right after
  (`a_press_never_waits_for_the_store`: four presses in 1.74 ms, before 610 ms; `qp_fake` 23 passed, 2026-12-27)
- [x] QP25 Long reads of a chat keep nobody waiting: here, at the end of every turn, `/export`, going back, briefs
  (`a_long_chat_keeps_nobody_waiting`, 28,000 entries: a press 0.42 ms, the window's longest wait 18.9 ms, before 3.97 s)
- [x] QP26 The button of §3: pill, squares, press, walk, run, wave, check, bars; sharp at every display scale (all states
  looked at in pictures, dark and light, in one chat, split and grid; nine tests in `squares.rs`, two in `pixels.rs`)
- [x] QP27 Everything once more by hand with the demo agent: on, off and on again quickly, empty chat, while the agent
  works, right-click menu, keys, `/qp` (on, off and on within 180 ms ends as on and runs to 3/3; key 2 in the menu is 6x;
  `/qp 12` runs 2/12, `/qp off` stops; a message and a press while the agent works run to 3/3; in an empty chat the
  button is on at once and begins with the first answer)
- [x] QP28 Found by that: the tooltip came right after a press and covered the number and the squares. A pressed button
  keeps its tooltip to itself until the pointer comes again, everywhere in the app (pictures 0.9 s after a press and
  after coming back; `ActiveTooltip::Pressed` in our GPUI)

### Proof
- [x] QP18 Demo agent plays passes and reviews (`bhippi-fake-agent/src/quality.rs`); tests for every row of "What
  happens when" (the 21 full runs)
- [x] QP19 3x, 6x and 12x run through with the demo agent (`a_click_after…`, `every_provider_gets_its_passes` for
  Claude Code, Codex and ACP agents, `twelve_passes_get_three_fresh_reviews`)
- [x] QP20 The texts make a real result better (small trial, before and after). 2026-12-26: "a realistic wooden
  chair for a reading corner" by one Claude helper agent with Blender, 3x, with the exact messages of the engine
  (`cargo run -p bhippi-core --example qp_texts`, which reads each answer with the engine's own rules). Outside
  Bhippi, not through the button.

  | | Checks met | What got better |
  |---|---|---|
  | Before | no benchmark | A correct chair, plain studio picture |
  | Pass 1 | 5 of 8 | Finer grain with end grain, the seat pad no longer floats, 97,000 to 55,384 triangles |
  | Pass 2 | 8 of 8 | Pad rebuilt with stitches, piping and weave; wedged joints, pegs; 288 open edges to 0; 49,504 triangles |
  | Pass 3 | 10 of 11, three harder ones added | Own colour, roughness and normal maps, wear, sunlit corner; it says itself what is still open |

  Pictures: `docs/qp/chair-before-after.jpg`, `docs/qp/chair-close-before-after.jpg`. One trial of one kind of work:
  other kinds, 6x and 12x on real work and other providers are [unverified].
- [x] QP21 Screenshots looked at: every state, message box of a chat and shared one under the grid, empty chat, narrow, light and dark, motion off (2026-12-26: 18 pictures; what they showed is mended in `ui-fixes-plan.md` U38)
- [x] QP22 Guides: `USER-GUIDE.md`, `README.md`, `token-audit.md`, `chat-plan.md` §3.3a, `mac-plan.md`, `CODEMAP.md` (all say QP now; code map written again on 2026-12-27)
- [x] QP23 fmt, clippy, tests, smoke run (2026-12-27, merged with 0.1.43: clippy exit 0, 2,984 tests passed, 0 failed, 54 ignored, smoke exit 0)

## 7. How to test it all

Screens: `BHIPPI_SMOKE_SHOW=<mode>` with `BHIPPI_SMOKE_HOLD_MS`; add `BHIPPI_SMOKE_THEME=light` or `dark`,
`BHIPPI_SMOKE_STILL=1` for animation off, `BHIPPI_SMOKE_SIZE=860x640` for a small window. A picture:
`BHIPPI_SMOKE_DO="wait 1500; shot file.png"`.

| To see | Mode |
|---|---|
| Off | `chat-qp-off` |
| On, waiting, 3x | `chat-qp-waiting` (agent works), `chat-qp-empty` (nothing said yet) |
| Pass 3 of 6 at work | `chat-qp` |
| Fresh reviewer looks | `chat-qp-review` |
| Paused | `chat-qp-paused` |
| Finished, 6 of 6 | `chat-qp-done` |
| Right-click menu with 3x, 6x, 12x and off | `chat-qp-menu` |
| Narrow message box | `chat-qp-split`, `chat-qp-menu-split`, best also with a small window |
| Shared box under the dense grid | `mix-dense-qp`, `mix-dense-qp-menu` |
| Settings | `settings-projects` |

No screen shows a 12x run. Look at it in a chat with the demo agent: right-click QP, 12x, and check that a long
"10/12" fits. The real click, right-click, tooltip and keys are also tried there: the screens above are made up and
ignore clicks on QP.

| Tests | What they show |
|---|---|
| `cargo test -p bhippi-core --test qp_fake` | Whole runs with the demo agent: `a_click_after_a_finished_turn_runs_three_passes`, `on_while_the_agent_works_six_passes_follow_with_one_fresh_review`, `twelve_passes_get_three_fresh_reviews`, and every row of "What happens when" |
| `cargo test -p bhippi-core --lib qp::` | Rules, texts, reading the replies |
| `cargo test -p bhippi-protocol qp` | Message tags, old QA messages |
| `cargo test -p bhippi-ui qp` | Button words, tooltip, `/qp`, the squares in every state and their still form |
| `cargo test -p bhippi-ui composer` | What gives way in a narrow box |
| `cargo test -p bhippi the_quality_pass_settings_carry_over_from_qa` | Old settings |
| `cargo test -p bhippi-game qp_button` | The game gate |

## 8. Not part of this

- The Orchestrator bubble has no QP button (it talks, it makes nothing).
- The phone page names a pass ("Quality pass 2 of 6 · Detail") instead of showing its message; it has no QP
  button yet.
