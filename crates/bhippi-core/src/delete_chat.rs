//! Deleting a chat for good, with what it left on disk: its worktree folder
//! (build files included), its code checkpoints, its agent's session files,
//! the images pasted into it and its working notes.
//!
//! What stays: the chat's git branch (its commits), the user's own worktrees,
//! a folder or image another chat still uses, and every attached file that
//! was not a pasted copy. Work that was never committed is only deleted when
//! the user said so (`discard`).

use std::path::{Path, PathBuf};
use std::time::Duration;

use bhippi_protocol::{AgentEvent, Project, WorkspaceMode};
use bhippi_store::StoreError;

use crate::checkpoints::Checkpoints;
use crate::rewind::FORK_KEY;
use crate::{
    SharedStore, WorktreeError, WorktreeState, check_chat_worktree, lock, remove_chat_worktree,
};

/// How often a folder still held by a program that is closing is tried again.
const TRIES: u32 = 5;
const WAIT: Duration = Duration::from_secs(1);

/// Deletes an agent's conversations by their ids.
pub type Forget = fn(&[String]) -> Result<(), String>;

/// Where a chat's files live besides its worktree.
#[derive(Debug, Clone, Default)]
pub struct ChatFilePlaces {
    pub checkpoints: Option<Checkpoints>,
    /// The agents' own folders (each account's, and the default ones).
    pub agent_homes: Vec<PathBuf>,
    /// Deletes the conversations with these ids that an agent keeps where
    /// only its own program reaches them (OpenCode's database).
    pub forget: Option<Forget>,
    /// Where pasted images are saved. Only files right inside it are deleted.
    pub pasted: Option<PathBuf>,
}

/// What deleting a chat will do to its folder, for the question asked first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatFolder {
    /// It has no folder of its own (or the folder is already gone).
    None,
    /// Its own worktree, which goes with it. `unsaved`: it holds work that
    /// was never committed (or git cannot tell).
    Goes { path: PathBuf, unsaved: bool },
    /// The user's own worktree, or one another chat works in: it stays.
    Stays { path: PathBuf },
}

/// What was deleted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeletedChat {
    /// The worktree folder that was deleted.
    pub folder: Option<PathBuf>,
    /// How much space the files took.
    pub bytes: u64,
    /// Files that could not be deleted (the chat itself is gone).
    pub left: Vec<PathBuf>,
}

