//! From light to a picture: adds up what the [`Entity`]'s threads drew, lets
//! it bloom, and bends it into the 0–255 a screen shows.

use super::entity::{Area, Entity, Light};
use super::team;

/// How much light makes a pixel bright.
const EXPOSURE: f32 = 1.32;
/// Entries of the tone curve, and the light it ends at.
const STEPS: usize = 4096;
const TOP: f32 = 6.5;

/// A blur level: this many times smaller than the picture, the blur's width
/// there, and how much of it is added.
const LEVELS: [(usize, f32, f32); 4] =
    [(4, 1., 0.20), (8, 2., 0.16), (16, 3., 0.12), (32, 3.4, 0.10)];

struct Level {
    w: usize,
    h: usize,
    /// The taps of its blur, from the middle out.
    taps: Vec<f32>,
    amount: f32,
    light: Vec<Light>,
    spare: Vec<Light>,
}

pub struct Glow {
    pub w: usize,
    pub h: usize,
    scale: f32,
    light: Vec<Light>,
    levels: Vec<Level>,
    /// The part of `light` that has any.
    area: Area,
    curve: Vec<u8>,
}

fn add(to: &mut Light, from: &Light, k: f32) {
    for c in 0..4 {
        to[c] += from[c] * k;
    }
}

impl Level {
    /// Small enough for one thread to do at once.
    fn blur(&mut self) {
        let Self { w, h, taps, light, spare, .. } = self;
        let (w, h) = (*w, *h);
        for (line, out) in light.chunks_exact(w).zip(spare.chunks_exact_mut(w)) {
            for (x, o) in out.iter_mut().enumerate() {
                *o = line[x].map(|v| v * taps[0]);
                for (k, &tap) in taps.iter().enumerate().skip(1) {
                    add(o, &line[x.saturating_sub(k)], tap);
                    add(o, &line[(x + k).min(w - 1)], tap);
                }
            }
        }
        for (y, out) in light.chunks_exact_mut(w).enumerate() {
            let from = |y: usize| &spare[y * w..(y + 1) * w];
            out.iter_mut().zip(from(y)).for_each(|(o, a)| *o = a.map(|v| v * taps[0]));
            for (k, &tap) in taps.iter().enumerate().skip(1) {
                let (above, below) = (from(y.saturating_sub(k)), from((y + k).min(h - 1)));
                for ((o, a), b) in out.iter_mut().zip(above).zip(below) {
                    add(o, a, tap);
                    add(o, b, tap);
                }
            }
        }
    }
}

/// Where the middle of pixel `at` lies in a picture `times` smaller and
/// `size` big: the pixel before it, the one after, and how far between.
fn between(at: usize, times: usize, size: usize) -> (usize, usize, f32) {
    let v = ((at as f32 + 0.5) / times as f32 - 0.5).max(0.);
    let i = (v as usize).min(size - 1);
    (i, (i + 1).min(size - 1), (v - i as f32).min(1.))
}

/// Line `y` of `small`, `times` bigger, handed to `put` pixel by pixel.
fn enlarged(small: &Level, times: usize, y: usize, wide: usize, mut put: impl FnMut(usize, Light)) {
    let (top, foot, v) = between(y, times, small.h);
    let (top, foot) = (&small.light[top * small.w..], &small.light[foot * small.w..]);
    let column =
        |i: usize| -> Light { std::array::from_fn(|c| top[i][c] + (foot[i][c] - top[i][c]) * v) };
    let mut held = (usize::MAX, [0.; 4], [0.; 4]);
    for x in 0..wide {
        let (left, right, u) = between(x, times, small.w);
        if held.0 != left {
            held = (left, column(left), column(right));
        }
        put(x, std::array::from_fn(|c| held.1[c] + (held.2[c] - held.1[c]) * u));
    }
}

impl Glow {
    pub fn new(w: usize, h: usize, scale: f32) -> Self {
        let levels = LEVELS.map(|(times, wide, amount)| {
            let (w, h) = (w.div_ceil(times), h.div_ceil(times));
            let wide = wide * scale;
            let mut taps: Vec<f32> = (0..=(wide * 2.6).ceil() as usize)
                .map(|i| (-0.5 * (i as f32 / wide).powi(2)).exp())
                .collect();
            let sum = taps[0] + 2. * taps[1..].iter().sum::<f32>();
            taps.iter_mut().for_each(|t| *t /= sum);
            let none = vec![[0.; 4]; w * h];
            Level { w, h, taps, amount, light: none.clone(), spare: none }
        });
        let curve = (0..STEPS)
            .map(|i| {
                // By the root of the light: the dark end needs the detail.
                let light = (i as f32 / (STEPS - 1) as f32).powi(2) * TOP;
                ((1. - (-light).exp()).powf(1. / 2.2) * 255.).round() as u8
            })
            .collect();
        Self {
            w,
            h,
            scale,
            light: vec![[0.; 4]; w * h],
            levels: levels.into(),
            area: Area::default(),
            curve,
        }
    }

