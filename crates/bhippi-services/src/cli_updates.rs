//! Which agent CLIs have a newer published version, and updating them.
//!
//! Only CLIs published on npm can be checked here: the registry says what the
//! latest version is. CLIs installed by their vendor's own script (Antigravity,
//! Grok Build, Kimi Code) get a link to their install page instead.

use std::cmp::Ordering;
use std::process::{Command, Stdio};

use serde::Deserialize;

use crate::error::ServiceError;
use crate::http::{get_text, parse_json};

/// Where an agent CLI comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CliSource {
    /// The agent id used by the adapters, e.g. `"claude"`.
    pub agent_id: &'static str,
    /// The npm package, for CLIs installed and updated through npm.
    pub npm_package: Option<&'static str>,
    /// The vendor's install page, for people who do not have it yet.
    pub install_page: &'static str,
}

/// The CLIs Bhippi knows. Sources: the vendors' install docs (see docs/cli-spike.md).
pub const CLI_SOURCES: &[CliSource] = &[
    CliSource {
        agent_id: "claude",
        npm_package: Some("@anthropic-ai/claude-code"),
        install_page: "https://code.claude.com/docs/en/setup",
    },
    CliSource {
        agent_id: "codex",
        npm_package: Some("@openai/codex"),
        install_page: "https://github.com/openai/codex",
    },
    CliSource {
        agent_id: "opencode",
        npm_package: Some("@opencode/cli"),
        install_page: "https://opencode.ai/docs/",
    },
    CliSource {
        agent_id: "gemini",
        npm_package: Some("@google/gemini-cli"),
        install_page: "https://github.com/google-gemini/gemini-cli",
    },
    CliSource {
        agent_id: "antigravity",
        npm_package: None,
        install_page: "https://antigravity.google/docs/getting-started",
    },
    CliSource {
        agent_id: "grok",
        npm_package: None,
        install_page: "https://docs.x.ai/build/overview",
    },
    CliSource {
        agent_id: "kimi",
        npm_package: None,
        install_page: "https://github.com/MoonshotAI/kimi-code",
    },
];

pub fn cli_source(agent_id: &str) -> Option<&'static CliSource> {
    CLI_SOURCES.iter().find(|s| s.agent_id == agent_id)
}

#[derive(Deserialize)]
struct NpmLatest {
    version: String,
}

/// The latest published version of an npm package. Blocking.
pub fn latest_npm_version(package: &str) -> Result<String, ServiceError> {
    // Scoped names keep their `@` but encode the slash.
    let url = format!("https://registry.npmjs.org/{}/latest", package.replace('/', "%2F"));
    let latest: NpmLatest = parse_json(&get_text(&url, &[])?)?;
    Ok(latest.version)
}

/// The first `x.y.z` in a CLI's `--version` output, e.g. `2.1.331` from
/// `2.1.331 (Claude Code)` or `0.172.0` from `codex-cli 0.172.0`.
pub fn parse_version(text: &str) -> Option<Vec<u64>> {
    text.split(|c: char| !(c.is_ascii_digit() || c == '.')).find_map(|word| {
        let parts: Vec<u64> = word.split('.').map(str::parse).collect::<Result<_, _>>().ok()?;
        (parts.len() >= 2).then_some(parts)
    })
}

/// Compares two version strings by their numeric parts. `None` when either has none.
pub fn compare_versions(installed: &str, latest: &str) -> Option<Ordering> {
    let (a, b) = (parse_version(installed)?, parse_version(latest)?);
    let len = a.len().max(b.len());
    let at = |v: &Vec<u64>, i: usize| v.get(i).copied().unwrap_or(0);
    Some((0..len).map(|i| at(&a, i).cmp(&at(&b, i))).find(|o| o.is_ne()).unwrap_or(Ordering::Equal))
}

/// What is known about updates for one installed CLI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    /// Installed version is the latest (or newer).
    UpToDate {
        latest: String,
    },
    Available {
        latest: String,
    },
    /// This CLI is not published where Bhippi can check it.
    NotTracked,
    /// The check failed (offline, registry down); try again later.
    Unknown(String),
}

/// Checks one CLI. Blocking: it makes one HTTP request for npm-published CLIs.
pub fn check_update(agent_id: &str, installed_version: &str) -> UpdateStatus {
    let Some(package) = cli_source(agent_id).and_then(|s| s.npm_package) else {
        return UpdateStatus::NotTracked;
    };
    match latest_npm_version(package) {
        Ok(latest) => match compare_versions(installed_version, &latest) {
            Some(Ordering::Less) => UpdateStatus::Available { latest },
            Some(_) => UpdateStatus::UpToDate { latest },
            None => {
                UpdateStatus::Unknown(format!("could not read the version \"{installed_version}\""))
            }
        },
        Err(err) => UpdateStatus::Unknown(err.to_string()),
    }
}

/// Updates an npm-published CLI with `npm install -g <package>@latest`.
/// Blocking for as long as npm takes (often minutes). Returns npm's output tail on failure.
pub fn update_with_npm(agent_id: &str) -> Result<(), String> {
    let package = cli_source(agent_id)
        .and_then(|s| s.npm_package)
        .ok_or_else(|| format!("{agent_id} is not installed through npm; use its own installer"))?;
    let npm = if cfg!(windows) { "npm.cmd" } else { "npm" };
    let mut command = Command::new(npm);
    command
        .args(["install", "-g", &format!("{package}@latest")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let output =
        command.output().map_err(|e| format!("could not run npm (is Node.js installed?): {e}"))?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let tail: Vec<&str> = stderr.lines().rev().take(6).collect();
    Err(tail.into_iter().rev().collect::<Vec<_>>().join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_read_from_cli_output() {
        assert_eq!(parse_version("2.1.331 (Claude Code)"), Some(vec![2, 1, 331]));
        assert_eq!(parse_version("codex-cli 0.172.0"), Some(vec![0, 172, 0]));
        assert_eq!(parse_version("v1.4"), Some(vec![1, 4]));
        assert_eq!(parse_version("no version here"), None);
    }

    #[test]
    fn versions_compare_numerically() {
        assert_eq!(compare_versions("2.1.331 (Claude Code)", "2.1.340"), Some(Ordering::Less));
        assert_eq!(compare_versions("codex-cli 0.172.0", "0.172.0"), Some(Ordering::Equal));
        assert_eq!(compare_versions("0.10.0", "0.9.9"), Some(Ordering::Greater));
        assert_eq!(compare_versions("1.2", "1.2.0"), Some(Ordering::Equal));
        assert_eq!(compare_versions("dev build", "1.0.0"), None);
    }

    #[test]
    fn untracked_clis_are_not_checked() {
        assert_eq!(check_update("grok", "1.0.0"), UpdateStatus::NotTracked);
        assert_eq!(check_update("demo", "1.0.0"), UpdateStatus::NotTracked);
        assert!(cli_source("antigravity").is_some_and(|s| s.npm_package.is_none()));
    }

    #[test]
    #[ignore = "network: asks the npm registry"]
    fn live_latest_version_of_codex() {
        let version = latest_npm_version("@openai/codex").unwrap();
        assert!(parse_version(&version).is_some(), "{version}");
    }
}
