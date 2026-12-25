//! How the content browser looks: the path and tools on top, the tags, the
//! folder tree, the grid (or list), the right click menu and the foot.
use bhippi_ui::icons::icon;
use bhippi_ui::kit::{self, tooltip};
use bhippi_ui::theme::{RADIUS_SM, SPACE_MD, SPACE_XS, TEXT_META, TEXT_UI, Theme, active_theme};
use gpui::{
    AnyElement, ClickEvent, DragMoveEvent, MouseButton, MouseDownEvent, ObjectFit, Render,
    SharedString, Stateful, anchored, canvas, div, img, uniform_list,
};

use super::super::game_pane::{FileDrag, button, can_place};
use super::super::splitter::{Edge, OVER, grip};
use super::*;

const ROW: f32 = 24.;
const LINE: f32 = 28.;
const TREE_EDGE: Edge = Edge("edge-tree");
const SLIDER: f32 = 72.;

/// The tile slider's handle is dragged.
struct Sliding;

struct Nothing;

impl Render for Nothing {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

fn small(
    id: &'static str,
    glyph: Icon,
    on: bool,
    tip: &'static str,
    theme: &Theme,
) -> Stateful<gpui::Div> {
    button(id, glyph, on, theme).size(px(26.)).tooltip(tooltip(tip))
}

impl ContentPanel {
    /// The tree's switch, the history, the path, the search and how things
    /// are shown.
    fn top(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let width = self.width.get();
        let off = |b: Stateful<gpui::Div>, on: bool| if on { b } else { b.opacity(0.35) };
        let (back, forward) = (self.now > 0, self.now + 1 < self.been.len());
        let mut row = div()
            .flex_none()
            .h(px(38.))
            .px(px(SPACE_XS))
            .flex()
            .items_center()
            .gap(px(2.))
            // Too narrow for the tree: folders are entered in the grid.
            .when(width >= 420., |d| {
                d.child(
                    small(
                        "content-tree",
                        Icon::PanelRight,
                        self.tree_open,
                        "Show or hide the folders",
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.tree_open ^= true;
                        this.kept(cx);
                    })),
                )
            })
            .child(
                off(small("content-back", Icon::ArrowLeft, false, "Back (Alt+Left)", theme), back)
                    .on_click(cx.listener(|this, _, _, cx| this.travel(true, cx))),
            )
            .child(
                off(
                    small("content-forward", Icon::ArrowRight, false, "Forward (Alt+Right)", theme),
                    forward,
                )
                .on_click(cx.listener(|this, _, _, cx| this.travel(false, cx))),
            )
            .child(self.path(theme, cx));
        if width >= 420. {
            let room = if width < 620. { 130. } else { 190. };
            row = row.child(self.search_box(theme).w(px(room)).flex_none()).child(
                small("content-new-folder", Icon::FolderPlus, false, "New folder here", theme)
                    .on_click(cx.listener(|this, _, window, cx| this.start_folder(window, cx))),
            );
        }
        row = row.child(
            small(
                "content-list",
                if self.list { Icon::Grid } else { Icon::List },
                false,
                if self.list { "Show as tiles" } else { "Show as a list" },
                theme,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.list ^= true;
                this.kept(cx);
            })),
        );
        if width >= 620. && !self.list {
            row = row.child(self.slider(theme, cx));
        }
        let below = (width < 420.)
            .then(|| self.search_box(theme).mx(px(SPACE_SM)).mb(px(SPACE_SM)).flex_none());
        div().flex_none().flex().flex_col().child(row).children(below)
    }

    /// Where one is: every part can be clicked.
    fn path(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let mut row = div()
            .id("content-path")
            .flex_1()
            .min_w_0()
            .px(px(SPACE_XS))
            .flex()
            .items_center()
            .overflow_x_scroll()
            .text_size(px(TEXT_UI));
        let folder = self.folder();
        let parts = folder.match_indices('/').map(|(at, _)| &folder[..at]);
        let all = std::iter::once("").chain(parts).chain((!folder.is_empty()).then_some(folder));
        for (n, at) in all.enumerate() {
            let last = at == folder;
            let name =
                if at.is_empty() { "All content" } else { at.rsplit('/').next().unwrap_or(at) };
            let (to, hover) = (at.to_string(), theme.bg_hover);
            row = row
                .when(n > 0, |d| {
                    d.child(
                        icon(Icon::ChevronRight)
                            .size(px(12.))
                            .flex_none()
                            .text_color(theme.text_faint),
                    )
                })
                .child(
                    div()
                        .id(("content-part", n))
                        .flex_none()
                        .h(px(22.))
                        .px(px(5.))
                        .flex()
                        .items_center()
                        .rounded(px(RADIUS_SM))
                        .text_color(if last { theme.text } else { theme.text_muted })
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .child(name.to_string())
                        .on_click(cx.listener(move |this, _, _, cx| this.go(&to, cx))),
                );
        }
        row
    }

    fn search_box(&self, theme: &Theme) -> gpui::Div {
        div()
            .h(px(26.))
            .px(px(SPACE_SM))
            .flex()
            .items_center()
            .gap(px(SPACE_XS))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(theme.border)
            .bg(theme.bg)
            .child(icon(Icon::Search).size(px(13.)).flex_none().text_color(theme.text_muted))
            .child(div().flex_1().min_w_0().text_size(px(TEXT_UI)).child(self.search.clone()))
    }

    /// The size of the tiles.
    fn slider(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let at = (self.tile - TILE.least) / (TILE.most - TILE.least);
        let place = self.slider.clone();
        let set = |this: &mut Self, x: f32, cx: &mut Context<Self>| {
            let (left, width) = this.slider.get();
            let share = ((x - left) / width.max(1.)).clamp(0., 1.);
            this.resize_tiles((TILE.least + share * (TILE.most - TILE.least)).round(), cx);
        };
        div()
            .id("content-size")
            .relative()
            .flex_none()
            .w(px(SLIDER))
            .h(px(26.))
            .mx(px(SPACE_XS))
            .flex()
            .items_center()
            .cursor_pointer()
            .tooltip(tooltip("Size of the tiles (Ctrl+wheel)"))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    set(this, f32::from(e.position.x), cx);
                }),
            )
            .on_drag(Sliding, |_, _, _, cx| cx.new(|_| Nothing))
            .on_drag_move(cx.listener(move |this, e: &DragMoveEvent<Sliding>, _, cx| {
                set(this, f32::from(e.event.position.x), cx);
            }))
            .child(
                canvas(
                    move |b, _, _| place.set((f32::from(b.left()), f32::from(b.size.width))),
                    |_, _, _, _| (),
                )
                .absolute()
                .inset_0(),
            )
            .child(div().w_full().h(px(3.)).rounded_full().bg(theme.bg_active))
            .child(
                div()
                    .absolute()
                    .left(px(at * (SLIDER - 12.)))
                    .size(px(12.))
                    .rounded_full()
                    .bg(theme.text_muted),
            )
    }

    /// The filter tags: all kinds the game has, each with its number.
    fn tag_row(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let chip = |id: &'static str, on: bool, color: Hsla| {
            let hover = theme.bg_hover;
            div()
                .id(id)
                .flex_none()
                .h(px(22.))
                .px(px(SPACE_SM))
                .flex()
                .items_center()
                .gap(px(5.))
                .rounded_full()
                .border_1()
                .border_color(if on { color } else { theme.border.into() })
                .bg(if on { color.opacity(0.18) } else { gpui::transparent_black() })
                .text_size(px(TEXT_META))
                .text_color(if on { theme.text } else { theme.text_muted })
                .cursor_pointer()
                .when(!on, |d| d.hover(move |s| s.bg(hover)))
        };
        let mut row = div()
            .id("content-tags")
            .flex_none()
            .px(px(SPACE_SM))
            .pb(px(SPACE_SM))
            .flex()
            .items_center()
            .gap(px(SPACE_XS))
            .overflow_x_scroll()
            .child(
                chip("tag-all", self.tags.is_empty(), theme.accent.into())
                    .child("All")
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_tag(None, cx))),
            );
        for (kind, n) in self.counts.iter().copied() {
            let on = self.tags.contains(&kind);
            row = row.child(
                chip(kind.tag(), on, colour(kind))
                    .child(icon(glyph(kind)).size(px(12.)).text_color(colour(kind)))
                    .child(kind.tag())
                    .child(div().text_color(theme.text_faint).child(n.to_string()))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_tag(Some(kind), cx))),
            );
        }
        row
    }

    fn folder_tree(&self, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let mut list = div()
            .id("content-folders")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.tree_scroll)
            .p(px(SPACE_XS));
        for (n, (path, depth)) in self.tree_rows().into_iter().enumerate() {
            let on = path == self.folder();
            let has = !path.is_empty() && self.has_folders(&path);
            let open = self.open.contains(&path);
            let hover = theme.bg_hover;
            let name = match path.rsplit('/').next().unwrap_or_default() {
                "" => "All content".to_string(),
                name => name.to_string(),
            };
            let (to, flip, twice, at) = (path.clone(), path.clone(), path.clone(), path.clone());
            let arrow = div()
                .id(("content-arrow", n))
                .size(px(18.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(RADIUS_SM))
                .when(has, |d| {
                    let hover = theme.bg_active;
                    d.hover(move |s| s.bg(hover))
                        .child(
                            icon(if open { Icon::ChevronDown } else { Icon::ChevronRight })
                                .size(px(12.))
                                .text_color(theme.text_muted),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.fold(&flip, None, cx);
                        }))
                });
            let glyph = if open || (on && !has) { Icon::FolderOpen } else { Icon::Folder };
            let glyph = if path.is_empty() { Icon::Tiles } else { glyph };
            list = list.child(
                div()
                    .id(("content-folder", n))
                    .h(px(ROW))
                    .pl(px(14. * depth as f32))
                    .pr(px(SPACE_XS))
                    .flex()
                    .items_center()
                    .gap(px(3.))
                    .rounded(px(RADIUS_SM))
                    .cursor_pointer()
                    .when(on, |d| d.bg(theme.bg_active))
                    .when(!on, |d| d.hover(move |s| s.bg(hover)))
                    .text_size(px(TEXT_UI))
                    .text_color(if on { theme.text } else { theme.text_muted })
                    .child(arrow)
                    .child(icon(glyph).size(px(14.)).flex_none().text_color(if on {
                        theme.accent
                    } else {
                        theme.text_muted
                    }))
                    .child(div().pl(px(2.)).min_w_0().truncate().child(name))
                    .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                        window.focus(&this.focus);
                        if e.click_count() == 2 {
                            this.fold(&twice, None, cx);
                        } else {
                            this.go(&to, cx);
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                            this.go(&at, cx);
                            this.menu = Some((e.position, None));
                            cx.notify();
                        }),
                    ),
            );
        }
        let vertical = bhippi_ui::scrollbar::Axis::Vertical;
        let bar = bhippi_ui::scrollbar::for_handle(
            "content-tree-bar",
            vertical,
            &self.tree_scroll,
            theme,
            window,
            cx,
        );
        div()
            .relative()
            .flex_none()
            .w(px(self.tree_width()))
            .h_full()
            .border_r_1()
            .border_color(theme.border)
            .child(list)
            .children(bar)
            .child(grip(TREE_EDGE, true, theme).right(px(OVER)).on_click(cx.listener(
                |this, e: &ClickEvent, _, cx| {
                    if e.click_count() >= 2 {
                        this.tree = TREE.usual;
                        this.kept(cx);
                    }
                },
            )))
    }

    /// What the grid and the list share: choosing, opening, the menu.
    fn acts(
        &self,
        d: Stateful<gpui::Div>,
        n: usize,
        path: String,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let (open, menu) = (path.clone(), path.clone());
        let drag = FileDrag { root: self.root.clone(), path: path.clone() };
        d.cursor_pointer()
            .when(can_place(&path), |d| d.on_drag(drag, |drag, _, _, cx| cx.new(|_| drag.clone())))
            .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                cx.stop_propagation();
                window.focus(&this.focus);
                if e.click_count() == 2 {
                    this.open_path(&open, cx);
                } else if e.click_count() < 2 {
                    this.choose(n, e.modifiers(), cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.focus);
                    if !this.chosen.contains(&menu) {
                        this.choose(n, Modifiers::default(), cx);
                    }
                    this.menu = Some((e.position, Some(menu.clone())));
                    cx.notify();
                }),
            )
    }

    /// The name, or the box it is typed in.
    fn name_or_box(&self, path: &str, name: String, theme: &Theme) -> gpui::Div {
        match &self.edit {
            Some(Edit { what: Naming::Rename(p), input }) if p == path => div()
                .h(px(20.))
                .px(px(3.))
                .rounded(px(3.))
                .border_1()
                .border_color(theme.accent)
                .bg(theme.bg)
                .child(input.clone()),
            _ => div().truncate().child(name),
        }
    }

    fn tile(&self, n: usize, side: f32, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let Some(path) = self.path_at(n) else { return div().into_any_element() };
        let on = self.chosen.contains(&path);
        let folder = match &self.shown[n] {
            Entry::Folder(_, inside) => Some(*inside),
            Entry::Item(_) => None,
        };
        let item = self.item(&path);
        let kind = item.map(|i| i.kind);
        let color = kind.map_or(theme.text_muted.into(), colour);
        let name = item
            .map(|i| i.name.clone())
            .unwrap_or_else(|| path.rsplit('/').next().unwrap_or_default().to_string());
        let what = match (folder, kind) {
            (Some(1), _) => "1 thing".to_string(),
            (Some(n), _) => format!("{n} things"),
            (None, Some(kind)) => kind.one().to_string(),
            (None, None) => String::new(),
        };
        let picture = self.pictures.get(&path).and_then(|p| p.1.clone());
        let fit = if kind == Some(Kind::Sprite) { ObjectFit::Contain } else { ObjectFit::Cover };
        let face = div()
            .w_full()
            .h(px(side - 2.))
            .flex_none()
            .overflow_hidden()
            .rounded_t(px(RADIUS_SM))
            .flex()
            .items_center()
            .justify_center()
            .when(folder.is_none(), |d| d.bg(theme.bg))
            .child(match picture {
                Some(p) => img(p).size_full().object_fit(fit).into_any_element(),
                None => icon(kind.map_or(Icon::Folder, glyph))
                    .size(px(side * if folder.is_some() { 0.52 } else { 0.34 }))
                    .text_color(color.opacity(0.85))
                    .into_any_element(),
            });
        let face = face
            .relative()
            .when(kind == Some(Kind::Sound), |d| d.child(self.play_button(&path, theme, cx)));
        let hover = theme.bg_hover;
        let tile = div()
            .id(SharedString::from(path.clone()))
            .w(px(side))
            .h(px(side + FOOT))
            .flex_none()
            .flex()
            .flex_col()
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(if on {
                theme.accent.into()
            } else if folder.is_some() {
                gpui::transparent_black()
            } else {
                theme.border.into()
            })
            .when(on, |d| d.bg(theme.bg_active))
            .when(!on && folder.is_none(), |d| d.bg(theme.panel))
            .hover(move |s| s.bg(hover))
            .child(face)
            .when(folder.is_none(), |d| d.child(div().w_full().h(px(2.)).flex_none().bg(color)))
            .child(
                div()
                    .flex_1()
                    .w(px(side - 2.))
                    .px(px(6.))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .text_size(px(TEXT_META))
                    .line_height(px(16.))
                    .text_color(theme.text)
                    .child(self.name_or_box(&path, name, theme).w(px(side - 14.)))
                    .child(
                        div()
                            .w(px(side - 14.))
                            .truncate()
                            .text_size(px(10.))
                            .line_height(px(14.))
                            .text_color(theme.text_faint)
                            .child(what),
                    ),
            )
            .tooltip(tooltip(path.clone()));
        self.acts(tile, n, path, cx).into_any_element()
    }

    /// On a sound: hear it without opening anything.
    fn play_button(
        &self,
        path: &str,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let on = self.sound.read(cx).playing() == Some(path);
        let (file, hover) = (path.to_string(), theme.bg_hover);
        div()
            .id("content-play")
            .absolute()
            .right(px(6.))
            .bottom(px(6.))
            .size(px(26.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_1()
            .border_color(if on { theme.accent } else { theme.border })
            .bg(theme.panel)
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .child(
                icon(if on { Icon::Pause } else { Icon::Play }).size(px(13.)).text_color(if on {
                    theme.accent
                } else {
                    theme.text
                }),
            )
            .tooltip(tooltip(if on { "Pause (Space)" } else { "Listen (Space)" }))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.listen(&file, cx);
            }))
    }

    fn list_row(&self, n: usize, width: f32, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let Some(path) = self.path_at(n) else { return div().into_any_element() };
        let on = self.chosen.contains(&path);
        let item = self.item(&path);
        let (kind, color) =
            item.map_or((None, theme.text_muted.into()), |i| (Some(i.kind), colour(i.kind)));
        let name = item
            .map(|i| i.name.clone())
            .unwrap_or_else(|| path.rsplit('/').next().unwrap_or_default().to_string());
        let hover = theme.bg_hover;
        let cell = |w: f32, text: String| {
            div().flex_none().w(px(w)).truncate().text_color(theme.text_muted).child(text)
        };
        let size = item.map_or(String::new(), |i| bhippi_formats::picture::file_size_text(i.bytes));
        let row = div()
            .id(SharedString::from(path.clone()))
            .h(px(LINE))
            .w(px(width - 2. * SPACE_SM))
            .mx(px(SPACE_SM))
            .px(px(SPACE_SM))
            .flex()
            .items_center()
            .gap(px(SPACE_SM))
            .rounded(px(RADIUS_SM))
            .when(on, |d| d.bg(theme.bg_active))
            .when(!on, |d| d.hover(move |s| s.bg(hover)))
            .text_size(px(TEXT_UI))
            .child(
                icon(kind.map_or(Icon::Folder, glyph)).size(px(14.)).flex_none().text_color(color),
            )
            .child(self.name_or_box(&path, name, theme).flex_1().min_w_0().text_color(theme.text))
            .child(cell(86., kind.map_or("Folder", Kind::one).to_string()))
            .when(width >= 520., |d| {
                d.child(cell(150., item.map(|i| i.folder.clone()).unwrap_or_default()))
            })
            .child(cell(64., size));
        self.acts(row, n, path, cx).into_any_element()
    }

    fn grid(&self, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.items.is_none() {
            return message(Icon::Loader, "Reading the project…", theme);
        }
        if self.shown.is_empty() {
            let narrowed = !self.tags.is_empty() || !self.query.is_empty();
            return if narrowed {
                message(Icon::Search, "Nothing here fits these filters", theme)
            } else {
                message(Icon::FolderOpen, "This folder is empty", theme)
            };
        }
        let width = self.grid_room();
        let shown = self.shown.len();
        let list = if self.list {
            uniform_list(
                "content-list-rows",
                shown,
                cx.processor(move |this, range: std::ops::Range<usize>, window, cx| {
                    let theme = active_theme(window, cx);
                    range.map(|n| this.list_row(n, width, &theme, cx)).collect::<Vec<_>>()
                }),
            )
            .py(px(SPACE_XS))
        } else {
            let (columns, side) = columns(width, self.tile);
            uniform_list(
                "content-grid",
                shown.div_ceil(columns),
                cx.processor(move |this, range: std::ops::Range<usize>, window, cx| {
                    let theme = active_theme(window, cx);
                    range
                        .map(|r| {
                            let mut line = div().flex().gap(px(SPACE_SM)).pb(px(SPACE_SM));
                            for n in (r * columns)..((r + 1) * columns).min(this.shown.len()) {
                                if let Entry::Item(i) = this.shown[n] {
                                    this.want(i);
                                }
                                line = line.child(this.tile(n, side, &theme, cx));
                            }
                            line
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .pt(px(SPACE_SM))
            .px(px(SPACE_SM))
        };
        let list = list.track_scroll(self.scroll.clone()).size_full();
        let handle = self.scroll.0.borrow().base_handle.clone();
        let vertical = bhippi_ui::scrollbar::Axis::Vertical;
        let bar =
            bhippi_ui::scrollbar::for_handle("content-bar", vertical, &handle, theme, window, cx);
        let view = cx.entity();
        // Ctrl and the wheel: before the list scrolls.
        let wheel = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                window.on_mouse_event(move |e: &gpui::ScrollWheelEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Capture
                        && e.modifiers.secondary()
                        && bounds.contains(&e.position)
                    {
                        let by = f32::from(e.delta.pixel_delta(px(40.)).y).signum() * 12.;
                        view.update(cx, |this, cx| this.resize_tiles(this.tile + by, cx));
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .inset_0();
        div()
            .id("content-things")
            .relative()
            .size_full()
            .child(wheel)
            .child(list)
            .children(bar)
            // Beside everything: nothing is chosen.
            .on_click(cx.listener(|this, _, window, cx| {
                window.focus(&this.focus);
                this.chosen.clear();
                this.offer_sound(cx);
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus);
                    this.chosen.clear();
                    this.menu = Some((e.position, None));
                    cx.notify();
                }),
            )
            .into_any_element()
    }

    /// The right click menu, for what is chosen or for the folder.
    fn menu_box(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (at, on) = self.menu.clone()?;
        let mut menu = kit::popover("content-menu", theme).w(px(216.)).on_mouse_down_out(
            cx.listener(|this, _, _, cx| {
                this.menu = None;
                cx.notify();
            }),
        );
        type Act = Box<dyn Fn(&mut ContentPanel, &mut Window, &mut Context<ContentPanel>)>;
        type Row = (&'static str, Icon, String, &'static str, Act);
        let mut rows: Vec<Option<Row>> = Vec::new();
        let reveal = |path: PathBuf| -> Act {
            Box::new(move |_, _, _| {
                crate::diagnostics::reveal(&path);
            })
        };
        if let Some(path) = on {
            let many = self.chosen.len() > 1;
            let item = self.item(&path).cloned();
            let (open, copy) = (path.clone(), path.clone());
            let word = match item.as_ref().map(|i| i.kind) {
                Some(Kind::Level) => "Open level",
                Some(Kind::Model) => "View in 3D",
                Some(Kind::Sound) => "Listen",
                _ => "Open",
            };
            rows.push(Some((
                "open",
                Icon::ExternalLink,
                word.into(),
                "Enter",
                Box::new(move |t, _, cx| t.open_path(&open, cx)),
            )));
            if let Some(i) = item.as_ref().filter(|i| i.editable) {
                let name = i.name.clone();
                rows.push(Some((
                    "edit",
                    Icon::Wireframe,
                    "Edit the shape".into(),
                    "",
                    Box::new(move |_, _, cx| cx.emit(Open::Model(name.clone()))),
                )));
            }
            rows.push(None);
            if item.is_some() {
                if !many {
                    rows.push(Some((
                        "rename",
                        Icon::Pencil,
                        "Rename".into(),
                        "F2",
                        Box::new(|t, window, cx| t.start_rename(window, cx)),
                    )));
                }
                rows.push(Some((
                    "duplicate",
                    Icon::Copy,
                    "Duplicate".into(),
                    "Ctrl+D",
                    Box::new(|t, _, cx| t.duplicate(cx)),
                )));
            }
            rows.push(Some((
                "delete",
                Icon::Trash,
                if many { format!("Delete {}", self.chosen.len()) } else { "Delete".into() },
                "Del",
                Box::new(|t, _, cx| t.delete(cx)),
            )));
            rows.push(None);
            rows.push(Some((
                "copy",
                Icon::File,
                "Copy its path".into(),
                "",
                Box::new(move |_, _, cx| {
                    bhippi_ui::outside::copy(cx, gpui::ClipboardItem::new_string(copy.clone()));
                }),
            )));
            let show = reveal(self.root.join(&path));
            rows.push(Some((
                "show",
                Icon::FolderOpen,
                "Show in the file manager".into(),
                "",
                show,
            )));
        } else {
            rows.push(Some((
                "new-folder",
                Icon::FolderPlus,
                "New folder".into(),
                "",
                Box::new(|t, window, cx| t.start_folder(window, cx)),
            )));
            rows.push(Some((
                "all",
                Icon::Check,
                "Choose all".into(),
                "Ctrl+A",
                Box::new(|t, _, _| {
                    t.chosen = (0..t.shown.len()).filter_map(|n| t.path_at(n)).collect();
                }),
            )));
            rows.push(None);
            let show = reveal(self.root.join(self.folder()));
            rows.push(Some((
                "show",
                Icon::FolderOpen,
                "Show in the file manager".into(),
                "",
                show,
            )));
        }
        for row in rows {
            menu = match row {
                None => menu.child(kit::menu_separator(theme)),
                Some((id, glyph, label, keys, act)) => {
                    let keys = (!keys.is_empty()).then(|| SharedString::from(keys));
                    menu.child(
                        kit::menu_row(
                            SharedString::from(format!("content-menu-{id}")),
                            Some(glyph),
                            label,
                            keys,
                            false,
                            theme,
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.menu = None;
                                act(this, window, cx);
                                cx.notify();
                            },
                        )),
                    )
                }
            };
        }
        let place = anchored().position(at).snap_to_window_with_margin(px(8.)).child(menu);
        Some(bhippi_ui::layer(place).with_priority(2).into_any_element())
    }

    /// One line at the foot: what was done, how much there is, or the chosen
    /// thing and what can be done with it.
    fn foot(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let row = div()
            .flex_none()
            .h(px(28.))
            .pl(px(SPACE_MD))
            .pr(px(SPACE_XS))
            .flex()
            .items_center()
            .gap(px(SPACE_SM))
            .border_t_1()
            .border_color(theme.border)
            .text_size(px(TEXT_META))
            .text_color(theme.text_muted);
        if let Some(Edit { what: Naming::NewFolder(at), input }) = &self.edit {
            let place = if at.is_empty() { "the project".to_string() } else { at.clone() };
            let why = self.notice.as_ref().filter(|n| n.bad).map(|n| n.text.clone());
            return row
                .child(icon(Icon::FolderPlus).size(px(14.)).text_color(theme.accent))
                .child(div().flex_none().child(format!("New folder in {place}")))
                .child(
                    div()
                        .w(px(200.))
                        .h(px(22.))
                        .px(px(5.))
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .border_color(theme.accent)
                        .bg(theme.bg)
                        .text_color(theme.text)
                        .child(input.clone()),
                )
                .children(why.map(|w| div().min_w_0().truncate().text_color(theme.warn).child(w)));
        }
        if let Some(notice) = &self.notice {
            let (glyph, tint) = if notice.bad {
                (Icon::AlertTriangle, theme.warn)
            } else {
                (Icon::Check, theme.accent_green)
            };
            return row
                .child(icon(glyph).size(px(13.)).flex_none().text_color(tint))
                .child(div().min_w_0().truncate().text_color(theme.text).child(notice.text.clone()))
                .when(notice.undo.is_some(), |d| {
                    d.child(
                        small("content-undo", Icon::Undo, false, "Bring it back (Ctrl+Z)", theme)
                            .size(px(22.))
                            .on_click(cx.listener(|this, _, _, cx| this.undo(cx))),
                    )
                })
                .child(div().flex_1())
                .child(
                    small("content-notice-close", Icon::Close, false, "Close", theme)
                        .size(px(22.))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.notice = None;
                            cx.notify();
                        })),
                );
        }
        let n = self.shown.len();
        let count = if n == 1 { "1 item".to_string() } else { format!("{n} items") };
        if self.chosen.len() > 1 {
            return row.child(count).child(format!("{} chosen", self.chosen.len()));
        }
        let Some(item) = self.lead().and_then(|l| self.item(l)) else { return row.child(count) };
        let size = bhippi_formats::picture::file_size_text(item.bytes);
        row.child(count)
            .child(div().w(px(1.)).h(px(14.)).bg(theme.border))
            .child(icon(glyph(item.kind)).size(px(13.)).flex_none().text_color(colour(item.kind)))
            .child(div().min_w_0().truncate().text_color(theme.text).child(item.path.clone()))
            .child(div().flex_none().child(size))
    }
}

