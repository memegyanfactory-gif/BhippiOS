# UI quality pass (2026-11-28)

A sweep of every screen for the same classes of bug as the reported Diff
pane one: text cut off with no way to read it, overlaps, content that cannot
be scrolled, missing scrollbars, controls that do nothing, layouts that break
at narrow widths, and error toasts in normal use.

How it was checked: `BHIPPI_SMOKE_SHOW` screenshots at 1360×860 and 900×700,
before (v0.1.8 debug build) and after, in the session scratchpad's
`qa/before/` and `qa/after/`. New smoke modes for edge cases:
`pane-diff-hscroll`, `pane-diff-split-hscroll`, `pane-diff-wrap`,
`pane-diff-search-far`, `pane-diff-long` (a long branch, a deeply nested file
with a very long name, very long lines, 140-line file), `pane-files-long`.

## Fixed

| # | Screen | Issue | Cause | Fix |
|---|--------|-------|-------|-----|
| 1 | Diff pane | Long lines cut off at the right edge; no way to scroll sideways (the reported bug) | Each file had its own sideways scroll container holding the line numbers too, with no scrollbar; GPUI turned Shift+wheel into vertical scrolling of the pane as well | Rows are now `[bar][numbers][clipped text]`; one sideways offset for the whole diff moves only the text, so numbers stay put. Shift+wheel and sideways trackpad swipes scroll it (vertical scrolling is restricted to its axis), a horizontal scrollbar at the bottom can be dragged or clicked, and the offset is clamped to the longest shown line |
| 2 | Diff pane, Split | Halves scrolled separately (or not at all) and drifted apart | Two independent columns | Each split row draws both halves, so they stay level; both halves share the sideways offset |
| 3 | Diff pane | No way to read long lines without scrolling | — | "Wrap lines" toggle in the header (remembered in `diff.wrap`); Unified/Split is remembered too (`diff.split`) |
| 4 | Diff search | Jumping to a hit off to the right did not scroll it into view; wrapped rows put the hit in the wrong place | Fixed 7.2 px character width and per-file handles; fixed row heights | Real monospace advance measured; the shared offset moves so the hit is a third into the view; wrapped line heights are estimated per line for the vertical jump |
| 5 | Diff pane | No vertical scrollbar | GPUI draws none | New shared `bhippi_ui::scrollbar` (thin overlay thumb, drag, click-to-jump) |
| 6 | Diff pane header | The title ("main → working tree") disappeared entirely in a side pane | The buttons took the whole header and the title had no minimum | Title keeps ≥48 px with "…" and shows whole on hover (long titles); below 560 px the Unified/Split pair becomes one "Side by side" toggle |
| 7 | Diff file list / file headers | Long file names overlapped the +/− counts; folders and names cut with no tooltip | Name was `flex_none`, GPUI `truncate()` measured at the wrong width | Name and folder both shrink with "…" (`ellipsis()`), full path on hover |
| 8 | Diff pane | 5-digit line numbers would overflow their column | Fixed 42 px | Column widens to fit the largest line number |
| 9 | Whole window, narrow (900 px) | Four chat panes squeezed to ~60–150 px each, text one letter per line, Diff/Usage panes unusable | The right column (Environment/Context/Changes) stayed at 260 px whatever the window width | The column steps aside while it would leave the chats and panels less than 560 px, and comes back when there is room; turning it on from the top bar while squeezed still shows it (no dead toggle) |
| 11 | Diff list and headers, Mission Control card, Orchestrator header, Background tasks rows, Session/right-column values, Settings paths, panel titles | Text cut without its "…", or cut at the wrong place | GPUI measures `truncate()` text once at the row width (documented in `kit::Ellipsis`) | Switched to `ellipsis()` where the row has a definite width (each one checked on a screenshot) |
| 12 | Settings › Providers › detail | Program path cut with no "…"/tooltip; at 900 px the row's description squeezed to one word per line | Controls box was `flex_none` | Settings rows keep the text readable: controls take at most 60 % and shrink; long values end in "…" with the whole value on hover (also every `value_text` path on other pages) |
| 13 | Settings (page and page list) | Long pages / the page list cut off with no sign there is more | No scrollbars | Scrollbars on both |
| 14 | Hand off dialog, short window | The Cancel / Hand off buttons were below the fold, reachable only by scrolling a bar-less card | The whole card scrolled | Title and buttons stay put; the fields scroll between them, with a scrollbar |
| 15 | All dialogs, narrow window | Fixed-width cards (620 px) could run off the window | `w(px(..))` only | Cards shrink to 95 % of the window |
| 16 | Session, Usage, Files tree, Palette, Model picker | Lists cut off with no scrollbar | GPUI draws none | Scrollbars |
| 17 | Files tree | Deep or long names cut with no way to read them | — | Full path on hover |
| 18 | Editor | The active tab could sit out of view in a narrow Files pane (e.g. after Ctrl+P) | Tab strip never scrolled to it | The strip scrolls a newly active tab into view |
| 19 | Session / right column | Branch and folder values cut at 150–170 px with no tooltip | — | Whole value on hover |
| 20 | Project panel | Folder chip tooltip only said "Open in Explorer"; long branch chip had none | — | Tooltips show the path / branch |
| 21 | Mission Control | Card activity cut mid-line with no "…"; a long parent name pushed past the card; cards wider than a narrow pane | `overflow_hidden` only; `flex_none` | Two lines then "…"; parent shrinks; cards never wider than the pane |
| 22 | Orchestrator bubble header | "Demo agent · 2 of" cut without "…" | `truncate()` | "…" and the whole line on hover |
| 23 | Background tasks | The trash ("Clear finished") button showed with nothing to clear | Always drawn | Only shown when there are finished tasks |
| 24 | Every smoke screenshot | "unknown project: no-such-project" error toast over the chats/pane headers | The smoke check makes that error on purpose and never closed it | The run closes it after checking (`Workspace::dismiss_error`) |

