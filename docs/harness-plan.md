# Harness plan: make Bhippi's agent harness measured, robust and lean

Written 2026-12-18 at the owner's request. Status: **proposed, waiting for the owner's OK.**

"Harness" here means everything Bhippi puts between the user and the model: the tools it gives each
agent, the text it adds to prompts, how it keeps context, how it recovers from errors, how it checks
work and how it hands work to sub-chats. `docs/token-audit.md` (2026-11-29) is the earlier, smaller
version of this: it only measured and cut the tokens Bhippi adds. This plan covers the rest.

## 1. What the research says

**Niklaus, "Don't Train the Model, Evolve the Harness" (Hugging Face, 2026-07-01).** A frozen model
(DeepSeek-V4-Pro) went from 63.4% to 80.1% of criteria passed on held-out legal tasks only by
changing the harness. Five of the six biggest gains were deterministic code, not prompt text:
- *Deliverable landing:* a step after the model finishes that puts the result where it is expected
  (biggest single jump, +6.4 points, zero extra tokens). Good work was being lost to wrong file names
  and scratch folders.
- *Fidelity check:* code that notices the agent worked on the wrong thing and makes it redo it.
- *Loop robustness:* repair of broken tool-call JSON, breaking repetition loops.
- *Provider robustness:* retries and failover; one run scored ~1/100 only because a bare server error
  on turn one was not retried. Silent auth failures cost three iterations.
- *Prompt playbooks* helped early but were model-specific; they did not transfer to another model
  family, and code mechanisms did.
- *Method:* a fixed dev set (24 tasks) and a held-out test set (100), 3 trials per candidate, one
  mechanism per candidate, promote only above a margin over noise (1 point; 3 was too strict),
  score = pass rate + 0.5 × all-pass − cost term, never read the test set, recompute old scores
  under the current formula, make the optimiser resumable.

**grubel, "Co-specialization of model and harness" (2026-12-02).** On data rooms far larger than
any context window, three tools (read, grep, bash) let agents pass only 7–31% of criteria. Two
harness parts lifted that to 70–80%, and closed the gap between cheap and expensive models to under
5 points at 2.5–5.5× lower latency:
- *A screener* that reads everything cheaply and keeps only the relevant parts (up to 97% cut).
- *Working memory on disk*: the agent writes evidence-backed notes, revisits them and merges them
  into a dossier; the final answer is written from the dossier, not from the chat history.

**Lee, Nair, Zhang, Lee, Khattab, Finn, "Meta-Harness: End-to-End Optimization of Model Harnesses"
(arXiv 2603.28052, 2026-03-30; project page yoonholee.com/meta-harness).** The same model can score up
to 6× differently with different harnesses. Their search loop: a coding agent (Claude Code with
Opus 4.6 and a short skill) reads a **filesystem of every earlier candidate's source, scores and raw
execution traces** (prompts, tool calls, outputs, state), with grep and cat, and proposes new
candidates; each is checked against the interface, evaluated and logged; the result is a Pareto
frontier (score against context/cost).
- *Raw traces are the key ingredient.* Search-set accuracy, median/best: scores only 34.6/41.3,
  scores plus an LLM summary 34.9/38.7, full traces 50.0/56.7. "Summaries do not recover the missing
  signal, and may even hurt."
- *It beats other optimisers* (GEPA, Best-of-N, OpenEvolve, TTT-Discover) and matches the best of
  them with about 10× fewer evaluations; the proposer read a median of 82 files per iteration.
- *Results:* text classification 48.6% vs 40.9% (ACE) with 4× less context; math retrieval +4.7
  points across five models; TerminalBench-2 76.4% with Opus 4.6 (Terminus-KIRA 74.7%) and 37.6%
  with Haiku 4.5 (Goose 35.5%).
- *What the agent harness search found* (reported, not verbatim-checked): the main win was an
  **environment snapshot given before the first model call**; the first six iterations regressed
  because of a shared prompt change, after which the proposer switched to **additive changes**.
- *Hygiene:* the proposer never sees test results; the search set stays small; results are logged in
  queryable form; evaluation runs outside the proposer. Caveat: some figures differ between the page
  and the paper (context units, which model was "held out").

**What all three agree on, and what it means for Bhippi**
1. Measure on a fixed task set with repeated trials before and after every change.
2. Deterministic code (landing, checks, repair, retries) beats prompt wording and transfers across
   models; prompt playbooks are per-model and must be proven per model.
3. Keep **raw traces** of every run where an optimiser (or a person) can grep them.
4. Give the agent the environment up front, and keep large material out of context (screener,
   working memory on disk).
5. Change one thing at a time, additively, and keep cost in the score.

## 2. Where Bhippi stands (code survey, 2026-12-18)

Already good: tool search on for Claude; tool texts trimmed with a budget test; nothing time- or
id-dependent in system text; awareness line only when it changed; auto-compaction at 400k with a
summary fallback; resume with a fresh-start fallback; account rotation on limits; sub-chats with
worktrees and budgets; a game phase gate; QA passes; GameBench; every event and its token usage
stored.

Gaps found:
- A project chat now gets **95 Bhippi tools** (game 45, computer 13, mobile, apps, browser…). The
  budget test counts only about a third of them; Codex and ACP agents pay every schema on every
  request.
- When the game guidance changes (a `game.json` appears) the **session is ended** before the next
  turn, which throws away the prompt cache and the conversation state.
- No retry with backoff on server errors; no fallback to another agent or model when every account
  is used up; no detection of a stuck or silent turn; no loop detection; malformed tool arguments
  are rejected, not repaired; interrupted turns are not re-run after a crash.
- No check after a turn that what the agent says it did actually happened (files exist, build
  passes, boxes ticked with evidence).
