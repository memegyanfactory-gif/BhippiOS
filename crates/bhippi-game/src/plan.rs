//! The plan ledger (engine plan §7.3, G2.17): `plan.json` holds the game's
//! requirements, phases, tasks and tests with a status each; `PLAN.md` is
//! rendered from it so people read the same state.
//!
//! Who may set what is enforced here, not by instructions:
//! - only the engine's verifier ([`Actor::Verifier`]) sets `passed`;
//! - test results come only from running the tests, and an agent cannot
//!   change a locked test or anything that already passed;
//! - every requirement must map to a phase and to at least one test before
//!   that phase can pass ([`Ledger::problems`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use bhippi_engine::files::kinds::{PlanFile, PlanSize, Status};
use bhippi_engine::world::EngineError;

pub const PLAN_JSON: &str = "plan.json";
pub const PLAN_MD: &str = "PLAN.md";

/// Who is changing the ledger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Actor {
    /// The building agent (through tools).
    Agent,
    /// The user (approving the plan, locking tests, amending).
    User,
    /// The engine's own checks (tests, replays, the phase gate).
    Verifier,
}

/// A loaded `plan.json` and where it lives.
pub struct Ledger {
    pub root: PathBuf,
    pub plan: PlanFile,
}

fn err(code: &str, at: &str, message: impl Into<String>) -> EngineError {
    EngineError::new(code, at, message.into())
}

/// What an id names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Requirement,
    Phase(usize),
    Task(usize, usize),
    Test(usize, usize),
}

impl Ledger {
    pub fn load(root: &Path) -> Result<Self, EngineError> {
        let path = root.join(PLAN_JSON);
        let text = std::fs::read_to_string(&path).map_err(|e| {
            err("no_plan", PLAN_JSON, format!("No plan yet ({e})."))
                .fix("Write one with game_plan_write.")
        })?;
        let plan: PlanFile =
            serde_json::from_str(&text).map_err(|e| err("bad_plan", PLAN_JSON, e.to_string()))?;
        Ok(Self { root: root.to_path_buf(), plan })
    }

    /// A new plan from the agent: checked, statuses reset to todo (nothing
    /// starts passed), then saved with `PLAN.md`.
    pub fn write(root: &Path, mut plan: PlanFile) -> Result<Self, EngineError> {
        let keep_approval =
            Self::load(root).ok().map(|l| l.plan.approved).unwrap_or(false) && plan.approved;
        for r in &mut plan.requirements {
            r.status = clean(r.status);
        }
        for p in &mut plan.phases {
            p.status = clean(p.status);
            for t in &mut p.tasks {
                t.status = clean(t.status);
            }
            for t in &mut p.tests {
                t.status = clean(t.status);
                t.locked = false;
                t.sha256 = None;
            }
        }
        // Approval is the user's: an agent's plan is never approved by itself.
        plan.approved = keep_approval;
        let ledger = Self { root: root.to_path_buf(), plan };
        let structural: Vec<String> =
            ledger.problems().into_iter().filter(|p| p.structural).map(|p| p.text).collect();
        if !structural.is_empty() {
            return Err(err("bad_plan", PLAN_JSON, structural.join("; "))
                .fix("Fix the ids and references, then write the plan again."));
        }
        ledger.save()?;
        Ok(ledger)
    }

    pub fn save(&self) -> Result<(), EngineError> {
        let json = serde_json::to_string_pretty(&self.plan)
            .map_err(|e| err("bad_plan", PLAN_JSON, e.to_string()))?;
        std::fs::write(self.root.join(PLAN_JSON), json + "\n")
            .map_err(|e| err("write_failed", PLAN_JSON, e.to_string()))?;
        std::fs::write(self.root.join(PLAN_MD), render(&self.plan))
            .map_err(|e| err("write_failed", PLAN_MD, e.to_string()))
    }

