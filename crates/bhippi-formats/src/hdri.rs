//! Studio HDRIs for image-based lighting.
//!
//! The 4K EXR originals (Poly Haven, CC0) are baked by `cargo xtask hdri`
//! into small equirectangular images in RGBE (Radiance) encoding, 512×256,
//! about 0.5 MB each, which ship with the app. At load the renderer builds
//! a mip chain (blurrier levels for rougher reflections) and the nine
//! spherical-harmonic coefficients of diffuse lighting.

use std::f32::consts::PI;

/// The built-in lighting set: (file stem, label).
pub const BUILT_IN: &[(&str, &str)] = &[
    ("studio_small_09", "Soft studio"),
    ("ferndale_studio_11", "Bright studio"),
    ("historic_cloister_passage", "Daylight"),
];

/// Size of the baked image.
pub const BAKED_W: usize = 512;
pub const BAKED_H: usize = 256;

/// A linear-light RGB equirectangular image.
#[derive(Clone)]
pub struct Equirect {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<[f32; 3]>,
}

impl Equirect {
    /// Loads an OpenEXR file (any channel layout with R, G, B).
    pub fn from_exr(path: &std::path::Path) -> Result<Self, String> {
        use exr::prelude::*;
        let image = read_first_rgba_layer_from_file(
            path,
            |res, _| (res.width(), res.height(), vec![[0.0f32; 3]; res.width() * res.height()]),
            |(w, _, px), pos, (r, g, b, _a): (f32, f32, f32, f32)| {
                px[pos.y() * *w + pos.x()] = [r, g, b];
            },
        )
        .map_err(|e| format!("{}: {e}", path.display()))?;
        let (width, height, rgb) = image.layer_data.channel_data.pixels;
        Ok(Self { width, height, rgb })
    }

    /// Box-filtered downsample to `w × h` (both dividing evenly is not
    /// required: each target pixel averages the source pixels it covers).
    pub fn resized(&self, w: usize, h: usize) -> Self {
        let mut rgb = vec![[0.0f32; 3]; w * h];
        for y in 0..h {
            let (y0, y1) =
                (y * self.height / h, ((y + 1) * self.height / h).max(y * self.height / h + 1));
            for x in 0..w {
                let (x0, x1) =
                    (x * self.width / w, ((x + 1) * self.width / w).max(x * self.width / w + 1));
                let mut sum = [0.0f32; 3];
                let mut n = 0.0;
                for sy in y0..y1.min(self.height) {
                    for sx in x0..x1.min(self.width) {
                        let p = self.rgb[sy * self.width + sx];
                        if p.iter().all(|c| c.is_finite()) {
                            sum = [sum[0] + p[0], sum[1] + p[1], sum[2] + p[2]];
                            n += 1.0;
                        }
                    }
                }
                rgb[y * w + x] =
                    if n > 0.0 { [sum[0] / n, sum[1] / n, sum[2] / n] } else { [0.0; 3] };
            }
        }
        Self { width: w, height: h, rgb }
    }

    /// RGBE bytes (4 per pixel).
    pub fn to_rgbe(&self) -> Vec<u8> {
        self.rgb.iter().flat_map(|p| rgbe_encode(*p)).collect()
    }

    pub fn from_rgbe(width: usize, height: usize, bytes: &[u8]) -> Self {
        let rgb = bytes.as_chunks::<4>().0.iter().map(|c| rgbe_decode(*c)).collect();
        Self { width, height, rgb }
    }

    /// Spherical-harmonic (order 2) coefficients of the irradiance this
    /// environment casts on a diffuse surface, already convolved with the
    /// cosine lobe and divided by π, so `irradiance(n)` is the diffuse light
    /// directly (Ramamoorthi & Hanrahan 2001).
    pub fn irradiance_sh(&self) -> [[f32; 3]; 9] {
        let mut sh = [[0.0f32; 3]; 9];
        let mut weight = 0.0f32;
        for y in 0..self.height {
            let theta = (y as f32 + 0.5) / self.height as f32 * PI;
            let solid = theta.sin() * (PI / self.height as f32) * (2.0 * PI / self.width as f32);
            for x in 0..self.width {
                let phi = (x as f32 + 0.5) / self.width as f32 * 2.0 * PI;
                let d = direction(phi, theta);
                let basis = sh_basis(d);
                let c = self.rgb[y * self.width + x];
                for (k, b) in basis.iter().enumerate() {
                    for ch in 0..3 {
                        sh[k][ch] += c[ch] * b * solid;
                    }
                }
                weight += solid;
            }
        }
        // Normalise the solid angle to exactly 4π, then convolve.
        let fix = 4.0 * PI / weight.max(1e-6);
        let band = [
            PI,
            2.0 * PI / 3.0,
            2.0 * PI / 3.0,
            2.0 * PI / 3.0,
            PI / 4.0,
            PI / 4.0,
            PI / 4.0,
            PI / 4.0,
            PI / 4.0,
        ];
        for (k, coeff) in sh.iter_mut().enumerate() {
            for c in coeff.iter_mut() {
                *c *= fix * band[k] / PI;
            }
        }
        sh
    }

    /// A blurred copy for rough reflections: each pixel averages a window
    /// `radius` pixels wide (wrapping horizontally), twice (≈ Gaussian).
    pub fn blurred(&self, radius: usize) -> Self {
        let mut out = self.clone();
        for _ in 0..2 {
            out = out.blur_pass(radius);
        }
        out
    }

