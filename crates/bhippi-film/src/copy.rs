//! Editing copies: every picture of a film once more, small and by itself.
//!
//! The pictures of a film lean on each other. To show one in the middle of a
//! shot, a reader goes through the ones before it first, which takes a tenth
//! of a second and more. From a copy any picture is there in two thousandths
//! (plan §7). In one go with it come the thumbnails for the timeline, and
//! from the sound its samples and its wave.

mod cache;
mod look;
mod strip;
mod tape;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use bhippi_geom::CommandError;

use crate::jpeg::{Plane, Writer};
use crate::picture::{Planes, fitted, half};
use crate::reader::{Facts, Film, Held, Kind, trouble};
use crate::sound;
use crate::ticks;

pub use cache::{Cache, Entry};
pub use look::look;
pub use strip::Strip;
pub use tape::{Tape, Waves};

use strip::{Packed, StripWriter};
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
const ROOM: f64 = 4e9;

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
    // One of 960 × 540 takes about 45 kB.
    let all = count * 45_000.0;
    let long = if all > ROOM { f64::from(LONG) * (ROOM / all).sqrt() } else { LONG.into() };
    (fitted(facts.size, (long as u32 / 16 * 16).max(480)), 85)
}

/// Makes the copy of a film and its thumbnails. Neither is there before all
/// of it is.
pub fn pictures(path: &Path, to: &Entry, wish: &Wish) -> Result<Facts, CommandError> {
    pictures_at(path, to, wish, &size)
}

/// The same at a size of its own.
pub(crate) fn pictures_at(
    path: &Path,
    to: &Entry,
    wish: &Wish,
    size: &dyn Fn(&Facts) -> ([u32; 2], u32),
) -> Result<Facts, CommandError> {
    let mut film = Film::open_for(path, &|f| size(f).0)?;
    let facts = film.facts.clone();
    let (size, quality) = size(&facts);
    let little = fitted(facts.size, THUMB);
    let step = (ticks::SECOND / THUMBS.0).max(facts.end / THUMBS.1);
    let write = |e: std::io::Error| cannot_write(path, &e);
    to.begin().map_err(write)?;
    let mut copy = StripWriter::new(&to.pictures(), size).map_err(write)?;
    let mut thumbs = StripWriter::new(&to.thumbs(), little).map_err(write)?;

    // One reads, some make small, one writes in the right order.
    type Work = (usize, i64, bool, Arc<dyn Held>);
    type Done = (usize, i64, Result<(Packed, Option<Packed>), CommandError>);
    let (give, work) = mpsc::sync_channel::<Work>(1);
    let (back, done) = mpsc::channel::<Done>();
    let work = Mutex::new(work);
    let failed = AtomicBool::new(false);
    let (fine, rough) = (Writer::new(quality), Writer::new(75));
    film.rewind()?;
    std::thread::scope(|s| {
        for _ in 0..wish.threads.max(1) {
            let (back, work, fine, rough) = (back.clone(), &work, &fine, &rough);
            s.spawn(move || {
                loop {
                    let next = work.lock().ok().and_then(|w| w.recv().ok());
                    let Some((i, at, thumb, held)) = next else { break };
                    let made = held
                        .with(|p| p.planes(size))
                        .map(|p| (pack(fine, &p), thumb.then(|| pack(rough, &p.to(little)))));
                    if back.send((i, at, made)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(back);
        let writer = s.spawn(|| {
            let (mut next, mut waiting) = (0, std::collections::BTreeMap::new());
            let mut said = -1;
            let put = || -> Result<(), CommandError> {
                for (i, at, made) in done {
                    waiting.insert(i, (at, made));
                    while let Some((at, made)) = waiting.remove(&next) {
                        let (large, thumb) = made?;
                        copy.push(at, &large).map_err(write)?;
                        if let Some(t) = thumb {
                            thumbs.push(at, &t).map_err(write)?;
                        }
                        next += 1;
                        let part = at as f32 / facts.end.max(1) as f32;
                        if (part * 200.0) as i32 != said {
                            said = (part * 200.0) as i32;
                            (wish.say)(part.clamp(0.0, 1.0));
                        }
                    }
                }
                Ok(())
            };
            let all = put();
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
