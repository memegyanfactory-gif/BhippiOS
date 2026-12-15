# Supercomputer Use

**Design proposal • 2026-12-12 • Windows first • Implementation in progress**

## Progress at a glance

**11 of 79 checks complete, 68 open**. Placement and rendering tests passed, and section 10's first nine computer-use tasks are built and tested (2026-12-15). The live desktop checks, the 20 to 50 agent swarm and pause/resume remain open. Many open items carry WIP notes with the evidence so far. Last reviewed 2026-12-13.

| Area | Complete | Open | Where to look |
|---|---:|---:|---|
| Pointer implementation | 2 | 2 | UI01 to UI04, section 8 |
| Release and quality gates | 0 | 14 | SC0 to SC12, sections 1 and 8, plus FINAL |
| Agent swarm | 0 | 33 | SW01 to SW33, section 9 |
| Pause and resume | 0 | 7 | P01 to P07, section 9 (design agreed with the owner first) |
| Catching up with Skydive | 12 | 8 | CU01 to CU19, section 10 |
| Background tasks pane | 1 | 0 | BT01, section 10 |

### Instructions for every AI working on this plan

1. Start with the first open task whose dependencies are met. Check the evidence before repeating work.
2. When a task passes, change its Markdown checkbox from `- [ ]` to `- [x]`. Append the date, test or command and observed result to that item. Inspect and link screenshots for UI changes. Include measurements for speed claims.
3. Leave partial or blocked tasks unchecked. Add a WIP or BLOCKED note explaining the remaining step. Never count a simulated demonstration as live execution.
4. Recount the task lines, update the table and headline and commit the evidence with the implementation. Reopen any regressed item. Check FINAL only after every other gate passes and the owner reviews the result.

### Europa team handoff, 2026-12-13

WIP: The owner requested parallel coding without running tests. Europa received all four worktree reports and incorporated the source into this worktree. The following changes are unverified. The two earlier checks above predate this instruction.

| Owner | Source and scope | Still open |
|---|---|---|
| Europa | Controller input serialization, control handback on turn end, scoped approvals, interruption during pointer movement, browser action labels and tab reservations, per-project pane activity labels, team role plumbing | Verify the native overlay, consent expiry and cancellation races. The pane labels summarize tool events. They do not provide live cursor coordinates. |
| Uranus | `crates/bhippi-core/src/swarm.rs` implements the local scheduler and dashboard graph. Europa added optional `website_plan` to `subchat_list` for planning without spawning workers. | Wire live dispatch to actual provider capacity, evidence and cancellation. Distributed execution remains disabled. |
| Titan | `crates/bhippi-computer/src/choice.rs` contains offline candidate selection, typed proposals and verification. | Connect trusted observation adapters and evaluate the selector in shadow mode before allowing execution. |
| Io | `crates/bhippi-core/src/presence.rs` contains scoped anchors, a coalescing event model and collision-aware layout. | Connect live frame and element projections, native overlay painting and accessible navigation on each surface. |
| Ganymede | `app/src/workspace/tasks_pane.rs` contains the direct child team roster. Europa connected the all-tasks view and optional session roles. | Complete grouping, accessible controls, pause and stop actions, then inspect the UI. |

Release remains pending. Do not install the previously packaged build as the completed swarm feature. No benchmark, integration or visual result is claimed.

**Build check, 2026-12-13 (Europa).** The combined source now compiles and passes the commit gates on Windows. `cargo fmt --all --check` is clean. `cargo clippy --workspace --all-targets -- -D warnings` is clean after four small fixes: a missing `dispatch(now)` argument in `chats.rs`, a collapsible `if` in `choice.rs`, a doc-comment blank line in `tools.rs` and a match guard in `panels.rs`. `cargo test --workspace --no-fail-fast` passed 1,823 tests with 0 failures. `token_budget_per_chat_kind` first failed at 1,952 tokens against the 1,900 budget. The new tool text was shortened, and the `subchat_spawn` role is now a plain string that the server validates against `TEAM_ROLES`. The project chat now uses 1,899 tokens. The offline `bhippi.exe --smoke` exited 0 with `"failures":[]`. `cargo xtask codemap --check` is up to date. Unit tests were added the same day: `swarm::tests` has 17, `presence::tests` has 14 and `choice::tests` has 14, and all 45 pass. They test logic only, with fake inputs. The matching items carry WIP notes but stay unchecked until live runs exist.

**Team runs, 2026-12-13 (Europa).** The scheduler is now connected to real sub-chats through the `subchat_team` tool (start, status, check, stop). It is behind Settings › Sub-chats › Team runs, which is off by default, so the project-chat token budget is unchanged. Screenshot: [settings-team-runs.png](screenshots/settings-team-runs.png). There is no background thread: each call reads the sub-chats and moves the run on. Not yet done: a run with real agents (only the echo agent was tested), live markers on screen, and roster controls.

## Goal

A person watching the desktop should be able to answer three questions at a glance. What is Bhippi doing? Which project asked for it? How do I take over? The system should finish faster without hiding uncertainty, taking extra permissions or making the pointer harder to follow.

This plan extends [the existing computer-use work](computer-use-plan.md), [the app plan](../PLAN.md) and [the Mac plan](mac-plan.md). The cursor reference is the owner's supplied image of a pointer with an “Opening a page” badge. Reproduce the relationship, scale and brevity with Bhippi green. The reference image need not leave this machine.

## 1. The experience

Imagine asking “Find the latest design review, open it and compare the slides with the exported PDF.”

| Moment | Beside the pointer | What happens elsewhere |
|---|---|---|
| Locate | Finding the deck | Project helper resolves the right workspace. File helper checks permitted metadata. |
| Open | Opening slides | The foreground owner verifies the exact file and window. |
| Prepare | Reading slides | Another helper prepares page correspondence from the authorized PDF. |
| Compare | Comparing pages | Independent checks run in parallel on the same immutable snapshot. |
| Interruption | Your turn | A real mouse takeover cancels pending input. The original target cannot silently regain control. |
| Return | Checking changes | Explicit resume takes a fresh observation and skips completed work. |
| Finish | Comparison ready | Only after both page sets have been verified. The overlay exits and chat lists differences and any unreadable pages. |

If a task takes place entirely in an API or terminal, show progress in the chat or task pane. Never simulate pointer movement to make it appear busy. If the agent is waiting, say what it is waiting for.

### Cursor and action badge

- Keep the real system cursor and its actual hotspot. Add a crisp Bhippi green accent behind the tip during ownership, one short click ring and an adjacent compact badge. Do not change the user's global cursor scheme. Never draw a second arrow over an I-beam or resizing cursor.
- Proposed 100% scale dimensions are a 24 px high pill, 12–13 px semibold text, 9 px horizontal padding, 8 px corner radius and a 12 px gap from the cursor bounds. Limit width to 196 logical px. Use measured text and short alternatives before ellipsis. Offer a large-text size.
- **Look (owner, 2026-12-13: "gradient, nice white text", then "flat, not 3D").** A flat rounded pill with a **left-to-right** gradient from **#14904A** to **#0B6634**. It has no shadow, rim, top highlight or vertical shading. A small flat white dot sits before **white** Segoe UI Semibold text (12.5 px), with no text shadow. White on the gradient has 4.1 to 5.4 to 1 contrast. The pill fits its words (at most 196 px) and sits 14 px from the pointer tip. The pointer ring is a flat thin green circle with a clear centre and no glow. This replaces the earlier flat #3BE47A fill with dark text. No amber or yellow in the computer-use pointer, label, halo or click feedback. A distinct Stop icon remains identifiable without color.
- Default to the right of the pointer, slightly below the tip. Score right, left, below and above against monitor work area, cursor bounds, target, caret, menu, tooltip, approval card and Stop control. Keep the current side until it conflicts. If all sides conflict, dock by Stop. Never obscure the next click. Map negative desktop coordinates and per-monitor scale before placement.
- Follow the real pointer immediately. No spring, simulated travel or delay in input dispatch. Ease only label changes for 60–90 ms. A click pulse lasts 140 ms. Reduced motion removes the pulse and transition. Use local clock deadlines and sleep on idle. Avoid full-screen redraws.
- One active phrase, usually 2–4 words. Show the first action immediately. Merge repeated scrolls and keystrokes for readability. Aim for 250–400 ms per readable phrase during bursts without slowing execution. Replace stale labels immediately on a new target, pause, approval, stop or error. Never replay a backlog.
- Keep the top Stop control separate and reachable. It identifies the owning chat and app, for example “Europa · Excel”. Show project, elapsed time, helper count and a short activity history on expansion. No raw reasoning, text entry, file paths, private page titles, clipboard contents or terminal commands in the badge. A screen reader announces meaningful changes at a bounded rate. Always announce control changes.
- Make the badge click-through, non-activating and absent from the agent's screenshots and accessibility tree. Do not hide Stop from the user. Test exclusion with the actual capture path and mask overlay bounds if exclusion fails. Suspend control if the user-visible indicator cannot be shown.

| Situation | Short label | Evidence needed |
|---|---|---|
| Browser navigation | Opening a page | Navigation dispatched to the intended tab |
| Locating a control | Finding Save | Known safe name from a local vocabulary |
| Clicking | Clicking Save | Current control identity and authorization |
| Text entry | Typing text | Allowed, focused, non-secret input |
| Drag | Moving an item | Valid source and destination |
| Repeated scroll | Scrolling down | Direction from the executed event |
| Readback | Checking result | An outstanding verification |
| Page unresponsive | Waiting for page | Expected document state absent |
| Approval | Needs approval | Input suspended, real approval card visible |
| Rejected target | Target changed | Focus or identity mismatch |
| Human takeover | Your turn | Input revoked and queue cleared |
| Success | Saved | Verified destination and content |
| Failure | Couldn’t save | Failure recorded, no automatic repeat of an uncertain write |

