//! The scene tree (engine plan G4.5) and what the editor offers for the
//! selected thing: duplicate, delete, ask about it (G4.8) and its prefab
//! (G4.9). The player owns the scene; this shows what it last said.
use super::*;
use bhippi_engine::control::{EditorState, PrefabStep, TreeRow, WidgetRow};
use bhippi_engine::files::kinds::UiKind;
use bhippi_engine::files::prefab::split_id;
use bhippi_engine::world::StableId;
use bhippi_ui::{TextInput, TextInputEvent};
use gpui::{ScrollStrategy, SharedString, UniformListScrollHandle, uniform_list};
use std::collections::{HashMap, HashSet};

use super::folders::{self, Sorted};

const ROW: f32 = 26.;

/// What is written into the chat's message box; the user sends it.
pub(in crate::workspace) struct Ask(pub String);
impl gpui::EventEmitter<Ask> for GamePane {}

enum Line {
    Head(&'static str),
    Object { row: TreeRow, parent: bool },
    Folder { path: String, name: String, depth: u32, count: usize, open: bool },
    Widget(WidgetRow),
}

#[derive(Default)]
pub(super) struct Scene {
    pub(super) rows: Vec<TreeRow>,
    widgets: Vec<WidgetRow>,
    /// What the tree shows: `rows` and `widgets` without what is folded.
    lines: Rc<Vec<Line>>,
    folded: HashSet<StableId>,
    /// Folders opened and closed by hand; the others are as they come.
    folders: HashMap<String, bool>,
    sorted: Vec<Sorted>,
    /// What is looked for: only things with these words, in open folders.
    query: String,
    search: Option<Entity<TextInput>>,
    list: UniformListScrollHandle,
    pub(super) state: EditorState,
    /// Assets the last edit left without a use.
    unused: Vec<String>,
    /// The scene file, relative to the project.
    pub(super) file: String,
    pub(super) flat: bool,
    pub(super) demo: Option<&'static str>,
}

fn glyph_of(kind: &str) -> Icon {
    match kind {
        "" => Icon::Circle,
        kind => inspector::glyph_of(kind),
    }
}

fn widget_glyph(kind: UiKind) -> Icon {
    match kind {
        UiKind::Panel => Icon::Layout,
        UiKind::Text => Icon::Type,
        UiKind::Image => Icon::FileImage,
        UiKind::Button => Icon::Square,
    }
}

fn short(path: &str) -> &str {
    let file = path.rsplit('/').next().unwrap_or(path);
    file.strip_suffix(".prefab.json").unwrap_or(file)
}

/// Where something is, in words an agent can follow: the file, the name and
/// the ID.
fn reference(scene: &str, state: &EditorState, selected: Option<(StableId, &str)>) -> String {
    if let Some(w) = &state.widget {
        return format!("{}, widget \"{}\": ", super::HUD, w.id);
    }
    let Some((id, name)) = selected else { return String::new() };
    match (split_id(id), &state.prefab) {
        (Some((instance, child)), Some(prefab)) => format!(
            "{prefab}, object \"{name}\" (ID {child}), in the instance with ID {instance} of {scene}: "
        ),
        (_, Some(prefab)) => {
            format!("{scene}, object \"{name}\" (ID {}), made from {prefab}: ", id.0)
        }
        _ => format!("{scene}, object \"{name}\" (ID {}): ", id.0),
    }
}

impl Scene {
    /// Which lines show. A folded object hides everything below it.
    fn arrange(&mut self) {
        let mut lines = Vec::new();
        if !self.widgets.is_empty() && !self.rows.is_empty() {
            lines.push(Line::Head("Objects"));
        }
        let mut hidden: Option<u32> = None;
        let words: Vec<String> = self.query.split_whitespace().map(str::to_lowercase).collect();
        let looking = !words.is_empty();
        let found = |name: &str| {
            let name = name.to_lowercase();
            words.iter().all(|w| name.contains(w))
        };
        self.sorted = folders::sort(&self.rows);
        if looking {
            folders::keep(&mut self.sorted, |at| found(&self.rows[at].name));
        }
        for line in &self.sorted {
            let depth = match line {
                Sorted::Folder { depth, .. } => *depth,
                Sorted::Thing { at, deeper } => self.rows[*at].depth + deeper,
            };
            if hidden.is_some_and(|above| depth > above) {
                continue;
            }
            match line {
                Sorted::Folder { path, name, count, .. } => {
                    let open = looking || self.is_open(path);
                    hidden = (!open).then_some(depth);
                    let (path, name) = (path.clone(), name.clone());
                    lines.push(Line::Folder { path, name, depth, count: *count, open });
                }
                Sorted::Thing { at, .. } => {
                    let row = &self.rows[*at];
                    let parent =
                        !looking && self.rows.get(at + 1).is_some_and(|n| n.depth > row.depth);
                    hidden = (!looking && self.folded.contains(&row.id)).then_some(depth);
                    lines.push(Line::Object { row: TreeRow { depth, ..row.clone() }, parent });
                }
            }
        }
        let widgets: Vec<_> = self.widgets.iter().filter(|w| found(&w.id)).cloned().collect();
        if !widgets.is_empty() {
            lines.push(Line::Head("HUD"));
            lines.extend(widgets.into_iter().map(Line::Widget));
        }
        self.lines = Rc::new(lines);
    }

