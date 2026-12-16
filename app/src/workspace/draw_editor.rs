//! The Draw editor (engine plan §11.2, G3.21): a `*.draw.txt` picture in the
//! Files pane and the side view. Pencil, shapes and pouring on pixel
//! pictures; lines and shapes on vector ones; layers, frames with onion skin
//! and playback, the picture's colours, and a view of the tile beside its
//! own copies.
//!
//! Every stroke is one command of the list an agent writes with `draw_run`,
//! saved at once with the `.png` the game loads: both work on the same
//! picture, and undo goes back through both. Pictures are made on a
//! background thread and only when something changed.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bhippi_draw::args::{hex, hex_of};
use bhippi_draw::doc::steps;
use bhippi_draw::pic::{Blend, over};
use bhippi_draw::{DrawDoc, Pic};
use bhippi_game::draw_tools;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{Ellipsis as _, tooltip};
use bhippi_ui::theme::{RADIUS_SM, SPACE_SM, SPACE_XS, TEXT_META, Theme, active_theme};
use bhippi_ui::{TextInput, TextInputEvent};
use gpui::{
    Bounds, Context, Corners, Entity, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, RenderImage, ScrollWheelEvent, Window,
    canvas, div, img, point, prelude::*, px, size,
};

use super::model_view::{card, divider, icon_button, own_presses};

