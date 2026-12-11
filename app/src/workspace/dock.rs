//! Docking chat panes, Windows-snap style: drag a pane by its header, or a
//! chat from the sidebar, onto another pane. Near an edge it docks beside,
//! above or below that pane; in the middle it swaps places (a chat from the
//! sidebar takes the pane). A translucent preview shows where it will land
//! and glides between zones (~170 ms); the panes then move to their new
//! places with the panel system's eased re-layout. Any number of chats.
//!
//! The user's arrangement is a small split tree over the panes' ids
//! ([`Dock`]); without one the panel system tiles by count in balanced
//! rows. Dividers in a docked layout drag like any other (the tree becomes
//! the layout's [`Node`]). Opening or closing a chat pane any other way
//! than a drop goes back to the balanced tiling, with even dividers (UI
//! fixes U11): the arrangement and dragged sizes last until then.
//!
//! Also here: the two layout modes ("One chat" and "Multi-chat"), saved.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use bhippi_ui::dock_drag::ChatDrag;
use bhippi_ui::theme::{RADIUS, TEXT_META, Theme, with_alpha};
use gpui::{AnyElement, Context, DragMoveEvent, FontWeight, Window, div, prelude::*, px, relative};

use super::panel_layout::{self as pl, Axis, Node, Rect};
use super::{PanelKey, Workspace};

/// How long the drop preview takes to glide to a new zone.
pub const PREVIEW_MS: u64 = 170;
/// The share of a pane, from each edge, that docks on that edge.
const EDGE: f32 = 0.28;
/// Setting holding the layout mode ("one" or "multi").
const LAYOUT_KEY: &str = "layout_mode";
/// A docked layout with tool panels: the chats' share of the width.
const CHATS_SHARE: f32 = 0.66;

/// Where on a pane a drop lands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    Left,
    Right,
    Top,
    Bottom,
    /// Swap with the pane (a chat from the sidebar replaces its chat).
    Centre,
}

impl Zone {
    /// The split it makes, and whether the dropped pane goes first.
    fn split(self) -> Option<(Axis, bool)> {
        match self {
            Self::Left => Some((Axis::Row, true)),
            Self::Right => Some((Axis::Row, false)),
            Self::Top => Some((Axis::Column, true)),
            Self::Bottom => Some((Axis::Column, false)),
            Self::Centre => None,
        }
    }

    /// Where the dropped pane would go, inside the target's rectangle.
    pub fn preview(self, r: Rect) -> Rect {
        let (hw, hh) = (r.w / 2., r.h / 2.);
        match self {
            Self::Left => Rect { w: hw, ..r },
            Self::Right => Rect { x: r.x + hw, w: hw, ..r },
            Self::Top => Rect { h: hh, ..r },
            Self::Bottom => Rect { y: r.y + hh, h: hh, ..r },
            Self::Centre => r.scaled(0.94),
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Left => "Dock left",
            Self::Right => "Dock right",
            Self::Top => "Dock above",
            Self::Bottom => "Dock below",
            Self::Centre => "Swap",
        }
    }
}

/// The zone at `(lx, ly)`, in the pane's own units (0–1 on both axes): the
/// nearest edge when within [`EDGE`] of it, else the centre.
pub fn hit_zone(lx: f32, ly: f32) -> Zone {
    let edges =
        [(lx, Zone::Left), (1. - lx, Zone::Right), (ly, Zone::Top), (1. - ly, Zone::Bottom)];
    let (d, zone) = edges
        .into_iter()
        .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
        .unwrap_or((1., Zone::Centre));
    if d < EDGE { zone } else { Zone::Centre }
}

/// The chat pane under `(ux, uy)` (surface units) among `panes` (pane id
/// and its rectangle), with the zone there.
pub fn hit_test(panes: &[(u64, Rect)], ux: f32, uy: f32) -> Option<(u64, Zone, Rect)> {
    panes.iter().find_map(|(uid, r)| {
        let inside = ux >= r.x && ux <= r.right() && uy >= r.y && uy <= r.bottom();
        (inside && r.w > 0. && r.h > 0.).then(|| {
            let zone = hit_zone((ux - r.x) / r.w, (uy - r.y) / r.h);
            (*uid, zone, *r)
        })
    })
}

