//! Long conversations compact themselves near
//! [`bhippi_protocol::AUTO_COMPACT_TOKENS`], in chats and in terminals.
//!
//! Claude Code and Codex do it themselves, in the middle of a turn if need
//! be, when told the size: Claude Code through an environment variable, which
//! Bhippi sets on itself at startup for terminal tabs and shells, and on each
//! chat's process after reading that chat's own config folder (an account's
//! `CLAUDE_CONFIG_DIR`); Codex through a config override on its command line.
//! A model with a smaller context still compacts at its own limit. For other
//! agents the core compacts the chat after a turn that went over.
//!
//! A size the user set in the CLI's own settings is left alone.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use bhippi_protocol::AUTO_COMPACT_TOKENS;

/// Read by Claude Code (seen in 2.1.347): the context size, in tokens, it
/// compacts by.
const CLAUDE_ENV: &str = "CLAUDE_CODE_AUTO_COMPACT_WINDOW";
const CLAUDE_SETTING: &str = "autoCompactWindow";
/// Codex's config key (0.177.4 reports it back from `config/read`).
const CODEX_KEY: &str = "model_auto_compact_token_limit";

/// Bhippi put [`CLAUDE_ENV`] on its own process (see [`set_on_process`]),
/// so the value is ours and not the user's.
static SET_BY_US: AtomicBool = AtomicBool::new(false);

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

/// Puts the size on Bhippi's own environment, for terminal tabs and shells.
/// Call once at startup, before other threads run.
pub fn set_on_process() {
    if let Some((name, value)) = claude_env() {
        // SAFETY: called at startup, before any other thread reads the environment.
        unsafe { std::env::set_var(name, value) };
        SET_BY_US.store(true, Ordering::Relaxed);
    }
}

/// What a chat's `claude` process gets for its compaction size.
#[derive(Debug, PartialEq, Eq)]
pub enum ClaudeCompact {
    /// The user chose it (in the chat's environment or in Bhippi's): untouched.
    Leave,
    /// The chat's config folder names a size: Bhippi's own value is taken off
    /// so the user's settings decide.
    Remove(&'static str),
    /// Nothing chosen: the limit.
    Set(&'static str, String),
}

/// The size for a chat's `claude` run with `env` (which names the account's
/// `CLAUDE_CONFIG_DIR`). Its own folder decides, not `~/.claude`: an
/// account's folder usually has no settings file, and then the chat compacts
/// at the limit.
pub fn claude_chat_env(env: &[(String, String)]) -> ClaudeCompact {
    let ours = SET_BY_US.load(Ordering::Relaxed);
    decide(env, std::env::var_os(CLAUDE_ENV).is_some() && !ours, ours)
}

fn decide(env: &[(String, String)], user_set: bool, ours: bool) -> ClaudeCompact {
    if user_set || env.iter().any(|(k, _)| k == CLAUDE_ENV) {
        return ClaudeCompact::Leave;
    }
    let dir = config_dir("CLAUDE_CONFIG_DIR", env, ".claude");
    if dir.is_some_and(|d| names(&d.join("settings.json"), CLAUDE_SETTING)) {
        return if ours { ClaudeCompact::Remove(CLAUDE_ENV) } else { ClaudeCompact::Leave };
    }
    ClaudeCompact::Set(CLAUDE_ENV, AUTO_COMPACT_TOKENS.to_string())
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
        let told = ["-c", "model_auto_compact_token_limit=120000"];
        assert_eq!(codex_args(&env), told);

        let config = dir.join("config.toml");
        std::fs::write(&config, "# model_auto_compact_token_limit = 1\n").unwrap();
        assert_eq!(codex_args(&env), told);
        std::fs::write(&config, "model_auto_compact_token_limit = 150000\n").unwrap();
        assert!(codex_args(&env).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An account's folder (no settings file) gets the limit even when
    /// `~/.claude` names a size; a folder that names one keeps it.
    #[test]
    fn a_chat_reads_its_own_config_folder() {
        let dir =
            std::env::temp_dir().join(format!("bhippi-compact-claude-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let env = vec![("CLAUDE_CONFIG_DIR".to_owned(), dir.to_string_lossy().into_owned())];
        let limit = ClaudeCompact::Set(CLAUDE_ENV, "120000".into());
        assert_eq!(decide(&env, false, false), limit);
        assert_eq!(decide(&env, false, true), limit);

        // The folder names a size (as `/autocompact` saves it): it decides.
        let settings =
            r#"{ "modelSettings": { "claude-opus-5-5": { "autoCompactWindow": 300000 } } }"#;
        std::fs::write(dir.join("settings.json"), settings).unwrap();
        assert_eq!(decide(&env, false, true), ClaudeCompact::Remove(CLAUDE_ENV));
        assert_eq!(decide(&env, false, false), ClaudeCompact::Leave);

        // A size in the chat's own environment or set by the user in Bhippi's.
        let mut own = env.clone();
        own.push((CLAUDE_ENV.to_owned(), "500000".into()));
        assert_eq!(decide(&own, false, true), ClaudeCompact::Leave);
        std::fs::remove_file(dir.join("settings.json")).unwrap();
        assert_eq!(decide(&env, true, false), ClaudeCompact::Leave);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
