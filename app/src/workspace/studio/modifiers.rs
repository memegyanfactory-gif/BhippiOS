//! The Modifiers panel of the Model editor (G4.26): the model's stack of
//! modifiers, top first. Add from an icon menu, switch off and on, move up
//! and down, change values live, apply, remove; separate parts into new
//! models and join another model in. Every change is a `modifier_*` line
//! in the model's list (`bhippi_geom::stack_ops`), so it is saved, undone
//! and replayed like any edit, and agents write the same lines.
//!
//! While a value is dragged, the stack is worked out off the UI thread
//! without writing it; the line is written once, when the value is let go.
//! The views show the result shaded with the editable cage drawn over it
//! in lines, and clicks pick the cage.

use bhippi_game::studio::Preview;
use bhippi_game::studio::geom::Command;
use bhippi_game::studio::geom::boolean::BoolOp;
use bhippi_game::studio::geom::modifier::{Layer, Modifier};
use bhippi_game::studio::geom::ops::Axis;
use bhippi_game::studio::geom::stack_ops::StackOp;

use super::*;

/// What the panel keeps between draws.
pub(super) struct StackUi {
    /// The views show what the stack makes (else the cage alone).
    pub(super) show: bool,
    /// The icon menu of modifiers is open.
    adding: bool,
    /// The modifier whose values are shown.
    open: Option<usize>,
    /// A stack not written yet: values being dragged.
    draft: Option<Vec<Layer>>,
    /// What the draft makes.
    preview: Option<Preview>,
    working: bool,
    again: bool,
    held: Option<Held>,
    /// The modifier changed by the last step, the step count after it and
    /// how many edits could be taken back then: changing it again right
    /// away (nothing undone or run between) puts that step right instead
    /// of adding one more.
    last: Option<(usize, usize, usize)>,
    /// The other models of the project, read when a menu needs them.
    others: Vec<String>,
    joining: bool,
    /// The panel floats over a narrow editor (no side panel there).
    floating: bool,
}

impl Default for StackUi {
    fn default() -> Self {
        Self {
            show: true,
            adding: false,
            open: None,
            draft: None,
            preview: None,
            working: false,
            again: false,
            held: None,
            last: None,
            others: Vec::new(),
            joining: false,
            floating: false,
        }
    }
}

impl StackUi {
    /// Another asset, or edits that do not fit any more: only the result
    /// switch stays.
    pub(super) fn reset(&mut self) {
        *self = Self { show: self.show, floating: self.floating, ..Self::default() };
    }
}

/// A value being dragged: which modifier, which number, where the drag
/// began and the value then.
#[derive(Clone, Copy)]
struct Held {
    at: usize,
    field: usize,
    from: Pixels,
    start: f64,
}

/// One number of a modifier, as the panel shows it.
struct Num {
    label: &'static str,
    unit: &'static str,
    value: f64,
    /// Change per pixel dragged; a whole number steps by 1 per 8 pixels.
    fine: f64,
    range: (f64, f64),
    whole: bool,
}

const fn num(label: &'static str, value: f64, fine: f64, range: (f64, f64)) -> Num {
    Num { label, unit: "m", value, fine, range, whole: false }
}

const fn whole(label: &'static str, value: u32, range: (f64, f64)) -> Num {
    Num { label, unit: "", value: value as f64, fine: 0.125, range, whole: true }
}

const fn plain(label: &'static str, value: f64, fine: f64, range: (f64, f64)) -> Num {
    Num { label, unit: "", value, fine, range, whole: false }
}

