//! Scores. Every trial keeps its raw facts ([`TrialRecord`]: criteria
//! passed, all-pass, cost, time); a score is always computed from them with
//! the current formula, so old candidates are re-scored when it changes.
//!
//! Points per trial: `100 × (criteria rate + 0.5 × all-pass) / 1.5 −
//! cost_weight × cost in USD`. A candidate's score is the mean over its
//! trials; its noise is the spread (sample standard deviation) of the mean
//! score of each trial round, so it needs two or more trials per task.

use serde::{Deserialize, Serialize};

/// The formula's name, stored with every summary.
pub const FORMULA: &str = "v1: 100*(criteria_rate + 0.5*all_pass)/1.5 - cost_weight*cost_usd";

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScoreConfig {
    /// Points taken off per USD a trial costs.
    pub cost_weight: f64,
    /// A candidate must beat the incumbent by more than this (points).
    pub margin: f64,
}

impl Default for ScoreConfig {
    fn default() -> Self {
        Self { cost_weight: 10.0, margin: 1.0 }
    }
}

/// How a trial ended, apart from its criteria.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TrialEnd {
    /// The agent finished.
    Finished,
    /// The agent's CLI reported an error.
    AgentError,
    /// It ran out of time and was stopped.
    Timeout,
    /// It could not be started.
    NotStarted,
}

/// The raw facts of one trial (`score.json` in its folder).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrialRecord {
    pub candidate: String,
    pub task: String,
    pub agent: String,
    pub trial: u32,
    pub model: Option<String>,
    pub end: TrialEnd,
    pub error: Option<String>,
    pub criteria_passed: usize,
    pub criteria_total: usize,
    pub all_pass: bool,
    pub cost_usd: f64,
    pub cost_estimated: bool,
    pub wall_ms: u64,
    pub ttft_ms: Option<u64>,
    pub tool_calls: u32,
    pub tool_errors: u32,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    /// Unix milliseconds when it finished.
    pub finished_at: i64,
}

impl TrialRecord {
    pub fn criteria_rate(&self) -> f64 {
        if self.criteria_total == 0 {
            return 0.0;
        }
        self.criteria_passed as f64 / self.criteria_total as f64
    }

    pub fn points(&self, cfg: &ScoreConfig) -> f64 {
        let quality = self.criteria_rate() + if self.all_pass { 0.5 } else { 0.0 };
        100.0 * quality / 1.5 - cfg.cost_weight * self.cost_usd
    }
}

/// One task's results for one agent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskSummary {
    pub task: String,
    pub trials: usize,
    pub points: f64,
    pub criteria_rate: f64,
    pub all_pass_rate: f64,
    pub mean_cost_usd: f64,
    pub mean_wall_ms: f64,
}

/// One agent's results over a set of tasks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub candidate: String,
    pub agent: String,
    pub formula: String,
    pub tasks: usize,
    pub trials: usize,
    /// Mean points per trial.
    pub score: f64,
    /// Standard deviation of the per-round means (`None` with one round).
    pub noise: Option<f64>,
    pub criteria_rate: f64,
    pub all_pass_rate: f64,
    pub mean_cost_usd: f64,
    pub total_cost_usd: f64,
    pub cost_estimated: bool,
    pub mean_wall_ms: f64,
    pub median_ttft_ms: Option<u64>,
    pub tool_calls: u64,
    pub tool_errors: u64,
    pub agent_errors: usize,
    pub timeouts: usize,
    pub per_task: Vec<TaskSummary>,
}

fn mean(values: impl IntoIterator<Item = f64>) -> f64 {
    let (sum, n) = values.into_iter().fold((0.0, 0usize), |(s, n), v| (s + v, n + 1));
    if n == 0 { 0.0 } else { sum / n as f64 }
}

fn std_dev(values: &[f64]) -> Option<f64> {
    if values.len() < 2 {
        return None;
    }
    let m = mean(values.iter().copied());
    let var = values.iter().map(|v| (v - m).powi(2)).sum::<f64>() / (values.len() - 1) as f64;
    Some(var.sqrt())
}

