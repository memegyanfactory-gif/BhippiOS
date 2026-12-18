//! Merging a sub-chat's branch (harness plan H3.3): first a dry run with
//! `git merge-tree --write-tree` (git 2.38 or later), which merges in
//! memory and touches neither the working tree nor the index, listing each
//! conflicting file and what kind of conflict it is; then, only when that
//! is clean, the real `git merge --no-ff`.

use std::path::Path;

use crate::{GitError, Result, git, run};

/// One file that would conflict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    pub path: String,
    /// git's words: "content", "modify/delete", "add/add", "rename/delete"….
    pub kinds: Vec<String>,
}

/// What merging `branch` into the current branch would do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeCheck {
    pub branch: String,
    /// Commits on the branch that the current branch lacks.
    pub commits: usize,
    /// Files the branch changed since the two split.
    pub files: Vec<String>,
    /// Empty when the merge would be clean.
    pub conflicts: Vec<Conflict>,
}

impl MergeCheck {
    pub fn clean(&self) -> bool {
        self.conflicts.is_empty()
    }

    /// One short report: what the merge brings and each conflict per file.
    pub fn report(&self) -> String {
        let mut out = format!(
            "Merging {} brings {} commit{} touching {} file{}.",
            self.branch,
            self.commits,
            if self.commits == 1 { "" } else { "s" },
            self.files.len(),
            if self.files.len() == 1 { "" } else { "s" },
        );
        if self.commits == 0 {
            out = format!("{} has nothing to merge: no commits ahead.", self.branch);
        } else if self.clean() {
            out.push_str(" No conflicts.");
        } else {
            out.push_str(&format!(" {} file(s) would conflict:", self.conflicts.len()));
            for c in &self.conflicts {
                out.push_str(&format!("\n- {} ({})", c.path, c.kinds.join(", ")));
            }
        }
        out
    }
}

/// Parses `git merge-tree --write-tree --name-only` output: the tree id,
/// the conflicted files, a blank line, then the messages
/// ("CONFLICT (content): Merge conflict in a.txt").
pub fn parse_merge_tree(output: &str) -> Vec<Conflict> {
    let mut lines = output.lines();
    let _tree = lines.next();
    let mut conflicts: Vec<Conflict> = Vec::new();
    for line in lines.by_ref() {
        if line.trim().is_empty() {
            break;
        }
        if !conflicts.iter().any(|c| c.path == line) {
            conflicts.push(Conflict { path: line.to_string(), kinds: Vec::new() });
        }
    }
    for line in lines {
        let Some(rest) = line.strip_prefix("CONFLICT (") else { continue };
        let Some((kind, what)) = rest.split_once("):") else { continue };
        for c in conflicts.iter_mut() {
            if what.contains(&c.path) && !c.kinds.iter().any(|k| k == kind) {
                c.kinds.push(kind.to_string());
            }
        }
    }
    for c in &mut conflicts {
        if c.kinds.is_empty() {
            c.kinds.push("conflict".into());
        }
    }
    conflicts
}

/// Checks merging `branch` into what `dir` has checked out, without
/// changing anything.
pub fn check_merge(dir: &Path, branch: &str) -> Result<MergeCheck> {
    let commits = crate::remote::commits_ahead(dir, "HEAD", branch)?;
    let files = git(dir, ["diff", "--name-only", &format!("HEAD...{branch}")])?
        .lines()
        .map(str::to_string)
        .filter(|l| !l.is_empty())
        .collect();
    let (out, shown) = run(dir, ["merge-tree", "--write-tree", "--name-only", "HEAD", branch])?;
    // 0: clean, 1: conflicts; anything else is a failure.
    let conflicts = match out.code {
        Some(0) => Vec::new(),
        Some(1) => parse_merge_tree(&out.stdout),
        code => return Err(GitError::Failed { args: shown, code, stderr: out.stderr }),
    };
    Ok(MergeCheck { branch: branch.to_string(), commits, files, conflicts })
}

