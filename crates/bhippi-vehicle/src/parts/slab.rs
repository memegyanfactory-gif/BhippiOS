//! Plates cut to an outline: frames, gussets, booms, armour, the sides of a
//! bucket. Two flat faces, rounded edges, holes that go through; all quads.

use std::f64::consts::TAU;

use crate::math::*;
use crate::mats::Mat;
use crate::mesh::Geo;
use crate::spec::Side;

type P = [f64; 2];

pub(crate) struct SlabShape<'a> {
    /// The outline, `[a, b]` or `[a, b, corner radius]`, as seen from `v`.
    pub p: &'a [Vec<f64>],
    pub v: Side,
    /// Where its middle lies on the way through it.
    pub at: f64,
    pub thick: f64,
    /// Radius of its edges.
    pub r: f64,
    pub quad: f64,
    /// The points that are the four corners of its grid; empty: the sharpest.
    pub corners: &'a [usize],
    /// Holes that go through, `[a, b, radius]`.
    pub holes: &'a [Vec<f64>],
}

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}
fn on(a: P, d: P, k: f64) -> P {
    [a[0] + d[0] * k, a[1] + d[1] * k]
}
fn len(a: P) -> f64 {
    a[0].hypot(a[1])
}
fn unit(a: P) -> P {
    let l = len(a).max(1e-12);
    [a[0] / l, a[1] / l]
}
fn cross(a: P, b: P) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn mid(a: P, b: P, t: f64) -> P {
    [mix(a[0], b[0], t), mix(a[1], b[1], t)]
}
fn spun(a: P, by: f64) -> P {
    let (s, c) = by.sin_cos();
    [a[0] * c - a[1] * s, a[0] * s + a[1] * c]
}

/// The outline, anticlockwise, each corner drawn as an arc: its points, the
/// way out of the plate at each, and where each drawn corner went.
fn rounded(p: &[(P, f64)], least: f64) -> (Vec<(P, P)>, Vec<usize>) {
    let n = p.len();
    let (mut out, mut place) = (Vec::new(), Vec::new());
    for i in 0..n {
        let (a, b, c) = (p[(i + n - 1) % n].0, p[i].0, p[(i + 1) % n].0);
        let (u, w) = (unit(sub(b, a)), unit(sub(c, b)));
        let turn = cross(u, w).atan2(u[0] * w[0] + u[1] * w[1]);
        let way = [u[1], -u[0]];
        if turn.abs() < 2e-3 {
            place.push(out.len());
            out.push((b, way));
            continue;
        }
        let half = (turn.abs() / 2.0).tan();
        let far = (p[i].1.max(least) * half).min(0.48 * len(sub(b, a)).min(len(sub(c, b))));
        let r = far / half;
        // Never further than a millimetre from the true arc.
        let step =
            (2.0 * (1.0 - (0.001 / r.max(0.001)).min(1.0)).acos()).to_degrees().clamp(6.0, 45.0);
        let steps = 2 * ((turn.abs().to_degrees() / 2.0 / step).ceil() as usize).max(1);
        // On the side it turns to.
        let first = on(b, u, -far);
        let o = on(first, way, if turn > 0.0 { -r } else { r });
        place.push(out.len() + steps / 2);
        for k in 0..=steps {
            let by = turn * k as f64 / steps as f64;
            let q = spun(sub(first, o), by);
            out.push(([o[0] + q[0], o[1] + q[1]], spun(way, by)));
        }
    }
    (out, place)
}

/// One of the four sides, measured from 0 to 1.
struct Way {
    s: Vec<f64>,
    p: Vec<(P, P)>,
    long: f64,
}

impl Way {
    fn new(p: Vec<(P, P)>) -> Way {
        let mut s = vec![0.0];
        for w in p.windows(2) {
            s.push(s[s.len() - 1] + len(sub(w[1].0, w[0].0)));
        }
        let long = s[s.len() - 1].max(1e-9);
        s.iter_mut().for_each(|x| *x /= long);
        Way { s, p, long }
    }
    /// The place and the way out there.
    fn at(&self, t: f64) -> (P, P) {
        let k = self.s.partition_point(|s| *s <= t).clamp(1, self.s.len() - 1);
        let (a, b) = (self.s[k - 1], self.s[k]);
        let f = if b - a > 1e-12 { ((t - a) / (b - a)).clamp(0.0, 1.0) } else { 0.0 };
        let (p, q) = (self.p[k - 1], self.p[k]);
        (mid(p.0, q.0, f), unit(mid(p.1, q.1, f)))
    }
}

