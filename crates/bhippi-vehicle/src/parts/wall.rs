//! Walls of buildings and the planes of their roofs: one sheet of quads with
//! clean openings in it. Its places in the unwrap are metres along it and up,
//! so that courses of brick run on past windows and round corners.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::math::*;
use crate::mats::Mat;
use crate::mesh::Geo;
use crate::spec::{P2, P3};

/// Drawn flat: x to the right as seen from outside, y up, the outer face at
/// z = 0, the lower left corner at the origin.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Wall {
    /// Where its lower left corner is, and how it is turned: `[-50, 90, 0]`
    /// is a roof's plane that leans 50 degrees back and looks to `+x`.
    pub at: P3,
    pub rot: P3,
    pub w: f64,
    pub h: f64,
    /// It ends along these lines instead of straight at `h` and at 0, from
    /// left to right: gables, hips, valleys, stairs.
    pub top: Vec<P2>,
    pub foot: Vec<P2>,
    pub holes: Vec<Opening>,
    pub m: String,
    /// Its narrow sides go this deep; 0: there are none.
    pub thick: f64,
    /// Which of them: `l`, `r`, `t`, `b`, and `k` for its back.
    pub sides: String,
    /// What the narrow sides and the back are made of; left out: as the front.
    pub edge: String,
    pub back: String,
    /// Where the unwrap begins: its courses go on where the last wall's end.
    pub uv: P2,
    /// Round: the radius of its outer face. Below 0 it is hollow.
    pub bend: f64,
    pub both: bool,
}

impl Default for Wall {
    fn default() -> Self {
        Self {
            at: [0.0; 3],
            rot: [0.0; 3],
            w: 1.0,
            h: 1.0,
            top: Vec::new(),
            foot: Vec::new(),
            holes: Vec::new(),
            m: "tone1".into(),
            thick: 0.0,
            sides: "lrtb".into(),
            edge: String::new(),
            back: String::new(),
            uv: [0.0; 2],
            bend: 0.0,
            both: false,
        }
    }
}

/// An opening: its middle, its foot, how wide and how high.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Opening {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// How far its arch goes above `h`; half its width is a round arch.
    pub arch: f64,
    /// The arch comes to a point.
    #[serde(deserialize_with = "crate::spec::flag")]
    pub point: bool,
    /// A round or oval window: `arch` does not count.
    #[serde(deserialize_with = "crate::spec::flag")]
    pub round: bool,
    /// What it is lined with, and how deep.
    pub m: String,
    pub deep: f64,
}

impl Default for Opening {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
            arch: 0.0,
            point: false,
            round: false,
            m: String::new(),
            deep: 0.0,
        }
    }
}

const NEAR: f64 = 1e-4;

/// An opening with a curve, and the frame of quads round it.
struct Curved {
    /// The frame: left, right, foot, top.
    x: [f64; 2],
    y: [f64; 2],
    /// Along the frame's outside and along the opening, in step.
    rim: Vec<[f64; 2]>,
    line: Vec<[f64; 2]>,
}

impl Opening {
    fn x(&self) -> [f64; 2] {
        [self.x - self.w / 2.0, self.x + self.w / 2.0]
    }
    /// Its foot, and where its arch begins.
    fn y(&self) -> [f64; 2] {
        if self.round {
            let mid = self.y + self.h / 2.0;
            return [mid, mid];
        }
        [self.y, self.y + self.h]
    }
    fn top(&self) -> f64 {
        self.y + self.h + if self.round { 0.0 } else { self.arch }
    }
    fn curved(&self) -> bool {
        self.round || self.arch > 0.004
    }
    /// How far it is from the middle of its spring line to the curve.
    fn reach(&self, way: [f64; 2]) -> f64 {
        let half = self.w / 2.0;
        let (dx, dy) = (way[0].abs(), way[1]);
        // On a circle round (cx, cy): |t * way - c| = r.
        let circle = |cx: f64, cy: f64, r: f64| {
            let b = dx * cx + dy * cy;
            b + (b * b - (cx * cx + cy * cy - r * r)).max(0.0).sqrt()
        };
        let oval = |a: f64, b: f64| 1.0 / ((dx / a).powi(2) + (dy / b).powi(2)).sqrt();
        if self.round {
            oval(half, self.h / 2.0)
        } else if self.point {
            // Each side is a piece of a circle round a place on the spring line.
            let r = (half * half * 4.0 / 4.0 + self.arch * self.arch) / (2.0 * half);
            circle(half - r, 0.0, r)
        } else if self.arch > half * 1.001 {
            oval(half, self.arch)
        } else {
            let r = (half * half + self.arch * self.arch) / (2.0 * self.arch);
            circle(0.0, self.arch - r, r)
        }
    }
    /// The frame round it, so wide at its left, its right and elsewhere, and
    /// the lines it wants in the grid: enough for a smooth curve, with one in
    /// the middle, so that a point is a corner.
    fn framed(&self, a: [f64; 3]) -> (Curved, Vec<f64>, Vec<f64>) {
        let [x0, x1] = self.x();
        let x = [x0 - a[0], x1 + a[1]];
        let y = [if self.round { self.y - a[2] } else { self.y()[1] }, self.top() + a[2]];
        let nx = 2 * ((self.w / 0.28).ceil() as usize).clamp(2, 6);
        let ny = (((y[1] - y[0]) / (x[1] - x[0]) * nx as f64).round() as usize).clamp(1, 14);
        let even = |r: [f64; 2], n: usize| -> Vec<f64> {
            (0..=n).map(|k| mix(r[0], r[1], k as f64 / n as f64)).collect()
        };
        let mut lines = x.to_vec();
        lines.extend(even(if self.round { x } else { [x0, x1] }, nx));
        (Curved { x, y, rim: Vec::new(), line: Vec::new() }, lines, even(y, ny))
    }
    /// Puts a point on the frame and on the curve wherever a line of the grid
    /// meets the frame.
    fn drawn(&self, f: &mut Curved, xs: &[f64], ys: &[f64]) {
        f.x = f.x.map(|x| snap(xs, x));
        f.y = f.y.map(|y| snap(ys, y));
        let on = |all: &[f64], r: [f64; 2]| -> Vec<f64> {
            all.iter().copied().filter(|c| *c >= r[0] && *c <= r[1]).collect()
        };
        let (cx, cy) = (on(xs, f.x), on(ys, f.y));
        let mut rim: Vec<[f64; 2]> = cy.iter().map(|y| [f.x[0], *y]).collect();
        rim.extend(cx.iter().skip(1).map(|x| [*x, f.y[1]]));
        rim.extend(cy.iter().rev().skip(1).map(|y| [f.x[1], *y]));
        if self.round {
            rim.extend(cx.iter().rev().skip(1).map(|x| [*x, f.y[0]]));
        }
        let (mx, my) = (self.x, self.y()[1]);
        f.line = (rim.iter())
            .map(|p| {
                let (dx, dy) = (p[0] - mx, p[1] - my);
                let l = (dx * dx + dy * dy).sqrt().max(1e-9);
                let way = [dx / l, dy / l];
                let t = self.reach(way);
                [mx + way[0] * t, my + way[1] * t]
            })
            .collect();
        f.rim = rim;
    }
}

