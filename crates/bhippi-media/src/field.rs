//! A picture as numbers: how bright each pixel is, and where and how sharply
//! it changes. Edges are what the eye takes for the outline of a thing.

use bhippi_draw::Pic;

/// One number for each pixel. A pixel's middle is at .5.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub w: usize,
    pub h: usize,
    pub v: Vec<f32>,
}

/// How bright a colour looks, 0 to 255 (Rec. 709).
pub fn bright(c: [u8; 4]) -> f32 {
    0.2126 * f32::from(c[0]) + 0.7152 * f32::from(c[1]) + 0.0722 * f32::from(c[2])
}

/// How strong a colour is, 0 (grey) to 1.
pub fn strong(c: [u8; 4]) -> f32 {
    let (hi, lo) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    if hi == 0 { 0.0 } else { f32::from(hi - lo) / f32::from(hi) }
}

impl Field {
    pub fn new(w: usize, h: usize) -> Self {
        Self { w, h, v: vec![0.0; w * h] }
    }

    pub fn of(p: &Pic, f: impl Fn([u8; 4]) -> f32) -> Self {
        Self { w: p.w, h: p.h, v: p.px.iter().map(|c| f(*c)).collect() }
    }

    /// The value between pixel middles; the border goes on outside.
    pub fn at(&self, x: f64, y: f64) -> f32 {
        let (x, y) = (x - 0.5, y - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = ((x - x0) as f32, (y - y0) as f32);
        let get = |x: f64, y: f64| {
            let x = x.clamp(0.0, self.w as f64 - 1.0) as usize;
            let y = y.clamp(0.0, self.h as f64 - 1.0) as usize;
            self.v[y * self.w + x]
        };
        let top = get(x0, y0) * (1.0 - fx) + get(x0 + 1.0, y0) * fx;
        let low = get(x0, y0 + 1.0) * (1.0 - fx) + get(x0 + 1.0, y0 + 1.0) * fx;
        top * (1.0 - fy) + low * fy
    }

    /// Smoothed with a bell of this width, in pixels.
    pub fn blurred(&self, sigma: f32) -> Self {
        let reach = (sigma * 3.0).ceil() as usize;
        let bell: Vec<f32> =
            (0..=reach).map(|i| (-((i * i) as f32) / (2.0 * sigma * sigma)).exp()).collect();
        let sum = bell[0] + 2.0 * bell[1..].iter().sum::<f32>();
        let bell: Vec<f32> = bell.into_iter().map(|v| v / sum).collect();
        let (w, h) = (self.w, self.h);
        let mut across = vec![0f32; w * h];
        for (row, out) in self.v.chunks(w).zip(across.chunks_mut(w)) {
            for (x, o) in out.iter_mut().enumerate() {
                let mut s = row[x] * bell[0];
                for (i, k) in bell.iter().enumerate().skip(1) {
                    s += (row[x.saturating_sub(i)] + row[(x + i).min(w - 1)]) * k;
                }
                *o = s;
            }
        }
        let mut v = vec![0f32; w * h];
        for (y, out) in v.chunks_mut(w).enumerate() {
            for (i, k) in bell.iter().enumerate() {
                let (up, down) = (y.saturating_sub(i) * w, (y + i).min(h - 1) * w);
                let k = if i == 0 { k / 2.0 } else { *k };
                for ((o, a), b) in
                    out.iter_mut().zip(&across[up..up + w]).zip(&across[down..down + w])
                {
                    *o += (a + b) * k;
                }
            }
        }
        Self { w, h, v }
    }

    /// The value picked from all within `r` pixels, across and down.
    fn near(&self, r: usize, pick: impl Fn(f32, f32) -> f32) -> Self {
        let (w, h) = (self.w, self.h);
        let mut across = self.v.clone();
        for (row, out) in self.v.chunks(w).zip(across.chunks_mut(w)) {
            for k in 1..=r.min(w - 1) {
                out[..w - k].iter_mut().zip(&row[k..]).for_each(|(o, v)| *o = pick(*o, *v));
                out[k..].iter_mut().zip(&row[..w - k]).for_each(|(o, v)| *o = pick(*o, *v));
            }
        }
        let mut v = across.clone();
        for (y, out) in v.chunks_mut(w).enumerate() {
            for k in 1..=r.min(h - 1) {
                let rows = [y.checked_sub(k), (y + k < h).then_some(y + k)];
                for y in rows.into_iter().flatten() {
                    out.iter_mut()
                        .zip(&across[y * w..(y + 1) * w])
                        .for_each(|(o, v)| *o = pick(*o, *v));
                }
            }
        }
        Self { w, h, v }
    }

    /// Only what is thinner than about `2 r` pixels, light above and dark below
    /// 0: hairs, cables, scratches. Its ground is taken away with all its
    /// shades, and the edge of a surface is no line.
    pub fn lines(&self, r: usize) -> Self {
        let (hi, lo) = (|f: &Self| f.near(r, f32::max), |f: &Self| f.near(r, f32::min));
        // Dark lines closed, then light ones; and the other way round.
        let both = crate::planes::shared(2, |k| {
            if k == 0 { hi(&lo(&lo(&hi(self)))) } else { lo(&hi(&hi(&lo(self)))) }
        });
        let v =
            (0..self.v.len()).map(|i| self.v[i] - (both[0].v[i] + both[1].v[i]) / 2.0).collect();
        Self { w: self.w, h: self.h, v }
    }

    /// The value that this share (0 to 1) of all pixels stays under.
    pub fn part(&self, share: f64) -> f32 {
        // A sample is enough, and quick on large pictures.
        let step = (self.v.len() / 200_000).max(1);
        let mut v: Vec<f32> = self.v.iter().copied().step_by(step).collect();
        let i = ((v.len().max(1) - 1) as f64 * share.clamp(0.0, 1.0)).round() as usize;
        if v.is_empty() {
            return 0.0;
        }
        *v.select_nth_unstable_by(i, f32::total_cmp).1
    }

    /// Where bright and dark part best, for values 0 to 255 (Otsu).
    pub fn divide(&self) -> f32 {
        let mut many = [0f64; 256];
        self.v.iter().for_each(|v| many[v.clamp(0.0, 255.0) as usize] += 1.0);
        let all: f64 = many.iter().sum();
        let mean: f64 = many.iter().enumerate().map(|(i, n)| i as f64 * n).sum::<f64>();
        let (mut under, mut sum, mut best) = (0.0, 0.0, (0.0, 127.0, 127.0));
        for (i, n) in many.iter().enumerate() {
            under += n;
            sum += i as f64 * n;
            if under == 0.0 || under == all {
                continue;
            }
            let apart = sum / under - (mean - sum) / (all - under);
            let good = under * (all - under) * apart * apart;
            if good > best.0 * (1.0 + 1e-9) {
                best = (good, i as f64, i as f64);
            } else if good >= best.0 * (1.0 - 1e-9) {
                // Between two clear groups any value parts them: the middle one.
                best.2 = i as f64;
            }
        }
        ((best.1 + best.2) / 2.0 + 1.0) as f32
    }
}

/// How a part of a picture changes at each pixel, over all its colours at
/// once: red beside green of the same brightness is an edge too.
pub struct Edges {
    /// The top left pixel of the part.
    pub from: [usize; 2],
    pub w: usize,
    pub h: usize,
    /// Changes across × across, across × down, down × down.
    v: Vec<[f32; 3]>,
}

impl Edges {
    /// `area` in whole pixels (left, top, width, height); `sigma` smooths
    /// away grain finer than this.
    pub fn of(p: &Pic, [x, y, w, h]: [usize; 4], sigma: f32) -> Self {
        let mut v = vec![[0f32; 3]; w * h];
        for k in 0..4 {
            let one = |i: usize| {
                let c = p.px[(y + i / w) * p.w + x + i % w];
                // Empty pixels have no colour, only an outline.
                let a = f32::from(c[3]);
                if k == 3 { a } else { f32::from(c[k]) * a / 255.0 }
            };
            let f = Field { w, h, v: (0..w * h).map(one).collect() }.blurred(sigma);
            for y in 0..h {
                for x in 0..w {
                    let get = |x: usize, y: usize| f.v[y * w + x];
                    let dx = (get((x + 1).min(w - 1), y) - get(x.saturating_sub(1), y)) / 2.0;
                    let dy = (get(x, (y + 1).min(h - 1)) - get(x, y.saturating_sub(1))) / 2.0;
                    let o = &mut v[y * w + x];
                    *o = [o[0] + dx * dx, o[1] + dx * dy, o[2] + dy * dy];
                }
            }
        }
        Self { from: [x, y], w, h, v }
    }