/// Stops across the plate: the measure of the grid and the place on each of
/// the two sides it joins, so that both keep every corner they have.
#[derive(Clone, Copy)]
struct Stop {
    t: f64,
    a: f64,
    b: f64,
}

fn joined(a: &Way, b: &Way) -> Vec<Stop> {
    let mut pairs = vec![(0.0, 0.0)];
    let (x, y) = (&a.s[1..a.s.len() - 1], &b.s[1..b.s.len() - 1]);
    let (mut i, mut j) = (0, 0);
    while i < x.len() && j < y.len() {
        let d = (x[i] - y[j]).abs();
        let next = [x.get(i + 1).map(|v| (v - y[j]).abs()), y.get(j + 1).map(|v| (x[i] - v).abs())];
        let better = next.iter().any(|n| n.is_some_and(|n| n < d));
        if d < 0.03 && !better {
            pairs.push((x[i], y[j]));
            i += 1;
            j += 1;
        } else if x[i] < y[j] {
            i += 1;
        } else {
            j += 1;
        }
    }
    pairs.push((1.0, 1.0));
    let map = |v: f64, k: fn(&(f64, f64)) -> f64, o: fn(&(f64, f64)) -> f64| -> f64 {
        let i = pairs.iter().position(|p| k(p) >= v).unwrap_or(pairs.len() - 1).max(1);
        let (p, q) = (&pairs[i - 1], &pairs[i]);
        let f = (v - k(p)) / (k(q) - k(p)).max(1e-12);
        mix(o(p), o(q), f.clamp(0.0, 1.0))
    };
    let mut all: Vec<Stop> = pairs.iter().map(|p| Stop { t: p.0, a: p.0, b: p.1 }).collect();
    for v in x {
        if !pairs.iter().any(|p| p.0 == *v) {
            all.push(Stop { t: *v, a: *v, b: map(*v, |p| p.0, |p| p.1) });
        }
    }
    for v in y {
        if !pairs.iter().any(|p| p.1 == *v) {
            let t = map(*v, |p| p.1, |p| p.0);
            all.push(Stop { t, a: t, b: *v });
        }
    }
    all.sort_by(|p, q| p.t.total_cmp(&q.t));
    all.dedup_by(|q, p| (q.a - p.a).abs() < 1e-6 && (q.b - p.b).abs() < 1e-6);
    all
}

fn between(all: &[Stop], t: f64) -> Stop {
    let k = all.partition_point(|s| s.t <= t).clamp(1, all.len() - 1);
    let (p, q) = (all[k - 1], all[k]);
    let f = ((t - p.t) / (q.t - p.t).max(1e-12)).clamp(0.0, 1.0);
    Stop { t, a: mix(p.a, q.a, f), b: mix(p.b, q.b, f) }
}

/// Puts more stops where two lie too far apart.
fn filled(all: &[Stop], long: [f64; 2], quad: f64) -> Vec<Stop> {
    let mut o = vec![all[0]];
    for w in all.windows(2) {
        let l = ((w[1].a - w[0].a) * long[0]).max((w[1].b - w[0].b) * long[1]);
        let n = ((l / quad).ceil() as usize).max(1);
        o.extend((1..=n).map(|k| between(w, mix(w[0].t, w[1].t, k as f64 / n as f64))));
    }
    o
}

/// The four sides: below, right, above, left, the last two turned round.
struct Four([Way; 4]);

impl Four {
    fn at(&self, u: Stop, v: Stop, less: f64) -> P {
        let edge = |w: &Way, t: f64| {
            let (p, n) = w.at(t);
            on(p, n, -less)
        };
        let [low, right, high, left] = &self.0;
        let (b, t) = (edge(low, u.a), edge(high, u.b));
        let (l, r) = (edge(left, v.a), edge(right, v.b));
        let c = [edge(low, 0.0), edge(low, 1.0), edge(high, 1.0), edge(high, 0.0)];
        let (x, y) = (u.t, v.t);
        [0, 1].map(|k| {
            mix(b[k], t[k], y) + mix(l[k], r[k], x)
                - mix(mix(c[0][k], c[1][k], x), mix(c[3][k], c[2][k], x), y)
        })
    }
}

