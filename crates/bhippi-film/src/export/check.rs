//! Looks at a finished file as a player would, before it gets its name: is
//! everything in it, and does it begin and end with the right pictures?

use std::fs::File;
use std::io::BufReader;
use std::panic::resume_unwind;
use std::path::Path;
use std::sync::Arc;

use bhippi_geom::CommandError;
use bhippi_video::time::Rate;
use serde::{Deserialize, Serialize};

use super::mp4::PACKET;
use super::nv12::Nv12;
use crate::draw::Sheet;
use crate::reader::{Facts, Film, trouble};
use crate::sound::{self, RATE};
use crate::{table, ticks};

/// So many fields across a picture and down.
const FIELDS: usize = 16;
/// So far from what was drawn they may be on the whole. Packing changes a
/// picture a little; another picture, or wrong colours, is further away.
const FAR: f64 = 9.0;
/// So many readers look at a film together, unless it is larger than this.
/// More of them take longer to open it than they save.
const READERS: usize = 2;
const SMALL: u32 = 4_096 * 2_304;
/// GIFs have few colours.
const FAR_GIF: f64 = 18.0;

/// A picture as a few fields: how bright each is, and its two colours.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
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

/// The sound of a film may begin so many seconds before its pictures, and end
/// so long after them.
const MOMENT: f64 = 0.1;

/// What a finished file has to be.
pub struct Wanted {
    pub size: [u32; 2],
    pub rate: Rate,
    pub pictures: u32,
    /// Some of its pictures as they were drawn, in their order: the first,
    /// the last and maybe a few between them.
    pub some: Vec<(u32, Fields)>,
    /// Samples of sound.
    pub sound: Option<u64>,
}

fn wrong(path: &Path, what: String) -> CommandError {
    let fix = "Export it again. If that does not help, choose H.264 without the encoder chip.";
    trouble("not_right", path, format!("The finished file is not right: {what}."), fix)
}

/// The lists of an MP4 file: every picture has to be there, at its time.
pub fn lists(path: &Path, w: &Wanted) -> Result<(), CommandError> {
    let no = |what: String| Err(wrong(path, what));
    let Some(all) = table::read(path).map_err(|e| wrong(path, e.to_string()))? else {
        return no("its lists cannot be read".into());
    };
    // A hundredth of a thousandth of a second.
    let near = |a: i64, b: i64| (a - b).abs() <= ticks::SECOND / 100_000;
    let Some(film) = all.video else { return no("there are no pictures in it".into()) };
    if film.times.len() != w.pictures as usize || film.size != w.size {
        let ([a, b], n) = (film.size, film.times.len());
        let [c, d] = w.size;
        return no(format!("{n} pictures of {a} × {b} instead of {} of {c} × {d}", w.pictures));
    }
    let late = |(n, at): &(usize, &i64)| !near(**at, ticks::begin(*n as i64, w.rate));
    if let Some((n, _)) = film.times.iter().enumerate().find(late) {
        return no(format!("picture {} is not at its time", n + 1));
    }
    let end = ticks::begin(w.pictures.into(), w.rate);
    if !near(film.end, end) {
        return no("the last picture does not stay as long as it should".into());
    }
    // The last packet may hold more than is heard of it.
    let packets = all.sound.map(|s| ticks::to(s.end, RATE));
    match (packets, w.sound.map(|n| n as i64)) {
        (Some(is), Some(n)) if (n - 1..=n + i64::from(PACKET)).contains(&is) => Ok(()),
        (None, None) => Ok(()),
        _ => no("its sound does not end with it".into()),
    }
}

/// A finished film, opened by the reader every film goes through.
pub struct Opened<'a> {
    path: &'a Path,
    films: Vec<Film>,
    /// Pictures that are the same may have become one.
    fewer: bool,
}

/// A picture that moves. One that is too large to be kept in memory is not
/// looked at.
pub fn moving(path: &Path, w: &Wanted) -> Result<(), CommandError> {
    match Film::moving(path) {
        Err(e) if e.code == "too_large" => Ok(()),
        film => Opened { path, films: vec![film?], fewer: true }.look(w),
    }
}

impl<'a> Opened<'a> {
    /// `lists`: they were looked at and are right. Then a kind of film this
    /// PC cannot show is good as well.
    pub fn new(path: &'a Path, w: &Wanted, lists: bool) -> Result<Self, CommandError> {
        // The last picture needs many that are packed before it. Somebody
        // else looks at it in the meantime.
        let large = w.size.iter().product::<u32>() > SMALL;
        let n = if large || w.some.len() < 2 { 1 } else { READERS };
        let films = std::thread::scope(|s| {
            let all: Vec<_> = (0..n).map(|_| s.spawn(|| Film::open(path))).collect();
            all.into_iter().map(|t| t.join().unwrap_or_else(|e| resume_unwind(e))).collect()
        });
        match films {
            Err(CommandError { code, .. }) if lists && code == "no_codec" => {
                Ok(Self { path, films: Vec::new(), fewer: false })
            }
            films => Ok(Self { path, films: films?, fewer: false }),
        }
    }

