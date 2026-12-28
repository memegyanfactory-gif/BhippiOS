//! Plays a film: its sound through the speakers, its pictures onto a screen
//! that somebody else shows. [`talk`](crate::talk) says what can be asked.
//!
//! The sound leads (`clock`). Two threads make pictures a little ahead of
//! it: one from the editing copy, where any picture is there in two
//! thousandths of a second, one from the film itself, which is sharper and
//! takes its time. A third shows whichever is best when its moment comes, so
//! nothing that is slow can hold up what is seen.
//!
//! A video that is being made is played the same way; its pictures are drawn
//! (`video`).

mod clock;
mod feed;
mod makers;
mod remote;
mod run;
pub(crate) mod save;
mod serve;
mod speaker;
mod video;

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::copy::{Cache, Entry, Strip, Tape};
use crate::draw::Sheet;
use crate::kept::Kept;
use crate::picture::Planes;
use crate::reader::{Facts, Kind};
use crate::sound::{Live, Stereo};
use crate::talk::{Ask, Said, Say, Shown};
use crate::ticks::{self, SECOND};

use clock::{Clock, Time};
use feed::{Feeder, Sounds, Speakers, Tell};
use run::Run;
use speaker::Shared;
use video::hand::Cards;

pub use remote::Remote;
pub use serve::serve;

/// How fast and how slow a film can go.
const SPEEDS: (f64, f64) = (0.1, 8.0);

/// Where pictures are painted.
pub trait Screen: Send {
    /// Gives `paint` room for a picture of this size, four bytes a pixel,
    /// and shows it. Says which one it was.
    fn show(&mut self, size: [u32; 2], paint: &mut dyn FnMut(&mut [u8])) -> u64;
}

pub struct Player {
    all: Arc<All>,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

/// What the threads have in common.
struct All {
    state: Mutex<State>,
    /// Rings when anything in the state changed.
    bell: Condvar,
    clock: Arc<Clock>,
    sound: Arc<Shared>,
    feeder: Feeder,
    /// Finished pictures of a video.
    kept: Mutex<Kept<video::Key, video::Drawn>>,
    /// Who draws them, where there is one.
    cards: Cards,
    say: Box<dyn Fn(Said) + Send + Sync>,
}

/// A film that was asked for, or a video: then the folder its paths begin at.
struct Opened {
    number: u64,
    path: PathBuf,
    /// Where its copy is, or will be.
    entry: Option<Entry>,
}

struct State {
    quit: bool,
    /// Grows with everything that makes prepared pictures worthless.
    turn: u64,
    /// Grows with every turn, and whenever a video looks another way: what
    /// was made later is better.
    order: u64,
    film: Option<Arc<Opened>>,
    facts: Option<Facts>,
    /// The copy, when it is there.
    strip: Option<Arc<Strip>>,
    /// When each picture begins, as the film itself says.
    times: Option<Arc<[i64]>>,
    /// The film itself cannot be read.
    broken: bool,
    room: [u32; 2],
    /// Where it stands.
    at: i64,
    /// While it plays.
    run: Option<Run>,
    /// To be played as soon as it can: the film opens, or is being dragged.
    soon: bool,
    drag: bool,
    /// When it was last moved, in real time.
    moved: i64,
    speed: f64,
    round: Option<[i64; 2]>,
    ready: Vec<Made>,
    seen: Option<Seen>,
    /// The run's time of the next picture from the copy.
    next: i64,
    /// Reading the film itself is too slow for this run.
    tired: bool,
    late: u32,
    /// A video that is being made, instead of a film.
    draw: video::Drawing,
}

/// A picture that waits for its moment.
struct Made {
    order: u64,
    /// From when to when it is shown, in the run's time; in the film's when
    /// it stands.
    from: i64,
    to: i64,
    /// When it begins in the film, and which one it is.
    film: i64,
    number: Option<u32>,
    /// Two with the same mark look the same.
    mark: u64,
    rank: Rank,
    /// Seconds.
    took: f32,
    image: Image,
}

enum Image {
    Planes(Planes),
    Sheet(Arc<Sheet>),
}

impl Image {
    fn size(&self) -> [u32; 2] {
        match self {
            Image::Planes(p) => p.size,
            Image::Sheet(s) => s.size,
        }
    }

