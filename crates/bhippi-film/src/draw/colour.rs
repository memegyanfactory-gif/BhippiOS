//! What is done to colours alone: light, contrast, colour, warmth, tint and
//! the looks. All of it together is one sum, so a picture takes the same time
//! however much is done to it.

use bhippi_video::seen::Change;

use super::pixel::{byte, colours};
use crate::team;
use crate::wide::wide;

/// Everything of a change that looks at one colour by itself.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Grade {
    pub light: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub warmth: f32,
    pub tint: f32,
    /// The number of a look, 0 for none, and how much of it.
    pub look: u32,
    pub much: f32,
}

/// The looks in the order of their numbers, from 1.
pub const LOOKS: [&str; 6] = ["ember", "moonlit", "faded", "mono", "teal", "clear"];

/// How bright each colour is to the eye.
const BRIGHT: [f32; 3] = [0.3, 0.59, 0.11];

impl Grade {
    pub fn of(c: &Change) -> Self {
        let [light, contrast, saturation, warmth, tint] = c.colours().map(|v| v as f32);
        let look = c.look.as_ref().and_then(|(id, much)| {
            Some((LOOKS.iter().position(|l| **l == **id)? as u32 + 1, *much as f32))
        });
        let (look, much) = look.unwrap_or_default();
        Self { light, contrast, saturation, warmth, tint, look, much }
    }

    pub fn is_nothing(&self) -> bool {
        *self == Self::default()
    }

    /// Another number for everything that looks different.
    pub fn mark(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let nums = [self.light, self.contrast, self.saturation, self.warmth, self.tint, self.much];
        let mut h = DefaultHasher::new();
        nums.map(|n| (n * 200.0).round() as i32).hash(&mut h);
        self.look.hash(&mut h);
        h.finish()
    }

    /// Changes a picture. `clear`: something shines through it. `much`: how
    /// much of the change.
    pub fn on(&self, bgra: &mut [u8], clear: bool, much: f64) {
        let (much, sum) = (much.clamp(0.0, 1.0) as f32, Sum::of(self));
        // Each pixel by itself: where a row begins does not matter.
        team::rows(bgra, 4, |_, some| {
            if clear {
                through::<true>(&sum, some, much);
            } else {
                through::<false>(&sum, some, much);
            }
        });
    }
}

/// What a grade does to a colour `c` whose brightness is `l`. First `c`
/// becomes `from · c + more`. Then, with `t` from the brightness,
/// `c · (c0 + c1·t) + l · l0 + (one + one1·t)`. The card does the same sum.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sum {
    /// For red, for green, for blue; the last of each is `more`.
    pub from: [[f32; 4]; 3],
    pub c0: [f32; 3],
    /// Where `t` begins and ends: a soft step between them. When they are
    /// the same it is the square of the dark, `(1 − l)²`.
    pub low: f32,
    pub c1: [f32; 3],
    pub high: f32,
    pub l0: [f32; 3],
    pub pad0: f32,
    pub one: [f32; 3],
    pub pad1: f32,
    pub one1: [f32; 3],
    pub pad2: f32,
}

impl Sum {
    pub fn of(g: &Grade) -> Self {
        let k = g.light.exp2() * (1.0 + g.contrast);
        let more = 0.42 - 0.42 * (1.0 + g.contrast);
        let warm = [1.0 + 0.24 * g.warmth, 1.0 + 0.025 * g.warmth, 1.0 - 0.24 * g.warmth];
        let pink = [1.0 + 0.10 * g.tint, 1.0 - 0.10 * g.tint, 1.0 + 0.10 * g.tint];
        let own = 1.0 + g.saturation;
        let from = [0, 1, 2].map(|i| {
            let all = warm[i] * pink[i];
            // Its own part, and the part of the brightness.
            let c = |j: usize| if i == j { own } else { 0.0 } + (1.0 - own) * BRIGHT[j];
            [c(0) * k * all, c(1) * k * all, c(2) * k * all, more * all]
        });
        let look = Look::number(g.look);
        let much = if g.look == 0 { 0.0 } else { g.much };
        let mix = |v: [f32; 3]| v.map(|v| v * much);
        Self {
            from,
            c0: look.c0.map(|v| 1.0 - much + v * much),
            c1: mix(look.c1),
            l0: mix(look.l0),
            one: mix(look.one),
            one1: mix(look.one1),
            low: look.step[0],
            high: look.step[1],
            pad0: 0.0,
            pad1: 0.0,
            pad2: 0.0,
        }
    }
}

