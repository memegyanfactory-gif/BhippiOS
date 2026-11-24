//! The Orchestrator's settings and the note that starts each of its runs.

use bhippi_store::Store;

pub const AGENT_KEY: &str = "orchestrator.agent";
pub const MODEL_KEY: &str = "orchestrator.model";
pub const MAX_CHILDREN_KEY: &str = "orchestrator.max_children";
pub const DOUBLE_CTRL_KEY: &str = "orchestrator.double_ctrl";
/// Chats one Orchestrator run may start unless the user changes it.
pub const DEFAULT_MAX_CHILDREN: usize = 6;
/// The agent the Orchestrator uses until the user picks another.
pub const DEFAULT_AGENT: &str = "claude";

/// What the user chose for the Orchestrator (Settings › Orchestrator).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrchestratorSettings {
    pub agent: String,
    /// `None`: the agent's default model.
    pub model: Option<String>,
    /// How many chats one Orchestrator run may spawn.
    pub max_children: usize,
    /// Double-tapping Ctrl opens the Orchestrator.
    pub double_ctrl: bool,
}

impl Default for OrchestratorSettings {
    fn default() -> Self {
        Self {
            agent: DEFAULT_AGENT.into(),
            model: None,
            max_children: DEFAULT_MAX_CHILDREN,
            double_ctrl: true,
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
                .map_or(defaults.max_children, |n: usize| n.clamp(1, 50)),
            double_ctrl: get(DOUBLE_CTRL_KEY).is_none_or(|v| v != "off"),
        }
    }

    pub fn save(&self, store: &Store) -> bhippi_store::Result<()> {
        store.set_setting(AGENT_KEY, &self.agent)?;
        store.set_setting(MODEL_KEY, self.model.as_deref().unwrap_or(""))?;
        store.set_setting(MAX_CHILDREN_KEY, &self.max_children.to_string())?;
        store.set_setting(DOUBLE_CTRL_KEY, if self.double_ctrl { "on" } else { "off" })
    }
}

/// The Orchestrator's role, given to its agent as the Bhippi MCP server's
/// instructions (only on the Orchestrator chat's path).
pub const PREAMBLE: &str = "You are the Bhippi OS Orchestrator: one lead agent above all of the \
user's projects. You work through the `bhippi` MCP tools: project_list, project_create, \
project_open, chat_spawn (start an agent chat in a project with a brief), chat_send, \
chat_status, chat_result and handoff_create. Prefer delegating real work to chats in the right \
project and checking on them over doing it yourself. Keep replies short. Work only inside the \
user's projects; ask before deleting anything, pushing to git or using full-auto mode.";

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
        };
        chosen.save(&store).unwrap();
        assert_eq!(OrchestratorSettings::load(&store), chosen);
        store.set_setting(MAX_CHILDREN_KEY, "lots").unwrap();
        store.set_setting(MODEL_KEY, "").unwrap();
        let loaded = OrchestratorSettings::load(&store);
        assert_eq!((loaded.max_children, loaded.model), (DEFAULT_MAX_CHILDREN, None));
        store.set_setting(MAX_CHILDREN_KEY, "0").unwrap();
        assert_eq!(OrchestratorSettings::load(&store).max_children, 1);
    }

    #[test]
    fn the_preamble_names_the_tools() {
        for tool in ["project_create", "chat_spawn", "chat_result", "handoff_create"] {
            assert!(PREAMBLE.contains(tool), "{tool}");
        }
    }
}
