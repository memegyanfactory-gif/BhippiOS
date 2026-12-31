//! The 3D file viewer: a 3D file shown in the side view, lit by a studio
//! HDRI that is never drawn, matte by default, on the pane's own colour.
//!
//! Drag to orbit, right- or middle-drag to pan, the wheel zooms; the camera
//! eases into place (damping). F or a double-click frames the model again,
//! Space plays or pauses its animation. The toolbar turns on a wireframe,
//! normals, a UV checker, the skeleton, the bounding box, Z-up, the file's
//! own material and the studio light; animated files get a clip picker,
//! play, a scrub bar and speed. An axis gizmo sits in the corner.
//!
//! It renders only when something changes (engine plan §9, G1.10–G1.12):
//! while the camera settles or a clip plays, else not at all. The renderer
//! runs on a background thread (`bhippi-engine`); the file is read by
//! `bhippi-formats` (our own readers).

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use bhippi_engine::{GIZMO_SIZE, View, Viewer, built_in_environment, hdri};
use bhippi_formats::Stats;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::{RADIUS_SM, SPACE_SM, SPACE_XS, TEXT_META, Theme, active_theme};
use gpui::{
    Bounds, Context, Corners, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, RenderImage, ScrollWheelEvent, Window,
    canvas, div, prelude::*, px,
};

/// Where a picture or bar was last laid out, and the window's scale.
type Placed = Rc<Cell<Option<(Bounds<Pixels>, f32)>>>;

/// Playback speeds offered.
const SPEEDS: [f32; 4] = [0.25, 0.5, 1.0, 2.0];
/// How much of the way to the goal the camera moves each frame.
const EASE: f32 = 0.35;

enum Load {
    Loading,
    Failed(String),
    Ready,
}

/// A playable clip of the file.
struct ClipInfo {
    /// The model's own clip number.
    index: usize,
    name: String,
    duration: f32,
}

/// What the loader hands back for one model (the early look or the finished one).
struct Loaded {
    /// A new renderer (the first model); later models go into the existing one.
    viewer: Option<Viewer>,
    bounds: ([f32; 3], [f32; 3]),
    stats: Stats,
    warnings: Vec<String>,
    clips: Vec<ClipInfo>,
    has_bones: bool,
}

/// What the reading thread sends.
enum Msg {
    /// A model; `true` when it is the finished one (not the early look).
    Model(Box<bhippi_formats::Model>, bool),
    Failed(String),
}

pub struct ModelView {
    load: Load,
    viewer: Option<Arc<Mutex<Viewer>>>,
    /// The camera drawn now, and where it is easing to.
    view: Option<View>,
    goal: Option<View>,
    frame: Option<Arc<RenderImage>>,
    /// Pictures no longer shown; their textures are freed on the next draw.
    stale: Vec<Arc<RenderImage>>,
    busy: bool,
    again: bool,
    drag: Option<(MouseButton, Point<Pixels>)>,
    /// The scrub bar is being dragged.
    scrubbing: bool,
    area: Placed,
    scrub_bar: Placed,
    focus: FocusHandle,
    light: usize,
    stats: Option<Stats>,
    warnings: Vec<String>,
    background: [f32; 3],
    clips: Vec<ClipInfo>,
    clip: usize,
    time: f32,
    playing: bool,
    speed: usize,
    /// The frame loop runs (playing or easing); when it last stepped.
    ticking: bool,
    last_tick: Instant,
    has_bones: bool,
    /// The animation list is open.
    clip_menu: bool,
    /// A clip was chosen: its pose shows even at the start, while paused.
    posed: bool,
    /// The shapes show; their textures are still being read.
    refining: bool,
    /// Inside a panel: the model alone, without tools and facts.
    small: bool,
}

fn linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// Puts a model in the renderer: a new one (the first model) or `viewer`.
fn prepare(
    model: bhippi_formats::Model,
    viewer: Option<Arc<Mutex<Viewer>>>,
) -> Result<Loaded, String> {
    let bounds = model.bounds().ok_or("The file holds no geometry to show.")?;
    let fresh = match viewer {
        Some(v) => {
            v.lock().map_err(|_| "renderer unavailable".to_string())?.set_model(&model);
            None
        }
        None => {
            let mut viewer = Viewer::new()?;
            viewer.set_environment(&built_in_environment(hdri::BUILT_IN[0].0)?);
            viewer.set_model(&model);
            Some(viewer)
        }
    };
    let clips = model
        .clips
        .iter()
        .enumerate()
        .filter(|(_, c)| !c.tracks.is_empty() && c.duration > 0.0)
        .map(|(index, c)| ClipInfo { index, name: c.name.clone(), duration: c.duration })
        .collect();
    Ok(Loaded {
        viewer: fresh,
        bounds,
        stats: model.stats.clone(),
        warnings: model.warnings.clone(),
        clips,
        has_bones: model.bones.iter().any(|b| b.joint),
    })
}

type Shared = Arc<Mutex<Viewer>>;

/// The renderer of the model that was closed last, ready for the next: from
/// one model to another nothing has to start again.
static SPARE: Mutex<Option<Shared>> = Mutex::new(None);

