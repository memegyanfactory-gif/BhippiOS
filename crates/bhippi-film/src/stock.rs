//! The files a video is made of: found, opened once, and shared by everybody
//! who draws or listens. Pictures and samples come from the editing copies;
//! as long as there is none, and for a sharp look, from the files themselves.

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

use bhippi_geom::CommandError;
use bhippi_video::doc::Source;
use bhippi_video::seen::{Files, Seen};
use bhippi_video::time::Rate;

use crate::copy::{Cache, Entry, Strip, Tape};
use crate::draw::Pictures;
use crate::draw::card::{self, Easel, Lies};
use crate::kept::Kept;
use crate::mix::{Reel, Reels};
use crate::picture::Planes;
use crate::reader::{Begins, Chip, Facts, Film, Held, Kind, LARGE};
use crate::ticks::SECOND;

/// Bytes for pictures as they come from the files.
const ROOM: usize = 160 << 20;
/// In a [`Stock::whole`] film at most so many, or one of so many parts of the
/// PC's memory: there large ones are read ahead.
const WIDE: (usize, u64) = (1 << 30, 40);
/// A film that slowly becomes larger is asked for at another size each time,
/// and what somebody else read of it would be of no use. So in a whole film
/// pictures come in so many sizes for each time they are twice as large: when
/// the processor draws, and when the card does, for which any size is easy.
const SIZES: [u32; 2] = [4, 1];
/// Files count in thousandths of a second and miss the beginning of a picture
/// by a hair: it is looked at so much later.
const LATER: i64 = SECOND / 500;
/// So many files are open themselves at the same time, and each at so many
/// places. Every one of them takes memory.
const OPEN: (usize, usize) = (10, 3);
/// But in a [`Stock::whole`] film everything that is seen at the same time.
const ALL: usize = 64;
/// Who does not wait for a file reads it on no further than this.
const QUICK: i64 = SECOND / 4;
/// No further than this a file is read on instead of jumping. A little
/// earlier is near as well: several pictures are drawn at the same time, and
/// not always in their order.
const NEAR: [i64; 2] = [-SECOND / 4, 2 * SECOND];
/// So many pictures that are passed on the way are kept: others draw them.
const PASSED: usize = 6;
/// Whoever goes backwards has so many read at once, if there is room.
const BACK: usize = 24;
/// What a film that is open takes of the PC's memory for each of its pixels,
/// when the processor reads it and when the graphics card does. One in 4K:
/// 750 MB and 300 MB. And a still.
const TAKES: [usize; 3] = [90, 36, 4];
/// When all together take more, those that rest are closed before one more is
/// opened.
const HEAVY: usize = 500_000_000;
/// In a [`Stock::whole`] film they may take one of so many parts of the PC's
/// memory, if that is more. All that is seen at the same time has to stay
/// open: to open eight films in 4K again for each picture took ten times as
/// long as everything else.
const HEAVY_PART: u64 = 12;
/// One rests when others were needed so many times since. One that was opened
/// early may wait longer for its turn.
const RESTS: [u64; 2] = [64, 2_000];
/// When they are so many times too heavy, resting does not count any more.
const MUCH: usize = 3;

/// How pictures are wanted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Want {
    /// At once. As long as there is no copy, one that is close will do.
    Close,
    /// Exactly the right one, from the copy when there is one.
    Right,
    /// The same, but from the file itself where its copy is smaller than what
    /// is seen and the file is open there already. Nobody waits for that.
    Fine,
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
    /// From so many pixels on the graphics card reads them.
    large: AtomicU64,
    /// It draws them too, and so they stay there.
    easel: OnceLock<Arc<Easel>>,
    lies: Mutex<Kept<(u64, Which), Arc<Lies>>>,
    /// Why it does not any more.
    failed: OnceLock<card::Error>,
    /// Bytes for the pictures that are kept.
    room: AtomicUsize,
    /// In so many [`SIZES`] they come. 0: just as they are needed.
    sizes: AtomicU32,
    /// So many may be open, and so many bytes they may take before one more is
    /// opened.
    many: AtomicUsize,
    heavy: AtomicUsize,
    slots: Mutex<HashMap<String, Arc<Slot>>>,
    planes: Mutex<Kept<(u64, Which), Arc<Planes>>>,
    readers: Mutex<Vec<Arc<Reader>>>,
    /// So often one of them was needed.
    uses: AtomicU64,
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
    /// Held by whoever opens the file itself.
    opening: Mutex<()>,
}

