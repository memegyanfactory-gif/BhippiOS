---
name: harness-proposer
description: Propose the next Bhippi harness candidate for HarnessBench (harness plan H6.1). Use when asked to improve the harness by search, to "propose a candidate", or to run one iteration of the harness optimiser.
---

# Harness proposer (docs/harness-plan.md H6)

You propose ONE new harness candidate. You do not run or score it: the runner
(`cargo xtask harness-opt eval <name>`) does that, outside your control.

## Where things are

- Candidates and every run: `target/harness-runs/<candidate>/`
  - `candidate.json` — the harness config (format: `crates/bhippi-harness/src/candidate.rs`)
  - `pending_eval.json`, `decision.json`, `REPORT.md`
  - `<task>/<agent>-t<trial>/` — one trial's **raw trace**: `prompt.txt`, `system.txt`,
    `command.json`, `agent.jsonl` (raw CLI output), `trace.jsonl` (tool calls and results with
    times), `reply.md`, `checker.json` (each criterion, pass/fail and why), `score.json`, `work/`
    (the folder as the agent left it).
- `target/harness-runs/frontier.json` — the incumbent and the Pareto frontier (score vs cost).
- Dev tasks: `bench/harness/dev.json`.
- `cargo xtask harness-opt status` prints the frontier.

## Rules

1. **Never read, grep or mention** `bench/harness/heldout.json` or `target/harness-heldout/`.
   The runner refuses any candidate that names a held-out task.
2. **Read raw traces, not summaries.** Use grep and cat on `trace.jsonl`, `checker.json`,
   `agent.jsonl` and `work/` of failing trials. Find *why* criteria failed (wrong file name,
   edited a file it should not, stopped early, tool error loop, misread the task).
   Example: `grep -l '"pass": false' target/harness-runs/<incumbent>/*/*/checker.json`.
3. **Start from a frontier candidate**: `cargo xtask harness-opt new <new-name> --from <frontier-name>`.
4. **Make exactly one additive change** in the new `candidate.json`: add a sentence to
   `extra_guidance` or one agent's `playbook`, or switch on one mechanism (`env_snapshot`).
   Do not delete or rewrite existing guidance (early shared rewrites regressed in Meta-Harness).
   Prefer mechanisms over wording: they transfer across models; wording is per model.
5. Write `target/harness-runs/<new-name>/pending_eval.json`:
   ```json
   {"parent": "<frontier-name>", "hypothesis": "…", "change": "…",
    "fixes": ["<dev task ids it should fix>"], "may_break": ["<dev task ids at risk>"]}
   ```
6. Do not run the bench yourself and do not edit other candidates, the task sets, the
   checkers or the score formula. Stop after writing the two files and say what you changed.
