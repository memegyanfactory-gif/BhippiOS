//! Remotes and pushing, for opening a pull request from a chat's branch.

use std::path::Path;

use super::{GitError, Result, git, run};

/// The URL of `remote` (usually `origin`), if it exists.
pub fn remote_url(dir: &Path, remote: &str) -> Result<Option<String>> {
    let (out, _) = run(dir, ["remote", "get-url", remote])?;
    Ok(out.ok.then_some(out.stdout).filter(|u| !u.is_empty()))
}

/// The branch `remote`'s HEAD points at (`main`), as last fetched; `None`
/// when git does not know.
pub fn remote_default_branch(dir: &Path, remote: &str) -> Result<Option<String>> {
    let (out, _) =
        run(dir, ["symbolic-ref", "--quiet", "--short", &format!("refs/remotes/{remote}/HEAD")])?;
    Ok(out
        .ok
        .then(|| out.stdout.strip_prefix(&format!("{remote}/")).map(str::to_string))
        .flatten()
        .filter(|b| !b.is_empty()))
}

/// Whether a local or remote-tracking ref exists.
pub fn ref_exists(dir: &Path, reference: &str) -> Result<bool> {
    let (out, _) = run(dir, ["rev-parse", "--verify", "--quiet", reference])?;
    Ok(out.ok)
}

/// Commits on `head` that `base` does not have.
pub fn commits_ahead(dir: &Path, base: &str, head: &str) -> Result<usize> {
    let count = git(dir, ["rev-list", "--count", &format!("{base}..{head}")])?;
    count.trim().parse().map_err(|_| GitError::Failed {
        args: "rev-list --count".into(),
        code: None,
        stderr: format!("unexpected output {count:?}"),
    })
}

/// The subject lines of the commits on `head` that `base` lacks, oldest first.
pub fn commit_subjects(dir: &Path, base: &str, head: &str) -> Result<Vec<String>> {
    let text = git(dir, ["log", "--reverse", "--format=%s", &format!("{base}..{head}")])?;
    Ok(text.lines().map(str::to_string).filter(|l| !l.is_empty()).collect())
}

/// Pushes `branch` to `remote` and sets it as upstream. `env` is added to
/// git's environment (the token as an HTTP header for github.com).
pub fn push_branch(dir: &Path, remote: &str, branch: &str, env: &[(String, String)]) -> Result<()> {
    super::run_with_env(dir, ["push", "--set-upstream", remote, &format!("{branch}:{branch}")], env)
        .and_then(|(out, shown)| {
            if out.ok {
                Ok(())
            } else {
                Err(GitError::Failed { args: shown, code: out.code, stderr: out.stderr })
            }
        })
}
