//! Which agents and models can see images (screenshots). Computer use is
//! only offered to chats whose model has vision: a model that cannot see
//! the screen cannot use it. The answer depends on the agent and the model,
//! never on the account, so every account of a provider gets the same.
//!
//! Claude and Codex models all take images. ACP agents (Gemini, Grok,
//! Kimi, OpenCode, …) are judged from the model's name with the table
//! below; the agent's default model counts as its family's usual one.

/// Shown where computer use is not offered for lack of vision.
pub const NO_VISION: &str = "This model can't see the screen";

/// Model names (lower case, substrings) known to take images.
const SEES: [&str; 20] = [
    "claude",
    "opus",
    "sonnet",
    "haiku",
    "gpt-4o",
    "gpt-4.1",
    "gpt-5",
    "o3",
    "o4",
    "codex",
    "gemini",
    "grok-4",
    "grok-2-vision",
    "vision",
    "-vl",
    "vl-",
    "llava",
    "pixtral",
    "kimi-k2.5",
    "multimodal",
];

/// Model names known to be text only (checked first).
const BLIND: [&str; 12] = [
    "kimi-k2-",
    "kimi-k2:",
    "deepseek",
    "qwen3-coder",
    "qwen2.5-coder",
    "codestral",
    "glm-4.5",
    "glm-4.6",
    "gpt-oss",
    "grok-code",
    "grok-3-mini",
    "minimax-m2",
];

/// Whether `agent_id`'s `model` (the CLI's default when `None`) takes images.
pub fn has_vision(agent_id: &str, model: Option<&str>) -> bool {
    with_image_support(agent_id, model, false)
}

pub(crate) fn with_image_support(agent_id: &str, model: Option<&str>, images: bool) -> bool {
    let agent = agent_id.to_lowercase();
    // Every Claude and Codex model takes images.
    if agent.starts_with("claude") || agent.starts_with("codex") || agent == "demo" {
        return true;
    }
    let Some(model) = model.map(str::to_lowercase).filter(|m| !m.trim().is_empty()) else {
        // The agent's own default model.
        return !matches!(agent.as_str(), "kimi" | "deepseek");
    };
    // Prefer the model variant to a family name in the provider namespace.
    let model = model.rsplit('/').next().unwrap_or(&model);
    if ["-vision", "-vl", "multimodal", "glm-4.5v", "glm-4.6v"]
        .iter()
        .any(|tag| model.contains(tag))
    {
        return true;
    }
    let bare = format!("{model}-");
    if model == "kimi-k2" || BLIND.iter().any(|b| bare.contains(b)) {
        return false;
    }
    if SEES.iter().any(|s| model.contains(s)) {
        return true;
    }
    // Unknown models: the family's usual answer.
    images || matches!(agent.as_str(), "gemini" | "grok" | "antigravity" | "opencode" | "fake")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_and_codex_always_see() {
        assert!(has_vision("claude", None));
        assert!(has_vision("claude", Some("claude-opus-4-6")));
        assert!(has_vision("codex", Some("gpt-5.2-codex")));
        assert!(has_vision("codex", None));
    }

    #[test]
    fn acp_models_follow_the_table() {
        assert!(has_vision("gemini", None));
        assert!(has_vision("gemini", Some("gemini-2.5-pro")));
        assert!(has_vision("grok", Some("grok-4")));
        assert!(!has_vision("grok", Some("grok-code-fast-1")));
        assert!(!has_vision("kimi", None));
        assert!(!has_vision("kimi", Some("kimi-k2")));
        assert!(!has_vision("kimi", Some("kimi-k2-0905")));
        assert!(has_vision("opencode", Some("anthropic/claude-sonnet-4")));
        assert!(!has_vision("opencode", Some("deepseek/deepseek-chat")));
        assert!(has_vision("opencode", Some("qwen/qwen2.5-vl-72b")));
        assert!(!has_vision("opencode", Some("qwen/qwen3-coder")));
    }

    #[test]
    fn image_adapters_support_custom_models_but_not_known_text_models() {
        assert!(with_image_support("custom", Some("vendor/custom-id"), true));
        assert!(has_vision("custom", Some("vendor/glm-4.6v")));
        assert!(!with_image_support("custom", Some("vendor/gpt-oss"), true));
        assert!(!with_image_support("custom", Some("vendor/custom-id"), false));
    }

    #[test]
    fn accounts_do_not_matter() {
        // The answer takes no account: a second Claude account gets the same.
        for _account in ["Personal", "Work"] {
            assert!(has_vision("claude", Some("claude-sonnet-4-6")));
        }
    }
}
