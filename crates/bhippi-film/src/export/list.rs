//! What is to be exported, for the program whose buttons ask for it: one
//! after the other, by a [process](super::serve) of its own that runs only as
//! long as there is something to do.
//!
//! When that process dies, it is started again and goes on where it was. If
//! it dies once more it goes on without the chips of the graphics card, whose
//! driver may be why, and after the third time the export has failed and says
//! so.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use super::can::Offer;
use super::serve::{Ask, Say};
use super::{Ended, Now, Order, names};
use crate::host::{Heard, Host, Program};
use crate::reader::name_of;
use crate::talk::Trouble;

/// So often the process may die while it makes the same export.
const DEATHS: u32 = 3;

/// How far an export is.
#[derive(Debug, Clone, PartialEq)]
pub enum State {
    /// Others come before it.
    Waiting,
    Working(Now),
    /// Until it is told to go on. Those after it wait as well.
    Paused(Now),
    /// Every file is there.
    Done,
    /// At least one file did not come out: this is why the first one did not.
    /// The others may be there.
    Failed(Trouble),
    Stopped,
}

impl State {
    /// Nothing more comes, unless it is begun [again](Exports::again).
    pub fn over(&self) -> bool {
        matches!(self, Self::Done | Self::Failed(_) | Self::Stopped)
    }
}

/// One export as it is now.
#[derive(Debug, Clone, PartialEq)]
pub struct Export {
    pub id: u64,
    pub order: Arc<Order>,
    pub state: State,
    /// What became of each of its files. None: not over yet.
    pub files: Vec<Option<Ended>>,
    /// So often the process died while it made this one.
    pub deaths: u32,
}

/// All exports since the program began.
pub struct Exports {
    all: Arc<All>,
}

type Tell = Box<dyn Fn(&Export) + Send + Sync>;
type Then = Box<dyn FnOnce(Result<Vec<Offer>, Trouble>) + Send>;

struct All {
    program: Program,
    list: Mutex<List>,
    tell: Tell,
}

#[derive(Default)]
struct List {
    all: Vec<Item>,
    /// For exports, for what the process is told to make, and for processes.
    numbers: u64,
    /// The process, and which one it is.
    host: Option<(u64, Host<Ask>)>,
    /// What it makes now, by the number it knows it by.
    now: Option<u64>,
    quiet: bool,
    /// What it read last.
    reads: Vec<PathBuf>,
    /// Who wants to know what can be made here.
    asks: Vec<(PathBuf, Then)>,
}

struct Item {
    one: Export,
    paused: bool,
    /// The number the process knows it by, and which of its files it makes.
    run: u64,
    files: Vec<usize>,
}

impl Item {
    /// It died and is not begun again: so nobody else removes what it left.
    fn fails(&mut self, why: Trouble) {
        self.one.state = State::Failed(why);
        self.one.order.files.iter().for_each(|f| names::clean(&f.to));
    }

    fn far(&mut self, mut now: Now) {
        // It makes only what is still missing, but tells about all of it.
        let mut parts = std::mem::take(&mut now.each).into_iter();
        let mut each = vec![1.0; self.one.files.len()];
        for i in &self.files {
            each[*i] = parts.next().unwrap_or(now.part);
        }
        now.each = each;
        self.go_on(now);
    }

    fn go_on(&mut self, now: Now) {
        self.one.state = if self.paused { State::Paused(now) } else { State::Working(now) };
    }

    /// What is still to be made. The chip gets one more chance after it may
    /// have taken the process down.
    fn rest(&mut self) -> Order {
        let all = &self.one.order;
        let there = |i: &usize| matches!(self.one.files[*i], Some(Ok(_)));
        self.files = (0..all.files.len()).filter(|i| !there(i)).collect();
        Order {
            text: all.text.clone(),
            base: all.base.clone(),
            cache: all.cache.clone(),
            room: all.room,
            chip: all.chip && self.one.deaths + 1 < DEATHS,
            files: self.files.iter().map(|i| all.files[*i].clone()).collect(),
        }
    }
}

impl List {
    fn number(&mut self) -> u64 {
        self.numbers += 1;
        self.numbers
    }

    fn item(&mut self, id: u64) -> Option<&mut Item> {
        self.all.iter_mut().find(|i| i.one.id == id)
    }

    /// The one the process makes, unless nobody wants it any more.
    fn run(&mut self, run: u64) -> Option<&mut Item> {
        self.all.iter_mut().find(|i| i.run == run && !i.one.state.over())
    }

    fn say(&self, ask: Ask) {
        if let Some((_, host)) = &self.host {
            host.say(ask);
        }
    }

