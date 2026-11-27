//! Per-chat git worktrees: naming, creation, removal, and where the agent runs.
//!
//! These functions run git and block; call them off the UI thread. The store
//! lock is held only for the store reads and writes, never while git runs.

use std::path::{Path, PathBuf};

use bhippi_git::GitError;
use bhippi_protocol::{Chat, Project};
use bhippi_store::{StoreError, WorkspaceMode};

use crate::{SharedStore, lock};

#[derive(Debug, thiserror::Error)]
pub enum WorktreeError {
    #[error(transparent)]
    Git(#[from] GitError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("this chat already has its own worktree")]
    AlreadyWorktree,
    #[error("this chat works in the shared project folder, not a worktree")]
    NotAWorktree,
    #[error("the worktree at {} has uncommitted changes", .0.display())]
    UncommittedChanges(PathBuf),
}

/// Setting: the prefix of branches made for chats (Settings › Git).
pub const BRANCH_PREFIX_KEY: &str = "git.branch_prefix";
/// No prefix by default: branches are named for their work, `fix/login-redirect`.
/// The planet is only the chat's name, never part of a branch.
pub const DEFAULT_BRANCH_PREFIX: &str = "";

/// A usable branch prefix from what the user typed: spaces and characters
/// git refuses become `-`, no leading `/` or `.`, no `..`; empty means no
/// prefix at all. A prefix that is not a folder (`wip-`) is kept as is.
pub fn normalize_branch_prefix(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.trim().chars() {
        let bad = ch.is_whitespace()
            || ch.is_control()
            || matches!(ch, '~' | '^' | ':' | '?' | '*' | '[' | '\\' | '@' | '{' | '}');
        out.push(if bad { '-' } else { ch });
    }
    while out.contains("..") {
        out = out.replace("..", ".");
    }
    while out.contains("//") {
        out = out.replace("//", "/");
    }
    out.trim_start_matches(['/', '.', '-']).to_string()
}

/// The saved branch prefix, or [`DEFAULT_BRANCH_PREFIX`].
pub fn branch_prefix(store: &SharedStore) -> String {
    match lock(store).get_setting(BRANCH_PREFIX_KEY) {
        Ok(Some(saved)) => normalize_branch_prefix(&saved),
        _ => DEFAULT_BRANCH_PREFIX.to_string(),
    }
}

/// A worktree made for a chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatWorktree {
    /// The worktree's top folder, as recorded in the store.
    pub path: PathBuf,
    /// A placeholder (`new-chat-1a2b3c4d`) until the chat's first message
    /// names it for its work (`fix/login-redirect`); see [`name_branch_for_task`].
    pub branch: String,
    /// Where the agent should run: `path` plus the project's folder inside the
    /// repository (the same as `path` when the project is the repository root).
    pub cwd: PathBuf,
}

/// Lowercase ASCII letters and digits, everything else folded into single `-`.
pub fn slug(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let trimmed = out.trim_end_matches('-');
    if trimmed.is_empty() { "chat".to_string() } else { trimmed.to_string() }
}

/// The folder that holds one project's worktrees: `<root>/<project-slug>-<short id>`.
pub fn project_worktrees_dir(worktrees_root: &Path, project: &Project) -> PathBuf {
    let short_id: String = project.id.chars().filter(char::is_ascii_alphanumeric).take(8).collect();
    worktrees_root.join(format!("{}-{short_id}", slug(&project.name)))
}

/// The first `bhippi/<base>`, `bhippi/<base>-2`, ... for which `taken` says no.
/// The same suffix names the branch and the folder, so they always match.
pub fn pick_name(
    base: &str,
    mut taken: impl FnMut(&str) -> Result<bool, WorktreeError>,
) -> Result<String, WorktreeError> {
    let mut n = 1usize;
    loop {
        let name = if n == 1 { base.to_string() } else { format!("{base}-{n}") };
        if !taken(&name)? {
            return Ok(name);
        }
        n += 1;
    }
}

/// The branch a chat's worktree starts on, before its first message says what
/// the work is: `<prefix>new-chat-<first 8 of the chat id>`.
pub fn placeholder_branch(prefix: &str, chat_id: &str) -> String {
    let short: String = chat_id.chars().filter(char::is_ascii_alphanumeric).take(8).collect();
    format!("{prefix}new-chat-{short}")
}

