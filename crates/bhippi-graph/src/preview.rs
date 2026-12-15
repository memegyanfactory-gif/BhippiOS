//! A small CPU picture of a graph's result: orthographic, lit from one
//! side, coloured by the material's base colour. Used by the node editor's
//! preview and by golden-image tests; not the engine's renderer.

use std::sync::Arc;

use crate::eval::Outcome;
use crate::value::{Geometry, Value, normalize};

/// An RGBA8 picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Draws `out` seen from above at `tilt` degrees (90: straight down).
pub fn render(out: &Outcome, width: u32, height: u32, tilt: f32) -> Picture {
    let g = &out.geometry;
    let t = tilt.to_radians();
    let up = [0.0, t.cos(), -t.sin()];
    let toward = [0.0, t.sin(), t.cos()];
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let proj: Vec<[f32; 3]> =
        g.points.iter().map(|p| [p[0], dot(*p, up), dot(*p, toward)]).collect();
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for p in &proj {
        lo = [lo[0].min(p[0]), lo[1].min(p[1])];
        hi = [hi[0].max(p[0]), hi[1].max(p[1])];
    }
    let span = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-6) * 1.05;
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let s = width.min(height) as f32 / span;
    let to_px = |p: [f32; 3]| {
        [(p[0] - c[0]) * s + width as f32 / 2.0, height as f32 / 2.0 - (p[1] - c[1]) * s, p[2]]
    };
    let light = normalize([-0.4, 0.8, 0.45]);
    let mut depth = vec![f32::MIN; (width * height) as usize];
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    for px in rgba.chunks_mut(4) {
        px.copy_from_slice(&[24, 26, 30, 255]);
    }
    let base = out.material.as_ref().map(|m| m.base_color.clone());
    let has_uv = g.uvs.len() == g.points.len();
    for f in &g.faces {
        let n = g.face_normal(f);
        let lit = dot(n, light).abs() * 0.75 + 0.25;
        for k in 1..f.len().saturating_sub(1) {
            let ids = [f[0], f[k], f[k + 1]];
            let [a, b, cc] = ids.map(|i| to_px(proj[i as usize]));
            let area = (b[0] - a[0]) * (cc[1] - a[1]) - (b[1] - a[1]) * (cc[0] - a[0]);
            if area.abs() < 1e-9 {
                continue;
            }
            let x0 = a[0].min(b[0]).min(cc[0]).floor().max(0.0) as u32;
            let x1 = (a[0].max(b[0]).max(cc[0]).ceil() as u32).min(width.saturating_sub(1));
            let y0 = a[1].min(b[1]).min(cc[1]).floor().max(0.0) as u32;
            let y1 = (a[1].max(b[1]).max(cc[1]).ceil() as u32).min(height.saturating_sub(1));
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let w0 = ((b[0] - px) * (cc[1] - py) - (b[1] - py) * (cc[0] - px)) / area;
                    let w1 = ((cc[0] - px) * (a[1] - py) - (cc[1] - py) * (a[0] - px)) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                        continue;
                    }
                    let z = a[2] * w0 + b[2] * w1 + cc[2] * w2;
                    let i = (y * width + x) as usize;
                    if z <= depth[i] {
                        continue;
                    }
                    depth[i] = z;
                    let col = match (&base, has_uv) {
                        (Some(t), true) => {
                            let [ua, ub, uc] = ids.map(|i| g.uvs[i as usize]);
                            let u = ua[0] * w0 + ub[0] * w1 + uc[0] * w2;
                            let v = ua[1] * w0 + ub[1] * w1 + uc[1] * w2;
                            t.sample(u, v)
                        }
                        (Some(t), false) => t.sample(0.5, 0.5),
                        _ => [0.75, 0.75, 0.75, 1.0],
                    };
                    for ch in 0..3 {
                        rgba[i * 4 + ch] = (to_srgb(col[ch] * lit) * 255.0).round() as u8;
                    }
                }
            }
        }
    }
    Picture { width, height, rgba }
}

fn to_srgb(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if x <= 0.003_130_8 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 }
}

impl Picture {
    /// Saves the picture as a PNG.
    pub fn save_png(&self, path: &std::path::Path) -> Result<(), String> {
        image::save_buffer(
            path,
            &self.rgba,
            self.width,
            self.height,
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|e| e.to_string())
    }
}

impl Picture {
    /// The picture as PNG bytes.
    pub fn png(&self) -> Result<Vec<u8>, String> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::write_buffer_with_format(
            &mut out,
            &self.rgba,
            self.width,
            self.height,
            image::ExtendedColorType::Rgba8,
            image::ImageFormat::Png,
        )
        .map_err(|e| e.to_string())?;
        Ok(out.into_inner())
    }
}

/// A picture of one value on a link: geometry as it looks, points as dots
/// from above, a texture flat, a material on a sphere. `None` for numbers.
pub fn of_value(v: &Value, width: u32, height: u32) -> Option<Picture> {
    Some(match v {
        Value::Geometry(g) => {
            render(&Outcome { geometry: g.clone(), material: None }, width, height, 50.0)
        }
        Value::Points(p) => {
            // A small flat square per point, sized to the spread.
            let mut g = Geometry::default();
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for q in &p.points {
                for k in 0..3 {
                    lo[k] = lo[k].min(q.position[k]);
                    hi[k] = hi[k].max(q.position[k]);
                }
            }
            let r = ((hi[0] - lo[0]).max(hi[2] - lo[2]) * 0.004).max(1e-3);
            for q in &p.points {
                let [x, y, z] = q.position;
                let a = g.points.len() as u32;
                g.points.extend([
                    [x - r, y, z - r],
                    [x - r, y, z + r],
                    [x + r, y, z + r],
                    [x + r, y, z - r],
                ]);
                g.faces.push(vec![a, a + 1, a + 2, a + 3]);
            }
            render(&Outcome { geometry: Arc::new(g), material: None }, width, height, 90.0)
        }
        Value::Texture(t) => {
            let side = width.min(height);
            let colour = t.pixels.iter().any(|p| p[0] != p[1] || p[1] != p[2]);
            let mut rgba = Vec::with_capacity((side * side * 4) as usize);
            for y in 0..side {
                for x in 0..side {
                    let p =
                        t.sample((x as f32 + 0.5) / side as f32, (y as f32 + 0.5) / side as f32);
                    for c in &p[..3] {
                        // Colours as seen; greys (heights, masks) as numbers.
                        let v = if colour { to_srgb(*c) } else { c.clamp(0.0, 1.0) };
                        rgba.push((v * 255.0).round() as u8);
                    }
                    rgba.push(255);
                }
            }
            Picture { width: side, height: side, rgba }
        }
        Value::Material(m) => {
            let ball = crate::nodes::geometry::uv_sphere(1.0, 64, 32);
            render(
                &Outcome { geometry: Arc::new(ball), material: Some(m.clone()) },
                width,
                height,
                20.0,
            )
        }
        _ => return None,
    })
}
