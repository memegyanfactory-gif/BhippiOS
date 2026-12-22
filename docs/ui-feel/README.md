# How Bhippi OS feels, and how it could feel

Written 2026-12-22 for v0.1.42 planning. Suggestions only: no app code was changed. The owner picks a direction before any UI work starts.

**Open [`index.html`](index.html) first.** It opens on the owner's mix, a small working prototype, and also shows three directions on six screens (1, 2, 6 and 12 chats, Home, and a chat with tools), with a slider that compares each one with the app today. The same pictures are in [`img/`](img/).

Goal, in the owner's words: "very nice and very home-like", dark, "something new", "not cluttered, clean", "very relaxing to use".

## In short

- The app is tidy, but it shows almost everything it can do, all the time. A single chat has about 60 things to press on screen ([today-chat](img/today-chat.png)). The Hearth mockup of the same chat has 26.
- The greys have no warmth at all, by design (`docs/design-reference.md`: "no warm tint"). Pure grey with bright blue and red reads as a machine.
- **Recommendation: the owner's mix** (next section). It started from Hearth, my first pick, and replaces it.

## The owner's mix

What the owner asked for on 2026-12-22 after seeing the three directions: Lantern's floating side bar, Hearth's 12-chat grid, chat counts and a tree per project, proper chat actions, provider and account switching, the Orchestrator speaking, and **today's blackish gray instead of warm brown**.

| Part | What it does in the mockup | Picture |
|---|---|---|
| Floating bar | One icon per project with its number of chats. Green is working, amber needs you | [mix-twelve](img/mix-twelve.png) |
| Project tree | Click a project: its chats on a git line, helpers branching off. It floats, or stays open when pinned | [mix-tree](img/mix-tree.png), [mix-tree-pinned](img/mix-tree-pinned.png) |
| Chat actions | Stop, rename, keep on top, switch provider, new sub-chat, hand off, archive, remove worktree, delete | [mix-chat-menu](img/mix-chat-menu.png) |
| Archive and delete | Archive can be undone, and archived chats sit at the foot of the tree. Delete asks first and warns about changes that were never committed | [mix-archived](img/mix-archived.png), [mix-delete](img/mix-delete.png) |
| Providers | Claude Code, Codex, Antigravity, Gemini CLI, OpenCode, Kimi Code, Grok Build and Open Models in one compact panel. A circle shows what is left for each provider, account and model (amber at 20% or less). Picking a model switches at once | [mix-providers](img/mix-providers.png), [mix-switch-provider](img/mix-switch-provider.png), [mix-local-models](img/mix-local-models.png) |
| Add account | On every provider: a name, then sign in or an API key where the provider takes one. Open Models adds another PC instead | [mix-add-account](img/mix-add-account.png) |
| Orchestrator | Drops from the top: ready, listening, thinking, speaking, working, needs you. The orb uses the same motion as `app/src/shell/orb.rs`; words light up as they are said, and so does the chat being named | [speaking](img/mix-orchestrator-speaking.png), [listening](img/mix-orchestrator-listening.png), [working](img/mix-orchestrator-working.png), [asking](img/mix-orchestrator-asking.png), [ready](img/mix-orchestrator-ready.png) |

New compared with the app: the bar and tree layout, "Keep on top", "Stop" and "Rename" in the chat menu, answering a question on the tile, the provider logo on each tile, and a chat lighting up when it is named. The rest exists today and gets a new look.

**What the app can and cannot back up today** (read from `accounts.rs` and `limits.rs`):

- Adding accounts works for Claude Code, Codex, Gemini CLI, Kimi Code and Grok Build (Grok by API key only; Gemini, Kimi and Grok are from their documentation, not tried live). Antigravity and OpenCode only support their own single sign-in, and Open Models only runs on this PC, so "Add account" there is new work and may depend on those tools.
- The app has limits only when a provider reports them. Claude can report a separate weekly limit for some models; other models would show their account's circle. A provider that reports nothing shows no circle.

Made up in the mockup: account names, plans, limits, chats and spoken words. Provider names come from the code. Model names are examples, not a current list. There is no real sound, and sign-in, settings and icon pages are not drawn.

In the real app the Orchestrator hangs from the top of the screen, not of the window. In the mockup it covers the top of the grid while open.

## What feels cluttered, cold or tiring today

