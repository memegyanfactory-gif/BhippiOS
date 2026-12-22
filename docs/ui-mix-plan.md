# The owner's mix: build plan

The owner chose this design on 2026-12-22 and asked for it to be built ("start doing all the things").
The design is the clickable mockup in [`ui-feel/index.html`](ui-feel/index.html) (tab **Your mix**) and
the pictures `ui-feel/img/mix-*.png`. The review behind it is [`ui-feel/README.md`](ui-feel/README.md).

Branch: `claude/goofy-easley-ecef87`. Not merged to `main`, not published, until the owner says so.

## 0. Rules for this work

1. The mockup is the target look. Where the real app has something the mockup does not draw
   (tool panes, the machine button, updates, Mission Control), keep the feature and fit it in quietly.
   Never remove a feature to match a picture.
2. Colours are today's (`Theme`): no warm tint. Green `#3BE47A` only for live work, amber for "needs you".
3. Every new control is an icon button with a tooltip, grouped in a raised rounded surface (AGENTS.md rule 11).
4. Each phase ends with: tests for its pure rules, a smoke mode that shows it, a screenshot looked at,
   then `fmt`, `clippy -D warnings`, tests, smoke run. Tick the box only then, with the evidence.
5. Build with `CARGO_TARGET_DIR=D:\BhippiBuild\ui-mix` through
   `C:/Users/aayus/AppData/Roaming/BhippiOS/cargo-slot.ps1` (3 jobs). Delete that folder after the merge.
6. The splash screen belongs to another session: do not touch `app/src/splash/`.

## 1. What already exists (so it is restyled, not rebuilt)

| Mockup part | In the app today |
|---|---|
| Floating bar | The icon rail (`workspace/sidebar_collapsed.rs::render_rail`), one tile per project with an attention badge |
| Project tree | The project panel (`workspace/project_panel.rs`): header card, New chat, chats on git lines, Archived |
| Chat menu | `workspace/sidebar.rs`: Open beside, New sub-chat, Hand off, Archive, Remove worktree, Delete |
| Delete dialog | `workspace/delete_chat_ui.rs` |
| Many chats | Multi-chat panes (`workspace/panels.rs`, `panel_layout.rs`), each a full `ChatView` |
| Provider picker | `bhippi-ui/src/chat_view/picker.rs` + `composer.rs`; accounts in `bhippi-core/src/accounts.rs` |
| Usage ring | `bhippi-ui/src/chat_view/limits_popover.rs` |
| Orchestrator | `app/src/shell/{orb,orch_bar,notch,voice_talk}.rs` |

## 2. Phases

### M1. Floating project bar and tree  (pictures: mix-twelve, mix-tree, mix-tree-pinned)

- [ ] **M1.1** The rail is drawn as a floating bar: a raised, rounded pill centred on the left edge with
  Search, Mission Control and New chat, a divider, the projects, then Add project and Settings.
  The logo (app menu) stays in the top-left corner. Machine and version stay reachable at the foot.
- [ ] **M1.2** Every project tile shows its number of chats (not archived). The number's dot is amber when
  a chat needs the owner, green when one works, none otherwise. Pure rule + test.
- [ ] **M1.3** Clicking a project opens its tree as a floating card beside the bar (the project panel's
  content: header, counts "2 working · 1 finished", chats on git lines, Archived). A click outside,
  Esc, or a second click on the tile closes it. Opening a chat from it closes it.
- [ ] **M1.4** Pin: a button in the tree's header docks it as a column beside the bar and remembers that
  (`sidebar.tree_pinned`). Unpin floats it again.
- [ ] **M1.5** The bar is the default sidebar state (moved once, key `sidebar.mix`); Ctrl+B still switches
  to the labelled sidebar and back.
- [ ] **M1.6** Smoke modes `mix-bar`, `mix-tree`, `mix-tree-pinned`; screenshots looked at.

### M2. Calm tiles for many chats  (pictures: mix-six, mix-twelve, mix-tools)

- [ ] **M2.1** Panes are tiles: rounded, a 12 px gap between them, on the window's base colour. The tile
  in focus is raised (lighter fill, hairline border); the others are flat. Dividers still drag.
- [ ] **M2.2** With two or more chats on screen, only the chat in focus shows its composer. The others end
  in a quiet status line (dot, what it is doing or "Finished", how long ago). Clicking a tile
  focuses it and its composer appears.
- [ ] **M2.3** Dense grid (tiles too short for a conversation): a tile shows the chat's name, project,
  provider mark, the last thing the agent said and the status line. One composer for the chat in
  focus runs along the bottom of the grid.
- [ ] **M2.4** A chat that asks a question shows the answer buttons on its tile ("Needs you: …" in amber).
- [ ] **M2.5** Smoke modes `mix-six`, `mix-twelve`; screenshots looked at; resizing stays still and sharp.

### M3. Quiet title bar  (picture: mix-twelve, top right)

- [ ] **M3.1** "N need you · N working" sits left of the tools; it shows only what is true (nothing at rest).
- [ ] **M3.2** The tool buttons sit in one raised pill; the ones used rarely move into a "More tools" menu.
  Every tool stays reachable and keeps its shortcut.

### M4. Chat actions  (pictures: mix-chat-menu, mix-archived, mix-delete)

- [ ] **M4.1** The chat menu gains Stop (only while working), Rename (F2), Keep on top, and Switch provider.
  The same menu opens from a tile's "…" button and by right-click on a tile or a tree row.
- [ ] **M4.2** Archive shows an Undo note for a few seconds.

### M5. Provider picker  (pictures: mix-providers, mix-switch-provider, mix-add-account, mix-local-models)

- [ ] **M5.1** One compact panel: a slim column of provider marks (ring = what is left this week, dot =
  update available, dim = not signed in), then small account rows (name, plan, 5-hour left, week
  left), then large model rows with their own ring, then Effort.
- [ ] **M5.2** Add account on every provider that supports several accounts, in the panel itself (name,
  then sign-in or API key). Providers that cannot: the row explains why instead of failing.
- [ ] **M5.3** Rings show only limits the provider reported; no reading, no ring. Amber at 20 % left or less.
- [ ] **M5.4** Picking a model switches at once (provider switches keep the existing hand-over summary).

### M6. The Orchestrator names a chat

- [ ] **M6.1** When the Orchestrator speaks about or acts on a chat, that chat's tile and bar icon light up
  softly until it moves on.

### M7. Wrap-up

- [ ] **M7.1** `docs/USER-GUIDE.md` and `docs/CODEMAP.md` updated; `docs/mac-plan.md` §1 and §10 if a
  platform-specific part was touched.
- [ ] **M7.2** Full checks green; a walk through every smoke mode above with screenshots.

## 3. Log

(Each finished item gets its evidence here or after its checkbox.)
