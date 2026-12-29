//! Pixels: straight (not premultiplied) RGBA bytes, row 0 at the top.

pub type Colour = [u8; 4];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pic {
    pub w: usize,
    pub h: usize,
    pub px: Vec<Colour>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Blend {
    #[default]
    Normal,
    Multiply,
    Screen,
    Add,
}

pub const BLENDS: [&str; 4] = ["normal", "multiply", "screen", "add"];

impl Blend {
    pub fn named(name: &str) -> Self {
        match name {
            "multiply" => Blend::Multiply,
            "screen" => Blend::Screen,
            "add" => Blend::Add,
            _ => Blend::Normal,
        }
    }
    pub fn name(self) -> &'static str {
        BLENDS[self as usize]
    }
}

/// `top` over `under`, both straight alpha (the W3C compositing formulas).
pub fn over(under: Colour, top: Colour, opacity: f32, blend: Blend) -> Colour {
    if top[3] == 255 && opacity >= 1.0 && blend == Blend::Normal {
        return top;
    }
    let (ab, at) = (f32::from(under[3]) / 255.0, f32::from(top[3]) / 255.0 * opacity);
    let a = at + ab * (1.0 - at);
    if a <= 0.0 {
        return [0; 4];
    }
    let mut out = [0; 4];
    for k in 0..3 {
        let (b, t) = (f32::from(under[k]) / 255.0, f32::from(top[k]) / 255.0);
        let mixed = match blend {
            Blend::Normal => t,
            Blend::Multiply => b * t,
            Blend::Screen => b + t - b * t,
            Blend::Add => (b + t).min(1.0),
        };
        let source = (1.0 - ab) * t + ab * mixed;
        out[k] = ((at * source + (1.0 - at) * ab * b) / a * 255.0).round() as u8;
    }
    out[3] = (a * 255.0).round() as u8;
    out
}

impl Pic {
    pub fn new(w: usize, h: usize) -> Self {
        Self { w, h, px: vec![[0; 4]; w * h] }
    }

    pub fn get(&self, x: i32, y: i32) -> Option<Colour> {
        (x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h)
            .then(|| self.px[y as usize * self.w + x as usize])
    }

