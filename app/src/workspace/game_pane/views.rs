//! Looking and pointing in the stopped scene, as in Maya: one view or four
//! (top, perspective, front, side; Space changes between them), shading by
//! view, selecting with a click or a rectangle, dragging an object by its
//! body, the marking menus, and the keys. The player draws; this says what
//! to draw and follows its cameras.
mod phone;

use super::super::manip::{Lens, SIZE, Tool};
use super::*;
use bhippi_engine::control::{Create, SelectMode, Shading, ViewCamera, ViewKind, ViewState};
use bhippi_engine::inspect::Change;
use bhippi_engine::world::StableId;
use bhippi_ui::marking::{self, Mark, MarkMenu, MarkRow, Marked, MarkingMenu};
use gpui::{Modifiers, Point, SharedString};

/// The four views in the order they lie: top left, top right, bottom left,
/// bottom right.
const KINDS: [ViewKind; 4] = [ViewKind::Top, ViewKind::Persp, ViewKind::Front, ViewKind::Side];
/// A press that moved less than this is a click.
const SLOP: f32 = 4.;
/// Space or the right button held shorter than this is a tap.
const TAP: Duration = Duration::from_millis(260);

pub(super) const SHADINGS: [(Shading, Icon, &str, &str); 5] = [
    (Shading::Wire, Icon::Wireframe, "Wireframe", "4"),
    (Shading::Solid, Icon::ShadeSolid, "Solid", "5"),
    (Shading::Textured, Icon::ShadeTextured, "Textured", "6"),
    (Shading::Lit, Icon::Sun, "Lit, as in the game", "7"),
    (Shading::Xray, Icon::XRay, "X-ray", "8"),
];

const SHAPES: [(&str, &str, Icon, Create); 14] = [
    ("cube", "Cube", Icon::Cube, Create::Cube),
    ("sphere", "Sphere", Icon::Sphere, Create::Sphere),
    ("cylinder", "Cylinder", Icon::Cylinder, Create::Cylinder),
    ("cone", "Cone", Icon::Cone, Create::Cone),
    ("plane", "Plane", Icon::PlaneMesh, Create::Plane),
    ("torus", "Torus", Icon::Torus, Create::Torus),
    ("disc", "Disc", Icon::Disc, Create::Disc),
    ("pipe", "Pipe", Icon::Pipe, Create::Pipe),
    ("capsule", "Capsule", Icon::Capsule, Create::Capsule),
    ("sun", "Sunlight", Icon::Sun, Create::DirectionalLight),
    ("point", "Point light", Icon::LightPoint, Create::PointLight),
    ("spot", "Spot light", Icon::LightSpot, Create::SpotLight),
    ("camera", "Camera", Icon::Camera, Create::Camera),
    ("empty", "Empty object", Icon::AxisUp, Create::Empty),
];

fn shape(id: &str) -> Mark {
    let (id, label, glyph, _) = SHAPES.into_iter().find(|s| s.0 == id).expect("a known shape");
    Mark::new(format!("make-{id}"), label, glyph)
}

fn kind_name(kind: ViewKind) -> &'static str {
    match kind {
        ViewKind::Persp => "persp",
        ViewKind::Top => "top",
        ViewKind::Front => "front",
        ViewKind::Side => "side",
    }
}

/// The left button went down on the picture and means nothing yet.
struct Press {
    at: Point<Pixels>,
    now: Point<Pixels>,
    pixel: [u32; 2],
    mode: SelectMode,
    /// What was under it, once the player said.
    under: Option<Option<StableId>>,
    /// Drawing a rectangle.
    boxed: bool,
}

/// What to select once the tree is here.
#[derive(Clone, Copy, PartialEq)]
enum FromTree {
    All,
    Invert,
    /// From the selected object to one beside it: `up` the parent, `down`
    /// the first child, `left` and `right` the siblings.
    Walk(Walk),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Walk {
    Up,
    Down,
    Left,
    Right,
}

/// The row one step from row `at`, by the rows' depths.
fn walked(depths: &[u32], at: usize, step: Walk) -> Option<usize> {
    let own = *depths.get(at)?;
    let sibling = |mut rest: Box<dyn Iterator<Item = usize> + '_>| {
        rest.find(|i| depths[*i] <= own).filter(|i| depths[*i] == own)
    };
    match step {
        Walk::Up => (0..at).rev().find(|i| depths[*i] < own),
        Walk::Down => depths.get(at + 1).filter(|d| **d > own).map(|_| at + 1),
        Walk::Left => sibling(Box::new((0..at).rev())),
        Walk::Right => sibling(Box::new(at + 1..depths.len())),
    }
}

pub(super) struct Views {
    states: [ViewState; 4],
    pub(super) quad: bool,
    /// There were four before one of them filled the window.
    quad_before: bool,
    /// In `KINDS`.
    active: usize,
    cameras: Vec<ViewCamera>,
    press: Option<Press>,
    /// The right button went down: for a tap, the menu.
    right: Option<(Point<Pixels>, Instant)>,
    /// Alt and the right button: dolly.
    dolly: bool,
    space: Option<Instant>,
    /// Space was held for the views' menu.
    space_menu: bool,
    pub(super) pointer: Point<Pixels>,
    menu: Option<Entity<MarkingMenu>>,
    /// Where the menu was opened, for what it makes.
    menu_pixel: Option<[u32; 2]>,
    /// What G does again.
    last: Option<SharedString>,
    /// Waiting for the tree, to select from it.
    select_after: Option<FromTree>,
}

impl Default for Views {
    fn default() -> Self {
        // Solid: a forest in wireframe is one bright patch.
        let flat = |kind| ViewState { kind, shading: Shading::Solid, wire_over: false, grid: true };
        Self {
            states: [
                flat(ViewKind::Top),
                ViewState::default(),
                flat(ViewKind::Front),
                flat(ViewKind::Side),
            ],
            quad: false,
            quad_before: false,
            active: 1,
            cameras: Vec::new(),
            press: None,
            right: None,
            dolly: false,
            space: None,
            space_menu: false,
            pointer: Default::default(),
            menu: None,
            menu_pixel: None,
            last: None,
            select_after: None,
        }
    }
}

