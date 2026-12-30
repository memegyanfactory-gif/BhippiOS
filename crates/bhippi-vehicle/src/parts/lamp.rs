//! Lamps with something in them, and grilles.
//!
//! A lamp is a room behind a clear cover: a black lip, steps leading down,
//! a wall of cut mirror facets, and in it projectors, light guides and
//! cells. Nothing in it crosses anything else: guides run round the
//! projectors and keep clear of the cover and the walls.

use std::f64::consts::{PI, TAU};

use crate::Light;
use crate::master::Master;
use crate::math::*;
use crate::mats::Mat;
use crate::mesh::*;
use crate::panel::{End, Net};
use crate::parts::trim::{mat, outward};
use crate::shop::{Cloth, Shop, Signals, quarters};
use crate::spec::{Item, Side};

/// Three ways: right, up and forward as something looking along `dir` sees
/// them from the front.
pub(crate) struct Aim {
    pub right: V,
    pub up: V,
    pub dir: V,
}

impl Aim {
    pub fn new(dir: V) -> Aim {
        let dir = dir.unit();
        let up = if dir.y.abs() > 0.8 { Z } else { Y };
        let right = up.cross(dir).unit();
        Aim { right, up: dir.cross(right).unit(), dir }
    }
    /// From a lathe's axes: X out.
    pub fn lathe(&self, at: V, p: V) -> V {
        at + self.dir * p.x + self.right * p.y + self.up * p.z
    }
    pub fn face(&self, at: V, p: V) -> V {
        at + self.right * p.x + self.up * p.y + self.dir * p.z
    }
}

pub(crate) struct LampShape<'a> {
    pub c: &'a str,
    pub dir: V,
    pub depth: f64,
    pub cover: Mat,
    pub house: Mat,
    pub items: &'a [Item],
    pub on: Option<&'a str>,
    /// Size of the cover's quads.
    pub quad: f64,
    /// It stands free in a wider opening: its walls are seen from outside too.
    pub shell: bool,
}

type P2 = [f64; 2];

/// How wide the black lip and the steps behind it are, in a large lamp.
const LIP: f64 = 0.0092;
/// The brim round a projector's lens, in lenses.
pub(crate) const BRIM: f64 = 1.27;
/// How much wider than its light a guide's trough is, on each side.
const SIDE: f64 = 0.0036;

fn far(a: P2, b: P2) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// The room behind a cover, with its ways to find a place.
struct Room<'a> {
    aim: Aim,
    cloth: &'a Cloth,
    /// The middle of the cover.
    c: V,
    /// The outline as seen along `aim`; not its side on the vehicle's middle.
    edge: Vec<[P2; 2]>,
    /// How wide the black lip and the steps are.
    lip: f64,
    /// Which side lies on the vehicle's middle.
    middle: Option<usize>,
    /// How deep the rear wall lies.
    deep: f64,
    tubs: Vec<Tub>,
    /// Its cover is coloured.
    tinted: bool,
}

/// Something round that stands in a lamp.
struct Tub {
    q: P2,
    at: V,
    /// Its lens or ring, and all of it.
    r: f64,
    out: f64,
    /// It looks along the lamp's way, and has the wall behind it.
    solid: bool,
    /// How far its bowl reaches back.
    back: f64,
}

impl Room<'_> {
    fn flat(&self, p: V) -> P2 {
        let d = p - self.c;
        [d.dot(self.aim.right), d.dot(self.aim.up)]
    }
    fn cover(&self, a: P2) -> (V, V) {
        self.cloth.at(a[0], a[1])
    }
    fn on_middle(&self, p: V) -> bool {
        self.middle.is_some() && p.x.abs() < 1e-6
    }
    /// A place `d` behind the cover along the lamp's way.
    fn back(&self, a: P2, d: f64) -> V {
        let p = self.cover(a).0;
        let q = p - self.aim.dir * d;
        if self.on_middle(p) { v(0.0, q.y, q.z) } else { q }
    }
    /// A place `d` under the cover, square to it, and the way it faces.
    fn under(&self, a: P2, d: f64) -> (V, V) {
        let (p, n) = self.cover(a);
        let q = p - n * d;
        if self.on_middle(p) { (v(0.0, q.y, q.z), v(0.0, n.y, n.z).unit()) } else { (q, n) }
    }
    /// The (u, v) that is seen at `q`, looking for it from `a`.
    fn find(&self, q: P2, mut a: P2) -> P2 {
        const E: f64 = 0.004;
        for _ in 0..7 {
            let at = |u: f64, w: f64| self.flat(self.cover([u, w]).0);
            let (u, w) = (a[0].clamp(E, 1.0 - E), a[1].clamp(E, 1.0 - E));
            let p = at(a[0], a[1]);
            let (l, r, d, t) = (at(u - E, a[1]), at(u + E, a[1]), at(a[0], w - E), at(a[0], w + E));
            let ju = [(r[0] - l[0]) / (2.0 * E), (r[1] - l[1]) / (2.0 * E)];
            let jw = [(t[0] - d[0]) / (2.0 * E), (t[1] - d[1]) / (2.0 * E)];
            let det = ju[0] * jw[1] - ju[1] * jw[0];
            if det.abs() < 1e-9 {
                break;
            }
            let o = [q[0] - p[0], q[1] - p[1]];
            let du = (o[0] * jw[1] - o[1] * jw[0]) / det;
            let dw = (ju[0] * o[1] - ju[1] * o[0]) / det;
            a = [
                (a[0] + du.clamp(-0.3, 0.3)).clamp(0.0, 1.0),
                (a[1] + dw.clamp(-0.3, 0.3)).clamp(0.0, 1.0),
            ];
        }
        a
    }
    /// How far a place is from the outline, and the way inward.
    fn inward(&self, q: P2) -> (f64, P2) {
        let mut best = (f64::MAX, [0.0, 0.0]);
        for [a, b] in &self.edge {
            let ab = [b[0] - a[0], b[1] - a[1]];
            let l = ab[0] * ab[0] + ab[1] * ab[1];
            let t =
                (((q[0] - a[0]) * ab[0] + (q[1] - a[1]) * ab[1]) / l.max(1e-14)).clamp(0.0, 1.0);
            let near = [a[0] + ab[0] * t, a[1] + ab[1] * t];
            let d = far(q, near);
            if d < best.0 {
                best = (d, [(q[0] - near[0]) / d.max(1e-9), (q[1] - near[1]) / d.max(1e-9)]);
            }
        }
        best
    }
    /// A place this far in from the outline, in metres, as (u, v).
    fn inner(&self, a: P2, far: f64) -> P2 {
        let k = |t: f64, size: f64, lo: bool, hi: bool| {
            let d = (far / size.max(1e-6)).min(0.3);
            mix(if lo { d } else { 0.0 }, if hi { 1.0 - d } else { 1.0 }, t)
        };
        let m = self.middle;
        [
            k(a[0], self.cloth.size[0], m != Some(3), m != Some(1)),
            k(a[1], self.cloth.size[1], m != Some(0), m != Some(2)),
        ]
    }
    /// How much deeper the wall must lie here to pass behind what is round.
    fn sink(&self, a: P2) -> f64 {
        let p = self.cover(a).0;
        let q = self.flat(p);
        (self.tubs.iter().filter(|t| t.solid))
            .map(|t| {
                let d = (p - t.at).dot(self.aim.dir) + 0.006 + t.back;
                (d - self.deep).max(0.0) * (1.0 - smooth(t.out + 0.004, t.out + 0.026, far(q, t.q)))
            })
            .fold(0.0, f64::max)
    }
}

/// Parts of a lamp: smooth ones, and ones cut into flat facets.
#[derive(Default)]
pub(crate) struct Made {
    pub soft: Geo,
    pub cut: Geo,
}