    pub fn set(&mut self, x: i32, y: i32, c: Colour) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            self.px[y as usize * self.w + x as usize] = c;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.px.iter().all(|p| p[3] == 0)
    }

    /// The box round everything drawn: x, y, width, height.
    pub fn bounds(&self) -> Option<[usize; 4]> {
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
        for (i, p) in self.px.iter().enumerate() {
            if p[3] > 0 {
                let (x, y) = (i % self.w, i / self.w);
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
        }
        (x0 != usize::MAX).then(|| [x0, y0, x1 - x0 + 1, y1 - y0 + 1])
    }

    /// Lays `top` over this.
    pub fn lay(&mut self, top: &Pic, at: [i32; 2], opacity: f32, blend: Blend) {
        for y in 0..top.h as i32 {
            for x in 0..top.w as i32 {
                let t = top.px[y as usize * top.w + x as usize];
                let (px, py) = (x + at[0], y + at[1]);
                if t[3] > 0
                    && let Some(u) = self.get(px, py)
                {
                    self.set(px, py, over(u, t, opacity, blend));
                }
            }
        }
    }

    /// Takes back what was painted where `before` was empty.
    pub fn keep_to(&mut self, before: &Pic) {
        for (p, b) in self.px.iter_mut().zip(&before.px).filter(|(_, b)| b[3] == 0) {
            *p = *b;
        }
    }

    /// Lays a picture on this one only where this one is painted: its own
    /// rim, soft or not, stays as it is.
    pub fn lay_inside(&mut self, top: &Pic, at: [i32; 2], opacity: f32, blend: Blend) {
        for y in 0..top.h as i32 {
            for x in 0..top.w as i32 {
                let t = top.px[y as usize * top.w + x as usize];
                let (px, py) = (x + at[0], y + at[1]);
                if t[3] > 0
                    && let Some(u) = self.get(px, py).filter(|u| u[3] > 0)
                {
                    let [r, g, b, _] = over([u[0], u[1], u[2], 255], t, opacity, blend);
                    self.set(px, py, [r, g, b, u[3]]);
                }
            }
        }
    }

    /// A part of this picture; outside it is empty.
    pub fn cut(&self, x: i32, y: i32, w: usize, h: usize) -> Pic {
        let mut out = Pic::new(w, h);
        for oy in 0..h {
            for ox in 0..w {
                out.px[oy * w + ox] = self.get(x + ox as i32, y + oy as i32).unwrap_or_default();
            }
        }
        out
    }

    /// One pixel wide, from cell to cell (Bresenham).
    pub fn line(&mut self, a: [i32; 2], b: [i32; 2], c: Colour) {
        for [x, y] in cells_between(a, b) {
            self.set(x, y, c);
        }
    }

    /// Every pixel of the area of one colour that holds `at`.
    pub fn pour(&mut self, at: [i32; 2], c: Colour, tolerance: u8) {
        let Some(from) = self.get(at[0], at[1]) else { return };
        let like = |p: Colour| {
            // Empty pixels are alike whatever colour they hide.
            (p[3] == 0 && from[3] == 0)
                || (0..4).all(|k| p[k].abs_diff(from[k]) <= tolerance)
                    && (p[3] == 0) == (from[3] == 0)
        };
        let mut seen = vec![false; self.px.len()];
        let mut todo = vec![at];
        while let Some([x, y]) = todo.pop() {
            let Some(p) = self.get(x, y) else { continue };
            let i = y as usize * self.w + x as usize;
            if seen[i] || !like(p) {
                continue;
            }
            seen[i] = true;
            self.px[i] = c;
            todo.extend([[x + 1, y], [x - 1, y], [x, y + 1], [x, y - 1]]);
        }
    }

    /// Colours the empty pixels that touch something drawn.
    pub fn outline(&mut self, c: Colour, corners: bool) {
        let before = self.clone();
        let solid = |x: i32, y: i32| before.get(x, y).is_some_and(|p| p[3] > 0);
        for y in 0..self.h as i32 {
            for x in 0..self.w as i32 {
                if solid(x, y) {
                    continue;
                }
                let side = solid(x - 1, y) || solid(x + 1, y) || solid(x, y - 1) || solid(x, y + 1);
                let corner = corners
                    && (solid(x - 1, y - 1)
                        || solid(x + 1, y - 1)
                        || solid(x - 1, y + 1)
                        || solid(x + 1, y + 1));
                if side || corner {
                    self.set(x, y, c);
                }
            }
        }
    }

    pub fn moved(&self, by: [i32; 2], wrap: bool) -> Pic {
        let mut out = Pic::new(self.w, self.h);
        let (w, h) = (self.w as i32, self.h as i32);
        for y in 0..h {
            for x in 0..w {
                let (mut sx, mut sy) = (x - by[0], y - by[1]);
                if wrap {
                    (sx, sy) = (sx.rem_euclid(w), sy.rem_euclid(h));
                }
                out.set(x, y, self.get(sx, sy).unwrap_or_default());
            }
        }
        out
    }

    pub fn flipped(&self, across: bool) -> Pic {
        let mut out = self.clone();
        for y in 0..self.h {
            for x in 0..self.w {
                let (sx, sy) = if across { (self.w - 1 - x, y) } else { (x, self.h - 1 - y) };
                out.px[y * self.w + x] = self.px[sy * self.w + sx];
            }
        }
        out
    }

    /// A quarter to the right.
    pub fn turned(&self) -> Pic {
        let mut out = Pic::new(self.h, self.w);
        for y in 0..out.h {
            for x in 0..out.w {
                out.px[y * out.w + x] = self.px[(self.h - 1 - x) * self.w + y];
            }
        }
        out
    }

    /// Scaled: enlarged by repeating pixels, made smaller by averaging them.
    pub fn scaled(&self, w: usize, h: usize) -> Pic {
        let mut out = Pic::new(w, h);
        if self.w == 0 || self.h == 0 {
            return out;
        }
        for y in 0..h {
            let (y0, y1) = span(y, h, self.h);
            for x in 0..w {
                let (x0, x1) = span(x, w, self.w);
                let mut sum = [0u64; 4];
                for sy in y0..y1 {
                    for p in &self.px[sy * self.w + x0..sy * self.w + x1] {
                        let a = u64::from(p[3]);
                        for k in 0..3 {
                            sum[k] += u64::from(p[k]) * a;
                        }
                        sum[3] += a;
                    }
                }
                let n = ((y1 - y0) * (x1 - x0)) as u64;
                if sum[3] > 0 {
                    let part = |v: u64| ((v + sum[3] / 2) / sum[3]) as u8;
                    out.px[y * w + x] =
                        [part(sum[0]), part(sum[1]), part(sum[2]), ((sum[3] + n / 2) / n) as u8];
                }
            }
        }
        out
    }

    /// What a point of the picture looks like, between its pixels: the four
    /// around it, mixed by how near they are.
    pub fn sample(&self, x: f32, y: f32) -> [f32; 4] {
        let (x, y) = (x - 0.5, y - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let mut sum = [0f32; 4];
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let part = |d: i32, f: f32| if d == 0 { 1.0 - f } else { f };
            let k = part(dx, x - x0) * part(dy, y - y0);
            if k > 0.0
                && let Some(p) = self.get(x0 as i32 + dx, y0 as i32 + dy)
            {
                let a = f32::from(p[3]) * k;
                (0..3).for_each(|i| sum[i] += f32::from(p[i]) * a);
                sum[3] += a;
            }
        }
        if sum[3] > 0.0 {
            (0..3).for_each(|i| sum[i] /= sum[3]);
        }
        sum
    }

    /// This picture put on another way than a straight one: `back` says where
    /// a point of the new one comes from.
    pub fn bent(&self, back: impl Fn([f64; 2]) -> Option<[f64; 2]>, hard: bool) -> Pic {
        let mut out = Pic::new(self.w, self.h);
        let n = if hard { 5 } else { 3 };
        let looks: Vec<[f64; 2]> = (0..n * n)
            .map(|i| [i % n, i / n].map(|k| (f64::from(k) + 0.5) / f64::from(n)))
            .collect();
        for (i, px) in out.px.iter_mut().enumerate() {
            let at = [(i % self.w) as f64, (i / self.w) as f64];
            let from = looks.iter().filter_map(|l| back([at[0] + l[0], at[1] + l[1]]));
            *px = if hard { self.most(from) } else { self.mean(from) };
        }
        out
    }

    /// The picture put elsewhere by `map` on a picture of `w` by `h` pixels:
    /// blended, or with `hard` pixels, where each takes the colour that
    /// covers most of it.
    pub fn warped(&self, map: crate::parts::Map, w: usize, h: usize, hard: bool) -> Pic {
        let mut out = Pic::new(w, h);
        let (Some(back), Some([x, y, bw, bh])) = (map.back(), self.bounds()) else { return out };
        // Only where something can come to lie.
        let corners = [[x, y], [x + bw, y], [x, y + bh], [x + bw, y + bh]]
            .map(|p| map.put(p.map(|v| v as f64)));
        let ends = |k: usize, far: usize| {
            let (lo, hi) =
                corners.iter().fold((f64::MAX, f64::MIN), |(l, h), c| (c[k].min(l), c[k].max(h)));
            let cell = |v: f64| v.clamp(0.0, far as f64) as usize;
            cell(lo.floor() - 1.0)..cell(hi.ceil() + 1.0)
        };
        let [a, b, c, d, ..] = back.0;
        // Made smaller: several looks into each pixel, or thin lines vanish.
        // An odd number of them never ends even between two colours.
        let n = a.hypot(b).max(c.hypot(d)).ceil().clamp(if hard { 5.0 } else { 1.0 }, 9.0);
        let looks: Vec<[f64; 2]> = (0..(n * n) as usize)
            .map(|i| [i as f64 % n, (i as f64 / n).floor()].map(|k| (k + 0.5) / n))
            .collect();
        for y in ends(1, h) {
            for x in ends(0, w) {
                let from = looks.iter().map(|l| back.put([x as f64 + l[0], y as f64 + l[1]]));
                out.px[y * w + x] = if hard { self.most(from) } else { self.mean(from) };
            }
        }
        out
    }

    /// The colour most of these points have.
    fn most(&self, points: impl Iterator<Item = [f64; 2]>) -> Colour {
        let mut found: Vec<(Colour, usize)> = Vec::with_capacity(4);
        for p in points {
            let c = self.get(p[0].floor() as i32, p[1].floor() as i32).unwrap_or_default();
            // Empty pixels are alike whatever colour they hide.
            let c = if c[3] == 0 { [0; 4] } else { c };
            match found.iter_mut().find(|(f, _)| *f == c) {
                Some((_, n)) => *n += 1,
                None => found.push((c, 1)),
            }
        }
        found.into_iter().max_by_key(|(c, n)| (*n, c[3])).map(|(c, _)| c).unwrap_or_default()
    }

    /// These points mixed.
    fn mean(&self, points: impl Iterator<Item = [f64; 2]>) -> Colour {
        let (mut sum, mut n) = ([0f32; 4], 0.0);
        for p in points {
            let s = self.sample(p[0] as f32, p[1] as f32);
            (0..3).for_each(|k| sum[k] += s[k] * s[3]);
            sum[3] += s[3];
            n += 1.0;
        }
        if sum[3] <= 0.0 {
            return [0; 4];
        }
        let part = |k: usize| (sum[k] / sum[3]).round().clamp(0.0, 255.0) as u8;
        [part(0), part(1), part(2), (sum[3] / n).round().min(255.0) as u8]
    }

    /// Every pixel solid and of a colour of `palette`, or empty.
    pub fn quantize(&mut self, palette: &[Colour]) {
        for p in &mut self.px {
            *p = if p[3] < 128 { [0; 4] } else { nearest(*p, palette) };
        }
    }

    /// The colours used, most used first.
    pub fn colours(&self) -> Vec<(Colour, usize)> {
        let mut n = std::collections::BTreeMap::new();
        for p in self.px.iter().filter(|p| p[3] > 0) {
            *n.entry(*p).or_insert(0usize) += 1;
        }
        let mut out: Vec<_> = n.into_iter().collect();
        out.sort_by_key(|c| std::cmp::Reverse(c.1));
        out
    }
}

