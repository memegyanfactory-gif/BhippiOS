//! One way to read every kind of film: the picture that is shown at a time,
//! or one after the other.
//!
//! Windows reads what it can (H.264, VP9, and HEVC and AV1 when their Store
//! extensions are there), FFmpeg the rest when it is installed, `image`
//! stills and GIFs. Whichever it is, [`Film::at`] gives exactly the picture
//! that is on the screen at that moment, also when they come unevenly.

mod ffmpeg;
#[cfg(windows)]
mod mf;
#[cfg(windows)]
mod shared;
mod still;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use bhippi_geom::CommandError;
use serde::{Deserialize, Serialize};

use crate::picture::Picture;
use crate::table::{self, Table};
use crate::{sound, ticks};

pub use ffmpeg::ffmpeg;
pub(crate) use ffmpeg::{ONLY, command, input, sound_of};
#[cfg(windows)]
pub(crate) use mf::{begin, long, sound_said};
#[cfg(windows)]
pub(crate) use shared::reader as shared_reader;
pub use still::is_picture;

/// What is in a file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Facts {
    pub kind: Kind,
    /// As it is shown: upright, with square pixels.
    pub size: [u32; 2],
    /// Pictures a second, as most of them come.
    pub rate: f64,
    /// They do not come evenly (many phones do this).
    pub uneven: bool,
    /// How many there are, when the file says so.
    pub pictures: Option<u32>,
    /// How long it is, in [`ticks`].
    pub end: i64,
    /// `H.264`, `HEVC`…
    pub codec: String,
    /// Bits for each colour.
    pub bits: u8,
    pub sound: Option<SoundFacts>,
    pub by: By,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Film,
    /// One picture, for as long as wanted.
    Still,
    /// No picture at all.
    Sound,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SoundFacts {
    pub codec: String,
    pub rate: u32,
    pub channels: u32,
}

/// Who reads the pictures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum By {
    Windows,
    Ffmpeg,
    Bhippi,
}

/// Something is wrong with a file, in the shape every command uses.
pub(crate) fn trouble(
    code: &'static str,
    path: &Path,
    message: impl Into<String>,
    fix: impl Into<String>,
) -> CommandError {
    CommandError {
        code,
        location: name_of(path),
        message: message.into(),
        did_you_mean: Vec::new(),
        fix: fix.into(),
    }
}

pub(crate) fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

/// So much was read by this process: films opened, jumps to another place in
/// them, and pictures unpacked. To see where time goes.
pub static READ: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

fn count(what: usize) {
    READ[what].fetch_add(1, Ordering::Relaxed);
}

/// A picture as its reader holds it. Most are only passed on the way to
/// another one, so their pixels are not touched before they are wanted.
pub(crate) trait Held: Send + Sync {
    /// Lends it to `look`: its pixels may lie in the reader's own memory.
    fn show(&self, look: &mut dyn FnMut(&Picture)) -> Result<(), CommandError>;

    /// It lies in the graphics card's memory, where it can be drawn with.
    #[cfg(windows)]
    fn stays(&self) -> Option<&crate::card::Stays> {
        None
    }

    fn is_there(&self) -> bool {
        #[cfg(windows)]
        return self.stays().is_some();
        #[cfg(not(windows))]
        false
    }
}

impl dyn Held + '_ {
    pub fn with<T>(&self, look: impl FnOnce(&Picture) -> T) -> Result<T, CommandError> {
        let (mut look, mut out) = (Some(look), None);
        self.show(&mut |p| out = look.take().map(|look| look(p)))?;
        out.ok_or_else(|| trouble("damaged", Path::new("the film"), "One picture is damaged.", ""))
    }

    pub fn picture(&self) -> Result<Picture<'static>, CommandError> {
        self.with(|p| p.owned())
    }
}

/// A picture and when it is shown; nothing at the end.
pub(crate) type Shown = Result<Option<(i64, Arc<dyn Held>)>, CommandError>;