pub(crate) fn lamp(shop: &Shop, l: &LampShape<'_>) -> Result<Geo, String> {
    let d = shop.line(l.c)?;
    let on: &Master = shop.master(Some(l.on.unwrap_or(&d.on)))?;
    let aim = Aim::new(l.dir);
    let sides = quarters(d, on, aim.dir)?;
    let cloth = Cloth::new(&sides, on);
    let clear = matches!(l.cover, Mat::Lens | Mat::LensRed | Mat::LensAmber);
    let mut ends = [End::Gap; 4];
    let mut middle = None;
    if !d.closed {
        let k = (0..4).find(|k| sides[*k].p.iter().all(|p| p.x.abs() < 1e-6)).unwrap_or(3);
        ends[k] = End::Middle;
        middle = Some(k);
    }
    let cover = Net {
        on,
        sides: sides.clone(),
        ends,
        holes: Vec::new(),
        // A small one is as round as a large one.
        size: l.quad.min((cloth.size[0].max(cloth.size[1]) / 14.0).max(0.004)),
        // A lamp's cover is printed black along its edge.
        rim: if clear && cloth.size[1] > 0.045 { Some((0.0055, Mat::Frit)) } else { None },
        mat: l.cover,
        gap: 0.003,
        roll: [0.003, 0.010],
        lift: 0.0,
        guides: Vec::new(),
        soft: Vec::new(),
        rows: false,
        turns: Default::default(),
        joined: Default::default(),
        back: None,
    };
    // The cover of a lamp across the middle is whole already.
    let whole = cover.build()?;
    let border = |s: usize, t: f64| -> P2 {
        match s {
            0 => [t, 0.0],
            1 => [1.0, t],
            2 => [1.0 - t, 1.0],
            _ => [0.0, 1.0 - t],
        }
    };
    let c =
        cloth.at(0.5, 0.5).0.lerp(cloth.at(if middle == Some(3) { 0.0 } else { 0.5 }, 0.5).0, 0.5);
    // Small lamps have smaller steps.
    let k = (cloth.size[1] / 0.09).clamp(0.25, 1.0);
    let mut room = Room {
        aim,
        cloth: &cloth,
        c,
        edge: Vec::new(),
        lip: LIP * k,
        middle,
        deep: l.depth,
        tubs: Vec::new(),
        tinted: clear && l.cover != Mat::Lens,
    };
    for s in (0..4).filter(|s| middle != Some(*s)) {
        let p: Vec<P2> =
            (0..=40).map(|i| room.flat(room.cover(border(s, i as f64 / 40.0)).0)).collect();
        room.edge.extend(p.windows(2).map(|w| [w[0], w[1]]));
    }
    let mut ways = Vec::new();
    if clear {
        plan(&mut room, l.items, &mut ways)?;
    }
    let room = room;
    let deep = room.deep;
    let red = l.cover == Mat::LensRed;
    let facet = if red || matches!(l.house, Mat::Chrome | Mat::Reflector) {
        Mat::Crystal
    } else {
        Mat::Smoke
    };
    let (wall, line) = if clear { (Mat::Gloss, Mat::Satin) } else { (l.house, l.house) };
    let steps = [
        (0.0, 0.004, wall),
        (0.0036 * k, 0.006, wall),
        (0.0043 * k, 0.010, wall),
        (0.0048 * k, mix(0.010, deep, 0.40), line),
        (0.0063 * k, mix(0.011, deep, 0.41), wall),
        (0.0069 * k, mix(0.011, deep, 0.74), wall),
        (0.0086 * k, mix(0.012, deep, 0.76), wall),
        (LIP * k, deep, wall),
    ];
    // From the front, all of it faces the cover. Each strip is turned as a
    // whole: where a lamp runs round a corner of the body, some of its facets
    // look away from there.
    let eye = c + room.aim.dir * (deep * 4.0).max(0.2);
    let towards = |g: Geo| -> Geo {
        let seen = |q: &[u32; 4]| g.face_normal(*q).dot((eye - g.p[q[0] as usize]).unit());
        let sum: f64 = g.q.iter().map(seen).sum();
        if sum < 0.0 { g.flipped() } else { g }
    };
    let mut made = Made::default();
    let mut house = Geo::default();
    for s in (0..4).filter(|s| middle != Some(*s)) {
        let n = if s % 2 == 0 { 44 } else { 14 };
        let mut side = grid(n, steps.len() - 1, l.house, |i, j| {
            let (far, d, _) = steps[j];
            let a = room.inner(border(s, i as f64 / n as f64), far);
            let d = d.min(deep);
            let m = room.cover(a).1;
            room.back(a, d + room.sink(a) * (d / deep.max(1e-6)).powi(2)) - m * 0.002
        });
        for (q, m) in side.m.iter_mut().enumerate() {
            *m = steps[q / n].2;
        }
        house.add(towards(side));
    }
    made.soft.add(house);
    // The rear wall is cut like a jewel: rows of small pyramids of mirror.
    let half = |s: f64, top: usize| ((s / 0.0098).round() as usize).clamp(3, top) * 2;
    let (nu, nv) = if clear { (half(cloth.size[0], 60), half(cloth.size[1], 16)) } else { (12, 6) };
    let rear = grid(nu, nv, if clear { facet } else { l.house }, |i, j| {
        let a = room.inner([i as f64 / nu as f64, j as f64 / nv as f64], LIP * k);
        let up = if clear && i % 2 == 1 && j % 2 == 1 { 0.0027 } else { 0.0 };
        room.back(a, deep + room.sink(a) - up)
    });
    if clear {
        made.cut.add(towards(rear))
    } else {
        made.soft.add(towards(rear))
    }
    if l.shell {
        for s in (0..4).filter(|s| middle != Some(*s)) {
            let n = if s % 2 == 0 { 22 } else { 10 };
            let full = l.depth.max(deep);
            let wall = grid(n, 2, l.house, |i, j| {
                let d = full * [0.02, 0.45, 1.0][j];
                let p = room.back(border(s, i as f64 / n as f64), d);
                let o = c - room.aim.dir * d;
                o + (p - o) * (1.0 - 0.12 * d / full) + (p - o).unit() * 0.003
            });
            let out: f64 = (wall.q.iter())
                .map(|q| {
                    let p = wall.p[q[0] as usize] - c;
                    wall.face_normal(*q).dot(p - room.aim.dir * p.dot(room.aim.dir))
                })
                .sum();
            made.soft.add(if out < 0.0 { wall.flipped() } else { wall });
        }
        let full = l.depth.max(deep);
        let rear = grid(20, 6, l.house, |i, j| {
            let a = [i as f64 / 20.0, j as f64 / 6.0];
            let o = c - room.aim.dir * full;
            let p = room.back(a, full);
            // Bulged a little, as moulded covers are.
            let up = (1.0 - (2.0 * a[0] - 1.0).powi(4)) * (1.0 - (2.0 * a[1] - 1.0).powi(4));
            o + (p - o) * 0.88 + (p - o).unit() * 0.003 - room.aim.dir * (0.008 * up)
        });
        let sum: f64 = rear.q.iter().map(|q| rear.face_normal(*q).dot(room.aim.dir)).sum();
        made.soft.add(if sum > 0.0 { rear.flipped() } else { rear });
    }
    let mut lights = Vec::new();
    let mut tub = room.tubs.iter();
    let mut way = ways.iter();
    for it in l.items {
        item(it, &room, &mut tub, &mut way, &ways, &mut made, &mut lights, shop.signals)?;
    }
    let mut g = made.soft.shaded(42.0);
    g.add(made.cut.shaded(2.0));
    // At a corner of the body the housing would come out through the panel
    // beside the lamp.
    for p in &mut g.p {
        let (at, face) = on.snap(*p);
        let out = *p - at;
        let over = out.dot(face);
        if over > -0.0015 && over < 0.12 && (out - face * over).len() < 0.01 {
            *p = at - face * 0.0015;
        }
    }
    if middle.is_some() {
        g = g.both();
        let other: Vec<Light> = lights.iter().map(Light::mirrored).collect();
        lights.extend(other);
    } else {
        let other: Vec<Light> = lights.iter().map(Light::mirrored).collect();
        lights.extend(other);
    }
    shop.lights.borrow_mut().extend(lights);
    g.add(whole);
    Ok(g)
}

/// A light guide's way through the lamp: places on the cover, how far under
/// it the guide's foot lies, how high it stands.
struct Way {
    a: Vec<P2>,
    q: Vec<P2>,
    w: f64,
    foot: f64,
    high: f64,
}

fn round(it: &Item) -> bool {
    matches!(it.i.as_str(), "projector" | "bulb" | "ring")
}

