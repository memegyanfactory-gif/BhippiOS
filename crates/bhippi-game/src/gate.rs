//! The phase gate (engine plan §7.5, G2.19): tests, replays with the
//! no-input control, `game_phase_check` and `game_phase_complete`.
//!
//! Only this module (as [`Actor::Verifier`]) marks things passed. A test
//! passes when its `check()` returns true, its file still matches the hash
//! it was locked with, and, when it sends input, the same run with no input
//! does not pass (so it checks real behaviour, not the scene's start).

use std::path::Path;
use std::time::Duration;

use bhippi_engine::control::{Command, Event, Mode};
use bhippi_engine::files::kinds::Status;
use bhippi_engine::files::{Migrations, validate_project};
use bhippi_engine::world::EngineError;
use serde::Serialize;

use crate::plan::{Actor, Ledger, sha256_hex};
use crate::{PlayerHost, PlayerOptions};

/// One test's verdict.
#[derive(Clone, Debug, Serialize)]
pub struct TestVerdict {
    pub id: String,
    pub file: String,
    pub passed: bool,
    /// Why it failed (empty when it passed).
    pub reason: String,
    /// The no-input control: `Some(true)` when the run without input also
    /// passed (so the test proves nothing), `None` when there was no input.
    pub passes_without_input: Option<bool>,
}

/// One gate item.
#[derive(Clone, Debug, Serialize)]
pub struct Item {
    pub check: String,
    pub ok: bool,
    /// What is wrong, item by item.
    pub problems: Vec<String>,
}

/// The gate's answer for a phase.
#[derive(Clone, Debug, Serialize)]
pub struct PhaseReport {
    pub phase: String,
    pub passed: bool,
    pub items: Vec<Item>,
    pub tests: Vec<TestVerdict>,
}

/// Runs one test file in a headless player: (passed, message, inputs).
fn run_test(
    player: &PlayerOptions,
    root: &Path,
    file: &str,
    no_input: bool,
) -> Result<(bool, String, usize), EngineError> {
    let mut options = player.clone();
    options.mode = Mode::Headless;
    let mut host = PlayerHost::spawn(options)?;
    let loaded = host.request(
        Command::Load { project: root.to_path_buf(), seed: Some(1) },
        Duration::from_secs(30),
    );
    if let Some(Event::Error { error }) = loaded {
        host.quit();
        return Err(error);
    }
    host.send(Command::Test { file: file.to_string(), no_input })?;
    let result = loop {
        match host.recv(Duration::from_secs(600)) {
            Some(Event::TestResult { passed, message, inputs, .. }) => {
                break Ok((passed, message, inputs));
            }
            Some(Event::Error { error }) => {
                break Ok((false, format!("{}: {}", error.code, error.message), 0));
            }
            Some(_) => {}
            None => {
                break Err(EngineError::new(
                    "test_timeout",
                    file,
                    "The test did not finish in 10 minutes.",
                )
                .fix("Look for an endless loop."));
            }
        }
    };
    host.quit();
    result
}

/// Runs a test with its control and decides.
pub fn verdict(
    player: &PlayerOptions,
    root: &Path,
    id: &str,
    file: &str,
    locked_hash: Option<&str>,
) -> TestVerdict {
    let mut v = TestVerdict {
        id: id.into(),
        file: file.into(),
        passed: false,
        reason: String::new(),
        passes_without_input: None,
    };
    if let Some(hash) = locked_hash {
        match std::fs::read(root.join(file)) {
            Ok(bytes) if sha256_hex(&bytes) == hash => {}
            Ok(_) => {
                v.reason = "the locked test was changed since the user approved it".into();
                return v;
            }
            Err(e) => {
                v.reason = format!("the test file is missing ({e})");
                return v;
            }
        }
    }
    match run_test(player, root, file, false) {
        Err(e) => v.reason = format!("{}: {}", e.code, e.message),
        Ok((false, message, _)) => {
            v.reason =
                if message.is_empty() { "check() did not return true".into() } else { message }
        }
        Ok((true, _, 0)) => v.passed = true,
        Ok((true, _, _)) => match run_test(player, root, file, true) {
            Ok((true, _, _)) => {
                v.passes_without_input = Some(true);
                v.reason =
                    "it also passes with no input, so it does not check the behaviour".into();
            }
            Ok((false, _, _)) => {
                v.passes_without_input = Some(false);
                v.passed = true;
            }
            Err(e) => v.reason = format!("the no-input control failed to run: {}", e.message),
        },
    }
    v
}

/// Runs tests (all, or one id) and records the results in the ledger.
pub fn game_test(
    player: &PlayerOptions,
    root: &Path,
    only: Option<&str>,
) -> Result<Vec<TestVerdict>, EngineError> {
    let mut ledger = Ledger::load(root)?;
    let tests: Vec<(String, String, Option<String>)> = ledger
        .plan
        .phases
        .iter()
        .flat_map(|p| &p.tests)
        .filter(|t| only.is_none_or(|id| t.id == id))
        .map(|t| (t.id.clone(), t.file.clone(), t.sha256.clone()))
        .collect();
    if tests.is_empty() {
        return Err(EngineError::new(
            "no_tests",
            only.unwrap_or("plan.json"),
            "No such test in the plan.",
        )
        .fix("Add tests to the phase with game_plan_write."));
    }
    let verdicts: Vec<TestVerdict> = tests
        .iter()
        .map(|(id, file, hash)| verdict(player, root, id, file, hash.as_deref()))
        .collect();
    for v in &verdicts {
        ledger.set_status(
            &v.id,
            if v.passed { Status::Passed } else { Status::Failed },
            Actor::Verifier,
        )?;
    }
    Ok(verdicts)
}

