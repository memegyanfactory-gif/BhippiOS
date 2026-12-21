//! The picture viewer (UI fixes U14.3): any image or texture
//! `bhippi_formats::picture` reads, shown in the Files pane and the side
//! view.
//!
//! It opens fitted to the pane. The wheel zooms around the pointer, a drag
//! pans, F fits, 1 shows it at actual size (one image pixel per screen
//! pixel), a double-click switches between the two. Transparent pictures sit
//! on a checkerboard. Cards over the picture hold the zoom controls, the
//! channel picker (RGBA, RGB, R, G, B, A), exposure and tone mapping for HDR
//! files, the layer or part picker (EXR, PSD, TIFF pages, icon sizes), mip,
//! array-layer and cube-face pickers for textures, and play, pause and frame
//! step for animations; an info card lists what the file is.
//!
//! Decoding runs in a worker process held to the load limit
//! (`picture_worker`): a picture is decoded once, shrunk to at most
//! [`BASE_SIDE`] for the overview; zoomed in past that, the visible part
//! comes again at full resolution (a crop), so a 16k texture shows every
//! pixel without holding it all here. Nothing is redrawn while nothing
//! changes.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bhippi_formats::picture::wire::Message;
use bhippi_formats::picture::{
    CUBE_FACES, Channel, Frame, Info, Look, PictureError, Selection, Surface, ToneMap, display,
};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{Ellipsis as _, tooltip};
use bhippi_ui::theme::{SPACE_SM, SPACE_XS, TEXT_META, Theme, active_theme};
use gpui::{
    Bounds, Context, Corners, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, RenderImage, ScrollWheelEvent, Window,
    canvas, div, prelude::*, px,
};

use super::model_view::{card, divider, icon_button, own_presses, pill};
use crate::picture_worker::{PictureWorker, decode_request, region_request};

/// Longest side of the overview image held here.
pub const BASE_SIDE: u32 = 2048;
/// Longest side a close-up or a rendered SVG is ever drawn at.
const DETAIL_MAX: u32 = 4096;
/// The animation frames together hold at most about this many pixels.
const FRAME_BUDGET: u64 = 48 << 20;
/// Zoom steps of the buttons and the wheel.
const ZOOM_STEP: f32 = 1.25;
/// Checkerboard cell size, logical px.
const CHECKER: f32 = 8.0;
/// A close-up is asked for this long after the view stops changing.
const SETTLE: Duration = Duration::from_millis(140);
/// Below this pane width the info card is left out.
const INFO_MIN_VIEW: f32 = 420.;

type Placed = Rc<Cell<Option<(Bounds<Pixels>, f32)>>>;

/// Why a picture is not shown.
#[derive(Debug, Clone, PartialEq)]
enum Problem {
    Picture(PictureError),
    /// The worker could not run or stopped (memory, crash).
    Reader(String),
}

enum Load {
    Loading,
    Failed(Problem),
    Ready,
}

/// The full-resolution crop drawn over the overview while zoomed in.
struct Detail {
    /// The rectangle of the full image it covers (x, y, w, h).
    rect: (u32, u32, u32, u32),
    surface: Arc<Surface>,
    /// Nearest-neighbour enlargement (crisp pixels when magnified).
    upscale: u32,
    image: Option<Arc<RenderImage>>,
}

/// A list opened from a card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Menu {
    Parts,
}

pub struct ImageView {
    worker: Option<Arc<Mutex<PictureWorker>>>,
    load: Load,
    info: Option<Info>,
    sel: Selection,
    look: Look,
    /// The decoded overview and the full size it was shrunk from.
    base: Option<Arc<Surface>>,
    full: (u32, u32),
    shown: Option<Arc<RenderImage>>,
    detail: Option<Detail>,
    /// Animation frames (all in one image) and the frame drawn.
    frames: Option<Arc<Vec<Frame>>>,
    frame: usize,
    playing: bool,
    /// Pictures no longer drawn; freed on the next draw.
    stale: Vec<Arc<RenderImage>>,
    /// Logical px per image px; `None` while fitted.
    zoom: Option<f32>,
    /// The picture's centre, from the pane's centre (logical px).
    pan: (f32, f32),
    drag: Option<Point<Pixels>>,
    area: Placed,
    focus: FocusHandle,
    checker: bool,
    info_card: bool,
    menu: Option<Menu>,
    /// Bumped by every change that makes older answers stale.
    generation: u64,
    /// Bumped by every view change (a pending close-up waits for quiet).
    view_generation: u64,
    /// A decode for a new selection is under way.
    busy: bool,
    /// A smoke-run state waiting for the picture to open.
    smoke: Option<SmokeSetup>,
}

/// A viewer state for the smoke run's screenshots.
#[derive(Debug, Clone, Default)]
pub struct SmokeSetup {
    pub sel: Option<Selection>,
    pub look: Option<Look>,
    /// Logical px per image px.
    pub zoom: Option<f32>,
    pub parts_menu: bool,
    /// Paused on this frame.
    pub frame: Option<usize>,
}

impl ImageView {
    pub fn new(path: PathBuf, cx: &mut Context<Self>) -> Self {
        let task = cx.background_spawn(async move { open(&path) });
        cx.spawn(async move |this, cx| {
            let opened = task.await;
            this.update(cx, |this, cx| this.opened(opened, cx)).ok();
        })
        .detach();
        Self {
            worker: None,
            load: Load::Loading,
            info: None,
            sel: Selection::default(),
            look: Look::default(),
            base: None,
            full: (0, 0),
            shown: None,
            detail: None,
            frames: None,
            frame: 0,
            playing: false,
            stale: Vec::new(),
            zoom: None,
            pan: (0.0, 0.0),
            drag: None,
            area: Rc::new(Cell::new(None)),
            focus: cx.focus_handle(),
            checker: true,
            info_card: true,
            menu: None,
            generation: 0,
            view_generation: 0,
            busy: false,
            smoke: None,
        }
    }

    /// For the smoke run: a viewer state, applied once the picture is open.
    pub fn smoke_setup(&mut self, setup: SmokeSetup, cx: &mut Context<Self>) {
        if matches!(self.load, Load::Ready) {
            self.apply_smoke(setup, cx);
        } else {
            self.smoke = Some(setup);
        }
    }