/// The user's arrangement of chat panes, by pane id.
#[derive(Debug, Clone, PartialEq)]
pub enum Dock {
    Leaf(u64),
    Split { axis: Axis, children: Vec<Dock> },
}

impl Dock {
    /// The panes in it, in layout order.
    pub fn leaves(&self) -> Vec<u64> {
        let mut out = Vec::new();
        self.collect(&mut out);
        out
    }

    fn collect(&self, out: &mut Vec<u64>) {
        match self {
            Self::Leaf(uid) => out.push(*uid),
            Self::Split { children, .. } => children.iter().for_each(|c| c.collect(out)),
        }
    }

    pub fn contains(&self, uid: u64) -> bool {
        self.leaves().contains(&uid)
    }

    /// The automatic tiling of `uids`: one fills, two side by side, three
    /// as one tall beside two stacked, four and more in balanced rows
    /// ([`pl::balanced_rows`]: a 2 × 2 grid for four).
    pub fn auto(uids: &[u64]) -> Option<Self> {
        let leaf = |i: usize| Self::Leaf(uids[i]);
        let split = |axis, children| Self::Split { axis, children };
        Some(match uids.len() {
            0 => return None,
            1 => leaf(0),
            2 => split(Axis::Row, vec![leaf(0), leaf(1)]),
            3 => split(Axis::Row, vec![leaf(0), split(Axis::Column, vec![leaf(1), leaf(2)])]),
            n => {
                let mut rows = Vec::new();
                let mut i = 0;
                for size in pl::balanced_rows(n) {
                    let row: Vec<Self> = (i..i + size).map(leaf).collect();
                    i += size;
                    rows.push(if row.len() == 1 { row[0].clone() } else { split(Axis::Row, row) });
                }
                split(Axis::Column, rows)
            }
        })
    }

    /// Single-child splits collapse into their child, and a split inside a
    /// split of the same direction merges into it.
    fn normalize(self) -> Option<Self> {
        match self {
            Self::Leaf(_) => Some(self),
            Self::Split { axis, children } => {
                let mut flat = Vec::new();
                for child in children.into_iter().filter_map(Self::normalize) {
                    match child {
                        Self::Split { axis: a, children: grand } if a == axis => flat.extend(grand),
                        other => flat.push(other),
                    }
                }
                match flat.len() {
                    0 => None,
                    1 => flat.pop(),
                    _ => Some(Self::Split { axis, children: flat }),
                }
            }
        }
    }

    /// Without pane `uid` (`None` when nothing is left).
    pub fn remove(self, uid: u64) -> Option<Self> {
        match self {
            Self::Leaf(u) if u == uid => None,
            Self::Leaf(_) => Some(self),
            Self::Split { axis, children } => Self::Split {
                axis,
                children: children.into_iter().filter_map(|c| c.remove(uid)).collect(),
            }
            .normalize(),
        }
    }

    /// Pane `new` docked at `zone` of pane `target` (the centre swaps when
    /// both are in the tree, else `new` takes `target`'s place).
    pub fn insert(self, target: u64, new: u64, zone: Zone) -> Self {
        let Some((axis, before)) = zone.split() else {
            return if self.contains(new) {
                self.swap(target, new)
            } else {
                self.replace(target, new)
            };
        };
        let placed = self.clone().insert_at(target, new, axis, before);
        placed.normalize().unwrap_or(self)
    }

