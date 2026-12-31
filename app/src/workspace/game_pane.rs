//! The Game pane (engine plan §8, G2.16): the game of the project in front,
//! played by `bhippi.exe --player` in its own process and shown frame by
//! frame through shared memory (G2.5).
//!
//! By default it is only the viewport, with a small card at the top right:
//! Play, or Pause / Step / Stop while running (Stop puts the scene back
//! exactly as it was), the device chip (desktop, phone portrait or
//! landscape, tablet: the viewport takes that shape) and More (console and
//! stats, sliding over the viewport's edge). A folder without a game shows
//! a clean world (sky, sun, ground) to build in, kept in Bhippi's own folder
//! until the user saves it (`bhippi_game::blank`).
//!
//! It does no work when nothing changes: frames are read only while the
//! game runs or a picture is still on its way; a stopped or paused game
//! costs nothing.

mod bench;
mod folders;
mod gizmo;
mod hud;
mod inspector;
mod placing;
mod scene;
mod views;

use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bhippi_engine::control::{Command, Event, Mode};
use bhippi_engine::files::{Stamps, stamps};
use bhippi_engine::frames::FrameReader;
use bhippi_engine::input::DeviceEvent;
use bhippi_game::{PlayerHost, PlayerOptions};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::{
    RADIUS_SM, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_META, TEXT_UI, Theme, active_theme,
};
use gpui::{
    Bounds, Context, Corners, Entity, FocusHandle, KeyDownEvent, KeyUpEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Render, RenderImage, Window, canvas, div,
    prelude::*, px,
};

use super::game_content::{self as content, ContentPanel};
use super::studio::{StudioClosed, StudioView};
pub(super) use placing::{FileDrag, can_place, drag_card};

/// The Content panel beside the picture, and how wide the pane has to be for
/// it to open by itself.
const CONTENT_WIDTH: f32 = 268.;
const CONTENT_ROOM: f32 = 640.;

/// A file of the game to show in the Files pane.
pub(super) struct OpenFile {
    pub root: PathBuf,
    /// Relative to it.
    pub path: String,
}

impl gpui::EventEmitter<OpenFile> for GamePane {}

/// The user wants the engine to fill the window, or no longer.
pub(in crate::workspace) struct FullScreen;

impl gpui::EventEmitter<FullScreen> for GamePane {}

/// The editor's layout as text, to be kept.
pub(in crate::workspace) struct KeepLayout(String);

impl gpui::EventEmitter<KeepLayout> for GamePane {}

/// The project's HUD file.
const HUD: &str = "ui/hud.ui.json";
/// Key context of the game's stage: Tab there reaches the stage's own key
/// handler (see [`bind_stage_keys`]).
pub(crate) const STAGE_KEYS: &str = "GameStage";
/// The same while a game runs; `KeepsTab` also keeps Tab from switching chats.
const STAGE_PLAYING: &str = "GameStage KeepsTab";

/// Tab and Shift+Tab mean nothing to the workspace inside the stage and
/// the model editor, so they fall through to their key handlers instead of
/// moving focus. Bound after the focus keys: on a tie the later one wins.
pub fn bind_stage_keys(cx: &mut gpui::App) {
    cx.bind_keys([
        gpui::KeyBinding::new("tab", gpui::NoAction, Some(STAGE_KEYS)),
        gpui::KeyBinding::new("shift-tab", gpui::NoAction, Some(STAGE_KEYS)),
        // The model editor's Tab switches Object and Edit Mode.
        gpui::KeyBinding::new("tab", gpui::NoAction, Some("Studio")),
    ]);
}

/// Where the viewport was last laid out, and the window's scale.
type Placed = Rc<Cell<Option<(Bounds<Pixels>, f32)>>>;

/// The largest frame the player is asked for (its shared region's size).
const MAX_FRAME: (u32, u32) = (3840, 2160);
/// Console lines kept.
const CONSOLE_LINES: usize = 200;
/// After the last change, frames are still looked for this long.
const SETTLE: Duration = Duration::from_millis(500);
/// An edit may have to load a model before its picture comes.
const SLOW: Duration = Duration::from_secs(15);
/// How long the first picture of a level may take: every model is read and
/// every shader built.
const COLD: Duration = Duration::from_secs(180);

/// The shape the viewport takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Desktop,
    PhonePortrait,
    PhoneLandscape,
    Tablet,
}

/// Template tiles per row in the empty state.
const TEMPLATE_COLUMNS: usize = 2;

impl Device {
    const ALL: [Self; 4] = [Self::Desktop, Self::PhonePortrait, Self::PhoneLandscape, Self::Tablet];