    fn apply_smoke(&mut self, setup: SmokeSetup, cx: &mut Context<Self>) {
        if let Some(look) = setup.look {
            self.set_look(look, cx);
        }
        if let Some(zoom) = setup.zoom {
            self.zoom = Some(zoom);
            self.pan = (0.0, 0.0);
            self.view_changed(cx);
        }
        if setup.parts_menu {
            self.menu = Some(Menu::Parts);
        }
        if let Some(frame) = setup.frame {
            self.playing = false;
            self.frame = frame.min(self.frame_count().saturating_sub(1));
        }
        if let Some(sel) = setup.sel {
            self.choose(sel, cx);
        }
        cx.notify();
    }

    fn opened(&mut self, opened: Opened, cx: &mut Context<Self>) {
        match opened {
            Opened::Failed(p) => self.load = Load::Failed(p),
            Opened::Ready { worker, info, picture } => {
                self.look = Look::for_info(&info);
                self.info_card = true;
                self.info = Some(info);
                self.worker = Some(worker);
                self.take(picture, cx);
                if let Some(setup) = self.smoke.take()
                    && matches!(self.load, Load::Ready)
                {
                    self.apply_smoke(setup, cx);
                }
            }
        }
        cx.notify();
    }

    /// Takes a decoded picture (or frames) for the current selection.
    fn take(&mut self, picture: Result<Decoded, Problem>, cx: &mut Context<Self>) {
        self.busy = false;
        match picture {
            Err(p) => self.load = Load::Failed(p),
            Ok(Decoded::Still { full, surface }) => {
                self.full = full;
                self.base = Some(Arc::new(surface));
                self.frames = None;
                self.load = Load::Ready;
            }
            Ok(Decoded::Frames(frames)) => {
                self.full = self
                    .info
                    .as_ref()
                    .map_or((frames[0].surface.width, frames[0].surface.height), |i| {
                        (i.width, i.height)
                    });
                self.frames = Some(Arc::new(frames));
                self.base = None;
                self.frame = 0;
                self.load = Load::Ready;
                self.play(true, cx);
            }
        }
        self.stale.extend(self.detail.take().and_then(|d| d.image));
        self.render_pictures(cx);
        self.view_changed(cx);
    }

    // ---------------------------------------------------------- decoding