    fn insert_at(self, target: u64, new: u64, axis: Axis, before: bool) -> Self {
        match self {
            Self::Leaf(u) if u == target => {
                let pair = if before {
                    vec![Self::Leaf(new), Self::Leaf(u)]
                } else {
                    vec![Self::Leaf(u), Self::Leaf(new)]
                };
                Self::Split { axis, children: pair }
            }
            Self::Leaf(_) => self,
            Self::Split { axis: a, mut children } => {
                // A sibling in a split of the same direction: one more child.
                if a == axis
                    && let Some(pos) = children.iter().position(|c| *c == Self::Leaf(target))
                {
                    children.insert(if before { pos } else { pos + 1 }, Self::Leaf(new));
                    return Self::Split { axis: a, children };
                }
                Self::Split {
                    axis: a,
                    children: children
                        .into_iter()
                        .map(|c| c.insert_at(target, new, axis, before))
                        .collect(),
                }
            }
        }
    }

    /// Panes `a` and `b` trade places.
    pub fn swap(self, a: u64, b: u64) -> Self {
        match self {
            Self::Leaf(u) if u == a => Self::Leaf(b),
            Self::Leaf(u) if u == b => Self::Leaf(a),
            Self::Leaf(_) => self,
            Self::Split { axis, children } => {
                Self::Split { axis, children: children.into_iter().map(|c| c.swap(a, b)).collect() }
            }
        }
    }

    /// Pane `new` in pane `old`'s place.
    pub fn replace(self, old: u64, new: u64) -> Self {
        match self {
            Self::Leaf(u) if u == old => Self::Leaf(new),
            Self::Leaf(_) => self,
            Self::Split { axis, children } => Self::Split {
                axis,
                children: children.into_iter().map(|c| c.replace(old, new)).collect(),
            },
        }
    }

    /// The largest pane (by its share of the surface) and the direction of
    /// the split holding it.
    fn largest(&self) -> Option<(u64, Option<Axis>)> {
        fn walk(
            node: &Dock,
            share: f32,
            parent: Option<Axis>,
            best: &mut Option<(f32, u64, Option<Axis>)>,
        ) {
            match node {
                Dock::Leaf(uid) => {
                    if best.is_none_or(|(s, _, _)| share > s + 1e-6) {
                        *best = Some((share, *uid, parent));
                    }
                }
                Dock::Split { axis, children } => {
                    let each = share / children.len().max(1) as f32;
                    children.iter().for_each(|c| walk(c, each, Some(*axis), best));
                }
            }
        }
        let mut best = None;
        walk(self, 1., None, &mut best);
        best.map(|(_, uid, axis)| (uid, axis))
    }

    /// The tree kept in step with the panes on screen: closed panes leave,
    /// new ones split the largest pane (across its split's direction).
    pub fn reconcile(self, uids: &[u64]) -> Option<Self> {
        let gone: Vec<u64> = self.leaves().into_iter().filter(|u| !uids.contains(u)).collect();
        let mut tree = Some(self);
        for uid in gone {
            tree = tree.and_then(|t| t.remove(uid));
        }
        for uid in uids {
            tree = Some(match tree {
                None => Self::Leaf(*uid),
                Some(t) if t.contains(*uid) => t,
                Some(t) => match t.largest() {
                    Some((target, parent)) => {
                        let zone =
                            if parent == Some(Axis::Row) { Zone::Bottom } else { Zone::Right };
                        t.insert(target, *uid, zone)
                    }
                    None => Self::Leaf(*uid),
                },
            });
        }
        tree
    }

    /// The layout tree for the panel system: leaves by panel index.
    fn to_node(&self, index_of: &dyn Fn(u64) -> Option<usize>) -> Option<Node> {
        match self {
            Self::Leaf(uid) => index_of(*uid).map(Node::Leaf),
            Self::Split { axis, children } => {
                let mut kids: Vec<Node> =
                    children.iter().filter_map(|c| c.to_node(index_of)).collect();
                match kids.len() {
                    0 => None,
                    1 => kids.pop(),
                    _ => Some(Node::Split {
                        id: 0,
                        axis: *axis,
                        children: kids,
                        weights: Vec::new(),
                    }),
                }
            }
        }
    }
}

