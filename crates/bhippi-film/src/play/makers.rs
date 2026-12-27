//! The two threads that make pictures before their moment comes.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::run::{Run, Side};
use super::{All, Image, Made, Opened, Rank, State, within};
use crate::copy::Strip;
use crate::picture::Planes;
use crate::reader::{Film, Held};
use crate::sound;
use crate::talk::Say;
use crate::ticks::SECOND;

/// So many are ready before their moment, from the copy and from the film.
const AHEAD: (usize, usize) = (4, 8);
/// When nobody moved it for so long, the film itself is read for a sharp
/// picture.
const REST: i64 = SECOND * 3 / 20;
/// No screen shows more than so many pictures a second.
pub(super) const MOST: f64 = 75.0;
/// To be on time, reading the film begins so much later than the moment that
/// is seen now: jumping there takes a while.
const LEAD: i64 = SECOND * 3 / 10;
/// So long it may be behind before the copy is taken for the rest, or it
/// jumps ahead.
const PATIENCE: i64 = SECOND * 3 / 2;
/// Faster than this the film itself is not read one by one.
const FAST: f64 = 2.0;

/// A picture from the copy that is wanted.
struct Quick {
    turn: u64,
    strip: Arc<Strip>,
    i: usize,
    from: i64,
    to: i64,
    size: [u32; 2],
}

/// From the editing copy.
pub fn copy(all: &All) {
    let mut s = all.lock();
    while !s.quit {
        let now = s.now(all);
        let Some(q) = s.quick(now) else {
            s = all.wait(s, None);
            continue;
        };
        drop(s);
        let planes = q.strip.picture(q.i);
        let planes = planes.map(|p| if p.size == q.size { p } else { p.to(q.size) });
        s = all.lock();
        match planes {
            Some(planes) if s.turn == q.turn => {
                let (film, number) = (q.strip.time(q.i), Some(q.i as u32));
                let made = s.made([q.from, q.to], film, number, Rank::Copy, planes);
                s.ready.push(made);
                all.bell.notify_all();
            }
            // Damaged: without it the film itself is read.
            None if s.strip.as_ref().is_some_and(|x| Arc::ptr_eq(x, &q.strip)) => {
                s.strip = None;
                all.bell.notify_all();
            }
            _ => {}
        }
    }
}

impl State {
    /// Whether one like this is there already, waiting or on the screen.
    fn has(&self, film: i64, rank: Rank, size: [u32; 2]) -> bool {
        self.seen.is_some_and(|s| s.film == film && s.rank >= rank && s.size == size)
            || self.ready.iter().any(|m| m.film == film && m.rank >= rank && m.image.size() == size)
    }

    fn quick(&mut self, now: i64) -> Option<Quick> {
        let strip = self.strip.clone()?;
        let size = within(strip.size, self.room);
        let turn = self.turn;
        let Some(run) = self.run else {
            let i = strip.shown(self.at);
            let film = strip.time(i);
            // A sharp one of any size is better.
            let sharp = self.seen.is_some_and(|s| s.film == film && s.rank == Rank::Film);
            if sharp || self.has(film, Rank::Copy, size) {
                return None;
            }
            return Some(Quick { turn, strip, i, from: film, to: i64::MAX, size });
        };
        // The film itself keeps up: these would not be seen.
        let safe = now + (SECOND as f64 / 8.0 * run.speed) as i64;
        let sharp = self.ready.iter().filter(|m| m.rank == Rank::Film);
        let waiting = self.ready.iter().filter(|m| m.rank == Rank::Copy).count();
        if sharp.map(|m| m.to).max().is_some_and(|t| t > safe) || waiting >= AHEAD.0 {
            return None;
        }
        let next = self.along(run, now)?;
        self.next = next.then;
        Some(Quick { turn, strip, i: next.i, from: next.from, to: next.to, size })
    }

