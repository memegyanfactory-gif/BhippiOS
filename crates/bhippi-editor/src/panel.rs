//! The Editor panel around the code views: file tabs with a dirty dot,
//! new / save / save as / rename, reloading files changed on disk, the
//! find / replace bar, Ctrl+P quick open, find in files, go to line, build
//! and run, the Problems list and the status bar.

use std::cell::Cell;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::Ellipsis as _;
use bhippi_ui::theme::{
    RADIUS_SM, TAB_H, TEXT_META, TEXT_UI, TOOLBAR_H, Theme, active_theme, mono_family,
};
use bhippi_ui::{TextInput, TextInputEvent};
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
    ScrollHandle, SharedString, Subscription, Task as Pending, Window, div, prelude::*, px,
};

use crate::buffer::Snippet;
use crate::disk::{OnDisk, Stamp, stamp};
use crate::find::{self, FindOptions, SearchResults};
use crate::keys::*;
use crate::lang::Lang;
use crate::more_menu::MoreMenu;
use crate::problems::{Problem, Severity};
use crate::tasks::{self, Task, TaskKind};
use crate::textfile::{self, Encoding, LineEnding};
use crate::view::{CodeEditor, EditorEvent, LineMark};

/// Files listed for quick open.
const MAX_FILES: usize = 50_000;
/// Matches shown by find in files.
const MAX_SEARCH_MATCHES: usize = 2_000;
/// Lines listed per file in find in files.
const SEARCH_LINES_PER_FILE: usize = 50;
/// Files ranked in quick open.
const QUICK_OPEN_ROWS: usize = 60;
const PROBLEMS_H: f32 = 180.;
/// How often open files are checked for changes on disk.
const DISK_POLL: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelEvent {
    /// Run `task` in a terminal tab in `cwd`; hand its output back with
    /// [`EditorPanel::finish_run`].
    RunTask { task: Task, cwd: PathBuf },
    /// The file shown changed (relative path), for the folder tree.
    ActiveFile(Option<String>),
    /// A file was created or renamed: the folder tree should re-list.
    FilesChanged,
    /// Ctrl+B: show or hide the folder tree beside the editor.
    ToggleTree,
    /// "Attach as context" on lines of `path` (absolute).
    AttachContext { path: PathBuf, snippet: Snippet },
    /// "Add comment" on lines of `path` (absolute).
    Comment { path: PathBuf, snippet: Snippet, comment: String },
}

enum TabState {
    Loading,
    Failed(String),
    Open(Entity<CodeEditor>),
}

/// Another chat working on a file (plan SW16), as the workspace read it from
/// that chat's tool call: the file, and the lines when the call names them
/// (`lines`) or the text an edit replaces (`find`, located in the open file).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentWork {
    /// Absolute, or relative to the panel's root.
    pub path: String,
    /// e.g. "Mercury · Editing".
    pub label: SharedString,
    /// The chat's two letters, e.g. "ME".
    pub badge: SharedString,
    pub editing: bool,
    pub lines: Option<Range<usize>>,
    pub find: Option<String>,
}

/// The lines (0-based, end exclusive) of the one place `needle` occurs in
/// `text`; `None` when it is missing, empty or occurs more than once.
pub fn find_lines(text: &str, needle: &str) -> Option<Range<usize>> {
    let needle = needle.replace('\r', "");
    if needle.trim().is_empty() {
        return None;
    }
    let start = text.find(&needle)?;
    if text[start + 1..].contains(&needle) {
        return None;
    }
    let first = text[..start].matches('\n').count();
    let span = needle.trim_end_matches('\n').matches('\n').count();
    Some(first..first + span + 1)
}

struct Tab {
    /// Stays the same across renames (async results find their tab by it).
    id: u64,
    abs: PathBuf,
    /// A new file never saved: `abs` is only a suggested name.
    untitled: bool,
    state: TabState,
    line_ending: LineEnding,
    encoding: Encoding,
    /// The file on disk as last loaded or saved, and whether it changed since.
    disk: OnDisk,
    /// A Markdown file shown rendered (Preview) instead of as code.
    preview: bool,
    /// The rendered Markdown for the text version it was parsed from.
    preview_blocks: Option<(u64, std::rc::Rc<Vec<bhippi_ui::markdown::Block>>)>,
    /// Where the rendered Markdown is scrolled to.
    preview_page: bhippi_ui::markdown::PageState,
    _subscription: Option<Subscription>,
}

/// A Markdown file (shown as Preview or Code).
pub fn is_markdown(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["md", "markdown", "mdx", "mdown", "mkd"].contains(&e.to_ascii_lowercase().as_str())
    })
}

struct FindBar {
    query: Entity<TextInput>,
    replace: Entity<TextInput>,
    show_replace: bool,
    opts: FindOptions,
    /// Char ranges in the active file.
    matches: Vec<Range<usize>>,
    current: Option<usize>,
    error: Option<String>,
}

