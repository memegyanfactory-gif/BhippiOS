//! Picture, pose, sound and motion tools for agents (`docs/media-tools-plan.md`).
//!
//! They are offered, never forced: an agent may use one, none, or its own
//! script. The same tools, words and answers for every provider. Each answer
//! is a picture with rulers in the file's own pixels (or seconds) and the
//! numbers behind it, so an agent can judge its own work. Files written are
//! ordinary PNG and WAV files, which any picture maker or MCP tool takes.
//! Nothing here uses the network.
//!
//! For every tool:
//! - [`args`] what a tool takes: one table for the schema and the check
//! - [`files`] which files a chat may read and write
//! - [`guide`] `media_guide`: what each is for, and how to check one's work
//! - [`canvas`] drawing answers: rulers, labels, sheets
//! - [`chart`] charts in answers
//! - [`clip`] pictures in a row and the guarded ffmpeg
//! - [`film`] writing a film, and pictures laid into it
//! - [`geo`] points, lines, circles and curves
//! - [`planes`] colours as numbers, read between the pixels
//!
//! Pictures and poses:
//! - [`look`] `picture_look`: rulers, zoom, black and white, difference;
//!   [`hot`] light, sharpness and grain in heat colours, the worst places
//! - [`measure`] `picture_measure`: colours, lengths, edges, circles, moves
//! - [`trace`] `picture_trace`: a line laid exactly onto an edge
//! - [`drawing`] a drawing of `draw_run` with rulers, joints and its reference
//! - [`choose`] `picture_choose`: the agent's own version or the proposed one
//! - [`pose`] `pose_guide`: a posed figure, frame by frame
//! - [`depth`] `depth_map`: how near each place is, and lens blur, haze, layers
//!   and camera moves made with it; [`guess`] the network that sees it
//! - [`fonts`] `font_find`: the font library, shown and put into the project
//! - [`field`] brightness, edges, blur of a picture
//! - [`figure`] a jointed body, its angles and the camera
//!
//! Film:
//! - [`motion`] `motion_look`: contact sheets and how a row of frames moves
//! - [`flow`] where every pixel of one picture lies in the next; [`flicker`]
//!   what changes though nothing moves
//! - [`roto`] `roto`: a thing cut out of moving pictures
//! - [`follow`] a shape followed from its key frames; [`layer`] its movement
//!   and its colours; [`matte`] its soft edge; [`strand`] single hairs
//! - [`track`] `motion_track`: points, flat things, what a pen writes
//! - [`point`] one thing followed exactly; [`tracks`] hundreds of points;
//!   [`written`] ink on a sheet
//! - [`camera`] `camera_track`; [`space`] the camera's path from points
//!
//! Sound:
//! - [`sound`] `sound_look`: a sound as graphs and numbers
//! - [`decode`] reading any sound file
//! - [`hear`] loudness, starts, tones; [`shades`] frequencies over time;
//!   [`voice`] pitch, faults, a voice in a mix
//! - [`music`] beats, bars, chords, key, tune, bass and parts of a piece

pub mod args;
pub mod camera;
pub mod canvas;
pub mod chart;
pub mod choose;
pub mod clip;
pub mod decode;
pub mod depth;
pub mod drawing;
pub mod field;
pub mod figure;
pub mod files;
pub mod film;
pub mod flicker;
pub mod flow;
pub mod follow;
pub mod fonts;
pub mod geo;
pub mod guess;
pub mod guide;
pub mod hear;
pub mod hot;
pub mod layer;
pub mod lips;
pub mod look;
pub mod matte;
pub mod measure;
pub mod motion;
pub mod music;
pub mod planes;
pub mod point;
pub mod pose;
pub mod roto;
pub mod shades;
pub mod sound;
pub mod space;
pub mod strand;
pub mod trace;
pub mod track;
pub mod tracks;
pub mod voice;
pub mod written;

use std::sync::OnceLock;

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
    /// Plain words, for what is read rather than measured.
    pub words: String,
    pub facts: Map<String, Value>,
    pub shown: Vec<Shown>,
}

impl Answer {
    pub fn fact(&mut self, name: &str, value: impl Into<Value>) {
        self.facts.insert(name.into(), value.into());
    }
    /// Words under a name that more than one thing may be said under: they
    /// are added to those already there, none hides another.
    pub fn say(&mut self, name: &str, words: &str) {
        let before = self.facts.get(name).and_then(Value::as_str);
        let all = before.map_or(words.to_string(), |b| format!("{b} {words}"));
        self.fact(name, all);
    }
    pub fn show(&mut self, caption: impl Into<String>, pic: Pic) {
        self.shown.push(Shown { caption: caption.into(), pic });
    }
}

/// Every tool, in the order the guide names them.
pub const TOOLS: &[Tool] = &[
    guide::TOOL,
    look::TOOL,
    measure::TOOL,
    trace::TOOL,
    pose::TOOL,
    motion::TOOL,
    choose::TOOL,
    depth::TOOL,
    fonts::TOOL,
    roto::TOOL,
    track::TOOL,
    camera::TOOL,
    sound::TOOL,
];

/// The threads all tools share: half the machine and at most eight, so that
/// several chats at work never take all of it from the user.
fn threads() -> &'static rayon::ThreadPool {
    static ALL: OnceLock<rayon::ThreadPool> = OnceLock::new();
    ALL.get_or_init(|| {
        let own = std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(2, 8));
        let told = std::env::var("RAYON_NUM_THREADS").ok().and_then(|n| n.parse().ok());
        let build = |n| rayon::ThreadPoolBuilder::new().num_threads(n).build();
        build(told.unwrap_or(own)).or_else(|_| build(1)).expect("a thread can be started")
    })
}

/// Runs a tool; `None` when there is none of this name.
pub fn call(name: &str, args: &Value, place: &Place) -> Option<Result<Answer, Problem>> {
    let tool = TOOLS.iter().find(|t| t.name == name)?;
    Some(Args::read(tool, args).and_then(|a| threads().install(|| (tool.run)(&a, place))))
}

/// A number short enough to read: whole when it is, else with `places`.
pub(crate) fn short(v: f64, places: u32) -> Value {
    let k = 10f64.powi(places as i32);
    let r = (v * k).round() / k;
    if r.fract() == 0.0 && r.abs() < 1e15 { Value::from(r as i64) } else { Value::from(r) }
}