/// Summaries per agent, in the order agents first appear.
pub fn summarize(records: &[TrialRecord], cfg: &ScoreConfig) -> Vec<Summary> {
    let mut agents: Vec<&str> = Vec::new();
    for r in records {
        if !agents.contains(&r.agent.as_str()) {
            agents.push(&r.agent);
        }
    }
    agents.into_iter().map(|agent| summarize_agent(records, agent, cfg)).collect()
}

fn summarize_agent(records: &[TrialRecord], agent: &str, cfg: &ScoreConfig) -> Summary {
    let mine: Vec<&TrialRecord> = records.iter().filter(|r| r.agent == agent).collect();
    let mut task_ids: Vec<&str> = Vec::new();
    for r in &mine {
        if !task_ids.contains(&r.task.as_str()) {
            task_ids.push(&r.task);
        }
    }
    let per_task: Vec<TaskSummary> = task_ids
        .iter()
        .map(|task| {
            let rs: Vec<&&TrialRecord> = mine.iter().filter(|r| r.task == *task).collect();
            TaskSummary {
                task: (*task).to_owned(),
                trials: rs.len(),
                points: mean(rs.iter().map(|r| r.points(cfg))),
                criteria_rate: mean(rs.iter().map(|r| r.criteria_rate())),
                all_pass_rate: mean(rs.iter().map(|r| f64::from(u8::from(r.all_pass)))),
                mean_cost_usd: mean(rs.iter().map(|r| r.cost_usd)),
                mean_wall_ms: mean(rs.iter().map(|r| r.wall_ms as f64)),
            }
        })
        .collect();
    let mut rounds: Vec<u32> = mine.iter().map(|r| r.trial).collect();
    rounds.sort_unstable();
    rounds.dedup();
    let round_means: Vec<f64> = rounds
        .iter()
        .map(|round| mean(mine.iter().filter(|r| r.trial == *round).map(|r| r.points(cfg))))
        .collect();
    let mut ttfts: Vec<u64> = mine.iter().filter_map(|r| r.ttft_ms).collect();
    ttfts.sort_unstable();
    Summary {
        candidate: mine.first().map(|r| r.candidate.clone()).unwrap_or_default(),
        agent: agent.to_owned(),
        formula: FORMULA.to_owned(),
        tasks: task_ids.len(),
        trials: mine.len(),
        // Each task weighs the same, however many trials it has.
        score: mean(per_task.iter().map(|t| t.points)),
        noise: std_dev(&round_means),
        criteria_rate: mean(per_task.iter().map(|t| t.criteria_rate)),
        all_pass_rate: mean(per_task.iter().map(|t| t.all_pass_rate)),
        mean_cost_usd: mean(mine.iter().map(|r| r.cost_usd)),
        total_cost_usd: mine.iter().map(|r| r.cost_usd).sum(),
        cost_estimated: mine.iter().any(|r| r.cost_estimated),
        mean_wall_ms: mean(mine.iter().map(|r| r.wall_ms as f64)),
        median_ttft_ms: ttfts.get(ttfts.len() / 2).copied(),
        tool_calls: mine.iter().map(|r| u64::from(r.tool_calls)).sum(),
        tool_errors: mine.iter().map(|r| u64::from(r.tool_errors)).sum(),
        agent_errors: mine.iter().filter(|r| r.end == TrialEnd::AgentError).count(),
        timeouts: mine.iter().filter(|r| r.end == TrialEnd::Timeout).count(),
        per_task,
    }
}

/// A point for the Pareto frontier.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FrontierPoint {
    pub name: String,
    pub score: f64,
    pub cost: f64,
}

/// The points no other point beats on both score (higher) and cost (lower),
/// best score first.
pub fn pareto(points: &[FrontierPoint]) -> Vec<FrontierPoint> {
    let mut front: Vec<FrontierPoint> = points
        .iter()
        .filter(|p| {
            !points.iter().any(|q| {
                q.score >= p.score && q.cost <= p.cost && (q.score > p.score || q.cost < p.cost)
            })
        })
        .cloned()
        .collect();
    front.sort_by(|a, b| b.score.total_cmp(&a.score));
    front
}

