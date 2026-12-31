//! The inspector (engine plan G4.4): a strip with the selected object's key
//! values over the viewport, and every field of its components in the side
//! panel. The player owns the values: an edit is sent to it, checked there
//! and saved to the scene file as one undoable step. What it refuses shows
//! by the field, with the typed text left to correct.
use super::*;
use std::collections::{HashMap, HashSet};

use bhippi_engine::inspect::{Change, Details, Field, FieldKind, from_degrees, to_degrees};
use bhippi_engine::world::{EngineError, StableId};
use bhippi_ui::theme::{SPACE_2XS, TEXT_CAPS};
use bhippi_ui::{TextInput, TextInputEvent};
use gpui::{Focusable, SharedString, Subscription};
use serde_json::{Value, json};

/// Space at the right of the fields, for the scrollbar.
const BAR_ROOM: f32 = 16.;

/// One text box of a field (a vector has one for each number).
struct Entry {
    component: String,
    path: String,
    index: usize,
    input: Entity<TextInput>,
    /// The saved value as text: what differs from it was typed.
    shown: String,
    _events: [Subscription; 2],
}

#[derive(Default)]
pub(super) struct Inspector {
    pub(super) details: Option<Box<Details>>,
    boxes: HashMap<String, Entry>,
    /// By field: what is wrong with the typed value.
    errors: HashMap<String, String>,
    /// The field whose choices are open.
    menu: Option<String>,
    folded: HashSet<String>,
    /// The values changed since the boxes were last filled.
    fresh: bool,
    /// Smoke: what to show once something is selected.
    demo: Option<&'static str>,
}

fn field_key(component: &str, path: &str) -> String {
    format!("{component}{path}")
}

