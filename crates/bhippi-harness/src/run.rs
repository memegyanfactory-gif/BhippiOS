//! Running a candidate on tasks: one scratch folder per trial, the agent
//! started headless with a time limit, its output kept as a raw trace, the
//! folder checked, and the facts saved. Resumable: a trial with a
//! `score.json` is not run again. Spend caps stop a run before a trial that
//! would pass them; an account limit stops it at once (resume later).
//!
//! Layout of one trial, `<runs>/<candidate>/<task>/<agent>-t<trial>/`:
//! `prompt.txt` (the message sent), `system.txt` (the standing guidance),
//! `command.json` (program and arguments), `candidate.json`, `agent.jsonl`
//! (raw stdout, each line prefixed by nothing — times are in `trace.jsonl`),
//! `stderr.txt`, `trace.jsonl` (normalized steps with times), `reply.md`,
//! `checker.json`, `score.json`, and `work/` (the folder as the agent left
//! it, without `.git` and `target`).

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::agent::{AgentSpec, Format};
use crate::candidate::Candidate;
use crate::check::{self, CheckInput, External};
use crate::score::{TrialEnd, TrialRecord};
use crate::task::Task;
use crate::trace::{self, Line, RunTrace};

pub struct RunOptions<'a> {
    /// Where traces go: `target/harness-runs` (dev) or
    /// `target/harness-heldout` (held-out).
    pub runs_dir: PathBuf,
    /// Where scratch folders are made: outside the repo, so no agent reads
    /// the repo's own CLAUDE.md or AGENTS.md.
    pub scratch_dir: PathBuf,
    pub trials: u32,
    pub agents: Vec<AgentSpec>,
    /// Root for the scratch workspaces' separate Cargo build directories.
    pub cargo_target: PathBuf,
    /// `bhippi.exe` for `--game-mcp`, when tasks need the game tools.
    pub bhippi_program: Option<PathBuf>,
    /// Stop before a trial when this run's spend would pass it (USD).
    pub spend_cap_usd: Option<f64>,
    /// Stop before a trial when today's spend (all runs) would pass it.
    pub daily_cap_usd: Option<f64>,
    pub external: External<'a>,
    /// Progress lines go here.
    pub log: &'a dyn Fn(&str),
}

/// Why a run stopped early.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Stopped {
    SpendCap { spent: f64, cap: f64 },
    DailyCap { spent: f64, cap: f64 },
    AccountLimit { agent: String, message: String },
}

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SpendCap { spent, cap } => {
                write!(f, "spend cap reached: ${spent:.2} of ${cap:.2} for this run")
            }
            Self::DailyCap { spent, cap } => {
                write!(f, "daily cap reached: ${spent:.2} of ${cap:.2} today")
            }
            Self::AccountLimit { agent, message } => {
                write!(f, "{agent} hit an account limit: {message}")
            }
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct RunOutcome {
    pub records: Vec<TrialRecord>,
    /// Trials that were already done (resumed), counted in `records`.
    pub reused: usize,
    pub spent_usd: f64,
    pub stopped: Option<Stopped>,
}

/// The folder of one trial.
pub fn trial_dir(runs_dir: &Path, candidate: &str, task: &str, agent: &str, trial: u32) -> PathBuf {
    runs_dir.join(candidate).join(task).join(format!("{agent}-t{trial}"))
}

#[derive(Serialize, Deserialize)]
struct SpendLine {
    day: i64,
    usd: f64,
    candidate: String,
    task: String,
    agent: String,
}

fn today() -> i64 {
    crate::now_millis() / 86_400_000
}

