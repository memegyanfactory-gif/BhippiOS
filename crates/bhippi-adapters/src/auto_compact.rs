//! Long conversations compact themselves when their model's context is
//! nearly full, in chats and in terminals.
//!
//! Claude Code compacts in the middle of a turn if need be, by a size it is
//! told or, untold, by one of its own that can be well below what the model
//! holds. Bhippi tells it through an environment variable, which it sets on
//! itself at startup for terminal tabs and shells, and on each chat's process
//! after reading that chat's own config folder (an account's
//! `CLAUDE_CONFIG_DIR`). A model with a smaller context compacts at its own
//! maximum. Codex knows its models' sizes and is told nothing. For other
//! agents the core compacts the chat after a turn that went over
//! ([`bhippi_protocol::compact_at`]).
//!
//! A size the user set in the CLI's own settings is left alone.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use bhippi_protocol::CLAUDE_COMPACT_WINDOW;
use serde_json::Value;

/// Read by Claude Code (seen in 2.1.347): the context size, in tokens, it
/// compacts by.
const CLAUDE_ENV: &str = "CLAUDE_CODE_AUTO_COMPACT_WINDOW";
const CLAUDE_SETTING: &str = "autoCompactWindow";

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
    Some((CLAUDE_ENV, CLAUDE_COMPACT_WINDOW.to_string()))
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
/// `CLAUDE_CONFIG_DIR`) and `model`. Its own folder decides, not `~/.claude`: an
/// account's folder usually has no settings file, and then the chat compacts
/// at the limit.
pub fn claude_chat_env(env: &[(String, String)], model: Option<&str>) -> ClaudeCompact {
    let ours = SET_BY_US.load(Ordering::Relaxed);
    decide(env, model, std::env::var_os(CLAUDE_ENV).is_some() && !ours, ours)
}

fn decide(
    env: &[(String, String)],
    model: Option<&str>,
    user_set: bool,
    ours: bool,
) -> ClaudeCompact {
    if user_set || env.iter().any(|(k, _)| k == CLAUDE_ENV) {
        return ClaudeCompact::Leave;
    }
    let dir = config_dir("CLAUDE_CONFIG_DIR", env, ".claude");
    let settings = dir.map(|d| d.join("settings.json"));
    if let Some(settings) = settings.filter(|path| names(path, CLAUDE_SETTING)) {
        // One size for every model of this family: also for one newer than
        // the list, which Claude Code would give its own smaller size.
        if let Some(size) = family_size(&settings, model) {
            return ClaudeCompact::Set(CLAUDE_ENV, size.to_string());
        }
        return if ours { ClaudeCompact::Remove(CLAUDE_ENV) } else { ClaudeCompact::Leave };
    }
    ClaudeCompact::Set(CLAUDE_ENV, CLAUDE_COMPACT_WINDOW.to_string())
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

/// The size the settings give all models whose name contains `model` ("opus"),
/// when it is one and the same number.
fn family_size(path: &Path, model: Option<&str>) -> Option<u64> {
    let model = model.filter(|m| !m.is_empty())?.split('[').next()?;
    let settings: Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    let mut sizes = settings
        .get("modelSettings")?
        .as_object()?
        .iter()
        .filter(|(name, _)| name.contains(model))
        .filter_map(|(_, of_model)| of_model.get(CLAUDE_SETTING))
        .map(Value::as_u64);
    let first = sizes.next()??;
    sizes.all(|size| size == Some(first)).then_some(first)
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

    /// An account's folder (no settings file) gets the limit even when
    /// `~/.claude` names a size; a folder that names one keeps it.
    #[test]
    fn a_chat_reads_its_own_config_folder() {
        let dir =
            std::env::temp_dir().join(format!("bhippi-compact-claude-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let env = vec![("CLAUDE_CONFIG_DIR".to_owned(), dir.to_string_lossy().into_owned())];
        let limit = ClaudeCompact::Set(CLAUDE_ENV, "1000000".into());
        assert_eq!(decide(&env, None, false, false), limit);
        assert_eq!(decide(&env, None, false, true), limit);

        // The folder names a size (as `/autocompact` saves it): it decides.
        let settings =
            r#"{ "modelSettings": { "claude-opus-5-5": { "autoCompactWindow": 300000 } } }"#;
        std::fs::write(dir.join("settings.json"), settings).unwrap();
        assert_eq!(decide(&env, None, false, true), ClaudeCompact::Remove(CLAUDE_ENV));
        assert_eq!(decide(&env, None, false, false), ClaudeCompact::Leave);

        // It also counts for a newer model of the family, not for others.
        let same = ClaudeCompact::Set(CLAUDE_ENV, "300000".into());
        assert_eq!(decide(&env, Some("opus"), false, true), same);
        assert_eq!(decide(&env, Some("fable"), false, false), ClaudeCompact::Leave);
        // Different choices in one family: Claude Code sorts them out.
        let mixed = r#"{ "modelSettings": { "claude-fable-5-2": { "autoCompactWindow": "auto" },
            "claude-fable-5": { "autoCompactWindow": 1000000 } } }"#;
        std::fs::write(dir.join("settings.json"), mixed).unwrap();
        assert_eq!(decide(&env, Some("fable"), false, false), ClaudeCompact::Leave);

        // A size in the chat's own environment or set by the user in Bhippi's.
        let mut own = env.clone();
        own.push((CLAUDE_ENV.to_owned(), "500000".into()));
        assert_eq!(decide(&own, None, false, true), ClaudeCompact::Leave);
        std::fs::remove_file(dir.join("settings.json")).unwrap();
        assert_eq!(decide(&env, None, true, false), ClaudeCompact::Leave);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
