//! The Entity: the living form of light on the splash. Some 420 long threads
//! and a cloud of dust lie on a sphere; layered sine waves bend them, each
//! one bending what the last one left, so the skin folds like silk and glows
//! where it gathers. A finished start-up step sends a wave of light through
//! it, and in the end its threads spin into the mark (the git-graph B with
//! its green start node) and rush past.
//!
//! It is worked out live on the CPU, for the moment asked for, by a few
//! threads that each draw their share into a buffer of their own; the light
//! is put together in [`glow`](super::glow). The form is computed at knots
//! along every thread and drawn as fine points between them.

use std::f32::consts::{PI, TAU};

use super::timeline::{clamp01, ease_out, smooth};

/// A pixel of light: red, green, blue (linear) and nothing.
pub type Light = [f32; 4];

const THREADS: usize = 420;
/// Knots along a thread (a multiple of the CPU's vector width).
const KNOTS: usize = 324;
/// Rows of dust, `KNOTS` grains each.
const DUST: usize = 180;
/// Points drawn from one knot to the next.
const FINE: usize = 5;
/// The furthest a point out of focus is scattered, in blurs.
const SCATTER: f32 = 3.2;

/// The look was tuned with this many points per thread, grains of dust and
/// pixels per card unit; a point's light is weighed so any others match it.
const TUNED: (f32, f32, f32) = (2600., 260_000., 1.5);

/// The amount of bend, its frequency and its speed, wave after wave.
const BENDS: [(f32, f32, f32); 4] =
    [(0.42, 1.7, 0.55), (0.26, 2.9, -0.8), (0.13, 5.3, 1.1), (0.055, 10.7, -1.5)];

const SILK: [(f32, u32); 6] = [
    (0., 0x0c3f6b),
    (0.25, 0x1f8fc4),
    (0.45, 0xa9ecff),
    (0.60, 0xfff4e6),
    (0.78, 0xff9d5c),
    (1., 0xc22f4a),
];
const MARK: [(f32, u32); 5] =
    [(0., 0x2f9fe0), (0.35, 0xbfeeff), (0.58, 0xfff6ea), (0.80, 0xffb07a), (1., 0xf0616a)];
const GREEN: u32 = 0x3be47a;

/// The mark's nodes in its own 64-unit space (y up): where and how big. The
/// first is the green start node.
const NODES: [((f32, f32), f32); 3] = [((0., 64.), 8.6), ((0., 32.), 6.4), ((0., 0.), 6.4)];

/// What the form does at one moment.
#[derive(Debug, Clone, Default)]
pub struct Moment {
    /// Seconds since it was born.
    pub t: f32,
    /// How many steps are done, 0 to 6 (moves smoothly).
    pub done: f32,
    /// How long ago each wave of light started.
    pub waves: Vec<f32>,
    /// From the living form (0) to the mark (1).
    pub morph: f32,
    /// The mark rushing past the eye, 0 to 1.
    pub pass: f32,
}

fn linear(rgb: u32) -> [f32; 3] {
    [rgb >> 16, rgb >> 8, rgb].map(|v| ((v & 255) as f32 / 255.).powf(2.2))
}

fn palette(stops: &[(f32, u32)]) -> Vec<[f32; 3]> {
    (0..512)
        .map(|i| {
            let u = i as f32 / 511.;
            let next = stops.iter().position(|s| s.0 >= u).unwrap_or(stops.len() - 1).max(1);
            let (a, b) = (stops[next - 1], stops[next]);
            let k = clamp01((u - a.0) / (b.0 - a.0));
            let (ca, cb) = (linear(a.1), linear(b.1));
            std::array::from_fn(|c| ca[c] + (cb[c] - ca[c]) * k)
        })
        .collect()
}

/// The sine of `x` full turns, close enough for a picture and simple enough
/// for the compiler to do four at a time.
#[inline(always)]
fn sin_turns(x: f32) -> f32 {
    const ROUND: f32 = 12_582_912.;
    let f = x - ((x + ROUND) - ROUND);
    let y = f * (8. - 16. * f.abs());
    y * (0.775 + 0.225 * y.abs())
}

/// Small, repeatable random numbers.
struct Dice(u32);

