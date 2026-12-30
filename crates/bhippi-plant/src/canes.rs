//! Bamboo: straight jointed canes from one clump, thin twigs at their joints
//! that bear all the leaves.

use std::f64::consts::TAU;

use crate::grow::{Branch, Grown, Shoot, swayed};
use crate::math::*;
use crate::mesh::Sway;
use crate::spec::*;

pub fn grow(s: &Spec) -> Result<Grown, String> {
    let mut g = Grown { step: 0.12, ..Grown::default() };
    let mut rng = Rng::part(s.seed, 1);
    let n = s.trunk.stems.max(1);
    let wide = s.crown.width;
    let twig = s.branches.first().cloned().unwrap_or_default();
    let mut knots: Vec<(usize, usize, f64)> = Vec::new();
    for i in 0..n {
        let o = i as f64 * 2.399_963 + rng.near() * 0.4;
        let t = ((i as f64 + rng.next()) / n as f64).sqrt();
        let out = v(o.cos(), 0.0, o.sin());
        let foot = out * (wide * 0.16 * t);
        let high = s.height * rng.from(0.66, 1.04);
        let r = s.trunk.r * rng.from(0.72, 1.12);
        let lean = (s.trunk.lean * mix(0.3, 1.4, t)).to_radians();
        let mut d = (Y * lean.cos() + out * lean.sin()).unit();
        let steps = 26;
        let mut p = foot - Y * 0.05;
        let mut b = Branch { limb: rng.next(), ..Branch::default() };
        let own = rng.way() * 0.012;
        for k in 0..=steps {
            let u = k as f64 / steps as f64;
            b.p.push(p);
            b.r.push(r * (1.0 - 0.80 * u.powf(1.6)));
            // Their ends hang over.
            let sag = s.trunk.bend.to_radians() * 3.2 * u.powi(3) / steps as f64;
            d = (d + (out - Y * 0.4) * sag + own).unit();
            p += d * (high / steps as f64);
        }
        for k in (steps as f64 * s.crown.from) as usize..steps {
            knots.push((g.branches.len(), k, k as f64 / steps as f64));
        }
        g.branches.push(b);
    }
    let o = &s.leaf;
    let wanted = o.n as f64 * s.full / o.on_shoot();
    let each = 4.0;
    let twigs = (wanted / each).round().max(1.0) as usize;
    for i in 0..twigs {
        let (on, k, u) = knots[(i as f64 / twigs as f64 * knots.len() as f64) as usize];
        let (at, along, limb) = {
            let b = &g.branches[on];
            (b.p[k], (b.p[k + 1] - b.p[k]).unit(), b.limb)
        };
        let round = i as f64 * 2.399_963 + rng.near() * 0.6;
        let side = turn(beside(along), along, round);
        let a = mix(twig.angle[0], twig.angle[1], rng.next()).to_radians();
        let mut d = (along * a.cos() + side * a.sin()).unit();
        let long = twig.length * rng.from(0.55, 1.2) * mix(1.15, 0.45, u);
        let mut b = Branch { on: Some((on, k)), limb, ..Branch::default() };
        let mut p = at;
        for m in 0..=5 {
            let w = m as f64 / 5.0;
            b.p.push(p);
            b.r.push(0.0042 * (1.0 - 0.75 * w));
            d = (d - Y * (0.10 - 0.16 * twig.up)).unit();
            p += d * (long / 5.0);
        }
        for m in 0..each as usize {
            let w = 1.0 - m as f64 / each * 0.72;
            let j = ((w * 5.0) as usize).min(4);
            let at = b.p[j].lerp(b.p[j + 1], (w * 5.0 - j as f64).min(1.0));
            let flat = turn(beside(d), d, rng.next() * TAU);
            let dir = (d + flat * if m == 0 { 0.2 } else { 0.9 } - Y * 0.15).unit();
            g.shoots.push(Shoot {
                at,
                dir,
                out: (side + Y * 0.3).unit(),
                long: o.shoot * rng.from(0.75, 1.25),
                sway: Sway { bough: 0.4 + 0.5 * u, limb, leaf: 0.0, own: rng.next() },
                seen: rng.from(0.35, 1.0),
                hangs: false,
            });
        }
        g.branches.push(b);
    }
    swayed(&mut g.branches);
    Ok(g)
}
