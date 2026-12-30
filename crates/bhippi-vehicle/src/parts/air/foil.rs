//! Wings, fins and tailplanes: real aerofoils from station to station, their
//! flaps, ailerons and slats cut out as pieces of their own.

use super::rod;
use crate::air::{Foil, Hatch, Stowed, Surf};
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
            let nose =
                if x < 0.05 { (1.0 - (1.0 - x / 0.05).powi(2)).max(0.0).sqrt() } else { 1.0 };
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
                "it needs two stations or more of x, y, z, chord, thickness (twist, camber)".into(),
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

/// A nose of glass: it stands still, and lamps are behind it.
pub(crate) fn clear(s: &Surf) -> bool {
    s.lead && matches!(s.m.as_deref(), Some("glass" | "lens" | "canopy"))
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
    Skin {
        u: f64,
        top: bool,
    },
    /// A place of a panel line: share of the chord, metres beside it, depth.
    Line {
        x: f64,
        beside: f64,
        sink: f64,
        top: bool,
    },
    /// Round the front or the rear cut: an angle from the upper side down.
    Nose {
        a: f64,
    },
    Cove {
        a: f64,
    },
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
        f: &Foil,
        at: f64,
        fine: usize,
    ) -> Piece<'a> {
        let line = f.line;
        let (l, c) = (lead.map_or(0.0, |s| cut(s, at)), trail.map_or(1.0, |s| cut(s, at)));
        // The same places of the chord in every piece, or slits would open
        // where two pieces meet. Closer together at the nose.
        let (l1, c1) =
            (lead.map_or(0.0, |s| s.c[0].max(s.c[1])), trail.map_or(1.0, |s| s.c[0].min(s.c[1])));
        let far = |k: f64| (1.0 - (k / fine as f64 * std::f64::consts::FRAC_PI_2).cos()).powf(1.3);
        let mut one: Vec<(f64, [f64; 3])> = Vec::new();
        for k in 1..fine {
            let k = k as f64;
            let (x, step) = (far(k), (far(k + 1.0) - far(k - 1.0)) * 0.2);
            if x > l1 + if lead.is_some() { step } else { 0.0 } && x < c1 - step {
                one.push((x, [x, 0.0, 0.0]));
            }
        }
        // The edges of openings lie on lines of their own.
        for x in f.lids.iter().flat_map(|h| h.c).filter(|x| *x > l + 0.01 && *x < c - 0.01) {
            one.retain(|o| (o.0 - x).abs() > 0.020 || o.0 < 0.008);
            one.push((x, [x, 0.0, 0.0]));
        }
        for s in f.spars.iter().filter(|s| **s > l + 0.03 && **s < c - 0.03) {
            let lid = |x: f64| f.lids.iter().any(|h| h.c.contains(&x));
            one.retain(|o| (o.0 - s).abs() > 0.018 || o.0 < 0.008 || lid(o.0));
            for (k, sink) in [(-1.0, 0.0), (0.0, 0.9), (1.0, 0.0)] {
                one.push((s + k * 1e-4, [*s, k * line / 2.0, sink * line]));
            }
        }
        // Its own ends: the nose, or where something else begins.
        one.push(if lead.is_none() { (EDGE, [EDGE, 0.0, 0.0]) } else { (0.0, [-1.0, 0.0, 0.0]) });
        one.push((1.0, [-1.0, 0.0, 0.0]));
        one.sort_by(|a, b| a.0.total_cmp(&b.0));
        let stop = |o: &(f64, [f64; 3]), top: bool| {
            if o.1[0] < 0.0 {
                Stop::Skin { u: o.0.round(), top }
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
            // Behind a glass nose is a hollow with the lamps.
            Stop::Nose { a } => round(l, a, if self.lead.is_some_and(clear) { -0.45 } else { 0.9 }),
            Stop::Cove { a } => round(c, a, 0.62),
        }
    }

    /// Joins the upper and the lower side at one end.
    fn cap(&self, ring: &[V], along: V, m: Mat) -> Geo {
        let n = self.pairs;
        ladder(&ring[..n], m).facing(along)
    }
}

