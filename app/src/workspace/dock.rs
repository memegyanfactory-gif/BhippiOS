//! Docking panels, Windows-snap style: drag any panel (a chat or a tool:
//! terminal, background tasks, files, diff, usage, browser, mobile, Mission
//! Control …) by its header, or a chat from the sidebar, onto another panel
//! (UI fixes U15.2). Near an edge it docks beside,
//! above or below that pane; in the middle it swaps places (a chat from the
//! sidebar takes the pane). A translucent preview shows where it will land
//! and glides between zones (~170 ms); the panes then move to their new
//! places with the panel system's eased re-layout. Any number of chats.
//!
//! The user's arrangement is a small split tree over the panels' dock ids
//! ([`Dock`]; a chat pane's id, or [`dock_uid`] for a tool); without one the panel system tiles by count in balanced
//! rows. Dividers in a docked layout drag like any other (the tree becomes
//! the layout's [`Node`]). Opening or closing a panel any other way than a
//! drop goes back to the balanced tiling, with even dividers (UI fixes
//! U11): the arrangement and dragged sizes last until then. The tree is
//! saved with the project's panels by name ([`encode_dock`]).
//!
//! Also here: the two layout modes ("One chat" and "Multi-chat"), saved.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use bhippi_ui::dock_drag::{ChatDrag, DragGhost};
use bhippi_ui::theme::{RADIUS, TEXT_META, Theme, with_alpha};
use gpui::{
    AnyElement, Context, DragMoveEvent, FontWeight, SharedString, Window, div, prelude::*, px,
    relative,
};

use super::panel_layout::{self as pl, Axis, Node, Rect};
use super::{PaneTab, PanelKey, Workspace};

/// How long the drop preview takes to glide to a new zone.
pub const PREVIEW_MS: u64 = 170;
/// The share of a pane, from each edge, that docks on that edge.
const EDGE: f32 = 0.28;
/// Setting holding the layout mode ("one" or "multi").
const LAYOUT_KEY: &str = "layout_mode";
/// Tool panels' dock ids start here, far above any chat pane's id.
const TOOL_UID_BASE: u64 = 1 << 62;

/// A panel's id in the dock tree: a chat pane's own id, or a fixed one per
/// tool.
pub(super) fn dock_uid(key: &PanelKey) -> u64 {
    match key {
        PanelKey::Chat(uid) => *uid,
        PanelKey::Tool(tab) => {
            TOOL_UID_BASE + PaneTab::ALL.iter().position(|t| t == tab).unwrap_or(0) as u64
        }
    }
}

/// The panel a dock id stands for.
pub(super) fn key_for_uid(uid: u64) -> PanelKey {
    match uid.checked_sub(TOOL_UID_BASE) {
        Some(ix) => {
            PaneTab::ALL.get(ix as usize).map_or(PanelKey::Chat(uid), |tab| PanelKey::Tool(*tab))
        }
        None => PanelKey::Chat(uid),
    }
}

/// A panel being dragged by its header (chats carry a [`ChatDrag`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelDrag {
    pub uid: u64,
    pub label: SharedString,
}

