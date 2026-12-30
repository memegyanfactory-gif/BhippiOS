//! Round things that hang: apples, coconuts, dates, berries, chestnuts.

use std::f64::consts::TAU;

use crate::grow::Grown;
use crate::math::*;
use crate::mesh::{Mesh, Sway};
use crate::spec::*;

/// A ball of quads: a cube blown up. `n` quads along each edge.
pub fn ball(to: &mut Mesh, c: V, r: V, n: usize, turned: f64, sway: Sway) {
    for (a, b) in [
        (V { x: 1.0, y: 0.0, z: 0.0 }, Y),
        (V { x: -1.0, y: 0.0, z: 0.0 }, Y),
        (v(0.0, 0.0, 1.0), Y),
        (v(0.0, 0.0, -1.0), Y),
        (Y, v(1.0, 0.0, 0.0)),
        (Y * -1.0, v(1.0, 0.0, 0.0)),
    ] {
        let side = b.cross(a);
        let base = to.p.len() as u32;
        for j in 0..=n {
            for i in 0..=n {
                let (x, y) = (i as f64 / n as f64 * 2.0 - 1.0, j as f64 / n as f64 * 2.0 - 1.0);
                // Even squares on the ball.
                let (x, y) = ((x * 0.785).tan(), (y * 0.785).tan());
                let d = turn((a + side * x + b * y).unit(), Y, turned);
                let p = c + v(d.x * r.x, d.y * r.y, d.z * r.z);
                let m = v(d.x / r.x, d.y / r.y, d.z / r.z).unit();
                to.point(p, m, [i as f64 / n as f64, j as f64 / n as f64], sway);
            }
        }
        let w = n as u32 + 1;
        for j in 0..n as u32 {
            for i in 0..n as u32 {
                let k = base + j * w + i;
                to.q.push([k, k + 1, k + w + 1, k + w]);
            }
        }
    }
}

/// Something long and pointed with a tuft of threads at its end (maize).
fn cob(out: &mut [Mesh], at: V, axis: V, f: &Extra, k: f64, sway: Sway) {
    let (r, long) = (f.size * 0.5 * k, f.size * f.long * k);
    let a = beside(axis);
    let b = axis.cross(a);
    let husk = [[0.0, 0.42], [0.10, 0.80], [0.32, 1.0], [0.60, 0.86], [0.85, 0.48], [1.0, 0.16]];
    let silk = [[0.97, 0.17], [1.04, 0.34], [1.14, 0.42], [1.24, 0.06]];
    for (mesh, line, n) in [(0, &husk[..], 10), (1, &silk[..], 8)] {
        let to = &mut out[mesh];
        let (base, first) = (to.p.len(), to.q.len());
        for (i, [h, w]) in line.iter().enumerate() {
            for j in 0..n {
                let o = j as f64 / n as f64 * TAU;
                let rag = if mesh == 1 { 1.0 + 0.5 * (o * 3.0 + i as f64).sin() } else { 1.0 };
                let p = at + axis * (h * long) + (a * o.cos() + b * o.sin()) * (w * r * rag);
                to.point(p, V::default(), [j as f64 / n as f64, *h], sway);
            }
        }
        for i in 0..line.len() - 1 {
            for j in 0..n {
                let id = |i: usize, j: usize| (base + i * n + j % n) as u32;
                to.q.push([id(i, j), id(i, j + 1), id(i + 1, j + 1), id(i + 1, j)]);
            }
        }
        to.lit(base, first, None);
    }
}

/// Two meshes, one for each colour.
pub fn grow(s: &Spec, f: &Extra, g: &Grown) -> Vec<Mesh> {
    let mut out = vec![Mesh::default(), Mesh::default()];
    let mut rng = Rng::part(s.seed, 20);
    let fine = if f.size > 0.05 {
        3
    } else if f.size > 0.018 {
        2
    } else {
        1
    };
    let mut put = |c: V, k: f64, sway: Sway, rng: &mut Rng| {
        let r = f.size * 0.5 * k;
        let one = usize::from(!f.second.is_empty() && rng.next() < 0.4);
        ball(&mut out[one], c, v(r, r * f.long, r), fine, rng.next() * TAU, sway);
    };
    let bunch = f.bunch.max(1);
    if s.habit == "fronds" {
        let Some(top) = g.branches.first().and_then(|b| b.p.last().copied()) else { return out };
        for i in 0..f.n {
            let k = i / bunch;
            let o = k as f64 * 2.399_963 + 0.6;
            let way = v(o.cos(), 0.0, o.sin());
            let t = (i % bunch) as f64 / bunch as f64;
            let far =
                s.trunk.r + f.size * (0.35 + 0.5 * rng.next()) + bunch as f64 * f.size * 0.045;
            let c = top + way * far + rng.way() * (f.size * 0.45 * (bunch as f64).powf(0.33))
                - Y * (f.size * (0.8 + bunch as f64 * 0.16 * t) + s.trunk.r);
            put(
                c,
                rng.from(0.85, 1.1),
                Sway { bough: 0.12, limb: k as f64 * 0.37 % 1.0, leaf: 0.0, own: rng.next() },
                &mut rng,
            );
        }
        return out;
    }
    if f.kind == "cob" {
        // On the stems, half way up, leaning away from them.
        for b in &g.branches {
            for i in 0..bunch {
                let k = (b.p.len() - 1) * (9 + 3 * i) / 24;
                let along = (b.p[k + 1] - b.p[k]).unit();
                let side = turn(beside(along), along, rng.next() * TAU);
                let axis = (along + side * rng.from(0.30, 0.50)).unit();
                let sway = Sway { bough: b.sway[k], limb: b.limb, leaf: 0.0, own: rng.next() };
                cob(&mut out, b.p[k] + side * b.r[k], axis, f, rng.from(0.85, 1.1), sway);
            }
        }
        return out;
    }
    if f.kind == "shelf" {
        // Bracket fungi: flat discs one above the other, half in the wood.
        for (i, sh) in g.shoots.iter().enumerate() {
            let side = Y.cross(sh.out).unit();
            for k in 0..bunch {
                let r = f.size * 0.5 * rng.from(0.55, 1.15);
                let at = sh.at + side * (rng.near() * f.size * 1.1)
                    - Y * (k as f64 * f.size * 0.42)
                    + sh.out * (r * 0.18);
                let one = usize::from(!f.second.is_empty() && (i + k) % 3 == 0);
                let form = v(r, r * f.long, r);
                ball(&mut out[one], at, form, 4, rng.next() * TAU, Sway::default());
            }
        }
        return out;
    }
    let all: Vec<&crate::grow::Shoot> = g.shoots.iter().filter(|s| s.seen > 0.62).collect();
    if all.is_empty() {
        return out;
    }
    let groups = f.n.div_ceil(bunch);
    for i in 0..groups {
        let sh =
            all[((i as f64 + rng.next()) / groups as f64 * all.len() as f64) as usize % all.len()];
        let at = sh.at + sh.dir * (sh.long * rng.from(0.2, 0.9));
        for _ in 0..bunch {
            let off = rng.way() * (f.size * 0.55 * (bunch as f64 - 1.0).max(0.0).powf(0.33));
            let c = at - Y * (f.size * (0.55 + 0.45 * f.long)) + off;
            put(c, rng.from(0.8, 1.12), sh.sway, &mut rng);
        }
    }
    out
}
