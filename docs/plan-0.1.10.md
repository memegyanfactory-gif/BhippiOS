# Plan for 0.1.10

Written 2026-11-30 from everything the user reported after 0.1.9. Rule for all of it:
the chat must behave like Claude's own app, and nothing may overflow, overlap, jump or
silently fail. Bhippi stays open while this is built; install only on the user's okay.

## A. In flight (five helpers, each in its own worktree; stopped by the usage limit, resumed)

| # | Work | Branch |
|---|---|---|
| A1 | Worktrees: remove a stale worktree (".git does not exist"), detect and use the user's own worktrees, `peers` tool so chats know what others do (on demand), overlap notice | `worktree-agent-a66ab5dd50e3df1a0` |
| A2 | Tokens: audit what Bhippi adds per request, cut it (only needed tools, short schemas, deferred tools, stable prompts), budget test | `worktree-agent-a22396e27b0903164` |
| A3 | Apps + computer use: `apps_list` / `app_launch` / `app_run_headless` (Blender CPU-only), computer use for project chats, Any app, stop on mouse move / Esc Esc. **Added:** offered to every agent, provider and account whose model has vision; hidden (with a clear reason) for models without vision; the agent is told it has Bhippi's computer-use tools so it never answers "open the Claude desktop app" | `worktree-agent-a5a480f09956f5ea6` |
| A4 | Slash commands (every Claude command, skills, custom) and `@` file/folder references; Orchestrator `chat_command` | `worktree-agent-a9a3ff50fbd5be8d1` |
| A5 | Voice: listening / stopped / ended sounds, wake and spoken stop in every state, composer dictate button is a toggle that never stops by itself | `worktree-agent-ae4c5a86a50931bae` |

## B. Already on main since 0.1.9

Favourite models (star), working-project rings and link line, Send now on an unread
message, every path form resolves, local links open the side view, side-view scrollbars,
Mission Control lines in words.

## C. New work packages (start as helper slots free; at most five at once)

### C1. Chat correctness (highest priority)
1. **First message after switching Claude account fails, the resend works.** Reproduce with
   the fake agent (two accounts, pick the other tile, send). Suspects: the session is
   disposed and restarted on the new account while the first send is dispatched; the
   resume id of the old account's session is passed to the new config dir. Fix the
   ordering; never resume another account's session (start fresh with a summary); retry
   once silently on that specific start error. Test it.
2. **Wrong chat shown**: with one project selected, a pane shows a chat of another project.
   Audit focus/selection: `select_project`, pane restore, split panes, "Focus one project".
   Selecting a project must show that project's chat; a pane's header and transcript must
   always be the same chat. Add an invariant test.
3. **Composer grows below the window** while typing or dictating a long message: cap its
   height (about 40% of the pane), scroll inside, keep the controls row visible, keep the
   transcript stuck to the bottom. Same in the Orchestrator bubble.
4. **Question card text runs past its box**: wrap the question and option text; nothing
   may be wider than the card. Check every card (approval, plan, tasks, file cards, QA
   chip) at narrow widths.
5. Usage ring: limits and context per account. Two Claude accounts must each show their
   own 5-hour/weekly limits and context window; after a provider or account switch the
   ring shows the new one or "no reading yet", never the other account's numbers.

### C2. Images like Claude
1. Images an agent reads or creates (Read of an image, screenshots, files written as
   png/jpg/webp/gif) show as small thumbnails at the end of the activity line.
2. Pasted or attached images show as a thumbnail chip only (no path text); sent messages
   show the thumbnail in the bubble.
3. Clicking any thumbnail opens a full-screen viewer over the app: dimmed backdrop, the
   image fitted, "3 of 12" with previous/next (arrows, keys), Esc or × closes, zoom on
   wheel, "Open in side view" and "Copy".

### C3. Editor
1. **Backspace/Delete do nothing after typing** (the user's report): reproduce in the
   Files pane and the side view; fix key bindings/focus (likely the key context or the
   auto-save/reload path swallowing edits).
2. Right-click menu like Claude's: Attach as context, Add comment, Undo, Redo, Cut, Copy,
   Paste, Select all, Go to line (with shortcuts shown; disabled items greyed).
   "Attach as context" adds the selection (file + lines) to the chat composer as a chip;
   "Add comment" adds a note on those lines that goes to the agent with the next message.
3. Optional auto save (off by default, in the editor's ⋯ menu), with a one-time hint.

### C4. Layout
1. Drag a chat pane (by its header) or a chat from the sidebar onto another pane: drop
   zones (left / right / top / bottom / centre = swap) with a live preview, Windows-snap
   style, animated (150–200 ms), up to four panes. Drag a divider to resize.
2. **Clicking inside a chat never changes the layout** (today a click on a pane of another
   project re-lays out the window). Only an explicit drag or the layout buttons do.
3. Reorder projects and chats in the sidebar by dragging (saved order).
4. One Background tasks panel for all open chats, grouped by project (avatar + name) and
   chat; no heading when only one project has tasks.

5. **Two layout modes only: "One chat" and "Multi-chat"** (replace the 1 / 2 / 4 chat
   choices). Multi-chat tiles however many chats are open (auto grid, up to four visible,
   drag to arrange per item 1).
6. **Multi-chat side panel lists every working project**, not only the selected one: each
   project (avatar + name) with its chats underneath (Manga VOX: Earth, Sun, Mercury;
   Page maker: Saturn; …), scrollable when long. Within a project the active/working
   chats come first; idle ones fold under a "N more" row the user can open. Clicking a
   folded chat opens it as an active pane and focuses its composer.
7. **Working indicator = soft aurora, not dashes.** Replace the dotted/dashed guide line,
   the running dash and the link line between working projects with a soft aurora that
   stays on the line and flows along it (reference: https://reactbits.dev/backgrounds/soft-aurora
   — soft, blurred, slowly drifting bands of light; here in Bhippi's green with a hint of
   teal, low contrast). Built from a few overlapping gradient blobs moving at different
   speeds on the shared ~30 fps ticker (no per-frame redraw, no GPU-heavy blur; still when
   Windows animations are off).

### C5. Bug hunt (after C1–C4 merge)
Use the debug build like a user, screen by screen and flow by flow, with the fake agent:
new chat, send, steer, stop, rewind, fork, switch provider/account, split panes, every
side pane, Settings pages, dialogs, voice card, at 900 px and 1360 px. Fix what breaks;
log every finding in `docs/qa-pass.md`.

## D. Reference: how Claude does it
The user's screenshots are the spec (activity line with thumbnails, viewer "129 of 131",
editor context menu, question card). `docs/chat-plan.md` holds the verified CLI protocol
facts. A screen recording of the Claude app is not taken by the helpers: it would mean
driving the user's screen while they work; if more detail is needed, ask the user for a
short recording.

## E. Release
Merge one branch at a time (keep both sides), `cargo fmt`, clippy `-D warnings`, all
tests, build `bhippi` **and** `bhippi-fake-agent`, smoke; one screenshot pass of every
new screen; `publish.ps1 0.1.10` (pushes main, builds and uploads the installer). Tell
the user; install only after their okay.
