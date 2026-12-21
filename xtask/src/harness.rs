//! `cargo xtask harness-bench` and `cargo xtask harness-opt` (harness plan
//! H0.4, H6.1–H6.3). The machinery is in `bhippi-harness`; this file reads
//! the arguments, finds the agents and Bhippi, adds the GameBench check, and
//! writes `scores.json` and `REPORT.md`.
//!
//! ```text
//! cargo xtask harness-bench [--agents claude,codex,fake] [--trials N] [--set dev|heldout]
//!     [--only id|tag,...] [--skip id|tag,...] [--candidate <name or candidate.json>]
//!     [--spend-cap USD] [--daily-cap USD] [--estimate] [--recheck] [--program bhippi.exe]
//! cargo xtask harness-opt eval <name> [--agents ...] [--trials N] [--spend-cap USD] [--daily-cap USD] [--yes]
//! cargo xtask harness-opt new <name> --from <parent>
//! cargo xtask harness-opt status | rescore
//! ```
//!
//! Runs go to `target/harness-runs/` (dev) or `target/harness-heldout/`
//! (held-out; `harness-opt` never touches it). Scratch folders are under the
//! system temp folder, outside this repo.

use std::path::{Path, PathBuf};

use bhippi_harness::agent::AgentSpec;
use bhippi_harness::candidate::Candidate;
use bhippi_harness::optimise::{self, Frontier, PendingEval};
use bhippi_harness::run::{self, RunOptions};
use bhippi_harness::score::{ScoreConfig, report, summarize};
use bhippi_harness::task::{self, Task, TaskSet};
use serde_json::Value;

use crate::Result;

fn value(args: &[String], flag: &str) -> Option<String> {
    args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned()
}

fn list(args: &[String], flag: &str) -> Vec<String> {
    value(args, flag)
        .map(|v| v.split(',').map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect())
        .unwrap_or_default()
}

fn money(args: &[String], flag: &str, default: Option<f64>) -> Result<Option<f64>> {
    match value(args, flag) {
        Some(v) => v.parse().map(Some).map_err(|_| format!("{flag} takes a number of USD")),
        None => Ok(default),
    }
}

fn runs_dir(root: &Path, set: TaskSet) -> PathBuf {
    root.join("target").join(match set {
        TaskSet::Dev => "harness-runs",
        TaskSet::HeldOut => "harness-heldout",
    })
}

/// The set's tasks, with GameBench prompts (`@gamebench:<id>`) filled in.
fn load_tasks(root: &Path, set: TaskSet) -> Result<Vec<Task>> {
    let mut tasks = task::load_set(&root.join("bench/harness").join(set.file_name()))?;
    let briefs = bhippi_game::bench::expanded_briefs();
    for t in &mut tasks {
        if let Some(id) = t.prompt.strip_prefix("@gamebench:") {
            let brief = briefs
                .iter()
                .find(|b| b.id == id)
                .ok_or_else(|| format!("task {}: no GameBench brief {id}", t.id))?;
            t.prompt = bhippi_game::bench::message(brief);
        }
    }
    Ok(tasks)
}

fn load_candidate(root: &Path, which: Option<&str>) -> Result<Candidate> {
    let path = match which {
        None => root.join("bench/harness/candidates/baseline.json"),
        Some(w) if w.ends_with(".json") => PathBuf::from(w),
        Some(name) => runs_dir(root, TaskSet::Dev).join(name).join("candidate.json"),
    };
    Candidate::load(&path)
}

fn fake_program() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "bhippi-fake-agent.exe" } else { "bhippi-fake-agent" };
    let p = crate::target_dir().join("debug").join(exe);
    p.is_file().then_some(p)
}

fn agents(args: &[String]) -> Result<Vec<AgentSpec>> {
    let mut names = list(args, "--agents");
    if names.is_empty() {
        names = vec!["claude".into(), "codex".into()];
    }
    let fake = fake_program();
    names.iter().map(|n| AgentSpec::locate(n, fake.as_deref())).collect()
}

