//! The panel system's pure maths: how open panels tile the working surface
//! (auto-fit by count, or a chosen arrangement), the dividers between them
//! and dragging them, the eased move from old to new rectangles, and the
//! saved panel sets. Everything is in units of the surface (0–1 on both
//! axes), so a window resize never changes a layout.

use std::collections::{BTreeMap, HashMap};
use std::hash::Hash;
use std::time::{Duration, Instant};

/// A rectangle in surface units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Rounding slack for "touches an edge" checks.
pub const EPS: f32 = 1e-4;

impl Rect {
    pub const FULL: Self = Self { x: 0., y: 0., w: 1., h: 1. };

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    /// `a` moved `t` (0–1) of the way to `b`.
    pub fn lerp(a: Self, b: Self, t: f32) -> Self {
        let t = t.clamp(0., 1.);
        let l = |p: f32, q: f32| p + (q - p) * t;
        Self { x: l(a.x, b.x), y: l(a.y, b.y), w: l(a.w, b.w), h: l(a.h, b.h) }
    }

    /// The same rectangle scaled by `s` round its centre.
    pub fn scaled(self, s: f32) -> Self {
        let (w, h) = (self.w * s, self.h * s);
        Self { x: self.x + (self.w - w) / 2., y: self.y + (self.h - h) / 2., w, h }
    }

    pub fn approx_eq(self, other: Self) -> bool {
        (self.x - other.x).abs() < EPS
            && (self.y - other.y).abs() < EPS
            && (self.w - other.w).abs() < EPS
            && (self.h - other.h).abs() < EPS
    }

    /// Which corners of the surface it touches: top-left, top-right,
    /// bottom-right, bottom-left.
    pub fn corners(self) -> [bool; 4] {
        let (left, top) = (self.x < EPS, self.y < EPS);
        let (right, bottom) = (self.right() > 1. - EPS, self.bottom() > 1. - EPS);
        [top && left, top && right, bottom && right, bottom && left]
    }
}

/// The suggested layouts (Organize, the top bar's layout menu).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Arrangement {
    /// Only the focused panel.
    FullFocus,
    /// Every panel in one row.
    SideBySide,
    /// The chat (main panel) tall on the left, the tools stacked right.
    ChatTools,
    /// The newest panel tall on the right (~70 %), the others stacked on
    /// the left (what auto-fit does with three).
    StackNewest,
    /// Rows and columns.
    Grid,
}

/// The left column's share in [`Arrangement::StackNewest`].
pub const STACK_SHARE: f32 = 0.3;

impl Arrangement {
    pub const ALL: [Self; 5] =
        [Self::FullFocus, Self::SideBySide, Self::ChatTools, Self::StackNewest, Self::Grid];

    pub const fn label(self) -> &'static str {
        match self {
            Self::FullFocus => "Full focus",
            Self::SideBySide => "Side by side",
            Self::ChatTools => "Chat + tools",
            Self::StackNewest => "Newest in front",
            Self::Grid => "Grid",
        }
    }

    pub const fn detail(self) -> &'static str {
        match self {
            Self::FullFocus => "Only the focused panel",
            Self::SideBySide => "Every panel in one row",
            Self::ChatTools => "Chat on the left, tools stacked on the right",
            Self::StackNewest => "The newest panel tall on the right, the rest stacked left",
            Self::Grid => "Panels in rows and columns",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::FullFocus => "focus",
            Self::SideBySide => "row",
            Self::ChatTools => "chat-tools",
            Self::StackNewest => "stack-newest",
            Self::Grid => "grid",
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.key() == key)
    }

    /// The suggested layout auto-fit matches for `n` panels.
    pub fn auto_for(n: usize) -> Self {
        match n {
            0 | 1 => Self::FullFocus,
            2 => Self::SideBySide,
            3 => Self::StackNewest,
            _ => Self::Grid,
        }
    }
}

/// Which way a split lays out its children.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// Side by side (vertical dividers).
    Row,
    /// Stacked (horizontal dividers).
    Column,
}

/// A layout tree: panels (by index) and the splits holding them. Split ids
/// are numbered in pre-order, so a tree built twice the same way numbers
/// them the same. `weights` are a split's starting shares (empty: equal).
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Leaf(usize),
    Split { id: usize, axis: Axis, children: Vec<Node>, weights: Vec<f32> },
}

struct Builder {
    next: usize,
}

impl Builder {
    /// A split of `children`, or the child itself when there is only one.
    fn split(&mut self, axis: Axis, children: Vec<Node>) -> Node {
        self.split_weighted(axis, children, Vec::new())
    }

    /// A split whose children start at `weights` (equal when empty).
    fn split_weighted(&mut self, axis: Axis, children: Vec<Node>, weights: Vec<f32>) -> Node {
        if children.len() == 1 {
            return children.into_iter().next().unwrap_or(Node::Leaf(0));
        }
        let id = self.next;
        self.next += 1;
        let children = children.into_iter().map(|c| self.renumber(c)).collect();
        Node::Split { id, axis, children, weights }
    }

    fn renumber(&mut self, node: Node) -> Node {
        match node {
            Node::Leaf(i) => Node::Leaf(i),
            Node::Split { axis, children, weights, .. } => {
                let id = self.next;
                self.next += 1;
                Node::Split {
                    id,
                    axis,
                    children: children.into_iter().map(|c| self.renumber(c)).collect(),
                    weights,
                }
            }
        }
    }

