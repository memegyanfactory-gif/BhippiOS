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

/// What the QA level adds to the gate (engine plan §7.6).
#[derive(Clone, Debug, Default)]
pub struct Qa {
    /// 0 gate only, 1 standard, 2 thorough, 3 strict.
    pub level: u32,
    /// Level 1+: the agent's word on each requirement of the phase (id → how it is met).
    pub review: Option<serde_json::Map<String, serde_json::Value>>,
}

/// `game_phase_check`: every gate item for one phase; nothing is marked.
pub fn phase_check(
    player: &PlayerOptions,
    root: &Path,
    phase: &str,
    qa: &Qa,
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
        ok: report.broken().is_empty(),
        problems: report
            .broken()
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
    // QA level 1+: the agent checks the phase against every requirement, one by one.
    if qa.level >= 1 {
        let missing: Vec<String> = p
            .requirements
            .iter()
            .filter(|r| {
                qa.review
                    .as_ref()
                    .and_then(|m| m.get(*r))
                    .and_then(|v| v.as_str())
                    .is_none_or(|s| s.trim().is_empty())
            })
            .map(|r| {
                let text = ledger
                    .plan
                    .requirements
                    .iter()
                    .find(|x| &x.id == r)
                    .map_or("", |x| x.text.as_str());
                format!("{r} not reviewed: \"{text}\" — say how the game meets it (review.{r})")
            })
            .collect();
        items.push(Item {
            check: "every requirement reviewed by the agent (QA level 1)".into(),
            ok: missing.is_empty(),
            problems: missing,
        });
    }
    // QA level 2: a fresh-context reviewer signed off with no gaps.
    if qa.level >= 2 {
        let file = root.join("docs").join("evidence").join(format!("{phase}.review.json"));
        let review: Option<serde_json::Value> =
            std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str(&t).ok());
        let problems = match review {
            None => vec![format!(
                "no reviewer sign-off yet: a fresh-context reviewer writes docs/evidence/{phase}.review.json (start one with game_review)"
            )],
            Some(r) => {
                let mut p = Vec::new();
                if r.get("signed").and_then(|v| v.as_bool()) != Some(true) {
                    p.push("the reviewer has not signed off".to_string());
                }
                for g in r.get("gaps").and_then(|v| v.as_array()).into_iter().flatten() {
                    p.push(format!(
                        "reviewer gap: {}",
                        g.as_str().map(String::from).unwrap_or_else(|| g.to_string())
                    ));
                }
                p
            }
        };
        items.push(Item {
            check: "fresh-context reviewer signed off (QA level 2)".into(),
            ok: problems.is_empty(),
            problems,
        });
    }
    // QA level 3: the user said the last visual round is good (G3.24).
    if qa.level >= 3 {
        let problems = crate::rounds::problems(root, phase);
        items.push(Item {
            check: "the user is content with the last visual round (QA level 3)".into(),
            ok: problems.is_empty(),
            problems,
        });
    }
    // Assets: shape, size, pivot, UVs, textures and budget, each by name (G3.15).
    let problems = crate::asset_gate::project_assets(root, &ledger.plan);
    items.push(Item {
        check: "3D assets pass the asset gate".into(),
        ok: problems.is_empty(),
        problems,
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

/// What keeps a strict (QA level 3) game from being exported: a phase that
/// has not passed, a missing reviewer, or a visual round without a yes.
pub fn export_problems(root: &Path) -> Result<Vec<String>, EngineError> {
    let ledger = Ledger::load(root)?;
    let mut out = Vec::new();
    for p in &ledger.plan.phases {
        if p.status != Status::Passed {
            out.push(format!("{}: the phase has not passed (game_phase_complete)", p.id));
        }
        let review = root.join("docs/evidence").join(format!("{}.review.json", p.id));
        let signed = std::fs::read_to_string(review)
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .is_some_and(|r| r["signed"] == true);
        if !signed {
            out.push(format!("{}: the reviewer has not signed off (game_review)", p.id));
        }
        out.extend(crate::rounds::problems(root, &p.id).iter().map(|r| format!("{}: {r}", p.id)));
    }
    Ok(out)
}

/// `game_phase_complete`: the check, and when it passes the phase and its
/// requirements are marked passed by the verifier.
pub fn phase_complete(
    player: &PlayerOptions,
    root: &Path,
    phase: &str,
    qa: &Qa,
) -> Result<PhaseReport, EngineError> {
    let report = phase_check(player, root, phase, qa)?;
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