/// `game_phase_check`: every gate item for one phase; nothing is marked.
pub fn phase_check(
    player: &PlayerOptions,
    root: &Path,
    phase: &str,
) -> Result<PhaseReport, EngineError> {
    let ledger = Ledger::load(root)?;
    let Some(p) = ledger.plan.phases.iter().find(|p| p.id == phase).cloned() else {
        let ids: Vec<&str> = ledger.plan.phases.iter().map(|p| p.id.as_str()).collect();
        return Err(EngineError::new("unknown_phase", phase, "No such phase.")
            .suggest(ids.iter().map(|s| s.to_string()).collect()));
    };
    let mut items = Vec::new();
    // 1. The validator.
    let report = validate_project(root, &bhippi_engine::registry(), &Migrations::new());
    items.push(Item {
        check: "validator clean".into(),
        ok: report.is_clean(),
        problems: report
            .errors
            .iter()
            .map(|e| format!("{} at {}: {}", e.code, e.location, e.message))
            .collect(),
    });
    // 2. Locked tests pass (with their controls), and every requirement maps to a passing test.
    let unlocked: Vec<String> = p
        .tests
        .iter()
        .filter(|t| !t.locked)
        .map(|t| format!("{} is not approved (locked) yet", t.id))
        .collect();
    let tests: Vec<TestVerdict> = p
        .tests
        .iter()
        .map(|t| verdict(player, root, &t.id, &t.file, t.sha256.as_deref()))
        .collect();
    let mut problems = unlocked;
    if p.tests.is_empty() {
        problems.push("the phase has no tests".into());
    }
    problems.extend(tests.iter().filter(|v| !v.passed).map(|v| format!("{}: {}", v.id, v.reason)));
    items.push(Item {
        check: "locked tests pass (with the no-input control)".into(),
        ok: problems.is_empty(),
        problems,
    });
    let mut unmapped = Vec::new();
    for r in &p.requirements {
        let covered =
            p.tests.iter().zip(&tests).any(|(t, v)| v.passed && t.requirements.contains(r));
        if !covered {
            unmapped.push(format!("{r} has no passing test"));
        }
    }
    items.push(Item {
        check: "every requirement of the phase has a passing test".into(),
        ok: unmapped.is_empty(),
        problems: unmapped,
    });
    // 3. Evidence: a screenshot of the phase.
    let evidence = root.join("docs").join("evidence").join(format!("{phase}.png"));
    items.push(Item {
        check: "screenshot recorded as evidence".into(),
        ok: evidence.is_file(),
        problems: if evidence.is_file() {
            vec![]
        } else {
            vec![format!(
                "save one with game_screenshot {{ \"save\": \"docs/evidence/{phase}.png\" }}"
            )]
        },
    });
    // 4. Docs pages.
    let docs = std::fs::read_dir(root.join("docs"))
        .map(|d| d.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "md")).count())
        .unwrap_or(0);
    items.push(Item {
        check: "docs/ pages for the systems touched".into(),
        ok: docs > 0,
        problems: if docs > 0 {
            vec![]
        } else {
            vec!["write at least one docs/*.md page describing what this phase built".into()]
        },
    });
    // 5. The ledger: nothing unmapped, no open questions for this phase.
    let gaps: Vec<String> = ledger
        .problems()
        .into_iter()
        .map(|g| g.text)
        .filter(|t| {
            t.starts_with("NEEDS CLARIFICATION")
                || p.requirements.iter().any(|r| t.starts_with(&format!("{r} ")))
        })
        .collect();
    items.push(Item {
        check: "the plan has no gaps for this phase".into(),
        ok: gaps.is_empty(),
        problems: gaps,
    });
    // 6. Budgets are measured with the performance work (G2.29); reported, not yet enforced.
    items.push(Item {
        check: "budgets (measured from G2.29; not enforced yet)".into(),
        ok: true,
        problems: vec![],
    });
    let passed = items.iter().all(|i| i.ok);
    Ok(PhaseReport { phase: phase.into(), passed, items, tests })
}

/// `game_phase_complete`: the check, and when it passes the phase and its
/// requirements are marked passed by the verifier.
pub fn phase_complete(
    player: &PlayerOptions,
    root: &Path,
    phase: &str,
) -> Result<PhaseReport, EngineError> {
    let report = phase_check(player, root, phase)?;
    let mut ledger = Ledger::load(root)?;
    for v in &report.tests {
        ledger.set_status(
            &v.id,
            if v.passed { Status::Passed } else { Status::Failed },
            Actor::Verifier,
        )?;
    }
    if report.passed {
        let reqs = ledger
            .plan
            .phases
            .iter()
            .find(|p| p.id == phase)
            .map(|p| p.requirements.clone())
            .unwrap_or_default();
        for r in reqs {
            ledger.set_status(&r, Status::Passed, Actor::Verifier)?;
        }
        ledger.set_status(phase, Status::Passed, Actor::Verifier)?;
    }
    Ok(report)
}