/// Words that say nothing about the work, left out of branch names.
const FILLER: &[&str] = &[
    "a",
    "an",
    "the",
    "this",
    "that",
    "these",
    "those",
    "it",
    "its",
    "is",
    "are",
    "was",
    "be",
    "to",
    "of",
    "in",
    "on",
    "for",
    "with",
    "and",
    "or",
    "but",
    "so",
    "as",
    "at",
    "by",
    "from",
    "into",
    "please",
    "can",
    "could",
    "would",
    "should",
    "you",
    "your",
    "we",
    "our",
    "i",
    "me",
    "my",
    "make",
    "sure",
    "just",
    "also",
    "some",
    "any",
    "all",
    "not",
    "no",
    "do",
    "does",
    "did",
    "then",
    "there",
    "here",
    "now",
    "very",
    "really",
    "properly",
    "okay",
    "ok",
    "hey",
    "hi",
    "let",
    "lets",
    "like",
    "want",
    "need",
    "use",
    "using",
    "get",
    "got",
    "thing",
    "things",
    "currently",
    "current",
    "right",
    "good",
    "bad",
    "well",
    "work",
    "working",
    "works",
    "how",
    "what",
    "why",
    "when",
    "where",
    "which",
    "who",
    "if",
    "about",
    "see",
    "look",
];

/// The kind of change a message asks for, as a branch-name type.
fn branch_kind(words: &[String]) -> &'static str {
    let has = |list: &[&str]| words.iter().any(|w| list.contains(&w.as_str()));
    if has(&[
        "fix",
        "fixes",
        "bug",
        "bugs",
        "broken",
        "crash",
        "crashes",
        "error",
        "errors",
        "fails",
        "failing",
        "failed",
        "wrong",
        "issue",
        "issues",
        "regression",
    ]) {
        "fix"
    } else if has(&["doc", "docs", "documentation", "readme", "guide", "changelog"]) {
        "docs"
    } else if has(&["test", "tests", "testing", "coverage", "spec", "specs"]) {
        "test"
    } else if has(&["refactor", "cleanup", "clean", "rename", "simplify", "restructure", "tidy"]) {
        "refactor"
    } else if has(&["bump", "upgrade", "dependency", "dependencies", "deps", "release", "ci"]) {
        "chore"
    } else {
        "feat"
    }
}

/// A branch name for the work a message asks for: `<kind>/<three to five
/// words>`, e.g. "The format hook isn't firing after edits, fix it" gives
/// `fix/format-hook-firing-edits`. `None` when the message has no usable words.
pub fn task_branch_name(message: &str) -> Option<String> {
    // The first lines carry the ask; long pastes (logs, code) come after.
    let head: String = message.lines().take(6).collect::<Vec<_>>().join(" ");
    let words: Vec<String> = head
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '\'')
        .map(|w| w.trim_matches('\'').to_ascii_lowercase())
        .filter(|w| !w.is_empty())
        .collect();
    let kind = branch_kind(&words);
    let verbs = [
        "fix",
        "fixes",
        "add",
        "adds",
        "implement",
        "create",
        "build",
        "improve",
        "update",
        "change",
        "refactor",
        "write",
        "remove",
        "delete",
    ];
    let mut picked: Vec<String> = Vec::new();
    for word in &words {
        let word = word.replace('\'', "");
        if word.len() < 2 && !word.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        if FILLER.contains(&word.as_str()) || verbs.contains(&word.as_str()) || word == kind {
            continue;
        }
        if word.ends_with("nt")
            && word.len() <= 6
            && ["isnt", "dont", "doesnt", "wont", "cant", "arent", "didnt"].contains(&word.as_str())
        {
            continue;
        }
        if !picked.contains(&word) {
            picked.push(word);
        }
        if picked.len() == 5 {
            break;
        }
    }
    let mut slug = String::new();
    for word in picked {
        if !slug.is_empty() && slug.len() + 1 + word.len() > 40 {
            break;
        }
        if !slug.is_empty() {
            slug.push('-');
        }
        slug.push_str(&word);
    }
    (!slug.is_empty()).then(|| format!("{kind}/{slug}"))
}

