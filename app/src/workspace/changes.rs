//! What the focused chat changed in its folder: the changed files, each one's
//! parsed diff, and reverting a file (after a confirmation, since it cannot
//! be undone). Shown by the Diff pane, counted by the session overview and
//! marked in the Files tree.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use bhippi_git::{FileChange, changed_files, current_branch, full_file_diff, revert_file};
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
    diffs: HashMap<String, Result<FileDiff, String>>,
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
        let Some(dir) = self.focused_dir() else {
            self.changes = self.changes.view_only();
            return;
        };
        if self.changes.dir.as_ref() != Some(&dir) {
            let search = self.changes.search.take();
            self.changes =
                ChangesState { dir: Some(dir.clone()), search, ..self.changes.view_only() };
        }
        if !bhippi_git::is_repo(&dir) {
            self.changes.list = Some(Err(
                "This folder is not a git repository, so changes cannot be listed.".into(),
            ));
            return;
        }
        self.changes.loading = true;
        self.changes.generation += 1;
        let generation = self.changes.generation;
        let task = cx.background_spawn({
            let dir = dir.clone();
            async move {
                let branch = current_branch(&dir).ok().flatten();
                let list = changed_files(&dir).map_err(|e| e.to_string());
                let mut diffs = HashMap::new();
                if let Ok(files) = &list {
                    for file in files.iter().take(MAX_DIFFS) {
                        let diff = full_file_diff(&dir, file)
                            .map(|text| parse_unified(&text))
                            .map_err(|e| e.to_string());
                        diffs.insert(file.path.clone(), diff);
                    }
                }
                Loaded { branch, list, diffs }
            }
        });
        cx.spawn(async move |this, cx| {
            let loaded = task.await;
            this.update(cx, |this, cx| {
                // Ignore an answer for a folder the pane has moved away from.
                if this.changes.dir.as_ref() != Some(&dir) || this.changes.generation != generation
                {
                    return;
                }
                let changes = &mut this.changes;
                changes.loading = false;
                changes.branch = loaded.branch;
                changes.diffs = loaded.diffs;
                if let Ok(files) = &loaded.list {
                    changes.collapsed.retain(|p| files.iter().any(|f| &f.path == p));
                    changes.unfolded.retain(|(p, _)| files.iter().any(|f| &f.path == p));
                }
                changes.list = Some(loaded.list);
                this.recompute_diff_hits();
                cx.notify();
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