    /// The next one of a run, not before this moment. None: it is over.
    pub(super) fn along(&self, run: Run, now: i64) -> Option<Along> {
        let back = run.speed < 0.0;
        // What is over by now nobody sees.
        let at = if back { self.next.min(now) } else { self.next.max(now) };
        if run.over(at) {
            return None;
        }
        let side = run.side(at);
        let (i, a, b) = self.place(at + side.shift)?;
        let (from, to) = place(side, if i == 0 { i64::MIN } else { a }, b);
        // Closer together than a screen shows them they are left out.
        let step = (SECOND as f64 * run.speed / MOST) as i64;
        let then = if back { from.saturating_sub(1).min(at + step) } else { to.max(at + step) };
        Some(Along { i, from, to, then })
    }
}

/// A picture of a run: which one, and from when to when it is seen.
pub(super) struct Along {
    pub i: usize,
    pub from: i64,
    pub to: i64,
    /// Where the one after it is looked for.
    pub then: i64,
}

/// From when to when a picture is shown in the run, if in the film it is
/// from `a` to `b`.
fn place(side: Side, a: i64, b: i64) -> (i64, i64) {
    let from = if a == i64::MIN { a } else { a - side.shift };
    let to = if b == i64::MAX { b } else { b - side.shift };
    (from.max(side.from), to.min(side.to))
}

/// What is to be read from the film itself.
#[derive(Debug, Clone, Copy)]
enum Wish {
    /// Nothing before something changes, or before so long.
    Rest(Option<i64>),
    Open([u32; 2]),
    /// One that is close, quickly.
    Rough(i64),
    /// Exactly this one.
    Exact(i64),
    /// The next one of the run.
    Next(Run),
}

/// How far reading along with a run has come.
struct Way {
    turn: u64,
    side: Side,
    /// Since when it is behind.
    behind: Option<i64>,
    /// When the last one was given, in real time.
    gave: i64,
    /// The film has no more.
    over: bool,
}

/// The film itself, open.
struct Open {
    film: Arc<Opened>,
    /// The size its pictures come at.
    gives: [u32; 2],
    reader: Film,
    way: Option<Way>,
}

/// From the film itself.
pub fn film(all: &All) {
    let mut open: Option<Open> = None;
    let mut s = all.lock();
    while !s.quit {
        if open.as_ref().is_some_and(|o| !s.is(&o.film)) {
            drop(s);
            open = None;
            s = all.lock();
            continue;
        }
        let wish = s.wish(all, open.as_ref());
        let (turn, room, run, Some(now)) = (s.turn, s.room, s.run, s.film.clone()) else {
            s = all.wait(s, None);
            continue;
        };
        let size = within(s.facts.as_ref().map_or(room, |f| f.size), room);
        if let Wish::Rest(t) = wish {
            s = all.wait(s, t);
            continue;
        }
        drop(s);
        match (wish, &mut open) {
            (Wish::Open(room), _) => open = start(all, &now, room),
            (Wish::Rough(at), Some(o)) => {
                let found = o.reader.key(at).ok().flatten();
                give(all, turn, found, Rank::Rough, size, &o.reader);
            }
            (Wish::Exact(at), Some(o)) => {
                let stop = || all.sound.turn.load(Ordering::Acquire) != turn;
                let at = run.map_or(at, |r| r.film(at));
                let found = o.reader.held(at, &stop).ok().flatten();
                if !stop() {
                    give(all, turn, found, Rank::Film, size, &o.reader);
                }
            }
            (Wish::Next(run), Some(o)) => o.next(all, turn, run, size),
            _ => {}
        }
        s = all.lock();
    }
}