/// A model's answer to "name a branch for this work" as a usable name:
/// `<type>/<kebab-case>`, with a known type, at most 50 characters. Quotes,
/// backticks and a trailing full stop are tolerated; anything else is `None`.
pub fn clean_branch_answer(answer: &str) -> Option<String> {
    let line = answer.lines().map(str::trim).find(|l| !l.is_empty())?;
    let name =
        line.trim_matches(|c| matches!(c, '`' | '"' | '\'' | '.' | ' ')).to_ascii_lowercase();
    let (kind, rest) = name.split_once('/')?;
    let kinds =
        ["feat", "fix", "docs", "refactor", "test", "chore", "perf", "style", "build", "ci"];
    let words: Vec<&str> = rest.split('-').collect();
    let ok = kinds.contains(&kind)
        && !rest.is_empty()
        && name.len() <= 50
        && words.iter().all(|w| {
            !w.is_empty() && w.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        });
    ok.then_some(name)
}

/// The question that names a chat's branch once its work is understood.
pub fn branch_name_prompt(request: &str, understanding: &str) -> String {
    let clip = |text: &str, max: usize| -> String {
        let text = text.trim();
        if text.chars().count() <= max {
            text.to_string()
        } else {
            text.chars().take(max).collect::<String>() + "…"
        }
    };
    format!(
        "Name a git branch for this piece of work, the way an engineer would after reading \
         the task. Reply with ONLY the name, in the form <type>/<kebab-case-summary>: type is \
         one of feat, fix, docs, refactor, test, chore; the summary is 2 to 5 lowercase words \
         about what changes (not the conversation), at most 40 characters.\n\n\
         The request:\n{}\n\nWhat the agent found and did:\n{}",
        clip(request, 1500),
        clip(understanding, 1500)
    )
}

/// Whether the chat still works on its placeholder branch (so it can be named).
pub fn has_placeholder_branch(store: &SharedStore, chat_id: &str) -> bool {
    let Ok(workspace) = lock(store).chat_workspace(chat_id) else { return false };
    workspace.mode == WorkspaceMode::Worktree
        && workspace.branch.as_deref()
            == Some(placeholder_branch(&branch_prefix(store), chat_id).as_str())
}

/// Renames the chat's placeholder branch to `<prefix><base>` (`-2`, `-3`, ...
/// when taken). Only while the branch is still the placeholder, so a branch
/// the user or an agent already named is never touched. Returns the new name
/// when it changed one.
pub fn rename_placeholder_branch(
    store: &SharedStore,
    chat_id: &str,
    base: &str,
) -> Result<Option<String>, WorktreeError> {
    let workspace = lock(store).chat_workspace(chat_id)?;
    let (WorkspaceMode::Worktree, Some(path), Some(branch)) =
        (workspace.mode, workspace.worktree_path, workspace.branch)
    else {
        return Ok(None);
    };
    let prefix = branch_prefix(store);
    if branch != placeholder_branch(&prefix, chat_id) {
        return Ok(None);
    }
    let name =
        pick_name(&format!("{prefix}{base}"), |name| Ok(bhippi_git::branch_exists(&path, name)?))?;
    bhippi_git::rename_current_branch(&path, &name)?;
    lock(store).set_chat_worktree(chat_id, &path, &name)?;
    Ok(Some(name))
}

/// Creates a worktree for `chat` from the repository's `HEAD`, at
/// `<worktrees_root>/<project-slug>-<short id>/<planet-slug>`, on the
/// placeholder branch [`placeholder_branch`] (renamed for the work by the
/// chat's first message), and records it on the chat. A taken folder or
/// branch gets `-2`, `-3`, ...
pub fn prepare_worktree(
    store: &SharedStore,
    chat: &Chat,
    project: &Project,
    worktrees_root: &Path,
) -> Result<ChatWorktree, WorktreeError> {
    if lock(store).chat_workspace(&chat.id)?.mode == WorkspaceMode::Worktree {
        return Err(WorktreeError::AlreadyWorktree);
    }
    let project_path = Path::new(&project.path);
    let repo = bhippi_git::repo_root(project_path)?;
    let inside = bhippi_git::path_in_repo(project_path)?;
    if !bhippi_git::has_commits(&repo)? {
        return Err(GitError::NoCommits.into());
    }

    let dir = project_worktrees_dir(worktrees_root, project);
    let prefix = branch_prefix(store);
    let folder = pick_name(&slug(&chat.planet_name), |name| Ok(dir.join(name).exists()))?;
    let path = dir.join(&folder);
    let branch = pick_name(&placeholder_branch(&prefix, &chat.id), |name| {
        Ok(bhippi_git::branch_exists(&repo, name)?)
    })?;

    bhippi_git::create_worktree(&repo, &path, &branch, None)?;
    if let Err(err) = lock(store).set_chat_worktree(&chat.id, &path, &branch) {
        // Nothing has been written in the new worktree yet, so undoing it loses nothing.
        let _ = bhippi_git::remove_worktree(&repo, &path, true);
        return Err(err.into());
    }
    let cwd = path.join(inside);
    Ok(ChatWorktree { path, branch, cwd })
}