fn spare() -> Option<Shared> {
    SPARE.lock().unwrap_or_else(PoisonError::into_inner).take()
}

fn keep(viewer: Shared) {
    *SPARE.lock().unwrap_or_else(PoisonError::into_inner) = Some(viewer);
}

impl Drop for ModelView {
    fn drop(&mut self) {
        // One that failed may have lost its graphics card.
        let (Some(viewer), Load::Ready) = (self.viewer.take(), &self.load) else { return };
        let light = self.light;
        if light == 0 {
            keep(viewer.clone());
        }
        // Its model goes, unless the next one has come first; a light of its
        // own takes a moment to change back.
        std::thread::spawn(move || {
            let Ok(mut v) = viewer.lock() else { return };
            if light != 0 {
                let Ok(env) = built_in_environment(hdri::BUILT_IN[0].0) else { return };
                v.set_environment(&env);
                keep(viewer.clone());
            }
            let waits = SPARE.lock().unwrap_or_else(PoisonError::into_inner);
            if waits.as_ref().is_some_and(|s| Arc::ptr_eq(s, &viewer)) {
                drop(waits);
                v.set_model(&bhippi_formats::Model::default());
            }
        });
    }
}

impl ModelView {
    pub fn new(path: PathBuf, cx: &mut Context<Self>) -> Self {
        // Read in a worker process held to the load limit; a big file's
        // shapes arrive first, then the finished model.
        let (tx, rx) = async_channel::unbounded::<Msg>();
        cx.background_spawn(async move {
            let budget = crate::import_worker::budget_for(crate::prefs::engine_load_limit());
            let early_tx = tx.clone();
            let result = crate::import_worker::read(&path, budget, &mut |m| {
                let _ = early_tx.send_blocking(Msg::Model(Box::new(m), false));
            });
            let _ = tx.send_blocking(match result {
                Ok(m) => Msg::Model(Box::new(m), true),
                Err(e) => Msg::Failed(e),
            });
        })
        .detach();
        cx.spawn(async move |this, cx| {
            // By now the model that was shown before is gone, and its
            // renderer is ready for this one. Without one it starts while
            // the file is read: that takes much longer than most files.
            let gpu = cx.background_executor().spawn(async move {
                if let Some(viewer) = spare() {
                    return Ok(viewer);
                }
                let mut viewer = Viewer::new()?;
                viewer.set_environment(&built_in_environment(hdri::BUILT_IN[0].0)?);
                Ok::<_, String>(Arc::new(Mutex::new(viewer)))
            });
            let mut gpu = Some(gpu);
            while let Ok(msg) = rx.recv().await {
                let (model, finished) = match msg {
                    Msg::Model(m, finished) => (*m, finished),
                    Msg::Failed(e) => {
                        this.update(cx, |this, cx| {
                            this.load = Load::Failed(e);
                            this.refining = false;
                            cx.notify();
                        })
                        .ok();
                        continue;
                    }
                };
                // The first model goes into the renderer started above.
                if let Some(task) = gpu.take() {
                    match task.await {
                        Ok(shared) => {
                            this.update(cx, |this, _| this.viewer = Some(shared)).ok();
                        }
                        Err(e) => {
                            this.update(cx, |this, cx| {
                                this.load = Load::Failed(e);
                                cx.notify();
                            })
                            .ok();
                            break;
                        }
                    }
                }
                let Ok(viewer) = this.update(cx, |this, _| this.viewer.clone()) else { break };
                let loaded =
                    cx.background_executor().spawn(async move { prepare(model, viewer) }).await;
                this.update(cx, |this, cx| this.apply(loaded, finished, cx)).ok();
            }
        })
        .detach();
        Self {
            load: Load::Loading,
            viewer: None,
            view: None,
            goal: None,
            frame: None,
            stale: Vec::new(),
            busy: false,
            again: false,
            drag: None,
            scrubbing: false,
            area: Rc::new(Cell::new(None)),
            scrub_bar: Rc::new(Cell::new(None)),
            focus: cx.focus_handle(),
            light: 0,
            stats: None,
            warnings: Vec::new(),
            background: [0.012, 0.012, 0.014],
            clips: Vec::new(),
            clip: 0,
            time: 0.0,
            playing: false,
            speed: 2,
            ticking: false,
            last_tick: Instant::now(),
            has_bones: false,
            clip_menu: false,
            posed: false,
            refining: false,
            small: false,
        }
    }

    /// The model alone, to turn it inside a panel.
    pub fn small(path: PathBuf, cx: &mut Context<Self>) -> Self {
        let mut view = Self::new(path, cx);
        view.small = true;
        view
    }

