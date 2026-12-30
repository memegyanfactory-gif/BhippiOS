//! Panels: four-sided nets of quads laid on a master surface, with openings
//! ringed by loops, gaps at the shut lines and edges rolled inwards.

use std::collections::{BTreeSet, HashMap};

use crate::gauge::Rim;
use crate::inset;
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
#[derive(Clone)]
pub(crate) struct Hole {
    /// Its outline on the surface. Closed, or from one border to the same
    /// border again.
    pub line: Vec<V>,
    /// Radius of the rolled edge, and how far it goes in.
    pub roll: [f64; 2],
    /// A wall further in: which way, how far, of what.
    pub liner: Option<(Option<V>, f64, Mat)>,
}

#[derive(Clone)]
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
    /// Which of them are no crease: the rows beside those are as far apart as
    /// everywhere.
    pub soft: Vec<bool>,
    /// Whether a row may be laid along an opening that comes from the middle
    /// and reaches far across.
    pub rows: bool,
    /// Where a side has a corner, 0 to 1 along it: a point of the net
    /// comes to lie there.
    pub turns: [Vec<f64>; 4],
    /// Stretches of a side, 0 to 1 along it, where it runs on into the next
    /// panel.
    pub joined: [Vec<[f64; 2]>; 4],
    /// What its other side is made of, where that can be seen.
    pub back: Option<Mat>,
}

/// What an opening has to keep clear of.
struct Lay {
    /// Its number, from 1.
    number: u16,
    /// Where the other openings lie, in grid lines.
    others: Vec<[f64; 4]>,
    /// Rows that follow a guide.
    rows: Vec<usize>,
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
    /// The ways between neighbours of the grid that do not run straight, in
    /// eight steps: twice the lower point's number, one more for a way up.
    bent: HashMap<usize, [V; 9]>,
    /// The four borders as lines, each the way its grid lines count; where
    /// each grid line meets them, and which of these are corners.
    rail: [Line; 4],
    rung: [Vec<f64>; 4],
    knee: [Vec<usize>; 4],
    q: Vec<[u32; 4]>,
}

impl Work {
    fn id(&self, i: usize, j: usize) -> usize {
        j * (self.nu + 1) + i
    }
    /// The place on a border, by grid lines along it.
    fn border(&self, side: usize, t: f64) -> V {
        let s = &self.rung[side];
        let i = (t.floor().max(0.0) as usize).min(s.len() - 2);
        self.rail[side].along(mix(s[i], s[i + 1], t - i as f64))
    }
    /// The place on the plain grid at (u, v), also a little outside it.
    fn eval(&self, u: f64, w: f64) -> V {
        let i = (u.floor().max(0.0) as usize).min(self.nu - 1);
        let j = (w.floor().max(0.0) as usize).min(self.nv - 1);
        self.within(i, j, u - i as f64, w - j as f64)
    }
    /// A place within one cell: between its four sides as they run over the
    /// surface.
    fn within(&self, i: usize, j: usize, a: f64, b: f64) -> V {
        let id = self.id(i, j);
        let up = self.nu + 1;
        let c = [id, id + 1, id + up, id + up + 1].map(|k| self.grid[k]);
        let flat = c[0].lerp(c[1], a).lerp(c[2].lerp(c[3], a), b);
        let bent = [id * 2, (id + up) * 2, id * 2 + 1, (id + 1) * 2 + 1].map(|k| self.bent.get(&k));
        if bent == [None; 4] || !(0.0..=1.0).contains(&a) || !(0.0..=1.0).contains(&b) {
            return flat;
        }
        let along = |l: Option<&[V; 9]>, from: V, to: V, t: f64| match l {
            Some(l) => {
                let k = ((t * 8.0) as usize).min(7);
                l[k].lerp(l[k + 1], t * 8.0 - k as f64)
            }
            None => from.lerp(to, t),
        };
        let (low, high) = (along(bent[0], c[0], c[1], a), along(bent[1], c[2], c[3], a));
        let (left, right) = (along(bent[2], c[0], c[2], b), along(bent[3], c[1], c[3], b));
        low.lerp(high, b) + left.lerp(right, a) - flat
    }
    /// Follows the surface between neighbours where it bends much: the
    /// straight way from one wall of a groove to the other leaves it, and all
    /// places on that way would come to lie on one wall, close together.
    fn follow(&mut self, on: &Master) {
        for j in 0..=self.nv {
            for i in 0..=self.nu {
                let id = self.id(i, j);
                for (way, to) in [(0, id + 1), (1, id + self.nu + 1)] {
                    if way == 0 && i == self.nu || way == 1 && j == self.nv {
                        continue;
                    }
                    let (a, b) = (self.grid[id], self.grid[to]);
                    let mid = (a + b) * 0.5;
                    if (on.snap(mid).0 - mid).len() < 0.0007 {
                        continue;
                    }
                    let mut l = [a; 9];
                    l[8] = b;
                    for half in [4usize, 2, 1] {
                        for k in (half..8).step_by(half * 2) {
                            l[k] = between(on, l[k - half], l[k + half]);
                        }
                    }
                    self.bent.insert(id * 2 + way, l);
                }
            }
        }
    }
    fn metres(&self, a: [f64; 2]) -> [f64; 2] {
        let pick = |s: &[f64], t: f64| {
            let i = (t.floor().max(0.0) as usize).min(s.len() - 2);
            s[i] + (s[i + 1] - s[i]) * (t - i as f64)
        };
        [pick(&self.su, a[0]), pick(&self.sv, a[1])]
    }
    /// Measures the grid lines on the finished surface: a panel round a nose
    /// or a tank is far wider there than its short borders say, and would
    /// get too few pixels.
    fn measure(&mut self) {
        // Long steps count for more than short ones.
        let typical = |steps: &mut dyn Iterator<Item = f64>| {
            let (sum, square) = steps.fold((0.0, 0.0), |a, d| (a.0 + d, a.1 + d * d));
            (square / f64::max(sum, 1e-12)).max(1e-6)
        };
        let step = |a: usize, b: usize| (self.grid[b] - self.grid[a]).len();
        let (mut su, mut sv) = (vec![0.0], vec![0.0]);
        for i in 0..self.nu {
            let mut all = (0..=self.nv).map(|j| step(self.id(i, j), self.id(i + 1, j)));
            su.push(su[i] + typical(&mut all));
        }
        for j in 0..self.nv {
            let mut all = (0..=self.nu).map(|i| step(self.id(i, j), self.id(i, j + 1)));
            sv.push(sv[j] + typical(&mut all));
        }
        (self.su, self.sv) = (su, sv);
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
                let out = |s: f64| (-s).max(s - 1.0).max(0.0);
                let (mut s, mut t, mut off) = (s, t, out(s) + out(t));
                let id = self.id(ci, cj);
                let up = self.nu + 1;
                let sides = [id * 2, (id + up) * 2, id * 2 + 1, (id + 1) * 2 + 1];
                if off < 0.5 && sides.iter().any(|k| self.bent.contains_key(k)) {
                    // Over a bend the plain cell says little: look closer.
                    let far = |s: f64, t: f64| (self.within(ci, cj, s, t) - p).len();
                    let (mut x, mut y) = (s.clamp(0.0, 1.0), t.clamp(0.0, 1.0));
                    let mut least = far(x, y);
                    let mut step = 0.25;
                    while step > 0.004 {
                        let mut better = false;
                        for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                            let a = (x + dx * step).clamp(0.0, 1.0);
                            let b = (y + dy * step).clamp(0.0, 1.0);
                            let d = far(a, b);
                            if d < least {
                                (x, y, least, better) = (a, b, d, true);
                            }
                        }
                        if !better {
                            step *= 0.5;
                        }
                    }
                    // Beyond the panel's own border the plain cell is right.
                    let beyond = ci == 0 && x <= 0.0
                        || ci + 1 == self.nu && x >= 1.0
                        || cj == 0 && y <= 0.0
                        || cj + 1 == self.nv && y >= 1.0;
                    if !beyond {
                        off = least / e1.len().min(e2.len()).max(1e-6) * 0.5;
                        (s, t) = (x, y);
                    }
                }
                if off < found.0 {
                    found = (off, [ci as f64 + s, cj as f64 + t]);
                }
            }
        }
        found.1
    }
}