/// GameBench's own gate as a criterion: `check` is `planned`, `phase` (at
/// least one phase passed) or `points` (at least `min`).
fn gamebench_check(program: Option<PathBuf>) -> impl Fn(&str, &Value, &Path) -> (bool, String) {
    move |name: &str, arg: &Value, dir: &Path| {
        if name != "gamebench" {
            return (false, format!("unknown external check {name}"));
        }
        let Some(program) = &program else {
            return (false, "no bhippi.exe to score the game with".into());
        };
        let mut o =
            bhippi_game::PlayerOptions::new(program, bhippi_engine::control::Mode::Headless);
        o.prefix = vec!["--player".into()];
        let brief = arg.get("brief").and_then(Value::as_str).unwrap_or("custom");
        let s = bhippi_game::bench::score(&o, dir, brief);
        let detail = format!(
            "{} points, phases {}/{}, requirements {}/{}",
            s.points, s.phases_passed, s.phases, s.requirements_passed, s.requirements
        );
        let pass = match arg.get("check").and_then(Value::as_str) {
            Some("planned") => s.planned,
            Some("phase") => s.phases_passed >= 1,
            Some("points") => {
                u64::from(s.points) >= arg.get("min").and_then(Value::as_u64).unwrap_or(50)
            }
            _ => false,
        };
        (pass, detail)
    }
}

/// `harness-bench --recheck`: stored trials of the chosen tasks checked again
/// with the current criteria (after a checker fix); no agent runs, no spend.
fn recheck(
    root: &Path,
    dir: &Path,
    candidate: &str,
    chosen: &[&Task],
    agents: &[&str],
    trials: u32,
    args: &[String],
) -> Result {
    let external = gamebench_check(crate::bench_program(args).ok());
    let scratch = std::env::temp_dir().join("bhippi-harness");
    let target = root.join("target").join("harness-cargo");
    let (mut seen, mut changed) = (0, 0);
    for task in chosen {
        for agent in agents {
            for trial in 1..=trials {
                let trial_dir = run::trial_dir(dir, candidate, &task.id, agent, trial);
                let before = std::fs::read_to_string(trial_dir.join("checker.json")).ok();
                let Some(r) = run::recheck_trial(task, &trial_dir, &scratch, &target, &external)?
                else {
                    continue;
                };
                seen += 1;
                let after = std::fs::read_to_string(trial_dir.join("checker.json")).ok();
                if before != after {
                    changed += 1;
                }
                println!(
                    "{} · {agent} · trial {trial}: {}/{} criteria{}",
                    task.id,
                    r.criteria_passed,
                    r.criteria_total,
                    if r.all_pass { " (all pass)" } else { "" }
                );
            }
        }
    }
    println!("re-checked {seen} stored trials, {changed} with a different result");
    Ok(())
}