/// The numbers of a look, as [`Sum`] takes them.
#[derive(Default)]
struct Look {
    c0: [f32; 3],
    c1: [f32; 3],
    l0: [f32; 3],
    one: [f32; 3],
    one1: [f32; 3],
    step: [f32; 2],
}

impl Look {
    fn number(n: u32) -> Self {
        let each = |f: &dyn Fn(usize) -> f32| [f(0), f(1), f(2)];
        match n {
            // Ember: warm light, the dark is lifted into red.
            1 => {
                let k = [1.13, 0.97, 0.80];
                Self {
                    c0: k,
                    c1: each(&|i| -0.22 * k[i]),
                    l0: [0.03, 0.005, -0.01],
                    one1: [0.022, 0.0066, 0.0154],
                    ..Self::default()
                }
            }
            // Moonlit: less colour, and that is blue.
            2 => {
                let (k, more) = ([0.74, 0.92, 1.22], [-0.005, 0.004, 0.032]);
                Self {
                    c0: each(&|i| 0.62 * k[i]),
                    l0: each(&|i| 0.38 * k[i] - more[i]),
                    one: more,
                    ..Self::default()
                }
            }
            // Faded: no real black left.
            3 => Self {
                c0: [0.546; 3],
                l0: each(&|i| 0.234 + [0.03, 0.018, -0.01][i]),
                one: [0.105, 0.095, 0.100],
                ..Self::default()
            },
            // Mono.
            4 => Self { one1: [1.0, 0.985, 0.965], step: [0.02, 0.92], ..Self::default() },
            // Teal and dusk: teal in the dark, orange in the light.
            5 => {
                let (dark, bright) = ([0.70, 1.03, 1.12], [1.17, 0.99, 0.78]);
                Self {
                    c0: each(&|i| 1.08 * dark[i]),
                    c1: each(&|i| 1.08 * (bright[i] - dark[i])),
                    l0: [-0.08; 3],
                    step: [0.18, 0.62],
                    ..Self::default()
                }
            }
            // Clear day.
            6 => Self { c0: [1.342; 3], l0: [-0.242; 3], one: [0.012; 3], ..Self::default() },
            _ => Self { c0: [1.0; 3], ..Self::default() },
        }
    }
}