/// The place on the surface as far from the one as from the other.
fn between(on: &Master, a: V, b: V) -> V {
    let (mut p, mut m) = on.snap((a + b) * 0.5);
    for _ in 0..6 {
        let (da, db) = ((p - a).len(), (p - b).len());
        let miss = (db - da) * 0.5;
        if miss.abs() < 0.00006 {
            break;
        }
        let way = if miss > 0.0 { b - p } else { a - p };
        let way = way - m * way.dot(m);
        if way.len() < 1e-9 {
            break;
        }
        (p, m) = on.snap(p + way.unit() * miss.abs());
    }
    p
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

/// The cells a closed outline covers with a little room round it, as one
/// piece that touches itself nowhere, and the way round them, clockwise.
#[allow(clippy::type_complexity)]
fn covered(line: &[[f64; 2]], nu: usize, nv: usize) -> Option<(Vec<[usize; 2]>, Vec<[usize; 2]>)> {
    let inside = |p: [f64; 2]| {
        let mut odd = false;
        for (k, a) in line.iter().enumerate() {
            let b = line[(k + 1) % line.len()];
            if (a[1] > p[1]) != (b[1] > p[1])
                && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
            {
                odd = !odd;
            }
        }
        odd
    };
    let near = |i: usize, j: usize| {
        line.iter().any(|p| {
            let dx = (i as f64 - p[0]).max(p[0] - i as f64 - 1.0).max(0.0);
            let dy = (j as f64 - p[1]).max(p[1] - j as f64 - 1.0).max(0.0);
            dx.hypot(dy) < 0.5
        })
    };
    let mut on: Vec<bool> = (0..nu * nv)
        .map(|k| {
            let (i, j) = (k % nu, k / nu);
            inside([i as f64 + 0.5, j as f64 + 0.5]) || near(i, j)
        })
        .collect();
    let get = |on: &[bool], i: isize, j: isize| {
        i >= 0 && j >= 0 && i < nu as isize && j < nv as isize && on[j as usize * nu + i as usize]
    };
    // No notches one cell wide, no two cells that only share a corner.
    for _ in 0..12 {
        let mut more = Vec::new();
        for j in 0..nv as isize {
            for i in 0..nu as isize {
                if get(&on, i, j) {
                    continue;
                }
                let [l, r, d, u] = [
                    get(&on, i - 1, j),
                    get(&on, i + 1, j),
                    get(&on, i, j - 1),
                    get(&on, i, j + 1),
                ];
                let pinch = [(-1, -1), (1, -1), (-1, 1), (1, 1)].iter().any(|(x, y)| {
                    get(&on, i + x, j) && get(&on, i, j + y) && !get(&on, i + x, j + y)
                });
                if l && r || d && u || pinch {
                    more.push(j as usize * nu + i as usize);
                }
            }
        }
        if more.is_empty() {
            break;
        }
        for k in more {
            on[k] = true;
        }
    }
    // The way round them.
    let mut next: HashMap<[usize; 2], [usize; 2]> = HashMap::new();
    let mut cells = Vec::new();
    for j in 0..nv {
        for i in 0..nu {
            if !on[j * nu + i] {
                continue;
            }
            cells.push([i, j]);
            let (x, y) = (i as isize, j as isize);
            let mut edge =
                |open: bool, a: [usize; 2], b: [usize; 2]| open || next.insert(a, b).is_none();
            let good = edge(get(&on, x - 1, y), [i, j], [i, j + 1])
                && edge(get(&on, x, y + 1), [i, j + 1], [i + 1, j + 1])
                && edge(get(&on, x + 1, y), [i + 1, j + 1], [i + 1, j])
                && edge(get(&on, x, y - 1), [i + 1, j], [i, j]);
            if !good {
                return None;
            }
        }
    }
    let first = *next.keys().min()?;
    let mut ring = vec![first];
    let mut at = first;
    loop {
        at = *next.get(&at)?;
        if at == first {
            break;
        }
        ring.push(at);
        if ring.len() > next.len() {
            return None;
        }
    }
    (ring.len() == next.len()).then_some((cells, ring))
}

/// Which place of a closed outline (as an index into it) belongs to each
/// corner of the way round its cells: evenly spread, the nearest on the
/// whole, one on each bend.
fn paired(ring: &[[usize; 2]], line: &[[f64; 2]], bends: &[usize]) -> Vec<f64> {
    let (m, n) = (ring.len(), line.len() as f64);
    let near: Vec<f64> = (ring.iter())
        .map(|r| {
            let off = |p: &[f64; 2]| (p[0] - r[0] as f64).hypot(p[1] - r[1] as f64);
            (0..line.len()).min_by(|a, b| off(&line[*a]).total_cmp(&off(&line[*b]))).unwrap_or(0)
                as f64
        })
        .collect();
    let turned = |a: f64| (a + n / 2.0).rem_euclid(n) - n / 2.0;
    // The best start for even steps.
    let even = |s: f64, k: usize| s + n * k as f64 / m as f64;
    let start = (0..line.len())
        .map(|s| s as f64)
        .min_by(|a, b| {
            let sum = |s: f64| (0..m).map(|k| turned(even(s, k) - near[k]).powi(2)).sum::<f64>();
            sum(*a).total_cmp(&sum(*b))
        })
        .unwrap_or(0.0);
    let mut t: Vec<f64> = (0..m).map(|k| even(start, k)).collect();
    let goal: Vec<f64> = (0..m).map(|k| t[k] - turned(t[k] - near[k])).collect();
    let mut fixed = vec![false; m];
    for round in 0..2 {
        for _ in 0..160 {
            for k in 0..m {
                if fixed[k] {
                    continue;
                }
                let a = if k == 0 { t[m - 1] - n } else { t[k - 1] };
                let b = if k + 1 == m { t[0] + n } else { t[k + 1] };
                t[k] = mix((a + b) / 2.0, goal[k].clamp(a, b), 0.05);
            }
        }
        if round == 0 {
            for c in bends {
                let c = *c as f64;
                let best = (0..m)
                    .filter(|k| !fixed[*k])
                    .min_by(|a, b| turned(t[*a] - c).abs().total_cmp(&turned(t[*b] - c).abs()));
                if let Some(k) = best {
                    t[k] -= turned(t[k] - c);
                    fixed[k] = true;
                }
            }
        }
    }
    t.iter().map(|v| v.rem_euclid(n)).collect()
}

/// Places along a side for the steps `at`: closer together where it bends
/// tightly, one on each corner. Also how many more steps it could do with.
fn placed(line: &Line, at: &[f64], turns: &[f64], back: bool) -> (Vec<f64>, f64) {
    let long = line.length();
    let n = at.len() - 1;
    let m = ((long / 0.003).ceil() as usize).clamp(8, 1500);
    if long < 0.03 || n < 4 {
        return (hitting(at, turns, back), 1.0);
    }
    let step = long / n as f64;
    let dot: Vec<V> = (0..=m).map(|i| line.along(long * i as f64 / m as f64)).collect();
    let sharp: Vec<f64> = turns.iter().map(|t| if back { 1.0 - t } else { *t } * long).collect();
    const E: usize = 2;
    let close: Vec<f64> = (0..=m)
        .map(|i| {
            let s = long * i as f64 / m as f64;
            if i < E || i + E > m || sharp.iter().any(|t| (t - s).abs() < 0.008) {
                return 1.0;
            }
            let (a, b) = (dot[i] - dot[i - E], dot[i + E] - dot[i]);
            let bend = a.unit().dot(b.unit()).clamp(-1.0, 1.0).acos() / (a.len() + b.len()) * 2.0;
            // So close that a straight step lies within 0.2 mm of the bend.
            ((bend / 0.0016).sqrt() * step).clamp(1.0, 3.6)
        })
        .collect();
    // Eased in over two steps.
    let w = ((step * 1.6 / long * m as f64) as usize).max(1);
    let near =
        |i: usize| (i.saturating_sub(w)..=(i + w).min(m)).map(|k| close[k]).fold(1.0, f64::max);
    let peak: Vec<f64> = (0..=m).map(near).collect();
    let soft = |i: usize| {
        let r = i.saturating_sub(w)..=(i + w).min(m);
        let n = r.clone().count() as f64;
        r.map(|k| peak[k]).sum::<f64>() / n
    };
    let mut sum = vec![0.0; m + 1];
    let mut last = soft(0);
    for i in 1..=m {
        let next = soft(i);
        sum[i] = sum[i - 1] + (last + next) / 2.0;
        last = next;
    }
    let whole = sum[m];
    let mut k = 0;
    let even: Vec<f64> = at
        .iter()
        .map(|t| {
            let want = t.clamp(0.0, 1.0) * whole;
            while k + 1 < m && sum[k + 1] < want {
                k += 1;
            }
            let f = ((want - sum[k]) / (sum[k + 1] - sum[k]).max(1e-12)).clamp(0.0, 1.0);
            (k as f64 + f) / m as f64
        })
        .collect();
    (hitting(&even, turns, back), whole / m as f64)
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
        self.build_with(&mut Vec::new())
    }
    /// The same; tells where its outermost edges lie.
    pub fn build_with(mut self, rims: &mut Vec<Rim>) -> Result<Geo, String> {
        if self.rim.is_some() {
            self.corners_in_bends();
        }
        inset::laid(&self).laid(rims, &self)
    }
    /// Where two sides of a pane run into each other without a corner, the
    /// net's corner comes to lie in the middle of the bend beside it,
    /// wherever the two curves were joined.
    fn corners_in_bends(&mut self) {
        const STEPS: i32 = 40;
        // One whose side is no more than a tip has a corner to spare: it goes
        // to the bend of the side next to it, if there is one.
        for s in 0..4 {
            let plain = |k: usize| self.ends[k] == End::Gap && self.joined[k].is_empty();
            let (before, after) = ((s + 3) % 4, (s + 1) % 4);
            if self.sides[s].length() > 0.05 || !plain(s) {
                continue;
            }
            for (k, ahead) in [(after, true), (before, false)] {
                if !plain(k) || !self.turns[k].is_empty() {
                    continue;
                }
                let side = &self.sides[k];
                let long = side.length();
                let Some(x) = self.bend(side, ahead) else { continue };
                let tip = &self.sides[s];
                let run = |a: &Line, b: &Line| {
                    Line::new(a.p.iter().chain(&b.p[1..]).copied().collect::<Vec<V>>())
                };
                let (tip, rest) = if ahead {
                    (run(tip, &side.part(0.0, x)), side.part(x, long))
                } else {
                    (run(&side.part(x, long), tip), side.part(0.0, x))
                };
                self.sides[s] = tip;
                self.sides[k] = rest;
                break;
            }
        }
        for s in 0..4 {
            let t = (s + 1) % 4;
            let plain = |k: usize| {
                self.ends[k] == End::Gap && self.turns[k].is_empty() && self.joined[k].is_empty()
            };
            if !plain(s) || !plain(t) {
                continue;
            }
            let (a, b) = (&self.sides[s], &self.sides[t]);
            let (la, lb) = (a.length(), b.length());
            // Metres from the joint, below zero on the first side.
            let reach = [la, lb].map(|l| (l * 0.3).min(0.24));
            let way = |i: i32| {
                let x = f64::from(i) / f64::from(STEPS);
                if i < 0 { x * reach[0] } else { x * reach[1] }
            };
            let at = |x: f64| if x < 0.0 { a.along(la + x) } else { b.along(x) };
            let places: Vec<(f64, V)> = (-STEPS..=STEPS).map(way).map(|x| (x, at(x))).collect();
            // How much the outline turns to the left at each of them.
            let up = self.on.snap(at(0.0)).1;
            let turn: Vec<(f64, f64)> = places
                .windows(3)
                .map(|w| {
                    let (d, e) = ((w[1].1 - w[0].1).unit(), (w[2].1 - w[1].1).unit());
                    (w[1].0, d.cross(e).dot(up).atan2(d.dot(e)))
                })
                .collect();
            let all: f64 = turn.iter().map(|t| t.1).sum();
            let here: f64 = turn.iter().filter(|t| t.0.abs() < 0.012).map(|t| t.1).sum();
            if all < 0.6 || here > all * 0.45 {
                continue;
            }
            let mut sum = 0.0;
            let mid = turn.iter().find(|t| {
                sum += t.1;
                sum >= all / 2.0
            });
            let Some(&(x, _)) = mid else { continue };
            if x.abs() < 0.008 {
                continue;
            }
            let joined = |a: &Line, b: &Line| {
                Line::new(a.p.iter().chain(&b.p[1..]).copied().collect::<Vec<V>>())
            };
            let (first, second) = if x > 0.0 {
                (joined(a, &b.part(0.0, x)), b.part(x, lb))
            } else {
                (a.part(0.0, la + x), joined(&a.part(la + x, la), b))
            };
            self.sides[s] = first;
            self.sides[t] = second;
        }
    }
    /// The middle of the sharpest bend of a side, in metres along it: looked
    /// for from its start, or from its end; not right beside that.
    fn bend(&self, side: &Line, from_start: bool) -> Option<f64> {
        let long = side.length();
        let step = 0.006;
        let n = (long / step) as usize;
        if n < 30 {
            return None;
        }
        let places: Vec<V> = (0..=n).map(|i| side.along(i as f64 * step)).collect();
        let turn: Vec<f64> = (1..n)
            .map(|i| {
                let (d, e) =
                    ((places[i] - places[i - 1]).unit(), (places[i + 1] - places[i]).unit());
                let up = self.on.snap(places[i]).1;
                d.cross(e).dot(up).atan2(d.dot(e))
            })
            .collect();
        // So many steps belong to one bend.
        let wide = 46usize.min(turn.len() / 2);
        let most = (0..=turn.len() - wide)
            .filter(|i| {
                let mid = (i + wide / 2) as f64 * step;
                let away = if from_start { mid } else { long - mid };
                away > 0.10 && away < long * 0.75
            })
            .map(|i| (i, turn[i..i + wide].iter().sum::<f64>()))
            .max_by(|a, b| a.1.total_cmp(&b.1))?;
        if most.1 < 0.9 {
            return None;
        }
        let mut sum = 0.0;
        let k = (most.0..most.0 + wide).find(|i| {
            sum += turn[*i];
            sum >= most.1 / 2.0
        })?;
        Some((k + 1) as f64 * step)
    }
    /// Lays the net up to where the edges begin to be round; `drawn` is the
    /// panel up to its shut lines.
    fn laid(self, rims: &mut Vec<Rim>, drawn: &Net) -> Result<Geo, String> {
        let long = |k: usize| self.sides[k].length();
        let lu = (long(0) + long(2)) / 2.0;
        // As many steps as the longer of two sides needs.
        let many_of = |a: f64, b: f64| ((a + b) / 2.0).max(a.max(b) * 0.82);
        let extra = if self.rim.is_some() { 2 } else { 0 };
        // Tight bends take a few more.
        let more = |k: usize| -> f64 {
            let (a, b) = (&self.sides[k], &self.sides[k + 2]);
            let need = |l: &Line, turns: &[f64]| {
                let n = ((l.length() / self.size).round() as usize).clamp(1, 260);
                let at: Vec<f64> = (0..=n).map(|i| i as f64 / n as f64).collect();
                placed(l, &at, turns, false).1
            };
            if self.rim.is_some() {
                return 1.0;
            }
            need(a, &self.turns[k]).max(need(b, &self.turns[k + 2])).clamp(1.0, 1.35)
        };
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
        // How far it is over the middle, from side to side or up: round a
        // tank that is more than its short borders say.
        let belly = |b: &Line, t: &Line, l: &Line, r: &Line, along: bool| -> f64 {
            if !self.on.closed || self.rim.is_some() {
                return 0.0;
            }
            let (c00, c10, c01, c11) = (b.get(0.0), b.get(1.0), t.get(0.0), t.get(1.0));
            let place = |x: f64, y: f64| {
                let p = b.get(x) * (1.0 - y) + t.get(x) * y + l.get(y) * (1.0 - x) + r.get(y) * x
                    - (c00 * ((1.0 - x) * (1.0 - y))
                        + c10 * (x * (1.0 - y))
                        + c01 * ((1.0 - x) * y)
                        + c11 * (x * y));
                self.on.snap(p).0
            };
            let over = |k: f64| -> f64 {
                let p: Vec<V> = (0..=12)
                    .map(|i| f64::from(i) / 12.0)
                    .map(|s| if along { place(s, k) } else { place(k, s) })
                    .collect();
                p.windows(2).map(|w| (w[1] - w[0]).len()).sum()
            };
            [0.25, 0.5, 0.75].into_iter().map(over).fold(0.0, f64::max) * 0.9
        };
        let whole =
            |along: bool| belly(&bands[0].0, &bands[bands.len() - 1].1, &left, &right, along);
        let cu = many_of(long(0), long(2)).max(whole(true));
        let cv = many_of(long(1), long(3)).max(whole(false));
        let nu = ((cu / self.size * more(0)).round() as usize).clamp(2, 260) + extra;
        let mut nv = ((cv / self.size * more(1)).round() as usize).clamp(1, 260) + extra;
        let mut su = spread(lu, nu, self.rim.map(|r| r.0));
        let xs: Vec<f64> = su.iter().map(|s| s / lu.max(1e-9)).collect();
        let low = placed(&self.sides[0], &xs, &self.turns[0], false).0;
        let high = placed(&bands[bands.len() - 1].1, &xs, &self.turns[2], true).0;
        // Closer where a guide bends as well, so that the lines across it
        // run on as they come from the sides.
        let on_guide: Vec<Vec<f64>> =
            self.guides.iter().map(|g| placed(g, &xs, &[], false).0).collect();
        let mut grid: Vec<V> = Vec::new();
        let mut sv: Vec<f64> = vec![0.0];
        // The rows that follow a guide.
        let mut guide_rows: Vec<usize> = Vec::new();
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
                let soft = |g: usize| self.soft.get(g).copied().unwrap_or(false);
                let (a, z) = (
                    if k > 0 && !soft(k - 1) { near } else { 0.0 },
                    if k + 1 < many && !soft(k) { near } else { 0.0 },
                );
                let tall = many_of(l.length(), r.length()).max(belly(b, t, &l, &r, false)) - a - z;
                let n = ((tall / self.size).round() as usize).max(1);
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
            let to_right = placed(&r, &ys, &right_turns, false).0;
            let to_left = placed(&l, &ys, &left_turns, false).0;
            // A rim keeps its width where the panel is narrow or high.
            let own = self.rim.filter(|_| many == 1 && self.turns.iter().all(Vec::is_empty));
            let kept = |t: f64, whole: f64, here: f64| -> f64 {
                let Some((w, _)) = &own else { return t };
                let f = w / whole.max(1e-9);
                if !(1e-6..0.45).contains(&f) {
                    return t;
                }
                let g = (w / here.max(1e-9)).min(0.34);
                if t <= f {
                    t / f * g
                } else if t >= 1.0 - f {
                    1.0 - (1.0 - t) / f * g
                } else {
                    mix(g, 1.0 - g, (t - f) / (1.0 - 2.0 * f))
                }
            };
            if k > 0 {
                guide_rows.push(sv.len() - 1);
            }
            for (j, h) in rows.iter().enumerate() {
                if k > 0 && j == 0 {
                    continue;
                }
                for (i, x) in xs.iter().enumerate() {
                    let (x, y) = (*x, ys[j]);
                    if own.is_some() {
                        let x1 = kept(x, lu, (r.get(y) - l.get(y)).len());
                        let y1 = kept(y, height, (t.get(x) - b.get(x)).len());
                        let p = b.get(x1) * (1.0 - y1)
                            + t.get(x1) * y1
                            + l.get(y1) * (1.0 - x1)
                            + r.get(y1) * x1
                            - (c00 * ((1.0 - x1) * (1.0 - y1))
                                + c10 * (x1 * (1.0 - y1))
                                + c01 * ((1.0 - x1) * y1)
                                + c11 * (x1 * y1));
                        grid.push(p);
                        continue;
                    }
                    let at_low = if k == 0 { low[i] } else { on_guide[k - 1][i] };
                    let at_high = if k + 1 == many { high[i] } else { on_guide[k][i] };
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
                    let step = if own.is_some() {
                        h - rows[j - 1]
                    } else {
                        (to_left[j] + to_right[j] - to_left[j - 1] - to_right[j - 1]) * 0.5 * height
                    };
                    sv.push(base + step);
                }
            }
        }
        if self.rim.is_none() {
            for i in 0..=nu {
                su[i] = (low[i] + high[i]) * 0.5 * lu;
            }
        }
        let rail =
            [self.sides[0].clone(), self.sides[1].clone(), bands[bands.len() - 1].1.clone(), left];
        let rung: [Vec<f64>; 4] = std::array::from_fn(|s| {
            let n = if s % 2 == 0 { nu } else { nv };
            let mut from = 0.0;
            (0..=n)
                .map(|k| {
                    let id = match s {
                        0 => k,
                        1 => k * (nu + 1) + nu,
                        2 => nv * (nu + 1) + k,
                        _ => k * (nu + 1),
                    };
                    let at = if k == n { rail[s].length() } else { rail[s].nearest(grid[id]).0 };
                    from = at.max(from);
                    from
                })
                .collect()
        });
        let knee: [Vec<usize>; 4] = std::array::from_fn(|s| {
            let long = rail[s].length();
            (self.turns[s].iter())
                .map(|t| if s >= 2 { 1.0 - t } else { *t } * long)
                .filter_map(|t| {
                    let near = (1..rung[s].len() - 1).min_by(|a, b| {
                        (rung[s][*a] - t).abs().total_cmp(&(rung[s][*b] - t).abs())
                    })?;
                    ((rung[s][near] - t).abs() < 0.002).then_some(near)
                })
                .collect()
        });
        let mut w = Work {
            rail,
            rung,
            knee,
            nu,
            nv,
            su,
            sv,
            grid,
            at: Vec::new(),
            on: Vec::new(),
            hole: Vec::new(),
            exact: HashMap::new(),
            bent: HashMap::new(),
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
            }
        }
        if let Some((width, _)) = self.rim {
            framed(&mut w, self.on, width, &self.ends);
        }
        ease(&mut w, self.on, self.rim.map(|r| r.0));
        if self.rim.is_none() {
            settle(&mut w, self.on, &guide_rows, &self.guides, &[], 26);
            if denser(&mut w, self.on, &mut guide_rows) {
                settle(&mut w, self.on, &guide_rows, &self.guides, &[], 26);
            }
            let held = onto(&mut w, self.on, &guide_rows);
            if held.iter().any(|h| *h > 1) {
                settle(&mut w, self.on, &guide_rows, &self.guides, &held, 8);
            }
        }
        let (nu, nv) = (w.nu, w.nv);
        for j in 0..=nv {
            for i in 0..=nu {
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
        w.measure();
        if !self.holes.is_empty() {
            w.follow(self.on);
        }
        let mut dead = vec![false; nu * nv];
        let (mut loose, mut stiff) = (Vec::new(), Vec::new());
        // Where each opening lies, in grid lines: they keep out of each
        // other's way.
        let boxes: Vec<[f64; 4]> = self
            .holes
            .iter()
            .map(|h| {
                let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
                for p in Line::new(h.line.clone()).even(48) {
                    let a = w.locate(p);
                    b = [b[0].min(a[0]), b[1].min(a[1]), b[2].max(a[0]), b[3].max(a[1])];
                }
                b
            })
            .collect();
        for (k, h) in self.holes.iter().enumerate() {
            let others: Vec<[f64; 4]> =
                boxes.iter().enumerate().filter(|b| b.0 != k).map(|b| *b.1).collect();
            let lay = Lay { number: k as u16 + 1, others, rows: guide_rows.clone() };
            self.cut(&mut w, h, &lay, &mut dead, &mut loose, &mut stiff)?;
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
        self.finish(w, rims, drawn)
    }

    /// Cuts an opening: the cells it covers go, and loops of quads lead from
    /// their border to its outline.
    fn cut(
        &self,
        w: &mut Work,
        h: &Hole,
        lay: &Lay,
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
                let q = line[0].1;
                return Err(format!(
                    "an opening lies outside its panel, near x {:.2} y {:.2} z {:.2}",
                    q.x, q.y, q.z
                ));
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
                let (a, b) = (line[0], line[line.len() - 1]);
                return Err(format!(
                    "an opening cuts its panel in two: it comes in by side {come} near \
                     x {:.2} y {:.2} z {:.2} and goes out by side {go} near x {:.2} y {:.2} z {:.2}",
                    a.1.x, a.1.y, a.1.z, b.1.x, b.1.y, b.1.z
                ));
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
        // One that runs out over a border has a wide border of loops round
        // it, as far as there is room.
        let mut room = 0.8;
        if touch {
            let fits = |room: f64| {
                let (a, b) = ([lo[0] - room, 0.0], [hi[0] + room, hi[1] + room]);
                let (p, q) = (back_from(side, nu, nv, a), back_from(side, nu, nv, b));
                let own = [p[0].min(q[0]), p[1].min(q[1]), p[0].max(q[0]), p[1].max(q[1])];
                let clear = lay.others.iter().all(|o| {
                    own[2] + 2.6 < o[0]
                        || o[2] + 2.6 < own[0]
                        || own[3] + 2.6 < o[1]
                        || o[3] + 2.6 < own[1]
                });
                let rows = side % 2 == 1
                    || lay.rows.iter().all(|r| {
                        let r = *r as f64;
                        r > own[3] + 1.0
                            || r < own[1] - 1.0
                            || (own[1] + 0.8..own[3] - room - 0.2).contains(&r)
                    });
                clear && rows && b[1] < nd - 1.5 && (at_corner || a[0] > 1.2) && b[0] < na - 1.2
            };
            room = [3.4, 2.6, 1.8, 1.2].into_iter().find(|r| fits(*r)).unwrap_or(0.8);
        }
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
        let corner = |want: f64, real: bool| -> usize {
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
            sharp.filter(|_| real).unwrap_or(near)
        };
        use std::f64::consts::FRAC_PI_4;
        let q3 = FRAC_PI_4 * 3.0;
        let marks = |real: bool| -> Vec<(usize, usize)> {
            let corner = |want: f64| corner(want, real);
            if at_corner {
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
            }
        };
        let good = |m: &Vec<(usize, usize)>| {
            m.windows(2).all(|m| m[1].1 > m[0].1 + n / 60 && m[1].0 > m[0].0)
        };
        // Its real corners, if they follow each other; or else whatever lies
        // that way.
        let Some(marks) = [true, false].map(marks).into_iter().find(good) else {
            return Err("the corners of an opening do not follow each other; give it a rounder outline or a bigger panel".into());
        };
        let place = |t: f64| -> ([f64; 2], V) {
            let i = t.floor() as usize;
            let f = t - i as f64;
            let (a, b) = (line[i % n], line[if touch { (i + 1).min(n - 1) } else { (i + 1) % n }]);
            ([mix(a.0[0], b.0[0], f), mix(a.0[1], b.0[1], f)], a.1.lerp(b.1, f))
        };
        // Where else it bends: the teeth of a door.
        let bends: Vec<usize> = {
            let step = (n / 60).max(1);
            let bend = |i: usize| {
                let (a, b, c) = (line[(i + n - step) % n].1, line[i % n].1, line[(i + step) % n].1);
                1.0 - (b - a).unit().dot((c - b).unit())
            };
            let ends = if touch { 2 * step } else { 0 };
            (ends..n - ends)
                .filter(|i| {
                    bend(*i) > 0.12
                        && (1..=2 * step)
                            .all(|d| bend(*i) >= bend(i + d) && bend(*i) > bend(i + n - d))
                })
                .collect()
        };
        let mut goal: Vec<([f64; 2], V)> = Vec::with_capacity(ring.len());
        for m in marks.windows(2) {
            let ((k0, a), (k1, b)) = (m[0], m[1]);
            // A point on each of its bends, the others evenly between.
            let room = n / 40 + 1;
            let mut own: Vec<usize> = (bends.iter().flat_map(|c| [*c, *c + n]))
                .filter(|c| *c > a + room && *c + room < b)
                .collect();
            own.sort_unstable();
            if k1 - k0 < own.len() + 2 {
                own.clear();
            }
            let mut stops = vec![(k0, a)];
            for (i, c) in own.iter().enumerate() {
                let want =
                    k0 + ((c - a) as f64 / (b - a) as f64 * (k1 - k0) as f64).round() as usize;
                stops.push((want.clamp(stops[i].0 + 1, k1 - (own.len() - i)), *c));
            }
            stops.push((k1, b));
            for s in stops.windows(2) {
                for k in s[0].0..s[1].0 {
                    let f = (k - s[0].0) as f64 / (s[1].0 - s[0].0) as f64;
                    goal.push(place(mix(s[0].1 as f64, s[1].1 as f64, f)));
                }
            }
        }
        if touch {
            goal.push(line[n - 1]);
        }
        // The cells it takes: a block, or only those it covers where a block
        // would reach into the next opening: a slanting door behind a
        // windscreen.
        let mut cells: Vec<[usize; 2]> =
            (j0..j1).flat_map(|j| (i0..i1).map(move |i| [i, j])).collect();
        let close = |o: &[f64; 4]| {
            let (a, b) = ([o[0] - 0.8, o[1] - 0.8], [o[2] + 0.8, o[3] + 0.8]);
            (i0 as f64) < b[0].ceil()
                && (i1 as f64) > a[0].floor()
                && (j0 as f64) < b[1].ceil()
                && (j1 as f64) > a[1].floor()
        };
        if !touch && lay.others.iter().any(close) {
            let flat: Vec<[f64; 2]> = line.iter().map(|a| a.0).collect();
            if let Some((own, round)) = covered(&flat, w.nu, w.nv) {
                goal = paired(&round, &flat, &bends).into_iter().map(place).collect();
                (cells, ring) = (own, round);
            }
        }
        // Remove the cells.
        for [i, j] in &cells {
            let c = back_from(side, nu, nv, [*i as f64 + 0.5, *j as f64 + 0.5]);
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
        let mut loops = ((away / self.size).round() as usize + 1).clamp(2, 6);
        if touch {
            // Short steps along the border it runs out over.
            let long = [0, ring.len() - 1]
                .map(|k| (w.grid[grid_id(w, ring[k]) as usize] - goal[k].1).len())
                .into_iter()
                .fold(0.0, f64::max);
            loops = loops.max((long / self.size / 1.35).ceil() as usize + 1).min(12);
        }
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
        // Where it runs out over a border, the loops' ends lie on the line
        // that was drawn, and one of them on a corner in it.
        let mut feet: [Vec<f64>; 2] = Default::default();
        let foot_side = |k: usize| if k == 0 && at_corner { (side + 3) % 4 } else { side };
        if touch {
            for (e, k) in [0, m - 1].into_iter().enumerate() {
                let s = foot_side(k);
                let on = |a: [f64; 2]| back_from(side, nu, nv, a)[s % 2];
                let r = [ring[k][0] as f64, ring[k][1] as f64];
                let mut t: Vec<f64> = (0..loops)
                    .map(|l| match l {
                        0 => on(goal[k].0),
                        l => mix(on(first[k]), on(r), (l - 1) as f64 / (loops - 1) as f64),
                    })
                    .collect();
                t.push(on(r));
                let (lo, hi) = (t[0].min(t[loops]), t[0].max(t[loops]));
                for knee in &w.knee[s] {
                    let c = *knee as f64;
                    if c <= lo + 0.05 || c >= hi - 0.05 {
                        continue;
                    }
                    let near = (1..loops)
                        .min_by(|a, b| (t[*a] - c).abs().total_cmp(&(t[*b] - c).abs()))
                        .unwrap_or(1);
                    let old = t.clone();
                    for l in 1..loops {
                        t[l] = if l <= near {
                            mix(old[0], c, (old[l] - old[0]) / (old[near] - old[0]))
                        } else {
                            mix(c, old[loops], (old[l] - old[near]) / (old[loops] - old[near]))
                        };
                    }
                }
                feet[e] = t;
            }
        }
        for l in 0..loops {
            for k in 0..m {
                let on_border = touch && (k == 0 || k == m - 1);
                let a = if l == 0 {
                    goal[k].0
                } else {
                    let t = (l - 1) as f64 / (loops - 1) as f64;
                    let r = [ring[k][0] as f64, ring[k][1] as f64];
                    [mix(first[k][0], r[0], t), mix(first[k][1], r[1], t)]
                };
                let mut place = back_from(side, nu, nv, a);
                if on_border {
                    let s = foot_side(k);
                    let foot = &feet[usize::from(k > 0)];
                    let t = foot[l];
                    place[s % 2] = t;
                    let slides = self.slides(1 << s).is_some();
                    if !slides {
                        w.exact.insert(base + (l * m + k) as u32, w.border(s, t));
                    }
                }
                w.at.push(place);
                w.on.push(if on_border && k == 0 && at_corner {
                    1 << ((side + 3) % 4)
                } else if on_border {
                    1 << side
                } else {
                    0
                });
                w.hole.push(if l == 0 { lay.number } else { 0 });
                let new = base + (l * m + k) as u32;
                if l == 0 {
                    w.exact.entry(new).or_insert(goal[k].1);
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
        let taken: std::collections::HashSet<[usize; 2]> = cells.iter().copied().collect();
        for j in b0..=b1 {
            for i in a0..=a1 {
                let within = i > 0
                    && j > 0
                    && [[i - 1, j - 1], [i, j - 1], [i - 1, j], [i, j]]
                        .iter()
                        .all(|c| taken.contains(c));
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

    fn finish(self, w: Work, rims: &mut Vec<Rim>, drawn: &Net) -> Result<Geo, String> {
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
        // Where the body has a crease along a border, the nearest place of the
        // surface may lie on the crease's other side: there the panel goes by
        // its own quads, or its edge would step in and out of line.
        let edge = |i: usize| w.on[i] != 0 || w.hole[i] > 0;
        let mut own: HashMap<usize, V> = HashMap::new();
        for q in &quads {
            let [a, b, c, d] = q.map(|i| p[i as usize]);
            let face = (c - a).cross(d - b);
            // One that looks another way than its corners says nothing.
            let faces = q.iter().fold(V::default(), |a, i| a + normal[*i as usize]).unit();
            if face.unit().dot(faces) < 0.6 {
                continue;
            }
            let face = face * (1.0 / face.len().max(1e-12).sqrt());
            for i in q.iter().map(|i| *i as usize).filter(|i| edge(*i)) {
                *own.entry(i).or_default() += face;
            }
        }
        for (i, m) in own {
            let m = m.unit();
            let turn = m.dot(normal[i]).clamp(-1.0, 1.0).acos();
            let much = smooth(0.10, 0.24, turn) * (1.0 - smooth(0.9, 1.2, turn));
            normal[i] = normal[i].lerp(m, much).unit();
        }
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
                let side = (0..4).find(|s| common & (1 << s) != 0);
                let runs_on = |s: usize| {
                    let list = &self.joined[s];
                    !list.is_empty() && {
                        let l = &drawn.sides[s];
                        let t = l.nearest((p[a as usize] + p[b as usize]) * 0.5).0 / l.length();
                        list.iter().any(|r| (r[0]..=r[1]).contains(&t))
                    }
                };
                let end = match side {
                    _ if hole > 0 => End::Gap,
                    Some(s) if self.ends[s] == End::Gap && runs_on(s) => End::Joined,
                    Some(s) => self.ends[s],
                    None => End::Joined,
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
            // Where the map's border turns back on itself, out lies between
            // the two; further out it would come to lie on other parts.
            let v2 = if v2[0].hypot(v2[1]) > 1.6 {
                let long = |b: &Border| {
                    let (p, q) = (metres[b.a as usize], metres[b.b as usize]);
                    (q[0] - p[0]).hypot(q[1] - p[1])
                };
                let (l1, l2) = (long(b1), long(b2));
                let sum = [0, 1].map(|c| b1.out2[c] * l1 + b2.out2[c] * l2);
                let l = sum[0].hypot(sum[1]).max(1e-9);
                sum.map(|x| x / l)
            } else {
                v2
            };
            let long = v3.len();
            let v3 = if long > 4.0 { v3 * (4.0 / long) } else { v3 };
            (v3, v2)
        };
        let rolled = |b: &Border| f64::from(b.end == End::Gap);
        let roll_of = |i: u32| -> [f64; 2] {
            let h = touching[&i].iter().map(|b| borders[*b].hole).max().unwrap_or(0);
            if h > 0 { self.holes[h as usize - 1].roll } else { self.roll }
        };
        let mut shift: HashMap<u32, (V, [f64; 2])> = HashMap::new();
        for i in touching.keys() {
            shift.insert(*i, solve(*i, &rolled));
        }
        // Where another edge comes near, or the panel runs on into the next
        // one, the net could not stay back as far: the edge is less round there.
        let lines: Vec<Line> = drawn.holes.iter().map(|h| Line::new(h.line.clone())).collect();
        let part: HashMap<u32, f64> = (touching.keys())
            .map(|i| {
                let q = p[*i as usize];
                let hole = touching[i].iter().map(|b| borders[*b].hole).max().unwrap_or(0);
                let share = if hole > 0 {
                    let h = hole as usize - 1;
                    lines[h].nearest(q).1 / self.holes[h].roll[0].max(1e-6)
                } else {
                    let on = w.on[*i as usize];
                    (0..4)
                        .filter(|s| on & (1 << s) != 0 && self.ends[*s] == End::Gap)
                        .map(|s| {
                            let back = drawn.sides[s].nearest(q).1 - self.gap / 2.0;
                            back / self.roll[0].max(1e-6)
                        })
                        .fold(1.0, f64::min)
                };
                (*i, share.clamp(0.02, 1.0))
            })
            .collect();
        let part = |i: u32| part[&i];
        // How far the edge can go in before it comes out on the other side of
        // a thin place: as deep as at its neighbours, if they are less.
        let mut depth: HashMap<u32, f64> = (touching.keys())
            .map(|i| {
                let ([r, deep], m) = (roll_of(*i), normal[*i as usize]);
                let from = p[*i as usize] + shift[i].0 * (r * part(*i));
                let fits = |d: &f64| {
                    let end = from - m * (deep * d);
                    let (q, k) = self.on.snap(end);
                    (end - q).dot(k) < -0.6 * (deep * d).min(0.012)
                };
                let d = [1.0, 0.75, 0.55, 0.4, 0.28, 0.18].into_iter().find(fits).unwrap_or(0.12);
                (*i, deep * d)
            })
            .collect();
        for _ in 0..2 {
            let was = depth.clone();
            for b in &borders {
                let (da, db) = (was[&b.a], was[&b.b]);
                for (i, o) in [(b.a, db), (b.b, da)] {
                    if let Some(d) = depth.get_mut(&i) {
                        *d = d.min(o * 1.25);
                    }
                }
            }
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
        let mut quads = quads;
        for q in &mut quads {
            let mat = if rim_cell(q) { self.rim.map_or(self.mat, |r| r.1) } else { self.mat };
            let named = q.map(|i| name[i as usize]);
            // A sliver that came to lie over its neighbour still looks out,
            // and so does the other side of it.
            let up = named.iter().fold(V::default(), |a, i| a + g.n[*i as usize]);
            if g.face_normal(named).dot(up) < 0.0 {
                q.reverse();
            }
            g.quad(q.map(|i| name[i as usize]), mat);
        }
        // The rolled edges and what lies behind them; a rim goes round them.
        let edge = self.rim.map_or(self.mat, |r| r.1);
        let mut rows: HashMap<u32, Vec<u32>> = HashMap::new();
        let mut row_of = |g: &mut Geo, i: u32| -> Vec<u32> {
            if let Some(r) = rows.get(&i) {
                return r.clone();
            }
            let (out, out2) = shift[&i];
            let (r, deep) = (roll_of(i)[0] * part(i), depth[&i]);
            let (at, m) = (g.p[name[i as usize] as usize], g.n[name[i as usize] as usize]);
            let uv = metres[i as usize];
            let long = out.len().max(1e-6);
            let flat = out * (1.0 / long);
            let half = std::f64::consts::FRAC_1_SQRT_2;
            // Never lower than the edge goes: it would turn back up.
            let drop = r.min(deep * 0.9);
            let steps = [
                (half * r, (1.0 - half) * drop, 0.785 * r),
                (r, drop, 1.571 * r),
                (r, deep, 1.571 * r + deep - drop),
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
                    let common = w.on[b.a as usize] & w.on[b.b as usize];
                    if b.hole == 0
                        && let Some(side) = (0..4).find(|s| common & (1 << s) != 0)
                    {
                        let at = |r: &[u32]| g.p[r[2] as usize];
                        let n = (normal[b.a as usize] + normal[b.b as usize]).unit();
                        rims.push(Rim { side, a: at(&ra), b: at(&rb), n, out: b.out });
                    }
                    for k in 0..3 {
                        g.quad([ra[k], ra[k + 1], rb[k + 1], rb[k]], edge);
                    }
                }
                End::Joined => {
                    // A lip under the next panel, so that no light comes
                    // through between two that run into each other. It dives
                    // steeply: in a bend the two follow the shape at other
                    // places, and it must not come out between them. In the
                    // pictures it lies under the skin itself: dark places and
                    // worn edges of its own would draw a line where the metal
                    // goes on (and so would a steeper lip, taken for an edge).
                    let mut lip = |g: &mut Geo, i: u32| -> u32 {
                        *skirts.entry(i).or_insert_with(|| {
                            let (out, out2) =
                                solve(i, &|b: &Border| f64::from(b.end == End::Joined));
                            let at = name[i as usize] as usize;
                            let (q, m) = (g.p[at], g.n[at]);
                            let uv = metres[i as usize];
                            let id = g.vert(
                                q + out * 0.003 - m * 0.0021,
                                [uv[0] - out2[0] * 0.0015, uv[1] - out2[1] * 0.0015],
                                0,
                            );
                            g.n.push(m);
                            id
                        })
                    };
                    let (la, lb) = (lip(&mut g, b.a), lip(&mut g, b.b));
                    g.quad([name[b.a as usize], la, lb, name[b.b as usize]], edge);
                }
                End::Middle => {}
            }
        }
        // The other side: the same net a little deeper, and the inner face
        // of every rolled edge.
        let mut inside = Geo::default();
        // It takes less of the picture than the side everybody looks at.
        const SMALL: f64 = 0.4;
        if let Some(mat) = self.back {
            let least = self.holes.iter().fold(self.roll[1], |a, h| a.min(h.roll[1]));
            let thick = (least * 0.8).clamp(0.0008, 0.0034);
            let mut deeper: HashMap<u32, u32> = HashMap::new();
            let mut under = |inside: &mut Geo, i: u32| -> u32 {
                *deeper.entry(i).or_insert_with(|| {
                    let k = name[i as usize] as usize;
                    let (at, m) = (g.p[k], g.n[k]);
                    let id = inside.vert(at - m * thick, metres[i as usize].map(|c| c * SMALL), 0);
                    inside.n.push(-m);
                    id
                })
            };
            for q in &quads {
                let [a, b, c, d] = q.map(|i| under(&mut inside, i));
                inside.quad([d, c, b, a], mat);
            }
            let mut lips: HashMap<u32, [u32; 4]> = HashMap::new();
            for b in borders.iter().filter(|b| b.end == End::Gap) {
                let mut col = |i: u32| -> [u32; 4] {
                    if let Some(l) = lips.get(&i) {
                        return *l;
                    }
                    let (end, m) = (g.p[rows[&i][3] as usize], g.n[name[i as usize] as usize]);
                    let flat = shift[&i].0.unit();
                    let (uv, out2) = (metres[i as usize], shift[&i].1);
                    let mut put = |q: V, n: V, along: f64| {
                        let uv = [0, 1].map(|c| (uv[c] + out2[c] * along) * SMALL);
                        inside.n.push(n);
                        inside.vert(q, uv, 0)
                    };
                    let l = [
                        put(end, -m, 0.024),
                        put(end - flat * 0.0020, -m, 0.020),
                        put(end - flat * 0.0020, -flat, 0.020),
                        under(&mut inside, i),
                    ];
                    lips.insert(i, l);
                    l
                };
                let (ca, cb) = (col(b.a), col(b.b));
                for k in [0, 2] {
                    inside.quad([ca[k], ca[k + 1], cb[k + 1], cb[k]], mat);
                }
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
                        let (at, m) = (g.p[last], g.n[name[i as usize] as usize]);
                        let out = shift[&i].0.unit();
                        // Square to the skin, if nothing else was said.
                        let dir = dir.unwrap_or(-m);
                        // It faces across its own way down, not across the
                        // skin's, which may lean.
                        let across = m.cross(out).cross(dir);
                        let looks = if across.len() < 0.05 {
                            out
                        } else if across.dot(out) < 0.0 {
                            -across.unit()
                        } else {
                            across.unit()
                        };
                        // The well is a little wider than its mouth: it goes
                        // out as much as it goes down, so that no part of the
                        // wall lies flat under the skin.
                        let wide = 0.012f64.min(deep * 0.3);
                        [0.0, wide, mix(wide, deep, 0.5), deep].map(|down: f64| {
                            let q = at + dir * down + looks * down.min(wide);
                            let id = walls.vert(q, [q.y + q.z, down], 0);
                            walls.n.push(looks);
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
            if !inside.p.is_empty() {
                let [lu, lv] = [&w.su, &w.sv].map(|l| l.last().unwrap_or(&0.0) * SMALL);
                inside = joined_with_mirror(inside, s, lu, lv);
            }
        }
        for more in [walls, inside] {
            if !more.p.is_empty() {
                g.add(more);
            }
        }
        Ok(g)
    }
}

/// Evens the net out on the surface. A point only laid on the nearest place
/// never comes to lie on an edge of the shape: all of them slip down one side
/// of it or the other, and one row of quads cuts the edge off. So each point
/// is pulled to between its neighbours, in the shares its lines were meant to
/// stand apart, and laid on again. Rows on a guide only move along it, and
/// points that `held` puts on a crest (its number and two) along that.
fn settle(w: &mut Work, on: &Master, rows: &[usize], guides: &[Line], held: &[u32], rounds: usize) {
    let (nu, nv) = (w.nu, w.nv);
    if nu < 3 || nv < 2 {
        return;
    }
    for round in 0..rounds {
        // Both ways in turn, so that nothing is pushed to one side.
        for a in 1..nv {
            let j = if round % 2 == 0 { a } else { nv - a };
            let guide = rows.iter().position(|r| *r == j);
            for b in 1..nu {
                let i = if round % 4 < 2 { b } else { nu - b };
                let id = w.id(i, j);
                let (hl, hr) = (w.su[i] - w.su[i - 1], w.su[i + 1] - w.su[i]);
                let (hl, hr) = (hl.max(1e-5), hr.max(1e-5));
                let along = (w.grid[id - 1] * hr + w.grid[id + 1] * hl) * (1.0 / (hl + hr));
                if let Some(g) = guide {
                    let p = w.grid[id].lerp(along, 0.8);
                    w.grid[id] = guides[g].along(guides[g].nearest(p).0);
                    continue;
                }
                let (hb, ht) = (w.sv[j] - w.sv[j - 1], w.sv[j + 1] - w.sv[j]);
                let (hb, ht) = (hb.max(1e-5), ht.max(1e-5));
                let up = (w.grid[id - nu - 1] * ht + w.grid[id + nu + 1] * hb) * (1.0 / (hb + ht));
                let (ku, kv) = (1.0 / (hl * hr), 1.0 / (hb * ht));
                let want = (along * ku + up * kv) * (1.0 / (ku + kv));
                if let Some(h @ 2..) = held.get(id).copied() {
                    let l = &on.crests[h as usize - 2];
                    let p = w.grid[id].lerp(want, 0.5);
                    w.grid[id] = l.along(l.nearest(p).0);
                    continue;
                }
                w.grid[id] = on.snap(w.grid[id].lerp(want, 0.85)).0;
            }
        }
    }
}

/// Lays points of the net right on the edges of the shape that run across its
/// lines: an edge that passes between two points shows as a row of teeth in
/// the light. Gives for each point 0 (free), 1 (a border's or a guide's) or
/// the number of its edge and two.
fn onto(w: &mut Work, on: &Master, rows: &[usize]) -> Vec<u32> {
    let (nu, nv) = (w.nu, w.nv);
    if nu < 3 || nv < 3 || on.crests.is_empty() {
        return Vec::new();
    }
    let mut held: Vec<u32> = (0..w.grid.len())
        .map(|id| {
            let (i, j) = (id % (nu + 1), id / (nu + 1));
            u32::from(i == 0 || i == nu || j == 0 || j == nv || rows.contains(&j))
        })
        .collect();
    let (mut lo, mut hi) = (w.grid[0], w.grid[0]);
    for p in &w.grid {
        lo = v(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
        hi = v(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
    }
    const ROOM: f64 = 0.02;
    let inside = |p: &V| {
        (lo.x - ROOM..=hi.x + ROOM).contains(&p.x)
            && (lo.y - ROOM..=hi.y + ROOM).contains(&p.y)
            && (lo.z - ROOM..=hi.z + ROOM).contains(&p.z)
    };
    let mut moved: BTreeSet<usize> = BTreeSet::new();
    for (k, line) in on.crests.iter().enumerate() {
        let own = k as u32 + 2;
        let Some(some) = line.p.iter().position(inside) else { continue };
        let long = line.length();
        // Across the lines it cuts most steeply first.
        let (mut near, mut least) = (0, f64::MAX);
        for (id, p) in w.grid.iter().enumerate() {
            let d = (*p - line.p[some]).len();
            if d < least {
                (near, least) = (id, d);
            }
        }
        let (i, j) = ((near % (nu + 1)).min(nu - 1), (near / (nu + 1)).min(nv - 1));
        let id = j * (nu + 1) + i;
        let way = line.tangent(line.nearest(w.grid[id]).0);
        let right = (w.grid[id + 1] - w.grid[id]).unit().dot(way).abs();
        let up = (w.grid[id + nu + 1] - w.grid[id]).unit().dot(way).abs();
        for pass in 0..2 {
            let columns = (pass == 0) == (right > up);
            let (outer, inner) = if columns { (nu, nv) } else { (nv, nu) };
            let id = |o: usize, i: usize| {
                if columns { i * (nu + 1) + o } else { o * (nu + 1) + i }
            };
            for o in 1..outer {
                let mut i = 0;
                while i < inner {
                    let (a, b) = (id(o, i), id(o, i + 1));
                    i += 1;
                    let (pa, pb) = (w.grid[a], w.grid[b]);
                    let step = (pb - pa).len();
                    if !inside(&pa) || step < 1e-6 {
                        continue;
                    }
                    let (sa, da) = line.nearest(pa);
                    if da > step * 1.5 + 0.001 {
                        continue;
                    }
                    let (sb, db) = line.nearest(pb);
                    if da + db > step * 1.6 + 1e-4 {
                        continue;
                    }
                    let end = |s: f64| s < 1e-6 || s > long - 1e-6;
                    if end(sa) && end(sb) {
                        continue;
                    }
                    let mid = (sa + sb) * 0.5;
                    let side = on.snap(line.along(mid)).1.cross(line.tangent(mid));
                    let xa = (pa - line.along(sa)).dot(side);
                    let xb = (pb - line.along(sb)).dot(side);
                    if xa * xb > 0.0 || xa == xb {
                        continue;
                    }
                    let f = xa.abs() / (xa.abs() + xb.abs());
                    if (held[a] == own && f < 0.25) || (held[b] == own && f > 0.75) {
                        continue;
                    }
                    // The nearer one, or the other when that has its own place.
                    let ((one, gap), other) = if f < 0.5 { ((a, f), b) } else { ((b, 1.0 - f), a) };
                    let pick = if held[one] == 0 {
                        one
                    } else if held[other] == 0 && gap * step > 0.004 {
                        other
                    } else {
                        continue;
                    };
                    let to = line.along(line.nearest(pa.lerp(pb, f)).0);
                    let by = to - w.grid[pick];
                    w.grid[pick] = to;
                    held[pick] = own;
                    // The ones beside it make room.
                    let at = if pick == a { i as i64 - 1 } else { i as i64 };
                    for (d, much) in [(1, 0.6), (2, 0.3)] {
                        for n in [at - d, at + d] {
                            if n < 1 || n >= inner as i64 {
                                continue;
                            }
                            let n = id(o, n as usize);
                            if held[n] == 0 {
                                w.grid[n] += by * much;
                                moved.insert(n);
                            }
                        }
                    }
                }
            }
        }
    }
    for id in moved {
        if held[id] == 0 {
            w.grid[id] = on.snap(w.grid[id]).0;
        }
    }
    held
}

/// More grid lines where the surface bends sharply across them, along a crest
/// or in the turn of a wing: between two points far apart the light would run
/// in steps there. Tells whether there are any.
fn denser(w: &mut Work, on: &Master, rows: &mut [usize]) -> bool {
    // Between two neighbours the surface turns by this much at most (7
    // degrees) wherever that goes on for a hand's width; no step gets shorter
    // than this.
    const TURN: f64 = 0.12;
    const FOR: f64 = 0.09;
    const LEAST: f64 = 0.005;
    let (nu, nv) = (w.nu, w.nv);
    if nu < 3 || nv < 2 {
        return false;
    }
    let normal: Vec<V> = w.grid.iter().map(|p| on.snap(*p).1).collect();
    let parts = |n: usize, across: usize, id: &dyn Fn(usize, usize) -> usize| -> Vec<usize> {
        (0..n)
            .map(|k| {
                let mut all: Vec<[f64; 3]> = (0..=across)
                    .map(|i| {
                        let (a, b) = (id(k, i), id(k + 1, i));
                        let (c, d) = (id(k, i.saturating_sub(1)), id(k, (i + 1).min(across)));
                        [
                            normal[a].dot(normal[b]).clamp(-1.0, 1.0).acos(),
                            (w.grid[d] - w.grid[c]).len() * 0.5,
                            (w.grid[b] - w.grid[a]).len(),
                        ]
                    })
                    .collect();
                all.sort_by(|a, b| b[0].total_cmp(&a[0]));
                let mut long = 0.0;
                let sharp = all.iter().find(|a| {
                    long += a[1];
                    long > FOR
                });
                let Some([turn, _, step]) = sharp else { return 1 };
                let most = (step / LEAST).floor().clamp(1.0, 4.0);
                (turn / TURN).ceil().clamp(1.0, most) as usize
            })
            .collect()
    };
    let up = parts(nv, nu, &|k, i| k * (nu + 1) + i);
    let along = parts(nu, nv, &|k, i| i * (nu + 1) + k);
    if up.iter().chain(&along).all(|n| *n == 1) {
        return false;
    }
    // Each new line: the old one before it and how far it is to the next.
    let lines = |parts: &[usize]| -> Vec<(usize, f64)> {
        let mut all: Vec<(usize, f64)> = (parts.iter().enumerate())
            .flat_map(|(k, n)| (0..*n).map(move |i| (k, i as f64 / *n as f64)))
            .collect();
        all.push((parts.len(), 0.0));
        all
    };
    let (new_rows, new_columns) = (lines(&up), lines(&along));
    let between = |s: &[f64], at: &[(usize, f64)]| -> Vec<f64> {
        at.iter().map(|(k, f)| mix(s[*k], s[(k + 1).min(s.len() - 1)], *f)).collect()
    };
    let index = |k: usize, parts: &[usize]| parts[..k].iter().sum::<usize>();
    let rung: [Vec<f64>; 4] = std::array::from_fn(|s| {
        between(&w.rung[s], if s % 2 == 0 { &new_columns } else { &new_rows })
    });
    let (n, m) = (new_columns.len() - 1, new_rows.len() - 1);
    let mut grid = Vec::with_capacity((n + 1) * (m + 1));
    for (b, (j, fj)) in new_rows.iter().enumerate() {
        for (a, (i, fi)) in new_columns.iter().enumerate() {
            let g = |i: usize, j: usize| w.grid[j.min(nv) * (nu + 1) + i.min(nu)];
            if *fi == 0.0 && *fj == 0.0 {
                grid.push(g(*i, *j));
                continue;
            }
            let side = match (a, b) {
                (_, 0) => Some((0, a)),
                (_, y) if y == m => Some((2, a)),
                (0, _) => Some((3, b)),
                (x, _) if x == n => Some((1, b)),
                _ => None,
            };
            grid.push(if let Some((s, k)) = side {
                w.rail[s].along(rung[s][k])
            } else {
                let p = (g(*i, *j).lerp(g(i + 1, *j), *fi))
                    .lerp(g(*i, j + 1).lerp(g(i + 1, j + 1), *fi), *fj);
                on.snap(p).0
            });
        }
    }
    for (s, knees) in w.knee.iter_mut().enumerate() {
        for k in knees {
            *k = index(*k, if s % 2 == 0 { &along } else { &up });
        }
    }
    for r in rows {
        *r = index(*r, &up);
    }
    (w.su, w.sv) = (between(&w.su, &new_columns), between(&w.sv, &new_rows));
    (w.grid, w.rung, w.nu, w.nv) = (grid, rung, n, m);
    true
}

/// The inner edge of a pane's border runs along the outline at the border's
/// width, also where the rows meet the outline askew; the rest of the net
/// follows it.
fn framed(w: &mut Work, on: &Master, width: f64, ends: &[End; 4]) {
    let (nu, nv) = (w.nu, w.nv);
    if nu < 5 || nv < 5 {
        return;
    }
    let id = |side: usize, k: usize, deep: usize| -> usize {
        let (i, j) = match side {
            0 => (k, deep),
            1 => (nu - deep, k),
            2 => (k, nv - deep),
            _ => (deep, k),
        };
        j * (nu + 1) + i
    };
    let plan = w.grid.clone();
    for side in 0..4 {
        if ends[side] == End::Middle {
            continue;
        }
        let n = if side % 2 == 0 { nu } else { nv };
        // The sides that meet its lower and its higher end.
        let beside = if side % 2 == 0 { [3, 1] } else { [0, 2] };
        let long = w.rung[side][n];
        // How straight the outline runs through both of its ends.
        let straight = [0, n].map(|k| {
            let c = plan[id(side, k, 0)];
            let along = plan[id(side, if k == 0 { 1 } else { n - 1 }, 0)];
            let other = plan[id(side, k, 1)];
            smooth(0.6, 0.9, -(along - c).unit().dot((other - c).unit()))
        });
        for k in 1..n {
            let corner = [k == 1, k == n - 1];
            if (0..2).any(|e| corner[e] && ends[beside[e]] != End::Middle) {
                continue;
            }
            let (p, n_up) = on.snap(plan[id(side, k, 0)]);
            let along = (plan[id(side, k + 1, 0)] - plan[id(side, k - 1, 0)]).unit();
            let inwards = n_up.cross(along).unit();
            let far = plan[id(side, k, 3)] - p;
            let inwards = if inwards.dot(far) < 0.0 { inwards * -1.0 } else { inwards };
            let own = plan[id(side, k, 1)];
            // Narrow panes have a narrower one.
            let over = (plan[id(side, k, if side % 2 == 0 { nv } else { nu })] - p).len();
            let to = p + inwards * width.min(over * 0.34);
            let shift = (to - own).dot(along).abs();
            // At a real corner the cells of both borders share a point.
            let mut much = 1.0;
            for e in 0..2 {
                if ends[beside[e]] == End::Middle {
                    continue;
                }
                let away = if e == 0 { w.rung[side][k] } else { long - w.rung[side][k] };
                let free = smooth(width, width + (width * 3.0).max(shift * 3.0), away);
                much *= mix(free, 1.0, straight[e]);
            }
            w.grid[id(side, k, 1)] = on.snap(own.lerp(to, much)).0;
        }
    }
    for round in 0..32 {
        for j in 2..=nv - 2 {
            for i in 2..=nu - 2 {
                let at = |i: usize, j: usize| w.grid[j * (nu + 1) + i];
                let mid = (at(i - 1, j) + at(i + 1, j) + at(i, j - 1) + at(i, j + 1)) * 0.25;
                let k = j * (nu + 1) + i;
                w.grid[k] = w.grid[k].lerp(mid, 0.5);
            }
        }
        if round % 8 == 7 {
            for j in 2..=nv - 2 {
                for i in 2..=nu - 2 {
                    let k = j * (nu + 1) + i;
                    w.grid[k] = on.snap(w.grid[k]).0;
                }
            }
        }
    }
}

/// Where a panel's corner is nearly straight, the net's lines would crowd
/// together in it: they are spread there. A rim keeps its width: its inner
/// edge runs along the outline.
fn ease(w: &mut Work, on: &Master, rim: Option<f64>) {
    const N: usize = 9;
    let (nu, nv) = (w.nu, w.nv);
    if nu < 6 || nv < 6 {
        return;
    }
    let size = N.min(nu - 2).min(nv - 2);
    for (right, top) in [(false, false), (true, false), (true, true), (false, true)] {
        let id = |i: usize, j: usize| -> usize {
            let (i, j) = (if right { nu - i } else { i }, if top { nv - j } else { j });
            j * (nu + 1) + i
        };
        let c = w.grid[id(0, 0)];
        let (a, b) = ((w.grid[id(1, 0)] - c).unit(), (w.grid[id(0, 1)] - c).unit());
        let wide = -a.dot(b);
        if wide < 0.6 {
            continue;
        }
        let much = smooth(0.6, 0.9, wide);
        if let Some(width) = rim {
            // From the edge's point inwards; `a` and `b` are its neighbours,
            // `far` lies further in and `over` on the other side.
            let mut set = |[at, a, b, to, far, over]: [usize; 6]| {
                let (p, n) = on.snap(w.grid[at]);
                let d = n.cross(w.grid[b] - w.grid[a]).unit();
                let d = if d.dot(w.grid[far] - w.grid[at]) < 0.0 { d * -1.0 } else { d };
                let most = (w.grid[over] - w.grid[at]).len() * 0.34;
                w.grid[to] = on.snap(p + d * width.min(most)).0;
            };
            set([id(0, 0), id(1, 0), id(0, 1), id(1, 1), id(3, 3), id(nu, nv)]);
        }
        let first = 1 + usize::from(rim.is_some());
        for round in 0..3 {
            for _ in 0..30 {
                for j in first..=size {
                    for i in first..=size {
                        let far = (i.max(j) as f64 - 1.0) / size as f64;
                        let f = 0.7 * much * (1.0 - smooth(0.35, 1.0, far));
                        let mid = (w.grid[id(i - 1, j)]
                            + w.grid[id(i + 1, j)]
                            + w.grid[id(i, j - 1)]
                            + w.grid[id(i, j + 1)])
                            * 0.25;
                        let k = id(i, j);
                        w.grid[k] = w.grid[k].lerp(mid, f);
                    }
                }
            }
            if round < 3 {
                for j in first..=size {
                    for i in first..=size {
                        let k = id(i, j);
                        w.grid[k] = on.snap(w.grid[k]).0;
                    }
                }
            }
        }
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