/// Pane `src` moved to `zone` of pane `target` (the centre swaps them).
pub fn move_pane(tree: Dock, src: u64, target: u64, zone: Zone) -> Dock {
    if src == target {
        return tree;
    }
    if zone == Zone::Centre {
        return tree.swap(src, target);
    }
    match tree.clone().remove(src) {
        Some(rest) if rest.contains(target) => rest.insert(target, src, zone),
        _ => tree,
    }
}

/// Split ids numbered in pre-order (what dragged sizes are kept by).
fn number(node: Node, next: &mut usize) -> Node {
    match node {
        Node::Leaf(i) => Node::Leaf(i),
        Node::Split { axis, children, weights, .. } => {
            let id = *next;
            *next += 1;
            Node::Split {
                id,
                axis,
                children: children.into_iter().map(|c| number(c, next)).collect(),
                weights,
            }
        }
    }
}

/// The whole layout: the docked chats, with the tool panels (by index)
/// stacked in a column at the right.
pub fn layout_node(chats: Option<Node>, tools: &[usize]) -> Option<Node> {
    let tools_node = match tools.len() {
        0 => None,
        1 => Some(Node::Leaf(tools[0])),
        _ => Some(Node::Split {
            id: 0,
            axis: Axis::Column,
            children: tools.iter().map(|i| Node::Leaf(*i)).collect(),
            weights: Vec::new(),
        }),
    };
    let node = match (chats, tools_node) {
        (Some(c), Some(t)) => Node::Split {
            id: 0,
            axis: Axis::Row,
            children: vec![c, t],
            weights: vec![CHATS_SHARE, 1. - CHATS_SHARE],
        },
        (Some(c), None) => c,
        (None, Some(t)) => t,
        (None, None) => return None,
    };
    Some(number(node, &mut 0))
}

/// A drop target while dragging.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Hover {
    pub target: u64,
    pub zone: Zone,
}

/// The preview gliding between zones.
#[derive(Debug, Clone, Copy)]
struct Preview {
    from: Rect,
    to: Rect,
    since: Instant,
    /// It is appearing (fades in).
    appear: bool,
}

/// Docking and layout-mode state.
#[derive(Debug, Default)]
pub(super) struct DockState {
    /// "Multi-chat" is chosen (else "One chat").
    pub multi: bool,
    /// The user's arrangement (`None`: tiled by count).
    pub tree: Option<Dock>,
    /// A chat is being dragged over the surface.
    dragging: bool,
    hover: Option<Hover>,
    preview: Option<Preview>,
    /// The smoke run's still preview (no drag in progress).
    demo: bool,
    /// Multi-chat side panel: projects whose idle chats are unfolded.
    pub more_open: HashSet<String>,
}

impl Workspace {
    // ------------------------------------------------------------ modes

    /// Reads the saved layout mode.
    pub(super) fn load_layout_mode(&mut self) {
        self.dock.multi = crate::prefs::get(&self.store, LAYOUT_KEY).is_some_and(|v| v == "multi");
    }

    pub(super) fn set_layout_mode(&mut self, multi: bool) {
        if self.dock.multi != multi {
            self.dock.multi = multi;
            let _ = crate::prefs::set(&self.store, LAYOUT_KEY, if multi { "multi" } else { "one" });
        }
    }

    /// Several chats tile the surface (chosen, or more than one open).
    pub fn multi_chat(&self) -> bool {
        self.dock.multi || self.panes.len() > 1
    }

    // ------------------------------------------------------------ layout

    /// The docked layout for `keys` (the panel system's panels), when the
    /// user has arranged the chats.
    pub(super) fn dock_node(&self, keys: &[PanelKey]) -> Option<Node> {
        let tree = self.dock.tree.clone()?;
        let uids: Vec<u64> = self.panes.iter().map(|p| p.uid).collect();
        let tree = tree.reconcile(&uids)?;
        let index_of = |uid: u64| keys.iter().position(|k| *k == PanelKey::Chat(uid));
        let chats = tree.to_node(&index_of);
        let tools: Vec<usize> = keys
            .iter()
            .enumerate()
            .filter(|(_, k)| matches!(k, PanelKey::Tool(_)))
            .map(|(i, _)| i)
            .collect();
        layout_node(chats, &tools)
    }

