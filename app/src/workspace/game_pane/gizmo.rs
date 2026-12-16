//! Axis handles for the stopped scene. Every sample uses the original
//! parent-relative transform, so rounding never accumulates across a drag.
use super::*;
use bhippi_engine::{control::Gizmo, world::Transform};
use gpui::{PathBuilder, Point, point};

#[derive(Clone, Copy, Default, PartialEq)]
enum Tool {
    #[default]
    Move,
    Rotate,
    Scale,
}

impl Tool {
    fn step(self) -> f32 {
        match self {
            Self::Move => 0.25,
            Self::Rotate => 15.,
            Self::Scale => 0.1,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Move => "0.25 m",
            Self::Rotate => "15°",
            Self::Scale => "0.10×",
        }
    }

    fn apply(self, mut t: Transform, axis: usize, delta: f32) -> Transform {
        match self {
            Self::Move => t.translation[axis] += delta,
            Self::Scale => {
                let s = t.scale[axis];
                t.scale[axis] = s.signum() * (s.abs() + delta).max(0.01);
            }
            Self::Rotate => {
                // Pre-multiply by a parent-space axis rotation (xyzw).
                let (s, c) = (0.5 * delta.to_radians()).sin_cos();
                let q = t.rotation;
                let j = (axis + 1) % 3;
                let k = (axis + 2) % 3;
                t.rotation[axis] = c * q[axis] + s * q[3];
                t.rotation[j] = c * q[j] - s * q[k];
                t.rotation[k] = c * q[k] + s * q[j];
                t.rotation[3] = c * q[3] - s * q[axis];
                let norm = t.rotation.iter().map(|x| x * x).sum::<f32>().sqrt();
                t.rotation = t.rotation.map(|x| x / norm);
            }
        }
        t
    }
}

#[derive(Clone, Copy)]
struct Drag {
    start: Point<Pixels>,
    direction: [f32; 2],
    axis: usize,
    selection: Gizmo,
    delta: f32,
}
impl Drag {
    fn command(self, tool: Tool, commit: bool) -> Command {
        let original = self.selection.transform;
        let value = (self.delta != 0.).then(|| tool.apply(original, self.axis, self.delta));
        Command::SceneTransform { id: self.selection.id, original, value, commit }
    }
}

#[derive(Default)]
pub(super) struct Tools {
    pub(super) selected: Option<Gizmo>,
    pub(super) can_undo: bool,
    pub(super) can_redo: bool,
    pub(super) error: Option<String>,
    tool: Tool,
    free: bool,
    drag: Option<Drag>,
    waiting: bool,
    pending: Option<Command>,
}

fn distance(d: f32, tool: Tool, free: bool) -> f32 {
    let steps = d / 20.;
    (if free { steps } else { steps.round() }) * tool.step()
}

impl Tools {
    pub(super) fn free(&self) -> bool {
        self.free
    }
}