impl Views {
    /// The views shown, as places in `KINDS`.
    fn shown(&self) -> Vec<usize> {
        if self.quad { vec![0, 1, 2, 3] } else { vec![self.active] }
    }

    /// The picture is the game's own, not a working view.
    pub(super) fn as_played(&self) -> bool {
        let s = self.state();
        !self.quad && s.kind == ViewKind::Persp && s.shading == Shading::Lit && !s.wire_over
    }

    fn command(&self) -> Command {
        let shown = self.shown();
        let active = shown.iter().position(|k| *k == self.active).unwrap_or(0);
        Command::Views { views: shown.iter().map(|k| self.states[*k]).collect(), active }
    }

    /// The view the keys and buttons act on.
    pub(super) fn state(&self) -> ViewState {
        self.states[self.active]
    }
}

fn mode_of(m: Modifiers) -> SelectMode {
    match (m.shift, m.control || m.platform) {
        (true, true) => SelectMode::Add,
        (true, false) => SelectMode::Toggle,
        (false, true) => SelectMode::Remove,
        _ => SelectMode::Replace,
    }
}

fn far(a: Point<Pixels>, b: Point<Pixels>) -> bool {
    f32::from(a.x - b.x).hypot(f32::from(a.y - b.y)) >= SLOP
}

impl GamePane {
    // ---------------------------------------------------------- cameras

    /// The editor's views belong to a stopped scene in three dimensions.
    pub(super) fn looking_around(&self) -> bool {
        self.run == Run::Stopped && !self.standalone
    }

    pub(super) fn send_views(&mut self, cx: &mut Context<Self>) {
        if !self.standalone && self.loaded {
            let command = self.views.command();
            self.send(command, cx);
        }
        cx.notify();
    }

    pub(super) fn cameras_came(&mut self, cameras: Vec<ViewCamera>, cx: &mut Context<Self>) {
        self.views.cameras = cameras;
        cx.notify();
    }

    /// A view's camera over its part of the window.
    pub(super) fn lens(&self, view: usize) -> Option<Lens> {
        let c = self.views.cameras.get(view)?;
        let (area, scale) = self.area.get()?;
        let ([ox, oy], _) = self.picture_frame()?;
        let (_, w, h) = self.displayed?;
        let (w, h) = (w as f32 / scale, h as f32 / scale);
        let [x, y, vw, vh] = c.rect;
        Some(Lens {
            right: c.right,
            up: c.up,
            forward: c.forward,
            position: c.position,
            ortho_height: c.ortho_height,
            fov: c.fov,
            rect: [
                f32::from(area.origin.x) + ox + x * w,
                f32::from(area.origin.y) + oy + y * h,
                vw * w,
                vh * h,
            ],
        })
    }

    pub(super) fn lenses(&self) -> Vec<Lens> {
        (0..self.views.cameras.len()).filter_map(|n| self.lens(n)).collect()
    }

    pub(super) fn active_lens(&self) -> Option<Lens> {
        let n = self.views.shown().iter().position(|k| *k == self.views.active)?;
        self.lens(n)
    }

    pub(super) fn lens_at(&self, at: Point<Pixels>) -> Option<(usize, Lens)> {
        let at = [f32::from(at.x), f32::from(at.y)];
        self.lenses().into_iter().enumerate().find(|(_, l)| l.contains(at))
    }

    /// The pixel of the picture under the pointer, with its sequence.
    pub(super) fn pixel_at(&self, at: Point<Pixels>) -> Option<([u32; 2], u64)> {
        let (sequence, w, h) = self.displayed?;
        if self.sent_size != Some((w, h)) {
            return None;
        }
        let (x, y) = Self::to_frame(self.viewport()?, at, Some((w, h)))?;
        Some(([x as u32, y as u32], sequence))
    }

    /// The view under the pointer (as sent), and it becomes the active one.
    fn enter_view(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) -> usize {
        let Some((n, _)) = self.lens_at(at) else { return 0 };
        if let Some(kind) = self.views.shown().get(n).copied()
            && kind != self.views.active
        {
            self.views.active = kind;
            self.send_views(cx);
        }
        n
    }

    /// The view under the pointer looks along the axes.
    fn is_flat_view(&self, view: usize) -> bool {
        self.views.cameras.get(view).is_some_and(|c| c.ortho_height > 0.)
    }

    /// One view fills the pane, or all four show.
    pub(super) fn toggle_quad(&mut self, cx: &mut Context<Self>) {
        self.views.quad ^= true;
        self.send_views(cx);
    }

    /// Filling the window from four views shows the one under the pointer;
    /// coming back shows the four again.
    pub(super) fn fill_view(&mut self, full: bool, cx: &mut Context<Self>) {
        if full {
            self.views.quad_before = false;
            let at = self.views.pointer;
            if self.views.quad && self.looking_around() && self.lens_at(at).is_some() {
                self.enter_view(at, cx);
                self.views.quad_before = true;
                self.toggle_quad(cx);
            }
        } else if std::mem::take(&mut self.views.quad_before) && !self.views.quad {
            self.toggle_quad(cx);
        }
    }

    fn show_view(&mut self, kind: ViewKind, cx: &mut Context<Self>) {
        self.views.active = KINDS.iter().position(|k| *k == kind).unwrap_or(1);
        self.views.quad = false;
        self.send_views(cx);
    }

    pub(super) fn set_shading(&mut self, shading: Shading, cx: &mut Context<Self>) {
        let active = self.views.active;
        self.views.states[active].shading = shading;
        self.send_views(cx);
    }

    pub(super) fn toggle_wire(&mut self, cx: &mut Context<Self>) {
        let active = self.views.active;
        self.views.states[active].wire_over ^= true;
        self.send_views(cx);
    }