    /// Shows a model that has been put in the renderer. The first one frames
    /// the camera; the finished model after an early look keeps it.
    fn apply(&mut self, loaded: Result<Loaded, String>, finished: bool, cx: &mut Context<Self>) {
        let l = match loaded {
            Ok(l) => l,
            Err(e) => {
                self.load = Load::Failed(e);
                cx.notify();
                return;
            }
        };
        let first = self.view.is_none();
        if let Some(viewer) = l.viewer {
            self.viewer = Some(Arc::new(Mutex::new(viewer)));
        }
        if first {
            let (w, h) = self.pixel_size().unwrap_or((800, 600));
            let mut view = View::framing(l.bounds, w, h);
            view.background = self.background;
            view.overlays.gizmo = !self.small;
            self.view = Some(view);
            self.goal = Some(view);
        }
        self.stats = Some(l.stats);
        self.warnings = l.warnings;
        // The finished model after an early look keeps the chosen clip.
        if self.clip >= l.clips.len() {
            self.clip = 0;
            self.time = 0.0;
        }
        self.clips = l.clips;
        self.has_bones = l.has_bones;
        self.load = Load::Ready;
        self.refining = !finished;
        // Smoke screenshots: BHIPPI_SMOKE_CLIP picks a clip or opens the list.
        if finished && crate::smoke::showing("viewer-files") {
            match std::env::var("BHIPPI_SMOKE_CLIP").ok().as_deref() {
                Some("menu") => self.clip_menu = true,
                Some(n) => {
                    if let Ok(i) = n.parse() {
                        self.choose_clip(i, cx);
                    }
                }
                None => {}
            }
        }
        // The smoke run's animated key: playing, skeleton shown.
        if finished && crate::smoke::showing("viewer-fbx-anim") {
            if let (Some(v), Some(g)) = (self.view.as_mut(), self.goal.as_mut()) {
                v.overlays.skeleton = true;
                g.overlays.skeleton = true;
            }
            self.toggle_play(cx);
        }
        self.request_render(cx);
        cx.notify();
    }

    /// The picture's size in device pixels, from the last layout.
    fn pixel_size(&self) -> Option<(u32, u32)> {
        let (b, scale) = self.area.get()?;
        let w = (f32::from(b.size.width) * scale).round().max(1.0) as u32;
        let h = (f32::from(b.size.height) * scale).round().max(1.0) as u32;
        Some((w, h))
    }

    /// The pose the view should show: the chosen clip at the play head.
    fn pose(&self) -> Option<(usize, f32)> {
        let c = self.clips.get(self.clip)?;
        (self.playing || self.posed || self.time > 0.0).then_some((c.index, self.time))
    }

    /// Switches to clip `i` from its start; a playing clip keeps playing.
    fn choose_clip(&mut self, i: usize, cx: &mut Context<Self>) {
        if i >= self.clips.len() {
            return;
        }
        self.clip = i;
        self.time = 0.0;
        self.posed = true;
        self.clip_menu = false;
        if self.playing {
            self.start_ticking(cx);
        }
        self.request_render(cx);
        cx.notify();
    }

