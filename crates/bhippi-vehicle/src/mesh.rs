//! Quad meshes: building blocks, smooth shading, and Catmull-Clark.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::math::*;
use crate::mats::Mat;

/// A mesh in quads. A triangle (rare) names its last corner twice.
#[derive(Clone, Default)]
pub(crate) struct Geo {
    pub p: Vec<V>,
    /// One for each point once shaded; empty before.
    pub n: Vec<V>,
    /// Metres within the point's island.
    pub uv: Vec<[f64; 2]>,
    /// Which island of the unwrap the point lies on.
    pub isl: Vec<u32>,
    pub q: Vec<[u32; 4]>,
    pub m: Vec<Mat>,
}

impl Geo {
    pub fn vert(&mut self, p: V, uv: [f64; 2], isl: u32) -> u32 {
        self.p.push(p);
        self.uv.push(uv);
        self.isl.push(isl);
        self.p.len() as u32 - 1
    }
    pub fn quad(&mut self, q: [u32; 4], m: Mat) {
        self.q.push(q);
        self.m.push(m);
    }
    pub fn islands(&self) -> u32 {
        self.isl.iter().max().map_or(0, |m| m + 1)
    }
    /// Takes in another mesh; its islands stay its own.
    pub fn add(&mut self, o: Geo) {
        if o.p.is_empty() {
            return;
        }
        debug_assert!(self.p.is_empty() || self.n.is_empty() == o.n.is_empty());
        let (base, isl) = (self.p.len() as u32, self.islands());
        self.p.extend(o.p);
        self.n.extend(o.n);
        self.uv.extend(o.uv);
        self.isl.extend(o.isl.iter().map(|i| i + isl));
        self.q.extend(o.q.iter().map(|q| q.map(|i| i + base)));
        self.m.extend(o.m);
    }
    /// Takes in another mesh whose places in the unwrap are already in the
    /// same islands.
    pub fn add_same(&mut self, o: Geo) {
        let base = self.p.len() as u32;
        self.p.extend(o.p);
        self.n.extend(o.n);
        self.uv.extend(o.uv);
        self.isl.extend(o.isl);
        self.q.extend(o.q.iter().map(|q| q.map(|i| i + base)));
        self.m.extend(o.m);
    }
    /// All of it on one island, each point's place told by `f`.
    pub fn laid(mut self, f: impl Fn(V) -> [f64; 2]) -> Geo {
        for i in 0..self.p.len() {
            self.uv[i] = f(self.p[i]);
            self.isl[i] = 0;
        }
        self
    }
    /// The grain of a beam runs along it: an island of such a material that is
    /// higher than wide is turned a quarter in the unwrap.
    pub fn grain(&mut self, grained: impl Fn(Mat) -> bool) {
        let mut size: HashMap<u32, [f64; 4]> = HashMap::new();
        for (q, _) in self.q.iter().zip(&self.m).filter(|(_, m)| grained(**m)) {
            for i in q {
                let (uv, i) = (self.uv[*i as usize], self.isl[*i as usize]);
                let s = size.entry(i).or_insert([f64::MAX, f64::MIN, f64::MAX, f64::MIN]);
                *s = [s[0].min(uv[0]), s[1].max(uv[0]), s[2].min(uv[1]), s[3].max(uv[1])];
            }
        }
        size.retain(|_, s| s[3] - s[2] > s[1] - s[0]);
        for (uv, i) in self.uv.iter_mut().zip(&self.isl) {
            if size.contains_key(i) {
                *uv = [uv[1], -uv[0]];
            }
        }
    }
    /// Every beam is sawn from its own place of the tree, every small stone is
    /// broken off its own place of the rock: how far its picture is moved, in
    /// tiles, for each corner. Without that a row of sleepers has the same knot
    /// at the same place in every one. `most` says up to which size a piece of
    /// a material is moved (0: it stays). Empty where nothing is.
    pub fn sawn(&self, most: impl Fn(Mat) -> f64) -> Vec<[f64; 2]> {
        let of = || self.q.iter().zip(&self.m).filter(|(_, m)| most(**m) > 0.0);
        if of().next().is_none() {
            return Vec::new();
        }
        // What touches in a corner is one piece.
        let mut up: Vec<u32> = (0..self.p.len() as u32).collect();
        fn root(up: &mut [u32], mut i: u32) -> u32 {
            while up[i as usize] != i {
                up[i as usize] = up[up[i as usize] as usize];
                i = up[i as usize];
            }
            i
        }
        let mut first: HashMap<[i64; 3], u32> = HashMap::new();
        let mut large = vec![0.0f64; self.p.len()];
        for (q, m) in of() {
            for i in q {
                large[*i as usize] = most(*m);
                let p = self.p[*i as usize];
                let at = [p.x, p.y, p.z].map(|c| (c * 2e4).round() as i64);
                let other = *first.entry(at).or_insert(*i);
                for j in [q[0], other] {
                    let (a, b) = (root(&mut up, *i), root(&mut up, j));
                    up[a.max(b) as usize] = a.min(b);
                }
            }
        }
        let own: Vec<u32> = (0..self.p.len() as u32).map(|i| root(&mut up, i)).collect();
        let mut size: HashMap<u32, [f64; 6]> = HashMap::new();
        for (p, r) in self.p.iter().zip(&own) {
            let s = size.entry(*r).or_insert([p.x, p.y, p.z, p.x, p.y, p.z]);
            for (k, c) in [p.x, p.y, p.z].into_iter().enumerate() {
                s[k] = s[k].min(c);
                s[k + 3] = s[k + 3].max(c);
            }
        }
        own.iter()
            .zip(large)
            .map(|(r, most)| {
                let s = size[r];
                if (0..3).any(|k| s[k + 3] - s[k] > most) {
                    return [0.0; 2];
                }
                let c = [0, 1, 2].map(|k| ((s[k] + s[k + 3]) * 500.0).round());
                [1.0, 2.0].map(|k| {
                    let s = c[0] * 0.129_898 + c[1] * 0.782_33 + c[2] * 0.377_19 + k * 1.7;
                    (s.sin() * 43_758.545_3).rem_euclid(1.0)
                })
            })
            .collect()
    }
    /// Its places in the unwrap in metres, whatever measure they were drawn
    /// in: letters are drawn one high and put up as large as they are wanted.
    pub fn metred(mut self) -> Geo {
        let (mut real, mut drawn) = (0.0, 0.0);
        for q in &self.q {
            for k in 0..4 {
                let (a, b) = (q[k] as usize, q[(k + 1) % 4] as usize);
                let (s, t) = (self.uv[a], self.uv[b]);
                real += (self.p[a] - self.p[b]).len();
                drawn += ((s[0] - t[0]).powi(2) + (s[1] - t[1]).powi(2)).sqrt();
            }
        }
        if drawn > 1e-9 {
            let k = real / drawn;
            self.uv.iter_mut().for_each(|uv| *uv = uv.map(|c| c * k));
        }
        self
    }
    pub fn moved(mut self, f: impl Fn(V) -> V) -> Geo {
        for p in &mut self.p {
            *p = f(*p);
        }
        self
    }
    pub fn at(self, o: V) -> Geo {
        self.moved(|p| p + o)
    }
    /// Turned by degrees about X, Y, Z, normals too.
    pub fn turned(mut self, deg: [f64; 3]) -> Geo {
        for p in self.p.iter_mut().chain(&mut self.n) {
            *p = turned(*p, deg);
        }
        self
    }
    pub fn flipped(mut self) -> Geo {
        for q in &mut self.q {
            q.reverse();
        }
        for n in &mut self.n {
            *n = -*n;
        }
        self
    }
    /// Takes in one more of a thing whose first one was put in when there
    /// were `first` islands: it lies on the same places in the unwrap.
    pub fn add_alike(&mut self, mut o: Geo, first: u32) {
        o.isl.iter_mut().for_each(|i| *i += first);
        self.add_same(o);
    }
    /// Drawn in its own measures, put up at `at`: where its x, y and z go.
    pub fn framed(mut self, at: V, ways: [V; 3]) -> Geo {
        let way = |p: V| ways[0] * p.x + ways[1] * p.y + ways[2] * p.z;
        self.p.iter_mut().for_each(|p| *p = way(*p) + at);
        self.n.iter_mut().for_each(|n| *n = way(*n));
        self
    }
    /// Quads longer than `most` in pieces, so that light and dirt can change
    /// on them. Neighbours with sides of the same length stay joined.
    pub fn fine(&mut self, most: f64, wanted: impl Fn(Mat) -> bool) {
        let count = self.q.len();
        let (mut q, mut m) = (Vec::with_capacity(count), Vec::with_capacity(count));
        // Points on a side both neighbours have.
        let mut made: std::collections::HashMap<(u32, u32, u32, u32), u32> = Default::default();
        for k in 0..count {
            let (a, mat) = (self.q[k], self.m[k]);
            let long = |i: usize| (self.p[a[(i + 1) % 4] as usize] - self.p[a[i] as usize]).len();
            let parts = |x: f64| ((x / most - 0.02).ceil().max(1.0) as u32).min(48);
            let (nu, nv) = (parts(long(0).max(long(2))), parts(long(1).max(long(3))));
            if a[2] == a[3] || nu * nv == 1 || !wanted(mat) {
                q.push(a);
                m.push(mat);
                continue;
            }
            let mut ids = Vec::with_capacity(((nu + 1) * (nv + 1)) as usize);
            for j in 0..=nv {
                for i in 0..=nu {
                    let (s, t) = (f64::from(i) / f64::from(nu), f64::from(j) / f64::from(nv));
                    // On which side, and how far along it from its lower end.
                    let side = |x: u32, y: u32, i: u32, n: u32| {
                        if x < y { (x, y, i, n) } else { (y, x, n - i, n) }
                    };
                    let key = match (i, j) {
                        (0, 0) => Err(a[0]),
                        (i, 0) if i == nu => Err(a[1]),
                        (i, j) if i == nu && j == nv => Err(a[2]),
                        (0, j) if j == nv => Err(a[3]),
                        (i, 0) => Ok(Some(side(a[0], a[1], i, nu))),
                        (i, j) if j == nv => Ok(Some(side(a[3], a[2], i, nu))),
                        (0, j) => Ok(Some(side(a[0], a[3], j, nv))),
                        (i, j) if i == nu => Ok(Some(side(a[1], a[2], j, nv))),
                        _ => Ok(None),
                    };
                    let key = match key {
                        Err(corner) => {
                            ids.push(corner);
                            continue;
                        }
                        Ok(k) => k,
                    };
                    if let Some(i) = key.and_then(|k| made.get(&k)) {
                        ids.push(*i);
                        continue;
                    }
                    let w = [(1.0 - s) * (1.0 - t), s * (1.0 - t), s * t, (1.0 - s) * t];
                    let sum =
                        |l: &[V]| (0..4).fold(V::default(), |o, c| o + l[a[c] as usize] * w[c]);
                    let (p, n) = (sum(&self.p), sum(&self.n).unit());
                    let uv = [0, 1]
                        .map(|d| (0..4).map(|c| self.uv[a[c] as usize][d] * w[c]).sum::<f64>());
                    let new = self.p.len() as u32;
                    self.p.push(p);
                    self.n.push(n);
                    self.uv.push(uv);
                    self.isl.push(self.isl[a[0] as usize]);
                    if let Some(k) = key {
                        made.insert(k, new);
                    }
                    ids.push(new);
                }
            }
            for j in 0..nv {
                for i in 0..nu {
                    let at = |i: u32, j: u32| ids[(j * (nu + 1) + i) as usize];
                    q.push([at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]);
                    m.push(mat);
                }
            }
        }
        self.q = q;
        self.m = m;
    }
    /// Only the quads whose number is wanted.
    pub fn keep(&mut self, wanted: impl Fn(usize) -> bool) {
        let mut i = 0;
        self.q.retain(|_| {
            i += 1;
            wanted(i - 1)
        });
        let mut i = 0;
        self.m.retain(|_| {
            i += 1;
            wanted(i - 1)
        });
    }
    /// Turned over as a whole when it looks towards `c` rather than away.
    pub fn facing_out(self, c: V) -> Geo {
        let sum: f64 = (self.q.iter())
            .map(|q| {
                let mid = q.iter().fold(V::default(), |a, i| a + self.p[*i as usize]) * 0.25;
                self.face_normal(*q).dot(mid - c)
            })
            .sum();
        if sum < 0.0 { self.flipped() } else { self }
    }
    /// Turned over as a whole when its first quad does not look along `d`.
    pub fn facing_first(self, d: V) -> Geo {
        let over = self.q.first().is_some_and(|q| self.face_normal(*q).dot(d) < 0.0);
        if over { self.flipped() } else { self }
    }
    /// Turned over as a whole when most of it does not look along `d`: for a
    /// strip or a sheet in one piece, whose steep sides may look elsewhere.
    pub fn looking(self, d: V) -> Geo {
        let sum: f64 = self.q.iter().map(|q| self.face_normal(*q).dot(d)).sum();
        if sum < 0.0 { self.flipped() } else { self }
    }
    /// Turns every quad over that does not look along `d`: for loose quads
    /// that all have to look about that way.
    pub fn facing(mut self, d: V) -> Geo {
        for k in 0..self.q.len() {
            let q = self.q[k];
            if self.face_normal(q).dot(d) < 0.0 {
                self.q[k] = [q[3], q[2], q[1], q[0]];
            }
        }
        self
    }
    /// The same on the other side of the vehicle.
    pub fn mirrored(&self) -> Geo {
        let mut g = self.clone();
        for p in g.p.iter_mut().chain(&mut g.n) {
            *p = p.mirrored();
        }
        for q in &mut g.q {
            // A triangle keeps its doubled corner last.
            *q = if q[2] == q[3] { [q[1], q[0], q[2], q[2]] } else { [q[3], q[2], q[1], q[0]] };
        }
        // Position lights: red to the left, green to the right.
        for m in &mut g.m {
            *m = match *m {
                Mat::NavRed => Mat::NavGreen,
                Mat::NavGreen => Mat::NavRed,
                m => m,
            };
        }
        g
    }
    /// Both sides. What lies on the middle and is alike on both sides of it is
    /// not put in twice.
    pub fn both(self) -> Geo {
        let mut g = self.mirrored();
        let there = self.own_image();
        if there.contains(&true) {
            g = g.only(|k| !there[k]);
        }
        g.add(self);
        g
    }
    /// Which quads' mirror images are in the mesh already: those of a part on
    /// the middle that is its own mirror image, and of two that stand opposite
    /// each other. Empty when the mesh keeps to one side.
    fn own_image(&self) -> Vec<bool> {
        const NEAR: f64 = 2e-5;
        let ends = |(a, b): (f64, f64), p: &V| (a.min(p.x), b.max(p.x));
        let (lo, hi) = self.p.iter().fold((0.0, 0.0), ends);
        let reach = hi.min(-lo) + NEAR;
        if reach < 2.0 * NEAR {
            return Vec::new();
        }
        let key = |p: V| [p.x, p.y, p.z].map(|c| (c / (2.0 * NEAR)).floor() as i64);
        let mut cells: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
        let find = |cells: &HashMap<[i64; 3], Vec<u32>>, p: V| -> Option<u32> {
            let k = key(p);
            (0..27).find_map(|c| {
                let c = [k[0] + c % 3 - 1, k[1] + c / 3 % 3 - 1, k[2] + c / 9 - 1];
                let here = cells.get(&c)?.iter();
                here.copied().find(|i| (self.p[*i as usize] - p).len() < NEAR)
            })
        };
        // One number for all points at a place, and the place opposite it.
        let mut spot: Vec<u32> = (0..self.p.len() as u32).collect();
        for (i, p) in self.p.iter().enumerate().filter(|(_, p)| p.x.abs() <= reach) {
            match find(&cells, *p) {
                Some(first) => spot[i] = first,
                None => cells.entry(key(*p)).or_default().push(i as u32),
            }
        }
        let mut twin: Vec<Option<u32>> = vec![None; self.p.len()];
        for i in cells.values().flatten() {
            twin[*i as usize] = find(&cells, self.p[*i as usize].mirrored());
        }
        // The parts it is made of.
        let mut part: Vec<u32> = (0..self.p.len() as u32).collect();
        let root = |part: &mut Vec<u32>, mut i: u32| {
            while part[i as usize] != i {
                part[i as usize] = part[part[i as usize] as usize];
                i = part[i as usize];
            }
            i
        };
        for q in &self.q {
            for i in &q[1..] {
                let a = root(&mut part, spot[q[0] as usize]);
                part[a as usize] = root(&mut part, spot[*i as usize]);
            }
        }
        let mut shares: HashMap<u32, (u32, u32)> = HashMap::new();
        let mut known: HashMap<[u32; 4], Vec<V>> = HashMap::new();
        for q in &self.q {
            let at = q.map(|i| spot[i as usize]);
            let share = shares.entry(root(&mut part, at[0])).or_default();
            share.0 += 4;
            share.1 += at.iter().filter(|i| twin[**i as usize].is_some()).count() as u32;
            let mut at = at;
            at.sort_unstable();
            known.entry(at).or_default().push(self.face_normal(*q));
        }
        (self.q.iter())
            .map(|q| {
                let at = q.map(|i| spot[i as usize]);
                // The middle of a lid may be divided otherwise.
                let (all, met) = shares[&root(&mut part, at[0])];
                if met * 10 >= all * 9 {
                    return true;
                }
                let [Some(a), Some(b), Some(c), Some(d)] = at.map(|i| twin[i as usize]) else {
                    return false;
                };
                let mut there = [a, b, c, d];
                there.sort_unstable();
                let n = self.face_normal(*q).mirrored();
                known.get(&there).is_some_and(|l| l.iter().any(|m| m.dot(n) > 0.0))
            })
            .collect()
    }
    /// Which quads are there already: the same corners, facing and material as
    /// an earlier one, like a pin two links share or a strip two panels draw.
    pub fn twice(&self) -> Vec<bool> {
        const NEAR: f64 = 2e-5;
        let cell = |x: f64| (x / (8.0 * NEAR)).floor() as i64;
        let corners = |k: usize| self.q[k].map(|i| self.p[i as usize]);
        let alike = |a: usize, b: usize| {
            let (p, q) = (corners(a), corners(b));
            let meets = |p: &V, all: &[V; 4]| all.iter().any(|q| (*p - *q).len() < NEAR);
            self.m[a] == self.m[b]
                && p.iter().all(|x| meets(x, &q))
                && q.iter().all(|x| meets(x, &p))
                && self.face_normal(self.q[a]).dot(self.face_normal(self.q[b])) > 0.0
        };
        let mut known: HashMap<[i64; 3], Vec<u32>> = HashMap::with_capacity(self.q.len());
        (0..self.q.len())
            .map(|k| {
                let mid = corners(k).iter().fold(V::default(), |a, p| a + *p) * 0.25;
                // The earlier one's middle may lie just over the edge of a cell.
                let there = (0..8).any(|c| {
                    let way = |bit: i32| if c & bit == 0 { -NEAR } else { NEAR };
                    let key = [mid.x + way(1), mid.y + way(2), mid.z + way(4)].map(cell);
                    known.get(&key).is_some_and(|l| l.iter().any(|o| alike(*o as usize, k)))
                });
                if !there {
                    let key = [mid.x, mid.y, mid.z].map(cell);
                    known.entry(key).or_default().push(k as u32);
                }
                there
            })
            .collect()
    }
    /// Only the wanted quads, with the points and the islands they need.
    fn only(self, wanted: impl Fn(usize) -> bool) -> Geo {
        let mut g = Geo::default();
        let mut of = vec![u32::MAX; self.p.len()];
        let mut islands: HashMap<u32, u32> = HashMap::new();
        for (k, q) in self.q.iter().enumerate().filter(|(k, _)| wanted(*k)) {
            let q = q.map(|i| {
                let i = i as usize;
                if of[i] == u32::MAX {
                    let next = islands.len() as u32;
                    let island = *islands.entry(self.isl[i]).or_insert(next);
                    of[i] = g.vert(self.p[i], self.uv[i], island);
                    g.n.extend(self.n.get(i));
                }
                of[i]
            });
            g.quad(q, self.m[k]);
        }
        g
    }
    /// Every quad is drawn as two triangles, cut from its first corner to its
    /// third. Turned here so that the cut runs where the surface changes
    /// least: cut across a bend, a long quad shows it as a row of teeth.
    pub fn cut_well(&mut self) {
        if self.n.len() != self.p.len() {
            return;
        }
        for q in &mut self.q {
            if q[2] == q[3] {
                continue;
            }
            let [a, b, c, d] = q.map(|i| self.n[i as usize]);
            let [pa, pb, pc, pd] = q.map(|i| self.p[i as usize]);
            let (one, two) = (1.0 - a.dot(c), 1.0 - b.dot(d));
            let (long, other) = ((pc - pa).len(), (pd - pb).len());
            // Flat ones by the shorter way.
            let better = if (one - two).abs() < 1e-5 + 0.12 * one.max(two) {
                other < long * 0.999
            } else {
                two < one
            };
            // It has to stay in shape: both halves face the same way.
            let half = |x: V, y: V, z: V| (y - x).cross(z - x);
            let ok = half(pb, pc, pd).dot(half(pb, pd, pa)) > 0.0;
            if better && ok {
                *q = [q[1], q[2], q[3], q[0]];
            }
        }
    }
    pub fn painted(mut self, m: Mat) -> Geo {
        self.m.iter_mut().for_each(|x| *x = m);
        self
    }
    pub fn face_normal(&self, q: [u32; 4]) -> V {
        let [a, b, c, d] = q.map(|i| self.p[i as usize]);
        // Twice the area along the normal; right for bent quads too.
        (c - a).cross(d - b)
    }
    /// Smooth normals, broken where faces meet at more than `angle` degrees.
    pub fn shaded(self, angle: f64) -> Geo {
        let limit = angle.to_radians().cos();
        let mut spots: HashMap<[i64; 3], Vec<(u32, u8)>> = HashMap::new();
        let key = |p: V| [p.x, p.y, p.z].map(|c| (c * 50_000.0).round() as i64);
        let mut faces = Vec::with_capacity(self.q.len());
        for (i, q) in self.q.iter().enumerate() {
            faces.push(self.face_normal(*q));
            for k in 0..4 {
                if k == 3 && q[3] == q[2] {
                    continue;
                }
                spots.entry(key(self.p[q[k] as usize])).or_default().push((i as u32, k as u8));
            }
        }
        let units: Vec<V> = faces.iter().map(|n| n.unit()).collect();
        let mut g = Geo::default();
        let mut made: Vec<Vec<(V, u32)>> = vec![Vec::new(); self.p.len()];
        for (i, q) in self.q.iter().enumerate() {
            let mut corners = [0u32; 4];
            for k in 0..4 {
                if k == 3 && q[3] == q[2] {
                    corners[3] = corners[2];
                    continue;
                }
                let at = q[k] as usize;
                let mut n = V::default();
                for (f, _) in &spots[&key(self.p[at])] {
                    if units[*f as usize].dot(units[i]) >= limit {
                        n += faces[*f as usize];
                    }
                }
                let n = if n.len() > 1e-14 { n.unit() } else { units[i] };
                let known = made[at].iter().find(|(m, _)| (*m - n).len() < 1e-3);
                corners[k] = known.map(|k| k.1).unwrap_or_else(|| {
                    g.p.push(self.p[at]);
                    g.n.push(n);
                    g.uv.push(self.uv[at]);
                    g.isl.push(self.isl[at]);
                    let id = g.p.len() as u32 - 1;
                    made[at].push((n, id));
                    id
                });
            }
            g.q.push(corners);
            g.m.push(self.m[i]);
        }
        g
    }
}

