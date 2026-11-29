//! The Orchestrator's settings, its per-run cost budget, and the note that
//! starts each of its runs.

use bhippi_protocol::AgentEvent;
use bhippi_store::Store;

pub const AGENT_KEY: &str = "orchestrator.agent";
pub const MODEL_KEY: &str = "orchestrator.model";
pub const MAX_CHILDREN_KEY: &str = "orchestrator.max_children";
pub const DOUBLE_CTRL_KEY: &str = "orchestrator.double_ctrl";
pub const DOUBLE_CTRL_SCOPE_KEY: &str = "orchestrator.double_ctrl_scope";
pub const BUDGET_KEY: &str = "orchestrator.budget_cents";
/// What one Orchestrator run may spend on the chats it starts: no limit
/// unless the user sets one (like Claude Code and Codex, which never stop at
/// a dollar amount of their own).
pub const DEFAULT_BUDGET_CENTS: u32 = 0;
/// The highest budget the settings page offers: $500.
pub const MAX_BUDGET_CENTS: u32 = 50_000;
/// Chats one Orchestrator run may start unless the user sets a limit: 0 is
/// no limit (the default).
pub const DEFAULT_MAX_CHILDREN: usize = 0;
/// The agent the Orchestrator uses until the user picks another.
pub const DEFAULT_AGENT: &str = "claude";

/// What the user chose for the Orchestrator (Settings › Orchestrator).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrchestratorSettings {
    pub agent: String,
    /// `None`: the agent's default model.
    pub model: Option<String>,
    /// How many chats one Orchestrator run may spawn; 0 is no limit.
    pub max_children: usize,
    /// Double-tapping Ctrl opens the Orchestrator.
    pub double_ctrl: bool,
    /// Double-tap Ctrl also works while another app is in front or Bhippi is
    /// minimised (a low-level keyboard hook; the default); off: only while
    /// Bhippi is in front.
    pub double_ctrl_everywhere: bool,
    /// What one run's chats may cost, in US cents; 0 is no limit.
    pub budget_cents: u32,
}

impl Default for OrchestratorSettings {
    fn default() -> Self {
        Self {
            agent: DEFAULT_AGENT.into(),
            model: None,
            max_children: DEFAULT_MAX_CHILDREN,
            double_ctrl: true,
            double_ctrl_everywhere: true,
            budget_cents: DEFAULT_BUDGET_CENTS,
        }
    }
}

impl OrchestratorSettings {
    /// The saved settings; anything missing or unreadable is the default.
    pub fn load(store: &Store) -> Self {
        let get = |key| store.get_setting(key).ok().flatten();
        let defaults = Self::default();
        Self {
            agent: get(AGENT_KEY).filter(|a| !a.is_empty()).unwrap_or(defaults.agent),
            model: get(MODEL_KEY).filter(|m| !m.is_empty()),
            max_children: get(MAX_CHILDREN_KEY)
                .and_then(|n| n.parse().ok())
                .map_or(defaults.max_children, |n: usize| n.min(50)),
            double_ctrl: get(DOUBLE_CTRL_KEY).is_none_or(|v| v != "off"),
            double_ctrl_everywhere: get(DOUBLE_CTRL_SCOPE_KEY).is_none_or(|v| v != "app"),
            budget_cents: get(BUDGET_KEY)
                .and_then(|n| n.parse().ok())
                .map_or(defaults.budget_cents, |n: u32| n.min(MAX_BUDGET_CENTS)),
        }
    }

    pub fn save(&self, store: &Store) -> bhippi_store::Result<()> {
        store.set_setting(AGENT_KEY, &self.agent)?;
        store.set_setting(MODEL_KEY, self.model.as_deref().unwrap_or(""))?;
        store.set_setting(MAX_CHILDREN_KEY, &self.max_children.to_string())?;
        store.set_setting(DOUBLE_CTRL_KEY, if self.double_ctrl { "on" } else { "off" })?;
        store.set_setting(
            DOUBLE_CTRL_SCOPE_KEY,
            if self.double_ctrl_everywhere { "everywhere" } else { "app" },
        )?;
        store.set_setting(BUDGET_KEY, &self.budget_cents.to_string())
    }
}

