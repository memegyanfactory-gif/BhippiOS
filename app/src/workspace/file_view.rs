//! The side view for a file an agent created or edited, opened from its
//! card in the chat, the way Claude's apps open a file beside the
//! conversation: a column at the right of the working surface with the
//! file's name and folder, Copy path, Open in editor (the Files panel),
//! Open folder (Explorer) and close; under it the file itself: markdown
//! rendered (with Source, the editor, to edit it), code in the editor with
//! its colours (Ctrl+S saves), an image as a picture; for an edit first its
//! changes as a diff, with "Show whole file". A file that is gone says
//! "File not found" there. Opening the same file again shows it again; the
//! column's width (drag its left edge) is remembered.

use std::cell::RefCell;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use bhippi_editor::disk::{OnDisk, stamp};
use bhippi_editor::textfile::{self, Encoding, LineEnding};
use bhippi_editor::{CodeEditor, EditorEvent, Lang, MoreMenu, Snippet};
use bhippi_ui::code_text::{self, Letters};
use bhippi_ui::file_cards::{FileAction, FileCard, FileKind, display_path, path_key, resolve_path};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{self, Ellipsis as _, Segment};
use bhippi_ui::markdown::{self, Block, MarkdownStyle};
use bhippi_ui::room::in_room;
use bhippi_ui::steps::DetailLine;
use bhippi_ui::syntax::{Language, LineState, Token, highlight_line};
use bhippi_ui::theme::{
    FONT_UI, ICON_SM, PANE_HEADER_H, PANEL_HEADER_PAD, SPACE_SM, TEXT_META, TEXT_UI, Theme,
    active_theme, mono_family, mono_font,
};
use gpui::{
    AnyElement, App, AppContext as _, Context, DragMoveEvent, Entity, FontWeight, MouseButton,
    SharedString, StyledText, Subscription, UniformListScrollHandle, WeakEntity, Window, actions,
    div, font, point, prelude::*, px, relative, uniform_list,
};

use super::Workspace;
use super::diff_model::{DiffLine, FileDiff, LineKind, Row, fold_rows, parse_unified};

actions!(file_view, [SaveFile]);

/// The key context of the side view (Ctrl+S saves the file shown).
pub const KEY_CONTEXT: &str = "FileView";
/// Setting holding the column's width in px.
const WIDTH_KEY: &str = "file_view_width";
/// The column's width before the user drags it.
pub const DEFAULT_WIDTH: f32 = 560.;
/// Narrowest and widest the column can be dragged.
const MIN_WIDTH: f32 = 340.;
const MAX_SHARE: f32 = 0.72;
/// The invisible grip over the column's left hairline.
const GRIP: f32 = 7.;
/// Height of the mode and status bars.
const BAR_H: f32 = 44.;
/// The footer: what the file is (and room for the floating button).
const FOOTER_H: f32 = 40.;
/// One diff row.
const ROW_H: f32 = 20.;
/// Its letters, what stands before a line's text (the bar, each number, the
/// sign), and the room kept free after it.
const DIFF_TEXT: f32 = 12.;
const BAR_W: f32 = 3.;
const NUM_W: f32 = 38.;
const SIGN_W: f32 = 16.;
const TEXT_PAD_R: f32 = 16.;
/// Unchanged lines kept beside a change; longer runs fold.
const CONTEXT: usize = 3;
const MIN_FOLD: usize = 8;
/// Files kept open (unsaved ones are never dropped).
const MAX_VIEWS: usize = 8;
/// Bigger files are not loaded into the view (Open in editor instead).
const MAX_BYTES: u64 = 4 * 1024 * 1024;

/// How the file is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// The edit's changes, as a diff.
    Changes,
    /// Markdown rendered, or an image.
    Preview,
    /// The file in the editor.
    Source,
}

impl Mode {
    const fn label(self, kind: FileKind) -> &'static str {
        match (self, kind) {
            (Self::Changes, _) => "Changes",
            (Self::Preview, _) => "Preview",
            (Self::Source, FileKind::Markdown) => "Source",
            (Self::Source, _) => "File",
        }
    }
}

/// The modes a card's file can be shown in, the default first.
pub fn modes_for(card: &FileCard) -> Vec<Mode> {
    let kind = card.kind();
    let mut modes = Vec::new();
    // A 3D model has no text diff: it is only ever shown as the model.
    // Neither has a film or a sound.
    let looked_at = matches!(kind, FileKind::Model3D | FileKind::Video | FileKind::Sound);
    let changes = !looked_at
        && (card.proposed
            || card.action == FileAction::Deleted
            || card.action == FileAction::Edited);
    if changes {
        modes.push(Mode::Changes);
    }
    match kind {
        FileKind::Image | FileKind::Model3D | FileKind::Video | FileKind::Sound => {
            modes.push(Mode::Preview)
        }
        FileKind::Markdown => modes.extend([Mode::Preview, Mode::Source]),
        FileKind::Code | FileKind::Text => modes.push(Mode::Source),
    }
    // A proposed new file is shown as its proposed text until it exists.
    if card.proposed && card.action == FileAction::Created {
        modes.retain(|m| *m == Mode::Changes);
    }
    modes
}

/// What was read from disk.
enum Content {
    Loading,
    Missing,
    /// It cannot be shown here (binary, too big, unreadable): why.
    Unshown(String),
    Text {
        editor: Entity<CodeEditor>,
        blocks: std::rc::Rc<Vec<Block>>,
        line_ending: LineEnding,
        encoding: Encoding,
        /// The file as loaded or saved, and whether it changed since.
        disk: OnDisk,
        lines: usize,
        _subscription: Subscription,
    },
    /// A picture (any image or texture format) in the picture viewer.
    Picture(Entity<super::image_view::ImageView>),
    /// A 3D model in the 3D viewer.
    Model(Entity<super::model_view::ModelView>),
    /// A node graph (`*.graph.json`) in the node editor.
    Graph(Entity<super::node_editor::NodeEditor>),
    /// A picture made of commands (`*.draw.txt`) in the Draw editor.
    Drawing(Entity<super::draw_editor::DrawEditor>),
    /// A video or a sound in the player, which follows the file itself.
    Film(Entity<bhippi_video_ui::FilmView>),
}

/// One open file.
pub struct FileView {
    pub card: FileCard,
    pub abs: PathBuf,
    /// The chat's working folder it was opened from.
    dir: Option<PathBuf>,
    /// The path shown in the header (relative to `dir` when inside it).
    shown: String,
    mode: Mode,
    content: Content,
    diff: Option<Result<FileDiff, String>>,
    /// Where the diff came from: git ("Uncommitted changes") or the turn.
    diff_from_git: bool,
    /// "Show whole file": no folded runs in the diff.
    whole: bool,
    /// Folds the user opened, by their start line.
    unfolded: std::collections::HashSet<usize>,
    generation: u64,
    /// Where the rendered Markdown is scrolled to.
    page: markdown::PageState,
    /// Bumped whenever `diff` changes, so the cached rows are rebuilt.
    diff_rev: u64,
    /// The diff's rows and colours, worked out once per diff (and fold
    /// change) instead of on every redraw.
    diff_cache: RefCell<Option<Rc<DiffCache>>>,
    /// The diff list's scroll (only the rows on screen are built).
    diff_list: UniformListScrollHandle,
}

/// One diff line ready to draw: its text (tabs as spaces), syntax tokens,
/// kind and line numbers.
struct ShownLine {
    text: SharedString,
    tokens: Vec<(Range<usize>, Token)>,
    kind: LineKind,
    old: Option<u32>,
    new: Option<u32>,
}

/// What the diff view draws, top to bottom, worked out once.
struct DiffCache {
    /// `(diff_rev, whole, folds opened)` it was built for.
    key: (u64, bool, usize),
    rows: Vec<Row>,
    lines: Rc<Vec<ShownLine>>,
    /// The rows on screen, for the width they were asked for last.
    drawn: RefCell<(f32, Rc<Vec<Drawn>>)>,
    /// Whether the lines carry line numbers (a git diff) or not (the turn's).
    numbered: bool,
}

/// One row on screen: a fold, or as much of a line as fits. The rest of it
/// goes on below, so nothing scrolls sideways.
struct Drawn {
    /// Which of the diff's rows.
    row: usize,
    part: code_text::Row,
}