    /// Finds an id: `G-R3`, a phase id, a task id or a test id.
    pub fn find(&self, id: &str) -> Option<Item> {
        if self.plan.requirements.iter().any(|r| r.id == id) {
            return Some(Item::Requirement);
        }
        for (pi, p) in self.plan.phases.iter().enumerate() {
            if p.id == id {
                return Some(Item::Phase(pi));
            }
            if let Some(ti) = p.tasks.iter().position(|t| t.id == id) {
                return Some(Item::Task(pi, ti));
            }
            if let Some(ti) = p.tests.iter().position(|t| t.id == id) {
                return Some(Item::Test(pi, ti));
            }
        }
        None
    }

    fn ids(&self) -> Vec<String> {
        let mut out: Vec<String> = self.plan.requirements.iter().map(|r| r.id.clone()).collect();
        for p in &self.plan.phases {
            out.push(p.id.clone());
            out.extend(p.tasks.iter().map(|t| t.id.clone()));
            out.extend(p.tests.iter().map(|t| t.id.clone()));
        }
        out
    }

    fn status_mut(&mut self, item: Item, id: &str) -> &mut Status {
        match item {
            Item::Requirement => {
                &mut self.plan.requirements.iter_mut().find(|r| r.id == id).expect("found").status
            }
            Item::Phase(p) => &mut self.plan.phases[p].status,
            Item::Task(p, t) => &mut self.plan.phases[p].tasks[t].status,
            Item::Test(p, t) => &mut self.plan.phases[p].tests[t].status,
        }
    }

    /// Sets one item's status, enforcing who may do what, then saves.
    pub fn set_status(&mut self, id: &str, status: Status, by: Actor) -> Result<(), EngineError> {
        let Some(item) = self.find(id) else {
            let ids = self.ids();
            let near = bhippi_engine::world::did_you_mean(id, ids.iter().map(String::as_str));
            return Err(err(
                "unknown_id",
                PLAN_JSON,
                format!("No requirement, phase, task or test \"{id}\"."),
            )
            .suggest(near));
        };
        if by != Actor::Verifier {
            if status == Status::Passed {
                return Err(err("verifier_only", id, "Only the engine's checks mark items passed.")
                    .fix("Mark it done; game_test or game_phase_check sets passed when it really passes."));
            }
            if let Item::Test(p, t) = item {
                let test = &self.plan.phases[p].tests[t];
                if by == Actor::Agent && test.locked {
                    return Err(err(
                        "test_locked",
                        id,
                        "This test is locked: the user approved it.",
                    )
                    .fix(
                        "Change it only through game_plan_amend with a reason and the user's OK.",
                    ));
                }
                if by == Actor::Agent {
                    return Err(err(
                        "verifier_only",
                        id,
                        "Test results come from running the tests.",
                    )
                    .fix("Run game_test."));
                }
            }
            if *self.status_mut(item, id) == Status::Passed && by == Actor::Agent {
                return Err(err(
                    "already_passed",
                    id,
                    "This item passed the engine's checks; it changes only when a check fails it.",
                ));
            }
        }
        *self.status_mut(item, id) = status;
        self.save()
    }

    /// The user approves the plan (M and L wait for it).
    pub fn approve(&mut self, by: Actor) -> Result<(), EngineError> {
        if by != Actor::User {
            return Err(err("user_only", PLAN_JSON, "Only the user approves the plan.")
                .fix("Show the plan and wait for the user."));
        }
        self.plan.approved = true;
        self.save()
    }

    /// The user locks a phase's tests: from now on they are read-only to the agent.
    pub fn lock_tests(&mut self, phase: &str, by: Actor) -> Result<usize, EngineError> {
        if by != Actor::User {
            return Err(err("user_only", phase, "Only the user locks tests.")
                .fix("Ask the user to approve the tests."));
        }
        let Some(Item::Phase(p)) = self.find(phase) else {
            return Err(err("unknown_id", PLAN_JSON, format!("No phase \"{phase}\".")));
        };
        let n = self.plan.phases[p].tests.len();
        for t in &mut self.plan.phases[p].tests {
            let path = self.root.join(&t.file);
            let bytes = std::fs::read(&path).map_err(|e| {
                err("read_failed", &t.file, format!("The test file is missing ({e})."))
            })?;
            t.sha256 = Some(sha256_hex(&bytes));
            t.locked = true;
            // Read-only on disk too, so an agent's own file tools refuse it.
            if let Ok(meta) = std::fs::metadata(&path) {
                let mut perms = meta.permissions();
                perms.set_readonly(true);
                let _ = std::fs::set_permissions(&path, perms);
            }
        }
        self.save()?;
        Ok(n)
    }