    pub(super) fn toggle_grid(&mut self, cx: &mut Context<Self>) {
        let active = self.views.active;
        self.views.states[active].grid ^= true;
        self.send_views(cx);
    }

    fn frame_view(&mut self, all: bool, every: bool, cx: &mut Context<Self>) {
        let view = (!every).then(|| self.lens_at(self.views.pointer).map_or(0, |v| v.0));
        self.send(Command::SceneFrame { all, view }, cx);
    }

    fn navigate(
        &mut self,
        view: usize,
        turn: [f32; 2],
        travel: [f32; 3],
        orbit: bool,
        cx: &mut Context<Self>,
    ) {
        self.send(Command::Navigate { turn, travel, orbit, view, zoom: 1., at: None }, cx);
    }

    /// `by` under 1 goes nearer, towards the pointer.
    fn zoom(&mut self, by: f32, at: Point<Pixels>, cx: &mut Context<Self>) {
        let (Some(([x, y], _)), Some((_, w, h))) = (self.pixel_at(at), self.displayed) else {
            return;
        };
        let view = self.lens_at(at).map_or(0, |v| v.0);
        let at = Some([x as f32 / w as f32, y as f32 / h as f32]);
        let (turn, travel) = ([0.; 2], [0.; 3]);
        self.send(Command::Navigate { turn, travel, orbit: false, view, zoom: by, at }, cx);
    }

    pub(super) fn wheel(&mut self, e: &gpui::ScrollWheelEvent, cx: &mut Context<Self>) {
        let dy = f32::from(e.delta.pixel_delta(px(36.)).y);
        if dy == 0. || !self.looking_around() {
            return;
        }
        if self.nav_drag.is_some_and(|p| p.0 == MouseButton::Right) && !self.views.dolly {
            self.speed = (self.speed * (dy * 0.009).exp()).clamp(0.25, 300.);
        } else {
            let quick = if e.modifiers.shift { 2.5 } else { 1. };
            self.zoom((-dy * 0.0042 * quick).clamp(-1.2, 1.2).exp(), e.position, cx);
        }
    }

    // ------------------------------------------------------------ mouse

    /// The left button went down on the stopped scene's picture.
    pub(super) fn press(&mut self, e: &MouseDownEvent, cx: &mut Context<Self>) {
        self.enter_view(e.position, cx);
        let mode = mode_of(e.modifiers);
        if matches!(mode, SelectMode::Replace | SelectMode::Toggle)
            && self.take_handle(e.position, mode == SelectMode::Toggle, cx)
        {
            return;
        }
        let Some((pixel, sequence)) = self.pixel_at(e.position) else { return };
        let at = e.position;
        self.views.press = Some(Press { at, now: at, pixel, mode, under: None, boxed: false });
        if mode == SelectMode::Replace && self.tools.tool != Tool::Select {
            self.send(Command::SceneUnder { sequence, pixel }, cx);
        }
    }

    pub(super) fn under_came(
        &mut self,
        pixel: [u32; 2],
        id: Option<StableId>,
        ground: bool,
        cx: &mut Context<Self>,
    ) {
        if self.look_over(pixel, id, cx) {
            return;
        }
        // The ground moves only when it was chosen before.
        let chosen = id.is_some() && self.tools.selected.map(|s| s.id) == id;
        let id = id.filter(|_| !ground || chosen);
        if let Some(p) = self.views.press.as_mut().filter(|p| p.pixel == pixel) {
            p.under = Some(id);
            self.press_moved(None, cx);
        }
    }

    /// Decides what a press has become: a rectangle, or an object held by
    /// its body. True while it is one or the other, or undecided.
    pub(super) fn press_moved(
        &mut self,
        to: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(p) = self.views.press.as_mut() else { return false };
        if let Some(to) = to {
            p.now = to;
        }
        if p.boxed {
            cx.notify();
            return true;
        }
        if !far(p.at, p.now) {
            return true;
        }
        if p.mode != SelectMode::Replace || self.tools.tool == Tool::Select {
            p.boxed = true;
        } else {
            match p.under {
                None => return true,
                Some(None) => p.boxed = true,
                Some(Some(id)) => {
                    let (pixel, now) = (p.pixel, p.now);
                    self.views.press = None;
                    let held = self.tools.selected.is_some_and(|s| s.id == id)
                        || self.tools.others.contains(&id);
                    if !held {
                        let (ids, mode) = (vec![id], SelectMode::Replace);
                        self.send(Command::SceneSelect { id: None, widget: None, ids, mode }, cx);
                    }
                    self.start_free(id, pixel, cx);
                    self.transform_drag(now, false, cx);
                }
            }
        }
        cx.notify();
        true
    }

    /// The left button went up. True when it was a press on the picture.
    pub(super) fn press_ended(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(p) = self.views.press.take() else { return false };
        let Some((_, w, h)) = self.displayed else { return true };
        let sequence = self.displayed.map_or(0, |d| d.0);
        if !p.boxed {
            self.send(Command::ScenePick { sequence, pixel: Some(p.pixel), mode: p.mode }, cx);
            return true;
        }
        // Inside the view it began in.
        let lens = self.lens_at(p.at).map(|l| l.1);
        let end = match lens {
            Some(l) => {
                let [x, y, vw, vh] = l.rect;
                gpui::point(
                    p.now.x.clamp(px(x), px(x + vw - 1.)),
                    p.now.y.clamp(px(y), px(y + vh - 1.)),
                )
            }
            None => p.now,
        };
        if let Some(([x, y], _)) = self.pixel_at(end) {
            let [a, b] = p.pixel;
            let rect = [a.min(x), b.min(y), a.abs_diff(x).max(1), b.abs_diff(y).max(1)];
            let rect = [rect[0], rect[1], rect[2].min(w - rect[0]), rect[3].min(h - rect[1])];
            self.send(Command::ScenePickBox { sequence, rect, mode: p.mode }, cx);
        }
        cx.notify();
        true
    }