    /// Shows another part, layer, face or mip.
    fn choose(&mut self, sel: Selection, cx: &mut Context<Self>) {
        if sel == self.sel {
            return;
        }
        let Some(worker) = self.worker.clone() else { return };
        let size_changes = sel.mip != self.sel.mip || sel.part != self.sel.part;
        self.sel = sel;
        self.menu = None;
        self.generation += 1;
        self.busy = true;
        if size_changes {
            self.zoom = None;
            self.pan = (0.0, 0.0);
        }
        let generation = self.generation;
        let request = decode_request(sel, BASE_SIDE);
        let task = cx.background_spawn(async move { decoded(ask(&worker, &request)) });
        cx.spawn(async move |this, cx| {
            let picture = task.await;
            this.update(cx, |this, cx| {
                if this.generation == generation {
                    this.take(picture, cx);
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn set_look(&mut self, look: Look, cx: &mut Context<Self>) {
        if look == self.look {
            return;
        }
        self.look = look;
        self.render_pictures(cx);
        cx.notify();
    }

    /// Turns the decoded pixels into drawable images with the current look,
    /// off the UI thread.
    fn render_pictures(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        let look = self.look;
        let base = self.base.clone();
        let frames = self.frames.clone();
        let detail = self.detail.as_ref().map(|d| (d.surface.clone(), d.upscale));
        let task = cx.background_spawn(async move {
            let shown = if let Some(frames) = frames {
                Some(frames_image(&frames, &look))
            } else {
                base.map(|b| drawable(&b, &look, 1))
            };
            let detail = detail.map(|(s, k)| drawable(&s, &look, k));
            (shown, detail)
        });
        cx.spawn(async move |this, cx| {
            let (shown, detail) = task.await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                if let Some(old) = std::mem::replace(&mut this.shown, shown) {
                    this.stale.push(old);
                }
                if let (Some(d), Some(image)) = (this.detail.as_mut(), detail)
                    && let Some(old) = d.image.replace(image)
                {
                    this.stale.push(old);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The view moved or zoomed: a close-up (or a sharper SVG) is asked for
    /// once it settles.
    fn view_changed(&mut self, cx: &mut Context<Self>) {
        self.view_generation += 1;
        let view_generation = self.view_generation;
        cx.notify();
        if self.frames.is_some() || self.base.is_none() {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            this.update(cx, |this, cx| {
                if this.view_generation == view_generation {
                    this.ask_detail(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn ask_detail(&mut self, cx: &mut Context<Self>) {
        let (Some(worker), Some(base), Some((bounds, sf))) =
            (self.worker.clone(), self.base.clone(), self.area.get())
        else {
            return;
        };
        let s = self.scale();
        let (iw, ih) = self.image_size();
        let vector = self.info.as_ref().is_some_and(|i| i.format == "SVG");
        // Device pixels per overview pixel: above 1 the overview is blurry.
        let need = s * sf * iw as f32 / base.width.max(1) as f32;
        if need <= 1.02 {
            if let Some(d) = self.detail.take() {
                self.stale.extend(d.image);
                cx.notify();
            }
            return;
        }
        let generation = self.generation;
        let sel = self.sel;
        let look = self.look;
        if vector {
            // An SVG is drawn again, sharp, at the size shown.
            let side = ((iw.max(ih) as f32 * s * sf).ceil() as u32).min(DETAIL_MAX);
            if side <= base.width.max(base.height) {
                return;
            }
            let request = decode_request(sel, side);
            let task = cx.background_spawn(async move { decoded(ask(&worker, &request)) });
            cx.spawn(async move |this, cx| {
                let picture = task.await;
                this.update(cx, |this, cx| {
                    if this.generation == generation
                        && let Ok(Decoded::Still { surface, .. }) = picture
                    {
                        this.base = Some(Arc::new(surface));
                        this.render_pictures(cx);
                    }
                })
                .ok();
            })
            .detach();
            return;
        }
        // The visible part of the image, in image pixels.
        let rect = self.picture_rect(bounds, sf);
        let x0 = ((f32::from(bounds.origin.x) - rect.0) / s).floor().max(0.0);
        let y0 = ((f32::from(bounds.origin.y) - rect.1) / s).floor().max(0.0);
        let x1 =
            ((f32::from(bounds.origin.x + bounds.size.width) - rect.0) / s).ceil().min(iw as f32);
        let y1 =
            ((f32::from(bounds.origin.y + bounds.size.height) - rect.1) / s).ceil().min(ih as f32);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let region = (x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32);
        if self.detail.as_ref().is_some_and(|d| d.rect == region) {
            return;
        }
        let device = ((region.2.max(region.3) as f32) * s * sf).ceil() as u32;
        let max_side = device.clamp(1, DETAIL_MAX);
        // Magnified: each image pixel becomes k×k screen pixels, drawn
        // crisp instead of blurred.
        let per_pixel = (s * sf).floor().max(1.0) as u32;
        let upscale = per_pixel.min(DETAIL_MAX / region.2.max(region.3).max(1)).max(1);
        let request = region_request(sel, region, max_side);
        let task = cx.background_spawn(async move {
            match ask(&worker, &request) {
                Ok(Message::Surface(s)) => {
                    let image = drawable(&s, &look, upscale);
                    Ok((s, image))
                }
                Ok(Message::Error(e)) => Err(Problem::Picture(e)),
                Ok(_) => Err(Problem::Reader("unexpected answer".into())),
                Err(e) => Err(e),
            }
        });
        cx.spawn(async move |this, cx| {
            let answer = task.await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                if let Ok((surface, image)) = answer {
                    let old = this.detail.replace(Detail {
                        rect: region,
                        surface: Arc::new(surface),
                        upscale,
                        image: Some(image),
                    });
                    this.stale.extend(old.and_then(|d| d.image));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    // ---------------------------------------------------------- geometry

    /// The picture's full size at the current selection.
    fn image_size(&self) -> (u32, u32) {
        if self.full.0 > 0 {
            return self.full;
        }
        self.info.as_ref().map_or((1, 1), |i| (i.width.max(1), i.height.max(1)))
    }

    fn fit_scale(&self) -> f32 {
        let Some((b, sf)) = self.area.get() else { return 1.0 };
        let (iw, ih) = self.image_size();
        let pad = 2.0 * SPACE_SM;
        let vw = (f32::from(b.size.width) - pad).max(16.0);
        let vh = (f32::from(b.size.height) - pad).max(16.0);
        let s = (vw / iw as f32).min(vh / ih as f32);
        // Fitting never enlarges past actual size, except small pictures
        // (icons, pixel art), which may grow to eight times.
        let actual = 1.0 / sf;
        let cap = if iw.max(ih) >= 256 { actual } else { actual * 8.0 };
        s.min(cap)
    }

    /// Logical px per image px now.
    fn scale(&self) -> f32 {
        self.zoom.unwrap_or_else(|| self.fit_scale())
    }

    /// The picture's rectangle (x, y, w, h) in window coordinates, snapped
    /// to device pixels so actual size stays sharp.
    fn picture_rect(&self, b: Bounds<Pixels>, sf: f32) -> (f32, f32, f32, f32) {
        let s = self.scale();
        let (iw, ih) = self.image_size();
        let (w, h) = (iw as f32 * s, ih as f32 * s);
        let cx = f32::from(b.origin.x) + f32::from(b.size.width) / 2.0 + self.pan.0;
        let cy = f32::from(b.origin.y) + f32::from(b.size.height) / 2.0 + self.pan.1;
        let snap = |v: f32| (v * sf).round() / sf;
        (snap(cx - w / 2.0), snap(cy - h / 2.0), w, h)
    }

    fn zoom_limits(&self) -> (f32, f32) {
        let sf = self.area.get().map_or(1.0, |(_, sf)| sf);
        let fit = self.fit_scale();
        (fit.min(1.0 / sf) * 0.25, 64.0 / sf)
    }

    /// Zooms by `factor`, keeping the image point under `anchor` (window
    /// px; the pane's centre when `None`) where it is.
    fn zoom_by(&mut self, factor: f32, anchor: Option<(f32, f32)>, cx: &mut Context<Self>) {
        let Some((b, _)) = self.area.get() else { return };
        let (lo, hi) = self.zoom_limits();
        let s = self.scale();
        let new = (s * factor).clamp(lo, hi);
        if (new - s).abs() < f32::EPSILON {
            return;
        }
        let centre = (
            f32::from(b.origin.x) + f32::from(b.size.width) / 2.0,
            f32::from(b.origin.y) + f32::from(b.size.height) / 2.0,
        );
        let anchor = anchor.unwrap_or(centre);
        let pic = (centre.0 + self.pan.0, centre.1 + self.pan.1);
        let u = ((anchor.0 - pic.0) / s, (anchor.1 - pic.1) / s);
        self.pan = (anchor.0 - u.0 * new - centre.0, anchor.1 - u.1 * new - centre.1);
        self.zoom = Some(new);
        self.clamp_pan();
        self.view_changed(cx);
    }

    fn clamp_pan(&mut self) {
        let Some((b, _)) = self.area.get() else { return };
        let s = self.scale();
        let (iw, ih) = self.image_size();
        let lim_x = ((iw as f32 * s + f32::from(b.size.width)) / 2.0 - 48.0).max(0.0);
        let lim_y = ((ih as f32 * s + f32::from(b.size.height)) / 2.0 - 48.0).max(0.0);
        self.pan = (self.pan.0.clamp(-lim_x, lim_x), self.pan.1.clamp(-lim_y, lim_y));
    }

    fn fit(&mut self, cx: &mut Context<Self>) {
        self.zoom = None;
        self.pan = (0.0, 0.0);
        self.view_changed(cx);
    }

    fn actual_size(&mut self, cx: &mut Context<Self>) {
        let sf = self.area.get().map_or(1.0, |(_, sf)| sf);
        let target = 1.0 / sf;
        let factor = target / self.scale();
        self.zoom_by(factor, None, cx);
        self.zoom = Some(target);
        self.view_changed(cx);
    }

    // ---------------------------------------------------------- playback

    fn frame_count(&self) -> usize {
        self.frames.as_ref().map_or(0, |f| f.len())
    }

    fn play(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.frame_count() < 2 {
            self.playing = false;
            return;
        }
        let was = self.playing;
        self.playing = on;
        if on && !was {
            cx.spawn(async move |this, cx| {
                loop {
                    let Ok(Some(delay)) = this.update(cx, |this, _| {
                        let frames = this.frames.as_ref()?;
                        this.playing.then(|| frames[this.frame].delay_ms.max(20))
                    }) else {
                        break;
                    };
                    cx.background_executor().timer(Duration::from_millis(u64::from(delay))).await;
                    let go_on = this
                        .update(cx, |this, cx| {
                            if !this.playing {
                                return false;
                            }
                            let n = this.frame_count().max(1);
                            this.frame = (this.frame + 1) % n;
                            cx.notify();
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
        cx.notify();
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let n = self.frame_count();
        if n == 0 {
            return;
        }
        self.playing = false;
        self.frame = (self.frame as isize + by).rem_euclid(n as isize) as usize;
        cx.notify();
    }

    // ---------------------------------------------------------- input

    fn key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if k.modifiers.control || k.modifiers.alt || k.modifiers.platform {
            return;
        }
        match k.key.as_str() {
            "f" => self.fit(cx),
            "1" => self.actual_size(cx),
            "+" | "=" => self.zoom_by(ZOOM_STEP, None, cx),
            "-" => self.zoom_by(1.0 / ZOOM_STEP, None, cx),
            "space" if self.frame_count() > 1 => self.play(!self.playing, cx),
            "left" if self.frame_count() > 1 => self.step(-1, cx),
            "right" if self.frame_count() > 1 => self.step(1, cx),
            "escape" if self.menu.is_some() => {
                self.menu = None;
                cx.notify();
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn mouse_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus);
        if self.menu.take().is_some() {
            cx.notify();
        }
        if e.click_count >= 2 {
            // Fitted → actual size at the pointer; otherwise back to fit.
            if self.zoom.is_none() {
                let sf = window.scale_factor();
                let factor = (1.0 / sf) / self.scale();
                let at = (f32::from(e.position.x), f32::from(e.position.y));
                self.zoom_by(factor, Some(at), cx);
            } else {
                self.fit(cx);
            }
            return;
        }
        self.drag = Some(e.position);
    }

    fn mouse_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        if cx.has_active_drag() || e.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            return;
        }
        let Some(last) = self.drag else { return };
        let d = e.position - last;
        self.drag = Some(e.position);
        if self.zoom.is_none() {
            self.zoom = Some(self.fit_scale());
        }
        self.pan.0 += f32::from(d.x);
        self.pan.1 += f32::from(d.y);
        self.clamp_pan();
        self.view_changed(cx);
    }

    fn wheel(&mut self, e: &ScrollWheelEvent, cx: &mut Context<Self>) {
        let dy = f32::from(e.delta.pixel_delta(px(16.)).y);
        if dy == 0.0 {
            return;
        }
        let factor = (dy * 0.0025).exp();
        self.zoom_by(factor, Some((f32::from(e.position.x), f32::from(e.position.y))), cx);
    }
}

// ---------------------------------------------------------- worker side

enum Decoded {
    Still { full: (u32, u32), surface: Surface },
    Frames(Vec<Frame>),
}

// One value per opened file, moved once from the worker thread: its size does not matter.
#[allow(clippy::large_enum_variant)]
enum Opened {
    Ready { worker: Arc<Mutex<PictureWorker>>, info: Info, picture: Result<Decoded, Problem> },
    Failed(Problem),
}

fn ask(worker: &Mutex<PictureWorker>, request: &str) -> Result<Message, Problem> {
    let mut w = worker.lock().map_err(|_| Problem::Reader("The picture reader stopped.".into()))?;
    w.ask(request).map_err(Problem::Reader)
}

fn decoded(answer: Result<Message, Problem>) -> Result<Decoded, Problem> {
    match answer? {
        Message::Decoded { full, surface } => Ok(Decoded::Still { full, surface }),
        Message::Surface(surface) => {
            Ok(Decoded::Still { full: (surface.width, surface.height), surface })
        }
        Message::Frames(frames) if !frames.is_empty() => Ok(Decoded::Frames(frames)),
        Message::Error(e) => Err(Problem::Picture(e)),
        _ => Err(Problem::Reader("The picture reader gave an unexpected answer.".into())),
    }
}

/// The side each animation frame is shrunk to, so all fit [`FRAME_BUDGET`].
fn frame_side(info: &Info) -> u32 {
    let frames = u64::from(info.frames.max(1));
    let per = FRAME_BUDGET / frames;
    let aspect = f64::from(info.width.max(1)) / f64::from(info.height.max(1));
    let long = ((per as f64) * aspect.max(1.0 / aspect)).sqrt() as u32;
    long.clamp(128, BASE_SIDE)
}

/// Starts the worker, reads the info and the first picture.
fn open(path: &std::path::Path) -> Opened {
    let (worker, first) = match PictureWorker::start(path) {
        Ok(started) => started,
        Err(e) => return Opened::Failed(Problem::Reader(e)),
    };
    let info = match first {
        Message::Info(info) => info,
        Message::Error(e) => return Opened::Failed(Problem::Picture(e)),
        _ => return Opened::Failed(Problem::Reader("The picture reader gave no info.".into())),
    };
    let worker = Arc::new(Mutex::new(worker));
    let request = if info.frames > 1 {
        format!("frames {}", frame_side(&info))
    } else {
        decode_request(Selection::default(), BASE_SIDE)
    };
    let picture = decoded(ask(&worker, &request));
    Opened::Ready { worker, info, picture }
}

/// RGBA8 (from the look) as GPUI's BGRA, `k`× enlarged nearest-neighbour.
fn bgra(surface: &Surface, look: &Look, k: u32) -> image::RgbaImage {
    let rgba = display::render(surface, look);
    let (w, h) = (surface.width, surface.height);
    let k = k.max(1);
    let mut out = image::RgbaImage::new(w * k, h * k);
    let buf: &mut [u8] = &mut out;
    let ow = (w * k) as usize;
    for y in 0..h as usize {
        for x in 0..w as usize {
            let i = (y * w as usize + x) * 4;
            let px = [rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]];
            for dy in 0..k as usize {
                let row = (y * k as usize + dy) * ow;
                for dx in 0..k as usize {
                    let o = (row + x * k as usize + dx) * 4;
                    buf[o..o + 4].copy_from_slice(&px);
                }
            }
        }
    }
    out
}

fn drawable(surface: &Surface, look: &Look, k: u32) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(vec![image::Frame::new(bgra(surface, look, k))]))
}

fn frames_image(frames: &[Frame], look: &Look) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(
        frames.iter().map(|f| image::Frame::new(bgra(&f.surface, look, 1))).collect::<Vec<_>>(),
    ))
}

fn problem_text(p: &Problem) -> (Icon, String, String) {
    match p {
        Problem::Picture(PictureError::Damaged(m)) => {
            (Icon::AlertTriangle, "This file is damaged".into(), m.clone())
        }
        Problem::Picture(PictureError::Unsupported(m)) => {
            (Icon::FileImage, "Not shown yet".into(), m.clone())
        }
        Problem::Picture(PictureError::Unreadable(m)) => {
            (Icon::AlertCircle, "Could not open this file".into(), m.clone())
        }
        Problem::Reader(m) => (Icon::AlertCircle, "Could not show this picture".into(), m.clone()),
    }
}

fn zoom_text(z: f32) -> String {
    let p = z * 100.0;
    if p >= 10.0 { format!("{p:.0}%") } else { format!("{p:.1}%") }
}

// ---------------------------------------------------------- drawing

/// A small text button inside a segmented group.
fn segment(
    id: impl Into<gpui::ElementId>,
    label: &str,
    on: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let hover = theme.bg_hover;
    div()
        .id(id)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .min_w(px(24.))
        .h(px(24.))
        .px(px(6.))
        .rounded(px(5.))
        .cursor_pointer()
        .text_size(px(TEXT_META))
        .font_weight(gpui::FontWeight::MEDIUM)
        .when(on, |d| d.bg(theme.bg_active).text_color(theme.text))
        .when(!on, |d| d.text_color(theme.text_muted))
        .hover(move |s| s.bg(hover))
        .child(label.to_string())
}

/// A muted label beside a control.
fn caption(text: impl Into<gpui::SharedString>, theme: &Theme) -> gpui::Div {
    div()
        .flex_none()
        .px(px(SPACE_XS))
        .text_size(px(TEXT_META))
        .text_color(theme.text_muted)
        .child(text.into())
}

/// A value between two step buttons.
fn value(text: impl Into<gpui::SharedString>, theme: &Theme) -> gpui::Div {
    div()
        .flex_none()
        .min_w(px(52.))
        .flex()
        .justify_center()
        .text_size(px(TEXT_META))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(theme.text)
        .child(text.into())
}

fn bar(theme: &Theme, id: &'static str) -> gpui::Stateful<gpui::Div> {
    own_presses(card(theme).id(id)).flex().items_center().gap(px(2.)).p(px(3.))
}

impl ImageView {
    fn toolbar(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let fitted = self.zoom.is_none();
        let sf = self.area.get().map_or(1.0, |(_, sf)| sf);
        let actual = self.zoom.is_some_and(|z| (z * sf - 1.0).abs() < 0.001);
        bar(theme, "pic-toolbar")
            .child(
                icon_button("pic-zoom-out", Icon::ZoomOut, false, theme)
                    .tooltip(tooltip("Zoom out (\u{2212})"))
                    .on_click(
                        cx.listener(|this, _, _, cx| this.zoom_by(1.0 / ZOOM_STEP, None, cx)),
                    ),
            )
            .child(
                div()
                    .id("pic-zoom-value")
                    .cursor_pointer()
                    .child(value(zoom_text(self.scale() * sf), theme))
                    .tooltip(tooltip("Zoom (100% is one image pixel per screen pixel)")),
            )
            .child(
                icon_button("pic-zoom-in", Icon::ZoomIn, false, theme)
                    .tooltip(tooltip("Zoom in (+)"))
                    .on_click(cx.listener(|this, _, _, cx| this.zoom_by(ZOOM_STEP, None, cx))),
            )
            .child(divider(theme))
            .child(
                icon_button("pic-actual", Icon::ActualSize, actual, theme)
                    .tooltip(tooltip("Actual size (1)"))
                    .on_click(cx.listener(|this, _, _, cx| this.actual_size(cx))),
            )
            .child(
                icon_button("pic-fit", Icon::FitScreen, fitted, theme)
                    .tooltip(tooltip("Fit to the pane (F)"))
                    .on_click(cx.listener(|this, _, _, cx| this.fit(cx))),
            )
            .child(divider(theme))
            .child(
                icon_button("pic-checker", Icon::Checker, self.checker, theme)
                    .tooltip(tooltip("Checkerboard behind transparency"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.checker = !this.checker;
                        cx.notify();
                    })),
            )
            .child(
                icon_button("pic-info", Icon::Info, self.info_card, theme)
                    .tooltip(tooltip("File info"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.info_card = !this.info_card;
                        cx.notify();
                    })),
            )
    }

    fn info_panel(&self, theme: &Theme) -> Option<impl IntoElement> {
        let info = self.info.as_ref()?;
        let mut rows = info.rows();
        // What is drawn now, when it is not the whole file.
        let (iw, ih) = self.image_size();
        if (iw, ih) != (info.width, info.height) {
            rows.insert(2, ("Shown", format!("{iw} \u{00d7} {ih}")));
        }
        let row = |(label, v): (&'static str, String)| {
            div()
                .flex()
                .justify_between()
                .gap(px(SPACE_SM * 2.0))
                .child(div().flex_none().text_color(theme.text_muted).child(label))
                .child(
                    div()
                        .min_w_0()
                        .ellipsis()
                        .text_color(theme.text)
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .child(v),
                )
        };
        let notes = info.notes.iter().take(3).map(|n| {
            div()
                .flex()
                .gap(px(SPACE_XS))
                .items_start()
                .child(icon(Icon::Info).size(px(12.)).mt(px(1.)).text_color(theme.text_faint))
                .child(div().min_w_0().text_color(theme.text_muted).child(n.clone()))
        });
        let has_notes = !info.notes.is_empty();
        Some(
            own_presses(card(theme).id("pic-info-card"))
                .flex()
                .flex_col()
                .gap(px(2.))
                .min_w(px(170.))
                .max_w(px(260.))
                .px(px(SPACE_SM + 2.0))
                .py(px(SPACE_SM))
                .text_size(px(TEXT_META))
                .children(self.busy.then(|| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(SPACE_XS))
                        .mb(px(2.))
                        .text_color(theme.text_muted)
                        .child(icon(Icon::Loader).size(px(12.)).text_color(theme.accent))
                        .child("Decoding\u{2026}")
                }))
                .children(rows.into_iter().map(row))
                .when(has_notes, |d| {
                    d.child(
                        div()
                            .mt(px(SPACE_XS))
                            .pt(px(SPACE_XS))
                            .border_t_1()
                            .border_color(theme.border)
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .children(notes),
                    )
                }),
        )
    }

    fn channel_bar(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let alpha = self.info.as_ref().is_none_or(|i| i.has_alpha);
        let channels: Vec<Channel> = Channel::ALL
            .into_iter()
            .filter(|c| alpha || !matches!(c, Channel::Rgba | Channel::Alpha))
            .collect();
        let mut b = bar(theme, "pic-channels");
        for c in channels {
            let on = self.look.channel == c
                || (!alpha && c == Channel::Rgb && self.look.channel == Channel::Rgba);
            b = b.child(
                segment(("pic-ch", c as usize), c.label(), on, theme)
                    .tooltip(tooltip(c.tooltip()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let look = Look { channel: c, ..this.look };
                        this.set_look(look, cx);
                    })),
            );
        }
        b
    }

    fn hdr_bar(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let ev = self.look.exposure;
        let tone = self.look.tone;
        let next = ToneMap::ALL
            [(ToneMap::ALL.iter().position(|t| *t == tone).unwrap_or(0) + 1) % ToneMap::ALL.len()];
        bar(theme, "pic-hdr")
            .child(icon(Icon::Aperture).size(px(14.)).mx(px(4.)).text_color(theme.text_muted))
            .child(
                icon_button("pic-ev-down", Icon::ChevronLeft, false, theme)
                    .tooltip(tooltip("Darker (\u{2212}\u{00bd} stop)"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let look =
                            Look { exposure: (this.look.exposure - 0.5).max(-16.0), ..this.look };
                        this.set_look(look, cx);
                    })),
            )
            .child(
                div()
                    .id("pic-ev")
                    .cursor_pointer()
                    .child(value(format!("{ev:+.1} EV"), theme))
                    .tooltip(tooltip("Exposure (click to reset)"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let look = Look { exposure: 0.0, ..this.look };
                        this.set_look(look, cx);
                    })),
            )
            .child(
                icon_button("pic-ev-up", Icon::ChevronRight, false, theme)
                    .tooltip(tooltip("Brighter (+\u{00bd} stop)"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let look =
                            Look { exposure: (this.look.exposure + 0.5).min(16.0), ..this.look };
                        this.set_look(look, cx);
                    })),
            )
            .child(divider(theme))
            .child(
                pill("pic-tone", theme)
                    .child(icon(Icon::ToneCurve).size(px(13.)).text_color(theme.text_muted))
                    .child(tone.label())
                    .tooltip(tooltip(format!(
                        "Tone mapping: how light above white is shown (click for {})",
                        next.label()
                    )))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let look = Look { tone: next, ..this.look };
                        this.set_look(look, cx);
                    })),
            )
    }

    /// Mip, array layer and cube face pickers.
    fn texture_bar(
        &self,
        info: &Info,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        if info.mips <= 1 && info.layers <= 1 && info.faces != 6 {
            return None;
        }
        let sel = self.sel;
        let mut b = bar(theme, "pic-texture");
        let stepper = |b: gpui::Stateful<gpui::Div>,
                       id: &'static str,
                       glyph: Icon,
                       tip: &'static str,
                       text: String,
                       at: u32,
                       count: u32,
                       set: fn(&mut Selection, u32),
                       cx: &mut Context<Self>| {
            b.child(icon(glyph).size(px(14.)).mx(px(4.)).text_color(theme.text_muted))
                .child(
                    icon_button((id, 0usize), Icon::ChevronLeft, false, theme)
                        .tooltip(tooltip(format!("Previous {tip}")))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let mut s = this.sel;
                            set(&mut s, at.saturating_sub(1));
                            this.choose(s, cx);
                        })),
                )
                .child(div().id((id, 1usize)).child(value(text, theme)).tooltip(tooltip(tip)))
                .child(
                    icon_button((id, 2usize), Icon::ChevronRight, false, theme)
                        .tooltip(tooltip(format!("Next {tip}")))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let mut s = this.sel;
                            set(&mut s, (at + 1).min(count - 1));
                            this.choose(s, cx);
                        })),
                )
        };
        let mut groups = 0;
        if info.mips > 1 {
            let (w, h) = ((info.width >> sel.mip).max(1), (info.height >> sel.mip).max(1));
            b = stepper(
                b,
                "pic-mip",
                Icon::Mips,
                "mip level",
                format!("Mip {} \u{00b7} {w}\u{00d7}{h}", sel.mip),
                sel.mip,
                info.mips,
                |s, v| s.mip = v,
                cx,
            );
            groups += 1;
        }
        if info.layers > 1 {
            if groups > 0 {
                b = b.child(divider(theme));
            }
            b = stepper(
                b,
                "pic-layer",
                Icon::Layers,
                "array layer",
                format!("Layer {} / {}", sel.layer + 1, info.layers),
                sel.layer,
                info.layers,
                |s, v| s.layer = v,
                cx,
            );
            groups += 1;
        }
        if info.faces == 6 {
            if groups > 0 {
                b = b.child(divider(theme));
            }
            b = b.child(icon(Icon::Cube).size(px(14.)).mx(px(4.)).text_color(theme.text_muted));
            for (i, name) in CUBE_FACES.iter().enumerate() {
                let face = i as u32;
                b = b.child(
                    segment(("pic-face", i), name, sel.face == face, theme)
                        .tooltip(tooltip(format!("Cube face {name}")))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let s = Selection { face, ..this.sel };
                            this.choose(s, cx);
                        })),
                );
            }
        }
        Some(b)
    }

    fn parts_bar(
        &self,
        info: &Info,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        if info.parts.len() < 2 {
            return None;
        }
        let name = info.parts.get(self.sel.part as usize).cloned().unwrap_or_default();
        let open = self.menu == Some(Menu::Parts);
        let label = info.part_label.clone();
        Some(
            bar(theme, "pic-parts").child(
                pill("pic-part", theme)
                    .max_w(px(260.))
                    .child(icon(Icon::Layers).size(px(13.)).text_color(theme.text_muted))
                    .child(div().min_w_0().ellipsis().child(name))
                    .child(
                        icon(if open { Icon::ChevronUp } else { Icon::ChevronDown })
                            .size(px(12.))
                            .text_color(theme.text_muted),
                    )
                    .tooltip(tooltip(format!("{label} ({} in the file)", info.parts.len())))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.menu =
                            if this.menu == Some(Menu::Parts) { None } else { Some(Menu::Parts) };
                        cx.notify();
                    })),
            ),
        )
    }

    fn parts_menu(
        &self,
        info: &Info,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        if self.menu != Some(Menu::Parts) {
            return None;
        }
        let hover = theme.bg_hover;
        let rows = info.parts.iter().enumerate().map(|(i, name)| {
            let on = self.sel.part as usize == i;
            div()
                .id(("pic-part-row", i))
                .flex()
                .items_center()
                .gap(px(SPACE_XS))
                .h(px(26.))
                .px(px(SPACE_SM))
                .rounded(px(5.))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .when(on, |d| d.bg(theme.bg_active))
                .child(icon(Icon::Check).size(px(12.)).text_color(if on {
                    theme.accent
                } else {
                    gpui::transparent_black().into()
                }))
                .child(div().min_w_0().ellipsis().child(name.clone()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let s = Selection { part: i as u32, ..this.sel };
                    this.menu = None;
                    this.choose(s, cx);
                    cx.notify();
                }))
        });
        Some(
            own_presses(card(theme).id("pic-parts-menu"))
                .flex()
                .flex_col()
                .p(px(3.))
                .min_w(px(200.))
                .max_w(px(320.))
                .max_h(px(260.))
                .overflow_y_scroll()
                .text_size(px(TEXT_META))
                .text_color(theme.text)
                .children(rows),
        )
    }

    fn playback_bar(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let n = self.frame_count();
        if n < 2 {
            return None;
        }
        Some(
            bar(theme, "pic-playback")
                .child(
                    icon_button("pic-step-back", Icon::FrameBack, false, theme)
                        .tooltip(tooltip("Previous frame (\u{2190})"))
                        .on_click(cx.listener(|this, _, _, cx| this.step(-1, cx))),
                )
                .child(
                    icon_button(
                        "pic-play",
                        if self.playing { Icon::Pause } else { Icon::Play },
                        self.playing,
                        theme,
                    )
                    .tooltip(tooltip(if self.playing { "Pause (Space)" } else { "Play (Space)" }))
                    .on_click(cx.listener(|this, _, _, cx| this.play(!this.playing, cx))),
                )
                .child(
                    icon_button("pic-step", Icon::FrameForward, false, theme)
                        .tooltip(tooltip("Next frame (\u{2192})"))
                        .on_click(cx.listener(|this, _, _, cx| this.step(1, cx))),
                )
                .child(divider(theme))
                .child(caption("Frame", theme))
                .child(value(format!("{} / {n}", self.frame + 1), theme)),
        )
    }
}

