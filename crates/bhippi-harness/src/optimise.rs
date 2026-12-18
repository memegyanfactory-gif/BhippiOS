//! The runner side of the harness search (harness plan H6.1–H6.3), kept
//! outside the proposer: the proposer only writes a candidate folder with
//! `candidate.json` and `pending_eval.json`; this code checks it, runs it on
//! the dev set, scores it against the incumbent re-scored under the current
//! formula, promotes it only above the margin, and keeps the Pareto
//! frontier of score against cost in `<runs>/frontier.json`.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::score::{FrontierPoint, ScoreConfig, Summary, TrialRecord, pareto, summarize};
use crate::task::Task;

/// What the proposer says about its candidate (`pending_eval.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingEval {
    /// The candidate it was copied from.
    pub parent: String,
    pub hypothesis: String,
    /// The one additive change, in a sentence.
    pub change: String,
    /// Dev task ids it should fix.
    #[serde(default)]
    pub fixes: Vec<String>,
    /// Dev task ids it may break.
    #[serde(default)]
    pub may_break: Vec<String>,
}

impl PendingEval {
    pub fn validate(&self, dev: &[Task]) -> Result<(), String> {
        if self.hypothesis.trim().is_empty() || self.change.trim().is_empty() {
            return Err("pending_eval.json needs a hypothesis and a change".into());
        }
        for id in self.fixes.iter().chain(&self.may_break) {
            if !dev.iter().any(|t| &t.id == id) {
                return Err(format!("pending_eval.json names {id}, which is not a dev task"));
            }
        }
        Ok(())
    }
}

/// Refuses a candidate folder that mentions the held-out set: any held-out
/// task id, a held-out prompt's opening, or the held-out file itself.
pub fn check_heldout_untouched(candidate_dir: &Path, heldout: &[Task]) -> Result<(), String> {
    let mut needles: Vec<String> = vec!["heldout.json".into(), "harness-heldout".into()];
    for t in heldout {
        needles.push(t.id.to_lowercase());
        let opening: String = t.prompt.chars().take(48).collect();
        if opening.len() >= 24 {
            needles.push(opening.to_lowercase());
        }
    }
    for name in ["candidate.json", "pending_eval.json"] {
        let Ok(text) = std::fs::read_to_string(candidate_dir.join(name)) else { continue };
        let lower = text.to_lowercase();
        if let Some(hit) = needles.iter().find(|n| lower.contains(n.as_str())) {
            return Err(format!("{name} mentions the held-out set ({hit:?}); refused"));
        }
    }
    Ok(())
}

/// One evaluated candidate on the frontier file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub name: String,
    pub parent: Option<String>,
    /// Per agent, under the formula below.
    pub summaries: Vec<Summary>,
    pub score: f64,
    pub cost_usd: f64,
    pub noise: Option<f64>,
    pub formula: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Frontier {
    pub incumbent: Option<String>,
    pub entries: Vec<Entry>,
    /// Names on the Pareto frontier (score high, cost low).
    pub pareto: Vec<String>,
}

impl Frontier {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| e.to_string())
    }
}

/// A candidate's entry from its trial records: the mean of its agents'
/// scores, total cost per trial summed over agents.
pub fn entry(
    name: &str,
    parent: Option<String>,
    records: &[TrialRecord],
    cfg: &ScoreConfig,
) -> Entry {
    let summaries = summarize(records, cfg);
    let n = summaries.len().max(1) as f64;
    let score = summaries.iter().map(|s| s.score).sum::<f64>() / n;
    let cost_usd = summaries.iter().map(|s| s.mean_cost_usd).sum::<f64>();
    let noise = {
        let ns: Vec<f64> = summaries.iter().filter_map(|s| s.noise).collect();
        (!ns.is_empty()).then(|| ns.iter().sum::<f64>() / ns.len() as f64)
    };
    Entry {
        name: name.to_owned(),
        parent,
        summaries,
        score,
        cost_usd,
        noise,
        formula: crate::score::FORMULA.to_owned(),
    }
}

/// The runner's verdict on a candidate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Decision {
    pub candidate: String,
    pub score: f64,
    pub incumbent: Option<String>,
    /// The incumbent's score re-computed under the current formula from its
    /// stored trials (only tasks both ran).
    pub incumbent_score: Option<f64>,
    pub margin: f64,
    pub promoted: bool,
    pub on_pareto: bool,
    pub reason: String,
}