/// The line of a grid next to a place.
fn snap(all: &[f64], x: f64) -> f64 {
    let off = |a: &f64| (a - x).abs();
    all.iter().copied().min_by(|a, b| off(a).total_cmp(&off(b))).unwrap_or(x)
}

/// The height of a line through points at x.
fn height(line: &[P2], x: f64, other: f64) -> f64 {
    let Some(first) = line.first() else { return other };
    if x <= first[0] {
        return first[1];
    }
    for w in line.windows(2) {
        // Of two heights at one place the inner one counts for what is right
        // of it.
        if x <= w[1][0] && w[1][0] > w[0][0] {
            return mix(w[0][1], w[1][1], (x - w[0][0]) / (w[1][0] - w[0][0]));
        }
    }
    line[line.len() - 1][1]
}

fn breaks(mut all: Vec<f64>, lo: f64, hi: f64) -> Vec<f64> {
    all.retain(|x| *x > lo - NEAR && *x < hi + NEAR);
    all.extend([lo, hi]);
    all.sort_by(f64::total_cmp);
    all.dedup_by(|b, a| (*b - *a).abs() < 0.0015);
    all
}

/// The piece between a straight line and a slope, all in quads: `x` are its
/// lower side and its higher one, `base` and `slope` the heights there, `rows`
/// the heights at which the grid meets the higher side. Points it needs on the
/// slope are told in `more`.
fn ladder(
    x: [f64; 2],
    base: [f64; 2],
    slope: [f64; 2],
    rows: &[f64],
    more: &mut Vec<[f64; 2]>,
) -> Vec<[[f64; 2]; 4]> {
    let mut long: Vec<[f64; 2]> = vec![[x[1], base[1]]];
    long.extend(rows.iter().map(|y| [x[1], *y]));
    long.push([x[1], slope[1]]);
    let mut other = vec![[x[0], base[0]]];
    if (slope[0] - base[0]).abs() > NEAR {
        other.push([x[0], slope[0]]);
    }
    let left = long.len() - other.len();
    for k in 1..=left {
        let t = k as f64 / (left + 1) as f64;
        let p = [mix(x[0], x[1], t), mix(slope[0], slope[1], t)];
        other.push(p);
        more.push(p);
    }
    (0..long.len() - 1).map(|k| [other[k], long[k], long[k + 1], other[k + 1]]).collect()
}

/// A sheet that is being drawn: its points by their places.
struct Sheet {
    g: Geo,
    known: HashMap<(i64, i64), u32>,
    uv: P2,
}

impl Sheet {
    fn at(&mut self, p: [f64; 2]) -> u32 {
        let key = p.map(|c| (c * 4096.0).round() as i64);
        if let Some(i) = self.known.get(&(key[0], key[1])) {
            return *i;
        }
        let uv = [p[0] + self.uv[0], p[1] + self.uv[1]];
        let i = self.g.vert(v(p[0], p[1], 0.0), uv, 0);
        self.known.insert((key[0], key[1]), i);
        i
    }
    fn quad(&mut self, p: [[f64; 2]; 4], m: Mat) {
        let q = p.map(|p| self.at(p));
        // Three corners: the last one twice.
        let mut own: Vec<u32> = Vec::with_capacity(4);
        for i in q {
            if !own.contains(&i) {
                own.push(i);
            }
        }
        match own.as_slice() {
            [a, b, c, d] => self.g.quad([*a, *b, *c, *d], m),
            [a, b, c] => self.g.quad([*a, *b, *c, *c], m),
            _ => {}
        }
    }
}

