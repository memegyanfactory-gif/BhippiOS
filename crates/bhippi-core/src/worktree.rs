//! Per-chat git worktrees: naming, creation, removal, and where the agent runs.
//!
//! These functions run git and block; call them off the UI thread. The store
//! lock is held only for the store reads and writes, never while git runs.

use std::path::{Path, PathBuf};

use bhippi_git::GitError;
pub use bhippi_git::WorktreeState;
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
    /// The folder is there but no longer a valid git worktree, so git cannot
    /// tell what in it is uncommitted: removing it needs "Discard".
    #[error(
        "{} is no longer a valid git worktree ({reason}); Bhippi can't tell what in it is \
         uncommitted, so tick \"Discard\" to delete it",
        path.display()
    )]
    BrokenWorktree { path: PathBuf, reason: String },
    #[error("{} is not a worktree of this project", .0.display())]
    UnknownWorktree(PathBuf),
    #[error("{} was created by Bhippi for a chat; start a chat there instead", .0.display())]
    BhippiWorktree(PathBuf),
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

/// What the "Remove worktree?" dialog needs to know before it asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeCheck {
    pub path: PathBuf,
    pub branch: Option<String>,
    pub state: WorktreeState,
    /// Uncommitted or untracked changes. Always true for a broken worktree:
    /// git cannot tell, so its whole folder counts as uncommitted.
    pub dirty: bool,
    /// The user's own worktree (attached with "Work in …"): never deleted.
    pub external: bool,
    /// Where the branch is checked out, other than this worktree.
    pub branch_elsewhere: Option<PathBuf>,
    /// Other chats (planet names) recorded in the same worktree.
    pub shared_with: Vec<String>,
}

/// Looks at the chat's worktree: is it healthy, broken or gone, does it hold
/// uncommitted work, and is its branch checked out somewhere else.
pub fn check_chat_worktree(
    store: &SharedStore,
    chat_id: &str,
    project: &Project,
) -> Result<WorktreeCheck, WorktreeError> {
    let workspace = lock(store).chat_workspace(chat_id)?;
    let (WorkspaceMode::Worktree, Some(path)) = (workspace.mode, workspace.worktree_path) else {
        return Err(WorktreeError::NotAWorktree);
    };
    let shared_with =
        lock(store).chats_in_worktree(&path, chat_id)?.into_iter().map(|c| c.planet_name).collect();
    let repo = bhippi_git::repo_root(Path::new(&project.path))?;
    let state = bhippi_git::worktree_state(&repo, &path)?;
    let dirty = match &state {
        WorktreeState::Healthy { .. } => bhippi_git::has_uncommitted_changes(&path)?,
        WorktreeState::Broken { .. } => true,
        WorktreeState::FolderMissing => false,
    };
    let branch_elsewhere = match &workspace.branch {
        Some(branch) => bhippi_git::branch_checked_out_elsewhere(&repo, branch, &path)?,
        None => None,
    };
    Ok(WorktreeCheck {
        path,
        branch: workspace.branch,
        state,
        dirty,
        external: workspace.external,
        branch_elsewhere,
        shared_with,
    })
}

/// What removing a worktree did besides the obvious, for the user.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoveOutcome {
    /// Things to tell the user ("Branch x is checked out in …, so it was kept").
    pub notes: Vec<String>,
    /// Only the chat left the worktree; its folder was not touched (the
    /// user's own worktree, or another chat still works there).
    pub folder_kept: bool,
}

