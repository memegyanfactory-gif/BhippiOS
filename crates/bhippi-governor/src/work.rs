//! Long work inside Bhippi: bakes, graphs, renders on the CPU. A job object
//! cannot hold the app itself, so this work holds itself: it takes a pool
//! sized by the limit, runs below other programs, and [`breathe`]s between
//! small parts. A watcher reads the PC four times a second while anything
//! runs and decides how long a breath is; with nothing running there is no
//! watcher.
//!
//! ```ignore
//! let work = bhippi_governor::begin("Bake maps");
//! let _in = work.enter();
//! for (i, row) in rows.enumerate() {
//!     bhippi_governor::breathe()?;            // waits when held or paused
//!     bhippi_governor::progress(i, rows.len());
//!     …
//! }
//! ```

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, Weak};
use std::time::{Duration, Instant};

use crate::load::{self, Load};
use crate::{JobInner, meter};

/// Shorter parts than this are not worth a breath.
const PART: Duration = Duration::from_millis(3);
const WATCH_WORK: Duration = Duration::from_millis(250);
/// Held processes alone (a game, an import) are looked at less often.
const WATCH_JOBS: Duration = Duration::from_millis(1000);

/// The user stopped the work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cancelled;

impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The user stopped this work.")
    }
}

impl std::error::Error for Cancelled {}

struct Inner {
    id: u64,
    name: String,
    started: Instant,
    /// Done, in thousandths; above 1000: not known.
    progress: AtomicU32,
    paused: AtomicBool,
    cancelled: AtomicBool,
}

/// One piece of long work; it ends when this is dropped.
pub struct Work(Arc<Inner>);

/// The work a thread belongs to, to carry it to other threads.
#[derive(Clone)]
pub struct Handle(Arc<Inner>);

/// What the app shows of one piece of work.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkView {
    pub id: u64,
    pub name: String,
    pub seconds: f32,
    /// 0 to 1, where known.
    pub progress: Option<f32>,
    pub paused: bool,
}

type Watcher = Box<dyn Fn() + Send + Sync>;

struct Governor {
    limit: AtomicU32,
    /// How much of the time workers work, as `f32` bits.
    duty: AtomicU32,
    next: AtomicU64,
    state: Mutex<State>,
    /// Told when work is resumed or stopped.
    woken: Condvar,
    changed: OnceLock<Watcher>,
}

#[derive(Default)]
struct State {
    works: Vec<Arc<Inner>>,
    jobs: Vec<Weak<JobInner>>,
    watching: bool,
    load: Option<Load>,
}

fn governor() -> &'static Governor {
    static G: OnceLock<Governor> = OnceLock::new();
    G.get_or_init(|| Governor {
        limit: AtomicU32::new(80),
        duty: AtomicU32::new(1f32.to_bits()),
        next: AtomicU64::new(1),
        state: Mutex::default(),
        woken: Condvar::new(),
        changed: OnceLock::new(),
    })
}

fn state() -> MutexGuard<'static, State> {
    governor().state.lock().unwrap_or_else(|e| e.into_inner())
}

