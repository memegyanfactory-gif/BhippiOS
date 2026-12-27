//! The picture of a sound's frequencies over time. Every moment is looked at
//! with a short, a middle and a long window, and the three are averaged in
//! dB: a knock stays as short as it was and a single tone stays a thin line,
//! where one window alone smears one of the two.

use crate::hear::{Fft, window};

/// What is kept sharpest: both, moments, or single tones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sharp {
    #[default]
    Both,
    Time,
    Tones,
}

/// The quietest level there is in a picture, in dB under a full tone.
pub const QUIET: f32 = -140.0;

/// Levels in dB under a full tone (dBFS): column by column, each from the
/// lowest row up, for the left and the right side.
#[derive(Debug, Clone, Default)]
pub struct Shades {
    pub w: usize,
    pub h: usize,
    pub v: [Vec<f32>; 2],
}

impl Shades {
    /// Both sides as one: their mean power.
    pub fn both(&self) -> Vec<f32> {
        let one = |(a, b): (&f32, &f32)| {
            let of = |v: f32| 10f32.powf(v / 10.0);
            if a == b { *a } else { 10.0 * (0.5 * (of(*a) + of(*b))).max(1e-14).log10() }
        };
        self.v[0].iter().zip(&self.v[1]).map(one).collect()
    }
}

/// The rows of a picture between two frequencies: in equal ratios, as the ear
/// hears, or in equal steps, as harmonics lie.
pub fn rows(low: f64, high: f64, h: usize, ratio: bool) -> Vec<[f64; 2]> {
    let at = |i: usize| {
        let t = i as f64 / h as f64;
        if ratio { low * (high / low).powf(t) } else { low + (high - low) * t }
    };
    (0..h).map(|i| [at(i), at(i + 1)]).collect()
}

struct Size {
    fft: Fft,
    shape: Vec<f32>,
    /// For each row its first and last bin, or one bin and the part of the next.
    map: Vec<(usize, usize, f32)>,
    sum: [Vec<f32>; 2],
}

/// Makes [`Shades`] of samples as they come.
pub struct Shader {
    many: f64,
    out: Shades,
    sizes: Vec<Size>,
    /// Looks in one column.
    per: usize,
    next: usize,
    kept: [Vec<f32>; 2],
    /// Which sample the first kept one is.
    first: i64,
    longest: usize,
}

impl Shader {
    pub fn new(rate: f64, seconds: f64, w: usize, rows: &[[f64; 2]], sharp: Sharp) -> Self {
        let many = (seconds * rate).max(1.0);
        // How long each column lasts, and how often it has to be looked at.
        let column = seconds / w as f64;
        let per = (column / 0.04).ceil().clamp(1.0, 100.0) as usize;
        let short = (seconds / 90.0).clamp(0.003, 0.011);
        let long = (seconds / 8.0).clamp(0.02, 0.18);
        let middle = (short * long).sqrt();
        let spans = match sharp {
            Sharp::Time => vec![short],
            Sharp::Tones => vec![long],
            Sharp::Both if per > 3 => vec![0.043],
            Sharp::Both => vec![short, middle, long],
        };
        let mut sizes: Vec<Size> = Vec::new();
        for span in spans {
            let n = ((span * rate) as usize).max(48).next_power_of_two().min(1 << 15);
            if sizes.iter().any(|s| s.shape.len() == n) {
                continue;
            }
            let each = rate / n as f64;
            let map = rows
                .iter()
                .map(|r| {
                    let (a, b) = ((r[0] / each).ceil(), (r[1] / each).floor());
                    let last = (n / 2) as f64;
                    if b >= a && b <= last {
                        (a as usize, b as usize, 0.0)
                    } else {
                        let at = ((r[0] + r[1]) / 2.0 / each).min(last - 1.001);
                        (at as usize, 0, at.fract() as f32)
                    }
                })
                .collect();
            let sum = [vec![0.0; rows.len()], vec![0.0; rows.len()]];
            sizes.push(Size { fft: Fft::new(n), shape: window(n), map, sum });
        }
        let longest = sizes.iter().map(|s| s.shape.len()).max().unwrap_or(64);
        let room = || Vec::with_capacity(w * rows.len());
        Self {
            many,
            out: Shades { w, h: rows.len(), v: [room(), room()] },
            sizes,
            per,
            next: 0,
            kept: [vec![0.0; longest / 2], vec![0.0; longest / 2]],
            first: -(longest as i64 / 2),
            longest,
        }
    }

    pub fn hear(&mut self, left: f32, right: f32) {
        self.kept[0].push(left);
        self.kept[1].push(right);
        if self.kept[0].len() > 1 << 17 {
            self.look(false);
        }
    }

