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
    assert_eq!(head_commit(&repo).unwrap(), None);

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
    // The branch outlives its worktree, until it is deleted on purpose.
    assert!(branch_exists(&repo, "bhippi/sun").unwrap());
    assert!(matches!(delete_branch(&repo, "-D"), Err(GitError::InvalidBranch(_))));
    delete_branch(&repo, "bhippi/sun").unwrap();
    assert!(!branch_exists(&repo, "bhippi/sun").unwrap());
    assert!(delete_branch(&repo, "bhippi/sun").is_err());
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

#[test]
fn lists_diffs_and_reverts_changes() {
    let tmp = TempDir::new();
    let repo = repo_with_commit(&tmp);
    std::fs::write(repo.join("README.md"), "hello\nworld\n").unwrap();
    std::fs::write(repo.join("new.txt"), "fresh\n").unwrap();
    std::fs::create_dir_all(repo.join("src")).unwrap();
    std::fs::write(repo.join("src").join("lib.rs"), "fn a() {}\n").unwrap();
    must(&repo, &["add", "src/lib.rs"]);

    let files = changed_files(&repo).unwrap();
    let summary: Vec<(String, Change)> = files.iter().map(|f| (f.path.clone(), f.change)).collect();
    assert_eq!(
        summary,
        [
            ("README.md".to_string(), Change::Modified),
            ("new.txt".to_string(), Change::Untracked),
            ("src/lib.rs".to_string(), Change::Added),
        ]
    );

    let readme = &files[0];
    let diff = file_diff(&repo, readme).unwrap();
    assert!(diff.contains("+world"), "{diff}");
    assert!(file_diff(&repo, &files[1]).unwrap().contains("+fresh"));
    assert!(full_file_diff(&repo, &files[1]).unwrap().contains("+fresh"));

    // Every file git would show, including new ones, relative to the folder.
    std::fs::write(repo.join(".gitignore"), "ignored.log\n").unwrap();
    std::fs::write(repo.join("ignored.log"), "x\n").unwrap();
    assert_eq!(
        list_files(&repo).unwrap(),
        [".gitignore", "README.md", "new.txt", "src/lib.rs"].map(String::from)
    );
    assert_eq!(list_files(&repo.join("src")).unwrap(), ["lib.rs".to_string()]);
    // A tracked file deleted from disk is left out; it comes back with the file.
    let kept = std::fs::read(repo.join("README.md")).unwrap();
    std::fs::remove_file(repo.join("README.md")).unwrap();
    assert_eq!(
        list_files(&repo).unwrap(),
        [".gitignore", "new.txt", "src/lib.rs"].map(String::from)
    );
    std::fs::write(repo.join("README.md"), kept).unwrap();
    // The diff for a caller that already knows there is a commit is the same.
    assert_eq!(
        full_file_diff_in(&repo, readme, true).unwrap(),
        full_file_diff(&repo, readme).unwrap()
    );
    assert_eq!(head_commit(&repo).unwrap(), Some(must(&repo, &["rev-parse", "HEAD"])));
    std::fs::remove_file(repo.join(".gitignore")).unwrap();
    std::fs::remove_file(repo.join("ignored.log")).unwrap();

    // Paths are relative to the folder asked about.
    let in_src = changed_files(&repo.join("src")).unwrap();
    assert_eq!(in_src.len(), 1);
    assert_eq!(in_src[0].path, "lib.rs");

    for file in &files {
        revert_file(&repo, file).unwrap();
    }
    assert!(changed_files(&repo).unwrap().is_empty());
    // Git may restore with CRLF on Windows (core.autocrlf); compare the text only.
    let restored = std::fs::read_to_string(repo.join("README.md")).unwrap().replace("\r\n", "\n");
    assert_eq!(restored, "hello\n");
    assert!(!repo.join("new.txt").exists());
    assert!(!repo.join("src").join("lib.rs").exists());
}

