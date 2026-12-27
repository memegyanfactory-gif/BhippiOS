//! The files a video is made of: found, opened once, and shared by everybody
//! who draws or listens. Pictures and samples come from the editing copies;
//! as long as there is none, and for a sharp look, from the files themselves.

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};

use bhippi_geom::CommandError;
use bhippi_video::doc::Source;
use bhippi_video::seen::{Files, Seen};
use bhippi_video::time::Rate;

use crate::copy::{Cache, Entry, Strip, Tape};
use crate::draw::Pictures;
use crate::kept::Kept;
use crate::mix::{Reel, Reels};
use crate::picture::Planes;
use crate::reader::{Begins, Facts, Film, Held};
use crate::ticks::SECOND;

/// Bytes for pictures as they come from the files.
pub const ROOM: usize = 160 << 20;
/// Files count in thousandths of a second and miss the beginning of a picture
/// by a hair: it is looked at so much later.
const LATER: i64 = SECOND / 500;
/// So many files are open themselves at the same time, and each at so many
/// places. Every one of them takes memory.
const OPEN: (usize, usize) = (10, 3);
/// No further than this a file is read on instead of jumping. A little
/// earlier is near as well: several pictures are drawn at the same time, and
/// not always in their order.
const NEAR: [i64; 2] = [-SECOND / 4, 2 * SECOND];
/// So many pictures that are passed on the way are kept: others draw them.
const PASSED: usize = 6;

/// How pictures are wanted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Want {
    /// At once. As long as there is no copy, one that is close will do.
    Close,
    /// Exactly the right one, from the copy when there is one.
    Right,
    /// From the file itself where its copy is smaller than what is seen.
    Sharp,
    /// Never from a copy.
    Own,
}

/// Is told which files are read themselves, each time that changes.
pub type Reads = Box<dyn Fn(&[PathBuf]) + Send + Sync>;

/// All files of one video.
pub struct Stock {
    all: Arc<All>,
}

struct All {
    /// Where the paths in the video begin.
    base: PathBuf,
    copies: Option<PathBuf>,
    /// Not to be read themselves: that ended badly before.
    without: Mutex<HashSet<PathBuf>>,
    slots: Mutex<HashMap<String, Arc<Slot>>>,
    planes: Mutex<Kept<(u64, Which), Arc<Planes>>>,
    readers: Mutex<Vec<Arc<Reader>>>,
    /// To be opened by a thread of its own, and whether that is over.
    line: Mutex<(VecDeque<Arc<Slot>>, bool)>,
    bell: Condvar,
    /// So many were opened so far.
    opened: AtomicU64,
    busy: Mutex<Vec<PathBuf>>,
    reads: Reads,
}

/// Which picture of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Which {
    Copy(usize),
    /// The one that begins then, at this size.
    File(i64, [u32; 2]),
}

/// A file and what became of it.
struct Slot {
    /// Another one for each time it was opened anew.
    number: u64,
    path: PathBuf,
    open: OnceLock<Open>,
}

#[derive(Default)]
struct Open {
    strip: Option<Arc<Strip>>,
    tape: Option<Arc<Tape>>,
    facts: Option<Facts>,
    /// What the file itself said when it was opened.
    own: OnceLock<Own>,
    broken: AtomicBool,
    /// Why it cannot be read.
    why: OnceLock<CommandError>,
}

struct Own {
    size: [u32; 2],
    begins: Option<Begins>,
}

/// A file that is open itself, at one place.
struct Reader {
    slot: u64,
    film: Mutex<Film>,
    /// The size its pictures come at.
    gives: [u32; 2],
    /// The time of the last picture it gave, and when it was needed last.
    at: AtomicI64,
    used: AtomicU64,
}

/// Counts whatever needs a number of its own.
static NUMBER: AtomicU64 = AtomicU64::new(1);

fn number() -> u64 {
    NUMBER.fetch_add(1, Ordering::Relaxed)
}

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Slot {
    fn new(path: PathBuf) -> Arc<Self> {
        Arc::new(Self { number: number(), path, open: OnceLock::new() })
    }

    /// Reads a little of the file the first time.
    fn opened(&self, all: &All) -> &Open {
        self.open.get_or_init(|| {
            all.opened.fetch_add(1, Ordering::Release);
            let copies = all.copies.as_deref();
            let entry = copies.and_then(|c| Cache::new(c, u64::MAX).entry(&self.path).ok());
            let Some(entry) = entry else { return Open::default() };
            entry.used();
            let of = |path: PathBuf| path.is_file().then_some(path);
            Open {
                strip: of(entry.pictures()).and_then(|p| Strip::open(&p).ok()).map(Arc::new),
                tape: of(entry.sound()).and_then(|p| Tape::open(&p).ok()).map(Arc::new),
                facts: Entry::facts(&entry),
                ..Open::default()
            }
        })
    }
}

