//! Where a camera stood and how it looked in every frame, and where the points
//! of the scene are, worked out from many followed points alone.
//!
//! First two frames far apart are explained by one move of the camera, from
//! many starts; the others are laid beside them one after another; then
//! everything is moved together until the points lie where they were seen
//! (bundle adjustment, with the points taken out first: Triggs and others,
//! 2000). The lens is found too: several are tried, the best one is refined.

use crate::geo::P;
use crate::planes::shared;
use crate::tracks::Points;

pub type V = [f64; 3];
pub type M = [[f64; 3]; 3];

pub fn plus(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn less(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn times(a: V, k: f64) -> V {
    a.map(|v| v * k)
}
pub fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub fn long(a: V) -> f64 {
    dot(a, a).sqrt()
}
pub fn unit(a: V) -> V {
    times(a, 1.0 / long(a).max(1e-300))
}
pub fn turn(m: &M, a: V) -> V {
    [dot(m[0], a), dot(m[1], a), dot(m[2], a)]
}
pub fn over(m: &M) -> M {
    std::array::from_fn(|r| std::array::from_fn(|c| m[c][r]))
}
pub fn both(a: &M, b: &M) -> M {
    let b = over(b);
    std::array::from_fn(|r| std::array::from_fn(|c| dot(a[r], b[c])))
}

pub const LEVEL: M = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// The turn round an axis by its length (Rodrigues).
pub fn turned(w: V) -> M {
    let a = long(w);
    let (s, c) = if a < 1e-9 { (1.0, 0.5) } else { (a.sin() / a, (1.0 - a.cos()) / (a * a)) };
    let k = [[0.0, -w[2], w[1]], [w[2], 0.0, -w[0]], [-w[1], w[0], 0.0]];
    let kk = both(&k, &k);
    std::array::from_fn(|r| std::array::from_fn(|n| LEVEL[r][n] + s * k[r][n] + c * kk[r][n]))
}

/// The axis and angle of a turn.
pub fn axis(m: &M) -> V {
    let c = ((m[0][0] + m[1][1] + m[2][2] - 1.0) / 2.0).clamp(-1.0, 1.0);
    let v = [m[2][1] - m[1][2], m[0][2] - m[2][0], m[1][0] - m[0][1]];
    let s = long(v) / 2.0;
    let a = s.atan2(c);
    if s < 1e-9 { times(v, 0.5) } else { times(v, a / (2.0 * s)) }
}

/// Takes small mistakes out of a turn, so that it stays one.
fn squared(m: &M) -> M {
    let x = unit(m[0]);
    let y = unit(less(m[1], times(x, dot(m[1], x))));
    [x, y, cross(x, y)]
}

/// How a camera stands: from the scene to its own view, x right, y down, z ahead.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Eye {
    pub r: M,
    pub t: V,
}

impl Eye {
    pub const FIRST: Self = Self { r: LEVEL, t: [0.0; 3] };

    pub fn see(&self, x: V) -> V {
        plus(turn(&self.r, x), self.t)
    }

    /// Where it stands in the scene.
    pub fn place(&self) -> V {
        times(turn(&over(&self.r), self.t), -1.0)
    }

    fn moved(&self, d: &[f64]) -> Self {
        let w = turned([d[0], d[1], d[2]]);
        Self { r: squared(&both(&w, &self.r)), t: plus(self.t, [d[3], d[4], d[5]]) }
    }

    /// Between two views.
    pub fn between(a: &Self, b: &Self, t: f64) -> Self {
        let by = axis(&both(&b.r, &over(&a.r)));
        let r = both(&turned(times(by, t)), &a.r);
        let at = plus(times(a.place(), 1.0 - t), times(b.place(), t));
        Self { r, t: times(turn(&r, at), -1.0) }
    }
}

/// The lens: its length in pixels, and how much lines bend toward the edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lens {
    pub f: f64,
    pub bend: f64,
}

impl Lens {
    /// From the camera's view to the picture, counted from its middle.
    pub fn put(&self, v: V) -> Option<P> {
        if v[2] < 1e-6 {
            return None;
        }
        let (x, y) = (v[0] / v[2], v[1] / v[2]);
        let d = 1.0 + self.bend * (x * x + y * y);
        Some([self.f * x * d, self.f * y * d])
    }

    /// The way a place of the picture looks at, one unit deep.
    pub fn way(&self, p: P) -> V {
        let (x, y) = (p[0] / self.f, p[1] / self.f);
        let (mut a, mut b) = (x, y);
        for _ in 0..8 {
            let d = 1.0 + self.bend * (a * a + b * b);
            (a, b) = (x / d, y / d);
        }
        [a, b, 1.0]
    }
}

/// One place where a point was seen, counted from the picture's middle.
#[derive(Debug, Clone, Copy)]
struct Seen {
    eye: usize,
    spot: usize,
    at: P,
    /// One over the square of how far off it may be.
    sure: f64,
}

/// What may change while everything settles.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Free {
    lens: bool,
    bend: bool,
    /// The camera only turns.
    turning: bool,
    /// The lens is another one in every frame.
    zoom: bool,
}

#[derive(Debug, Clone)]
struct All {
    eyes: Vec<Eye>,
    /// Lens of each eye; the same for all unless it zooms.
    lens: Vec<Lens>,
    spots: Vec<V>,
    seen: Vec<Seen>,
}

/// From where on a place counts as one that lies wrong, in times its doubt.
const LIMIT: f64 = 3.0;

fn counted(e2: f64) -> (f64, f64) {
    // Cauchy: how much it costs, and what it still weighs.
    let k = LIMIT * LIMIT;
    (k * (1.0 + e2 / k).ln(), 1.0 / (1.0 + e2 / k))
}

impl All {
    fn cost(&self) -> f64 {
        self.seen
            .iter()
            .map(|s| {
                self.lens[s.eye].put(self.eyes[s.eye].see(self.spots[s.spot])).map_or(60.0, |p| {
                    counted(((p[0] - s.at[0]).powi(2) + (p[1] - s.at[1]).powi(2)) * s.sure).0
                })
            })
            .sum()
    }

    /// How far each place lies from where it was seen, in pixels.
    fn off(&self) -> Vec<f64> {
        self.seen
            .iter()
            .map(|s| {
                self.lens[s.eye]
                    .put(self.eyes[s.eye].see(self.spots[s.spot]))
                    .map_or(999.0, |p| (p[0] - s.at[0]).hypot(p[1] - s.at[1]))
            })
            .collect()
    }