    /// All but the last panel stacked on the left, the last (the newest)
    /// tall on the right.
    fn stack_newest(&mut self, n: usize) -> Node {
        if n <= 1 {
            return Node::Leaf(0);
        }
        let left: Vec<Node> = (0..n - 1).map(Node::Leaf).collect();
        let left = if left.len() == 1 {
            left[0].clone()
        } else {
            Node::Split { id: 0, axis: Axis::Column, children: left, weights: Vec::new() }
        };
        self.split_weighted(
            Axis::Row,
            vec![left, Node::Leaf(n - 1)],
            vec![STACK_SHARE, 1. - STACK_SHARE],
        )
    }

    fn row(&mut self, range: std::ops::Range<usize>) -> Node {
        let leaves = range.map(Node::Leaf).collect();
        self.split(Axis::Row, leaves)
    }

    /// `rows` of the panels from `start`, `per_row` to a row.
    fn rows(&mut self, start: usize, n: usize, per_row: usize) -> Node {
        let mut sizes = Vec::new();
        let mut i = start;
        while i < n {
            sizes.push(per_row.min(n - i));
            i += per_row;
        }
        self.rows_sized(start, &sizes)
    }

    /// Rows of the panels from `start`, `sizes[r]` in row `r`.
    fn rows_sized(&mut self, start: usize, sizes: &[usize]) -> Node {
        let mut rows = Vec::new();
        let mut i = start;
        for size in sizes {
            let end = i + size;
            rows.push(Node::Split {
                id: 0,
                axis: Axis::Row,
                children: (i..end).map(Node::Leaf).collect(),
                weights: Vec::new(),
            });
            i = end;
        }
        // Single-panel rows are leaves, not splits.
        let rows = rows
            .into_iter()
            .map(|r| match r {
                Node::Split { children, .. } if children.len() == 1 => children[0].clone(),
                other => other,
            })
            .collect();
        self.split(Axis::Column, rows)
    }
}

/// How many panels go in each row when `n` panels tile by count (four and
/// more): two, three or four columns up to eight panels, then about as
/// many columns as rows; the rows differ by at most one panel, the fuller
/// ones on top. Any `n` fits: there is no cap on panels.
pub fn balanced_rows(n: usize) -> Vec<usize> {
    if n == 0 {
        return Vec::new();
    }
    let cols = match n {
        1 => 1,
        2..=4 => 2,
        5 | 6 => 3,
        7 | 8 => 4,
        _ => (n as f32).sqrt().ceil() as usize,
    };
    let rows = n.div_ceil(cols);
    let (base, extra) = (n / rows, n % rows);
    (0..rows).map(|r| base + usize::from(r < extra)).collect()
}

/// The smallest a tiled panel gets in Multi-chat before the surface
/// scrolls instead of shrinking it further (a chat stays readable and its
/// composer usable at this size).
pub const FIT_MIN_W: f32 = 320.;
pub const FIT_MIN_H: f32 = 240.;

/// Panels tiled to the surface's size: `rows[r]` panels in row `r`, of
/// which `visible_rows` fill the surface's height; the rest are below and
/// the surface scrolls to them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fit {
    pub rows: Vec<usize>,
    pub visible_rows: usize,
}

impl Fit {
    /// How many surface heights the panels take (1 when all are in view).
    pub fn scale(&self) -> f32 {
        (self.rows.len() as f32 / self.visible_rows.max(1) as f32).max(1.)
    }

    /// The panels are taller in total than the surface.
    pub fn scrolls(&self) -> bool {
        self.rows.len() > self.visible_rows
    }
}

/// How many panels fit on a surface of `w`×`h` px at their minimum size
/// (`FIT_MIN_W`×`FIT_MIN_H`): at least one column and one row.
#[cfg(test)]
pub fn fit_limit(w: f32, h: f32) -> (usize, usize) {
    fit_limit_min(w, h, FIT_MIN_W, FIT_MIN_H)
}

/// [`fit_limit`] for panels that may get as small as `min_w`×`min_h`.
pub fn fit_limit_min(w: f32, h: f32, min_w: f32, min_h: f32) -> (usize, usize) {
    let cols = ((w / min_w).floor() as usize).max(1);
    let rows = ((h / min_h).floor() as usize).max(1);
    (cols, rows)
}

/// `n` panels spread over `rows` rows, the fuller rows on top, differing by
/// at most one.
fn spread(n: usize, rows: usize) -> Vec<usize> {
    let rows = rows.clamp(1, n.max(1));
    let (base, extra) = (n / rows, n % rows);
    (0..rows).map(|r| base + usize::from(r < extra)).collect()
}

/// Tiles `n` panels on a `w`×`h` px surface, aware of its size (`None`
/// until the surface has been measured). Up to what fits at the minimum
/// size the panels share the surface (the balanced rows by count when they
/// fit, else the column count that leaves each panel the most room); past
/// that, as many columns as fit, full rows, the panels kept at a usable
/// height, and the surface scrolls.
pub fn fit_grid(n: usize, w: f32, h: f32) -> Option<Fit> {
    fit_grid_min(n, w, h, FIT_MIN_W, FIT_MIN_H)
}