thread_local! {
    static CURRENT: RefCell<Option<Arc<Inner>>> = const { RefCell::new(None) };
    static LAST: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Sets the limit in percent (Settings › 3D & engine).
pub fn set_limit(percent: u32) {
    governor().limit.store(percent.clamp(10, 100), Relaxed);
}

/// The limit as set.
pub fn limit() -> u32 {
    governor().limit.load(Relaxed)
}

/// The limit that holds now: lower on battery and when the PC is hot.
pub fn limit_now() -> u32 {
    let power = state().load.map(|l| l.power).unwrap_or_else(meter::power);
    load::tightened(limit(), power)
}

/// Called when work starts, ends, or is paused (from any thread).
pub fn on_change(f: impl Fn() + Send + Sync + 'static) {
    let _ = governor().changed.set(Box::new(f));
}

fn tell() {
    if let Some(f) = governor().changed.get() {
        f();
    }
}

/// Starts a piece of long work, named as the user should read it.
pub fn begin(name: impl Into<String>) -> Work {
    let inner = Arc::new(Inner {
        id: governor().next.fetch_add(1, Relaxed),
        name: name.into(),
        started: Instant::now(),
        progress: AtomicU32::new(u32::MAX),
        paused: AtomicBool::new(false),
        cancelled: AtomicBool::new(false),
    });
    let mut s = state();
    s.works.push(inner.clone());
    watch(&mut s);
    drop(s);
    tell();
    Work(inner)
}

pub(crate) fn add_job(job: &Arc<JobInner>) {
    let mut s = state();
    s.jobs.push(Arc::downgrade(job));
    watch(&mut s);
}

impl Work {
    /// Makes this thread part of the work until the guard is dropped.
    pub fn enter(&self) -> Entered {
        Handle(self.0.clone()).enter()
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let mut s = state();
        s.works.retain(|w| w.id != self.0.id);
        if s.works.is_empty() {
            governor().duty.store(1f32.to_bits(), Relaxed);
        }
        drop(s);
        tell();
    }
}

/// This thread's work, to [`Handle::enter`] it on worker threads.
pub fn current() -> Option<Handle> {
    CURRENT.with_borrow(|c| c.clone().map(Handle))
}

impl Handle {
    pub fn enter(&self) -> Entered {
        let before = CURRENT.with_borrow_mut(|c| c.replace(self.0.clone()));
        LAST.set(None);
        let priority = before.is_none().then(lower::this_thread).flatten();
        Entered { before, priority, _here: std::marker::PhantomData }
    }
}

/// While it lives, this thread works for a [`Work`].
pub struct Entered {
    before: Option<Arc<Inner>>,
    priority: Option<i32>,
    _here: std::marker::PhantomData<*const ()>,
}

impl Drop for Entered {
    fn drop(&mut self) {
        CURRENT.set(self.before.take());
        LAST.set(None);
        if let Some(p) = self.priority {
            lower::restore(p);
        }
    }
}

/// Call this between small parts of the work (a row, a node). It waits as
/// long as the limit asks, waits while paused, and says when to stop. Outside
/// any work it does nothing.
pub fn breathe() -> Result<(), Cancelled> {
    let Some(work) = CURRENT.with_borrow(Clone::clone) else { return Ok(()) };
    if work.cancelled.load(Relaxed) {
        return Err(Cancelled);
    }
    let g = governor();
    if work.paused.load(Relaxed) {
        let s = state();
        let _s = g
            .woken
            .wait_while(s, |_| work.paused.load(Relaxed) && !work.cancelled.load(Relaxed))
            .unwrap_or_else(|e| e.into_inner());
        LAST.set(None);
        return if work.cancelled.load(Relaxed) { Err(Cancelled) } else { Ok(()) };
    }
    let now = Instant::now();
    let Some(last) = LAST.get() else {
        LAST.set(Some(now));
        return Ok(());
    };
    let worked = now - last;
    if worked < PART {
        return Ok(());
    }
    let duty = f32::from_bits(g.duty.load(Relaxed));
    if duty < 0.98 {
        let rest = worked.mul_f32((1.0 - duty) / duty.max(0.01));
        std::thread::sleep(rest.min(Duration::from_millis(500)));
        LAST.set(Some(Instant::now()));
    } else {
        LAST.set(Some(now));
    }
    Ok(())
}

/// How far this thread's work is.
pub fn progress(done: usize, all: usize) {
    CURRENT.with_borrow(|c| {
        if let Some(w) = c {
            w.progress.store((done * 1000 / all.max(1)).min(1000) as u32, Relaxed);
        }
    });
}

/// Worker threads for this thread's work, or `otherwise` outside any.
pub fn threads(otherwise: usize) -> usize {
    if CURRENT.with_borrow(Option::is_none) {
        return otherwise;
    }
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    load::pool(cores, limit())
}

/// Whether `bytes` more memory stay inside the limit; the reason if not.
pub fn fits(bytes: u64) -> Result<(), String> {
    let (used, total) = meter::memory().unwrap_or_default();
    load::fits(bytes, limit(), used, total)
}

/// Whether memory is near the limit: caches should let go.
pub fn memory_short() -> bool {
    let (used, total) = meter::memory().unwrap_or_default();
    load::fits(total / 20, limit(), used, total).is_err()
}

/// The work running now, oldest first.
pub fn works() -> Vec<WorkView> {
    let view = |w: &Arc<Inner>| {
        let p = w.progress.load(Relaxed);
        WorkView {
            id: w.id,
            name: w.name.clone(),
            seconds: w.started.elapsed().as_secs_f32(),
            progress: (p <= 1000).then_some(p as f32 / 1000.0),
            paused: w.paused.load(Relaxed),
        }
    };
    state().works.iter().map(view).collect()
}

/// Whether work is slowed now to stay under the limit.
pub fn held() -> bool {
    f32::from_bits(governor().duty.load(Relaxed)) < 0.98
}

/// The last reading, while something runs.
pub fn last_load() -> Option<Load> {
    state().load
}

/// Pauses or resumes a piece of work.
pub fn pause(id: u64, paused: bool) {
    // Set under the lock, so a worker about to wait does not miss it.
    let s = state();
    if let Some(w) = s.works.iter().find(|w| w.id == id) {
        w.paused.store(paused, Relaxed);
    }
    drop(s);
    governor().woken.notify_all();
    tell();
}

/// Stops a piece of work at its next breath.
pub fn cancel(id: u64) {
    let s = state();
    if let Some(w) = s.works.iter().find(|w| w.id == id) {
        w.cancelled.store(true, Relaxed);
    }
    drop(s);
    governor().woken.notify_all();
}

/// Starts the watcher if none runs.
fn watch(s: &mut State) {
    if s.watching {
        return;
    }
    s.watching = std::thread::Builder::new().name("load-limit".into()).spawn(watcher).is_ok();
}

fn watcher() {
    let g = governor();
    let mut meter = meter::Meter::default();
    loop {
        let (jobs, working) = {
            let mut s = state();
            s.jobs.retain(|j| j.strong_count() > 0);
            if s.works.is_empty() && s.jobs.is_empty() {
                s.watching = false;
                s.load = None;
                return;
            }
            let jobs: Vec<Arc<JobInner>> = s.jobs.iter().filter_map(Weak::upgrade).collect();
            (jobs, !s.works.is_empty())
        };
        let held: u64 = jobs.iter().map(|j| j.cpu_time()).sum();
        if let Some(load) = meter.read(held) {
            let limit = load::tightened(g.limit.load(Relaxed), load.power);
            if working {
                let before = f32::from_bits(g.duty.load(Relaxed));
                let next = load::duty(before, limit, load.cpu, load.own_cpu);
                g.duty.store(next.to_bits(), Relaxed);
            }
            let room = load::room(limit, load.cpu, load.own_cpu);
            for j in &jobs {
                j.steer(room);
            }
            state().load = Some(load);
        }
        drop(jobs);
        std::thread::sleep(if working { WATCH_WORK } else { WATCH_JOBS });
    }
}

/// Runs a thread below other programs, on the efficient side of the processor.
#[cfg(windows)]
mod lower {
    use windows::Win32::System::Threading::{
        GetCurrentThread, GetThreadPriority, SetThreadInformation, SetThreadPriority,
        THREAD_POWER_THROTTLING_CURRENT_VERSION, THREAD_POWER_THROTTLING_EXECUTION_SPEED,
        THREAD_POWER_THROTTLING_STATE, THREAD_PRIORITY, THREAD_PRIORITY_BELOW_NORMAL,
        ThreadPowerThrottling,
    };

    fn efficient(on: bool) {
        let s = THREAD_POWER_THROTTLING_STATE {
            Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: if on { THREAD_POWER_THROTTLING_EXECUTION_SPEED } else { 0 },
            StateMask: if on { THREAD_POWER_THROTTLING_EXECUTION_SPEED } else { 0 },
        };
        // SAFETY: this thread's own handle and a struct of the given size.
        unsafe {
            let _ = SetThreadInformation(
                GetCurrentThread(),
                ThreadPowerThrottling,
                std::ptr::from_ref(&s).cast(),
                std::mem::size_of_val(&s) as u32,
            );
        }
    }

    pub fn this_thread() -> Option<i32> {
        // SAFETY: this thread's own handle.
        unsafe {
            let before = GetThreadPriority(GetCurrentThread());
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL).ok()?;
            efficient(true);
            Some(before)
        }
    }

    pub fn restore(priority: i32) {
        efficient(false);
        // SAFETY: this thread's own handle.
        unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY(priority));
        }
    }
}

