//! The Game pane (engine plan §8, G2.16): the game of the project in front,
//! played by `bhippi.exe --player` in its own process and shown frame by
//! frame through shared memory (G2.5).
//!
//! By default it is only the viewport, with a small card at the top right:
//! Play, or Pause / Step / Stop while running (Stop puts the scene back
//! exactly as it was), the device chip (desktop, phone portrait or
//! landscape, tablet: the viewport takes that shape) and More (console and
//! stats, sliding over the viewport's edge). A folder without a
//! `game.json` shows the empty state.
//!
//! It does no work when nothing changes: frames are read only while the
//! game runs or a picture is still on its way; a stopped or paused game
//! costs nothing.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bhippi_engine::control::{Command, Event, Mode};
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

/// Where the viewport was last laid out, and the window's scale.
type Placed = Rc<Cell<Option<(Bounds<Pixels>, f32)>>>;

/// The largest frame the player is asked for (its shared region's size).
const MAX_FRAME: (u32, u32) = (3840, 2160);
/// Console lines kept.
const CONSOLE_LINES: usize = 200;
/// After the last change, frames are still looked for this long.
const SETTLE: Duration = Duration::from_millis(500);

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
    Plan,
    Library,
    Console,
    Stats,
}

const BLOCK: &str = "box position=[0,0,0.5] size=[1,1,1]";
const CLAY: &str = "layer_add_fill name=clay base_color=[0.7,0.2,0.1] roughness=0.6";
const UV: &str = "uv_unwrap resolution=256";

#[derive(Default)]
struct Workpiece {
    paint: bool,
    busy: bool,
    preview: Option<Arc<RenderImage>>,
    steps: u64,
    error: Option<String>,
}

