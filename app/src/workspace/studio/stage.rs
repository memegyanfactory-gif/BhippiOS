//! The views of the Model editor: one or four, how the mouse and the keys
//! work in them (as in Maya), the manipulator, and drawing them off the UI
//! thread. A view turns only with Alt held; every other drag chooses or
//! edits.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bhippi_game::studio::geom::{self, EdgeId, VertexId};
use bhippi_game::studio::{
    After, Camera, Chosen, Deform, Eye, Frame, How, Ids, Kind, Marks, Mode, Shading, Side, Style,
    listed, modelling, pick, select,
};
use gpui::{
    Bounds, Context, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point,
    RenderImage, ScrollWheelEvent, Window, point, prelude::*, px, size,
};

use bhippi_game::studio::geom::soft::Plan;
use bhippi_game::studio::moving::{self, Typed};

use super::super::manip::{self, Change, Held, Lens, Manip, Part, Tool, V2, V3};
use super::StudioView;
use super::acts::SHADINGS;
use super::points::{self, SnapTo};

fn selection_key(key: &str, mode: Mode, component: Mode) -> Option<Mode> {
    match key {
        "tab" | "f8" => Some(if mode == Mode::Object { component } else { Mode::Object }),
        "1" | "f9" => Some(Mode::Vertex),
        "2" | "f10" => Some(Mode::Edge),
        "3" | "f11" => Some(Mode::Face),
        _ => None,
    }
}

#[test]
fn tab_restores_each_component_and_preserves_maya_keys() {
    for (digit, key, mode) in
        [("1", "f9", Mode::Vertex), ("2", "f10", Mode::Edge), ("3", "f11", Mode::Face)]
    {
        for shortcut in [digit, key] {
            assert_eq!(selection_key(shortcut, Mode::Object, Mode::Face), Some(mode));
        }
        for toggle in ["tab", "f8"] {
            assert_eq!(selection_key(toggle, mode, mode), Some(Mode::Object));
            assert_eq!(selection_key(toggle, Mode::Object, mode), Some(mode));
        }
    }
    assert_eq!(selection_key("4", Mode::Face, Mode::Face), None);
}

/// How far the mouse moves before a press is a drag.
const SLOP: f32 = 4.;
/// A key let go sooner than this was a tap.
pub(super) const TAP: Duration = Duration::from_millis(300);
/// After the last quick picture, one at full quality.
const SETTLE: Duration = Duration::from_millis(140);
/// This near to a vertex or an edge takes it, in pixels.
const REACH: f32 = 9.;
/// Between the four views.
const GAP: f32 = 2.;
/// With more edges than this, only the chosen ones show while moving.
const HEAVY: usize = 60_000;

pub(super) const BACK: [f32; 3] = [0.300, 0.312, 0.330];

/// One of the four views.
pub(super) struct Pane {
    pub eye: Eye,
    pub shading: Shading,
    /// Edges over a shaded picture.
    pub wire: bool,
    pub picture: Option<Arc<RenderImage>>,
    pub frame: Option<Arc<Frame>>,
    /// The picture is a quick one, to be drawn again when things rest.
    quick: bool,
    drawing: bool,
    /// Something changed while a picture was being drawn.
    again: bool,
    /// The size last asked for, in pixels.
    pub asked: [u32; 2],
}

impl Pane {
    pub fn new(side: Side) -> Self {
        Self {
            eye: Eye::new(side),
            shading: if side == Side::Persp { Shading::Lit } else { Shading::Wire },
            wire: side == Side::Persp,
            picture: None,
            frame: None,
            quick: false,
            drawing: false,
            again: false,
            asked: [0; 2],
        }
    }

    /// Nothing hides what lies behind.
    pub fn is_clear(&self) -> bool {
        matches!(self.shading, Shading::Wire | Shading::Xray)
    }
}

/// What a held button does.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Doing {
    Turn,
    Slide,
    Zoom,
    Handle(Part),
    /// Dragging what is chosen itself.
    Tweak,
    Box,
    Loop,
    /// Target weld: the vertex taken; let go over the one to weld it to.
    Weld(u32),
}

pub(super) struct Press {
    view: usize,
    pub button: MouseButton,
    doing: Doing,
    pub from: Point<Pixels>,
    pub now: Point<Pixels>,
    eye: Eye,
    moved: bool,
    how: How,
    double: bool,
    shift: bool,
    grip: Option<Grip>,
    /// Moves in a row that came without a button.
    strays: u8,
    /// A number typed during the drag (G4.24).
    pub typed: Typed,
}

impl Press {
    /// It has points in hand.
    pub fn holds(&self) -> bool {
        self.grip.is_some()
    }

    /// It is dragged but has nothing in hand yet.
    pub fn waits(&self) -> bool {
        self.moved && self.grip.is_none() && matches!(self.doing, Doing::Handle(_) | Doing::Tweak)
    }

    pub fn is_in(&self, view: usize) -> bool {
        self.view == view
    }
}

/// A drag of the chosen points.
struct Grip {
    manip: Manip,
    lens: Lens,
    points: Arc<Vec<u32>>,
    change: Change,
    /// Soft selection and symmetry: who else moves, and how much.
    plan: Option<Arc<Plan>>,
}

/// Snap keys held down.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Holds {
    pub grid: bool,
    pub vertex: bool,
    /// C: onto edges (Maya's curve snap).
    pub edge: bool,
    pub step: bool,
}

/// The edge an inserted loop would run through, and where along it.
pub(super) type LoopAt = (u32, f32);

fn at(p: Point<Pixels>) -> V2 {
    [f32::from(p.x), f32::from(p.y)]
}

pub(super) fn lens(c: &Camera, rect: Bounds<Pixels>) -> Lens {
    Lens {
        right: c.right,
        up: c.up,
        forward: manip::mul(c.back, -1.),
        position: c.eye,
        ortho_height: if c.flat { c.half * 2. } else { 0. },
        fov: 2. * c.half.atan().to_degrees(),
        rect: [
            f32::from(rect.origin.x),
            f32::from(rect.origin.y),
            f32::from(rect.size.width),
            f32::from(rect.size.height),
        ],
    }
}

/// The drag as a matrix in the view's axes.
fn matrix(change: Change, pivot: V3) -> [[f32; 4]; 3] {
    match change {
        Change::Move(by) => std::array::from_fn(|k| {
            let mut row = [0.; 4];
            (row[k], row[3]) = (1., by[k]);
            row
        }),
        Change::Scale(by) => std::array::from_fn(|k| {
            let mut row = [0.; 4];
            (row[k], row[3]) = (by[k], pivot[k] * (1. - by[k]));
            row
        }),
        Change::Turn { axis, degrees } => {
            let turn = |v: V3| {
                let q = geom::edit::turned(
                    v.map(f64::from),
                    [0.; 3],
                    axis.map(f64::from),
                    f64::from(degrees),
                );
                q.map(|c| c as f32)
            };
            let cols = [turn([1., 0., 0.]), turn([0., 1., 0.]), turn([0., 0., 1.])];
            let moved = turn(pivot);
            std::array::from_fn(|k| [cols[0][k], cols[1][k], cols[2][k], pivot[k] - moved[k]])
        }
    }
}

/// The same as a command; `None` when it changes nothing.
fn command(change: Change, pivot: V3, points: &str) -> Option<String> {
    let tidy = |v: V3| v.map(|c| (c * 1e5).round() / 1e5 + 0.);
    let about = tidy(modelling(pivot));
    match change {
        Change::Move(by) => {
            let by = tidy(modelling(by));
            (by != [0.; 3]).then(|| format!("move_points vertices={points} by={by:?}"))
        }
        Change::Turn { axis, degrees } => (degrees.abs() > 1e-3).then(|| {
            let axis = tidy(modelling(axis));
            format!(
                "turn_points vertices={points} center={about:?} axis={axis:?} degrees={degrees}"
            )
        }),
        Change::Scale([x, y, z]) => (([x, y, z]) != [1.; 3]).then(|| {
            let by = tidy([x, z, y]);
            format!("scale_points vertices={points} center={about:?} factor={by:?}")
        }),
    }
}