/// A surface over a grid of `nu` by `nv` quads. Closed ways join up in
/// shape, with a seam in the unwrap.
pub(crate) fn grid(nu: usize, nv: usize, m: Mat, f: impl Fn(usize, usize) -> V) -> Geo {
    let mut g = Geo::default();
    let rows: Vec<Vec<V>> = (0..=nv).map(|j| (0..=nu).map(|i| f(i, j)).collect()).collect();
    // The unwrap: mean lengths along each way.
    let mut us = vec![0.0; nu + 1];
    let mut vs = vec![0.0; nv + 1];
    for i in 1..=nu {
        let mean: f64 = rows.iter().map(|r| (r[i] - r[i - 1]).len()).sum::<f64>() / (nv + 1) as f64;
        us[i] = us[i - 1] + mean;
    }
    for j in 1..=nv {
        let mean: f64 =
            (0..=nu).map(|i| (rows[j][i] - rows[j - 1][i]).len()).sum::<f64>() / (nu + 1) as f64;
        vs[j] = vs[j - 1] + mean;
    }
    for (j, row) in rows.iter().enumerate() {
        for (i, p) in row.iter().enumerate() {
            g.vert(*p, [us[i], vs[j]], 0);
        }
    }
    let id = |i: usize, j: usize| (j * (nu + 1) + i) as u32;
    for j in 0..nv {
        for i in 0..nu {
            g.quad([id(i, j), id(i + 1, j), id(i + 1, j + 1), id(i, j + 1)], m);
        }
    }
    g
}