    pub(super) fn press_dropped(&mut self) {
        self.views.press = None;
        self.views.right = None;
        self.views.dolly = false;
    }

    /// The right button: a marking menu with Shift or Ctrl, the way in and
    /// out with Alt, else looking around; a tap opens the object's menu.
    pub(super) fn right_down(&mut self, e: &MouseDownEvent, cx: &mut Context<Self>) {
        self.enter_view(e.position, cx);
        self.end_navigation();
        self.views.dolly = e.modifiers.alt;
        if e.modifiers.alt {
            self.nav_drag = Some((MouseButton::Right, e.position));
        } else if e.modifiers.shift {
            let menu = self.create_or_edit_menu();
            self.open_menu(menu, e.position, false, cx);
        } else if e.modifiers.control || e.modifiers.platform {
            self.open_menu(select_menu(), e.position, false, cx);
        } else {
            self.views.right = Some((e.position, Instant::now()));
            self.nav_drag = Some((MouseButton::Right, e.position));
        }
    }

    pub(super) fn right_up(&mut self, e: &MouseUpEvent, cx: &mut Context<Self>) {
        self.end_navigation();
        self.views.dolly = false;
        if let Some((at, since)) = self.views.right.take()
            && since.elapsed() < TAP
            && !far(at, e.position)
        {
            let menu = self.object_menu();
            self.open_menu(menu, at, true, cx);
        }
    }

    /// The middle button moves the handle used last, else the view.
    pub(super) fn middle_down(&mut self, e: &MouseDownEvent, cx: &mut Context<Self>) {
        self.enter_view(e.position, cx);
        if e.modifiers.alt || !self.take_active(e.position, cx) {
            self.nav_drag = Some((MouseButton::Middle, e.position));
        }
    }

    /// Alt and the left button: around what the view looks at.
    pub(super) fn look_from(&mut self, e: &MouseDownEvent, cx: &mut Context<Self>) {
        self.enter_view(e.position, cx);
        self.nav_drag = Some((MouseButton::Left, e.position));
    }

    /// The pointer moved with a button that looks around.
    pub(super) fn look_moved(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) -> bool {
        let Some((button, at)) = self.nav_drag else { return false };
        if e.pressed_button != Some(button) {
            self.end_navigation();
            return true;
        }
        if let Some((from, _)) = self.views.right {
            if !far(from, e.position) {
                return true;
            }
            self.views.right = None;
        }
        self.nav_drag = Some((button, e.position));
        let (dx, dy) = (f32::from(e.position.x - at.x), f32::from(e.position.y - at.y));
        let shown = self.views.shown();
        let view = shown.iter().position(|k| *k == self.views.active).unwrap_or(0);
        if self.views.dolly {
            self.zoom_view(view, (-(dx - dy) * 0.006).exp(), cx);
        } else if self.is_flat_view(view) {
            let h = self.lens(view).map_or(600., |l| l.rect[3]).max(1.);
            self.navigate(view, [0.; 2], [-dx / h, dy / h, 0.], false, cx);
        } else if button == MouseButton::Middle {
            // The point in the middle stays under the pointer.
            let metre =
                self.lens(view).zip(self.views.cameras.get(view)).map_or(0.034, |(l, c)| {
                    let ahead = std::array::from_fn(|i| c.position[i] + c.forward[i] * c.distance);
                    l.metre(ahead)
                });
            let metre = metre.clamp(1e-4, 10.);
            self.navigate(view, [0.; 2], [-dx * metre, dy * metre, 0.], false, cx);
        } else {
            let turn = [dx * 0.0065, dy * 0.0065];
            self.navigate(view, turn, [0.; 3], button == MouseButton::Left, cx);
        }
        true
    }

    fn zoom_view(&mut self, view: usize, by: f32, cx: &mut Context<Self>) {
        let (turn, travel) = ([0.; 2], [0.; 3]);
        self.send(Command::Navigate { turn, travel, orbit: false, view, zoom: by, at: None }, cx);
    }

    // ------------------------------------------------------------- menus

    fn open_menu(
        &mut self,
        menu: MarkMenu,
        at: Point<Pixels>,
        tapped: bool,
        cx: &mut Context<Self>,
    ) {
        let Some((area, _)) = self.area.get() else { return };
        self.views.menu_pixel = self.pixel_at(at).map(|p| p.0);
        self.views.right = None;
        let view = match &self.views.menu {
            Some(view) => view.clone(),
            None => {
                let view = cx.new(MarkingMenu::new);
                cx.subscribe(&view, |this, _, chosen: &Marked, cx| {
                    this.act(&chosen.id, chosen.options, cx);
                })
                .detach();
                self.views.menu = Some(view.clone());
                view
            }
        };
        view.update(cx, |m, cx| {
            m.open(menu, at, area, cx);
            if tapped {
                m.let_go();
            }
        });
        cx.notify();
    }

    pub(super) fn marking(&self) -> Option<Entity<MarkingMenu>> {
        self.views.menu.clone()
    }

    fn create_or_edit_menu(&self) -> MarkMenu {
        if self.tools.selected.is_some() { self.object_menu() } else { create_menu() }
    }

