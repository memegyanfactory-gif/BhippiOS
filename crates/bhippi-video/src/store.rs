//! A video on disk. `trailer.video.json` holds it as it is now, for people,
//! agents and git to read; `trailer.history.jsonl` beside it holds every step
//! and who made it, one line each.
//!
//! - The history is written first, so whatever happens in between, nothing
//!   that was done is lost.
//! - Writing takes three parts, so nobody waits for the disk: [`Store::job`]
//!   says what there is to write, [`Job::run`] writes it on another thread,
//!   [`Store::done`] takes note.
//! - Somebody may change the file as text, while it is open here or not. What
//!   they changed becomes a step. A text with a mistake in it changes
//!   nothing: the last good version stays, and the text is kept beside it.
//! - A text with a mistake that is typed here waits in the history until it
//!   is right.
//! - A file with nothing in it, as a power cut may leave one, counts as not
//!   there: it is written again from the history.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::fs;
use std::io::{self, Read as _, Seek as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crate::doc::{Id, Place, Video};
use crate::file::{self, LookInto};
use crate::history::{History, Moved, Step, StepId, Who, hash};
use crate::json::{self, Json, Node, Wrong, quote};
use crate::merge::Shift;
use crate::names;
use crate::patch::Patch;
use crate::time::Rate;

const FORMAT: &str = "bhippi.video.history/1";
/// From here on the oldest steps of a history go, until half of this is left.
const MOST: u64 = 48 * 1024 * 1024;

/// What was found when the file was looked at.
#[derive(Debug, Clone, PartialEq)]
pub enum Look {
    /// Nothing new.
    Same,
    /// A video without a history; it begins now.
    New,
    /// Bhippi was stopped before it could write the file: so many steps came
    /// back from the history.
    Recovered(usize),
    /// Somebody changed the text. That is a step now.
    Changed(Moved),
    /// The text has a mistake; the last good version stays.
    Broken(Wrong),
    /// What was changed does not fit what was done here since.
    Refused(String),
    /// The file is not there any more.
    Gone,
}

/// The disk does not do what it should: what it said.
#[derive(Debug, Clone, PartialEq)]
pub struct Trouble(pub String);

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Trouble {}

/// A text on the disk that cannot be used, and why. It was made from the
/// video as it was after a step.
#[derive(Debug, Clone)]
pub struct Unread {
    pub text: Arc<str>,
    pub from: StepId,
    pub why: Wrong,
}

/// What somebody types here while it has a mistake: it is not lost when the
/// video is closed.
#[derive(Debug, Clone)]
pub struct Draft {
    /// It was typed from the video as it was after this step.
    pub from: StepId,
    pub text: Arc<str>,
}

/// Enough of a file to see that somebody has written it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    time: Option<SystemTime>,
    len: u64,
}

impl Stamp {
    fn of(path: &Path) -> Option<Self> {
        let m = fs::metadata(path).ok()?;
        Some(Self { time: m.modified().ok(), len: m.len() })
    }
}

/// What the video's file holds.
#[derive(Debug, Clone)]
struct Holds {
    step: StepId,
    /// The video of that step then; a slider may have moved on since.
    video: Option<Arc<Video>>,
    hash: u64,
    stamp: Stamp,
}

/// The history's file, as far as it is known.
#[derive(Debug, Clone, Copy)]
struct Lines {
    /// None: it has to be written from the start.
    len: Option<u64>,
    /// Where it leaves the head.
    head: Option<StepId>,
    /// Its last word on the video's file.
    saved: Option<(StepId, u64)>,
    /// What is there is not ours and has to be kept.
    aside: bool,
}

pub struct Store {
    path: PathBuf,
    history: History,
    holds: Option<Holds>,
    lines: Lines,
    busy: bool,
    unread: Option<Unread>,
    draft: Option<Draft>,
    /// The one that the history's file tells of.
    drafted: Option<Arc<str>>,
    /// The text of a broken file has to be kept before it is written over.
    aside: bool,
    /// The text could not be read, and nobody knows an earlier version: the
    /// video is an empty one until somebody mends it.
    blank: bool,
    /// What is odd in the text without doing harm.
    pub hints: Vec<Wrong>,
    /// Looks into files that the text says nothing about.
    into: Option<Arc<LookInto>>,
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let head = self.history.head();
        f.debug_struct("Store")
            .field("path", &self.path)
            .field("head", &head)
            .finish_non_exhaustive()
    }
}

/// `trailer.history.jsonl` for `trailer.video.json`.
pub fn history_path(video: &Path) -> PathBuf {
    video.with_file_name(format!("{}.history.jsonl", stem(video)))
}

/// What a video is called whose text cannot say it: `trailer` for
/// `trailer.video.json`.
pub fn stem(video: &Path) -> String {
    let name = video.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let cut = name.len().saturating_sub(crate::SUFFIX.len());
    match name.get(cut..) {
        Some(end) if cut > 0 && end.eq_ignore_ascii_case(crate::SUFFIX) => name[..cut].to_string(),
        _ => {
            Path::new(&name).file_stem().map_or(name.clone(), |s| s.to_string_lossy().into_owned())
        }
    }
}

/// Who did the last step of this video, and when: read from the end of its
/// history, however long that is. None: there is no history.
pub fn last_by(video: &Path) -> Option<(Who, i64)> {
    const NEAR: u64 = 64 << 10;
    let mut file = fs::File::open(history_path(video)).ok()?;
    let long = file.metadata().ok()?.len();
    // A step that has the whole video in it can be very long.
    [NEAR, NEAR << 6, u64::MAX].into_iter().find_map(|room| {
        file.seek(io::SeekFrom::Start(long.saturating_sub(room))).ok()?;
        let mut end = Vec::new();
        (&mut file).take(room).read_to_end(&mut end).ok()?;
        String::from_utf8_lossy(&end).lines().rev().find_map(by_whom)
    })
}

/// Who and when, from the beginning of the line of a step.
fn by_whom(line: &str) -> Option<(Who, i64)> {
    let (head, _) = line.strip_prefix("{\"step\":")?.split_once(",\"label\":")?;
    let n = json::read(&format!("{{\"step\":{head}}}")).ok()?;
    let who = Who::new(n.get("by")?.text()?, n.get("name")?.text()?);
    Some((who, whole_number(n.get("time")?)?))
}

/// A free name such as `trailer.broken.json`, `trailer.broken-2.json`. The
/// ninth is used again.
fn beside(video: &Path, what: &str, end: &str) -> PathBuf {
    let stem = stem(video);
    let name = |n: usize| match n {
        1 => format!("{stem}.{what}.{end}"),
        n => format!("{stem}.{what}-{n}.{end}"),
    };
    let free = (1..9).find(|n| !video.with_file_name(name(*n)).exists());
    video.with_file_name(name(free.unwrap_or(9)))
}

/// A text as it is compared: without what an editor or git may do to it.
fn plain(bytes: Vec<u8>) -> String {
    let text = String::from_utf8(bytes)
        .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
    let text = text.strip_prefix('\u{feff}').map(str::to_string).unwrap_or(text);
    if text.contains('\r') { text.replace("\r\n", "\n") } else { text }
}

