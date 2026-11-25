//! The chat graph: sub-chats hang under their parent like a commit graph.
//! A rail runs down from the parent's dot through its children; each child
//! gets a short curved branch from the rail into its own dot. Lanes are by
//! depth: a chat at depth `d` has its dot on lane `d`.
//!
//! [`layout`] is pure: from the visible rows' depths it works out, row by
//! row, which rails pass through, where branches start and end, and whether
//! the row's own rail continues down. [`paint_row`] strokes one row's part
//! with GPUI paths, so each row can draw itself (and a new child's branch
//! can draw itself in with [`draw_in`]).

use std::time::{Duration, Instant};

use gpui::{Bounds, PathBuilder, Pixels, Rgba, Window, point, px};

/// Distance between lanes.
pub const LANE_W: f32 = 14.;
/// Where lane 0's centre sits from the row's left edge.
pub const LANE_X0: f32 = 13.;
/// Radius of a node dot.
pub const DOT_R: f32 = 3.5;
/// Radius of a branch's curve.
pub const CURVE_R: f32 = 6.;
/// Line width.
pub const LINE_W: f32 = 1.5;
/// How long a new branch takes to draw itself in.
pub const DRAW_IN: Duration = Duration::from_millis(250);
/// How long a parent's children take to fold open or shut.
pub const FOLD: Duration = Duration::from_millis(200);

/// One visible row's share of the graph.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RowGraph {
    pub depth: usize,
    /// Lanes whose rail passes straight through this row (an ancestor has
    /// more children below).
    pub through: Vec<usize>,
    /// The row hangs off its parent's rail (lane `depth - 1`).
    pub branch: bool,
    /// The parent's rail goes on below this row (a later sibling follows).
    pub rail_continues: bool,
    /// Visible children follow: the row's own rail runs down from its dot.
    pub rail_down: bool,
}

/// The graph of rows listed parents first (depth-first), by depth.
pub fn layout(depths: &[usize]) -> Vec<RowGraph> {
    let n = depths.len();
    // Does lane `k`'s rail still have a child (a row at depth k + 1) below
    // row `i`, before the rail's owner's subtree ends?
    let continues_below = |i: usize, k: usize| {
        for &d in &depths[i + 1..n] {
            if d <= k {
                return false;
            }
            if d == k + 1 {
                return true;
            }
        }
        false
    };
    (0..n)
        .map(|i| {
            let depth = depths[i];
            let branch = depth > 0;
            RowGraph {
                depth,
                through: (0..depth.saturating_sub(1)).filter(|&k| continues_below(i, k)).collect(),
                branch,
                rail_continues: branch && continues_below(i, depth - 1),
                rail_down: depths.get(i + 1).is_some_and(|&next| next == depth + 1),
            }
        })
        .collect()
}

/// The x of lane `k`'s centre, from the row's left edge.
pub fn lane_x(k: usize) -> f32 {
    LANE_X0 + LANE_W * k as f32
}

/// Width of the graph gutter for a row at `depth` (up to just past its dot).
pub fn gutter(depth: usize) -> f32 {
    lane_x(depth) + DOT_R + 6.
}

/// The branch into a row's dot, as a polyline from the top of the row on
/// the parent's lane, down, round the curve and across to the dot's edge
/// (row-local coordinates; `h` is the row height).
pub fn branch_points(depth: usize, h: f32) -> Vec<(f32, f32)> {
    let Some(parent) = depth.checked_sub(1) else { return Vec::new() };
    let (x, mid) = (lane_x(parent), h / 2.);
    let mut points = vec![(x, 0.), (x, mid - CURVE_R)];
    // A quarter turn, sampled finely enough to look round at 2× scale.
    const STEPS: usize = 8;
    for step in 1..=STEPS {
        let a = step as f32 / STEPS as f32 * std::f32::consts::FRAC_PI_2;
        points.push((x + CURVE_R * (1. - a.cos()), mid - CURVE_R + CURVE_R * a.sin()));
    }
    points.push((lane_x(depth) - DOT_R - 1., mid));
    points
}

fn length(points: &[(f32, f32)]) -> f32 {
    points.windows(2).map(|w| ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt()).sum()
}