enum Overlay {
    None,
    QuickOpen {
        input: Entity<TextInput>,
        selected: usize,
    },
    Search {
        input: Entity<TextInput>,
        results: Option<Result<SearchResults, String>>,
        generation: u64,
        selected: usize,
    },
    GoToLine(Entity<TextInput>),
    /// F2: a new name for the shown file.
    Rename(Entity<TextInput>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum RunState {
    Running(String),
    Done { label: String, success: bool },
}

pub struct EditorPanel {
    root: Option<PathBuf>,
    tabs: Vec<Tab>,
    active: usize,
    next_tab_id: u64,
    untitled_count: u32,
    focus: FocusHandle,
    find: Option<FindBar>,
    overlay: Overlay,
    /// The overlay list, and whether to bring its selected row into view.
    overlay_scroll: ScrollHandle,
    /// The file tabs strip, and the tab last scrolled into view.
    tabs_scroll: ScrollHandle,
    tabs_shown: std::cell::Cell<Option<usize>>,
    scroll_selected: Cell<bool>,
    files: Vec<String>,
    files_generation: u64,
    problems: Vec<Problem>,
    agent_work: Vec<AgentWork>,
    show_problems: bool,
    run: Option<RunState>,
    /// A message for the status bar (save errors, replace counts).
    notice: Option<String>,
    /// The tab whose close is waiting on Save / Don't save / Cancel.
    closing: Option<u64>,
    /// Focus the active editor at the next frame.
    focus_editor: bool,
    /// The ⋯ button (auto save, word wrap).
    more: Entity<MoreMenu>,
}

impl EventEmitter<PanelEvent> for EditorPanel {}

impl Focusable for EditorPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// Paths compare without case and with either slash (Windows).
fn same_path(a: &Path, b: &Path) -> bool {
    let norm =
        |p: &Path| p.to_string_lossy().replace('\\', "/").trim_end_matches('/').to_lowercase();
    norm(a) == norm(b)
}

fn native(path: &str) -> PathBuf {
    if cfg!(windows) { PathBuf::from(path.replace('/', "\\")) } else { PathBuf::from(path) }
}

/// Whether `name` can be a file name on its own (no folders, nothing Windows refuses).
pub fn valid_file_name(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.ends_with('.')
        && !name.chars().any(|c| matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        && !name.chars().any(char::is_control)
}

impl EditorPanel {
    pub fn new(cx: &mut Context<Self>) -> Self {
        // Watch open files for changes made outside the editor.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(DISK_POLL).await;
                let Ok(jobs) = this.update(cx, |this, cx| this.disk_jobs(cx)) else { break };
                if jobs.is_empty() {
                    continue;
                }
                let changed = cx.background_executor().spawn(async move { check_disk(jobs) }).await;
                if changed.is_empty() {
                    continue;
                }
                if this.update(cx, |this, cx| this.apply_disk(changed, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            root: None,
            tabs: Vec::new(),
            active: 0,
            next_tab_id: 1,
            untitled_count: 0,
            focus: cx.focus_handle(),
            find: None,
            overlay: Overlay::None,
            overlay_scroll: ScrollHandle::new(),
            tabs_scroll: ScrollHandle::new(),
            tabs_shown: std::cell::Cell::new(None),
            scroll_selected: Cell::new(false),
            files: Vec::new(),
            files_generation: 0,
            problems: Vec::new(),
            agent_work: Vec::new(),
            show_problems: false,
            run: None,
            notice: None,
            closing: None,
            focus_editor: false,
            more: cx.new(|_| MoreMenu::new("editor-more")),
        }
    }

    /// The ⋯ menu (for the smoke screens).
    pub fn more_menu(&self) -> Entity<MoreMenu> {
        self.more.clone()
    }

    /// Closes the shown tab, throwing away its unsaved edits (the smoke run).
    pub fn discard_active(&mut self, cx: &mut Context<Self>) {
        if let Some(editor) = self.active_editor() {
            editor.update(cx, |e, cx| e.mark_saved(cx));
        }
        if self.active < self.tabs.len() {
            self.remove_tab(self.active, cx);
        }
    }

    pub fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    /// The folder files are opened from, searched and built in. Open tabs
    /// stay (they keep their full paths).
    pub fn set_root(&mut self, root: Option<PathBuf>, cx: &mut Context<Self>) {
        let same = match (&self.root, &root) {
            (Some(a), Some(b)) => same_path(a, b),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        self.root = root;
        self.files.clear();
        self.problems.clear();
        self.run = None;
        self.refresh_files(cx);
        cx.notify();
    }

    /// Lists the folder for quick open, off the UI thread.
    pub fn refresh_files(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        self.files_generation += 1;
        let generation = self.files_generation;
        let task = cx.background_spawn(async move { list_files(&root) });
        cx.spawn(async move |this, cx| {
            let files = task.await;
            this.update(cx, |this, cx| {
                if this.files_generation == generation {
                    this.files = files;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn has_tabs(&self) -> bool {
        !self.tabs.is_empty()
    }

    /// The shown file relative to the root (`/` separators), when under it.
    pub fn active_path(&self) -> Option<String> {
        self.tabs.get(self.active).filter(|t| !t.untitled).and_then(|t| self.relative(&t.abs))
    }

    /// The shown file's editor.
    pub fn active_editor(&self) -> Option<Entity<CodeEditor>> {
        match self.tabs.get(self.active).map(|t| &t.state) {
            Some(TabState::Open(editor)) => Some(editor.clone()),
            _ => None,
        }
    }

    /// The names of the files with unsaved changes (asked about on quitting).
    pub fn unsaved(&self, cx: &App) -> Vec<String> {
        self.tabs.iter().filter(|t| tab_dirty(t, cx)).map(|t| self.tab_name(t)).collect()
    }

    /// Saves every file with unsaved changes before quitting; new ones ask
    /// where to go, one after another. True when nothing is left unsaved.
    pub fn save_before_quit(&mut self, cx: &mut Context<Self>) -> Pending<bool> {
        self.save_all(cx);
        let new: Vec<u64> =
            self.tabs.iter().filter(|t| t.untitled && tab_dirty(t, cx)).map(|t| t.id).collect();
        cx.spawn(async move |this, cx| {
            for id in new {
                let asked = this.update(cx, |this, cx| {
                    let (dir, name) = this.suggested_path(id)?;
                    Some(bhippi_ui::outside::prompt_for_new_path(cx, &dir, name.as_deref()))
                });
                let Ok(Some(answer)) = asked else { continue };
                let Ok(Ok(Some(path))) = answer.await else { return false };
                let saved = this.update(cx, |this, cx| {
                    this.tab_index(id).is_some_and(|ix| this.write(ix, Some(path), cx))
                });
                if !saved.unwrap_or(false) {
                    return false;
                }
            }
            this.update(cx, |this, cx| this.unsaved(cx).is_empty()).unwrap_or(false)
        })
    }

    fn relative(&self, abs: &Path) -> Option<String> {
        let root = self.root.as_ref()?;
        let rel = abs.strip_prefix(root).ok()?;
        Some(rel.to_string_lossy().replace('\\', "/"))
    }

    fn absolute(&self, path: &str) -> Option<PathBuf> {
        let p = Path::new(path);
        if p.is_absolute() {
            return Some(p.to_path_buf());
        }
        Some(self.root.as_ref()?.join(native(path)))
    }

    fn tab_index(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    fn new_tab(&mut self, abs: PathBuf, untitled: bool, state: TabState) -> u64 {
        let abs_for_preview = abs.clone();
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        self.tabs.push(Tab {
            id,
            abs,
            untitled,
            state,
            line_ending: LineEnding::native(),
            encoding: Encoding::Utf8,
            disk: OnDisk::default(),
            // Markdown opens rendered; a new file starts as code to write in.
            preview: !untitled && is_markdown(&abs_for_preview),
            preview_blocks: None,
            preview_page: bhippi_ui::markdown::PageState::new(),
            _subscription: None,
        });
        self.active = self.tabs.len() - 1;
        id
    }

    /// Opens `path` (relative to the root, or absolute), or shows its tab,
    /// and puts the caret at `at` (0-based line, column) when given.
    pub fn open(&mut self, path: &str, at: Option<(usize, usize)>, cx: &mut Context<Self>) {
        let Some(abs) = self.absolute(path) else { return };
        self.open_abs(abs, at, cx);
    }

    fn open_abs(&mut self, abs: PathBuf, at: Option<(usize, usize)>, cx: &mut Context<Self>) {
        self.focus_editor = true;
        if let Some(ix) = self.tabs.iter().position(|t| !t.untitled && same_path(&t.abs, &abs)) {
            self.activate(ix, cx);
            if let (Some((line, col)), TabState::Open(editor)) = (at, &self.tabs[ix].state) {
                editor.update(cx, |e, cx| e.go_to(line, col, cx));
                self.tabs[ix].preview = false;
            }
            return;
        }
        let id = self.new_tab(abs.clone(), false, TabState::Loading);
        let task = cx.background_spawn(async move {
            let disk = stamp(&abs);
            (read_file(&abs), disk)
        });
        cx.spawn(async move |this, cx| {
            let (result, disk) = task.await;
            this.update(cx, |this, cx| this.loaded(id, result, disk, at, cx)).ok();
        })
        .detach();
        self.active_changed(cx);
    }

    /// A code view for `text`, wired to the panel.
    fn make_editor(
        &mut self,
        text: &str,
        lang: Lang,
        cx: &mut Context<Self>,
    ) -> (Entity<CodeEditor>, Subscription) {
        let editor = cx.new(|cx| CodeEditor::new(text, lang, cx));
        let subscription = cx.subscribe(&editor, |this, editor, event: &EditorEvent, cx| {
            let tab = this
                .tabs
                .iter()
                .position(|t| matches!(&t.state, TabState::Open(e) if *e == editor));
            match event {
                EditorEvent::Edited if this.find.is_some() => this.update_matches(false, cx),
                EditorEvent::AttachContext(snippet) => {
                    if let Some(ix) = tab {
                        let path = this.tabs[ix].abs.clone();
                        cx.emit(PanelEvent::AttachContext { path, snippet: snippet.clone() });
                    }
                }
                EditorEvent::Comment { snippet, comment } => {
                    if let Some(ix) = tab {
                        let path = this.tabs[ix].abs.clone();
                        cx.emit(PanelEvent::Comment {
                            path,
                            snippet: snippet.clone(),
                            comment: comment.clone(),
                        });
                    }
                }
                // A new file asks where to go first and a conflict waits for
                // its answer: auto save leaves those alone.
                EditorEvent::AutoSave => {
                    if let Some(ix) = tab
                        && !this.tabs[ix].untitled
                        && !this.tabs[ix].disk.conflict
                    {
                        this.write(ix, None, cx);
                    }
                }
                _ => {}
            }
            cx.notify();
        });
        (editor, subscription)
    }

    fn loaded(
        &mut self,
        id: u64,
        result: Result<textfile::Decoded, String>,
        disk: Option<Stamp>,
        at: Option<(usize, usize)>,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.tab_index(id) else { return };
        match result {
            Ok(decoded) => {
                let lang = Lang::from_path(&self.tabs[ix].abs.to_string_lossy());
                let (editor, subscription) = self.make_editor(&decoded.text, lang, cx);
                if let Some((line, col)) = at {
                    editor.update(cx, |e, cx| e.go_to(line, col, cx));
                }
                let tab = &mut self.tabs[ix];
                // A jump to a line (search, Problems) shows the code there.
                if at.is_some() {
                    tab.preview = false;
                }
                tab.line_ending = decoded.line_ending;
                tab.encoding = decoded.encoding;
                tab.disk = OnDisk::new(disk);
                tab.state = TabState::Open(editor);
                tab._subscription = Some(subscription);
                self.apply_marks(ix, cx);
                self.apply_agent_marks(ix, cx);
                if ix == self.active && self.find.is_some() {
                    self.update_matches(false, cx);
                }
            }
            Err(message) => self.tabs[ix].state = TabState::Failed(message),
        }
        cx.notify();
    }

    /// Ctrl+N: an empty, unsaved file (Ctrl+S asks where to put it).
    pub fn new_file(&mut self, cx: &mut Context<Self>) {
        self.untitled_count += 1;
        let name = format!("Untitled-{}", self.untitled_count);
        let abs = self.root.clone().unwrap_or_else(std::env::temp_dir).join(name);
        let (editor, subscription) = self.make_editor("", Lang::from_path(""), cx);
        let id = self.new_tab(abs, true, TabState::Open(editor));
        if let Some(ix) = self.tab_index(id) {
            self.tabs[ix]._subscription = Some(subscription);
        }
        self.focus_editor = true;
        self.active_changed(cx);
    }

    fn activate(&mut self, ix: usize, cx: &mut Context<Self>) {
        if ix < self.tabs.len() {
            self.active = ix;
            self.focus_editor = true;
            self.active_changed(cx);
        }
    }

    fn active_changed(&mut self, cx: &mut Context<Self>) {
        if self.find.is_some() {
            self.update_matches(false, cx);
        }
        cx.emit(PanelEvent::ActiveFile(self.active_path()));
        cx.notify();
    }

    /// Closes tab `ix`; one with unsaved changes asks Save / Don't save / Cancel first.
    pub fn close(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(ix) else { return };
        if tab_dirty(tab, cx) {
            self.closing = Some(tab.id);
            self.active = ix;
            self.active_changed(cx);
            return;
        }
        self.remove_tab(ix, cx);
    }

    fn remove_tab(&mut self, ix: usize, cx: &mut Context<Self>) {
        if ix >= self.tabs.len() {
            return;
        }
        let id = self.tabs[ix].id;
        if self.closing == Some(id) {
            self.closing = None;
        }
        self.notice = None;
        self.tabs.remove(ix);
        if self.active > ix || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        self.focus_editor = true;
        self.active_changed(cx);
    }

    /// The close prompt's answer: save (then close), discard, or cancel.
    fn answer_close(&mut self, answer: CloseAnswer, cx: &mut Context<Self>) {
        let Some(id) = self.closing.take() else { return };
        let Some(ix) = self.tab_index(id) else { return };
        match answer {
            CloseAnswer::Save => {
                if self.tabs[ix].untitled {
                    self.save_as(ix, true, cx);
                } else if self.write(ix, None, cx) {
                    self.remove_tab(ix, cx);
                }
            }
            CloseAnswer::Discard => self.remove_tab(ix, cx),
            CloseAnswer::Cancel => {
                self.focus_editor = true;
                cx.notify();
            }
        }
    }

    /// Ctrl+S: writes the shown file (keeping its line endings and
    /// encoding); a new file asks where first.
    pub fn save(&mut self, cx: &mut Context<Self>) {
        let ix = self.active;
        let Some(tab) = self.tabs.get(ix) else { return };
        if tab.untitled {
            self.save_as(ix, false, cx);
        } else {
            self.write(ix, None, cx);
        }
    }

    /// Writes tab `ix` to `to` (a new name) or its own path. True when
    /// written; its own file is left alone when something else changed it
    /// (the "Changed on disk" bar asks what to do).
    fn write(&mut self, ix: usize, to: Option<PathBuf>, cx: &mut Context<Self>) -> bool {
        let Some(tab) = self.tabs.get_mut(ix) else { return false };
        let TabState::Open(editor) = &tab.state else { return false };
        let editor = editor.clone();
        if to.is_none() && !editor.read(cx).is_dirty() && tab.disk.is_newer(&tab.abs) {
            // Nothing of the user's to save: the disk check loads it again.
            return false;
        }
        if to.is_none() && !tab.disk.unchanged(&tab.abs) {
            self.notice = Some(changed_notice(&self.tab_name(&self.tabs[ix])));
            cx.notify();
            return false;
        }
        let path = to.clone().unwrap_or_else(|| tab.abs.clone());
        let text = editor.read(cx).buffer.text();
        let bytes = textfile::encode(&text, tab.line_ending, tab.encoding);
        if let Err(err) = bhippi_formats::save::write_file(&path, &bytes) {
            self.notice = Some(format!("Could not save {}: {err}", path.display()));
            cx.notify();
            return false;
        }
        let renamed = to.is_some() || tab.untitled;
        let tab = &mut self.tabs[ix];
        tab.abs = path.clone();
        tab.untitled = false;
        tab.disk = OnDisk::new(stamp(&path));
        editor.update(cx, |e, cx| {
            if renamed {
                e.set_lang(Lang::from_path(&path.to_string_lossy()), cx);
            }
            e.mark_saved(cx);
        });
        self.notice = None;
        if renamed {
            self.files_changed(cx);
        }
        cx.notify();
        true
    }

    /// Ctrl+Shift+S: asks for a path (the system dialog), then writes there.
    pub fn save_as(&mut self, ix: usize, then_close: bool, cx: &mut Context<Self>) {
        let Some(id) = self.tabs.get(ix).map(|t| t.id) else { return };
        let Some((dir, name)) = self.suggested_path(id) else { return };
        let answer = bhippi_ui::outside::prompt_for_new_path(cx, &dir, name.as_deref());
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = answer.await else { return };
            this.update(cx, |this, cx| {
                let Some(ix) = this.tab_index(id) else { return };
                if this.write(ix, Some(path), cx) && then_close {
                    this.remove_tab(ix, cx);
                } else {
                    this.active_changed(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// The folder and name the system's save dialog starts with for tab `id`.
    fn suggested_path(&self, id: u64) -> Option<(PathBuf, Option<String>)> {
        let tab = self.tabs.get(self.tab_index(id)?)?;
        let dir = tab
            .abs
            .parent()
            .map(Path::to_path_buf)
            .or_else(|| self.root.clone())
            .unwrap_or_else(std::env::temp_dir);
        let name = tab.abs.file_name().map(|n| n.to_string_lossy().to_string());
        Some((dir, name))
    }

    /// F2: renames the shown file on disk (a new file is saved under the name).
    pub fn rename_active(&mut self, name: &str, cx: &mut Context<Self>) {
        let name = name.trim();
        if !valid_file_name(name) {
            self.notice = Some(format!("\"{name}\" is not a valid file name."));
            cx.notify();
            return;
        }
        let ix = self.active;
        let Some(tab) = self.tabs.get(ix) else { return };
        let Some(dir) = tab.abs.parent().map(Path::to_path_buf) else { return };
        let to = dir.join(name);
        if same_path(&to, &tab.abs) && !tab.untitled {
            return;
        }
        if to.exists() && !same_path(&to, &tab.abs) {
            self.notice = Some(format!("{name} already exists here."));
            cx.notify();
            return;
        }
        if tab.untitled {
            self.write(ix, Some(to), cx);
            self.active_changed(cx);
            return;
        }
        match std::fs::rename(&tab.abs, &to) {
            Ok(()) => {
                let tab = &mut self.tabs[ix];
                tab.abs = to.clone();
                tab.disk.stamp = stamp(&to);
                if let TabState::Open(editor) = &tab.state {
                    let lang = Lang::from_path(&to.to_string_lossy());
                    editor.update(cx, |e, cx| e.set_lang(lang, cx));
                }
                self.notice = None;
                self.files_changed(cx);
                self.active_changed(cx);
            }
            Err(err) => {
                self.notice = Some(format!("Could not rename: {err}"));
                cx.notify();
            }
        }
    }

    fn files_changed(&mut self, cx: &mut Context<Self>) {
        self.refresh_files(cx);
        cx.emit(PanelEvent::FilesChanged);
    }

    // ------------------------------------------------------------ disk

    /// Open files to check: (tab, path, stamp when loaded or saved).
    fn disk_jobs(&self, _: &mut Context<Self>) -> Vec<(u64, PathBuf, Option<Stamp>)> {
        self.tabs
            .iter()
            .filter(|t| !t.untitled && matches!(t.state, TabState::Open(_)))
            .map(|t| (t.id, t.abs.clone(), t.disk.stamp))
            .collect()
    }

    /// Files changed on disk: clean ones reload; ones with unsaved changes
    /// get the "Changed on disk" bar.
    fn apply_disk(&mut self, changed: Vec<DiskChange>, cx: &mut Context<Self>) {
        for change in changed {
            let Some(ix) = self.tab_index(change.id) else { continue };
            let dirty = tab_dirty(&self.tabs[ix], cx);
            let tab = &mut self.tabs[ix];
            tab.disk.stamp = change.stamp;
            let Ok(decoded) = change.text else { continue };
            let TabState::Open(editor) = &tab.state else { continue };
            if dirty {
                tab.disk.conflict = true;
            } else {
                tab.line_ending = decoded.line_ending;
                tab.encoding = decoded.encoding;
                tab.disk.conflict = false;
                editor.update(cx, |e, cx| e.reload(&decoded.text, cx));
            }
        }
        cx.notify();
    }

    /// The "Changed on disk" bar's answer.
    fn resolve_conflict(&mut self, reload: bool, cx: &mut Context<Self>) {
        let ix = self.active;
        let Some(tab) = self.tabs.get_mut(ix) else { return };
        tab.disk.keep_mine();
        self.notice = None;
        if reload {
            let TabState::Open(editor) = &tab.state else { return };
            let editor = editor.clone();
            match read_file(&tab.abs) {
                Ok(decoded) => {
                    tab.line_ending = decoded.line_ending;
                    tab.encoding = decoded.encoding;
                    tab.disk.stamp = stamp(&tab.abs);
                    // One undo step, so Ctrl+Z brings the unsaved text back.
                    editor.update(cx, |e, cx| e.reload(&decoded.text, cx));
                }
                Err(message) => {
                    tab.disk.conflict = true;
                    self.notice = Some(format!("Could not reload: {message}"));
                }
            }
        }
        self.focus_editor = true;
        cx.notify();
    }

    /// For tests and demos: marks the shown file as changed on disk.
    pub fn demo_conflict(&mut self, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.disk.conflict = true;
            cx.notify();
        }
    }

    /// For tests and demos: asks to close the shown tab as Ctrl+W would.
    pub fn demo_close_prompt(&mut self, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get(self.active) {
            self.closing = Some(tab.id);
            cx.notify();
        }
    }

    // ------------------------------------------------------------ find

    fn text_input(placeholder: &str, cx: &mut Context<Self>) -> Entity<TextInput> {
        let placeholder = placeholder.to_string();
        cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder(placeholder, cx);
            input.set_max_lines(1, cx);
            input
        })
    }

    /// Opens the find bar (with replace when asked), seeded with the selection.
    pub fn open_find(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        let seed = self.active_editor().and_then(|e| e.read(cx).selected_word());
        if self.find.is_none() {
            let query = Self::text_input("Find", cx);
            let replace_input = Self::text_input("Replace", cx);
            cx.subscribe(&query, |this, _, event: &TextInputEvent, cx| match event {
                TextInputEvent::Changed => this.update_matches(true, cx),
                TextInputEvent::Submit(_) => this.step_match(true, cx),
                // Pasted images only mean something in a chat composer.
                TextInputEvent::PasteImage { .. } => {}
            })
            .detach();
            cx.subscribe(&replace_input, |this, _, event: &TextInputEvent, cx| {
                if let TextInputEvent::Submit(_) = event {
                    this.replace_one(cx);
                }
            })
            .detach();
            self.find = Some(FindBar {
                query,
                replace: replace_input,
                show_replace: replace,
                opts: FindOptions::default(),
                matches: Vec::new(),
                current: None,
                error: None,
            });
        }
        let Some(bar) = self.find.as_mut() else { return };
        bar.show_replace |= replace;
        if let Some(seed) = seed {
            bar.query.update(cx, |q, cx| q.set_text(seed, cx));
        }
        let focus = if replace && bar.show_replace && !bar.query.read(cx).text().is_empty() {
            bar.replace.clone()
        } else {
            bar.query.clone()
        };
        focus.read(cx).focus(window);
        self.update_matches(true, cx);
    }

    /// Sets the find query (and options) without the keyboard, for demos and tests.
    pub fn set_find_query(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_find(false, window, cx);
        if let Some(bar) = &self.find {
            bar.query.update(cx, |q, cx| q.set_text(query.to_string(), cx));
        }
        self.update_matches(true, cx);
    }

    fn close_find(&mut self, cx: &mut Context<Self>) {
        self.find = None;
        if let Some(editor) = self.active_editor() {
            editor.update(cx, |e, cx| e.set_matches(Vec::new(), None, cx));
        }
        self.focus_editor = true;
        cx.notify();
    }

    /// Recomputes the matches in the shown file; `jump` selects the first
    /// one at or after the caret.
    fn update_matches(&mut self, jump: bool, cx: &mut Context<Self>) {
        let Some(editor) = self.active_editor() else {
            if let Some(bar) = self.find.as_mut() {
                bar.matches.clear();
                bar.current = None;
            }
            cx.notify();
            return;
        };
        let Some(bar) = self.find.as_mut() else { return };
        let query = bar.query.read(cx).text().to_string();
        let (text, caret) = {
            let e = editor.read(cx);
            (e.buffer.text(), e.buffer.primary().start())
        };
        match find::find_all(&text, &query, bar.opts) {
            Ok(ranges) => {
                bar.error = None;
                let rope = editor.read(cx).buffer.rope().clone();
                bar.matches = ranges
                    .into_iter()
                    .map(|r| rope.byte_to_char(r.start)..rope.byte_to_char(r.end))
                    .collect();
            }
            Err(message) => {
                bar.error = Some(message);
                bar.matches.clear();
            }
        }
        if bar.matches.is_empty() {
            bar.current = None;
        } else if jump || bar.current.is_none_or(|c| c >= bar.matches.len()) {
            bar.current = Some(bar.matches.iter().position(|m| m.start >= caret).unwrap_or(0));
        }
        let (matches, current) = (bar.matches.clone(), bar.current);
        editor.update(cx, |e, cx| {
            e.set_matches(matches.clone(), current, cx);
            if jump && let Some(m) = current.and_then(|c| matches.get(c)) {
                e.select_range(m.clone(), cx);
            }
        });
        cx.notify();
    }

    fn step_match(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(editor) = self.active_editor() else { return };
        let Some(bar) = self.find.as_mut() else { return };
        if bar.matches.is_empty() {
            return;
        }
        let n = bar.matches.len();
        let next = match bar.current {
            Some(c) if forward => (c + 1) % n,
            Some(c) => (c + n - 1) % n,
            None => 0,
        };
        bar.current = Some(next);
        let (matches, m) = (bar.matches.clone(), bar.matches[next].clone());
        editor.update(cx, |e, cx| {
            e.set_matches(matches, Some(next), cx);
            e.select_range(m, cx);
        });
        cx.notify();
    }

    fn replace_one(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.active_editor() else { return };
        let Some(bar) = self.find.as_ref() else { return };
        let Some(m) = bar.current.and_then(|c| bar.matches.get(c)).cloned() else { return };
        let query = bar.query.read(cx).text().to_string();
        let with = bar.replace.read(cx).text().to_string();
        let opts = bar.opts;
        editor.update(cx, |e, cx| {
            let text = e.buffer.text();
            let rope = e.buffer.rope();
            let bytes = rope.char_to_byte(m.start)..rope.char_to_byte(m.end);
            let replacement = find::replacement_for(&text, bytes, &query, &with, opts);
            e.edit(cx, |b| b.replace_ranges(vec![(m.clone(), replacement)]));
        });
        // The caret sits after the replacement: the next match follows it.
        self.update_matches(true, cx);
    }

    fn replace_all(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.active_editor() else { return };
        let Some(bar) = self.find.as_ref() else { return };
        let query = bar.query.read(cx).text().to_string();
        let with = bar.replace.read(cx).text().to_string();
        let opts = bar.opts;
        let mut count = 0;
        editor.update(cx, |e, cx| {
            let text = e.buffer.text();
            let Ok(changes) = find::replace_all(&text, &query, &with, opts) else { return };
            let rope = e.buffer.rope().clone();
            let changes: Vec<(Range<usize>, String)> = changes
                .into_iter()
                .map(|(r, t)| (rope.byte_to_char(r.start)..rope.byte_to_char(r.end), t))
                .collect();
            count = changes.len();
            e.edit(cx, |b| b.replace_ranges(changes));
        });
        self.notice =
            Some(format!("Replaced {count} occurrence{}.", if count == 1 { "" } else { "s" }));
        self.update_matches(false, cx);
    }

    fn toggle_option(&mut self, which: u8, cx: &mut Context<Self>) {
        if let Some(bar) = self.find.as_mut() {
            match which {
                0 => bar.opts.case_sensitive = !bar.opts.case_sensitive,
                1 => bar.opts.whole_word = !bar.opts.whole_word,
                _ => bar.opts.regex = !bar.opts.regex,
            }
        }
        self.update_matches(true, cx);
    }

    // ------------------------------------------------------------ overlays

    pub fn open_quick_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.files.is_empty() {
            self.refresh_files(cx);
        }
        let input = Self::text_input("Go to file (type part of its name)", cx);
        cx.subscribe_in(
            &input,
            window,
            |this, _, event: &TextInputEvent, window, cx| match event {
                TextInputEvent::Changed => {
                    if let Overlay::QuickOpen { selected, .. } = &mut this.overlay {
                        *selected = 0;
                    }
                    this.scroll_selected.set(true);
                    cx.notify();
                }
                TextInputEvent::Submit(_) => this.open_selected(window, cx),
                TextInputEvent::PasteImage { .. } => {}
            },
        )
        .detach();
        input.read(cx).focus(window);
        self.overlay = Overlay::QuickOpen { input, selected: 0 };
        cx.notify();
    }

    /// Opens find in files, searching for `query` when given.
    pub fn open_search(
        &mut self,
        query: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let seed = query
            .map(str::to_string)
            .or_else(|| self.active_editor().and_then(|e| e.read(cx).selected_word()));
        let input = Self::text_input("Search in files", cx);
        cx.subscribe_in(
            &input,
            window,
            |this, _, event: &TextInputEvent, window, cx| match event {
                TextInputEvent::Changed => this.run_search(cx),
                TextInputEvent::Submit(_) => this.open_selected(window, cx),
                TextInputEvent::PasteImage { .. } => {}
            },
        )
        .detach();
        if let Some(seed) = seed {
            input.update(cx, |i, cx| i.set_text(seed, cx));
        }
        input.read(cx).focus(window);
        self.overlay = Overlay::Search { input, results: None, generation: 0, selected: 0 };
        self.run_search(cx);
    }

    fn run_search(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        let opts = self.find.as_ref().map(|b| b.opts).unwrap_or_default();
        let Overlay::Search { input, results, generation, selected } = &mut self.overlay else {
            return;
        };
        let query = input.read(cx).text().to_string();
        *generation += 1;
        *selected = 0;
        let current = *generation;
        if query.is_empty() {
            *results = None;
            cx.notify();
            return;
        }
        let task = cx.background_spawn(async move {
            find::search_files(&root, &query, opts, MAX_SEARCH_MATCHES)
        });
        cx.spawn(async move |this, cx| {
            let found = task.await;
            this.update(cx, |this, cx| {
                if let Overlay::Search { results, generation, .. } = &mut this.overlay
                    && *generation == current
                {
                    *results = Some(found);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The rows of the open list overlay: (path, where to put the caret).
    fn overlay_items(&self, cx: &App) -> Vec<(String, Option<(usize, usize)>)> {
        match &self.overlay {
            Overlay::QuickOpen { input, .. } => {
                let query = input.read(cx).text().to_string();
                crate::fuzzy::rank(&query, &self.files, QUICK_OPEN_ROWS)
                    .into_iter()
                    .map(|(p, _)| (p.to_string(), None))
                    .collect()
            }
            Overlay::Search { results: Some(Ok(found)), .. } => search_items(found),
            _ => Vec::new(),
        }
    }

    /// Up / Down in quick open and find in files.
    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let count = self.overlay_items(cx).len();
        let selected = match &mut self.overlay {
            Overlay::QuickOpen { selected, .. } | Overlay::Search { selected, .. } => selected,
            _ => return,
        };
        if count == 0 {
            return;
        }
        *selected = (*selected as isize + delta).rem_euclid(count as isize) as usize;
        self.scroll_selected.set(true);
        cx.notify();
    }

    /// Enter in quick open / find in files: opens the selected row.
    fn open_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = match &self.overlay {
            Overlay::QuickOpen { selected, .. } | Overlay::Search { selected, .. } => *selected,
            _ => return,
        };
        let items = self.overlay_items(cx);
        let Some((path, at)) = items.get(selected).or(items.first()).cloned() else { return };
        self.overlay = Overlay::None;
        self.open(&path, at, cx);
        self.focus_active(window, cx);
    }

    /// For tests and demos: selects row `ix` of the open list.
    pub fn select_overlay_row(&mut self, ix: usize, cx: &mut Context<Self>) {
        if let Overlay::QuickOpen { selected, .. } | Overlay::Search { selected, .. } =
            &mut self.overlay
        {
            *selected = ix;
            self.scroll_selected.set(true);
            cx.notify();
        }
    }

    pub fn open_go_to_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = Self::text_input("Line number (or line:column)", cx);
        cx.subscribe_in(&input, window, |this, _, event: &TextInputEvent, window, cx| {
            if let TextInputEvent::Submit(text) = event {
                let mut parts = text.trim().split([':', ',']);
                let line = parts.next().and_then(|l| l.trim().parse::<usize>().ok());
                let col = parts.next().and_then(|c| c.trim().parse::<usize>().ok()).unwrap_or(1);
                if let (Some(line), Some(editor)) = (line, this.active_editor()) {
                    editor.update(cx, |e, cx| {
                        e.go_to(line.saturating_sub(1), col.saturating_sub(1), cx)
                    });
                }
                this.overlay = Overlay::None;
                this.focus_active(window, cx);
            }
        })
        .detach();
        input.read(cx).focus(window);
        self.overlay = Overlay::GoToLine(input);
        cx.notify();
    }

    /// F2: a box with the shown file's name to rename it.
    pub fn open_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active) else { return };
        let name = tab.abs.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let input = Self::text_input("New file name", cx);
        input.update(cx, |i, cx| i.set_text(name, cx));
        cx.subscribe_in(&input, window, |this, _, event: &TextInputEvent, window, cx| {
            if let TextInputEvent::Submit(name) = event {
                this.overlay = Overlay::None;
                this.rename_active(name, cx);
                this.focus_active(window, cx);
            }
        })
        .detach();
        input.read(cx).focus(window);
        self.overlay = Overlay::Rename(input);
        cx.notify();
    }

    fn close_overlay(&mut self, _: &CloseOverlay, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.overlay, Overlay::None) {
            self.overlay = Overlay::None;
            self.focus_active(window, cx);
        } else if self.closing.is_some() {
            self.answer_close(CloseAnswer::Cancel, cx);
            self.focus_active(window, cx);
        } else if self.find.is_some() {
            self.close_find(cx);
            self.focus_active(window, cx);
        } else {
            cx.propagate();
        }
    }

    fn focus_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.active_editor() {
            editor.read(cx).focus(window);
        } else {
            window.focus(&self.focus);
        }
        cx.notify();
    }

    // ------------------------------------------------------------ build / run

    /// The tasks for the root and the shown file.
    pub fn tasks(&self) -> Vec<Task> {
        let Some(root) = self.root.as_ref() else { return Vec::new() };
        tasks::detect(root, self.active_path().as_deref())
    }

    /// Asks for `kind`'s default task to run in the terminal (saving first).
    pub fn run_kind(&mut self, kind: TaskKind, cx: &mut Context<Self>) {
        let tasks = self.tasks();
        let Some(task) = tasks::default_task(&tasks, kind).cloned() else {
            self.notice = Some("Nothing to build or run here (no Cargo.toml, package.json, go.mod or runnable file).".into());
            cx.notify();
            return;
        };
        self.run_task(task, cx);
    }

    pub fn run_task(&mut self, task: Task, cx: &mut Context<Self>) {
        let Some(cwd) = self.root.clone() else { return };
        self.notice = None;
        self.save_all(cx);
        self.run = Some(RunState::Running(task.label.clone()));
        cx.emit(PanelEvent::RunTask { task, cwd });
        cx.notify();
    }

    /// Saves every changed file that has a name (new files are left alone).
    /// What could not be saved is said, also when a later file was.
    fn save_all(&mut self, cx: &mut Context<Self>) {
        let mut failed = None;
        for ix in 0..self.tabs.len() {
            if !self.tabs[ix].untitled && tab_dirty(&self.tabs[ix], cx) && !self.write(ix, None, cx)
            {
                failed = self.notice.take();
            }
        }
        self.notice = failed.or(self.notice.take());
    }

    /// The run's output (as captured) and whether it succeeded: fills the
    /// Problems list and marks the lines in open files.
    pub fn finish_run(&mut self, output: &str, success: bool, cx: &mut Context<Self>) {
        let label = match self.run.take() {
            Some(RunState::Running(label)) => label,
            _ => String::from("Run"),
        };
        self.run = Some(RunState::Done { label, success });
        self.set_problems(crate::problems::parse(output), cx);
    }

    pub fn set_problems(&mut self, problems: Vec<Problem>, cx: &mut Context<Self>) {
        self.problems = problems;
        if !self.problems.is_empty() {
            self.show_problems = true;
        }
        for ix in 0..self.tabs.len() {
            self.apply_marks(ix, cx);
        }
        cx.notify();
    }

    pub fn show_problems(&mut self, show: bool, cx: &mut Context<Self>) {
        self.show_problems = show;
        cx.notify();
    }

    /// What other chats are working on (replaces the previous set); open
    /// files show it in their gutter.
    pub fn set_agent_work(&mut self, work: Vec<AgentWork>, cx: &mut Context<Self>) {
        if self.agent_work == work {
            return;
        }
        self.agent_work = work;
        for ix in 0..self.tabs.len() {
            self.apply_agent_marks(ix, cx);
        }
    }

    fn apply_agent_marks(&self, ix: usize, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(ix) else { return };
        let TabState::Open(editor) = &tab.state else { return };
        let mine: Vec<&AgentWork> = self
            .agent_work
            .iter()
            .filter(|w| self.absolute(&w.path).is_some_and(|a| same_path(&a, &tab.abs)))
            .collect();
        let text = if mine.iter().any(|w| w.lines.is_none() && w.find.is_some()) {
            editor.read(cx).buffer.text()
        } else {
            String::new()
        };
        let marks: Vec<crate::view::AgentMark> = mine
            .into_iter()
            .filter_map(|w| {
                let lines = match (&w.lines, &w.find) {
                    (Some(lines), _) => Some(lines.clone()),
                    (None, Some(find)) => find_lines(&text, find),
                    // The whole file: label its first line.
                    (None, None) => Some(0..1),
                }?;
                Some(crate::view::AgentMark {
                    lines,
                    label: w.label.clone(),
                    badge: w.badge.clone(),
                    editing: w.editing,
                })
            })
            .collect();
        editor.update(cx, |e, cx| e.set_agent_marks(marks, cx));
    }

    fn apply_marks(&self, ix: usize, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(ix) else { return };
        let TabState::Open(editor) = &tab.state else { return };
        let marks: Vec<LineMark> = self
            .problems
            .iter()
            .filter(|p| self.absolute(&p.path).is_some_and(|a| same_path(&a, &tab.abs)))
            .map(|p| LineMark { line: p.line.saturating_sub(1), severity: p.severity })
            .collect();
        editor.update(cx, |e, cx| e.set_marks(marks, cx));
    }

    fn open_problem(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.problems.get(ix).cloned() else { return };
        self.open(&p.path, Some((p.line.saturating_sub(1), p.col.saturating_sub(1))), cx);
        self.focus_active(window, cx);
    }

    // ------------------------------------------------------------ actions

    fn on_save(&mut self, _: &Save, _: &mut Window, cx: &mut Context<Self>) {
        self.save(cx);
    }
    fn on_save_as(&mut self, _: &SaveAs, _: &mut Window, cx: &mut Context<Self>) {
        self.save_as(self.active, false, cx);
    }
    fn on_new_file(&mut self, _: &NewFile, _: &mut Window, cx: &mut Context<Self>) {
        self.new_file(cx);
    }
    fn on_rename(&mut self, _: &RenameFile, window: &mut Window, cx: &mut Context<Self>) {
        self.open_rename(window, cx);
    }
    fn on_toggle_tree(&mut self, _: &ToggleTree, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(PanelEvent::ToggleTree);
    }
    fn on_close_tab(&mut self, _: &CloseTab, _: &mut Window, cx: &mut Context<Self>) {
        self.close(self.active, cx);
    }
    fn on_next_tab(&mut self, _: &NextTab, _: &mut Window, cx: &mut Context<Self>) {
        if !self.tabs.is_empty() {
            self.activate((self.active + 1) % self.tabs.len(), cx);
        }
    }
    fn on_prev_tab(&mut self, _: &PrevTab, _: &mut Window, cx: &mut Context<Self>) {
        if !self.tabs.is_empty() {
            self.activate((self.active + self.tabs.len() - 1) % self.tabs.len(), cx);
        }
    }
    fn on_find(&mut self, _: &Find, window: &mut Window, cx: &mut Context<Self>) {
        self.open_find(false, window, cx);
    }
    fn on_replace(&mut self, _: &Replace, window: &mut Window, cx: &mut Context<Self>) {
        self.open_find(true, window, cx);
    }
    fn on_find_next(&mut self, _: &FindNext, _: &mut Window, cx: &mut Context<Self>) {
        self.step_match(true, cx);
    }
    fn on_find_prev(&mut self, _: &FindPrev, _: &mut Window, cx: &mut Context<Self>) {
        self.step_match(false, cx);
    }
    fn on_go_to_line(&mut self, _: &GoToLine, window: &mut Window, cx: &mut Context<Self>) {
        self.open_go_to_line(window, cx);
    }
    fn on_quick_open(&mut self, _: &QuickOpen, window: &mut Window, cx: &mut Context<Self>) {
        self.open_quick_open(window, cx);
    }
    fn on_find_in_files(&mut self, _: &FindInFiles, window: &mut Window, cx: &mut Context<Self>) {
        self.open_search(None, window, cx);
    }
    fn on_build(&mut self, _: &Build, _: &mut Window, cx: &mut Context<Self>) {
        self.run_kind(TaskKind::Build, cx);
    }
    fn on_run(&mut self, _: &Run, _: &mut Window, cx: &mut Context<Self>) {
        self.run_kind(TaskKind::Run, cx);
    }
    fn on_toggle_preview(&mut self, _: &TogglePreview, _: &mut Window, cx: &mut Context<Self>) {
        let on = !self.is_preview();
        self.set_preview(on, cx);
    }

    fn on_toggle_problems(&mut self, _: &ToggleProblems, _: &mut Window, cx: &mut Context<Self>) {
        self.show_problems = !self.show_problems;
        cx.notify();
    }

    // ------------------------------------------------------------ drawing

    fn tab_name(&self, tab: &Tab) -> String {
        tab.abs
            .file_name()
            .map_or_else(|| tab.abs.display().to_string(), |n| n.to_string_lossy().to_string())
    }

    fn render_tabs(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let mut strip = div()
            .id("editor-tabs")
            .track_scroll(&self.tabs_scroll)
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap_1()
            .overflow_x_scroll();
        // A newly active tab (opened, or picked with Ctrl+P) scrolls into
        // view when the strip is too narrow for every tab.
        if self.tabs_shown.get() != Some(self.active) {
            self.tabs_shown.set(Some(self.active));
            self.tabs_scroll.scroll_to_item(self.active);
        }
        for (ix, tab) in self.tabs.iter().enumerate() {
            let active = ix == self.active;
            let dirty = matches!(&tab.state, TabState::Open(e) if e.read(cx).is_dirty());
            let hover = theme.bg_hover;
            let faint = theme.text_faint;
            let title = self.relative(&tab.abs).unwrap_or_else(|| tab.abs.display().to_string());
            strip = strip.child(
                div()
                    .id(("editor-tab", ix))
                    .group("editor-tab")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_1()
                    .h(px(TAB_H))
                    .pl_2p5()
                    .pr_1()
                    .rounded(px(RADIUS_SM))
                    .text_size(px(TEXT_UI))
                    .cursor_pointer()
                    .tooltip(bhippi_ui::kit::tooltip(title))
                    .when(active, |s| s.bg(theme.bg_active))
                    .when(!active, |s| s.text_color(theme.text_muted).hover(move |s| s.bg(hover)))
                    .on_click(cx.listener(move |this, _, _, cx| this.activate(ix, cx)))
                    .on_mouse_down(
                        gpui::MouseButton::Middle,
                        cx.listener(move |this, _, _, cx| this.close(ix, cx)),
                    )
                    .child(icon(Icon::FileCode).size(px(13.)).text_color(theme.text_faint))
                    .child(self.tab_name(tab))
                    .child(
                        div()
                            .id(("editor-tab-close", ix))
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(18.))
                            .rounded(px(4.))
                            .hover(move |s| s.bg(hover))
                            .map(|d| {
                                if dirty {
                                    // The dirty dot; the close glyph on hover.
                                    d.child(
                                        div()
                                            .size(px(8.))
                                            .rounded_full()
                                            .bg(theme.text_muted)
                                            .group_hover("editor-tab", |s| s.invisible()),
                                    )
                                } else {
                                    d.child(
                                        icon(Icon::Close)
                                            .size(px(12.))
                                            .text_color(faint)
                                            .when(!active, |i| i.invisible())
                                            .group_hover("editor-tab", |s| s.visible()),
                                    )
                                }
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.close(ix, cx);
                            })),
                    ),
            );
        }
        strip.into_any_element()
    }

    fn render_toolbar(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let tasks = self.tasks();
        let build = tasks::default_task(&tasks, TaskKind::Build).map(|t| t.label.clone());
        let run = tasks::default_task(&tasks, TaskKind::Run).map(|t| t.label.clone());
        let (errors, warnings) = crate::problems::counts(&self.problems);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .h(px(TOOLBAR_H))
            .min_w_0()
            .overflow_hidden()
            .px_1p5()
            .border_b_1()
            .border_color(theme.border)
            .child(self.render_tabs(theme, cx))
            .children(self.render_view_toggle(theme, cx))
            .child(
                bhippi_ui::kit::icon_button_sm("editor-find-files", Icon::Search, theme)
                    .tooltip(bhippi_ui::kit::tooltip("Find in files (Ctrl+Shift+F)"))
                    .on_click(
                        cx.listener(|this, _, window, cx| this.open_search(None, window, cx)),
                    ),
            )
            .child(
                bhippi_ui::kit::icon_button_sm("editor-problems", Icon::AlertTriangle, theme)
                    .when(errors > 0, |b| b.text_color(theme.danger))
                    .tooltip(bhippi_ui::kit::tooltip(format!(
                        "Problems: {} (Ctrl+Shift+M)",
                        problem_summary(errors, warnings)
                    )))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_problems = !this.show_problems;
                        cx.notify();
                    })),
            )
            .child(
                bhippi_ui::kit::icon_button_sm("editor-build", Icon::Zap, theme)
                    .when(build.is_none(), |b| b.opacity(0.4))
                    .tooltip(bhippi_ui::kit::tooltip(match &build {
                        Some(label) => format!("Build: {label} (Ctrl+Shift+B)"),
                        None => "Nothing to build here".to_string(),
                    }))
                    .on_click(cx.listener(|this, _, _, cx| this.run_kind(TaskKind::Build, cx))),
            )
            .child(
                bhippi_ui::kit::icon_button_sm("editor-run", Icon::ArrowRight, theme)
                    .when(run.is_none(), |b| b.opacity(0.4))
                    .tooltip(bhippi_ui::kit::tooltip(match &run {
                        Some(label) => format!("Run: {label} (F5)"),
                        None => "Nothing to run here".to_string(),
                    }))
                    .on_click(cx.listener(|this, _, _, cx| this.run_kind(TaskKind::Run, cx))),
            )
            .child(self.more.clone())
            .into_any_element()
    }

    /// Preview · Code for a Markdown tab: two icon buttons in a pill, the
    /// one in use lit (like the file header in Claude's app).
    fn render_view_toggle(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tab = self.tabs.get(self.active)?;
        if !is_markdown(&tab.abs) || !matches!(tab.state, TabState::Open(_)) {
            return None;
        }
        let preview = tab.preview;
        let button = |id: &'static str, glyph: Icon, lit: bool, tip: &'static str, to: bool| {
            bhippi_ui::kit::icon_button_sm(id, glyph, theme)
                .when(lit, |b| b.bg(theme.bg_active).text_color(theme.text))
                .tooltip(bhippi_ui::kit::tooltip(tip))
                .on_click(cx.listener(move |this, _, _, cx| this.set_preview(to, cx)))
        };
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(2.))
                .p(px(2.))
                .mr_1()
                .rounded(px(RADIUS_SM + 2.))
                .border_1()
                .border_color(theme.border)
                .child(button(
                    "editor-md-preview",
                    Icon::Eye,
                    preview,
                    "Preview (Ctrl+Shift+V)",
                    true,
                ))
                .child(button("editor-md-code", Icon::Code, !preview, "Code (Ctrl+Shift+V)", false))
                .into_any_element(),
        )
    }

    /// Shows the active Markdown tab rendered (`true`) or as code.
    pub fn set_preview(&mut self, on: bool, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(self.active) else { return };
        if !is_markdown(&tab.abs) || tab.preview == on {
            return;
        }
        tab.preview = on;
        if !on {
            self.focus_editor = true;
        }
        cx.notify();
    }

    /// Scrolls the shown file down by `dy` pixels (the rendered Markdown, or
    /// the code by whole lines).
    pub fn scroll_shown_by(&mut self, dy: f32, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active) else { return };
        if tab.preview && is_markdown(&tab.abs) {
            tab.preview_page.scroll_by(dy);
            cx.notify();
        } else if let TabState::Open(editor) = &tab.state {
            editor.update(cx, |e, cx| e.scroll_lines((dy / 20.).round() as isize, cx));
        }
    }

    /// Whether the active tab shows rendered Markdown.
    pub fn is_preview(&self) -> bool {
        self.tabs.get(self.active).is_some_and(|t| t.preview && is_markdown(&t.abs))
    }

    /// The active tab's Markdown, rendered and scrolling, parsed again only
    /// when its text changed.
    fn render_preview(
        &mut self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let tab = self.tabs.get_mut(self.active)?;
        let TabState::Open(editor) = &tab.state else { return None };
        let buffer = &editor.read(cx).buffer;
        let version = buffer.version();
        let blocks = match &tab.preview_blocks {
            Some((v, blocks)) if *v == version => blocks.clone(),
            _ => {
                let blocks = std::rc::Rc::new(bhippi_ui::markdown::parse(&buffer.text()));
                tab.preview_blocks = Some((version, blocks.clone()));
                blocks
            }
        };
        let style = bhippi_ui::markdown::MarkdownStyle {
            theme: *theme,
            font: gpui::font(bhippi_ui::theme::FONT_UI),
            mono: bhippi_ui::theme::mono_font(cx),
            font_size: px(14.),
            code_font_size: px(12.5),
            line_height: 1.6,
            text_system: cx.text_system().clone(),
            streaming: false,
            on_local_link: None,
        };
        // Only the blocks on screen are built, so a long file opens and
        // scrolls as fast as a short one (U20).
        let layout =
            bhippi_ui::markdown::PageLayout { max_width: Some(820.), pad_x: 28., pad_y: 22. };
        Some(
            bhippi_ui::markdown::markdown_page(
                "editor-md",
                &tab.preview_page,
                blocks,
                style,
                layout,
                window,
                cx,
            )
            .into_any_element(),
        )
    }

    #[allow(clippy::too_many_arguments)] // One chip per find option, all drawn alike.
    fn option_chip(
        &self,
        id: &'static str,
        label: &'static str,
        hint: &'static str,
        on: bool,
        which: u8,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hover = theme.bg_hover;
        div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(px(22.))
            .min_w(px(24.))
            .px_1()
            .rounded(px(4.))
            .text_size(px(TEXT_META))
            .font_family(mono_family(cx))
            .cursor_pointer()
            .when(on, |s| s.bg(theme.bg_active).text_color(theme.accent_green))
            .when(!on, |s| s.text_color(theme.text_muted).hover(move |s| s.bg(hover)))
            .tooltip(bhippi_ui::kit::tooltip(hint))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_option(which, cx)))
            .child(label)
            .into_any_element()
    }

    fn render_find(&self, bar: &FindBar, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let field = |input: &Entity<TextInput>, theme: &Theme| {
            div()
                .flex()
                .flex_1()
                .min_w(px(96.))
                .items_center()
                .h(px(26.))
                .px_2()
                .rounded(px(RADIUS_SM))
                .bg(theme.bg)
                .border_1()
                .border_color(theme.border)
                .text_size(px(TEXT_UI))
                .child(input.clone())
        };
        let count = match (&bar.error, bar.matches.len(), bar.current) {
            (Some(e), _, _) => e.clone(),
            (None, 0, _) if bar.query.read(cx).text().is_empty() => String::new(),
            (None, 0, _) => "No results".into(),
            (None, n, Some(c)) => format!("{} of {n}", c + 1),
            (None, n, None) => format!("{n} results"),
        };
        let no_results = bar.matches.is_empty() && !bar.query.read(cx).text().is_empty();
        // Narrow panels: the buttons wrap under the box instead of overflowing.
        let find_row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .min_w_0()
            .child(
                bhippi_ui::kit::icon_button_sm(
                    "find-toggle-replace",
                    if bar.show_replace { Icon::ChevronDown } else { Icon::ChevronRight },
                    theme,
                )
                .tooltip(bhippi_ui::kit::tooltip("Toggle replace (Ctrl+H)"))
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(bar) = this.find.as_mut() {
                        bar.show_replace = !bar.show_replace;
                    }
                    cx.notify();
                })),
            )
            .child(field(&bar.query, theme))
            .child(self.option_chip(
                "find-case",
                "Aa",
                "Match case",
                bar.opts.case_sensitive,
                0,
                theme,
                cx,
            ))
            .child(self.option_chip(
                "find-word",
                "ab",
                "Whole word",
                bar.opts.whole_word,
                1,
                theme,
                cx,
            ))
            .child(self.option_chip(
                "find-regex",
                ".*",
                "Regular expression",
                bar.opts.regex,
                2,
                theme,
                cx,
            ))
            .child(
                div()
                    .flex_none()
                    .min_w(px(56.))
                    .whitespace_nowrap()
                    .px_1()
                    .text_size(px(TEXT_META))
                    .text_color(if no_results || bar.error.is_some() {
                        theme.danger
                    } else {
                        theme.text_muted
                    })
                    .child(count),
            )
            .child(
                bhippi_ui::kit::icon_button_sm("find-prev", Icon::ArrowUp, theme)
                    .tooltip(bhippi_ui::kit::tooltip("Previous match (Shift+F3)"))
                    .on_click(cx.listener(|this, _, _, cx| this.step_match(false, cx))),
            )
            .child(
                bhippi_ui::kit::icon_button_sm("find-next", Icon::ChevronDown, theme)
                    .tooltip(bhippi_ui::kit::tooltip("Next match (Enter, F3)"))
                    .on_click(cx.listener(|this, _, _, cx| this.step_match(true, cx))),
            )
            .child(
                bhippi_ui::kit::icon_button_sm("find-close", Icon::Close, theme)
                    .tooltip(bhippi_ui::kit::tooltip("Close (Escape)"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_find(cx);
                        this.focus_active(window, cx);
                    })),
            );
        let mut column = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap_1()
            .px_2()
            .py_1p5()
            .min_w_0()
            .overflow_hidden()
            .bg(theme.panel)
            .border_b_1()
            .border_color(theme.border)
            .child(find_row);
        if bar.show_replace {
            column = column.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .min_w_0()
                    .pl(px(28.))
                    .child(field(&bar.replace, theme))
                    .child(
                        bhippi_ui::kit::outline_button("find-replace-one", None, "Replace", theme)
                            .h(px(26.))
                            .on_click(cx.listener(|this, _, _, cx| this.replace_one(cx))),
                    )
                    .child(
                        bhippi_ui::kit::outline_button(
                            "find-replace-all",
                            None,
                            "Replace all",
                            theme,
                        )
                        .h(px(26.))
                        .on_click(cx.listener(|this, _, _, cx| this.replace_all(cx))),
                    ),
            );
        }
        column.into_any_element()
    }

    fn render_overlay(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        // Rows straight under the scrolled list, so the selected one can be scrolled to.
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut selected_child: Option<usize> = None;
        let input = match &self.overlay {
            Overlay::None => return None,
            Overlay::GoToLine(input) => {
                let lines = self.active_editor().map_or(0, |e| e.read(cx).buffer.line_count());
                rows.push(hint_row(
                    &format!("Type a line between 1 and {lines}, then Enter."),
                    theme,
                ));
                input
            }
            Overlay::Rename(input) => {
                rows.push(hint_row("Type the new name, then Enter (Escape cancels).", theme));
                input
            }
            Overlay::QuickOpen { input, selected } => {
                let query = input.read(cx).text().to_string();
                let ranked = crate::fuzzy::rank(&query, &self.files, QUICK_OPEN_ROWS);
                if ranked.is_empty() {
                    rows.push(hint_row(
                        if self.files.is_empty() {
                            "Listing files…"
                        } else {
                            "No matching files."
                        },
                        theme,
                    ));
                }
                for (ix, (path, hits)) in ranked.into_iter().enumerate() {
                    let path = path.to_string();
                    let name_start = path.rfind('/').map_or(0, |i| path[..=i].chars().count());
                    let name: String = path.chars().skip(name_start).collect();
                    let folder: String = path.chars().take(name_start).collect();
                    let name_hits: Vec<usize> =
                        hits.iter().filter(|h| **h >= name_start).map(|h| h - name_start).collect();
                    if ix == *selected {
                        selected_child = Some(rows.len());
                    }
                    rows.push(
                        result_row(("quick-open-row", ix), ix == *selected, theme)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.select_overlay_row(ix, cx);
                                this.open_selected(window, cx);
                            }))
                            .child(icon(Icon::FileCode).size(px(14.)).text_color(theme.text_faint))
                            .child(highlighted(&name, &name_hits, theme.text, theme.accent_green))
                            .child(
                                div()
                                    .min_w_0()
                                    .ellipsis()
                                    .text_size(px(TEXT_META))
                                    .text_color(theme.text_faint)
                                    .child(folder.trim_end_matches('/').to_string()),
                            )
                            .into_any_element(),
                    );
                }
                input
            }
            Overlay::Search { input, results, selected, .. } => {
                match results {
                    None if input.read(cx).text().is_empty() => {
                        rows.push(hint_row(
                            "Type to search every file in the folder (.gitignore respected).",
                            theme,
                        ));
                    }
                    None => rows.push(hint_row("Searching…", theme)),
                    Some(Err(message)) => rows.push(hint_row(message, theme)),
                    Some(Ok(found)) if found.files.is_empty() => {
                        rows.push(hint_row("No results.", theme));
                    }
                    Some(Ok(found)) => {
                        rows.push(hint_row(
                            &format!(
                                "{}{} results in {} files",
                                found.total,
                                if found.truncated { "+" } else { "" },
                                found.files.len()
                            ),
                            theme,
                        ));
                        let mut row = 0usize;
                        for (file_ix, file) in found.files.iter().enumerate() {
                            rows.push(
                                div()
                                    .id(("search-file", file_ix))
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .px_3()
                                    .pt_1p5()
                                    .text_size(px(TEXT_UI))
                                    .text_color(theme.text)
                                    .child(
                                        icon(Icon::FileCode)
                                            .size(px(14.))
                                            .text_color(theme.text_faint),
                                    )
                                    .child(file.path.clone())
                                    .child(
                                        div()
                                            .text_size(px(TEXT_META))
                                            .text_color(theme.text_faint)
                                            .child(file.lines.len().to_string()),
                                    )
                                    .into_any_element(),
                            );
                            for m in file.lines.iter().take(SEARCH_LINES_PER_FILE) {
                                let ix = row;
                                if ix == *selected {
                                    selected_child = Some(rows.len());
                                }
                                rows.push(
                                    result_row(("search-row", ix), ix == *selected, theme)
                                        .pl(px(30.))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.select_overlay_row(ix, cx);
                                            this.open_selected(window, cx);
                                        }))
                                        .child(
                                            div()
                                                .flex_none()
                                                .w(px(36.))
                                                .text_size(px(TEXT_META))
                                                .text_color(theme.text_faint)
                                                .child((m.line + 1).to_string()),
                                        )
                                        .child(match_text(m, theme, cx))
                                        .into_any_element(),
                                );
                                row += 1;
                            }
                        }
                    }
                }
                input
            }
        };
        if self.scroll_selected.replace(false)
            && let Some(child) = selected_child
        {
            self.overlay_scroll.scroll_to_item(child);
        }
        let glyph = match &self.overlay {
            Overlay::Rename(_) => Icon::Pencil,
            Overlay::GoToLine(_) => Icon::ArrowRight,
            _ => Icon::Search,
        };
        Some(
            div()
                .absolute()
                .top(px(6.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .px_4()
                .child(
                    div()
                        .id("editor-overlay")
                        .occlude()
                        // Up / Down move through the rows instead of the box's text.
                        .capture_action(cx.listener(
                            |this, _: &bhippi_ui::text_input::Up, _, cx| {
                                if matches!(
                                    this.overlay,
                                    Overlay::QuickOpen { .. } | Overlay::Search { .. }
                                ) {
                                    this.move_selection(-1, cx);
                                    cx.stop_propagation();
                                }
                            },
                        ))
                        .capture_action(cx.listener(
                            |this, _: &bhippi_ui::text_input::Down, _, cx| {
                                if matches!(
                                    this.overlay,
                                    Overlay::QuickOpen { .. } | Overlay::Search { .. }
                                ) {
                                    this.move_selection(1, cx);
                                    cx.stop_propagation();
                                }
                            },
                        ))
                        .flex()
                        .flex_col()
                        .w_full()
                        .max_w(px(640.))
                        .max_h(px(420.))
                        .rounded(px(10.))
                        .bg(theme.popover)
                        .border_1()
                        .border_color(theme.border)
                        .shadow_lg()
                        .overflow_hidden()
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap_2()
                                .h(px(36.))
                                .px_3()
                                .border_b_1()
                                .border_color(theme.border)
                                .child(icon(glyph).size(px(14.)).text_color(theme.text_faint))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(TEXT_UI))
                                        .child(input.clone()),
                                ),
                        )
                        .child(
                            div()
                                .id("editor-overlay-list")
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_h_0()
                                .py_1()
                                .overflow_y_scroll()
                                .track_scroll(&self.overlay_scroll)
                                .children(rows),
                        ),
                )
                .into_any_element(),
        )
    }

    /// A slim bar over the code: a question about the shown file with its answers.
    fn render_question(
        &self,
        id: &'static str,
        glyph: Icon,
        text: String,
        answers: Vec<Answer>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut bar = div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .min_h(px(34.))
            .px_3()
            .py_1()
            .bg(theme.warn_soft)
            .border_b_1()
            .border_color(theme.border)
            .text_size(px(TEXT_UI))
            .child(icon(glyph).size(px(14.)).text_color(theme.warn))
            .child(div().flex_1().min_w_0().ellipsis().text_color(theme.text).child(text));
        for (button_id, label, primary, action) in answers {
            let hover = theme.bg_active;
            bar = bar.child(
                div()
                    .id(button_id)
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(24.))
                    .px_2p5()
                    .rounded(px(RADIUS_SM))
                    .text_size(px(TEXT_META))
                    .cursor_pointer()
                    .border_1()
                    .border_color(theme.border)
                    .when(primary, |b| b.bg(theme.bg_hover).text_color(theme.text))
                    .when(!primary, |b| b.text_color(theme.text_muted))
                    .hover(move |s| s.bg(hover))
                    .on_click(cx.listener(move |this, _, _, cx| action(this, cx)))
                    .child(label),
            );
        }
        bar.into_any_element()
    }

    /// The close prompt or the "changed on disk" bar for the shown tab.
    fn render_tab_bar(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tab = self.tabs.get(self.active)?;
        let name = self.tab_name(tab);
        if self.closing == Some(tab.id) {
            return Some(self.render_question(
                "close-prompt",
                Icon::AlertCircle,
                format!("Save the changes to {name} before closing?"),
                vec![
                    (
                        "close-save",
                        "Save",
                        true,
                        Box::new(|this: &mut Self, cx: &mut Context<Self>| {
                            this.answer_close(CloseAnswer::Save, cx)
                        }),
                    ),
                    (
                        "close-discard",
                        "Don't save",
                        false,
                        Box::new(|this: &mut Self, cx: &mut Context<Self>| {
                            this.answer_close(CloseAnswer::Discard, cx)
                        }),
                    ),
                    (
                        "close-cancel",
                        "Cancel",
                        false,
                        Box::new(|this: &mut Self, cx: &mut Context<Self>| {
                            this.answer_close(CloseAnswer::Cancel, cx)
                        }),
                    ),
                ],
                theme,
                cx,
            ));
        }
        if tab.disk.conflict {
            return Some(self.render_question(
                "conflict-bar",
                Icon::AlertTriangle,
                format!("{name} changed on disk, and you have unsaved changes."),
                vec![
                    (
                        "conflict-reload",
                        "Reload",
                        true,
                        Box::new(|this: &mut Self, cx: &mut Context<Self>| {
                            this.resolve_conflict(true, cx)
                        }),
                    ),
                    (
                        "conflict-keep",
                        "Keep mine",
                        false,
                        Box::new(|this: &mut Self, cx: &mut Context<Self>| {
                            this.resolve_conflict(false, cx)
                        }),
                    ),
                ],
                theme,
                cx,
            ));
        }
        None
    }

    fn render_problems(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let (errors, warnings) = crate::problems::counts(&self.problems);
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .h(px(28.))
            .pl_3()
            .pr_1()
            .min_w_0()
            .overflow_hidden()
            .border_b_1()
            .border_color(theme.border)
            .text_size(px(TEXT_META))
            .child(
                div()
                    .flex_none()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .child("PROBLEMS"),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ellipsis()
                    .text_color(theme.text_muted)
                    .child(problem_summary(errors, warnings)),
            )
            .child(
                bhippi_ui::kit::icon_button_sm("problems-close", Icon::Close, theme)
                    .flex_none()
                    .tooltip(bhippi_ui::kit::tooltip("Hide problems (Ctrl+Shift+M)"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_problems = false;
                        cx.notify();
                    })),
            );
        let mut list = div().flex().flex_col().py_0p5();
        if self.problems.is_empty() {
            let text = match &self.run {
                Some(RunState::Running(label)) => format!("Running {label}…"),
                Some(RunState::Done { label, .. }) => format!("No problems found by {label}."),
                None => "Build (Ctrl+Shift+B) or run (F5) to list compiler problems here.".into(),
            };
            list = list.child(hint_row(&text, theme));
        }
        for (ix, p) in self.problems.iter().enumerate() {
            let (glyph, color) = match p.severity {
                Severity::Error => (Icon::AlertCircle, theme.danger),
                Severity::Warning => (Icon::AlertTriangle, theme.warn),
                Severity::Info => (Icon::Info, theme.link),
            };
            let hover = theme.bg_hover;
            list = list.child(
                // Two lines, so neither part pushes the other out: the message,
                // then where it is, both cut with an ellipsis; the tooltip has all.
                div()
                    .id(("problem-row", ix))
                    .flex()
                    .items_start()
                    .gap_2()
                    .py_1()
                    .px_3()
                    .min_w_0()
                    .overflow_hidden()
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .tooltip(bhippi_ui::kit::tooltip(format!(
                        "{}
{}:{}:{}",
                        p.message, p.path, p.line, p.col
                    )))
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.open_problem(ix, window, cx)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .pt(px(2.))
                            .child(icon(glyph).size(px(14.)).text_color(color)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .w_full()
                                    .ellipsis()
                                    .text_size(px(TEXT_UI))
                                    .text_color(theme.text)
                                    .child(p.message.clone()),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .ellipsis()
                                    .text_size(px(TEXT_META))
                                    .text_color(theme.text_faint)
                                    .child(format!("{}:{}:{}", p.path, p.line, p.col)),
                            ),
                    ),
            );
        }
        div()
            .flex()
            .flex_col()
            .flex_none()
            .h(px(PROBLEMS_H))
            // Leaves the code at least half of a short panel.
            .max_h(gpui::relative(0.45))
            .min_w_0()
            .overflow_hidden()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.panel)
            .child(header)
            .child(div().id("problems-list").flex_1().min_h_0().overflow_y_scroll().child(list))
            .into_any_element()
    }

    fn render_status(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        // Both sides clip rather than push the bar wider than the panel; the
        // position (first on the right) is the last thing to go.
        let mut left =
            div().flex().flex_shrink().items_center().gap_3().min_w_0().overflow_hidden();
        let mut right = div()
            .flex()
            .flex_shrink()
            .items_center()
            .gap_3()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap();
        let (errors, warnings) = crate::problems::counts(&self.problems);
        left = left.child(
            div()
                .id("status-problems")
                .flex()
                .items_center()
                .gap_1()
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.show_problems = !this.show_problems;
                    cx.notify();
                }))
                .child(icon(Icon::AlertCircle).size(px(12.)).text_color(if errors > 0 {
                    theme.danger
                } else {
                    theme.text_faint
                }))
                .child(errors.to_string())
                .child(icon(Icon::AlertTriangle).size(px(12.)).text_color(if warnings > 0 {
                    theme.warn
                } else {
                    theme.text_faint
                }))
                .child(warnings.to_string()),
        );
        match &self.run {
            Some(RunState::Running(label)) => {
                left = left.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(div().size(px(6.)).rounded_full().bg(theme.progress))
                        .child(format!("Running {label}…")),
                );
            }
            Some(RunState::Done { label, success }) => {
                left = left.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(div().size(px(6.)).rounded_full().bg(if *success {
                            theme.accent_green
                        } else {
                            theme.danger
                        }))
                        .child(format!("{label} {}", if *success { "finished" } else { "failed" })),
                );
            }
            None => {}
        }
        if let Some(notice) = &self.notice {
            left =
                left.child(div().min_w_0().ellipsis().text_color(theme.warn).child(notice.clone()));
        }
        if let Some(tab) = self.tabs.get(self.active)
            && let TabState::Open(editor) = &tab.state
        {
            let e = editor.read(cx);
            let b = &e.buffer;
            let primary = b.primary();
            let (line, col) = b.line_col(primary.head);
            let display = crate::layout::display_col(&b.line_text(line), col, b.tab_size);
            let selected: usize = b.selections().iter().map(|s| s.end() - s.start()).sum();
            let mut position = format!("Ln {}, Col {}", line + 1, display + 1);
            if selected > 0 {
                position.push_str(&format!(" ({selected} selected)"));
            }
            if b.selections().len() > 1 {
                position = format!("{} cursors · {position}", b.selections().len());
            }
            right = right
                .child(position)
                .child(if b.insert_spaces {
                    format!("Spaces: {}", b.tab_size)
                } else {
                    format!("Tab: {}", b.tab_size)
                })
                .child(
                    div()
                        .id("status-wrap")
                        .cursor_pointer()
                        .when(e.wrap(), |d| d.text_color(theme.text))
                        .tooltip(bhippi_ui::kit::tooltip("Word wrap (Alt+Z)"))
                        .on_click({
                            let editor = editor.clone();
                            move |_, _, cx| editor.update(cx, |e, cx| e.set_wrap(!e.wrap(), cx))
                        })
                        .child(if e.wrap() { "Wrap" } else { "No wrap" }),
                )
                .child(tab.encoding.label())
                .child(tab.line_ending.label())
                .child(e.lang().name());
        }
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap_3()
            .h(px(24.))
            .px_3()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.panel)
            .text_size(px(TEXT_META))
            .text_color(theme.text_muted)
            .child(left)
            .child(right)
            .into_any_element()
    }
}

