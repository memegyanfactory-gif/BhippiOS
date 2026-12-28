//! Where pictures are drawn: one after the other, each of them by several
//! threads together, a few ahead of those who pack them. Files that show the
//! same moments go side by side, so a source is read once for all of them,
//! and two that look the same are drawn once. What will be drawn next is read
//! by others in the meantime, and before a cut the next film is opened.
//!
//! Where a graphics card draws, each thread has it draw one picture by itself:
//! it only says what there is to do. When the card fails, the processor goes
//! on from there.

use std::collections::{BTreeMap, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};

use bhippi_geom::CommandError;
use bhippi_video::doc::Source;
use bhippi_video::seen::Eye;

use super::gate::{Gate, LOOK};
use super::known::{Known, named};
use super::nv12::{Nv12, Ready};
use super::{jpg, png};
use crate::draw::{Painter, Sheet, asked, card};
use crate::reader::trouble;
use crate::stock::{Stock, View, Want, goes_on};
use crate::team::Team;

/// One way the video is drawn: its shape, with subtitles or without, at one
/// size.
#[derive(Clone)]
pub struct Look {
    pub eye: Arc<Eye>,
    pub size: [u32; 2],
}

/// Which moments of the video the pictures of a file show.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Steps {
    /// In pictures of the video: the first one, and from one to the next.
    pub from: f64,
    pub step: f64,
}

impl Steps {
    pub fn at(&self, n: u32) -> f64 {
        let at = self.from + f64::from(n) * self.step;
        // Whole ones are meant to be whole.
        if (at - at.round()).abs() < 1e-6 { at.round() } else { at }
    }
}

/// What a file needs of a drawn picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// For an encoder that wants at least this size.
    Nv12([u32; 2]),
    /// The same for one that sits on the graphics card.
    Chip([u32; 2]),
    Sheet,
    /// A file of its own.
    Png,
    /// The same, this good of 100.
    Jpeg(u8),
}

#[derive(Clone)]
pub enum Drawn {
    Nv12(Ready),
    Sheet(Arc<Sheet>),
    File(Arc<Vec<u8>>),
}

/// The pictures of one file.
pub struct Lane {
    pub look: usize,
    pub form: Form,
    /// Which ones, one after the other.
    pub all: Vec<u32>,
}

pub struct Belt<'a> {
    pub stock: &'a Stock,
    pub known: &'a Known,
    pub gate: &'a Gate,
    looks: Vec<Look>,
    lanes: Vec<Lane>,
    steps: Steps,
    /// So many may be ready before they are asked for.
    ahead: usize,
    /// The graphics card does not draw any more.
    plain: AtomicBool,
    state: Mutex<State>,
    bell: Condvar,
}

struct State {
    /// For each lane.
    at: Vec<At>,
    /// What the next pictures need. So many of them were read, or are being
    /// read.
    ahead: VecDeque<Moment>,
    read: usize,
    /// What is still to be read for the last one of those.
    reads: VecDeque<Read>,
    /// Films that are to be opened for later.
    cuts: VecDeque<Read>,
    trouble: Option<CommandError>,
}

/// What one picture needs of the files.
struct Moment {
    n: u32,
    look: usize,
    reads: Vec<Read>,
    bytes: usize,
}

/// So far ahead pictures are read: so many moments, and together no more than
/// one of so many parts of what the stock has room for. It forgets what is too
/// much, and to read that again takes long.
const EARLY: (usize, usize) = (8, 3);
/// Why the processor draws and not the graphics card: the first reason there
/// was. The film is the same, but it takes ten times as long.
pub static FELL_BACK: OnceLock<String> = OnceLock::new();

pub fn fell_back(why: &str) {
    let _ = FELL_BACK.set(why.into());
}

