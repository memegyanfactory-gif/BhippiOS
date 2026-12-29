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

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::io::{BufRead as _, Read as _, Write as _};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

/// More untracked files than this (after `.gitignore`) and a folder is not
/// snapshotted: it would be slow and huge (a `node_modules` without ignore
/// rules).
pub const MAX_FILES: usize = 20_000;

/// New files together may be this big. Over it, the ones over [`BIG`] are left
/// out, largest first: gigabytes of renders, recordings and models are not
/// code, and reading them before a message took longer than a snapshot may.
const NEW_FILES: u64 = 200 * 1024 * 1024;
/// Smaller files are never left out.
const BIG: u64 = 10 * 1024 * 1024;

/// How a snapshot's message names a file that was left out: its size, when it
/// was written, and its path.
const LEFT_OUT: &str = "left out: ";

/// What a restore says of such a file when it is another one by now.
const NOT_SAVED: &str = "it was too big to be saved, so its earlier version cannot be put back";

/// A shadow repository's `info/attributes`, which wins over the project's own
/// `.gitattributes`: without it `git add` would run the project's filters (Git
/// LFS) and line-ending rules, and a restore would write what those made.
const ATTRIBUTES: &str = "* -text -filter -ident -working-tree-encoding\n";

/// Added to a shadow repository's config: bytes exactly as on disk, long
/// Windows paths, no background gc racing a snapshot, and a work tree.
const CONFIG: &str = "\n[core]\n\tautocrlf = false\n\tsafecrlf = false\n\tlongpaths = true\n\
                      \tbare = false\n[gc]\n\tauto = 0\n";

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
    /// Given up before it was saved (Stop, or it took too long).
    #[error("it was cancelled")]
    Cancelled,
    /// The other files are back.
    #[error("{} could not be put back: {}", .0.len(), shown_failures(.0))]
    Partial(Vec<FailedFile>),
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

/// Changed files, each with the blob to restore it from, and paths left out.
type Diff = (Vec<(FileDelta, String)>, Vec<String>);
/// Lines added and removed; `None` for a binary file.
type LineCounts = (Option<u64>, Option<u64>);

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

/// A file a restore could not change (open in another program, say).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedFile {
    /// Relative to the working folder, with `/`.
    pub path: String,
    pub error: String,
}

/// The files that failed, for a message: the first few, with why.
pub fn shown_failures(failed: &[FailedFile]) -> String {
    let mut shown: Vec<String> =
        failed.iter().take(3).map(|f| format!("{} ({})", f.path, f.error)).collect();
    if failed.len() > 3 {
        shown.push(format!("and {} more", failed.len() - 3));
    }
    shown.join(", ")
}

/// What a restore did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreOutcome {
    /// The snapshot of the files as they were just before the restore:
    /// [`Checkpoints::undo`] puts them back.
    pub undo_ref: String,
    /// The files it changed.
    pub files: Vec<FileDelta>,
    /// The files it could not change; the rest of the restore went on.
    pub failed: Vec<FailedFile>,
    /// Links and submodules it left alone.
    pub skipped: Vec<String>,
}

/// Where the shadow repositories live. Cheap to clone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkpoints {
    root: PathBuf,
}

/// Lets the caller of [`Checkpoints::snapshot_unless`] give a snapshot up. A
/// snapshot given up never becomes a checkpoint, however late it finishes.
#[derive(Debug, Default)]
pub struct Gate(AtomicU8);

impl Gate {
    const OPEN: u8 = 0;
    const SAVING: u8 = 1;
    const CANCELLED: u8 = 2;

    /// Gives the snapshot up. False when it is already being saved (it was
    /// complete before this call).
    pub fn cancel(&self) -> bool {
        self.leave_open(Self::CANCELLED) || self.cancelled()
    }

    fn cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst) == Self::CANCELLED
    }

    fn save(&self) -> Result<()> {
        if self.leave_open(Self::SAVING) { Ok(()) } else { Err(CheckpointError::Cancelled) }
    }

    fn leave_open(&self, to: u8) -> bool {
        self.0.compare_exchange(Self::OPEN, to, Ordering::SeqCst, Ordering::SeqCst).is_ok()
    }
}

/// The shadow repositories in use. One operation at a time each: chats
/// sharing a folder share its repository (and its index). Other folders do
/// not wait.
static BUSY: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);
static FREED: Condvar = Condvar::new();
/// The repositories this run already cleared of a stale `index.lock`.
static CLEARED: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

/// How often waiting work looks whether it was given up.
const POLL: Duration = Duration::from_millis(50);

/// One shadow repository, held until dropped.
struct RepoLock(PathBuf);

impl RepoLock {
    fn take(git_dir: &Path, gate: &Gate) -> Result<Self> {
        let mut busy = BUSY.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if gate.cancelled() {
                return Err(CheckpointError::Cancelled);
            }
            if busy.get_or_insert_default().insert(git_dir.to_path_buf()) {
                return Ok(Self(git_dir.to_path_buf()));
            }
            busy = FREED.wait_timeout(busy, POLL).unwrap_or_else(PoisonError::into_inner).0;
        }
    }
}

impl Drop for RepoLock {
    fn drop(&mut self) {
        if let Some(busy) = BUSY.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
            busy.remove(&self.0);
        }
        FREED.notify_all();
    }
}

