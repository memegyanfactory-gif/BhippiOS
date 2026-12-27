//! Looks at a finished file as a player would, before it gets its name: is
//! everything in it, and does it begin and end with the right pictures?

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use bhippi_geom::CommandError;
use bhippi_video::time::Rate;
use serde::{Deserialize, Serialize};

use super::nv12::Nv12;
use crate::draw::Sheet;
use crate::reader::{Film, trouble};
use crate::sound::{self, RATE};
use crate::ticks;

/// So many fields across a picture and down.
const FIELDS: usize = 16;
/// So far from what was drawn they may be on the whole. Packing changes a
/// picture a little; another picture, or wrong colours, is further away.
const FAR: f64 = 9.0;
/// GIFs have few colours.
const FAR_GIF: f64 = 18.0;

/// A picture as a few fields: how bright each is, and its two colours.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fields(Vec<u8>);

impl Fields {
    /// `size` is the part of it that is seen.
    pub fn of(p: &Nv12, size: [u32; 2]) -> Self {
        let whole = p.size[0] as usize;
        let [w, h] = size.map(|n| n as usize);
        let (light, colours) = p.all.split_at(whole * p.size[1] as usize);
        let mut all = Vec::with_capacity(FIELDS * FIELDS * 3);
        // From where to where a field goes; one pixel at least.
        let part = |i: usize, n: usize| {
            let from = (i * n / FIELDS).min(n - 1);
            from..((i + 1) * n / FIELDS).clamp(from + 1, n)
        };
        let mean = |sum: u64, n: usize| (sum / n.max(1) as u64) as u8;
        for (x, y) in (0..FIELDS * FIELDS).map(|i| (i % FIELDS, i / FIELDS)) {
            let (across, down) = (part(x, w), part(y, h));
            let row = |y: usize| &light[y * whole + across.start..y * whole + across.end];
            let sum = down.clone().flat_map(|y| row(y).iter().map(|v| u64::from(*v))).sum();
            all.push(mean(sum, across.len() * down.len()));
            let (across, down) = (part(x, w.div_ceil(2)), part(y, h.div_ceil(2)));
            for side in 0..2 {
                let one = |x: usize, y: usize| u64::from(colours[y * whole + x * 2 + side]);
                let sum = down.clone().flat_map(|y| across.clone().map(move |x| (x, y)));
                all.push(mean(sum.map(|(x, y)| one(x, y)).sum(), across.len() * down.len()));
            }
        }
        Self(all)
    }

    pub fn of_sheet(s: &Sheet) -> Self {
        Self::of(&Nv12::of(s, [0, 0]), s.size)
    }

    /// How far two pictures are from each other, on the whole.
    fn far(&self, o: &Self) -> f64 {
        let sum: u64 = self.0.iter().zip(&o.0).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
        if self.0.len() == o.0.len() { sum as f64 / self.0.len() as f64 } else { f64::MAX }
    }
}

/// What a finished file has to be.
pub struct Wanted<'a> {
    pub size: [u32; 2],
    pub rate: Rate,
    pub pictures: u32,
    /// The first and the last one.
    pub ends: &'a [Fields; 2],
    /// Samples of sound.
    pub sound: Option<u64>,
}

fn wrong(path: &Path, what: String) -> CommandError {
    let fix = "Export it again. If that does not help, choose H.264 without the encoder chip.";
    trouble("not_right", path, format!("The finished file is not right: {what}."), fix)
}

/// Opened by the reader every film goes through.
pub fn film(path: &Path, w: &Wanted) -> Result<(), CommandError> {
    let no = |what: String| Err(wrong(path, what));
    let mut film = Film::open(path)?;
    let f = &film.facts;
    if f.size != w.size {
        return no(format!("{:?} instead of {:?} pixels", f.size, w.size));
    }
    if let Some(n) = f.pictures.filter(|n| *n != w.pictures) {
        return no(format!("{n} pictures instead of {}", w.pictures));
    }
    let long = w.rate.seconds(w.pictures.into());
    let one = 1.0 / w.rate.per_second();
    if (ticks::seconds(f.end) - long).abs() > one * 1.01 {
        return no(format!("{:.3} s instead of {long:.3} s", ticks::seconds(f.end)));
    }
    let last = i64::from(w.pictures) - 1;
    for (n, want) in [(0, &w.ends[0]), (last, &w.ends[1])] {
        let at = ticks::begin(n, w.rate);
        let Some((begun, picture)) = film.at(at)? else {
            return no(format!("there is no picture {}", n + 1));
        };
        if (begun - at).abs() > ticks::from_seconds(one / 2.0) {
            let (begun, at) = (ticks::seconds(begun), ticks::seconds(at));
            return no(format!("picture {} begins at {begun:.3} s, not {at:.3} s", n + 1));
        }
        let size = picture.upright();
        let small = picture.small(size);
        let is = Fields::of_sheet(&Sheet { size: small.size, bgra: small.bgra, clear: false });
        let far = is.far(want);
        if far > FAR {
            return no(format!("picture {} looks different ({far:.0})", n + 1));
        }
    }
    if let Some(samples) = w.sound {
        heard(path, samples)?;
    }
    Ok(())
}