impl DiffCache {
    /// The rows on screen when the text has so much room. The second value:
    /// where a row of the ones before stands now.
    fn drawn(&self, room: f32, letters: &Letters) -> (Rc<Vec<Drawn>>, Option<Rc<Vec<Drawn>>>) {
        let mut kept = self.drawn.borrow_mut();
        if kept.0 == room {
            return (kept.1.clone(), None);
        }
        let mut drawn = Vec::with_capacity(self.rows.len());
        for (row, what) in self.rows.iter().enumerate() {
            match what {
                Row::Line(ix) => {
                    let parts = letters.rows(&self.lines[*ix].text, room).into_iter();
                    drawn.extend(parts.map(|part| Drawn { row, part }));
                }
                Row::Fold { .. } => {
                    drawn.push(Drawn { row, part: code_text::Row { bytes: 0..0, hang: 0. } });
                }
            }
        }
        let before = std::mem::replace(&mut *kept, (room, Rc::new(drawn)));
        (kept.1.clone(), Some(before.1))
    }

    fn build(view: &FileView, diff: &FileDiff, old: Option<&DiffCache>) -> Self {
        let key = (view.diff_rev, view.whole, view.unfolded.len());
        // Colours only depend on the diff, not on the folds.
        let lines = match old {
            Some(old) if old.key.0 == view.diff_rev => old.lines.clone(),
            _ => {
                let language = Language::from_path(&view.abs.to_string_lossy());
                let mut state = LineState::default();
                Rc::new(
                    diff.lines
                        .iter()
                        .map(|line| {
                            let text = line.text.replace('\t', "    ");
                            let tokens = match language {
                                Some(lang) => highlight_line(&text, lang, &mut state),
                                None => Vec::new(),
                            };
                            ShownLine {
                                text: SharedString::from(text),
                                tokens,
                                kind: line.kind,
                                old: line.old,
                                new: line.new,
                            }
                        })
                        .collect(),
                )
            }
        };
        let rows = if view.whole {
            (0..diff.lines.len()).map(Row::Line).collect()
        } else {
            fold_rows(&diff.lines, CONTEXT, MIN_FOLD, &view.unfolded)
        };
        let numbered = diff.lines.iter().any(|l| l.old.is_some() || l.new.is_some());
        Self { key, rows, lines, drawn: Default::default(), numbered }
    }
}

impl FileView {
    fn follow_line(&mut self, cx: &mut Context<Workspace>) {
        if let Content::Text { editor, .. } = &self.content
            && let Some(line) = bhippi_ui::file_cards::path_line(&self.card.path)
        {
            self.mode = Mode::Source;
            editor.update(cx, |editor, cx| editor.go_to(line.saturating_sub(1), 0, cx));
        }
    }

    fn new(card: FileCard, dir: Option<PathBuf>) -> Self {
        let abs = resolve_path(&card.path, dir.as_deref());
        let shown = display_path(&abs, dir.as_deref());
        let mode = modes_for(&card).first().copied().unwrap_or(Mode::Source);
        Self {
            card,
            abs,
            dir,
            shown,
            mode,
            content: Content::Loading,
            diff: None,
            diff_from_git: false,
            whole: false,
            unfolded: Default::default(),
            generation: 0,
            page: markdown::PageState::new(),
            diff_rev: 0,
            diff_cache: RefCell::new(None),
            diff_list: UniformListScrollHandle::new(),
        }
    }

    fn set_diff(&mut self, diff: Result<FileDiff, String>, from_git: bool) {
        self.diff = Some(diff);
        self.diff_from_git = from_git;
        self.diff_rev += 1;
    }

    /// The diff's rows, rebuilt only when the diff or its folds changed.
    fn diff_rows(&self, diff: &FileDiff) -> Rc<DiffCache> {
        let key = (self.diff_rev, self.whole, self.unfolded.len());
        let mut cache = self.diff_cache.borrow_mut();
        if let Some(c) = cache.as_ref().filter(|c| c.key == key) {
            return c.clone();
        }
        let fresh = Rc::new(DiffCache::build(self, diff, cache.as_deref()));
        *cache = Some(fresh.clone());
        fresh
    }

    fn key(&self) -> String {
        path_key(&self.abs.to_string_lossy())
    }

    fn name(&self) -> String {
        self.abs
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| self.card.name().to_string())
    }

    fn is_dirty(&self, cx: &gpui::App) -> bool {
        matches!(&self.content, Content::Text { editor, .. } if editor.read(cx).is_dirty())
    }

    /// The file changed on disk under unsaved edits: the bar asks what to do.
    fn has_conflict(&self) -> bool {
        matches!(&self.content, Content::Text { disk, .. } if disk.conflict)
    }

    /// Whether the file is still as it was loaded; asks when it is not.
    fn check_disk(&mut self) -> bool {
        let Content::Text { disk, .. } = &mut self.content else { return true };
        disk.unchanged(&self.abs)
    }
}

/// The side view's state on the workspace.
#[derive(Default)]
pub struct FileViews {
    views: Vec<FileView>,
    active: usize,
    /// The column's width in px (`None`: not read yet).
    width: Option<f32>,
    /// The width last saved.
    saved_width: Option<f32>,
    /// Close was pressed with unsaved changes: Save / Discard is asked.
    confirm_close: bool,
    /// The header's ⋯ button (auto save, word wrap).
    more: Option<Entity<MoreMenu>>,
}

impl FileViews {
    pub fn is_open(&self) -> bool {
        !self.views.is_empty()
    }

    fn active(&self) -> Option<&FileView> {
        self.views.get(self.active)
    }

    fn active_mut(&mut self) -> Option<&mut FileView> {
        self.views.get_mut(self.active)
    }
}

/// The file `at` names in the first of the folders that has it.
fn find_file<'a>(at: &str, dirs: impl Iterator<Item = &'a Path>) -> Result<PathBuf, String> {
    let shared = |path: &Path| path.to_string_lossy().replace('\\', "/").starts_with("//");
    let mut first = None;
    for dir in dirs {
        let file = resolve_path(at, Some(dir));
        // Only looking for a file on another computer would sign in there.
        if shared(&file) && !shared(dir) {
            return Err("Only files on this PC can be shown.".into());
        }
        if file.is_file() {
            return Ok(file);
        }
        first.get_or_insert(dir);
    }
    Err(match first {
        Some(dir) => format!("There is no file {at} in {}.", dir.display()),
        None => format!("There is no folder to find {at} in: no chat is open."),
    })
}

/// The diff git gives for a file (its uncommitted changes), when the folder
/// is a repository and the file has any.
fn git_diff(dir: &Path, abs: &Path) -> Option<Result<FileDiff, String>> {
    if !bhippi_git::is_repo(dir) {
        return None;
    }
    let rel = display_path(abs, Some(dir));
    if Path::new(&rel).is_absolute() || rel.starts_with('/') {
        return None;
    }
    let files = bhippi_git::changed_files(dir).ok()?;
    let file = files.into_iter().find(|f| path_key(&f.path) == path_key(&rel))?;
    Some(
        bhippi_git::full_file_diff(dir, &file)
            .map(|text| parse_unified(&text))
            .map_err(|e| e.to_string()),
    )
}

/// The turn's own changed lines as a diff without line numbers (no git).
pub fn turn_diff(lines: &[DetailLine]) -> FileDiff {
    let mut diff = FileDiff::default();
    for line in lines {
        let (kind, text) = match line {
            DetailLine::Added(t) => (LineKind::Added, t.clone()),
            DetailLine::Removed(t) => (LineKind::Removed, t.clone()),
            DetailLine::Plain(t) => (LineKind::Context, t.clone()),
            DetailLine::Meta(t) if t.starts_with("@@") => (LineKind::Context, "\u{22ef}".into()),
            DetailLine::Meta(t) => (LineKind::Context, t.clone()),
        };
        match kind {
            LineKind::Added => diff.added += 1,
            LineKind::Removed => diff.removed += 1,
            LineKind::Context => {}
        }
        diff.lines.push(DiffLine { kind, old: None, new: None, text });
    }
    diff
}

impl Workspace {
    pub fn reveal_chat_file(&mut self, chat_id: &str, path: &str, cx: &mut Context<Self>) {
        let dir = self.chat_folder(chat_id).unwrap_or_else(|| self.orchestrator_dir.clone());
        let target = bhippi_ui::file_cards::resolve_path(path, Some(&dir));
        if target.exists() {
            crate::diagnostics::reveal(&target);
        } else if let Some(folder) = target.parent().filter(|dir| dir.is_dir()) {
            // The file has gone (moved, renamed, cleaned up): its folder.
            crate::diagnostics::reveal(folder);
        } else {
            self.error = Some("This file could not be found.".into());
            cx.notify();
        }
    }

