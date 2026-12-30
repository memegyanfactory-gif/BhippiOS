//! Bark. First how high every place of it lies; its colour, its shade and its
//! roughness come out of that. One picture goes once round the trunk, so one
//! side of it can be the shady one. Sizes and tones were read off photographs
//! of real bark: contrast of about the same strength in every size from a
//! millimetre up to several ridges, furrows darker and redder than ridges.

use std::f64::consts::TAU;

use crate::math::*;
use crate::pic::{Picture, rows};
use crate::spec::{BarkSpec, hex};

type C = [f64; 3];

pub struct Bark {
    pub color: Vec<u8>,
    /// The same with what gathers at the foot of a tree.
    pub foot: Option<Vec<u8>>,
    /// Green roughness.
    pub rough: Vec<u8>,
    pub normal: Vec<u8>,
    pub relief: Relief,
}

/// The large ridges alone, for the shape of a trunk.
pub struct Relief {
    n: [usize; 2],
    a: Vec<f32>,
}

impl Relief {
    /// Metres in or out at a place on the picture.
    pub fn at(&self, u: f64, v: f64) -> f64 {
        let [n, m] = self.n.map(|n| n as i64);
        let (x, y) = (u.rem_euclid(1.0) * n as f64 - 0.5, v.rem_euclid(1.0) * m as f64 - 0.5);
        let (i, j) = (x.floor(), y.floor());
        let get =
            |i: i64, j: i64| f64::from(self.a[(j.rem_euclid(m) * n + i.rem_euclid(n)) as usize]);
        let (i, j, s, t) = (i as i64, j as i64, x - i, y - j);
        mix(mix(get(i, j), get(i + 1, j), s), mix(get(i, j + 1), get(i + 1, j + 1), s), t)
    }
}

fn blend(a: C, b: C, t: f64) -> C {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| mix(a[i], b[i], t))
}

/// A piece of bark: how many metres it is wide and high.
struct Tile<'a> {
    w: f64,
    h: f64,
    b: &'a BarkSpec,
}

/// One place of it.
#[derive(Clone, Copy, Default)]
struct Spot {
    /// Metres.
    h: f32,
    /// 0 at the bottom of a furrow, 1 on the back of a ridge.
    up: f32,
    /// The own number of the piece it belongs to.
    own: f32,
    /// How much it has of the second colour, where a piece came off.
    two: f32,
    /// How much of a mark lies on it.
    mark: f32,
    /// Which patch colour, from 1; 0: none.
    patch: f32,
}

/// What a place lies in: how far its edge is in metres, its own number and
/// its neighbour's, and the way to its middle in shares of its size.
struct Cell {
    edge: f64,
    own: f64,
    other: f64,
    d: V,
}

impl Cell {
    /// The same number from both sides of an edge.
    fn pair(&self) -> f64 {
        ((self.own + self.other) * 7.0).fract()
    }
}