/// Removes the chat's worktree folder and puts the chat back in the shared
/// project folder. Refuses when the worktree holds uncommitted or untracked
/// changes, unless `force`. A folder that is no longer a valid worktree (its
/// `.git` file gone, or git no longer listing it) counts as uncommitted, so it
/// also needs `force`; it is then cleared without git (prune, drop the stale
/// registration, delete the folder). A worktree whose folder is already gone
/// is just forgotten. The branch is always kept. The user's own worktrees,
/// and worktrees another chat still works in, are never deleted: the chat
/// only leaves them.
pub fn remove_chat_worktree(
    store: &SharedStore,
    chat_id: &str,
    project: &Project,
    force: bool,
) -> Result<RemoveOutcome, WorktreeError> {
    let workspace = lock(store).chat_workspace(chat_id)?;
    let (WorkspaceMode::Worktree, Some(path)) = (workspace.mode, workspace.worktree_path) else {
        return Err(WorktreeError::NotAWorktree);
    };
    if workspace.external {
        lock(store).clear_chat_worktree(chat_id)?;
        return Ok(RemoveOutcome {
            notes: vec![format!(
                "{} is your own worktree, so it was left as it is.",
                path.display()
            )],
            folder_kept: true,
        });
    }
    let others = lock(store).chats_in_worktree(&path, chat_id)?;
    if let Some(other) = others.first() {
        lock(store).clear_chat_worktree(chat_id)?;
        return Ok(RemoveOutcome {
            notes: vec![format!(
                "{} still works in this worktree, so it was kept.",
                other.planet_name
            )],
            folder_kept: true,
        });
    }
    let repo = bhippi_git::repo_root(Path::new(&project.path))?;
    match bhippi_git::worktree_state(&repo, &path)? {
        WorktreeState::FolderMissing => {}
        WorktreeState::Broken { reason } => {
            if !force {
                return Err(WorktreeError::BrokenWorktree { path, reason });
            }
        }
        WorktreeState::Healthy { .. } => {
            if !force && bhippi_git::has_uncommitted_changes(&path)? {
                return Err(WorktreeError::UncommittedChanges(path));
            }
        }
    }
    // The transcript may show images from this folder: keep copies so the
    // previews still work once it is gone.
    if path.exists() {
        bhippi_protocol::keep_worktree_images(&path);
    }
    bhippi_git::force_remove_worktree(&repo, &path)?;
    lock(store).clear_chat_worktree(chat_id)?;
    Ok(RemoveOutcome::default())
}

/// [`remove_chat_worktree`], then, when `delete_branch`, also deletes the
/// chat's branch (its commits are lost unless another branch has them). A
/// branch checked out in another worktree is kept, and the outcome says so.
pub fn remove_chat_worktree_and_branch(
    store: &SharedStore,
    chat_id: &str,
    project: &Project,
    force: bool,
    delete_branch: bool,
) -> Result<RemoveOutcome, WorktreeError> {
    let workspace = lock(store).chat_workspace(chat_id)?;
    let mut outcome = remove_chat_worktree(store, chat_id, project, force)?;
    let (true, false, Some(branch)) = (delete_branch, outcome.folder_kept, workspace.branch) else {
        return Ok(outcome);
    };
    let repo = bhippi_git::repo_root(Path::new(&project.path))?;
    if !bhippi_git::branch_exists(&repo, &branch)? {
        return Ok(outcome);
    }
    let here = workspace.worktree_path.unwrap_or_default();
    if let Some(elsewhere) = bhippi_git::branch_checked_out_elsewhere(&repo, &branch, &here)? {
        outcome.notes.push(format!(
            "Branch {branch} is checked out in {}, so it was kept.",
            elsewhere.display()
        ));
        return Ok(outcome);
    }
    if let Err(err) = bhippi_git::delete_branch(&repo, &branch) {
        let text = err.to_string();
        outcome.notes.push(if text.contains("checked out") || text.contains("used by worktree") {
            format!("Branch {branch} is checked out in another worktree, so it was kept.")
        } else {
            format!("The worktree is gone, but branch {branch} could not be deleted: {text}")
        });
    }
    Ok(outcome)
}

/// The chat's recorded worktree folder, when it no longer exists (deleted or
/// moved outside Bhippi).
pub fn missing_worktree(store: &SharedStore, chat_id: &str) -> Option<PathBuf> {
    let workspace = lock(store).chat_workspace(chat_id).ok()?;
    match (workspace.mode, workspace.worktree_path) {
        (WorkspaceMode::Worktree, Some(path)) if !path.exists() => Some(path),
        _ => None,
    }
}