    /// Opens a chat's file card in the side view: its path is resolved in
    /// the chat's working folder (the Orchestrator's folder for its chat).
    pub fn open_chat_file(&mut self, chat_id: &str, card: FileCard, cx: &mut Context<Self>) {
        let mut dir = self.chat_folder(chat_id).or_else(|| Some(self.orchestrator_dir.clone()));
        // Videos lie where the chat that leads works: the ones who were sent
        // out by it work on the same.
        if bhippi_video::is_video_file(Path::new(&card.path)) {
            let lead = self.chat_folder(&self.leads(chat_id));
            dir = lead.filter(|dir| dir.join(&card.path).is_file()).or(dir);
        }
        self.open_file_view(card, dir, cx);
    }

    /// Shows a file for an agent (`panel`): `at` is its path in the chat's
    /// folder, with `:line` when wanted; `changes` its diff. An empty `chat`
    /// means the folder of the chat in front.
    pub(super) fn show_file_for_agent(
        &mut self,
        chat: &str,
        at: &str,
        changes: bool,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        let (own, lead) = if chat.is_empty() {
            (self.focused_dir(), None)
        } else {
            let own = self.chat_folder(chat).unwrap_or_else(|| self.orchestrator_dir.clone());
            (Some(own), self.chat_folder(&self.leads(chat)))
        };
        let file = find_file(at, [&own, &lead].into_iter().flatten().map(PathBuf::as_path))?;
        let shown = display_path(&file, own.as_deref());
        let mut path = file.to_string_lossy().into_owned();
        if bhippi_video::is_video_file(&file) {
            if self.panels.popped.contains_key(&super::PaneTab::Video) {
                return Err("The Video panel is in a window of its own; the user picks the video \
                            there."
                    .into());
            }
            self.go_to_video(super::video_pane::Go::Open(file), cx);
            return match self.is_panel_open(super::PaneTab::Video) {
                true => Ok(format!("Showing {shown} in the Video panel.")),
                false => Err("The Video panel could not open.".into()),
            };
        }
        let line = bhippi_ui::file_cards::path_line(at).filter(|_| !changes);
        if let Some(line) = line {
            path.push_str(&format!(":{line}"));
        }
        let action = if changes { FileAction::Edited } else { FileAction::Created };
        let card = FileCard { path, action, counts: None, lines: Vec::new(), proposed: false };
        self.open_file_view(card, own, cx);
        // It may have been open already, showing something else.
        if changes
            && let Some(view) = self.file_views.active_mut()
            && modes_for(&view.card).contains(&Mode::Changes)
        {
            view.mode = Mode::Changes;
        }
        Ok(match line {
            Some(line) => format!("Showing {shown} at line {line} beside the chat."),
            None if changes => format!("Showing the changes of {shown} beside the chat."),
            None => format!("Showing {shown} beside the chat."),
        })
    }

    /// Closes the side view for an agent; unsaved edits keep it open.
    pub(super) fn close_files_for_agent(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        if !self.file_views.is_open() {
            return Ok("No file is open beside the chat.".into());
        }
        if let Some(view) = self.file_views.views.iter().find(|v| v.is_dirty(cx)) {
            return Err(format!("{} has unsaved edits, so it stays open.", view.name()));
        }
        self.close_file_view(cx);
        Ok("Closed the file beside the chat.".into())
    }

    /// The file the side view shows.
    pub(super) fn file_in_view(&self) -> Option<String> {
        self.file_views.active().map(|view| view.shown.to_string())
    }

    /// Shows `card`'s file in the side view (the view it already has, when
    /// it is open).
    pub fn open_file_view(&mut self, card: FileCard, dir: Option<PathBuf>, cx: &mut Context<Self>) {
        // A video that is made here is shown with its timeline; a change that
        // waits for a yes, as the text it is.
        let file = bhippi_ui::file_cards::resolve_path(&card.path, dir.as_deref());
        if !card.proposed && bhippi_video::is_video_file(&file) {
            self.go_to_video(super::video_pane::Go::Open(file), cx);
            return;
        }
        self.ensure_file_view_width();
        let fresh = FileView::new(card.clone(), dir);
        let key = fresh.key();
        self.file_views.confirm_close = false;
        if let Some(ix) = self.file_views.views.iter().position(|v| v.key() == key) {
            self.file_views.active = ix;
            let dirty = self.file_views.views[ix].is_dirty(cx);
            let view = &mut self.file_views.views[ix];
            // The newest card for the file (a later edit's counts).
            if !card.proposed || view.card.proposed {
                let modes = modes_for(&card);
                if !modes.contains(&view.mode) {
                    view.mode = modes.first().copied().unwrap_or(Mode::Source);
                }
                view.card = card;
            }
            if !dirty {
                self.load_file_view(ix, cx);
            } else {
                view.follow_line(cx);
            }
        } else {
            // Room for the new one: drop the oldest views without unsaved edits.
            while self.file_views.views.len() >= MAX_VIEWS {
                let Some(old) = self.file_views.views.iter().position(|v| !v.is_dirty(cx)) else {
                    break;
                };
                self.file_views.views.remove(old);
            }
            self.file_views.views.push(fresh);
            self.file_views.active = self.file_views.views.len() - 1;
            self.load_file_view(self.file_views.active, cx);
        }
        self.refresh_pane_headers(cx);
        cx.notify();
    }