/// [`fit_grid`] for panels that may get as small as `min_w`×`min_h` (the
/// dense grid's small tiles).
pub fn fit_grid_min(n: usize, w: f32, h: f32, min_w: f32, min_h: f32) -> Option<Fit> {
    if n == 0 || w < 1. || h < 1. {
        return None;
    }
    let (max_cols, max_rows) = fit_limit_min(w, h, min_w, min_h);
    if n > max_cols * max_rows {
        let mut rows = vec![max_cols; n / max_cols];
        if !n.is_multiple_of(max_cols) {
            rows.push(n % max_cols);
        }
        return Some(Fit { rows, visible_rows: max_rows });
    }
    let balanced = balanced_rows(n);
    let widest = balanced.iter().copied().max().unwrap_or(1);
    if widest <= max_cols && balanced.len() <= max_rows {
        let visible_rows = balanced.len();
        return Some(Fit { rows: balanced, visible_rows });
    }
    // The column count whose panels have the most room relative to the
    // minimum size.
    let room = |cols: usize| {
        let rows = n.div_ceil(cols);
        (w / cols as f32 / min_w).min(h / rows as f32 / min_h)
    };
    let cols = (1..=max_cols)
        .filter(|c| n.div_ceil(*c) <= max_rows)
        .max_by(|a, b| room(*a).total_cmp(&room(*b)))
        .unwrap_or(max_cols);
    let rows = spread(n, n.div_ceil(cols));
    let visible_rows = rows.len();
    Some(Fit { rows, visible_rows })
}

/// The tree for rows of panels, `rows[r]` in row `r`.
pub fn tree_rows(rows: &[usize]) -> Option<Node> {
    if rows.iter().sum::<usize>() == 0 {
        return None;
    }
    let mut b = Builder { next: 0 };
    Some(b.rows_sized(0, rows))
}

/// The share of the surface's width the tools take beside a dense grid of
/// chats (the tools keep a usable size while the chats shrink to tiles).
pub const DENSE_TOOLS_SHARE: f32 = 0.34;

/// The tree for a dense grid: the chats (panels `0..`) in `rows` on the
/// left, and the `tools` panels after them stacked in a column of their
/// own on the right.
pub fn tree_dense(rows: &[usize], tools: usize) -> Option<Node> {
    let chats: usize = rows.iter().sum();
    if chats == 0 {
        return None;
    }
    let mut b = Builder { next: 0 };
    let grid = b.rows_sized(0, rows);
    if tools == 0 {
        return Some(grid);
    }
    let column = b.split(Axis::Column, (chats..chats + tools).map(Node::Leaf).collect());
    Some(b.split_weighted(
        Axis::Row,
        vec![grid, column],
        vec![1. - DENSE_TOOLS_SHARE, DENSE_TOOLS_SHARE],
    ))
}

/// The tree for `n` panels: auto-fit (`auto`) by count, else `arrangement`.
/// Panel 0 is the main one (the chat). Full focus shows one panel; the
/// caller passes only that one.
pub fn tree(n: usize, arrangement: Arrangement, auto: bool) -> Option<Node> {
    if n == 0 {
        return None;
    }
    let mut b = Builder { next: 0 };
    let node = if auto {
        match n {
            1 => Node::Leaf(0),
            2 => b.row(0..2),
            3 => b.stack_newest(3),
            _ => b.rows_sized(0, &balanced_rows(n)),
        }
    } else {
        match arrangement {
            Arrangement::FullFocus => Node::Leaf(0),
            Arrangement::SideBySide => b.row(0..n),
            Arrangement::ChatTools => {
                if n == 1 {
                    Node::Leaf(0)
                } else {
                    let tools: Vec<Node> = (1..n).map(Node::Leaf).collect();
                    let right = if tools.len() == 1 {
                        tools[0].clone()
                    } else {
                        Node::Split {
                            id: 0,
                            axis: Axis::Column,
                            children: tools,
                            weights: Vec::new(),
                        }
                    };
                    b.split(Axis::Row, vec![Node::Leaf(0), right])
                }
            }
            Arrangement::StackNewest => b.stack_newest(n),
            Arrangement::Grid => {
                let cols = (n as f32).sqrt().ceil() as usize;
                b.rows(0, n, cols.max(1))
            }
        }
    };
    Some(node)
}

/// The share each child of each split takes (by split id); missing or
/// mismatched entries mean equal shares.
pub type Sizes = BTreeMap<usize, Vec<f32>>;

/// A boundary between two neighbouring children of a split.
#[derive(Debug, Clone, PartialEq)]
pub struct Divider {
    pub split: usize,
    /// Between child `index` and `index + 1`.
    pub index: usize,
    /// How many children the split has.
    pub count: usize,
    pub axis: Axis,
    /// The whole split's rectangle.
    pub area: Rect,
    /// Where the boundary is, along the axis (surface units).
    pub at: f32,
    /// The shares the split's children take now.
    pub shares: Vec<f32>,
}

impl Divider {
    /// The thin strip of the boundary (zero thick).
    pub fn line(&self) -> Rect {
        match self.axis {
            Axis::Row => Rect { x: self.at, y: self.area.y, w: 0., h: self.area.h },
            Axis::Column => Rect { x: self.area.x, y: self.at, w: self.area.w, h: 0. },
        }
    }
}

/// The shares a split's children take: the saved ones when they fit, else
/// the split's own `weights`, else equal.
pub fn fractions(sizes: &Sizes, id: usize, count: usize, weights: &[f32]) -> Vec<f32> {
    let valid = |f: &[f32]| f.len() == count && f.iter().all(|v| *v > 0. && v.is_finite());
    let normal = |f: &[f32]| -> Vec<f32> {
        let sum: f32 = f.iter().sum();
        f.iter().map(|v| v / sum).collect()
    };
    match sizes.get(&id) {
        Some(f) if valid(f) => normal(f),
        _ if valid(weights) => normal(weights),
        _ => vec![1. / count as f32; count],
    }
}

