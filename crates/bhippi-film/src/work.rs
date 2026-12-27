//! Looks and editing copies, made in the background by a process of their
//! own: below everything else that runs on the computer, a few at a time.
//! [`serve`] is that process, [`Copies`] the list of the one who wants them.

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};

use bhippi_geom::CommandError;
use serde::{Deserialize, Serialize};

use crate::copy::{self, Cache, Entry, Strip, Tape, Wish};
use crate::host::{Heard, Host, Program, Word};
use crate::reader::{self, Facts, trouble};
use crate::sound;
use crate::talk::{Trouble, line};

/// What can be made of a film.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A few pictures, to see what it is.
    Look,
    /// All of them, its thumbnails, its sound and its wave.
    Copy,
}

/// One thing to be made: of which film, and in which folder it is kept.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Job {
    pub kind: Kind,
    pub path: PathBuf,
    pub copies: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "snake_case")]
enum Ask {
    Make {
        id: u64,
        job: Job,
    },
    /// It is not wanted any more, whether begun or not.
    Leave {
        id: u64,
    },
    /// Throws away what was not used for longest until all of it takes no
    /// more than so many bytes.
    Clean {
        copies: PathBuf,
        limit: u64,
    },
}

impl Word for Ask {
    fn line(self) -> String {
        line(&self)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "say", rename_all = "snake_case")]
enum Say {
    /// So much of it is done, from 0 to 1.
    Part {
        id: u64,
        part: f32,
    },
    /// Some of it can be used by now: the sound.
    Some {
        id: u64,
    },
    Done {
        id: u64,
        facts: Facts,
    },
    Failed {
        id: u64,
        error: Trouble,
    },
}

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether it is there already. Reads a little of the film.
pub fn there(job: &Job) -> Option<Facts> {
    let entry = Cache::new(&job.copies, u64::MAX).entry(&job.path).ok()?;
    let facts = entry.facts()?;
    let heard = || facts.sound.is_none() || Tape::open(&entry.sound()).is_ok();
    let whole = match (job.kind, facts.kind) {
        (Kind::Look, reader::Kind::Sound) => entry.waves().is_file(),
        (Kind::Look, _) => entry.look().is_some(),
        (Kind::Copy, reader::Kind::Sound) => heard(),
        (Kind::Copy, _) => heard() && Strip::open(&entry.pictures()).is_ok(),
    };
    whole.then_some(facts)
}

/// What the process does with its two lists.
struct Hands {
    lists: Mutex<Lists>,
    bell: Condvar,
}

#[derive(Default)]
struct Lists {
    looks: VecDeque<(u64, Job)>,
    copies: VecDeque<(u64, Job)>,
    /// What is being made now, and how to stop it.
    now: HashMap<u64, Arc<AtomicBool>>,
    over: bool,
}

/// Makes what is asked for, line by line, until there is nothing more to
/// read. `threads` is how many pictures are worked on at a time.
pub fn serve(input: impl BufRead, output: impl Write + Send, threads: usize) {
    let output = Mutex::new(output);
    let say = |s: Say| {
        let mut out = locked(&output);
        let _ = out.write_all(line(&s).as_bytes()).and_then(|()| out.flush());
    };
    let hands = Hands { lists: Mutex::default(), bell: Condvar::new() };
    std::thread::scope(|s| {
        // A look never waits behind a long copy.
        for kind in [Kind::Look, Kind::Copy] {
            let (hands, say) = (&hands, &say);
            s.spawn(move || work(hands, kind, threads, say));
        }
        for text in input.lines() {
            let Ok(text) = text else { break };
            let Ok(ask) = serde_json::from_str(&text) else { continue };
            let mut l = locked(&hands.lists);
            match ask {
                Ask::Make { id, job } => match job.kind {
                    Kind::Look => l.looks.push_back((id, job)),
                    Kind::Copy => l.copies.push_back((id, job)),
                },
                Ask::Leave { id } => {
                    l.looks.retain(|j| j.0 != id);
                    l.copies.retain(|j| j.0 != id);
                    if let Some(stop) = l.now.get(&id) {
                        stop.store(true, Ordering::Relaxed);
                    }
                }
                Ask::Clean { copies, limit } => {
                    drop(l);
                    Cache::new(copies, limit).clean();
                    continue;
                }
            }
            drop(l);
            hands.bell.notify_all();
        }
        let mut l = locked(&hands.lists);
        l.over = true;
        l.now.values().for_each(|stop| stop.store(true, Ordering::Relaxed));
        drop(l);
        hands.bell.notify_all();
    });
}