#[test]
fn pushes_a_branch_to_a_local_remote_and_counts_its_commits() {
    let tmp = TempDir::new();
    let repo = repo_with_commit(&tmp);
    let bare = tmp.0.join("origin.git");
    must(&tmp.0, &["init", "--quiet", "--bare", "-b", "main", bare.to_str().unwrap()]);
    assert_eq!(remote::remote_url(&repo, "origin").unwrap(), None);
    must(&repo, &["remote", "add", "origin", bare.to_str().unwrap()]);
    assert!(remote::remote_url(&repo, "origin").unwrap().is_some());
    remote::push_branch(&repo, "origin", "main", &[]).unwrap();

    must(&repo, &["checkout", "--quiet", "-b", "bhippi/mars"]);
    std::fs::write(repo.join("a.txt"), "a\n").unwrap();
    must(&repo, &["add", "a.txt"]);
    must(&repo, &["commit", "--quiet", "-m", "Add a"]);
    std::fs::write(repo.join("b.txt"), "b\n").unwrap();
    must(&repo, &["add", "b.txt"]);
    must(&repo, &["commit", "--quiet", "-m", "Add b"]);
    assert!(remote::ref_exists(&repo, "origin/main").unwrap());
    assert!(!remote::ref_exists(&repo, "origin/nope").unwrap());
    assert_eq!(remote::commits_ahead(&repo, "origin/main", "HEAD").unwrap(), 2);
    assert_eq!(remote::commit_subjects(&repo, "origin/main", "HEAD").unwrap(), ["Add a", "Add b"]);
    // Extra environment reaches git (here a harmless config value).
    let env = vec![
        ("GIT_CONFIG_COUNT".to_string(), "1".to_string()),
        ("GIT_CONFIG_KEY_0".to_string(), "push.default".to_string()),
        ("GIT_CONFIG_VALUE_0".to_string(), "simple".to_string()),
    ];
    remote::push_branch(&repo, "origin", "bhippi/mars", &env).unwrap();
    // Named with --git-dir rather than run inside the bare repo, which git
    // refuses where safe.bareRepository is "explicit".
    let git_dir = format!("--git-dir={}", bare.display());
    assert_eq!(must(&tmp.0, &[&git_dir, "rev-list", "--count", "bhippi/mars"]), "3");
    assert!(remote::push_branch(&repo, "nowhere", "bhippi/mars", &[]).is_err());
}

// ----- Worktree health and robust removal -----

#[test]
fn parses_the_porcelain_worktree_list() {
    let text = "worktree C:/r\nHEAD abc\nbranch refs/heads/main\n\n\
                worktree C:/wt/x\nHEAD def\nbranch refs/heads/feature/x\nlocked on a usb drive\n\n\
                worktree C:/wt/y\nHEAD 123\ndetached\nprunable gitdir file points to non-existent location\n";
    let list = parse_worktree_list(text);
    assert_eq!(list.len(), 3);
    assert!(list[0].main && !list[1].main);
    assert_eq!(list[0].branch.as_deref(), Some("main"));
    assert_eq!(list[1].branch.as_deref(), Some("feature/x"));
    assert_eq!(list[1].locked.as_deref(), Some("on a usb drive"));
    assert_eq!(list[2].branch, None);
    assert!(list[2].prunable);
}

fn listed(repo: &Path, path: &Path) -> bool {
    list_worktrees(repo).unwrap().iter().any(|w| same_path(&w.path, path))
}

fn make_read_only(path: &Path) {
    let mut perms = std::fs::metadata(path).unwrap().permissions();
    perms.set_readonly(true);
    std::fs::set_permissions(path, perms).unwrap();
}

#[test]
fn a_healthy_worktree_is_removed_and_its_branch_kept() {
    let tmp = TempDir::new();
    let repo = repo_with_commit(&tmp);
    let wt = tmp.0.join("wts").join("sun");
    create_worktree(&repo, &wt, "fix/sun", None).unwrap();
    assert_eq!(worktree_state(&repo, &wt).unwrap(), WorktreeState::Healthy { locked: None });
    assert!(listed(&repo, &wt));
    force_remove_worktree(&repo, &wt).unwrap();
    assert!(!wt.exists());
    assert!(!listed(&repo, &wt));
    assert!(branch_exists(&repo, "fix/sun").unwrap());
}

