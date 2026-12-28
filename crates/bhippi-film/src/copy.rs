//! Editing copies: every picture of a film once more, small and close at hand.
//!
//! The pictures of a film lean on each other. To show one in the middle of a
//! shot, a reader goes through the ones before it first, which takes a tenth
//! of a second and more. In a copy they lean on one of their neighbours and
//! that one on none ([`lean`]), so any picture is there in two thousandths
//! (plan §7). In one go with it come the thumbnails for the timeline, and
//! from the sound its samples and its wave.

mod cache;
mod lean;
mod look;
mod squeeze;
mod strip;
mod tape;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};

use bhippi_geom::CommandError;

use crate::draw::card::Easel;
use crate::jpeg::{self, Plane, Writer};
use crate::picture::{Planes, fitted, half};
use crate::reader::{Chip, Facts, Film, Held, Kind, LARGE, trouble};
use crate::sound;
use crate::ticks;

pub(crate) use cache::AGE;
pub use cache::{Cache, Entry};
pub use look::look;
pub use strip::Strip;
pub use tape::{Tape, Waves};

use strip::{Packed, StripWriter, Whole};
use tape::TapeWriter;

/// The longer side of a copy.
const LONG: u32 = 960;
/// The same for one picture that is there for as long as wanted.
const LONG_STILL: u32 = 1920;
/// The longer side of a thumbnail.
const THUMB: u32 = 160;
/// So many a second, and never more than this many.
const THUMBS: (i64, i64) = (2, 2_000);
/// What the pictures of one film may take on the disk.
const ROOM: f64 = 2e9;
/// So many bytes one of 960 × 540 takes, more or less.
const ONE: f64 = 12_000.0;
/// So many pictures are kept together: one stands alone, the others lean on
/// it.
const GROUP: usize = 9;
/// How good those that lean are. What differs only moves by a little, so it
/// is seen less than in a picture of its own.
const REST: u32 = 55;

/// How a copy is to be made.
pub struct Wish<'a> {
    /// How many pictures are worked on at a time.
    pub threads: usize,
    /// Told how far it is, from 0 to 1.
    pub say: &'a (dyn Fn(f32) + Sync),
    /// Set to give up.
    pub stop: &'a AtomicBool,
}

impl Wish<'_> {
    fn stopped(&self, path: &Path) -> Result<(), CommandError> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(trouble("stopped", path, "Stopped.", ""));
        }
        Ok(())
    }
}

/// How large the pictures of a copy are, and how good. A very long film gets
/// smaller ones, so that it does not fill the disk.
pub fn size(facts: &Facts) -> ([u32; 2], u32) {
    if facts.kind == Kind::Still {
        return (fitted(facts.size, LONG_STILL), 92);
    }
    let count = facts.pictures.map_or(facts.rate * ticks::seconds(facts.end), f64::from);
    let all = count * ONE;
    let long = if all > ROOM { f64::from(LONG) * (ROOM / all).sqrt() } else { LONG.into() };
    (fitted(facts.size, (long as u32 / 16 * 16).max(480)), 80)
}

/// Makes the copy of a film and its thumbnails. Neither is there before all
/// of it is.
pub fn pictures(path: &Path, to: &Entry, wish: &Wish) -> Result<Facts, CommandError> {
    pictures_at(path, to, wish, &size)
}

type Size<'a> = &'a dyn Fn(&Facts) -> ([u32; 2], u32);

/// The same at a size of its own.
pub(crate) fn pictures_at(
    path: &Path,
    to: &Entry,
    wish: &Wish,
    size: Size,
) -> Result<Facts, CommandError> {
    // The graphics card reads large films three times as fast, and makes them
    // small too.
    let chip = if cfg!(test) { Chip::NONE } else { Chip { from: LARGE, stays: true } };
    let film = Film::open_with(path, &|f| size(f).0, chip)?;
    let by_chip = film.by_chip();
    let done = pictures_of(film, path, to, wish, size);
    let again = |e: &CommandError| by_chip && e.code != "stopped" && e.code != "cannot_write";
    if !done.as_ref().is_err_and(again) {
        return done;
    }
    // What it cannot read the processor may.
    pictures_of(Film::open_for(path, &|f| size(f).0)?, path, to, wish, size)
}

/// Makes a picture small: where it lies on the graphics card, that does it.
fn small(easel: Option<&Easel>, held: &dyn Held, size: [u32; 2]) -> Result<Planes, CommandError> {
    #[cfg(windows)]
    if let (Some(easel), Some(there)) = (easel, held.stays())
        && let Ok(p) = easel.small(there, size)
    {
        return Ok(p);
    }
    let _ = easel;
    held.with(|p| p.planes(size))
}

