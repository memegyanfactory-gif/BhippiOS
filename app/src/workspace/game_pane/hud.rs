//! HUD editing in the viewport (engine plan G4.6): the selected widget with
//! its outline, handles, anchor and the device's safe area. Dragging shows
//! the widget through the player's own layout and saves once on release.
//! Works while the game is stopped or paused.
use super::*;
use bhippi_engine::control::Widget;
use bhippi_engine::files::kinds::{Anchor, UiKind};
use bhippi_engine::hud::reanchor;
use bhippi_engine::inspect::Change;
use bhippi_ui::{TextInput, TextInputEvent};
use gpui::{Focusable, PathBuilder, Point, SharedString, Subscription, point};
use serde_json::json;

/// The smallest a widget can be dragged to, and the grid, in picture pixels.
const LEAST: f32 = 8.;
const GRID: f32 = 4.;
const HANDLE: f32 = 10.;

struct Drag {
    start: Point<Pixels>,
    /// Which sides move: -1 left or top, 1 right or bottom; both 0 moves all.
    edge: [i8; 2],
    from: Widget,
    rect: [f32; 4],
    clicks: usize,
}

struct TextEdit {
    id: String,
    input: Entity<TextInput>,
    _events: [Subscription; 2],
}

#[derive(Default)]
pub(super) struct HudTools {
    drag: Option<Drag>,
    /// A preview is on its way; only the newest one waits behind it.
    waiting: bool,
    pending: bool,
    anchors: bool,
    text: Option<TextEdit>,
    /// Opens the text as soon as there is a window to do it in.
    text_soon: bool,
}

impl HudTools {
    pub(super) fn dragging(&self) -> bool {
        self.drag.is_some()
    }
    pub(super) fn demo(&mut self, text: bool) {
        self.anchors = !text;
        self.text_soon = text;
    }
}

/// Where a drag by `by` picture pixels puts the widget.
fn dragged(from: [f32; 4], edge: [i8; 2], by: [f32; 2], free: bool) -> [f32; 4] {
    let mut rect = from;
    for axis in 0..2 {
        let step = |v: f32| if free { v.round() } else { (v / GRID).round() * GRID };
        let by = step(by[axis]);
        let (at, size) = (from[axis], from[axis + 2]);
        match edge[axis] {
            0 if edge == [0, 0] => rect[axis] = at + by,
            1 => rect[axis + 2] = (size + by).max(LEAST),
            -1 => {
                rect[axis + 2] = (size - by).max(LEAST);
                rect[axis] = at + size - rect[axis + 2];
            }
            _ => {}
        }
    }
    rect
}

/// The file's values for a widget at `rect`. A size of 0 (fit the content)
/// stays 0 on an axis that was not resized.
fn changes(w: &Widget, edge: [i8; 2], rect: [f32; 4]) -> Vec<Change> {
    let [rect, parent] = [rect, w.parent].map(|r| r.map(|v| v / w.scale));
    let mut size = w.size;
    for axis in 0..2 {
        if edge[axis] != 0 {
            size[axis] = rect[axis + 2];
        }
    }
    let (offset, size) = reanchor(w.anchor, rect, size, parent);
    let value = |v: [f32; 2]| json!(v.map(|n| (f64::from(n) * 100.).round() / 100.));
    let mut out = vec![Change { path: "/offset".into(), value: Some(value(offset)) }];
    if edge != [0, 0] || w.anchor == Anchor::Stretch {
        out.push(Change { path: "/size".into(), value: Some(value(size)) });
    }
    out
}

/// What a device covers, in its own points: left, top, right, bottom, and
/// the width it is measured on.
fn safe_area(device: Device) -> Option<([f32; 4], f32)> {
    match device {
        Device::Desktop => None,
        Device::PhonePortrait => Some(([0., 47., 0., 34.], 390.)),
        Device::PhoneLandscape => Some(([47., 0., 47., 21.], 844.)),
        Device::Tablet => Some(([0., 24., 0., 20.], 820.)),
    }
}

/// The safe part of a picture `w` by `h`.
fn safe_rect(device: Device, (w, h): (u32, u32)) -> Option<[f32; 4]> {
    let ([l, t, r, b], width) = safe_area(device)?;
    let s = w as f32 / width;
    Some([l * s, t * s, w as f32 - (l + r) * s, h as f32 - (t + b) * s])
}

