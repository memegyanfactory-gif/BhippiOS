//! The manipulator of the stopped scene, undo and redo, and what went
//! wrong. How it looks and what a drag means is in `manip.rs`; this turns
//! a drag in the world into the object's own transform. Every sample starts
//! from the transform the drag began with, so rounding never accumulates.
use super::super::manip::{self, Change, Held, Manip, Part, Tool, V2, V3};
use super::*;
use bhippi_engine::{
    control::{DragPhase, Gizmo, Snap},
    world::{StableId, Transform},
};
use gpui::Point;

/// A held handle.
#[derive(Clone, Copy)]
struct Drag {
    part: Part,
    from: V2,
    start: Gizmo,
    change: Option<Change>,
    /// The view it began in.
    view: usize,
}

/// An object dragged by its body.
#[derive(Clone, Copy)]
struct Free {
    id: StableId,
    pixel: [u32; 2],
}

/// Keys that snap while they are held (as in Maya).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Holds {
    /// X: the grid.
    pub grid: bool,
    /// V: the nearest vertex.
    pub vertex: bool,
    /// C: stands on what is under the pointer.
    pub surface: bool,
    /// J: even steps.
    pub step: bool,
}

pub(super) struct Tools {
    pub(super) selected: Option<Gizmo>,
    /// What else is selected.
    pub(super) others: Vec<StableId>,
    pub(super) can_undo: bool,
    pub(super) can_redo: bool,
    pub(super) error: Option<String>,
    pub(super) tool: Tool,
    /// Along the object's own axes; by tool (move, rotate).
    own_axes: [bool; 2],
    /// Even steps without holding J.
    pub(super) stepped: bool,
    /// Dragged objects stand on what is below, without holding C.
    pub(super) standing: bool,
    pub(super) size: f32,
    pub(super) holds: Holds,
    hover: Option<Part>,
    /// The handle used last: the middle button drags it from anywhere.
    active: Option<Part>,
    /// Shift was held: the copy takes the drag over once it is there.
    copying: Option<(StableId, Part, V2, usize)>,
    drag: Option<Drag>,
    free: Option<Free>,
    waiting: bool,
    pending: Option<Command>,
}

impl Default for Tools {
    fn default() -> Self {
        Self {
            selected: None,
            others: Vec::new(),
            can_undo: false,
            can_redo: false,
            error: None,
            tool: Tool::Move,
            own_axes: [false, true],
            stepped: false,
            standing: false,
            size: manip::SIZE,
            holds: Holds::default(),
            hover: None,
            active: None,
            copying: None,
            drag: None,
            free: None,
            waiting: false,
            pending: None,
        }
    }
}

impl Tools {
    /// Another scene, or the game runs: nothing is selected or held, the
    /// tool and how it works stay.
    pub(super) fn reset(&mut self) {
        let old = std::mem::take(self);
        *self = Self {
            tool: old.tool,
            own_axes: old.own_axes,
            stepped: old.stepped,
            standing: old.standing,
            size: old.size,
            ..Self::default()
        };
    }

    /// HUD widgets go in even steps unless J is held.
    pub(super) fn free(&self) -> bool {
        self.holds.step
    }
}

/// The grid that X and the Move tool's steps use, in metres.
pub(super) const GRID: f32 = 0.5;

fn steps(tool: Tool) -> f32 {
    match tool {
        Tool::Rotate => 15.,
        Tool::Scale => 0.1,
        _ => GRID,
    }
}

/// `m` (columns) undone, for a direction.
fn undone(m: [V3; 3], v: V3) -> V3 {
    let det = manip::dot(m[0], manip::cross(m[1], m[2]));
    if det.abs() < 1e-12 {
        return v;
    }
    let row = |a: V3, b: V3| manip::dot(manip::cross(a, b), v) / det;
    [row(m[1], m[2]), row(m[2], m[0]), row(m[0], m[1])]
}

/// A quaternion (xyzw) turning about a unit axis.
fn turn(axis: V3, degrees: f32) -> [f32; 4] {
    let (s, c) = (degrees.to_radians() * 0.5).sin_cos();
    [axis[0] * s, axis[1] * s, axis[2] * s, c]
}

