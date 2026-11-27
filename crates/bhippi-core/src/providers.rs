//! Settings › Providers' "Use in chats" switch: agents switched off are not
//! offered for new chats anywhere (composer, sidebar, Hand off, the
//! Orchestrator, and agents that start chats with `chat_spawn` or
//! `subchat_spawn`).

use bhippi_store::Store;

/// Agents switched off for chats, by id, one per line.
pub const PROVIDERS_OFF_KEY: &str = "providers.disabled";

/// The switched-off ids in a saved value (commas or lines), sorted, once each.
pub fn parse_off(text: &str) -> Vec<String> {
    let mut ids: Vec<String> = text
        .split([',', '\n'])
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

/// Agents switched off for chats.
pub fn off(store: &Store) -> Vec<String> {
    parse_off(store.get_setting(PROVIDERS_OFF_KEY).ok().flatten().as_deref().unwrap_or(""))
}

/// The agent to use for a new chat: `wanted` when it exists and is on, else
/// the first of `preferred` that is, else the first agent that is on, else
/// `wanted` itself (nothing better exists). `agents` are the known ids, in
/// order.
pub fn pick_agent(wanted: &str, preferred: &[&str], agents: &[String], off: &[String]) -> String {
    let usable = |id: &str| agents.iter().any(|a| a == id) && !off.iter().any(|o| o == id);
    if usable(wanted) {
        return wanted.to_string();
    }
    preferred
        .iter()
        .copied()
        .find(|id| usable(id))
        .map(str::to_string)
        .or_else(|| agents.iter().find(|a| usable(a)).cloned())
        .unwrap_or_else(|| wanted.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_reads_the_switched_off_agents() {
        assert_eq!(parse_off(" a,\n\nb , a"), ["a", "b"]);
        let store = Store::open_in_memory().unwrap();
        assert!(off(&store).is_empty());
        store.set_setting(PROVIDERS_OFF_KEY, "gemini\ncodex").unwrap();
        assert_eq!(off(&store), ["codex", "gemini"]);
    }

    #[test]
    fn an_agent_that_is_off_falls_back() {
        let agents: Vec<String> = ["claude", "codex", "gemini"].map(String::from).to_vec();
        let off = vec!["codex".to_string()];
        assert_eq!(pick_agent("gemini", &["claude"], &agents, &off), "gemini");
        assert_eq!(pick_agent("codex", &["claude"], &agents, &off), "claude");
        assert_eq!(pick_agent("codex", &["codex", "gemini"], &agents, &off), "gemini");
        assert_eq!(pick_agent("nope", &[], &agents, &off), "claude");
        let all_off: Vec<String> = agents.clone();
        assert_eq!(pick_agent("codex", &["claude"], &agents, &all_off), "codex");
    }
}
