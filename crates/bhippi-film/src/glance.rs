//! What a video looks and sounds like, for somebody who cannot sit and watch
//! it: an agent. Moments of it come as pictures, a part of its sound as a
//! file, and what is in a film as a list of its shots ([`study`]).
//!
//! Both are made by a process of its own behind everything else that runs, so
//! that whoever edits meanwhile notices nothing of it. A film that takes this
//! process down is left out from then on, and that is said.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak, mpsc};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::host::{Heard, Host, Program, Word};
use crate::picture::Small;
use crate::play::save::write;
use crate::reader::Facts;
use crate::sound::RATE;
use crate::study::Study;
use crate::talk::{Trouble, line};

mod make;
#[cfg(test)]
mod tests;

/// With nothing to do for so long the process ends.
const REST: Duration = Duration::from_secs(90);
/// Files of looks begin with this.
const NAME: &str = "bhippi-look";

/// A video as it is when somebody asks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Of {
    /// What its file says. The paths in it begin at `base`.
    pub text: String,
    pub base: PathBuf,
    /// Where the copies of its films are kept.
    pub copies: PathBuf,
}

/// One moment of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Shot {
    /// Counted in pictures of the video.
    pub at: f64,
    pub size: [u32; 2],
    /// Blue, green, red and 255 of every pixel, row by row.
    pub bgra: Vec<u8>,
    /// Why something is missing in it.
    pub lost: Option<String>,
}

impl Shot {
    /// Keeps it as a picture in a file, and says how that is called: one that
    /// is there already is left alone.
    pub fn keep(self, to: &Path) -> Result<PathBuf, Trouble> {
        let small = Small { size: self.size, bgra: self.bgra, clear: false };
        Ok(write(small, to)?)
    }
}

/// To the process.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "snake_case")]
enum Ask {
    /// These moments, one behind the other in one file. The files `without`
    /// are not read themselves, only their copies. `alone`: one file at a
    /// time, however long that takes.
    Look {
        id: u64,
        of: Of,
        at: Vec<f64>,
        size: [u32; 2],
        to: PathBuf,
        without: Vec<PathBuf>,
        alone: bool,
    },
    /// So many samples from this one on, as a WAV file.
    Hear { id: u64, of: Of, from: i64, length: u64, to: PathBuf, without: Vec<PathBuf> },
    /// What is in these files, each from this second on, for so many
    /// milliseconds in all.
    Study { id: u64, files: Vec<(PathBuf, f64)>, copies: PathBuf, time: u64, alone: bool },
    /// Nobody waits for this any more.
    Leave { id: u64 },
}

impl Word for Ask {
    fn line(self) -> String {
        line(&self)
    }
}

/// From the process.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "say", rename_all = "snake_case")]
enum Say {
    /// These are being read now. One of them may be why it dies.
    Reads {
        files: Vec<PathBuf>,
    },
    /// All of it is in its file. What is missing, for each picture, or in the
    /// sound.
    Done {
        id: u64,
        lost: Vec<Option<String>>,
    },
    /// Nothing for those there was no time for.
    Studied {
        id: u64,
        all: Vec<Option<Studied>>,
    },
    Failed {
        id: u64,
        why: Trouble,
    },
}

/// What was found in a file, or why nothing was.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Studied {
    /// Its shots, and whether something new begins right where it was gone on
    /// with.
    Shots(Box<Study>, bool),
    Not(Trouble),
}

/// Looks and listens. Whoever asks waits for the answer.
pub struct Glances {
    all: Arc<All>,
}

struct All {
    program: Program,
    now: Mutex<Now>,
}

#[derive(Default)]
struct Now {
    /// The process, and which one it is.
    host: Option<(u64, Host<Ask>)>,
    /// For processes and for what is asked.
    numbers: u64,
    waits: HashMap<u64, Wait>,
    /// What it reads.
    reads: Vec<PathBuf>,
    /// It died while it read several, and nobody knows which one did it.
    alone: bool,
    /// These took it down, each as it was then.
    bad: Vec<(PathBuf, Stamp)>,
    /// When it had something to do last.
    last: Option<Instant>,
}

type Stamp = Option<(u64, std::time::SystemTime)>;
type Answer = Result<Told, Trouble>;

enum Told {
    Lost(Vec<Option<String>>),
    Studied(Vec<Option<Studied>>),
}

struct Wait {
    ask: Ask,
    tell: mpsc::Sender<Answer>,
}

fn trouble(code: &str, message: impl Into<String>, fix: &str) -> Trouble {
    Trouble { code: code.into(), message: message.into(), fix: fix.into() }
}

fn stamp(path: &Path) -> Stamp {
    let about = path.metadata().ok()?;
    Some((about.len(), about.modified().ok()?))
}

impl Glances {
    /// `program` is this program told to [`serve`].
    pub fn new(program: Program) -> Self {
        Self { all: Arc::new(All { program, now: Mutex::default() }) }
    }

