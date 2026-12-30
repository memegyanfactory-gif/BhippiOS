//! Palms and ferns: long leaves from one place, each a stalk with a row of
//! leaflets to both sides, or with a fan at its end.

use std::f64::consts::{PI, TAU};

use crate::dress::Green;
use crate::grow::{Branch, Grown, swayed};
use crate::leaf::{Blade, LOOKS, Stand, blade, width};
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

/// The leaflets.
pub fn dress(s: &Spec, l: &LeafSpec, g: &Grown, to: &mut Green, far: bool) {
    let Some(f) = &s.frond else { return };
    let plain = LeafSpec {
        half: Vec::new(),
        whole: vec![{
            let w = width(l) * 0.5;
            [[-w * 0.8, 0.0], [w * 0.8, 0.0], [w * 0.5, 1.0], [-w * 0.5, 1.0]]
        }],
        parts: Vec::new(),
        stalk: [0.0; 2],
        ..l.clone()
    };
    let l = if far { &plain } else { l };
    let blades: Vec<Blade> = [(0.7, 0.5), (1.0, 1.0), (1.3, 1.3), (0.9, 1.6), (1.1, 0.8)]
        .iter()
        .map(|(fold, curl)| blade(l, l.fold * fold, l.curl * curl))
        .collect();
    let mut rng = Rng::part(s.seed, 2);
    let o = &s.leaf;
    let fronds = g.branches.len().max(2) - 1;
    let pairs = if far { (2900 / (fronds * 2)).clamp(3, f.pairs) } else { f.pairs };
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
        if f.sheet > 0.0 {
            sheet(s, f, &at, flat, old, [b.limb, b.sway[last]], far, to, &mut rng);
            continue;
        }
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
}

/// One wide blade along a stalk, torn between its side veins by the wind.
#[allow(clippy::too_many_arguments)]
fn sheet(
    s: &Spec,
    f: &Frond,
    at: &dyn Fn(f64) -> (V, V),
    flat: V,
    old: bool,
    [limb, bough]: [f64; 2],
    far: bool,
    to: &mut Green,
    rng: &mut Rng,
) {
    let own = rng.next();
    let look = (rng.next() * LOOKS as f64) as usize;
    let row = if old { 3 } else { 1 };
    let cols = if far { 1 } else { 3 };
    for sign in [1.0, -1.0] {
        // Where it is torn, and how far each piece hangs.
        let mut cuts: Vec<f64> = (0..f.tears).map(|_| rng.next()).collect();
        cuts.extend([0.0, 1.0]);
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|a, b| (*a - *b).abs() < 0.02);
        for w in cuts.windows(2) {
            let rows = if far { 1 } else { (((w[1] - w[0]) * 16.0).ceil() as usize).max(1) };
            let hang = s.leaf.droop * rng.from(0.5, 1.6) * if old { 2.2 } else { 1.0 };
            let base = to.leaf.p.len() as u32;
            let first = to.leaf.q.len();
            for k in 0..=rows {
                let t = mix(w[0], w[1], k as f64 / rows as f64);
                let u = f.bare + (1.0 - f.bare) * t;
                let (p, along) = at(u.min(0.999));
                let up = flat.cross(along).unit();
                let up = if up.y < 0.0 { up * -1.0 } else { up };
                let half =
                    f.sheet * 0.5 * (PI * (0.04 + 0.94 * t.powf(0.85))).sin().max(0.03).powf(0.42);
                let gap = if k == 0 || k == rows { 0.96 } else { 1.0 };
                for c in 0..=cols {
                    let x = c as f64 / cols as f64;
                    let a = f.lift - hang * x * 1.3;
                    // Side veins run slightly forward.
                    let q = p
                        + (flat * sign * a.cos() + up * a.sin()) * (half * x * gap)
                        + along * (half * x * 0.16);
                    let uv = [
                        (look as f64 + 0.5 + sign * x * 0.46) / LOOKS as f64,
                        (row as f64 + 0.97 - 0.94 * t) / 4.0,
                    ];
                    let sway = Sway { bough: bough * u, limb, leaf: 0.5 * x, own };
                    to.leaf.point(q, V::default(), uv, sway);
                }
            }
            let m = cols as u32 + 1;
            for k in 0..rows as u32 {
                for c in 0..cols as u32 {
                    let i = base + k * m + c;
                    to.leaf.q.push([i, i + 1, i + m + 1, i + m]);
                }
            }
            to.leaf.lit(base as usize, first, Some(Y));
        }
    }
    to.n += 1;
}

