//! The ways from one clip to the next
//! (`bhippi_video::table::TRANSITIONS`).

use std::f64::consts::PI;

use super::effects::{self, dice, round};
use super::pixel::{THERE, byte, colours, mixed, whole};
use super::sheet::{Sheet, toward};
use super::stretch::stretched;
use crate::wide::wide;

/// Both pictures have the same size. `part` says how far it is: 0 is all of
/// the first one, 1 all of the second.
pub fn between(kind: &str, part: f64, a: Sheet, b: Sheet) -> Sheet {
    if part <= 0.0 || part >= 1.0 {
        return if part <= 0.0 { a } else { b };
    }
    let clear = a.clear || b.clear;
    let e = soft(0.0, 1.0, part);
    // For all that only happens on the way.
    let mid = (part * PI).sin();
    let mut to = match kind {
        "dip" => return dip(part, a, b),
        "push" => push(e, a, &b),
        "slide" => slide(e, a, &b),
        "wipe" => wipe(e, a, &b),
        "zoom" => zoom(part, e, mid, a, &b),
        "iris" => iris(e, a, &b),
        "glitch" => glitch(part, mid, a, &b),
        "burn" => burn(e, mid, a, &b),
        "whip" => whip(e, mid, a, &b),
        _ => dissolve(e, a, &b),
    };
    to.clear = clear;
    to
}

