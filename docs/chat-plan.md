# Chat plan: behave like Claude's own app

Written 2026-11-28 from (a) two live probes of the installed Claude Code CLI in
stream-json mode and (b) Anthropic's Claude Code / Agent SDK docs. Goal: a chat in
Bhippi should feel like the Claude desktop app's Code tab: you can talk to Claude
while it works, you always see what it is doing in one live line, finished work
folds into a short summary, plans and task lists are first-class.

## 1. What Claude actually does (facts this plan rests on)

Verified live (claude-code 2.1.332, Haiku, stream-json in and out):

- **Mid-turn messages work.** A second `{"type":"user",...}` written to stdin while a
  Bash tool ran was read in the *same* turn after the tool finished: one `result`,
  `num_turns: 2`, and the reply followed the new instruction.
- **Live activity label:** `system/task_summary {"detail": "Pinging localhost 8 times"}`
  while a step runs; `{"detail": null}` clears it.
- **Turn summary:** `system/post_turn_summary {"status_category": "completed",
  "status_detail": "ping to 127.0.0.1: 8/8 received, 0% loss", "needs_action": ""}`.
- **Request in flight:** `system/status {"status": "requesting"}` (also `"compacting"`).
- **Thinking progress:** `system/thinking_tokens {"estimated_tokens": 207}`.
- **Step lifecycle:** `system/task_started {task_id, tool_use_id, description,
  task_type: "local_bash", is_backgrounded}` and `system/task_notification {task_id,
  tool_use_id, status: completed|failed|stopped, summary, output_file}`.
- Bash `tool_use` input carries a human `description` ("Ping localhost 8 times").

From the docs (code.claude.com/docs/en/…):

- **Message priority** (`SDKUserMessage.priority`, agent-sdk/typescript): `next`
  (default) = read in the same turn as soon as running tool calls finish, else starts
  the next turn; `later` = held until the turn ends; `now` = background what can be
  backgrounded or interrupt, then read it. `uuid` on a message is matched by the
  result's `user_message_uuids`.
- **`--replay-user-messages`** echoes stdin user messages back on stdout: the moment
  Claude picked a message up.
- **Interactive UI** (interactive-mode, "Queue messages while Claude works"): Enter
  while working queues the message, shown grey until Claude starts on it; it reaches
  Claude within the turn after the current tool calls. `Ctrl+Enter` = send now.
  `Esc` interrupts the turn and keeps what was queued (sent right away). `Up` from the
  first line pulls queued messages back into the input.
- **Interrupt** keeps the session; the response ends with `error_during_execution`.
  The `interrupt` answer lists `still_queued`: messages sent mid-turn that survive it and
  run right after as a turn of their own (from the schema embedded in the 2.1.33x binary;
  a message just taken in is put back when it was sent with
  `requeue_if_interrupted_within_ms`, which Bhippi sets).
- **Bypass:** "You can't enter `bypassPermissions` from a session you started without
  it enabled" → launch with `--allow-dangerously-skip-permissions` once the user opted in
  (done in 6e698c4).
- **Task list:** TodoWrite `{todos:[{content, status: pending|in_progress|completed,
  activeForm}]}`; newer models use TaskCreate/TaskUpdate/TaskList and the list is off on
  newer models unless `CLAUDE_CODE_ENABLE_TODO_TOOLS=1`.
- **Plan mode:** Claude explores read-only and ends with `ExitPlanMode` (needs
  permission); Claude's UI offers "Yes, and use auto mode" / "Yes, manually approve
  edits" / "No, keep planning", switching the session's mode accordingly.
- Other events worth showing: `system/compact_boundary`, `system/api_retry {attempt,
  max_retries, retry_delay_ms}`, `result.permission_denials`, subagent messages carry
  `parent_tool_use_id`.

## 2. What Bhippi does wrong today

1. Steps render as bare `>` rows with no label; thinking as "Thought for 1s" rows; big
   empty gaps between short sentences.
2. A message typed while Claude works becomes a chip "After this turn" and waits for
   the turn to end.
3. The live state is a separate footer ("Editing hook.rs", timer) instead of a line in
   the turn.
4. Background tasks show the full raw command (dozens of lines).
5. Switching a running chat to Bypass failed (fixed in 6e698c4).
6. Plans and task lists are not shown as cards.

## 3. The design

### 3.1 A turn

```
[user bubble]
Assistant prose (streams in).
⟳ Pinging localhost 8 times · 6s ›          ← running: live label + elapsed
Assistant prose…
✓ ping to 127.0.0.1: 8/8 received · 3 steps ›  ← done: post_turn_summary + count
```

- **Activity line** per run of consecutive steps between prose blocks. Running: spinner,
  `task_summary.detail` (fallback: label of the newest step), live elapsed, a muted
  "Thinking · 207 tokens" while `thinking_tokens` arrive, "Retrying (2/10)…" on
  `api_retry`, "Compacting…" on `status: compacting`. Done: muted one-liner from
  `post_turn_summary.status_detail` (last group of the turn) or counts
  ("Ran 2 commands, read 3 files, edited hook.rs").
- **Expanded**: one row per step: icon + label (`step_label`), right-aligned duration and
  `+12 −3` for edits; a row expands to its input/output (capped, "Show more", Copy).
- **`step_label(tool_use)`** always yields text: Bash → `description` else first command
  line; Read/Edit/Write → file name (path in tooltip); Grep/Glob → `pattern`; WebFetch →
  host; WebSearch → query; Agent/Task → `description`; AskUserQuestion → "Asked you";
  ExitPlanMode → "Plan ready"; `mcp__server__tool` → "server · tool"; else the tool name.