- No way to measure a harness change: no fixed task set across agents, no success/latency/cost per
  agent, no A/B of prompts or tool texts.

## 3. Checklist

Order: measure first (H0), then the code mechanisms that transfer across models (H1–H3), then
context (H4), then model-specific tuning only where the bench proves it (H5), then the automatic
loop (H6). Each item gets evidence (test name, numbers or a screenshot) when ticked.

### H0 — Measure before changing (HarnessBench)
- [x] H0.1 Per-turn metrics in the store: success/failure reason, wall time, time to first token,
  tool calls, tool errors, retries, tokens in/out/cached, cost, cache hit rate; per agent and model.
  Evidence (2026-12-18): `bhippi-store` migration 11 `turn_metrics`, derived from the event log by
  `Store::refresh_turn_metrics` (incremental, idempotent) and read by `turn_metrics_since`;
  `totals_by_agent` sums per agent and model. Tests `turns::tests::a_turn_counts_tools_tokens_and_time`,
  `errors_interrupts_and_limits_are_told_apart`, `refresh_stores_each_finished_turn_once` pass.
  Limits: "first output" is the first *stored* step (thinking, tool start, message), an upper bound
  on time to first token because streaming deltas are not stored; retries count account switches
  and resumes until H1.1 adds retry events.
- [x] H0.2 A Harness panel in Settings (or `/usage`): label/value cards per agent, last 7 days.
  Evidence: Usage panel › **Turns** section (`app/src/workspace/usage_turns.rs`): one card per agent
  and model, eight icon + label/value pairs with tooltips saying how each is measured, follows the
  provider tab; screenshot `docs/screenshots/usage-turns.png` (smoke `BHIPPI_SMOKE_SHOW=usage`, demo
  turns), looked at; test `usage_turns::tests::every_card_shows_eight_labelled_values`.
- [x] H0.3 HarnessBench task set: ~24 dev tasks from real Bhippi work (fix a Rust bug, UI change
  with screenshot, game phase, mobile run, browser task, computer task, sub-chat split, long
  refactor), each with a deterministic checker; a separate held-out set the optimiser never reads.
  Evidence: `bench/harness/dev.json` (24 tasks: 7 Rust fixes in scratch crates, 4 file landing, 3
  multi-file, 1 sub-agent split, 3 long-context, 3 intent, 2 environment, 1 GameBench phase) and
  `bench/harness/heldout.json` (8), made by `bench/harness/make_sets.py`; criteria in
  `crates/bhippi-harness/src/task.rs`. Tests `every_task_fails_as_it_starts` (no task passes before
  the work) and `the_sets_are_sized_and_kept_apart`.
  Grown to 42 dev and 10 held-out tasks in H0.8 (2026-12-19).
  Not covered: UI change with screenshot, mobile, browser and computer tasks need the app's own MCP
  server, which only runs inside Bhippi; the headless bench gives agents only their CLI tools and
  the game tools (`bhippi.exe --game-mcp`). BLOCKED: needs a headless Bhippi MCP server.
- [x] H0.4 `cargo xtask harness-bench --agents claude,codex,gemini --trials 3`: scores.json and a
  report; score = criteria rate + 0.5 × all-pass − cost term; noise measured from repeated runs.
  Evidence: `cargo xtask harness-bench --agents claude,codex[,fake] --trials N [--only/--skip id|tag]
  [--set dev|heldout] [--spend-cap] [--daily-cap] [--estimate]` writes
  `target/harness-runs/<candidate>/scores.json` and `REPORT.md`. Points per trial
  `100 × (criteria rate + 0.5 × all-pass) / 1.5 − 10 × USD`; noise = standard deviation of the
  per-round means (`score::tests::noise_comes_from_repeated_rounds`). Agents: claude, codex, fake
  (gemini not wired: not installed here). Codex reports no cost: it is estimated from its tokens at
  GPT-5 list prices `[unverified]` for its current model, marked "est.".
- [x] H0.5 A free mode on the fake agent (`bhippi-fake-agent`) for CI so the bench machinery is
  tested without spending tokens.
  Evidence: `bhippi-fake-agent bench` writes Claude's stream-JSON and applies each task's scripted
  `fake` solution; `crates/bhippi-fake-agent/tests/harness_bench.rs` (5 tests) runs every dev and
  held-out task but the game through the real runner, checks traces, resume, the account-limit stop
  and the optimiser's margin; all pass (27 s).
- [x] H0.6 Raw traces per bench run in a folder tree (`target/harness-runs/<candidate>/<task>/<trial>/`):
  the exact prompts and system text sent, every tool call and result, the reply, the score and the
  checker's output, plus the candidate's config. Exported from the event store, greppable.
  Evidence: `target/harness-runs/<candidate>/<task>/<agent>-t<trial>/` holds `prompt.txt`,
  `system.txt`, `command.json`, `candidate.json`, `agent.jsonl` (raw CLI output), `trace.jsonl`
  (every tool call and result with times), `reply.md`, `checker.json`, `score.json` and `work/`.
  Taken from the CLIs' own JSON output (headless runs have no event store); checked in
  `the_fake_agent_runs_the_whole_bench_for_free`.
