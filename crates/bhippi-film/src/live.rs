//! A video that is open, for somebody who is not at the screen: an agent.
//! It reads the video as it is now, gives it commands, and is told what
//! others did in the meantime.
//!
//! In the app the same video stands behind this that the pane shows, with one
//! history for everybody. In tests it is a file.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use bhippi_video::{CommandError, Done, Id, Rate, StepId, Video, Who};

use crate::export::{Export, Wish};

/// Which video: its file, and the project it belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Which {
    pub file: PathBuf,
    pub project: PathBuf,
}

/// How somebody finds it.
#[derive(Debug, Clone)]
pub struct Now {
    pub video: Arc<Video>,
    /// Where its history stands.
    pub step: StepId,
    /// Where the paths in it begin, and where the copies of its films are.
    pub base: PathBuf,
    pub copies: PathBuf,
    /// Why its file is not as it should be.
    pub trouble: Option<String>,
    /// Sources whose files are not there or cannot be used, and why.
    pub lost: Vec<(Id, String)>,
    /// So many files are being copied.
    pub copying: usize,
    /// What others changed since whoever asks knew it last, in words.
    pub news: Option<String>,
    /// None: nobody has it on the screen.
    pub user: Option<Sees>,
    pub works: Vec<Works>,
}

/// What the user has before them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sees {
    /// Where the playhead stands, in pictures of the timeline that is open.
    pub at: i64,
    pub plays: bool,
    /// None: the main one.
    pub comp: Option<Id>,
    pub chosen: Vec<Id>,
    pub note: Option<Id>,
}

/// Somebody works on a part of it and has said so.
#[derive(Debug, Clone, PartialEq)]
pub struct Works {
    pub who: Who,
    pub on: String,
}

/// Commands, and what whoever gives them goes by.
#[derive(Debug, Clone)]
pub struct Order {
    pub who: Who,
    pub text: String,
    /// They know the video as it was at this step. What somebody else changed
    /// since then is not changed again over their heads.
    pub knows: Option<StepId>,
    /// The comp they work in.
    pub open: Option<Id>,
    /// Only to see what would become of it.
    pub dry: bool,
    /// Files in these folders, and these files, may be put into the video.
    /// None: any.
    pub reach: Option<Vec<PathBuf>>,
}

impl Order {
    /// May this file be put into the video?
    pub fn reaches(&self, file: &Path) -> bool {
        let same = |a: &Path, b: &Path| {
            let low = |p: &Path| p.to_string_lossy().replace('\\', "/").to_lowercase();
            if cfg!(windows) { Path::new(&low(a)).starts_with(low(b)) } else { a.starts_with(b) }
        };
        self.reach.as_ref().is_none_or(|all| all.iter().any(|one| same(file, one)))
    }
}

/// What commands did.
#[derive(Debug, Clone)]
pub struct Ran {
    pub was: Arc<Video>,
    pub done: Done,
    /// The history stands here now.
    pub step: StepId,
    /// What others had changed since whoever gave them knew the video.
    pub news: Option<String>,
}

/// Steps that were taken back.
#[derive(Debug, Clone)]
pub struct Undone {
    pub was: Arc<Video>,
    pub video: Arc<Video>,
    pub step: StepId,
    /// What they were called, the last one first.
    pub labels: Vec<String>,
}

/// What somebody does with a video that changes nothing at it, for those who
/// watch. Moments are pictures of the comp that is meant.
#[derive(Debug, Clone, PartialEq)]
pub enum Does {
    /// Reads what lies on the timeline.
    Reads,
    /// Looks at these moments.
    Looks { comp: Option<Id>, at: Vec<i64> },
    /// Hears it from one moment to another.
    Listens { comp: Option<Id>, from: i64, to: i64 },
    /// Goes through all of it and looks for mistakes.
    Checks,
    /// Makes files of it.
    Exports,
}

type Said<T> = Result<T, CommandError>;

/// All videos somebody may work on. Whoever asks waits for the answer.
pub trait Videos: Send + Sync {
    /// The files of those videos of a project that are on the screen.
    fn shown(&self, project: &Path) -> Vec<PathBuf>;

    /// It as it is now, for somebody who knew it at this step.
    fn now(&self, which: &Which, who: &Who, knows: Option<StepId>) -> Said<Now>;

    /// A new one with this name in a folder. Gives its file.
    fn make(
        &self,
        project: &Path,
        folder: &Path,
        name: &str,
        size: [u32; 2],
        rate: Rate,
    ) -> Said<PathBuf>;

    /// Looks into the files the commands name, and does what they say as one
    /// step.
    fn run(&self, which: &Which, order: &Order) -> Said<Ran>;

    /// Takes back somebody's own last steps, and nothing of others.
    fn undo(&self, which: &Which, who: &Who, steps: usize) -> Said<Undone>;

    /// What is different since a step, in words.
    fn since(&self, which: &Which, step: StepId) -> Said<String>;

    /// How it was after a step.
    fn at(&self, which: &Which, step: StepId) -> Said<Arc<Video>>;

    /// They work on this now. None: on nothing special any more.
    fn works(&self, which: &Which, who: &Who, on: Option<&str>) -> Said<()>;

    /// Tells whoever watches what somebody does. Nobody waits for that.
    fn does(&self, _: &Which, _: &Who, _: Does) {}

    /// Begins to make it in each of these sizes, and gives a number for that.
    fn export(&self, which: &Which, sizes: &[[u32; 2]], wish: &Wish) -> Said<u64>;

    /// What is being made of it, and what was made since the app began.
    fn exports(&self, which: &Which) -> Vec<Export>;
}