/// Finds a place for everything: no part may cross another.
fn plan(room: &mut Room<'_>, items: &[Item], ways: &mut Vec<Way>) -> Result<(), String> {
    let guide = |it: &Item| matches!(it.i.as_str(), "led" | "bar");
    // Guides first, clear of the walls only.
    let mut laid = Vec::new();
    for it in items.iter().filter(|i| guide(i)) {
        if it.p.len() < 2 {
            return Err("a light strip needs two points or more in `p`".into());
        }
        laid.push(lay(room, it)?);
    }
    for it in items.iter().filter(|i| round(i)) {
        let (p, _) = room.cover(it.at);
        let q = room.flat(p);
        // A ring round a lens, and one that stands alone.
        let (grow, extra) = match it.i.as_str() {
            "projector" => (BRIM, 0.0),
            "bulb" => (1.05, 0.0),
            _ => (1.0, it.w / 2.0),
        };
        let mut free = room.inward(q).0 - room.lip - 0.0005;
        for w in &laid {
            let near = w.q.iter().map(|o| far(*o, q)).fold(f64::MAX, f64::min);
            free = free.min(near - w.w / 2.0 - SIDE - 0.0012);
        }
        let r = it.r.min(((free - extra) / grow).max(it.r * 0.60));
        let out = r * grow + extra;
        // Behind the cover everywhere, however much that leans.
        let mut d = it.d;
        for j in 0..=16 {
            for i in 0..=32 {
                let s = room.cover([i as f64 / 32.0, j as f64 / 16.0]).0;
                let t = far(room.flat(s), q);
                if t < out + 0.004 {
                    let front = if it.i == "projector" && t < r {
                        0.43 * r * (1.0 - (t / r).powi(2)).max(0.3)
                    } else if it.i == "projector" {
                        0.13 * r
                    } else {
                        0.012
                    };
                    d = d.max((p - s).dot(room.aim.dir) + front + 0.005);
                }
            }
        }
        let back = if it.i == "bulb" { r * 0.64 } else { 0.0 };
        let at = p - room.aim.dir * d;
        room.tubs.push(Tub { q, at, r, out, solid: it.i != "ring", back });
    }
    // Then once more, round the projectors.
    for it in items.iter().filter(|i| guide(i)) {
        ways.push(lay(room, it)?);
    }
    let mut deep: f64 = 0.020;
    for w in ways.iter() {
        deep = deep.max(w.foot + 0.013);
    }
    for it in items {
        deep = deep.max(match it.i.as_str() {
            "cells" => it.d + 0.013,
            "block" => it.d + 0.006,
            _ => 0.0,
        });
    }
    for t in &room.tubs {
        let d = (room.c - t.at).dot(room.aim.dir);
        let own = (room.cover(room.find(t.q, [0.5, 0.5])).0 - t.at).dot(room.aim.dir);
        deep = deep.max(own.min(d.max(own)) + 0.004);
    }
    room.deep = deep;
    Ok(())
}

/// Lays a guide: evenly spaced places that keep clear of walls and tubs.
fn lay(room: &Room<'_>, it: &Item) -> Result<Way, String> {
    let p: Vec<V> = it.p.iter().map(|a| v(a[0], a[1], 0.0)).collect();
    // On the outline itself nothing tells which way is in: begin inside it.
    let edge = |s: usize| if room.middle == Some(s) { 0.0 } else { 0.02 };
    let uv: Vec<P2> = spline(&p, &[], false, 12)
        .iter()
        .map(|a| [a.x.clamp(edge(3), 1.0 - edge(1)), a.y.clamp(edge(0), 1.0 - edge(2))])
        .collect();
    let seen: Vec<P2> = uv.iter().map(|a| room.flat(room.cover(*a).0)).collect();
    let line = Line::new(seen.iter().map(|q| v(q[0], q[1], 0.0)).collect());
    let n = ((line.length() / 0.0054).round() as usize).clamp(8, 180);
    let mut q: Vec<P2> = line.even(n).iter().map(|p| [p.x, p.y]).collect();
    let mut a: Vec<P2> = (q.iter())
        .map(|q| {
            let k = (0..seen.len()).min_by(|i, j| far(seen[*i], *q).total_cmp(&far(seen[*j], *q)));
            uv[k.unwrap_or(0)]
        })
        .collect();
    let still: Vec<bool> =
        (0..=n).map(|k| (k == 0 || k == n) && room.on_middle(room.cover(a[k]).0)).collect();
    let need = it.w / 2.0 + if it.w > 0.0055 { SIDE + 0.0004 } else { 0.0024 };
    // What is in the way pushes it aside; the push spreads along the guide,
    // so that it keeps its own shape and runs round things in one sweep.
    let first = q.clone();
    let mut push = vec![[0.0f64; 2]; n + 1];
    for pass in 0..90 {
        for k in 0..=n {
            q[k] = [first[k][0] + push[k][0], first[k][1] + push[k][1]];
            if still[k] {
                continue;
            }
            let (e, way) = room.inward(q[k]);
            let gap = room.lip + need - e;
            if gap > 0.0 {
                push[k] = [push[k][0] + way[0] * gap * 0.7, push[k][1] + way[1] * gap * 0.7];
            }
            for t in &room.tubs {
                let d = far(q[k], t.q).max(1e-6);
                let gap = t.out + need + 0.0008 - d;
                if gap > 0.0 {
                    for i in 0..2 {
                        push[k][i] += (q[k][i] - t.q[i]) / d * gap * 0.8;
                    }
                }
            }
        }
        if pass < 84 {
            for _ in 0..4 {
                let old = push.clone();
                for k in 0..=n {
                    if still[k] {
                        continue;
                    }
                    let (a, b) = (old[k.saturating_sub(1)], old[(k + 1).min(n)]);
                    for i in 0..2 {
                        push[k][i] = mix(old[k][i], (a[i] + b[i]) / 2.0, 0.5);
                    }
                }
            }
        }
        // An end on the vehicle's middle stays there, level with the rest.
        for (k, next) in [(0, 1), (n, n - 1)] {
            if still[k] {
                push[k] = [0.0, push[next][1]];
            }
        }
    }
    // Where the lamp gets too narrow for it, the guide ends.
    let fits: Vec<bool> = (0..=n)
        .map(|k| still[k] || room.inward(q[k]).0 > room.lip * 0.55 + it.w / 2.0 + 0.0015)
        .collect();
    let (mut best, mut from) = ((0, 0), 0);
    for k in 0..=n + 1 {
        if fits.get(k) != Some(&true) {
            if k - from > best.1 - best.0 {
                best = (from, k);
            }
            from = k + 1;
        }
    }
    let (lo, hi) = if best.1 - best.0 >= 6 { best } else { (0, n + 1) };
    for k in lo..hi {
        a[k] = room.find(q[k], a[k]);
        if let Some(s) = room.middle.filter(|_| still[k]) {
            a[k][usize::from(s % 2 == 0)] = if s == 1 || s == 2 { 1.0 } else { 0.0 };
        }
    }
    let foot = it.d.max(0.012) + 0.003;
    let high = it.size[1].min(foot - 0.0065).min(it.w * 1.3).max(0.003);
    Ok(Way { a: a[lo..hi].to_vec(), q: q[lo..hi].to_vec(), w: it.w, foot, high })
}

/// A strip of rings along a guide; `odd` moves every other ring's points.
fn along(at: &[(V, V)], dir: V, section: &[[f64; 3]], m: &[Mat]) -> Geo {
    let n = at.len() - 1;
    let mut g = grid(section.len() - 1, n, m[0], |i, j| {
        let (p, up) = at[j];
        let mut t = (at[(j + 1).min(n)].0 - at[j.saturating_sub(1)].0).unit();
        if (j == 0 || j == n) && p.x.abs() < 1e-7 {
            // It goes on straight across the vehicle's middle.
            t = v(t.x.signum(), 0.0, 0.0);
        }
        let side = up.cross(t).unit();
        let side = if side.len() < 0.5 { dir.cross(t).unit() } else { side };
        let up = t.cross(side).unit();
        let [x, y, z] = section[i];
        p + side * (x + if j % 2 == 1 { z } else { 0.0 }) + up * y
    });
    let k = section.len() - 1;
    for (q, x) in g.m.iter_mut().enumerate() {
        *x = m[(q % k).min(m.len() - 1)];
    }
    g
}