| Screen | What I see | Picture |
|---|---|---|
| Top bar | 18 icon buttons without names, always shown, though most evenings need two or three | [today-chat](img/today-chat.png) |
| Sidebar | With a project open it is two columns wide and repeats the project's name. Project names are cut ("Demo Pr…", "Second …") while a folder path and branch get full chips | [today-chat](img/today-chat.png) |
| Chat header | Two lines: provider, account, state, name, project, branch. With two chats open, the same "5-hour 81% · Weekly 10%" chip shows twice | [projects-and-chats](../screenshots/projects-and-chats.png) |
| Transcript | A grey "Ran 1 command, used 4 tools" line sits between nearly every paragraph, often with tiny thumbnails too small to read. "1 failed" is red even when the agent recovered and moved on | [mission-control](../screenshots/mission-control.png) |
| Composer | Eight controls in every chat, so two chats show sixteen. Stop is a solid red disc, the brightest thing on screen during normal work | [today-chat](img/today-chat.png) |
| Several chats | All panes are equally bright, and split by hairlines. Nothing says where to look | [today-home](img/today-home.png) |
| Session panel | Environment, Context and Changes can show twice, side by side, with two "View diff" and two "Create PR" buttons. This looks like a mistake rather than a choice | [today-session](img/today-session.png) |
| Background tasks | "Finished 58 · 6 failed" keeps old failures in red. Task names are cut, and the stop buttons are bare white squares | [background-tasks](../screenshots/background-tasks.png) |
| Mission Control | Five cards of the same weight, four of them idle; "0 queued · 0 waiting for you" reports nothing | [mission-control](../screenshots/mission-control.png) |
| Usage | Nine cards or groups at once, with the same green chart line in most of them | [usage](../screenshots/usage.png) |
| Diff, terminal, editor | Good and calm on their own. A new file fills the diff with solid green, which is tiring at night | [diff](../screenshots/diff.png) |
| Settings | 18 or more pages in the list. Three Glass rows show even when Glass is off. Voice lists every speaker as a separate button | [today-settings](img/today-settings.png), [settings-voice](../screenshots/settings-voice.png) |
| Home | One correct question on an empty grey page. No greeting, nothing to return to | [today-home](img/today-home.png) |
| Orchestrator bubble | Floats over the bottom-right corner of every screen, including over panel content | [terminal](../screenshots/terminal.png) |

Worth keeping: the pixel project icons (the warmest thing in the app), the logo, the git-graph lines, the 760 px reading column and the rounded composer.

## Three directions

**Hearth: the app you know, in evening light.** Warm charcoal, a faint lamp glow, same layout with far fewer buttons. Medium size.

**Lantern: one lit page in a dark room.** One floating chat, small shapes at the edges, other chats as one-sentence cards. The boldest and the largest change.

**Moss: a quiet garden that tells you only what matters.** Green-grey, no boxes or lines. The sidebar lists what is waiting, working, finished and resting, instead of projects. Medium to large.

They can be mixed; the owner's mix above takes its bar from Lantern and its grid from Hearth.

| Departure from Nexa or an earlier rule | Hearth | Lantern | Moss |
|---|---|---|---|
| Warm or green-grey instead of neutral near-black | yes | yes | yes |
| Tool row folded into one pill | yes | yes | yes |
| Gap around the working surface (Nexa runs flush) | yes | yes | no surface |
| No second sidebar column or connector to it | yes | yes | yes |
| Projects are not the main list | no | icons only | yes |
| Serif type for the title and greeting (today: one sans-serif family everywhere) | no | yes | no |

Kept in all three: green `#3BE47A` only for live work, the Branch B logo, icon buttons with tooltips, grouped surfaces, original artwork. The dusk scene is a small drawing on Home, not a wallpaper.

## With 6 chats, 12 chats and several panels

Added after the owner asked how many chats would look. Today every chat keeps its own full message box, so the boxes take more room than the conversations. With 16 chats open, seven fit and the rest scroll ([today-12-chats](img/today-12-chats.png)). Nothing marks the chat that is waiting for an answer.

| | 6 chats | 12 chats | Chat with tools |
|---|---|---|---|
| **Hearth** | Even grid, three by two. The chat you are in is bright and has the message box | Even grid, four by three, with one message box along the bottom | Browser, Changes and Terminal as separate soft panels, all visible |
| **Lantern** | One large chat and five cards | One large chat and eleven small cards; click one to swap | One tool at a time, with tabs |
| **Moss** | A list by state, up to two chats open | The same page with a longer list | Changes or Browser on top, Terminal below |

Pictures: `img/<direction>-six.png`, `-twelve.png` and `-tools.png`.

