//! Where nodes sit in the node editor: the size of a node's box, where its
//! sockets are, what lies under the pointer, and tidy positions for graphs
//! written without any. Pure numbers in graph units (pixels at zoom 1), so
//! the editor draws and clicks by the same rule.

use std::collections::HashMap;

use crate::graph::{Graph, Node, split_end};
use crate::registry::spec;

/// Width of a node's box.
pub const NODE_W: f32 = 184.0;
/// Height of its title.
pub const HEADER_H: f32 = 26.0;
/// Height of one socket row; outputs come first, then inputs.
pub const ROW_H: f32 = 19.0;
/// Space above the first row and below the last.
pub const PAD: f32 = 5.0;
/// Space between columns and between boxes in a column.
const COL_GAP: f32 = 64.0;
const ROW_GAP: f32 = 24.0;

/// The height of a node's box.
pub fn node_height(kind: &str) -> f32 {
    let rows = spec(kind).map_or(0, |s| s.inputs.len() + s.outputs.len());
    HEADER_H + PAD * 2.0 + ROW_H * rows as f32
}

/// Where a socket's dot is: on the right edge for an output, on the left
/// for an input.
pub fn socket_pos(node: &Node, socket: &str, output: bool) -> Option<[f32; 2]> {
    let s = spec(&node.kind)?;
    let (row, x) = if output {
        (s.outputs.iter().position(|o| o.name == socket)?, NODE_W)
    } else {
        (s.outputs.len() + s.inputs.iter().position(|i| i.name == socket)?, 0.0)
    };
    Some([node.pos[0] + x, node.pos[1] + HEADER_H + PAD + ROW_H * (row as f32 + 0.5)])
}

/// What is under a point.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hit {
    /// `node`, `socket`.
    Output(String, String),
    Input(String, String),
    Node(String),
    Nothing,
}

/// The socket within `reach` of `at`, else the topmost node there (later
/// nodes are drawn on top).
pub fn hit(g: &Graph, at: [f32; 2], reach: f32) -> Hit {
    let mut best: Option<(f32, Hit)> = None;
    for n in &g.nodes {
        let Some(s) = spec(&n.kind) else { continue };
        let ends = s.outputs.iter().map(|o| (o, true)).chain(s.inputs.iter().map(|i| (i, false)));
        for (socket, out) in ends {
            let Some(p) = socket_pos(n, socket.name, out) else { continue };
            let d = (p[0] - at[0]).hypot(p[1] - at[1]);
            if d <= reach && best.as_ref().is_none_or(|b| d <= b.0) {
                let (id, name) = (n.id.clone(), socket.name.to_string());
                best = Some((d, if out { Hit::Output(id, name) } else { Hit::Input(id, name) }));
            }
        }
    }
    if let Some((_, h)) = best {
        return h;
    }
    g.nodes
        .iter()
        .rev()
        .find(|n| {
            let (x, y) = (at[0] - n.pos[0], at[1] - n.pos[1]);
            (0.0..=NODE_W).contains(&x) && (0.0..=node_height(&n.kind)).contains(&y)
        })
        .map_or(Hit::Nothing, |n| Hit::Node(n.id.clone()))
}

/// The lowest and highest corner of all boxes.
pub fn bounds(g: &Graph) -> Option<([f32; 2], [f32; 2])> {
    let mut b: Option<([f32; 2], [f32; 2])> = None;
    for n in &g.nodes {
        let hi = [n.pos[0] + NODE_W, n.pos[1] + node_height(&n.kind)];
        b = Some(match b {
            None => (n.pos, hi),
            Some((lo, top)) => {
                ([lo[0].min(n.pos[0]), lo[1].min(n.pos[1])], [top[0].max(hi[0]), top[1].max(hi[1])])
            }
        });
    }
    b
}

