//! Where pictures are drawn: by several threads, a few ahead of those who
//! pack them, and handed out strictly one after the other. Files that show
//! the same moments go side by side, so a source is read once for all of
//! them, and two that look the same are drawn once. What will be drawn next
//! is read by others in the meantime.

use std::collections::{BTreeMap, VecDeque};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use bhippi_geom::CommandError;
use bhippi_video::doc::Source;
use bhippi_video::seen::Eye;

use super::gate::{Gate, LOOK};
use super::known::{Known, named};
use super::nv12::Nv12;
use super::png;
use crate::draw::{Painter, Pictures, Sheet, asked};
use crate::reader::trouble;
use crate::stock::{ROOM, Stock, Want};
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
    Sheet,
    /// A file of its own.
    Png,
}

#[derive(Clone)]
pub enum Drawn {
    Nv12(Arc<Nv12>),
    Sheet(Arc<Sheet>),
    Png(Arc<Vec<u8>>),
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
    state: Mutex<State>,
    bell: Condvar,
}

struct State {
    /// For each lane.
    at: Vec<At>,
    /// To be read before it is needed.
    reads: VecDeque<Read>,
    /// The moments that were read and are not drawn yet: picture, look, bytes.
    early: VecDeque<(u32, usize, usize)>,
    trouble: Option<CommandError>,
}

/// So far ahead pictures are read: so many moments, together so many bytes.
/// The stock forgets what is too much, and to read it again takes long.
const EARLY: (usize, usize) = (8, ROOM / 3);

/// One picture of a file.
struct Read {
    look: usize,
    source: Arc<Source>,
    at: f64,
    need: [f64; 2],
}

/// How far a lane is.
#[derive(Default)]
struct At {
    /// Being read, being drawn, given away.
    read: usize,
    begun: usize,
    taken: usize,
    ready: BTreeMap<u32, Drawn>,
    left: bool,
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
        let state = State { at, reads: VecDeque::new(), early: VecDeque::new(), trouble: None };
        let state = Mutex::new(state);
        let bell = Condvar::new();
        Self { stock, known, gate, looks, lanes, steps, ahead: ahead.max(1), state, bell }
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
    /// this it is, and `helpers` how many others draw its pictures with it.
    pub fn draw(&self, i: usize, helpers: usize) {
        let _fall = Fall(self);
        let mut painter = Painter::default();
        let mut team = None;
        while self.gate.pass(i) {
            // In quiet it is all by itself.
            if self.gate.is_quiet() {
                team = None;
            } else if helpers > 0 && team.is_none() {
                team = Some(Team::new(helpers));
            }
            let Some(job) = self.job() else { return };
            match self.make(&mut painter, &job) {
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

    /// Reads what will be drawn next. `i` as in [`draw`](Self::draw). If
    /// something goes wrong here the drawing thread will find it again, and
    /// say so.
    pub fn read(&self, i: usize) {
        let stop = || self.gate.stopped();
        while self.gate.pass(i) {
            let Some(r) = self.next_read() else { return };
            let rate = self.looks[r.look].eye.video().rate;
            let mut files = self.stock.view(rate, Want::Own, true, &stop);
            files.picture(&r.source, r.at, r.need);
        }
    }

    fn next_read(&self) -> Option<Read> {
        let mut s = self.state();
        loop {
            if s.trouble.is_some() || self.gate.stopped() {
                return None;
            }
            if let Some(read) = s.reads.pop_front() {
                return Some(read);
            }
            // What is being drawn already is read there.
            s.at.iter_mut().for_each(|at| at.read = at.read.max(at.begun));
            let drawn = self.first(&s, |at| at.begun).map(|j| (j.n, j.look))?;
            while s.early.front().is_some_and(|e| (e.0, e.1) < drawn) {
                s.early.pop_front();
            }
            if s.early.len() >= EARLY.0 || s.early.iter().map(|e| e.2).sum::<usize>() > EARLY.1 {
                s = self.wait(s);
                continue;
            }
            let job = self.first(&s, |at| at.read)?;
            job.lanes.iter().for_each(|i| s.at[*i].read += 1);
            let look = &self.looks[job.look];
            let seen = look.eye.seen(None, self.steps.at(job.n), self.known);
            let mut bytes = 0;
            asked(look.eye.video(), &seen, look.size, &mut |source, at, need| {
                bytes += (need[0] * need[1] * 1.5) as usize;
                s.reads.push_back(Read { look: job.look, source: source.clone(), at, need });
            });
            s.early.push_back((job.n, job.look, bytes));
        }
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
        if let Some((path, why)) = files.lost.take() {
            let nothing = || {
                let message = "It gave no picture where one is needed.";
                trouble("no_picture", &path, message, "Is it cut short? Try to make it anew.")
            };
            return Err(named(why.unwrap_or_else(nothing), &path));
        }
        let sheet = Arc::new(sheet);
        let mut made: Vec<(Form, Drawn)> = Vec::new();
        let mut all = Vec::new();
        for lane in &job.lanes {
            let form = self.lanes[*lane].form;
            let there = made.iter().find(|m| m.0 == form).map(|m| m.1.clone());
            let drawn = match (there, form) {
                (Some(drawn), _) => drawn,
                (None, Form::Nv12(whole)) => Drawn::Nv12(Arc::new(Nv12::of(&sheet, whole))),
                (None, Form::Sheet) => Drawn::Sheet(sheet.clone()),
                (None, Form::Png) => Drawn::Png(Arc::new(png::packed(&sheet)?)),
            };
            made.push((form, drawn.clone()));
            all.push((*lane, drawn));
        }
        Ok(Some(all))
    }
}

type Made = Result<Option<Vec<(usize, Drawn)>>, CommandError>;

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