/// What the drag amounts to, in words.
fn readout(change: Change) -> String {
    let axes = ["X", "Y", "Z"];
    match change {
        Change::Move(by) => {
            let some = |k: &usize| by[*k].abs() > 5e-5;
            let parts: Vec<String> =
                (0..3).filter(some).map(|k| format!("{} {:+.3}", axes[k], by[k])).collect();
            if parts.is_empty() { "0 m".into() } else { format!("{} m", parts.join("   ")) }
        }
        Change::Turn { degrees, .. } => format!("{degrees:+.1}°"),
        Change::Scale(by) if by[0] == by[1] && by[1] == by[2] => format!("× {:.3}", by[0]),
        Change::Scale(by) => {
            let some = |k: &usize| by[*k] != 1.;
            let parts: Vec<String> =
                (0..3).filter(some).map(|k| format!("{} × {:.3}", axes[k], by[k])).collect();
            if parts.is_empty() { "× 1".into() } else { parts.join("   ") }
        }
    }
}

impl StudioView {
    // ------------------------------------------------------------- views

    pub(super) fn shown(&self) -> Vec<usize> {
        if self.quad { (0..4).collect() } else { vec![self.active] }
    }

    /// Where each shown view lies in the window, on whole pixels.
    pub(super) fn rects(&self) -> Vec<(usize, Bounds<Pixels>)> {
        let Some((area, scale)) = self.area.get() else { return Vec::new() };
        if !self.quad {
            return vec![(self.active, area)];
        }
        let half = |all: Pixels| ((f32::from(all) - GAP) / 2. * scale).floor() / scale;
        let (w, h) = (half(area.size.width), half(area.size.height));
        (0..4)
            .map(|i| {
                let (x, y) = ((i % 2) as f32 * (w + GAP), (i / 2) as f32 * (h + GAP));
                let from = point(area.origin.x + px(x), area.origin.y + px(y));
                (i, Bounds::new(from, size(px(w), px(h))))
            })
            .collect()
    }

    fn view_at(&self, p: Point<Pixels>) -> Option<(usize, Bounds<Pixels>)> {
        self.rects().into_iter().find(|(_, r)| r.contains(&p))
    }

    pub(super) fn rect_of(&self, view: usize) -> Option<Bounds<Pixels>> {
        self.rects().into_iter().find(|(i, _)| *i == view).map(|r| r.1)
    }

    /// The camera of a view as it is now, in window pixels.
    pub(super) fn camera(&self, view: usize) -> Option<(Camera, Bounds<Pixels>)> {
        let rect = self.rect_of(view)?;
        let size = [f32::from(rect.size.width), f32::from(rect.size.height)];
        Some((self.views[view].eye.camera(size), rect))
    }

    pub(super) fn set_shading(&mut self, shading: Shading, cx: &mut Context<Self>) {
        self.views[self.active].shading = shading;
        self.redraw(self.active, cx);
        cx.notify();
    }

    pub(super) fn toggle_wire(&mut self, cx: &mut Context<Self>) {
        let pane = &mut self.views[self.active];
        pane.wire = !pane.wire;
        self.redraw(self.active, cx);
        cx.notify();
    }

    pub(super) fn toggle_grid(&mut self, cx: &mut Context<Self>) {
        self.grid = !self.grid;
        self.redraw_all(cx);
        cx.notify();
    }

    pub(super) fn toggle_quad(&mut self, cx: &mut Context<Self>) {
        if self.quad
            && let Some((view, _)) = self.view_at(self.pointer)
        {
            self.active = view;
        }
        self.quad = !self.quad;
        self.hot = None;
        self.redraw_all(cx);
        cx.notify();
    }

    /// Frames what is chosen, or all; in the view in use, or in every view.
    pub(super) fn frame(&mut self, all: bool, every: bool, cx: &mut Context<Self>) {
        let Some(model) = self.model.clone() else { return };
        if all {
            self.grid_at = Some(self.grid_for_model());
        }
        let g = &model.geometry;
        let whole: f32 = (0..3).map(|k| g.hi[k] - g.lo[k]).fold(0., f32::max);
        let (mut lo, mut hi) = (g.lo, g.hi);
        if !all && let Some((a, b)) = self.reach_of(&self.chosen.in_mode(self.mode)) {
            // A single point still shows what is round it.
            let room = whole * 0.08;
            (lo, hi) = (a.map(|v| v - room), b.map(|v| v + room));
        }
        let sizes = self.rects();
        for i in 0..4 {
            if !every && i != self.active {
                continue;
            }
            let rect = sizes.iter().find(|r| r.0 == i).or(sizes.first()).map(|r| r.1);
            let Some(rect) = rect else { continue };
            let size = [f32::from(rect.size.width), f32::from(rect.size.height)];
            self.views[i].eye.frame(lo, hi, size);
        }
        self.redraw_all(cx);
        cx.notify();
    }

