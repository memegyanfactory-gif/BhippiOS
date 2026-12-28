//! Side pane → Files: the focused chat's folder as a tree with a filter, and
//! the code editor (bhippi-editor) for the files the user opens. Changed files and
//! the folders holding them are marked in amber. Videos and sounds open in
//! their player, and all videos of the folder on a wall (`films.rs`).

use bhippi_ui::kit::Ellipsis as _;
use std::cell::RefCell;
use std::collections::HashSet;
use std::hash::{BuildHasher as _, RandomState};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use bhippi_editor::tasks::Task;
use bhippi_editor::{EditorPanel, PanelEvent};
use bhippi_git::Change;
use bhippi_terminal::TabId;
use bhippi_ui::chat_view::{file_icon, path_icon};
use bhippi_ui::file_cards::FileKind;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::{
    BUTTON_H, RADIUS_SM, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_META, TEXT_UI, TOOLBAR_H, Theme,
    active_theme, mono_family,
};
use bhippi_ui::{TextInput, TextInputEvent};
use gpui::{
    AnyElement, AppContext as _, Context, Entity, Focusable, UniformListScrollHandle, Window, div,
    prelude::*, px, uniform_list,
};

use super::file_tree::{Tree, TreeRow, ancestors};
use super::{PaneTab, Workspace};

/// Files listed when walking a folder that is not a git repository.
const MAX_WALK: usize = 20_000;
/// Width of the tree column.
const TREE_WIDTH: f32 = 230.;

/// A 3D file or a picture shown in the Files pane's reading area.
pub struct ShownModel {
    /// The path as opened (relative to the folder for the tree's rows).
    pub path: String,
    pub abs: PathBuf,
    pub view: ShownView,
}

/// The viewer in the reading area.
pub enum ShownView {
    Model(Entity<super::model_view::ModelView>),
    /// Any image or texture (UI fixes U14).
    Picture(Entity<super::image_view::ImageView>),
    /// A node graph (engine plan G3.31).
    Graph(Entity<super::node_editor::NodeEditor>),
    /// A picture made of commands (engine plan G3.21).
    Drawing(Entity<super::draw_editor::DrawEditor>),
    /// A video or a sound (video plan §14.7).
    Film(Entity<bhippi_video_ui::FilmView>),
}

impl ShownView {
    fn element(&self) -> AnyElement {
        match self {
            Self::Model(v) => v.clone().into_any_element(),
            Self::Picture(v) => v.clone().into_any_element(),
            Self::Graph(v) => v.clone().into_any_element(),
            Self::Drawing(v) => v.clone().into_any_element(),
            Self::Film(v) => v.clone().into_any_element(),
        }
    }

    fn is_film(&self) -> bool {
        matches!(self, Self::Film(_))
    }

    fn is_picture(&self) -> bool {
        matches!(self, Self::Picture(_))
    }
}

#[derive(Default)]
pub struct BrowserState {
    /// The folder the tree shows.
    pub dir: Option<PathBuf>,
    pub tree: Option<Result<Tree, String>>,
    pub open_dirs: HashSet<String>,
    pub filter: Option<gpui::Entity<TextInput>>,
    /// The code editor beside the tree (made the first time it is needed).
    pub editor: Option<Entity<EditorPanel>>,
    /// Builds and runs started from the editor: their terminal tab and
    /// the log their output is copied to.
    pub runs: Vec<(TabId, PathBuf)>,
    /// The folder tree is hidden (Ctrl+B in the editor).
    pub tree_hidden: bool,
    /// A 3D file shown in the reading area (in place of the editor): its
    /// path as opened, its full path and the viewer.
    pub model: Option<ShownModel>,
    /// All videos of the folder, made when they may be seen.
    pub wall: Option<Entity<bhippi_video_ui::Wall>>,
    /// When it was made: for a moment nobody knows whether there are any.
    pub wall_since: Option<std::time::Instant>,
    /// The wall was asked for: it lies before the editor's tabs.
    pub wall_open: bool,
    /// A film has the whole panel, without the tree.
    pub wide: bool,
    generation: u64,
    /// Bumped only when a listing differs from the one shown, so the rows
    /// are not rebuilt (nor the pane redrawn) for a listing that is the same.
    tree_version: u64,
    /// A listing is being read now.
    listing: bool,
    /// Another listing was asked for meanwhile: one more runs when this
    /// one ends (never several at once).
    list_again: bool,
    /// The rows last shown and what they were built from, so a redraw does
    /// not walk the tree again.
    rows: RefCell<Option<(RowsKey, Rc<Vec<TreeRow>>)>>,
    /// The tree list's scroll (only the rows on screen are built).
    list: UniformListScrollHandle,
}

/// What the tree's rows depend on: the listing, the open folders, the filter.
#[derive(PartialEq, Eq)]
struct RowsKey {
    generation: u64,
    listed: bool,
    open: (usize, u64),
    filter: String,
}

impl BrowserState {
    /// The rows to draw, worked out again only when something they depend on changed.
    fn tree_rows(&self, tree: &Tree, filter: &str) -> Rc<Vec<TreeRow>> {
        // Order-independent fingerprint of the open folders.
        let hasher = RandomStateOnce::get();
        let open = self.open_dirs.iter().fold(0u64, |acc, d| acc ^ hasher.hash_one(d));
        let key = RowsKey {
            generation: self.tree_version,
            listed: self.tree.is_some(),
            open: (self.open_dirs.len(), open),
            filter: filter.to_string(),
        };
        let mut cached = self.rows.borrow_mut();
        if let Some((k, rows)) = cached.as_ref()
            && *k == key
        {
            return rows.clone();
        }
        let rows = Rc::new(tree.rows(&self.open_dirs, filter));
        *cached = Some((key, rows.clone()));
        rows
    }
}

