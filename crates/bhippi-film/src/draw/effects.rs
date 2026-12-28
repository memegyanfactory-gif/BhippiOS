//! What is done to a picture as a whole: the effects of the table
//! (`bhippi_video::table::EFFECTS`), one after the other.
//!
//! They look the same in every size, because everything is measured in
//! heights of the picture. The processor does them: so the preview does not
//! wait for a graphics card that is busy with something else, and the
//! finished video is made with the very same sums.

use std::f64::consts::TAU;
use std::sync::OnceLock;

use bhippi_video::seen::Fx;

use super::pixel::{THERE, byte, colours, part, whole};
use super::sheet::Sheet;
use super::soft;
use super::stretch::{between, mix, stretched};
use crate::wide::wide;

/// Does the picture change from moment to moment although nothing else does?
pub fn moves(effects: &[Fx]) -> bool {
    effects.iter().any(|e| match e {
        Fx::Known { info, .. } => matches!(info.id, "grain" | "leak" | "shake" | "wave"),
        Fx::Own { .. } => true,
    })
}

/// It has no points or edges of its own: made small and shown large it looks
/// the same.
pub fn is_soft(effect: &Fx) -> bool {
    match effect {
        Fx::Known { info, .. } => {
            matches!(info.id, "glow" | "blur" | "vignette" | "spot" | "leak" | "flip" | "mirror")
        }
        Fx::Own { .. } => false,
    }
}

/// Does what the list says, from the top. `now` in seconds of the clip.
pub fn apply(s: &mut Sheet, effects: &[Fx], now: f64) {
    for e in effects {
        let Fx::Known { info, nums } = e else { continue };
        let n = |i: usize| nums.get(i).copied().unwrap_or(info.knobs[i].usual);
        let much = n(0) as f32;
        match info.id {
            // The number says which one, 0 is no less than 1.
            "mirror" => mirror(s, much.round() as u32),
            "flip" => flip(s, much.round() as u32),
            "bars" => bars(s, n(0)),
            "posterise" => posterise(s, much.round()),
            _ if much == 0.0 => {}
            "glow" => soft::glow(s, much),
            "blur" => *s = soft::blurred(s, 0.0225 * n(0) * f64::from(s.size[1])),
            "sharpen" => soft::sharpen(s, much),
            "grain" => grain(s, much, now),
            "vignette" => vignette(s, much),
            "split" => split(s, n(0)),
            "pixelate" => pixelate(s, n(0)),
            "leak" => leak(s, much, now),
            "shake" => shake(s, n(0), now),
            "spot" => spot(s, much, [n(1), n(2)], n(3) as f32),
            "wave" => wave(s, n(0), n(1), n(2) * now),
            "green_screen" => {
                let key = Key::new(much, n(1) as f32, n(2) as f32, n(3) as f32);
                s.clear = true;
                s.each(|_, row| cut_out(row, &key));
            }
            _ => {}
        }
    }
}

/// Where the middle of each pixel lies, from −0.5 to 0.5.
fn middles(n: u32) -> Vec<f32> {
    (0..n).map(|i| (i as f32 + 0.5) / n as f32 - 0.5).collect()
}

// -------------------------------------------------------- light and shadow

fn vignette(s: &mut Sheet, much: f32) {
    let [w, h] = s.size;
    let (xs, ys) = (middles(w), middles(h));
    s.some(|first, rows| {
        let mut by = vec![0f32; xs.len()];
        for (row, y) in rows.chunks_exact_mut(xs.len() * 4).zip(&ys[first..]) {
            round(&mut by, &xs, *y, [0.28 / 1.32, 0.88 / 1.32]);
            by.iter_mut().for_each(|v| *v = 1.0 - 0.92 * much * *v);
            times(row, &by);
        }
    });
}

fn spot(s: &mut Sheet, much: f32, at: [f64; 2], radius: f32) {
    let [w, h] = s.size;
    let shape = w as f32 / h as f32;
    let [x, y] = at.map(|v| v as f32 - 0.5);
    let xs: Vec<f32> = middles(w).into_iter().map(|v| (v - x) * shape).collect();
    let ys = middles(h);
    s.some(|first, rows| {
        let mut by = vec![0f32; xs.len()];
        for (row, mid) in rows.chunks_exact_mut(xs.len() * 4).zip(&ys[first..]) {
            round(&mut by, &xs, mid - y, [radius * 0.35, radius * 1.15]);
            brighter(&mut by, much * 1.7);
            times(row, &by);
        }
    });
}