    /// What can be done with the selection, or with the view.
    fn object_menu(&self) -> MarkMenu {
        let state = self.views.state();
        let Some(_) = self.tools.selected else {
            let mut menu = create_menu();
            menu.list.push(MarkRow::Line);
            menu.list.push(Mark::new("grid", "Grid", Icon::Checker).checked(state.grid).into());
            return menu;
        };
        let own = self.own_object().is_some();
        let tool = self.tools.tool;
        let model = self.editable_model().is_some();
        let seen = self.inspector.mesh_seen() != Some(false);
        let mut menu = MarkMenu::new("")
            .at(
                marking::N,
                Mark::new("move", "Move", Icon::Move).key("W").checked(tool == Tool::Move),
            )
            .at(
                marking::NE,
                Mark::new("duplicate", "Duplicate", Icon::Copy).key("Ctrl+D").enabled(own),
            )
            .at(
                marking::E,
                Mark::new("rotate", "Rotate", Icon::RotateObject)
                    .key("E")
                    .checked(tool == Tool::Rotate),
            )
            .at(marking::SE, Mark::new("details", "Details", Icon::InspectFields))
            .at(marking::S, Mark::new("frame", "Frame", Icon::FitScreen).key("F"))
            .at(marking::SW, Mark::new("delete", "Delete", Icon::Trash).key("Del").enabled(own))
            .at(
                marking::W,
                Mark::new("scale", "Scale", Icon::ScaleObject)
                    .key("R")
                    .checked(tool == Tool::Scale),
            )
            .at(marking::NW, Mark::new("model", "Edit model", Icon::Cube).key("Tab").enabled(model))
            .row(Mark::new("own-axes", "Object axes", Icon::AxisLocal).checked(self.own_axes()))
            .row(
                Mark::new("stand", "Stand on surfaces", Icon::StandOn)
                    .key("hold C")
                    .checked(self.tools.standing),
            )
            .row(
                Mark::new("steps", "Even steps", Icon::SnapMagnet)
                    .key("hold J")
                    .checked(self.tools.stepped),
            )
            .line()
            .row(
                Mark::new("hide", if seen { "Hide" } else { "Show" }, Icon::Eye)
                    .key("H")
                    .enabled(own && self.inspector.mesh_seen().is_some()),
            )
            .row(Mark::new("ask", "Ask the agent about it", Icon::Message))
            .line();
        let rows = |part: std::ops::Range<usize>| SHAPES[part].iter().map(|s| shape(s.0)).collect();
        menu.list.push(MarkRow::Sub {
            label: "Create shape".into(),
            icon: Icon::Cube,
            rows: rows(0..9),
        });
        menu.list.push(MarkRow::Sub {
            label: "Create light".into(),
            icon: Icon::LightPoint,
            rows: rows(9..14),
        });
        menu
    }

    fn view_menu(&self) -> MarkMenu {
        let state = self.views.state();
        let one = |kind| !self.views.quad && state.kind == kind;
        let view = |id, label, kind| Mark::new(id, label, Icon::SingleView).checked(one(kind));
        let mut menu = MarkMenu::new("")
            .at(marking::N, view("view-persp", "Perspective", ViewKind::Persp))
            .at(marking::E, view("view-side", "Side", ViewKind::Side))
            .at(marking::S, view("view-front", "Front", ViewKind::Front))
            .at(marking::W, view("view-top", "Top", ViewKind::Top))
            .at(
                marking::NE,
                Mark::new("view-four", "Four views", Icon::QuadView)
                    .key("Space")
                    .checked(self.views.quad),
            )
            .at(marking::SE, Mark::new("frame-all", "Frame all", Icon::FitScreen).key("A"))
            .at(marking::NW, Mark::new("full", "Full screen", Icon::Expand).key("Ctrl+Space"));
        for (shading, glyph, label, key) in SHADINGS {
            let id = format!("shade-{shading:?}");
            menu.list.push(
                Mark::new(id, label, glyph).key(key).checked(state.shading == shading).into(),
            );
        }
        menu.line()
            .row(
                Mark::new("wire", "Wireframe on shaded", Icon::WireOnShaded)
                    .checked(state.wire_over),
            )
            .row(Mark::new("grid", "Grid", Icon::Checker).checked(state.grid))
    }

    /// Does what a menu names.
    fn act(&mut self, id: &SharedString, _options: bool, cx: &mut Context<Self>) {
        self.focus_viewport_soon(cx);
        if let Some(name) = id.strip_prefix("make-") {
            if let Some((.., shape)) = SHAPES.into_iter().find(|s| s.0 == name) {
                self.tools.error = None;
                let pixel = self.views.menu_pixel.take();
                self.send(Command::SceneCreate { shape, pixel }, cx);
                self.views.last = Some(id.clone());
            }
            return;
        }
        if let Some(name) = id.strip_prefix("shade-") {
            if let Some(s) = SHADINGS.into_iter().find(|s| format!("{:?}", s.0) == name) {
                self.set_shading(s.0, cx);
            }
            return;
        }
        match id.as_ref() {
            "move" => self.set_tool(Tool::Move, cx),
            "rotate" => self.set_tool(Tool::Rotate, cx),
            "scale" => self.set_tool(Tool::Scale, cx),
            "duplicate" => {
                self.duplicate(cx);
                self.views.last = Some(id.clone());
            }
            "delete" => self.delete(cx),
            "frame" => self.frame_view(false, false, cx),
            "frame-all" => self.frame_view(true, false, cx),
            "details" => self.open_inspector(cx),
            "model" => self.edit_model(cx),
            "ask" => self.ask(cx),
            "own-axes" => self.toggle_axes(cx),
            "stand" => self.tools.standing ^= true,
            "steps" => self.tools.stepped ^= true,
            "wire" => self.toggle_wire(cx),
            "grid" => self.toggle_grid(cx),
            "view-persp" => self.show_view(ViewKind::Persp, cx),
            "view-top" => self.show_view(ViewKind::Top, cx),
            "view-front" => self.show_view(ViewKind::Front, cx),
            "view-side" => self.show_view(ViewKind::Side, cx),
            "view-four" => self.toggle_quad(cx),
            "full" => cx.emit(FullScreen),
            "all" | "invert" => {
                let what = if id.as_ref() == "invert" { FromTree::Invert } else { FromTree::All };
                self.views.select_after = Some(what);
                self.send(Command::SceneTree, cx);
            }
            "none" => self.select(None, None, cx),
            "hide" => self.hide_selected(cx),
            _ => {}
        }
        cx.notify();
    }

