//! Made-up films whose truth is known exactly: flat things in a room, seen by
//! a moving camera. Each frame is the mean of three moments, like an open
//! shutter, with grain on top.

use std::path::Path;

use bhippi_draw::Pic;
use bhippi_draw::shape::{self, Fill, Shape};
use bhippi_media::files;

pub type P = [f64; 2];
pub type V = [f64; 3];

pub fn less(a: V, b: V) -> V {
    std::array::from_fn(|k| a[k] - b[k])
}
pub fn plus(a: V, b: V, k: f64) -> V {
    std::array::from_fn(|n| a[n] + k * b[n])
}
pub fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn unit(a: V) -> V {
    let l = dot(a, a).sqrt();
    a.map(|v| v / l)
}
pub fn far(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// A camera: x to the right, y down, z away.
#[derive(Clone, Copy)]
pub struct Eye {
    pub at: V,
    pub to: V,
    pub lens: f64,
}

impl Eye {
    fn axes(&self) -> [V; 3] {
        let z = unit(less(self.to, self.at));
        let x = unit(cross([0.0, 1.0, 0.0], z));
        [x, cross(z, x), z]
    }
    /// Where a place of the room is seen, in pixels.
    pub fn see(&self, x: V, size: [usize; 2]) -> P {
        let a = self.axes();
        let d = less(x, self.at);
        let k = self.lens / dot(d, a[2]);
        [
            k * dot(d, a[0]) + (size[0] - 1) as f64 / 2.0,
            k * dot(d, a[1]) + (size[1] - 1) as f64 / 2.0,
        ]
    }
}

type Paint<'a> = Box<dyn Fn(f64, f64, f64) -> V + Sync + 'a>;

/// A flat thing: a corner, its two sides (at right angles), and its colour at
/// a place on it at a moment.
pub struct Flat<'a> {
    pub corner: V,
    pub sides: [V; 2],
    pub paint: Paint<'a>,
}

impl Flat<'_> {
    pub fn corners(&self) -> [V; 4] {
        let ([u, v], o) = (self.sides, self.corner);
        [o, plus(o, u, 1.0), plus(plus(o, u, 1.0), v, 1.0), plus(o, v, 1.0)]
    }
}

fn dice(x: i64, y: i64, seed: u32) -> f64 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (y as u32).wrapping_mul(0x85EB_CA77)
        ^ seed.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    f64::from((h ^ (h >> 15)) & 0xFFFF) / 65535.0
}

fn clouds(x: f64, y: f64, seed: u32) -> f64 {
    let (i, j) = (x.floor(), y.floor());
    let even = |t: f64| t * t * (3.0 - 2.0 * t);
    let (a, b) = (even(x - i), even(y - j));
    let at = |k: i64, l: i64| dice(i as i64 + k, j as i64 + l, seed);
    (at(0, 0) * (1.0 - a) + at(1, 0) * a) * (1.0 - b) + (at(0, 1) * (1.0 - a) + at(1, 1) * a) * b
        - 0.5
}

/// A worn surface with painted boxes on it: `cell` is how large its largest
/// spots are.
pub fn worn(base: V, seed: u32, cell: f64) -> Paint<'static> {
    Box::new(move |x, y, _| {
        let (x, y) = (x / cell, y / cell);
        let v = 46.0 * clouds(x * 2.0, y * 2.0, seed)
            + 34.0 * clouds(x * 5.0, y * 5.0, seed + 1)
            + 20.0 * clouds(x * 11.0, y * 11.0, seed + 2);
        let (i, j) = (x.floor() as i64, y.floor() as i64);
        let d = |k: u32| dice(i, j, seed + 7 + k);
        let (a, b) = (x - x.floor(), y - y.floor());
        let (l, t) = (0.1 + 0.4 * d(0), 0.1 + 0.4 * d(1));
        let boxed = a > l && a < l + 0.15 + 0.3 * d(2) && b > t && b < t + 0.12 + 0.25 * d(3);
        std::array::from_fn(|k| {
            base[k] + v + if boxed { 150.0 * (d(4 + k as u32) - 0.5) } else { 0.0 }
        })
    })
}