impl Checkpoints {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The shadow repository for `folder` (made on first use), locked.
    fn shadow<'a>(&self, folder: &Path, gate: &'a Gate) -> Result<Shadow<'a>> {
        let folder = std::path::absolute(folder).map_err(|e| io_err(folder, e))?;
        let git_dir = self.git_dir(&folder);
        let lock = RepoLock::take(&git_dir, gate)?;
        let shadow = Shadow { git_dir, work_tree: folder, gate, _lock: lock };
        shadow.clear_stale_lock();
        shadow.prepare(&self.root)?;
        Ok(shadow)
    }

    fn git_dir(&self, folder: &Path) -> PathBuf {
        let key = folder.to_string_lossy().to_lowercase().replace('/', "\\");
        self.root.join(format!("{:016x}.git", fnv1a(key.trim_end_matches('\\'))))
    }

    /// The ref of a message's checkpoint.
    pub fn message_ref(chat_id: &str, message_id: &str) -> String {
        format!("refs/bhippi/{}/m/{}", clean(chat_id), clean(message_id))
    }

    /// Forgets every checkpoint of a chat, wherever it worked, and frees their
    /// space. A shadow repository no other chat uses is deleted whole; from a
    /// shared one only this chat's snapshots go.
    pub fn forget_chat(&self, chat_id: &str) -> Result<()> {
        let Ok(repos) = std::fs::read_dir(&self.root) else { return Ok(()) };
        let mine = clean(chat_id);
        if mine.is_empty() {
            return Ok(());
        }
        for git_dir in repos.flatten().map(|e| e.path()) {
            // Snapshots' refs are always loose files: nothing here packs them.
            let refs = git_dir.join("refs").join("bhippi");
            let gate = Gate::default();
            let _lock = RepoLock::take(&git_dir, &gate)?;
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
                output(cmd, &args, &gate)?;
            }
        }
        Ok(())
    }

    /// Snapshots `folder` as the checkpoint of `message_id`. Returns the
    /// snapshot's commit.
    pub fn snapshot(&self, folder: &Path, chat_id: &str, message_id: &str) -> Result<String> {
        self.snapshot_unless(folder, chat_id, message_id, &Gate::default())
    }

    /// As [`Self::snapshot`], unless `gate` is cancelled first: then nothing
    /// is saved and its git process is stopped.
    pub fn snapshot_unless(
        &self,
        folder: &Path,
        chat_id: &str,
        message_id: &str,
        gate: &Gate,
    ) -> Result<String> {
        let shadow = self.shadow(folder, gate)?;
        let commit = shadow.snapshot("checkpoint")?;
        gate.save()?;
        shadow.save_ref(&Self::message_ref(chat_id, message_id), &commit)?;
        Ok(commit)
    }

    /// The checkpoint commit of `message_id`, if one was taken.
    pub fn checkpoint(&self, folder: &Path, chat_id: &str, message_id: &str) -> Option<String> {
        let gate = Gate::default();
        self.shadow(folder, &gate).ok()?.resolve(&Self::message_ref(chat_id, message_id))
    }

    /// What restoring `message_id`'s checkpoint would change now.
    pub fn preview(
        &self,
        folder: &Path,
        chat_id: &str,
        message_id: &str,
    ) -> Result<Vec<FileDelta>> {
        let gate = Gate::default();
        let shadow = self.shadow(folder, &gate)?;
        let target = shadow
            .resolve(&Self::message_ref(chat_id, message_id))
            .ok_or(CheckpointError::Missing)?;
        let now = shadow.snapshot("preview")?;
        Ok(shadow.diff(&target, &now)?.0.into_iter().map(|(file, _)| file).collect())
    }

    /// Puts the files back as they were at `message_id`'s checkpoint, after
    /// saving the current state for [`Checkpoints::undo`].
    pub fn restore(
        &self,
        folder: &Path,
        chat_id: &str,
        message_id: &str,
    ) -> Result<RestoreOutcome> {
        let gate = Gate::default();
        let shadow = self.shadow(folder, &gate)?;
        let target = shadow
            .resolve(&Self::message_ref(chat_id, message_id))
            .ok_or(CheckpointError::Missing)?;
        shadow.restore_to(chat_id, &target)
    }

    /// Takes a restore back: the files return to the state saved in
    /// `undo_ref` (itself saved again first, so nothing is lost either way). Files that
    /// stay as they are make it [`CheckpointError::Partial`].
    pub fn undo(&self, folder: &Path, chat_id: &str, undo_ref: &str) -> Result<RestoreOutcome> {
        let gate = Gate::default();
        let shadow = self.shadow(folder, &gate)?;
        let target = shadow.resolve(undo_ref).ok_or(CheckpointError::Missing)?;
        let undone = shadow.restore_to(chat_id, &target)?;
        if undone.failed.is_empty() {
            Ok(undone)
        } else {
            Err(CheckpointError::Partial(undone.failed))
        }
    }
}

/// One shadow repository and the folder it snapshots.
struct Shadow<'a> {
    git_dir: PathBuf,
    work_tree: PathBuf,
    /// Its git processes are stopped once this is cancelled.
    gate: &'a Gate,
    /// Held for as long as the shadow repository is used.
    _lock: RepoLock,
}