impl GamePane {
    fn history_action(&mut self, redo: bool, cx: &mut Context<Self>) {
        if self.run != Run::Stopped
            || self.tools.drag.is_some()
            || self.tools.waiting
            || self.hud.dragging()
        {
            return;
        }
        if !(if redo { self.tools.can_redo } else { self.tools.can_undo }) {
            return;
        }
        self.tools.error = None;
        self.send(Command::SceneHistory { redo }, cx);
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

    pub(super) fn history_controls(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let mut row = card(theme).flex().items_center().gap(px(SPACE_XS)).p(px(SPACE_XS));
        let narrow = self.area.get().is_some_and(|(b, _)| f32::from(b.size.width) < 450.);
        let idle = self.tools.drag.is_none() && !self.tools.waiting;
        for (id, glyph, redo, available, tip) in [
            ("scene-undo", Icon::Undo, false, self.tools.can_undo, "Undo scene edit (Ctrl+Z)"),
            ("scene-redo", Icon::Redo, true, self.tools.can_redo, "Redo scene edit (Ctrl+Shift+Z)"),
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
        let mut overlay = div()
            .absolute()
            .top(px(if narrow { 56. } else { SPACE_SM }))
            .left(px(SPACE_SM))
            .flex()
            .flex_col()
            .items_start()
            .gap(px(SPACE_XS))
            .child(own_presses(row));
        if !self.crowded() {
            overlay = overlay.children(self.messages(theme, cx));
        }
        overlay
    }

    /// The side panel would cover what stands at the left.
    pub(super) fn crowded(&self) -> bool {
        self.side.is_some() && self.area.get().is_some_and(|(b, _)| f32::from(b.size.width) < 620.)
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

    pub(super) fn selection_changed(&mut self, selection: Option<Gizmo>, cx: &mut Context<Self>) {
        if self.tools.selected.map(|s| s.id) != selection.map(|s| s.id) {
            self.tools.drag = None;
            self.tools.pending = None;
            self.tools.error = None;
        }
        self.tools.selected = selection;
        self.tools.waiting = false;
        if let Some(command) = self.tools.pending.take() {
            self.tools.waiting = true;
            self.send(command, cx);
        }
        // Not for the pictures of a drag: the values settle when it ends.
        if self.tools.drag.is_none() {
            self.inspect_selected(cx);
            self.ask_tree(cx);
        }
    }

    pub(super) fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        if let Some(mut d) = self.tools.drag.take() {
            d.delta = 0.;
            self.tools.pending = None;
            self.tools.waiting = false;
            self.send(d.command(self.tools.tool, false), cx);
        }
    }

    pub(super) fn transform_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if self.run != Run::Stopped || self.tools.selected.is_none() {
            return false;
        }
        if key == "escape" {
            self.cancel_drag(cx);
            return true;
        }
        if self.tools.drag.is_some() {
            return true;
        }
        self.tools.tool = match key {
            "w" => Tool::Move,
            "e" => Tool::Rotate,
            "r" => Tool::Scale,
            _ => return false,
        };
        cx.notify();
        true
    }

    pub(super) fn transform_drag(
        &mut self,
        at: Point<Pixels>,
        commit: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(d) = self.tools.drag.as_mut() else {
            return false;
        };
        let dx = f32::from(at.x - d.start.x);
        let dy = f32::from(at.y - d.start.y);
        let delta =
            distance(dx * d.direction[0] + dy * d.direction[1], self.tools.tool, self.tools.free);
        if !commit && d.delta == delta {
            return true;
        }
        d.delta = delta;
        let cmd = d.command(self.tools.tool, commit);
        if commit {
            self.tools.drag = None;
            self.tools.pending = None;
            self.tools.waiting = false;
        } else if self.tools.waiting {
            // Keep only the latest preview while a frame is in flight.
            self.tools.pending = Some(cmd);
            cx.notify();
            return true;
        } else {
            self.tools.waiting = true;
        }
        self.send(cmd, cx);
        true
    }

    pub(super) fn handles(&self, g: Gizmo, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let mut layer = div().absolute().inset_0();
        let Some((area, scale)) = self.area.get() else {
            return layer;
        };
        let Some((_, w, h)) = self.displayed else {
            return layer;
        };
        let (width, height) = (f32::from(area.size.width), f32::from(area.size.height));
        let (fw, fh) = (w as f32 / scale, h as f32 / scale);
        let x = width * 0.5 + (g.pivot[0] - 0.5) * fw;
        let y = height * 0.5 + (g.pivot[1] - 0.5) * fh;
        let origin = point(px(x), px(y));
        let tool = self.tools.tool;
        let basis = if tool == Tool::Scale { g.local_axes } else { g.parent_axes };
        let mut directions = Vec::<[f32; 2]>::new();
        for (axis, [a, b]) in basis.into_iter().enumerate() {
            let len = (a * fw).hypot(b * fh);
            let mut dir = if len < 0.001 { [-0.707, 0.707] } else { [a * fw / len, b * fh / len] };
            // A camera looking straight down an axis can project two
            // handles onto one pixel. Fan those handles apart.
            for _ in 0..6 {
                if !directions.iter().any(|v| v[0] * dir[0] + v[1] * dir[1] > 0.84) {
                    break;
                }
                dir = [0.8 * dir[0] - 0.6 * dir[1], 0.6 * dir[0] + 0.8 * dir[1]];
            }
            directions.push(dir);
            let end = point(px(x + dir[0] * 58.), px(y + dir[1] * 58.));
            let color = gpui::rgb([0xff757a, 0x5fe1a3, 0x75acff][axis]);
            let name = ["X", "Y", "Z"][axis];
            let active = self.tools.drag.is_some_and(|d| d.axis == axis);
            let stem = canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let mut line = PathBuilder::stroke(px(2.));
                    line.move_to(bounds.origin + origin);
                    line.line_to(bounds.origin + end);
                    if let Ok(path) = line.build() {
                        window.paint_path(path, color);
                    }
                },
            )
            .absolute()
            .inset_0();
            let handle = div()
                .id(("scene-axis", axis))
                .absolute()
                .left(end.x - px(12.))
                .top(end.y - px(12.))
                .size(px(24.))
                .rounded(px(if tool == Tool::Scale { 5. } else { 12. }))
                .shadow_sm()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .border_1()
                .border_color(color)
                .bg(if active { color } else { theme.bg_raised })
                .text_color(if active { theme.bg } else { color })
                .text_size(px(12.))
                .hover(move |s| s.bg(color).text_color(gpui::rgb(0x14191f)))
                .child(name)
                .tooltip(bhippi_ui::kit::tooltip(format!(
                    "Drag {name} along the handle · Esc cancels"
                )))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        window.focus(&this.focus);
                        this.tools.error = None;
                        this.tools.drag = Some(Drag {
                            start: e.position,
                            direction: dir,
                            selection: g,
                            axis,
                            delta: 0.,
                        });
                        cx.notify();
                    }),
                );
            layer = layer.child(stem).child(handle);
        }
        let mut row = card(theme).flex().items_center().p(px(SPACE_XS)).gap(px(SPACE_XS));
        for (mode, id, icon, tip) in [
            (Tool::Move, "move", Icon::Move, "Move (W)"),
            (Tool::Rotate, "rotate", Icon::RotateObject, "Rotate (E)"),
            (Tool::Scale, "scale", Icon::ScaleObject, "Scale (R)"),
        ] {
            row = row.child(
                button(id, icon, mode == tool, theme)
                    .tooltip(bhippi_ui::kit::tooltip(tip))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        window.focus(&this.focus);
                        this.tools.tool = mode;
                        cx.notify();
                    })),
            );
        }
        row = row
            .child(divider(theme))
            .child(
                button("snap", Icon::SnapMagnet, !self.tools.free, theme)
                    .tooltip(bhippi_ui::kit::tooltip("Toggle snapping"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        window.focus(&this.focus);
                        this.tools.free = !this.tools.free;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .px(px(SPACE_XS))
                    .text_size(px(TEXT_META))
                    .text_color(theme.text)
                    .child(if self.tools.free { "Free" } else { tool.label() }),
            );
        let mut bar = div()
            .absolute()
            .bottom(px(SPACE_SM))
            .left_0()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(SPACE_XS));
        if let Some(d) = self.tools.drag {
            let t = tool.apply(d.selection.transform, d.axis, d.delta);
            let value = match tool {
                Tool::Move => format!("{:.2} m", t.translation[d.axis]),
                Tool::Rotate => format!("{:+.1}°", d.delta),
                Tool::Scale => format!("{:.2}×", t.scale[d.axis]),
            };
            bar = bar.child(card(theme).p(px(SPACE_SM)).child(fact(
                ["X", "Y", "Z"][d.axis],
                value,
                theme,
            )));
        }
        layer.child(bar.px(px(SPACE_SM)).children(self.strip(theme, cx)).child(own_presses(row)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn snapped_drag_is_relative_to_gesture_start() {
        let t = Transform::default();
        assert_eq!(distance(40., Tool::Move, false), 0.5);
        assert_eq!(distance(-20., Tool::Rotate, false), -15.);
        assert_eq!(Tool::Scale.apply(t, 1, distance(20., Tool::Scale, false)).scale, [1., 1.1, 1.]);
        let rotated = Tool::Rotate.apply(t, 2, 15.);
        assert!((rotated.matrix()[0][1] - 15f32.to_radians().sin()).abs() < 1e-5);
        assert_eq!(distance(10., Tool::Move, true), 0.125);
    }
}
