//! Which agent CLIs have a newer published version, and updating them.
//!
//! Only CLIs published on npm can be checked here: the registry says what the
//! latest version is. CLIs installed by their vendor's own script (Antigravity,
//! Grok Build, Kimi Code) get a link to their install page instead.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};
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
    /// The CLI runs as one native program (no script files read while it
    /// runs), so it can be updated under a working chat: the running copy
    /// is moved aside first and keeps going, new sessions get the new one.
    pub runs_as_one_program: bool,
}

/// The CLIs Bhippi knows. Sources: the vendors' install docs (see docs/cli-spike.md).
pub const CLI_SOURCES: &[CliSource] = &[
    CliSource {
        agent_id: "claude",
        npm_package: Some("@anthropic-ai/claude-code"),
        install_page: "https://code.claude.com/docs/en/setup",
        // Checked 2026-12-22 on 2.1.353: the package's `bin` is the native
        // `bin/claude.exe` (hard-linked to its platform package's copy).
        runs_as_one_program: true,
    },
    CliSource {
        agent_id: "codex",
        npm_package: Some("@openai/codex"),
        install_page: "https://github.com/openai/codex",
        runs_as_one_program: false,
    },
    CliSource {
        agent_id: "opencode",
        npm_package: Some("@opencode/cli"),
        install_page: "https://opencode.ai/docs/",
        runs_as_one_program: false,
    },
    CliSource {
        agent_id: "gemini",
        npm_package: Some("@google/gemini-cli"),
        install_page: "https://github.com/google-gemini/gemini-cli",
        runs_as_one_program: false,
    },
    CliSource {
        agent_id: "antigravity",
        npm_package: None,
        install_page: "https://antigravity.google/docs/getting-started",
        runs_as_one_program: false,
    },
    CliSource {
        agent_id: "grok",
        npm_package: None,
        install_page: "https://docs.x.ai/build/overview",
        runs_as_one_program: false,
    },
    CliSource {
        agent_id: "kimi",
        npm_package: None,
        install_page: "https://github.com/MoonshotAI/kimi-code",
        runs_as_one_program: false,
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

/// Where programs moved out of an npm package's folder wait until nothing
/// runs them any more, next to npm's global `node_modules` (same drive, so
/// moving is a rename).
const MOVED_ASIDE_DIR: &str = ".bhippi-old-programs";

fn npm_command(args: &[&str]) -> Command {
    let npm = if cfg!(windows) { "npm.cmd" } else { "npm" };
    let mut command = Command::new(npm);
    command.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// npm's global `node_modules` folder (`npm root -g`).
fn npm_global_root() -> Option<PathBuf> {
    let output = npm_command(&["root", "-g"]).output().ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let root = PathBuf::from(text.trim());
    (output.status.success() && root.is_dir()).then_some(root)
}

/// Whether a file is a program or library Windows keeps locked while it runs.
fn is_program_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["exe", "dll", "node"].contains(&e.to_ascii_lowercase().as_str()))
}

/// Moves every program file under `package_dir` into `aside_dir`. Windows
/// will not delete a program that is running (so npm's replacing the
/// package fails while a chat runs it) but it does move one: the running
/// copy keeps going from its new place and npm finds the folder free.
/// Returns the moves made, for [`put_back`]. On an error the moves made so
/// far are put back.
pub fn move_programs_aside(
    package_dir: &Path,
    aside_dir: &Path,
) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    let mut files = Vec::new();
    let mut folders = vec![package_dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => folders.push(path),
                Ok(kind) if kind.is_file() && is_program_file(&path) => files.push(path),
                _ => {}
            }
        }
    }
    if files.is_empty() {
        return Ok(Vec::new());
    }
    std::fs::create_dir_all(aside_dir)
        .map_err(|e| format!("could not make {}: {e}", aside_dir.display()))?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let mut moves = Vec::new();
    for (n, from) in files.into_iter().enumerate() {
        let name = from.file_name().map_or_else(Default::default, |n| n.to_string_lossy());
        let to = aside_dir.join(format!("{stamp}-{n}-{name}"));
        if let Err(e) = std::fs::rename(&from, &to) {
            put_back(&moves);
            return Err(format!("{} is in use and could not be moved: {e}", from.display()));
        }
        moves.push((from, to));
    }
    Ok(moves)
}

