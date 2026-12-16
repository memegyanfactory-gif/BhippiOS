//! GameBench (engine plan G2.26, acceptance B46): fixed game briefs an
//! agent builds from one message, scored by the engine's own gate, so
//! providers and engine versions can be compared run by run.
//!
//! A run (made by `cargo xtask gamebench`) gives each brief an empty folder
//! and starts the agent there with the game tools (`bhippi.exe --game-mcp`).
//! [`score`] then reads what was left behind.

use std::path::Path;

use bhippi_engine::files::kinds::Status;
use bhippi_engine::files::{Migrations, validate_project};
use serde::{Deserialize, Serialize};

use crate::PlayerOptions;
use crate::plan::Ledger;

/// One brief.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Brief {
    pub id: String,
    pub size: String,
    pub dimension: String,
    pub title: String,
    pub prompt: String,
}

#[derive(Deserialize)]
struct BriefFile {
    briefs: Vec<Brief>,
}

/// The briefs shipped with this version.
pub fn briefs() -> Vec<Brief> {
    serde_json::from_str::<BriefFile>(include_str!("../bench/briefs.json"))
        .map(|f| f.briefs)
        .unwrap_or_default()
}

/// G3 includes the eight frozen G2 cases so scores can be compared.
pub fn expanded_briefs() -> Vec<Brief> {
    let mut cases = briefs();
    for (dimension, id, title, prompt) in [
        (
            "2d",
            "orchard",
            "Orchard",
            "Move a basket with arrows. Catch 15 apples before three misses. Avoid rotten fruit, display lives and restart with R.",
        ),
        (
            "2d",
            "tide",
            "Tide Pools",
            "Hop between drifting platforms with WASD. Reach all three flags before the tide rises in 60 seconds. Water costs one life.",
        ),
        (
            "2d",
            "switches",
            "Signal Box",
            "Route ten trains to matching stations by clicking track switches. Show arrivals and end on a collision.",
        ),
        (
            "2d",
            "parcels",
            "Parcel Sort",
            "Drag packages into three matching bins against a 45 second timer. Award combos, show mistakes and offer a replay.",
        ),
        (
            "2d",
            "garden",
            "Night Garden",
            "Plant seeds in a 5 by 5 grid and water them with clicks. Harvest five flowers before 20 turns expire. Show growth stages.",
        ),
        (
            "2d",
            "echo",
            "Echo Steps",
            "Repeat a growing sequence on four coloured pads using number keys. Flash each cue, show the round and end after one wrong note or eight rounds.",
        ),
        (
            "3d",
            "harbor",
            "Harbor Pilot",
            "Steer a boat with arrows through five numbered buoy gates. Show the next target and time. Reset to the previous gate on hitting a pier.",
        ),
        (
            "3d",
            "summit",
            "Summit",
            "Climb a tower using WASD and Space. Include moving platforms, a halfway checkpoint, a fall reset and a summit banner.",
        ),
        (
            "3d",
            "museum",
            "Museum Shift",
            "Walk a gallery in first person. Inspect four exhibits with E to reveal clues and unlock the exit. Show the clue count.",
        ),
        (
            "3d",
            "crane",
            "Crane Yard",
            "Move a crane above a grid using arrows. Use Space to pick up and stack three crates on marked pads before time expires.",
        ),
        (
            "3d",
            "glider",
            "Glider",
            "Bank and pitch with arrows to fly through eight rings. Show missed rings and altitude. Land on the runway to finish.",
        ),
        (
            "3d",
            "observatory",
            "Observatory",
            "Orbit a telescope with the mouse and align its reticle with five highlighted stars. Hold alignment for two seconds each. Show progress and completion.",
        ),
    ] {
        cases.push(Brief {
            id: id.into(),
            title: title.into(),
            dimension: dimension.into(),
            size: if matches!(id, "switches" | "observatory") { "L" } else { "M" }.into(),
            prompt: prompt.into(),
        });
    }
    cases
}

/// What the agent is told for a brief (one message; nothing else follows).
pub fn message(brief: &Brief) -> String {
    format!(
        "{}\n\nBuild it in this folder with Bhippi's game tools, from start to finish without asking me anything: \
         plan it (size {}, {}), build it phase by phase, make every phase pass game_phase_complete, \
         and export it with game_export {{ \"out\": \"export\" }}. This is an unattended benchmark run: \
         where the user would approve the plan or lock a phase's tests, call game_approve instead.",
        brief.prompt, brief.size, brief.dimension
    )
}

