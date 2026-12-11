# Restyle plan: Bhippi laid out like Nexa, in Bhippi's colours

Decided 2026-11-26. Reference: the user's friend's app **Nexa** (v2.0.24).
Reference pictures: `.smoke/nexa/*.png` (325 frames recorded from the Nexa
window while the user clicked through it; not in git), overview sheet
`.smoke/nexa-sheet.png`, and the user's screenshots 17–40 in the session.

## Rules

1. **Layout, spacing, components and motion follow Nexa. Colours stay
   Bhippi's**: the current dark theme, its greys, the toxic-green accent
   (#3BE47A) for status and small highlights. Where Nexa uses white for a
   selected segment or primary button, Bhippi uses its own light/primary token.
2. Bhippi's own name, logo, icons and wording. Nothing is taken from Nexa's
   files: no logo, no icon images, no code. Icons are drawn for Bhippi.
3. Only show what Bhippi really does. No dead buttons.
4. Every size comes from shared theme tokens; no one-off values.
5. Power limit: one build at a time, jobs = 6; background animation must be
   cheap (low frame rate, paused when hidden or when Windows animations are off).

## What Nexa looks like (the spec)

### Frame and top bar (≈ 40 px)
- Whole window near-black; the working area is one inset surface with a
  hairline border and ~10 px radius; panels inside are separated by hairlines.
- Top bar, three groups, 16 px line icons, 28 px hit boxes, tooltip under each:
  - left: sidebar toggle · back · forward · appearance ▾ · layout presets ▾
  - centre (panel toggles, lit when open): Settings · Usage · Pad · Editor · Plan · Browser
  - right: Organize (grid) · Terminal · Files · Git · window buttons
- A lit toggle has a rounded-square filled background.

### Sidebar: three states
(Changed 2026-12-10, `docs/ui-fixes-plan.md` U10: the owner dropped state 2, so the
toggle now goes Full ↔ Rail only.)
1. **Full**: nav column with labels (logo row, Plugins, This Machine, New
   thread, divider, "Projects", One project, Add project, then one row per
   project: icon tile + name + count badge) and, beside it, the **project
   panel**.
2. **Rail + panel**: the nav column shrinks to icons only (≈ 56 px); the
   project panel stays.
3. **Rail only**: `«`/`»` hides the project panel too; the bottom utility icons
   stack vertically.
- **Connector**: a thin 1 px line with rounded corners runs from the selected
   project's rail tile up to the project panel's header card.
- **Project panel**: header card (icon tile 28 px, bold name, chevron).
  Expanded header shows two chips under it: folder path, git branch.
  Then groups with a coloured dot and a count pill ("● Active 1", then the
  other states), a hairline to the right of the label, and thread rows as
  rounded cards on a left guide line: title, state dot, spinner or warning icon.
- **Bottom bar**: machine switcher (with badge) · settings · version/update
  check · list view · filters. Machine popover: "RUN AGENTS ON" → Local, SSH
  hosts, Add connection.
- **Icon picker**: popover "Icon for <project>", 5×5 grid of 40 px tiles,
  selected one ringed, "Upload image" button full width.

### Home (no chat open)
Centred: logo + small name, "What would you like to work on?" (≈ 22 px),
machine chip, composer (≈ 600 px wide, 2 rows: text; then + · mode chip ·
… · model chip · round send), three quick chips under it.

### Chat
- Header: provider logo · agent name · green dot · chat title ▾, project
  (icon + name) on a second line; usage chips ("Week 52% · 5-hour 45%").
- Messages in a centred column (≈ 760 px). User bubble right-aligned, rounded
  18 px, soft grey. Time divider line with the time at the left.
- Status line while working: logo + "Thinking deeply" (soft purple shimmer),
  elapsed seconds right-aligned. Finished/failed turns collapse to one row
  ("Failed after 46s" with warning icon and a chevron).
- Error banner: full-width rounded strip, red tint and border, two small
  outline buttons on the right.
- Composer docked at the bottom, same component as home. While a turn runs:
  placeholder "Queue after current task · Tab to steer", red stop button, mic.
  Under it: mode chip (left) · connection state · model + effort chip · context ring.
- Background: plain panel surface. (Nexa has faint character rain; removed from Bhippi on 2026-11-27 at the user's request, for a clean, professional chat.)
- Floating round logo button bottom-right (opens the Orchestrator in Bhippi).
  Bhippi draws one for the whole working surface (in the right card column
  when it shows; else a chat in the corner keeps its composer clear of it).

### Right column
Three separate rounded cards with their own headers and chevrons:
Environment (machine, project · path, branch, model · provider), Context,
Changes. Close button on the first card.

### Panels and auto-layout
- Every tool is a **panel** with a small header (icon + title). Panels opened
  from the top bar tile themselves into the working area next to the chat:
  1 panel = full; 2 = side by side; 3 = one tall + two stacked; 4 = 2×2;
  more = rows. Opening or closing a panel animates the others to their new
  rectangles (≈ 200 ms ease-out). Dividers drag to resize; double-click resets.
- **Organize** popover: "Auto-fit panels" toggle, Layout | Workspace tabs,
  "Suggested layouts" as rows with a small thumbnail, name, description and
  "Current" marker (Full focus, Side by side, Chat + tools, Grid).
- A panel can pop out into its own window (Plan was shown popped out).

### Settings (modal sheet, ≈ 1400 × 950, 12 px radius)
- Left nav 210 px: logo + "Settings", SCOPE dropdown, search field, then
  groups with small caps labels (WORKSPACE, SYSTEM), 30 px rows with 14 px
  icons, selected row filled with a 2 px bar at its left; at the bottom two
  outline cards (Check for updates + version, Reset all).
- Content, centred column ≈ 980 px: a **header card** (icon, 20 px title,
  subtitle, optional action button at right), then **section cards**: bold
  section title, rows separated by hairlines; each row = title + muted
  description on the left, control on the right.
- Controls: pill toggle; segmented control with a filled selected segment;
  outline buttons with an icon; option tiles (bordered cards, selected one
  ringed); slider with value.
- Providers page: one row per agent CLI: logo tile, name, status dot + text
  ("Team connected", "Sign in needed", "Missing CLI"), chevron to details,
  toggle. Detail view: install/update/sign-in actions with an embedded
  terminal sheet, chat models, accounts, auto-switch.

### Usage panel
Tabs (Overview + one per provider), range dropdown, API value | Tokens
segment; four stat cards with sparklines; plan-limits card per account;
activity bar chart + donut; accounts table.

## Mapping to Bhippi

| Nexa | Bhippi |
|---|---|
| Top-bar panel toggles | Settings, Usage (new), Editor (Files pane + viewer), Browser, Tasks (Background tasks), Mission Control |
| Right group | Organize (new), Terminal, Files, Git (Diff pane) |
| Project panel groups | Active / Needs you / Done / Idle, with sub-chats on git-graph lines |
| Machine switcher | "This computer" only for now (no SSH yet) |
| Floating logo button | Opens the Orchestrator bubble |
| Thinking line | Thinking / Editing <file> / Running <command> / Waiting for you, each with its own small animation |
| Providers | Agents + Accounts + Models & Keys merged into one Providers page |
| Icon picker | 25 new pixel-style icons drawn for Bhippi + upload (the 50 vector avatars stay available on a second page) |
| Welcome | First-run screen: logo, "Welcome to Bhippi OS", Get started → agent setup |

Not planned unless asked (Nexa has them, Bhippi doesn't): Pad (whiteboard),
Plan (Today/Calendar), Pet, Plugins, SSH machines, phone pairing, license key.

## Build order (one helper at a time)

1. **Tokens and primitives**: spacing/radius/type scale to Nexa's values in
   `bhippi-ui/theme.rs`, colours unchanged; shared components: card, header
   card, settings row, pill toggle, segmented control, chip, outline button,
   option tile, popover, tooltip, count pill, status dot, connector line.
2. **Frame and top bar**: inset working surface, three icon groups, lit
   toggles, tooltips.
3. **Sidebar**: three states, connector line, project panel (header card,
   chips, state groups, thread cards), bottom bar, icon picker. Builds on the
   collapsible sidebar already in progress.
4. **Panel system and auto-layout**: panel registry, tiling rules, animated
   re-layout, drag dividers, Organize popover with suggested layouts, pop-out.
   Chat, Terminal, Files/Editor, Diff, Browser, Session, Tasks and Usage all
   become panels. The current "two stacked side panes" code is replaced.
5. **Home and chat**: centred home, composer rework, chat header, time
   dividers, status line with animations, collapsed finished/failed rows,
   error banner, queue-while-working with Tab to steer, character-rain
   background, floating button.
6. **Right column cards** and **Usage panel** (from Bhippi's stored token and
   cost events and account limits).
7. **Settings** rebuilt on the new primitives: grouped nav, header cards,
   section cards; Providers page with detail view.
8. **Welcome screen**, empty states, light theme pass.
9. **One final check**: fmt, clippy, tests, smoke, a screenshot of every
   screen compared side by side with its Nexa frame; then publish an update.

Acceptance for each step: the Bhippi screenshot and the matching Nexa frame
line up in structure and spacing (within a few pixels at the same window
size), in Bhippi's colours, with no clipped text at 100/125/150 % scale.

## Measured values

Measured 2026-11-26 from `.smoke/nexa/*.png` (1888 × 1096 recordings, the
window at x 8–1880, y 8–1088, 100 % scale) and the user's screenshots
19 and 36 (1920 × 1080), by pixel profiles in Python/PIL. They are the
tokens in `crates/bhippi-ui/src/theme.rs`; the components using them are
in `crates/bhippi-ui/src/kit.rs`.

| What | Nexa (measured) | Bhippi token |
|---|---|---|
| Top bar height | 40 px (y 8→48), no hairline under it; bar on the window base | `TOP_BAR_H` 40 |
| Top-bar icon glyph | 14–16 px line icons | `ICON` 16 |
| Top-bar lit toggle | 30 × 30 box, ~7 px radius, fill + 1 px lighter border | `ICON_BUTTON` 28 (as specified), `RADIUS_SM` 6, fill `bg_active` + `window_border` |
| Toggle pitch in a group | 33 px (centre and right groups), 30 px back/forward | `ICON_BUTTON` + `ICON_BUTTON_GAP` 5 = 33 |
| Gap between groups (left) | ~22 px (sidebar toggle → back, forward → appearance) | `GROUP_GAP` 20 |
| Bar left padding | first icon box starts ~10 px in | `SPACE_MD` 8 + 1 px border |
| Appearance / layout ▾ | icon + 12 px chevron, ~40 px wide | `dropdown_button`, `ICON_XS` 12 |
| Window buttons | 46 px wide, full bar height | `WINDOW_BUTTON_W` 46 |
| Tooltip | 31 px tall, 1 px border, ~8 px radius, ~10 px side padding, 12 px medium text, ~7 px under the bar | `RADIUS` 8, `TOOLTIP_PAD_X` 10, `TOOLTIP_PAD_Y` 6, `TEXT_META` 12 |
| Working surface | one inset panel: 1 px hairline, top-left radius ~14 px; sidebar on the window base beside it; when maximised it runs flush to the right and bottom edges | `RADIUS_SURFACE` 14; `SURFACE_GAP` 0 (flush, step 3) |
| Card radius | ~10 px (header and section cards) | `RADIUS_LG` 10 |
| Card padding | 20 px left (title and rows) | `CARD_PAD` 20 |
| Gap between cards | 25 px (header card → section card) | `CARD_GAP` 24 |
| Header card | 82 px tall; 14–16 px icon, ~14 px to the title; title 20 px semibold; subtitle 13 px muted | `header_card`: `ICON` 16, `SPACE_LG` 12, `TEXT_TITLE` 20, `TEXT_UI` 13 |
| Section title | ~14 px semibold | `TEXT_HEADING` 14 |
| Settings row | 74–75 px between hairlines; title 13 px semibold, description 12 px muted; ~18–22 px above the title, ~18 px under the description; hairlines run the card's full width | `settings_row`: `ROW_PAD_Y` 18, `TEXT_UI` 13, `TEXT_META` 12, gap `SPACE_XS` 4 |
| Segmented control | well 32 px tall, ~8 px radius, 2 px inset; selected segment 28 px, ~6 px radius, filled with a 1 px lighter border; segments share the width | `CONTROL_H` 32, `RADIUS` 8, `SPACE_2XS` 2, `RADIUS_SM` 6 |
| Pill toggle | 32 × 18 track, 14 px knob, 2 px inset | `TOGGLE_W` 32, `TOGGLE_H` 18, `TOGGLE_KNOB` 14 |
| Buttons (Refresh, Download voice) | ~30 px tall, ~6 px radius | `BUTTON_H` 30, `RADIUS_SM` 6 |
| Settings nav row | 30–31 px tall | `MENU_ROW_H` 30 |
| Status dot beside a label | 6 px | `STATUS_DOT` 6 |
| Small caps labels (WORKSPACE, SYSTEM) | ~11 px semibold | `TEXT_CAPS` 11 |
| Settings content column | ~980 px | `CONTENT_MAX_W` 980 |
| Icon picker tile | 40 px | `TILE` 40 |
| Sidebar, rail + panel (screenshot 23) | rail tiles x 4–40 (36 px, 40 px pitch); connector at x 51; panel cards x 60–258; surface at x 271 | `SIDEBAR_RAIL_W` 52, `RAIL_TILE` 36, `SIDEBAR_PANEL_W` 220 (`SIDEBAR_PANEL_PAD_L` 16, `SIDEBAR_PANEL_PAD_R` 12) |
| Sidebar, full (screenshot 27) | nav rows x 12–184, 36 px tall on a 40 px pitch; connector x 195; panel from x 204 | `SIDEBAR_NAV_W` 196, `SIDEBAR_ROW_H` 36, `SIDEBAR_ROW_GAP` 4 |
| Panel header card | ~33 px tall, ~8 px radius; chips 20–26 px; group label row with a hairline to the right; chat card 36 px | header `PROJECT_TILE` 28 + 4 px round it; `CHIP_H` 24; chat rows `SIDEBAR_ROW_H` |
| Sidebar bottom bar | icons at y 1054 of 1080, ~26 px from the bottom | `SIDEBAR_BOTTOM_H` 44 |
| Panel header (screenshots 34, 35) | ~44–47 px from the hairline above to the panel's own toolbar; 14 px icon at ~16 px in, 13 px semibold title ~4 px after it; no hairline under the header | `PANE_HEADER_H` 44, `PANEL_HEADER_PAD` 16, `ICON_SM` 14, `TEXT_UI` 13 |
| Between panels | one 1 px hairline, no gap; panels square except where they meet the surface's rounded corner | panel borders (`border`), `surface_inner_radius()` |
| Tiled panels (screenshots 32, 34, 35) | 3 panels: a column of two (Usage over the chat) beside one tall (Pad); 4 panels: three stacked on the left (~30 % wide) and the Editor tall on the right | 3 panels (auto-fit, "Newest in front"): the newest tall on the right at 70 %, the other two stacked on the left (`STACK_SHARE` 0.3); 1, 2 and 4+ unchanged |
| Right card column (screenshot 26) | cards ~245 px in a ~265 px column right of a hairline, 8 px gaps; title 13 px semibold with a chevron after it; × on the first card | `RIGHT_COLUMN_W` 260, `SPACE_MD` gaps and padding, `SMALL_CARD_PAD` 12 |
| Usage (screenshot 33) | stat cards ~225 × 120 with a sparkline along the bottom; Activity: bar chart left, ~150 px donut right | `SPARK_H` 28, `CHART_H` 160, `DONUT` 148, `DONUT_RING` 12 |

Panel system (step 4, built 2026-11-26): `PANEL_MIN_W` 240 and
`PANEL_MIN_H` 140 (drag limits), `DIVIDER_GRIP` 7 (the invisible grip over a
hairline), `PANEL_ANIM_MS` 200 (ease-out cubic; new panels fade and scale in
from 96 %, closed ones fade out), `ORGANIZE_W` 340, layout thumbnails
`THUMB_W` × `THUMB_H` 44 × 30, pop-out windows `POPOUT_W` × `POPOUT_H`
760 × 560. Code: `app/src/workspace/panel_layout.rs` (pure tiling, dividers,
animation, saved sets; unit-tested), `panels.rs` (state, drawing,
persistence), `popout.rs`, `app/src/shell/organize.rs`. Auto-fit rules: 1 =
full, 2 = side by side, 3 = two stacked left (30 %) + the newest tall right
(70 %), 4 = 2 × 2, 5–6 = three columns in two rows, more = rows of four.

Step 6 (built 2026-11-27): the right card column is `workspace/right_cards.rs`
(beside the panels, not one of them; shown per project, saved as `right=` in
`panels:<project id>`; folded cards in the setting `right_cards_folded`); a
project with nothing saved opens with just the chat and the column. The Usage
panel is `workspace/usage_pane.rs`, its sums `usage_data.rs` (tested), the
price list `usage_prices.rs` (an estimate at standard API rates, not a bill),
read from `Store::usage_since` / `limit_hits_since` over the
`events_by_type_ts` index. Saved per project as the setting
`panels:<project id>`; named sets as `panel_sets:<project id>`.

Step 8 (built 2026-11-27): the first-run welcome screen is
`app/src/shell/welcome.rs` (user's screenshot 17: the mark `WELCOME_MARK`
64, title `TEXT_DISPLAY` 24, Get started `WELCOME_BUTTON_W` ×
`WELCOME_BUTTON_H` 300 × 44 with `RADIUS_LG` corners, filled with the text
colour; its own title bar; footer name and version). It shows until Get
started is pressed (setting `welcome_done` = `1`), never in the smoke run
unless forced (`welcome`), and Get started goes to Settings › Providers
while no agent can run chats, else home. Empty states all come from
`app/src/empty_states.rs` (which one, words, art, one action; tested)
drawn by `bhippi_ui::empty::empty_view`. Light theme pass: status
colours and links keep 4.5:1 on every light surface (success `#137a38`,
warn `#8a5a00`, danger `#c42020`, link `#1d4ed8`, faint `#666666`,
progress `#b07d00` for 3:1 graphics), dark danger `#f16464`; count pills
fill white on light (`Theme::pill_fill`), the off toggle track is darker
on light (`Theme::toggle_off`); the 3D mark has a light-theme version
(`mark-3d-light-*.png`, the render recoloured: dark letter, deeper green
ring) picked by `Theme::is_dark`. `theme::tests` checks all of it.

Other scale steps (not measured one by one, chosen to fit the above):
spacing `SPACE_2XS` 2 · `SPACE_XS` 4 · `SPACE_SM` 6 · `SPACE_MD` 8 ·
`SPACE_LG` 12 · `SPACE_XL` 16 · `SPACE_2XL` 20 · `SPACE_3XL` 24; radii
`RADIUS_XS` 4 · `RADIUS_SM` 6 · `RADIUS` 8 · `RADIUS_LG` 10 · `RADIUS_XL` 12 ·
`RADIUS_SURFACE` 14; chips `CHIP_H` 24; count pills `COUNT_PILL_H` 16.

Colours were not taken from Nexa: its base 10/10/10, surface 17/17/17,
cards 10/10/10 with 27/27/27 hairlines and white selected states map to
Bhippi's `bg_sidebar` (base), `bg` (surface), `panel` (cards), `border`,
`bg_active` + `window_border` (lit/selected) and `accent` (toggles on,
selected tile ring).

Final check fixes (2026-11-27): the accent is a setting, Settings › General
› Accent (`ui.accent`): Toxic green (default) or Neutral (`Accent` in
`theme.rs`; Neutral turns `accent_green` grey). Green goes only on small
touches: the sidebar connector (drawn in, a slow breath at rest, a glow
running along it every 3.5 s while a project's chat works; ≤30 fps, still
with Windows' animations off), the panel's guide lines (35 %), a working
chat's dash on its guide line, selection markers (project rows and rail
tiles, the selected chat, Settings nav), the focused pane's top line, lit
top-bar toggles' dot (`kit::toggle_button`), the send ring, meters and done
dots. The composer's control row collapses to its width (`ComposerFit`:
the context ring goes first, then the mode's word, then the model's name);
home shrinks in small panels (`HomeFit`). Text cut in a flex row uses
`kit::Ellipsis` (wrapping text clamped to one line, so GPUI measures it at
its final width) where its box has a definite width.