#[cfg(not(windows))]
mod lower {
    pub fn this_thread() -> Option<i32> {
        None
    }
    pub fn restore(_priority: i32) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outside_any_work_nothing_waits() {
        assert_eq!(breathe(), Ok(()));
        progress(1, 2);
        assert_eq!(threads(3), 3);
        assert!(current().is_none());
    }

    #[test]
    fn work_is_seen_paused_resumed_and_stopped() {
        let work = begin("A test");
        let id = work.0.id;
        let mine = || works().into_iter().find(|w| w.id == id).expect("listed");
        assert_eq!((mine().progress, mine().paused), (None, false));
        pause(id, true);
        let count = Arc::new(AtomicU32::new(0));
        std::thread::scope(|s| {
            let handle = Handle(work.0.clone());
            let c = count.clone();
            let worker = s.spawn(move || {
                let _in = handle.enter();
                assert!(threads(0) >= 1);
                for i in 0.. {
                    breathe()?;
                    progress(i.min(50), 100);
                    c.fetch_add(1, Relaxed);
                }
                Ok(())
            });
            std::thread::sleep(Duration::from_millis(60));
            assert_eq!(count.load(Relaxed), 0, "paused before it began");
            pause(id, false);
            while count.load(Relaxed) < 60 {
                std::thread::yield_now();
            }
            assert_eq!(mine().progress, Some(0.5));
            cancel(id);
            assert_eq!(worker.join().unwrap(), Err(Cancelled));
        });
        drop(work);
        assert!(works().iter().all(|w| w.id != id));
    }