    pub fn all(p: &Pic, sigma: f32) -> Self {
        Self::of(p, [0, 0, p.w, p.h], sigma)
    }

    /// How much the picture changes at a point in a direction.
    pub fn across(&self, at: [f64; 2], way: [f64; 2]) -> f32 {
        let (x, y) = (at[0] - self.from[0] as f64 - 0.5, at[1] - self.from[1] as f64 - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = ((x - x0) as f32, (y - y0) as f32);
        let mut sum = [0f32; 3];
        for (dx, dy, k) in [
            (0.0, 0.0, (1.0 - fx) * (1.0 - fy)),
            (1.0, 0.0, fx * (1.0 - fy)),
            (0.0, 1.0, (1.0 - fx) * fy),
            (1.0, 1.0, fx * fy),
        ] {
            let (x, y) = (x0 + dx, y0 + dy);
            if x >= 0.0 && y >= 0.0 && (x as usize) < self.w && (y as usize) < self.h {
                let v = self.v[y as usize * self.w + x as usize];
                (0..3).for_each(|i| sum[i] += v[i] * k);
            }
        }
        let [nx, ny] = way.map(|v| v as f32);
        (sum[0] * nx * nx + 2.0 * sum[1] * nx * ny + sum[2] * ny * ny).max(0.0).sqrt()
    }

    /// The edges met on the way from a point (`way` is a unit vector): how far
    /// along, to a part of a pixel, and how strong.
    pub fn met(&self, from: [f64; 2], way: [f64; 2], long: f64, least: f32) -> Vec<(f64, f32)> {
        const FINE: f64 = 0.25;
        let n = (long / FINE).ceil() as usize;
        let at = |i: usize| i as f64 * FINE;
        let s: Vec<f32> = (0..=n)
            .map(|i| self.across([from[0] + way[0] * at(i), from[1] + way[1] * at(i)], way))
            .collect();
        let near = |i: usize| i.saturating_sub(4)..(i + 5).min(n + 1);
        let mut out: Vec<(f64, f32)> = Vec::new();
        for i in 0..=n {
            let top = near(i).all(|k| if k < i { s[k] < s[i] } else { s[k] <= s[i] });
            if s[i] < least || !top {
                continue;
            }
            // The middle of the hill, not its highest sample.
            let (mut sum, mut mean) = (0.0, 0.0);
            for way in [-1isize, 1] {
                // The top itself is counted once, going back.
                let mut k = i as isize + isize::from(way > 0);
                while (0..=n as isize).contains(&k)
                    && (k - i as isize).abs() <= 8
                    && s[k as usize] >= s[i] * 0.5
                {
                    let v = f64::from(s[k as usize]).powi(2);
                    (sum, mean) = (sum + v, mean + v * at(k as usize));
                    k += way;
                }
            }
            out.push((mean / sum, s[i]));
        }
        out
    }

    /// The strongest change at each pixel, whatever its direction.
    pub fn strength(&self) -> Field {
        let one = |[a, b, c]: &[f32; 3]| {
            let half = ((a - c) * (a - c) + 4.0 * b * b).sqrt();
            ((a + c + half) / 2.0).max(0.0).sqrt()
        };
        Field { w: self.w, h: self.h, v: self.v.iter().map(one).collect() }
    }

    /// The pixels on the ridge of an edge at least this strong: thin lines.
    pub fn thin(&self, least: f32) -> Vec<bool> {
        let mut out = vec![false; self.v.len()];
        self.ridge(least).into_iter().for_each(|(i, _)| out[i] = true);
        out
    }

    /// Those pixels, each with the direction across its edge.
    pub fn ridge(&self, least: f32) -> Vec<(usize, [f32; 2])> {
        let s = self.strength();
        let mut out = Vec::new();
        for y in 1..self.h.saturating_sub(1) {
            for x in 1..self.w.saturating_sub(1) {
                let i = y * self.w + x;
                if s.v[i] < least {
                    continue;
                }
                let [a, b, c] = self.v[i];
                let way = 0.5 * (2.0 * b).atan2(a - c);
                let (dy, dx) = way.sin_cos();
                let side = |k: f32| {
                    s.at(f64::from(x as f32 + 0.5 + dx * k), f64::from(y as f32 + 0.5 + dy * k))
                };
                if s.v[i] >= side(1.0) && s.v[i] > side(-1.0) {
                    out.push((i, [dx, dy]));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{blank, dot};

    #[test]
    fn an_edge_is_strongest_where_the_colour_changes() {
        // Red beside a green that is as bright.
        let mut p = blank(40, 20, [200, 0, 0, 255]);
        crate::canvas::bar(&mut p, 23, 0, 17, 20, [0, 59, 0, 255]);
        let e = Edges::all(&p, 1.0);
        let at = |x: f64| e.across([x, 10.0], [1.0, 0.0]);
        let met = e.met([0.5, 10.0], [1.0, 0.0], 39.0, 5.0);
        assert!(met.len() == 1 && (met[0].0 + 0.5 - 23.0).abs() < 0.02, "{met:?}");
        // On a slant, and between pixels.
        let mut p = blank(80, 80, [30, 30, 30, 255]);
        dot(&mut p, [40.3, 39.6], 21.7, [220, 180, 90, 255]);
        let e = Edges::all(&p, 1.0);
        for a in 0..24 {
            let (s, c) = (f64::from(a) * 15.0).to_radians().sin_cos();
            let met = e.met([40.3, 39.6], [c, s], 35.0, 10.0);
            assert!(met.len() == 1 && (met[0].0 - 21.7).abs() < 0.15, "{a}: {met:?}");
        }
        let mut p = blank(40, 20, [200, 0, 0, 255]);
        crate::canvas::bar(&mut p, 23, 0, 17, 20, [0, 59, 0, 255]);
        let e = Edges::all(&p, 1.0);
        assert!(e.across([23.0, 10.0], [0.0, 1.0]) < 0.01 * at(23.0), "not along the edge");
        let thin = e.thin(at(23.0) * 0.5);
        let on = (0..40).filter(|x| thin[10 * 40 + x]).count();
        assert_eq!(on, 1);
    }

    #[test]
    fn thin_lines_are_seen_and_edges_are_not() {
        // A wall that gets lighter, a dark surface, and a line over both.
        let mut f = Field::new(120, 90);
        for (i, v) in f.v.iter_mut().enumerate() {
            let (x, y) = ((i % 120) as f32, (i / 120) as f32);
            *v = if y > 50.0 + x * 0.1 { 40.0 } else { 150.0 + x * 0.5 + y * 0.3 };
            if i % 120 == 60 {
                *v -= 25.0;
            }
        }
        let l = f.lines(4);
        for (i, v) in l.v.iter().enumerate() {
            let (x, y) = (i % 120, i / 120);
            // At the picture's own edge a slope cannot be told from a line.
            if !(20..100).contains(&x) || !(20..70).contains(&y) {
                continue;
            }
            let want = if x == 60 { -25.0 } else { 0.0 };
            // The ground of a line is what lies within 8 pixels of it, and this
            // wall rises by 0.58 a pixel. Where it ends, at a step of 140, a
            // little of that step shows; right on the step the line is lost.
            let edge = y as f32 - (50.0 + x as f32 * 0.1);
            let most = if edge.abs() > 9.0 { 2.6 } else { 5.0 };
            if x != 60 || !(0.0..2.0).contains(&edge) {
                assert!((v - want).abs() < most, "{x} {y}: {v}");
            }
        }
    }

    #[test]
    fn bright_and_dark_are_parted_between_the_two() {
        let mut p = blank(60, 60, [40, 40, 40, 255]);
        dot(&mut p, [30.0, 30.0], 12.0, [200, 200, 200, 255]);
        let level = Field::of(&p, bright).divide();
        assert!((100.0..=140.0).contains(&level), "{level}");
        assert!(Field::of(&p, bright).part(0.5) < 41.0);
        assert!((strong([200, 100, 100, 255]) - 0.5).abs() < 1e-6);
    }
}
