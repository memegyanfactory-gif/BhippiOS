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
        let dash =
            smooth(0.16, 0.24, (s * 9.0).rem_euclid(1.0).min(1.0 - (s * 9.0).rem_euclid(1.0)));
        let dip = 0.55 + 0.45 * smooth(0.03, 0.16, d);
        mix(dip, 1.0, thread * dash)
    })?;
    let bumps = normals(512, 5.0, &|x, y| {
        let (d, s) = quilt(x, y);
        let puff = (d.min(1.0) * std::f64::consts::FRAC_PI_2).sin().powf(0.62);
        let dash =
            smooth(0.16, 0.24, (s * 9.0).rem_euclid(1.0).min(1.0 - (s * 9.0).rem_euclid(1.0)));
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
        // The rings of summer and winter, cut along the trunk: long, nearly
        // straight lines, close together and further apart.
        let ring = ((y * 14.0 + wave * 0.85) * std::f64::consts::TAU).sin() * 0.5 + 0.5;
        let broad = clouds(v(x * 1.0, y * 6.0, 5.0), 2, 1);
        let fibre = noise(v(x * 8.0, y * 160.0, 6.0), 8);
        let pore = smooth(0.62, 0.80, noise(v(x * 24.0, y * 220.0, 11.0), 0));
        (0.50 + 0.26 * ring.powf(1.8) + 0.22 * broad) * (0.80 + 0.20 * fibre) * (1.0 - 0.38 * pore)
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

/// What draws a relief, as a PNG.
pub(crate) type Drawn = fn() -> Result<Vec<u8>, String>;

/// Reliefs for the skin of large vehicles, by their name in a settings file:
/// the picture, and how many metres it covers.
pub(crate) fn skin(name: &str) -> Option<(f64, Drawn)> {
    Some(match name {
        "rivets" => (1.2, rivets),
        "flush" => (1.2, flush),
        "plates" => (8.0, plates),
        "cast" => (0.5, cast),
        "tread" => (0.12, tread),
        "corrugated" => (0.28, corrugated),
        "planks" => (1.2, planks),
        "tiles" => (0.9, tiles),
        "panels" => (4.0, panels),
        "canvas" => (0.32, canvas),
        "grip" => (0.25, grip),
        "net" => (0.36, net),
        "rope" => (0.16, rope),
        _ => return None,
    })
}

pub(crate) const SKINS: &str =
    "rivets, flush, plates, cast, tread, corrugated, planks, tiles, panels, canvas, grip, net, rope";

/// Heights in metres over a square `wide` metres across.
fn relief(size: usize, wide: f64, h: &dyn Fn(f64, f64) -> f64) -> Result<Vec<u8>, String> {
    normals(size, size as f64 / (2.0 * wide), &|x, y| h(x * wide, y * wide))
}

/// How far from the nearest line of a set `step` apart.
fn from_line(x: f64, step: f64) -> f64 {
    let d = x.rem_euclid(step);
    d.min(step - d)
}

/// Clouds that repeat over `wide` metres, with `n` of them across.
fn waves(x: f64, y: f64, wide: f64, n: usize, octaves: usize, seed: f64) -> f64 {
    let k = n as f64 / wide;
    clouds(v(x * k, y * k, seed), octaves as _, n as _)
}

/// Aluminium sheet over a frame: where its joints are, how far the next
/// rivet is, and how it waves between the stringers.
fn sheet(x: f64, y: f64) -> (f64, f64, f64) {
    // Sheets of 1.2 by 0.6 m, every other row half a sheet further.
    let xs = x + (y / 0.6).floor() * 0.6;
    let (jx, jy) = (from_line(xs, 1.2), from_line(y, 0.6));
    let joint = |d: f64| -0.0009 * (1.0 - smooth(0.0007, 0.0020, d));
    // Beside every joint and along the stringers between.
    let mut dot = 9.0f64;
    for (across, along) in
        [(jx - 0.012, y), (jy - 0.012, x), (from_line(y, 0.15), x), (from_line(xs, 0.4), y)]
    {
        let a = from_line(along + 0.015, 0.030);
        dot = dot.min((across * across + a * a).sqrt());
    }
    // Held down by the stringers, a little out between them.
    let out = (from_line(y, 0.15) / 0.075).min(1.0) * (from_line(xs, 0.4) / 0.2).min(1.0);
    let wave = 0.00075 * out.sqrt() * (0.6 + 0.8 * waves(x, y, 1.2, 4, 2, 3.0));
    (joint(jx) + joint(jy), dot, wave)
}

/// With round-headed rivets.
fn rivets() -> Result<Vec<u8>, String> {
    relief(2048, 1.2, &|x, y| {
        let (joint, dot, wave) = sheet(x, y);
        let head = (1.0 - (dot / 0.0040).powi(2)).max(0.0).sqrt() * 0.0010;
        // The metal is drawn in a little round each.
        joint + wave + head - 0.00025 * (1.0 - smooth(0.004, 0.011, dot))
    })
}

/// With rivets sunk flush, as on anything fast.
fn flush() -> Result<Vec<u8>, String> {
    relief(2048, 1.2, &|x, y| {
        let (joint, dot, wave) = sheet(x, y);
        joint + wave * 0.6 - 0.00030 * (1.0 - smooth(0.0004, 0.0012, (dot - 0.0032).abs()))
    })
}

/// A ship's side: plates welded together, pressed in between the frames.
fn plates() -> Result<Vec<u8>, String> {
    relief(2048, 8.0, &|x, y| {
        let row = (y / 2.0).floor();
        let xs = x + row * 2.7;
        let (jx, jy) = (from_line(xs, 8.0), from_line(y, 2.0));
        let bead = |d: f64| 0.0040 * (1.0 - smooth(0.004, 0.016, d));
        let (fx, fy) = (from_line(x, 0.8) / 0.4, from_line(y, 2.0) / 1.0);
        let dent = (fx.min(1.0) * std::f64::consts::FRAC_PI_2).sin()
            * (fy.min(1.0) * std::f64::consts::FRAC_PI_2).sin();
        let much = 0.6 + 1.1 * waves(x, y, 8.0, 5, 2, 9.0);
        bead(jx) + bead(jy) - 0.0100 * dent * much
    })
}

/// Rolled and cast armour: rough all over, here and there a hollow.
fn cast() -> Result<Vec<u8>, String> {
    relief(1024, 0.5, &|x, y| {
        let rough = waves(x, y, 0.5, 90, 3, 1.0) * 0.00055 + waves(x, y, 0.5, 24, 3, 5.0) * 0.0011;
        let (a, _) = cells(x / 0.5, y / 0.5, 22, 5);
        rough - 0.0006 * (1.0 - smooth(0.05, 0.22, a))
    })
}

/// Chequer plate: raised lozenges, every other one across.
fn tread() -> Result<Vec<u8>, String> {
    relief(512, 0.12, &|x, y| {
        let mut top = 0.0f64;
        for (i, j) in (-1..=4).flat_map(|i| (-1..=4).map(move |j| (i, j))) {
            let (cx, cy) = ((f64::from(i) + 0.5) * 0.030, (f64::from(j) + 0.5) * 0.030);
            let (dx, dy) = (x - cx, y - cy);
            let s = if (i + j) % 2 == 0 { 1.0 } else { -1.0 };
            let half = std::f64::consts::FRAC_1_SQRT_2;
            let (a, b) = ((dx + dy * s) * half, (dy - dx * s) * half);
            let d = (a / 0.0135).powi(2) + (b / 0.0042).powi(2);
            top = top.max(1.0 - smooth(0.55, 1.05, d));
        }
        top * 0.0013
    })
}

/// The walls of a shipping container.
fn corrugated() -> Result<Vec<u8>, String> {
    relief(256, 0.28, &|x, _| {
        let d = from_line(x, 0.28);
        0.030 * smooth(0.036, 0.104, d)
    })
}

/// Planks with caulked seams between them, as on a ship's deck.
fn planks() -> Result<Vec<u8>, String> {
    relief(1024, 1.2, &|x, y| {
        let k = (y / 0.06).floor();
        let (seam, butt) = (from_line(y, 0.06), from_line(x + k * 0.37 * 1.2, 1.2));
        let gap = 1.0 - smooth(0.0016, 0.0032, seam.min(butt));
        let fibre = clouds(v(x * 14.0 / 1.2, y * 220.0 / 1.2, k), 2, 1) * 0.00016;
        fibre - 0.0009 * gap
    })
}

/// Heat-shield tiles, none quite level with the next.
fn tiles() -> Result<Vec<u8>, String> {
    relief(1024, 0.9, &|x, y| {
        let s = 0.15;
        let (i, j) = ((x / s).floor() as i64 % 6, (y / s).floor() as i64 % 6);
        let mut c = Chance((i * 7919 + j * 104_729 + 11) as u64);
        let (tx, ty, up) = (c.next() - 0.5, c.next() - 0.5, c.next());
        let (u, w) = (x.rem_euclid(s) / s - 0.5, y.rem_euclid(s) / s - 0.5);
        let gap = 1.0 - smooth(0.0010, 0.0030, from_line(x, s).min(from_line(y, s)));
        up * 0.0004 + (tx * u + ty * w) * 0.0013 - 0.0030 * gap
            + waves(x, y, 0.9, 120, 2, 2.0) * 0.00006
    })
}

/// Spacecraft plating: plates of many sizes at different heights, grooves,
/// vents and rows of bolts.
fn panels() -> Result<Vec<u8>, String> {
    // A square cut in two again and again.
    fn cut(x: f64, y: f64) -> ([f64; 4], u64) {
        let (mut b, mut key, mut size) = ([0.0, 0.0, 4.0, 4.0], 77u64, 4.0f64);
        for step in 0..9 {
            let mut c = Chance(key);
            let (a, stop) = (0.3 + 0.4 * c.next(), c.next());
            if size < 0.24 || (step > 4 && stop < 0.30) {
                break;
            }
            let wide = if (b[2] - b[0]) >= (b[3] - b[1]) { 0 } else { 1 };
            // Cuts lie on a raster of 4 cm.
            let at = ((mix(b[wide], b[wide + 2], a)) / 0.04).round() * 0.04;
            let far = if wide == 0 { x } else { y };
            if far < at {
                b[wide + 2] = at;
                key = key.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            } else {
                b[wide] = at;
                key = key.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(9);
            }
            size = (b[2] - b[0]).max(b[3] - b[1]);
        }
        (b, key)
    }
    relief(2048, 4.0, &|x, y| {
        let (b, key) = cut(x.clamp(0.0, 3.9999), y.clamp(0.0, 3.9999));
        let mut c = Chance(key ^ 0x51ED);
        let (up, what) = (c.next(), c.next());
        let d = (x - b[0]).min(b[2] - x).min(y - b[1]).min(b[3] - y);
        let edge = smooth(0.004, 0.011, d);
        let mut h = up * 0.009 * edge - 0.008 * (1.0 - smooth(0.0, 0.005, d));
        let (w, t) = (b[2] - b[0], b[3] - b[1]);
        if what < 0.16 && w.min(t) > 0.20 && d > 0.05 {
            // Slats of a vent.
            let across = if w > t { x - b[0] } else { y - b[1] };
            h -= 0.014 * smooth(0.006, 0.010, from_line(across, 0.04)) * smooth(0.05, 0.056, d);
        } else if what < 0.55 {
            // Bolts along the edge.
            let (ex, ey) = ((x - b[0]).min(b[2] - x), (y - b[1]).min(b[3] - y));
            let (off, along) = if ex < ey { (ex, y - b[1]) } else { (ey, x - b[0]) };
            let r = ((off - 0.024).powi(2) + from_line(along + 0.02, 0.08).powi(2)).sqrt();
            h += 0.0024 * (1.0 - smooth(0.005, 0.008, r));
        }
        h
    })
}

/// Doped fabric over ribs: a tape over each, stitches, the weave.
fn canvas() -> Result<Vec<u8>, String> {
    relief(1024, 0.32, &|x, y| {
        let d = from_line(x, 0.32);
        let sag = -0.0022 * (d / 0.16).min(1.0).powf(0.8);
        let tape = 0.0004 * (1.0 - smooth(0.018, 0.0195, d));
        let stitch = 0.0009
            * (1.0 - smooth(0.0010, 0.0026, d))
            * smooth(0.10, 0.25, from_line(y, 0.04) / 0.02);
        let weave = ((x * 1200.0).sin() * (y * 1200.0).sin()) * 0.000012;
        sag + tape + stitch + weave
    })
}

/// Rough paint one can walk on.
fn grip() -> Result<Vec<u8>, String> {
    relief(512, 0.25, &|x, y| {
        let (a, _) = cells(x / 0.25, y / 0.25, 70, 3);
        0.0011 * (1.0 - smooth(0.10, 0.46, a)) + waves(x, y, 0.25, 16, 2, 7.0) * 0.0009
    })
}

/// Netting of knotted twine that lies in folds, 6 cm to a mesh.
fn net() -> Result<Vec<u8>, String> {
    relief(1024, 0.36, &|x, y| {
        let twine = |d: f64| (1.0 - (d / 0.0036).powi(2)).max(0.0).sqrt();
        let layer = |x: f64, y: f64| {
            let (a, b) = (from_line(x + y, 0.06), from_line(x - y, 0.06));
            let knot = 0.0016 * (1.0 - smooth(0.004, 0.0075, a.max(b)));
            0.0044 * twine(a).max(twine(b)) + knot
        };
        // A second layer shows through the meshes of the first.
        let under = layer(x + 0.023, y + 0.011) - 0.004;
        let folds = waves(x, y, 0.36, 3, 2, 5.0) * 0.011;
        layer(x, y).max(under) + folds
    })
}

/// Rope wound side by side, 2 cm thick, three strands to a rope.
fn rope() -> Result<Vec<u8>, String> {
    relief(512, 0.16, &|x, y| {
        let d = from_line(y, 0.02);
        let round = (1.0 - ((0.01 - d) / 0.0101).powi(2)).max(0.0).sqrt();
        let strand = from_line(x + (y / 0.02).floor() * 0.007 + y * 0.8, 0.02) / 0.01;
        round * (0.0085 + 0.0020 * strand.min(1.0).powf(0.6))
    })
}

/// A ship's teak deck, 1.2 m to a picture: the colour of its planks.
pub(crate) fn deck() -> Result<Vec<u8>, String> {
    colors(1024, &|x, y| {
        let (x, y) = (x * 1.2, y * 1.2);
        let k = (y / 0.06).floor();
        let shift = x + k * 0.37 * 1.2;
        let (seam, butt) = (from_line(y, 0.06), from_line(shift, 1.2));
        let gap = 1.0 - smooth(0.0016, 0.0030, seam.min(butt));
        let mut c = Chance((k as u64) * 977 + 5);
        let tone = 0.74 + 0.26 * c.next();
        let fibre = 0.86 + 0.28 * clouds(v(x * 14.0 / 1.2, y * 220.0 / 1.2, k), 3, 1);
        mix(tone * fibre, 0.035, gap)
    })
}

/// Crumpled film: smooth facets that meet in creases.
pub(crate) fn foil() -> Result<Vec<u8>, String> {
    // A fold is where a slow wave changes its sign.
    let fold = |x: f64, y: f64, n: usize, seed: f64| {
        (noise(v(x * n as f64, y * n as f64, seed), n as i64) - 0.5).abs() / n as f64
    };
    relief(1024, 0.8, &|x, y| {
        let (x, y) = (x / 0.8, y / 0.8);
        // Bent a little, so that no fold runs along the picture's grid.
        let (x, y) = (
            x + (noise(v(x * 5.0, y * 5.0, 3.5), 5) - 0.5) * 0.10,
            y + (noise(v(x * 5.0, y * 5.0, 8.5), 5) - 0.5) * 0.10,
        );
        (fold(x, y, 6, 1.5) * 1.1 + fold(x, y, 11, 4.5) + fold(x, y, 23, 7.5) * 0.9) * 0.42
    })
}

/// Solar cells: dark blue, silver lines between and across them.
pub(crate) fn solar() -> Result<Vec<u8>, String> {
    let size = 512usize;
    let mut rgb = Vec::with_capacity(size * size * 3);
    for i in 0..size * size {
        let (x, y) = ((i % size) as f64 / size as f64, (i / size) as f64 / size as f64);
        // 4 by 4 cells of 16 cm, their corners cut.
        let (u, w) = ((x * 4.0).fract() - 0.5, (y * 4.0).fract() - 0.5);
        let gap = 0.484 - u.abs().max(w.abs());
        let corner = 0.90 - (u.abs() + w.abs());
        let cell = smooth(-0.004, 0.004, gap.min(corner));
        let bar = 1.0 - smooth(0.007, 0.012, from_line(u + 0.5 + 0.1667, 0.3333));
        let hair = 1.0 - smooth(0.0025, 0.006, from_line(w + 0.5, 0.0385));
        let mut c = Chance(((x * 4.0) as u64) * 31 + ((y * 4.0) as u64) * 7 + 3);
        let tone = 0.85 + 0.3 * c.next();
        let blue = [0.006 * tone, 0.014 * tone, 0.060 * tone];
        let line = (bar + hair * 0.22).min(1.0);
        for (k, b) in blue.iter().enumerate() {
            let on = mix(*b, 0.55, line);
            let c = mix([0.62, 0.63, 0.64][k], on, cell);
            rgb.push((c.powf(1.0 / 2.2) * 255.0 + 0.5) as u8);
        }
    }
    png(&rgb, size as u32, size as u32)
}