thread_local! {
    /// Each folder's last listing, so switching chats shows its tree at once.
    static TREE_CACHE: RefCell<std::collections::HashMap<PathBuf, Result<Tree, String>>> =
        RefCell::default();
}

/// One hasher for the whole run, so fingerprints compare across frames.
struct RandomStateOnce;

impl RandomStateOnce {
    fn get() -> &'static RandomState {
        static STATE: std::sync::OnceLock<RandomState> = std::sync::OnceLock::new();
        STATE.get_or_init(RandomState::new)
    }
}

impl Workspace {
    /// Re-lists the focused chat's folder for the tree, off the UI thread.
    pub(super) fn refresh_browser(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = self.focused_dir() else {
            self.browser.dir = None;
            self.browser.tree = None;
            return;
        };
        if self.browser.dir.as_ref() != Some(&dir) {
            let filter = self.browser.filter.take();
            let editor = self.browser.editor.take();
            let runs = std::mem::take(&mut self.browser.runs);
            let tree_hidden = self.browser.tree_hidden;
            self.browser = BrowserState {
                dir: Some(dir.clone()),
                filter,
                editor,
                runs,
                tree_hidden,
                // The folder's last listing, shown at once while it is listed again.
                tree: TREE_CACHE.with(|c| c.borrow().get(&dir).cloned()),
                ..Default::default()
            };
            if let Some(editor) = &self.browser.editor {
                editor.update(cx, |e, cx| e.set_root(Some(dir.clone()), cx));
            }
        }
        self.refresh_wall(cx);
        // One listing at a time: an agent at work asks for one with every
        // file it writes, and each one runs git over the whole folder.
        if self.browser.listing {
            self.browser.list_again = true;
            return;
        }
        self.browser.listing = true;
        self.browser.generation += 1;
        let generation = self.browser.generation;
        let task = cx.background_spawn({
            let dir = dir.clone();
            async move {
                let paths = if bhippi_git::is_repo(&dir) {
                    bhippi_git::list_files(&dir).map_err(|e| e.to_string())
                } else {
                    walk(&dir)
                };
                paths.map(|paths| Tree::new(paths.iter().map(String::as_str)))
            }
        });
        cx.spawn(async move |this, cx| {
            let tree = task.await;
            this.update(cx, |this, cx| {
                // An answer for a folder the pane has left is dropped: that
                // folder's state is new and has its own listing.
                if this.browser.dir.as_ref() != Some(&dir) || this.browser.generation != generation
                {
                    return;
                }
                this.browser.listing = false;
                if let Ok(listed) = &tree {
                    TREE_CACHE.with(|c| {
                        let mut c = c.borrow_mut();
                        if c.len() >= 16 && !c.contains_key(&dir) {
                            c.clear();
                        }
                        c.insert(dir.clone(), Ok(listed.clone()));
                    });
                }
                if this.browser.tree.as_ref() != Some(&tree) {
                    this.browser.tree = Some(tree);
                    this.browser.tree_version += 1;
                    cx.notify();
                }
                if std::mem::take(&mut this.browser.list_again) {
                    this.refresh_browser(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// The tree's filter box, made the first time the Files pane is drawn.
    pub(super) fn ensure_file_filter(&mut self, cx: &mut Context<Self>) {
        if self.browser.filter.is_some() {
            return;
        }
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Filter files", cx);
            input.set_max_lines(1, cx);
            input
        });
        cx.subscribe(&input, |_, _, event: &TextInputEvent, cx| {
            if *event == TextInputEvent::Changed {
                cx.notify();
            }
        })
        .detach();
        self.browser.filter = Some(input);
    }

    /// The Editor panel, made (and wired to the terminal) the first time.
    pub(super) fn ensure_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<EditorPanel> {
        if let Some(editor) = &self.browser.editor {
            return editor.clone();
        }
        let root = self.browser.dir.clone().or_else(|| self.focused_dir());
        let editor = cx.new(|cx| {
            let mut panel = EditorPanel::new(cx);
            panel.set_root(root, cx);
            panel
        });
        cx.subscribe_in(&editor, window, |this, _, event: &PanelEvent, window, cx| match event {
            PanelEvent::RunTask { task, cwd } => this.run_editor_task(task, cwd, window, cx),
            PanelEvent::ActiveFile(_) => cx.notify(),
            PanelEvent::FilesChanged => this.refresh_browser(cx),
            PanelEvent::ToggleTree => {
                this.browser.tree_hidden = !this.browser.tree_hidden;
                cx.notify();
            }
            PanelEvent::AttachContext { path, snippet } => {
                this.attach_editor_lines(path, snippet, None, cx)
            }
            PanelEvent::Comment { path, snippet, comment } => {
                this.attach_editor_lines(path, snippet, Some(comment.clone()), cx)
            }
        })
        .detach();
        self.browser.editor = Some(editor.clone());
        // Files other chats are working on show in its gutters at once.
        self.sync_agent_work(cx);
        editor
    }

    /// Opens `path` (relative to the chat's folder) in an editor tab, or
    /// shows its tab when it is already open.
    pub fn open_file(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dir) = self.browser.dir.clone().or_else(|| self.focused_dir()) else { return };
        self.browser.dir = Some(dir.clone());
        // 3D files open in the 3D viewer right here, in place of the editor
        // (engine plan G1.16a); chat file cards still use the side view.
        // Pictures (every image and texture format, U14) open in the
        // picture viewer the same way.
        let model = FileKind::of(path) == FileKind::Model3D;
        let picture = bhippi_formats::picture::is_picture_file(Path::new(path));
        let graph = bhippi_graph::file::is_graph_file(Path::new(path));
        let drawing = bhippi_draw::is_draw_file(Path::new(path));
        // A video that is made here has a timeline: the Video panel.
        if bhippi_video::is_video_file(&dir.join(path)) {
            self.go_to_video(super::video_pane::Go::Open(dir.join(path)), cx);
            return;
        }
        if super::films::is_film_file(&dir.join(path)) {
            for folder in ancestors(path) {
                self.browser.open_dirs.insert(folder);
            }
            let abs = dir.join(path);
            if self.browser.model.as_ref().is_none_or(|m| m.abs != abs) {
                self.show_film(path.to_string(), abs, &dir, cx);
            }
            return;
        }
        if model || picture || graph || drawing {
            for folder in ancestors(path) {
                self.browser.open_dirs.insert(folder);
            }
            let abs = dir.join(path);
            if self.browser.model.as_ref().is_none_or(|m| m.abs != abs) {
                let file = abs.clone();
                let view = if graph {
                    ShownView::Graph(cx.new(|cx| super::node_editor::NodeEditor::new(file, cx)))
                } else if drawing {
                    let root = dir.clone();
                    ShownView::Drawing(
                        cx.new(|cx| super::draw_editor::DrawEditor::new(file, root, cx)),
                    )
                } else if model {
                    ShownView::Model(cx.new(|cx| super::model_view::ModelView::new(file, cx)))
                } else {
                    ShownView::Picture(cx.new(|cx| super::image_view::ImageView::new(file, cx)))
                };
                self.browser.model = Some(ShownModel { path: path.to_string(), abs, view });
            }
            cx.notify();
            return;
        }
        self.open_in_editor(path, window, cx);
    }

    /// Shows a file of the game at `root` in the Files pane: in the tree of
    /// the folder in front when it lies there, else in the game's own.
    pub(super) fn open_game_file(
        &mut self,
        root: &Path,
        path: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_panel(PaneTab::Files, window, cx);
        let file = root.join(path);
        let inside = self.browser.dir.as_ref().and_then(|d| file.strip_prefix(d).ok());
        let path = match inside {
            Some(rel) => rel.to_string_lossy().replace('\\', "/"),
            None => {
                self.browser.dir = Some(root.to_path_buf());
                path.to_string()
            }
        };
        self.open_file(&path, window, cx);
    }

    /// Opens `path` as text in the editor (an SVG's source, say).
    pub fn open_in_editor(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dir) = self.browser.dir.clone().or_else(|| self.focused_dir()) else { return };
        // Any other file goes to the editor; the 3D view closes.
        self.browser.model = None;
        (self.browser.wall_open, self.browser.wide) = (false, false);
        for folder in ancestors(path) {
            self.browser.open_dirs.insert(folder);
        }
        let editor = self.ensure_editor(window, cx);
        editor.update(cx, |e, cx| {
            e.set_root(Some(dir), cx);
            e.open(path, None, cx);
        });
        cx.notify();
    }

    /// The smoke run's key check: the Files pane shown, on `path`.
    pub fn smoke_open_in_editor(
        &mut self,
        path: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_panel(PaneTab::Files, window, cx);
        self.open_file(path, window, cx);
    }

    /// The Files pane's shown code editor.
    pub fn files_editor(&self, cx: &gpui::App) -> Option<Entity<bhippi_editor::CodeEditor>> {
        self.browser.editor.as_ref()?.read(cx).active_editor()
    }

    /// The smoke run's key check is done: its tab closes (edits thrown
    /// away) and the Files pane goes.
    pub fn smoke_close_editor_tab(&mut self, cx: &mut Context<Self>) {
        if let Some(editor) = &self.browser.editor {
            editor.update(cx, |e, cx| e.discard_active(cx));
        }
        self.close_panel(PaneTab::Files, cx);
    }

    /// Runs an editor task (build, run) in a Terminal tab, copying its
    /// output to a log that fills the Problems list when it ends.
    fn run_editor_task(
        &mut self,
        task: &Task,
        cwd: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let fail = |this: &mut Self, message: String, cx: &mut Context<Self>| {
            if let Some(editor) = &this.browser.editor {
                editor.update(cx, |e, cx| e.finish_run(&message, false, cx));
            }
            this.error = Some(message.into());
            cx.notify();
        };
        // The first folder no running task writes to.
        let runs = self.data_dir.join("editor-runs");
        let log_in = |slot: usize| runs.join(slot.to_string()).join("output.log");
        let slot = free_slot(&self.browser.runs, log_in);
        let (dir, log) = (runs.join(slot.to_string()), log_in(slot));
        let wrapper = bhippi_editor::tasks::wrapper(&task.command, &dir, &log);
        let written = std::fs::create_dir_all(&dir).and_then(|()| {
            let _ = std::fs::remove_file(&log);
            wrapper.files.iter().try_for_each(|(name, text)| std::fs::write(dir.join(name), text))
        });
        if let Err(err) = written {
            fail(self, format!("Could not prepare {}: {err}", task.label), cx);
            return;
        }
        self.show_panel(PaneTab::Terminal, window, cx);
        let Some(tabs) = self.terminals.clone() else { return };
        let result = tabs.update(cx, |tabs, cx| {
            tabs.new_program(
                task.label.clone(),
                wrapper.program.clone(),
                wrapper.args.clone(),
                Some(cwd.to_path_buf()),
                Vec::new(),
                window,
                cx,
            )
        });
        match result {
            Ok(tab) => {
                self.browser.runs.retain(|(_, l)| *l != log);
                self.browser.runs.push((tab, log));
            }
            Err(err) => fail(self, format!("Could not start {}: {err}", task.label), cx),
        }
    }

    /// Smoke screens of the editor once its file has loaded:
    /// `pane-editor` (an edit, so the tab shows its dirty dot, and three
    /// carets), `pane-editor-find` (the find bar with "word") and
    /// `pane-editor-problems` (made-up cargo output in the Problems list),
    /// `pane-editor-wrap` (soft wrap on a long line), `pane-editor-close`
    /// (the Save / Don't save / Cancel prompt), `pane-editor-conflict` (the
    /// "changed on disk" bar), `pane-editor-quickopen` (Ctrl+P with the
    /// second row selected). Nothing is saved, built or run.
    /// The smoke run: the Markdown tab in front as Preview or as Code.
    /// For screenshots: three chats' tool calls on the shown folder, as
    /// their agents would send them: one editing `src/main.rs` (the loop),
    /// one reading its top, one reading README.md.
    pub fn demo_agents_on_files(&mut self, folder_of: &str, cx: &mut Context<Self>) {
        use bhippi_protocol::{AgentEvent, ToolKind};
        let Some(dir) = self.chat_folder(folder_of) else { return };
        let ids: Vec<(String, String)> =
            self.chats().iter().map(|c| (c.planet_name.clone(), c.id.clone())).collect();
        let id = |name: &str| ids.iter().find(|(n, _)| n == name).map(|(_, id)| id.clone());
        let main = dir.join("src").join("main.rs").to_string_lossy().replace('\\', "/");
        let readme = dir.join("README.md").to_string_lossy().replace('\\', "/");
        let calls = [
            (
                "Mercury",
                ToolKind::Edit,
                serde_json::json!({
                    "file_path": main,
                    "old_string": "    for word in \"the agent reads the code\".split(' ') {\n        *counter.words.entry(word.to_string()).or_insert(0) += 1;\n    }",
                    "new_string": "x"
                }),
            ),
            (
                "Sun",
                ToolKind::Read,
                serde_json::json!({ "file_path": main, "offset": 1, "limit": 4 }),
            ),
            ("Mars", ToolKind::Read, serde_json::json!({ "file_path": readme })),
        ];
        for (n, (name, kind, input)) in calls.into_iter().enumerate() {
            let Some(chat) = id(name) else { continue };
            let event = AgentEvent::ToolStart {
                tool_call_id: format!("demo-{n}"),
                kind,
                title: if kind == ToolKind::Edit { "Edit".into() } else { "Read".into() },
                input: Some(input.to_string()),
            };
            self.observe_surface_work(&chat, &event, cx);
        }
        self.browser.open_dirs.insert("src".into());
        cx.notify();
    }

    /// The `--perf` run: scrolls the shown file down by `dy` pixels.
    pub fn perf_scroll_file(&mut self, dy: f32, cx: &mut Context<Self>) {
        if let Some(panel) = self.browser.editor.clone() {
            panel.update(cx, |p, cx| p.scroll_shown_by(dy, cx));
        }
    }

    /// A demo screen: the shown file scrolled down by `dy` pixels in small
    /// steps once it has loaded, as the wheel would.
    pub fn demo_scroll_file(&mut self, dy: f32, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(1500)).await;
            let steps = (dy / 120.).ceil().max(1.) as usize;
            for _ in 0..steps {
                if this.update(cx, |w, cx| w.perf_scroll_file(120., cx)).is_err() {
                    return;
                }
                cx.background_executor().timer(std::time::Duration::from_millis(16)).await;
            }
        })
        .detach();
    }