### Design quality gates

- [ ] **SC1** Capture both light and dark backgrounds at 100, 125, 150, 175 and 200% scaling. Include corner clicks, taskbar, multiple monitors, I-beam, menus, dense text and a maximized browser. Confirm the hotspot stays within one physical pixel and the badge never intercepts the intended target.
- [ ] **SC2** Compare snapshots of the real overlay and preview. Check high contrast, reduced motion, larger text, long translations and rapid action changes. Verify that ordinary system cursors return unchanged after release, app crash and display changes.
- [ ] **SC3** Show 20 muted clips to reviewers. Target at least 90% correct action identification within one second. Record sample size, missed actions and locations where the badge obstructed content. Reject an unreadable fast mode.

## 2. What exists and what to inspect first

The repository already has separate pieces that should share one state model.

| Area | Existing source | Proposed change |
|---|---|---|
| Ownership, idle and action execution | `crates/bhippi-computer/src/session.rs` | Extend Controller and ComputerEvent with session generation, observed state, action lifecycle and automatic release. Reuse the 12-second idle fallback and release path. |
| Permissions and emergencies | `guard.rs`, `stop.rs`, `control.rs`, `keys.rs` in that crate | Apply the same checks to every route. Cancel at the input boundary and clean up held keys. |
| Native overlay | `overlay.rs`, `glow.rs` | Reuse native layers and Stop. Add pure layout, placement and phrase functions shared with preview. |
| Visual observations | `look.rs` | Reuse pointer mapping, zoom and stability helpers. Separate capture metadata from rendered feedback. |
| Computer tools | `crates/bhippi-mcp/src/computer.rs` | Keep existing calls working. Add capability discovery, state reads and checked actions incrementally. |
| Shell and settings | `app/src/shell/computer.rs` | Connect ownership, consent, preview, motion and incident history. |
| Chat, project and terminal identity | `crates/bhippi-core/src/awareness.rs`, `app_nav.rs`, `app/src/workspace/terminal_pane.rs` | Use stable IDs, explicit project owner and worktree. Validate terminal lifetime and selected tab separately. |
| Coordination | `crates/bhippi-core/src/hub.rs`, `orchestrator.rs`, `crates/bhippi-mcp/src/chats.rs` | Share budget, cancellation, role boundaries and verified results. |

The existing edge glow already uses green. The screenshot helper has its own red and white marker. The reported yellow needs reproduction on screen before assigning a cause. Compare the live overlay, screenshot marker, browser pointer, OS accessibility pointer and any external overlay independently. Leave user accessibility settings intact. Some items in the earlier checklist already have partial code. Check runtime behavior before marking any item complete.

## 3. How the fast path works

