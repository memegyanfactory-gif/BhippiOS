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

### H1 — Robustness (deterministic code)
- [ ] H1.1 Retry with backoff on overloaded / 5xx / network errors (per agent), shown in the chat as
  a quiet status line, never as a failed turn on the first error.
- [ ] H1.2 Fallback when every account of an agent is used up: a setting with an ordered list of
  other agents/models; the turn continues there with the continuation brief. Off by default; asks
  once.
- [ ] H1.3 Turn watchdog: no events for N minutes while not in a known long tool → probe, then
  offer Stop / Resend; a per-turn hard limit setting.
- [ ] H1.4 Loop detection: the same tool with the same arguments 3 times, or the same error 3
  times, adds one short nudge to the next message and is shown to the user.
- [ ] H1.5 Lenient tool arguments in the Bhippi MCP server: numbers and booleans as strings,
  stringified arrays/objects, trailing commas, case-insensitive enums; repaired calls are logged.
  Errors say the exact field and the allowed values.
- [ ] H1.6 Auth expiry: stop cleanly, one clear card, resume the turn after sign-in.
- [ ] H1.7 After a crash or restart, turns that were cut off are offered for re-run in one click.

### H2 — Landing gates (check what was claimed)
- [ ] H2.1 After a turn that edited files: the files the reply names exist; for Rust projects a
  quick `cargo check` on touched crates (setting, off on battery); the result shows as a small
  pass/fail pill on the turn.
- [ ] H2.2 Plan checkboxes ticked in the turn must carry evidence text (AGENTS.md rule 2); a box
  ticked without it is flagged.
- [ ] H2.3 Claims of screenshots or test runs are checked against the tool calls of the turn.
- [ ] H2.4 A failed gate sends one automatic follow-up to the agent (limited to once per turn).

### H3 — Sub-chats and long tasks
- [ ] H3.1 Working memory: each long task gets a notes file the agent writes and reads (facts with
  evidence), surviving compaction and hand-offs; the compaction summary and hand-off brief link it.
- [ ] H3.2 Sub-chat results come back as a fixed structure (branch, commit, built, tests, not done)
  checked by code; missing parts are asked for once.
- [ ] H3.3 Merge helper for sub-chat worktrees: conflicts listed per file before merging.
- [ ] H3.4 Screener for large inputs (logs, big repos, many files): a cheap model or plain search
  picks the relevant parts before the main agent reads them. Measured on H0 first.

### H4 — Context and prompt cache
- [ ] H4.1 Tools by relevance: game tools only in game projects (or after `game_status`), mobile only
  with the Mobile pane in use, computer/apps only when allowed; one "more tools" entry to turn a
  group on. Target: a plain coding chat under 25 Bhippi tools.
- [ ] H4.2 The budget test counts every tool a project chat gets, per chat kind, incl. game,
  mobile, computer and apps.
- [ ] H4.3 Changed guidance does not end the session: it goes into the next user message once.
- [ ] H4.4 Stable tool descriptions (no setting-dependent text such as `blender_run`'s); declare
  `listChanged` truthfully.
- [ ] H4.5 `--exclude-dynamic-system-prompt-sections` for Claude when the CLI supports it (version
  check), so the system prompt is shared across projects.
- [ ] H4.6 Big tool outputs go to a file with a short summary and the path, not into context.
- [ ] H4.7 Environment snapshot before the first model call of a new session: project kind (Rust,
  game, mobile, web), build and test commands, toolchains found, git branch and dirty files, what is
  open in Bhippi; short, cached per project, refreshed only when it changes.
- [ ] H4.8 Measure the real tokens per request again (as in `token-audit.md`) and update that file.

### H5 — Per-model tuning (only what the bench proves)
- [x] H5.1 Per-agent guidance files (Claude, Codex, Gemini, others) behind the same interface;
  start identical.
  Evidence: `crates/bhippi-protocol/playbooks/{claude,codex,gemini,other}.md` read through
  `bhippi_protocol::playbook::playbook(agent)` (HTML comments stripped); the core adds a non-empty
  playbook after the standing guidance; a candidate can override one (`agents.<id>.playbook`). All
  empty and identical (`playbook::tests::every_agent_has_a_playbook_and_they_start_identical`).
- [ ] H5.2 One playbook change at a time per agent, kept only if it beats the incumbent on H0 by
  more than the noise; results logged here.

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

## 4. Costs and limits

- H0.4–H0.6, H5 and H6 run real agents and cost tokens from the owner's accounts. Each needs the
  owner's yes with an estimate first. Everything else is code and is tested with the fake agent.
- Power limits apply (at most 5 helpers, `CARGO_BUILD_JOBS=3` each).