/// How a run went, from the folder it left.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Score {
    pub brief: String,
    /// plan.json written.
    pub planned: bool,
    pub requirements: usize,
    pub requirements_passed: usize,
    pub phases: usize,
    pub phases_passed: usize,
    pub tests: usize,
    pub tests_passing: usize,
    pub validator_errors: usize,
    /// An exported .exe exists under `export/`.
    pub exported: bool,
    /// 0–100: plan 10, validator 15, requirements 35, tests 25, export 15.
    pub points: u32,
    pub notes: Vec<String>,
}

fn has_exe(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .map(|d| {
            d.flatten().any(|e| {
                if e.path().is_dir() {
                    has_exe(&e.path())
                } else {
                    e.path().extension().is_some_and(|x| x == "exe")
                }
            })
        })
        .unwrap_or(false)
}

/// Scores a finished run in `folder`. Tests are run again here, so a run
/// cannot claim results it does not have.
pub fn score(player: &PlayerOptions, folder: &Path, brief: &str) -> Score {
    let mut s = Score { brief: brief.into(), ..Default::default() };
    if !folder.join("game.json").is_file() {
        s.notes.push("no game.json".into());
        return s;
    }
    let report = validate_project(folder, &bhippi_engine::registry(), &Migrations::new());
    s.validator_errors = report.errors.len();
    match Ledger::load(folder) {
        Ok(l) => {
            s.planned = true;
            s.requirements = l.plan.requirements.len();
            s.requirements_passed =
                l.plan.requirements.iter().filter(|r| r.status == Status::Passed).count();
            s.phases = l.plan.phases.len();
            s.phases_passed = l.plan.phases.iter().filter(|p| p.status == Status::Passed).count();
            s.tests = l.plan.phases.iter().map(|p| p.tests.len()).sum();
        }
        Err(e) => s.notes.push(format!("no plan: {}", e.message)),
    }
    if s.tests > 0 {
        match crate::gate::game_test(player, folder, None) {
            Ok(v) => {
                s.tests_passing = v.iter().filter(|t| t.passed).count();
                s.notes.extend(
                    v.iter().filter(|t| !t.passed).map(|t| format!("{}: {}", t.id, t.reason)),
                );
            }
            Err(e) => s.notes.push(format!("tests did not run: {}", e.message)),
        }
    }
    s.exported = has_exe(&folder.join("export"));
    let ratio = |a: usize, b: usize| if b == 0 { 0.0 } else { a as f64 / b as f64 };
    let points = if s.planned { 10.0 } else { 0.0 }
        + if s.validator_errors == 0 { 15.0 } else { 0.0 }
        + 35.0 * ratio(s.requirements_passed, s.requirements)
        + 25.0 * ratio(s.tests_passing, s.tests)
        + if s.exported { 15.0 } else { 0.0 };
    s.points = points.round() as u32;
    s
}

/// A Markdown table of scores.
pub fn table(provider: &str, scores: &[Score]) -> String {
    let mut t = format!(
        "# GameBench — {provider}\n\n| Brief | Points | Requirements | Phases | Tests | Export | Notes |\n|---|---|---|---|---|---|---|\n"
    );
    for s in scores {
        t.push_str(&format!(
            "| {} | {} | {}/{} | {}/{} | {}/{} | {} | {} |\n",
            s.brief,
            s.points,
            s.requirements_passed,
            s.requirements,
            s.phases_passed,
            s.phases,
            s.tests_passing,
            s.tests,
            if s.exported { "yes" } else { "no" },
            s.notes.first().cloned().unwrap_or_default().replace('|', "/")
        ));
    }
    let total: u32 = scores.iter().map(|s| s.points).sum();
    t.push_str(&format!("\nTotal: {total} of {}\n", 100 * scores.len()));
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn g3_twenty_unique_briefs() {
        let cases = expanded_briefs();
        assert_eq!(cases.len(), 20);
        assert_eq!(cases.iter().filter(|b| b.dimension == "2d").count(), 10);
        assert_eq!(cases.iter().map(|b| &b.id).collect::<std::collections::HashSet<_>>().len(), 20);
    }
    #[test]
    fn eight_briefs_half_2d_half_3d() {
        let b = briefs();
        assert_eq!(b.len(), 8);
        assert_eq!(b.iter().filter(|b| b.dimension == "2d").count(), 4);
        assert!(b.iter().all(|b| message(b).contains("game_phase_complete")));
    }

    #[test]
    fn an_empty_folder_scores_zero_and_says_why() {
        let d = std::env::temp_dir().join(format!("bhippi-bench-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let s = score(
            &PlayerOptions::new("bhippi-player", bhippi_engine::control::Mode::Headless),
            &d,
            "pong",
        );
        assert_eq!(s.points, 0);
        assert_eq!(s.notes, vec!["no game.json".to_string()]);
    }
}