    /// The corners of the box round what is chosen, as it is shown.
    fn reach_of(&self, chosen: &Chosen) -> Option<(V3, V3)> {
        let model = self.model.as_ref()?;
        let shape = self.shape.as_ref()?;
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for v in chosen.points(model.mesh()) {
            let p = *shape.pos.get(v as usize)?;
            for k in 0..3 {
                (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k]));
            }
        }
        (lo[0] <= hi[0]).then_some((lo, hi))
    }

    // ----------------------------------------------------------- drawing

    fn moving(&self) -> bool {
        let dragged = self
            .press
            .as_ref()
            .is_some_and(|p| p.moved && !matches!(p.doing, Doing::Box | Doing::Loop));
        dragged
            || self.wheeled.is_some_and(|t| t.elapsed() < SETTLE)
            || self.dial.as_ref().is_some_and(|d| d.held.is_some())
    }

    pub(super) fn redraw_all(&mut self, cx: &mut Context<Self>) {
        for i in self.shown() {
            self.redraw(i, cx);
        }
    }

    fn style(&self, pane: &Pane, quick: bool, edges: usize, scale: f32) -> Style {
        let object = self.mode == Mode::Object || self.paint;
        let line = if pane.shading == Shading::Wire && object {
            // Maya's dark blue would vanish without a surface behind it.
            [0.02, 0.05, 0.42, 1.]
        } else if object {
            [0., 0.016, 0.376, 0.62]
        } else {
            [0.392, 0.863, 1., if pane.shading == Shading::Wire { 0.85 } else { 0.6 }]
        };
        let grid = self.grid.then(|| {
            let (step, count) = self.grid_step();
            ([0.22, 0.225, 0.235, 0.85], [0.1, 0.105, 0.115, 1.], step, count)
        });
        let light = quick && edges > HEAVY && pane.shading != Shading::Wire;
        Style {
            shading: pane.shading,
            edges: !self.paint && !light && (pane.wire || !object),
            dots: !self.paint && !light && matches!(self.mode, Mode::Vertex | Mode::Multi),
            background: BACK,
            edge: line,
            edge_on: if object { [0.263, 1., 0.639, 1.] } else { [1., 0.62, 0.22, 1.] },
            face_on: [1., 0.58, 0.16, 0.5],
            dot: [0.784, 0., 0.784, 1.],
            dot_on: [0.99, 1., 0.35, 1.],
            grid,
            scale,
            fine: !quick,
        }
    }

    /// Metres between the grid's lines, and how many each way. Fixed while
    /// editing: an extrude that makes the model taller must not move the
    /// floor's tiling.
    fn grid_step(&self) -> (f32, i32) {
        self.grid_at.unwrap_or_else(|| self.grid_for_model())
    }

    /// A round length that suits the model as it is now, and a reach.
    fn grid_for_model(&self) -> (f32, i32) {
        let size = self.model.as_ref().map_or(1., |m| {
            let g = &m.geometry;
            (0..3).map(|k| g.lo[k].abs().max(g.hi[k].abs())).fold(0., f32::max)
        });
        let ten = 10f32.powf((size.max(1e-3) * 0.9).log10().ceil());
        (ten * 0.1, ((size * 1.6 / (ten * 0.1)).ceil() as i32).clamp(10, 24))
    }

    /// Draws a view again, off the UI thread; asked for while it is being
    /// drawn, once more after it with what is true then.
    pub(super) fn redraw(&mut self, view: usize, cx: &mut Context<Self>) {
        let Some((_, scale)) = self.area.get() else { return };
        let Some(rect) = self.rect_of(view) else { return };
        let side = |v: Pixels| ((f32::from(v) * scale).round() as u32).clamp(1, 4096);
        let size = [side(rect.size.width), side(rect.size.height)];
        let quick = self.moving();
        let pane = &mut self.views[view];
        pane.asked = size;
        if pane.drawing {
            pane.again = true;
            return;
        }
        let Some((model, shape)) = self.model.clone().zip(self.shape.clone()) else {
            self.stale.extend(pane.picture.take());
            pane.frame = None;
            return;
        };
        pane.drawing = true;
        pane.again = false;
        let pane = &self.views[view];
        let camera = pane.eye.camera(size.map(|v| v as f32));
        let style = self.style(pane, quick, model.geometry.edges.len(), scale);
        let (marks, renderer) = (self.marks.clone(), self.renderer.clone());
        // With modifiers on: their result, with the cage over it (G4.26).
        let result = self.result_shown();
        cx.spawn(async move |this, cx| {
            let begun = Instant::now();
            let (frame, picture) = cx
                .background_spawn(async move {
                    let mut renderer = renderer.lock().unwrap_or_else(|e| e.into_inner());
                    let mut frame = match &result {
                        Some(r) => {
                            model.draw_over(&mut renderer, r, &shape, &camera, &marks, &style)
                        }
                        None => model.draw(&mut renderer, &shape, &camera, &marks, &style),
                    };
                    let pixels = std::mem::take(&mut frame.bgra);
                    let image = image::RgbaImage::from_raw(frame.width, frame.height, pixels)
                        .expect("four bytes a pixel");
                    let picture = RenderImage::new(vec![image::Frame::new(image)]);
                    (Arc::new(frame), Arc::new(picture))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.timed(quick, begun.elapsed());
                let pane = &mut this.views[view];
                pane.drawing = false;
                pane.quick = quick;
                this.stale.extend(pane.picture.replace(picture));
                pane.frame = Some(frame);
                if pane.again {
                    this.redraw(view, cx);
                } else if quick {
                    this.settle(view, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The pictures' times, for the smoke run (`BHIPPI_STUDIO_TIMES`).
    fn timed(&mut self, quick: bool, took: Duration) {
        if std::env::var_os("BHIPPI_STUDIO_TIMES").is_some() {
            println!(
                "STUDIO {} {:.1} ms",
                if quick { "moving" } else { "still" },
                took.as_secs_f32() * 1e3
            );
        }
    }

    /// A quick picture is drawn at full quality once nothing moves.
    fn settle(&mut self, view: usize, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            let _ = this.update(cx, |this, cx| {
                if this.views[view].quick && !this.moving() {
                    this.redraw(view, cx);
                }
            });
        })
        .detach();
    }

    /// The choice changed: what is marked, then the pictures.
    pub(super) fn remark(&mut self, cx: &mut Context<Self>) {
        self.points.hidden.strip(&mut self.chosen);
        let mut marks = Marks::default();
        if let Some(model) = self.model.as_ref().filter(|_| !self.paint) {
            let slots = model.geometry.slots();
            if self.rig_open {
                let mesh = model.mesh();
                let shown = self.shown_rig().expect("a model");
                let rig: &geom::rig::Rig = &shown;
                let up = |[x, y, z]: [f32; 3]| [x, z, -y];
                // Bones stand as posed (FK, IK, constraints); at rest when unposed.
                let posed = rig.posed();
                for i in 0..rig.bones().len() {
                    let ends = [up(posed.head[i]), up(posed.tail(rig.bones(), i))];
                    marks.bones.push((ends, i == self.bone_index));
                }
                if mesh.vertices().any(|v| rig.weights(v).is_some_and(|r| !r.is_empty())) {
                    marks.weights = vec![0.; slots[0]];
                    for v in mesh.vertices() {
                        if let Some(&(_, w)) = rig
                            .weights(v)
                            .and_then(|row| row.iter().find(|p| p.0 == self.bone_index))
                        {
                            marks.weights[v.index()] = w;
                        }
                    }
                }
            }
            let list = |n: usize, ids: &Ids| {
                let mut out = vec![false; n];
                ids.iter().for_each(|i| {
                    if let Some(o) = out.get_mut(*i as usize) {
                        *o = true;
                    }
                });
                out
            };
            // Sharp, seam and crease marks show while editing (G4.23).
            let mesh = model.mesh();
            if self.mode != Mode::Object && !mesh.marks.is_empty() {
                use bhippi_game::studio::{TAG_CREASE, TAG_SEAM, TAG_SHARP};
                marks.tags = vec![0; slots[1]];
                for (e, m) in mesh.marks.iter() {
                    if let Some(t) = marks.tags.get_mut(e.index()) {
                        *t = (u8::from(m.sharp) * TAG_SHARP)
                            | (u8::from(m.seam) * TAG_SEAM)
                            | (u8::from(m.crease > 0.0) * TAG_CREASE);
                    }
                }
            }
            let chosen = self.chosen.in_mode(self.mode);
            if !self.rig_open {
                marks.weights = self.soft_marks();
            }
            self.hidden_marks(&mut marks, slots);
            marks.vertices = list(slots[0], &chosen.vertices);
            if self.mode == Mode::Object {
                marks.edges = list(slots[1], &chosen.to(Kind::Edge, model.mesh()));
            } else {
                marks.edges = list(slots[1], &chosen.edges);
                marks.faces = list(slots[2], &chosen.faces);
            }
        }
        self.marks = Arc::new(marks);
        self.pivot = self
            .reach_of(&self.chosen.in_mode(self.mode))
            .map(|(lo, hi)| self.points.pivot.at(lo, hi));
        self.redraw_all(cx);
        cx.notify();
    }

    /// The points as shown: the mesh's, with the drags that are not
    /// commands yet.
    pub(super) fn reshape(&mut self) {
        // A rig bends the skin as posed (G5.2).
        if let Some(posed) = self.posed_shape() {
            self.shape = Some(posed);
            return;
        }
        self.shape = self.model.as_ref().map(|m| {
            let drags: Vec<Deform> =
                self.settling.iter().flatten().chain(&self.live).cloned().collect();
            m.geometry.shape(&drags)
        });
    }

    pub(super) fn set_kind(&mut self, mode: Mode, cx: &mut Context<Self>) {
        if self.mode == mode || self.press.is_some() {
            return;
        }
        if mode != Mode::Object {
            self.component = mode;
        }
        if self.mode == Mode::Object && mode != Mode::Object {
            // The part's faces were chosen as a whole, not one by one.
            self.chosen.faces.clear();
        } else if mode == Mode::Object
            && let Some(m) = &self.model
        {
            self.chosen.faces = self.chosen.in_mode(self.mode).parts(m.mesh());
        }
        self.mode = mode;
        self.looping = false;
        self.welding &= mode == Mode::Vertex;
        self.hot = None;
        self.hot_edge = None;
        self.remark(cx);
    }

    // ------------------------------------------------------------- tools

    pub(super) fn cut_loop(&mut self, edge: u32, fraction: f32, cx: &mut Context<Self>) {
        self.last = Some("loop");
        // G4.22: several loops, slid together.
        let loops = self.cut.loops;
        if loops > 1 {
            let slide = (fraction * 2. - 1.).clamp(-0.98, 0.98);
            let number = ("Slide", "", slide, (-0.98, 0.98), 0.004);
            let make = std::rc::Rc::new(move |x: f32| {
                let x = (x * 1e4).round() / 1e4;
                vec![format!("loop_cuts edge={edge} count={loops} slide={x}")]
            });
            return self.tool("Edge loops", Some(number), make, After::NewEdges, None, cx);
        }
        let number = ("Place", "", fraction, (0.01, 0.99), 0.004);
        let make = std::rc::Rc::new(move |x: f32| {
            vec![format!("loop_cut edge={edge} fraction={}", (x * 1e4).round() / 1e4)]
        });
        self.tool("Edge loop", Some(number), make, After::NewEdges, None, cx);
    }

    /// Target weld: `from` moves onto `to` and they become one.
    pub(super) fn weld(&mut self, from: u32, to: u32, cx: &mut Context<Self>) {
        let make = std::rc::Rc::new(move |_: f32| vec![format!("target_weld from={from} to={to}")]);
        self.tool("Target weld", None, make, After::Nothing, None, cx);
    }

    pub(super) fn set_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        self.manip_tool = tool;
        self.looping = false;
        self.welding = false;
        self.cut.tool = None;
        self.hot = None;
        self.hot_edge = None;
        cx.notify();
    }

    /// The manipulator at what is chosen; while it is dragged, where the
    /// drag has taken it.
    pub(super) fn manip(&self) -> Option<Manip> {
        if self.paint || self.looping || self.welding || self.manip_tool == Tool::Select {
            return None;
        }
        let axes = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
        let grip = self.press.as_ref().and_then(|p| p.grip.as_ref());
        let at = match grip {
            Some(g) => match g.change {
                Change::Move(by) => manip::add(g.manip.at, by),
                _ => g.manip.at,
            },
            None => self.pivot?,
        };
        Some(Manip { tool: self.manip_tool, at, axes, size: self.size, flat: false })
    }

    pub(super) fn held(&self) -> Option<Held> {
        let press = self.press.as_ref()?;
        let grip = press.grip.as_ref()?;
        let part = match press.doing {
            Doing::Handle(part) => part,
            _ => Part::Centre,
        };
        let degrees = match grip.change {
            Change::Turn { degrees, .. } => degrees,
            _ => 0.,
        };
        Some(Held { part, from: at(press.from), degrees })
    }

    /// What is dragged, in words, and where the pointer is.
    pub(super) fn drag_text(&self) -> Option<(String, Point<Pixels>)> {
        if let Some(shown) = self.pose_text() {
            return Some(shown);
        }
        let press = self.press.as_ref()?;
        if let (Doing::Loop, Some((_, t))) = (press.doing, self.hot_edge) {
            return Some((format!("{:.0} %", t * 100.), press.now));
        }
        let text = readout(press.grip.as_ref()?.change);
        if press.typed.is_active() {
            return Some((format!("{text}   ⌨ {}  (Enter)", press.typed.shown()), press.now));
        }
        Some((text, press.now))
    }

    pub(super) fn marquee(&self) -> Option<Bounds<Pixels>> {
        let p = self.press.as_ref().filter(|p| p.moved && p.doing == Doing::Box)?;
        let from = point(p.from.x.min(p.now.x), p.from.y.min(p.now.y));
        Some(Bounds::new(from, size((p.from.x - p.now.x).abs(), (p.from.y - p.now.y).abs())))
    }

    // ----------------------------------------------------------- picking

    /// Whether a rectangle takes what is hidden too: always when the model
    /// is drawn see-through, else as the user set it.
    pub(super) fn goes_through(&self, view: usize) -> bool {
        self.through || self.views[view].is_clear()
    }

    /// A window position in a view's picture.
    pub(super) fn pixel(&self, view: usize, p: Point<Pixels>) -> Option<V2> {
        let (_, scale) = self.area.get()?;
        let rect = self.rect_of(view)?;
        Some([f32::from(p.x - rect.origin.x) * scale, f32::from(p.y - rect.origin.y) * scale])
    }

    /// The component a click would take.
    pub(super) fn under(&self, view: usize, p: Point<Pixels>) -> Option<(Kind, u32)> {
        let (_, scale) = self.area.get()?;
        let at = self.pixel(view, p)?;
        let (model, shape) = (self.model.as_ref()?, self.shape.as_ref()?);
        let pane = &self.views[view];
        let frame = pane.frame.as_ref()?;
        // Without a surface in the way, what is behind can be clicked too.
        let through = pane.is_clear();
        let find = |kind, reach: f32| {
            let g = &model.geometry;
            pick::at(g, shape, at, reach * scale, kind, frame, through).map(|id| (kind, id))
        };
        let found = match self.mode {
            Mode::Object | Mode::Face => find(Kind::Face, 0.),
            Mode::Vertex => find(Kind::Vertex, REACH + 3.),
            Mode::Edge => find(Kind::Edge, REACH),
            Mode::Multi => find(Kind::Vertex, 7.)
                .or_else(|| find(Kind::Edge, 5.))
                .or_else(|| find(Kind::Face, 0.)),
        };
        points::visible(&self.points.hidden, found)
    }

    fn is_chosen(&self, (kind, id): (Kind, u32)) -> bool {
        self.chosen.kind(kind).contains(&id)
    }

    /// The edge a loop would go through, and where on it the pointer is.
    fn loop_at(&self, view: usize, p: Point<Pixels>, held: Option<u32>) -> Option<LoopAt> {
        let (_, scale) = self.area.get()?;
        let at = self.pixel(view, p)?;
        let (model, shape) = (self.model.as_ref()?, self.shape.as_ref()?);
        let frame = self.views[view].frame.as_ref()?;
        let edge = match held {
            Some(e) => e,
            None => {
                let reach = 26. * scale;
                let g = &model.geometry;
                pick::at(g, shape, at, reach, Kind::Edge, frame, false)?
            }
        };
        let (a, b) = model.mesh().edge_vertices(EdgeId(edge));
        let [a, b] = [a, b].map(|v| frame.camera.project(shape.pos[v.index()]));
        let (a, b) = (a?, b?);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let t = ((at[0] - a[0]) * dx + (at[1] - a[1]) * dy) / (dx * dx + dy * dy).max(1e-3);
        let t = t.clamp(0., 1.);
        // Even on screen is not even along an edge that runs away from us.
        let t = if frame.camera.flat { t } else { t * b[2] / ((1. - t) * a[2] + t * b[2]) };
        let t = if self.holds.step { (t * 10.).round() / 10. } else { t };
        Some((edge, t.clamp(0.02, 0.98)))
    }

    /// A click: one component, or with a double click what it belongs to.
    fn clicked(
        &mut self,
        view: usize,
        p: Point<Pixels>,
        how: How,
        double: bool,
        cx: &mut Context<Self>,
    ) {
        let found = self.under(view, p);
        let Some(model) = self.model.clone() else { return };
        let mesh = model.mesh();
        let Some((kind, id)) = found else {
            if how == How::Replace {
                self.put(Chosen::default());
                self.remark(cx);
            }
            return;
        };
        // Ctrl+click on what is not chosen: the shortest way to it (G4.25).
        if how == How::Remove
            && !double
            && self.mode != Mode::Object
            && !self.is_chosen((kind, id))
            && let Some(path) = self.pick_path(kind, id)
        {
            self.last_pick = Some((kind, id));
            How::Add.change(self.chosen.kind_mut(kind), path);
            return self.remark(cx);
        }
        let before = self.last_pick.replace((kind, id));
        let whole = |id| select::Chosen::one(Kind::Face, [id]).parts(mesh);
        let (ids, how): (Ids, How) = if self.mode == Mode::Object {
            (whole(id), how)
        } else if double {
            // The first of the two clicks has toggled it already.
            let how = if how == How::Toggle { How::Add } else { how };
            let last = self.before_double.take().or(before).filter(|b| b.0 == kind && b.1 != id);
            let ids = match (kind, last.filter(|_| how != How::Replace)) {
                (Kind::Edge, Some((_, from)))
                    if select::edge_rings(mesh, &[from].into()).contains(&id) =>
                {
                    select::edge_rings(mesh, &[id].into())
                }
                (Kind::Edge, _) => select::edge_loops(mesh, &[id].into()),
                (Kind::Face, Some((_, from))) => {
                    select::face_loop(mesh, from, id).unwrap_or_else(|| whole(id))
                }
                (Kind::Face, None) => whole(id),
                (Kind::Vertex, last) => {
                    let joined = last.and_then(|(_, from)| {
                        mesh.find_halfedge(VertexId(from), VertexId(id)).map(|h| h.edge().0)
                    });
                    match joined {
                        Some(e) => {
                            let row = select::edge_loops(mesh, &[e].into());
                            Chosen::one(Kind::Edge, row).points(mesh)
                        }
                        None => {
                            let part = Chosen::one(Kind::Vertex, [id]).parts(mesh);
                            Chosen::one(Kind::Face, part).points(mesh)
                        }
                    }
                }
            };
            (ids, how)
        } else {
            self.before_double = before;
            ([id].into(), how)
        };
        if how == How::Replace {
            self.put(Chosen::default());
        }
        how.change(self.chosen.kind_mut(kind), ids);
        self.remark(cx);
    }

    /// What the rectangle touches, in a view.
    fn boxed(&mut self, view: usize, rect: Bounds<Pixels>, how: How, cx: &mut Context<Self>) {
        let (Some(model), Some(shape)) = (self.model.clone(), self.shape.clone()) else { return };
        let Some(frame) = self.views[view].frame.clone() else { return };
        let end = rect.origin + point(rect.size.width, rect.size.height);
        let (Some(a), Some(b)) = (self.pixel(view, rect.origin), self.pixel(view, end)) else {
            return;
        };
        let rect = [a[0], a[1], b[0], b[1]];
        let seen = (!self.goes_through(view)).then_some(&*frame);
        let find = |kind| pick::in_rect(&model.geometry, &shape, &frame.camera, rect, kind, seen);
        let (kind, mut ids): (Kind, Ids) = match self.mode.kind() {
            Some(kind) => (kind, find(kind).into_iter().collect()),
            None => {
                // As in Maya: the kind chosen already, else vertices.
                let c = &self.chosen;
                let kind = if !c.vertices.is_empty() || (c.edges.is_empty() && c.faces.is_empty()) {
                    Kind::Vertex
                } else if !c.edges.is_empty() {
                    Kind::Edge
                } else {
                    Kind::Face
                };
                (kind, find(kind).into_iter().collect())
            }
        };
        ids.retain(|i| !self.points.hidden.hides(kind, *i));
        if self.mode == Mode::Object {
            ids = Chosen::one(Kind::Face, ids).parts(model.mesh());
        }
        if how == How::Replace {
            self.put(Chosen::default());
        }
        how.change(self.chosen.kind_mut(kind), ids);
        self.remark(cx);
    }

    // ------------------------------------------------------------- mouse

    pub(super) fn pressed(
        &mut self,
        e: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus);
        self.menu = None;
        self.pointer = e.position;
        let Some((view, rect)) = self.view_at(e.position) else { return };
        if self.active != view {
            self.active = view;
        }
        if self.press.is_some() {
            return;
        }
        let m = e.modifiers;
        if e.button == MouseButton::Right && self.pose_cancel(cx) {
            return;
        }
        if e.button == MouseButton::Left
            && !m.alt
            && !m.shift
            && !m.control
            && self.pose_press(view, e.position, cx)
        {
            return;
        }
        let doing = match e.button {
            MouseButton::Middle => Doing::Slide,
            MouseButton::Left if m.alt => Doing::Turn,
            MouseButton::Right if m.alt => Doing::Zoom,
            MouseButton::Right => {
                if !self.paint {
                    let menu = match (m.shift, m.control) {
                        (true, _) => self.shift_menu(),
                        (_, true) => self.convert_menu(),
                        _ => self.mode_menu(),
                    };
                    self.open_menu(menu, e.position, false, cx);
                }
                return;
            }
            MouseButton::Left if self.paint => return cx.notify(),
            MouseButton::Left if self.welding => match self.under(view, e.position) {
                Some((Kind::Vertex, id)) => Doing::Weld(id),
                _ => return,
            },
            MouseButton::Left if self.cut.tool.is_some() => {
                self.cut_press(view, e.position, m, cx);
                return;
            }
            MouseButton::Left if self.looping => match self.loop_at(view, e.position, None) {
                Some(found) => {
                    self.hot_edge = Some(found);
                    Doing::Loop
                }
                None => return,
            },
            MouseButton::Left => {
                let lens = self.camera(view).map(|(c, _)| lens(&c, rect));
                let part = self.manip().zip(lens).and_then(|(m, l)| m.hit(&l, at(e.position)));
                let on = || self.under(view, e.position).is_some_and(|u| self.is_chosen(u));
                match part {
                    Some(part) => Doing::Handle(part),
                    None if !m.shift && !m.control && self.manip_tool != Tool::Select && on() => {
                        Doing::Tweak
                    }
                    None => Doing::Box,
                }
            }
            _ => return,
        };
        self.hot = None;
        self.press = Some(Press {
            view,
            button: e.button,
            doing,
            from: e.position,
            now: e.position,
            eye: self.views[view].eye,
            moved: false,
            how: How::of(m.shift, m.control),
            double: e.click_count == 2,
            shift: m.shift,
            grip: None,
            strays: 0,
            typed: Typed::default(),
        });
        cx.notify();
    }

    /// The pointer moved with nothing held: what it is over lights up.
    pub(super) fn hovered(&mut self, p: Point<Pixels>, cx: &mut Context<Self>) {
        self.pointer = p;
        if self.press.is_some() || self.paint || self.marking.read(cx).is_open() {
            return;
        }
        let Some((view, rect)) = self.view_at(p) else { return };
        if self.cut.tool.is_some() {
            return self.cut_hover(view, p, cx);
        }
        if self.looping {
            let next = self.loop_at(view, p, None);
            if next != self.hot_edge {
                self.hot_edge = next;
                self.hot_view = view;
                cx.notify();
            }
            return;
        }
        let lens = self.camera(view).map(|(c, _)| lens(&c, rect));
        let part = self.manip().zip(lens).and_then(|(m, l)| m.hit(&l, at(p)));
        let hot = match part {
            Some(_) => None,
            None if self.mode == Mode::Object => None,
            None => self.under(view, p),
        };
        if (part, hot, view) != (self.hot_part, self.hot, self.hot_view) {
            (self.hot_part, self.hot, self.hot_view) = (part, hot, view);
            cx.notify();
        }
    }

    pub(super) fn left(&mut self, cx: &mut Context<Self>) {
        if self.hot.take().is_some() | self.hot_part.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn dragged(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.pose_drag.is_some() {
            return match e.pressed_button {
                Some(MouseButton::Left) => self.pose_move(e.position, cx),
                _ => self.pose_release(cx),
            };
        }
        let Some(press) = &mut self.press else { return };
        if e.pressed_button.is_some_and(|b| b != press.button) {
            return;
        }
        if e.pressed_button.is_none() {
            // Let go where the window did not hear of it. One or two such
            // moves can also come in the middle of a drag.
            press.strays += 1;
            if press.strays < 4 {
                return;
            }
            let now = press.now;
            return self.released(now, cx);
        }
        press.strays = 0;
        self.pointer = e.position;
        let last = std::mem::replace(&mut press.now, e.position);
        let (dx, dy) =
            (f32::from(e.position.x - press.from.x), f32::from(e.position.y - press.from.y));
        let started = press.moved;
        press.moved |= dx.hypot(dy) > SLOP;
        if !press.moved {
            return;
        }
        let (view, eye, doing) = (press.view, press.eye, press.doing);
        let Some(rect) = self.rect_of(view) else { return };
        let size = [f32::from(rect.size.width), f32::from(rect.size.height)];
        match doing {
            Doing::Turn | Doing::Slide | Doing::Zoom => {
                let pane = &mut self.views[view];
                pane.eye = eye;
                match doing {
                    Doing::Turn => pane.eye.turn(dx, dy),
                    Doing::Slide => pane.eye.slide(dx, dy, size),
                    _ => {
                        let p = self.press.as_ref().expect("held").from;
                        let on = [f32::from(p.x - rect.origin.x), f32::from(p.y - rect.origin.y)];
                        // Right and up come nearer, as in Maya.
                        pane.eye.zoom((-(dx - dy) * 0.006).exp(), on, size);
                    }
                }
                if last != e.position {
                    self.redraw(view, cx);
                }
            }
            Doing::Handle(_) | Doing::Tweak => {
                if !started {
                    self.grip(cx);
                }
                self.pull(cx);
            }
            Doing::Loop => {
                let held = self.hot_edge.map(|h| h.0);
                self.hot_edge = self.loop_at(view, e.position, held);
            }
            Doing::Weld(from) => {
                // The vertex it would be welded to lights up.
                self.hot = self.under(view, e.position).filter(|u| *u != (Kind::Vertex, from));
                self.hot_view = view;
            }
            Doing::Box => {}
        }
        cx.notify();
    }

    /// Takes hold of what is chosen. With Shift, faces are extruded first
    /// and their new tops are what is dragged (as in Maya).
    fn grip(&mut self, cx: &mut Context<Self>) {
        let Some(press) = &self.press else { return };
        let out = press.shift
            && self.manip_tool == Tool::Move
            && matches!(self.mode, Mode::Face | Mode::Object)
            && !self.chosen.faces.is_empty();
        if !out {
            return;
        }
        let make: super::acts::Make = if self.mode == Mode::Object {
            let line = format!("duplicate_faces faces={} by=[0, 0, 0]", listed(&self.chosen.faces));
            std::rc::Rc::new(move |_| vec![line.clone()])
        } else {
            let line = format!("extrude faces={} distance=0", listed(&self.chosen.faces));
            std::rc::Rc::new(move |_| vec![line.clone()])
        };
        let after = if self.mode == Mode::Object { After::NewFaces(0) } else { After::Faces };
        self.tool("Extrude", None, make, after, None, cx);
    }

    /// Moves what is held to where the pointer is.
    pub(super) fn pull(&mut self, cx: &mut Context<Self>) {
        // A tool is numbering the points afresh; it catches up after that.
        if self.renumbering && self.press.as_ref().is_some_and(|p| p.grip.is_none()) {
            return;
        }
        let Some((view, doing, from, now)) =
            self.press.as_ref().map(|p| (p.view, p.doing, p.from, p.now))
        else {
            return;
        };
        if self.press.as_ref().is_some_and(|p| p.grip.is_none()) {
            let points = self.model.as_ref().map(|m| {
                let chosen = self.chosen.in_mode(self.mode);
                Arc::new(chosen.points(m.mesh()).into_iter().collect::<Vec<u32>>())
            });
            let (Some(points), Some(mut manip), Some((camera, rect))) =
                (points, self.manip(), self.camera(view))
            else {
                return;
            };
            if doing == Doing::Tweak {
                manip.tool = Tool::Move;
            }
            let change = match manip.tool {
                Tool::Rotate => Change::Turn { axis: [0., 1., 0.], degrees: 0. },
                Tool::Scale => Change::Scale([1.; 3]),
                _ => Change::Move([0.; 3]),
            };
            let plan = self.soft_plan(&points);
            let grip = Grip { manip, lens: lens(&camera, rect), points, change, plan };
            if let Some(p) = &mut self.press {
                p.grip = Some(grip);
            }
        }
        let holds = self.holds;
        let step = self.grid_step().0;
        let Some(grip) = self.press.as_ref().and_then(|p| p.grip.as_ref()) else { return };
        let part = if let Doing::Handle(p) = doing { p } else { Part::Centre };
        let rounded = holds.step.then_some(match grip.manip.tool {
            Tool::Rotate => 15.,
            Tool::Scale => 0.1,
            _ => step,
        });
        let mut change = grip.manip.drag(&grip.lens, part, at(from), at(now), rounded);
        if let (Change::Turn { degrees, .. }, Change::Turn { degrees: last, .. }) =
            (&mut change, grip.change)
        {
            // On past half a turn instead of jumping back.
            *degrees += ((last - *degrees) / 360.).round() * 360.;
        }
        if let Change::Move(by) = change
            && let Some(to) = self.snap_to()
        {
            change = Change::Move(self.snapped(grip, part, by, now, view, to));
        }
        if let Some(typed) = self.press.as_ref().map(|p| &p.typed).filter(|t| t.is_active()) {
            change = typed_change(change, typed, part);
        }
        let to = matrix(change, grip.manip.at);
        let live = match &grip.plan {
            Some(plan) => moving::soft_drags(plan, to),
            None => vec![Deform { vertices: grip.points.clone(), to, weights: None }],
        };
        if let Some(g) = self.press.as_mut().and_then(|p| p.grip.as_mut()) {
            g.change = change;
        }
        self.live = live;
        self.reshape();
        self.redraw_all(cx);
    }

    /// A move that ends on the grid or on another vertex, along the handle
    /// held.
    fn snapped(
        &self,
        grip: &Grip,
        part: Part,
        by: V3,
        now: Point<Pixels>,
        view: usize,
        to: SnapTo,
    ) -> V3 {
        let from = grip.manip.at;
        let allowed = |k: usize| match part {
            Part::Axis(a) => k == a,
            Part::Plane(a) => k != a,
            // In a flat view the depth stays.
            _ => grip.lens.ortho_height == 0. || grip.lens.forward[k].abs() < 0.5,
        };
        let goal = if to == SnapTo::Edge {
            match self.on_edge(&grip.lens, at(now), &grip.points) {
                Some(p) => p,
                None => return by,
            }
        } else if to == SnapTo::Face {
            match self.on_face(view, now, &grip.points) {
                Some(p) => p,
                None => return by,
            }
        } else if to == SnapTo::Vertex {
            let place = at(now);
            let moved: std::collections::HashSet<u32> = grip.points.iter().copied().collect();
            let (Some(model), Some(shape)) = (&self.model, &self.shape) else { return by };
            let near = model
                .geometry
                .vertices
                .iter()
                .filter(|v| !moved.contains(v) && !self.points.hidden.vertices.contains(v))
                .filter_map(|v| {
                    let p = shape.pos[*v as usize];
                    let q = grip.lens.project(p)?;
                    let away = (q[0] - place[0]).hypot(q[1] - place[1]);
                    (away < 28.).then_some((away, p))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let Some((_, p)) = near else { return by };
            p
        } else {
            let step = self.grid_step().0;
            manip::add(from, by).map(|c| (c / step).round() * step)
        };
        std::array::from_fn(|k| if allowed(k) { goal[k] - from[k] } else { 0. })
    }

    pub(super) fn released(&mut self, p: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(press) = self.press.take() else { return };
        let view = press.view;
        // A number is being typed: the drag waits for Enter or Esc.
        if press.typed.is_active() && press.grip.is_some() {
            self.press = Some(press);
            return cx.notify();
        }
        match press.doing {
            // Alt+double click: the edge ring (G4.25).
            Doing::Turn if !press.moved && press.double => {
                self.redraw(view, cx);
                self.pick_ring(view, p, press.how, cx);
            }
            Doing::Turn | Doing::Slide | Doing::Zoom => self.redraw(view, cx),
            Doing::Loop => {
                if let Some((edge, t)) = self.hot_edge.take() {
                    self.cut_loop(edge, t, cx);
                }
            }
            Doing::Weld(from) => {
                self.hot = None;
                match self.under(view, p) {
                    Some((Kind::Vertex, to)) if to != from => self.weld(from, to, cx),
                    _ => self.say("Let go over another vertex to weld onto it", cx),
                }
            }
            Doing::Box if press.moved => {
                let from = point(press.from.x.min(p.x), press.from.y.min(p.y));
                let rect =
                    Bounds::new(from, size((press.from.x - p.x).abs(), (press.from.y - p.y).abs()));
                self.boxed(view, rect, press.how, cx);
            }
            Doing::Handle(_) | Doing::Tweak if press.moved => self.drop_grip(press.grip, cx),
            Doing::Handle(_) => {}
            Doing::Box | Doing::Tweak => self.clicked(view, p, press.how, press.double, cx),
        }
        cx.notify();
    }

    /// The end of a drag: one command. Until it has run, the points stay
    /// shown where they were let go.
    fn drop_grip(&mut self, grip: Option<Grip>, cx: &mut Context<Self>) {
        let live = std::mem::take(&mut self.live);
        let Some(grip) = grip.filter(|_| !live.is_empty()) else { return self.redraw_all(cx) };
        let points: Vec<String> = grip.points.iter().map(u32::to_string).collect();
        let line = command(grip.change, grip.manip.at, &format!("[{}]", points.join(", ")))
            .map(|l| self.soft_line(l));
        let Some(line) = line else {
            self.reshape();
            return self.redraw_all(cx);
        };
        self.settling.push_back(live);
        self.reshape();
        self.remark(cx);
        self.moved_points(line, cx);
    }

    /// Gives a drag up.
    fn cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(press) = self.press.take() {
            if matches!(press.doing, Doing::Turn | Doing::Slide | Doing::Zoom) {
                self.views[press.view].eye = press.eye;
            }
            self.live.clear();
            self.reshape();
            self.redraw_all(cx);
            cx.notify();
        }
    }

    pub(super) fn wheel(&mut self, e: &ScrollWheelEvent, cx: &mut Context<Self>) {
        if self.cut_wheel(e, cx) {
            return;
        }
        let Some((view, rect)) = self.view_at(e.position) else { return };
        let lines = f32::from(e.delta.pixel_delta(px(20.)).y) / 20.;
        // While dragging with soft selection, or with B held: the radius.
        let dragging = self.press.as_ref().is_some_and(Press::holds);
        if self.points.soft && (dragging || self.points.b_down.is_some()) {
            self.size_radius(lines, cx);
            if dragging {
                let points =
                    self.press.as_ref().and_then(|p| p.grip.as_ref()).map(|g| g.points.clone());
                let plan = points.and_then(|p| self.soft_plan(&p));
                if let Some(g) = self.press.as_mut().and_then(|p| p.grip.as_mut()) {
                    g.plan = plan;
                }
                self.pull(cx);
            } else {
                self.remark(cx);
            }
            return;
        }
        let on = [f32::from(e.position.x - rect.origin.x), f32::from(e.position.y - rect.origin.y)];
        let size = [f32::from(rect.size.width), f32::from(rect.size.height)];
        self.views[view].eye.zoom(0.9f32.powf(lines), on, size);
        self.wheeled = Some(Instant::now());
        self.hot = None;
        self.redraw(view, cx);
        cx.notify();
    }

    // -------------------------------------------------------------- keys

    /// Maya's keys. True when the key was one.
    pub(super) fn key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let key = e.keystroke.key.to_ascii_lowercase();
        let m = e.keystroke.modifiers;
        let ctrl = m.control || m.platform;
        // Only these repeat while held.
        if e.is_held
            && !matches!(key.as_str(), "+" | "=" | "-" | "_" | "left" | "right" | "up" | "down")
        {
            return true;
        }
        // A number typed during a drag (G4.24).
        if self.press.as_ref().is_some_and(Press::holds) && !ctrl {
            if key == "enter" && self.press.as_ref().is_some_and(|p| p.typed.is_active()) {
                let grip = self.press.take().and_then(|p| p.grip);
                self.drop_grip(grip, cx);
                cx.notify();
                return true;
            }
            let typing = self.press.as_mut().is_some_and(|p| p.typed.key(&key));
            if typing {
                self.pull(cx);
                cx.notify();
                return true;
            }
        }
        // Esc closes an open marking menu and nothing else (found by hand
        // 2026-12-19: it cleared the choice and left the menu up).
        if key == "escape" && self.marking.read(cx).is_open() {
            self.marking.update(cx, |m, cx| m.close(cx));
            cx.notify();
            return true;
        }
        if self.press.is_none() && self.cut_key(&key, m, cx) {
            return true;
        }
        match (key.as_str(), ctrl) {
            ("z", _) if m.shift => self.redo(cx),
            ("y", true) => self.redo(cx),
            ("z", _) => self.undo(cx),
            ("space", _) => self.space_down(cx),
            (":", false) => self.toggle_typing(cx),
            (";", false) if m.shift => self.toggle_typing(cx),
            ("f", false) => self.frame(false, m.shift, cx),
            ("a", false) => self.frame(true, m.shift, cx),
            ("5", false) if m.alt => self.toggle_wire(cx),
            ("escape", _) if self.pose_drag.is_some() => {
                self.pose_cancel(cx);
            }
            ("escape", _) if self.press.is_some() => self.cancel(cx),
            (digit @ ("4" | "5" | "6" | "7" | "8"), false) => {
                if let Some(s) = SHADINGS.into_iter().find(|s| s.3 == digit) {
                    self.set_shading(s.0, cx);
                }
            }
            _ if self.paint => return false,
            ("escape", _) if self.looping => self.set_tool(self.manip_tool, cx),
            ("escape", _) if self.welding => {
                self.welding = false;
                cx.notify();
            }
            ("escape", _) => self.act("none", cx),
            ("a", true) if m.shift => self.act("all", cx),
            ("i", true) if m.shift => self.act("invert", cx),
            ("d", true) => self.act("duplicate", cx),
            ("d", false) if m.alt => self.act("none", cx),
            ("e", true) => self.act("key-extrude", cx),
            ("b", true) => self.act("key-bevel", cx),
            ("f9", true) => self.act("to-vertices", cx),
            ("f10", true) => self.act("to-edges", cx),
            ("f11", true) => self.act("to-faces", cx),
            (_, true) => return false,
            ("q", _) => self.set_tool(Tool::Select, cx),
            ("w", _) => self.set_tool(Tool::Move, cx),
            ("e", _) => self.set_tool(Tool::Rotate, cx),
            ("r", _) => self.set_tool(Tool::Scale, cx),
            ("f7", _) => self.act("mode-multi", cx),
            ("tab" | "f8" | "1" | "2" | "3" | "f9" | "f10" | "f11", false)
                if !m.shift && !m.alt =>
            {
                if let Some(mode) = selection_key(&key, self.mode, self.component) {
                    self.set_kind(mode, cx);
                }
            }
            (">", _) => self.act("grow", cx),
            ("<", _) => self.act("shrink", cx),
            (".", _) if m.shift => self.act("grow", cx),
            (",", _) if m.shift => self.act("shrink", cx),
            ("+" | "=", _) => self.resize(1.15, cx),
            ("-" | "_", _) => self.resize(1. / 1.15, cx),
            ("g", _) => {
                if let Some(last) = self.last {
                    self.act(last, cx);
                }
            }
            ("delete" | "backspace", _) => self.act("delete", cx),
            ("h", _) if m.alt => self.act("reveal", cx),
            ("h", _) if m.shift => self.act("hide-rest", cx),
            ("h", _) => self.act("hide", cx),
            ("l", _) => self.pick_linked(m.shift, cx),
            ("b", _) => {
                self.points.b_down = Some(Instant::now());
                self.points.b_wheeled = false;
            }
            ("x", _) => self.hold(|h| h.grid = true, cx),
            ("v", _) => self.hold(|h| h.vertex = true, cx),
            ("c", _) => self.hold(|h| h.edge = true, cx),
            ("j", _) => self.hold(|h| h.step = true, cx),
            ("left" | "right" | "up" | "down", _) => self.nudge(&key, cx),
            _ => return false,
        }
        true
    }

    pub(super) fn key_up(&mut self, key: &str, cx: &mut Context<Self>) {
        match key.to_ascii_lowercase().as_str() {
            "x" => self.hold(|h| h.grid = false, cx),
            "v" => self.hold(|h| h.vertex = false, cx),
            "c" => self.hold(|h| h.edge = false, cx),
            "j" => self.hold(|h| h.step = false, cx),
            "b" => {
                // A tap switches soft selection; held, the wheel sized it.
                let tap = self.points.b_down.take().is_some_and(|t| t.elapsed() < TAP);
                if tap && !std::mem::take(&mut self.points.b_wheeled) {
                    self.toggle_soft(cx);
                }
            }
            "space" => {
                let Some(since) = self.space.take() else { return };
                if std::mem::take(&mut self.space_menu) {
                    let at = self.pointer;
                    self.marking.update(cx, |m, cx| m.released(at, cx));
                } else if since.elapsed() < TAP {
                    self.toggle_quad(cx);
                }
            }
            _ => {}
        }
    }

    fn hold(&mut self, set: impl Fn(&mut Holds), cx: &mut Context<Self>) {
        let before = self.holds;
        set(&mut self.holds);
        if before != self.holds && self.press.as_ref().is_some_and(|p| p.grip.is_some()) {
            // Snaps at once, without waiting for the pointer.
            self.pull(cx);
        }
        cx.notify();
    }

    fn resize(&mut self, by: f32, cx: &mut Context<Self>) {
        self.size = (self.size * by).clamp(manip::SIZE * 0.5, manip::SIZE * 2.2);
        cx.notify();
    }

    /// One pixel along the view's axis nearest to the arrow.
    fn nudge(&mut self, key: &str, cx: &mut Context<Self>) {
        if self.editing {
            return;
        }
        let Some((pivot, (camera, _))) = self.pivot.zip(self.camera(self.active)) else { return };
        let Some(model) = &self.model else { return };
        let (way, sign) = match key {
            "left" => (camera.right, -1.),
            "right" => (camera.right, 1.),
            "up" => (camera.up, 1.),
            _ => (camera.up, -1.),
        };
        let k = (0..3).max_by(|a, b| way[*a].abs().total_cmp(&way[*b].abs())).unwrap_or(0);
        let mut by = [0.; 3];
        by[k] = sign * way[k].signum() * self.grid_step().0 * 0.1;
        let points = listed(&self.chosen.in_mode(self.mode).points(model.mesh()));
        if let Some(line) = command(Change::Move(by), pivot, &points) {
            let line = self.soft_line(line);
            self.moved_points(line, cx);
        }
    }

    /// Held, Space shows the views' menu until it is let go; a tap switches
    /// between one view and four.
    fn space_down(&mut self, cx: &mut Context<Self>) {
        let since = Instant::now();
        self.space = Some(since);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TAP).await;
            let _ = this.update(cx, |this, cx| {
                if this.space == Some(since) && this.view_at(this.pointer).is_some() {
                    if let Some((view, _)) = this.view_at(this.pointer) {
                        this.active = view;
                    }
                    this.space_menu = true;
                    let (menu, at) = (this.view_menu(), this.pointer);
                    this.open_menu(menu, at, false, cx);
                }
            });
        })
        .detach();
    }

    /// Alt+double click: the ring of edges across the one under the pointer.
    fn pick_ring(&mut self, view: usize, p: Point<Pixels>, how: How, cx: &mut Context<Self>) {
        if !matches!(self.mode, Mode::Edge | Mode::Multi) {
            return;
        }
        let Some(model) = self.model.clone() else { return };
        let Some((Kind::Edge, id)) = self.under(view, p) else { return };
        let ring = select::edge_rings(model.mesh(), &[id].into());
        let how = if how == How::Replace { How::Replace } else { How::Add };
        if how == How::Replace {
            self.put(Chosen::default());
        }
        how.change(&mut self.chosen.edges, ring);
        self.last_pick = Some((Kind::Edge, id));
        self.remark(cx);
    }

    // -------------------------------------------------------------- dial

    /// Another value for the tool that just ran.
    pub(super) fn turn_dial(&mut self, value: f32, cx: &mut Context<Self>) {
        let Some(d) = &mut self.dial else { return };
        let value = value.clamp(d.range.0, d.range.1);
        let value = (value * 1e4).round() / 1e4;
        if value == d.value {
            return;
        }
        d.value = value;
        cx.notify();
        if self.editing {
            d.wanted = Some(value);
        } else {
            self.run_dial(cx);
        }
    }

    /// Another value for the tool's second number (bridge loops' twist).
    pub(super) fn turn_second(&mut self, value: f32, cx: &mut Context<Self>) {
        let Some(d) = &mut self.dial else { return };
        let Some(second) = &d.second else { return };
        let value = value.round().clamp(second.range.0, second.range.1);
        if value == second.value.get() {
            return;
        }
        second.value.set(value);
        cx.notify();
        if self.editing {
            d.wanted = Some(d.value);
        } else {
            self.run_dial(cx);
        }
    }

    /// The number is let go.
    pub(super) fn drop_dial(&mut self, cx: &mut Context<Self>) {
        if self.dial.as_mut().is_some_and(|d| d.held.take().is_some()) {
            self.redraw_all(cx);
            cx.notify();
        }
    }

    /// Draws the views that were laid out at another size, or never drawn.
    pub(super) fn keep_up(&mut self, cx: &mut Context<Self>) {
        let Some((_, scale)) = self.area.get() else { return };
        for (i, rect) in self.rects() {
            let pane = &self.views[i];
            let side = |v: Pixels| ((f32::from(v) * scale).round() as u32).clamp(1, 4096);
            if pane.asked != [side(rect.size.width), side(rect.size.height)] {
                self.redraw(i, cx);
            }
        }
    }
}