pub fn soft(from: f64, to: f64, v: f64) -> f64 {
    let t = ((v - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// From 0 to 256.
fn share(v: f64) -> u16 {
    (v.clamp(0.0, 1.0) * 256.0).round() as u16
}

/// Each row of the first with the same one of the second.
fn both<'a>(a: &'a mut Sheet, b: &'a Sheet) -> impl Iterator<Item = (&'a mut [u8], &'a [u8])> {
    let n = b.size[0] as usize * 4;
    a.rows().zip(b.bgra.chunks_exact(n))
}

fn dissolve(e: f64, a: Sheet, b: &Sheet) -> Sheet {
    dissolve_by(e, a, b)
}

/// One goes into the dark, the other comes out of it.
fn dip(part: f64, a: Sheet, b: Sheet) -> Sheet {
    let light = share(soft(0.0, 1.0, (part - 0.5).abs() * 2.0));
    let mut to = if part < 0.5 { a } else { b };
    to.each(|_, row| {
        darker(row, light);
        row.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
    });
    to.clear = false;
    to
}

wide! {
fn darker(row: &mut [u8], light: u16) {
    for v in row {
        *v = ((u16::from(*v) * light + 128) >> 8) as u8;
    }
}
}

fn push(e: f64, mut a: Sheet, b: &Sheet) -> Sheet {
    let n = a.size[0] as usize * 4;
    let by = ((e * f64::from(a.size[0])).round() as usize * 4).min(n);
    a.each(|y, a| {
        a.copy_within(by.., 0);
        a[n - by..].copy_from_slice(&b.row(y)[..by]);
    });
    a
}

/// The second comes in over the first, which moves a little and gets darker.
fn slide(e: f64, mut a: Sheet, b: &Sheet) -> Sheet {
    let wide = f64::from(a.size[0]);
    let w = a.size[0] as usize;
    let edge = 1.0 - e;
    let (by, back) = ((edge * wide).round() as usize, (e * 0.25 * wide).round() as usize);
    let dark = |x: usize| {
        let x = (x as f64 + 0.5) / wide;
        share(1.0 - 0.55 * e - 0.35 * ((x - edge) * 14.0).exp() * edge)
    };
    let dark: Vec<u16> = (0..w).map(dark).collect();
    a.each(|y, a| {
        let (a, b) = (a.as_chunks_mut::<4>().0, b.row(y).as_chunks::<4>().0);
        for x in 0..by {
            let [b, g, r, all] = a[(x + back).min(w - 1)];
            let k = |v: u8| ((u32::from(v) * u32::from(dark[x]) + 128) >> 8) as u8;
            a[x] = [k(b), k(g), k(r), all];
        }
        a[by..].copy_from_slice(&b[..w - by]);
    });
    a
}

fn wipe(e: f64, mut a: Sheet, b: &Sheet) -> Sheet {
    let wide = f64::from(a.size[0]);
    let edge = e * 1.2 - 0.1;
    let one = |x: u32| share(soft(-0.1, 0.1, edge - (f64::from(x) + 0.5) / wide));
    let much: Vec<u16> = (0..a.size[0]).map(one).collect();
    a.each(|y, a| toward(a, b.row(y), &much));
    a
}

/// Through the first one into the second, both smeared by the speed.
fn zoom(part: f64, e: f64, mid: f64, a: Sheet, b: &Sheet) -> Sheet {
    let much = soft(0.3, 0.7, part);
    let first = || rush(&a, 1.0 + 1.1 * e, 0.18 * mid);
    let second = || rush(b, 0.55 + 0.45 * e, 0.14 * mid);
    if much <= 0.0 {
        first()
    } else if much >= 1.0 {
        second()
    } else {
        dissolve_by(much, first(), &second())
    }
}

fn dissolve_by(much: f64, mut a: Sheet, b: &Sheet) -> Sheet {
    let much = vec![share(much); a.size[0] as usize];
    a.each(|y, a| toward(a, b.row(y), &much));
    a
}

/// A picture from `large` times its size on, and smeared up to `more`
/// larger. Eight pictures would be laid on each other for that; three times
/// one on itself is the same.
fn rush(from: &Sheet, large: f64, more: f64) -> Sheet {
    let sized = |s: &Sheet, k: f64, size: [u32; 2]| {
        let half = 0.5 / k;
        stretched(s, [0.5 - half, 0.5 - half, 0.5 + half, 0.5 + half], size)
    };
    // What rushes by this far has no fine points: half the size will do.
    let fast = more / large > 0.025;
    let size = if fast { from.size.map(|n| n.div_ceil(2)) } else { from.size };
    let mut to = sized(from, large, size);
    let one = ((large + more) / large).powf(1.0 / 7.0);
    for times in [1, 2, 4] {
        let k = one.powi(times);
        // Nothing moves by a quarter of a pixel, even at the edge.
        if (k - 1.0) * f64::from(size[0]) > 0.5 {
            let next = sized(&to, k, size);
            to = dissolve_by(0.5, to, &next);
        }
    }
    if fast { sized(&to, 1.0, from.size) } else { to }
}

/// A round hole that opens.
fn iris(e: f64, mut a: Sheet, b: &Sheet) -> Sheet {
    let [w, h] = a.size;
    let shape = f64::from(w) / f64::from(h);
    let edge = e * (shape.hypot(1.0) * 0.5 + 0.074) - 0.012;
    let edge = [edge - 0.012, edge + 0.012].map(|v| v as f32);
    let place = |i: u32, n: u32| (i as f32 + 0.5) / n as f32 - 0.5;
    let xs: Vec<f32> = (0..w).map(|x| place(x, w) * shape as f32).collect();
    let (mut out, mut much) = (vec![0f32; w as usize], vec![0u16; w as usize]);
    let light = share(1.0 - 0.35 * e);
    for (y, (a, b)) in both(&mut a, b).enumerate() {
        round(&mut out, &xs, place(y as u32, h), edge);
        much.iter_mut().zip(&out).for_each(|(to, v)| *to = ((1.0 - v) * 256.0 + 0.5) as u16);
        darker_colours(a, light);
        toward(a, b, &much);
    }
    a
}

wide! {
fn darker_colours(row: &mut [u8], light: u16) {
    for p in row.as_chunks_mut::<4>().0 {
        let v = u32::from_le_bytes(*p);
        *p = (mixed(v, 0, u32::from(light), 0) & !THERE | v & THERE).to_le_bytes();
    }
}
}

/// What a broken signal does at one moment.
pub struct Glitch {
    /// So many pixels lie between the red and the green, and the blue.
    pub apart: usize,
    /// How far each of so many bands jumps to the side.
    pub by: [usize; 22],
    /// Which of so many others show the second picture.
    pub second: [bool; 9],
}

impl Glitch {
    pub fn new(part: f64, mid: f64, wide: u32) -> Self {
        let chance = |n: usize| f64::from(dice(n as u32)) / f64::from(u32::MAX);
        let w = f64::from(wide);
        let by = |band: usize| {
            let n = band + (part * 14.0) as usize * 7;
            let by = if chance(n + 3) >= 0.45 { (chance(n) - 0.5) * 0.30 * mid } else { 0.0 };
            (by * w).round().rem_euclid(w) as usize % wide as usize
        };
        let second = |band: usize| chance(1000 + band + (part * 12.0) as usize * 9) < part;
        Self {
            apart: (0.018 * mid * w).round() as usize,
            by: std::array::from_fn(by),
            second: std::array::from_fn(second),
        }
    }
}

/// A broken signal: bands jump aside, the colours come apart.
fn glitch(part: f64, mid: f64, mut a: Sheet, b: &Sheet) -> Sheet {
    let [w, h] = a.size.map(|n| n as usize);
    let Glitch { apart, by, second } = Glitch::new(part, mid, a.size[0]);
    // The row three times: what leaves it on one side comes in on the other.
    let mut old = vec![0u8; w * 4 * 3];
    for (y, (to, b)) in both(&mut a, b).enumerate() {
        let (by, second) = (by[y * by.len() / h], second[y * second.len() / h]);
        for old in old.chunks_exact_mut(w * 4) {
            old.copy_from_slice(if second { b } else { to });
        }
        let at = |more: usize| &old[(by + more) * 4..][..w * 4];
        to.copy_from_slice(at(0));
        effects::apart(to, at(apart), at(w - apart));
    }
    a
}

/// Fire eats through the first one.
fn burn(e: f64, mid: f64, mut a: Sheet, b: &Sheet) -> Sheet {
    let [w, h] = a.size.map(|n| n as usize);
    // The clouds the fire follows: soft, so a quarter of the size is enough.
    let small = [w.div_ceil(4) + 1, h.div_ceil(4) + 1];
    let (one, two) = (Cloud::new(3.2, h, small[0]), Cloud::new(8.0, h, small[0]));
    let row = |y: usize| -> Vec<f32> {
        let (one, two) = (one.row(y * 4), two.row(y * 4));
        one.iter().zip(&two).map(|(a, b)| a * 0.65 + b * 0.35).collect()
    };
    let (mut up, mut down) = (row(0), row(1));
    let mut short = vec![0f32; small[0]];
    let mut line = vec![0f32; w.next_multiple_of(4)];
    let (edge, light) = ((e * 1.5 - 0.25) as f32, (mid * 1.1 * 255.0) as f32);
    for (y, (a, b)) in both(&mut a, b).enumerate() {
        if y > 0 && y % 4 == 0 {
            up = std::mem::replace(&mut down, row(y / 4 + 1));
        }
        let part = (y % 4) as f32 / 4.0;
        let both = up.iter().zip(&down);
        short.iter_mut().zip(both).for_each(|(to, (up, down))| *to = up + (down - up) * part);
        for (to, pq) in line.as_chunks_mut::<4>().0.iter_mut().zip(short.windows(2)) {
            let (p, step) = (pq[0], (pq[1] - pq[0]) * 0.25);
            *to = [p, p + step, p + step * 2.0, p + step * 3.0];
        }
        burnt(a, b, &line, edge, light);
    }
    a
}

wide! {
fn burnt(a: &mut [u8], b: &[u8], cloud: &[f32], edge: f32, light: f32) {
    let sides = a.as_chunks_mut::<4>().0.iter_mut().zip(b.as_chunks::<4>().0);
    for ((a, b), n) in sides.zip(cloud) {
        // How much of the second one is seen here.
        let t = ((edge - 0.02 - n) * (1.0 / 0.08)).clamp(0.0, 1.0);
        let t = t * t * (3.0 - 2.0 * t);
        // The glow along the edge: e^−z².
        let z = (n - edge + 0.02) * 9.0;
        let z = z * z;
        let fire = light / (1.0 + z * (1.0 + z * (0.5 + z * (1.0 / 6.0 + z / 24.0))));
        let (p, q) = (u32::from_le_bytes(*a), u32::from_le_bytes(*b));
        let one = |at: u32, warm: f32| {
            let (p, q) = (byte(p >> at), byte(q >> at));
            (p + (q - p) * t + fire * warm).min(255.0)
        };
        *a = colours(one(0, 0.10), one(8, 0.42), one(16, 1.0), whole(one(24, 0.0)) << 24);
    }
}
}

/// Soft clouds: chance on a grid, and in between a smooth way.
struct Cloud {
    /// Cells of the grid for a pixel.
    per: f32,
    /// The cell and the way through it, for each place of a row.
    xs: Vec<(u32, f32)>,
}

impl Cloud {
    /// So many cells over the height; places are four pixels apart.
    fn new(cells: f32, high: usize, n: usize) -> Self {
        let per = cells / high as f32;
        Self { per, xs: (0..n).map(|x| Self::cell(x as f32 * 4.0 * per)).collect() }
    }

    fn cell(v: f32) -> (u32, f32) {
        let t = v.fract();
        (v as u32, t * t * (3.0 - 2.0 * t))
    }

    fn row(&self, y: usize) -> Vec<f32> {
        let (row, down) = Self::cell(y as f32 * self.per);
        let one = |x: u32, y: u32| dice(x * 7919 + y * 104_729) as f32 / u32::MAX as f32;
        let last = self.xs.last().map_or(0, |x| x.0) + 2;
        let ends = |x: u32| one(x, row) + (one(x, row + 1) - one(x, row)) * down;
        let line: Vec<f32> = (0..last).map(ends).collect();
        let at = |(x, t): &(u32, f32)| {
            let (a, b) = (line[*x as usize], line[*x as usize + 1]);
            a + (b - a) * t
        };
        self.xs.iter().map(at).collect()
    }
}

/// How many pixels a fast pan smears into one, and where the first of them
/// lies for the first new one: with both pictures beside each other.
pub fn pan(e: f64, mid: f64, wide: u32) -> (usize, i64) {
    let w = f64::from(wide);
    let wide = ((0.42 * mid * w).round() as usize).max(1);
    (wide, (e * w - (wide as f64 - 1.0) / 2.0).round() as i64)
}

/// A pan so fast that everything is only stripes.
fn whip(e: f64, mid: f64, mut a: Sheet, b: &Sheet) -> Sheet {
    let w = a.size[0] as usize;
    let (wide, first) = pan(e, mid, a.size[0]);
    let per = (1u32 << 24) / wide as u32;
    let from = (first + wide as i64) as usize;
    // Both rows beside each other, their ends repeated.
    let mut row = vec![[0u8; 4]; 2 * (w + wide)];
    for (a, b) in both(&mut a, b) {
        let (a, b) = (a.as_chunks_mut::<4>().0, b.as_chunks::<4>().0);
        row[..wide].fill(a[0]);
        row[wide..wide + w].copy_from_slice(a);
        row[wide + w..wide + 2 * w].copy_from_slice(b);
        row[wide + 2 * w..].fill(b[w - 1]);
        smeared(a, &row[from..], wide, per);
    }
    a
}

wide! {
/// Each pixel is the mean of so many: one more comes in, one goes.
fn smeared(to: &mut [[u8; 4]], row: &[[u8; 4]], many: usize, per: u32) {
    let mut sum = [0u32; 4];
    for p in &row[..many] {
        (0..4).for_each(|i| sum[i] += u32::from(p[i]));
    }
    for ((to, goes), comes) in to.iter_mut().zip(row).zip(&row[many..]) {
        let mean = [0, 1, 2, 3].map(|i: usize| (sum[i] * per + (1 << 23)) >> 24);
        *to = [mean[0] as u8, mean[1] as u8, mean[2] as u8, mean[3] as u8];
        for i in 0..4 {
            sum[i] = sum[i] + u32::from(comes[i]) - u32::from(goes[i]);
        }
    }
}
}

#[cfg(test)]
mod tests {
    use bhippi_video::table::TRANSITIONS;

    use super::*;

    /// Something to see in every place.
    fn picture(size: [u32; 2], seed: u32) -> Sheet {
        let mut s = Sheet::new(size, Some([0; 3]));
        let w = size[0] as usize;
        for (i, p) in s.bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = ((i % w) as u32, (i / w) as u32);
            let v = dice(seed + x / 8 + y / 8 * 100);
            *p = [v as u8, (v >> 8) as u8, (x * 255 / size[0]) as u8, 255];
        }
        s
    }

    fn off(a: &Sheet, b: &Sheet) -> f64 {
        let all: u64 = a.bgra.iter().zip(&b.bgra).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
        all as f64 / a.bgra.len() as f64
    }

    #[test]
    fn every_way_begins_and_ends_where_it_should() {
        for size in [[160, 90], [91, 163], [3, 2]] {
            let (a, b) = (picture(size, 1), picture(size, 77_777));
            for way in TRANSITIONS {
                let at = |part| between(way.id, part, a.clone(), b.clone());
                assert_eq!((at(0.0), at(1.0)), (a.clone(), b.clone()), "{}", way.id);
                // Hardly begun, nearly over: no jump there.
                if size[0] > 3 {
                    let (first, last) = (off(&at(0.004), &a), off(&at(0.996), &b));
                    assert!(first < 6.0 && last < 6.0, "{}: {first} {last}", way.id);
                }
                // On the way it is neither of them, and nothing shines through.
                let mid = at(0.5);
                assert!(mid.bgra.as_chunks::<4>().0.iter().all(|p| p[3] == 255), "{}", way.id);
                assert!(!mid.clear && (size[0] == 3 || off(&mid, &a) > 3.0), "{}", way.id);
            }
        }
    }

    /// The same way in another size is the same way.
    #[test]
    fn ways_do_not_depend_on_the_size() {
        let picture = |n| crate::draw::soft::blurred(&picture([320, 180], n), 3.0);
        let (a, b) = (picture(5), picture(99));
        for way in TRANSITIONS.iter().filter(|w| w.id != "glitch") {
            for part in [0.2, 0.45, 0.8] {
                let large = between(way.id, part, a.clone(), b.clone());
                let half = |s: &Sheet| stretched(s, [0.0, 0.0, 1.0, 1.0], [160, 90]);
                let small = between(way.id, part, half(&a), half(&b));
                let off = off(&half(&large), &small);
                assert!(off < 5.0, "{} at {part}: {off}", way.id);
            }
        }
    }

    /// A plain colour smeared is a plain colour.
    #[test]
    fn smears_are_even() {
        let plain = |c| Sheet::new([200, 60], Some([c, c, c]));
        for way in ["zoom", "whip", "dissolve", "push"] {
            for part in [0.1, 0.5, 0.9] {
                let s = between(way, part, plain(120), plain(120));
                assert!(
                    s.bgra.as_chunks::<4>().0.iter().all(|p| *p == [120, 120, 120, 255]),
                    "{way}"
                );
            }
        }
    }
}