    fn label(self) -> &'static str {
        match self {
            Self::Desktop => "Desktop",
            Self::PhonePortrait => "Phone",
            Self::PhoneLandscape => "Phone, landscape",
            Self::Tablet => "Tablet",
        }
    }

    fn glyph(self) -> Icon {
        match self {
            Self::Desktop => Icon::Monitor,
            Self::PhonePortrait | Self::PhoneLandscape => Icon::Smartphone,
            Self::Tablet => Icon::Devices,
        }
    }

    /// Width / height, or `None` to fill the pane.
    fn aspect(self) -> Option<f32> {
        match self {
            Self::Desktop => None,
            Self::PhonePortrait => Some(390.0 / 844.0),
            Self::PhoneLandscape => Some(844.0 / 390.0),
            Self::Tablet => Some(820.0 / 1180.0),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Run {
    /// No `game.json` in the folder.
    NoGame,
    Starting,
    Stopped,
    Playing,
    Paused,
    Failed(String),
}

/// An open panel from More.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Scene,
    Inspector,
    Plan,
    Library,
    Console,
    Stats,
}

pub struct GamePane {
    /// Model and Paint modes, while open.
    studio: Option<Entity<StudioView>>,
    /// The smoke run asked for the editor before the folder was known:
    /// whether it goes on to Paint.
    studio_when_ready: Option<bool>,
    focus: FocusHandle,
    /// The folder of the chat in front.
    workspace_folder: Option<PathBuf>,
    /// The game the user picked for a chat's folder, instead of the one
    /// found there. Each folder has its own: another chat shows its game.
    picked: HashMap<PathBuf, PathBuf>,
    /// The games found in the folder in front.
    found: Vec<PathBuf>,
    /// Games are looked for while there is none and the pane is open.
    looking: bool,
    /// Which look is going on: a new one ends the one before.
    look: u64,
    /// The folder's own game, left for the clean world because it does not
    /// open.
    aside: Option<PathBuf>,
    /// The folder's own game, waiting while a clean world is on show.
    waiting: Option<PathBuf>,
    /// The examples are shown over the clean world.
    examples: bool,
    /// The clean world could not be made: the card with the templates shows.
    no_blank: bool,
    open: bool,
    folder: Option<PathBuf>,
    /// The Content panel, and whether the user wants it (`None`: where there
    /// is room).
    content: Option<Entity<ContentPanel>>,
    content_wanted: Option<bool>,
    bench: bench::Bench,
    /// When the player was last started, to see what changed since.
    started: std::time::SystemTime,
    run: Run,
    host: Option<PlayerHost>,
    frames_name: String,
    reader: Option<FrameReader>,
    frame: Option<Arc<RenderImage>>,
    displayed: Option<(u64, u32, u32)>,
    tools: gizmo::Tools,
    views: views::Views,
    /// A paired phone looks at the picture.
    phone: Option<Arc<bhippi_phone::FrameTap>>,
    inspector: inspector::Inspector,
    scene: scene::Scene,
    hud: hud::HudTools,
    placing: Option<placing::Placing>,
    /// Where the side panel is: nothing is placed through it.
    panel: Rc<Cell<Option<Bounds<Pixels>>>>,
    stale: Vec<Arc<RenderImage>>,
    area: Placed,
    /// The frame size last sent to the player.
    sent_size: Option<(u32, u32)>,
    device: Device,
    device_menu: bool,
    more_menu: bool,
    side: Option<Side>,
    /// Made when the Library panel opens, gone when it closes.
    library: Option<gpui::Entity<super::game_library::LibraryPanel>>,
    console: Vec<String>,
    name: String,
    game_frame: u64,
    shown_frames: u64,
    /// When the last picture was shown.
    last_shown: Option<Instant>,
    fps: f32,
    fps_mark: (Instant, u64),
    /// How the player holds its drawing back: pictures a second, the drawn
    /// size as a part, and the limit.
    held: Option<(f32, f32, u32)>,
    /// Smoke: what is shown as held stays.
    held_demo: bool,
    ticking: bool,
    nav_drag: Option<(MouseButton, gpui::Point<Pixels>)>,
    boost: bool,
    fly_keys: [bool; 6],
    last_flight: Instant,
    speed: f32,
    awake_until: Instant,
    /// Until when the first picture of a level just loaded is waited for.
    picture_due: Option<Instant>,
    /// `plan.json` as last read, and when the file was last changed.
    plan: Option<bhippi_engine::files::kinds::PlanFile>,
    plan_stamp: Option<std::time::SystemTime>,
    plan_watch: bool,
    /// The game's files as the player was last told of them, and as they
    /// were a moment ago (a write still going on is waited for).
    files: Option<Stamps>,
    files_before: Option<Stamps>,
    files_watch: bool,
    /// An exported game: only the picture, playing from the start.
    standalone: bool,
    /// Play as soon as the folder is known (smoke keys).
    play_when_ready: bool,
    /// The player has the project loaded.
    loaded: bool,
}

impl GamePane {
    pub fn new(cx: &mut Context<Self>) -> Self {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Self {
            studio: None,
            studio_when_ready: None,
            focus: cx.focus_handle(),
            workspace_folder: None,
            picked: HashMap::new(),
            found: Vec::new(),
            looking: false,
            look: 0,
            aside: None,
            waiting: None,
            examples: false,
            no_blank: false,
            open: true,
            folder: None,
            content: None,
            content_wanted: None,
            bench: Default::default(),
            started: std::time::SystemTime::now(),
            run: Run::NoGame,
            host: None,
            frames_name: format!("Local\\bhippi-frames-{}-{n}", std::process::id()),
            reader: None,
            frame: None,
            displayed: None,
            tools: Default::default(),
            views: Default::default(),
            phone: None,
            inspector: Default::default(),
            scene: Default::default(),
            hud: Default::default(),
            placing: None,
            panel: Default::default(),
            stale: Vec::new(),
            area: Rc::new(Cell::new(None)),
            sent_size: None,
            device: Device::Desktop,
            device_menu: false,
            more_menu: false,
            side: None,
            library: None,
            console: Vec::new(),
            name: String::new(),
            game_frame: 0,
            shown_frames: 0,
            last_shown: None,
            fps: 0.0,
            fps_mark: (Instant::now(), 0),
            held: None,
            held_demo: false,
            ticking: false,
            nav_drag: None,
            boost: false,
            fly_keys: [false; 6],
            last_flight: Instant::now(),
            speed: 18.,
            awake_until: Instant::now(),
            picture_due: None,
            plan: None,
            plan_stamp: None,
            plan_watch: false,
            files: None,
            files_before: None,
            files_watch: false,
            standalone: false,
            play_when_ready: false,
            loaded: false,
        }
    }

    /// The folder of the chat in front: its game is shown, also one made
    /// later or inside a folder of it.
    pub(super) fn follow(&mut self, folder: Option<PathBuf>, cx: &mut Context<Self>) {
        self.open = true;
        if self.workspace_folder != folder {
            self.workspace_folder = folder;
            self.found.clear();
            self.aside = None;
            self.examples = false;
            self.no_blank = false;
            self.side = None;
            self.library = None;
            self.set_folder(self.target(), cx);
        }
        self.look_for_games(cx);
    }

    /// The pane was closed: nothing is looked for any more.
    pub(super) fn closed(&mut self) {
        self.open = false;
    }

    /// The folder to show for the chat in front.
    fn target(&self) -> Option<PathBuf> {
        let folder = self.workspace_folder.clone()?;
        Some(self.picked.get(&folder).filter(|p| p.is_dir()).cloned().unwrap_or(folder))
    }

    fn is_picked(&self) -> bool {
        self.workspace_folder.as_ref().is_some_and(|f| self.picked.contains_key(f))
    }

    /// Shows `root` for the chat in front from now on.
    fn pick(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        let folder = self.workspace_folder.clone().unwrap_or_default();
        self.picked.insert(folder, root.clone());
        self.aside = None;
        self.examples = false;
        self.switch_folder(Some(root), cx);
    }

    /// Where the clean worlds lie, outside every project.
    fn blanks() -> PathBuf {
        crate::diagnostics::data_dir()
            .unwrap_or_else(|| std::env::temp_dir().join("bhippi"))
            .join("new-games")
    }

    /// Whether the clean world is on show, not a game of the folder.
    fn is_blank(&self) -> bool {
        !self.standalone && self.folder.as_ref().is_some_and(|f| f.starts_with(Self::blanks()))
    }

    /// Nothing of the folder's own is on show.
    fn lacks_game(&self) -> bool {
        self.run == Run::NoGame || self.is_blank()
    }

    /// The user's folder: where a new game goes.
    fn home(&self) -> Option<PathBuf> {
        if self.is_blank() { self.target() } else { self.folder.clone() }
    }

    /// Opens the clean world of the folder in front.
    fn open_blank(&mut self, cx: &mut Context<Self>) {
        let Some(home) = self.target() else { return };
        match bhippi_game::blank::open(&Self::blanks(), &home) {
            Ok(root) => self.set_folder(Some(root), cx),
            Err(e) => {
                self.no_blank = true;
                self.folder = Some(home);
                self.run = Run::NoGame;
                self.log(format!("{}: {}", e.code, e.message));
                cx.notify();
            }
        }
    }

    /// The clean world instead of a game that does not open.
    fn leave_for_blank(&mut self, cx: &mut Context<Self>) {
        self.shut_down();
        if self.is_blank() {
            if let Some(Err(e)) = self.folder.take().map(|f| bhippi_game::blank::set_aside(&f)) {
                self.log(format!("{}: {}", e.code, e.message));
            }
        } else {
            self.aside = self.folder.take();
            self.waiting = self.aside.clone();
        }
        self.open_blank(cx);
    }

    /// Shows the folder's own game again.
    fn open_waiting(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.waiting.take() else { return };
        self.aside = None;
        self.set_folder(Some(root), cx);
    }

    /// Saves the clean world in the user's folder and goes on there.
    fn keep_blank(&mut self, cx: &mut Context<Self>) {
        let (Some(root), Some(home)) =
            (self.folder.clone().filter(|_| self.is_blank()), self.home())
        else {
            return;
        };
        // The player ends first: what it was told is written by then.
        self.shut_down();
        self.run = Run::Stopped;
        match bhippi_game::blank::keep(&root, &home) {
            Ok(game) => {
                self.pick(game, cx);
                let _ = std::fs::remove_dir_all(root);
            }
            Err(e) => {
                let why = format!("The game was not saved. {} {}", e.message, e.fix);
                self.log(why.clone());
                self.tools.error = Some(why);
            }
        }
        cx.notify();
    }

    /// Looks for games every few seconds, only while there is none to show.
    fn look_for_games(&mut self, cx: &mut Context<Self>) {
        if self.looking || self.standalone || !self.open || !self.lacks_game() {
            return;
        }
        self.looking = true;
        self.look += 1;
        let look = self.look;
        cx.spawn(async move |this, cx| {
            loop {
                let folder = this.update(cx, |this, _| {
                    if this.look != look {
                        return None;
                    }
                    let wanted = this.open && this.lacks_game();
                    let folder = this.workspace_folder.clone().filter(|_| wanted);
                    this.looking = folder.is_some();
                    folder
                });
                let Ok(Some(folder)) = folder else { break };
                let of = folder.clone();
                let found = cx
                    .background_spawn(async move {
                        let mut games = bhippi_game::find::games(&of);
                        // The one worked on last comes first.
                        games.sort_by_key(|g| {
                            let file = std::fs::metadata(g.join("game.json"));
                            std::cmp::Reverse(file.and_then(|m| m.modified()).ok())
                        });
                        games
                    })
                    .await;
                let told = this.update(cx, |this, cx| {
                    if this.look == look {
                        this.games_found(&folder, found, cx);
                    }
                    // Someone building in the clean world is rarely waiting.
                    if this.is_blank() { 5 } else { 2 }
                });
                let Ok(pause) = told else { break };
                cx.background_executor().timer(Duration::from_secs(pause)).await;
            }
        })
        .detach();
    }

    fn games_found(&mut self, folder: &Path, found: Vec<PathBuf>, cx: &mut Context<Self>) {
        if self.workspace_folder.as_deref() != Some(folder) || !self.lacks_game() {
            return;
        }
        // A picked folder still without a game waits for one of its own.
        let show = if self.is_picked() {
            self.target().filter(|t| t.join("game.json").is_file())
        } else {
            found.first().cloned()
        };
        let show = show.filter(|root| bhippi_game::find::opens(root));
        self.found = found;
        let waiting = show.clone().or_else(|| self.aside.clone());
        if self.waiting != waiting {
            self.waiting = waiting;
            cx.notify();
        }
        match show.filter(|root| self.aside.as_ref() != Some(root)) {
            Some(root) => {
                // Never taken from under someone's hands.
                let blank = self.folder.clone().filter(|_| self.is_blank());
                let busy = self.studio.is_some()
                    || matches!(self.run, Run::Playing | Run::Paused | Run::Starting);
                if blank.is_some_and(|b| busy || bhippi_game::blank::edited(&b)) {
                    return;
                }
                self.waiting = None;
                self.folder = None;
                self.set_folder(Some(root), cx);
            }
            None if !self.is_blank() && !self.no_blank => self.open_blank(cx),
            None => {}
        }
    }

    /// The project folder in front; a different one closes the running game.
    pub fn set_folder(&mut self, folder: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.folder == folder {
            return;
        }
        self.shut_down();
        self.close_studio(cx);
        self.folder = folder;
        let ready =
            self.game_root().is_some_and(|r| self.standalone || bhippi_game::find::opens(r));
        self.run = if ready { Run::Stopped } else { Run::NoGame };
        self.frame = None;
        self.name.clear();
        self.console.clear();
        self.open_content(cx);
        if self.library.is_some() {
            self.open_library(cx);
        }
        self.plan = None;
        self.plan_stamp = None;
        self.reload_plan();
        // The smoke run's keys wait for the game itself.
        let ready = ready && !self.is_blank();
        if self.play_when_ready && ready {
            self.play_when_ready = false;
            self.play(cx);
        }
        if ready && let Some(paint) = self.studio_when_ready.take() {
            self.demo_studio(paint, cx);
        }
        // Looked for at once, not when the pause of the last look is over.
        self.look += 1;
        self.looking = false;
        self.look_for_games(cx);
        cx.notify();
    }

    /// The smoke run's editor: a block with one face chosen, or clay on it.
    fn demo_studio(&mut self, paint: bool, cx: &mut Context<Self>) {
        self.open_studio(paint, cx);
        if let Some(studio) = &self.studio {
            studio.update(cx, |s, cx| s.demo(paint, cx));
        }
    }

    fn game_root(&self) -> Option<&Path> {
        self.folder.as_deref().filter(|f| f.join("game.json").is_file())
    }

    /// Makes the Content panel of the game in front.
    fn open_content(&mut self, cx: &mut Context<Self>) {
        if let Some(old) = self.content.take() {
            self.stale.extend(old.update(cx, |c, _| c.take_pictures()));
        }
        let Some(root) = self.game_root().filter(|_| !self.standalone).map(Path::to_owned) else {
            return;
        };
        let panel = cx.new(|cx| ContentPanel::new(root, &self.bench.layout, cx));
        cx.subscribe(&panel, |this, panel, _: &content::Kept, cx| {
            panel.read(cx).keep_in(&mut this.bench.layout);
            this.layout_changed(cx);
        })
        .detach();
        cx.subscribe(&panel, |this, panel, ask: &content::Open, cx| match ask {
            content::Open::Moved(from, to) => {
                if this.scene.file == *from {
                    this.send(Command::OpenScene { file: to.clone() }, cx);
                }
            }
            content::Open::Level(file) => {
                if this.prefab_blocks_play(cx) {
                    return;
                }
                if matches!(this.run, Run::Playing | Run::Paused) {
                    this.stop(cx);
                }
                this.send(Command::OpenScene { file: file.clone() }, cx);
                this.picture_due = Some(Instant::now() + COLD);
            }
            content::Open::Model(name) => {
                this.open_studio(false, cx);
                if let Some(studio) = &this.studio {
                    studio.update(cx, |s, cx| s.open(name, cx));
                }
            }
            content::Open::File(path) => {
                let root = panel.read(cx).root().clone();
                cx.emit(OpenFile { root, path: path.clone() });
            }
        })
        .detach();
        self.content = Some(panel);
    }

    /// Whether the Content panel is on show: asked for, or where there is
    /// room for it and the picture.
    fn content_shown(&self) -> bool {
        self.content.is_some()
            && self.content_wanted.unwrap_or_else(|| self.bench.room.get().0 >= CONTENT_ROOM)
    }

    fn toggle_content(&mut self, cx: &mut Context<Self>) {
        if self.bench() {
            self.more_menu = false;
            self.open_dock(None, cx);
            return;
        }
        self.content_wanted = Some(!self.content_shown());
        self.more_menu = false;
        cx.notify();
    }

    fn open_library(&mut self, cx: &mut Context<Self>) {
        let folder = self.folder.clone();
        let chosen = self.library.take().and_then(|p| p.read(cx).chosen());
        let panel = cx.new(|cx| super::game_library::LibraryPanel::new(folder, cx));
        if let Some(id) = chosen {
            panel.update(cx, |p, cx| p.choose(&id, cx));
        }
        cx.subscribe(&panel, |this, _, e: &super::game_library::Imported, cx| this.imported(e, cx))
            .detach();
        cx.subscribe(&panel, |this, _, e: &super::game_library::Lay, cx| this.lay(e, cx)).detach();
        self.library = Some(panel);
        self.aim_library(cx);
    }

    fn shut_down(&mut self) {
        if let Some(h) = self.host.take() {
            h.quit();
        }
        self.reader = None;
        self.displayed = None;
        self.tools.reset();
        self.reset_inspector();
        self.reset_scene();
        self.sent_size = None;
        self.ticking = false;
        self.loaded = false;
        if !self.held_demo {
            self.held = None;
        }
    }

    fn log(&mut self, line: String) {
        self.console.push(line);
        let over = self.console.len().saturating_sub(CONSOLE_LINES);
        self.console.drain(..over);
    }

    /// Starts the player and loads the project (first Play).
    fn start(&mut self, cx: &mut Context<Self>) -> bool {
        if self.host.is_some() {
            return true;
        }
        let Some(root) = self.game_root().map(Path::to_path_buf) else { return false };
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("bhippi.exe"));
        let mut options = PlayerOptions::new(exe, Mode::Editor);
        options.prefix = vec!["--player".into()];
        options.extra = vec!["--frames".into(), self.frames_name.clone()];
        self.started = std::time::SystemTime::now();
        match PlayerHost::spawn(options) {
            Ok(mut host) => {
                let _ = host.send(Command::Load { project: root, seed: None });
                self.log("Game player started.".into());
                self.host = Some(host);
                self.run = Run::Starting;
                (self.files, self.files_before) = (None, None);
                self.watch_files(cx);
                self.wake(cx);
                true
            }
            Err(e) => {
                self.run = Run::Failed(e.message.clone());
                cx.notify();
                false
            }
        }
    }

    fn send(&mut self, command: Command, cx: &mut Context<Self>) {
        if matches!(
            command,
            Command::Load { .. } | Command::Play | Command::Step { .. } | Command::Stop
        ) {
            self.tools.reset();
            self.reset_inspector();
            self.reset_scene();
            // Nothing is chosen any more: the Library has nothing to lay on.
            self.aim_library(cx);
        }
        if matches!(
            command,
            Command::ScenePlace { .. }
                | Command::SceneFields { .. }
                | Command::SceneLay { .. }
                | Command::SceneHistory { .. }
                | Command::ScenePrefab { .. }
                | Command::RemoveUnused { .. }
                | Command::PlacePreview { pixel: Some(_) }
        ) {
            // Until its picture, its answer or an error is here.
            self.awake_until = Instant::now() + SLOW;
        }
        if let Some(h) = self.host.as_mut()
            && let Err(e) = h.send(command)
        {
            self.run = Run::Failed(e.message);
        }
        self.wake(cx);
    }

    fn play(&mut self, cx: &mut Context<Self>) {
        if self.prefab_blocks_play(cx) {
            return;
        }
        if self.start(cx) {
            self.send(Command::Play, cx);
            self.run = Run::Playing;
            self.focus_viewport_soon(cx);
        }
    }

    fn pause(&mut self, cx: &mut Context<Self>) {
        self.send(Command::Pause, cx);
        self.run = Run::Paused;
    }

    fn step(&mut self, cx: &mut Context<Self>) {
        if self.start(cx) {
            self.send(Command::Step { frames: 1 }, cx);
            self.run = Run::Paused;
        }
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        self.send(Command::Stop, cx);
        self.run = Run::Stopped;
        self.ask_tree(cx);
    }

    /// Puts the keyboard on the viewport.
    pub(super) fn take_keys(&self, window: &mut Window) {
        window.focus(&self.focus);
    }

    fn focus_viewport_soon(&mut self, cx: &mut Context<Self>) {
        let focus = self.focus.clone();
        cx.defer(move |cx| {
            if let Some(w) = cx.active_window() {
                let _ = w.update(cx, |_, window, _| window.focus(&focus));
            }
        });
    }

    /// Keep reading events and frames for a while (or while playing).
    fn wake(&mut self, cx: &mut Context<Self>) {
        self.awake_until = self.awake_until.max(Instant::now() + SETTLE);
        cx.notify();
        if self.ticking {
            return;
        }
        self.ticking = true;
        cx.spawn(async move |this, cx| {
            // Twice as often as pictures are shown: the player has a beat of
            // its own, and a picture just missed waits for half as long.
            let beats = crate::beat::beats(|| crate::prefs::engine_frame_cap() as f32 * 2.0);
            while beats.recv().await.is_ok() {
                if !this.update(cx, |this, cx| this.tick(cx)).unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// One look at the player: events, then the newest frame. False when idle.
    fn end_navigation(&mut self) {
        self.nav_drag = None;
        self.fly_keys = [false; 6];
        self.boost = false;
    }
    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.ticking {
            return false;
        }
        if self.run != Run::Stopped {
            self.end_navigation();
        }
        if self.nav_drag.is_some() && self.fly_keys.iter().any(|x| *x) {
            let dt = self.last_flight.elapsed().as_secs_f32().min(0.1);
            self.last_flight = Instant::now();
            let mut travel: [f32; 3] = [0, 2, 4]
                .map(|i| f32::from(self.fly_keys[i] as u8) - f32::from(self.fly_keys[i + 1] as u8));
            let len = travel.iter().map(|a| a * a).sum::<f32>().sqrt().max(1.);
            let speed = self.speed * if self.boost { 3. } else { 1. };
            travel = travel.map(|v| v * speed * dt / len);
            self.send(
                Command::Navigate {
                    turn: [0.; 2],
                    travel,
                    orbit: false,
                    view: 0,
                    zoom: 1.,
                    at: None,
                },
                cx,
            );
        }
        let mut changed = false;
        while let Some(event) = self.host.as_mut().and_then(|h| h.recv(Duration::ZERO)) {
            changed = true;
            if matches!(event, Event::Error { .. } | Event::PlacePoint { .. }) {
                self.awake_until = Instant::now() + SETTLE;
            }
            match event {
                Event::SceneSelection { gizmo, can_undo, can_redo, others, .. }
                    if self.run == Run::Stopped =>
                {
                    self.tools.can_undo = can_undo;
                    self.tools.can_redo = can_redo;
                    self.selection_changed(gizmo, others, cx)
                }
                Event::Views { views } => self.cameras_came(views, cx),
                Event::Under { pixel, id, ground, .. } => self.under_came(pixel, id, ground, cx),
                Event::SceneDetails { details }
                    if matches!(self.run, Run::Stopped | Run::Paused) =>
                {
                    self.inspected(details, cx)
                }
                Event::SceneTree { rows, widgets } => self.tree_came(rows, widgets, cx),
                Event::EditorState { state } if self.run != Run::Playing => {
                    self.state_came(*state, cx)
                }
                Event::PlacePoint { position, at } => self.place_came(position, at, cx),
                Event::Unused { files } => self.unused_came(files, cx),
                Event::Loaded { name, scene, .. } => {
                    self.tools.reset();
                    self.reset_inspector();
                    let again = std::mem::replace(&mut self.loaded, true);
                    self.name = name;
                    if self.run == Run::Starting {
                        self.run = Run::Stopped;
                    }
                    self.scene_loaded(again, cx);
                    self.scene.file = scene;
                    // Its picture comes when the models are read.
                    self.picture_due = Some(Instant::now() + COLD);
                    self.send_views(cx);
                }
                Event::State { frame, .. } => self.game_frame = frame,
                Event::Stopped { .. } => self.game_frame = 0,
                Event::Log { text } => self.log(text),
                Event::Reloaded { file, ms } => self.log(format!("{file} reloaded, {ms:.0} ms")),
                Event::Load { cap, scale, held, limit, .. } if !self.held_demo => {
                    self.held = held.then_some((cap, scale, limit));
                }
                Event::Error { error } => {
                    if error.code == "scene_edit"
                        || (error.code == "scene_field" && !self.field_refused(&error, cx))
                    {
                        self.tools.error = Some(error.message.clone());
                    }
                    self.log(format!("{}: {}", error.code, error.message));
                    if !self.loaded && error.code != "no_game" {
                        // The project did not load: say why instead of an empty picture.
                        let fix = if error.fix.is_empty() {
                            String::new()
                        } else {
                            format!(" {}", error.fix)
                        };
                        self.run =
                            Run::Failed(format!("{} ({}){fix}", error.message, error.location));
                        self.shut_down();
                    } else if self.run == Run::Starting {
                        self.run = Run::Failed(error.message);
                    } else if self.run == Run::Playing && error.code.starts_with("script") {
                        self.run = Run::Paused;
                    }
                }
                _ => {}
            }
        }
        if self.reader.is_none() && self.host.is_some() {
            self.reader = FrameReader::open(&self.frames_name, MAX_FRAME.0, MAX_FRAME.1).ok();
            if self.reader.is_some() {
                self.log("Picture connected.".into());
            }
        }
        self.send_size();
        // Never more pictures than the settings allow.
        let least = Duration::from_secs_f32(0.8 / crate::prefs::engine_frame_cap().max(1) as f32);
        let due = self.last_shown.is_none_or(|t| t.elapsed() >= least);
        if let Some(f) = self.reader.as_mut().filter(|_| due).and_then(FrameReader::read)
            && let Some(buf) = image::RgbaImage::from_raw(f.width, f.height, f.bgra)
        {
            if self.sent_size == Some((f.width, f.height)) {
                self.awake_until = Instant::now() + SETTLE;
            }
            self.displayed = Some((f.sequence, f.width, f.height));
            let picture = Arc::new(RenderImage::new(vec![image::Frame::new(buf)]));
            self.stale.extend(self.frame.replace(picture.clone()));
            self.phone_frame();
            if self.picture_due.take().is_some()
                && self.views.as_played()
                && let Some(content) = &self.content
            {
                let file = self.scene.file.clone();
                content.update(cx, |c, cx| c.level_seen(file, picture, cx));
            }
            self.shown_frames += 1;
            self.last_shown = Some(Instant::now());
            changed = true;
            self.inspector_demo(cx);
            self.hud_shown(cx);
        }
        let now = Instant::now();
        let elapsed = now - self.fps_mark.0;
        if elapsed >= Duration::from_secs(1) {
            self.fps = (self.shown_frames - self.fps_mark.1) as f32 / elapsed.as_secs_f32();
            self.fps_mark = (now, self.shown_frames);
        }
        if changed {
            self.awake_until = self.awake_until.max(now + SETTLE / 5);
            cx.notify();
        }
        let go_on = self.host.is_some()
            && (self.run == Run::Playing
                || self.run == Run::Starting
                || now < self.awake_until
                || self.picture_due.is_some_and(|t| now < t));
        if !go_on {
            self.ticking = false;
            self.fps = 0.0;
        }
        go_on
    }

    /// The viewport's pixel rectangle inside the pane for the device shape.
    fn viewport(&self) -> Option<(Bounds<Pixels>, f32)> {
        let (b, scale) = self.area.get()?;
        let Some(aspect) = self.device.aspect() else { return Some((b, scale)) };
        let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
        let margin = 24.0;
        let (aw, ah) = ((w - 2.0 * margin).max(40.0), (h - 2.0 * margin).max(40.0));
        let (vw, vh) = if aw / ah > aspect { (ah * aspect, ah) } else { (aw, aw / aspect) };
        let origin = gpui::point(b.origin.x + px((w - vw) / 2.0), b.origin.y + px((h - vh) / 2.0));
        Some((Bounds::new(origin, gpui::size(px(vw), px(vh))), scale))
    }

    fn frame_size(b: Bounds<Pixels>, scale: f32) -> (u32, u32) {
        (
            ((f32::from(b.size.width) * scale).round() as u32).clamp(1, MAX_FRAME.0),
            ((f32::from(b.size.height) * scale).round() as u32).clamp(1, MAX_FRAME.1),
        )
    }

    fn send_size(&mut self) {
        let Some((b, scale)) = self.viewport() else { return };
        let size = Self::frame_size(b, scale);
        if self.sent_size != Some(size)
            && let Some(h) = self.host.as_mut()
        {
            let _ = h.send(Command::Resize { width: size.0, height: size.1 });
            self.sent_size = Some(size);
            // A cold renderer can take longer than the usual settle window.
            self.awake_until = Instant::now() + SLOW;
        }
    }

    /// Map logical pointer positions to the centred native-pixel image.
    /// During resize an older image can still be visible. Wait for the
    /// matching frame before accepting a scene pick.
    fn to_frame(
        (b, scale): (Bounds<Pixels>, f32),
        at: gpui::Point<Pixels>,
        scene: Option<(u32, u32)>,
    ) -> Option<(f32, f32)> {
        if !b.contains(&at) {
            return None;
        }
        let x = f32::from(at.x - b.origin.x) * scale;
        let y = f32::from(at.y - b.origin.y) * scale;
        let Some((w, h)) = scene else {
            return Some((x, y));
        };
        let width = f32::from(b.size.width) * scale;
        let height = f32::from(b.size.height) * scale;
        if Self::frame_size(b, scale) != (w, h) {
            return None;
        }
        let x = x - (width - w as f32) * 0.5;
        let y = y - (height - h as f32) * 0.5;
        (x >= 0.0 && y >= 0.0 && x < w as f32 && y < h as f32).then_some((x, y))
    }

    fn pointer(&mut self, at: gpui::Point<Pixels>, down: Option<bool>, cx: &mut Context<Self>) {
        if !self.standalone && matches!(self.run, Run::Stopped | Run::Paused) {
            if down == Some(true) {
                self.pick_at(at, cx);
            }
            return;
        }
        if self.run != Run::Playing {
            return;
        }
        if let Some((x, y)) = self.viewport().and_then(|v| Self::to_frame(v, at, None)) {
            self.send(Command::Pointer { x, y, down }, cx);
        }
    }

    /// Selects what the picture shows there: in a paused game only the HUD.
    fn pick_at(&mut self, at: gpui::Point<Pixels>, cx: &mut Context<Self>) {
        if let Some((sequence, w, h)) = self.displayed
            && self.sent_size == Some((w, h))
            && let Some(viewport) = self.viewport()
            && let Some((x, y)) = Self::to_frame(viewport, at, Some((w, h)))
        {
            self.send(
                Command::ScenePick {
                    sequence,
                    pixel: Some([x as u32, y as u32]),
                    mode: Default::default(),
                },
                cx,
            );
        }
    }

    fn key(&mut self, key: &str, down: bool, cx: &mut Context<Self>) {
        if self.run != Run::Playing {
            return;
        }
        let key = key.to_string();
        let event = if down { DeviceEvent::KeyDown { key } } else { DeviceEvent::KeyUp { key } };
        self.send(Command::Device { event }, cx);
    }

    /// An exported game's window: plays `folder` at once, with no controls.
    pub fn play_standalone(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        self.standalone = true;
        self.set_folder(Some(folder), cx);
        self.play(cx);
    }

    /// Reads `plan.json` again when it changed on disk; true when it did.
    fn reload_plan(&mut self) -> bool {
        let Some(path) = self.folder.as_ref().map(|f| f.join(bhippi_game::plan::PLAN_JSON)) else {
            return false;
        };
        let stamp = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if stamp == self.plan_stamp {
            return false;
        }
        self.plan_stamp = stamp;
        self.plan = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok());
        true
    }

    /// While the Plan panel is open, look at `plan.json` once a second (the
    /// agent's ticks show live); closed, nothing runs.
    fn watch_plan(&mut self, cx: &mut Context<Self>) {
        if self.plan_watch {
            return;
        }
        self.plan_watch = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let go_on = this
                    .update(cx, |this, cx| {
                        if this.side != Some(Side::Plan) {
                            this.plan_watch = false;
                            return false;
                        }
                        if this.reload_plan() {
                            cx.notify();
                        }
                        true
                    })
                    .unwrap_or(false);
                if !go_on {
                    break;
                }
            }
        })
        .detach();
    }

    /// While a game is open, look once a second whether someone else (an
    /// agent, another program) changed its files. Only file times are read,
    /// away from the interface.
    fn watch_files(&mut self, cx: &mut Context<Self>) {
        if self.files_watch || self.standalone {
            return;
        }
        self.files_watch = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let root = this.update(cx, |this, _| {
                    // A game that did not load is tried again once mended.
                    let open = this.host.is_some() || matches!(this.run, Run::Failed(_));
                    let root = this.game_root().filter(|_| open).map(Path::to_path_buf);
                    this.files_watch = root.is_some();
                    root
                });
                let Ok(Some(root)) = root else { break };
                let of = root.clone();
                let now = cx.background_executor().spawn(async move { stamps(&of) }).await;
                let told = this.update(cx, |this, cx| {
                    if this.game_root() == Some(root.as_path()) {
                        this.files_now(now, cx);
                    }
                });
                if told.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Tells the player what changed on disk: a stopped one reads the
    /// project again, a running one takes the new scripts.
    fn files_now(&mut self, now: Stamps, cx: &mut Context<Self>) {
        let settled = self.files_before.as_ref() == Some(&now);
        let news = self.files.as_ref() != Some(&now);
        if !settled {
            self.files_before = Some(now);
            return;
        }
        if news && let Some(content) = &self.content {
            content.update(cx, |c, cx| c.look(cx));
        }
        if matches!(self.run, Run::Failed(_)) {
            // Changed since it was read: by then it may be whole.
            let mended = match &self.files {
                Some(old) => *old != now,
                None => now.values().any(|(at, _)| *at > self.started),
            };
            self.files = Some(now);
            if mended {
                self.run = Run::Stopped;
                cx.notify();
            }
            return;
        }
        if !news || !self.loaded {
            return;
        }
        match self.run {
            Run::Stopped => {
                // Reading a changed project takes a moment.
                self.awake_until = Instant::now() + Duration::from_secs(3);
                self.send(Command::Refresh, cx);
            }
            Run::Playing | Run::Paused => {
                let old = self.files.as_ref();
                let changed: Vec<String> = now
                    .iter()
                    .filter(|(f, s)| {
                        f.starts_with("scripts/")
                            && f.ends_with(".ts")
                            && !f.ends_with(".d.ts")
                            && old.is_some_and(|o| o.get(*f) != Some(s))
                    })
                    .map(|(f, _)| f.clone())
                    .collect();
                for file in changed {
                    self.send(Command::ReloadScript { file }, cx);
                }
                // The rest waits in the player until the game stops.
                self.send(Command::Refresh, cx);
            }
            _ => return,
        }
        self.files = Some(now);
    }

    /// The smoke run (`pane-game-*` keys).
    fn facts(&self, cx: &gpui::App) -> serde_json::Value {
        let studio = self.studio.as_ref().map(|s| s.read(cx).smoke_facts());
        serde_json::json!({
            "picture": self.frame.is_some() && self.run != Run::Starting,
            "shown": self.shown_frames,
            "run": format!("{:?}", self.run),
            "game": self.game_root(),
            "blank": self.is_blank(),
            "tool": format!("{:?}", self.tools.tool),
            "selected": self.tools.selected.map(|g| serde_json::json!({
                "id": g.id, "world": g.world, "transform": g.transform,
            })),
            "others": self.tools.others,
            "dragging": self.dragging(),
            "error": self.tools.error.as_ref().map(ToString::to_string),
            "content": self.content.as_ref().map(|c| c.read(cx).smoke_facts()),
            "studio_ready": studio.as_ref().is_some_and(|s| s["ready"] == true),
            "studio": studio,
        })
    }

    fn demo_library(&mut self, what: &str, cx: &mut Context<Self>) {
        self.side = Some(Side::Library);
        self.open_library(cx);
        let place = match what {
            "library-shelf" => "vehicles",
            "library-cars" => "vehicles/cars",
            "library-homes" => "buildings/homes",
            "library-plants" => "plants",
            "library-materials" => "materials",
            _ => "",
        };
        if let Some(p) = &self.library {
            p.update(cx, |p, cx| {
                p.go_to(place, cx);
                if what == "library-item" {
                    p.choose("furniture/furniture-chair-slats", cx);
                }
            });
        }
        cx.notify();
    }

    pub fn demo(&mut self, what: &str, cx: &mut Context<Self>) {
        match what {
            "model-block" | "paint-clay" => {
                let paint = what == "paint-clay";
                if self.game_root().is_some() && !self.is_blank() {
                    self.demo_studio(paint, cx);
                } else {
                    self.studio_when_ready = Some(paint);
                }
            }
            "content" => self.content_wanted = Some(true),
            "just-play" => self.play(cx),
            "editor" => self.demo_bench(cx),
            "menu-create" | "menu-views" | "menu-object" => {
                let what = what.to_string();
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_secs(45)).await;
                    let _ = this.update(cx, |this, cx| this.demo_views(&what, cx));
                })
                .detach();
            }
            "views" => {
                self.demo_bench(cx);
                self.demo_views("views", cx);
            }
            "examples" => {
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_secs(4)).await;
                    let _ = this.update(cx, |this, cx| {
                        this.examples = true;
                        cx.notify();
                    });
                })
                .detach();
            }
            "device" => self.device = Device::PhonePortrait,
            "more" => self.more_menu = true,
            "tree" => self.demo_scene("tree", cx),
            "hud" => self.demo_scene("hud", cx),
            "hud-text" => self.demo_scene("hud-text", cx),
            "hud-phone" => {
                self.device = Device::PhonePortrait;
                self.demo_scene("hud", cx);
            }
            "prefab" => self.demo_scene("prefab", cx),
            "inspector" => self.demo_inspector("", cx),
            "inspector-mesh" => self.demo_inspector("mesh", cx),
            "inspector-error" => self.demo_inspector("error", cx),
            "plan" => {
                self.side = Some(Side::Plan);
                self.reload_plan();
            }
            "library" | "library-item" | "library-shelf" | "library-cars" | "library-homes"
            | "library-plants" | "library-materials" => {
                let what = what.to_string();
                // The pane closes its panels when it turns to the chat's folder.
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_secs(4)).await;
                    this.update(cx, |this, cx| this.demo_library(&what, cx)).ok();
                })
                .detach();
            }
            "held" => {
                self.demo("playing", cx);
                (self.held, self.held_demo) = (Some((38., 1., 80)), true);
                self.side = Some(Side::Stats);
            }
            "console" => self.side = Some(Side::Console),
            "stats" => self.side = Some(Side::Stats),
            "playing-console" => {
                self.side = Some(Side::Console);
                self.demo("playing", cx);
            }
            "play" | "playing" => {
                if self.game_root().is_some() && !self.is_blank() {
                    self.play(cx);
                } else {
                    self.play_when_ready = true;
                }
            }
            _ => {}
        }
        cx.notify();
    }
}