    /// The tree is here: select all or what was not selected.
    pub(super) fn select_from_tree(&mut self, cx: &mut Context<Self>) {
        let Some(what) = self.views.select_after.take() else { return };
        if let FromTree::Walk(step) = what {
            let Some(id) = self.tools.selected.map(|s| s.id) else { return };
            let rows = &self.scene.rows;
            let depths: Vec<u32> = rows.iter().map(|r| r.depth).collect();
            let to = rows
                .iter()
                .position(|r| r.id == id)
                .and_then(|at| walked(&depths, at, step))
                .map(|i| rows[i].id);
            if to.is_some() {
                self.select(to, None, cx);
            }
            return;
        }
        let invert = what == FromTree::Invert;
        let before: Vec<StableId> = self
            .tools
            .selected
            .iter()
            .map(|s| s.id)
            .chain(self.tools.others.iter().copied())
            .collect();
        let ids = self.top_objects().filter(|id| !invert || !before.contains(id)).collect();
        let mode = SelectMode::Replace;
        self.send(Command::SceneSelect { id: None, widget: None, ids, mode }, cx);
    }

    fn walk(&mut self, step: Walk, cx: &mut Context<Self>) {
        if self.tools.selected.is_some() && !self.dragging() {
            self.views.select_after = Some(FromTree::Walk(step));
            self.send(Command::SceneTree, cx);
        }
    }

    /// Hides the selected object's mesh, or shows it again.
    fn hide_selected(&mut self, cx: &mut Context<Self>) {
        let (Some(seen), Some(id)) = (self.inspector.mesh_seen(), self.own_object()) else {
            return;
        };
        let change = Change { path: "/visible".into(), value: Some((!seen).into()) };
        self.tools.error = None;
        self.send(Command::SceneFields { id, component: "mesh".into(), changes: vec![change] }, cx);
    }

    fn editable_model(&self) -> Option<String> {
        let path = self.inspector.selected_model(self.tools.selected?.id)?;
        let name = path.strip_prefix("assets/models/")?.strip_suffix(".glb")?;
        if name.is_empty() || name.contains(['/', '\\']) {
            return None;
        }
        let source = self.game_root()?.join("assets/models").join(format!("{name}.model.txt"));
        source.is_file().then(|| name.to_owned())
    }

    /// Never open a blank asset for an imported mesh with the same basename.
    pub(super) fn edit_model(&mut self, cx: &mut Context<Self>) {
        let Some(name) = self.editable_model() else {
            self.tools.error = Some("Select a model with an editable .model.txt source".into());
            cx.notify();
            return;
        };
        self.open_studio(false, cx);
        if let Some(studio) = &self.studio {
            studio.update(cx, |s, cx| s.open_for_edit(&name, cx));
        }
    }

    // -------------------------------------------------------------- keys