impl Dice {
    /// Row `id`'s own, whichever thread makes it.
    fn of(id: usize) -> Self {
        let mut dice = Self((id as u32 + 1).wrapping_mul(0x9e37_79b9) | 1);
        dice.roll();
        dice
    }

    fn roll(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 16_777_216.
    }

    /// Normally distributed round zero.
    fn normal(&mut self) -> f32 {
        (-2. * (1. - self.roll()).ln()).sqrt() * (TAU * self.roll()).cos()
    }
}

type Line = [f32; KNOTS];

/// A thread, or a row of dust: where its knots lie on the sphere and in the
/// mark (these never change), and where they are now.
struct Row {
    id: usize,
    /// For dust: which of the mark's nodes it becomes.
    node: Option<usize>,
    /// Its place in the order the rows leave for the mark, 0 to 1.
    turn: f32,
    ball: [Line; 3],
    mark: [Line; 3],
    /// 0 where the mark hides it (inside a node).
    seen: Line,
    /// Threads crowd at the poles: dimmer there.
    pole: Line,
    at: [Line; 3],
    hue: Line,
    wave: Line,
}

/// The mark's strokes as many short steps, from its lower left node.
fn strokes() -> [Vec<(f32, f32)>; 3] {
    let line = |a: (f32, f32), b: (f32, f32), n: usize| {
        (0..n).map(move |i| {
            let t = i as f32 / (n - 1) as f32;
            (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
        })
    };
    let bend = |a: (f32, f32), c: (f32, f32), b: (f32, f32)| {
        (0..30).map(move |i| {
            let t = i as f32 / 29.;
            let (u, v, w) = ((1. - t) * (1. - t), 2. * t * (1. - t), t * t);
            (a.0 * u + c.0 * v + b.0 * w, a.1 * u + c.1 * v + b.1 * w)
        })
    };
    let bow = |x: f32, r: f32, top: f32, foot: f32| {
        let mid = (top + foot) / 2.;
        let mut path: Vec<_> = line((42., top), (x, top), 30).collect();
        path.extend(bend((x, top), (x + r, top), (x + r, mid)));
        path.extend(bend((x + r, mid), (x + r, foot), (x, foot)));
        path.extend(line((x, foot), (42., foot), 30));
        path
    };
    [line((42., 92.), (42., 28.), 80).collect(), bow(62., 16., 30., 60.), bow(66., 18., 60., 92.)]
        .map(|path| path.into_iter().map(|(x, y)| (x - 42., 92. - y)).collect())
}

/// The point `s` (0 to 1) of the way along `path`, and the way across it.
fn along(path: &[(f32, f32)], lengths: &[f32], s: f32) -> ((f32, f32), (f32, f32)) {
    let whole = lengths[lengths.len() - 1];
    let point = |d: f32| {
        let d = d.clamp(0., whole);
        let i = lengths.partition_point(|&l| l < d).clamp(1, lengths.len() - 1);
        let k = (d - lengths[i - 1]) / (lengths[i] - lengths[i - 1]).max(1e-6);
        let (a, b) = (path[i - 1], path[i]);
        (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k)
    };
    let (a, b) = (point(s * whole - 0.6), point(s * whole + 0.6));
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx.hypot(dy).max(1e-6);
    (point(s * whole), (-dy / len, dx / len))
}

/// From the mark's units to the form's.
fn to_form(x: f32, y: f32, z: f32) -> [f32; 3] {
    [(x - 20.) / 64. * 1.72, (y - 32.) / 64. * 1.72, z / 64. * 1.72]
}

impl Row {
    fn new(id: usize, node: Option<usize>, turn: f32) -> Self {
        let none = [0.; KNOTS];
        Self {
            id,
            node,
            turn,
            ball: [none; 3],
            mark: [none; 3],
            seen: [1.; KNOTS],
            pole: [1.; KNOTS],
            at: [none; 3],
            hue: none,
            wave: none,
        }
    }

    fn set(&mut self, i: usize, ball: [f32; 3], mark: [f32; 3]) {
        for c in 0..3 {
            self.ball[c][i] = ball[c];
            self.mark[c][i] = mark[c];
        }
        let round = (1. - ball[1] * ball[1]).max(0.).sqrt();
        self.pole[i] = (round * 2.6).min(1.).powf(1.5);
    }

    fn thread(id: usize, stroke: usize, path: &[(f32, f32)], lengths: &[f32], turn: f32) -> Self {
        let mut row = Self::new(id, None, turn);
        let from = id as f32 * 2.399_963;
        let height = 1. - 2. * (id as f32 + 0.5) / THREADS as f32;
        // The strokes that end inside a node taper more slowly there.
        let taper = if stroke == 0 { 60. } else { 14. };
        for i in 0..KNOTS {
            let s = i as f32 / (KNOTS - 1) as f32;
            let a = from + s * TAU + 0.15 * (s * 2. * TAU + from).sin();
            let y = (height + 0.10 * (s * 2. * TAU + from * 3.).sin()).clamp(-0.999, 0.999);
            let r = (1. - y * y).sqrt();
            let ((x, up), (nx, ny)) = along(path, lengths, s);
            let round = from + s * 5.;
            let tube = 4.1 * (s * taper).min(1.).sqrt() * ((1. - s) * taper).min(1.).sqrt();
            let (mx, my) = (x + nx * round.cos() * tube, up + ny * round.cos() * tube);
            row.set(i, [a.cos() * r, y, a.sin() * r], to_form(mx, my, round.sin() * tube));
            let hidden = NODES.iter().any(|&((x, y), r)| (mx - x).hypot(my - y) < r - 0.2);
            row.seen[i] = if hidden { 0. } else { 1. };
        }
        row
    }

    fn dust(id: usize, dice: &mut Dice) -> Self {
        // Half of it for the green node, the biggest and the brightest.
        let node = [0, 1, 2, 0][id % 4];
        let mut row = Self::new(id, Some(node), dice.roll());
        let ((x, y), r) = NODES[node];
        for i in 0..KNOTS {
            let v = [dice.normal(), dice.normal(), dice.normal()];
            let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-6);
            let v = v.map(|c| c / len);
            row.set(i, v, to_form(x + v[0] * r, y + v[1] * r, v[2] * r));
        }
        row
    }

    /// Bends the row for the moment. Returns the box it is in.
    fn bend(&mut self, now: &Now) -> [(f32, f32); 3] {
        let Self { ball, at, hue, wave, .. } = self;
        *wave = [0.; KNOTS];
        for &(front, strength) in &now.waves {
            for i in 0..KNOTS {
                let x = (ball[1][i] * 0.8 + ball[0][i] * 0.4 - front) / 0.16;
                // A bell, like exp(-x²).
                let h = (1. - x * x / 8.).max(0.);
                let h = h * h;
                let h = h * h;
                wave[i] += h * h * strength;
            }
        }
        let [x, y, z] = at;
        for i in 0..KNOTS {
            let swell = 1. + wave[i] * 0.05;
            x[i] = ball[0][i] * swell;
            y[i] = ball[1][i] * swell;
            z[i] = ball[2][i] * swell;
        }
        for (k, (amount, often, speed)) in BENDS.into_iter().enumerate() {
            let a = amount * now.bend;
            let f = often / TAU;
            let phase = |p: f32| (speed * now.time + p * (k + 1) as f32) / TAU;
            let (px, py, pz) = (phase(0.7), phase(2.1), phase(4.4));
            for i in 0..KNOTS {
                let (qx, qy, qz) = (x[i], y[i], z[i]);
                x[i] = qx + a * sin_turns(f * qy + px);
                y[i] = qy + a * sin_turns(f * qz + py);
                z[i] = qz + a * sin_turns(f * qx + pz);
            }
        }
        let (cy, sy) = (now.spin.cos(), now.spin.sin());
        let (cx, sx) = (0.35_f32.cos(), 0.35_f32.sin());
        let drift = now.t * 0.5 / TAU;
        for i in 0..KNOTS {
            let (qx, qy, qz) = (x[i], y[i], z[i]);
            let (dx, dy, dz) = (qx - ball[0][i], qy - ball[1][i], qz - ball[2][i]);
            let far = (dx * dx + dy * dy + dz * dz).sqrt();
            hue[i] = 0.5 + 0.5 * sin_turns((1.9 * qx + 1.3 * qy + 2.2 * far) / TAU + drift);
            let (px, py, pz) = (qx * now.size, qy * now.size, qz * now.size);
            let (rx, rz) = (px * cy + pz * sy, pz * cy - px * sy);
            x[i] = rx;
            y[i] = py * cx - rz * sx;
            z[i] = py * sx + rz * cx;
        }
        [x, y, z].map(|line| {
            line.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &v| (lo.min(v), hi.max(v)))
        })
    }
}