    /// These moments of a video at this size, as soon as they are there.
    pub fn look(
        &self,
        of: &Of,
        at: &[f64],
        size: [u32; 2],
        within: Duration,
    ) -> Result<Vec<Shot>, Trouble> {
        if at.is_empty() {
            return Ok(Vec::new());
        }
        let to = Gone::new("raw");
        let ask = |id, without| {
            let (of, at, to) = (of.clone(), at.to_vec(), to.0.clone());
            Ask::Look { id, of, at, size, to, without, alone: false }
        };
        let lost = self.all.ask(ask, within)?.lost();
        let all = fs::read(&to.0).unwrap_or_default();
        let one = size[0] as usize * size[1] as usize * 4;
        if all.len() != one * at.len() || lost.len() != at.len() {
            let why = "The pictures did not arrive.";
            return Err(trouble("no_pictures", why, "Ask once more, or for fewer of them."));
        }
        let shots = all.chunks_exact(one.max(1)).zip(at).zip(lost);
        Ok(shots.map(|((p, at), lost)| Shot { at: *at, size, bgra: p.to_vec(), lost }).collect())
    }

    /// What is heard between these seconds, as a WAV file. Gives why
    /// something is missing in it.
    pub fn hear(
        &self,
        of: &Of,
        [from, end]: [f64; 2],
        to: &Path,
        within: Duration,
    ) -> Result<Option<String>, Trouble> {
        let sample = |s: f64| (s * f64::from(RATE)).round() as i64;
        let (from, end) = (sample(from), sample(end));
        let length = u64::try_from(end - from).unwrap_or(0);
        let ask = |id, without| {
            let (of, to) = (of.clone(), to.to_path_buf());
            Ask::Hear { id, of, from, length, to, without }
        };
        let lost = self.all.ask(ask, within)?.lost();
        Ok(lost.into_iter().flatten().next())
    }

    /// What is in these files, each from this second on: as far as it gets in
    /// `time`. There is nothing for those it did not come to.
    pub fn study(
        &self,
        files: &[(PathBuf, f64)],
        copies: &Path,
        time: Duration,
    ) -> Result<Vec<Option<Studied>>, Trouble> {
        if files.is_empty() {
            return Ok(Vec::new());
        }
        let ask = |id, without: Vec<PathBuf>| {
            let files = files.iter().filter(|f| !without.contains(&f.0)).cloned().collect();
            let time = time.as_millis() as u64;
            Ask::Study { id, files, copies: copies.into(), time, alone: false }
        };
        // Whoever takes it down is left out of the answer as well.
        let within = time * 2 + Duration::from_secs(10);
        let all = match self.all.ask(ask, within)? {
            Told::Studied(all) => all,
            Told::Lost(_) => Vec::new(),
        };
        let bad = self.all.now().without();
        let mut all = all.into_iter();
        let one = |f: &(PathBuf, f64)| {
            if !bad.contains(&f.0) {
                return all.next().flatten();
            }
            let why = "This film takes its reader down.";
            let fix = "Save it anew with the program it comes from, or use another one.";
            Some(Studied::Not(trouble("broken_file", why, fix)))
        };
        Ok(files.iter().map(one).collect())
    }

    /// What kind of file this is, how large and how long.
    pub fn facts(&self, path: &Path, copies: &Path) -> Result<Facts, Trouble> {
        // From beyond its end there is nothing but this to say.
        let all = self.study(&[(path.into(), f64::MAX)], copies, Duration::from_secs(10))?;
        match all.into_iter().next().flatten() {
            Some(Studied::Shots(study, _)) => Ok(study.facts),
            Some(Studied::Not(why)) => Err(why),
            None => Err(trouble("slow", "The file could not be opened in time.", "Ask again.")),
        }
    }

    /// Whether the process runs.
    pub fn runs(&self) -> bool {
        self.all.now().host.is_some()
    }
}

impl Told {
    fn lost(self) -> Vec<Option<String>> {
        match self {
            Self::Lost(all) => all,
            Self::Studied(_) => Vec::new(),
        }
    }
}

impl All {
    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn ask(self: &Arc<Self>, ask: impl Fn(u64, Vec<PathBuf>) -> Ask, within: Duration) -> Answer {
        let (tell, answer) = mpsc::channel();
        let mut now = self.now();
        let id = now.number();
        // One that was put right since may be read again.
        now.bad.retain(|(path, was)| stamp(path) == *was);
        let ask = ask(id, now.without());
        now.waits.insert(id, Wait { ask: ask.clone(), tell });
        now.last = Some(Instant::now());
        self.host(&mut now);
        now.say(ask);
        drop(now);
        let answer = answer.recv_timeout(within).unwrap_or_else(|_| {
            let mut now = self.now();
            now.waits.remove(&id);
            now.say(Ask::Leave { id });
            let secs = within.as_secs();
            let why = format!("It takes longer than {secs} seconds.");
            let fix = "Films that were just added are still being copied, which makes them quick. \
                       Ask again in a moment, or for less at once.";
            Err(trouble("slow", why, fix))
        });
        self.now().last = Some(Instant::now());
        answer
    }