/// `cargo xtask harness-bench`.
pub fn bench(root: &Path, args: &[String]) -> Result {
    let set = match value(args, "--set").as_deref() {
        None | Some("dev") => TaskSet::Dev,
        Some("heldout") => TaskSet::HeldOut,
        Some(other) => return Err(format!("--set dev or heldout (got {other})")),
    };
    let trials: u32 = value(args, "--trials")
        .map_or(Ok(1), |t| t.parse().map_err(|_| "--trials takes a number".to_string()))?;
    let candidate = load_candidate(root, value(args, "--candidate").as_deref())?;
    let tasks = load_tasks(root, set)?;
    let chosen = task::select(&tasks, &list(args, "--only"), &list(args, "--skip"));
    if chosen.is_empty() {
        return Err("no tasks match --only/--skip".into());
    }
    let agents = agents(args)?;
    let dir = runs_dir(root, set);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ids: Vec<&str> = agents.iter().map(AgentSpec::id).collect();
    if args.iter().any(|a| a == "--recheck") {
        return recheck(root, &dir, &candidate.name, &chosen, &ids, trials, args);
    }
    let estimate = optimise::estimate(&dir, &candidate.name, &chosen, &ids, trials);
    println!(
        "HarnessBench: {} · {} tasks × {} trials × {} → {} trials, estimated ${estimate:.2} for trials not yet stored (from earlier trials; $0.25 per unseen task)",
        candidate.name,
        chosen.len(),
        trials,
        ids.join(", "),
        chosen.len() * trials as usize * ids.len()
    );
    if args.iter().any(|a| a == "--estimate") {
        return Ok(());
    }
    let program = crate::bench_program(args).ok();
    let external = gamebench_check(program.clone());
    let log = |line: &str| println!("{line}");
    let opts = RunOptions {
        runs_dir: dir.clone(),
        scratch_dir: std::env::temp_dir().join("bhippi-harness"),
        trials,
        agents,
        cargo_target: root.join("target").join("harness-cargo"),
        bhippi_program: program,
        spend_cap_usd: money(args, "--spend-cap", Some(10.0))?,
        daily_cap_usd: money(args, "--daily-cap", Some(30.0))?,
        external: &external,
        log: &log,
    };
    let outcome = run::run_bench(&candidate, &chosen, &opts)?;
    let cfg = ScoreConfig::default();
    let summaries = summarize(&outcome.records, &cfg);
    let cand_dir = dir.join(&candidate.name);
    std::fs::write(
        cand_dir.join("scores.json"),
        serde_json::to_string_pretty(&serde_json::json!({
            "candidate": candidate.name,
            "set": set,
            "config": cfg,
            "summaries": summaries,
            "records": outcome.records,
            "stopped": outcome.stopped.as_ref().map(ToString::to_string),
        }))
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let mut md = report(&format!("HarnessBench: {}", candidate.name), &summaries);
    if let Some(stop) = &outcome.stopped {
        md.push_str(&format!("\nStopped early: {stop}. Run the same command again to resume.\n"));
    }
    std::fs::write(cand_dir.join("REPORT.md"), &md).map_err(|e| e.to_string())?;
    print!("{md}");
    println!(
        "spent ${:.2} this run ({} trials reused); traces in {}",
        outcome.spent_usd,
        outcome.reused,
        cand_dir.display()
    );
    Ok(())
}

/// `cargo xtask harness-opt`.
pub fn opt(root: &Path, args: &[String]) -> Result {
    let dir = runs_dir(root, TaskSet::Dev);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let frontier_path = dir.join("frontier.json");
    let cfg = ScoreConfig::default();
    match args.first().map(String::as_str) {
        Some("status") => {
            let f = Frontier::load(&frontier_path);
            println!("incumbent: {}", f.incumbent.as_deref().unwrap_or("none"));
            for e in &f.entries {
                let mark = if f.pareto.contains(&e.name) { "*" } else { " " };
                println!(
                    "{mark} {:<24} score {:>6.1} {:<8} cost ${:.3}/trial  ({})",
                    e.name,
                    e.score,
                    e.noise.map(|n| format!("±{n:.1}")).unwrap_or_default(),
                    e.cost_usd,
                    e.parent.as_deref().unwrap_or("-")
                );
            }
            println!("* on the Pareto frontier (score vs cost)");
            Ok(())
        }
        Some("rescore") => {
            let mut f = Frontier::load(&frontier_path);
            optimise::rescore(&mut f, &dir, &cfg);
            f.save(&frontier_path)?;
            println!("re-scored {} candidates under {}", f.entries.len(), bhippi_harness::score::FORMULA);
            Ok(())
        }
        Some("new") => {
            let name = args.get(1).ok_or("harness-opt new <name> --from <parent>")?;
            let parent = value(args, "--from").ok_or("harness-opt new needs --from <parent>")?;
            let mut c = load_candidate(root, Some(&parent))?;
            c.parent = Some(c.name.clone());
            c.name = name.clone();
            c.validate()?;
            let out = dir.join(name);
            if out.join("candidate.json").exists() {
                return Err(format!("{} already exists", out.display()));
            }
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            std::fs::write(
                out.join("candidate.json"),
                serde_json::to_string_pretty(&c).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            println!("wrote {}; make one additive change and write pending_eval.json", out.display());
            Ok(())
        }
        Some("eval") => eval(root, &dir, &frontier_path, &args[1..], &cfg),
        _ => Err("usage: cargo xtask harness-opt eval <name> | new <name> --from <parent> | status | rescore".into()),
    }
}

fn eval(
    root: &Path,
    dir: &Path,
    frontier_path: &Path,
    args: &[String],
    cfg: &ScoreConfig,
) -> Result {
    let name = args.first().ok_or("harness-opt eval <name>")?;
    let cand_dir = dir.join(name);
    let candidate = if name == "baseline" && !cand_dir.join("candidate.json").exists() {
        load_candidate(root, None)?
    } else {
        Candidate::load(&cand_dir.join("candidate.json"))?
    };
    let dev = load_tasks(root, TaskSet::Dev)?;
    let heldout = load_tasks(root, TaskSet::HeldOut)?;
    // The held-out set never reaches the search.
    optimise::check_heldout_untouched(&cand_dir, &heldout)?;
    let pending: Option<PendingEval> =
        match std::fs::read_to_string(cand_dir.join("pending_eval.json")) {
            Ok(text) => {
                Some(serde_json::from_str(&text).map_err(|e| format!("pending_eval.json: {e}"))?)
            }
            Err(_) if candidate.parent.is_none() => None,
            Err(_) => return Err(format!("{name} has no pending_eval.json")),
        };
    if let Some(p) = &pending {
        p.validate(&dev)?;
    }
    let trials: u32 = value(args, "--trials")
        .map_or(Ok(3), |t| t.parse().map_err(|_| "--trials takes a number".to_string()))?;
    let agents = agents(args)?;
    let ids: Vec<&str> = agents.iter().map(AgentSpec::id).collect();
    let chosen = task::select(&dev, &list(args, "--only"), &list(args, "--skip"));
    let estimate = optimise::estimate(dir, &candidate.name, &chosen, &ids, trials);
    let spend_cap = money(args, "--spend-cap", Some(5.0))?;
    let daily_cap = money(args, "--daily-cap", Some(20.0))?;
    println!(
        "harness-opt eval {name}: {} dev tasks × {trials} trials × {} — estimated ${estimate:.2}; caps ${:.2} this run, ${:.2} today (spent ${:.2})",
        chosen.len(),
        ids.join(", "),
        spend_cap.unwrap_or(f64::INFINITY),
        daily_cap.unwrap_or(f64::INFINITY),
        run::spent_today(dir)
    );
    if estimate > 0.0 && !args.iter().any(|a| a == "--yes") {
        return Err("not run: add --yes after reading the estimate above".into());
    }
    let program = crate::bench_program(args).ok();
    let external = gamebench_check(program.clone());
    let log = |line: &str| println!("{line}");
    let opts = RunOptions {
        runs_dir: dir.to_owned(),
        scratch_dir: std::env::temp_dir().join("bhippi-harness"),
        trials,
        agents,
        cargo_target: root.join("target").join("harness-cargo"),
        bhippi_program: program,
        spend_cap_usd: spend_cap,
        daily_cap_usd: daily_cap,
        external: &external,
        log: &log,
    };
    let outcome = run::run_bench(&candidate, &chosen, &opts)?;
    if let Some(stop) = &outcome.stopped {
        println!("stopped: {stop}. Run the same command again to resume; nothing was decided.");
        return Ok(());
    }
    let mut frontier = Frontier::load(frontier_path);
    let incumbent_records = frontier
        .incumbent
        .as_deref()
        .filter(|inc| *inc != name)
        .map(|inc| run::load_records(dir, inc))
        .unwrap_or_default();
    let decision = optimise::decide(
        &mut frontier,
        name,
        candidate.parent.clone(),
        &outcome.records,
        &incumbent_records,
        cfg,
    );
    frontier.save(frontier_path)?;
    std::fs::write(
        cand_dir.join("decision.json"),
        serde_json::to_string_pretty(&decision).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let summaries = summarize(&outcome.records, cfg);
    std::fs::write(
        cand_dir.join("REPORT.md"),
        report(&format!("HarnessBench: {name}"), &summaries),
    )
    .map_err(|e| e.to_string())?;
    println!(
        "{name}: {} — {}{}",
        if decision.promoted { "promoted" } else { "kept out" },
        decision.reason,
        if decision.on_pareto { " (on the Pareto frontier)" } else { "" }
    );
    Ok(())
}