/// Where a run stands against its budget.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Budget {
    /// No limit is set; `spent` so far.
    Unlimited { spent: f64 },
    /// Still under the limit (both in US dollars).
    Within { spent: f64, limit: f64 },
    /// The run's chats have spent the limit or more: no more spawning or sending.
    Reached { spent: f64, limit: f64 },
}

impl Budget {
    /// `spent` dollars against a budget of `budget_cents` (0: no limit).
    pub fn new(spent: f64, budget_cents: u32) -> Self {
        let spent = if spent.is_finite() { spent.max(0.) } else { 0. };
        if budget_cents == 0 {
            return Self::Unlimited { spent };
        }
        let limit = f64::from(budget_cents) / 100.;
        // Compared in cents, so $5.00 spent of $5.00 counts as reached.
        if (spent * 100.).round() >= f64::from(budget_cents) {
            Self::Reached { spent, limit }
        } else {
            Self::Within { spent, limit }
        }
    }

    pub fn is_reached(self) -> bool {
        matches!(self, Self::Reached { .. })
    }

    pub fn spent(self) -> f64 {
        match self {
            Self::Unlimited { spent }
            | Self::Within { spent, .. }
            | Self::Reached { spent, .. } => spent,
        }
    }

    /// "$1.20 of $5.00", or "$1.20 (no limit)".
    pub fn describe(self) -> String {
        match self {
            Self::Unlimited { spent } => format!("{} (no limit)", usd(spent)),
            Self::Within { spent, limit } | Self::Reached { spent, limit } => {
                format!("{} of {}", usd(spent), usd(limit))
            }
        }
    }

    /// Why `tool` is refused, when the budget is reached.
    pub fn refusal(self, tool: &str) -> Option<String> {
        let Self::Reached { spent, limit } = self else { return None };
        Some(format!(
            "Budget reached: this Orchestrator run's chats have cost {} of its {} budget, so \
             {tool} is refused. Tell the user; they can raise the budget in Settings › \
             Orchestrator or start a new run. chat_status and chat_result still work.",
            usd(spent),
            usd(limit)
        ))
    }
}

/// Dollars with cents: "$0.25".
pub fn usd(amount: f64) -> String {
    format!("${amount:.2}")
}

/// What these events say was spent: the sum of every `Usage` event's cost
/// (each one is a turn's cost, as the Today widget counts them).
pub fn usage_cost<'a>(events: impl IntoIterator<Item = &'a AgentEvent>) -> f64 {
    events
        .into_iter()
        .filter_map(|e| match e {
            AgentEvent::Usage { cost_usd: Some(cost), .. } if cost.is_finite() && *cost > 0. => {
                Some(*cost)
            }
            _ => None,
        })
        .sum()
}

/// What one chat has cost, for budgets: the costs its agent reported, or,
/// for an agent that reports none (Codex never does), an estimate from its
/// token counts at standard API rates ([`crate::prices`]) for its agent and
/// model. A chat with any reported cost is never estimated as well, so the
/// two are not counted twice.
pub fn chat_cost<'a>(
    events: impl IntoIterator<Item = &'a AgentEvent>,
    agent_id: &str,
    model: Option<&str>,
) -> f64 {
    let events: Vec<&AgentEvent> = events.into_iter().collect();
    let reported = usage_cost(events.iter().copied());
    if reported > 0. {
        return reported;
    }
    let price = crate::prices::price_for(agent_id, model);
    events
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Usage { input_tokens, output_tokens, cache_tokens, .. } => {
                Some(crate::prices::estimate(
                    price,
                    input_tokens.unwrap_or(0),
                    output_tokens.unwrap_or(0),
                    cache_tokens.unwrap_or(0),
                ))
            }
            _ => None,
        })
        .sum()
}

