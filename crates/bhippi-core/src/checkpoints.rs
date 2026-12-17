//! Code checkpoints: a snapshot of a chat's working folder before every
//! message that starts a turn, so "Restore code" can put the files back as
//! they were, for any agent.
//!
//! Snapshots live in a **shadow git repository** per working folder under
//! Bhippi's data folder, used as `--git-dir <shadow> --work-tree <folder>`:
//! the user's own repository (its index, branches, stash, hooks) is never
//! touched, the folder's `.gitignore` rules apply and `.git` folders are
//! never included. A restore first snapshots the current state, so it can
//! always be undone: no user work is ever lost.
//!
//! Every function blocks while git runs; call them off the UI thread.

use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

/// More untracked files than this (after `.gitignore`) and a folder is not
/// snapshotted: it would be slow and huge (a `node_modules` without ignore
/// rules).
pub const MAX_FILES: usize = 20_000;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CheckpointError {
    #[error("git is not available: {0}")]
    NoGit(String),
    #[error("{0}")]
    Git(String),
    #[error("the folder has more than {MAX_FILES} files to snapshot")]
    TooLarge,
    #[error("there is no code checkpoint for this message")]
    Missing,
    #[error("{path}: {message}")]
    Io { path: String, message: String },
}

pub type Result<T> = std::result::Result<T, CheckpointError>;

/// How a file differs between a checkpoint and now, said as what a restore
/// does to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileEffect {
    /// Changed since: goes back to its old content.
    Revert,
    /// Created since: a restore deletes it.
    Delete,
    /// Deleted since: a restore brings it back.
    Recreate,
}

/// One file a restore changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDelta {
    /// Relative to the working folder, with `/`.
    pub path: String,
    pub effect: FileEffect,
    /// Lines added and removed since the checkpoint (`None` for binary files).
    pub added: Option<u64>,
    pub removed: Option<u64>,
}

/// What a restore did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreOutcome {
    /// The snapshot of the files as they were just before the restore:
    /// [`Checkpoints::undo`] puts them back.
    pub undo_ref: String,
    pub files: Vec<FileDelta>,
    /// Links and submodules it left alone.
    pub skipped: Vec<String>,
}

/// Where the shadow repositories live. Cheap to clone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkpoints {
    root: PathBuf,
}

/// One checkpoint operation at a time.
static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

impl Checkpoints {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The shadow repository for `folder` (made on first use).
    fn shadow(&self, folder: &Path) -> Result<Shadow> {
        let folder = std::path::absolute(folder).map_err(|e| io_err(folder, e))?;
        let key = folder.to_string_lossy().to_lowercase().replace('/', "\\");
        let git_dir = self.root.join(format!("{:016x}.git", fnv1a(key.trim_end_matches('\\'))));
        // One checkpoint operation at a time: chats sharing a folder share
        // its shadow repository (and its index).
        let guard = LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let shadow = Shadow { git_dir, work_tree: folder, _guard: guard };
        if !shadow.git_dir.join("HEAD").exists() {
            std::fs::create_dir_all(&self.root).map_err(|e| io_err(&self.root, e))?;
            shadow.plain(["init", "--bare", "--quiet"], true)?;
            // Bytes exactly as on disk; long Windows paths; no background gc
            // racing a snapshot.
            for (key, value) in [
                ("core.autocrlf", "false"),
                ("core.safecrlf", "false"),
                ("core.longpaths", "true"),
                ("gc.auto", "0"),
                ("core.bare", "false"),
            ] {
                shadow.run(["config", key, value])?;
            }
        }
        Ok(shadow)
    }

    /// The ref of a message's checkpoint.
    pub fn message_ref(chat_id: &str, message_id: &str) -> String {
        format!("refs/bhippi/{}/m/{}", clean(chat_id), clean(message_id))
    }