    /// Maya's keys. True when the key was one.
    pub(super) fn maya_key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        if !self.looking_around() {
            return false;
        }
        let key = e.keystroke.key.to_ascii_lowercase();
        let m = e.keystroke.modifiers;
        if m.control || m.platform {
            match key.as_str() {
                "space" => cx.emit(FullScreen),
                "a" => self.act(&"all".into(), false, cx),
                "i" if m.shift => self.act(&"invert".into(), false, cx),
                _ => return false,
            }
            return true;
        }
        if m.alt {
            match key.as_str() {
                "5" => self.toggle_wire(cx),
                "d" => self.select(None, None, cx),
                _ => return false,
            }
            return true;
        }
        match key.as_str() {
            "escape" if self.dragging() => self.cancel_drag(cx),
            "escape" if self.views.press.is_some() => {
                self.views.press = None;
                cx.notify();
            }
            "escape" => self.select(None, None, cx),
            "space" => self.space_down(cx),
            "q" => self.set_tool(Tool::Select, cx),
            "w" => self.set_tool(Tool::Move, cx),
            "e" => self.set_tool(Tool::Rotate, cx),
            "r" => self.set_tool(Tool::Scale, cx),
            "f" => self.frame_view(false, m.shift, cx),
            "a" => self.frame_view(true, m.shift, cx),
            "4" | "5" | "6" | "7" | "8" => {
                if let Some(s) = SHADINGS.into_iter().find(|s| s.3 == key) {
                    self.set_shading(s.0, cx);
                }
            }
            "+" | "=" => self.resize_handles(1.15, cx),
            "-" | "_" => self.resize_handles(1. / 1.15, cx),
            "z" => self.history_action(m.shift, cx),
            "g" => {
                if let Some(last) = self.views.last.clone() {
                    self.views.menu_pixel = self.pixel_at(self.views.pointer).map(|p| p.0);
                    self.act(&last, false, cx);
                }
            }
            "f11" => self.toggle_view_only(cx),
            "h" => self.hide_selected(cx),
            "up" => self.walk(Walk::Up, cx),
            "down" => self.walk(Walk::Down, cx),
            "left" => self.walk(Walk::Left, cx),
            "right" => self.walk(Walk::Right, cx),
            "x" => self.hold(|h| h.grid = true, cx),
            "v" => self.hold(|h| h.vertex = true, cx),
            "c" => self.hold(|h| h.surface = true, cx),
            "j" => self.hold(|h| h.step = true, cx),
            _ => return false,
        }
        true
    }

    pub(super) fn maya_key_up(&mut self, key: &str, cx: &mut Context<Self>) {
        match key.to_ascii_lowercase().as_str() {
            "x" => self.hold(|h| h.grid = false, cx),
            "v" => self.hold(|h| h.vertex = false, cx),
            "c" => self.hold(|h| h.surface = false, cx),
            "j" => self.hold(|h| h.step = false, cx),
            "space" => {
                let Some(since) = self.views.space.take() else { return };
                if std::mem::take(&mut self.views.space_menu) {
                    let at = self.views.pointer;
                    if let Some(menu) = &self.views.menu {
                        menu.update(cx, |m, cx| m.released(at, cx));
                    }
                } else if since.elapsed() < TAP {
                    self.space_tap(cx);
                }
            }
            _ => {}
        }
    }

    fn hold(&mut self, set: impl Fn(&mut gizmo::Holds), cx: &mut Context<Self>) {
        let before = self.tools.holds;
        set(&mut self.tools.holds);
        if before != self.tools.holds && self.dragging() {
            // Snaps at once, without waiting for the pointer.
            self.transform_drag(self.views.pointer, false, cx);
        }
        cx.notify();
    }

    fn resize_handles(&mut self, by: f32, cx: &mut Context<Self>) {
        self.tools.size = (self.tools.size * by).clamp(SIZE * 0.5, SIZE * 2.2);
        cx.notify();
    }

    /// A tap makes the view under the pointer large, or shows all four.
    fn space_tap(&mut self, cx: &mut Context<Self>) {
        if self.views.quad {
            let at = self.views.pointer;
            self.enter_view(at, cx);
        }
        self.toggle_quad(cx);
    }

    /// Held, Space shows the views' menu until it is let go.
    fn space_down(&mut self, cx: &mut Context<Self>) {
        let since = Instant::now();
        self.views.space = Some(since);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TAP).await;
            let _ = this.update(cx, |this, cx| {
                if this.views.space != Some(since) {
                    return;
                }
                let at = this.views.pointer;
                if this.area.get().is_some_and(|(b, _)| b.contains(&at)) {
                    this.views.space_menu = true;
                    let menu = this.view_menu();
                    this.open_menu(menu, at, false, cx);
                }
            });
        })
        .detach();
    }

    // ------------------------------------------------------------- looks

    /// Over the picture: the active view's edge, each view's name, and the
    /// rectangle being drawn.
    pub(super) fn view_layer(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if !self.looking_around() {
            return None;
        }
        let (area, _) = self.area.get()?;
        let origin = [f32::from(area.origin.x), f32::from(area.origin.y)];
        let shown = self.views.shown();
        let mut layer = div().absolute().inset_0();
        let lenses = self.lenses();
        if lenses.len() != shown.len() {
            return None;
        }
        for (n, lens) in lenses.iter().enumerate() {
            let [x, y, w, h] = lens.rect;
            let (x, y) = (x - origin[0], y - origin[1]);
            let state = self.views.states[shown[n]];
            let active = shown[n] == self.views.active;
            if self.views.quad {
                layer = layer.child(
                    div()
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .w(px(w))
                        .h(px(h))
                        .border_1()
                        .border_color(if active { theme.accent } else { theme.border }),
                );
            }
            let glyph = SHADINGS.iter().find(|s| s.0 == state.shading).map_or(Icon::Sun, |s| s.1);
            let at = shown[n];
            let hover = theme.bg_hover;
            layer = layer.child(
                own_presses(
                    div()
                        .id(("view-name", n))
                        .absolute()
                        .right(px(f32::from(area.size.width) - x - w + 8.))
                        .top(px(y + h - 32.))
                        .h(px(24.))
                        .px(px(SPACE_SM))
                        .flex()
                        .items_center()
                        .gap(px(SPACE_XS))
                        .rounded(px(RADIUS_SM))
                        .bg(gpui::Hsla::from(theme.bg_raised).opacity(0.82))
                        .border_1()
                        .border_color(theme.border)
                        .hover(move |s| s.bg(hover))
                        .cursor_pointer()
                        .text_size(px(TEXT_META))
                        .text_color(if active { theme.text } else { theme.text_muted })
                        .child(icon(glyph).size(px(13.)).text_color(if active {
                            theme.accent
                        } else {
                            theme.text_muted
                        }))
                        .child(kind_name(state.kind)),
                )
                .tooltip(bhippi_ui::kit::tooltip("Views and shading (hold Space)"))
                .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                    this.views.active = at;
                    this.send_views(cx);
                    let menu = this.view_menu();
                    this.open_menu(menu, e.position(), true, cx);
                })),
            );
        }
        if let Some(p) = self.views.press.as_ref().filter(|p| p.boxed) {
            let (x0, x1) = (f32::from(p.at.x), f32::from(p.now.x));
            let (y0, y1) = (f32::from(p.at.y), f32::from(p.now.y));
            let tint = gpui::Hsla::from(theme.accent);
            layer = layer.child(
                div()
                    .absolute()
                    .left(px(x0.min(x1) - origin[0]))
                    .top(px(y0.min(y1) - origin[1]))
                    .w(px((x1 - x0).abs()))
                    .h(px((y1 - y0).abs()))
                    .border_1()
                    .border_color(tint)
                    .bg(tint.opacity(0.12)),
            );
        }
        Some(layer)
    }

    /// Maya's tool box: select, move, rotate, scale, and how they snap.
    pub(super) fn tool_box(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::AnyElement {
        let mut column = card(theme).flex().flex_col().items_center().p(px(SPACE_XS)).gap(px(2.));
        for (tool, id, glyph, tip) in [
            (Tool::Select, "tool-select", Icon::SelectArrow, "Select (Q)"),
            (Tool::Move, "tool-move", Icon::Move, "Move (W)"),
            (Tool::Rotate, "tool-rotate", Icon::RotateObject, "Rotate (E)"),
            (Tool::Scale, "tool-scale", Icon::ScaleObject, "Scale (R)"),
        ] {
            column = column.child(
                button(id, glyph, self.tools.tool == tool, theme)
                    .tooltip(bhippi_ui::kit::tooltip(tip))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        window.focus(&this.focus);
                        this.set_tool(tool, cx);
                    })),
            );
        }
        column = column.child(div().w(px(18.)).h(px(1.)).my(px(3.)).bg(theme.border));
        for (id, glyph, on, tip) in [
            (
                "own-axes",
                Icon::AxisLocal,
                self.own_axes(),
                "Handles along the object's own axes, or the world's",
            ),
            (
                "stand",
                Icon::StandOn,
                self.tools.standing,
                "Dragged objects stand on what is below (hold C)",
            ),
            (
                "steps",
                Icon::SnapMagnet,
                self.tools.stepped,
                "Even steps (hold J; X snaps to the grid, V to a vertex)",
            ),
        ] {
            column = column.child(
                button(id, glyph, on, theme).tooltip(bhippi_ui::kit::tooltip(tip)).on_click(
                    cx.listener(move |this, _, window, cx| {
                        window.focus(&this.focus);
                        this.act(&id.into(), false, cx);
                    }),
                ),
            );
        }
        own_presses(column).into_any_element()
    }

    /// Shading, grid and the four views, for the active view.
    pub(super) fn view_tools(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let state = self.views.state();
        let mut row = div().flex().flex_none().items_center().gap(px(2.));
        for (shading, glyph, label, key) in SHADINGS {
            row = row.child(
                button(
                    SharedString::from(format!("shade-{shading:?}")),
                    glyph,
                    state.shading == shading,
                    theme,
                )
                .tooltip(bhippi_ui::kit::tooltip(format!("{label} ({key})")))
                .on_click(cx.listener(move |this, _, _, cx| this.set_shading(shading, cx))),
            );
        }
        row.child(divider(theme))
            .child(
                button("wire-over", Icon::WireOnShaded, state.wire_over, theme)
                    .tooltip(bhippi_ui::kit::tooltip("Wireframe on shaded"))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_wire(cx))),
            )
            .child(
                button("view-grid", Icon::Checker, state.grid, theme)
                    .tooltip(bhippi_ui::kit::tooltip("Grid"))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_grid(cx))),
            )
            .child(
                button("view-four", Icon::QuadView, self.views.quad, theme)
                    .tooltip(bhippi_ui::kit::tooltip("Four views (tap Space)"))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_quad(cx))),
            )
    }

    /// The smoke run: four views, or a menu open over the picture.
    pub(super) fn demo_views(&mut self, what: &str, cx: &mut Context<Self>) {
        if what == "views" {
            self.views.quad = true;
            self.send_views(cx);
        } else if let Some((area, _)) = self.area.get() {
            let at = area.center();
            self.views.pointer = at;
            let menu = match what {
                "menu-create" => create_menu(),
                "menu-views" => self.view_menu(),
                _ => self.object_menu(),
            };
            self.open_menu(menu, at, true, cx);
        }
    }
}