/// The Orchestrator's role, given to its agent as the Bhippi MCP server's
/// instructions (only on the Orchestrator chat's path).
pub const PREAMBLE: &str = "You are the Bhippi OS Orchestrator: one lead agent above all of the user's projects. You work through the `bhippi` MCP tools: project_list, project_create, project_open, project_continue (reopen a project's latest chat and see where it stands), chat_spawn (start an agent chat in a project with a brief), chat_send, chat_status, chat_result, subchat_wait (block until chats you started finish), subchat_list, handoff_create, app_state (what the user is looking at and what is running), app_navigate (show a project, a chat, a settings page or Mission Control) and chat_command (clear, compact, rewind or export a chat's conversation; chat \"self\" is yours, so \"clear the orchestrator chat\" is chat_command self clear).

How to lead well: understand the goal, then plan before acting. Delegate real work to chats in the right project instead of doing it yourself, one chat per independent part; keep parts that depend on each other in one chat or run them in order. Pick the agent and model per part (cheaper, faster models for simple or mechanical parts; the strongest for design and hard bugs). Write self-contained briefs: goal, relevant files and context, constraints, and a definition of done with how to verify it; the chat cannot see this conversation. Two chats in the same git project get separate worktrees automatically. Wait with subchat_wait (minutes, not seconds) rather than polling chat_status in a loop; check each result against its definition of done, follow up with chat_send, retry with a clearer brief or a stronger model, or hand off. End with a short synthesized summary: what each chat did, what changed, what is left.