/// Tidy positions for every node: columns from left to right in the order
/// things are computed, each node just before what uses it, boxes never
/// overlapping, kept near the height of what they feed.
pub fn arranged(g: &Graph) -> Vec<(String, [f32; 2])> {
    // How many steps a node is before the end.
    let mut uses: HashMap<&str, Vec<&str>> = HashMap::new();
    for l in &g.links {
        if let (Some((a, _)), Some((b, _))) = (split_end(&l.from), split_end(&l.to)) {
            uses.entry(a).or_default().push(b);
        }
    }
    fn steps<'a>(
        n: &'a str,
        uses: &HashMap<&'a str, Vec<&'a str>>,
        known: &mut HashMap<&'a str, usize>,
    ) -> usize {
        if let Some(&d) = known.get(n) {
            return d;
        }
        known.insert(n, 0); // A loop cannot be in a checked graph; never hang on one.
        let d =
            uses.get(n).into_iter().flatten().map(|m| steps(m, uses, known) + 1).max().unwrap_or(0);
        known.insert(n, d);
        d
    }
    let mut known = HashMap::new();
    let mut columns: Vec<Vec<&Node>> = Vec::new();
    for n in &g.nodes {
        let d = steps(&n.id, &uses, &mut known);
        if columns.len() <= d {
            columns.resize(d + 1, Vec::new());
        }
        columns[d].push(n);
    }
    let last = columns.len().saturating_sub(1);
    let mut at: HashMap<&str, [f32; 2]> = HashMap::new();
    for (d, column) in columns.iter().enumerate() {
        // The height each box would like: beside the sockets it feeds.
        let mut want: Vec<(f32, &Node)> = column
            .iter()
            .map(|n| {
                let ys: Vec<f32> = g
                    .links
                    .iter()
                    .filter_map(|l| {
                        let ((a, _), (b, socket)) = (split_end(&l.from)?, split_end(&l.to)?);
                        let y = at.get(b)?[1];
                        let user = g.node(b)?;
                        let p = socket_pos(user, socket, false)?;
                        (a == n.id).then_some(y + p[1] - user.pos[1])
                    })
                    .collect();
                let mean = if ys.is_empty() {
                    0.0
                } else {
                    ys.iter().sum::<f32>() / ys.len() as f32 - HEADER_H - PAD - ROW_H / 2.0
                };
                (mean, *n)
            })
            .collect();
        want.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Stacked without overlap, centred on what was wanted.
        let mut ys = Vec::new();
        let mut y = f32::MIN;
        for (w, n) in &want {
            y = y.max(*w);
            ys.push(y);
            y += node_height(&n.kind) + ROW_GAP;
        }
        let shift = ys.iter().zip(&want).map(|(y, (w, _))| y - w).sum::<f32>() / ys.len() as f32;
        for (y, (_, n)) in ys.iter().zip(&want) {
            at.insert(&n.id, [(last - d) as f32 * (NODE_W + COL_GAP), y - shift]);
        }
    }
    g.nodes.iter().map(|n| (n.id.clone(), at[n.id.as_str()].map(f32::round))).collect()
}

/// Puts every node at its [`arranged`] place.
pub fn arrange(g: &mut Graph) {
    for (id, pos) in arranged(g) {
        if let Some(n) = g.node_mut(&id) {
            n.pos = pos;
        }
    }
}