    pub fn look(mut self, w: &Wanted) -> Result<(), CommandError> {
        let Some(first) = self.films.first_mut() else { return Ok(()) };
        let more = first.at(0)?.map_or(0, |p| p.0.max(0));
        self.facts(&self.films[0].facts, w)?;
        // In some kinds of files the sound begins a moment earlier, as its
        // coder wants it, and the pictures do not wait for it.
        let one = ticks::from_seconds(1.0 / w.rate.per_second());
        let most = if w.sound.is_some() { ticks::from_seconds(MOMENT) } else { one / 2 };
        if more > most {
            let what = format!("it begins after {:.3} s", ticks::seconds(more));
            return Err(wrong(self.path, what));
        }
        let parts = shares(&w.some, self.films.len());
        let path = self.path;
        let look = |film: &mut Film, some: &[(u32, Fields)]| {
            some.iter().try_for_each(|(n, want)| {
                let at = ticks::begin((*n).into(), w.rate) + more;
                picture(film, path, (at, one), *n, want)
            })
        };
        std::thread::scope(|s| {
            let films = self.films.iter_mut().zip(parts);
            let all: Vec<_> = films.map(|(f, some)| s.spawn(move || look(f, some))).collect();
            all.into_iter().try_for_each(|t| t.join().unwrap_or_else(|e| resume_unwind(e)))
        })
    }

    fn facts(&self, f: &Facts, w: &Wanted) -> Result<(), CommandError> {
        let no = |what: String| Err(wrong(self.path, what));
        if f.size != w.size {
            return no(format!("{:?} instead of {:?} pixels", f.size, w.size));
        }
        if self.fewer {
            return Ok(());
        }
        if let Some(n) = f.pictures.filter(|n| *n != w.pictures) {
            return no(format!("{n} pictures instead of {}", w.pictures));
        }
        let long = w.rate.seconds(w.pictures.into());
        let one = 1.01 / w.rate.per_second();
        // The sound may end a little later.
        let more = if w.sound.is_some() { MOMENT } else { 0.0 };
        let far = ticks::seconds(f.end) - long;
        if far < -one || far > one + more {
            return no(format!("{:.3} s instead of {long:.3} s", ticks::seconds(f.end)));
        }
        Ok(())
    }
}

/// So many readers share these pictures: one has the last one, the others all
/// before it.
fn shares(some: &[(u32, Fields)], n: usize) -> Vec<&[(u32, Fields)]> {
    if n < 2 || some.len() < 2 {
        return vec![some];
    }
    let (before, last) = some.split_at(some.len() - 1);
    before.chunks(before.len().div_ceil(n - 1)).chain([last]).collect()
}

/// Whether this picture of a film is there at its time and looks as it was
/// drawn.
fn picture(
    film: &mut Film,
    path: &Path,
    (at, one): (i64, i64),
    n: u32,
    want: &Fields,
) -> Result<(), CommandError> {
    let no = |what: String| Err(wrong(path, format!("picture {} {what}", n + 1)));
    let Some((begun, picture)) = film.at(at)? else { return no("is not there".into()) };
    if (begun - at).abs() > one / 2 {
        let (begun, at) = (ticks::seconds(begun), ticks::seconds(at));
        return no(format!("begins at {begun:.3} s, not {at:.3} s"));
    }
    let small = picture.small(picture.upright());
    let is = Fields::of_sheet(&Sheet { size: small.size, bgra: small.bgra, clear: false });
    let far = is.far(want);
    if far > FAR { no(format!("looks different ({far:.0})")) } else { Ok(()) }
}

/// Its sound is as long as it should be, to a thousandth of a second. So many
/// samples `more` may be in packets that hold more than is heard of them.
pub fn heard(path: &Path, samples: u64, more: u32) -> Result<(), CommandError> {
    let right = |is: i64| (-48..=48 + i64::from(more)).contains(&(is - samples as i64));
    let mut is = ticks::to(sound::look(path)?.end, RATE);
    if !right(is) {
        // What is said of a file may be rounded, FLAC to whole seconds.
        is = sound::decode(path, |_, _| true)? as i64;
    }
    if !right(is) {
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
        if let Some((_, want)) = w.some.iter().find(|s| s.0 + 1 == n) {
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

/// A folder of pictures. `some` are files as they have to be in it.
pub fn pictures(
    folder: &Path,
    w: &Wanted,
    end: &str,
    some: &[(u32, Arc<Vec<u8>>)],
) -> Result<(), CommandError> {
    let there = std::fs::read_dir(folder).map_or(0, |all| all.flatten().count());
    if there != w.pictures as usize {
        return Err(wrong(folder, format!("{there} pictures instead of {}", w.pictures)));
    }
    for (n, want) in some {
        let path = folder.join(super::png::name(*n, w.pictures, end));
        let is = std::fs::read(&path).map_err(|e| wrong(&path, e.to_string()))?;
        let size = image::load_from_memory(&is).map(|p| [p.width(), p.height()]);
        if is != **want || size.ok() != Some(w.size) {
            return Err(wrong(&path, "it is not what was drawn".into()));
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
