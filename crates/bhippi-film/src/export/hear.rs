//! What is heard in an export: the same mixer as while it plays, from the
//! first sample to the last one, and as loud as it is wanted.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use bhippi_geom::CommandError;
use bhippi_video::doc::Source;
use bhippi_video::heard::Ear;
use bhippi_video::seen::Eye;

use super::gate::Gate;
use super::known::Known;
use super::loud::{Level, Meter, gain};
use super::pieces::{Key, Sum};
use super::reads::Read;
use crate::copy::Tape;
use crate::mix::{Mixer, Next, Reel, Reels};
use crate::reader::{name_of, trouble};
use crate::sound::{Live, RATE, Stereo};

/// Counted up when mixing changes: sounds kept from before are made anew.
const VERSION: u32 = 1;
/// So many samples go on at a time.
pub const SOME: usize = 4_800;
/// So close to the wanted loudness is good enough, and so often it is tried.
const CLOSE: f64 = 0.2;
const TRIES: usize = 4;

/// Which part of a video is heard.
#[derive(Clone)]
pub struct Part {
    pub eye: Arc<Eye>,
    /// The first sample, counted from the beginning of the video.
    pub from: i64,
    pub length: u64,
}

impl Part {
    /// A number for all that is heard in it. Moved to another place in the
    /// video it is the same. None: nothing at all is heard.
    pub fn key(&self, known: &Known) -> Result<Option<Key>, CommandError> {
        // A block of the mixer is a hundredth of a second.
        const BLOCK: u64 = 480;
        let ear = Ear::new(self.eye.clone(), None);
        let (num, den) = ear.rate().parts();
        let per = f64::from(RATE) * f64::from(den) / f64::from(num);
        let (mut all, mut any) = (Sum::default(), false);
        // Its blocks begin at certain places: that can be heard, a little.
        let begin = self.from.rem_euclid(BLOCK as i64);
        all.add(&("sound", VERSION, begin, self.length));
        for i in 0..self.length.div_ceil(BLOCK) {
            let from = (self.from + (i * BLOCK) as i64) as f64;
            for s in ear.heard(from / per, (from + BLOCK as f64) / per) {
                let one = known.one(&s.source)?;
                let on = s.on.map(|on| on * per - from);
                let nums = [on, s.at, s.loud[0], s.loud[1]];
                all.add(&(i, &one.key, nums.map(|n| n.map(|v| (v * 1e6).round() as i64))));
                any = true;
            }
        }
        Ok(any.then(|| all.key()))
    }

    /// All of it. `louder`: by this factor, with no peak above -1 dB.
    pub fn mixed<'a>(&self, known: &Arc<Known>, gate: &'a Gate, louder: Option<f64>) -> Mixed<'a> {
        let lost = Lost::default();
        let ear = Arc::new(Ear::new(self.eye.clone(), None));
        let (pool, tapes) = (Arc::new(Pool::default()), HashMap::new());
        let reels = Files { known: known.clone(), pool, tapes, lost: lost.clone() };
        let mixer = Mixer::new(ear, Box::new(reels), Arc::new(Next::default()));
        let (at, left) = (self.from, self.length);
        let end = at + left as i64;
        Mixed { mixer, at, end, left, late: 0, level: louder.map(Level::new), lost, gate }
    }

    /// How much louder everything has to be for this loudness, found by
    /// listening to all of it, more than once when it has to be held back.
    pub fn gain(&self, known: &Arc<Known>, gate: &Gate, wanted: f64) -> Result<f64, CommandError> {
        let listen = |louder: Option<f64>| -> Result<Option<f64>, CommandError> {
            let (mut meter, mut all) = (Meter::default(), self.mixed(known, gate, louder));
            while let Some(some) = all.next()? {
                meter.hear(&some);
            }
            Ok(meter.loudness())
        };
        let Some(is) = listen(None)? else { return Ok(1.0) };
        let mut by = gain(Some(is), wanted);
        let mut far = f64::MAX;
        for _ in 1..TRIES {
            let Some(is) = listen(Some(by))? else { break };
            // Held back too much it does not get any closer.
            if (wanted - is).abs() < CLOSE || (wanted - is).abs() > far - 0.05 {
                break;
            }
            far = (wanted - is).abs();
            by *= gain(Some(is), wanted);
        }
        Ok(by)
    }
}

