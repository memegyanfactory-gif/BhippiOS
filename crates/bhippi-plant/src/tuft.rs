//! What grows from one foot without wood: grasses, reeds, wheat, and flowers
//! on stems of their own.

use std::f64::consts::TAU;

use crate::dress::{Green, season};
use crate::grow::{Branch, Grown, Shoot, swayed};
use crate::leaf::{Blade, LOOKS, SEASONS, Stand, blade};
use crate::math::*;
use crate::mesh::Sway;
use crate::spec::*;

/// A place on the ground it covers, and the way out from its middle.
fn foot(f: &Tuft, i: usize, n: usize, rng: &mut Rng) -> (V, V, f64) {
    let o = i as f64 * 2.399_963 + rng.near() * 0.5;
    let t = ((i as f64 + rng.next()) / n.max(1) as f64).sqrt();
    let way = v(o.cos(), 0.0, o.sin());
    let at = if f.bed[0] > 0.0 {
        // A bed: evenly over an oblong.
        v(rng.near() * f.bed[0] * 0.5, 0.0, rng.near() * f.bed[1] * 0.5)
    } else {
        way * (f.spread * t)
    };
    (at, way, t)
}

/// The stems. Their ends are shoots: what blooms there stands on them.
pub fn grow(s: &Spec) -> Result<Grown, String> {
    let f = s.tuft.as_ref().ok_or("the habit tuft needs `tuft`")?;
    let mut g = Grown { step: 0.05, ..Grown::default() };
    let mut rng = Rng::part(s.seed, 1);
    let gap = (f.bed[0] * f.bed[1] / f.stems.max(1) as f64).sqrt() * 0.7;
    let mut taken: Vec<V> = Vec::new();
    for i in 0..f.stems {
        let (mut at, mut way, mut t) = foot(f, i, f.stems, &mut rng);
        for _ in 0..12 {
            if taken.iter().all(|p| (*p - at).len() > gap) {
                break;
            }
            (at, way, t) = foot(f, i, f.stems, &mut rng);
        }
        taken.push(at);
        let long = f.stem[0] * rng.from(1.0 - f.differs, 1.0 + f.differs * 0.6);
        let lean = (f.lean * f.upright * mix(0.25, 1.0, t) * rng.from(0.6, 1.3)).to_radians();
        let mut d = (Y * lean.cos() + way * lean.sin()).unit();
        let steps = 9;
        let mut p = at - Y * 0.015;
        let mut b = Branch { limb: rng.next(), ..Branch::default() };
        let own = rng.way() * 0.03;
        for k in 0..=steps {
            let u = k as f64 / steps as f64;
            b.p.push(p);
            b.r.push(f.stem[1] * (1.0 - 0.45 * u));
            let sag = f.sag.to_radians() / steps as f64 * 2.0 * u;
            d = (d + way * sag + own).unit();
            p += d * (long / steps as f64);
        }
        let top = b.p[steps];
        g.shoots.push(Shoot {
            at: top,
            dir: (top - b.p[steps - 1]).unit(),
            out: way,
            long: 0.1,
            sway: Sway { bough: 0.9, limb: b.limb, leaf: 0.0, own: rng.next() },
            seen: 1.0,
            hangs: false,
        });
        g.branches.push(b);
    }
    swayed(&mut g.branches);
    for (b, sh) in g.branches.iter_mut().zip(&mut g.shoots) {
        // The whole stem gives way, more towards its end.
        let last = b.p.len() - 1;
        b.sway = (0..=last).map(|k| 0.55 * (k as f64 / last as f64).powf(1.5)).collect();
        sh.sway.bough = 0.55;
    }
    Ok(g)
}

