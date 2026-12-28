//! One picture done by several threads, each its own rows of it.
//!
//! Several threads with a picture each are in each other's way where memory
//! is slow: together they need more than fits close to the processor. The
//! rows of one picture do fit. So an export draws one picture with all of its
//! threads, and the next one after it.
//!
//! Those who draw for a player do have a picture each: then all goes on while
//! one of them waits. A few helpers make a single one be there sooner.
//!
//! Only a thread that has a [`Team`] gets help. For all others everything
//! goes as it is written: from the first row to the last, by themselves.

use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// More threads than this are no use for one picture.
const MOST: usize = 32;
/// Less than so many bytes are done sooner than anybody has woken up.
const LITTLE: usize = 96 << 10;
/// So long a helper looks for more to do before it goes to sleep: waking up
/// takes about as long.
const LOOK: Duration = Duration::from_micros(60);

thread_local! {
    static MINE: RefCell<Option<Arc<Shared>>> = const { RefCell::new(None) };
}

/// Helpers for the thread that made it, for as long as it keeps it.
pub struct Team {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl Team {
    pub fn new(helpers: usize) -> Self {
        let helpers = helpers.min(MOST - 1);
        let shared = Arc::new(Shared::default());
        let start = |i: usize| {
            let shared = shared.clone();
            let name = "video helper".to_string();
            std::thread::Builder::new().name(name).spawn(move || shared.help(i)).ok()
        };
        let threads: Vec<_> = (1..=helpers).map_while(start).collect();
        let mine = (!threads.is_empty()).then(|| shared.clone());
        shared.state().threads = threads.len() + 1;
        MINE.set(mine);
        Self { shared, threads }
    }
}

impl Drop for Team {
    fn drop(&mut self) {
        MINE.set(None);
        self.shared.state().end = true;
        self.shared.bell.notify_all();
        self.threads.drain(..).for_each(|t| drop(t.join()));
    }
}

/// Something with many parts, each of them done once by anybody.
type Work<'a> = dyn Fn(usize) + Sync + 'a;

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    /// There is something to do, or it is over.
    bell: Condvar,
    /// The last helper is through.
    done: Condvar,
    /// The same as in the state, to be looked at without waiting.
    round: AtomicU64,
    /// Which parts somebody has begun.
    begun: [AtomicBool; MOST],
}

#[derive(Default)]
struct State {
    threads: usize,
    /// Counted up for each thing to do.
    round: u64,
    work: Option<(&'static Work<'static>, usize)>,
    /// So many helpers are at it.
    inside: usize,
    fell: bool,
    end: bool,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Does all parts together with the helpers.
    fn run(&self, parts: usize, work: &Work<'_>) {
        // SAFETY: only its lifetime is another one. A helper gets it while
        // it is in the state and counts as inside then; `Through` takes it
        // out and waits until nobody is inside, whatever happens here.
        let known = unsafe { std::mem::transmute::<&Work<'_>, &'static Work<'static>>(work) };
        self.begun.iter().for_each(|b| b.store(false, Ordering::Relaxed));
        let mut s = self.state();
        s.work = Some((known, parts));
        s.round += 1;
        self.round.store(s.round, Ordering::Release);
        drop(s);
        self.bell.notify_all();
        let through = Through(self);
        self.take(0, parts, work);
        drop(through);
        let fell = std::mem::take(&mut self.state().fell);
        assert!(!fell, "a helper fell over");
    }

    /// Each thread begins with the part it had the last time: its rows are
    /// still close to it. After it the ones nobody has begun.
    fn take(&self, me: usize, parts: usize, work: &Work<'_>) {
        for i in (0..parts).map(|i| (me + i) % parts) {
            if !self.begun[i].swap(true, Ordering::AcqRel) {
                work(i);
            }
        }
    }

    fn help(&self, me: usize) {
        let mut last = 0;
        loop {
            let until = Instant::now() + LOOK;
            while self.round.load(Ordering::Acquire) == last && Instant::now() < until {
                (0..32).for_each(|_| std::hint::spin_loop());
            }
            let mut s = self.state();
            let (work, parts) = loop {
                if s.end {
                    return;
                }
                if s.round != last {
                    last = s.round;
                    if let Some(work) = s.work {
                        s.inside += 1;
                        break work;
                    }
                }
                s = self.bell.wait(s).unwrap_or_else(PoisonError::into_inner);
            };
            drop(s);
            let fell = catch_unwind(AssertUnwindSafe(|| self.take(me, parts, work))).is_err();
            let mut s = self.state();
            s.inside -= 1;
            s.fell |= fell;
            if s.inside == 0 {
                self.done.notify_all();
            }
        }
    }
}

/// Waits until nobody is inside any more.
struct Through<'a>(&'a Shared);

