//! HarnessBench's free mode (harness plan H0.5): the whole bench machinery
//! (scratch folders, the agent process, traces, checks, scores, resume, the
//! account-limit stop and the optimiser's decision) run with the fake agent,
//! with no tokens. Also checks the task sets themselves: every task fails
//! as it starts, and every scripted solution passes it.

use std::path::{Path, PathBuf};

use bhippi_harness::agent::AgentSpec;
use bhippi_harness::candidate::Candidate;
use bhippi_harness::check::{self, CheckInput};
use bhippi_harness::optimise::{self, Frontier};
use bhippi_harness::run::{self, RunOptions, Stopped};
use bhippi_harness::score::{ScoreConfig, summarize};
use bhippi_harness::task::{self, Task};
use bhippi_harness::trace::RunTrace;
use serde_json::Value;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn set(name: &str) -> Vec<Task> {
    task::load_set(&repo().join("bench/harness").join(name)).unwrap()
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bhippi-hb-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn no_external(_: &str, _: &Value, _: &Path) -> (bool, String) {
    (false, "not in this test".into())
}

fn cargo_target() -> PathBuf {
    // Shared with other runs of this test, so the scratch crates build once.
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/harness-cargo-test")
}

fn options<'a>(root: &Path, trials: u32, log: &'a dyn Fn(&str)) -> RunOptions<'a> {
    RunOptions {
        runs_dir: root.join("runs"),
        scratch_dir: root.join("scratch"),
        trials,
        agents: vec![AgentSpec::Fake { program: env!("CARGO_BIN_EXE_bhippi-fake-agent").into() }],
        cargo_target: cargo_target(),
        bhippi_program: None,
        spend_cap_usd: Some(1.0),
        daily_cap_usd: None,
        external: &no_external,
        log,
    }
}

#[test]
fn the_sets_are_sized_and_kept_apart() {
    let dev = set("dev.json");
    let heldout = set("heldout.json");
    // 24 first tasks plus 18 hard ones (harness plan H0.8).
    assert!((36..=48).contains(&dev.len()), "about 42 dev tasks, have {}", dev.len());
    assert!(heldout.len() >= 6);
    for t in &heldout {
        assert!(
            !dev.iter().any(|d| d.id == t.id || d.prompt == t.prompt),
            "{} is in both sets",
            t.id
        );
    }
    for tag in [
        "rust",
        "landing",
        "multi-file",
        "subagent",
        "long-context",
        "intent",
        "game",
        "hard",
        "hidden-test",
        "log",
        "ambiguous",
    ] {
        assert!(dev.iter().any(|t| t.tags.iter().any(|g| g == tag)), "no dev task tagged {tag}");
    }
}

#[test]
fn every_task_fails_as_it_starts() {
    let root = temp("start");
    for name in ["dev.json", "heldout.json"] {
        for t in set(name) {
            if t.tags.iter().any(|g| g == "game") {
                continue;
            }
            let work = root.join(&t.id);
            run::prepare_workdir(&t, &work).unwrap();
            let start = check::file_hashes(&work);
            let trace = RunTrace::default();
            // Its own target folder: the same scratch crates, unfixed, must not
            // overwrite the fixed builds of the parallel fake run.
            let target = cargo_target().join("start");
            let env = [("CARGO_TARGET_DIR".to_owned(), target.to_string_lossy().into_owned())];
            let report = check::check(
                &t,
                &CheckInput {
                    workdir: &work,
                    start: &start,
                    trace: &trace,
                    env: &env,
                    external: &no_external,
                },
            );
            assert!(!report.all_pass(), "{} passes before any work: {report:#?}", t.id);
        }
    }
}

#[test]
fn the_fake_agent_runs_the_whole_bench_for_free() {
    let root = temp("run");
    let dev = set("dev.json");
    let heldout = set("heldout.json");
    let chosen: Vec<&Task> =
        dev.iter().chain(&heldout).filter(|t| !t.tags.iter().any(|g| g == "game")).collect();
    let log = |_: &str| {};
    let mut candidate = Candidate::baseline();
    candidate.env_snapshot = true;
    let out = run::run_bench(&candidate, &chosen, &options(&root, 1, &log)).unwrap();
    assert_eq!(out.stopped, None);
    assert_eq!(out.records.len(), chosen.len());
    assert_eq!(out.spent_usd, 0.0);
    for r in &out.records {
        let t = chosen.iter().find(|t| t.id == r.task).unwrap();
        assert_eq!(r.all_pass, t.fake.is_some(), "{}: {r:?}", r.task);
    }
    // Raw traces, greppable, in the documented layout.
    let trial = run::trial_dir(&root.join("runs"), "baseline", "land-csv", "fake", 1);
    for file in [
        "prompt.txt",
        "system.txt",
        "command.json",
        "candidate.json",
        "agent.jsonl",
        "trace.jsonl",
        "reply.md",
        "checker.json",
        "score.json",
        "work/out/orders.csv",
    ] {
        assert!(trial.join(file).is_file(), "missing {file}");
    }
    let prompt = std::fs::read_to_string(trial.join("prompt.txt")).unwrap();
    assert!(prompt.starts_with("<environment>"), "the snapshot switch adds the environment");
    let trace = std::fs::read_to_string(trial.join("trace.jsonl")).unwrap();
    assert!(trace.contains("\"tool_call\"") && trace.contains("Write"));
    let system = std::fs::read_to_string(trial.join("system.txt")).unwrap();
    assert!(system.contains("Do what the user asked"));
    let sub = run::trial_dir(&root.join("runs"), "baseline", "subagent-split", "fake", 1);
    assert!(std::fs::read_to_string(sub.join("checker.json")).unwrap().contains("used Task"));

    // Resumable: nothing runs again.
    let again = run::run_bench(&candidate, &chosen, &options(&root, 1, &log)).unwrap();
    assert_eq!(again.reused, chosen.len());

    let summaries = summarize(&out.records, &ScoreConfig::default());
    assert_eq!(summaries[0].agent, "fake");
    assert!(summaries[0].score > 50.0);
}

