//! The player: runs a Bhippi game (engine plan G2.4, §5.2).
//!
//! Also runs inside the app as `bhippi.exe --player …` (self-updates replace
//! only `bhippi.exe`, so the Game pane starts the app itself in this mode).
//!
//! ```text
//! bhippi-player --mode editor|headless|standalone [--project <dir>] [--seed <n>] [--frames <name>]
//! ```
//!
//! Commands come as JSON lines on stdin, events go out as JSON lines on
//! stdout (`bhippi_engine::control`). Editor mode plays in real time at the
//! fixed step while playing; headless mode moves only on `step`. Standalone
//! mode (an exported game with its own window) comes with the Windows
//! export (G2.24); until then it runs like headless and says so.
//!
//! With `--frames <name>` the player draws the game (G2.15) whenever it
//! changes and publishes each frame to that shared-memory region (G2.5),
//! at the size the host sends with `resize`. Nothing changes, nothing is drawn.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use bhippi_engine::control::{Command, Event, Mode, Query, to_line};
use bhippi_engine::files::{GameFile, Migrations, validate_project};
use bhippi_engine::input::DeviceEvent;
use bhippi_engine::sim::state_hash;
use bhippi_engine::world::{EngineError, Registry, load_scene, save_scene};

pub mod runtime;
use runtime::Runtime;

/// The open game: its runtime and what Stop restores.
struct Game {
    rt: Runtime,
    project: PathBuf,
    dimension: bhippi_engine::files::kinds::Dimension,
    actions: bhippi_engine::input::ActionMap,
    pristine: String,
    seed: u64,
    playing: bool,
    /// Input actions waiting for the next step.
    inputs: Vec<(String, f32)>,
    /// Raw device events waiting for the next step.
    devices: Vec<bhippi_engine::input::DeviceEvent>,
    /// The pointer's last position, for mouse movement.
    pointer: Option<[f32; 2]>,
}

struct Player {
    mode: Mode,
    registry: Registry,
    game: Option<Game>,
    out: std::io::Stdout,
    /// Where frames go (`--frames`), the viewport size, and whether the
    /// picture is out of date.
    frames: Option<bhippi_engine::frames::FrameWriter>,
    renderer: Option<bhippi_engine::render::GameRenderer>,
    size: (u32, u32),
    dirty: bool,
}

impl Player {
    fn emit(&mut self, event: &Event) {
        let mut out = self.out.lock();
        // A host that went away ends the player on the next read.
        let _ = out.write_all(to_line(event).as_bytes());
        let _ = out.flush();
    }

    fn error(&mut self, error: EngineError) {
        self.emit(&Event::Error { error });
    }

    fn load(&mut self, project: &Path, seed: u64) -> Result<(), EngineError> {
        let report = validate_project(project, &self.registry, &Migrations::new());
        if let Some(first) = report.errors.into_iter().next() {
            return Err(first);
        }
        let game_text = std::fs::read_to_string(project.join("game.json"))
            .map_err(|e| EngineError::new("read_failed", "game.json", e.to_string()))?;
        let game: GameFile = serde_json::from_str(&game_text)
            .map_err(|e| EngineError::new("bad_value", "game.json", e.to_string()))?;
        let scene_text = std::fs::read_to_string(project.join(&game.start_scene)).map_err(|e| {
            EngineError::new("read_failed", game.start_scene.clone(), e.to_string())
        })?;
        let world = load_scene(&scene_text, &self.registry, &game.start_scene)?;
        let pristine = save_scene(&world, &self.registry)?;
        let entities = world.len();
        let rt = Runtime::start(
            project,
            world,
            seed,
            game.dimension,
            game.actions.clone(),
            self.mode != Mode::Headless,
        )?;
        self.game = Some(Game {
            rt,
            project: project.to_path_buf(),
            dimension: game.dimension,
            actions: game.actions,
            pristine,
            seed,
            playing: false,
            inputs: Vec::new(),
            devices: Vec::new(),
            pointer: None,
        });
        self.renderer = None; // a new project: its files load afresh
        self.dirty = true;
        self.emit(&Event::Loaded { name: game.name, scene: game.start_scene, entities });
        Ok(())
    }

    fn state(&mut self) -> Result<Event, EngineError> {
        let game = self.game.as_ref().ok_or_else(no_game)?;
        let hash = state_hash(&game.rt.sim.world, &self.registry)?;
        Ok(Event::State { frame: game.rt.sim.frame, playing: game.playing, hash })
    }

    /// Runs `frames` steps, delivering waiting input on the first. A script
    /// error pauses the game.
    fn step(&mut self, frames: u64) -> Result<(), EngineError> {
        let game = self.game.as_mut().ok_or_else(no_game)?;
        let inputs = std::mem::take(&mut game.inputs);
        let devices = std::mem::take(&mut game.devices);
        let result = game.rt.step(&self.registry, frames, inputs, devices);
        let (logs, seen) = match result {
            Ok(r) => r,
            Err(e) => {
                game.playing = false;
                return Err(e);
            }
        };
        for text in logs {
            self.emit(&Event::Log { text });
        }
        for (action, value, frame) in seen {
            self.emit(&Event::InputSeen { action, value, frame });
        }
        self.dirty = true;
        Ok(())
    }