impl Render for ImageView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        for old in self.stale.drain(..) {
            cx.drop_image(old, Some(window));
        }
        let area = self.area.clone();
        let shown = self.shown.clone();
        let frame = self.frame;
        let checker = self.checker && self.info.as_ref().is_none_or(|i| i.has_alpha);
        let colours = (theme.bg_raised, theme.bg_hover);
        let geometry = self.area.get().map(|(b, sf)| self.picture_rect(b, sf));
        let s = self.scale();
        let detail = self.detail.as_ref().and_then(|d| Some((d.rect, d.image.clone()?)));
        let refit = self.zoom.is_none();
        let stage = div()
            .id("image-view-stage")
            .track_focus(&self.focus)
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .bg(theme.bg)
            .cursor(if self.drag.is_some() {
                gpui::CursorStyle::ClosedHand
            } else {
                gpui::CursorStyle::OpenHand
            })
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| this.key(e, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, w, cx| this.mouse_down(e, w, cx)),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| this.mouse_move(e, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| {
                    this.drag = None;
                    cx.notify();
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, _| this.drag = None),
            )
            .on_scroll_wheel(cx.listener(|this, e: &ScrollWheelEvent, _, cx| this.wheel(e, cx)))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let scale = window.scale_factor();
                        let before = area.get();
                        area.set(Some((bounds, scale)));
                        // The first layout, or a resize while fitted: draw
                        // again with the new geometry.
                        let moved =
                            before.is_none_or(|(b, sf)| b.size != bounds.size || sf != scale);
                        if moved && (before.is_none() || refit) {
                            // `refresh` does nothing while drawing: ask on the next frame.
                            window.on_next_frame(|window, _| window.refresh());
                        }
                        let (Some(picture), Some((x, y, w, h))) = (shown, geometry) else { return };
                        let at = Bounds::new(gpui::point(px(x), px(y)), gpui::size(px(w), px(h)));
                        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                            if checker {
                                paint_checker(window, bounds, at, colours);
                            }
                            let _ =
                                window.paint_image(at, Corners::default(), picture, frame, false);
                            if let Some(((rx, ry, rw, rh), image)) = detail {
                                let d = Bounds::new(
                                    gpui::point(px(x + rx as f32 * s), px(y + ry as f32 * s)),
                                    gpui::size(px(rw as f32 * s), px(rh as f32 * s)),
                                );
                                let _ = window.paint_image(d, Corners::default(), image, 0, false);
                            }
                        });
                    },
                )
                .size_full(),
            );
        let message = match &self.load {
            Load::Loading => Some((
                Icon::Loader,
                "Opening the picture\u{2026}".to_string(),
                String::new(),
                false,
            )),
            Load::Failed(p) => {
                let (glyph, title, text) = problem_text(p);
                Some((glyph, title, text, true))
            }
            Load::Ready if self.shown.is_none() => Some((
                Icon::Loader,
                "Preparing the picture\u{2026}".to_string(),
                String::new(),
                false,
            )),
            Load::Ready => None,
        };
        let failed = matches!(self.load, Load::Failed(_));
        let stage = stage.children(message.map(|(glyph, title, text, error)| {
            div()
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(SPACE_SM))
                .px(px(SPACE_SM * 4.0))
                .child(
                    div()
                        .size(px(40.))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(if error { theme.danger_soft } else { theme.bg_raised })
                        .child(icon(glyph).size(px(20.)).text_color(if error {
                            theme.danger
                        } else {
                            theme.text_faint
                        })),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child(title),
                )
                .when(!text.is_empty(), |d| {
                    d.child(
                        div()
                            .max_w(px(420.))
                            .text_center()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_muted)
                            .child(text),
                    )
                })
        }));
        let ready = matches!(self.load, Load::Ready) && self.info.is_some();
        let gap = px(SPACE_SM);
        let width = self.area.get().map_or(f32::MAX, |(b, _)| f32::from(b.size.width));
        let top = ready.then(|| {
            let info = (self.info_card && width >= INFO_MIN_VIEW)
                .then(|| self.info_panel(&theme))
                .flatten();
            div()
                .absolute()
                .top(gap)
                .left(gap)
                .right(gap)
                .flex()
                .gap(gap)
                .items_start()
                .children(info)
                .child(div().flex_1())
                .child(self.toolbar(&theme, cx))
        });
        let bottom = if ready && !failed {
            let info = self.info.clone().unwrap_or_default();
            let menu = self.parts_menu(&info, &theme, cx).map(|m| m.into_any_element());
            let mut cards: Vec<gpui::AnyElement> = Vec::new();
            if let Some(p) = self.playback_bar(&theme, cx) {
                cards.push(p.into_any_element());
            }
            if let Some(p) = self.parts_bar(&info, &theme, cx) {
                cards.push(p.into_any_element());
            }
            if let Some(t) = self.texture_bar(&info, &theme, cx) {
                cards.push(t.into_any_element());
            }
            if info.hdr {
                cards.push(self.hdr_bar(&theme, cx).into_any_element());
            }
            cards.push(self.channel_bar(&theme, cx).into_any_element());
            Some(
                div()
                    .absolute()
                    .bottom(gap)
                    .left(gap)
                    .right(gap)
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(SPACE_XS))
                    .children(menu)
                    .child(
                        div().flex().flex_wrap().justify_center().gap(px(SPACE_XS)).children(cards),
                    ),
            )
        } else {
            None
        };
        div().size_full().flex().flex_col().child(stage.children(top).children(bottom))
    }
}