/// The moment, worked out once for all rows.
struct Now {
    t: f32,
    time: f32,
    bend: f32,
    size: f32,
    spin: f32,
    /// Each wave's front along the form, and how strong it still is.
    waves: Vec<(f32, f32)>,
    /// How much of the form there is yet.
    born: f32,
    /// How green it still is.
    green: f32,
    bright: f32,
    morph: f32,
    pass: f32,
}

impl Now {
    fn new(m: &Moment) -> Self {
        let born = ease_out(m.t / 1.15);
        let mut pulse = 0.;
        let mut waves = Vec::new();
        for &d in m.waves.iter().filter(|&&d| d > 0. && d < 0.8) {
            pulse += (-d * 6.).exp() * ((d * 9.).min(1.) * PI / 2.).sin();
            waves.push((-1.25 + d / 0.55 * 2.5, 1. - d / 0.8));
        }
        Self {
            t: m.t,
            time: m.t * 1.05 + 1.1,
            bend: (0.30 + 0.45 * born + 0.10 * pulse) * (1. + 0.05 * m.done / 6.),
            size: (0.06 + 0.94 * born) * (1. + 0.04 * (m.t * 2.3).sin()) * (1. + 0.07 * pulse),
            spin: 0.4 + m.t * 0.42,
            waves,
            born,
            green: 1. - smooth(0., 0.42, m.t),
            bright: 0.80 + 0.03 * m.done,
            morph: m.morph,
            pass: m.pass,
        }
    }
}