/// The first `t` (0–1) of a polyline's length.
pub fn truncate(points: &[(f32, f32)], t: f32) -> Vec<(f32, f32)> {
    let t = t.clamp(0., 1.);
    if t >= 1. || points.len() < 2 {
        return points.to_vec();
    }
    let mut left = length(points) * t;
    let mut out = vec![points[0]];
    for w in points.windows(2) {
        let seg = ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt();
        if seg >= left {
            let f = if seg > 0. { left / seg } else { 0. };
            out.push((w[0].0 + (w[1].0 - w[0].0) * f, w[0].1 + (w[1].1 - w[0].1) * f));
            return out;
        }
        left -= seg;
        out.push(w[1]);
    }
    out
}

/// Fast start, gentle stop.
pub fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    1. - (1. - t).powi(3)
}

/// How far a branch born at `born` has drawn itself in at `now` (eased);
/// 1 when it is done or motion is off.
pub fn draw_in(born: Option<Instant>, now: Instant, motion: bool) -> f32 {
    match born {
        Some(born) if motion => {
            ease_out(now.saturating_duration_since(born).as_secs_f32() / DRAW_IN.as_secs_f32())
        }
        _ => 1.,
    }
}

/// Folding a parent's children open or shut, reversible mid-way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fold {
    pub open: bool,
    since: Instant,
    /// Linear openness (0–1) when the change started.
    from: f32,
}

impl Fold {
    pub fn new(open: bool, now: Instant) -> Self {
        Self { open, since: now.checked_sub(FOLD).unwrap_or(now), from: if open { 1. } else { 0. } }
    }

    fn linear(&self, now: Instant) -> f32 {
        let step = now.saturating_duration_since(self.since).as_secs_f32() / FOLD.as_secs_f32();
        if self.open { (self.from + step).min(1.) } else { (self.from - step).max(0.) }
    }

    pub fn set(&mut self, open: bool, now: Instant) {
        if open != self.open {
            self.from = self.linear(now);
            self.open = open;
            self.since = now;
        }
    }

    /// How open it is (eased, 0–1).
    pub fn value(&self, now: Instant) -> f32 {
        ease_out(self.linear(now))
    }

    pub fn is_animating(&self, now: Instant) -> bool {
        let v = self.linear(now);
        if self.open { v < 1. } else { v > 0. }
    }
}