/// Rings of points joined one to the next. `caps`: the first and the last
/// ring are closed with quads.
pub(crate) fn loft(rings: &[Vec<V>], caps: [bool; 2], m: Mat) -> Geo {
    let n = rings[0].len();
    let mut g = grid(n, rings.len() - 1, m, |i, j| rings[j][i % n]);
    for (cap, ring, back) in [(caps[0], &rings[0], true), (caps[1], &rings[rings.len() - 1], false)]
    {
        if cap {
            let c = cap_of(ring, m);
            g.add(if back { c.flipped() } else { c });
        }
    }
    g
}

/// An outline of any form closed with a flat face: the end of a moulding. Its
/// ears are cut one after the other and put together two by two.
pub(crate) fn plate_of(ring: &[V], m: Mat) -> Geo {
    let mut g = Geo::default();
    let n = ring.len();
    if n < 3 {
        return g;
    }
    let twice = |a: V, b: V, c: V| (b - a).cross(c - a);
    let normal =
        (1..n - 1).fold(V::default(), |s, i| s + twice(ring[0], ring[i], ring[i + 1])).unit();
    let u = (0..n).map(|i| ring[(i + 1) % n] - ring[i]).max_by(|a, b| a.len().total_cmp(&b.len()));
    let u = u.unwrap_or_default().unit();
    let w = normal.cross(u);
    for p in ring {
        g.vert(*p, [(*p - ring[0]).dot(u), (*p - ring[0]).dot(w)], 0);
    }
    let area = |a: u32, b: u32, c: u32| {
        twice(ring[a as usize], ring[b as usize], ring[c as usize]).dot(normal)
    };
    let mut left: Vec<u32> = (0..n as u32).collect();
    let mut cut: Vec<[u32; 3]> = Vec::with_capacity(n - 2);
    while left.len() > 3 {
        let k = left.len();
        // The fattest ear, so that no needle is left over.
        let ear = (0..k)
            .filter_map(|i| {
                let (a, b, c) = (left[(i + k - 1) % k], left[i], left[(i + 1) % k]);
                let big = area(a, b, c);
                let free = left.iter().filter(|p| ![a, b, c].contains(p)).all(|p| {
                    area(a, b, *p) < 1e-12 || area(b, c, *p) < 1e-12 || area(c, a, *p) < 1e-12
                });
                (big > 1e-12 && free).then(|| {
                    let long = (ring[c as usize] - ring[a as usize]).len();
                    (i, big / (long * long).max(1e-12), [a, b, c])
                })
            })
            .max_by(|a, b| a.1.total_cmp(&b.1));
        match ear {
            Some((i, _, t)) => {
                cut.push(t);
                left.remove(i);
            }
            // Points in one line, or a line that crosses itself.
            None => {
                left.remove(0);
            }
        }
    }
    cut.push([left[0], left[1], left[2]]);
    // Two that share a side make a quad where it does not fold in.
    let mut done = vec![false; cut.len()];
    for i in 0..cut.len() {
        if done[i] {
            continue;
        }
        done[i] = true;
        let found = (i + 1..cut.len()).filter(|j| !done[*j]).find_map(|j| {
            (0..3).find_map(|k| {
                let (a, b, c) = (cut[i][k], cut[i][(k + 1) % 3], cut[i][(k + 2) % 3]);
                let d = *cut[j].iter().find(|p| ![a, b].contains(p))?;
                let same = cut[j].contains(&a) && cut[j].contains(&b);
                let good =
                    same && area(a, d, b) > 0.0 && area(c, a, d) > 1e-12 && area(d, b, c) > 1e-12;
                good.then_some((j, [a, d, b, c]))
            })
        });
        match found {
            Some((j, q)) => {
                done[j] = true;
                g.quad(q, m);
            }
            None => g.quad([cut[i][0], cut[i][1], cut[i][2], cut[i][2]], m),
        }
    }
    g
}