/// One picture at a moment: the nearest flat thing at each place.
fn seen(eye: &Eye, flats: &[Flat<'_>], t: f64, [w, h]: [usize; 2]) -> Vec<V> {
    let a = eye.axes();
    let ready: Vec<(V, f64, V, V, f64, f64)> = flats
        .iter()
        .map(|f| {
            let n = cross(f.sides[0], f.sides[1]);
            let to = less(f.corner, eye.at);
            let long = f.sides.map(|s| dot(s, s).sqrt());
            (n, dot(to, n), to, [long[0], long[1], 0.0], long[0], long[1])
        })
        .collect();
    let mut out = Vec::with_capacity(w * h);
    for i in 0..w * h {
        let mut c = [0.0; 3];
        for s in 0..4 {
            let x = (i % w) as f64 + 0.25 - 0.5 * f64::from(s & 1) - (w - 1) as f64 / 2.0;
            let y = (i / w) as f64 + 0.25 - 0.5 * f64::from(s >> 1) - (h - 1) as f64 / 2.0;
            let d: V = std::array::from_fn(|k| (x * a[0][k] + y * a[1][k]) / eye.lens + a[2][k]);
            let mut near = (f64::MAX, [205.0; 3]);
            for (f, (n, on, to, _, lu, lv)) in flats.iter().zip(&ready) {
                let go = on / dot(d, *n);
                if go > 0.02 && go < near.0 {
                    let hit = less(d.map(|v| v * go), *to);
                    let (p, q) = (dot(hit, f.sides[0]) / lu, dot(hit, f.sides[1]) / lv);
                    if p >= 0.0 && q >= 0.0 && p < *lu && q < *lv {
                        near = (go, (f.paint)(p, q, t));
                    }
                }
            }
            c = plus(c, near.1, 0.25);
        }
        out.push(c);
    }
    out
}

/// Films a stage frame by frame. `over` draws what lies in front of it all.
pub fn film(
    dir: &Path,
    name: &str,
    count: usize,
    size: [usize; 2],
    stage: &(dyn Fn(f64) -> (Eye, Vec<Flat<'static>>) + Sync),
    over: &(dyn Fn(&mut Pic, f64) + Sync),
) {
    std::fs::create_dir_all(dir.join(name)).unwrap();
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|all| {
        for _ in 0..3 {
            all.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if i >= count {
                        break;
                    }
                    let mut sum = vec![[0.0; 3]; size[0] * size[1]];
                    for t in [-0.2, 0.0, 0.2].map(|t| i as f64 + t) {
                        let (eye, flats) = stage(t);
                        let px = seen(&eye, &flats, t, size)
                            .into_iter()
                            .map(|c| [c[0], c[1], c[2], 255.0].map(|v| v.clamp(0.0, 255.0) as u8))
                            .collect();
                        let mut p = Pic { w: size[0], h: size[1], px };
                        over(&mut p, t);
                        sum.iter_mut()
                            .zip(&p.px)
                            .for_each(|(s, c)| (0..3).for_each(|k| s[k] += f64::from(c[k]) / 3.0));
                    }
                    let px = sum
                        .iter()
                        .enumerate()
                        .map(|(k, c)| {
                            let grain = |n: u32| {
                                5.0 * (dice(k as i64, i as i64, n)
                                    + dice(i as i64, k as i64, n + 9)
                                    - 1.0)
                            };
                            [c[0] + grain(1), c[1] + grain(2), c[2] + grain(3), 255.0]
                                .map(|v| v.clamp(0.0, 255.0).round() as u8)
                        })
                        .collect();
                    let file = dir.join(name).join(format!("{:04}.png", i + 1));
                    std::fs::write(file, files::png(&Pic { w: size[0], h: size[1], px }).unwrap())
                        .unwrap();
                }
            });
        }
    });
}

/// A filled shape by its corners, in places whose whole numbers are the
/// middles of pixels.
pub fn shape(p: &mut Pic, points: &[P], c: [u8; 4]) {
    let at: Vec<[f32; 2]> =
        points.iter().map(|p| [(p[0] + 0.5) as f32, (p[1] + 0.5) as f32]).collect();
    let path = shape::polygon(&at, true).unwrap();
    shape::brush(p, &Shape { path, fill: Some(Fill::plain(c)), stroke: None });
}

/// The mean and the largest.
pub fn size_of(v: &[f64]) -> (f64, f64) {
    (v.iter().sum::<f64>() / v.len().max(1) as f64, v.iter().copied().fold(0.0, f64::max))
}

/// A folder for one test. With BHIPPI_KEEP set to a folder it stays there, to
/// look at what the test made.
pub fn folder(name: &str) -> tempfile::TempDir {
    match std::env::var_os("BHIPPI_KEEP") {
        Some(at) => {
            tempfile::Builder::new().prefix(name).rand_bytes(0).disable_cleanup(true).tempdir_in(at)
        }
        None => tempfile::tempdir(),
    }
    .unwrap()
}
