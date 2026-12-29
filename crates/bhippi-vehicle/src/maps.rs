//! Tiling pictures made by code: leather, plastic grain, carbon weave,
//! cloth. Each repeats without a seam.

use crate::bake::png;
use crate::math::*;

/// A height field, -1 to 1 and so on, over a square that repeats.
fn normals(size: usize, strength: f64, h: &dyn Fn(f64, f64) -> f64) -> Result<Vec<u8>, String> {
    let f: Vec<f64> = (0..size * size)
        .map(|i| h((i % size) as f64 / size as f64, (i / size) as f64 / size as f64))
        .collect();
    let at = |x: usize, y: usize| f[(y % size) * size + x % size];
    let mut rgb = Vec::with_capacity(size * size * 3);
    for y in 0..size {
        for x in 0..size {
            let dx = at(x + 1, y) - at(x + size - 1, y);
            let dy = at(x, y + 1) - at(x, y + size - 1);
            // Rows run down, green is up.
            let n = v(-dx * strength, dy * strength, 1.0).unit();
            rgb.extend([n.x, n.y, n.z].map(|c| ((c * 0.5 + 0.5) * 255.0 + 0.5) as u8));
        }
    }
    png(&rgb, size as u32, size as u32)
}

/// The distance to the nearest and the next of points strewn over cells.
fn cells(x: f64, y: f64, n: i64, seed: u64) -> (f64, f64) {
    let (px, py) = (x * n as f64, y * n as f64);
    let (cx, cy) = (px.floor() as i64, py.floor() as i64);
    let (mut a, mut b) = (9.0f64, 9.0f64);
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (ix, iy) = (cx + dx, cy + dy);
            let key = (ix.rem_euclid(n) as u64) << 32 | iy.rem_euclid(n) as u64;
            let mut c = Chance(seed ^ key.wrapping_mul(0x9E37_79B9));
            let (ox, oy) = (c.next(), c.next());
            let d = ((ix as f64 + ox - px).powi(2) + (iy as f64 + oy - py).powi(2)).sqrt();
            if d < a {
                b = a;
                a = d;
            } else if d < b {
                b = d;
            }
        }
    }
    (a, b)
}

/// Leather: small plates with creases between them.
pub(crate) fn leather() -> Result<Vec<u8>, String> {
    normals(256, 1.6, &|x, y| {
        let wob = clouds(v(x * 6.0, y * 6.0, 1.0), 2, 6) * 0.05;
        let (a, b) = cells(x + wob, y + wob, 26, 7);
        smooth(0.0, 0.32, b - a) * 0.8 + clouds(v(x * 32.0, y * 32.0, 4.0), 2, 32) * 0.35
    })
}

/// The grain of moulded plastic.
pub(crate) fn grain() -> Result<Vec<u8>, String> {
    normals(256, 1.3, &|x, y| {
        let (a, _) = cells(x, y, 44, 21);
        (1.0 - smooth(0.0, 0.75, a)) * 0.7 + clouds(v(x * 48.0, y * 48.0, 9.0), 2, 48) * 0.4
    })
}

/// Cloth: over and under.
pub(crate) fn cloth() -> Result<Vec<u8>, String> {
    let n = 32.0;
    normals(256, 1.4, &|x, y| {
        let (a, b) = (x * n, y * n);
        let over = ((a.floor() + b.floor()) as i64).rem_euclid(2) == 0;
        let hump = |t: f64| (t.fract() * std::f64::consts::PI).sin();
        if over { hump(a) * (0.6 + 0.4 * hump(b)) } else { hump(b) * (0.6 + 0.4 * hump(a)) }
    })
}

/// Which thread lies on top in a 2 by 2 twill, and where across it.
fn twill(x: f64, y: f64, n: f64) -> (bool, f64, f64) {
    let (a, b) = (x * n, y * n);
    let warp = ((a.floor() - b.floor()) as i64).rem_euclid(4) < 2;
    let (across, along) = if warp { (a.fract(), b) } else { (b.fract(), a) };
    (warp, across, along)
}

/// Carbon: colour and normals of a 2 by 2 twill of flat bundles.
pub(crate) fn carbon() -> Result<(Vec<u8>, Vec<u8>), String> {
    let size = 256usize;
    let n = 16.0;
    let mut rgb = Vec::with_capacity(size * size * 3);
    for i in 0..size * size {
        let (x, y) = ((i % size) as f64 / size as f64, (i / size) as f64 / size as f64);
        let (warp, across, _) = twill(x, y, n);
        let fibre = noise(v(if warp { x } else { y } * 256.0, 3.0, 2.0), 0);
        let edge = smooth(0.0, 0.10, across.min(1.0 - across));
        let c = (if warp { 0.62 } else { 0.40 }) * (0.75 + 0.25 * fibre) * (0.35 + 0.65 * edge);
        rgb.extend([(c * 255.0) as u8; 3]);
    }
    let color = png(&rgb, size as u32, size as u32)?;
    let bumps = normals(size, 1.1, &|x, y| {
        let (_, across, _) = twill(x, y, n);
        (across * std::f64::consts::PI).sin()
    })?;
    Ok((color, bumps))
}

/// Brushed or turned metal: fine lines all one way.
pub(crate) fn brushed() -> Result<Vec<u8>, String> {
    normals(256, 0.5, &|x, y| {
        noise(v(y * 128.0, x * 2.0, 5.0), 0) * 0.6 * smooth(0.0, 0.04, x.min(1.0 - x))
            + noise(v(y * 64.0, 1.0, 8.0), 64) * 0.5
    })
}
