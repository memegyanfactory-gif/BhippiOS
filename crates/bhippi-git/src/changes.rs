//! What changed in a working folder, the diff of one file, and undoing it.

use std::path::{Path, PathBuf};

use crate::{GitError, Result, git, native_path, run};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Added,
    Modified,
    Deleted,
    Renamed,
    /// New and not yet known to git.
    Untracked,
}

impl Change {
    /// One letter for lists, like `git status --short`.
    pub const fn letter(self) -> char {
        match self {
            Self::Added => 'A',
            Self::Modified => 'M',
            Self::Deleted => 'D',
            Self::Renamed => 'R',
            Self::Untracked => 'U',
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    /// Relative to the folder that was asked about, with `/` separators as git prints them.
    pub path: String,
    pub change: Change,
}

impl FileChange {
    pub fn native_path(&self) -> PathBuf {
        native_path(&self.path)
    }
}

/// Every changed file under `dir` (staged or not), including untracked ones,
/// with paths relative to `dir`. Sorted by path.
pub fn changed_files(dir: &Path) -> Result<Vec<FileChange>> {
    let mut files: Vec<FileChange> = status(dir)?.into_iter().map(|(file, _)| file).collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

/// Every changed file under `dir`, a renamed one with its old path.
fn status(dir: &Path) -> Result<Vec<(FileChange, Option<String>)>> {
    // `-z` keeps unusual file names intact; `--relative`-style paths come from running in `dir`.
    let out = git(dir, ["status", "--porcelain=v1", "-z", "--untracked-files=all", "."])?;
    let mut entries = out.split('\0').filter(|e| !e.is_empty());
    let mut files = Vec::new();
    while let Some(entry) = entries.next() {
        let Some((code, path)) = entry.split_at_checked(3) else { continue };
        let code: Vec<char> = code.chars().collect();
        let (index, work) =
            (code.first().copied().unwrap_or(' '), code.get(1).copied().unwrap_or(' '));
        let mut old = None;
        let change = match (index, work) {
            ('?', '?') => Change::Untracked,
            ('R', _) | (_, 'R') => {
                // A rename is followed by its old path.
                old = entries.next().map(str::to_string);
                Change::Renamed
            }
            ('A', _) => Change::Added,
            ('D', _) | (_, 'D') => Change::Deleted,
            _ => Change::Modified,
        };
        files.push((FileChange { path: path.to_string(), change }, old));
    }
    // `git status` paths are relative to the repository root; make them relative to `dir`.
    let prefix = git(dir, ["rev-parse", "--show-prefix"])?;
    for (file, old) in &mut files {
        for path in std::iter::once(&mut file.path).chain(old) {
            if let Some(rest) = path.strip_prefix(prefix.as_str()) {
                *path = rest.to_string();
            }
        }
    }
    Ok(files)
}

/// A unified diff of one file against the last commit. An untracked file is
/// shown as entirely added. Empty when the file has no changes.
pub fn file_diff(dir: &Path, file: &FileChange) -> Result<String> {
    diff_with_context(dir, file, 3, crate::has_commits(dir)?)
}

/// Like [`file_diff`], but with the whole file as context, so a viewer can
/// fold unchanged runs itself and unfold them without asking git again.
pub fn full_file_diff(dir: &Path, file: &FileChange) -> Result<String> {
    diff_with_context(dir, file, 1_000_000, crate::has_commits(dir)?)
}

/// [`full_file_diff`] for a caller that already knows whether the
/// repository has a commit (one git process per file instead of two).
pub fn full_file_diff_in(dir: &Path, file: &FileChange, has_head: bool) -> Result<String> {
    diff_with_context(dir, file, 1_000_000, has_head)
}

/// The commit `HEAD` points at, or `None` before the first commit.
pub fn head_commit(dir: &Path) -> Result<Option<String>> {
    let (out, shown) = run(dir, ["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])?;
    match out.code {
        Some(0) => Ok(Some(out.stdout.trim().to_string())),
        Some(1) if out.stderr.is_empty() => Ok(None),
        _ if out.stderr.contains("not a git repository") => {
            Err(GitError::NotARepo(dir.to_path_buf()))
        }
        _ => Err(GitError::Failed { args: shown, code: out.code, stderr: out.stderr }),
    }
}

fn diff_with_context(
    dir: &Path,
    file: &FileChange,
    context: u32,
    has_head: bool,
) -> Result<String> {
    let unified = format!("--unified={context}");
    match file.change {
        Change::Untracked => {
            // `--no-index` exits 1 when the files differ, which is the normal case here.
            let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
            let args =
                ["diff", "--no-color", unified.as_str(), "--no-index", "--", null, &file.path];
            let (out, shown) = run(dir, args)?;
            match out.code {
                Some(0 | 1) => Ok(out.stdout),
                _ => Err(GitError::Failed { args: shown, code: out.code, stderr: out.stderr }),
            }
        }
        _ => {
            let base = if has_head { "HEAD" } else { "--cached" };
            git(dir, ["diff", "--no-color", unified.as_str(), base, "--", file.path.as_str()])
        }
    }
}

/// Every file under `dir` that git would show: tracked files plus untracked
/// ones that are not ignored, relative to `dir` with `/` separators, sorted.
/// Tracked files deleted from disk are left out.
pub fn list_files(dir: &Path) -> Result<Vec<String>> {
    let out = git(dir, ["ls-files", "-z", "--cached", "--others", "--exclude-standard", "."])?;
    // Git names the tracked files that are gone from disk itself: one more
    // process instead of asking the disk about every file (tens of
    // thousands of look-ups in a large folder, each one slow on Windows).
    let deleted = git(dir, ["ls-files", "-z", "--deleted", "."])?;
    let deleted: std::collections::HashSet<&str> =
        deleted.split('\0').filter(|p| !p.is_empty()).collect();
    let mut files: Vec<String> = out
        .split('\0')
        .filter(|p| !p.is_empty() && !deleted.contains(p))
        .map(str::to_string)
        .collect();
    files.sort();
    files.dedup();
    Ok(files)
}

/// Throws away the changes to one file: tracked files go back to the last
/// commit, untracked files are deleted, and a renamed file is back under its
/// old name. This cannot be undone.
pub fn revert_file(dir: &Path, file: &FileChange) -> Result<()> {
    match file.change {
        Change::Untracked => {
            let path = dir.join(file.native_path());
            std::fs::remove_file(&path).map_err(|source| GitError::Io { path, source })
        }
        Change::Added => {
            // Not in the last commit: unstage it and delete the file.
            git(dir, ["rm", "--cached", "--quiet", "--", file.path.as_str()])?;
            let path = dir.join(file.native_path());
            match std::fs::remove_file(&path) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(source) => Err(GitError::Io { path, source }),
            }
        }
        Change::Renamed => {
            let old = status(dir)?.into_iter().find(|(f, _)| f.path == file.path);
            restore(dir, &file.path, true)?;
            let Some(old) = old.and_then(|(_, old)| old) else { return Ok(()) };
            // Git takes a folder away with its last file; it runs in this one.
            std::fs::create_dir_all(dir)
                .map_err(|source| GitError::Io { path: dir.to_path_buf(), source })?;
            // A new file made under the old name since is not written over;
            // it then shows as a change of its own.
            let free = dir.join(native_path(&old)).symlink_metadata().is_err();
            restore(dir, &old, free)
        }
        _ => restore(dir, &file.path, true),
    }
}

/// Puts `path` back to the last commit, in the index and (`worktree`) on disk.
fn restore(dir: &Path, path: &str, worktree: bool) -> Result<()> {
    let mut args = vec!["restore", "--source=HEAD", "--staged"];
    args.extend(worktree.then_some("--worktree"));
    args.extend(["--", path]);
    git(dir, args).map(drop)
}