/// Recreates a chat's worktree whose folder was deleted or moved: the stale
/// registration is cleared and the chat's branch is checked out again at the
/// same place (a new branch from `HEAD` when the branch is gone too).
pub fn recreate_chat_worktree(
    store: &SharedStore,
    chat_id: &str,
    project: &Project,
) -> Result<ChatWorktree, WorktreeError> {
    let workspace = lock(store).chat_workspace(chat_id)?;
    let (WorkspaceMode::Worktree, Some(path), Some(branch)) =
        (workspace.mode, workspace.worktree_path, workspace.branch)
    else {
        return Err(WorktreeError::NotAWorktree);
    };
    let project_path = Path::new(&project.path);
    let repo = bhippi_git::repo_root(project_path)?;
    let cwd = path.join(bhippi_git::path_in_repo(project_path)?);
    if let WorktreeState::Healthy { .. } = bhippi_git::worktree_state(&repo, &path)? {
        return Ok(ChatWorktree { path, branch, cwd });
    }
    if path.exists() {
        return Err(GitError::PathExists(path).into());
    }
    // Forget the old registration (even a locked one) so the branch is free.
    bhippi_git::force_remove_worktree(&repo, &path)?;
    if bhippi_git::branch_exists(&repo, &branch)? {
        if let Some(elsewhere) = bhippi_git::branch_checked_out_elsewhere(&repo, &branch, &path)? {
            return Err(GitError::Failed {
                args: "worktree add".into(),
                code: None,
                stderr: format!("branch {branch} is checked out in {}", elsewhere.display()),
            }
            .into());
        }
        bhippi_git::add_worktree_for_branch(&repo, &path, &branch)?;
    } else {
        bhippi_git::create_worktree(&repo, &path, &branch, None)?;
    }
    Ok(ChatWorktree { path, branch, cwd })
}

/// Puts a chat whose worktree folder is gone back in the project folder,
/// clearing the stale registration. Nothing on disk is deleted.
pub fn use_project_folder(
    store: &SharedStore,
    chat_id: &str,
    project: &Project,
) -> Result<(), WorktreeError> {
    let workspace = lock(store).chat_workspace(chat_id)?;
    if let (WorkspaceMode::Worktree, Some(path)) = (workspace.mode, &workspace.worktree_path)
        && !path.exists()
        && !workspace.external
        && let Ok(repo) = bhippi_git::repo_root(Path::new(&project.path))
    {
        let _ = bhippi_git::force_remove_worktree(&repo, path);
    }
    lock(store).clear_chat_worktree(chat_id)?;
    Ok(())
}

/// A worktree of the project's repository that Bhippi did not create: the
/// user's own (e.g. `D:\Projects\X-feature` on `feature/x`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtherWorktree {
    pub path: PathBuf,
    pub branch: Option<String>,
    /// Where a chat working there runs (the project's folder inside it).
    pub cwd: PathBuf,
    /// Chats (id, planet name) already working there.
    pub used_by: Vec<(String, String)>,
    pub locked: bool,
    /// The newest commit there: (Unix seconds, subject line).
    pub last_commit: Option<(i64, String)>,
    /// Files changed there and not committed yet.
    pub uncommitted: usize,
}

impl OtherWorktree {
    /// Made by an agent tool rather than by hand: Claude Code's
    /// `.claude/worktrees/…` folders and `worktree-agent-…` branches.
    pub fn is_agent(&self) -> bool {
        let path = self.path.to_string_lossy().replace('\\', "/").to_lowercase();
        path.contains("/.claude/worktrees/")
            || self.branch.as_deref().is_some_and(|b| b.starts_with("worktree-agent-"))
    }

    /// A name a person reads: the branch or folder in words
    /// ("feat/chat-media-controls" → "Chat media controls"), or, when both
    /// are machine ids (`agent-a1b2c3…`), the newest commit's subject.
    pub fn display_name(&self) -> String {
        let folder = self.path.file_name().map(|f| f.to_string_lossy().into_owned());
        let from_branch = self.branch.as_deref().and_then(readable_name);
        let from_folder = folder.as_deref().and_then(readable_name);
        from_branch
            .or(from_folder)
            .or_else(|| self.last_commit.as_ref().map(|(_, s)| s.clone()))
            .or(folder)
            .unwrap_or_else(|| self.path.display().to_string())
    }