/// Lays out `node` in the surface: each panel's rectangle (by index; `n`
/// slots) and every divider.
pub fn layout(node: &Node, n: usize, sizes: &Sizes) -> (Vec<Rect>, Vec<Divider>) {
    let mut rects = vec![Rect::FULL; n];
    let mut dividers = Vec::new();
    place(node, Rect::FULL, sizes, &mut rects, &mut dividers);
    (rects, dividers)
}

fn place(node: &Node, area: Rect, sizes: &Sizes, rects: &mut [Rect], dividers: &mut Vec<Divider>) {
    match node {
        Node::Leaf(i) => {
            if let Some(slot) = rects.get_mut(*i) {
                *slot = area;
            }
        }
        Node::Split { id, axis, children, weights } => {
            let shares = fractions(sizes, *id, children.len(), weights);
            let mut offset = 0.;
            for (ix, (child, share)) in children.iter().zip(&shares).enumerate() {
                let sub = match axis {
                    Axis::Row => Rect { x: area.x + offset * area.w, w: share * area.w, ..area },
                    Axis::Column => Rect { y: area.y + offset * area.h, h: share * area.h, ..area },
                };
                offset += share;
                if ix + 1 < children.len() {
                    let at = match axis {
                        Axis::Row => sub.right(),
                        Axis::Column => sub.bottom(),
                    };
                    dividers.push(Divider {
                        split: *id,
                        index: ix,
                        count: children.len(),
                        axis: *axis,
                        area,
                        at,
                        shares: shares.clone(),
                    });
                }
                place(child, sub, sizes, rects, dividers);
            }
        }
    }
}

/// The shares after dragging the boundary after child `index` to `at`
/// (a share of the split, 0–1). Only the two neighbours change, and each
/// keeps at least `min` (when both cannot, they split their room evenly).
pub fn set_boundary(fracs: &[f32], index: usize, at: f32, min: f32) -> Vec<f32> {
    let mut out = fracs.to_vec();
    if index + 1 >= fracs.len() {
        return out;
    }
    let start: f32 = fracs[..index].iter().sum();
    let end = start + fracs[index] + fracs[index + 1];
    let at =
        if start + min > end - min { (start + end) / 2. } else { at.clamp(start + min, end - min) };
    out[index] = at - start;
    out[index + 1] = end - at;
    out
}

/// Fast start, gentle stop.
pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    1. - (1. - t).powi(3)
}

/// How much smaller a panel starts when it appears (and ends when it goes).
const ENTER_SCALE: f32 = 0.96;

/// One panel as drawn in a frame of a re-layout.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame<K> {
    pub key: K,
    /// Where it is now.
    pub rect: Rect,
    /// Where it is going (its content is laid out at this size).
    pub target: Rect,
    pub opacity: f32,
    /// It was closed and is fading out.
    pub leaving: bool,
}

/// Moves panels from their old rectangles to new ones over `duration`.
#[derive(Debug, Clone)]
pub struct Animator<K> {
    target: Vec<(K, Rect)>,
    from: HashMap<K, Rect>,
    leaving: Vec<(K, Rect)>,
    since: Option<Instant>,
    duration: Duration,
}

impl<K: Clone + Eq + Hash> Animator<K> {
    pub fn new(duration: Duration) -> Self {
        Self {
            target: Vec::new(),
            from: HashMap::new(),
            leaving: Vec::new(),
            since: None,
            duration,
        }
    }

    fn t(&self, now: Instant) -> f32 {
        let Some(since) = self.since else { return 1. };
        let elapsed = now.saturating_duration_since(since).as_secs_f32();
        (elapsed / self.duration.as_secs_f32().max(1e-3)).min(1.)
    }

    pub fn is_animating(&self, now: Instant) -> bool {
        self.since.is_some() && self.t(now) < 1.
    }

    /// The layout to move to. With `animate` off (no motion, a divider
    /// drag, the first layout) it is taken at once.
    pub fn set_target(&mut self, target: Vec<(K, Rect)>, now: Instant, animate: bool) {
        let same = target.len() == self.target.len()
            && target.iter().zip(&self.target).all(|(a, b)| a.0 == b.0 && a.1.approx_eq(b.1));
        if same {
            if !self.is_animating(now) {
                self.since = None;
                self.leaving.clear();
            }
            return;
        }
        if !animate || self.target.is_empty() {
            self.target = target;
            self.from.clear();
            self.leaving.clear();
            self.since = None;
            return;
        }
        // Start from wherever everything is drawn right now.
        let frames = self.frames(now);
        let from: HashMap<K, Rect> =
            frames.iter().filter(|f| !f.leaving).map(|f| (f.key.clone(), f.rect)).collect();
        let leaving = frames
            .into_iter()
            .filter(|f| !target.iter().any(|(k, _)| *k == f.key))
            .map(|f| (f.key, f.rect))
            .collect();
        self.from = from;
        self.leaving = leaving;
        self.target = target;
        self.since = Some(now);
    }