wide! {
/// How far outside of a round place each pixel is, from 0 to 1.
pub fn round(to: &mut [f32], xs: &[f32], y: f32, edge: [f32; 2]) {
    let [from, end] = edge;
    let per = 1.0 / (end - from);
    for (to, x) in to.iter_mut().zip(xs) {
        let far = (x * x + y * y).sqrt();
        let t = ((far - from) * per).clamp(0.0, 1.0);
        *to = t * t * (3.0 - 2.0 * t);
    }
}
}

wide! {
/// So many times twice as bright inside, as before outside.
fn brighter(by: &mut [f32], much: f32) {
    for v in by {
        let x = (1.0 - *v) * much * std::f32::consts::LN_2;
        *v = 1.0 + x * (1.0 + x * (0.5 + x * (1.0 / 6.0 + x * (1.0 / 24.0 + x / 120.0))));
    }
}
}

wide! {
fn times(row: &mut [u8], by: &[f32]) {
    for (p, by) in row.as_chunks_mut::<4>().0.iter_mut().zip(by) {
        let v = u32::from_le_bytes(*p);
        let a = byte(v >> 24);
        let one = |c: f32| (c * by).min(c.max(a));
        *p = colours(one(byte(v)), one(byte(v >> 8)), one(byte(v >> 16)), v);
    }
}
}

/// Warm light from outside the picture, that wanders slowly.
fn leak(s: &mut Sheet, much: f32, now: f64) {
    const SMALL: [u32; 2] = [96, 54];
    let a = (0.5 + 0.5 * (now * 0.5).sin()) as f32;
    let mut light = Sheet::new(SMALL, None);
    for (y, row) in light.rows().enumerate() {
        // Up is up here.
        let y = 1.0 - (y as f32 + 0.5) / SMALL[1] as f32;
        for (x, p) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = (x as f32 + 0.5) / SMALL[0] as f32;
            let far = |at: [f32; 2], by: [f32; 2]| ((x - at[0]) * by[0]).hypot((y - at[1]) * by[1]);
            let right = (-far([1.02, 0.10 + 0.7 * a], [1.2, 0.9]) * 2.6).exp();
            let left = (-far([-0.05, 0.95 - 0.4 * a], [1.3, 1.0]) * 3.2).exp();
            let k = (right + 0.6 * left) * much * 0.78 * 255.0;
            let warm = [0.14 + 0.16 * y, 0.36 + 0.26 * y, 1.0];
            for i in 0..3 {
                p[i] = (k * warm[i] + 0.5) as u8;
            }
        }
    }
    let light = stretched(&light, [0.0, 0.0, 1.0, 1.0], s.size);
    s.each(|y, row| plus(row, light.row(y)));
}

wide! {
/// Light on what is there, none where nothing is.
fn plus(row: &mut [u8], light: &[u8]) {
    for (p, l) in row.as_chunks_mut::<4>().0.iter_mut().zip(light.as_chunks::<4>().0) {
        let (v, l) = (u32::from_le_bytes(*p), u32::from_le_bytes(*l));
        let a = v >> 24;
        let (even, odd) = (part(l, a), part(l >> 8, a));
        let one = |at: u32, more: u32| {
            let c = v >> at & 255;
            (c + more).min(a.max(c)) << at
        };
        let new = one(0, even & 255) | one(8, odd & 255) | one(16, even >> 16);
        *p = (new | v & THERE).to_le_bytes();
    }
}
}

// ------------------------------------------------------------------- film

/// Side of the square of noise that is laid over a picture again and again.
pub const NOISE: usize = 512;

pub fn noise() -> &'static [f32] {
    static ALL: OnceLock<Vec<f32>> = OnceLock::new();
    ALL.get_or_init(|| {
        let one = |i: usize| dice(i as u32) as f32 / u32::MAX as f32 - 0.5;
        (0..NOISE * NOISE).map(one).collect()
    })
}

/// The same number for the same `n`, every time and on every PC.
pub fn dice(n: u32) -> u32 {
    let mut v = n.wrapping_mul(0x9e37_79b9) ^ 0x5bd1_e995;
    for k in [0x85eb_ca6b_u32, 0xc2b2_ae35] {
        v = (v ^ (v >> 15)).wrapping_mul(k);
    }
    v ^ (v >> 16)
}