#[derive(Debug, thiserror::Error)]
pub enum DeleteChatError {
    #[error("the chat's folder {} has work that was never committed", .0.display())]
    Unsaved(PathBuf),
    #[error("the chat's folder could not be deleted: {0}")]
    Folder(String),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Looks at the chat's folder before the user is asked. Runs git: keep it off
/// the UI thread.
pub fn chat_folder(store: &SharedStore, chat_id: &str, project: &Project) -> ChatFolder {
    match check_chat_worktree(store, chat_id, project) {
        Ok(check) if check.external || !check.shared_with.is_empty() => {
            ChatFolder::Stays { path: check.path }
        }
        Ok(check) if check.state == WorktreeState::FolderMissing => ChatFolder::None,
        Ok(check) => ChatFolder::Goes { path: check.path, unsaved: check.dirty },
        Err(WorktreeError::NotAWorktree) => ChatFolder::None,
        // The project's repository is gone, so git cannot say what is saved.
        Err(_) => match own_folder(store, chat_id, project) {
            Some(path) => ChatFolder::Goes { path, unsaved: true },
            None => ChatFolder::None,
        },
    }
}

/// The chat's worktree folder, when it is there and only this chat's.
fn own_folder(store: &SharedStore, chat_id: &str, project: &Project) -> Option<PathBuf> {
    let store = lock(store);
    let workspace = store.chat_workspace(chat_id).ok()?;
    let path = workspace.worktree_path.filter(|_| workspace.mode == WorkspaceMode::Worktree)?;
    let shared = !store.chats_in_worktree(&path, chat_id).ok()?.is_empty();
    // A folder with a whole repository in it is never a worktree of ours.
    let safe = path.is_dir()
        && !path.join(".git").is_dir()
        && !Path::new(&project.path).starts_with(&path);
    (!workspace.external && !shared && safe).then_some(path)
}

/// Deletes the chat, its history and its files. Close the chat first. Blocks
/// (a big folder takes a while): keep it off the UI thread.
///
/// The folder goes first. If it cannot, the chat is kept, so nothing is left
/// on disk that no chat points to.
pub fn delete_chat_and_files(
    store: &SharedStore,
    places: &ChatFilePlaces,
    chat_id: &str,
    project: &Project,
    discard: bool,
) -> Result<DeletedChat, DeleteChatError> {
    let mut done = DeletedChat::default();
    let mut files = own_files(store, places, chat_id)?;
    let sessions = own_sessions(store, chat_id)?;
    files.extend(own_notes(store, chat_id, project));
    files.extend(own_proof(store, chat_id, project));
    if let Some(path) = own_folder(store, chat_id, project) {
        let bytes = size(&path);
        remove_folder(store, chat_id, project, &path, discard)?;
        done.bytes += bytes;
        done.folder = Some(path);
    }
    {
        let mut store = lock(store);
        store.delete_chat(chat_id)?;
        let _ = store.delete_setting(&format!("{FORK_KEY}{chat_id}"));
    }
    places.forget_sessions(&sessions);
    for path in files {
        let bytes = size(&path);
        let gone = if path.is_dir() {
            bhippi_git::remove_dir_robust(&path)
        } else {
            std::fs::remove_file(&path)
        };
        match gone {
            Ok(()) => done.bytes += bytes,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => {
                log_line!("could not delete {}: {err}", path.display());
                done.left.push(path);
            }
        }
    }
    if let Some(checkpoints) = &places.checkpoints
        && let Err(err) = checkpoints.forget_chat(chat_id)
    {
        log_line!("could not delete the chat's checkpoints: {err}");
        done.left.push(checkpoints.root().to_path_buf());
    }
    Ok(done)
}

fn remove_folder(
    store: &SharedStore,
    chat_id: &str,
    project: &Project,
    path: &Path,
    mut discard: bool,
) -> Result<(), DeleteChatError> {
    let mut tries = 0;
    loop {
        // Asked before each try, while the folder is whole: only a sure "no
        // unsaved work" lets a try after a failed one force the deletion.
        let saved = !discard && nothing_unsaved(project, path);
        let failed = match remove_chat_worktree(store, chat_id, project, discard) {
            Ok(_) => return Ok(()),
            Err(
                WorktreeError::UncommittedChanges(path)
                | WorktreeError::BrokenWorktree { path, .. },
            ) => return Err(DeleteChatError::Unsaved(path)),
            Err(err) => err.to_string(),
        };
        // The project's repository is gone: nothing to unregister.
        if bhippi_git::repo_root(Path::new(&project.path)).is_err() {
            if !discard {
                return Err(DeleteChatError::Unsaved(path.to_path_buf()));
            }
            if bhippi_git::remove_dir_robust(path).is_ok() {
                return Ok(());
            }
        }
        tries += 1;
        if tries >= TRIES {
            return Err(DeleteChatError::Folder(failed));
        }
        // It has nothing unsaved and may now be half gone.
        discard |= saved;
        std::thread::sleep(WAIT);
    }
}

/// Git says for certain that the worktree holds no uncommitted work.
fn nothing_unsaved(project: &Project, path: &Path) -> bool {
    bhippi_git::repo_root(Path::new(&project.path))
        .and_then(|repo| bhippi_git::worktree_state(&repo, path))
        .is_ok_and(|state| matches!(state, WorktreeState::Healthy { .. }))
        && matches!(bhippi_git::has_uncommitted_changes(path), Ok(false))
}

/// The working notes of the chat's task, when no other chat (the one that
/// started the task, or one a hand-off gave it to) still reads them.
fn own_notes(store: &SharedStore, chat_id: &str, project: &Project) -> Option<PathBuf> {
    let store = lock(store);
    let task = crate::notes::task_of(&store, chat_id);
    let path = crate::notes::path(Path::new(&project.path), &task);
    (!crate::notes::read_by_others(&store, &task, chat_id) && path.is_file()).then_some(path)
}

/// The proof pictures of the chat's quality passes in the project folder
/// (a chat with its own folder keeps them there).
fn own_proof(store: &SharedStore, chat_id: &str, project: &Project) -> Option<PathBuf> {
    let chat = lock(store).chat(chat_id).ok()??;
    let path = Path::new(&project.path).join(crate::qp::proof_dir(&chat));
    path.is_dir().then_some(path)
}

/// What the chat's conversation left on disk (its agent's session files, the
/// images pasted into it) that no other chat needs: deleted with it when the
/// user clears the chat. Ask before its events are erased.
pub(crate) fn conversation_files(
    store: &SharedStore,
    places: &ChatFilePlaces,
    chat_id: &str,
) -> Vec<PathBuf> {
    own_files(store, places, chat_id).unwrap_or_else(|err| {
        log_line!("could not list the files of {chat_id}: {err}");
        Vec::new()
    })
}

/// The chat's session files and pasted images that no other chat needs.
fn own_files(
    store: &SharedStore,
    places: &ChatFilePlaces,
    chat_id: &str,
) -> Result<Vec<PathBuf>, StoreError> {
    let sessions = own_sessions(store, chat_id)?;
    let store = lock(store);
    let mut files = crate::session_files::session_paths(&places.agent_homes, &sessions);

    if let Some(pasted) = &places.pasted {
        for event in store.events_of_type(chat_id, "user-message")? {
            let AgentEvent::UserMessage { files: attached, .. } = event else { continue };
            for path in attached.into_iter().map(PathBuf::from) {
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
                if path.parent() == Some(pasted)
                    && path.is_file()
                    && !files.contains(&path)
                    && !store.mentioned_in_other_chat(chat_id, "user-message", name).unwrap_or(true)
                {
                    files.push(path);
                }
            }
        }
    }
    Ok(files)
}

/// The agent's own names for the chat's conversations, without those another
/// chat still needs.
pub(crate) fn own_sessions(store: &SharedStore, chat_id: &str) -> Result<Vec<String>, StoreError> {
    let store = lock(store);
    let mut sessions: Vec<String> = store
        .events_of_type(chat_id, "session-ready")?
        .into_iter()
        .filter_map(|event| match event {
            AgentEvent::SessionReady { native_session_id } => native_session_id,
            _ => None,
        })
        .chain(store.native_session_id(chat_id)?)
        .collect();
    sessions.sort();
    sessions.dedup();
    // A fork that has not started yet still has to copy its source's session.
    let waiting = store.settings_starting(FORK_KEY)?;
    let own_key = format!("{FORK_KEY}{chat_id}");
    sessions.retain(|id| {
        !waiting.iter().any(|(key, value)| *key != own_key && value.lines().next() == Some(id))
            && !store.mentioned_in_other_chat(chat_id, "session-ready", id).unwrap_or(true)
    });
    Ok(sessions)
}

impl ChatFilePlaces {
    /// Has an agent delete what only it can (see [`Self::forget`]).
    pub(crate) fn forget_sessions(&self, sessions: &[String]) {
        if let Some(Err(err)) = self.forget.map(|forget| forget(sessions)) {
            log_line!("a conversation stays in the agent's own files: {err}");
        }
    }
}

/// The size of a file, or of everything in a folder (links are not followed).
fn size(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return 0 };
    if !meta.is_dir() {
        return if meta.is_file() { meta.len() } else { 0 };
    }
    let Ok(entries) = std::fs::read_dir(path) else { return 0 };
    entries
        .flatten()
        .map(|entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => size(&entry.path()),
            // On Windows this comes with the folder listing: no extra read.
            Ok(kind) if kind.is_file() => entry.metadata().map_or(0, |m| m.len()),
            _ => 0,
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use std::process::Command;
    use std::sync::{Arc, Mutex};

    use bhippi_protocol::Chat;
    use bhippi_store::Store;

    use super::*;
    use crate::prepare_worktree;

    const SESSION: &str = "267c279e-b095-4173-988a-85ebfbce11cd";

    struct Setup {
        dir: PathBuf,
        store: SharedStore,
        project: Project,
        places: ChatFilePlaces,
    }

    impl Drop for Setup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn git(dir: &Path, args: &[&str]) {
        let out = Command::new("git").arg("-C").arg(dir).args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }

    fn setup() -> Setup {
        let dir = std::env::temp_dir().join(format!("bhippi-delete-{}", uuid::Uuid::new_v4()));
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "--quiet", "-b", "main"]);
        git(&repo, &["config", "user.name", "Bhippi Test"]);
        git(&repo, &["config", "user.email", "test@example.invalid"]);
        git(&repo, &["config", "commit.gpgsign", "false"]);
        std::fs::write(repo.join(".gitignore"), "target/\n").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "--quiet", "-m", "first"]);
        let store = Store::open_in_memory().unwrap();
        let project = store.add_project(repo.to_str().unwrap()).unwrap();
        let places = ChatFilePlaces {
            checkpoints: Some(Checkpoints::new(dir.join("checkpoints"))),
            agent_homes: vec![dir.join("home")],
            forget: None,
            pasted: Some(dir.join("pasted")),
        };
        Setup { store: Arc::new(Mutex::new(store)), project, places, dir }
    }

    impl Setup {
        fn chat(&self) -> Chat {
            lock(&self.store).create_chat(&self.project.id, "claude").unwrap()
        }

        fn file(&self, path: &str) -> PathBuf {
            let path = self.dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "0123456789").unwrap();
            path
        }

        fn worktree(&self, chat: &Chat) -> PathBuf {
            let root = self.dir.join("worktrees");
            prepare_worktree(&self.store, chat, &self.project, &root).unwrap().path
        }

        fn say(&self, chat: &Chat, files: &[&Path]) {
            let event = AgentEvent::UserMessage {
                message_id: "m1".into(),
                text: "look".into(),
                files: files.iter().map(|f| f.to_string_lossy().into_owned()).collect(),
            };
            lock(&self.store).append_event(&chat.id, &event).unwrap();
        }

        fn delete(&self, chat: &Chat, discard: bool) -> Result<DeletedChat, DeleteChatError> {
            delete_chat_and_files(&self.store, &self.places, &chat.id, &self.project, discard)
        }

        fn folder(&self, chat: &Chat) -> ChatFolder {
            chat_folder(&self.store, &chat.id, &self.project)
        }
    }

    #[test]
    fn notes_go_with_the_chat_unless_another_chat_reads_them() {
        let s = setup();
        let repo = PathBuf::from(&s.project.path);
        let notes = |chat: &Chat| {
            let path = crate::notes::path(&repo, &chat.id);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "# notes").unwrap();
            path
        };
        // Its own notes go.
        let alone = s.chat();
        let file = notes(&alone);
        s.delete(&alone, false).unwrap();
        assert!(!file.exists());
        // A chat it handed off to still reads them: they stay until the
        // task's last chat is deleted.
        let (first, next) = (s.chat(), s.chat());
        let file = notes(&first);
        crate::notes::inherit(&lock(&s.store), &next.id, &first.id);
        s.delete(&first, false).unwrap();
        assert!(file.exists());
        s.delete(&next, false).unwrap();
        assert!(!file.exists());
        // The other way round: the later chat goes first, the starter still reads.
        let (first, next) = (s.chat(), s.chat());
        let file = notes(&first);
        crate::notes::inherit(&lock(&s.store), &next.id, &first.id);
        s.delete(&next, false).unwrap();
        assert!(file.exists());
        s.delete(&first, false).unwrap();
        assert!(!file.exists());
    }

    #[test]
    fn proof_pictures_and_the_run_of_a_quality_pass_go_with_the_chat() {
        let s = setup();
        let (chat, other) = (s.chat(), s.chat());
        let proof = |chat: &Chat| {
            let dir = Path::new(&s.project.path).join(crate::qp::proof_dir(chat));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("before.png"), "png").unwrap();
            lock(&s.store).set_setting(&format!("qp:{}", chat.id), "{}").unwrap();
            dir
        };
        let (own, others) = (proof(&chat), proof(&other));
        s.delete(&chat, false).unwrap();
        assert!(!own.exists() && others.exists());
        let left = lock(&s.store).settings_starting("qp:").unwrap();
        assert_eq!(left.len(), 1, "{left:?}");
        assert!(left[0].0.ends_with(&other.id));
    }

    #[test]
    fn a_deleted_chat_leaves_nothing_on_disk() {
        let s = setup();
        let chat = s.chat();
        let folder = s.worktree(&chat);
        std::fs::create_dir_all(folder.join("target")).unwrap();
        std::fs::write(folder.join("target/build.out"), [0; 5000]).unwrap();
        let session = s.file(&format!("home/projects/work/{SESSION}.jsonl"));
        let memory = s.file("home/projects/work/memory/MEMORY.md");
        let (pasted, picked) = (s.file("pasted/pasted-1.png"), s.file("photos/cat.png"));
        s.say(&chat, &[&pasted, &picked]);
        let ready = AgentEvent::SessionReady { native_session_id: Some(SESSION.into()) };
        lock(&s.store).append_event(&chat.id, &ready).unwrap();
        let checkpoints = s.places.checkpoints.clone().unwrap();
        checkpoints.snapshot(&folder, &chat.id, "m1").unwrap();

        // Build files are ignored by git, so they are not unsaved work.
        assert_eq!(s.folder(&chat), ChatFolder::Goes { path: folder.clone(), unsaved: false });
        let done = s.delete(&chat, false).unwrap();
        assert_eq!(done.folder.as_ref(), Some(&folder));
        assert!(done.bytes > 5000 && done.left.is_empty(), "{done:?}");
        assert!(!folder.exists() && !session.exists() && !pasted.exists());
        assert_eq!(std::fs::read_dir(checkpoints.root()).unwrap().count(), 0);
        assert!(lock(&s.store).chat(&chat.id).unwrap().is_none());
        // The user's own picture and the agent's memory are not the chat's.
        assert!(picked.exists() && memory.exists());
    }

    #[test]
    fn work_that_was_never_committed_is_only_deleted_when_the_user_says_so() {
        let s = setup();
        let chat = s.chat();
        let folder = s.worktree(&chat);
        std::fs::write(folder.join("draft.txt"), "wip").unwrap();
        assert_eq!(s.folder(&chat), ChatFolder::Goes { path: folder.clone(), unsaved: true });
        assert!(matches!(s.delete(&chat, false), Err(DeleteChatError::Unsaved(_))));
        assert!(folder.join("draft.txt").exists());
        assert!(lock(&s.store).chat(&chat.id).unwrap().is_some());
        s.delete(&chat, true).unwrap();
        assert!(!folder.exists());
    }

    #[test]
    fn a_folder_git_cannot_check_is_never_forced_away() {
        let s = setup();
        let chat = s.chat();
        let path = s.worktree(&chat);
        std::fs::write(path.join("notes.txt"), "not saved anywhere else").unwrap();
        // `git status` fails on a damaged index; the worktree itself is fine.
        let index = std::fs::read_dir(s.dir.join("repo/.git/worktrees"))
            .unwrap()
            .flatten()
            .map(|e| e.path().join("index"))
            .next()
            .unwrap();
        std::fs::write(index, "damaged").unwrap();
        let refused = s.delete(&chat, false);
        assert!(matches!(refused, Err(DeleteChatError::Folder(_))), "{refused:?}");
        assert!(path.join("notes.txt").is_file());
        assert!(lock(&s.store).chat(&chat.id).unwrap().is_some());
        // The user's own "delete it anyway" still does.
        s.delete(&chat, true).unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn what_another_chat_still_uses_stays_until_that_chat_goes_too() {
        let s = setup();
        let (chat, fork) = (s.chat(), s.chat());
        let folder = s.worktree(&chat);
        lock(&s.store).share_workspace(&fork.id, &chat.id).unwrap();
        let pasted = s.file("pasted/pasted-1.png");
        let session = s.file(&format!("home/projects/work/{SESSION}.jsonl"));
        s.say(&chat, &[&pasted]);
        s.say(&fork, &[&pasted]);
        lock(&s.store).set_native_session_id(&chat.id, Some(SESSION)).unwrap();
        let key = format!("{FORK_KEY}{}", fork.id);
        lock(&s.store).set_setting(&key, &format!("{SESSION}\nm2")).unwrap();
        let checkpoints = s.places.checkpoints.clone().unwrap();
        checkpoints.snapshot(&folder, &chat.id, "m1").unwrap();
        checkpoints.snapshot(&folder, &fork.id, "m1").unwrap();

        assert_eq!(s.folder(&chat), ChatFolder::Stays { path: folder.clone() });
        let done = s.delete(&chat, false).unwrap();
        assert_eq!(done.folder, None);
        assert!(folder.exists() && pasted.exists() && session.exists());
        assert!(checkpoints.checkpoint(&folder, &chat.id, "m1").is_none());
        assert!(checkpoints.checkpoint(&folder, &fork.id, "m1").is_some());

        s.delete(&fork, false).unwrap();
        assert!(!folder.exists() && !pasted.exists());
    }

    #[test]
    fn the_users_own_folders_are_never_deleted() {
        let s = setup();
        // A chat in the project folder itself.
        let plain = s.chat();
        assert_eq!(s.folder(&plain), ChatFolder::None);
        s.delete(&plain, true).unwrap();
        assert!(Path::new(&s.project.path).join(".gitignore").exists());
        // A chat in a worktree the user made.
        let guest = s.chat();
        let own = s.dir.join("my-worktree");
        let repo = Path::new(&s.project.path);
        git(repo, &["worktree", "add", "--quiet", "-b", "mine", own.to_str().unwrap()]);
        lock(&s.store).set_chat_external_worktree(&guest.id, &own, "mine").unwrap();
        assert_eq!(s.folder(&guest), ChatFolder::Stays { path: own.clone() });
        s.delete(&guest, true).unwrap();
        assert!(own.join(".gitignore").exists());
    }

    #[test]
    fn a_chats_folder_goes_even_when_its_project_is_gone() {
        let s = setup();
        let chat = s.chat();
        let folder = s.worktree(&chat);
        bhippi_git::remove_dir_robust(Path::new(&s.project.path)).unwrap();
        assert_eq!(s.folder(&chat), ChatFolder::Goes { path: folder.clone(), unsaved: true });
        assert!(matches!(s.delete(&chat, false), Err(DeleteChatError::Unsaved(_))));
        s.delete(&chat, true).unwrap();
        assert!(!folder.exists());
    }
}