impl Drop for GamePane {
    fn drop(&mut self) {
        self.shut_down();
    }
}

// ---------------------------------------------------------------- looks

const BUTTON: f32 = 30.;
const GLYPH: f32 = 17.;
const CARD_RADIUS: f32 = 8.;

pub(super) fn card(theme: &Theme) -> gpui::Div {
    div()
        .bg(theme.bg_raised)
        .border_1()
        .border_color(theme.border)
        .rounded(px(CARD_RADIUS))
        .shadow_md()
}

/// Presses on a floating card stay on it (never reach the game below).
pub(super) fn own_presses<E: InteractiveElement>(e: E) -> E {
    // Nor are drops and the wheel for the stage beneath.
    e.occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
}

pub(super) fn button(
    id: impl Into<gpui::ElementId>,
    glyph: Icon,
    on: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let hover = theme.bg_hover;
    div()
        .id(id)
        .flex_none()
        .size(px(BUTTON))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(RADIUS_SM))
        .cursor_pointer()
        .border_1()
        .border_color(if on { theme.accent } else { gpui::transparent_black().into() })
        .when(on, |d| d.bg(theme.bg_active))
        .hover(move |s| s.bg(hover))
        .child(icon(glyph).size(px(GLYPH)).text_color(match glyph {
            Icon::Play => theme.accent_green,
            Icon::Stop => theme.danger,
            _ if on => theme.accent,
            _ => theme.text,
        }))
}