    /// Moves everything together. Gives the cost, and how unsure the lens is,
    /// as a share of its length.
    fn settle(&mut self, free: Free, rounds: usize) -> (f64, f64) {
        const G: usize = 2;
        let b = if free.zoom { 7 } else { 6 };
        let n = G + b * self.eyes.len();
        let mut by_spot: Vec<Vec<usize>> = vec![Vec::new(); self.spots.len()];
        self.seen.iter().enumerate().for_each(|(i, s)| by_spot[s.spot].push(i));
        let mut cost = self.cost();
        let mut damp = 1e-4;
        let mut doubt = f64::MAX;
        for _ in 0..rounds {
            // Each point's own part first, a few points on each thread.
            const PARTS: usize = 6;
            let parts = shared(PARTS, |part| self.part(&by_spot, part, PARTS, free, b, n, damp));
            let mut a = vec![0f64; n * n];
            let mut rhs = vec![0f64; n];
            let mut own = vec![0f64; n];
            for p in &parts {
                a.iter_mut().zip(&p.a).for_each(|(a, b)| *a += b);
                rhs.iter_mut().zip(&p.rhs).for_each(|(a, b)| *a += b);
                own.iter_mut().zip(&p.own).for_each(|(a, b)| *a += b);
            }
            let usual = self.lens[0].f;
            // What may not change is held; what is weak is held a little.
            let mut hold = |i: usize, w: f64, by: f64| {
                a[i * n + i] += w;
                rhs[i] += w * by;
            };
            if !free.lens || free.zoom {
                hold(0, 1e14, 0.0);
            }
            if free.bend {
                hold(1, 1.0 / (0.05f64 * 0.05), -self.lens[0].bend);
            } else {
                hold(1, 1e14, 0.0);
            }
            for e in 0..self.eyes.len() {
                if free.turning {
                    (3..6).for_each(|k| hold(G + b * e + k, 1e14, 0.0));
                }
            }
            if free.zoom {
                // The lens changes evenly from frame to frame.
                for e in 1..self.eyes.len() {
                    let (i, j) = (G + b * (e - 1) + 6, G + b * e + 6);
                    let w = 1.0 / (0.02f64 * 0.02);
                    let d = (self.lens[e].f / self.lens[e - 1].f).ln();
                    a[i * n + i] += w;
                    a[j * n + j] += w;
                    a[j * n + i] -= w;
                    a[i * n + j] -= w;
                    rhs[i] += w * d;
                    rhs[j] -= w * d;
                }
            }
            (0..n).for_each(|i| a[i * n + i] += damp * own[i] + 1e-9);
            let Some(low) = halved(&mut a, n) else {
                damp *= 10.0;
                continue;
            };
            let step = low.solve(&rhs);
            let mut next = self.clone();
            for (e, (eye, lens)) in next.eyes.iter_mut().zip(&mut next.lens).enumerate() {
                let d = &step[G + b * e..][..b];
                *eye = eye.moved(d);
                lens.f *= (step[0] + if free.zoom { d[6] } else { 0.0 }).clamp(-0.4, 0.4).exp();
                lens.bend += step[1];
            }
            for p in &parts {
                for (spot, back) in &p.spots {
                    let mut d = back.0;
                    for (at, w) in &back.1 {
                        let x: f64 = step[*at];
                        (0..3).for_each(|k| d[k] -= w[k] * x);
                    }
                    next.spots[*spot] = plus(next.spots[*spot], d);
                }
            }
            let new = next.cost();
            if new < cost && next.lens[0].f > 0.05 * usual {
                let gone = (cost - new) / cost.max(1e-12);
                (*self, cost, damp) = (next, new, (damp * 0.2).max(1e-9));
                if free.lens && !free.zoom {
                    let mut one = vec![0.0; n];
                    one[0] = 1.0;
                    doubt = low.solve(&one)[0].max(0.0).sqrt();
                }
                if gone < 1e-6 {
                    break;
                }
            } else {
                damp = (damp * 8.0).max(1e-7);
                if damp > 1e8 {
                    break;
                }
            }
        }
        (cost, doubt)
    }

    #[allow(clippy::too_many_arguments)]
    fn part(
        &self,
        by_spot: &[Vec<usize>],
        part: usize,
        parts: usize,
        free: Free,
        b: usize,
        n: usize,
        damp: f64,
    ) -> Share {
        const G: usize = 2;
        let mut out =
            Share { a: vec![0.0; n * n], rhs: vec![0.0; n], own: vec![0.0; n], spots: Vec::new() };
        for (spot, list) in by_spot.iter().enumerate().skip(part).step_by(parts) {
            let mut v = [[0f64; 3]; 3];
            let mut vb = [0f64; 3];
            // How the point hangs together with the lens and each camera.
            let mut hang: Vec<(usize, V)> = vec![(0, [0.0; 3]), (1, [0.0; 3])];
            for i in list {
                let s = &self.seen[*i];
                let (eye, lens) = (&self.eyes[s.eye], &self.lens[s.eye]);
                let y = turn(&eye.r, self.spots[spot]);
                let c = plus(y, eye.t);
                let Some(p) = lens.put(c) else { continue };
                let e = [s.at[0] - p[0], s.at[1] - p[1]];
                let w = s.sure * counted((e[0] * e[0] + e[1] * e[1]) * s.sure).1;
                let (px, py) = (c[0] / c[2], c[1] / c[2]);
                let r2 = px * px + py * py;
                let (f, k) = (lens.f, lens.bend);
                let d = 1.0 + k * r2;
                let xy = [
                    [f * (d + 2.0 * k * px * px), 2.0 * f * k * px * py],
                    [2.0 * f * k * px * py, f * (d + 2.0 * k * py * py)],
                ];
                // The picture's change with the place in the camera's view.
                let on: [V; 2] = std::array::from_fn(|r| {
                    [xy[r][0] / c[2], xy[r][1] / c[2], -(xy[r][0] * px + xy[r][1] * py) / c[2]]
                });
                let to_spot: [V; 2] = std::array::from_fn(|r| {
                    std::array::from_fn(|c| (0..3).map(|k| on[r][k] * eye.r[k][c]).sum())
                });
                let to_turn: [V; 2] = std::array::from_fn(|r| cross(y, on[r]));
                let mut to_eye = [[0f64; 9]; 2];
                for r in 0..2 {
                    to_eye[r][0] = p[r];
                    to_eye[r][1] = f * [px, py][r] * r2;
                    to_eye[r][2..5].copy_from_slice(&to_turn[r]);
                    if !free.turning {
                        to_eye[r][5..8].copy_from_slice(&on[r]);
                    }
                    to_eye[r][8] = p[r];
                }
                let at = |k: usize| if k < G { k } else { G + b * s.eye + k - G };
                for x in 0..G + b {
                    let i = at(x);
                    for y in 0..G + b {
                        out.a[i * n + at(y)] +=
                            w * (to_eye[0][x] * to_eye[0][y] + to_eye[1][x] * to_eye[1][y]);
                    }
                    out.own[i] += w * (to_eye[0][x].powi(2) + to_eye[1][x].powi(2));
                    out.rhs[i] += w * (to_eye[0][x] * e[0] + to_eye[1][x] * e[1]);
                    let h: V = std::array::from_fn(|c| {
                        w * (to_eye[0][x] * to_spot[0][c] + to_eye[1][x] * to_spot[1][c])
                    });
                    if x < G {
                        hang[x].1 = plus(hang[x].1, h);
                    } else {
                        hang.push((i, h));
                    }
                }
                for r in 0..3 {
                    (0..3).for_each(|c| {
                        v[r][c] +=
                            w * (to_spot[0][r] * to_spot[0][c] + to_spot[1][r] * to_spot[1][c])
                    });
                    vb[r] += w * (to_spot[0][r] * e[0] + to_spot[1][r] * e[1]);
                }
            }
            (0..3).for_each(|k| v[k][k] += damp.max(1e-7) * v[k][k] + 1e-12);
            let Some(inv) = inverse(&v) else { continue };
            let mean = turn(&inv, vb);
            // The point is taken out of the whole.
            let half: Vec<(usize, V)> = hang.iter().map(|(i, h)| (*i, turn(&inv, *h))).collect();
            for ((i, h), (_, own)) in hang.iter().zip(&half) {
                out.rhs[*i] -= dot(*h, mean);
                let row = &mut out.a[i * n..(i + 1) * n];
                for (j, o) in &hang {
                    row[*j] -= dot(*own, *o);
                }
            }
            out.spots.push((spot, (mean, half)));
        }
        out
    }

