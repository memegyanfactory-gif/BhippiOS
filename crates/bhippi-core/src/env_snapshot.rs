//! The environment snapshot a new session starts with (harness plan H4.7):
//! what kind of project this is, how it is built and tested, which of its
//! toolchains are installed, and its git branch with the number of changed
//! files. It opens the first message of a new session (never the system
//! prompt, which stays the same for the prompt cache) and is short. The
//! project part is cached per folder and worked out again only when one of
//! its build files changes; the git part is read at each new session.
//! What is open in Bhippi is the awareness line (`chats_suffix`), which
//! the same first message already ends with.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::SystemTime;

/// Files whose presence or change decides the project part.
const MARKERS: [&str; 14] = [
    "Cargo.toml",
    "package.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "game.json",
    "pubspec.yaml",
    "build.gradle",
    "build.gradle.kts",
    "pyproject.toml",
    "requirements.txt",
    "go.mod",
    "Makefile",
    "CMakeLists.txt",
    "AGENTS.md",
];

type Cache = HashMap<PathBuf, (Vec<Option<SystemTime>>, Option<String>)>;

fn cache() -> &'static Mutex<Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE.get_or_init(Mutex::default)
}

/// The snapshot block for a new session in `dir`; `None` when there is
/// nothing worth saying. `git` adds the branch and changed files (Claude
/// Code says those itself).
pub fn block(dir: &Path, git: bool) -> Option<String> {
    let mut lines: Vec<String> = project_lines(dir).into_iter().collect();
    if git && let Ok(Some(branch)) = bhippi_git::current_branch(dir) {
        let changed = bhippi_git::uncommitted_count(dir).unwrap_or(0);
        lines.push(format!("Git: branch {branch}, {changed} changed files"));
    }
    (!lines.is_empty())
        .then(|| format!("<bhippi-environment>\n{}\n</bhippi-environment>", lines.join("\n")))
}

/// The cached project part.
fn project_lines(dir: &Path) -> Option<String> {
    let stamp: Vec<Option<SystemTime>> = MARKERS
        .iter()
        .map(|m| std::fs::metadata(dir.join(m)).and_then(|m| m.modified()).ok())
        .collect();
    let mut cache = cache().lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((seen, text)) = cache.get(dir)
        && *seen == stamp
    {
        return text.clone();
    }
    let text = describe(dir);
    cache.insert(dir.to_path_buf(), (stamp, text.clone()));
    text
}

/// Project kinds, build and test commands and toolchains, worked out from
/// the folder's files.
fn describe(dir: &Path) -> Option<String> {
    let has = |f: &str| dir.join(f).is_file();
    let mut kinds = Vec::new();
    let mut commands = Vec::new();
    let mut tools: Vec<&str> = Vec::new();
    if has("Cargo.toml") {
        let workspace = std::fs::read_to_string(dir.join("Cargo.toml"))
            .is_ok_and(|t| t.contains("[workspace]"));
        kinds.push(if workspace { "Rust workspace" } else { "Rust" });
        commands.push(if workspace { "cargo test --workspace" } else { "cargo test" }.to_string());
        commands.push("cargo clippy --all-targets".into());
        tools.extend(["cargo", "rustc"]);
    }
    if has("package.json") {
        kinds.push("Node/web");
        let runner = if has("pnpm-lock.yaml") {
            "pnpm"
        } else if has("yarn.lock") {
            "yarn"
        } else {
            "npm"
        };
        let scripts = std::fs::read_to_string(dir.join("package.json"))
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .and_then(|v| v.get("scripts").cloned());
        for script in ["build", "test", "lint", "dev"] {
            if scripts.as_ref().is_some_and(|s| s.get(script).is_some()) {
                commands.push(format!("{runner} run {script}"));
            }
        }
        tools.extend(["node", runner]);
    }
    if has("game.json") {
        kinds.push("Bhippi game");
        commands.push("game_test (Bhippi tool)".into());
    }
    if has("pubspec.yaml") {
        kinds.push("Flutter");
        commands.push("flutter test".into());
        tools.push("flutter");
    } else if has("build.gradle") || has("build.gradle.kts") {
        kinds.push("Android/Gradle");
        commands.push(
            if has("gradlew") || has("gradlew.bat") { "gradlew test" } else { "gradle test" }
                .into(),
        );
        tools.push("java");
    }
    if has("pyproject.toml") || has("requirements.txt") {
        kinds.push("Python");
        commands.push("pytest".into());
        tools.push("python");
    }
    if has("go.mod") {
        kinds.push("Go");
        commands.push("go test ./...".into());
        tools.push("go");
    }
    if has("CMakeLists.txt") {
        kinds.push("C/C++ (CMake)");
        tools.push("cmake");
    }
    if has("Makefile") {
        commands.push("make".into());
    }
    if kinds.is_empty() && commands.is_empty() {
        return None;
    }
    let mut lines = Vec::new();
    if !kinds.is_empty() {
        lines.push(format!("Project: {}", kinds.join(", ")));
    }
    if !commands.is_empty() {
        lines.push(format!("Build/test: {}", commands.join("; ")));
    }
    let (found, missing): (Vec<&str>, Vec<&str>) = tools.iter().partition(|t| on_path(t));
    if !found.is_empty() {
        lines.push(format!("Installed: {}", found.join(", ")));
    }
    if !missing.is_empty() {
        lines.push(format!("Not found on PATH: {}", missing.join(", ")));
    }
    if has("AGENTS.md") || has("CLAUDE.md") {
        lines.push("Project rules: AGENTS.md / CLAUDE.md".into());
    }
    Some(lines.join("\n"))
}

/// Whether a program of this name is on `PATH` (no process is started).
fn on_path(name: &str) -> bool {
    let exts: &[&str] = if cfg!(windows) { &["exe", "cmd", "bat"] } else { &[""] };
    std::env::var_os("PATH").is_some_and(|paths| {
        std::env::split_paths(&paths).any(|dir| {
            exts.iter().any(|ext| {
                let file =
                    if ext.is_empty() { dir.join(name) } else { dir.join(format!("{name}.{ext}")) };
                file.is_file()
            })
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rust_project_gets_its_kind_and_commands_cached_until_a_build_file_changes() {
        let dir =
            std::env::temp_dir().join(format!("bhippi-env-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(block(&dir, false), None, "an empty folder says nothing");
        std::fs::write(dir.join("Cargo.toml"), "[workspace]\nmembers = []\n").unwrap();
        let text = block(&dir, false).unwrap();
        assert!(text.starts_with("<bhippi-environment>"), "{text}");
        assert!(text.contains("Project: Rust workspace"), "{text}");
        assert!(text.contains("cargo test --workspace"), "{text}");
        assert!(text.len() < 600, "short: {}", text.len());
        // A new build file is noticed.
        std::fs::write(dir.join("package.json"), r#"{"scripts":{"test":"vitest"}}"#).unwrap();
        let text = block(&dir, false).unwrap();
        assert!(text.contains("Node/web") && text.contains("npm run test"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
