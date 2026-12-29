//! Panels: four-sided nets of quads laid on a master surface, with openings
//! ringed by loops, gaps at the shut lines and edges rolled inwards.

use std::collections::HashMap;

use crate::master::Master;
use crate::math::*;
use crate::mats::Mat;
use crate::mesh::Geo;

/// How the edge of a panel is finished.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum End {
    /// It runs on into the next panel.
    Joined,
    /// A shut line: half the gap is left, and the edge rolls in.
    Gap,
    /// The middle of the vehicle: the other half joins on.
    Middle,
}

/// An opening in a panel.
pub(crate) struct Hole {
    /// Its outline on the surface. Closed, or from one border to the same
    /// border again.
    pub line: Vec<V>,
    /// Radius of the rolled edge, and how far it goes in.
    pub roll: [f64; 2],
    /// A wall further in: which way, how far, of what.
    pub liner: Option<(V, f64, Mat)>,
}

pub(crate) struct Net<'a> {
    pub on: &'a Master,
    /// Bottom, right, top, left: each from corner to corner, going round.
    pub sides: [Line; 4],
    pub ends: [End; 4],
    pub holes: Vec<Hole>,
    /// Size of a quad.
    pub size: f64,
    /// Width of a border of another material, as round glass.
    pub rim: Option<(f64, Mat)>,
    pub mat: Mat,
    pub gap: f64,
    pub roll: [f64; 2],
    /// Moved out (or in) by this much.
    pub lift: f64,
    /// Lines across from the left side to the right that rows must follow.
    pub guides: Vec<Line>,
    /// Where a side has a corner, 0 to 1 along it: a point of the net
    /// comes to lie there.
    pub turns: [Vec<f64>; 4],
}

/// How an opening lies in its panel.
#[derive(Clone, Copy, PartialEq)]
enum Cross {
    /// All of it inside.
    Hole,
    /// It runs out over this side.
    Side(usize),
    /// It takes away the corner between this side and the one before it.
    Corner(usize),
}

struct Work {
    nu: usize,
    nv: usize,
    /// Where each grid line lies, in metres.
    su: Vec<f64>,
    sv: Vec<f64>,
    /// The plain grid, for finding places by (u, v).
    grid: Vec<V>,
    /// Each point's place in grid lines.
    at: Vec<[f64; 2]>,
    /// Sides (one bit each) a point lies on.
    on: Vec<u8>,
    /// The opening whose edge it is, from 1.
    hole: Vec<u16>,
    /// Outline points keep their exact place.
    exact: HashMap<u32, V>,
    q: Vec<[u32; 4]>,
}

impl Work {
    fn id(&self, i: usize, j: usize) -> usize {
        j * (self.nu + 1) + i
    }
    /// The place on the plain grid at (u, v), also a little outside it.
    fn eval(&self, u: f64, w: f64) -> V {
        let i = (u.floor().max(0.0) as usize).min(self.nu - 1);
        let j = (w.floor().max(0.0) as usize).min(self.nv - 1);
        let (a, b) = (u - i as f64, w - j as f64);
        let g = |i, j| self.grid[self.id(i, j)];
        g(i, j).lerp(g(i + 1, j), a).lerp(g(i, j + 1).lerp(g(i + 1, j + 1), a), b)
    }
    fn metres(&self, a: [f64; 2]) -> [f64; 2] {
        let pick = |s: &[f64], t: f64| {
            let i = (t.floor().max(0.0) as usize).min(s.len() - 2);
            s[i] + (s[i + 1] - s[i]) * (t - i as f64)
        };
        [pick(&self.su, a[0]), pick(&self.sv, a[1])]
    }
    /// Where a place of the surface lies in grid lines.
    fn locate(&self, p: V) -> [f64; 2] {
        let mut best = (f64::MAX, 0, 0);
        for j in 0..=self.nv {
            for i in 0..=self.nu {
                let d = self.grid[self.id(i, j)] - p;
                let d = d.dot(d);
                if d < best.0 {
                    best = (d, i, j);
                }
            }
        }
        let (_, i, j) = best;
        let mut found = (f64::MAX, [i as f64, j as f64]);
        for ci in [i.wrapping_sub(1), i] {
            for cj in [j.wrapping_sub(1), j] {
                if ci >= self.nu || cj >= self.nv {
                    continue;
                }
                let o = self.grid[self.id(ci, cj)];
                let e1 = (self.grid[self.id(ci + 1, cj)] - o
                    + (self.grid[self.id(ci + 1, cj + 1)] - self.grid[self.id(ci, cj + 1)]))
                    * 0.5;
                let e2 = (self.grid[self.id(ci, cj + 1)] - o
                    + (self.grid[self.id(ci + 1, cj + 1)] - self.grid[self.id(ci + 1, cj)]))
                    * 0.5;
                let d = p - o;
                let (a, b, c) = (e1.dot(e1), e1.dot(e2), e2.dot(e2));
                let det = (a * c - b * b).max(1e-18);
                let (x, y) = (d.dot(e1), d.dot(e2));
                let (s, t) = ((x * c - y * b) / det, (y * a - x * b) / det);
                let off = (-s).max(s - 1.0).max(0.0) + (-t).max(t - 1.0).max(0.0);
                if off < found.0 {
                    found = (off, [ci as f64 + s, cj as f64 + t]);
                }
            }
        }
        found.1
    }
}