    /// Works a point out from the frames that see it: where their looks meet.
    fn placed(&self, list: &[usize]) -> Option<(V, f64)> {
        let looks: Vec<(V, V, f64)> = list
            .iter()
            .map(|i| {
                let s = &self.seen[*i];
                let eye = &self.eyes[s.eye];
                (eye.place(), unit(turn(&over(&eye.r), self.lens[s.eye].way(s.at))), s.sure)
            })
            .collect();
        let mut at = [0f64; 3];
        let mut deep = vec![1f64; looks.len()];
        for _ in 0..4 {
            let (mut a, mut b) = ([[0f64; 3]; 3], [0f64; 3]);
            for ((c, d, w), z) in looks.iter().zip(&deep) {
                let w = w / (z * z);
                for r in 0..3 {
                    for k in 0..3 {
                        let m = w * (f64::from(u8::from(r == k)) - d[r] * d[k]);
                        a[r][k] += m;
                        b[r] += m * c[k];
                    }
                }
            }
            at = turn(&inverse(&a)?, b);
            deep.iter_mut()
                .zip(&looks)
                .for_each(|(z, (c, d, _))| *z = dot(less(at, *c), *d).abs().max(1e-6));
        }
        // It must lie ahead of all of them.
        if looks.iter().any(|(c, d, _)| dot(less(at, *c), *d) <= 0.0) {
            return None;
        }
        let widest = looks
            .iter()
            .flat_map(|a| looks.iter().step_by(looks.len().div_ceil(8)).map(|b| dot(a.1, b.1)))
            .fold(1.0, f64::min);
        Some((at, widest.clamp(-1.0, 1.0).acos().to_degrees()))
    }

    /// Where one camera stands, from the points that are known already.
    fn stood(&self, eye: usize, start: Eye, list: &[(V, P, f64)]) -> Option<(Eye, f64)> {
        let lens = self.lens[eye];
        let cost = |e: &Eye| -> f64 {
            list.iter()
                .map(|(x, at, sure)| {
                    lens.put(e.see(*x)).map_or(60.0, |p| {
                        counted(((p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2)) * sure).0
                    })
                })
                .sum()
        };
        let mut now = start;
        let mut own = cost(&now);
        let mut damp = 1e-3;
        for _ in 0..40 {
            let mut a = [[0f64; 13]; 12];
            for (x, at, sure) in list {
                let y = turn(&now.r, *x);
                let c = plus(y, now.t);
                let Some(p) = lens.put(c) else { continue };
                let e = [at[0] - p[0], at[1] - p[1]];
                let w = sure * counted((e[0] * e[0] + e[1] * e[1]) * sure).1;
                let (px, py) = (c[0] / c[2], c[1] / c[2]);
                let on = [
                    [lens.f / c[2], 0.0, -lens.f * px / c[2]],
                    [0.0, lens.f / c[2], -lens.f * py / c[2]],
                ];
                for r in 0..2 {
                    let w3 = cross(y, on[r]);
                    let j = [w3[0], w3[1], w3[2], on[r][0], on[r][1], on[r][2]];
                    for i in 0..6 {
                        (0..6).for_each(|k| a[i][k] += w * j[i] * j[k]);
                        a[i][6] += w * j[i] * e[r];
                    }
                }
            }
            (0..6).for_each(|i| a[i][i] *= 1.0 + damp);
            let Some(d) = crate::point::solve(&mut a, 6) else {
                damp *= 10.0;
                continue;
            };
            let next = now.moved(&d[..6]);
            let new = cost(&next);
            if new < own {
                let done = (own - new) < 1e-7 * own;
                (now, own, damp) = (next, new, (damp * 0.2).max(1e-9));
                if done {
                    break;
                }
            } else {
                damp *= 8.0;
                if damp > 1e7 {
                    break;
                }
            }
        }
        (list.len() > 5).then_some((now, own / list.len() as f64))
    }
}

/// A point's own step, and how it hangs on each camera.
type Hung = (V, Vec<(usize, V)>);

struct Share {
    a: Vec<f64>,
    rhs: Vec<f64>,
    own: Vec<f64>,
    spots: Vec<(usize, Hung)>,
}

fn inverse(m: &M) -> Option<M> {
    let c = [cross(m[1], m[2]), cross(m[2], m[0]), cross(m[0], m[1])];
    let det = dot(m[0], c[0]);
    (det.abs() > 1e-300).then(|| std::array::from_fn(|r| std::array::from_fn(|k| c[k][r] / det)))
}

/// A table split into a triangle and its mirror (Cholesky).
struct Halved {
    l: Vec<f64>,
    n: usize,
}