    fn blur_pass(&self, r: usize) -> Self {
        let (w, h) = (self.width, self.height);
        let mut tmp = vec![[0.0f32; 3]; w * h];
        for y in 0..h {
            for x in 0..w {
                let mut s = [0.0f32; 3];
                for k in 0..=2 * r {
                    let sx = (x + w * 4 + k - r) % w;
                    let p = self.rgb[y * w + sx];
                    s = [s[0] + p[0], s[1] + p[1], s[2] + p[2]];
                }
                let n = (2 * r + 1) as f32;
                tmp[y * w + x] = [s[0] / n, s[1] / n, s[2] / n];
            }
        }
        let mut out = vec![[0.0f32; 3]; w * h];
        for y in 0..h {
            for x in 0..w {
                let mut s = [0.0f32; 3];
                let mut n = 0.0;
                for k in 0..=2 * r {
                    let sy = y as isize + k as isize - r as isize;
                    if (0..h as isize).contains(&sy) {
                        let p = tmp[sy as usize * w + x];
                        s = [s[0] + p[0], s[1] + p[1], s[2] + p[2]];
                        n += 1.0;
                    }
                }
                out[y * w + x] = [s[0] / n, s[1] / n, s[2] / n];
            }
        }
        Self { width: w, height: h, rgb: out }
    }
}

/// Equirectangular angles to a direction, Y up (φ around Y, θ from +Y).
fn direction(phi: f32, theta: f32) -> [f32; 3] {
    [theta.sin() * phi.cos(), theta.cos(), theta.sin() * phi.sin()]
}

fn sh_basis(d: [f32; 3]) -> [f32; 9] {
    let (x, y, z) = (d[0], d[1], d[2]);
    [
        0.282_095,
        0.488_603 * y,
        0.488_603 * z,
        0.488_603 * x,
        1.092_548 * x * y,
        1.092_548 * y * z,
        0.315_392 * (3.0 * z * z - 1.0),
        1.092_548 * x * z,
        0.546_274 * (x * x - y * y),
    ]
}

/// Evaluates SH irradiance in direction `n` (for tests and the CPU preview).
pub fn sh_eval(sh: &[[f32; 3]; 9], n: [f32; 3]) -> [f32; 3] {
    let b = sh_basis(n);
    let mut out = [0.0f32; 3];
    for k in 0..9 {
        for c in 0..3 {
            out[c] += sh[k][c] * b[k];
        }
    }
    out.map(|v| v.max(0.0))
}

fn rgbe_encode(c: [f32; 3]) -> [u8; 4] {
    let m = c[0].max(c[1]).max(c[2]);
    if m.is_nan() || m <= 1e-32 || !m.is_finite() {
        return [0, 0, 0, 0];
    }
    let e = m.log2().floor() as i32 + 1;
    let scale = 256.0 / 2f32.powi(e);
    [
        (c[0] * scale).clamp(0.0, 255.0) as u8,
        (c[1] * scale).clamp(0.0, 255.0) as u8,
        (c[2] * scale).clamp(0.0, 255.0) as u8,
        (e + 128).clamp(0, 255) as u8,
    ]
}

fn rgbe_decode(b: [u8; 4]) -> [f32; 3] {
    if b[3] == 0 {
        return [0.0; 3];
    }
    let f = 2f32.powi(i32::from(b[3]) - 128 - 8);
    [(f32::from(b[0]) + 0.5) * f, (f32::from(b[1]) + 0.5) * f, (f32::from(b[2]) + 0.5) * f]
}

/// The baked file: "BHDR", width, height (u32 LE), then RGBE pixels.
pub fn encode_baked(e: &Equirect) -> Vec<u8> {
    let mut out = b"BHDR".to_vec();
    out.extend_from_slice(&(e.width as u32).to_le_bytes());
    out.extend_from_slice(&(e.height as u32).to_le_bytes());
    out.extend(e.to_rgbe());
    out
}

pub fn decode_baked(bytes: &[u8]) -> Result<Equirect, String> {
    if bytes.len() < 12 || &bytes[..4] != b"BHDR" {
        return Err("not a baked HDRI".into());
    }
    let w = u32::from_le_bytes(bytes[4..8].try_into().expect("4")) as usize;
    let h = u32::from_le_bytes(bytes[8..12].try_into().expect("4")) as usize;
    if bytes.len() != 12 + w * h * 4 {
        return Err("baked HDRI has the wrong size".into());
    }
    Ok(Equirect::from_rgbe(w, h, &bytes[12..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgbe_round_trips_within_a_percent() {
        for c in [[1.0, 0.5, 0.25], [120.0, 3.0, 0.01], [0.001, 0.002, 0.003]] {
            let d = rgbe_decode(rgbe_encode(c));
            let m = c[0].max(c[1]).max(c[2]);
            for i in 0..3 {
                assert!((d[i] - c[i]).abs() <= m * 0.01, "{c:?} -> {d:?}");
            }
        }
    }

    #[test]
    fn a_uniform_sky_lights_every_direction_equally() {
        let e = Equirect { width: 64, height: 32, rgb: vec![[1.0, 1.0, 1.0]; 64 * 32] };
        let sh = e.irradiance_sh();
        for n in [[0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, -1.0, 0.0]] {
            let v = sh_eval(&sh, n);
            assert!((v[0] - 1.0).abs() < 0.03, "{n:?} -> {v:?}");
        }
    }

    #[test]
    fn baked_files_round_trip() {
        let e = Equirect { width: 4, height: 2, rgb: vec![[0.5, 1.0, 2.0]; 8] };
        let back = decode_baked(&encode_baked(&e)).unwrap();
        assert_eq!((back.width, back.height), (4, 2));
        assert!((back.rgb[3][2] - 2.0).abs() < 0.02);
    }
}