    /// A chat pane was opened or closed other than by a drop (the docked
    /// tree no longer holds exactly the panes on screen): the tiling is
    /// balanced again. Returns whether it changed.
    pub(super) fn drop_stale_dock(&mut self) -> bool {
        let Some(tree) = &self.dock.tree else { return false };
        let mut leaves = tree.leaves();
        let mut uids: Vec<u64> = self.panes.iter().map(|p| p.uid).collect();
        leaves.sort_unstable();
        uids.sort_unstable();
        if leaves == uids {
            return false;
        }
        self.dock.tree = None;
        true
    }

    /// The tiling is automatic again (the layout menu, a mode change).
    pub(super) fn clear_dock(&mut self) {
        if self.dock.tree.take().is_some() {
            self.panels.sizes.clear();
        }
    }

    /// The chat panes' settled rectangles.
    fn chat_rects(&self) -> Vec<(u64, Rect)> {
        self.target_layout()
            .0
            .into_iter()
            .filter_map(|(k, r)| match k {
                PanelKey::Chat(uid) => Some((uid, r)),
                PanelKey::Tool(_) => None,
            })
            .collect()
    }

    // ------------------------------------------------------------ dragging

    /// A chat moves over the window while dragged: the zone under the
    /// pointer, if it is over the surface.
    pub(super) fn on_chat_drag_move(
        &mut self,
        event: &DragMoveEvent<ChatDrag>,
        cx: &mut Context<Self>,
    ) {
        let drag = event.drag(cx).clone();
        let b = event.bounds;
        let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
        let pos = event.event.position;
        let inside = b.contains(&pos) && w > 0. && h > 0.;
        let was = (self.dock.dragging, self.dock.hover);
        self.dock.dragging = true;
        let hover = inside
            .then(|| {
                let ux = f32::from(pos.x - b.left()) / w;
                let uy = f32::from(pos.y - b.top()) / h;
                hit_test(&self.chat_rects(), ux, uy)
            })
            .flatten()
            // Not onto its own pane.
            .filter(|(uid, _, _)| {
                !self.panes.iter().any(|p| p.uid == *uid && p.chat_id == drag.chat_id.as_ref())
            })
            .map(|(uid, zone, r)| (Hover { target: uid, zone }, zone.preview(r)));
        let motion = bhippi_ui::status::motion(cx);
        self.set_hover(hover, Instant::now(), motion);
        if was != (self.dock.dragging, self.dock.hover) {
            cx.notify();
        }
    }

    fn set_hover(&mut self, hover: Option<(Hover, Rect)>, now: Instant, motion: bool) {
        let new = hover.map(|(h, _)| h);
        if new == self.dock.hover {
            return;
        }
        let current = self.preview_rect(now).map(|(r, _)| r);
        self.dock.hover = new;
        self.dock.preview = hover.map(|(_, to)| {
            let from = if motion { current.unwrap_or(to.scaled(0.92)) } else { to };
            Preview { from, to, since: now, appear: current.is_none() && motion }
        });
    }

    /// The preview's rectangle and opacity now.
    fn preview_rect(&self, now: Instant) -> Option<(Rect, f32)> {
        let p = self.dock.preview?;
        let t = (now.saturating_duration_since(p.since).as_secs_f32()
            / Duration::from_millis(PREVIEW_MS).as_secs_f32())
        .min(1.);
        let e = pl::ease_out_cubic(t);
        Some((Rect::lerp(p.from, p.to, e), if p.appear { e } else { 1. }))
    }

    fn end_drag(&mut self) {
        self.dock.dragging = false;
        self.dock.hover = None;
        self.dock.preview = None;
    }