impl Render for EditorPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        let active = self.active_editor();
        self.more.update(cx, |m, _| m.set_editor(active.as_ref()));
        if self.focus_editor
            && matches!(self.overlay, Overlay::None)
            && let Some(editor) = self.active_editor()
        {
            self.focus_editor = false;
            editor.read(cx).focus(window);
        }
        let preview =
            if self.is_preview() { self.render_preview(&theme, window, cx) } else { None };
        let body = match self.tabs.get(self.active).map(|t| &t.state) {
            Some(TabState::Open(_)) if preview.is_some() => {
                preview.unwrap_or_else(|| div().into_any_element())
            }
            None => div()
                .flex()
                .flex_col()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_2()
                .text_size(px(TEXT_UI))
                .text_color(theme.text_muted)
                .child(icon(Icon::Code).size(px(28.)).text_color(theme.text_faint))
                .child("Open a file from the tree, press Ctrl+P, or Ctrl+N for a new one.")
                .into_any_element(),
            Some(TabState::Loading) => div().flex_1().into_any_element(),
            Some(TabState::Failed(message)) => div()
                .flex()
                .flex_col()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_2()
                .text_size(px(TEXT_UI))
                .text_color(theme.text_muted)
                .child(icon(Icon::File).size(px(28.)).text_color(theme.text_faint))
                .child("Cannot open this file")
                .child(div().text_color(theme.text_faint).child(message.clone()))
                .into_any_element(),
            Some(TabState::Open(editor)) => {
                div().flex().flex_1().min_h_0().min_w_0().child(editor.clone()).into_any_element()
            }
        };
        let find = self.find.as_ref().map(|bar| self.render_find(bar, &theme, cx));
        let question = self.render_tab_bar(&theme, cx);
        let overlay = self.render_overlay(&theme, cx);
        let problems = self.show_problems.then(|| self.render_problems(&theme, cx));
        let status = (!self.tabs.is_empty() || !self.problems.is_empty() || self.run.is_some())
            .then(|| self.render_status(&theme, cx));
        div()
            .id("editor-panel")
            .key_context(PANEL_CONTEXT)
            .track_focus(&self.focus)
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .on_action(cx.listener(Self::on_save))
            .on_action(cx.listener(Self::on_save_as))
            .on_action(cx.listener(Self::on_new_file))
            .on_action(cx.listener(Self::on_rename))
            .on_action(cx.listener(Self::on_toggle_tree))
            .on_action(cx.listener(Self::on_close_tab))
            .on_action(cx.listener(Self::on_next_tab))
            .on_action(cx.listener(Self::on_prev_tab))
            .on_action(cx.listener(Self::on_find))
            .on_action(cx.listener(Self::on_replace))
            .on_action(cx.listener(Self::on_find_next))
            .on_action(cx.listener(Self::on_find_prev))
            .on_action(cx.listener(Self::close_overlay))
            .on_action(cx.listener(Self::on_go_to_line))
            .on_action(cx.listener(Self::on_quick_open))
            .on_action(cx.listener(Self::on_find_in_files))
            .on_action(cx.listener(Self::on_build))
            .on_action(cx.listener(Self::on_run))
            .on_action(cx.listener(Self::on_toggle_problems))
            .on_action(cx.listener(Self::on_toggle_preview))
            .child(self.render_toolbar(&theme, cx))
            .children(question)
            .children(find)
            .child(body)
            .children(problems)
            .children(status)
            .children(overlay)
    }
}