    fn is_open(&self, path: &str) -> bool {
        self.folders.get(path).copied().unwrap_or_else(|| folders::open_at_first(path))
    }

    /// Whether there are folders at all: a small scene is a plain list.
    fn has_folders(&self) -> bool {
        self.sorted.iter().any(|s| matches!(s, Sorted::Folder { .. }))
    }

    fn any_open(&self) -> bool {
        self.lines.iter().any(|l| matches!(l, Line::Folder { open: true, .. }))
    }

    /// Opens or closes every folder.
    fn set_all(&mut self, open: bool) {
        let paths = self.sorted.iter().filter_map(|s| match s {
            Sorted::Folder { path, .. } => Some((path.clone(), open)),
            Sorted::Thing { .. } => None,
        });
        self.folders = paths.collect();
        self.arrange();
    }

    /// Opens the folders above an object and scrolls to it.
    fn reveal(&mut self, id: StableId) {
        let Some(at) = self.rows.iter().position(|r| r.id == id) else { return };
        let (mut depth, mut opened) = (self.rows[at].depth, false);
        for row in self.rows[..at].iter().rev() {
            if row.depth < depth {
                depth = row.depth;
                opened |= self.folded.remove(&row.id);
            }
        }
        // The folders it lies in: each last one above it that is less deep.
        let here = |s: &Sorted| matches!(s, Sorted::Thing { at: a, .. } if *a == at);
        if let Some(place) = self.sorted.iter().position(here) {
            let mut above = u32::MAX;
            for line in self.sorted[..place].iter().rev() {
                if let Sorted::Folder { path, depth, .. } = line
                    && *depth < above
                    && matches!(&self.sorted[place], Sorted::Thing { deeper, .. } if depth < deeper)
                {
                    above = *depth;
                    if !self
                        .folders
                        .get(path)
                        .copied()
                        .unwrap_or_else(|| folders::open_at_first(path))
                    {
                        self.folders.insert(path.clone(), true);
                        opened = true;
                    }
                }
            }
        }
        if opened {
            self.arrange();
        }
        let here = |l: &Line| matches!(l, Line::Object { row, .. } if row.id == id);
        if let Some(ix) = self.lines.iter().position(here) {
            self.list.scroll_to_item(ix, ScrollStrategy::Center);
        }
    }
}

impl GamePane {
    /// The player has read the project; `again` when it was open already:
    /// the tree then stays until the new one comes.
    pub(super) fn scene_loaded(&mut self, again: bool, cx: &mut Context<Self>) {
        let game = self.game_root().map(|r| r.join("game.json"));
        let game = game.and_then(|p| std::fs::read_to_string(p).ok());
        let game: serde_json::Value =
            game.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        if again {
            self.reset_scene();
            self.ask_tree(cx);
            return;
        }
        let old = std::mem::take(&mut self.scene);
        self.scene.file = game["start_scene"].as_str().unwrap_or_default().to_string();
        self.scene.flat = game["dimension"] == "2d";
        self.scene.demo = old.demo;
        if self.scene.file == old.file {
            (self.scene.folders, self.scene.folded) = (old.folders, old.folded);
            (self.scene.query, self.scene.search) = (old.query, old.search);
        }
        self.ask_tree(cx);
    }

