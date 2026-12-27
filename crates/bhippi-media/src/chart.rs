//! Charts for answers: one axis each, thin marks, quiet lines, the numbers
//! that matter written beside them. Colours are checked to be told apart by
//! colour-blind readers on this dark ground.

use bhippi_draw::Pic;
use bhippi_draw::pic::Colour;
use bhippi_draw::shape;

use crate::canvas::{self, MUTED, TEXT, bar, even_step, text};

pub const BLUE: Colour = [0x33, 0x8c, 0xed, 255];
pub const ORANGE: Colour = [0xe7, 0x66, 0x24, 255];
pub const AQUA: Colour = [0x00, 0xa8, 0x88, 255];
pub const WARNING: Colour = [0xfb, 0xb3, 0x15, 255];
pub const CRITICAL: Colour = [0xdc, 0x3c, 0x3d, 255];
const HAIR: Colour = [46, 48, 56, 255];
const SMALL: f32 = 12.0;

/// From nothing to much in one hue, dark to light.
pub fn ramp(t: f32) -> Colour {
    const STEPS: [[u8; 3]; 7] = [
        [0x17, 0x18, 0x1c],
        [0x0e, 0x2c, 0x56],
        [0x0f, 0x4a, 0x96],
        [0x25, 0x7d, 0xe0],
        [0x6a, 0xab, 0xf1],
        [0xb6, 0xd5, 0xf8],
        [0xf4, 0xf9, 0xff],
    ];
    let t = t.clamp(0.0, 1.0) * (STEPS.len() - 1) as f32;
    let i = (t as usize).min(STEPS.len() - 2);
    let f = t - i as f32;
    let c = [0, 1, 2].map(|k| {
        (f32::from(STEPS[i][k]) * (1.0 - f) + f32::from(STEPS[i + 1][k]) * f).round() as u8
    });
    [c[0], c[1], c[2], 255]
}

/// From nothing to all by heat: black, violet, red, yellow, white. Every step
/// is lighter than the one before, so it also reads without its hues.
pub fn heat(t: f32) -> Colour {
    const STEPS: [[u8; 3]; 9] = [
        [0, 0, 4],
        [31, 12, 72],
        [85, 15, 109],
        [136, 34, 106],
        [186, 54, 85],
        [227, 89, 51],
        [249, 140, 10],
        [249, 201, 50],
        [252, 255, 164],
    ];
    let t = t.clamp(0.0, 1.0) * (STEPS.len() - 1) as f32;
    let i = (t as usize).min(STEPS.len() - 2);
    let f = t - i as f32;
    let c = [0, 1, 2].map(|k| {
        (f32::from(STEPS[i][k]) * (1.0 - f) + f32::from(STEPS[i + 1][k]) * f).round() as u8
    });
    [c[0], c[1], c[2], 255]
}

/// A picture with the scale of the heat colours under it: the words at its two
/// ends, and what stands at which share of it.
pub fn scaled(p: &Pic, ends: [&str; 2], at: &[(f64, String)]) -> Pic {
    const TALL: usize = 46;
    let mut out = canvas::blank(p.w, p.h + TALL, canvas::GROUND);
    out.lay(p, [0, 0], 1.0, bhippi_draw::pic::Blend::Normal);
    let beside = ends.map(|e| shape::text_width(e, 13.0) + 8.0);
    let room = (beside[0].max(beside[1]) * 2.0) as usize + 16;
    let wide = (p.w / 2).clamp(200, 640).min(p.w.saturating_sub(room)).max(40);
    let (left, top) = (p.w.saturating_sub(wide) / 2, p.h + 4);
    for x in 0..wide {
        let c = heat(x as f32 / (wide - 1) as f32);
        bar(&mut out, (left + x) as i32, top as i32, 1, 12, c);
    }
    let y = top as f32 + 11.0;
    text(&mut out, [left as f32 - beside[0], y], 13.0, ends[0], MUTED);
    text(&mut out, [(left + wide) as f32 + 8.0, y], 13.0, ends[1], MUTED);
    // A number that would run into the one before it is left out.
    let mut free = 0.0;
    for (share, words) in at {
        let x = left as f32 + *share as f32 * wide as f32;
        let own = shape::text_width(words, 13.0);
        let from = (x - own / 2.0).min(p.w as f32 - own - 2.0).max(2.0);
        if from >= free {
            text(&mut out, [from, top as f32 + 29.0], 13.0, words, TEXT);
            free = from + own + 8.0;
        }
    }
    out
}

/// A number as short as it can be read: 0.25, 3, 1200.
pub fn said(v: f64) -> String {
    let places = if v.abs() >= 100.0 {
        0
    } else if v.abs() >= 10.0 {
        1
    } else {
        2
    };
    let s = format!("{v:.places$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { &s };
    if s == "-0" { "0".into() } else { s.to_string() }
}

/// How an axis counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Axis {
    #[default]
    Even,
    /// Hertz in even steps, as overtones lie; 2000 is written 2k.
    Hertz,
    /// Hertz in equal ratios, as the ear hears.
    Octaves,
}