impl Tile<'_> {
    /// Soft noise of one size, 0 to 1. It repeats at the edges.
    fn one(&self, x: f64, y: f64, sx: f64, sy: f64, seed: i64) -> f64 {
        let (nx, ny) = ((self.w / sx).round().max(1.0), (self.h / sy).round().max(1.0));
        noise(x / self.w * nx, y / self.h * ny, nx as i64, ny as i64, seed)
    }

    fn soft(&self, x: f64, y: f64, sx: f64, sy: f64, seed: i64) -> f64 {
        self.one(x, y, sx, sy, seed) * 0.57
            + self.one(x, y, sx * 0.5, sy * 0.5, seed + 100) * 0.28
            + self.one(x, y, sx * 0.25, sy * 0.25, seed + 200) * 0.15
    }

    /// Crumbs of every size between two, each as steep as the others.
    fn crumbs(&self, x: f64, y: f64, from: f64, to: f64, tall: f64, seed: i64) -> f64 {
        let (mut s, mut h, mut k) = (from, 0.0, seed);
        while s <= to {
            h += s * (self.one(x, y, s, s * tall, k) - 0.5);
            s *= 1.9;
            k += 1;
        }
        h
    }

    fn cells(&self, x: f64, y: f64, size: [f64; 2], seed: i64) -> Cell {
        let n = [(self.w / size[0]).round().max(2.0), (self.h / size[1]).round().max(2.0)];
        let (u, w) = (x / self.w * n[0], y / self.h * n[1]);
        let (fx, fy) = ((u - 0.5).floor() as i64, (w - 0.5).floor() as i64);
        let mut best = [(f64::MAX, V::default(), 0.0); 2];
        for j in -1..=2i64 {
            for i in -1..=2i64 {
                let (cx, cy) = (fx + i, fy + j);
                let (kx, ky) = (cx.rem_euclid(n[0] as i64), cy.rem_euclid(n[1] as i64));
                let own = hash(kx, ky, seed);
                let px = cx as f64 + 0.08 + 0.84 * own;
                let py = cy as f64 + 0.08 + 0.84 * (own * 977.0).fract();
                let d = v(px - u, py - w, 0.0);
                let far = d.dot(d);
                let me = (far, d, (own * 131.0).fract());
                if far < best[0].0 {
                    best = [me, best[0]];
                } else if far < best[1].0 {
                    best[1] = me;
                }
            }
        }
        let mid = (best[0].1 + best[1].1) * 0.5;
        let way = (best[1].1 - best[0].1).unit();
        let steep = v(way.x * n[0] / self.w, way.y * n[1] / self.h, 0.0).len();
        Cell { edge: mid.dot(way).max(0.0) / steep, own: best[0].2, other: best[1].2, d: best[0].1 }
    }

    /// Wandering ridges with ragged edges: where a place is counted.
    fn warped(&self, x: f64, y: f64) -> (f64, f64) {
        let b = self.b;
        let [gx, gy] = b.gap;
        let far = b.wander * 2.0;
        // It breaks at angles, in chips, not in curves.
        let one = self.cells(x, y, [gx * 0.34, gx * 0.62], 6);
        let two = self.cells(x, y, [gx * 0.13, gx * 0.20], 7);
        let wx = (self.soft(x, y, gx * 4.0, gy * 1.3, 5) - 0.5) * far
            + (one.own - 0.5) * gx * 0.26 * b.rag
            + (two.own - 0.5) * gx * 0.11 * b.rag
            + (self.one(x, y, gx * 0.6, gy * 0.20, 8) - 0.5) * gx * 0.30 * b.rag;
        // Neighbours stand at different heights, so that nothing lines up.
        let wy = (self.one(x, y, gx * 1.35, gy * 4.0, 9) - 0.5) * gy * 1.5 * b.slant
            + (self.one(x, y, gx * 3.0, gy * 0.8, 10) - 0.5) * gy * 0.30
            + (one.other - 0.5) * gx * 0.30 * b.rag;
        (x + wx, y + wy)
    }

    /// Ridges that part and join, furrows between them, cracks that cut the
    /// ridges into blocks.
    fn furrowed(&self, x: f64, y: f64) -> Spot {
        let b = self.b;
        let [gx, gy] = b.gap;
        let (px, py) = self.warped(x, y);
        let c = self.cells(px, py, b.gap, 11);
        // Where a furrow is closed, two ridges are one.
        let open = smooth(b.join * 0.95, b.join * 0.95 + 0.30, c.pair());
        let half = b.furrow
            * gx
            * 0.5
            * mix(0.30, 1.25, open)
            * (0.45 + 1.1 * self.one(x, y, gx * 1.4, gy * 0.28, 12));
        let wall = 1.0 - (1.0 - (c.edge / half).min(1.0)).powi(2);
        let back = 1.0 - (1.0 - (c.edge / (gx * 0.55)).min(1.0)).powi(2);
        let mut up = wall * (1.0 - b.round) + wall * back * b.round;
        let deep = b.deep * mix(0.20, 1.0, open);
        let top = (c.own - 0.5) * b.deep * 0.45 * b.tilt;
        let mut h = mix(-deep, top, up);
        let chip = self.cells(x, y, [gx * 0.34, gx * 0.62], 6);
        h += up * b.deep * 0.16 * b.rag * (chip.own - 0.5 + 0.8 * chip.d.y * (chip.own - 0.3));
        let mut two = 0.0;
        if b.cross > 0.0 {
            // Each ridge has cracks of its own.
            let (ox, oy) = (c.own * 7.3, c.own * 13.7);
            let k = self.cells(px + (px - x) * 0.6 + ox, py + oy, [gx * 1.5, b.block], 23);
            let wide = gx * 0.09 * (0.4 + 1.2 * self.one(x, y, gx * 0.6, gx * 0.4, 24));
            let open = smooth(1.0 - b.cross, 1.25 - b.cross, k.pair());
            let cut = (1.0 - (k.edge / wide.max(1e-4)).min(1.0)).powf(1.5) * open;
            // Blocks stand at angles of their own.
            let lean = (k.d.y * (k.own - 0.35) * 1.6
                + k.d.x * ((k.own * 37.0).fract() - 0.5) * 1.5)
                .clamp(-0.6, 0.6);
            h += up * b.deep * b.tilt * (0.42 * (k.own - 0.5) + 0.55 * lean);
            h -= up * b.deep * 0.62 * cut;
            up *= 1.0 - 0.85 * cut;
            two = smooth(0.78, 0.92, (k.own * 53.0).fract()) * b.bare;
        }
        if b.fine > 0.0 {
            let k = self.cells(px + 3.1, py, [gx * 0.27, gx * 0.62], 31);
            let on = smooth(0.35, 0.75, k.pair());
            let cut = (1.0 - (k.edge / 0.0014_f64.max(gx * 0.022)).min(1.0)).powi(2) * on * b.fine;
            h += up * b.deep * 0.10 * b.fine * (k.own - 0.5);
            h -= up * b.deep * 0.20 * cut;
            up *= 1.0 - 0.55 * cut;
        }
        Spot { h: h as f32, up: up as f32, own: c.own as f32, two: two as f32, ..Spot::default() }
    }

    /// Large thick plates whose sides go down in layers, with flakes like
    /// the pieces of a puzzle on their backs.
    fn plated(&self, x: f64, y: f64) -> Spot {
        let b = self.b;
        let [gx, gy] = b.gap;
        let (px, py) = self.warped(x, y);
        let c = self.cells(px, py, b.gap, 11);
        let open = smooth(b.join * 0.95, b.join * 0.95 + 0.30, c.pair());
        let half = b.furrow
            * gx
            * 0.5
            * mix(0.25, 1.2, open)
            * (0.45 + 1.1 * self.one(x, y, gx * 1.0, gy * 0.35, 12));
        let wall = 1.0 - (1.0 - (c.edge / half).min(1.0)).powi(2);
        let deep = b.deep * mix(0.22, 1.0, open);
        // Its sides: one layer over the other, each with an outline of its own.
        let layers = b.layers.max(1) as f64;
        let rim = ((c.edge - half * 0.7) / (gx * 0.42)).max(0.0);
        let q = rim * layers + (self.soft(x, y, gx * 0.55, gx * 0.60, 13) - 0.5) * 2.2;
        let q = q.clamp(0.0, layers);
        let step = q.floor() + smooth(0.0, 0.16, q.fract());
        let mut up = wall * (0.62 + 0.38 * step / layers);
        let top = (c.own - 0.5) * b.deep * 0.30 * b.tilt;
        let mut h = mix(-deep, top, up);
        // Flakes.
        let f = b.flake.max(0.004);
        let curve = |k: i64| {
            (self.one(x, y, f * 1.1, f * 1.1, k) - 0.5) * f * 1.35
                + (self.one(x, y, f * 0.38, f * 0.38, k + 60) - 0.5) * f * 0.42
        };
        let (fx, fy) = (x + curve(14) + (px - x) * 0.3, y + curve(15) + (py - y) * 0.05);
        let k = self.cells(fx + c.own * 3.7, fy + c.own * 5.1, [f, f * 1.25], 17);
        let gap = (1.0 - (k.edge / (f * 0.045)).min(1.0)).powi(2) * smooth(0.15, 0.5, k.pair());
        let curl = smooth(f * 0.22, 0.0, k.edge);
        let two = smooth(1.0 - b.bare, 1.02 - b.bare, (k.own * 53.0).fract());
        let thick = b.deep * 0.10 * b.tilt.max(0.3);
        let over = k.d.y * 0.9 + k.d.x * (k.own - 0.5);
        h +=
            wall * thick * ((k.own - 0.5) * 1.6 + 0.45 * curl - 1.1 * two - 0.7 * gap - 1.1 * over);
        up *= 1.0 - 0.45 * gap * wall;
        Spot {
            h: h as f32,
            up: up as f32,
            own: k.own as f32,
            two: (two * wall) as f32,
            ..Spot::default()
        }
    }

    /// Small round scales that lift at their edges; under those that fell the
    /// bark is redder.
    fn scaly(&self, x: f64, y: f64) -> Spot {
        let b = self.b;
        let [gx, gy] = b.gap;
        let (px, py) = self.warped(x, y);
        let k = self.cells(px, py, b.gap, 17);
        // Scales stand in crooked rows; between rows it is deeper.
        let row = self.soft(x, y, gx * 2.2, gy * 7.0, 18);
        let low = smooth(0.40 + 0.14 * b.furrow, 0.18, row);
        let fell = smooth(b.bare, b.bare - 0.03, (k.own * 53.0).fract());
        let e = k.edge / (gx * 0.5);
        let gap =
            (1.0 - (e / 0.16).min(1.0)).powi(2) * mix(0.25, 1.0, smooth(0.15, 0.55, k.pair()));
        let curl = smooth(0.55, 0.05, e) * (1.0 - fell) * smooth(0.2, 0.6, k.pair());
        let lean = k.d.y * 0.5 * (k.own * 1.4 - 0.2);
        let mut h = b.deep * ((k.own - 0.5) * 0.55 * b.tilt + lean * b.tilt * 0.8 + 0.22 * curl);
        h -= b.deep * (0.65 * gap + 0.60 * fell + 0.7 * low);
        let up = (1.0 - 0.75 * gap) * (1.0 - 0.45 * low) * (1.0 - 0.35 * fell);
        Spot {
            h: h as f32,
            up: up as f32,
            own: k.own as f32,
            two: fell.max(low * 0.6) as f32,
            ..Spot::default()
        }
    }

    /// A skin that only stretches: soft lumps, fine wrinkles round the stem.
    fn smooth_(&self, x: f64, y: f64) -> Spot {
        let b = self.b;
        let mut h = (self.soft(x, y, 0.16, 0.24, 3) - 0.5) * 0.010 * b.lumps;
        let place = smooth(0.35, 0.70, self.soft(x, y, 0.22, 0.16, 4));
        let y1 = y + (self.soft(x, y, 0.10, 0.05, 5) - 0.5) * 0.030;
        let fold = |s: f64, k: i64| {
            let n = self.one(x, y1, s * 14.0, s, k) * 2.0 - 1.0;
            (1.0 - n.abs() * 3.0).max(0.0).powi(2)
        };
        let folds = fold(0.0085, 6) * 0.8 + fold(0.004, 7) * 0.45 + fold(0.022, 8);
        h -= folds * 0.0011 * b.wrinkle * (0.25 + 0.75 * place);
        let up = 1.0 - (0.42 * folds * b.wrinkle * (0.3 + 0.7 * place)).min(0.8);
        let own = self.one(x, y, 0.05, 0.07, 9);
        Spot { h: h as f32, up: up as f32, own: own as f32, ..Spot::default() }
    }

    /// Paper that comes off round the stem, with rough black places.
    fn banded(&self, x: f64, y: f64) -> Spot {
        let b = self.b;
        let mut s = self.smooth_(x, y);
        // Sheets: their edges lift here and there.
        let [gx, gy] = b.gap;
        let y1 = y + (self.soft(x, y, gx, gy * 3.0, 21) - 0.5) * gy * 1.2;
        let c = self.cells(x + (self.one(x, y, gx * 0.3, gy, 22) - 0.5) * gx * 0.3, y1, b.gap, 23);
        let lifts = smooth(1.0 - b.bare, 1.15 - b.bare, c.pair())
            * smooth(0.35, 0.6, self.one(x, y, gx * 0.35, gy * 2.0, 24));
        let lip = smooth(gy * 0.16, 0.0, c.edge);
        let line = (1.0 - (c.edge / 0.0012).min(1.0)).powi(2);
        s.h += (b.deep * 0.30 * (lip * lifts + 0.35 * (c.own - 0.5))
            - 0.0010 * line * (0.3 + lifts)) as f32;
        s.up *= (1.0 - line * (0.25 + 0.6 * lifts)) as f32;
        s.two = (lifts * smooth(gy * 0.30, gy * 0.12, c.edge) * smooth(0.5, 0.6, c.own)) as f32;
        s.own = (0.5 * c.own + 0.5 * f64::from(s.own)) as f32;
        if b.black[0] > 0.0 {
            // Diamonds, wider than high.
            let size = [b.black[1], b.black[2]];
            let k = self.cells(x, y, [size[0] * 1.6, size[1] * 1.7], 27);
            let rag = self.soft(x, y, 0.05, 0.022, 28) - 0.5
                + (self.soft(x, y, 0.012, 0.010, 29) - 0.5) * 0.5;
            let r = 0.24 + 0.30 * (k.own * 53.0).fract();
            let far = k.d.x.abs() * 1.0 + k.d.y.abs() * 1.35 + rag * 0.55;
            let on = if k.own < b.black[0] { smooth(r + 0.02, r - 0.03, far) } else { 0.0 };
            if on > 0.0 {
                let rough = Tile {
                    w: self.w,
                    h: self.h,
                    b: &BarkSpec {
                        gap: [0.022, 0.05],
                        deep: 0.012,
                        furrow: 0.4,
                        cross: 0.6,
                        block: 0.03,
                        rag: 1.0,
                        tilt: 1.0,
                        round: 0.5,
                        wander: 0.008,
                        ..BarkSpec::default()
                    },
                };
                let q = rough.furrowed(x, y);
                let on = on as f32;
                s.h = s.h * (1.0 - on) + (q.h + 0.004) * on;
                s.up = s.up * (1.0 - on) + q.up * on;
                s.own = q.own;
                s.two = 0.0;
                s.patch = on;
            }
        }
        s
    }

    /// Patches of several ages: the oldest lie on top.
    fn flaking(&self, x: f64, y: f64) -> Spot {
        let b = self.b;
        let [gx, gy] = b.gap;
        let wx = (self.soft(x, y, gx * 0.9, gy * 0.8, 31) - 0.5) * gx * 1.7
            + (self.soft(x, y, gx * 0.22, gy * 0.18, 32) - 0.5) * gx * 0.4 * b.rag;
        let wy = (self.soft(x, y, gx * 0.9, gy * 0.8, 33) - 0.5) * gy * 1.2;
        let c = self.cells(x + wx, y + wy, b.gap, 34);
        let many = b.patches.len().max(1) as f64;
        // Large areas have mostly the same age.
        let old = self.soft(x, y, gx * 5.0, gy * 3.0, 35);
        let age = |own: f64| {
            ((own * 0.72 + smooth(0.25, 0.75, old) * 0.42) * many).floor().clamp(0.0, many - 1.0)
        };
        // Here and there a small piece came off by itself.
        let small = self.cells(x + wx * 0.5, y + wy * 0.5, [gx * 0.42, gy * 0.40], 38);
        let less = |own: f64| if own < 0.20 { 1.0 } else { 0.0 };
        let (mut mine, mut next) = (age(c.own), age(c.other));
        let mut c = c;
        if (small.edge < c.edge) && less(small.own) != less(small.other) {
            next = (mine - less(small.other)).max(0.0);
            c.edge = small.edge;
        }
        mine = (mine - less(small.own)).max(0.0);
        let step = b.deep / many;
        let mut h = mine * step;
        let edge = smooth(0.0, 0.0022, c.edge);
        if (mine - next).abs() > 0.5 {
            h = mix((mine + next) * 0.5 * step, h, 0.5 + 0.5 * edge);
            if mine > next {
                // The edge of what is still on lifts a little.
                h += step * 0.35 * smooth(0.010, 0.001, c.edge);
            }
        }
        let same = (mine - next).abs() < 0.5;
        let up = if same { 1.0 } else { 0.55 + 0.45 * smooth(0.0, 0.0035, c.edge) };
        h += (self.soft(x, y, 0.09, 0.14, 36) - 0.5) * 0.005 * b.lumps;
        if b.fibre > 0.0 {
            h += (self.soft(x, y, 0.006, 0.12, 37) - 0.5) * 0.0024 * b.fibre;
        }
        let tone = 0.5 * (c.own * 53.0).fract() + 0.5 * self.soft(x, y, gx * 0.8, gy * 0.6, 39);
        Spot {
            h: h as f32,
            up: up as f32,
            own: tone as f32,
            patch: (mine + 1.0) as f32,
            ..Spot::default()
        }
    }

    /// Rings where leaves have been, with fine cracks along the stem.
    fn ringed(&self, x: f64, y: f64) -> Spot {
        let b = self.b;
        let gy = b.gap[1];
        let n = (self.h / gy).round().max(1.0);
        let slant = (x / self.w * TAU).sin() * 0.22
            + (self.soft(x, y, self.w * 0.3, gy * 3.0, 41) - 0.5) * 0.9;
        let q = y / self.h * n
            + slant * b.wander.min(1.0)
            + (self.one(x, y, 0.02, 0.02, 42) - 0.5) * 0.06 * b.rag;
        let k = q.floor();
        let t = q - k;
        let own = hash((k as i64).rem_euclid(n as i64), 3, 43);
        // Each leaf left a ledge: high at its lower edge, then sinking in.
        let ledge = (1.0 - t).powi(2) * 0.8 + 0.2 * (1.0 - t);
        let scar = smooth(0.0, 0.05, t) * smooth(0.16 + 0.12 * own, 0.10, t);
        let mut h = b.deep * (ledge * (0.6 + 0.6 * own) - 0.5);
        let line = smooth(0.07, 0.0, t.min(1.0 - t));
        h -= b.deep * 0.5 * line;
        let mut up = 1.0 - 0.75 * line;
        let c = self.cells(
            x + (self.soft(x, y, 0.03, 0.06, 44) - 0.5) * 0.02,
            y + own * 3.0,
            [b.gap[0], b.gap[0] * 3.2],
            45,
        );
        let on = smooth(0.30, 0.7, c.pair()) * b.fine;
        let cut = (1.0 - (c.edge / (b.gap[0] * 0.10)).min(1.0)).powi(2) * on;
        h -= b.deep * 0.45 * cut;
        up *= 1.0 - 0.6 * cut;
        Spot {
            h: h as f32,
            up: up as f32,
            own: (0.6 * own + 0.4 * c.own) as f32,
            two: (scar * 0.8) as f32,
            ..Spot::default()
        }
    }

    /// Long strips of fibres that lie over one another; they flow round knots.
    fn stringy(&self, x: f64, y: f64) -> Spot {
        let b = self.b;
        let [gx, gy] = b.gap;
        let mut x1 = x
            + (self.soft(x, y, gx * 9.0, gy * 0.8, 51) - 0.5) * b.wander * 3.0
            + (self.soft(x, y, gx * 2.5, gy * 0.35, 52) - 0.5) * b.wander
            + (self.one(x, y, gx * 0.35, gy * 0.07, 58) - 0.5) * gx * 0.40 * b.rag
            + (self.one(x, y, gx * 0.12, gy * 0.018, 59) - 0.5) * gx * 0.20 * b.rag;
        let y1 = y + (self.one(x, y, gx * 1.35, gy * 4.0, 49) - 0.5) * gy * 1.6 * b.slant;
        let mut hole = 0.0;
        if b.knots > 0.0 {
            let k = self.cells(x, y, [0.24, 0.34], 53);
            if k.own < b.knots {
                let (kx, ky) = (0.24, 0.34);
                let (dx, dy) = (k.d.x * kx, k.d.y * ky);
                let r = 0.018 + 0.030 * (k.own * 53.0).fract();
                let far = (dx * dx * 1.7 + dy * dy * 0.55).sqrt();
                // What runs along the stem parts there.
                x1 += dx.signum() * r * 1.1 * (-(far / (r * 1.6)).powi(2)).exp();
                hole = smooth(r * 0.9, r * 0.25, far);
            }
        }
        let c = self.cells(x1, y1, b.gap, 54);
        let open = smooth(b.join * 0.95, b.join * 0.95 + 0.3, c.pair());
        let half = b.furrow * gx * 0.5 * mix(0.35, 1.3, open);
        let wall = 1.0 - (1.0 - (c.edge / half).min(1.0)).powi(2);
        let thread = |s: f64, k: i64| 1.0 - (self.one(x1, y, s, s * 16.0, k) * 2.0 - 1.0).abs();
        let threads = thread(gx * 0.42, 55) * 0.36
            + thread(gx * 0.21, 56) * 0.32
            + thread(gx * 0.11, 57) * 0.32;
        // Loose ends: pieces of a strip that are gone or stand off.
        let q = self.cells(x1, y1 + c.own * 3.0, [gx * 0.55, gy * 0.22], 47);
        let torn = smooth(0.62, 0.78, q.own);
        let end = (1.0 - (q.edge / (gx * 0.05)).min(1.0)).powi(2) * smooth(0.35, 0.7, q.pair());
        let mut up = wall * (0.40 + 0.60 * smooth(0.40, 0.80, threads)) * (1.0 - 0.45 * end);
        // Its ends lift.
        let lift = smooth(0.25, 0.5, c.d.y * (c.own - 0.5).signum()) * c.own;
        let mut h = b.deep
            * (mix(-mix(0.35, 1.0, open), 0.0, wall)
                + (threads - 0.6) * 0.95 * b.fibre
                + 0.45 * lift * b.tilt
                - 0.42 * torn * wall
                - 0.30 * end * wall
                + 0.30 * (q.own - 0.4) * b.tilt * wall);
        h += b.deep * 0.5 * (c.own - 0.5) * b.tilt * wall;
        h -= hole * 0.030;
        up *= 1.0 - 0.9 * hole;
        Spot {
            h: h as f32,
            up: up as f32,
            own: c.own as f32,
            two: ((0.6 * torn + 0.4 * smooth(0.80, 0.9, (c.own * 53.0).fract())) * b.bare * 3.0)
                .min(1.0) as f32,
            ..Spot::default()
        }
    }

    /// Short lines across the stem: the pores of the bark.
    fn pores(&self, x: f64, y: f64) -> f64 {
        let [n, long, high, clear] = self.b.marks;
        let across = (self.w / (long * 2.2)).round().max(1.0);
        let up = (n * self.h).round().max(1.0);
        let mut most: f64 = 0.0;
        for lay in 0..2i64 {
            let bow = (self.one(x, y, 0.12, 0.05, 61) - 0.5) * 0.010;
            let v0 = (y + bow) / self.h * up + lay as f64 * 0.5;
            let row = v0.floor();
            let u0 = x / self.w * across + hash((row as i64).rem_euclid(up as i64), lay, 50);
            let k = u0.floor();
            let id = (
                (k as i64).rem_euclid(across as i64),
                (row as i64).rem_euclid(up as i64) + lay * 977,
            );
            let own = hash(id.0, id.1, 51);
            let dx = (u0 - k - 0.5) / (0.10 + 0.38 * own * own);
            let thick = high * n * (0.4 + 1.0 * hash(id.0, id.1, 52));
            let rag = (self.one(x, y, 0.004, 0.003, 62) - 0.5) * 0.9;
            let dy = (v0 - row - 0.5) / thick.max(1e-3);
            let ends = (1.0 - dx * dx).max(0.0).sqrt();
            if hash(id.0, id.1, 53) < 0.72 {
                most = most.max(
                    smooth(1.0, 0.5, dy.abs() / ends.max(1e-3) + rag) * smooth(0.0, 0.2, ends),
                );
            }
        }
        most * clear
    }

    fn spot(&self, x: f64, y: f64, dot: f64) -> Spot {
        let b = self.b;
        let mut s = match b.kind.as_str() {
            "plated" => self.plated(x, y),
            "scaly" => self.scaly(x, y),
            "smooth" => self.smooth_(x, y),
            "banded" => self.banded(x, y),
            "flaking" => self.flaking(x, y),
            "ringed" => self.ringed(x, y),
            "stringy" => self.stringy(x, y),
            _ => self.furrowed(x, y),
        };
        let clean = if b.kind == "banded" { 1.0 - f64::from(s.patch) } else { 1.0 };
        if b.marks[0] > 0.0 {
            let on = self.pores(x, y) * clean;
            s.mark = on as f32;
            s.h += (0.0012 * on) as f32;
        }
        if b.grain > 0.0 {
            let to = (b.gap[0] * 0.8).clamp(0.012, 0.05);
            let q = self.crumbs(x, y, dot * 2.2, to, b.tall, 71) * b.grain;
            s.h += (q * (0.35 + 0.65 * f64::from(s.up))) as f32;
        }
        s
    }
}