/// None: it is not there, or there is nothing in it.
fn read_file(path: &Path) -> io::Result<Option<(String, Stamp)>> {
    // The stamp comes first: written in between, it is looked at once more.
    let Some(stamp) = Stamp::of(path) else { return Ok(None) };
    match fs::read(path) {
        Ok(b) if is_nothing(&b) => Ok(None),
        Ok(b) => Ok(Some((plain(b), stamp))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Without a letter in it. Zeros are what is left when the power went before
/// the disk had written what it was given.
fn is_nothing(bytes: &[u8]) -> bool {
    bytes.iter().all(|b| *b == 0 || b.is_ascii_whitespace())
}

/// Writes a whole file so that there is never half of one.
pub(crate) fn write_whole(path: &Path, text: &str) -> io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    let temp = path.with_file_name(name);
    let mut f = fs::File::create(&temp)?;
    f.write_all(text.as_bytes())?;
    f.sync_data()?;
    drop(f);
    // Something may be reading it at this very moment.
    let mut wait = 10;
    loop {
        match fs::rename(&temp, path) {
            Ok(()) => return Ok(()),
            Err(_) if wait <= 320 => std::thread::sleep(Duration::from_millis(wait)),
            Err(e) => {
                let _ = fs::remove_file(&temp);
                return Err(e);
            }
        }
        wait *= 2;
    }
}

// ----- the lines of a history -----

fn write_step(out: &mut String, s: &Step, patch: &Patch, whole: bool, hash: u64, next: u64) {
    let _ = write!(out, "{{\"step\":{},", s.id);
    if let Some(a) = s.after {
        let _ = write!(out, "\"after\":{a},");
    }
    out.push_str("\"by\":");
    quote(out, &s.who.key);
    out.push_str(",\"name\":");
    quote(out, &s.who.name);
    let _ = write!(out, ",\"time\":{},\"label\":", s.time);
    quote(out, &s.label);
    if !s.commands.is_empty() {
        out.push_str(",\"commands\":");
        quote(out, &s.commands);
    }
    let mut list = |name: &str, items: &mut dyn Iterator<Item = String>| {
        let items: Vec<String> = items.collect();
        if !items.is_empty() {
            let _ = write!(out, ",\"{name}\":[{}]", items.join(","));
        }
    };
    let quoted = |t: &str| {
        let mut out = String::new();
        quote(&mut out, t);
        out
    };
    list("clips", &mut s.clips.iter().map(|c| quoted(c)));
    list("undoes", &mut s.undoes.iter().map(u32::to_string));
    let shift = |s: &Shift| {
        let place = s.place.as_ref().map_or("null".to_string(), |p| quoted(p));
        format!("[{place},{},{}]", s.at, s.by)
    };
    list("shifts", &mut s.shifts.iter().map(shift));
    if !s.shifts.is_empty() {
        let (a, b) = s.rate.parts();
        let _ = write!(out, ",\"fps\":\"{a}/{b}\"");
    }
    if s.quiet {
        out.push_str(",\"quiet\":true");
    }
    if whole {
        out.push_str(",\"whole\":true");
    }
    let _ = write!(out, ",\"next\":{next},\"hash\":\"{hash:016x}\",\"patch\":");
    patch.write(out);
    out.push_str("}\n");
}

fn whole_number(n: &Node) -> Option<i64> {
    n.number().filter(|v| v.fract() == 0.0 && v.abs() < 9e15).map(|v| v as i64)
}

fn read_step(n: &Node) -> Option<(Step, u64)> {
    let text = |k: &str| n.get(k).and_then(Node::text);
    let id = |n: &Node| whole_number(n).and_then(|v| u32::try_from(v).ok());
    let list = |k: &str| n.get(k).and_then(Node::list).unwrap_or_default();
    let yes = |k: &str| n.get(k).and_then(Node::bool).unwrap_or(false);
    let shift = |n: &Node| {
        let [place, at, by] = n.list()? else { return None };
        let place = match &place.what {
            Json::Null => None,
            _ => Some(place.text()?.into()),
        };
        Some(Shift { place, at: whole_number(at)?, by: whole_number(by)? })
    };
    let step = Step {
        id: id(n.get("step")?)?,
        after: match n.get("after") {
            Some(a) => Some(id(a)?),
            None => None,
        },
        who: Who::new(text("by")?, text("name").unwrap_or_default()),
        time: n.get("time").and_then(whole_number).unwrap_or(0),
        label: text("label").unwrap_or_default().to_string(),
        commands: text("commands").unwrap_or_default().to_string(),
        clips: list("clips").iter().map(|c| c.text().map(Id::from)).collect::<Option<_>>()?,
        undoes: list("undoes").iter().map(id).collect::<Option<_>>()?,
        quiet: yes("quiet"),
        shifts: list("shifts").iter().map(shift).collect::<Option<_>>()?,
        rate: match n.get("fps") {
            Some(r) => Rate::read(r.text()?)?,
            None => Rate::USUAL,
        },
        join: None,
        video: None,
        patch: Some(Arc::new(Patch::read(n.get("patch")?)?)),
        whole: yes("whole"),
        hash: u64::from_str_radix(text("hash")?, 16).ok()?,
        kept: true,
    };
    // The first one needs nothing before it, all others come after one.
    (step.after.is_some_and(|a| a < step.id) || (step.after.is_none() && step.whole))
        .then_some((step, n.get("next").and_then(whole_number).unwrap_or(0).max(0) as u64))
}

/// A history as it stands in its file.
struct Told {
    steps: BTreeMap<StepId, Step>,
    head: StepId,
    /// No new clip gets a number below this one.
    next: u64,
    saved: Option<(StepId, u64)>,
    /// What was typed last and has a mistake: from which step, the hash of
    /// that one's text, and the way from there.
    draft: Option<(StepId, u64, Patch)>,
    /// So much of the file is good; a line that was not finished comes after it.
    good: u64,
    /// So much of it still counts.
    live: u64,
}

fn read_history(bytes: &[u8]) -> Option<Told> {
    // Only what ends in a line's end was written to its end.
    let good = bytes.iter().rposition(|b| *b == b'\n')? + 1;
    let text = std::str::from_utf8(&bytes[..good]).ok()?;
    let mut lines = text.lines();
    let first = json::read(lines.next()?).ok()?;
    if first.get("history").and_then(Node::text) != Some(FORMAT) {
        return None;
    }
    let mut told = Told {
        steps: BTreeMap::new(),
        head: 0,
        next: 0,
        saved: None,
        draft: None,
        good: good as u64,
        live: 0,
    };
    let mut lens: HashMap<StepId, u64> = HashMap::new();
    for line in lines {
        let n = json::read(line).ok()?;
        let id = |k: &str| u32::try_from(whole_number(n.get(k)?)?).ok();
        if n.get("step").is_some() {
            let (step, next) = read_step(&n)?;
            told.next = told.next.max(next);
            told.head = step.id;
            lens.insert(step.id, line.len() as u64);
            told.steps.insert(step.id, step);
        } else if let Some(go) = id("go") {
            told.head = go;
        } else if let Some(saved) = id("saved") {
            let hash = u64::from_str_radix(n.get("hash")?.text()?, 16).ok()?;
            told.saved = Some((saved, hash));
        } else if let Some(way) = n.get("draft") {
            let hash = || u64::from_str_radix(n.get("hash")?.text()?, 16).ok();
            let all = id("from").zip(hash()).zip(Patch::read(way));
            // Without all of it, it is right by now.
            told.draft = all.map(|((from, hash), patch)| (from, hash, patch));
        }
        // Anything else comes from a later version.
    }
    told.live = lens.values().sum();
    let known = |id: &StepId| told.steps.contains_key(id);
    let whole = told.steps.values().all(|s| s.after.is_none_or(|a| known(&a)));
    (known(&told.head) && whole && told.steps.values().any(|s| s.after.is_none())).then_some(told)
}

// ----- writing -----

/// The video before a step, and the hash of its text.
type Before = (Arc<Video>, Option<u64>);

/// Something to write, made by [`Store::job`]. Runs on any thread.
pub struct Job {
    path: PathBuf,
    /// Each with the video before it and the hash of that one's text, when
    /// its patch has to be made.
    steps: Vec<(Step, Option<Before>)>,
    head: StepId,
    /// The video to write; none when the file holds it already.
    now: Option<Arc<Video>>,
    /// The video of the step at the head.
    video: Option<Arc<Video>>,
    next: u64,
    holds: Option<Holds>,
    lines: Lines,
    aside: bool,
    /// The file holds a text that cannot be used.
    wrong: bool,
    /// What is typed here now, and the text it was typed from. None outside:
    /// the history's file knows it already.
    draft: Option<Option<(Draft, String)>>,
    drafted: Option<Arc<str>>,
}

struct Made {
    id: StepId,
    video: Option<Arc<Video>>,
    patch: Arc<Patch>,
    whole: bool,
    hash: u64,
}

/// What a [`Job`] did.
pub struct Written {
    steps: Vec<Made>,
    lines: Lines,
    holds: Option<Holds>,
    /// The broken text was kept, or there was none.
    aside: bool,
    drafted: Option<Arc<str>>,
    /// Somebody else wrote one of the files in the meantime; nothing was lost.
    pub crossed: bool,
    pub error: Option<String>,
}

impl Job {
    pub fn run(mut self) -> Written {
        let mut out = Written {
            steps: Vec::new(),
            lines: self.lines,
            holds: self.holds.clone(),
            aside: self.aside,
            drafted: self.drafted.clone(),
            crossed: false,
            error: None,
        };
        if let Err(e) = self.write(&mut out) {
            out.error = Some(names::plain(&e));
        }
        out
    }

    fn write(&mut self, out: &mut Written) -> io::Result<()> {
        let mut text = String::new();
        let made = self.lines_of_steps(&mut text);
        if let Some(last) = made.last().map(|m| m.id).or(self.lines.head)
            && last != self.head
        {
            let _ = writeln!(text, "{{\"go\":{}}}", self.head);
        }
        self.line_of_draft(&mut text);
        if !text.is_empty() {
            if !self.add_lines(&text, out)? {
                return Ok(());
            }
            out.lines.head = Some(self.head);
            out.steps = made;
            if let Some(draft) = &self.draft {
                out.drafted = draft.as_ref().map(|(d, _)| Arc::clone(&d.text));
            }
        }
        if let Some(now) = self.now.take() {
            if Stamp::of(&self.path) != self.holds.as_ref().map(|h| h.stamp) {
                // Written by somebody else? What they changed is looked at first.
                let there = read_file(&self.path)?;
                let same = |t: &str| self.holds.as_ref().is_some_and(|h| h.hash == hash(t));
                if there.is_some_and(|(t, _)| !same(&t)) {
                    out.crossed = true;
                    return Ok(());
                }
            }
            if self.aside {
                fs::copy(&self.path, beside(&self.path, "broken", "json")).map(drop).or_else(
                    |e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) },
                )?;
                out.aside = false;
            }
            let text = file::write(&now);
            write_whole(&self.path, &text)?;
            let stamp = Stamp::of(&self.path)
                .ok_or_else(|| io::Error::other("The file was gone right after it was written"))?;
            let video = self.video.clone();
            out.holds = Some(Holds { step: self.head, video, hash: hash(&text), stamp });
            self.wrong = false;
        }
        let holds = out.holds.as_ref().map(|h| (h.step, h.hash)).filter(|_| !self.wrong);
        if let Some((step, hash)) = holds
            && out.lines.saved != holds
            && self.add_lines(&format!("{{\"saved\":{step},\"hash\":\"{hash:016x}\"}}\n"), out)?
        {
            out.lines.saved = holds;
        }
        Ok(())
    }

    fn line_of_draft(&self, text: &mut String) {
        match &self.draft {
            Some(Some((draft, base))) => {
                text.push_str("{\"draft\":");
                Patch::between(base, &draft.text).write(text);
                let _ =
                    writeln!(text, ",\"from\":{},\"hash\":\"{:016x}\"}}", draft.from, hash(base));
            }
            // A new file says nothing of one anyway.
            Some(None) if self.lines.len.is_some() => text.push_str("{\"draft\":null}\n"),
            _ => {}
        }
    }

    fn lines_of_steps(&self, text: &mut String) -> Vec<Made> {
        if self.lines.len.is_none() {
            let _ = writeln!(text, "{{\"history\":\"{FORMAT}\"}}");
        }
        let mut made: Vec<Made> = Vec::with_capacity(self.steps.len());
        // The last few texts, as steps mostly follow one another.
        let mut texts: Vec<(StepId, String)> = Vec::new();
        for (s, before) in &self.steps {
            let (patch, whole, hash) = match (&s.patch, &s.video) {
                (Some(p), _) => (Arc::clone(p), s.whole, s.hash),
                (None, Some(v)) => {
                    let new = file::write(v);
                    let base = s.after.filter(|_| !s.whole).and_then(|a| {
                        if let Some(i) = texts.iter().position(|(id, _)| *id == a) {
                            return Some(texts.remove(i).1);
                        }
                        // Read from a file of another version, the text may differ
                        // from what its own patches give.
                        let (v, known) = before.as_ref()?;
                        let text = file::write(v);
                        known.is_none_or(|h| h == self::hash(&text)).then_some(text)
                    });
                    let whole = base.is_none();
                    let patch = Patch::between(&base.unwrap_or_default(), &new);
                    let hash = self::hash(&new);
                    if texts.len() >= 4 {
                        texts.remove(0);
                    }
                    texts.push((s.id, new));
                    (Arc::new(patch), whole, hash)
                }
                (None, None) => continue,
            };
            write_step(text, s, &patch, whole, hash, self.next);
            made.push(Made { id: s.id, video: s.video.clone(), patch, whole, hash });
        }
        made
    }

    /// Adds to the history's file, or writes it from the start. False: it is
    /// not the one we know.
    fn add_lines(&self, text: &str, out: &mut Written) -> io::Result<bool> {
        let path = history_path(&self.path);
        let Some(len) = out.lines.len else {
            if out.lines.aside && path.exists() {
                fs::rename(&path, beside(&self.path, "history.old", "jsonl"))?;
            }
            out.lines.aside = false;
            write_whole(&path, text)?;
            out.lines.len = Some(text.len() as u64);
            return Ok(true);
        };
        let mut f = match fs::OpenOptions::new().append(true).open(&path) {
            Ok(f) if f.metadata()?.len() == len => f,
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            other => {
                (out.lines.len, out.lines.aside, out.crossed) = (None, other.is_ok(), true);
                return Ok(false);
            }
        };
        if let Err(e) = f.write_all(text.as_bytes()).and_then(|()| f.sync_data()) {
            // Half a line must not stay in the middle.
            let _ = f.set_len(len);
            return Err(e);
        }
        out.lines.len = Some(len + text.len() as u64);
        Ok(true)
    }
}

