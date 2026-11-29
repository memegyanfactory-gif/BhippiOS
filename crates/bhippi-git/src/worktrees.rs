//! Listing linked worktrees, telling a healthy one from a broken one, and
//! removing a worktree even when git itself no longer accepts it (its `.git`
//! file is gone, its registration is stale, it is locked, or its folder holds
//! read-only files or paths longer than Windows' old 260-character limit).

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use super::{GitError, Result, git, native_path, run};

/// One entry of `git worktree list --porcelain`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeEntry {
    pub path: PathBuf,
    /// The checked-out branch (`feature/x`), `None` when detached or bare.
    pub branch: Option<String>,
    /// The repository's main work tree (always listed first).
    pub main: bool,
    pub bare: bool,
    /// `Some(reason)` when locked (the reason may be empty).
    pub locked: Option<String>,
    /// Git would prune it (its folder or `.git` file is gone).
    pub prunable: bool,
}

/// Parses `git worktree list --porcelain`.
pub fn parse_worktree_list(text: &str) -> Vec<WorktreeEntry> {
    let mut out: Vec<WorktreeEntry> = Vec::new();
    for line in text.lines() {
        if let Some(path) = line.strip_prefix("worktree ") {
            let main = out.is_empty();
            out.push(WorktreeEntry {
                path: native_path(path),
                branch: None,
                main,
                bare: false,
                locked: None,
                prunable: false,
            });
            continue;
        }
        let Some(entry) = out.last_mut() else { continue };
        if let Some(branch) = line.strip_prefix("branch ") {
            entry.branch = Some(branch.strip_prefix("refs/heads/").unwrap_or(branch).to_string());
        } else if line == "bare" {
            entry.bare = true;
        } else if line == "locked" {
            entry.locked = Some(String::new());
        } else if let Some(reason) = line.strip_prefix("locked ") {
            entry.locked = Some(reason.to_string());
        } else if line == "prunable" || line.starts_with("prunable ") {
            entry.prunable = true;
        }
    }
    out
}

/// Every work tree of the repository at `repo`, the main one first.
pub fn list_worktrees(repo: &Path) -> Result<Vec<WorktreeEntry>> {
    Ok(parse_worktree_list(&git(repo, ["worktree", "list", "--porcelain"])?))
}

/// Whether two paths name the same folder: the same file when both exist,
/// else the same text ignoring slash direction, a trailing separator and, on
/// Windows, letter case.
pub fn same_path(a: &Path, b: &Path) -> bool {
    if let (Ok(x), Ok(y)) = (a.canonicalize(), b.canonicalize()) {
        return x == y;
    }
    fn norm(p: &Path) -> String {
        let s = p.to_string_lossy().replace('/', "\\");
        let s = s.strip_prefix(r"\\?\").unwrap_or(&s).trim_end_matches('\\').to_string();
        if cfg!(windows) { s.to_lowercase() } else { s }
    }
    norm(a) == norm(b)
}

/// Where a recorded worktree stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorktreeState {
    /// A linked worktree git knows, with its `.git` file in place.
    Healthy { locked: Option<String> },
    /// The folder is gone (deleted or moved outside git).
    FolderMissing,
    /// The folder is there but is no longer a valid worktree: its `.git` file
    /// is missing or points nowhere, or git does not list it any more. Git
    /// cannot tell what in it is uncommitted.
    Broken { reason: String },
}

/// The `gitdir:` a linked worktree's `.git` file points to, if it is a file.
fn gitdir_of(path: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(path.join(".git")).ok()?;
    let dir = text.lines().find_map(|l| l.strip_prefix("gitdir:"))?.trim();
    let dir = native_path(dir);
    Some(if dir.is_absolute() { dir } else { path.join(dir) })
}

/// Checks the worktree at `path` of the repository at `repo`.
pub fn worktree_state(repo: &Path, path: &Path) -> Result<WorktreeState> {
    if !path.exists() {
        return Ok(WorktreeState::FolderMissing);
    }
    let dot_git = path.join(".git");
    if !dot_git.exists() {
        return Ok(WorktreeState::Broken { reason: "its .git file is missing".into() });
    }
    if dot_git.is_dir() {
        return Ok(WorktreeState::Broken {
            reason: "it is a separate repository, not a worktree".into(),
        });
    }
    match gitdir_of(path) {
        Some(dir) if dir.exists() => {}
        _ => {
            return Ok(WorktreeState::Broken {
                reason: "its .git file points to a registration that no longer exists".into(),
            });
        }
    }
    let listed = list_worktrees(repo)?;
    match listed.iter().find(|w| !w.main && same_path(&w.path, path)) {
        Some(w) if !w.prunable => Ok(WorktreeState::Healthy { locked: w.locked.clone() }),
        _ => Ok(WorktreeState::Broken { reason: "git no longer lists it as a worktree".into() }),
    }
}