/// Where the form is and what its points weigh, the same for all rows.
struct View {
    /// Moves the form's middle to the picture's, then keeps it in height.
    shift: [f32; 3],
    fit: f32,
    /// Light pixels per card unit, and the picture's size.
    scale: f32,
    w: usize,
    h: usize,
    middle: (f32, f32),
    /// Points between knots (fewer on a small card or a slow computer).
    fine: usize,
}

/// A part of the picture, in pixels: from (`x0`, `y0`) up to (`x1`, `y1`).
/// Only this much of a buffer is ever touched: on a busy computer moving
/// memory is what makes a frame late.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Area {
    pub x0: usize,
    pub y0: usize,
    pub x1: usize,
    pub y1: usize,
}

impl Area {
    /// Nothing yet, in a picture of `w` × `h`.
    fn none(w: usize, h: usize) -> Self {
        Self { x0: w, y0: h, x1: 0, y1: 0 }
    }

    pub fn is_empty(&self) -> bool {
        self.x0 >= self.x1 || self.y0 >= self.y1
    }

    /// Both, and what lies between.
    pub fn with(self, other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        Self {
            x0: self.x0.min(other.x0),
            y0: self.y0.min(other.y0),
            x1: self.x1.max(other.x1),
            y1: self.y1.max(other.y1),
        }
    }
}

/// What a drawing thread owns: its rows and its own light.
struct Share {
    rows: Vec<Row>,
    light: Vec<Light>,
    /// The part of `light` that has any.
    area: Area,
}

/// Palettes and the scatter of points out of focus.
struct Tables {
    silk: Vec<[f32; 3]>,
    mark: Vec<[f32; 3]>,
    scatter: Vec<(f32, f32)>,
}

pub struct Entity {
    w: usize,
    h: usize,
    scale: f32,
    shares: Vec<Share>,
    tables: Tables,
}