/// What each reader has to be able to do.
trait Frames: Send {
    /// To a picture that can be read by itself, at or before this time.
    fn go(&mut self, at: i64) -> Result<(), CommandError>;
    /// The next one in the order they are shown, with its time.
    fn next(&mut self) -> Shown;
    /// The graphics card reads it.
    fn by_chip(&self) -> bool {
        false
    }
    /// Its pictures come at this size, held upright. None: as large as the
    /// file has them.
    fn gives(&self) -> Option<[u32; 2]> {
        None
    }
    /// So many pictures it reads in the time it takes to go somewhere else.
    fn jump(&self) -> usize {
        8
    }
}

/// When pictures are shown and which can be read by themselves.
#[derive(Debug, Clone, Default)]
struct Times {
    at: Vec<i64>,
    keys: Vec<u32>,
}

pub struct Film {
    pub path: PathBuf,
    pub facts: Facts,
    frames: Box<dyn Frames>,
    times: Option<Times>,
    /// The picture at this moment and the one after it.
    now: Option<(i64, Arc<dyn Held>)>,
    ahead: Option<(i64, Arc<dyn Held>)>,
    ended: bool,
    /// How far a time may lie before its picture and still mean it: files
    /// that count in thousandths of a second are off by half of one.
    slack: i64,
    /// It was told to go there, and gave nothing since.
    jumped: Option<i64>,
    /// So often it went somewhere else instead of reading on.
    pub(crate) jumps: u32,
}

/// When the pictures of a film begin, for whoever does not hold the film.
#[derive(Debug, Clone)]
pub(crate) struct Begins {
    all: Arc<[i64]>,
    slack: i64,
}

impl Begins {
    /// Which picture is shown at this time.
    pub fn index(&self, at: i64) -> usize {
        self.all.partition_point(|x| *x <= at + self.slack).saturating_sub(1)
    }

    /// When this one begins.
    pub fn time(&self, i: usize) -> Option<i64> {
        self.all.get(i).copied()
    }
}

/// From so many pixels on the graphics card reads a film faster than the
/// processor does, although every picture has to be fetched from there.
pub const LARGE: u64 = 1_600 * 900;

/// Which films the graphics card reads, and where their pictures go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chip {
    /// Those with at least so many pixels: see [`LARGE`].
    pub from: u64,
    /// They stay in its memory, for whoever draws with it. Otherwise they are
    /// fetched as soon as they are ready.
    pub stays: bool,
}

impl Chip {
    /// The processor reads all of them.
    pub const NONE: Self = Self { from: u64::MAX, stays: false };
    /// It reads the large ones, for the processor.
    pub const LARGE: Self = Self { from: LARGE, stays: false };
}

/// With no list of times: read on for so long instead of going there.
const NEAR: i64 = ticks::SECOND;

impl Film {
    /// Opens it with whoever can read it. A sound has no pictures: see
    /// [`look`].
    pub fn open(path: &Path) -> Result<Self, CommandError> {
        Self::open_for(path, &|f| f.size)
    }

    /// The same when its pictures are only wanted at another size: a reader
    /// that can make them smaller by itself gives them like that.
    pub fn open_for(path: &Path, size: &dyn Fn(&Facts) -> [u32; 2]) -> Result<Self, CommandError> {
        Self::open_with(path, size, Chip::NONE)
    }

    /// The same, but the graphics card may read it. The processor is left to
    /// others then.
    pub fn open_with(
        path: &Path,
        size: &dyn Fn(&Facts) -> [u32; 2],
        chip: Chip,
    ) -> Result<Self, CommandError> {
        exists(path)?;
        if still::is_picture(path) {
            return Ok(Self::new(path, still::open(path)?));
        }
        if is_sound(path) {
            return Err(trouble("no_picture", path, "There is only sound in it.", ""));
        }
        // Its own tables first: they know the exact times.
        let table = table::read(path).ok().flatten();
        let through = || Self::new(path, ffmpeg::open(path, size)?).tried();
        // What can be seen through is black in Windows' reader.
        if table.as_ref().and_then(|t| t.video.as_ref()).is_some_and(|v| v.clear)
            && let Ok(f) = through()
        {
            return Ok(f);
        }
        let system = || Self::system(path, table.as_ref(), chip);
        if table.is_none() && !is_windows(path) {
            return through().or_else(|e| system().map_err(|_| e));
        }
        system().or_else(|e| match through() {
            // Without FFmpeg the first reader knows better what is missing.
            Err(f) if f.code == "no_ffmpeg" => Err(e),
            f => f,
        })
    }