fn within(inner: [f32; 4], outer: [f32; 4]) -> bool {
    inner[0] >= outer[0] - 0.5
        && inner[1] >= outer[1] - 0.5
        && inner[0] + inner[2] <= outer[0] + outer[2] + 0.5
        && inner[1] + inner[3] <= outer[1] + outer[3] + 0.5
}

/// The anchor point as parts of the width and height.
fn anchor_at(a: Anchor) -> [f32; 2] {
    let x = match a {
        Anchor::TopLeft | Anchor::Left | Anchor::BottomLeft => 0.,
        Anchor::TopRight | Anchor::Right | Anchor::BottomRight => 1.,
        _ => 0.5,
    };
    let y = match a {
        Anchor::TopLeft | Anchor::Top | Anchor::TopRight => 0.,
        Anchor::BottomLeft | Anchor::Bottom | Anchor::BottomRight => 1.,
        _ => 0.5,
    };
    [x, y]
}

const ANCHORS: [(Anchor, &str); 9] = [
    (Anchor::TopLeft, "Top left"),
    (Anchor::Top, "Top"),
    (Anchor::TopRight, "Top right"),
    (Anchor::Left, "Left"),
    (Anchor::Center, "Centre"),
    (Anchor::Right, "Right"),
    (Anchor::BottomLeft, "Bottom left"),
    (Anchor::Bottom, "Bottom"),
    (Anchor::BottomRight, "Bottom right"),
];

impl GamePane {
    fn hud_editable(&self) -> bool {
        matches!(self.run, Run::Stopped | Run::Paused) && !self.standalone
    }

    /// The picture's top left in the pane, and its pixels per pane point.
    pub(super) fn picture_frame(&self) -> Option<([f32; 2], f32)> {
        let (area, scale) = self.area.get()?;
        let (_, w, h) = self.displayed?;
        let (width, height) = (f32::from(area.size.width), f32::from(area.size.height));
        Some(([(width - w as f32 / scale) / 2., (height - h as f32 / scale) / 2.], scale))
    }

    /// Another widget, or none, is selected.
    pub(super) fn hud_changed(&mut self) {
        let text_soon = self.hud.text_soon && self.scene.state.widget.is_some();
        let anchors = self.hud.anchors && self.scene.state.widget.is_some();
        self.hud = HudTools { text_soon, anchors, ..Default::default() };
    }

    /// A double click on the stage: the text of what it selects opens.
    pub(super) fn text_after_pick(&mut self) {
        self.hud.text_soon = true;
    }

    fn hud_send(&mut self, changes: Vec<Change>, commit: bool, cx: &mut Context<Self>) {
        if let Some(id) = self.scene.state.widget.as_ref().map(|w| w.id.clone()) {
            self.send(Command::HudFields { id, changes, commit }, cx);
        }
    }

    /// A picture came: the next preview can go.
    pub(super) fn hud_shown(&mut self, cx: &mut Context<Self>) {
        self.hud.waiting = false;
        if std::mem::take(&mut self.hud.pending)
            && let Some(d) = &self.hud.drag
        {
            let changes = changes(&d.from, d.edge, d.rect);
            self.hud.waiting = true;
            self.hud_send(changes, false, cx);
        }
    }

    fn hold_widget(
        &mut self,
        e: &MouseDownEvent,
        edge: [i8; 2],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        self.device_menu = false;
        self.more_menu = false;
        window.focus(&self.focus);
        if let Some(from) = self.scene.state.widget.clone() {
            let rect = from.rect;
            self.hud.drag =
                Some(Drag { start: e.position, edge, from, rect, clicks: e.click_count });
        }
        cx.notify();
    }

