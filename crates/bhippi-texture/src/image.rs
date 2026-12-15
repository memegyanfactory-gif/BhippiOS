//! A float image: `width × height` texels of `channels` values each, row 0
//! at the top (v = 0 is the top row, as in glTF), and the rasteriser that
//! walks a UV triangle's texels.

use crate::math::{V2, area2};

#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub channels: u32,
    pub data: Vec<f32>,
}

impl Image {
    pub fn new(width: u32, height: u32, channels: u32) -> Self {
        Self::filled(width, height, &vec![0.0; channels as usize])
    }

    /// Every texel set to `value` (its length is the channel count).
    pub fn filled(width: u32, height: u32, value: &[f32]) -> Self {
        let mut data = Vec::with_capacity((width * height) as usize * value.len());
        for _ in 0..width * height {
            data.extend_from_slice(value);
        }
        Self { width, height, channels: value.len() as u32, data }
    }

    fn at(&self, x: u32, y: u32) -> usize {
        ((y * self.width + x) * self.channels) as usize
    }
    pub fn get(&self, x: u32, y: u32) -> &[f32] {
        let i = self.at(x, y);
        &self.data[i..i + self.channels as usize]
    }
    pub fn set(&mut self, x: u32, y: u32, value: &[f32]) {
        let i = self.at(x, y);
        let n = self.channels as usize;
        self.data[i..i + n].copy_from_slice(&value[..n]);
    }
    pub fn texels(&self) -> usize {
        (self.width * self.height) as usize
    }

    /// Bilinear sample at UV (texel centres at `(x + 0.5) / width`), clamped.
    pub fn sample(&self, uv: V2) -> Vec<f32> {
        let x = (uv[0] * self.width as f32 - 0.5).clamp(0.0, (self.width - 1) as f32);
        let y = (uv[1] * self.height as f32 - 0.5).clamp(0.0, (self.height - 1) as f32);
        let (x0, y0) = (x.floor() as u32, y.floor() as u32);
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        (0..self.channels as usize)
            .map(|c| {
                let t = self.get(x0, y0)[c] * (1.0 - fx) + self.get(x1, y0)[c] * fx;
                let b = self.get(x0, y1)[c] * (1.0 - fx) + self.get(x1, y1)[c] * fx;
                t * (1.0 - fy) + b * fy
            })
            .collect()
    }

    /// Grows covered texels outward by `pixels` rings into uncovered ones,
    /// each new texel taking the mean of its covered neighbours, so bilinear
    /// sampling and mip maps at chart borders do not pull in the background
    /// (no visible seams). `coverage` is one value per texel, > 0 = covered;
    /// it is updated.
    pub fn dilate(&mut self, coverage: &mut [f32], pixels: u32) {
        let (w, h) = (self.width as i32, self.height as i32);
        let n = self.channels as usize;
        for _ in 0..pixels {
            let mut grown = Vec::new();
            for y in 0..h {
                for x in 0..w {
                    if coverage[(y * w + x) as usize] > 0.0 {
                        continue;
                    }
                    let mut sum = vec![0.0; n];
                    let mut count = 0.0;
                    for (dx, dy) in
                        [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)]
                    {
                        let (nx, ny) = (x + dx, y + dy);
                        if nx < 0
                            || ny < 0
                            || nx >= w
                            || ny >= h
                            || coverage[(ny * w + nx) as usize] <= 0.0
                        {
                            continue;
                        }
                        for (s, v) in sum.iter_mut().zip(self.get(nx as u32, ny as u32)) {
                            *s += v;
                        }
                        count += 1.0;
                    }
                    if count > 0.0 {
                        grown.push((
                            x as u32,
                            y as u32,
                            sum.iter().map(|s| s / count).collect::<Vec<_>>(),
                        ));
                    }
                }
            }
            if grown.is_empty() {
                break;
            }
            for (x, y, v) in grown {
                self.set(x, y, &v);
                coverage[(y * self.width + x) as usize] = 1.0;
            }
        }
    }
}

/// Calls `f(x, y, barycentric)` for every texel whose centre lies inside
/// the UV triangle (UVs in [0, 1]; edges shared by two triangles are
/// covered once by the top-left rule). Either winding is accepted.
pub fn raster_triangle(
    uv: [V2; 3],
    width: u32,
    height: u32,
    mut f: impl FnMut(u32, u32, [f32; 3]),
) {
    let p = uv.map(|t| [t[0] * width as f32, t[1] * height as f32]);
    let area = area2(p[0], p[1], p[2]);
    if area.abs() < 1e-12 {
        return;
    }
    let (p0, p1, p2) = if area > 0.0 { (p[0], p[1], p[2]) } else { (p[0], p[2], p[1]) };
    let area = area.abs();
    let min_x = p0[0].min(p1[0]).min(p2[0]).floor().max(0.0) as u32;
    let max_x = (p0[0].max(p1[0]).max(p2[0]).ceil() as u32).min(width);
    let min_y = p0[1].min(p1[1]).min(p2[1]).floor().max(0.0) as u32;
    let max_y = (p0[1].max(p1[1]).max(p2[1]).ceil() as u32).min(height);
    // Top-left rule for counter-clockwise triangles in a y-down raster.
    let top_left = |a: V2, b: V2| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        (dy == 0.0 && dx < 0.0) || dy > 0.0
    };
    let bias = [top_left(p1, p2), top_left(p2, p0), top_left(p0, p1)];
    for y in min_y..max_y {
        for x in min_x..max_x {
            let c = [x as f32 + 0.5, y as f32 + 0.5];
            let w = [area2(p1, p2, c), area2(p2, p0, c), area2(p0, p1, c)];
            let inside = w.iter().zip(bias).all(|(&wi, b)| wi > 0.0 || (wi == 0.0 && b));
            if !inside {
                continue;
            }
            let bary = [w[0] / area, w[1] / area, w[2] / area];
            let bary =
                if area2(p[0], p[1], p[2]) > 0.0 { bary } else { [bary[0], bary[2], bary[1]] };
            f(x, y, bary);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_triangles_of_a_square_cover_each_texel_once() {
        let mut count = vec![0u32; 64];
        let quads = [[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]], [[0.0, 0.0], [1.0, 1.0], [0.0, 1.0]]];
        for t in quads {
            raster_triangle(t, 8, 8, |x, y, _| count[(y * 8 + x) as usize] += 1);
        }
        assert!(count.iter().all(|&c| c == 1), "{count:?}");
    }

    #[test]
    fn dilation_fills_the_ring_around_a_covered_texel() {
        let mut img = Image::new(5, 5, 1);
        img.set(2, 2, &[1.0]);
        let mut cov = vec![0.0; 25];
        cov[12] = 1.0;
        img.dilate(&mut cov, 1);
        assert_eq!(img.get(1, 1)[0], 1.0);
        assert_eq!(img.get(0, 0)[0], 0.0);
    }
}