/// Removes the chat's worktree folder and puts the chat back in the shared
/// project folder. Refuses when the worktree holds uncommitted or untracked
/// changes, unless `force`. The branch is always kept: it may hold commits that
/// were never merged. A worktree folder already deleted by hand is just forgotten.
pub fn remove_chat_worktree(
    store: &SharedStore,
    chat_id: &str,
    project: &Project,
    force: bool,
) -> Result<(), WorktreeError> {
    let workspace = lock(store).chat_workspace(chat_id)?;
    let (WorkspaceMode::Worktree, Some(path)) = (workspace.mode, workspace.worktree_path) else {
        return Err(WorktreeError::NotAWorktree);
    };
    let repo = bhippi_git::repo_root(Path::new(&project.path))?;
    if path.exists() {
        if !force && bhippi_git::has_uncommitted_changes(&path)? {
            return Err(WorktreeError::UncommittedChanges(path));
        }
        bhippi_git::remove_worktree(&repo, &path, force)?;
    } else {
        bhippi_git::prune_worktrees(&repo)?;
    }
    lock(store).clear_chat_worktree(chat_id)?;
    Ok(())
}

/// [`remove_chat_worktree`], then, when `delete_branch`, also deletes the
/// chat's branch (its commits are lost unless another branch has them).
pub fn remove_chat_worktree_and_branch(
    store: &SharedStore,
    chat_id: &str,
    project: &Project,
    force: bool,
    delete_branch: bool,
) -> Result<(), WorktreeError> {
    let branch = lock(store).chat_workspace(chat_id)?.branch;
    remove_chat_worktree(store, chat_id, project, force)?;
    if delete_branch && let Some(branch) = branch {
        let repo = bhippi_git::repo_root(Path::new(&project.path))?;
        bhippi_git::delete_branch(&repo, &branch)?;
    }
    Ok(())
}