    /// Reads the view's file (and its diff) off the UI thread.
    fn load_file_view(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(view) = self.file_views.views.get_mut(ix) else { return };
        view.generation += 1;
        let generation = view.generation;
        let key = view.key();
        let abs = view.abs.clone();
        let dir = view.dir.clone();
        // Pictures and 3D models are read by their own viewers.
        let image = matches!(view.card.kind(), FileKind::Image | FileKind::Model3D);
        let model = view.card.kind() == FileKind::Model3D;
        // A node graph opens in the node editor, which follows the file itself.
        let graph = bhippi_graph::file::is_graph_file(&abs);
        let shown = match &view.content {
            Content::Graph(v) => Some(v.clone()),
            _ => None,
        };
        // So does a picture made of commands.
        let drawing = bhippi_draw::is_draw_file(&abs);
        let shown_drawing = match &view.content {
            Content::Drawing(v) => Some(v.clone()),
            _ => None,
        };
        let film = matches!(view.card.kind(), FileKind::Video | FileKind::Sound);
        let shown_film = match &view.content {
            Content::Film(v) => Some(v.clone()),
            _ => None,
        };
        let root = dir.clone();
        let lines = view.card.lines.clone();
        let want_diff = modes_for(&view.card).contains(&Mode::Changes);
        let proposed = view.card.proposed;
        let file = abs.clone();
        let task = cx.background_spawn(async move {
            let abs = file;
            let disk = stamp(&abs);
            let read = if !abs.exists() {
                Err(None)
            } else if image || graph || drawing || film {
                Ok(None)
            } else {
                match std::fs::metadata(&abs) {
                    Ok(meta) if meta.is_dir() => Err(Some("It is a folder.".to_string())),
                    Ok(meta) if meta.len() > MAX_BYTES => Err(Some(
                        "This file is too big to show here. Open it in the editor.".to_string(),
                    )),
                    Ok(_) => std::fs::read(&abs)
                        .map_err(|e| Some(format!("It could not be read: {e}")))
                        .and_then(|bytes| textfile::decode(&bytes).map_err(Some))
                        .map(Some),
                    Err(e) => Err(Some(format!("It could not be read: {e}"))),
                }
            };
            let diff = if want_diff {
                // A proposed change is not on disk yet: its own lines.
                let git = dir.as_deref().filter(|_| !proposed).and_then(|dir| git_diff(dir, &abs));
                match git {
                    Some(Ok(diff)) if !diff.lines.is_empty() || diff.binary => {
                        Some((Ok(diff), true))
                    }
                    Some(Err(message)) if lines.is_empty() => Some((Err(message), true)),
                    _ => Some((Ok(turn_diff(&lines)), false)),
                }
            } else {
                None
            };
            (read, disk, diff)
        });
        cx.spawn(async move |this, cx| {
            let (read, disk, diff) = task.await;
            this.update(cx, |this, cx| {
                let Some(ix) = this.file_views.views.iter().position(|v| v.key() == key) else {
                    return;
                };
                if this.file_views.views[ix].generation != generation {
                    return;
                }
                // Typing started while it was read: keep the edits, and ask
                // which text to go on with when the file changed.
                if this.file_views.views[ix].is_dirty(cx) {
                    this.file_views.views[ix].check_disk();
                    if let Some((diff, from_git)) = diff {
                        this.file_views.views[ix].set_diff(diff, from_git);
                    }
                    cx.notify();
                    return;
                }
                let content = match read {
                    Err(None) => Content::Missing,
                    Err(Some(message)) => Content::Unshown(message),
                    Ok(None) if graph => {
                        let path = abs.clone();
                        Content::Graph(shown.unwrap_or_else(|| {
                            cx.new(|cx| super::node_editor::NodeEditor::new(path, cx))
                        }))
                    }
                    Ok(None) if drawing => {
                        let path = abs.clone();
                        let root = root
                            .clone()
                            .or_else(|| abs.parent().map(Path::to_path_buf))
                            .unwrap_or_default();
                        Content::Drawing(shown_drawing.unwrap_or_else(|| {
                            cx.new(|cx| super::draw_editor::DrawEditor::new(path, root, cx))
                        }))
                    }
                    Ok(None) if film => Content::Film(
                        shown_film
                            .unwrap_or_else(|| this.film_view(abs.clone(), root.as_deref(), cx)),
                    ),
                    Ok(None) if model => {
                        let path = abs.clone();
                        Content::Model(cx.new(|cx| super::model_view::ModelView::new(path, cx)))
                    }
                    Ok(None) => {
                        let path = abs.clone();
                        Content::Picture(cx.new(|cx| super::image_view::ImageView::new(path, cx)))
                    }
                    Ok(Some(decoded)) => this.text_content(&abs, decoded, OnDisk::new(disk), cx),
                };
                let view = &mut this.file_views.views[ix];
                view.content = content;
                view.follow_line(cx);
                if let Some((diff, from_git)) = diff {
                    view.set_diff(diff, from_git);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn text_content(
        &mut self,
        abs: &Path,
        decoded: textfile::Decoded,
        disk: OnDisk,
        cx: &mut Context<Self>,
    ) -> Content {
        let path = abs.to_string_lossy().to_string();
        let lang = Lang::from_path(&path);
        let editor = cx.new(|cx| CodeEditor::new(&decoded.text, lang, cx));
        let file = abs.to_path_buf();
        let subscription =
            cx.subscribe(&editor, move |this, editor, event: &EditorEvent, cx| match event {
                EditorEvent::Edited => cx.notify(),
                EditorEvent::AttachContext(snippet) => {
                    this.attach_editor_lines(&file, snippet, None, cx)
                }
                EditorEvent::Comment { snippet, comment } => {
                    this.attach_editor_lines(&file, snippet, Some(comment.clone()), cx)
                }
                EditorEvent::AutoSave => {
                    let ix = this.file_views.views.iter().position(
                        |v| matches!(&v.content, Content::Text { editor: e, .. } if *e == editor),
                    );
                    // A conflict waits for its answer.
                    if let Some(ix) = ix
                        && !this.file_views.views[ix].has_conflict()
                    {
                        this.save_file_view_at(ix, cx);
                    }
                }
                EditorEvent::SelectionChanged => {}
            });
        let blocks = if FileKind::of(&path) == FileKind::Markdown {
            std::rc::Rc::new(markdown::parse(&decoded.text))
        } else {
            std::rc::Rc::default()
        };
        Content::Text {
            editor,
            blocks,
            line_ending: decoded.line_ending,
            encoding: decoded.encoding,
            disk,
            lines: decoded.text.lines().count(),
            _subscription: subscription,
        }
    }

    /// The agent changed a file again: an open view of it reloads, or with
    /// unsaved edits asks which text to go on with.
    pub(super) fn file_changed_on_disk(
        &mut self,
        chat_id: &str,
        path: &str,
        cx: &mut Context<Self>,
    ) {
        if !self.file_views.is_open() {
            return;
        }
        let dir = self.chat_folder(chat_id).or_else(|| Some(self.orchestrator_dir.clone()));
        let key = path_key(&resolve_path(path, dir.as_deref()).to_string_lossy());
        let Some(ix) = self.file_views.views.iter().position(|v| v.key() == key) else { return };
        if self.file_views.views[ix].is_dirty(cx) {
            self.file_views.views[ix].check_disk();
            cx.notify();
        } else {
            self.load_file_view(ix, cx);
        }
    }

    /// The "Changed on disk" bar's answer.
    fn resolve_file_conflict(&mut self, reload: bool, cx: &mut Context<Self>) {
        let ix = self.file_views.active;
        let Some(view) = self.file_views.views.get_mut(ix) else { return };
        let markdown = view.card.kind() == FileKind::Markdown;
        let Content::Text { editor, blocks, line_ending, encoding, disk, lines, .. } =
            &mut view.content
        else {
            return;
        };
        if !reload {
            disk.keep_mine();
            cx.notify();
            return;
        }
        let now = stamp(&view.abs);
        let read = std::fs::read(&view.abs)
            .map_err(|e| e.to_string())
            .and_then(|bytes| textfile::decode(&bytes));
        match read {
            Ok(decoded) => {
                *line_ending = decoded.line_ending;
                *encoding = decoded.encoding;
                *disk = OnDisk::new(now);
                *lines = decoded.text.lines().count();
                if markdown {
                    *blocks = Rc::new(markdown::parse(&decoded.text));
                }
                // One undo step, so Ctrl+Z brings the unsaved text back.
                editor.update(cx, |e, cx| e.reload(&decoded.text, cx));
                self.file_views.confirm_close = false;
                self.reload_diff(ix, cx);
            }
            Err(message) => {
                self.error =
                    Some(format!("Could not reload {}: {message}", view.abs.display()).into());
            }
        }
        cx.notify();
    }

    /// The names of the files with unsaved changes, in the Files panel and
    /// the side view (asked about on quitting).
    pub fn unsaved_files(&self, cx: &gpui::App) -> Vec<String> {
        let panel = self.browser.editor.as_ref().map(|e| e.read(cx).unsaved(cx));
        let side = self.file_views.views.iter().filter(|v| v.is_dirty(cx)).map(FileView::name);
        panel.into_iter().flatten().chain(side).collect()
    }

    /// Saves them all; true when nothing is left unsaved. A file that
    /// changed on disk meanwhile is not written over.
    pub fn save_unsaved_files(&mut self, cx: &mut Context<Self>) -> gpui::Task<bool> {
        for ix in 0..self.file_views.views.len() {
            if self.file_views.views[ix].is_dirty(cx) {
                self.save_file_view_at(ix, cx);
            }
        }
        let panel = self.browser.editor.clone();
        let panel = panel.map(|e| e.update(cx, |e, cx| e.save_before_quit(cx)));
        cx.spawn(async move |this, cx| {
            if let Some(panel) = panel
                && !panel.await
            {
                return false;
            }
            this.update(cx, |this, cx| this.unsaved_files(cx).is_empty()).unwrap_or(false)
        })
    }

    /// Ctrl+S in the side view: writes the editor's text back the way the
    /// file was (line endings, encoding).
    fn save_file_view(&mut self, _: &SaveFile, _: &mut Window, cx: &mut Context<Self>) {
        self.save_active_file(cx);
    }

    fn save_active_file(&mut self, cx: &mut Context<Self>) -> bool {
        self.save_file_view_at(self.file_views.active, cx)
    }

    /// Writes view `ix`'s editor text back the way the file was, unless
    /// something else changed the file since (the bar then asks).
    fn save_file_view_at(&mut self, ix: usize, cx: &mut Context<Self>) -> bool {
        let Some(view) = self.file_views.views.get_mut(ix) else { return false };
        let clean = !view.is_dirty(cx);
        if clean && matches!(&view.content, Content::Text { disk, .. } if disk.is_newer(&view.abs))
        {
            // Nothing of the user's to save: show the newer file.
            self.load_file_view(ix, cx);
            return false;
        }
        if !view.check_disk() {
            cx.notify();
            return false;
        }
        let Content::Text { editor, line_ending, encoding, .. } = &view.content else {
            return false;
        };
        let text = editor.read(cx).buffer.text();
        let bytes = textfile::encode(&text, *line_ending, *encoding);
        match bhippi_formats::save::write_file(&view.abs, &bytes) {
            Ok(()) => {
                editor.update(cx, |e, cx| e.mark_saved(cx));
                let markdown = view.card.kind() == FileKind::Markdown;
                if let Some(view) = self.file_views.views.get_mut(ix)
                    && let Content::Text { blocks, lines, disk, .. } = &mut view.content
                {
                    *disk = OnDisk::new(stamp(&view.abs));
                    if markdown {
                        *blocks = std::rc::Rc::new(markdown::parse(&text));
                    }
                    *lines = text.lines().count();
                }
                self.refresh_changes(cx);
                self.reload_diff(ix, cx);
                cx.notify();
                true
            }
            Err(err) => {
                self.error = Some(format!("Could not save {}: {err}", view.abs.display()).into());
                cx.notify();
                false
            }
        }
    }

    /// Reads the diff again (after a save), keeping the editor.
    fn reload_diff(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(view) = self.file_views.views.get(ix) else { return };
        if !modes_for(&view.card).contains(&Mode::Changes) {
            return;
        }
        let (Some(dir), abs, key) = (view.dir.clone(), view.abs.clone(), view.key()) else {
            return;
        };
        let task = cx.background_spawn(async move { git_diff(&dir, &abs) });
        cx.spawn(async move |this, cx| {
            let diff = task.await;
            this.update(cx, |this, cx| {
                if let (Some(Ok(diff)), Some(view)) =
                    (diff, this.file_views.views.iter_mut().find(|v| v.key() == key))
                {
                    view.set_diff(Ok(diff), true);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Lines from a code view (its right-click menu's "Attach as context" or
    /// "Add comment") go to the focused chat's composer as a chip, and with
    /// the next message to the agent: the file, the lines and their text.
    pub(super) fn attach_editor_lines(
        &mut self,
        file: &Path,
        snippet: &Snippet,
        comment: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let context = bhippi_protocol::editor_context::EditorContext {
            file: file.to_path_buf(),
            first_line: snippet.first_line,
            last_line: snippet.last_line,
            text: snippet.text.clone(),
            comment,
        };
        let Some(view) = self.focused_view() else {
            self.error = Some("Open a chat first: the lines go into its message box.".into());
            cx.notify();
            return;
        };
        match context.write() {
            Ok(path) => view.update(cx, |v, cx| v.add_attachments([path], cx)),
            Err(err) => self.error = Some(format!("Could not attach the lines: {err}").into()),
        }
        cx.notify();
    }

    /// The video or sound the side view shows.
    pub(super) fn side_film(&self) -> Option<&Entity<bhippi_video_ui::FilmView>> {
        match &self.file_views.active()?.content {
            Content::Film(film) => Some(film),
            _ => None,
        }
    }

    /// The side view's code editor, when it shows one (for the smoke run).
    pub fn file_view_editor(&self) -> Option<Entity<CodeEditor>> {
        match &self.file_views.active()?.content {
            Content::Text { editor, .. } => Some(editor.clone()),
            _ => None,
        }
    }

    /// Shows the side view's file in Source (the editor), for the smoke run.
    pub fn file_view_source(&mut self, cx: &mut Context<Self>) {
        self.set_file_mode(Mode::Source, cx);
    }

    /// Closes the side view, throwing away unsaved edits (the smoke run).
    pub fn demo_close_file_views(&mut self, cx: &mut Context<Self>) {
        self.file_views.views.clear();
        self.file_views.active = 0;
        self.file_views.confirm_close = false;
        self.refresh_pane_headers(cx);
        cx.notify();
    }

    /// Close: the side view goes (after Save / Discard for unsaved edits).
    pub(super) fn close_file_view(&mut self, cx: &mut Context<Self>) {
        if let Some(dirty) = self.file_views.views.iter().position(|v| v.is_dirty(cx)) {
            self.file_views.active = dirty;
            self.file_views.confirm_close = true;
        } else {
            self.file_views.views.clear();
            self.file_views.active = 0;
            self.file_views.confirm_close = false;
            self.refresh_pane_headers(cx);
        }
        cx.notify();
    }

    /// The unsaved file is thrown away (the confirm bar's Discard).
    fn discard_active_file(&mut self, cx: &mut Context<Self>) {
        if self.file_views.active < self.file_views.views.len() {
            self.file_views.views.remove(self.file_views.active);
        }
        self.file_views.active = self.file_views.views.len().saturating_sub(1);
        self.file_views.confirm_close = false;
        self.close_file_view(cx);
    }

    fn set_file_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        let Some(view) = self.file_views.active_mut() else { return };
        // Back to Preview: show what the editor holds now.
        if mode == Mode::Preview
            && let Content::Text { editor, blocks, .. } = &mut view.content
        {
            *blocks = std::rc::Rc::new(markdown::parse(&editor.read(cx).buffer.text()));
        }
        view.mode = mode;
        cx.notify();
    }

    /// The column's width, read once from the settings.
    fn ensure_file_view_width(&mut self) {
        if self.file_views.width.is_none() {
            let saved = crate::prefs::get(&self.store, WIDTH_KEY)
                .and_then(|w| w.parse::<f32>().ok())
                .filter(|w| w.is_finite() && *w >= MIN_WIDTH);
            self.file_views.width = Some(saved.unwrap_or(DEFAULT_WIDTH));
            self.file_views.saved_width = saved;
        }
    }

    fn save_file_view_width(&mut self) {
        let Some(width) = self.file_views.width else { return };
        if self.file_views.saved_width != Some(width) {
            crate::prefs::set(&self.store, WIDTH_KEY, &format!("{width:.0}")).ok();
            self.file_views.saved_width = Some(width);
        }
    }

    /// The side view is on screen.
    pub fn file_view_open(&self) -> bool {
        self.file_views.is_open()
    }

    /// The smoke run's file cards: a demo folder in the run's own data
    /// folder (`todo.md` new, two files changed since their commit), the
    /// focused chat showing the turn that made them, and for `open` the
    /// side view on the file at that index (`Some(0)`: todo.md, `Some(1)`:
    /// settings.rs with its diff). Only the demo folder is written.
    pub fn demo_file_cards(
        &mut self,
        chat_id: &str,
        open: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dir = self.data_dir.join("smoke-files");
        let texts = bhippi_ui::ChatView::demo_file_texts();
        let write = |rel: &str, text: &str| {
            let path = dir.join(rel);
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(path, text);
        };
        let _ = std::fs::create_dir_all(&dir);
        for (rel, before, _) in texts {
            if let Some(before) = before {
                write(rel, before);
            }
        }
        // A real repository, so the edits show as git's diff (best effort).
        let git = |args: &[&str]| {
            std::process::Command::new("git")
                .args(args)
                .current_dir(&dir)
                .output()
                .is_ok_and(|o| o.status.success())
        };
        if git(&["init", "-q"]) {
            git(&["-c", "user.name=Bhippi", "-c", "user.email=smoke@example.invalid", "add", "."]);
            git(&[
                "-c",
                "user.name=Bhippi",
                "-c",
                "user.email=smoke@example.invalid",
                "commit",
                "-qm",
                "Before the turn",
            ]);
        }
        for (rel, _, after) in texts {
            write(rel, after);
        }
        self.cwds.insert(chat_id.to_string(), dir.clone());
        let Some(view) = self.chat_view(chat_id).cloned() else { return };
        view.update(cx, |v, cx| v.demo_files(&dir.to_string_lossy(), cx));
        self.refresh_pane_headers(cx);
        if let Some(card) = open.and_then(|ix| view.read(cx).changed_files().into_iter().nth(ix)) {
            self.open_file_view(card, Some(dir), cx);
        }
        let _ = window;
        cx.notify();
    }

    // ------------------------------------------------------------ drawing

    /// The side view at the right of the working surface, when open.
    pub(super) fn render_file_view(
        &mut self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.file_views.active()?;
        self.ensure_file_view_width();
        // The ⋯ menu acts on the shown file's editor.
        let editor = self.file_view_editor();
        let more =
            self.file_views.more.get_or_insert_with(|| cx.new(|_| MoreMenu::new("file-view-more")));
        more.update(cx, |m, _| m.set_editor(editor.as_ref()));
        let view = self.file_views.active()?;
        let max = (f32::from(window.viewport_size().width) * MAX_SHARE).max(MIN_WIDTH);
        let width = self.file_views.width.unwrap_or(DEFAULT_WIDTH).clamp(MIN_WIDTH, max);
        let header = self.file_view_header(view, theme, cx);
        // A film has one way to be looked at, and its own buttons say what
        // its keys are.
        let film = matches!(view.content, Content::Film(_));
        let bar = if film {
            div().flex_none().h(px(1.)).bg(theme.border).into_any_element()
        } else {
            self.file_view_bar(view, theme, cx)
        };
        let body = self.file_view_body(view, theme, window, cx);
        let footer = (!film).then(|| file_view_footer(view, theme, cx));
        let radius = px(super::surface_inner_radius());
        Some(
            div()
                .id("file-view")
                .relative()
                .flex()
                .flex_col()
                .flex_none()
                .w(px(width))
                .h_full()
                .min_h_0()
                .overflow_hidden()
                .bg(theme.panel)
                .border_l_1()
                .border_color(theme.border)
                .rounded_tr(radius)
                .rounded_br(radius)
                .key_context(KEY_CONTEXT)
                .on_action(cx.listener(Self::save_file_view))
                .on_drag_move(cx.listener(
                    |this, event: &DragMoveEvent<FileViewDrag>, window, cx| {
                        let right = f32::from(event.bounds.right());
                        let x = f32::from(event.event.position.x);
                        let max =
                            (f32::from(window.viewport_size().width) * MAX_SHARE).max(MIN_WIDTH);
                        this.file_views.width = Some((right - x).clamp(MIN_WIDTH, max));
                        cx.notify();
                    },
                ))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _, _, _| this.save_file_view_width()),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    cx.listener(|this, _, _, _| this.save_file_view_width()),
                )
                .child(header)
                .child(bar)
                .child(div().flex().flex_col().flex_1().min_h_0().min_w_0().child(body))
                .children(footer)
                .child(
                    // The grip over the left hairline: drag to resize.
                    div()
                        .id("file-view-grip")
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(px(-GRIP / 2.))
                        .w(px(GRIP))
                        // Over the body's edge: presses stay on the grip
                        // (a 3D view below would turn its model).
                        .occlude()
                        .cursor(gpui::CursorStyle::ResizeColumn)
                        .hover({
                            let ring = theme.focus_ring;
                            move |s| s.bg(gpui::Rgba { a: 0.5, ..ring })
                        })
                        .on_drag(FileViewDrag, |_, _, _, cx| cx.new(|_| NoGhost)),
                )
                .into_any_element(),
        )
    }

    /// File icon, name and folder; Copy path, Open in editor, Open folder, close.
    fn file_view_header(
        &self,
        view: &FileView,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let folder = match view.shown.rfind('/') {
            Some(at) => view.shown[..at].to_string(),
            None => String::new(),
        };
        let abs = view.abs.clone();
        let (copy, open, reveal) = (abs.clone(), abs.clone(), abs);
        let dirty = view.is_dirty(cx);
        // Nobody edits a film as text: it goes to its place among the files.
        let (glyph, tip) = match &view.content {
            Content::Film(_) => (Icon::Film, "Open in Files"),
            _ => (Icon::Code, "Open in editor"),
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(SPACE_SM))
            .h(px(PANE_HEADER_H))
            .pl(px(PANEL_HEADER_PAD))
            .pr(px(SPACE_SM))
            .child(
                icon(bhippi_ui::chat_view::path_icon(&view.card.path))
                    .flex_none()
                    .size(px(ICON_SM))
                    .text_color(theme.text_muted),
            )
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .flex_1()
                    .min_w_0()
                    .gap(px(SPACE_SM))
                    .child(
                        div()
                            .flex_none()
                            .max_w(relative(0.7))
                            .ellipsis()
                            .text_size(px(TEXT_UI))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text)
                            .child(view.name()),
                    )
                    .when(dirty, |d| {
                        d.child(div().flex_none().size(px(6.)).rounded_full().bg(theme.text_muted))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .ellipsis()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_faint)
                            .child(folder),
                    ),
            )
            .child(kit::copy_button(
                "file-view-copy",
                "Copy path",
                copy.display().to_string(),
                theme,
            ))
            .child(
                kit::icon_button_sm("file-view-editor", glyph, theme)
                    .tooltip(kit::tooltip(tip))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if open.exists() {
                            this.open_file(&open.to_string_lossy(), window, cx);
                            this.show_panel(super::PaneTab::Files, window, cx);
                        }
                    })),
            )
            .child(
                kit::icon_button_sm("file-view-folder", Icon::Folder, theme)
                    .tooltip(kit::tooltip("Open folder"))
                    .on_click(move |_, _, _| {
                        let target = if reveal.exists() {
                            Some(reveal.clone())
                        } else {
                            reveal.parent().filter(|p| p.exists()).map(Path::to_path_buf)
                        };
                        if let Some(target) = target {
                            crate::diagnostics::reveal(&target);
                        }
                    }),
            )
            .children(self.file_views.more.clone())
            .child(
                kit::icon_button_sm("file-view-close", Icon::Close, theme)
                    .tooltip(kit::tooltip("Close"))
                    .on_click(cx.listener(|this, _, _, cx| this.close_file_view(cx))),
            )
            .into_any_element()
    }

    /// The modes (Changes · Preview · Source) and, for a diff, Show whole
    /// file; the unsaved-changes question when closing.
    fn file_view_bar(&self, view: &FileView, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(SPACE_SM))
            .h(px(BAR_H))
            .px(px(PANEL_HEADER_PAD))
            .border_b_1()
            .border_color(theme.border);
        if view.has_conflict() {
            return bar
                .bg(theme.warn_soft)
                .text_size(px(TEXT_UI))
                .child(
                    icon(Icon::AlertTriangle).flex_none().size(px(ICON_SM)).text_color(theme.warn),
                )
                .child(div().flex_1().min_w_0().ellipsis().child(format!(
                    "{} changed on disk, and you have unsaved changes.",
                    view.name()
                )))
                .child(
                    kit::outline_button("file-view-reload", None, "Reload", theme)
                        .tooltip(kit::tooltip("Show the file as it is on disk"))
                        .on_click(
                            cx.listener(|this, _, _, cx| this.resolve_file_conflict(true, cx)),
                        ),
                )
                .child(
                    kit::outline_button("file-view-keep", None, "Keep mine", theme)
                        .tooltip(kit::tooltip("Keep your text; saving writes over the file"))
                        .on_click(
                            cx.listener(|this, _, _, cx| this.resolve_file_conflict(false, cx)),
                        ),
                )
                .into_any_element();
        }
        if self.file_views.confirm_close {
            return bar
                .bg(theme.warn_soft)
                .text_size(px(TEXT_UI))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .ellipsis()
                        .child(format!("Save the changes to {}?", view.name())),
                )
                .child(
                    kit::outline_button("file-view-discard", None, "Discard", theme)
                        .on_click(cx.listener(|this, _, _, cx| this.discard_active_file(cx))),
                )
                .child(kit::outline_button("file-view-save", None, "Save", theme).on_click(
                    cx.listener(|this, _, _, cx| {
                        if this.save_active_file(cx) {
                            this.file_views.confirm_close = false;
                            this.close_file_view(cx);
                        }
                    }),
                ))
                .into_any_element();
        }
        let kind = view.card.kind();
        let modes = modes_for(&view.card);
        let selected = modes.iter().position(|m| *m == view.mode).unwrap_or(0);
        let mut bar = bar;
        if modes.len() > 1 {
            let list = modes.clone();
            bar = bar.child(kit::segmented(
                "file-view-mode",
                modes.iter().map(|m| Segment::label(m.label(kind))),
                selected,
                theme,
                {
                    let this = cx.entity().downgrade();
                    move |ix, _, cx| {
                        if let Some(mode) = list.get(*ix).copied() {
                            this.update(cx, |this, cx| this.set_file_mode(mode, cx)).ok();
                        }
                    }
                },
            ));
        } else {
            bar =
                bar.child(div().text_size(px(TEXT_UI)).text_color(theme.text_muted).child(
                    if view.card.proposed { "Proposed change" } else { modes[0].label(kind) },
                ));
        }
        bar = bar.child(div().flex_1());
        if view.mode == Mode::Changes {
            if let Some(Ok(diff)) = &view.diff {
                bar = bar.child(
                    div()
                        .flex()
                        .gap(px(4.))
                        .text_size(px(TEXT_META))
                        .child(div().text_color(theme.diff_add).child(format!("+{}", diff.added)))
                        .child(
                            div()
                                .text_color(theme.diff_del)
                                .child(format!("\u{2212}{}", diff.removed)),
                        ),
                );
                let whole = view.whole;
                bar = bar.child(
                    kit::outline_button(
                        "file-view-whole",
                        Some(if whole { Icon::FoldVertical } else { Icon::UnfoldVertical }),
                        if whole { "Show changes only" } else { "Show whole file" },
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(view) = this.file_views.active_mut() {
                            view.whole = !view.whole;
                            cx.notify();
                        }
                    })),
                );
            }
        } else if view.mode == Mode::Source && view.is_dirty(cx) {
            bar = bar.child(
                kit::outline_button("file-view-save-now", None, "Save", theme)
                    .tooltip(kit::tooltip("Save (Ctrl+S)"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.save_active_file(cx);
                    })),
            );
        }
        bar.into_any_element()
    }