    /// What a process that just began has to know.
    fn greet(&self) {
        self.say(Ask::Quiet { on: self.quiet });
        self.asks.iter().for_each(|a| self.say(Ask::Can { folder: a.0.clone() }));
    }
}

fn trouble(code: &str, message: String, fix: &str) -> Trouble {
    Trouble { code: code.into(), message, fix: fix.into() }
}

impl Exports {
    /// `program` is this program told to [`serve`](super::serve). `tell`
    /// hears of an export whenever it is further, from a thread of its own.
    pub fn new(program: Program, tell: impl Fn(&Export) + Send + Sync + 'static) -> Self {
        let list = Mutex::default();
        Self { all: Arc::new(All { program, list, tell: Box::new(tell) }) }
    }

    /// Begins as soon as those before it are over. Gives its number.
    pub fn start(&self, order: Order) -> u64 {
        let mut l = self.all.list();
        let id = l.number();
        let files = vec![None; order.files.len()];
        let (order, state) = (Arc::new(order), State::Waiting);
        let one = Export { id, order, state, files, deaths: 0 };
        l.all.push(Item { one, paused: false, run: 0, files: Vec::new() });
        self.all.next(&mut l);
        id
    }

    pub fn get(&self, id: u64) -> Option<Export> {
        self.all.list().item(id).map(|i| i.one.clone())
    }

    /// All of them, the first one first.
    pub fn all(&self) -> Vec<Export> {
        self.all.list().all.iter().map(|i| i.one.clone()).collect()
    }

    /// Whether anything is made or waits.
    pub fn busy(&self) -> bool {
        self.all.list().all.iter().any(|i| !i.one.state.over())
    }

    /// Files that are finished stay, and so do pieces of the others.
    pub fn stop(&self, id: u64) {
        let mut l = self.all.list();
        let Some(item) = l.item(id).filter(|i| !i.one.state.over()) else { return };
        item.one.state = State::Stopped;
        let run = item.run;
        if l.now == Some(run) {
            l.say(Ask::Stop { id: run });
        }
    }

    pub fn pause(&self, id: u64, on: bool) {
        let mut l = self.all.list();
        let now = l.now;
        let Some(item) = l.item(id).filter(|i| !i.one.state.over()) else { return };
        item.paused = on;
        let (run, begun) = (item.run, now.is_some() && now == Some(item.run));
        if let State::Working(now) | State::Paused(now) = &item.one.state {
            let now = now.clone();
            item.go_on(now);
        }
        if begun {
            l.say(Ask::Pause { id: run, on });
        } else {
            self.all.next(&mut l);
        }
    }

    /// Goes on with one that was stopped or failed: what is finished is not
    /// made again.
    pub fn again(&self, id: u64) {
        let mut l = self.all.list();
        let over = |i: &&mut Item| matches!(i.one.state, State::Stopped | State::Failed(_));
        let Some(item) = l.item(id).filter(over) else { return };
        for file in item.one.files.iter_mut().filter(|f| matches!(f, Some(Err(_)))) {
            *file = None;
        }
        (item.one.state, item.one.deaths, item.paused) = (State::Waiting, 0, false);
        self.all.next(&mut l);
    }

    /// One picture at a time, behind everything else on this PC. Holds for
    /// what is being made and for all that comes.
    pub fn quiet(&self, on: bool) {
        let mut l = self.all.list();
        l.quiet = on;
        l.say(Ask::Quiet { on });
    }

    /// Takes it from the list, and stops it if it is not over.
    pub fn forget(&self, id: u64) {
        self.stop(id);
        self.all.list().all.retain(|i| i.one.id != id);
    }

    /// Finds out what this PC can make, and says it to `then`. `folder` is
    /// one for all projects: the answer is kept there, and
    /// [`offered`](super::offered) reads it at once.
    pub fn can(
        &self,
        folder: &Path,
        then: impl FnOnce(Result<Vec<Offer>, Trouble>) + Send + 'static,
    ) {
        let mut l = self.all.list();
        // Before it runs, this finds nobody to hear it.
        l.say(Ask::Can { folder: folder.into() });
        l.asks.push((folder.into(), Box::new(then)));
        self.all.host(&mut l);
    }
}

#[cfg(test)]
impl Exports {
    /// Whether there is a process.
    pub fn runs(&self) -> bool {
        self.all.list().host.is_some()
    }

    /// Ends the process as a fault would.
    pub fn kill(&self) {
        self.all.list().say(Ask::Die);
    }
}

impl All {
    fn list(&self) -> MutexGuard<'_, List> {
        self.list.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The process runs from now on.
    fn host(self: &Arc<Self>, l: &mut List) {
        if l.host.is_some() {
            return;
        }
        let n = l.number();
        let own: Weak<Self> = Arc::downgrade(self);
        let host = Host::start(self.program.clone(), move |heard| {
            if let Some(own) = own.upgrade() {
                own.heard(n, heard);
            }
        });
        l.host = Some((n, host));
        l.greet();
    }