/// Checkerboard squares under the visible part of `picture`.
fn paint_checker(
    window: &mut Window,
    view: Bounds<Pixels>,
    picture: Bounds<Pixels>,
    (light, dark): (gpui::Rgba, gpui::Rgba),
) {
    let Some(visible) = intersect(view, picture) else { return };
    window.paint_quad(gpui::fill(visible, light));
    let (vx, vy) = (f32::from(visible.origin.x), f32::from(visible.origin.y));
    let (vw, vh) = (f32::from(visible.size.width), f32::from(visible.size.height));
    // Bigger cells when a huge area would need too many squares.
    let mut cell = CHECKER;
    while (vw / cell) * (vh / cell) > 12_000.0 {
        cell *= 2.0;
    }
    let (px0, py0) = (f32::from(picture.origin.x), f32::from(picture.origin.y));
    let first_col = ((vx - px0) / cell).floor() as i64;
    let first_row = ((vy - py0) / cell).floor() as i64;
    let cols = (vw / cell).ceil() as i64 + 2;
    let rows = (vh / cell).ceil() as i64 + 2;
    for r in first_row..first_row + rows {
        for c in first_col..first_col + cols {
            if (r + c).rem_euclid(2) == 0 {
                continue;
            }
            let x = px0 + c as f32 * cell;
            let y = py0 + r as f32 * cell;
            let sq = Bounds::new(gpui::point(px(x), px(y)), gpui::size(px(cell), px(cell)));
            if let Some(sq) = intersect(sq, visible) {
                window.paint_quad(gpui::fill(sq, dark));
            }
        }
    }
}