impl Entity {
    /// A form for a light picture of `w` × `h`, `scale` pixels per card
    /// unit, drawn by `threads` threads.
    pub fn new(w: usize, h: usize, scale: f32, threads: usize) -> Self {
        let threads = threads.max(1);
        let mut dice = Dice(0x9e37_79b9);
        let paths = strokes().map(|path| {
            let mut lengths = vec![0.];
            for pair in path.windows(2) {
                let last = lengths[lengths.len() - 1];
                lengths.push(last + (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1));
            }
            (path, lengths)
        });
        let mut shares: Vec<Share> = (0..threads)
            .map(|_| Share { rows: Vec::new(), light: vec![[0.; 4]; w * h], area: Area::default() })
            .collect();
        // The threads are dealt to the strokes by their length, shuffled.
        let mut deal: Vec<usize> =
            (0..THREADS).map(|i| usize::from(i >= 110) + usize::from(i >= 245)).collect();
        for i in (1..deal.len()).rev() {
            deal.swap(i, ((dice.roll() * (i + 1) as f32) as usize).min(i));
        }
        let mut numbered: Vec<_> = shares.iter_mut().enumerate().collect();
        super::team::each(&mut numbered, |(nth, share)| {
            for id in (*nth..THREADS).step_by(threads) {
                let (path, lengths) = &paths[deal[id]];
                let turn = Dice::of(id).roll();
                share.rows.push(Row::thread(id, deal[id], path, lengths, turn));
            }
            for id in (*nth..DUST).step_by(threads) {
                share.rows.push(Row::dust(id, &mut Dice::of(THREADS + id)));
            }
        });
        let scatter = (0..8192)
            .map(|_| {
                let mut one = || dice.normal().clamp(-SCATTER, SCATTER);
                (one(), one())
            })
            .collect();
        let tables = Tables { silk: palette(&SILK), mark: palette(&MARK), scatter };
        Self { w, h, scale, shares, tables }
    }

    /// Draws the form at `moment`, with `fine` of its points (0 to 1).
    pub fn draw(&mut self, moment: &Moment, fine: f32) {
        let now = Now::new(moment);
        let Self { w, h, scale, shares, tables } = self;
        let mut bounds = [(f32::MAX, f32::MIN); 3];
        let mut grow = |b: [(f32, f32); 3]| {
            for (all, one) in bounds.iter_mut().zip(b) {
                *all = (all.0.min(one.0), all.1.max(one.1));
            }
        };
        let boxes = super::team::each(shares, |share| {
            let mut b = [(f32::MAX, f32::MIN); 3];
            for row in &mut share.rows {
                for (all, one) in b.iter_mut().zip(row.bend(&now)) {
                    *all = (all.0.min(one.0), all.1.max(one.1));
                }
            }
            b
        });
        boxes.into_iter().for_each(&mut grow);
        let middle = |b: (f32, f32)| (b.0 + b.1) / 2.;
        let tall = (bounds[1].1 - bounds[1].0) / 2.;
        let view = View {
            shift: [middle(bounds[0]) * 0.85, middle(bounds[1]), middle(bounds[2]) * 0.7],
            fit: (1. + (tall / 1.27).powi(8)).powf(-1. / 8.),
            scale: *scale,
            w: *w,
            h: *h,
            middle: (*w as f32 / 2., *h as f32 * 0.385),
            fine: ((FINE as f32 * fine * scale.min(1.)).round() as usize).clamp(1, FINE),
        };
        super::team::each(shares, |share| {
            let last = share.area;
            for y in last.y0..last.y1 {
                share.light[y * view.w + last.x0..y * view.w + last.x1].fill([0.; 4]);
            }
            let area = Area::none(view.w, view.h);
            let mut brush = Brush { light: &mut share.light, w: view.w, h: view.h, area };
            for row in &share.rows {
                brush.row(row, &now, &view, tables);
            }
            share.area = if brush.area.is_empty() { Area::default() } else { brush.area };
        });
    }

    /// The part of the picture that has light.
    pub fn area(&self) -> Area {
        self.shares.iter().fold(Area::default(), |all, share| all.with(share.area))
    }

    /// Adds the threads' light on line `y` to `out`, which is that line.
    pub fn line(&self, y: usize, out: &mut [Light]) {
        for share in &self.shares {
            let area = share.area;
            if (area.y0..area.y1).contains(&y) {
                let line = &share.light[y * self.w + area.x0..y * self.w + area.x1];
                for (o, l) in out[area.x0..area.x1].iter_mut().zip(line) {
                    for c in 0..4 {
                        o[c] += l[c];
                    }
                }
            }
        }
    }
}