    /// Every panel's place and opacity at `now`: the open ones, then the
    /// ones fading out.
    pub fn frames(&self, now: Instant) -> Vec<Frame<K>> {
        let t = self.t(now);
        let e = ease_out_cubic(t);
        let moving = self.since.is_some() && t < 1.;
        let mut out: Vec<Frame<K>> = self
            .target
            .iter()
            .map(|(key, to)| {
                let (rect, opacity) = match (moving, self.from.get(key)) {
                    (false, _) => (*to, 1.),
                    (true, Some(from)) => (Rect::lerp(*from, *to, e), 1.),
                    (true, None) => (Rect::lerp(to.scaled(ENTER_SCALE), *to, e), e),
                };
                Frame { key: key.clone(), rect, target: *to, opacity, leaving: false }
            })
            .collect();
        if moving {
            out.extend(self.leaving.iter().map(|(key, r)| Frame {
                key: key.clone(),
                rect: Rect::lerp(*r, r.scaled(ENTER_SCALE), e),
                target: *r,
                opacity: 1. - e,
                leaving: true,
            }));
        }
        out
    }
}

/// What is remembered of a project's panels: the open tools (by name),
/// the layout, the dragged sizes and whether the right card column shows.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedPanels {
    pub tools: Vec<String>,
    pub arrangement: Arrangement,
    pub auto_fit: bool,
    pub sizes: Sizes,
    /// The right card column (Environment, Context, Changes) is shown.
    pub right: bool,
    /// The user's arrangement (`dock::encode_dock`, panels by name); empty
    /// when tiled by count.
    pub dock: String,
}

impl Default for SavedPanels {
    fn default() -> Self {
        Self {
            tools: Vec::new(),
            arrangement: Arrangement::ChatTools,
            auto_fit: true,
            sizes: Sizes::new(),
            right: true,
            dock: String::new(),
        }
    }
}

impl SavedPanels {
    /// One line: `v1;auto=1;layout=grid;tools=terminal,diff;sizes=0:0.4/0.6;right=1`
    /// and `;dock=R(c:id,t:terminal)` when arranged (lines saved before
    /// `right` existed read as shown).
    pub fn encode(&self) -> String {
        let sizes: Vec<String> = self
            .sizes
            .iter()
            .map(|(id, f)| {
                let f: Vec<String> = f.iter().map(|v| format!("{v:.4}")).collect();
                format!("{id}:{}", f.join("/"))
            })
            .collect();
        let mut line = format!(
            "v1;auto={};layout={};tools={};sizes={};right={}",
            u8::from(self.auto_fit),
            self.arrangement.key(),
            self.tools.join(","),
            sizes.join(","),
            u8::from(self.right)
        );
        if !self.dock.is_empty() && !self.dock.contains(';') {
            line.push_str(";dock=");
            line.push_str(&self.dock);
        }
        line
    }

    /// The line [`encode`](Self::encode) wrote; `None` for anything else.
    pub fn decode(line: &str) -> Option<Self> {
        let mut parts = line.trim().split(';');
        if parts.next()? != "v1" {
            return None;
        }
        let mut saved = Self::default();
        for part in parts {
            let (key, value) = part.split_once('=')?;
            match key {
                "auto" => saved.auto_fit = value == "1",
                "right" => saved.right = value == "1",
                "dock" => saved.dock = value.to_string(),
                "layout" => saved.arrangement = Arrangement::parse(value)?,
                "tools" => {
                    saved.tools =
                        value.split(',').filter(|t| !t.is_empty()).map(str::to_string).collect();
                }
                "sizes" => {
                    for entry in value.split(',').filter(|e| !e.is_empty()) {
                        let (id, fracs) = entry.split_once(':')?;
                        let fracs: Option<Vec<f32>> = fracs
                            .split('/')
                            .map(|v| v.parse::<f32>().ok().filter(|v| v.is_finite() && *v > 0.))
                            .collect();
                        saved.sizes.insert(id.parse().ok()?, fracs?);
                    }
                }
                _ => {}
            }
        }
        Some(saved)
    }
}

