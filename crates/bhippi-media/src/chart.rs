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
        [0x17, 0x18, 0x1c], [0x0e, 0x2c, 0x56], [0x0f, 0x4a, 0x96], [0x25, 0x7d, 0xe0], [0x6a, 0xab, 0xf1],
        [0xb6, 0xd5, 0xf8], [0xf4, 0xf9, 0xff],
    ];
    let t = t.clamp(0.0, 1.0) * (STEPS.len() - 1) as f32;
    let i = (t as usize).min(STEPS.len() - 2);
    let f = t - i as f32;
    let c = [0, 1, 2].map(|k| (f32::from(STEPS[i][k]) * (1.0 - f) + f32::from(STEPS[i + 1][k]) * f).round() as u8);
    [c[0], c[1], c[2], 255]
}

/// A number as short as it can be read: 0.25, 3, 1200.
pub fn said(v: f64) -> String {
    let places = if v.abs() >= 100.0 { 0 } else if v.abs() >= 10.0 { 1 } else { 2 };
    let s = format!("{v:.places$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { &s };
    if s == "-0" { "0".into() } else { s.to_string() }
}

/// A place for a chart on a picture.
#[derive(Debug, Clone, Copy)]
pub struct Plot {
    /// Left, top, width, height of the marks; labels go left of and under it.
    pub at: [i32; 4],
    pub x: [f64; 2],
    pub y: [f64; 2],
    /// The upright axis counts in equal ratios, as the ear does.
    pub ratio: bool,
}

/// Space for the labels beside a plot.
pub const BESIDE: i32 = 48;
pub const UNDER: i32 = 22;
pub const ABOVE: i32 = 24;

impl Plot {
    pub fn put(&self, x: f64, y: f64) -> [f32; 2] {
        let [l, t, w, h] = self.at.map(f64::from);
        let s = |v: f64| if self.ratio { v.max(1e-9).ln() } else { v };
        let (lo, hi) = (s(self.y[0]), s(self.y[1]));
        [
            (l + (x - self.x[0]) / (self.x[1] - self.x[0]).max(1e-12) * w) as f32,
            (t + h - (s(y) - lo) / (hi - lo).max(1e-12) * h) as f32,
        ]
    }

    fn step(v: [f64; 2], px: i32, room: f64) -> f64 {
        let least = (v[1] - v[0]) * room / f64::from(px.max(1));
        even_step(least)
    }

    /// The title, the quiet lines and the numbers of both axes. `whole` keeps
    /// the numbers under it whole, for frames.
    pub fn frame(&self, p: &mut Pic, title: &str, whole: bool, marks: Option<&[f64]>) {
        let [l, t, w, h] = self.at;
        text(p, [l as f32, t as f32 - 9.0], 13.5, title, TEXT);
        let across = Self::step(self.x, w, 64.0).max(if whole { 1.0 } else { 0.0 });
        let mut v = (self.x[0] / across).ceil() * across;
        while v <= self.x[1] + 1e-9 {
            let x = self.put(v, self.y[0])[0].round();
            bar(p, x as i32, t + h, 1, 4, MUTED);
            let words = said(v);
            let wide = shape::text_width(&words, SMALL);
            let at = (x - wide / 2.0).min(p.w as f32 - wide - 2.0);
            text(p, [at, (t + h) as f32 + 16.0], SMALL, &words, MUTED);
            v += across;
        }
        let up = Self::step(self.y, h, 30.0);
        let own: Vec<f64> = match marks {
            Some(m) => m.to_vec(),
            None => {
                let first = (self.y[0] / up).ceil() as i64;
                (first..).map(|i| i as f64 * up).take_while(|v| *v <= self.y[1] + 1e-9).collect()
            }
        };
        for v in own.into_iter().filter(|v| (self.y[0] - 1e-9..=self.y[1] + 1e-9).contains(v)) {
            let y = self.put(self.x[0], v)[1].round() as i32;
            if marks.is_none() {
                bar(p, l, y, w, 1, HAIR);
            }
            bar(p, l - 4, y, 4, 1, MUTED);
            let words = if v >= 1000.0 && self.ratio { format!("{}k", said(v / 1000.0)) } else { said(v) };
            let wide = shape::text_width(&words, SMALL);
            text(p, [l as f32 - 8.0 - wide, y as f32 + 4.0], SMALL, &words, MUTED);
        }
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
        let gap = if b[0] - a[0] > 5.0 { 2.0 } else if b[0] - a[0] > 2.5 { 1.0 } else { 0.0 };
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
    fn numbers_are_short() {
        assert_eq!([0.25, 3.0, 12.34, 1200.0, -0.001].map(said), ["0.25", "3", "12.3", "1200", "0"]);
        // The ramp only ever gets lighter.
        let light: Vec<f32> = (0..=20).map(|i| crate::field::bright(ramp(i as f32 / 20.0))).collect();
        assert!(light.windows(2).all(|w| w[1] > w[0]), "{light:?}");
    }
}