impl Piece<'_> {
    /// How far along the chord one of its points lies on the smooth skin at a
    /// share of the span; on which side.
    fn on_skin(&self, s: &Stop, t: f64) -> Option<(f64, bool)> {
        match *s {
            Stop::Skin { u, top } => {
                let l = self.lead.map_or(0.0, |s| cut(s, t));
                let c = self.trail.map_or(1.0, |s| cut(s, t));
                Some((mix(l, c, u), top))
            }
            Stop::Line { x, beside, top, .. } => Some((x + beside / self.shape.rib(t).chord, top)),
            _ => None,
        }
    }

    /// Lays the points of a ring onto the line that this piece and its
    /// neighbour have in common there: no slit opens where one has points
    /// that the other one lacks.
    fn meet(&self, other: &Piece<'_>, t: f64, ring: &mut [V]) {
        let list = |p: &Piece<'_>| -> Vec<f64> {
            let mut x: Vec<f64> = p
                .ring
                .iter()
                .filter_map(|s| p.on_skin(s, t))
                .filter(|q| q.1)
                .map(|q| q.0)
                .collect();
            x.sort_by(f64::total_cmp);
            x
        };
        let (mine, its) = (list(self), list(other));
        let has = |all: &[f64], x: f64| all.iter().any(|q| (q - x).abs() < 1e-6);
        let common: Vec<f64> = mine.iter().copied().filter(|x| has(&its, *x)).collect();
        let (Some(lo), Some(hi)) = (common.first().copied(), common.last().copied()) else {
            return;
        };
        let (Some(a), Some(b)) = (mine.first(), its.first()) else { return };
        let front = if a <= b { &mine } else { &its };
        let (Some(a), Some(b)) = (mine.last(), its.last()) else { return };
        let rear = if a >= b { &mine } else { &its };
        let mut line: Vec<f64> = front.iter().copied().filter(|x| *x < lo - 1e-6).collect();
        line.extend(&common);
        line.extend(rear.iter().copied().filter(|x| *x > hi + 1e-6));
        for (s, p) in self.ring.iter().zip(ring.iter_mut()) {
            let Some((x, top)) = self.on_skin(s, t) else { continue };
            let k = line.partition_point(|q| *q < x - 1e-6);
            if k < line.len() && (line[k] - x).abs() < 1e-6 {
                continue;
            }
            if k == 0 || k == line.len() {
                continue;
            }
            let (x0, x1) = (line[k - 1], line[k]);
            let (a, b) = (self.shape.at(t, x0, top, 0.0), self.shape.at(t, x1, top, 0.0));
            *p = a.lerp(b, (x - x0) / (x1 - x0));
        }
    }
}

/// Shades the skin of a wing by its own shape instead of by its faces: it
/// runs on smoothly from piece to piece. `on` says which share of the span
/// and of the chord a point lies at, above or below; `None` leaves it alone.
fn shade(
    shape: &Shape,
    skin: Geo,
    on: &dyn Fn(usize) -> Option<(f64, f64, bool)>,
    smooth: &dyn Fn(usize) -> bool,
) -> Geo {
    let plain = skin.clone().shaded(38.0);
    let mut g = Geo::default();
    let mut known: std::collections::HashMap<(u32, bool), u32> = std::collections::HashMap::new();
    for (k, (old, new)) in skin.q.iter().zip(&plain.q).enumerate() {
        let mut corners = [0u32; 4];
        for i in 0..4 {
            let place = if smooth(k) { on(old[i] as usize) } else { None };
            let key = if place.is_some() { (old[i], true) } else { (new[i], false) };
            corners[i] = *known.entry(key).or_insert_with(|| {
                let from = new[i] as usize;
                g.p.push(plain.p[from]);
                g.n.push(place.map_or(plain.n[from], |(t, x, top)| shape.out(t, x, top)));
                g.uv.push(plain.uv[from]);
                g.isl.push(plain.isl[from]);
                g.p.len() as u32 - 1
            });
        }
        g.q.push(corners);
        g.m.push(plain.m[k]);
    }
    g
}