/// First `b`, then `a`.
fn after(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let (u, v) = ([a[0], a[1], a[2]], [b[0], b[1], b[2]]);
    let xyz = manip::add(manip::add(manip::mul(v, a[3]), manip::mul(u, b[3])), manip::cross(u, v));
    let q = [xyz[0], xyz[1], xyz[2], a[3] * b[3] - manip::dot(u, v)];
    let len = q.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9);
    q.map(|x| x / len)
}

/// The unit axes of a rotation.
fn axes_of(q: [f32; 4]) -> [V3; 3] {
    let [x, y, z, w] = q;
    [
        [1. - 2. * (y * y + z * z), 2. * (x * y + z * w), 2. * (x * z - y * w)],
        [2. * (x * y - z * w), 1. - 2. * (x * x + z * z), 2. * (y * z + x * w)],
        [2. * (x * z + y * w), 2. * (y * z - x * w), 1. - 2. * (x * x + y * y)],
    ]
}

/// The object's transform after a change in the world.
fn applied(g: &Gizmo, change: Change) -> Transform {
    let mut t = g.transform;
    match change {
        Change::Move(d) => t.translation = manip::add(t.translation, undone(g.parent, d)),
        Change::Turn { axis, degrees } => {
            let axis = manip::norm(undone(g.parent, axis));
            t.rotation = after(turn(axis, degrees), t.rotation);
        }
        Change::Scale(by) => {
            for i in 0..3 {
                let s = t.scale[i] * by[i];
                t.scale[i] = if s.abs() < 1e-3 { 1e-3f32.copysign(s) } else { s };
            }
        }
    }
    t
}

/// A move that ends on the grid along every direction it goes.
fn onto_grid(world: V3, d: V3) -> V3 {
    let mut out = d;
    for i in 0..3 {
        if d[i].abs() > 1e-5 {
            out[i] = ((world[i] + d[i]) / GRID).round() * GRID - world[i];
        }
    }
    out
}

impl GamePane {
    /// The manipulator as it stands now; with a drag, where it began.
    pub(super) fn manip(&self) -> Option<Manip> {
        let g = self.tools.selected?;
        let tool = self.tools.tool;
        let own = match tool {
            Tool::Move => self.tools.own_axes[0],
            Tool::Rotate => self.tools.own_axes[1],
            _ => true,
        };
        let from = self.tools.drag.map_or(g, |d| d.start);
        let axes = if own {
            axes_of(from.transform.rotation).map(|a| {
                let p = from.parent;
                let w = manip::add(
                    manip::add(manip::mul(p[0], a[0]), manip::mul(p[1], a[1])),
                    manip::mul(p[2], a[2]),
                );
                manip::norm(w)
            })
        } else {
            [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]
        };
        Some(Manip { tool, at: g.world, axes, size: self.tools.size, flat: self.scene.flat })
    }

    fn even_step(&self) -> Option<f32> {
        (self.tools.stepped || self.tools.holds.step).then(|| steps(self.tools.tool))
    }

    fn snap(&self) -> Snap {
        let h = self.tools.holds;
        if h.vertex {
            Snap::Vertex
        } else if h.surface || (self.tools.standing && !h.grid) {
            Snap::Surface
        } else if h.grid || h.step || self.tools.stepped {
            Snap::Grid(GRID)
        } else {
            Snap::None
        }
    }

    /// Takes the handle under the pointer; false when there is none.
    /// `copy` leaves the object and drags a copy of it.
    pub(super) fn take_handle(
        &mut self,
        at: Point<Pixels>,
        copy: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((view, lens)) = self.lens_at(at) else { return false };
        let (Some(manip), Some(start)) = (self.manip(), self.tools.selected) else { return false };
        let from = [f32::from(at.x), f32::from(at.y)];
        let Some(part) = manip.hit(&lens, from) else { return false };
        self.tools.error = None;
        self.tools.active = Some(part);
        if copy {
            if self.own_object().is_some() {
                self.tools.copying = Some((start.id, part, from, view));
                self.duplicate(cx);
            }
            return true;
        }
        if manip.tool == Tool::Move
            && part == Part::Centre
            && let Some((pixel, _)) = self.pixel_at(at)
        {
            // The middle moves freely, as the body does.
            self.start_free(start.id, pixel, cx);
            return true;
        }
        self.tools.drag = Some(Drag { part, from, start, change: None, view });
        cx.notify();
        true
    }