/// Film has another grain in each of its 24 pictures a second.
fn grain(s: &mut Sheet, much: f32, now: f64) {
    let picture = (now * 24.0 + 1e-6).floor().max(0.0) as u32;
    let from = [0, 1].map(|i| dice(picture * 2 + i) as usize % NOISE);
    // One speck, in pixels.
    let speck = (f64::from(s.size[1]) / 620.0).max(1.0);
    let at = |i: usize, side: usize| ((i as f64 / speck) as usize + from[side]) % NOISE;
    let xs: Vec<usize> = (0..s.size[0] as usize).map(|x| at(x, 0)).collect();
    s.some(|first, rows| {
        let mut line = vec![0f32; xs.len()];
        let mut last = usize::MAX;
        for (row, y) in rows.chunks_exact_mut(xs.len() * 4).zip(first..) {
            let y = at(y, 1);
            if y != last {
                let noise = &noise()[y * NOISE..][..NOISE];
                line.iter_mut().zip(&xs).for_each(|(to, x)| *to = noise[*x]);
                last = y;
            }
            specks(row, &line, much * 0.17);
        }
    });
}

wide! {
/// Less of it where it is bright, as on film.
fn specks(row: &mut [u8], noise: &[f32], much: f32) {
    for (p, n) in row.as_chunks_mut::<4>().0.iter_mut().zip(noise) {
        let v = u32::from_le_bytes(*p);
        let (b, g, r, a) = (byte(v), byte(v >> 8), byte(v >> 16), byte(v >> 24));
        let light = r * 0.3 + g * 0.59 + b * 0.11;
        // Light that covers nothing has none of it.
        let more = n * much * (a - 0.55 * light).max(0.0);
        let one = |c: f32| (c + more).max(0.0).min(a.max(c));
        *p = colours(one(b), one(g), one(r), v);
    }
}
}

/// Black bars, so that a wider picture stays. A narrower one gets them at
/// its sides.
fn bars(s: &mut Sheet, ratio: f64) {
    let [w, h] = s.size.map(f64::from);
    let (across, whole) = if ratio > w / h { (true, h) } else { (false, w) };
    let stays = if across { w / ratio } else { h * ratio };
    let bar = ((whole - stays) / 2.0).max(0.0);
    // How much of a row or column is still seen, at both ends.
    let seen = |i: usize| {
        let i = i as f64;
        let far = (i + 1.0 - bar).min(whole - bar - i);
        (far.clamp(0.0, 1.0) * 256.0).round() as u32
    };
    let sides: Vec<u32> = (0..s.size[0] as usize).map(seen).collect();
    s.each(|y, row| {
        let all = if across { seen(y) } else { 256 };
        if across && all == 256 {
            return;
        }
        for (p, side) in row.as_chunks_mut::<4>().0.iter_mut().zip(&sides) {
            let k = if across { all } else { *side };
            for (i, v) in p.iter_mut().enumerate() {
                let bar = if i == 3 { 255 } else { 0 };
                *v = ((u32::from(*v) * k + bar * (256 - k) + 128) >> 8) as u8;
            }
        }
    });
}

// ------------------------------------------------------------------ style

wide! {
/// Changes all colours by themselves, as they are without anything shining
/// through.
fn steps(row: &mut [u8], n: f32) {
    let per = 1.0 / (n - 1.0);
    for p in row.as_chunks_mut::<4>().0 {
        let v = u32::from_le_bytes(*p);
        let (b, g, r, a) = (byte(v), byte(v >> 8), byte(v >> 16), byte(v >> 24));
        let a = a.max(b).max(g).max(r);
        let k = n / a.max(1.0);
        let one = |c: f32| (c * k).min(n - 0.01).floor() * per * a;
        *p = colours(one(b), one(g), one(r), v);
    }
}
}

fn posterise(s: &mut Sheet, n: f32) {
    s.each(|_, row| steps(row, n.max(2.0)));
}

fn pixelate(s: &mut Sheet, much: f64) {
    let [w, h] = s.size.map(|n| n as usize);
    // From 220 squares over the height down to 16.
    let side = (h as f64 / (220.0 - 204.0 * much.sqrt())).max(1.0);
    let ends = |n: usize| -> Vec<usize> {
        let many = (n as f64 / side).ceil() as usize;
        (0..=many).map(|i| ((i as f64 * side).round() as usize).min(n)).collect()
    };
    let (xs, ys) = (ends(w), ends(h));
    for y in ys.windows(2).filter(|y| y[1] > y[0]) {
        let band = &mut s.bgra[y[0] * w * 4..y[1] * w * 4];
        let mut one = vec![[0u8; 4]; w];
        for x in xs.windows(2).filter(|x| x[1] > x[0]) {
            let mut sum = [0u32; 4];
            for row in band.chunks_exact(w * 4) {
                for p in row[x[0] * 4..x[1] * 4].as_chunks::<4>().0 {
                    (0..4).for_each(|i| sum[i] += u32::from(p[i]));
                }
            }
            let n = ((x[1] - x[0]) * (y[1] - y[0])) as u32;
            one[x[0]..x[1]].fill(sum.map(|v| ((v + n / 2) / n) as u8));
        }
        for row in band.chunks_exact_mut(w * 4) {
            row.as_chunks_mut::<4>().0.copy_from_slice(&one);
        }
    }
}