/// Fills a flat ring whose points run there above and back below.
pub(super) fn ladder(ring: &[V], m: Mat) -> Geo {
    let n = ring.len();
    let mut g = Geo::default();
    let (o, u) = (ring[0], (ring[n / 2] - ring[0]).unit());
    // Across: one way above, the other way below, or the picture folds over.
    let off = |p: &V| (*p - o) - u * (*p - o).dot(u);
    let side =
        ring.iter().map(off).fold(V::default(), |a, d| if d.len() > a.len() { d } else { a });
    let side = side.unit();
    let ids: Vec<u32> =
        ring.iter().map(|p| g.vert(*p, [(*p - o).dot(u), (*p - o).dot(side)], 0)).collect();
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
    keys.extend(f.lids.iter().flat_map(|l| l.a));
    keys.sort_by(f64::total_cmp);
    keys.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
    let has = |t: f64, lead: bool| {
        f.surf.iter().find(|s| s.lead == lead && s.a[0] - 1e-4 < t && t < s.a[1] + 1e-4)
    };
    let same = |a: Option<&Surf>, b: Option<&Surf>| a.map(|s| s.c) == b.map(|s| s.c);
    let mut g = Geo::default();
    let mut skins = Geo::default();
    // Round noses of large wings need more steps.
    let widest = f.s.iter().map(|s| s[3]).fold(0.0, f64::max);
    let fine = 14 + (((widest - 2.5) * 1.1).clamp(0.0, 8.0) as usize);
    let pieces: Vec<Piece<'_>> = (keys.windows(2))
        .map(|w| {
            let mid = (w[0] + w[1]) / 2.0;
            Piece::new(shape, has(mid, true), has(mid, false), f, mid, fine)
        })
        .collect();
    for (k, w) in keys.windows(2).enumerate() {
        let (a, b) = (w[0], w[1]);
        let mid = (a + b) / 2.0;
        let (lead, trail) = (has(mid, true), has(mid, false));
        let piece = &pieces[k];
        let mut rings: Vec<Vec<V>> = Vec::new();
        let steps = spans(shape, a, b, f.q, &f.ribs, f.line);
        let mut dark: Vec<bool> = Vec::new();
        for (i, (t, _, sink)) in steps.iter().enumerate() {
            rings.push(piece.ring.iter().map(|s| piece.place(*s, *t, *sink)).collect());
            if i > 0 {
                dark.push(*sink > 0.0 || steps[i - 1].2 > 0.0);
            }
        }
        if k > 0 {
            piece.meet(&pieces[k - 1], a, &mut rings[0]);
        }
        if let (Some(next), Some(ring)) = (pieces.get(k + 1), rings.last_mut()) {
            piece.meet(next, b, ring);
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
                } else if cove && lead.is_some_and(clear) {
                    Mat::Plastic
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
        // Smooth by its own shape, but not in grooves nor round the nose.
        let place = |id: usize| -> Option<(f64, f64, bool)> {
            let (i, j) = (id % (n + 1) % n, id / (n + 1));
            let t = steps.get(j)?.0;
            let (x, top) = piece.on_skin(&piece.ring[i], t)?;
            (x > 0.03).then_some((t, x, top))
        };
        let flat = |face: usize| {
            let (i, j) = (face % n, face / n);
            let (p, q) = (at(&piece.ring[i]), at(&piece.ring[(i + 1) % n]));
            p.2 == 0.0 && q.2 == 0.0 && p.1 == q.1 && !dark[j]
        };
        let mut skin = shade(shape, skin, &place, &flat);
        for h in f.lids.iter().filter(|h| h.a[0] < mid && mid < h.a[1]) {
            let there = |s: &Stop| {
                let (x, top, sink) = at(s);
                sink >= 0.0 && top == h.top && x > h.c[0] - 1e-6 && x < h.c[1] + 1e-6
            };
            skin.keep(|k| !(there(&piece.ring[k % n]) && there(&piece.ring[(k % n + 1) % n])));
        }
        skins.add(skin);
        let along = shape.rib(b).along;
        // Faces where it is cut otherwise from here on.
        let other = |t: f64| !same(has(t, true), lead) || !same(has(t, false), trail);
        let (first, end) = (k == 0, k + 2 == keys.len());
        // Closed only where the next piece is cut back further: a wall right
        // through would stand in the rooms for the wheels.
        let closed = |ring: &[V], way: V, t: f64, there: f64| -> Geo {
            let mut c = piece.cap(ring, way, m);
            let rib = shape.rib(t);
            let back = rib.axes().0;
            let from = |s: Option<&Surf>, t: f64, or: f64| s.map_or(or, |s| cut(s, t));
            let (l, l2) = (from(lead, t, 0.0), from(has(there, true), there, 0.0));
            let (e, e2) = (from(trail, t, 1.0), from(has(there, false), there, 1.0));
            let share: Vec<f64> = (c.q.iter())
                .map(|q| {
                    let at = q.iter().fold(V::default(), |a, i| a + c.p[*i as usize]) * 0.25;
                    (at - rib.at).dot(back) / rib.chord
                })
                .collect();
            c.keep(|k| {
                let x = share[k];
                (e2 < e - 1e-4 && x > e2 - 0.03) || (l2 > l + 1e-4 && x < l2 + 0.03)
            });
            c
        };
        if first {
            g.add(piece.cap(&rings[0], -along, m));
        } else if other(a - 1e-3) {
            g.add(closed(&rings[0], -along, a, a - 1e-3));
        }
        if end && f.tip == "square" {
            g.add(piece.cap(&rings[rings.len() - 1], along, m));
        } else if !end && other(b + 1e-3) {
            g.add(closed(&rings[rings.len() - 1], along, b, b + 1e-3));
        }
    }
    if let Some(on) = f.root.as_deref().filter(|_| f.fillet > 0.0) {
        let own = f.fillet_m.as_deref().map(mat).transpose()?;
        g.add(fillet(shop, f, shape, on, own.unwrap_or(m), own.unwrap_or(under))?);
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
    for h in &f.lids {
        g.add(room(shape, h)?);
    }
    let mut g = g.shaded(38.0);
    g.add(skins);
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
    if clear(s) {
        return Ok(window(shape, s, (a, b)));
    }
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

/// A nose of glass in a dark frame with its screws.
fn window(shape: &Shape, s: &Surf, (a, b): (f64, f64)) -> Geo {
    let rim = 0.016;
    let fine = 9;
    let chord = shape.rib((a + b) / 2.0).chord;
    let w = rim / shape.length;
    let mut span = vec![a, a + w];
    let n = (((b - a) * shape.length / 0.06).ceil() as usize).clamp(4, 40);
    span.extend((1..n).map(|k| mix(a + w, b - w, k as f64 / n as f64)));
    span.extend([b - w, b]);
    // From its rear edge above round the nose to the one below.
    let mut way: Vec<(f64, bool)> = vec![(1.0, true)];
    let edge = (s.c[0] + s.c[1]) / 2.0;
    let inner = 1.0 - rim / (chord * edge);
    let u = |k: usize| {
        inner * (1.0 - (k as f64 / fine as f64 * std::f64::consts::FRAC_PI_2).cos()).powf(1.2)
    };
    way.extend((1..=fine).rev().map(|k| (u(k), true)));
    way.push((0.0, true));
    way.extend((1..=fine).map(|k| (u(k), false)));
    way.push((1.0, false));
    let at = |i: usize, j: usize| {
        let (t, (u, top)) = (span[j], way[i]);
        let x = u * (cut(s, t) - s.gap / shape.rib(t).chord);
        // The frame stands a little above the glass.
        let edge = j < 1 || j + 1 == span.len() || i < 1 || i + 1 == way.len();
        shape.at(t, x, top, if edge { 0.0025 } else { 0.0 })
    };
    let (nu, nv) = (way.len() - 1, span.len() - 1);
    let clear = s.m.as_deref().map(mat).transpose().ok().flatten().unwrap_or(Mat::Lens);
    let mut g = grid(nu, nv, clear, at);
    for j in 0..nv {
        for i in 0..nu {
            if i == 0 || i + 1 == nu || j == 0 || j + 1 == nv {
                g.m[j * nu + i] = Mat::Satin;
            }
        }
    }
    let mid =
        shape.at((a + b) / 2.0, 0.3, true, 0.0).lerp(shape.at((a + b) / 2.0, 0.3, false, 0.0), 0.5);
    let q = g.q[(nv / 2) * nu + nu / 2];
    if g.face_normal(q).dot(g.p[q[0] as usize] - mid) < 0.0 {
        g = g.flipped();
    }
    let mut g = g.shaded(50.0);
    // Screws all round.
    for (i, top) in [(0, true), (nu, false)] {
        for j in 1..nv {
            let (t, t2) = (span[j], span[j + 1]);
            let p =
                at(i, j).lerp(at(if top { 1 } else { nu - 1 }, j), 0.5).lerp(at(i, j + 1), 0.25);
            let out = shape.out((t + t2) / 2.0, edge * 0.97, top);
            g.add(rod(
                p,
                p + out,
                &[
                    (0.0, 0.0032, Mat::Steel),
                    (0.0012, 0.0028, Mat::Steel),
                    (0.0014, 0.0, Mat::Steel),
                ],
                8,
            ));
        }
    }
    g
}

/// How deep the room behind an opening is at a place: never through the
/// other side.
fn depth(shape: &Shape, h: &Hatch, t: f64, x: f64) -> f64 {
    let full = (shape.at(t, x, true, 0.0) - shape.at(t, x, false, 0.0)).len();
    h.deep.min(full - 0.012).max(0.003)
}

/// The room behind an opening, with ribs across it.
fn room(shape: &Shape, h: &Hatch) -> Result<Geo, String> {
    let m = mat(&h.room)?;
    let at = |u: f64, w: f64, s: f64| {
        let (t, x) = (mix(h.a[0], h.a[1], u), mix(h.c[0], h.c[1], w));
        shape.at(t, x, h.top, depth(shape, h, t, x) * s)
    };
    let mid = at(0.5, 0.5, 0.0);
    let out = shape.out((h.a[0] + h.a[1]) / 2.0, (h.c[0] + h.c[1]) / 2.0, h.top);
    let long = (at(1.0, 0.5, 0.0) - at(0.0, 0.5, 0.0)).len();
    let wide = (at(0.5, 1.0, 0.0) - at(0.5, 0.0, 0.0)).len();
    let (nu, nv) = (((long / 0.10) as usize).clamp(3, 40), ((wide / 0.10) as usize).clamp(3, 16));
    let mut g =
        grid(nu, nv, m, |i, j| at(i as f64 / nu as f64, j as f64 / nv as f64, 1.0)).facing(out);
    for side in h.walls.chars() {
        let n = if matches!(side, 'f' | 'r') { nu } else { nv };
        let wall = grid(n, 3, m, |i, j| {
            let (u, s) = (i as f64 / n as f64, j as f64 / 3.0);
            match side {
                'f' => at(u, 0.0, s),
                'r' => at(u, 1.0, s),
                'i' => at(0.0, u, s),
                _ => at(1.0, u, s),
            }
        });
        let here = match side {
            'f' => at(0.5, 0.0, 0.5),
            'r' => at(0.5, 1.0, 0.5),
            'i' => at(0.0, 0.5, 0.5),
            _ => at(1.0, 0.5, 0.5),
        };
        g.add(wall.facing(mid - here));
    }
    // Ribs across its floor and one along it, pipes beside that.
    let deep = depth(shape, h, (h.a[0] + h.a[1]) / 2.0, (h.c[0] + h.c[1]) / 2.0);
    if deep > 0.05 {
        let e = (deep * 0.07).clamp(0.008, 0.03);
        let ribs = ((long / 0.24).round() as usize).clamp(2, 14);
        for k in 0..ribs {
            let u = (k as f64 + 0.5) / ribs as f64;
            let line: Vec<V> =
                (0..=4).map(|j| at(u, f64::from(j) / 4.0, 1.0) + out * (e * 0.5)).collect();
            let free = |p: &&V| !Stowed::holds(&h.stowed, **p, 0.012 + e * 0.8);
            if h.stowed.is_empty() || line.iter().filter(free).count() == line.len() {
                let ups = [out; 5];
                g.add(sweep(&line, Some(&ups), &bar_section(e * 0.6, e * 1.3, e * 0.2), m));
                continue;
            }
            // Only beside what folds in.
            for s in line.windows(2) {
                for (p, q) in Stowed::clear(&h.stowed, s[0], s[1], 0.012 + e * 0.8, e * 2.0) {
                    g.add(sweep(
                        &[p, q],
                        Some(&[out; 2]),
                        &bar_section(e * 0.6, e * 1.3, e * 0.2),
                        m,
                    ));
                }
            }
        }
        for (w, r, m) in
            [(0.28, 0.35, Mat::Steel), (0.35, 0.24, Mat::Copper), (0.70, 0.42, Mat::Rubber)]
        {
            let r = e * r;
            let line = |w: f64| -> Vec<V> {
                (0..=8)
                    .map(|j| {
                        let u = 0.03 + 0.94 * f64::from(j) / 8.0;
                        at(u, w + 0.02 * (u * 9.0).sin(), 1.0) + out * (e * 1.2 + r)
                    })
                    .collect()
            };
            // Where something folds in, it looks for a way past that.
            let past = |l: &Vec<V>| {
                let free =
                    |s: &[V]| Stowed::clear(&h.stowed, s[0], s[1], r + 0.010, 0.0).len() == 1;
                l.windows(2).all(free)
            };
            let ways = [w, w + 0.24, w - 0.18, 0.06 + w * 0.1, 0.95 - w * 0.1];
            if let Some(line) = ways.into_iter().map(line).find(past) {
                g.add(tube(&line, r, 7, m));
            }
        }
    }
    Ok(g)
}

/// Where the cover of an opening hangs, and the way it turns to open.
pub(crate) fn hangs(f: &Foil, k: usize) -> Result<(V, V), String> {
    let shape = &Shape::new(f)?;
    let h = f.lids.get(k).ok_or("there is no such opening")?;
    let at = |t: f64, x: f64| shape.at(t, x, h.top, 0.0);
    let ([a, b], [c, d]) = (h.a, h.c);
    let (p, q) = match h.hinge.as_str() {
        "f" => (at(a, c), at(b, c)),
        "r" => (at(a, d), at(b, d)),
        "i" => (at(a, c), at(a, d)),
        "o" => (at(b, c), at(b, d)),
        other => return Err(format!("it cannot hang on {other}")),
    };
    let axis = (q - p).unit();
    let (t, x) = ((a + b) / 2.0, (c + d) / 2.0);
    let o = p.lerp(q, 0.5);
    let turned = axis.cross(at(t, x) - o).dot(shape.out(t, x, h.top)) < 0.0;
    Ok((o, if turned { -axis } else { axis }))
}

/// Places all over the cover of an opening, shut: its skin and its inside.
pub(crate) fn spread(shape: &Shape, h: &Hatch) -> Vec<V> {
    let spots = (0..=9).flat_map(|i| (0..=14).map(move |k| (i, k)));
    spots
        .flat_map(|(i, k)| {
            let t = mix(h.a[0], h.a[1], f64::from(i) / 9.0);
            let x = mix(h.c[0], h.c[1], f64::from(k) / 14.0);
            [shape.at(t, x, h.top, 0.0), shape.at(t, x, h.top, h.thick)]
        })
        .collect()
}

/// The cover of an opening, shut.
pub(crate) fn cover(f: &Foil, k: usize) -> Result<Geo, String> {
    let shape = &Shape::new(f)?;
    let h = f.lids.get(k).ok_or("there is no such opening")?;
    let own = if h.top { None } else { f.m2.as_deref() };
    let m = mat(h.m.as_deref().or(own).unwrap_or(&f.m))?;
    let back = mat(&h.back)?;
    let count = h.count.max(1);
    let out = shape.out((h.a[0] + h.a[1]) / 2.0, (h.c[0] + h.c[1]) / 2.0, h.top);
    let mut g = Geo::default();
    for i in 0..count {
        let share = |s: f64| mix(h.a[0], h.a[1], (i as f64 + s) / count as f64);
        let gap = h.gap / shape.length;
        let (a, b) = (share(0.0) + gap, share(1.0) - gap);
        let chord = shape.rib((a + b) / 2.0).chord;
        let (c, d) = (h.c[0] + h.gap / chord, h.c[1] - h.gap / chord);
        let (long, wide) = ((b - a) * shape.length, (d - c) * chord);
        let (nu, nv) = (
            ((long / 0.12).ceil() as usize).clamp(2, 24),
            ((wide / 0.10).ceil() as usize).clamp(2, 12),
        );
        // Its edge is broken a little.
        let e = 0.0035;
        let stops = |n: usize, size: f64| {
            let mut s = vec![0.0];
            s.extend((0..=n).map(|k| mix(e / size, 1.0 - e / size, k as f64 / n as f64)));
            s.push(1.0);
            s
        };
        let (su, sv) = (stops(nu, long), stops(nv, wide));
        let (mu, mv) = (su.len() - 1, sv.len() - 1);
        let at = |u: f64, w: f64, sink: f64| {
            let (t, x) = (mix(a, b, u), mix(c, d, w));
            shape.at(t, x, h.top, sink.min(depth(shape, h, t, x) * 0.8))
        };
        let edge = |i: usize, j: usize| i == 0 || j == 0 || i == mu || j == mv;
        let skin = |i: usize, j: usize| at(su[i], sv[j], if edge(i, j) { 0.0012 } else { 0.0 });
        g.add(grid(mu, mv, m, skin).facing(out).shaded(38.0));
        // Inside: a frame round a pressed field.
        let inner = |i: usize, j: usize| {
            let field = i > 1 && j > 1 && i + 1 < mu && j + 1 < mv;
            at(su[i], sv[j], h.thick * if field { 0.55 } else { 1.0 })
        };
        g.add(grid(mu, mv, back, inner).facing(-out).shaded(38.0));
        let mid = at(0.5, 0.5, h.thick * 0.5);
        for (n, along) in [(mu, true), (mv, false)] {
            for end in [false, true] {
                let place = |k: usize, s: usize| {
                    let (i, j) = match (along, end) {
                        (true, false) => (k, 0),
                        (true, true) => (k, mv),
                        (false, false) => (0, k),
                        (false, true) => (mu, k),
                    };
                    if s == 0 { skin(i, j) } else { inner(i, j) }
                };
                let wall = grid(n, 1, m, place);
                g.add(wall.facing(place(n / 2, 0) - mid).shaded(38.0));
            }
        }
    }
    Ok(g)
}

/// A soft edge between a wing and what it stands on.
fn fillet(
    shop: &Shop,
    f: &Foil,
    shape: &Shape,
    on: &str,
    m: Mat,
    under: Mat,
) -> Result<Geo, String> {
    let body = shop.master(Some(on))?;
    let lead = f.surf.iter().find(|s| s.lead && s.a[0] < 0.02);
    let trail = f.surf.iter().find(|s| !s.lead && s.a[0] < 0.02);
    let (l, c) = (lead.map_or(0.0, |s| s.c[0] + 0.01), trail.map_or(1.0, |s| s.c[0] - 0.01));
    let n = 26 + ((shape.rib(0.0).chord - 2.5).clamp(0.0, 8.0) * 2.0) as usize;
    let mut stops: Vec<(f64, bool)> = Vec::new();
    // Close together round the nose.
    let power = if lead.is_some() { 1.0 } else { 1.55 };
    let x = |k: usize| {
        mix(l, c, (1.0 - (k as f64 / n as f64 * std::f64::consts::FRAC_PI_2).cos()).powf(power))
    };
    stops.extend((0..=n).rev().map(|k| (x(k), true)));
    stops.extend((1..=n).map(|k| (x(k), false)));
    let far = |p: V| {
        let (q, k) = body.snap(p);
        (p - q).dot(k)
    };
    let mut rows: Vec<[V; 7]> = Vec::new();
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
        // Its edges lie on both skins and go down into them: no slit is seen.
        let mut row = [V::default(); 7];
        for (k, p) in row.iter_mut().enumerate() {
            let s = (k.clamp(1, 5) - 1) as f64 / 4.0;
            let q = wing.lerp(corner, s).lerp(corner.lerp(skin, s), s);
            *p = match k {
                0 => q - nw * 0.007,
                6 => q - nb * 0.007,
                _ => q + (nw * (1.0 - s) + nb * s).unit() * 0.0024,
            };
        }
        rows.push(row);
    }
    if rows.len() < 3 {
        return Ok(Geo::default());
    }
    let mut g = grid(rows.len() - 1, 6, m, |i, j| rows[i][j]);
    let half = rows.len() / 2;
    for j in 0..6 {
        for i in half..rows.len() - 1 {
            g.m[j * (rows.len() - 1) + i] = under;
        }
    }
    // Out of the corner, not into it.
    let mut sum = 0.0;
    for (i, q) in g.q.iter().enumerate() {
        let i = i % (rows.len() - 1);
        let (wing, corner, skin) = (rows[i][1], rows[i][3], rows[i][5]);
        sum -= g.face_normal(*q).dot((wing + skin) * 0.5 - corner);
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