fn halved(a: &mut [f64], n: usize) -> Option<Halved> {
    let mut l = a.to_vec();
    for i in 0..n {
        let (done, rest) = l.split_at_mut(i * n);
        let row = &mut rest[..n];
        for j in 0..i {
            let other = &done[j * n..j * n + j + 1];
            let sum: f64 = row[..j].iter().zip(&other[..j]).map(|(a, b)| a * b).sum();
            row[j] = (row[j] - sum) / other[j];
        }
        let left = row[i] - row[..i].iter().map(|v| v * v).sum::<f64>();
        if !(left > 0.0 && left.is_finite()) {
            return None;
        }
        row[i] = left.sqrt();
    }
    Some(Halved { l, n })
}

impl Halved {
    fn solve(&self, b: &[f64]) -> Vec<f64> {
        let (l, n) = (&self.l, self.n);
        let mut x = b.to_vec();
        for i in 0..n {
            let sum: f64 = l[i * n..i * n + i].iter().zip(&x[..i]).map(|(a, b)| a * b).sum();
            x[i] = (x[i] - sum) / l[i * n + i];
        }
        for i in (0..n).rev() {
            x[i] /= l[i * n + i];
            let own = x[i];
            (0..i).for_each(|k| x[k] -= l[i * n + k] * own);
        }
        x
    }
}

/// Two views of the same points: how the camera moved between them.
struct Two {
    pairs: Vec<(P, P, f64)>,
    f: f64,
}

impl Two {
    /// The turn alone that explains most, and how far off it leaves the points.
    fn turning(&self) -> (M, f64) {
        let mut r = LEVEL;
        let lens = Lens { f: self.f, bend: 0.0 };
        for round in 0..25 {
            let mut a = [[0f64; 13]; 12];
            for (p, q, w) in &self.pairs {
                let y = turn(&r, lens.way(*p));
                let Some(at) = lens.put(y) else { continue };
                let e = [q[0] - at[0], q[1] - at[1]];
                let c = if round < 8 { 0.02 } else { 1.0 };
                let w = w / (1.0 + (e[0] * e[0] + e[1] * e[1]) * w * c / 9.0);
                let (px, py) = (y[0] / y[2], y[1] / y[2]);
                let on = [
                    [self.f / y[2], 0.0, -self.f * px / y[2]],
                    [0.0, self.f / y[2], -self.f * py / y[2]],
                ];
                for k in 0..2 {
                    let j = cross(y, on[k]);
                    for i in 0..3 {
                        (0..3).for_each(|c| a[i][c] += w * j[i] * j[c]);
                        a[i][3] += w * j[i] * e[k];
                    }
                }
            }
            (0..3).for_each(|i| a[i][i] += 1e-9);
            let Some(d) = crate::point::solve(&mut a, 3) else { break };
            r = squared(&both(&turned([d[0], d[1], d[2]]), &r));
        }
        let mut off: Vec<f64> = self
            .pairs
            .iter()
            .map(|(p, q, _)| {
                lens.put(turn(&r, lens.way(*p))).map_or(999.0, |a| (a[0] - q[0]).hypot(a[1] - q[1]))
            })
            .collect();
        (r, middle(&mut off))
    }

    /// How far points lie from where a move lets them lie (Sampson), in doubts.
    fn beside(&self, r: &M, t: V, (p, q, w): &(P, P, f64)) -> f64 {
        let (a, b) = ([p[0] / self.f, p[1] / self.f, 1.0], [q[0] / self.f, q[1] / self.f, 1.0]);
        let ea = cross(t, turn(r, a));
        let eb = turn(&over(r), cross(b, t));
        let e = dot(b, ea)
            / (ea[0] * ea[0] + ea[1] * ea[1] + eb[0] * eb[0] + eb[1] * eb[1]).max(1e-18).sqrt();
        e * self.f * w.sqrt()
    }