/// What is left of older leaves up the stem: broad stubs in a spiral, cut or
/// broken off, worn shorter the lower they are.
pub fn boots(s: &Spec, g: &Grown, to: &mut Mesh, tile: f64) {
    let (Some(f), Some(b)) = (&s.frond, g.branches.first()) else { return };
    // Round below and hollow above, as seen from its end.
    const FORM: [P2; 8] = [
        [-1.0, 0.10],
        [-0.72, -0.62],
        [0.0, -1.0],
        [0.72, -0.62],
        [1.0, 0.10],
        [0.62, 0.34],
        [0.0, 0.12],
        [-0.62, 0.34],
    ];
    let n = b.p.len() - 1;
    let mut rng = Rng::part(s.seed, 9);
    for i in 0..f.stubs {
        let down = (i as f64 + 0.5) / f.stubs as f64;
        let x = ((1.0 - down * f.stub_share) * n as f64).min(n as f64 - 1e-6);
        let k = x as usize;
        let c = b.p[k].lerp(b.p[k + 1], x - k as f64);
        let r = mix(b.r[k], b.r[k + 1], x - k as f64);
        let along = (b.p[k + 1] - b.p[k]).unit();
        let a = i as f64 * 2.399_963 + rng.near() * 0.07;
        let out = v(a.cos(), 0.0, a.sin()).across(along).unit();
        let side = along.cross(out);
        let worn = smooth(0.25, 1.0, down * f.stub_share / 0.95);
        let long = f.stub[1] * rng.from(0.78, 1.18) * (1.0 - 0.55 * worn);
        let wide = f.stub[0] * 0.5 * rng.from(0.92, 1.08);
        let thick = f.stub[2] * 0.5 * (1.0 - 0.3 * worn);
        let cut = rng.near() * 0.25;
        let own = [rng.next(), rng.next()];
        let mut rows: Vec<Vec<V>> = Vec::new();
        for u in [0.0, 0.32, 0.68, 1.0] {
            let lean = mix(0.10, 0.62, u) * (1.0 - 0.4 * worn);
            let at = c
                + out * (r * 0.95 + thick * 0.6 + long * u * lean * 0.62)
                + along * (long * (u - 0.12));
            let up = (along * (lean * -0.9) + out).unit();
            let (w, h) = (wide * (1.0 - 0.52 * u), thick * (1.0 - 0.30 * u));
            let row = FORM.iter().map(|[x, y]| {
                let torn = if u == 1.0 { along * (x * cut * wide) } else { V::default() };
                at + side * (x * w) - up * (y * h) + torn
            });
            rows.push(row.collect());
        }
        let m = FORM.len();
        let mut round = vec![0.0];
        for j in 1..=m {
            round.push(round[j - 1] + (rows[1][j % m] - rows[1][j - 1]).len());
        }
        let mut ids: Vec<Vec<u32>> = Vec::new();
        for (k, row) in rows.iter().enumerate() {
            let mid = row.iter().fold(V::default(), |a, p| a + *p) * (1.0 / m as f64);
            ids.push(
                (0..=m)
                    .map(|j| {
                        let uv = [
                            round[j] / tile + own[0],
                            1.0 - own[1] - long * [0.0, 0.32, 0.68, 1.0][k] / tile,
                        ];
                        to.point(row[j % m], (row[j % m] - mid).unit(), uv, Sway::default())
                    })
                    .collect(),
            );
        }
        for k in 0..rows.len() - 1 {
            for j in 0..m {
                to.q.push([ids[k][j], ids[k][j + 1], ids[k + 1][j + 1], ids[k + 1][j]]);
            }
        }
        // Its end.
        let row = &rows[rows.len() - 1];
        let face = (row[0] - row[4]).cross(row[2] - row[6]).unit();
        let face = if face.dot(along) < 0.0 { face * -1.0 } else { face };
        let end: Vec<u32> = (0..m)
            .map(|j| {
                let uv = [own[0] + FORM[j][0] * wide / tile, own[1] + FORM[j][1] * thick / tile];
                to.point(row[j], face, uv, Sway::default())
            })
            .collect();
        for q in [[0, 1, 6, 7], [1, 2, 3, 6], [3, 4, 5, 6]] {
            to.q.push(q.map(|j| end[j]));
        }
    }
    // All of them look outwards.
    for q in &mut to.q {
        let [a, c, d, e] = q.map(|i| to.p[i as usize]);
        if (d - a).cross(e - c).dot(to.n[q[0] as usize]) < 0.0 {
            q.reverse();
        }
    }
}
