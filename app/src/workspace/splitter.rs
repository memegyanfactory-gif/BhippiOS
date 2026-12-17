//! A dragged edge between two parts of a panel, and the sizes of the engine
//! editor's parts as the user left them.

use std::collections::BTreeMap;

use bhippi_ui::theme::Theme;
use gpui::{Context, CursorStyle, Render, SharedString, Stateful, Window, div, prelude::*, px};
use serde::{Deserialize, Serialize};

/// What is dragged: the edge of this name.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Edge(pub &'static str);

struct NoGhost;

impl Render for NoGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

const GRIP: f32 = 7.;

/// The place to take an edge, over the line between the parts: put it in a
/// `relative` box on the side it belongs to. `upright` edges move sideways.
/// The caller follows `Edge` with `on_drag_move` and gives it a double click.
pub(super) fn grip(edge: Edge, upright: bool, theme: &Theme) -> Stateful<gpui::Div> {
    let hover = gpui::Hsla::from(theme.accent).opacity(0.55);
    let line = div().bg(gpui::transparent_black()).group_hover(edge.0, move |s| s.bg(hover));
    let grip = div()
        .id(SharedString::from(edge.0))
        .group(edge.0)
        .absolute()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .on_drag(edge, |_, _, _, cx| cx.new(|_| NoGhost));
    if upright {
        grip.top_0()
            .bottom_0()
            .w(px(GRIP))
            .cursor(CursorStyle::ResizeColumn)
            .child(line.w(px(3.)).h_full())
    } else {
        grip.left_0()
            .right_0()
            .h(px(GRIP))
            .cursor(CursorStyle::ResizeRow)
            .child(line.h(px(3.)).w_full())
    }
}

/// Half the grip: how far it reaches over its edge.
pub(super) const OVER: f32 = -GRIP / 2.;

/// The smallest and largest a part gets, and the size it starts with.
#[derive(Clone, Copy)]
pub(super) struct Span {
    pub least: f32,
    pub most: f32,
    pub usual: f32,
}

pub(super) const RIGHT: Span = Span { least: 220., most: 560., usual: 300. };
pub(super) const DOCK: Span = Span { least: 160., most: 900., usual: 290. };
pub(super) const TREE: Span = Span { least: 110., most: 380., usual: 176. };
pub(super) const TILE: Span = Span { least: 72., most: 208., usual: 104. };
/// The part of the right side that the scene takes.
pub(super) const SPLIT: Span = Span { least: 0.12, most: 0.88, usual: 0.42 };

impl Span {
    /// The size for a drag to `to` with at most `room`: `None` folds it.
    pub fn drag(self, to: f32, room: f32) -> Option<f32> {
        (to >= self.least * 0.55).then(|| self.fit(to, room))
    }

    pub fn fit(self, size: f32, room: f32) -> f32 {
        size.min(self.most).min(room).max(self.least)
    }
}

/// The engine editor's parts: their sizes, and which are open.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Layout {
    pub right: f32,
    pub split: f32,
    pub dock: f32,
    pub right_open: bool,
    pub scene_open: bool,
    pub details_open: bool,
    pub dock_open: bool,
    pub tree: f32,
    pub tree_open: bool,
    pub tile: f32,
    pub list: bool,
    /// The open folders of each project's content.
    pub folders: BTreeMap<String, Vec<String>>,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            right: RIGHT.usual,
            split: SPLIT.usual,
            dock: DOCK.usual,
            right_open: true,
            scene_open: true,
            details_open: true,
            dock_open: true,
            tree: TREE.usual,
            tree_open: true,
            tile: TILE.usual,
            list: false,
            folders: BTreeMap::new(),
        }
    }
}

impl Layout {
    pub const KEY: &'static str = "game.layout";

    /// As saved; what cannot be read, or is out of bounds, is as usual.
    pub fn read(text: &str) -> Self {
        let mut l: Self = serde_json::from_str(text).unwrap_or_default();
        let any = f32::INFINITY;
        l.right = RIGHT.fit(l.right, any);
        l.dock = DOCK.fit(l.dock, any);
        l.split = SPLIT.fit(l.split, any);
        l.tree = TREE.fit(l.tree, any);
        l.tile = TILE.fit(l.tile, any);
        l
    }

    pub fn text(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edge_dragged_almost_shut_folds_and_never_takes_all() {
        assert_eq!(DOCK.drag(300., 500.), Some(300.));
        assert_eq!(DOCK.drag(100., 500.), Some(DOCK.least));
        assert_eq!(DOCK.drag(40., 500.), None);
        assert_eq!(DOCK.drag(800., 500.), Some(500.));
        assert_eq!(SPLIT.drag(0.5, 1.), Some(0.5));
    }

    #[test]
    fn the_layout_comes_back_and_survives_junk() {
        let mut l = Layout { right: 410., dock_open: false, ..Default::default() };
        l.folders.insert("D:/game".into(), vec!["assets".into()]);
        assert_eq!(Layout::read(&l.text()), l);
        assert_eq!(Layout::read("not json"), Layout::default());
        assert_eq!(Layout::read(r#"{"right": 9000}"#).right, RIGHT.most);
    }
}
