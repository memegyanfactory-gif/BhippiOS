//! Measures the shut lines: how wide each one is all along, where it is too
//! tight or too wide, and where an edge folds over itself.

use std::collections::HashMap;

use crate::math::*;

/// A piece of a panel's outermost edge.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rim {
    pub side: usize,
    pub a: V,
    pub b: V,
    /// The way the surface faces, and the way out of the panel.
    pub n: V,
    pub out: V,
}

impl Rim {
    pub fn mirrored(self) -> Rim {
        Rim {
            side: self.side,
            a: self.b.mirrored(),
            b: self.a.mirrored(),
            n: self.n.mirrored(),
            out: self.out.mirrored(),
        }
    }
    /// It runs backwards: the edge folds over itself here.
    fn folded(&self) -> bool {
        (self.b - self.a).dot(self.n.cross(self.out)) < 0.0
    }
}

/// What one side of a panel leaves to its neighbours.
#[derive(Clone, Debug)]
pub struct Seam {
    pub panel: String,
    pub side: String,
    /// Metres of it that have a neighbour, and that have none.
    pub long: f64,
    pub free: f64,
    /// The gap: narrowest, in the middle of all, widest, in metres.
    pub gap: [f64; 3],
    /// Largest step from one panel to the next.
    pub step: f64,
    /// Metres of it narrower than half or wider than one and a half times
    /// what was asked for.
    pub off: f64,
    pub folds: usize,
    /// Where it is worst.
    pub at: [f64; 3],
}

/// A panel's name, its sides' names, the gap it wants, its edges, and
/// whether it is there on this side alone.
pub(crate) type Edges = (String, Vec<String>, f64, Vec<Rim>, bool);

const CELL: f64 = 0.02;
/// Nothing further off than this is a neighbour.
const REACH: f64 = 0.016;

fn cell(p: V) -> [i32; 3] {
    [p.x, p.y, p.z].map(|c| (c / CELL).floor() as i32)
}

pub(crate) fn measure(panels: &[Edges]) -> Vec<Seam> {
    // Every edge, with its panel's number; mirror images count as others.
    let mut all: Vec<(usize, Rim)> = Vec::new();
    for (k, p) in panels.iter().enumerate() {
        for r in &p.3 {
            all.push((2 * k, *r));
            if !p.4 {
                all.push((2 * k + 1, r.mirrored()));
            }
        }
    }
    let mut near: HashMap<[i32; 3], Vec<u32>> = HashMap::new();
    for (i, (_, r)) in all.iter().enumerate() {
        let steps = ((r.b - r.a).len() / (CELL * 0.5)).ceil().max(1.0) as usize;
        let mut last = None;
        for s in 0..=steps {
            let c = cell(r.a.lerp(r.b, s as f64 / steps as f64));
            if last != Some(c) {
                near.entry(c).or_default().push(i as u32);
                last = Some(c);
            }
        }
    }
    let nearest = |k: usize, q: V| -> Option<V> {
        let c = cell(q);
        let mut best: Option<(f64, V)> = None;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let Some(l) = near.get(&[c[0] + dx, c[1] + dy, c[2] + dz]) else { continue };
                    for i in l {
                        let (o, r) = &all[*i as usize];
                        if *o == k {
                            continue;
                        }
                        let ab = r.b - r.a;
                        let t = ((q - r.a).dot(ab) / ab.dot(ab).max(1e-18)).clamp(0.0, 1.0);
                        let p = r.a + ab * t;
                        let d = (p - q).len();
                        if d < REACH && best.is_none_or(|b| d < b.0) {
                            best = Some((d, p));
                        }
                    }
                }
            }
        }
        best.map(|b| b.1)
    };
    let mut out = Vec::new();
    for (k, (name, sides, want, rims, _)) in panels.iter().enumerate() {
        for (s, side) in sides.iter().enumerate() {
            let mut seam = Seam {
                panel: name.clone(),
                side: side.clone(),
                long: 0.0,
                free: 0.0,
                gap: [f64::MAX, 0.0, f64::MIN],
                step: 0.0,
                off: 0.0,
                folds: 0,
                at: [0.0; 3],
            };
            let (mut all, mut worst) = (Vec::new(), -1.0);
            for r in rims.iter().filter(|r| r.side == s) {
                let long = (r.b - r.a).len();
                if r.folded() && long > 2e-5 {
                    seam.folds += 1;
                    if worst < 1.0 {
                        (worst, seam.at) = (1.0, [r.a.x, r.a.y, r.a.z]);
                    }
                }
                let q = r.a.lerp(r.b, 0.5);
                let Some(p) = nearest(2 * k, q) else {
                    seam.free += long;
                    continue;
                };
                let d = p - q;
                let up = d.dot(r.n);
                let flat = d - r.n * up;
                // Past the neighbour's edge, it lies over it.
                let wide =
                    if flat.dot(r.out) < -0.3 * flat.len() { -flat.len() } else { flat.len() };
                seam.long += long;
                seam.gap[0] = seam.gap[0].min(wide);
                seam.gap[2] = seam.gap[2].max(wide);
                seam.step = seam.step.max(up.abs());
                all.push((wide, long));
                if std::env::var("RIM").is_ok_and(|r| r == format!("{name}:{s}")) {
                    println!(
                        "   {:.3} {:.3} {:.3}  gap {:.1} up {:.1}  to {:.3} {:.3} {:.3} n {:.2} {:.2} {:.2} len {:.1}",
                        q.x,
                        q.y,
                        q.z,
                        wide * 1000.0,
                        up * 1000.0,
                        p.x,
                        p.y,
                        p.z,
                        r.n.x,
                        r.n.y,
                        r.n.z,
                        long * 1000.0
                    );
                }
                let bad = ((wide - want) / want).abs();
                if bad > 0.5 {
                    seam.off += long;
                }
                if bad > worst {
                    (worst, seam.at) = (bad, [q.x, q.y, q.z]);
                }
            }
            if all.is_empty() {
                seam.gap = [0.0; 3];
            } else {
                all.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut half = seam.long / 2.0;
                seam.gap[1] = (all.iter().find(|a| {
                    half -= a.1;
                    half <= 0.0
                }))
                .map_or(all[all.len() / 2].0, |a| a.0);
            }
            if seam.long + seam.free > 1e-4 {
                out.push(seam);
            }
        }
    }
    out
}