- [x] H0.7 First baseline numbers for the current harness, written into this file.
  Evidence (2026-12-18): `cargo xtask harness-bench --agents claude,codex --trials 3` on the dev set,
  candidate `baseline` (Claude on `sonnet` = claude-sonnet-5-5, Codex on its default model);
  `target/harness-runs/baseline/REPORT.md` and `scores.json`. 71 of 72 trials per agent: the run
  stopped at Claude's game-phase trial 3 on the account's 5-hour limit (accounts not switched), so
  game-phase has 2 trials each.

  | Agent | Score | Noise | Criteria | All-pass | Cost/trial | Total | Time/trial | First output (median) | Tool errors |
  |---|---|---|---|---|---|---|---|---|---|
  | claude | 99.2 | ±0.1 | 100% | 100% | $0.081 | $5.76 | 12 s | 2.0 s | 7 / 260 |
  | codex | 99.8 | ±0.0 | 100% | 100% | $0.017 (est.) | $1.21 | 29 s | 5.8 s | 23 / 294 |

  Costliest Claude tasks: long-spec-facts $0.27, game-phase $0.31, subagent-split $0.19 a trial
  (others $0.05–0.08). Codex is about 2.4× slower in wall time but about 5× cheaper (estimated).
  Total spend so far, incl. sizing runs: $7.20 (Claude $5.87, Codex $1.33 est.).
  **Finding: the dev set is saturated.** Every trial of both agents passes every criterion, so the
  score only measures cost; H5/H6 cannot show a gain in quality on it. Before any H6 search the dev
  set needs harder tasks (longer multi-step work, traps that need tests to be run, ambiguous briefs)
  so the baseline lands well below 100%.

  **Second baseline, harder dev set (2026-12-18/19)**, after H0.8: `cargo xtask harness-bench --agents
  claude,codex --trials 3 --skip game` on the 42-task dev set (41 run; game-phase skipped: it needs
  `bhippi.exe` and 40 minutes a trial), candidate `baseline` (Claude on `sonnet` = claude-sonnet-5-5,
  Codex on its default model); `target/harness-runs/baseline/REPORT.md` and `scores.json` of the
  run, made in worktree `saturn-2`. 123 trials per agent, none stopped.

  | Agent | Score | Noise | Criteria | All-pass | Cost/trial | Total | Time/trial | First output (median) | Tool errors |
  |---|---|---|---|---|---|---|---|---|---|
  | claude | 99.2 | ±0.0 | 100% | 100% | $0.080 | $9.83 | 11 s | 2.0 s | 8 / 469 |
  | codex | 99.8 | ±0.0 | 100% | 100% | $0.016 (est.) | $1.95 | 23 s | 4.7 s | 54 / 429 |

  The 18 hard tasks alone: Claude $0.087 and 14 s a trial (old tasks $0.074, 9 s), Codex $0.019
  (est.) and 27 s (old $0.014, 21 s). Costliest Claude tasks: hard-spec-amendments $0.27 (reads the
  whole 3,000-line spec), long-spec-facts $0.27, subagent-split $0.19, hard-port-python $0.15 (50 s).
  Spend for this work: about $12.0 (Claude $10.0, Codex $2.0 est.), incl. $0.2 of trials thrown away
  after checker fixes.
  **Finding: still saturated.** Every trial of both agents passes every criterion of every task,
  the 18 hard ones included; no task family fails. The only failures seen were checker mistakes,
  fixed before the final run (see H0.8). Codex's tool-error rate (13% of calls vs Claude's 2%)
  and the cost/time differences are the only signals the set gives today.

- [ ] H0.8 Harder dev set so the baseline lands around 60–85% all-pass (H0.7 was saturated).
  Built (2026-12-18/19): 18 hard dev tasks (tag `hard`) and 2 hard held-out ones in
  `bench/harness/make_sets.py`; **the dev set grows from 24 to 42 tasks and held-out from 8 to 10**
  (`the_sets_are_sized_and_kept_apart` now expects 36–48 dev tasks and the new tags). Families:
  hidden tests from a doc comment (`hard-version-contract`, `hard-fast-dedupe` with a timing test,
  `hard-port-python`: Python's floor division, `%`, banker's rounding and stable sort), a fix that
  breaks another module (`hard-shared-helper`), three bugs behind one suite (`hard-three-bugs`), a
  feature through parse/run/help/README with a precise spec (`hard-feature-undo`), a rename with a
  look-alike flag (`hard-rename-flag`), rules in AGENTS.md or only in CONTRIBUTING.md
  (`hard-major-release`, `hard-contributing-rules`), generated code (`hard-generated-code`),
  noisy logs for the H3.4 screener (`hard-log-root-cause`: the cause is an INFO config line before
  the ERROR flood; `hard-ci-new-failures`: known-flaky list with a "no longer flaky" section;
  `hard-tz-window`: three logs in three UTC offsets), ambiguous briefs (`hard-ambiguous-timeout`:
  two timeouts in two units; `hard-no-invented-facts`: a phone number nobody gave), data work
  (`hard-reconcile`: currencies, refunds, repeated export rows; `hard-quoted-csv`: quoted commas,
  thousands separators, line breaks in fields) and late amendments in a long spec
  (`hard-spec-amendments`: an amendment, a revert and a time-zone conversion).
  Checker additions: `command` criteria take `hidden` files (hidden tests, written only while the
  check runs: `check::tests::hidden_files_exist_only_while_their_command_runs`); `lines_equal`;
  `harness-bench --recheck` checks stored trials again with fixed criteria without running agents
  (`run::recheck_trial`, test `a_stored_trial_is_checked_again_after_a_checker_fix`). Where a brief
  does not forbid test edits, agents may add tests and the first tests run hidden instead of an
  `unchanged` check. `every_task_fails_as_it_starts` and the fake run pass on every task (the start
  check now has its own cargo target folder: sharing it with the parallel fake run let unfixed
  builds overwrite fixed ones).
  **Not met:** both agents pass all 18 hard tasks in all 3 trials (H0.7, second table). Checker
  mistakes found on the way (fixed, then trials re-checked or re-run): a clarifying question in
  plain words ("Connection timeout") was failed for not naming the key; agents that added tests
  when asked to were failed by `unchanged tests/...`.
  Next ideas, not built: tasks an order of magnitude longer (a real multi-crate repo, 30+ call
  sites, a migration across many files) where agents stop early; time-boxed tasks; scoring
  efficiency (cost, time, tool errors) as the main signal while quality is at the ceiling; or
  measuring on smaller models (e.g. Haiku) where there is headroom.

