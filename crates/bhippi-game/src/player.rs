//! Starting and talking to `bhippi-player` (engine plan G2.4, §5.2).
//!
//! The host writes [`Command`]s to the player's stdin and reads [`Event`]s
//! from its stdout on a reader thread. The player runs inside the load
//! limit's job object (memory and CPU, `bhippi-governor`); the host itself
//! never is. When the player ends unexpectedly the host starts it again,
//! reopens the last project and reports the crash as an `Error` event with
//! code `player_crashed`, so a broken game never takes Bhippi down.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command as Process, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

use bhippi_engine::control::{Command, Event, Mode, to_line};
use bhippi_engine::world::EngineError;

/// How to start the player.
#[derive(Clone, Debug)]
pub struct PlayerOptions {
    /// The `bhippi-player` executable (or `bhippi.exe` with `prefix: ["--player"]`).
    pub exe: PathBuf,
    /// Arguments before the player's own (`--player` for the app itself).
    pub prefix: Vec<String>,
    /// More arguments after `--mode` (for example `--frames <name>`).
    pub extra: Vec<String>,
    pub mode: Mode,
    /// The load limit in percent of the PC (`None`: no job object).
    pub load_limit: Option<u32>,
    /// Extra environment for the player (tests).
    pub env: Vec<(String, String)>,
    /// Restarts allowed in a row before giving up.
    pub max_restarts: u32,
}

impl PlayerOptions {
    pub fn new(exe: impl Into<PathBuf>, mode: Mode) -> Self {
        Self {
            exe: exe.into(),
            prefix: Vec::new(),
            extra: Vec::new(),
            mode,
            load_limit: Some(bhippi_governor::limit()),
            env: Vec::new(),
            max_restarts: 3,
        }
    }
}

/// A line from the reader thread: an event, or the player having gone.
enum Line {
    Event(Event),
    Garbage(String),
    Gone,
}

/// A running player.
pub struct PlayerHost {
    options: PlayerOptions,
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<Line>,
    _job: Option<bhippi_governor::Job>,
    /// The last `Load`, replayed after a restart.
    last_load: Option<Command>,
    quitting: bool,
    restarts_in_a_row: u32,
    /// Restarts so far.
    pub restarts: u32,
    /// Events produced by the host itself (crash reports), served first.
    pending: Vec<Event>,
    /// Makes the models that worlds from a file lack, while they run here.
    pieces: Option<crate::pieces::Maker>,
}

fn start(
    options: &PlayerOptions,
) -> Result<(Child, ChildStdin, Receiver<Line>, Option<bhippi_governor::Job>), EngineError> {
    let mode = match options.mode {
        Mode::Editor => "editor",
        Mode::Headless => "headless",
        Mode::Standalone => "standalone",
    };
    let mut process = Process::new(&options.exe);
    process
        .args(&options.prefix)
        .args(["--mode", mode])
        .args(&options.extra)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(limit) = options.load_limit {
        // The player steers its drawing by it (the GPU has no hard cap).
        process.env(bhippi_engine::control::LOAD_LIMIT_ENV, limit.to_string());
    }
    for (k, v) in &options.env {
        process.env(k, v);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        process.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = process.spawn().map_err(|e| {
        EngineError::new(
            "player_start_failed",
            options.exe.display().to_string(),
            format!("Could not start the player: {e}."),
        )
        .fix("Reinstall Bhippi; the player program is missing or blocked.")
    })?;
    let job = options.load_limit.and_then(|percent| {
        let limits = bhippi_governor::Limits::new(percent);
        bhippi_governor::Job::hold(child.id(), limits.memory(), Some(limits.cpu_rate()))
    });
    let stdin = child.stdin.take().expect("piped stdin");
    let stdout = child.stdout.take().expect("piped stdout");
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            let msg = match serde_json::from_str::<Event>(&line) {
                Ok(e) => Line::Event(e),
                Err(_) => Line::Garbage(line),
            };
            if tx.send(msg).is_err() {
                return;
            }
        }
        let _ = tx.send(Line::Gone);
    });
    Ok((child, stdin, rx, job))
}

