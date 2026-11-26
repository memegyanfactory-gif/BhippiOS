# Design reference: the Claude desktop app (Code tab), dark theme

Written from the owner's screenshots of the Claude desktop app (2026-11-25).
Bhippi's project window should look and behave like this, with Bhippi's own
name and marks (no Anthropic logo). Measurements are approximate, read from
1872×1080 screenshots at 100% scale.

## Overall

- Neutral dark greys, no warm tint. Window background ≈ `#1f1f1f`; sidebar
  ≈ `#1a1a1a`; panels ≈ `#1e1e1e`; raised surfaces (user bubble, composer,
  cards) ≈ `#2a2a2a`; hover ≈ `#2c2c2c`; selected row ≈ `#333333`.
- Hairline dividers ≈ `#2e2e2e`, 1 px.
- Text: primary ≈ `#e8e8e8`; secondary ≈ `#a0a0a0`; faint ≈ `#7a7a7a`.
- Accents: diff green ≈ `#4ec9a0`/`#57d68d` for `+N`, red ≈ `#f06060` for `−N`;
  yellow/orange progress ≈ `#f5b400`; blue focus ring ≈ `#3b82f6`; modified
  files in amber ≈ `#d7a35b`, new files green.
- One sans-serif family everywhere (Segoe UI on Windows), including the
  assistant's prose: no serif text. Body 15 px with ~1.55 line height; UI
  labels 13–14 px; small meta 12 px. Code and paths in a monospace (Cascadia).
- Icons are thin 1.5 px line icons (Lucide style), 16 px, secondary colour.

## Window frame

- The project window is the app's own normal Windows window (since
  2026-11-25; it used to float over a desktop): resizable, snappable,
  minimise / maximise / close handled by Windows, with Windows 11's own
  rounded corners (≈ 8 px), border and shadow. Its size, place and maximised
  state are remembered between runs; closing it quits Bhippi.
- Everything inside is flush to the frame: the title bar spans the full width
  at the top with no separate rounded panels or gaps; the sidebar, chat
  column and side panes are separated only by 1 px hairlines; inner panes
  have square corners. Only small controls are rounded: selected sidebar row
  ≈ 8 px, user bubble ≈ 12 px, composer ≈ 14 px, tab pills ≈ 6 px, URL field
  ≈ 6 px.
- Corner clipping is clean: no square background shows past the rounded
  edge, and there is no 1 px gap where the title bar meets the border.

## Title bar (≈ 44 px)

- Left: menu (≡), sidebar toggle, back ‹, forward ›; then a pair of mode
  icons in a pill (one selected).
- Centre-left: the chat title in 14 px semibold with a ⌄ chevron.
- Right: pane toggles as icons — task list, terminal (›_), changes (±),
  browser (globe), files (folder), more (⋯); the active ones get a subtle
  filled square background. Then the window controls (minimize, maximize,
  close) at the top-right of the title bar; the pane toggles sit left of them.
- Bhippi draws the title bar itself, but its empty parts are the window's
  caption (drag to move, double-click to maximise, snap) and the three window
  controls are Windows' own buttons underneath (snap layouts on hover).
- Between the title and the pane toggles, small rounded pills only when
  needed: the mic / typing indicator (red or blue dot) and "Update … ready"
  (blue dot); each opens its settings page.

## Sidebar (≈ 288 px)

- Top actions, each a 34 px row with icon + label, no box: "+ New",
  "Search", then app sections.
- Group headings: project name in 13 px secondary with a ⌄ chevron
  ("BhippiOS ⌄"), 20 px top margin. On hover the heading shows, at its right,
  a filter icon (three lines narrowing) and a "+" for a new chat in that project.
  Each chat row in the group also shows a "⋯" on hover.
- Chat rows: 34 px, 13–14 px text, truncated with "…"; selected row has the
  raised background with 8 px radius and a "⋯" button on the right; an
  unread/running chat shows a small blue dot at the right.