/// Heights on a square that repeats.
struct Field {
    n: usize,
    m: usize,
    a: Vec<f32>,
}

impl Field {
    /// A mean over about `r` dots to each side.
    fn soft(&self, r: usize) -> Field {
        let mut a = self.a.clone();
        let (mut n, mut m) = (self.n, self.m);
        // Along the rows, then over: twice this is both ways.
        for _ in 0..4 {
            let r = r.clamp(1, n / 3) as i64;
            let k = 1.0 / (2 * r + 1) as f32;
            let from = &a;
            let mut to = vec![0.0f32; n * m];
            // One row of the new one is one column of the old one.
            rows(&mut to, m, |x, row| {
                let at = |y: usize, x: i64| from[y * n + x.rem_euclid(n as i64) as usize];
                for (y, o) in row.iter_mut().enumerate() {
                    *o = (x as i64 - r..=x as i64 + r).map(|x| at(y, x)).sum::<f32>() * k;
                }
            });
            a = to;
            std::mem::swap(&mut n, &mut m);
        }
        Field { n: self.n, m: self.m, a }
    }

    /// How much of the sky each place sees, 0 to 1.
    fn sky(&self, step: f64, far: f64) -> Vec<f32> {
        let (n, m) = (self.n as i64, self.m as i64);
        let mut reach = Vec::new();
        let mut d = 1.5 * step;
        while d < far {
            reach.push(d);
            d *= 1.75;
        }
        let ways: Vec<Vec<(i64, i64, f32)>> = (0..10)
            .map(|k| {
                let a = (k as f64 + 0.3) / 10.0 * TAU;
                reach
                    .iter()
                    .map(|d| {
                        let (x, y) = ((a.cos() * d / step).round(), (a.sin() * d / step).round());
                        (
                            x as i64,
                            y as i64,
                            (1.0 / ((x * x + y * y).sqrt() * step).max(step)) as f32,
                        )
                    })
                    .collect()
            })
            .collect();
        let mut out = vec![0.0f32; self.a.len()];
        rows(&mut out, self.n, |y, row| {
            for (x, o) in row.iter_mut().enumerate() {
                let h = self.a[y * self.n + x];
                let mut all = 0.0;
                for w in &ways {
                    let mut most = 0.0f32;
                    for (i, j, k) in w {
                        let q = (y as i64 + j).rem_euclid(m) * n + (x as i64 + i).rem_euclid(n);
                        most = most.max((self.a[q as usize] - h) * k);
                    }
                    all += 1.0 / (1.0 + most * most);
                }
                *o = all / ways.len() as f32;
            }
        });
        out
    }
}