wide! {
/// Where something shines through, the colours are taken as they are without
/// that.
fn through<const CLEAR: bool>(sum: &Sum, bgra: &mut [u8], much: f32) {
    // Each number by itself: so the loop does eight pixels at once.
    let Sum { from: [fr, fg, fb], c0, c1, l0, one, one1, low, high, .. } = *sum;
    let far = high - low;
    let (soft, per) = if far > 0.0 { (1.0, 1.0 / far) } else { (0.0, 0.0) };
    for pixel in bgra.as_chunks_mut::<4>().0 {
        let p = u32::from_le_bytes(*pixel);
        let (r, g, b) = (byte(p >> 16), byte(p >> 8), byte(p));
        let a = byte(p >> 24);
        let (k, to) = if CLEAR { (1.0 / a.max(1.0), a) } else { (1.0 / 255.0, 255.0) };
        let mix = |f: [f32; 4]| ((f[0] * r + f[1] * g + f[2] * b) * k + f[3]).max(0.0);
        let (x, y, z) = (mix(fr), mix(fg), mix(fb));
        let l = x * BRIGHT[0] + y * BRIGHT[1] + z * BRIGHT[2];
        let s = ((l - low) * per).clamp(0.0, 1.0);
        let t = soft * (s * s * (3.0 - 2.0 * s)) + (1.0 - soft) * ((1.0 - l) * (1.0 - l));
        let new = |i: usize, c: f32, was: f32| {
            let v = c * (c0[i] + c1[i] * t) + l * l0[i] + one[i] + one1[i] * t;
            was + ((v * to).max(0.0).min(to) - was) * much
        };
        *pixel = colours(new(2, z, b), new(1, y, g), new(0, x, r), p);
    }
}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn soft(from: f32, to: f32, v: f32) -> f32 {
        let t = ((v - from) / (to - from)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    /// The looks as they were found by eye on the page (`docs/video`).
    fn look(number: u32, c: [f32; 3]) -> [f32; 3] {
        let l = c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11;
        let each = |f: &dyn Fn(usize) -> f32| [f(0), f(1), f(2)];
        let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
        match number {
            0 => c,
            1 => {
                let t = 0.22 * (1.0 - l) * (1.0 - l);
                let (k, dark) = ([1.13, 0.97, 0.80], [0.10, 0.03, 0.07]);
                each(&|i| mix(c[i] * k[i], dark[i], t) + [0.03, 0.005, -0.01][i] * l)
            }
            2 => {
                let (k, more) = ([0.74, 0.92, 1.22], [-0.005, 0.004, 0.032]);
                each(&|i| mix(l, c[i], 0.62) * k[i] + more[i] * (1.0 - l))
            }
            3 => {
                let (low, more) = ([0.105, 0.095, 0.100], [0.03, 0.018, -0.01]);
                each(&|i| mix(l, c[i], 0.70) * 0.78 + low[i] + more[i] * l)
            }
            4 => [1.0, 0.985, 0.965].map(|k| soft(0.02, 0.92, l) * k),
            5 => {
                let (dark, bright) = ([0.70, 1.03, 1.12], [1.17, 0.99, 0.78]);
                let t = soft(0.18, 0.62, l);
                each(&|i| mix(l, mix(c[i] * dark[i], c[i] * bright[i], t), 1.08))
            }
            _ => each(&|i| mix(l, c[i], 1.22) * 1.10 + 0.012),
        }
    }

    /// One step after the other, as the page does it.
    fn slowly(g: &Grade, c: [f32; 3]) -> [f32; 3] {
        let k = g.light.exp2();
        let c = c.map(|v| (v * k - 0.42) * (1.0 + g.contrast) + 0.42);
        let l = c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11;
        let c = c.map(|v| l + (v - l) * (1.0 + g.saturation));
        let (w, t) = (g.warmth, g.tint);
        let c = [
            c[0] * (1.0 + 0.24 * w) * (1.0 + 0.10 * t),
            c[1] * (1.0 + 0.025 * w) * (1.0 - 0.10 * t),
            c[2] * (1.0 - 0.24 * w) * (1.0 + 0.10 * t),
        ];
        let c = c.map(|v| v.max(0.0));
        let to = look(g.look, c);
        [0, 1, 2].map(|i| c[i] + (to[i] - c[i]) * g.much)
    }

    fn grades() -> Vec<Grade> {
        let g = Grade::default();
        let mut all = vec![
            g,
            Grade { light: 0.6, ..g },
            Grade { light: -1.0, contrast: 0.4, ..g },
            Grade { contrast: -0.6, saturation: -1.0, ..g },
            Grade { saturation: 0.7, warmth: 0.5, tint: -0.4, ..g },
        ];
        all.extend((1..=6).map(|look| Grade { look, much: 0.8, ..g }));
        all.extend((1..=6).map(|look| Grade { look, much: 1.0, light: 0.3, warmth: -0.4, ..g }));
        all
    }

    fn colours() -> Vec<[u8; 3]> {
        let steps = [0u8, 1, 20, 64, 107, 128, 200, 233, 254, 255];
        let one = |i: usize| [i / 100, i / 10 % 10, i % 10].map(|i| steps[i]);
        (0..1000).map(one).collect()
    }

    #[test]
    fn one_sum_is_all_the_steps() {
        for g in grades() {
            let mut picture: Vec<u8> =
                colours().iter().flat_map(|c| [c[2], c[1], c[0], 255]).collect();
            g.on(&mut picture, false, 1.0);
            for (c, got) in colours().iter().zip(picture.as_chunks::<4>().0) {
                let want = slowly(&g, c.map(|v| f32::from(v) / 255.0));
                let want = want.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
                let off = [2, 1, 0].iter().zip(want).map(|(i, w)| got[*i].abs_diff(w)).max();
                assert!(off <= Some(1), "{g:?} {c:?}: {got:?}, not {want:?}");
                assert_eq!(got[3], 255);
            }
        }
    }

    #[test]
    fn half_of_it_and_what_shines_through() {
        let g = Grade { light: 1.0, ..Grade::default() };
        let mut p = [60, 80, 100, 255, 0, 0, 0, 0, 30, 40, 50, 127];
        g.on(&mut p, true, 0.5);
        assert_eq!(p[..4], [90, 120, 150, 255]);
        assert_eq!(p[4..8], [0; 4], "nothing stays nothing");
        // The same colour, half there.
        assert_eq!(p[8..], [45, 60, 75, 127]);
        let mut same = [1, 2, 3, 255, 9, 8, 7, 100];
        g.on(&mut same, true, 0.0);
        assert_eq!(same, [1, 2, 3, 255, 9, 8, 7, 100]);
        // Never more than there is.
        let mut p = [100, 100, 100, 120];
        Grade { light: 3.0, ..Grade::default() }.on(&mut p, true, 1.0);
        assert_eq!(p, [120, 120, 120, 120]);
    }
}