    /// Whether `file` is a locked test (the agent's file tools refuse to write it).
    pub fn is_locked_file(&self, file: &str) -> bool {
        let norm = |s: &str| s.replace('\\', "/").trim_start_matches("./").to_string();
        self.plan
            .phases
            .iter()
            .flat_map(|p| &p.tests)
            .any(|t| t.locked && norm(&t.file) == norm(file))
    }

    /// Everything wrong with the plan: structural problems (bad or repeated
    /// ids, references to nothing) and gaps (requirements no phase or test covers).
    pub fn problems(&self) -> Vec<Problem> {
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        for id in self.ids() {
            if id.trim().is_empty() {
                out.push(Problem::structural("an item has an empty id"));
            } else if !seen.insert(id.clone()) {
                out.push(Problem::structural(format!("the id \"{id}\" is used twice")));
            }
        }
        let reqs: BTreeSet<&str> = self.plan.requirements.iter().map(|r| r.id.as_str()).collect();
        for r in &self.plan.requirements {
            let ok =
                r.id.strip_prefix("G-R")
                    .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
            if !ok {
                out.push(Problem::structural(format!(
                    "requirement id \"{}\" should look like G-R1",
                    r.id
                )));
            }
        }
        let mut in_phase: BTreeMap<&str, usize> = BTreeMap::new();
        let mut tested: BTreeSet<&str> = BTreeSet::new();
        for p in &self.plan.phases {
            for r in &p.requirements {
                if reqs.contains(r.as_str()) {
                    *in_phase.entry(r.as_str()).or_default() += 1;
                } else {
                    out.push(Problem::structural(format!(
                        "phase {} names {r}, which is not a requirement",
                        p.id
                    )));
                }
            }
            for t in &p.tests {
                for r in &t.requirements {
                    if reqs.contains(r.as_str()) {
                        tested.insert(r.as_str());
                    } else {
                        out.push(Problem::structural(format!(
                            "test {} checks {r}, which is not a requirement",
                            t.id
                        )));
                    }
                }
                if !t.file.replace('\\', "/").starts_with("tests/") {
                    out.push(Problem::structural(format!(
                        "test {} must live in tests/ (it is {})",
                        t.id, t.file
                    )));
                }
            }
        }
        for r in &self.plan.requirements {
            if !in_phase.contains_key(r.id.as_str()) {
                out.push(Problem::gap(format!("{} is in no phase", r.id)));
            }
            if !tested.contains(r.id.as_str()) {
                out.push(Problem::gap(format!("{} has no test", r.id)));
            }
        }
        for q in &self.plan.open_questions {
            out.push(Problem::gap(format!("NEEDS CLARIFICATION: {q}")));
        }
        out
    }
}

/// SHA-256 as lowercase hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest as _;
    sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// One thing wrong with a plan.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub text: String,
    /// Bad ids or references (the plan is refused); otherwise a gap the
    /// phase gate reports.
    pub structural: bool,
}

impl Problem {
    fn structural(text: impl Into<String>) -> Self {
        Self { text: text.into(), structural: true }
    }
    fn gap(text: impl Into<String>) -> Self {
        Self { text: text.into(), structural: false }
    }
}

/// An agent's plan never arrives passed.
fn clean(s: Status) -> Status {
    if s == Status::Passed { Status::Todo } else { s }
}

fn mark(s: Status) -> &'static str {
    match s {
        Status::Passed => "[x]",
        Status::Done => "[~]",
        _ => "[ ]",
    }
}