    /// The process runs from now on, until nobody has asked for a while.
    fn host(self: &Arc<Self>, now: &mut Now) {
        if now.host.is_some() {
            return;
        }
        let n = now.number();
        let own = Arc::downgrade(self);
        let to = own.clone();
        let host = Host::start(self.program.clone(), move |heard| {
            if let Some(own) = own.upgrade() {
                own.heard(n, heard);
            }
        });
        now.host = Some((n, host));
        let watch = std::thread::Builder::new().name("looks rest".into());
        // Without it the process stays a little longer.
        let _ = watch.spawn(move || rest(&to, n));
    }

    fn heard(self: &Arc<Self>, n: u64, heard: Heard<Say>) {
        let mut now = self.now();
        if now.host.as_ref().is_none_or(|h| h.0 != n) {
            return;
        }
        match heard {
            Heard::Begun { again: false } => {}
            Heard::Begun { again: true } => now.anew(),
            Heard::Said(Say::Reads { files }) => now.reads = files,
            Heard::Said(Say::Done { id, lost }) => now.over(id, Ok(Told::Lost(lost))),
            Heard::Said(Say::Studied { id, all }) => now.over(id, Ok(Told::Studied(all))),
            Heard::Said(Say::Failed { id, why }) => now.over(id, Err(why)),
            Heard::Lost(why) => {
                now.blame();
                let host = now.host.take();
                let fix = "Ask once more: a file that takes the reader down is left out then.";
                for (_, w) in now.waits.drain() {
                    let _ = w.tell.send(Err(trouble("no_process", why.clone(), fix)));
                }
                drop(now);
                // This is a thread of its own, and it ends with this.
                drop(host);
            }
        }
    }
}

impl Now {
    fn number(&mut self) -> u64 {
        self.numbers += 1;
        self.numbers
    }

    fn say(&self, ask: Ask) {
        if let Some((_, host)) = &self.host {
            host.say(ask);
        }
    }

    fn without(&self) -> Vec<PathBuf> {
        self.bad.iter().map(|b| b.0.clone()).collect()
    }

    fn over(&mut self, id: u64, answer: Answer) {
        self.last = Some(Instant::now());
        if let Some(w) = self.waits.remove(&id) {
            let _ = w.tell.send(answer);
        }
        self.alone &= !self.waits.is_empty();
    }

    /// It died: what it read then is why. Of several nobody can say which one
    /// it was, so it reads one at a time from then on.
    fn blame(&mut self) {
        let reads = std::mem::take(&mut self.reads);
        if reads.len() > 1 && !self.alone {
            self.alone = true;
            return;
        }
        for path in reads {
            if !self.bad.iter().any(|b| b.0 == path) {
                let stamp = stamp(&path);
                self.bad.push((path, stamp));
            }
        }
    }

    /// It was started again. What somebody waits for is asked once more,
    /// without the files that took it down.
    fn anew(&mut self) {
        self.blame();
        let (bad, one) = (self.without(), self.alone);
        for w in self.waits.values_mut() {
            match &mut w.ask {
                Ask::Look { without, alone, .. } => {
                    without.clone_from(&bad);
                    *alone = one;
                }
                Ask::Hear { without, .. } => without.clone_from(&bad),
                Ask::Study { files, alone, .. } => {
                    files.retain(|f| !bad.contains(&f.0));
                    *alone = one;
                }
                Ask::Leave { .. } => {}
            }
        }
        let mut again: Vec<_> = self.waits.iter().map(|(id, w)| (*id, w.ask.clone())).collect();
        again.sort_unstable_by_key(|a| a.0);
        again.into_iter().for_each(|a| self.say(a.1));
    }
}

/// Ends the process once nobody has asked for anything in a while.
fn rest(all: &Weak<All>, n: u64) {
    loop {
        std::thread::sleep(REST / 3);
        let Some(all) = all.upgrade() else { return };
        let mut now = all.now();
        if now.host.as_ref().is_none_or(|h| h.0 != n) {
            return;
        }
        if now.waits.is_empty() && now.last.is_none_or(|l| l.elapsed() >= REST) {
            let host = now.host.take();
            drop(now);
            drop(host);
            return;
        }
    }
}

/// A file that is only there for a moment.
struct Gone(PathBuf);

impl Gone {
    fn new(ending: &str) -> Self {
        let folder = std::env::temp_dir();
        let n = crate::glance::make::number();
        Self(folder.join(format!("{NAME}-{}-{n}.{ending}", std::process::id())))
    }
}

impl Drop for Gone {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Looks and listens for whoever asks, line by line, until there is nothing
/// more to read.
pub fn serve(input: impl BufRead, output: impl Write + Send + 'static) {
    make::serve(input, output);
}

/// What a file is written with.
fn written(to: &Path) -> std::io::Result<BufWriter<File>> {
    Ok(BufWriter::with_capacity(1 << 20, File::create(to)?))
}
