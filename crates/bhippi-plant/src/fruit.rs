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