/// A ring closed with a grid of quads; its points run anticlockwise as seen
/// from the side it faces. Needs an even number of points. The grid's four
/// corners come to lie where the ring bends most, so that no quad is squeezed.
pub(crate) fn cap_of(ring: &[V], m: Mat) -> Geo {
    let n = ring.len();
    let c = ring.iter().fold(V::default(), |a, b| a + *b) * (1.0 / n as f64);
    let normal =
        (0..n).fold(V::default(), |a, i| a + (ring[i] - c).cross(ring[(i + 1) % n] - c)).unit();
    let u = (ring[0] - c).unit();
    let w = normal.cross(u);
    let flat = |p: V| [(p - c).dot(u), (p - c).dot(w)];
    let half = n / 2;
    if n < 4 || !n.is_multiple_of(2) {
        return plate_of(ring, m);
    }
    // Opposite sides joined by ladders: no point where many edges meet. The
    // corners sit at `from`, and `along`, half and half + `along` after it.
    let net = |from: usize, along: usize| -> Vec<V> {
        let side = half - along;
        let r = |i: usize| ring[(from + i) % n];
        let [c0, c1, c2, c3] = [r(0), r(along), r(half), r(half + along)];
        let mut p = Vec::with_capacity((side + 1) * (along + 1));
        for j in 0..=side {
            for i in 0..=along {
                let (s, t) = (i as f64 / along as f64, j as f64 / side as f64);
                p.push(
                    r(i) * (1.0 - t)
                        + r(half + along - i) * t
                        + r(n - j) * (1.0 - s)
                        + r(along + j) * s
                        - (c0 * ((1.0 - s) * (1.0 - t))
                            + c1 * (s * (1.0 - t))
                            + c2 * (s * t)
                            + c3 * ((1.0 - s) * t)),
                );
            }
        }
        p
    };
    let quads = |along: usize| {
        let id = move |i: usize, j: usize| j * (along + 1) + i;
        (0..half - along).flat_map(move |j| {
            (0..along).map(move |i| [id(i, j), id(i + 1, j), id(i + 1, j + 1), id(i, j + 1)])
        })
    };
    // How square the worst corner of the worst quad is: 1 is a right angle,
    // below 0 it is folded.
    let worst = |p: &[V], along: usize| {
        quads(along)
            .flat_map(|q| (0..4).map(move |k| [q[k], q[(k + 1) % 4], q[(k + 3) % 4]]))
            .map(|[a, b, d]| {
                let (e, f) = (p[b] - p[a], p[d] - p[a]);
                e.cross(f).dot(normal) / (e.len() * f.len()).max(1e-15)
            })
            .fold(f64::MAX, f64::min)
    };
    // A corner is where the ring turns; a long one is tried at its sharpest.
    let bend = |i: usize| {
        let (a, b) = (ring[i] - ring[(i + n - 1) % n], ring[(i + 1) % n] - ring[i]);
        1.0 - a.unit().dot(b.unit())
    };
    let mut from: Vec<usize> = (0..n).collect();
    let mut sides: Vec<usize> = (1..half).collect();
    if n > 24 {
        from.sort_by(|a, b| bend(*b).total_cmp(&bend(*a)));
        from.truncate(10);
        from.push(0);
        sides = [2, 3, 4, 6, 8].iter().map(|k| (half / k).max(1)).collect();
        sides.extend(sides.clone().iter().map(|k| half - k));
        sides.sort_unstable();
        sides.dedup();
    }
    let usual = half - (half / 2).max(1);
    let mut best = (f64::MIN, 0, usual);
    for f in from {
        for along in &sides {
            // As many quads as can be: the middle split makes them squarest.
            let much = (along * (half - along)) as f64 / (half * half) as f64;
            let good = worst(&net(f, *along), *along).min(0.5) + much * 0.4;
            if good > best.0 + 1e-6 {
                best = (good, f, *along);
            }
        }
    }
    let (_, f, along) = best;
    let p = net(f, along);
    if worst(&p, along) < 0.0 {
        return plate_of(ring, m);
    }
    let mut g = Geo::default();
    for q in &p {
        g.vert(*q, flat(*q), 0);
    }
    for q in quads(along) {
        g.quad(q.map(|i| i as u32), m);
    }
    g
}