    /// The middle button drags the handle used last, from anywhere.
    pub(super) fn take_active(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let (Some(part), Some(start), Some((view, _))) =
            (self.tools.active, self.tools.selected, self.lens_at(at))
        else {
            return false;
        };
        if self.tools.tool == Tool::Select {
            return false;
        }
        let from = [f32::from(at.x), f32::from(at.y)];
        self.tools.drag = Some(Drag { part, from, start, change: None, view });
        cx.notify();
        true
    }

    /// Lights up what the pointer is over.
    pub(super) fn hover_handle(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let over = self
            .lens_at(at)
            .zip(self.manip())
            .and_then(|((_, lens), m)| m.hit(&lens, [f32::from(at.x), f32::from(at.y)]));
        if over != self.tools.hover {
            self.tools.hover = over;
            cx.notify();
        }
    }

    pub(super) fn dragging(&self) -> bool {
        self.tools.drag.is_some() || self.tools.free.is_some()
    }

    /// Sends a preview, or keeps only the latest while one is under way.
    fn preview(&mut self, command: Command, cx: &mut Context<Self>) {
        if self.tools.waiting {
            self.tools.pending = Some(command);
            cx.notify();
        } else {
            self.tools.waiting = true;
            self.send(command, cx);
        }
    }

    pub(super) fn start_free(&mut self, id: StableId, pixel: [u32; 2], cx: &mut Context<Self>) {
        self.tools.free = Some(Free { id, pixel });
        self.tools.waiting = false;
        self.tools.pending = None;
        let snap = self.snap();
        self.preview(Command::SceneDrag { id, pixel, phase: DragPhase::Start, snap }, cx);
    }

    /// A held handle or object follows the pointer; `commit` lets go of it.
    /// False when nothing is held.
    pub(super) fn transform_drag(
        &mut self,
        at: Point<Pixels>,
        commit: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some(free) = self.tools.free {
            // Outside the picture the object stays where it was last.
            let pixel = self.pixel_at(at).map_or(free.pixel, |p| p.0);
            let snap = self.snap();
            let phase = if commit { DragPhase::End } else { DragPhase::Move };
            let command = Command::SceneDrag { id: free.id, pixel, phase, snap };
            if commit {
                self.tools.free = None;
                self.settle();
                self.send(command, cx);
            } else if pixel != free.pixel {
                self.tools.free = Some(Free { pixel, ..free });
                self.preview(command, cx);
            }
            return true;
        }
        let Some(drag) = self.tools.drag else { return false };
        let (Some(lens), Some(m)) = (self.lens(drag.view), self.manip()) else { return true };
        let m = Manip { at: drag.start.world, ..m };
        let to = [f32::from(at.x), f32::from(at.y)];
        let mut change = m.drag(&lens, drag.part, drag.from, to, self.even_step());
        if self.tools.holds.grid
            && let Change::Move(d) = change
        {
            change = Change::Move(onto_grid(drag.start.world, d));
        }
        if !commit && drag.change == Some(change) {
            return true;
        }
        self.tools.drag = Some(Drag { change: Some(change), ..drag });
        let value = (to != drag.from).then(|| applied(&drag.start, change));
        let command = Command::SceneTransform {
            id: drag.start.id,
            original: drag.start.transform,
            value,
            commit,
        };
        if commit {
            self.tools.drag = None;
            self.settle();
            self.send(command, cx);
        } else {
            self.preview(command, cx);
        }
        true
    }

    /// The button came up before the copy was there.
    pub(super) fn forget_copy(&mut self) {
        self.tools.copying = None;
    }

    fn settle(&mut self) {
        self.tools.pending = None;
        self.tools.waiting = false;
    }