pub(crate) fn wall(s: &Wall, mat: &dyn Fn(&str) -> Result<Mat, String>) -> Result<Geo, String> {
    let (w, h, m) = (s.w, s.h, mat(&s.m)?);
    if w < 0.001 || h < 0.001 && s.top.is_empty() {
        return Err(format!("a wall {w} wide and {h} high"));
    }
    let top = |x: f64| height(&s.top, x, h);
    let foot = |x: f64| height(&s.foot, x, 0.0);
    let most = s.top.iter().map(|p| p[1]).fold(if s.top.is_empty() { h } else { 0.0 }, f64::max);
    for (i, o) in s.holes.iter().enumerate() {
        let [a, b] = o.x();
        if o.w <= 0.01 || o.h <= 0.0 && o.arch <= 0.0 {
            return Err(format!("opening {i} has no size"));
        }
        let high = o.top() - 0.0005;
        if a < -NEAR || b > w + NEAR || o.y < foot(o.x).min(0.0) - NEAR || high > top(o.x) + NEAR {
            return Err(format!(
                "opening {i} ({:.2} wide, {:.2} high, at {:.2}, {:.2}) goes over the edge of its wall ({w:.2} by {most:.2})",
                o.w, o.h, o.x, o.y
            ));
        }
    }
    // Frames round what is curved, as wide as its neighbours leave room for.
    let mut wide: Vec<Option<[f64; 3]>> = (s.holes.iter().enumerate())
        .map(|(i, o)| {
            if !o.curved() {
                return None;
            }
            let [x0, x1] = o.x();
            let (lo, hi) = (if o.round { o.y } else { o.y()[1] }, o.top());
            let mut room = x0.min(w - x1);
            room = room.min(top(x0) - hi).min(top(x1) - hi).min(top(o.x) - hi);
            if o.round {
                room = room.min(lo - foot(o.x));
            }
            for (_, p) in s.holes.iter().enumerate().filter(|(j, _)| *j != i) {
                let [a, b] = p.x();
                let across = (a - x1).max(x0 - b);
                let up = (p.y - hi).max(lo - p.top());
                room = room.min((across.max(up) * 0.49).max(0.0));
            }
            Some([(o.w * 0.16).clamp(0.05, 0.26).min(room * 0.92).max(0.002); 3])
        })
        .collect();
    // An arch stands on the wall beside its opening: no upright line of the
    // grid may end there, so its frame ends at the first one.
    let edges: Vec<f64> = (s.holes.iter().filter(|o| !o.round).flat_map(Opening::x))
        .chain(s.top.iter().chain(&s.foot).map(|p| p[0]))
        .collect();
    for _ in 0..8 {
        let mut all = edges.clone();
        for (o, a) in s.holes.iter().zip(&wide) {
            all.extend(a.iter().flat_map(|a| o.framed(*a).1));
        }
        let mut any = false;
        for (o, a) in s.holes.iter().zip(&mut wide).filter(|(o, _)| !o.round) {
            let ([x0, x1], Some(a)) = (o.x(), a) else { continue };
            for x in &all {
                for (k, d) in [(0, x0 - x), (1, x - x1)] {
                    if d > 0.0015 && d < a[k] - 0.0015 {
                        a[k] = d;
                        any = true;
                    }
                }
            }
        }
        if !any {
            break;
        }
    }
    type Framed = (Curved, Vec<f64>, Vec<f64>);
    let frames: Vec<Option<Framed>> =
        s.holes.iter().zip(&wide).map(|(o, a)| a.map(|a| o.framed(a))).collect();
    let (mut xs, mut ys) = (Vec::new(), Vec::new());
    xs.extend(s.top.iter().chain(&s.foot).map(|p| p[0]));
    let mut curves: Vec<Option<Curved>> = Vec::with_capacity(frames.len());
    for (o, f) in s.holes.iter().zip(frames) {
        if !o.round {
            xs.extend(o.x());
            ys.extend([o.y, o.y()[1]]);
        }
        curves.push(f.map(|(f, x, y)| {
            xs.extend(x);
            ys.extend(y);
            f
        }));
    }
    if s.bend.abs() > 0.01 {
        let n = (w / (s.bend.abs() * 0.20)).ceil().max(2.0) as usize;
        xs.extend((0..=n).map(|k| w * k as f64 / n as f64));
    }
    let (xs, ys) = (breaks(xs, 0.0, w), breaks(ys, 0.0, most));
    let mut frames = curves;
    for (o, f) in s.holes.iter().zip(&mut frames) {
        if let Some(f) = f {
            o.drawn(f, &xs, &ys);
        }
    }
    // Openings end on the lines of the grid.
    let sides = |o: &Opening| {
        let ([a, b], [c, d]) = (o.x(), o.y());
        ([snap(&xs, a), snap(&xs, b)], [snap(&ys, c), snap(&ys, d)])
    };
    let shut = |x: f64, y: f64| -> bool {
        s.holes.iter().zip(&frames).any(|(o, f)| {
            let ([a, b], [c, d]) = (o.x(), o.y());
            (!o.round && x > a && x < b && y > c && y < d)
                || f.as_ref().is_some_and(|f| x > f.x[0] && x < f.x[1] && y > f.y[0] && y < f.y[1])
        })
    };
    let mut sheet = Sheet { g: Geo::default(), known: HashMap::new(), uv: s.uv };
    let (mut tops, mut feet) = (Vec::new(), Vec::new());
    for x in xs.windows(2) {
        let (a, b) = (x[0], x[1]);
        let mid = (a + b) / 2.0;
        // A step in the line counts for the side it is on.
        let inside = |f: &dyn Fn(f64) -> f64| {
            let e = (b - a) * 1e-3;
            let (p, q) = (f(a + e), f(b - e));
            let k = (q - p) * 1e-3 / (1.0 - 2e-3);
            [p - k, q + k]
        };
        let (hi, lo) = (inside(&top), inside(&foot));
        if hi[0] < lo[0] + NEAR && hi[1] < lo[1] + NEAR {
            continue;
        }
        let (least, high) = (hi[0].min(hi[1]), lo[0].max(lo[1]));
        // Rows that go right across, and those that end at a slope.
        let rows: Vec<f64> =
            ys.iter().copied().filter(|y| *y > high + NEAR && *y < least - NEAR).collect();
        let above: Vec<f64> = (ys.iter().copied())
            .filter(|y| *y >= least - NEAR && *y < hi[0].max(hi[1]) - NEAR && *y > high + NEAR)
            .collect();
        let below: Vec<f64> = (ys.iter().rev().copied())
            .filter(|y| *y <= high + NEAR && *y > lo[0].min(lo[1]) + NEAR && *y < least - NEAR)
            .collect();
        for r in rows.windows(2) {
            if !shut(mid, (r[0] + r[1]) / 2.0) {
                sheet.quad([[a, r[0]], [b, r[0]], [b, r[1]], [a, r[1]]], m);
            }
        }
        let ways = |up: [f64; 2]| if up[1] >= up[0] { [0, 1] } else { [1, 0] };
        let pick = |v: [f64; 2], k: [usize; 2]| [v[k[0]], v[k[1]]];
        let level = |v: [f64; 2]| (v[0] - v[1]).abs() < NEAR;
        // From the foot up to the first row, or to the top when there is none.
        let first = rows.first().map_or(hi, |y| [*y; 2]);
        let last = rows.last().map_or(lo, |y| [*y; 2]);
        let whole = rows.is_empty();
        let plain = |p: [f64; 2], q: [f64; 2]| {
            level(p) && level(q) || (q[0] - p[0] > NEAR && q[1] - p[1] > NEAR)
        };
        if !(whole && !above.is_empty()) {
            if below.is_empty() && plain(lo, first) {
                if !shut(mid, (lo[0] + lo[1] + first[0] + first[1]) / 4.0) {
                    sheet.quad([[a, lo[0]], [b, lo[1]], [b, first[1]], [a, first[0]]], m);
                }
            } else {
                // The lower end of the foot is the longer side.
                let k = ways([-lo[0], -lo[1]]);
                for q in ladder(pick([a, b], k), pick(first, k), pick(lo, k), &below, &mut feet) {
                    sheet.quad(q, m);
                }
            }
        }
        if !whole || !above.is_empty() {
            if above.is_empty() && plain(last, hi) {
                if !shut(mid, (last[0] + last[1] + hi[0] + hi[1]) / 4.0) {
                    sheet.quad([[a, last[0]], [b, last[1]], [b, hi[1]], [a, hi[0]]], m);
                }
            } else {
                let k = ways(hi);
                for q in ladder(pick([a, b], k), pick(last, k), pick(hi, k), &above, &mut tops) {
                    sheet.quad(q, m);
                }
            }
        }
    }
    for f in frames.iter().flatten() {
        for (r, l) in f.rim.windows(2).zip(f.line.windows(2)) {
            // From the frame's outside to the opening, seen from outside.
            sheet.quad([r[1], r[0], l[0], l[1]], m);
        }
    }
    let mut g = sheet.g.facing(Z);
    let uv = |p: [f64; 2]| [p[0] + s.uv[0], p[1] + s.uv[1]];
    // The openings' linings: each side a strip of its own, its courses at
    // the height of the wall's.
    for (o, f) in s.holes.iter().zip(&frames) {
        if o.deep <= 0.0 {
            continue;
        }
        let k = if o.m.is_empty() { m } else { mat(&o.m)? };
        let ([a, b], [c, d]) = sides(o);
        let on = |all: &[f64], lo: f64, hi: f64| breaks(all.to_vec(), lo, hi);
        let mut strips: Vec<(Vec<[f64; 2]>, u8)> = Vec::new();
        if !o.round {
            strips.push((on(&ys, c, d).iter().map(|y| [a, *y]).collect(), 0));
            strips.push((on(&ys, c, d).iter().rev().map(|y| [b, *y]).collect(), 1));
            strips.push((on(&xs, a, b).iter().rev().map(|x| [*x, c]).collect(), 2));
        }
        match f {
            Some(f) => strips.push((f.line.clone(), 3)),
            None => strips.push((on(&xs, a, b).iter().map(|x| [*x, d]).collect(), 2)),
        }
        for (line, kind) in strips {
            if line.len() < 2 || o.h <= 0.0 && kind < 2 {
                continue;
            }
            let mut one = Geo::default();
            let mut far = 0.0;
            for (i, p) in line.iter().enumerate() {
                if i > 0 {
                    let q = line[i - 1];
                    far += ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt();
                }
                for z in [0.0, o.deep] {
                    let own = uv(*p);
                    let at = match kind {
                        0 => [own[0] + z, own[1]],
                        1 => [own[0] - z, own[1]],
                        2 => [own[0], own[1] + z],
                        _ => [far, z],
                    };
                    one.vert(v(p[0], p[1], -z), at, 0);
                }
            }
            // Going round clockwise as seen from outside, looking in.
            for i in 0..line.len() as u32 - 1 {
                one.quad([2 * i, 2 * i + 1, 2 * i + 3, 2 * i + 2], k);
            }
            g.add(one);
        }
    }
    // Its narrow sides, and its back.
    if s.thick > 0.0 {
        let edge = if s.edge.is_empty() { m } else { mat(&s.edge)? };
        let mut strip = |line: Vec<[f64; 2]>, kind: u8| {
            let mut one = Geo::default();
            let mut far = 0.0;
            for (i, p) in line.iter().enumerate() {
                if i > 0 {
                    let q = line[i - 1];
                    far += ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt();
                }
                for z in [0.0, s.thick] {
                    let own = uv(*p);
                    let at = match kind {
                        0 => [own[0] - z, own[1]],
                        1 => [own[0] + z, own[1]],
                        _ => [far + s.uv[0], z],
                    };
                    one.vert(v(p[0], p[1], -z), at, 0);
                }
            }
            for i in 0..line.len() as u32 - 1 {
                one.quad([2 * i, 2 * i + 2, 2 * i + 3, 2 * i + 1], edge);
            }
            // Pieces without a size go.
            let sized: Vec<bool> = one.q.iter().map(|q| one.face_normal(*q).len() > 1e-9).collect();
            one.keep(|i| sized[i]);
            if !one.q.is_empty() {
                g.add(one);
            }
        };
        // The height right at the edge, of the line that begins there.
        let column = |x: f64, e: f64| {
            let at = |f: &dyn Fn(f64) -> f64| 2.0 * f(x + e) - f(x + 2.0 * e);
            let (lo, hi) = (at(&foot), at(&top));
            breaks(ys.clone(), lo, hi.max(lo))
        };
        if s.sides.contains('l') && top(NEAR) - foot(NEAR) > NEAR {
            strip(column(0.0, NEAR).iter().map(|y| [0.0, *y]).collect(), 0);
        }
        if s.sides.contains('r') && top(w - NEAR) - foot(w - NEAR) > NEAR {
            strip(column(w, -NEAR).iter().rev().map(|y| [w, *y]).collect(), 1);
        }
        // Along a line with steps both heights of a step are corners.
        let along = |line: &[P2], level: f64, more: &[P2]| -> Vec<[f64; 2]> {
            let mut all: Vec<[f64; 2]> = xs.iter().map(|x| [*x, height(line, *x, level)]).collect();
            all.extend(more);
            for p in line {
                all.push([p[0].clamp(0.0, w), p[1]]);
            }
            let rank = |p: &[f64; 2]| line.iter().position(|q| q == p).unwrap_or(0);
            all.sort_by(|a, b| a[0].total_cmp(&b[0]).then(rank(a).cmp(&rank(b))));
            all.dedup_by(|b, a| (b[0] - a[0]).abs() < NEAR && (b[1] - a[1]).abs() < NEAR);
            all
        };
        if s.sides.contains('t') {
            strip(along(&s.top, h, &tops), 2);
        }
        if s.sides.contains('b') {
            strip(along(&s.foot, 0.0, &feet).into_iter().rev().collect(), 2);
        }
        if s.sides.contains('k') {
            let back = if s.back.is_empty() { edge } else { mat(&s.back)? };
            let mut other = Sheet { g: Geo::default(), known: HashMap::new(), uv: s.uv };
            // The same quads, seen from the other side.
            let front: Vec<([u32; 4], Mat)> =
                g.q.iter()
                    .copied()
                    .zip(g.m.iter().copied())
                    .filter(|(q, _)| q.iter().all(|i| g.isl[*i as usize] == 0))
                    .collect();
            for (q, _) in front {
                let p = q.map(|i| [g.p[i as usize].x, g.p[i as usize].y]);
                other.quad([p[3], p[2], p[1], p[0]], back);
            }
            let thick = s.thick;
            g.add(other.g.facing(-Z).moved(|p| p - Z * thick));
        }
    }
    if s.bend.abs() > 0.01 {
        let (r, half) = (s.bend, w / 2.0);
        g = g.moved(|p| {
            let (sin, cos) = ((p.x - half) / r).sin_cos();
            v(half + (r + p.z) * sin, p.y, (r + p.z) * cos - r)
        });
    }
    Ok(g.shaded(35.0).turned(s.rot).at(V::of(s.at)))
}