fn pictures_of(
    mut film: Film,
    path: &Path,
    to: &Entry,
    wish: &Wish,
    size: Size,
) -> Result<Facts, CommandError> {
    let easel = if film.by_chip() { Easel::shared() } else { None };
    let facts = film.facts.clone();
    let (size, quality) = size(&facts);
    let little = fitted(facts.size, THUMB);
    let step = (ticks::SECOND / THUMBS.0).max(facts.end / THUMBS.1);
    let write = |e: std::io::Error| cannot_write(path, &e);
    to.begin().map_err(write)?;
    let begin = |to: &Path, size| Whole::sure(to).and_then(|to| StripWriter::new(to, size));
    let mut copy = begin(&to.pictures(), size).map_err(write)?;
    let mut thumbs = begin(&to.thumbs(), little).map_err(write)?;

    // One reads, some make small and pack each group that is complete, one
    // writes in the right order.
    type Work = (usize, i64, bool, Arc<dyn Held>);
    type Done = (usize, Result<Vec<Ready>, CommandError>);
    let (give, work) = mpsc::sync_channel::<Work>(1);
    let (back, done) = mpsc::channel::<Done>();
    let work = Mutex::new(work);
    let groups = Mutex::new(BTreeMap::<usize, Vec<Small>>::new());
    let failed = AtomicBool::new(false);
    let (fine, rest, rough) = (Writer::new(quality), Writer::new(REST), Writer::new(75));
    film.rewind()?;
    std::thread::scope(|s| {
        for _ in 0..wish.threads.max(1) {
            let (back, work, groups) = (back.clone(), &work, &groups);
            let (fine, rest, rough, easel) = (&fine, &rest, &rough, easel.as_deref());
            s.spawn(move || {
                loop {
                    let next = work.lock().ok().and_then(|w| w.recv().ok());
                    let Some((i, at, thumb, held)) = next else { break };
                    let small = small(easel, &*held, size);
                    drop(held);
                    let group = i / GROUP;
                    let made = small.map(|p| {
                        let thumb = thumb.then(|| pack(rough, &p.to(little)));
                        let mut all = groups.lock().unwrap_or_else(PoisonError::into_inner);
                        let some = all.entry(group).or_default();
                        some.push(Small { i, at, p, thumb });
                        if some.len() == GROUP { all.remove(&group) } else { None }
                    });
                    let made = match made {
                        Ok(None) => continue,
                        Ok(Some(some)) => Ok(together(some, fine, rest)),
                        Err(e) => Err(e),
                    };
                    if back.send((group, made)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(back);
        let writer = s.spawn(|| {
            let (mut next, mut waiting) = (0, BTreeMap::new());
            let mut said = -1;
            let mut put = |some: Vec<Ready>| -> Result<(), CommandError> {
                for Ready { at, large, thumb } in some {
                    copy.push(at, &large).map_err(write)?;
                    if let Some(t) = thumb {
                        thumbs.push(at, &t).map_err(write)?;
                    }
                    let part = at as f32 / facts.end.max(1) as f32;
                    if (part * 200.0) as i32 != said {
                        said = (part * 200.0) as i32;
                        (wish.say)(part.clamp(0.0, 1.0));
                    }
                }
                Ok(())
            };
            let all = || -> Result<(), CommandError> {
                for (group, made) in done {
                    waiting.insert(group, made?);
                    while let Some(some) = waiting.remove(&next) {
                        put(some)?;
                        next += 1;
                    }
                }
                // The last ones were not enough for a whole group.
                let mut last = groups.lock().unwrap_or_else(PoisonError::into_inner);
                last.remove(&next).map_or(Ok(()), |some| put(together(some, &fine, &rest)))
            };
            let all = all();
            failed.store(all.is_err(), Ordering::Relaxed);
            all
        });
        let mut read = || -> Result<(), CommandError> {
            let (mut i, mut due) = (0, i64::MIN);
            while let Some((at, held)) = film.pass()? {
                wish.stopped(path)?;
                let thumb = at >= due;
                if thumb {
                    due = at.max(0) / step * step + step;
                }
                if failed.load(Ordering::Relaxed) || give.send((i, at, thumb, held)).is_err() {
                    break;
                }
                i += 1;
            }
            Ok(())
        };
        let read = read();
        drop(give);
        let written = writer.join().unwrap_or_else(|_| {
            Err(trouble("cannot_copy", path, "The editing copy went wrong.", "Try it again."))
        });
        written.and(read)
    })?;
    if copy.is_empty() {
        return Err(trouble("no_picture", path, "There is no picture in it.", ""));
    }
    thumbs.finish(facts.end).map_err(write)?;
    copy.finish(facts.end).map_err(write)?;
    (wish.say)(1.0);
    Ok(facts)
}

/// Makes the copy of the sound and its wave. Gives back how many samples of
/// 48 kHz there are.
pub fn sound(path: &Path, to: &Entry, wish: &Wish) -> Result<u64, CommandError> {
    hear(path, to, Some(&to.sound()), wish)
}

/// A look at a file that holds nothing but sound: only its wave is kept,
/// such a file is played as it is.
pub fn listen(path: &Path, to: &Entry, wish: &Wish) -> Result<Facts, CommandError> {
    let samples = hear(path, to, None, wish)?;
    let facts = sound::heard(path, samples)?;
    to.note(path, &facts).map_err(|e| cannot_write(path, &e))?;
    Ok(facts)
}

fn hear(path: &Path, to: &Entry, tape: Option<&Path>, wish: &Wish) -> Result<u64, CommandError> {
    let write = |e: std::io::Error| cannot_write(path, &e);
    to.begin().map_err(write)?;
    let mut tape = TapeWriter::new(tape, &to.waves()).map_err(write)?;
    let mut wrong = None;
    sound::decode(path, |s, channels| {
        if let Err(e) = tape.push(s, channels) {
            wrong = Some(write(e));
        }
        wrong.is_none() && !wish.stop.load(Ordering::Relaxed)
    })?;
    if let Some(e) = wrong {
        return Err(e);
    }
    wish.stopped(path)?;
    tape.finish().map_err(write)
}

/// A picture made small, waiting for the others of its group.
struct Small {
    i: usize,
    at: i64,
    p: Planes,
    thumb: Option<Packed>,
}

/// One to be written.
struct Ready {
    at: i64,
    large: Packed,
    thumb: Option<Packed>,
}

/// Packs a group: of what was seen without a cut the one in the middle stands
/// alone, and the others lean on it.
fn together(mut some: Vec<Small>, fine: &Writer, rest: &Writer) -> Vec<Ready> {
    some.sort_by_key(|s| s.i);
    let mut all = Vec::with_capacity(some.len());
    for shot in some.chunk_by(|a, b| !lean::is_cut(&a.p, &b.p)) {
        let mid = shot.len() / 2;
        let key = pack(fine, &shot[mid].p);
        // As it will be read, so that nothing adds up.
        let on = if shot.len() > 1 { solid(&key, &shot[mid].p) } else { None };
        let mut key = Some(key);
        for (i, s) in shot.iter().enumerate() {
            let leans = || {
                let on = on.as_ref().filter(|_| i != mid && s.p.a.is_none())?;
                let [moves, colour] = lean::lean(&s.p, on, rest)?;
                Some(Packed { on: mid as i32 - i as i32, moves, colour, ..Packed::default() })
            };
            let whole = || if i == mid { key.take() } else { None };
            let large = leans().or_else(whole).unwrap_or_else(|| pack(fine, &s.p));
            all.push((s.at, large));
        }
    }
    let ready = |(s, (at, large)): (Small, _)| Ready { at, large, thumb: s.thumb };
    some.into_iter().zip(all).map(ready).collect()
}

/// What was packed, read again. None when parts of it can be seen through.
fn solid(packed: &Packed, like: &Planes) -> Option<Planes> {
    let (size, all) = jpeg::read(&packed.colour).filter(|_| packed.clear.is_empty())?;
    let [y, u, v]: [Vec<u8>; 3] = all.try_into().ok()?;
    Some(Planes { size, y, u, v, a: None, colours: like.colours })
}

fn pack(by: &Writer, p: &Planes) -> Packed {
    let mut out = Packed::default();
    let plane = |all, size| Plane { size, all };
    let small = half(p.size);
    by.colour(plane(&p.y, p.size), plane(&p.u, small), plane(&p.v, small), &mut out.colour);
    if let Some(a) = &p.a {
        by.grey(plane(a, p.size), &mut out.clear);
    }
    out.colours = Some(p.colours);
    out
}

fn cannot_write(path: &Path, e: &std::io::Error) -> CommandError {
    let full = matches!(e.kind(), std::io::ErrorKind::StorageFull);
    let fix = if full { "Free some space on the drive." } else { "" };
    trouble("cannot_write", path, format!("Its editing copy cannot be written: {e}."), fix)
}

#[cfg(test)]
mod tests;