/// The numbers of a modifier, in the order the panel lists them.
fn numbers(m: &Modifier) -> Vec<Num> {
    match m {
        Modifier::Mirror { merge, .. } => vec![num("Merge", *merge, 0.0002, (0., 1.))],
        Modifier::Array { count, offset, merge } => vec![
            whole("Count", *count, (1., 200.)),
            num("Offset X", offset[0], 0.01, (-100., 100.)),
            num("Offset Y", offset[1], 0.01, (-100., 100.)),
            num("Offset Z", offset[2], 0.01, (-100., 100.)),
            num("Merge", *merge, 0.0002, (0., 1.)),
        ],
        Modifier::Solidify { thickness } => {
            vec![num("Thickness", *thickness, 0.002, (-10., 10.))]
        }
        Modifier::Subdivision { levels } => vec![whole("Levels", *levels, (0., 5.))],
        Modifier::Bevel { width } => vec![num("Width", *width, 0.001, (0.001, 10.))],
        Modifier::Decimate { ratio } => vec![plain("Keep", *ratio, 0.004, (0.01, 1.))],
        Modifier::Wireframe { thickness } => {
            vec![num("Thickness", *thickness, 0.001, (0.001, 10.))]
        }
        Modifier::Screw { degrees, steps, height, .. } => vec![
            Num { unit: "°", ..plain("Turn", *degrees, 1., (-3600., 3600.)) },
            whole("Steps", *steps, (3., 256.)),
            num("Height", *height, 0.01, (-100., 100.)),
        ],
        Modifier::Displace { strength, size, seed } => vec![
            num("Strength", *strength, 0.002, (-10., 10.)),
            num("Bump size", *size, 0.005, (0.01, 100.)),
            whole("Seed", *seed, (0., 9999.)),
        ],
        Modifier::Weld { distance } => vec![num("Distance", *distance, 0.0002, (0., 10.))],
        Modifier::Shrinkwrap { offset, .. } => vec![num("Offset", *offset, 0.002, (-10., 10.))],
        Modifier::Boolean { .. } | Modifier::Triangulate => Vec::new(),
    }
}

/// The modifier with number `i` set to `v`.
fn with_number(m: &Modifier, i: usize, v: f64) -> Modifier {
    let n = |v: f64| v.round().max(0.) as u32;
    let mut out = m.clone();
    match &mut out {
        Modifier::Mirror { merge, .. } => *merge = v,
        Modifier::Array { count, offset, merge } => match i {
            0 => *count = n(v),
            1..=3 => offset[i - 1] = v,
            _ => *merge = v,
        },
        Modifier::Solidify { thickness } => *thickness = if v == 0. { 0.001 } else { v },
        Modifier::Subdivision { levels } => *levels = n(v),
        Modifier::Bevel { width } => *width = v,
        Modifier::Decimate { ratio } => *ratio = v,
        Modifier::Wireframe { thickness } => *thickness = v,
        Modifier::Screw { degrees, steps, height, .. } => match i {
            0 => *degrees = if v == 0. { 1. } else { v },
            1 => *steps = n(v),
            _ => *height = v,
        },
        Modifier::Displace { strength, size, seed } => match i {
            0 => *strength = v,
            1 => *size = v,
            _ => *seed = n(v),
        },
        Modifier::Weld { distance } => *distance = v,
        Modifier::Shrinkwrap { offset, .. } => *offset = v,
        Modifier::Boolean { .. } | Modifier::Triangulate => {}
    }
    out
}

/// Every modifier the menu offers: its name, icon and what it does.
const KINDS: [(&str, Icon, &str); 13] = [
    ("mirror", Icon::Mirror, "Mirror: the model and its mirror image"),
    ("array", Icon::ModArray, "Array: copies in a row"),
    ("solidify", Icon::ModSolidify, "Solidify: give a surface thickness"),
    ("subdivision", Icon::Smooth, "Subdivision: smooth and round"),
    ("bevel", Icon::Bevel, "Bevel: cut every edge off"),
    ("boolean", Icon::Union, "Boolean: union, difference or intersection with another model"),
    ("decimate", Icon::ModDecimate, "Decimate: fewer triangles"),
    ("triangulate", Icon::Triangles, "Triangulate: every face in triangles"),
    ("wireframe", Icon::ModWireframe, "Wireframe: faces become frames of bars"),
    ("screw", Icon::ModScrew, "Screw: sweep an open profile round an axis"),
    ("displace", Icon::ModDisplace, "Displace: bumps along the normals"),
    ("weld", Icon::ModWeld, "Weld: join points that are close"),
    ("shrinkwrap", Icon::ModShrinkwrap, "Shrinkwrap: pull the points onto another model"),
];

fn glyph(m: &Modifier) -> Icon {
    KINDS.iter().find(|k| k.0 == m.name()).map_or(Icon::Layers, |k| k.1)
}