    /// The branch's kind prefix ("feat", "fix", "docs"), if it has one.
    pub fn branch_kind(&self) -> Option<&str> {
        let (kind, rest) = self.branch.as_deref()?.split_once('/')?;
        (!kind.is_empty() && !rest.is_empty() && kind.len() <= 12).then_some(kind)
    }

    /// "feature/x (D:\Projects\X-feature)".
    pub fn label(&self) -> String {
        format!("{} ({})", self.branch.as_deref().unwrap_or("detached HEAD"), self.path.display())
    }
}

/// `name` in words, or `None` when it is a machine id: the last path part,
/// without a kind prefix or a trailing hash, dashes and underscores as
/// spaces, first letter capitalised.
fn readable_name(name: &str) -> Option<String> {
    let last = name.rsplit('/').next().unwrap_or(name);
    let mut words: Vec<&str> = last.split(['-', '_', ' ']).filter(|w| !w.is_empty()).collect();
    let hashy = |w: &str| {
        w.len() >= 6
            && w.chars().all(|c| c.is_ascii_hexdigit())
            && w.chars().any(|c| c.is_ascii_digit())
            || w.len() >= 12
                && w.chars().all(|c| c.is_ascii_alphanumeric())
                && w.chars().filter(char::is_ascii_digit).count() >= 4
    };
    while words.last().is_some_and(|w| hashy(w)) {
        words.pop();
    }
    while words
        .first()
        .is_some_and(|w| matches!(w.to_ascii_lowercase().as_str(), "worktree" | "wt"))
    {
        words.remove(0);
    }
    // What is left of `agent-a1b2…` or `new-chat-9aee…` says nothing.
    let generic = ["agent", "new", "chat", "tmp", "temp", "wip"];
    if words.is_empty() || words.iter().all(|w| generic.contains(&w.to_ascii_lowercase().as_str()))
    {
        return None;
    }
    let text = words.join(" ");
    let mut chars = text.chars();
    let first = chars.next()?;
    Some(first.to_uppercase().chain(chars).collect())
}

/// The repository's other worktrees: every linked worktree except the ones
/// Bhippi made for chats (under `worktrees_root`, or recorded on a chat), and
/// except stale or bare ones.
pub fn other_worktrees(
    store: &SharedStore,
    project: &Project,
    worktrees_root: Option<&Path>,
) -> Result<Vec<OtherWorktree>, WorktreeError> {
    let project_path = Path::new(&project.path);
    let repo = bhippi_git::repo_root(project_path)?;
    let inside = bhippi_git::path_in_repo(project_path)?;
    let recorded = lock(store).recorded_worktrees()?;
    let root = worktrees_root.and_then(|r| r.canonicalize().ok());
    let mut out = Vec::new();
    for entry in bhippi_git::list_worktrees(&repo)? {
        if entry.main || entry.bare || entry.prunable || !entry.path.exists() {
            continue;
        }
        if bhippi_git::same_path(&entry.path, &repo) {
            continue;
        }
        let under_root = root
            .as_ref()
            .is_some_and(|root| entry.path.canonicalize().is_ok_and(|p| p.starts_with(root)));
        let ours = recorded
            .iter()
            .any(|(path, external)| !external && bhippi_git::same_path(path, &entry.path));
        if under_root || ours {
            continue;
        }
        let used_by = lock(store)
            .chats_in_worktree(&entry.path, "")?
            .into_iter()
            .filter(|c| !c.archived)
            .map(|c| (c.id, c.planet_name))
            .collect();
        let last_commit = bhippi_git::last_commit(&entry.path).ok().flatten();
        let uncommitted = bhippi_git::uncommitted_count(&entry.path).unwrap_or(0);
        out.push(OtherWorktree {
            cwd: entry.path.join(&inside),
            path: entry.path,
            branch: entry.branch,
            used_by,
            locked: entry.locked.is_some(),
            last_commit,
            uncommitted,
        });
    }
    Ok(out)
}

/// Branch names too common to mean "that worktree" when a message names them.
const COMMON_BRANCHES: &[&str] = &["main", "master", "develop", "dev", "trunk", "head"];

