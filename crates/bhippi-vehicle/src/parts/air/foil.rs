//! Wings, fins and tailplanes: real aerofoils from station to station, their
//! flaps, ailerons and slats cut out as pieces of their own.

use crate::air::{Foil, Surf};
use crate::math::*;
use crate::mats::Mat;
use crate::mesh::*;
use crate::parts::trim::{mat, outward};
use crate::shop::Shop;

/// NACA's modified four-digit series: half the thickness at `x` for a
/// thickness of 1, the thickest place at `m`, the nose `i` (6 is normal).
fn modified(m: f64, i: f64, x: f64) -> f64 {
    let (a0, d0) = (0.296_904 * i / 6.0, 0.002);
    let d1 = through(&[(0.2, 0.2), (0.3, 0.234), (0.4, 0.315), (0.5, 0.465), (0.6, 0.7)], m);
    let k = 1.0 - m;
    if x > m {
        let d2 = (0.294 - 2.0 * k * d1) / (k * k);
        let d3 = (-0.196 + k * d1) / (k * k * k);
        let u = 1.0 - x;
        return 5.0 * (d0 + d1 * u + d2 * u * u + d3 * u * u * u);
    }
    let r = 0.2 * k * k / (0.588 - 2.0 * d1 * k);
    let a1 = 0.3 / m - 15.0 / 8.0 * a0 / m.sqrt() - m / (10.0 * r);
    let a2 = -0.3 / (m * m) + 5.0 / 4.0 * a0 / m.powf(1.5) + 1.0 / (5.0 * r);
    let a3 = 0.1 / (m * m * m) - 0.375 * a0 / m.powf(2.5) - 1.0 / (10.0 * r * m);
    5.0 * (a0 * x.sqrt() + a1 * x + a2 * x * x + a3 * x * x * x)
}

/// Half the thickness at `x` of the chord, for a thickness of 1.
pub(crate) fn half(kind: &str, x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    match kind {
        "thin" => modified(0.42, 3.4, x),
        "super" => modified(0.40, 7.4, x),
        "flat" => {
            // A plate: a round nose, a taper behind.
            let nose = if x < 0.05 { (1.0 - (1.0 - x / 0.05).powi(2)).max(0.0).sqrt() } else { 1.0 };
            let tail = if x > 0.72 { mix(1.0, 0.10, (x - 0.72) / 0.28) } else { 1.0 };
            0.5 * nose * tail
        }
        "round" => (x * (1.0 - x)).max(0.0).sqrt(),
        _ => modified(0.30, 6.0, x),
    }
}

/// The camber line at `x`, for this much camber (shares of the chord).
fn bend(kind: &str, c: f64, x: f64) -> f64 {
    let p = if kind == "super" { 0.62 } else { 0.40 };
    if x < p {
        c / (p * p) * (2.0 * p * x - x * x)
    } else {
        c / ((1.0 - p) * (1.0 - p)) * (1.0 - 2.0 * p + 2.0 * p * x - x * x)
    }
}

/// One section of a foil.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Rib {
    /// Its leading edge.
    pub at: V,
    pub chord: f64,
    pub thick: f64,
    pub twist: f64,
    pub camber: f64,
    /// Out of its upper side, and the way out along the span.
    pub up: V,
    pub along: V,
}

impl Rib {
    fn axes(&self) -> (V, V) {
        let (s, c) = self.twist.to_radians().sin_cos();
        (-Z * c - self.up * s, self.up * c - Z * s)
    }
    /// A place `x` of the chord behind the leading edge, `h` over the chord.
    fn put(&self, x: f64, h: f64) -> V {
        let (back, up) = self.axes();
        self.at + back * (x * self.chord) + up * h
    }
}

pub(crate) struct Shape {
    s: Vec<Rib>,
    /// Shares of the span.
    way: Vec<f64>,
    pub length: f64,
    smooth: bool,
    kind: String,
}