/// Merges `branch` into what `dir` has checked out (`--no-ff`, git's own
/// message), only when [`check_merge`] finds it clean and the folder has
/// no uncommitted changes. Returns the check either way.
pub fn merge_branch(dir: &Path, branch: &str) -> Result<MergeCheck> {
    let check = check_merge(dir, branch)?;
    if !check.clean() || check.commits == 0 {
        return Ok(check);
    }
    if crate::has_uncommitted_changes(dir)? {
        return Err(GitError::Failed {
            args: format!("merge {branch}"),
            code: None,
            stderr: "the folder has uncommitted changes; commit or stash them first".into(),
        });
    }
    git(dir, ["merge", "--no-ff", "--no-edit", branch])?;
    Ok(check)
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    #[test]
    fn merge_tree_output_becomes_conflicts_per_file() {
        let out = "4b825dc642cb6eb9a060e54bf8d69288fbee4904\n\
                   src/a.rs\n\
                   docs/plan.md\n\
                   \n\
                   Auto-merging src/a.rs\n\
                   CONFLICT (content): Merge conflict in src/a.rs\n\
                   CONFLICT (modify/delete): docs/plan.md deleted in HEAD and modified in x.\n";
        let conflicts = parse_merge_tree(out);
        assert_eq!(
            conflicts,
            vec![
                Conflict { path: "src/a.rs".into(), kinds: vec!["content".into()] },
                Conflict { path: "docs/plan.md".into(), kinds: vec!["modify/delete".into()] },
            ]
        );
    }

    fn git_in(dir: &Path, args: &[&str]) {
        let ok = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.test"])
            .args(args)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?}");
    }

    #[test]
    fn conflicts_are_listed_before_anything_is_merged() {
        let dir = std::env::temp_dir().join(format!("bhippi-merge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        git_in(&dir, &["init", "-q", "-b", "main"]);
        // The real merge commits as whoever the repository says.
        git_in(&dir, &["config", "user.name", "t"]);
        git_in(&dir, &["config", "user.email", "t@example.test"]);
        std::fs::write(dir.join("a.txt"), "one\n").unwrap();
        std::fs::write(dir.join("b.txt"), "b\n").unwrap();
        git_in(&dir, &["add", "."]);
        git_in(&dir, &["commit", "-q", "-m", "base"]);
        git_in(&dir, &["checkout", "-q", "-b", "sub"]);
        std::fs::write(dir.join("a.txt"), "sub\n").unwrap();
        std::fs::write(dir.join("c.txt"), "new\n").unwrap();
        git_in(&dir, &["add", "."]);
        git_in(&dir, &["commit", "-q", "-m", "sub work"]);
        git_in(&dir, &["checkout", "-q", "main"]);
        std::fs::write(dir.join("a.txt"), "main\n").unwrap();
        git_in(&dir, &["commit", "-q", "-am", "main work"]);

        let check = check_merge(&dir, "sub").unwrap();
        assert_eq!(check.commits, 1);
        assert_eq!(check.files, vec!["a.txt".to_string(), "c.txt".to_string()]);
        assert_eq!(check.conflicts.len(), 1);
        assert_eq!(check.conflicts[0].path, "a.txt");
        assert!(check.report().contains("- a.txt (content)"), "{}", check.report());
        // A merge that would conflict is not started.
        let again = merge_branch(&dir, "sub").unwrap();
        assert!(!again.clean());
        assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "main\n");
        assert!(!dir.join("c.txt").exists());

        // Resolved on the branch: the merge goes in.
        git_in(&dir, &["checkout", "-q", "sub"]);
        git_in(&dir, &["merge", "-q", "-X", "ours", "main", "-m", "take main"]);
        git_in(&dir, &["checkout", "-q", "main"]);
        let done = merge_branch(&dir, "sub").unwrap();
        assert!(done.clean(), "{}", done.report());
        assert!(dir.join("c.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
