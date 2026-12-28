//! One run: all files of an order, from the first look at what is needed to
//! the last finished file.
//!
//! Files that show the same moments are made side by side. When an encoder
//! gives up, its file goes into the next round with the next one, while the
//! others go on.

use std::collections::{HashSet, VecDeque};
use std::ops::ControlFlow::{self, Break, Continue};
use std::ops::Range;
use std::panic::resume_unwind;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use bhippi_geom::CommandError;
use bhippi_video::doc::Video;
use bhippi_video::seen::Eye;
use bhippi_video::time::Rate;
use serde::{Deserialize, Serialize};

use super::aac::Aac;
use super::belt::{Belt, Form, Lane, Look, Steps};
use super::coder::{Care, Encoder, Way, encoders, ways};
use super::count::{Count, Now};
use super::cut;
use super::gate::Gate;
use super::hear::{Part, stopped};
use super::known::Known;
use super::make::Work;
use super::names;
use super::once::Once;
use super::order::shaped;
use super::other;
use super::pieces::{Key, Pieces, Sum};
use super::reads::Reads;
use super::stop::{Stop, unwritten};
use super::voice::{Hands, Packets, Voice};
use super::weight::Bits;
use super::{File, Format, Order, Quality, Subtitles};
use crate::draw::card::Easel;
use crate::reader::trouble;
use crate::sound::RATE;
use crate::stock::Stock;
use crate::talk::Trouble;

/// A finished file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Done {
    pub path: PathBuf,
    pub bytes: u64,
    /// How long it plays.
    pub seconds: f64,
    /// Its real size: GIFs end at 640 pixels. Nothing for sounds.
    pub size: [u32; 2],
    pub pictures: u32,
    /// The encoder that packed the pictures, if there was one, and whether it
    /// is a chip.
    pub by: String,
    pub chip: bool,
    /// So many of its pieces were there from before, of so many.
    pub kept: [u32; 2],
    /// The subtitles beside it.
    pub srt: Option<PathBuf>,
}

/// What became of a file.
pub type Ended = Result<Done, Trouble>;

/// What is heard of a run while it goes on.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// How far all of it is.
    Now(Now),
    /// This one of its files is over.
    File(usize, Ended),
    /// These sources are being read now. Should the process die, one of them
    /// may be why.
    Reads(Vec<PathBuf>),
}

/// Who hears it.
pub type Tell = Arc<dyn Fn(Step) + Send + Sync>;

/// So many threads draw a picture together when nobody says anything else.
/// More of them only wait for the memory.
pub fn threads() -> usize {
    let cores = std::thread::available_parallelism().map_or(4, usize::from);
    (cores / 2).clamp(1, 8)
}

/// Makes every file of an order, one after the other or side by side, and
/// says what became of each. `threads` draw pictures.
pub fn make(order: &Order, gate: &Gate, threads: usize, tell: &Tell) -> Vec<Ended> {
    match bhippi_video::file::read(&order.text) {
        Ok(read) => Run::new(order, Arc::new(read.video), gate, threads, tell).all(),
        Err(e) => {
            let fix = "Open the video and save it once more.".into();
            let error = Trouble { code: "bad_video".into(), message: e.to_string(), fix };
            let end = |i| {
                tell(Step::File(i, Err(error.clone())));
                Err(error.clone())
            };
            (0..order.files.len()).map(end).collect()
        }
    }
}

/// As on a PC whose system has no encoders.
#[cfg(test)]
pub fn make_without(order: &Order) -> Vec<Ended> {
    let video = bhippi_video::file::read(&order.text).unwrap().video;
    let (gate, tell): (_, Tell) = (Gate::default(), Arc::new(|_| {}));
    let run = Run::new(order, Arc::new(video), &gate, 2, &tell);
    let _ = (run.encoders.set(Vec::new()), run.packs.set(false));
    run.all()
}

/// So often one file is begun again because something of it was of no use.
const TRIES: u32 = 5;
/// So many threads read ahead of those that draw, when the processor draws and
/// when the graphics card does. The last one opens films before their turn.
const READERS: [usize; 2] = [2, 4];
/// So many tell the graphics card what to draw, each a picture of its own.
const DRAWERS: usize = 4;