/// So many pictures the graphics card may have waiting for an encoder.
const THERE: usize = 8;
/// So many moments ahead a film is opened: a large one takes up to a second.
const CUTS: usize = 60;
/// So many moments further than it is read everything is known: when another
/// one needs the same picture larger, it is read as large as that.
const KNOWN: usize = 12;
/// For so many cuts of one film at the same time. It is only open at a few
/// places.
const PLACES: usize = 2;

/// One picture of a file.
#[derive(Clone)]
struct Read {
    /// For this picture.
    n: u32,
    look: usize,
    source: Arc<Source>,
    at: f64,
    need: [f64; 2],
    /// Here a film begins, or goes on somewhere else.
    cut: bool,
}

/// How far a lane is.
#[derive(Default)]
struct At {
    /// Looked at, being drawn, given away.
    seen: usize,
    begun: usize,
    taken: usize,
    ready: BTreeMap<u32, Drawn>,
    left: bool,
}

fn same(a: &Source, b: &Source) -> bool {
    a.origin.path() == b.origin.path()
}

/// One picture to be drawn, and for whom.
struct Job {
    n: u32,
    look: usize,
    lanes: Vec<usize>,
}

impl<'a> Belt<'a> {
    pub fn new(
        (stock, known, gate): (&'a Stock, &'a Known, &'a Gate),
        looks: Vec<Look>,
        lanes: Vec<Lane>,
        steps: Steps,
        ahead: usize,
    ) -> Self {
        let at = lanes.iter().map(|_| At::default()).collect();
        let state = State {
            at,
            ahead: VecDeque::new(),
            read: 0,
            reads: VecDeque::new(),
            cuts: VecDeque::new(),
            trouble: None,
        };
        let (state, bell, plain) = (Mutex::new(state), Condvar::new(), AtomicBool::new(false));
        let ahead = if stock.easel().is_some() { ahead.min(THERE) } else { ahead }.max(1);
        Self { stock, known, gate, looks, lanes, steps, ahead, plain, state, bell }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait<'g>(&self, s: MutexGuard<'g, State>) -> MutexGuard<'g, State> {
        self.bell.wait_timeout(s, LOOK).unwrap_or_else(PoisonError::into_inner).0
    }

    /// The next picture of a lane, as soon as it is ready. None: there are no
    /// more, or it was stopped, or something went [wrong](Self::trouble).
    pub fn next(&self, lane: usize) -> Option<(u32, Drawn)> {
        // While it is paused, nothing is packed either.
        self.gate.pass(0);
        let mut s = self.state();
        loop {
            let at = &mut s.at[lane];
            let n = *self.lanes[lane].all.get(at.taken)?;
            if let Some(drawn) = at.ready.remove(&n) {
                at.taken += 1;
                drop(s);
                self.bell.notify_all();
                return Some((n, drawn));
            }
            if s.trouble.is_some() || self.gate.stopped() {
                return None;
            }
            s = self.wait(s);
        }
    }

    /// This lane needs no more.
    pub fn leave(&self, lane: usize) {
        let mut s = self.state();
        s.at[lane].left = true;
        s.at[lane].ready.clear();
        drop(s);
        self.bell.notify_all();
    }

    /// Nobody needs any more.
    pub fn leave_all(&self) {
        (0..self.lanes.len()).for_each(|lane| self.leave(lane));
    }

    /// Why there are no more pictures.
    pub fn trouble(&self) -> Option<CommandError> {
        self.state().trouble.clone()
    }