/// The samples of a part, one piece after the other.
pub struct Mixed<'a> {
    mixer: Mixer,
    /// What is mixed next, and where the part ends.
    at: i64,
    end: i64,
    /// So many are still to come out.
    left: u64,
    level: Option<Level>,
    /// How many samples it gives later than it got them; known once it began.
    late: usize,
    lost: Lost,
    gate: &'a Gate,
}

impl Mixed<'_> {
    /// None at the end.
    pub fn next(&mut self) -> Result<Option<Vec<Stereo>>, CommandError> {
        if self.left > 0 && !self.gate.pass(0) {
            return Err(stopped());
        }
        match self.some() {
            None => Ok(None),
            Some((_, Some(e))) => Err(e),
            Some((some, None)) => Ok(Some(some)),
        }
    }

    /// The same for somebody who takes what there is: with why something is
    /// missing in it.
    pub fn some(&mut self) -> Option<(Vec<Stereo>, Option<CommandError>)> {
        let n = self.left.min(SOME as u64) as usize;
        if n == 0 {
            return None;
        }
        self.left -= n as u64;
        // The limiter hears a little of what comes before it lets go of the
        // first sample.
        let more = if self.level.is_some() { Level::LATE - self.late } else { 0 };
        let mut some = vec![[0.0; 2]; n + more];
        let there = (self.end - self.at).clamp(0, some.len() as i64) as usize;
        self.mixer.read(self.at, &mut some[..there]);
        self.at += there as i64;
        if let Some(level) = &mut self.level {
            level.on(&mut some);
            some.drain(..more);
            self.late = Level::LATE;
        }
        let lost = self.lost.get().take();
        Some((some, lost))
    }
}

pub fn stopped() -> CommandError {
    trouble("stopped", std::path::Path::new("export"), "It was stopped.", "")
}

/// The first file that has no sound to give though it should.
#[derive(Clone, Default)]
struct Lost(Arc<Mutex<Option<CommandError>>>);

impl Lost {
    fn get(&self) -> MutexGuard<'_, Option<CommandError>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Sounds from the copies' tapes, which hold exactly what is in the files,
/// or from the files themselves.
struct Files {
    known: Arc<Known>,
    pool: Arc<Pool>,
    tapes: HashMap<PathBuf, Option<Arc<Tape>>>,
    lost: Lost,
}

/// Open files nobody listens to right now. Two clips of the same file at the
/// same time need two.
#[derive(Default)]
struct Pool(Mutex<HashMap<PathBuf, Vec<Live>>>);

impl Pool {
    fn get(&self) -> MutexGuard<'_, HashMap<PathBuf, Vec<Live>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// So many open ones are kept for whoever comes next.
const OPEN: usize = 8;

/// A file that is listened to, until this goes.
struct Lent {
    _read: Read,
    path: PathBuf,
    live: Mutex<Option<Live>>,
    pool: Arc<Pool>,
}

impl Reel for Lent {
    fn read(&self, from: i64, out: &mut [Stereo]) {
        let mut live = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        live.iter_mut().for_each(|l| l.read(from, out));
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        let live = self.live.get_mut().unwrap_or_else(PoisonError::into_inner).take();
        let mut pool = self.pool.get();
        if pool.values().map(Vec::len).sum::<usize>() < OPEN {
            pool.entry(self.path.clone()).or_default().extend(live);
        }
    }
}

impl Reels for Files {
    fn reel(&mut self, source: &Arc<Source>) -> Option<Arc<dyn Reel>> {
        let found = self.find(source);
        found.map_err(|e| self.lost.get().get_or_insert(e).code).ok()
    }
}

impl Files {
    fn find(&mut self, source: &Source) -> Result<Arc<dyn Reel>, CommandError> {
        let one = self.known.one(source)?;
        let tape = self.tapes.entry(one.path.clone());
        let tape = tape.or_insert_with(|| Tape::open(&one.entry.sound()).ok().map(Arc::new));
        if let Some(tape) = tape {
            return Ok(tape.clone());
        }
        let read = self.known.reads.one(&one.path);
        let kept = self.pool.get().get_mut(&one.path).and_then(Vec::pop);
        let mut live = kept.unwrap_or_else(|| Live::new(&one.path));
        if !live.is_open() {
            let name = name_of(&one.path);
            let message = format!("The sound of {name} cannot be read.");
            return Err(trouble("no_sound", &one.path, message, "Try to make the file anew."));
        }
        let (path, pool) = (one.path.clone(), self.pool.clone());
        Ok(Arc::new(Lent { _read: read, path, live: Mutex::new(Some(live)), pool }))
    }
}