/// A markdown report of summaries (one table per agent plus per task).
pub fn report(title: &str, summaries: &[Summary]) -> String {
    let mut out = format!("# {title}\n\nFormula: `{FORMULA}`\n\n");
    out.push_str(
        "| Agent | Tasks | Trials | Score | Noise | Criteria | All-pass | Cost/trial | Total cost | Time/trial | TTFT (median) | Tool errors | Agent errors | Timeouts |\n|---|---|---|---|---|---|---|---|---|---|---|---|---|---|\n",
    );
    for s in summaries {
        out.push_str(&format!(
            "| {} | {} | {} | {:.1} | {} | {:.0}% | {:.0}% | ${:.3}{} | ${:.2} | {:.0} s | {} | {}/{} | {} | {} |\n",
            s.agent,
            s.tasks,
            s.trials,
            s.score,
            s.noise.map(|n| format!("±{n:.1}")).unwrap_or_else(|| "—".into()),
            s.criteria_rate * 100.0,
            s.all_pass_rate * 100.0,
            s.mean_cost_usd,
            if s.cost_estimated { " (est.)" } else { "" },
            s.total_cost_usd,
            s.mean_wall_ms / 1000.0,
            s.median_ttft_ms.map(|t| format!("{:.1} s", t as f64 / 1000.0)).unwrap_or("—".into()),
            s.tool_errors,
            s.tool_calls,
            s.agent_errors,
            s.timeouts,
        ));
    }
    for s in summaries {
        out.push_str(&format!(
            "\n## {}\n\n| Task | Trials | Points | Criteria | All-pass | Cost | Time |\n|---|---|---|---|---|---|---|\n",
            s.agent
        ));
        for t in &s.per_task {
            out.push_str(&format!(
                "| {} | {} | {:.1} | {:.0}% | {:.0}% | ${:.3} | {:.0} s |\n",
                t.task,
                t.trials,
                t.points,
                t.criteria_rate * 100.0,
                t.all_pass_rate * 100.0,
                t.mean_cost_usd,
                t.mean_wall_ms / 1000.0
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn record(
        task: &str,
        trial: u32,
        passed: usize,
        total: usize,
        cost: f64,
    ) -> TrialRecord {
        TrialRecord {
            candidate: "c".into(),
            task: task.into(),
            agent: "fake".into(),
            trial,
            model: None,
            end: TrialEnd::Finished,
            error: None,
            criteria_passed: passed,
            criteria_total: total,
            all_pass: passed == total,
            cost_usd: cost,
            cost_estimated: false,
            wall_ms: 1000,
            ttft_ms: Some(100),
            tool_calls: 2,
            tool_errors: 0,
            input_tokens: 0,
            output_tokens: 0,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
            finished_at: 0,
        }
    }

    #[test]
    fn points_follow_the_formula() {
        let cfg = ScoreConfig { cost_weight: 10.0, margin: 1.0 };
        assert!((record("a", 1, 2, 2, 0.0).points(&cfg) - 100.0).abs() < 1e-9);
        assert!((record("a", 1, 1, 2, 0.0).points(&cfg) - 100.0 / 3.0).abs() < 1e-9);
        assert!((record("a", 1, 2, 2, 0.5).points(&cfg) - 95.0).abs() < 1e-9);
    }

    #[test]
    fn noise_comes_from_repeated_rounds() {
        let cfg = ScoreConfig::default();
        let records = [
            record("a", 1, 2, 2, 0.0),
            record("a", 2, 1, 2, 0.0),
            record("b", 1, 2, 2, 0.0),
            record("b", 2, 2, 2, 0.0),
        ];
        let s = &summarize(&records, &cfg)[0];
        assert_eq!((s.tasks, s.trials), (2, 4));
        assert!(s.noise.unwrap() > 0.0);
        assert!((s.all_pass_rate - 0.75).abs() < 1e-9);
        let one = &summarize(&records[..1], &cfg)[0];
        assert_eq!(one.noise, None);
    }

    #[test]
    fn pareto_keeps_only_unbeaten_points() {
        let p = |n: &str, s: f64, c: f64| FrontierPoint { name: n.into(), score: s, cost: c };
        let front =
            pareto(&[p("a", 80.0, 1.0), p("b", 70.0, 0.5), p("c", 60.0, 0.9), p("d", 80.0, 2.0)]);
        let names: Vec<_> = front.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["a", "b"]);
    }
}