impl Drop for Through<'_> {
    fn drop(&mut self) {
        let mut s = self.0.state();
        s.work = None;
        while s.inside > 0 {
            s = self.0.done.wait(s).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// So many of these rows each thread gets: all of them when there is no team,
/// or when it is too little to share. `bytes` is all of it.
pub fn share(rows: usize, bytes: usize) -> usize {
    let threads = MINE.with(|m| {
        // Lent: this is a part of something that is shared already.
        m.try_borrow_mut().ok().and_then(|m| m.as_ref().map(|t| t.state().threads))
    });
    match threads {
        Some(n) if bytes >= LITTLE && rows > 1 => rows.div_ceil(n),
        _ => rows.max(1),
    }
}

/// Does something with each of these, at most as many as the team has
/// threads.
pub fn each<T: Send>(all: impl Iterator<Item = T>, work: impl Fn(T) + Sync) {
    let all: Vec<Mutex<Option<T>>> = all.map(|one| Mutex::new(Some(one))).collect();
    let one = |i: usize| {
        let one = all[i].lock().unwrap_or_else(PoisonError::into_inner).take();
        one.into_iter().for_each(&work);
    };
    MINE.with(|m| match m.try_borrow_mut() {
        Ok(m) if m.is_some() && (2..=MOST).contains(&all.len()) => {
            m.iter().for_each(|team| team.run(all.len(), &one));
        }
        _ => (0..all.len()).for_each(one),
    });
}

/// Does something with all rows of a picture, `long` values each: `work` gets
/// some of them, and the number of the first.
pub fn rows<T: Send>(all: &mut [T], long: usize, work: impl Fn(usize, &mut [T]) + Sync) {
    let many = all.len() / long.max(1);
    let share = share(many, size_of_val(all));
    if share >= many {
        return work(0, all);
    }
    each(all.chunks_mut(share * long).enumerate(), |(i, some)| work(i * share, some));
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::thread::{ThreadId, current};

    use super::*;

    /// Counts rows of a picture, and says which threads did it.
    fn counted(rows: usize, long: usize) -> HashSet<ThreadId> {
        let mut all = vec![0u32; rows * long];
        let who = Mutex::new(HashSet::new());
        super::rows(&mut all, long, |first, some| {
            who.lock().unwrap().insert(current().id());
            for (row, y) in some.chunks_exact_mut(long).zip(first..) {
                row.iter_mut().for_each(|v| *v += y as u32 + 1);
            }
            std::thread::sleep(Duration::from_millis(1));
        });
        for (y, row) in all.chunks_exact(long).enumerate() {
            assert!(row.iter().all(|v| *v == y as u32 + 1), "row {y} once, and by its number");
        }
        who.into_inner().unwrap()
    }

    #[test]
    fn every_row_is_done_once() {
        let alone = HashSet::from([current().id()]);
        assert_eq!(counted(300, 400), alone);
        let team = Team::new(3);
        for rows in [1, 2, 3, 4, 5, 299, 300, 301] {
            let who = counted(rows, 40_000);
            assert!(who.len() <= rows.min(4));
        }
        let mut most = 0;
        for _ in 0..50 {
            most = most.max(counted(300, 400).len());
        }
        assert!(most > 1, "somebody helps");
        assert_eq!(counted(10, 10), alone, "that is too little");
        drop(team);
        assert_eq!(counted(300, 400), alone);
        // A team of one is none.
        let _team = Team::new(0);
        assert_eq!(counted(300, 400), alone);
    }

    #[test]
    fn a_part_may_have_parts_itself() {
        let _team = Team::new(3);
        let mut all = vec![0u8; 1 << 20];
        rows(&mut all, 1 << 10, |_, some| {
            rows(some, 1 << 10, |_, some| some.iter_mut().for_each(|v| *v += 1));
        });
        assert!(all.iter().all(|v| *v == 1));
    }

    #[test]
    fn whoever_falls_over_is_noticed_and_the_team_goes_on() {
        let _team = Team::new(3);
        for bad in 0..4 {
            let mut all = vec![0u8; 1 << 20];
            let end = catch_unwind(AssertUnwindSafe(|| {
                rows(&mut all, 1 << 10, |first, _| {
                    assert!(first != bad * 256, "on purpose");
                });
            }));
            assert!(end.is_err());
            counted(300, 400);
        }
    }
}