pub struct GamePane {
    workpiece: Option<Workpiece>,
    /// The smoke run asked for the workpiece before the folder was known:
    /// whether it goes on to Paint.
    workpiece_when_ready: Option<bool>,
    /// Any model or paint command, typed: the commands agents use.
    command: Entity<bhippi_ui::TextInput>,
    focus: FocusHandle,
    folder: Option<PathBuf>,
    run: Run,
    host: Option<PlayerHost>,
    frames_name: String,
    reader: Option<FrameReader>,
    frame: Option<Arc<RenderImage>>,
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
    fps: f32,
    fps_mark: (Instant, u64),
    /// How the player holds its drawing back: pictures a second, the drawn
    /// size as a part, and the limit.
    held: Option<(f32, f32, u32)>,
    /// Smoke: what is shown as held stays.
    held_demo: bool,
    ticking: bool,
    awake_until: Instant,
    /// `plan.json` as last read, and when the file was last changed.
    plan: Option<bhippi_engine::files::kinds::PlanFile>,
    plan_stamp: Option<std::time::SystemTime>,
    plan_watch: bool,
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
        let command = cx.new(|cx| {
            let mut input = bhippi_ui::TextInput::new(cx);
            input.set_placeholder("Any command, such as cylinder radius=0.3 depth=1.5", cx);
            input.set_max_lines(1, cx);
            input
        });
        cx.subscribe(&command, |this, _, event, cx| {
            if let bhippi_ui::TextInputEvent::Submit(text) = event {
                let (text, paint) =
                    (text.trim().to_string(), this.workpiece.as_ref().is_some_and(|w| w.paint));
                if !text.is_empty() {
                    this.edit_workpiece(paint, vec![text], false, false, cx);
                }
            }
        })
        .detach();
        Self {
            command,
            workpiece_when_ready: None,
            focus: cx.focus_handle(),
            folder: None,
            run: Run::NoGame,
            host: None,
            frames_name: format!("Local\\bhippi-frames-{}-{n}", std::process::id()),
            reader: None,
            frame: None,
            stale: Vec::new(),
            area: Rc::new(Cell::new(None)),
            sent_size: None,
            device: Device::Desktop,
            device_menu: false,
            more_menu: false,
            side: None,
            library: None,
            workpiece: None,
            console: Vec::new(),
            name: String::new(),
            game_frame: 0,
            shown_frames: 0,
            fps: 0.0,
            fps_mark: (Instant::now(), 0),
            held: None,
            held_demo: false,
            ticking: false,
            awake_until: Instant::now(),
            plan: None,
            plan_stamp: None,
            plan_watch: false,
            standalone: false,
            play_when_ready: false,
            loaded: false,
        }
    }

    /// The project folder in front; a different one closes the running game.
    pub fn set_folder(&mut self, folder: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.folder == folder {
            return;
        }
        self.shut_down();
        self.close_workpiece();
        self.folder = folder;
        self.run = if self.game_root().is_some() { Run::Stopped } else { Run::NoGame };
        self.frame = None;
        self.console.clear();
        if self.library.is_some() {
            self.open_library(cx);
        }
        self.plan = None;
        self.plan_stamp = None;
        self.reload_plan();
        if self.play_when_ready && self.game_root().is_some() {
            self.play_when_ready = false;
            self.play(cx);
        }
        if self.game_root().is_some()
            && let Some(paint) = self.workpiece_when_ready.take()
        {
            self.demo_workpiece(paint, cx);
        }
        cx.notify();
    }

    /// The smoke run's workpiece: a block, and in Paint a clay fill on it.
    fn demo_workpiece(&mut self, paint: bool, cx: &mut Context<Self>) {
        self.workpiece = Some(Workpiece::default());
        self.edit_workpiece(false, vec![BLOCK.into()], false, paint, cx);
    }

    fn game_root(&self) -> Option<&Path> {
        self.folder.as_deref().filter(|f| f.join("game.json").is_file())
    }

    fn open_library(&mut self, cx: &mut Context<Self>) {
        let folder = self.folder.clone();
        let chosen = self.library.take().and_then(|p| p.read(cx).chosen());
        let panel = cx.new(|cx| super::game_library::LibraryPanel::new(folder, cx));
        if let Some(id) = chosen {
            panel.update(cx, |p, cx| p.choose(&id, cx));
        }
        self.library = Some(panel);
    }

    fn shut_down(&mut self) {
        if let Some(h) = self.host.take() {
            h.quit();
        }
        self.reader = None;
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
        match PlayerHost::spawn(options) {
            Ok(mut host) => {
                let _ = host.send(Command::Load { project: root, seed: None });
                self.log("Game player started.".into());
                self.host = Some(host);
                self.run = Run::Starting;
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
        if let Some(h) = self.host.as_mut()
            && let Err(e) = h.send(command)
        {
            self.run = Run::Failed(e.message);
        }
        self.wake(cx);
    }

    fn play(&mut self, cx: &mut Context<Self>) {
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
        self.awake_until = Instant::now() + SETTLE;
        cx.notify();
        if self.ticking {
            return;
        }
        self.ticking = true;
        cx.spawn(async move |this, cx| {
            loop {
                let cap = crate::prefs::engine_frame_cap().max(1);
                cx.background_executor().timer(Duration::from_secs_f32(1.0 / cap as f32)).await;
                if !this.update(cx, |this, cx| this.tick(cx)).unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// One look at the player: events, then the newest frame. False when idle.
    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.ticking {
            return false;
        }
        let mut changed = false;
        while let Some(event) = self.host.as_mut().and_then(|h| h.recv(Duration::ZERO)) {
            changed = true;
            match event {
                Event::Loaded { name, .. } => {
                    self.loaded = true;
                    self.name = name;
                    if self.run == Run::Starting {
                        self.run = Run::Stopped;
                    }
                }
                Event::State { frame, .. } => self.game_frame = frame,
                Event::Stopped { .. } => self.game_frame = 0,
                Event::Log { text } => self.log(text),
                Event::Load { cap, scale, held, limit, .. } if !self.held_demo => {
                    self.held = held.then_some((cap, scale, limit));
                }
                Event::Error { error } => {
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
        if let Some(f) = self.reader.as_mut().and_then(FrameReader::read)
            && let Some(buf) = image::RgbaImage::from_raw(f.width, f.height, f.bgra)
        {
            let picture = Arc::new(RenderImage::new(vec![image::Frame::new(buf)]));
            self.stale.extend(self.frame.replace(picture));
            self.shown_frames += 1;
            changed = true;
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
            && (self.run == Run::Playing || self.run == Run::Starting || now < self.awake_until);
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

    fn send_size(&mut self) {
        let Some((b, scale)) = self.viewport() else { return };
        let size = (
            ((f32::from(b.size.width) * scale).round() as u32).clamp(1, MAX_FRAME.0),
            ((f32::from(b.size.height) * scale).round() as u32).clamp(1, MAX_FRAME.1),
        );
        if self.sent_size != Some(size)
            && let Some(h) = self.host.as_mut()
        {
            let _ = h.send(Command::Resize { width: size.0, height: size.1 });
            self.sent_size = Some(size);
        }
    }

    /// A pointer position in frame pixels, when it is over the viewport.
    fn to_frame(&self, at: gpui::Point<Pixels>) -> Option<(f32, f32)> {
        let (b, scale) = self.viewport()?;
        b.contains(&at)
            .then(|| (f32::from(at.x - b.origin.x) * scale, f32::from(at.y - b.origin.y) * scale))
    }

    fn pointer(&mut self, at: gpui::Point<Pixels>, down: Option<bool>, cx: &mut Context<Self>) {
        if !matches!(self.run, Run::Playing | Run::Paused) {
            return;
        }
        if let Some((x, y)) = self.to_frame(at) {
            self.send(Command::Pointer { x, y, down }, cx);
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

    /// The smoke run (`pane-game-*` keys).
    pub fn demo(&mut self, what: &str, cx: &mut Context<Self>) {
        match what {
            "model-block" | "paint-clay" => {
                let paint = what == "paint-clay";
                if self.game_root().is_some() {
                    self.demo_workpiece(paint, cx);
                } else {
                    self.workpiece_when_ready = Some(paint);
                }
            }
            "device" => self.device = Device::PhonePortrait,
            "more" => self.more_menu = true,
            "plan" => {
                self.side = Some(Side::Plan);
                self.reload_plan();
            }
            "library" | "library-item" => {
                self.side = Some(Side::Library);
                self.open_library(cx);
                if let Some(p) = self.library.as_ref().filter(|_| what == "library-item") {
                    p.update(cx, |p, cx| p.choose("starter/chair", cx));
                }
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
                if self.game_root().is_some() {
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

const BUTTON: f32 = 28.;
const GLYPH: f32 = 15.;
const CARD_RADIUS: f32 = 8.;

fn card(theme: &Theme) -> gpui::Div {
    div()
        .bg(theme.bg_raised)
        .border_1()
        .border_color(theme.border)
        .rounded(px(CARD_RADIUS))
        .shadow_md()
}

/// Presses on a floating card stay on it (never reach the game below).
fn own_presses<E: InteractiveElement>(e: E) -> E {
    e.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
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
        .when(on, |d| d.bg(theme.bg_active))
        .hover(move |s| s.bg(hover))
        .child(icon(glyph).size(px(GLYPH)).text_color(if on {
            theme.accent
        } else {
            theme.text_muted
        }))
}

fn divider(theme: &Theme) -> gpui::Div {
    div().flex_none().w(px(1.)).h(px(16.)).mx(px(SPACE_XS)).bg(theme.border)
}

fn menu_row(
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
    fn close_workpiece(&mut self) {
        if let Some(image) = self.workpiece.take().and_then(|w| w.preview) {
            self.stale.push(image);
        }
    }

    fn edit_workpiece(
        &mut self,
        paint: bool,
        commands: Vec<String>,
        undo: bool,
        demo_paint: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.game_root().map(Path::to_owned) else { return };
        let w = self.workpiece.get_or_insert_with(Workpiece::default);
        if w.busy {
            return;
        }
        w.busy = true;
        w.paint = paint;
        w.error = None;
        cx.notify();
        let folder = root.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let lines: Vec<&str> = commands.iter().map(String::as_str).collect();
                    let (mut buf, n) = bhippi_game::viewport_edit(&root, paint, &lines, undo)?;
                    for p in buf.pixels_mut() {
                        p.0.swap(0, 2);
                    }
                    Ok::<_, String>((Arc::new(RenderImage::new(vec![image::Frame::new(buf)])), n))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.folder.as_ref() != Some(&folder) {
                    return;
                }
                let Some(w) = this.workpiece.as_mut() else { return };
                w.busy = false;
                match result {
                    Ok((img, n)) => {
                        if let Some(old) = w.preview.replace(img) {
                            this.stale.push(old);
                        }
                        w.steps = n;
                        // A typed command that ran leaves the box free for the next.
                        this.command.update(cx, |input, cx| input.clear(cx));
                        if demo_paint {
                            this.edit_workpiece(
                                true,
                                vec![UV.into(), CLAY.into()],
                                false,
                                false,
                                cx,
                            );
                        }
                    }
                    Err(e) => w.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn studio(&self, w: &Workpiece, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let mut bar = card(theme).flex().items_center().gap(px(SPACE_XS)).p(px(SPACE_XS));
        let actions: &[(&str, Icon, &str, &'static [&'static str])] = if w.paint {
            &[
                ("unwrap", Icon::Grid, "Unwrap UVs", &[UV]),
                ("clay", Icon::Palette, "Add clay fill", &[CLAY]),
                (
                    "blue",
                    Icon::Circle,
                    "Add blue fill",
                    &["layer_add_fill name=blue base_color=[0.1,0.32,0.7] roughness=0.35"],
                ),
                ("bake", Icon::Gauge, "Bake surface maps", &["bake resolution=128 ao_samples=8"]),
            ]
        } else {
            &[
                ("block", Icon::Square, "Add one metre block", &[BLOCK]),
                (
                    "post",
                    Icon::Circle,
                    "Add cylinder",
                    &["cylinder position=[0,0,0.75] radius=0.3 depth=1.5 segments=32"],
                ),
                ("union", Icon::Plus, "Union solids", &["union"]),
            ]
        };
        let paint = w.paint;
        bar = bar
            .child(fact(if paint { "Paint" } else { "Model" }, format!("{} steps", w.steps), theme))
            .child(divider(theme));
        for &(id, glyph, tip, commands) in actions {
            bar = bar.child(
                button(id, glyph, false, theme).tooltip(bhippi_ui::kit::tooltip(tip)).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.edit_workpiece(
                            paint,
                            commands.iter().map(|c| c.to_string()).collect(),
                            false,
                            false,
                            cx,
                        )
                    }),
                ),
            );
        }
        bar = bar
            .child(
                button("back-step", Icon::Undo, false, theme)
                    .tooltip(bhippi_ui::kit::tooltip("Undo last step"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.edit_workpiece(paint, Vec::new(), true, false, cx)
                    })),
            )
            .child(divider(theme))
            .child(
                button("swap-mode", if paint { Icon::Cube } else { Icon::Palette }, false, theme)
                    .tooltip(bhippi_ui::kit::tooltip(if paint { "Model" } else { "Paint" }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.edit_workpiece(!paint, Vec::new(), false, false, cx)
                    })),
            )
            .child(
                button("scene", Icon::Grid, false, theme)
                    .tooltip(bhippi_ui::kit::tooltip("Return to scene"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if !this.workpiece.as_ref().is_some_and(|w| w.busy) {
                            this.close_workpiece();
                            cx.notify();
                        }
                    })),
            );
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .p(px(SPACE_SM))
            .gap(px(SPACE_SM))
            .child(bar)
            .child(
                card(theme)
                    .w_full()
                    .max_w(px(560.))
                    .h(px(30.))
                    .px(px(SPACE_SM))
                    .flex()
                    .items_center()
                    .gap(px(SPACE_XS))
                    .child(icon(Icon::Terminal).size(px(13.)).text_color(theme.text_muted))
                    .child(
                        div().flex_1().min_w_0().text_size(px(TEXT_UI)).child(self.command.clone()),
                    ),
            )
            .child(fact("Asset", "assets/models/workpiece.glb".into(), theme))
            .when(w.busy, |d| d.child(icon(Icon::Loader).size(px(16.))))
            .when_some(w.error.clone(), |d, e| {
                d.child(
                    div()
                        .text_color(theme.danger)
                        .child(icon(Icon::AlertTriangle).size(px(14.)))
                        .child(e),
                )
            })
            .when_some(w.preview.clone(), |d, img| {
                d.child(
                    gpui::img(img).flex_1().min_h_0().w_full().object_fit(gpui::ObjectFit::Contain),
                )
            })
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
        if !running && !self.standalone {
            for (id, glyph, tip, paint) in [
                ("model", Icon::Cube, "Model workpiece", false),
                ("paint", Icon::Palette, "Paint workpiece", true),
            ] {
                row = row.child(
                    button(id, glyph, false, theme).tooltip(bhippi_ui::kit::tooltip(tip)).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.side = None;
                            this.more_menu = false;
                            this.device_menu = false;
                            if !paint
                                && this.game_root().is_some_and(|r| {
                                    !r.join("assets/models/workpiece.model.txt").exists()
                                })
                            {
                                this.workpiece = Some(Workpiece::default());
                                cx.notify();
                            } else {
                                this.edit_workpiece(paint, Vec::new(), false, false, cx);
                            }
                        }),
                    ),
                );
            }
            row = row.child(divider(theme));
        }
        match self.run {
            Run::Playing => {
                row = row.child(
                    button("game-pause", Icon::Pause, false, theme)
                        .tooltip(bhippi_ui::kit::tooltip("Pause"))
                        .on_click(cx.listener(|this, _, _, cx| this.pause(cx))),
                );
            }
            _ => {
                row = row.child(
                    button("game-play", Icon::Play, false, theme)
                        .tooltip(bhippi_ui::kit::tooltip(if self.run == Run::Paused {
                            "Resume"
                        } else {
                            "Play"
                        }))
                        .on_click(cx.listener(|this, _, _, cx| this.play(cx))),
                );
            }
        }
        if running {
            row = row
                .child(
                    button("game-step", Icon::StepForward, false, theme)
                        .tooltip(bhippi_ui::kit::tooltip("Step one frame"))
                        .on_click(cx.listener(|this, _, _, cx| this.step(cx))),
                )
                .child(
                    button("game-stop", Icon::Stop, false, theme)
                        .tooltip(bhippi_ui::kit::tooltip("Stop (puts the scene back as it was)"))
                        .on_click(cx.listener(|this, _, _, cx| this.stop(cx))),
                );
        }
        row = row
            .child(divider(theme))
            .child(
                button("game-device", self.device.glyph(), self.device_menu, theme)
                    .tooltip(bhippi_ui::kit::tooltip(format!("Device: {}", self.device.label())))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.device_menu = !this.device_menu;
                        this.more_menu = false;
                        cx.notify();
                    })),
            )
            .child(
                button("game-more", Icon::Ellipsis, self.more_menu || self.side.is_some(), theme)
                    .tooltip(bhippi_ui::kit::tooltip("More"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.more_menu = !this.more_menu;
                        this.device_menu = false;
                        cx.notify();
                    })),
            );
        own_presses(card(theme).id("game-controls").child(row))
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

    fn more_menu(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let row =
            |id: &'static str, glyph, label: &'static str, side: Side, cx: &mut Context<Self>| {
                menu_row(id, glyph, label, self.side == Some(side), theme).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.side = if this.side == Some(side) { None } else { Some(side) };
                        this.more_menu = false;
                        this.library = None;
                        if this.side == Some(Side::Library) {
                            this.open_library(cx);
                        }
                        if this.side == Some(Side::Plan) {
                            this.reload_plan();
                            this.watch_plan(cx);
                        }
                        cx.notify();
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
                    .child(row("game-plan", Icon::ListTodo, "Plan", Side::Plan, cx))
                    .child(row("game-library", Icon::Cube, "Library", Side::Library, cx))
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

    fn side_panel(&self, side: Side, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        // The library is tall, but stays inside a short pane.
        let pane = self.area.get().map_or(600., |(b, _)| f32::from(b.size.height));
        let room = (pane - 64.).clamp(240., 560.);
        let (title, glyph) = match side {
            Side::Plan => ("Plan", Icon::ListTodo),
            Side::Library => ("Library", Icon::Cube),
            Side::Console => ("Console", Icon::Terminal),
            Side::Stats => ("Stats", Icon::Gauge),
        };
        let header = div()
            .flex()
            .items_center()
            .gap(px(SPACE_SM))
            .px(px(SPACE_SM))
            .py(px(SPACE_XS))
            .border_b_1()
            .border_color(theme.border)
            .child(icon(glyph).size(px(GLYPH)).text_color(theme.text_muted))
            .child(div().flex_1().text_size(px(TEXT_UI)).text_color(theme.text).child(title))
            .child(
                button("game-side-close", Icon::Close, false, theme)
                    .tooltip(bhippi_ui::kit::tooltip("Close"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.side = None;
                        this.library = None;
                        cx.notify();
                    })),
            );
        let body = match side {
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
        };
        own_presses(
            card(theme)
                .id("game-side")
                .w(px(if side == Side::Library { 324. } else { 300. }))
                .max_h(px(420.))
                .when(side == Side::Library, |d| d.h(px(room)).max_h(px(room)))
                .flex()
                .flex_col()
                .child(header)
                .child(body),
        )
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

    /// A template tile: makes the project in this folder and loads it.
    fn template_tile(
        &self,
        t: &'static bhippi_game::templates::Template,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let hover = theme.bg_hover;
        div()
            .id(gpui::SharedString::from(format!("game-template-{}", t.key)))
            .min_w_0()
            .p(px(SPACE_SM))
            .flex()
            .flex_col()
            .gap(px(2.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(theme.border)
            .bg(theme.bg)
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .tooltip(bhippi_ui::kit::tooltip(format!("Start from {} in this folder", t.name)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_XS))
                    .child(
                        icon(if t.two_d { Icon::Grid } else { Icon::Cube })
                            .size(px(14.))
                            .text_color(theme.accent),
                    )
                    .child(div().text_size(px(TEXT_UI)).text_color(theme.text).child(t.name))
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
                    .child(t.about),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                let Some(folder) = this.folder.clone() else { return };
                match bhippi_game::templates::create(&folder, t.key) {
                    Ok(_) => {
                        this.run = Run::Stopped;
                        this.reload_plan();
                    }
                    Err(e) => this.run = Run::Failed(format!("{} {}", e.message, e.fix)),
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
                    .map(|t| self.template_tile(t, theme, cx).into_any_element())
                    .collect::<Vec<_>>(),
            );
        div().id("game-empty").size_full().overflow_y_scroll().flex().items_center().justify_center().p(px(SPACE_MD)).child(
            card(theme)
                .flex_none()
                .w_full()
                .p(px(20.))
                .max_w(px(420.))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(SPACE_SM))
                .child(icon(Icon::Gamepad).size(px(28.)).text_color(theme.accent))
                .child(div().text_size(px(16.)).text_color(theme.text).child("No game here yet"))
                .child(
                    div().w_full().text_size(px(TEXT_UI)).text_color(theme.text_muted).text_center().child(
                        "Describe a game in chat, or open a project folder that has a game.json. Or start from a template:",
                    ),
                )
                .when(self.folder.is_some(), |c| c.child(tiles)),
        )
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
                .child(icon(Icon::Gamepad).size(px(28.)).text_color(theme.danger))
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
                        .id("game-retry")
                        .mt(px(SPACE_XS))
                        .px(px(SPACE_MD))
                        .h(px(28.))
                        .flex()
                        .items_center()
                        .gap(px(SPACE_XS))
                        .rounded(px(RADIUS_SM))
                        .bg(theme.bg_active)
                        .cursor_pointer()
                        .text_size(px(TEXT_UI))
                        .text_color(theme.text)
                        .child(icon(Icon::Play).size(px(GLYPH)).text_color(theme.text_muted))
                        .child("Try again")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.shut_down();
                            this.run = Run::Stopped;
                            this.play(cx);
                        })),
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
        let root = div().id("game-pane").size_full().relative().overflow_hidden().bg(theme.bg);
        if let Some(w) = &self.workpiece {
            return root.child(self.studio(w, &theme, cx)).into_any_element();
        }
        match self.run.clone() {
            Run::NoGame => return root.child(self.empty(&theme, cx)).into_any_element(),
            Run::Failed(m) => return root.child(self.failed(&m, &theme, cx)).into_any_element(),
            _ => {}
        }
        let area = self.area.clone();
        let picture = self.frame.clone();
        let device = self.device;
        let border = theme.border;
        let waiting = picture.is_none();
        let stage = div()
            .id("game-stage")
            .on_drop(cx.listener(|this, drag: &super::game_library::LibraryDrag, _, cx| {
                if let Some(panel) = &this.library {
                    panel.update(cx, |panel, cx| panel.add(drag.0.clone(), true, cx));
                }
            }))
            .track_focus(&self.focus)
            .absolute()
            .inset_0()
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                if !e.is_held {
                    this.key(&e.keystroke.key, true, cx);
                }
            }))
            .on_key_up(
                cx.listener(|this, e: &KeyUpEvent, _, cx| this.key(&e.keystroke.key, false, cx)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    this.device_menu = false;
                    this.more_menu = false;
                    window.focus(&this.focus);
                    this.pointer(e.position, Some(true), cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, e: &MouseUpEvent, _, cx| {
                    this.pointer(e.position, Some(false), cx)
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                if this.run == Run::Playing {
                    this.pointer(e.position, None, cx);
                }
            }))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let changed = area.get().map(|(b, s)| (b.size, s))
                            != Some((bounds.size, window.scale_factor()));
                        area.set(Some((bounds, window.scale_factor())));
                        let Some(picture) = picture else {
                            if changed {
                                window.refresh();
                            }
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
                        if changed {
                            window.refresh();
                        }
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
        let mut root = root.child(stage);
        if waiting {
            let label = match self.run {
                Run::Starting | Run::Playing => "Starting the game…",
                Run::Paused => "Paused",
                _ => "Press Play to start",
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
        let mut corner = div()
            .absolute()
            .top(px(SPACE_SM))
            .right(px(SPACE_SM))
            .flex()
            .flex_col()
            .items_end()
            .gap(px(SPACE_XS))
            .child(self.controls(&theme, cx));
        if self.device_menu {
            corner = corner.child(self.device_menu(&theme, cx));
        }
        if self.more_menu {
            corner = corner.child(self.more_menu(&theme, cx));
        }
        if let Some(side) = self.side {
            corner = corner.child(self.side_panel(side, &theme, cx));
        }
        root.child(corner).into_any_element()
    }
}

impl super::Workspace {
    /// The Game pane's view, made the first time it is asked for; it plays
    /// the project of the chat in front.
    pub(super) fn game_view(&mut self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let pane = self.game.get_or_insert_with(|| cx.new(GamePane::new)).clone();
        let folder = self.focused_chat_id().and_then(|id| self.chat_folder(&id));
        pane.update(cx, |pane, cx| pane.set_folder(folder, cx));
        pane.into_any_element()
    }

    /// The smoke run (`pane-game-*`): see [`GamePane::demo`].
    pub fn demo_game(&mut self, what: &str, cx: &mut Context<Self>) {
        let pane = self.game.get_or_insert_with(|| cx.new(GamePane::new)).clone();
        pane.update(cx, |pane, cx| pane.demo(what, cx));
    }
}