fn number_text(n: f64, places: usize) -> String {
    if n != 0.0 && n.abs() < 0.5 * 10f64.powi(-(places as i32)) && places > 2 {
        return n.to_string();
    }
    let s = format!("{n:.places$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { &s };
    if s == "-0" { "0".into() } else { s.into() }
}

fn numbers(value: &Value) -> Vec<f64> {
    value.as_array().into_iter().flatten().filter_map(Value::as_f64).collect()
}

fn degrees(value: &Value) -> [f64; 3] {
    let q: [f64; 4] = numbers(value).try_into().unwrap_or([0., 0., 0., 1.]);
    to_degrees(q)
}

/// The text of each box the field has; none for a field without boxes.
fn texts(f: &Field) -> Vec<String> {
    match f.kind {
        // Left out: an empty box to type in, when there is one box.
        FieldKind::Number { .. } | FieldKind::Text if f.value.is_null() => vec![String::new()],
        _ if f.value.is_null() => Vec::new(),
        FieldKind::Number { .. } => {
            f.value.as_f64().map(|n| number_text(n, 4)).into_iter().collect()
        }
        FieldKind::Text => f.value.as_str().map(str::to_string).into_iter().collect(),
        FieldKind::Vector { .. } | FieldKind::Color { .. } => {
            numbers(&f.value).into_iter().map(|n| number_text(n, 4)).collect()
        }
        FieldKind::Rotation => degrees(&f.value).map(|n| number_text(n, 2)).into(),
        _ => Vec::new(),
    }
}

/// The field's value with the box at `index` holding `text`.
fn typed(f: &Field, index: usize, text: &str) -> Result<Value, String> {
    let single = matches!(f.kind, FieldKind::Number { .. } | FieldKind::Text);
    if f.optional && single && text.trim().is_empty() {
        return Ok(Value::Null);
    }
    if f.kind == FieldKind::Text {
        return Ok(json!(text));
    }
    let n = f.kind.number(text)?;
    Ok(match f.kind {
        FieldKind::Rotation => {
            let mut angles = degrees(&f.value);
            angles[index] = n;
            json!(from_degrees(angles))
        }
        FieldKind::Vector { .. } | FieldKind::Color { .. } => {
            let mut value = f.value.clone();
            value[index] = json!(n);
            value
        }
        _ => f.kind.number_value(n),
    })
}

/// "top_down" as "Top down", "assets/models/a.glb" as "a.glb".
fn shown_name(value: &str) -> String {
    let mut s = value.rsplit('/').next().unwrap_or(value).to_string();
    if !s.contains('.') {
        s = s.replace(['_', '-'], " ");
        if let Some(first) = s.get_mut(..1) {
            first.make_ascii_uppercase();
        }
    }
    s
}

pub(super) fn glyph_of(component: &str) -> Icon {
    match component {
        "transform" => Icon::Move,
        "mesh" => Icon::Cube,
        "light" => Icon::Sun,
        "sky" => Icon::Daylight,
        "environment" => Icon::Globe,
        "camera" | "camera-2d" => Icon::Camera,
        "audio-source" | "audio-listener" => Icon::VolumeUp,
        "sprite" => Icon::FileImage,
        "animation" | "sprite-animation" => Icon::Play,
        "tilemap" => Icon::Grid,
        "emitter" => Icon::Flame,
        "collider" | "collider-2d" => Icon::Bounds,
        "ui-text" => Icon::Type,
        c if c.starts_with("character") || c.starts_with("move") => Icon::Gamepad,
        _ => Icon::Nodes,
    }
}

impl Inspector {
    pub(super) fn name(&self) -> Option<&str> {
        self.details.as_ref().map(|d| d.name.as_str())
    }

    fn field(&self, component: &str, path: &str) -> Option<&Field> {
        let part = self.details.as_ref()?.parts.iter().find(|p| p.component == component)?;
        part.fields.iter().find(|f| f.path == path)
    }

    fn set_local(&mut self, component: &str, change: &Change) {
        let part = self
            .details
            .as_mut()
            .and_then(|d| d.parts.iter_mut().find(|p| p.component == component));
        if let Some(f) = part.and_then(|p| p.fields.iter_mut().find(|f| f.path == change.path)) {
            f.value = change.value.clone().unwrap_or_default();
        }
    }

    /// What the mesh is now: its file, or its built-in shape.
    /// Whether the selected object's mesh is shown; none without a mesh.
    pub(super) fn mesh_seen(&self) -> Option<bool> {
        self.field("mesh", "/visible").and_then(|f| f.value.as_bool())
    }

    pub(super) fn selected_model(&self, id: StableId) -> Option<&str> {
        let details = self.details.as_ref()?;
        if details.id != id || details.widget.is_some() {
            return None;
        }
        self.field("mesh", "/model")?.value.as_str()
    }

    pub(super) fn mesh_name(&self) -> Option<String> {
        let value = |path| self.field("mesh", path).and_then(|f| f.value.as_str());
        value("/model").or_else(|| value("/primitive")).map(shown_name)
    }
}

impl GamePane {
    /// Asks the player for the selected object's values. Called when the
    /// picture of a finished edit or a new selection arrives.
    pub(super) fn inspect(&mut self, id: Option<StableId>, cx: &mut Context<Self>) {
        match id {
            Some(id) => self.send(Command::SceneInspect { id }, cx),
            None => self.inspected(None, cx),
        }
    }

    pub(super) fn inspected(&mut self, details: Option<Box<Details>>, cx: &mut Context<Self>) {
        let selected = self.tools.selected.map(|s| s.id);
        let widget = self.scene.state.widget.as_ref().map(|w| &w.id);
        // An answer about what was selected before.
        let details = details.filter(|d| match &d.widget {
            Some(w) => selected.is_none() && widget == Some(w),
            None => Some(d.id) == selected,
        });
        let whose = |d: &Option<Box<Details>>| d.as_ref().map(|d| (d.id, d.widget.clone()));
        if whose(&self.inspector.details) != whose(&details) {
            // Typed but not yet confirmed: it belongs to the object it was typed for.
            for key in self.inspector.boxes.keys().cloned().collect::<Vec<_>>() {
                self.commit_box(&key, cx);
            }
            self.inspector.boxes.clear();
            self.inspector.errors.clear();
            self.inspector.menu = None;
        }
        self.inspector.details = details;
        self.inspector.fresh = true;
        self.aim_library(cx);
        self.inspector_demo(cx);
        cx.notify();
    }

    /// Clears what belongs to the open scene (a load, Play, Stop).
    pub(super) fn reset_inspector(&mut self) {
        let old = std::mem::take(&mut self.inspector);
        self.inspector.folded = old.folded;
        self.inspector.demo = old.demo;
    }

    /// The fields are about to be shown: their boxes are filled again.
    pub(super) fn inspector_refresh(&mut self) {
        self.inspector.fresh = true;
    }

    /// A refused value: shown by its field. False when it is not on screen.
    pub(super) fn field_refused(&mut self, error: &EngineError, cx: &mut Context<Self>) -> bool {
        let Some((id, key)) = error.location.split_once('/') else { return false };
        let Some(d) = self.inspector.details.as_ref() else { return false };
        let shown = d.id;
        let part = key.split('/').next().unwrap_or_default();
        if !d.parts.iter().any(|p| p.component == part) {
            return false;
        }
        if id.parse() != Ok(shown.0) {
            return false;
        }
        self.inspector.errors.insert(key.to_string(), error.message.clone());
        // Back to the saved value under the typed text.
        self.inspect_selected(cx);
        true
    }

    pub(super) fn open_inspector(&mut self, cx: &mut Context<Self>) {
        if self.bench() {
            // Always there beside the picture.
            self.inspector.fresh = true;
            cx.notify();
            return;
        }
        self.side = Some(Side::Inspector);
        self.library = None;
        self.more_menu = false;
        self.device_menu = false;
        self.inspector.fresh = true;
        cx.notify();
    }

    fn change(&mut self, component: &str, changes: Vec<Change>, cx: &mut Context<Self>) {
        let Some((id, widget)) = self.inspector.details.as_ref().map(|d| (d.id, d.widget.clone()))
        else {
            return;
        };
        if self.run != Run::Stopped && !(self.run == Run::Paused && widget.is_some()) {
            return;
        }
        self.tools.error = None;
        for c in &changes {
            self.inspector.errors.remove(&field_key(component, &c.path));
            // Shown at once; the player's answer settles it.
            self.inspector.set_local(component, c);
        }
        self.inspector.menu = None;
        self.inspector.fresh = true;
        self.send(
            match widget {
                Some(id) => Command::HudFields { id, changes, commit: true },
                None => Command::SceneFields { id, component: component.into(), changes },
            },
            cx,
        );
    }

    /// Sends what was typed in a box, when it differs from what is saved.
    fn commit_box(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(b) = self.inspector.boxes.get_mut(key) else { return };
        let text = b.input.read(cx).text().to_string();
        let (component, path, index) = (b.component.clone(), b.path.clone(), b.index);
        let field = field_key(&component, &path);
        if text == b.shown {
            if self.inspector.errors.remove(&field).is_some() {
                cx.notify();
            }
            return;
        }
        let Some(f) = self.inspector.field(&component, &path) else { return };
        match typed(f, index, &text) {
            Ok(value) => {
                if let Some(b) = self.inspector.boxes.get_mut(key) {
                    b.shown = text;
                }
                let value = (!value.is_null()).then_some(value);
                self.change(&component, vec![Change { path, value }], cx);
            }
            Err(why) => {
                self.inspector.errors.insert(field, why);
                cx.notify();
            }
        }
    }

    /// Escape in a box: the saved value again.
    fn revert_box(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(b) = self.inspector.boxes.get(key) {
            let field = field_key(&b.component, &b.path);
            let shown = b.shown.clone();
            b.input.update(cx, |i, cx| i.set_text(shown, cx));
            self.inspector.errors.remove(&field);
        }
        window.focus(&self.focus);
        cx.notify();
    }

    /// Brings the text boxes in line with the values: new ones are made,
    /// and one whose value changed takes it, unless its text is being corrected.
    pub(super) fn fill_boxes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.inspector.fresh) {
            return;
        }
        let Some(details) = &self.inspector.details else { return };
        let mut wanted = Vec::new();
        for part in &details.parts {
            for f in &part.fields {
                for (index, text) in texts(f).into_iter().enumerate() {
                    wanted.push((part.component.clone(), f.path.clone(), index, text));
                }
            }
        }
        let mut seen = HashSet::new();
        for (component, path, index, text) in wanted {
            let field = field_key(&component, &path);
            let key = format!("{field}#{index}");
            seen.insert(key.clone());
            if let Some(b) = self.inspector.boxes.get_mut(&key) {
                if b.shown != text {
                    b.shown = text.clone();
                    if !self.inspector.errors.contains_key(&field) {
                        b.input.update(cx, |i, cx| i.set_text(text, cx));
                    }
                }
                continue;
            }
            let input = cx.new(|cx| {
                let mut i = TextInput::new(cx);
                i.set_compact(true);
                i.set_max_lines(1, cx);
                i.set_text(text.clone(), cx);
                i
            });
            let k = key.clone();
            let submit = cx.subscribe(&input, move |this, _, event, cx| {
                if matches!(event, TextInputEvent::Submit(_)) {
                    this.commit_box(&k, cx);
                }
            });
            let (k, handle) = (key.clone(), input.read(cx).focus_handle(cx));
            let blur = cx.on_blur(&handle, window, move |this, _, cx| this.commit_box(&k, cx));
            let b = Entry { component, path, index, input, shown: text, _events: [submit, blur] };
            self.inspector.boxes.insert(key, b);
        }
        self.inspector.boxes.retain(|k, _| seen.contains(k));
    }

    // ------------------------------------------------------------ looks

    /// The selected object at a glance: its name, place and mesh.
    pub(super) fn strip(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let d = self.inspector.details.as_ref()?;
        let open = self.showing(Side::Inspector);
        let pair = |label: &'static str, value: String| {
            div()
                .flex()
                .flex_none()
                .gap(px(SPACE_XS))
                .child(div().text_color(theme.text_muted).child(label))
                .child(div().text_color(theme.text).child(value))
        };
        let mut values = div().flex().items_center().flex_wrap().gap_x(px(10.));
        if let Some(w) = &self.scene.state.widget {
            let [x, y, width, height] = w.rect;
            for (name, n) in [("X", x), ("Y", y), ("W", width), ("H", height)] {
                values = values.child(pair(name, format!("{n:.0}")));
            }
        } else if let Some(f) = self.inspector.field("transform", "/translation") {
            for (name, n) in ["X", "Y", "Z"].into_iter().zip(numbers(&f.value)) {
                values = values.child(pair(name, number_text(n, 2)));
            }
        }
        let mesh = self.inspector.mesh_name();
        let row = card(theme)
            .id("scene-strip")
            .max_w_full()
            .flex()
            .items_center()
            .gap(px(SPACE_XS))
            .pl(px(SPACE_MD))
            .pr(px(SPACE_XS))
            .py(px(SPACE_XS))
            .text_size(px(TEXT_META))
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .flex_wrap()
                    .gap_x(px(10.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(SPACE_XS))
                            .max_w(px(150.))
                            .child(
                                icon(if d.widget.is_some() { Icon::Layout } else { Icon::Cube })
                                    .size(px(13.))
                                    .text_color(theme.accent),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(theme.text)
                                    .child(d.name.clone()),
                            ),
                    )
                    .child(values)
                    .children(mesh.map(|m| pair("Mesh", m))),
            )
            .child(divider(theme))
            .child(
                button("scene-inspect", Icon::List, open, theme)
                    .tooltip(bhippi_ui::kit::tooltip(if open {
                        "Hide fields"
                    } else {
                        "All fields"
                    }))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.side == Some(Side::Inspector) {
                            this.side = None;
                            cx.notify();
                        } else {
                            this.open_inspector(cx);
                        }
                    })),
            )
            .when(d.widget.is_some(), |r| r.child(self.widget_actions(theme, cx)))
            .child(self.actions(theme, cx));
        Some(own_presses(row).into_any_element())
    }

    pub(super) fn inspector_body(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let note = |glyph, title: &str, text: &str| {
            div()
                .p(px(SPACE_MD))
                .flex()
                .items_start()
                .gap(px(SPACE_MD))
                .child(icon(glyph).size(px(GLYPH)).text_color(theme.text_muted))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(TEXT_UI))
                                .text_color(theme.text)
                                .child(title.to_string()),
                        )
                        .child(
                            div()
                                .text_size(px(TEXT_META))
                                .text_color(theme.text_muted)
                                .child(text.to_string()),
                        ),
                )
                .into_any_element()
        };
        let paused_widget = self.run == Run::Paused && self.scene.state.widget.is_some();
        if self.run != Run::Stopped && !paused_widget {
            return note(Icon::Pause, "The game is running", "Stop it to change the scene.");
        }
        let Some(d) = &self.inspector.details else {
            return note(
                Icon::Cube,
                "Nothing selected",
                "Click an object in the scene to see its fields.",
            );
        };
        let mut list = div()
            .id("inspector-fields")
            .size_full()
            .max_h_full()
            .overflow_y_scroll()
            .flex()
            .flex_col();
        list = list.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(SPACE_MD))
                .pl(px(SPACE_MD))
                .pr(px(BAR_ROOM))
                .py(px(SPACE_SM))
                .text_size(px(TEXT_UI))
                .child(div().min_w_0().truncate().text_color(theme.text).child(d.name.clone()))
                .child(
                    div().flex_none().text_size(px(TEXT_META)).text_color(theme.text_muted).child(
                        match &self.scene.state.widget {
                            Some(w) => format!("HUD {:?}", w.kind).replace("HUD ", "HUD · "),
                            None => match bhippi_engine::files::prefab::split_id(d.id) {
                                Some((instance, child)) => format!("ID {child} in {instance}"),
                                None => format!("ID {}", d.id.0),
                            },
                        },
                    ),
                ),
        );
        list = list.children(self.origin_note(theme));
        for part in &d.parts {
            let folded = self.inspector.folded.contains(&part.component);
            let name = part.component.clone();
            let hover = theme.bg_hover;
            list = list.child(
                div()
                    .id(SharedString::from(format!("inspect-{name}")))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_SM))
                    .h(px(28.))
                    .pl(px(SPACE_MD))
                    .pr(px(BAR_ROOM))
                    .border_t_1()
                    .border_color(theme.border)
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .child(icon(glyph_of(&name)).size(px(13.)).text_color(theme.text_muted))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(TEXT_UI))
                            .text_color(theme.text)
                            .child(shown_name(&name)),
                    )
                    .child(
                        icon(if folded { Icon::ChevronRight } else { Icon::ChevronDown })
                            .size(px(12.))
                            .text_color(theme.text_muted),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.inspector.folded.remove(&name) {
                            this.inspector.folded.insert(name.clone());
                        }
                        cx.notify();
                    })),
            );
            if folded {
                continue;
            }
            let mut rows = div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(SPACE_SM))
                .pl(px(SPACE_MD))
                .pr(px(BAR_ROOM))
                .pt(px(SPACE_2XS))
                .pb(px(SPACE_MD));
            for f in &part.fields {
                // One row says what the mesh is: a file or a built-in shape.
                if (part.component.as_str(), f.path.as_str()) != ("mesh", "/primitive") {
                    rows = rows.child(self.field_row(&part.component, f, &d.files, theme, cx));
                }
            }
            if part.fields.is_empty() {
                rows = rows.child(
                    div()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_muted)
                        .child("No settings"),
                );
            }
            list = list.child(rows);
        }
        let frame = div().flex_1().min_h_0().flex().flex_col();
        bhippi_ui::scrollbar::vertical("inspector", frame, list, theme, window, cx)
            .into_any_element()
    }

    fn field_row(
        &self,
        component: &str,
        f: &Field,
        files: &[String],
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let key = field_key(component, &f.path);
        let is_mesh = key == "mesh/model";
        let error = self.inspector.errors.get(&key).cloned();
        let label = div()
            .id(SharedString::from(format!("label-{key}")))
            .min_w_0()
            .truncate()
            .text_size(px(TEXT_META))
            .text_color(theme.text_muted)
            .child(if is_mesh { "Mesh".to_string() } else { f.label.clone() });
        let label = if f.help.is_empty() {
            label
        } else {
            label.tooltip(bhippi_ui::kit::tooltip(f.help.clone()))
        };
        let names: Vec<&str> = match &f.kind {
            FieldKind::Vector { names } => names.iter().map(String::as_str).collect(),
            FieldKind::Color { .. } => vec!["R", "G", "B", "A"],
            FieldKind::Rotation => vec!["X°", "Y°", "Z°"],
            _ => Vec::new(),
        };
        let mut row = div().flex().flex_col().gap(px(3.));
        if !names.is_empty() {
            let mut head =
                div().flex().items_center().justify_between().gap(px(SPACE_SM)).child(label);
            if let FieldKind::Color { .. } = f.kind
                && let [r, g, b, ..] = numbers(&f.value)[..]
            {
                let color = gpui::Rgba { r: r as f32, g: g as f32, b: b as f32, a: 1. };
                head = head.child(
                    div()
                        .flex_none()
                        .w(px(28.))
                        .h(px(12.))
                        .rounded(px(3.))
                        .border_1()
                        .border_color(theme.border)
                        .bg(color),
                );
            }
            if f.optional {
                head = head.child(div().flex_1()).child(self.optional_switch(
                    component,
                    f,
                    names.len(),
                    theme,
                    cx,
                ));
            }
            row = row.child(head);
            if !f.value.is_null() {
                row = row.child(div().flex().gap(px(SPACE_XS)).children(
                    names.iter().take(texts(f).len()).enumerate().map(|(i, name)| {
                        self.text_box(&key, i, Some(name), error.is_some(), theme, cx)
                    }),
                ));
            }
        } else {
            let control = match &f.kind {
                FieldKind::Toggle => {
                    let on = f.value.as_bool().unwrap_or(false);
                    let (component, path) = (component.to_string(), f.path.clone());
                    bhippi_ui::kit::pill_toggle(format!("toggle-{key}"), on, theme)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let change = Change { path: path.clone(), value: Some(json!(!on)) };
                            this.change(&component, vec![change], cx);
                        }))
                        .into_any_element()
                }
                FieldKind::Choice { .. } | FieldKind::File { .. } => {
                    self.choice_button(&key, f, is_mesh, theme, cx)
                }
                FieldKind::Fixed => div()
                    .truncate()
                    .text_size(px(TEXT_META))
                    .text_color(theme.text)
                    .child(f.value.as_str().map_or("None".to_string(), shown_name))
                    .into_any_element(),
                _ => self.text_box(&key, 0, None, error.is_some(), theme, cx),
            };
            row = row.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_MD))
                    .min_h(px(24.))
                    .child(div().w(px(112.)).flex_none().child(label))
                    .child(div().flex_1().min_w_0().flex().justify_end().child(control)),
            );
            if self.inspector.menu.as_deref() == Some(&key) {
                row = row.child(self.choices(component, f, files, is_mesh, theme, cx));
            }
        }
        row.children(error.map(|why| {
            div()
                .flex()
                .items_start()
                .gap(px(SPACE_XS))
                .text_size(px(TEXT_META))
                .text_color(theme.danger)
                .child(
                    div()
                        .pt(px(2.))
                        .child(icon(Icon::AlertTriangle).size(px(12.)).text_color(theme.danger)),
                )
                .child(div().flex_1().min_w_0().child(why))
        }))
    }

    /// Turns an optional group of numbers on (all ones) or leaves it out.
    fn optional_switch(
        &self,
        component: &str,
        f: &Field,
        count: usize,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let on = !f.value.is_null();
        let count = if f.kind == (FieldKind::Color { alpha: false }) { 3 } else { count };
        let (component, path) = (component.to_string(), f.path.clone());
        bhippi_ui::kit::pill_toggle(format!("use-{component}{path}"), on, theme).on_click(
            cx.listener(move |this, _, _, cx| {
                let value = (!on).then(|| json!(vec![1.0; count]));
                this.change(&component, vec![Change { path: path.clone(), value }], cx);
            }),
        )
    }

    fn text_box(
        &self,
        field: &str,
        index: usize,
        name: Option<&str>,
        wrong: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let key = format!("{field}#{index}");
        let input = self.inspector.boxes.get(&key).map(|b| b.input.clone());
        div()
            .flex_1()
            .min_w_0()
            .h(px(24.))
            .flex()
            .items_center()
            .gap(px(SPACE_XS))
            .px(px(SPACE_SM))
            .rounded(px(RADIUS_SM))
            .overflow_hidden()
            .bg(theme.bg)
            .border_1()
            .border_color(if wrong { theme.danger } else { theme.border })
            .children(name.map(|n| {
                div()
                    .flex_none()
                    .text_size(px(TEXT_CAPS))
                    .line_height(px(18.))
                    .text_color(theme.text_faint)
                    .child(n.to_string())
            }))
            .children(input.map(|i| div().flex_1().min_w_0().pt(px(2.)).child(i)))
            .on_key_down(cx.listener(move |this, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.revert_box(&key, window, cx);
                }
            }))
            .into_any_element()
    }

    fn choice_button(
        &self,
        key: &str,
        f: &Field,
        is_mesh: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let value = if is_mesh {
            self.inspector.mesh_name()
        } else {
            f.value.as_str().filter(|v| !v.is_empty()).map(shown_name)
        };
        let open = self.inspector.menu.as_deref() == Some(key);
        let wrong = self.inspector.errors.contains_key(key);
        let (hover, key) = (theme.bg_hover, key.to_string());
        div()
            .id(SharedString::from(format!("choose-{key}")))
            .w_full()
            .h(px(24.))
            .flex()
            .items_center()
            .gap(px(SPACE_XS))
            .px(px(SPACE_SM))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(if wrong { theme.danger } else { theme.border })
            .bg(if open { theme.bg_active } else { theme.bg })
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .text_size(px(TEXT_META))
            .text_color(theme.text)
            .child(
                div().flex_1().min_w_0().truncate().child(value.unwrap_or_else(|| "None".into())),
            )
            .child(
                icon(if open { Icon::ChevronUp } else { Icon::ChevronDown })
                    .size(px(12.))
                    .text_color(theme.text_muted),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.inspector.menu = if open { None } else { Some(key.clone()) };
                cx.notify();
            }))
            .into_any_element()
    }

    /// The choices of the open field, in a well under it.
    fn choices(
        &self,
        component: &str,
        f: &Field,
        files: &[String],
        is_mesh: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        // (glyph, name, full name, what choosing it changes, chosen now)
        let mut list: Vec<(Icon, String, Vec<Change>, bool)> = Vec::new();
        let set = |path: &str, value: Option<&str>| Change {
            path: path.to_string(),
            value: value.map(|v| json!(v)),
        };
        let now = f.value.as_str();
        if is_mesh {
            let shape = self.inspector.field("mesh", "/primitive");
            let current = shape.and_then(|s| s.value.as_str()).filter(|_| now.is_none());
            if let Some(FieldKind::Choice { options }) = shape.map(|s| &s.kind) {
                for o in options {
                    let glyph = match o.as_str() {
                        "sphere" => Icon::Sphere,
                        "cylinder" | "capsule" => Icon::Cylinder,
                        "plane" => Icon::Square,
                        _ => Icon::Cube,
                    };
                    let changes = vec![set("/model", None), set("/primitive", Some(o))];
                    list.push((glyph, shown_name(o), changes, current == Some(o)));
                }
            }
        } else if f.optional {
            list.push((Icon::Close, "None".into(), vec![set(&f.path, None)], now.is_none()));
        }
        match &f.kind {
            FieldKind::Choice { options } => {
                for o in options {
                    let on = now == Some(o);
                    let glyph = if on { Icon::Check } else { Icon::Circle };
                    let name = if o.is_empty() { "None".into() } else { shown_name(o) };
                    list.push((glyph, name, vec![set(&f.path, Some(o))], on));
                }
            }
            FieldKind::File { extensions } => {
                for file in files {
                    let ext = file.rsplit('.').next().unwrap_or_default();
                    if extensions.iter().any(|e| e.eq_ignore_ascii_case(ext)) {
                        let changes = vec![set(&f.path, Some(file))];
                        list.push((Icon::File, shown_name(file), changes, now == Some(file)));
                    }
                }
            }
            _ => {}
        }
        let mut well = div()
            .id("inspector-choices")
            .flex()
            .flex_col()
            .max_h(px(176.))
            .overflow_y_scroll()
            .p(px(SPACE_XS))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(theme.border)
            .bg(theme.bg);
        if list.is_empty() {
            well = well.child(
                div()
                    .p(px(SPACE_XS))
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child("No file of this kind in the project"),
            );
        }
        for (i, (glyph, name, changes, on)) in list.into_iter().enumerate() {
            let component = component.to_string();
            well = well.child(
                menu_row(("inspector-choice", i), glyph, &name, on, theme)
                    .flex_none()
                    .h(px(24.))
                    .text_size(px(TEXT_META))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change(&component, changes.clone(), cx);
                    })),
            );
        }
        well.into_any_element()
    }

    // ------------------------------------------------------------ smoke

    /// `pane-game-inspector[-mesh|-error]`: the cube selected, its fields open.
    pub(super) fn demo_inspector(&mut self, what: &'static str, cx: &mut Context<Self>) {
        self.inspector.demo = Some(what);
        self.open_inspector(cx);
    }

    /// The smoke run has no pointer: it picks the cube on the first picture.
    pub(super) fn inspector_demo(&mut self, cx: &mut Context<Self>) {
        if self.inspector.demo.is_none() || self.run != Run::Stopped {
            return;
        }
        if self.inspector.details.is_none() {
            if self.tools.selected.is_none()
                && let Some((sequence, w, h)) = self.displayed
                && self.sent_size == Some((w, h))
            {
                let pixel = Some([w / 2, h * 2 / 5]);
                self.send(Command::ScenePick { sequence, pixel, mode: Default::default() }, cx);
            }
            return;
        }
        match self.inspector.demo.take() {
            Some("mesh") => self.inspector.menu = Some("mesh/model".into()),
            Some("error") => {
                let path = "/surface/roughness".to_string();
                self.change("mesh", vec![Change { path, value: Some(json!(7)) }], cx);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(kind: FieldKind, value: Value) -> Field {
        Field {
            path: "/f".into(),
            label: "F".into(),
            help: String::new(),
            kind,
            optional: false,
            value,
        }
    }

    #[test]
    fn typing_one_number_keeps_the_others_exact() {
        let names = vec!["X".into(), "Y".into(), "Z".into()];
        let f = field(FieldKind::Vector { names }, json!([0.123456, 2.0, -0.00001]));
        assert_eq!(texts(&f), ["0.1235", "2", "-0.00001"]);
        assert_eq!(typed(&f, 1, "2.5"), Ok(json!([0.123456, 2.5, -0.00001])));
        assert!(typed(&f, 1, "two").is_err());
        let whole = field(FieldKind::Number { integer: true, min: Some(0.) }, json!(4));
        assert_eq!(texts(&whole), ["4"]);
        assert_eq!(typed(&whole, 0, "12"), Ok(json!(12)));
        assert!(typed(&whole, 0, "-1").is_err());
    }

    #[test]
    fn rotations_are_typed_in_degrees() {
        let f = field(FieldKind::Rotation, json!([0.0, 0.0, 0.0, 1.0]));
        assert_eq!(texts(&f), ["0", "0", "0"]);
        let turned = field(FieldKind::Rotation, typed(&f, 1, "90").unwrap());
        assert_eq!(texts(&turned), ["0", "90", "0"]);
        assert_eq!(texts(&field(FieldKind::Rotation, Value::Null)), Vec::<String>::new());
    }

    #[test]
    fn names_read_like_words_and_files_like_files() {
        assert_eq!(shown_name("top_down"), "Top down");
        assert_eq!(shown_name("assets/models/oak-tree.glb"), "oak-tree.glb");
        assert_eq!(number_text(-0.0, 2), "0");
        assert_eq!(number_text(100.0, 2), "100");
    }
}
