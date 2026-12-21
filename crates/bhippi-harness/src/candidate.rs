//! The harness as a config (harness plan H6.0): everything a bench run may
//! vary, in one JSON file the optimiser can copy and change.
//!
//! Unknown fields are refused and [`Candidate::validate`] runs before any
//! trial, so a candidate that does not fit the interface costs nothing.
//! The defaults are Bhippi's current harness: the standing guidance the app
//! sends (`PLAN_GUIDANCE` for Claude, `INTENT_GUIDANCE`, `LONG_COMMAND_GUIDANCE`
//! for others on Windows) plus each agent's playbook (H5.1).

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// The agents the bench can run.
pub const AGENTS: [&str; 3] = ["claude", "codex", "fake"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Candidate {
    /// Folder-safe name (`[a-z0-9-]`).
    pub name: String,
    /// The candidate this one was copied from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    /// Per-agent settings; agents left out use the defaults.
    #[serde(default)]
    pub agents: BTreeMap<String, AgentConfig>,
    #[serde(default)]
    pub guidance: GuidanceSwitches,
    /// Text added after all other guidance, for every agent.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub extra_guidance: String,
    /// Code mechanism: a short environment snapshot (files, project kind,
    /// build and test commands, git state) is put before the task message.
    #[serde(default)]
    pub env_snapshot: bool,
    #[serde(default)]
    pub limits: Limits,
    #[serde(default)]
    pub tools: Tools,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentConfig {
    /// `None`: the bench's default for that agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Reasoning effort, where the CLI takes one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// Replaces the shipped playbook for this agent (H5.2 experiments).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playbook: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuidanceSwitches {
    #[serde(default = "yes")]
    pub plan_tasks: bool,
    #[serde(default = "yes")]
    pub intent: bool,
    #[serde(default = "yes")]
    pub long_command: bool,
    #[serde(default = "yes")]
    pub playbook: bool,
}

impl Default for GuidanceSwitches {
    fn default() -> Self {
        Self { plan_tasks: true, intent: true, long_command: true, playbook: true }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    /// Overrides every task's own time limit when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes_per_trial: Option<u32>,
    /// Passed to Claude Code as `--max-budget-usd`.
    #[serde(default = "default_trial_budget")]
    pub budget_usd_per_trial: f64,
}

impl Default for Limits {
    fn default() -> Self {
        Self { minutes_per_trial: None, budget_usd_per_trial: default_trial_budget() }
    }
}

fn default_trial_budget() -> f64 {
    2.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tools {
    /// Claude Code's allowed tools (`--allowedTools`); others are refused in
    /// print mode.
    #[serde(default = "default_claude_tools")]
    pub claude_allowed: Vec<String>,
    /// Tasks that ask for the game tools get `bhippi.exe --game-mcp`.
    #[serde(default = "yes")]
    pub game_mcp: bool,
}

impl Default for Tools {
    fn default() -> Self {
        Self { claude_allowed: default_claude_tools(), game_mcp: true }
    }
}

fn default_claude_tools() -> Vec<String> {
    [
        "Bash",
        "PowerShell",
        "Read",
        "Write",
        "Edit",
        "MultiEdit",
        "Glob",
        "Grep",
        "Task",
        "Agent",
        "TodoWrite",
        "TaskCreate",
        "TaskUpdate",
        "TaskList",
        "TaskGet",
    ]
    .map(String::from)
    .to_vec()
}

fn yes() -> bool {
    true
}

impl Candidate {
    /// Bhippi's harness as it ships.
    pub fn baseline() -> Self {
        Self {
            name: "baseline".into(),
            parent: None,
            notes: "Bhippi's harness as shipped".into(),
            agents: BTreeMap::new(),
            guidance: GuidanceSwitches::default(),
            extra_guidance: String::new(),
            env_snapshot: false,
            limits: Limits::default(),
            tools: Tools::default(),
        }
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let candidate: Self =
            serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        candidate.validate()?;
        Ok(candidate)
    }

    /// The interface check every candidate passes before it runs.
    pub fn validate(&self) -> Result<(), String> {
        let mut problems = Vec::new();
        if self.name.is_empty()
            || !self.name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            problems
                .push(format!("name {:?} must be lowercase letters, digits and '-'", self.name));
        }
        for agent in self.agents.keys() {
            if !AGENTS.contains(&agent.as_str()) {
                problems.push(format!("unknown agent {agent:?} (use {})", AGENTS.join(", ")));
            }
        }
        if !(0.0..=20.0).contains(&self.limits.budget_usd_per_trial)
            || self.limits.budget_usd_per_trial.is_nan()
        {
            problems.push("limits.budget_usd_per_trial must be between 0 and 20".into());
        }
        if self.limits.minutes_per_trial.is_some_and(|m| m == 0 || m > 120) {
            problems.push("limits.minutes_per_trial must be 1..=120".into());
        }
        if self.tools.claude_allowed.is_empty() {
            problems.push("tools.claude_allowed is empty".into());
        }
        if self.extra_guidance.len() > 8000 {
            problems.push("extra_guidance is over 8,000 characters".into());
        }
        if problems.is_empty() { Ok(()) } else { Err(problems.join("; ")) }
    }

    pub fn agent(&self, agent: &str) -> AgentConfig {
        self.agents.get(agent).cloned().unwrap_or_default()
    }

    /// The model the bench uses for `agent` under this candidate.
    pub fn model(&self, agent: &str) -> Option<String> {
        self.agent(agent).model.or_else(|| default_model(agent).map(str::to_owned))
    }

    /// The standing guidance this candidate gives `agent`, as the app joins
    /// it (paragraphs separated by a blank line).
    pub fn system_text(&self, agent: &str) -> String {
        let mut parts: Vec<String> = Vec::new();
        // The Codex adapter swaps the plan guidance for its own planning
        // text; the bench sends Codex none (it plans natively).
        if self.guidance.plan_tasks && agent != "codex" {
            parts.push(bhippi_protocol::PLAN_GUIDANCE.to_owned());
        }
        if self.guidance.intent {
            parts.push(bhippi_protocol::INTENT_GUIDANCE.to_owned());
        }
        if self.guidance.long_command && cfg!(windows) && agent != "claude" {
            parts.push(bhippi_protocol::LONG_COMMAND_GUIDANCE.to_owned());
        }
        if self.guidance.playbook {
            let playbook = match self.agent(agent).playbook {
                Some(text) => bhippi_protocol::playbook::strip_comments(&text),
                None => bhippi_protocol::playbook::playbook(agent),
            };
            if !playbook.is_empty() {
                parts.push(playbook);
            }
        }
        if !self.extra_guidance.trim().is_empty() {
            parts.push(self.extra_guidance.trim().to_owned());
        }
        parts.join("\n\n")
    }
}

/// The bench's default models: the cheaper capable model of each family
/// (the owner asked to keep spend modest). `None`: the CLI's own default.
pub fn default_model(agent: &str) -> Option<&'static str> {
    match agent {
        "claude" => Some("sonnet"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn h5_trials_change_only_the_target_playbook() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bench/harness/candidates");
        let base = Candidate::load(&dir.join("baseline.json")).unwrap();
        for (agent, name) in [("claude", "claude-search"), ("codex", "codex-paths")] {
            let trial = Candidate::load(&dir.join(format!("{name}.json"))).unwrap();
            assert_eq!(trial.parent.as_deref(), Some(base.name.as_str()));
            assert_eq!(trial.name, name);
            let mut expected = base.clone();
            expected.name.clone_from(&trial.name);
            expected.parent.clone_from(&trial.parent);
            expected.notes.clone_from(&trial.notes);
            expected.agents.entry(agent.into()).or_default().playbook = trial.agent(agent).playbook;
            assert_eq!(trial, expected);
            for id in AGENTS {
                assert_eq!(trial.system_text(id) != base.system_text(id), id == agent);
            }
        }
    }

    #[test]
    fn the_baseline_is_valid_and_mirrors_the_app() {
        let base = Candidate::baseline();
        base.validate().unwrap();
        let claude = base.system_text("claude");
        assert!(claude.starts_with(bhippi_protocol::PLAN_GUIDANCE));
        assert!(claude.contains(bhippi_protocol::INTENT_GUIDANCE));
        let codex = base.system_text("codex");
        assert!(!codex.contains(bhippi_protocol::PLAN_GUIDANCE));
        assert!(codex.contains(bhippi_protocol::INTENT_GUIDANCE));
        let json = serde_json::to_string(&base).unwrap();
        assert_eq!(serde_json::from_str::<Candidate>(&json).unwrap(), base);
    }

    #[test]
    fn bad_candidates_are_refused_before_running() {
        let mut c = Candidate::baseline();
        c.name = "Bad Name".into();
        c.agents.insert("gpt".into(), AgentConfig::default());
        let err = c.validate().unwrap_err();
        assert!(err.contains("name") && err.contains("unknown agent"));
        assert!(serde_json::from_str::<Candidate>(r#"{"name":"x","retries":3}"#).is_err());
    }

    #[test]
    fn switches_and_overrides_change_the_text() {
        let mut c = Candidate::baseline();
        c.guidance.plan_tasks = false;
        c.extra_guidance = "Check your work.".into();
        c.agents.insert(
            "claude".into(),
            AgentConfig { playbook: Some("<!-- x -->Prefer Edit.".into()), ..Default::default() },
        );
        let text = c.system_text("claude");
        assert!(!text.contains(bhippi_protocol::PLAN_GUIDANCE));
        assert!(text.ends_with("Prefer Edit.\n\nCheck your work."));
    }
}