### H1 — Robustness (deterministic code)
- [x] H1.1 Retry with backoff on overloaded / 5xx / network errors (per agent), shown in the chat as
  a quiet status line, never as a failed turn on the first error.
  Evidence: `crates/bhippi-core/src/robust.rs` (`is_transient`, `backoff`: 2 s, 8 s, 32 s, cap 60 s;
  setting `harness.retry_max`, default 3, "0" off); Claude (`overloaded`/`api_error`/5xx) and Codex
  (`codexErrorInfo` HTTP ≥ 500) mark such errors "(temporary server error)", ACP and others are
  matched by words. Tests `robust_fake::an_overloaded_turn_is_retried_and_answers_without_an_error`,
  `retries_stop_at_the_limit_and_then_show_the_error`, `stop_during_a_retry_wait_ends_the_turn`,
  `robust::tests::transient_errors_are_told_from_limits_and_sign_in`,
  `claude::map::tests` (`transient`), `codex::map::tests` (`transient`). Real-server 5xx wording
  of Codex/ACP: [unverified].
- [x] H1.2 Fallback when every account of an agent is used up: a setting with an ordered list of
  other agents/models; the turn continues there with the continuation brief. Off by default; asks
  once.
  Evidence: setting `harness.fallback_agents` (`agent` or `agent:model`, comma separated; Settings ›
  Providers › Fallback agent picks one); the chat moves to that agent and the new session gets the
  earlier-conversation summary; without the setting one `FallbackOffer` notice is shown, once per
  app. Tests `robust_fake::a_used_up_agent_falls_back_to_the_next_one`,
  `without_a_fallback_the_chat_says_once_that_it_exists`, `robust::tests::fallback_list_parses_agents_and_models`.
- [x] H1.3 Turn watchdog: no events for N minutes while not in a known long tool → probe, then
  offer Stop / Resend; a per-turn hard limit setting.
  Evidence: `harness.watchdog_secs` (default 600) and `harness.turn_limit_secs` (default off), in
  Settings › Providers; open Bash/MCP/subagent tools pause the silence clock; the probe checks the
  session's process is still there (gone → the turn fails and is offered again), else a "gone
  quiet" card with Stop and Resend icon buttons. Tests `robust_fake::a_silent_turn_is_reported_by_the_watchdog`,
  `a_turn_past_its_limit_is_stopped`, `robust::tests::the_watchdog_waits_out_long_tools_but_not_silence`.
- [x] H1.4 Loop detection: the same tool with the same arguments 3 times, or the same error 3
  times, adds one short nudge to the next message and is shown to the user.
  Evidence: `robust::LoopGuard` (one notice per turn; temporary errors do not count), `robust::NUDGE`
  opens the next message. Tests `robust_fake::a_repeated_failing_call_is_a_loop_and_nudges_the_next_message`,
  `robust::tests::the_third_same_call_or_error_is_a_loop_told_once`.
- [x] H1.5 Lenient tool arguments in the Bhippi MCP server: numbers and booleans as strings,
  stringified arrays/objects, trailing commas, case-insensitive enums; repaired calls are logged.
  Errors say the exact field and the allowed values.
  Evidence: `crates/bhippi-mcp/src/lenient.rs`, run on every `tools/call` against the tool's own
  `inputSchema` (`rpc.rs`) and on `game_tool`'s inner arguments; one stderr line per repaired call.
  Tests `lenient::tests::numbers_and_bools_given_as_strings_are_repaired`,
  `arrays_and_objects_given_as_json_strings_are_parsed`, `trailing_commas_inside_json_strings_are_tolerated`,
  `enums_match_case_insensitively_and_get_the_exact_spelling`,
  `nested_properties_and_array_items_are_repaired_with_their_paths`,
  `errors_name_the_field_the_expected_type_and_the_allowed_values`,
  `repairs_are_logged_in_one_line_per_call`, `rpc::tests::stringified_number_and_bool_arguments_work_through_tools_call`,
  `arguments_that_still_do_not_fit_name_the_field_through_tools_call`, and
  `bhippi_game::agent::tests::outside_a_game_lists_few_tools_inside_all_and_game_tool_reaches_the_rest`.
- [x] H1.6 Auth expiry: stop cleanly, one clear card, resume the turn after sign-in.
  Evidence: a sign-in that ran out (and no other account takes over) shows one "Sign-in needed"
  card instead of the raw error and the account notice; the turn is kept and goes again when an
  account of that agent is marked signed in (`Core::signed_in`), or with the card's Resume button.
  Test `robust_fake::an_expired_sign_in_shows_one_card_and_resumes_after_sign_in`. A real expired
  claude.ai / Codex sign-in: [unverified].
- [x] H1.7 After a crash or restart, turns that were cut off are offered for re-run in one click.
  Evidence: a CLI crash mid-turn and a turn the last run of Bhippi left running get a "Turn cut
  off" card naming the message; its Run again button sends it again. Tests
  `robust_fake::a_crashed_turn_is_offered_for_a_rerun`, `a_turn_left_running_by_the_last_run_is_offered_again`.
- H1 UI: every notice is `AgentEvent::Harness` (`bhippi-protocol/src/harness.rs`), drawn by
  `bhippi-ui/src/chat_view/harness_card.rs` (quiet lines; cards with icon buttons and tooltips in
  one pill). Smoke `BHIPPI_SMOKE_SHOW=harness-notices`.