pub(super) fn divider(theme: &Theme) -> gpui::Div {
    div().flex_none().w(px(1.)).h(px(16.)).mx(px(SPACE_XS)).bg(theme.border)
}

pub(super) fn menu_row(
    id: impl Into<gpui::ElementId>,
    glyph: Icon,
    label: &str,
    on: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let hover = theme.bg_hover;
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(SPACE_SM))
        .h(px(28.))
        .px(px(SPACE_SM))
        .rounded(px(RADIUS_SM))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .text_size(px(TEXT_UI))
        .text_color(if on { theme.accent } else { theme.text })
        .child(icon(glyph).size(px(GLYPH)).text_color(if on {
            theme.accent
        } else {
            theme.text_muted
        }))
        .child(label.to_string())
}

/// A muted label over a clear value.
pub(super) fn fact(label: &str, value: String, theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .justify_between()
        .gap(px(SPACE_MD))
        .text_size(px(TEXT_META))
        .child(div().text_color(theme.text_muted).child(label.to_string()))
        .child(div().text_color(theme.text).child(value))
}

impl GamePane {
    /// Opens Model or Paint mode over the scene.
    fn open_studio(&mut self, paint: bool, cx: &mut Context<Self>) {
        let Some(root) = self.game_root().map(Path::to_owned) else { return };
        self.side = None;
        self.more_menu = false;
        self.device_menu = false;
        let studio = cx.new(|cx| StudioView::new(root, paint, cx));
        cx.subscribe(&studio, |this, _, _: &StudioClosed, cx| this.close_studio(cx)).detach();
        self.studio = Some(studio);
        cx.notify();
    }

    fn close_studio(&mut self, cx: &mut Context<Self>) {
        if let Some(studio) = self.studio.take() {
            self.stale.extend(studio.update(cx, |s, _| s.take_pictures()));
            cx.notify();
        }
    }

