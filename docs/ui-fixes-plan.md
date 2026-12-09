# UI fixes — plan

Written 2026-12-10 from the owner's report (screenshots of the sidebar and a chat). Done before engine work starts.
Checkboxes: `- [ ]` not done, `- [x]` done, with evidence after it.

## U1. Sidebar: working projects
Owner: "the animation doesn't look nice … a light rotating around the projects … make the working projects panel sit underneath the project so it doesn't use that space … professional."
- [ ] U1.1 Remove the light that rotates around a working project's tile. Replace it with a calm, professional signal: a small steady green status dot on the tile, with a slow, subtle breathing glow only while an agent is working.
- [ ] U1.2 Remove the separate "Working projects" column beside the sidebar.
- [ ] U1.3 Show a working project's running chats **underneath that project's row** in the Projects list (indented, with status dots and "› N more"), so no extra width is used.
- [ ] U1.4 Connector lines: short, tidy git-graph lines from the project row to its chat rows, drawn once (no moving light).
- [ ] U1.5 Motion follows the app's standard timing; respects "reduce motion".
- [ ] U1.6 Smoke screenshot of the sidebar with two working projects.

## U2. Computer use
Owner: "two computer uses at once, one inside the app and one outside … show it full screen, not inside the app … a glow behind the mouse … the AI can use the computer properly."
- [ ] U2.1 Only one computer-use indicator ever shows: the full-screen overlay. Remove or suppress the in-app one while the full-screen overlay is active.
- [ ] U2.2 The overlay covers every monitor the AI acts on, is click-through, and never blocks input.
- [ ] U2.3 A soft glow follows the cursor while the AI moves the mouse; the AI's mouse moves are smoothly animated so the user can follow them.
- [ ] U2.4 Computer-use reliability improvements (see code notes below).
- [ ] U2.5 Tests for overlay state (one active indicator) and cursor-glow lifecycle.

## U3. Chat transcript
Owner: "two task cards in a single chat … both become empty … when the upper one scrolls off, the lower one shows … scrolling should be very nice."
- [ ] U3.1 Fix empty task cards when a chat has more than one task card.
- [ ] U3.2 Check the transcript scrolls smoothly with many cards; no blank frames.
- [ ] U3.3 Regression test: two task cards in one transcript both render rows.

## U4. Orchestrator
Owner: "after some time it starts blinking … it didn't know my session limits."
- [ ] U4.1 Find and fix the blinking.
- [ ] U4.2 Give the Orchestrator a tool (and context) that returns current usage and limits per agent and account (5-hour, weekly, reset times).
- [ ] U4.3 Test: the tool returns the same numbers the usage ring shows.

## U5. Usage ring
Owner: "it shows the other Claude account's limit … whatever is running or switched automatically should show that account's limit."
- [ ] U5.1 The ring shows the usage of the account the chat is actually using right now, including after automatic account switches.
- [ ] U5.2 Test: two accounts, switch, ring follows.
- [ ] U5.3 Owner (2026-12-10): the ring is always shown, for **every** provider (Antigravity/Gemini, Codex, OpenCode, Grok, Kimi …), accurate to that provider. Where a provider exposes limits, show them like Claude's; where it exposes only token usage, show that; where nothing is available, the ring says so on hover instead of disappearing.
- [ ] U5.4 Test per provider: ring data source chosen correctly.

## U6. Ship
- [ ] U6.1 fmt, clippy, tests, smoke pass.
- [ ] U6.2 Commit and push.

## Code notes
(Filled in while fixing: file paths, root causes, what changed.)