/// Whether `needle` appears in `hay` as a whole word (not inside a longer
/// name). Both lowercase.
fn has_token(hay: &str, needle: &str) -> bool {
    let part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.');
    let mut from = 0;
    while let Some(at) = hay[from..].find(needle) {
        let start = from + at;
        let end = start + needle.len();
        let before = hay[..start].chars().next_back().is_none_or(|c| !part(c));
        // A trailing full stop or comma ends a sentence, not the name.
        let after = hay[end..].chars().next();
        let after_ok = match after {
            None => true,
            Some('.' | ',') => hay[end + 1..].chars().next().is_none_or(|c| !part(c)),
            Some(c) => !part(c),
        };
        if before && after_ok {
            return true;
        }
        from = start + 1;
    }
    false
}

/// The worktree a message clearly targets: it names the worktree's branch
/// (`feature/x`), its full folder path, or its folder name (`X-feature`).
pub fn match_worktree_request<'a>(
    text: &str,
    worktrees: &'a [OtherWorktree],
) -> Option<&'a OtherWorktree> {
    let hay = text.to_lowercase().replace('\\', "/");
    worktrees.iter().find(|w| {
        let by_branch = w.branch.as_deref().is_some_and(|b| {
            let b = b.to_lowercase();
            b.len() >= 3 && !COMMON_BRANCHES.contains(&b.as_str()) && has_token(&hay, &b)
        });
        let full = w.path.to_string_lossy().to_lowercase().replace('\\', "/");
        let by_path = hay.contains(full.trim_end_matches('/'));
        let by_folder = w
            .path
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .is_some_and(|n| n.len() >= 4 && has_token(&hay, &n));
        by_branch || by_path || by_folder
    })
}

/// What attaching a chat to the user's worktree did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachOutcome {
    pub worktree: ChatWorktree,
    /// Other chats (planet names) that already work there.
    pub shared_with: Vec<String>,
}