    fn controls(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let running = matches!(self.run, Run::Playing | Run::Paused);
        let mut row = div().flex().items_center().p(px(SPACE_XS)).gap(px(2.));
        if let Some((cap, scale, limit)) = self.held.filter(|_| self.run == Run::Playing) {
            let mut how = format!("at most {cap:.0} pictures a second");
            if scale < 1.0 {
                how.push_str(&format!(", drawn at {:.0} % size", scale * 100.));
            }
            row = row
                .child(
                    div()
                        .id("game-held")
                        .flex()
                        .items_center()
                        .gap(px(SPACE_XS))
                        .px(px(SPACE_XS))
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_muted)
                        .child(icon(Icon::Gauge).size(px(12.)).text_color(theme.text_muted))
                        .child(format!("Held at {limit} %"))
                        .tooltip(bhippi_ui::kit::tooltip(format!(
                            "The graphics card is at your load limit, so the game is drawn gently: {how}. The game itself runs at full speed."
                        ))),
                )
                .child(divider(theme));
        }
        let width = self.area.get().map_or(0., |(b, _)| f32::from(b.size.width));
        if !self.standalone && width >= 230. {
            row = row
                .child(
                    button("quick-content", Icon::FolderOpen, self.content_shown(), theme)
                        .tooltip(bhippi_ui::kit::tooltip("Content - Everything in this game"))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_content(cx))),
                )
                .when(running || width < 270., |d| d.child(divider(theme)));
        }
        if !running && !self.standalone && width >= 270. {
            for (id, glyph, side, tip) in [
                (
                    "quick-scene",
                    Icon::SceneTree,
                    Side::Scene,
                    "Scene - Select and duplicate objects",
                ),
                (
                    "quick-inspector",
                    Icon::InspectFields,
                    Side::Inspector,
                    "Inspector - Edit the selected object",
                ),
                (
                    "quick-library",
                    Icon::AssetShelf,
                    Side::Library,
                    "Library - Drag a model into the scene",
                ),
            ] {
                row = row.child(
                    button(id, glyph, self.side == Some(side), theme)
                        .tooltip(bhippi_ui::kit::tooltip(tip))
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle_panel(side, cx))),
                );
            }
            row = row.child(divider(theme));
        }
        if !running && !self.standalone && (width < 270. || width >= 340.) {
            row = row.children(self.make_buttons(theme, cx));
            row = row.child(divider(theme));
        }
        row = row.children(self.run_buttons(theme, cx)).child(divider(theme));
        row = row.child(self.device_button(theme, cx)).child(self.more_button(theme, cx));
        if !self.standalone && width >= 300. {
            row = row.child(self.full_button(theme, cx));
        }
        own_presses(card(theme).id("game-controls").child(row))
    }

    /// Play, or Pause, Step and Stop while it runs.
    fn run_buttons(&self, theme: &Theme, cx: &mut Context<Self>) -> Vec<gpui::Stateful<gpui::Div>> {
        let mut row = vec![if self.run == Run::Playing {
            button("game-pause", Icon::Pause, false, theme)
                .tooltip(bhippi_ui::kit::tooltip("Pause"))
                .on_click(cx.listener(|this, _, _, cx| this.pause(cx)))
        } else {
            button("game-play", Icon::Play, false, theme)
                .when(self.scene.state.scope.is_some(), |b| b.opacity(0.38))
                .tooltip(bhippi_ui::kit::tooltip(if self.run == Run::Paused {
                    "Resume"
                } else {
                    "Play"
                }))
                .on_click(cx.listener(|this, _, _, cx| this.play(cx)))
        }];
        if matches!(self.run, Run::Playing | Run::Paused) {
            row.push(
                button("game-step", Icon::StepForward, false, theme)
                    .tooltip(bhippi_ui::kit::tooltip("Step one frame"))
                    .on_click(cx.listener(|this, _, _, cx| this.step(cx))),
            );
            row.push(
                button("game-stop", Icon::Stop, false, theme)
                    .tooltip(bhippi_ui::kit::tooltip("Stop (puts the scene back as it was)"))
                    .on_click(cx.listener(|this, _, _, cx| this.stop(cx))),
            );
        }
        row
    }

    fn make_buttons(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::Stateful<gpui::Div>> {
        [
            ("game-model", Icon::Cube, "Model an asset", false),
            ("game-paint", Icon::Palette, "Paint an asset", true),
        ]
        .into_iter()
        .map(|(id, glyph, tip, paint)| {
            button(id, glyph, false, theme)
                .tooltip(bhippi_ui::kit::tooltip(tip))
                .on_click(cx.listener(move |this, _, _, cx| this.open_studio(paint, cx)))
        })
        .collect()
    }

    fn device_button(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        button("game-device", self.device.glyph(), self.device_menu, theme)
            .tooltip(bhippi_ui::kit::tooltip(format!("Device: {}", self.device.label())))
            .on_click(cx.listener(|this, _, _, cx| {
                this.device_menu = !this.device_menu;
                this.more_menu = false;
                cx.notify();
            }))
    }

    fn more_button(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        button("game-more", Icon::Ellipsis, self.more_menu, theme)
            .tooltip(bhippi_ui::kit::tooltip("Project folder, tools and panels"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.more_menu = !this.more_menu;
                this.device_menu = false;
                cx.notify();
            }))
    }

    fn device_menu(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let mut list = div().flex().flex_col().p(px(SPACE_XS)).min_w(px(180.));
        for d in Device::ALL {
            list = list.child(
                menu_row(
                    gpui::SharedString::from(format!("game-device-{d:?}")),
                    d.glyph(),
                    d.label(),
                    d == self.device,
                    theme,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.device = d;
                    this.device_menu = false;
                    this.wake(cx);
                })),
            );
        }
        own_presses(card(theme).id("game-device-menu").child(list))
    }

    fn toggle_panel(&mut self, side: Side, cx: &mut Context<Self>) {
        self.device_menu = false;
        if self.bench() && matches!(side, Side::Scene | Side::Inspector) {
            self.more_menu = false;
            self.inspector_refresh();
            self.ask_tree(cx);
            cx.notify();
            return;
        }
        self.side = if self.side == Some(side) { None } else { Some(side) };
        self.more_menu = false;
        self.library = None;
        if self.side == Some(Side::Inspector) {
            self.open_inspector(cx);
        }
        if self.side == Some(Side::Library) {
            self.open_library(cx);
        }
        self.ask_tree(cx);
        if self.side == Some(Side::Plan) {
            self.reload_plan();
            self.watch_plan(cx);
        }
        cx.notify();
    }

    fn more_menu(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let row =
            |id: &'static str, glyph, label: &'static str, side: Side, cx: &mut Context<Self>| {
                menu_row(id, glyph, label, self.side == Some(side), theme).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.toggle_panel(side, cx);
                    },
                ))
            };
        own_presses(
            card(theme).id("game-more-menu").child(
                div()
                    .flex()
                    .flex_col()
                    .p(px(SPACE_XS))
                    .min_w(px(180.))
                    .when(self.run == Run::Stopped, |d| {
                        d.child(div().w(px(224.)).child(self.folder_tools(theme, cx)))
                            .child(
                                menu_row("menu-model", Icon::Cube, "Model", false, theme).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.more_menu = false;
                                        this.open_studio(false, cx);
                                    }),
                                ),
                            )
                            .child(
                                menu_row("menu-paint", Icon::Palette, "Paint", false, theme)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.more_menu = false;
                                        this.open_studio(true, cx);
                                    })),
                            )
                    })
                    .child(
                        menu_row(
                            "game-content",
                            Icon::FolderOpen,
                            "Content",
                            self.content_shown(),
                            theme,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_content(cx))),
                    )
                    .child(row("game-scene", Icon::SceneTree, "Scene", Side::Scene, cx))
                    .child(row(
                        "game-inspector",
                        Icon::InspectFields,
                        "Inspector",
                        Side::Inspector,
                        cx,
                    ))
                    .child(row("game-plan", Icon::ListTodo, "Plan", Side::Plan, cx))
                    .child(row("game-library", Icon::AssetShelf, "Library", Side::Library, cx))
                    .child(row("game-console", Icon::Terminal, "Console", Side::Console, cx))
                    .child(row("game-stats", Icon::Gauge, "Stats", Side::Stats, cx))
                    .child(div().h(px(1.)).my(px(SPACE_XS)).bg(theme.border))
                    .child(
                        menu_row("game-export", Icon::ArrowUp, "Export for Windows", false, theme)
                            .tooltip(bhippi_ui::kit::tooltip(
                                "Make a folder with the game's .exe, in Documents\\Bhippi games",
                            ))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.more_menu = false;
                                this.side = Some(Side::Console);
                                let Some(root) = this.folder.clone() else { return };
                                let program = std::env::current_exe().unwrap_or_default();
                                let line = match bhippi_game::export::windows(
                                    &root,
                                    &program,
                                    &bhippi_game::export::default_out(),
                                ) {
                                    Ok(e) => format!(
                                        "Exported: {} ({:.0} MB)",
                                        e.exe.display(),
                                        e.bytes as f64 / 1e6
                                    ),
                                    Err(e) => format!("Export failed: {} {}", e.message, e.fix),
                                };
                                this.log(line);
                                cx.notify();
                            })),
                    ),
            ),
        )
    }

    fn side_panel(
        &self,
        side: Side,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        // The library is tall, but stays inside a short pane.
        let (across, pane) = self
            .area
            .get()
            .map_or((600., 600.), |(b, _)| (f32::from(b.size.width), f32::from(b.size.height)));
        // The inspector leaves the strip and the tools at the bottom free.
        let below = if matches!(side, Side::Inspector | Side::Scene) { 164. } else { 64. };
        let mut room = (pane - below).clamp(240., 560.);
        if self.crowded() {
            room -= 60. * self.messages(theme, cx).len() as f32;
        }
        if side == Side::Scene {
            // A narrow pane keeps some of the picture in sight.
            let most = if across < 620. { pane * 0.5 } else { room };
            room = self.tree_height().min(most).min(room);
        }
        let wide = if side == Side::Library { 324. } else { 300. };
        // One click from any of them to any other; the open one has its name.
        let views = [
            (Side::Scene, "Scene", Icon::SceneTree),
            (Side::Inspector, "Inspector", Icon::InspectFields),
            (Side::Library, "Library", Icon::AssetShelf),
            (Side::Plan, "Plan", Icon::ListTodo),
            (Side::Console, "Console", Icon::Terminal),
            (Side::Stats, "Stats", Icon::Gauge),
        ];
        let tabs = views.into_iter().map(|(view, name, glyph)| {
            if view == side {
                return div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_XS))
                    .h(px(24.))
                    .px(px(SPACE_SM))
                    .rounded(px(6.))
                    .bg(theme.bg_active)
                    .text_size(px(TEXT_UI))
                    .text_color(theme.text)
                    .child(icon(glyph).size(px(GLYPH)).text_color(theme.text))
                    .child(name)
                    .into_any_element();
            }
            button(gpui::SharedString::from(format!("game-side-{name}")), glyph, false, theme)
                .tooltip(bhippi_ui::kit::tooltip(name))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_panel(view, cx)))
                .into_any_element()
        });
        let tabs: Vec<_> = tabs.collect();
        let folds = (side == Side::Scene).then(|| self.folds_button(theme, cx)).flatten();
        let header = div()
            .flex()
            .items_center()
            .gap(px(1.))
            .px(px(SPACE_XS))
            .py(px(SPACE_XS))
            .border_b_1()
            .border_color(theme.border)
            .children(tabs)
            .child(div().flex_1())
            .children(folds)
            .child(
                button("game-side-close", Icon::Close, false, theme)
                    .tooltip(bhippi_ui::kit::tooltip("Close"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.side = None;
                        this.library = None;
                        cx.notify();
                    })),
            );
        let body = self.side_body(side, theme, window, cx);
        // Short when there is nothing to list.
        let inspecting =
            side == Side::Scene || (side == Side::Inspector && self.inspector.name().is_some());
        let panel = self.panel.clone();
        own_presses(
            card(theme)
                .id("game-side")
                .w(px(f32::min(wide, across - 2. * SPACE_SM)))
                .max_h(px(420.))
                .when(side == Side::Library || inspecting, |d| d.h(px(room)).max_h(px(room)))
                .flex()
                .flex_col()
                .relative()
                .child(
                    canvas(move |b, _, _| panel.set(Some(b)), |_, _, _, _| ()).absolute().inset_0(),
                )
                .child(header)
                .child(body),
        )
    }

    /// What a panel shows, under its title.
    fn side_body(
        &self,
        side: Side,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        match side {
            Side::Scene => self.scene_body(theme, window, cx),
            Side::Inspector => self.inspector_body(theme, window, cx),
            Side::Plan => self.plan_body(theme, cx),
            Side::Library => div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .children(self.library.clone())
                .into_any_element(),
            Side::Console => {
                let mut lines = div()
                    .id("game-console-lines")
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .p(px(SPACE_SM))
                    .overflow_y_scroll()
                    .flex_1();
                if self.console.is_empty() {
                    lines = lines.child(
                        div()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_muted)
                            .child("Nothing logged yet. Scripts write here with engine.log()."),
                    );
                }
                for l in &self.console {
                    lines = lines.child(
                        div()
                            .text_size(px(TEXT_META))
                            .font_family(bhippi_ui::theme::FONT_MONO)
                            .text_color(theme.text)
                            .child(l.clone()),
                    );
                }
                lines.into_any_element()
            }
            Side::Stats => {
                let size = self.sent_size.map_or("—".to_string(), |(w, h)| format!("{w} × {h}"));
                let state = match &self.run {
                    Run::Playing => "Playing",
                    Run::Paused => "Paused",
                    Run::Stopped => "Stopped",
                    Run::Starting => "Starting",
                    Run::Failed(_) => "Failed",
                    Run::NoGame => "No game",
                };
                div()
                    .flex()
                    .flex_col()
                    .gap(px(SPACE_XS))
                    .p(px(SPACE_SM))
                    .child(fact(
                        "Game",
                        if self.name.is_empty() { "—".into() } else { self.name.clone() },
                        theme,
                    ))
                    .child(fact("State", state.into(), theme))
                    .child(fact("Frame", self.game_frame.to_string(), theme))
                    .child(fact("Shown per second", format!("{:.0}", self.fps), theme))
                    .child(fact("Picture size", size, theme))
                    .child(fact(
                        "Held back",
                        self.held.map_or("No".into(), |(cap, scale, _)| {
                            format!("{cap:.0} a second, {:.0} % size", scale * 100.)
                        }),
                        theme,
                    ))
                    .child(fact("Device", self.device.label().into(), theme))
                    .into_any_element()
            }
        }
    }

    /// The Plan panel: progress, then each phase with its tasks and tests.
    /// A filled tick means the engine's checks passed it; a dashed ring
    /// means done but not checked yet.
    fn plan_body(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::AnyElement {
        use bhippi_engine::files::kinds::Status;
        let Some(plan) = &self.plan else {
            return div()
                .p(px(SPACE_SM))
                .flex()
                .flex_col()
                .gap(px(SPACE_XS))
                .child(div().text_size(px(TEXT_UI)).text_color(theme.text).child("No plan yet"))
                .child(div().text_size(px(TEXT_META)).text_color(theme.text_muted).child(
                    "Describe the game in chat: the agent writes plan.json first, and its checkboxes tick here as the engine checks each part.",
                ))
                .into_any_element();
        };
        let mark = |s: Status| -> (Icon, gpui::Rgba) {
            match s {
                Status::Passed => (Icon::CircleCheck, theme.accent_green),
                Status::Done => (Icon::CircleDashed, theme.accent),
                Status::Failed | Status::Blocked => (Icon::AlertTriangle, theme.danger),
                Status::NeedsClarification => (Icon::AlertTriangle, theme.text_muted),
                _ => (Icon::Circle, theme.text_muted),
            }
        };
        let line = |s: Status, text: String, indent: f32| {
            let (glyph, color) = mark(s);
            div()
                .flex()
                .items_start()
                .gap(px(SPACE_XS))
                .pl(px(indent))
                .child(div().pt(px(1.)).child(icon(glyph).size(px(13.)).text_color(color)))
                .child(div().flex_1().text_size(px(TEXT_META)).text_color(theme.text).child(text))
        };
        let (passed, total) = bhippi_game::plan::progress(plan);
        let mut body = div()
            .id("game-plan-list")
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(SPACE_SM))
            .overflow_y_scroll()
            .flex_1()
            .child(fact("Requirements passed", format!("{passed} of {total}"), theme))
            .child(fact(
                "Approved",
                if plan.approved { "Yes".into() } else { "Not yet".into() },
                theme,
            ))
            .child(div().h(px(1.)).my(px(SPACE_XS)).bg(theme.border));
        for p in &plan.phases {
            let (glyph, color) = mark(p.status);
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_XS))
                    .mt(px(SPACE_XS))
                    .child(icon(glyph).size(px(14.)).text_color(color))
                    .child(
                        div()
                            .text_size(px(TEXT_UI))
                            .text_color(theme.text)
                            .child(format!("{} · {}", p.id, p.name)),
                    ),
            );
            for t in &p.tasks {
                body = body.child(line(t.status, t.text.clone(), 18.));
            }
            for t in &p.tests {
                let lock = if t.locked { " (locked)" } else { "" };
                body = body.child(line(t.status, format!("Test {}{lock}", t.file), 18.));
            }
        }
        // A plan change waiting for the user's OK.
        if let Some(a) = plan
            .amendments
            .last()
            .filter(|a| a.state == bhippi_engine::files::kinds::AmendmentState::Waiting)
        {
            let decide = |approve: bool| {
                cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, _, cx| {
                    if let Some(root) = this.folder.clone()
                        && let Ok(mut l) = bhippi_game::plan::Ledger::load(&root)
                        && let Err(e) = l.decide(approve, bhippi_game::plan::Actor::User)
                    {
                        this.log(format!("{}: {}", e.code, e.message));
                    }
                    this.plan_stamp = None;
                    this.reload_plan();
                    cx.notify();
                })
            };
            let action = |id: &'static str, label: &'static str, primary: bool| {
                div()
                    .id(id)
                    .h(px(26.))
                    .px(px(SPACE_SM))
                    .flex()
                    .items_center()
                    .rounded(px(RADIUS_SM))
                    .cursor_pointer()
                    .text_size(px(TEXT_META))
                    .when(primary, |d| d.bg(theme.accent).text_color(theme.bg))
                    .when(!primary, |d| d.bg(theme.bg_active).text_color(theme.text))
                    .child(label)
            };
            body = body.child(
                div()
                    .mt(px(SPACE_SM))
                    .p(px(SPACE_SM))
                    .rounded(px(RADIUS_SM))
                    .border_1()
                    .border_color(theme.accent)
                    .flex()
                    .flex_col()
                    .gap(px(SPACE_XS))
                    .child(
                        div()
                            .text_size(px(TEXT_UI))
                            .text_color(theme.text)
                            .child("Plan change waiting for you"),
                    )
                    .child(
                        div()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_muted)
                            .child(a.reason.clone()),
                    )
                    .children(a.changes.iter().map(|c| {
                        div()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text)
                            .child(format!("• {c}"))
                    }))
                    .child(
                        div()
                            .flex()
                            .gap(px(SPACE_XS))
                            .mt(px(SPACE_XS))
                            .child(
                                action("game-plan-approve", "Approve", true)
                                    .tooltip(bhippi_ui::kit::tooltip(
                                        "Apply this change to the plan",
                                    ))
                                    .on_click(decide(true)),
                            )
                            .child(
                                action("game-plan-decline", "Decline", false)
                                    .tooltip(bhippi_ui::kit::tooltip("Keep the plan as it is"))
                                    .on_click(decide(false)),
                            ),
                    ),
            );
        }
        let blocked: Vec<_> = plan.blockers.iter().filter(|b| !b.resolved).collect();
        if !blocked.is_empty() {
            body = body.child(div().h(px(1.)).my(px(SPACE_XS)).bg(theme.border));
            for b in blocked {
                body = body.child(line(Status::Blocked, format!("{}: {}", b.id, b.reason), 0.));
            }
        }
        if !plan.open_questions.is_empty() {
            body = body.child(div().h(px(1.)).my(px(SPACE_XS)).bg(theme.border));
            for q in &plan.open_questions {
                body = body.child(line(Status::NeedsClarification, q.clone(), 0.));
            }
        }
        body.into_any_element()
    }

    fn choose_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = bhippi_ui::outside::prompt_for_paths(
            cx,
            gpui::PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some("Open game folder".into()),
            },
        );
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            this.update_in(cx, |this, _, cx| {
                // The folder may hold its game deeper inside.
                let root = bhippi_game::find::games(&path).into_iter().next().unwrap_or(path);
                this.pick(root, cx);
            })
            .ok();
        })
        .detach();
    }

    fn switch_folder(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        self.more_menu = false;
        self.device_menu = false;
        self.side = None;
        self.library = None;
        if self.folder == path {
            self.shut_down();
            self.folder = None;
            self.run = Run::NoGame;
            self.frame = None;
        }
        self.set_folder(path, cx);
        cx.notify();
    }

    fn folder_tools(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let home = self.home();
        let path = home
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "Choose a folder".into());
        div()
            .w_full()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(SPACE_XS))
            .child(
                button("pick-game-folder", Icon::FolderOpen, false, theme)
                    .tooltip(bhippi_ui::kit::tooltip(
                        "Open a game or choose a folder for a new one",
                    ))
                    .on_click(cx.listener(|this, _, window, cx| this.choose_folder(window, cx))),
            )
            .child(
                div()
                    .id("game-destination")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(TEXT_UI))
                    .text_color(theme.text_muted)
                    .tooltip(bhippi_ui::kit::tooltip(path.clone()))
                    .child(
                        home.as_deref()
                            .and_then(Path::file_name)
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or(path),
                    ),
            )
            .when(self.is_picked(), |d| {
                d.child(
                    button("follow-workspace", Icon::Undo, false, theme)
                        .tooltip(bhippi_ui::kit::tooltip("Back to this chat's own game"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(folder) = this.workspace_folder.clone() {
                                this.picked.remove(&folder);
                            }
                            (this.aside, this.examples) = (None, false);
                            this.switch_folder(this.workspace_folder.clone(), cx);
                            this.look_for_games(cx);
                        })),
                )
            })
    }

    /// A template tile: makes the project in this folder and loads it.
    fn template_tile(
        &self,
        t: &'static bhippi_game::templates::Template,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let daylight = t.key == "daylight";
        let glyph = match t.key {
            "daylight" => Icon::Daylight,
            "runner" => Icon::Zap,
            "physics-puzzle" => Icon::Cube,
            "platformer" => Icon::Grid,
            _ => Icon::Star,
        };
        let hover = theme.bg_hover;
        div()
            .id(gpui::SharedString::from(format!("game-template-{}", t.key)))
            .min_w_0()
            .p(px(12.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(theme.border)
            .bg(theme.bg)
            .when(daylight, |d| d.bg(theme.warn_soft).border_color(theme.warn))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .tooltip(bhippi_ui::kit::tooltip(format!("Start from {} in this folder", t.name)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_XS))
                    .child(
                        icon(glyph)
                            .size(px(if daylight { 24. } else { 17. }))
                            .text_color(if daylight { theme.warn } else { theme.accent }),
                    )
                    .child(div().text_size(px(TEXT_UI)).text_color(theme.text).child(if daylight {
                        "Blank scene"
                    } else {
                        t.name
                    }))
                    .child(div().flex_1())
                    .child(
                        div().text_size(px(10.)).text_color(theme.text_muted).child(if t.two_d {
                            "2D"
                        } else {
                            "3D"
                        }),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child(match t.key {
                        "runner" => "Switch lanes and jump over obstacles.",
                        "physics-puzzle" => "Push boxes off a table with physics.",
                        "platformer" => "Run and jump across a tile level.",
                        "top-down" => "Explore and collect coins.",
                        _ => t.about,
                    }),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                let Some(folder) = this.home() else { return };
                match bhippi_game::templates::create_in_folder(&folder, t.key) {
                    Ok(root) => this.pick(root, cx),
                    Err(e) => {
                        let why = format!("{} {}", e.message, e.fix);
                        this.examples = false;
                        if this.is_blank() {
                            this.tools.error = Some(why);
                        } else {
                            this.run = Run::Failed(why);
                        }
                    }
                }
                cx.notify();
            }))
    }

    fn empty(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        // A two-column grid: each row is as tall as its taller tile, and the
        // text wraps inside its column (a wrapping flex row was measured
        // without its later rows, so they spilled out of the card).
        let tiles = div()
            .w_full()
            .grid()
            .grid_cols(TEMPLATE_COLUMNS as u16)
            .gap(px(SPACE_SM))
            .mt(px(SPACE_SM))
            .children(
                bhippi_game::templates::ALL
                    .iter()
                    .filter(|t| t.key != "daylight")
                    .map(|t| self.template_tile(t, theme, cx).into_any_element())
                    .collect::<Vec<_>>(),
            );
        let blank = bhippi_game::templates::find("daylight").expect("built-in daylight scene");
        div().id("game-empty").size_full().overflow_y_scroll().p(px(SPACE_MD)).child(
            div().w_full().min_h_full().flex().items_center().justify_center().child(
                card(theme)
                    .w_full()
                    .max_w(px(484.))
                    .p(px(18.))
                    .flex()
                    .flex_col()
                    .gap(px(SPACE_SM))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(SPACE_SM))
                            .child(icon(Icon::Wireframe).size(px(22.)).text_color(theme.accent))
                            .child(
                                div()
                                    .flex_1()
                                    .text_size(px(18.))
                                    .text_color(theme.text)
                                    .child("New game"),
                            )
                            .when(self.examples, |d| {
                                d.child(
                                    button("examples-close", Icon::Close, false, theme)
                                        .tooltip(bhippi_ui::kit::tooltip("Back to the scene"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.examples = false;
                                            cx.notify();
                                        })),
                                )
                            }),
                    )
                    .child(self.folder_tools(theme, cx))
                    .when(self.folder.is_none(), |d| {
                        d.child(
                            div()
                                .text_size(px(TEXT_UI))
                                .text_color(theme.text_muted)
                                .child("Choose a folder to open a game or create a new scene."),
                        )
                    })
                    .when(self.folder.is_some(), |d| {
                        // The clean world behind it is that already.
                        d.when(!self.is_blank(), |d| d.child(self.template_tile(blank, theme, cx)))
                            .child(
                                div()
                                    .mt(px(SPACE_XS))
                                    .text_size(px(TEXT_UI))
                                    .text_color(theme.text_muted)
                                    .child("Playable examples"),
                            )
                            .child(tiles)
                            .child(
                                div()
                                    .text_size(px(TEXT_META))
                                    .text_color(theme.text_muted)
                                    .child("Occupied folders get a separate game subfolder."),
                            )
                    }),
            ),
        )
    }

    /// Over the clean world: that it is a new game not saved yet, with Save,
    /// the examples, and the way to the folder's own game.
    fn blank_bar(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if !self.is_blank() || self.run != Run::Stopped {
            return None;
        }
        let home = self.home()?;
        let name = home.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let wide = self.area.get().is_some_and(|(b, _)| f32::from(b.size.width) >= 340.);
        let mut row = div()
            .flex()
            .items_center()
            .p(px(SPACE_XS))
            .gap(px(SPACE_XS))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_XS))
                    .pl(px(SPACE_XS))
                    .child(icon(Icon::Daylight).size(px(GLYPH)).text_color(theme.warn))
                    .child(div().text_size(px(TEXT_UI)).text_color(theme.text).child("New game"))
                    .when(wide, |d| {
                        d.child(
                            div()
                                .text_size(px(TEXT_META))
                                .text_color(theme.text_muted)
                                .child("Not saved"),
                        )
                    }),
            )
            .child(divider(theme))
            .child(
                button("blank-save", Icon::Download, false, theme)
                    .tooltip(bhippi_ui::kit::tooltip(format!("Save this game in {name}")))
                    .on_click(cx.listener(|this, _, _, cx| this.keep_blank(cx))),
            )
            .child(
                button("blank-examples", Icon::Grid, false, theme)
                    .tooltip(bhippi_ui::kit::tooltip("Start from a playable example"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.examples = true;
                        cx.notify();
                    })),
            );
        if self.waiting.is_some() {
            row = row.child(
                button("blank-own", Icon::Gamepad, false, theme)
                    .tooltip(bhippi_ui::kit::tooltip(format!("Open the game in {name}")))
                    .on_click(cx.listener(|this, _, _, cx| this.open_waiting(cx))),
            );
        }
        Some(own_presses(card(theme).id("game-blank").child(row)))
    }

    fn failed(&self, message: &str, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().flex().items_center().justify_center().child(
            card(theme)
                .p(px(24.))
                .max_w(px(420.))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(SPACE_SM))
                .child(icon(Icon::AlertTriangle).size(px(28.)).text_color(theme.danger))
                .child(self.folder_tools(theme, cx))
                .child(
                    div()
                        .text_size(px(16.))
                        .text_color(theme.text)
                        .child("The game could not start"),
                )
                .child(
                    div()
                        .text_size(px(TEXT_UI))
                        .text_color(theme.text_muted)
                        .text_center()
                        .child(message.to_string()),
                )
                .child(
                    div()
                        .mt(px(SPACE_XS))
                        .flex()
                        .items_center()
                        .gap(px(SPACE_SM))
                        .child(
                            button("game-retry", Icon::Refresh, false, theme)
                                .bg(theme.bg_active)
                                .tooltip(bhippi_ui::kit::tooltip("Try again"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.shut_down();
                                    this.run = Run::Stopped;
                                    this.play(cx);
                                })),
                        )
                        .when(!self.standalone && self.target().is_some(), |d| {
                            d.child(
                                button("game-clean", Icon::Daylight, false, theme)
                                    .bg(theme.bg_active)
                                    .tooltip(bhippi_ui::kit::tooltip(
                                        "Open a clean scene. This game stays as it is.",
                                    ))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.leave_for_blank(cx);
                                    })),
                            )
                        }),
                ),
        )
    }
}