/// Turned on a lathe about the X axis: (x, radius) from one end to the
/// other. Faces out when x grows.
pub(crate) fn lathe(profile: &[(f64, f64)], n: usize, m: Mat) -> Geo {
    grid(n, profile.len() - 1, m, |i, j| {
        let a = (i % n) as f64 / n as f64 * std::f64::consts::TAU;
        let (x, r) = profile[j];
        v(x, r * a.cos(), r * a.sin())
    })
}

/// The same over a part of the round, `arc` its two ends in degrees. A shell,
/// an outline that comes back to where it began, gets an edge at both ends.
pub(crate) fn lathe_arc(profile: &[(f64, f64)], n: usize, arc: [f64; 2], m: Mat) -> Geo {
    let at = |a: f64, (x, r): (f64, f64)| v(x, r * a.cos(), r * a.sin());
    let turn = |i: usize| (arc[0] + (arc[1] - arc[0]) * i as f64 / n as f64).to_radians();
    let mut g = grid(n, profile.len() - 1, m, |i, j| at(turn(i), profile[j]));
    let k = profile.len() - 1;
    let shut = (profile[0].0 - profile[k].0).abs() + (profile[0].1 - profile[k].1).abs() < 1e-6;
    if shut && k >= 4 && k.is_multiple_of(2) {
        for (i, away) in [(0, -1.0), (n, 1.0)] {
            let a = turn(i);
            // The outer side of the shell against its inner one.
            let edge =
                grid(1, k / 2 - 1, m, |u, j| at(a, profile[if u == 0 { j } else { k - 1 - j }]));
            let out = v(0.0, -a.sin(), a.cos()) * (away * (arc[1] - arc[0]).signum());
            let q = edge.q[0];
            g.add(if edge.face_normal(q).dot(out) < 0.0 { edge.flipped() } else { edge });
        }
    }
    g
}

/// What is turned about x has no slope along the round. An arc's first and
/// last points know of one face only and would lean away from it: they go on
/// as the whole round does, or two arcs side by side have an edge of light
/// between them. The flat ends of a shell stay as they are.
pub(crate) fn rounded(mut g: Geo) -> Geo {
    for (p, n) in g.p.iter().zip(&mut g.n) {
        let r = p.y.hypot(p.z);
        if r > 1e-6 {
            let way = v(0.0, -p.z / r, p.y / r);
            let along = n.dot(way);
            if along.abs() < 0.5 {
                *n = (*n - way * along).unit();
            }
        }
    }
    g
}

/// A tube along a path; the ends are closed.
pub(crate) fn tube(path: &[V], r: f64, n: usize, m: Mat) -> Geo {
    let ring: Vec<[f64; 2]> = (0..n)
        .map(|i| {
            let a = i as f64 / n as f64 * std::f64::consts::TAU;
            [a.cos() * r, a.sin() * r]
        })
        .collect();
    sweep(path, None, &ring, m)
}

/// Which way a path goes before and after each of its points; at the ends of
/// a closed one (the first point stands at its end once more) round the seam.
fn legs(path: &[V], closed: bool) -> Vec<[V; 2]> {
    let n = path.len();
    let far = |a: V, b: V| (a - b).len() > 1e-7;
    // Two points in one place have no direction between them: the next counts.
    let after = |i: usize| (i + 1..n).find(|j| far(path[*j], path[i]));
    let before = |i: usize| (0..i).rev().find(|j| far(path[*j], path[i]));
    (0..n)
        .map(|i| {
            let on = after(i).or(if closed { after(0) } else { None });
            let off = before(i).or(if closed { before(n - 1) } else { None });
            let on = on.map(|j| (path[j] - path[i]).unit());
            let off = off.map(|j| (path[i] - path[j]).unit());
            [off.or(on).unwrap_or(X), on.or(off).unwrap_or(X)]
        })
        .collect()
}

/// What stands across a way, taken round a bend from way `a` to way `b`
/// without turning about either.
fn carried(u: V, a: V, b: V) -> V {
    let c = a.dot(b);
    if c < -0.9999 {
        return u;
    }
    let ab = a + b;
    u - ab * (ab.dot(u) / (1.0 + c)) + b * (2.0 * a.dot(u))
}

