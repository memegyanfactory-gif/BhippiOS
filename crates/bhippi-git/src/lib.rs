//! Git operations for Bhippi OS: repository checks and per-chat worktrees.
//!
//! Every operation shells out to the `git` on `PATH` (no libgit2), with
//! `-C <dir>`, no pager, no terminal prompts, and, on Windows, no console
//! window. All functions block while git runs; call them off the UI thread.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error("could not run git: {0}")]
    Spawn(#[source] std::io::Error),
    #[error("could not prepare {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// Git ran and failed. `stderr` is git's own explanation.
    #[error("git {args} failed: {stderr}")]
    Failed { args: String, code: Option<i32>, stderr: String },
    #[error("{} is not inside a git repository", .0.display())]
    NotARepo(PathBuf),
    #[error("the repository has no commits yet; make a first commit before creating a worktree")]
    NoCommits,
    #[error("{} already exists", .0.display())]
    PathExists(PathBuf),
    #[error("a branch named {0} already exists")]
    BranchExists(String),
    #[error("{0} is not a valid branch name")]
    InvalidBranch(String),
}

pub type Result<T> = std::result::Result<T, GitError>;

/// What a finished git command left behind.
struct Output {
    ok: bool,
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

/// Runs `git -C <dir> <args>` and returns what it printed, whether or not it succeeded.
fn run<I, S>(dir: &Path, args: I) -> Result<(Output, String)>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    run_with_env(dir, args, &[])
}

/// [`run`] with extra environment variables (never shown in errors).
fn run_with_env<I, S>(dir: &Path, args: I, env: &[(String, String)]) -> Result<(Output, String)>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let args: Vec<_> = args.into_iter().map(|a| a.as_ref().to_os_string()).collect();
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(dir)
        .arg("--no-pager")
        .args(&args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        // Stable, English messages: they are shown to the user and sometimes inspected.
        .env("LC_ALL", "C")
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd.output().map_err(GitError::Spawn)?;
    let shown = args.iter().map(|a| a.to_string_lossy()).collect::<Vec<_>>().join(" ");
    Ok((
        Output {
            ok: out.status.success(),
            code: out.status.code(),
            stdout: String::from_utf8_lossy(&out.stdout).trim_end().to_string(),
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        },
        shown,
    ))
}

/// Like [`run`], but a failing command is an error carrying git's stderr.
fn git<I, S>(dir: &Path, args: I) -> Result<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let (out, shown) = run(dir, args)?;
    if out.ok {
        Ok(out.stdout)
    } else if out.stderr.contains("not a git repository") {
        Err(GitError::NotARepo(dir.to_path_buf()))
    } else {
        Err(GitError::Failed { args: shown, code: out.code, stderr: out.stderr })
    }
}

/// Git prints forward slashes on every platform.
fn native_path(git_path: &str) -> PathBuf {
    if cfg!(windows) { PathBuf::from(git_path.replace('/', "\\")) } else { PathBuf::from(git_path) }
}

/// Whether `path` is inside a git work tree. Missing folders and a missing git are `false`.
pub fn is_repo(path: &Path) -> bool {
    matches!(run(path, ["rev-parse", "--is-inside-work-tree"]), Ok((out, _)) if out.ok && out.stdout == "true")
}

/// The top folder of the work tree that contains `path` (for a linked worktree, that worktree).
pub fn repo_root(path: &Path) -> Result<PathBuf> {
    let top = git(path, ["rev-parse", "--show-toplevel"])?;
    if top.is_empty() {
        // Inside `.git` itself, or a bare repository: there is no work tree.
        return Err(GitError::NotARepo(path.to_path_buf()));
    }
    Ok(native_path(&top))
}

/// Where `path` sits inside its work tree, e.g. `packages/web` (empty at the top).
pub fn path_in_repo(path: &Path) -> Result<PathBuf> {
    let prefix = git(path, ["rev-parse", "--show-prefix"])?;
    Ok(native_path(prefix.trim_end_matches('/')))
}

