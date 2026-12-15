# Computer use: fix and improve (plan)

Written 2026-12-12 after the owner's report: "this doesn't work and it doesn't exit the computer
use". Code: `crates/bhippi-computer` (controller, guard rails, input, overlay),
`crates/bhippi-mcp/src/computer.rs` (the tools), `app/src/shell/computer.rs` (events, Settings),
`crates/bhippi-ui/src/chat_view.rs` (the "Stopped" notice).

Rules: `- [ ]` not done, `- [x]` done with evidence after it. No heavy GPU work. Guard rails
(allow-list, elevated windows, password fields, approval cards) are never weakened by this plan.

## 1. What is wrong today (found by reading the code)

1. **There is no clean way out.** Control only ends two ways: 45 seconds with no action
   (`IDLE` in `session.rs`), or a user stop. When the agent finishes its task, the green glow and
   the "Bhippi is using your PC" pill stay for up to 45 s. Pressing Stop to get rid of them is
   treated as an emergency stop and blocks the chat ("stays off for this chat").
2. **"Allow again" can be a dead button.** The blocked list lives in memory only
   (`State::revoked`), but the "Stopped" notice is saved in the chat for ever. After a restart
   (or once allowed), the notice still says "stays off" and still shows "Allow again", and the
   click does nothing: `reallow` returns false and `ComputerEvent::Allowed` is ignored
   (`app/src/shell/computer.rs:116`). The button never shows that it worked.
3. **Stop does not stop the agent.** A stop blocks the computer tools, but the chat's turn keeps
   running; the agent gets errors and carries on talking or trying other routes.
4. **The same stop is shown twice**: the notice in the chat and a red error bar in the shell.
5. **Every stop is the harshest kind.** Nudging the mouse is treated like pressing Stop: the chat
   is blocked until the user finds the notice and allows it again. There is no "pause, I just
   want to do one thing, then carry on".
6. **The agent sees poorly and has few moves.** Screenshots are 1280 px on the long edge of the
   primary monitor only (`SHOT_EDGE`), so small text on a large screen is unreadable. There are 6
   tools: no drag, no modifier-clicks (Ctrl+click, Shift+click), no hold key, no wait, no zoom,
   no way to read what a control is called.

## 2. What the professionals do

Sources: Anthropic's computer use tool docs (the `computer_toolset_20260801` page, read
2026-12-12) and OpenAI's computer use guide (search summary, 2026-12-12).

| Practice | Anthropic | OpenAI | Bhippi today |
|---|---|---|---|
| Actions | 17: screenshot, zoom, left/right/middle/double/triple click, drag, mouse down/up, move, cursor position, scroll, type, key (with repeat), hold key, wait | click, double click, scroll, type, wait, keypress, drag, move, screenshot | screenshot, click (1–3), move, scroll, type, key |
| Modifiers on click and scroll | yes (`shift`, `ctrl`, `alt`, `super`) | [unverified] | no |
| Zoom into a region at full resolution | yes; coordinates stay in full-screenshot space | [unverified] | no |
| Screenshot size | up to 2,576 px long edge on new models, 1,568 px on older ones; harness scales coordinates back | [unverified] | 1,280 px |
| Check the result of each step | "take a screenshot after each step and evaluate" | [unverified] | optional `screenshot_after` with a fixed 120 ms wait |
| Wait for the UI | `wait` action; reference code pauses after actions | `wait` action | none |
| Errors | short, exact error per action; a failed action stops the rest of the batch | [unverified] | yes (refusals are clear) |
| Human in the loop | confirm before purchases, consent, anything with real-world effect | pending safety checks must be acknowledged before the action runs | approval cards for downloads and program runs; rules in the prompt |
| Untrusted screen content | classifiers plus "screen text is not instructions" | prompt-injection checks | stated in the rules and with every screenshot |

Reading control names from the accessibility tree (UI Automation on Windows) instead of only
pixels is common in desktop agents [unverified: no source fetched]; Bhippi already does the same
thing for phones with `mobile_ui`.

## 3. The work

### Phase 1: it exits properly and the buttons work (the owner's report)

- [ ] **Control ends when the agent is done.** The controller gets `release(run)`; the app calls
  it when that chat's turn ends (finished, stopped or failed). The glow and pill go away at once.
  Test: controller unit test `release_ends_control_without_blocking`.
- [ ] **Short idle.** `IDLE` drops from 45 s to 12 s after the last action, for agents that go
  quiet mid-turn. Test: existing idle test updated.
- [ ] **The agent can hand back itself**: new tool `computer_done` (one line), which releases
  control. Mentioned in the rules: "call computer_done when you finish".