    /// The `--perf` run: opens or closes a folder of the tree.
    pub fn perf_toggle_folder(&mut self, path: &str, cx: &mut Context<Self>) {
        if !self.browser.open_dirs.remove(path) {
            self.browser.open_dirs.insert(path.to_string());
        }
        cx.notify();
    }

    pub fn demo_markdown_mode(&mut self, preview: bool, cx: &mut Context<Self>) {
        if let Some(panel) = self.browser.editor.clone() {
            panel.update(cx, |p, cx| p.set_preview(preview, cx));
        }
    }

    pub fn demo_editor(&mut self, mode: &str, window: &mut Window, cx: &mut Context<Self>) {
        const OUTPUT: &str = "   Compiling demo v0.1.0\n\
error[E0425]: cannot find value `total` in this scope\n --> src/main.rs:14:31\n\
warning: unused variable: `counter`\n --> src/main.rs:11:13\n\
warning: field `words` is never read\n --> src/main.rs:8:5\n\
error: could not compile `demo` (bin \"demo\") due to 1 previous error; 2 warnings emitted\n";
        let panel = self.ensure_editor(window, cx);
        if mode == "pane-editor-problems" {
            panel.update(cx, |p, cx| p.finish_run(OUTPUT, false, cx));
        }
        let mode = mode.to_string();
        cx.spawn_in(window, async move |_, cx| {
            for _ in 0..100 {
                cx.background_executor().timer(std::time::Duration::from_millis(100)).await;
                let done = cx
                    .update(|window, cx| {
                        panel.update(cx, |p, cx| {
                            let Some(code) = p.active_editor() else { return false };
                            if !code.read(cx).is_drawn() {
                                return false;
                            }
                            match mode.as_str() {
                                // The right-click menu over a selection.
                                "pane-editor-menu" => code.update(cx, |e, cx| {
                                    let start = e.buffer.offset(9, 4);
                                    let end = e.buffer.offset(11, 0);
                                    e.select_range(start..end, cx);
                                    e.demo_menu(e.buffer.offset(10, 12), cx);
                                }),
                                // A comment being written under three lines.
                                "pane-editor-comment" => code.update(cx, |e, cx| {
                                    let start = e.buffer.offset(9, 4);
                                    let end = e.buffer.offset(12, 0);
                                    e.select_range(start..end, cx);
                                    e.demo_comment(
                                        "Could this loop stop at the first match?",
                                        window,
                                        cx,
                                    );
                                }),
                                // Lines attached and a comment sent: chips in
                                // the composer.
                                "pane-editor-attach" => code.update(cx, |e, cx| {
                                    let start = e.buffer.offset(9, 0);
                                    let end = e.buffer.offset(12, 0);
                                    e.select_range(start..end, cx);
                                    e.attach_context(cx);
                                    e.go_to(13, 0, cx);
                                    e.demo_comment("Rename this", window, cx);
                                    e.submit_comment(window, cx);
                                }),
                                // Auto save just turned on: its one-time bubble.
                                "pane-editor-autosave" => {
                                    p.more_menu().update(cx, |m, cx| m.demo_hint(cx))
                                }
                                "pane-editor-find" => p.set_find_query("word", window, cx),
                                "pane-editor" => code.update(cx, |e, cx| {
                                    e.go_to(12, 4, cx);
                                    e.edit(cx, |b| {
                                        b.insert("// Edited in Bhippi.\n    ");
                                        b.add_caret_vertically(true);
                                        b.add_caret_vertically(true);
                                    });
                                }),
                                "pane-editor-wrap" => code.update(cx, |e, cx| {
                                    e.go_to(13, 0, cx);
                                    e.edit(cx, |b| {
                                        b.insert(concat!(
                                            "    // A long comment that runs well past the right ",
                                            "edge of the pane, so soft wrap (Alt+Z) folds it onto ",
                                            "the rows below instead of scrolling sideways.
"
                                        ))
                                    });
                                    e.mark_saved(cx);
                                    e.set_wrap(true, cx);
                                }),
                                "pane-editor-close" => {
                                    code.update(cx, |e, cx| {
                                        e.edit(cx, |b| {
                                            b.insert(
                                                "// unsaved
",
                                            )
                                        })
                                    });
                                    p.demo_close_prompt(cx);
                                }
                                "pane-editor-conflict" => {
                                    code.update(cx, |e, cx| {
                                        e.edit(cx, |b| {
                                            b.insert(
                                                "// mine
",
                                            )
                                        })
                                    });
                                    p.demo_conflict(cx);
                                }
                                "pane-editor-quickopen" => {
                                    p.open_quick_open(window, cx);
                                    p.select_overlay_row(1, cx);
                                }
                                _ => {}
                            }
                            true
                        })
                    })
                    .unwrap_or(true);
                if done {
                    break;
                }
            }
        })
        .detach();
    }