    fn is_clear(&self) -> bool {
        match self {
            Image::Planes(p) => p.a.is_some(),
            Image::Sheet(s) => s.clear,
        }
    }

    fn paint(&self, out: &mut [u8]) {
        match self {
            Image::Planes(p) => p.paint(p.size, out),
            Image::Sheet(s) => out.copy_from_slice(&s.bgra),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    /// Only close to the one that was asked for, or smaller.
    Rough,
    Copy,
    Film,
}

/// The picture on the screen.
#[derive(Debug, Clone, Copy)]
struct Seen {
    turn: u64,
    order: u64,
    from: i64,
    film: i64,
    number: Option<u32>,
    mark: u64,
    rank: Rank,
    size: [u32; 2],
}

/// The largest size with these proportions in this room, never larger than
/// it is.
pub fn within(size: [u32; 2], room: [u32; 2]) -> [u32; 2] {
    let part = |i: usize| f64::from(room[i].max(1)) / f64::from(size[i].max(1));
    let k = part(0).min(part(1)).min(1.0);
    size.map(|n| ((f64::from(n) * k).round() as u32).max(1))
}

impl Player {
    pub fn new(screen: impl Screen + 'static, say: impl Fn(Said) + Send + Sync + 'static) -> Self {
        Self::with(Box::new(screen), Box::new(say), Time::real(), Speakers::Real)
    }

    fn with(
        screen: Box<dyn Screen>,
        say: Box<dyn Fn(Said) + Send + Sync>,
        time: Time,
        speakers: Speakers,
    ) -> Self {
        let clock = Arc::new(Clock::new(time));
        let sound = Arc::new(Shared::new(clock.clone()));
        let feeder = Feeder::new(sound.clone(), speakers);
        let (state, bell) = (Mutex::new(State::new()), Condvar::new());
        let kept = Mutex::new(Kept::new(video::room()));
        let cards = Cards::default();
        let all = Arc::new(All { state, bell, clock, sound, feeder, kept, cards, say });
        let (a, b, c) = (all.clone(), all.clone(), all.clone());
        let threads = [
            thread("show", move || show(&a, screen)),
            thread("copy", move || makers::copy(&b)),
            thread("film", move || makers::film(&c)),
        ];
        Self { all, threads: Mutex::new(threads.into_iter().flatten().collect()) }
    }

    /// Does what is asked. Never waits for a file longer than for its first
    /// bytes.
    pub fn ask(&self, ask: Ask) {
        let all = &*self.all;
        match ask {
            Ask::Open { film, path, copies, at } => self.open(film, path, copies, at),
            Ask::Copied => self.copied(),
            Ask::Video { film, text, base, copies, comp, at, without } => {
                self.video(video::Whole { film, text, base, copies, comp, at, without });
            }
            Ask::Change { version, patch } => self.change(version, &[patch]),
            Ask::Comp { comp, at } => self.comp(comp.as_deref(), at),
            Ask::Files { path } => self.files(path.as_deref()),
            Ask::Room { size } => {
                let mut s = all.lock();
                s.room = size.map(|n| n.max(1));
                s.resized(all);
            }
            Ask::Seek { at, drag } => self.seek(at, drag),
            Ask::Step { by } => {
                if all.lock().run.is_some() {
                    self.play(false);
                }
                let mut s = all.lock();
                let at = s.step(by);
                s.stand(all, at);
                let (film, sound) = (s.number(), s.only_sound());
                drop(s);
                if sound {
                    all.tell(film, Say::Heard { at, loud: [0.0; 2] });
                }
            }
            Ask::Play { on } => self.play(on),
            Ask::Speed { speed } => {
                let sign = if speed < 0.0 { -1.0 } else { 1.0 };
                let mut s = all.lock();
                s.speed = speed.abs().clamp(SPEEDS.0, SPEEDS.1) * sign;
                s.again(all);
            }
            Ask::Volume { volume } => all.sound.set_volume(volume),
            Ask::Round { part } => {
                let mut s = all.lock();
                s.round = part;
                s.again(all);
            }
            Ask::Save { to } => self.save(to),
            Ask::Close => all.lock().close(all),
            Ask::Quit => all.lock().quit = true,
        }
        all.bell.notify_all();
    }

    fn open(&self, number: u64, path: PathBuf, copies: Option<PathBuf>, at: i64) {
        let all = &*self.all;
        let entry = copies.and_then(|c| Cache::new(c, u64::MAX).entry(&path).ok());
        let facts = entry.as_ref().and_then(Entry::facts);
        // Both or neither: the film says what is in it, or its copy does.
        let strip = facts.as_ref().and(entry.as_ref()).and_then(strip);
        entry.iter().for_each(Entry::used);
        let facts = facts.filter(|f| strip.is_some() || f.kind == Kind::Sound);
        all.lock().close(all);
        if let Some(facts) = &facts {
            all.feeder.tell(Tell::Source(sounds(&path, entry.as_ref(), facts)));
            all.tell(number, Say::Opened { facts: facts.clone(), copy: true });
        }
        let mut s = all.lock();
        s.film = Some(Arc::new(Opened { number, path, entry }));
        (s.strip, s.facts) = (strip, facts);
        let at = at.clamp(0, s.end());
        s.stand(all, at);
    }

    /// Its copy has grown since the film was opened.
    fn copied(&self) {
        let all = &*self.all;
        let Some(film) = all.lock().film.clone() else { return };
        let Some(entry) = &film.entry else { return };
        if let Ok(tape) = Tape::open(&entry.sound()) {
            all.feeder.tell(Tell::Better(Box::new(tape)));
        }
        let strip = strip(entry);
        let mut s = all.lock();
        if strip.is_some()
            && s.strip.is_none()
            && s.film.as_ref().is_some_and(|f| Arc::ptr_eq(f, &film))
        {
            s.strip = strip;
        }
    }

    fn seek(&self, at: i64, drag: bool) {
        let all = &*self.all;
        let mut s = all.lock();
        let at = at.clamp(0, s.end());
        all.feeder.tell(Tell::Wake);
        // While it is dragged it stands, and plays on when it is let go.
        s.soon |= s.run.is_some();
        s.drag = drag;
        s.stand(all, at);
        if s.soon && !drag {
            s.go(all, at);
        }
    }

    fn play(&self, on: bool) {
        let all = &*self.all;
        let mut s = all.lock();
        s.soon = on && s.drag;
        if on && s.run.is_none() && !s.drag {
            let at = s.begin();
            s.go(all, at);
        } else if let (false, Some(run)) = (on, s.run) {
            let at = run.film(s.now(all));
            // On the picture that is seen, not somewhere in it.
            let at = s.place(at).map_or(at, |p| p.1.max(0));
            s.stand(all, at);
        }
        let (film, on, at) = (s.number(), s.run.is_some() || s.soon, s.at);
        drop(s);
        all.tell(film, Say::Playing { on, at });
    }
}

fn thread(name: &str, work: impl FnOnce() + Send + 'static) -> Option<JoinHandle<()>> {
    std::thread::Builder::new().name(name.into()).spawn(work).ok()
}

impl Drop for Player {
    fn drop(&mut self) {
        self.ask(Ask::Quit);
        let threads = self.threads.get_mut().unwrap_or_else(PoisonError::into_inner);
        threads.drain(..).for_each(|t| drop(t.join()));
    }
}

fn strip(entry: &Entry) -> Option<Arc<Strip>> {
    Strip::open(&entry.pictures()).ok().map(Arc::new)
}

/// The sound of a film from the best place there is.
fn sounds(path: &Path, entry: Option<&Entry>, facts: &Facts) -> Option<Box<dyn Sounds>> {
    facts.sound.as_ref()?;
    let tape = entry.and_then(|e| Tape::open(&e.sound()).ok());
    Some(match tape {
        Some(t) => Box::new(t),
        None => Box::new(Live::new(path)),
    })
}

impl Sounds for Live {
    fn read(&mut self, from: i64, out: &mut [Stereo]) {
        Live::read(self, from, out);
    }

    fn prepare(&mut self) {
        Live::prepare(self);
    }
}

impl All {
    fn tell(&self, film: u64, say: Say) {
        (self.say)(Said { film, say });
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Until something changed, or for so long.
    fn wait<'a>(&self, s: MutexGuard<'a, State>, long: Option<i64>) -> MutexGuard<'a, State> {
        // Time that a test turns by hand rings no bell. Whoever waits for the
        // bell alone has to hear it in a test too.
        let real = self.clock.time.is_real();
        let long = long.map(|t| if real { t } else { ticks::of(1, 1_000) });
        match long {
            Some(t) => {
                let t = Duration::from_secs_f64(ticks::seconds(t.max(0)));
                self.bell.wait_timeout(s, t).unwrap_or_else(PoisonError::into_inner).0
            }
            None => self.bell.wait(s).unwrap_or_else(PoisonError::into_inner),
        }
    }

    /// The film was opened: it says what is in it.
    fn opened(&self, film: &Arc<Opened>, facts: &Facts, times: Option<Arc<[i64]>>) {
        let mut s = self.lock();
        if !s.is(film) {
            return;
        }
        s.times = times;
        if s.facts.is_some() {
            return;
        }
        s.facts = Some(facts.clone());
        self.feeder.tell(Tell::Source(sounds(&film.path, film.entry.as_ref(), facts)));
        let copy = s.strip.is_some();
        let (at, soon) = (s.at.clamp(0, facts.end), s.soon && !s.drag);
        s.at = at;
        if soon {
            s.go(self, at);
        }
        drop(s);
        self.tell(film.number, Say::Opened { facts: facts.clone(), copy });
        if soon {
            self.tell(film.number, Say::Playing { on: true, at });
        }
        self.bell.notify_all();
    }
}

impl State {
    fn new() -> Self {
        Self {
            quit: false,
            turn: 0,
            order: 0,
            film: None,
            facts: None,
            strip: None,
            times: None,
            broken: false,
            room: [960, 540],
            at: 0,
            run: None,
            soon: false,
            drag: false,
            moved: 0,
            speed: 1.0,
            round: None,
            ready: Vec::new(),
            seen: None,
            next: 0,
            tired: false,
            late: 0,
            draw: video::Drawing::default(),
        }
    }