/// The source pixels that make destination pixel `i` of `n`.
fn span(i: usize, n: usize, from: usize) -> (usize, usize) {
    let a = i * from / n;
    (a, ((i + 1) * from / n).max(a + 1))
}

/// The cells of a line of one pixel.
pub fn cells_between(a: [i32; 2], b: [i32; 2]) -> Vec<[i32; 2]> {
    let (dx, dy) = ((b[0] - a[0]).abs(), -(b[1] - a[1]).abs());
    let (sx, sy) = ((b[0] - a[0]).signum(), (b[1] - a[1]).signum());
    let (mut x, mut y, mut e) = (a[0], a[1], dx + dy);
    let mut out = vec![[x, y]];
    while [x, y] != b {
        let e2 = 2 * e;
        if e2 >= dy {
            e += dy;
            x += sx;
        }
        if e2 <= dx {
            e += dx;
            y += sy;
        }
        out.push([x, y]);
    }
    out
}

/// How far apart two colours look (the "redmean" weighting).
fn distance(a: Colour, b: Colour) -> i64 {
    let mean = (i64::from(a[0]) + i64::from(b[0])) / 2;
    let d = |k: usize| i64::from(a[k]) - i64::from(b[k]);
    (((512 + mean) * d(0) * d(0)) >> 8) + 4 * d(1) * d(1) + (((767 - mean) * d(2) * d(2)) >> 8)
}