/// A question bar's button: id, label, primary, what it does.
type Answer =
    (&'static str, &'static str, bool, Box<dyn Fn(&mut EditorPanel, &mut Context<EditorPanel>)>);

/// "1 error · 2 warnings".
pub fn problem_summary(errors: usize, warnings: usize) -> String {
    let plural = |n: usize, word: &str| format!("{n} {word}{}", if n == 1 { "" } else { "s" });
    format!("{} · {}", plural(errors, "error"), plural(warnings, "warning"))
}

/// Why a save left the file alone.
fn changed_notice(name: &str) -> String {
    format!("{name} changed on disk, so it was not saved. Choose Reload or Keep mine in its tab.")
}

/// The close prompt's answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CloseAnswer {
    Save,
    Discard,
    Cancel,
}

fn tab_dirty(tab: &Tab, cx: &App) -> bool {
    matches!(&tab.state, TabState::Open(e) if e.read(cx).is_dirty())
}

/// A file found changed on disk, with its new contents.
struct DiskChange {
    id: u64,
    stamp: Option<Stamp>,
    text: Result<textfile::Decoded, String>,
}

/// Which of `jobs` changed on disk since their stamps (deleted files are
/// left alone), read again.
fn check_disk(jobs: Vec<(u64, PathBuf, Option<Stamp>)>) -> Vec<DiskChange> {
    jobs.into_iter()
        .filter_map(|(id, path, old)| {
            let now = stamp(&path)?;
            (Some(now) != old).then(|| DiskChange { id, stamp: Some(now), text: read_file(&path) })
        })
        .collect()
}