/// USD spent today across every run under `runs_dir` (`spend.jsonl`).
pub fn spent_today(runs_dir: &Path) -> f64 {
    std::fs::read_to_string(runs_dir.join("spend.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<SpendLine>(l).ok())
        .filter(|s| s.day == today())
        .map(|s| s.usd)
        .sum()
}

/// What a trial is expected to cost: the mean of earlier trials of the same
/// task and agent under any candidate, else of the agent, else a guess.
pub fn estimate_trial(runs_dir: &Path, task: &str, agent: &str) -> f64 {
    let lines = std::fs::read_to_string(runs_dir.join("spend.jsonl")).unwrap_or_default();
    let all: Vec<SpendLine> = lines.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    let mean = |xs: Vec<f64>| (!xs.is_empty()).then(|| xs.iter().sum::<f64>() / xs.len() as f64);
    mean(all.iter().filter(|s| s.task == task && s.agent == agent).map(|s| s.usd).collect())
        .or_else(|| mean(all.iter().filter(|s| s.agent == agent).map(|s| s.usd).collect()))
        .unwrap_or(if agent == "fake" { 0.0 } else { 0.25 })
}

pub fn run_bench(
    candidate: &Candidate,
    tasks: &[&Task],
    opts: &RunOptions,
) -> Result<RunOutcome, String> {
    candidate.validate()?;
    let cand_dir = opts.runs_dir.join(&candidate.name);
    std::fs::create_dir_all(&cand_dir).map_err(|e| e.to_string())?;
    write_json(&cand_dir.join("candidate.json"), candidate)?;
    let mut out = RunOutcome::default();
    'rounds: for trial in 1..=opts.trials {
        for task in tasks {
            for agent in &opts.agents {
                let dir = trial_dir(&opts.runs_dir, &candidate.name, &task.id, agent.id(), trial);
                if let Some(done) = read_record(&dir) {
                    out.records.push(done);
                    out.reused += 1;
                    continue;
                }
                let estimate = estimate_trial(&opts.runs_dir, &task.id, agent.id());
                if let Some(cap) = opts.spend_cap_usd
                    && out.spent_usd + estimate > cap
                {
                    out.stopped = Some(Stopped::SpendCap { spent: out.spent_usd, cap });
                    break 'rounds;
                }
                if let Some(cap) = opts.daily_cap_usd {
                    let spent = spent_today(&opts.runs_dir);
                    if spent + estimate > cap {
                        out.stopped = Some(Stopped::DailyCap { spent, cap });
                        break 'rounds;
                    }
                }
                (opts.log)(&format!(
                    "{} · {} · {} · trial {trial}",
                    candidate.name,
                    task.id,
                    agent.id()
                ));
                let (record, trace) = run_trial(candidate, task, agent, trial, &dir, opts)?;
                (opts.log)(&format!(
                    "   {}/{} criteria{} · ${:.3}{} · {:.0} s",
                    record.criteria_passed,
                    record.criteria_total,
                    if record.all_pass { " (all pass)" } else { "" },
                    record.cost_usd,
                    if record.cost_estimated { " est." } else { "" },
                    record.wall_ms as f64 / 1000.0
                ));
                if trace.limit_hit {
                    // Not saved as a result: the trial runs again on resume.
                    let _ = std::fs::remove_file(dir.join("score.json"));
                    let message = trace.error.clone().unwrap_or_default();
                    out.stopped = Some(Stopped::AccountLimit { agent: agent.id().into(), message });
                    break 'rounds;
                }
                out.spent_usd += record.cost_usd;
                append_spend(
                    &opts.runs_dir,
                    &SpendLine {
                        day: today(),
                        usd: record.cost_usd,
                        candidate: candidate.name.clone(),
                        task: task.id.clone(),
                        agent: agent.id().into(),
                    },
                )?;
                out.records.push(record);
            }
        }
    }
    Ok(out)
}

fn read_record(dir: &Path) -> Option<TrialRecord> {
    serde_json::from_str(&std::fs::read_to_string(dir.join("score.json")).ok()?).ok()
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

fn append_spend(runs_dir: &Path, line: &SpendLine) -> Result<(), String> {
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(runs_dir.join("spend.jsonl"))
        .map_err(|e| e.to_string())?;
    writeln!(f, "{}", serde_json::to_string(line).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}

/// Makes the task's starting folder: its files, generated files, a git
/// repository with one commit (agents expect one; `git diff` works).
pub fn prepare_workdir(task: &Task, workdir: &Path) -> Result<(), String> {
    if workdir.exists() {
        std::fs::remove_dir_all(workdir)
            .map_err(|e| format!("cannot clear {}: {e}", workdir.display()))?;
    }
    std::fs::create_dir_all(workdir).map_err(|e| e.to_string())?;
    let write = |rel: &str, body: &str| -> Result<(), String> {
        let path = workdir.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(&path, body).map_err(|e| format!("cannot write {}: {e}", path.display()))
    };
    for (rel, body) in &task.files {
        write(rel, body)?;
    }
    for g in &task.generate {
        write(&g.path, &g.render())?;
    }
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .current_dir(workdir)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    };
    if git(&["init", "-q", "-b", "main"]) {
        git(&["add", "-A"]);
        git(&[
            "-c",
            "user.name=HarnessBench",
            "-c",
            "user.email=bench@localhost",
            "-c",
            "core.autocrlf=false",
            "commit",
            "-q",
            "-m",
            "Task start",
        ]);
    }
    Ok(())
}

fn run_trial(
    candidate: &Candidate,
    task: &Task,
    agent: &AgentSpec,
    trial: u32,
    dir: &Path,
    opts: &RunOptions,
) -> Result<(TrialRecord, RunTrace), String> {
    if dir.exists() {
        std::fs::remove_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let workdir = opts
        .scratch_dir
        .join(&candidate.name)
        .join(&task.id)
        .join(format!("{}-t{trial}", agent.id()));
    prepare_workdir(task, &workdir)?;
    let start = check::file_hashes(&workdir);

    let mut prompt = String::new();
    if candidate.env_snapshot {
        prompt.push_str(&crate::snapshot::snapshot(&workdir));
    }
    prompt.push_str(&task.prompt);
    let system = candidate.system_text(agent.id());
    let mut mcp = Vec::new();
    if candidate.tools.game_mcp
        && task.mcp.iter().any(|m| m == "bhippi-game")
        && let Some(program) = &opts.bhippi_program
    {
        // The agent starts in the scratch folder: a relative path would not resolve there.
        let program = std::path::absolute(program).unwrap_or_else(|_| program.clone());
        mcp.push(("bhippi-game".to_owned(), program, vec!["--game-mcp".to_owned()]));
    }
    std::fs::write(dir.join("prompt.txt"), &prompt).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("system.txt"), &system).map_err(|e| e.to_string())?;
    write_json(&dir.join("candidate.json"), candidate)?;
    // Scratch crates reuse package and test names. Sharing a target directory
    // can run another workspace's test executable when timestamps overlap.
    // Keep the suffix short for Windows paths.
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut key = DefaultHasher::new();
    workdir.hash(&mut key);
    let target = opts.cargo_target.join(format!("{:016x}", key.finish()));
    std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    let mut cmd = agent.command(candidate, &system, &mcp, &workdir, std::slice::from_ref(&target));
    let mut env: Vec<(String, String)> =
        vec![("CARGO_TARGET_DIR".into(), target.to_string_lossy().into_owned())];
    if let (AgentSpec::Fake { .. }, Some(fake)) = (agent, &task.fake) {
        let path = dir.join("fake-solution.json");
        write_json(&path, fake)?;
        env.push(("FAKE_BENCH_SOLUTION".into(), path.to_string_lossy().into_owned()));
    }
    for (k, v) in &env {
        cmd.env(k, v);
    }
    write_json(
        &dir.join("command.json"),
        &serde_json::json!({
            "program": cmd.get_program().to_string_lossy(),
            "args": cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>(),
            "cwd": workdir,
            "env": env.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>(),
        }),
    )?;

    let minutes = candidate.limits.minutes_per_trial.unwrap_or(task.minutes);
    let started = Instant::now();
    let (lines, end, spawn_error) =
        run_process(cmd, &prompt, dir, Duration::from_secs(u64::from(minutes) * 60));
    let wall_ms = started.elapsed().as_millis() as u64;
    let raw: String = lines.iter().map(|l| format!("{}\n", l.text)).collect();
    std::fs::write(dir.join("agent.jsonl"), raw).map_err(|e| e.to_string())?;
    let mut trace = match agent.format() {
        Format::Claude => trace::parse_claude(&lines),
        Format::Codex => trace::parse_codex(&lines),
    };
    if trace.model.is_none() {
        trace.model = candidate.model(agent.id());
    }
    let mut events = String::new();
    for e in &trace.events {
        events.push_str(&serde_json::to_string(e).map_err(|e| e.to_string())?);
        events.push('\n');
    }
    std::fs::write(dir.join("trace.jsonl"), events).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("reply.md"), &trace.reply).map_err(|e| e.to_string())?;

    let report = check::check(
        task,
        &CheckInput {
            workdir: &workdir,
            start: &start,
            trace: &trace,
            env: &env[..1],
            external: opts.external,
        },
    );
    write_json(&dir.join("checker.json"), &report)?;
    let end = match (end, &spawn_error) {
        (_, Some(_)) => TrialEnd::NotStarted,
        (TrialEnd::Finished, None) if trace.error.is_some() => TrialEnd::AgentError,
        (e, None) => e,
    };
    let record = TrialRecord {
        candidate: candidate.name.clone(),
        task: task.id.clone(),
        agent: agent.id().into(),
        trial,
        model: trace.model.clone(),
        end,
        error: spawn_error.or_else(|| trace.error.clone()),
        criteria_passed: report.passed(),
        criteria_total: report.criteria.len(),
        all_pass: report.all_pass(),
        cost_usd: trace.cost_usd.unwrap_or(0.0),
        cost_estimated: trace.cost_estimated,
        wall_ms,
        ttft_ms: trace.ttft_ms,
        tool_calls: trace.tool_calls,
        tool_errors: trace.tool_errors,
        input_tokens: trace.input_tokens,
        output_tokens: trace.output_tokens,
        cache_read_tokens: trace.cache_read_tokens,
        cache_write_tokens: trace.cache_write_tokens,
        finished_at: crate::now_millis(),
    };
    write_json(&dir.join("score.json"), &record)?;
    copy_tree(&workdir, &dir.join("work"));
    Ok((record, trace))
}

/// Runs the agent, feeding `prompt` on stdin; returns stdout lines with
/// arrival times, how it ended, and a start error.
fn run_process(
    mut cmd: std::process::Command,
    prompt: &str,
    dir: &Path,
    limit: Duration,
) -> (Vec<Line>, TrialEnd, Option<String>) {
    let stderr = std::fs::File::create(dir.join("stderr.txt")).ok();
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(match stderr {
        Some(f) => Stdio::from(f),
        None => Stdio::null(),
    });
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return (Vec::new(), TrialEnd::NotStarted, Some(format!("could not start: {e}"))),
    };
    let started = Instant::now();
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(prompt.as_bytes());
        // Dropped here: the agent sees the end of its input.
    }
    let (tx, rx) = std::sync::mpsc::channel::<Line>();
    let reader = child.stdout.take().map(|stdout| {
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(text) = line else { break };
                let at_ms = started.elapsed().as_millis() as u64;
                if tx.send(Line { at_ms, text }).is_err() {
                    break;
                }
            }
        })
    });
    let mut end = TrialEnd::Finished;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() > limit => {
                let _ = child.kill();
                let _ = child.wait();
                end = TrialEnd::Timeout;
                break;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(_) => break,
        }
    }
    if let Some(reader) = reader {
        let _ = reader.join();
    }
    (rx.try_iter().collect(), end, None)
}