impl Shadow<'_> {
    /// A git killed in the middle (a power cut, a stopped snapshot) leaves its
    /// `index.lock`, and with that no snapshot works again. Only Bhippi uses
    /// this repository and we hold it, so before its first use in this run
    /// nothing can own that file.
    fn clear_stale_lock(&self) {
        let mut cleared = CLEARED.lock().unwrap_or_else(PoisonError::into_inner);
        if cleared.get_or_insert_default().insert(self.git_dir.clone()) {
            let _ = std::fs::remove_file(self.git_dir.join("index.lock"));
        }
    }

    /// Makes the repository on first use, completes one that was left half
    /// made, and brings one made before [`ATTRIBUTES`] up to date.
    fn prepare(&self, root: &Path) -> Result<()> {
        let text = |name: &str| {
            let bytes = std::fs::read(self.git_dir.join(name)).unwrap_or_default();
            String::from_utf8_lossy(&bytes).into_owned()
        };
        let settings = text("config");
        // Without one of these git answers "not a git repository" or "bad
        // config line" to everything, for good.
        let whole = text("HEAD").starts_with("ref: ")
            && ["refs", "objects"].iter().all(|dir| self.git_dir.join(dir).is_dir())
            && !settings.is_empty()
            && !settings.contains('\0');
        let configured = whole && settings.contains(CONFIG);
        let marked = text("info/attributes") == ATTRIBUTES;
        if configured && marked {
            return Ok(());
        }
        if !whole {
            self.make(root)?;
        }
        if !configured {
            let config = self.git_dir.join("config");
            std::fs::OpenOptions::new()
                .append(true)
                .open(&config)
                .and_then(|mut file| file.write_all(CONFIG.as_bytes()))
                .map_err(|e| io_err(&config, e))?;
        }
        if !marked {
            self.forget_converted()?;
            // Last: it also says that this is done.
            let attributes = self.git_dir.join("info").join("attributes");
            std::fs::create_dir_all(self.git_dir.join("info"))
                .and_then(|()| std::fs::write(&attributes, ATTRIBUTES))
                .map_err(|e| io_err(&attributes, e))?;
        }
        Ok(())
    }

    /// `git init`, also over one that a git killed in the middle or a power cut
    /// left behind: git adds what is missing and leaves snapshots alone. Its
    /// own small files go first: a lock among them, a blank one or [`CONFIG`]
    /// in the config would make git refuse, each time again.
    fn make(&self, root: &Path) -> Result<()> {
        std::fs::create_dir_all(root).map_err(|e| io_err(root, e))?;
        for name in ["HEAD", "HEAD.lock", "config", "config.lock"] {
            remove_if_there(&self.git_dir.join(name))?;
        }
        let args: Vec<std::ffi::OsString> = vec![
            "init".into(),
            "--bare".into(),
            "--quiet".into(),
            self.git_dir.clone().into_os_string(),
        ];
        let mut cmd = Command::new("git");
        cmd.args(&args);
        // It takes a moment and is never stopped halfway, not for Stop either.
        output(cmd, &args, &Gate::default()).map(drop)
    }

    /// The index and snapshots made before [`ATTRIBUTES`] went through the
    /// project's attributes, if it has any. The files are read again;
    /// snapshots that may hold other bytes than the files had are given up
    /// rather than restored wrong.
    fn forget_converted(&self) -> Result<()> {
        let refs = self.git_dir.join("refs").join("bhippi");
        if refs.exists() {
            let converted = match self.run(["ls-files", "--", ":(glob)**/.gitattributes"]) {
                Ok(found) => !found.is_empty(),
                // Its index cannot be read: nobody knows.
                Err(CheckpointError::Git(_)) => true,
                // Stop, or no git just now, says nothing about them.
                Err(e) => return Err(e),
            };
            if converted {
                bhippi_git::remove_dir_robust(&refs).map_err(|e| io_err(&refs, e))?;
            }
        }
        remove_if_there(&self.git_dir.join("index"))
    }

    /// Points `reference` at `commit`: a loose ref file, as every ref here.
    fn save_ref(&self, reference: &str, commit: &str) -> Result<()> {
        let path = self.git_dir.join(reference);
        let new = path.with_extension("new");
        path.parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&new, format!("{commit}\n")))
            .and_then(|()| std::fs::rename(&new, &path))
            .map_err(|e| io_err(&path, e))
    }

    /// Runs git on the shadow repository and folder; stdout as bytes.
    fn bytes<I, S>(&self, args: I) -> Result<Vec<u8>>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let args: Vec<_> = args.into_iter().map(|a| a.as_ref().to_os_string()).collect();
        let out = output(self.command(&args), &args, self.gate);
        if out == Err(CheckpointError::Cancelled) {
            // What the stopped git held; the repository is still ours.
            let _ = std::fs::remove_file(self.git_dir.join("index.lock"));
        }
        out
    }

    fn command(&self, args: &[std::ffi::OsString]) -> Command {
        let mut cmd = Command::new("git");
        cmd.arg("--git-dir")
            .arg(&self.git_dir)
            .arg("--work-tree")
            .arg(&self.work_tree)
            .arg("--no-pager")
            .args(args)
            .current_dir(&self.work_tree);
        cmd
    }

    fn run<I, S>(&self, args: I) -> Result<String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        Ok(String::from_utf8_lossy(&self.bytes(args)?).trim().to_string())
    }

    fn resolve(&self, reference: &str) -> Option<String> {
        let ours = reference.starts_with("refs/bhippi/") && safe_relative(reference).is_some();
        let commit = std::fs::read_to_string(self.git_dir.join(reference)).ok()?;
        let commit = commit.trim();
        (ours && commit.len() >= 40 && commit.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| commit.to_string())
    }

    /// Snapshots the folder into a commit (no ref).
    fn snapshot(&self, message: &str) -> Result<String> {
        let taken = self.commit(message);
        let index = self.git_dir.join("index");
        // The index is git's list of what it has read before. Damaged (a power
        // cut soon after it was written) it would end all snapshots for good:
        // without it the files are read again.
        if matches!(taken, Err(CheckpointError::Git(_))) && std::fs::remove_file(index).is_ok() {
            return self.commit(message);
        }
        taken
    }

    fn commit(&self, message: &str) -> Result<String> {
        let untracked = self.bytes(["ls-files", "--others", "--exclude-standard", "-z"])?;
        if untracked.split(|b| *b == 0).filter(|p| !p.is_empty()).count() > MAX_FILES {
            return Err(CheckpointError::TooLarge);
        }
        let left_out = self.too_big(&untracked);
        // Named one by one: a rule in `info/exclude` would lose against a
        // `!*.exr` in the project's own `.gitignore`.
        let paths = self.git_dir.join("paths");
        let mut wanted = b".".to_vec();
        for file in &left_out {
            wanted.push(0);
            wanted.extend_from_slice(b":(top,exclude,literal)");
            wanted.extend_from_slice(file.path.as_bytes());
        }
        std::fs::write(&paths, wanted).map_err(|e| io_err(&paths, e))?;
        let mut from = std::ffi::OsString::from("--pathspec-from-file=");
        from.push(&paths);
        self.run([
            OsStr::new("add"),
            "--all".as_ref(),
            "--ignore-errors".as_ref(),
            "--pathspec-file-nul".as_ref(),
            &from,
        ])
        .or_else(|e| {
            // `--ignore-errors` still exits non-zero after skipping
            // unreadable files; the rest are in the index.
            if matches!(e, CheckpointError::Git(_)) { Ok(String::new()) } else { Err(e) }
        })?;
        let tree = self.run(["write-tree"])?;
        // In a file: the names may be too long for a command line.
        let text = self.git_dir.join("message");
        let lines: String = left_out
            .iter()
            .map(|f| format!("{LEFT_OUT}{} {} {}\n", f.size, f.written, f.path))
            .collect();
        std::fs::write(&text, format!("{message}\n\n{lines}")).map_err(|e| io_err(&text, e))?;
        let args = [OsStr::new("commit-tree"), tree.as_ref(), "-F".as_ref(), text.as_os_str()];
        let commit = self.run(args)?;
        let names: String = left_out.iter().map(|f| format!("{}\n", f.path)).collect();
        // Best effort: without it the largest are chosen anew.
        let _ = std::fs::write(self.git_dir.join("left-out"), names);
        Ok(commit)
    }

    /// The new files a snapshot is taken without. What was left out the last
    /// time stays out: otherwise each snapshot would take the next
    /// [`NEW_FILES`] of them, until all are in.
    fn too_big(&self, untracked: &[u8]) -> Vec<LeftOut> {
        let mut total = 0;
        let mut big = Vec::new();
        for path in untracked.split(|b| *b == 0).filter_map(|p| std::str::from_utf8(p).ok()) {
            if path.is_empty() || path.contains(['\n', '\r']) {
                continue;
            }
            let Some(file) = LeftOut::now(&self.work_tree, path) else { continue };
            total += file.size;
            if file.size > BIG {
                big.push(file);
            }
        }
        if total <= NEW_FILES {
            return Vec::new();
        }
        let before = std::fs::read_to_string(self.git_dir.join("left-out")).unwrap_or_default();
        let before: HashSet<&str> = before.lines().collect();
        big.sort_by_key(|f| (!before.contains(f.path.as_str()), std::cmp::Reverse(f.size)));
        big.into_iter()
            .take_while(|file| {
                let over = total > NEW_FILES || before.contains(file.path.as_str());
                total = total.saturating_sub(file.size);
                over
            })
            .collect()
    }

    /// The files a snapshot was taken without, as they were then.
    fn left_out(&self, commit: &str) -> Result<Vec<LeftOut>> {
        let text = self.bytes(["show", "--no-patch", "--format=%B", commit])?;
        Ok(String::from_utf8_lossy(&text)
            .split('\n')
            .filter_map(|line| {
                let mut parts = line.strip_prefix(LEFT_OUT)?.splitn(3, ' ');
                let size = parts.next()?.parse().ok()?;
                let written = parts.next()?.parse().ok()?;
                Some(LeftOut { size, written, path: parts.next()?.to_owned() })
            })
            .collect())
    }

    /// The files that differ from `from` to `to`, said as what restoring
    /// `from` does, each with the blob it had there; links and submodules
    /// separately.
    fn diff(&self, from: &str, to: &str) -> Result<Diff> {
        let out = self.bytes([
            "diff",
            "--no-renames",
            "--no-ext-diff",
            "--no-abbrev",
            "--raw",
            "--numstat",
            "-z",
            from,
            to,
        ])?;
        let mut files = Vec::new();
        let mut skipped = Vec::new();
        // First every ":<mode> <mode> <blob> <blob> M\0<path>\0", then every
        // "<added>\t<removed>\t<path>\0".
        let mut counts = HashMap::new();
        let mut fields = out.split(|b| *b == 0).filter(|f| !f.is_empty());
        while let Some(field) = fields.next() {
            let meta = String::from_utf8_lossy(field);
            let Some(meta) = meta.strip_prefix(':') else {
                counts.extend(parse_numstat(&meta));
                continue;
            };
            let Some(path) = fields.next() else { break };
            let path = String::from_utf8_lossy(path).into_owned();
            let parts: Vec<&str> = meta.split_whitespace().collect();
            let part = |i: usize| parts.get(i).copied().unwrap_or_default();
            let special = |m: &str| matches!(m, "120000" | "160000");
            if special(part(0)) || special(part(1)) {
                skipped.push(path);
                continue;
            }
            let effect = match part(4).chars().next() {
                Some('A') => FileEffect::Delete,
                Some('D') => FileEffect::Recreate,
                _ => FileEffect::Revert,
            };
            let delta = FileDelta { path, effect, added: None, removed: None };
            files.push((delta, part(2).to_string()));
        }
        // Not in the snapshot because it was big then: not made since.
        let left_out: HashSet<String> = self.left_out(from)?.into_iter().map(|f| f.path).collect();
        files.retain(|(file, _)| {
            file.effect != FileEffect::Delete || !left_out.contains(&file.path)
        });
        for (file, _) in &mut files {
            (file.added, file.removed) = counts.get(&file.path).copied().unwrap_or_default();
        }
        Ok((files, skipped))
    }

    /// Saves the current state, then makes the folder match `target`. A file
    /// that cannot be changed is reported and the others go on.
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
        self.save_ref(&undo_ref, &now)?;
        let (changes, skipped) = self.diff(target, &now)?;
        let mut blobs = Blobs::new(self);
        let (mut files, mut failed) = (Vec::new(), Vec::new());
        for (file, blob) in changes {
            let Some(relative) = safe_relative(&file.path) else { continue };
            let path = self.work_tree.join(relative);
            let done = match file.effect {
                FileEffect::Delete => match std::fs::remove_file(&path) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                    _ => Ok(()),
                },
                // Not among the files saved just now: undo could not bring
                // back what it holds.
                FileEffect::Recreate if path.is_file() => {
                    Err(std::io::Error::other("left as it is: it could not be saved first"))
                }
                FileEffect::Revert | FileEffect::Recreate => {
                    blobs.read(&blob).and_then(|content| {
                        path.parent().map_or(Ok(()), std::fs::create_dir_all)?;
                        std::fs::write(&path, content)
                    })
                }
            };
            match done {
                Ok(()) => files.push(file),
                Err(e) => failed.push(FailedFile { path: file.path, error: e.to_string() }),
            }
        }
        // Never silent about what no snapshot holds.
        for file in self.left_out(target)? {
            if LeftOut::now(&self.work_tree, &file.path).as_ref() != Some(&file) {
                failed.push(FailedFile { path: file.path, error: NOT_SAVED.into() });
            }
        }
        Ok(RestoreOutcome { undo_ref, files, failed, skipped })
    }
}