    #[cfg(windows)]
    fn system(path: &Path, table: Option<&Table>, chip: Chip) -> Result<Self, CommandError> {
        let open = |chip| Self::new(path, mf::open(path, table, chip)?).tried();
        // What the card cannot read the processor may.
        if chip == Chip::NONE { open(chip) } else { open(chip).or_else(|_| open(Chip::NONE)) }
    }

    #[cfg(not(windows))]
    fn system(path: &Path, _: Option<&Table>, _: Chip) -> Result<Self, CommandError> {
        Err(trouble("cannot_read", path, "This kind of film cannot be read here.", ""))
    }

    /// A picture that moves, whatever its name says.
    pub(crate) fn moving(path: &Path) -> Result<Self, CommandError> {
        Ok(Self::new(path, still::usual(path)?))
    }

    /// Opened by this reader and no other.
    #[doc(hidden)]
    pub fn open_by(path: &Path, by: By) -> Result<Self, CommandError> {
        match by {
            By::Windows => {
                Self::system(path, table::read(path).ok().flatten().as_ref(), Chip::NONE)
            }
            By::Ffmpeg => Self::new(path, ffmpeg::open(path, &|f| f.size)?).tried(),
            By::Bhippi => Self::new(path, still::open(path)?).tried(),
        }
    }

    fn new(path: &Path, open: Open) -> Self {
        count(0);
        let gap = ticks::from_seconds(1.0 / open.facts.rate.max(1.0));
        Self {
            path: path.to_path_buf(),
            facts: open.facts,
            frames: open.frames,
            times: open.times,
            now: None,
            ahead: None,
            ended: false,
            slack: (gap / 4).min(ticks::of(11, 10_000)),
            jumped: None,
            jumps: 0,
        }
    }

    /// The graphics card reads it.
    pub fn by_chip(&self) -> bool {
        self.frames.by_chip()
    }

    /// The size its pictures come at, held upright.
    pub(crate) fn gives(&self) -> [u32; 2] {
        self.frames.gives().unwrap_or(self.facts.size)
    }

    /// Some files open and then give no picture. Better to know now.
    fn tried(mut self) -> Result<Self, CommandError> {
        match self.held(0, &|| false)? {
            // To fetch one from the card takes long, and says no more.
            Some((_, held)) if held.is_there() => Ok(self),
            Some((_, held)) => held.with(|_| self),
            None => Err(trouble(
                "no_picture",
                &self.path,
                "There is no picture in it.",
                "Check that it is a video and not cut short.",
            )),
        }
    }

    /// The picture shown at this time, and when it begins. Before the first
    /// one it is the first, after the end the last.
    pub fn at(&mut self, at: i64) -> Result<Option<(i64, Picture<'static>)>, CommandError> {
        self.find(at, &|| false)?;
        let Some((at, held)) = &self.now else { return Ok(None) };
        Ok(Some((*at, held.picture()?)))
    }

    /// The same without copying its pixels yet, and given up as soon as
    /// `stop` says so: then it is the one that was reached.
    pub(crate) fn held(&mut self, at: i64, stop: &dyn Fn() -> bool) -> Shown {
        self.find(at, stop)?;
        Ok(self.now.clone())
    }

