//! What the inside of a vehicle is made of: seams, displays, knobs, vents.

use std::f64::consts::TAU;

use crate::math::*;
use crate::mats::Mat;
use crate::mesh::*;
use crate::screens;

/// A stitched seam: a narrow band that lies on a surface, with one stitch
/// of its picture after the other.
pub(crate) fn seam(p: &[V], up: &[V], wide: f64) -> Geo {
    let n = p.len() - 1;
    let line = Line::new(p.to_vec());
    let mut g = grid(n, 2, Mat::Stitch, |i, j| {
        let t = (p[(i + 1).min(n)] - p[i.saturating_sub(1)]).unit();
        let side = up[i].cross(t).unit();
        let lift = if j == 1 { 0.0010 } else { 0.0004 };
        p[i] + side * ((j as f64 - 1.0) * wide / 2.0) + up[i] * lift
    });
    for j in 0..3 {
        for i in 0..=n {
            g.uv[j * (n + 1) + i] = [line.at[i] / 0.0065, j as f64 / 2.0];
        }
    }
    g.shaded(60.0)
}

/// Three ways of something flat: to the right, up, and out of it.
#[derive(Clone, Copy)]
pub(crate) struct Face {
    pub at: V,
    pub right: V,
    pub up: V,
}

impl Face {
    /// Looks to the rear, leaning back by some degrees and turned towards
    /// the left by others.
    pub fn new(at: V, lean: f64, turn: f64) -> Face {
        let deg = [lean, -turn, 0.0];
        Face { at, right: turned(v(-1.0, 0.0, 0.0), deg), up: turned(Y, deg) }
    }
    pub fn out(&self) -> V {
        self.right.cross(self.up)
    }
    pub fn put(&self, p: V) -> V {
        self.at + self.right * p.x + self.up * p.y + self.out() * p.z
    }
    /// From a lathe's axes: X out.
    pub fn lathe(&self, o: V, p: V) -> V {
        self.put(v(o.x + p.y, o.y + p.z, o.z + p.x))
    }
    pub fn on(&self, g: Geo) -> Geo {
        g.moved(|p| self.put(p))
    }
}

/// Part of the screens' picture on a flat place, a little in front of it.
pub(crate) fn picture(f: &Face, size: [f64; 2], px: [f64; 4], out: f64) -> Geo {
    let mut g = grid(1, 1, Mat::Screen, |i, j| {
        f.put(v((i as f64 - 0.5) * size[0], (j as f64 - 0.5) * size[1], out))
    });
    for j in 0..2 {
        for i in 0..2 {
            let y = px[1] + px[3] * (1.0 - j as f64);
            g.uv[j * 2 + i] = [(px[0] + px[2] * i as f64) / screens::WIDE, y / screens::HIGH];
        }
    }
    g.shaded(30.0)
}

/// A display: glass over black, a thin metal edge behind it.
pub(crate) fn display(f: &Face, size: [f64; 2], px: [f64; 4], edge: f64) -> Geo {
    let [w, h] = size;
    let mut g =
        f.on(rbox([w + edge * 2.0, h + edge * 2.0, 0.008], 0.0038, Mat::Gloss)).shaded(50.0);
    let rim = rbox([w + edge * 2.0 + 0.003, h + edge * 2.0 + 0.003, 0.005], 0.0024, Mat::Satin);
    g.add(f.on(rim.at(v(0.0, 0.0, -0.0042))).shaded(50.0));
    g.add(picture(f, size, px, 0.0043));
    g
}