/// Find-in-files rows in display order: (path, caret line and column).
fn search_items(found: &SearchResults) -> Vec<(String, Option<(usize, usize)>)> {
    found
        .files
        .iter()
        .flat_map(|file| {
            file.lines.iter().take(SEARCH_LINES_PER_FILE).map(move |m| {
                let col = m.ranges.first().map_or(0, |r| m.text[..r.start].chars().count());
                (file.path.clone(), Some((m.line, col)))
            })
        })
        .collect()
}

fn hint_row(text: &str, theme: &Theme) -> AnyElement {
    div()
        .px_3()
        .py_1p5()
        .text_size(px(TEXT_META))
        .text_color(theme.text_muted)
        .child(text.to_string())
        .into_any_element()
}

fn result_row(
    id: impl Into<gpui::ElementId>,
    selected: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let hover = theme.bg_hover;
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_2()
        .min_h(px(26.))
        .min_w_0()
        .overflow_hidden()
        .px_3()
        .mx_1()
        .rounded(px(RADIUS_SM))
        .text_size(px(TEXT_UI))
        .cursor_pointer()
        .when(selected, |s| s.bg(theme.bg_active))
        .hover(move |s| s.bg(hover))
}

/// `text` with the chars at `hits` (char indices) in `accent`.
fn highlighted(text: &str, hits: &[usize], color: gpui::Rgba, accent: gpui::Rgba) -> AnyElement {
    let mut marks = Vec::new();
    for (ci, (bi, c)) in text.char_indices().enumerate() {
        if hits.contains(&ci) {
            marks.push((
                bi..bi + c.len_utf8(),
                gpui::HighlightStyle { color: Some(accent.into()), ..Default::default() },
            ));
        }
    }
    div()
        .flex_shrink_0()
        .max_w(gpui::relative(0.7))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_color(color)
        .child(gpui::StyledText::new(SharedString::from(text.to_string())).with_highlights(marks))
        .into_any_element()
}