/// Copies a folder, leaving out `.git`, `target` and `node_modules`.
fn copy_tree(from: &Path, to: &Path) {
    let Ok(entries) = std::fs::read_dir(from) else { return };
    let _ = std::fs::create_dir_all(to);
    for entry in entries.flatten() {
        let name = entry.file_name();
        let path = entry.path();
        if path.is_dir() {
            if !matches!(name.to_str(), Some(".git" | "target" | "node_modules")) {
                copy_tree(&path, &to.join(&name));
            }
        } else {
            let _ = std::fs::copy(&path, to.join(&name));
        }
    }
}

/// Checks a stored trial again with the task's current criteria, without
/// running the agent: after a checker fix, a trial is judged on what the
/// agent really did (its `work/` copy and raw output) instead of being paid
/// for twice. Rewrites `checker.json` and the pass fields of `score.json`;
/// `None` when the trial has no stored result.
pub fn recheck_trial(
    task: &Task,
    dir: &Path,
    scratch_dir: &Path,
    cargo_target: &Path,
    external: External,
) -> Result<Option<TrialRecord>, String> {
    let Some(mut record) = read_record(dir) else { return Ok(None) };
    let start_dir = scratch_dir.join("recheck-start");
    prepare_workdir(task, &start_dir)?;
    let start = check::file_hashes(&start_dir);
    let work = scratch_dir.join("recheck-work");
    if work.exists() {
        std::fs::remove_dir_all(&work).map_err(|e| e.to_string())?;
    }
    copy_tree(&dir.join("work"), &work);
    let raw = std::fs::read_to_string(dir.join("agent.jsonl")).unwrap_or_default();
    let lines: Vec<Line> = raw.lines().map(|text| Line { at_ms: 0, text: text.into() }).collect();
    let trace = match record.agent.as_str() {
        "codex" => trace::parse_codex(&lines),
        _ => trace::parse_claude(&lines),
    };
    let env = [("CARGO_TARGET_DIR".to_owned(), cargo_target.to_string_lossy().into_owned())];
    let report = check::check(
        task,
        &CheckInput { workdir: &work, start: &start, trace: &trace, env: &env, external },
    );
    write_json(&dir.join("checker.json"), &report)?;
    record.criteria_passed = report.passed();
    record.criteria_total = report.criteria.len();
    record.all_pass = report.all_pass();
    write_json(&dir.join("score.json"), &record)?;
    Ok(Some(record))
}

/// Reads every stored trial of a candidate (any agent, any task).
pub fn load_records(runs_dir: &Path, candidate: &str) -> Vec<TrialRecord> {
    let mut out = Vec::new();
    let Ok(tasks) = std::fs::read_dir(runs_dir.join(candidate)) else { return out };
    let mut tasks: Vec<_> = tasks.flatten().filter(|e| e.path().is_dir()).collect();
    tasks.sort_by_key(|e| e.file_name());
    for task in tasks {
        let Ok(trials) = std::fs::read_dir(task.path()) else { continue };
        let mut trials: Vec<_> = trials.flatten().collect();
        trials.sort_by_key(|e| e.file_name());
        for trial in trials {
            if let Some(r) = read_record(&trial.path()) {
                out.push(r);
            }
        }
    }
    out
}

/// Records grouped by task, for reports.
pub fn by_task(records: &[TrialRecord]) -> BTreeMap<String, Vec<&TrialRecord>> {
    let mut map: BTreeMap<String, Vec<&TrialRecord>> = BTreeMap::new();
    for r in records {
        map.entry(r.task.clone()).or_default().push(r);
    }
    map
}