    fn climbed(&self, mut r: M, mut t: V) -> (f64, M, V) {
        let cost = |r: &M, t: V| -> f64 {
            self.pairs.iter().map(|p| counted(self.beside(r, t, p).powi(2)).0).sum()
        };
        let changed = |r: &M, t: V, d: &[f64]| -> (M, V) {
            let side =
                unit(cross(t, if t[0].abs() < 0.7 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
            let up = cross(t, side);
            (
                squared(&both(&turned([d[0], d[1], d[2]]), r)),
                unit(plus(t, plus(times(side, d[3]), times(up, d[4])))),
            )
        };
        let mut own = cost(&r, t);
        let mut damp = 1e-2;
        for _ in 0..30 {
            const STEP: f64 = 1e-6;
            let others: Vec<(M, V)> = (0..5)
                .map(|k| {
                    let mut d = [0f64; 5];
                    d[k] = STEP;
                    changed(&r, t, &d)
                })
                .collect();
            let mut a = [[0f64; 13]; 12];
            for p in &self.pairs {
                let e = self.beside(&r, t, p);
                let w = counted(e * e).1;
                let j: [f64; 5] =
                    std::array::from_fn(|k| (self.beside(&others[k].0, others[k].1, p) - e) / STEP);
                for i in 0..5 {
                    (0..5).for_each(|c| a[i][c] += w * j[i] * j[c]);
                    a[i][5] -= w * j[i] * e;
                }
            }
            (0..5).for_each(|i| a[i][i] = a[i][i] * (1.0 + damp) + 1e-9);
            let Some(d) = crate::point::solve(&mut a, 5) else {
                damp *= 10.0;
                continue;
            };
            if d[..3].iter().any(|v| v.abs() > 1.0) {
                damp *= 10.0;
                continue;
            }
            let (nr, nt) = changed(&r, t, &d[..5]);
            let new = cost(&nr, nt);
            if new < own {
                let done = own - new < 1e-6 * own;
                (r, t, own, damp) = (nr, nt, new, damp * 0.2);
                if done {
                    break;
                }
            } else {
                damp *= 6.0;
                if damp > 1e6 {
                    break;
                }
            }
        }
        (own, r, t)
    }

    /// The likeliest moves, best first, no two alike.
    fn moves(&self, most: usize) -> Vec<(f64, Eye)> {
        let (r, _) = self.turning();
        let ways: Vec<V> = (0..27)
            .map(|k| [f64::from(k % 3) - 1.0, f64::from(k / 3 % 3) - 1.0, f64::from(k / 9) - 1.0])
            .filter(|v| *v > [0.0; 3])
            .map(unit)
            .collect();
        let starts: Vec<(M, V)> =
            [r, LEVEL].iter().flat_map(|r| ways.iter().map(|w| (*r, *w))).collect();
        let mut all = shared(starts.len(), |k| self.climbed(starts[k].0, starts[k].1));
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out: Vec<(f64, Eye)> = Vec::new();
        for (cost, r, t) in all {
            // The two ways round: the points must lie ahead.
            let ahead = |t: V| {
                let eye = Eye { r, t };
                let c = eye.place();
                self.pairs
                    .iter()
                    .filter(|(p, q, _)| {
                        let (a, b) = (
                            [p[0] / self.f, p[1] / self.f, 1.0],
                            turn(&over(&r), [q[0] / self.f, q[1] / self.f, 1.0]),
                        );
                        // Where the two looks come nearest.
                        let (aa, ab, bb, ac, bc) =
                            (dot(a, a), dot(a, b), dot(b, b), dot(a, c), dot(b, c));
                        let det = aa * bb - ab * ab;
                        det > 1e-12
                            && (bb * ac - ab * bc) / det > 0.0
                            && (ab * ac - aa * bc) / det > 0.0
                    })
                    .count()
            };
            let (n, m) = (ahead(t), ahead(times(t, -1.0)));
            let eye = Eye { r, t: if n >= m { t } else { times(t, -1.0) } };
            if 2 * n.max(m) < self.pairs.len() {
                continue;
            }
            let other =
                |o: &Eye| long(axis(&both(&o.r, &over(&eye.r)))) > 0.02 || dot(o.t, eye.t) < 0.97;
            if out.iter().all(|o| other(&o.1)) {
                out.push((cost, eye));
            }
            if out.len() >= most {
                break;
            }
        }
        out
    }
}

fn middle(v: &mut [f64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let k = v.len() / 2;
    *v.select_nth_unstable_by(k, f64::total_cmp).1
}

/// How the camera went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// It stands and does not turn.
    Still,
    /// It turns on the spot: how far away things are cannot be known.
    Turning,
    /// It moves through the scene.
    Moving,
}

/// A point of the scene.
#[derive(Debug, Clone)]
pub struct Spot {
    /// Which followed point it is.
    pub track: usize,
    pub at: V,
    /// How far it usually lies from where it was seen, in pixels.
    pub off: f64,
    /// The widest angle it was seen under, in degrees: small ones leave its
    /// distance unsure.
    pub angle: f64,
}

#[derive(Debug, Clone)]
pub struct Scene {
    pub way: Way,
    /// Where the camera stood in each frame.
    pub eyes: Vec<Option<Eye>>,
    pub lens: Vec<Lens>,
    /// How unsure the length of the lens is, as a share of it.
    pub unsure: f64,
    pub spots: Vec<Spot>,
    /// Followed points that went their own way.
    pub others: Vec<usize>,
    /// The usual distance between a point and where it was seen, each frame.
    pub off: Vec<f64>,
    /// The same if the camera had only turned, and if it had moved.
    pub tried: [f64; 2],
}

/// Followed points, counted from the picture's middle.
struct Looks {
    all: Vec<Vec<(usize, P, f64)>>,
    count: usize,
}

impl Looks {
    fn at(&self, track: usize, frame: usize) -> Option<(P, f64)> {
        let t = &self.all[track];
        let first = t.first()?.0;
        t.get(frame.checked_sub(first)?).filter(|s| s.0 == frame).map(|s| (s.1, s.2))
    }

    fn two(&self, a: usize, b: usize, f: f64) -> Two {
        Two {
            pairs: (0..self.all.len())
                .filter_map(|t| Some((self.at(t, a)?.0, self.at(t, b)?.0, self.at(t, b)?.1)))
                .collect(),
            f,
        }
    }
}

/// Everything built up from two frames, over some of the frames.
fn grown(
    looks: &Looks,
    set: &[usize],
    pair: [usize; 2],
    eye: Eye,
    f: f64,
    free: Free,
) -> Option<(f64, All, Vec<usize>)> {
    let place = |frame: usize| set.iter().position(|s| *s == frame);
    let (a, b) = (place(pair[0])?, place(pair[1])?);
    let mut all = All {
        eyes: vec![Eye::FIRST; set.len()],
        lens: vec![Lens { f, bend: 0.0 }; set.len()],
        spots: vec![[0.0; 3]; looks.all.len()],
        seen: Vec::new(),
    };
    all.eyes[b] = eye;
    let mut known = vec![false; set.len()];
    (known[a], known[b]) = (true, true);
    let mut spot = vec![false; looks.all.len()];
    // Points seen by at least two known frames from different sides.
    let add = |all: &mut All, known: &[bool], spot: &mut [bool], least: f64| {
        all.seen.clear();
        for t in 0..looks.all.len() {
            let from = all.seen.len();
            all.seen.extend(set.iter().enumerate().filter(|(e, _)| known[*e]).filter_map(
                |(e, frame)| {
                    looks.at(t, *frame).map(|(at, sure)| Seen { eye: e, spot: t, at, sure })
                },
            ));
            let list: Vec<usize> = (from..all.seen.len()).collect();
            if !spot[t]
                && list.len() > 1
                && let Some((at, angle)) = all.placed(&list)
                && angle > least
            {
                (all.spots[t], spot[t]) = (at, true);
            }
            if !spot[t] {
                all.seen.truncate(from);
            }
        }
    };
    add(&mut all, &known, &mut spot, 0.5);
    if spot.iter().filter(|s| **s).count() < 12 {
        return None;
    }
    all.settle(Free { lens: false, ..free }, 12);
    let mut order: Vec<usize> = (0..set.len()).filter(|e| !known[*e]).collect();
    let mut since = 0;
    while !order.is_empty() {
        let near = |e: usize| {
            known.iter().enumerate().filter(|k| *k.1).map(|k| k.0.abs_diff(e)).min().unwrap_or(0)
        };
        let k = (0..order.len()).min_by_key(|k| near(order[*k]))?;
        let e = order.remove(k);
        let from = (0..set.len()).filter(|k| known[*k]).min_by_key(|k| k.abs_diff(e))?;
        let list: Vec<(V, P, f64)> = (0..looks.all.len())
            .filter(|t| spot[*t])
            .filter_map(|t| looks.at(t, set[e]).map(|(p, s)| (all.spots[t], p, s)))
            .collect();
        let (eye, _) = all.stood(e, all.eyes[from], &list)?;
        (all.eyes[e], known[e]) = (eye, true);
        add(&mut all, &known, &mut spot, 0.8);
        since += 1;
        if since % 3 == 0 {
            all.settle(Free { lens: false, ..free }, 4);
        }
    }
    all.settle(Free { lens: false, ..free }, 6);
    let (_, _) = all.settle(free, 25);
    add(&mut all, &known, &mut spot, 0.3);
    let (cost, _) = all.settle(free, 25);
    let all_seen: usize = (0..looks.all.len())
        .map(|t| set.iter().filter(|f| looks.at(t, **f).is_some()).count())
        .filter(|n| *n > 1)
        .sum();
    let lost = all_seen.saturating_sub(all.seen.len());
    // What it leaves out counts against it.
    let each = (cost + 6.0 * lost as f64) / all_seen.max(1) as f64;
    let own = (0..spot.len()).filter(|t| spot[*t]).collect();
    Some((each, all, own))
}

/// The same with a camera that only turns.
fn turning(looks: &Looks, set: &[usize], f: f64, free: Free) -> (f64, All) {
    let mut all = All {
        eyes: vec![Eye::FIRST; set.len()],
        lens: vec![Lens { f, bend: 0.0 }; set.len()],
        spots: vec![[0.0, 0.0, 10.0]; looks.all.len()],
        seen: Vec::new(),
    };
    for e in 1..set.len() {
        let (r, _) = looks.two(set[e - 1], set[e], f).turning();
        all.eyes[e] = Eye { r: both(&r, &all.eyes[e - 1].r), t: [0.0; 3] };
    }
    for t in 0..looks.all.len() {
        let list: Vec<Seen> = set
            .iter()
            .enumerate()
            .filter_map(|(e, frame)| {
                looks.at(t, *frame).map(|(at, sure)| Seen { eye: e, spot: t, at, sure })
            })
            .collect();
        if list.len() > 1 {
            let sum = list.iter().fold([0.0; 3], |s, l| {
                plus(s, unit(turn(&over(&all.eyes[l.eye].r), all.lens[0].way(l.at))))
            });
            all.spots[t] = times(unit(sum), 10.0);
            all.seen.extend(list);
        }
    }
    let free = Free { turning: true, ..free };
    all.settle(Free { lens: false, ..free }, 8);
    let (cost, _) = all.settle(free, 30);
    (cost / all.seen.len().max(1) as f64, all)
}

/// Works out the camera from followed points. `lens` is its length in pixels
/// when it is known; `zoom` lets it change over the film.
pub fn solved(points: &Points, lens: Option<f64>, zoom: bool) -> Option<Scene> {
    let [w, h] = points.size.map(|v| v as f64);
    let mid = [(w - 1.0) / 2.0, (h - 1.0) / 2.0];
    let wide = w.max(h);
    let n = points.count;
    // The longest ones, spread over the film.
    let mut order: Vec<usize> = (0..points.tracks.len())
        .filter(|t| points.tracks[*t].seen().count() >= (n / 12).clamp(4, 12))
        .collect();
    order.sort_by_key(|t| std::cmp::Reverse(points.tracks[*t].at.len()));
    order.truncate(1400);
    let looks = Looks {
        all: order
            .iter()
            .map(|t| {
                let t = &points.tracks[*t];
                t.seen()
                    .map(|(i, p, off)| {
                        (
                            i,
                            [p[0] - mid[0], p[1] - mid[1]],
                            1.0 / (0.2f64.powi(2) + 4.0 * off.powi(2)),
                        )
                    })
                    .collect()
            })
            .collect(),
        count: n,
    };
    if looks.all.len() < 12 || n < 3 {
        return None;
    }
    // Does anything move at all?
    let gone: Vec<f64> = looks
        .all
        .iter()
        .map(|t| {
            t.iter().map(|s| (s.1[0] - t[0].1[0]).hypot(s.1[1] - t[0].1[1])).fold(0.0, f64::max)
        })
        .collect();
    let usual = middle(&mut gone.clone());
    if usual < 0.6 {
        let f = lens.unwrap_or(1.2 * wide);
        return Some(Scene {
            way: Way::Still,
            eyes: vec![Some(Eye::FIRST); n],
            lens: vec![Lens { f, bend: 0.0 }; n],
            unsure: 1.0,
            spots: Vec::new(),
            others: order.iter().zip(&gone).filter(|(_, g)| **g > 2.0).map(|(t, _)| *t).collect(),
            off: vec![usual; n],
            tried: [usual, usual],
        });
    }
    let few = few(&looks);
    let set: Vec<usize> = (0..few.min(n)).map(|k| k * (n - 1) / (few.min(n) - 1)).collect();
    let lenses: Vec<f64> = lens.map_or_else(
        || [0.55, 0.75, 1.0, 1.35, 1.9, 2.8].iter().map(|k| k * wide).collect(),
        |f| vec![f],
    );
    let free = Free { lens: lens.is_none(), zoom, ..Free::default() };
    // Only turning: the simpler of the two.
    let turns = shared(lenses.len(), |k| turning(&looks, &set, lenses[k], free));
    let turned_only = turns.into_iter().min_by(|a, b| a.0.total_cmp(&b.0))?;
    // Two frames that see the same points from places far apart.
    let pair = apart(&looks, &set, 1.2 * wide)?;
    let mut starts: Vec<(f64, Eye)> = Vec::new();
    for f in &lenses {
        starts.extend(looks.two(pair[0], pair[1], *f).moves(3).into_iter().map(|(_, e)| (*f, e)));
    }
    let tries = shared(starts.len(), |k| grown(&looks, &set, pair, starts[k].1, starts[k].0, free));
    let moving = tries.into_iter().flatten().min_by(|a, b| a.0.total_cmp(&b.0));
    let rms = |all: &All| middle(&mut all.off());
    let still = rms(&turned_only.1);
    let through = moving.as_ref().map_or(f64::MAX, |m| rms(&m.1));
    let only = moving
        .as_ref()
        .is_none_or(|m| turned_only.0 < 1.25 * m.0 || (still < 0.25 && still < 2.0 * through));
    let free = Free { bend: true, turning: only, ..free };
    let start = if only { turned_only.1 } else { moving?.1 };
    let mut out = filled(&looks, &set, start, free, &order)?;
    out.tried = [still, through];
    out.way = if only { Way::Turning } else { Way::Moving };
    Some(out)
}

/// How many frames are enough to begin with: so many that two neighbours still
/// see many of the same points.
fn few(looks: &Looks) -> usize {
    let mut n = 9usize;
    while n < 40 {
        let at = |k: usize| k * (looks.count - 1) / (n - 1);
        let least = (1..n)
            .map(|k| {
                (0..looks.all.len())
                    .filter(|t| looks.at(*t, at(k - 1)).is_some() && looks.at(*t, at(k)).is_some())
                    .count()
            })
            .min()
            .unwrap_or(0);
        if least >= 60 {
            break;
        }
        n += 4;
    }
    n
}

/// The two frames that show most of how the camera moved.
fn apart(looks: &Looks, set: &[usize], f: f64) -> Option<[usize; 2]> {
    let pairs: Vec<[usize; 2]> = (0..set.len())
        .flat_map(|a| (a + 1..set.len()).map(move |b| [a, b]))
        .map(|p| p.map(|k| set[k]))
        .collect();
    let worth = shared(pairs.len(), |k| {
        let two = looks.two(pairs[k][0], pairs[k][1], f);
        if two.pairs.len() < 24 {
            return 0.0;
        }
        let (_, off) = two.turning();
        off.min(60.0) * (two.pairs.len() as f64 / 90.0).min(1.0)
    });
    (0..pairs.len()).max_by(|a, b| worth[*a].total_cmp(&worth[*b])).map(|k| pairs[k])
}

/// From some frames to all of them, and once more all together.
fn filled(looks: &Looks, set: &[usize], start: All, free: Free, order: &[usize]) -> Option<Scene> {
    let n = looks.count;
    // The frames that move together at the end; the others are laid between.
    let every = n.div_ceil(130).max(1);
    let mut keys: Vec<usize> = (0..n).step_by(every).collect();
    if keys.last() != Some(&(n - 1)) {
        keys.push(n - 1);
    }
    let between = |frame: usize| {
        let k = set.partition_point(|s| *s <= frame).clamp(1, set.len() - 1);
        let (a, b) = (set[k - 1], set[k]);
        let t = (frame - a) as f64 / (b - a) as f64;
        let lens = Lens {
            f: start.lens[k - 1].f.powf(1.0 - t) * start.lens[k].f.powf(t),
            bend: start.lens[k].bend,
        };
        (Eye::between(&start.eyes[k - 1], &start.eyes[k], t.clamp(0.0, 1.0)), lens)
    };
    let known: Vec<bool> = {
        let mut v = vec![false; looks.all.len()];
        start.seen.iter().for_each(|s| v[s.spot] = true);
        v
    };
    let mut all =
        All { eyes: Vec::new(), lens: Vec::new(), spots: start.spots.clone(), seen: Vec::new() };
    (all.eyes, all.lens) = keys.iter().map(|k| between(*k)).unzip();
    if !free.turning {
        // Each frame on its own first, against the points known so far.
        let eyes = shared(keys.len(), |e| {
            let list: Vec<(V, P, f64)> = (0..looks.all.len())
                .filter(|t| known[*t])
                .filter_map(|t| looks.at(t, keys[e]).map(|(p, s)| (all.spots[t], p, s)))
                .collect();
            all.stood(e, all.eyes[e], &list).map(|e| e.0)
        });
        all.eyes.iter_mut().zip(eyes).for_each(|(e, n)| *e = n.unwrap_or(*e));
    }
    let mut left_out = vec![false; looks.all.len()];
    let mut bad: std::collections::HashSet<(usize, usize)> = std::collections::HashSet::new();
    let mut angle = vec![0f64; looks.all.len()];
    let mut doubt = 1.0;
    for round in 0..3 {
        all.seen.clear();
        for t in (0..looks.all.len()).filter(|t| !left_out[*t]) {
            let from = all.seen.len();
            all.seen.extend(
                keys.iter().enumerate().filter(|(e, _)| !bad.contains(&(t, *e))).filter_map(
                    |(e, frame)| {
                        looks.at(t, *frame).map(|(at, sure)| Seen { eye: e, spot: t, at, sure })
                    },
                ),
            );
            let list: Vec<usize> = (from..all.seen.len()).collect();
            let ok = if free.turning {
                if !known[t]
                    && round == 0
                    && let Some(s) = list.first().map(|i| all.seen[*i])
                {
                    all.spots[t] = times(
                        unit(turn(&over(&all.eyes[s.eye].r), all.lens[s.eye].way(s.at))),
                        10.0,
                    );
                }
                list.len() > 1
            } else {
                match all.placed(&list) {
                    Some((at, a)) if list.len() > 1 && a > 0.15 => {
                        if round == 0 && !known[t] {
                            all.spots[t] = at;
                        }
                        angle[t] = a;
                        true
                    }
                    _ => known[t] && round == 0,
                }
            };
            if !ok {
                all.seen.truncate(from);
            }
        }
        let now = if round == 0 { Free { bend: false, ..free } } else { free };
        doubt = all.settle(now, if round == 0 { 12 } else { 20 }).1;
        // What moves by itself, and single places that slipped, are left out.
        let off = all.off();
        let usual = middle(&mut off.clone()).max(0.05);
        let mut by: Vec<Vec<f64>> = vec![Vec::new(); looks.all.len()];
        all.seen.iter().zip(&off).for_each(|(s, o)| by[s.spot].push(*o));
        for (t, o) in by.iter_mut().enumerate().filter(|b| !b.1.is_empty()) {
            if middle(o) > (5.0 * usual).max(if round == 0 { 2.0 } else { 1.0 }) {
                left_out[t] = true;
            }
        }
        for (s, o) in all.seen.iter().zip(&off) {
            if *o > (8.0 * usual).max(1.5) {
                bad.insert((s.spot, s.eye));
            }
        }
    }
    // Frames between the ones that settled together.
    let spots: Vec<(usize, V)> = {
        let mut on = vec![false; looks.all.len()];
        all.seen.iter().for_each(|s| on[s.spot] = true);
        (0..on.len()).filter(|t| on[*t] && !left_out[*t]).map(|t| (t, all.spots[t])).collect()
    };
    let frames = shared(n, |frame| {
        let k = keys.partition_point(|s| *s <= frame).max(1);
        if keys[k - 1] == frame {
            return Some((all.eyes[k - 1], all.lens[k - 1]));
        }
        let t = (frame - keys[k - 1]) as f64 / (keys[k] - keys[k - 1]) as f64;
        let list: Vec<(V, P, f64)> = spots
            .iter()
            .filter_map(|(t, x)| looks.at(*t, frame).map(|(p, s)| (*x, p, s)))
            .collect();
        let one = All {
            eyes: Vec::new(),
            lens: vec![Lens {
                f: all.lens[k - 1].f.powf(1.0 - t) * all.lens[k].f.powf(t),
                bend: all.lens[k].bend,
            }],
            spots: Vec::new(),
            seen: Vec::new(),
        };
        Some((one.stood(0, Eye::between(&all.eyes[k - 1], &all.eyes[k], t), &list)?.0, one.lens[0]))
    });
    let mut off = vec![Vec::new(); n];
    let mut own = vec![Vec::new(); looks.all.len()];
    for (t, x) in &spots {
        for (frame, p, _) in &looks.all[*t] {
            let Some((eye, lens)) = frames[*frame] else { continue };
            let e = lens.put(eye.see(*x)).map_or(999.0, |q| (q[0] - p[0]).hypot(q[1] - p[1]));
            off[*frame].push(e);
            own[*t].push(e);
        }
    }
    let usual = middle(&mut off.iter().flatten().copied().collect::<Vec<_>>());
    let last = all.lens[all.lens.len() - 1];
    Some(Scene {
        way: Way::Moving,
        lens: frames.iter().map(|f| f.map_or(last, |f| f.1)).collect(),
        eyes: frames.iter().map(|f| f.map(|f| f.0)).collect(),
        // The doubt was worked out for places 0.2 px off.
        unsure: doubt * (usual / 0.2).max(0.3),
        spots: spots
            .iter()
            .map(|(t, x)| Spot {
                track: order[*t],
                at: *x,
                off: middle(&mut own[*t]),
                angle: angle[*t],
            })
            .collect(),
        others: (0..left_out.len()).filter(|t| left_out[*t]).map(|t| order[t]).collect(),
        off: off.iter_mut().map(|o| middle(o)).collect(),
        tried: [0.0; 2],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracks::Track;

    fn chance(seed: &mut u64) -> f64 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        (*seed % 1_000_000) as f64 / 1e6
    }

    /// Points in a room, seen by a camera that goes its way, with grain and a
    /// few points that move by themselves.
    fn seen(eye: &dyn Fn(f64) -> Eye, f: f64, flat: bool) -> Points {
        let (count, size) = (60usize, [1280usize, 720]);
        let mut seed = 99u64;
        let mut tracks = Vec::new();
        for k in 0..260 {
            let own = k % 13 == 0;
            let x = [
                9.0 * (chance(&mut seed) - 0.5),
                if flat { 1.4 } else { 4.0 * (chance(&mut seed) - 0.5) },
                3.0 + 7.0 * chance(&mut seed),
            ];
            let mut run: Option<Track> = None;
            for i in 0..count {
                let t = i as f64 / (count - 1) as f64;
                let x = if own { plus(x, [1.5 * t, 0.0, 0.4 * (6.0 * t).sin()]) } else { x };
                let at = Lens { f, bend: 0.0 }.put(eye(t).see(x)).map(|p| {
                    [
                        p[0] + 639.5 + 0.2 * (chance(&mut seed) - 0.5),
                        p[1] + 359.5 + 0.2 * (chance(&mut seed) - 0.5),
                    ]
                });
                match at.filter(|p| p[0] > 12.0 && p[1] > 12.0 && p[0] < 1267.0 && p[1] < 707.0) {
                    Some(p) => {
                        let r = run.get_or_insert_with(|| Track {
                            from: i,
                            at: Vec::new(),
                            off: Vec::new(),
                        });
                        r.at.push(p);
                        r.off.push(0.04);
                    }
                    None => tracks.extend(run.take()),
                }
            }
            tracks.extend(run);
        }
        Points { count, size, tracks, leaps: vec![None; count], bridges: Vec::new() }
    }

    /// How far the found way of the camera lies from the true one once both
    /// are laid over each other, as a share of its length.
    fn beside(found: &Scene, eye: &dyn Fn(f64) -> Eye) -> (f64, f64) {
        let n = found.eyes.len();
        let truth: Vec<Eye> = (0..n).map(|i| eye(i as f64 / (n - 1) as f64)).collect();
        let own: Vec<Eye> = found.eyes.iter().map(|e| e.unwrap()).collect();
        let turn_to = both(&over(&truth[0].r), &own[0].r);
        let (a, b): (Vec<V>, Vec<V>) = (
            truth.iter().map(|e| less(e.place(), truth[0].place())).collect(),
            own.iter().map(|e| turn(&turn_to, less(e.place(), own[0].place()))).collect(),
        );
        let k = a.iter().zip(&b).map(|(a, b)| dot(*a, *b)).sum::<f64>()
            / b.iter().map(|b| dot(*b, *b)).sum::<f64>();
        let whole = a.iter().map(|a| long(*a)).fold(0.0, f64::max);
        let off = a.iter().zip(&b).map(|(a, b)| long(less(*a, times(*b, k)))).fold(0.0, f64::max)
            / whole.max(1e-9);
        let angle = truth
            .iter()
            .zip(&own)
            .map(|(t, o)| long(axis(&both(&both(&t.r, &turn_to), &over(&o.r)))).to_degrees())
            .fold(0.0, f64::max);
        (off, angle)
    }

    fn walk(t: f64) -> Eye {
        let r = turned([0.02 * (5.0 * t).sin(), 0.25 * t - 0.1, 0.02 * (7.0 * t).cos()]);
        let at = [-0.8 + 1.8 * t, 0.05 * (9.0 * t).sin(), 1.2 * t];
        Eye { r, t: times(turn(&r, at), -1.0) }
    }

    #[test]
    fn a_walking_camera_and_its_lens_are_found() {
        let all = seen(&walk, 1100.0, false);
        let found = solved(&all, None, false).unwrap();
        assert_eq!(found.way, Way::Moving);
        let (off, angle) = beside(&found, &walk);
        assert!((found.lens[0].f / 1100.0 - 1.0).abs() < 0.01, "lens {}", found.lens[0].f);
        assert!(off < 0.01 && angle < 0.1, "off {off}, turned {angle}");
        // The points that move by themselves are told apart.
        assert!(
            found.others.len() >= 8 && found.others.len() < 30,
            "{} others",
            found.others.len()
        );
    }

    #[test]
    fn a_camera_on_a_tripod_only_turns() {
        let pan =
            |t: f64| Eye { r: turned([0.03 * (4.0 * t).sin(), 0.6 * t - 0.3, 0.0]), t: [0.0; 3] };
        let found = solved(&seen(&pan, 900.0, false), None, false).unwrap();
        assert_eq!(found.way, Way::Turning);
        assert!((found.lens[0].f / 900.0 - 1.0).abs() < 0.01, "lens {}", found.lens[0].f);
    }

    #[test]
    fn a_floor_alone_is_enough() {
        let all = seen(&walk, 1000.0, true);
        let found = solved(&all, Some(1000.0), false).unwrap();
        let (off, angle) = beside(&found, &walk);
        assert_eq!(found.way, Way::Moving);
        assert!(off < 0.03 && angle < 0.3, "off {off}, turned {angle}");
    }
}