/// Strokes one row's part of the graph inside `bounds` (the row): rails
/// passing through, the branch into its dot (the first `grow` of it), and
/// its own rail down. `color` is the row's tree colour; `through_colors`
/// gives each passing lane its own (the tree above may be idle while a
/// sub-tree works).
pub fn paint_row(
    row: &RowGraph,
    bounds: Bounds<Pixels>,
    color: Rgba,
    lane_color: impl Fn(usize) -> Rgba,
    grow: f32,
    window: &mut Window,
) {
    let (x0, y0) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let h = f32::from(bounds.size.height);
    let at = |(x, y): (f32, f32)| point(px(x0 + x), px(y0 + y));
    let mut stroke = |points: &[(f32, f32)], color: Rgba| {
        if points.len() < 2 {
            return;
        }
        let mut path = PathBuilder::stroke(px(LINE_W));
        path.move_to(at(points[0]));
        for p in &points[1..] {
            path.line_to(at(*p));
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    };
    for &k in &row.through {
        stroke(&[(lane_x(k), 0.), (lane_x(k), h)], lane_color(k));
    }
    if row.branch {
        let parent = row.depth - 1;
        if row.rail_continues {
            stroke(&[(lane_x(parent), 0.), (lane_x(parent), h)], lane_color(parent));
        }
        stroke(&truncate(&branch_points(row.depth, h), grow), color);
    }
    if row.rail_down {
        let x = lane_x(row.depth);
        stroke(&[(x, h / 2. + DOT_R + 1.), (x, h)], color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flat_list_has_no_lines() {
        let rows = layout(&[0, 0, 0]);
        assert!(rows.iter().all(|r| *r == RowGraph { depth: 0, ..Default::default() }));
    }

    #[test]
    fn children_hang_off_their_parents_rail() {
        // Sun
        // ├ Venus
        // │ └ Mars
        // └ Earth
        // Jupiter
        let rows = layout(&[0, 1, 2, 1, 0]);
        assert!(rows[0].rail_down && !rows[0].branch);
        assert_eq!(
            rows[1],
            RowGraph {
                depth: 1,
                through: vec![],
                branch: true,
                rail_continues: true,
                rail_down: true,
            }
        );
        // Mars: Sun's rail passes through on lane 0 towards Earth.
        assert_eq!(
            rows[2],
            RowGraph {
                depth: 2,
                through: vec![0],
                branch: true,
                rail_continues: false,
                rail_down: false,
            }
        );
        assert_eq!(
            rows[3],
            RowGraph {
                depth: 1,
                through: vec![],
                branch: true,
                rail_continues: false,
                rail_down: false,
            }
        );
        assert_eq!(rows[4], RowGraph::default());
    }

    #[test]
    fn deep_trees_pass_rails_only_where_siblings_follow() {
        // a
        // ├ b
        // │ ├ c
        // │ │ └ d
        // │ └ e
        // └ f
        let rows = layout(&[0, 1, 2, 3, 2, 1]);
        assert_eq!(rows[3].through, vec![0, 1], "a's and b's rails pass d");
        assert!(!rows[3].rail_continues, "d is c's last child");
        assert_eq!(rows[4].through, vec![0]);
        assert!(!rows[4].rail_continues && rows[2].rail_continues);
        assert!(rows[5].branch && !rows[5].rail_continues);
        // A last child's subtree has no rail on its parent's lane.
        let rows = layout(&[0, 1, 2]);
        assert!(rows[2].through.is_empty());
    }

    #[test]
    fn branches_curve_from_the_rail_into_the_dot() {
        let points = branch_points(1, 32.);
        assert_eq!(points[0], (lane_x(0), 0.));
        assert_eq!(points[1], (lane_x(0), 16. - CURVE_R));
        let last = *points.last().unwrap();
        assert_eq!(last, (lane_x(1) - DOT_R - 1., 16.));
        // The curve ends level with the dot, one radius along.
        let curve_end = points[points.len() - 2];
        assert!((curve_end.0 - (lane_x(0) + CURVE_R)).abs() < 1e-4);
        assert!((curve_end.1 - 16.).abs() < 1e-4);
        assert!(branch_points(0, 32.).is_empty());
        // Nested: the branch starts on the parent's lane.
        assert_eq!(branch_points(3, 32.)[0].0, lane_x(2));
        assert!(gutter(2) > lane_x(2) + DOT_R);
    }

    #[test]
    fn a_new_branch_draws_itself_in() {
        let points = branch_points(1, 32.);
        let total = length(&points);
        for t in [0., 0.25, 0.5, 0.9] {
            let part = truncate(&points, t);
            assert!((length(&part) - total * t).abs() < 1e-3, "{t}");
            assert_eq!(part[0], points[0]);
        }
        assert_eq!(truncate(&points, 1.), points);
        let born = Instant::now();
        assert_eq!(draw_in(Some(born), born, true), 0.);
        assert_eq!(draw_in(Some(born), born + DRAW_IN, true), 1.);
        let half = draw_in(Some(born), born + DRAW_IN / 2, true);
        assert!(half > 0.5 && half < 1., "eased out: {half}");
        assert_eq!(draw_in(Some(born), born, false), 1., "no motion: drawn at once");
        assert_eq!(draw_in(None, born, true), 1.);
    }

    #[test]
    fn folds_open_and_shut_and_turn_around_smoothly() {
        let t0 = Instant::now();
        let mut fold = Fold::new(true, t0);
        assert_eq!(fold.value(t0), 1.);
        assert!(!fold.is_animating(t0));
        fold.set(false, t0);
        assert!(fold.is_animating(t0));
        let mid = t0 + FOLD / 2;
        let at = fold.value(mid);
        assert!(at > 0. && at < 1.);
        fold.set(true, mid);
        assert!((fold.value(mid) - at).abs() < 1e-5, "no jump when reversing");
        assert_eq!(fold.value(mid + FOLD), 1.);
    }
}