/// What the light of an item does: as the settings say, or as its place,
/// its kind and its colour tell.
fn task(it: &Item, m: Mat, aim: &Aim, s: Signals) -> Result<Mat, String> {
    if !it.f.is_empty() {
        return mat(&format!("lamp_{}", it.f.replace('+', "_")));
    }
    let d = aim.dir;
    let (aside, rear) = (d.z.abs() < d.x.abs(), d.z < 0.0);
    let line = matches!(it.i.as_str(), "led" | "bar" | "ring");
    Ok(match m {
        Mat::LedAmber if aside => Mat::LampMarker,
        Mat::LedAmber => Mat::LampTurn,
        Mat::LedRed if !line => Mat::LampBrake,
        Mat::LedRed if aside || it.w < 0.0056 => Mat::LampTail,
        Mat::LedRed => match (s.turn[1], s.brake) {
            (false, false) => Mat::LampTailBrakeTurn,
            (false, true) => Mat::LampTailTurn,
            (true, false) => Mat::LampTailBrake,
            (true, true) => Mat::LampTail,
        },
        Mat::LedWhite | Mat::Bulb if rear => Mat::LampReverse,
        Mat::LedWhite if line && !s.turn[0] && !aside => Mat::LampDayTurn,
        Mat::LedWhite if line => Mat::LampDay,
        Mat::LedWhite => Mat::LampBeam,
        Mat::Bulb => Mat::LampBulb,
        m => m,
    })
}

/// How much of a rear strip is the indicator, at its outer end.
const BLINKS: f64 = 0.45;

/// When its turn comes in a signal, at `s` of the way outwards: the strips
/// in front do it over their whole length, those at the rear at the end.
fn phase(m: Mat, s: f64) -> f64 {
    let red = m.lamp().iter().any(|g| matches!(g.0, "tail" | "brake"));
    let t = if red { (s - (1.0 - BLINKS)) / BLINKS } else { s };
    if t < -1e-9 { -1.0 } else { t.clamp(0.0, 1.0) }
}

/// Whether a line of places runs towards the middle of the vehicle.
fn inwards(p: &[V]) -> bool {
    p[p.len() - 1].x.abs() < p[0].x.abs() - 1e-6
}

/// The lights one lamp gives, for each thing it can do.
pub(crate) fn shine(out: &mut Vec<Light>, kind: &'static str, m: Mat, p: &[V], r: f64, dir: V) {
    for (does, _) in m.lamp() {
        let part: Vec<V> = if *does == "turn" && p.len() > 2 {
            let n = p.len() - 1;
            let back = inwards(p);
            (0..=n)
                .filter(|i| {
                    let s = *i as f64 / n as f64;
                    phase(m, if back { 1.0 - s } else { s }) >= 0.0
                })
                .map(|i| p[i])
                .collect()
        } else {
            p.to_vec()
        };
        if !part.is_empty() {
            out.push(Light::new(kind, does, &part, r, dir));
        }
    }
}

/// The light of the indicator in a mirror's shell, on both sides: a strip
/// that says for each of its points how far along it lies.
pub(crate) fn repeater(mirror: &Geo) -> Vec<Light> {
    let mut on = vec![false; mirror.p.len()];
    for (q, _) in mirror.q.iter().zip(&mirror.m).filter(|(_, m)| **m == Mat::LampTurn) {
        q.iter().for_each(|i| on[*i as usize] = true);
    }
    // The middle of the points a third of the way apart.
    let place = |s: f64| -> Option<V> {
        let near = |i: &usize| on[*i] && (mirror.uv[*i][0] - s).abs() < 0.03;
        let of: Vec<V> = (0..on.len()).filter(near).map(|i| mirror.p[i]).collect();
        (!of.is_empty())
            .then(|| of.iter().fold(V::default(), |a, p| a + *p) * (1.0 / of.len() as f64))
    };
    let line: Vec<V> = (0..4).filter_map(|k| place(f64::from(k) / 3.0)).collect();
    if line.len() < 2 {
        return Vec::new();
    }
    let light = Light::new("strip", "turn", &line, 0.004, v(0.6, 0.0, 0.8));
    vec![light.mirrored(), light]
}

/// A projector: a black tub, cut mirror facets, a thick lens with a silver
/// bowl behind it, the shutter that cuts its beam off, and the light.
pub(crate) fn projector(made: &mut Made, aim: &Aim, at: V, r: f64, color: Mat, light: Mat) {
    let put = |g: Geo| g.moved(|p| aim.lathe(at, p));
    // A black tub with a flat brim, sunk into the wall behind it.
    let foot = (r * 0.4).max(0.014);
    let tub = [
        (-foot, r * (BRIM - 0.005)),
        (r * 0.095, r * BRIM),
        (r * 0.13, r * (BRIM - 0.014)),
        (r * 0.13, r * (BRIM - 0.045)),
        (r * 0.105, r * (BRIM - 0.060)),
    ];
    made.soft.add(put(lathe(&tub, 40, Mat::Gloss)));
    // Round the lens, two rows of cut mirror facets.
    let n = 32;
    let cone = grid(n, 2, Mat::Crystal, |i, j| {
        let odd = (i % n) % 2 == 1;
        let (x, q) = match j {
            0 => (0.105, BRIM - 0.060),
            1 => (if odd { 0.040 } else { -0.005 }, if odd { 1.150 } else { 1.122 }),
            _ => (-0.055, 1.066),
        };
        let a = (i % n) as f64 / n as f64 * TAU;
        v(x * r, q * r * a.cos(), q * r * a.sin())
    });
    made.cut.add(put(cone.looking(X)));
    // The lens' own ring.
    let ring = [
        (-r * 0.07, r * 1.075),
        (r * 0.015, r * 1.070),
        (r * 0.040, r * 1.050),
        (r * 0.040, r * 1.015),
        (r * 0.010, r * 0.992),
        (-r * 0.06, r * 0.985),
    ];
    let ring_m = if color.blinks() || matches!(color, Mat::LedWhite) { Mat::Satin } else { color };
    made.soft.add(put(lathe(&ring, 40, ring_m)));
    // The lens: a thick glass dome, a silver bowl behind it.
    let dome: Vec<(f64, f64)> = (0..=7)
        .map(|i| {
            let a = i as f64 / 7.0 * 1.2;
            (
                r * (0.46 * (a.cos() - 1.2f64.cos()) / (1.0 - 1.2f64.cos()) - 0.04),
                (r * 0.99 * a.sin() / 1.2f64.sin()).max(0.0004),
            )
        })
        .collect();
    made.soft.add(put(lathe(&dome, 40, Mat::Lens).flipped()));
    let bowl: Vec<(f64, f64)> = (0..=6)
        .map(|i| {
            let t = 1.0 - i as f64 / 6.0;
            (-r * (0.06 + 0.66 * (1.0 - t * t)), (r * 0.975 * t).max(0.0005))
        })
        .collect();
    let mirror = match light {
        Mat::LampBeam => Mat::Beam,
        Mat::LampSpot => Mat::LampSpotBowl,
        _ => Mat::Reflector,
    };
    made.soft.add(put(lathe(&bowl, 36, mirror)));
    // The shutter that cuts the beam off, and the light itself.
    let shutter = grid(12, 2, Mat::Dark, |i, j| {
        let a = -PI * i as f64 / 12.0;
        let q = r * mix(0.66, 0.90, j as f64 / 2.0);
        v(-r * 0.20, q * a.cos(), q * a.sin())
    });
    made.soft.add(put(shutter.facing(X)));
    let bulb = [(-r * 0.46, 0.0005), (-r * 0.47, r * 0.15), (-r * 0.66, r * 0.19)];
    made.soft.add(put(lathe(&bulb, 16, light).flipped()));
}