impl Axis {
    fn put(self, v: f64) -> f64 {
        if self == Self::Octaves { v.max(1e-9).ln() } else { v }
    }

    /// The numbers written at an axis so many pixels long, each with at least
    /// `room` pixels of its own.
    fn numbers(self, v: [f64; 2], px: i32, room: f64) -> Vec<(f64, String)> {
        let px = f64::from(px.max(1));
        let within = |x: &f64| {
            *x >= v[0] - 1e-9 * v[0].abs().max(1.0) && *x <= v[1] + 1e-9 * v[1].abs().max(1.0)
        };
        if self == Self::Octaves {
            let each = px / (self.put(v[1]) - self.put(v[0])).max(1e-9);
            let sets: [&[f64]; 4] =
                [&[1.0, 1.5, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0], &[1.0, 2.0, 5.0], &[1.0, 3.0], &[1.0]];
            let least = |s: &[f64]| {
                let ends = s.iter().copied().chain([10.0]).collect::<Vec<_>>();
                ends.windows(2).map(|w| (w[1] / w[0]).ln() * each).fold(f64::MAX, f64::min)
            };
            let set = sets.into_iter().find(|s| least(s) >= room).unwrap_or(&[1.0]);
            let tens = (0..6).map(|k| 10f64.powi(k));
            return tens
                .flat_map(|t| set.iter().map(move |s| s * t))
                .filter(within)
                .map(|x| (x, hertz(x)))
                .collect();
        }
        let step = even_step((v[1] - v[0]) * room / px);
        let first = (v[0] / step - 1e-9).ceil() as i64;
        let places = (-step.log10() - 1e-9).ceil().clamp(0.0, 6.0) as usize;
        let all = (first..).map(|i| i as f64 * step).take_while(|x| *x <= v[1] + step * 1e-6);
        all.map(|x| {
            let words = if self == Self::Hertz {
                hertz(x)
            } else {
                format!("{:.places$}", if x == 0.0 { 0.0 } else { x })
            };
            (x, words)
        })
        .collect()
    }
}

/// `440`, `2k`, `2.5k`.
pub fn hertz(v: f64) -> String {
    if v >= 1000.0 { format!("{}k", said(v / 1000.0)) } else { said(v) }
}

/// A place for a chart on a picture.
#[derive(Debug, Clone, Copy)]
pub struct Plot {
    /// Left, top, width, height of the marks; labels go left of and under it.
    pub at: [i32; 4],
    pub x: [f64; 2],
    pub y: [f64; 2],
    /// How the axis across and the upright one count.
    pub kind: [Axis; 2],
}

/// Space for the labels beside a plot.
pub const BESIDE: i32 = 48;
pub const UNDER: i32 = 22;
pub const ABOVE: i32 = 24;

impl Plot {
    pub fn put(&self, x: f64, y: f64) -> [f32; 2] {
        let [l, t, w, h] = self.at.map(f64::from);
        let share = |k: usize, v: f64, of: [f64; 2]| {
            let [a, b, v] = [of[0], of[1], v].map(|v| self.kind[k].put(v));
            (v - a) / (b - a).max(1e-12)
        };
        [(l + share(0, x, self.x) * w) as f32, (t + h - share(1, y, self.y) * h) as f32]
    }

    /// The title, the quiet lines and the numbers of both axes. `whole` keeps
    /// the numbers under it whole, for frames.
    pub fn frame(&self, p: &mut Pic, title: &str, whole: bool) {
        self.title(p, title);
        self.across(p, whole);
        self.up(p, &self.kind[1].numbers(self.y, self.at[3], 30.0), true);
    }

    pub fn title(&self, p: &mut Pic, words: &str) {
        text(p, [self.at[0] as f32, self.at[1] as f32 - 9.0], 13.5, words, TEXT);
    }

    /// The numbers under it.
    pub fn across(&self, p: &mut Pic, whole: bool) {
        let [_, t, w, h] = self.at;
        for (v, words) in self.kind[0].numbers(self.x, w, 64.0) {
            if whole && v.fract() != 0.0 {
                continue;
            }
            let words = if whole { format!("{v}") } else { words };
            let x = self.put(v, self.y[0])[0].round();
            bar(p, x as i32, t + h, 1, 4, MUTED);
            let wide = shape::text_width(&words, SMALL);
            let at = (x - wide / 2.0).min(p.w as f32 - wide - 2.0);
            text(p, [at, (t + h) as f32 + 16.0], SMALL, &words, MUTED);
        }
    }

    /// Words beside the upright axis, with or without a quiet line for each.
    pub fn up(&self, p: &mut Pic, words: &[(f64, String)], lines: bool) {
        let [l, _, w, _] = self.at;
        for (v, words) in words {
            let y = self.put(self.x[0], *v)[1].round() as i32;
            if lines {
                bar(p, l, y, w, 1, HAIR);
            }
            bar(p, l - 4, y, 4, 1, MUTED);
            let wide = shape::text_width(words, SMALL);
            text(p, [l as f32 - 8.0 - wide, y as f32 + 4.0], SMALL, words, MUTED);
        }
    }