- **Thinking** folds into the activity line; never a row of its own unless expanded.
- **No empty rows**: an item with nothing to show is not rendered.

### 3.2 Talking while Claude works

- Enter while running sends immediately (priority `next`) with a `uuid`; the message
  appears in the transcript at once, greyed with "Waiting for Claude to read this", and
  turns normal when the replayed echo (`--replay-user-messages`) or
  `result.user_message_uuids` shows Claude took it.
- Pending messages have **Send now** (priority `now`) and **×** (retract, only before
  pickup); `Up` in an empty composer pulls the last pending one back for editing.
- `Ctrl+Enter` = send now. `Esc` = interrupt the turn; pending messages go out right after.
- Agents without mid-turn input (ACP) keep today's queue and say "Sends after this turn".

### 3.3 Plans and task lists

- **Task list card** for TodoWrite and TaskCreate/TaskUpdate: circles (pending), spinner
  (in progress, label = `activeForm`), check (done, muted); collapses to "3 of 7 done"
  when the turn ends. Bhippi sets `CLAUDE_CODE_ENABLE_TODO_TOOLS=1` so newer models keep
  a list.
- **Plan card** for `ExitPlanMode`: the plan as markdown with three buttons mirroring
  Claude: *Yes, auto mode* / *Yes, approve edits manually* / *Keep planning* (answers the
  permission request and sets the chat's mode).

### 3.3a Auto plans and QA passes (done 2026-11-28)

- **Agents plan by themselves.** With Settings › Projects › "Agents plan multi-step work
  as a task list" on (default), sessions start with `bhippi_protocol::PLAN_GUIDANCE`
  ("for requests with more than one step, keep a task list with your task tools …: one
  task in progress at a time, each marked done as soon as it is"; kept short, see
  `docs/token-audit.md`): Claude gets it as `--append-system-prompt`
  (every launch, resumes too); ACP agents get it once as a `<bhippi-instructions>` text
  block ahead of a new session's first prompt (ACP has no system prompt field); Codex is
  left alone (its `update_plan` tool is native and already maps to `PlanUpdate`). The core
  reads the setting (`chats.plan_tasks`) in `start_session` → `StartOptions::instructions`.
- **Task card** (`chat_view/plan_card.rs`): dashed ring = pending, spinner + `activeForm` =
  in progress (text colour), check = done (muted). Subagents (`TaskStarted` kind Agent) are
  tied to the task in progress when they start (`Transcript::subagents_working_on`), shown
  as "N subagents working" under that row while they run. While the turn runs, the newest
  list is pinned between the transcript and the live line (click folds it to the current
  task; at most six rows around the current one) and left out of the transcript; when the
  turn ends it is a transcript row folded to "Tasks · 5 of 5 done ›" (the task list no
  longer folds away into "Worked for …").
- **QA button** (`chat_view/qa.rs`, composer right side): N passes (Settings: 1–3, default
  2), each a normal user message starting `[QA pass i of N]` (drawn as a chip) that quotes
  the last request and asks for review → fix → re-run checks → a last line "No issues
  found" / "Fixed: …". Next pass on turn end; stops early on "No issues found", an error or
  interrupt, a message of the user's own, or Stop QA. Optional auto-run after a turn that
  edited files and took ≥ 2 min (`chats.auto_qa`, off). The fake agent answers QA prompts
  (pass 1 "Fixed: …" unless the text says `clean`, later passes "No issues found") and has a
  `subagent` scenario (TodoWrite, an Agent call, TodoWrite all done).
- Smoke modes: `chat-plan-live`, `chat-qa`.

### 3.4 Motion and polish

- New blocks fade/slide in (120–180 ms); spinner animates; streaming text never jumps the
  scroll; respects Windows' animation-effects-off.
- Claude-like rhythm: 14–15 px body, consistent block spacing, code blocks with language
  and Copy, inline code chips.
- Background tasks (Session pane): one row per task (status, label, elapsed, stop);
  click expands the full command and output.

## 4. Work items and owners

| # | Item | Where | Owner |
|---|---|---|---|
| 1 | Map `task_summary`, `post_turn_summary`, `status`, `thinking_tokens`, `task_started`, `task_notification`, `api_retry`, `compact_boundary` to protocol events (tests with the exact JSON above) | bhippi-adapters/claude, bhippi-protocol | chat helper |
| 2 | `step_label` + activity line + expandable steps; no empty rows | bhippi-ui chat_view | chat helper |
| 3 | Mid-turn send with uuid + `--replay-user-messages`; pending state; Send now / retract / Up / Ctrl+Enter / Esc | adapters, core, chat_view/queue | chat helper |
| 4 | Task list card (TodoWrite + Task tools), `CLAUDE_CODE_ENABLE_TODO_TOOLS=1` | adapters, chat_view | chat helper |
| 5 | Plan card for ExitPlanMode with the three choices | adapters, chat_view | done (plan in the `can_use_tool` input's `plan`, filled in by the CLI with `planFilePath`; a go-ahead answers with a `setMode` permission update) |
| 6 | Motion + typography pass, smoke demo modes + screenshots | chat_view | chat helper |
| 7 | Compact background-task rows | app tasks_pane | UI helper |
| 8 | Bypass switch | adapters/claude | done (6e698c4) |
| 9 | Codex: map its steer/interrupt to the same pending/Send now UI | adapters/codex | after 3 |
| 10 | Agents plan by themselves; live pinned task card with subagent lines; QA button | protocol, core, adapters, chat_view/plan_card + qa | done (§3.3a) |

## 5. Done when

- A real Claude Code chat shows no bare `>` rows; every step has a label.
- Typing while Claude works reaches it in the same turn, visibly picked up.
- The running line shows Claude's own live label and elapsed time; finished turns fold
  to one line.
- Task lists and plans render as cards.
- fmt, clippy, all tests and `--smoke` pass; screenshots of each demo mode reviewed.

## 6. Files in the chat

Added 2026-11-28 after the user's report: a to-do list the agent wrote showed up
whole in the chat; in Claude's apps you click the file and it opens at the side.

### What Claude does (researched 2026-11-28)

Confirmed from Anthropic's docs:

- **Claude Code desktop** ([code.claude.com/docs/en/desktop](https://code.claude.com/docs/en/desktop)):
  normal view folds tool calls into summaries (Verbose shows every call). Edit
  counts such as `+12 -1` show in the **Changes** card of the session panel;
  clicking them (or Changes in the side panel or top bar) opens the **diff view**:
  file by file, comment on a line with `+`, pop the pane out and dock it back.
  Clicking a file path in the chat **opens the file**. HTML, PDF and video files
  open in the Browser pane. The file pane can edit local files; it is view-only in
  cloud, SSH and WSL sessions. Right-clicking a path (in the chat, the diff or the
  file pane) offers Attach as context, **Open in** (VS Code, Cursor, Zed), **Show in
  Explorer/Finder** and **Copy** (absolute path, relative path or file name).
- **VS Code extension** ([code.claude.com/docs/en/vs-code](https://code.claude.com/docs/en/vs-code)):
  in manual mode an edit is a side-by-side diff with Accept / Reject per change.
  Files Claude sends make one grouped row ("Sent report.md, chart.png"); clicking a
  name opens it in the editor.
- **claude.ai** ([Create and edit files](https://support.claude.com/en/articles/12111783-create-and-edit-files-with-claude),
  [What are artifacts](https://support.claude.com/en/articles/9487310-what-are-artifacts-and-how-do-i-use-them)):
  an artifact opens in its own panel beside the chat, with view-code, copy and
  download controls (Export on the newer kinds). Created files can be downloaded
  or saved to Google Drive, several per chat, for the whole conversation.
- **Nowhere** is a whole file put in the chat itself: a file goes to a panel, a
  diff or a download.

Not confirmed (no source describes it; taken from how the apps look, and treated
as Bhippi's own design): the exact card in the transcript (a type icon, the name,
"Created" or `+N −M`), the Preview/Source switch for markdown, and the "show the
whole file" toggle in the diff.

### What Bhippi does now

- **File cards** (`bhippi-ui/src/file_cards.rs` builds them,
  `chat_view/file_cards.rs` draws them). Once a turn ends, a card per file it
  touched follows its last item: type icon on a tile, the name, the folder (muted,
  relative to the chat's folder or worktree), "Created", "Deleted" or `+12 −3`,
  and an arrow on hover. Two or more files share one box headed "3 files changed"
  with the summed counts. Built from Claude Code's Write / Edit / MultiEdit /
  NotebookEdit input, Codex's `fileChange` (paths as input, `path\ndiff` per file
  as output) and ACP diffs, plus the `FileChanged` event after each tool. That
  event is kept in the transcript by tool call, and decides Created vs Edited.
  A file written and then edited in the same turn stays "Created", with the
  counts summed.
- **No file text in the chat.** An edit step's row opens the file instead of
  expanding (a step that changed several files expands into their cards; a failed
  one still shows its error). A permission request to edit or write a file shows
  the file's card instead of the raw JSON with the whole content.
- **Side view** (`app/src/workspace/file_view.rs`). It is a column at the right
  of the working surface and takes the right card column's place while open.
  - Header: icon, name, folder, a dot for unsaved edits, then Copy path, Open in
    editor (the Files panel), Open folder (Explorer, the file selected) and ×.
  - Modes, as a segmented control: **Changes** (edits; git's uncommitted diff
    with line numbers, else the turn's own changed lines), **Preview** (markdown
    rendered; images), **Source** / **File** (the code editor, colours included;
    Ctrl+S saves with the file's own line endings and encoding).
  - "Show whole file" unfolds the diff; long unchanged runs fold, and a click
    opens one.
  - Footer: language, lines, line ending, encoding.
  - A missing file says "File not found" in the view, never as a toast.
  - Opening a file that is already open shows its view again (up to 8 are kept,
    and unsaved ones are never dropped). × asks Save / Discard for unsaved edits.
  - A new `FileChanged` for an open file reloads it, unless it has unsaved edits.
  - Drag the left edge to resize. The width is remembered (setting
    `file_view_width`).
- Paths resolve against the chat's working folder (its worktree when it has one;
  the Orchestrator's folder for its chat). Split panes use the same side view.
  The Orchestrator bubble opens it in the main window.
- Smoke modes: `chat-file-cards`, `chat-file-view`, `chat-file-view-diff`.

---

# Phase 2: message actions and full parity

Written 2026-11-28. Reference: the user's screenshot of Claude's desktop app (Code tab):
hovering a sent message shows a small row under the bubble, right-aligned:
`2 minutes ago` (muted) · Fork (branch icon) · Rewind (circular arrow) · Edit (pencil) ·
Copy. The user has asked for this many times; this phase builds it and every other chat
behaviour Claude's app has that Bhippi still lacks.

## 6. Research: what Claude Code and Codex expose (with sources)

### 6.1 Verified live against the installed CLI (claude-code 2.1.332, Haiku, stream-json)

Probe scripts drove `claude -p --input-format stream-json --output-format stream-json
--verbose --replay-user-messages` with `CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING=true`
in a scratch folder (two turns: create `a.txt` = "one", then overwrite it with "two").

- **Our `uuid` is the message's id inside Claude.** A user message sent with
  `"uuid": U` is echoed back with that uuid, and every control below accepts `U`.
- **`rewind_files`** control request `{subtype:"rewind_files", user_message_id, dry_run?}`
  (schema embedded in the binary: "Rewinds file changes made since a specific user
  message"). The dry run answered `{canRewind:true, filesChanged:[…a.txt], insertions:1,
  deletions:1}`; the real call `{canRewind:true, skippedLinks:0}`, and `a.txt` was back to
  "one". Without the env var (or for an unknown id): `{canRewind:false, error:"No file
  checkpoint found for this message."}`. In `-p` mode checkpointing is on only with
  `CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING` (the binary's checkpoint gate; the Agent
  SDK sets it for `enableFileCheckpointing: true`).
- **`rewind_conversation`** control request `{subtype:"rewind_conversation",
  target_message_uuid}` answered `{rewound:true, targetMessageUuid, prefillText:"<the
  message's text>", precedingAssistantUuid}`. It drops the target message and everything
  after it: the next question "list every word I asked you to put into a.txt" got
  **"one"** (before the rewind: "one, two"). Unknown target: `{rewound:false,
  reason:"target_not_found"}`. Not in the public docs; found in the binary (Claude's own
  remote/desktop bridge sends it) and confirmed by the probe.
- **Both survive a restart.** A new process with `--resume <id>` could still
  `rewind_files` and `rewind_conversation` to a message from the earlier process, and a
  third `--resume` remembered only "one".
- **Fork:** `--resume <id> --fork-session --session-id <new>` starts a copy under the id
  we choose (its init reported `<new>`); the copy keeps the message uuids, so
  `rewind_conversation` works inside it; the original stayed intact ("one, two").
- **`fork_conversation`** control request exists but answers `{forked:false,
  error:"unsupported"}` outside Claude's remote-control server: not usable.
- `--resume-session-at <message id>` (hidden flag: "only messages up to and including the
  chain entry with <message.id>") exists; not needed since the two controls above work.

### 6.2 From the docs

- Checkpointing (code.claude.com/docs/en/checkpointing): a checkpoint before every
  prompt that starts a turn; `Esc Esc` (empty input) or `/rewind` opens the menu with
  **Restore code and conversation · Restore conversation · Restore code · Summarize from
  here · Summarize up to here · Never mind**; the code options show only when that
  checkpoint has file changes; after restoring the conversation the original prompt is put
  back into the input "so you can re-send or edit it"; messages sent mid-turn have no
  checkpoint ("No code restore"); Bash-only changes and external edits are not tracked;
  checkpoints are saved with the session (resume keeps them) for about 30 days.
- Sessions (code.claude.com/docs/en/sessions): `/branch` and `--fork-session` copy the
  conversation into a new session id and leave the original intact.
- Desktop (code.claude.com/docs/en/desktop): Enter sends; typing while Claude works sends
  a correction it reads after the current action; Esc stops; files attach with `+` or
  drag and drop; file paths in the chat open on click; Ctrl+O cycles transcript views; a
  context card shows a percentage. The docs do **not** describe the hover row, its
  timestamps or what Fork includes: those come from the user's screenshot (unconfirmed
  details are marked as choices below).
- Agent SDK (code.claude.com/docs/en/agent-sdk): `enableFileCheckpointing` +
  `rewindFiles(userMessageId)`, `forkSession`, `resume` / `resumeSessionAt`; user messages
  carry a `uuid`; `--replay-user-messages` echoes them.

### 6.3 Codex (codex-cli 0.172.0, `codex app-server generate-json-schema`)

- `thread/fork {threadId, lastTurnId?}`: "turns after `last_turn_id` are omitted from the
  fork".
- `thread/revert {threadId, beforeTurnId}`: "Replace a paginated thread's durable history
  with the prefix before one turn. This only changes persisted conversation history. It
  does not revert local file changes."
- Not tried live (Codex is not signed in on this PC), and Bhippi's Codex adapter keeps no
  message → turn id map yet. **Unconfirmed**; Codex uses the fallbacks below until it is
  wired and tried.

### 6.4 ACP agents (Gemini, Grok, Kimi, OpenCode…)

ACP has no rewind or fork; `session/load` only resumes. Fallbacks only.

## 7. Inventory: Claude's app vs Bhippi (before this phase)

| # | Behaviour in Claude's app | Bhippi before | Plan |
|---|---|---|---|
| 1 | Hover row under a user message: relative time, Fork, Rewind, Edit, Copy | missing | build (§8.1) |
| 2 | Relative time that updates; exact time on hover | missing (only time dividers after 5 min gaps) | build |
| 3 | Copy a message ("Copied" feedback) | missing (only code blocks have Copy) | build |
| 4 | Edit a sent message inline; Enter resends from there | missing | build (§8.4) |
| 5 | Rewind: restore conversation / code / both, showing what changes, with a confirm | missing | build (§8.2, §8.3) |
| 6 | Fork to a new chat from a message | missing (only Hand off with a brief) | build (§8.5) |
| 7 | Assistant reply actions: Copy (markdown), Retry, time | missing | build (§8.6) |
| 8 | Retry the last response | partial (the error banner's "Retry" resends the last text as a new message) | real retry |
| 9 | Esc Esc with an empty composer opens rewind | missing | build |
| 10 | Up in an empty composer edits the last message | missing | build |
| 11 | "Interrupted" after Stop | missing (the turn just ends) | build |
| 12 | Compaction notice ("Conversation compacted") | missing (only a live "Compacting" line) | build |
| 13 | Scroll-to-bottom button when scrolled up, "New messages" | missing | build |
| 14 | Long user message collapses with "Show more" | missing | build |
| 15 | Images and files shown with the sent message | done (chips with thumbnails) | keep |
| 16 | Links open on click; code blocks with Copy | done | keep |
| 17 | Select and copy any text in the transcript | missing (transcript text is not selectable) | not this phase: needs a selectable text element; the Copy buttons cover whole messages |
| 18 | Find in chat (Ctrl+F) | missing | build a simple find bar (§8.9) |
| 19 | Jump between turns | missing | build (Alt+Up / Alt+Down) |
| 20 | Context-usage indicator | done (usage ring + popover with context use) | keep |
| 21 | Error state with retry | partial (banner; retry resends) | Retry regenerates (§8.6) |
| 22 | Empty state | done (home screen) | keep |
| 23 | Messages sent mid-turn, queue, steer | done (Phase 1) | keep |
| 24 | Transcript view modes (Ctrl+O normal / verbose) | partial (expand all) | not this phase |
| 25 | Summarize from here / up to here | missing | not this phase (needs a compaction control) |

## 8. Design

### 8.1 The hover row (user messages)

- Under the bubble, right-aligned, 26 px tall, a few px below it: `2 minutes ago` in the
  meta size and faint colour, then four 26 px icon buttons (15 px line icons, muted,
  `bg_hover` on hover, a tooltip each): **Fork** (git-fork icon), **Rewind**
  (counter-clockwise arrow), **Edit** (pencil), **Copy** (two squares; becomes a check
  and says "Copied" for 1.5 s).
- Hidden until the message is hovered; stays while its menu is open or "Copied" shows.
  Messages still waiting to be read, handoff briefs and empty messages get no row.
- Time: "just now" (< 45 s), "1 minute ago", "N minutes ago", "1 hour ago", "N hours ago",
  "yesterday", "N days ago", then the date; redrawn every 30 s while shown. The tooltip
  is the exact local time ("Fri 28 Nov 2026, 21:43"). The time is the stored event time
  (`events.ts`) or, live, when the echo arrived.
- While a turn runs, Rewind, Edit and Fork are disabled ("Stop the turn first"); Copy
  always works.

### 8.2 Rewind menu

Rewind opens a small menu under the button:

- **Restore conversation**: forget this message and everything after it; files stay.
- **Restore code**: put files back as they were before this message (disabled, with the
  reason, when there is no checkpoint: a message sent mid-turn, no git, a folder too
  large to snapshot).
- **Restore both**.

Choosing one opens a confirm dialog that says exactly what will change: how many
messages go, and for code the list of files with `+N −M` (created files "will be
deleted", deleted files "will be restored"), plus "Your current files are saved first:
Undo puts them back." Buttons: *Restore* and *Cancel*; Esc cancels. After restoring the
conversation the message's text goes back into the composer (as in Claude), attachments
included.

### 8.3 Code checkpoints (Bhippi's own, every agent)

Claude's native `rewind_files` works (§6.1), but only for Claude, only for files its edit
tools touched, and only through a live session. Bhippi takes its own snapshots so every
agent gets the same, Bash changes included, and the preview needs no session:

- A **shadow git repository** per working folder under Bhippi's data folder
  (`checkpoints/<hash of folder>.git`), used as `--git-dir <shadow> --work-tree
  <folder>`. The user's repository, index, branches and stash are never touched; the
  folder's `.gitignore` rules apply; `.git` folders are never included.
- **Snapshot** before every message that starts a turn: `add -A` into the shadow index,
  `write-tree`, `commit-tree`, kept as `refs/bhippi/<chat>/<message id>`. Taken in the
  chat's actor before the message reaches the agent. A failure (no git on PATH, too slow,
  a folder over 20 000 files) only means "no code restore" for that message, never a
  failed send.
- **Preview**: the files that differ between the checkpoint and a snapshot of now, with
  line counts.
- **Restore**: first a **safety snapshot** of the current state
  (`refs/bhippi/<chat>/undo/<time>`), then each differing file gets its checkpoint content
  and files that did not exist at the checkpoint are deleted. Nothing is lost: **Undo**
  puts the safety snapshot back the same way. Never while a turn runs.
- Tests: round trip; edits the user made after the checkpoint come back with Undo;
  untracked new files are deleted by Restore and recreated by Undo; ignored files are
  never touched; the user's own `HEAD`, index and stash are unchanged.
- **Half made or damaged** (2026-12-27): `git init` is never stopped halfway, not by Stop
  and not by the 20 s limit, and what a power cut leaves (no `objects` or `refs`, a lock
  nobody frees, a blank `HEAD`, config or index) is mended before the repository is used;
  snapshots that are there stay. Before, git refused such a folder at every later message
  ("not a git repository", "could not lock config file", "index file smaller than
  expected"), and a second `git init` did not help. A file that a restore could not save
  first (`.gitignore` leaves it out by now, and git lost sight of it with the index) is left
  as it is and named. Tests: `checkpoints::tests::a_repository_left_half_made_is_completed`,
  `a_power_cut_ends_no_checkpoints`, `stop_never_leaves_a_repository_half_made`,
  `a_whole_repository_is_left_as_it_is`, `stop_during_the_update_costs_no_checkpoint`,
  `a_file_that_cannot_be_saved_first_is_left_as_it_is`.
  `a_checkpoint_that_takes_too_long_is_given_up_and_the_chat_says_so` failed 10 of 100 times
  on a busy PC before, 0 of 200 after.
- **Not done**: what git has just stored can be blank after a power cut too, because git does not
  wait until it is on the disk; later checkpoints go on using it, and Restore code then
  names that file as one it could not put back. Git can be told to wait (`core.fsync`,
  `core.fsyncMethod=batch`); what that costs is not measured. Not seen so far: none of
  28,059 stored files of the owner's PC was blank (2026-12-27).

### 8.4 Conversation rewind and Edit

- `Core::rewind(target, message_id, scope)` → a chat actor command (refused while a turn
  runs). The conversation part:
  - **Claude**: start the session if needed (resume), send `rewind_conversation` with the
    message id (Bhippi now sends every message's id as Claude's `uuid`). The adapter
    answers `AgentEvent::ConversationRewound { message_id, error }`.
  - **Codex / ACP / a failed native rewind**: forget the native session id; the next
    message starts a fresh session whose first message carries the earlier conversation
    (the existing `earlier_conversation_message`), built only from what is still visible.
  - Either way the core records `ConversationRewound { message_id }`; folding the log
    drops that message and everything after it up to the marker
    (`bhippi_protocol::visible_events`): history stays in the store but is no longer shown
    or sent.
- **Edit**: the bubble becomes a text box with the message (Esc cancels, Enter resends,
  Shift+Enter is a new line). Resend = conversation rewind to before the message + send
  the new text (attachments kept). Code is not touched (the Rewind menu restores code).
- Esc Esc on an empty composer with no turn running opens the Rewind menu of the last
  message; Up on an empty composer starts editing the last message.

### 8.5 Fork

- Fork makes a new chat in the same project with the same agent, model and mode, holding
  the conversation **up to and including that message's turn** (the screenshot does not
  say which; this reading is "go another way from here", a choice), and opens it.
- The new chat's log gets a copy of the visible events of those turns.
- **Claude**: its first session starts with `--resume <original> --fork-session
  --session-id <new>`, then, when later turns exist, `rewind_conversation` to the first
  message after the fork point (both verified).
- **Others**: the new chat starts fresh; its first message carries the earlier
  conversation (as after an agent switch).
- A worktree chat's fork shares the worktree folder (files are not copied).

### 8.6 Assistant replies

Under the last reply of each finished turn, on hover: time, **Copy** (the turn's reply text
as markdown) and, on the newest turn, **Retry** (rewind the conversation to before the
turn's message and send the same message again, files included). The error banner's
Retry uses the same path.

### 8.7 Notices

- **Interrupted**: the core records `TurnInterrupted` when the user stops a running turn;
  that turn shows a muted "Interrupted" line.
- **Conversation compacted**: Claude's `system/compact_boundary` becomes
  `AgentEvent::Compacted`; a muted divider row "Conversation compacted".

### 8.8 Scrolling

- A round "↓" button above the composer when the view is scrolled up, labelled "New
  messages" when something arrived since; a click scrolls down and follows again.
- Alt+Up / Alt+Down jump to the previous / next user message.
- User messages longer than 12 lines show 12 with "Show more" / "Show less".

### 8.9 Find in chat

Ctrl+F opens a one-line find bar at the top of the transcript: matches in user messages
and replies, "3 of 12", Enter / Shift+Enter for next / previous (scrolls it into view),
Esc closes.

### 8.10 Per-agent summary

| Action | Claude | Codex | ACP agents |
|---|---|---|---|
| Restore code | Bhippi checkpoint | Bhippi checkpoint | Bhippi checkpoint |
| Restore conversation / Edit / Retry | native `rewind_conversation` | fresh session + summary (`thread/revert` later) | fresh session + summary |
| Fork | `--fork-session` + `rewind_conversation` | fresh + summary (`thread/fork` later) | fresh + summary |

## 9. Work items (this phase)

| # | Item | Where |
|---|---|---|
| 1 | Message ids as Claude `uuid`; checkpoint env; `rewind_conversation`; fork start | adapters/claude, protocol |
| 2 | `ConversationRewound`, `TurnInterrupted`, `Compacted` events; `visible_events` | protocol |
| 3 | Checkpoints (shadow repo), preview, restore, undo | core `checkpoints.rs` |
| 4 | Rewind / edit / retry / fork in the chat actor and `Core` | core `rewind.rs`, lib.rs |
| 5 | Hover rows, rewind menu, confirm, inline edit, copy, times | ui `chat_view/message_actions.rs` |
| 6 | Interrupted / compacted notices, scroll button, Show more, turn jumps, find bar | ui |
| 7 | Fake agent: `rewind_conversation`, `--fork-session`; tests | fake-agent, adapter and core tests |
| 8 | Smoke modes for the hover row, rewind menu, editing, assistant actions; screenshots | app/smoke.rs |
| 9 | USER-GUIDE | docs |

## 10. Status (2026-11-28, end of this phase)

Built: items 1–19 and 21 of the inventory (hover row with live relative time and exact
tooltip, Fork, Rewind menu + confirm with file preview, inline Edit, Copy with
"Copied", reply Copy/Retry/time, banner Retry now regenerates, Esc Esc, Up to edit,
Interrupted and Conversation compacted notices, scroll-to-bottom with "New messages",
Show more, Alt+Up/Down, Ctrl+F find bar), Bhippi's code checkpoints with Undo, Claude's
native `rewind_conversation` and `--fork-session`, the summary fallback for other agents.
Smoke modes: `message-actions`, `rewind-menu`, `rewind-confirm`, `edit-message`,
`reply-actions`.

Not done: selectable transcript text (17), transcript view modes (24), Summarize from
here / up to here (25), Codex `thread/revert` / `thread/fork` (needs a message → turn id
map and a signed-in Codex to try; Codex uses the fallback), find-bar highlighting inside
the text (the matching message is outlined instead). Not tried against the real CLI
through Bhippi's UI yet (the controls were verified by the probes in §6.1 and against the
fake agent).

---

# Phase 3: slash commands and `@` references

Written 2026-11-29 after the user's report: "In chat there are no commands, no slash
commands like /clear … if I type @ and add a reference to a folder, it should understand."

## 11. Research (with sources)

### 11.1 Verified live against the installed CLI (claude-code 2.1.332, Haiku, stream-json)

Probe: `claude -p --input-format stream-json --output-format stream-json --verbose`, an
`initialize` control request, then one user message (no tokens for the local commands).

- **The `initialize` answer has `commands`**: 73 entries `{name, description,
  argumentHint, builtin?, aliases?}`, exactly the commands that work in this mode, with
  descriptions. Built-ins carry `builtin: true`; skills and custom/plugin commands do not.
  Examples: `compact` (`<optional custom summarization instructions>`), `context`,
  `init`, `code-review` (aliases `review`), `security-review`, `effort`, `fast`, `mcp`,
  `output-style`, `recap`, `goal`, `loop`, `batch`, `doctor`, `usage` (aliases `cost`,
  `stats`), `clear` (aliases `reset`, `new`), `model`, `rename`, `advisor`, plus every
  skill (`docx`, `pdf`, `anthropic-skills:*`). Internal ones (`__remote-workflow`,
  `workflow-launch-exec`) and dead ones (`agents` "(removed) …", `extra-usage` "Renamed
  to …") are in the list too and must be filtered.
- **`system/init`** carries `slash_commands` (names only, the same set), `skills` (names)
  and `terminal_slash_commands` (`doctor`, `color`, `focus`, `reload-plugins`).
- **`system/commands_changed {commands: [...]}`** (same shape as `initialize`) arrives
  when skills or plugins load mid-session: the list is live.
- **A slash command is sent as the user message text.** `/context` answered locally with
  a synthetic assistant message (model `<synthetic>`, no API call). `/clear` answered with
  `{"type":"conversation_reset","new_conversation_id":…,"trigger":"clear"}` and **no
  `result`**, so a turn waiting for one would hang: Bhippi does `/clear` itself.
- **`@file` and `@folder/` mentions are expanded in headless mode**: "Reply with only the
  word inside @note.txt and list the files in @sub/ — do not use any tools" got
  `pineapple` and `a.rs` with no tool call. Claude needs nothing more than the text.
- Gotcha for probes from Git Bash: `/context` as an argument is rewritten to
  `C:/Program Files/Git/context` (MSYS path conversion; set `MSYS_NO_PATHCONV=1`).

### 11.2 From the docs

- Built-in commands: [code.claude.com/docs/en/commands](https://code.claude.com/docs/en/commands)
  (the full table; about 150 entries incl. aliases) and
  [interactive-mode](https://code.claude.com/docs/en/interactive-mode). Session:
  `/clear` (`/reset`, `/new`), `/compact [instructions]`, `/resume` (`/continue`),
  `/branch`, `/fork`, `/rewind` (`/checkpoint`, `/undo`), `/rename`, `/btw`, `/recap`,
  `/context`, `/export`, `/copy`, `/exit`, `/goal`, `/plan`. Model: `/model`, `/effort`,
  `/fast`, `/advisor`, `/autocompact`, `/usage` (`/cost`, `/stats`). Config: `/config`,
  `/theme`, `/color`, `/statusline`, `/output-style`, `/memory`, `/permissions`
  (`/allowed-tools`), `/sandbox`, `/hooks`, `/keybindings`, `/terminal-setup`, `/vim`
  (removed in 2.1.92). Project: `/init`, `/add-dir`, `/cd`, `/diff`, `/ide`, `/import`.
  Review: `/code-review` (`/review`), `/security-review`, `/simplify`, `/batch`,
  `/debug`, `/doctor`, `/loop`. Agents: `/agents`, `/tasks`, `/mcp`, `/plugin`,
  `/skills`, `/schedule`. Account: `/login`, `/logout`, `/bug` (`/feedback`), `/help`,
  `/status`, `/release-notes`. `/pr-comments` was removed in 2.1.91.
- Headless/SDK: [agent-sdk/slash-commands](https://code.claude.com/docs/en/agent-sdk/slash-commands):
  commands are sent as the prompt text; discovery is `system/init.slash_commands`;
  terminal-only commands (`/theme`, `/terminal-setup`) are not listed; `/compact` ends
  with `system/compact_boundary {compact_metadata: {trigger, pre_tokens}}` (or "Not enough
  messages to compact."); an unknown `/name` reaches the model as text (≥ 2.1.274); an
  unavailable built-in answers "/theme isn't available in this environment."
- Custom commands ([skills](https://code.claude.com/docs/en/slash-commands)):
  `.claude/commands/<name>.md` is `/<name>`, a sub-folder adds `folder:`; front matter
  `description` (else the first line), `argument-hint`; `$ARGUMENTS`, `$0`/`$1`…, and
  with no placeholder the arguments follow as `ARGUMENTS: …`. Skills are `/<name>` too.
  MCP prompts are `/mcp__server__prompt` ([mcp](https://code.claude.com/docs/en/mcp)).
- ACP: an agent announces its commands with `session/update {sessionUpdate:
  "available_commands_update", availableCommands: [{name, description, input?: {hint}}]}`;
  the client runs one by sending `/name args` as prompt text
  ([agentclientprotocol.com, "Slash Commands"](https://agentclientprotocol.com/protocol/slash-commands)).
- Codex: its TUI commands (`/new`, `/compact`, `/review`, `/diff`, `/mention`, `/status`,
  `/model`, `/approvals`, `/init`, `/quit`) are TUI-only; its app-server lists no slash
  commands. Not verified: an app-server compact request (Codex is not signed in here), so
  Codex gets Bhippi's summary compact.

### 11.3 Which work how

| Command | Claude Code (stream-json) | Bhippi does |
|---|---|---|
| `/clear` (`/reset`, `/new`) | works but sends no `result` | **itself**: ends the session, forgets its id, records `ConversationCleared`; the next message starts fresh with no summary; history stays visible |
| `/compact [focus]` | works (`compact_boundary`) | sends `/compact …` to agents that list `compact` and have a session; otherwise a **summary hand-over** (fresh session that gets a summary) |
| `/model`, `/mode` (`/permissions`) | `/model <m>` works | **itself**: the model picker / the mode menu |
| `/rewind` (`/undo`), `/fork` (`/branch`) | TUI-only | **itself**: the rewind menu / Fork of the last message |
| `/export [file]` | TUI-only | **itself**: Markdown to `Documents\Bhippi exports\` (or the file), shown in the side view |
| `/add-dir [path]` | TUI-only | **itself**: kept with the chat, Claude restarts with `--add-dir`, every agent is told in its next message |
| `/usage` (`/cost`, `/stats`, `/status`) | works (text) | **itself**: the Usage panel |
| `/resume` (`/continue`) | TUI-only | **itself**: the command palette (find a chat) |
| `/rename`, `/qa`, `/handoff`, `/subchat`, `/help` | — | **itself** (existing features) |
| `/context`, `/init`, `/code-review`, `/security-review`, `/effort`, `/fast`, `/mcp`, `/recap`, `/goal`, `/loop`, `/batch`, `/doctor`, skills, … | work | sent as the message text |
| `/login`, `/logout`, `/theme`, `/terminal-setup`, `/config`, `/vim`, … | TUI-only, not listed | not offered (Bhippi has Settings for these) |

`@path`: Claude expands it itself; Bhippi also passes the mentioned paths as the message's
files (absolute), so Codex reads them from the "Attached files:" list, ACP agents get a
`resource_link` per file, folders go as "Referenced folders:" text for everyone, and the
user bubble shows each one as a chip.

## 12. What was built

- **Protocol** (`bhippi-protocol/src/commands.rs`): `AgentCommand`,
  `AgentEvent::CommandsAvailable` (live only; the core keeps the latest list per agent in
  the setting `agent-commands:<agent>`), `AgentEvent::ConversationCleared`,
  `BhippiCommand` (15 commands with aliases, hints, descriptions), `ChatAction` (`Clear`,
  `Compact`, `AddDir`), `parse_slash`, `mention_paths`, `since_last_clear`, Claude's
  fallback list until a session reports one, `StartOptions::add_dirs`.
- **Adapters**: Claude reads `initialize.commands` and `system/commands_changed`, passes
  `--add-dir`; ACP maps `available_commands_update`; folders are listed apart from files
  (`attach::text_with_files`), ACP sends folders as text.
- **Core** (`bhippi-core/src/commands.rs`): `Core::chat_action`, `agent_commands`,
  `chat_dirs`, `export_chat` (+ `ChatHub::chat_action`, `rewind_last`, `export_chat`). An
  action asked for mid-turn waits for the turn to end (the Orchestrator may clear itself).
- **Composer** (`bhippi-ui/src/slash.rs`, `chat_view/composer_menu.rs`): `/` at the start
  opens the command menu above the composer (sections Bhippi · <agent> · Skills ·
  Project commands; filtering by name, alias, word, letters in order, description; tags
  when filtered); `@` opens the file picker (the chat's folder, `.gitignore` respected,
  folders end with `/`, recent mentions first, Tab opens a folder). ↑↓, Enter (run or
  insert; a command whose argument is required fills in instead), Tab (complete), Esc,
  mouse. A `/` button next to `+`. Typing `/clear` + Enter works the same as picking it.
  Project commands (`.claude/commands/*.md`) are expanded by Bhippi for agents that do
  not list them.
- **Orchestrator**: MCP tool `chat_command {chat, command: clear|compact|rewind|export,
  args?}`; chat `self` is its own conversation; one line in its preamble.
- **Fake agent**: `initialize.commands`, `slash_commands`/`skills` in `system/init`,
  `/compact` (status compacting, `compact_boundary`, result), `/context`; the ACP mode
  sends `available_commands_update` after `session/new`.
- Smoke modes `composer-slash`, `composer-mention`.

Not done: Codex native compact (unverified API), MCP prompts as `/mcp__…` beyond what
Claude itself lists, chips drawn inside the text box (mentions stay plain `@path` text,
shown as chips in the sent bubble).