impl Shape {
    pub fn new(f: &Foil) -> Result<Shape, String> {
        if f.s.len() < 2 || f.s.iter().any(|s| s.len() < 5) {
            return Err(
                "it needs two stations or more of x, y, z, chord, thickness (twist, camber)".into()
            );
        }
        let camber = match f.shape.as_str() {
            "naca" => 0.020,
            "lift" => 0.042,
            "super" => 0.014,
            "thin" => 0.006,
            _ => 0.0,
        };
        let get = |s: &Vec<f64>, k: usize, or: f64| s.get(k).copied().unwrap_or(or);
        let mut s: Vec<Rib> =
            f.s.iter()
                .map(|a| Rib {
                    at: v(a[0], a[1], a[2]),
                    chord: a[3].max(0.004),
                    thick: a[4],
                    twist: get(a, 5, 0.0),
                    camber: get(a, 6, camber),
                    ..Rib::default()
                })
                .collect();
        let n = s.len();
        let flat = |a: V, b: V| v(b.x - a.x, b.y - a.y, 0.0);
        let mut way = vec![0.0];
        for i in 1..n {
            way.push(way[i - 1] + flat(s[i - 1].at, s[i].at).len().max(1e-6));
        }
        for i in 0..n {
            let before = if i > 0 { flat(s[i - 1].at, s[i].at).unit() } else { V::default() };
            let after = if i + 1 < n { flat(s[i].at, s[i + 1].at).unit() } else { V::default() };
            let t = (before + after).unit();
            s[i].along = t;
            s[i].up = v(-t.y, t.x, 0.0);
        }
        let length = way[n - 1];
        way.iter_mut().for_each(|w| *w /= length);
        Ok(Shape { s, way, length, smooth: f.smooth, kind: f.shape.clone() })
    }

    /// The section at a share of the span.
    pub fn rib(&self, t: f64) -> Rib {
        let t = t.clamp(0.0, 1.0);
        let n = self.s.len();
        let i = self.way.partition_point(|w| *w <= t).clamp(1, n - 1);
        let (a, b) = (&self.s[i - 1], &self.s[i]);
        let u = (t - self.way[i - 1]) / (self.way[i] - self.way[i - 1]);
        let get = |f: &dyn Fn(&Rib) -> f64| -> f64 {
            if self.smooth {
                let stops: Vec<(f64, f64)> =
                    self.way.iter().zip(&self.s).map(|(w, r)| (*w, f(r))).collect();
                through(&stops, t)
            } else {
                mix(f(a), f(b), u)
            }
        };
        Rib {
            at: v(get(&|r| r.at.x), get(&|r| r.at.y), get(&|r| r.at.z)),
            chord: get(&|r| r.chord),
            thick: get(&|r| r.thick),
            twist: get(&|r| r.twist),
            camber: get(&|r| r.camber),
            up: a.up.lerp(b.up, u).unit(),
            along: a.along.lerp(b.along, u).unit(),
        }
    }

    /// Height over the chord of its upper or lower side, in metres.
    fn high(&self, r: &Rib, x: f64, top: bool) -> f64 {
        let h = half(&self.kind, x) * r.thick;
        (bend(&self.kind, r.camber, x) + if top { h } else { -h }) * r.chord
    }

    /// A place on its upper or lower side, `sink` metres under the skin.
    pub fn at(&self, t: f64, x: f64, top: bool, sink: f64) -> V {
        let r = self.rib(t);
        let h = self.high(&r, x, top);
        r.put(x, if top { h - sink } else { h + sink })
    }
    /// The way out of the skin there.
    pub fn out(&self, t: f64, x: f64, top: bool) -> V {
        let e = 0.004;
        let a = self.at(t, (x + e).min(1.0), top, 0.0) - self.at(t, (x - e).max(0.0), top, 0.0);
        let b = self.at((t + e).min(1.0), x, top, 0.0) - self.at((t - e).max(0.0), x, top, 0.0);
        let n = a.cross(b).unit();
        let up = self.rib(t).up;
        let up = if top { up } else { -up };
        if n.dot(up) < 0.0 { -n } else { n }
    }
}

/// Where a surface is cut off at a share of the span.
fn cut(s: &Surf, t: f64) -> f64 {
    mix(s.c[0], s.c[1], ((t - s.a[0]) / (s.a[1] - s.a[0]).max(1e-9)).clamp(0.0, 1.0))
}