    /// A chat was dropped on the surface.
    pub(super) fn on_chat_drop(
        &mut self,
        drag: &ChatDrag,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hover = self.dock.hover;
        self.end_drag();
        if let Some(Hover { target, zone }) = hover {
            self.dock_chat(drag.chat_id.as_ref(), target, zone, window, cx);
        }
        cx.notify();
    }

    /// Puts `chat_id` at `zone` of pane `target`: a pane on screen moves
    /// (or swaps), a chat from the sidebar gets a new pane (or takes the
    /// target's when it is dropped in the middle).
    pub(super) fn dock_chat(
        &mut self,
        chat_id: &str,
        target: u64,
        zone: Zone,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(target_ix) = self.panes.iter().position(|p| p.uid == target) else { return };
        if !self.chats.iter().any(|c| c.id == chat_id) {
            return;
        }
        let uids: Vec<u64> = self.panes.iter().map(|p| p.uid).collect();
        let Some(tree) =
            self.dock.tree.take().and_then(|t| t.reconcile(&uids)).or_else(|| Dock::auto(&uids))
        else {
            return;
        };
        let (tree, focus) = match self.panes.iter().position(|p| p.chat_id == chat_id) {
            Some(src_ix) => {
                let src = self.panes[src_ix].uid;
                (move_pane(tree, src, target, zone), src_ix)
            }
            None if zone == Zone::Centre => {
                // Takes the target pane (its panel stays where it is).
                let mut pane = self.new_pane(chat_id, window, cx);
                pane.uid = target;
                self.panes[target_ix] = pane;
                (tree, target_ix)
            }
            None => {
                let pane = self.new_pane(chat_id, window, cx);
                let uid = pane.uid;
                self.panes.push(pane);
                (tree.insert(target, uid, zone), self.panes.len() - 1)
            }
        };
        self.dock.tree = Some(tree);
        if self.panes.len() > 1 {
            self.set_layout_mode(true);
        }
        self.unseen.remove(chat_id);
        self.panels.sizes.clear();
        self.panels.focus = None;
        self.refresh_pane_headers(cx);
        self.focus_pane(focus, window, cx);
    }

    // ------------------------------------------------------------ drawing