/// Which part of the picture the red is, and which one the blue.
pub fn split_parts(much: f64) -> [[f64; 4]; 2] {
    let (far, side) = (0.055 * much, 0.004 * much);
    [1.0, -1.0].map(|k| {
        let half = 0.5 * (1.0 + k * far);
        [0.5 - half + k * side, 0.5 - half, 0.5 + half + k * side, 0.5 + half]
    })
}

/// Red a little larger, blue a little smaller: as through a cheap lens.
fn split(s: &mut Sheet, much: f64) {
    let [red, blue] = split_parts(much).map(|part| stretched(s, part, s.size));
    s.each(|y, row| apart(row, red.row(y), blue.row(y)));
}

wide! {
/// Red from one row, blue from another.
pub fn apart(row: &mut [u8], red: &[u8], blue: &[u8]) {
    let sides = red.as_chunks::<4>().0.iter().zip(blue.as_chunks::<4>().0);
    for (p, (r, b)) in row.as_chunks_mut::<4>().0.iter_mut().zip(sides) {
        let v = u32::from_le_bytes(*p);
        let (r, b) = (u32::from_le_bytes(*r), u32::from_le_bytes(*b));
        let all = (v >> 24).max(r >> 24).max(b >> 24) << 24;
        *p = (b & 0xff | v & 0xff00 | r & 0xff_0000 | all).to_le_bytes();
    }
}
}

// ------------------------------------------------------------------ shape

fn mirror(s: &mut Sheet, side: u32) {
    let [w, h] = s.size.map(|n| n as usize);
    if side < 2 {
        s.each(|_, row| {
            let row = row.as_chunks_mut::<4>().0;
            for x in 0..w / 2 {
                let (kept, other) = if side == 0 { (x, w - 1 - x) } else { (w - 1 - x, x) };
                row[other] = row[kept];
            }
        });
    } else {
        for y in 0..h / 2 {
            let (kept, other) = if side == 2 { (y, h - 1 - y) } else { (h - 1 - y, y) };
            s.bgra.copy_within(kept * w * 4..(kept + 1) * w * 4, other * w * 4);
        }
    }
}

fn flip(s: &mut Sheet, way: u32) {
    let [w, h] = s.size.map(|n| n as usize);
    if way != 1 {
        s.each(|_, row| row.as_chunks_mut::<4>().0.reverse());
    }
    if way != 0 {
        for y in 0..h / 2 {
            let (up, down) = s.bgra.split_at_mut((h - 1 - y) * w * 4);
            up[y * w * 4..(y + 1) * w * 4].swap_with_slice(&mut down[..w * 4]);
        }
    }
}

/// As if held in the hand: the part of the picture that is seen then. A
/// little less than all of it, so that no edge is seen.
pub fn shaken(much: f64, now: f64, size: [u32; 2]) -> [f64; 4] {
    let x = (now * 13.0).sin() + (now * 21.7).sin() * 0.6;
    let y = (now * 17.3 + 1.0).sin() + (now * 27.1).sin() * 0.5;
    let half = 0.5 * (1.0 - much * 0.045);
    // As far to the side as up and down, measured in the shorter side.
    let [w, h] = size.map(f64::from);
    let far = much * 0.014 * w.min(h);
    let mid = [0.5 + x * far / w, 0.5 + y * far / h];
    [mid[0] - half, mid[1] - half, mid[0] + half, mid[1] + half]
}

fn shake(s: &mut Sheet, much: f64, now: f64) {
    *s = stretched(s, shaken(much, now, s.size), s.size);
}