## Not fixed (and why)

- Chat pane header in narrow panes: the chat name is clipped mid-letter
  ("Venu", "M") with no "…". Making the name, agent and project shrinkable
  with `ellipsis()` was tried and reverted: in that header (a column sized
  by its content) GPUI then laid every `ellipsis()` item out at its minimum
  width even in wide panes ("De… ● V…"). The same happened to the model
  picker's model names, so the blanket `truncate()` → `ellipsis()` change was
  narrowed to places verified on screenshots. Rule found: `ellipsis()` on a
  shrinkable item is only safe when its row has a definite width. A proper
  fix for the header needs the column to get a definite width first; with
  the right column now stepping aside at narrow widths the panes are wider
  and this shows much less.

- Editor status bar (Problems count, Ln/Col, Spaces) is cut at very narrow
  Files panes (~200 px editor). It is clipped, not overlapping; fixing it
  means a compact status bar in `bhippi-editor`, left for a later pass.
- Settings › Providers detail: at 900 px the provider name ("Claude Code")
  wraps onto two lines beside its three buttons. Readable; the buttons could
  wrap under the name in a later pass.
- Pop-out windows use the in-window panel width for the Diff pane's compact
  header and file-list placement (as before this pass), so a popped-out Diff
  starts compact until docked back.
- Sidebar at 900 px still takes ~420 px (rail + project panel); the user can
  collapse it (`«`). Not auto-collapsed so it does not move under the user.

## For other helpers (out of my scope, not touched)

- Chat transcript (`chat_view/transcript.rs`, `turns.rs`): in a ~150 px chat
  pane, message text wraps one word (even one letter) per line; markdown
  headings ("How to verify") wrap per word. Mostly gone now that the right
  column steps aside, but very narrow panes still read badly.
- File cards / file side view and voice were not reviewed.