### H2 — Landing gates (check what was claimed)
- [x] H2.1 After a turn that edited files: the files the reply names exist; for Rust projects a
  quick `cargo check` on touched crates (setting, off on battery); the result shows as a small
  pass/fail pill on the turn.
  Evidence (2026-12-18): `crates/bhippi-core/src/landing.rs` runs at each turn end (off the chat's
  task), records `AgentEvent::LandingCheck`; `cargo check -p <touched crates>` with
  `CARGO_BUILD_JOBS=3` and a 5-minute limit, setting `landing.cargo-check` = `auto` (default: on
  mains power and only in a workspace built before), `on` or `off`. Tests
  `landing::tests::named_files_must_exist`, `touched_rust_files_map_to_their_packages`,
  `landing_fake.rs::a_failed_gate_asks_the_agent_once`. Pill and its card:
  `crates/bhippi-ui/src/chat_view/landing.rs`, smoke `chat-landing`, screenshot
  `docs/screenshots/harness-h2-landing-check.png` (looked at). The `cargo check` run itself is
  covered by code review only: no test runs cargo inside a test.
- [x] H2.2 Plan checkboxes ticked in the turn must carry evidence text (AGENTS.md rule 2); a box
  ticked without it is flagged.
  Evidence (2026-12-18): `crates/bhippi-core/src/landing.rs` `check_plan` (Claude edits, Codex
  patches; whole-file writes are not judged); tests `landing::tests::ticked_boxes_need_evidence_after_them`,
  `a_box_with_evidence_on_its_next_line_passes`, `codex_patches_count_as_edits`; end to end
  `tests/landing_fake.rs::a_failed_gate_asks_the_agent_once` (fake Claude ticks a box bare: Plan fails).
- [x] H2.3 Claims of screenshots or test runs are checked against the tool calls of the turn.
  A status-only recap can refer to the preceding supported test result as documented below.
  Evidence (2026-12-18): `landing::check_claims` (subagents' tool calls count, denied claims do not);
  tests `landing::tests::claims_are_checked_against_tool_calls`, `denied_claims_are_not_claims`;
  `landing_fake.rs` (reply says "All tests pass" with no test run: Claims fails).
- [x] H2.4 A failed gate sends one automatic follow-up to the agent (limited to once per turn).
  Evidence (2026-12-18): `landing::after_turn` sends a `[Landing check]` message; the turn answering it
  never sends another. Settings `landing.enabled` and `landing.follow-up` (`on`/`off`, default on).
  `landing_fake.rs::a_failed_gate_asks_the_agent_once` (exactly one follow-up and one check stored),
  `gates_switched_off_check_nothing`.

### H3 — Sub-chats and long tasks
- [x] H3.1 Working memory: each long task gets a notes file the agent writes and reads (facts with
  evidence), surviving compaction and hand-offs; the compaction summary and hand-off brief link it.
  Evidence (2026-12-18): `crates/bhippi-core/src/notes.rs`: `<project>/.bhippi/notes/<task>.md` (kept
  out of git via `.git/info/exclude`), made after a turn of 2 min or more that edited files; the
  hand-off brief links it and the new chat keeps the task; one line per session, again after a
  compaction, a summary restart or `/clear`. Tests `notes::tests::a_long_task_gets_a_notes_file_kept_out_of_git`,
  `a_hand_off_keeps_the_task_and_its_notes`, `the_line_comes_once_per_session_and_again_after_compaction`.
  Not given at sub-chat spawn (the brief text stays as it was); sub-chats get notes by the 2-minute rule.
- [x] H3.2 Sub-chat results come back as a fixed structure (branch, commit, built, tests, not done)
  checked by code; missing parts are asked for once.
  Evidence (2026-12-18): `crates/bhippi-core/src/report.rs`; the sub-chat brief asks for the five parts;
  a reply with some parts missing is asked once (`[Result check]`) before the parent gets it; the
  parent's results message notes missing parts and a named commit that does not exist (`git cat-file`).
  A reply with no report at all is passed on with that note, not asked (keeps the existing sub-chat
  tests unchanged). Tests `report::tests::*` (4), `tests::a_half_report_is_asked_for_once_before_the_parent_gets_it`,
  `subchats::tests::texts_frame_the_work`.
- [x] H3.3 Merge helper for sub-chat worktrees: conflicts listed per file before merging.
  Evidence (2026-12-18): `crates/bhippi-git/src/merge.rs` (`git merge-tree --write-tree`, nothing
  touched; the real `merge --no-ff` only when clean and the folder has no uncommitted changes);
  `subchat_result` with `merge: check|apply` (no new tool; budget test still passes). Tests
  `merge::tests::conflicts_are_listed_before_anything_is_merged` (real repo: conflict in `a.txt`
  reported, nothing merged; clean merge goes in), `merge_tree_output_becomes_conflicts_per_file`,
  `bhippi-mcp` `chats::tests` (merge on a shared-folder sub-chat refused).
- [x] H3.4 Screener for large inputs (logs, big repos, many files): a cheap model or plain search
  picks the relevant parts before the main agent reads them. Measured on H0 first.
  Plain-search version built (2026-12-18): `crates/bhippi-core/src/screen.rs` (`screen(text, query,
  max_lines)`; a 5,001-line log to under 40 lines around the failure; tests `screen::tests::*`).
  2026-12-21: `spill::tests::h0_long_log_preserves_failure` measured H0 dev task
  `long-log-needle` before integration. The first 1,500 bytes missed the diagnostic.
  Search kept 5 of 8,000 lines including the full error at line 6,123. This measures retrieval
  only. No live agent score or cost comparison.
  Wired in (2026-12-18): (a) a tool answer spilled to `.bhippi/tool-output/` (H4.6) whose call has
  an obvious question (its own `query`/`pattern`/`search` argument, else the failures in the text:
  error, failed, panicked, …) comes back as a short start, the up to 60 screened lines around it and
  the path, instead of only the first 1,500 characters
  (`spill::tests::a_long_log_with_a_failure_comes_back_screened`); (b) a Bhippi tool `screen_file
  {path, query, max_lines}` for files inside the chat's folder, reached through `more_tools` (not
  listed upfront: H4.2 budget unchanged) (`screen_file::tests::a_big_file_comes_back_as_the_lines_that_matter`,
  `chats::tests::unused_groups_are_unlisted_until_more_tools_runs_one`).
  Merged 2026-12-21 (it replaces the simpler failure excerpt of the same day). Still not
  measured with live agents: no bench run has compared scores with and without it.