/// A closed section carried along a path. `up`: which way the section's
/// second number points at each point; without it the section turns as
/// little as it can. The ends are closed; where the path comes back to its
/// first point they are joined there as at any other corner.
pub(crate) fn sweep(path: &[V], up: Option<&[V]>, section: &[[f64; 2]], m: Mat) -> Geo {
    let n = path.len();
    let mut closed = n > 3 && (path[0] - path[n - 1]).len() < 1e-6;
    let mut leg = legs(path, closed);
    if closed && leg[0][0].dot(leg[0][1]) < -0.5 {
        closed = false;
        leg = legs(path, false);
    }
    // A corner's section lies in the plane that halves it.
    let ways: Vec<V> = leg.iter().map(|[a, b]| (*a + *b).unit()).collect();
    let ups: Vec<V> = match up {
        Some(u) => steady(&ways, u),
        None => {
            let first = leg[0][1];
            let u = if first.y.abs() < 0.9 { Y } else { Z };
            let mut u = first.cross(u.cross(first).unit()).unit();
            let start = u;
            let mut all = vec![if closed { carried(u, first, ways[0]) } else { u }];
            for i in 1..n {
                all.push(carried(u, leg[i][0], ways[i]));
                u = carried(u, leg[i][0], leg[i][1]);
            }
            if closed {
                // What it has turned by on the way round is spread over it.
                let turned = u.cross(start).dot(first).atan2(u.dot(start));
                let mut at = vec![0.0; n];
                for i in 1..n {
                    at[i] = at[i - 1] + (path[i] - path[i - 1]).len();
                }
                for i in 0..n {
                    all[i] = turn(all[i], ways[i], turned * at[i] / at[n - 1]);
                }
            }
            all
        }
    };
    let mut rings: Vec<Vec<V>> = (0..n)
        .map(|i| {
            let ([a, b], t) = (leg[i], ways[i]);
            let side = ups[i].cross(t).unit();
            let u = t.cross(side).unit();
            // A bend's section is wider across, so that the tube keeps its width.
            let wide = 1.0 / ((1.0 + a.dot(b)) / 2.0).max(0.25).sqrt();
            let bend = if wide > 1.0 + 1e-9 { (a - b).unit() } else { V::default() };
            (section.iter())
                .map(|s| {
                    let o = side * s[0] + u * s[1];
                    path[i] + o + bend * (o.dot(bend) * (wide - 1.0))
                })
                .collect()
        })
        .collect();
    if closed {
        rings[n - 1] = rings[0].clone();
    }
    unfolded(&mut rings, &ways, closed);
    loft(&rings, [!closed; 2], m)
}

/// The way up at each point of a path, without a jump: a rib that climbs one
/// wall, crosses the ceiling and comes down the other passes places where the
/// path itself runs up, and there the section would turn over from one point
/// to the next. It goes on as it came instead; which way round it is, most of
/// the path decides.
fn steady(ways: &[V], up: &[V]) -> Vec<V> {
    let n = ways.len();
    let way = |i: usize| ways[i];
    let across: Vec<V> = (0..n).map(|i| up[i].cross(way(i))).collect();
    let turned = across.windows(2).any(|w| w[0].dot(w[1]) < 0.0);
    if !turned && across.iter().all(|a| a.len() > 1e-3) {
        return up.to_vec();
    }
    let start = (0..n).max_by(|a, b| across[*a].len().total_cmp(&across[*b].len())).unwrap_or(0);
    let mut out = up.to_vec();
    out[start] = way(start).cross(across[start].unit()).unit();
    for i in (start + 1..n).chain((0..start).rev()) {
        let before = if i > start { out[i - 1] } else { out[i + 1] };
        let t = way(i);
        let carried = (before - t * before.dot(t)).unit();
        // What was asked for, on the side it came on; where the path runs
        // along it, only what came.
        let side = across[i];
        let own = t.cross(side.unit()).unit();
        let own = if own.dot(carried) < 0.0 { -own } else { own };
        let k = ((side.len() - 0.1) / 0.3).clamp(0.0, 1.0);
        out[i] = (carried * (1.0 - k) + own * k).unit();
    }
    let kept: f64 = (0..n).map(|i| out[i].dot(way(i).cross(across[i]))).sum();
    if kept < 0.0 {
        out.iter_mut().for_each(|u| *u = -*u);
    }
    out
}

/// Where a path bends tighter than its section is thick, the rings cross each
/// other on the inside of the bend and the skin would lie in folds. There the
/// points of such rings meet in one place, a hair apart: a clean crease.
/// `ways`: how the path goes at each ring; `round`: the last ring is the first.
pub(crate) fn unfolded(rings: &mut [Vec<V>], ways: &[V], round: bool) {
    /// So far apart they stay, in the order they came in.
    const APART: f64 = 0.0002;
    let n = rings.len();
    if n < 3 {
        return;
    }
    let turns = if round { n - 1 } else { n };
    let runs = if round { turns * 2 } else { n };
    for k in 0..rings[0].len() {
        // Rings that crossed, taken together: where, how many, which way.
        struct Heap {
            at: V,
            weight: f64,
            way: V,
            from: usize,
            many: usize,
        }
        let mut heaps: Vec<Heap> = Vec::with_capacity(runs);
        for i in 0..runs {
            // The ends stay where they are: a lid lies on them.
            let end = !round && (i == 0 || i + 1 == n);
            let mut h = Heap {
                at: rings[i % turns][k],
                weight: if end { 1e6 } else { 1.0 },
                way: ways[i % turns],
                from: i,
                many: 1,
            };
            while let Some(l) = heaps.last() {
                let way = (l.way + h.way).unit();
                if (h.at - l.at).dot(way) >= 0.0 || (l.weight > 1e5 && h.weight > 1e5) {
                    break;
                }
                let all = l.weight + h.weight;
                h = Heap {
                    at: l.at * (l.weight / all) + h.at * (h.weight / all),
                    weight: all,
                    way: l.way + h.way,
                    from: l.from,
                    many: l.many + h.many,
                };
                heaps.pop();
            }
            heaps.push(h);
        }
        for h in heaps.iter().filter(|h| h.many > 1) {
            let way = h.way.unit() * APART;
            for j in 0..h.many {
                let i = h.from + j;
                // Round a closed path the middle one of two turns counts.
                if round && !(turns / 2..turns / 2 + turns).contains(&i) {
                    continue;
                }
                let end = |i: usize| !round && (i == 0 || i + 1 == n);
                if end(i) {
                    continue;
                }
                let off = if h.weight > 1e5 {
                    // Beside an end they stand in a row from it.
                    if end(h.from) { j as f64 } else { j as f64 - (h.many - 1) as f64 }
                } else {
                    j as f64 - (h.many - 1) as f64 / 2.0
                };
                rings[i % turns][k] = h.at + way * off;
            }
        }
        if round {
            rings[n - 1][k] = rings[0][k];
        }
    }
}

/// The same round a closed path, whose first point is not repeated.
pub(crate) fn hoop(path: &[V], up: &[V], section: &[[f64; 2]], m: Mat) -> Geo {
    let n = path.len();
    let way = |i: usize| {
        let (before, after) = (path[(i + n - 1) % n], path[(i + 1) % n]);
        ((path[i] - before).unit() + (after - path[i]).unit()).unit()
    };
    let ring = |i: usize| -> Vec<V> {
        let (at, before, after) = (path[i], path[(i + n - 1) % n], path[(i + 1) % n]);
        let (a, b) = ((at - before).unit(), (after - at).unit());
        let t = (a + b).unit();
        let side = up[i].cross(t).unit();
        let u = t.cross(side).unit();
        let wide = 1.0 / ((1.0 + a.dot(b)) / 2.0).max(0.25).sqrt();
        let bend = (a - b).unit();
        (section.iter())
            .map(|s| {
                let o = side * s[0] + u * s[1];
                at + o + bend * (o.dot(bend) * (wide - 1.0))
            })
            .collect()
    };
    let mut rings: Vec<Vec<V>> = (0..=n).map(|i| ring(i % n)).collect();
    let ways: Vec<V> = (0..n).map(way).collect();
    unfolded(&mut rings, &ways, true);
    loft(&rings, [false, false], m)
}