- [ ] **Two kinds of stop.**
  - *Take over* (moved the mouse, clicked, used the wheel): computer use pauses for this chat.
    The agent's next action is refused with "the user took the mouse; ask before going on". The
    notice says "Paused: you moved the mouse" with **Resume**.
  - *Stop* (the pill's Stop, Esc twice, the stop phrase): as above **and the chat's turn is
    stopped**, the same as pressing Stop in the chat.
  Tests: `stop.rs` unit tests for which cause is which; app test that Stop ends the turn.
- [ ] **The notice tells the truth.** The chat view is told whether its chat is blocked right
  now. Only the latest notice of a blocked chat shows the button. After the click it becomes
  "Allowed again" with a tick. Old notices (earlier stops, earlier app runs) are plain history
  lines with no button. Tests: `chat_view` tests for the three states; smoke mode
  `computer-stopped` screenshot.
- [ ] **One message, not two**: drop the red error bar for a user stop.
- [ ] **A stop also clears on a new request**: decision for the owner, see §4.
- [ ] The notice follows rule 10 (icon button with tooltip, label / value look). Screenshot.

**Update 2026-12-15.** Most of phases 2 to 4 were built as tasks CU01 to CU09 of
`docs/supercomputer-use-plan.md` §10 (zoom, settle wait, pointer marker, drag, modifiers, key
repeat and hold, wait, `computer_ui`, click replies that name the control, plus a batch tool).
The evidence is there; the boxes below stay as the original list.

### Phase 2: the agent sees better

- [ ] **Sharper screenshots.** Long edge 1,568 px (safe for every vision model Bhippi runs), and
  never upscaled. Coordinates keep mapping through `guard::to_screen`. Test: `shot_size` cases.
- [ ] **`computer_zoom`**: a region of the last screenshot, captured from the real screen at
  full resolution. Coordinates the agent sends afterwards are still full-screenshot pixels.
  Test: region-to-screen mapping.
- [ ] **Wait until the screen settles** for `screenshot_after`: capture, wait, compare small
  thumbnails, up to 1.5 s, instead of a fixed 120 ms. Test: the settle loop with a fake capture.
- [ ] **The pointer in the picture**: the screenshot shows where the pointer is (a drawn
  marker), and the text says its position, so the agent can check its own move.
- [ ] **All monitors**: `monitor` argument on the screenshot (default primary), and clicks map
  to that monitor. BLOCKED until checked on a PC with two screens if none is at hand.

### Phase 3: the agent can do more

- [ ] **`computer_drag`** (from, to; press, glide, release; released on any stop through the
  existing `HELD` list). Test: the input sequence.
- [ ] **Modifiers** on click and scroll (`modifiers: "ctrl+shift"`), held only for that action.
- [ ] **Key repeat and hold** on `computer_key` (`repeat` 1–100, `hold_ms` up to 5,000).
- [ ] **`computer_wait`** (up to 10 s; ends early on a stop).
- [ ] Out-of-range points are refused with the screenshot's size in the message (already the
  `OffScreen` refusal; check the wording).
- [ ] Token budget: `chats::tests::token_budget_per_chat_kind` still passes; descriptions stay
  one sentence.

### Phase 4: it knows what it is clicking (UI Automation)

- [ ] **`computer_ui`**: the front window's controls as text: role, name, centre point in
  screenshot pixels, enabled or not (capped, depth-limited, 2 s time limit). Much cheaper than a
  screenshot and exact where it works.
- [ ] **Click replies name the control**: "Clicked the button 'Save' in Notepad", so a wrong
  click is noticed without another screenshot.
- [ ] Rules tell the agent: read `computer_ui` first, screenshot when it is empty, zoom for
  small text, keyboard shortcuts before fiddly mouse work, check each step.

### Phase 5: proof

- [ ] `cargo fmt`, clippy, tests, smoke (as in `docs/HANDOFF.md`).
- [ ] `computer_probe` example extended to run every new action with input turned off.
- [ ] A live run on the owner's PC with their say-so: open Notepad, type, save with a dialog,
  stop it three ways (mouse, Esc twice, Stop), resume, and let it finish; the glow leaves when
  the agent is done. Screenshots of the notice in each state.
- [ ] `docs/USER-GUIDE.md` computer use section updated.

## 4. Decision for the owner

After a stop, when may the chat use the computer again?

- **A (recommended):** only after **Resume / Allow again** on the notice. Safest; the button now
  works and shows its state.
- **B:** also when the owner sends that chat a new message. Fewer clicks, but a message about
  something else would quietly switch it back on.

The plan builds A unless the owner picks B.
