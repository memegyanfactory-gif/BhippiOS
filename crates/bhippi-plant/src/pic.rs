//! Pictures in linear light, worked on by all threads, and their files.

/// Red, green and blue from 0 to 1.
#[derive(Clone, Debug)]
pub struct Picture {
    pub w: usize,
    pub h: usize,
    pub px: Vec<[f32; 3]>,
}

/// Works on all rows of a list, each thread on some.
pub fn rows<T: Send>(all: &mut [T], wide: usize, f: impl Fn(usize, &mut [T]) + Sync) {
    let high = all.len() / wide.max(1);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    let each = high.div_ceil(threads).max(1);
    std::thread::scope(|s| {
        for (k, part) in all.chunks_mut(each * wide).enumerate() {
            let f = &f;
            s.spawn(move || {
                for (y, row) in part.chunks_mut(wide).enumerate() {
                    f(k * each + y, row);
                }
            });
        }
    });
}

fn stored(c: f32, srgb: bool) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let c = if !srgb {
        c
    } else if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (c * 255.0).round() as u8
}

impl Picture {
    pub fn new(w: usize, h: usize) -> Picture {
        Picture { w, h, px: vec![[0.0; 3]; w * h] }
    }

    pub fn half(&self) -> Picture {
        let mut out = Picture::new(self.w / 2, self.h / 2);
        for y in 0..out.h {
            for x in 0..out.w {
                let at = |i: usize, j: usize| self.px[(y * 2 + j) * self.w + x * 2 + i];
                let all = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
                out.px[y * out.w + x] =
                    [0, 1, 2].map(|c| all.iter().map(|p| p[c]).sum::<f32>() * 0.25);
            }
        }
        out
    }

    pub fn jpeg(&self, srgb: bool, quality: u8) -> Result<Vec<u8>, String> {
        let raw: Vec<u8> = self.px.iter().flat_map(|p| p.map(|c| stored(c, srgb))).collect();
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
            .encode(&raw, self.w as u32, self.h as u32, image::ExtendedColorType::Rgb8)
            .map_err(|e| e.to_string())?;
        Ok(out)
    }

    /// With how much of each place is there, 0 to 1.
    pub fn png(&self, alpha: &[f32], srgb: bool) -> Result<Vec<u8>, String> {
        use image::ImageEncoder;
        let raw: Vec<u8> = (self.px.iter().zip(alpha))
            .flat_map(|(p, a)| {
                let [r, g, b] = p.map(|c| stored(c, srgb));
                [r, g, b, stored(*a, false)]
            })
            .collect();
        let mut out = Vec::new();
        use image::codecs::png::{CompressionType, FilterType, PngEncoder};
        PngEncoder::new_with_quality(&mut out, CompressionType::Best, FilterType::Adaptive)
            .write_image(&raw, self.w as u32, self.h as u32, image::ExtendedColorType::Rgba8)
            .map_err(|e| e.to_string())?;
        Ok(out)
    }
}