    /// When the closest one begins that can be read by itself, at or before
    /// this time. None when the file does not say it.
    pub(crate) fn key_at(&self, at: i64) -> Option<i64> {
        let t = self.times.as_ref()?;
        let want = t.at.partition_point(|x| *x <= at + self.slack).saturating_sub(1);
        let key = t.keys.partition_point(|k| *k as usize <= want).checked_sub(1)?;
        t.at.get(t.keys[key] as usize).copied()
    }

    /// The closest one that can be read by itself, at or before this time.
    pub(crate) fn key(&mut self, at: i64) -> Shown {
        let known = self.key_at(at);
        if let (Some(k), Some((at, _))) = (known, &self.now)
            && k == *at
        {
            return Ok(self.now.clone());
        }
        (self.now, self.ahead, self.ended) = (None, None, false);
        self.go(known.unwrap_or(at))?;
        self.now = self.read()?;
        self.ended = self.now.is_none();
        Ok(self.now.clone())
    }

    /// Which picture is shown at this time, when it begins and when the next
    /// one does. None when the file does not say it for all of them.
    pub(crate) fn span(&self, at: i64) -> Option<(usize, i64, i64)> {
        let all = &self.times.as_ref()?.at;
        let i = all.partition_point(|x| *x <= at + self.slack).saturating_sub(1);
        Some((i, *all.get(i)?, all.get(i + 1).copied().unwrap_or(i64::MAX)))
    }

    /// When each picture begins, when the file says it for all of them.
    pub(crate) fn all_times(&self) -> Option<&[i64]> {
        self.times.as_ref().map(|t| &*t.at)
    }

    pub(crate) fn begins(&self) -> Option<Begins> {
        let all = self.all_times().filter(|t| !t.is_empty())?;
        Some(Begins { all: all.into(), slack: self.slack })
    }

    /// When the picture begins that was given last.
    pub(crate) fn place(&self) -> Option<i64> {
        self.now.as_ref().map(|n| n.0)
    }

    /// The one after the last one given; the first at the beginning.
    pub fn step(&mut self) -> Result<Option<(i64, Picture<'static>)>, CommandError> {
        let Some((at, held)) = self.pass()? else { return Ok(None) };
        Ok(Some((at, held.picture()?)))
    }

    /// The same, without copying its pixels yet.
    pub(crate) fn pass(&mut self) -> Shown {
        let next = match self.ahead.take() {
            Some(n) => Some(n),
            None if self.ended => None,
            None => self.read()?,
        };
        let Some((at, held)) = next else {
            self.ended = true;
            return Ok(None);
        };
        self.now = Some((at, held.clone()));
        Ok(Some((at, held)))
    }

    fn go(&mut self, at: i64) -> Result<(), CommandError> {
        count(1);
        self.jumps += 1;
        self.jumped = Some(at);
        self.frames.go(at)
    }

    /// The next picture that belongs to the film. A film that was cut without
    /// writing it again has more in front and after.
    fn read(&mut self) -> Shown {
        let mut jumped = self.jumped.take();
        loop {
            count(2);
            let next = self.frames.next()?;
            let (Some((at, held)), Some(t)) = (&next, &self.times) else { return Ok(next) };
            // On a busy PC Windows sometimes begins one picture too late.
            if let Some(to) = jumped.take()
                && t.at.first().is_some_and(|first| *first <= to)
                && *at > to + self.slack
            {
                self.frames.go(to)?;
                continue;
            }
            match (t.at.first(), t.at.last()) {
                (Some(first), _) if *at < first - self.slack => {}
                (_, Some(last)) if *at > last + self.slack => return Ok(None),
                // The list is exact, the reader may have rounded.
                (Some(_), _) => return Ok(Some((t.at[nearest(&t.at, *at)], held.clone()))),
                _ => return Ok(next),
            }
        }
    }

    /// Back to the beginning, for [`Film::step`].
    pub fn rewind(&mut self) -> Result<(), CommandError> {
        (self.now, self.ahead, self.ended) = (None, None, false);
        self.go(0)
    }