    /// Handles one command; `false` means quit.
    fn handle(&mut self, command: Command) -> bool {
        let result: Result<(), EngineError> = (|| {
            match command {
                Command::Load { project, seed } => self.load(&project, seed.unwrap_or(0))?,
                Command::Play => {
                    self.game.as_mut().ok_or_else(no_game)?.playing = true;
                    let s = self.state()?;
                    self.emit(&s);
                }
                Command::Pause => {
                    self.game.as_mut().ok_or_else(no_game)?.playing = false;
                    let s = self.state()?;
                    self.emit(&s);
                }
                Command::Step { frames } => {
                    self.step(frames)?;
                    let s = self.state()?;
                    self.emit(&s);
                }
                Command::Stop => {
                    let game = self.game.as_mut().ok_or_else(no_game)?;
                    let world = load_scene(&game.pristine, &self.registry, "(restore)")?;
                    game.rt = Runtime::start(
                        &game.project,
                        world,
                        game.seed,
                        game.dimension,
                        game.actions.clone(),
                        self.mode != Mode::Headless,
                    )?;
                    game.playing = false;
                    game.inputs.clear();
                    game.devices.clear();
                    self.dirty = true;
                    let hash = state_hash(&game.rt.sim.world, &self.registry)?;
                    self.emit(&Event::Stopped { frame: 0, hash });
                }
                Command::Query { what: Query::State } => {
                    let s = self.state()?;
                    self.emit(&s);
                }
                Command::Query { what: Query::Scene } => {
                    let game = self.game.as_ref().ok_or_else(no_game)?;
                    let text = save_scene(&game.rt.sim.world, &self.registry)?;
                    self.emit(&Event::Scene { text });
                }
                Command::Input { action, value } => {
                    self.game.as_mut().ok_or_else(no_game)?.inputs.push((action, value));
                }
                Command::Device { event } => {
                    self.game.as_mut().ok_or_else(no_game)?.devices.push(event);
                }
                Command::Resize { width, height } => {
                    let size = (width.clamp(1, MAX_FRAME.0), height.clamp(1, MAX_FRAME.1));
                    if size != self.size {
                        self.size = size;
                        self.dirty = true;
                    }
                }
                Command::Pointer { x, y, down } => {
                    let size = self.size;
                    let game = self.game.as_mut().ok_or_else(no_game)?;
                    let took = game.rt.pointer([x, y], down, size);
                    if took {
                        self.dirty = true;
                    }
                    if let Some(last) = game.pointer {
                        game.devices
                            .push(DeviceEvent::MouseMove { dx: x - last[0], dy: y - last[1] });
                    }
                    game.pointer = Some([x, y]);
                    if !took && let Some(d) = down {
                        let button = "left".to_string();
                        game.devices.push(if d {
                            DeviceEvent::MouseDown { button }
                        } else {
                            DeviceEvent::MouseUp { button }
                        });
                    }
                }
                Command::Test { file, no_input } => {
                    let result = self.run_test(&file, no_input);
                    // The scene goes back as it was, whatever the test did.
                    self.handle(Command::Stop);
                    let (passed, message, frames, inputs) = result?;
                    self.emit(&Event::TestResult {
                        file,
                        no_input,
                        passed,
                        message,
                        frames,
                        inputs,
                    });
                }
                Command::ReloadScript { file } => {
                    let ms = self.game.as_mut().ok_or_else(no_game)?.rt.reload(&file)?;
                    self.emit(&Event::Reloaded { file, ms });
                }
                Command::Quit => return Err(EngineError::new("quit", "", "")),
                Command::Abort => {
                    if std::env::var_os("BHIPPI_PLAYER_ALLOW_ABORT").is_some_and(|v| v == "1") {
                        std::process::abort();
                    }
                    return Err(EngineError::new(
                        "not_allowed",
                        "abort",
                        "Abort is only for crash tests.",
                    ));
                }
            }
            Ok(())
        })();
        match result {
            Err(e) if e.code == "quit" => {
                self.emit(&Event::Bye);
                false
            }
            Err(e) => {
                self.error(e);
                true
            }
            Ok(()) => true,
        }
    }

    /// Real-time stepping while playing (editor mode).
    fn tick(&mut self, real: Duration) {
        let Some(game) = self.game.as_mut().filter(|g| g.playing) else { return };
        let steps = game.rt.sim.clock.advance(real);
        if steps > 0
            && let Err(e) = self.step(u64::from(steps))
        {
            self.error(e);
        }
    }
}

/// The largest frame the Game pane gets (4K).
const MAX_FRAME: (u32, u32) = (3840, 2160);