/// The work tree (other than `except`) that has `branch` checked out.
pub fn branch_checked_out_elsewhere(
    repo: &Path,
    branch: &str,
    except: &Path,
) -> Result<Option<PathBuf>> {
    Ok(list_worktrees(repo)?
        .into_iter()
        .find(|w| w.branch.as_deref() == Some(branch) && !same_path(&w.path, except))
        .map(|w| w.path))
}

/// The repository's shared `.git` folder (the main one, also from a linked worktree).
fn common_dir(repo: &Path) -> Result<PathBuf> {
    let dir = native_path(&git(repo, ["rev-parse", "--git-common-dir"])?);
    Ok(if dir.is_absolute() { dir } else { repo.join(dir) })
}

/// Deletes the registration folder (`.git/worktrees/<name>`) whose `gitdir`
/// points into `path`, if any is left. Never touches another worktree's.
fn drop_registration(repo: &Path, path: &Path) -> Result<()> {
    let admin = common_dir(repo)?.join("worktrees");
    let Ok(entries) = std::fs::read_dir(&admin) else { return Ok(()) };
    for entry in entries.flatten() {
        let Ok(text) = std::fs::read_to_string(entry.path().join("gitdir")) else { continue };
        let target = native_path(text.trim());
        let folder = target.parent().unwrap_or(&target);
        if same_path(folder, path) {
            remove_dir_robust(&entry.path())
                .map_err(|source| GitError::Io { path: entry.path(), source })?;
        }
    }
    Ok(())
}

/// Removes the worktree at `path` whatever state it is in: unlocks it, asks
/// git (`worktree remove --force --force`), and when git refuses (the folder
/// is no longer a valid worktree) prunes, drops the stale registration and
/// deletes the folder itself. Everything in the folder is lost, so the caller
/// must have checked for uncommitted work (or been told to discard it). The
/// branch is kept. Refuses a path that holds the repository itself.
pub fn force_remove_worktree(repo: &Path, path: &Path) -> Result<()> {
    if same_path(repo, path) || repo.starts_with(path) {
        return Err(GitError::Failed {
            args: "worktree remove".into(),
            code: None,
            stderr: format!("{} holds the repository itself", path.display()),
        });
    }
    let _ = run(repo, [OsStr::new("worktree"), OsStr::new("unlock"), path.as_os_str()]);
    let (out, _) = run(
        repo,
        [
            OsStr::new("worktree"),
            OsStr::new("remove"),
            OsStr::new("--force"),
            OsStr::new("--force"),
            OsStr::new("--"),
            path.as_os_str(),
        ],
    )?;
    if !out.ok {
        // `validation failed`, `is not a working tree`, a file git could not
        // delete: forget the registration and clear the folder ourselves.
        let _ = run(repo, ["worktree", "prune"]);
        drop_registration(repo, path)?;
    }
    if path.exists() {
        remove_dir_robust(path).map_err(|source| GitError::Io { path: path.into(), source })?;
    }
    let _ = run(repo, ["worktree", "prune"]);
    Ok(())
}

/// Checks out the existing `branch` in a new worktree at `path` (to recreate a
/// chat's worktree whose folder was deleted). The branch must not be checked
/// out anywhere else.
pub fn add_worktree_for_branch(repo: &Path, path: &Path, branch: &str) -> Result<()> {
    if path.exists() {
        return Err(GitError::PathExists(path.to_path_buf()));
    }
    if branch.starts_with('-') {
        return Err(GitError::InvalidBranch(branch.to_string()));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|source| GitError::Io { path: parent.to_path_buf(), source })?;
    }
    let _ = run(repo, ["worktree", "prune"]);
    git(
        repo,
        [
            OsStr::new("worktree"),
            OsStr::new("add"),
            OsStr::new("--"),
            path.as_os_str(),
            branch.as_ref(),
        ],
    )
    .map(drop)
}

/// Deletes a folder and everything in it, clearing read-only attributes first
/// and without following links out of it. Paths longer than 260 characters
/// work (the standard library uses `\\?\` paths for them on Windows).
pub fn remove_dir_robust(path: &Path) -> std::io::Result<()> {
    fn clear_read_only(path: &Path) {
        let Ok(meta) = std::fs::symlink_metadata(path) else { return };
        if meta.file_type().is_symlink() {
            return;
        }
        let mut perms = meta.permissions();
        if perms.readonly() {
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(false);
            let _ = std::fs::set_permissions(path, perms);
        }
        if meta.is_dir()
            && let Ok(entries) = std::fs::read_dir(path)
        {
            for entry in entries.flatten() {
                clear_read_only(&entry.path());
            }
        }
    }
    match std::fs::symlink_metadata(path) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err),
        Ok(_) => {}
    }
    clear_read_only(path);
    match std::fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => {
            // A file a scanner had open a moment ago: try once more.
            std::thread::sleep(std::time::Duration::from_millis(150));
            clear_read_only(path);
            std::fs::remove_dir_all(path)
        }
    }
}