    fn look(&mut self, last: bool) {
        let all = self.out.w * self.per;
        let end = self.first + self.kept[0].len() as i64;
        let mut two = [Vec::new(), Vec::new()];
        let at = |look: usize| ((look as f64 + 0.5) * self.many / all as f64) as i64;
        while self.next < all && (last || at(self.next) + self.longest as i64 / 2 < end) {
            let middle = at(self.next);
            for s in &mut self.sizes {
                let n = s.shape.len();
                let from = (middle - n as i64 / 2 - self.first).max(0) as usize;
                let part = |k: usize| self.kept[k].get(from..from + n);
                let (Some(a), Some(b)) = (part(0), part(1)) else { continue };
                s.fft.powers(a, b, &s.shape, &mut two);
                for (sum, power) in s.sum.iter_mut().zip(&two) {
                    for (o, (a, b, t)) in sum.iter_mut().zip(&s.map) {
                        *o += if *b == 0 {
                            // Between two bins, by the height of the wave.
                            let v = power[*a].sqrt() * (1.0 - t) + power[a + 1].sqrt() * t;
                            v * v
                        } else {
                            power[*a..=*b].iter().copied().fold(0.0, f32::max)
                        };
                    }
                }
            }
            self.next += 1;
            if self.next.is_multiple_of(self.per) {
                for (k, out) in self.out.v.iter_mut().enumerate() {
                    for r in 0..self.out.h {
                        let one = |s: &Size| {
                            10.0 * (2.0 * s.sum[k][r] / self.per as f32).max(1e-14).log10()
                        };
                        let mean = self.sizes.iter().map(one).sum::<f32>();
                        out.push(mean / self.sizes.len() as f32);
                    }
                }
                self.sizes.iter_mut().for_each(|s| s.sum.iter_mut().for_each(|v| v.fill(0.0)));
            }
        }
        let keep =
            (at(self.next.min(all - 1)) - self.longest as i64 / 2 - self.first).max(0) as usize;
        for k in &mut self.kept {
            k.drain(..keep.min(k.len()));
        }
        self.first += keep as i64;
    }

    pub fn finish(mut self) -> Shades {
        for k in &mut self.kept {
            k.resize(k.len() + self.longest, 0.0);
        }
        self.look(true);
        // A file that ends early leaves the rest silent.
        let all = self.out.w * self.out.h;
        self.out.v.iter_mut().for_each(|v| v.resize(all, QUIET));
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    fn made(
        seconds: f64,
        w: usize,
        rows: &[[f64; 2]],
        sharp: Sharp,
        f: impl Fn(f64) -> [f64; 2],
    ) -> Shades {
        let mut s = Shader::new(48000.0, seconds, w, rows, sharp);
        for i in 0..(seconds * 48000.0) as usize {
            let [l, r] = f(i as f64 / 48000.0);
            s.hear(l as f32, r as f32);
        }
        s.finish()
    }

    #[test]
    fn a_tone_and_a_knock_are_where_they_should_be() {
        // 3 kHz at -20 dB on the left; on the right a knock at 0.7 s.
        let rows = rows(0.0, 8000.0, 160, false);
        let tone = |t: f64| 0.1 * (TAU * 3000.0 * t).sin();
        let knock = |t: f64| if (0.7..0.7005).contains(&t) { 0.8 } else { 0.0 };
        let s = made(1.0, 500, &rows, Sharp::Both, |t| [tone(t), knock(t)]);
        assert_eq!((s.v[0].len(), s.v[1].len()), (500 * 160, 500 * 160));
        let column = |k: usize, c: usize| &s.v[k][c * 160..(c + 1) * 160];
        let left = column(0, 250);
        let top = (0..160).max_by(|a, b| left[*a].total_cmp(&left[*b])).unwrap();
        assert!((59..=60).contains(&top), "3000 Hz lies between rows 59 and 60: {top}");
        assert!((left[top] + 20.0).abs() < 1.5, "at its own level: {}", left[top]);
        // Thin: 200 Hz beside it there is little left.
        assert!(left[top + 5] < -55.0, "{}", left[top + 5]);
        let loud = |c: usize| column(1, c).iter().map(|v| 10f32.powf(v / 10.0)).sum::<f32>();
        let at = (0..500).max_by(|a, b| loud(*a).total_cmp(&loud(*b))).unwrap();
        assert!((at as f64 / 500.0 - 0.7).abs() < 0.004, "{at}");
        // Short: 20 ms beside it it is much quieter.
        assert!(loud(at + 10) < loud(at) * 0.02, "{} {}", loud(at + 10), loud(at));
        // One side alone does not show on the other.
        let most = column(1, 100).iter().copied().fold(f32::MIN, f32::max);
        assert!(most < -130.0, "{most}");
    }

    #[test]
    fn long_sounds_fill_every_column() {
        let rows = rows(30.0, 16000.0, 40, true);
        let s = made(70.0, 100, &rows, Sharp::Both, |t| {
            [if t < 35.0 { (TAU * 440.0 * t).sin() } else { 0.0 }; 2]
        });
        let both = s.both();
        let most = |c: usize| both[c * 40..(c + 1) * 40].iter().copied().fold(f32::MIN, f32::max);
        assert!((most(10)).abs() < 1.5 && (most(48)).abs() < 1.5, "{} {}", most(10), most(48));
        assert!(most(52) < -130.0 && most(99) < -130.0);
    }
}
