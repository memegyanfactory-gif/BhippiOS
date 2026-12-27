//! Picture, pose, sound and motion tools for agents (`docs/media-tools-plan.md`).
//!
//! They are offered, never forced: an agent may use one, none, or its own
//! script. The same tools, words and answers for every provider. Each answer
//! is a picture with rulers in the file's own pixels (or seconds) and the
//! numbers behind it, so an agent can judge its own work. Files written are
//! ordinary PNG and WAV files, which any picture maker or MCP tool takes.
//! Nothing here uses the network.
//!
//! - [`args`] what a tool takes: one table for the schema and the check
//! - [`files`] which files a chat may read and write
//! - [`canvas`] drawing answers: rulers, labels, sheets
//! - [`chart`] charts in answers
//! - [`choose`] `picture_choose`: the agent's own version or the proposed one
//! - [`clip`] pictures in a row and the guarded ffmpeg
//! - [`field`] brightness, edges, blur of a picture
//! - [`figure`] a jointed body, its angles and the camera
//! - [`geo`] points, lines, circles and curves
//! - [`look`] `picture_look`: rulers, zoom, black and white, difference
//! - [`measure`] `picture_measure`: colours, lengths, edges, circles, moves
//! - [`motion`] `motion_look`: contact sheets and how a row of frames moves
//! - [`pose`] `pose_guide`: a posed figure, frame by frame
//! - [`trace`] `picture_trace`: a line laid exactly onto an edge

pub mod args;
pub mod camera;
pub mod canvas;
pub mod chart;
pub mod choose;
pub mod clip;
pub mod decode;
pub mod field;
pub mod figure;
pub mod files;
pub mod film;
pub mod follow;
pub mod geo;
pub mod hear;
pub mod layer;
pub mod look;
pub mod matte;
pub mod measure;
pub mod motion;
pub mod planes;
pub mod point;
pub mod pose;
pub mod roto;
pub mod shades;
pub mod space;
pub mod strand;
pub mod trace;
pub mod track;
pub mod tracks;
pub mod tune;
pub mod voice;
pub mod written;

use bhippi_draw::Pic;
use serde_json::{Map, Value};

pub use args::{Args, Kind, Param, Tool};
pub use files::Place;

/// What went wrong, in words an agent can act on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub code: &'static str,
    pub message: String,
    pub fix: String,
}

impl Problem {
    pub fn new(code: &'static str, message: impl Into<String>, fix: impl Into<String>) -> Self {
        Self { code, message: message.into(), fix: fix.into() }
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.message, self.fix)
    }
}

impl std::error::Error for Problem {}

/// A picture of an answer and what it shows.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub caption: String,
    pub pic: Pic,
}

/// What a tool found: numbers, and pictures to look at.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Answer {
    pub facts: Map<String, Value>,
    pub shown: Vec<Shown>,
}

impl Answer {
    pub fn fact(&mut self, name: &str, value: impl Into<Value>) {
        self.facts.insert(name.into(), value.into());
    }
    pub fn show(&mut self, caption: impl Into<String>, pic: Pic) {
        self.shown.push(Shown { caption: caption.into(), pic });
    }
}

/// Every tool, in the order the guide names them.
pub const TOOLS: &[Tool] =
    &[look::TOOL, measure::TOOL, trace::TOOL, pose::TOOL, motion::TOOL, choose::TOOL, roto::TOOL, track::TOOL, camera::TOOL];

/// Runs a tool; `None` when there is none of this name.
pub fn call(name: &str, args: &Value, place: &Place) -> Option<Result<Answer, Problem>> {
    let tool = TOOLS.iter().find(|t| t.name == name)?;
    Some(Args::read(tool, args).and_then(|a| (tool.run)(&a, place)))
}

/// A number short enough to read: whole when it is, else with `places`.
pub(crate) fn short(v: f64, places: u32) -> Value {
    let k = 10f64.powi(places as i32);
    let r = (v * k).round() / k;
    if r.fract() == 0.0 && r.abs() < 1e15 { Value::from(r as i64) } else { Value::from(r) }
}