    /// The pointer moved or was let go; false when no widget is held.
    pub(super) fn hud_drag(
        &mut self,
        at: Point<Pixels>,
        commit: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((_, scale)) = self.area.get() else { return false };
        let free = self.tools.free();
        let Some(d) = self.hud.drag.as_mut() else { return false };
        let by = [f32::from(at.x - d.start.x) * scale, f32::from(at.y - d.start.y) * scale];
        let rect = dragged(d.from.rect, d.edge, by, free);
        let moved = rect != d.rect;
        d.rect = rect;
        if !commit {
            if moved {
                if self.hud.waiting {
                    self.hud.pending = true;
                } else {
                    self.hud.pending = true;
                    self.hud_shown(cx);
                }
                cx.notify();
            }
            return true;
        }
        let d = self.hud.drag.take().expect("there above");
        self.hud.pending = false;
        if d.rect == d.from.rect {
            // A click: what is under the pointer, or the text of this one.
            self.hud_send(Vec::new(), false, cx);
            if d.clicks >= 2 {
                self.hud.text_soon = true;
                cx.notify();
            } else {
                self.pick_at(at, cx);
            }
            return true;
        }
        self.tools.error = None;
        self.hud_send(changes(&d.from, d.edge, d.rect), true, cx);
        // Shown here at once; the player's answer settles it.
        if let Some(w) = self.scene.state.widget.as_mut() {
            w.rect = d.rect;
        }
        true
    }

    pub(super) fn cancel_hud_drag(&mut self, cx: &mut Context<Self>) -> bool {
        if self.hud.drag.take().is_none() {
            return false;
        }
        self.hud.pending = false;
        self.hud_send(Vec::new(), false, cx);
        true
    }

    pub(super) fn set_anchor(&mut self, anchor: Anchor, cx: &mut Context<Self>) {
        self.tools.error = None;
        let value = serde_json::to_value(anchor).ok();
        self.hud_send(vec![Change { path: "/anchor".into(), value }], true, cx);
    }