    fn is(&self, film: &Arc<Opened>) -> bool {
        self.film.as_ref().is_some_and(|f| Arc::ptr_eq(f, film))
    }

    /// The film's number; 0 without one.
    fn number(&self) -> u64 {
        self.film.as_ref().map_or(0, |f| f.number)
    }

    fn end(&self) -> i64 {
        self.facts.as_ref().map_or(i64::MAX, |f| f.end)
    }

    /// There is nothing to see.
    fn only_sound(&self) -> bool {
        self.facts.as_ref().is_some_and(|f| f.kind == Kind::Sound)
    }

    /// Where it is: the run's time while it plays.
    fn now(&self, all: &All) -> i64 {
        if self.run.is_some() { all.clock.now() } else { self.at }
    }

    fn turn(&mut self, all: &All, at: i64) {
        self.turn += 1;
        self.order += 1;
        self.ready.clear();
        self.draw.anew();
        self.at = at;
        self.moved = all.clock.time.now();
        all.clock.stand(self.turn, at);
        all.sound.turn.store(self.turn, Ordering::Release);
    }

    /// Stands at this moment of the film.
    fn stand(&mut self, all: &All, at: i64) {
        if self.run.take().is_some() {
            all.feeder.tell(Tell::Stop);
        }
        self.turn(all, at);
    }

