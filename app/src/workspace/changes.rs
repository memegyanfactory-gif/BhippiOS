//! What the focused chat changed in its folder: the changed files, each one's
//! parsed diff, and reverting a file (after a confirmation, since it cannot
//! be undone). Shown by the Diff pane, counted by the session overview and
//! marked in the Files tree.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use bhippi_git::{
    Change, FileChange, changed_files, current_branch, full_file_diff_in, head_commit, revert_file,
};
use gpui::{AppContext as _, Context};

use super::Workspace;
use super::diff_model::{FileDiff, parse_unified};

/// Diffs are read for at most this many files; the rest are listed only.
const MAX_DIFFS: usize = 200;

#[derive(Default)]
pub struct ChangesState {
    /// The folder the changes belong to.
    pub dir: Option<PathBuf>,
    /// The checked-out branch, for the "main → working tree" label.
    pub branch: Option<String>,
    pub list: Option<Result<Vec<FileChange>, String>>,
    /// Parsed diffs by path (or why one could not be read).
    pub diffs: HashMap<String, Result<FileDiff, String>>,
    /// Files folded down to their header in the Diff pane.
    pub collapsed: HashSet<String>,
    /// Unchanged runs the user opened, by file and fold start.
    pub unfolded: HashSet<(String, usize)>,
    /// A revert waiting for the user to confirm it.
    pub confirm_revert: Option<FileChange>,
    /// The Diff pane lists the files above (or beside) the diffs.
    pub hide_list: bool,
    pub loading: bool,
    /// Side by side instead of unified.
    pub split: bool,
    /// The Diff pane's search, while open.
    pub search: Option<super::diff_search::DiffSearch>,
    /// Long lines wrap instead of scrolling sideways (remembered).
    pub wrap: bool,
    /// How far the lines are scrolled sideways, in pixels (both halves of
    /// the side-by-side view together; line numbers stay put).
    pub hx: f32,
    /// Where each file's block sat (px from the content's top) when the Diff
    /// pane last built only the rows near the screen.
    pub cull_tops: std::cell::RefCell<Vec<Option<f32>>>,
    /// Bumped per refresh, so a slow, older answer is ignored.
    generation: u64,
    /// What each diff was read from, so a refresh reads again only the
    /// files that changed since.
    stamps: HashMap<String, DiffStamp>,
    /// A refresh is reading the folder now.
    running: bool,
    /// Another refresh was asked for meanwhile: one more runs when this
    /// one ends (never several at once).
    again: bool,
}

/// What a file's diff depends on: the kind of change, the commit it is
/// compared with, and the file on disk (when written, how big).
#[derive(Clone, PartialEq, Eq)]
struct DiffStamp {
    change: Change,
    head: Option<String>,
    disk: Option<(std::time::SystemTime, u64)>,
}

impl DiffStamp {
    fn of(dir: &std::path::Path, file: &FileChange, head: &Option<String>) -> Self {
        let disk = std::fs::metadata(dir.join(file.native_path()))
            .ok()
            .and_then(|m| Some((m.modified().ok()?, m.len())));
        Self { change: file.change, head: head.clone(), disk }
    }
}

impl ChangesState {
    /// Lines added and removed across every file with a diff.
    pub fn totals(&self) -> (usize, usize) {
        self.diffs
            .values()
            .filter_map(|d| d.as_ref().ok())
            .fold((0, 0), |(a, r), d| (a + d.added, r + d.removed))
    }

    /// An empty state viewed side by side or not, wrapped or not.
    pub fn viewed(split: bool, wrap: bool) -> Self {
        Self { split, wrap, ..Default::default() }
    }

    /// A fresh state that keeps only how the pane is viewed (list shown,
    /// unified or split, wrap), for another folder or none.
    pub fn view_only(&self) -> Self {
        Self { hide_list: self.hide_list, split: self.split, wrap: self.wrap, ..Default::default() }
    }

    pub fn files(&self) -> &[FileChange] {
        match &self.list {
            Some(Ok(files)) => files,
            _ => &[],
        }
    }
}

struct Loaded {
    branch: Option<String>,
    list: Result<Vec<FileChange>, String>,
    /// Diffs read in this refresh; files not here kept the one they had.
    diffs: HashMap<String, Result<FileDiff, String>>,
    stamps: HashMap<String, DiffStamp>,
}