fn message(glyph: Icon, text: &str, theme: &Theme) -> AnyElement {
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(SPACE_XS))
        .child(icon(glyph).size(px(18.)).text_color(theme.text_muted))
        .child(div().text_size(px(TEXT_META)).text_color(theme.text_muted).child(text.to_string()))
        .into_any_element()
}

impl Render for ContentPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        self.frame += 1;
        for old in std::mem::take(&mut self.stale) {
            cx.drop_image(old, Some(window));
        }
        let (measured, view) = (self.width.clone(), cx.entity_id());
        let tree = self.tree_shown().then(|| self.folder_tree(&theme, window, cx));
        let grid = self.grid(&theme, window, cx);
        div()
            .id("content-panel")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(|this, e, window, cx| this.key(e, window, cx)))
            .size_full()
            .min_h_0()
            .relative()
            .flex()
            .flex_col()
            .child(
                canvas(
                    move |b, window, _| {
                        let now = f32::from(b.size.width);
                        if measured.replace(now) != now {
                            window.on_next_frame(move |_, cx| cx.notify(view));
                        }
                    },
                    |_, _, _, _| (),
                )
                .absolute()
                .inset_0(),
            )
            .child(self.top(&theme, cx))
            .child(self.tag_row(&theme, cx))
            .child(
                div()
                    .id("content-middle")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .border_t_1()
                    .border_color(theme.border)
                    .on_drag_move(cx.listener(|this, e: &DragMoveEvent<Edge>, _, cx| {
                        if *e.drag(cx) != TREE_EDGE {
                            return;
                        }
                        let to = f32::from(e.event.position.x - e.bounds.left());
                        let room = f32::from(e.bounds.size.width) - 260.;
                        let to = TREE.drag(to, room);
                        this.tree_open = to.is_some();
                        this.tree = to.unwrap_or(this.tree);
                        this.kept(cx);
                    }))
                    .children(tree)
                    .child(div().flex_1().min_w_0().h_full().child(grid)),
            )
            .children(self.sound.read(cx).shown().is_some().then(|| self.sound.clone()))
            .child(self.foot(&theme, cx))
            .children(self.menu_box(&theme, cx))
    }
}