#[derive(Default)]
struct Open {
    strip: Option<Arc<Strip>>,
    tape: Option<Arc<Tape>>,
    facts: Option<Facts>,
    /// What the file itself said when it was opened.
    own: OnceLock<Own>,
    broken: AtomicBool,
    /// The graphics card could not read it, so the processor does.
    plain: AtomicBool,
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
    chip: bool,
    /// So much memory it takes.
    bytes: usize,
    /// The time of the last picture it gave, and which use of all that was.
    at: AtomicI64,
    used: AtomicU64,
    /// It was opened early, and nobody needed it yet.
    waits: AtomicBool,
    /// It gave a picture already: the next ones come quickly.
    runs: AtomicBool,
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
        Arc::new(Self { number: number(), path, open: OnceLock::new(), opening: Mutex::default() })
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
            large: AtomicU64::new(u64::MAX),
            easel: OnceLock::new(),
            lies: Mutex::new(Kept::new(0)),
            failed: OnceLock::new(),
            room: AtomicUsize::new(ROOM),
            sizes: AtomicU32::new(0),
            many: AtomicUsize::new(OPEN.0),
            heavy: AtomicUsize::new(HEAVY),
            slots: Mutex::default(),
            planes: Mutex::new(Kept::new(ROOM)),
            readers: Mutex::default(),
            uses: AtomicU64::new(0),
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

    /// For somebody who draws all of it, one picture after the other: whatever
    /// is seen at the same time stays open. With `chip` the graphics card
    /// reads large films where that goes.
    pub fn whole(self, chip: bool) -> Self {
        self.all.many.store(ALL, Ordering::Relaxed);
        self.all.large.store(if chip { LARGE } else { u64::MAX }, Ordering::Relaxed);
        self.all.sizes.store(SIZES[0], Ordering::Relaxed);
        let memory = bhippi_governor::physical_memory().unwrap_or(0);
        let heavy = usize::try_from(memory / HEAVY_PART).unwrap_or(HEAVY).max(HEAVY);
        self.all.heavy.store(heavy, Ordering::Relaxed);
        let room = usize::try_from(memory / WIDE.1).unwrap_or(WIDE.0).clamp(ROOM, WIDE.0);
        locked(&self.all.planes).most(room);
        self.all.room.store(room, Ordering::Relaxed);
        self
    }

    /// From now on the graphics card draws: it reads large films itself, and
    /// what it reads stays in its memory.
    pub fn on(&self, easel: &Arc<Easel>) {
        if self.all.easel.get().is_some() {
            return;
        }
        let room = easel.room();
        locked(&self.all.lies).most(room);
        self.all.room.store(room, Ordering::Relaxed);
        self.all.sizes.store(SIZES[1], Ordering::Relaxed);
        self.all.large.store(LARGE, Ordering::Relaxed);
        let _ = self.all.easel.set(easel.clone());
    }

    /// The graphics card, if it draws.
    pub fn easel(&self) -> Option<&Arc<Easel>> {
        self.all.easel.get()
    }

    /// Bytes for the pictures that are kept.
    pub fn room(&self) -> usize {
        self.all.room.load(Ordering::Relaxed)
    }