impl Render for GamePane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        for old in self.stale.drain(..) {
            cx.drop_image(old, Some(window));
        }
        let root = div()
            .id("game-pane")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .relative()
            .overflow_hidden()
            .bg(theme.bg);
        if self.standalone {
            return self.stage(root.size_full(), &theme, window, cx);
        }
        self.bench_changed(cx);
        let bare = self.run == Run::NoGame || self.examples;
        let shown = self.content_shown() && self.studio.is_none() && !bare;
        let stage = self.stage(root, &theme, window, cx);
        let marking = self.marking();
        let measure = self.measure(cx.entity_id());
        if self.bench() && self.studio.is_none() && !bare {
            return self
                .bench_view(stage, &theme, window, cx)
                .relative()
                .child(measure)
                .children(marking)
                .into_any_element();
        }
        let mut row = div().size_full().relative().flex().child(measure);
        // Beside the picture, or under it in a narrow pane.
        let narrow = self.bench.room.get().0 < CONTENT_ROOM - 120.;
        if let Some(content) = self.content.clone().filter(|_| shown) {
            let panel = div()
                .flex_none()
                .bg(theme.bg_raised)
                .border_color(theme.border)
                .flex()
                .flex_col()
                .child(self.content_header(&theme, cx))
                .child(div().flex_1().min_h_0().child(content));
            row = if narrow {
                row.flex_col()
                    .child(stage)
                    .child(panel.w_full().h(gpui::relative(0.42)).border_t_1())
            } else {
                row.child(panel.h_full().w(px(CONTENT_WIDTH)).border_r_1()).child(stage)
            };
        } else {
            row = row.child(stage);
        }
        row.children(marking).into_any_element()
    }
}