    /// Draws until everything is drawn. `i` says which of the threads that do
    /// this it is, and `helpers` how many others draw its pictures with it
    /// when the processor does it: then the first one stays alone.
    pub fn draw(&self, i: usize, helpers: usize) {
        let _fall = Fall(self);
        let mut painter = Painter::default();
        let mut there = self.stock.easel().cloned().map(card::Painter::new);
        let mut team = None;
        while self.gate.pass(i) {
            if self.plain.load(Ordering::Relaxed) {
                there = None;
            }
            if there.is_none() && i > 0 {
                return;
            }
            // In quiet it is all by itself.
            if there.is_some() || self.gate.is_quiet() {
                team = None;
            } else if helpers > 0 && team.is_none() {
                team = Some(Team::new(helpers));
            }
            let Some(job) = self.job() else { return };
            let made = there.as_mut().and_then(|p| {
                self.make_there(p, &job)
                    .inspect_err(|e| fell_back(&format!("picture {}: {e}", job.n)))
                    .ok()
            });
            if there.is_some() && made.is_none() {
                self.plain.store(true, Ordering::Relaxed);
            }
            match made.unwrap_or_else(|| self.make(&mut painter, &job)) {
                Ok(Some(all)) => {
                    let mut s = self.state();
                    for (lane, drawn) in all {
                        if !s.at[lane].left {
                            s.at[lane].ready.insert(job.n, drawn);
                        }
                    }
                }
                Ok(None) => return,
                Err(e) => self.state().trouble = Some(e),
            }
            self.bell.notify_all();
        }
    }

    /// The earliest one nobody has begun, and everybody who needs it. A lane
    /// that has enough of them ready holds up all others: so they stay
    /// together.
    fn job(&self) -> Option<Job> {
        let mut s = self.state();
        loop {
            if s.trouble.is_some() || self.gate.stopped() {
                return None;
            }
            let job = self.first(&s, |at| at.begun)?;
            if job.lanes.iter().all(|i| s.at[*i].begun - s.at[*i].taken < self.ahead) {
                job.lanes.iter().for_each(|i| s.at[*i].begun += 1);
                drop(s);
                // Whoever reads ahead may go on.
                self.bell.notify_all();
                return Some(job);
            }
            s = self.wait(s);
        }
    }

    /// The earliest one of those the lanes are at, and which lanes that are.
    fn first(&self, s: &State, at: impl Fn(&At) -> usize) -> Option<Job> {
        let next = |i: usize| {
            let n = self.lanes[i].all.get(at(&s.at[i])).filter(|_| !s.at[i].left)?;
            Some((*n, self.lanes[i].look))
        };
        let all = 0..self.lanes.len();
        let (n, look) = all.clone().filter_map(next).min()?;
        let lanes = all.filter(|i| next(*i) == Some((n, look))).collect();
        Some(Job { n, look, lanes })
    }

    /// Reads what will be drawn next. `i` as in [`draw`](Self::draw), and with
    /// `cuts` it opens films first of all. If something goes wrong here the
    /// drawing thread will find it again, and say so.
    pub fn read(&self, i: usize, cuts: bool) {
        let stop = || self.gate.stopped();
        while self.gate.pass(i) {
            let Some((r, soon)) = self.next_read(cuts) else { return };
            let rate = self.looks[r.look].eye.video().rate;
            let mut files = self.stock.view(rate, Want::Own, true, &stop);
            if soon {
                files.soon(&r.source, r.at, r.need);
            } else {
                files.early(&r.source, r.at, r.need);
            }
        }
    }

    /// What is to be read now, or with `true` only to be opened.
    fn next_read(&self, cuts: bool) -> Option<(Read, bool)> {
        let mut s = self.state();
        loop {
            if s.trouble.is_some() || self.gate.stopped() {
                return None;
            }
            // What is being drawn already is read there. After a quiet time
            // that can be a lot.
            let drawn = self.first(&s, |at| at.begun).map(|j| (j.n, j.look))?;
            let late = |r: &mut Read| (r.n, r.look) < drawn;
            while s.cuts.pop_front_if(late).is_some() {}
            while s.reads.pop_front_if(late).is_some() {}
            if let Some(cut) = s.cuts.pop_front_if(|_| cuts) {
                return Some((cut, true));
            }
            if let Some(read) = s.reads.pop_front() {
                return Some((read, false));
            }
            while s.ahead.pop_front_if(|m| (m.n, m.look) < drawn).is_some() {
                s.read = s.read.saturating_sub(1);
            }
            if s.ahead.len() < s.read + KNOWN && self.look_on(&mut s) {
                continue;
            }
            let bytes = s.ahead.iter().take(s.read).map(|m| m.bytes).sum::<usize>();
            let full = s.read >= EARLY.0 || bytes > self.stock.room() / EARLY.1;
            if let Some(next) = s.ahead.get(s.read).filter(|_| !full) {
                let reads: Vec<_> = next.reads.iter().map(|r| self.for_all(&s, r)).collect();
                s.reads.extend(reads);
                s.read += 1;
            } else if s.ahead.len() >= CUTS || !self.look_on(&mut s) {
                s = self.wait(s);
            }
        }
    }