    /// So many bytes one picture of it takes when it is needed this large.
    pub fn weight(&self, source: &Source, need: [f64; 2]) -> usize {
        let own = Files::size(self, source);
        let size = own.map_or(need.map(|n| n.ceil() as u32), |own| self.all.sized(own, need));
        size[0] as usize * size[1] as usize * 3 / 2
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
        self.all.close(|r| gone.contains(&r.slot));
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
        let (all, spent, chip, lost) = (&*self.all, 0.0, false, None);
        View { all, rate, want, along, stop, spent, small, close, gone, own, chip, lost }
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

    fn keep(&self, key: (u64, Which), p: Planes) -> Arc<Planes> {
        let bytes = p.y.len() + p.u.len() + p.v.len() + p.a.as_ref().map_or(0, Vec::len);
        let p = Arc::new(p);
        let old = locked(&self.planes).put(key, p.clone(), bytes);
        drop(old);
        p
    }

    fn sized(&self, own: [u32; 2], need: [f64; 2]) -> [u32; 2] {
        sized(own, need, self.sizes.load(Ordering::Relaxed))
    }

    /// The picture of a file that begins then, at a size that will do.
    fn have<T: Out>(&self, slot: &Slot, own: &Own, begun: i64, need: [f64; 2]) -> Option<T> {
        let mut sizes = fitting(own.size, need, self.sizes.load(Ordering::Relaxed));
        sizes.find_map(|size| T::kept(self, (slot.number, Which::File(begun, size))))
    }

    fn chip(&self) -> Chip {
        let stays = self.easel.get().is_some() && self.failed.get().is_none();
        Chip { from: self.large.load(Ordering::Relaxed), stays }
    }

    /// The file itself, open and best near this moment.
    fn reader(&self, slot: &Slot, open: &Open, at: i64, need: [f64; 2], along: bool) -> Found {
        // One whose pictures are too small by now is of no more use.
        let wide = open.own.get().map_or(0, |o| self.sized(o.size, need)[0]);
        let large = |r: &Reader| f64::from(wide) <= f64::from(r.gives[0]) * 1.05;
        let close = |r: &Reader| {
            let last = r.at.load(Ordering::Relaxed);
            near(last, at).then(|| last.abs_diff(at))
        };
        if let Some(r) = self.found(slot, at, large, close) {
            return Ok(r);
        }
        // Whoever wants the same file waits until it is open. Others go on.
        let _one = locked(&slot.opening);
        if let Some(r) = self.found(slot, at, large, close) {
            return Ok(r);
        }
        self.place(slot, open, at, need, along)
    }

    /// At one more place, or instead of one that rests. Only one at a time may
    /// do that (`opening`).
    fn place(&self, slot: &Slot, open: &Open, at: i64, need: [f64; 2], along: bool) -> Found {
        let wide = open.own.get().map_or(0, |o| self.sized(o.size, need)[0]);
        let large = |r: &Reader| f64::from(wide) <= f64::from(r.gives[0]) * 1.05;
        let many = locked(&self.readers).iter().filter(|r| r.slot == slot.number).count();
        // Those that wait for their turn come last.
        let rests = |r: &Reader| {
            let waits = r.waits.load(Ordering::Relaxed);
            Some(r.used.load(Ordering::Relaxed) + if waits { u64::MAX / 2 } else { 0 })
        };
        if (!along || many >= OPEN.1)
            && let Some(r) = self.found(slot, at, large, rests)
        {
            return Ok(r);
        }
        self.rest();
        #[cfg(test)]
        crate::host::deadly(&slot.path);
        let plain = open.plain.load(Ordering::Relaxed);
        let chip = if plain { Chip::NONE } else { self.chip() };
        let film =
            Film::open_with(&slot.path, &|f| self.sized(f.size, need), chip).map_err(|e| {
                let _ = open.why.set(e);
                open.broken.store(true, Ordering::Relaxed);
            })?;
        let (size, chip) = (film.facts.size, film.by_chip());
        let takes = TAKES[if film.facts.kind == Kind::Still { 2 } else { usize::from(chip) }];
        let _ = open.own.set(Own { size, begins: film.begins() });
        let reader = Arc::new(Reader {
            slot: slot.number,
            gives: film.gives(),
            chip,
            bytes: size[0] as usize * size[1] as usize * takes,
            film: Mutex::new(film),
            at: AtomicI64::new(at),
            used: AtomicU64::new(self.used()),
            waits: AtomicBool::new(false),
            runs: AtomicBool::new(false),
        });
        let mut all = locked(&self.readers);
        all.push(reader.clone());
        let many = all.len() > self.many.load(Ordering::Relaxed);
        let last = (0..all.len()).min_by_key(|i| all[*i].used.load(Ordering::Relaxed));
        let gone = last.filter(|_| many).map(|i| all.swap_remove(i));
        // To close it takes a moment, and others need the list.
        drop(all);
        drop(gone);
        Ok(reader)
    }

    /// The file itself, if it is open there and has only a few pictures to
    /// pass.
    fn runs(&self, slot: &Slot, open: &Open, at: i64, need: [f64; 2]) -> Option<Arc<Reader>> {
        let own = open.own.get()?;
        let (begins, wide) = (own.begins.as_ref()?, self.sized(own.size, need)[0]);
        let large = |r: &Reader| f64::from(wide) <= f64::from(r.gives[0]) * 1.05;
        self.found(slot, at, large, |r| {
            let last = r.at.load(Ordering::Relaxed);
            let back = begins.index(last).saturating_sub(begins.index(at));
            // One that waits for its turn has not passed any yet.
            let passed = if r.waits.load(Ordering::Relaxed) { 0 } else { PASSED };
            let is = r.runs.load(Ordering::Relaxed) && back <= passed && at - last <= QUICK;
            is.then_some(last.abs_diff(at))
        })
    }

    /// That takes a moment, and others need the list: so it happens after.
    fn close(&self, which: impl Fn(&Reader) -> bool) {
        let mut gone = Vec::new();
        let mut all = locked(&self.readers);
        gone.extend(all.extract_if(.., |r| which(r)));
    }

    /// One of them is needed once more. Says how often that was before.
    fn used(&self) -> u64 {
        self.uses.fetch_add(1, Ordering::Relaxed)
    }

    /// Closes what rests when all that are open are too heavy.
    fn rest(&self) {
        let now = self.uses.load(Ordering::Relaxed);
        let rests = |r: &Reader| {
            let long = RESTS[usize::from(r.waits.load(Ordering::Relaxed))];
            Some(r.used.load(Ordering::Relaxed)).filter(|used| used + long < now)
        };
        let mut gone = Vec::new();
        let mut all = locked(&self.readers);
        let most = self.heavy.load(Ordering::Relaxed);
        loop {
            let bytes = all.iter().map(|r| r.bytes).sum::<usize>();
            // Far too heavy: whoever was used last stays, whatever they do.
            let any = |r: &Reader| (bytes / MUCH > most).then(|| r.used.load(Ordering::Relaxed));
            let some = all.iter().enumerate();
            let some = some.filter_map(|(i, r)| Some((rests(r).or_else(|| any(r))?, i)));
            let Some((_, i)) = some.min().filter(|_| bytes > most) else { break };
            gone.push(all.swap_remove(i));
        }
        // To close them takes a moment, and others need the list.
        drop(all);
        drop(gone);
    }

    /// Of the places at which this file is open the one with the smallest
    /// `rank`; None there: not this one.
    fn found(
        &self,
        slot: &Slot,
        at: i64,
        large: impl Fn(&Reader) -> bool,
        rank: impl Fn(&Reader) -> Option<u64>,
    ) -> Option<Arc<Reader>> {
        // They are closed after the lock: what is said first goes last.
        let mut small = Vec::new();
        let mut all = locked(&self.readers);
        small.extend(all.extract_if(.., |r| r.slot == slot.number && !large(r)));
        let mine = all.iter().filter(|r| r.slot == slot.number);
        let found = mine.filter_map(|r| Some((rank(r)?, r))).min_by_key(|r| r.0)?.1.clone();
        found.used.store(self.used(), Ordering::Relaxed);
        found.waits.store(false, Ordering::Relaxed);
        // Whoever comes next goes on from here.
        found.at.store(at, Ordering::Relaxed);
        Some(found)
    }
}

type Found = Result<Arc<Reader>, ()>;

/// Whether a file that gave the picture of one moment is read on until the
/// other.
fn near(from: i64, to: i64) -> bool {
    (NEAR[0]..NEAR[1]).contains(&(to - from))
}

/// The same for moments of a video, which count its pictures.
pub fn goes_on(from: f64, to: f64, rate: Rate) -> bool {
    near(time(from, rate), time(to, rate))
}

/// The size at which a picture is wanted: no larger than it is, and in its
/// own shape, so the larger side decides. `sizes`: see [`SIZES`].
fn sized(own: [u32; 2], need: [f64; 2], sizes: u32) -> [u32; 2] {
    fitting(own, need, sizes).next().unwrap_or(own)
}

/// The sizes that would do: this one first, and where they are counted all
/// larger ones after it.
fn fitting(own: [u32; 2], need: [f64; 2], sizes: u32) -> impl Iterator<Item = [u32; 2]> {
    let part = |i: usize| need[i] / f64::from(own[i].max(1));
    let part = part(0).max(part(1)).clamp(1e-6, 1.0);
    let times = move |k: f64| own.map(|n| ((f64::from(n) * k - 1e-6).ceil() as u32).max(1));
    let step = move |i: u32| times((-f64::from(i) / f64::from(sizes)).exp2());
    // What is a hair too large for one is not worth the next one.
    let first = (-part.log2() * f64::from(sizes) + 1e-6).floor() as u32;
    let own = if sizes > 0 { step(first) } else { times(part) };
    std::iter::once(own).chain((0..first).rev().map(step))
}

/// Where somebody who draws wants a picture of a file: in the PC's memory, or
/// in the graphics card's.
trait Out: Sized {
    fn kept(all: &All, key: (u64, Which)) -> Option<Self>;
    /// Makes it of what the file gave, at this size, and keeps it.
    fn keep(all: &All, key: (u64, Which), held: &dyn Held, size: [u32; 2]) -> Option<Self>;
    /// From one in the PC's memory.
    fn of(all: &All, p: Arc<Planes>) -> Option<Self>;
}

impl Out for Arc<Planes> {
    fn kept(all: &All, key: (u64, Which)) -> Option<Self> {
        locked(&all.planes).get(&key)
    }