/// Undoes [`move_programs_aside`] for every file npm did not put back itself.
pub fn put_back(moves: &[(PathBuf, PathBuf)]) {
    for (from, to) in moves {
        if !from.exists() {
            if let Some(parent) = from.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::rename(to, from);
        }
    }
}

/// Deletes the programs moved aside by earlier updates that nothing runs any
/// more (a running one cannot be deleted and waits for the next time).
pub fn clear_moved_aside(aside_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(aside_dir) else { return };
    for entry in entries.flatten() {
        let _ = std::fs::remove_file(entry.path());
    }
    // Only goes when empty.
    let _ = std::fs::remove_dir(aside_dir);
}

/// Updates an npm-published CLI with `npm install -g <package>@latest`.
/// Blocking for as long as npm takes (often minutes). Returns npm's output tail on failure.
///
/// On Windows the package's programs are moved aside first (see
/// [`move_programs_aside`]), so the update works while chats run the CLI;
/// if npm fails they are put back.
pub fn update_with_npm(agent_id: &str) -> Result<(), String> {
    let package = cli_source(agent_id)
        .and_then(|s| s.npm_package)
        .ok_or_else(|| format!("{agent_id} is not installed through npm; use its own installer"))?;
    let mut moves = Vec::new();
    if cfg!(windows)
        && let Some(root) = npm_global_root()
    {
        let aside = root.parent().unwrap_or(&root).join(MOVED_ASIDE_DIR);
        clear_moved_aside(&aside);
        let package_dir = package.split('/').fold(root.clone(), |dir, part| dir.join(part));
        moves = move_programs_aside(&package_dir, &aside)?;
    }
    let output =
        npm_command(&["install", "-g", &format!("{package}@latest")]).output().map_err(|e| {
            put_back(&moves);
            format!("could not run npm (is Node.js installed?): {e}")
        })?;
    if output.status.success() {
        return Ok(());
    }
    put_back(&moves);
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
    fn programs_are_moved_aside_and_put_back() {
        let base = std::env::temp_dir().join(format!("bhippi-aside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let package = base.join("node_modules").join("@x").join("cli");
        let platform = package.join("node_modules").join("cli-win32");
        std::fs::create_dir_all(package.join("bin")).unwrap();
        std::fs::create_dir_all(&platform).unwrap();
        for file in [package.join("bin/cli.exe"), platform.join("cli.EXE"), package.join("a.js")] {
            std::fs::write(file, b"x").unwrap();
        }
        let aside = base.join(".bhippi-old-programs");
        let moves = move_programs_aside(&package, &aside).unwrap();
        // Both programs moved, the script left where it was.
        assert_eq!(moves.len(), 2);
        assert!(!package.join("bin/cli.exe").exists() && !platform.join("cli.EXE").exists());
        assert!(package.join("a.js").exists());
        assert_eq!(std::fs::read_dir(&aside).unwrap().count(), 2);
        // npm failed and left the folder empty: everything goes back.
        std::fs::remove_dir_all(&package).unwrap();
        put_back(&moves);
        assert!(package.join("bin/cli.exe").exists() && platform.join("cli.EXE").exists());
        clear_moved_aside(&aside);
        assert!(!aside.exists(), "nothing left to keep");
        // A package with no programs moves nothing.
        assert!(move_programs_aside(&package.join("bin/none"), &aside).unwrap().is_empty());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn only_claude_is_updated_under_a_working_chat() {
        let one: Vec<&str> =
            CLI_SOURCES.iter().filter(|s| s.runs_as_one_program).map(|s| s.agent_id).collect();
        assert_eq!(one, ["claude"]);
    }

    #[test]
    #[ignore = "network: asks the npm registry"]
    fn live_latest_version_of_codex() {
        let version = latest_npm_version("@openai/codex").unwrap();
        assert!(parse_version(&version).is_some(), "{version}");
    }
}