    /// Play, Step and Stop: the tree stays, what was selected does not.
    pub(super) fn reset_scene(&mut self) {
        self.scene.state = Default::default();
        self.scene.unused.clear();
        self.hud = Default::default();
        self.placing = None;
    }

    /// Asks for the tree when it is on screen.
    pub(super) fn ask_tree(&mut self, cx: &mut Context<Self>) {
        if self.showing(Side::Scene) && self.run == Run::Stopped && self.loaded {
            self.send(Command::SceneTree, cx);
        }
    }

    pub(super) fn tree_came(
        &mut self,
        rows: Vec<TreeRow>,
        widgets: Vec<WidgetRow>,
        cx: &mut Context<Self>,
    ) {
        (self.scene.rows, self.scene.widgets) = (rows, widgets);
        self.scene.arrange();
        if let Some(s) = self.tools.selected {
            self.scene.reveal(s.id);
        }
        if self.scene.has_folders() && self.scene.search.is_none() {
            self.make_search(cx);
        }
        self.scene_demo(cx);
        self.select_from_tree(cx);
        cx.notify();
    }

    fn make_search(&mut self, cx: &mut Context<Self>) {
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Search this scene", cx);
            input.set_max_lines(1, cx);
            input
        });
        cx.subscribe(&input, |this, input, event, cx| {
            if let TextInputEvent::Changed = event {
                this.scene.query = input.read(cx).text().to_string();
                this.scene.arrange();
                cx.notify();
            }
        })
        .detach();
        self.scene.search = Some(input);
    }

    /// The objects that stand on their own, not inside another.
    pub(super) fn top_objects(&self) -> impl Iterator<Item = StableId> + '_ {
        self.scene.rows.iter().filter(|r| r.depth == 0).map(|r| r.id)
    }

    pub(super) fn state_came(&mut self, state: EditorState, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.scene.state, state);
        if before.widget.as_ref().map(|w| &w.id) != self.scene.state.widget.as_ref().map(|w| &w.id)
        {
            self.hud_changed();
        }
        if before.widget != self.scene.state.widget && !self.hud.dragging() {
            self.inspect_selected(cx);
        }
        cx.notify();
    }

    /// What the inspector should show now.
    pub(super) fn inspect_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = self.tools.selected {
            self.inspect(Some(s.id), cx);
        } else if let Some(w) = &self.scene.state.widget {
            self.send(Command::HudInspect { id: w.id.clone() }, cx);
        } else {
            self.inspect(None, cx);
        }
    }

    pub(super) fn unused_came(&mut self, files: Vec<String>, cx: &mut Context<Self>) {
        self.scene.unused = files;
        cx.notify();
    }

    pub(super) fn select(
        &mut self,
        id: Option<StableId>,
        widget: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.run == Run::Stopped || (self.run == Run::Paused && id.is_none()) {
            self.tools.error = None;
            self.send(
                Command::SceneSelect { id, widget, ids: Vec::new(), mode: Default::default() },
                cx,
            );
        }
    }

    /// The object that can be copied and removed: not an instance's inner
    /// part, unless its prefab is open.
    pub(super) fn own_object(&self) -> Option<StableId> {
        let id = self.tools.selected.filter(|_| self.run == Run::Stopped)?.id;
        (split_id(id).is_some() == self.scene.state.scope.is_some()).then_some(id)
    }

    pub(super) fn duplicate(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.own_object() {
            self.tools.error = None;
            self.send(Command::SceneDuplicate { id }, cx);
        }
    }

    pub(super) fn delete(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.own_object() {
            self.tools.error = None;
            self.send(Command::SceneDelete { id }, cx);
        }
    }

    pub(super) fn scene_key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let m = e.keystroke.modifiers;
        if self.run != Run::Stopped || self.standalone || m.alt || m.shift {
            return false;
        }
        match (e.keystroke.key.as_str(), m.control || m.platform) {
            ("tab", false) if self.tools.selected.is_some() && !self.dragging() => {
                self.edit_model(cx)
            }
            ("d", true) => self.duplicate(cx),
            ("delete" | "backspace", false) => self.delete(cx),
            _ => return false,
        }
        true
    }

    pub(super) fn ask(&mut self, cx: &mut Context<Self>) {
        let name = self.inspector.name().unwrap_or_default().to_string();
        let selected = self.tools.selected.map(|s| (s.id, name.as_str()));
        let text = reference(&self.scene.file, &self.scene.state, selected);
        if !text.is_empty() {
            cx.emit(Ask(text));
        }
    }

    pub(super) fn prefab_step(&mut self, step: PrefabStep, cx: &mut Context<Self>) {
        self.tools.error = None;
        self.send(Command::ScenePrefab { step }, cx);
        self.ask_tree(cx);
    }

    /// True (with the reason shown) while a prefab is open.
    pub(super) fn prefab_blocks_play(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.scene.state.scope.is_some();
        if open {
            self.tools.error = Some("Save or cancel the prefab before playing.".into());
            cx.notify();
        }
        open
    }

    // ------------------------------------------------------------ looks

    /// Buttons for the selected thing, at the end of the strip.
    pub(super) fn actions(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let mut row = div().flex().flex_none().items_center().gap(px(2.));
        if self.own_object().is_some() {
            row = row
                .child(
                    button("scene-duplicate", Icon::Copy, false, theme)
                        .tooltip(bhippi_ui::kit::tooltip("Duplicate (Ctrl+D)"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            window.focus(&this.focus);
                            this.duplicate(cx);
                        })),
                )
                .child(
                    button("scene-delete", Icon::Trash, false, theme)
                        .tooltip(bhippi_ui::kit::tooltip("Delete (Del)"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            window.focus(&this.focus);
                            this.delete(cx);
                        })),
                );
        }
        let state = &self.scene.state;
        if let (Some(prefab), None, Some(s)) = (&state.prefab, &state.scope, self.tools.selected) {
            let tip = format!("Edit the prefab {} for every instance", short(prefab));
            row = row.child(
                button("scene-prefab", Icon::Tiles, false, theme)
                    .tooltip(bhippi_ui::kit::tooltip(tip))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        window.focus(&this.focus);
                        this.prefab_step(PrefabStep::Open { id: s.id }, cx);
                    })),
            );
        }
        row.child(
            button("scene-ask", Icon::Message, false, theme)
                .tooltip(bhippi_ui::kit::tooltip("Ask about this (writes it into the message box)"))
                .on_click(cx.listener(|this, _, _, cx| this.ask(cx))),
        )
    }

    /// Under the inspector's title: where its changes go.
    pub(super) fn origin_note(&self, theme: &Theme) -> Option<gpui::Div> {
        let state = &self.scene.state;
        let prefab = state.prefab.as_deref().filter(|_| self.tools.selected.is_some())?;
        let text = if state.scope.is_some() {
            format!("Changes go to every {}", short(prefab))
        } else {
            format!("From {}. Changes stay on this one", short(prefab))
        };
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(SPACE_SM))
                .px(px(SPACE_MD))
                .pb(px(SPACE_SM))
                .text_size(px(TEXT_META))
                .text_color(theme.text_muted)
                .child(icon(Icon::Tiles).size(px(13.)).text_color(theme.accent))
                .child(div().flex_1().min_w_0().child(text)),
        )
    }

    /// Cards under the history buttons: the open prefab, and an asset that
    /// nothing uses any more.
    pub(super) fn notices(&self, theme: &Theme, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let mut out = Vec::new();
        let notice = |glyph, title: String, text: String| {
            own_presses(
                card(theme)
                    .max_w(px(280.))
                    .flex()
                    .items_center()
                    .gap(px(SPACE_SM))
                    .pl(px(SPACE_MD))
                    .pr(px(SPACE_XS))
                    .py(px(SPACE_XS))
                    .text_size(px(TEXT_META))
                    .child(icon(glyph).size(px(14.)).flex_none().text_color(theme.accent))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().text_color(theme.text).child(title))
                            .child(div().text_color(theme.text_muted).child(text)),
                    )
                    .child(divider(theme)),
            )
        };
        if let Some(scope) = &self.scene.state.scope {
            let count = match scope.instances {
                1 => "1 instance".to_string(),
                n => format!("{n} instances"),
            };
            let changed = if scope.changed { "not saved yet" } else { "no changes" };
            out.push(
                notice(
                    Icon::Tiles,
                    format!("Prefab {}", short(&scope.path)),
                    format!("{count} · {changed}"),
                )
                .child(
                    button("prefab-save", Icon::Check, scope.changed, theme)
                        .tooltip(bhippi_ui::kit::tooltip("Save for every instance"))
                        .on_click(
                            cx.listener(|this, _, _, cx| this.prefab_step(PrefabStep::Apply, cx)),
                        ),
                )
                .child(
                    button("prefab-cancel", Icon::Close, false, theme)
                        .tooltip(bhippi_ui::kit::tooltip("Cancel: nothing is saved"))
                        .on_click(
                            cx.listener(|this, _, _, cx| this.prefab_step(PrefabStep::Cancel, cx)),
                        ),
                )
                .into_any_element(),
            );
        }
        if let Some(first) = self.scene.unused.first() {
            let title = match self.scene.unused.len() {
                1 => short(first).to_string(),
                n => format!("{} and {} more", short(first), n - 1),
            };
            out.push(
                notice(Icon::File, title, "Nothing uses it now".into())
                    .child(
                        button("unused-remove", Icon::Trash, false, theme)
                            .tooltip(bhippi_ui::kit::tooltip(
                                "Remove it from the project (can be undone)",
                            ))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let files = std::mem::take(&mut this.scene.unused);
                                this.send(Command::RemoveUnused { files }, cx);
                            })),
                    )
                    .child(
                        button("unused-keep", Icon::Close, false, theme)
                            .tooltip(bhippi_ui::kit::tooltip("Keep the file"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.scene.unused.clear();
                                cx.notify();
                            })),
                    )
                    .into_any_element(),
            );
        }
        out
    }

    /// How tall the tree is with everything on screen.
    pub(super) fn tree_height(&self) -> f32 {
        // With the panel's header, and the space around the rows.
        let search = if self.scene.search.is_some() { 36. } else { 0. };
        self.scene.lines.len().max(2) as f32 * ROW + 2. * SPACE_XS + 48. + search
    }

    /// Opens or closes every folder at once.
    pub(super) fn folds_button(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if !self.scene.has_folders() {
            return None;
        }
        let open = self.scene.any_open();
        let (glyph, says) = if open {
            (Icon::CollapseEdge, "Close all folders")
        } else {
            (Icon::Expand, "Open all folders")
        };
        let press = cx.listener(move |this, _, _, cx| {
            this.scene.set_all(!open);
            cx.notify();
        });
        let b = button("game-folds", glyph, false, theme).tooltip(bhippi_ui::kit::tooltip(says));
        Some(b.on_click(press).into_any_element())
    }

    pub(super) fn scene_body(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let search = self.scene.search.clone().map(|input| {
            div()
                .flex_none()
                .h(px(28.))
                .mx(px(SPACE_SM))
                .mt(px(SPACE_SM))
                .px(px(SPACE_SM))
                .flex()
                .items_center()
                .gap(px(SPACE_XS))
                .rounded(px(6.))
                .border_1()
                .border_color(theme.border)
                .child(icon(Icon::Search).size(px(13.)).text_color(theme.text_muted))
                .child(div().flex_1().min_w_0().text_size(px(TEXT_UI)).child(input))
        });
        let lines = self.scene.lines.clone();
        if lines.is_empty() {
            let looking = !self.scene.query.trim().is_empty();
            return div()
                .flex()
                .flex_col()
                .children(search)
                .child(
                    div()
                        .p(px(SPACE_MD))
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_muted)
                        .child(match self.frame {
                            _ if looking => "Nothing in this scene has that name.",
                            Some(_) => "The scene is empty. Drag a model in from the Library.",
                            None => "Loading…",
                        }),
                )
                .into_any_element();
        }
        let running = self.run != Run::Stopped;
        let list = uniform_list(
            "scene-tree",
            lines.len(),
            cx.processor(move |this, range: std::ops::Range<usize>, window, cx| {
                let theme = active_theme(window, cx);
                range.map(|ix| this.line(ix, &lines[ix], running, &theme, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(self.scene.list.clone())
        .size_full()
        .py(px(SPACE_XS));
        let handle = self.scene.list.0.borrow().base_handle.clone();
        let vertical = bhippi_ui::scrollbar::Axis::Vertical;
        let bar = bhippi_ui::scrollbar::for_handle(
            "scene-tree-bar",
            vertical,
            &handle,
            theme,
            window,
            cx,
        );
        let list = div().relative().flex_1().min_h_0().child(list).children(bar);
        let all = div().flex_1().min_h_0().flex().flex_col();
        all.children(search).child(list).into_any_element()
    }

    fn line(
        &self,
        ix: usize,
        line: &Line,
        running: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let row = |glyph: Icon, name: String, depth: u32, on: bool, dim: bool| {
            let hover = theme.bg_hover;
            div()
                .id(("scene-row", ix))
                .w_full()
                .h(px(ROW))
                .flex()
                .items_center()
                .gap(px(SPACE_XS))
                .pl(px(SPACE_SM + 14. * depth as f32))
                .pr(px(16.))
                .cursor_pointer()
                .when(on, |d| d.bg(theme.bg_active))
                .hover(move |s| s.bg(hover))
                .text_size(px(TEXT_UI))
                .text_color(if dim { theme.text_muted } else { theme.text })
                .child(div().w(px(14.)).flex_none())
                .child(icon(glyph).size(px(13.)).flex_none().text_color(if on {
                    theme.accent
                } else {
                    theme.text_muted
                }))
                .child(div().flex_1().min_w_0().truncate().child(name))
        };
        match line {
            Line::Head(title) => div()
                .h(px(ROW))
                .px(px(SPACE_MD))
                .flex()
                .items_center()
                .text_size(px(TEXT_META))
                .text_color(theme.text_faint)
                .child(*title)
                .into_any_element(),
            Line::Folder { path, name, depth, count, open } => {
                let (path, open) = (path.clone(), *open);
                let glyph = match folders::glyph(&path) {
                    Icon::Folder if open => Icon::FolderOpen,
                    glyph => glyph,
                };
                let fold = if open { Icon::ChevronDown } else { Icon::ChevronRight };
                row(glyph, name.clone(), *depth, false, false)
                    .relative()
                    .child(
                        div()
                            .absolute()
                            .left(px(SPACE_SM + 14. * *depth as f32 + 1.))
                            .child(icon(fold).size(px(12.)).text_color(theme.text_muted)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_faint)
                            .child(count.to_string()),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.scene.folders.insert(path.clone(), !open);
                        this.scene.arrange();
                        cx.notify();
                    }))
                    .into_any_element()
            }
            Line::Widget(w) => {
                let on = self.scene.state.widget.as_ref().is_some_and(|s| s.id == w.id);
                let id = w.id.clone();
                row(widget_glyph(w.kind), w.id.clone(), w.depth, on, false)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        window.focus(&this.focus);
                        this.select(None, Some(id.clone()), cx);
                    }))
                    .into_any_element()
            }
            Line::Object { row: r, parent } => {
                let on = self.tools.selected.is_some_and(|s| s.id == r.id);
                let (id, folded) = (r.id, self.scene.folded.contains(&r.id));
                row(glyph_of(&r.kind), r.name.clone(), r.depth, on, r.inherited || running)
                    .when(*parent, |d| {
                        let left = SPACE_SM + 14. * r.depth as f32 - 3.;
                        d.relative().child(
                            div()
                                .id(SharedString::from(format!("fold-{}", id.0)))
                                .absolute()
                                .left(px(left))
                                .top(px(3.))
                                .size(px(20.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    icon(if folded {
                                        Icon::ChevronRight
                                    } else {
                                        Icon::ChevronDown
                                    })
                                    .size(px(12.))
                                    .text_color(theme.text_muted),
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    if !this.scene.folded.remove(&id) {
                                        this.scene.folded.insert(id);
                                    }
                                    this.scene.arrange();
                                    cx.notify();
                                })),
                        )
                    })
                    .when_some(r.prefab.as_deref(), |d, prefab| {
                        d.child(
                            icon(Icon::Tiles).size(px(12.)).flex_none().text_color(theme.accent),
                        )
                        .tooltip(bhippi_ui::kit::tooltip(format!("Made from {prefab}")))
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        window.focus(&this.focus);
                        this.select(Some(id), None, cx);
                    }))
                    .into_any_element()
            }
        }
    }

    // ------------------------------------------------------------ smoke

    /// `pane-game-tree|hud|hud-text|prefab`: the tree open with something
    /// selected, as a click would.
    pub(super) fn demo_scene(&mut self, what: &'static str, cx: &mut Context<Self>) {
        self.scene.demo = Some(what);
        self.side = Some(Side::Scene);
        self.ask_tree(cx);
        cx.notify();
    }

    fn scene_demo(&mut self, cx: &mut Context<Self>) {
        let Some(what) = self.scene.demo.take() else { return };
        match what {
            "hud" | "hud-text" => {
                self.select(None, Some("score".into()), cx);
                self.hud.demo(what == "hud-text");
                self.side = None;
            }
            "prefab" => {
                let lamp = self.scene.rows.iter().find(|r| r.prefab.is_some()).map(|r| r.id);
                if let Some(id) = lamp {
                    self.select(Some(id), None, cx);
                    self.prefab_step(PrefabStep::Open { id }, cx);
                }
            }
            _ => {
                let cube = self.scene.rows.iter().find(|r| r.name == "cube").map(|r| r.id);
                self.select(cube, None, cx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bhippi_engine::files::prefab::child_id;

    fn row(id: u64, depth: u32) -> TreeRow {
        let name = format!("o{id}");
        TreeRow {
            id: StableId(id),
            depth,
            name,
            kind: String::new(),
            prefab: None,
            inherited: false,
        }
    }

    #[test]
    fn folded_objects_hide_what_is_below_until_it_is_selected() {
        let mut s = Scene {
            rows: vec![row(1, 0), row(2, 1), row(3, 2), row(4, 1), row(5, 0)],
            ..Default::default()
        };
        let shown = |s: &Scene| -> Vec<u64> {
            let id = |l: &Line| match l {
                Line::Object { row, .. } => row.id.0,
                _ => 0,
            };
            s.lines.iter().map(id).collect()
        };
        s.folded.extend([StableId(1), StableId(2)]);
        s.arrange();
        assert_eq!(shown(&s), [1, 5]);
        s.reveal(StableId(3));
        assert_eq!(shown(&s), [1, 2, 3, 4, 5]);
        s.folded.insert(StableId(2));
        s.arrange();
        assert_eq!(shown(&s), [1, 2, 4, 5]);
    }

    #[test]
    fn a_thing_picked_in_the_view_opens_its_folders_only() {
        let mut rows: Vec<TreeRow> = (0..40).map(|i| row(i, 0)).collect();
        for (i, r) in rows.iter_mut().enumerate() {
            r.name = if i % 2 == 0 { format!("grass-{i}") } else { format!("bush-{i}") };
        }
        let mut s = Scene { rows, ..Default::default() };
        s.arrange();
        assert!(s.has_folders());
        assert_eq!(s.lines.len(), 2, "World and Plants, closed");
        s.reveal(StableId(6));
        let shown = |s: &Scene, id| {
            s.lines.iter().any(|l| matches!(l, Line::Object { row, .. } if row.id == StableId(id)))
        };
        assert!(shown(&s, 6) && !shown(&s, 7), "the bushes stay closed");
        s.query = "GRASS 1".into();
        s.arrange();
        let things = s.lines.iter().filter(|l| matches!(l, Line::Object { .. })).count();
        assert_eq!((things, s.lines.len()), (5, 5 + 3), "10 to 18, in open folders");
        s.query.clear();
        s.set_all(false);
        assert_eq!(s.lines.len(), 1);
        s.set_all(true);
        assert_eq!(s.lines.len(), 40 + 4);
    }

    #[test]
    fn a_question_names_the_file_and_the_id() {
        let scene = "scenes/main.scene.json";
        let mut state = EditorState::default();
        assert_eq!(reference(scene, &state, None), "");
        assert_eq!(
            reference(scene, &state, Some((StableId(4), "Cube"))),
            "scenes/main.scene.json, object \"Cube\" (ID 4): "
        );
        state.prefab = Some("prefabs/lamp.prefab.json".into());
        let bulb = child_id(7, 2).unwrap();
        assert_eq!(
            reference(scene, &state, Some((bulb, "Bulb"))),
            "prefabs/lamp.prefab.json, object \"Bulb\" (ID 2), in the instance with ID 7 of scenes/main.scene.json: "
        );
    }
}