pub struct Run<'a> {
    order: &'a Order,
    pub video: Arc<Video>,
    eye: Arc<Eye>,
    looks: Mutex<Vec<(Look, bool)>>,
    stock: Stock,
    pub known: Arc<Known>,
    pub pieces: Arc<Pieces>,
    encoders: OnceLock<Vec<Encoder>>,
    /// Whether Windows packs sound here.
    packs: OnceLock<bool>,
    /// What FFmpeg can make here. None: there is none.
    others: OnceLock<Option<Vec<Format>>>,
    pub gate: &'a Gate,
    threads: usize,
    pub count: Count,
    tell: &'a Tell,
    cuts: Once<(usize, [u64; 2], u32), Result<Cut, CommandError>>,
    heard: Once<(i64, u64), Result<Option<Key>, CommandError>>,
    voices: Once<(Key, Option<u64>), Result<Voice, CommandError>>,
    packets: Once<(Key, u32), Result<Arc<Packets>, Stop>>,
    /// Nobody needs a sound any more.
    over: AtomicBool,
}

/// The pieces of a film, each with a number for all that is seen in it.
type Cut = Arc<Vec<(Range<u32>, Key)>>;

/// Who makes a file.
#[derive(Debug, Clone, PartialEq)]
pub enum By {
    /// An encoder, piece by piece.
    Coder(Way),
    Ffmpeg,
    Bhippi,
}

/// One file on its way.
pub struct Job<'a> {
    pub i: usize,
    pub file: &'a File,
    /// Its place until it is finished.
    pub part: Option<names::Part>,
    pub path: PathBuf,
    pub size: [u32; 2],
    pub rate: Rate,
    steps: Steps,
    /// How many pictures, and how many samples of sound.
    pub count: u32,
    pub length: u64,
    pub look: usize,
    pub bits: Bits,
    /// Who is to make it, the best first.
    pub by: VecDeque<By>,
    tries: u32,
}

impl Job<'_> {
    pub fn seconds(&self) -> f64 {
        self.length as f64 / f64::from(RATE)
    }

    /// It may not have more bytes.
    pub fn most(&self) -> Option<u64> {
        match self.file.quality {
            Quality::Under(mb) => Some((mb * 1e6) as u64),
            _ => None,
        }
    }

    pub fn by(&self) -> &By {
        self.by.front().unwrap_or(&By::Bhippi)
    }

    fn form(&self) -> Form {
        match (self.by(), self.file.format) {
            (By::Coder(way), _) => {
                let size = super::coder::whole(way, self.size);
                // Only with all its settings it looks into the card's memory.
                let there = way.chip && way.care == Care::Full;
                if there { Form::Chip(size) } else { Form::Nv12(size) }
            }
            (By::Ffmpeg, format) => other::form(format),
            (By::Bhippi, Format::Png) => Form::Png,
            (By::Bhippi, Format::Jpeg) => Form::Jpeg(super::jpg::good(self.file.quality)),
            _ => Form::Sheet,
        }
    }
}

impl<'a> Run<'a> {
    fn new(
        order: &'a Order,
        video: Arc<Video>,
        gate: &'a Gate,
        threads: usize,
        tell: &'a Tell,
    ) -> Self {
        let pieces = Arc::new(Pieces::new(&order.cache));
        let [say, far] = [tell.clone(), tell.clone()];
        let reads = Reads::new(move |all| say(Step::Reads(all.into())));
        let mut known = Known::new(&order.base, &order.cache, pieces.clone(), reads.clone());
        let stock = Stock::new(&order.base, None, &[], Box::new(move |all| reads.seen(all)));
        let stock = stock.whole(order.chip);
        if order.chip {
            known.use_chip();
            // Without it the processor draws, as well and slower.
            match Easel::open() {
                Ok(easel) => stock.on(&Arc::new(easel)),
                Err(e) => super::belt::fell_back(&format!("it does not open: {e}")),
            }
        }
        Self {
            order,
            eye: Arc::new(Eye::new(video.clone())),
            video,
            looks: Mutex::default(),
            stock,
            known: Arc::new(known),
            pieces,
            encoders: OnceLock::new(),
            packs: OnceLock::new(),
            others: OnceLock::new(),
            gate,
            threads: threads.max(1),
            count: Count::new(order.files.len(), move |now| far(Step::Now(now))),
            tell,
            cuts: Once::new(),
            heard: Once::new(),
            voices: Once::new(),
            packets: Once::new(),
            over: AtomicBool::new(false),
        }
    }