/// A file a snapshot was taken without.
#[derive(Debug, PartialEq, Eq)]
struct LeftOut {
    size: u64,
    /// Nanoseconds since 1970.
    written: u128,
    path: String,
}

impl LeftOut {
    fn now(folder: &Path, path: &str) -> Option<Self> {
        let meta = folder.join(path).symlink_metadata().ok().filter(std::fs::Metadata::is_file)?;
        let written = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
        Some(Self { size: meta.len(), written: written.as_nanos(), path: path.to_owned() })
    }
}

/// Reads file contents out of a shadow repository through one
/// `git cat-file --batch`, started at the first read.
struct Blobs<'a> {
    shadow: &'a Shadow<'a>,
    git: Option<(Child, std::io::BufReader<std::process::ChildStdout>)>,
}

impl<'a> Blobs<'a> {
    fn new(shadow: &'a Shadow<'a>) -> Self {
        Self { shadow, git: None }
    }

    fn read(&mut self, blob: &str) -> std::io::Result<Vec<u8>> {
        let read = self.ask(blob);
        if read.is_err() {
            // Its output may be half read: the next file gets a new one.
            self.stop();
        }
        read
    }

    fn ask(&mut self, blob: &str) -> std::io::Result<Vec<u8>> {
        if self.git.is_none() {
            let mut cmd = self.shadow.command(&["cat-file".into(), "--batch".into()]);
            quiet(&mut cmd);
            let mut child = cmd.stdin(Stdio::piped()).stderr(Stdio::null()).spawn()?;
            let out = child.stdout.take().ok_or_else(|| std::io::Error::other("no output"))?;
            self.git = Some((child, std::io::BufReader::new(out)));
        }
        let Some((child, out)) = &mut self.git else {
            return Err(std::io::Error::other("git is not running"));
        };
        let input = child.stdin.as_mut().ok_or_else(|| std::io::Error::other("no input"))?;
        writeln!(input, "{blob}")?;
        input.flush()?;
        // "<id> blob <size>\n<content>\n"
        let mut header = String::new();
        out.read_line(&mut header)?;
        let size = match header.split_whitespace().collect::<Vec<_>>()[..] {
            [_, "blob", size] => size.parse::<u64>().ok(),
            _ => None,
        };
        let size = size.ok_or_else(|| {
            std::io::Error::other(format!("the checkpoint cannot be read: {}", header.trim()))
        })?;
        let mut content = Vec::new();
        out.take(size + 1).read_to_end(&mut content)?;
        if content.len() as u64 != size + 1 {
            return Err(std::io::Error::other("the checkpoint ended early"));
        }
        content.pop();
        Ok(content)
    }