    fn file_view_body(
        &self,
        view: &FileView,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let not_found = || {
            bhippi_ui::empty::empty_state(
                Icon::File,
                "File not found",
                &format!("{} is not there anymore.", view.shown),
                theme,
            )
        };
        match view.mode {
            Mode::Changes => match &view.diff {
                None => note("Reading the changes\u{2026}", theme),
                Some(Err(message)) => note(message, theme),
                Some(Ok(diff)) if diff.binary => note("Binary file: no lines to show.", theme),
                Some(Ok(diff)) if diff.lines.is_empty() => {
                    if matches!(view.content, Content::Missing) {
                        not_found()
                    } else {
                        note("No changes to show.", theme)
                    }
                }
                Some(Ok(diff)) => self.render_file_diff_rows(view, diff, theme, cx),
            },
            Mode::Preview | Mode::Source => match &view.content {
                Content::Loading => note("Opening\u{2026}", theme),
                Content::Missing => not_found(),
                Content::Unshown(message) => {
                    bhippi_ui::empty::empty_state(Icon::File, "Not shown here", message, theme)
                }
                Content::Picture(viewer) => {
                    div().flex().flex_1().size_full().child(viewer.clone()).into_any_element()
                }
                Content::Model(viewer) => {
                    div().flex().flex_1().size_full().child(viewer.clone()).into_any_element()
                }
                Content::Graph(editor) => {
                    div().flex().flex_1().size_full().child(editor.clone()).into_any_element()
                }
                Content::Drawing(editor) => {
                    div().flex().flex_1().size_full().child(editor.clone()).into_any_element()
                }
                Content::Film(film) => {
                    div().flex().flex_1().size_full().child(film.clone()).into_any_element()
                }
                Content::Text { editor, blocks, .. } => {
                    if view.mode == Mode::Preview && view.card.kind() == FileKind::Markdown {
                        let style = MarkdownStyle {
                            theme: *theme,
                            font: font(FONT_UI),
                            mono: mono_font(cx),
                            font_size: px(14.),
                            code_font_size: px(12.5),
                            line_height: 1.6,
                            text_system: cx.text_system().clone(),
                            streaming: false,
                            on_local_link: None,
                        };
                        // Only the blocks on screen are built (U20).
                        let layout =
                            markdown::PageLayout { max_width: None, pad_x: 24., pad_y: 20. };
                        markdown::markdown_page(
                            "file-view-md",
                            &view.page,
                            blocks.clone(),
                            style,
                            layout,
                            window,
                            cx,
                        )
                        .into_any_element()
                    } else {
                        let _ = window;
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .size_full()
                            .min_h_0()
                            .child(editor.clone())
                            .into_any_element()
                    }
                }
            },
        }
    }