    fn all(&self) -> Vec<Ended> {
        let mut ended: Vec<Option<Ended>> = vec![None; self.order.files.len()];
        let mut over = |i: usize, end: Result<Done, CommandError>| {
            let end = end.map_err(Trouble::from);
            self.count.over(i);
            (self.tell)(Step::File(i, end.clone()));
            ended[i] = Some(end);
        };
        let mut all = Vec::new();
        for (i, file) in self.order.files.iter().enumerate() {
            match self.job(i, file) {
                Ok(job) => all.push(job),
                Err(e) => over(i, Err(e)),
            }
        }
        let mut jobs = Vec::new();
        for (mut job, by) in self.makers(all) {
            match by {
                Ok(by) => {
                    job.by = by;
                    jobs.push(job);
                }
                Err(e) => over(job.i, Err(e)),
            }
        }
        // Sounds of films are mixed beside their pictures.
        let films = jobs.iter().filter(|j| j.count > 0 && matches!(j.by(), By::Coder(_)));
        let sounds: Vec<Sound> = films.map(Sound::of).collect();
        std::thread::scope(|s| {
            s.spawn(|| sounds.iter().for_each(|sound| drop(self.packets(sound, &|_| {}))));
            while !jobs.is_empty() {
                // Those that show the same moments go side by side, and what
                // has no pictures goes with the first ones.
                let steps = jobs.iter().find(|j| j.count > 0).map(|j| j.steps);
                let now = |j: &Job| j.count == 0 || Some(j.steps) == steps;
                let (now, later) = jobs.into_iter().partition(now);
                jobs = later;
                for (job, end) in self.round(now, steps) {
                    let i = job.i;
                    match self.after(job, end) {
                        Continue(again) => jobs.push(again),
                        Break(end) => over(i, end),
                    }
                }
            }
            self.over.store(true, Ordering::Relaxed);
        });
        self.pieces.clean(self.order.room);
        ended.into_iter().map(|e| e.unwrap_or_else(|| Err(stopped().into()))).collect()
    }