/// Both ends of a surface's hinge.
pub(crate) fn hinge(shape: &Shape, s: &Surf) -> (V, V) {
    let end = |t: f64| {
        let (r, c) = (shape.rib(t), cut(s, t));
        r.put(c, (bend(&shape.kind, r.camber, c) - s.low) * r.chord)
    };
    (end(s.a[0]), end(s.a[1]))
}

/// A place in a section: how far along the chord, on which side.
#[derive(Clone, Copy)]
enum Stop {
    /// A share of the way from the front cut to the rear cut.
    Skin { u: f64, top: bool },
    /// A place of a panel line: share of the chord, metres beside it, depth.
    Line { x: f64, beside: f64, sink: f64, top: bool },
    /// Round the front or the rear cut: an angle from the upper side down.
    Nose { a: f64 },
    Cove { a: f64 },
}

struct Piece<'a> {
    shape: &'a Shape,
    lead: Option<&'a Surf>,
    trail: Option<&'a Surf>,
    ring: Vec<Stop>,
    /// How many of them are mirrored above and below: caps join those.
    pairs: usize,
}

const NOSE: usize = 6;
/// No line runs along the very edge in front: two beside it, so that a cut
/// through a wing has as many places above as below.
const EDGE: f64 = 0.0008;

impl<'a> Piece<'a> {
    fn new(
        shape: &'a Shape,
        lead: Option<&'a Surf>,
        trail: Option<&'a Surf>,
        spars: &[f64],
        line: f64,
        at: f64,
        fine: usize,
    ) -> Piece<'a> {
        let (l, c) = (lead.map_or(0.0, |s| cut(s, at)), trail.map_or(1.0, |s| cut(s, at)));
        let mut one: Vec<(f64, [f64; 3])> = Vec::new();
        for k in 0..=fine {
            let s = k as f64 / fine as f64;
            // Closer together at the nose.
            let u = if lead.is_none() {
                (1.0 - (s * std::f64::consts::FRAC_PI_2).cos()).max(EDGE)
            } else {
                s
            };
            one.push((u, [-1.0, 0.0, 0.0]));
        }
        for s in spars.iter().filter(|s| **s > l + 0.03 && **s < c - 0.03) {
            let u = (s - l) / (c - l);
            one.retain(|o| o.1[0] >= 0.0 || (o.0 - u).abs() > 0.018 || o.0 <= 0.0 || o.0 >= 1.0);
            for (k, sink) in [(-1.0, 0.0), (0.0, 0.9), (1.0, 0.0)] {
                one.push((u + k * 1e-4, [*s, k * line / 2.0, sink * line]));
            }
        }
        one.sort_by(|a, b| a.0.total_cmp(&b.0));
        let stop = |o: &(f64, [f64; 3]), top: bool| {
            if o.1[0] < 0.0 {
                Stop::Skin { u: o.0, top }
            } else {
                Stop::Line { x: o.1[0], beside: o.1[1], sink: o.1[2], top }
            }
        };
        let mut ring: Vec<Stop> = one.iter().rev().map(|o| stop(o, true)).collect();
        if lead.is_some() {
            for k in 1..=NOSE {
                ring.push(Stop::Nose { a: 180.0 * k as f64 / (NOSE + 1) as f64 });
            }
        }
        ring.extend(one.iter().map(|o| stop(o, false)));
        let pairs = ring.len();
        if trail.is_some() {
            for k in 1..=NOSE {
                ring.push(Stop::Cove { a: 180.0 - 180.0 * k as f64 / (NOSE + 1) as f64 });
            }
        }
        Piece { shape, lead, trail, ring, pairs }
    }

    fn place(&self, s: Stop, t: f64, sink: f64) -> V {
        let r = self.shape.rib(t);
        let l = self.lead.map_or(0.0, |s| cut(s, t));
        let c = self.trail.map_or(1.0, |s| cut(s, t));
        let round = |x: f64, a: f64, far: f64| {
            // Bulges to the front.
            let (hi, lo) = (self.shape.high(&r, x, true), self.shape.high(&r, x, false));
            let (mid, h) = ((hi + lo) / 2.0, (hi - lo) / 2.0);
            let (s, c) = a.to_radians().sin_cos();
            r.put(x - s * h * far / r.chord, mid + h * c)
        };
        match s {
            Stop::Skin { u, top } => {
                let x = mix(l, c, u);
                let h = self.shape.high(&r, x, top);
                r.put(x, if top { h - sink } else { h + sink })
            }
            Stop::Line { x, beside, sink: own, top } => {
                let x = x + beside / r.chord;
                let h = self.shape.high(&r, x, top);
                let sink = sink.max(own);
                r.put(x, if top { h - sink } else { h + sink })
            }
            Stop::Nose { a } => round(l, a, 0.9),
            Stop::Cove { a } => round(c, a, 0.62),
        }
    }

    /// Joins the upper and the lower side at one end.
    fn cap(&self, ring: &[V], along: V, m: Mat) -> Geo {
        let n = self.pairs;
        ladder(&ring[..n], m).facing(along)
    }
}