struct Hole {
    c: P,
    r: f64,
    u: [f64; 2],
    v: [f64; 2],
}

pub(crate) fn slab(s: &SlabShape, m: Mat) -> Result<Geo, String> {
    let bad = |why: &str| format!("slab {:?}: {why}", s.p.first().unwrap_or(&Vec::new()));
    let mut p: Vec<(P, f64)> = Vec::new();
    for q in s.p {
        let [a, b, ..] = q.as_slice() else { return Err(bad("a point is [a, b, radius]")) };
        p.push(([*a, *b], q.get(2).copied().unwrap_or(0.0)));
    }
    let mut corners: Vec<usize> = s.corners.to_vec();
    if p.len() == 3 && corners.is_empty() {
        // A triangle is a square with one corner that is none.
        let l = |i: usize| len(sub(p[(i + 1) % 3].0, p[i].0));
        let k = if l(0) >= l(1) && l(0) >= l(2) {
            0
        } else if l(1) >= l(2) {
            1
        } else {
            2
        };
        p.insert(k + 1, (mid(p[k].0, p[(k + 1) % 3].0, 0.5), 0.0));
    }
    let n = p.len();
    if n < 4 || corners.iter().any(|c| *c >= n) {
        return Err(bad("it needs three points or more, and corners among them"));
    }
    let area: f64 = (0..n).map(|i| cross(p[i].0, p[(i + 1) % n].0)).sum();
    if area < 0.0 {
        p.reverse();
        corners.iter_mut().for_each(|c| *c = n - 1 - *c);
    }
    if corners.len() != 4 {
        let turn = |i: usize| {
            let (a, b, c) = (p[(i + n - 1) % n].0, p[i].0, p[(i + 1) % n].0);
            let (u, w) = (unit(sub(b, a)), unit(sub(c, b)));
            cross(u, w).atan2(u[0] * w[0] + u[1] * w[1])
        };
        let mut all: Vec<usize> = (0..n).collect();
        all.sort_by(|a, b| turn(*b).total_cmp(&turn(*a)));
        corners = all[..4].to_vec();
    }
    corners.sort_unstable();
    let r = s.r.max(0.0004).min(s.thick * 0.45);
    let (line, place) = rounded(&p, r * 1.6 + 0.0004);
    let part = |a: usize, b: usize| -> Vec<(P, P)> {
        let b = if b <= a { b + line.len() } else { b };
        (a..=b).map(|i| line[i % line.len()]).collect()
    };
    let k: Vec<usize> = corners.iter().map(|c| place[*c]).collect();
    let back = |mut v: Vec<(P, P)>| {
        v.reverse();
        v
    };
    let four = Four([
        Way::new(part(k[0], k[1])),
        Way::new(part(k[1], k[2])),
        Way::new(back(part(k[2], k[3]))),
        Way::new(back(part(k[3], k[0]))),
    ]);
    let [low, right, high, left] = &four.0;
    let (mut us, mut vs) = (joined(low, high), joined(left, right));
    // Lines on both sides of each hole, close enough for a round one.
    let mut holes: Vec<Hole> = Vec::new();
    for h in s.holes {
        let [a, b, hr] = h.as_slice() else { return Err(bad("a hole is [a, b, radius]")) };
        let c = [*a, *b];
        let (mut x, mut y, mut w) = (0.5, 0.5, 0.5);
        for _ in 0..7 {
            let (ox, oy) = (x, y);
            let mut best = f64::MAX;
            for i in 0..=16 {
                for j in 0..=16 {
                    let u = (ox + w * (f64::from(i) / 8.0 - 1.0)).clamp(0.0, 1.0);
                    let v = (oy + w * (f64::from(j) / 8.0 - 1.0)).clamp(0.0, 1.0);
                    let d = len(sub(four.at(between(&us, u), between(&vs, v), r), c));
                    if d < best {
                        (best, x, y) = (d, u, v);
                    }
                }
            }
            w /= 5.0;
        }
        let e = 1e-3;
        let p = |u: f64, v: f64| four.at(between(&us, u), between(&vs, v), r);
        let du = len(sub(p(x + e, y), p(x - e, y))) / (2.0 * e);
        let dv = len(sub(p(x, y + e), p(x, y - e))) / (2.0 * e);
        let wide = 1.55 * (hr + r);
        let (hu, hv) = (wide / du.max(1e-6), wide / dv.max(1e-6));
        if x - hu < 0.0 || x + hu > 1.0 || y - hv < 0.0 || y + hv > 1.0 {
            return Err(bad(&format!("the hole at {a}, {b} lies too near its edge")));
        }
        holes.push(Hole { c, r: *hr, u: [x - hu, x + hu], v: [y - hv, y + hv] });
    }
    for h in &holes {
        let k = ((3.1 * h.r / s.quad).ceil() as usize).next_multiple_of(2).clamp(4, 12);
        for (all, w) in [(&mut us, h.u), (&mut vs, h.v)] {
            let old = all.clone();
            all.extend((0..=k).map(|i| between(&old, mix(w[0], w[1], i as f64 / k as f64))));
            all.sort_by(|p, q| p.t.total_cmp(&q.t));
            all.dedup_by(|q, p| q.t - p.t < 1e-7);
        }
    }
    let us = filled(&us, [low.long, high.long], s.quad);
    let vs = filled(&vs, [left.long, right.long], s.quad);
    let (nu, nv) = (us.len() - 1, vs.len() - 1);
    let id = |i: usize, j: usize| j * (nu + 1) + i;
    let mut flat: Vec<P> = Vec::with_capacity((nu + 1) * (nv + 1));
    for v in &vs {
        flat.extend(us.iter().map(|u| four.at(*u, *v, r)));
    }
    let folded = |f: &[P]| -> usize {
        let mut bad = 0;
        for j in 0..nv {
            for i in 0..nu {
                let q = [f[id(i, j)], f[id(i + 1, j)], f[id(i + 1, j + 1)], f[id(i, j + 1)]];
                let a = cross(sub(q[2], q[0]), sub(q[3], q[1]));
                bad += usize::from(a <= 1e-12);
            }
        }
        bad
    };
    // Bent outlines: the lines inside draw together until none crosses.
    let mut rounds = 0;
    while folded(&flat) > 0 {
        rounds += 1;
        if rounds > 60 || !holes.is_empty() {
            return Err(bad(&format!(
                "its grid folds {} times: name other corners with c",
                folded(&flat)
            )));
        }
        for _ in 0..6 {
            for j in 1..nv {
                for i in 1..nu {
                    let q = [
                        flat[id(i - 1, j)],
                        flat[id(i + 1, j)],
                        flat[id(i, j - 1)],
                        flat[id(i, j + 1)],
                    ];
                    flat[id(i, j)] = [0, 1].map(|k| q.iter().map(|p| p[k]).sum::<f64>() / 4.0);
                }
            }
        }
    }
    // Into space.
    let put = |p: P, h: f64| match s.v {
        Side::S => V { x: s.at + h, y: p[1], z: p[0] },
        Side::T => V { x: p[0], y: s.at + h, z: p[1] },
        Side::F | Side::R => V { x: p[0], y: p[1], z: s.at + h },
    };
    let way = |p: P, h: f64| {
        let o = match s.v {
            Side::S => V { x: h, y: p[1], z: p[0] },
            Side::T => V { x: p[0], y: h, z: p[1] },
            Side::F | Side::R => V { x: p[0], y: p[1], z: h },
        };
        o.unit()
    };
    let t = s.thick / 2.0;
    let mut g = Geo::default();
    let mut isl = 0;
    // What each hole takes out of the grid, in lines.
    let mut open: Vec<[usize; 4]> = Vec::new();
    for h in &holes {
        let near = |all: &[Stop], t: f64| {
            let d = |i: &usize| (all[*i].t - t).abs();
            (0..all.len()).min_by(|a, b| d(a).total_cmp(&d(b))).unwrap_or(0)
        };
        open.push([near(&us, h.u[0]), near(&us, h.u[1]), near(&vs, h.v[0]), near(&vs, h.v[1])]);
    }
    for (a, o) in open.iter().enumerate() {
        let hit = |b: &[usize; 4]| o[0] < b[1] && b[0] < o[1] && o[2] < b[3] && b[2] < o[3];
        if open[a + 1..].iter().any(hit) {
            return Err(bad("two holes lie too close together"));
        }
    }
    // How the edge rolls: how far in from the outline, how high, and the way
    // it looks there (out, up).
    let (c, k) = (std::f64::consts::FRAC_1_SQRT_2, 1.0 - std::f64::consts::FRAC_1_SQRT_2);
    let roll = [
        (r, t, 0.0, 1.0),
        (k * r, t - k * r, c, c),
        (0.0, t - r, 1.0, 0.0),
        (0.0, r - t, 1.0, 0.0),
        (k * r, k * r - t, c, -c),
        (r, -t, 0.0, -1.0),
    ];
    for up in [1.0, -1.0] {
        let first = g.p.len() as u32;
        for p in &flat {
            g.vert(put(*p, up * t), *p, isl);
            g.n.push(way([0.0, 0.0], up));
        }
        let mut quad = |q: [u32; 4]| {
            g.quad(if up > 0.0 { q } else { [q[3], q[2], q[1], q[0]] }, m);
        };
        for j in 0..nv {
            for i in 0..nu {
                if open.iter().any(|o| (o[0]..o[1]).contains(&i) && (o[2]..o[3]).contains(&j)) {
                    continue;
                }
                let v = |i: usize, j: usize| first + id(i, j) as u32;
                quad([v(i, j), v(i + 1, j), v(i + 1, j + 1), v(i, j + 1)]);
            }
        }
        for (h, o) in holes.iter().zip(&open) {
            let ring = around(o);
            let ids: Vec<u32> = ring.iter().map(|(i, j)| first + id(*i, *j) as u32).collect();
            let turn = start(&flat, &ring, &id, h.c);
            let many = ring.len();
            let edge: Vec<u32> = (0..many)
                .map(|k| {
                    let a = turn + TAU * k as f64 / many as f64;
                    let p = on(h.c, [a.cos(), a.sin()], h.r + r);
                    let v = g.vert(put(p, up * t), p, isl);
                    g.n.push(way([0.0, 0.0], up));
                    v
                })
                .collect();
            for k in 0..many {
                let e = (k + 1) % many;
                let q = [ids[k], ids[e], edge[e], edge[k]];
                g.quad(if up > 0.0 { q } else { [q[3], q[2], q[1], q[0]] }, m);
            }
        }
        isl += 1;
    }
    // The edge, side by side.
    let sides = [
        (low, &us, false, true),
        (right, &vs, false, false),
        (high, &us, true, false),
        (left, &vs, true, true),
    ];
    for (w, stops, turned, first) in sides {
        let mut l: Vec<(P, P)> =
            stops.iter().map(|s| w.at(if first { s.a } else { s.b })).collect();
        if turned {
            l.reverse();
        }
        band(&mut g, &l, &roll, isl, m, &put, &way);
        isl += 1;
    }
    for (h, o) in holes.iter().zip(&open) {
        let ring = around(o);
        let turn = start(&flat, &ring, &id, h.c);
        let many = ring.len();
        // Clockwise: the plate lies on its left.
        let l: Vec<(P, P)> = (0..=many)
            .map(|k| {
                let a = turn - TAU * k as f64 / many as f64;
                let d = [a.cos(), a.sin()];
                (on(h.c, d, h.r), [-d[0], -d[1]])
            })
            .collect();
        band(&mut g, &l, &roll, isl, m, &put, &way);
        isl += 1;
    }
    Ok(if matches!(s.v, Side::S | Side::T) { over(g) } else { g })
}

