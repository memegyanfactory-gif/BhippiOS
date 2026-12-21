# Live chat widgets and reliable chat routing

Approved for implementation by the BOSS. First milestone: saying “I'm going swimming, start a timer” starts one stopwatch in the current conversation. Both clients display and control the same elapsed time. A later “pause my timer” changes that original card.

## What the BOSS should be able to do

Imagine this conversation. All lap times here are illustrative.

| What happens in chat | What the BOSS sees |
| --- | --- |
| “I'm going swimming, start a timer.” | A running timer appears. The BOSS can stop it with wet hands using one large control. |
| “Track my laps too.” | The same surface gains a Lap button and a list. The elapsed time survives the change. Timing begins for laps when lap tracking starts. |
| After three recorded laps of 40, 45 and 50 seconds, “Show me how I'm doing.” | The AI adds a lap-time chart bound to the list. Recording another lap updates both views. A tap selects a point and highlights its row. |
| Tap the third point and say “Why is this high?” | “Lap 3 took 50 seconds, 7.5 seconds longer than the average of your first two laps (42.5 seconds). I only have lap times, so I can’t tell what caused the difference.” The selected point and comparison rows stay visible. |
| “Actually that included a break. Exclude it from my average.” | The chart marks lap 3 as excluded. The average changes from 45 to 42.5 seconds. A reversible edit preserves the original time and the BOSS’s reason. |
| Open the conversation on the phone and ask “What counts toward this number?” | Both clients show the same saved exclusion. The answer identifies laps 1 and 2 and the averaging rule used in the current revision. |

## Questions that determine the design

**When should the AI create something?** Create a surface when the request benefits from a repeated action, a comparison, or an editable result. A direct factual question usually needs one sentence. Act immediately when “start a timer” is clear. Ask a focused question when different interpretations change the result, such as whether “pace” means seconds per lap or seconds per 100 metres when lap distance is unknown. Offer only choices the host can perform.