impl PanelDrag {
    /// The pill that follows the pointer.
    pub fn ghost(&self, theme: &Theme) -> DragGhost {
        DragGhost::new(self.label.clone(), theme)
    }
}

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
    #[cfg(test)]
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

    /// A layout tree as a dock tree, its leaves (panel indexes) turned into
    /// `uids[index]`.
    pub fn from_node(node: &Node, uids: &[u64]) -> Option<Self> {
        match node {
            Node::Leaf(i) => uids.get(*i).map(|u| Self::Leaf(*u)),
            Node::Split { axis, children, .. } => {
                let children: Vec<Self> =
                    children.iter().filter_map(|c| Self::from_node(c, uids)).collect();
                Self::Split { axis: *axis, children }.normalize()
            }
        }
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

/// A dock tree in one line, its leaves by `name` (`R(c:id,C(t:terminal,c:id2))`:
/// R a row, C a column). `None` when a leaf has no name or a name holds one
/// of `(),;=` or a space.
pub fn encode_dock(tree: &Dock, name: &dyn Fn(u64) -> Option<String>) -> Option<String> {
    match tree {
        Dock::Leaf(uid) => {
            let n = name(*uid)?;
            let clean = !n.is_empty() && !n.chars().any(|c| "(),;= ".contains(c) || c.is_control());
            clean.then_some(n)
        }
        Dock::Split { axis, children } => {
            let parts: Option<Vec<String>> =
                children.iter().map(|c| encode_dock(c, name)).collect();
            let tag = if *axis == Axis::Row { 'R' } else { 'C' };
            Some(format!("{tag}({})", parts?.join(",")))
        }
    }
}

/// The tree [`encode_dock`] wrote, its leaves turned back into dock ids by
/// `uid_of`. A leaf it does not know (a deleted chat, a tool not open) is
/// dropped and the rest closes up; `None` when nothing is left or the text
/// is not a tree.
pub fn decode_dock(text: &str, uid_of: &dyn Fn(&str) -> Option<u64>) -> Option<Dock> {
    fn node(s: &str, at: &mut usize, uid_of: &dyn Fn(&str) -> Option<u64>) -> Option<Option<Dock>> {
        let rest = &s[*at..];
        let axis = if rest.starts_with("R(") {
            Some(Axis::Row)
        } else if rest.starts_with("C(") {
            Some(Axis::Column)
        } else {
            None
        };
        match axis {
            Some(axis) => {
                *at += 2;
                let mut children = Vec::new();
                loop {
                    children.extend(node(s, at, uid_of)?);
                    match s[*at..].chars().next()? {
                        ',' => *at += 1,
                        ')' => {
                            *at += 1;
                            break;
                        }
                        _ => return None,
                    }
                }
                Some(Dock::Split { axis, children }.normalize())
            }
            None => {
                let len = rest.find([',', ')']).unwrap_or(rest.len());
                if len == 0 || rest[..len].contains('(') {
                    return None;
                }
                *at += len;
                Some(uid_of(&rest[..len]).map(Dock::Leaf))
            }
        }
    }
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let mut at = 0;
    let tree = node(text, &mut at, uid_of)?;
    if at != text.len() {
        return None;
    }
    // A leaf named twice keeps its first place.
    let tree = tree?;
    let mut seen = HashSet::new();
    let dupes: Vec<u64> = tree.leaves().into_iter().filter(|u| !seen.insert(*u)).collect();
    if dupes.is_empty() { Some(tree) } else { Dock::dedupe(tree) }
}

impl Dock {
    /// Without second copies of a leaf.
    fn dedupe(tree: Self) -> Option<Self> {
        fn walk(node: Dock, seen: &mut HashSet<u64>) -> Option<Dock> {
            match node {
                Dock::Leaf(u) => seen.insert(u).then_some(Dock::Leaf(u)),
                Dock::Split { axis, children } => Dock::Split {
                    axis,
                    children: children.into_iter().filter_map(|c| walk(c, seen)).collect(),
                }
                .normalize(),
            }
        }
        walk(tree, &mut HashSet::new())
    }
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
    /// user has arranged them.
    pub(super) fn dock_node(&self, keys: &[PanelKey]) -> Option<Node> {
        let tree = self.dock.tree.clone()?;
        let uids: Vec<u64> = keys.iter().map(dock_uid).collect();
        let tree = tree.reconcile(&uids)?;
        let index_of = |uid: u64| uids.iter().position(|u| *u == uid);
        Some(number(tree.to_node(&index_of)?, &mut 0))
    }

    /// The dock ids of the panels in the window now.
    pub(super) fn panel_uids(&self) -> Vec<u64> {
        self.panel_keys().iter().map(dock_uid).collect()
    }

    /// What is on screen as a dock tree (the user's, else the automatic
    /// tiling), to change by a drop.
    fn current_dock(&self) -> Option<Dock> {
        let uids = self.panel_uids();
        if let Some(tree) = self.dock.tree.clone() {
            return tree.reconcile(&uids);
        }
        let node = pl::tree(uids.len(), self.panels.arrangement, self.panels.auto_fit)?;
        Dock::from_node(&node, &uids).and_then(|t| t.reconcile(&uids))
    }

    /// A panel was opened or closed other than by a drop (the docked tree
    /// no longer holds exactly the panels on screen): the tiling is
    /// balanced again. Returns whether it changed.
    pub(super) fn drop_stale_dock(&mut self) -> bool {
        let Some(tree) = &self.dock.tree else { return false };
        let mut leaves = tree.leaves();
        let mut uids = self.panel_uids();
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

    /// Every panel's settled rectangle, by dock id.
    fn panel_rects(&self) -> Vec<(u64, Rect)> {
        self.target_layout().0.into_iter().map(|(k, r)| (dock_uid(&k), r)).collect()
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
        let own = self.panes.iter().find(|p| p.chat_id == drag.chat_id.as_ref()).map(|p| p.uid);
        // A chat not on screen cannot take a tool's place (the middle).
        let new_chat = own.is_none();
        self.drag_hover(event.bounds, event.event.position, own, new_chat, cx);
    }

    /// A panel moves over the window while dragged by its header.
    pub(super) fn on_panel_drag_move(
        &mut self,
        event: &DragMoveEvent<PanelDrag>,
        cx: &mut Context<Self>,
    ) {
        let uid = event.drag(cx).uid;
        self.drag_hover(event.bounds, event.event.position, Some(uid), false, cx);
    }

    /// The drop zone under `pos` while something is dragged over the
    /// surface `b`: never the dragged panel itself (`own`); with
    /// `new_chat`, never the middle of a tool panel.
    fn drag_hover(
        &mut self,
        b: gpui::Bounds<gpui::Pixels>,
        pos: gpui::Point<gpui::Pixels>,
        own: Option<u64>,
        new_chat: bool,
        cx: &mut Context<Self>,
    ) {
        let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
        let inside = b.contains(&pos) && w > 0. && h > 0.;
        let was = (self.dock.dragging, self.dock.hover);
        self.dock.dragging = true;
        let hover = inside
            .then(|| {
                let ux = f32::from(pos.x - b.left()) / w;
                let uy = f32::from(pos.y - b.top()) / h;
                hit_test(&self.panel_rects(), ux, uy)
            })
            .flatten()
            .filter(|(uid, zone, _)| {
                Some(*uid) != own
                    && !(new_chat
                        && *zone == Zone::Centre
                        && matches!(key_for_uid(*uid), PanelKey::Tool(_)))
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

    /// A panel dragged by its header was dropped on the surface.
    pub(super) fn on_panel_drop(
        &mut self,
        drag: &PanelDrag,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hover = self.dock.hover;
        self.end_drag();
        if let Some(Hover { target, zone }) = hover {
            self.move_panel(drag.uid, target, zone, window, cx);
        }
        cx.notify();
    }

    /// Moves the panel `src` to `zone` of panel `target` (the middle swaps
    /// them); it gets the focus.
    pub(super) fn move_panel(
        &mut self,
        src: u64,
        target: u64,
        zone: Zone,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tree) = self.current_dock() else { return };
        if !tree.contains(src) || !tree.contains(target) {
            return;
        }
        self.dock.tree = Some(move_pane(tree, src, target, zone));
        self.panels.sizes.clear();
        match key_for_uid(src) {
            PanelKey::Chat(uid) => {
                if let Some(ix) = self.panes.iter().position(|p| p.uid == uid) {
                    self.focus_pane(ix, window, cx);
                }
            }
            key => self.panels.focus = Some(key),
        }
        self.refresh_pane_headers(cx);
        cx.notify();
    }

    /// Puts `chat_id` at `zone` of panel `target`: a pane on screen moves
    /// (or swaps), a chat from the sidebar gets a new pane beside the
    /// target (or takes a chat pane's place when dropped in its middle).
    pub(super) fn dock_chat(
        &mut self,
        chat_id: &str,
        target: u64,
        zone: Zone,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target_ix = self.panes.iter().position(|p| p.uid == target);
        if !self.chats.iter().any(|c| c.id == chat_id) {
            return;
        }
        let Some(tree) = self.current_dock().filter(|t| t.contains(target)) else { return };
        let (tree, focus) = match self.panes.iter().position(|p| p.chat_id == chat_id) {
            Some(src_ix) => {
                let src = self.panes[src_ix].uid;
                (move_pane(tree, src, target, zone), src_ix)
            }
            None if zone == Zone::Centre => {
                // Takes the target pane (its panel stays where it is); not a
                // tool's.
                let Some(target_ix) = target_ix else { return };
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
        let mut overlay =
            div()
                .id("dock-overlay")
                .absolute()
                .inset_0()
                .on_drop(cx.listener(|this, drag: &ChatDrag, window, cx| {
                    this.on_chat_drop(drag, window, cx)
                }))
                .on_drop(cx.listener(|this, drag: &PanelDrag, window, cx| {
                    this.on_panel_drop(drag, window, cx)
                }));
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
                let rects = self.panel_rects();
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
    fn every_panel_kind_has_its_own_dock_id() {
        let mut seen = HashSet::new();
        for tab in PaneTab::ALL {
            let uid = dock_uid(&PanelKey::Tool(tab));
            assert!(seen.insert(uid), "{tab:?}");
            assert_eq!(key_for_uid(uid), PanelKey::Tool(tab));
        }
        assert_eq!(dock_uid(&PanelKey::Chat(7)), 7);
        assert_eq!(key_for_uid(7), PanelKey::Chat(7));
        // A tool moves like a chat: the terminal from the right to below chat 1.
        let t = Dock::auto(&[1, 2, TOOL_UID_BASE + 4]).unwrap();
        let moved = move_pane(t, TOOL_UID_BASE + 4, 1, Zone::Bottom);
        assert_eq!(moved, row(vec![col(vec![leaf(1), leaf(TOOL_UID_BASE + 4)]), leaf(2)]));
    }

    #[test]
    fn a_layout_tree_becomes_a_dock_tree() {
        let node = pl::tree(3, pl::Arrangement::Grid, true).unwrap();
        // Auto-fit's three: two stacked left, the newest tall on the right.
        let tree = Dock::from_node(&node, &[10, 20, 30]).unwrap();
        assert_eq!(tree, row(vec![col(vec![leaf(10), leaf(20)]), leaf(30)]));
        assert_eq!(Dock::from_node(&Node::Leaf(5), &[1]), None);
    }

    #[test]
    fn the_dock_saves_by_name_and_drops_what_is_gone() {
        let tree = row(vec![leaf(1), col(vec![leaf(TOOL_UID_BASE + 4), leaf(2)])]);
        let name = |uid: u64| match key_for_uid(uid) {
            PanelKey::Chat(1) => Some("c:chat-a".to_string()),
            PanelKey::Chat(2) => Some("c:chat-b".to_string()),
            PanelKey::Tool(tab) => Some(format!("t:{}", tab.key())),
            PanelKey::Chat(_) => None,
        };
        let line = encode_dock(&tree, &name).unwrap();
        assert_eq!(line, "R(c:chat-a,C(t:terminal,c:chat-b))");
        let all = |n: &str| match n {
            "c:chat-a" => Some(1),
            "c:chat-b" => Some(2),
            "t:terminal" => Some(TOOL_UID_BASE + 4),
            _ => None,
        };
        assert_eq!(decode_dock(&line, &all), Some(tree.clone()));
        // chat-b was deleted: its column closes up round the terminal.
        let no_b = |n: &str| if n == "c:chat-b" { None } else { all(n) };
        assert_eq!(decode_dock(&line, &no_b), Some(row(vec![leaf(1), leaf(TOOL_UID_BASE + 4)])));
        // Nothing left, nothing saved, or not a tree.
        assert_eq!(decode_dock(&line, &|_| None), None);
        for bad in ["", "R(", "R(c:a", "R(c:a,)", "X(c:a)", "R(c:a))", "c:a(b"] {
            assert_eq!(decode_dock(bad, &all), None, "{bad:?}");
        }
        // A name that would break the line is not saved.
        assert_eq!(encode_dock(&leaf(1), &|_| Some("a,b".into())), None);
        assert_eq!(encode_dock(&leaf(1), &|_| None), None);
        // A leaf named twice keeps its first place.
        assert_eq!(
            decode_dock("R(c:chat-a,c:chat-b,c:chat-a)", &all),
            Some(row(vec![leaf(1), leaf(2)]))
        );
    }
}