/// A find-in-files line with its matches highlighted.
fn match_text(m: &find::LineMatch, theme: &Theme, cx: &App) -> AnyElement {
    let trimmed = m.text.trim_start();
    let cut = m.text.len() - trimmed.len();
    let marks: Vec<(Range<usize>, gpui::HighlightStyle)> = m
        .ranges
        .iter()
        .filter(|r| r.start >= cut && r.end <= m.text.len())
        .map(|r| {
            (
                r.start - cut..r.end - cut,
                gpui::HighlightStyle {
                    background_color: Some(gpui::Hsla::from(theme.warn).opacity(0.3)),
                    ..Default::default()
                },
            )
        })
        .collect();
    div()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .font_family(mono_family(cx))
        .text_size(px(12.))
        .text_color(theme.text)
        .child(
            gpui::StyledText::new(SharedString::from(trimmed.to_string())).with_highlights(marks),
        )
        .into_any_element()
}

/// Reads and decodes a file for editing; refuses very large and binary files.
fn read_file(path: &Path) -> Result<textfile::Decoded, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    if bytes.len() > textfile::LARGE_FILE {
        return Err(format!(
            "It is {} MB; files over {} MB are not opened.",
            bytes.len() / (1024 * 1024),
            textfile::LARGE_FILE / (1024 * 1024)
        ));
    }
    textfile::decode(&bytes)
}

