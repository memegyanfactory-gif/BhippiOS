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

| State | Looks like | A click |
|---|---|---|
| Off | ring mark, "QP" | on, 3x |
| Waiting | lit, "3x", the dot breathes slowly | off |
| Working | ring filled as far as it is, "2/3", the dot travels round | off (the running pass finishes) |
| Fresh reviewer looks | the same, the tooltip and the live line say so | off (the reviewer is stopped) |
| Paused | part of the ring, pause bars, "2/6", still | goes on from there |
| Done | full ring with a check, "3/3"; back to off with your next message | a new run |

Right-click: 3x, 6x, 12x with a few words each, and "Switch off" while it is on. Picking another number
during a run changes how many passes it has.

### What happens when

| Event | What QP does |
|---|---|
| Click in an empty chat | Waits; the passes start when the first request is done |
| Click while the agent works | On at once; the passes start when that turn ends |
| Click after a finished turn | Pass 1 starts right away on the last request |
| You send a message meanwhile | It goes first. Did it bring new work, the passes start again at 1 on both; was it a question or a remark, they go on |
| A queued message | The same: it goes first |
| Bhippi's own follow-ups (landing check, sub-chat results, `/compact`) | The passes wait for them and go on |
| The agent's sub-chats or subagents still work | The next pass waits for them |
| Stop during a pass | Paused; one click goes on with that pass. Stop during your own request: it stays on and waits for your next message |
| An error ends a pass | Paused, with the reason. Bhippi's own retries come first |
| A plan limit | Bhippi waits or changes account as always; the pass goes on after that |
| Another provider or model | The next pass goes there; each pass carries the goal and the open checks |
| Another chat in the pane, a reload | Nothing changes: the core runs the passes |
| Bhippi is closed | Paused at that pass; nothing starts by itself. One click goes on |
| `/clear`, going back to an earlier message | A running run ends; waiting stays on |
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
- `bhippi-ui/src/chat_view/qp.rs`: button, menu, chip, words of the live line. The button is a small view of
  its own with its own clock (like `status_line.rs`): no redraw of the transcript, no clock when it is off.
- The game's gate reads the same state ("Thorough while QP is on", engine plan §7.6).

## 6. Checklist

### Engine
- [ ] QP1 Shared types: pass numbers, tag old and new, state
- [ ] QP2 Rules: absorb a turn, what is next, ends early only with proof
- [ ] QP3 Texts and guides for all ten kinds; each message short
- [ ] QP4 Reading the reply: kind, benchmark, verdict; fallback when the agent ignores the format
- [ ] QP5 The core runs it: turn ends, landing check first, queued and own messages first
- [ ] QP6 Stop, error, limit, restart, `/clear`, rewind, archive, delete
- [ ] QP7 Fresh reviewer for 6x and 12x: read-only by instruction, never waits for the user, time limit, archived after
- [ ] QP8 By itself after big tasks (the old setting), also for chats on no screen
- [ ] QP9 In a sub-chat: the result goes to its parent after the last pass, not after each one

### In the app
- [ ] QP10 Button: every state of §3, always there, small form when narrow
- [ ] QP11 Animation in its own small view; still with motion off; no work when off
- [ ] QP12 Right-click menu with keyboard
- [ ] QP13 Chip per pass, live line with stage and checks met, one line when it ends or pauses
- [ ] QP14 `/qp`, `/qp 6`, `/qp 12`, `/qp off`; `/qa` still works
- [ ] QP15 Settings: passes per click, by itself after big tasks; old settings carry over
- [ ] QP16 One notification at the end instead of one per pass
- [ ] QP17 Game gate follows QP

### Proof
- [ ] QP18 Demo agent plays passes and reviews; tests for every row of "What happens when"
- [ ] QP19 3x, 6x and 12x run through with the demo agent
- [ ] QP20 The texts make a real result better (small trial, before and after)
- [ ] QP21 Screenshots looked at: every state, message box of a chat and shared one under the grid, empty chat, narrow, light and dark, motion off
- [ ] QP22 Guides: `USER-GUIDE.md`, `README.md`, `token-audit.md`, `chat-plan.md` §3.3a, `mac-plan.md`, `CODEMAP.md`
- [ ] QP23 fmt, clippy, tests, smoke run

## 7. Not part of this

- The Orchestrator bubble has no QP button (it talks, it makes nothing).
- The phone page shows a pass as the plain message it is.
