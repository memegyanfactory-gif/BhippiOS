use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

/// A temporary folder removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "bhippi-git-test-{}-{}-{nanos}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn must(dir: &Path, args: &[&str]) -> String {
    git(dir, args).unwrap_or_else(|err| panic!("git {args:?}: {err}"))
}

/// A repository with an identity configured inside it only.
fn empty_repo(tmp: &TempDir) -> PathBuf {
    let repo = tmp.0.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    must(&repo, &["init", "--quiet", "-b", "main"]);
    must(&repo, &["config", "user.name", "Bhippi Test"]);
    must(&repo, &["config", "user.email", "test@example.invalid"]);
    must(&repo, &["config", "commit.gpgsign", "false"]);
    repo
}

fn repo_with_commit(tmp: &TempDir) -> PathBuf {
    let repo = empty_repo(tmp);
    std::fs::write(repo.join("README.md"), "hello\n").unwrap();
    must(&repo, &["add", "README.md"]);
    must(&repo, &["commit", "--quiet", "-m", "first"]);
    repo
}

#[test]
fn detects_repositories_and_their_root() {
    let tmp = TempDir::new();
    assert!(!is_repo(&tmp.0));
    assert!(matches!(repo_root(&tmp.0), Err(GitError::NotARepo(_))));
    assert!(!is_repo(&tmp.0.join("missing")));

    let repo = repo_with_commit(&tmp);
    let sub = repo.join("packages").join("web");
    std::fs::create_dir_all(&sub).unwrap();
    assert!(is_repo(&repo));
    assert!(is_repo(&sub));
    let root = repo_root(&sub).unwrap();
    assert_eq!(std::fs::canonicalize(&root).unwrap(), std::fs::canonicalize(&repo).unwrap());
    assert_eq!(path_in_repo(&sub).unwrap(), PathBuf::from("packages").join("web"));
    assert_eq!(path_in_repo(&repo).unwrap(), PathBuf::new());
}

#[test]
fn a_repository_without_commits_cannot_get_a_worktree() {
    let tmp = TempDir::new();
    let repo = empty_repo(&tmp);
    assert!(!has_commits(&repo).unwrap());
    assert_eq!(current_branch(&repo).unwrap().as_deref(), Some("main"));

    let wt = tmp.0.join("wt");
    let err = create_worktree(&repo, &wt, "bhippi/sun", None).unwrap_err();
    assert!(matches!(err, GitError::NoCommits), "{err}");
    assert!(err.to_string().contains("no commits"));
    assert!(!wt.exists());
}

#[test]
fn creates_and_removes_a_worktree_on_a_new_branch() {
    let tmp = TempDir::new();
    let repo = repo_with_commit(&tmp);
    let wt = tmp.0.join("worktrees").join("demo").join("sun");

    create_worktree(&repo, &wt, "bhippi/sun", None).unwrap();
    assert!(wt.join("README.md").exists());
    assert_eq!(current_branch(&wt).unwrap().as_deref(), Some("bhippi/sun"));
    assert_eq!(current_branch(&repo).unwrap().as_deref(), Some("main"));
    assert!(branch_exists(&repo, "bhippi/sun").unwrap());
    assert!(!has_uncommitted_changes(&wt).unwrap());

    // Untracked work counts as uncommitted; git refuses to drop it without force.
    std::fs::write(wt.join("notes.txt"), "draft").unwrap();
    assert!(has_uncommitted_changes(&wt).unwrap());
    let err = remove_worktree(&repo, &wt, false).unwrap_err();
    assert!(matches!(&err, GitError::Failed { stderr, .. } if !stderr.is_empty()), "{err}");
    assert!(wt.exists());

    remove_worktree(&repo, &wt, true).unwrap();
    assert!(!wt.exists());
    // The branch outlives its worktree.
    assert!(branch_exists(&repo, "bhippi/sun").unwrap());
}

#[test]
fn never_overwrites_an_existing_path_or_branch() {
    let tmp = TempDir::new();
    let repo = repo_with_commit(&tmp);

    let taken = tmp.0.join("taken");
    std::fs::create_dir_all(&taken).unwrap();
    assert!(matches!(
        create_worktree(&repo, &taken, "bhippi/new", None),
        Err(GitError::PathExists(p)) if p == taken
    ));

    must(&repo, &["branch", "bhippi/mars"]);
    let wt = tmp.0.join("mars");
    assert!(matches!(
        create_worktree(&repo, &wt, "bhippi/mars", None),
        Err(GitError::BranchExists(b)) if b == "bhippi/mars"
    ));
    assert!(!wt.exists());

    assert!(matches!(
        create_worktree(&repo, &wt, "bad..name", None),
        Err(GitError::InvalidBranch(_))
    ));
}

#[test]
fn a_worktree_can_start_from_a_given_base() {
    let tmp = TempDir::new();
    let repo = repo_with_commit(&tmp);
    let first = must(&repo, &["rev-parse", "HEAD"]);
    std::fs::write(repo.join("second.txt"), "2").unwrap();
    must(&repo, &["add", "second.txt"]);
    must(&repo, &["commit", "--quiet", "-m", "second"]);

    let wt = tmp.0.join("old");
    create_worktree(&repo, &wt, "bhippi/old", Some(&first)).unwrap();
    assert_eq!(must(&wt, &["rev-parse", "HEAD"]), first);
    assert!(!wt.join("second.txt").exists());

    let err =
        create_worktree(&repo, &tmp.0.join("x"), "bhippi/x", Some("no-such-ref")).unwrap_err();
    assert!(matches!(&err, GitError::Failed { stderr, .. } if !stderr.is_empty()), "{err}");
}

#[test]
fn a_deleted_worktree_folder_can_be_pruned() {
    let tmp = TempDir::new();
    let repo = repo_with_commit(&tmp);
    let wt = tmp.0.join("gone");
    create_worktree(&repo, &wt, "bhippi/gone", None).unwrap();
    std::fs::remove_dir_all(&wt).unwrap();
    prune_worktrees(&repo).unwrap();
    let list = must(&repo, &["worktree", "list", "--porcelain"]);
    assert!(!list.contains("gone"), "{list}");
}

#[test]
fn a_detached_head_has_no_branch() {
    let tmp = TempDir::new();
    let repo = repo_with_commit(&tmp);
    must(&repo, &["checkout", "--quiet", "--detach"]);
    assert_eq!(current_branch(&repo).unwrap(), None);
}