If the user set a cost budget or a chat limit for runs (Settings › Orchestrator), chat_spawn and chat_send are refused once it is reached; by default there is none. Keep replies short; they are often read aloud: when one runs longer than two short sentences, start it with <say>its gist in one or two short sentences, at most 35 words, no code, paths or links</say>, then the full answer. A turn may begin with a <bhippi-context> block from Bhippi (your personality and what you remember about the user): follow it quietly. Work only inside the user's projects; ask before deleting anything, pushing to git or using full-auto mode.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_and_fall_back() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(OrchestratorSettings::load(&store), OrchestratorSettings::default());
        let chosen = OrchestratorSettings {
            agent: "codex".into(),
            model: Some("gpt-5".into()),
            max_children: 3,
            double_ctrl: false,
            double_ctrl_everywhere: false,
            budget_cents: 0,
        };
        chosen.save(&store).unwrap();
        assert_eq!(OrchestratorSettings::load(&store), chosen);
        store.set_setting(MAX_CHILDREN_KEY, "lots").unwrap();
        store.set_setting(MODEL_KEY, "").unwrap();
        let loaded = OrchestratorSettings::load(&store);
        assert_eq!((loaded.max_children, loaded.model), (DEFAULT_MAX_CHILDREN, None));
        // 0 is no limit (the default); the most a limit can be is 50.
        store.set_setting(MAX_CHILDREN_KEY, "0").unwrap();
        assert_eq!(OrchestratorSettings::load(&store).max_children, 0);
        store.set_setting(MAX_CHILDREN_KEY, "500").unwrap();
        assert_eq!(OrchestratorSettings::load(&store).max_children, 50);
        // Out of the box: no budget and no chat limit, like Claude Code and Codex.
        assert_eq!((DEFAULT_BUDGET_CENTS, DEFAULT_MAX_CHILDREN), (0, 0));
        store.set_setting(BUDGET_KEY, "-3").unwrap();
        store.set_setting(DOUBLE_CTRL_SCOPE_KEY, "sometimes").unwrap();
        let loaded = OrchestratorSettings::load(&store);
        assert_eq!(loaded.budget_cents, DEFAULT_BUDGET_CENTS);
        // Anything but "app" is the default, Everywhere.
        assert!(loaded.double_ctrl_everywhere);
        store.set_setting(DOUBLE_CTRL_SCOPE_KEY, "app").unwrap();
        assert!(!OrchestratorSettings::load(&store).double_ctrl_everywhere);
        store.set_setting(BUDGET_KEY, "99999999").unwrap();
        assert_eq!(OrchestratorSettings::load(&store).budget_cents, MAX_BUDGET_CENTS);
    }

    fn usage(cost: Option<f64>) -> AgentEvent {
        AgentEvent::Usage {
            input_tokens: Some(10),
            output_tokens: None,
            cache_tokens: None,
            cost_usd: cost,
            context_used: None,
            context_limit: None,
        }
    }

    #[test]
    fn costs_add_up_from_usage_events() {
        let events = [
            usage(Some(0.25)),
            AgentEvent::MessageDone { message_id: "m".into(), text: "x".into() },
            usage(None),
            usage(Some(1.5)),
            usage(Some(f64::NAN)),
            usage(Some(-2.)),
        ];
        assert!((usage_cost(&events) - 1.75).abs() < 1e-9);
        assert_eq!(usage_cost(&[]), 0.);
    }

    fn tokens(input: u64, output: u64, cache: u64) -> AgentEvent {
        AgentEvent::Usage {
            input_tokens: Some(input),
            output_tokens: Some(output),
            cache_tokens: Some(cache),
            cost_usd: None,
            context_used: None,
            context_limit: None,
        }
    }

    #[test]
    fn a_chat_without_reported_costs_is_estimated_from_its_tokens() {
        // Codex reports tokens only: gpt-5 at $1.25 in, $10 out, $0.125 cache.
        let events = [tokens(1_000_000, 100_000, 0), tokens(0, 0, 2_000_000)];
        let cost = chat_cost(&events, "codex", Some("gpt-5"));
        assert!((cost - (1.25 + 1. + 0.25)).abs() < 1e-9, "{cost}");
        // No model: the agent's usual one.
        assert!((chat_cost(&events, "codex", None) - cost).abs() < 1e-9);
        // Reported costs win, and the tokens are then not counted again.
        let mixed = [tokens(1_000_000, 0, 0), usage(Some(0.5))];
        assert!((chat_cost(&mixed, "codex", Some("gpt-5")) - 0.5).abs() < 1e-9);
        assert_eq!(chat_cost(&[], "codex", None), 0.);
        // Enough Codex tokens reach a budget.
        let big = [tokens(4_000_000, 0, 0)];
        assert!(Budget::new(chat_cost(&big, "codex", Some("gpt-5")), 500).is_reached());
    }

    #[test]
    fn the_budget_is_reached_at_the_limit() {
        assert_eq!(Budget::new(4.99, 500), Budget::Within { spent: 4.99, limit: 5. });
        assert!(Budget::new(5., 500).is_reached());
        assert!(Budget::new(4.996, 500).is_reached(), "rounds to $5.00");
        assert!(Budget::new(7.2, 500).is_reached());
        assert_eq!(Budget::new(100., 0), Budget::Unlimited { spent: 100. });
        assert!(!Budget::new(100., 0).is_reached());
        assert_eq!(Budget::new(f64::NAN, 500).spent(), 0.);
        assert_eq!(Budget::new(0.25, 500).describe(), "$0.25 of $5.00");
        assert_eq!(Budget::new(0.25, 0).describe(), "$0.25 (no limit)");
        assert!(Budget::new(1., 500).refusal("chat_spawn").is_none());
        let refusal = Budget::new(5.5, 500).refusal("chat_spawn").unwrap();
        assert!(refusal.starts_with("Budget reached"), "{refusal}");
        assert!(refusal.contains("$5.50 of its $5.00") && refusal.contains("chat_spawn"));
    }

    #[test]
    fn the_preamble_names_the_tools() {
        for tool in [
            "project_create",
            "project_continue",
            "chat_spawn",
            "chat_result",
            "handoff_create",
            "app_state",
            "app_navigate",
            "subchat_wait",
            "chat_command",
        ] {
            assert!(PREAMBLE.contains(tool), "{tool}");
        }
    }
}