    /// Over the surface while a chat is dragged: the drop target (so a
    /// drop lands whatever the pane under it does with clicks) and the
    /// translucent preview of where the chat will go.
    pub(super) fn render_dock_overlay(
        &mut self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.dock.dragging && !cx.has_active_drag() && !self.dock.demo {
            self.end_drag();
        }
        if !self.dock.dragging {
            return None;
        }
        let now = Instant::now();
        let preview = self.preview_rect(now);
        if self.dock.preview.is_some_and(|p| {
            now.saturating_duration_since(p.since) < Duration::from_millis(PREVIEW_MS)
        }) {
            // A short glide, not a loop: frames only while it moves.
            window.request_animation_frame();
        }
        let label = self.dock.hover.map(|h| h.zone.label());
        let green = theme.accent_green;
        let mut overlay = div().id("dock-overlay").absolute().inset_0().on_drop(
            cx.listener(|this, drag: &ChatDrag, window, cx| this.on_chat_drop(drag, window, cx)),
        );
        if let Some((r, opacity)) = preview {
            overlay = overlay.child(
                div()
                    .absolute()
                    .left(relative(r.x))
                    .top(relative(r.y))
                    .w(relative(r.w))
                    .h(relative(r.h))
                    .p(px(6.))
                    .opacity(opacity)
                    .child(
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(RADIUS + 2.))
                            .bg(with_alpha(green, 0.10))
                            .border_2()
                            .border_color(with_alpha(green, 0.55))
                            .children(label.map(|text| {
                                div()
                                    .px(px(10.))
                                    .py(px(4.))
                                    .rounded(px(RADIUS))
                                    .bg(with_alpha(theme.popover, 0.9))
                                    .text_size(px(TEXT_META))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text)
                                    .child(text)
                            })),
                    ),
            );
        }
        Some(overlay.into_any_element())
    }

    // ------------------------------------------------------------ smoke

    /// The smoke run's layout screens (in memory; nothing is saved but the
    /// mode): `layout-multi`, `layout-docked`, `layout-dock-preview`.
    pub fn demo_layout(&mut self, show: &str, window: &mut Window, cx: &mut Context<Self>) {
        use super::LayoutPreset;
        self.apply_layout(LayoutPreset::Multi, window, cx);
        let uids: Vec<u64> = self.panes.iter().map(|p| p.uid).collect();
        match show {
            "layout-docked" if uids.len() >= 3 => {
                // One tall at the left, two stacked at the right, the
                // fourth (if any) below them.
                let tree = Dock::Split {
                    axis: Axis::Row,
                    children: vec![
                        Dock::Leaf(uids[0]),
                        Dock::Split {
                            axis: Axis::Column,
                            children: uids[1..].iter().map(|u| Dock::Leaf(*u)).collect(),
                        },
                    ],
                };
                self.dock.tree = Some(tree);
            }
            "layout-dock-preview" if uids.len() >= 2 => {
                let rects = self.chat_rects();
                if let Some((uid, r)) = rects.first().copied() {
                    self.dock.dragging = true;
                    self.dock.demo = true;
                    self.set_hover(
                        Some((Hover { target: uid, zone: Zone::Bottom }, Zone::Bottom.preview(r))),
                        Instant::now(),
                        false,
                    );
                }
            }
            _ => {}
        }
        self.refresh_pane_headers(cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaf(u: u64) -> Dock {
        Dock::Leaf(u)
    }

    fn row(c: Vec<Dock>) -> Dock {
        Dock::Split { axis: Axis::Row, children: c }
    }

    fn col(c: Vec<Dock>) -> Dock {
        Dock::Split { axis: Axis::Column, children: c }
    }

    #[test]
    fn dock_zones_by_edge_and_centre() {
        assert_eq!(hit_zone(0.05, 0.5), Zone::Left);
        assert_eq!(hit_zone(0.95, 0.5), Zone::Right);
        assert_eq!(hit_zone(0.5, 0.1), Zone::Top);
        assert_eq!(hit_zone(0.5, 0.9), Zone::Bottom);
        assert_eq!(hit_zone(0.5, 0.5), Zone::Centre);
        // Nearest edge wins in a corner.
        assert_eq!(hit_zone(0.02, 0.2), Zone::Left);
        assert_eq!(hit_zone(0.2, 0.02), Zone::Top);
    }

    #[test]
    fn dock_hit_test_finds_the_pane_and_its_preview() {
        let panes =
            [(1, Rect { x: 0., y: 0., w: 0.5, h: 1. }), (2, Rect { x: 0.5, y: 0., w: 0.5, h: 1. })];
        let (uid, zone, r) = hit_test(&panes, 0.97, 0.5).unwrap();
        assert_eq!((uid, zone), (2, Zone::Right));
        let p = zone.preview(r);
        assert!((p.x - 0.75).abs() < 1e-5 && (p.w - 0.25).abs() < 1e-5);
        assert_eq!(hit_test(&panes, 0.25, 0.5).map(|h| (h.0, h.1)), Some((1, Zone::Centre)));
        assert!(hit_test(&panes, 1.5, 0.5).is_none());
        let top = Zone::Top.preview(Rect::FULL);
        assert!((top.h - 0.5).abs() < 1e-5 && top.y.abs() < 1e-5);
    }

    #[test]
    fn dock_auto_tiles_any_number_in_balanced_rows() {
        assert_eq!(Dock::auto(&[]), None);
        assert_eq!(Dock::auto(&[1]), Some(leaf(1)));
        assert_eq!(Dock::auto(&[1, 2]), Some(row(vec![leaf(1), leaf(2)])));
        assert_eq!(Dock::auto(&[1, 2, 3]), Some(row(vec![leaf(1), col(vec![leaf(2), leaf(3)])])));
        assert_eq!(
            Dock::auto(&[1, 2, 3, 4]),
            Some(col(vec![row(vec![leaf(1), leaf(2)]), row(vec![leaf(3), leaf(4)])]))
        );
        // Five: three above, two below; seven: four and three.
        assert_eq!(
            Dock::auto(&[1, 2, 3, 4, 5]),
            Some(col(vec![row(vec![leaf(1), leaf(2), leaf(3)]), row(vec![leaf(4), leaf(5)])]))
        );
        let uids: Vec<u64> = (1..=12).collect();
        let twelve = Dock::auto(&uids).unwrap();
        assert_eq!(twelve.leaves(), uids);
        let Dock::Split { axis: Axis::Column, children } = &twelve else { panic!("{twelve:?}") };
        assert_eq!(children.len(), 3, "twelve: three rows of four");
    }

    #[test]
    fn dock_insert_beside_merges_same_direction() {
        let t = leaf(1).insert(1, 2, Zone::Right);
        assert_eq!(t, row(vec![leaf(1), leaf(2)]));
        // Left of 2 in the same row: a third child, not a nested split.
        let t = t.insert(2, 3, Zone::Left);
        assert_eq!(t, row(vec![leaf(1), leaf(3), leaf(2)]));
        // Below 1: a column in 1's place.
        let t = t.insert(1, 4, Zone::Bottom);
        assert_eq!(t, row(vec![col(vec![leaf(1), leaf(4)]), leaf(3), leaf(2)]));
        assert_eq!(t.leaves(), vec![1, 4, 3, 2]);
    }

    #[test]
    fn dock_move_swap_and_remove() {
        let t = Dock::auto(&[1, 2, 3]).unwrap();
        // Centre swaps.
        assert_eq!(move_pane(t.clone(), 1, 3, Zone::Centre).leaves(), vec![3, 2, 1]);
        // Moving 3 above 1: the column of 2 alone collapses.
        let moved = move_pane(t.clone(), 3, 1, Zone::Top);
        assert_eq!(moved, row(vec![col(vec![leaf(3), leaf(1)]), leaf(2)]));
        // Onto itself: nothing.
        assert_eq!(move_pane(t.clone(), 2, 2, Zone::Left), t);
        assert_eq!(leaf(1).remove(1), None);
        assert_eq!(t.remove(2), Some(row(vec![leaf(1), leaf(3)])));
        // A sidebar chat dropped in the middle replaces the pane.
        assert_eq!(leaf(1).insert(1, 9, Zone::Centre), leaf(9));
    }

    #[test]
    fn dock_reconcile_follows_the_panes() {
        let t = row(vec![leaf(1), leaf(2)]);
        // A closed pane leaves; a new one splits the largest pane.
        assert_eq!(t.clone().reconcile(&[2]), Some(leaf(2)));
        let grown = t.reconcile(&[1, 2, 3]).unwrap();
        assert_eq!(grown.leaves().len(), 3);
        assert!(grown.contains(3));
        assert_eq!(leaf(1).reconcile(&[]), None);
    }

    #[test]
    fn dock_layout_node_numbers_splits_and_puts_tools_right() {
        let chats = Some(Node::Split {
            id: 0,
            axis: Axis::Row,
            children: vec![Node::Leaf(0), Node::Leaf(1)],
            weights: Vec::new(),
        });
        let node = layout_node(chats, &[2, 3]).unwrap();
        let Node::Split { id, axis, children, weights } = node else { panic!("a split") };
        assert_eq!((id, axis, weights.len()), (0, Axis::Row, 2));
        assert!(matches!(&children[0], Node::Split { id: 1, .. }));
        assert!(matches!(&children[1], Node::Split { id: 2, axis: Axis::Column, .. }));
        assert_eq!(layout_node(None, &[]), None);
        let (rects, _) =
            pl::layout(&layout_node(Some(Node::Leaf(0)), &[1]).unwrap(), 2, &pl::Sizes::new());
        assert!((rects[0].w - CHATS_SHARE).abs() < 1e-4);
    }
}
