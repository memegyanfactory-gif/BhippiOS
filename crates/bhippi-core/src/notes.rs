//! Working notes for long tasks (harness plan H3.1): a markdown file on disk
//! the agent writes facts into, each with its evidence, and reads back after
//! a compaction, a new session or a hand-off, instead of relying on what is
//! left of the chat history.
//!
//! One file per task, `<project>/.bhippi/notes/<task id>.md` (the folder is
//! kept out of git through `.git/info/exclude`). A task is the chat that
//! started it: a chat a hand-off started keeps its source's task (and file).
//! A file is made when a task proves long: a turn of [`LONG_TURN_SECS`] or
//! more that edited files (sub-chats included). From then on the agent gets
//! one line pointing at it: in the hand-off brief, and once per session
//! (again after a compaction, a summary restart or `/clear`).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use bhippi_protocol::AgentEvent;
use bhippi_store::Store;

/// A turn at least this long (that edited files) makes the task long.
pub const LONG_TURN_SECS: i64 = 120;
/// The same for a model on this PC, which takes minutes for what others do in
/// one: notes for a small task would only cost it more of them.
pub const LONG_LOCAL_TURN_SECS: i64 = 600;
/// Settings key prefix: `notes.task:<chat id>` = the task the chat continues.
const TASK_PREFIX: &str = "notes.task:";
/// The folder under the project, kept out of git.
const DIR: &str = ".bhippi/notes";

/// Chats whose current session has been told where the notes are.
static TOLD: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// How long a turn of this provider's chats is a long one.
pub(crate) fn long_turn_secs(agent_id: &str) -> i64 {
    if agent_id == "open-models" { LONG_LOCAL_TURN_SECS } else { LONG_TURN_SECS }
}

/// The task a chat works on: its own id, or the task a hand-off gave it.
pub fn task_of(store: &Store, chat_id: &str) -> String {
    store
        .get_setting(&format!("{TASK_PREFIX}{chat_id}"))
        .ok()
        .flatten()
        .unwrap_or_else(|| chat_id.to_string())
}

/// The chat `to` continues the task of chat `from` (a hand-off).
pub fn inherit(store: &Store, to: &str, from: &str) {
    let task = task_of(store, from);
    if let Err(err) = store.set_setting(&format!("{TASK_PREFIX}{to}"), &task) {
        log_line!("could not keep the notes of {to}: {err}");
    }
}

/// The user cleared the chat for good: it starts a task of its own. The old
/// notes go too, unless another chat still works from them.
pub(crate) fn start_over(store: &Store, chat_id: &str) {
    let task = task_of(store, chat_id);
    let key = format!("{TASK_PREFIX}{chat_id}");
    let saved = if read_by_others(store, &task, chat_id) {
        store.set_setting(&key, &uuid::Uuid::new_v4().to_string())
    } else {
        if let Some(file) = existing(store, chat_id)
            && let Err(err) = std::fs::remove_file(&file)
        {
            log_line!("could not delete {}: {err}", file.display());
        }
        store.delete_setting(&key)
    };
    if let Err(err) = saved {
        log_line!("could not start new notes for {chat_id}: {err}");
    }
}

/// Whether a chat other than `chat_id` still works on `task` (the chat that
/// started it, or one a hand-off gave it to), so its notes are still read.
/// True when the store cannot say.
pub(crate) fn read_by_others(store: &Store, task: &str, chat_id: &str) -> bool {
    let starter = task != chat_id && !matches!(store.chat(task), Ok(None));
    let own_key = format!("{TASK_PREFIX}{chat_id}");
    let handed = store
        .settings_starting(TASK_PREFIX)
        .map_or(true, |kept| kept.iter().any(|(key, of)| of == task && *key != own_key));
    starter || handed
}

/// Where a task's notes live in `project`.
pub fn path(project: &Path, task: &str) -> PathBuf {
    let safe: String =
        task.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect();
    project.join(DIR).join(format!("{safe}.md"))
}

/// The project folder of a chat.
fn project_of(store: &Store, chat_id: &str) -> Option<PathBuf> {
    let chat = store.chat(chat_id).ok()??;
    let project = store.project(&chat.project_id).ok()??;
    Some(PathBuf::from(project.path))
}

/// The chat's notes file, if its task has one.
pub fn existing(store: &Store, chat_id: &str) -> Option<PathBuf> {
    let project = project_of(store, chat_id)?;
    let path = path(&project, &task_of(store, chat_id));
    path.is_file().then_some(path)
}

