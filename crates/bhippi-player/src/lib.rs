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

mod editor;
pub mod runtime;
mod scene_edit;
use runtime::Runtime;

/// The open game: its runtime and what Stop restores.
struct Game {
    rt: Runtime,
    project: PathBuf,
    dimension: bhippi_engine::files::kinds::Dimension,
    actions: bhippi_engine::input::ActionMap,
    pristine: String,
    source: String,
    history: scene_edit::History,
    /// `ui/hud.ui.json` as read or last saved.
    hud_source: Option<String>,
    /// The HUD to go back to when a drag ends.
    hud_preview: Option<bhippi_engine::files::kinds::UiFile>,
    selected: scene_edit::Focus,
    /// The prefab open for editing.
    open: Option<scene_edit::Open>,
    scene_file: PathBuf,
    preview: Option<(bhippi_engine::world::Entity, bhippi_engine::world::Transform)>,
    seed: u64,
    playing: bool,
    /// Input actions waiting for the next step.
    inputs: Vec<(String, f32)>,
    /// Raw device events waiting for the next step.
    devices: Vec<bhippi_engine::input::DeviceEvent>,
    /// The pointer's last position, for mouse movement.
    pointer: Option<[f32; 2]>,
    /// The project's files as this editor last read or wrote them.
    seen: bhippi_engine::files::Stamps,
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
    editing: bool,
    /// Files may have changed on disk: looked at when nothing is half done.
    refresh: bool,
    pick_sequence: Option<u64>,
    selection_visible: bool,
    /// The picture last published.
    published: Option<u64>,
    /// The editor state last told to the host.
    told: bhippi_engine::control::EditorState,
    /// Where something is being placed.
    placing: Option<[u32; 2]>,
    /// Keeps the drawing under the load limit.
    pace: Pace,
}

/// The GPU has no hard cap, so the game's drawing is steered (engine plan
/// §5.6): a thread reads the GPU once a second while the game plays.
struct Pace {
    gpu: bhippi_governor::GpuPace,
    limit: u32,
    readings: Option<mpsc::Receiver<f32>>,
    last_draw: Option<Instant>,
}

impl Pace {
    fn new() -> Self {
        let limit = std::env::var(bhippi_engine::control::LOAD_LIMIT_ENV)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(100);
        Self { gpu: Default::default(), limit, readings: None, last_draw: None }
    }