    fn job(&self, i: usize, file: &'a File) -> Result<Job<'a>, CommandError> {
        file.check(&self.video)?;
        let rate = file.rated(self.video.rate);
        let [from, to] = file.part.unwrap_or([0, self.video.main.end()]);
        let seconds = self.video.rate.seconds(to - from);
        let count = (seconds * rate.per_second()).round().max(1.0) as u32;
        // Sound and pictures end together.
        let seen = file.format.has_picture();
        let long = if seen { rate.seconds(count.into()) } else { seconds };
        let part = names::Part::new(&file.to, file.format.is_folder())
            .map_err(|e| unwritten(&file.to, &e))?;
        let step = self.video.rate.per_second() / rate.per_second();
        Ok(Job {
            i,
            file,
            path: part.path.clone(),
            part: Some(part),
            size: if seen { file.sized() } else { [0, 0] },
            rate,
            steps: Steps { from: from as f64, step },
            count: if seen { count } else { 0 },
            length: (long * f64::from(RATE)).round() as u64,
            look: if seen { self.look(file, file.sized()) } else { 0 },
            bits: Bits::of(file, rate, long),
            by: VecDeque::new(),
            tries: 0,
        })
    }

    /// Who may be able to make each of them. To find that out takes a moment,
    /// and so does the first look at films: both at the same time.
    fn makers(&self, all: Vec<Job<'a>>) -> Vec<(Job<'a>, Result<VecDeque<By>, CommandError>)> {
        let by: Vec<_> = std::thread::scope(|s| {
            let by = || all.iter().map(|j| self.by(j.file, j.rate)).collect();
            let by = s.spawn(by);
            // What is wrong with them is said when they are needed.
            all.iter().filter(|j| j.count > 0).for_each(|j| drop(self.cut(j)));
            by.join().unwrap_or_else(|e| resume_unwind(e))
        });
        all.into_iter().zip(by).collect()
    }

    /// Everybody who may be able to make it.
    fn by(&self, file: &File, rate: Rate) -> Result<VecDeque<By>, CommandError> {
        let own = match file.format {
            Format::Gif | Format::Png | Format::Jpeg | Format::Wav | Format::Wav16 => true,
            Format::M4a => *self.packs.get_or_init(|| Aac::new(128_000).is_ok()),
            _ => false,
        };
        if own {
            return Ok([By::Bhippi].into());
        }
        let mut all = VecDeque::new();
        // Another kind of file around it is made by FFmpeg.
        let cased = file.format.case().is_none() || self.has_ffmpeg();
        if let Some(codec) = file.format.codec().filter(|_| cased) {
            let encoders = self.encoders.get_or_init(encoders);
            all.extend(ways(encoders, codec, self.order.chip, rate).into_iter().map(By::Coder));
        }
        // H.264 is in every Windows; asking FFmpeg takes a moment.
        if (file.format != Format::H264 || all.is_empty()) && self.ffmpeg(file.format) {
            all.push_back(By::Ffmpeg);
        }
        if all.is_empty() { Err(self.nobody(file)) } else { Ok(all) }
    }

    /// Whether FFmpeg is here and makes this.
    fn ffmpeg(&self, format: Format) -> bool {
        self.others.get_or_init(other::kinds).as_ref().is_some_and(|o| o.contains(&format))
    }

    fn has_ffmpeg(&self) -> bool {
        self.others.get_or_init(other::kinds).is_some()
    }

    fn nobody(&self, file: &File) -> CommandError {
        let (name, usual) = (file.format.name(), file.format == Format::H264);
        let (message, fix) = if self.others.get().is_some_and(Option::is_some) {
            let fix = if usual { "Install one that can." } else { "Choose H.264." };
            (format!("The FFmpeg that is installed here cannot make {name}."), fix)
        } else {
            let fix = if usual { "Install FFmpeg." } else { "Install FFmpeg, or choose H.264." };
            (format!("{name} needs FFmpeg here, which is not installed."), fix)
        };
        trouble("no_encoder", &file.to, message, fix)
    }

    fn looks(&self) -> MutexGuard<'_, Vec<(Look, bool)>> {
        self.looks.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Files of the same size show the same pictures, unless one of them has
    /// no subtitles in them.
    fn look(&self, file: &File, size: [u32; 2]) -> usize {
        let words = file.subtitles == Subtitles::Picture;
        let mut all = self.looks();
        all.iter().position(|(l, w)| l.size == size && *w == words).unwrap_or_else(|| {
            let eye = Arc::new(Eye::new(shaped(&self.video, file)));
            all.push((Look { eye, size }, words));
            all.len() - 1
        })
    }

    /// Goes on with a file, or ends it.
    fn after(
        &self,
        mut job: Job<'a>,
        end: Result<Done, Stop>,
    ) -> ControlFlow<Result<Done, CommandError>, Job<'a>> {
        let to = &job.file.to;
        match end {
            Ok(done) => return Break(Ok(done)),
            Err(Stop::Failed(e)) => return Break(Err(e)),
            Err(Stop::End) => return Break(Err(stopped())),
            Err(Stop::Refused(why)) => {
                let last = job.by.pop_front();
                // Nobody else is left: only now it is worth asking.
                if job.by.is_empty() && last != Some(By::Ffmpeg) && self.ffmpeg(job.file.format) {
                    job.by.push_back(By::Ffmpeg);
                }
                if job.by.is_empty() {
                    return Break(Err(refused(&job, &why)));
                }
                return Continue(job);
            }
            Err(Stop::Later) => return Continue(job),
            // What is damaged is found again as missing.
            Err(Stop::Again) => self.packets.all().clear(),
            Err(Stop::Large(bytes)) => {
                let most = job.most().unwrap_or(bytes) as f64;
                let part = most / bytes as f64;
                if !self.smaller(&mut job, part) {
                    let mb = |n: f64| format!("{:.1}", n / 1e6);
                    let message = format!("It needs {} MB at least.", mb(bytes as f64));
                    let fix = "Allow more, or choose a smaller size or a shorter part.";
                    return Break(Err(trouble("too_large", to, message, fix)));
                }
            }
        }
        job.tries += 1;
        if job.tries < TRIES {
            return Continue(job);
        }
        let message = "Its pieces do not stay as they are written.";
        let fix = "Is the disk with the project all right? Clear the cache and try again.";
        Break(Err(trouble("bad_pieces", to, message, fix)))
    }