/// The picture swims: rows go left and right, columns up and down.
fn wave(s: &mut Sheet, much: f64, size: f64, turns: f64) {
    let [w, h] = s.size.map(|n| n as usize);
    let high = h as f64;
    let long = size.max(0.02) * high;
    let swing = |i: usize, far: f64, by: f64| {
        let v = (((i as f64 + 0.5) / long + turns * by) * TAU).sin() * far * much * high;
        (v * 256.0).round() as i32
    };
    // First the rows.
    let far = (0.03 * much.abs() * high).ceil() as usize + 2;
    s.some(|first, rows| {
        let mut line = vec![0u8; (w + far * 2) * 4];
        for (row, y) in rows.chunks_exact_mut(w * 4).zip(first..) {
            soft::with_ends(&mut line, row, far);
            let by = swing(y, 0.03, 1.0);
            let at = (far as i32 + (by >> 8)) as usize * 4;
            mix(row, &line[at..], &line[at + 4..], (by & 255) as u32);
        }
    });
    // Then the columns: from a row and the next one, in 256ths. How much of
    // both is the same all the way down.
    let from = s.clone();
    let downs: Vec<i32> = (0..w).map(|x| swing(x, 0.015, 0.83)).collect();
    let part = |down: &i32| ((256 - (down & 255)) | ((down & 255) << 16)) as u32;
    let much: Vec<u32> = downs.iter().map(part).collect();
    s.some(|first, rows| {
        let mut two = [(); 2].map(|()| vec![0u8; w * 4]);
        let mut at = vec![0u32; w];
        for (row, y) in rows.chunks_exact_mut(w * 4).zip(first..) {
            for (i, two) in two.iter_mut().enumerate() {
                rows_of(&mut at, &downs, (y + i) as i32, h as i32 - 1, w as u32);
                gathered(two, &from.bgra, &at);
            }
            between(row, &two[0], &two[1], &much);
        }
    });
}

wide! {
/// In which row each pixel is found: which one of the whole picture that is.
fn rows_of(at: &mut [u32], downs: &[i32], y: i32, last: i32, w: u32) {
    for (at, down) in at.iter_mut().zip(downs) {
        *at = (y + (down >> 8)).max(0).min(last) as u32 * w;
    }
}
}

/// From each column the pixel that is `at` further.
fn gathered(to: &mut [u8], from: &[u8], at: &[u32]) {
    let from = from.as_chunks::<4>().0;
    for ((to, at), x) in to.as_chunks_mut::<4>().0.iter_mut().zip(at).zip(0..) {
        *to = from[*at as usize + x];
    }
}

// --------------------------------------------------------------- cut out

/// The colour that goes, and how.
pub struct Key {
    /// Its way in the circle of colours, and the way across it.
    pub way: [f32; 2],
    /// From here on something goes, from there on all of it.
    pub from: f32,
    pub to: f32,
    pub spill: f32,
}

impl Key {
    pub fn new(much: f32, soft: f32, spill: f32, hue: f32) -> Self {
        let from = 0.42 - 0.40 * much;
        let way = [hue.to_radians().cos(), hue.to_radians().sin()];
        Self { way, from, to: from + 0.03 + 0.45 * soft, spill }
    }
}

wide! {
fn cut_out(row: &mut [u8], key: &Key) {
    const HALF: f32 = 0.866_025_4;
    let ([kx, ky], from, per, spill) = (key.way, key.from, 1.0 / (key.to - key.from), key.spill);
    // The colour itself, as red, green and blue without any light.
    let own = [kx * 2.0 / 3.0, -kx / 3.0 + ky / (2.0 * HALF), -kx / 3.0 - ky / (2.0 * HALF)];
    for p in row.as_chunks_mut::<4>().0 {
        let v = u32::from_le_bytes(*p);
        let (b, g, r, there) = (byte(v), byte(v >> 8), byte(v >> 16), byte(v >> 24));
        let a = there.max(b).max(g).max(r);
        let k = 1.0 / a.max(1.0);
        let (b, g, r) = (b * k, g * k, r * k);
        // Where in the circle of colours.
        let (x, y) = (r - 0.5 * (g + b), HALF * (g - b));
        let along = x * kx + y * ky;
        let across = (y * kx - x * ky).abs();
        // How much more of it there is than of its neighbours; a dark
        // green screen is as green as a bright one.
        let light = r.max(g).max(b).max(0.12);
        let more = (along - across * 0.6).max(0.0);
        let t = ((more / light - from) * per).clamp(0.0, 1.0);
        let stays = 1.0 - t * t * (3.0 - 2.0 * t);
        let less = more * spill;
        let one = |c: f32, own: f32| (c - own * less).clamp(0.0, 1.0) * stays * a;
        let all = whole(stays * there) << 24;
        *p = colours(one(b, own[2]), one(g, own[1]), one(r, own[0]), all);
    }
}
}

#[cfg(test)]
mod tests;