fn intersect(a: Bounds<Pixels>, b: Bounds<Pixels>) -> Option<Bounds<Pixels>> {
    let x0 = a.origin.x.max(b.origin.x);
    let y0 = a.origin.y.max(b.origin.y);
    let x1 = (a.origin.x + a.size.width).min(b.origin.x + b.size.width);
    let y1 = (a.origin.y + a.size.height).min(b.origin.y + b.size.height);
    (x1 > x0 && y1 > y0).then(|| Bounds::new(gpui::point(x0, y0), gpui::size(x1 - x0, y1 - y0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_share_a_budget_and_zoom_reads_well() {
        let info = Info { width: 1000, height: 500, frames: 100, ..Default::default() };
        let side = frame_side(&info);
        let short = side / 2;
        assert!(u64::from(side) * u64::from(short) * 100 <= FRAME_BUDGET * 11 / 10);
        assert_eq!(zoom_text(1.0), "100%");
        assert_eq!(zoom_text(0.05), "5.0%");
    }

    #[test]
    fn crisp_enlargement_repeats_pixels() {
        let s = Surface::rgba8(1, 1, vec![10, 20, 30, 255]);
        let img = bgra(&s, &Look { tone: ToneMap::Clamp, ..Look::default() }, 2);
        assert_eq!(img.dimensions(), (2, 2));
        assert_eq!(&img.as_raw()[12..16], &[30, 20, 10, 255]);
    }
}