- Bottom: account row (avatar circle + "Name · Org" + ⌄).
- Collapsed (the title bar's sidebar button or Ctrl+B, 2026-11-26): one
  52 px column instead, no separate rail: 36 px icon buttons (New chat,
  Search, Mission Control, Add project) with tooltips, a hairline, one
  avatar per project with a status dot, the app menu at the bottom. The
  width eases out over 180 ms; the choice is remembered.

## Conversation column

- Centered column ≈ 640 px wide with generous side padding.
- Assistant text: plain paragraphs, no bubble, no avatar.
- Tool activity: a single muted line per group, e.g.
  "Ran 3 commands, edited **tests.rs** +3 −1 ›" — verbs in secondary colour,
  file names in primary medium weight, `+3` green and `−1` red, a › chevron
  to expand. Image attachments show as small rounded thumbnails at the right
  of the line.
- User message: right-aligned bubble, raised background, 12 px radius,
  ≈ 12×16 px padding, max ≈ 70% of the column; a "Send now" link under a
  queued one.
- Task list: a bordered card (1 px divider colour, 10 px radius) with
  rows of 16 px circle checkboxes (spinner when in progress) and 14 px text;
  done items struck or dimmed.
- Working indicator: small orange dots animation + "6m 17s · 130.1K tokens ›"
  in secondary text.

## Composer

- A rounded box (≈ 14 px radius, raised background, 1 px border) pinned at
  the bottom of the column, ≈ 52 px tall when empty: "+" at the left,
  placeholder "Ctrl+Enter to queue" / "Reply…", at the right a square stop
  button while running (send arrow otherwise) and a microphone.
- Attachments appear as a horizontal strip of thumbnails inside the box,
  above the text line.
- Under the box, right-aligned, plain text buttons (no borders; hover
  background ≈ `#2c2c2c`, 6 px radius):
  - model and effort as ONE button, e.g. "Opus 5.5 Medium": the model name
    (always with its version) in primary text, the effort after it in
    secondary text, shown only when the model has efforts. It opens the
    model picker (which has the effort column).
  - the permission mode as its own button ("Bypass permissions", "Plan", …).
    Its menu: a "Mode" heading, then rows with a bold name, a one-line
    secondary description, a ✓ on the current one and its number right-
    aligned; the number keys pick a row while the menu is open. Rows: "Auto"
    (with a "Recommended" pill) — "The agent decides when to ask"; "Manual" —
    "Always ask before making changes"; "Accept edits" — "Automatically
    accept all file edits"; "Plan" — "Create a plan before making changes";
    "Bypass permissions" — "Accepts all permissions".
  - a small progress ring while a turn runs.
- Open menus: raised dark background ≈ `#262626`, 10 px radius, 1 px border,
  soft shadow.

## Right panel: session overview (≈ 300 px)

Sections separated by hairlines, each with a 13 px heading:
- **Environment**: "This computer" with a Save link; folder "BhippiOS ·
  D:\Projects"; branch "main".
- **Context ›** with a percentage and a small horizontal bar (yellow when
  high).
- **Connectors ›** "2 connected".
- **Changes**: ± icon, "+3949 −17" in green/red, a "Create PR ⌄" button.
- **Background tasks**: rows with a terminal icon, the task name, a timer,
  a small stop square; "27 finished · 1 failed" (failed in red).

## Tool panes (right side, can stack vertically)

Each pane has a tab strip (≈ 44 px): tabs with × close, a "+" to add; on the
right ⋯, a "move/expand" icon, maximize, and ×. Panes can sit side by side
or one above the other (Move to: left / right / top / bottom; Expand
Ctrl+Shift+\; Open in new window).

- **Terminal**: plain monospace on the panel background; tabs named
  "Terminal 3", "Codex install".
- **Diff**: header "main → working tree ⌄", search, list toggle, ⋯, expand, ×.
  Per file: a collapsible header row (⌄ icon, file icon, path) with
  "+163 −6" and actions (○, ↗, ⋯); "^ 41 unmodified lines" fold rows; two
  line-number columns (old, new) in faint text; added lines with a dark
  green background and a 3 px bright green bar at the left edge; syntax
  colours on content. A right-hand file list (≈ 240 px) shows each changed
  file with a code icon, name in primary (new files in green), folder in
  secondary, and "+N" / "+N −M" right-aligned. ⋯ menu: Show files, File list
  position, Find in changes, Collapse/Expand all files, Side by side, Word
  wrap, Hide whitespace changes, Refresh.
- **Files**: tab "Files" with expand and ×; a toolbar (collapse-all, list
  toggle, ⋯); a filter box "Filter, or ? to search in files" with a blue
  focus ring; a tree with › chevrons, folder names, file icons by type;
  changed folders and files in amber with a dot or "M" on the right. The
  left area shows the open file with line numbers and syntax colours
  (wrapping), or an empty state: folder icon, "Open files appear here",
  "Pick a file in the tree, or click a file path in the conversation."
  Open files appear as tabs ("Cargo.lock ×") above.
- **Browser**: tab strip ("New tab", +) and controls; a navigation row
  (‹ › ↻) with a full-width "Type a URL" field; empty state centered: globe
  icon, "Browse with Claude" (in Bhippi: "Browse with your agents"), "Type a
  URL or ask the agent to open a site. It can read, click, and type.",
  "Preview your app instead? Detect dev server".

## What this means for Bhippi

1. Switch the theme to these neutral greys and drop the serif for prose.
2. Restyle the chat column: plain assistant text, grouped one-line tool
   activity with diff counts and expand chevrons, Claude-style user bubble,
   task card with circle checkboxes, working indicator with elapsed time and
   tokens.
3. Composer as described, with the model / effort / mode controls moved under
   the box as small text buttons.
4. Title bar for the project window with the chat title and pane toggle
   icons.
5. Sidebar with "+ New", "Search", project groups with chevrons, rounded
   selected rows with ⋯, a dot for running chats.
6. Right panel: a session overview (Environment, Context, Changes, Background
   tasks) plus tool panes (Terminal, Diff, Files, Browser) that can stack
   top/bottom and be expanded.

## Settings, dialogs and the Orchestrator bubble (2026-11-25)

- Settings is a sheet inside the window: below the title bar, on a dimmed
  backdrop, ≈ 1100 px wide at most, rounded 12 px, "Settings" and × in its
  header; the section list and search on the left. Esc, × or a click on the
  backdrop close it.
- New project is a small centred dialog (name field, where it will be made,
  Cancel / Create).
- Settings use the app's tokens (Light and Dark): rows are 8 px cards on
  the raised colour with a hairline, 16 × 12 px padding, 12 px apart;
  choices are one pill-shaped segmented control (a quiet well, the chosen
  option on a raised fill); buttons are 28 px; the section list matches the
  sidebar (34 px rows, 8 px corners, the active fill) and its search field
  matches the sidebar's search row; list and page start at the same height.
- All sidebar menus (a chat's ⋯, Add project, the Bhippi OS menu) share one
  30 px item: muted icon, label, faint keys on the right.
- The Orchestrator bubble is its own small window over every app, kept
  minimal (Wispr Flow-like): a compact dark capsule (36 px) with only the
  Bhippi mark and a status dot (red while the mic is open for the wake
  word, blue while dictating), or a 16-bar waveform that eases with the
  mic level plus a red stop button while listening. The mark shows or
  hides the panel: 400 px wide, 168 px for an empty run ("Ask anything, or
  talk with the mic.") and up to 440 px once there is a conversation,
  12 px corners, a soft 40 px header (mark, "Orchestrator", the agent, and
  chats and spending only once there are any) and a compact composer. The
  pill rises and fades in over 150 ms, the panel unfolds from it over
  200 ms, closing plays it back; with Windows' animation effects off there
  is no motion. It can be dragged anywhere by the pill or the panel header
  and opens where it was left. The window is cut to these shapes, each
  drawn over a square of its own colour, so no black shows at the corners
  on light or dark backgrounds (no drop shadow). The panel's maximise
  button shows the run full size in the app window, with "Bubble" to go
  back.

# The OS layer (desktop, dock, startup): macOS feel

> **Removed on 2026-11-25 at the user's request.** None of what follows is in
> the app any more: Bhippi is a normal resizable window (see "Window frame"
> and "Title bar" above), with no desktop, wallpaper, widgets, menu bar, dock,
> startup intro or full-screen mode. Kept as a record.

Requested by the owner on 2026-11-25. Follows the motion and layout ideas of
Apple's Human Interface Guidelines, but uses Bhippi's own artwork: Apple's
icons, SF Symbols and fonts are licensed for Apple platforms only and are not
bundled.

## Window

- Bhippi opens borderless and full screen on the current monitor: no Windows
  title bar, no minimize / maximize / close buttons.
- The menu bar's "Bhippi" item opens a menu: About Bhippi, Settings…,
  Hide Bhippi (minimizes the window; Ctrl+H), Quit Bhippi (Ctrl+Q). Alt+F4
  also quits. This is the only way out, so it must always work.

## Startup intro (≈ 1.5 s)

- Black screen. The Bhippi mark (`crates/bhippi-ui/assets/brand/bhippi-mark.svg`)
  fades in from 92% to 100% scale with a soft glow, the ring sweeps once, the
  word "Bhippi" fades in under it, then everything fades out as the desktop
  fades in behind (cross-fade ≈ 300 ms). Ease-out curves, no linear motion.
- Skippable with any key or click; skipped automatically in `--smoke` runs.

## Dock

- A translucent rounded shelf (radius ≈ 22 px, 1 px light edge, soft shadow)
  centred at the bottom, 12 px above the screen edge.
- Icons are 52 px (`crates/bhippi-ui/assets/dock/*.svg`): filled, shaded
  illustrations with their own colours and shapes (not one template), like
  macOS app icons: Home, Mission Control, Chats, Projects (a free-standing
  folder), Terminal, Browser, Settings, then a divider and one icon per open
  project. Tight spacing (≈ 5 px), a thin shelf (≈ 5 px padding) in light
  frosted glass, small dark dots under open items.
- Icon rules (so every icon reads on any wallpaper): one tile for all, same
  size, corner (≈ 23% of the side) and margin; a 1 px dark edge at 16%, a light
  top rim, a top-half sheen and a soft drop shadow under the tile; tiles are
  mid-to-light or saturated, never dark on dark; the glyph fills about 60% and
  is lit from the top like the tile. Shelf: white at 24% with a 1 px white
  38% border, a 1 px inner dark line at 10%, and a soft shadow.
- Magnification: icons scale with the pointer's horizontal distance (a smooth
  cosine falloff over about 3 icon widths, up to ≈ 1.6×), growing upwards
  from the shelf, with neighbours making room so nothing overlaps; the shelf
  widens with them. The scale follows the pointer smoothly (eased, ~60 fps),
  and relaxes back when the pointer leaves.
- A name label in a small dark rounded bubble appears above the hovered icon.
- A small dot under items that are open or running; an amber badge when a
  chat waits for the user.
- Opening something bounces its icon (two decaying bounces, ≈ 0.8 s).
- Pressing an icon darkens it slightly while held.

## Project icons

- If the project folder has its own icon (`icon.png`, `logo.svg`/`.png`,
  `favicon.ico`/`.png` at the root or in `public/`, `assets/`, `static/`),
  use it inside the squircle. Otherwise a folder-style squircle in a colour
  picked from the project name, with the project's initial set in white.

## Motion everywhere

- Use eased animations (ease-out for entering, ease-in for leaving) of
  150–300 ms: windows scale from 0.96 and fade in; menus and popovers fade
  and slide 4 px; the projects window minimises into its dock icon (scale
  and move towards the icon) and restores from it.
- Nothing jumps: list insertions fade in, the wallpaper picker and settings
  fade, hovering changes colour over ~120 ms.
