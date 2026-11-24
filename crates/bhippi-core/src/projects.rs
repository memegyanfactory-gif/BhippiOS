//! New project folders: `<projects root>\<name>`, made a git repository at once.

use std::path::{Path, PathBuf};

/// A folder made by [`create_project_folder`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatedFolder {
    pub path: PathBuf,
    /// `git init` succeeded (the folder is kept either way).
    pub git: bool,
}

/// Why a project name is refused, or `None` when it is fine.
pub fn invalid_project_name(name: &str) -> Option<String> {
    let name = name.trim();
    if name.is_empty() {
        return Some("Give the project a name.".into());
    }
    if name.chars().any(|c| matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'))
        || name.ends_with('.')
        || name == ".."
    {
        return Some("A project name cannot contain < > : \" / \\ | ? * or end with a dot.".into());
    }
    None
}

/// Creates `<root>\<name>` (which must not exist yet) and runs `git init` in
/// it, so parallel chats can get their own worktrees from the start.
pub fn create_project_folder(root: &Path, name: &str) -> Result<CreatedFolder, String> {
    if let Some(problem) = invalid_project_name(name) {
        return Err(problem);
    }
    let path = root.join(name.trim());
    if path.exists() {
        return Err(format!("{} already exists. Add it as a project instead.", path.display()));
    }
    std::fs::create_dir_all(&path)
        .map_err(|e| format!("Could not create {}: {e}", path.display()))?;
    let git = std::process::Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(&path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    Ok(CreatedFolder { path, git })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_checked() {
        assert!(invalid_project_name("Invoice Tracker").is_none());
        for bad in ["", "  ", "a:b", "a/b", "x.", "..", "what?"] {
            assert!(invalid_project_name(bad).is_some(), "{bad:?}");
        }
    }

    #[test]
    fn creates_a_repository_once() {
        let root =
            std::env::temp_dir().join(format!("bhippi-projects-{}", uuid::Uuid::new_v4().simple()));
        let made = create_project_folder(&root, " Fresh ").unwrap();
        assert_eq!(made.path, root.join("Fresh"));
        assert!(made.path.is_dir());
        if made.git {
            assert!(made.path.join(".git").exists());
        }
        assert!(create_project_folder(&root, "Fresh").unwrap_err().contains("already exists"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