    /// The diff: old and new line numbers, the line in its colours, long
    /// unchanged runs folded (a click opens one) unless the whole file is shown.
    /// Only the rows on screen are built, from colours worked out once, so a
    /// long file costs no more per redraw than a short one.
    fn render_file_diff_rows(
        &self,
        view: &FileView,
        diff: &FileDiff,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cache = view.diff_rows(diff);
        let source = if view.card.proposed {
            "Proposed by the agent: not written yet"
        } else if view.diff_from_git {
            "Uncommitted changes"
        } else {
            "Changes made in this turn"
        };
        let (workspace, scroll) = (cx.weak_entity(), view.diff_list.clone());
        // How much fits on a row is known with the room, in the same frame.
        let list = in_room(move |room, window, cx| {
            let letters = Letters::new(&mono_font(cx), px(DIFF_TEXT), window);
            let numbers = if cache.numbered { 2. * NUM_W } else { 0. };
            let before = BAR_W + numbers + SIGN_W;
            let (drawn, old) = cache.drawn(f32::from(room.width) - before - TEXT_PAD_R, &letters);
            if let Some(old) = old {
                // What is read stays in place while the column gets wider.
                let list = scroll.0.borrow().base_handle.clone();
                let at = list.offset();
                let rows = (-f32::from(at.y) / ROW_H).max(0.);
                if let Some(top) = old.get(rows as usize).filter(|_| rows > 0.) {
                    let now = drawn.partition_point(|d| d.row < top.row) as f32;
                    list.set_offset(point(px(0.), px(-(now + rows.fract()) * ROW_H)));
                }
            }
            uniform_list("file-view-diff", drawn.len(), move |range: Range<usize>, window, cx| {
                let theme = active_theme(window, cx);
                let row = |ix: usize| diff_row(&cache, &drawn[ix], &theme, &workspace, cx);
                range.map(row).collect::<Vec<_>>()
            })
            .track_scroll(scroll)
            .size_full()
        })
        .flex_1()
        .min_h_0()
        .mt(px(6.));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .size_full()
            .min_h_0()
            .child(
                div()
                    .flex_none()
                    .px(px(PANEL_HEADER_PAD))
                    .pt(px(10.))
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_faint)
                    .child(source),
            )
            .child(list)
            .into_any_element()
    }
}