/// Finds places for nodes added without a position: a whole new graph is
/// arranged; in an existing one the new boxes go beside what they are
/// linked to, below anything in the way, and nothing else moves.
pub fn place_new(g: &mut Graph, added: &[String]) {
    if added.is_empty() {
        return;
    }
    if added.len() == g.nodes.len() {
        return arrange(g);
    }
    for id in added {
        let Some(node) = g.node(id).cloned() else { continue };
        // Where the placed nodes it is linked to sit.
        let ends = |out: bool| -> Vec<[f32; 2]> {
            g.links
                .iter()
                .filter_map(|l| {
                    let ((a, _), (b, _)) = (split_end(&l.from)?, split_end(&l.to)?);
                    let (mine, other) = if out { (a, b) } else { (b, a) };
                    let placed = mine == id && !added.iter().any(|x| x == other);
                    if placed { Some(g.node(other)?.pos) } else { None }
                })
                .collect()
        };
        let step = NODE_W + COL_GAP;
        let fed = ends(false)
            .into_iter()
            .max_by(|a, b| a[0].total_cmp(&b[0]))
            .map(|p| [p[0] + step, p[1]]);
        let feeds = ends(true)
            .into_iter()
            .min_by(|a, b| a[0].total_cmp(&b[0]))
            .map(|p| [p[0] - step, p[1]]);
        let free = || {
            let others = g.nodes.iter().filter(|n| !added.contains(&n.id));
            others.fold([0.0f32, 0.0f32], |p, n| {
                [p[0].min(n.pos[0]), p[1].max(n.pos[1] + node_height(&n.kind) + ROW_GAP)]
            })
        };
        let mut pos = fed.or(feeds).unwrap_or_else(free);
        let h = node_height(&node.kind);
        // Down until nothing is in the way.
        while let Some(n) = g.nodes.iter().find(|n| {
            &n.id != id
                && n.pos[0] < pos[0] + NODE_W
                && pos[0] < n.pos[0] + NODE_W
                && n.pos[1] < pos[1] + h
                && pos[1] < n.pos[1] + node_height(&n.kind)
        }) {
            pos[1] = n.pos[1] + node_height(&n.kind) + ROW_GAP;
        }
        if let Some(n) = g.node_mut(id) {
            n.pos = pos;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::GraphCommand;

    fn overlaps(g: &Graph) -> bool {
        g.nodes.iter().enumerate().any(|(k, a)| {
            g.nodes[k + 1..].iter().any(|b| {
                (a.pos[0] - b.pos[0]).abs() < NODE_W
                    && a.pos[1] < b.pos[1] + node_height(&b.kind)
                    && b.pos[1] < a.pos[1] + node_height(&a.kind)
            })
        })
    }

    #[test]
    fn arranged_boxes_never_overlap_and_links_run_left_to_right() {
        let mut g = crate::recipes::ground();
        arrange(&mut g);
        assert!(!overlaps(&g));
        for l in &g.links {
            let at = |end: &str| g.node(split_end(end).unwrap().0).unwrap().pos[0];
            assert!(at(&l.from) < at(&l.to), "{} -> {}", l.from, l.to);
        }
    }

    #[test]
    fn new_nodes_find_a_free_place_and_move_nothing() {
        let mut g = crate::recipes::ground();
        arrange(&mut g);
        let before = g.clone();
        for (kind, id) in [("noise", "extra"), ("levels", "curve")] {
            GraphCommand::AddNode { kind: kind.into(), id: Some(id.into()), pos: None }
                .apply(&mut g)
                .unwrap();
        }
        GraphCommand::Connect { from: "bumps.texture".into(), to: "curve.texture".into() }
            .apply(&mut g)
            .unwrap();
        place_new(&mut g, &["extra".into(), "curve".into()]);
        assert!(!overlaps(&g));
        assert!(g.node("curve").unwrap().pos[0] > g.node("bumps").unwrap().pos[0]);
        assert!(before.nodes.iter().all(|n| g.node(&n.id) == Some(n)));
    }

    #[test]
    fn the_pointer_finds_sockets_then_nodes() {
        let g = crate::recipes::ground();
        let n = g.node("relief").unwrap();
        let p = socket_pos(n, "height", false).unwrap();
        assert_eq!(hit(&g, [p[0] - 4.0, p[1]], 8.0), Hit::Input("relief".into(), "height".into()));
        let p = socket_pos(n, "geometry", true).unwrap();
        assert_eq!(hit(&g, p, 8.0), Hit::Output("relief".into(), "geometry".into()));
        let p = [n.pos[0] + NODE_W / 2.0, n.pos[1] + 5.0];
        assert_eq!(hit(&g, p, 8.0), Hit::Node("relief".into()));
        assert_eq!(hit(&g, [-5000.0, 0.0], 8.0), Hit::Nothing);
    }
}
