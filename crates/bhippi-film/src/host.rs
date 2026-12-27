//! Another process of this program, spoken to line by line: one for playing,
//! one for making copies. A film that kills its reader kills that process and
//! nothing else. It is started again, and whoever started it says once more
//! what it needs to know.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;

/// So often after another it is started again.
const DEATHS: u32 = 4;
/// Once it lived for so long, earlier deaths are forgotten.
const WELL: Duration = Duration::from_secs(60);
/// So long it has to end by itself.
const LEAVE: Duration = Duration::from_millis(1_200);

/// What is started, and how.
#[derive(Debug, Clone)]
pub struct Program {
    pub exe: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    /// The part of the computer it may use, in percent. None: all of it.
    pub limit: Option<u32>,
    /// Behind everything else that runs here.
    pub quiet: bool,
}

/// What comes back.
#[derive(Debug)]
pub enum Heard<S> {
    /// It runs. `again`: it died before, and knows nothing any more.
    Begun {
        again: bool,
    },
    Said(S),
    /// It cannot be started, or dies again and again. Nothing more comes.
    Lost(String),
}

/// Something that is said to it.
pub trait Word: Send + 'static {
    /// Whether this makes the one before it worthless, so that only this one
    /// is said when both wait.
    fn replaces(&self, _before: &Self) -> bool {
        false
    }

    /// One line with its end, or nothing. Asked for once, in the order in
    /// which they are said, by the thread that writes them.
    fn line(self) -> String;
}

/// The process. It ends with this.
pub struct Host<A> {
    words: mpsc::Sender<A>,
    over: Arc<AtomicBool>,
    pipe: Pipe,
}

/// Where words go in, while it runs.
type Pipe = Arc<Mutex<Option<ChildStdin>>>;

fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<A: Word> Host<A> {
    /// Starts it. Does not wait for it: `hear` is told, by a thread of its
    /// own, when it runs.
    pub fn start<S: DeserializeOwned>(
        program: Program,
        hear: impl FnMut(Heard<S>) + Send + 'static,
    ) -> Self {
        let (words, next) = mpsc::channel::<A>();
        let (runs, first) = mpsc::channel();
        let (over, pipe) = (Arc::new(AtomicBool::new(false)), Pipe::default());
        let to = pipe.clone();
        let named = |name: &str| std::thread::Builder::new().name(name.into());
        // No thread to be had is no reason to fall over: nothing is heard.
        let _ = named("host words").spawn(move || {
            // What is said before it runs waits for it.
            if first.recv().is_ok() {
                write(&next, &to);
            }
        });
        let (to, end) = (pipe.clone(), over.clone());
        let _ = named("host").spawn(move || keep(&program, &to, &runs, &end, hear));
        Self { words, over, pipe }
    }

    /// Never waits.
    pub fn say(&self, word: A) {
        let _ = self.words.send(word);
    }
}

impl<A> Drop for Host<A> {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Release);
        // Nothing more to read tells it to end.
        if let Ok(mut pipe) = self.pipe.try_lock() {
            pipe.take();
        }
    }
}

/// Writes what is said, and leaves out what nobody needs to hear any more.
fn write<A: Word>(next: &mpsc::Receiver<A>, to: &Pipe) {
    while let Ok(first) = next.recv() {
        let mut all = vec![first];
        while let Ok(word) = next.try_recv() {
            if all.last().is_some_and(|before| word.replaces(before)) {
                all.pop();
            }
            all.push(word);
        }
        let text: String = all.into_iter().map(A::line).collect();
        // What it does not hear while it is down is said again by its owner.
        if let Some(pipe) = &mut *locked(to) {
            let _ = pipe.write_all(text.as_bytes()).and_then(|()| pipe.flush());
        }
    }
    locked(to).take();
}

/// Starts it as often as it takes and passes on what it says.
fn keep<S: DeserializeOwned>(
    program: &Program,
    pipe: &Pipe,
    runs: &mpsc::Sender<()>,
    over: &AtomicBool,
    mut hear: impl FnMut(Heard<S>),
) {
    let mut deaths = 0;
    let mut again = false;
    while !over.load(Ordering::Acquire) {
        let (mut child, _job) = match start(program) {
            Ok(c) => c,
            Err(e) => return hear(Heard::Lost(format!("It cannot be started: {e}."))),
        };
        let begun = Instant::now();
        *locked(pipe) = child.stdin.take();
        if over.load(Ordering::Acquire) {
            locked(pipe).take();
        }
        hear(Heard::Begun { again });
        let _ = runs.send(());
        for text in child.stdout.take().map(BufReader::new).into_iter().flat_map(BufRead::lines) {
            let Ok(text) = text else { break };
            // Libraries write there too: what is no word of ours is left out.
            if let Ok(said) = serde_json::from_str(&text) {
                hear(Heard::Said(said));
            }
        }
        locked(pipe).take();
        let code = end(&mut child, over.load(Ordering::Acquire));
        if over.load(Ordering::Acquire) {
            return;
        }
        deaths = if begun.elapsed() > WELL { 1 } else { deaths + 1 };
        again = true;
        if deaths >= DEATHS {
            let code = code.map_or(String::new(), |c| format!(" (code {c:#x})"));
            return hear(Heard::Lost(format!("It stopped {deaths} times in a row{code}.")));
        }
    }
}

fn start(program: &Program) -> std::io::Result<(Child, Option<bhippi_governor::Job>)> {
    let mut run = Command::new(&program.exe);
    run.args(&program.args)
        .envs(program.env.iter().cloned())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        run.creation_flags(CREATE_NO_WINDOW);
    }
    let child = run.spawn()?;
    let job = program.limit.and_then(|percent| {
        let limits = bhippi_governor::Limits::new(percent);
        let (memory, rate) = (limits.memory(), limits.cpu_rate());
        if program.quiet {
            bhippi_governor::Job::hold(child.id(), memory, Some(rate))
        } else {
            bhippi_governor::Job::hold_front(child.id(), memory, Some(rate))
        }
    });
    Ok((child, job))
}

/// Waits until it is gone, and helps when it takes too long.
fn end(child: &mut Child, asked: bool) -> Option<i32> {
    let begun = Instant::now();
    while asked && begun.elapsed() < LEAVE {
        if let Ok(Some(status)) = child.try_wait() {
            return status.code();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    if asked || !matches!(child.try_wait(), Ok(Some(_))) {
        // It closed its mouth but lives: of no use to anybody.
        std::thread::sleep(Duration::from_millis(50));
        let _ = child.kill();
    }
    child.wait().ok().and_then(|s| s.code())
}

/// A film with this name takes the process down that opens it.
#[cfg(test)]
pub(crate) fn deadly(path: &std::path::Path) {
    if path.file_name().is_some_and(|n| n == "deadly.mp4") {
        std::process::abort();
    }
}

#[cfg(test)]
mod tests;