struct Tones {
    color: C,
    second: C,
    inner: C,
    fresh: C,
    marks: C,
    lichen: C,
    algae: C,
    moss: C,
    patches: Vec<C>,
}

impl Tones {
    fn new(b: &BarkSpec) -> Result<Tones, String> {
        let patches: Result<Vec<_>, _> = b.patches.iter().map(|c| hex(c)).collect();
        Ok(Tones {
            color: hex(&b.color)?,
            second: hex(&b.second)?,
            inner: hex(&b.inner)?,
            fresh: hex(&b.fresh)?,
            marks: hex(&b.marks_color)?,
            lichen: hex(&b.lichen_color)?,
            algae: hex(&b.algae_color)?,
            moss: hex(&b.moss_color)?,
            patches: patches?,
        })
    }
}

/// How much is shown of the foot of a trunk.
#[derive(Clone, Copy)]
pub enum Foot<'a> {
    None,
    /// Its colour just above the ground.
    Color,
    /// Another bark up to so many metres: old birches are rough and black
    /// there.
    Other(&'a BarkSpec, f64),
}

/// One turn of bark round a stem that is `w` metres round, `n` dots wide and
/// `tall` times as high.
pub fn draw(b: &BarkSpec, w: f64, n: usize, tall: usize, foot: Foot<'_>) -> Result<Bark, String> {
    let t = Tones::new(b)?;
    let step = w / n as f64;
    let m = n * tall;
    let tile = Tile { w, h: w * tall as f64, b };
    let place = |x: usize, y: usize| ((x as f64 + 0.5) * step, (m as f64 - y as f64 - 0.5) * step);
    let mut all = vec![Spot::default(); n * m];
    let under = match foot {
        Foot::Other(b, edge) => Some((Tile { w, h: tile.h, b }, Tones::new(b)?, edge)),
        _ => None,
    };
    // Above 0 the other bark; tongues of the upper one reach down into it.
    let low = |x: f64, y: f64| -> f64 {
        let Some((o, _, edge)) = &under else { return -1.0 };
        let rag = (o.one(x, y, w * 0.40, 1.2, 71) - 0.5) * 1.5
            + (o.one(x, y, 0.075, 0.42, 72) - 0.5) * 1.35
            + (o.soft(x, y, 0.024, 0.050, 73) - 0.5) * 0.60;
        edge * (1.0 + rag) - y
    };
    rows(&mut all, n, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            // The picture's top is up on the tree.
            let (px, py) = place(x, y);
            let deep = low(px, py);
            *o = match &under {
                Some((other, _, _)) if deep > 0.0 => other.spot(px, py, step),
                _ => tile.spot(px, py, step),
            };
            if under.is_some() && deep <= 0.0 {
                // It lies on top, and its edge stands off a little.
                o.h += (0.006 + 0.003 * smooth(-0.02, 0.0, deep)) as f32;
            }
        }
    });
    let high = Field { n, m, a: all.iter().map(|s| s.h).collect() };
    let dots = |m: f64| (m / step).round().max(1.0) as usize;
    let fine = high.soft(dots(0.0022));
    let sky = high.sky(step, (b.gap[0] * 0.8).clamp(0.015, 0.06));

    let paint = |foot: bool| {
        let mut out = Picture::new(n, m);
        rows(&mut out.px, n, |y, row| {
            for (x, o) in row.iter_mut().enumerate() {
                let i = y * n + x;
                let s = all[i];
                let (px, py) = place(x, y);
                let deep = high.a[i] - fine.a[i];
                let c = match &under {
                    Some((other, t, _)) if low(px, py) > 0.0 => {
                        tone(other, t, &s, px, py, deep, f64::from(sky[i]), foot)
                    }
                    _ => tone(&tile, &t, &s, px, py, deep, f64::from(sky[i]), foot),
                };
                *o = c.map(|c| c as f32);
            }
        });
        out
    };
    let color = paint(under.is_some()).jpeg(true, 87)?;
    let at_foot =
        if matches!(foot, Foot::Color) { Some(paint(true).jpeg(true, 87)?) } else { None };

    let mut rough = Picture::new(n, m);
    rows(&mut rough.px, n, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let s = all[y * n + x];
            let r = b.rough + 0.06 * (1.0 - f64::from(s.up)) + 0.05 * (f64::from(s.own) - 0.5);
            *o = [1.0, r.clamp(0.05, 1.0) as f32, 0.0];
        }
    });
    let mut normal = Picture::new(n, m);
    let at = |x: i64, y: i64| {
        f64::from(high.a[(y.rem_euclid(m as i64) * n as i64 + x.rem_euclid(n as i64)) as usize])
    };
    rows(&mut normal.px, n, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let (x, y) = (x as i64, y as i64);
            let dx = (at(x + 1, y) - at(x - 1, y)) / (2.0 * step);
            let dy = (at(x, y - 1) - at(x, y + 1)) / (2.0 * step);
            let k = 1.0 / (1.0 + (dx * dx + dy * dy).sqrt() / 4.0);
            let n = v(-dx * k, -dy * k, 1.0).unit();
            *o = [n.x, n.y, n.z].map(|c| (c * 0.5 + 0.5) as f32);
        }
    });
    // The large ridges: every fourth dot is enough.
    let large = high.soft(dots(0.0035));
    let (nn, mm) = (n / 4, m / 4);
    let mut a = vec![0.0f32; nn * mm];
    for y in 0..mm {
        for x in 0..nn {
            a[(mm - 1 - y) * nn + x] = large.a[(y * 4 + 2) * n + x * 4 + 2];
        }
    }
    let mean = a.iter().sum::<f32>() / a.len().max(1) as f32;
    a.iter_mut().for_each(|h| *h -= mean);
    Ok(Bark {
        color,
        foot: at_foot,
        rough: rough.half().jpeg(false, 82)?,
        normal: normal.jpeg(false, 88)?,
        relief: Relief { n: [nn, mm], a },
    })
}