struct Brush<'a> {
    light: &'a mut [Light],
    w: usize,
    h: usize,
    area: Area,
}

impl Brush<'_> {
    #[inline(always)]
    fn point(&mut self, x: f32, y: f32, c: Light) {
        // Off the picture (or not a number): nothing.
        if !(x >= 0. && y >= 0. && x < (self.w - 1) as f32 && y < (self.h - 1) as f32) {
            return;
        }
        let (xi, yi) = (x as usize, y as usize);
        let (fx, fy) = (x - xi as f32, y - yi as f32);
        let at = yi * self.w + xi;
        for (at, v) in [(at, 1. - fy), (at + self.w, fy)] {
            if let Some([a, b]) = self.light.get_mut(at..at + 2) {
                let (wa, wb) = ((1. - fx) * v, fx * v);
                for k in 0..4 {
                    a[k] += c[k] * wa;
                }
                for k in 0..4 {
                    b[k] += c[k] * wb;
                }
            }
        }
    }

    /// Draws a row: its colours, its way to the mark, and past the eye.
    fn row(&mut self, row: &Row, now: &Now, view: &View, tables: &Tables) {
        let dust = row.node.is_some();
        // The rows leave for the mark one after the other.
        let m = smooth(0., 1., (now.morph - 0.35 * row.turn) / 0.65);
        let turned = (1. - smooth(0., 1.2, now.morph)) * 1.3;
        let (ct, st) = (turned.cos(), turned.sin());
        let swirl = m * (1. - m) * 4. * 0.20;
        let breath = 1. + 0.02 * (now.t * 3.).sin();
        let rush = now.pass * now.pass;
        let away = 1. + 7. * rush * (0.75 + 0.5 * row.turn);
        let shown = (1. - now.pass * 1.5).max(0.);
        if shown <= 0. {
            return;
        }
        let green = linear(GREEN);
        let size = view.scale * 132. * (1. + 0.05 * smooth(0., 3., now.t));
        // What one stretch between knots (or one grain) weighs.
        let points =
            if dust { TUNED.1 / (DUST * KNOTS) as f32 * 0.5 } else { TUNED.0 / (KNOTS - 1) as f32 };
        let weight = 0.050 * points * (view.scale / TUNED.2).powi(2) * shown;
        let mut x = [0.; KNOTS];
        let mut y = [0.; KNOTS];
        let mut z = [0.; KNOTS];
        for i in 0..KNOTS {
            x[i] = (row.at[0][i] - view.shift[0]) * view.fit;
            y[i] = (row.at[1][i] - view.shift[1]) * view.fit;
            z[i] = (row.at[2][i] - view.shift[2]) * view.fit;
        }
        if m > 0. {
            let (t4, t3) = (now.t * 4. / TAU, 0.25 - now.t * 3. / TAU);
            for i in 0..KNOTS {
                let (lx, ly, lz) =
                    (row.mark[0][i] * breath, row.mark[1][i] * breath, row.mark[2][i] * breath);
                let (px, py, pz) = (x[i], y[i], z[i]);
                x[i] =
                    px * (1. - m) + (lx * ct + lz * st) * m + swirl * sin_turns(py * 3. / TAU + t4);
                y[i] = py * (1. - m) + ly * m + swirl * sin_turns(px * 3. / TAU + t3);
                z[i] = pz * (1. - m) + (lz * ct - lx * st) * m + swirl * sin_turns(px * 2. / TAU);
            }
        }
        // On the picture, with how far out of focus, and how near.
        let mut near = [0.; KNOTS];
        let mut blur = [0.; KNOTS];
        let focus = view.scale * 1.4 * (1. - 0.92 * m);
        for i in 0..KNOTS {
            let (px, py, pz) = (x[i] * away, y[i] * away, z[i] * away - 2. * rush);
            let k = 3.6 / (3.6 + pz).max(0.25);
            let off = (pz + 0.35).abs();
            blur[i] = off * off.sqrt() * focus;
            x[i] = view.middle.0 + px * size * k;
            y[i] = view.middle.1 - py * size * k;
            near[i] = k.min(2.5);
        }
        // No point is scattered further than this many times its blur.
        let mut b = [(f32::MAX, 0_f32); 2];
        for i in 0..KNOTS {
            let reach = blur[i] * SCATTER + 2.;
            b[0] = (b[0].0.min(x[i] - reach), b[0].1.max(x[i] + reach));
            b[1] = (b[1].0.min(y[i] - reach), b[1].1.max(y[i] + reach));
        }
        let (w, h) = (self.w, self.h);
        self.area = self.area.with(Area {
            x0: (b[0].0.max(0.) as usize).min(w),
            y0: (b[1].0.max(0.) as usize).min(h),
            x1: (b[0].1 as usize + 1).min(w),
            y1: (b[1].1 as usize + 1).min(h),
        });
        let mut colour = [[0.; 4]; KNOTS];
        for (i, out) in colour.iter_mut().enumerate() {
            let tone = tables.silk[((row.hue[i] * 511.) as usize).min(511)];
            let glow = row.wave[i] * 0.9 * row.pole[i];
            let grown = if dust {
                now.born
            } else {
                smooth(0., 0.12, now.born * 1.15 - i as f32 / (KNOTS - 1) as f32)
            };
            // Dust is half as bright, but the wave lights it as much.
            let wave = if dust { glow * 2. } else { glow };
            let lit = |c: usize| tone[c] * row.pole[i] * now.bright + wave * [0.9, 1.05, 1.1][c];
            let mut rgb: [f32; 3] = std::array::from_fn(|c| {
                let first = green[c] * if dust { 2.8 } else { 1.4 };
                (lit(c) * (1. - now.green) + first * now.green) * grown
            });
            if m > 0. {
                let (lx, ly, lz) = (row.mark[0][i], row.mark[1][i], row.mark[2][i]);
                let target: [f32; 3] = if let Some(node) = row.node {
                    let base = if node == 0 { green.map(|c| c * 1.5) } else { [1., 0.95, 0.90] };
                    let side = clamp01((row.ball[1][i] - row.ball[2][i]) * 0.6);
                    base.map(|c| c * (0.55 + 0.45 * side) * 2.)
                } else {
                    let g = 0.30 + 0.42 * (lx / 1.12 + 0.5) + 0.30 * (0.5 - ly / 1.72);
                    let g = clamp01(g + 0.05 * (now.t * 2.).sin());
                    let front = (lz * ct - lx * st) / 0.115;
                    let shade = 0.55 + 0.45 * (front * 0.6 + ly * 0.35 + 0.2).clamp(-1., 1.);
                    tables.mark[(g * 511.) as usize].map(|c| c * shade * 0.95 * row.seen[i])
                };
                rgb = std::array::from_fn(|c| rgb[c] * (1. - m) + target[c] * m);
            }
            let w = weight * near[i] * near[i];
            *out = [rgb[0] * w, rgb[1] * w, rgb[2] * w, 0.];
        }
        let scatter = |n: usize| tables.scatter[(row.id * 797 + n) & 8191];
        if dust {
            for i in 0..KNOTS {
                let (jx, jy) = scatter(i * 3 + 4099);
                self.point(x[i] + jx * blur[i], y[i] + jy * blur[i], colour[i]);
            }
            return;
        }
        for i in 0..KNOTS - 1 {
            let (dx, dy) = (x[i + 1] - x[i], y[i + 1] - y[i]);
            let (a, b) = (colour[i], colour[i + 1]);
            // In focus, a point per pixel is a line; out of focus, always
            // the same points, so they do not flicker.
            let sharp = blur[i] < 0.5;
            let n = if sharp {
                ((dx.abs().max(dy.abs()) * 1.1) as usize + 1).min(view.fine + 3)
            } else {
                view.fine
            };
            let part = 1. / n as f32;
            for j in 0..n {
                let k = (j as f32 + 0.5) * part;
                let c = std::array::from_fn(|c| (a[c] + (b[c] - a[c]) * k) * part);
                let (jx, jy) = scatter(i * FINE + j);
                let off = blur[i] + (blur[i + 1] - blur[i]) * k;
                self.point(x[i] + dx * k + jx * off, y[i] + dy * k + jy * off, c);
            }
        }
    }
}
