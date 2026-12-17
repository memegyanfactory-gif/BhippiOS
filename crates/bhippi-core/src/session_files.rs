//! The files Claude Code and Codex keep about one conversation, found by its
//! session id, so deleting a chat deletes them too.
//!
//! Only files and folders named after the session are touched. Sign-ins,
//! settings, memories and every other conversation stay. Codex also keeps a
//! line about each session in its own databases; those are left to Codex.

use std::path::{Path, PathBuf};

/// Claude Code's folders that hold one entry per session (seen in 2.1.348).
const CLAUDE_PER_SESSION: [&str; 4] = ["file-history", "session-env", "tasks", "todos"];
/// Codex's folders of `rollout-<time>-<session id>.jsonl` files (0.177.4).
const CODEX_ROLLOUTS: [&str; 2] = ["sessions", "archived_sessions"];

/// Everything `homes` hold about these sessions. An id that is not a plain
/// session id (letters, digits and dashes, 16 or more) is skipped, so it can
/// never name some other file.
pub fn session_paths(homes: &[PathBuf], ids: &[String]) -> Vec<PathBuf> {
    let ids: Vec<&str> = ids.iter().map(String::as_str).filter(|id| is_session_id(id)).collect();
    let mut found = Vec::new();
    if ids.is_empty() {
        return found;
    }
    for home in homes {
        for project in entries(&home.join("projects")) {
            for id in &ids {
                found.extend(existing(project.join(format!("{id}.jsonl"))));
                found.extend(existing(project.join(id)));
            }
        }
        for folder in CLAUDE_PER_SESSION {
            found.extend(ids.iter().filter_map(|id| existing(home.join(folder).join(id))));
        }
        for folder in CODEX_ROLLOUTS {
            rollouts(&home.join(folder), &ids, 4, &mut found);
        }
    }
    found
}

fn is_session_id(id: &str) -> bool {
    id.len() >= 16 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn existing(path: PathBuf) -> Option<PathBuf> {
    path.symlink_metadata().is_ok().then_some(path)
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default()
}

/// `sessions/<year>/<month>/<day>/rollout-…-<id>.jsonl`.
fn rollouts(dir: &Path, ids: &[&str], depth: usize, found: &mut Vec<PathBuf>) {
    for path in entries(dir) {
        if path.is_dir() {
            if depth > 0 {
                rollouts(&path, ids, depth - 1, found);
            }
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
        let ours = name.starts_with("rollout-")
            && ids.iter().any(|id| {
                name.strip_suffix(".jsonl")
                    .and_then(|n| n.strip_suffix(id))
                    .is_some_and(|n| n.ends_with('-'))
            });
        if ours {
            found.push(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OURS: &str = "267c279e-b095-4173-988a-85ebfbce11cd";
    const OTHER: &str = "01a26713-3991-7b73-a966-1b0350f13e68";

    #[test]
    fn only_the_files_of_that_session_are_found() {
        let home = std::env::temp_dir().join(format!("bhippi-sessions-{}", uuid::Uuid::new_v4()));
        let write = |path: &str| {
            let path = home.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "x").unwrap();
        };
        for id in [OURS, OTHER] {
            write(&format!("projects/D--Work/{id}.jsonl"));
            write(&format!("projects/D--Work/{id}/tool-results/a.txt"));
            write(&format!("file-history/{id}/v1"));
            write(&format!("sessions/2026/12/12/rollout-2026-12-12T03-17-23-{id}.jsonl"));
        }
        write("projects/D--Work/memory/MEMORY.md");
        write("auth.json");

        let mut found: Vec<String> = session_paths(std::slice::from_ref(&home), &[OURS.into()])
            .iter()
            .map(|p| p.strip_prefix(&home).unwrap().to_string_lossy().replace('\\', "/"))
            .collect();
        found.sort();
        assert_eq!(
            found,
            [
                format!("file-history/{OURS}"),
                format!("projects/D--Work/{OURS}"),
                format!("projects/D--Work/{OURS}.jsonl"),
                format!("sessions/2026/12/12/rollout-2026-12-12T03-17-23-{OURS}.jsonl"),
            ]
        );
        for odd in ["", "..", "memory", "../../../../../../x", "85ebfbce11cd"] {
            assert!(
                session_paths(std::slice::from_ref(&home), &[odd.to_string()]).is_empty(),
                "{odd:?}"
            );
        }
        let _ = std::fs::remove_dir_all(&home);
    }
}
