//! The player's control protocol (engine plan G2.4, §5.2): the host (the
//! Bhippi app, or a test) and `bhippi-player` talk in JSON lines over the
//! player's stdin and stdout, one [`Command`] or [`Event`] per line.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::world::EngineError;

/// The load limit in percent, for the player (engine plan §5.6).
pub const LOAD_LIMIT_ENV: &str = "BHIPPI_LOAD_LIMIT";

/// How the player runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Inside Bhippi: plays in real time at the fixed step; frames go to the Game pane.
    Editor,
    /// For tests and agents: no window, time moves only on `step`.
    Headless,
    /// An exported game on its own.
    Standalone,
}

impl Mode {
    pub fn parse(s: &str) -> Option<Mode> {
        match s {
            "editor" => Some(Mode::Editor),
            "headless" => Some(Mode::Headless),
            "standalone" => Some(Mode::Standalone),
            _ => None,
        }
    }
}

/// What the host asks the player to do.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    /// Validate and open a project; `seed` fixes its randomness (default 0).
    Load {
        project: PathBuf,
        seed: Option<u64>,
    },
    /// Run in real time (editor mode).
    Play,
    Pause,
    /// Run exactly `frames` fixed steps (paused or headless).
    Step {
        frames: u64,
    },
    /// Back to the scene exactly as it was before the first Play or Step.
    Stop,
    Query {
        what: Query,
    },
    /// A semantic input action ("jump", "move_x") with its value.
    Input {
        action: String,
        value: f32,
    },
    /// A raw device event, read through the game's action map.
    Device {
        event: crate::input::DeviceEvent,
    },
    /// The Game pane's viewport size in pixels (frames are drawn at it).
    Resize {
        width: u32,
        height: u32,
    },
    /// The pointer over the viewport, in pixels from its top-left; `down`
    /// set when a button changed. HUD buttons take clicks first (a click
    /// fires the action `ui:<button id>` for one step); the rest reach the
    /// game as the mouse.
    Pointer {
        x: f32,
        y: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        down: Option<bool>,
    },
    /// Runs an acceptance test (`tests/*.test.ts`) from the scene as saved:
    /// its `frames` steps with its `inputs` (none when `no_input`), then its
    /// `check()`. The scene is restored afterwards.
    Test {
        file: String,
        #[serde(default)]
        no_input: bool,
    },
    /// A script changed on disk: transpile and swap it in, keeping its state.
    ReloadScript {
        file: String,
    },
    Quit,
    /// Ends the process at once, as a crash would (only when the player was
    /// started with `BHIPPI_PLAYER_ALLOW_ABORT=1`, for crash tests).
    Abort,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Query {
    /// Frame, playing and the state hash.
    State,
    /// The current scene as JSON text.
    Scene,
}

/// What the player tells the host.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// Started and listening.
    Ready {
        version: String,
        mode: Mode,
    },
    /// A project is open.
    Loaded {
        name: String,
        scene: String,
        entities: usize,
    },
    /// The simulation's state now.
    State {
        frame: u64,
        playing: bool,
        hash: u64,
    },
    /// Stopped and restored.
    Stopped {
        frame: u64,
        hash: u64,
    },
    /// The scene as text (for `Query::Scene`).
    Scene {
        text: String,
    },
    /// An input action reached the game on this frame.
    InputSeen {
        action: String,
        value: f32,
        frame: u64,
    },
    /// A script was reloaded in `ms` milliseconds.
    Reloaded {
        file: String,
        ms: f64,
    },
    Error {
        error: EngineError,
    },
    /// A test's verdict: `check()` returned true, or the reason it did not.
    TestResult {
        file: String,
        no_input: bool,
        passed: bool,
        message: String,
        frames: u64,
        /// Input actions the test sends (0: nothing to remove for the no-input control).
        inputs: usize,
    },
    Log {
        text: String,
    },
    /// How the player draws to stay under the load limit (said when it
    /// changes): the GPU's load, all programs, in percent; pictures a second
    /// at most; and the drawn size as a part of the asked one.
    Load {
        gpu: f32,
        cap: f32,
        scale: f32,
        held: bool,
        limit: u32,
    },
    /// Quitting.
    Bye,
}

/// One message as a line of JSON (no newline inside).
pub fn to_line<T: Serialize>(message: &T) -> String {
    let mut s = serde_json::to_string(message).expect("protocol messages serialize");
    s.push('\n');
    s
}
