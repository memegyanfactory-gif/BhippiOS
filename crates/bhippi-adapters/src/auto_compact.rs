//! Long conversations compact themselves at 400,000 tokens
//! ([`bhippi_protocol::AUTO_COMPACT_TOKENS`]), in chats and in terminals.
//!
//! Claude Code and Codex do it themselves, in the middle of a turn if need
//! be, when told the size: Claude Code through an environment variable, which
//! Bhippi sets on itself at startup so chats, terminal tabs and shells all
//! inherit it; Codex through a config override on its command line. A model
//! with a smaller context still compacts at its own limit. For other agents
//! the core compacts the chat after a turn that went over.
//!
//! A size the user set in the CLI's own settings is left alone.

use std::path::{Path, PathBuf};

use bhippi_protocol::AUTO_COMPACT_TOKENS;

/// Read by Claude Code (seen in 2.1.347): the context size, in tokens, it
/// compacts by.
const CLAUDE_ENV: &str = "CLAUDE_CODE_AUTO_COMPACT_WINDOW";
const CLAUDE_SETTING: &str = "autoCompactWindow";
/// Codex's config key (0.177.4 reports it back from `config/read`).
const CODEX_KEY: &str = "model_auto_compact_token_limit";

/// The variable to set on Bhippi itself at startup, or `None` when the user
/// chose a size (in the environment or in Claude Code's settings).
pub fn claude_env() -> Option<(&'static str, String)> {
    if std::env::var_os(CLAUDE_ENV).is_some() {
        return None;
    }
    let dir = config_dir("CLAUDE_CONFIG_DIR", &[], ".claude");
    if dir.is_some_and(|d| names(&d.join("settings.json"), CLAUDE_SETTING)) {
        return None;
    }
    Some((CLAUDE_ENV, AUTO_COMPACT_TOKENS.to_string()))
}

/// The arguments that make `codex` (run with `env`) compact at the limit;
/// none when its `config.toml` names a size.
pub fn codex_args(env: &[(String, String)]) -> Vec<String> {
    let dir = config_dir("CODEX_HOME", env, ".codex");
    if dir.is_some_and(|d| names(&d.join("config.toml"), CODEX_KEY)) {
        return Vec::new();
    }
    vec!["-c".to_owned(), format!("{CODEX_KEY}={AUTO_COMPACT_TOKENS}")]
}

/// A CLI's config folder: `var` from `env` or the environment, else
/// `default` in the home folder.
pub(crate) fn config_dir(var: &str, env: &[(String, String)], default: &str) -> Option<PathBuf> {
    env.iter()
        .rev()
        .find(|(k, v)| k == var && !v.is_empty())
        .map(|(_, v)| PathBuf::from(v))
        .or_else(|| crate::locate::env_dir(var))
        .or_else(|| crate::locate::home().map(|home| home.join(default)))
}

/// Whether the settings file at `path` sets `key` (not in a `#` comment).
fn names(path: &Path, key: &str) -> bool {
    std::fs::read_to_string(path).is_ok_and(|text| {
        text.lines().any(|line| !line.trim_start().starts_with('#') && line.contains(key))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_is_told_the_limit_unless_its_config_names_one() {
        let dir = std::env::temp_dir().join(format!("bhippi-compact-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let env = vec![("CODEX_HOME".to_owned(), dir.to_string_lossy().into_owned())];
        let told = ["-c", "model_auto_compact_token_limit=400000"];
        assert_eq!(codex_args(&env), told);

        let config = dir.join("config.toml");
        std::fs::write(&config, "# model_auto_compact_token_limit = 1\n").unwrap();
        assert_eq!(codex_args(&env), told);
        std::fs::write(&config, "model_auto_compact_token_limit = 150000\n").unwrap();
        assert!(codex_args(&env).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