/// The lines round what a hole takes out, anticlockwise.
fn around(o: &[usize; 4]) -> Vec<(usize, usize)> {
    let [a, b, c, d] = *o;
    let mut l: Vec<(usize, usize)> = (a..b).map(|i| (i, c)).collect();
    l.extend((c..d).map(|j| (b, j)));
    l.extend((a + 1..=b).rev().map(|i| (i, d)));
    l.extend((c + 1..=d).rev().map(|j| (a, j)));
    l
}

/// The angle a hole's first point stands at, so that the ring round it does
/// not twist.
fn start(flat: &[P], ring: &[(usize, usize)], id: &dyn Fn(usize, usize) -> usize, c: P) -> f64 {
    let n = ring.len() as f64;
    let (mut x, mut y) = (0.0, 0.0);
    for (k, (i, j)) in ring.iter().enumerate() {
        let d = sub(flat[id(*i, *j)], c);
        let a = d[1].atan2(d[0]) - TAU * k as f64 / n;
        x += a.cos();
        y += a.sin();
    }
    y.atan2(x)
}

/// A strip over an edge: `l` places and the way out of the plate at each.
fn band(
    g: &mut Geo,
    l: &[(P, P)],
    roll: &[(f64, f64, f64, f64)],
    isl: u32,
    m: Mat,
    put: &dyn Fn(P, f64) -> V,
    way: &dyn Fn(P, f64) -> V,
) {
    let first = g.p.len() as u32;
    let mut along = 0.0;
    for (k, (p, n)) in l.iter().enumerate() {
        if k > 0 {
            along += len(sub(*p, l[k - 1].0));
        }
        let (mut down, mut last) = (0.0, V::default());
        for (j, (less, high, out, up)) in roll.iter().enumerate() {
            let q = put(on(*p, *n, -less), *high);
            if j > 0 {
                down += (q - last).len();
            }
            last = q;
            g.vert(q, [along, down], isl);
            g.n.push(way([n[0] * out, n[1] * out], *up));
        }
    }
    let rows = roll.len() as u32;
    for k in 0..l.len() as u32 - 1 {
        for j in 0..rows - 1 {
            let (a, b) = (first + k * rows + j, first + (k + 1) * rows + j);
            g.quad([a, a + 1, b + 1, b], m);
        }
    }
}