    fn stop(&mut self) {
        if let Some((mut child, _)) = self.git.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for Blobs<'_> {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Prepares a git command: no prompts, no console window.
fn quiet(cmd: &mut Command) {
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
}

/// Runs a git command, stopping it when `gate` is cancelled.
fn output(mut cmd: Command, args: &[std::ffi::OsString], gate: &Gate) -> Result<Vec<u8>> {
    if gate.cancelled() {
        return Err(CheckpointError::Cancelled);
    }
    quiet(&mut cmd);
    let no_git = |e: std::io::Error| CheckpointError::NoGit(e.to_string());
    let mut child = cmd.spawn().map_err(no_git)?;
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let finished = std::thread::scope(|scope| {
        let (done, both) = std::sync::mpsc::channel();
        let errors = scope.spawn(move || read_all(stderr));
        scope.spawn(move || {
            let _ = done.send(read_all(stdout));
        });
        // Its output closes when it ends.
        let out = loop {
            match both.recv_timeout(POLL) {
                Ok(out) => break out,
                Err(_) if gate.cancelled() => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                Err(_) => {}
            }
        };
        Some((child.wait(), out, errors.join().unwrap_or_default()))
    });
    let Some((status, stdout, stderr)) = finished else {
        return Err(CheckpointError::Cancelled);
    };
    if status.map_err(no_git)?.success() {
        Ok(stdout)
    } else {
        let shown = args.iter().map(|a| a.to_string_lossy()).collect::<Vec<_>>().join(" ");
        Err(CheckpointError::Git(format!(
            "git {shown}: {}",
            String::from_utf8_lossy(&stderr).trim()
        )))
    }
}

fn read_all(pipe: Option<impl std::io::Read>) -> Vec<u8> {
    let mut bytes = Vec::new();
    if let Some(mut pipe) = pipe {
        let _ = pipe.read_to_end(&mut bytes);
    }
    bytes
}

/// `added\tremoved\tpath` (binary files: `-\t-`).
fn parse_numstat(text: &str) -> Option<(String, LineCounts)> {
    let mut parts = text.splitn(3, '\t');
    let (a, r, path) = (parts.next()?, parts.next()?, parts.next()?);
    Some((path.to_string(), (a.trim_start_matches('\n').parse().ok(), r.parse().ok())))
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

fn remove_if_there(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io_err(path, e)),
        _ => Ok(()),
    }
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

    /// The owner's Manga VOX folder had 1.9 GB of new renders: every message
    /// waited 20 seconds for a snapshot that was then given up.
    #[test]
    fn a_mass_of_big_new_files_is_left_out_and_a_restore_says_what_it_misses() {
        let (root, work) = (Scratch::new("big-root"), Scratch::new("big"));
        let folder = work.0.clone();
        std::fs::create_dir_all(folder.join("out [1]")).unwrap();
        let make = |name: &str, size: u64| {
            let file = std::fs::File::create(folder.join("out [1]").join(name)).unwrap();
            file.set_len(size).unwrap();
        };
        write(&folder, "a.txt", "one");
        // Asks for them back, against any rule of ours.
        write(&folder, ".gitignore", "*.tmp\n!*.exr\n");
        make("# big one.exr", NEW_FILES + 1);
        make("second.exr", NEW_FILES / 2 + 1);
        make("asset.exr", BIG + 1);
        let points = Checkpoints::new(&root.0);
        let gate = Gate::default();
        let saved = || points.shadow(&folder, &gate).unwrap().run(["ls-files"]).unwrap();
        points.snapshot(&folder, "c", "m1").unwrap();
        assert!(!saved().contains("big one"), "{}", saved());
        assert!(saved().contains("asset.exr"), "what fits is kept: {}", saved());

        // The one left out stays out, though each snapshot could take more.
        points.snapshot(&folder, "c", "m2").unwrap();
        make("third.exr", BIG + 1);
        points.snapshot(&folder, "c", "m3").unwrap();
        assert!(!saved().contains("big one") && saved().contains("third.exr"), "{}", saved());

        write(&folder, "a.txt", "two");
        write(&folder, "new.txt", "made since");
        std::fs::remove_file(folder.join("out [1]").join("asset.exr")).unwrap();
        let unchanged = points.restore(&folder, "c", "m3").unwrap();
        assert_eq!(unchanged.failed, [], "nothing is said of files that are as they were");
        assert_eq!(read(&folder, "a.txt").as_deref(), Some("one"));
        assert!(read(&folder, "new.txt").is_none());
        assert!(folder.join("out [1]").join("asset.exr").is_file(), "it came back");

        // Changed since, and small now: it is in the next snapshot, but was
        // there all along. Not deleted, and named.
        write(&folder, "out [1]/# big one.exr", "smaller");
        let restored = points.restore(&folder, "c", "m3").unwrap();
        assert_eq!(read(&folder, "out [1]/# big one.exr").as_deref(), Some("smaller"));
        assert_eq!(restored.failed.len(), 1, "{:?}", restored.failed);
        assert_eq!(restored.failed[0].path, "out [1]/# big one.exr");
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
    fn project_attributes_change_nothing_in_a_checkpoint() {
        let (root, work) = (Scratch::new("root"), Scratch::new("work"));
        let checkpoints = Checkpoints::new(&root.0);
        // As Git LFS would: a filter that stores something else, and rules
        // that change line endings.
        write(&work.0, ".gitattributes", "* text=auto eol=lf\n*.bin filter=fake\n*.id ident\n");
        let old = |checkpoints: &Checkpoints| {
            let git_dir = checkpoints.git_dir(&work.0);
            git(&root.0, &["init", "--bare", "--quiet", git_dir.to_str().unwrap()]);
            let config = "[core]\n\tbare = false\n\tautocrlf = false\n[filter \"fake\"]\n\
                          \tclean = git --version\n\tsmudge = git --version\n";
            let path = git_dir.join("config");
            let before = std::fs::read_to_string(&path).unwrap();
            std::fs::write(&path, format!("{before}{config}")).unwrap();
            git_dir
        };
        // A repository made before Bhippi wrote its own attributes, with a
        // snapshot that went through the filter.
        let git_dir = old(&checkpoints);
        write(&work.0, "crlf.txt", "one\r\ntwo\r\n");
        write(&work.0, "model.bin", "the real bytes\r\n");
        write(&work.0, "x.id", "$Id$\n");
        let (dir, tree) = (git_dir.to_str().unwrap(), work.0.to_str().unwrap());
        git(&work.0, &["--git-dir", dir, "--work-tree", tree, "add", "--all"]);
        write(&git_dir, "refs/bhippi/chat/m/old", &format!("{}\n", "a".repeat(40)));

        checkpoints.snapshot(&work.0, "chat", "m1").unwrap();
        assert!(checkpoints.preview(&work.0, "chat", "m1").unwrap().is_empty());
        for name in ["crlf.txt", "model.bin", "x.id"] {
            write(&work.0, name, "changed\n");
        }
        checkpoints.restore(&work.0, "chat", "m1").unwrap();
        assert_eq!(read(&work.0, "crlf.txt").as_deref(), Some("one\r\ntwo\r\n"));
        assert_eq!(read(&work.0, "model.bin").as_deref(), Some("the real bytes\r\n"));
        assert_eq!(read(&work.0, "x.id").as_deref(), Some("$Id$\n"));
        // The old snapshot holds filtered content: it is not offered.
        assert_eq!(checkpoints.checkpoint(&work.0, "chat", "old"), None);
    }

    #[test]
    fn checkpoints_of_a_project_without_attributes_survive_the_update() {
        let (root, work) = (Scratch::new("root"), Scratch::new("work"));
        let checkpoints = Checkpoints::new(&root.0);
        write(&work.0, "a.txt", "one\n");
        let commit = checkpoints.snapshot(&work.0, "chat", "m1").unwrap();
        std::fs::remove_file(checkpoints.git_dir(&work.0).join("info/attributes")).unwrap();
        assert_eq!(checkpoints.checkpoint(&work.0, "chat", "m1"), Some(commit));
        write(&work.0, "a.txt", "two\n");
        checkpoints.restore(&work.0, "chat", "m1").unwrap();
        assert_eq!(read(&work.0, "a.txt").as_deref(), Some("one\n"));
    }

    #[test]
    fn a_snapshot_given_up_is_never_saved() {
        let (root, work) = (Scratch::new("root"), Scratch::new("work"));
        let checkpoints = Checkpoints::new(&root.0);
        write(&work.0, "a.txt", "one\n");
        checkpoints.snapshot(&work.0, "chat", "m1").unwrap();
        // Another chat is using the same folder's repository: it waits.
        let gate = std::sync::Arc::new(Gate::default());
        let held = RepoLock::take(&checkpoints.git_dir(&work.0), &Gate::default()).unwrap();
        let waiting = {
            let (checkpoints, work, gate) = (checkpoints.clone(), work.0.clone(), gate.clone());
            std::thread::spawn(move || checkpoints.snapshot_unless(&work, "chat", "m2", &gate))
        };
        assert!(gate.cancel());
        write(&work.0, "a.txt", "the agent's edit\n");
        assert_eq!(waiting.join().unwrap(), Err(CheckpointError::Cancelled));
        drop(held);
        assert_eq!(checkpoints.checkpoint(&work.0, "chat", "m2"), None);
        // Given up after git had finished, just before saving: the same.
        let gate = Gate::default();
        assert!(gate.cancel());
        assert_eq!(gate.save(), Err(CheckpointError::Cancelled));
        let gate = Gate::default();
        gate.save().unwrap();
        assert!(!gate.cancel(), "already being saved");
    }

    #[test]
    fn one_folders_snapshot_does_not_wait_for_another_folders() {
        let (root, work) = (Scratch::new("root"), Scratch::new("work"));
        let other = Scratch::new("other");
        let checkpoints = Checkpoints::new(&root.0);
        write(&work.0, "a.txt", "one\n");
        let _busy = RepoLock::take(&checkpoints.git_dir(&other.0), &Gate::default()).unwrap();
        checkpoints.snapshot(&work.0, "chat", "m1").unwrap();
    }

    #[test]
    fn a_stale_index_lock_does_not_end_checkpoints() {
        let (root, work) = (Scratch::new("root"), Scratch::new("work"));
        let checkpoints = Checkpoints::new(&root.0);
        write(&work.0, "a.txt", "one\n");
        checkpoints.snapshot(&work.0, "chat", "m1").unwrap();
        // The PC lost power during a snapshot; Bhippi starts again.
        let git_dir = checkpoints.git_dir(&work.0);
        std::fs::write(git_dir.join("index.lock"), "").unwrap();
        CLEARED.lock().unwrap().as_mut().unwrap().remove(&git_dir);
        write(&work.0, "a.txt", "two\n");
        checkpoints.snapshot(&work.0, "chat", "m2").unwrap();
        write(&work.0, "a.txt", "three\n");
        checkpoints.restore(&work.0, "chat", "m2").unwrap();
        assert_eq!(read(&work.0, "a.txt").as_deref(), Some("two\n"));
    }

    #[test]
    fn a_repository_left_half_made_is_completed() {
        let head = ("HEAD", "ref: refs/heads/main\n");
        let theirs = "[core]\n\trepositoryformatversion = 0\n\tbare = true\n";
        let ours = format!("{theirs}{CONFIG}");
        let (config, both) = (("config", theirs), ("config", ours.as_str()));
        let (refs, objects) = (("refs/heads/.keep", ""), ("objects/info/.keep", ""));
        let mark = ("info/attributes", ATTRIBUTES);
        // What a `git init` killed halfway left behind, and the same after
        // Bhippi had once taken it for finished.
        let left: [(&str, &[(&str, &str)]); 6] = [
            ("nothing but HEAD", &[head]),
            ("a locked config", &[config, ("config.lock", "")]),
            ("a locked HEAD", &[config, refs, ("HEAD.lock", "")]),
            ("no objects", &[config, refs, head]),
            ("no objects, but the mark", &[both, refs, head, mark]),
            ("no refs, but the mark", &[both, objects, head, mark]),
        ];
        for (what, files) in left {
            let (root, work) = (Scratch::new("root"), Scratch::new("work"));
            let checkpoints = Checkpoints::new(&root.0);
            for (name, text) in files {
                write(&checkpoints.git_dir(&work.0), name, text);
            }
            write(&work.0, "a.txt", "one\n");
            let taken = checkpoints.snapshot(&work.0, "chat", "m1");
            assert!(taken.is_ok(), "{what}: {taken:?}");
            write(&work.0, "a.txt", "two\n");
            checkpoints.restore(&work.0, "chat", "m1").unwrap();
            assert_eq!(read(&work.0, "a.txt").as_deref(), Some("one\n"), "{what}");
        }
    }

    #[test]
    fn a_power_cut_ends_no_checkpoints() {
        // What was written last is there afterwards, but blank.
        for (name, zeros) in [
            ("HEAD", true),
            ("config", true),
            ("info/attributes", true),
            ("index", true),
            ("index", false),
        ] {
            let (root, work) = (Scratch::new("root"), Scratch::new("work"));
            let checkpoints = Checkpoints::new(&root.0);
            write(&work.0, "a.txt", "one\n");
            checkpoints.snapshot(&work.0, "chat", "m1").unwrap();
            let path = checkpoints.git_dir(&work.0).join(name);
            let size = if zeros { std::fs::metadata(&path).unwrap().len() } else { 0 };
            std::fs::write(&path, vec![0; size as usize]).unwrap();

            write(&work.0, "a.txt", "two\n");
            let taken = checkpoints.snapshot(&work.0, "chat", "m2");
            assert!(taken.is_ok(), "{name}: {taken:?}");
            write(&work.0, "a.txt", "three\n");
            // The one from before the power cut is there as well.
            for (message, text) in [("m2", "two\n"), ("m1", "one\n")] {
                checkpoints.restore(&work.0, "chat", message).unwrap();
                assert_eq!(read(&work.0, "a.txt").as_deref(), Some(text), "{name}, {message}");
            }
        }
    }

    #[test]
    fn a_whole_repository_is_left_as_it_is() {
        let (root, work) = (Scratch::new("root"), Scratch::new("work"));
        let checkpoints = Checkpoints::new(&root.0);
        write(&work.0, "a.txt", "one\n");
        let commit = checkpoints.snapshot(&work.0, "chat", "m1").unwrap();
        // Made anew, neither would say this any more.
        let git_dir = checkpoints.git_dir(&work.0);
        let config = format!("{}# the same file\n", read(&git_dir, "config").unwrap());
        write(&git_dir, "config", &config);
        write(&git_dir, "HEAD", "ref: refs/heads/the-same\n");
        checkpoints.snapshot(&work.0, "chat", "m2").unwrap();
        assert_eq!(read(&git_dir, "config"), Some(config));
        assert_eq!(read(&git_dir, "HEAD").as_deref(), Some("ref: refs/heads/the-same\n"));
        assert_eq!(checkpoints.checkpoint(&work.0, "chat", "m1"), Some(commit));
    }

    #[test]
    fn stop_never_leaves_a_repository_half_made() {
        let (root, work) = (Scratch::new("root"), Scratch::new("work"));
        let checkpoints = Checkpoints::new(&root.0);
        write(&work.0, "a.txt", "one\n");
        // Stop, just as it is being made.
        let gate = Gate::default();
        let git_dir = checkpoints.git_dir(&work.0);
        let lock = RepoLock::take(&git_dir, &gate).unwrap();
        assert!(gate.cancel());
        let shadow = Shadow { git_dir, work_tree: work.0.clone(), gate: &gate, _lock: lock };
        shadow.prepare(&root.0).unwrap();
        assert_eq!(shadow.snapshot("given up"), Err(CheckpointError::Cancelled));
        drop(shadow);
        checkpoints.snapshot(&work.0, "chat", "m1").unwrap();
        // And at other moments, seen from outside.
        for wait in [5, 20, 35, 50, 70, 90, 120] {
            let (root, work) = (Scratch::new("root"), Scratch::new("work"));
            let checkpoints = Checkpoints::new(&root.0);
            write(&work.0, "a.txt", "one\n");
            let gate = std::sync::Arc::new(Gate::default());
            let stopped = {
                let (checkpoints, work, gate) = (checkpoints.clone(), work.0.clone(), gate.clone());
                std::thread::spawn(move || {
                    let _ = checkpoints.snapshot_unless(&work, "chat", "m1", &gate);
                })
            };
            std::thread::sleep(Duration::from_millis(wait));
            gate.cancel();
            stopped.join().unwrap();
            let taken = checkpoints.snapshot(&work.0, "chat", "m2");
            assert!(taken.is_ok(), "stopped after {wait} ms: {taken:?}");
        }
    }

    #[test]
    fn stop_during_the_update_costs_no_checkpoint() {
        let (root, work) = (Scratch::new("root"), Scratch::new("work"));
        let checkpoints = Checkpoints::new(&root.0);
        write(&work.0, "a.txt", "one\n");
        let commit = checkpoints.snapshot(&work.0, "chat", "m1").unwrap();
        // One made before Bhippi wrote its own attributes; Stop comes just
        // when it is brought up to date.
        let git_dir = checkpoints.git_dir(&work.0);
        std::fs::remove_file(git_dir.join("info/attributes")).unwrap();
        let gate = Gate::default();
        let lock = RepoLock::take(&git_dir, &gate).unwrap();
        assert!(gate.cancel());
        let shadow = Shadow { git_dir, work_tree: work.0.clone(), gate: &gate, _lock: lock };
        assert_eq!(shadow.prepare(&root.0), Err(CheckpointError::Cancelled));
        drop(shadow);
        assert_eq!(checkpoints.checkpoint(&work.0, "chat", "m1"), Some(commit));
    }

    #[test]
    fn a_file_that_cannot_be_saved_first_is_left_as_it_is() {
        let (root, work) = (Scratch::new("root"), Scratch::new("work"));
        let checkpoints = Checkpoints::new(&root.0);
        write(&work.0, "notes.txt", "old\n");
        checkpoints.snapshot(&work.0, "chat", "m1").unwrap();
        write(&work.0, ".gitignore", "notes.txt\n");
        write(&work.0, "notes.txt", "newer\n");
        // Ignored by now, but git knows the file: undo brings it back.
        let restored = checkpoints.restore(&work.0, "chat", "m1").unwrap();
        assert_eq!(read(&work.0, "notes.txt").as_deref(), Some("old\n"));
        checkpoints.undo(&work.0, "chat", &restored.undo_ref).unwrap();
        assert_eq!(read(&work.0, "notes.txt").as_deref(), Some("newer\n"));
        // With a new index git does not know it: nothing could undo that.
        std::fs::write(checkpoints.git_dir(&work.0).join("index"), "").unwrap();
        let restored = checkpoints.restore(&work.0, "chat", "m1").unwrap();
        assert_eq!(read(&work.0, "notes.txt").as_deref(), Some("newer\n"));
        let failed: Vec<&str> = restored.failed.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(failed, ["notes.txt"]);
    }

    #[test]
    #[cfg(windows)]
    fn a_locked_file_does_not_stop_a_restore() {
        use std::os::windows::fs::OpenOptionsExt;
        let (root, work) = (Scratch::new("root"), Scratch::new("work"));
        let checkpoints = Checkpoints::new(&root.0);
        for name in ["a.txt", "b.txt", "c.txt"] {
            write(&work.0, name, "one\n");
        }
        checkpoints.snapshot(&work.0, "chat", "m1").unwrap();
        for name in ["a.txt", "b.txt", "c.txt"] {
            write(&work.0, name, "two\n");
        }
        // Open in another program that lets others read it only.
        let open = |name: &str| {
            std::fs::OpenOptions::new().read(true).share_mode(1).open(work.0.join(name)).unwrap()
        };
        let held = open("b.txt");
        let restored = checkpoints.restore(&work.0, "chat", "m1").unwrap();
        assert_eq!(restored.files.len(), 2);
        let failed: Vec<&str> = restored.failed.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(failed, ["b.txt"]);
        assert_eq!(read(&work.0, "a.txt").as_deref(), Some("one\n"));
        assert_eq!(read(&work.0, "c.txt").as_deref(), Some("one\n"));
        drop(held);
        // What was restored can still be undone; a file it cannot reach is named.
        let held = open("c.txt");
        let undone = checkpoints.undo(&work.0, "chat", &restored.undo_ref);
        assert!(matches!(&undone, Err(CheckpointError::Partial(f)) if f[0].path == "c.txt"));
        drop(held);
        checkpoints.undo(&work.0, "chat", &restored.undo_ref).unwrap();
        for name in ["a.txt", "b.txt", "c.txt"] {
            assert_eq!(read(&work.0, name).as_deref(), Some("two\n"));
        }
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
