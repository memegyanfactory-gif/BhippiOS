use super::*;
use bhippi_engine::files::kinds::{Phase, Requirement, Task, TestEntry};

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("bhippi-plan-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn plan() -> PlanFile {
    PlanFile {
        schema: None,
        version: 1,
        summary: "Collect coins. Windows. Arrow keys.".into(),
        size: PlanSize::S,
        approved: true,
        requirements: vec![
            Requirement {
                id: "G-R1".into(),
                text: "When the player touches a coin, the score increases by 1.".into(),
                status: Status::Passed,
            },
            Requirement {
                id: "G-R2".into(),
                text: "Arrow keys move the player.".into(),
                status: Status::Todo,
            },
        ],
        content: vec![],
        art: None,
        structure: vec!["scenes/main.scene.json".into()],
        budgets: None,
        phases: vec![Phase {
            id: "P1".into(),
            name: "Skeleton".into(),
            status: Status::Todo,
            requirements: vec!["G-R1".into(), "G-R2".into()],
            tasks: vec![Task {
                id: "T1".into(),
                text: "Grey-box level".into(),
                status: Status::Todo,
            }],
            tests: vec![TestEntry {
                id: "X1".into(),
                file: "tests/coins.test.ts".into(),
                requirements: vec!["G-R1".into()],
                status: Status::Passed,
                locked: true,
                sha256: None,
            }],
        }],
        open_questions: vec![],
        blockers: vec![],
        amendments: vec![],
    }
}

#[test]
fn an_agents_plan_starts_unpassed_unapproved_and_unlocked() {
    let d = dir("write");
    let l = Ledger::write(&d, plan()).unwrap();
    assert_eq!(l.plan.requirements[0].status, Status::Todo, "nothing starts passed");
    assert!(!l.plan.approved, "approval is the user's");
    assert!(!l.plan.phases[0].tests[0].locked);
    let md = std::fs::read_to_string(d.join(PLAN_MD)).unwrap();
    assert!(md.contains("- [ ] **G-R1** When the player touches a coin"));
    assert!(Ledger::load(&d).is_ok());
}

#[test]
fn only_the_verifier_marks_passed() {
    let d = dir("passed");
    let mut l = Ledger::write(&d, plan()).unwrap();
    let e = l.set_status("G-R1", Status::Passed, Actor::Agent).unwrap_err();
    assert_eq!(e.code, "verifier_only");
    l.set_status("G-R1", Status::Done, Actor::Agent).unwrap();
    l.set_status("G-R1", Status::Passed, Actor::Verifier).unwrap();
    assert_eq!(
        l.set_status("G-R1", Status::Todo, Actor::Agent).unwrap_err().code,
        "already_passed"
    );
    assert!(std::fs::read_to_string(d.join(PLAN_MD)).unwrap().contains("- [x] **G-R1**"));
    let e = l.set_status("G-R9", Status::Done, Actor::Agent).unwrap_err();
    assert_eq!(e.code, "unknown_id");
    assert!(e.did_you_mean.iter().any(|n| n == "G-R1" || n == "G-R2"));
}

#[test]
fn locked_tests_are_read_only_to_the_agent() {
    let d = dir("locked");
    let mut l = Ledger::write(&d, plan()).unwrap();
    std::fs::create_dir_all(d.join("tests")).unwrap();
    std::fs::write(d.join("tests/coins.test.ts"), "export function check() { return true; }\n")
        .unwrap();
    assert_eq!(l.lock_tests("P1", Actor::Agent).unwrap_err().code, "user_only");
    assert_eq!(l.lock_tests("P1", Actor::User).unwrap(), 1);
    assert!(l.is_locked_file("tests/coins.test.ts"));
    assert!(l.is_locked_file("tests\\coins.test.ts"));
    assert_eq!(l.set_status("X1", Status::Done, Actor::Agent).unwrap_err().code, "test_locked");
    assert_eq!(l.approve(Actor::Agent).unwrap_err().code, "user_only");
    l.approve(Actor::User).unwrap();
}

#[test]
fn gaps_and_bad_references_are_found() {
    let d = dir("gaps");
    let l = Ledger::write(&d, plan()).unwrap();
    let gaps: Vec<String> = l.problems().into_iter().map(|p| p.text).collect();
    assert!(gaps.contains(&"G-R2 has no test".to_string()), "{gaps:?}");
    let mut bad = plan();
    bad.phases[0].requirements.push("G-R7".into());
    bad.requirements[1].id = "R2".into();
    let e = Ledger::write(&d, bad).err().expect("refused");
    assert!(
        e.message.contains("G-R7") && e.message.contains("should look like G-R1"),
        "{}",
        e.message
    );
}

#[test]
fn blockers_show_and_clear() {
    let d = dir("blocker");
    let mut l = Ledger::write(&d, plan()).unwrap();
    l.block("T1", "the jump sound is not in the library").unwrap();
    assert_eq!(l.plan.phases[0].tasks[0].status, Status::Blocked);
    assert!(
        std::fs::read_to_string(d.join(PLAN_MD))
            .unwrap()
            .contains("the jump sound is not in the library")
    );
    l.set_status("T1", Status::Doing, Actor::Agent).unwrap();
    assert!(l.plan.blockers[0].resolved, "moving on clears the blocker");
    assert_eq!(l.block("T9", "x").unwrap_err().code, "unknown_id");
}

#[test]
fn amendments_wait_for_the_user_when_approved_work_changes() {
    let d = dir("amend");
    std::fs::create_dir_all(d.join("tests")).unwrap();
    std::fs::write(d.join("tests/coins.test.ts"), "export function check() { return true; }\n")
        .unwrap();
    let mut l = Ledger::write(&d, plan()).unwrap();
    // Not approved, nothing locked: applied at once, statuses kept.
    l.set_status("T1", Status::Done, Actor::Agent).unwrap();
    let mut next = l.plan.clone();
    next.requirements.push(Requirement {
        id: "G-R3".into(),
        text: "A timer counts down.".into(),
        status: Status::Todo,
    });
    next.phases[0].requirements.push("G-R3".into());
    let state = l.amend("the user wants a timer", next).unwrap();
    assert_eq!(state, bhippi_engine::files::kinds::AmendmentState::Applied);
    assert_eq!(l.plan.phases[0].tasks[0].status, Status::Done, "unchanged items keep their status");
    assert_eq!(l.plan.requirements.len(), 3);
    // Approved and locked: the change waits.
    l.approve(Actor::User).unwrap();
    l.lock_tests("P1", Actor::User).unwrap();
    let mut next = l.plan.clone();
    next.phases[0].tests[0].requirements.push("G-R2".into());
    let state = l.amend("the coin test should also check movement", next).unwrap();
    assert_eq!(state, bhippi_engine::files::kinds::AmendmentState::Waiting);
    assert_eq!(l.plan.phases[0].tests[0].requirements, vec!["G-R1".to_string()], "not applied yet");
    assert_eq!(l.decide(true, Actor::Agent).unwrap_err().code, "user_only");
    l.decide(true, Actor::User).unwrap();
    assert_eq!(l.plan.phases[0].tests[0].requirements.len(), 2);
    assert!(!l.plan.phases[0].tests[0].locked, "a changed test needs approving again");
}