    /// Renders the current view on the background thread; a change while
    /// one is being drawn is drawn right after it.
    fn request_render(&mut self, cx: &mut Context<Self>) {
        let (Some(viewer), Some(mut view)) = (self.viewer.clone(), self.view) else { return };
        view.pose = self.pose();
        if self.busy {
            self.again = true;
            return;
        }
        self.busy = true;
        let task = cx.background_spawn(async move {
            let mut v = viewer.lock().map_err(|_| "renderer unavailable".to_string())?;
            v.render(&view)
        });
        cx.spawn(async move |this, cx| {
            let frame = task.await;
            this.update(cx, |this, cx| {
                this.busy = false;
                match frame {
                    Ok(frame) => {
                        if let Some(buf) =
                            image::RgbaImage::from_raw(frame.width, frame.height, frame.bgra)
                        {
                            let picture = Arc::new(RenderImage::new(vec![image::Frame::new(buf)]));
                            this.stale.extend(this.frame.replace(picture));
                        }
                    }
                    Err(e) => this.load = Load::Failed(e),
                }
                if this.again {
                    this.again = false;
                    this.request_render(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Changes where the camera is going; it eases there frame by frame.
    fn steer(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut View)) {
        if let Some(goal) = self.goal.as_mut() {
            f(goal);
            self.start_ticking(cx);
        }
    }

    /// Changes the view at once (settings that do not ease).
    fn set(&mut self, cx: &mut Context<Self>, f: impl Fn(&mut View)) {
        if let (Some(view), Some(goal)) = (self.view.as_mut(), self.goal.as_mut()) {
            f(view);
            f(goal);
            self.request_render(cx);
            cx.notify();
        }
    }

    /// Runs the frame loop while the camera settles or a clip plays.
    fn start_ticking(&mut self, cx: &mut Context<Self>) {
        if self.ticking {
            return;
        }
        self.ticking = true;
        self.last_tick = Instant::now();
        cx.spawn(async move |this, cx| {
            let beats = crate::beat::beats(|| crate::prefs::engine_frame_cap() as f32);
            while beats.recv().await.is_ok() {
                let go_on = this.update(cx, |this, cx| this.tick(cx)).unwrap_or(false);
                if !go_on {
                    break;
                }
            }
        })
        .detach();
    }

    /// One frame: ease the camera, advance the clip. False when all is still.
    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        let now = Instant::now();
        // Real time (a slow frame does not slow the clip; a long stall skips).
        let dt = (now - self.last_tick).as_secs_f32().min(0.5);
        self.last_tick = now;
        let mut moving = false;
        if let (Some(view), Some(goal)) = (self.view.as_mut(), self.goal) {
            let settle = |a: &mut f32, b: f32, eps: f32, moving: &mut bool| {
                let d = b - *a;
                if d.abs() > eps {
                    *a += d * EASE;
                    *moving = true;
                } else {
                    *a = b;
                }
            };
            let eps = goal.distance * 1e-4;
            settle(&mut view.yaw, goal.yaw, 1e-4, &mut moving);
            settle(&mut view.pitch, goal.pitch, 1e-4, &mut moving);
            settle(&mut view.distance, goal.distance, eps, &mut moving);
            for i in 0..3 {
                settle(&mut view.target[i], goal.target[i], eps, &mut moving);
            }
        }
        if self.playing
            && let Some(c) = self.clips.get(self.clip)
        {
            self.time = (self.time + dt * SPEEDS[self.speed]) % c.duration.max(1e-3);
            moving = true;
            cx.notify();
        }
        if moving {
            self.request_render(cx);
        } else {
            self.ticking = false;
        }
        moving
    }

    fn mouse_down(
        &mut self,
        button: MouseButton,
        e: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus);
        if button == MouseButton::Left && e.click_count >= 2 {
            self.refit(cx);
            return;
        }
        self.drag = Some((button, e.position));
    }

    fn mouse_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        // A divider or window being dragged (GPUI's drag) never turns the
        // model, even when its press also landed here.
        if cx.has_active_drag() {
            self.drag = None;
            self.scrubbing = false;
            return;
        }
        if self.scrubbing {
            if e.pressed_button.is_none() {
                self.scrubbing = false;
            } else {
                self.scrub_to(e.position.x, cx);
            }
            return;
        }
        let Some((button, last)) = self.drag else { return };
        // Only the button that started the drag (in this view) turns or
        // moves the model; anything else (a window or column resize) ends it.
        if e.pressed_button != Some(button) {
            self.drag = None;
            return;
        }
        let dx = f32::from(e.position.x - last.x);
        let dy = f32::from(e.position.y - last.y);
        self.drag = Some((button, e.position));
        self.steer(cx, |v| match button {
            MouseButton::Left => {
                v.yaw -= dx * 0.008;
                v.pitch = (v.pitch + dy * 0.008).clamp(-1.5, 1.5);
            }
            _ => {
                // Pan in the view plane.
                let (sy, cy) = v.yaw.sin_cos();
                let (sp, cp) = v.pitch.sin_cos();
                let right = [cy, 0.0, -sy];
                let up = [-sp * sy, cp, -sp * cy];
                let k = v.distance * 0.0016;
                for i in 0..3 {
                    v.target[i] += (-dx * right[i] + dy * up[i]) * k;
                }
            }
        });
    }

    fn wheel(&mut self, e: &ScrollWheelEvent, cx: &mut Context<Self>) {
        let dy = f32::from(e.delta.pixel_delta(px(16.)).y);
        self.steer(cx, |v| v.distance = (v.distance * (-dy * 0.0015).exp()).clamp(1e-4, 1e6));
    }

    fn key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if k.modifiers.control || k.modifiers.alt || k.modifiers.platform {
            return;
        }
        match k.key.as_str() {
            "f" => self.refit(cx),
            "space" => self.toggle_play(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Frames the model as shown (posed, turned for Z-up).
    fn refit(&mut self, cx: &mut Context<Self>) {
        let (Some(viewer), Some(goal)) = (self.viewer.clone(), self.goal) else { return };
        // The bounds come from the renderer, which may be busy: ask off the
        // UI thread.
        let task =
            cx.background_spawn(async move { viewer.lock().ok().and_then(|v| v.bounds(&goal)) });
        cx.spawn(async move |this, cx| {
            if let Some(b) = task.await {
                this.update(cx, |this, cx| this.steer(cx, |v| v.frame(b))).ok();
            }
        })
        .detach();
    }

    fn toggle_play(&mut self, cx: &mut Context<Self>) {
        if self.clips.is_empty() {
            return;
        }
        self.playing = !self.playing;
        if self.playing {
            self.start_ticking(cx);
        } else {
            self.request_render(cx);
        }
        cx.notify();
    }

    fn scrub_to(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let (Some((b, _)), Some(c)) = (self.scrub_bar.get(), self.clips.get(self.clip)) else {
            return;
        };
        let w = f32::from(b.size.width).max(1.0);
        let f = (f32::from(x - b.origin.x) / w).clamp(0.0, 1.0);
        self.time = f * c.duration;
        self.request_render(cx);
        cx.notify();
    }

    fn cycle_light(&mut self, cx: &mut Context<Self>) {
        let Some(viewer) = self.viewer.clone() else { return };
        self.light = (self.light + 1) % hdri::BUILT_IN.len();
        let name = hdri::BUILT_IN[self.light].0;
        // Building the light's maps takes a moment: off the UI thread.
        let task = cx.background_spawn(async move {
            if let (Ok(env), Ok(mut v)) = (built_in_environment(name), viewer.lock()) {
                v.set_environment(&env);
            }
        });
        cx.spawn(async move |this, cx| {
            task.await;
            this.update(cx, |this, cx| this.request_render(cx)).ok();
        })
        .detach();
        cx.notify();
    }

    /// The model's numbers for the stats card, as (label, value).
    fn stat_items(&self) -> Vec<(&'static str, String)> {
        let Some(s) = &self.stats else { return Vec::new() };
        let mut v = vec![("Triangles", group(s.triangles))];
        if s.faces != s.triangles {
            v.push(("Faces", group(s.faces)));
        }
        if s.quads > 0 {
            v.push(("Quads", group(s.quads)));
        }
        v.push(("Vertices", group(s.vertices)));
        v.push(("Meshes", group(s.meshes)));
        v.push(("Materials", group(s.materials)));
        if s.textures > 0 {
            v.push(("Textures", group(s.textures)));
        }
        if s.bones > 0 {
            v.push(("Bones", group(s.bones)));
        }
        if s.blend_shapes > 0 {
            v.push(("Blend shapes", group(s.blend_shapes)));
        }
        if s.clips > 0 {
            v.push(("Animations", group(s.clips)));
        }
        v.push(("File", size_text(s.file_bytes)));
        v
    }
}

fn group(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn size_text(bytes: u64) -> String {
    match bytes {
        b if b >= 1 << 20 => format!("{:.1} MB", b as f64 / f64::from(1u32 << 20)),
        b if b >= 1 << 10 => format!("{} KB", b >> 10),
        b => format!("{b} bytes"),
    }
}

fn clock(t: f32) -> String {
    format!("{}:{:05.2}", (t / 60.0).floor() as u32, t % 60.0)
}

/// Size of the toolbar's square buttons, and of their glyphs.
const BUTTON: f32 = 28.;
const GLYPH: f32 = 15.;
/// Corner radius of the floating cards.
const CARD_RADIUS: f32 = 8.;

/// A floating card over the picture: raised surface, hairline border.
pub(super) fn card(theme: &Theme) -> gpui::Div {
    div()
        .bg(theme.bg_raised)
        .border_1()
        .border_color(theme.border)
        .rounded(px(CARD_RADIUS))
        .shadow_md()
}

/// Presses on a floating card stay on it: they never reach the picture
/// below (which would close the clip list before its row is clicked, or
/// start turning the model under a button).
pub(super) fn own_presses<E: InteractiveElement>(e: E) -> E {
    e.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
}

/// The playback card's widest size, and the narrowest it is drawn beside
/// the axis gizmo (narrower panes lift it above the gizmo).
const PLAYBACK_MAX: f32 = 520.;
const PLAYBACK_MIN_BESIDE: f32 = 360.;
/// Below these card widths the time, then the speed, are left out.
const PLAYBACK_TIME_MIN: f32 = 340.;
const PLAYBACK_SPEED_MIN: f32 = 240.;
/// A viewer narrower than this puts the toolbar above the stats card; one
/// narrower than `STATS_MIN_VIEW` leaves the stats card out.
const TOP_ROW_MIN: f32 = 480.;
const STATS_MIN_VIEW: f32 = 280.;

/// A square icon button; `on` shows it pressed in the accent colour.
pub(super) fn icon_button(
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

/// A thin upright line between button groups.
pub(super) fn divider(theme: &Theme) -> gpui::Div {
    div().flex_none().w(px(1.)).h(px(16.)).mx(px(SPACE_XS)).bg(theme.border)
}

/// A rounded text button (clip name, speed).
pub(super) fn pill(id: impl Into<gpui::ElementId>, theme: &Theme) -> gpui::Stateful<gpui::Div> {
    let hover = theme.bg_hover;
    div()
        .id(id)
        .flex_none()
        .flex()
        .items_center()
        .gap(px(SPACE_XS))
        .h(px(24.))
        .px(px(SPACE_SM))
        .rounded(px(RADIUS_SM))
        .bg(theme.bg_active)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .text_size(px(TEXT_META))
        .text_color(theme.text)
}

/// A display setting the toolbar flips.
type Flip = fn(&mut View);

impl ModelView {
    fn toolbar(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let v = self.goal.unwrap_or_else(|| View::framing(([0.0; 3], [1.0; 3]), 1, 1));
        let o = v.overlays;
        let mut show: Vec<(&'static str, Icon, bool, &'static str, Flip)> = vec![
            ("model-wire", Icon::Wireframe, o.wireframe, "Wireframe", |v| {
                v.overlays.wireframe = !v.overlays.wireframe
            }),
            ("model-normals", Icon::Normals, o.normals, "Normals", |v| {
                v.overlays.normals = !v.overlays.normals
            }),
            ("model-uv", Icon::Checker, o.uv_checker, "UV checker", |v| {
                v.overlays.uv_checker = !v.overlays.uv_checker
            }),
            ("model-bounds", Icon::Bounds, o.bounds, "Bounding box", |v| {
                v.overlays.bounds = !v.overlays.bounds
            }),
        ];
        if self.has_bones {
            show.push(("model-skeleton", Icon::Bone, o.skeleton, "Skeleton", |v| {
                v.overlays.skeleton = !v.overlays.skeleton
            }));
        }
        let look: Vec<(&'static str, Icon, bool, &'static str, Flip)> = vec![
            ("model-zup", Icon::AxisUp, v.z_up, "Z up (files made with Z pointing up)", |v| {
                v.z_up = !v.z_up
            }),
            (
                "model-true",
                Icon::Shine,
                v.true_material,
                "True material (the file's metal and gloss)",
                |v| v.true_material = !v.true_material,
            ),
        ];
        let button =
            |(id, glyph, on, tip, flip): (&'static str, Icon, bool, &'static str, Flip),
             cx: &mut Context<Self>| {
                icon_button(id, glyph, on, theme).tooltip(bhippi_ui::kit::tooltip(tip)).on_click(
                    cx.listener(move |this, _, _, cx| {
                        let z_before = this.goal.is_some_and(|g| g.z_up);
                        this.set(cx, flip);
                        // Turning the model: frame it again.
                        if this.goal.is_some_and(|g| g.z_up) != z_before {
                            this.refit(cx);
                        }
                    }),
                )
            };
        let mut bar = own_presses(card(theme).id("model-toolbar"))
            .flex()
            .flex_wrap()
            .max_w_full()
            .justify_end()
            .items_center()
            .p(px(3.));
        for b in show {
            bar = bar.child(button(b, cx));
        }
        bar = bar.child(divider(theme));
        for b in look {
            bar = bar.child(button(b, cx));
        }
        let light = hdri::BUILT_IN[self.light].1;
        bar.child(
            icon_button("model-light", Icon::Sun, false, theme)
                .tooltip(bhippi_ui::kit::tooltip(format!(
                    "Studio light: {light} (click for the next)"
                )))
                .on_click(cx.listener(|this, _, _, cx| this.cycle_light(cx))),
        )
        .child(divider(theme))
        .child(
            icon_button("model-frame", Icon::FitScreen, false, theme)
                .tooltip(bhippi_ui::kit::tooltip("Frame the model (F)"))
                .on_click(cx.listener(|this, _, _, cx| this.refit(cx))),
        )
    }

    /// The numbers card: label on the left, value on the right.
    fn stats_card(&self, theme: &Theme) -> Option<impl IntoElement> {
        let items = self.stat_items();
        if items.is_empty() {
            return None;
        }
        let rows = items.into_iter().map(|(label, value)| {
            div()
                .flex()
                .justify_between()
                .gap(px(SPACE_SM * 2.0))
                .child(div().text_color(theme.text_muted).child(label))
                .child(
                    div().text_color(theme.text).font_weight(gpui::FontWeight::MEDIUM).child(value),
                )
        });
        let warning = self.warnings.first().map(|w| {
            div()
                .mt(px(SPACE_XS))
                .pt(px(SPACE_XS))
                .border_t_1()
                .border_color(theme.border)
                .flex()
                .gap(px(SPACE_XS))
                .max_w(px(200.))
                .child(icon(Icon::AlertTriangle).size(px(12.)).text_color(theme.warn).flex_none())
                .child(div().text_color(theme.text_muted).child(w.clone()))
        });
        Some(
            own_presses(card(theme).id("model-stats"))
                .flex()
                .flex_col()
                .gap(px(2.))
                .min_w(px(150.))
                .px(px(SPACE_SM + 2.0))
                .py(px(SPACE_SM))
                .text_size(px(TEXT_META))
                .children(self.refining.then(|| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(SPACE_XS))
                        .mb(px(2.))
                        .text_color(theme.text_muted)
                        .child(icon(Icon::Loader).size(px(12.)).text_color(theme.accent))
                        .child("Loading textures\u{2026}")
                }))
                .children(rows)
                .children(warning),
        )
    }

    /// The playback card, `width` wide at most.
    fn playback(
        &self,
        width: f32,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let c = self.clips.get(self.clip)?;
        let (show_time, show_speed) = (width >= PLAYBACK_TIME_MIN, width >= PLAYBACK_SPEED_MIN);
        let frac = (self.time / c.duration.max(1e-3)).clamp(0.0, 1.0);
        let placed = self.scrub_bar.clone();
        let (accent, track) = (theme.accent, theme.bg_active);
        let scrub = div()
            .id("model-scrub")
            .flex_1()
            .min_w(px(40.))
            .h(px(20.))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus);
                    this.scrubbing = true;
                    this.scrub_to(e.position.x, cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, _| this.scrubbing = false),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        placed.set(Some((bounds, window.scale_factor())));
                        let mid = bounds.origin.y + bounds.size.height / 2.0;
                        let line = Bounds::new(
                            gpui::point(bounds.origin.x, mid - px(2.)),
                            gpui::size(bounds.size.width, px(4.)),
                        );
                        window.paint_quad(gpui::fill(line, track).corner_radii(px(2.)));
                        let done =
                            Bounds::new(line.origin, gpui::size(bounds.size.width * frac, px(4.)));
                        window.paint_quad(gpui::fill(done, accent).corner_radii(px(2.)));
                        let x = bounds.origin.x + bounds.size.width * frac;
                        let knob = Bounds::new(
                            gpui::point(x - px(6.), mid - px(6.)),
                            gpui::size(px(12.), px(12.)),
                        );
                        window.paint_quad(gpui::fill(knob, gpui::white()).corner_radii(px(6.)));
                    },
                )
                .size_full(),
            );
        let many = self.clips.len() > 1;
        let clip_pill = pill("model-clip", theme)
            .max_w(px(if show_time { 160. } else { 110. }))
            .child(
                div().overflow_hidden().text_ellipsis().whitespace_nowrap().child(c.name.clone()),
            )
            .when(many, |p| {
                p.child(icon(Icon::ChevronDown).size(px(12.)).text_color(theme.text_muted))
            })
            .tooltip(bhippi_ui::kit::tooltip(if many {
                "Choose the animation"
            } else {
                "The file's animation"
            }))
            .on_click(cx.listener(|this, _, _, cx| {
                if this.clips.len() > 1 {
                    this.clip_menu = !this.clip_menu;
                    cx.notify();
                }
            }));
        Some(
            own_presses(card(theme).id("model-playback"))
                .w_full()
                .flex()
                .items_center()
                .gap(px(SPACE_SM))
                .p(px(SPACE_XS + 1.0))
                .pr(px(SPACE_SM))
                .child(
                    icon_button(
                        "model-play",
                        if self.playing { Icon::Pause } else { Icon::Play },
                        self.playing,
                        theme,
                    )
                    .tooltip(bhippi_ui::kit::tooltip(if self.playing {
                        "Pause (Space)"
                    } else {
                        "Play (Space)"
                    }))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_play(cx))),
                )
                .child(clip_pill)
                .child(scrub)
                .when(show_time, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .text_size(px(TEXT_META))
                            .font_family(bhippi_ui::theme::mono_family(cx))
                            .text_color(theme.text_muted)
                            .child(format!("{} / {}", clock(self.time), clock(c.duration))),
                    )
                })
                .when(show_speed, |d| {
                    d.child(
                        pill("model-speed", theme)
                            .child(format!("{}\u{d7}", SPEEDS[self.speed]))
                            .tooltip(bhippi_ui::kit::tooltip("Playback speed"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.speed = (this.speed + 1) % SPEEDS.len();
                                cx.notify();
                            })),
                    )
                }),
        )
    }

    /// The list of animations, above the playback card.
    fn clip_menu(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if !self.clip_menu || self.clips.len() < 2 {
            return None;
        }
        let hover = theme.bg_hover;
        let rows = self.clips.iter().enumerate().map(|(i, c)| {
            let chosen = i == self.clip;
            div()
                .id(("model-clip-row", i))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(SPACE_SM * 2.0))
                .px(px(SPACE_SM))
                .py(px(SPACE_XS))
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .when(chosen, |d| d.bg(theme.bg_active))
                .child(div().text_color(theme.text).child(c.name.clone()))
                .child(div().text_color(theme.text_faint).child(clock(c.duration)))
                .on_click(cx.listener(move |this, _, _, cx| this.choose_clip(i, cx)))
        });
        Some(
            own_presses(card(theme).id("model-clip-menu"))
                .flex()
                .flex_col()
                .p(px(SPACE_XS))
                .min_w(px(160.))
                .max_w_full()
                .max_h(px(240.))
                .overflow_y_scroll()
                .text_size(px(TEXT_META))
                .children(rows),
        )
    }
}