/// The colour of `palette` that looks most like `c`.
pub fn nearest(c: Colour, palette: &[Colour]) -> Colour {
    palette.iter().copied().min_by_key(|p| distance(c, *p)).unwrap_or(c)
}

/// A palette of at most `n` colours for these pixels (median cut).
pub fn palette_of<'a>(pics: impl Iterator<Item = &'a Pic>, n: usize) -> Vec<Colour> {
    let all: Vec<Colour> = pics.flat_map(|p| &p.px).copied().filter(|p| p[3] >= 128).collect();
    if all.is_empty() {
        return Vec::new();
    }
    let spread = |b: &[Colour]| {
        (0..3)
            .map(|k| {
                let (lo, hi) = b.iter().fold((255, 0), |(l, h), p| (p[k].min(l), p[k].max(h)));
                (hi - lo.min(hi), k)
            })
            .max()
            .unwrap_or_default()
    };
    let mut boxes = vec![all];
    while boxes.len() < n {
        let Some((i, (wide, k))) = boxes
            .iter()
            .enumerate()
            .map(|(i, b)| (i, spread(b)))
            .max_by_key(|(i, (wide, _))| (*wide as usize * boxes[*i].len(), usize::MAX - i))
        else {
            break;
        };
        if wide == 0 {
            break;
        }
        let mut b = boxes.swap_remove(i);
        b.sort_unstable_by_key(|p| (p[k], *p));
        // Never through pixels of one value, or both halves share a colour.
        let mid = b[b.len() / 2][k];
        let first = b.partition_point(|p| p[k] < mid);
        let at = if first == 0 { b.partition_point(|p| p[k] <= mid) } else { first };
        let rest = b.split_off(at);
        boxes.push(b);
        boxes.push(rest);
    }
    let mut out: Vec<Colour> = boxes
        .iter()
        .filter(|b| !b.is_empty())
        .map(|b| {
            let mean =
                |k: usize| (b.iter().map(|p| u64::from(p[k])).sum::<u64>() / b.len() as u64) as u8;
            [mean(0), mean(1), mean(2), 255]
        })
        .collect();
    out.sort_unstable_by_key(|c| distance([0, 0, 0, 255], *c));
    out.dedup();
    out
}
