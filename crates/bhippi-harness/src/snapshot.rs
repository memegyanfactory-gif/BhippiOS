//! The environment snapshot a candidate can put before the first message
//! (`env_snapshot`, the Meta-Harness finding; harness plan H4.7): what kind
//! of project this is, its files, how to build and test it, and git state.
//! Short and deterministic: the same folder gives the same text.

use std::path::Path;
use std::process::Command;

/// At most this many files are listed.
const MAX_FILES: usize = 40;

pub fn snapshot(dir: &Path) -> String {
    let files: Vec<String> = crate::check::file_hashes(dir).into_keys().collect();
    let has = |name: &str| files.iter().any(|f| f == name);
    let mut kinds = Vec::new();
    let mut commands = Vec::new();
    if has("Cargo.toml") {
        kinds.push("Rust (Cargo)");
        commands.push("build: `cargo build`; test: `cargo test`; lint: `cargo clippy`");
    }
    if has("package.json") {
        kinds.push("Node");
        commands.push("install: `npm install`; test: `npm test`");
    }
    if has("game.json") {
        kinds.push("Bhippi game");
    }
    if files.iter().any(|f| f.ends_with(".md")) && kinds.is_empty() {
        kinds.push("documents");
    }
    let mut out = String::from("<environment>\n");
    out.push_str(&format!(
        "OS: {}; shell commands run in {}.\n",
        std::env::consts::OS,
        if cfg!(windows) { "PowerShell or Git Bash" } else { "sh" }
    ));
    if !kinds.is_empty() {
        out.push_str(&format!("Project: {}.\n", kinds.join(", ")));
    }
    for c in commands {
        out.push_str(&format!("Commands: {c}.\n"));
    }
    if let Some(branch) = git(dir, &["rev-parse", "--abbrev-ref", "HEAD"]) {
        let dirty = git(dir, &["status", "--porcelain"]).map(|s| s.lines().count()).unwrap_or(0);
        out.push_str(&format!("Git: branch {branch}, {dirty} changed files.\n"));
    }
    out.push_str(&format!("Files ({}):\n", files.len()));
    for f in files.iter().take(MAX_FILES) {
        let size = std::fs::metadata(dir.join(f)).map(|m| m.len()).unwrap_or(0);
        out.push_str(&format!("- {f} ({size} bytes)\n"));
    }
    if files.len() > MAX_FILES {
        out.push_str(&format!("- … {} more\n", files.len() - MAX_FILES));
    }
    out.push_str("</environment>\n\n");
    out
}

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).current_dir(dir).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_rust_folder_is_described() {
        let dir = std::env::temp_dir().join(format!("bhippi-harness-snap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("Cargo.toml"), "[package]").unwrap();
        std::fs::write(dir.join("src/lib.rs"), "").unwrap();
        let text = super::snapshot(&dir);
        assert!(text.contains("Rust (Cargo)"));
        assert!(text.contains("- src/lib.rs (0 bytes)"));
        assert_eq!(text, super::snapshot(&dir));
    }
}