/// Reads the folder's changes. `known` are the stamps of the diffs the
/// caller already holds: a file whose stamp is the same is not read again.
fn load(dir: &std::path::Path, known: &HashMap<String, DiffStamp>) -> Loaded {
    let mut loaded = Loaded {
        branch: None,
        list: Ok(Vec::new()),
        diffs: HashMap::new(),
        stamps: HashMap::new(),
    };
    if !bhippi_git::is_repo(dir) {
        loaded.list =
            Err("This folder is not a git repository, so changes cannot be listed.".into());
        return loaded;
    }
    loaded.branch = current_branch(dir).ok().flatten();
    loaded.list = changed_files(dir).map_err(|e| e.to_string());
    let Ok(files) = &loaded.list else { return loaded };
    if files.is_empty() {
        return loaded;
    }
    let head = head_commit(dir).ok().flatten();
    for file in files.iter().take(MAX_DIFFS) {
        let stamp = DiffStamp::of(dir, file, &head);
        if known.get(&file.path) != Some(&stamp) {
            let diff = full_file_diff_in(dir, file, head.is_some())
                .map(|text| parse_unified(&text))
                .map_err(|e| e.to_string());
            loaded.diffs.insert(file.path.clone(), diff);
        }
        loaded.stamps.insert(file.path.clone(), stamp);
    }
    loaded
}

impl Workspace {
    /// The focused chat's working folder: its worktree, or the project folder.
    pub(super) fn focused_dir(&self) -> Option<PathBuf> {
        let chat_id = self.focused_chat_id()?;
        if let Some(dir) = self.cwds.get(&chat_id) {
            return Some(dir.clone());
        }
        let (_, project) = self.chat_and_project(&chat_id)?;
        Some(PathBuf::from(&project.path))
    }