    fn find(&mut self, at: i64, stop: &dyn Fn() -> bool) -> Result<(), CommandError> {
        match self.times.as_ref().filter(|t| !t.at.is_empty()) {
            Some(t) => {
                let want = t.at.partition_point(|x| *x <= at + self.slack).saturating_sub(1);
                self.known(want, stop)
            }
            None => self.unknown(at + self.slack, stop),
        }
    }

    /// The times are known: exactly this one, with nothing read after it.
    fn known(&mut self, want: usize, stop: &dyn Fn() -> bool) -> Result<(), CommandError> {
        let Some(t) = &self.times else { return Ok(()) };
        let here = self.now.as_ref().map(|(at, _)| nearest(&t.at, *at));
        if here == Some(want) {
            return Ok(());
        }
        let key = t.keys.partition_point(|k| *k as usize <= want);
        let key = key.checked_sub(1).map_or(0, |i| t.keys[i] as usize);
        let far = self.frames.jump();
        if here.is_none_or(|h| h > want || h + far < key) || self.ended {
            // To the picture itself: the reader finds the way to it.
            let to = t.at[want];
            (self.now, self.ahead, self.ended) = (None, None, false);
            self.go(to)?;
        }
        loop {
            let next = match self.ahead.take() {
                Some(n) => Some(n),
                None => self.read()?,
            };
            let Some(next) = next else {
                self.ended = true;
                return Ok(());
            };
            let i = self.times.as_ref().map_or(0, |t| nearest(&t.at, next.0));
            // A damaged file may leave some out: then the one before stays.
            if i > want && self.now.is_some() {
                self.ahead = Some(next);
                return Ok(());
            }
            self.now = Some(next);
            if i >= want || stop() {
                return Ok(());
            }
        }
    }

    /// The times are not known: read until the next one is too late.
    fn unknown(&mut self, at: i64, stop: &dyn Fn() -> bool) -> Result<(), CommandError> {
        let from = self.now.as_ref().map(|n| n.0);
        if from.is_some_and(|f| at < f || (at - f > NEAR && !self.ended)) {
            (self.now, self.ahead, self.ended) = (None, None, false);
            self.go(at)?;
        }
        while !self.ended {
            if self.ahead.is_none() {
                self.ahead = self.read()?;
            }
            match &self.ahead {
                None => self.ended = true,
                Some((next, _)) if *next > at && self.now.is_some() => break,
                Some(_) => self.now = self.ahead.take(),
            }
            if self.now.is_some() && stop() {
                break;
            }
        }
        Ok(())
    }
}

/// Which of these is closest.
fn nearest(times: &[i64], at: i64) -> usize {
    let i = times.partition_point(|t| *t < at);
    let close = |i: usize| times.get(i).map_or(i64::MAX, |t| t.abs_diff(at) as i64);
    if i > 0 && close(i - 1) <= close(i) { i - 1 } else { i.min(times.len().saturating_sub(1)) }
}

/// A file that was opened.
struct Open {
    facts: Facts,
    frames: Box<dyn Frames>,
    times: Option<Times>,
}

/// What files with nothing but sound are called.
pub use bhippi_protocol::SOUND_EXTENSIONS as SOUNDS;

/// Whether a file with this name holds nothing but sound.
pub fn is_sound(path: &Path) -> bool {
    let end = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    SOUNDS.contains(&end.as_str())
}

/// What is in a file, without keeping it open.
pub fn look(path: &Path) -> Result<Facts, CommandError> {
    match Film::open(path) {
        Ok(f) => Ok(f.facts),
        Err(e) if e.code == "no_picture" => sound::look(path).map_err(|_| e),
        Err(e) => Err(e),
    }
}

/// Whether this kind of film is one of Windows' own. In all others that are
/// not known here it does not jump exactly, and counts from anywhere.
pub(crate) fn is_windows(path: &Path) -> bool {
    let end = path.extension().unwrap_or_default();
    ["wmv", "asf"].iter().any(|e| end.eq_ignore_ascii_case(e))
}