    /// Forgets every checkpoint of a chat, wherever it worked, and frees their
    /// space. A shadow repository no other chat uses is deleted whole; from a
    /// shared one only this chat's snapshots go.
    pub fn forget_chat(&self, chat_id: &str) -> Result<()> {
        let _guard = LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Ok(repos) = std::fs::read_dir(&self.root) else { return Ok(()) };
        let mine = clean(chat_id);
        if mine.is_empty() {
            return Ok(());
        }
        for git_dir in repos.flatten().map(|e| e.path()) {
            // Snapshots' refs are always loose files: nothing here packs them.
            let refs = git_dir.join("refs").join("bhippi");
            if git_dir.extension() != Some(OsStr::new("git")) || !refs.join(&mine).is_dir() {
                continue;
            }
            let others = std::fs::read_dir(&refs)
                .map(|d| d.flatten().any(|e| e.file_name() != OsStr::new(&mine)))
                .unwrap_or(true);
            let gone = if others { refs.join(&mine) } else { git_dir.clone() };
            bhippi_git::remove_dir_robust(&gone).map_err(|e| io_err(&gone, e))?;
            if others {
                let args: Vec<std::ffi::OsString> =
                    ["prune", "--expire=now"].iter().map(Into::into).collect();
                let mut cmd = Command::new("git");
                cmd.arg("--git-dir").arg(&git_dir).args(&args).current_dir(&git_dir);
                output(cmd, &args)?;
            }
        }
        Ok(())
    }

    /// Snapshots `folder` as the checkpoint of `message_id`. Returns the
    /// snapshot's commit.
    pub fn snapshot(&self, folder: &Path, chat_id: &str, message_id: &str) -> Result<String> {
        let shadow = self.shadow(folder)?;
        let commit = shadow.snapshot("checkpoint")?;
        shadow.run(["update-ref", &Self::message_ref(chat_id, message_id), &commit])?;
        Ok(commit)
    }

    /// The checkpoint commit of `message_id`, if one was taken.
    pub fn checkpoint(&self, folder: &Path, chat_id: &str, message_id: &str) -> Option<String> {
        let shadow = self.shadow(folder).ok()?;
        shadow.resolve(&Self::message_ref(chat_id, message_id))
    }

    /// What restoring `message_id`'s checkpoint would change now.
    pub fn preview(
        &self,
        folder: &Path,
        chat_id: &str,
        message_id: &str,
    ) -> Result<Vec<FileDelta>> {
        let shadow = self.shadow(folder)?;
        let target = shadow
            .resolve(&Self::message_ref(chat_id, message_id))
            .ok_or(CheckpointError::Missing)?;
        let now = shadow.snapshot("preview")?;
        Ok(shadow.diff(&target, &now)?.0)
    }

    /// Puts the files back as they were at `message_id`'s checkpoint, after
    /// saving the current state for [`Checkpoints::undo`].
    pub fn restore(
        &self,
        folder: &Path,
        chat_id: &str,
        message_id: &str,
    ) -> Result<RestoreOutcome> {
        let shadow = self.shadow(folder)?;
        let target = shadow
            .resolve(&Self::message_ref(chat_id, message_id))
            .ok_or(CheckpointError::Missing)?;
        shadow.restore_to(chat_id, &target)
    }

    /// Takes a restore back: the files return to the state saved in
    /// `undo_ref` (itself saved again first, so nothing is lost either way).
    pub fn undo(&self, folder: &Path, chat_id: &str, undo_ref: &str) -> Result<RestoreOutcome> {
        let shadow = self.shadow(folder)?;
        let target = shadow.resolve(undo_ref).ok_or(CheckpointError::Missing)?;
        shadow.restore_to(chat_id, &target)
    }
}

/// One shadow repository and the folder it snapshots.
struct Shadow {
    git_dir: PathBuf,
    work_tree: PathBuf,
    /// Held for as long as the shadow repository is used.
    _guard: std::sync::MutexGuard<'static, ()>,
}