    /// So much of what it had may be left. False: it does not get smaller.
    fn smaller(&self, job: &mut Job, part: f64) -> bool {
        if job.file.format.most().is_some() {
            let k = (part * 0.92).sqrt();
            let size = job.size.map(|n| (f64::from(n) * k / 2.0) as u32 * 2);
            job.size = size;
            job.look = self.look(job.file, size);
            return size.iter().all(|n| *n >= 16);
        }
        if !job.file.format.has_rate() {
            return false;
        }
        let before = job.bits.picture;
        // The sound stays as it is, and pictures never come out exactly.
        let sound = f64::from(job.bits.sound);
        let all = (f64::from(before) + sound) * part;
        job.bits.picture = ((all - sound) * 0.95).max(10_000.0) as u32;
        job.count > 0 && job.bits.picture < before && before > 10_000
    }

    /// What is seen in each piece of a file. Everything it needs is looked at
    /// here for the first time.
    pub fn cut(&self, job: &Job) -> Result<Cut, CommandError> {
        let steps = [job.steps.from, job.steps.step].map(f64::to_bits);
        self.cuts.get((job.look, steps, job.count), || {
            let eye = self.looks()[job.look].0.eye.clone();
            let begins = cut::begins(&self.video, &job.steps, job.count);
            let all = cut::pieces(job.count, job.rate.per_second(), &begins);
            let keys: Vec<OnceLock<Result<Key, CommandError>>> =
                all.iter().map(|_| OnceLock::new()).collect();
            let next = AtomicUsize::new(0);
            let some = || {
                while let Some(i) =
                    Some(next.fetch_add(1, Ordering::Relaxed)).filter(|i| *i < all.len())
                {
                    let _ = keys[i].set(self.seen(&eye, &job.steps, all[i].clone()));
                }
            };
            std::thread::scope(|s| {
                // Films that nobody opened before take a while. No more than
                // four at a time: they can be large.
                (1..self.threads.min(4).min(all.len())).for_each(|_| drop(s.spawn(some)));
                some();
            });
            let keys = keys.into_iter().map(|k| k.into_inner().unwrap_or_else(|| Err(stopped())));
            let keys: Vec<Key> = keys.collect::<Result<_, _>>()?;
            Ok(Arc::new(all.into_iter().zip(keys).collect()))
        })
    }

    /// A number for all that is seen in these pictures.
    fn seen(&self, eye: &Eye, steps: &Steps, all: Range<u32>) -> Result<Key, CommandError> {
        if !self.gate.pass(0) {
            return Err(stopped());
        }
        let video = eye.video();
        let mut sum = Sum::default();
        sum.add(&(video.size, video.rate.parts(), &video.background));
        for n in all {
            let seen = eye.seen(None, steps.at(n), &*self.known);
            sum.add(&seen.mark());
            let mut wrong = None;
            seen.sources(&mut |_, source, _| match self.known.one(source) {
                Ok(one) => sum.add(&one.key),
                Err(e) => wrong = Some(e),
            });
            wrong.map_or(Ok(()), Err)?;
        }
        Ok(sum.key())
    }

