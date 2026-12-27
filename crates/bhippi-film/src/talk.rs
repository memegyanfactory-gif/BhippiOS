//! What a window and the process that plays for it say to each other: one
//! line of JSON for each. Times are in [`ticks`](crate::ticks).

use std::path::PathBuf;

use bhippi_geom::CommandError;
use serde::{Deserialize, Serialize};

use crate::reader::Facts;

/// From the window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "snake_case")]
pub enum Ask {
    /// Opens a film and shows this moment of it. `film` is a number for it:
    /// everything that is said about it carries it. `copies` is the folder
    /// where editing copies are kept.
    Open {
        film: u64,
        path: PathBuf,
        copies: Option<PathBuf>,
        at: i64,
    },
    /// More of its copy is there now.
    Copied,
    /// Opens a video that is being made: `text` is what its file says, and
    /// the paths in it begin at `base`. Shows this moment of its main
    /// timeline or of a comp. The files `without` are not read themselves,
    /// only their copies.
    Video {
        film: u64,
        text: String,
        base: PathBuf,
        copies: Option<PathBuf>,
        comp: Option<String>,
        at: i64,
        without: Vec<PathBuf>,
    },
    /// Its text changed like this (`bhippi_video::patch`). `version` counts
    /// the changes since it was opened.
    Change {
        version: u64,
        patch: String,
    },
    /// Another comp of it, or its main timeline.
    Comp {
        comp: Option<String>,
        at: i64,
    },
    /// This file of it is another one now, or more of its copy is there.
    /// None: any of them.
    Files {
        path: Option<PathBuf>,
    },
    /// The room for the picture, in pixels.
    Room {
        size: [u32; 2],
    },
    /// To this moment. `drag`: more of these are coming.
    Seek {
        at: i64,
        drag: bool,
    },
    /// So many pictures on, or back.
    Step {
        by: i32,
    },
    Play {
        on: bool,
    },
    /// Backwards below 0.
    Speed {
        speed: f64,
    },
    /// 1 is as loud as it is.
    Volume {
        volume: f32,
    },
    /// This part over and over.
    Round {
        part: Option<[i64; 2]>,
    },
    /// Writes the picture that is seen as a file, as sharp as the film has
    /// it. A name that is taken gets a number.
    Save {
        to: PathBuf,
    },
    Close,
    Quit,
}

/// From the player: what it says, and about which film. 0: about none.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Said {
    pub film: u64,
    #[serde(flatten)]
    pub say: Say,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "say", rename_all = "snake_case")]
pub enum Say {
    Ready,
    /// What is in the film. `copy`: any picture is there at once.
    Opened {
        facts: Facts,
        copy: bool,
    },
    Failed {
        error: Trouble,
    },
    /// A picture lies in the shared memory now.
    Shown(Shown),
    /// It plays, or stands here.
    Playing {
        on: bool,
        at: i64,
    },
    /// So far it has come, and the loudest it was since the last time, left
    /// and right. Said of a sound, and of a video that is being made: there
    /// pictures do not always change.
    Heard {
        at: i64,
        loud: [f32; 2],
    },
    /// The picture that was to be saved is here now.
    Saved {
        to: PathBuf,
    },
    /// Or not. The film itself goes on.
    Unsaved {
        error: Trouble,
    },
    /// These pictures of a video are ready: from one to the one after the
    /// last, several times.
    Kept {
        parts: Vec<[i64; 2]>,
    },
    /// These files are read themselves just now. When the player dies, one of
    /// them did it.
    Reads {
        files: Vec<PathBuf>,
    },
    /// It missed a change of the video: it needs all of it once more.
    Behind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shown {
    /// When it begins in the film.
    pub at: i64,
    /// Which one it is, counted from 0, when that is known.
    pub number: Option<u32>,
    pub size: [u32; 2],
    /// From the film itself, not from its copy.
    pub sharp: bool,
    /// Only one close to the moment asked for, or a smaller one: a better one
    /// follows when there is time.
    pub rough: bool,
    /// Parts of it can be seen through.
    pub clear: bool,
    /// Pictures that came too late since playing began.
    pub late: u32,
    /// Seconds it took to put it together; 0 when it was kept.
    pub took: f32,
    /// What the screen counted it as.
    pub sequence: u64,
}

/// Why something did not work, and what would help.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trouble {
    pub code: String,
    pub message: String,
    pub fix: String,
}

impl From<CommandError> for Trouble {
    fn from(e: CommandError) -> Self {
        Self { code: e.code.into(), message: e.message, fix: e.fix }
    }
}

/// One line, with its end.
pub fn line(what: &impl Serialize) -> String {
    let mut s = serde_json::to_string(what).unwrap_or_default();
    s.push('\n');
    s
}