/// A section with rounded corners, `w` across and `h` up from its foot.
pub(crate) fn bar_section(w: f64, h: f64, r: f64) -> Vec<[f64; 2]> {
    let (a, r) = (w / 2.0, r.min(w / 2.0 * 0.98).min(h / 2.0 * 0.98));
    let k = r * 0.293;
    vec![
        [a - r, 0.0],
        [a - k, k],
        [a, r],
        [a, h - r],
        [a - k, h - k],
        [a - r, h],
        [-a + r, h],
        [-a + k, h - k],
        [-a, h - r],
        [-a, r],
        [-a + k, k],
        [-a + r, 0.0],
    ]
}

/// A box with rounded edges: three by three quads on each side. A long side
/// has more, since light is worked out at the points: a floor whose only points
/// lie in its corners would be as dark as they are.
pub(crate) fn rbox(size: [f64; 3], r: f64, m: Mat) -> Geo {
    let h = size.map(|s| s / 2.0);
    if r <= 1e-6 {
        // Quite plain: paint on a deck, the small things on a small thing.
        let mut g = Geo::default();
        for side in 0..6 {
            let k = side / 2;
            let (a, b) = ((k + 1) % 3, (k + 2) % 3);
            let sign = if side % 2 == 0 { 1.0 } else { -1.0 };
            let face = grid(1, 1, m, |i, j| {
                let mut c = [0.0; 3];
                c[k] = h[k] * sign;
                c[a] = h[a] * (i as f64 * 2.0 - 1.0);
                c[b] = h[b] * (j as f64 * 2.0 - 1.0);
                V::of(c)
            });
            g.add(if sign > 0.0 { face } else { face.flipped() });
        }
        return g;
    }
    let r = r.min(h[0] * 0.95).min(h[1] * 0.95).min(h[2] * 0.95).max(1e-5);
    let cuts = h.map(|h| {
        let flat = 2.0 * (h - r);
        if flat < 0.5 { 1 } else { (flat / 0.45).round().clamp(2.0, 8.0) as usize }
    });
    let mut g = Geo::default();
    for side in 0..6 {
        let k = side / 2;
        let (a, b) = ((k + 1) % 3, (k + 2) % 3);
        let sign = if side % 2 == 0 { 1.0 } else { -1.0 };
        let face = grid(cuts[a] + 2, cuts[b] + 2, m, |i, j| {
            let stop = |i: usize, h: f64, n: usize| match i {
                0 => -h,
                i if i == n + 2 => h,
                i => mix(-h + r, h - r, (i - 1) as f64 / n as f64),
            };
            let mut c = [0.0; 3];
            c[k] = h[k] * sign;
            c[a] = stop(i, h[a], cuts[a]);
            c[b] = stop(j, h[b], cuts[b]);
            let inner = [0, 1, 2].map(|q| c[q].clamp(-h[q] + r, h[q] - r));
            let d = V::of([0, 1, 2].map(|q| c[q] - inner[q]));
            V::of(inner) + d.unit() * r
        });
        g.add(if sign > 0.0 { face } else { face.flipped() });
    }
    g
}

/// A ball whose sides may be flat or full: exponents of 1 are round, small
/// ones boxy. Six faces of `n` by `n` quads.
pub(crate) fn blob(size: [f64; 3], power: f64, n: usize, m: Mat) -> Geo {
    let mut g = Geo::default();
    for side in 0..6 {
        let k = side / 2;
        let (a, b) = ((k + 1) % 3, (k + 2) % 3);
        let sign = if side % 2 == 0 { 1.0 } else { -1.0 };
        let face = grid(n, n, m, |i, j| {
            let t = |i: usize| {
                (((i as f64 / n as f64) * 2.0 - 1.0) * std::f64::consts::FRAC_PI_4).tan()
            };
            let mut c = [0.0; 3];
            c[k] = sign;
            c[a] = t(i);
            c[b] = t(j);
            // On the superellipsoid |x|^p + |y|^p + |z|^p = 1.
            let s = c.iter().map(|q: &f64| q.abs().powf(power)).sum::<f64>().powf(-1.0 / power);
            v(c[0] * s * size[0] / 2.0, c[1] * s * size[1] / 2.0, c[2] * s * size[2] / 2.0)
        });
        g.add(if sign > 0.0 { face } else { face.flipped() });
    }
    g
}

/// A coarse cage for Catmull-Clark.
#[derive(Clone, Default)]
pub(crate) struct Cage {
    pub p: Vec<V>,
    pub q: Vec<[u32; 4]>,
    /// How sharp an edge is: it stays sharp for that many steps.
    pub sharp: HashMap<(u32, u32), f64>,
    /// The edges that were drawn sharp, followed through all the steps.
    pub edges: BTreeSet<(u32, u32)>,
}