/// Turns the grid so that a border is at the bottom; and back.
fn seen_from(side: usize, nu: f64, nv: f64, a: [f64; 2]) -> [f64; 2] {
    match side {
        0 => a,
        1 => [a[1], nu - a[0]],
        2 => [nu - a[0], nv - a[1]],
        _ => [nv - a[1], a[0]],
    }
}
fn back_from(side: usize, nu: f64, nv: f64, a: [f64; 2]) -> [f64; 2] {
    match side {
        0 => a,
        1 => [nu - a[1], a[0]],
        2 => [nu - a[0], nv - a[1]],
        _ => [a[1], nv - a[0]],
    }
}

/// Shifts even steps `at` along a side so that one falls on each corner.
fn hitting(at: &[f64], turns: &[f64], back: bool) -> Vec<f64> {
    let mut stops = vec![(0usize, 0.0)];
    let mut turns: Vec<f64> = turns.iter().map(|t| if back { 1.0 - t } else { *t }).collect();
    turns.sort_by(f64::total_cmp);
    let n = at.len() - 1;
    for t in turns {
        let last = stops[stops.len() - 1].0;
        let near = (last + 1..n).min_by(|a, b| (at[*a] - t).abs().total_cmp(&(at[*b] - t).abs()));
        if let Some(k) = near {
            stops.push((k, t));
        }
    }
    stops.push((n, 1.0));
    let mut out = vec![0.0; n + 1];
    for w in stops.windows(2) {
        let ((a, s), (b, t)) = (w[0], w[1]);
        for i in a..=b {
            out[i] = mix(s, t, (at[i] - at[a]) / (at[b] - at[a]).max(1e-12));
        }
    }
    out
}

/// Evenly spread places along `length`, with a first and last step of `rim`.
fn spread(length: f64, n: usize, rim: Option<f64>) -> Vec<f64> {
    match rim {
        Some(w) if n >= 3 && w * 2.2 < length => {
            let mut s = vec![0.0];
            for i in 0..=n - 2 {
                s.push(w + (length - 2.0 * w) * i as f64 / (n - 2) as f64);
            }
            s.push(length);
            s
        }
        _ => (0..=n).map(|i| length * i as f64 / n as f64).collect(),
    }
}