/// Every file under `root` (`/` separators), .gitignore respected.
pub fn list_files(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let walker = ignore::WalkBuilder::new(root).hidden(true).git_ignore(true).build();
    for entry in walker.flatten() {
        if entry.file_type().is_some_and(|t| t.is_file())
            && let Ok(rel) = entry.path().strip_prefix(root)
        {
            out.push(rel.to_string_lossy().replace('\\', "/"));
            if out.len() >= MAX_FILES {
                break;
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_edits_are_found_by_the_text_they_replace() {
        let text = "fn a() {}\nfn b() {\n    1\n}\nfn c() {}\n";
        assert_eq!(find_lines(text, "fn b() {\n    1\n}"), Some(1..4));
        assert_eq!(find_lines(text, "fn c() {}\n"), Some(4..5), "a trailing newline is not a line");
        assert_eq!(find_lines(text, "fn b() {\r\n    1"), Some(1..3), "CRLF in the edit");
        assert_eq!(find_lines(text, "fn"), None, "more than one place");
        assert_eq!(find_lines(text, "missing"), None);
        assert_eq!(find_lines(text, "  "), None);
    }

    #[test]
    fn paths_compare_loosely() {
        assert!(same_path(Path::new("C:\\a\\B.rs"), Path::new("c:/a/b.rs")));
        assert!(!same_path(Path::new("C:/a/b.rs"), Path::new("C:/a/c.rs")));
    }

    #[test]
    fn lists_files_respecting_gitignore() {
        let dir = std::env::temp_dir().join(format!("bhippi-editor-list-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::create_dir_all(dir.join("target")).unwrap();
        std::fs::write(dir.join(".gitignore"), "target/\n").unwrap();
        std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
        std::fs::write(dir.join("target/out.txt"), "x").unwrap();
        // `ignore` only honours .gitignore inside a git repository.
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        let files = list_files(&dir);
        assert!(files.contains(&"src/main.rs".to_string()), "{files:?}");
        assert!(!files.iter().any(|f| f.starts_with("target/")), "{files:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn file_names() {
        assert!(valid_file_name("main.rs"));
        assert!(valid_file_name(" notes.txt "));
        assert!(!valid_file_name(""));
        assert!(!valid_file_name("a/b.rs"));
        assert!(!valid_file_name("a:b"));
        assert!(!valid_file_name(".."));
        assert!(!valid_file_name("dot."));
    }

    #[test]
    fn disk_changes_are_noticed() {
        let dir = std::env::temp_dir().join(format!("bhippi-editor-disk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.txt");
        std::fs::write(
            &file, "one
",
        )
        .unwrap();
        let old = stamp(&file);
        assert!(check_disk(vec![(1, file.clone(), old)]).is_empty());
        std::fs::write(
            &file, "one
two
",
        )
        .unwrap();
        let changed = check_disk(vec![(1, file.clone(), old)]);
        assert_eq!(changed.len(), 1);
        assert_eq!(
            changed[0].text.as_ref().unwrap().text,
            "one
two
"
        );
        // A deleted file is left alone.
        std::fs::remove_file(&file).unwrap();
        assert!(check_disk(vec![(1, file, old)]).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn summaries_use_plurals() {
        assert_eq!(problem_summary(1, 2), "1 error · 2 warnings");
        assert_eq!(problem_summary(0, 1), "0 errors · 1 warning");
    }
}
