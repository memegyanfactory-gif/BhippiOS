//! Vectors, smooth curves, chance and noise for the vehicle maker.

use std::ops::{Add, AddAssign, Mul, Neg, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct V {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

pub(crate) const X: V = V { x: 1.0, y: 0.0, z: 0.0 };
pub(crate) const Y: V = V { x: 0.0, y: 1.0, z: 0.0 };
pub(crate) const Z: V = V { x: 0.0, y: 0.0, z: 1.0 };

pub(crate) const fn v(x: f64, y: f64, z: f64) -> V {
    V { x, y, z }
}

impl Add for V {
    type Output = V;
    fn add(self, o: V) -> V {
        v(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}
impl AddAssign for V {
    fn add_assign(&mut self, o: V) {
        *self = *self + o;
    }
}
impl Sub for V {
    type Output = V;
    fn sub(self, o: V) -> V {
        v(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}
impl Mul<f64> for V {
    type Output = V;
    fn mul(self, s: f64) -> V {
        v(self.x * s, self.y * s, self.z * s)
    }
}
impl Neg for V {
    type Output = V;
    fn neg(self) -> V {
        self * -1.0
    }
}

impl V {
    pub fn of32(a: [f32; 3]) -> V {
        V::of(a.map(f64::from))
    }
    pub fn of(a: [f64; 3]) -> V {
        v(a[0], a[1], a[2])
    }
    pub fn dot(self, o: V) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    pub fn cross(self, o: V) -> V {
        v(self.y * o.z - self.z * o.y, self.z * o.x - self.x * o.z, self.x * o.y - self.y * o.x)
    }
    pub fn len(self) -> f64 {
        self.dot(self).sqrt()
    }
    pub fn unit(self) -> V {
        let l = self.len();
        if l > 1e-12 { self * (1.0 / l) } else { Y }
    }
    pub fn lerp(self, o: V, t: f64) -> V {
        self + (o - self) * t
    }
    pub fn mirrored(self) -> V {
        v(-self.x, self.y, self.z)
    }
    pub fn f32(self) -> [f32; 3] {
        [self.x as f32, self.y as f32, self.z as f32]
    }
    pub fn axis(self, k: usize) -> f64 {
        [self.x, self.y, self.z][k]
    }
}

pub(crate) fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

pub(crate) fn smooth(lo: f64, hi: f64, x: f64) -> f64 {
    let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Turns `p` round `axis` (a unit vector) through the origin.
pub(crate) fn turn(p: V, axis: V, angle: f64) -> V {
    let (s, c) = angle.sin_cos();
    p * c + axis.cross(p) * s + axis * (axis.dot(p) * (1.0 - c))
}

/// Turns by degrees about X, then Y, then Z.
pub(crate) fn turned(p: V, deg: [f64; 3]) -> V {
    let p = turn(p, X, deg[0].to_radians());
    let p = turn(p, Y, deg[1].to_radians());
    turn(p, Z, deg[2].to_radians())
}

/// A smooth value through sorted (x, y) stops without overshoot (monotone
/// cubic, Fritsch and Carlson).
pub(crate) fn through(stops: &[(f64, f64)], x: f64) -> f64 {
    let n = stops.len();
    if n == 0 {
        return 0.0;
    }
    if x <= stops[0].0 {
        return stops[0].1;
    }
    if x >= stops[n - 1].0 {
        return stops[n - 1].1;
    }
    let i = stops.iter().rposition(|s| s.0 <= x).unwrap_or(0).min(n - 2);
    let slope = |k: usize| {
        let d = stops[k + 1].0 - stops[k].0;
        if d.abs() < 1e-12 { 0.0 } else { (stops[k + 1].1 - stops[k].1) / d }
    };
    let tangent = |k: usize| {
        if k == 0 {
            slope(0)
        } else if k == n - 1 {
            slope(n - 2)
        } else {
            let (a, b) = (slope(k - 1), slope(k));
            if a * b <= 0.0 { 0.0 } else { 2.0 * a * b / (a + b) }
        }
    };
    let h = stops[i + 1].0 - stops[i].0;
    let t = (x - stops[i].0) / h;
    let (t2, t3) = (t * t, t * t * t);
    stops[i].1 * (2.0 * t3 - 3.0 * t2 + 1.0)
        + tangent(i) * h * (t3 - 2.0 * t2 + t)
        + stops[i + 1].1 * (3.0 * t2 - 2.0 * t3)
        + tangent(i + 1) * h * (t3 - t2)
}

/// A line of points with the way along it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Line {
    pub p: Vec<V>,
    /// The way from the start to each point.
    pub at: Vec<f64>,
}

impl Line {
    pub fn new(p: Vec<V>) -> Line {
        let mut at = Vec::with_capacity(p.len());
        let mut sum = 0.0;
        for (i, q) in p.iter().enumerate() {
            if i > 0 {
                sum += (*q - p[i - 1]).len();
            }
            at.push(sum);
        }
        Line { p, at }
    }
    pub fn length(&self) -> f64 {
        self.at.last().copied().unwrap_or(0.0)
    }
    /// The place a share `t` (0 to 1) of the way along.
    pub fn get(&self, t: f64) -> V {
        self.along(t * self.length())
    }
    pub fn along(&self, s: f64) -> V {
        let n = self.p.len();
        if n == 0 {
            return V::default();
        }
        if n == 1 || s <= 0.0 {
            return self.p[0];
        }
        if s >= self.length() {
            return self.p[n - 1];
        }
        let i = self.at.partition_point(|a| *a <= s).clamp(1, n - 1);
        let span = self.at[i] - self.at[i - 1];
        let t = if span > 1e-12 { (s - self.at[i - 1]) / span } else { 0.0 };
        self.p[i - 1].lerp(self.p[i], t)
    }
    pub fn tangent(&self, s: f64) -> V {
        let e = (self.length() * 0.002).max(1e-5);
        (self.along(s + e) - self.along(s - e)).unit()
    }
    /// The way along to the point nearest to `q`, and how far off it is.
    pub fn nearest(&self, q: V) -> (f64, f64) {
        let mut best = (0.0, f64::MAX);
        for i in 1..self.p.len() {
            let (a, b) = (self.p[i - 1], self.p[i]);
            let ab = b - a;
            let t = ((q - a).dot(ab) / ab.dot(ab).max(1e-18)).clamp(0.0, 1.0);
            let d = (a + ab * t - q).len();
            if d < best.1 {
                best = (self.at[i - 1] + ab.len() * t, d);
            }
        }
        best
    }
    /// The part between two ways along, in that order.
    pub fn part(&self, from: f64, to: f64) -> Line {
        let (lo, hi) = (from.min(to), from.max(to));
        let mut p = vec![self.along(lo)];
        for (q, s) in self.p.iter().zip(&self.at) {
            if *s > lo + 1e-6 && *s < hi - 1e-6 {
                p.push(*q);
            }
        }
        p.push(self.along(hi));
        if from > to {
            p.reverse();
        }
        Line::new(p)
    }
    /// Shares of the way, closer together where it turns: the chords stay
    /// within `off` of the line, and none is longer than `most`, nor cut
    /// once more when it is shorter than `least`.
    pub fn stops(&self, off: f64, most: f64, least: f64) -> Vec<f64> {
        let mut out = vec![0.0];
        let mut todo = vec![(0.0, 1.0)];
        while let Some((a, b)) = todo.pop() {
            let p = self.get(a);
            let way = (self.get(b) - p).unit();
            let beside = |i: i32| {
                let e = self.get(mix(a, b, f64::from(i) / 8.0)) - p;
                (e - way * e.dot(way)).len()
            };
            let far = (1..8).map(beside).fold(0.0, f64::max);
            let long = (b - a) * self.length();
            if long > least && (far > off || long > most) {
                let m = (a + b) / 2.0;
                todo.push((m, b));
                todo.push((a, m));
            } else {
                out.push(b);
            }
        }
        out
    }
    /// As even as it gets while no place of it moves by more than `most`:
    /// the small waves of measured points go, whatever is shorter than
    /// `wave`; real bends stay. Its ends stay where they are; where `middle`
    /// says so, one of them lies in the vehicle's middle and is crossed
    /// without a kink.
    pub fn faired(&self, most: f64, wave: f64, middle: [bool; 2]) -> Line {
        let long = self.length();
        if self.p.len() < 4 || long < wave * 0.2 {
            return self.clone();
        }
        let n = ((long / 0.007).round() as usize).clamp(32, 480);
        let q = self.even(n);
        // Past the middle it goes on as its own mirror image.
        let more = n.min(48);
        let mut p: Vec<V> = Vec::with_capacity(n + 1 + 2 * more);
        let before = if middle[0] { more } else { 0 };
        if middle[0] {
            p.extend((1..=more).rev().map(|i| q[i].mirrored()));
        }
        p.extend(&q);
        if middle[1] {
            p.extend((1..=more).map(|i| q[n - i].mirrored()));
        }
        let h = long / n as f64;
        let price = (wave / std::f64::consts::TAU / h).powi(6);
        let m = p.len();
        let mut hold = vec![1.0f64; m];
        hold[0] = 1e9;
        hold[m - 1] = 1e9;
        let mut out = p.clone();
        for _ in 0..60 {
            out = eased(&p, &hold, price);
            let mut far = 0.0f64;
            for i in 1..m - 1 {
                let d = (out[i] - p[i]).len();
                far = far.max(d);
                if d > most {
                    hold[i] = (hold[i] * (d / most).powi(2).min(30.0)).min(1e9);
                }
            }
            if far <= most * 1.05 {
                break;
            }
        }
        let mut out = out[before..=before + n].to_vec();
        for (end, is) in [(0, middle[0]), (n, middle[1])] {
            if is {
                out[end].x = 0.0;
            } else {
                out[end] = q[end];
            }
        }
        Line::new(out)
    }
    /// `n` + 1 points evenly along.
    pub fn even(&self, n: usize) -> Vec<V> {
        (0..=n).map(|i| self.get(i as f64 / n as f64)).collect()
    }
}

/// The points `q`, each held by its weight in `hold`, with a price on every
/// change of bending (Whittaker's smoothing with third differences).
fn eased(q: &[V], hold: &[f64], price: f64) -> Vec<V> {
    let n = q.len();
    const D: [f64; 4] = [-1.0, 3.0, -3.0, 1.0];
    // The matrix: its diagonal and the three beside it.
    let mut a = vec![[0.0f64; 4]; n];
    for i in 0..n {
        a[i][0] = hold[i];
    }
    for i in 0..n.saturating_sub(3) {
        for j in 0..4 {
            for k in j..4 {
                a[i + j][k - j] += price * D[j] * D[k];
            }
        }
    }
    // Cholesky within the band, then both ways through it.
    let mut l = vec![[0.0f64; 4]; n];
    for i in 0..n {
        // l[i][k] is the entry of row i, k to the left of the diagonal.
        for k in (0..4).rev() {
            let Some(j) = i.checked_sub(k) else { continue };
            let mut s = a[j][k];
            for m in 1..4 {
                if m + k < 4 && j >= m {
                    s -= l[i][k + m] * l[j][m];
                }
            }
            l[i][k] = if k == 0 { s.max(1e-300).sqrt() } else { s / l[j][0] };
        }
    }
    let mut x: Vec<V> = q.iter().zip(hold).map(|(p, h)| *p * *h).collect();
    for i in 0..n {
        for k in 1..4.min(i + 1) {
            let b = x[i - k];
            x[i] = x[i] - b * l[i][k];
        }
        x[i] = x[i] * (1.0 / l[i][0]);
    }
    for i in (0..n).rev() {
        for k in 1..4 {
            if i + k < n {
                let b = x[i + k];
                x[i] = x[i] - b * l[i + k][k];
            }
        }
        x[i] = x[i] * (1.0 / l[i][0]);
    }
    x
}

/// A smooth curve through points (centripetal Catmull-Rom), `per` steps for
/// each span. `corners[i]`: the curve breaks there.
pub(crate) fn spline(p: &[V], corners: &[bool], closed: bool, per: usize) -> Vec<V> {
    spline_from(p, corners, closed, per, [false; 2])
}

/// The same; where `middle` says so, its start or end lies on the vehicle's
/// middle plane and runs straight across it, into its own mirror image.
pub(crate) fn spline_from(
    p: &[V],
    corners: &[bool],
    closed: bool,
    per: usize,
    middle: [bool; 2],
) -> Vec<V> {
    let n = p.len();
    if n < 3 && !closed {
        let mut out = Vec::new();
        for i in 1..n {
            for k in 0..per {
                out.push(p[i - 1].lerp(p[i], k as f64 / per as f64));
            }
        }
        out.extend(p.last());
        return out;
    }
    let spans = if closed { n } else { n - 1 };
    let get = |i: isize| -> V {
        if closed {
            p[i.rem_euclid(n as isize) as usize]
        } else {
            p[i.clamp(0, n as isize - 1) as usize]
        }
    };
    let corner = |i: isize| -> bool {
        let k = if closed { i.rem_euclid(n as isize) } else { i };
        corners.get(k as usize).copied().unwrap_or(false)
    };
    let mut out = Vec::with_capacity(spans * per + 1);
    for i in 0..spans as isize {
        let (b, c) = (get(i), get(i + 1));
        // Past a break or an end the curve goes on as it came.
        let a = if !closed && i == 0 && middle[0] {
            c.mirrored()
        } else if (!closed && i == 0) || corner(i) {
            b * 2.0 - c
        } else {
            get(i - 1)
        };
        let d = if !closed && i == spans as isize - 1 && middle[1] {
            b.mirrored()
        } else if (!closed && i == spans as isize - 1) || corner(i + 1) {
            c * 2.0 - b
        } else {
            get(i + 2)
        };
        let step = |a: V, b: V| (b - a).len().sqrt().max(1e-6);
        let (t0, t1) = (0.0, step(a, b));
        let t2 = t1 + step(b, c);
        let t3 = t2 + step(c, d);
        for k in 0..per {
            let t = mix(t1, t2, k as f64 / per as f64);
            let l = |p: V, q: V, ta: f64, tb: f64| p.lerp(q, (t - ta) / (tb - ta));
            let a1 = l(a, b, t0, t1);
            let a2 = l(b, c, t1, t2);
            let a3 = l(c, d, t2, t3);
            let b1 = l(a1, a2, t0, t2);
            let b2 = l(a2, a3, t1, t3);
            out.push(l(b1, b2, t1, t2));
        }
    }
    out.push(if closed { p[0] } else { p[n - 1] });
    out
}

/// Points of a path given as numbers: smooth through all of them.
pub(crate) fn smooth_path(p: &[[f64; 3]], per: usize) -> Vec<V> {
    let q: Vec<V> = p.iter().map(|a| V::of(*a)).collect();
    spline(&q, &[], false, per)
}

/// The same numbers for the same seed (SplitMix64).
pub(crate) struct Chance(pub u64);

impl Chance {
    pub fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// A number from 0 to 1 for each point of a grid.
pub(crate) fn lattice(x: i64, y: i64, z: i64) -> f64 {
    let mut h = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ (z as u64).wrapping_mul(0x1656_67B1_9E37_79F9);
    h = (h ^ (h >> 29)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    ((h ^ (h >> 32)) & 0xffff_ffff) as f64 / 4_294_967_295.0
}

/// Smooth noise, 0 to 1. `wrap` > 0: it repeats after that many cells.
pub(crate) fn noise(p: V, wrap: i64) -> f64 {
    let f = v(p.x.floor(), p.y.floor(), p.z.floor());
    let e = |t: f64| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (tx, ty, tz) = (e(p.x - f.x), e(p.y - f.y), e(p.z - f.z));
    let at = |dx: i64, dy: i64, dz: i64| {
        let w = |c: i64| if wrap > 0 { c.rem_euclid(wrap) } else { c };
        lattice(w(f.x as i64 + dx), w(f.y as i64 + dy), f.z as i64 + dz)
    };
    let x = |dy, dz| mix(at(0, dy, dz), at(1, dy, dz), tx);
    mix(mix(x(0, 0), x(1, 0), ty), mix(x(0, 1), x(1, 1), ty), tz)
}

/// Space broken into splinters with straight edges, one to a unit cube; a
/// number for the one a place lies in, 0 to 1.
pub(crate) fn splinters(p: V) -> f64 {
    let f = v(p.x.floor(), p.y.floor(), p.z.floor());
    let t = p - f;
    let (mut near, mut who) = (f64::MAX, 0.0);
    // The cube it lies in first: most others are too far away then.
    for k in [13].into_iter().chain((0..27).filter(|k| *k != 13)) {
        let c = [k % 3 - 1, k / 3 % 3 - 1, k / 9 - 1];
        let away = |c: i64, t: f64| match c {
            0 => 0.0,
            1 => 1.0 - t,
            _ => t,
        };
        let least = away(c[0], t.x).powi(2) + away(c[1], t.y).powi(2) + away(c[2], t.z).powi(2);
        if least >= near {
            continue;
        }
        let (x, y, z) = (f.x as i64 + c[0], f.y as i64 + c[1], f.z as i64 + c[2]);
        let own = |k: i64| lattice(x + 7919 * k, y - 104_729 * k, z + 1299 * k);
        let q = v(c[0] as f64 + own(1), c[1] as f64 + own(2), c[2] as f64 + own(3)) - t;
        let d = q.dot(q);
        if d < near {
            (near, who) = (d, own(4));
        }
    }
    who
}

/// Several sizes of noise, 0 to 1.
pub(crate) fn clouds(p: V, octaves: u32, wrap: i64) -> f64 {
    let (mut sum, mut amp, mut all, mut q, mut w) = (0.0, 1.0, 0.0, p, wrap);
    for _ in 0..octaves {
        sum += noise(q, w) * amp;
        all += amp;
        amp *= 0.5;
        q = q * 2.0;
        q.z += 17.3;
        w *= 2;
    }
    sum / all
}