    /// Plays from this moment of the film on.
    fn go(&mut self, all: &All, at: i64) {
        if self.facts.is_none() {
            self.soon = true;
            return;
        }
        self.turn(all, at);
        let run = Run::new(at, self.speed, self.round, self.end());
        (self.soon, self.drag, self.tired, self.next, self.late) = (false, false, false, at, 0);
        self.run = Some(run);
        self.draw.short = 0;
        all.feeder.tell(Tell::Go(self.turn, run));
    }

    /// The same from here on, with another speed or another part.
    fn again(&mut self, all: &All) {
        if let Some(run) = self.run {
            let at = run.film(self.now(all));
            self.go(all, at);
        }
    }

    /// Where playing begins: at the end once more from the front.
    fn begin(&self) -> i64 {
        let last = self.place(self.end()).map_or(self.end(), |p| p.1);
        let [a, b] = self.round.unwrap_or([0, self.end()]);
        if self.speed > 0.0 && (self.at >= last || self.at >= b && self.round.is_some()) {
            a
        } else if self.speed < 0.0 && self.at <= a {
            b
        } else {
            self.at
        }
    }

    fn close(&mut self, all: &All) {
        self.stand(all, 0);
        all.feeder.tell(Tell::Source(None));
        let (quit, turn, room, speed) = (self.quit, self.turn, self.room, self.speed);
        let (order, moved) = (self.order, self.moved);
        *self = Self { quit, turn, order, room, speed, moved, ..Self::new() };
        all.kept.lock().unwrap_or_else(PoisonError::into_inner).keep(|_| false);
    }