#[allow(clippy::too_many_arguments)]
fn tone(t: &Tile<'_>, c: &Tones, s: &Spot, x: f64, y: f64, fine: f32, sky: f64, foot: bool) -> C {
    let b = t.b;
    let (up, own) = (f64::from(s.up), f64::from(s.own));
    let slow = t.soft(x, y, t.w * 0.16, t.w * 0.24, 81);
    let spots = t.soft(x, y, 0.016, 0.022, 82);
    let mut top = blend(
        c.color,
        c.second,
        (smooth(0.35, 0.75, slow) * 0.55 + (spots - 0.5) * 0.7).max(0.0) * b.motley,
    );
    if s.patch > 0.0 && !c.patches.is_empty() {
        if b.kind == "banded" {
            top = blend(top, c.patches[0], f64::from(s.patch));
        } else {
            top = c.patches[(s.patch as usize - 1).min(c.patches.len() - 1)];
            top = blend(top, c.color, (spots - 0.55).max(0.0) * 1.2 * b.motley);
        }
    }
    top = blend(top, c.fresh, f64::from(s.two));
    let inner = if b.kind == "banded" {
        blend(c.inner, c.inner.map(|c| c * 0.45), f64::from(s.patch))
    } else {
        c.inner
    };
    let mut out = blend(inner, top, smooth(0.08, 0.72, up));
    out = out.map(|c| c * (1.0 + (own - 0.5) * 0.75 * b.motley) * (0.86 + 0.28 * slow));
    // Worn grains are lighter, pits between them darker.
    let grain = (f64::from(fine) / 0.0011).clamp(-1.0, 1.0);
    out = out.map(|c| c * (1.0 + 0.30 * grain * b.wear));
    // Edges that broke not long ago.
    let edge = smooth(0.55, 1.0, grain) * smooth(0.55, 0.85, t.one(x, y, 0.05, 0.07, 83));
    out = blend(out, c.fresh, edge * 0.45 * b.wear * smooth(0.4, 0.9, up));
    out = blend(out, c.marks, f64::from(s.mark));
    let tops = smooth(0.45, 0.85, up) * smooth(0.45, 0.8, sky);
    if b.lichen > 0.0 {
        // Crusts with edges like coasts, large and small, thin in places.
        let near = t.soft(x, y, t.w * 0.22, t.w * 0.22, 98) - 0.5;
        let mut on: f64 = 0.0;
        for (size, k) in [(0.085, 91), (0.028, 92)] {
            let n = t.one(x, y, size, size * 0.8, k) * 0.62
                + t.one(x, y, size * 0.36, size * 0.33, k + 20) * 0.26
                + t.soft(x, y, size * 0.12, size * 0.12, k + 40) * 0.16;
            let edge = 0.80 - 0.34 * b.lichen - near * 0.35;
            let thin = 0.40 + 0.60 * smooth(0.30, 0.60, t.soft(x, y, 0.010, 0.010, k + 11));
            on = on.max(smooth(edge, edge + 0.035, n) * thin);
        }
        let shade = 0.82 + 0.36 * t.one(x, y, 0.005, 0.005, 97);
        out = blend(out, c.lichen.map(|c| c * shade), on * tops * 0.88);
    }
    // One side is the damp one.
    let side = 0.5 + 0.5 * ((x / t.w - 0.5) * TAU).cos();
    let damp = side + (t.soft(x, y, t.w * 0.12, t.w * 0.20, 85) - 0.5) * 1.1;
    let reach = t.w.min(1.6);
    let ground =
        if foot { (-y / (reach * 0.22)).exp() * smooth(t.h * 0.98, t.h * 0.6, y) } else { 0.0 };
    if b.algae > 0.0 {
        let on = smooth(0.62, 1.15, damp + ground * 1.0) * (0.45 + 0.55 * spots) * b.algae;
        // A film: the bark shows through.
        out = blend(
            out,
            [0, 1, 2].map(|i| c.algae[i] * 0.55 + c.algae[i] * out[i] * 2.4),
            on * smooth(0.10, 0.6, up),
        );
    }
    if b.moss > 0.0 {
        let fuzz = t.soft(x, y, 0.006, 0.006, 86);
        let lump = t.soft(x, y, 0.05, 0.06, 87);
        let want =
            b.moss * (0.25 * damp + if foot { 0.95 * ground } else { 0.0 }) + 0.42 * (lump - 0.5);
        let on = smooth(0.34, 0.60, want + 0.12 * (fuzz - 0.5));
        out = blend(out, c.moss.map(|c| c * (0.35 + 1.3 * fuzz)), on * 0.92);
    }
    if foot {
        // Splashed earth.
        let wet = (-y / (reach * 0.07)).exp() * smooth(t.h * 0.5, t.h * 0.2, y);
        out = blend(out, [0.060, 0.044, 0.030], wet * (0.35 + 0.5 * spots));
    }
    if b.kind == "smooth" || b.kind == "banded" {
        let run = t.soft(x, y, 0.035, 0.55, 88) * 0.6 + t.soft(x, y, 0.012, 0.22, 89) * 0.4;
        let k = 1.0 - 0.42 * smooth(0.46, 0.74, run) * b.motley;
        out = out.map(|c| c * k);
    }
    let shade = sky.powf(b.shade);
    out.map(|c| (c * shade).clamp(0.0, 0.92))
}