fn work(hands: &Hands, kind: Kind, threads: usize, say: &(dyn Fn(Say) + Sync)) {
    loop {
        let mut l = locked(&hands.lists);
        let (id, job) = loop {
            if l.over {
                return;
            }
            let list = if kind == Kind::Look { &mut l.looks } else { &mut l.copies };
            match list.pop_front() {
                Some(next) => break next,
                None => l = hands.bell.wait(l).unwrap_or_else(PoisonError::into_inner),
            }
        };
        let stop = Arc::new(AtomicBool::new(false));
        l.now.insert(id, stop.clone());
        drop(l);
        // Not every small step is worth a line.
        let last = Mutex::new(-1.0f32);
        let part = |part: f32| {
            let mut last = locked(&last);
            if part - *last >= 0.01 {
                *last = part;
                say(Say::Part { id, part });
            }
        };
        let some = || say(Say::Some { id });
        // Should this take the process down, it is known what it was.
        part(0.0);
        match make(&job, &Wish { threads, say: &part, stop: &stop }, &some) {
            Ok(facts) => say(Say::Done { id, facts }),
            Err(e) => say(Say::Failed { id, error: e.into() }),
        }
        locked(&hands.lists).now.remove(&id);
    }
}

/// Makes what is not there yet.
fn make(job: &Job, wish: &Wish, some: &dyn Fn()) -> Result<Facts, CommandError> {
    let path = &job.path;
    #[cfg(test)]
    crate::host::deadly(path);
    if let Some(facts) = there(job) {
        return Ok(facts);
    }
    let entry = Cache::new(&job.copies, u64::MAX).entry(path).map_err(|e| gone(path, &e))?;
    // In some files there is nothing to see, only to hear.
    let only_sound = |e: &CommandError| e.code == "no_picture";
    if job.kind == Kind::Look {
        return match copy::look(path, &entry, wish) {
            Err(e) if only_sound(&e) => copy::listen(path, &entry, wish).map_err(|_| e),
            made => made,
        };
    }
    // The sound first: it is there within seconds, and with it the wave.
    if Tape::open(&entry.sound()).is_err() {
        let quiet = Wish { threads: 1, say: &|_| {}, stop: wish.stop };
        match copy::sound(path, &entry, &quiet) {
            Ok(_) => some(),
            // Without sound, or with one nobody can read: the pictures count.
            Err(e) if e.code == "stopped" => return Err(e),
            Err(_) => {}
        }
    }
    let facts = match copy::pictures(path, &entry, wish) {
        Err(e) if only_sound(&e) => sound::look(path).map_err(|_| e)?,
        made => made?,
    };
    entry.note(path, &facts).map_err(|e| gone(path, &e))?;
    Ok(facts)
}

fn gone(path: &Path, e: &std::io::Error) -> CommandError {
    trouble("cannot_read", path, format!("It cannot be read: {e}."), "")
}

/// How far something is.
#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Waiting,
    /// Being made: from 0 to 1. `sound`: that can be used by now.
    Working {
        part: f32,
        sound: bool,
    },
    Done(Facts),
    Failed(Trouble),
}

impl State {
    /// Nothing more will come.
    pub fn over(&self) -> bool {
        matches!(self, Self::Done(_) | Self::Failed(_))
    }
}

/// What was asked for and how far it is. The process runs only as long as
/// something is made.
pub struct Copies {
    all: Arc<All>,
}

/// Told what changed.
type Tell = Box<dyn Fn(&Job, &State) + Send + Sync>;

struct All {
    program: Program,
    list: Mutex<List>,
    tell: Tell,
}

#[derive(Default)]
struct List {
    next: u64,
    jobs: HashMap<Job, Item>,
    host: Option<Host<Ask>>,
    /// What was being made when the process died. One of them is why, so
    /// each is tried by itself before anything else is made.
    alone: VecDeque<u64>,
}

struct Item {
    id: u64,
    state: State,
    /// Whether the process knows of it.
    sent: bool,
}

impl List {
    fn of(&mut self, id: u64) -> Option<(&Job, &mut Item)> {
        self.jobs.iter_mut().find(|j| j.1.id == id)
    }

    /// Hands on what the process does not know of yet.
    fn send(&mut self) {
        let alone = self.alone.front().copied();
        let next = |i: &Item| !i.sent && alone.is_none_or(|a| a == i.id);
        let mut all: Vec<_> = self.jobs.iter_mut().filter(|j| next(j.1)).collect();
        all.sort_by_key(|j| j.1.id);
        for (job, item) in all {
            if let Some(host) = &self.host {
                host.say(Ask::Make { id: item.id, job: job.clone() });
                item.sent = true;
            }
        }
    }

    /// This one is over: the next may come.
    fn over(&mut self, id: u64) {
        self.alone.retain(|a| *a != id);
        self.send();
    }
}

impl Copies {
    /// `tell` is called by a thread of its own whenever something is further.
    pub fn new(program: Program, tell: impl Fn(&Job, &State) + Send + Sync + 'static) -> Self {
        let list = Mutex::default();
        Self { all: Arc::new(All { program, list, tell: Box::new(tell) }) }
    }

