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

fn colors(size: usize, f: &dyn Fn(f64, f64) -> f64) -> Result<Vec<u8>, String> {
    let mut rgb = Vec::with_capacity(size * size * 3);
    for i in 0..size * size {
        let (x, y) = ((i % size) as f64 / size as f64, (i / size) as f64 / size as f64);
        // Stored as light is seen, not as it is measured.
        let c = f(x, y).clamp(0.0, 1.0).powf(1.0 / 2.2);
        rgb.extend([(c * 255.0 + 0.5) as u8; 3]);
    }
    png(&rgb, size as u32, size as u32)
}

/// The height of leather: small plates with creases between them.
fn hide(x: f64, y: f64, n: i64) -> f64 {
    let k = n as f64;
    let wob = clouds(v(x * 6.0, y * 6.0, 1.0), 2, 6) * 0.9 / k;
    let (a, b) = cells(x + wob, y + wob * 0.7, n, 7);
    smooth(0.0, 0.34, b - a) * 0.8 + clouds(v(x * 64.0, y * 64.0, 4.0), 2, 64) * 0.22
}

/// Leather, 55 mm to a picture.
pub(crate) fn leather() -> Result<Vec<u8>, String> {
    normals(512, 2.0, &|x, y| hide(x, y, 36))
}

/// Holes in rows, 4 to a picture of 18 mm, every other row between.
fn hole(x: f64, y: f64) -> f64 {
    let (a, b) = (x * 4.0, y * 4.0);
    let mut d = 9.0f64;
    for (ox, oy) in [(0.25, 0.25), (0.75, 0.75)] {
        let (dx, dy) = ((a - ox).rem_euclid(1.0), (b - oy).rem_euclid(1.0));
        let (dx, dy) = (dx.min(1.0 - dx), dy.min(1.0 - dy));
        d = d.min((dx * dx + dy * dy).sqrt());
    }
    // 1.1 mm wide.
    smooth(0.095, 0.150, d)
}

/// Leather with small holes: colour and normals.
pub(crate) fn perforated() -> Result<(Vec<u8>, Vec<u8>), String> {
    let color = colors(256, &|x, y| 0.06 + 0.94 * hole(x, y))?;
    let bumps = normals(256, 2.2, &|x, y| hole(x, y) * 1.0 + hide(x, y, 12) * 0.30)?;
    Ok((color, bumps))
}

/// How far from the seams of a quilt, 0 to 1, and how far along the
/// nearest seam.
fn quilt(x: f64, y: f64) -> (f64, f64) {
    let (a, b) = ((x + y).rem_euclid(1.0), (x - y).rem_euclid(1.0));
    let (da, db) = (a.min(1.0 - a) * 2.0, b.min(1.0 - b) * 2.0);
    if da < db { (da, x - y) } else { (db, x + y) }
}

/// Quilted leather, one diamond to a picture of 60 mm: colour and normals.
pub(crate) fn quilted() -> Result<(Vec<u8>, Vec<u8>), String> {
    let color = colors(512, &|x, y| {
        let (d, s) = quilt(x, y);
        let thread = 1.0 - smooth(0.026, 0.040, d);
        let dash = smooth(0.16, 0.24, (s * 9.0).rem_euclid(1.0).min(1.0 - (s * 9.0).rem_euclid(1.0)));
        let dip = 0.55 + 0.45 * smooth(0.03, 0.16, d);
        mix(dip, 1.0, thread * dash)
    })?;
    let bumps = normals(512, 5.0, &|x, y| {
        let (d, s) = quilt(x, y);
        let puff = (d.min(1.0) * std::f64::consts::FRAC_PI_2).sin().powf(0.62);
        let dash = smooth(0.16, 0.24, (s * 9.0).rem_euclid(1.0).min(1.0 - (s * 9.0).rem_euclid(1.0)));
        puff * 3.4 + (1.0 - smooth(0.0, 0.05, d)) * dash * 0.30 + hide(x, y, 39) * 0.10
    })?;
    Ok((color, bumps))
}

/// One stitch: a thread that comes up and goes under. Colour and normals.
pub(crate) fn stitch() -> Result<(Vec<u8>, Vec<u8>), String> {
    // Along it 0 to 1, across it 0 to 1.
    let thread = |x: f64, y: f64| -> f64 {
        let e = ((x - 0.5).abs() / 0.40).min(1.0);
        let w = 0.24 * (1.0 - e.powi(4)).max(0.0).sqrt();
        let d = (y - 0.5).abs();
        if w <= 0.0 { 0.0 } else { (1.0 - (d / w).powi(2)).max(0.0).sqrt() }
    };
    let color = colors(64, &|x, y| {
        let t = thread(x, y);
        let twist = 0.80 + 0.20 * ((x * 7.0 + y * 3.0) * std::f64::consts::TAU).sin();
        // Between the stitches lies the leather, in the shadow of the seam.
        if t > 0.02 { (0.55 + 0.45 * t) * twist } else { 0.03 }
    })?;
    let bumps = normals(64, 2.4, &|x, y| {
        thread(x, y) * (1.0 + 0.16 * ((x * 7.0 + y * 3.0) * std::f64::consts::TAU).sin())
    })?;
    Ok((color, bumps))
}

/// A sheet of round holes, 4 by 4 to a picture of 12 mm.
pub(crate) fn sieve() -> Result<(Vec<u8>, Vec<u8>), String> {
    let hole = |x: f64, y: f64| {
        let (a, b) = (x * 4.0, y * 4.0);
        let mut d = 9.0f64;
        for (ox, oy) in [(0.25, 0.25), (0.75, 0.75)] {
            let (dx, dy) = ((a - ox).rem_euclid(1.0), (b - oy).rem_euclid(1.0));
            let (dx, dy) = (dx.min(1.0 - dx), dy.min(1.0 - dy));
            d = d.min((dx * dx + dy * dy).sqrt());
        }
        smooth(0.200, 0.255, d)
    };
    Ok((colors(128, &|x, y| 0.02 + 0.98 * hole(x, y))?, normals(128, 1.6, &hole)?))
}

/// The webbing of a belt.
pub(crate) fn webbing() -> Result<Vec<u8>, String> {
    normals(128, 1.4, &|x, y| {
        let (a, b) = (x * 16.0, y * 12.0);
        let shift = if (a.floor() as i64).rem_euclid(2) == 0 { 0.0 } else { 0.5 };
        let hump = |t: f64| (t.rem_euclid(1.0) * std::f64::consts::PI).sin();
        hump(a) * 0.7 + hump(b + shift) * 0.5
    })
}

/// Wood: long fibres, rings that wave, small pores.
pub(crate) fn wood() -> Result<Vec<u8>, String> {
    colors(512, &|x, y| {
        let wave = clouds(v(x * 2.0, y * 3.0, 2.0), 3, 2) * 0.9;
        let ring = ((y * 9.0 + wave * 2.4) * std::f64::consts::TAU).sin() * 0.5 + 0.5;
        let fibre = noise(v(x * 8.0, y * 160.0, 6.0), 8);
        let pore = smooth(0.62, 0.80, noise(v(x * 24.0, y * 220.0, 11.0), 0));
        (0.30 + 0.62 * ring.powf(1.6)) * (0.82 + 0.18 * fibre) * (1.0 - 0.45 * pore)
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