pub(crate) fn edge(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

impl Cage {
    pub fn crease(&mut self, a: u32, b: u32, s: f64) {
        if s > 0.0 {
            let e = self.sharp.entry(edge(a, b)).or_insert(0.0);
            *e = e.max(s);
            self.edges.insert(edge(a, b));
        }
    }

    /// The edges that were drawn sharp, joined to lines: each goes on until
    /// it ends or meets another.
    pub fn crests(&self) -> Vec<Vec<V>> {
        let mut next: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for (a, b) in &self.edges {
            next.entry(*a).or_default().push(*b);
            next.entry(*b).or_default().push(*a);
        }
        let mut left = self.edges.clone();
        let mut all = Vec::new();
        let ends = next.iter().filter(|n| n.1.len() != 2).map(|n| *n.0);
        // Closed ones have no end: they start anywhere.
        for start in ends.chain(next.keys().copied()) {
            for first in &next[&start] {
                if !left.remove(&edge(start, *first)) {
                    continue;
                }
                let (mut line, mut at) = (vec![start, *first], *first);
                while let [a, b] = next[&at][..] {
                    let Some(on) = [a, b].into_iter().find(|n| left.remove(&edge(at, *n))) else {
                        break;
                    };
                    line.push(on);
                    at = on;
                }
                all.push(line.iter().map(|i| self.p[*i as usize]).collect());
            }
        }
        all
    }

    /// One step of Catmull-Clark with half-sharp creases (DeRose 1998). The
    /// old points come first, in their old order.
    pub fn refined(&self) -> Cage {
        let np = self.p.len();
        let mut edges: HashMap<(u32, u32), (u32, [u32; 2], u8)> = HashMap::new();
        let mut order: Vec<(u32, u32)> = Vec::new();
        for (f, q) in self.q.iter().enumerate() {
            for k in 0..4 {
                let e = edge(q[k], q[(k + 1) % 4]);
                let entry = edges.entry(e).or_insert_with(|| {
                    order.push(e);
                    (order.len() as u32 - 1, [f as u32, u32::MAX], 0)
                });
                if entry.2 == 1 {
                    entry.1[1] = f as u32;
                }
                entry.2 += 1;
            }
        }
        let centre: Vec<V> = self
            .q
            .iter()
            .map(|q| q.iter().fold(V::default(), |a, i| a + self.p[*i as usize]) * 0.25)
            .collect();
        let sharp = |e: &(u32, u32)| -> f64 {
            if edges[e].2 < 2 { 100.0 } else { self.sharp.get(e).copied().unwrap_or(0.0) }
        };
        let mut out = Cage { p: vec![V::default(); np], ..Cage::default() };
        // Edge points.
        let edge_points: Vec<V> = order
            .iter()
            .map(|e| {
                let middle = (self.p[e.0 as usize] + self.p[e.1 as usize]) * 0.5;
                let info = &edges[e];
                if info.2 < 2 {
                    return middle;
                }
                let soft =
                    (middle * 2.0 + centre[info.1[0] as usize] + centre[info.1[1] as usize]) * 0.25;
                soft.lerp(middle, sharp(e).min(1.0))
            })
            .collect();
        // Old points.
        let mut faces_sum = vec![V::default(); np];
        let mut faces_n = vec![0.0f64; np];
        for (q, c) in self.q.iter().zip(&centre) {
            for i in q {
                faces_sum[*i as usize] += *c;
                faces_n[*i as usize] += 1.0;
            }
        }
        let mut edge_sum = vec![V::default(); np];
        let mut edge_n = vec![0.0f64; np];
        let mut creases: Vec<Vec<(u32, f64)>> = vec![Vec::new(); np];
        for e in &order {
            let s = sharp(e);
            for (a, b) in [(e.0, e.1), (e.1, e.0)] {
                edge_sum[a as usize] += self.p[b as usize];
                edge_n[a as usize] += 1.0;
                if s > 0.0 {
                    creases[a as usize].push((b, s));
                }
            }
        }
        for i in 0..np {
            let p = self.p[i];
            let n = edge_n[i].max(1.0);
            let soft = if faces_n[i] < 1.0 {
                p
            } else {
                let f = faces_sum[i] * (1.0 / faces_n[i]);
                let r = (edge_sum[i] * (1.0 / n) + p) * 0.5;
                (f + r * 2.0 + p * (n - 3.0)) * (1.0 / n)
            };
            out.p[i] = match creases[i].len() {
                0 | 1 => soft,
                2 => {
                    let c = &creases[i];
                    let line =
                        (p * 6.0 + self.p[c[0].0 as usize] + self.p[c[1].0 as usize]) * 0.125;
                    soft.lerp(line, ((c[0].1 + c[1].1) * 0.5).min(1.0))
                }
                k => {
                    let s = creases[i].iter().map(|c| c.1).sum::<f64>() / k as f64;
                    soft.lerp(p, s.min(1.0))
                }
            };
        }
        let first_edge = np as u32;
        out.p.extend(&edge_points);
        let first_face = out.p.len() as u32;
        out.p.extend(&centre);
        for (f, q) in self.q.iter().enumerate() {
            let mid = |k: usize| first_edge + edges[&edge(q[k], q[(k + 1) % 4])].0;
            for (k, corner) in q.iter().enumerate() {
                out.q.push([*corner, mid(k), first_face + f as u32, mid((k + 3) % 4)]);
            }
        }
        for (e, s) in &self.sharp {
            if *s > 1.0
                && let Some(info) = edges.get(e)
            {
                let m = first_edge + info.0;
                out.sharp.insert(edge(e.0, m), s - 1.0);
                out.sharp.insert(edge(e.1, m), s - 1.0);
            }
        }
        for e in &self.edges {
            if let Some(info) = edges.get(e) {
                let m = first_edge + info.0;
                out.edges.extend([edge(e.0, m), edge(e.1, m)]);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;

    use super::*;

    /// A bowl round the way it looks, 0.1 m across, its rim steeper than its middle.
    fn bowl(at: V) -> Geo {
        grid(12, 4, Mat::Crystal, |i, j| {
            let (a, r) = ((i % 12) as f64 / 12.0 * TAU, 0.05 * (1.0 - j as f64 / 4.4));
            at + v(r * a.cos(), r * a.sin(), 60.0 * r * r)
        })
    }

    #[test]
    fn a_strip_is_turned_as_a_whole() {
        // Edges two quads share run one way in one and the other way in the other.
        let one_way = |g: &Geo| {
            let mut runs = std::collections::HashSet::new();
            g.q.iter().all(|q| (0..4).all(|k| runs.insert((q[k], q[(k + 1) % 4]))))
        };
        let from = v(0.9, 0.0, 0.43);
        let whole = bowl(V::default()).looking(from);
        assert!(one_way(&whole) && one_way(&bowl(V::default()).looking(from * -1.0)));
        // Quad by quad its steep walls come out against their neighbours.
        assert!(!one_way(&bowl(V::default()).facing(from)));
        let sum: f64 = whole.q.iter().map(|q| whole.face_normal(*q).dot(from)).sum();
        assert!(sum > 0.0);
    }

    #[test]
    fn every_beam_has_wood_of_its_own() {
        let one = rbox([2.0, 0.1, 0.1], 0.005, Mat::Tone1);
        let mut g = one.clone().at(v(0.0, 0.0, 0.0));
        let n = g.p.len();
        g.add(one.at(v(0.0, 0.0, 0.6)));
        let up_to = |most: f64| g.sawn(|m| if m == Mat::Tone1 { most } else { 0.0 });
        let s = up_to(3.0);
        assert!(s[..n].iter().all(|o| *o == s[0]) && s[n..].iter().all(|o| *o == s[n]));
        assert!(s[0] != s[n]);
        // What is larger stays, and so does what is made of something else.
        assert!(up_to(1.0).iter().all(|o| *o == [0.0; 2]));
        assert!(g.sawn(|_| 0.0).is_empty());
    }

    #[test]
    fn two_arcs_that_meet_have_the_same_light_at_their_border() {
        let p = [(0.0, 0.20), (0.30, 0.20), (0.34, 0.14), (0.36, 0.14)];
        let made = |arc| rounded(lathe_arc(&p, 14, arc, Mat::Paint).shaded(38.0));
        // Straight up from the axle: z is the radius, y nothing.
        let border = |g: &Geo| -> Vec<(V, V)> {
            let all = g.p.iter().copied().zip(g.n.iter().copied());
            all.filter(|(p, _)| p.y.abs() < 1e-9 && p.z > 0.0).collect()
        };
        let (a, b) = (border(&made([20.0, 90.0])), border(&made([90.0, 210.0])));
        assert!(a.len() >= p.len() && a.len() == b.len());
        for (at, n) in &a {
            assert!(n.y.abs() < 1e-9, "{n:?} leans along the round");
            let same = |(p, m): &(V, V)| (*p - *at).len() < 1e-9 && (*m - *n).len() < 1e-9;
            assert!(b.iter().any(same), "{at:?} has another light there");
        }
    }

    #[test]
    fn what_lies_on_the_middle_is_there_once() {
        let g = bowl(v(0.0, 0.5, 1.0));
        let n = g.q.len();
        assert_eq!(g.clone().both().q.len(), n);
        assert_eq!(bowl(v(0.3, 0.5, 1.0)).both().q.len(), 2 * n);
        // Together: only the one beside the middle gets its twin.
        let mut two = g;
        two.add(bowl(v(0.3, 0.5, 1.0)));
        assert_eq!(two.both().q.len(), 3 * n);
    }

    #[test]
    fn a_face_that_is_there_already_is_found() {
        let one = bowl(v(0.3, 0.5, 1.0));
        let n = one.q.len();
        let with = |o: Geo| {
            let mut g = one.clone();
            g.add(o);
            let twice = g.twice();
            assert!(twice[..n].iter().all(|t| !t));
            twice[n..].iter().filter(|t| **t).count()
        };
        assert_eq!(with(one.clone()), n);
        assert_eq!(with(one.clone().at(v(4e-6, -4e-6, 4e-6))), n);
        // Another place, another side, another material: not the same face.
        assert_eq!(with(one.clone().at(v(1e-3, 0.0, 0.0))), 0);
        assert_eq!(with(one.clone().flipped()), 0);
        assert_eq!(with(one.clone().painted(Mat::Chrome)), 0);
    }
}