impl GamePane {
    fn content_header(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let name = if self.name.is_empty() { "Content".to_string() } else { self.name.clone() };
        div()
            .flex_none()
            .h(px(36.))
            .px(px(SPACE_SM))
            .flex()
            .items_center()
            .gap(px(SPACE_XS))
            .border_b_1()
            .border_color(theme.border)
            .child(icon(Icon::FolderOpen).size(px(GLYPH)).text_color(theme.text_muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(TEXT_UI))
                    .text_color(theme.text)
                    .child(name),
            )
            .child(
                button("content-close", Icon::Close, false, theme)
                    .size(px(26.))
                    .tooltip(bhippi_ui::kit::tooltip("Hide the content"))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_content(cx))),
            )
    }

    /// The picture with everything that floats over it.
    fn stage(
        &mut self,
        root: gpui::Stateful<gpui::Div>,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let theme = *theme;
        if let Some(studio) = &self.studio {
            return root.child(studio.clone()).into_any_element();
        }
        match self.run.clone() {
            // A game is looked for, or the clean world comes in a moment.
            Run::NoGame if self.looking && !self.no_blank => return root.into_any_element(),
            Run::NoGame => return root.child(self.empty(&theme, cx)).into_any_element(),
            Run::Failed(m) => return root.child(self.failed(&m, &theme, cx)).into_any_element(),
            _ if self.examples => return root.child(self.empty(&theme, cx)).into_any_element(),
            _ => {}
        }
        if self.run == Run::Stopped && self.host.is_none() && !self.standalone {
            self.start(cx);
        }
        if self.showing(Side::Inspector) {
            self.fill_boxes(window, cx);
        }
        self.open_text(window, cx);
        // A drag let go outside the pane says nothing: it is simply over.
        if !cx.has_active_drag() && self.placing.as_ref().is_some_and(|p| !p.is_dropped()) {
            self.end_placing(cx);
        }
        let area = self.area.clone();
        let picture = self.frame.clone();
        let device = self.device;
        let border = theme.border;
        let waiting = picture.is_none();
        if !self.focus.is_focused(window) {
            self.end_navigation();
        }
        let stage = div()
            .id("game-stage")
            .on_drag_move(cx.listener(|this, e, _, cx| this.library_dragged(e, cx)))
            .on_drag_move(cx.listener(|this, e, _, cx| this.file_dragged(e, cx)))
            .on_drop(cx.listener(|this, _: &super::game_library::LibraryDrag, _, cx| {
                this.dropped(cx);
            }))
            .on_drop(cx.listener(|this, _: &FileDrag, _, cx| this.dropped(cx)))
            .track_focus(&self.focus)
            // Tab is the stage's own: a running game gets it, and stopped it
            // opens the selected object's model (G4.25). Without this the
            // workspace's Tab bindings (next chat, then the next control)
            // took it before the stage heard it and focus jumped to the
            // content search.
            .key_context(if self.run == Run::Playing { STAGE_PLAYING } else { STAGE_KEYS })
            .absolute()
            .inset_0()
            .on_modifiers_changed(cx.listener(|this, e: &gpui::ModifiersChangedEvent, _, _| {
                this.boost = e.modifiers.shift;
            }))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if this.nav_drag.is_some_and(|p| p.0 == MouseButton::Right)
                    && let Some(i) = ["d", "a", "e", "q", "w", "s"]
                        .iter()
                        .position(|k| e.keystroke.key.eq_ignore_ascii_case(k))
                {
                    if !this.fly_keys.iter().any(|x| *x) {
                        this.last_flight = Instant::now();
                    }
                    this.boost = e.keystroke.modifiers.shift;
                    this.fly_keys[i] = true;
                    this.wake(cx);
                    cx.stop_propagation();
                    return;
                }
                if !this.focus.is_focused(window) {
                    return;
                }
                if e.is_held {
                    // Only what grows with holding the key.
                    if this.looking_around() {
                        cx.stop_propagation();
                        if matches!(e.keystroke.key.as_str(), "+" | "=" | "-" | "_") {
                            this.maya_key(e, cx);
                        }
                    }
                    return;
                }
                if (this.run == Run::Stopped && this.history_shortcut(e, cx))
                    || this.scene_key(e, cx)
                    || (e.keystroke.key == "escape" && this.cancel_hud_drag(cx))
                    || this.maya_key(e, cx)
                {
                    cx.stop_propagation();
                    return;
                }
                if this.run == Run::Playing {
                    this.key(&e.keystroke.key, true, cx);
                }
            }))
            .on_key_up(cx.listener(|this, e: &KeyUpEvent, _, cx| {
                if let Some(i) = ["d", "a", "e", "q", "w", "s"]
                    .iter()
                    .position(|k| e.keystroke.key.eq_ignore_ascii_case(k))
                {
                    this.fly_keys[i] = false;
                }
                this.maya_key_up(&e.keystroke.key, cx);
                if this.run == Run::Playing {
                    this.key(&e.keystroke.key, false, cx);
                }
            }))
            .on_scroll_wheel(cx.listener(|this, e: &gpui::ScrollWheelEvent, _, cx| {
                if this.looking_around() {
                    this.wheel(e, cx);
                    cx.stop_propagation();
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    if this.looking_around() {
                        window.focus(&this.focus);
                        this.boost = e.modifiers.shift;
                        this.right_down(e, cx);
                        cx.stop_propagation();
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|this, e: &MouseUpEvent, _, cx| this.right_up(e, cx)),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    if this.looking_around() {
                        window.focus(&this.focus);
                        this.end_navigation();
                        this.middle_down(e, cx);
                        cx.stop_propagation();
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(|this, e: &MouseUpEvent, _, cx| {
                    this.end_navigation();
                    this.transform_drag(e.position, true, cx);
                }),
            )
            .map(|mut d| {
                for button in [MouseButton::Right, MouseButton::Middle] {
                    d = d.on_mouse_up_out(
                        button,
                        cx.listener(|this, e: &MouseUpEvent, _, cx| {
                            this.end_navigation();
                            this.press_dropped();
                            this.transform_drag(e.position, true, cx);
                        }),
                    );
                }
                d
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    this.device_menu = false;
                    this.more_menu = false;
                    window.focus(&this.focus);
                    if this.looking_around() {
                        if e.modifiers.alt {
                            this.look_from(e, cx);
                            return;
                        }
                        if e.click_count == 2 {
                            this.text_after_pick();
                        }
                        this.press(e, cx);
                        return;
                    }
                    this.pointer(e.position, Some(true), cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, e: &MouseUpEvent, _, cx| {
                    this.forget_copy();
                    if this.nav_drag.is_some_and(|p| p.0 == MouseButton::Left) {
                        this.end_navigation();
                        return;
                    }
                    if !this.hud_drag(e.position, true, cx)
                        && !this.transform_drag(e.position, true, cx)
                        && !this.press_ended(cx)
                    {
                        this.pointer(e.position, Some(false), cx);
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, e: &MouseUpEvent, _, cx| {
                    this.forget_copy();
                    this.end_navigation();
                    this.cancel_hud_drag(cx);
                    // A drag past the edge still counts.
                    if !this.transform_drag(e.position, true, cx) {
                        this.press_ended(cx);
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, window, cx| {
                this.views.pointer = e.position;
                // The keys work over the picture, unless someone types.
                if window.focused(cx).is_none() {
                    window.focus(&this.focus);
                }
                if this.look_moved(e, cx) || this.hud_drag(e.position, false, cx) {
                    return;
                }
                if this.run == Run::Playing {
                    this.pointer(e.position, None, cx);
                } else if this.looking_around() {
                    let held = this.transform_drag(e.position, false, cx)
                        || this.press_moved(Some(e.position), cx);
                    if !held && e.pressed_button.is_none() {
                        this.hover_handle(e.position, cx);
                    }
                }
            }))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let changed = area.get().map(|(b, s)| (b.size, s))
                            != Some((bounds.size, window.scale_factor()));
                        area.set(Some((bounds, window.scale_factor())));
                        if changed {
                            // `refresh` does nothing while drawing, so the new
                            // size is looked at on the next frame; without it a
                            // layout change by a key (F11, a fold) left the
                            // picture at its old size until the pointer moved.
                            window.on_next_frame(|window, _| window.refresh());
                        }
                        let Some(picture) = picture else {
                            return;
                        };
                        // Drawn at its own pixel size, centred: while resizing the last
                        // frame stays still until the frame for the new size comes.
                        let scale = window.scale_factor();
                        let size = picture.size(0);
                        let (w, h) =
                            (px(size.width.0 as f32 / scale), px(size.height.0 as f32 / scale));
                        let origin = gpui::point(
                            bounds.origin.x + (bounds.size.width - w) / 2.0,
                            bounds.origin.y + (bounds.size.height - h) / 2.0,
                        );
                        let at = Bounds::new(origin, gpui::size(w, h));
                        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                            if device != Device::Desktop {
                                window.paint_quad(gpui::outline(
                                    at.dilate(px(1.)),
                                    border,
                                    gpui::BorderStyle::Solid,
                                ));
                            }
                            let _ = window.paint_image(
                                at,
                                Corners::all(px(if device == Device::Desktop { 0. } else { 6. })),
                                picture,
                                0,
                                false,
                            );
                        });
                    },
                )
                .size_full(),
            );
        // A size change reaches the player on the next look.
        if self.area.get().is_some()
            && self.host.is_some()
            && self.viewport().map(|(b, s)| (b.size, s)).is_some()
        {
            let before = self.sent_size;
            self.send_size();
            if before != self.sent_size {
                self.wake(cx);
            }
        }
        let handles = self.looking_around().then(|| self.paint_handles()).flatten();
        let stage = stage.children(self.view_layer(&theme, cx)).children(handles.map(|paint| {
            canvas(|_, _, _| (), move |_, _, window, _| paint(window)).absolute().inset_0()
        }));
        let stage = stage.children(self.hud_layer(&theme, cx)).children(self.marker(&theme));
        let stage = stage.children(self.selection_bar(&theme, cx));
        let mut root = root.child(stage);
        if waiting {
            let label = match self.run {
                Run::Starting | Run::Playing => "Starting the game…",
                Run::Paused => "Paused",
                _ => "Loading scene...",
            };
            root = root.child(
                div().absolute().inset_0().flex().items_center().justify_center().child(
                    card(&theme)
                        .px(px(SPACE_MD))
                        .py(px(SPACE_SM))
                        .flex()
                        .items_center()
                        .gap(px(SPACE_SM))
                        .child(icon(Icon::Gamepad).size(px(GLYPH)).text_color(theme.text_muted))
                        .child(
                            div().text_size(px(TEXT_UI)).text_color(theme.text_muted).child(label),
                        ),
                ),
            );
        }
        if self.standalone {
            return root.into_any_element();
        }
        root = root.children(self.left_column(&theme, cx));
        let bench = self.bench();
        let mut corner = div()
            .absolute()
            .top(px(SPACE_SM))
            .right(px(SPACE_SM))
            .flex()
            .flex_col()
            .items_end()
            .gap(px(SPACE_XS))
            .when(!bench, |d| d.child(self.controls(&theme, cx)))
            .children(self.blank_bar(&theme, cx));
        if self.device_menu {
            corner = corner.child(self.device_menu(&theme, cx));
        }
        if self.more_menu {
            corner = corner.child(self.more_menu(&theme, cx));
        }
        if self.crowded() && self.run != Run::Playing {
            corner = corner.children(self.messages(&theme, cx));
        }
        if let Some(side) = self.side.filter(|_| !bench) {
            corner = corner.child(self.side_panel(side, &theme, window, cx));
        }
        root.child(corner).into_any_element()
    }
}

impl super::Workspace {
    /// The Game pane's view, made the first time it is asked for; it plays
    /// the project of the chat in front.
    pub(super) fn game_view(&mut self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let pane = self.game_pane(cx);
        let folder = self.focused_chat_id().and_then(|id| self.chat_folder(&id));
        pane.update(cx, |pane, cx| pane.follow(folder, cx));
        pane.into_any_element()
    }

    /// The smoke run (`pane-game-*`): see [`GamePane::demo`].
    /// What the Game pane holds, for the smoke run's scripted hands.
    pub fn smoke_game_facts(&self, cx: &gpui::App) -> serde_json::Value {
        self.game.as_ref().map(|g| g.read(cx).facts(cx)).unwrap_or_default()
    }

    pub fn demo_game(&mut self, what: &str, cx: &mut Context<Self>) {
        let pane = self.game_pane(cx);
        pane.update(cx, |pane, cx| pane.demo(what, cx));
    }

    fn game_pane(&mut self, cx: &mut Context<Self>) -> Entity<GamePane> {
        if let Some(pane) = &self.game {
            return pane.clone();
        }
        let pane = cx.new(GamePane::new);
        let layout = super::splitter::Layout::KEY;
        if let Some(text) = crate::prefs::get(&self.store, layout) {
            pane.update(cx, |pane, _| pane.set_layout(&text));
        }
        cx.subscribe(&pane, move |this, _, keep: &KeepLayout, _| {
            let _ = crate::prefs::set(&this.store, layout, &keep.0);
        })
        .detach();
        cx.subscribe(&pane, |this, _, ask: &scene::Ask, cx| {
            let chat = this.focused_chat_id().and_then(|id| this.chat_view(&id).cloned());
            let Some(chat) = chat else { return };
            // Into the message box; the user writes on and sends it.
            chat.update(cx, |chat, cx| chat.insert_text(&ask.0, cx));
            cx.defer(move |cx| {
                if let Some(w) = cx.active_window() {
                    let _ = w.update(cx, |_, window, cx| chat.read(cx).focus_input(window, cx));
                }
            });
        })
        .detach();
        cx.subscribe(&pane, |_, _, _: &FullScreen, cx| {
            // The pane is told once its own turn is over.
            let this = cx.entity();
            cx.defer(move |cx| {
                this.update(cx, |this, cx| {
                    let game = super::PanelKey::Tool(super::PaneTab::Game);
                    let to = (this.filled() != Some(game.clone())).then_some(game);
                    this.set_filled(to, cx);
                });
            });
        })
        .detach();
        cx.subscribe(&pane, |_, _, ask: &OpenFile, cx| {
            let (root, path) = (ask.root.clone(), ask.path.clone());
            let this = cx.entity();
            cx.defer(move |cx| {
                if let Some(w) = cx.active_window() {
                    let _ = w.update(cx, |_, window, cx| {
                        this.update(cx, |this, cx| this.open_game_file(&root, &path, window, cx));
                    });
                }
            });
        })
        .detach();
        self.game = Some(pane.clone());
        pane
    }
}

#[cfg(test)]
mod selection_tests {
    use super::*;
    #[test]
    fn selection_tracks_dpi_letterboxing_and_native_frame_limits() {
        let view = Bounds::new(gpui::point(px(10.), px(20.)), gpui::size(px(400.), px(200.)));
        let centre = gpui::point(px(210.), px(120.));
        for (scale, w, h) in [(1., 400, 200), (1.25, 500, 250), (1.5, 600, 300), (2., 800, 400)] {
            let map = |at| GamePane::to_frame((view, scale), at, Some((w, h)));
            assert_eq!(map(centre), Some((w as f32 * 0.5, h as f32 * 0.5)));
            assert_eq!(map(gpui::point(px(9.), px(120.))), None);
            assert_eq!(GamePane::to_frame((view, scale), centre, Some((w + 1, h))), None);
        }
        let huge = Bounds::new(gpui::point(px(0.), px(0.)), gpui::size(px(2500.), px(1500.)));
        let map = |x| GamePane::to_frame((huge, 2.), gpui::point(px(x), px(750.)), Some(MAX_FRAME));
        assert_eq!(map(50.), None);
        assert_eq!(map(1250.), Some((1920., 1080.)));
    }
}