/// A ring of light of radius `r` and width `w`, in a trough of its own.
pub(crate) fn halo(made: &mut Made, aim: &Aim, at: V, [r, w]: [f64; 2], m: Mat, clear: Mat) {
    let n = 48;
    let turn = |i: usize| (i % n) as f64 / n as f64 * TAU;
    // A glowing core under clear plastic, in a trough of facets.
    let hoop = |w: f64, h: f64, up: f64, m: Mat, teeth: f64| {
        outward(grid(n, 8, m, |i, j| {
            let (a, b) = (turn(i), (j % 8) as f64 / 8.0 * TAU);
            let k = if i % 2 == 1 { 1.0 - teeth } else { 1.0 };
            let rr = r + w / 2.0 * k * b.cos();
            aim.face(at, v(rr * a.cos(), rr * a.sin(), up + h * k * b.sin()))
        }))
    };
    let mut core = hoop(w * 0.62, w * 0.24, 0.0, m, 0.0);
    let side = if at.x < 0.0 { -1.0 } else { 1.0 };
    for (uv, p) in core.uv.iter_mut().zip(&core.p) {
        *uv = [phase(m, ((p.x - at.x) * side / r).clamp(-1.0, 1.0) * 0.5 + 0.5), 0.0];
    }
    made.soft.add(core);
    made.soft.add(hoop(w, w * 0.44, 0.0006, clear, 0.09));
    let trough = grid(n, 3, Mat::Crystal, |i, j| {
        let odd = (i % n) % 2 == 1;
        let (q, z) = match j {
            0 => (w * 0.5 + 0.0042, 0.0035),
            1 => (w * 0.32 + if odd { 0.0012 } else { 0.0 }, -w * 0.42),
            2 => (-w * 0.32 - if odd { 0.0012 } else { 0.0 }, -w * 0.42),
            _ => (-w * 0.5 - 0.0042, 0.0035),
        };
        let a = turn(i);
        aim.face(at, v((r + q) * a.cos(), (r + q) * a.sin(), z))
    });
    made.cut.add(trough.looking(aim.dir));
    let hem = [
        (-0.012, r + w * 0.5 + 0.0050),
        (0.0032, r + w * 0.5 + 0.0050),
        (0.0035, r + w * 0.5 + 0.0042),
    ];
    made.soft.add(lathe(&hem, n, Mat::Gloss).moved(|p| aim.lathe(at, p)));
    let hem = [
        (0.0035, r - w * 0.5 - 0.0042),
        (0.0032, r - w * 0.5 - 0.0050),
        (-0.012, r - w * 0.5 - 0.0050),
    ];
    made.soft.add(lathe(&hem, n, Mat::Gloss).moved(|p| aim.lathe(at, p)));
}