/// Puts the chat in one of the user's own worktrees ([`other_worktrees`])
/// instead of a worktree of its own. A chat still on its untouched
/// placeholder worktree gives that one up (deleted, it held nothing); a chat
/// whose own worktree holds work is refused. The user's worktree is recorded
/// as theirs, so Bhippi never deletes it.
pub fn attach_worktree(
    store: &SharedStore,
    chat_id: &str,
    project: &Project,
    path: &Path,
    worktrees_root: Option<&Path>,
) -> Result<AttachOutcome, WorktreeError> {
    let others = other_worktrees(store, project, worktrees_root)?;
    let Some(target) = others.iter().find(|w| bhippi_git::same_path(&w.path, path)) else {
        let repo = bhippi_git::repo_root(Path::new(&project.path))?;
        let known = bhippi_git::list_worktrees(&repo)?
            .iter()
            .any(|w| !w.main && bhippi_git::same_path(&w.path, path));
        return Err(if known {
            WorktreeError::BhippiWorktree(path.to_path_buf())
        } else {
            WorktreeError::UnknownWorktree(path.to_path_buf())
        });
    };
    let workspace = lock(store).chat_workspace(chat_id)?;
    if let (WorkspaceMode::Worktree, Some(own), false) =
        (workspace.mode, &workspace.worktree_path, workspace.external)
    {
        let untouched = has_placeholder_branch(store, chat_id)
            && lock(store).chats_in_worktree(own, chat_id)?.is_empty()
            && (!own.exists() || !bhippi_git::has_uncommitted_changes(own).unwrap_or(true));
        if !untouched {
            return Err(WorktreeError::AlreadyWorktree);
        }
        let repo = bhippi_git::repo_root(Path::new(&project.path))?;
        bhippi_git::force_remove_worktree(&repo, own)?;
        if let Some(branch) = &workspace.branch {
            // Only when no commit would be lost.
            let _ = bhippi_git::delete_merged_branch(&repo, branch);
        }
    }
    let branch = target.branch.clone().unwrap_or_else(|| "HEAD".into());
    lock(store).set_chat_external_worktree(chat_id, &target.path, &branch)?;
    Ok(AttachOutcome {
        worktree: ChatWorktree { path: target.path.clone(), branch, cwd: target.cwd.clone() },
        shared_with: target
            .used_by
            .iter()
            .filter(|(id, _)| id != chat_id)
            .map(|(_, name)| name.clone())
            .collect(),
    })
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

    #[test]
    fn worktrees_get_names_a_person_reads() {
        let wt = |path: &str, branch: Option<&str>| OtherWorktree {
            path: PathBuf::from(path),
            branch: branch.map(str::to_owned),
            cwd: PathBuf::from(path),
            used_by: Vec::new(),
            locked: false,
            last_commit: Some((0, "Add the FBX writer".into())),
            uncommitted: 0,
        };
        let feat = wt("C:/w/europa-media", Some("feat/chat-media-controls"));
        assert_eq!(feat.display_name(), "Chat media controls");
        assert_eq!(feat.branch_kind(), Some("feat"));
        assert!(!feat.is_agent());
        let agent = wt(
            "D:/P/.claude/worktrees/agent-a027fa6c396881869",
            Some("worktree-agent-a027fa6c396881869"),
        );
        assert_eq!(agent.display_name(), "Add the FBX writer");
        assert!(agent.is_agent());
        assert_eq!(agent.branch_kind(), None);
        let detached = wt("D:/P/.claude/worktrees/change-cards-once-9399f8", None);
        assert_eq!(detached.display_name(), "Change cards once");
        assert_eq!(wt("C:/w/uranus", Some("new-chat-9aeecc61")).display_name(), "Uranus");
    }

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

    /// A store with one git project and a chat in its own worktree.
    fn chat_in_worktree(tmp: &TempDir) -> (SharedStore, Project, Chat, ChatWorktree, PathBuf) {
        let repo = repo(tmp, true);
        let mut store = Store::open_in_memory().unwrap();
        let project = store.add_project(repo.to_str().unwrap()).unwrap();
        let chat = store.create_chat(&project.id, "claude").unwrap();
        let store = shared(store);
        let wt = prepare_worktree(&store, &chat, &project, &tmp.0.join("wts")).unwrap();
        (store, project, chat, wt, repo)
    }

    fn registered(repo: &Path, path: &Path) -> bool {
        bhippi_git::list_worktrees(repo)
            .unwrap()
            .iter()
            .any(|w| bhippi_git::same_path(&w.path, path))
    }

    #[test]
    fn a_worktree_without_its_git_file_needs_discard_and_is_then_removed() {
        let tmp = TempDir::new();
        let (store, project, chat, wt, repo) = chat_in_worktree(&tmp);
        std::fs::write(wt.path.join("draft.txt"), "wip").unwrap();
        std::fs::remove_file(wt.path.join(".git")).unwrap();

        let check = check_chat_worktree(&store, &chat.id, &project).unwrap();
        assert!(matches!(check.state, WorktreeState::Broken { .. }));
        assert!(check.dirty, "a broken worktree counts as uncommitted");

        // Without "Discard" nothing is deleted, and the reason is given.
        let err = remove_chat_worktree(&store, &chat.id, &project, false).unwrap_err();
        assert!(matches!(err, WorktreeError::BrokenWorktree { .. }));
        assert!(err.to_string().contains("Discard"), "{err}");
        assert!(wt.path.join("draft.txt").exists());

        // With it: registration and folder gone, branch kept.
        remove_chat_worktree_and_branch(&store, &chat.id, &project, true, false).unwrap();
        assert!(!wt.path.exists());
        assert!(!registered(&repo, &wt.path));
        assert!(bhippi_git::branch_exists(&repo, &wt.branch).unwrap());
        assert_eq!(lock(&store).chat_workspace(&chat.id).unwrap().mode, WorkspaceMode::Shared);
    }

    #[test]
    fn a_stale_registration_whose_folder_was_deleted_is_cleared() {
        let tmp = TempDir::new();
        let (store, project, chat, wt, repo) = chat_in_worktree(&tmp);
        bhippi_git::remove_dir_robust(&wt.path).unwrap();
        assert_eq!(missing_worktree(&store, &chat.id).as_deref(), Some(wt.path.as_path()));
        let check = check_chat_worktree(&store, &chat.id, &project).unwrap();
        assert_eq!(check.state, WorktreeState::FolderMissing);
        assert!(!check.dirty);
        remove_chat_worktree_and_branch(&store, &chat.id, &project, false, true).unwrap();
        assert!(!registered(&repo, &wt.path));
        assert!(!bhippi_git::branch_exists(&repo, &wt.branch).unwrap());
    }

    #[test]
    fn a_branch_checked_out_elsewhere_is_kept_and_the_user_told() {
        let tmp = TempDir::new();
        let (store, project, chat, wt, repo) = chat_in_worktree(&tmp);
        // The user checks the chat's branch out elsewhere (the chat's own
        // worktree is detached first, as git allows one checkout per branch).
        git(&wt.path, &["checkout", "--quiet", "--detach"]);
        let mine = tmp.0.join("mine");
        git(&repo, &["worktree", "add", "--quiet", mine.to_str().unwrap(), &wt.branch]);
        let check = check_chat_worktree(&store, &chat.id, &project).unwrap();
        assert!(bhippi_git::same_path(check.branch_elsewhere.as_deref().unwrap(), &mine));

        let outcome =
            remove_chat_worktree_and_branch(&store, &chat.id, &project, false, true).unwrap();
        assert!(!wt.path.exists());
        assert!(bhippi_git::branch_exists(&repo, &wt.branch).unwrap());
        assert_eq!(outcome.notes.len(), 1);
        assert!(outcome.notes[0].contains("checked out in"), "{:?}", outcome.notes);
        assert!(mine.join("web").exists(), "the other worktree is untouched");
    }

    #[test]
    fn a_locked_worktree_is_removed() {
        let tmp = TempDir::new();
        let (store, project, chat, wt, repo) = chat_in_worktree(&tmp);
        git(&repo, &["worktree", "lock", "--reason", "busy", wt.path.to_str().unwrap()]);
        let check = check_chat_worktree(&store, &chat.id, &project).unwrap();
        assert_eq!(check.state, WorktreeState::Healthy { locked: Some("busy".into()) });
        remove_chat_worktree(&store, &chat.id, &project, false).unwrap();
        assert!(!wt.path.exists() && !registered(&repo, &wt.path));
    }

    #[test]
    fn long_paths_and_read_only_files_in_the_folder_are_removed() {
        let tmp = TempDir::new();
        let (store, project, chat, wt, repo) = chat_in_worktree(&tmp);
        let mut deep = wt.path.clone();
        while deep.as_os_str().len() < 300 {
            deep = deep.join("node_modules-like-folder");
        }
        std::fs::create_dir_all(&deep).unwrap();
        let file = deep.join("ro.txt");
        std::fs::write(&file, "x").unwrap();
        let mut perms = std::fs::metadata(&file).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&file, perms).unwrap();
        remove_chat_worktree(&store, &chat.id, &project, true).unwrap();
        assert!(!wt.path.exists() && !registered(&repo, &wt.path));
    }

    #[test]
    fn a_worktree_another_chat_shares_or_the_users_own_is_never_deleted() {
        let tmp = TempDir::new();
        let (store, project, chat, wt, _repo) = chat_in_worktree(&tmp);
        let other = lock(&store).create_chat(&project.id, "claude").unwrap();
        lock(&store).share_workspace(&other.id, &chat.id).unwrap();
        let outcome = remove_chat_worktree(&store, &chat.id, &project, true).unwrap();
        assert!(outcome.folder_kept && wt.path.exists());
        assert!(outcome.notes[0].contains(&other.planet_name));
    }

    #[test]
    fn the_users_own_worktrees_are_found_matched_and_attached() {
        let tmp = TempDir::new();
        let (store, project, chat, wt, repo) = chat_in_worktree(&tmp);
        let mine = tmp.0.join("X-feature");
        git(&repo, &["worktree", "add", "--quiet", "-b", "feature/x", mine.to_str().unwrap()]);
        let root = tmp.0.join("wts");

        // Bhippi's own worktree is not listed; the user's is.
        let others = other_worktrees(&store, &project, Some(&root)).unwrap();
        assert_eq!(others.len(), 1, "{others:?}");
        assert!(bhippi_git::same_path(&others[0].path, &mine));
        assert_eq!(others[0].branch.as_deref(), Some("feature/x"));
        assert!(others[0].label().starts_with("feature/x ("));

        // A message that names the branch or the folder targets it.
        assert!(match_worktree_request("Finish the work on feature/x please", &others).is_some());
        assert!(match_worktree_request("look in x-feature.", &others).is_some());
        assert!(match_worktree_request(&format!("open {}", mine.display()), &others).is_some());
        assert!(match_worktree_request("make feature/xy work", &others).is_none());
        assert!(match_worktree_request("fix the login page", &others).is_none());

        // The chat's untouched placeholder worktree is given up for it.
        let outcome = attach_worktree(&store, &chat.id, &project, &mine, Some(&root)).unwrap();
        assert!(outcome.shared_with.is_empty());
        assert!(!wt.path.exists(), "the empty placeholder worktree was removed");
        assert!(!bhippi_git::branch_exists(&repo, &wt.branch).unwrap());
        let ws = lock(&store).chat_workspace(&chat.id).unwrap();
        assert!(ws.external);
        assert_eq!(ws.branch.as_deref(), Some("feature/x"));
        assert_eq!(chat_cwd(&store, &chat.id, &project).unwrap(), outcome.worktree.cwd);

        // A second chat joining hears who is already there.
        let second = lock(&store).create_chat(&project.id, "claude").unwrap();
        let joined = attach_worktree(&store, &second.id, &project, &mine, Some(&root)).unwrap();
        assert_eq!(joined.shared_with, vec![chat.planet_name.clone()]);

        // Removing either only leaves the user's worktree; it is never deleted.
        let outcome = remove_chat_worktree_and_branch(&store, &chat.id, &project, true, true);
        assert!(outcome.unwrap().folder_kept);
        let outcome = remove_chat_worktree_and_branch(&store, &second.id, &project, true, true);
        assert!(outcome.unwrap().folder_kept);
        assert!(mine.join("web").exists());
        assert!(bhippi_git::branch_exists(&repo, "feature/x").unwrap());

        // Bhippi's own worktrees and unknown folders cannot be attached.
        let third = lock(&store).create_chat(&project.id, "claude").unwrap();
        let theirs = prepare_worktree(&store, &third, &project, &root).unwrap();
        let fourth = lock(&store).create_chat(&project.id, "claude").unwrap();
        assert!(matches!(
            attach_worktree(&store, &fourth.id, &project, &theirs.path, Some(&root)),
            Err(WorktreeError::BhippiWorktree(_))
        ));
        assert!(matches!(
            attach_worktree(&store, &fourth.id, &project, &tmp.0.join("nope"), Some(&root)),
            Err(WorktreeError::UnknownWorktree(_))
        ));
        // A chat whose own worktree holds work is not moved.
        std::fs::write(theirs.path.join("wip.txt"), "x").unwrap();
        assert!(matches!(
            attach_worktree(&store, &third.id, &project, &mine, Some(&root)),
            Err(WorktreeError::AlreadyWorktree)
        ));
    }

    #[test]
    fn a_deleted_worktree_folder_is_recreated_or_given_up() {
        let tmp = TempDir::new();
        let (store, project, chat, wt, repo) = chat_in_worktree(&tmp);
        git(&wt.path, &["commit", "--quiet", "--allow-empty", "-m", "work"]);
        bhippi_git::remove_dir_robust(&wt.path).unwrap();
        let again = recreate_chat_worktree(&store, &chat.id, &project).unwrap();
        assert_eq!(again.path, wt.path);
        assert!(wt.path.join("web").join("index.html").exists());
        assert_eq!(bhippi_git::current_branch(&wt.path).unwrap(), Some(wt.branch.clone()));
        assert_eq!(missing_worktree(&store, &chat.id), None);

        bhippi_git::remove_dir_robust(&wt.path).unwrap();
        use_project_folder(&store, &chat.id, &project).unwrap();
        assert_eq!(lock(&store).chat_workspace(&chat.id).unwrap().mode, WorkspaceMode::Shared);
        assert!(!registered(&repo, &wt.path));
        assert!(bhippi_git::branch_exists(&repo, &wt.branch).unwrap(), "the branch is kept");
    }
}