fn note(s: Status) -> &'static str {
    match s {
        Status::Done => " — done, waiting for the check",
        Status::Doing => " — in progress",
        Status::Failed => " — **failed**",
        Status::Blocked => " — **BLOCKED**",
        Status::NeedsClarification => " — NEEDS CLARIFICATION",
        _ => "",
    }
}

/// `PLAN.md` from the ledger: `[x]` only for what the engine's checks passed.
pub fn render(plan: &PlanFile) -> String {
    let mut s = String::new();
    let size = match plan.size {
        PlanSize::S => "S (one phase)",
        PlanSize::M => "M",
        PlanSize::L => "L",
    };
    s.push_str("# Game plan\n\n");
    s.push_str(
        "<!-- Written by Bhippi from plan.json; edit through the plan tools, not by hand. -->\n\n",
    );
    s.push_str(&format!(
        "**Size:** {size} · **Approved:** {}\n\n",
        if plan.approved { "yes" } else { "not yet" }
    ));
    s.push_str("## Summary\n\n");
    s.push_str(plan.summary.trim());
    s.push_str("\n\n## Requirements\n\n");
    for r in &plan.requirements {
        s.push_str(&format!("- {} **{}** {}{}\n", mark(r.status), r.id, r.text, note(r.status)));
    }
    if !plan.content.is_empty() {
        s.push_str("\n## Content\n\n| Item | Kind | Source |\n|---|---|---|\n");
        for c in &plan.content {
            let src = serde_json::to_value(c.source)
                .ok()
                .and_then(|v| v.as_str().map(String::from))
                .unwrap_or_default();
            s.push_str(&format!("| {} | {} | {} |\n", c.name, c.kind, src));
        }
    }
    if let Some(a) = &plan.art {
        s.push_str(&format!("\n## Art and lighting\n\n- Style: {}\n", a.style));
        if !a.palette.is_empty() {
            s.push_str(&format!("- Palette: {}\n", a.palette.join(", ")));
        }
        if !a.lighting.is_empty() {
            s.push_str(&format!("- Lighting: {}\n", a.lighting));
        }
    }
    if !plan.structure.is_empty() {
        s.push_str("\n## Structure\n\n```text\n");
        for p in &plan.structure {
            s.push_str(p);
            s.push('\n');
        }
        s.push_str("```\n");
    }
    if let Some(b) = &plan.budgets {
        s.push_str(&format!(
            "\n## Budgets\n\n- {} fps · {} triangles · {} MB of textures\n",
            b.fps, b.triangles, b.texture_mb
        ));
    }
    s.push_str("\n## Phases\n");
    for p in &plan.phases {
        s.push_str(&format!(
            "\n### {} {} — {}{}\n\n",
            mark(p.status),
            p.id,
            p.name,
            note(p.status)
        ));
        if !p.requirements.is_empty() {
            s.push_str(&format!("Serves: {}\n\n", p.requirements.join(", ")));
        }
        for t in &p.tasks {
            s.push_str(&format!("- {} {} {}{}\n", mark(t.status), t.id, t.text, note(t.status)));
        }
        if !p.tests.is_empty() {
            s.push_str("\nTests:\n\n");
            for t in &p.tests {
                let lock = if t.locked { " 🔒" } else { "" };
                s.push_str(&format!(
                    "- {} {} `{}` checks {}{}{}\n",
                    mark(t.status),
                    t.id,
                    t.file,
                    t.requirements.join(", "),
                    lock,
                    note(t.status)
                ));
            }
        }
    }
    if !plan.open_questions.is_empty() {
        s.push_str("\n## Open questions\n\n");
        for q in &plan.open_questions {
            s.push_str(&format!("- NEEDS CLARIFICATION: {q}\n"));
        }
    }
    s
}

/// Ticks for the Plan panel: (done or passed, total) over requirements.
pub fn progress(plan: &PlanFile) -> (usize, usize) {
    (
        plan.requirements.iter().filter(|r| r.status == Status::Passed).count(),
        plan.requirements.len(),
    )
}

#[cfg(test)]
mod tests;