/// The chat's notes file, made (with its heading) when missing.
pub fn ensure(store: &Store, chat_id: &str) -> Option<PathBuf> {
    let project = project_of(store, chat_id)?;
    let file = path(&project, &task_of(store, chat_id));
    if file.is_file() {
        return Some(file);
    }
    let title = store
        .chat(chat_id)
        .ok()
        .flatten()
        .map(|c| c.planet_name)
        .unwrap_or_else(|| "this task".into());
    std::fs::create_dir_all(file.parent()?).ok()?;
    keep_out_of_git(&project);
    std::fs::write(&file, template(&title)).ok()?;
    Some(file)
}

/// What a fresh notes file holds.
fn template(title: &str) -> String {
    format!(
        "# Working notes: {title}\n\n\
         Facts about this task, each with its evidence (file:line, a command and its result, \
         a test name). Add to it as you learn; correct what turns out wrong. It outlives \
         compaction and hand-offs.\n\n\
         ## Facts\n\n\
         ## Decisions\n\n\
         ## Open\n"
    )
}

/// Adds `.bhippi/` to the repository's `.git/info/exclude` (once).
pub(crate) fn keep_out_of_git(project: &Path) {
    let git = project.join(".git");
    if !git.is_dir() {
        return;
    }
    let exclude = git.join("info").join("exclude");
    let current = std::fs::read_to_string(&exclude).unwrap_or_default();
    if current.lines().any(|l| l.trim() == ".bhippi/") {
        return;
    }
    let _ = std::fs::create_dir_all(git.join("info"));
    let mut text = current;
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(".bhippi/\n");
    let _ = std::fs::write(&exclude, text);
}

/// The line that points the agent at its notes.
pub fn line(file: &Path) -> String {
    format!(
        "[Working notes] `{}` holds this task's facts with their evidence. Read it before you \
         go on; add each new fact with its evidence as you learn it.",
        file.display()
    )
}

/// The line for the chat's next message, once per session: `None` when the
/// task has no notes or this session was told already.
pub fn line_once(store: &Store, chat_id: &str, fresh_session: bool) -> Option<String> {
    let file = existing(store, chat_id)?;
    let mut told = crate::lock(&TOLD);
    let told = told.get_or_insert_with(HashSet::new);
    if fresh_session {
        told.remove(chat_id);
    }
    told.insert(chat_id.to_string()).then(|| line(&file))
}

/// The conversation lost its context (compacted or cleared): tell again.
pub fn observe(chat_id: &str, event: &AgentEvent) {
    if matches!(event, AgentEvent::Compacted { .. } | AgentEvent::ConversationCleared { .. })
        && let Some(told) = crate::lock(&TOLD).as_mut()
    {
        told.remove(chat_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(name: &str) -> (Store, String, PathBuf) {
        let dir = std::env::temp_dir().join(format!("bhippi-notes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".git/info")).unwrap();
        let mut store = Store::open_in_memory().unwrap();
        let project = store.add_project(&dir.to_string_lossy()).unwrap();
        let chat = store.create_chat(&project.id, "claude").unwrap();
        (store, chat.id, dir)
    }

    #[test]
    fn a_long_task_gets_a_notes_file_kept_out_of_git() {
        let (store, chat, dir) = project("make");
        assert_eq!(existing(&store, &chat), None);
        let file = ensure(&store, &chat).unwrap();
        assert!(file.starts_with(dir.join(".bhippi/notes")));
        assert!(std::fs::read_to_string(&file).unwrap().contains("## Facts"));
        let exclude = std::fs::read_to_string(dir.join(".git/info/exclude")).unwrap();
        assert_eq!(exclude, ".bhippi/\n");
        // Made once; the agent's own notes are never overwritten.
        std::fs::write(&file, "mine").unwrap();
        assert_eq!(ensure(&store, &chat), Some(file.clone()));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "mine");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_hand_off_keeps_the_task_and_its_notes() {
        let (mut store, from, dir) = project("handoff");
        let file = ensure(&store, &from).unwrap();
        let project_id = store.chat(&from).unwrap().unwrap().project_id;
        let to = store.create_chat(&project_id, "codex").unwrap().id;
        assert_eq!(existing(&store, &to), None);
        inherit(&store, &to, &from);
        assert_eq!(existing(&store, &to), Some(file));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_line_comes_once_per_session_and_again_after_compaction() {
        let (store, chat, dir) = project("once");
        assert_eq!(line_once(&store, &chat, false), None, "no notes yet");
        ensure(&store, &chat).unwrap();
        assert!(line_once(&store, &chat, false).unwrap().contains(".bhippi"));
        assert_eq!(line_once(&store, &chat, false), None);
        observe(&chat, &AgentEvent::Compacted { trigger: Some("auto".into()) });
        assert!(line_once(&store, &chat, false).is_some());
        assert!(line_once(&store, &chat, true).is_some(), "a fresh session hears it again");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