/// Where the chat's agent should run: the project folder for shared chats, or
/// the same folder inside the chat's worktree.
pub fn chat_cwd(
    store: &SharedStore,
    chat_id: &str,
    project: &Project,
) -> Result<PathBuf, WorktreeError> {
    let workspace = lock(store).chat_workspace(chat_id)?;
    match (workspace.mode, workspace.worktree_path) {
        (WorkspaceMode::Worktree, Some(path)) => {
            Ok(path.join(bhippi_git::path_in_repo(Path::new(&project.path))?))
        }
        _ => Ok(PathBuf::from(&project.path)),
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;
    use std::sync::{Arc, Mutex};

    use bhippi_store::Store;

    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let dir = std::env::temp_dir()
                .join(format!("bhippi-core-wt-{}", uuid::Uuid::new_v4().simple()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn git(dir: &Path, args: &[&str]) {
        let out = Command::new("git").arg("-C").arg(dir).args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }

    fn repo(tmp: &TempDir, commit: bool) -> PathBuf {
        let repo = tmp.0.join("My Repo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "--quiet", "-b", "main"]);
        git(&repo, &["config", "user.name", "Bhippi Test"]);
        git(&repo, &["config", "user.email", "test@example.invalid"]);
        git(&repo, &["config", "commit.gpgsign", "false"]);
        if commit {
            std::fs::create_dir_all(repo.join("web")).unwrap();
            std::fs::write(repo.join("web").join("index.html"), "hi").unwrap();
            git(&repo, &["add", "."]);
            git(&repo, &["commit", "--quiet", "-m", "first"]);
        }
        repo
    }

    fn shared(store: Store) -> SharedStore {
        Arc::new(Mutex::new(store))
    }

    #[test]
    fn slugs_are_lowercase_ascii_with_single_dashes() {
        assert_eq!(slug("Sun"), "sun");
        assert_eq!(slug("Sun 2"), "sun-2");
        assert_eq!(slug("  My App (old)!! "), "my-app-old");
        assert_eq!(slug("Café__Bar"), "caf-bar");
        assert_eq!(slug("!!!"), "chat");
    }

    #[test]
    fn taken_names_get_a_number() {
        let taken = ["sun", "sun-2", "mars"];
        let pick = |base: &str| pick_name(base, |n| Ok(taken.contains(&n))).unwrap();
        assert_eq!(pick("venus"), "venus");
        assert_eq!(pick("sun"), "sun-3");
        assert_eq!(pick("mars"), "mars-2");
    }

    #[test]
    fn project_folders_combine_the_name_and_a_short_id() {
        let project = Project {
            id: "1a2b3c4d-5e6f-0000-0000-000000000000".into(),
            name: "My App".into(),
            path: r"D:\x\My App".into(),
            created_at: 0,
        };
        assert_eq!(
            project_worktrees_dir(Path::new(r"C:\wt"), &project),
            Path::new(r"C:\wt").join("my-app-1a2b3c4d")
        );
    }

    #[test]
    fn a_worktree_is_created_recorded_read_back_and_removed() {
        let tmp = TempDir::new();
        let repo = repo(&tmp, true);
        let root = tmp.0.join("worktrees");
        let mut store = Store::open_in_memory().unwrap();
        let project = store.add_project(repo.to_str().unwrap()).unwrap();
        let sun = store.create_chat(&project.id, "claude").unwrap();
        let mercury = store.create_chat(&project.id, "claude").unwrap();
        let store = shared(store);

        let wt = prepare_worktree(&store, &sun, &project, &root).unwrap();
        let dir = project_worktrees_dir(&root, &project);
        assert!(dir.file_name().unwrap().to_str().unwrap().starts_with("my-repo-"));
        assert_eq!(wt.path, dir.join("sun"));
        // The planet names the folder only; the branch waits for the work.
        assert_eq!(wt.branch, placeholder_branch("", &sun.id));
        assert!(!wt.branch.contains("sun"));
        assert_eq!(wt.cwd, wt.path);
        assert!(wt.path.join("web").join("index.html").exists());
        assert_eq!(bhippi_git::current_branch(&wt.path).unwrap(), Some(wt.branch.clone()));

        let ws = lock(&store).chat_workspace(&sun.id).unwrap();
        assert_eq!(ws.mode, WorkspaceMode::Worktree);
        assert_eq!(ws.worktree_path.as_deref(), Some(wt.path.as_path()));
        assert_eq!(ws.branch.as_deref(), Some(wt.branch.as_str()));
        let listed = lock(&store).list_chats().unwrap();
        assert_eq!(listed[0].branch.as_deref(), Some(wt.branch.as_str()));
        assert_eq!(listed[1].workspace, WorkspaceMode::Shared);
        assert_eq!(chat_cwd(&store, &sun.id, &project).unwrap(), wt.path);
        assert_eq!(chat_cwd(&store, &mercury.id, &project).unwrap(), PathBuf::from(&project.path));

        assert!(matches!(
            prepare_worktree(&store, &sun, &project, &root),
            Err(WorktreeError::AlreadyWorktree)
        ));

        // A folder taken outside Bhippi pushes the folder name along.
        std::fs::create_dir_all(dir.join("mercury")).unwrap();
        let wt2 = prepare_worktree(&store, &mercury, &project, &root).unwrap();
        assert_eq!(wt2.path, dir.join("mercury-2"));
        assert_eq!(wt2.branch, placeholder_branch("", &mercury.id));

        // Uncommitted work blocks removal unless forced; the branch survives.
        std::fs::write(wt.path.join("draft.txt"), "wip").unwrap();
        assert!(matches!(
            remove_chat_worktree(&store, &sun.id, &project, false),
            Err(WorktreeError::UncommittedChanges(_))
        ));
        assert!(wt.path.exists());
        remove_chat_worktree(&store, &sun.id, &project, true).unwrap();
        assert!(!wt.path.exists());
        assert_eq!(lock(&store).chat_workspace(&sun.id).unwrap().mode, WorkspaceMode::Shared);
        assert!(bhippi_git::branch_exists(&repo, &wt.branch).unwrap());
        assert!(matches!(
            remove_chat_worktree(&store, &sun.id, &project, false),
            Err(WorktreeError::NotAWorktree)
        ));

        // A clean worktree whose folder was deleted by hand is just forgotten.
        std::fs::remove_dir_all(&wt2.path).unwrap();
        remove_chat_worktree(&store, &mercury.id, &project, false).unwrap();

        // Removing with "also delete branch" takes the branch too.
        let venus = lock(&store).create_chat(&project.id, "claude").unwrap();
        let wt3 = prepare_worktree(&store, &venus, &project, &root).unwrap();
        assert!(bhippi_git::branch_exists(&repo, &wt3.branch).unwrap());
        remove_chat_worktree_and_branch(&store, &venus.id, &project, false, true).unwrap();
        assert!(!wt3.path.exists());
        assert!(!bhippi_git::branch_exists(&repo, &wt3.branch).unwrap());
        assert!(lock(&store).archived_worktree_chats().unwrap().is_empty());
    }

    #[test]
    fn an_archived_chats_worktree_stays_and_its_planet_gets_a_new_name() {
        let tmp = TempDir::new();
        let repo = repo(&tmp, true);
        let root = tmp.0.join("worktrees");
        let mut store = Store::open_in_memory().unwrap();
        let project = store.add_project(repo.to_str().unwrap()).unwrap();
        let first = store.create_chat(&project.id, "claude").unwrap();
        let store = shared(store);
        let old = prepare_worktree(&store, &first, &project, &root).unwrap();

        lock(&store).archive_chat(&first.id).unwrap();
        let kept = lock(&store).archived_worktree_chats().unwrap();
        assert_eq!(kept.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), [first.id.as_str()]);
        assert!(old.path.exists());
        let again = lock(&store).create_chat(&project.id, "claude").unwrap();
        assert_eq!(again.planet_name, "Sun");
        let new = prepare_worktree(&store, &again, &project, &root).unwrap();
        assert_eq!(new.branch, placeholder_branch("", &again.id));
        assert_eq!(new.path, project_worktrees_dir(&root, &project).join("sun-2"));
        assert_eq!(lock(&store).count_active_chats_in_project(&project.id).unwrap(), 1);
    }

    #[test]
    fn a_project_in_a_subfolder_runs_in_the_same_subfolder_of_the_worktree() {
        let tmp = TempDir::new();
        let repo = repo(&tmp, true);
        let mut store = Store::open_in_memory().unwrap();
        let project = store.add_project(repo.join("web").to_str().unwrap()).unwrap();
        let chat = store.create_chat(&project.id, "claude").unwrap();
        let store = shared(store);

        let wt = prepare_worktree(&store, &chat, &project, &tmp.0.join("wts")).unwrap();
        assert_eq!(wt.cwd, wt.path.join("web"));
        assert!(wt.cwd.join("index.html").exists());
        assert_eq!(chat_cwd(&store, &chat.id, &project).unwrap(), wt.cwd);
    }

    #[test]
    fn a_repository_without_commits_or_no_repository_is_refused() {
        let tmp = TempDir::new();
        let repo = repo(&tmp, false);
        let mut store = Store::open_in_memory().unwrap();
        let project = store.add_project(repo.to_str().unwrap()).unwrap();
        let plain = tmp.0.join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        let plain_project = store.add_project(plain.to_str().unwrap()).unwrap();
        let chat = store.create_chat(&project.id, "claude").unwrap();
        let store = shared(store);
        let root = tmp.0.join("wts");

        assert!(matches!(
            prepare_worktree(&store, &chat, &project, &root),
            Err(WorktreeError::Git(GitError::NoCommits))
        ));
        assert!(matches!(
            prepare_worktree(&store, &chat, &plain_project, &root),
            Err(WorktreeError::Git(GitError::NotARepo(_)))
        ));
        assert_eq!(lock(&store).chat_workspace(&chat.id).unwrap().mode, WorkspaceMode::Shared);
        assert!(!root.exists());
    }

    #[test]
    fn branch_prefixes_are_cleaned() {
        assert_eq!(normalize_branch_prefix("bhippi/"), "bhippi/");
        assert_eq!(normalize_branch_prefix("  my team/ "), "my-team/");
        assert_eq!(normalize_branch_prefix("/a..b//c~"), "a.b/c-");
        assert_eq!(normalize_branch_prefix(""), "");
        assert_eq!(normalize_branch_prefix("wip-"), "wip-");
    }

    #[test]
    fn worktree_branches_use_the_saved_prefix() {
        let tmp = TempDir::new();
        let repo = repo(&tmp, true);
        let mut store = Store::open_in_memory().unwrap();
        let project = store.add_project(repo.to_str().unwrap()).unwrap();
        let chat = store.create_chat(&project.id, "demo").unwrap();
        store.set_setting(BRANCH_PREFIX_KEY, "agents/").unwrap();
        let store = shared(store);
        let wt = prepare_worktree(&store, &chat, &project, &tmp.0.join("wts")).unwrap();
        assert!(wt.branch.starts_with("agents/"), "{}", wt.branch);
        assert!(bhippi_git::branch_exists(&repo, &wt.branch).unwrap());
    }

    #[test]
    fn a_placeholder_branch_is_named_for_the_work_once_and_only_once() {
        let tmp = TempDir::new();
        let repo = repo(&tmp, true);
        let mut store = Store::open_in_memory().unwrap();
        let project = store.add_project(repo.to_str().unwrap()).unwrap();
        let chat = store.create_chat(&project.id, "claude").unwrap();
        let other = store.create_chat(&project.id, "claude").unwrap();
        let store = shared(store);
        let wt = prepare_worktree(&store, &chat, &project, &tmp.0.join("wts")).unwrap();
        assert!(has_placeholder_branch(&store, &chat.id));
        assert!(!has_placeholder_branch(&store, &other.id), "a shared chat has no branch");

        let named =
            rename_placeholder_branch(&store, &chat.id, "fix/hook-reads-file-path").unwrap();
        assert_eq!(named.as_deref(), Some("fix/hook-reads-file-path"));
        assert_eq!(
            bhippi_git::current_branch(&wt.path).unwrap().as_deref(),
            Some("fix/hook-reads-file-path")
        );
        assert_eq!(
            lock(&store).chat_workspace(&chat.id).unwrap().branch.as_deref(),
            Some("fix/hook-reads-file-path")
        );
        assert!(!bhippi_git::branch_exists(&repo, &placeholder_branch("", &chat.id)).unwrap());
        // Named once: a later rename leaves it alone.
        assert!(!has_placeholder_branch(&store, &chat.id));
        assert_eq!(rename_placeholder_branch(&store, &chat.id, "feat/other").unwrap(), None);

        // A taken name gets -2.
        let third = lock(&store).create_chat(&project.id, "claude").unwrap();
        prepare_worktree(&store, &third, &project, &tmp.0.join("wts")).unwrap();
        let again =
            rename_placeholder_branch(&store, &third.id, "fix/hook-reads-file-path").unwrap();
        assert_eq!(again.as_deref(), Some("fix/hook-reads-file-path-2"));
    }

    #[test]
    fn a_models_answer_is_cleaned_or_refused() {
        assert_eq!(
            clean_branch_answer("fix/hook-reads-file-path").as_deref(),
            Some("fix/hook-reads-file-path")
        );
        assert_eq!(
            clean_branch_answer("`feat/date-column`.\n").as_deref(),
            Some("feat/date-column")
        );
        assert_eq!(clean_branch_answer("  Docs/User-Guide  ").as_deref(), Some("docs/user-guide"));
        assert_eq!(clean_branch_answer("Here is a name: fix/x"), None);
        assert_eq!(clean_branch_answer("wip/thing"), None);
        assert_eq!(clean_branch_answer("fix/two words"), None);
        assert_eq!(clean_branch_answer("fix/"), None);
        assert_eq!(clean_branch_answer(""), None);
        let long = format!("feat/{}", "a".repeat(60));
        assert_eq!(clean_branch_answer(&long), None);
    }

    #[test]
    fn without_a_model_the_requests_words_name_the_branch() {
        assert_eq!(
            task_branch_name("The format hook isn't firing after edits. Find out why and fix it.")
                .as_deref(),
            Some("fix/format-hook-firing-after-edits")
        );
        assert_eq!(
            task_branch_name("Add a date column to the CSV import").as_deref(),
            Some("feat/date-column-csv-import")
        );
        assert_eq!(task_branch_name("Update the README").as_deref(), Some("docs/readme"));
        assert_eq!(task_branch_name("?? !!"), None);
        let prompt = branch_name_prompt("Fix the hook", "It reads file_path now");
        assert!(prompt.contains("Fix the hook") && prompt.contains("file_path"));
    }
}