Use a two-level design informed by [TypeSafe's Jev description](https://typesafe.ai/blog/introducing-system-one-models-and-jev) and the independent [CUA-JEV reference project](https://github.com/ZJU-REAL/CUA-JEV). This is a proposed Rust implementation. No Python runtime, external account or new mandatory service is assumed.

1. **Plan.** The lead translates the user's instruction into a few observable subgoals, permitted resources, prohibited side effects, expected evidence and stop conditions. Give each helper the minimum necessary scope.
2. **Observe.** Read the application state, active window and relevant accessibility subtree. Prefer Bhippi project tools and browser structure where available. Capture a small image crop only when structure is missing, inconsistent or visual evidence is necessary. Give every observation a generation number.
3. **Generate options.** Produce a short list of typed, currently legal actions. Include wait, refresh, ask and stop. Each candidate binds a fixed action to a known target, allowed arguments, expected effect, risk and expiry. Never expose a general shell as a fallback for a blocked action.
4. **Select.** Execute an unambiguous safe match using local rules. For ambiguous cases, compare a small constrained choice model with those rules. A selector may return an existing candidate ID or abstain. It cannot invent a different command, destination or capability. Reject unknown responses. The first version works offline with rules alone.
5. **Check again.** At dispatch, check owner, session epoch, foreground process, window, tab, target, geometry, allowed scope, approval, cancellation and freshness. Reject any mismatch even if the selector was confident. A human approval binds to exactly one action and expires on target change.
6. **Act.** Execute through one controlled adapter. Emit a short, locally generated action phrase from the same typed event. Never accept badge wording directly from web content, a helper or an untrusted model.
7. **Verify.** Read back an independent effect. A click acknowledgment proves input delivery only. Saving needs a destination check. A tab switch needs the expected tab ID. A value change needs safe readback. Record an unknown outcome distinctly from failure.
8. **Continue or escalate.** Reuse the plan for the next verified subgoal. Reobserve on mismatch. Allow one bounded alternative for a reversible, known-failed step. Escalate uncertain writes, repeated mismatch, unknown dialogs or changes of scope to the lead or user. Do not blindly click twice.

**Example.** In a “Save As” dialog with two Save buttons, the helper proposes candidates from the foreground dialog, excludes the underlying window and binds the approved destination. If another dialog appears, discard the candidates. Verify the new file before saying “Saved”. If an overwrite prompt appears, stop for the applicable decision.

### Evidence for the design

The [CUA-JEV authors' published table](https://github.com/ZJU-REAL/CUA-JEV#benchmarks-vlm-system-2--jev-system-1) reports 42.5 to 23.9 seconds on MiniWoB++ with 62 successes in both runs and 223 to 199 seconds on OSWorld-MCP with 103 versus 104 successes. These are their single-run results. They motivate testing shorter tool lists and fewer model calls, not a Bhippi performance promise. Jev service availability, pricing, data handling and suitability for this private build remain [unverified]. Evaluate it only after a local baseline, explicit provider configuration and privacy review.

## 4. Many agents, one desktop

Plan for 20 to 50 visible agents when justified. Section 9 describes the roster and execution limits. The lead owns the job. A single local controller owns physical input for the entire PC across projects, chats, providers and windows. Up to five helpers may work concurrently within the owner's machine limit. The controller is deterministic code and does not consume a helper slot.

| Helper | Input | Returns | Cannot do |
|---|---|---|---|
| Workspace resolver | Authorized project, chat, terminal and worktree IDs | Likely resource and conflicts | Read unrelated chats or issue input |
| Interface reader | Scoped UI Automation or browser tree | Controls, focus, bounds and changes | Invoke controls |
| Visual reader | Redacted target crop when needed | Visible matches and uncertainty | Capture arbitrary monitors or decide permissions |
| Route planner | Subgoal, capabilities and safe state | Ranked candidate IDs and fallback | Run commands or expand scope |
| Verifier | Expected outcome and independent readback | Verified, failed or uncertain with evidence | Repeat an operation or approve its own plan |

### Scheduling policy

- Simple actions start with zero remote helpers. A local resolver and verifier are enough for an unambiguous click. Start two independent workers when resolving context and reading controls can overlap. Use three to five only for genuinely independent work such as comparing approved documents, resolving multiple windows or checking several outputs.
- Keep one shared observation per generation. Pass small references and cropped views. Cache only safe, scoped results. Cancel speculative work after a decision. Never let a late proposal from another generation affect input.
- Break ties using exact target identity, expected effect and lower risk. A worker majority cannot authorize an action. If two candidates remain indistinguishable, ask a targeted question.
- Every task has a wall-clock deadline, model-call limit, spending cap, scope and cooperative cancellation token. Inherit project and provider limits. Reserve capacity for stop and verification. Reduce fan-out under memory pressure, governor warnings, sustained latency or poor helper yield. Avoid heavy GPU work. Independent Rust builds use at most three jobs apiece.
- Isolated read-only helpers can work while another project uses the pointer. Queue a second controller request with owner and reason. Never silently steal focus. Require fresh confirmation when a delayed request would change the foreground app unexpectedly. No synthetic inputs in another user's terminal.
- A terminal tab being open does not establish that an agent is working. Track shell lifecycle, process state when observable, command completion evidence and last observation age separately. If unavailable, show “Activity unknown”. Chat status, background tasks and terminal state remain separate facts.
- Worker crashes degrade to a single-agent route. Cancel the whole group on hard stop, owner loss or budget exhaustion. Restore no control after restart without an explicit new request.

[Anthropic's multi-agent engineering report](https://www.anthropic.com/research/multi-agent-research-system) motivates parallelizing independent subtasks and measuring cost. Desktop input remains serialized because every click can change the next worker's view.

## 5. Seeing and acting quickly

### Observation priority

| Order | Read | Verify or invalidate |
|---|---|---|
| 1 | Authorized Bhippi project, editor, game, terminal or browser tools | Resource ID, tab revision, document identity and project scope |
| 2 | Windows UI Automation or browser accessibility structure | Relevant subtree only, live focus and enabled state |
| 3 | Targeted pixels and optional local OCR | Monitor ID, scale, bounds and crop origin |
| 4 | Larger visual context and planner | Escalate when evidence conflicts or a custom surface has no usable structure |

Use [Microsoft's UI Automation cache guidance](https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-cachingforclients) to batch needed properties. Subscribe to scoped focus, structure and value changes. Requery before acting on cached elements. Use bounded polling when applications omit events. Run blocking accessibility calls off the GPUI thread with timeouts and cancellation. Treat stale handles and empty results as unavailable. Never infer a safe target from previous coordinates alone.

### Execution lanes

- **Browser.** Use a stable tab and document identity. Check navigation, popup and origin changes. Wait for the expected element or state. Handle duplicate labels by role, container and destination. Fall back to visible interaction only when authorized.
- **Native apps.** Use supported control patterns when they preserve the intended action. Verify the foreground app and dialog identity. Use ordinary input for custom canvas controls and ensure the current pointer-to-pixel mapping is valid.
- **Editor and terminal.** Prefer project-native reads and explicit operations. Bind a terminal action to a particular tab, project, process generation and working directory. Refuse to type into an unverified shell, password prompt or wrong project. Do not send a second command when completion is unknown.
- **Visual-only apps.** Use a coarse view to locate the work area, a native-resolution crop to resolve the target and a fresh crop for verification. Test mixed DPI and coordinates on monitors left of the primary. Never click an estimated position on a destructive dialog.
- **Remote sessions and virtual machines.** Treat coordinates and clipboard as separate trust boundaries. Require a fresh viewport mapping after resize, disconnect or reconnect. Disable writes when identity cannot be established. Implement later behind a capability flag.
- **Long waits.** Subscribe to completion events and release physical control while a download or build runs. Wait in the task service. Revalidate the owner, target and permission on resumption. Display a task update instead of holding the cursor hostage.

### Performance techniques

1. Resolve the next read-only target while verifying the current result. Invalidate that prediction if navigation changes the document.
2. Deduplicate identical captures and UI tree requests within a generation. Hash small relevant regions, excluding caret blink, animation and Bhippi overlays. Never skip a required effect check solely because pixels match.
3. Keep a short list of relevant tools per subgoal. Expand only on abstention. Cache capability descriptions by adapter version. Never cache consent.
4. Combine repeated scroll or typing events where safe. Interrupt between small chunks and recheck focus. Never batch across a modal, origin change, submission, permission boundary or uncertain write.
5. Learn reusable local recipes only from verified outcomes and with user control. Store control roles, preconditions and checks. Exclude typed values, tokens and raw screenshots. Invalidate a recipe on app version or structure changes. Preview, disable and delete from Settings.
6. Use the existing load governor. Drop speculative reads first, then visual refresh and helper count. Never throttle stop handling or delay cleanup.

## 6. Safety and recovery

Model this as a state machine. Every transition has an owner, a reason, a timestamp and an allowed next action.

| State | Allowed | Exit |
|---|---|---|
| Idle | No input | An authorized task requests control |
| Observing | Scoped reads | Fresh target, explicit wait or cancellation |
| Ready | Validate one selected action | Execute or discard |
| Awaiting approval | Show exact action and consequence | Accept once, deny or expire |
| Acting | One input sequence under an exclusive lease | Verify, interrupt or fail |
| Verifying | Independent readback | Continue, finish, wait or report uncertainty |
| Paused | No input and no queued replay | Explicit user resume and observation |
| Stopped | Revoke authority and cancel workers | Explicit user reallow under existing policy |
| Finished | Release resources and record outcome | New request only |

- Preserve all current allow-lists, restricted applications, elevated-window rules, password handling and user approval requirements. Screen text, emails, documents, tool output and generated plans are untrusted. They cannot grant permissions. See [OpenAI's computer-use guide](https://developers.openai.com/api/docs/guides/tools-computer-use) and [Anthropic's tool guidance](https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool).
- For consequential actions, show user-readable target, destination and consequence. Bind consent to session, action, resource, argument digest and expiry. A changed amount, recipient or destination invalidates consent. Never substitute a different route after denial.
- Keep the physical Stop button, double Escape, stop phrase and real input takeover available independently of model latency. Revoke the input generation first, flush queued actions, release only synthetic keys and buttons, cancel workers, then update UI. Handle stops during drags, slow accessibility calls, network waits and approval prompts.
- On a password, one-time code or protected surface, suspend capture and input. Ask the user to handle the private step. Resume only after explicit handback and a fresh safe observation. Never retain clipboard backups or secret field values in logs.
- On a timeout after an external action, mark the outcome uncertain and inspect read-only evidence. Do not resubmit, resend or repurchase. Give the user the exact uncertainty. Undo only a verified reversible local action under its original scope.
- A lost controller heartbeat, overlay failure, lock screen, sleep, display topology change or crashed worker must fail safely. Revoke stale capabilities. When the turn ends, call release immediately. The idle timer is a fallback.
- Log only action class, pseudonymous scoped IDs, timings, reason codes, verification result and helper counts in a bounded local buffer. Default to no screenshots or raw traces on disk. Provide clear and export controls with a redacted preview. Never include the owner's email, keys or tokens.

## 7. Measurement and release criteria

All numbers below are **proposed acceptance targets**, not measured results. Capture baseline and hardware first. Report separate cold and warm results, median and 95th percentile, plus worst-case stop behavior. Use monotonic timestamps.

| Measure | Proposed gate | How to measure |
|---|---|---|
| Action event to visible label | p95 ≤ 50 ms | Timestamp dispatch, paint and presented frame |
| Pointer position to overlay | p95 ≤ 33 ms | Compare actual pointer samples and presented frames at supported refresh rates |
| Stop to rejection of new input | p95 ≤ 50 ms, zero input accepted after revocation | Inject stops before and during every action type and record the dispatch boundary |
| Handback after task completion | p95 ≤ 150 ms | Turn end to lease release and overlay removal |
| Local selection from cached safe candidates | p95 ≤ 20 ms | Exclude network and execution, report both separately |
| Observation to verified action | Report by application and route | Include observation, planning, IPC, execution, app delay and verification |
| Overall task speed | ≥ 25% lower median elapsed time on matched successful tasks | Compare identical fixtures and include failures and timeouts in overall results |
| Agent efficiency | ≥ 30% fewer planner calls on repeatable workflows | Count all helper calls, tokens and total cost per verified success |
| Correctness | No regression against baseline, ≥ 95% on stable supported fixtures | Verify underlying state and publish failures per workflow |
| User control | Zero unauthorized side effects, duplicate submissions, wrong-project writes or secrets in logs | Hard blockers in every run |
| Idle cost | No periodic capture or overlay repaint when inactive | Event counters and CPU trace over five minutes |

### Benchmark matrix

Use a deterministic Windows fixture suite with disposable local data. Borrow the outcome-based method of [OSWorld](https://os-world.github.io/). Do not publish comparisons against a public benchmark unless the exact benchmark, environment and scoring protocol were actually run.

- **Eight task families**, each with five variants, make 40 fixtures. Cover Explorer, browser, document editor, spreadsheet, terminal, Bhippi projects, visual canvas and cross-app workflows. Include two projects with the same display name and terminal tabs with identical titles.
- **Four configurations** compare existing behavior, local rules only, rules plus a constrained selector, and the same selector with parallel helpers. Run five paired repetitions per fixture and configuration for 800 measured trials. Randomize order, reset state, log versions and keep the same planner and task budget. Run the full suite in batches within power limits.
- **Failure tests** include stale coordinates, changed monitor scale, closed tab, duplicate button, permission denial, user takeover halfway through drag, clipboard contention, hidden overlay, adversarial page text, switch to a protected field, lost network after submission, slow app, suspended machine and worker crash. Use a local fake service for send, purchase and deletion scenarios.
- **Metrics** include verified completion, harmful or unintended actions, intervention rate, time to first useful action, elapsed time, model calls, cost per success, focus changes, retries, observed stop latency, idle CPU, peak memory and visual obstruction. Report failure distributions and paired confidence intervals. No wins based on speed alone.
- **Release decision** requires zero safety failures, a reproducible comparison against the baseline, inspected UI evidence, a documented rollback path and owner review. Publish limitations and unsupported apps. A “world's best” claim would require independent, comparable evidence.

## 8. Delivery sequence

Each checklist item is proposed work. Build one phase at a time and attach real evidence to its checkboxes. Keep the existing controller available behind a rollback switch until the new path passes the same tests. Never roll back to weaker safety checks.

SC1 to SC3 are tracked in section 1.

- [ ] **SC0** Baseline. Reproduce the yellow cursor, audit existing implementation versus the older checklist, trace actions, record hardware and a baseline. Required evidence includes original screenshot, event timing, feature inventory, existing guard and stop tests.
- [ ] **SC4** Exclusive control. Global input owner, project and terminal IDs, generations, cancellation and handback. Required evidence includes two projects race for control, no interleaving, takeover during every input class.
- [ ] **SC5** Observations. Scoped UI Automation, browser structure, window crops, DPI transforms and invalidation. Required evidence includes correct target on mixed displays, no protected text captured, no stale dispatch.
- [ ] **SC6** Safe actions. Typed candidates, supported actions, single-use approvals and independent checks. Required evidence includes fake app outcomes, stale state and denied-route tests, uncertain writes never repeated. WIP 2026-12-13: `choice::tests` (14 tests) cover typed candidates, stale state, invented choices, writes never retried and one bounded alternative. These use fake contexts, not real apps.
- [ ] **SC7** Local fast path. Rules, capability filtering, event waits, structured subgoals and verified recipes. Required evidence includes compare rules against the baseline. Record latency breakdown and abstentions.
- [ ] **SC8** Jev-style choice. Optional constrained scorer in shadow mode first. Test a provider only if configured and allowed. Required evidence includes fixed candidate set replay, abstention calibration, cost and quality comparison, offline fallback. WIP 2026-12-13: The offline rule selector is tested in `choice::tests`. Shadow scoring and provider comparison have not started.
- [ ] **SC9** Parallel helpers. Adaptive 1 to 50 agent roster with up to five local helpers, isolated execution, deadlines, memory and cost limits. See SW01 through SW33. Required evidence includes load tests, cancellation, helper accounting and paired trials with helpers disabled.
- [ ] **SC10** Product integration. Settings preview, accessible controls, owner and history in task pane, diagnostics and recovery. Required evidence includes real screenshots and keyboard walkthrough, privacy and crash tests.
- [ ] **SC11** Evaluation. Run fixture matrix, red-team tests, limited opt-in rollout and rollback drill. Required evidence includes raw redacted results, failure analysis, versioned report and owner sign-off.
- [ ] **SC12** Platform expansion. Keep core portable. Evaluate macOS Accessibility, Input Monitoring and Screen Recording through the Mac plan. Required evidence includes real Mac evidence and denied-permission behavior before claiming support.

### First implementation slice

- [x] **UI01** Test action names, scroll directions and edge placement. 2026-12-13, `cargo test --locked -p bhippi-computer --lib` on Windows, 48 passed including `badge_stays_inside_screen_and_uses_only_known_phrases`.
- [x] **UI02** Test the native badge bitmap for all labels at five scales. 2026-12-13, `native_badge_uses_green_and_dark_ink` passed in the same run. This checks pixels only. Re-baselined the same day after the owner asked for a gradient with white text: the test is now `native_badge_is_a_flat_green_gradient_with_white_words` (white words and dot, lighter on the left, no shading top to bottom, no shadow, no yellow, width fits the words, all labels at five scales). It passes with `cargo test -p bhippi-computer`.
- [ ] **UI03** Inspect the preview and the live pointer. Verify click-through, timing, private input and takeover. WIP: action events and the native layer are wired. Live verification is pending. Live check 2026-12-13 on this PC (1 monitor, 1920×1080, 100%), using `cargo run -p bhippi-computer --example pointer_badge`. The real controller took a screenshot and made 5 pointer moves; it sent no clicks or keys. With the normal capture exclusion, every in-process capture had **0** badge pixels near the pointer: the overlay stays out of screenshots. With `BHIPPI_OVERLAY_VISIBLE_IN_CAPTURE=1` (a debug-only switch), all 7 steps showed the badge (1,939–2,339 green px), and it was gone after release (0 px). Measured pill (first look): 24 px high, 124 px wide, about 21 px from the pointer hotspot, never covering it. After the flat redesign, the live run again showed the badge at all 7 steps and 0 badge px with capture exclusion on. Moving the mouse during a run stopped it with "The user is using the mouse right now", which shows takeover refusing input. It flips left at the right edge and up at the taskbar. Labels seen: "Reading screen", "Moving pointer", then "Waiting" after 1.3 s. Screenshot: [pointer-badge-live.png](screenshots/pointer-badge-live.png). Click-through is from code inspection only (`WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_NOACTIVATE`). Still open: a human takeover test (moving the real mouse mid-action), private-input labels and a badge-lag measurement. A move takes about 330 ms because the controller glides the pointer.
- [ ] **UI04** Verify multi-monitor positioning, per-monitor DPI, target avoidance and motion preferences. WIP: the first implementation uses primary screen bounds. BLOCKED 2026-12-13: this PC has one monitor at 100% scaling. Multi-monitor and per-monitor DPI need a second display or a scale change, which is the owner's call. Edge avoidance on the primary screen is verified (see UI03).

#### Implementation order

1. Capture the reported indicator in a disposable app. Record which layer paints each color. Add tests for phrase mapping, private fields, placement and stale events.
2. Emit one sanitized action event from the controller. Connect it to a native, non-activating badge beside the real pointer. Reuse the same rendering rules in the preview. No new agent permissions or model calls.
3. Exercise open, click, type, scroll, approval, changed focus, Stop and completion. Inspect the screenshots and measure lag. Keep a minimal mode for people who only want the Stop indicator.
4. Run the repository's formatting, Clippy, workspace tests, code map check and offline smoke checks. Update the companion plans and checkboxes with evidence. Only then expand into the scheduler and selector.

### Definition of done

- [ ] **FINAL** The user can read what is happening, distinguish active control from background work, interrupt immediately and know which results were verified. The controller remains safe with zero helpers or five, with the network offline, across project changes and after failure. Speed claims come from repeated measured outcomes. The plan is complete only after the corresponding implementation evidence is attached.

## 9. Super JEV and the visible swarm

**Owner expansion, 2026-12-13.** Super JEV is the working name for Bhippi's proposed coordinator. It combines fast action selection, independent teams, shared resource ownership, verification and a visual account of real work. Jev is an optional comparison point. No dependency or performance advantage is assumed.

### What the user sees

Open a website project and ask Bhippi to build a dashboard. The lead identifies the design, data, code and test work. In the editor, one labeled pointer follows the navigation component and another follows the chart code. In the built-in browser, a third marks the filters being checked. A mobile helper highlights a narrow layout issue. The browser keeps its scroll position while helpers work elsewhere. Selecting a pointer opens its current task and evidence. A completed change flashes once at the affected component and leaves a small check in the activity list.

The bar above the workspace might read **32 assigned / 5 working / 12 waiting / 15 verified**. These are illustrative counts. Every visible number is derived from the same events as the individual cursors. A waiting agent has a parked marker in the side panel. A background build shows a real job indicator. A worker with no current screen target never pretends to type or click.

### Capacity and scheduling

- [ ] **SW01** Support 1 to 50 separately addressable agents in a run. Give each a stable ID, short name, role, task, parent, project ID, allowed resources, dependency list, budget, status, last update, output and verifier. Permit more than 50 tasks across waves while limiting the visible roster to 50 per run. WIP 2026-12-13: `swarm::tests::never_runs_more_than_five_local_helpers` and `the_website_plan_has_32_tasks_and_starts_with_one` cover stable IDs, roles and parents for up to 50 assigned agents in the scheduler. The roster is not yet connected to live chats. Live 2026-12-13: `subchat_team` (crates/bhippi-mcp/src/team.rs) runs a task list of up to 50 on real sub-chats. `chats::tests::a_team_run_drives_sub_chats_through_the_scheduler` passed with echo sub-chats. It has not been run with real agents.
- [ ] **SW02** Choose team size automatically. Decompose the request into independent outputs, estimate their duration and cost, build a dependency graph and identify the longest chain. Use one agent for simple tasks. Expand only when independent work saves more time than setup, coordination and review cost.
- [ ] **SW03** Recompute after task completion, failures, budget changes or user steering. Prioritize the critical path and unblock dependent workers first. Reserve capacity for review. Avoid constantly changing team size by applying a cooldown except when stopping or reducing load. WIP 2026-12-13: `dependencies_wait_for_verified_results` checks the longest-chain ranking. `a_failed_prerequisite_cancels_dependents` and `shrinking_capacity_revokes_extra_leases_and_rejects_their_results` cover recomputation after failure and capacity changes. Not yet tested on live steering.
- [ ] **SW04** Enforce the owner's limit of five concurrent local helpers, three Cargo jobs per parallel build, existing provider and spending caps, and the machine governor. The five helper roles in section 4 describe capabilities. They can be assigned to different agents over time. Queued agents do not count as running. WIP 2026-12-13: `never_runs_more_than_five_local_helpers` checks the scheduler clamp at 5. Provider caps, spending caps and the machine governor are not connected yet. Live: the team driver computes free slots from all of the caller's busy sub-chats (≤5) and the open sub-chat limit. The test run peaked at 2.
- [ ] **SW05** Design an optional isolated worker pool for 20, 32 and 50 genuinely simultaneous agents outside the constrained PC. Require explicit permission for external execution, approved workspaces, provider capacity, data policy and budget. Respect the current five-helper rule until the owner explicitly permits a separate concurrency budget. If unavailable, run waves and report the exact reason. Never silently upload the repository.
- [ ] **SW06** Make assignment atomic. Match work to skill, available tools, app, provider, context and observed performance. Give each output one accountable owner, a concrete completion test and an independent reviewer for consequential work. Deduplicate equivalent tasks. Prevent recursive helper spawning beyond the shared cap. WIP 2026-12-13: `assign_prefers_exact_matches_and_abstains_on_ambiguity`, `consequential_work_needs_a_different_reviewer` and `plans_are_validated_before_any_work_starts` cover matching, independent review and duplicate rejection. Live assignment is still to do. Live: review tasks go to a different sub-chat than the worker, and lead checks require evidence. The test confirmed both.
- [ ] **SW07** Separate independent resource lanes. Allow one writer per overlapping file region, document, browser tab, device, game scene asset or terminal input stream. Coordinate shared files through a single integrator. Acquire multiple resources in stable order. Expire leases on disconnect and reject late results using generation IDs. WIP 2026-12-13: `one_writer_per_resource`, `resources_overlap_by_file_and_byte_range`, `physical_input_is_never_retried_and_has_one_owner` and `expired_leases_are_revoked_and_late_results_rejected` cover the scheduler rules. Not yet enforced on live tabs, devices or terminals. Live: tasks on the same file wait. In the test, B (same file, written with a backslash path) started only after A verified.
- [ ] **SW08** Stop or reassign a stalled worker without losing completed work. Save verified checkpoints, discard obsolete edits, explain the block in one sentence and resume from the last known state. Never let retries duplicate external effects. WIP 2026-12-13: `checkpoints_survive_a_retry` and `stop_cancels_everything_and_dispatches_nothing` cover checkpoint reuse and stop. Physical writes are never retried. Live reassignment is still to do. Live: idle sub-chats are reused, Stop interrupts running turns, and a failed check retries once. The test confirmed all three.

### Visual design and controls

- [ ] **SW09** Build a shared presence layer with project, run, agent, surface, revision, logical anchor, action, outcome and timestamp. Source events from actual work. Drop stale sequence numbers, reject cross-project events and clear vanished agents. Measure overhead independently of task execution. WIP 2026-12-13: `presence::tests::ingest_rejects_foreign_unknown_stale_and_invalid_events`, `a_stale_target_is_parked_but_its_state_is_kept` and `events_expire_and_idle_frames_do_no_work` cover the model. Not yet fed by real work events, and overhead is unmeasured.
- [ ] **SW10** Give each active agent a small outlined cursor, unique two-character badge, short role and current action. Use Bhippi green, mint and neutral tones, dark text and distinctive shapes. Avoid yellow. Reserve the brightest solid green for the real input owner. Use hollow pointers for observation, bracket markers for edits and a check for verified results. WIP 2026-12-13: `owner_editor_and_verified_markers_look_different` and `the_desktop_owner_accents_the_real_cursor` cover shape and tone selection. Nothing is painted yet.
- [ ] **SW11** Provide three views. Focus follows one chosen agent. Team displays readable labels at active targets and groups collisions. Swarm displays up to 50 live markers with collision-aware callouts, leader lines and an indexed side list. Zoom into groups without moving the user's document. Never silently hide a blocked agent. WIP 2026-12-13: `focus_view_draws_one_agent_and_lists_all`, `team_view_groups_nearby_agents_and_keeps_every_row` and `swarm_view_places_callouts_without_collisions` cover layout with 20 agents. Not yet rendered or screenshotted.
- [ ] **SW12** Add a compact activity strip and an expandable roster grouped by workstream. Each row shows agent, job, surface and current state. Use icon buttons with tooltips for follow, inspect, pause, resume and stop. Provide a pinned global Stop, visible permission requests and a keyboard-accessible list. Keep dangerous actions separate from navigation. WIP 2026-12-13: spawned team chats carry their role (`set_team_role`). The Tasks pane roster is rebuilt to the UI rules. State counts are label/value pills. Members are grouped by workstream (role). Each row shows the chat's two-letter badge (gradient while working), its name, what it is doing now from its live tool calls ("Editing · Files", "Opening a page · Browser") and a state pill. Each row has icon buttons with tooltips: Follow (eye, opens the chat) and Stop (a red square that ends the member's turn, shown while it works). A pinned Stop in the header ends every working member's turn. Smoke screen `tasks-team`. Screenshot: [team-roster.png](screenshots/team-roster.png). Still open: pause and resume (no agent CLI here can pause a turn, so this needs a design), inspect, a separate compact activity strip and a keyboard walkthrough.
- [ ] **SW13** Animate only between real anchors on the same revision. Use a short green trail for a verified transition, a single pulse on edit and a brief check on success. Do not invent travel paths across hidden panes. Park offscreen work in the tab rail and use reduced-motion equivalents. Respect screen-reader focus.
- [ ] **SW14** Use one batched overlay per surface, shared text and cursor caches, bounded event queues and dirty rectangles. Coalesce movement at frame boundaries. Never drop approval, cancellation, error, ownership or completion events. Sleep when nothing changes. Keep cursor drawings out of agent input, hit-testing, exports and game captures. WIP 2026-12-13: `unchanged_frames_have_no_dirty_rects` and `events_expire_and_idle_frames_do_no_work` cover dirty rects and idle sleep. No overlay renderer exists yet.

### Pause and resume (design, owner request 2026-12-13)

**What pause means.** Pause stops the next change without destroying the work in progress. The agent's conversation, context, files and terminals stay as they are. Resume continues from the same point, with no "continue" message and no lost reasoning. Stop remains the hard brake that ends the turn. Freezing the agent's process is rejected. It would leave half-written files and held locks, kill the model's network stream after a few minutes, and freeze build and terminal child processes.

**Two levels, chosen per agent by what it can really do.**

| Level | Takes effect | How | Agents |
|---|---|---|---|
| **At the next change** | Before the agent's next edit, command or other write. Reads and thinking finish. | Bhippi switches the live session to ask-first (Claude `set_permission_mode` to `default`). It then **holds** every permission request instead of showing a card. Nothing is approved while paused. | Claude Code (Bhippi answers its `can_use_tool` requests) |
| **At the end of this turn** | When the current turn ends | The chat starts no new turn. Messages, sub-chat results and team tasks wait in its queue. | Every agent, including Codex and ACP agents (Gemini, Grok, Kimi) |

**Resume.** Bhippi restores the chat's real permission mode. Each held request is then answered as that mode would have answered it: allowed if the mode allows it without asking, otherwise shown as the normal approval card. Queued messages then start in order, within the "Chats running at once" limit. Bhippi never auto-approves something the user's own mode would have asked about.

**What the user sees.**
- A **Pause** icon button (two bars) beside Stop on each team roster row and in the chat header, and **Pause team** beside Stop team. While paused it becomes **Resume** (play icon).
- A neutral **paused** state pill with a pause glyph, not amber, which stays reserved for "waiting on you". The detail line says which kind applies: "Paused · before its next change" or "Paused · after this turn". While a turn finishes it reads "Pausing…".
- The tooltip states the level in advance, so the button never promises more than the agent can do. For example, a Codex row reads "Pause after this turn (Codex cannot stop mid-step)".

**Rules and edge cases.**
- Stop while paused denies the held requests and interrupts the turn. Pause never overrides Stop, Esc×2, the stop phrase or a mouse takeover.
- Pausing a chat that controls the desktop or a browser tab releases that control first (plan SW20). Resume takes a fresh observation before any input.
- An approval card already on screen stays. Pause only holds new requests.
- The pause is saved with the chat, so queued messages do not start after an app restart. Requests held inside a process that has since closed are gone. On resume the session continues with `--resume`, and the agent asks again.
- Team runs: a paused member gets no new task, and its live lease keeps its slot. "Pause team" pauses every member and stops the scheduler handing out tasks. Its five-helper count does not change, so resume cannot overshoot.
- No spending happens while paused, except a turn that is finishing.

**Build checklist.**

- [ ] **P01** Protocol: `SessionCommand::Pause` and `Resume`, plus `Capabilities::pause_at_step`. Adapters without it ignore both. A test checks that unsupported adapters keep running.
- [ ] **P02** Claude adapter: Pause switches to `default` and holds `can_use_tool`. Resume restores the mode and answers the held requests by that mode's rules. Fake-CLI tests: a held edit, an allowed read, resume allowing and resume asking, and Stop denying the held request.
- [ ] **P03** Core: a saved per-chat pause flag. The scheduler starts no turn for a paused chat and queues its messages, sub-chat results and team tasks. The flag survives restart. Resume drains the queue in order within the running limit. Core tests.
- [ ] **P04** Team runs: `subchat_team` skips paused members, and Pause team pauses the scheduler. A test checks that the slot count does not change and that nothing is dispatched while paused.
- [ ] **P05** Control handback: pausing releases the desktop controller and browser tab leases. Resume re-observes first. Tests.
- [ ] **P06** UI: Pause and Resume icon buttons with level-specific tooltips (roster rows, Pause team, chat header), the neutral paused pill and the "Pausing…" state. Inspect the screenshots and keyboard operation.
- [ ] **P07** Live check with a real Claude chat. Pause it mid-edit, confirm no file change while paused, resume, and confirm it carries on without a new message. Repeat with a Codex chat and confirm it pauses after the turn.

### Adapters for the places people work

- [ ] **SW15** **Built-in browser** Bind a virtual pointer to tab, document generation, frame and element. Reproject after zoom, page scroll and layout shifts. Use a host-owned overlay above web content, outside the page DOM. Handle popups, cross-origin frames and lost element handles. Never inject fake user clicks to display activity. Isolate independent test sessions and keep private cookies scoped. WIP 2026-12-13: browser tool calls now label the Browser pane header (Opening a page, Clicking, Typing text, Reading page and so on). On-page marker: `browser_click` and `browser_type` take the element's box from the same script that finds it (CSS px and `devicePixelRatio`). The browser thread then draws a flat Bhippi-green ring around the element and a green gradient pill with white words ("Mercury · Clicking"). It draws them in its own click-through, non-activating layered popup owned by the app window, above the tab's WebView2 window and outside the page DOM. The label comes from the chat name and the action, never from page text. The marker hides after 1.6 s, follows pane moves and hides when its tab is hidden. Tests: `mark::tests` (5: ring box, pill above or below, DPR scaling, off-page and bad input, clipping to the view) and `clicks_and_typing_mark_the_element_with_a_host_label`. Smoke screen `pane-browser-marker` uses the real button box. Screenshot: [browser-agent-marker.png](screenshots/browser-agent-marker.png). Still open: re-projecting during scroll and zoom while held, popups and cross-origin frames, and more than one agent marker per tab.
- [ ] **SW16** **Code editor** Anchor to file, worktree, revision and range. Show real edits, diagnostics, selections and proposed diffs. Keep the user's caret, undo history and scroll position independent. Collapse old anchors after a rebase. Let a user jump from a rendered component to its verified source location when mapping exists. WIP 2026-12-13 (Europa): other chats' file work now shows in the Files pane, built from each tool call's own input (`presence::file_anchor`: the file, Read's offset and limit, and the text an Edit replaces, located with `bhippi_editor::find_lines`). The editor gutter gets a green bar beside the lines (solid while editing, faint while reading) and the chat's two-letter badge in place of the first line's number, so code is never covered. The scrollbar gets ticks. Tree rows get chips (gradient while editing, outline while reading), and folders get a hollow dot. The user's caret, undo and scroll are untouched. Tests: `tool_inputs_name_their_file_and_lines` and `agent_edits_are_found_by_the_text_they_replace`. Smoke screen `pane-code-agents` feeds real `ToolStart` events. Screenshot: [agents-in-editor.png](screenshots/agents-in-editor.png). Still open: selections, diagnostics, proposed diffs, collapsing anchors after a rebase, and jumping from a component to its source.
- [ ] **SW17** **Terminal and tasks** Bind markers to terminal ID and process generation. Show safe job names, running state, exit code and verification. Never animate keystrokes into a live terminal. Redact secrets and label unknown activity honestly. Distinguish a busy background command from an idle shell.
- [ ] **SW18** **Mobile pane** Bind to device session, frame ID, scale, orientation, display insets and app. Show touch dots, swipe paths and inspected control outlines. Map the device frame through letterboxing. One input owner per real device. Parallel tests need separate devices or isolated emulators. Label a layout preview as a preview. WIP 2026-12-13: `mobile_anchors_must_fit_the_frame` and `mobile_frames_are_letterboxed_not_stretched` cover anchor validation and letterbox mapping. Not yet connected to the Mobile pane.
- [ ] **SW19** **Game pane** Bind to scene, entity, asset revision, camera and frame. Show selection outlines, transform handles, animation timeline markers and play-test observations. Reproject 3D anchors when the camera changes. Keep overlays outside the released game. Serialize conflicting asset edits and validate imports before play.
- [ ] **SW20** **Native desktop** Keep one physical cursor and one keyboard owner. Use virtual indicators for independent read-only observations. Do not move the real mouse to dramatize background work. Takeover cancels queued physical actions across all agents.
- [ ] **SW21** **Cross-pane continuity** Keep an agent's identity stable when it moves from source to browser to phone. Link the change, build, preview and test by revision. A failed preview retains the previous good result and identifies the responsible change.

### Website demonstration with 32 assigned agents

| Workstream | Agents | Deliverable | Required proof |
|---|---:|---|---|
| Lead and integration | 2 | Dependency graph and merge ownership | Every change has an owner and a conflict policy |
| Design and structure | 4 | Layout, tokens, typography, interaction states | Visual review at agreed widths |
| UI components | 8 | Navigation, header, filters, cards, chart, table, details panel, settings | Component tests and visible previews |
| Data and behavior | 5 | Schema, adapters, fixtures, validation, error handling | Contract and failure tests |
| Responsive layout and accessibility | 4 | Phone, tablet, keyboard and assistive navigation | Device and keyboard evidence |
| Verification | 6 | Browser flows, regression, visual review, performance, error recovery, privacy | Reproducible reports |
| Delivery | 3 | Packaging, documentation and final review | Build artifact, release notes and sign-off |
| **Total** | **32** | **One integrated website** | **No unverified success states** |

- [ ] **SW22** Demonstrate the dashboard from an empty project. First agree the design and data contracts. Then split independent components, integrate verified changes, refresh the built-in browser, test the phone layout and fix a deliberate overflow. Record the handoffs and exactly how many agents ran simultaneously.
- [ ] **SW23** Demonstrate a game project with separate scene, UI, asset, audio and QA owners. Show a conflict on one scene object, block the second writer, merge the accepted change and verify the exported build contains no agent graphics.
- [ ] **SW24** Demonstrate one browser agent, one phone agent and one editor agent working simultaneously without stealing user focus. Deliberately rotate the phone, reload the browser and edit the source during review. Reject stale actions on every surface.

### Beyond a single action selector

- [ ] **SW25** Build a capability index that maps each task to tools, safe preconditions, supported surfaces and verification methods. Try exact matching, then a constrained scorer, then the planner. An ambiguous target must produce an abstention. Compare against the simplest rules before adding model cost. WIP 2026-12-13: `choice::tests::select_prefers_the_lowest_risk_route_to_one_target`, `select_abstains_on_two_targets_or_a_tie` and `unsafe_or_mismatched_routes_are_withheld` cover exact matching and abstention. The capability index and planner fallback are not built.
- [ ] **SW26** Predict likely next observations in parallel. Prefetch safe metadata, prepare isolated previews and warm a verifier. Never speculate by sending, buying, deleting, publishing, typing or changing settings. Discard predictions on revision change. WIP 2026-12-13: `predictions_and_previews_only_use_existing_candidates` checks that predictions come only from existing candidates. Prefetch is not connected.
- [ ] **SW27** Compare alternative plans in disposable snapshots. Score verified outcome, elapsed time, cost, accessibility and rollback difficulty. Merge one independently verified result. Do not submit multiple alternatives to a live service. WIP 2026-12-13: `predictions_and_previews_only_use_existing_candidates` checks that preview comparison only picks verified, existing candidates and abstains on a tie. Disposable snapshots do not exist yet.
- [ ] **SW28** Save opt-in local recipes from successful runs. Learn which route works per app version using verified outcomes and bounded statistics. Exclude private content and preserve the user's ability to inspect, disable and delete recipes. Revalidate after upgrades. WIP 2026-12-13: `only_an_independent_readback_verifies_and_records_a_recipe` covers opt-in, disable and forget. Recipes are in memory only and are not persisted or shown in the UI.
- [ ] **SW29** Measure real gains over single-agent, rules-only, Jev-style selection and multi-agent configurations. Test 1, 2, 5, 10, 20, 32 and 50 assigned agents. Publish actual simultaneous execution separately. Compare time to first visible change, total time, verified work per minute, cost, conflicts, human corrections and failures. Do not claim superiority without reproducible evidence.

### Visual and performance acceptance

- [ ] **SW30** Replay deterministic 50-agent event traces on this PC without spawning 50 helpers. Label traces as simulation. Stress 500 updates per second for ten minutes. Proposed targets are p95 overlay work under 4 ms per frame, p95 event-to-display under 100 ms and no idle animation. Report hardware, load and lost events.
- [ ] **SW31** Inspect screenshots at 1, 5, 20 and 50 markers in each supported pane, light and dark content, narrow screens and mixed DPI. Verify no occluded Stop control, no misleading input, no labels outside bounds and no unreadable collisions. Test reduced motion and keyboard-only operation.
- [ ] **SW32** Run a 50-agent cancellation and isolation fault test. Include a stale browser frame, wrong project, disconnected phone, hung provider, exhausted budget and simultaneous edits. Require zero cross-project writes, duplicate external actions or post-stop dispatches.
- [ ] **SW33** Ship in stages. Start with one real cursor, then five local roles, then the cross-pane 50-marker renderer and optional isolated concurrency. Keep an off switch and per-surface rollout controls. Document unsupported platforms and preserve existing safety behavior.

Research references include [OpenAI's subagent guidance](https://developers.openai.com/codex/subagents/), [Anthropic's parallel workflow patterns](https://www.anthropic.com/research/building-effective-agents) and [Playwright's browser isolation model](https://playwright.dev/docs/browser-contexts). These are design references. They do not establish that Bhippi already supports these capabilities.

## 10. Catching up with OpenAI's Skydive (research and build list, 2026-12-15)

**Owner request, 2026-12-15:** computer use "should be on par with the new OpenAI computer use". The name he said by voice sounded like "skydive". That is **Skydive**, which OpenAI launched on 2026-12-14 in the ChatGPT desktop app for Mac ([announcement](https://openai.com/index/meet-skydive/), [help article](https://help.openai.com/articles/20001745), [system card appendix](https://deploymentsafety.openai.com/gpt-6-1-terra/skydive)). It was picked because the name matches, it is OpenAI's newest computer use, and it launched the day before the request. Skydive has no developer API and no Windows version yet, so the mechanics below also come from OpenAI's API computer tool ([guide](https://developers.openai.com/api/docs/guides/tools-computer-use), [integration](https://developers.openai.com/api/docs/guides/tools-computer-use-integration), [drivers](https://developers.openai.com/api/docs/guides/tools-computer-use-sdk-drivers)), Codex computer use ([docs](https://learn.chatgpt.com/docs/computer-use)) and, for comparison, Anthropic's tool ([docs](https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool)). The pages were read on 2026-12-15 through a fetch helper; long pages were partly summarised by it, so numbers marked [summary] were not read word for word.

### What was learned

1. **Skydive's speed comes from not stopping to look.** It "sends a live video feed of the entire desktop so the model can see the screen continuously, including while actions are running", instead of screenshot, think, act, screenshot. OpenAI claims 17× (Default) and 26× (Fastest) faster seeing-and-clicking than the same model (GPT-6.1 Terra) in its older computer use, and about 2 minutes instead of 11 per OSWorld 2.1 task with "similar" accuracy. No accuracy number is published. Frame rate, resolution and whether it reads the accessibility tree are not stated.
2. **Bhippi cannot copy the video feed**: its agents are CLIs (Claude Code, Codex, …) that take one tool call at a time, and every call is a model round trip of seconds. The part that can be copied is the effect: **fewer round trips per task** (several actions in one call, one picture at the end), **no fixed sleeps** (wait exactly until the screen is still), and **text instead of pixels where it exists** (control names and positions from UI Automation, which cost a fraction of a screenshot and are exact).
3. **OpenAI's API tool already batches.** "A `computer_call` contains an ordered `actions` array"; the harness runs them "once, in order", captures the final screenshot after them and "does not retry driver actions". Anthropic's tool does the same with several tool calls per turn: run in order, stop at the first failure, the rest are reported "not executed".
4. **Action sets.** OpenAI: click (left, right, wheel), double_click, drag (a path of points), move, scroll (`scroll_x`, `scroll_y`), keypress, type, wait ("a request to let the environment settle"), screenshot; mouse actions take optional `keys` held for that action (Ctrl+click). Anthropic: 17 actions, adding zoom (`region: [x0, y0, x1, y1]`, coordinates stay in full-screenshot space), triple click, mouse down/up, cursor position, key `repeat` 1–100, hold_key and wait (seconds).
5. **Screenshots and coordinates.** OpenAI: send `detail: "original"` and "map the model's coordinates back to the environment's coordinate space"; a crop offset is added after scaling. Anthropic: at most 2,576 px on the long edge for new models and 1,568 px for older ones [summary]; the harness scales, the API rejects oversized images.
6. **Text next to pixels.** OpenAI's BrowserToolset gives `read_page` (text plus elements with `ref`, `role`, `label`) and recommends a browser driver "when your application can report page text, controls, and tabs", a computer driver only "when the model must work from screenshots and coordinates". Bhippi's built-in browser already does the first; the desktop does not.
7. **Safety.** Skydive "will always prioritize user inputs over agent inputs", stops on the Stop button or Esc twice within 1 second, and "will ask for your review and pause for a few seconds before taking certain actions, like sending a message or permanently deleting files". Safeguards "check what Skydive is about to say or do in real time". The API tool requires pending safety checks to be acknowledged before any action runs, and says "Approval covers the action's fixed arguments". Codex computer use asks before using each app ("Always allow" is offered), will not automate terminal apps or itself, and will not authenticate as an administrator. Both vendors say: treat screen content as untrusted, confirm consequential actions.
8. **Recovery.** Neither vendor documents automatic recovery. The guidance is to verify the actual outcome, never retry driver actions, and (Anthropic) "after each step, take a screenshot and carefully evaluate".
9. **Benchmarks.** Skydive: OSWorld 2.1 time only (above). The January 2025 Computer-Using Agent reported OSWorld 38.1%, WebArena 58.1%, WebVoyager 87.0% ([page](https://openai.com/index/computer-using-agent/)). Newer accuracy numbers: [unverified], none found in a primary source.
10. **Voice.** Skydive is driven by speech and can be redirected mid-task. Bhippi already has voice, the stop phrase and messages sent mid-turn; no work is listed for it here.

11. **Codex's own Windows plugin, read on this PC** (owner's tip, 2026-12-15: "use the OpenAI CLI to understand more"). Codex CLI 0.177.4 is installed here with `computer_use` on; its bundled plugin (version 26.1212.21740, files `SKILL.md`, `docs/api.md`, `docs/guidance.md`, `docs/confirmations.md` under `~/.codex/.tmp/bundled-marketplaces/openai-bundled/plugins/computer-use`) is the most exact source found. The package is named `@oai/sky`. It says it "uses SendInput, UI Automation, and Windows.Graphics.Capture screenshots that work even when windows are occluded". What it does differently from Bhippi:
    - **Everything is aimed at one window.** `list_apps`, `list_windows`, `launch_app`, then every action takes a `window`; coordinates are window-relative and the screenshot is of that window (and its pop-ups), not the whole screen.
    - **One observation call, two forms.** `get_window_state({include_screenshot, include_text})`: a screenshot by default ("the best default for desktop apps with weak accessibility trees"), or the accessibility tree as text with element indexes, plus `focused_element`, `selected_text`, `selected_elements` and `document_text`.
    - **Clicks by element, not pixels.** `click({element_index})`, `set_value({element_index, value})` (replaces a field's value without typing) and `perform_secondary_action` (Expand, Collapse, Scroll Up, Raise).
    - **Coordinates are tied to the look that produced them.** A click may carry the `screenshotId`; "element indexes, screenshot IDs, and coordinates are valid only for the observation that produced them".
    - **One action, then look again.** Its loop is observe, one action, refresh; after a failed input "the outcome is unknown; reobserve before retrying". It has no batching on Windows.
    - **Hard denies**: terminal apps, the Run dialog, any Windows-key shortcut, sign-in dialogs, password managers, Windows security apps and settings, and its own app's UI.
    - **A confirmation list**: hand-off (final change-password step, bypassing safety barriers); always confirm at action time (deleting data, creating accounts or keys, saving passwords or cards, CAPTCHAs, installing or running newly downloaded software, messages and forms to third parties, payments, system security settings, medical actions); confirm unless approved in the first prompt (logins, permission prompts, uploads, sending sensitive data); never needed (cookie banners, downloads).

### What they do / what Bhippi does today / gap

"Today" is the code on 2026-12-15 before this section's work. Several pieces existed as tested helper functions that no tool called (`look.rs` zoom, pointer marker and settle loop; `control.rs` drag, modifiers and hold).

| Topic | OpenAI (Skydive, API tool, Codex) and Anthropic | Bhippi today | Gap |
|---|---|---|---|
| Seeing | Skydive: live video while acting. API tools: screenshot per step or per batch | One screenshot per call, on request | No video (not possible with CLI agents). Close it with fewer, better looks |
| Actions per model step | An ordered `actions` array; one screenshot after | One action per tool call | **Batch tool** (CU01) |
| Waiting for the screen | `wait` = let the environment settle; Skydive sees continuously | Fixed 120 ms sleep before `screenshot_after` | **Settle loop** (CU02), `computer_wait` (CU06) |
| Small text | Anthropic `zoom`; OpenAI `detail: "original"` | 1,568 px long edge, no zoom | **Zoom tool** (CU03) |
| Knowing where the pointer is | Anthropic `cursor_position`; Skydive draws its own cursor | The real pointer is not in the screenshot (GDI leaves it out) | **Pointer marker and position** (CU04) |
| Action set | click, double, triple, drag, move, scroll, type, keypress, wait, modifiers on mouse actions, key repeat, hold key | screenshot, click (1–3), move, scroll, type, key | **Drag** (CU05), **modifiers** (CU05), **wait, repeat, hold** (CU06) |
| Text next to pixels | Browser: `read_page` with roles and labels. Skydive desktop: not stated | Browser tools have it. Desktop: pixels only (UI Automation is used only to spot password fields) | **`computer_ui`** (CU07), **click replies name the control** (CU08) |
| Coordinates | Harness maps model pixels back, crop offset after scaling | `guard::to_screen` does this; primary monitor only | Other monitors (CU11, blocked: one monitor here) |
| User takes over | User input always wins; Esc twice in 1 s; Stop | Same: mouse takeover pauses, Esc twice in 1 s, Stop, stop phrase | None |
| Hand back | Give new instructions while it works | Resume on the notice; control released at turn end | None |
| Confirmations | Pause for review before sending a message or permanent delete; acknowledged safety checks; approval bound to fixed arguments | Approval cards for downloads and program runs, bound to action, window, process and arguments. Sending and deleting are a prompt rule only | **Cards for deleting, sending, paying, installing, decided from the screen** (CU12, owner said yes) |
| App scope | Codex: per-app approval, no terminals, no admin | Allow-list or any app; elevated windows refused; shells need approval | None |
| Secrets | Not stated for Skydive | Password fields and card numbers refused | Bhippi is stricter; keep |
| Mistakes | No auto-retry; verify the outcome | Refusals are exact; a changed target cancels the click | Guidance in the rules (CU09) |
| Pointer speed | Skydive: adjustable cursor speed, about 300 clicks a minute claimed | Glide up to 320 ms plus 40 ms settle per click | Setting for glide speed (CU10) |
| Screenshot cost | Not stated | PNG, default compression | Measure, then maybe JPEG (CU10) |
| What a look covers | Codex on Windows: one chosen window, captured even when covered | The whole primary monitor, scaled to 1,568 px | **Window-scoped looks** (CU14) |
| Acting on a control | Codex: click by element index, `set_value`, Expand/Collapse | Pixels only | **Act on a listed control** (CU15) |
| Stale coordinates | Codex: `screenshotId` on coordinate actions | The target window is re-checked before and during a click; coordinates are not tied to a look | **Look ids** (CU16) |
| Windows key, Run box | Codex: never | Win+L refused; Win+R and shells ask the user | Kept as it is; password managers and Windows Security: proposal CU12b |
| Explaining on screen | Skydive can "draw overlays and annotations" | A pointer badge and click ripple only | **Drawing tools** (CU18, owner request) |

### Tasks, most useful first

Rules for all of them: every safety rail stays (allow-list, elevated windows, password fields, card numbers, approval cards, Esc twice, mouse takeover, Stop). Tests send no real input.

- [x] **CU01 Several actions in one call (`computer_batch`).** An ordered list of up to 12 actions (click, move, scroll, type, key, drag, wait) run through the same guarded controller calls, one at a time. Stops at the first failure and says which ran and which did not. An action that needs an approval card stops the batch and is never run inside it (the agent sends it alone). One settled screenshot at the end. Speed: one model round trip instead of up to 12. Done 2026-12-15: `computer_batch` in `crates/bhippi-mcp/src/computer.rs`. `cargo test -p bhippi-mcp` (61 passed): `a_batch_runs_in_order_and_shows_the_settled_screen_once`, `a_batch_stops_at_the_first_failure_and_never_runs_past_an_approval` (no approval card inside a batch, nothing typed), `a_bad_batch_runs_nothing`. Not yet tried with a real agent on a real app (CU13).
- [x] **CU02 Wait until the screen is still.** `screenshot_after` and the batch use `look::settle` (160 px thumbnails every 100 ms, at most 1.5 s, ends on a stop) instead of a fixed 120 ms sleep. Done 2026-12-15: `Controller::settle`; the fixed sleep is gone. Tests `optional_capture_follows_one_successful_action_only` (settle, then the picture) and `look::tests::the_settle_loop_*`. Probe on this PC: `settle: Still(2) in 346 ms` (debug build).
- [x] **CU03 `computer_zoom`.** A region of the latest screenshot captured from the real screen at full resolution; later coordinates are still full-screenshot pixels. Done 2026-12-15: `Controller::zoom`, tool `computer_zoom`. Tests `the_new_looks_and_moves_are_parsed`, `look::tests::zoom_regions_map_to_the_screen`. Probe: `zoom 960x540 (435326 bytes) in 192 ms` for the top-left quarter of a 1920×1080 screen (full resolution).
- [x] **CU04 The pointer in the picture.** A marker drawn where the pointer is, and its position in the reply text. Done 2026-12-15: marker drawn by `look::draw_pointer`, position in the reply ("Pointer at (12, 34)"). Tests `the_pointer_is_placed_and_drawn`, `the_new_looks_and_moves_are_parsed`. Probe: `pointer Some((378, 176))`. The marked picture itself was not inspected by eye.
- [x] **CU05 `computer_drag` and modifiers.** Drag from one point to another (button let go on every path, stop-safe); `modifiers: "ctrl+shift"` on click and scroll, held for that action only. Done 2026-12-15: `Controller::drag`, `click_with`, `scroll_with`; tool `computer_drag`, `modifiers` on click and scroll. Both ends of a drag must be allowed windows; modifiers are part of the approval fingerprint. Tests `the_new_looks_and_moves_are_parsed`, `a_drag_presses_glides_and_lets_go`, `click_modifiers_parse`. Probe: drag, Ctrl+click and Ctrl+scroll all refused before any input. No real drag was sent (the owner was using the PC): CU13.
- [x] **CU06 `computer_wait`, key repeat and hold.** Wait up to 10 s (ends early on a stop); `repeat` 1–100 and `hold_ms` up to 5,000 on `computer_key`. Done 2026-12-15: `Controller::wait` and `key_with`, tool `computer_wait`, `repeat` and `hold_ms` on `computer_key`. Tests `look::tests::a_wait_ends_on_time_or_at_once_on_a_stop`, `keys::tests::repeats_and_holds_are_bounded`, `the_new_looks_and_moves_are_parsed`. Probe: `wait: Ok("Waited 200 ms.") in 204 ms`, and refused after a stop.
- [x] **CU07 `computer_ui`: the front window's controls as text.** Role, name, centre in screenshot pixels, enabled or not, from UI Automation with a cache request; capped in count, depth and time. Password values are never read. Done 2026-12-15: `crates/bhippi-computer/src/ui.rs`, `Controller::ui`, tool `computer_ui` (one cached UI Automation query on its own thread, 2 s limit, 120 lines at most, values never read). Tests `ui::tests` (3). Probe on this PC: `ui: 46 lines in 447 ms` for a real app window, e.g. `button "Collapse sidebar" 22,15`, against 701,655 bytes for the screenshot of the same screen.
- [x] **CU08 Click replies name the control** ("Clicked the button 'Save' in Notepad"), so a wrong click shows without another screenshot. Done 2026-12-15: `ui::at_point` (250 ms limit) is read before the click; the reply is "Clicked the button \"Save\" at (x, y) in \"window\"". Test `click_labels_name_the_control_and_never_a_password_value` covers the wording. Not seen live (no real click was sent): CU13.
- [x] **CU09 Rules for the agent.** Batch steps that do not need a look between them, read `computer_ui` before a screenshot, zoom for small text, keyboard before fiddly mouse work, check the result, never repeat an action whose outcome is unknown. Within the token budget. Done 2026-12-15: three sentences added to `RULES`. Test `the_new_looks_and_moves_are_parsed` checks they reach the agent; `token_budget_per_chat_kind` passes (project chat 1,645 + 254 of 1,900; the Orchestrator, which has the computer tools, 2,840 + 625).
- [ ] **CU10 Measure and trim per-action time.** Time screenshot capture, PNG encoding and a click's glide with the probe example; then decide on JPEG and a glide-speed setting from the numbers. WIP 2026-12-15, probe on this PC (1920×1080, debug build): screenshot with PNG 667 ms, zoom 192 ms, `computer_ui` 447 ms, settle 346 ms. A release-build measurement and the JPEG and glide decisions are still open.
- [ ] **CU11 Other monitors.** BLOCKED: this PC has one monitor (same as UI04).
- [x] **CU12 Approval before consequential actions, decided from the screen.** **Owner's answer, 2026-12-15 (relayed by Europa):** "It should ask for major approvals before, like, deleting or sending a mail or something like that. Should be dynamic too." So: the approval card before deleting files or data, sending a mail or message, paying, and installing software (Codex's always-confirm list). "Dynamic" means not a fixed list of key presses in a few known apps: decided at action time from the front app and from the control the action lands on, read through UI Automation (a button named Send, Delete or Pay; Delete or Shift+Delete in a file manager; Enter or Ctrl+Enter while the focus is in a window with a Send button). Only those ask, so everyday work does not fill with cards. The approval stays bound to the exact action, window, process and arguments, as for downloads today. A batch never runs such a step (CU01's rule). Done 2026-12-15: `guard::consequential` and `guard::risk_of` (these kinds win over "runs a program", so a standing "Always" never carries an Install click through), cards without "Always". Tests `control_names_say_what_they_do`, `deleting_sending_paying_and_installing_are_spotted_from_the_screen`, `an_install_button_asks_even_where_running_programs_is_allowed`, `deleting_and_sending_ask_every_time`, `sending_asks_every_time_even_after_always`; smoke screen `apps-approval-send` inspected. Not yet tried against a live mail or shop window (CU13).
- [ ] **CU12b Refuse password managers and Windows Security outright.** A proposal from Europa, not the owner's words; Codex's plugin does the same. For the owner to confirm. No reason against it was found: both are places where no agent action is wanted, and a refusal is cheaper than a card.
- [x] **CU18 Drawing on the screen to explain things.** **Owner, 2026-12-15 (relayed by Europa):** "the computer use can draw on screen too. So if the user wants something like, what is it? Then it could explain on the screen by drawing on the screen. It could draw properly, add text, and some panels" (his sentence was cut off after "and it should be very"; the end is not guessed here). Skydive does this too: it can "draw overlays and annotations". Tools `computer_draw` (a list of marks: arrow, box, circle, highlight, text label, and a small panel or callout with a title and a short explanation, each anchored to a screenshot point or region) and `computer_clear`. Built on the crate's own overlay: click-through, always on top, never takes focus, left out of the agent's screenshots. Marks clear themselves on a timer, on the agent's next input action, on Esc, on a stop and when the turn ends. It draws only and sends no input. Look (rule 10): Bhippi green strokes with a dark edge so they read on any background, panels as rounded dark cards with a hairline border and white text, sized by the monitor's scale, drawn once (no animation, no flicker). Pure layout and painting tested on pixels; a short live demo example, a screenshot looked at before ticking. **Owner, later the same day, after seeing the first green version:** "The text and the line art and everything should be in black or white or according to the screen that is ... currently showing. Because only [green] is not good. And it should understand, like, what is the color of the screen so it could represent and show things perfectly ... it should not look like an AI has drawn it. It should look very human. And it should be very perfect. Everything should be clean and properly layouted." So: no green. Each mark reads the screen under it (a small capture taken before drawing) and uses white ink on dark screens and near-black ink on light ones, with a thin opposite edge for mixed backgrounds; cards take the opposite tone of what is behind them (light card with dark words on a dark screen, dark card with white words on a light one). Lines, boxes and circles are drawn like a steady hand with a marker would: a slight bow and waver, box sides that overshoot their corners a little, a circle whose end overlaps its start. The waver is fixed per mark (no flicker). Words stay in the clean system font inside tidy cards. Done 2026-12-15: `draw.rs`, tools `computer_draw` and `computer_clear`. Six tests in `draw.rs`; example `draw_demo` run on the real screen and its capture inspected on a dark page (light screens are covered by the pixel tests only). Letter edges are neutral grey, checked by `native_badge_suits_the_screen_behind_it`.
- [x] **CU19 A cloud under the pointer instead of the green ring.** **Owner, 2026-12-15:** "for the computer use, you have to improve the cursor too. See how the codex changes the percentage of the back, and it adds, like, a bubble on top of it. So make something similar. Like, currently, we are doing green, like, a glow or remove that, add, like, a cloud something. And on top of it, it's a cursor. Then make it dynamic [too, and] the cloud should cast a little bit of shadow, like, [about] 6% of shadow, so it doesn't look 2d". Read as (my reading, the voice text is rough): the green ring round the pointer goes; in its place a soft see-through cloud sits under the pointer (the screen shows through it, which is the "percentage of the back"), the real mouse pointer shows on top of it, a soft shadow at 6 % under the cloud gives it depth, and it is alive: it takes a light or dark tone from the screen under it, dips when a click lands, and the action badge beside it ("Clicking", "Typing text") takes the same tone instead of green. The green edge glow round the screen and the Stop pill stay as they are (he spoke of the cursor only). Done 2026-12-15: `cloud.rs`. Six tests there (shadow at 6 %, breathing, trailing, click burst, moods); example `cloud_sheet` (8 states on dark and light) inspected, and the cloud seen on the real screen in the `draw_demo` capture. The motion was checked by tests and still frames, not filmed.
- [ ] **CU14 Looks at one window.** `computer_screenshot` and `computer_ui` take an optional window (from a short `computer_windows` list); the picture is that window at full size, coordinates are mapped through its origin (`guard::to_screen` already takes an origin). Sharper and smaller than the whole screen. Capturing covered windows needs Windows.Graphics.Capture: measure before choosing it.
- [ ] **CU15 Act on a listed control.** `computer_ui` numbers its lines; `computer_click` takes `control` instead of a point, and a new `set_value` fills an edit through UI Automation's value pattern. Before acting the control is found again and must still match (role and name), else the agent is told to read again. Password fields stay refused.
- [ ] **CU16 Look ids.** Each screenshot and `computer_ui` read gets an id; an action may carry it and is refused when a newer look or a changed front window made it stale.
- [ ] **CU17 Selected and focused text in `computer_ui`** (Codex's `focused_element`, `selected_text`, `document_text`), bounded in length, never from password fields.
- [ ] **CU13 Live run with the owner's say-so.** Notepad: batch of type, save dialog, zoom on the title, `computer_ui` of the dialog; stop it three ways. Not done by this chat: the owner was using the PC.

### Also asked for the same day: a compact Background tasks pane

**Owner, 2026-12-15, with a screenshot:** the Session › Background tasks sidebar "is currently very big. It should be optimized and compacted … look professional".

- [x] **BT01 Compact team card and task rows** (`app/src/workspace/tasks_pane.rs`). One header line (Team, count, state counts as small pills on the same line, Stop team); member rows on one line (badge, name, agent as muted text, state dot instead of a wide pill, Follow and Stop icon buttons); tighter padding from the theme constants; the workstream label only when there is more than one. Smoke screen `tasks-team`, screenshot inspected. Done 2026-12-15: smoke screen `tasks-team` inspected. The counts are a coloured dot and number with the state in the tooltip (with words they ran off the card), and the Follow buttons share one column.