fn exists(path: &Path) -> Result<(), CommandError> {
    match std::fs::metadata(path) {
        Ok(m) if m.is_file() && m.len() > 0 => Ok(()),
        Ok(m) if m.is_file() => Err(trouble(
            "empty_file",
            path,
            "The file is empty.",
            "Copy it again from where it came.",
        )),
        Ok(_) => Err(trouble("not_a_file", path, "This is a folder.", "Choose a file in it.")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(trouble(
            "missing_file",
            path,
            "The file is not there any more.",
            "Find it again, or put it back.",
        )),
        Err(e) => Err(trouble("cannot_open", path, format!("It cannot be opened: {e}."), "")),
    }
}

/// The usual distance of pictures, and whether they keep to it.
fn pace(times: &[i64]) -> Option<(f64, bool)> {
    let mut gaps: Vec<i64> = times.windows(2).map(|w| w[1] - w[0]).filter(|g| *g > 0).collect();
    if gaps.is_empty() {
        return None;
    }
    let mid = gaps.len() / 2;
    let usual = *gaps.select_nth_unstable(mid).1;
    let many = |g: i64| (g as f64 / usual as f64).round().max(1.0);
    // A file that counts in thousandths rounds: that is not uneven yet.
    let off = |g: &&i64| (**g - usual).abs() > (usual / 10).max(ticks::of(15, 10_000));
    let uneven = gaps.iter().filter(off).count() * 50 > gaps.len();
    // Many even ones together say it more exactly than one.
    let rate = if uneven {
        ticks::SECOND as f64 / usual as f64
    } else {
        // Where one is missing, there is room for two.
        let n: f64 = gaps.iter().map(|g| many(*g)).sum();
        ticks::SECOND as f64 * n / (times.last()? - times.first()?) as f64
    };
    Some((rate, uneven))
}

/// The size with square pixels, upright. Even, as every encoder wants it.
fn square([w, h]: [u32; 2], par: f64, turn: u8) -> [u32; 2] {
    let (mut w, mut h) = (f64::from(w), f64::from(h));
    // The longer way: nothing gets lost.
    if (par - 1.0).abs() > 0.004 {
        if par > 1.0 { w *= par } else { h /= par }
    }
    let size =
        [w, h].map(|n| if n.fract() == 0.0 { n as u32 } else { (n / 2.0).round() as u32 * 2 });
    if turn % 2 == 1 { [size[1], size[0]] } else { size }
}

/// The usual names of codecs.
pub(crate) fn codec(short: &str) -> String {
    match short.to_ascii_lowercase().as_str() {
        "h264" | "avc1" | "avc3" => "H.264",
        "hevc" | "hvc1" | "hev1" | "h265" => "HEVC",
        "av1" | "av01" => "AV1",
        "vp09" | "vp9" | "vp90" => "VP9",
        "vp08" | "vp8" | "vp80" => "VP8",
        "mp4v" | "mpeg4" => "MPEG-4",
        "mpeg2video" | "mpg2" => "MPEG-2",
        "wmv3" | "wvc1" | "wmv1" | "wmv2" => "WMV",
        "prores" | "apch" | "apcn" | "apcs" | "apco" | "ap4h" | "ap4x" => "ProRes",
        "dnxhd" | "avdn" | "avdh" => "DNxHR",
        "mjpeg" | "mjpg" | "jpeg" => "Motion JPEG",
        "mp4a" | "aac" => "AAC",
        "opus" => "Opus",
        "vorbis" => "Vorbis",
        "mp3" => "MP3",
        "flac" | "fla" => "FLAC",
        "alac" => "ALAC",
        "ac3" | "ac-3" => "AC-3",
        "eac3" | "ec-3" => "E-AC-3",
        "wma" | "wmav2" | "wmapro" => "WMA",
        s if s.starts_with("pcm_") => "PCM",
        "sowt" | "twos" | "lpcm" | "in24" | "fl32" | "pcm" => "PCM",
        _ => return short.to_uppercase(),
    }
    .into()
}

#[cfg(test)]
mod tests;