/// A typed number in place of the mouse's amount: along the typed axis,
/// else the handle's (X when there is none). Turns are degrees, scales a
/// factor.
fn typed_change(change: Change, typed: &Typed, part: Part) -> Change {
    let Some(v) = typed.value() else { return change };
    let axis = typed.axis.or(match part {
        Part::Axis(a) => Some(a),
        _ => None,
    });
    let unit = |k: usize| {
        let mut u = [0.; 3];
        u[k] = 1.;
        u
    };
    match change {
        Change::Move(_) => {
            let mut by = [0.; 3];
            by[axis.unwrap_or(0)] = v;
            Change::Move(by)
        }
        Change::Turn { axis: was, .. } => Change::Turn { axis: axis.map_or(was, unit), degrees: v },
        Change::Scale(_) => match axis {
            Some(k) => {
                let mut by = [1.; 3];
                by[k] = v;
                Change::Scale(by)
            }
            None => Change::Scale([v; 3]),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drag_is_the_same_as_matrix_and_as_command() {
        let pivot = [0.5, 1., -0.25];
        let p = [1.25, 2., 0.5];
        for change in [
            Change::Move([0.3, -0.2, 0.75]),
            Change::Turn { axis: manip::norm([1., 2., -0.5]), degrees: 40. },
            Change::Scale([2., 0.5, 1.25]),
        ] {
            let shown =
                Deform { vertices: Arc::new(vec![0]), to: matrix(change, pivot), weights: None }
                    .apply(p);
            let mut mesh = geom::Mesh::new();
            mesh.add_vertex(modelling(p));
            let line = command(change, pivot, "[0]").unwrap();
            geom::Command::parse(&line).unwrap().apply(&mut mesh).unwrap();
            let ran = mesh.position(VertexId(0)).unwrap();
            let want = modelling(shown);
            for k in 0..3 {
                assert!((ran[k] - want[k]).abs() < 1e-3, "{change:?}: {ran:?} {want:?}");
            }
        }
        assert_eq!(command(Change::Move([0.; 3]), pivot, "[0]"), None);
        assert_eq!(command(Change::Scale([1.; 3]), pivot, "[0]"), None);
    }

    #[test]
    fn the_manipulator_sees_what_the_picture_shows() {
        let rect = Bounds::new(point(px(40.), px(30.)), size(px(700.), px(420.)));
        for side in Side::ALL {
            let c = Eye::new(side).camera([700., 420.]);
            let l = lens(&c, rect);
            let p = [0.2, -0.1, 0.3];
            let (a, b) = (c.project(p).unwrap(), l.project(p).unwrap());
            assert!((a[0] + 40. - b[0]).abs() < 0.05 && (a[1] + 30. - b[1]).abs() < 0.05);
        }
    }

    #[test]
    fn typed_numbers_replace_the_mouse() {
        let mut t = Typed::default();
        for k in ["2", "x"] {
            t.key(k);
        }
        let moved = typed_change(Change::Move([0.3, 0.1, 0.]), &t, Part::Centre);
        assert_eq!(moved, Change::Move([2., 0., 0.]));
        let mut t = Typed::default();
        t.key("4");
        t.key("5");
        let turned =
            typed_change(Change::Turn { axis: [0., 1., 0.], degrees: 3. }, &t, Part::Axis(2));
        assert_eq!(turned, Change::Turn { axis: [0., 0., 1.], degrees: 45. });
        let mut t = Typed::default();
        t.key("2");
        assert_eq!(typed_change(Change::Scale([1.2; 3]), &t, Part::Centre), Change::Scale([2.; 3]));
    }

    #[test]
    fn a_drag_reads_plainly() {
        assert_eq!(readout(Change::Move([0.25, 0., -1.])), "X +0.250   Z -1.000 m");
        assert_eq!(readout(Change::Turn { axis: [0., 1., 0.], degrees: 45. }), "+45.0°");
        assert_eq!(readout(Change::Scale([1.5; 3])), "× 1.500");
        assert_eq!(readout(Change::Scale([1., 2., 1.])), "Y × 2.000");
    }
}