fn start(all: &All, film: &Arc<Opened>, room: [u32; 2]) -> Option<Open> {
    #[cfg(test)]
    crate::host::deadly(&film.path);
    match Film::open_for(&film.path, &|f| within(f.size, room)) {
        Ok(reader) => {
            let times = reader.all_times().map(Arc::from);
            all.opened(film, &reader.facts, times);
            let gives = within(reader.facts.size, room);
            Some(Open { film: film.clone(), gives, reader, way: None })
        }
        Err(e) => {
            // Nothing to see, but something to hear.
            if e.code == "no_picture"
                && let Ok(facts) = sound::look(&film.path)
            {
                all.opened(film, &facts, None);
                return None;
            }
            let mut s = all.lock();
            if s.is(film) {
                s.broken = true;
                // With a copy it goes on without the film.
                let copy = s.strip.is_some();
                drop(s);
                if !copy {
                    all.tell(film.number, Say::Failed { error: e.into() });
                }
            }
            None
        }
    }
}

/// One for where it stands.
fn give(
    all: &All,
    turn: u64,
    found: Option<(i64, Arc<dyn Held>)>,
    rank: Rank,
    size: [u32; 2],
    reader: &Film,
) {
    let Some((film, held)) = found else { return };
    let Ok(planes) = held.with(|p| p.planes(size)) else { return };
    let span = reader.span(film);
    let number = span.map(|s| s.0 as u32);
    let mut s = all.lock();
    if s.turn != turn {
        return;
    }
    // While it plays: where this lies in the run.
    let (mut from, mut to) = (film, i64::MAX);
    if let Some(run) = s.run {
        let side = run.side(all.clock.now());
        let long = SECOND as f64 / reader.facts.rate.max(1.0);
        (from, to) = place(side, film, span.map_or(film + long as i64, |s| s.2));
    }
    let made = s.made([from, to], film, number, rank, planes);
    s.ready.push(made);
    drop(s);
    all.bell.notify_all();
}

impl State {
    /// A picture of a film that was made for now.
    fn made(
        &self,
        [from, to]: [i64; 2],
        film: i64,
        number: Option<u32>,
        rank: Rank,
        planes: Planes,
    ) -> Made {
        // Of a film each moment looks like itself.
        let (order, mark, image) = (self.order, film as u64, Image::Planes(planes));
        Made { order, from, to, film, number, mark, rank, took: 0.0, image }
    }

    fn wish(&self, all: &All, open: Option<&Open>) -> Wish {
        use Wish::{Exact, Next, Open, Rest, Rough};
        if self.film.is_none() || self.broken || self.only_sound() {
            return Rest(None);
        }
        let Some(facts) = &self.facts else { return Open(self.room) };
        let size = within(facts.size, self.room);
        // The copy is as good when there is no room for more.
        let copy = self.strip.as_ref().map(|s| within(s.size, self.room));
        if copy.is_some_and(|c| f64::from(size[0]) <= f64::from(c[0]) * 1.05) {
            return Rest(None);
        }
        let wish = match self.run {
            None => {
                let there = |rank| {
                    let same = |turn, r: Rank, s| turn == self.turn && r >= rank && s == size;
                    self.seen.is_some_and(|s| same(s.turn, s.rank, s.size))
                        || self.ready.iter().any(|m| same(self.turn, m.rank, m.image.size()))
                };
                // The right one may be on the screen since the turn before.
                let film = self.place(self.at).map(|p| p.1);
                let same = film.is_some_and(|f| self.has(f, Rank::Film, size));
                // Its beginning is never mistaken for the one after it.
                let at = film.unwrap_or(self.at);
                let gone = all.clock.time.now() - self.moved;
                if same || there(Rank::Film) {
                    return Rest(None);
                } else if copy.is_some() && gone < REST {
                    return Rest(Some(REST - gone));
                } else if copy.is_none() && self.drag && !there(Rank::Rough) {
                    Rough(at)
                } else {
                    Exact(at)
                }
            }
            Some(run) if (0.0..=FAST).contains(&run.speed) => {
                let waiting = self.ready.iter().filter(|m| m.rank == Rank::Film).count();
                let over = open.and_then(|o| o.way.as_ref());
                let over = over.is_some_and(|w| w.turn == self.turn && w.over);
                if over || waiting >= AHEAD.1 || (self.tired && copy.is_some()) {
                    return Rest(None);
                }
                Next(run)
            }
            Some(_) if copy.is_some() => return Rest(None),
            // No copy, and too fast to read all: one here and one there.
            Some(run) => {
                let now = all.clock.now();
                let fresh = |from: i64, to: i64| from <= now && now < to;
                let seen = self.ready.iter().any(|m| fresh(m.from, m.to))
                    || self.seen.is_some_and(|s| {
                        let old = (now - s.from) as f64 / run.speed;
                        s.turn == self.turn && old < SECOND as f64 / 15.0
                    });
                if seen {
                    return Rest(Some(SECOND / 60));
                }
                Exact(now)
            }
        };
        match open {
            // A little larger than what it gives does not matter.
            Some(o) if f64::from(size[0]) <= f64::from(o.gives[0]) * 1.05 => wish,
            _ => Open(self.room),
        }
    }
}