/// One row of the side view's diff: a line, what did not fit on the row
/// above, or a fold that opens on click.
fn diff_row(
    cache: &DiffCache,
    drawn: &Drawn,
    theme: &Theme,
    workspace: &WeakEntity<Workspace>,
    cx: &App,
) -> AnyElement {
    let tint = |c: gpui::Rgba, a: f32| gpui::Rgba { a, ..c };
    let row = div()
        .flex()
        .flex_none()
        .items_center()
        .min_w_full()
        .h(px(ROW_H))
        .font_family(mono_family(cx))
        .text_size(px(DIFF_TEXT))
        .whitespace_nowrap();
    match cache.rows[drawn.row] {
        Row::Line(line_ix) => {
            let line = &cache.lines[line_ix];
            let part = &drawn.part;
            let first = part.bytes.start == 0;
            let (bg, bar, sign) = match line.kind {
                LineKind::Added => (Some(tint(theme.diff_add, 0.11)), Some(theme.diff_add), "+"),
                LineKind::Removed => {
                    (Some(tint(theme.diff_del, 0.11)), Some(theme.diff_del), "\u{2212}")
                }
                LineKind::Context => (None, None, " "),
            };
            let number = |n: Option<u32>| {
                let n = n.filter(|_| first);
                div()
                    .flex_none()
                    .w(px(NUM_W))
                    .pr(px(6.))
                    .text_right()
                    .text_color(theme.text_faint)
                    .child(n.map(|n| n.to_string()).unwrap_or_default())
            };
            let highlights: Vec<_> = line
                .tokens
                .iter()
                .map(|(range, token)| (range.clone(), bhippi_ui::syntax::style(*token, theme)))
                .collect();
            let highlights = code_text::cut(&highlights, &part.bytes);
            row.when_some(bg, |d, bg| d.bg(bg))
                .child(div().flex_none().w(px(BAR_W)).h_full().when_some(bar, |d, c| d.bg(c)))
                .when(cache.numbered, |d| d.child(number(line.old)).child(number(line.new)))
                .child(
                    div()
                        .flex_none()
                        .w(px(SIGN_W))
                        .pl(px(4.))
                        .text_color(bar.unwrap_or(theme.text_faint))
                        .when(first, |d| d.child(sign)),
                )
                .child(
                    div().flex_none().pl(px(part.hang)).text_color(theme.text).child(
                        StyledText::new(line.text[part.bytes.clone()].to_string())
                            .with_highlights(highlights),
                    ),
                )
                .into_any_element()
        }
        Row::Fold { start, len } => {
            let hover = theme.bg_active;
            let workspace = workspace.clone();
            row.id(("file-view-fold", start))
                .gap(px(8.))
                .pl(px(if cache.numbered { BAR_W + 2. * NUM_W - 14. } else { 12. }))
                .bg(tint(theme.bg_raised, 0.55))
                .border_y_1()
                .border_color(theme.border)
                .font_family(FONT_UI)
                .text_size(px(TEXT_META))
                .text_color(theme.text_muted)
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .child(icon(Icon::UnfoldVertical).size(px(13.)).text_color(theme.text_faint))
                .child(format!("{len} unmodified line{}", if len == 1 { "" } else { "s" }))
                .on_click(move |_, _, cx| {
                    let _ = workspace.update(cx, |this, cx| {
                        if let Some(view) = this.file_views.active_mut() {
                            view.unfolded.insert(start);
                            cx.notify();
                        }
                    });
                })
                .into_any_element()
        }
    }
}