    /// C32, measured: work on every core stays at the limit. Busy for some
    /// seconds, so run on its own:
    /// `cargo test -p bhippi-governor --release -- --ignored --nocapture`.
    #[test]
    #[ignore = "keeps the processor busy for six seconds"]
    fn work_on_every_core_stays_at_the_limit() {
        set_limit(40);
        let work = begin("Every core");
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let stop = Arc::new(AtomicBool::new(false));
        let readings = std::thread::scope(|s| {
            for _ in 0..cores {
                let (h, stop) = (Handle(work.0.clone()), stop.clone());
                s.spawn(move || {
                    let _in = h.enter();
                    let mut x = 1u64;
                    while !stop.load(Relaxed) {
                        for _ in 0..200_000 {
                            x = std::hint::black_box(x.wrapping_mul(6364136223846793005) + 1);
                        }
                        breathe().unwrap();
                    }
                });
            }
            let mut m = meter::Meter::default();
            let mut readings = Vec::new();
            for _ in 0..7 {
                if let Some(l) = m.read(0) {
                    readings.push((l.cpu, l.own_cpu));
                }
                std::thread::sleep(Duration::from_secs(1));
            }
            stop.store(true, Relaxed);
            readings
        });
        println!("{cores} threads at a limit of 40 %, (all, ours) each second: {readings:.1?}");
        let late = &readings[2..];
        let mean = late.iter().map(|r| r.0).sum::<f32>() / late.len() as f32;
        assert!(held(), "it had to be held");
        assert!(mean <= 45.0, "{mean}");
        set_limit(80);
    }
}