impl Open {
    /// Reads the next picture of a run and gives it, unless it is too late.
    fn next(&mut self, all: &All, turn: u64, run: Run, size: [u32; 2]) {
        let stop = || all.sound.turn.load(Ordering::Acquire) != turn;
        let real = all.clock.time.now();
        let now = all.clock.now();
        let copy = all.lock().strip.is_some();
        let long = (SECOND as f64 / self.reader.facts.rate.max(1.0)) as i64;
        let lead = (LEAD as f64 * run.speed) as i64;
        let found = match &mut self.way {
            Some(w) if w.turn == turn => {
                let late = w.behind.is_some_and(|t| real - t > PATIENCE);
                if late && copy {
                    all.lock().tired = true;
                    return;
                }
                if late {
                    // Nothing else shows this film: leave some out.
                    w.side = run.side(now + lead);
                    w.behind = Some(real);
                    self.reader.held(now + lead + w.side.shift, &stop)
                } else {
                    self.reader.pass()
                }
            }
            _ => {
                // It may stand right there already. If it has to jump, the
                // copy is seen until it comes.
                let here = self.reader.place();
                let near = here.is_some_and(|h| (run.start - SECOND..=run.start).contains(&h));
                let at = if copy && !near { now + lead } else { now };
                let side = run.side(at);
                self.way = Some(Way { turn, side, behind: None, gave: real, over: false });
                self.reader.held(at + side.shift, &stop)
            }
        };
        let Some(way) = &mut self.way else { return };
        let mut found = found.ok().flatten();
        // Where a part begins again, the film does too.
        if way.side.to != i64::MAX
            && found.as_ref().is_none_or(|(film, _)| film - way.side.shift >= way.side.to)
        {
            way.side = run.side(way.side.to);
            found = self.reader.held(way.side.from + way.side.shift, &stop).ok().flatten();
        }
        let Some((film, held)) = found else {
            way.over = true;
            return;
        };
        if stop() {
            return;
        }
        let span = self.reader.span(film);
        let first = span.is_some_and(|s| s.0 == 0);
        let next = span.map_or(film + long, |s| s.2);
        let (from, to) = place(way.side, if first { i64::MIN } else { film }, next);
        let (now, real) = (all.clock.now(), all.clock.time.now());
        if to <= now && run.speed > 0.0 {
            way.behind.get_or_insert(real);
            // Still one from time to time, when there is nothing else to see.
            if copy || real - way.gave < SECOND / 10 {
                return;
            }
        } else {
            way.behind = None;
        }
        let Ok(planes) = held.with(|p| p.planes(size)) else { return };
        way.gave = real;
        let number = span.map(|s| s.0 as u32);
        let mut s = all.lock();
        if s.turn == turn {
            let made = s.made([from, to], film, number, Rank::Film, planes);
            s.ready.push(made);
            drop(s);
            all.bell.notify_all();
        }
    }
}