impl PlayerHost {
    /// Starts the player and waits for its `Ready`.
    pub fn spawn(options: PlayerOptions) -> Result<Self, EngineError> {
        let (child, stdin, lines, job) = start(&options)?;
        let mut host = Self {
            options,
            child,
            stdin,
            lines,
            _job: job,
            last_load: None,
            quitting: false,
            restarts_in_a_row: 0,
            restarts: 0,
            pending: Vec::new(),
            pieces: None,
        };
        match host.recv(Duration::from_secs(10)) {
            Some(Event::Ready { .. }) => Ok(host),
            other => Err(EngineError::new(
                "player_start_failed",
                host.options.exe.display().to_string(),
                format!("The player did not say it was ready (got {other:?})."),
            )),
        }
    }

    /// Sends a command. A `Load` is remembered for restarts.
    pub fn send(&mut self, command: Command) -> Result<(), EngineError> {
        if let Command::Load { project, .. } = &command {
            // A world from a file comes without its models.
            if self.options.mode == Mode::Editor {
                crate::pieces::Maker::open(&mut self.pieces, project);
            }
            self.last_load = Some(command.clone());
        }
        if command == Command::Quit {
            self.quitting = true;
        }
        let line = to_line(&command);
        if self.stdin.write_all(line.as_bytes()).and_then(|()| self.stdin.flush()).is_err() {
            // The player is gone; the next recv restarts it.
            return Ok(());
        }
        Ok(())
    }

    /// The next event, waiting up to `timeout`. A player that ended without
    /// being asked to quit is restarted, its last project reopened, and a
    /// `player_crashed` error reported first.
    pub fn recv(&mut self, timeout: Duration) -> Option<Event> {
        if !self.pending.is_empty() {
            return Some(self.pending.remove(0));
        }
        match self.lines.recv_timeout(timeout) {
            Ok(Line::Event(e)) => {
                if matches!(e, Event::Loaded { .. } | Event::State { .. }) {
                    self.restarts_in_a_row = 0;
                }
                Some(e)
            }
            Ok(Line::Garbage(text)) => Some(Event::Log { text: format!("player: {text}") }),
            Ok(Line::Gone) | Err(RecvTimeoutError::Disconnected) => {
                if self.quitting {
                    return None;
                }
                Some(self.restart())
            }
            Err(RecvTimeoutError::Timeout) => None,
        }
    }

    /// Restarts after a crash; returns the crash report.
    fn restart(&mut self) -> Event {
        let code = self.child.wait().ok().and_then(|s| s.code());
        let what = code.map_or("ended".to_string(), |c| format!("ended with code {c}"));
        if self.restarts_in_a_row >= self.options.max_restarts {
            return Event::Error {
                error: EngineError::new(
                    "player_crashed",
                    "bhippi-player",
                    format!(
                        "The game {what} {} times in a row; it was not started again.",
                        self.restarts_in_a_row + 1
                    ),
                )
                .fix("Look at the last error in the console, fix the game, then press Play again."),
            };
        }
        self.restarts_in_a_row += 1;
        self.restarts += 1;
        match start(&self.options) {
            Ok((child, stdin, lines, job)) => {
                self.child = child;
                self.stdin = stdin;
                self.lines = lines;
                self._job = job;
                // Wait for Ready, then reopen the last project.
                let _ = self.lines.recv_timeout(Duration::from_secs(10));
                if let Some(load) = self.last_load.clone() {
                    let _ = self.send(load);
                }
                Event::Error {
                    error: EngineError::new(
                        "player_crashed",
                        "bhippi-player",
                        format!(
                            "The game {what}; Bhippi started it again and reopened the project."
                        ),
                    )
                    .fix("If it keeps happening, look at the last script error in the console."),
                }
            }
            Err(error) => Event::Error { error },
        }
    }

    /// Sends a command and returns the next event (convenience for tools and tests).
    pub fn request(&mut self, command: Command, timeout: Duration) -> Option<Event> {
        self.send(command).ok()?;
        self.recv(timeout)
    }

    /// Asks the player to quit and waits briefly for it.
    pub fn quit(mut self) {
        let _ = self.send(Command::Quit);
        for _ in 0..50 {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
    }
}

impl Drop for PlayerHost {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
        }
    }
}