/// A moulding along walls: cornice, plinth, string course, gutter, skirting,
/// the edge of a gable.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Mold {
    pub at: P3,
    pub rot: P3,
    /// Where it runs, `[x, y, z]`: as the walls do, from left to right as
    /// seen from outside.
    pub p: Vec<P3>,
    /// Its section, `[out, up]`, from below round to above.
    pub s: Vec<P2>,
    /// The end meets the beginning.
    pub closed: bool,
    /// Left out: its height stays upright and it goes round corners. Given: it
    /// always looks this way and goes up and down, along a gable.
    pub face: Option<P3>,
    /// Its two ends are shut.
    pub caps: bool,
    /// Corners of the section sharper than this stay sharp, in degrees.
    pub sharp: f64,
    pub m: String,
    /// Where the unwrap begins.
    pub uv: P2,
    pub both: bool,
}

impl Default for Mold {
    fn default() -> Self {
        Self {
            at: [0.0; 3],
            rot: [0.0; 3],
            p: Vec::new(),
            s: Vec::new(),
            closed: false,
            face: None,
            caps: true,
            sharp: 32.0,
            m: "tone1".into(),
            uv: [0.0; 2],
            both: false,
        }
    }
}

pub(crate) fn mold(s: &Mold, mat: &dyn Fn(&str) -> Result<Mat, String>) -> Result<Geo, String> {
    let m = mat(&s.m)?;
    let mut p: Vec<V> = s.p.iter().map(|p| V::of(*p)).collect();
    p.dedup_by(|b, a| (*b - *a).len() < 1e-5);
    if s.closed && p.len() > 2 && (p[0] - p[p.len() - 1]).len() < 1e-5 {
        p.pop();
    }
    if p.len() < 2 || s.s.len() < 2 {
        return Err("a moulding needs a way and a section of two points or more".into());
    }
    let n = p.len();
    let legs = if s.closed { n } else { n - 1 };
    let way = |k: usize| (p[(k + 1) % n] - p[k % n]).unit();
    // Out of the wall and up, for each leg.
    let frame = |k: usize| -> (V, V) {
        let d = way(k);
        match s.face {
            Some(f) => {
                let out = V::of(f).unit();
                (out, out.cross(d).unit())
            }
            None => {
                let out = d.cross(Y).unit();
                (out, out.cross(d).unit())
            }
        }
    };
    // Where the section's points lie at corner `i`, as leg `k` brings them.
    let ring = |i: usize, k: usize| -> Vec<V> {
        let (d, (out, up)) = (way(k), frame(k));
        let other = if s.closed {
            Some(if i % n == k { (k + n - 1) % n } else { (k + 1) % n })
        } else if i == k {
            k.checked_sub(1)
        } else {
            (k + 1 < legs).then_some(k + 1)
        };
        let cut = other.map_or(d, |o| (d + way(o)).unit());
        let along = d.dot(cut);
        (s.s.iter())
            .map(|a| {
                let off = out * a[0] + up * a[1];
                // Along the leg to the plane where both meet.
                let t = if along > 0.15 { -off.dot(cut) / along } else { 0.0 };
                p[i % n] + off + d * t
            })
            .collect()
    };
    let mut high = vec![0.0];
    for w in s.s.windows(2) {
        let l = ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt();
        high.push(high[high.len() - 1] + l);
    }
    let mut g = Geo::default();
    let mut far = s.uv[0];
    for k in 0..legs {
        let (a, b) = (ring(k, k), ring(k + 1, k));
        let d = way(k);
        let long = (p[(k + 1) % n] - p[k]).len();
        let mut one = Geo::default();
        for (j, (a, b)) in a.iter().zip(&b).enumerate() {
            // A mitre is cut, not stretched.
            let u = |q: V| far + (q - p[k]).dot(d);
            one.vert(*a, [u(*a), high[j] + s.uv[1]], 0);
            one.vert(*b, [u(*b), high[j] + s.uv[1]], 0);
        }
        for j in 0..s.s.len() as u32 - 1 {
            one.quad([2 * j, 2 * j + 1, 2 * j + 3, 2 * j + 2], m);
        }
        g.add(one);
        far += long;
    }
    if s.caps && !s.closed {
        for (i, k, d) in [(0, 0, -way(0)), (n - 1, legs - 1, way(legs - 1))] {
            let mut line = ring(i, k);
            line.dedup_by(|b, a| (*b - *a).len() < 1e-6);
            if line.len() > 2 {
                g.add(crate::mesh::plate_of(&line, m).metred().facing(d));
            }
        }
    }
    Ok(g.shaded(s.sharp).turned(s.rot).at(V::of(s.at)))
}