impl Stock {
    /// `without`: files that are not read themselves, only their copies.
    pub fn new(base: &Path, copies: Option<&Path>, without: &[PathBuf], reads: Reads) -> Self {
        let all = Arc::new(All {
            base: base.to_path_buf(),
            copies: copies.map(Path::to_path_buf),
            without: Mutex::new(without.iter().cloned().collect()),
            slots: Mutex::default(),
            planes: Mutex::new(Kept::new(ROOM)),
            readers: Mutex::default(),
            line: Mutex::default(),
            bell: Condvar::new(),
            opened: AtomicU64::new(0),
            busy: Mutex::default(),
            reads,
        });
        let own = all.clone();
        // Without this thread they are opened when they are first drawn.
        let _ = std::thread::Builder::new().name("files".into()).spawn(move || own.open_all());
        Self { all }
    }

    /// These will be needed: they are opened one after the other.
    pub fn soon<'a>(&self, sources: impl Iterator<Item = &'a Arc<Source>>) {
        let more: Vec<_> =
            sources.map(|s| self.all.slot(s)).filter(|s| s.open.get().is_none()).collect();
        locked(&self.all.line).0.extend(more);
        self.all.bell.notify_all();
    }

    /// This file is another one now, or its copy is further. None: all whose
    /// copies are not whole are looked at again.
    pub fn again(&self, path: Option<&Path>) {
        path.map(|p| locked(&self.all.without).remove(p));
        let mut gone = Vec::new();
        let mut slots = locked(&self.all.slots);
        for slot in slots.values_mut() {
            let part = |o: &Open| {
                let silent = o.facts.as_ref().is_some_and(|f| f.sound.is_none());
                o.strip.is_none() || (o.tape.is_none() && !silent)
            };
            let is = match path {
                Some(p) => slot.path == p,
                None => slot.open.get().is_some_and(part),
            };
            if is {
                gone.push(slot.number);
                *slot = Slot::new(slot.path.clone());
                locked(&self.all.line).0.push_back(slot.clone());
            }
        }
        drop(slots);
        locked(&self.all.planes).keep(|k| !gone.contains(&k.0));
        locked(&self.all.readers).retain(|r| !gone.contains(&r.slot));
        self.all.bell.notify_all();
    }

    /// Grows whenever more is known of a file.
    pub fn opened(&self) -> u64 {
        self.all.opened.load(Ordering::Acquire)
    }

    /// What is seen, with the files as they are now: two that are the same
    /// look the same.
    pub fn mark(&self, seen: &Seen) -> u64 {
        let mut h = DefaultHasher::new();
        seen.mark().hash(&mut h);
        seen.sources(&mut |_, source, _| self.all.slot(source).number.hash(&mut h));
        h.finish()
    }

    /// Its pictures for a video with so many a second. `along`: one after the
    /// other will be asked for. When `stop` says so it is given up.
    pub fn view<'a>(
        &'a self,
        rate: Rate,
        want: Want,
        along: bool,
        stop: &'a (dyn Fn() -> bool + 'a),
    ) -> View<'a> {
        let [small, close, gone, own] = [false; 4];
        View { all: &self.all, rate, want, along, stop, small, close, gone, own, lost: None }
    }

    pub fn reels(&self) -> Box<dyn Reels> {
        Box::new(Listen(self.all.clone()))
    }
}

impl Drop for Stock {
    fn drop(&mut self) {
        locked(&self.all.line).1 = true;
        self.all.bell.notify_all();
    }
}

impl All {
    fn slot(&self, source: &Source) -> Arc<Slot> {
        let path = source.origin.path();
        let mut slots = locked(&self.slots);
        if let Some(s) = slots.get(path) {
            return s.clone();
        }
        // An absolute path stays what it is.
        let slot = Slot::new(self.base.join(path));
        slots.insert(path.into(), slot.clone());
        slot
    }

    fn open_all(&self) {
        loop {
            let mut line = locked(&self.line);
            let slot = loop {
                if line.1 {
                    return;
                }
                match line.0.pop_front() {
                    Some(slot) => break slot,
                    None => line = self.bell.wait(line).unwrap_or_else(PoisonError::into_inner),
                }
            };
            drop(line);
            slot.opened(self);
        }
    }

    fn kept(&self, key: (u64, Which)) -> Option<Arc<Planes>> {
        locked(&self.planes).get(&key)
    }

    fn keep(&self, key: (u64, Which), p: Planes) -> Arc<Planes> {
        let bytes = p.y.len() + p.u.len() + p.v.len() + p.a.as_ref().map_or(0, Vec::len);
        let p = Arc::new(p);
        locked(&self.planes).put(key, p.clone(), bytes);
        p
    }