#[allow(clippy::too_many_arguments)]
fn item(
    it: &Item,
    room: &Room<'_>,
    tubs: &mut std::slice::Iter<'_, Tub>,
    way: &mut std::slice::Iter<'_, Way>,
    ways: &[Way],
    made: &mut Made,
    lights: &mut Vec<Light>,
    signals: Signals,
) -> Result<(), String> {
    let aim = &room.aim;
    // Its colour, and what its light does.
    let color = mat(&it.m)?;
    let m = task(it, color, aim, signals)?;
    match it.i.as_str() {
        "projector" => {
            let t = tubs.next().ok_or("a projector has no place")?;
            let (at, r) = (t.at, t.r);
            let light = if it.f.is_empty() { Mat::LampBeam } else { m };
            projector(made, aim, at, r, color, light);
            shine(lights, "beam", light, &[at + aim.dir * (r * 0.2)], r * 0.9, aim.dir);
        }
        "bulb" => {
            let t = tubs.next().ok_or("a bulb has no place")?;
            let (at, r) = (t.at, t.r);
            let put = |g: Geo| g.moved(|p| aim.lathe(at, p));
            let rim = [(-0.01, r * 1.04), (0.008, r * 1.04), (0.012, r * 1.0), (0.004, r * 0.955)];
            made.soft.add(put(lathe(&rim, 40, Mat::Chrome)));
            // A bowl of mirror cut into facets, as reflectors are.
            let n = 28;
            let mirror = match m {
                Mat::LampBeam => Mat::LampBeamBowl,
                Mat::LampHigh => Mat::LampHighBowl,
                Mat::LampBulb => Mat::LampBulbBowl,
                Mat::LampFog => Mat::LampFogBowl,
                Mat::LampSpot => Mat::LampSpotBowl,
                _ => Mat::Crystal,
            };
            let bowl = |i: usize, j: usize| {
                let t = 1.0 - j as f64 / 6.0;
                let odd = (i % n) % 2 == j % 2;
                let lift = if j > 0 && j < 6 && odd { r * 0.022 } else { 0.0 };
                let a = (i % n) as f64 / n as f64 * TAU;
                let q = (r * 0.955 * t).max(r * 0.10);
                v(0.004 - r * 0.62 * (1.0 - t * t) + lift, q * a.cos(), q * a.sin())
            };
            // Coloured lamps shine from the depth of the bowl, white ones
            // fill all of it.
            let deep = if mirror == Mat::Crystal && !m.lamp().is_empty() { 3 } else { 6 };
            made.cut.add(put(grid(n, deep, mirror, bowl).looking(X)));
            if deep < 6 {
                made.cut.add(put(grid(n, 6 - deep, m, |i, j| bowl(i, j + deep)).looking(X)));
            }
            let bulb = blob([r * 0.42, r * 0.34, r * 0.34], 2.0, 4, m).at(v(-r * 0.40, 0.0, 0.0));
            made.soft.add(put(at_once(bulb)));
            // A cap in front of the bulb.
            let cap = [(-r * 0.06, 0.0005), (-r * 0.07, r * 0.13), (-r * 0.14, r * 0.16)];
            made.soft.add(put(lathe(&cap, 20, Mat::Chrome).flipped()));
            shine(lights, "spot", m, &[at - aim.dir * (r * 0.3)], r * 0.3, aim.dir);
        }
        "ring" => {
            let t = tubs.next().ok_or("a ring has no place")?;
            let (at, r) = (t.at, t.r);
            halo(made, aim, at, [r, it.w], m, clear_of(color, room));
            let p: Vec<V> = (0..=12)
                .map(|i| {
                    let a = f64::from(i) / 12.0 * TAU;
                    aim.face(at, v(r * a.cos(), r * a.sin(), 0.001))
                })
                .collect();
            for (does, _) in m.lamp() {
                lights.push(Light::new("strip", does, &p, it.w / 2.0, aim.dir));
            }
        }
        "led" | "bar" => {
            let w = way.next().ok_or("a light strip has no way")?;
            let at: Vec<(V, V)> = w.a.iter().map(|a| room.under(*a, w.foot)).collect();
            let (h, high) = (w.w / 2.0, w.high);
            if w.w > 0.0055 {
                // The core that glows, the clear guide over it with fine teeth.
                let c = h * 0.66;
                let core = [
                    [c, -0.0004, 0.0],
                    [c * 0.98, high * 0.56, 0.0],
                    [c * 0.62, high * 0.78, 0.0],
                    [-c * 0.62, high * 0.78, 0.0],
                    [-c * 0.98, high * 0.56, 0.0],
                    [-c, -0.0004, 0.0],
                ];
                made.soft.add(running(
                    along(&at, aim.dir, &core, &[m]).toward(&at),
                    core.len(),
                    m,
                    &at,
                ));
                let t = if it.i == "bar" { 0.0 } else { h * 0.10 };
                let clear = [
                    [h, 0.0002, 0.0],
                    [h, high * 0.50, -t],
                    [h * 0.70, high * 0.90, -t],
                    [h * 0.26, high, 0.0],
                    [-h * 0.26, high, 0.0],
                    [-h * 0.70, high * 0.90, t],
                    [-h, high * 0.50, t],
                    [-h, 0.0002, 0.0],
                ];
                made.soft.add(along(&at, aim.dir, &clear, &[clear_of(color, room)]).toward(&at));
                // The trough of mirror facets it lies in, on a black foot; low,
                // so that the light is seen from the side too.
                let brim = (high * 0.30).min(0.0022);
                let trough = [
                    [h + SIDE - 0.0009, brim, 0.0],
                    [h + 0.0003, 0.0002, 0.0013],
                    [h * 0.5, -0.0008, 0.0],
                    [-h * 0.5, -0.0008, 0.0],
                    [-h - 0.0003, 0.0002, -0.0013],
                    [-h - SIDE + 0.0009, brim, 0.0],
                ];
                made.cut.add(along(&at, aim.dir, &trough, &[Mat::Crystal]).toward(&at));
                let foot = [
                    [h + SIDE, -room.deep, 0.0],
                    [h + SIDE - 0.0002, brim - 0.0004, 0.0],
                    [h + SIDE - 0.0009, brim, 0.0],
                ];
                for s in [1.0, -1.0] {
                    let p = foot.map(|q| [q[0] * s, q[1], 0.0]);
                    let g = along(&at, aim.dir, &p, &[Mat::Gloss, Mat::Satin]);
                    made.soft.add(outward_of(g, &at));
                }
                for (k, o) in [(0, 1), (at.len() - 1, at.len() - 2)] {
                    let (p, up) = at[k];
                    let t = (p - at[o].0).unit();
                    let side = up.cross(t).unit();
                    let end = grid(4, 1, Mat::Gloss, |i, j| {
                        let x = mix(-h - SIDE, h + SIDE, i as f64 / 4.0);
                        p + side * x
                            + up * if j == 0 { -room.deep } else { brim - 0.0002 }
                            + t * 0.0003
                    });
                    if !(room.on_middle(room.cover(w.a[k]).0)) {
                        made.soft.add(end.facing(t));
                    }
                }
            } else {
                let bar = [
                    [h, -0.0040, 0.0],
                    [h, high * 0.6, 0.0],
                    [h * 0.5, high, 0.0],
                    [-h * 0.5, high, 0.0],
                    [-h, high * 0.6, 0.0],
                    [-h, -0.0040, 0.0],
                ];
                made.soft.add(running(
                    along(&at, aim.dir, &bar, &[m]).toward(&at),
                    bar.len(),
                    m,
                    &at,
                ));
            }
            let far = Line::new(at.iter().map(|a| a.0 + a.1 * (high * 0.3)).collect());
            let n = ((far.length() / 0.045).ceil() as usize).clamp(2, 14);
            shine(lights, "strip", m, &far.even(n), h * 0.6, aim.dir);
        }
        "cells" => {
            let (a, b) = match it.p.as_slice() {
                [a, b, ..] => (*a, *b),
                _ => return Err("cells stand between two points in `p`".into()),
            };
            let c_first = room.cover(a).0.x.abs();
            for k in 0..it.n {
                let t = if it.n > 1 { k as f64 / (it.n - 1) as f64 } else { 0.5 };
                let a = [mix(a[0], b[0], t), mix(a[1], b[1], t)];
                let [w, h] = it.size;
                // Clear of the walls, of guides and of what is round.
                let mut q = room.flat(room.cover(a).0);
                let half = w.max(h) / 2.0 + 0.001;
                for _ in 0..8 {
                    let (e, way) = room.inward(q);
                    let gap = room.lip + h / 2.0 + 0.001 - e;
                    if gap > 0.0 {
                        q = [q[0] + way[0] * gap, q[1] + way[1] * gap];
                    }
                    for w in ways {
                        let near = w.q.iter().min_by(|a, b| far(**a, q).total_cmp(&far(**b, q)));
                        if let Some(n) = near {
                            let d = far(*n, q).max(1e-6);
                            let gap = w.w / 2.0 + SIDE + 0.0006 + h / 2.0 - d;
                            if gap > 0.0 {
                                q = [
                                    q[0] + (q[0] - n[0]) / d * gap,
                                    q[1] + (q[1] - n[1]) / d * gap,
                                ];
                            }
                        }
                    }
                    for t in &room.tubs {
                        let d = far(t.q, q).max(1e-6);
                        let gap = t.out + half - d;
                        if gap > 0.0 {
                            q = [
                                q[0] + (q[0] - t.q[0]) / d * gap,
                                q[1] + (q[1] - t.q[1]) / d * gap,
                            ];
                        }
                    }
                }
                let a = room.find(q, a);
                // As deep as it must be for the cover to pass over it.
                let mut d = it.d;
                let p = room.cover(a).0;
                for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                    let o = room.find([q[0] + x * w / 2.0, q[1] + y * h / 2.0], a);
                    d = d.max((p - room.cover(o).0).dot(aim.dir) + 0.009);
                }
                let at = p - aim.dir * d;
                let foot = (room.deep + room.sink(a) - d).max(0.0) + 0.010;
                let mut shell = rbox([w, h, foot], 0.0018, Mat::Gloss);
                // Open in front: a lid would hide the cup and its light.
                let lid: Vec<bool> = (shell.q.iter())
                    .map(|q| q.iter().all(|i| shell.p[*i as usize].z > foot / 2.0 - 1e-7))
                    .collect();
                shell.keep(|k| !lid[k]);
                made.soft.add(shell.moved(|p| aim.face(at, p - Z * (foot / 2.0 + 0.0006))));
                // A cup of four mirror walls cut into facets, the light at
                // its foot, a clear lens over it.
                let deep = (w.min(h) * 0.5).min(0.013);
                let hem = grid(4, 1, Mat::Satin, |i, j| {
                    let s = [0.5, 0.445][j];
                    let c = [[1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]][i % 4];
                    aim.face(at, v(c[0] * w * s, c[1] * h * s, [0.0003, 0.0016][j]))
                });
                made.cut.add(hem.looking(aim.dir));
                let cup = grid(16, 2, Mat::Crystal, |i, j| {
                    let s = [0.445, 0.36, 0.25][j];
                    let z = [0.0016, -deep * 0.42, -deep][j]
                        - if j == 1 && i % 2 == 1 { deep * 0.16 } else { 0.0 };
                    let i = i % 16;
                    let (c, t) = (i / 4, (i % 4) as f64 / 4.0);
                    let k = [[1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]];
                    let (a, b) = (k[c], k[(c + 1) % 4]);
                    aim.face(at, v(mix(a[0], b[0], t) * w * s, mix(a[1], b[1], t) * h * s, z))
                });
                made.cut.add(cup.looking(aim.dir));
                let mut light = rbox([w * 0.52, h * 0.52, 0.002], 0.0008, m);
                let outer = room.cover(b).0.x.abs() >= c_first;
                let s = if outer { t } else { 1.0 - t };
                let share = if it.n > 1 { phase(m, s) } else { 0.0 };
                light.uv.fill([share, 0.0]);
                made.soft.add(light.moved(|p| aim.face(at, p - Z * (deep - 0.0008))));
                let high = w.min(h) * 0.16;
                let lid = blob([w * 0.90, h * 0.90, high * 2.0], 3.2, 5, clear_of(color, room));
                made.soft.add(lid.moved(|p| aim.face(at, v(p.x, p.y, p.z.max(0.0) + 0.0012))));
                if room.tinted && m == Mat::LampReverse {
                    made.cut.add(window(room, q, a, it.size, m));
                }
                for (does, _) in m.lamp() {
                    if *does != "turn" || share >= 0.0 {
                        let p = [at - aim.dir * (deep * 0.7)];
                        lights.push(Light::new("spot", does, &p, w.min(h) * 0.27, aim.dir));
                    }
                }
            }
        }
        "block" => {
            let at = room.back(it.at, it.d);
            let body = rbox([it.size[0], it.size[1], it.w], 0.004, m).moved(|p| aim.face(at, p));
            made.soft.add(at_once(body));
            shine(lights, "spot", m, &[at], it.size[0].min(it.size[1]) * 0.4, aim.dir);
        }
        "fins" => {
            // Thin blades along the lamp, broken where something stands.
            let n = (it.n / 3).clamp(2, 6);
            let d = (room.deep - 0.0070).max(0.010);
            for k in 0..n {
                let t = mix(0.20, 0.82, (k as f64 + 0.5) / n as f64);
                let mut run: Vec<V> = Vec::new();
                for i in 0..=61 {
                    let a = room.inner([mix(0.02, 0.98, i as f64 / 60.0), t], room.lip);
                    let q = room.flat(room.cover(a).0);
                    let free = i < 61
                        && room.tubs.iter().all(|t| far(t.q, q) > t.out + 0.003)
                        && (ways.iter())
                            .all(|w| w.q.iter().all(|o| far(*o, q) > w.w / 2.0 + SIDE + 0.0020));
                    if free {
                        run.push(room.back(a, d));
                    } else if run.len() > 3 {
                        let ups = vec![aim.dir; run.len()];
                        let s = bar_section(it.w.min(0.0016), 0.006, 0.0007);
                        made.soft.add(sweep(&run, Some(&ups), &s, m));
                        run.clear();
                    } else {
                        run.clear();
                    }
                }
            }
        }
        other => {
            return Err(format!(
                "a lamp has no {other}; there are: projector, bulb, ring, led, bar, cells, block, fins"
            ));
        }
    }
    Ok(())
}

/// A clear pane let into a coloured cover, in front of a white light at `q`:
/// through red plastic it would shine red.
fn window(room: &Room<'_>, q: P2, from: P2, [w, h]: P2, m: Mat) -> Geo {
    let (n, k) = (((w / 0.0032).round() as usize).clamp(6, 16) + 2, 6);
    at_once(
        grid(n, k, m, |i, j| {
            // The outermost row goes down into the cover.
            let edge = i == 0 || i == n || j == 0 || j == k;
            let t =
                |i: usize, n: usize| (i.clamp(1, n - 1) - 1) as f64 / (n - 2) as f64 * 2.0 - 1.0;
            let (x, y) = (t(i, n), t(j, k));
            let round = |a: f64, b: f64| a * (1.0 - 0.16 * b.powi(4) * a.powi(4));
            let s = if edge { 1.02 } else { 1.0 };
            let o = [q[0] + round(x, y) * w * 0.5 * s, q[1] + round(y, x) * h * 0.5 * s];
            let (p, n) = room.cover(room.find(o, from));
            // Moulded in fine ribs.
            p + n * if edge { -0.0008 } else { 0.0006 + 0.0010 * (i % 2) as f64 }
        })
        .looking(room.aim.dir),
    )
}