    /// A terminal tab ended: when it was an editor run, its output goes to
    /// the Problems list.
    pub(super) fn editor_run_exited(&mut self, tab: TabId, success: bool, cx: &mut Context<Self>) {
        let Some(ix) = self.browser.runs.iter().position(|(t, _)| *t == tab) else { return };
        let (_, log) = self.browser.runs.remove(ix);
        let output = std::fs::read(&log)
            .ok()
            .and_then(|bytes| bhippi_editor::textfile::decode(&bytes).ok())
            .map(|d| d.text)
            .unwrap_or_default();
        if let Some(editor) = &self.browser.editor {
            editor.update(cx, |e, cx| e.finish_run(&output, success, cx));
        }
        cx.notify();
    }

    /// The Files pane's header buttons: collapse all folders, refresh.
    pub(super) fn files_header_actions(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .items_center()
            .gap(px(2.))
            .child(self.wall_button(theme, cx))
            .child(
                bhippi_ui::kit::icon_button_sm("files-collapse", Icon::FoldVertical, theme)
                    .tooltip(bhippi_ui::kit::tooltip("Collapse folders"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.browser.open_dirs.clear();
                        cx.notify();
                    })),
            )
            .child(
                bhippi_ui::kit::icon_button_sm("files-refresh", Icon::Refresh, theme)
                    .tooltip(bhippi_ui::kit::tooltip("Refresh"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.refresh_changes(cx);
                        this.refresh_browser(cx);
                    })),
            )
            .into_any_element()
    }

    pub(super) fn render_files(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // The tree hides only while files are open (else nothing could be opened).
        let editing = self.browser.model.is_none()
            && self.wall_shown(cx).is_none()
            && self.browser.editor.as_ref().is_some_and(|e| e.read(cx).has_tabs());
        let film = self.browser.model.as_ref().is_some_and(|m| m.view.is_film());
        let show_tree = !(self.browser.tree_hidden && editing || self.browser.wide && film);
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .child(self.render_viewer(theme, cx))
            .when(show_tree, |d| d.child(self.render_tree(theme, window, cx)))
            .into_any_element()
    }

    /// The Editor with no file open (or a folder with no files), with a
    /// way to the folder in Explorer.
    fn render_files_empty(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let listed_empty = matches!(&self.browser.tree, Some(Ok(tree)) if tree.is_empty());
        let dir = self.browser.dir.clone();
        crate::empty_states::render(
            crate::empty_states::files_empty(listed_empty),
            theme,
            cx.listener(move |_, _, _, _| {
                if let Some(dir) = &dir {
                    crate::diagnostics::reveal(dir);
                }
            }),
        )
    }

    /// The 3D view (when a 3D file is open), all videos, the editor (tabs,
    /// code, find, problems), or the empty state.
    fn render_viewer(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        if let Some(model) = &self.browser.model {
            return self.render_model(model, theme, cx);
        }
        if let Some(wall) = self.wall_shown(cx) {
            return div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .overflow_hidden()
                .child(wall)
                .into_any_element();
        }
        match &self.browser.editor {
            Some(editor) if editor.read(cx).has_tabs() => div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .overflow_hidden()
                .child(editor.clone())
                .into_any_element(),
            // Else "nothing open" would be seen for a frame or two before
            // the videos come.
            _ if self.wall_may_come(cx) => div().flex_1().into_any_element(),
            _ => div()
                .flex()
                .flex_1()
                .min_w_0()
                .child(self.render_files_empty(theme, cx))
                .into_any_element(),
        }
    }

    /// A 3D file in the reading area: a header as tall as the tree's filter
    /// bar (name, folder; Copy path, Open folder, Close), the viewer, and
    /// the same hint line as the side view.
    fn render_model(
        &self,
        model: &ShownModel,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shown = model.path.replace('\\', "/");
        let (folder, name) = match shown.rfind('/') {
            Some(at) => (shown[..at].to_string(), shown[at + 1..].to_string()),
            None => (String::new(), shown.clone()),
        };
        let (copy, reveal) = (model.abs.clone(), model.abs.clone());
        let picture = model.view.is_picture();
        let film = model.view.is_film();
        // Its way back is the arrow at the left, where it came from.
        let to_wall = film && self.wall_behind(cx);
        let graph = matches!(model.view, ShownView::Graph(_));
        let drawing = matches!(model.view, ShownView::Drawing(_));
        let kind = if picture || drawing {
            FileKind::Image
        } else if film {
            // A name with two meanings (`.ts`) is a video here.
            match FileKind::of(&shown) {
                FileKind::Sound => FileKind::Sound,
                _ => FileKind::Video,
            }
        } else {
            FileKind::Model3D
        };
        let svg = shown.to_ascii_lowercase().ends_with(".svg");
        let as_text = model.path.clone();
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(SPACE_SM))
            .h(px(TOOLBAR_H))
            .pl(px(SPACE_MD + SPACE_XS))
            .pr(px(SPACE_SM))
            .border_b_1()
            .border_color(theme.border)
            .when(to_wall, |d| {
                d.pl(px(SPACE_SM)).child(
                    bhippi_ui::kit::icon_button_sm("files-film-back", Icon::ArrowLeft, theme)
                        .tooltip(bhippi_ui::kit::tooltip("All videos"))
                        .on_click(cx.listener(|this, _, _, cx| this.close_shown(cx))),
                )
            })
            .child(
                icon(if graph { Icon::Nodes } else { file_icon(kind) })
                    .flex_none()
                    .size(px(14.))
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
                            .max_w(gpui::relative(0.7))
                            .ellipsis()
                            .text_size(px(TEXT_UI))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.text)
                            .child(name),
                    )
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
            .when(svg || graph || drawing, |d| {
                d.child(
                    bhippi_ui::kit::icon_button_sm("files-model-text", Icon::Code, theme)
                        .tooltip(bhippi_ui::kit::tooltip("Open as text"))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.browser.model = None;
                            this.open_in_editor(&as_text, window, cx);
                        })),
                )
            })
            .child(bhippi_ui::kit::copy_button(
                "files-model-copy",
                "Copy path",
                copy.display().to_string(),
                theme,
            ))
            // (The player has a button for its folder itself.)
            .when(!film, |d| {
                d.child(
                    bhippi_ui::kit::icon_button_sm("files-model-folder", Icon::Folder, theme)
                        .tooltip(bhippi_ui::kit::tooltip("Show in Explorer"))
                        .on_click(move |_, _, _| crate::diagnostics::reveal(&reveal)),
                )
            })
            .when(film && kind == FileKind::Video, |d| {
                let film = model.abs.clone();
                d.child(
                    bhippi_ui::kit::icon_button_sm("files-film-cut", Icon::Scissors, theme)
                        .tooltip(bhippi_ui::kit::tooltip("Edit on a timeline"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.go_to_video(super::video_pane::Go::Of(film.clone()), cx);
                        })),
                )
            })
            .when(film, |d| {
                let wide = self.browser.wide;
                let tip = if wide { "Show the files" } else { "Hide the files" };
                d.child(
                    bhippi_ui::kit::toggle_button_sm(
                        "files-film-tree",
                        Icon::PanelRight,
                        !wide,
                        theme,
                    )
                    .tooltip(bhippi_ui::kit::tooltip(tip))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.browser.wide = !this.browser.wide;
                        cx.notify();
                    })),
                )
            })
            .when(!to_wall, |d| {
                d.child(
                    bhippi_ui::kit::icon_button_sm("files-model-close", Icon::Close, theme)
                        .tooltip(bhippi_ui::kit::tooltip("Close"))
                        .on_click(cx.listener(|this, _, _, cx| this.close_shown(cx))),
                )
            });
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .child(header)
            .child(div().flex().flex_col().flex_1().min_h_0().min_w_0().child(model.view.element()))
            // The player says what its keys are on its buttons.
            .when(!film, |d| {
                d.child(if graph {
                    super::file_view::graph_hint(theme)
                } else if drawing {
                    super::file_view::draw_hint(theme)
                } else if picture {
                    super::file_view::picture_hint(theme)
                } else {
                    super::file_view::model_hint(theme)
                })
            })
            .into_any_element()
    }

    /// The filter box over the folder tree.
    fn render_tree(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let filter_text =
            self.browser.filter.as_ref().map(|f| f.read(cx).text().to_string()).unwrap_or_default();
        let focused =
            self.browser.filter.as_ref().is_some_and(|f| f.focus_handle(cx).is_focused(window));
        // A toolbar as tall as the file tabs beside it, so their lines meet.
        let filter_box = div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(TOOLBAR_H))
            .px_2()
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_2()
                    .h(px(BUTTON_H))
                    .px_2()
                    .rounded(px(RADIUS_SM))
                    .bg(theme.bg)
                    .border_1()
                    .border_color(if focused { theme.focus_ring } else { theme.border })
                    .child(icon(Icon::Search).size(px(14.)).text_color(theme.text_faint))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(TEXT_UI))
                            .children(self.browser.filter.clone()),
                    ),
            );

        let body = match &self.browser.tree {
            None if self.browser.dir.is_none() => {
                tree_note("Open a chat to browse its folder.", theme)
            }
            None => tree_note("Listing files…", theme),
            Some(Err(message)) => tree_note(message, theme),
            Some(Ok(tree)) => {
                let rows = self.browser.tree_rows(tree, &filter_text);
                if rows.is_empty() {
                    tree_note(
                        if filter_text.trim().is_empty() { "No files." } else { "No matches." },
                        theme,
                    )
                } else {
                    let count = rows.len();
                    let list = uniform_list(
                        "file-tree",
                        count,
                        cx.processor(move |this, range: Range<usize>, window, cx| {
                            let theme = active_theme(window, cx);
                            this.render_file_tree_rows(&rows, range, &theme, cx)
                        }),
                    )
                    .track_scroll(self.browser.list.clone())
                    .size_full()
                    .pb_2();
                    let handle = self.browser.list.0.borrow().base_handle.clone();
                    let bar = bhippi_ui::scrollbar::for_handle(
                        "file-tree-vbar",
                        bhippi_ui::scrollbar::Axis::Vertical,
                        &handle,
                        theme,
                        window,
                        cx,
                    );
                    div()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .child(list)
                        .children(bar)
                        .into_any_element()
                }
            }
        };

        div()
            .flex()
            .flex_col()
            // In a narrow pane the tree takes at most 40%, the editor the rest
            // (Ctrl+B hides the tree).
            .flex_shrink()
            .w(px(TREE_WIDTH))
            .max_w(gpui::relative(0.4))
            .min_w_0()
            .overflow_hidden()
            .h_full()
            .border_l_1()
            .border_color(theme.border)
            .child(filter_box)
            .child(body)
            .into_any_element()
    }

    /// The tree rows in `range` (the ones on screen).
    fn render_file_tree_rows(
        &self,
        rows: &[TreeRow],
        range: Range<usize>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let changed: Vec<(&str, Change)> =
            self.changes.files().iter().map(|f| (f.path.as_str(), f.change)).collect();
        let active_path = match &self.browser.model {
            Some(m) => Some(m.path.clone()),
            None => self.browser.editor.as_ref().and_then(|e| e.read(cx).active_path()),
        };
        let active = active_path.as_deref();
        // Other chats on these files (plan SW16): path relative to the tree.
        let root = self.browser.dir.clone().or_else(|| self.focused_dir());
        let agents: Vec<AgentOnFile> = root
            .map(|root| {
                self.agent_file_work()
                    .into_iter()
                    .filter_map(|(_, name, label, file)| {
                        let rel = file.path.strip_prefix(&root).ok()?;
                        Some(AgentOnFile {
                            path: rel.to_string_lossy().replace('\\', "/"),
                            badge: bhippi_core::presence::badge(&name),
                            tip: format!("{name} · {label}"),
                            editing: label == "Editing",
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        range
            .filter_map(|ix| rows.get(ix).map(|row| (ix, row.clone())))
            .map(|(ix, row)| {
                let change = if row.is_dir {
                    let prefix = format!("{}/", row.path);
                    changed.iter().any(|(p, _)| p.starts_with(&prefix)).then_some(None)
                } else {
                    changed.iter().find(|(p, _)| *p == row.path).map(|(_, c)| Some(*c))
                };
                let prefix = format!("{}/", row.path);
                let here: Vec<&AgentOnFile> = agents
                    .iter()
                    .filter(|a| {
                        if row.is_dir { a.path.starts_with(&prefix) } else { a.path == row.path }
                    })
                    .collect();
                self.render_tree_row(ix, row, change, active, &here, theme, cx).into_any_element()
            })
            .collect()
    }

    /// One tree row. `change` is `Some(None)` for a folder holding changes,
    /// `Some(Some(c))` for a changed file.
    #[allow(clippy::too_many_arguments)]
    fn render_tree_row(
        &self,
        ix: usize,
        row: TreeRow,
        change: Option<Option<Change>>,
        active: Option<&str>,
        agents: &[&AgentOnFile],
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let selected = active == Some(row.path.as_str());
        let hover = theme.bg_hover;
        let colour = match change {
            Some(Some(Change::Added | Change::Untracked)) => theme.diff_add,
            Some(Some(Change::Deleted)) => theme.diff_del,
            Some(_) => theme.warn,
            None => theme.text,
        };
        let path = row.path.clone();
        let is_dir = row.is_dir;
        // Models, pictures and prefabs can be put in the game's scene.
        let drag = self
            .browser
            .dir
            .clone()
            .filter(|_| !is_dir && super::game_pane::can_place(&path))
            .map(|root| super::game_pane::FileDrag { root, path: path.clone() });
        div()
            .id(("tree-row", ix))
            .when_some(drag, |d, drag| d.on_drag(drag, |drag, _, _, cx| cx.new(|_| drag.clone())))
            .flex()
            .flex_none()
            .items_center()
            .gap_1p5()
            .h(px(26.))
            .mx_1()
            .pl(px(6. + 14. * row.depth as f32))
            .pr_2()
            .rounded(px(RADIUS_SM))
            .text_size(px(TEXT_UI))
            .cursor_pointer()
            .when(selected, |s| s.bg(theme.bg_active))
            .when(!selected, |s| s.hover(move |s| s.bg(hover)))
            // Long or deeply nested names are cut; the path shows on hover.
            .tooltip(bhippi_ui::kit::tooltip(row.path.clone()))
            .on_click(cx.listener(move |this, _, window, cx| {
                if is_dir {
                    if !this.browser.open_dirs.remove(&path) {
                        this.browser.open_dirs.insert(path.clone());
                    }
                    cx.notify();
                } else {
                    this.open_file(&path, window, cx);
                }
            }))
            .child(if row.is_dir {
                icon(if row.open { Icon::ChevronDown } else { Icon::ChevronRight })
                    .size(px(12.))
                    .text_color(theme.text_faint)
                    .into_any_element()
            } else {
                div().flex_none().w(px(12.)).into_any_element()
            })
            .child(
                icon(if row.is_dir { Icon::Folder } else { path_icon(&row.name) })
                    .flex_none()
                    .size(px(14.))
                    .text_color(if change.is_some() { colour } else { theme.text_muted }),
            )
            .child(div().flex_1().min_w_0().ellipsis().text_color(colour).child(row.name))
            .map(|r| match change {
                Some(Some(c)) => r.child(
                    div()
                        .flex_none()
                        .font_family(mono_family(cx))
                        .text_size(px(TEXT_META))
                        .text_color(colour)
                        .child(c.letter().to_string()),
                ),
                Some(None) => r.child(div().flex_none().size(px(6.)).rounded_full().bg(theme.warn)),
                None => r,
            })
            .children(agent_markers(ix, is_dir, agents))
    }
}

/// A chat working on a file shown in the tree.
pub(super) struct AgentOnFile {
    /// Relative to the tree's folder, `/` separators.
    pub path: String,
    pub badge: String,
    pub tip: String,
    pub editing: bool,
}

/// A file row's agents as two-letter markers (a flat green gradient while
/// editing, a green outline while reading), at most two and "+n"; a folder
/// holding them gets one hollow green dot. The names show on hover.
/// The first folder of task output that no running task writes to.
fn free_slot<T>(runs: &[(T, PathBuf)], log_in: impl Fn(usize) -> PathBuf) -> usize {
    // One more folder than runs, so one of them is free.
    (0..runs.len()).find(|n| runs.iter().all(|(_, l)| *l != log_in(*n))).unwrap_or(runs.len())
}

fn agent_markers(ix: usize, is_dir: bool, agents: &[&AgentOnFile]) -> Option<AnyElement> {
    if agents.is_empty() {
        return None;
    }
    let green = gpui::rgba(0x3be47aff);
    let tip = agents.iter().map(|a| a.tip.as_str()).collect::<Vec<_>>().join("\n");
    if is_dir {
        return Some(
            div()
                .id(("tree-agents-dir", ix))
                .flex_none()
                .size(px(7.))
                .rounded_full()
                .border_1()
                .border_color(green)
                .tooltip(bhippi_ui::kit::tooltip(tip))
                .into_any_element(),
        );
    }
    let mut row = div().id(("tree-agents", ix)).flex().flex_none().items_center().gap_0p5();
    for agent in agents.iter().take(2) {
        let chip = div()
            .flex_none()
            .h(px(16.))
            .px(px(5.))
            .rounded_full()
            .flex()
            .items_center()
            .text_size(px(10.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .child(agent.badge.clone());
        row = row.child(if agent.editing {
            chip.bg(gpui::linear_gradient(
                90.,
                gpui::linear_color_stop(gpui::rgba(0x14904aff), 0.),
                gpui::linear_color_stop(gpui::rgba(0x0b6634ff), 1.),
            ))
            .text_color(gpui::rgba(0xffffffff))
        } else {
            chip.border_1().border_color(green).text_color(green)
        });
    }
    if agents.len() > 2 {
        row = row.child(
            div().text_size(px(10.)).text_color(green).child(format!("+{}", agents.len() - 2)),
        );
    }
    Some(row.tooltip(bhippi_ui::kit::tooltip(tip)).into_any_element())
}

fn tree_note(text: &str, theme: &Theme) -> AnyElement {
    div()
        .px_3()
        .py_2()
        .text_size(px(TEXT_UI))
        .text_color(theme.text_muted)
        .child(text.to_string())
        .into_any_element()
}

/// Every file under `dir`, for folders that are not git repositories.
/// Skips hidden folders and common build output.
fn walk(dir: &Path) -> Result<Vec<String>, String> {
    const SKIP: [&str; 4] = ["node_modules", "target", "dist", "build"];
    let mut out = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), String::new())];
    while let Some((folder, prefix)) = stack.pop() {
        let entries = std::fs::read_dir(&folder).map_err(|e| e.to_string())?;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let rel = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                if !name.starts_with('.') && !SKIP.contains(&name.as_str()) {
                    stack.push((entry.path(), rel));
                }
            } else {
                out.push(rel);
                if out.len() >= MAX_WALK {
                    return Ok(out);
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_task_never_takes_a_running_ones_output() {
        let log = |n: usize| PathBuf::from(format!("{n}/output.log"));
        assert_eq!(free_slot::<u8>(&[], log), 0);
        assert_eq!(free_slot(&[(1, log(0))], log), 1);
        // The first ended while the second still runs.
        assert_eq!(free_slot(&[(2, log(1))], log), 0);
        assert_eq!(free_slot(&[(2, log(1)), (3, log(0))], log), 2);
    }
}