fn title(m: &Modifier) -> String {
    let mut name = m.name().to_string();
    name[..1].make_ascii_uppercase();
    name
}

/// A number as the panel writes it.
fn shown(n: &Num) -> String {
    if n.whole {
        format!("{:.0}", n.value)
    } else if n.unit == "m" {
        format!("{:.3} m", n.value)
    } else {
        format!("{:.2}{}", n.value, n.unit)
    }
}

/// The line that puts `m` at `at`.
fn set_line(at: usize, modifier: Modifier) -> String {
    Command::Stack(StackOp::Set { at: at as u32, modifier }).to_string()
}

impl StudioView {
    /// The layers as the views should show them: a draft while dragging.
    fn layers_now(&self) -> Vec<Layer> {
        self.stack.draft.clone().unwrap_or_else(|| self.facts.stack.clone())
    }

    /// What the views draw under the cage: the stack's result, when shown.
    pub(super) fn result_shown(&self) -> Option<Arc<studio::Geometry>> {
        if self.paint || !self.stack.show {
            return None;
        }
        match (&self.stack.draft, &self.stack.preview) {
            (Some(_), Some(p)) => p.geometry.clone(),
            _ => self.model.as_ref()?.result.clone(),
        }
    }

    /// Runs stack lines as one edit that can be taken back.
    fn stack_lines(&mut self, lines: Vec<String>, cx: &mut Context<Self>) {
        let chosen = self.chosen.clone();
        let same = chosen.clone();
        self.dial = None;
        self.stack.last = None;
        self.edit(
            move |s| s.model_edit(0, &lines, &same, After::Same),
            Trace::New(None),
            (chosen, self.mode),
            cx,
        );
    }

    /// Writes a changed modifier: one step, or the last step put right
    /// when it was this modifier's too.
    fn stack_set(&mut self, at: usize, modifier: Modifier, cx: &mut Context<Self>) {
        let now = (at, self.facts.model_steps, self.past.len());
        let back = usize::from(self.stack.last == Some(now));
        let line = set_line(at, modifier);
        let chosen = self.chosen.clone();
        let same = chosen.clone();
        self.dial = None;
        self.edit(
            move |s| s.model_edit(back, &[line], &same, After::Same),
            Trace::New(None),
            (chosen, self.mode),
            cx,
        );
        // Known once the step is written.
        self.later(move |this, cx| {
            this.stack.last = Some((at, this.facts.model_steps, this.past.len()));
            this.stack.draft = None;
            this.stack.preview = None;
            this.redraw_all(cx);
        });
        self.go_on(cx);
    }

    fn stack_add(&mut self, kind: &str, cx: &mut Context<Self>) {
        self.stack.adding = false;
        let at = self.facts.stack.len();
        let first_other = self.other_models().first().cloned();
        let width = self.facts.size_m[0].max(0.1);
        let modifier = match kind {
            "mirror" => Modifier::Mirror { axis: Axis::X, merge: 0.001 },
            "array" => Modifier::Array {
                count: 2,
                offset: [((width as f64 + 0.1) * 1000.).round() / 1000., 0., 0.],
                merge: 0.,
            },
            "solidify" => Modifier::Solidify { thickness: 0.05 },
            "subdivision" => Modifier::Subdivision { levels: 1 },
            "bevel" => Modifier::Bevel { width: 0.02 },
            "decimate" => Modifier::Decimate { ratio: 0.5 },
            "triangulate" => Modifier::Triangulate,
            "wireframe" => Modifier::Wireframe { thickness: 0.02 },
            "screw" => Modifier::Screw { axis: Axis::Z, degrees: 360., steps: 24, height: 0. },
            "displace" => Modifier::Displace { strength: 0.05, size: 0.25, seed: 1 },
            "weld" => Modifier::Weld { distance: 0.001 },
            "boolean" | "shrinkwrap" => {
                let Some(object) = first_other else {
                    return self.say("Make another model first: this one reads it", cx);
                };
                if kind == "boolean" {
                    Modifier::Boolean { op: BoolOp::Difference, object }
                } else {
                    Modifier::Shrinkwrap { object, offset: 0. }
                }
            }
            _ => return,
        };
        self.stack.open = Some(at);
        self.stack_lines(vec![set_line(at, modifier)], cx);
    }