#[test]
fn a_worktree_without_its_git_file_is_broken_and_still_removable() {
    let tmp = TempDir::new();
    let repo = repo_with_commit(&tmp);
    let wt = tmp.0.join("wts").join("earth");
    create_worktree(&repo, &wt, "feat/earth", None).unwrap();
    std::fs::write(wt.join("draft.txt"), "wip").unwrap();
    std::fs::remove_file(wt.join(".git")).unwrap();
    // Exactly the user's failure: git refuses to remove it.
    let err = remove_worktree(&repo, &wt, true).unwrap_err().to_string();
    assert!(err.contains("validation failed") || err.contains("not a working tree"), "{err}");
    assert!(matches!(worktree_state(&repo, &wt).unwrap(), WorktreeState::Broken { .. }));
    force_remove_worktree(&repo, &wt).unwrap();
    assert!(!wt.exists());
    assert!(!listed(&repo, &wt));
    assert!(branch_exists(&repo, "feat/earth").unwrap());
    // The branch is free again: it can be checked out somewhere new.
    add_worktree_for_branch(&repo, &tmp.0.join("wts").join("earth-2"), "feat/earth").unwrap();
}

#[test]
fn a_stale_registration_whose_folder_is_gone_is_cleared() {
    let tmp = TempDir::new();
    let repo = repo_with_commit(&tmp);
    let wt = tmp.0.join("wts").join("mars");
    create_worktree(&repo, &wt, "feat/mars", None).unwrap();
    remove_dir_robust(&wt).unwrap();
    assert_eq!(worktree_state(&repo, &wt).unwrap(), WorktreeState::FolderMissing);
    assert!(listed(&repo, &wt), "git still lists it until pruned");
    force_remove_worktree(&repo, &wt).unwrap();
    assert!(!listed(&repo, &wt));
    assert!(branch_exists(&repo, "feat/mars").unwrap());
}

#[test]
fn a_locked_worktree_is_removed_even_when_its_folder_is_gone() {
    let tmp = TempDir::new();
    let repo = repo_with_commit(&tmp);
    let wt = tmp.0.join("wts").join("venus");
    create_worktree(&repo, &wt, "feat/venus", None).unwrap();
    must(&repo, &["worktree", "lock", "--reason", "testing", wt.to_str().unwrap()]);
    assert_eq!(
        worktree_state(&repo, &wt).unwrap(),
        WorktreeState::Healthy { locked: Some("testing".into()) }
    );
    force_remove_worktree(&repo, &wt).unwrap();
    assert!(!wt.exists() && !listed(&repo, &wt));

    // Locked and deleted by hand: prune alone would keep it.
    let wt2 = tmp.0.join("wts").join("venus-2");
    create_worktree(&repo, &wt2, "feat/venus-2", None).unwrap();
    must(&repo, &["worktree", "lock", wt2.to_str().unwrap()]);
    remove_dir_robust(&wt2).unwrap();
    prune_worktrees(&repo).unwrap();
    assert!(listed(&repo, &wt2));
    force_remove_worktree(&repo, &wt2).unwrap();
    assert!(!listed(&repo, &wt2));
}

#[test]
fn a_branch_checked_out_elsewhere_is_found() {
    let tmp = TempDir::new();
    let repo = repo_with_commit(&tmp);
    let wt = tmp.0.join("wts").join("x");
    create_worktree(&repo, &wt, "feature/x", None).unwrap();
    let elsewhere = branch_checked_out_elsewhere(&repo, "feature/x", &repo).unwrap();
    assert!(same_path(elsewhere.as_deref().unwrap(), &wt));
    assert_eq!(branch_checked_out_elsewhere(&repo, "feature/x", &wt).unwrap(), None);
    assert!(delete_branch(&repo, "feature/x").is_err(), "git refuses a checked-out branch");
}