- **To watch many agents at once, Hearth is best.** It is the only one that shows the words of all 12.
- **To stay calm with many agents, Moss is best.** It puts the ones waiting for you first, and barely changes between 6 and 12.
- In all three, amber means "needs you" and green means working. In Hearth, and in Lantern with 6 chats, short questions can be answered without opening the chat.
- The 12-chat grid is drawn for a 1600 by 960 window. In a smaller window it should drop to three columns and scroll, rather than shrink the text.

## Details that apply to any direction

**Colour.** All three palettes were checked against the same pairs as the app's own contrast test (`theme.rs`), and pass. Reading text is slightly softer than today and small text slightly clearer:

| | Today | Hearth | Lantern | Moss |
|---|---|---|---|---|
| Reading text | 13.5 | 12.8 | 12.8 | 12.9 |
| Quiet text | 6.0 | 6.6 | 6.6 | 6.8 |
| Faintest text | 4.8 | 5.2 | 5.2 | 5.3 |

Hearth: page `#221E1B`, sidebar `#1B1815`, raised `#2C2723`, selected `#39322C`, text `#EAE1D6`, quiet `#B8AC9F`, faint `#A3978A`, links `#E0B486`, switches `#B0713C`, red `#E3735C`. The full sets are in the `PAL` value inside `index.html`.

**Type.** Labels go from 13 to 14 px, small notes from 12 to 13, chat text from 15 to 15.5 with a little more line height. Use Segoe UI Variable where Windows has it, with Segoe UI as the fallback.

**Space.** Separate things with space and tone before lines. Bigger corners (20 on the page and composer) and 38 px rows.

**Shown only when needed.** Usage appears near a limit (I suggest from 70%). Branch, account and context sit behind the chat's "…" button. Version shows only when an update is ready.

**Motion.** One slow breath (4 seconds) on the live dot, and nothing else moving at rest. Panels keep their 200 ms. The splash should fade into the page colour of the direction that is chosen; for the mix that is today's gray.

**Home touches.** A greeting that follows the clock, your last three chats in plain words, and a scene that could change with the time of day. The pet could later be the cat on the sill.

**Orchestrator.** In the mockups the logo opens it (double-tap Ctrl still works), so nothing floats over content. That is a suggestion of its own and easy to leave out.

## Ranked: most calm for the least work first

Small is a change in one or two places, medium touches one area and its tests, large changes how the window is built. These are my estimates from reading the code, not measurements.

| | Change | Size | Notes |
|---|---|---|---|
| 1 | Warm evening palette, as an extra theme beside Dark (optional: the owner prefers today's gray) | Small | Colours live in one file and the app already has a theme picker. Some panels, mainly the editor, have colours of their own to tune after |
| 2 | Red only when you must act | Small | Recovered failures go quiet; Stop becomes a calm button |
| 3 | One-line chat header; usage hidden until it matters | Small | Usage stays in the Usage panel and behind "…". This changes ui-fixes U5.3, where the owner asked for the composer's ring to be always shown |
| 4 | Fold the top bar into three pinned tools and "All tools" | Medium | See [hearth-all-tools](img/hearth-all-tools.png). Shortcuts stay |
| 5 | Quieter composer, eight controls to five | Small to medium | Commands and QA move into "+"; typing `/` still works |
| 6 | One line per stretch of agent work | Medium | Opens to today's full steps |
| 7 | A Home that greets you | Medium | Needs the final drawing |
| 8 | Calmer many-chat view | Medium to large | One message box, other chats dimmed (text stays above the 4.5 contrast limit), "Needs you" easy to spot |
| 9 | Floating project bar with a tree | Medium to large | Chat counts on every project; click for the tree, pin it to keep it open |
| 10 | Fewer rows in Settings | Medium | Glass rows only with Glass; device menus instead of button stacks |
| 11 | Lantern's single page or Moss's news list | Large | Only if that direction is chosen |

Items 2 and 3 together would make a good small first step, then 9 and 8 for the mix. The doubled Session cards are a separate small fix.

## How this was checked

- "Today" pictures in `img/` were captured on 2026-12-22 from an existing v0.1.40 test build with demo data; folder paths are painted out. Nothing was built, because another build was running. The 6 and 12 chat "today" pictures show 7 and 16 chats, the numbers the test mode offers. Pictures in `docs/screenshots/` come from v0.1.19 to v0.1.39, so small details there may have changed since.
- The mockups are web drawings, not the app. The lamp glow is a round gradient; GPUI 0.2.2 only has straight ones, so the app would need a small still picture or a soft shadow for it. How it looks in the real app is `[unverified]`.
- The mockups show Changes, Terminal and Browser only as simple panels. The editor, Usage and Settings are not redrawn.