    /// The file itself, open and best near this moment.
    fn reader(&self, slot: &Slot, open: &Open, at: i64, need: [f64; 2], along: bool) -> Found {
        let mut all = locked(&self.readers);
        let far = |r: &Arc<Reader>| at - r.at.load(Ordering::Relaxed);
        let mine = |r: &&Arc<Reader>| r.slot == slot.number;
        // One whose pictures are too small by now is of no more use.
        let wide = open.own.get().map_or(0, |o| sized(o.size, need)[0]);
        all.retain(|r| r.slot != slot.number || f64::from(wide) <= f64::from(r.gives[0]) * 1.05);
        let near = |r: &&Arc<Reader>| (NEAR[0]..NEAR[1]).contains(&far(r));
        let mut found = all.iter().filter(mine).filter(near).min_by_key(|r| far(r).abs()).cloned();
        if found.is_none() {
            let many = all.iter().filter(mine).count();
            if many > 0 && (!along || many >= OPEN.1) {
                let rests = |r: &&Arc<Reader>| r.used.load(Ordering::Relaxed);
                found = all.iter().filter(mine).min_by_key(rests).cloned();
            }
        }
        if let Some(r) = found {
            r.used.store(number(), Ordering::Relaxed);
            // Whoever comes next goes on from here.
            r.at.store(at, Ordering::Relaxed);
            return Ok(r);
        }
        #[cfg(test)]
        crate::host::deadly(&slot.path);
        let film = Film::open_for(&slot.path, &|f| sized(f.size, need)).map_err(|e| {
            let _ = open.why.set(e);
            open.broken.store(true, Ordering::Relaxed);
        })?;
        let size = film.facts.size;
        let _ = open.own.set(Own { size, begins: film.begins() });
        let reader = Arc::new(Reader {
            slot: slot.number,
            gives: sized(size, need),
            film: Mutex::new(film),
            at: AtomicI64::new(at),
            used: AtomicU64::new(number()),
        });
        all.push(reader.clone());
        if all.len() > OPEN.0
            && let Some(i) = (0..all.len()).min_by_key(|i| all[*i].used.load(Ordering::Relaxed))
        {
            all.swap_remove(i);
        }
        Ok(reader)
    }
}

type Found = Result<Arc<Reader>, ()>;

/// The size at which a picture is wanted: no larger than it is, and in its
/// own shape, so the larger side decides.
fn sized(own: [u32; 2], need: [f64; 2]) -> [u32; 2] {
    let k = (0..2).map(|i| need[i] / f64::from(own[i].max(1))).fold(0.0, f64::max).min(1.0);
    own.map(|n| ((f64::from(n) * k).ceil() as u32).max(1))
}

/// Says that a file is being read, for as long as this is there.
struct Busy<'a> {
    all: &'a All,
    path: &'a Path,
}

impl<'a> Busy<'a> {
    fn new(all: &'a All, path: &'a Path) -> Self {
        let mut busy = locked(&all.busy);
        busy.push(path.into());
        (all.reads)(&busy);
        Self { all, path }
    }
}

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        let mut busy = locked(&self.all.busy);
        if let Some(i) = busy.iter().position(|p| p == self.path) {
            busy.swap_remove(i);
        }
        (self.all.reads)(&busy);
    }
}

/// Nobody is made to wait: what is not open yet is not known yet.
impl Files for Stock {
    fn is_solid(&self, source: &Source) -> bool {
        let slot = self.all.slot(source);
        slot.open.get().and_then(|o| o.strip.as_ref()).is_some_and(|s| s.is_solid())
    }

    fn size(&self, source: &Source) -> Option<[u32; 2]> {
        let slot = self.all.slot(source);
        let open = slot.open.get();
        let known = open.and_then(|o| o.facts.as_ref()).map(|f| f.size);
        known.or(source.facts.picture).or_else(|| Some(open?.own.get()?.size))
    }
}

/// What somebody who draws gets to see.
pub struct View<'a> {
    all: &'a All,
    rate: Rate,
    want: Want,
    along: bool,
    stop: &'a (dyn Fn() -> bool + 'a),
    /// Some were smaller than they are seen: the file has more.
    pub small: bool,
    /// Some were only close to the right one.
    pub close: bool,
    /// It was given up, and something is missing.
    pub gone: bool,
    /// A file itself had to be read.
    pub own: bool,
    /// The first file that gave no picture, and why when it is known.
    pub lost: Option<(PathBuf, Option<CommandError>)>,
}