    fn keep(all: &All, key: (u64, Which), held: &dyn Held, size: [u32; 2]) -> Option<Self> {
        Some(all.keep(key, held.with(|p| p.planes(size)).ok()?))
    }

    fn of(_: &All, p: Arc<Planes>) -> Option<Self> {
        Some(p)
    }
}

#[cfg(windows)]
impl Out for Arc<Lies> {
    fn kept(all: &All, key: (u64, Which)) -> Option<Self> {
        locked(&all.lies).get(&key)
    }

    fn keep(all: &All, key: (u64, Which), held: &dyn Held, size: [u32; 2]) -> Option<Self> {
        let easel = all.easel.get()?;
        let made = match held.stays() {
            Some(there) => easel.there(there, size),
            None => easel.once(&held.with(|p| p.planes(size)).ok()?),
        };
        let lies = Arc::new(made.map_err(|e| all.failed.set(e)).ok()?);
        let old = locked(&all.lies).put(key, lies.clone(), lies.bytes());
        drop(old);
        Some(lies)
    }

    fn of(all: &All, p: Arc<Planes>) -> Option<Self> {
        all.easel.get()?.film(&p).map_err(|e| all.failed.set(e)).ok()
    }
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
    /// Seconds that finding all of them took so far.
    pub spent: f64,
    /// Some were smaller than they are seen: the file has more.
    pub small: bool,
    /// Some were only close to the right one.
    pub close: bool,
    /// It was given up, and something is missing.
    pub gone: bool,
    /// A file itself had to be read.
    pub own: bool,
    /// The graphics card read the last one.
    chip: bool,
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
        Out::kept(self.all, key).or_else(|| Some(self.all.keep(key, strip.picture(i)?)))
    }