impl Net<'_> {
    pub fn build(self) -> Result<Geo, String> {
        let long = |k: usize| self.sides[k].length();
        let lu = (long(0) + long(2)) / 2.0;
        let lv = (long(1) + long(3)) / 2.0;
        let extra = if self.rim.is_some() { 2 } else { 0 };
        let nu = ((lu / self.size).round() as usize).clamp(2, 260) + extra;
        let mut nv = ((lv / self.size).round() as usize).clamp(1, 260) + extra;
        let su = spread(lu, nu, self.rim.map(|r| r.0));
        // Rows: evenly between the guides.
        let mut bands: Vec<(Line, Line)> = Vec::new();
        let bottom = self.sides[0].clone();
        let mut top = self.sides[2].clone();
        top.p.reverse();
        let top = Line::new(top.p);
        let mut below = bottom;
        for g in &self.guides {
            bands.push((below, g.clone()));
            below = g.clone();
        }
        bands.push((below, top));
        let left = {
            let mut l = self.sides[3].clone();
            l.p.reverse();
            Line::new(l.p)
        };
        let right = self.sides[1].clone();
        let xs: Vec<f64> = su.iter().map(|s| s / lu.max(1e-9)).collect();
        let low = hitting(&xs, &self.turns[0], false);
        let high = hitting(&xs, &self.turns[2], true);
        let mut grid: Vec<V> = Vec::new();
        let mut sv: Vec<f64> = vec![0.0];
        let many = bands.len();
        if many > 1 {
            nv = 0;
        }
        for (k, (b, t)) in bands.iter().enumerate() {
            // The parts of the left and right sides this band lies between,
            // and the corners in them.
            let span = |side: &Line, a: V, z: V, turns: &[f64], back: bool| {
                let (from, to) = (side.nearest(a).0, side.nearest(z).0);
                let turns: Vec<f64> = turns
                    .iter()
                    .map(|t| (if back { 1.0 - t } else { *t }) * side.length())
                    .map(|s| (s - from) / (to - from).max(1e-9))
                    .filter(|t| (0.03..0.97).contains(t))
                    .collect();
                (side.part(from, to), turns)
            };
            let (l, left_turns) = span(&left, b.get(0.0), t.get(0.0), &self.turns[3], true);
            let (r, right_turns) = span(&right, b.get(1.0), t.get(1.0), &self.turns[1], false);
            let height = (l.length() + r.length()) / 2.0;
            let rows = if many > 1 {
                // A tight row on each side of a guide holds the crease.
                let near = 0.007f64.min(height * 0.2);
                let (a, z) =
                    (if k > 0 { near } else { 0.0 }, if k + 1 < many { near } else { 0.0 });
                let n = (((height - a - z) / self.size).round() as usize).max(1);
                let mut rows = vec![0.0];
                rows.extend(
                    (usize::from(a == 0.0)..=n).map(|i| a + (height - a - z) * i as f64 / n as f64),
                );
                if z > 0.0 {
                    rows.push(height);
                }
                nv += rows.len() - 1;
                rows
            } else {
                spread(height, nv, self.rim.map(|r| r.0))
            };
            let n = rows.len() - 1;
            let (c00, c10, c01, c11) = (b.get(0.0), b.get(1.0), t.get(0.0), t.get(1.0));
            let ys: Vec<f64> = rows
                .iter()
                .enumerate()
                .map(|(j, h)| if height > 1e-9 { h / height } else { j as f64 / n as f64 })
                .collect();
            let to_right = hitting(&ys, &right_turns, false);
            let to_left = hitting(&ys, &left_turns, false);
            for (j, h) in rows.iter().enumerate() {
                if k > 0 && j == 0 {
                    continue;
                }
                let y = ys[j];
                for (i, x) in xs.iter().enumerate() {
                    let x = *x;
                    let at_low = if k == 0 { low[i] } else { x };
                    let at_high = if k + 1 == many { high[i] } else { x };
                    let p = b.get(at_low) * (1.0 - y)
                        + t.get(at_high) * y
                        + l.get(to_left[j]) * (1.0 - x)
                        + r.get(to_right[j]) * x
                        - (c00 * ((1.0 - x) * (1.0 - y))
                            + c10 * (x * (1.0 - y))
                            + c01 * ((1.0 - x) * y)
                            + c11 * (x * y));
                    grid.push(p);
                }
                if j > 0 {
                    let base = sv[sv.len() - 1];
                    sv.push(base + h - rows[j - 1]);
                }
            }
        }
        let mut w = Work {
            nu,
            nv,
            su,
            sv,
            grid,
            at: Vec::new(),
            on: Vec::new(),
            hole: Vec::new(),
            exact: HashMap::new(),
            q: Vec::new(),
        };
        // Onto the surface; the borders stay where they were drawn.
        for j in 0..=nv {
            for i in 0..=nu {
                let id = w.id(i, j);
                let border = i == 0 || j == 0 || i == nu || j == nv;
                if !border {
                    w.grid[id] = self.on.snap(w.grid[id]).0;
                }
                w.at.push([i as f64, j as f64]);
                let mut on = 0;
                on |= u8::from(j == 0);
                on |= u8::from(i == nu) << 1;
                on |= u8::from(j == nv) << 2;
                on |= u8::from(i == 0) << 3;
                w.on.push(on);
                w.hole.push(0);
            }
        }
        let mut dead = vec![false; nu * nv];
        let (mut loose, mut stiff) = (Vec::new(), Vec::new());
        for (k, h) in self.holes.iter().enumerate() {
            self.cut(&mut w, h, k as u16 + 1, &mut dead, &mut loose, &mut stiff)?;
        }
        for j in 0..nv {
            for i in 0..nu {
                if !dead[j * nu + i] {
                    let id = |i: usize, j: usize| (j * (nu + 1) + i) as u32;
                    w.q.push([id(i, j), id(i + 1, j), id(i + 1, j + 1), id(i, j + 1)]);
                }
            }
        }
        self.relax(&mut w, &loose, &stiff);
        self.finish(w)
    }

    /// Cuts an opening: the cells it covers go, and loops of quads lead from
    /// their border to its outline.
    fn cut(
        &self,
        w: &mut Work,
        h: &Hole,
        number: u16,
        dead: &mut [bool],
        loose: &mut Vec<u32>,
        stiff: &mut Vec<u32>,
    ) -> Result<(), String> {
        let (nu, nv) = (w.nu as f64, w.nv as f64);
        let dense = Line::new(h.line.clone()).even(180);
        let mut line: Vec<([f64; 2], V)> = dense.iter().map(|p| (w.locate(*p), *p)).collect();
        let closed = (h.line[0] - h.line[h.line.len() - 1]).len() < 1e-6;
        if closed {
            line.pop();
        }
        // The part of it that lies within the panel, and the borders it
        // comes in and goes out by.
        let within =
            |a: [f64; 2]| a[0] > 0.03 && a[1] > 0.03 && a[0] < nu - 0.03 && a[1] < nv - 0.03;
        let mut cross = Cross::Hole;
        if !line.iter().all(|a| within(a.0)) {
            let n = line.len();
            let mut best = (0, 0);
            let mut from = None;
            let turns = if closed { 2 * n } else { n };
            for i in 0..=turns {
                if i < turns && within(line[i % n].0) {
                    from.get_or_insert(i);
                } else if let Some(f) = from.take()
                    && i - f > best.1
                {
                    best = (f, i - f);
                }
            }
            let (first, count) = (best.0, best.1.min(n));
            if count < 3 {
                return Err("an opening lies outside its panel".into());
            }
            // From a point inside to the next, which is not.
            let leave = |a: ([f64; 2], V), b: ([f64; 2], V)| -> (usize, ([f64; 2], V)) {
                let (p, q) = (a.0, b.0);
                let room = [
                    (p[1], p[1] - q[1]),
                    (nu - p[0], q[0] - p[0]),
                    (nv - p[1], q[1] - p[1]),
                    (p[0], p[0] - q[0]),
                ];
                let mut found = (0, f64::MAX);
                for (side, (room, step)) in room.iter().enumerate() {
                    if *step > 1e-9 && room / step < found.1 {
                        found = (side, room / step);
                    }
                }
                let t = found.1.min(1.0);
                let mut at = [mix(p[0], q[0], t), mix(p[1], q[1], t)];
                match found.0 {
                    0 => at[1] = 0.0,
                    1 => at[0] = nu,
                    2 => at[1] = nv,
                    _ => at[0] = 0.0,
                }
                (found.0, (at, a.1.lerp(b.1, t)))
            };
            let get = |i: usize| line[(i + n) % n];
            let (last, before) = (first + count - 1, (first + n - 1) % n);
            let (come, start) = if closed || first > 0 {
                leave(get(first), get(before))
            } else {
                leave(get(1), get(0))
            };
            let (go, end) = if closed || last + 1 < n {
                leave(get(last), get(last + 1))
            } else {
                leave(get(n - 2), get(n - 1))
            };
            let mut part = vec![start];
            part.extend((first..=last).map(get));
            part.push(end);
            line = part;
            cross = if come == go {
                Cross::Side(come)
            } else if (come + 1) % 4 == go {
                Cross::Corner(go)
            } else if (go + 1) % 4 == come {
                line.reverse();
                Cross::Corner(come)
            } else {
                return Err("an opening cuts its panel in two".into());
            };
        }
        let side = match cross {
            Cross::Hole => 0,
            Cross::Side(s) | Cross::Corner(s) => s,
        };
        let touch = cross != Cross::Hole;
        let at_corner = matches!(cross, Cross::Corner(_));
        let (na, nd) = if side % 2 == 0 { (nu, nv) } else { (nv, nu) };
        for a in &mut line {
            a.0 = seen_from(side, nu, nv, a.0);
        }
        if touch {
            if line.len() < 4 {
                return Err("an opening is too small for its panel".into());
            }
            if !at_corner && line[0].0[0] > line[line.len() - 1].0[0] {
                line.reverse();
            }
        } else {
            // Clockwise, as the loop round the hole goes.
            let turn: f64 = (0..line.len())
                .map(|i| {
                    let (a, b) = (line[i].0, line[(i + 1) % line.len()].0);
                    a[0] * b[1] - b[0] * a[1]
                })
                .sum();
            if turn > 0.0 {
                line.reverse();
            }
        }
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for (a, _) in &line {
            for k in 0..2 {
                lo[k] = lo[k].min(a[k]);
                hi[k] = hi[k].max(a[k]);
            }
        }
        let room = 0.8;
        let i0 = if at_corner { 0 } else { (lo[0] - room).floor().clamp(0.0, na) as usize };
        let i1 = (hi[0] + room).ceil().clamp(0.0, na) as usize;
        let j0 = if touch { 0 } else { (lo[1] - room).floor().clamp(0.0, nd) as usize };
        let j1 = (hi[1] + room).ceil().clamp(0.0, nd) as usize;
        if i1 < i0 + 1 || j1 < j0 + 1 {
            return Err("an opening is too small for its panel".into());
        }
        // The cells' border, clockwise from the lower left.
        let mut ring: Vec<[usize; 2]> = Vec::new();
        if !at_corner {
            ring.extend((j0..j1).map(|j| [i0, j]));
        }
        let c1 = ring.len();
        ring.extend((i0..i1).map(|i| [i, j1]));
        let c2 = ring.len();
        ring.extend((j0 + 1..=j1).rev().map(|j| [i1, j]));
        let c3 = ring.len();
        if touch {
            ring.push([i1, 0]);
        } else {
            ring.extend((i0 + 1..=i1).rev().map(|i| [i, j0]));
        }
        // Which place of the outline belongs to each corner.
        let mid = [
            if at_corner { 0.0 } else { (lo[0] + hi[0]) / 2.0 },
            if touch { 0.0 } else { (lo[1] + hi[1]) / 2.0 },
        ];
        let half = [hi[0] - mid[0], hi[1] - mid[1]].map(|h| h.max(1e-6));
        let n = line.len();
        let angle = |a: [f64; 2]| ((a[1] - mid[1]) / half[1]).atan2((a[0] - mid[0]) / half[0]);
        let corner = |want: f64| -> usize {
            let off = |i: usize| {
                let d = (angle(line[i].0) - want).rem_euclid(std::f64::consts::TAU);
                d.min(std::f64::consts::TAU - d)
            };
            let near = (0..n).min_by(|a, b| off(*a).total_cmp(&off(*b))).unwrap_or(0);
            // A real corner close by is better.
            let step = (n / 60).max(1);
            let bend = |i: usize| -> f64 {
                if touch && (i < step || i + step >= n) {
                    return 0.0;
                }
                let (a, b, c) = (line[(i + n - step) % n].1, line[i].1, line[(i + step) % n].1);
                1.0 - (b - a).unit().dot((c - b).unit())
            };
            let sharp = (0..n)
                .filter(|i| off(*i) < 0.6 && bend(*i) > 0.12)
                .max_by(|a, b| (bend(*a) - off(*a) * 0.3).total_cmp(&(bend(*b) - off(*b) * 0.3)));
            sharp.unwrap_or(near)
        };
        use std::f64::consts::FRAC_PI_4;
        let q3 = FRAC_PI_4 * 3.0;
        let marks: Vec<(usize, usize)> = if at_corner {
            vec![(0, 0), (c2, corner(FRAC_PI_4)), (ring.len() - 1, n - 1)]
        } else if touch {
            vec![(0, 0), (c1, corner(q3)), (c2, corner(FRAC_PI_4)), (ring.len() - 1, n - 1)]
        } else {
            let first = corner(-q3);
            let after = |i: usize| if i <= first { i + n } else { i };
            vec![
                (0, first),
                (c1, after(corner(q3))),
                (c2, after(corner(FRAC_PI_4))),
                (c3, after(corner(-FRAC_PI_4))),
                (ring.len(), first + n),
            ]
        };
        if marks.windows(2).any(|m| m[1].1 <= m[0].1 || m[1].0 <= m[0].0) {
            return Err("the corners of an opening do not follow each other; give it a rounder outline or a bigger panel".into());
        }
        let place = |t: f64| -> ([f64; 2], V) {
            let i = t.floor() as usize;
            let f = t - i as f64;
            let (a, b) = (line[i % n], line[if touch { (i + 1).min(n - 1) } else { (i + 1) % n }]);
            ([mix(a.0[0], b.0[0], f), mix(a.0[1], b.0[1], f)], a.1.lerp(b.1, f))
        };
        let mut goal: Vec<([f64; 2], V)> = Vec::with_capacity(ring.len());
        for m in marks.windows(2) {
            for k in m[0].0..m[1].0 {
                let f = (k - m[0].0) as f64 / (m[1].0 - m[0].0) as f64;
                goal.push(place(mix(m[0].1 as f64, m[1].1 as f64, f)));
            }
        }
        if touch {
            goal.push(line[n - 1]);
        }
        // Remove the cells.
        for j in j0..j1 {
            for i in i0..i1 {
                let c = back_from(side, nu, nv, [i as f64 + 0.5, j as f64 + 0.5]);
                let cell = &mut dead[c[1].floor() as usize * w.nu + c[0].floor() as usize];
                if *cell {
                    let q = line[0].1;
                    return Err(format!(
                        "two openings lie too close together near x {:.2} y {:.2} z {:.2}: move them apart or make `q` smaller",
                        q.x, q.y, q.z
                    ));
                }
                *cell = true;
            }
        }
        let grid_id = |w: &Work, a: [usize; 2]| -> u32 {
            let c = back_from(side, nu, nv, [a[0] as f64, a[1] as f64]);
            w.id(c[0].round() as usize, c[1].round() as usize) as u32
        };
        // Loops from the outline to the border.
        let away: f64 = ring
            .iter()
            .zip(&goal)
            .map(|(r, g)| {
                let id = grid_id(w, *r) as usize;
                (w.grid[id] - g.1).len()
            })
            .sum::<f64>()
            / ring.len() as f64;
        let loops = ((away / self.size).round() as usize + 1).clamp(2, 6);
        let tight = (0.011f64).min(away * 0.3);
        let base = w.at.len() as u32;
        let m = ring.len();
        // The first loop lies square to the outline, as an inset does.
        let first: Vec<[f64; 2]> = (0..m)
            .map(|k| {
                let a = goal[k].0;
                let r = [ring[k][0] as f64, ring[k][1] as f64];
                let d = (w.grid[grid_id(w, ring[k]) as usize] - goal[k].1).len();
                let t = (tight / d.max(1e-6)).min(0.5);
                let plain = [mix(a[0], r[0], t), mix(a[1], r[1], t)];
                if touch && (k == 0 || k == m - 1) {
                    return plain;
                }
                let (b, c) = (goal[(k + m - 1) % m], goal[(k + 1) % m]);
                let t1 = (goal[k].1 - b.1).unit();
                let along = (t1 + (c.1 - goal[k].1).unit()).unit();
                let at = |a: [f64; 2]| {
                    let q = back_from(side, nu, nv, a);
                    w.eval(q[0], q[1])
                };
                let step = |k: usize| {
                    let top = if k == 0 { na } else { nd };
                    let h = if a[k] > top - 0.2 { -0.1 } else { 0.1 };
                    let mut q = a;
                    q[k] += h;
                    (at(q) - at(a)) * (1.0 / h)
                };
                let (du, dv) = (step(0), step(1));
                let way = [-dv.dot(along), du.dot(along)];
                let long = (du * way[0] + dv * way[1]).len();
                if long < 1e-9 {
                    return plain;
                }
                // Outside is on the left of the way round.
                let left = [b.0[1] - c.0[1], c.0[0] - b.0[0]];
                let sign = (way[0] * left[0] + way[1] * left[1]).signum();
                let s = sign * tight / along.dot(t1).max(0.6) / long;
                [(a[0] + way[0] * s).clamp(0.0, na), (a[1] + way[1] * s).clamp(0.0, nd)]
            })
            .collect();
        for l in 0..loops {
            for k in 0..m {
                let a = if l == 0 {
                    goal[k].0
                } else {
                    let t = (l - 1) as f64 / (loops - 1) as f64;
                    let r = [ring[k][0] as f64, ring[k][1] as f64];
                    [mix(first[k][0], r[0], t), mix(first[k][1], r[1], t)]
                };
                let on_border = touch && (k == 0 || k == m - 1);
                w.at.push(back_from(side, nu, nv, a));
                w.on.push(if on_border && k == 0 && at_corner {
                    1 << ((side + 3) % 4)
                } else if on_border {
                    1 << side
                } else {
                    0
                });
                w.hole.push(if l == 0 { number } else { 0 });
                let new = base + (l * m + k) as u32;
                if l == 0 {
                    w.exact.insert(new, goal[k].1);
                } else if !on_border {
                    if l > 1 { loose.push(new) } else { stiff.push(new) }
                } else if l > 1 && self.slides(w.on[new as usize]).is_some() {
                    loose.push(new);
                }
            }
        }
        let vert = |l: usize, k: usize| -> u32 {
            if l == loops { grid_id(w, ring[k % m]) } else { base + (l * m + k % m) as u32 }
        };
        let spans = if touch { m - 1 } else { m };
        let mut quads = Vec::new();
        for l in 0..loops {
            for k in 0..spans {
                quads.push([vert(l, k), vert(l, k + 1), vert(l + 1, k + 1), vert(l + 1, k)]);
            }
        }
        // Loosen the cells' border and two rows round it.
        let (a0, a1) = (i0.saturating_sub(2), (i1 + 2).min(na as usize));
        let (b0, b1) = (j0.saturating_sub(2), (j1 + 2).min(nd as usize));
        for j in b0..=b1 {
            for i in a0..=a1 {
                let within = i > i0 && i < i1 && j > j0 && j < j1;
                let id = grid_id(w, [i, j]);
                if !within && (w.on[id as usize] == 0 || self.slides(w.on[id as usize]).is_some()) {
                    loose.push(id);
                }
            }
        }
        w.q.extend(quads);
        Ok(())
    }

    /// Which way a point on the vehicle's middle may move: along the panel's
    /// side there, as 0 or 1. Points of every other border stay.
    fn slides(&self, on: u8) -> Option<usize> {
        (0..4).find(|s| on == 1 << s && self.ends[*s] == End::Middle).map(|s| s % 2)
    }

    /// Evens out the loops round openings. A point only goes where the quads
    /// round it stay good; where one is bad, a better place is looked for.
    fn relax(&self, w: &mut Work, loose: &[u32], stiff: &[u32]) {
        if loose.is_empty() {
            return;
        }
        let mut order: Vec<(u32, bool)> = loose.iter().map(|i| (*i, true)).collect();
        order.extend(stiff.iter().map(|i| (*i, false)));
        order.sort_unstable();
        order.dedup_by_key(|a| a.0);
        let mut near: HashMap<u32, (Vec<u32>, Vec<usize>)> =
            order.iter().map(|i| (i.0, Default::default())).collect();
        for (n, q) in w.q.iter().enumerate() {
            for k in 0..4 {
                if let Some((l, fan)) = near.get_mut(&q[k]) {
                    fan.push(n);
                    for o in [q[(k + 1) % 4], q[(k + 3) % 4]] {
                        if !l.contains(&o) {
                            l.push(o);
                        }
                    }
                }
            }
        }
        // The sine of a quad's worst corner; below nought it is folded.
        let worst = |at: &[[f64; 2]], fan: &[usize]| -> f64 {
            let mut low = 1.0f64;
            for n in fan {
                let q = w.q[*n].map(|i| at[i as usize]);
                for k in 0..4 {
                    let (a, b, c) = (q[(k + 3) % 4], q[k], q[(k + 1) % 4]);
                    let (u, v) = ([c[0] - b[0], c[1] - b[1]], [a[0] - b[0], a[1] - b[1]]);
                    let long = (u[0].hypot(u[1]) * v[0].hypot(v[1])).max(1e-12);
                    low = low.min((u[0] * v[1] - u[1] * v[0]) / long);
                }
            }
            low
        };
        let mut at = std::mem::take(&mut w.at);
        for turn in 0..28 {
            for (i, free) in &order {
                let (l, fan) = &near[i];
                if l.len() < 3 {
                    continue;
                }
                let i = *i as usize;
                let here = at[i];
                let mut now = worst(&at, fan);
                if let Some(k) = self.slides(w.on[i]) {
                    // Its neighbour inside counts twice, for its mirror image.
                    let (mut s, mut n) = (0.0, 0.0);
                    for o in l {
                        let much = if w.on[*o as usize] == w.on[i] { 1.0 } else { 2.0 };
                        s += at[*o as usize][k] * much;
                        n += much;
                    }
                    at[i][k] = mix(here[k], s / n, 0.5);
                    if worst(&at, fan) < now.min(0.5) {
                        at[i] = here;
                    }
                    continue;
                }
                if *free {
                    let mut s = [0.0; 2];
                    for o in l {
                        s[0] += at[*o as usize][0] / l.len() as f64;
                        s[1] += at[*o as usize][1] / l.len() as f64;
                    }
                    let mut step = 0.6;
                    for _ in 0..3 {
                        at[i] = [mix(here[0], s[0], step), mix(here[1], s[1], step)];
                        let then = worst(&at, fan);
                        if then >= now || then > 0.5 {
                            now = then;
                            break;
                        }
                        at[i] = here;
                        step *= 0.4;
                    }
                }
                if now < 0.4 {
                    let from = at[i];
                    let mut best = (now, from);
                    let reach = 0.3 / (1.0 + turn as f64 * 0.25);
                    for k in 0..8 {
                        let (s, c) = (k as f64 * std::f64::consts::FRAC_PI_4).sin_cos();
                        at[i] = [from[0] + c * reach, from[1] + s * reach];
                        let then = worst(&at, fan);
                        if then > best.0 {
                            best = (then, at[i]);
                        }
                    }
                    at[i] = best.1;
                }
            }
        }
        w.at = at;
    }

    fn finish(self, w: Work) -> Result<Geo, String> {
        let n = w.at.len();
        let mut used = vec![false; n];
        for q in &w.q {
            for i in q {
                used[*i as usize] = true;
            }
        }
        let grid_points = (w.nu + 1) * (w.nv + 1);
        let mut p = vec![V::default(); n];
        let mut normal = vec![Y; n];
        for i in 0..n {
            if !used[i] {
                continue;
            }
            let a = w.at[i];
            let slid = self.slides(w.on[i]).is_some() && !w.exact.contains_key(&(i as u32));
            let raw = if let Some(e) = w.exact.get(&(i as u32)) {
                *e
            } else if i < grid_points && w.on[i] != 0 && !slid {
                w.grid[i]
            } else {
                w.eval(a[0], a[1])
            };
            let (q, m) = self.on.snap(raw);
            // Borders keep the place they were drawn at.
            let fixed = w.on[i] != 0 || w.exact.contains_key(&(i as u32));
            p[i] = if fixed && !slid { raw } else { q };
            normal[i] = m;
        }
        // The net may have been drawn the other way round.
        let facing: f64 =
            w.q.iter()
                .map(|q| {
                    let [a, b, c, d] = q.map(|i| p[i as usize]);
                    (c - a).cross(d - b).dot(normal[q[0] as usize])
                })
                .sum();
        let turned_over = facing < 0.0;
        let quads: Vec<[u32; 4]> =
            w.q.iter().map(|q| if turned_over { [q[3], q[2], q[1], q[0]] } else { *q }).collect();
        // Border edges: those only one quad has.
        let mut seen: HashMap<(u32, u32), i32> = HashMap::new();
        for q in &quads {
            for k in 0..4 {
                *seen.entry(crate::mesh::edge(q[k], q[(k + 1) % 4])).or_default() += 1;
            }
        }
        #[derive(Clone, Copy)]
        struct Border {
            a: u32,
            b: u32,
            end: End,
            hole: u16,
            out: V,
            out2: [f64; 2],
        }
        let metres: Vec<[f64; 2]> = w.at.iter().map(|a| w.metres(*a)).collect();
        let mut borders: Vec<Border> = Vec::new();
        for q in &quads {
            for k in 0..4 {
                let (a, b) = (q[k], q[(k + 1) % 4]);
                if seen[&crate::mesh::edge(a, b)] != 1 {
                    continue;
                }
                let (ha, hb) = (w.hole[a as usize], w.hole[b as usize]);
                let common = w.on[a as usize] & w.on[b as usize];
                let hole = if ha == hb { ha } else { 0 };
                let end = if hole > 0 {
                    End::Gap
                } else {
                    (0..4).find(|s| common & (1 << s) != 0).map_or(End::Joined, |s| self.ends[s])
                };
                let t = (p[b as usize] - p[a as usize]).unit();
                let m = (normal[a as usize] + normal[b as usize]).unit();
                let out = t.cross(m).unit();
                let (ua, ub) = (metres[a as usize], metres[b as usize]);
                let d = [ub[0] - ua[0], ub[1] - ua[1]];
                let l = (d[0] * d[0] + d[1] * d[1]).sqrt().max(1e-9);
                let sign = if turned_over { -1.0 } else { 1.0 };
                borders.push(Border {
                    a,
                    b,
                    end,
                    hole,
                    out,
                    out2: [d[1] / l * sign, -d[0] / l * sign],
                });
            }
        }
        // Which way each border point goes out, for a step of one.
        let mut touching: HashMap<u32, Vec<usize>> = HashMap::new();
        for (i, b) in borders.iter().enumerate() {
            touching.entry(b.a).or_default().push(i);
            touching.entry(b.b).or_default().push(i);
        }
        let solve = |i: u32, want: &dyn Fn(&Border) -> f64| -> (V, [f64; 2]) {
            let l = &touching[&i];
            let (b1, b2) = (&borders[l[0]], &borders[*l.last().unwrap_or(&l[0])]);
            let (f1, f2) = (want(b1), want(b2));
            let c = b1.out.dot(b2.out);
            let v3 = if c > 0.94 {
                (b1.out * f1 + b2.out * f2) * 0.5
            } else {
                let d = (1.0 - c * c).max(0.05);
                b1.out * ((f1 - c * f2) / d) + b2.out * ((f2 - c * f1) / d)
            };
            let c2 = b1.out2[0] * b2.out2[0] + b1.out2[1] * b2.out2[1];
            let v2 = if c2 > 0.94 {
                [
                    (b1.out2[0] * f1 + b2.out2[0] * f2) / 2.0,
                    (b1.out2[1] * f1 + b2.out2[1] * f2) / 2.0,
                ]
            } else {
                let d = (1.0 - c2 * c2).max(0.05);
                let (x, y) = ((f1 - c2 * f2) / d, (f2 - c2 * f1) / d);
                [b1.out2[0] * x + b2.out2[0] * y, b1.out2[1] * x + b2.out2[1] * y]
            };
            let long = v3.len();
            let v3 = if long > 2.5 { v3 * (2.5 / long) } else { v3 };
            (v3, v2)
        };
        let rolled = |b: &Border| f64::from(b.end == End::Gap);
        let roll_of = |i: u32| -> [f64; 2] {
            let h = touching[&i].iter().map(|b| borders[*b].hole).max().unwrap_or(0);
            if h > 0 { self.holes[h as usize - 1].roll } else { self.roll }
        };
        let gap_of = |i: u32| -> f64 {
            let hole = touching[&i].iter().any(|b| borders[*b].hole > 0);
            if hole { 0.0 } else { self.gap / 2.0 }
        };
        let mut shift: HashMap<u32, (V, [f64; 2])> = HashMap::new();
        for i in touching.keys() {
            shift.insert(*i, solve(*i, &rolled));
        }
        for (i, (out, _)) in &shift {
            let r = roll_of(*i)[0];
            p[*i as usize] = p[*i as usize] - *out * (gap_of(*i) + r);
        }
        let mut g = Geo::default();
        let mut name = vec![u32::MAX; n];
        for i in 0..n {
            if used[i] {
                let on_middle =
                    (0..4).any(|s| w.on[i] & (1 << s) != 0 && self.ends[s] == End::Middle);
                let (mut q, mut m) = (p[i] + normal[i] * self.lift, normal[i]);
                if on_middle {
                    q.x = 0.0;
                    m = v(0.0, m.y, m.z).unit();
                }
                name[i] = g.vert(q, metres[i], 0);
                g.n.push(m);
            }
        }
        let rim_cell = |q: &[u32; 4]| -> bool {
            self.rim.is_some()
                && q.iter().any(|i| {
                    let on = w.on[*i as usize];
                    (0..4).any(|s| on & (1 << s) != 0 && self.ends[s] != End::Middle)
                })
        };
        for q in &quads {
            let mat = if rim_cell(q) { self.rim.map_or(self.mat, |r| r.1) } else { self.mat };
            let mut q = q.map(|i| name[i as usize]);
            // A sliver that came to lie over its neighbour still looks out.
            let up = q.iter().fold(V::default(), |a, i| a + g.n[*i as usize]);
            if g.face_normal(q).dot(up) < 0.0 {
                q.reverse();
            }
            g.quad(q, mat);
        }
        // The rolled edges and what lies behind them.
        let mut rows: HashMap<u32, Vec<u32>> = HashMap::new();
        let mut row_of = |g: &mut Geo, i: u32| -> Vec<u32> {
            if let Some(r) = rows.get(&i) {
                return r.clone();
            }
            let (out, out2) = shift[&i];
            let [r, deep] = roll_of(i);
            let (at, m) = (g.p[name[i as usize] as usize], g.n[name[i as usize] as usize]);
            let uv = metres[i as usize];
            let long = out.len().max(1e-6);
            let flat = out * (1.0 / long);
            let steps = [
                (0.7071 * r, 0.2929 * r, 0.785 * r),
                (r, r, 1.571 * r),
                (r, deep, r * 0.571 + deep),
            ];
            let mut ids = vec![name[i as usize]];
            for (k, (o, d, along)) in steps.iter().enumerate() {
                let q = at + out * *o - m * *d;
                let normal = if k == 0 { (m + flat).unit() } else { flat };
                ids.push(g.vert(q, [uv[0] + out2[0] * along, uv[1] + out2[1] * along], 0));
                g.n.push(normal);
            }
            rows.insert(i, ids.clone());
            ids
        };
        let mut skirts: HashMap<u32, u32> = HashMap::new();
        for b in &borders {
            match b.end {
                End::Gap => {
                    let (ra, rb) = (row_of(&mut g, b.a), row_of(&mut g, b.b));
                    for k in 0..3 {
                        g.quad([ra[k], ra[k + 1], rb[k + 1], rb[k]], self.mat);
                    }
                }
                End::Joined => {
                    // A lip under the next panel, so that no light comes
                    // through between two that run into each other.
                    let mut lip = |g: &mut Geo, i: u32| -> u32 {
                        *skirts.entry(i).or_insert_with(|| {
                            let (out, out2) =
                                solve(i, &|b: &Border| f64::from(b.end == End::Joined));
                            let at = name[i as usize] as usize;
                            let (q, m) = (g.p[at], g.n[at]);
                            let uv = metres[i as usize];
                            let id = g.vert(
                                q + out * 0.004 - m * 0.0007,
                                [uv[0] + out2[0] * 0.004, uv[1] + out2[1] * 0.004],
                                0,
                            );
                            g.n.push(m);
                            id
                        })
                    };
                    let (la, lb) = (lip(&mut g, b.a), lip(&mut g, b.b));
                    g.quad([name[b.a as usize], la, lb, name[b.b as usize]], self.mat);
                }
                End::Middle => {}
            }
        }
        // Walls behind openings.
        let mut walls = Geo::default();
        for (k, h) in self.holes.iter().enumerate() {
            let Some((dir, deep, mat)) = h.liner else { continue };
            let mut ids: HashMap<u32, [u32; 4]> = HashMap::new();
            for b in borders.iter().filter(|b| b.hole as usize == k + 1) {
                let mut col = |g: &Geo, i: u32| -> [u32; 4] {
                    *ids.entry(i).or_insert_with(|| {
                        let last = rows[&i][3] as usize;
                        let at = g.p[last];
                        let out = shift[&i].0.unit();
                        [0.0, 0.04, 0.5, 1.0].map(|t: f64| {
                            // The well is a little wider than its mouth.
                            let wide = smooth(0.0, 0.05, t) * 0.012;
                            let q = at + dir * (deep * t) + out * wide;
                            let id = walls.vert(q, [q.y + q.z, deep * t], 0);
                            walls.n.push(out);
                            id
                        })
                    })
                };
                let (ca, cb) = (col(&g, b.a), col(&g, b.b));
                for j in 0..3 {
                    walls.quad([ca[j], ca[j + 1], cb[j + 1], cb[j]], mat);
                }
            }
        }
        let middle = (0..4).find(|s| self.ends[*s] == End::Middle);
        if let Some(s) = middle {
            g = joined_with_mirror(
                g,
                s,
                *w.su.last().unwrap_or(&0.0),
                *w.sv.last().unwrap_or(&0.0),
            );
            if !walls.p.is_empty() {
                walls = walls.both();
            }
        }
        if !walls.p.is_empty() {
            g.add(walls);
        }
        Ok(g)
    }
}

