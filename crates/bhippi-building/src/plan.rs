//! Where everything stands: the outlines of the blocks, their storeys, which
//! stretches of their walls the sky sees, and how those are divided.

use crate::spec::{Block, Floors, P2};

/// One side of a block, from left to right as seen from outside.
#[derive(Clone, Debug)]
pub(crate) struct Side {
    /// `front right back left`, or `s0 s1 ...` for other shapes.
    pub name: String,
    /// Its left end and the way to its right one, seen from above (x, z).
    pub a: P2,
    pub way: P2,
    pub len: f64,
    /// Degrees about the upright axis: a thing drawn looking to +z, turned by
    /// this, looks out of this side.
    pub yaw: f64,
    /// How far round the block it begins.
    pub far: f64,
    /// Of a round block: its radius and its middle.
    pub round: Option<(f64, P2)>,
}

impl Side {
    /// The place `along` it and `out` of it, and which way that looks.
    pub fn place(&self, along: f64, out: f64) -> (P2, f64) {
        if let Some((r, mid)) = self.round {
            let turn = (along - self.len / 2.0) / r;
            let (s, c) = turn.sin_cos();
            return ([mid[0] + (r + out) * s, mid[1] + (r + out) * c], turn.to_degrees());
        }
        // Out of the wall is the way to the right, turned.
        let n = [-self.way[1], self.way[0]];
        let p = [0, 1].map(|k| self.a[k] + self.way[k] * along + n[k] * out);
        (p, self.yaw)
    }
}

/// A block with its storeys and sides worked out.
#[derive(Clone, Debug)]
pub(crate) struct Body {
    pub n: String,
    /// The height of each floor, and at last that of the top.
    pub y: Vec<f64>,
    /// Where its walls begin: on the ground, or on what it stands on.
    pub foot: f64,
    pub outline: Vec<P2>,
    pub sides: Vec<Side>,
    pub thick: f64,
    pub at: P2,
    pub size: P2,
    pub turn: f64,
    pub shape: String,
}

impl Body {
    pub fn floors(&self) -> usize {
        self.y.len() - 1
    }
    pub fn top(&self) -> f64 {
        self.y[self.y.len() - 1]
    }
    /// From the block's own measures (x to the right, z to the front, from
    /// its middle) to those of the building.
    pub fn world(&self, p: P2) -> P2 {
        let (s, c) = self.turn.to_radians().sin_cos();
        [self.at[0] + p[0] * c + p[1] * s, self.at[1] - p[0] * s + p[1] * c]
    }
}

/// What the building says of its measures where a block does not.
pub(crate) struct Usual {
    pub storey: f64,
    pub ground: f64,
    pub base: f64,
    pub bay: f64,
    pub thick: f64,
}