    /// The same picture as large as anybody needs it soon.
    fn for_all(&self, s: &State, r: &Read) -> Read {
        let mut one = r.clone();
        for o in s.ahead.iter().flat_map(|m| &m.reads) {
            if (o.at - r.at).abs() < 1.0 && same(&o.source, &r.source) {
                one.need = [0, 1].map(|i| one.need[i].max(o.need[i]));
            }
        }
        one
    }

    /// Finds out what one more picture needs. False: there are no more.
    fn look_on(&self, s: &mut State) -> bool {
        let Some(job) = self.first(s, |at| at.seen) else { return false };
        job.lanes.iter().for_each(|i| s.at[*i].seen += 1);
        let look = &self.looks[job.look];
        let (video, at) = (look.eye.video(), self.steps.at(job.n));
        let seen = look.eye.seen(None, at, self.known);
        let mut reads = Vec::new();
        let before = s.ahead.iter().rev().find(|m| m.look == job.look);
        asked(video, &seen, look.size, &mut |source, at, need| {
            let on = |r: &Read| same(&r.source, source) && goes_on(r.at, at, video.rate);
            let cut = !before.is_some_and(|m| m.reads.iter().any(on));
            reads.push(Read { n: job.n, look: job.look, source: source.clone(), at, need, cut });
        });
        for r in reads.iter().filter(|r| r.cut) {
            let all = s.ahead.iter().skip(s.read).flat_map(|m| &m.reads);
            if all.filter(|o| o.cut && same(&o.source, &r.source)).count() < PLACES {
                s.cuts.push_back(r.clone());
            }
        }
        let bytes = reads.iter().map(|r| self.stock.weight(&r.source, r.need)).sum();
        s.ahead.push_back(Moment { n: job.n, look: job.look, reads, bytes });
        true
    }

    /// None: it was stopped in the middle.
    fn make(&self, painter: &mut Painter, job: &Job) -> Made {
        let look = &self.looks[job.look];
        let video = look.eye.video();
        let seen = look.eye.seen(None, self.steps.at(job.n), self.known);
        let stop = || self.gate.stopped();
        let mut files = self.stock.view(video.rate, Want::Own, true, &stop);
        let sheet = painter.draw(video, &seen, look.size, &mut files);
        if files.gone {
            return Ok(None);
        }
        lost(&mut files)?;
        let sheet = Arc::new(sheet);
        self.given(job, |form| {
            Ok(match form {
                Form::Nv12(whole) | Form::Chip(whole) => {
                    Drawn::Nv12(Ready::Here(Arc::new(Nv12::of(&sheet, whole))))
                }
                Form::Sheet => Drawn::Sheet(sheet.clone()),
                Form::Png => Drawn::File(Arc::new(png::packed(&sheet)?)),
                Form::Jpeg(good) => Drawn::File(Arc::new(jpg::packed(&sheet, good)?)),
            })
        })
    }

