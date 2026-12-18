//! HarnessBench (docs/harness-plan.md H0, H5, H6).
//!
//! A fixed set of agent tasks (`bench/harness/dev.json`, ~24 tasks) and a
//! held-out set (`bench/harness/heldout.json`, never read by the optimiser),
//! each with deterministic checkers. [`run::run_bench`] runs a harness
//! candidate ([`candidate::Candidate`]: guidance switches, playbooks, models,
//! limits, tool switches) on the tasks with Claude Code, Codex or the free
//! fake agent, each trial in a fresh scratch folder outside the repo, and
//! keeps a raw trace of everything in
//! `target/harness-runs/<candidate>/<task>/<agent>-t<trial>/`. [`score`] turns
//! the trials into a score (criteria rate + 0.5 × all-pass − cost term) with
//! noise from repeated trials; [`optimise`] is the H6 runner that compares a
//! proposed candidate with the incumbent and keeps the Pareto frontier.

pub mod agent;
pub mod candidate;
pub mod check;
pub mod optimise;
pub mod run;
pub mod score;
pub mod snapshot;
pub mod task;
pub mod trace;

/// Unix milliseconds now.
pub fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