    /// Opens the text box asked for, now that there is a window.
    pub(super) fn open_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.hud.text_soon || !self.hud_editable() {
            return;
        }
        let Some(w) = self.scene.state.widget.clone() else { return };
        self.hud.text_soon = false;
        if !matches!(w.kind, UiKind::Text | UiKind::Button) || self.hud.text.is_some() {
            return;
        }
        let input = cx.new(|cx| {
            let mut i = TextInput::new(cx);
            i.set_compact(true);
            i.set_max_lines(4, cx);
            i.set_text(w.text.clone().unwrap_or_default(), cx);
            i
        });
        let submit = cx.subscribe(&input, |this, _, event, cx| {
            if matches!(event, TextInputEvent::Submit(_)) {
                this.close_text(true, cx);
            }
        });
        let handle = input.read(cx).focus_handle(cx);
        let blur = cx.on_blur(&handle, window, |this, _, cx| this.close_text(true, cx));
        window.focus(&handle);
        self.hud.text = Some(TextEdit { id: w.id, input, _events: [submit, blur] });
    }

    fn close_text(&mut self, save: bool, cx: &mut Context<Self>) {
        let Some(edit) = self.hud.text.take() else { return };
        cx.notify();
        let text = edit.input.read(cx).text().to_string();
        let Some(w) = &self.scene.state.widget else { return };
        if !save || w.id != edit.id || w.text.as_deref().unwrap_or_default() == text {
            return;
        }
        self.tools.error = None;
        self.hud_send(vec![Change { path: "/text".into(), value: Some(json!(text)) }], true, cx);
    }

    // ------------------------------------------------------------ looks

    /// The anchor button of the strip, and whether the widget is where a
    /// device covers it.
    pub(super) fn widget_actions(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let covered = self.scene.state.widget.as_ref().is_some_and(|w| {
            let picture = self.displayed.map(|(_, w, h)| (w, h));
            picture
                .and_then(|p| safe_rect(self.device, p))
                .is_some_and(|safe| w.kind != UiKind::Panel && !within(w.rect, safe))
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .when(covered, |d| {
                d.child(
                    div()
                        .id("hud-covered")
                        .size(px(BUTTON))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(Icon::AlertTriangle).size(px(14.)).text_color(theme.warn))
                        .tooltip(bhippi_ui::kit::tooltip("Partly outside this device's safe area")),
                )
            })
            .child(
                button("hud-anchor", Icon::Compass, self.hud.anchors, theme)
                    .tooltip(bhippi_ui::kit::tooltip("Anchor: what the widget keeps its place to"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.hud.anchors = !this.hud.anchors;
                        cx.notify();
                    })),
            )
    }

    fn anchor_picker(&self, w: &Widget, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let hover = theme.bg_hover;
        let grid = div().grid().grid_cols(3).gap(px(2.)).children(ANCHORS.map(|(a, name)| {
            let on = w.anchor == a;
            let [x, y] = anchor_at(a);
            let at = |part: f32| px(4. + part * 10.);
            div()
                .id(name)
                .relative()
                .size(px(22.))
                .rounded(px(4.))
                .cursor_pointer()
                .bg(if on { theme.bg_active } else { theme.bg })
                .hover(move |s| s.bg(hover))
                .child(
                    div().absolute().left(at(x)).top(at(y)).size(px(4.)).rounded_full().bg(if on {
                        theme.accent
                    } else {
                        theme.text_muted
                    }),
                )
                .tooltip(bhippi_ui::kit::tooltip(name))
                .on_click(cx.listener(move |this, _, _, cx| this.set_anchor(a, cx)))
        }));
        own_presses(
            card(theme)
                .flex()
                .items_center()
                .gap(px(SPACE_XS))
                .p(px(SPACE_XS))
                .child(grid)
                .child(divider(theme))
                .child(
                    button("anchor-stretch", Icon::Maximize, w.anchor == Anchor::Stretch, theme)
                        .tooltip(bhippi_ui::kit::tooltip("Stretch with the parent"))
                        .on_click(
                            cx.listener(|this, _, _, cx| this.set_anchor(Anchor::Stretch, cx)),
                        ),
                ),
        )
    }

    /// Everything drawn over the picture for the selected widget.
    pub(super) fn hud_layer(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let w = self.scene.state.widget.as_ref().filter(|_| self.hud_editable())?;
        let ([ox, oy], scale) = self.picture_frame()?;
        let (_, pw, ph) = self.displayed?;
        let rect = self.hud.drag.as_ref().map_or(w.rect, |d| d.rect);
        let x = move |v: f32| px(ox + v / scale);
        let y = move |v: f32| px(oy + v / scale);
        let mut layer = div().absolute().inset_0();

        // The parent, the line to the anchor, and what the device covers.
        let (parent, anchor) = (w.parent, anchor_at(w.anchor));
        let safe = safe_rect(self.device, (pw, ph));
        let (accent, warn, faint) = (theme.accent, theme.warn, theme.border);
        layer = layer.child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let o = bounds.origin;
                    let frame = |r: [f32; 4]| {
                        let size = gpui::size(px(r[2] / scale), px(r[3] / scale));
                        Bounds::new(o + point(x(r[0]), y(r[1])), size)
                    };
                    let dashed = gpui::BorderStyle::Dashed;
                    window.paint_quad(gpui::outline(frame(parent), faint, dashed));
                    if let Some(safe) = safe {
                        window.paint_quad(gpui::outline(frame(safe), warn, dashed));
                    }
                    let on =
                        |r: [f32; 4]| point(x(r[0] + r[2] * anchor[0]), y(r[1] + r[3] * anchor[1]));
                    let (a, b) = (on(parent), on(rect));
                    let mut line = PathBuilder::stroke(px(1.));
                    line.move_to(o + a);
                    line.line_to(o + b);
                    if let Ok(path) = line.build() {
                        window.paint_path(path, accent);
                    }
                    let dot =
                        Bounds::new(o + a - point(px(4.), px(4.)), gpui::size(px(8.), px(8.)));
                    window.paint_quad(gpui::fill(dot, accent).corner_radii(px(4.)));
                },
            )
            .absolute()
            .inset_0(),
        );
        layer = layer.child(
            div()
                .id("hud-widget")
                .absolute()
                .left(x(rect[0]))
                .top(y(rect[1]))
                .w(px(rect[2] / scale))
                .h(px(rect[3] / scale))
                .border_1()
                .border_color(theme.accent)
                .cursor_move()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, e, window, cx| this.hold_widget(e, [0, 0], window, cx)),
                ),
        );
        for edge in [[-1, -1], [0, -1], [1, -1], [-1, 0], [1, 0], [-1, 1], [0, 1], [1, 1]] {
            let part = |e: i8| (f32::from(e) + 1.) / 2.;
            let (hx, hy) = (rect[0] + rect[2] * part(edge[0]), rect[1] + rect[3] * part(edge[1]));
            let h = div()
                .id(SharedString::from(format!("hud-edge-{}-{}", edge[0], edge[1])))
                .absolute()
                .left(x(hx) - px(HANDLE / 2.))
                .top(y(hy) - px(HANDLE / 2.))
                .size(px(HANDLE))
                .rounded(px(2.))
                .border_1()
                .border_color(theme.accent)
                .bg(theme.bg_raised);
            let h = match edge {
                [0, _] => h.cursor_ns_resize(),
                [_, 0] => h.cursor_ew_resize(),
                [a, b] if a == b => h.cursor_nwse_resize(),
                _ => h.cursor_nesw_resize(),
            };
            layer = layer.child(h.on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e, window, cx| this.hold_widget(e, edge, window, cx)),
            ));
        }
        if let Some(edit) = &self.hud.text {
            layer = layer.child(own_presses(
                card(theme)
                    .absolute()
                    .left(x(rect[0]))
                    .top(y(rect[1]))
                    .w(px((rect[2] / scale).max(180.)))
                    .border_color(theme.accent)
                    .px(px(SPACE_SM))
                    .py(px(SPACE_XS))
                    .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                        if e.keystroke.key == "escape" {
                            cx.stop_propagation();
                            this.close_text(false, cx);
                            window.focus(&this.focus);
                        }
                    }))
                    .child(edit.input.clone()),
            ));
        }
        let mut bar = div()
            .absolute()
            .bottom(px(SPACE_SM))
            .left_0()
            .w_full()
            .px(px(SPACE_SM))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(SPACE_XS));
        if self.hud.drag.is_some() {
            let pair = |a: f32, b: f32| format!("{a:.0} × {b:.0}");
            bar = bar.child(
                card(theme)
                    .p(px(SPACE_SM))
                    .flex()
                    .gap(px(SPACE_MD))
                    .child(fact("Place", format!("{:.0}, {:.0}", rect[0], rect[1]), theme))
                    .child(fact("Size", pair(rect[2], rect[3]), theme)),
            );
        } else if self.hud.anchors {
            bar = bar.child(self.anchor_picker(w, theme, cx));
        }
        Some(layer.child(bar.children(self.strip(theme, cx))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn widget(anchor: Anchor, rect: [f32; 4], size: [f32; 2]) -> Widget {
        Widget {
            id: "w".into(),
            kind: UiKind::Text,
            rect,
            parent: [0., 0., 400., 200.],
            anchor,
            offset: [0.; 2],
            size,
            text: None,
            scale: 1.,
        }
    }

    #[test]
    fn edges_move_their_side_and_the_middle_moves_all() {
        let from = [40., 40., 100., 20.];
        assert_eq!(dragged(from, [0, 0], [9., -5.], false), [48., 36., 100., 20.]);
        assert_eq!(dragged(from, [0, 0], [9., -5.], true), [49., 35., 100., 20.]);
        assert_eq!(dragged(from, [1, 0], [20., 50.], false), [40., 40., 120., 20.]);
        assert_eq!(dragged(from, [-1, -1], [20., 8.], false), [60., 48., 80., 12.]);
        // Never turned inside out: the far side stays.
        assert_eq!(dragged(from, [-1, 0], [500., 0.], false), [132., 40., 8., 20.]);
    }

    #[test]
    fn the_file_gets_offsets_from_the_anchor() {
        let w = widget(Anchor::BottomRight, [300., 150., 80., 30.], [0., 30.]);
        let moved = changes(&w, [0, 0], [290., 140., 80., 30.]);
        assert_eq!(moved.len(), 1, "a fitted size stays fitted");
        assert_eq!(moved[0].value, Some(json!([30.0, 30.0])));
        let wider = changes(&w, [-1, 0], [280., 150., 100., 30.]);
        assert_eq!(wider[0].value, Some(json!([20.0, 20.0])));
        assert_eq!(wider[1].value, Some(json!([100.0, 30.0])));
        let w = widget(Anchor::Stretch, [10., 10., 380., 180.], [10., 10.]);
        let moved = changes(&w, [0, 0], [20., 10., 380., 180.]);
        assert_eq!(moved[0].value, Some(json!([20.0, 10.0])));
        assert_eq!(moved[1].value, Some(json!([0.0, 10.0])));
    }

    #[test]
    fn the_safe_area_scales_with_the_picture() {
        assert_eq!(safe_rect(Device::Desktop, (800, 600)), None);
        let safe = safe_rect(Device::PhonePortrait, (780, 1688)).unwrap();
        assert_eq!(safe, [0., 94., 780., 1688. - 162.]);
        assert!(within([10., 100., 50., 20.], safe));
        assert!(!within([10., 10., 50., 20.], safe), "under the notch");
    }
}