/// When in its file that is: `at` counts pictures of the video.
fn time(at: f64, rate: Rate) -> i64 {
    let (num, den) = rate.parts();
    let one = SECOND as f64 * f64::from(den) / f64::from(num);
    (at * one).round() as i64 + LATER.min(one as i64 / 8)
}

impl View<'_> {
    /// From the copy.
    fn quick(&self, slot: &Slot, strip: &Strip, at: i64) -> Option<Arc<Planes>> {
        let i = strip.shown(at);
        let key = (slot.number, Which::Copy(i));
        self.all.kept(key).or_else(|| Some(self.all.keep(key, strip.picture(i)?)))
    }

    /// From the file itself, not larger than needed.
    fn slow(&mut self, slot: &Slot, open: &Open, at: i64, need: [f64; 2]) -> Option<Arc<Planes>> {
        if open.broken.load(Ordering::Relaxed) || locked(&self.all.without).contains(&slot.path) {
            return None;
        }
        let kept = || {
            let own = open.own.get()?;
            let begins = own.begins.as_ref()?;
            let at = begins.time(begins.index(at))?;
            self.all.kept((slot.number, Which::File(at, sized(own.size, need))))
        };
        if let Some(p) = kept() {
            return Some(p);
        }
        if (self.stop)() {
            self.gone = true;
            return None;
        }
        self.own = true;
        let _busy = Busy::new(self.all, &slot.path);
        let reader = self.all.reader(slot, open, at, need, self.along).ok()?;
        let mut film = locked(&reader.film);
        // Somebody else may have read it while this one waited.
        if let Some(p) = kept() {
            return Some(p);
        }
        let size = sized(film.facts.size, need);
        let keep = |at: i64, held: Arc<dyn Held>| {
            let p = held.with(|p| p.planes(size)).ok()?;
            Some(self.all.keep((slot.number, Which::File(at, size)), p))
        };
        let begins = open.own.get().and_then(|o| o.begins.as_ref());
        if let (true, Some(b), Some(here)) = (self.along, begins, film.place()) {
            let (from, to) = (b.index(here) + 1, b.index(at));
            if to > from && to - from <= PASSED {
                for time in (from..to).filter_map(|i| b.time(i)) {
                    let found = film.held(time, self.stop).ok().flatten();
                    found.and_then(|(at, held)| keep(at, held));
                }
            }
        }
        let found = match self.want {
            Want::Close => film.key(at),
            _ => film.held(at, self.stop),
        };
        let found = found.map_err(|e| {
            let _ = open.why.set(e);
        });
        let (begun, held) = found.ok()??;
        reader.at.store(begun, Ordering::Relaxed);
        if self.want != Want::Close && (self.stop)() {
            self.gone = true;
            return None;
        }
        if self.want == Want::Close {
            let right = begins.and_then(|b| b.time(b.index(at)));
            self.close |= right != Some(begun);
        }
        keep(begun, held)
    }
}

impl Pictures for View<'_> {
    fn picture(&mut self, source: &Arc<Source>, at: f64, need: [f64; 2]) -> Option<Arc<Planes>> {
        let slot = self.all.slot(source);
        let open = slot.opened(self.all);
        let found = self.find(&slot, open, time(at, self.rate), need);
        if found.is_none() && !self.gone && self.lost.is_none() {
            self.lost = Some((slot.path.clone(), open.why.get().cloned()));
        }
        found
    }
}

impl View<'_> {
    fn find(&mut self, slot: &Slot, open: &Open, at: i64, need: [f64; 2]) -> Option<Arc<Planes>> {
        let strip = open.strip.as_ref().filter(|_| self.want != Want::Own);
        let Some(strip) = strip else {
            return self.slow(slot, open, at, need);
        };
        // The file may have more to show than its copy.
        let own = open.facts.as_ref().map_or(strip.size, |f| f.size);
        let small = need[0].min(own[0].into()) > f64::from(strip.size[0]) * 1.05;
        if small && self.want == Want::Sharp {
            let found = self.slow(slot, open, at, need);
            if found.is_some() || self.gone {
                return found;
            }
        }
        self.small |= small;
        self.quick(slot, strip, at)
    }
}

struct Listen(Arc<All>);

impl Reels for Listen {
    fn reel(&mut self, source: &Arc<Source>) -> Option<Arc<dyn Reel>> {
        let slot = self.0.slot(source);
        let Some(open) = slot.open.get() else {
            // Before all others. Until then the rest is heard.
            let mut line = locked(&self.0.line);
            if !line.0.front().is_some_and(|s| Arc::ptr_eq(s, &slot)) {
                line.0.push_front(slot);
            }
            drop(line);
            self.0.bell.notify_all();
            return None;
        };
        open.tape.clone().map(|t| t as Arc<dyn Reel>)
    }
}

#[cfg(test)]
mod tests;