/// Compares `candidate` (its records) with the incumbent (its records),
/// both restricted to the tasks and agents both ran, under `cfg`. Updates
/// and returns the frontier.
pub fn decide(
    frontier: &mut Frontier,
    candidate: &str,
    parent: Option<String>,
    records: &[TrialRecord],
    incumbent_records: &[TrialRecord],
    cfg: &ScoreConfig,
) -> Decision {
    let shared = |r: &&TrialRecord, others: &[TrialRecord]| {
        others.iter().any(|o| o.task == r.task && o.agent == r.agent)
    };
    let mine: Vec<TrialRecord> = if incumbent_records.is_empty() {
        records.to_vec()
    } else {
        records.iter().filter(|r| shared(r, incumbent_records)).cloned().collect()
    };
    let theirs: Vec<TrialRecord> =
        incumbent_records.iter().filter(|r| shared(r, records)).cloned().collect();
    let me = entry(candidate, parent, &mine, cfg);
    let inc_name = frontier.incumbent.clone();
    let inc_score = (!theirs.is_empty()).then(|| entry("incumbent", None, &theirs, cfg).score);
    let (promoted, reason) = match inc_score {
        None => (true, "no incumbent yet: this becomes the incumbent".to_owned()),
        Some(inc) if me.score > inc + cfg.margin => (
            true,
            format!("{:.1} beats {inc:.1} by more than the margin {:.1}", me.score, cfg.margin),
        ),
        Some(inc) => (
            false,
            format!(
                "{:.1} does not beat {inc:.1} by more than the margin {:.1}",
                me.score, cfg.margin
            ),
        ),
    };
    let score = me.score;
    // Every entry is re-scored under the current formula from the full
    // records of the new candidate; older entries keep their stored
    // summaries until they are re-run (`harness-opt rescore`).
    frontier.entries.retain(|e| e.name != candidate);
    frontier.entries.push(entry(candidate, me.parent.clone(), records, cfg));
    if promoted {
        frontier.incumbent = Some(candidate.to_owned());
    }
    let points: Vec<FrontierPoint> = frontier
        .entries
        .iter()
        .map(|e| FrontierPoint { name: e.name.clone(), score: e.score, cost: e.cost_usd })
        .collect();
    frontier.pareto = pareto(&points).into_iter().map(|p| p.name).collect();
    Decision {
        candidate: candidate.to_owned(),
        score,
        incumbent: inc_name,
        incumbent_score: inc_score,
        margin: cfg.margin,
        promoted,
        on_pareto: frontier.pareto.iter().any(|n| n == candidate),
        reason,
    }
}

/// Re-scores every entry from its stored trials under `cfg`.
pub fn rescore(frontier: &mut Frontier, runs_dir: &Path, cfg: &ScoreConfig) {
    for e in &mut frontier.entries {
        let records = crate::run::load_records(runs_dir, &e.name);
        if !records.is_empty() {
            *e = entry(&e.name, e.parent.clone(), &records, cfg);
        }
    }
    let points: Vec<FrontierPoint> = frontier
        .entries
        .iter()
        .map(|e| FrontierPoint { name: e.name.clone(), score: e.score, cost: e.cost_usd })
        .collect();
    frontier.pareto = pareto(&points).into_iter().map(|p| p.name).collect();
}

/// What a run of `tasks × trials × agents` of `candidate` is expected to
/// cost: trials already stored are free (they are reused); the others are
/// estimated from earlier trials (see [`crate::run::estimate_trial`]).
pub fn estimate(
    runs_dir: &Path,
    candidate: &str,
    tasks: &[&Task],
    agents: &[&str],
    trials: u32,
) -> f64 {
    let mut total = 0.0;
    for t in tasks {
        for a in agents {
            for trial in 1..=trials {
                let dir = crate::run::trial_dir(runs_dir, candidate, &t.id, a, trial);
                if !dir.join("score.json").is_file() {
                    total += crate::run::estimate_trial(runs_dir, &t.id, a);
                }
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::score::TrialEnd;

    fn rec(cand: &str, task: &str, trial: u32, pass: bool, cost: f64) -> TrialRecord {
        TrialRecord {
            candidate: cand.into(),
            task: task.into(),
            agent: "fake".into(),
            trial,
            model: None,
            end: TrialEnd::Finished,
            error: None,
            criteria_passed: usize::from(pass) * 2,
            criteria_total: 2,
            all_pass: pass,
            cost_usd: cost,
            cost_estimated: false,
            wall_ms: 10,
            ttft_ms: None,
            tool_calls: 0,
            tool_errors: 0,
            input_tokens: 0,
            output_tokens: 0,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
            finished_at: 0,
        }
    }

    #[test]
    fn promotion_needs_the_margin_and_the_frontier_tracks_cost() {
        let cfg = ScoreConfig { cost_weight: 10.0, margin: 1.0 };
        let mut f = Frontier::default();
        let base = vec![rec("base", "a", 1, true, 0.1), rec("base", "b", 1, false, 0.1)];
        let d = decide(&mut f, "base", None, &base, &[], &cfg);
        assert!(d.promoted);
        assert_eq!(f.incumbent.as_deref(), Some("base"));
        // Same quality, cheaper: not promoted (no margin), but on the frontier.
        let cheap = vec![rec("cheap", "a", 1, true, 0.05), rec("cheap", "b", 1, false, 0.05)];
        let d = decide(&mut f, "cheap", Some("base".into()), &cheap, &base, &cfg);
        assert!(!d.promoted, "{d:?}");
        assert!(d.on_pareto);
        // Fixes task b: promoted.
        let better = vec![rec("better", "a", 1, true, 0.1), rec("better", "b", 1, true, 0.1)];
        let d = decide(&mut f, "better", Some("base".into()), &better, &base, &cfg);
        assert!(d.promoted);
        assert_eq!(f.incumbent.as_deref(), Some("better"));
        assert!(f.pareto.contains(&"better".to_owned()));
    }

    #[test]
    fn held_out_mentions_are_refused() {
        let dir = std::env::temp_dir().join(format!("bhippi-harness-ho-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let heldout: Vec<Task> = serde_json::from_value(serde_json::json!([{
            "id": "ho-secret-task", "title": "t", "prompt": "Find the broken invoice total in ledger.csv and fix it",
            "criteria": [{"kind": "file_exists", "path": "x"}]
        }]))
        .unwrap();
        std::fs::write(dir.join("candidate.json"), r#"{"name":"x","extra_guidance":"ok"}"#)
            .unwrap();
        assert!(check_heldout_untouched(&dir, &heldout).is_ok());
        std::fs::write(dir.join("pending_eval.json"), r#"{"fixes":["ho-secret-task"]}"#).unwrap();
        assert!(check_heldout_untouched(&dir, &heldout).is_err());
    }
}