    /// From the file itself, not larger than needed.
    fn slow<T: Out>(&mut self, slot: &Slot, open: &Open, at: i64, need: [f64; 2]) -> Option<T> {
        self.chip = false;
        let found = self.read(slot, open, at, need);
        if found.is_some() || self.gone || !self.chip || self.all.failed.get().is_some() {
            return found;
        }
        // What the card could not read the processor may.
        open.plain.store(true, Ordering::Relaxed);
        self.all.close(|r| r.slot == slot.number && r.chip);
        self.read(slot, open, at, need)
    }

    fn read<T: Out>(&mut self, slot: &Slot, open: &Open, at: i64, need: [f64; 2]) -> Option<T> {
        if open.broken.load(Ordering::Relaxed) || locked(&self.all.without).contains(&slot.path) {
            return None;
        }
        let kept = || {
            let own = open.own.get()?;
            let begins = own.begins.as_ref()?;
            self.all.have(slot, own, begins.time(begins.index(at))?, need)
        };
        if let Some(p) = kept() {
            return Some(p);
        }
        if (self.stop)() {
            self.gone = true;
            return None;
        }
        let there =
            if self.want == Want::Fine { Some(self.all.runs(slot, open, at, need)?) } else { None };
        self.own = true;
        let _busy = Busy::new(self.all, &slot.path);
        let reader = match there {
            Some(reader) => reader,
            None => self.all.reader(slot, open, at, need, self.along).ok()?,
        };
        self.chip = reader.chip;
        let mut film = locked(&reader.film);
        // Somebody else may have read it while this one waited.
        if let Some(p) = kept() {
            return Some(p);
        }
        let size = self.all.sized(film.facts.size, need);
        let keep = |at: i64, held: Arc<dyn Held>| {
            T::keep(self.all, (slot.number, Which::File(at, size)), &*held, size)
        };
        let begins = open.own.get().and_then(|o| o.begins.as_ref());
        // Where the one begins that will be needed next, for whoever goes
        // backwards.
        let mut first = None;
        if let (true, Some(b), Some(here)) = (self.along, begins, film.place()) {
            let (here, to) = (b.index(here), b.index(at));
            let from = if to < here && here - to <= BACK + PASSED {
                // Backwards. On the way to one all others come by that can not
                // be read by themselves, so they are kept for the next ones.
                let key = film.key_at(at).map_or(to, |key| b.index(key));
                let one = size[0] as usize * size[1] as usize * 3 / 2;
                let room = self.all.room.load(Ordering::Relaxed) / 4 / one.max(1);
                let from = (to + 1).saturating_sub(BACK.min(room).max(1)).max(key);
                first = b.time(from);
                from
            } else {
                here + 1
            };
            if to > from && to - from <= PASSED.max(BACK) {
                for time in (from..to).filter_map(|i| b.time(i)) {
                    let found = film.held(time, self.stop).ok().flatten();
                    let _ = found.and_then(|(at, held)| keep(at, held));
                }
            }
        }
        let found = match self.want {
            Want::Close => film.key(at),
            _ => film.held(at, self.stop),
        };
        let found = found.map_err(|e| {
            if !reader.chip {
                let _ = open.why.set(e);
            }
        });
        let (begun, held) = found.ok()??;
        reader.at.store(first.unwrap_or(begun), Ordering::Relaxed);
        reader.runs.store(true, Ordering::Relaxed);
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
        self.get(source, at, need)
    }