/// Long leaves from the ground, and leaves on the stems.
pub fn dress(s: &Spec, o: &Leaves, l: &LeafSpec, g: &Grown, to: &mut Green, far: bool) {
    let Some(f) = &s.tuft else { return };
    let mut rng = Rng::part(s.seed, 2);
    let n = if far { (f.blades / 6).clamp(6.min(f.blades), 60) } else { f.blades };
    let more = if far { (f.blades as f64 / n.max(1) as f64).sqrt() } else { 1.0 };
    let along = if far { 2 } else { f.quads[1].max(1) };
    let across = if far { 1 } else { f.quads[0].max(1) };
    for i in 0..n {
        let (at, way, t) = foot(f, i, n, &mut rng);
        let own = rng.next();
        let old = rng.next() < f.dry;
        let long = f.blade[0] * rng.from(0.50, 1.10) * (1.0 - 0.25 * t);
        let wide = f.blade[1] * rng.from(0.75, 1.15) * more;
        let mut a = (f.lean * mix(0.3, 1.0, t) * rng.from(0.5, 1.5)).to_radians();
        let bow = f.bow * rng.from(0.45, 1.35) * if old { 1.5 } else { 1.0 };
        let turned = rng.near() * 0.7;
        let way = turn(way, Y, turned);
        let side0 = turn(Y.cross(way), Y, rng.near() * 0.5);
        let limb = rng.next();
        let Some(row) = season(s, l, own) else { continue };
        let row = if old { 3 } else { row };
        let look = ((rng.next() * 5.0 + t * 1.6) as usize).min(6);
        let base = to.leaf.p.len() as u32;
        let mut p = at - Y * 0.01;
        for k in 0..=along {
            let u = k as f64 / along as f64;
            let d = Y * a.cos() + way * a.sin();
            let side = side0.across(d).unit();
            let up = side.cross(d) * -1.0;
            let up = if up.dot(Y) < 0.0 { up * -1.0 } else { up };
            let form = f.form(u) * wide * 0.5;
            for j in 0..=across {
                let c = j as f64 / across as f64 * 2.0 - 1.0;
                let q = p + side * (c * form) + up * (c.abs() * form * f.fold);
                let n = (up - side * (c * f.fold)).unit().lerp(Y, 0.45).unit();
                let uv = [
                    (look as f64 + 0.5 + c * 0.44) / LOOKS as f64,
                    (row as f64 + 0.97 - 0.94 * u) / SEASONS.len() as f64,
                ];
                let sway = Sway { bough: 0.6 * u.powf(1.4), limb, leaf: 0.6 * u, own };
                to.leaf.point(q, n, uv, sway);
            }
            for j in (1..across).rev().filter(|_| f.thick > 0.0) {
                // Its other side, round below.
                let c = j as f64 / across as f64 * 2.0 - 1.0;
                let deep = f.thick * form * 2.0 * (1.0 - c * c).sqrt() * (1.0 - 0.6 * u);
                let q = p + side * (c * form) + up * (c.abs() * form * f.fold - deep);
                let uv = [
                    (look as f64 + 0.5 + c * 0.44) / LOOKS as f64,
                    (row as f64 + 0.97 - 0.94 * u) / SEASONS.len() as f64,
                ];
                let sway = Sway { bough: 0.6 * u.powf(1.4), limb, leaf: 0.6 * u, own };
                to.leaf.point(q, (side * c - up).unit(), uv, sway);
            }
            a += bow * (0.35 + 1.3 * u) / along as f64;
            p += (Y * a.cos() + way * a.sin()) * (long / along as f64);
        }
        let round = f.thick > 0.0 && across > 1;
        let m = if round { 2 * across as u32 } else { across as u32 + 1 };
        for k in 0..along as u32 {
            for j in 0..if round { m } else { m - 1 } {
                let (b, next) = (base + k * m + j, base + k * m + (j + 1) % m);
                to.leaf.q.push([b, next, next + m, b + m]);
            }
        }
        to.n += 1;
    }
    if f.on == 0 {
        return;
    }
    let blades: Vec<Blade> = [(0.7, 0.5), (1.0, 1.0), (1.3, 1.4), (0.9, 1.7)]
        .iter()
        .map(|(a, b)| blade(l, l.fold * a, l.curl * b))
        .collect();
    let (many, large) = if far { (f.on.div_ceil(3), 1.6) } else { (f.on, 1.0) };
    for b in &g.branches {
        let last = b.p.len() - 1;
        let first = rng.next() * TAU;
        for k in 0..many {
            let t = mix(f.on_from[0], f.on_from[1], (k as f64 + rng.from(0.2, 0.8)) / many as f64);
            let x = (t * last as f64).min(last as f64 - 1e-6);
            let i = x as usize;
            let p = b.p[i].lerp(b.p[i + 1], x - i as f64);
            let along = (b.p[i + 1] - b.p[i]).unit();
            let own = rng.next();
            let Some(row) = season(s, l, own) else { continue };
            let side = turn(beside(along), along, first + k as f64 * 2.399_963);
            let a = (o.angle + rng.near() * 12.0).to_radians();
            let way = (along * a.cos() + side * a.sin() - Y * o.droop).unit();
            let up = Y.across(way).unit();
            let size = o.size * large * mix(1.0, f.on_top, t) * rng.from(0.82, 1.12);
            let look = 1 + (rng.next() * 5.0) as usize;
            let sway = Sway { bough: b.sway[i], limb: b.limb, leaf: 0.0, own };
            let one = &blades[(rng.next() * blades.len() as f64) as usize % blades.len()];
            let at = p + side * (b.r[i] * 0.7);
            one.put(&mut to.leaf, &Stand { at, way, up, size }, look, row, sway, up, 0.2);
            to.n += 1;
        }
    }
}
