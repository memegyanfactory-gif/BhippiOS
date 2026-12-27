//! What is known of the films, pictures and sounds in a video: where they
//! are, how far their copies are, and what can be shown of them by now.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use async_channel::Receiver;
use bhippi_film::reader;
use bhippi_film::ticks;
use bhippi_film::work::{self, Job, State};
use bhippi_video::doc::Facts;
use bhippi_video::file::LookInto;

use crate::copies::{self, Need};
use crate::strip::Reel;

/// One file of the video.
pub struct Footage {
    pub path: PathBuf,
    /// Cannot be found.
    pub missing: bool,
    /// Cannot be read, and why.
    pub broken: Option<Arc<str>>,
    /// So much of its copy is made. None: nothing is being made.
    pub copying: Option<f32>,
    pub reel: Reel,
    /// A clip shows it, so all of it is copied.
    pub(super) used: bool,
    pub(super) need: Option<Need>,
}

/// What was found out about a file, away from the thread that draws.
pub(super) struct Found {
    pub missing: bool,
    pub need: Option<Need>,
    pub state: Option<State>,
    pub reel: Reel,
}

impl Footage {
    pub(super) fn new(path: PathBuf) -> Self {
        Self {
            path,
            missing: false,
            broken: None,
            copying: None,
            reel: Reel::default(),
            used: false,
            need: None,
        }
    }

    /// Takes note of how far something is. True: there may be more to read.
    pub(super) fn hear(&mut self, kind: work::Kind, state: &State) -> bool {
        match (kind, state) {
            (_, State::Failed(why)) => {
                self.copying = None;
                if kind == work::Kind::Copy || !self.used {
                    self.broken = Some(why.message.as_str().into());
                }
                false
            }
            (work::Kind::Look, State::Done(_)) => true,
            (work::Kind::Copy, State::Done(_)) => {
                (self.copying, self.broken) = (None, None);
                true
            }
            (work::Kind::Copy, State::Waiting) => {
                self.copying = Some(0.0);
                false
            }
            (work::Kind::Copy, State::Working { part, sound }) => {
                self.copying = Some(*part);
                // Its wave comes long before its pictures.
                *sound && self.reel.waves.is_none()
            }
            _ => false,
        }
    }
}

/// Looks at a file and has made of it what is not there. Reads the disk.
pub(super) fn find(path: PathBuf, copies: PathBuf, whole: bool) -> Found {
    if !path.exists() {
        return Found { missing: true, need: None, state: None, reel: Reel::default() };
    }
    let job = |kind| Job { kind, path: path.clone(), copies: copies.clone() };
    // A few pictures first: a copy of a long film takes its time.
    let look = copies::want(&job(work::Kind::Look));
    let copy = (whole && copies::room(&copies)).then(|| Need::new(job(work::Kind::Copy)));
    let (need, state) = match copy {
        Some((need, state)) => (Some(need), Some(state)),
        None => (None, (!whole).then_some(look)),
    };
    Found { missing: false, need, state, reel: read(&path, &copies) }
}

/// What there is of its copies by now. Reads the disk.
pub(super) fn read(path: &Path, copies: &Path) -> Reel {
    work::entry(copies, path).map(|e| Reel::open(&e)).unwrap_or_default()
}

/// A look into a file in the process that makes copies, so that a damaged one
/// takes nothing else down.
struct Asked {
    job: Job,
    state: State,
    news: Receiver<(Job, State)>,
}

impl Asked {
    fn new(path: PathBuf, copies: PathBuf) -> Self {
        let news = copies::watch();
        let job = Job { kind: work::Kind::Look, path, copies };
        Self { state: copies::want(&job), job, news }
    }

    /// None: it is not over yet.
    fn said(&self) -> Option<Result<Facts, String>> {
        match &self.state {
            State::Done(facts) => Some(Ok(known(facts))),
            State::Failed(why) => Some(Err(why.message.clone())),
            _ => None,
        }
    }

    fn hears(&mut self, (job, state): (Job, State)) {
        if job == self.job {
            self.state = state;
        }
    }
}

const NOBODY: &str = "It could not be looked at.";

/// What is in a file, once it was looked into.
pub(super) async fn facts(path: PathBuf, copies: PathBuf) -> Result<Facts, String> {
    if !path.is_file() {
        return Err("There is no such file.".into());
    }
    let mut asked = Asked::new(path, copies);
    loop {
        if let Some(said) = asked.said() {
            return said;
        }
        asked.hears(asked.news.recv().await.map_err(|_| NOBODY)?);
    }
}

/// Looks into the files that somebody names in the text of a video in `base`.
/// Whoever asks waits for it, so never on the thread that draws.
pub(super) fn looks_into(base: &Path, copies: &Path) -> Arc<LookInto> {
    let (base, copies) = (base.to_path_buf(), copies.to_path_buf());
    Arc::new(move |written| {
        let path = there(&base, written);
        if !path.is_file() {
            return Err(format!("There is no file {written}"));
        }
        let mut asked = Asked::new(path, copies.clone());
        loop {
            if let Some(said) = asked.said() {
                return said.map_err(|why| format!("{written} cannot be used. {why}"));
            }
            asked.hears(asked.news.recv_blocking().map_err(|_| NOBODY)?);
        }
    })
}

/// As the video keeps it.
fn known(f: &reader::Facts) -> Facts {
    let still = f.kind == reader::Kind::Still;
    Facts {
        seconds: (!still).then(|| ticks::seconds(f.end)),
        picture: (f.kind != reader::Kind::Sound).then_some(f.size),
        sound: f.sound.is_some(),
    }
}

/// How a file is written in a video that lies in `base`: from there on, with
/// `/`, so that the folder can be moved. One on another disk by its whole path.
pub fn written(base: &Path, path: &Path) -> String {
    let (from, to): (Vec<_>, Vec<_>) = (parts(base), parts(path));
    let same = from.iter().zip(&to).take_while(|(a, b)| alike(a, b)).count();
    if same == 0 {
        return path.to_string_lossy().replace('\\', "/");
    }
    let up = std::iter::repeat_n("..".to_string(), from.len() - same);
    let down = to[same..].iter().map(|c| c.as_os_str().to_string_lossy().into_owned());
    up.chain(down).collect::<Vec<_>>().join("/")
}

fn parts(path: &Path) -> Vec<Component<'_>> {
    path.components().filter(|c| !matches!(c, Component::RootDir | Component::CurDir)).collect()
}

/// Windows does not care about large and small letters in names.
fn alike(a: &Component, b: &Component) -> bool {
    let text = |c: &Component| c.as_os_str().to_string_lossy().to_lowercase();
    if cfg!(windows) { text(a) == text(b) } else { a == b }
}

/// The file a video means, as one path without `..` in it.
pub fn there(base: &Path, written: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for c in base.join(written).components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(windows)]
    fn names_go_from_the_video_on() {
        let base = Path::new("D:\\Films\\Trip\\videos");
        let there_and_back = |path: &str, want: &str| {
            assert_eq!(written(base, Path::new(path)), want);
            assert_eq!(there(base, want), Path::new(path));
        };
        there_and_back("D:\\Films\\Trip\\videos\\lake.mp4", "lake.mp4");
        there_and_back("D:\\Films\\Trip\\media\\a b.mp4", "../media/a b.mp4");
        there_and_back("C:\\Music\\song.mp3", "C:/Music/song.mp3");
        assert_eq!(written(base, Path::new("d:\\films\\trip\\Lake.mp4")), "../Lake.mp4");
    }
}