    /// The numbers its upright axis has room for.
    pub fn heights(&self) -> Vec<(f64, String)> {
        self.kind[1].numbers(self.y, self.at[3], 30.0)
    }

    pub fn line(&self, p: &mut Pic, points: &[[f64; 2]], width: f32, c: Colour) {
        let [_, t, _, h] = self.at.map(|v| v as f32);
        let points: Vec<[f32; 2]> = points
            .iter()
            .map(|q| {
                let [x, y] = self.put(q[0], q[1]);
                [x, y.clamp(t, t + h)]
            })
            .collect();
        canvas::line(p, &points, false, width, c);
    }

    /// A bar from the ground up, with a gap to the next one.
    pub fn bar(&self, p: &mut Pic, from: f64, to: f64, y: f64, c: Colour) {
        let (a, b) = (self.put(from, y), self.put(to, self.y[0]));
        let gap = if b[0] - a[0] > 5.0 {
            2.0
        } else if b[0] - a[0] > 2.5 {
            1.0
        } else {
            0.0
        };
        let (x, w) = (a[0].round() as i32, (b[0] - a[0] - gap).round().max(1.0) as i32);
        let y = a[1].round().max(self.at[1] as f32) as i32;
        bar(p, x, y, w, (b[1].round() as i32 - y).max(1), c);
    }

    /// An upright line at a moment, named above the plot's own ground.
    pub fn moment(&self, p: &mut Pic, x: f64, words: &str, c: Colour) {
        let [_, t, _, h] = self.at;
        let at = self.put(x, self.y[0])[0].round() as i32;
        bar(p, at, t, 1, h, c);
        if !words.is_empty() {
            canvas::label(p, [at as f32 + 4.0, t as f32 + 10.0], words, TEXT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scale_stands_under_its_picture() {
        let p = canvas::blank(400, 100, canvas::GROUND);
        let at = [0.0, 0.5, 0.52, 1.0].map(|s| (s, said(s * 8.0)));
        let q = scaled(&p, ["calm", "wild"], &at);
        assert_eq!([q.w, q.h], [400, 146]);
        let row = &q.px[110 * 400..111 * 400];
        let scale: Vec<usize> =
            (0..400).filter(|x| row[*x] == heat(1.0) || row[*x] == heat(0.0)).collect();
        assert_eq!(scale, [100, 299], "from quiet to loud across half of it");
    }

    #[test]
    fn numbers_are_short() {
        assert_eq!(
            [0.25, 3.0, 12.34, 1200.0, -0.001].map(said),
            ["0.25", "3", "12.3", "1200", "0"]
        );
        // The ramp only ever gets lighter.
        let light: Vec<f32> =
            (0..=20).map(|i| crate::field::bright(ramp(i as f32 / 20.0))).collect();
        assert!(light.windows(2).all(|w| w[1] > w[0]), "{light:?}");
        let light: Vec<f32> =
            (0..=20).map(|i| crate::field::bright(heat(i as f32 / 20.0))).collect();
        assert!(light.windows(2).all(|w| w[1] > w[0]), "{light:?}");
    }

    #[test]
    fn axes_count_so_that_they_can_be_read() {
        let words = |k: Axis, v: [f64; 2], px: i32| -> Vec<String> {
            k.numbers(v, px, 30.0).into_iter().map(|n| n.1).collect()
        };
        assert_eq!(words(Axis::Even, [0.0, 1.0], 160), ["0.0", "0.2", "0.4", "0.6", "0.8", "1.0"]);
        // Late in a long film the parts of a second are still told apart.
        assert_eq!(words(Axis::Even, [754.0, 754.3], 100), ["754.0", "754.1", "754.2", "754.3"]);
        assert_eq!(
            words(Axis::Hertz, [0.0, 10_000.0], 170),
            ["0", "2k", "4k", "6k", "8k", "10k"].map(String::from).to_vec()
        );
        assert_eq!(
            words(Axis::Octaves, [20.0, 20_000.0], 400),
            ["20", "50", "100", "200", "500", "1k", "2k", "5k", "10k", "20k"]
        );
        assert_eq!(words(Axis::Octaves, [20.0, 20_000.0], 110), ["100", "1k", "10k"]);
        // Equal ratios are equally far apart.
        let p = Plot {
            at: [0, 0, 300, 100],
            x: [100.0, 800.0],
            y: [0.0, 1.0],
            kind: [Axis::Octaves, Axis::Even],
        };
        assert_eq!(
            [100.0, 200.0, 400.0, 800.0].map(|v| p.put(v, 0.0)[0].round()),
            [0.0, 100.0, 200.0, 300.0]
        );
    }
}