    /// The project's other models, read from the folder now.
    fn other_models(&mut self) -> &[String] {
        let own = self.studio.as_ref().map(|s| s.name().to_string());
        self.stack.others =
            studio::assets(&self.root).into_iter().filter(|n| Some(n) != own.as_ref()).collect();
        &self.stack.others
    }

    fn stack_apply(&mut self, at: usize, cx: &mut Context<Self>) {
        self.stack.open = None;
        self.stack.last = None;
        let mode = self.mode;
        self.edit(
            move |s| s.apply_modifier(at).map(|()| Chosen::default()),
            Trace::New(None),
            (self.chosen.clone(), mode),
            cx,
        );
    }

    fn separate(&mut self, cx: &mut Context<Self>) {
        let faces: Vec<u32> = if self.mode == Mode::Object {
            Vec::new()
        } else {
            self.chosen.faces.iter().copied().collect()
        };
        let before = self.facts.model_steps;
        let (chosen, mode) = (self.chosen.clone(), self.mode);
        self.job(
            move |s| s.separate(&faces),
            move |this, names, cx| {
                let Some(names) = names else { return };
                this.chosen = Chosen::default();
                this.future.clear();
                let steps = this.facts.model_steps.saturating_sub(before);
                if steps > 0 {
                    this.past.push(Past { steps, chosen, mode });
                }
                this.say(format!("Moved into {}", names.join(", ")), cx);
            },
            cx,
        );
    }

    fn join(&mut self, other: String, cx: &mut Context<Self>) {
        self.stack.joining = false;
        let mode = self.mode;
        self.edit(
            move |s| s.join(&other).map(|()| Chosen::default()),
            Trace::New(None),
            (self.chosen.clone(), mode),
            cx,
        );
    }

