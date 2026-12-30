//! Palms and ferns: long leaves from one place, each a stalk with a row of
//! leaflets to both sides, or with a fan at its end.

use std::f64::consts::{PI, TAU};

use crate::dress::{Green, stem};
use crate::grow::{Branch, Grown, swayed};
use crate::leaf::{Blade, LOOKS, Stand, blade};
use crate::math::*;
use crate::mesh::{Mesh, Sway};
use crate::spec::*;

/// The stem alone: a line that leaves the ground at a lean and rights itself.
pub fn grow(s: &Spec) -> Result<Grown, String> {
    let f = s.frond.as_ref().ok_or("the habit fronds needs `frond`")?;
    let mut g = Grown { step: 0.2, ..Grown::default() };
    let tall = s.height * s.trunk.fork;
    let mut rng = Rng::part(s.seed, 1);
    let round = rng.next() * TAU;
    let side = v(round.cos(), 0.0, round.sin());
    let across = v(-round.sin(), 0.0, round.cos());
    let mut b = Branch::default();
    let steps = 26;
    let low = if tall > 0.1 { -(0.35 * s.trunk.r + 0.06) } else { -0.02 };
    for k in 0..=steps {
        let t = k as f64 / steps as f64;
        let y = mix(low, tall.max(0.03), t);
        let go = s.trunk.lean.to_radians().tan() * tall * (t - 0.5 * t * t);
        let bend = s.trunk.bend.to_radians() * tall * 0.10;
        let own = v(wave(t * 3.0, s.seed as i64), 0.0, wave(t * 3.0, s.seed as i64 + 5));
        b.p.push(side * go + own * (bend * smooth(0.0, 0.4, t)) + across * 0.0 + Y * y);
        b.r.push(s.trunk.r * (1.0 - 0.5 * s.trunk.taper * t));
    }
    g.branches.push(b);
    let top = steps;
    for i in 0..f.n + f.dead {
        let dead = i >= f.n;
        let t = if dead { 1.0 } else { i as f64 / (f.n.max(2) - 1) as f64 };
        let o = i as f64 * 2.399_963 + rng.near() * 0.25;
        let a =
            if dead { f.up[1] + rng.from(18.0, 40.0) } else { mix(f.up[0], f.up[1], t.powf(0.8)) }
                + rng.near() * 5.0;
        let long = f.long * (0.62 + 0.38 * (t * 3.0).min(1.0)) * rng.from(0.88, 1.08);
        let (sin, cos) = a.to_radians().sin_cos();
        let out = v(o.cos(), 0.0, o.sin());
        let mut d = (out * sin + Y * cos).unit();
        // The youngest stand in the middle.
        let base = g.branches[0].p[top] + out * (s.trunk.r * 0.35 * t)
            - Y * (s.trunk.r * 1.1 * t + if dead { rng.next() * s.trunk.r * 2.0 } else { 0.0 });
        let mut p = base;
        let mut w = Branch { on: Some((0, top)), limb: rng.next(), ..Branch::default() };
        let steps = 12;
        for k in 0..=steps {
            let u = k as f64 / steps as f64;
            w.p.push(p);
            w.r.push(f.r * (1.0 - 0.82 * u) * (1.0 + 1.3 * (1.0 - u * 6.0).max(0.0)));
            let sag = f.bow.to_radians() / steps as f64 * (0.35 + 1.3 * u) * (0.5 + 0.8 * t);
            d = (d - Y.across(d).unit() * sag + rng.way() * 0.012).unit();
            p += d * (long / steps as f64);
        }
        g.branches.push(w);
    }
    swayed(&mut g.branches);
    Ok(g)
}

