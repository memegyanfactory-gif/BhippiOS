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