impl Shadow {
    /// Runs git on the shadow repository and folder; stdout as bytes.
    fn bytes<I, S>(&self, args: I) -> Result<Vec<u8>>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let args: Vec<_> = args.into_iter().map(|a| a.as_ref().to_os_string()).collect();
        let mut cmd = Command::new("git");
        cmd.arg("--git-dir")
            .arg(&self.git_dir)
            .arg("--work-tree")
            .arg(&self.work_tree)
            .arg("--no-pager")
            .args(&args)
            .current_dir(&self.work_tree);
        output(cmd, &args)
    }

    fn run<I, S>(&self, args: I) -> Result<String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        Ok(String::from_utf8_lossy(&self.bytes(args)?).trim().to_string())
    }

    /// Git without the work tree (for `init`).
    fn plain<I, S>(&self, args: I, with_dir: bool) -> Result<String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let mut args: Vec<_> = args.into_iter().map(|a| a.as_ref().to_os_string()).collect();
        if with_dir {
            args.push(self.git_dir.clone().into_os_string());
        }
        let mut cmd = Command::new("git");
        cmd.args(&args);
        Ok(String::from_utf8_lossy(&output(cmd, &args)?).trim().to_string())
    }

    fn resolve(&self, reference: &str) -> Option<String> {
        self.run(["rev-parse", "--verify", "--quiet", &format!("{reference}^{{commit}}")])
            .ok()
            .filter(|s| !s.is_empty())
    }

    /// Snapshots the folder into a commit (no ref).
    fn snapshot(&self, message: &str) -> Result<String> {
        let untracked = self.bytes(["ls-files", "--others", "--exclude-standard", "-z"])?;
        if untracked.split(|b| *b == 0).filter(|p| !p.is_empty()).count() > MAX_FILES {
            return Err(CheckpointError::TooLarge);
        }
        self.run(["add", "--all", "--ignore-errors", "."]).or_else(|e| {
            // `--ignore-errors` still exits non-zero after skipping
            // unreadable files; the rest are in the index.
            if matches!(e, CheckpointError::Git(_)) { Ok(String::new()) } else { Err(e) }
        })?;
        let tree = self.run(["write-tree"])?;
        self.run(["commit-tree", &tree, "-m", message])
    }

    /// The files that differ from `from` to `to`, said as what restoring
    /// `from` does; links and submodules separately.
    fn diff(&self, from: &str, to: &str) -> Result<(Vec<FileDelta>, Vec<String>)> {
        let raw = self.bytes(["diff", "--no-renames", "--no-ext-diff", "--raw", "-z", from, to])?;
        let counts =
            self.bytes(["diff", "--no-renames", "--no-ext-diff", "--numstat", "-z", from, to])?;
        let counts = parse_numstat(&counts);
        let mut files = Vec::new();
        let mut skipped = Vec::new();
        let mut fields = raw.split(|b| *b == 0).filter(|f| !f.is_empty());
        while let Some(meta) = fields.next() {
            let Some(path) = fields.next() else { break };
            let meta = String::from_utf8_lossy(meta);
            let path = String::from_utf8_lossy(path).into_owned();
            // ":100644 100644 <sha> <sha> M"
            let parts: Vec<&str> = meta.trim_start_matches(':').split_whitespace().collect();
            let (old_mode, new_mode, status) =
                (parts.first().copied(), parts.get(1).copied(), parts.get(4).copied());
            let special = |m: Option<&str>| matches!(m, Some("120000" | "160000"));
            if special(old_mode) || special(new_mode) {
                skipped.push(path);
                continue;
            }
            let effect = match status.and_then(|s| s.chars().next()) {
                Some('A') => FileEffect::Delete,
                Some('D') => FileEffect::Recreate,
                _ => FileEffect::Revert,
            };
            let (added, removed) = counts.get(&path).copied().unwrap_or((None, None));
            files.push(FileDelta { path, effect, added, removed });
        }
        Ok((files, skipped))
    }

    /// Saves the current state, then makes the folder match `target`.
    fn restore_to(&self, chat_id: &str, target: &str) -> Result<RestoreOutcome> {
        let now = self.snapshot("before restore")?;
        let undo_ref = format!(
            "refs/bhippi/{}/undo/{}",
            clean(chat_id),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        );
        self.run(["update-ref", &undo_ref, &now])?;
        let (files, skipped) = self.diff(target, &now)?;
        for file in &files {
            let Some(relative) = safe_relative(&file.path) else { continue };
            let path = self.work_tree.join(relative);
            match file.effect {
                FileEffect::Delete => match std::fs::remove_file(&path) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(io_err(&path, e)),
                },
                FileEffect::Revert | FileEffect::Recreate => {
                    let content =
                        self.bytes(["cat-file", "blob", &format!("{target}:{}", file.path)])?;
                    if let Some(parent) = path.parent() {
                        std::fs::create_dir_all(parent).map_err(|e| io_err(parent, e))?;
                    }
                    std::fs::write(&path, content).map_err(|e| io_err(&path, e))?;
                }
            }
        }
        Ok(RestoreOutcome { undo_ref, files, skipped })
    }
}