/// Fills a flat ring whose points run there above and back below.
pub(super) fn ladder(ring: &[V], m: Mat) -> Geo {
    let n = ring.len();
    let mut g = Geo::default();
    let (o, u) = (ring[0], (ring[n / 2] - ring[0]).unit());
    let ids: Vec<u32> = (ring.iter())
        .map(|p| {
            let d = *p - o;
            let along = d.dot(u);
            g.vert(*p, [along, (d - u * along).len()], 0)
        })
        .collect();
    for i in 0..n / 2 {
        let (j, k) = (n - 1 - i, n.saturating_sub(2 + i));
        if i + 1 >= j {
            break;
        }
        if i + 1 == k {
            g.quad([ids[j], ids[i], ids[i + 1], ids[i + 1]], m);
        } else {
            g.quad([ids[j], ids[i], ids[i + 1], ids[k]], m);
        }
    }
    g
}

/// Places along the span: share, metres beside it, depth.
fn spans(shape: &Shape, a: f64, b: f64, q: f64, ribs: &[f64], line: f64) -> Vec<(f64, f64, f64)> {
    let mut keys = vec![a, b];
    keys.extend(shape.way.iter().copied().filter(|w| *w > a + 1e-4 && *w < b - 1e-4));
    keys.sort_by(f64::total_cmp);
    let mut out: Vec<(f64, f64, f64)> = Vec::new();
    for w in keys.windows(2) {
        let n = (((w[1] - w[0]) * shape.length / q).ceil() as usize).max(1);
        for k in 0..n {
            out.push((mix(w[0], w[1], k as f64 / n as f64), 0.0, 0.0));
        }
    }
    out.push((b, 0.0, 0.0));
    let gap = 2.5 * line / shape.length;
    for r in ribs.iter().filter(|r| **r > a + gap && **r < b - gap) {
        out.retain(|o| (o.0 - r).abs() > gap * 2.0 || o.0 == a || o.0 == b);
        for (k, sink) in [(-1.0, 0.0), (0.0, 0.9), (1.0, 0.0)] {
            out.push((r + k * line / 2.0 / shape.length, 0.0, sink * line));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// The part of a wing that stands still.
pub(crate) fn foil(shop: &Shop, f: &Foil) -> Result<Geo, String> {
    let shape = &Shape::new(f)?;
    let m = mat(&f.m)?;
    let under = f.m2.as_deref().map_or(Ok(m), mat)?;
    let edge = f.edge.as_ref().map(|(w, n)| mat(n).map(|m| (*w, m))).transpose()?;
    let mut keys = vec![0.0, 1.0];
    keys.extend(f.surf.iter().flat_map(|s| s.a));
    keys.sort_by(f64::total_cmp);
    keys.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
    let has = |t: f64, lead: bool| {
        f.surf.iter().find(|s| s.lead == lead && s.a[0] - 1e-4 < t && t < s.a[1] + 1e-4)
    };
    let same = |a: Option<&Surf>, b: Option<&Surf>| a.map(|s| s.c) == b.map(|s| s.c);
    let mut g = Geo::default();
    for (k, w) in keys.windows(2).enumerate() {
        let (a, b) = (w[0], w[1]);
        let mid = (a + b) / 2.0;
        let (lead, trail) = (has(mid, true), has(mid, false));
        let piece = Piece::new(shape, lead, trail, &f.spars, f.line, mid, 14);
        let mut rings: Vec<Vec<V>> = Vec::new();
        let steps = spans(shape, a, b, f.q, &f.ribs, f.line);
        let mut dark: Vec<bool> = Vec::new();
        for (i, (t, _, sink)) in steps.iter().enumerate() {
            rings.push(piece.ring.iter().map(|s| piece.place(*s, *t, *sink)).collect());
            if i > 0 {
                dark.push(*sink > 0.0 || steps[i - 1].2 > 0.0);
            }
        }
        let last = b > 1.0 - 1e-6;
        if last && f.tip != "square" {
            // It is rounded off, or drawn out to an edge.
            let end = shape.rib(1.0);
            let far = end.thick * end.chord * if f.tip == "sharp" { 1.6 } else { 0.5 };
            let ring = rings[rings.len() - 1].clone();
            for k in 1..=4 {
                let a = f64::from(k) / 4.0 * std::f64::consts::FRAC_PI_2;
                let (s, c) = a.sin_cos();
                let next = ring
                    .iter()
                    .map(|p| {
                        let d = *p - end.at;
                        let (back, up) = end.axes();
                        let (x, h) = (d.dot(back) / end.chord, d.dot(up));
                        let middle = bend(&shape.kind, end.camber, x) * end.chord;
                        let x = mix(x, 0.45, (1.0 - c) * 0.07);
                        end.put(x, middle + (h - middle) * c) + end.along * (far * s)
                    })
                    .collect();
                rings.push(next);
                dark.push(false);
            }
        }
        let n = piece.ring.len();
        let mut skin = grid(n, rings.len() - 1, m, |i, j| rings[j][i % n]);
        let at = |s: &Stop| match s {
            Stop::Skin { u, top } => {
                let l = lead.map_or(0.0, |s| cut(s, mid));
                let c = trail.map_or(1.0, |s| cut(s, mid));
                (mix(l, c, *u), *top, 0.0)
            }
            Stop::Line { x, top, sink, .. } => (*x, *top, *sink),
            Stop::Nose { .. } => (0.0, false, -1.0),
            Stop::Cove { .. } => (1.0, false, -1.0),
        };
        for j in 0..rings.len() - 1 {
            for i in 0..n {
                let (p, q) = (at(&piece.ring[i]), at(&piece.ring[(i + 1) % n]));
                let cove = p.2 < 0.0 || q.2 < 0.0;
                let low = !p.1 || !q.1;
                skin.m[j * n + i] = if dark[j] || (p.2 > 0.0 || q.2 > 0.0) && !cove {
                    Mat::Dark
                } else if cove {
                    Mat::Tone1
                } else if let Some((w, m)) = edge.filter(|e| p.0.max(q.0) <= e.0 + 0.012) {
                    let _ = w;
                    m
                } else if low {
                    under
                } else {
                    m
                };
            }
        }
        g.add(skin);
        let along = shape.rib(b).along;
        // Faces where it is cut otherwise from here on.
        let other = |t: f64| !same(has(t, true), lead) || !same(has(t, false), trail);
        let (first, end) = (k == 0, k + 2 == keys.len());
        if first || other(a - 1e-3) {
            g.add(piece.cap(&rings[0], -along, m));
        }
        if (end && f.tip == "square") || (!end && other(b + 1e-3)) {
            g.add(piece.cap(&rings[rings.len() - 1], along, m));
        }
    }
    if let Some(on) = f.root.as_deref().filter(|_| f.fillet > 0.0) {
        g.add(fillet(shop, f, shape, on, m, under)?);
    }
    for t in &f.tracks {
        g.add(track(shape, *t, under));
    }
    for k in &f.marks {
        let top = k[4] >= 0.0;
        let n = 16;
        let (a, b) = ([k[0], k[1]], [k[2], k[3]]);
        let at = |i: usize| {
            let s = i as f64 / n as f64;
            (mix(a[0], b[0], s), mix(a[1], b[1], s))
        };
        let line = grid(n, 1, Mat::Dark, |i, j| {
            let (t, x) = at(i);
            let (p, q) = (at(i.saturating_sub(1)), at((i + 1).min(n)));
            let way = (shape.at(q.0, q.1, top, 0.0) - shape.at(p.0, p.1, top, 0.0)).unit();
            let out = shape.out(t, x, top);
            let side = out.cross(way).unit();
            shape.at(t, x, top, -0.0007) + side * ((j as f64 - 0.5) * f.line * 1.5)
        });
        let up = shape.out((a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0, top);
        g.add(line.facing(up));
    }
    let mut g = g.shaded(38.0);
    if f.nav {
        g.add(tip_light(shape));
    }
    g.add(wicks(f, shape, &|t| has(t, false).is_none()));
    Ok(g)
}

/// The wires on a trailing edge that let static electricity off, where
/// `here` says so: those on a surface that moves belong to it.
fn wicks(f: &Foil, shape: &Shape, here: &dyn Fn(f64) -> bool) -> Geo {
    let mut g = Geo::default();
    let Some((n, from)) = f.wicks else { return g };
    for k in 0..n {
        let t = mix(from, 0.985, k as f64 / (n.max(2) - 1) as f64);
        if !here(t) {
            continue;
        }
        let r = shape.rib(t);
        let p = shape.at(t, 0.995, true, 0.0);
        let (back, _) = r.axes();
        let end = p + back * (0.05 + 0.03 * r.chord.min(3.0)) + r.along * 0.01;
        g.add(tube(&[p, end], 0.0016 + 0.0004 * r.chord.min(3.0), 5, Mat::Dark).shaded(60.0));
    }
    g
}

/// One of its moving surfaces, as it stands closed.
pub(crate) fn flap(f: &Foil, k: usize) -> Result<Geo, String> {
    let shape = &Shape::new(f)?;
    let s = f.surf.get(k).ok_or("there is no such surface")?;
    let m = mat(s.m.as_deref().unwrap_or(&f.m))?;
    let under = match (&s.m, &f.m2) {
        (None, Some(u)) => mat(u)?,
        _ => m,
    };
    // Room at both ends and at the hinge.
    let gap = s.gap / shape.length;
    let (a, b) = (s.a[0] + gap, (s.a[1] - gap).min(if s.a[1] > 0.999 { 1.0 } else { 2.0 }));
    let fine = 8;
    let mut ring: Vec<(f64, bool, f64)> = Vec::new();
    if s.lead {
        // From its rear edge over the nose to the rear edge below.
        let u = |i: usize| (i as f64 / fine as f64).max(0.08);
        ring.extend((0..=fine).rev().map(|i| (u(i), true, 0.0)));
        ring.extend((0..=fine).map(|i| (u(i), false, 0.0)));
    } else {
        for i in 0..=fine {
            ring.push((1.0 - i as f64 / fine as f64, true, 0.0));
        }
        for i in 1..=NOSE {
            ring.push((0.0, true, 180.0 * i as f64 / (NOSE + 1) as f64));
        }
        for i in 0..=fine {
            ring.push((i as f64 / fine as f64, false, 0.0));
        }
    }
    let pairs = ring.len();
    if s.lead {
        for i in 1..=NOSE {
            ring.push((-1.0, true, 180.0 - 180.0 * i as f64 / (NOSE + 1) as f64));
        }
    }
    let place = |e: (f64, bool, f64), t: f64| -> V {
        let r = shape.rib(t);
        let c = cut(s, t);
        let edge = if s.lead { c - s.gap / r.chord } else { c + s.gap * 0.6 / r.chord };
        let round = |far: f64| {
            let (hi, lo) = (shape.high(&r, edge, true), shape.high(&r, edge, false));
            let (mid, h) = ((hi + lo) / 2.0, (hi - lo) / 2.0);
            let (s, c) = e.2.to_radians().sin_cos();
            r.put(edge - s * h * far / r.chord, mid + h * c * 0.97)
        };
        if e.2 != 0.0 {
            return round(if s.lead { 0.9 } else { 0.55 });
        }
        let x = if s.lead {
            let u = e.0;
            edge * (1.0 - (u * std::f64::consts::FRAC_PI_2).cos()) / 1.0
        } else {
            mix(edge, 1.0, e.0)
        };
        r.put(x, shape.high(&r, x, e.1))
    };
    let steps = spans(shape, a, b, f.q, &[], f.line);
    let mut rings: Vec<Vec<V>> =
        steps.iter().map(|(t, _, _)| ring.iter().map(|e| place(*e, *t)).collect()).collect();
    let n = ring.len();
    let mut skin = grid(n, rings.len() - 1, m, |i, j| rings[j][i % n]);
    for j in 0..rings.len() - 1 {
        for i in 0..n {
            let (p, q) = (ring[i], ring[(i + 1) % n]);
            if !p.1 || !q.1 {
                skin.m[j * n + i] = under;
            }
        }
    }
    let mut g = skin;
    let along = shape.rib((a + b) / 2.0).along;
    let end = rings.pop().unwrap_or_default();
    g.add(ladder(&rings[0][..pairs], m).facing(-along));
    g.add(ladder(&end[..pairs], m).facing(along));
    let mut g = g.shaded(38.0);
    if !s.lead {
        g.add(wicks(f, shape, &|t| t > s.a[0] - 1e-4 && t < s.a[1] + 1e-4));
    }
    Ok(g)
}

/// A soft edge between a wing and what it stands on.
fn fillet(shop: &Shop, f: &Foil, shape: &Shape, on: &str, m: Mat, under: Mat) -> Result<Geo, String> {
    let body = shop.master(Some(on))?;
    let lead = f.surf.iter().find(|s| s.lead && s.a[0] < 0.02);
    let trail = f.surf.iter().find(|s| !s.lead && s.a[0] < 0.02);
    let (l, c) = (lead.map_or(0.0, |s| s.c[0] + 0.01), trail.map_or(1.0, |s| s.c[0] - 0.01));
    let n = 22;
    let mut stops: Vec<(f64, bool)> = Vec::new();
    let x = |k: usize| mix(l, c, 1.0 - (k as f64 / n as f64 * std::f64::consts::FRAC_PI_2).cos());
    stops.extend((0..=n).rev().map(|k| (x(k), true)));
    stops.extend((1..=n).map(|k| (x(k), false)));
    let far = |p: V| {
        let (q, k) = body.snap(p);
        (p - q).dot(k)
    };
    let mut rows: Vec<[V; 5]> = Vec::new();
    for (x, top) in &stops {
        let at = |t: f64| shape.at(t, *x, *top, 0.0);
        // Where the span line leaves the body.
        let reach = (1.2 / shape.length).min(0.9);
        let steps = 48;
        let mut found = None;
        let mut last = far(at(0.0));
        for k in 1..=steps {
            let t = reach * f64::from(k) / f64::from(steps);
            let now = far(at(t));
            if last < 0.0 && now >= 0.0 {
                let (mut lo, mut hi) = (t - reach / f64::from(steps), t);
                for _ in 0..18 {
                    let mid = (lo + hi) / 2.0;
                    if far(at(mid)) < 0.0 { lo = mid } else { hi = mid }
                }
                found = Some((lo + hi) / 2.0);
            }
            last = now;
        }
        let Some(t) = found else {
            if rows.is_empty() {
                continue;
            }
            break;
        };
        let corner = at(t);
        let nb = body.snap(corner).1;
        let nw = shape.out(t, *x, *top);
        // Smaller where the wing ends in an edge.
        let r = f.fillet * smooth(0.0, 0.10, *x).max(0.45) * mix(1.0, 0.55, smooth(0.85, 1.0, *x));
        let along = (at((t + 0.01).min(1.0)) - corner).unit();
        let wing = at(t + r / shape.length / along.dot(shape.rib(t).along).abs().max(0.4));
        let up = (nw - nb * nw.dot(nb)).unit();
        let skin = body.snap(corner + up * r).0;
        let mut row = [V::default(); 5];
        for (k, p) in row.iter_mut().enumerate() {
            let s = k as f64 / 4.0;
            let q = wing.lerp(corner, s).lerp(corner.lerp(skin, s), s);
            *p = q + (nw + nb).unit() * 0.0006;
        }
        rows.push(row);
    }
    if rows.len() < 3 {
        return Ok(Geo::default());
    }
    let mut g = grid(rows.len() - 1, 4, m, |i, j| rows[i][j]);
    let half = rows.len() / 2;
    for j in 0..4 {
        for i in half..rows.len() - 1 {
            g.m[j * (rows.len() - 1) + i] = under;
        }
    }
    // Out of the corner, not into it.
    let mut sum = 0.0;
    for (i, q) in g.q.iter().enumerate() {
        let i = i % (rows.len() - 1);
        let (wing, corner, skin) = (rows[i][0], rows[i][2], rows[i][4]);
        sum += g.face_normal(*q).dot((wing + skin) * 0.5 - corner) * -1.0;
    }
    if sum > 0.0 {
        g = g.flipped();
    }
    Ok(g)
}

/// The fairing over a flap's track.
fn track(shape: &Shape, t: P3, m: Mat) -> Geo {
    let (long, high) = (t[1], t[2]);
    let r = shape.rib(t[0]);
    let start = shape.at(t[0], 0.50, false, 0.0);
    let (n, k) = (14, 14);
    let rings: Vec<Vec<V>> = (0..=n)
        .map(|j| {
            let s = j as f64 / n as f64;
            let fat = (s.powf(0.62) * (1.0 - s).powf(0.55) * 1.62).clamp(0.02, 1.0);
            let x = 0.50 + s * long / r.chord;
            let under = if x < 1.0 { shape.at(t[0], x, false, 0.0).y } else { f64::MAX };
            let y = (start.y - high * 0.10 - s * high * 0.20).min(under + high * 0.05);
            (0..k)
                .map(|i| {
                    let a = i as f64 / k as f64 * std::f64::consts::TAU;
                    v(
                        start.x + a.cos() * high * 0.36 * fat,
                        y + a.sin() * high * 0.62 * fat - high * 0.22 * fat,
                        start.z - s * long,
                    )
                })
                .collect()
        })
        .collect();
    outward(loft(&rings, [true, true], m))
}

/// The position light in the leading edge of the tip, and a strobe behind.
fn tip_light(shape: &Shape) -> Geo {
    let r = shape.rib(1.0);
    let size = (r.chord * 0.10).clamp(0.05, 0.22);
    let high = (r.thick * r.chord * 0.42).clamp(0.012, 0.05);
    let put = |g: Geo, x: f64, out: f64| {
        let (back, up) = r.axes();
        let o = r.at + back * (x * r.chord) + up * shape.high(&r, x, true) * 0.0 + r.along * out;
        let mid = bend(&shape.kind, r.camber, x) * r.chord;
        g.moved(|p| o + up * (mid + p.y) + r.along * p.x - back * p.z)
    };
    let mut g = Geo::default();
    let lens = blob([high * 1.8, high * 2.0, size], 2.0, 6, Mat::Lens).shaded(60.0);
    let bulb = blob([high * 1.1, high * 1.24, size * 0.68], 2.0, 4, Mat::NavRed).shaded(60.0);
    g.add(again(put(lens, 0.06, high * 0.15)));
    g.add(again(put(bulb, 0.06, high * 0.15)));
    let flash = blob([high * 0.9, high, size * 0.44], 2.0, 4, Mat::FlashWhite).shaded(60.0);
    g.add(again(put(flash, 0.55, high * 0.35)));
    g
}

/// Shades a mesh anew after it was turned over or bent.
fn again(mut g: Geo) -> Geo {
    g.n.clear();
    outward(g).shaded(60.0)
}

type P3 = [f64; 3];