/// Both halves of a panel that crosses the middle, in one piece.
fn joined_with_mirror(g: Geo, side: usize, lu: f64, lv: f64) -> Geo {
    let mut out = g.clone();
    let n = g.p.len();
    let mut other = vec![0u32; n];
    for i in 0..n {
        if g.p[i].x.abs() < 1e-7 {
            other[i] = i as u32;
            continue;
        }
        let [a, b] = g.uv[i];
        let uv = match side {
            0 => [a, -b],
            1 => [2.0 * lu - a, b],
            2 => [a, 2.0 * lv - b],
            _ => [-a, b],
        };
        other[i] = out.vert(g.p[i].mirrored(), uv, g.isl[i]);
        out.n.push(g.n[i].mirrored());
    }
    for (q, m) in g.q.iter().zip(&g.m) {
        out.quad([q[3], q[2], q[1], q[0]].map(|i| other[i as usize]), *m);
    }
    out
}

/// Where two lines come closest: the way along each.
pub(crate) fn crossing(a: &Line, b: &Line) -> (f64, f64, f64) {
    let mut best = (0.0, 0.0, f64::MAX);
    for (p, s) in a.p.iter().zip(&a.at) {
        let (t, d) = b.nearest(*p);
        if d < best.2 {
            best = (*s, t, d);
        }
    }
    // Finer, between the points on both sides.
    let step = a.length() / a.p.len().max(2) as f64;
    let mut width = step;
    for _ in 0..12 {
        for s in [best.0 - width, best.0 + width] {
            let s = s.clamp(0.0, a.length());
            let (t, d) = b.nearest(a.along(s));
            if d < best.2 {
                best = (s, t, d);
            }
        }
        width *= 0.6;
    }
    best
}