    fn hands(&self) -> Hands<'_> {
        Hands { known: &self.known, pieces: &self.pieces, gate: self.gate }
    }

    /// Whether anything is heard, and what, as a number.
    pub fn heard(&self, s: &Sound) -> Result<Option<Key>, CommandError> {
        let key = || s.part(&self.eye).key(&self.known);
        self.heard.get((s.from, s.length), key)
    }

    /// What is heard, as loud as it is wanted. None: nothing.
    pub fn voice(&self, s: &Sound) -> Result<Option<Voice>, CommandError> {
        let Some(own) = self.heard(s)? else { return Ok(None) };
        let make = || Voice::new(s.part(&self.eye), own, s.loudness, &self.hands());
        self.voices.get((own, s.loudness.map(f64::to_bits)), make).map(Some)
    }

    /// The same as samples, one piece after the other.
    pub fn samples(
        &self,
        voice: &Voice,
        mut to: impl FnMut(&[[f32; 2]], f64) -> Result<(), Stop>,
    ) -> Result<(), Stop> {
        voice.all(&self.hands(), |some, part| {
            if self.over.load(Ordering::Relaxed) { Err(Stop::End) } else { to(some, part) }
        })
    }

    /// The same, packed.
    pub fn packets(&self, s: &Sound, far: &dyn Fn(f64)) -> Result<Option<Arc<Packets>>, Stop> {
        let Some(voice) = self.voice(s)? else { return Ok(None) };
        let over = || self.over.load(Ordering::Relaxed);
        let make = || voice.packed(s.bits, &self.hands(), far, &over).map(Arc::new);
        self.packets.get((voice.key, s.bits), make).map(Some)
    }

    /// Makes these files side by side, as far as they come.
    fn round(
        &self,
        jobs: Vec<Job<'a>>,
        steps: Option<Steps>,
    ) -> Vec<(Job<'a>, Result<Done, Stop>)> {
        let steps = steps.unwrap_or(Steps { from: 0.0, step: 1.0 });
        let ready = |mut j: Job<'a>| {
            let work = self.work(&mut j);
            (j, work)
        };
        let mut all: Vec<_> = jobs.into_iter().map(ready).collect();
        later(&mut all);
        self.palettes(&mut all, steps);
        let mut lanes = Vec::new();
        let all: Vec<_> = all
            .into_iter()
            .map(|(job, work)| {
                let pictures = work.as_ref().map_or(Vec::new(), |w| w.pictures(&job));
                let weight = f64::from(job.count) * job.size.map(f64::from).iter().product::<f64>();
                let (count, new) = (u64::from(job.count), pictures.len() as u64);
                self.count.begin(job.i, weight + job.seconds() * 3e6, count, count - new);
                let lane = (!pictures.is_empty()).then(|| {
                    lanes.push(Lane { look: job.look, form: job.form(), all: pictures });
                    lanes.len() - 1
                });
                (job, work, lane)
            })
            .collect();
        self.drawn(lanes, steps, |belt| {
            std::thread::scope(|s| {
                let one = |(mut job, work, lane): (Job<'a>, Result<_, _>, _)| {
                    s.spawn(move || {
                        let (leaves, i) = (Leaves(belt, lane), job.i);
                        let next = || leaves.next().inspect(|_| self.count.one(i));
                        let end = work.and_then(|work| self.file(&mut job, work, &next));
                        let end = end.map_err(|e| match belt.trouble() {
                            Some(why) if e == Stop::End && !self.gate.stopped() => {
                                Stop::Failed(why)
                            }
                            _ => e,
                        });
                        drop(leaves);
                        (job, end)
                    })
                };
                let all: Vec<_> = all.into_iter().map(one).collect();
                all.into_iter().map(|t| t.join().unwrap_or_else(|e| resume_unwind(e))).collect()
            })
        })
    }

    /// Draws for these lanes while `with` takes the pictures.
    pub fn drawn<T>(&self, lanes: Vec<Lane>, steps: Steps, with: impl FnOnce(&Belt) -> T) -> T {
        let looks: Vec<Look> = self.looks().iter().map(|l| l.0.clone()).collect();
        let (none, ahead) = (lanes.is_empty(), room(&looks, &lanes));
        let tools = (&self.stock, &*self.known, self.gate);
        let belt = Belt::new(tools, looks, lanes, steps, ahead);
        std::thread::scope(|s| {
            let belt = &belt;
            if !none {
                let there = self.stock.easel().is_some();
                let (hands, helpers) =
                    (if there { DRAWERS } else { 1 }, self.threads.saturating_sub(1));
                (0..hands).for_each(|i| drop(s.spawn(move || belt.draw(i, helpers))));
                let n = READERS[usize::from(there)];
                (1..=n).for_each(|i| drop(s.spawn(move || belt.read(i, i == n))));
            }
            // Whatever happens, nobody waits for ever.
            let end = Ends(belt);
            let out = with(end.0);
            drop(end);
            out
        })
    }
}