/// A project's named panel sets (Organize › Workspace), one per line:
/// `name<TAB>encoded`.
pub fn encode_sets(sets: &[(String, SavedPanels)]) -> String {
    sets.iter()
        .map(|(name, saved)| format!("{}\t{}", clean_name(name), saved.encode()))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn decode_sets(text: &str) -> Vec<(String, SavedPanels)> {
    text.lines()
        .filter_map(|line| {
            let (name, saved) = line.split_once('\t')?;
            Some((name.to_string(), SavedPanels::decode(saved)?))
        })
        .collect()
}

/// A set's name on one line, without tabs.
pub fn clean_name(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rects(n: usize) -> Vec<Rect> {
        let node = tree(n, Arrangement::Grid, true).unwrap();
        layout(&node, n, &Sizes::new()).0
    }

    fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn a_dense_grid_keeps_the_tools_in_a_column_of_their_own() {
        // Four chats in two rows, a Browser and a Terminal beside them.
        let node = tree_dense(&[2, 2], 2).unwrap();
        let rects = layout(&node, 6, &Sizes::new()).0;
        let grid_w = 1. - DENSE_TOOLS_SHARE;
        assert!(same(&rects[..1], &[r(0., 0., grid_w / 2., 0.5)]));
        assert!(same(&rects[3..4], &[r(grid_w / 2., 0.5, grid_w / 2., 0.5)]));
        assert!(same(
            &rects[4..],
            &[r(grid_w, 0., DENSE_TOOLS_SHARE, 0.5), r(grid_w, 0.5, DENSE_TOOLS_SHARE, 0.5)]
        ));
        // No tools: the chats take the whole surface.
        let rects = layout(&tree_dense(&[2, 2], 0).unwrap(), 4, &Sizes::new()).0;
        assert!(same(&rects[1..2], &[r(0.5, 0., 0.5, 0.5)]));
        assert_eq!(tree_dense(&[], 1), None);
    }

    fn same(a: &[Rect], b: &[Rect]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(p, q)| p.approx_eq(*q))
    }

    /// Every panel inside the surface, none overlapping, and together
    /// they cover it.
    fn tiles(rects: &[Rect]) -> bool {
        let area: f32 = rects.iter().map(|r| r.w * r.h).sum();
        let inside = rects
            .iter()
            .all(|r| r.x >= -EPS && r.y >= -EPS && r.right() <= 1. + EPS && r.bottom() <= 1. + EPS);
        let apart = rects.iter().enumerate().all(|(i, a)| {
            rects[i + 1..].iter().all(|b| {
                let w = (a.right().min(b.right()) - a.x.max(b.x)).max(0.);
                let h = (a.bottom().min(b.bottom()) - a.y.max(b.y)).max(0.);
                w * h < EPS
            })
        });
        inside && apart && (area - 1.).abs() < 1e-3
    }

    #[test]
    fn auto_fit_tiles_one_to_eight_panels() {
        assert!(same(&rects(1), &[Rect::FULL]));
        assert!(same(&rects(2), &[r(0., 0., 0.5, 1.), r(0.5, 0., 0.5, 1.)]));
        // Two stacked on the left (30 %), the newest tall on the right.
        assert!(same(&rects(3), &[r(0., 0., 0.3, 0.5), r(0., 0.5, 0.3, 0.5), r(0.3, 0., 0.7, 1.)]));
        // 2 × 2.
        assert!(same(
            &rects(4),
            &[
                r(0., 0., 0.5, 0.5),
                r(0.5, 0., 0.5, 0.5),
                r(0., 0.5, 0.5, 0.5),
                r(0.5, 0.5, 0.5, 0.5)
            ]
        ));
        // Three columns, two rows; five leaves two wider panels below.
        let third = 1. / 3.;
        let five = rects(5);
        assert!(five[0].approx_eq(r(0., 0., third, 0.5)));
        assert!(five[4].approx_eq(r(0.5, 0.5, 0.5, 0.5)));
        let six = rects(6);
        assert!(six[5].approx_eq(r(2. * third, 0.5, third, 0.5)));
        // More: rows of four.
        let seven = rects(7);
        assert!(seven[3].approx_eq(r(0.75, 0., 0.25, 0.5)));
        assert!(seven[6].approx_eq(r(2. * third, 0.5, third, 0.5)));
        let eight = rects(8);
        assert!(eight[7].approx_eq(r(0.75, 0.5, 0.25, 0.5)));
        for n in 1..=8 {
            assert!(tiles(&rects(n)), "{n} panels do not tile the surface");
        }
        assert!(tree(0, Arrangement::Grid, true).is_none());
    }

    #[test]
    fn the_fit_follows_the_screen_and_scrolls_past_it() {
        // Unmeasured: no fit (the count-based tiling is used).
        assert_eq!(fit_grid(5, 0., 0.), None);
        // A 1600×960 surface holds 5×4 panels at the minimum size.
        assert_eq!(fit_limit(1600., 960.), (5, 4));
        // Few panels: the balanced rows by count.
        assert_eq!(fit_grid(4, 1600., 960.).unwrap().rows, [2, 2]);
        assert!(!fit_grid(20, 1600., 960.).unwrap().scrolls());
        // 16 on a big screen still share it.
        let f = fit_grid(16, 1600., 960.).unwrap();
        assert!(!f.scrolls(), "{f:?}");
        assert_eq!(f.rows.iter().sum::<usize>(), 16);
        // A small window: 9 panels need three columns, two fit, so they
        // go two wide and the rows fit the height.
        let f = fit_grid(4, 700., 960.).unwrap();
        assert_eq!(f.rows, [2, 2]);
        let f = fit_grid(6, 700., 960.).unwrap();
        assert!(f.rows.iter().all(|r| *r <= 2), "{f:?}");
        assert!(!f.scrolls());
        // Past the limit: full rows as wide as fit, scrolling.
        let f = fit_grid(23, 1600., 960.).unwrap();
        assert_eq!(f.rows, [5, 5, 5, 5, 3]);
        assert_eq!(f.visible_rows, 4);
        assert!(f.scrolls());
        assert!((f.scale() - 1.25).abs() < 1e-6);
        // Any count, any size: every panel placed, never narrower or
        // shorter than the minimum when scrolling.
        for (w, h) in [(700., 500.), (1100., 680.), (1600., 960.), (2500., 1350.)] {
            let (cols, rows) = fit_limit(w, h);
            for n in 1..=60 {
                let f = fit_grid(n, w, h).unwrap();
                assert_eq!(f.rows.iter().sum::<usize>(), n, "{n} at {w}x{h}");
                assert!(f.rows.iter().all(|r| *r <= cols), "{n} at {w}x{h}: {f:?}");
                assert_eq!(f.scrolls(), n > cols * rows, "{n} at {w}x{h}: {f:?}");
                if f.scrolls() {
                    assert!(h / f.visible_rows as f32 >= FIT_MIN_H - 0.5);
                }
                let node = tree_rows(&f.rows).unwrap();
                let (rects, _) = layout(&node, n, &Sizes::new());
                assert!(tiles(&rects), "{n} at {w}x{h} do not tile");
            }
        }
    }

    #[test]
    fn any_number_of_panels_tiles_in_balanced_rows() {
        assert_eq!(balanced_rows(0), Vec::<usize>::new());
        assert_eq!(balanced_rows(4), [2, 2]);
        assert_eq!(balanced_rows(5), [3, 2]);
        assert_eq!(balanced_rows(7), [4, 3]);
        assert_eq!(balanced_rows(9), [3, 3, 3]);
        assert_eq!(balanced_rows(10), [4, 3, 3]);
        assert_eq!(balanced_rows(13), [4, 3, 3, 3]);
        for n in 1..=40 {
            let rows = balanced_rows(n);
            assert_eq!(rows.iter().sum::<usize>(), n, "{n}");
            let (lo, hi) = (rows.iter().min().unwrap(), rows.iter().max().unwrap());
            assert!(hi - lo <= 1, "{n}: {rows:?}");
            // About square: never far more rows than columns or the reverse.
            assert!(rows.len() <= *hi + 1 && *hi <= rows.len() + 3, "{n}: {rows:?}");
            assert!(tiles(&rects(n)), "{n} panels do not tile the surface");
        }
    }

    #[test]
    fn arrangements_lay_out_as_named() {
        let lay = |n, a| layout(&tree(n, a, false).unwrap(), n, &Sizes::new()).0;
        assert!(same(&lay(1, Arrangement::FullFocus), &[Rect::FULL]));
        let row = lay(3, Arrangement::SideBySide);
        assert!(row[2].approx_eq(r(2. / 3., 0., 1. / 3., 1.)));
        let chat = lay(4, Arrangement::ChatTools);
        assert!(chat[0].approx_eq(r(0., 0., 0.5, 1.)));
        assert!(chat[3].approx_eq(r(0.5, 2. / 3., 0.5, 1. / 3.)));
        assert!(same(&lay(2, Arrangement::ChatTools), &[r(0., 0., 0.5, 1.), r(0.5, 0., 0.5, 1.)]));
        let grid = lay(5, Arrangement::Grid);
        assert!(
            grid[4].approx_eq(r(1. / 3., 0.5, 1. / 3., 0.5))
                || grid[4].approx_eq(r(0.5, 0.5, 0.5, 0.5))
        );
        for a in Arrangement::ALL {
            for n in 1..=8 {
                let count = if a == Arrangement::FullFocus { 1 } else { n };
                assert!(tiles(&lay(count, a)), "{a:?} with {n}");
            }
        }
        assert_eq!(Arrangement::auto_for(3), Arrangement::StackNewest);
        // Newest in front: the last panel tall on the right at any count.
        let stack = lay(4, Arrangement::StackNewest);
        assert!(stack[3].approx_eq(r(0.3, 0., 0.7, 1.)));
        assert!(stack[1].approx_eq(r(0., 1. / 3., 0.3, 1. / 3.)));
        assert!(same(
            &lay(2, Arrangement::StackNewest),
            &[r(0., 0., 0.3, 1.), r(0.3, 0., 0.7, 1.)]
        ));
        for a in Arrangement::ALL {
            assert_eq!(Arrangement::parse(a.key()), Some(a));
        }
        assert_eq!(Arrangement::auto_for(7), Arrangement::Grid);
    }

    #[test]
    fn split_ids_are_stable_and_dividers_sit_between_panels() {
        let node = tree(3, Arrangement::Grid, true).unwrap();
        assert_eq!(node, tree(3, Arrangement::Grid, true).unwrap());
        let (_, dividers) = layout(&node, 3, &Sizes::new());
        assert_eq!(dividers.len(), 2);
        assert_eq!(dividers[0].axis, Axis::Row);
        assert!((dividers[0].at - 0.3).abs() < EPS);
        assert!((dividers[0].shares[0] - 0.3).abs() < EPS);
        assert_eq!(dividers[1].axis, Axis::Column);
        assert!(dividers[1].line().approx_eq(r(0., 0.5, 0.3, 0.)));
        // Saved sizes move the boundary; mismatched ones are ignored.
        let mut sizes = Sizes::new();
        sizes.insert(dividers[0].split, vec![0.6, 0.4]);
        sizes.insert(dividers[1].split, vec![1.]);
        let (rects, moved) = layout(&node, 3, &sizes);
        assert!(rects[0].approx_eq(r(0., 0., 0.6, 0.5)));
        assert!(rects[2].approx_eq(r(0.6, 0., 0.4, 1.)));
        assert!((moved[0].shares[1] - 0.4).abs() < EPS);
        // Without saved sizes a split falls back to its weights, then equal.
        assert_eq!(fractions(&Sizes::new(), 9, 2, &[1., 3.]), vec![0.25, 0.75]);
        assert_eq!(fractions(&Sizes::new(), 9, 2, &[1.]), vec![0.5, 0.5]);
    }

    #[test]
    fn dragging_a_divider_clamps_to_the_minimum() {
        let f = [0.25, 0.25, 0.5];
        let moved = set_boundary(&f, 0, 0.4, 0.1);
        assert!((moved[0] - 0.4).abs() < EPS && (moved[1] - 0.1).abs() < EPS);
        assert!((moved[2] - 0.5).abs() < EPS);
        // Past a neighbour's minimum: stopped there.
        let moved = set_boundary(&f, 1, 0.99, 0.1);
        assert!((moved[1] - 0.65).abs() < EPS && (moved[2] - 0.1).abs() < EPS);
        let moved = set_boundary(&f, 0, -1., 0.1);
        assert!((moved[0] - 0.1).abs() < EPS && (moved[1] - 0.4).abs() < EPS);
        // Too little room for both minimums: an even split.
        let moved = set_boundary(&[0.1, 0.1, 0.8], 0, 0.02, 0.2);
        assert!((moved[0] - 0.1).abs() < EPS && (moved[1] - 0.1).abs() < EPS);
        // The total never changes; a bad index changes nothing.
        assert!((set_boundary(&f, 1, 0.3, 0.05).iter().sum::<f32>() - 1.).abs() < EPS);
        assert_eq!(set_boundary(&f, 2, 0.5, 0.1), f.to_vec());
    }

    #[test]
    fn rects_interpolate_with_ease_out() {
        let a = r(0., 0., 1., 1.);
        let b = r(0.5, 0., 0.5, 1.);
        assert!(Rect::lerp(a, b, 0.).approx_eq(a));
        assert!(Rect::lerp(a, b, 1.).approx_eq(b));
        assert!(Rect::lerp(a, b, 0.5).approx_eq(r(0.25, 0., 0.75, 1.)));
        assert!(Rect::lerp(a, b, 7.).approx_eq(b));
        assert!(ease_out_cubic(0.).abs() < 1e-6 && (ease_out_cubic(1.) - 1.).abs() < 1e-6);
        assert!(ease_out_cubic(0.5) > 0.5);
        assert!(r(0., 0., 1., 1.).scaled(0.5).approx_eq(r(0.25, 0.25, 0.5, 0.5)));
        assert_eq!(r(0., 0., 1., 1.).corners(), [true; 4]);
        assert_eq!(r(0.5, 0., 0.5, 0.5).corners(), [false, true, false, false]);
    }

    #[test]
    fn panels_move_from_old_to_new_places() {
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        let mut anim: Animator<&str> = Animator::new(ms(200));
        // The first layout is taken at once.
        anim.set_target(vec![("chat", Rect::FULL)], t0, true);
        assert!(!anim.is_animating(t0));
        // A second panel: the chat shrinks, the new one fades in.
        let two = vec![("chat", r(0., 0., 0.5, 1.)), ("term", r(0.5, 0., 0.5, 1.))];
        anim.set_target(two.clone(), t0, true);
        let mid = anim.frames(t0 + ms(100));
        assert!(anim.is_animating(t0 + ms(100)));
        assert!(mid[0].rect.w < 1. && mid[0].rect.w > 0.5, "{:?}", mid[0].rect);
        assert!(mid[1].opacity > 0. && mid[1].opacity < 1.);
        assert!(mid[1].target.approx_eq(two[1].1));
        let end = anim.frames(t0 + ms(250));
        assert!(end[0].rect.approx_eq(two[0].1) && end[1].opacity == 1.);
        assert!(!anim.is_animating(t0 + ms(250)));
        // Closing it: it fades out where it was, the chat grows back.
        let t1 = t0 + ms(300);
        anim.set_target(vec![("chat", Rect::FULL)], t1, true);
        let frames = anim.frames(t1 + ms(50));
        assert_eq!(frames.len(), 2);
        assert!(frames[1].leaving && frames[1].opacity < 1.);
        assert_eq!(anim.frames(t1 + ms(300)).len(), 1);
        // A change mid-way starts from where things are drawn.
        let t2 = t1 + ms(400);
        anim.set_target(two.clone(), t2, true);
        let drawn = anim.frames(t2 + ms(100))[0].rect;
        anim.set_target(vec![("chat", Rect::FULL)], t2 + ms(100), true);
        assert!(anim.frames(t2 + ms(100))[0].rect.approx_eq(drawn));
        // Without motion: no in-between frames.
        anim.set_target(two, t2 + ms(200), false);
        assert!(!anim.is_animating(t2 + ms(200)));
        assert_eq!(anim.frames(t2 + ms(200)).len(), 2);
    }

    #[test]
    fn saved_panels_round_trip() {
        let mut sizes = Sizes::new();
        sizes.insert(0, vec![0.4, 0.6]);
        sizes.insert(2, vec![0.25, 0.25, 0.5]);
        let saved = SavedPanels {
            tools: vec!["terminal".into(), "diff".into()],
            arrangement: Arrangement::Grid,
            auto_fit: false,
            sizes,
            right: false,
            dock: "R(c:chat-a,t:terminal)".into(),
        };
        let line = saved.encode();
        assert!(line.ends_with(";dock=R(c:chat-a,t:terminal)"), "{line}");
        assert_eq!(SavedPanels::decode(&line), Some(saved.clone()));
        assert_eq!(
            SavedPanels::decode(&SavedPanels::default().encode()),
            Some(SavedPanels::default())
        );
        // Older lines (no `right`) show the card column.
        assert!(SavedPanels::decode("v1;auto=1;layout=grid;tools=;sizes=").unwrap().right);
        for bad in ["", "v2;auto=1", "v1;layout=nope", "v1;sizes=0:a/b", "v1;sizes=x:0.5"] {
            assert_eq!(SavedPanels::decode(bad), None, "{bad:?}");
        }
        let sets =
            vec![("Review\tmode".to_string(), saved), ("Plain".into(), SavedPanels::default())];
        let text = encode_sets(&sets);
        let back = decode_sets(&text);
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].0, "Review mode");
        assert_eq!(back[0].1, sets[0].1);
        assert_eq!(back[1], sets[1]);
    }
}