/// A knob with a knurled edge, standing out of a face.
pub(crate) fn knob(f: &Face, at: V, r: f64, high: f64, m: Mat) -> Geo {
    let n = 36;
    let ring = |x: f64, q: f64, cut: f64| (x, q, cut);
    let rows = [
        ring(0.0, r * 1.02, 0.0),
        ring(high * 0.12, r * 1.02, 0.0),
        ring(high * 0.18, r, 0.03),
        ring(high * 0.82, r * 0.99, 0.03),
        ring(high * 0.90, r * 0.98, 0.0),
        ring(high, r * 0.90, 0.0),
    ];
    let mut g = grid(n, rows.len() - 1, m, |i, j| {
        let a = (i % n) as f64 / n as f64 * TAU;
        let (x, q, cut) = rows[j];
        let q = q * if i % 2 == 1 { 1.0 - cut } else { 1.0 };
        f.lathe(at, v(x, q * a.cos(), q * a.sin()))
    });
    let top: Vec<V> = (0..n)
        .map(|i| {
            let a = i as f64 / n as f64 * TAU;
            f.lathe(at, v(high, r * 0.90 * a.cos(), r * 0.90 * a.sin()))
        })
        .collect();
    g.add(cap_of(&top, Mat::Gloss));
    let o = f.out();
    let axis = f.put(at);
    for k in 0..g.q.len() {
        let q = g.q[k];
        let mid = q.iter().fold(V::default(), |a, i| a + g.p[*i as usize]) * 0.25 - axis;
        let n = g.face_normal(q).unit();
        let flank = (mid - o * mid.dot(o)).unit();
        if n.dot(o) * 1.2 + n.dot(flank) < 0.0 {
            g.q[k] = [q[3], q[2], q[1], q[0]];
        }
    }
    g.shaded(24.0)
}

/// A round air vent like a turbine: a metal ring, blades, a hub to turn.
pub(crate) fn turbine(f: &Face, r: f64) -> Geo {
    let put = |g: Geo| g.moved(|p| f.lathe(V::default(), p));
    let ring = [
        (-0.016, r * 1.02),
        (0.004, r * 1.0),
        (0.0085, r * 0.965),
        (0.0090, r * 0.915),
        (0.0060, r * 0.880),
        (-0.004, r * 0.862),
    ];
    let mut g = put(lathe(&ring, 40, Mat::Satin)).shaded(50.0);
    let well = [(-0.004, r * 0.862), (-0.030, r * 0.80), (-0.031, 0.0005)];
    g.add(put(lathe(&well, 28, Mat::Dark)).shaded(40.0));
    for k in 0..11 {
        let a = f64::from(k) / 11.0 * TAU;
        let blade = grid(3, 2, Mat::Gloss, |i, j| {
            let q = r * mix(0.20, 0.855, i as f64 / 3.0);
            // Twisted, as a turbine's blades are.
            let t = (j as f64 / 2.0 - 0.5) * mix(0.55, 0.30, i as f64 / 3.0);
            f.put(v(q * (a + t).cos(), q * (a + t).sin(), 0.001 - 0.014 * j as f64 / 2.0))
        });
        g.add(blade.facing(f.out()).shaded(50.0));
    }
    let hub = [
        (-0.012, r * 0.24),
        (0.004, r * 0.24),
        (0.0065, r * 0.215),
        (0.0070, r * 0.17),
        (0.0055, r * 0.155),
        (0.0055, 0.0005),
    ];
    g.add(put(lathe(&hub, 24, Mat::Satin)).shaded(40.0));
    g.add(
        f.on(rbox([r * 0.045, r * 0.24, 0.003], 0.001, Mat::Gloss).at(v(0.0, 0.0, 0.0065)))
            .shaded(40.0),
    );
    g
}

/// A sheet of holes over a loudspeaker, with a metal ring.
pub(crate) fn speaker(f: &Face, r: f64) -> Geo {
    let dome =
        [(0.0004, r), (0.0030, r * 0.94), (0.0042, r * 0.7), (0.0048, r * 0.35), (0.0050, 0.0005)];
    let mut g = lathe(&dome, 32, Mat::Mesh).moved(|p| f.lathe(V::default(), p));
    // The holes lie straight, not round the middle.
    let (right, up, at) = (f.right, f.up, f.at);
    g = g.laid(|p| [(p - at).dot(right), (p - at).dot(up)]).shaded(60.0);
    let ring = [(-0.002, r * 1.07), (0.0034, r * 1.06), (0.0046, r * 1.03), (0.0030, r * 0.995)];
    g.add(lathe(&ring, 32, Mat::Satin).moved(|p| f.lathe(V::default(), p)).shaded(50.0));
    g
}
