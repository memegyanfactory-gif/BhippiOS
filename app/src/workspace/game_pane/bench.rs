//! The pane with room to spare is an engine editor: a bar across the top,
//! the views in the middle, the scene's objects and the details of the
//! selected one at the right, and the content with the other panels along
//! the bottom. A small pane keeps only the picture and what floats on it.
use super::super::manip::Tool;
use super::super::splitter::{DOCK, Edge, Layout, OVER, RIGHT, SPLIT, grip};
use super::*;

/// From this size on the pane is laid out as an editor.
const ROOM: (f32, f32) = (980., 540.);
const BAR: f32 = 42.;
const TAB: f32 = 34.;
/// The right side when folded: two icons.
const STRIP: f32 = 36.;
/// The views never get smaller than this.
const VIEW: (f32, f32) = (420., 220.);
const RIGHT_EDGE: Edge = Edge("edge-right");
const DOCK_EDGE: Edge = Edge("edge-dock");
const SPLIT_EDGE: Edge = Edge("edge-split");

/// Which parts are open, as the user left them.
#[derive(Default)]
pub(super) struct Bench {
    /// The whole pane's width and height.
    pub(super) room: Rc<Cell<(f32, f32)>>,
    pub(super) layout: Layout,
    /// Only the views: every panel steps aside (F11).
    view_only: bool,
    saving: Option<gpui::Task<()>>,
    /// It was laid out so last time.
    was: bool,
    /// Filling the window.
    pub(super) full: bool,
}

const DOCKS: [(Option<Side>, Icon, &str); 5] = [
    (None, Icon::FolderOpen, "Content"),
    (Some(Side::Library), Icon::AssetShelf, "Library"),
    (Some(Side::Console), Icon::Terminal, "Console"),
    (Some(Side::Plan), Icon::ListTodo, "Plan"),
    (Some(Side::Stats), Icon::Gauge, "Stats"),
];

fn fits((w, h): (f32, f32)) -> bool {
    w >= ROOM.0 && h >= ROOM.1
}

impl GamePane {
    pub(super) fn bench(&self) -> bool {
        fits(self.bench.room.get()) && !self.standalone
    }

    /// A panel is on screen.
    pub(super) fn showing(&self, side: Side) -> bool {
        if self.bench() {
            match side {
                Side::Scene => self.right_open() && self.bench.layout.scene_open,
                Side::Inspector => self.right_open() && self.bench.layout.details_open,
                other => self.dock_open() && self.side == Some(other),
            }
        } else {
            self.side == Some(side)
        }
    }

    /// Filling the window, or beside the chats again.
    pub(in crate::workspace) fn set_full(&mut self, full: bool, cx: &mut Context<Self>) {
        self.bench.full = full;
        self.fill_view(full, cx);
        cx.notify();
    }

    /// Keeps the pane's size, and lays it out again when that decides how.
    pub(super) fn measure(&self, view: gpui::EntityId) -> impl IntoElement + use<> {
        let room = self.bench.room.clone();
        canvas(
            move |b, window, _| {
                let now = (f32::from(b.size.width), f32::from(b.size.height));
                let before = room.replace(now);
                let wide = |w: f32| (w >= CONTENT_ROOM, w >= CONTENT_ROOM - 120.);
                if fits(before) != fits(now) || wide(before.0) != wide(now.0) {
                    window.on_next_frame(move |_, cx| cx.notify(view));
                }
            },
            |_, _, _, _| (),
        )
        .absolute()
        .inset_0()
    }

    /// The editor opened or closed: its panels get their values.
    pub(super) fn bench_changed(&mut self, cx: &mut Context<Self>) {
        let now = self.bench();
        if now == self.bench.was {
            return;
        }
        self.bench.was = now;
        if matches!(self.side, Some(Side::Scene | Side::Inspector)) {
            self.side = None;
        }
        self.inspector_refresh();
        self.ask_tree(cx);
    }

    fn right_open(&self) -> bool {
        self.bench.layout.right_open && !self.bench.view_only
    }

    fn dock_open(&self) -> bool {
        self.bench.layout.dock_open && !self.bench.view_only
    }