    /// Has it made, unless that is under way. Says how far it is. What was
    /// made before may be gone, or the film be another one by now: it is
    /// looked at again, and [`there`] says beforehand whether that is needed.
    pub fn want(&self, job: &Job) -> State {
        let mut l = locked(&self.all.list);
        if let Some(item) = l.jobs.get(job).filter(|i| !i.state.over()) {
            return item.state.clone();
        }
        l.next += 1;
        let item = Item { id: l.next, state: State::Waiting, sent: false };
        l.jobs.insert(job.clone(), item);
        self.all.host(&mut l);
        l.send();
        State::Waiting
    }

    pub fn state(&self, job: &Job) -> Option<State> {
        locked(&self.all.list).jobs.get(job).map(|i| i.state.clone())
    }

    /// It is not needed any more.
    pub fn leave(&self, job: &Job) {
        let mut l = locked(&self.all.list);
        if l.jobs.get(job).is_none_or(|i| matches!(i.state, State::Done(_))) {
            return;
        }
        if let Some(Item { id, .. }) = l.jobs.remove(job) {
            if let Some(host) = &l.host {
                host.say(Ask::Leave { id });
            }
            l.over(id);
        }
    }

    /// Keeps the folder within its size.
    pub fn clean(&self, copies: &Path, limit: u64) {
        let mut l = locked(&self.all.list);
        self.all.host(&mut l).say(Ask::Clean { copies: copies.into(), limit });
    }

    /// Ends the process when nothing is made. To be called from time to time.
    pub fn rest(&self) {
        let mut l = locked(&self.all.list);
        if l.jobs.values().all(|i| i.state.over()) {
            l.host = None;
        }
    }
}

impl All {
    fn host<'a>(self: &Arc<Self>, l: &'a mut List) -> &'a Host<Ask> {
        l.host.get_or_insert_with(|| {
            let own: Weak<Self> = Arc::downgrade(self);
            Host::start(self.program.clone(), move |heard| {
                if let Some(own) = own.upgrade() {
                    own.heard(heard);
                }
            })
        })
    }

    fn heard(&self, heard: Heard<Say>) {
        match heard {
            Heard::Begun { again: false } => {}
            Heard::Begun { again: true } => self.again(),
            Heard::Said(Say::Part { id, part }) => self.change(id, |s| {
                let sound = matches!(s, State::Working { sound: true, .. });
                State::Working { part, sound }
            }),
            Heard::Said(Say::Some { id }) => self.change(id, |s| {
                let part = if let State::Working { part, .. } = s { *part } else { 0.0 };
                State::Working { part, sound: true }
            }),
            Heard::Said(Say::Done { id, facts }) => self.change(id, |_| State::Done(facts)),
            Heard::Said(Say::Failed { id, error }) => self.change(id, |_| State::Failed(error)),
            Heard::Lost(why) => {
                let error =
                    Trouble { code: "worker_lost".into(), message: why, fix: String::new() };
                // The next one that is wanted starts a new process.
                let mut l = locked(&self.list);
                l.host = None;
                let all: Vec<u64> = l.jobs.values().map(|i| i.id).collect();
                drop(l);
                for id in all {
                    self.change(id, |_| State::Failed(error.clone()));
                }
            }
        }
    }

    /// What is over stays as it is.
    fn change(&self, id: u64, to: impl FnOnce(&State) -> State) {
        let mut l = locked(&self.list);
        let Some((job, item)) = l.of(id).filter(|(_, i)| !i.state.over()) else { return };
        item.state = to(&item.state);
        let (job, new) = (job.clone(), item.state.clone());
        if new.over() {
            l.over(id);
        }
        drop(l);
        (self.tell)(&job, &new);
    }

    /// It died and runs again, and knows nothing any more.
    fn again(&self) {
        let mut l = locked(&self.list);
        let mut begun = Vec::new();
        for item in l.jobs.values_mut().filter(|i| !i.state.over()) {
            if matches!(item.state, State::Working { .. }) {
                begun.push(item.id);
            }
            (item.state, item.sent) = (State::Waiting, false);
        }
        begun.sort_unstable();
        // It was the only one that was being made: so it is why.
        if let Some(id) = l.alone.front().copied().filter(|a| begun.contains(a)) {
            drop(l);
            let error = Trouble {
                code: "reader_died".into(),
                message: "This film stops the program that reads it.".into(),
                fix: "It may be damaged. Converting it to MP4 usually helps.".into(),
            };
            return self.change(id, |_| State::Failed(error));
        }
        l.alone.extend(begun);
        l.send();
    }
}

/// The folder of one film's copies, for whoever shows them.
pub fn entry(copies: &Path, path: &Path) -> Option<Entry> {
    Cache::new(copies, u64::MAX).entry(path).ok()
}
