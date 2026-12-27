//! What is done to colours alone: light, contrast, colour, warmth, tint and
//! the looks. All of it together becomes one table, so a picture takes the
//! same time however much is done to it.

use bhippi_video::seen::Change;

use crate::wide::wide;

/// Steps in each direction of the table, and one more for the end.
const SIDE: usize = 33;
const ALL: usize = SIDE * SIDE * SIDE;
/// Values lie in the table as 64ths.
const FINE: f32 = 64.0;

/// Everything of a change that looks at one colour by itself.
#[derive(Debug, Clone, PartialEq, Default)]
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

    /// Red, green and blue, 0 to 1. The card does the same (`clip.wgsl`).
    pub fn on(&self, c: [f32; 3]) -> [f32; 3] {
        let bright = |c: [f32; 3]| c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11;
        let k = self.light.exp2();
        let c = c.map(|v| (v * k - 0.42) * (1.0 + self.contrast) + 0.42);
        let l = bright(c);
        let c = c.map(|v| l + (v - l) * (1.0 + self.saturation));
        let (w, t) = (self.warmth, self.tint);
        let k = [1.0 + 0.24 * w, 1.0 + 0.025 * w, 1.0 - 0.24 * w];
        let k = [k[0] * (1.0 + 0.10 * t), k[1] * (1.0 - 0.10 * t), k[2] * (1.0 + 0.10 * t)];
        let c = [c[0] * k[0], c[1] * k[1], c[2] * k[2]];
        if self.look == 0 {
            return c;
        }
        let to = look(self.look, c.map(|v| v.max(0.0)));
        [0, 1, 2].map(|i| c[i] + (to[i] - c[i]) * self.much)
    }
}