    /// Which picture is shown at this moment of the film, when it begins and
    /// when the next one does.
    fn place(&self, at: i64) -> Option<(usize, i64, i64)> {
        if let Some(cut) = &self.draw.cut {
            return Some(cut.place(at));
        }
        if let Some(s) = &self.strip {
            let i = s.shown(at);
            return Some((i, s.time(i), if i + 1 < s.count() { s.time(i + 1) } else { i64::MAX }));
        }
        let all = self.times.as_ref().filter(|t| !t.is_empty())?;
        let i = all.partition_point(|t| *t <= at).saturating_sub(1);
        Some((i, all[i], all.get(i + 1).copied().unwrap_or(i64::MAX)))
    }

    /// The moment so many pictures on from here.
    fn step(&self, by: i32) -> i64 {
        let Some((i, from, _)) = self.place(self.at) else {
            let rate = self.facts.as_ref().map_or(30.0, |f| f.rate.max(1.0));
            let at = self.at as f64 + f64::from(by) * SECOND as f64 / rate;
            return (at.max(0.0) as i64).min(self.end());
        };
        let to = i.saturating_add_signed(by as isize);
        if let Some(cut) = &self.draw.cut {
            return cut.time(to);
        }
        let at = match (&self.strip, &self.times) {
            (Some(s), _) => s.time(to.min(s.count() - 1)),
            (_, Some(t)) => t[to.min(t.len() - 1)],
            _ => from,
        };
        at.max(0)
    }

    /// The picture to be shown now, when it is another than the one that is.
    fn pick(&mut self, now: i64) -> Option<Made> {
        let back = self.run.is_some_and(|r| r.speed < 0.0);
        let plays = self.run.is_some();
        let due = |m: &Made| !plays || if back { m.to > now } else { m.from <= now };
        let side = |from: i64| if back { from.saturating_neg() } else { from };
        let key = |m: &Made| (m.order, side(m.from), m.rank);
        let all = self.ready.iter().enumerate().filter(|(_, m)| due(m));
        let (best, _) = all.max_by_key(|(_, m)| key(m))?;
        let m = self.ready.swap_remove(best);
        self.ready.retain(|r| key(r) > key(&m));
        let size = m.image.size();
        let new = Seen {
            turn: self.turn,
            order: m.order,
            from: m.from,
            film: m.film,
            number: m.number,
            mark: m.mark,
            rank: m.rank,
            size,
        };
        if let Some(old) = self.seen {
            // Several draw at the same time: one that was overtaken is late.
            if self.draw.cut.is_some() && (old.order, side(old.from), old.rank) >= key(&m) {
                return None;
            }
            // How many were left out. Faster than it was filmed that is meant.
            if let (true, Some(a), Some(b)) = (plays && old.turn == self.turn, old.number, m.number)
                && self.speed.abs() <= 1.0
            {
                let gone = if back { a.saturating_sub(b) } else { b.saturating_sub(a) };
                let rate = self.facts.as_ref().map_or(1.0, |f| f.rate);
                self.late += gone.saturating_sub((rate / makers::MOST).ceil().max(1.0) as u32);
            }
            // The same one, only not better: the sharp one stays.
            if old.mark == m.mark && (m.rank < old.rank || m.rank == old.rank && size == old.size) {
                self.seen = Some(Seen { rank: old.rank, size: old.size, ..new });
                return None;
            }
        }
        self.seen = Some(new);
        Some(m)
    }

