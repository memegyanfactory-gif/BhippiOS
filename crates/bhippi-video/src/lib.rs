//! The document of a video (video plan §5 and §6): one text file, commands
//! that change it, and the history of who changed what. The timeline, the
//! agents' tools and the text view all work on this one thing.
//!
//! - [`time`] pictures a second, times as people write them
//! - [`json`] the text file's own reader (every value knows its line) and writer
//! - [`marks`] what is drawn on the picture with a note
//! - [`table`] every setting, effect, look, title and transition by name
//! - [`doc`] the video: layers, clips, comps, keyframes, and its rules
//! - [`file`] the text file, one line for one thing
//! - [`edit`] what every change is made of: split, cut, move, close a gap
//! - [`comps`] a video inside the video
//! - [`sum`] small sums such as `1+0.02*n`
//! - [`args`] command lines, read and checked
//! - [`find`] clips by name, by `where=` and by layer
//! - [`commands`] every command, for the mouse and for agents
//! - [`history`] steps, undo for each person, versions
//! - [`merge`] what two people changed at the same time
//! - [`several`] who changed what since somebody looked
//! - [`patch`] a step as the few lines it changed
//! - [`store`] the file and its history on disk
//! - [`outline`] the timeline in words, for agents
//! - [`seen`] what is seen at a moment, for the preview and exports
//! - [`subtitles`] `.srt` in and out
//!
//! Nothing here knows a screen, a graphics card or a media file.

pub mod args;
#[cfg(test)]
mod budgets;
pub mod commands;
pub mod comps;
pub mod doc;
pub mod edit;
pub mod file;
pub mod find;
pub mod heard;
pub mod history;
pub mod json;
pub mod marks;
pub mod merge;
pub mod names;
pub mod outline;
pub mod patch;
pub mod seen;
pub mod several;
pub mod store;
pub mod subtitles;
pub mod sum;
pub mod table;
pub mod time;

pub use bhippi_geom::CommandError;
pub use commands::{Done, NoWorld, Said, World, run};
pub use doc::{
    Clip, Comp, Ease, Effect, Facts, Id, Key, Kind, Marker, Note, Num, Place, Source, Tie, Track,
    TrackId, Transition, Video, What,
};
pub use history::{History, Moved, Step, StepId, Who};
pub use store::{Look, Store, Trouble};
pub use table::{Prop, Say};
pub use time::Rate;

/// What a video's file name ends in.
pub const SUFFIX: &str = ".video.json";

/// Is this a video made in Bhippi?
pub fn is_video_file(path: &std::path::Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.len() > SUFFIX.len() && n.to_ascii_lowercase().ends_with(SUFFIX))
}