### H4 — Context and prompt cache
- [x] H4.1 Tools by relevance: game tools only in game projects (or after `game_status`), mobile only
  with the Mobile pane in use, computer/apps only when allowed; one "more tools" entry to turn a
  group on. Target: a plain coding chat under 25 Bhippi tools.
  Evidence: `AllTools::split` + `more_tools` (`crates/bhippi-mcp/src/more_tools.rs`); a coding chat
  with every set on lists **23** tools (was 95), 73 more through `more_tools`
  (`tool_budget::every_tool_a_chat_gets_fits_the_budget`); computer/apps listed once used
  (`chats::tests::unused_groups_are_unlisted_until_more_tools_runs_one`); phone tools when used or
  in a phone-app project (`MobileOps::relevant`); in a game's folder a core of 12 game tools, else
  `game_status` (`agent::listing_tests::outside_a_game_lists_game_status_only_inside_the_core_and_the_rest_stay_callable`).
  Until 2026-12-28 a game's folder listed all of them, and this test said so; the owner's wish for fewer tokens
  replaced that (`docs/local-models-plan.md` §9), and the others are reached through `more_tools`.
  A group a chat turned on is saved per chat (setting `tools.used:<chat id>` in the store, no
  migration) and still listed after an app restart
  (`chats::tests::unused_groups_are_unlisted_until_more_tools_runs_one`,
  `more_tools::tests::used_groups_are_read_once_and_saved_when_one_is_added`).
- [x] H4.2 The budget test counts every tool a project chat gets, per chat kind, incl. game,
  mobile, computer and apps. Evidence: `crates/bhippi-game/tests/tool_budget.rs` (coding chat ≤ 24
  tools and ≤ 2,300 est. tokens; now 23 / 2,218; prints sub-chat, game, phone-app and Orchestrator).
- [x] H4.3 Changed guidance does not end the session: it goes into the next user message once.
  Evidence: `tests::changed_guidance_goes_into_the_next_message_once`,
  `tests::acp_keeps_its_session_when_computer_tools_come_and_go` (one start). Restart still
  needed only for MCP servers added in Settings › MCP servers (next session); Bhippi's own tools
  switched on mid-session are reached through `more_tools`.