#[test]
fn an_account_limit_stops_the_run_and_resumes_later() {
    let root = temp("limit");
    let tasks: Vec<Task> = serde_json::from_value(serde_json::json!([
        {"id": "a", "title": "a", "prompt": "FAKE_LIMIT now", "criteria": [{"kind": "file_exists", "path": "x"}]},
        {"id": "b", "title": "b", "prompt": "fine", "criteria": [{"kind": "file_exists", "path": "x"}]}
    ]))
    .unwrap();
    let chosen: Vec<&Task> = tasks.iter().collect();
    let log = |_: &str| {};
    let out = run::run_bench(&Candidate::baseline(), &chosen, &options(&root, 1, &log)).unwrap();
    assert!(matches!(out.stopped, Some(Stopped::AccountLimit { .. })), "{:?}", out.stopped);
    assert!(out.records.is_empty(), "the limited trial is not kept");
    let dir = run::trial_dir(&root.join("runs"), "baseline", "a", "fake", 1);
    assert!(!dir.join("score.json").exists());
}

#[test]
fn the_runner_decides_with_a_margin_on_fake_runs() {
    let root = temp("opt");
    let dev = set("dev.json");
    let chosen: Vec<&Task> = dev.iter().filter(|t| t.tags.iter().any(|g| g == "landing")).collect();
    let log = |_: &str| {};
    let cfg = ScoreConfig::default();
    let base = run::run_bench(&Candidate::baseline(), &chosen, &options(&root, 2, &log)).unwrap();
    let mut frontier = Frontier::default();
    let d = optimise::decide(&mut frontier, "baseline", None, &base.records, &[], &cfg);
    assert!(d.promoted);
    // Same agent, same answers: no better than noise, so not promoted.
    let mut same = Candidate::baseline();
    same.name = "same".into();
    same.parent = Some("baseline".into());
    same.extra_guidance = "Check your work.".into();
    let out = run::run_bench(&same, &chosen, &options(&root, 2, &log)).unwrap();
    let incumbent = run::load_records(&root.join("runs"), "baseline");
    let d = optimise::decide(
        &mut frontier,
        "same",
        Some("baseline".into()),
        &out.records,
        &incumbent,
        &cfg,
    );
    assert!(!d.promoted, "{d:?}");
    assert_eq!(frontier.incumbent.as_deref(), Some("baseline"));
}

#[test]
fn a_stored_trial_is_checked_again_after_a_checker_fix() {
    let root = temp("recheck");
    let dev = set("dev.json");
    let task = dev.iter().find(|t| t.id == "land-json-config").unwrap();
    let log = |_: &str| {};
    let out = run::run_bench(&Candidate::baseline(), &[task], &options(&root, 1, &log)).unwrap();
    assert!(out.records[0].all_pass);
    let dir = run::trial_dir(&root.join("runs"), "baseline", &task.id, "fake", 1);
    // A stricter checker: the stored work no longer passes, and the stored score says so.
    let mut stricter = task.clone();
    stricter.criteria.push(
        serde_json::from_value(serde_json::json!({"kind": "file_exists", "path": "nope.txt"}))
            .unwrap(),
    );
    let scratch = root.join("scratch");
    let r = run::recheck_trial(&stricter, &dir, &scratch, &cargo_target(), &no_external)
        .unwrap()
        .unwrap();
    assert!(!r.all_pass);
    assert_eq!(
        (r.criteria_passed, r.criteria_total),
        (task.criteria.len(), task.criteria.len() + 1)
    );
    assert!(!run::load_records(&root.join("runs"), "baseline")[0].all_pass);
    let back = run::recheck_trial(task, &dir, &scratch, &cargo_target(), &no_external).unwrap();
    assert!(back.unwrap().all_pass);
}