/// The leaflets, the old stubs on the stem. How many leaflets.
pub fn dress(s: &Spec, l: &LeafSpec, g: &Grown, to: &mut Green, thin: &mut Mesh, far: bool) {
    let Some(f) = &s.frond else { return };
    let blades: Vec<Blade> = [(0.7, 0.5), (1.0, 1.0), (1.3, 1.3), (0.9, 1.6), (1.1, 0.8)]
        .iter()
        .map(|(fold, curl)| blade(l, l.fold * fold, l.curl * curl))
        .collect();
    let mut rng = Rng::part(s.seed, 2);
    let o = &s.leaf;
    let pairs = if far { (f.pairs / 4).max(6) } else { f.pairs };
    let wide = if far { (f.pairs as f64 / pairs as f64).sqrt() } else { 1.0 };
    for (i, b) in g.branches.iter().enumerate().skip(1) {
        let old = i > f.n;
        let last = b.p.len() - 1;
        let row = if old { 3 } else { 1 };
        let outer = i as f64 / f.n.max(1) as f64;
        let base = if old { 1.0 } else { 2.2 * outer };
        let at = |u: f64| {
            let x = (u * last as f64).clamp(0.0, last as f64 - 1e-6);
            let k = x.floor() as usize;
            let p = b.p[k].lerp(b.p[k + 1], x - k as f64);
            let along = (b.p[k + 1] - b.p[k])
                .unit()
                .lerp((b.p[(k + 2).min(last)] - b.p[(k + 1).min(last - 1)]).unit(), x - k as f64);
            (p, along.unit())
        };
        let flat = (b.p[last / 2] - b.p[0]).cross(Y);
        let flat = if flat.len() < 1e-3 { v(1.0, 0.0, 0.0) } else { flat.unit() };
        let mut put = |at: V, way: V, up: V, size: f64, u: f64, rng: &mut Rng| {
            let look = ((base * 0.4 + rng.next() * 2.2) as usize).min(LOOKS - 1);
            let bough = b.sway[((u * last as f64) as usize).min(last)];
            let sway = Sway { bough, limb: b.limb, leaf: 0.0, own: rng.next() };
            let one = &blades[(rng.next() * blades.len() as f64) as usize % blades.len()];
            let up = up.across(way).unit();
            one.put(&mut to.leaf, &Stand { at, way, up, size }, look, row, sway, up, 0.0);
            to.n += 1;
        };
        if f.fan {
            let (p, along) = at(0.999);
            let up = flat.cross(along).unit();
            let up = if up.y < 0.0 { up * -1.0 } else { up };
            let n = pairs * 2;
            for j in 0..n {
                let t = (j as f64 + 0.5) / n as f64 * 2.0 - 1.0;
                let a = t * f.angle[0].to_radians();
                let droop = o.droop * if old { 1.6 } else { 1.0 };
                let way = along * a.cos() + flat * a.sin() + up * (f.lift * 0.4 * (1.0 - t.abs()))
                    - Y * (droop * 0.30);
                let size = o.size * (0.72 + 0.28 * (a * 0.5).cos()) * rng.from(0.94, 1.05);
                put(p, way.unit(), up, size, 1.0, &mut rng);
            }
            continue;
        }
        for j in 0..pairs {
            let t = (j as f64 + 0.5) / pairs as f64;
            let u = f.bare + (1.0 - f.bare) * t;
            let (p, along) = at(u);
            let up = flat.cross(along).unit();
            // Longest a third of the way out, short at its tip.
            let form = ((PI * (0.10 + 0.86 * t.powf(0.8))).sin()).max(0.05).powf(0.65);
            for sign in [1.0, -1.0] {
                let a = (mix(f.angle[0], f.angle[1], t) + rng.near() * 4.0).to_radians();
                let lift = f.lift + if f.many { rng.near() * 0.75 } else { rng.near() * 0.08 };
                let side = flat * sign;
                let way = along * a.cos() + (side + up * lift).unit() * a.sin();
                let sag = o.droop * if old { 1.8 } else { 1.0 };
                let way = (way - Y * sag).unit();
                let look = (up - side * lift).unit();
                put(p, way, look, o.size * form * wide * rng.from(0.92, 1.06), u, &mut rng);
            }
        }
        // It ends in one.
        let (p, along) = at(0.995);
        put(p, along, flat.cross(along).unit(), o.size * 0.35, 1.0, &mut rng);
    }
    if far {
        return;
    }
    // What is left of older ones, up the stem.
    let stemline = &g.branches[0];
    let n = stemline.p.len() - 1;
    for i in 0..f.stubs {
        let t = 1.0 - (i as f64 / f.stubs as f64) * f.stub_share;
        let x = (t * n as f64).min(n as f64 - 1e-6);
        let k = x as usize;
        let c = stemline.p[k].lerp(stemline.p[k + 1], x - k as f64);
        let r = stemline.r[k];
        let a = i as f64 * 2.399_963;
        let out = v(a.cos(), 0.0, a.sin());
        let long = r * rng.from(0.55, 1.1);
        let way = (out * 0.75 + Y).unit();
        stem(
            thin,
            c + out * (r * 0.72) - Y * (r * 0.2),
            c + out * (r * 0.95) + way * long,
            [r * 0.26, r * 0.15],
            4,
            [Sway::default(); 2],
            0.3,
        );
    }
}