    /// New readings while playing; a change to tell the host.
    fn read(&mut self, playing: bool) -> Option<Event> {
        if !playing || self.limit >= 100 {
            // Ends the thread at its next reading.
            self.readings = None;
            return None;
        }
        let readings = self.readings.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let Some(mut gpu) = bhippi_governor::meter::GpuMeter::new() else { return };
                loop {
                    std::thread::sleep(Duration::from_secs(1));
                    let Some((all, _)) = gpu.read(&[]) else { return };
                    if tx.send(all).is_err() {
                        return;
                    }
                }
            });
            rx
        });
        let mut changed = None;
        while let Ok(gpu) = readings.try_recv() {
            let limit = bhippi_governor::tightened(self.limit, bhippi_governor::meter::power());
            if self.gpu.read(gpu, limit) {
                let (cap, scale) = (self.gpu.cap, self.gpu.scale);
                changed = Some(Event::Load { gpu, cap, scale, held: self.gpu.held(), limit });
            }
        }
        changed
    }

    /// Whether it is too early for the next picture.
    fn wait(&self) -> bool {
        self.gpu.cap < bhippi_governor::GpuPace::FULL
            && self.last_draw.is_some_and(|t| t.elapsed().as_secs_f32() < 1.0 / self.gpu.cap)
    }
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
        // Before reading: a change in the meantime is seen next time.
        let seen = bhippi_engine::files::stamps(project);
        let report = validate_project(project, &self.registry, &Migrations::new());
        // An asset nothing uses is untidy, not broken. Swapping a mesh in the
        // inspector leaves the old file behind, and the game must still open.
        if let Some(first) = report.errors.into_iter().find(|e| e.code != "unused_asset") {
            return Err(first);
        }
        let game_text = std::fs::read_to_string(project.join("game.json"))
            .map_err(|e| EngineError::new("read_failed", "game.json", e.to_string()))?;
        let game: GameFile = serde_json::from_str(&game_text)
            .map_err(|e| EngineError::new("bad_value", "game.json", e.to_string()))?;
        let scene_text = std::fs::read_to_string(project.join(&game.start_scene)).map_err(|e| {
            EngineError::new("read_failed", game.start_scene.clone(), e.to_string())
        })?;
        let read = bhippi_engine::files::prefab::from_project(project);
        let world = bhippi_engine::files::prefab::load(
            &scene_text,
            &self.registry,
            &game.start_scene,
            &read,
        )?;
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
            source: scene_text,
            history: Default::default(),
            hud_source: std::fs::read_to_string(project.join(scene_edit::HUD)).ok(),
            hud_preview: None,
            selected: Default::default(),
            open: None,
            scene_file: project.join(&game.start_scene),
            preview: None,
            seed,
            playing: false,
            inputs: Vec::new(),
            devices: Vec::new(),
            pointer: None,
            seen,
        });
        self.editing = self.mode == Mode::Editor;
        self.pick_sequence = None;
        self.placing = None;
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
            if matches!(
                command,
                Command::Play | Command::Step { .. } | Command::Stop | Command::ScenePick { .. }
            ) && let Some(game) = self.game.as_mut()
                && game.preview.take().is_some()
            {
                self.dirty = true;
            }
            if matches!(command, Command::Play | Command::Step { .. } | Command::Test { .. })
                && let Some(game) = self.game.as_mut()
            {
                if let Some(s) = game.scope() {
                    let why = "Save or cancel the open prefab before playing.";
                    return Err(EngineError::new("scene_edit", s.path, why));
                }
                self.dirty |= game.end_hud_preview();
                game.selected = Default::default();
                self.placing = None;
            }
            let Some(command) = self.edit(command)? else { return Ok(()) };
            match command {
                Command::SceneTransform { id, original, value, commit } => {
                    if self.editing
                        && self.game.as_ref().is_some_and(|g| g.selected.entity == Some(id))
                    {
                        self.dirty = true;
                        let game = self.game.as_mut().ok_or_else(no_game)?;
                        game.preview = None;
                        if let Some(value) = value {
                            game.edit_transform(&self.registry, id, original, value, commit)?;
                        }
                    }
                }
                Command::Load { project, seed } => self.load(&project, seed.unwrap_or(0))?,
                Command::ScenePick { sequence, pixel } => self.pick(sequence, pixel),
                // Taken by `edit` above.
                Command::SceneHistory { .. }
                | Command::SceneInspect { .. }
                | Command::SceneFields { .. }
                | Command::SceneTree
                | Command::SceneSelect { .. }
                | Command::SceneDuplicate { .. }
                | Command::SceneDelete { .. }
                | Command::PlacePreview { .. }
                | Command::ScenePlace { .. }
                | Command::HudInspect { .. }
                | Command::HudFields { .. }
                | Command::ScenePrefab { .. }
                | Command::RemoveUnused { .. } => {}
                Command::Refresh => self.refresh = true,
                Command::Play => {
                    self.editing = false;
                    self.pick_sequence = None;
                    self.dirty = true;
                    self.game.as_mut().ok_or_else(no_game)?.playing = true;
                    let s = self.state()?;
                    self.emit(&s);
                }
                Command::Pause => {
                    self.game.as_mut().ok_or_else(no_game)?.playing = false;
                    // The still picture is drawn at full size.
                    self.dirty |= self.pace.gpu.held();
                    let s = self.state()?;
                    self.emit(&s);
                }
                Command::Step { frames } => {
                    self.editing = false;
                    self.pick_sequence = None;
                    self.dirty = true;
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
                    game.hud_preview = None;
                    game.selected = Default::default();
                    self.editing = self.mode == Mode::Editor;
                    self.pick_sequence = None;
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
        if self.refresh
            && let Err(e) = self.read_changes()
        {
            self.error(e);
        }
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
        // A still picture is always drawn; while playing the next one comes soon.
        let playing = self.game.as_ref().is_some_and(|g| g.playing);
        if playing && self.pace.wait() {
            return;
        }
        self.pace.last_draw = Some(Instant::now());
        let Some(game) = self.game.as_mut() else { return };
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
        self.pick_sequence = None;
        if self.editing {
            let s = renderer.selection.get_or_insert_with(Default::default);
            s.want_depth = self.placing.is_some();
            match game.selected.entity {
                Some(id) => s.restore(id),
                None if s.selected().is_some() => s.clear(),
                None => {}
            }
        } else {
            renderer.selection = None;
        }
        let scale = if playing { self.pace.gpu.scale } else { 1.0 };
        // A preview exists only for the duration of this draw. Physics,
        // queries, scripts and Play always see the committed transform.
        let preview =
            game.preview.map(|(e, value)| (e, game.rt.sim.world.insert(e, value).flatten()));
        if !playing {
            game.rt.pose_still();
        }
        let frame = game.rt.draw_scaled(renderer, self.size, scale);
        let gizmo = renderer.selection.as_ref().and_then(|s| s.gizmo(&game.rt.sim.world));
        if let Some((e, old)) = preview {
            if let Some(t) = old {
                game.rt.sim.world.insert(e, t);
            } else {
                game.rt.sim.world.remove::<bhippi_engine::world::Transform>(e);
            }
        }
        let (can_undo, can_redo) = game.available();
        match frame {
            Ok(f) => {
                if let Some(w) = self.frames.as_mut() {
                    let published = w.write(f.width, f.height, &f.bgra).ok();
                    self.published = published;
                    if self.editing {
                        self.pick_sequence = published;
                        if published.is_some()
                            && (gizmo.is_some() || self.selection_visible || can_undo || can_redo)
                        {
                            self.selection_visible = gizmo.is_some();
                            self.emit(&Event::SceneSelection { gizmo, can_undo, can_redo });
                        }
                    }
                }
            }
            Err(e) => self.error(EngineError::new("render_failed", "", e)),
        }
        self.tell_state();
        if let Some(pixel) = self.placing {
            self.place_point(pixel);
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
        editing: false,
        refresh: false,
        pick_sequence: None,
        selection_visible: false,
        published: None,
        told: Default::default(),
        placing: None,
        pace: Pace::new(),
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
        if let Some(event) = player.pace.read(playing && player.frames.is_some()) {
            player.emit(&event);
        }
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
        // Stopped editors block on recv() until the next command. Publish
        // the result of this command before waiting for another one.
        player.draw();
    }
}