impl Player {
    /// Draws and publishes a frame when the picture is out of date.
    fn draw(&mut self) {
        if !self.dirty || self.frames.is_none() {
            return;
        }
        let Some(game) = self.game.as_ref() else { return };
        self.dirty = false;
        if self.renderer.is_none() {
            match bhippi_engine::render::GameRenderer::new(&game.project) {
                Ok(r) => self.renderer = Some(r),
                Err(e) => {
                    self.frames = None; // no GPU: stop trying
                    let err = EngineError::new("no_renderer", "", e)
                        .fix("The game keeps running without a picture.");
                    self.error(err);
                    return;
                }
            }
        }
        let renderer = self.renderer.as_mut().expect("made above");
        match game.rt.draw(renderer, self.size) {
            Ok(f) => {
                if let Some(w) = self.frames.as_mut() {
                    let _ = w.write(f.width, f.height, &f.bgra);
                }
            }
            Err(e) => self.error(EngineError::new("render_failed", "", e)),
        }
        let problems = std::mem::take(&mut self.renderer.as_mut().expect("made above").errors);
        for text in problems {
            self.emit(&Event::Log { text });
        }
    }
}

impl Player {
    /// One acceptance test from the saved scene (see `Command::Test`).
    fn run_test(
        &mut self,
        file: &str,
        no_input: bool,
    ) -> Result<(bool, String, u64, usize), EngineError> {
        let game = self.game.as_mut().ok_or_else(no_game)?;
        let world = load_scene(&game.pristine, &self.registry, "(restore)")?;
        game.rt = Runtime::start(
            &game.project,
            world,
            game.seed,
            game.dimension,
            game.actions.clone(),
            false,
        )?;
        game.inputs.clear();
        game.devices.clear();
        let (frames, inputs) = game.rt.load_test(&self.registry, file)?;
        let count = inputs.len();
        let mut logs = Vec::new();
        for f in 0..frames {
            let now: Vec<(String, f32)> = if no_input {
                Vec::new()
            } else {
                inputs.iter().filter(|i| i.0 == f).map(|i| (i.1.clone(), i.2)).collect()
            };
            let (mut more, _) = game.rt.step(&self.registry, 1, now, Vec::new())?;
            logs.append(&mut more);
        }
        let (passed, message) = game.rt.check_test(&self.registry, file)?;
        for text in logs {
            self.emit(&Event::Log { text });
        }
        Ok((passed, message, frames, count))
    }
}

fn no_game() -> EngineError {
    EngineError::new("no_game", "", "No project is open.")
        .fix("Send a load command with the project folder first.")
}

/// Runs the player with its command-line arguments (without the program
/// name); returns when the host quits or closes the pipe.
pub fn run(args: Vec<String>) {
    let value =
        |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    let mode = value("--mode").as_deref().and_then(Mode::parse).unwrap_or(Mode::Headless);
    let registry = bhippi_engine::registry();
    let frames = value("--frames").and_then(|name| {
        bhippi_engine::frames::FrameWriter::create(&name, MAX_FRAME.0, MAX_FRAME.1).ok()
    });
    let mut player = Player {
        mode,
        registry,
        game: None,
        out: std::io::stdout(),
        frames,
        renderer: None,
        size: (1280, 720),
        dirty: false,
    };
    player.emit(&Event::Ready { version: env!("CARGO_PKG_VERSION").into(), mode: player.mode });
    if mode == Mode::Standalone {
        player.emit(&Event::Log {
            text:
                "Standalone windows come with the Windows export (G2.24); running without a window."
                    .into(),
        });
    }
    if let Some(project) = value("--project") {
        let seed = value("--seed").and_then(|s| s.parse().ok());
        player.handle(Command::Load { project: PathBuf::from(project), seed });
    }

    // Commands arrive on a reader thread, so playing can keep time.
    let (tx, rx) = mpsc::channel::<Option<String>>();
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        for line in stdin.lock().lines() {
            match line {
                Ok(l) => {
                    if tx.send(Some(l)).is_err() {
                        return;
                    }
                }
                Err(_) => break,
            }
        }
        let _ = tx.send(None);
    });
    let mut last = Instant::now();
    loop {
        let playing =
            player.mode != Mode::Headless && player.game.as_ref().is_some_and(|g| g.playing);
        let next = if playing {
            match rx.recv_timeout(Duration::from_millis(4)) {
                Ok(v) => Some(v),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match rx.recv() {
                Ok(v) => Some(v),
                Err(_) => return,
            }
        };
        let now = Instant::now();
        if playing {
            player.tick(now - last);
        }
        last = now;
        player.draw();
        match next {
            Some(Some(line)) if line.trim().is_empty() => {}
            Some(Some(line)) => match serde_json::from_str::<Command>(&line) {
                Ok(command) => {
                    if !player.handle(command) {
                        return;
                    }
                }
                Err(e) => player.error(
                    EngineError::new("bad_command", "stdin", format!("Not a player command: {e}."))
                        .fix("Send one JSON command per line, such as {\"cmd\":\"step\",\"frames\":1}."),
                ),
            },
            // The host closed the pipe: quit.
            Some(None) => return,
            // Nothing arrived while playing: time moved on, keep going.
            None => {}
        }
    }
}