    pub(super) fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = self.tools.drag.take() {
            self.settle();
            let (id, original) = (d.start.id, d.start.transform);
            self.send(Command::SceneTransform { id, original, value: None, commit: false }, cx);
        }
        if let Some(Free { id, pixel }) = self.tools.free.take() {
            self.settle();
            let (phase, snap) = (DragPhase::Cancel, Snap::None);
            self.send(Command::SceneDrag { id, pixel, phase, snap }, cx);
        }
    }

    pub(super) fn set_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        if self.tools.drag.is_none() {
            self.tools.tool = tool;
            self.tools.hover = None;
            self.tools.active = None;
            cx.notify();
        }
    }

    pub(super) fn own_axes(&self) -> bool {
        match self.tools.tool {
            Tool::Move => self.tools.own_axes[0],
            Tool::Rotate => self.tools.own_axes[1],
            _ => true,
        }
    }

    pub(super) fn toggle_axes(&mut self, cx: &mut Context<Self>) {
        match self.tools.tool {
            Tool::Move => self.tools.own_axes[0] ^= true,
            Tool::Rotate => self.tools.own_axes[1] ^= true,
            _ => return,
        }
        cx.notify();
    }

    pub(super) fn history_action(&mut self, redo: bool, cx: &mut Context<Self>) {
        if self.run != Run::Stopped || self.dragging() || self.tools.waiting || self.hud.dragging()
        {
            return;
        }
        if !(if redo { self.tools.can_redo } else { self.tools.can_undo }) {
            return;
        }
        self.tools.error = None;
        self.send(Command::SceneHistory { redo }, cx);
        if let Some(library) = self.library.clone() {
            library.update(cx, |p, cx| {
                p.forget_laid();
                cx.notify();
            });
        }
    }

    pub(super) fn history_shortcut(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let m = e.keystroke.modifiers;
        if m.alt || !(m.control || m.platform) {
            return false;
        }
        let redo = match e.keystroke.key.as_str() {
            "z" => m.shift,
            "y" if !m.shift => true,
            _ => return false,
        };
        self.history_action(redo, cx);
        true
    }

    /// The side panel would cover what stands at the left.
    pub(super) fn crowded(&self) -> bool {
        !self.bench()
            && self.side.is_some()
            && self.area.get().is_some_and(|(b, _)| f32::from(b.size.width) < 620.)
    }

    /// Undo and redo.
    pub(super) fn history_buttons(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let idle = !self.dragging() && !self.tools.waiting;
        let mut row = div().flex().flex_none().items_center().gap(px(2.));
        for (id, glyph, redo, available, tip) in [
            ("scene-undo", Icon::Undo, false, self.tools.can_undo, "Undo (Z)"),
            ("scene-redo", Icon::Redo, true, self.tools.can_redo, "Redo (Shift+Z)"),
        ] {
            let b = button(id, glyph, false, theme).tooltip(bhippi_ui::kit::tooltip(tip));
            row = row.child(if available && idle {
                b.on_click(cx.listener(move |this, _, window, cx| {
                    window.focus(&this.focus);
                    this.history_action(redo, cx);
                }))
            } else {
                b.opacity(0.38).cursor_default()
            });
        }
        row
    }

    /// The open prefab, an unused file, and what went wrong.
    pub(super) fn messages(&self, theme: &Theme, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let mut out = self.notices(theme, cx);
        if let Some(error) = &self.tools.error {
            out.push(
                own_presses(
                    card(theme)
                        .max_w(px(280.))
                        .flex()
                        .gap(px(SPACE_SM))
                        .p(px(SPACE_SM))
                        .text_size(px(TEXT_META))
                        .text_color(theme.text)
                        .child(icon(Icon::AlertTriangle).size(px(14.)).text_color(theme.danger))
                        .child(div().flex_1().min_w_0().child(error.clone())),
                )
                .into_any_element(),
            );
        }
        out
    }

    pub(super) fn selection_changed(
        &mut self,
        selection: Option<Gizmo>,
        others: Vec<StableId>,
        cx: &mut Context<Self>,
    ) {
        if self.tools.selected.map(|s| s.id) != selection.map(|s| s.id) {
            self.tools.drag = None;
            self.tools.pending = None;
            self.tools.error = None;
            self.tools.active = None;
            if let Some((old, part, from, view)) = self.tools.copying.take()
                && let Some(start) = selection.filter(|s| s.id != old)
            {
                self.tools.active = Some(part);
                self.tools.drag = Some(Drag { part, from, start, change: None, view });
            }
        }
        self.tools.selected = selection;
        self.tools.others = others;
        self.tools.waiting = false;
        if let Some(command) = self.tools.pending.take() {
            self.tools.waiting = true;
            self.send(command, cx);
        }
        // Not for the pictures of a drag: the values settle when it ends.
        if !self.dragging() {
            self.inspect_selected(cx);
            self.ask_tree(cx);
        }
    }

    // ------------------------------------------------------------ looks

    /// The manipulator in every view, drawn over the picture in one go.
    pub(super) fn paint_handles(&self) -> Option<impl Fn(&mut Window) + 'static> {
        let m = self.manip().filter(|m| m.tool != Tool::Select)?;
        let drag = self.tools.drag;
        let held = drag.map(|d| Held {
            part: d.part,
            from: d.from,
            degrees: match d.change {
                Some(Change::Turn { degrees, .. }) => degrees,
                _ => 0.,
            },
        });
        // Dragged by the body: the middle is what is held.
        let free = self.tools.free.is_some().then_some(Held {
            part: Part::Centre,
            from: [0.; 2],
            degrees: 0.,
        });
        let hover = self.tools.hover.or(self.tools.active);
        let lenses = self.lenses();
        Some(move |window: &mut Window| {
            for (n, lens) in lenses.iter().enumerate() {
                let [x, y, w, h] = lens.rect;
                let clip = Bounds::new(gpui::point(px(x), px(y)), gpui::size(px(w), px(h)));
                let held = match drag {
                    Some(d) if d.view != n => held.map(|h| Held { degrees: 0., ..h }),
                    _ => held,
                };
                m.paint(lens, hover, held.or(free.filter(|_| m.tool == Tool::Move)), clip, window);
            }
        })
    }

    /// The numbers of a drag, by the pointer's handle.
    pub(super) fn drag_values(&self, theme: &Theme) -> Option<gpui::Div> {
        let names = ["X", "Y", "Z"];
        let number = |v: f32, unit: &str| format!("{v:.2}{unit}");
        let facts: Vec<(String, String)> = if let Some(d) = self.tools.drag {
            let t = applied(&d.start, d.change?);
            match d.change? {
                Change::Move(m) => (0..3)
                    .filter(|i| m[*i].abs() > 1e-5)
                    .map(|i| (names[i].into(), number(d.start.world[i] + m[i], " m")))
                    .collect(),
                Change::Turn { degrees, .. } => {
                    let name = match d.part {
                        Part::Ring(i) => names[i],
                        _ => "Turn",
                    };
                    vec![(name.into(), format!("{degrees:+.1}\u{b0}"))]
                }
                Change::Scale(by) => (0..3)
                    .filter(|i| (by[*i] - 1.).abs() > 1e-5)
                    .map(|i| (names[i].into(), number(t.scale[i], "\u{d7}")))
                    .collect(),
            }
        } else if self.tools.free.is_some() {
            let w = self.tools.selected?.world;
            let count = if self.scene.flat { 2 } else { 3 };
            (0..count).map(|i| (names[i].into(), number(w[i], " m"))).collect()
        } else {
            return None;
        };
        if facts.is_empty() {
            return None;
        }
        let mut row = card(theme)
            .flex()
            .gap(px(SPACE_MD))
            .px(px(SPACE_MD))
            .py(px(SPACE_XS))
            .text_size(px(TEXT_META));
        for (label, value) in facts {
            row = row.child(
                div()
                    .flex()
                    .gap(px(SPACE_XS))
                    .child(div().text_color(theme.text_muted).child(label))
                    .child(div().text_color(theme.text).child(value)),
            );
        }
        Some(row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gizmo() -> Gizmo {
        // Below a parent twice as large that is turned a quarter about Y.
        Gizmo {
            id: StableId(1),
            transform: Transform::default(),
            pivot: [0.5; 2],
            parent_axes: [[0.; 2]; 3],
            local_axes: [[0.; 2]; 3],
            view: 0,
            world: [1.2, 0., 0.],
            parent: [[0., 0., -2.], [0., 2., 0.], [2., 0., 0.]],
        }
    }

    fn near(a: &[f32], b: &[f32]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4)
    }

    #[test]
    fn a_world_drag_becomes_the_objects_own_change() {
        let g = gizmo();
        // Two metres along the world's X are one unit along the parent's Z.
        let t = applied(&g, Change::Move([2., 0., 0.]));
        assert!(near(&t.translation, &[0., 0., 1.]), "{:?}", t.translation);
        let t = applied(&g, Change::Turn { axis: [1., 0., 0.], degrees: 90. });
        assert!(near(&axes_of(t.rotation)[2], &[0., 0., 1.]), "turned about the parent's Z");
        assert!(near(&axes_of(t.rotation)[0], &[0., 1., 0.]));
        let t = applied(&g, Change::Scale([2., 1., 0.]));
        assert!(near(&t.scale, &[2., 1., 0.001]), "never flat");
    }

    #[test]
    fn the_grid_takes_only_the_axes_that_move() {
        assert!(near(&onto_grid([1.2, 0.3, 0.], [0.4, 0., 0.]), &[0.3, 0., 0.]));
    }
}