    /// How long nothing will change by itself. None: for ever.
    fn quiet(&self, all: &All, now: i64) -> Option<i64> {
        let run = self.run?;
        if !all.clock.heard(self.turn) {
            // The sound card says when it begins, and rings no bell.
            return Some(ticks::of(3, 1_000));
        }
        let next = if run.speed < 0.0 {
            self.ready.iter().map(|m| m.to - 1).filter(|t| *t < now).max()
        } else {
            self.ready.iter().map(|m| m.from).filter(|t| *t > now).min()
        };
        let until = next.and_then(|t| all.clock.until(t)).unwrap_or(i64::MAX);
        // It can be over before.
        let over = all.clock.until(if run.speed < 0.0 { 0 } else { run.end });
        let over = over.filter(|t| *t > 0).unwrap_or(i64::MAX);
        Some(until.min(over).clamp(ticks::of(1, 2_000), SECOND / 20))
    }
}

/// Shows each picture when its moment comes, and stops at the end.
fn show(all: &All, mut screen: Box<dyn Screen>) {
    let mut fine = None;
    let mut told = i64::MIN;
    let mut s = all.lock();
    while !s.quit {
        let now = s.now(all);
        if let Some(run) = s.run
            && run.over(now)
        {
            let at = if run.speed < 0.0 { 0 } else { run.end };
            s.stand(all, at);
            let film = s.number();
            drop(s);
            all.bell.notify_all();
            all.tell(film, Say::Playing { on: false, at });
            s = all.lock();
            continue;
        }
        if fine.is_some() != s.run.is_some() {
            fine = s.run.is_some().then(Fine::new);
        }
        let waiting = s.ready.len();
        let new = s.pick(now);
        if s.ready.len() < waiting {
            // There is room for another one.
            all.bell.notify_all();
        }
        if let Some(m) = new {
            let (film, late, at) = (s.number(), s.late, m.film);
            drop(s);
            let size = m.image.size();
            let sequence = screen.show(size, &mut |out| m.image.paint(out));
            let shown = Shown {
                at,
                number: m.number,
                size,
                sharp: m.rank == Rank::Film,
                rough: m.rank == Rank::Rough,
                clear: m.image.is_clear(),
                late,
                took: m.took,
                sequence,
            };
            all.tell(film, Say::Shown(shown));
            s = all.lock();
            continue;
        }
        let mut long = s.quiet(all, now);
        let heard = s.only_sound() || s.draw.cut.is_some();
        if let Some(run) = s.run.filter(|_| heard && all.clock.heard(s.turn)) {
            let time = all.clock.time.now();
            if time >= told.saturating_add(SECOND / 70) {
                told = time;
                let film = s.number();
                drop(s);
                all.tell(film, Say::Heard { at: run.film(now), loud: all.sound.loud() });
                s = all.lock();
                continue;
            }
            long = long.map(|t| t.min(told + SECOND / 70 - time));
        }
        s = all.wait(s, long);
    }
}

/// While this is there, waiting ends within a thousandth of a second instead
/// of a sixtieth.
struct Fine;

impl Fine {
    fn new() -> Self {
        #[cfg(windows)]
        // SAFETY: a plain call; what it asks for is given back on drop.
        unsafe {
            windows::Win32::Media::timeBeginPeriod(1);
        }
        Self
    }
}

impl Drop for Fine {
    fn drop(&mut self) {
        #[cfg(windows)]
        // SAFETY: as above.
        unsafe {
            windows::Win32::Media::timeEndPeriod(1);
        }
    }
}

#[cfg(test)]
mod tests;