/// Runs a prepared git command quietly (no prompts, no console window).
fn output(mut cmd: Command, args: &[std::ffi::OsString]) -> Result<Vec<u8>> {
    cmd.env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("LC_ALL", "C")
        // Snapshots are commits; they need a name, never the user's.
        .env("GIT_AUTHOR_NAME", "Bhippi checkpoints")
        .env("GIT_AUTHOR_EMAIL", "checkpoints@bhippi.invalid")
        .env("GIT_COMMITTER_NAME", "Bhippi checkpoints")
        .env("GIT_COMMITTER_EMAIL", "checkpoints@bhippi.invalid")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd.output().map_err(|e| CheckpointError::NoGit(e.to_string()))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        let shown = args.iter().map(|a| a.to_string_lossy()).collect::<Vec<_>>().join(" ");
        Err(CheckpointError::Git(format!(
            "git {shown}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )))
    }
}

/// `added\tremoved\tpath\0` (binary files: `-\t-`).
fn parse_numstat(bytes: &[u8]) -> std::collections::HashMap<String, (Option<u64>, Option<u64>)> {
    let mut map = std::collections::HashMap::new();
    for entry in bytes.split(|b| *b == 0).filter(|e| !e.is_empty()) {
        let text = String::from_utf8_lossy(entry);
        let mut parts = text.splitn(3, '\t');
        let (Some(a), Some(r), Some(path)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        map.insert(path.trim_start_matches('\n').to_string(), (a.parse().ok(), r.parse().ok()));
    }
    map
}

/// A path from git as a relative path inside the folder (never `..` or absolute).
fn safe_relative(path: &str) -> Option<PathBuf> {
    let relative = PathBuf::from(path.replace('/', std::path::MAIN_SEPARATOR_STR));
    relative.components().all(|c| matches!(c, Component::Normal(_))).then_some(relative)
}

/// Ref-safe: letters, digits, `-` and `_`.
fn clean(id: &str) -> String {
    id.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect()
}

fn io_err(path: &Path, e: std::io::Error) -> CheckpointError {
    CheckpointError::Io { path: path.display().to_string(), message: e.to_string() }
}

/// FNV-1a: a stable name for a folder's shadow repository.
fn fnv1a(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("bhippi-ckpt-{name}-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn write(dir: &Path, name: &str, text: &str) {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn read(dir: &Path, name: &str) -> Option<String> {
        std::fs::read_to_string(dir.join(name)).ok()
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git").arg("-C").arg(dir).args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    #[test]
    fn restore_puts_files_back_and_undo_returns_the_users_work() {
        let (root, work) = (Scratch::new("root"), Scratch::new("work"));
        let checkpoints = Checkpoints::new(&root.0);
        write(&work.0, "a.txt", "one\n");
        write(&work.0, "src/keep.rs", "fn main() {}\n");
        write(&work.0, "gone.txt", "bye\n");
        checkpoints.snapshot(&work.0, "chat", "m1").unwrap();
        assert!(checkpoints.checkpoint(&work.0, "chat", "m1").is_some());
        assert!(checkpoints.checkpoint(&work.0, "chat", "m2").is_none());

        // The agent (and the user) change things after the checkpoint.
        write(&work.0, "a.txt", "two\nthree\n");
        write(&work.0, "new/made.txt", "made\n");
        std::fs::remove_file(work.0.join("gone.txt")).unwrap();

        let mut preview = checkpoints.preview(&work.0, "chat", "m1").unwrap();
        preview.sort_by(|a, b| a.path.cmp(&b.path));
        let effects: Vec<(&str, FileEffect)> =
            preview.iter().map(|f| (f.path.as_str(), f.effect)).collect();
        assert_eq!(
            effects,
            [
                ("a.txt", FileEffect::Revert),
                ("gone.txt", FileEffect::Recreate),
                ("new/made.txt", FileEffect::Delete),
            ]
        );
        let a = preview.iter().find(|f| f.path == "a.txt").unwrap();
        assert_eq!((a.added, a.removed), (Some(2), Some(1)));

        let restored = checkpoints.restore(&work.0, "chat", "m1").unwrap();
        assert_eq!(restored.files.len(), 3);
        assert_eq!(read(&work.0, "a.txt").as_deref(), Some("one\n"));
        assert_eq!(read(&work.0, "gone.txt").as_deref(), Some("bye\n"));
        assert_eq!(read(&work.0, "new/made.txt"), None);
        assert_eq!(read(&work.0, "src/keep.rs").as_deref(), Some("fn main() {}\n"));

        // Nothing is lost: undo brings back every later change.
        checkpoints.undo(&work.0, "chat", &restored.undo_ref).unwrap();
        assert_eq!(read(&work.0, "a.txt").as_deref(), Some("two\nthree\n"));
        assert_eq!(read(&work.0, "new/made.txt").as_deref(), Some("made\n"));
        assert_eq!(read(&work.0, "gone.txt"), None);
    }

    #[test]
    fn the_users_repository_and_ignored_files_are_never_touched() {
        let (root, work) = (Scratch::new("root"), Scratch::new("repo"));
        git(&work.0, &["init", "--quiet"]);
        git(&work.0, &["config", "user.name", "t"]);
        git(&work.0, &["config", "user.email", "t@example.invalid"]);
        write(&work.0, ".gitignore", "target/\n");
        write(&work.0, "lib.rs", "v1\n");
        git(&work.0, &["add", "."]);
        git(&work.0, &["commit", "--quiet", "-m", "first"]);
        write(&work.0, "staged.rs", "staged\n");
        git(&work.0, &["add", "staged.rs"]);
        let head = git(&work.0, &["rev-parse", "HEAD"]);
        let status = git(&work.0, &["status", "--porcelain"]);

        let checkpoints = Checkpoints::new(&root.0);
        write(&work.0, "target/build.out", "old build\n");
        checkpoints.snapshot(&work.0, "chat", "m1").unwrap();
        write(&work.0, "lib.rs", "v2\n");
        write(&work.0, "target/build.out", "new build\n");
        let restored = checkpoints.restore(&work.0, "chat", "m1").unwrap();

        assert_eq!(read(&work.0, "lib.rs").as_deref(), Some("v1\n"));
        // Ignored output stays as it is; the user's repository is as it was.
        assert_eq!(read(&work.0, "target/build.out").as_deref(), Some("new build\n"));
        assert!(restored.files.iter().all(|f| !f.path.starts_with("target/")));
        assert_eq!(git(&work.0, &["rev-parse", "HEAD"]), head);
        assert_eq!(git(&work.0, &["status", "--porcelain"]), status);
        assert_eq!(git(&work.0, &["stash", "list"]), "");
        assert!(git(&work.0, &["for-each-ref", "refs/bhippi"]).is_empty());
    }

    #[test]
    fn a_missing_checkpoint_is_an_error_not_a_change() {
        let (root, work) = (Scratch::new("root"), Scratch::new("work"));
        write(&work.0, "a.txt", "one\n");
        let checkpoints = Checkpoints::new(&root.0);
        assert_eq!(checkpoints.restore(&work.0, "chat", "nope"), Err(CheckpointError::Missing));
        assert_eq!(read(&work.0, "a.txt").as_deref(), Some("one\n"));
    }

    #[test]
    fn paths_from_git_never_leave_the_folder() {
        assert!(safe_relative("src/a.rs").is_some());
        assert!(safe_relative("../evil").is_none());
        assert!(safe_relative("/abs").is_none());
        assert_eq!(clean("a/b c"), "a_b_c");
        assert_eq!(fnv1a("x"), fnv1a("x"));
    }
}