/// A frame round an opening, or what fills it: window frames, panes, casings,
/// door panels, hood moulds. It is drawn as an opening in a wall is: its
/// origin is the middle of the opening's foot, it looks to `+z`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rim {
    pub at: P3,
    pub rot: P3,
    pub w: f64,
    pub h: f64,
    pub arch: f64,
    #[serde(deserialize_with = "crate::spec::flag")]
    pub point: bool,
    #[serde(deserialize_with = "crate::spec::flag")]
    pub round: bool,
    /// Its section, `[out, away from the opening]`, from the opening's side
    /// round. Below 0 it stands in the opening.
    pub s: Vec<P2>,
    /// Its foot is open: a door's casing.
    #[serde(deserialize_with = "crate::spec::flag")]
    pub open: bool,
    /// What fills it: glass, wood; empty: nothing. `pane` says where that
    /// begins, as the section does; left out: at the section's first point.
    pub fill: String,
    pub pane: Option<P2>,
    /// Its back is so far behind its front.
    pub thick: f64,
    pub m: String,
    pub sharp: f64,
    pub uv: P2,
    pub both: bool,
}

impl Default for Rim {
    fn default() -> Self {
        Self {
            at: [0.0; 3],
            rot: [0.0; 3],
            w: 1.0,
            h: 1.0,
            arch: 0.0,
            point: false,
            round: false,
            s: Vec::new(),
            open: false,
            fill: String::new(),
            pane: None,
            thick: 0.004,
            m: "tone1".into(),
            sharp: 32.0,
            uv: [0.0; 2],
            both: false,
        }
    }
}