impl Render for ModelView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        for old in self.stale.drain(..) {
            cx.drop_image(old, Some(window));
        }
        // The background follows the pane's colour.
        let bg = theme.bg;
        let background = [linear(bg.r), linear(bg.g), linear(bg.b)];
        if background != self.background {
            self.background = background;
            self.set(cx, move |v| v.background = background);
        }
        // Follow the layout size and the window's scale.
        let scale = window.scale_factor();
        if let (Some((w, h)), Some(view)) = (self.pixel_size(), self.view)
            && ((view.width, view.height) != (w, h) || view.scale != scale)
        {
            self.set(cx, move |v| {
                v.width = w;
                v.height = h;
                v.scale = scale;
            });
        }
        let area = self.area.clone();
        let picture = self.frame.clone();
        let stage = div()
            .id("model-view-stage")
            .track_focus(&self.focus)
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .bg(bg)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| this.key(e, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, w, cx| {
                    this.clip_menu = false;
                    this.mouse_down(MouseButton::Left, e, w, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, e: &MouseDownEvent, w, cx| {
                    this.mouse_down(MouseButton::Right, e, w, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|this, e: &MouseDownEvent, w, cx| {
                    this.mouse_down(MouseButton::Middle, e, w, cx)
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| this.mouse_move(e, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, _| this.drag = None),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, _| {
                    this.drag = None;
                    this.scrubbing = false;
                }),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|this, _: &MouseUpEvent, _, _| this.drag = None),
            )
            .on_mouse_up_out(
                MouseButton::Right,
                cx.listener(|this, _: &MouseUpEvent, _, _| {
                    this.drag = None;
                    this.scrubbing = false;
                }),
            )
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(|this, _: &MouseUpEvent, _, _| this.drag = None),
            )
            .on_mouse_up_out(
                MouseButton::Middle,
                cx.listener(|this, _: &MouseUpEvent, _, _| {
                    this.drag = None;
                    this.scrubbing = false;
                }),
            )
            .on_scroll_wheel(cx.listener(|this, e: &ScrollWheelEvent, _, cx| this.wheel(e, cx)))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let first = area.get().is_none();
                        let scale = window.scale_factor();
                        area.set(Some((bounds, scale)));
                        // Drawn at its own pixel size, centred: while the pane
                        // is resized the last frame stays still (not
                        // stretched) until the frame for the new size comes.
                        if let Some(picture) = picture {
                            let size = picture.size(0);
                            let w = px(size.width.0 as f32 / scale);
                            let h = px(size.height.0 as f32 / scale);
                            let origin = gpui::point(
                                bounds.origin.x + (bounds.size.width - w) / 2.0,
                                bounds.origin.y + (bounds.size.height - h) / 2.0,
                            );
                            let at = Bounds::new(origin, gpui::size(w, h));
                            window.with_content_mask(
                                Some(gpui::ContentMask { bounds }),
                                |window| {
                                    let _ = window.paint_image(
                                        at,
                                        Corners::default(),
                                        picture,
                                        0,
                                        false,
                                    );
                                },
                            );
                        }
                        if first {
                            // `refresh` does nothing while drawing: ask on the next frame.
                            window.on_next_frame(|window, _| window.refresh());
                        }
                    },
                )
                .size_full(),
            );
        let message = match &self.load {
            Load::Loading => Some((Icon::Loader, "Opening the model\u{2026}".to_string())),
            Load::Failed(e) => Some((Icon::AlertCircle, format!("Could not read this file: {e}"))),
            Load::Ready => None,
        };
        let stage = stage.children(message.map(|(glyph, m)| {
            div()
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(SPACE_SM))
                .px(px(SPACE_SM * 3.0))
                .text_size(px(TEXT_META))
                .text_color(theme.text_muted)
                .child(icon(glyph).size(px(20.)).text_color(theme.text_faint))
                .child(m)
        }));
        let ready = matches!(self.load, Load::Ready) && !self.small;
        let gap = px(SPACE_SM);
        // Wide: stats card left, toolbar right. Narrow: the toolbar (which
        // wraps) above the stats card; very narrow: no stats card.
        let width = self.area.get().map_or(f32::MAX, |(b, _)| f32::from(b.size.width));
        let top = ready.then(|| {
            let stats = (width >= STATS_MIN_VIEW).then(|| self.stats_card(&theme)).flatten();
            let row = div().absolute().top(gap).left(gap).right(gap).flex().gap(gap);
            if width >= TOP_ROW_MIN {
                row.items_start()
                    .justify_between()
                    .children(stats)
                    .child(div().flex_1())
                    .child(self.toolbar(&theme, cx))
            } else {
                row.flex_col()
                    .items_end()
                    .child(self.toolbar(&theme, cx))
                    .child(div().w_full().flex().children(stats))
            }
        });
        // Axis letters beside the gizmo's tips (bottom-left corner).
        let labels = self.view.filter(|v| ready && v.overlays.gizmo).map(|v| {
            let tips = v.gizmo_tips();
            let colours = [gpui::rgb(0xee5252), gpui::rgb(0x73d959), gpui::rgb(0x598cfa)];
            div()
                .absolute()
                .left_0()
                .bottom_0()
                .w(px(GIZMO_SIZE as f32))
                .h(px(GIZMO_SIZE as f32))
                .children(["X", "Y", "Z"].into_iter().zip(tips).zip(colours).map(
                    |((name, tip), colour)| {
                        div()
                            .absolute()
                            .left(px(tip[0] - 4.0))
                            .top(px(tip[1] - 7.0))
                            .text_size(px(10.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(colour)
                            .child(name)
                    },
                ))
        });
        let menu =
            if ready { self.clip_menu(&theme, cx).map(|m| m.into_any_element()) } else { None };
        // The playback card: centred, at most PLAYBACK_MAX wide, as far
        // from the right edge as the gizmo takes on the left; a narrow pane
        // lifts it above the gizmo with small even gaps.
        let gizmo = GIZMO_SIZE as f32;
        let (side, lift) = if width - 2.0 * gizmo >= PLAYBACK_MIN_BESIDE {
            (px(gizmo), gap)
        } else {
            (gap, px(gizmo))
        };
        let card_width = (width - 2.0 * f32::from(side)).min(PLAYBACK_MAX);
        let bottom = if ready {
            self.playback(card_width, &theme, cx).map(|p| {
                div().absolute().bottom(lift).left(side).right(side).flex().justify_center().child(
                    div()
                        .w_full()
                        .max_w(px(PLAYBACK_MAX))
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(px(SPACE_XS))
                        .children(menu)
                        .child(p),
                )
            })
        } else {
            None
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(stage.children(top).children(labels).children(bottom))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_sizes_read_well() {
        assert_eq!(group(1234567), "1,234,567");
        assert_eq!(group(12), "12");
        assert_eq!(size_text(2048), "2 KB");
        assert_eq!(size_text(3 * 1024 * 1024), "3.0 MB");
        assert_eq!(clock(75.5), "1:15.50");
    }
}