    /// Gathers what `entity` drew and lets it bloom, with the first `spark`
    /// (0 to 1) in its middle. [`Self::line`] then shows it.
    pub fn gather(&mut self, entity: &Entity, spark: f32) {
        let Self { w, h, scale, light, levels, area, .. } = self;
        let (w, h) = (*w, *h);
        let (cx, cy) = (w as f32 / 2., h as f32 * 0.385);
        let k = *scale / 1.5;
        let around = |r: f32| Area {
            x0: (cx - r * k).max(0.) as usize,
            y0: (cy - r * k).max(0.) as usize,
            x1: ((cx + r * k) as usize + 1).min(w),
            y1: ((cy + r * k) as usize + 1).min(h),
        };
        let sparks = if spark > 0. { around(180.) } else { Area::default() };
        let now = entity.area().with(sparks);
        // What the last frame lit is wiped, and nothing else is touched.
        let touched = now.with(std::mem::replace(area, now));
        let (first, rest) = levels.split_at_mut(1);
        let quarter = &mut first[0];
        let qw = quarter.w;
        quarter.light.fill([0.; 4]);
        // Four lines of light and the line of the first level they make.
        let mut bands: Vec<_> = light
            .chunks_mut(w * 4)
            .zip(quarter.light.chunks_exact_mut(qw))
            .enumerate()
            .filter(|(i, _)| i * 4 < touched.y1 && i * 4 + 4 > touched.y0)
            .collect();
        team::each(&mut bands, |(i, (lines, small))| {
            for (row, line) in lines.chunks_exact_mut(w).enumerate() {
                let y = *i * 4 + row;
                line[touched.x0..touched.x1].fill([0.; 4]);
                entity.line(y, line);
                if (sparks.y0..sparks.y1).contains(&y) {
                    let dy = y as f32 - cy;
                    for (x, o) in line.iter_mut().enumerate().take(sparks.x1).skip(sparks.x0) {
                        let r = dy.hypot(x as f32 - cx) / k;
                        let heat = (-(r / 5.).powi(2)).exp() * 6. + (-r / 26.).exp() * 0.8;
                        add(o, &[0.35, 1., 0.55, 0.], heat * spark);
                    }
                }
                let from = touched.x0 / 4;
                for (o, group) in small.iter_mut().zip(line.chunks(4)).skip(from) {
                    group.iter().for_each(|px| add(o, px, 1. / 16.));
                }
            }
        });
        // Smaller and smaller …
        let mut up = &*quarter;
        for level in rest.iter_mut() {
            let wide = level.w;
            for (y, out) in level.light.chunks_exact_mut(wide).enumerate() {
                out.fill([0.; 4]);
                for row in 0..2 {
                    let line = &up.light[(y * 2 + row).min(up.h - 1) * up.w..][..up.w];
                    for (o, group) in out.iter_mut().zip(line.chunks(2)) {
                        group.iter().for_each(|px| add(o, px, 0.25));
                    }
                }
            }
            up = level;
        }
        // … blurred, and back up onto each other.
        levels.iter_mut().for_each(Level::blur);
        for i in (0..levels.len()).rev() {
            let (upper, lower) = levels.split_at_mut(i + 1);
            let level = &mut upper[i];
            let (wide, amount) = (level.w, level.amount);
            for (y, out) in level.light.chunks_exact_mut(wide).enumerate() {
                out.iter_mut().for_each(|px| *px = px.map(|v| v * amount));
                if let Some(small) = lower.first() {
                    enlarged(small, 2, y, wide, |x, v| add(&mut out[x], &v, 1.));
                }
            }
        }
    }

    /// Line `y` as a screen shows it: blue, green, red and the brightest of
    /// them, handed to `put` pixel by pixel.
    pub fn line(&self, y: usize, mut put: impl FnMut(usize, [u8; 4])) {
        let reach = (STEPS - 1) as f32 / TOP.sqrt();
        let lit = (self.area.y0..self.area.y1).contains(&y);
        let across = if lit { self.area.x0..self.area.x1 } else { 0..0 };
        let line = &self.light[y * self.w..(y + 1) * self.w];
        enlarged(&self.levels[0], 4, y, self.w, |x, mut v| {
            if across.contains(&x) {
                add(&mut v, &line[x], 1.);
            }
            let at = v.map(|v| (v * EXPOSURE).max(0.).sqrt() * reach);
            let at = at.map(|v| v.min((STEPS - 1) as f32) as usize);
            let [r, g, b] = [self.curve[at[0]], self.curve[at[1]], self.curve[at[2]]];
            put(x, [b, g, r, r.max(g).max(b)]);
        });
    }

    /// The whole picture, for enlarging it.
    pub fn develop(&self, picture: &mut [u8]) {
        team::lines(picture, self.w * 4, |y, out| {
            let out = out.as_chunks_mut::<4>().0;
            self.line(y, |x, px| out[x] = px);
        });
    }
}