**How can it invent an interface for an unforeseen request?** Give the agent a catalog of composable controls, collections, charts and bounded operations. Let it describe layout, bindings and actions with stable component IDs. A swim log can bind a button, table, selection and chart to one lap collection. Validate the whole proposed edit before applying it. Preserve unrelated components, state and keyboard focus. When a requested operation is unsupported, say which part is available. This follows the native catalog approach explored by [A2UI](https://a2ui.org/).

**How does the AI know what “this” means?** On the next turn, include the originating chat, active surface, revision, focused component, selected record IDs, metric, units and visible filter. Keep transient focus per client so a desktop selection cannot redirect a phone question. If the referenced revision has changed, resolve the selection by stable ID and disclose relevant changes. Ask which item the BOSS means if the target disappeared or is ambiguous. Selections can drive linked views, and a host can update model context independently of asking for a response. [Vega-Lite selections](https://vega.github.io/vega-lite/docs/selection.html) · [MCP Apps bridge](https://apps.extensions.modelcontextprotocol.io/api/classes/app.App.html)

**What makes an explanation checkable?** Have the host compute the displayed value and expose its inputs, units, aggregation, exclusions, source and revision through a scoped read. Give the agent the same result that drove the chart. Distinguish measured facts, user annotations and possible interpretations. When the evidence is thin, answer the measurable part and identify what additional observation would settle the question. [Google PAIR on explainability](https://pair.withgoogle.com/guidebook-v2/chapter/explainability-trust/)

**Which actions should speak back?** Hover, animation and each timer tick stay local. A committed lap or edit updates durable state. Selection updates context for the next question. An explicit “Explain selection” or form submission can start one turn. Send only the relevant selection and retrieve more rows on demand. This keeps the AI responsive without a paid call for every gesture. [MCP Apps overview](https://apps.extensions.modelcontextprotocol.io/api/documents/overview.html)

**What counts as passing?** After the first timer milestone, run the walkthrough on desktop and phone. Assert the timer survives adding controls, a fourth lap appears in both views, and selecting a different point changes the answer. Use a separate three-lap fixture for the exclusion and undo assertions. Verify the host returns 45, 42.5 and 45 seconds respectively. Change a row while a question is pending and check the answer names its revision. Repeat with an empty collection, missing distance, an interrupted edit and two clients selecting different laps. Count model turns while tapping Lap and dragging a chart selection. Expect zero until a question is submitted.

## Research and design choices

| Reference | Pattern to carry into Bhippi |
| --- | --- |
| [ChatGPT Canvas](https://openai.com/index/introducing-canvas/) and [Claude Artifacts](https://support.claude.com/en/articles/9487310) | Both give follow-up edits a recognizable target beside the conversation. Keep the same identity when a Bhippi card changes inline. |
| [OpenAI Apps SDK](https://developers.openai.com/plugins/build/chatgpt-ui) | A tool can return structured data and associate a view with its result. Keep a useful textual result for clients that cannot render it. |
| [Claude and MCP Apps](https://modelcontextprotocol.io/extensions/apps/overview) and [MCP-UI](https://mcpui.dev/) | HTML resources run in sandboxed frames with a host-mediated bridge. Treat every action across that boundary as an untrusted request. |
| [Vercel AI SDK UI](https://ai-sdk.dev/docs/ai-sdk-ui/generative-user-interfaces) | Tool states select application components. Show a reserved loading row during streaming and enable controls after validation. |
| [Google A2UI](https://a2ui.org/) | A component catalog can render the same declarative surface natively on different clients. This suits GPUI and the phone web client. |

## Integration

Desktop folds events in crates/bhippi-ui/src/transcript.rs. The turn grouping in crates/bhippi-ui/src/chat_view/turns.rs distinguishes folded steps from visible answers. Introduce a stable widget item at the creation position and keep it visible after turn completion. Repaint its mounted card on change. Phone projects transcript items into rows in crates/bhippi-phone/src/views.rs and renders them in itemHtml in crates/bhippi-phone/web/chat.js. Add a typed row and keyed update after coordinating the renderer handoff with Luna. Keep focus and in-progress form input across refreshes.

## State, actions and isolation

The host owns a versioned record keyed by chat and widget ID with kind, creation event, revision and validated state. Expose create, list/read and typed update operations to chat agents. Bind chat scope to the caller. Resolve a follow-up against current records and ask which timer when multiple targets fit. Use the same reducer for AI commands and button actions. Persist action ID, state and event together before acknowledging. Duplicate IDs return the prior result. Stale revisions return current state for reconciliation. Reconnect from a snapshot and apply later revisions in sequence. History replay never executes an action.

For a running stopwatch persist elapsed time at last start plus host start timestamp. Each visible client interpolates from host elapsed time using a monotonic clock and resynchronizes after wake or reconnect. Stop freezes elapsed, Start resumes, Reset stops at zero. Repeated starts have no effect. Define clock rollback behavior and test restart across a wall-clock change. Send committed interactions as compact structured events, with an explicit submit action for forms. Local ticks, typing and sorting require zero AI turns. Queue a requested AI response once per committed submit.

Accept a fixed catalog of typed data. Bound nesting, text, row counts, event rates and payload bytes before allocation. Reject unknown commands and versions with a readable fallback. Use text nodes for model strings. Widgets receive neither host handles nor file paths, secrets, network access, executable expressions or arbitrary markup. Scope every phone mutation to the authenticated session and authorized chat. If external HTML becomes necessary, require a separate reviewed design with an isolated sandboxed iframe, deny-by-default CSP for scripts, connections and resources, validated message source and a narrowly scoped bridge. Keep native widgets independent of that extension.

## Voice and delegated chat selection

The Orchestrator prompt in crates/bhippi-core/src/orchestrator.rs asks for cheaper models for mechanical work. Its own launcher in app/src/shell/orchestrator.rs checks disabled providers and binds the saved model to its provider. Verify delegated spawn and phone entry points independently. The reported failure's exact cause remains unverified.

Continue the current chat for ordinary dictation and widget actions. For an intentional new chat, resolve the provider/model pair at dispatch against enabled, installed, authenticated providers and their currently available model catalogs. Filter for required capabilities and budget. Honor an explicit provider, model or effort first. If unavailable, preserve the draft and show the reason and available alternatives. In automatic mode choose the lowest estimated cost among suitable pairs using current pricing, expected input/output and supported low effort. Treat unknown prices as unknown. Refresh stale availability once on rejection. Retry only before delivery is acknowledged and deduplicate by request ID. Report the resolved pair and distinguish starting, accepted, running and failed. A created chat ID alone does not establish delivery.

## Phased work and evidence

- [x] Implement shared stopwatch transitions and lap averages. Evidence: `cargo test -j 3 -p bhippi-protocol stopwatch` passed both the reload/resume and reversible exclusion tests.

- [ ] 1. Trace final speech, manual new chat, delegated spawn and first delivery. Share the resolver across paths. Test missing executable, expired login, disabled provider, stale model, explicit override, budget, duplicate voice final and launch failure. Assert a timer request in an existing chat creates zero chats.
- [x] 2a. Versioned schema and catalog limits (`bhippi-protocol/src/widgets.rs`: timer, table, checklist; one `WidgetCommand` for the AI and buttons; bounded rows, columns, items, text and widgets per chat). Storage migration `chat_widgets` with revision checks. Evidence: `widget_edits_are_scoped_and_reject_stale_revisions` (duplicate create, stale revision, cross-chat read, cascade on chat delete), `widgets_round_trip_through_json`, `ids_are_short_and_plain`; the phone answers an unknown command with an error (`session.rs` `"widget"`).
- [ ] 2b. Still to test: restart across a wall-clock change, concurrent stop/reset from two clients at the same revision, interrupted streams and legacy transcripts.
- [x] 3a. Timer vertical slice in both clients. Each change goes through `ChatHub::widget_command` (store lock, revision check) and is written into the chat's log as `AgentEvent::Widget`; both clients draw the card from it, so a reload replays it. Evidence: `chat_timer_is_scoped_to_the_caller_and_pauses_on_request` (AI start, then "pause my timer" as `stop`; revisions 1, 2, 3 in the log); `a_widget_card_stays_where_it_was_made_and_updates_in_place`; smoke `widgets_check` (a card's Pause through the workspace reaches the store, a stale press is refused, the card shows the new revision: `"widgets":{"revision":3,"paused":true,"card":true}`, `"failures":[]`); desktop smoke screens `chat-widget-timer` (two captures 3.5 s apart: 01:39.7 then 01:43.3) and `chat-widgets`; phone `examples/widget_look.mjs` against `examples/widgets.rs` in headless Chrome at 390×844: the timer counts, Pause goes phone → desktop store → phone, a paused timer stays still, the card is still paused after a reload.
- [ ] 3b. Still to check: voice creation, a physical phone reconnecting, and a desktop restart with a running timer.
- [x] 4a. Editable sortable tables with stable row ids and checklists with per-item updates, as AI tools (`chat_table`, `chat_checklist`) and cards on both clients (click a column to sort, click a cell to edit, `+ Add row`, tick an item). Evidence: `table_sorts_numbers_keeps_row_ids_and_edits_by_id`, `checklist_toggles_by_id_and_rejects_foreign_commands`, `chat_table_and_checklist_edit_by_stable_ids`; phone check: an item ticks through the desktop, a column sorts both ways, the ticks survive a reload.
- [ ] 4b. Still to test: keyboard focus while a card updates, edits from both clients at once. Then charts, counters, forms, bounded calculators, dashboards, progress and catalog-based games.
- [ ] 4a. Deliver composable surfaces, linked selections, scoped evidence reads and reversible edits. Run the swim-log conversation and numeric acceptance checks above before calling dynamic charts complete.
- [x] 5a. Theme tokens, grouped icon controls with tooltips (new `Flag` and `Timer` icons), label / value lap rows, the transcript's reduced-motion-aware entry animation on desktop and a `prefers-reduced-motion` one on the phone, a visible error row on a refused change, 48 px phone buttons. A running timer redraws every 100 ms only while its card is rendered; ticks write nothing. Evidence: the screenshots above; phone check "nothing sticks out sideways".
- [ ] 5b. Still to measure: scrolling and idle work against the same transcript without widgets.
- [ ] 6. Capture the timer, editable table and checklist on desktop and a physical phone. Desktop (Windows, dark) and a phone-sized headless Chrome are done (2026-12-21). A physical phone, light theme and a live AI turn calling the tools are still [unverified].

Known conflict (left alone on purpose): `spawning_an_agent_that_is_off_falls_back_and_says_so` in `crates/bhippi-mcp/src/chats.rs` expects a disabled sole provider to still spawn, which contradicts step 1's rule.