/// All of it blinks at once.
pub(crate) fn at_once(mut g: Geo) -> Geo {
    g.uv.fill([0.0, 0.0]);
    g
}

/// A strip in which the signal runs outwards; `per` points in each ring.
fn running(mut g: Geo, per: usize, m: Mat, at: &[(V, V)]) -> Geo {
    let p: Vec<V> = at.iter().map(|a| a.0).collect();
    let (n, back) = ((at.len() - 1) as f64, inwards(&p));
    for (i, uv) in g.uv.iter_mut().enumerate() {
        let s = (i / per) as f64 / n;
        *uv = [phase(m, if back { 1.0 - s } else { s }), 0.0];
    }
    g
}

/// The clear plastic a light of this colour shines through.
fn clear_of(m: Mat, room: &Room<'_>) -> Mat {
    match m {
        // The cover colours it already.
        _ if room.tinted => Mat::Lens,
        Mat::LedRed => Mat::LensRed,
        Mat::LedAmber => Mat::LensAmber,
        _ => Mat::Lens,
    }
}

impl Geo {
    /// A strip turned over as a whole when most of it does not look the way
    /// the guide's places face. Quad by quad, steep walls in a bend would be
    /// turned against their neighbours.
    fn toward(self, at: &[(V, V)]) -> Geo {
        let near =
            |p: V| at.iter().min_by(|a, b| (a.0 - p).len().total_cmp(&(b.0 - p).len())).copied();
        let mut sum = 0.0;
        for q in &self.q {
            let mid = q.iter().fold(V::default(), |a, i| a + self.p[*i as usize]) * 0.25;
            let Some((p, up)) = near(mid) else { continue };
            // Sides look away from the middle, tops look up.
            let n = self.face_normal(*q);
            let away = mid - (p + up * -0.004);
            let flank = away - up * away.dot(up);
            sum += n.dot(up) * 2.0 + n.dot(flank.unit()) * 0.6;
        }
        if sum < 0.0 { self.flipped() } else { self }
    }
}

/// The outer flanks of a guide's foot look away from it.
fn outward_of(g: Geo, at: &[(V, V)]) -> Geo {
    g.toward(at)
}

pub(crate) struct GrilleShape<'a> {
    pub c: &'a str,
    pub dir: V,
    pub style: &'a str,
    pub size: f64,
    pub w: f64,
    pub d: f64,
    pub back: f64,
    /// How far the dark behind the bars goes in.
    pub room: f64,
    /// How far the opening's own rolled edge goes in.
    pub roll: f64,
    /// Degrees the blades of louvres are turned.
    pub turn: f64,
    pub m: Mat,
    pub frame: f64,
    pub frame_m: Mat,
    pub on: Option<&'a str>,
    /// One can look behind the panel it sits in.
    pub open: bool,
}

/// Points along a line: `far` apart at most, and closer where it bends, so
/// that it turns by no more than `turn` from one to the next.
fn bends(line: &Line, far: f64, turn: f64) -> Vec<V> {
    let all = line.even(((line.length() / 0.003).ceil() as usize).clamp(24, 1500));
    let way = |i: usize| (all[i + 1] - all[i]).unit();
    let mut out = vec![all[0]];
    let mut last = 0;
    for i in 1..all.len() - 1 {
        let bent = way(last).dot(way(i)).clamp(-1.0, 1.0).acos();
        if (all[i] - all[last]).len() >= far || bent >= turn {
            out.push(all[i]);
            last = i;
        }
    }
    out.push(all[all.len() - 1]);
    out
}