    /// The layout changed: it is kept a moment after the last change.
    pub(super) fn layout_changed(&mut self, cx: &mut Context<Self>) {
        self.bench.saving = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let _ = this.update(cx, |this, cx| {
                this.bench.saving = None;
                cx.emit(KeepLayout(this.bench.layout.text()));
            });
        }));
        cx.notify();
    }

    /// The sizes the user left, from before.
    pub(in crate::workspace) fn set_layout(&mut self, text: &str) {
        self.bench.layout = Layout::read(text);
    }

    /// Only the views, or the panels back as they were.
    pub(super) fn toggle_view_only(&mut self, cx: &mut Context<Self>) {
        self.bench.view_only ^= true;
        self.panels_shown(cx);
    }

    /// Panels that came on screen get their values.
    fn panels_shown(&mut self, cx: &mut Context<Self>) {
        self.inspector_refresh();
        self.ask_tree(cx);
        self.layout_changed(cx);
    }

    fn change_layout(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Layout)) {
        let (right, dock) = (self.right_open(), self.dock_open());
        // Opening one of them ends showing only the views.
        if std::mem::take(&mut self.bench.view_only) {
            self.bench.layout.right_open = right;
            self.bench.layout.dock_open = dock;
        }
        change(&mut self.bench.layout);
        self.panels_shown(cx);
    }

    fn edge_moved(&mut self, e: &gpui::DragMoveEvent<Edge>, cx: &mut Context<Self>) {
        let b = e.bounds;
        let (x, y) = (f32::from(e.event.position.x), f32::from(e.event.position.y));
        let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
        let l = &mut self.bench.layout;
        let before = (l.right, l.right_open, l.dock, l.dock_open, l.split);
        match *e.drag(cx) {
            RIGHT_EDGE => {
                let to = RIGHT.drag(f32::from(b.right()) - x, w - VIEW.0);
                l.right_open = to.is_some();
                l.right = to.unwrap_or(l.right);
            }
            DOCK_EDGE => {
                let to = DOCK.drag(f32::from(b.bottom()) - y, h - VIEW.1);
                l.dock_open = to.is_some();
                l.dock = to.unwrap_or(l.dock);
            }
            SPLIT_EDGE => l.split = SPLIT.fit((y - f32::from(b.top())) / h.max(1.), 1.),
            _ => return,
        }
        let l = &self.bench.layout;
        if before != (l.right, l.right_open, l.dock, l.dock_open, l.split) {
            self.layout_changed(cx);
        }
    }

    pub(super) fn bench_view(
        &mut self,
        stage: gpui::AnyElement,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let (w, h) = self.bench.room.get();
        let right = RIGHT.fit(self.bench.layout.right, w - VIEW.0);
        let dock = DOCK.fit(self.bench.layout.dock, h - BAR - VIEW.1);
        let mut middle = div().flex_1().min_w_0().h_full().flex().flex_col().child(stage);
        if !self.bench.view_only {
            middle = middle.child(self.dock(dock, theme, window, cx));
        }
        let mut row = div()
            .id("bench")
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .on_drag_move(cx.listener(|this, e: &gpui::DragMoveEvent<Edge>, _, cx| {
                if *e.drag(cx) != SPLIT_EDGE {
                    this.edge_moved(e, cx);
                }
            }))
            .child(middle);
        if !self.bench.view_only && self.run != Run::Playing {
            row = row.child(if self.bench.layout.right_open {
                self.right_side(right, theme, window, cx)
            } else {
                self.right_strip(theme, cx).into_any_element()
            });
        }
        div().size_full().flex().flex_col().child(self.top_bar(theme, cx)).child(row)
    }

    /// Scene over details. Each folds to its title, and the edge between
    /// them moves.
    fn right_side(
        &self,
        width: f32,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let l = &self.bench.layout;
        let (scene_open, details_open, split) = (l.scene_open, l.details_open, l.split);
        let title = |scene: bool, glyph, text: &'static str, open: bool, cx: &mut Context<Self>| {
            let hover = theme.bg_hover;
            div()
                .id(text)
                .flex_none()
                .h(px(TAB))
                .pl(px(SPACE_SM))
                .pr(px(SPACE_XS))
                .flex()
                .items_center()
                .gap(px(SPACE_SM))
                .border_b_1()
                .border_color(theme.border)
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .text_size(px(TEXT_UI))
                .text_color(theme.text)
                .child(
                    icon(if open { Icon::ChevronDown } else { Icon::ChevronRight })
                        .size(px(12.))
                        .text_color(theme.text_muted),
                )
                .child(icon(glyph).size(px(15.)).text_color(theme.text_muted))
                .child(div().flex_1().child(text))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.change_layout(cx, |l| {
                        let open = if scene { &mut l.scene_open } else { &mut l.details_open };
                        *open ^= true;
                    });
                }))
        };
        let fold = button("right-fold", Icon::ChevronsRight, false, theme)
            .size(px(24.))
            .tooltip(bhippi_ui::kit::tooltip("Fold this side away"))
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.change_layout(cx, |l| l.right_open = false);
            }));
        let scene = div()
            .w_full()
            .flex()
            .flex_col()
            .child(title(true, Icon::SceneTree, "Scene", scene_open, cx).child(fold));
        let scene = match (scene_open, details_open) {
            (true, true) => scene.h(gpui::relative(split)).flex_none(),
            (true, false) => scene.flex_1().min_h_0(),
            (false, _) => scene.flex_none(),
        };
        let scene = scene.when(scene_open, |d| d.child(self.scene_body(theme, window, cx)));
        let details = div()
            .relative()
            .w_full()
            .flex()
            .flex_col()
            .when(scene_open, |d| d.border_t_1().border_color(theme.border))
            .child(title(false, Icon::InspectFields, "Details", details_open, cx));
        let details = if details_open {
            details.flex_1().min_h_0().child(self.inspector_body(theme, window, cx))
        } else {
            details.flex_none()
        };
        let details = details.when(scene_open && details_open, |d| {
            d.child(grip(SPLIT_EDGE, false, theme).top(px(OVER)).on_click(cx.listener(
                |this, e: &gpui::ClickEvent, _, cx| {
                    if e.click_count() >= 2 {
                        this.change_layout(cx, |l| l.split = SPLIT.usual);
                    }
                },
            )))
        });
        div()
            .id("bench-right")
            .relative()
            .flex_none()
            .w(px(width))
            .h_full()
            .flex()
            .flex_col()
            .bg(theme.bg_raised)
            .border_l_1()
            .border_color(theme.border)
            .on_drag_move(cx.listener(|this, e: &gpui::DragMoveEvent<Edge>, _, cx| {
                if *e.drag(cx) == SPLIT_EDGE {
                    this.edge_moved(e, cx);
                }
            }))
            .child(scene)
            .child(details)
            .child(grip(RIGHT_EDGE, true, theme).left(px(OVER)).on_click(cx.listener(
                |this, e: &gpui::ClickEvent, _, cx| {
                    if e.click_count() >= 2 {
                        this.change_layout(cx, |l| l.right = RIGHT.usual);
                    }
                },
            )))
            .into_any_element()
    }

    /// The right side folded: its two parts as icons that open it.
    fn right_strip(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let open = |id: &'static str, glyph, tip: &'static str, scene: bool| {
            button(id, glyph, false, theme)
                .size(px(28.))
                .tooltip(bhippi_ui::kit::tooltip(tip))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.change_layout(cx, |l| {
                        l.right_open = true;
                        if scene { l.scene_open = true } else { l.details_open = true }
                    });
                }))
        };
        div()
            .relative()
            .flex_none()
            .w(px(STRIP))
            .h_full()
            .pt(px(3.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(2.))
            .bg(theme.bg_raised)
            .border_l_1()
            .border_color(theme.border)
            .child(open("strip-scene", Icon::SceneTree, "Open the scene tree", true))
            .child(open("strip-details", Icon::InspectFields, "Open the details", false))
            .child(grip(RIGHT_EDGE, true, theme).left(px(OVER)))
    }

    /// The row of tabs, with the chosen panel under it while it is open.
    fn dock(
        &self,
        height: f32,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let unfolded = self.bench.layout.dock_open;
        let open = self.side.filter(|s| !matches!(s, Side::Scene | Side::Inspector));
        let mut tabs = div()
            .flex_none()
            .h(px(TAB))
            .px(px(SPACE_XS))
            .flex()
            .items_center()
            .gap(px(2.))
            .when(unfolded, |d| d.border_b_1().border_color(theme.border));
        for (side, glyph, label) in DOCKS {
            let on = unfolded && side == open;
            let hover = theme.bg_hover;
            tabs = tabs.child(
                div()
                    .id(label)
                    .h(px(26.))
                    .px(px(SPACE_MD))
                    .flex()
                    .items_center()
                    .gap(px(SPACE_XS))
                    .rounded(px(RADIUS_SM))
                    .cursor_pointer()
                    .when(on, |d| d.bg(theme.bg_active))
                    .hover(move |s| s.bg(hover))
                    .text_size(px(TEXT_UI))
                    .text_color(if on { theme.text } else { theme.text_muted })
                    .child(icon(glyph).size(px(14.)).text_color(if on {
                        theme.accent
                    } else {
                        theme.text_muted
                    }))
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if on {
                            this.change_layout(cx, |l| l.dock_open = false);
                        } else {
                            this.open_dock(side, cx);
                        }
                    })),
            );
        }
        tabs = tabs.child(div().flex_1()).child(
            button(
                "dock-fold",
                if unfolded { Icon::ChevronDown } else { Icon::ChevronUp },
                false,
                theme,
            )
            .size(px(26.))
            .tooltip(bhippi_ui::kit::tooltip(if unfolded { "Fold this away" } else { "Open" }))
            .on_click(cx.listener(|this, _, _, cx| {
                this.change_layout(cx, |l| l.dock_open ^= true);
            })),
        );
        let edge = grip(DOCK_EDGE, false, theme).top(px(OVER)).on_click(cx.listener(
            |this, e: &gpui::ClickEvent, _, cx| {
                if e.click_count() >= 2 {
                    this.change_layout(cx, |l| (l.dock, l.dock_open) = (DOCK.usual, true));
                }
            },
        ));
        let frame = div()
            .relative()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .bg(theme.bg_raised)
            .border_t_1()
            .border_color(theme.border)
            .child(tabs);
        if !unfolded {
            return frame.child(edge);
        }
        let body = match open {
            Some(side) => self.side_body(side, theme, window, cx),
            None => div().size_full().children(self.content.clone()).into_any_element(),
        };
        frame
            .h(px(height))
            .child(div().flex_1().min_h_0().flex().flex_col().child(body))
            .child(edge)
    }

    pub(super) fn open_dock(&mut self, side: Option<Side>, cx: &mut Context<Self>) {
        self.change_layout(cx, |l| l.dock_open = true);
        if self.side != side {
            self.side = None;
            match side {
                Some(side) => self.toggle_panel(side, cx),
                None => self.library = None,
            }
        }
        cx.notify();
    }

    fn top_bar(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let level = self.scene.file.rsplit('/').next().unwrap_or_default();
        let level = level.trim_end_matches(".scene.json").to_string();
        let flip = |id: &'static str, glyph, on: bool, tip: &'static str| {
            button(id, glyph, on, theme).tooltip(bhippi_ui::kit::tooltip(tip))
        };
        let left = div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(2.))
            .child(
                flip("bar-dock", Icon::PanelBottom, self.dock_open(), "Content and other panels")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.change_layout(cx, |l| l.dock_open ^= true);
                    })),
            )
            .child(
                flip("bar-right", Icon::PanelRight, self.right_open(), "Scene and details")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.change_layout(cx, |l| l.right_open ^= true);
                    })),
            )
            .child(
                flip(
                    "bar-view-only",
                    Icon::FocusView,
                    self.bench.view_only,
                    if self.bench.view_only {
                        "Bring the panels back (F11)"
                    } else {
                        "Only the 3D view (F11)"
                    },
                )
                .on_click(cx.listener(|this, _, _, cx| this.toggle_view_only(cx))),
            )
            .child(divider(theme))
            .child(self.history_buttons(theme, cx))
            .child(divider(theme))
            .child(
                div()
                    .min_w_0()
                    .pl(px(SPACE_XS))
                    .flex()
                    .items_center()
                    .gap(px(SPACE_SM))
                    .text_size(px(TEXT_UI))
                    .child(
                        div().min_w_0().truncate().text_color(theme.text).child(self.name.clone()),
                    )
                    .when(!level.is_empty(), |d| {
                        d.child(
                            div()
                                .flex_none()
                                .flex()
                                .items_center()
                                .gap(px(SPACE_XS))
                                .text_size(px(TEXT_META))
                                .text_color(theme.text_muted)
                                .child(
                                    icon(Icon::SceneTree)
                                        .size(px(12.))
                                        .text_color(theme.text_muted),
                                )
                                .child(level),
                        )
                    }),
            );
        let mut right = div().flex_1().flex().items_center().justify_end().gap(px(2.));
        if self.run == Run::Stopped {
            right = right
                .child(self.view_tools(theme, cx))
                .child(divider(theme))
                .children(self.make_buttons(theme, cx));
            right = right.child(divider(theme));
        }
        right = right
            .child(self.device_button(theme, cx))
            .child(self.more_button(theme, cx))
            .child(self.full_button(theme, cx));
        div()
            .flex_none()
            .h(px(BAR))
            .w_full()
            .px(px(SPACE_SM))
            .flex()
            .items_center()
            .gap(px(SPACE_SM))
            .bg(theme.bg_raised)
            .border_b_1()
            .border_color(theme.border)
            .child(left)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .px(px(SPACE_XS))
                    .rounded(px(CARD_RADIUS))
                    .bg(theme.bg)
                    .border_1()
                    .border_color(theme.border)
                    .children(self.run_buttons(theme, cx)),
            )
            .child(right)
    }

    pub(super) fn full_button(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let full = self.bench.full;
        button("game-full", if full { Icon::Shrink } else { Icon::Expand }, full, theme)
            .tooltip(bhippi_ui::kit::tooltip(if full {
                "Back beside the chats (Ctrl+Space)"
            } else {
                "Fill the window (Ctrl+Space)"
            }))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(FullScreen)))
    }

    /// Left of the picture: the tools, and over them undo where no bar has it.
    pub(super) fn left_column(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let (area, _) = self.area.get()?;
        let (width, height) = (f32::from(area.size.width), f32::from(area.size.height));
        let bench = self.bench();
        let edits = self.looking_around() || self.run == Run::Paused;
        if !edits {
            return None;
        }
        let top = if !bench && width < 450. { 56. } else { SPACE_SM };
        let mut column = div()
            .absolute()
            .left(px(SPACE_SM))
            .top(px(top))
            .flex()
            .flex_col()
            .items_start()
            .gap(px(SPACE_XS));
        if !bench && (self.tools.can_undo || self.tools.can_redo) {
            let row = card(theme).p(px(SPACE_XS)).child(self.history_buttons(theme, cx));
            column = column.child(own_presses(row));
        }
        let mut row = div().flex().items_start().gap(px(SPACE_XS));
        if self.looking_around() && height >= top + 340. {
            row = row.child(self.tool_box(theme, cx));
        }
        if !self.crowded() {
            let notes = self.messages(theme, cx);
            row = row.child(div().flex().flex_col().gap(px(SPACE_XS)).children(notes));
        }
        Some(column.child(row).into_any_element())
    }

    /// Under the picture's middle: a drag's numbers, and the selected object.
    pub(super) fn selection_bar(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if !self.looking_around() || self.tools.selected.is_none() {
            return None;
        }
        let (area, _) = self.area.get()?;
        // Over the view's name where both do not fit side by side.
        let mut low = if f32::from(area.size.width) < 700. { 38. } else { SPACE_SM };
        let mut left = 0.;
        let mut wide = f32::from(area.size.width);
        // With four views: inside the active one, clear of every view's name.
        if let Some(lens) = self.active_lens().filter(|_| self.views.quad) {
            let [x, y, w, h] = lens.rect;
            left = x - f32::from(area.origin.x);
            wide = w;
            low = f32::from(area.origin.y + area.size.height) - y - h + 38.;
        }
        let more = self.tools.others.len();
        let count = (more > 0).then(|| {
            card(theme)
                .px(px(SPACE_MD))
                .py(px(SPACE_XS))
                .text_size(px(TEXT_META))
                .flex()
                .gap(px(SPACE_XS))
                .child(div().text_color(theme.text_muted).child("Selected"))
                .child(div().text_color(theme.text).child(format!("{}", more + 1)))
        });
        let dragging = self.dragging();
        Some(
            div()
                .absolute()
                .bottom(px(low))
                .left(px(left))
                .w(px(wide))
                .px(px(SPACE_SM))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(SPACE_XS))
                .children(self.drag_values(theme))
                .children(count.filter(|_| !dragging))
                .children(self.strip(theme, cx).filter(|_| !dragging))
                .into_any_element(),
        )
    }

    /// The smoke run's engine editor.
    pub(super) fn demo_bench(&mut self, cx: &mut Context<Self>) {
        self.tools.tool = Tool::Move;
        cx.emit(FullScreen);
    }
}