/// Maya's polygon menu, with the lights and cameras of a scene.
fn create_menu() -> MarkMenu {
    let mut menu = MarkMenu::new("")
        .at(marking::N, shape("empty"))
        .at(marking::NE, shape("disc"))
        .at(marking::E, shape("sphere"))
        .at(marking::SE, shape("torus"))
        .at(marking::S, shape("cube"))
        .at(marking::SW, shape("cone"))
        .at(marking::W, shape("cylinder"))
        .at(marking::NW, shape("plane"))
        .row(shape("pipe"))
        .row(shape("capsule"))
        .line();
    for id in ["point", "spot", "sun", "camera"] {
        menu = menu.row(shape(id));
    }
    menu
}

fn select_menu() -> MarkMenu {
    MarkMenu::new("")
        .at(marking::N, Mark::new("all", "Select all", Icon::Marquee).key("Ctrl+A"))
        .at(marking::E, Mark::new("invert", "Invert", Icon::Invert))
        .at(marking::S, Mark::new("none", "Select nothing", Icon::Close).key("Esc"))
        .at(marking::W, Mark::new("frame-all", "Frame all", Icon::FitScreen).key("A"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_walk_to_parent_child_and_siblings() {
        // camp(0) { tent(1) { pole(2) }, fire(1) }, lake(0)
        let depths = [0, 1, 2, 1, 0];
        let to = |at, step| walked(&depths, at, step);
        assert_eq!(to(2, Walk::Up), Some(1));
        assert_eq!(to(3, Walk::Up), Some(0));
        assert_eq!(to(0, Walk::Up), None);
        assert_eq!(to(0, Walk::Down), Some(1));
        assert_eq!(to(3, Walk::Down), None);
        assert_eq!(to(1, Walk::Right), Some(3));
        assert_eq!(to(3, Walk::Left), Some(1));
        assert_eq!(to(0, Walk::Right), Some(4));
        assert_eq!(to(3, Walk::Right), None);
        assert_eq!(to(2, Walk::Left), None);
    }

    #[test]
    fn the_create_menu_lies_as_in_maya() {
        let menu = create_menu();
        let at = |n: usize| menu.ring[n].as_ref().map(|m| m.id.to_string()).unwrap_or_default();
        assert_eq!(at(marking::NE), "make-disc");
        assert_eq!(at(marking::E), "make-sphere");
        assert_eq!(at(marking::SE), "make-torus");
        assert_eq!(at(marking::S), "make-cube");
        assert_eq!(at(marking::SW), "make-cone");
        assert_eq!(at(marking::W), "make-cylinder");
        assert_eq!(at(marking::NW), "make-plane");
    }

    #[test]
    fn modifiers_select_as_in_maya() {
        let of = |shift, control| mode_of(Modifiers { shift, control, ..Default::default() });
        assert_eq!(of(false, false), SelectMode::Replace);
        assert_eq!(of(true, false), SelectMode::Toggle);
        assert_eq!(of(false, true), SelectMode::Remove);
        assert_eq!(of(true, true), SelectMode::Add);
    }

    #[test]
    fn one_view_or_four_are_sent() {
        let mut v = Views::default();
        let Command::Views { views, active } = v.command() else { panic!() };
        assert_eq!((views.len(), views[0].kind, active), (1, ViewKind::Persp, 0));
        v.quad = true;
        v.active = 3;
        let Command::Views { views, active } = v.command() else { panic!() };
        assert_eq!((views.len(), active), (4, 3));
        assert!(views.iter().map(|v| v.kind).eq(KINDS));
    }
}