pub(crate) fn body(b: &Block, usual: &Usual, i: usize) -> Result<Body, String> {
    let n = if b.n.is_empty() { format!("b{i}") } else { b.n.clone() };
    let (storey, ground) = (b.storey.unwrap_or(usual.storey), b.ground.unwrap_or(usual.ground));
    let heights: Vec<f64> = match &b.floors {
        Floors::Many(n) => {
            let n = (*n + 1e-6) as usize;
            (0..n).map(|k| if k == 0 && b.y.is_none() { ground } else { storey }).collect()
        }
        Floors::Each(h) => h.clone(),
    };
    if heights.is_empty() || heights.iter().any(|h| *h < 0.3) {
        return Err(format!("block {n} has no storeys, or some without height"));
    }
    let foot = b.y.unwrap_or(0.0);
    let mut y = vec![foot + b.base.unwrap_or(if b.y.is_some() { 0.0 } else { usual.base })];
    for h in heights {
        y.push(y[y.len() - 1] + h);
    }
    let [w, d] = b.size;
    if w < 0.3 || d < 0.3 && b.shape != "round" {
        return Err(format!("block {n} is {w} by {d}"));
    }
    let (hw, hd) = (w / 2.0, d / 2.0);
    let local: Vec<P2> = match b.shape.as_str() {
        "" | "rect" => vec![[-hw, hd], [hw, hd], [hw, -hd], [-hw, -hd]],
        "round" => {
            (0..32).map(|k| around(hw, hw, (f64::from(k) + 0.5) / 32.0)).collect()
        }
        "octagon" => {
            // As wide from side to side as `size` says.
            let r = 1.0 / (std::f64::consts::PI / 8.0).cos();
            (0..8).map(|k| around(hw * r, hd * r, (f64::from(k) + 0.5) / 8.0)).collect()
        }
        "poly" => {
            if b.p.len() < 3 {
                return Err(format!("block {n}: a poly has a list `p` of three points or more"));
            }
            let area: f64 = (0..b.p.len())
                .map(|k| {
                    let (a, c) = (b.p[k], b.p[(k + 1) % b.p.len()]);
                    a[0] * c[1] - c[0] * a[1]
                })
                .sum();
            // From left to right as seen from outside: against the clock with
            // the front below.
            let mut p = b.p.clone();
            if area > 0.0 {
                p.reverse();
            }
            p
        }
        other => return Err(format!("block {n}: there is no shape {other}; there are rect, round, octagon, poly")),
    };
    let mut out = Body {
        n,
        y,
        foot,
        outline: Vec::new(),
        sides: Vec::new(),
        thick: b.thick.unwrap_or(usual.thick),
        at: b.at,
        size: b.size,
        turn: b.turn,
        shape: if b.shape.is_empty() { "rect".into() } else { b.shape.clone() },
    };
    out.outline = local.iter().map(|p| out.world(*p)).collect();
    if b.shape == "round" {
        let len = std::f64::consts::TAU * hw;
        out.sides.push(Side {
            name: "s0".into(),
            a: out.world([0.0, -hw]),
            way: [1.0, 0.0],
            len,
            yaw: b.turn,
            far: 0.0,
            round: Some((hw, b.at)),
        });
        return Ok(out);
    }
    let names = ["front", "right", "back", "left"];
    let mut far = 0.0;
    for k in 0..out.outline.len() {
        let (a, c) = (out.outline[k], out.outline[(k + 1) % out.outline.len()]);
        let (dx, dz) = (c[0] - a[0], c[1] - a[1]);
        let len = dx.hypot(dz);
        out.sides.push(Side {
            name: if out.shape == "rect" { names[k].into() } else { format!("s{k}") },
            a,
            way: [dx / len, dz / len],
            len,
            yaw: (-dz).atan2(dx).to_degrees(),
            far,
            round: None,
        });
        far += len;
    }
    Ok(out)
}

/// A place on an oval, by the share of the way round from the back, against
/// the clock as seen from above with the front below.
fn around(a: f64, b: f64, t: f64) -> P2 {
    let (s, c) = (t * std::f64::consts::TAU).sin_cos();
    [-a * s, -b * c]
}

/// The bays of a stretch: as wide as one wishes, or as fits.
pub(crate) fn bays(len: f64, wish: f64, own: Option<&Floors>) -> Vec<P2> {
    let widths: Vec<f64> = match own {
        Some(Floors::Each(w)) if !w.is_empty() => {
            let sum: f64 = w.iter().sum();
            w.iter().map(|x| x * len / sum).collect()
        }
        Some(Floors::Many(n)) => {
            let n = (*n).round().max(1.0);
            vec![len / n; n as usize]
        }
        _ => {
            let n = (len / wish.max(0.2)).round().max(1.0);
            vec![len / n; n as usize]
        }
    };
    let mut at = 0.0;
    widths
        .iter()
        .map(|w| {
            at += w;
            [at - w, at]
        })
        .collect()
}

/// The part of a line inside a convex outline that runs as `outline` does.
fn within(a: P2, way: P2, len: f64, outline: &[P2]) -> Option<P2> {
    let (mut lo, mut hi) = (0.0f64, len);
    for k in 0..outline.len() {
        let (p, q) = (outline[k], outline[(k + 1) % outline.len()]);
        let n = [-(q[1] - p[1]), q[0] - p[0]];
        // Outside is where this is above 0.
        let at = |x: P2| (x[0] - p[0]) * n[0] + (x[1] - p[1]) * n[1];
        let (from, slope) = (at(a), way[0] * n[0] + way[1] * n[1]);
        if slope.abs() < 1e-9 {
            if from > 1e-9 {
                return None;
            }
        } else if slope > 0.0 {
            hi = hi.min(-from / slope);
        } else {
            lo = lo.max(-from / slope);
        }
    }
    (hi - lo > 0.02).then_some([lo, hi])
}