#[test]
fn long_paths_and_read_only_files_do_not_stop_removal() {
    let tmp = TempDir::new();
    let repo = repo_with_commit(&tmp);
    let wt = tmp.0.join("wts").join("long");
    create_worktree(&repo, &wt, "feat/long", None).unwrap();
    let mut deep = wt.clone();
    while deep.as_os_str().len() < 300 {
        deep = deep.join("a-rather-long-folder-name");
    }
    std::fs::create_dir_all(&deep).unwrap();
    let file = deep.join("locked.txt");
    std::fs::write(&file, "x").unwrap();
    make_read_only(&file);
    make_read_only(&wt.join("README.md"));

    force_remove_worktree(&repo, &wt).unwrap();
    assert!(!wt.exists());
    assert!(!listed(&repo, &wt));

    // Also when the worktree is broken, so the folder is deleted by us alone.
    let wt2 = tmp.0.join("wts").join("long-2");
    create_worktree(&repo, &wt2, "feat/long-2", None).unwrap();
    let deep2 = wt2.join("x".repeat(120)).join("y".repeat(120)).join("z".repeat(60));
    std::fs::create_dir_all(&deep2).unwrap();
    let f2 = deep2.join("ro.txt");
    std::fs::write(&f2, "x").unwrap();
    make_read_only(&f2);
    std::fs::remove_file(wt2.join(".git")).unwrap();
    force_remove_worktree(&repo, &wt2).unwrap();
    assert!(!wt2.exists() && !listed(&repo, &wt2));
}

#[test]
fn removal_refuses_the_repository_itself() {
    let tmp = TempDir::new();
    let repo = repo_with_commit(&tmp);
    assert!(force_remove_worktree(&repo, &repo).is_err());
    assert!(force_remove_worktree(&repo, &tmp.0).is_err());
    assert!(repo.join("README.md").exists());
}

#[test]
fn reverting_a_renamed_file_brings_the_old_one_back() {
    let tmp = TempDir::new();
    let repo = repo_with_commit(&tmp);
    let read = |path: &str| std::fs::read_to_string(repo.join(path)).unwrap().replace("\r\n", "\n");
    let text = "one\ntwo\nthree\nfour\nfive\n";
    std::fs::create_dir_all(repo.join("docs")).unwrap();
    std::fs::write(repo.join("docs/old name.txt"), text).unwrap();
    must(&repo, &["add", "."]);
    must(&repo, &["commit", "--quiet", "-m", "docs"]);

    // Asked about a folder inside the repository, as a chat's folder can be.
    let docs = repo.join("docs");
    must(&docs, &["mv", "old name.txt", "new.txt"]);
    let files = changed_files(&docs).unwrap();
    assert_eq!(files, [FileChange { path: "new.txt".into(), change: Change::Renamed }]);
    revert_file(&docs, &files[0]).unwrap();
    assert_eq!(read("docs/old name.txt"), text);
    assert!(!docs.join("new.txt").exists());
    assert!(changed_files(&repo).unwrap().is_empty());

    // Only the case differs: on Windows and macOS both names are one file.
    must(&docs, &["mv", "old name.txt", "Old Name.txt"]);
    let files = changed_files(&docs).unwrap();
    assert_eq!(files[0].change, Change::Renamed);
    revert_file(&docs, &files[0]).unwrap();
    assert_eq!(list_files(&docs).unwrap(), ["old name.txt".to_string()]);
    assert_eq!(read("docs/old name.txt"), text);

    // Something new under the old name is kept.
    must(&docs, &["mv", "old name.txt", "new.txt"]);
    std::fs::write(docs.join("old name.txt"), "written since\n").unwrap();
    let files = changed_files(&docs).unwrap();
    let renamed = files.iter().find(|f| f.change == Change::Renamed).unwrap();
    revert_file(&docs, renamed).unwrap();
    assert_eq!(read("docs/old name.txt"), "written since\n");
    assert!(!docs.join("new.txt").exists());
}