fn soft(from: f32, to: f32, v: f32) -> f32 {
    let t = ((v - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn look(number: u32, c: [f32; 3]) -> [f32; 3] {
    let l = c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11;
    let each = |f: &dyn Fn(usize) -> f32| [f(0), f(1), f(2)];
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    match number {
        1 => {
            let (k, dark, more) = ([1.13, 0.97, 0.80], [0.10, 0.03, 0.07], [0.03, 0.005, -0.01]);
            let t = 0.22 * (1.0 - l) * (1.0 - l);
            each(&|i| mix(c[i] * k[i], dark[i], t) + more[i] * l)
        }
        2 => {
            let (k, more) = ([0.74, 0.92, 1.22], [-0.005, 0.004, 0.032]);
            each(&|i| mix(l, c[i], 0.62) * k[i] + more[i] * (1.0 - l))
        }
        3 => {
            let (low, more) = ([0.105, 0.095, 0.100], [0.03, 0.018, -0.01]);
            each(&|i| mix(l, c[i], 0.70) * 0.78 + low[i] + more[i] * l)
        }
        4 => {
            let m = soft(0.02, 0.92, l);
            [m, m * 0.985, m * 0.965]
        }
        5 => {
            let (dark, bright) = ([0.70, 1.03, 1.12], [1.17, 0.99, 0.78]);
            let t = soft(0.18, 0.62, l);
            each(&|i| mix(l, mix(c[i] * dark[i], c[i] * bright[i], t), 1.08))
        }
        _ => each(&|i| mix(l, c[i], 1.22) * 1.10 + 0.012),
    }
}

/// What every colour becomes.
pub struct Table {
    /// Blue, green, red in 64ths of a step, blue changes fastest.
    all: Vec<[i16; 4]>,
}

/// Where a value lies between two steps: the step, and how far, in 256ths.
fn places() -> [(u16, u16); 256] {
    std::array::from_fn(|v| {
        let n = v * (SIDE - 1) * 256 / 255;
        let step = (n / 256).min(SIDE - 2);
        (step as u16, (n - step * 256) as u16)
    })
}

impl Table {
    pub fn new(grade: &Grade) -> Self {
        let last = (SIDE - 1) as f32;
        let one = |i: usize| {
            let part = |n: usize| (n % SIDE) as f32 / last;
            let c = grade.on([part(i / (SIDE * SIDE)), part(i / SIDE), part(i)]);
            let v = c.map(|v| (v.clamp(0.0, 1.0) * 255.0 * FINE).round() as i16);
            [v[2], v[1], v[0], 0]
        };
        Self { all: (0..ALL).map(one).collect() }
    }

    /// Changes a picture. Where something shines through, the colours are
    /// taken as they are without that.
    pub fn on(&self, bgra: &mut [u8], clear: bool, much: f32) {
        let much = (much.clamp(0.0, 1.0) * 256.0).round() as i32;
        if clear {
            through::<true>(&self.all, bgra, much);
        } else {
            through::<false>(&self.all, bgra, much);
        }
    }
}

/// Which corners lie on the way, by which of the three goes furthest.
const WAY: [[usize; 2]; 8] = {
    let (r, g, b) = (SIDE * SIDE, SIDE, 1);
    [
        [b, b + g],
        // Red over green, green not over blue, red not over blue.
        [b, b + r],
        // Green over blue, not red over green, not red over blue.
        [g, g + b],
        // Red over green over blue: then red is over blue as well.
        [r, r + g],
        // Red over blue only: green is over red.
        [b, b + g],
        [r, r + b],
        [g, g + r],
        [r, r + g],
    ]
};

wide! {
fn through<const CLEAR: bool>(table: &[[i16; 4]], bgra: &mut [u8], much: i32) {
    let places = places();
    let Some(table) = table.first_chunk::<ALL>() else { return };
    for p in bgra.as_chunks_mut::<4>().0 {
        let a = i32::from(p[3]);
        if CLEAR {
            if a == 0 {
                continue;
            }
            if a < 255 {
                // As it is without anything shining through.
                let full = |c: u8| ((i32::from(c) * 255 + a / 2) / a).min(255) as u8;
                (p[0], p[1], p[2]) = (full(p[0]), full(p[1]), full(p[2]));
            }
        }
        let [(b, fb), (g, fg), (r, fr)] = [p[0], p[1], p[2]].map(|v| places[usize::from(v)]);
        let at = (usize::from(r) * SIDE + usize::from(g)) * SIDE + usize::from(b);
        let way = usize::from(fr >= fg) | usize::from(fg >= fb) << 1 | usize::from(fr >= fb) << 2;
        let [one, two] = WAY[way];
        let (high, low) = (fr.max(fg).max(fb), fr.min(fg).min(fb));
        let mid = fr + fg + fb - high - low;
        let by = [256 - high, high - mid, mid - low, low].map(i32::from);
        let corner = [at, at + one, at + two, at + SIDE * SIDE + SIDE + 1].map(|i| &table[i.min(ALL - 1)]);
        for i in 0..3 {
            let new = corner.iter().zip(by).map(|(c, by)| i32::from(c[i]) * by).sum::<i32>();
            // 64ths times 256ths.
            let new = (new + (1 << 13)) >> 14;
            let was = i32::from(p[i]);
            let v = was + (((new - was) * much + 128) >> 8);
            p[i] = if CLEAR && a < 255 { ((v * a + 127) / 255) as u8 } else { v as u8 };
        }
    }
}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grades() -> Vec<Grade> {
        let g = Grade::default();
        let mut all = vec![
            g.clone(),
            Grade { light: 0.6, ..g.clone() },
            Grade { light: -1.0, contrast: 0.4, ..g.clone() },
            Grade { contrast: -0.6, saturation: -1.0, ..g.clone() },
            Grade { saturation: 0.7, warmth: 0.5, tint: -0.4, ..g.clone() },
        ];
        all.extend((1..=6).map(|look| Grade { look, much: 0.8, ..g.clone() }));
        all
    }

    /// The table says what the sum says, for colours that lie between its
    /// steps too.
    #[test]
    fn a_table_is_as_good_as_the_sum() {
        for g in grades() {
            let table = Table::new(&g);
            let (mut worst, mut sum, mut n) = (0i32, 0i64, 0i64);
            for i in 0..20_000u32 {
                let x = i.wrapping_mul(2_654_435_761);
                let c = [(x >> 24) as u8, (x >> 16) as u8, (x >> 8) as u8];
                let mut p = [c[2], c[1], c[0], 255];
                table.on(&mut p, false, 1.0);
                let want = g.on(c.map(|v| f32::from(v) / 255.0));
                let want = want.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as i32);
                for (got, want) in [p[2], p[1], p[0]].into_iter().zip(want) {
                    let d = (i32::from(got) - want).abs();
                    worst = worst.max(d);
                    sum += i64::from(d);
                    n += 1;
                }
            }
            let mean = sum as f64 / n as f64;
            assert!(worst <= 6 && mean < 0.5, "{g:?}: at most {worst}, usually {mean:.3}");
        }
    }

    #[test]
    fn nothing_changes_nothing() {
        let table = Table::new(&Grade::default());
        let was: Vec<u8> = (0..=255u8).flat_map(|v| [v, 255 - v, v / 2, 255]).collect();
        let mut p = was.clone();
        table.on(&mut p, false, 1.0);
        assert!(p.iter().zip(&was).all(|(a, b)| a.abs_diff(*b) <= 1), "{p:?}");
        // Half of a change lies in the middle.
        let dark = Table::new(&Grade { light: -1.0, ..Grade::default() });
        let mut p = [200, 100, 50, 255];
        dark.on(&mut p, false, 0.5);
        assert_eq!(p, [150, 75, 38, 255]);
    }

    #[test]
    fn what_shines_through_keeps_doing_so() {
        let dark = Table::new(&Grade { light: -1.0, ..Grade::default() });
        let mut p = [0, 0, 0, 0, 100, 50, 0, 128, 200, 100, 0, 255];
        dark.on(&mut p, true, 1.0);
        assert_eq!(p[..4], [0; 4]);
        assert!(p[4].abs_diff(50) <= 1 && p[5].abs_diff(25) <= 1 && p[7] == 128, "{p:?}");
        assert_eq!(p[8..], [100, 50, 0, 255]);
    }
}