    /// The same by the graphics card. An error of it is not one of the files:
    /// the processor may do it.
    fn make_there(&self, painter: &mut card::Painter, job: &Job) -> Result<Made, card::Error> {
        let look = &self.looks[job.look];
        let video = look.eye.video();
        let seen = look.eye.seen(None, self.steps.at(job.n), self.known);
        let stop = || self.gate.stopped();
        let mut files = self.stock.view(video.rate, Want::Own, true, &stop);
        let mut flat = Vec::new();
        let mut whole = false;
        for lane in &job.lanes {
            match self.lanes[*lane].form {
                Form::Nv12(size) | Form::Chip(size) if flat.contains(&size) => {}
                Form::Nv12(size) | Form::Chip(size) => flat.push(size),
                Form::Sheet | Form::Png | Form::Jpeg(_) => whole = true,
            }
        }
        let made = painter.several(video, &seen, look.size, &mut files, (&flat, whole));
        if files.gone {
            return Ok(Ok(None));
        }
        let (made, back) = made?;
        if let Err(e) = lost(&mut files) {
            return Ok(Err(e));
        }
        let made: Vec<_> = made.into_iter().map(Arc::new).collect();
        let sheet = back.map(|b| b.sheet().map(Arc::new)).transpose()?;
        let mut here = Vec::new();
        for lane in &job.lanes {
            // Those that have to be here are fetched now: this thread waits
            // for the card, and not the one that packs.
            if let Form::Nv12(size) = self.lanes[*lane].form
                && let Some(i) = flat.iter().position(|f| *f == size)
                && !here.iter().any(|(f, _)| *f == size)
            {
                here.push((size, Arc::new(Nv12 { size: made[i].size(), all: made[i].fetch()? })));
            }
        }
        let nothing = || trouble("fell_over", Path::new("export"), "A picture was not drawn.", "");
        Ok(self.given(job, |form| match form {
            Form::Chip(size) => {
                let i = flat.iter().position(|f| *f == size).ok_or_else(nothing)?;
                Ok(Drawn::Nv12(Ready::There(made[i].clone())))
            }
            Form::Nv12(size) => {
                let one = here.iter().find(|(f, _)| *f == size).ok_or_else(nothing)?;
                Ok(Drawn::Nv12(Ready::Here(one.1.clone())))
            }
            Form::Sheet => Ok(Drawn::Sheet(sheet.clone().ok_or_else(nothing)?)),
            Form::Png => {
                let sheet = sheet.as_ref().ok_or_else(nothing)?;
                Ok(Drawn::File(Arc::new(png::packed(sheet)?)))
            }
            Form::Jpeg(good) => {
                let sheet = sheet.as_ref().ok_or_else(nothing)?;
                Ok(Drawn::File(Arc::new(jpg::packed(sheet, good)?)))
            }
        }))
    }

    /// What everybody gets who needs this picture. Two who want the same
    /// share it.
    fn given(&self, job: &Job, make: impl Fn(Form) -> Result<Drawn, CommandError>) -> Made {
        let mut made: Vec<(Form, Drawn)> = Vec::new();
        let mut all = Vec::new();
        for lane in &job.lanes {
            let form = self.lanes[*lane].form;
            let drawn = match made.iter().find(|m| m.0 == form) {
                Some(m) => m.1.clone(),
                None => make(form)?,
            };
            made.push((form, drawn.clone()));
            all.push((*lane, drawn));
        }
        Ok(Some(all))
    }
}

type Made = Result<Option<Vec<(usize, Drawn)>>, CommandError>;

/// Why a picture that is needed was not there.
fn lost(files: &mut View) -> Result<(), CommandError> {
    let Some((path, why)) = files.lost.take() else { return Ok(()) };
    let nothing = || {
        let message = "It gave no picture where one is needed.";
        trouble("no_picture", &path, message, "Is it cut short? Try to make it anew.")
    };
    Err(named(why.unwrap_or_else(nothing), &path))
}

/// When a drawing thread falls over, nobody waits for its picture.
struct Fall<'a, 'b>(&'a Belt<'b>);

impl Drop for Fall<'_, '_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let message = "Something in Bhippi went wrong while a picture was drawn.";
            let e = trouble("fell_over", Path::new("export"), message, "Try it once more.");
            self.0.state().trouble.get_or_insert(e);
            self.0.bell.notify_all();
        }
    }
}