/// A grille over an outline. An open outline gives half of it.
pub(crate) fn grille(shop: &Shop, s: &GrilleShape<'_>) -> Result<Geo, String> {
    let d = shop.line(s.c)?;
    let on = shop.master(Some(s.on.unwrap_or(&d.on)))?;
    let aim = Aim::new(s.dir);
    let sides = quarters(d, on, aim.dir)?;
    // One that lies deep spans its opening; it does not follow the bodywork.
    let cloth = if s.back < 0.05 { Cloth::new(&sides, on) } else { Cloth::bare(&sides) };
    let [wide, high] = cloth.size;
    let place = |u: f64, w: f64, back: f64| cloth.at(u, w).0 - aim.dir * back;
    let mut g = Geo::default();
    let bar = |line: Vec<V>, w: f64| {
        let ups = vec![aim.dir; line.len()];
        sweep(&line, Some(&ups), &bar_section(w, s.d, s.w.min(s.d) * 0.3), s.m)
    };
    match s.style {
        "slats" => {
            let n = ((high / s.size).round() as usize).max(1);
            for k in 0..n {
                let t = (k as f64 + 0.5) / n as f64;
                let line: Vec<V> =
                    (0..=16).map(|i| place(i as f64 / 16.0, t, s.back + s.d)).collect();
                g.add(bar(line, s.w));
            }
        }
        // Blades that lie parallel, whatever the outline, and end at it.
        "louvres" => {
            let d3 = aim.dir;
            let side = if d3.x.abs() >= d3.y.abs() && d3.x.abs() >= d3.z.abs() {
                Side::S
            } else if d3.y.abs() >= d3.z.abs() {
                Side::T
            } else if d3.z >= 0.0 {
                Side::F
            } else {
                Side::R
            };
            let flat = |p: V| match side {
                Side::S => [p.z, p.y],
                Side::T => [p.x, p.z],
                _ => [p.x, p.y],
            };
            let (sin, cos) = s.turn.to_radians().sin_cos();
            let turned = |q: [f64; 2]| [q[0] * cos + q[1] * sin, q[1] * cos - q[0] * sin];
            let back = |q: [f64; 2]| [q[0] * cos - q[1] * sin, q[1] * cos + q[0] * sin];
            let edge: Vec<[f64; 2]> = d.line.even(400).iter().map(|p| turned(flat(*p))).collect();
            let (lo, hi) =
                edge.iter().fold((f64::MAX, f64::MIN), |a, q| (a.0.min(q[1]), a.1.max(q[1])));
            let n = (((hi - lo) / s.size).round() as usize).max(1);
            let pitch = (hi - lo) / n as f64;
            // A blade leans out at its lower edge.
            let blade = |t: f64| -> Vec<[f64; 2]> {
                let (w, h) = (s.w, s.d);
                let k = t.min(h * 0.45);
                vec![
                    [-w / 2.0, h - k],
                    [-w / 2.0 + k * 0.4, h],
                    [-w / 2.0 + k * 1.6, h],
                    [w / 2.0 - k * 0.3, k],
                    [w / 2.0, k * 0.5],
                    [w / 2.0 - k * 0.3, 0.0],
                    [w / 2.0 - k * 1.4, 0.0],
                    [-w / 2.0 + k * 0.3, h - k * 1.7],
                ]
            };
            // Where the outline is at a height, on both hands.
            let span = |y: f64| -> Option<[f64; 2]> {
                let mut xs: Vec<f64> = (edge.windows(2))
                    .filter(|e| (e[0][1] > y) != (e[1][1] > y))
                    .map(|e| mix(e[0][0], e[1][0], (y - e[0][1]) / (e[1][1] - e[0][1])))
                    .collect();
                xs.sort_by(f64::total_cmp);
                Some([*xs.first()?, *xs.last()?])
            };
            let section = blade(0.004);
            for k in 0..n {
                let y = lo + pitch * (k as f64 + 0.5);
                let Some(mid) = span(y).filter(|s| s[1] - s[0] >= 0.02) else { continue };
                // Every edge of a blade ends at the outline by itself, however
                // that slants.
                let ends: Vec<[f64; 2]> =
                    section.iter().map(|q| span(y + q[0]).unwrap_or(mid)).collect();
                let steps = (((mid[1] - mid[0]) / 0.03).ceil() as usize).max(3);
                let rings: Vec<Vec<V>> = (0..=steps)
                    .map(|i| {
                        let t = i as f64 / steps as f64;
                        (section.iter().zip(&ends))
                            .map(|(q, e)| {
                                let at = back([mix(e[0], e[1], t), y + q[0]]);
                                let (p, m) = on.seen(side, at[0], at[1]);
                                p - m * (s.back + s.d - q[1])
                            })
                            .collect()
                    })
                    .collect();
                g.add(outward(loft(&rings, [true, true], s.m)));
            }
        }
        "bars" => {
            let n = ((wide / s.size).round() as usize).max(1);
            for k in 0..n {
                let t = (k as f64 + 0.5) / n as f64;
                let line: Vec<V> =
                    (0..=10).map(|i| place(t, i as f64 / 10.0, s.back + s.d)).collect();
                g.add(bar(line, s.w));
            }
        }
        "hex" | "mesh" | "cells" => {
            let (n, r, from, step_x, step_y, shift) = match s.style {
                "hex" => (6, s.size / 3f64.sqrt(), 90.0f64, s.size, s.size * 0.866, 0.5),
                "mesh" => (4, s.size / 2.0, 0.0, s.size, s.size / 2.0, 0.5),
                _ => (4, s.size / 2f64.sqrt(), 45.0, s.size, s.size, 0.0),
            };
            // Whole cells across, so that both halves meet.
            let rows = (high / step_y).ceil() as i32 + 1;
            let cols = (wide / step_x).ceil() as i32 + 1;
            // A diamond is flatter than it is wide.
            let flat = if s.style == "mesh" { 0.62 } else { 1.0 };
            let step_y = step_y * flat;
            let rows = (f64::from(rows) / flat).ceil() as i32;
            let half = high / 2.0;
            for j in -rows / 2 - 1..=rows / 2 + 1 {
                for i in -1..=cols {
                    let odd = if j.rem_euclid(2) == 1 { shift } else { 0.0 };
                    let c = [(f64::from(i) + odd) * step_x, half + f64::from(j) * step_y];
                    let mut outer = Vec::new();
                    let mut inside = 0;
                    for k in 0..n {
                        let a = (from + 360.0 * k as f64 / n as f64).to_radians();
                        let q = [c[0] + r * a.cos(), c[1] + r * a.sin() * flat];
                        if (0.0..=wide).contains(&q[0]) && (0.0..=high).contains(&q[1]) {
                            inside += 1;
                        }
                        outer.push([q[0].clamp(0.0, wide), q[1].clamp(0.0, high)]);
                    }
                    let mid = [
                        outer.iter().map(|q| q[0]).sum::<f64>() / n as f64,
                        outer.iter().map(|q| q[1]).sum::<f64>() / n as f64,
                    ];
                    if inside < 2 {
                        continue;
                    }
                    let scale = 1.0 - (s.w / 2.0) / (r * 0.86 * flat.max(0.7));
                    let at = |q: [f64; 2], k: f64, back: f64| {
                        let x = mix(mid[0], q[0], k) / wide;
                        let y = mix(mid[1], q[1], k) / high;
                        place(x, y, back)
                    };
                    // The face of the web, its wall, going in.
                    let mut cell = grid(n, 3, s.m, |a, b| {
                        let q = outer[(n - a) % n];
                        match b {
                            0 => at(q, 1.0, s.back),
                            1 => at(q, scale + 0.03, s.back),
                            2 => at(q, scale, s.back + s.w * 0.4),
                            _ => at(q, scale * 0.97, s.back + s.d),
                        }
                    });
                    // All cells lie on one island, as they lie on the grille.
                    for b in 0..4 {
                        for a in 0..=n {
                            let q = outer[(n - a) % n];
                            let k = [1.0, scale + 0.03, scale, scale * 0.6][b];
                            cell.uv[b * (n + 1) + a] = [mix(mid[0], q[0], k), mix(mid[1], q[1], k)];
                        }
                    }
                    let f = cell.face_normal(cell.q[0]);
                    g.add_same(if f.dot(aim.dir) >= 0.0 { cell } else { cell.flipped() });
                }
            }
        }
        "none" | "frame" => {}
        other => {
            return Err(format!(
                "a grille has no style {other}; there are: slats, louvres, bars, hex, mesh, cells, none, frame"
            ));
        }
    }
    // Walls round it, so that nobody looks past it into the body; a frame by
    // itself has none.
    let walls = s.style != "frame";
    // A recess with nothing in it can be of something else than darkness.
    let dim = if s.style == "none" && s.m != Mat::Gloss { s.m } else { Mat::Dark };
    let deep = s.back + s.d + s.room;
    let c = place(0.5, 0.5, deep);
    let bars = g.q.len();
    if walls {
        // The outline, its points closer together where it turns.
        let mut ring: Vec<(V, V)> = Vec::new();
        let mut from = vec![0];
        for side in &sides {
            let stops = side.stops(0.0005, 0.08, side.length() / 100.0);
            ring.extend(stops[..stops.len() - 1].iter().map(|t| on.snap(side.get(*t))));
            from.push(ring.len());
        }
        let n = ring.len();
        let mut out: Vec<V> = (0..n)
            .map(|i| {
                let (p, k) = ring[i];
                let t = (ring[(i + 1) % n].0 - p).unit() + (p - ring[(i + n - 1) % n].0).unit();
                let o = t.cross(k);
                if p.x.abs() < 1e-6 { v(0.0, o.y, o.z).unit() } else { o.unit() }
            })
            .collect();
        let mid = place(0.5, 0.5, 0.0);
        if ring.iter().zip(&out).map(|(r, o)| o.dot(r.0 - mid)).sum::<f64>() < 0.0 {
            out.iter_mut().for_each(|o| *o = *o * -1.0);
        }
        // They begin behind the rolled edge of the opening, not in it.
        let edge = if s.roll + 0.008 < deep { s.roll } else { 0.0 };
        for (k, side) in sides.iter().enumerate() {
            if side.p.iter().all(|p| p.x.abs() < 1e-6) {
                continue;
            }
            let wall = grid(from[k + 1] - from[k], 3, dim, |i, j| {
                let i = (from[k] + i) % n;
                let ((p, k), o) = (ring[i], out[i] * 0.003);
                match j {
                    0 if edge > 0.0 => p + o - k * (edge * 0.75),
                    1 if edge > 0.0 => p + o - k * (edge + 0.0015),
                    2 if edge > 0.0 => p - aim.dir * (edge + 0.006),
                    3 => p - aim.dir * (deep + 0.003),
                    _ => p - k * 0.012 - aim.dir * (deep * [0.0, 0.12, 0.5][j]),
                }
            });
            let inwards = |q: &[u32; 4]| wall.face_normal(*q).dot(c - wall.p[q[0] as usize]);
            let right = wall.q.iter().map(inwards).sum::<f64>() >= 0.0;
            g.add(if right { wall } else { wall.flipped() });
        }
        // Dark behind it, a little wider than the walls.
        let b = grid(12, 6, dim, |i, j| {
            let q = place(i as f64 / 12.0, j as f64 / 6.0, deep);
            let w = c + (q - c) * 1.05;
            if q.x.abs() < 1e-6 { v(0.0, w.y, w.z) } else { w }
        });
        g.add(if b.face_normal(b.q[0]).dot(aim.dir) >= 0.0 { b } else { b.flipped() });
    }
    if s.open && g.q.len() > bars {
        // The box itself, as it is seen from behind the panel.
        let shut = g.clone();
        let mut other = Geo::default();
        for q in &shut.q[bars..] {
            let n = shut.face_normal(*q).unit();
            let ids = q.map(|i| other.vert(shut.p[i as usize] - n * 0.0006, [0.0, 0.0], 0));
            other.quad([ids[3], ids[2], ids[1], ids[0]], dim);
        }
        other.uv.iter_mut().zip(&other.p).for_each(|(uv, p)| *uv = [p.x + p.z, p.y]);
        g.add(other);
    }
    if s.frame > 0.0 {
        let mut pts = bends(&d.line, 0.024, 0.09);
        if d.closed {
            pts.pop();
        }
        // It reaches in past the opening's rolled edge, so that no paint
        // shows inside it.
        let thick = if s.roll > 0.0 { (s.roll + 0.008).max(0.010) } else { 0.010 };
        let mut path = Vec::new();
        let mut ups = Vec::new();
        for p in &pts {
            let (q, k) = on.snap(*p);
            path.push(q - k * (thick - 0.008));
            ups.push(k);
        }
        let section = bar_section(s.frame, thick, 0.0035);
        g.add(if d.closed {
            hoop(&path, &ups, &section, s.frame_m)
        } else {
            sweep(&path, Some(&ups), &section, s.frame_m)
        });
    }
    Ok(g.shaded(38.0))
}