    /// Works the draft out off the UI thread; asked again while busy, once
    /// more afterwards with the draft as it is then.
    fn preview_draft(&mut self, cx: &mut Context<Self>) {
        if self.stack.working {
            self.stack.again = true;
            return;
        }
        let (Some(studio), Some(layers)) = (self.studio.clone(), self.stack.draft.clone()) else {
            return;
        };
        self.stack.working = true;
        self.stack.again = false;
        cx.spawn(async move |this, cx| {
            let seen = cx.background_spawn(async move { studio.preview(&layers) }).await;
            let _ = this.update(cx, |this, cx| {
                this.stack.working = false;
                if this.stack.draft.is_none() {
                    return;
                }
                match seen {
                    Ok(p) => this.stack.preview = Some(p),
                    Err(e) => this.error = Some(e.message),
                }
                if this.stack.again {
                    this.preview_draft(cx);
                }
                this.redraw_all(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// The pointer moved while a value is held.
    pub(super) fn stack_follow(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(h) = self.stack.held else { return };
        if e.pressed_button.is_none() {
            return self.stack_let_go(cx);
        }
        let mut layers = self.layers_now();
        let Some(layer) = layers.get_mut(h.at) else { return };
        let Some(n) = numbers(&layer.modifier).into_iter().nth(h.field) else { return };
        let by = f64::from(f32::from(e.position.x - h.from));
        let mut v = (h.start + by * n.fine).clamp(n.range.0, n.range.1);
        v = if n.whole { v.round() } else { (v * 1e4).round() / 1e4 };
        if v == n.value {
            return;
        }
        layer.modifier = with_number(&layer.modifier, h.field, v);
        self.stack.draft = Some(layers);
        self.preview_draft(cx);
        cx.notify();
    }

    /// A held value is let go: its line is written.
    pub(super) fn stack_let_go(&mut self, cx: &mut Context<Self>) {
        let Some(h) = self.stack.held.take() else { return };
        let now = self.stack.draft.as_ref().and_then(|d| d.get(h.at)).map(|l| l.modifier.clone());
        let was = self.facts.stack.get(h.at).map(|l| l.modifier.clone());
        match now {
            Some(m) if Some(&m) != was.as_ref() => self.stack_set(h.at, m, cx),
            _ => {
                self.stack.draft = None;
                self.stack.preview = None;
                self.redraw_all(cx);
            }
        }
        cx.notify();
    }

    /// A number stepped by its arrows.
    fn stack_step(&mut self, at: usize, field: usize, sign: f64, cx: &mut Context<Self>) {
        let Some(layer) = self.facts.stack.get(at) else { return };
        let Some(n) = numbers(&layer.modifier).into_iter().nth(field) else { return };
        let step = if n.whole { 1. } else { n.fine * 10. };
        let v = (n.value + sign * step).clamp(n.range.0, n.range.1);
        let v = if n.whole { v.round() } else { (v * 1e4).round() / 1e4 };
        if v != n.value {
            let m = with_number(&layer.modifier, field, v);
            self.stack_set(at, m, cx);
        }
    }

    /// A word value changed (axis, operation or the other model).
    fn stack_word(&mut self, at: usize, m: Modifier, cx: &mut Context<Self>) {
        if self.facts.stack.get(at).is_some_and(|l| l.modifier != m) {
            self.stack_set(at, m, cx);
        }
    }

    pub(super) fn stack_floating(&self) -> bool {
        self.stack.floating
    }

    pub(super) fn toggle_stack_float(&mut self, cx: &mut Context<Self>) {
        self.stack.floating = !self.stack.floating;
        cx.notify();
    }

    /// The smoke run's look at the panel (`BHIPPI_STUDIO_DEMO=modifiers`):
    /// the first modifier's values open, in Object mode.
    pub(super) fn demo_modifiers(&mut self, cx: &mut Context<Self>) {
        self.stack.open = Some(1);
        self.stack.floating = true;
        self.set_kind(Mode::Object, cx);
        cx.notify();
    }

    // ------------------------------------------------------------- draw

    /// The panel: a header with the result switch and the add button, the
    /// icon menu, one card per modifier, the result's numbers and the
    /// parts tools.
    pub(super) fn modifiers_panel(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let layers = self.layers_now();
        let mut out = div().px(px(SPACE_SM)).pb(px(SPACE_SM)).flex().flex_col().gap(px(SPACE_XS));
        let head = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .child(
                button("stack-show", Icon::Layers, self.stack.show, theme)
                    .size(px(24.))
                    .tooltip(tooltip(if self.stack.show {
                        "Showing the result with the cage over it: click for the cage alone"
                    } else {
                        "Showing the cage alone: click to show what the modifiers make"
                    }))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.stack.show = !this.stack.show;
                        this.redraw_all(cx);
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .flex_1()
                    .pl(px(SPACE_XS))
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .when(self.stack.floating, |d| d.child("Modifiers")),
            )
            .child(
                button("stack-add", Icon::Plus, self.stack.adding, theme)
                    .size(px(24.))
                    .tooltip(tooltip("Add a modifier"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.stack.adding = !this.stack.adding;
                        cx.notify();
                    })),
            );
        out = out.child(head);
        if self.stack.adding {
            let mut menu = card(theme).p(px(SPACE_XS)).flex().flex_wrap().gap(px(2.));
            for (kind, glyph, tip) in KINDS {
                menu = menu.child(
                    button(SharedString::from(format!("stack-add-{kind}")), glyph, false, theme)
                        .size(px(28.))
                        .tooltip(tooltip(tip))
                        .on_click(cx.listener(move |this, _, _, cx| this.stack_add(kind, cx))),
                );
            }
            out = out.child(menu);
        }
        if layers.is_empty() && !self.stack.adding {
            out = out.child(
                div()
                    .px(px(SPACE_XS))
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child("No modifiers. They change what is shown and exported, not the cage."),
            );
        }
        let count = layers.len();
        for (at, layer) in layers.iter().enumerate() {
            out = out.child(self.modifier_card(at, count, layer, theme, cx));
        }
        if !layers.is_empty() {
            out = out.child(self.stack_facts(theme));
        }
        out.child(self.parts_tools(theme, cx))
    }

    fn modifier_card(
        &self,
        at: usize,
        count: usize,
        layer: &Layer,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let open = self.stack.open == Some(at);
        let failing = self.facts.stack_problem.as_ref().is_some_and(|p| {
            p.starts_with(&format!("modifier {at}:")) && self.stack.draft.is_none()
        });
        let small = |id: String, glyph, on, tip: &'static str| {
            button(SharedString::from(id), glyph, on, theme).size(px(22.)).tooltip(tooltip(tip))
        };
        let on = layer.on;
        let head = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .child(
                small(
                    format!("stack-open-{at}"),
                    if open { Icon::ChevronDown } else { Icon::ChevronRight },
                    false,
                    "Show or hide its values",
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.stack.open = if this.stack.open == Some(at) { None } else { Some(at) };
                    cx.notify();
                })),
            )
            .child(icon(glyph(&layer.modifier)).flex_none().size(px(14.)).text_color(if failing {
                theme.danger
            } else {
                theme.text_muted
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .pl(px(SPACE_XS))
                    .text_size(px(TEXT_UI))
                    .text_color(if on { theme.text } else { theme.text_muted })
                    .child(title(&layer.modifier)),
            )
            .child(
                small(
                    format!("stack-on-{at}"),
                    if on { Icon::Eye } else { Icon::EyeOff },
                    false,
                    if on { "On: click to switch it off" } else { "Off: click to switch it on" },
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    let line = format!("modifier_switch at={at} on={}", u8::from(!on));
                    this.stack_lines(vec![line], cx);
                })),
            )
            .child(
                small(format!("stack-up-{at}"), Icon::ArrowUp, false, "Move up: runs earlier")
                    .when(at == 0, |b| b.opacity(0.36))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if at > 0 {
                            this.stack.open =
                                this.stack.open.map(|o| if o == at { at - 1 } else { o });
                            this.stack_lines(
                                vec![format!("modifier_move from={at} to={}", at - 1)],
                                cx,
                            );
                        }
                    })),
            )
            .child(
                small(format!("stack-down-{at}"), Icon::ArrowDown, false, "Move down: runs later")
                    .when(at + 1 == count, |b| b.opacity(0.36))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if at + 1 < count {
                            this.stack.open =
                                this.stack.open.map(|o| if o == at { at + 1 } else { o });
                            this.stack_lines(
                                vec![format!("modifier_move from={at} to={}", at + 1)],
                                cx,
                            );
                        }
                    })),
            )
            .child(
                small(
                    format!("stack-apply-{at}"),
                    Icon::Check,
                    false,
                    "Apply: make it part of the cage and take it off the stack",
                )
                .on_click(cx.listener(move |this, _, _, cx| this.stack_apply(at, cx))),
            )
            .child(small(format!("stack-remove-{at}"), Icon::Trash, false, "Remove it").on_click(
                cx.listener(move |this, _, _, cx| {
                    this.stack.open = None;
                    this.stack_lines(vec![format!("modifier_remove at={at}")], cx);
                }),
            ));
        let mut card = card(theme)
            .p(px(SPACE_XS))
            .flex()
            .flex_col()
            .gap(px(2.))
            .when(failing, |c| c.border_color(theme.danger))
            .child(head);
        if open {
            card = card.child(div().h(px(1.)).mx(px(SPACE_XS)).bg(theme.border));
            card = card.child(self.modifier_values(at, &layer.modifier, theme, cx));
        }
        card
    }

    /// Label / value rows: numbers to drag or step, and the word values as
    /// pills.
    fn modifier_values(
        &self,
        at: usize,
        m: &Modifier,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut rows = div().px(px(SPACE_XS)).py(px(2.)).flex().flex_col().gap(px(3.));
        let label = |text: &'static str| {
            div()
                .w(px(64.))
                .flex_none()
                .text_size(px(TEXT_META))
                .text_color(theme.text_muted)
                .child(text)
        };
        // Word values first: axis, operation, the other model.
        let axis = match m {
            Modifier::Mirror { axis, .. } | Modifier::Screw { axis, .. } => Some(*axis),
            _ => None,
        };
        if let Some(axis) = axis {
            let mut pills = pill_row(theme);
            for (k, name) in [(Axis::X, "X"), (Axis::Y, "Y"), (Axis::Z, "Z")] {
                let mut next = m.clone();
                if let Modifier::Mirror { axis, .. } | Modifier::Screw { axis, .. } = &mut next {
                    *axis = k;
                }
                pills =
                    pills.child(
                        pill(format!("stack-axis-{at}-{name}"), name, axis == k, theme)
                            .tooltip(tooltip(format!("Axis {name}")))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.stack_word(at, next.clone(), cx)
                            })),
                    );
            }
            rows = rows.child(value_row(label("Axis"), pills));
        }
        if let Modifier::Boolean { op, object } = m {
            let mut pills = pill_row(theme);
            for (k, glyph, tip) in [
                (BoolOp::Union, Icon::Union, "Union: both together"),
                (BoolOp::Difference, Icon::Minimize, "Difference: the other cut away"),
                (BoolOp::Intersection, Icon::Square, "Intersection: only what both share"),
            ] {
                let next = Modifier::Boolean { op: k, object: object.clone() };
                pills = pills.child(
                    button(
                        SharedString::from(format!("stack-op-{at}-{k:?}")),
                        glyph,
                        *op == k,
                        theme,
                    )
                    .size(px(22.))
                    .tooltip(tooltip(tip))
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.stack_word(at, next.clone(), cx)),
                    ),
                );
            }
            rows = rows.child(value_row(label("Operation"), pills));
        }
        if let Some(object) = m.object() {
            let others = self.stack.others.clone();
            let m2 = m.clone();
            let chip = div()
                .id(SharedString::from(format!("stack-object-{at}")))
                .flex_1()
                .min_w_0()
                .h(px(22.))
                .px(px(SPACE_SM))
                .flex()
                .items_center()
                .gap(px(SPACE_XS))
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(theme.border)
                .bg(theme.bg)
                .cursor_pointer()
                .hover({
                    let h = theme.bg_hover;
                    move |s| s.bg(h)
                })
                .text_size(px(TEXT_UI))
                .child(div().flex_1().min_w_0().truncate().child(object.to_string()))
                .child(icon(Icon::ChevronRight).size(px(12.)).text_color(theme.text_muted))
                .tooltip(tooltip("The other model: click for the next one"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let list = if others.is_empty() {
                        this.other_models().to_vec()
                    } else {
                        others.clone()
                    };
                    let now = m2.object().unwrap_or_default().to_string();
                    let Some(next) = list
                        .iter()
                        .position(|n| *n == now)
                        .map_or(list.first(), |i| list.get((i + 1) % list.len()))
                        .cloned()
                    else {
                        return this.say("There is no other model", cx);
                    };
                    let mut m = m2.clone();
                    if let Modifier::Boolean { object, .. } | Modifier::Shrinkwrap { object, .. } =
                        &mut m
                    {
                        *object = next;
                    }
                    this.stack_word(at, m, cx);
                }));
            rows = rows.child(value_row(label("Model"), div().flex_1().flex().child(chip)));
        }
        let held = self.stack.held.filter(|h| h.at == at).map(|h| h.field);
        for (field, n) in numbers(m).into_iter().enumerate() {
            let hover = theme.bg_hover;
            let start = n.value;
            let value = div()
                .id(SharedString::from(format!("stack-value-{at}-{field}")))
                .flex_1()
                .min_w_0()
                .h(px(22.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(if held == Some(field) { theme.accent } else { theme.border })
                .bg(theme.bg)
                .cursor(gpui::CursorStyle::ResizeLeftRight)
                .hover(move |s| s.bg(hover))
                .text_size(px(TEXT_UI))
                .child(shown(&n))
                .tooltip(tooltip("Drag to change; the view follows"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                        this.stack.held = Some(Held { at, field, from: e.position.x, start });
                        cx.stop_propagation();
                        cx.notify();
                    }),
                );
            let step = |id: String, glyph, sign: f64, cx: &mut Context<Self>| {
                button(SharedString::from(id), glyph, false, theme).size(px(22.)).on_click(
                    cx.listener(move |this, _, _, cx| this.stack_step(at, field, sign, cx)),
                )
            };
            rows = rows.child(value_row(
                label(n.label),
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .child(step(format!("stack-less-{at}-{field}"), Icon::ChevronLeft, -1., cx))
                    .child(value)
                    .child(step(format!("stack-more-{at}-{field}"), Icon::ChevronRight, 1., cx)),
            ));
        }
        if numbers(m).is_empty() && m.object().is_none() {
            rows = rows.child(
                div()
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child("Nothing to set."),
            );
        }
        rows
    }

    /// What the stack makes, or why it cannot.
    fn stack_facts(&self, theme: &Theme) -> Div {
        let (faces, problem) = match (&self.stack.draft, &self.stack.preview) {
            (Some(_), Some(p)) => (p.faces, p.problem.clone()),
            (Some(_), None) => (None, None),
            _ => (self.facts.result_faces, self.facts.stack_problem.clone()),
        };
        let mut out = div().px(px(SPACE_XS)).pt(px(2.)).flex().flex_col().gap(px(SPACE_XS));
        let working =
            self.stack.draft.is_some() && (self.stack.working || self.stack.preview.is_none());
        out = out.child(fact(
            "Faces after",
            if working {
                "Working…".into()
            } else {
                faces.map_or_else(|| "—".into(), |f| f.to_string())
            },
            theme,
        ));
        if let Some(p) = problem {
            out = out.child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(SPACE_XS))
                    .text_size(px(TEXT_META))
                    .text_color(theme.danger)
                    .child(
                        icon(Icon::AlertCircle).flex_none().size(px(13.)).text_color(theme.danger),
                    )
                    .child(div().flex_1().min_w_0().child(p)),
            );
        }
        // Paint that cannot follow the stack (a modifier rebuilds faces).
        if let Some(note) = self.facts.paint_note.clone().filter(|_| self.stack.draft.is_none()) {
            out = out.child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(SPACE_XS))
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child(
                        icon(Icon::Palette).flex_none().size(px(13.)).text_color(theme.text_muted),
                    )
                    .child(div().flex_1().min_w_0().child(note)),
            );
        }
        out
    }

    /// Separate and join.
    fn parts_tools(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let chosen = !self.chosen.faces.is_empty() && self.mode != Mode::Object;
        let mut group = div().pt(px(SPACE_XS)).flex().flex_col().gap(px(SPACE_XS)).child(
            div()
                .flex()
                .items_center()
                .gap(px(2.))
                .child(
                    div()
                        .flex_1()
                        .px(px(SPACE_XS))
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_muted)
                        .child("Parts"),
                )
                .child(
                    button("parts-separate", Icon::Separate, false, theme)
                        .size(px(24.))
                        .tooltip(tooltip(if chosen {
                            "Separate: the chosen faces become a new model"
                        } else {
                            "Separate: every loose part but the first becomes a new model"
                        }))
                        .on_click(cx.listener(|this, _, _, cx| this.separate(cx))),
                )
                .child(
                    button("parts-join", Icon::JoinParts, self.stack.joining, theme)
                        .size(px(24.))
                        .tooltip(tooltip("Join: bring another model into this one"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.stack.joining = !this.stack.joining;
                            if this.stack.joining {
                                this.other_models();
                            }
                            cx.notify();
                        })),
                ),
        );
        if self.stack.joining {
            let mut list = card(theme).p(px(SPACE_XS)).flex().flex_col();
            if self.stack.others.is_empty() {
                list = list.child(
                    div()
                        .p(px(SPACE_XS))
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_muted)
                        .child("There is no other model in this project."),
                );
            }
            for name in &self.stack.others {
                let n = name.clone();
                list = list.child(
                    menu_row(
                        SharedString::from(format!("join-{name}")),
                        Icon::Cube,
                        name,
                        false,
                        theme,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.join(n.clone(), cx))),
                );
            }
            group = group.child(list);
        }
        group
    }
}

fn value_row(label: Div, value: Div) -> Div {
    div().flex().items_center().gap(px(SPACE_XS)).child(label).child(value)
}

fn pill_row(theme: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(0.))
        .p(px(1.))
        .rounded(px(RADIUS_SM + 1.))
        .bg(theme.bg)
        .border_1()
        .border_color(theme.border)
}

fn pill(id: String, text: &'static str, on: bool, theme: &Theme) -> gpui::Stateful<Div> {
    let hover = theme.bg_hover;
    div()
        .id(SharedString::from(id))
        .h(px(20.))
        .w(px(26.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(RADIUS_SM))
        .text_size(px(TEXT_META))
        .cursor_pointer()
        .when(on, |d| d.bg(theme.bg_active).text_color(theme.text))
        .when(!on, |d| d.text_color(theme.text_muted).hover(move |s| s.bg(hover)))
        .child(text)
}