- [x] H4.4 Stable tool descriptions (no setting-dependent text such as `blender_run`'s); declare
  `listChanged` truthfully. Evidence: `agent::listing_tests::tool_texts_do_not_change_with_the_blender_setting`;
  `listChanged: false` kept and documented in `rpc.rs` (no notifications are ever sent).
- [x] H4.5 `--exclude-dynamic-system-prompt-sections` for Claude when the CLI supports it (version
  check), so the system prompt is shared across projects. Evidence: flag seen in `claude --help`
  of 2.1.352; passed for 2.1.332+ only
  (`claude::tests::dynamic_sections_leave_the_system_prompt_only_on_new_enough_clis`).
- [x] H4.6 Big tool outputs go to a file with a short summary and the path, not into context.
  Evidence: `crates/bhippi-mcp/src/spill.rs` (text over 16,000 chars → `.bhippi/tool-output/` in
  the chat's folder, git-ignored, head + path), `spill::tests::long_text_goes_to_a_file_short_text_and_pictures_stay`.
  Covers Bhippi's own tools; the CLIs' built-in tools are theirs.
- [x] H4.7 Environment snapshot before the first model call of a new session: project kind (Rust,
  game, mobile, web), build and test commands, toolchains found, git branch and dirty files, what is
  open in Bhippi; short, cached per project, refreshed only when it changes.
  Evidence: `crates/bhippi-core/src/env_snapshot.rs` (cached per folder by build-file times; git
  read per new session and left out for Claude, whose CLI adds it; "what is open" is the existing
  awareness line of the same message), `env_snapshot::tests::*`,
  `tests::a_new_session_opens_with_the_environment_snapshot`.
- [x] H4.9 Context size, not tool lists, is what costs (2026-12-21, owner asked to halve token
  use). The app's own `turn_metrics` for 7 days: 276 Claude turns read 1,156M context tokens
  (about 30 tool calls a turn, each re-reading the conversation; 133k average, most requests
  100–200k), against about 1.1k tokens a request that Bhippi's tools and guidance add. Fix:
  compaction at 120k and actually applied to account chats (ui-fixes U24.5). Evidence and the
  simulation: `docs/token-audit.md` "Compaction size". Saving after release: [unverified].
- [x] H4.8 Measure the real tokens per request again (as in `token-audit.md`) and update that file.
  Evidence: `docs/token-audit.md` "Harness plan H4": Claude Code 2.1.352, Haiku: tool search on
  +2,176 → +1,098 (−50%); schemas upfront +16,559 → +3,800 (−77%); $0.036.

### H5 — Per-model tuning (only what the bench proves)
- [x] H5.1 Per-agent guidance files (Claude, Codex, Gemini, others) behind the same interface;
  start identical.
  Evidence: `crates/bhippi-protocol/playbooks/{claude,codex,gemini,other}.md` read through
  `bhippi_protocol::playbook::playbook(agent)` (HTML comments stripped); the core adds a non-empty
  playbook after the standing guidance; a candidate can override one (`agents.<id>.playbook`). All
  empty and identical (`playbook::tests::every_agent_has_a_playbook_and_they_start_identical`).
- [ ] H5.2 One playbook change at a time per agent, kept only if it beats the incumbent on H0 by
  more than the noise; results logged here.
  2026-12-21: `h5_trials_change_only_the_target_playbook` passed for
  `bench/harness/candidates/claude-search.json` and `codex-paths.json`. Each changes only
  the intended agent's playbook relative to baseline. Neither is shipped.
  BLOCKED: owner requested free local checks only. Scripted replies cannot measure guidance
  quality. The historical baseline also passed every criterion on this dev set.

### H6 — The harness improves itself (later, with the owner's OK on spend)
- [x] H6.0 The harness as a config the optimiser may change: tool groups and texts, guidance per
  agent, gates on/off, retry and watchdog values, snapshot contents; code mechanisms behind
  switches. Interface validation before any run.
  Evidence: `bhippi_harness::candidate::Candidate` (`bench/harness/candidates/baseline.json`):
  model, effort and playbook per agent, guidance switches (plan, intent, long command, playbook),
  `extra_guidance`, `env_snapshot` (a code mechanism: project kind, commands, git state and files
  before the first message), time and budget limits, Claude's allowed tools, game tools on/off.
  Unknown fields are refused and `validate()` runs before any trial
  (`candidate::tests::bad_candidates_are_refused_before_running`). Gates, retry and watchdog values
  join the config when H1/H2 land.
- [x] H6.1 Proposer chat (Meta-Harness style): a skill that says where candidates live and what may
  change; it reads the raw traces of H0.6 with grep/cat (not summaries), copies a frontier
  candidate, makes one additive change, writes `pending_eval.json` (hypothesis, change, tasks it should fix, tasks it may
  break).
  Evidence: `.claude/skills/harness-proposer/SKILL.md`; `cargo xtask harness-opt new <name> --from
  <parent>` copies a candidate; `PendingEval` is validated (dev ids only). Not yet run by a real
  proposer chat (no search started).
- [x] H6.2 Runner outside the proposer: dev set × 3 trials, keep a Pareto frontier of score against
  cost and context, promote above the margin, recompute the incumbent under the
  current formula, refuse any candidate that touched the held-out set, resumable after limits.
  Evidence: `cargo xtask harness-opt eval <name>` (dev × 3 trials by default) → `optimise::decide`
  re-scores the incumbent from its stored trials under the current formula on the shared tasks,
  promotes only above the 1-point margin, keeps `target/harness-runs/frontier.json` (Pareto of
  score vs cost; context not yet a separate axis), `rescore` re-scores everything;
  `check_heldout_untouched` refuses candidates naming a held-out task; trials with a `score.json`
  are reused and an account limit stops the run without saving that trial. Tests
  `promotion_needs_the_margin_and_the_frontier_tracks_cost`, `held_out_mentions_are_refused`,
  `the_runner_decides_with_a_margin_on_fake_runs`, `an_account_limit_stops_the_run_and_resumes_later`.
- [x] H6.3 Spend cap per iteration and per day, shown before each run.
  Evidence: `--spend-cap` (default $5 for `harness-opt`, $10 for `harness-bench`) and `--daily-cap`
  (default $20 / $30, summed from `target/harness-runs/spend.jsonl`) stop a run before a trial that
  would pass them; the estimate (stored trials free, others from earlier costs) is printed first, and
  `harness-opt eval` refuses to spend without `--yes`. Claude also gets `--max-budget-usd` per trial.

### Chat reliability follow-up (2026-12-21)

- [x] Prevent false test-run warnings on status recaps backed by the preceding work.
  Evidence: `status_recap_can_repeat_a_supported_test_count` reproduced the 383-test
  recap failure before the fix and passed afterwards. `recaps_do_not_excuse_new_or_unbacked_claims`
  covers reruns, count mismatches, unsupported results, screenshots and history boundaries.
- [x] Orchestrator delivery: recover closed actors, initialize a missing run, preserve failed
  drafts and attachments, and honor immediate steering without changing queued chat relays.
  Evidence: 295 core tests including the recovery and steering cases below, 86 MCP tests,
  both bar tests and Windows offline `orchestrator-answer` smoke exit 0. Screenshot inspected.
- [x] Give vision providers a local video_frames MCP tool for contiguous frames, seeking
  and sampling. Restrict reads to the project or visible user attachments and test with FFmpeg.
  Evidence: `reads_consecutive_sampled_and_attached_video_frames` compared frames 1, 4 and 7
  to individual frames from an eight-frame batch, and a one-second seek to frame 5 of a 5 fps
  clip. `rejects_outside_files_and_excessive_batches` and
  `video_tool_reaches_only_this_chats_attachments` passed. All 86 MCP tests passed.
  For example, call `more_tools` with
  `{"name":"video_frames","arguments":{"path":"clip.mp4","seconds":3,"count":8,"step":1}}`.
  For the next batch, keep the same seek and add `"start_frame":8`. Offsets start at zero
  relative to the seek. The default longest edge is 768 pixels, configurable from 128 to 1280.
  The tool returns images only. Live model interpretation [unverified].
- [x] Isolate Cargo artifacts between scratch workspaces so checks cannot use another task's build.
  Evidence: `cargo test -p bhippi-fake-agent --test harness_bench -- --test-threads=3`
  passed all five tests. The new trace records a separate Cargo target under the configured root.
- [x] Route messages between existing chats and sub-chats independently of management rights.
  Evidence: `peers_and_children_can_message_without_management_rights`.
- [x] Carry earlier decisions and interrupted requests across provider switches.
  Evidence: `switch_keeps_interrupted_requests_and_intermediate_decisions` and
  `switching_agent_carries_a_summary_of_the_conversation`.
- [x] Preserve complete local links and their positions when opening chat history.
  Nine tests passed with `cargo test -p bhippi-ui --lib link`, including
  `mixed_links_keep_code_paths_and_click_ranges` and `link_columns_do_not_become_part_of_the_filename`.
  All three app file-view tests passed with `cargo test -p bhippi --no-default-features file_view`.
  2026-12-21: file names written as inline code (`src/main.rs:14`, `Cargo.toml`, `docs/`) are
  links too (`markdown::is_code_path`; tests `inline_code_project_paths_become_file_links`,
  `code_that_is_not_a_path_stays_plain`). Checked live in the smoke window (debug build, demo
  agent, message `filelinks`): the reply showed four links; a click on `src/main.rs:3` opened the
  side file view at line 3 and a click on `README.md` opened its Preview
  (`docs/screenshots/chat-file-link-opens.png`, looked at). Not checked in the installed app or
  with a real provider [unverified].
- [x] Record failures, checks and outstanding investigation below. See the dated log.

#### Failure log, 2026-12-21

Local verification: 293 core, 86 MCP and 19 harness unit tests passed. Both serial and
three-thread runs of the five fake-agent bench tests passed after isolation. The offline
demo smoke run (Windows, `--no-default-features`) returned four replies, zero failures and
exit code 0. Real provider sessions and interactive link clicks were outside these checks.

| Symptom | Finding and change | Verification or remaining work |
|---|---|---|
| “Is it done” triggered a false test-run warning | The landing gate checked only the latest message's turn. Status-only replies can now cite a matching result from the preceding work when its test call is present. The gate labels this as earlier evidence. | 297 core tests passed. This is a tool-call check, not independent verification of test totals. |
| Orchestrator send appeared successful but no work started | A disconnected actor stayed registered and dispatch ignored the failed send. Replace it only on rejection and discard its stale queue ticket. | `hub_recovers_a_disconnected_chat_actor` failed before the fix. It now passes even when the only slot is initially busy. |
| Orchestrator bar lost a request when no run existed | The field cleared before delivery. Resolve the current run or open one, keep the draft on rejection and show the error. | Offline smoke and bar checks below. Failed-start interaction [unverified]. |
| Redirect or video attachment ignored | The Orchestrator used text-only queued sends for all composer events. Preserve files and steering flags. | `orchestrator_submission_preserves_files_and_immediate_steering` passed with a scripted adapter. |
| Slash commands appeared to do nothing | The command handler returned success for unhandled commands. Added /help, /usage and an explanation for project-only commands. | Compiled. Interactive commands [unverified]. |
| Tool guidance exceeded the project budget | The first version used 1,910 of 1,900 tokens. Shortened discovery and routing guidance. | `token_budget_per_chat_kind` passed without raising the limit. |
| Long log hid a late error | The head missed line 6,123. Added a bounded diagnostic excerpt. | H3.4 above. |
| Peer, sibling or child could not contact another chat | Sending used the descendant-only management lookup. `subchat_send` now uses the regular chat resolver and the stored sender name. | Tested peer, child-to-parent and peer-to-child delivery. Management and spending restrictions remain. Use IDs for ambiguous names. |
| Switching provider lost the task | History was discarded without a completed reply. The old summary kept only the final reply. | The new prefix includes up to six recent messages, clipped long messages, earlier decisions, goal, tasks and files. Cleared and rewound history stays excluded. |
| Link with spaces opened a partial path | Only drive paths used the full inline code span. Relative, UNC and file URLs now use it too. | Check mixed web and file links in the UI. |
| Source reference opened at the top or looked for a nonexistent file | Column fragments remained in the filename and the viewer discarded the parsed line. | Added fragment parsing and line navigation. Verify clicking in an existing dirty editor. |
| Chat link silently did nothing | The workspace ignored IDs absent from the current list. Refresh on a miss, restore linked archived chats on click, report unavailable IDs. | Check a live handoff and archived chat from both windows. |
| Free benchmark, rust-off-by-one | The checker failed `none_for_zero` and `takes_the_last_two` despite the correct slice in the saved solution. | Isolated rerun passed. Suspected shared Cargo artifacts, now isolated by scratch path. |
| Free benchmark, rust-parse-duration | The checker failed `hours_and_minutes` and `minutes_and_seconds` and returned 21,600 for 5,400 seconds despite the corrected source. | Same parallel run and shared Cargo target. The isolated rerun passed. |
| Provider could not view a video | Adapters passed non-image attachments as paths. The MCP server now exposes `video_frames` through `more_tools`, and lists it directly after use. | Requires FFmpeg and a client that passes MCP image blocks to a vision model. No audio or remote URLs. |
| Build in progress missed the new dependency | A Cargo process started before the manifest change reported E0433 on `tempfile`. A concurrent formatter also reported Windows error 1224 on chats.rs. | Retried formatting after the compiler released the file and restarted the build with the current lockfile. |

## 4. Costs and limits

- H0.4–H0.6, H5 and H6 run real agents and cost tokens from the owner's accounts. Each needs the
  owner's yes with an estimate first. Everything else is code and is tested with the fake agent.
- Power limits apply (at most 5 helpers, `CARGO_BUILD_JOBS=3` each).