/// Its sound is as long as it should be, to a thousandth of a second. Some
/// kinds of files round to that, and some decoders to a packet.
pub fn heard(path: &Path, samples: u64) -> Result<(), CommandError> {
    let is = ticks::to(sound::look(path)?.end, RATE);
    if (is - samples as i64).abs() > 48 + 1_024 {
        let [is, want] = [is, samples as i64].map(|n| n as f64 / f64::from(RATE));
        return Err(wrong(path, format!("{is:.3} s of sound instead of {want:.3} s")));
    }
    Ok(())
}

/// GIFs one picture after the other: all of them at once can be too much.
pub fn gif(path: &Path, w: &Wanted) -> Result<(), CommandError> {
    let odd = |e: String| wrong(path, format!("it cannot be read: {e}"));
    let file = File::open(path).map_err(|e| odd(e.to_string()))?;
    let mut from = gif::DecodeOptions::new();
    from.set_color_output(gif::ColorOutput::Indexed);
    let mut from = from.read_info(BufReader::new(file)).map_err(|e| odd(e.to_string()))?;
    let size = [from.width(), from.height()].map(u32::from);
    if size != w.size {
        return Err(wrong(path, format!("{size:?} instead of {:?} pixels", w.size)));
    }
    let colours: Vec<[u8; 3]> = from.global_palette().unwrap_or(&[]).as_chunks::<3>().0.to_vec();
    let mut seen = Sheet::new(size, Some([0; 3]));
    let (mut n, mut long) = (0, 0u64);
    while let Some(f) = from.read_next_frame().map_err(|e| odd(e.to_string()))? {
        let (left, top) = (usize::from(f.left), usize::from(f.top));
        let rows = f.buffer.chunks_exact(usize::from(f.width).max(1));
        for (y, row) in rows.enumerate().take(size[1] as usize - top.min(size[1] as usize)) {
            let at = ((top + y) * size[0] as usize + left) * 4;
            let to = seen.bgra[at..].as_chunks_mut::<4>().0;
            for (to, i) in to.iter_mut().zip(row).filter(|(_, i)| Some(**i) != f.transparent) {
                let [r, g, b] = colours.get(usize::from(*i)).copied().unwrap_or_default();
                *to = [b, g, r, 255];
            }
        }
        n += 1;
        long += u64::from(f.delay);
        let want = [(1, &w.ends[0]), (w.pictures, &w.ends[1])].into_iter().find(|e| e.0 == n);
        if let Some((_, want)) = want {
            let far = Fields::of_sheet(&seen).far(want);
            if far > FAR_GIF {
                return Err(wrong(path, format!("picture {n} looks different ({far:.0})")));
            }
        }
    }
    let want = (w.rate.seconds(w.pictures.into()) * 100.0).round() as u64;
    if (n, long) != (w.pictures, want) {
        let (long, want) = (long as f64 / 100.0, want as f64 / 100.0);
        let what = format!("{n} pictures and {long} s instead of {} and {want} s", w.pictures);
        return Err(wrong(path, what));
    }
    Ok(())
}

/// A folder of pictures.
pub fn pictures(folder: &Path, w: &Wanted) -> Result<(), CommandError> {
    let there = std::fs::read_dir(folder).map_or(0, |all| all.flatten().count());
    if there != w.pictures as usize {
        return Err(wrong(folder, format!("{there} pictures instead of {}", w.pictures)));
    }
    for (n, want) in [(0, &w.ends[0]), (w.pictures - 1, &w.ends[1])] {
        let path = folder.join(super::png::name(n, w.pictures));
        let read = image::open(&path).map_err(|e| wrong(&path, e.to_string()))?.to_rgb8();
        let size = [read.width(), read.height()];
        let mut is = Sheet::raw(size, false);
        for (to, p) in is.bgra.as_chunks_mut::<4>().0.iter_mut().zip(read.pixels()) {
            *to = [p.0[2], p.0[1], p.0[0], 255];
        }
        if size != w.size || Fields::of_sheet(&is).far(want) > 0.5 {
            return Err(wrong(&path, "it looks different".into()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(size: [u32; 2], by: u32) -> Sheet {
        let mut s = Sheet::raw(size, false);
        for (i, p) in s.bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (i as u32 % size[0], i as u32 / size[0]);
            *p = [(x * 200 / size[0] + by) as u8, (y * 200 / size[1]) as u8, by as u8, 255];
        }
        s
    }

    #[test]
    fn a_little_different_is_fine_and_another_picture_is_not() {
        for size in [[320, 180], [16, 16], [18, 90], [2, 2]] {
            let of = |by| Fields::of_sheet(&sheet(size, by));
            assert_eq!(of(0).0.len(), FIELDS * FIELDS * 3);
            assert!(of(0).far(&of(0)) == 0.0);
            assert!(of(0).far(&of(3)) < 3.0);
            assert!(of(0).far(&of(55)) > FAR, "{size:?}: {}", of(0).far(&of(55)));
        }
        // An edge that nobody sees does not count.
        let s = sheet([40, 30], 5);
        let padded = Fields::of(&Nv12::of(&s, [160, 160]), s.size);
        assert_eq!(padded, Fields::of_sheet(&s));
    }
}