/// How often the file is looked at for a change made elsewhere.
const WATCH: Duration = Duration::from_millis(1500);
/// Screen pixels per picture pixel that the wheel steps through.
const ZOOMS: [f32; 17] = [
    0.125, 0.25, 0.5, 1.0, 2.0, 3.0, 4.0, 6.0, 8.0, 10.0, 12.0, 16.0, 20.0, 24.0, 32.0, 48.0, 64.0,
];
/// Longest side of the picture drawn on the stage, in screen pixels.
const STAGE_MAX: f32 = 3072.0;
/// From this zoom on the grid can show.
const GRID_FROM: f32 = 6.0;
const THUMB: u32 = 88;
const THUMB_PX: f32 = 44.;
/// Most frames with a small picture.
const THUMBS: usize = 64;
const SIDE: f32 = 196.;
/// Narrower panes leave the colours and layers, then the frames, out.
const SIDE_MIN_W: f32 = 430.;
/// The toolbar's buttons in one row, with the room round them.
const TOOLBAR_W: f32 = 340.;
const FRAMES_MIN_W: f32 = 300.;
/// Colours offered while a picture has no palette.
const STARTER: [&str; 16] = [
    "#15121f", "#f7f5ee", "#7c7a85", "#c9c6c0", "#a8323e", "#e0604c", "#f0a860", "#f7e08a",
    "#2f5d3a", "#5fa052", "#b5d66a", "#24405c", "#3f7fc0", "#8fd0ea", "#5a3470", "#c070b0",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tool {
    Pencil,
    Eraser,
    Line,
    Rect,
    Ellipse,
    Pour,
    Pick,
    Hand,
}

impl Tool {
    const ALL: [(Tool, Icon, &'static str, &'static str); 8] = [
        (Tool::Pencil, Icon::Pencil, "b", "Pencil (B)"),
        (Tool::Eraser, Icon::Eraser, "e", "Eraser (E)"),
        (Tool::Line, Icon::Line, "l", "Line (L)"),
        (Tool::Rect, Icon::Square, "r", "Box (R). Alt draws only its outline"),
        (Tool::Ellipse, Icon::Circle, "o", "Ellipse (O). Alt draws only its outline"),
        (Tool::Pour, Icon::Bucket, "g", "Pour a colour (G)"),
        (Tool::Pick, Icon::Pipette, "i", "Take a colour from the picture (I)"),
        (Tool::Hand, Icon::Move, "h", "Move what is on the layer (H)"),
    ];

    /// Shapes have no single pixels to rub out or pour over.
    fn on_vector(self) -> bool {
        !matches!(self, Tool::Eraser | Tool::Pour)
    }
}

enum Drag {
    Pan(Point<Pixels>),
    /// Picture coordinates of every place the pointer was.
    Stroke {
        points: Vec<[f32; 2]>,
        outline: bool,
    },
}

/// What the stage shows; equal means nothing is to be made again.
#[derive(Debug, Clone, PartialEq)]
struct Look {
    frame: usize,
    zoom: f32,
    onion: bool,
    tiled: bool,
    grid: bool,
}

struct Made {
    stage: Arc<RenderImage>,
    /// Its size in screen pixels.
    size: (u32, u32),
    thumbs: Option<Vec<Arc<RenderImage>>>,
}

/// Where the stage lies and the window's scale, once it was laid out.
type Placed = Option<(Bounds<Pixels>, f32)>;

pub struct DrawEditor {
    path: PathBuf,
    root: PathBuf,
    doc: Option<DrawDoc>,
    problem: Option<String>,
    seen: Option<SystemTime>,
    redo: Vec<String>,
    /// The layer by name, so it survives moves.
    layer: String,
    look: Look,
    tool: Tool,
    color: [u8; 4],
    width: u32,
    pan: [f32; 2],
    fit: bool,
    fitted_to: Option<(gpui::Size<Pixels>, f32)>,
    drag: Option<Drag>,
    /// The command the stroke being drawn will be.
    pending: Option<String>,
    made: Option<Made>,
    stale: Vec<Arc<RenderImage>>,
    busy: bool,
    again: bool,
    /// The small frame pictures are out of date.
    thumbs_old: bool,
    saving: bool,
    save_again: bool,
    playing: bool,
    play_run: u64,
    hex_field: Option<Entity<TextInput>>,
    stage: Rc<Cell<Placed>>,
    hover: Option<[i32; 2]>,
    focus: FocusHandle,
}

fn stamp(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn render_image(p: &Pic) -> Arc<RenderImage> {
    let mut buf = Vec::with_capacity(p.px.len() * 4);
    for c in &p.px {
        buf.extend([c[2], c[1], c[0], c[3]]);
    }
    let img = image::RgbaImage::from_raw(p.w as u32, p.h as u32, buf).unwrap_or_default();
    Arc::new(RenderImage::new(vec![image::Frame::new(img)]))
}

/// Laid on a checkerboard of 8 screen pixels.
fn on_checks(p: &mut Pic, dark: bool) {
    let (a, b) = if dark { (44, 54) } else { (214, 228) };
    let w = p.w;
    for (i, c) in p.px.iter_mut().enumerate() {
        let v = if (i % w / 8 + i / w / 8).is_multiple_of(2) { a } else { b };
        *c = over([v, v, v, 255], *c, 1.0, Blend::Normal);
    }
}

/// One frame at the stage's zoom.
fn at_zoom(doc: &DrawDoc, frame: usize, zoom: f32) -> Pic {
    if doc.is_vector() {
        return doc.frame(frame, zoom);
    }
    let one = doc.frame(frame, 1.0);
    let part = |v: usize| ((v as f32 * zoom).round() as usize).max(1);
    one.scaled(part(one.w), part(one.h))
}

/// What is on the stage: the frame, the one before it faintly under it, its
/// copies round it, and the grid.
fn stage_picture(doc: &DrawDoc, look: &Look, dark: bool) -> Pic {
    let mut top = at_zoom(doc, look.frame, look.zoom);
    if look.onion && look.frame > 0 {
        let mut under = Pic::new(top.w, top.h);
        under.lay(&at_zoom(doc, look.frame - 1, look.zoom), [0, 0], 0.35, Blend::Normal);
        under.lay(&top, [0, 0], 1.0, Blend::Normal);
        top = under;
    }
    if look.tiled {
        let one = top;
        top = Pic::new(one.w * 3, one.h * 3);
        for y in 0..3 {
            for x in 0..3 {
                top.lay(&one, [(x * one.w) as i32, (y * one.h) as i32], 1.0, Blend::Normal);
            }
        }
    }
    on_checks(&mut top, dark);
    if look.grid && look.zoom >= GRID_FROM && !look.tiled {
        let [w, h] = doc.size();
        let strong = doc.tile().unwrap_or(8);
        let line = |n: usize| if n.is_multiple_of(strong) { 0.5 } else { 0.18 };
        let ink = if dark { [255, 255, 255, 255] } else { [0, 0, 0, 255] };
        let mut mark = |x: usize, y: usize, o: f32| {
            if x < top.w && y < top.h {
                let c = &mut top.px[y * top.w + x];
                *c = over(*c, ink, o * 0.6, Blend::Normal);
            }
        };
        let (pw, ph) = ((w as f32 * look.zoom) as usize, (h as f32 * look.zoom) as usize);
        for n in 1..w {
            let x = (n as f32 * look.zoom) as usize;
            (0..ph).for_each(|y| mark(x, y, line(n)));
        }
        for n in 1..h {
            let y = (n as f32 * look.zoom) as usize;
            (0..pw).for_each(|x| mark(x, y, line(n)));
        }
    }
    top
}

fn thumb(doc: &DrawDoc, frame: usize, dark: bool) -> Arc<RenderImage> {
    let [w, h] = doc.size();
    let zoom = THUMB as f32 / w.max(h) as f32;
    let small = at_zoom(doc, frame, zoom);
    let mut out = Pic::new(THUMB as usize, THUMB as usize);
    let at = [(THUMB as i32 - small.w as i32) / 2, (THUMB as i32 - small.h as i32) / 2];
    out.lay(&small, at, 1.0, Blend::Normal);
    on_checks(&mut out, dark);
    render_image(&out)
}

/// A number as a command wants it: short.
fn n(v: f32) -> String {
    let r = (v * 100.0).round() / 100.0;
    format!("{r}")
}

fn points_text(points: &[[f32; 2]]) -> String {
    points.iter().map(|p| format!("{}, {}", n(p[0]), n(p[1]))).collect::<Vec<_>>().join(", ")
}

/// The command a stroke makes, or `None` when it makes nothing.
fn stroke_command(
    tool: Tool,
    vector: bool,
    points: &[[f32; 2]],
    outline: bool,
    color: [u8; 4],
    width: u32,
) -> Option<String> {
    let (first, last) = (*points.first()?, *points.last()?);
    let c = hex_of(color);
    let cell = |p: [f32; 2]| p.map(f32::floor);
    // Corners of a dragged box: whole pixels, both ends inside.
    let corners = || {
        let (a, b) = if vector { (first, last) } else { (cell(first), cell(last)) };
        let more = if vector { 0.0 } else { 1.0 };
        let lo = [a[0].min(b[0]), a[1].min(b[1])];
        let hi = [a[0].max(b[0]) + more, a[1].max(b[1]) + more];
        (lo, [hi[0] - lo[0], hi[1] - lo[1]])
    };
    let look = if outline || color[3] == 0 {
        format!("stroke={c} width={width}")
    } else {
        format!("color={c}")
    };
    Some(match tool {
        Tool::Pencil | Tool::Eraser => {
            let mut line: Vec<[f32; 2]> = Vec::new();
            for p in points {
                let p = if vector { *p } else { cell(*p) };
                // Places on the way between two others say nothing new.
                if let [.., a, b] = line[..]
                    && (b[0] - a[0]) * (p[1] - b[1]) == (b[1] - a[1]) * (p[0] - b[0])
                    && (b[0] - a[0]) * (p[0] - b[0]) >= 0.0
                    && (b[1] - a[1]) * (p[1] - b[1]) >= 0.0
                {
                    line.pop();
                }
                if line.last() != Some(&p) {
                    line.push(p);
                }
            }
            if let [one] = line[..] {
                if !vector && width == 1 {
                    let c = if tool == Tool::Eraser { "none".into() } else { c };
                    return Some(format!("dots points=[{}] color={c}", points_text(&line)));
                }
                // A dot is a line to the same place.
                line.push(if vector { [one[0] + 0.01, one[1]] } else { one });
            }
            let c = if tool == Tool::Eraser { "none".into() } else { c };
            format!("line points=[{}] color={c} width={width}", points_text(&line))
        }
        Tool::Line => {
            let ends = if vector { [first, last] } else { [cell(first), cell(last)] };
            format!("line points=[{}] color={c} width={width}", points_text(&ends))
        }
        Tool::Rect => {
            let (at, s) = corners();
            if s[0] <= 0.0 || s[1] <= 0.0 {
                return None;
            }
            format!("rect at=[{}, {}] size=[{}, {}] {look}", n(at[0]), n(at[1]), n(s[0]), n(s[1]))
        }
        Tool::Ellipse => {
            let (at, s) = corners();
            if s[0] <= 0.0 || s[1] <= 0.0 {
                return None;
            }
            let r = [s[0] / 2.0, s[1] / 2.0];
            format!(
                "ellipse center=[{}, {}] radius=[{}, {}] {look}",
                n(at[0] + r[0]),
                n(at[1] + r[1]),
                n(r[0]),
                n(r[1])
            )
        }
        Tool::Pour => {
            let at = cell(last);
            format!("fill at=[{}, {}] color={c}", n(at[0]), n(at[1]))
        }
        Tool::Hand => {
            let by = [last[0] - first[0], last[1] - first[1]];
            let by = if vector { by } else { by.map(f32::round) };
            if by == [0.0, 0.0] {
                return None;
            }
            format!("move by=[{}, {}]", n(by[0]), n(by[1]))
        }
        Tool::Pick => return None,
    })
}

impl DrawEditor {
    /// `root` is the project the picture's other files are named from.
    pub fn new(path: PathBuf, root: PathBuf, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            path,
            root,
            doc: None,
            problem: None,
            seen: None,
            redo: Vec::new(),
            layer: String::new(),
            look: Look { frame: 0, zoom: 1.0, onion: false, tiled: false, grid: true },
            tool: Tool::Pencil,
            color: hex(STARTER[4]).unwrap_or([255; 4]),
            width: 1,
            pan: [0.; 2],
            fit: true,
            fitted_to: None,
            drag: None,
            pending: None,
            made: None,
            stale: Vec::new(),
            busy: false,
            again: false,
            thumbs_old: true,
            saving: false,
            save_again: false,
            playing: false,
            play_run: 0,
            hex_field: None,
            stage: Rc::new(Cell::new(None)),
            hover: None,
            focus: cx.focus_handle(),
        };
        this.read(cx);
        // Changes made elsewhere (an agent's draw_run): look at the file's
        // time now and then, off the UI thread.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(WATCH).await;
                let Ok(path) = this.update(cx, |this, _| this.path.clone()) else { break };
                let now = cx.background_spawn(async move { stamp(&path) }).await;
                let read = this.update(cx, |this, cx| {
                    let own = this.saving || this.drag.is_some();
                    if !own && now.is_some() && now != this.seen {
                        this.read(cx);
                    }
                });
                if read.is_err() {
                    break;
                }
            }
        })
        .detach();
        this
    }

    /// Reads the list and runs it, off the UI thread: it may draw 3D models.
    fn read(&mut self, cx: &mut Context<Self>) {
        self.seen = stamp(&self.path);
        let (path, root) = (self.path.clone(), self.root.clone());
        let have = self.doc.as_ref().map(DrawDoc::to_text);
        let task = cx.background_spawn(async move {
            let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
            if have.is_some_and(|h| steps(&h).eq(steps(&text))) {
                return Ok(None);
            }
            if steps(&text).next().is_none() {
                return Err("The list is empty. Its first line is canvas size=[32, 32].".into());
            }
            DrawDoc::from_text(&text, Some(draw_tools::loader(root)))
                .map(Some)
                .map_err(|e| format!("{} ({}). {}", e.message, e.location, e.fix))
        });
        cx.spawn(async move |this, cx| {
            let read: Result<Option<DrawDoc>, String> = task.await;
            this.update(cx, |this, cx| {
                match read {
                    Ok(None) => this.problem = None,
                    Ok(Some(doc)) => {
                        if this.doc.is_none() {
                            this.start_with(&doc, cx);
                        }
                        this.problem = None;
                        this.redo.clear();
                        this.doc = Some(doc);
                        this.changed(cx);
                    }
                    Err(e) => this.problem = Some(e),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The first look at a picture: its own colours, and a pencil it knows.
    fn start_with(&mut self, doc: &DrawDoc, cx: &mut Context<Self>) {
        if let Some(c) = doc.palette().get(doc.palette().len() / 2) {
            self.set_color(*c, cx);
        }
        if doc.is_vector() {
            self.width = 2;
            self.look.grid = false;
        }
        self.look.onion = doc.frames() > 1;
    }

    fn vector(&self) -> bool {
        self.doc.as_ref().is_some_and(DrawDoc::is_vector)
    }

    /// The chosen layer and frame again exist, and all is drawn anew.
    fn changed(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = &self.doc else { return };
        if !doc.layers().iter().any(|l| l.name == self.layer) {
            self.layer = doc.layers().get(doc.place().0).map_or(String::new(), |l| l.name.clone());
        }
        self.look.frame = self.look.frame.min(doc.frames() - 1);
        self.thumbs_old = true;
        self.refresh(cx);
    }

    // ----- editing -----

    /// Runs a command, saves, and draws. `here` adds the layer and frame.
    fn run(&mut self, line: &str, here: bool, cx: &mut Context<Self>) {
        let line = if here { self.placed(line) } else { line.to_string() };
        let Some(doc) = &mut self.doc else { return };
        match doc.run(&line) {
            Ok(()) => {
                self.problem = None;
                self.redo.clear();
                self.save(cx);
                self.changed(cx);
            }
            Err(e) => {
                self.problem = Some(match e.fix.contains("engine_docs") {
                    // That hint is for agents.
                    true => e.message,
                    false => format!("{} {}", e.message, e.fix),
                })
            }
        }
        cx.notify();
    }

    fn placed(&self, line: &str) -> String {
        format!("{line} layer={} frame={}", self.layer, self.look.frame)
    }

    fn step(&mut self, back: bool, cx: &mut Context<Self>) {
        let Some(doc) = &mut self.doc else { return };
        if back {
            // The canvas itself stays.
            if doc.steps() < 2 {
                return;
            }
            self.redo.extend(doc.undo());
        } else {
            let Some(line) = self.redo.pop() else { return };
            // It ran on this same state before.
            let _ = doc.run(&line);
        }
        self.problem = None;
        self.save(cx);
        self.changed(cx);
        cx.notify();
    }

    /// Writes the list and the pictures; strokes drawn meanwhile are written
    /// right after.
    fn save(&mut self, cx: &mut Context<Self>) {
        if self.saving {
            self.save_again = true;
            return;
        }
        let Some(doc) = self.doc.clone() else { return };
        self.saving = true;
        let path = self.path.clone();
        let shown =
            path.strip_prefix(&self.root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
        let task = cx.background_spawn(async move {
            let done = draw_tools::save(&doc, &path, &shown);
            (done, stamp(&path))
        });
        cx.spawn(async move |this, cx| {
            let (done, now) = task.await;
            this.update(cx, |this, cx| {
                this.saving = false;
                this.seen = now;
                if let Err(e) = done {
                    this.problem = Some(format!("Not saved: {}", e.message));
                    cx.notify();
                }
                if std::mem::take(&mut this.save_again) {
                    this.save(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    // ----- pictures -----

    /// Makes the stage's picture again, in the background; changes that come
    /// meanwhile are made together once it is done.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            self.again = true;
            return;
        }
        let Some(mut doc) = self.doc.clone() else { return };
        self.busy = true;
        let (look, pending) = (self.look.clone(), self.pending.clone());
        let thumbs = std::mem::take(&mut self.thumbs_old);
        let dark = true;
        let task = cx.background_spawn(async move {
            if let Some(line) = pending {
                // A stroke that cannot be is shown as nothing.
                let _ = doc.run(&line);
            }
            let pic = stage_picture(&doc, &look, dark);
            Made {
                size: (pic.w as u32, pic.h as u32),
                stage: render_image(&pic),
                thumbs: thumbs
                    .then(|| (0..doc.frames().min(THUMBS)).map(|f| thumb(&doc, f, dark)).collect()),
            }
        });
        cx.spawn(async move |this, cx| {
            let mut made = task.await;
            this.update(cx, |this, cx| {
                this.busy = false;
                if let Some(old) = this.made.take() {
                    this.stale.push(old.stage);
                    match made.thumbs {
                        Some(_) => this.stale.extend(old.thumbs.into_iter().flatten()),
                        None => made.thumbs = old.thumbs,
                    }
                }
                this.made = Some(made);
                if std::mem::take(&mut this.again) {
                    this.refresh(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The largest zoom that shows all of the picture.
    fn fit_now(&mut self, cx: &mut Context<Self>) {
        let (Some((b, scale)), Some(doc)) = (self.stage.get(), &self.doc) else { return };
        self.fitted_to = Some((b.size, scale));
        let [w, h] = doc.size().map(|v| v as f32 * if self.look.tiled { 3. } else { 1. });
        let wide = f32::from(b.size.width);
        // Between the tools and the side cards, above the frames.
        let (left, right) = (52., if wide >= SIDE_MIN_W { SIDE + 20. } else { 8. });
        let (top, bottom) = (52., if wide >= FRAMES_MIN_W { 84. } else { 8. });
        let room = [
            (wide - left - right).max(40.) * scale,
            (f32::from(b.size.height) - top - bottom).max(40.) * scale,
        ];
        let best = (room[0] / w).min(room[1] / h).min(STAGE_MAX / w.max(h));
        self.look.zoom = if doc.is_vector() || best < 1. {
            best.clamp(ZOOMS[0], 64.)
        } else {
            best.floor().min(64.)
        };
        self.pan = [(left - right) / 2., (top - bottom) / 2.];
        self.refresh(cx);
    }

    /// The picture's top left corner on screen, and screen points per pixel.
    fn placement(&self) -> Option<(Point<Pixels>, f32)> {
        let (b, scale) = self.stage.get()?;
        let [w, h] = self.doc.as_ref()?.size().map(|v| v as f32);
        let z = self.look.zoom / scale;
        // On a whole screen pixel, so the picture is sharp.
        let snap = |v: f32| (v * scale).round() / scale;
        let x = f32::from(b.center().x) + self.pan[0] - w * z / 2.;
        let y = f32::from(b.center().y) + self.pan[1] - h * z / 2.;
        Some((point(px(snap(x)), px(snap(y))), z))
    }

    fn on_picture(&self, at: Point<Pixels>) -> Option<[f32; 2]> {
        let (o, z) = self.placement()?;
        Some([f32::from(at.x - o.x) / z, f32::from(at.y - o.y) / z])
    }

    fn zoom_at(&mut self, closer: bool, at: Point<Pixels>, cx: &mut Context<Self>) {
        let (Some(p), Some((b, scale)), Some(doc)) =
            (self.on_picture(at), self.stage.get(), &self.doc)
        else {
            return;
        };
        let [w, h] = doc.size().map(|v| v as f32);
        let most = STAGE_MAX / w.max(h) / if self.look.tiled { 3. } else { 1. };
        let now = self.look.zoom;
        let next = if closer {
            ZOOMS.into_iter().find(|z| *z > now + 0.01)
        } else {
            ZOOMS.into_iter().rev().find(|z| *z < now - 0.01)
        };
        let Some(next) = next.filter(|z| *z <= most.max(1.)) else { return };
        self.look.zoom = next;
        let z = next / scale;
        self.pan = [
            f32::from(at.x - b.center().x) - p[0] * z + w * z / 2.,
            f32::from(at.y - b.center().y) - p[1] * z + h * z / 2.,
        ];
        self.fit = false;
        self.refresh(cx);
        cx.notify();
    }

    // ----- the pointer and keys -----

    fn pick(&mut self, p: [f32; 2], cx: &mut Context<Self>) {
        let Some(doc) = &self.doc else { return };
        let pic = doc.frame(self.look.frame, 1.0);
        if let Some(c) = pic.get(p[0].floor() as i32, p[1].floor() as i32).filter(|c| c[3] > 0) {
            self.set_color(c, cx);
        }
    }

    fn set_color(&mut self, c: [u8; 4], cx: &mut Context<Self>) {
        self.color = c;
        if let Some(f) = &self.hex_field {
            f.update(cx, |f, cx| f.set_text(hex_of(c), cx));
        }
        cx.notify();
    }

    fn down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus);
        if e.button != MouseButton::Left {
            self.drag = Some(Drag::Pan(e.position));
            return;
        }
        let Some(p) = self.on_picture(e.position) else { return };
        if self.tool == Tool::Pick || e.modifiers.secondary() {
            self.pick(p, cx);
            return;
        }
        self.playing = false;
        self.drag = Some(Drag::Stroke { points: vec![p], outline: e.modifiers.alt });
        self.stroke_moved(cx);
    }

    fn moved(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let p = self.on_picture(e.position);
        let cell = p.map(|p| p.map(|v| v.floor() as i32));
        if cell != self.hover {
            self.hover = cell;
            cx.notify();
        }
        match &mut self.drag {
            Some(Drag::Pan(last)) => {
                self.pan[0] += f32::from(e.position.x - last.x);
                self.pan[1] += f32::from(e.position.y - last.y);
                *last = e.position;
                self.fit = false;
                cx.notify();
            }
            Some(Drag::Stroke { points, .. }) => {
                let Some(p) = p else { return };
                if points.last() != Some(&p) {
                    points.push(p);
                    self.stroke_moved(cx);
                }
            }
            None => {}
        }
    }

    /// Shows the stroke as it would be now.
    fn stroke_moved(&mut self, cx: &mut Context<Self>) {
        let Some(Drag::Stroke { points, outline }) = &self.drag else { return };
        let line =
            stroke_command(self.tool, self.vector(), points, *outline, self.color, self.width)
                .map(|l| self.placed(&l));
        if line != self.pending {
            self.pending = line;
            self.refresh(cx);
        }
    }

    fn up(&mut self, _: &MouseUpEvent, cx: &mut Context<Self>) {
        let Some(Drag::Stroke { .. }) = self.drag.take() else { return };
        if let Some(line) = self.pending.take() {
            self.run(&line, false, cx);
        }
    }

    fn key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let frames = self.doc.as_ref().map_or(1, DrawDoc::frames);
        match (k.key.as_str(), k.modifiers.secondary()) {
            ("z", true) => self.step(!k.modifiers.shift, cx),
            ("y", true) => self.step(false, cx),
            ("f", false) => {
                self.fit = true;
                self.fit_now(cx);
            }
            ("[", false) => self.width = self.width.saturating_sub(1).max(1),
            ("]", false) => self.width = (self.width + 1).min(64),
            ("left", false) => self.go_to((self.look.frame + frames - 1) % frames, cx),
            ("right", false) => self.go_to((self.look.frame + 1) % frames, cx),
            ("space", false) => self.play(cx),
            ("escape", _) => {
                self.drag = None;
                if self.pending.take().is_some() {
                    self.refresh(cx);
                }
            }
            (key, false) => {
                let Some(t) = Tool::ALL.iter().find(|t| t.2 == key) else { return };
                if self.vector() && !t.0.on_vector() {
                    return;
                }
                self.tool = t.0;
            }
            _ => return,
        }
        cx.notify();
        cx.stop_propagation();
    }

    // ----- frames -----

    fn go_to(&mut self, frame: usize, cx: &mut Context<Self>) {
        if self.look.frame != frame {
            self.look.frame = frame;
            self.refresh(cx);
            cx.notify();
        }
    }

    /// Plays the clip the frame is in, or every frame.
    fn play(&mut self, cx: &mut Context<Self>) {
        self.playing = !self.playing;
        self.play_run += 1;
        cx.notify();
        let Some(doc) = self.doc.as_ref().filter(|_| self.playing) else { return };
        let frame = self.look.frame;
        let (from, to, fps) = doc
            .clips()
            .iter()
            .find(|c| (c.from..=c.to).contains(&frame))
            .map_or((0, doc.frames() - 1, 10.), |c| (c.from, c.to, c.fps));
        let run = self.play_run;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs_f32(1. / fps)).await;
                let go_on = this.update(cx, |this, cx| {
                    let frames = this.doc.as_ref().map_or(0, DrawDoc::frames);
                    if !this.playing || this.play_run != run || to >= frames {
                        return false;
                    }
                    let next = if this.look.frame >= to { from } else { this.look.frame + 1 };
                    this.go_to(next, cx);
                    true
                });
                if !go_on.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// The smoke run (`draw-*` keys).
    pub fn demo(&mut self, what: &str, cx: &mut Context<Self>) {
        match what {
            "tiles" => {
                self.look.tiled = true;
                self.fit = true;
                self.fitted_to = None;
            }
            "shape" => {
                self.tool = Tool::Ellipse;
                self.width = 2;
            }
            _ => {}
        }
        cx.notify();
    }

    // ----- cards -----

    fn toolbar(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let can_undo = self.doc.as_ref().is_some_and(|d| d.steps() > 1);
        let can_redo = !self.redo.is_empty();
        let faint = |b: gpui::Stateful<gpui::Div>, on: bool| b.when(!on, |b| b.opacity(0.4));
        let flip = |id: &'static str,
                    glyph,
                    on: bool,
                    tip: &'static str,
                    f: fn(&mut Look),
                    cx: &mut Context<Self>| {
            icon_button(id, glyph, on, theme).tooltip(tooltip(tip)).on_click(cx.listener(
                move |this, _, _, cx| {
                    f(&mut this.look);
                    if this.fit {
                        this.fit_now(cx);
                    }
                    this.refresh(cx);
                    cx.notify();
                },
            ))
        };
        let width = self.width;
        let sizer =
            |id: &'static str, glyph, tip: &'static str, up: bool, cx: &mut Context<Self>| {
                icon_button(id, glyph, false, theme).tooltip(tooltip(tip)).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.width = if up { (width + 1).min(64) } else { (width.max(2)) - 1 };
                        cx.notify();
                    },
                ))
            };
        own_presses(
            card(theme)
                .id("draw-toolbar")
                .flex()
                .flex_wrap()
                .min_w_0()
                .items_center()
                .p(px(3.))
                .gap(px(2.))
                .child(
                    faint(icon_button("draw-undo", Icon::Undo, false, theme), can_undo)
                        .tooltip(tooltip("Undo (Ctrl+Z)"))
                        .on_click(cx.listener(|this, _, _, cx| this.step(true, cx))),
                )
                .child(
                    faint(icon_button("draw-redo", Icon::Redo, false, theme), can_redo)
                        .tooltip(tooltip("Redo (Ctrl+Y)"))
                        .on_click(cx.listener(|this, _, _, cx| this.step(false, cx))),
                )
                .child(divider(theme))
                .child(sizer("draw-thinner", Icon::ChevronDown, "Thinner ([)", false, cx))
                .child(
                    div()
                        .min_w(px(28.))
                        .text_size(px(TEXT_META))
                        .text_color(theme.text)
                        .text_center()
                        .child(format!("{width} px")),
                )
                .child(sizer("draw-thicker", Icon::ChevronUp, "Thicker (])", true, cx))
                .child(divider(theme))
                .child(flip(
                    "draw-onion",
                    Icon::Onion,
                    self.look.onion,
                    "Show the frame before this one",
                    |l| l.onion = !l.onion,
                    cx,
                ))
                .child(flip(
                    "draw-tiled",
                    Icon::Tiles,
                    self.look.tiled,
                    "Show it beside its own copies (tiles)",
                    |l| l.tiled = !l.tiled,
                    cx,
                ))
                .when(!self.vector(), |d| {
                    d.child(flip(
                        "draw-grid",
                        Icon::Grid,
                        self.look.grid,
                        "Pixel grid",
                        |l| l.grid = !l.grid,
                        cx,
                    ))
                })
                .child(
                    icon_button("draw-fit", Icon::FitScreen, self.fit, theme)
                        .tooltip(tooltip("Show all of it (F)"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fit = true;
                            this.fit_now(cx);
                            cx.notify();
                        })),
                ),
        )
    }

    fn tools(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let vector = self.vector();
        own_presses(card(theme).id("draw-tools").flex().flex_col().p(px(3.)).gap(px(2.)).children(
            Tool::ALL.into_iter().filter(|t| !vector || t.0.on_vector()).map(
                |(tool, glyph, key, tip)| {
                    icon_button(key, glyph, self.tool == tool, theme)
                        .tooltip(tooltip(tip))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.tool = tool;
                            cx.notify();
                        }))
                },
            ),
        ))
    }

    fn title(text: &'static str, theme: &Theme) -> gpui::Div {
        div().flex_1().text_size(px(TEXT_META)).text_color(theme.text_muted).child(text)
    }

    fn colours(&self, doc: &DrawDoc, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let mut all: Vec<[u8; 4]> = if doc.palette().is_empty() {
            doc.named().values().copied().chain(STARTER.iter().filter_map(|c| hex(c))).collect()
        } else {
            doc.palette().to_vec()
        };
        all.retain(|c| c[3] > 0);
        all.truncate(32);
        let swatch = |c: [u8; 4]| gpui::rgba(u32::from_be_bytes(c));
        let field = self.hex_field.clone();
        own_presses(
            card(theme)
                .id("draw-colours")
                .w(px(SIDE))
                .p(px(SPACE_SM))
                .flex()
                .flex_col()
                .gap(px(SPACE_XS))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(SPACE_SM))
                        .child(
                            div()
                                .flex_none()
                                .size(px(24.))
                                .rounded(px(RADIUS_SM))
                                .border_1()
                                .border_color(theme.border)
                                .bg(swatch(self.color)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .h(px(24.))
                                .px(px(6.))
                                .flex()
                                .items_center()
                                .rounded(px(RADIUS_SM))
                                .border_1()
                                .border_color(theme.border)
                                .bg(theme.bg)
                                .text_size(px(TEXT_META))
                                .children(field),
                        ),
                )
                .child(div().flex().flex_wrap().gap(px(3.)).children(
                    all.into_iter().enumerate().map(|(i, c)| {
                        let on = c == self.color;
                        div()
                            .id(("draw-swatch", i))
                            .size(px(19.5))
                            .rounded(px(4.))
                            .border_2()
                            .border_color(if on { theme.accent } else { swatch(c) })
                            .bg(swatch(c))
                            .cursor_pointer()
                            .tooltip(tooltip(hex_of(c)))
                            .on_click(cx.listener(move |this, _, _, cx| this.set_color(c, cx)))
                    }),
                )),
        )
    }

    fn layers(&self, doc: &DrawDoc, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let at = doc.layers().iter().position(|l| l.name == self.layer).unwrap_or(0);
        let last = doc.layers().len() - 1;
        let free = (1..).map(|i| format!("layer-{i}"));
        let new = free
            .into_iter()
            .find(|n| doc.layers().iter().all(|l| l.name != *n))
            .unwrap_or_default();
        let act = |id: &'static str,
                   glyph,
                   tip: &'static str,
                   on: bool,
                   line: String,
                   cx: &mut Context<Self>| {
            icon_button(id, glyph, false, theme)
                .size(px(22.))
                .when(!on, |b| b.opacity(0.4))
                .tooltip(tooltip(tip))
                .when(on, |b| {
                    b.on_click(cx.listener(move |this, _, _, cx| {
                        this.run(&line, false, cx);
                        if let Some(name) = line.strip_prefix("layer_add name=") {
                            this.layer = name.into();
                        }
                    }))
                })
        };
        let name = &self.layer;
        own_presses(
            card(theme)
                .id("draw-layers")
                .w(px(SIDE))
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(1.))
                        .pl(px(SPACE_SM))
                        .pr(px(SPACE_XS))
                        .py(px(3.))
                        .border_b_1()
                        .border_color(theme.border)
                        .child(Self::title("Layers", theme))
                        .child(act(
                            "layer-up",
                            Icon::ArrowUp,
                            "Move the layer up",
                            at < last,
                            format!("layer_move layer={name} index={}", at + 1),
                            cx,
                        ))
                        .child(act(
                            "layer-down",
                            Icon::ArrowDown,
                            "Move the layer down",
                            at > 0,
                            format!("layer_move layer={name} index={}", at.saturating_sub(1)),
                            cx,
                        ))
                        .child(act(
                            "layer-remove",
                            Icon::Trash,
                            "Remove the layer",
                            last > 0,
                            format!("layer_remove layer={name}"),
                            cx,
                        ))
                        .child(act(
                            "layer-add",
                            Icon::Plus,
                            "Add a layer",
                            true,
                            format!("layer_add name={new}"),
                            cx,
                        )),
                )
                .child(
                    div()
                        .id("draw-layer-list")
                        .max_h(px(190.))
                        .overflow_y_scroll()
                        .p(px(SPACE_XS))
                        .children(doc.layers().iter().enumerate().rev().map(|(i, l)| {
                            let (on, shown) = (l.name == self.layer, l.visible);
                            let (pick, toggle) = (l.name.clone(), l.name.clone());
                            let hover = theme.bg_hover;
                            div()
                                .id(("draw-layer", i))
                                .flex()
                                .items_center()
                                .gap(px(SPACE_XS))
                                .h(px(26.))
                                .px(px(SPACE_XS))
                                .rounded(px(RADIUS_SM))
                                .cursor_pointer()
                                .when(on, |d| d.bg(theme.bg_active))
                                .hover(move |s| s.bg(hover))
                                .child(
                                    icon_button(
                                        ("draw-eye", i),
                                        if shown { Icon::Eye } else { Icon::EyeOff },
                                        false,
                                        theme,
                                    )
                                    .size(px(20.))
                                    .tooltip(tooltip(if shown { "Hide" } else { "Show" }))
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            let line = format!(
                                                "layer_set layer={toggle} visible={}",
                                                !shown
                                            );
                                            this.run(&line, false, cx);
                                        },
                                    )),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .ellipsis()
                                        .text_size(px(TEXT_META))
                                        .text_color(if shown {
                                            theme.text
                                        } else {
                                            theme.text_faint
                                        })
                                        .child(l.name.clone()),
                                )
                                .when(l.opacity < 1., |d| {
                                    d.child(
                                        div()
                                            .text_size(px(10.))
                                            .text_color(theme.text_muted)
                                            .child(format!("{:.0} %", l.opacity * 100.)),
                                    )
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.layer = pick.clone();
                                    cx.notify();
                                }))
                        })),
                ),
        )
    }

    fn frames(&self, doc: &DrawDoc, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let now = self.look.frame;
        let many = doc.frames() > 1;
        let act = |id: &'static str,
                   glyph,
                   tip: &'static str,
                   on: bool,
                   cx: &mut Context<Self>,
                   f: fn(&mut Self, &mut Context<Self>)| {
            icon_button(id, glyph, false, theme)
                .when(!on, |b| b.opacity(0.4))
                .tooltip(tooltip(tip))
                .when(on, |b| b.on_click(cx.listener(move |this, _, _, cx| f(this, cx))))
        };
        let clip = doc.clips().iter().find(|c| (c.from..=c.to).contains(&now));
        let thumbs = self
            .made
            .iter()
            .flat_map(|m| m.thumbs.iter().flatten())
            .enumerate()
            .map(|(i, p)| {
                let on = i == now;
                div()
                    .id(("draw-frame", i))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .items_center()
                    .cursor_pointer()
                    .child(
                        div()
                            .p(px(1.))
                            .rounded(px(5.))
                            .border_1()
                            .border_color(if on { theme.accent } else { theme.border })
                            .child(img(p.clone()).size(px(THUMB_PX)).rounded(px(3.))),
                    )
                    .child(
                        div()
                            .text_size(px(10.))
                            .text_color(if on { theme.accent } else { theme.text_muted })
                            .child(i.to_string()),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.playing = false;
                        this.go_to(i, cx);
                    }))
            })
            .collect::<Vec<_>>();
        own_presses(
            card(theme)
                .id("draw-frames")
                .max_w_full()
                .flex()
                .items_center()
                .gap(px(SPACE_XS))
                .p(px(SPACE_XS))
                .child(act(
                    "draw-play",
                    if self.playing { Icon::Pause } else { Icon::Play },
                    if self.playing { "Stop (Space)" } else { "Play (Space)" },
                    many,
                    cx,
                    |this, cx| this.play(cx),
                ))
                .children(clip.map(|c| {
                    div()
                        .flex_none()
                        .text_size(px(TEXT_META))
                        .child(div().text_color(theme.text).child(c.name.clone()))
                        .child(
                            div().text_color(theme.text_muted).child(format!("{} a second", c.fps)),
                        )
                }))
                .child(
                    div()
                        .id("draw-frame-list")
                        .flex()
                        .gap(px(SPACE_XS))
                        .min_w_0()
                        .overflow_x_scroll()
                        .children(thumbs),
                )
                .child(act(
                    "draw-frame-copy",
                    Icon::Copy,
                    "Add a copy of this frame",
                    true,
                    cx,
                    |this, cx| this.add_frame(true, cx),
                ))
                .child(act(
                    "draw-frame-add",
                    Icon::Plus,
                    "Add an empty frame",
                    true,
                    cx,
                    |this, cx| this.add_frame(false, cx),
                ))
                .child(act(
                    "draw-frame-remove",
                    Icon::Trash,
                    "Remove this frame",
                    many,
                    cx,
                    |this, cx| {
                        let line = format!("frame_remove frame={}", this.look.frame);
                        this.run(&line, false, cx);
                    },
                )),
        )
    }

    fn add_frame(&mut self, copy: bool, cx: &mut Context<Self>) {
        let line = if copy {
            format!("frame_add copy={}", self.look.frame)
        } else {
            "frame_add count=1".to_string()
        };
        self.run(&line, false, cx);
        let last = self.doc.as_ref().map_or(0, |d| d.frames() - 1);
        self.go_to(last, cx);
    }

    /// Where the pointer is, and the picture's size.
    fn status(&self, doc: &DrawDoc, theme: &Theme) -> impl IntoElement {
        let [w, h] = doc.size();
        let inside = |p: &[i32; 2]| p[0] >= 0 && p[1] >= 0 && p[0] < w as i32 && p[1] < h as i32;
        let pair = |label: &'static str, value: String| {
            div()
                .flex()
                .gap(px(SPACE_XS))
                .child(div().text_color(theme.text_muted).child(label))
                .child(div().text_color(theme.text).child(value))
        };
        card(theme)
            .flex()
            .items_center()
            .gap(px(SPACE_SM))
            .h(px(26.))
            .px(px(SPACE_SM))
            .text_size(px(TEXT_META))
            .child(pair("Size", format!("{w} \u{d7} {h}")))
            .children(self.hover.filter(inside).map(|p| pair("At", format!("{}, {}", p[0], p[1]))))
    }

    fn problem_card(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let text = self.problem.clone()?;
        Some(
            own_presses(
                card(theme)
                    .id("draw-problem")
                    .max_w(px(380.))
                    .p(px(SPACE_SM))
                    .flex()
                    .items_start()
                    .gap(px(SPACE_XS))
                    .child(
                        icon(Icon::AlertTriangle)
                            .flex_none()
                            .size(px(14.))
                            .text_color(theme.danger),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text)
                            .child(text),
                    )
                    .child(
                        icon_button("draw-problem-close", Icon::Close, false, theme)
                            .size(px(20.))
                            .tooltip(tooltip("Close"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.problem = None;
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element(),
        )
    }

    fn make_hex_field(&mut self, cx: &mut Context<Self>) {
        if self.hex_field.is_some() {
            return;
        }
        let start = hex_of(self.color);
        let field = cx.new(|cx| {
            let mut f = TextInput::new(cx);
            f.set_placeholder("#rrggbb", cx);
            f.set_max_lines(1, cx);
            f.set_text(start, cx);
            f
        });
        cx.subscribe(&field, |this, f, e: &TextInputEvent, cx| {
            if matches!(e, TextInputEvent::Changed)
                && let Some(c) = hex(f.read(cx).text().trim()).filter(|c| c[3] > 0)
                && c != this.color
            {
                this.color = c;
                cx.notify();
            }
        })
        .detach();
        self.hex_field = Some(field);
    }
}

impl Render for DrawEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        for old in self.stale.drain(..) {
            cx.drop_image(old, Some(window));
        }
        self.make_hex_field(cx);
        let root = div().relative().size_full().overflow_hidden().bg(theme.bg);
        let Some(doc) = self.doc.clone() else {
            let (glyph, title, text) = match &self.problem {
                Some(p) => (Icon::AlertCircle, "This picture cannot be shown", p.as_str()),
                None => (Icon::Loader, "Opening\u{2026}", ""),
            };
            return root.child(bhippi_ui::empty::empty_state(glyph, title, text, &theme));
        };
        if self.fit && self.stage.get().is_some_and(|(b, s)| self.fitted_to != Some((b.size, s))) {
            self.fit_now(cx);
        }
        let wide = self.stage.get().map_or(f32::MAX, |(b, _)| f32::from(b.size.width));
        let placed = self.placement();
        let picture = self.made.as_ref().map(|m| (m.stage.clone(), m.size));
        let (area, tiled) = (self.stage.clone(), self.look.tiled);
        let border = theme.border;
        let entity = cx.weak_entity();
        let one = doc.size().map(|v| v as f32);
        let stage = div()
            .id("draw-stage")
            .track_focus(&self.focus)
            .absolute()
            .inset_0()
            .cursor_crosshair()
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| this.key(e, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, w, cx| this.down(e, w, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, e: &MouseDownEvent, w, cx| this.down(e, w, cx)),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|this, e: &MouseDownEvent, w, cx| this.down(e, w, cx)),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| this.moved(e, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, e: &MouseUpEvent, _, cx| this.up(e, cx)),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|this, e: &MouseUpEvent, _, cx| this.up(e, cx)),
            )
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(|this, e: &MouseUpEvent, _, cx| this.up(e, cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, e: &MouseUpEvent, _, cx| this.up(e, cx)),
            )
            .on_scroll_wheel(cx.listener(|this, e: &ScrollWheelEvent, _, cx| {
                let dy = f32::from(e.delta.pixel_delta(px(16.)).y);
                if dy != 0. {
                    this.zoom_at(dy > 0., e.position, cx);
                }
                cx.stop_propagation();
            }))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        let scale = window.scale_factor();
                        if area.get() != Some((bounds, scale)) {
                            area.set(Some((bounds, scale)));
                            // The next draw places the picture in the new room.
                            entity.update(cx, |_, cx| cx.notify()).ok();
                        }
                        let (Some((at, z)), Some((picture, (w, h)))) = (placed, picture) else {
                            return;
                        };
                        let mut at = at;
                        if tiled {
                            at.x -= px(one[0] * z);
                            at.y -= px(one[1] * z);
                        }
                        let area = size(px(w as f32 / scale), px(h as f32 / scale));
                        let here = Bounds::new(at, area);
                        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                            window.paint_quad(gpui::outline(
                                here.dilate(px(1.)),
                                border,
                                gpui::BorderStyle::Solid,
                            ));
                            let _ =
                                window.paint_image(here, Corners::all(px(0.)), picture, 0, false);
                        });
                    },
                )
                .size_full(),
            );
        let gap = px(SPACE_SM);
        root.child(stage)
            .child(div().absolute().top(gap).left(gap).right(gap).flex().child(
                // In a narrow pane the buttons take a second row.
                self.toolbar(&theme, cx),
            ))
            .child(
                div()
                    .absolute()
                    .top(px(if wide < TOOLBAR_W { 84. } else { 52. }))
                    .left(gap)
                    .child(self.tools(&theme, cx)),
            )
            .when(wide >= SIDE_MIN_W, |d| {
                // Below the toolbar where they would meet.
                let top = if wide < 560. { 52. } else { SPACE_SM };
                d.child(
                    div()
                        .absolute()
                        .top(px(top))
                        .right(gap)
                        .flex()
                        .flex_col()
                        .gap(gap)
                        .child(self.colours(&doc, &theme, cx))
                        .child(self.layers(&doc, &theme, cx)),
                )
            })
            .child(
                div()
                    .absolute()
                    .bottom(gap)
                    .left(gap)
                    .right(gap)
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(gap)
                    .children(self.problem_card(&theme, cx))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_end()
                            .justify_between()
                            .gap(gap)
                            .when(wide >= FRAMES_MIN_W, |d| {
                                d.child(div().min_w_0().child(self.frames(&doc, &theme, cx)))
                            })
                            .when(wide >= SIDE_MIN_W, |d| {
                                d.child(div().flex_none().child(self.status(&doc, &theme)))
                            }),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [u8; 4] = [255, 0, 0, 255];

    fn cmd(tool: Tool, points: &[[f32; 2]]) -> Option<String> {
        stroke_command(tool, false, points, false, RED, 1)
    }

    /// A stroke is one short command, and it draws where the pointer was.
    #[test]
    fn strokes_become_commands_that_run() {
        assert_eq!(cmd(Tool::Pencil, &[[2.4, 3.9]]).unwrap(), "dots points=[2, 3] color=#ff0000");
        let along =
            cmd(Tool::Pencil, &[[0.5, 0.5], [1.5, 0.6], [2.2, 0.1], [3.9, 0.5], [3.5, 2.5]]);
        assert_eq!(along.unwrap(), "line points=[0, 0, 3, 0, 3, 2] color=#ff0000 width=1");
        // Back over the same pixels is no straight way on.
        let back = cmd(Tool::Pencil, &[[0.5, 0.5], [3.5, 0.5], [1.5, 0.5]]);
        assert_eq!(back.unwrap(), "line points=[0, 0, 3, 0, 1, 0] color=#ff0000 width=1");
        assert_eq!(
            cmd(Tool::Rect, &[[4.5, 4.5], [1.2, 2.2]]).unwrap(),
            "rect at=[1, 2] size=[4, 3] color=#ff0000"
        );
        assert_eq!(cmd(Tool::Hand, &[[1.0, 1.0], [1.2, 1.1]]), None);
        let mut doc = DrawDoc::from_text("canvas size=[8, 8]", None).unwrap();
        let path = [[1.5, 1.5], [6.5, 5.5]];
        for (t, ..) in Tool::ALL {
            for outline in [false, true] {
                for vector in [false, true] {
                    if let Some(c) = stroke_command(t, vector, &path, outline, RED, 2) {
                        if vector && t.on_vector() {
                            DrawDoc::from_text(
                                &format!("canvas size=[8, 8] kind=vector\n{c}"),
                                None,
                            )
                            .unwrap();
                        } else if !vector {
                            doc.run(&c).unwrap_or_else(|e| panic!("{c}: {e}"));
                        }
                    }
                }
            }
        }
        let erased = cmd(Tool::Eraser, &[[1.5, 1.5], [1.5, 4.5]]).unwrap();
        assert!(erased.contains("color=none"));
    }

    /// The stage shows whole pixels, the copies round a tile, and the frame
    /// before under the one being drawn.
    #[test]
    fn the_stage_shows_pixels_copies_and_the_frame_before() {
        let doc = DrawDoc::from_text(
            "canvas size=[4, 4]\ndots points=[0, 0] color=#f00\nframe_add\ndots points=[3, 3] color=#f00",
            None,
        )
        .unwrap();
        let look = Look { frame: 1, zoom: 10., onion: false, tiled: false, grid: false };
        let p = stage_picture(&doc, &look, true);
        assert_eq!((p.w, p.h), (40, 40));
        assert_eq!((p.get(30, 30), p.get(39, 39)), (Some(RED), Some(RED)));
        assert_ne!(p.get(29, 30), Some(RED));
        let under = stage_picture(&doc, &Look { onion: true, ..look.clone() }, true);
        let faint = under.get(5, 5).unwrap();
        assert!(faint[0] > faint[1] + 40 && faint != RED, "{faint:?}");
        let tiled = stage_picture(&doc, &Look { tiled: true, ..look }, true);
        assert_eq!(tiled.w, 120);
        assert_eq!((tiled.get(35, 35), tiled.get(75, 115)), (Some(RED), Some(RED)));
    }
}