impl Rim {
    /// Its line from the left foot over the top to the right one, or round.
    fn line(&self) -> Vec<P2> {
        let half = self.w / 2.0;
        let turns = |angle: f64, r: f64| {
            // Fine enough that nobody sees corners, near or on a large arch.
            ((angle.abs() / 0.27).max(angle.abs() * r / 0.22).ceil() as usize).clamp(2, 40)
        };
        let round = |c: P2, a: f64, b: f64, from: f64, to: f64| -> Vec<P2> {
            let n = turns(to - from, a.max(b));
            (0..=n)
                .map(|k| {
                    let (s, k) = mix(from, to, k as f64 / n as f64).sin_cos();
                    [c[0] + a * s, c[1] + b * k]
                })
                .collect()
        };
        let pi = std::f64::consts::PI;
        if self.round {
            // From its foot up the left side.
            let mut p = round([0.0, self.h / 2.0], half, self.h / 2.0, pi, 3.0 * pi);
            p.pop();
            return p;
        }
        let mut p = vec![[-half, 0.0]];
        let up = |q: P2| [q[0], q[1] + self.h];
        if self.arch <= 0.004 {
            p.push([-half, self.h]);
            p.push([half, self.h]);
        } else if self.point {
            let r = (half * half + self.arch * self.arch) / (2.0 * half);
            let top = ((half - r) / r).clamp(-1.0, 1.0).asin();
            // Each side is a piece of a circle round a place on the spring line.
            let left = round([r - half, 0.0], r, r, -pi / 2.0, top);
            p.extend(left.iter().map(|q| up(*q)));
            p.extend(left.iter().rev().skip(1).map(|q| up([-q[0], q[1]])));
        } else if self.arch > half * 1.001 {
            p.extend(round([0.0, 0.0], half, self.arch, -pi / 2.0, pi / 2.0).into_iter().map(up));
        } else {
            let r = (half * half + self.arch * self.arch) / (2.0 * self.arch);
            let a = (half / r).clamp(-1.0, 1.0).asin();
            p.extend(round([0.0, self.arch - r], r, r, -a, a).into_iter().map(up));
        }
        p.push([half, 0.0]);
        p
    }
}

/// A line moved away from what it goes round, its corners mitred.
fn moved(p: &[P2], closed: bool, away: f64) -> Vec<P2> {
    let n = p.len();
    let way = |a: P2, b: P2| {
        let l = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-9);
        [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
    };
    (0..n)
        .map(|i| {
            let after = (closed || i + 1 < n).then(|| way(p[i], p[(i + 1) % n]));
            let before = (closed || i > 0).then(|| way(p[(i + n - 1) % n], p[i]));
            let (a, b) = match (before, after) {
                (Some(a), Some(b)) => (a, b),
                (Some(a), None) | (None, Some(a)) => (a, a),
                _ => ([1.0, 0.0], [1.0, 0.0]),
            };
            // To the left of the way.
            let m = [-(a[1] + b[1]), a[0] + b[0]];
            let l = (m[0] * m[0] + m[1] * m[1]).sqrt().max(1e-9);
            let m = [m[0] / l, m[1] / l];
            let along = (m[0] * -a[1] + m[1] * a[0]).max(0.2);
            [p[i][0] + m[0] * away / along, p[i][1] + m[1] * away / along]
        })
        .collect()
}