/// The line under a 3D view: how to move around it.
const GRAPH_HINT: &str = "Node graph \u{b7} drag from a socket to link \u{b7} scroll to zoom \u{b7} Shift+A to add \u{b7} saved as you edit";
const DRAW_HINT: &str = "Drawing \u{b7} right-drag to move \u{b7} scroll to zoom \u{b7} Ctrl+click takes a colour \u{b7} saved as you draw";
const MODEL_HINT: &str = "3D model \u{b7} drag to turn \u{b7} right-drag to move \u{b7} scroll to zoom \u{b7} F to frame";

/// The line under a picture: how to move around it.
const PICTURE_HINT: &str =
    "Picture \u{b7} scroll to zoom \u{b7} drag to move \u{b7} F to fit \u{b7} 1 for actual size";

/// The hint line under a picture in the Files pane.
pub(super) fn picture_hint(theme: &Theme) -> AnyElement {
    hint_line(PICTURE_HINT, theme)
}

/// The hint line under a 3D view shown outside the side view (the Files
/// pane), drawn like the side view's footer.
pub(super) fn model_hint(theme: &Theme) -> AnyElement {
    hint_line(MODEL_HINT, theme)
}

/// The hint line under the node editor in the Files pane.
pub(super) fn graph_hint(theme: &Theme) -> AnyElement {
    hint_line(GRAPH_HINT, theme)
}

/// The hint line under the Draw editor in the Files pane.
pub(super) fn draw_hint(theme: &Theme) -> AnyElement {
    hint_line(DRAW_HINT, theme)
}

fn hint_line(text: &'static str, theme: &Theme) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(FOOTER_H))
        .px(px(PANEL_HEADER_PAD))
        .pr(px(64.))
        .border_t_1()
        .border_color(theme.border)
        .text_size(px(TEXT_META))
        .text_color(theme.text_faint)
        .child(div().flex_1().min_w_0().ellipsis().child(text))
        .into_any_element()
}

/// The footer: the file's language, lines, line endings and encoding.
fn file_view_footer(view: &FileView, theme: &Theme, _cx: &mut Context<Workspace>) -> AnyElement {
    let text = match &view.content {
        Content::Text { line_ending, encoding, lines, .. } => {
            let lang = match view.card.kind() {
                FileKind::Markdown => "Markdown".to_string(),
                FileKind::Text => "Plain text".to_string(),
                _ => Lang::from_path(&view.abs.to_string_lossy()).name().to_string(),
            };
            format!(
                "{lang} \u{b7} {lines} line{} \u{b7} {} \u{b7} {}",
                if *lines == 1 { "" } else { "s" },
                line_ending.label(),
                encoding.label()
            )
        }
        Content::Picture(_) => PICTURE_HINT.to_string(),
        Content::Model(_) => MODEL_HINT.to_string(),
        Content::Graph(_) => GRAPH_HINT.to_string(),
        Content::Drawing(_) => DRAW_HINT.to_string(),
        Content::Missing => "Not on disk".to_string(),
        _ => String::new(),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(FOOTER_H))
        .px(px(PANEL_HEADER_PAD))
        // Clear of the floating Orchestrator button in the corner.
        .pr(px(64.))
        .border_t_1()
        .border_color(theme.border)
        .text_size(px(TEXT_META))
        .text_color(theme.text_faint)
        .child(div().min_w_0().ellipsis().child(text))
        .into_any_element()
}

fn note(text: &str, theme: &Theme) -> AnyElement {
    div()
        .px(px(PANEL_HEADER_PAD))
        .py(px(12.))
        .text_size(px(TEXT_UI))
        .text_color(theme.text_muted)
        .child(text.to_string())
        .into_any_element()
}

/// Dragging the side view's left edge.
#[derive(Debug, Clone, Copy)]
pub struct FileViewDrag;

/// What follows the mouse while dragging: nothing.
struct NoGhost;

impl Render for NoGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(path: &str, action: FileAction) -> FileCard {
        FileCard { path: path.into(), action, counts: None, lines: Vec::new(), proposed: false }
    }

    #[test]
    fn modes_follow_the_file() {
        assert_eq!(modes_for(&card("todo.md", FileAction::Created)), [Mode::Preview, Mode::Source]);
        assert_eq!(
            modes_for(&card("todo.md", FileAction::Edited)),
            [Mode::Changes, Mode::Preview, Mode::Source]
        );
        assert_eq!(modes_for(&card("main.rs", FileAction::Created)), [Mode::Source]);
        assert_eq!(modes_for(&card("main.rs", FileAction::Edited)), [Mode::Changes, Mode::Source]);
        assert_eq!(modes_for(&card("a.png", FileAction::Created)), [Mode::Preview]);
        let mut proposed = card("new.md", FileAction::Created);
        proposed.proposed = true;
        assert_eq!(modes_for(&proposed), [Mode::Changes]);
        assert_eq!(Mode::Source.label(FileKind::Markdown), "Source");
        assert_eq!(Mode::Source.label(FileKind::Code), "File");
    }

    #[test]
    fn turn_lines_make_a_diff_without_numbers() {
        let diff = turn_diff(&[
            DetailLine::Removed("old".into()),
            DetailLine::Added("new".into()),
            DetailLine::Meta("@@ -1 +1 @@".into()),
            DetailLine::Plain("same".into()),
        ]);
        assert_eq!((diff.added, diff.removed), (1, 1));
        assert_eq!(diff.lines.len(), 4);
        assert!(diff.lines.iter().all(|l| l.old.is_none() && l.new.is_none()));
        assert_eq!(diff.lines[2].text, "\u{22ef}");
    }

    #[test]
    fn a_file_an_agent_names_must_be_there() {
        let dir = std::env::temp_dir().join(format!("bhippi-find-file-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("own")).unwrap();
        std::fs::write(dir.join("a.rs"), "x").unwrap();
        let own = dir.join("own");
        let find = |at: &str| find_file(at, [own.as_path(), dir.as_path()].into_iter());
        assert_eq!(find("a.rs:40"), Ok(dir.join("a.rs")));
        assert!(find("nope.rs").unwrap_err().contains("no file nope.rs"));
        assert!(find("own").is_err(), "a folder is not a file");
        assert!(find("file://pc/share/a.rs").unwrap_err().contains("this PC"));
        assert!(find("//pc/share/a.rs").unwrap_err().contains("this PC"));
        assert!(find("\"\\\\pc\\share\"").unwrap_err().contains("this PC"));
        assert!(find_file("a.rs", std::iter::empty()).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn git_diffs_of_changed_files() {
        let dir = std::env::temp_dir().join(format!("bhippi-file-view-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| {
            std::process::Command::new("git").args(args).current_dir(&dir).output().ok()
        };
        if git(&["init", "-q"]).is_none_or(|o| !o.status.success()) {
            return; // No git here: nothing to test.
        }
        git(&["config", "user.email", "t@example.invalid"]);
        git(&["config", "user.name", "t"]);
        std::fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
        git(&["add", "."]);
        git(&["commit", "-qm", "init"]);
        std::fs::write(dir.join("a.txt"), "one\nTWO\nthree\n").unwrap();
        let diff = git_diff(&dir, &dir.join("a.txt")).unwrap().unwrap();
        assert_eq!((diff.added, diff.removed), (2, 1));
        assert!(diff.lines.iter().any(|l| l.new.is_some()));
        // Unchanged and missing files have no git diff.
        std::fs::write(dir.join("b.txt"), "x\n").unwrap();
        git(&["add", "b.txt"]);
        git(&["commit", "-qm", "b"]);
        assert!(git_diff(&dir, &dir.join("b.txt")).is_none());
        assert!(git_diff(&dir, &dir.join("nope.txt")).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