/// The same quads the other way round; the way each point looks stays.
fn over(mut g: Geo) -> Geo {
    g.q.iter_mut().for_each(|q| q.reverse());
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape<'a>(p: &'a [Vec<f64>], v: Side, holes: &'a [Vec<f64>]) -> SlabShape<'a> {
        SlabShape { p, v, at: 0.5, thick: 0.02, r: 0.003, quad: 0.08, corners: &[], holes }
    }

    fn whole(g: &Geo) -> f64 {
        // Every edge has a quad on both sides, and the faces look out.
        let key = |i: u32| {
            let p = g.p[i as usize];
            [p.x, p.y, p.z].map(|c| (c * 1e6).round() as i64)
        };
        let mut edges = std::collections::HashMap::new();
        let mut volume = 0.0;
        for q in &g.q {
            for k in 0..4 {
                let (a, b) = (key(q[k]), key(q[(k + 1) % 4]));
                *edges.entry((a, b)).or_insert(0) += 1;
                *edges.entry((b, a)).or_insert(0) -= 1;
            }
            let c = q.iter().fold(V::default(), |a, i| a + g.p[*i as usize]) * 0.25;
            volume += c.dot(g.face_normal(*q)) / 6.0;
            let n = q.iter().fold(V::default(), |a, i| a + g.n[*i as usize]);
            assert!(g.face_normal(*q).dot(n) > 0.0, "a face looks the other way than its normal");
        }
        assert!(edges.values().all(|n| *n == 0), "it is not closed");
        volume
    }

    #[test]
    fn a_plate_with_holes_is_whole() {
        let p: Vec<Vec<f64>> = vec![
            vec![0.0, 0.0, 0.05],
            vec![1.0, 0.0],
            vec![1.2, 0.4, 0.1],
            vec![1.0, 0.7, 0.02],
            vec![0.0, 0.6],
        ];
        for v in [Side::S, Side::T, Side::F] {
            let plain = whole(&slab(&shape(&p, v, &[]), Mat::Steel).unwrap());
            let holes = vec![vec![0.3, 0.3, 0.08], vec![0.7, 0.35, 0.05]];
            let cut = whole(&slab(&shape(&p, v, &holes), Mat::Steel).unwrap());
            let gone = std::f64::consts::PI * (0.08f64.powi(2) + 0.05f64.powi(2)) * 0.02;
            assert!((plain - 0.02 * 0.71).abs() < 6e-4, "{plain}");
            assert!((plain - cut - gone).abs() < gone * 0.06, "{plain} {cut} {gone}");
        }
    }

    #[test]
    fn a_boom_and_a_gusset_are_whole() {
        let boom: Vec<Vec<f64>> = vec![
            vec![0.0, 0.0],
            vec![2.0, 1.2, 0.6],
            vec![4.0, 1.0],
            vec![4.0, 1.4],
            vec![1.9, 1.9, 0.8],
            vec![-0.1, 0.4],
        ];
        whole(&slab(&shape(&boom, Side::S, &[]), Mat::Steel).unwrap());
        let gusset: Vec<Vec<f64>> = vec![vec![0.0, 0.0], vec![0.3, 0.0], vec![0.0, 0.3]];
        whole(&slab(&shape(&gusset, Side::S, &[]), Mat::Steel).unwrap());
    }
}