// ----- the store -----

impl Store {
    /// A new video at `path`; nothing is written before the first [`Job`].
    pub fn create(path: &Path, video: Video, time: i64) -> Self {
        Self::of(path, History::new(video, time))
    }

    fn of(path: &Path, history: History) -> Self {
        Self {
            path: path.to_path_buf(),
            history,
            holds: None,
            lines: Lines { len: None, head: None, saved: None, aside: false },
            busy: false,
            unread: None,
            draft: None,
            drafted: None,
            aside: false,
            blank: false,
            hints: Vec::new(),
            into: None,
        }
    }

    /// Files that somebody names in the text without saying what is in them
    /// are looked into with this from now on.
    pub fn look_into(&mut self, into: Arc<LookInto>) {
        self.into = Some(into);
    }

    /// Reads a video and its history. Best done on another thread.
    pub fn open(path: &Path, time: i64) -> Result<(Self, Look), Trouble> {
        Self::open_with(path, None, time)
    }

    /// The same with what [`Store::look_into`] takes.
    pub fn open_with(
        path: &Path,
        into: Option<Arc<LookInto>>,
        time: i64,
    ) -> Result<(Self, Look), Trouble> {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let disk = |e: io::Error| Trouble(format!("{name} cannot be read. {}.", names::plain(&e)));
        let there = read_file(path).map_err(disk)?;
        let old = match fs::read(history_path(path)) {
            Ok(b) => Some(b).filter(|b| !is_nothing(b)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(disk(e)),
        };
        let read = there.as_ref().map(|(text, _)| read(text, into.as_deref()));
        let told = old.as_deref().and_then(read_history);
        if let Some((mut store, look)) = told.and_then(|told| {
            let len = old.as_ref().map_or(0, |b| b.len() as u64);
            Self::from_history(path, told, len, there.as_ref(), read.as_ref(), time)
        }) {
            if let Some(Ok(r)) = read {
                store.hints = r.hints;
            }
            store.into = into;
            return Ok((store, look));
        }
        // No history, or one that does not hold together: it begins now.
        let r = match read {
            None if !path.exists() => {
                return Err(Trouble(format!("{name} is not there any more.")));
            }
            // An empty file is a video that begins now.
            None => {
                let empty = Video::new(&stem(path), [1920, 1080], Rate::USUAL);
                let mut store = Self::of(path, History::new(empty, time));
                (store.lines.aside, store.into) = (old.is_some(), into);
                return Ok((store, Look::New));
            }
            Some(Err(why)) => {
                let empty = Video::new(&stem(path), [1920, 1080], Rate::USUAL);
                let mut store = Self::of(path, History::new(empty, time));
                store.lines.aside = old.is_some();
                if let Some((text, stamp)) = there {
                    store.holds = Some(store.holding(0, hash(&text), stamp));
                    store.unread = Some(Unread { text: text.into(), from: 0, why: why.clone() });
                }
                (store.aside, store.blank, store.into) = (true, true, into);
                return Ok((store, Look::Broken(why)));
            }
            Some(Ok(r)) => r,
        };
        let mut store = Self::of(path, History::new(r.video, time));
        (store.hints, store.into) = (r.hints, into);
        store.lines.aside = old.is_some();
        store.holds = there.map(|(text, stamp)| store.holding(0, hash(&text), stamp));
        if let Some(h) = store.holds.as_mut().filter(|_| r.looked) {
            // What was found out belongs into it.
            h.video = None;
        }
        Ok((store, Look::New))
    }

    fn from_history(
        path: &Path,
        told: Told,
        len: u64,
        there: Option<&(String, Stamp)>,
        read: Option<&Result<file::Read, Wrong>>,
        time: i64,
    ) -> Option<(Self, Look)> {
        let Told { steps, head, next, saved, draft, good, live } = told;
        let mut history = History::of(steps, head, Arc::default());
        let mut now = history.at(head)?;
        if now.next < next {
            Arc::make_mut(&mut now).next = next;
        }
        let mut store = Self::of(path, History::of(history.steps, head, now));
        // A line that was not finished, or a lot that counts no more: once more from the start.
        let tidy = good == len && !(len > 1_000_000 && live * 2 < len);
        store.lines = Lines { len: tidy.then_some(len), head: Some(head), saved, aside: false };
        store.draft = draft.and_then(|(from, was, way)| {
            let base = store.history.text(from).filter(|b| self::hash(b) == was)?;
            Some(Draft { from, text: way.apply(&base)?.into() })
        });
        store.drafted = store.draft.as_ref().map(|d| Arc::clone(&d.text));
        let Some((text, stamp)) = there else {
            return Some((store, Look::Recovered(0)));
        };
        let (hash, stamp) = (hash(text), *stamp);
        let known = |s: &(StepId, u64)| s.1 == hash && store.history.step(s.0).is_some();
        if let Some((step, _)) = saved.filter(known) {
            store.holds = Some(store.holding(step, hash, stamp));
            if step != head {
                let since = store.history.path().take_while(|s| s.id != step).count();
                return Some((store, Look::Recovered(since)));
            }
            // Do the steps lead to what the file says?
            let same = match read {
                Some(Ok(r)) => r.video.same(store.history.video()),
                _ => false,
            };
            return same.then_some((store, Look::Same));
        }
        if self::hash(&file::write(store.history.video())) == hash {
            store.holds = Some(store.holding(head, hash, stamp));
            return Some((store, Look::Same));
        }
        let look = store.changed(read?.clone(), text, hash, stamp, saved.map(|s| s.0), time);
        Some((store, look))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn history(&self) -> &History {
        &self.history
    }
    /// To run commands, undo and so on. What changed is written by the next job.
    pub fn history_mut(&mut self) -> &mut History {
        &mut self.history
    }
    pub fn video(&self) -> &Arc<Video> {
        self.history.video()
    }
    /// What is wrong in the text on the disk, as long as it is.
    pub fn wrong(&self) -> Option<&Wrong> {
        self.unread.as_ref().map(|u| &u.why)
    }
    /// All of that text, for whoever mends it.
    pub fn unread(&self) -> Option<&Unread> {
        self.unread.as_ref()
    }

    /// What was typed here and still has a mistake.
    pub fn draft(&self) -> Option<&Draft> {
        self.draft.as_ref()
    }

    /// This is typed now and has a mistake, or nothing is any more.
    pub fn keep_draft(&mut self, draft: Option<Draft>) {
        let same = |a: &Draft, b: &Draft| a.from == b.from && a.text == b.text;
        if !matches!((&self.draft, &draft), (Some(a), Some(b)) if same(a, b)) {
            self.draft = draft;
        }
    }

    /// The history's file tells of what is typed now.
    fn is_drafted(&self) -> bool {
        match (&self.draft, &self.drafted) {
            (Some(d), Some(t)) => Arc::ptr_eq(&d.text, t),
            (None, None) => true,
            _ => false,
        }
    }

    // ----- writing -----

    fn holding(&self, step: StepId, hash: u64, stamp: Stamp) -> Holds {
        let video = self.history.step(step).and_then(|s| s.video.clone());
        Holds { step, video, hash, stamp }
    }

    /// Does the file hold the video as it is now?
    fn holds_now(&self) -> bool {
        let head = self.history.head();
        let video = self.history.step(head).and_then(|s| s.video.as_ref());
        self.holds.as_ref().is_some_and(|h| {
            h.step == head && h.video.as_ref().zip(video).is_some_and(|(a, b)| Arc::ptr_eq(a, b))
        })
    }

    /// From now on it lies at `path`: somebody has moved its files there.
    pub fn moved_to(&mut self, path: &Path) {
        self.path = path.to_path_buf();
    }

    /// Is everything on the disk?
    pub fn is_saved(&self) -> bool {
        // Nothing is written over a text that nobody has mended yet.
        if self.unread.is_some() && self.is_blank() {
            return !self.busy;
        }
        let said = || self.holds.as_ref().map(|h| (h.step, h.hash)) == self.lines.saved;
        !self.busy
            && self.lines.len.is_some()
            && self.lines.head == Some(self.history.head())
            && self.holds_now()
            && self.is_drafted()
            && (self.unread.is_some() || said())
            && self.history.steps().all(|s| s.kept)
    }

    /// What there is to write; none when nothing is, or while a job runs.
    pub fn job(&mut self) -> Option<Job> {
        if self.busy || self.is_saved() {
            return None;
        }
        if self.lines.len.is_some_and(|len| len > MOST) {
            self.drop_the_oldest();
        }
        let head = self.history.head();
        let all = self.lines.len.is_none();
        let ids: Vec<StepId> =
            self.history.steps().filter(|s| all || !s.kept).map(|s| s.id).collect();
        let steps = ids
            .iter()
            .filter_map(|id| {
                let after = self.history.step(*id)?.after;
                let new = self.history.step(*id)?.patch.is_none();
                let before = after.filter(|_| new).and_then(|a| {
                    let v = self.history.at(a)?;
                    let known = self.history.step(a)?;
                    Some((v, known.patch.is_some().then_some(known.hash)))
                });
                Some((self.history.step(*id)?.clone(), before))
            })
            .collect();
        let draft = (all || !self.is_drafted()).then(|| {
            // The step it was typed from may be among the oldest that went.
            let from = self.draft.as_ref()?.from;
            let from = if self.history.step(from).is_some() { from } else { head };
            let base = self.history.text(from);
            // Without the text before it, it says nothing.
            let draft = self.draft.take().filter(|_| base.is_some());
            self.draft = draft.map(|d| Draft { from, ..d });
            self.draft.clone().zip(base)
        });
        self.busy = true;
        Some(Job {
            path: self.path.clone(),
            steps,
            head,
            now: (!self.holds_now()).then(|| Arc::clone(self.history.video())),
            video: self.history.step(head).and_then(|s| s.video.clone()),
            next: self.history.video().next,
            holds: self.holds.clone(),
            lines: self.lines,
            aside: self.aside,
            wrong: self.unread.is_some(),
            draft,
            drafted: self.drafted.clone(),
        })
    }

    /// Its text cannot be read, there is no version from before, and nobody
    /// has done anything yet.
    pub fn is_blank(&self) -> bool {
        self.blank && self.history.steps().nth(1).is_none()
    }

    /// The first version of a [blank](Self::is_blank) video that can be read:
    /// it begins with it.
    pub fn begin(&mut self, video: Video, time: i64) -> Moved {
        let all = |p: &Place| p.clips().map(|(_, c)| c.id.clone()).collect::<Vec<_>>();
        let clips = video.places().flat_map(|(_, p)| all(p)).collect();
        self.history = History::new(video, time);
        self.drafted = None;
        self.lines = Lines { len: None, head: None, saved: None, aside: self.lines.aside };
        self.blank = false;
        Moved { label: "Start".into(), steps: Vec::new(), clips }
    }

    /// The next job writes the file, also when nothing has changed: it is
    /// gone, or its text is of no use. That one is kept beside it.
    pub fn write_again(&mut self) {
        self.unread = None;
        if let Some(h) = &mut self.holds {
            h.video = None;
        }
    }

    /// Somebody has mended this text: it does not have to be kept.
    pub fn mended(&mut self, text: &Arc<str>) {
        if self.unread.as_ref().is_some_and(|u| Arc::ptr_eq(&u.text, text)) {
            self.aside = false;
            self.write_again();
        }
    }

    /// Takes note of what a job did.
    pub fn done(&mut self, w: Written) -> Result<(), Trouble> {
        self.busy = false;
        for m in w.steps {
            let Some(s) = self.history.steps.get_mut(&m.id) else { continue };
            // A slider may have moved on in the meantime.
            let same = match (&s.video, &m.video) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                _ => s.patch.is_some(),
            };
            if same {
                (s.patch, s.whole, s.hash, s.kept) = (Some(m.patch), m.whole, m.hash, true);
            }
        }
        if w.holds.as_ref().map(|h| h.hash) != self.holds.as_ref().map(|h| h.hash) {
            self.unread = None;
        }
        (self.lines, self.holds, self.aside) = (w.lines, w.holds, w.aside);
        self.drafted = w.drafted;
        w.error.map_or(Ok(()), |e| Err(Trouble(e)))
    }

    /// Writes all there is, here and now.
    pub fn save(&mut self, time: i64) -> Result<Look, Trouble> {
        let mut look = Look::Same;
        for _ in 0..6 {
            let Some(job) = self.job() else { break };
            let written = job.run();
            let crossed = written.crossed;
            self.done(written)?;
            if crossed {
                look = self.look(time);
            }
        }
        Ok(look)
    }

    /// Keeps the newer half of a very long history.
    fn drop_the_oldest(&mut self) {
        let size = |h: &History| -> usize {
            let one = |s: &Step| s.patch.as_ref().map_or(0, |p| p.size()) + s.commands.len() + 200;
            h.steps().map(one).sum()
        };
        while size(&self.history) as u64 > MOST / 2 {
            let mut way: Vec<StepId> = self.history.path().map(|s| s.id).collect();
            way.truncate(way.len() / 2);
            let Some(id) = way.pop() else { break };
            if !self.history.begin_at(id) {
                break;
            }
        }
        self.lines.len = None;
    }

    // ----- the file, changed by somebody else -----

    /// Looks whether somebody has written the file since. Quick when nobody
    /// has; [`Store::peek`] does the slow part on another thread.
    pub fn look(&mut self, time: i64) -> Look {
        let peek = self.peek();
        self.seen(peek.run(), time)
    }

    pub fn peek(&self) -> Peek {
        Peek {
            path: self.path.clone(),
            holds: self.holds.as_ref().map(|h| (h.hash, h.stamp)),
            into: self.into.clone(),
        }
    }

    pub fn seen(&mut self, seen: Seen, time: i64) -> Look {
        // While a job runs, what is there may be its own; it is looked at after it.
        if self.busy {
            return Look::Same;
        }
        let (since, text) = match seen {
            Seen::Same => return Look::Same,
            Seen::Gone(since) => (since, None),
            Seen::Text(Text { since, text, hash, stamp, read }) => {
                (since, Some((text, hash, stamp, read)))
            }
        };
        // It was written by a job of our own after somebody looked.
        if since != self.holds.as_ref().map(|h| h.stamp) {
            return Look::Same;
        }
        let Some((text, new, stamp, read)) = text else { return Look::Gone };
        let Some(read) = read else {
            if let Some(h) = &mut self.holds {
                h.stamp = stamp;
            }
            return Look::Same;
        };
        if let Ok(r) = &*read {
            self.hints.clone_from(&r.hints);
        }
        let base = self.holds.as_ref().map(|h| h.step);
        self.changed(*read, &text, new, stamp, base, time)
    }

    /// The file says something else than the step it was saved at.
    fn changed(
        &mut self,
        read: Result<file::Read, Wrong>,
        text: &str,
        hash: u64,
        stamp: Stamp,
        base: Option<StepId>,
        time: i64,
    ) -> Look {
        let head = self.history.head();
        let base = base.filter(|b| self.history.step(*b).is_some()).unwrap_or(head);
        // Whatever it is: it has been seen, and the file does not hold our head.
        self.holds = Some(self.holding(base, hash, stamp));
        let unread = |why| Some(Unread { text: text.into(), from: base, why });
        let (video, looked) = match read {
            Ok(r) => (r.video, r.looked),
            Err(wrong) => {
                self.aside = true;
                self.unread = unread(wrong.clone());
                return Look::Broken(wrong);
            }
        };
        self.unread = None;
        self.aside = false;
        if self.is_blank() {
            let moved = self.begin(video, time);
            let holds = self.holding(0, hash, stamp);
            // What was found out belongs into the file.
            self.holds = Some(Holds { video: holds.video.filter(|_| !looked), ..holds });
            return Look::Changed(moved);
        }
        let theirs = video.clone();
        match self.history.outside(base, video, time) {
            Err(e) => {
                self.aside = true;
                self.unread = unread(Wrong { line: 0, message: e.to_string() });
                Look::Refused(e.to_string())
            }
            Ok(moved) => {
                // Says the file all there is now, it is left as they wrote it.
                if !looked && self.history.video().same(&theirs) {
                    self.holds = Some(self.holding(self.history.head(), hash, stamp));
                }
                moved.map_or(Look::Same, Look::Changed)
            }
        }
    }
}

/// Reads a text that somebody wrote.
fn read(text: &str, into: Option<&LookInto>) -> Result<file::Read, Wrong> {
    match into {
        Some(into) => file::read_written(text, into).map(|(read, _)| read),
        None => file::read(text),
    }
}

/// A look at the file, for another thread.
pub struct Peek {
    path: PathBuf,
    /// What the file held when we last knew.
    holds: Option<(u64, Stamp)>,
    into: Option<Arc<LookInto>>,
}

/// What a [`Peek`] saw. The stamp is the one that was known until then.
pub enum Seen {
    Same,
    Gone(Option<Stamp>),
    Text(Text),
}

/// Somebody has written the file.
pub struct Text {
    since: Option<Stamp>,
    text: String,
    hash: u64,
    stamp: Stamp,
    /// None: it says the same as before.
    read: Option<Box<Result<file::Read, Wrong>>>,
}

impl Peek {
    pub fn run(self) -> Seen {
        let since = self.holds.map(|(_, stamp)| stamp);
        if since.is_some() && Stamp::of(&self.path) == since {
            return Seen::Same;
        }
        match read_file(&self.path) {
            Ok(Some((text, stamp))) => {
                let hash = hash(&text);
                let new = self.holds.is_none_or(|(old, _)| old != hash);
                let read = new.then(|| Box::new(read(&text, self.into.as_deref())));
                Seen::Text(Text { since, text, hash, stamp, read })
            }
            // It was never written, or somebody is just about to fill it.
            Ok(None) if since.is_none() || self.path.exists() => Seen::Same,
            Ok(None) => Seen::Gone(since),
            // Somebody is writing it right now: the next look sees it.
            Err(_) => Seen::Same,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::tests::{At, Dice, by_chance, empty, film, many, rounds, unlike};
    use crate::doc::Facts;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Instant;

    /// A folder that is gone after the test.
    struct Folder(PathBuf);
    impl Folder {
        fn new() -> Self {
            static N: AtomicU32 = AtomicU32::new(0);
            let n = N.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("bhippi-video-{}-{n}", std::process::id()));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn film(&self) -> PathBuf {
            self.0.join("trailer.video.json")
        }
        fn names(&self) -> Vec<String> {
            let mut all: Vec<String> = fs::read_dir(&self.0)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            all.sort();
            all
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn venus() -> Who {
        Who::new("chat-1/venus", "Venus")
    }

    fn run(s: &mut Store, who: &Who, text: &str) {
        let time = s.history().step(s.history().head()).map_or(0, |s| s.time) + 3_600_000;
        s.history_mut()
            .run(who, &At(0), text, None, time)
            .unwrap_or_else(|e| panic!("{text}: {e}"));
    }

    fn new(dir: &Folder) -> Store {
        let mut s = Store::create(&dir.film(), (*film()).clone(), 5);
        assert_eq!(s.save(5).unwrap(), Look::Same);
        s
    }

    fn open(dir: &Folder) -> (Store, Look) {
        Store::open(&dir.film(), 9).unwrap()
    }

    #[test]
    fn the_end_of_the_file_says_who_was_last() {
        let dir = Folder::new();
        assert_eq!(last_by(&dir.film()), None);
        let mut s = new(&dir);
        assert_eq!(last_by(&dir.film()).unwrap().1, 5);
        let venus = Who::new("chat-1/venus", "Venus \",\"label\":");
        run(&mut s, &venus, "marker_add at=0 name=\"Here, \\\"label\\\": x\"");
        s.save(9).unwrap();
        assert_eq!(last_by(&dir.film()).unwrap(), (venus.clone(), 3_600_005));
        // Going back is no step, and a step as long as a book is one.
        run(&mut s, &Who::you(), &format!("marker_add at=1 name=\"{}\"", "long ".repeat(90_000)));
        s.save(9).unwrap();
        assert_eq!(last_by(&dir.film()).unwrap().0, Who::you());
        s.history_mut().go(1).unwrap();
        s.save(9).unwrap();
        assert_eq!(last_by(&dir.film()).unwrap().0, Who::you());
    }

    /// Everything that is kept of the steps.
    fn all(h: &History) -> Vec<String> {
        h.steps()
            .map(|s| {
                format!(
                    "{} after {:?} by {}/{} at {}: {} | {} | {:?} | {:?} | {} | {:?}",
                    s.id,
                    s.after,
                    s.who.key,
                    s.who.name,
                    s.time,
                    s.label,
                    s.commands,
                    s.clips,
                    s.undoes,
                    s.quiet,
                    s.shifts
                )
            })
            .collect()
    }

    #[track_caller]
    fn alike(a: &mut Store, b: &mut Store) {
        assert_eq!(all(&a.history), all(&b.history));
        assert_eq!(a.history.head(), b.history.head());
        if let Some(e) = unlike(b.video(), a.video()) {
            panic!("{e}");
        }
        assert!(b.video().next >= a.video().next, "a name would be given twice");
        let ids: Vec<StepId> = a.history.steps().map(|s| s.id).collect();
        for id in ids {
            let (x, y) = (a.history.at(id).unwrap(), b.history.at(id).unwrap());
            if let Some(e) = unlike(&y, &x) {
                panic!("step {id}: {e}");
            }
        }
    }

    #[test]
    fn a_video_comes_back_with_all_its_steps() {
        let dir = Folder::new();
        let mut s = new(&dir);
        assert_eq!(dir.names(), ["trailer.history.jsonl", "trailer.video.json"]);
        run(&mut s, &Who::you(), "clip_move lake to=300f");
        run(
            &mut s,
            &venus(),
            "title_add \"DUSK\\nCAMP\" at=0; clip_trim canoe length=40 ripple=true",
        );
        s.save(6).unwrap();
        s.history_mut().undo(&Who::you(), 7).unwrap().unwrap();
        s.save(7).unwrap();
        assert!(s.is_saved() && s.job().is_none());
        let (mut back, look) = open(&dir);
        assert_eq!(look, Look::Same);
        assert!(back.is_saved(), "nothing to write after opening");
        alike(&mut s, &mut back);
        // And on from there: taking back what was done before it was closed.
        let m = back.history_mut().undo(&venus(), 8).unwrap().unwrap();
        assert_eq!(m.steps.len(), 1);
        assert!(!file::write(back.video()).contains("DUSK"));
        back.save(8).unwrap();
        let (mut again, _) = open(&dir);
        alike(&mut back, &mut again);
    }

    #[test]
    fn nothing_is_lost_when_it_is_stopped_in_between() {
        let dir = Folder::new();
        let mut s = new(&dir);
        run(&mut s, &Who::you(), "clip_move lake to=300f");
        s.save(6).unwrap();
        let old = fs::read(dir.film()).unwrap();
        run(&mut s, &Who::you(), "clip_remove canoe");
        run(&mut s, &venus(), "title_add \"Two\" at=0");
        s.save(7).unwrap();
        let (film, history) = (dir.film(), history_path(&dir.film()));
        let (new, lines) = (fs::read(&film).unwrap(), fs::read(&history).unwrap());
        let cut = |n: usize| {
            let at = lines.iter().enumerate().filter(|(_, b)| **b == b'\n').map(|(i, _)| i + 1);
            let ends: Vec<usize> = at.collect();
            &lines[..ends[ends.len() - 1 - n]]
        };
        // The history was written, the video was not.
        fs::write(&film, &old).unwrap();
        fs::write(&history, cut(1)).unwrap();
        let (mut back, look) = open(&dir);
        assert_eq!(look, Look::Recovered(2));
        alike(&mut s, &mut back);
        back.save(8).unwrap();
        let read = |b: &[u8]| file::read(std::str::from_utf8(b).unwrap()).unwrap().video;
        assert!(unlike(&read(&fs::read(&film).unwrap()), &read(&new)).is_none());
        // Both were written, the last word was not.
        fs::write(&history, cut(1)).unwrap();
        let (mut back, look) = open(&dir);
        assert_eq!(look, Look::Same);
        alike(&mut s, &mut back);
        // The last line was only half written: that step is gone, the rest is there.
        fs::write(&film, &old).unwrap();
        let half = cut(1);
        fs::write(&history, &half[..half.len() - 30]).unwrap();
        let (mut back, look) = open(&dir);
        assert_eq!(look, Look::Recovered(1));
        assert_eq!(back.history().steps().count(), 3);
        run(&mut back, &Who::you(), "title_add \"Again\" at=0");
        back.save(9).unwrap();
        let (mut again, look) = open(&dir);
        assert_eq!(look, Look::Same);
        alike(&mut back, &mut again);
        // The video's file is gone altogether.
        fs::remove_file(&film).unwrap();
        let (mut from, look) = open(&dir);
        assert_eq!(look, Look::Recovered(0));
        alike(&mut again, &mut from);
        from.save(10).unwrap();
        assert!(film.exists());
        assert_eq!(dir.names(), ["trailer.history.jsonl", "trailer.video.json"]);
    }

    fn swap(path: &Path, old: &str, new: &str) {
        let text = fs::read_to_string(path).unwrap();
        assert_eq!(text.matches(old).count(), 1, "{old} in {text}");
        fs::write(path, text.replace(old, new)).unwrap();
    }

    #[test]
    fn somebody_changes_the_file() {
        let dir = Folder::new();
        let mut s = new(&dir);
        run(&mut s, &Who::you(), "title_add \"DUSK\" at=0");
        s.save(6).unwrap();
        assert_eq!(s.look(6), Look::Same);
        // While it is open here.
        swap(
            &dir.film(),
            "\"text\": \"DUSK\"",
            "\"text\": \"DAWN\" /* better */".trim_end_matches(" /* better */"),
        );
        let written = fs::read(dir.film()).unwrap();
        let Look::Changed(m) = s.look(7) else { panic!() };
        assert_eq!(m.label, "Changed as text: 1 clip");
        assert_eq!(s.look(7), Look::Same);
        s.save(7).unwrap();
        assert_eq!(fs::read(dir.film()).unwrap(), written, "their text stays as they wrote it");
        assert!(s.is_saved());
        // While we have something that is not saved yet: both are there.
        run(&mut s, &venus(), "marker_add \"Here\" at=10");
        swap(&dir.film(), "\"text\": \"DAWN\"", "\"text\": \"NOON\"");
        let look = s.save(8).unwrap();
        assert!(matches!(look, Look::Changed(_)), "{look:?}");
        let text = fs::read_to_string(dir.film()).unwrap();
        assert!(text.contains("NOON") && text.contains("Here"), "{text}");
        // While it is closed, by git with other line ends too.
        fs::write(dir.film(), text.replace('\n', "\r\n")).unwrap();
        assert_eq!(open(&dir).1, Look::Same);
        swap(&dir.film(), "\"text\": \"NOON\"", "\"text\": \"NIGHT\"");
        let (mut back, look) = open(&dir);
        assert!(matches!(look, Look::Changed(_)), "{look:?}");
        back.save(9).unwrap();
        let steps: Vec<&str> = back.history().steps().map(|s| &*s.who.name).collect();
        assert_eq!(steps, ["Start", "You", "The file", "Venus", "The file", "The file"]);
        // It is a step like any other.
        back.history_mut().undo(&Who::text(), 10).unwrap().unwrap();
        back.save(10).unwrap();
        assert!(fs::read_to_string(dir.film()).unwrap().contains("NOON"));
    }

    /// A chat is taken back to an earlier message, and its files with it.
    #[test]
    fn both_files_are_put_back_as_they_were() {
        let dir = Folder::new();
        let mut s = new(&dir);
        run(&mut s, &venus(), "marker_add \"One\" at=10");
        s.save(1).unwrap();
        let history = history_path(&dir.film());
        let was = (fs::read(dir.film()).unwrap(), fs::read(&history).unwrap());
        let early = s.video().clone();
        run(&mut s, &venus(), "marker_add \"Two\" at=20");
        run(&mut s, &venus(), "marker_add \"Three\" at=30");
        s.save(2).unwrap();
        fs::write(&history, &was.1).unwrap();
        fs::write(dir.film(), &was.0).unwrap();
        // It is as it was, and the way there is still in the history.
        assert!(matches!(s.look(3), Look::Changed(_)));
        assert!(s.video().same(&early));
        assert_eq!(s.history().path().count(), 5);
        s.save(4).unwrap();
        let (mut back, look) = open(&dir);
        assert_eq!(look, Look::Same);
        alike(&mut s, &mut back);
        // One that was closed meanwhile is simply the older one again.
        fs::write(&history, &was.1).unwrap();
        fs::write(dir.film(), &was.0).unwrap();
        let (back, look) = open(&dir);
        assert_eq!(look, Look::Same);
        assert!(back.video().same(&early));
    }

    #[test]
    fn what_is_typed_and_has_a_mistake_waits() {
        let dir = Folder::new();
        let mut s = new(&dir);
        run(&mut s, &Who::you(), "title_add \"DUSK\" at=0");
        s.save(6).unwrap();
        let long = || fs::metadata(history_path(&dir.film())).unwrap().len();
        let was = long();
        let from = s.history().head();
        let text = file::write(s.video()).replace("\"text\": \"DUSK\"", "\"text\": DUSK");
        let draft = |text: &str| Some(Draft { from, text: text.into() });
        s.keep_draft(draft(&text));
        assert!(!s.is_saved());
        s.save(7).unwrap();
        assert!(s.is_saved());
        // Only what is new in it is written, and the same is not written twice.
        assert!(long() - was < 160, "{}", long() - was);
        let now = long();
        s.keep_draft(draft(&text));
        assert!(s.is_saved() && s.job().is_none());
        // Others go on meanwhile. It is there the next time, as it was typed.
        run(&mut s, &venus(), "marker_add \"One\" at=10");
        s.save(8).unwrap();
        assert!(long() > now);
        let (mut back, look) = open(&dir);
        assert_eq!(look, Look::Same);
        assert!(back.is_saved() && back.wrong().is_none());
        assert_eq!(back.draft().map(|d| (d.from, &*d.text)), Some((from, text.as_str())));
        // Once it is right nobody speaks of it any more.
        back.keep_draft(None);
        assert!(!back.is_saved());
        back.save(9).unwrap();
        assert!(back.is_saved() && open(&dir).0.draft().is_none());
        // It also survives when the whole history is written anew.
        back.keep_draft(draft(&text));
        back.lines.len = None;
        back.save(10).unwrap();
        assert_eq!(open(&dir).0.draft().map(|d| d.text.to_string()), Some(text));
    }

    #[test]
    fn an_empty_file_is_written_again() {
        for nothing in [Vec::new(), vec![0; 4_096], b" \n".to_vec()] {
            let dir = Folder::new();
            let mut s = new(&dir);
            run(&mut s, &venus(), "title_add \"DUSK\" at=0");
            s.save(6).unwrap();
            let good = fs::read(dir.film()).unwrap();
            // The power went before the disk was done with it.
            fs::write(dir.film(), &nothing).unwrap();
            // While it is open that may be somebody who is about to write it.
            assert_eq!(s.look(7), Look::Same);
            let (mut back, look) = open(&dir);
            assert_eq!(look, Look::Recovered(0));
            assert!(back.video().same(s.video()));
            back.save(8).unwrap();
            assert_eq!(fs::read(dir.film()).unwrap().len(), good.len());
            assert_eq!(dir.names(), ["trailer.history.jsonl", "trailer.video.json"]);
            // The history alone: the video stays, and its history begins now.
            fs::write(history_path(&dir.film()), &nothing).unwrap();
            let (mut back, look) = open(&dir);
            assert_eq!(look, Look::New);
            assert!(back.video().same(s.video()));
            back.save(9).unwrap();
            assert_eq!(dir.names(), ["trailer.history.jsonl", "trailer.video.json"]);
            // Both: there is a video, and nothing is in it.
            fs::write(history_path(&dir.film()), &nothing).unwrap();
            fs::write(dir.film(), &nothing).unwrap();
            let (mut back, look) = open(&dir);
            assert_eq!((look, back.video().name.as_ref()), (Look::New, "trailer"));
            back.save(10).unwrap();
            assert_eq!(open(&dir).1, Look::Same);
        }
        assert!(Store::open(Path::new("nowhere.video.json"), 1).is_err());
    }

    #[test]
    fn a_mistake_in_the_text_changes_nothing() {
        let dir = Folder::new();
        let mut s = new(&dir);
        run(&mut s, &Who::you(), "title_add \"DUSK\" at=0");
        s.save(6).unwrap();
        let good = Arc::clone(s.video());
        swap(&dir.film(), "\"text\": \"DUSK\"", "\"text\": DUSK");
        let broken = fs::read(dir.film()).unwrap();
        let Look::Broken(w) = s.look(7) else { panic!() };
        assert!(w.line > 5, "{w}");
        assert_eq!(s.wrong(), Some(&w));
        assert_eq!(s.look(7), Look::Same, "said once");
        assert!(s.save(7).is_ok() && fs::read(dir.film()).unwrap() == broken, "left alone");
        // Closed and opened: the last good version is there.
        let (mut back, look) = open(&dir);
        assert_eq!(look, Look::Broken(w));
        assert!(unlike(back.video(), &good).is_none());
        // Going on writes the file; what was there is kept beside it.
        run(&mut back, &Who::you(), "marker_add \"Here\" at=10");
        back.save(8).unwrap();
        assert_eq!(back.wrong(), None);
        assert_eq!(fs::read(dir.0.join("trailer.broken.json")).unwrap(), broken);
        let (mut again, look) = open(&dir);
        assert_eq!(look, Look::Same);
        alike(&mut back, &mut again);
        // Mended by hand instead: that is a change like any other.
        swap(&dir.film(), "\"text\": \"DUSK\"", "\"text\": DUSK");
        assert!(matches!(again.look(9), Look::Broken(_)));
        swap(&dir.film(), "\"text\": DUSK", "\"text\": \"DAWN\"");
        assert!(matches!(again.look(9), Look::Changed(_)));
        assert_eq!(again.wrong(), None);
    }

    /// Nobody knows a good version of it: it is empty, and nothing is
    /// written, until somebody has mended the text.
    #[test]
    fn a_mistake_in_a_text_that_nobody_knows() {
        let dir = Folder::new();
        let good = {
            let mut s = new(&dir);
            run(&mut s, &Who::you(), "title_add \"DUSK\" at=0 id=t");
            s.save(6).unwrap();
            fs::read_to_string(dir.film()).unwrap()
        };
        let [film, past] = [dir.0.join("other.video.json"), dir.0.join("other.history.jsonl")];
        let bad = good.replace("\"text\": \"DUSK\"", "\"text\": DUSK");
        let begin = || {
            fs::write(&film, &bad).unwrap();
            let _ = fs::remove_file(&past);
            let (mut s, look) = Store::open(&film, 9).unwrap();
            assert!(matches!(look, Look::Broken(_)) && s.is_blank() && s.is_saved());
            assert_eq!((&*s.video().name, &*s.unread().unwrap().text), ("other", &*bad));
            s.save(9).unwrap();
            assert!(!past.exists() && fs::read_to_string(&film).unwrap() == bad, "left alone");
            s
        };

        // Mended in the file: it begins with that.
        let mut s = begin();
        fs::write(&film, &good).unwrap();
        let Look::Changed(m) = s.look(10) else { panic!() };
        let all =
            |s: &Store| -> Vec<Id> { s.video().main.clips().map(|(_, c)| c.id.clone()).collect() };
        assert!(m.clips == all(&s) && m.clips.contains(&"t".into()));
        assert!(s.wrong().is_none() && !s.is_blank());
        assert_eq!(s.history().steps().count(), 1, "there is nothing to go back to");
        s.save(11).unwrap();
        assert_eq!(Store::open(&film, 12).unwrap().1, Look::Same);

        // Mended here.
        let mut s = begin();
        let text = s.unread().unwrap().text.clone();
        assert_eq!(s.begin(file::read(&good).unwrap().video, 10).clips, all(&s));
        s.mended(&text);
        s.save(11).unwrap();
        assert_eq!(fs::read_to_string(&film).unwrap(), file::write(s.video()));
        assert!(!dir.0.join("other.broken.json").exists(), "it was mended, not given up");
        assert_eq!(Store::open(&film, 12).unwrap().1, Look::Same);

        // Something new is done instead: the text is kept beside it.
        let mut s = begin();
        run(&mut s, &Who::you(), "title_add \"NEW\" at=0");
        s.save(11).unwrap();
        assert!(fs::read_to_string(&film).unwrap().contains("NEW"));
        assert_eq!(fs::read_to_string(dir.0.join("other.broken.json")).unwrap(), bad);
    }

    #[test]
    fn a_text_with_a_mistake_can_be_mended_or_dropped() {
        let dir = Folder::new();
        let mut s = new(&dir);
        run(&mut s, &Who::you(), "title_add \"DUSK\" at=0");
        s.save(6).unwrap();
        let [film, kept] = [dir.film(), dir.0.join("trailer.broken.json")];
        let good = fs::read_to_string(&film).unwrap();
        let spoil = |s: &mut Store, word: &str| {
            swap(&film, "\"text\": \"DUSK\"", &format!("\"text\": {word}"));
            assert!(matches!(s.look(7), Look::Broken(_)));
            assert!(s.is_saved());
        };

        // All of it is there for whoever mends it, and what it was made from.
        spoil(&mut s, "DUSK");
        let u = s.unread().unwrap().clone();
        assert_eq!(*u.text, *fs::read_to_string(&film).unwrap());
        assert_eq!((u.from, Some(&u.why)), (s.history().head(), s.wrong()));
        // Mended to what it was: no step, but the file is right again.
        s.mended(&u.text);
        s.save(8).unwrap();
        assert_eq!((fs::read_to_string(&film).unwrap(), kept.exists()), (good.clone(), false));
        assert!(s.wrong().is_none() && s.is_saved());

        // Another mistake came in since: that one was not mended.
        spoil(&mut s, "DAWN");
        s.mended(&u.text);
        assert!(s.wrong().is_some());
        // Dropped: the video is written again, and the text is kept.
        s.write_again();
        s.save(9).unwrap();
        assert_eq!(fs::read_to_string(&film).unwrap(), good);
        assert!(fs::read_to_string(&kept).unwrap().contains("DAWN"));

        // Taken away: it is written again as well.
        fs::remove_file(&film).unwrap();
        assert_eq!((s.look(10), s.is_saved()), (Look::Gone, true));
        s.write_again();
        s.save(11).unwrap();
        assert_eq!(fs::read_to_string(&film).unwrap(), good);
        assert_eq!((s.look(12), s.history().steps().count()), (Look::Same, 2));
    }

    #[test]
    fn whoever_writes_it_by_hand_does_not_have_to_know_the_files() {
        let dir = Folder::new();
        let into: Arc<LookInto> = Arc::new(|file: &str| match file {
            "boat.mp4" => Ok(Facts { seconds: Some(4.0), picture: Some([640, 360]), sound: false }),
            "sea.wav" => Ok(Facts { seconds: Some(5.0), picture: None, sound: true }),
            _ => Err(format!("There is no file {file}")),
        });
        let open =
            |into: Option<&Arc<LookInto>>| Store::open_with(&dir.film(), into.map(Arc::clone), 9);
        let clip = r#"{ "track": "picture", "source": "boat", "at": 0, "length": 60 }"#;
        let text = format!(
            r#"{{ "format": "bhippi.video/1", "sources": [{{ "id": "boat", "file": "boat.mp4" }}],
            "clips": [{clip}] }}"#
        );
        fs::write(dir.film(), &text).unwrap();
        let (mut s, look) = open(Some(&into)).unwrap();
        assert_eq!((look, s.is_saved()), (Look::New, false));
        assert_eq!(s.video().main.count(), 1);
        s.save(9).unwrap();
        let written = fs::read_to_string(dir.film()).unwrap();
        assert!(written.contains(r#""seconds": 4, "picture": [640, 360]"#), "{written}");
        assert_eq!(open(None).unwrap().1, Look::Same);

        // More of it while it is open here.
        let boat = written.lines().find(|l| l.contains("boat.mp4")).unwrap();
        let sea = |file: &str| {
            let more = format!("{boat},\n    {{ \"id\": \"sea\", \"file\": \"{file}\" }}");
            fs::write(dir.film(), written.replace(boat, &more)).unwrap();
        };
        // Longer than the right one: two writes in the same moment look alike
        // when they are as long.
        sea("ocean.wav");
        let Look::Broken(w) = s.look(10) else { panic!() };
        assert_eq!(w.message, "There is no file ocean.wav");
        sea("sea.wav");
        assert!(matches!(s.look(11), Look::Changed(_)));
        assert!(!s.is_saved());
        s.save(12).unwrap();
        assert!(fs::read_to_string(dir.film()).unwrap().contains(r#""seconds": 5, "sound": true"#));
        assert_eq!(s.look(13), Look::Same);
    }

    #[test]
    fn a_history_that_is_broken_or_not_ours_is_kept_beside() {
        let dir = Folder::new();
        let mut s = new(&dir);
        run(&mut s, &Who::you(), "title_add \"DUSK\" at=0");
        s.save(6).unwrap();
        let path = history_path(&dir.film());
        let good = fs::read_to_string(&path).unwrap();
        for bad in [
            good.replace("\"step\":1", "\"step\":one"),
            good.replace("DUSK", "DAWN"),
            good.lines().filter(|l| !l.contains("\"step\":0")).map(|l| format!("{l}\n")).collect(),
            "<<<<<<< HEAD\n".to_string() + &good,
            "no history\n".to_string(),
        ] {
            fs::write(&path, &bad).unwrap();
            let (mut back, look) = open(&dir);
            assert_eq!(look, Look::New, "{bad}");
            assert!(unlike(back.video(), s.video()).is_none(), "the video itself is there");
            back.save(7).unwrap();
            let old = dir.0.join("trailer.history.old.jsonl");
            assert_eq!(fs::read_to_string(&old).unwrap(), bad);
            fs::remove_file(old).unwrap();
        }
        // Another Bhippi wrote it while it is open here.
        let (mut back, _) = open(&dir);
        fs::write(&path, good + "{\"go\":0}\n").unwrap();
        run(&mut back, &Who::you(), "marker_add \"Here\" at=10");
        back.save(8).unwrap();
        assert!(back.is_saved());
        assert!(dir.0.join("trailer.history.old.jsonl").exists());
        let (mut again, look) = open(&dir);
        assert_eq!(look, Look::Same);
        alike(&mut back, &mut again);
    }

    #[test]
    fn a_slider_that_moves_on_while_it_is_written() {
        let dir = Folder::new();
        let mut s = new(&dir);
        let slide = |s: &mut Store, v: f64, time: i64| {
            let text = format!("clip_set lake opacity={v}");
            s.history_mut().run(&Who::you(), &At(0), &text, Some("lake opacity"), time).unwrap();
        };
        slide(&mut s, 0.1, 100);
        let job = s.job().unwrap();
        assert!(s.job().is_none(), "one at a time");
        slide(&mut s, 0.2, 200);
        s.done(job.run()).unwrap();
        assert!(!s.is_saved());
        s.save(201).unwrap();
        slide(&mut s, 0.3, 300);
        s.save(301).unwrap();
        assert_eq!(s.history().steps().count(), 2);
        let (mut back, look) = open(&dir);
        assert_eq!(look, Look::Same);
        alike(&mut s, &mut back);
    }

    /// An older version wrote the same thing in other words.
    #[test]
    fn a_text_that_would_be_written_differently_now() {
        let dir = Folder::new();
        let mut s = Store::create(&dir.film(), (*film()).clone(), 5);
        run(&mut s, &Who::you(), "marker_add \"Here\" at=10");
        let mut made = String::new();
        let mut job = s.job().unwrap();
        let _ = writeln!(made, "{{\"history\":\"{FORMAT}\"}}");
        let text = file::write(&s.history.at(0).unwrap()).replace("\"at\": 0,", "\"at\":    0,");
        let (first, second) = (job.steps[0].0.clone(), job.steps[1].0.clone());
        write_step(&mut made, &first, &Patch::between("", &text), true, hash(&text), 9);
        let new =
            file::write(second.video.as_ref().unwrap()).replace("\"at\": 0,", "\"at\":    0,");
        write_step(&mut made, &second, &Patch::between(&text, &new), false, hash(&new), 9);
        let _ = writeln!(made, "{{\"saved\":1,\"hash\":\"{:016x}\"}}", hash(&new));
        fs::write(dir.film(), &new).unwrap();
        fs::write(history_path(&dir.film()), made).unwrap();
        job.steps.clear();
        let (mut back, look) = open(&dir);
        assert_eq!(look, Look::Same);
        alike(&mut s, &mut back);
        run(&mut back, &Who::you(), "marker_add \"There\" at=20");
        run(&mut back, &Who::you(), "marker_add \"Over there\" at=30");
        back.save(9).unwrap();
        let whole: Vec<bool> = back.history.steps().map(|s| s.whole).collect();
        assert_eq!(whole, [true, false, true, false]);
        let (mut again, look) = open(&dir);
        assert_eq!(look, Look::Same);
        alike(&mut back, &mut again);
    }

    #[test]
    fn a_very_long_history_loses_its_oldest_steps() {
        let dir = Folder::new();
        let mut s = new(&dir);
        for i in 0..40 {
            run(&mut s, &Who::you(), &format!("marker_add \"{i}\" at={i}"));
        }
        s.save(6).unwrap();
        let now = Arc::clone(s.video());
        assert!(s.history.begin_at(30));
        s.lines.len = None;
        s.save(7).unwrap();
        let (mut back, look) = open(&dir);
        assert_eq!(look, Look::Same);
        assert!(unlike(back.video(), &now).is_none());
        alike(&mut s, &mut back);
        assert_eq!(back.history().steps().count(), 11);
        assert_eq!(back.history().path().last().map(|s| s.id), Some(30));
        assert_eq!(dir.names(), ["trailer.history.jsonl", "trailer.video.json"]);
    }

    /// Three writers by chance; saved, closed and opened now and then.
    #[test]
    fn saved_and_opened_by_chance() {
        for seed in rounds(12) {
            let mut d = Dice(seed.wrapping_mul(0xD6E8_FEB8_6659_FD93));
            let dir = Folder::new();
            let mut s = Store::create(&dir.film(), (*empty()).clone(), 0);
            let who = [Who::you(), venus(), Who::new("chat-2/mars", "Mars")];
            for i in 0..60 {
                let who = &who[d.to(3)];
                match d.to(12) {
                    0 | 1 => drop(s.history_mut().undo(who, i)),
                    2 => drop(s.history_mut().redo(who, i)),
                    3 => {
                        let ids: Vec<StepId> = s.history().steps().map(|s| s.id).collect();
                        s.history_mut().go(ids[d.to(ids.len())]).unwrap();
                    }
                    4 | 5 => drop(s.save(i).unwrap()),
                    6 if s.is_saved() => {
                        let (mut back, look) = open(&dir);
                        assert_eq!(look, Look::Same, "seed {seed}, {i}");
                        alike(&mut s, &mut back);
                        s = back;
                    }
                    _ => {
                        let text = by_chance(&mut d, s.video());
                        let _ = s.history_mut().run(who, &At(d.to(600) as i64), &text, None, i);
                    }
                }
            }
            s.save(99).unwrap();
            let (mut back, look) = open(&dir);
            assert_eq!(look, Look::Same, "seed {seed}");
            alike(&mut s, &mut back);
        }
    }

    #[test]
    fn a_big_video_with_many_steps_opens_quickly() {
        let dir = Folder::new();
        let mut s = Store::create(&dir.film(), (*many()).clone(), 0);
        for i in 0..300 {
            run(&mut s, &Who::you(), &format!("marker_add \"{i}\" at={i}"));
        }
        let t = Instant::now();
        s.save(1).unwrap();
        let saved = t.elapsed();
        let t = Instant::now();
        run(&mut s, &Who::you(), "marker_add \"one more\" at=5");
        let job = s.job().unwrap();
        let before = t.elapsed();
        s.done(job.run()).unwrap();
        let one = t.elapsed();
        let t = Instant::now();
        let (mut back, look) = open(&dir);
        let opened = t.elapsed();
        assert_eq!(look, Look::Same);
        let t = Instant::now();
        back.history_mut().undo(&Who::you(), 2).unwrap().unwrap();
        eprintln!(
            "{} clips: 300 steps written in {saved:?}, one step in {one:?} (of it {before:?} before the job), opened in {opened:?}, first undo in {:?}, history {} kB",
            s.history().video().tally().clips,
            t.elapsed(),
            fs::metadata(history_path(&dir.film())).unwrap().len() / 1000
        );
    }
}