    /// Has the next one made. When there is none, the process ends.
    fn next(self: &Arc<Self>, l: &mut List) {
        if l.now.is_some() {
            return;
        }
        let waits = |i: &Item| i.one.state == State::Waiting && !i.paused;
        let Some(i) = l.all.iter().position(waits) else {
            if l.asks.is_empty() {
                l.host = None;
            }
            return;
        };
        self.host(l);
        let run = l.number();
        l.now = Some(run);
        let item = &mut l.all[i];
        item.run = run;
        let order = item.rest();
        l.say(Ask::Make { id: run, order });
    }

    /// `n`: from this process.
    fn heard(self: &Arc<Self>, n: u64, heard: Heard<Say>) {
        let mut l = self.list();
        if l.host.as_ref().is_none_or(|h| h.0 != n) {
            return;
        }
        let mut told = Vec::new();
        let mut thens: Vec<(Then, Result<Vec<Offer>, Trouble>)> = Vec::new();
        match heard {
            Heard::Begun { again: false } => {}
            Heard::Begun { again: true } => told.extend(self.died(&mut l)),
            Heard::Said(Say::Now { id, now }) => told.extend(l.run(id).map(|i| {
                i.far(now);
                i.one.clone()
            })),
            Heard::Said(Say::File { id, file, ended }) => {
                // One that was finished just before it was stopped counts.
                let item = l.all.iter_mut().find(|i| i.run == id);
                if let Some(item) = item
                    && let Some(file) = item.files.get(file)
                    && (ended.is_ok() || !item.one.state.over())
                {
                    item.one.files[*file] = Some(ended);
                    told.push(item.one.clone());
                }
            }
            Heard::Said(Say::Over { id }) => {
                l.now = None;
                l.reads.clear();
                if let Some(item) = l.run(id) {
                    let wrong = item.one.files.iter().flatten().find_map(|f| f.as_ref().err());
                    item.one.state = wrong.map_or(State::Done, |e| State::Failed(e.clone()));
                    told.push(item.one.clone());
                }
                self.next(&mut l);
            }
            Heard::Said(Say::Reads { files }) => l.reads = files,
            Heard::Said(Say::Can { folder, offers }) => {
                let (mine, others) = l.asks.drain(..).partition(|a| a.0 == folder);
                l.asks = others;
                let mine: Vec<(PathBuf, Then)> = mine;
                thens.extend(mine.into_iter().map(|a| (a.1, Ok(offers.clone()))));
                self.next(&mut l);
            }
            Heard::Lost(why) => {
                (l.host, l.now) = (None, None);
                let fix = "Start Bhippi once more, then go on with it.";
                let error = trouble("export_lost", why, fix);
                for item in l.all.iter_mut().filter(|i| !i.one.state.over()) {
                    item.fails(error.clone());
                    told.push(item.one.clone());
                }
                thens.extend(l.asks.drain(..).map(|a| (a.1, Err(error.clone()))));
            }
        }
        drop(l);
        told.iter().for_each(|one| (self.tell)(one));
        thens.into_iter().for_each(|(then, what)| then(what));
    }

    /// The process died and runs again, and knows nothing any more.
    fn died(self: &Arc<Self>, l: &mut List) -> Option<Export> {
        l.greet();
        let (now, read) = (l.now.take(), std::mem::take(&mut l.reads));
        let item = now.and_then(|run| l.run(run));
        let told = item.map(|item| {
            item.one.deaths += 1;
            if item.one.deaths < DEATHS {
                item.one.state = State::Waiting;
            } else {
                item.fails(why(&read));
            }
            item.one.clone()
        });
        if told.as_ref().is_some_and(|one| one.state.over()) {
            // What comes after it gets a process nobody has counted deaths of.
            l.host = None;
            if !l.asks.is_empty() {
                self.host(l);
            }
        }
        self.next(l);
        told
    }
}

/// It died again and again. `read`: what it read the last time.
fn why(read: &[PathBuf]) -> Trouble {
    let names: Vec<String> = read.iter().map(|p| name_of(p)).collect();
    let mut message = "The part of Bhippi that exports stopped three times in a row".to_string();
    if !names.is_empty() {
        message += &format!(", the last time while it read {}", names.join(", "));
    }
    let fix = match names.len() {
        0 => "Restarting the PC may help. What is finished is not made again.",
        1 => "That file may be damaged. Converting it to MP4 usually helps.",
        _ => "One of these files may be damaged. Converting it to MP4 usually helps.",
    };
    trouble("export_died", message + ".", fix)
}