    #[cfg(windows)]
    fn there(
        &mut self,
        easel: &Easel,
        source: &Arc<Source>,
        at: f64,
        need: [f64; 2],
    ) -> Result<Option<Arc<Lies>>, card::Error> {
        if !self.all.easel.get().is_some_and(|own| std::ptr::eq(&**own, easel)) {
            let found: Option<Arc<Planes>> = self.get(source, at, need);
            return found.map(|p| easel.film(&p)).transpose();
        }
        let found = self.get(source, at, need);
        self.all.failed.get().map_or(Ok(found), |e| Err(e.clone()))
    }
}

impl View<'_> {
    fn get<T: Out>(&mut self, source: &Arc<Source>, at: f64, need: [f64; 2]) -> Option<T> {
        let begun = Instant::now();
        let slot = self.all.slot(source);
        let open = slot.opened(self.all);
        let found = self.find(&slot, open, time(at, self.rate), need);
        self.spent += begun.elapsed().as_secs_f64();
        if found.is_none() && !self.gone && self.lost.is_none() {
            self.lost = Some((slot.path.clone(), open.why.get().cloned()));
        }
        found
    }

    /// Reads a picture that will be drawn soon: where it is drawn then, it is
    /// kept.
    pub fn early(&mut self, source: &Arc<Source>, at: f64, need: [f64; 2]) {
        #[cfg(windows)]
        if self.all.easel.get().is_some() && self.all.failed.get().is_none() {
            drop(self.get::<Arc<Lies>>(source, at, need));
            return;
        }
        drop(self.get::<Arc<Planes>>(source, at, need));
    }

    /// Opens a file at a moment that comes soon: that takes longer than
    /// reading it does. Nothing happens when it is open there already.
    pub fn soon(&mut self, source: &Arc<Source>, at: f64, need: [f64; 2]) {
        let there = |r: &Reader, at| near(r.at.load(Ordering::Relaxed), at);
        self.open(source, at, &there, &|all, slot, open, at| {
            all.reader(slot, open, at, need, true)
        });
    }

    /// The same for [`Want::Fine`]: at a place of its own, as those that run
    /// now go on where they are. `now`: it is needed at once, so one of them
    /// will do that is there.
    pub fn waiting(&mut self, source: &Arc<Source>, at: f64, need: [f64; 2], now: bool) {
        let there = |r: &Reader, at: i64| {
            let is = now || r.waits.load(Ordering::Relaxed);
            is && r.at.load(Ordering::Relaxed).abs_diff(at) <= QUICK as u64
        };
        self.open(source, at, &there, &|all, slot, open, at| {
            let _one = locked(&slot.opening);
            all.place(slot, open, at, need, true)
        });
    }

    fn open(
        &mut self,
        source: &Arc<Source>,
        at: f64,
        there: &dyn Fn(&Reader, i64) -> bool,
        make: &dyn Fn(&All, &Slot, &Open, i64) -> Found,
    ) {
        let slot = self.all.slot(source);
        let open = slot.opened(self.all);
        let at = time(at, self.rate);
        let is = |r: &Arc<Reader>| r.slot == slot.number && there(r, at);
        if open.broken.load(Ordering::Relaxed)
            || locked(&self.all.without).contains(&slot.path)
            || locked(&self.all.readers).iter().any(is)
        {
            return;
        }
        let _busy = Busy::new(self.all, &slot.path);
        if let Ok(reader) = make(self.all, &slot, open, at) {
            // What goes wrong here is found again by whoever needs it.
            let found = locked(&reader.film).held(at, self.stop);
            reader.runs.store(matches!(found, Ok(Some(_))), Ordering::Relaxed);
            reader.waits.store(true, Ordering::Relaxed);
        }
    }

    /// How many pixels the file itself has for this one, if that is more than
    /// its copy gives.
    pub fn more(&self, source: &Arc<Source>, need: [f64; 2]) -> Option<u64> {
        let slot = self.all.slot(source);
        let open = slot.opened(self.all);
        let small = open.strip.as_ref().is_some_and(|s| is_small(open, s, need));
        let size = open.facts.as_ref().map_or([u32::MAX; 2], |f| f.size);
        small.then(|| u64::from(size[0]) * u64::from(size[1]))
    }

    fn find<T: Out>(&mut self, slot: &Slot, open: &Open, at: i64, need: [f64; 2]) -> Option<T> {
        let strip = open.strip.as_ref().filter(|_| self.want != Want::Own);
        let Some(strip) = strip else {
            return self.slow(slot, open, at, need);
        };
        let small = is_small(open, strip, need);
        let found = if small && self.want == Want::Sharp {
            self.slow(slot, open, at, need)
        } else if small && self.want == Want::Fine {
            self.read(slot, open, at, need)
        } else {
            None
        };
        if found.is_some() || self.gone {
            return found;
        }
        self.small |= small;
        self.quick(slot, strip, at).and_then(|p| T::of(self.all, p))
    }
}

/// The file has more to show than its copy when it is seen this large.
fn is_small(open: &Open, strip: &Strip, need: [f64; 2]) -> bool {
    let own = open.facts.as_ref().map_or(strip.size, |f| f.size);
    need[0].min(own[0].into()) > f64::from(strip.size[0]) * 1.05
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