/// Whether the repository has at least one commit.
pub fn has_commits(repo: &Path) -> Result<bool> {
    let (out, shown) = run(repo, ["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])?;
    match out.code {
        Some(0) => Ok(true),
        // `--quiet` turns "no such ref" into a silent exit code 1.
        Some(1) if out.stderr.is_empty() => Ok(false),
        _ if out.stderr.contains("not a git repository") => {
            Err(GitError::NotARepo(repo.to_path_buf()))
        }
        _ => Err(GitError::Failed { args: shown, code: out.code, stderr: out.stderr }),
    }
}

/// Renames the branch checked out in `worktree` to `new` (`git branch -m`).
pub fn rename_current_branch(worktree: &Path, new: &str) -> Result<()> {
    git(worktree, ["branch", "-m", new]).map(|_| ())
}

/// Whether a local branch with this exact name exists.
pub fn branch_exists(repo: &Path, branch: &str) -> Result<bool> {
    let full = format!("refs/heads/{branch}");
    let (out, shown) = run(repo, ["show-ref", "--verify", "--quiet", full.as_str()])?;
    match out.code {
        Some(0) => Ok(true),
        Some(1) if out.stderr.is_empty() => Ok(false),
        _ if out.stderr.contains("not a git repository") => {
            Err(GitError::NotARepo(repo.to_path_buf()))
        }
        _ => Err(GitError::Failed { args: shown, code: out.code, stderr: out.stderr }),
    }
}

/// Creates `worktree_path` checked out on a new branch `branch`, starting at
/// `base` (any commit-ish) or, by default, the repository's `HEAD`.
///
/// Never overwrites anything: an existing path or branch is an error, and so is
/// a repository without commits (git has nothing to check out).
pub fn create_worktree(
    repo: &Path,
    worktree_path: &Path,
    branch: &str,
    base: Option<&str>,
) -> Result<()> {
    if worktree_path.exists() {
        return Err(GitError::PathExists(worktree_path.to_path_buf()));
    }
    if !has_commits(repo)? {
        return Err(GitError::NoCommits);
    }
    let (check, _) = run(repo, ["check-ref-format", "--branch", branch])?;
    if !check.ok || branch.starts_with('-') {
        return Err(GitError::InvalidBranch(branch.to_string()));
    }
    if branch_exists(repo, branch)? {
        return Err(GitError::BranchExists(branch.to_string()));
    }
    if let Some(parent) = worktree_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|source| GitError::Io { path: parent.to_path_buf(), source })?;
    }

    let mut args: Vec<&OsStr> = vec![
        OsStr::new("worktree"),
        OsStr::new("add"),
        OsStr::new("-b"),
        OsStr::new(branch),
        OsStr::new("--"),
        worktree_path.as_os_str(),
    ];
    if let Some(base) = base {
        args.push(OsStr::new(base));
    }
    git(repo, args).map(drop)
}

/// Removes a linked worktree. Git refuses when it holds uncommitted or
/// untracked changes, unless `force`. The branch is kept.
pub fn remove_worktree(repo: &Path, worktree_path: &Path, force: bool) -> Result<()> {
    let mut args: Vec<&OsStr> = vec![OsStr::new("worktree"), OsStr::new("remove")];
    if force {
        args.push(OsStr::new("--force"));
    }
    args.push(OsStr::new("--"));
    args.push(worktree_path.as_os_str());
    git(repo, args).map(drop)
}

/// Deletes a local branch, even when it holds commits no other branch has
/// (`git branch -D`). Refuses names that look like options.
pub fn delete_branch(repo: &Path, branch: &str) -> Result<()> {
    if branch.is_empty() || branch.starts_with('-') {
        return Err(GitError::InvalidBranch(branch.to_string()));
    }
    git(repo, ["branch", "-D", branch]).map(drop)
}

/// Deletes a local branch only when its commits are on another branch too
/// (`git branch -d`).
pub fn delete_merged_branch(repo: &Path, branch: &str) -> Result<()> {
    if branch.is_empty() || branch.starts_with('-') {
        return Err(GitError::InvalidBranch(branch.to_string()));
    }
    git(repo, ["branch", "-d", branch]).map(drop)
}

/// Forgets worktrees whose folders were deleted outside git.
pub fn prune_worktrees(repo: &Path) -> Result<()> {
    git(repo, ["worktree", "prune"]).map(drop)
}

/// The newest commit at `HEAD`: (Unix seconds it was made, subject line).
/// `None` in a repository without commits.
pub fn last_commit(path: &Path) -> Result<Option<(i64, String)>> {
    let (out, shown) = run(path, ["log", "-1", "--format=%ct%x09%s"])?;
    if !out.ok {
        if out.stderr.contains("does not have any commits") {
            return Ok(None);
        }
        return Err(GitError::Failed { args: shown, code: out.code, stderr: out.stderr });
    }
    Ok(out
        .stdout
        .trim()
        .split_once('\t')
        .and_then(|(time, subject)| Some((time.parse().ok()?, subject.trim().to_string()))))
}

/// How many files in the work tree at `path` are changed, staged or untracked.
pub fn uncommitted_count(path: &Path) -> Result<usize> {
    Ok(git(path, ["status", "--porcelain", "--untracked-files=normal"])?
        .lines()
        .filter(|l| !l.trim().is_empty())
        .count())
}

/// Whether the work tree at `path` has staged, unstaged or untracked changes.
pub fn has_uncommitted_changes(path: &Path) -> Result<bool> {
    Ok(!git(path, ["status", "--porcelain", "--untracked-files=normal"])?.is_empty())
}

/// The checked-out branch, or `None` when `HEAD` is detached. A repository
/// without commits still reports the branch its first commit will create.
pub fn current_branch(path: &Path) -> Result<Option<String>> {
    let (out, shown) = run(path, ["symbolic-ref", "--quiet", "--short", "HEAD"])?;
    match out.code {
        Some(0) => Ok(Some(out.stdout)),
        Some(1) if out.stderr.is_empty() => Ok(None),
        _ if out.stderr.contains("not a git repository") => {
            Err(GitError::NotARepo(path.to_path_buf()))
        }
        _ => Err(GitError::Failed { args: shown, code: out.code, stderr: out.stderr }),
    }
}

pub mod merge;
pub mod remote;

mod worktrees;
pub use worktrees::{
    WorktreeEntry, WorktreeState, add_worktree_for_branch, branch_checked_out_elsewhere,
    force_remove_worktree, list_worktrees, parse_worktree_list, remove_dir_robust, same_path,
    worktree_state,
};

mod changes;
pub use changes::{
    Change, FileChange, changed_files, file_diff, full_file_diff, full_file_diff_in,
    full_file_diffs, head_commit, list_files, revert_file,
};

#[cfg(test)]
mod tests;