/// Two files may have the same pictures and only another sound. What one of
/// them makes now is there for the other one in the next round.
fn later(all: &mut [(Job, Result<Work, Stop>)]) {
    let mut now = HashSet::new();
    for (_, work) in all {
        let Ok(Work::Film(film)) = work else { continue };
        let makes = film.makes();
        if !makes.is_empty() && makes.iter().all(|k| now.contains(k)) {
            *work = Err(Stop::Later);
        } else {
            now.extend(makes);
        }
    }
}

/// Which sound a file needs.
pub struct Sound {
    from: i64,
    length: u64,
    loudness: Option<f64>,
    bits: u32,
}

impl Sound {
    pub fn of(job: &Job) -> Self {
        Self {
            from: job.file.part.map_or(0, |p| p[0]),
            length: job.length,
            loudness: job.file.loudness,
            bits: job.bits.sound,
        }
    }

    fn part(&self, eye: &Arc<Eye>) -> Part {
        let from = eye.video().rate.seconds(self.from) * f64::from(RATE);
        Part { eye: eye.clone(), from: from.round() as i64, length: self.length }
    }
}

/// Takes pictures for one file, and lets the others go on when it is done.
struct Leaves<'a, 'b>(&'a Belt<'b>, Option<usize>);

impl Leaves<'_, '_> {
    fn next(&self) -> Option<super::belt::Drawn> {
        self.0.next(self.1?).map(|(_, drawn)| drawn)
    }
}

impl Drop for Leaves<'_, '_> {
    fn drop(&mut self) {
        self.1.into_iter().for_each(|lane| self.0.leave(lane));
    }
}

struct Ends<'a, 'b>(&'a Belt<'b>);

impl Drop for Ends<'_, '_> {
    fn drop(&mut self) {
        self.0.leave_all();
    }
}

/// So many pictures may be ready before they are asked for: all of them fit
/// into memory, however large they are.
fn room(looks: &[Look], lanes: &[Lane]) -> usize {
    const GB: u64 = 1 << 30;
    let half = bhippi_governor::physical_memory().unwrap_or(8 * GB) / 16;
    let half = half.clamp(GB / 2, 2 * GB);
    let area = |l: &Lane| looks[l.look].size.map(u64::from).iter().product::<u64>();
    let flat = |l: &Lane| matches!(l.form, Form::Nv12(_) | Form::Chip(_));
    let ready = |l: &Lane| area(l) * if flat(l) { 3 } else { 8 } / 2;
    let all = lanes.iter().map(ready).sum::<u64>().max(1);
    ((half / all) as usize).clamp(2, 48)
}

/// None of the encoders does it.
fn refused(job: &Job, why: &str) -> CommandError {
    let ([w, h], name) = (job.size, job.file.format.name());
    let rate = (job.rate.per_second() * 1e3).round() / 1e3;
    let message = format!(
        "No encoder here makes {name} of {w} × {h} pixels with {rate} pictures a second: {}",
        why.trim()
    );
    let large = u64::from(w) * u64::from(h) > 35_000_000;
    let fix = match job.file.format {
        Format::H264 if large => "HEVC holds pictures this large. Or choose a smaller size.",
        Format::H264 => "Choose another size, or fewer pictures a second.",
        _ => "H.264 works on every PC.",
    };
    trouble("no_encoder", &job.file.to, message, fix)
}