/// The stretches of a side that no other block stands before between two
/// heights.
pub(crate) fn seen(bodies: &[Body], own: usize, side: &Side, y: P2) -> Vec<P2> {
    let mut free = vec![[0.0, side.len]];
    if side.round.is_some() {
        return free;
    }
    let mid = (y[0] + y[1]) / 2.0;
    for (i, b) in bodies.iter().enumerate() {
        if i == own || b.foot > mid || b.top() < y[1] - 0.05 * (y[1] - y[0]) {
            continue;
        }
        // A little before the wall.
        let (a, _) = side.place(0.0, 0.02);
        let Some(shut) = within(a, side.way, side.len, &b.outline) else { continue };
        free = (free.iter())
            .flat_map(|f| [[f[0], f[1].min(shut[0])], [f[0].max(shut[1]), f[1]]])
            .filter(|f| f[1] - f[0] > 0.05)
            .collect();
    }
    free
}

/// Whether a place in the plan lies in a block.
pub(crate) fn holds(outline: &[P2], p: P2) -> bool {
    (0..outline.len()).all(|k| {
        let (a, b) = (outline[k], outline[(k + 1) % outline.len()]);
        (p[0] - a[0]) * -(b[1] - a[1]) + (p[1] - a[1]) * (b[0] - a[0]) < 1e-9
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const USUAL: Usual = Usual { storey: 3.0, ground: 3.5, base: 0.5, bay: 2.0, thick: 0.3 };

    fn block(n: &str, at: P2, size: P2, floors: f64) -> Body {
        let b = Block {
            n: n.into(),
            at,
            size,
            floors: Floors::Many(floors),
            ..Block::default()
        };
        body(&b, &USUAL, 0).unwrap()
    }

    #[test]
    fn sides_run_from_left_to_right_as_seen_from_outside() {
        let b = block("a", [0.0, 0.0], [6.0, 4.0], 2.0);
        assert_eq!(b.y, vec![0.5, 4.0, 7.0]);
        let names: Vec<&str> = b.sides.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["front", "right", "back", "left"]);
        let yaw: Vec<i64> = b.sides.iter().map(|s| s.yaw.round() as i64).collect();
        assert_eq!(yaw, [0, 90, 180, -90]);
        // One metre along and half a metre out of the front, and of the right.
        assert_eq!(b.sides[0].place(1.0, 0.5).0, [-2.0, 2.5]);
        let p = b.sides[1].place(1.0, 0.5).0;
        assert!((p[0] - 3.5).abs() < 1e-9 && (p[1] - 1.0).abs() < 1e-9);
    }

    #[test]
    fn a_wall_ends_where_another_block_stands() {
        let all = [
            block("main", [0.0, 0.0], [8.0, 6.0], 3.0),
            block("annex", [1.0, -5.0], [4.0, 4.0], 1.0),
        ];
        let back = &all[0].sides[2];
        // The back runs from x = 4 to x = -4; the annex covers 3 to -1.
        let free = seen(&all, 0, back, [0.5, 4.0]);
        assert_eq!(free.len(), 2);
        assert!((free[0][1] - 1.0).abs() < 1e-6 && (free[1][0] - 5.0).abs() < 1e-6, "{free:?}");
        assert_eq!(seen(&all, 0, back, [4.0, 7.0]), vec![[0.0, 8.0]]);
        assert!(seen(&all, 1, &all[1].sides[0], [0.5, 4.0]).is_empty());
        assert!(holds(&all[1].outline, [1.0, -5.0]) && !holds(&all[1].outline, [4.0, -5.0]));
    }

    #[test]
    fn round_and_turned_blocks_keep_their_measures() {
        let b = Block { size: [4.0, 4.0], shape: "round".into(), ..Block::default() };
        let b = body(&b, &USUAL, 0).unwrap();
        let s = &b.sides[0];
        let (p, yaw) = s.place(s.len / 2.0, 0.1);
        assert!(p[0].abs() < 1e-9 && (p[1] - 2.1).abs() < 1e-9 && yaw.abs() < 1e-9);
        let (p, yaw) = s.place(s.len * 0.75, 0.0);
        assert!((p[0] - 2.0).abs() < 1e-9 && (yaw - 90.0).abs() < 1e-9);
        let b = Block { size: [6.0, 2.0], turn: 90.0, ..Block::default() };
        let b = body(&b, &USUAL, 0).unwrap();
        // Its front looks to +x now.
        assert!((b.sides[0].yaw - 90.0).abs() < 1e-9);
        assert!((b.sides[0].place(3.0, 0.0).0[0] - 1.0).abs() < 1e-9);
    }

    #[test]
    fn bays_fill_their_stretch() {
        assert_eq!(bays(7.0, 2.1, None).len(), 3);
        let own = Floors::Each(vec![1.0, 2.0, 1.0]);
        assert_eq!(bays(8.0, 2.0, Some(&own)), vec![[0.0, 2.0], [2.0, 6.0], [6.0, 8.0]]);
    }
}