pub(crate) fn rim(s: &Rim, mat: &dyn Fn(&str) -> Result<Mat, String>) -> Result<Geo, String> {
    if s.w < 0.002 || s.h + s.arch < 0.002 {
        return Err(format!("a rim round an opening {} by {}", s.w, s.h));
    }
    let line = s.line();
    let mut g = Geo::default();
    if s.s.len() > 1 {
        g = mold(
            &Mold {
                p: line.iter().map(|p| [p[0], p[1], 0.0]).collect(),
                s: s.s.clone(),
                closed: !s.open,
                face: Some([0.0, 0.0, 1.0]),
                sharp: s.sharp,
                m: s.m.clone(),
                uv: s.uv,
                ..Mold::default()
            },
            mat,
        )?;
    }
    if !s.fill.is_empty() {
        let m = mat(&s.fill)?;
        let [z, away] = s.pane.or(s.s.first().copied()).unwrap_or_default();
        let mut p = moved(&line, !s.open, away);
        if s.open {
            // It ends at the foot, however wide it is.
            let n = p.len();
            (p[0][1], p[n - 1][1]) = (0.0, 0.0);
        }
        // Column by column: the points above, and below them.
        let n = p.len();
        let columns: Vec<(P2, P2)> = if s.round {
            let half = n / 2;
            (0..=half).map(|k| (p[(half / 2 + k) % n], p[(half / 2 + n - k) % n])).collect()
        } else {
            p[1..n - 1].iter().map(|q| (*q, [q[0], p[0][1]])).collect()
        };
        for (z, front) in [(z, true), (z - s.thick, false)] {
            if !front && s.thick <= 0.0 {
                continue;
            }
            let mut one = Geo::default();
            for (a, b) in &columns {
                for q in [b, a] {
                    one.vert(v(q[0], q[1], z), [q[0] + s.uv[0], q[1] + s.uv[1]], 0);
                }
            }
            for k in 0..columns.len() as u32 - 1 {
                let [a, b, c, d] = [2 * k, 2 * k + 2, 2 * k + 3, 2 * k + 1];
                let same = |i: u32, j: u32| (one.p[i as usize] - one.p[j as usize]).len() < 1e-6;
                let mut q: Vec<u32> = Vec::new();
                for i in [a, b, c, d] {
                    if !q.iter().any(|j| same(i, *j)) {
                        q.push(i);
                    }
                }
                if !front {
                    q.reverse();
                }
                match q.as_slice() {
                    [a, b, c, d] => one.quad([*a, *b, *c, *d], m),
                    [a, b, c] => one.quad([*a, *b, *c, *c], m),
                    _ => {}
                }
            }
            g.add(one.shaded(30.0));
        }
    }
    Ok(g.turned(s.rot).at(V::of(s.at)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mat(name: &str) -> Result<Mat, String> {
        crate::parts::trim::mat(name)
    }

    fn area(g: &Geo, wanted: impl Fn(V) -> bool) -> f64 {
        (g.q.iter().map(|q| g.face_normal(*q)))
            .filter(|n| wanted(n.unit()))
            .map(|n| n.len() / 2.0)
            .sum()
    }

    /// Sides of quads that only one quad has, without those on the outline.
    fn open(g: &Geo, outline: impl Fn(V) -> bool) -> usize {
        let key = |p: V| [p.x, p.y, p.z].map(|c| (c * 4096.0).round() as i64);
        let mut n: HashMap<[[i64; 3]; 2], (usize, V)> = HashMap::new();
        for q in &g.q {
            for k in 0..4 {
                let (a, b) = (g.p[q[k] as usize], g.p[q[(k + 1) % 4] as usize]);
                let (x, y) = (key(a), key(b));
                if x != y {
                    let e = n.entry(if x < y { [x, y] } else { [y, x] }).or_default();
                    *e = (e.0 + 1, (a + b) * 0.5);
                }
            }
        }
        n.values().filter(|e| e.0 == 1 && !outline(e.1)).count()
    }

    fn house() -> Wall {
        Wall {
            w: 6.0,
            h: 3.0,
            m: "tone1".into(),
            holes: vec![
                Opening { x: 1.5, y: 0.9, w: 1.0, h: 1.4, deep: 0.1, ..Opening::default() },
                Opening {
                    x: 3.4,
                    y: 0.0,
                    w: 1.2,
                    h: 1.8,
                    arch: 0.6,
                    deep: 0.1,
                    ..Opening::default()
                },
                Opening {
                    x: 5.0,
                    y: 1.0,
                    w: 0.8,
                    h: 0.8,
                    round: true,
                    deep: 0.1,
                    ..Opening::default()
                },
            ],
            ..Wall::default()
        }
    }

    #[test]
    fn a_wall_has_its_openings_and_no_gaps() {
        let g = wall(&house(), &mat).unwrap();
        let face = area(&g, |n| n.z > 0.99);
        let half_round = std::f64::consts::PI * 0.36 / 2.0;
        let round = std::f64::consts::PI * 0.16;
        let right = 18.0 - 1.4 - (1.2 * 1.8 + half_round) - round;
        assert!((face - right).abs() < 0.03, "{face} is not {right}");
        // Sheet and linings are one skin: open only along the wall's own
        // edge and where the linings end.
        let edge = |p: V| p.x < 1e-3 || p.x > 5.999 || p.y < 1e-3 || p.y > 2.999 || p.z < -0.0999;
        assert_eq!(open(&g, edge), 0);
        // Its courses lie at their height.
        for (p, uv) in g.p.iter().zip(&g.uv).filter(|(p, _)| p.z > -1e-6 && p.y < 1.7) {
            assert!((p.y - uv[1]).abs() < 1e-6 || p.x > 2.7);
        }
    }

    #[test]
    fn linings_look_into_their_openings() {
        let mut s = house();
        s.holes.truncate(1);
        let g = wall(&s, &mat).unwrap();
        let mid = v(1.5, 1.6, -0.05);
        for q in g.q.iter().filter(|q| q.iter().any(|i| g.p[*i as usize].z < -1e-6)) {
            let at = q.iter().fold(V::default(), |a, i| a + g.p[*i as usize]) * 0.25;
            let n = g.face_normal(*q).unit();
            assert!(n.dot(mid - at) > 0.0, "{at:?} looks {n:?}");
        }
    }

    #[test]
    fn a_gable_ends_along_its_line_and_has_all_its_sides() {
        let s = Wall {
            w: 8.0,
            h: 3.0,
            top: vec![[0.0, 3.0], [4.0, 6.5], [8.0, 3.0]],
            thick: 0.3,
            sides: "lrtbk".into(),
            holes: vec![Opening {
                x: 4.0,
                y: 3.6,
                w: 0.9,
                h: 1.0,
                deep: 0.3,
                ..Opening::default()
            }],
            ..Wall::default()
        };
        let g = wall(&s, &mat).unwrap();
        let face = area(&g, |n| n.z > 0.99);
        assert!((face - (24.0 + 14.0 - 0.9)).abs() < 1e-6, "{face}");
        assert!((area(&g, |n| n.z < -0.99) - face).abs() < 1e-6);
        // Closed all round.
        assert_eq!(open(&g, |_| false), 0);
        // Everything looks outwards: it has a volume, and the right one.
        let volume: f64 = (g.q.iter())
            .flat_map(|q| [[0, 1, 2], [0, 2, 3]].map(|t| t.map(|k| g.p[q[k] as usize])))
            .map(|[a, b, c]| a.dot(b.cross(c)) / 6.0)
            .sum();
        assert!((volume - face * 0.3).abs() < 1e-6, "{volume}");
    }

    #[test]
    fn a_round_tower_closes_and_a_pointed_arch_has_a_point() {
        let r = 2.0;
        let around = std::f64::consts::TAU * r;
        let s = Wall {
            w: around,
            h: 5.0,
            bend: r,
            holes: vec![Opening {
                x: 3.0,
                y: 1.0,
                w: 0.8,
                h: 1.2,
                arch: 0.7,
                point: true,
                ..Opening::default()
            }],
            ..Wall::default()
        };
        let g = wall(&s, &mat).unwrap();
        let mid = v(around / 2.0, 0.0, -r);
        for p in &g.p {
            let d = v(p.x - mid.x, 0.0, p.z - mid.z).len();
            assert!((d - r).abs() < 1e-6);
        }
        // Its two ends meet.
        let ends: Vec<V> =
            g.p.iter().zip(&g.uv).filter(|(_, u)| u[0] < 1e-6).map(|a| *a.0).collect();
        assert!(ends.iter().all(|p| (p.x - mid.x).abs() < 1e-6 && p.z < -r * 1.9));
        let mut flat = s.clone();
        flat.bend = 0.0;
        let g = wall(&flat, &mat).unwrap();
        assert!(g.p.iter().any(|p| (*p - v(3.0, 2.9, 0.0)).len() < 1e-6));
    }

    #[test]
    fn what_does_not_fit_is_told() {
        let mut s = house();
        s.holes[0].x = 0.2;
        assert!(wall(&s, &mat).err().unwrap().contains("goes over the edge"));
        s.holes[0] = Opening { x: 1.5, y: 2.0, w: 1.0, h: 1.4, ..Opening::default() };
        assert!(wall(&s, &mat).is_err());
    }
    #[test]
    fn a_moulding_goes_round_corners_and_up_gables() {
        // Round a house of 4 by 3 metres, 0.2 out and 0.3 high.
        let s = Mold {
            p: vec![[-2.0, 0.0, 1.5], [2.0, 0.0, 1.5], [2.0, 0.0, -1.5], [-2.0, 0.0, -1.5]],
            s: vec![[0.0, 0.0], [0.2, 0.0], [0.2, 0.3], [0.0, 0.3]],
            closed: true,
            ..Mold::default()
        };
        let g = mold(&s, &mat).unwrap();
        assert_eq!(g.q.len(), 12);
        let far = |f: fn(V) -> f64| g.p.iter().fold(0.0f64, |a, p| a.max(f(*p).abs()));
        assert!((far(|p| p.x) - 2.2).abs() < 1e-9 && (far(|p| p.z) - 1.7).abs() < 1e-9);
        let out = area(&g, |n| n.z > 0.99 || n.z < -0.99 || n.x.abs() > 0.99);
        assert!((out - 0.3 * 2.0 * (4.4 + 3.4)).abs() < 1e-9, "{out}");
        assert!(area(&g, |n| n.y < -0.99) > 0.1 && area(&g, |n| n.y > 0.99) > 0.1);
        // Up a gable and down again: it stays on its wall.
        let s = Mold {
            p: vec![[-2.0, 0.0, 0.0], [0.0, 1.5, 0.0], [2.0, 0.0, 0.0]],
            s: vec![[0.0, 0.0], [0.1, 0.0], [0.1, 0.2], [0.0, 0.2]],
            face: Some([0.0, 0.0, 1.0]),
            ..Mold::default()
        };
        let g = mold(&s, &mat).unwrap();
        assert!(g.p.iter().all(|p| p.z > -1e-9 && p.z < 0.1 + 1e-9));
        assert!(g.p.iter().any(|p| p.x.abs() < 1e-9 && (p.y - 1.75).abs() < 1e-9));
        assert_eq!(open(&g, |p| p.z < 1e-6), 0);
        assert!(g.q.iter().all(|q| g.face_normal(*q).unit().z > -1e-6));
    }

    #[test]
    fn a_rim_follows_its_opening_and_its_pane_fills_it() {
        let arch = |s: Vec<P2>, open: bool| Rim {
            w: 1.2,
            h: 1.8,
            arch: 0.6,
            s,
            open,
            fill: "glass".into(),
            pane: Some([-0.02, -0.05]),
            ..Rim::default()
        };
        let s = arch(vec![[-0.05, 0.0], [-0.05, -0.05], [0.0, -0.05], [0.0, 0.0]], false);
        let g = rim(&s, &mat).unwrap();
        let pi = std::f64::consts::PI;
        let whole = 1.2 * 1.8 + pi * 0.36 / 2.0;
        let pane = 1.1 * 1.75 + pi * 0.55 * 0.55 / 2.0;
        // Its front, and the pane in it.
        let front = area(&g, |n| n.z > 0.99);
        assert!((front - whole).abs() < 0.02, "{front} is not {whole}");
        let glass = g.q.iter().zip(&g.m).filter(|(_, m)| **m == Mat::Glass);
        let glass: f64 = glass.map(|(q, _)| g.face_normal(*q).len() / 2.0).sum();
        assert!((glass - 2.0 * pane).abs() < 0.03, "{glass} is not twice {pane}");
        // Open below: no moulding on the threshold, the pane goes down to it.
        let g =
            rim(&arch(vec![[0.0, 0.0], [0.03, 0.0], [0.03, 0.1], [0.0, 0.1]], true), &mat).unwrap();
        let (lo, hi) = g.p.iter().fold((9.0f64, -9.0f64), |a, p| (a.0.min(p.x), a.1.max(p.x)));
        assert!((lo + 0.7).abs() < 1e-6 && (hi - 0.7).abs() < 1e-6);
        assert!(g.p.iter().all(|p| p.y > -1e-9));
        // Round and pointed ones close too.
        for (point, round, a) in
            [(false, true, 0.0), (true, false, 0.9), (false, false, 0.12), (false, false, 0.0)]
        {
            let s = Rim {
                point,
                round,
                arch: a,
                w: 1.0,
                h: 1.0,
                s: vec![[0.0, 0.0], [0.02, 0.0], [0.02, 0.05]],
                fill: "wood".into(),
                ..Rim::default()
            };
            let g = rim(&s, &mat).unwrap();
            let n = area(&g, |n| n.z > 0.99);
            let hole = if round { pi / 4.0 } else { 1.0 };
            assert!(n > hole, "{n}");
        }
    }

    #[test]
    fn a_mouldings_end_is_exactly_its_section() {
        // A cornice that steps in and out.
        let s = vec![
            [0.0, 0.0],
            [0.09, 0.0],
            [0.1, 0.03],
            [0.13, 0.05],
            [0.2, 0.06],
            [0.2, 0.1],
            [0.22, 0.11],
            [0.235, 0.15],
            [0.0, 0.17],
        ];
        let n = s.len();
        let whole = (0..n)
            .map(|i| s[i][0] * s[(i + 1) % n][1] - s[(i + 1) % n][0] * s[i][1])
            .sum::<f64>()
            .abs()
            / 2.0;
        let g =
            mold(&Mold { p: vec![[0.0; 3], [2.0, 0.0, 0.0]], s, ..Mold::default() }, &mat).unwrap();
        for way in [1.0, -1.0] {
            let end = area(&g, |n| n.x * way > 0.99);
            assert!((end - whole).abs() < 1e-9, "{end} is not {whole}");
        }
    }
}