    /// Re-reads the focused chat's changes and their diffs, off the UI thread.
    /// Also refreshes the Files tree when it is on screen.
    pub(super) fn refresh_changes(&mut self, cx: &mut Context<Self>) {
        if self.is_panel_open(super::PaneTab::Files) {
            self.refresh_browser(cx);
        }
        self.refresh_videos(cx);
        let Some(dir) = self.focused_dir() else {
            self.changes = self.changes.view_only();
            return;
        };
        if self.changes.dir.as_ref() != Some(&dir) {
            let search = self.changes.search.take();
            self.changes =
                ChangesState { dir: Some(dir.clone()), search, ..self.changes.view_only() };
        }
        // One refresh at a time: agents change files many times a second,
        // and each refresh starts git. What is asked meanwhile runs once,
        // when this one ends.
        if self.changes.running {
            self.changes.again = true;
            return;
        }
        self.changes.running = true;
        self.changes.loading = true;
        self.changes.generation += 1;
        let generation = self.changes.generation;
        let task = cx.background_spawn({
            let dir = dir.clone();
            // A diff that could not be read is tried again.
            let known: HashMap<String, DiffStamp> = self
                .changes
                .stamps
                .iter()
                .filter(|(path, _)| matches!(self.changes.diffs.get(*path), Some(Ok(_))))
                .map(|(path, stamp)| (path.clone(), stamp.clone()))
                .collect();
            async move { load(&dir, &known) }
        });
        cx.spawn(async move |this, cx| {
            let mut loaded = task.await;
            this.update(cx, |this, cx| {
                // Ignore an answer for a folder the pane has moved away from:
                // that folder's state is new and has its own refresh.
                if this.changes.dir.as_ref() != Some(&dir) || this.changes.generation != generation
                {
                    return;
                }
                let changes = &mut this.changes;
                changes.running = false;
                changes.loading = false;
                changes.branch = loaded.branch;
                // Files read again take their new diff; the others keep theirs.
                let mut diffs = std::mem::take(&mut changes.diffs);
                diffs.retain(|path, _| loaded.stamps.contains_key(path));
                diffs.extend(loaded.diffs.drain());
                changes.diffs = diffs;
                changes.stamps = loaded.stamps;
                if let Ok(files) = &loaded.list {
                    changes.collapsed.retain(|p| files.iter().any(|f| &f.path == p));
                    changes.unfolded.retain(|(p, _)| files.iter().any(|f| &f.path == p));
                }
                changes.list = Some(loaded.list);
                this.recompute_diff_hits();
                cx.notify();
                if std::mem::take(&mut this.changes.again) {
                    this.refresh_changes(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn revert(&mut self, file: FileChange, cx: &mut Context<Self>) {
        self.changes.confirm_revert = None;
        let Some(dir) = self.changes.dir.clone() else { return };
        let task =
            cx.background_spawn(async move { revert_file(&dir, &file).map_err(|e| e.to_string()) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                if let Err(message) = result {
                    this.error = Some(format!("Could not revert: {message}").into());
                }
                this.refresh_changes(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A chat's working folder (worktree or project folder), when known.
    pub fn chat_folder(&self, chat_id: &str) -> Option<PathBuf> {
        if let Some(dir) = self.cwds.get(chat_id) {
            return Some(dir.clone());
        }
        let (chat, project) = self.chat_and_project(chat_id)?;
        match chat.workspace {
            bhippi_protocol::WorkspaceMode::Worktree => {
                bhippi_core::chat_cwd(&self.store, chat_id, project).ok()
            }
            bhippi_protocol::WorkspaceMode::Shared => Some(PathBuf::from(&project.path)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) {
        let out = Command::new("git").arg("-C").arg(dir).args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }

    /// A refresh reads the diff of a file again only when the file, the
    /// kind of change or the commit it is compared with changed.
    #[test]
    fn a_refresh_reads_only_the_diffs_that_changed() {
        let dir = std::env::temp_dir().join(format!("bhippi-changes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "--quiet", "--initial-branch=main"]);
        git(&dir, &["config", "user.email", "test@example.invalid"]);
        git(&dir, &["config", "user.name", "Test"]);
        for name in ["a.txt", "b.txt", "c.txt"] {
            std::fs::write(dir.join(name), "one\n").unwrap();
        }
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "--quiet", "-m", "first"]);
        std::fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
        std::fs::write(dir.join("b.txt"), "one\ntwo\n").unwrap();
        std::fs::write(dir.join("new.txt"), "fresh\n").unwrap();

        // The first refresh reads all three.
        let first = load(&dir, &HashMap::new());
        let mut read: Vec<&str> = first.diffs.keys().map(String::as_str).collect();
        read.sort();
        assert_eq!(read, ["a.txt", "b.txt", "new.txt"]);
        assert!(first.diffs.values().all(|d| d.as_ref().is_ok_and(|d| d.added == 1)));
        assert_eq!(first.branch.as_deref(), Some("main"));

        // Nothing changed: nothing is read, every file keeps its stamp.
        let second = load(&dir, &first.stamps);
        assert!(second.diffs.is_empty(), "read again: {:?}", second.diffs.keys());
        assert_eq!(second.stamps.len(), 3);

        // One file written: only that one is read.
        std::fs::write(dir.join("b.txt"), "one\ntwo\nthree\n").unwrap();
        let third = load(&dir, &second.stamps);
        assert_eq!(third.diffs.keys().collect::<Vec<_>>(), ["b.txt"]);
        assert_eq!(third.diffs["b.txt"].as_ref().unwrap().added, 2);

        // A commit moves what the rest is compared with: they are read again,
        // and the committed file is no longer a change.
        git(&dir, &["commit", "--quiet", "-m", "second", "--", "b.txt"]);
        let fourth = load(&dir, &third.stamps);
        let mut read: Vec<&str> = fourth.diffs.keys().map(String::as_str).collect();
        read.sort();
        assert_eq!(read, ["a.txt", "new.txt"]);
        assert!(!fourth.stamps.contains_key("b.txt"));

        // A folder that is not a repository says so.
        let plain = dir.join("..").join(format!("bhippi-changes-plain-{}", std::process::id()));
        std::fs::create_dir_all(&plain).unwrap();
        let none = load(&plain, &HashMap::new());
        std::fs::remove_dir_all(&plain).ok();
        // (The temp folder may itself sit inside a repository on some machines.)
        if let Err(message) = &none.list {
            assert!(message.contains("not a git repository"));
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}
