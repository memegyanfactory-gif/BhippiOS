//! Notes (`docs/video-plan.md` §14.11): one draws on the picture, says what
//! should change there, and hands both to the agent. A note belongs to the
//! clip under it.

use std::sync::Arc;
use std::time::Instant;

use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{icon_button, icon_button_sm, tooltip};
use bhippi_ui::motion::ease_out_cubic;
use bhippi_ui::status::motion;
use bhippi_ui::text_input::{ConfirmAlways, TextInput, TextInputEvent};
use bhippi_ui::theme::{
    FONT_UI, RADIUS, RADIUS_SM, RADIUS_XL, SPACE_2XS, SPACE_MD, Theme, mix, ui_prefs,
};
use bhippi_video::json::quote;
use bhippi_video::marks::{self, Drawn, INKS, Mark, Shape, Spot};
use bhippi_video::{Id, Note, Rate, TrackId};
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ClickEvent, Context, CursorStyle, Div, Entity,
    Focusable as _, Font, FontWeight, IntoElement, Modifiers, MouseButton, MouseDownEvent,
    PathBuilder, PathStyle, Pixels, Point, Rgba, SharedString, Stateful, StrokeOptions,
    Subscription, TextRun, Window, canvas, div, font, point, prelude::*, px, quad, rgb, rgba, size,
    transparent_black,
};
use lyon::tessellation::{LineCap, LineJoin};

use super::bar::time_text;
use super::{BAR, Desk, DeskEvent};
use crate::comes::Comes;
use crate::parts::{between, dim, pill, pulling, tip, tool};

/// The bar for drawing comes in so long, in seconds, and from so far.
const COMES: f32 = 0.18;
const FROM: f32 = 6.;
/// A card is so wide, and comes in so long.
const CARD: f32 = 252.;
const CARD_COMES: f32 = 0.16;
/// Between a card and what is drawn, and between it and the edges.
const GAP: f32 = 16.;
pub(super) const EDGE: f32 = 8.;
/// A stroke may begin so far beside the picture.
const BESIDE: f32 = 12.;
/// The places of a stroke are at least so far from each other.
const APART: f64 = 0.0022;
/// The marks of a note come in so long.
const SHOWS: f32 = 0.16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Tool {
    #[default]
    Pen,
    Arrow,
    Box,
    Words,
}

const TOOLS: [(Tool, Icon, &str, &str); 4] = [
    (Tool::Pen, Icon::Pencil, "Pen", "P"),
    (Tool::Arrow, Icon::InkArrow, "Arrow", "A"),
    (Tool::Box, Icon::Square, "Box", "B"),
    (Tool::Words, Icon::Type, "Words on the picture", "T"),
];

#[derive(Default)]
pub(super) struct Notes {
    /// The tool and the colour that were taken last.
    tool: Tool,
    ink: usize,
    /// Somebody draws.
    sheet: Option<Sheet>,
    /// What does not belong to drawing steps back meanwhile.
    dims: Comes,
    /// The field for what should change takes the keys when it is drawn next.
    types: bool,
    /// The card that is seen, of a drawing or of a note, and since when.
    card: Option<(Option<Id>, Instant)>,
    /// Notes whose marks are seen while nobody draws, and since when.
    seen: Option<(Vec<Id>, Instant)>,
}

/// What is drawn on one picture, until it is sent or waits.
struct Sheet {
    marks: Vec<Mark>,
    /// The one that is being drawn, and where it began.
    hand: Option<(Spot, Mark)>,
    /// Words that are being written on the picture.
    words: Option<Words>,
    /// What should change there.
    say: Entity<TextInput>,
    _heard: Subscription,
    /// Notes that are done and wait to be sent together.
    kept: Vec<Id>,
    since: Instant,
}

struct Words {
    at: Spot,
    ink: u32,
    field: Entity<TextInput>,
    _heard: [Subscription; 2],
}

impl Notes {
    pub fn draws(&self) -> bool {
        self.sheet.is_some()
    }

    /// So much of what does not belong to drawing is seen now.
    pub fn others(&mut self, motion: bool) -> f32 {
        1. - 0.65 * self.dims.part(self.sheet.is_some(), 0.15, motion)
    }

    pub fn others_move(&self) -> bool {
        self.dims.moves()
    }

    /// For whoever tries it out: `3 marks, 1 kept, writing`.
    pub fn state(&self) -> String {
        let Some(sheet) = &self.sheet else { return "nothing".into() };
        let writes = if sheet.words.is_some() { ", writing" } else { "" };
        format!("{} marks, {} kept{writes}", sheet.marks.len(), sheet.kept.len())
    }

    /// The field that takes the keys now.
    pub fn takes_keys(&mut self) -> Option<Entity<TextInput>> {
        let wanted = std::mem::take(&mut self.types);
        self.sheet.as_ref().filter(|s| wanted && !s.marks.is_empty()).map(|s| s.say.clone())
    }
}

impl Sheet {
    fn is_empty(&self) -> bool {
        self.marks.is_empty() && self.hand.is_none() && self.words.is_none()
    }
}

/// `0:15`, as one speaks of it.
pub(super) fn moment(rate: Rate, at: i64) -> String {
    let s = rate.seconds(at).max(0.) as i64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// A mark that began at one place and reaches to another now.
fn pulled(mark: &mut Mark, from: Spot, to: Spot, straight: Option<f64>) {
    match &mut mark.drawn {
        Drawn::Pen(all) => {
            let last = all.last().copied().unwrap_or(from);
            if (last[0] - to[0]).hypot(last[1] - to[1]) > APART {
                all.push(to);
            }
        }
        Drawn::Arrow(_, tip) => {
            *tip = match straight {
                // In steps of an eighth of a turn, as it is seen.
                Some(shape) => {
                    let [dx, dy] = [(to[0] - from[0]) * shape, to[1] - from[1]];
                    let step = std::f64::consts::FRAC_PI_4;
                    let way = (dy.atan2(dx) / step).round() * step;
                    let long = dx * way.cos() + dy * way.sin();
                    [from[0] + long * way.cos() / shape, from[1] + long * way.sin()]
                }
                None => to,
            };
        }
        Drawn::Box(at, wide) => {
            let mut by = [to[0] - from[0], to[1] - from[1]];
            if let Some(shape) = straight {
                let side = (by[0] * shape).abs().max(by[1].abs());
                by = [(side / shape).copysign(by[0]), side.copysign(by[1])];
            }
            *at = [0, 1].map(|i| from[i] + by[i].min(0.));
            *wide = by.map(f64::abs);
        }
        Drawn::Words(..) => {}
    }
}

/// Where a card stands: at the right of what is drawn, else at its left, else
/// under or over it. Only where there is no other room it covers some of it.
/// `room`: from the left, from the top, to the right, to the bottom.
fn stands([l, t, r, b]: [f32; 4], [w, h]: [f32; 2], room: [f32; 4]) -> [f32; 2] {
    let [from, top, to, low] = room;
    let fit = |v: f32, a: f32, b: f32| v.min(b).max(a);
    let beside = (t + b) / 2. - h / 2.;
    let [x, y] = if r + GAP + w <= to {
        [r + GAP, beside]
    } else if l - GAP - w >= from {
        [l - GAP - w, beside]
    } else {
        let y = if b + GAP + h <= low {
            b + GAP
        } else if t - GAP - h >= top {
            t - GAP - h
        } else {
            low - h
        };
        [(l + r) / 2. - w / 2., y]
    };
    [fit(x, from, to - w), fit(y, top, low - h)].map(f32::round)
}

impl Desk {
    // ------------------------------------------------ beginning and leaving

    pub fn draws(&self) -> bool {
        self.notes.draws()
    }

    /// Begins to draw on the picture, or stops.
    pub fn draw(&mut self, on: bool, cx: &mut Context<Self>) {
        if on == self.draws() {
            return;
        }
        if !on {
            self.leave_drawing(cx);
            return;
        }
        let cut = self.cut.read(cx);
        if !cut.is_open() || self.player.trouble.is_some() {
            return;
        }
        let place = self.line.read(cx).place();
        if !place.tracks.iter().any(|t| !t.id.kind.is_sound() && !t.clips.is_empty()) {
            return self.say("Put a picture on the timeline first", cx);
        }
        self.play(false, cx);
        self.touch_give_up(cx);
        self.close(cx);
        self.touch_left(cx);
        self.line.update(cx, |line, cx| {
            line.open_note(None, cx);
            line.pick_none(cx);
        });
        let say = cx.new(|cx| {
            let mut field = TextInput::new(cx);
            field.set_letters(14., 21.);
            field.set_max_lines(5, cx);
            field.set_placeholder("What should change here?", cx);
            field
        });
        let heard = cx.subscribe(&say, |this, _, e: &TextInputEvent, cx| match e {
            TextInputEvent::Submit(_) => this.send_notes(cx),
            // The card may be higher now.
            TextInputEvent::Changed => cx.notify(),
            TextInputEvent::PasteImage { .. } => {}
        });
        self.notes.sheet = Some(Sheet {
            marks: Vec::new(),
            hand: None,
            words: None,
            say,
            _heard: heard,
            kept: Vec::new(),
            since: Instant::now(),
        });
        self.keys = true;
        cx.notify();
    }

    /// Stops drawing. What is drawn is never thrown away: it waits in the
    /// message box. False: nobody was drawing.
    pub(super) fn leave_drawing(&mut self, cx: &mut Context<Self>) -> bool {
        self.end_words(true, cx);
        let Some(sheet) = &self.notes.sheet else { return false };
        if !sheet.marks.is_empty()
            && let Some(id) = self.make_note(cx)
        {
            cx.emit(DeskEvent::Notes { ids: vec![id], send: false });
            self.say("Your drawing waits in the message box", cx);
        }
        self.notes.sheet = None;
        self.keys = true;
        cx.notify();
        true
    }

    /// The needle goes to another picture, or plays (`None`): what belongs to
    /// the one it stood on is over.
    pub(super) fn leaves_picture(&mut self, to: Option<i64>, cx: &mut Context<Self>) {
        let drawn = self.notes.sheet.as_ref().map(|s| !s.is_empty());
        if drawn.is_some_and(|some| to.is_none() || some && to != Some(self.at(cx))) {
            self.leave_drawing(cx);
        }
        let line = self.line.read(cx);
        let Some(id) = line.note() else { return };
        let place = line.place();
        let there = place.notes.iter().find(|n| n.id == *id).map(|n| place.when(n));
        if to.is_none() || to != there {
            self.line.update(cx, |line, cx| line.open_note(None, cx));
        }
    }

    /// Escape, first: what the hand holds, and words that are not done.
    pub(super) fn drop_mark(&mut self, cx: &mut Context<Self>) -> bool {
        let held = self.notes.sheet.as_mut().and_then(|s| s.hand.take()).is_some();
        if held {
            cx.notify();
        }
        held || self.end_words(false, cx)
    }

    /// Escape, then: the drawing, or the note that is open.
    pub(super) fn leave_notes(&mut self, cx: &mut Context<Self>) -> bool {
        self.leave_drawing(cx) || self.close_note(cx)
    }

    // ------------------------------------------------------------- drawing

    /// The mouse, in parts of the picture.
    fn on_sheet(&self, at: Point<Pixels>) -> Spot {
        let (p, room) = self.in_picture(at);
        [0, 1].map(|i| f64::from(p[i] / room[i].max(1.)).clamp(0., 1.))
    }

    fn draw_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The field for what should change keeps the keys.
        window.prevent_default();
        cx.stop_propagation();
        if self.end_words(true, cx) {
            return;
        }
        let (at, tool, ink) = (self.on_sheet(e.position), self.notes.tool, INKS[self.notes.ink].1);
        let Some(sheet) = &mut self.notes.sheet else { return };
        if !sheet.say.focus_handle(cx).is_focused(window) {
            self.keys = true;
        }
        let drawn = match tool {
            Tool::Pen => Drawn::Pen(vec![at]),
            Tool::Arrow => Drawn::Arrow(at, at),
            Tool::Box => Drawn::Box(at, [0.; 2]),
            Tool::Words => return self.write_words(at, ink, window, cx),
        };
        sheet.hand = Some((at, Mark::new(ink, drawn)));
        cx.notify();
    }

    fn draw_pull(&mut self, at: Point<Pixels>, keys: Modifiers, cx: &mut Context<Self>) {
        let to = self.on_sheet(at);
        let shape = self.shape_now(cx);
        let hand = self.notes.sheet.as_mut().and_then(|s| s.hand.as_mut());
        if let Some((from, mark)) = hand {
            pulled(mark, *from, to, keys.shift.then_some(shape));
            cx.notify();
        }
    }

    fn draw_done(&mut self, cx: &mut Context<Self>) {
        let shape = self.shape_now(cx);
        let Some(sheet) = &mut self.notes.sheet else { return };
        let Some((_, mark)) = sheet.hand.take() else { return };
        if let Some(mark) = mark.tidy(shape).filter(|_| sheet.marks.len() < marks::MOST) {
            sheet.marks.push(mark);
            self.notes.types = true;
        }
        cx.notify();
    }

    /// How much wider than high the video is.
    fn shape_now(&self, cx: &App) -> f64 {
        let [w, h] = self.cut.read(cx).video().size.map(f64::from);
        w / h.max(1.)
    }

    fn write_words(&mut self, at: Spot, ink: u32, window: &mut Window, cx: &mut Context<Self>) {
        let high = marks::letters(self.in_picture(Point::default()).1);
        let field = cx.new(|cx| {
            let mut field = TextInput::new(cx);
            field.set_max_lines(1, cx);
            field.set_letters(high, (high * 1.3).round());
            field.set_ink(rgb(ink));
            field
        });
        let handle = field.focus_handle(cx);
        let done = cx.subscribe(&field, |this, _, e: &TextInputEvent, cx| match e {
            TextInputEvent::Submit(_) => _ = this.end_words(true, cx),
            TextInputEvent::Changed => cx.notify(),
            TextInputEvent::PasteImage { .. } => {}
        });
        let left = cx.on_blur(&handle, window, |this, _, cx| _ = this.end_words(true, cx));
        window.focus(&handle);
        self.keys = false;
        if let Some(sheet) = &mut self.notes.sheet {
            sheet.words = Some(Words { at, ink, field, _heard: [done, left] });
        }
        cx.notify();
    }

    /// What was written stands on the picture from now on, or it is dropped.
    /// False: nobody was writing.
    fn end_words(&mut self, keep: bool, cx: &mut Context<Self>) -> bool {
        let Some(sheet) = &mut self.notes.sheet else { return false };
        let Some(words) = sheet.words.take() else { return false };
        let text = words.field.read(cx).text().to_string();
        let mark = Mark::new(words.ink, Drawn::Words(words.at, text)).tidy(1.);
        match mark.filter(|_| keep) {
            Some(mark) => {
                sheet.marks.push(mark);
                self.notes.types = true;
            }
            None => self.keys = true,
        }
        cx.notify();
        true
    }

    fn take_back(&mut self, cx: &mut Context<Self>) {
        if let Some(sheet) = &mut self.notes.sheet {
            sheet.marks.pop();
            self.keys |= sheet.marks.is_empty();
            cx.notify();
        }
    }

    fn clear_marks(&mut self, cx: &mut Context<Self>) {
        if let Some(sheet) = &mut self.notes.sheet {
            sheet.marks.clear();
            self.keys = true;
            cx.notify();
        }
    }

    fn take_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        self.notes.tool = tool;
        cx.notify();
    }

    // ---------------------------------------------------------- handing over

    /// Puts what is drawn into the video, as one step. None: it could not be,
    /// and why was said.
    fn make_note(&mut self, cx: &mut Context<Self>) -> Option<Id> {
        let at = self.at(cx);
        let sheet = self.notes.sheet.as_mut()?;
        let mut text = String::from("note_add say=");
        quote(&mut text, sheet.say.read(cx).text().trim());
        let all: Vec<String> = sheet.marks.iter().map(|m| m.write().write()).collect();
        text.push_str(&format!(" at={at}f marks=[{}]", all.join(", ")));
        let done = self.line.update(cx, |line, cx| line.run(&text, None, cx))?;
        let comp = self.line.read(cx).comp().cloned();
        let id = done.video.place(comp.as_deref())?.notes.last()?.id.clone();
        let sheet = self.notes.sheet.as_mut()?;
        sheet.marks.clear();
        sheet.say.update(cx, |say, cx| say.clear(cx));
        Some(id)
    }

    /// It waits in the message box, and another one can be drawn.
    pub(super) fn keep_note(&mut self, cx: &mut Context<Self>) {
        self.end_words(true, cx);
        if self.notes.sheet.as_ref().is_none_or(|s| s.marks.is_empty()) {
            return;
        }
        let Some(id) = self.make_note(cx) else { return };
        if let Some(sheet) = &mut self.notes.sheet {
            sheet.kept.push(id.clone());
        }
        cx.emit(DeskEvent::Notes { ids: vec![id], send: false });
        self.keys = true;
        cx.notify();
    }

    /// Everything that is drawn goes to the agent now.
    pub(super) fn send_notes(&mut self, cx: &mut Context<Self>) {
        self.end_words(true, cx);
        let mut ids = self.kept_notes(cx);
        if self.notes.sheet.as_ref().is_some_and(|s| !s.marks.is_empty()) {
            let Some(id) = self.make_note(cx) else { return };
            ids.push(id);
        }
        if ids.is_empty() {
            return;
        }
        self.notes.sheet = None;
        self.keys = true;
        cx.emit(DeskEvent::Notes { ids, send: true });
        cx.notify();
    }

    /// Those that wait to be sent and are still there.
    fn kept_notes(&self, cx: &App) -> Vec<Id> {
        let Some(sheet) = &self.notes.sheet else { return Vec::new() };
        let there = |id: &&Id| self.note(id, cx).is_some_and(|(_, n)| !n.done);
        sheet.kept.iter().filter(there).cloned().collect()
    }

    /// Somebody took a note out of the message box before it was sent.
    pub fn drop_note(&mut self, id: &Id, cx: &mut Context<Self>) {
        let Some((comp, note)) = self.note(id, cx) else { return };
        if !note.done {
            self.run_note(&format!("note_remove {id}"), comp, cx);
        }
    }

    fn run_note(&mut self, text: &str, comp: Option<Id>, cx: &mut Context<Self>) {
        let place = comp.map_or_else(|| "main".to_string(), |c| crate::line::hold::name(&c));
        let text = format!("{text} in={place}");
        self.line.update(cx, |line, cx| line.run(&text, None, cx));
        cx.notify();
    }

    /// In the place that is seen.
    fn run_here(&mut self, text: &str, cx: &mut Context<Self>) {
        let comp = self.line.read(cx).comp().cloned();
        self.run_note(text, comp, cx);
    }

    // -------------------------------------------------- a note that is there

    /// Where a note is, and the note.
    fn note(&self, id: &str, cx: &App) -> Option<(Option<Id>, Arc<Note>)> {
        self.cut.read(cx).video().places().find_map(|(comp, place)| {
            let note = place.notes.iter().find(|n| &*n.id == id)?;
            Some((comp.cloned(), note.clone()))
        })
    }

    /// Goes to a note and shows what was asked and what came of it.
    pub fn open_note(&mut self, id: &Id, cx: &mut Context<Self>) {
        self.leave_drawing(cx);
        let Some((comp, note)) = self.note(id, cx) else { return };
        self.play(false, cx);
        if self.line.read(cx).comp() != comp.as_ref() {
            match comp {
                Some(comp) => self.open_comp(comp, None, cx),
                None => self.show_comp(None, cx),
            }
        }
        let at = self.line.update(cx, |line, cx| {
            line.open_note(Some(id.clone()), cx);
            line.place().when(&note)
        });
        self.go_to(at, false, cx);
        self.line.update(cx, |line, cx| line.reveal(cx));
    }

    pub(super) fn close_note(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.line.read(cx).note().is_some();
        if open {
            self.line.update(cx, |line, cx| line.open_note(None, cx));
            self.keys = true;
            cx.notify();
        }
        open
    }

    /// The notes whose marks are seen while nobody draws: the one that is
    /// open, or all that wait on exactly this picture.
    fn seen_notes(&self, cx: &App) -> Vec<Arc<Note>> {
        let line = self.line.read(cx);
        if self.player.plays || self.player.peek.is_some() {
            return Vec::new();
        }
        let (place, at) = (line.place(), line.needle());
        let here = |n: &&Arc<Note>| match line.note() {
            Some(id) => n.id == *id,
            None => !n.done && place.when(n) == at,
        };
        place.notes.iter().filter(here).cloned().collect()
    }

    // --------------------------------------------------------- what is seen

    /// What lies over the picture, which is here on its ground: left, top, how
    /// wide, how high. A card may stand in this `room` of it.
    pub(super) fn notes_layer(
        &mut self,
        place: [f32; 4],
        room: [f32; 4],
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if self.draws() {
            return self.sheet_layer(place, room, theme, window, cx);
        }
        let notes = self.seen_notes(cx);
        let ids: Vec<Id> = notes.iter().map(|n| n.id.clone()).collect();
        if self.notes.seen.as_ref().is_none_or(|(seen, _)| *seen != ids) {
            self.notes.seen = Some((ids, Instant::now()));
        }
        let Some(first) = notes.first() else {
            self.notes.card = None;
            return Vec::new();
        };
        let since = self.notes.seen.as_ref().map_or(1., |(_, s)| s.elapsed().as_secs_f32() / SHOWS);
        let seen = if motion(cx) { since.min(1.) } else { 1. };
        if seen < 1. {
            window.request_animation_frame();
        }
        let all: Vec<Mark> = notes.iter().flat_map(|n| marks::all(&n.marks)).collect();
        let around = marks::area(&all);
        let mut layer = vec![self.marks_canvas(all, seen, false).into_any_element()];
        if self.line.read(cx).note() == Some(&first.id) {
            let card = self.read_card(first, theme, cx);
            let around = on(place, around.unwrap_or([1., 0., 1., 0.]));
            layer.push(self.card(Some(first.id.clone()), card, around, room, 1., window, cx));
        } else {
            self.notes.card = None;
        }
        layer
    }

    /// The picture that is drawn on.
    fn sheet_layer(
        &mut self,
        place: [f32; 4],
        room: [f32; 4],
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let [left, top, w, h] = place;
        let Some(sheet) = &self.notes.sheet else { return Vec::new() };
        let (own, held) = (sheet.marks.len(), sheet.hand.is_some());
        let all = sheet.marks.iter().chain(sheet.hand.iter().map(|(_, m)| m)).cloned();
        let all: Vec<Mark> = all.collect();
        let around = marks::area(&all[..own]);
        let words = sheet.words.as_ref().map(|words| {
            let high = marks::letters([w, h]);
            let text = words.field.read(cx).text().to_string();
            let wide = shaped(&text, high, rgb(words.ink), window).max(high) + 8.;
            let field = div()
                .absolute()
                .occlude()
                .left(px(left + words.at[0] as f32 * w - 7.))
                .top(px(top + words.at[1] as f32 * h - (high * 1.3).round() / 2. - 3.))
                .w(px(wide + 14.))
                .px(px(6.))
                .py(px(2.))
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(rgba(0xffffff66))
                .bg(rgba(0x00000099))
                .font_weight(FontWeight::SEMIBOLD)
                .child(words.field.clone());
            field.into_any_element()
        });
        let mut layer = vec![self.marks_canvas(all, 1., true).into_any_element()];
        let sheet = div()
            .id("video-sheet")
            .absolute()
            .occlude()
            .left(px(left - BESIDE))
            .top(px(top - BESIDE))
            .w(px(w + BESIDE * 2.))
            .h(px(h + BESIDE * 2.))
            .cursor(CursorStyle::Crosshair)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::draw_down));
        layer.push(sheet.into_any_element());
        layer.extend(words);
        if held {
            let (view, done) = (cx.entity(), cx.entity());
            let moved = move |at, window: &mut Window, cx: &mut App| {
                let keys = window.modifiers();
                view.update(cx, |this, cx| this.draw_pull(at, keys, cx));
            };
            let pull = pulling(moved, move |_, cx| done.update(cx, |this, cx| this.draw_done(cx)));
            layer.push(pull.into_any_element());
        }
        match around {
            Some(around) => {
                let card = self.write_card(theme, cx);
                // While another mark is drawn one sees what is under it.
                let seen = if held { 0.18 } else { 1. };
                layer.push(self.card(None, card, on(place, around), room, seen, window, cx));
            }
            None => self.notes.card = None,
        }
        layer
    }

    /// Marks, over the picture wherever that is. `ring`: around it, too.
    fn marks_canvas(&self, all: Vec<Mark>, seen: f32, ring: bool) -> impl IntoElement + use<> {
        let (frame, full) = (self.frame.clone(), self.full);
        let paint = move |_: Bounds<Pixels>, (), window: &mut Window, cx: &mut App| {
            let frame = frame.get();
            if ring {
                let out = if full { 0. } else { 1.5 };
                let round = if full { px(0.) } else { px(super::picture::ROUND + out) };
                let ink = rgba(0xffd23f99);
                let line = quad(
                    frame.dilate(px(out)),
                    round,
                    transparent_black(),
                    px(1.5),
                    ink,
                    Default::default(),
                );
                window.paint_quad(line);
            }
            paint(&all, frame, seen, window, cx);
        };
        canvas(|_, _, _| (), paint).absolute().inset_0()
    }

    /// Puts a card beside what is drawn. How high it is shows only when it is
    /// laid out.
    #[allow(clippy::too_many_arguments)]
    fn card(
        &mut self,
        of: Option<Id>,
        card: Stateful<Div>,
        around: [f32; 4],
        room: [f32; 4],
        seen: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.notes.card.as_ref().is_none_or(|(last, _)| *last != of) {
            self.notes.card = Some((of, Instant::now()));
        }
        let since = self.notes.card.as_ref().map_or(1., |(_, s)| s.elapsed().as_secs_f32());
        let t = if motion(cx) { (since / CARD_COMES).min(1.) } else { 1. };
        if t < 1. {
            window.request_animation_frame();
        }
        let come = ease_out_cubic(t);
        let mut card = card.opacity(come * seen).into_any_element();
        canvas(
            move |b, window, cx| {
                let any = size(AvailableSpace::MinContent, AvailableSpace::MinContent);
                let own = card.layout_as_root(any, window, cx);
                let [x, y] = stands(around, [own.width.into(), own.height.into()], room);
                let at = b.origin + point(px(x), px(y + (1. - come) * 4.));
                card.prepaint_at(at, window, cx);
                card
            },
            |_, mut card, window, cx| card.paint(window, cx),
        )
        .absolute()
        .inset_0()
        .into_any_element()
    }

    /// What should change there.
    fn write_card(&self, theme: &Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let (video, line, at) = (self.cut.read(cx).video(), self.line.read(cx), self.at(cx));
        let clip = line.place().track(TrackId::PICTURE).and_then(|t| t.hit(at));
        let time = moment(video.rate, at);
        let facts = clip.map_or(time.clone(), |c| format!("{} \u{b7} {time}", video.label(c)));
        let say = self.notes.sheet.as_ref().map(|s| s.say.clone());
        // The way Enter works in every message box.
        let both = ui_prefs(cx).ctrl_enter_sends;
        let keep = if both { "" } else { "Ctrl+Enter" };
        let send = if both { "Ctrl+Enter" } else { "Enter" };
        shell("video-note-write", theme)
            .capture_action(cx.listener(move |this, _: &ConfirmAlways, _, cx| {
                if !both {
                    cx.stop_propagation();
                    this.keep_note(cx);
                }
            }))
            .child(div().pr(px(4.)).children(say))
            .child(
                foot(facts, theme)
                    .child(
                        icon_button_sm("video-note-keep", Icon::Plus, theme)
                            .tooltip(tooltip(tip("Keep it and draw another", keep)))
                            .on_click(cx.listener(|this, _, _, cx| this.keep_note(cx))),
                    )
                    .child(
                        send_button("video-note-send", theme)
                            .ml(px(5.))
                            .tooltip(tooltip(tip("Send to the agent", send)))
                            .on_click(cx.listener(|this, _, _, cx| this.send_notes(cx))),
                    ),
            )
    }

    /// What was asked, and what came of it.
    fn read_card(&self, note: &Note, theme: &Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let video = self.cut.read(cx).video();
        let at = self.line.read(cx).place().when(note);
        let who = if note.by == "you" { "You" } else { &note.by };
        let facts = format!("{who} \u{b7} {}", moment(video.rate, at));
        let said = if note.say.is_empty() { "A drawing without words" } else { &note.say };
        let ink = if note.say.is_empty() { theme.text_muted } else { theme.text };
        let answer = (!note.answer.is_empty()).then(|| {
            div()
                .mt(px(7.))
                .flex()
                .gap(px(7.))
                .text_size(px(12.5))
                .line_height(px(18.))
                .text_color(theme.text_muted)
                .child(
                    div()
                        .flex_none()
                        .pt(px(2.))
                        .child(icon(Icon::Check).size(px(13.)).text_color(theme.accent_green)),
                )
                .child(div().min_w_0().flex_1().child(note.answer.clone()))
        });
        let button = |id: &'static str, glyph, text: &'static str| {
            icon_button_sm(id, glyph, theme).tooltip(tooltip(text))
        };
        let (glyph, text) =
            if note.done { (Icon::Undo, "Open again") } else { (Icon::Check, "Done") };
        let again = (!note.done).then(|| {
            let id = note.id.clone();
            button("video-note-ask", Icon::Message, "Ask the agent again").on_click(cx.listener(
                move |this, _, _, cx| {
                    cx.emit(DeskEvent::Notes { ids: vec![id.clone()], send: false });
                    this.close_note(cx);
                },
            ))
        });
        let (done, gone) = (note.id.clone(), note.id.clone());
        let again_open = if note.done { " done=false" } else { "" };
        let done = cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.run_here(&format!("note_done {done}{again_open}"), cx);
        });
        let gone = cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.run_here(&format!("note_remove {gone}"), cx);
        });
        shell("video-note-read", theme)
            .child(
                div()
                    .id("video-note-text")
                    .max_h(px(190.))
                    .overflow_y_scroll()
                    .pr(px(6.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .text_color(ink)
                            .child(said.to_string()),
                    )
                    .children(answer),
            )
            .child(
                foot(facts, theme)
                    .children(again)
                    .child(button("video-note-done", glyph, text).on_click(done))
                    .child(button("video-note-gone", Icon::Trash, "Remove the note").on_click(gone))
                    .child(
                        icon_button_sm("video-note-close", Icon::Close, theme)
                            .tooltip(tooltip(tip("Close", "Esc")))
                            .on_click(cx.listener(|this, _, _, cx| _ = this.close_note(cx))),
                    ),
            )
    }

    /// Takes the place of the bar for playing, so that nothing lies over the
    /// picture and nothing jumps.
    pub(super) fn draw_bar(
        &mut self,
        wide: f32,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let kept = self.kept_notes(cx).len();
        let Some(sheet) = &self.notes.sheet else { return div().into_any_element() };
        let since = sheet.since.elapsed().as_secs_f32() / COMES;
        let come = if motion(cx) { ease_out_cubic(since.min(1.)) } else { 1. };
        if come < 1. {
            window.request_animation_frame();
        }
        let none = sheet.marks.is_empty();
        let (now, now_ink) = (self.notes.tool, self.notes.ink);
        let time = time_text(self.rate(cx), self.at(cx), self.line.read(cx).end());
        let left = div()
            .flex_1()
            .min_w_0()
            .pl(px(5.))
            .flex()
            .items_center()
            .gap(px(SPACE_MD))
            .overflow_hidden()
            .whitespace_nowrap()
            .when(wide >= 500., |d| {
                d.child(
                    div()
                        .text_size(px(13.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child("Drawing"),
                )
            })
            .when(wide >= 670., |d| {
                d.child(
                    div()
                        .text_size(px(12.5))
                        .text_color(theme.text_faint)
                        .child(format!("on {time}")),
                )
            });
        let big = |button: Stateful<Div>| button.w(px(32.)).h(px(30.));
        let tools = TOOLS.map(|(one, glyph, text, key)| {
            big(tool(format!("video-ink-{key}"), glyph, one == now, theme))
                .tooltip(tooltip(tip(text, key)))
                .on_click(cx.listener(move |this, _, _, cx| this.take_tool(one, cx)))
        });
        let dot = |i: usize, on: bool, next: usize, cx: &mut Context<Self>| {
            let (name, ink) = INKS[i];
            let ring = if on { theme.text_muted } else { transparent_black().into() };
            div()
                .id(SharedString::from(format!("video-ink-{name}")))
                .flex_none()
                .w(px(26.))
                .h(px(30.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(RADIUS - 1.))
                .cursor_pointer()
                .hover(|s| s.bg(crate::parts::lifted(theme, 0.06)))
                .child(
                    div()
                        .size(px(22.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .border(px(1.5))
                        .border_color(ring)
                        .child(
                            div()
                                .size(px(15.))
                                .rounded_full()
                                .border_1()
                                .border_color(rgba(0x00000050))
                                .bg(rgb(ink)),
                        ),
                )
                .tooltip(tooltip(name))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.notes.ink = next;
                    cx.notify();
                }))
        };
        // Where it is tight one dot goes through all colours.
        let dots: Vec<_> = if wide >= if kept > 0 { 510. } else { 430. } {
            (0..INKS.len()).map(|i| dot(i, i == now_ink, i, cx)).collect()
        } else {
            vec![dot(now_ink, true, (now_ink + 1) % INKS.len(), cx)]
        };
        let last = [
            ("video-ink-back", Icon::Undo, "Take the last mark back", "Ctrl+Z"),
            ("video-ink-clear", Icon::Trash, "Clear", "Del"),
        ];
        let [back, clear] = last.map(|(id, glyph, text, key)| {
            dim(big(tool(id, glyph, false, theme)), none).tooltip(tooltip(tip(text, key)))
        });
        let middle = pill(theme)
            .children(tools)
            .child(between(theme))
            .children(dots)
            .child(between(theme))
            .child(back.on_click(cx.listener(|this, _, _, cx| this.take_back(cx))))
            .when(wide >= 400., |d| {
                d.child(clear.on_click(cx.listener(|this, _, _, cx| this.clear_marks(cx))))
            });
        let send = (kept > 0).then(|| {
            let text =
                if kept == 1 { "Send the note".into() } else { format!("Send {kept} notes") };
            let send = if wide >= 680. {
                let (paper, ink) = (theme.text, theme.bg);
                let hover = mix(paper, ink, 0.12);
                div()
                    .id("video-notes-send")
                    .flex_none()
                    .h(px(30.))
                    .px(px(13.))
                    .flex()
                    .items_center()
                    .rounded(px(RADIUS))
                    .bg(paper)
                    .hover(move |s| s.bg(hover))
                    .cursor_pointer()
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ink)
                    .child(text)
            } else {
                send_button("video-notes-send", theme).tooltip(tooltip(text))
            };
            send.on_click(cx.listener(|this, _, _, cx| this.send_notes(cx)))
        });
        let right = div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .justify_end()
            .gap(px(SPACE_MD))
            .children(send)
            .child(
                icon_button("video-draw-stop", Icon::Close, false, theme)
                    .tooltip(tooltip(tip("Stop drawing", "Esc")))
                    .on_click(cx.listener(|this, _, _, cx| _ = this.leave_drawing(cx))),
            );
        div()
            .flex_none()
            .w_full()
            .h(px(BAR))
            .pl(px(12.))
            .pr(px(14.))
            .flex()
            .items_center()
            .gap(px(SPACE_2XS))
            .relative()
            .top(px((1. - come) * FROM))
            .opacity(come)
            .child(left)
            .child(middle)
            .child(right)
            .into_any_element()
    }

    // ---------------------------------------------------------------- keys

    /// What a key does while one draws. None: what it always does.
    pub(super) fn draw_key(
        &mut self,
        e: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<bool> {
        let (key, with) = (e.keystroke.key.as_str(), e.keystroke.modifiers);
        let sheet = self.notes.sheet.as_ref()?;
        let own = self.focus.is_focused(window);
        let some = !sheet.marks.is_empty();
        if with.secondary() {
            // In a field that is empty there is nothing else to take back.
            let say = sheet.say.read(cx);
            let empty = say.text().is_empty() && say.focus_handle(cx).is_focused(window);
            match key {
                "z" if own || empty => self.take_back(cx),
                "enter" if own => self.keep_note(cx),
                "y" if own => {}
                _ => return None,
            }
            return Some(true);
        }
        if !own || with.alt || with.control || with.platform {
            return None;
        }
        if matches!(key, "left" | "right" | "up" | "down" | "home" | "end") && !some {
            return None;
        }
        if e.is_held {
            return Some(true);
        }
        if let Some((tool, ..)) = TOOLS.iter().find(|t| t.3.eq_ignore_ascii_case(key)) {
            self.take_tool(*tool, cx);
            return Some(true);
        }
        match key {
            "d" => _ = self.leave_drawing(cx),
            "delete" | "backspace" => self.clear_marks(cx),
            "enter" if some => {
                self.notes.types = true;
                cx.notify();
            }
            "space" => self.play(true, cx),
            // What changes nothing about where one is.
            "f" | "h" | "+" | "=" | "-" | "?" | "/" => return None,
            _ => {}
        }
        Some(true)
    }
}

/// Parts of the picture, which lies here, in points of its ground.
fn on([left, top, w, h]: [f32; 4], [l, t, r, b]: [f64; 4]) -> [f32; 4] {
    let across = |v: f64| left + v as f32 * w;
    let down = |v: f64| top + v as f32 * h;
    [across(l), down(t), across(r), down(b)]
}

fn shell(id: &'static str, theme: &Theme) -> Stateful<Div> {
    div()
        .id(id)
        .occlude()
        .w(px(CARD))
        .pt(px(10.))
        .pr(px(8.))
        .pb(px(8.))
        .pl(px(12.))
        .flex()
        .flex_col()
        .rounded(px(RADIUS_XL))
        .border_1()
        .border_color(crate::parts::lifted(theme, 0.1))
        .bg(theme.popover)
        .shadow_lg()
}

/// The lowest row of a card: what it is about, and what can be done.
fn foot(facts: String, theme: &Theme) -> Div {
    div()
        .mt(px(8.))
        .min_h(px(28.))
        .flex()
        .items_center()
        .gap(px(SPACE_2XS))
        .text_size(px(12.))
        .text_color(theme.text_faint)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .child(facts),
        )
}

/// The round one of every message box.
fn send_button(id: &'static str, theme: &Theme) -> Stateful<Div> {
    let (paper, ink) = (theme.text, theme.bg);
    let hover = mix(paper, ink, 0.12);
    div()
        .id(id)
        .flex_none()
        .size(px(28.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(paper)
        .hover(move |s| s.bg(hover))
        .cursor_pointer()
        .child(icon(Icon::ArrowUp).size(px(15.)).text_color(ink))
}

// ------------------------------------------------------------------ painting

fn letters(ink: Rgba, text: &str) -> TextRun {
    TextRun {
        len: text.len(),
        font: Font { weight: FontWeight::SEMIBOLD, ..font(FONT_UI) },
        color: ink.into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    }
}

/// So wide are these words.
fn shaped(text: &str, high: f32, ink: Rgba, window: &Window) -> f32 {
    let text = SharedString::from(text.to_string());
    let run = [letters(ink, &text)];
    window.text_system().shape_line(text, px(high), &run, None).width.into()
}

fn stroke(line: &[Point<Pixels>], wide: f32, ink: Rgba, window: &mut Window) {
    let style = StrokeOptions::default()
        .with_line_width(wide)
        .with_line_cap(LineCap::Round)
        .with_line_join(LineJoin::Round);
    let mut path = PathBuilder::stroke(px(wide)).with_style(PathStyle::Stroke(style));
    path.add_polygon(line, false);
    if let Ok(path) = path.build() {
        window.paint_path(path, ink);
    }
}

/// Marks as they look on a picture that lies here. `seen`: from 0 to 1.
pub(crate) fn paint(
    all: &[Mark],
    frame: Bounds<Pixels>,
    seen: f32,
    window: &mut Window,
    cx: &mut App,
) {
    let room = [frame.size.width, frame.size.height].map(f32::from);
    let thick = marks::thick(room);
    let on = |p: [f32; 2]| frame.origin + point(px(p[0]), px(p[1]));
    for mark in all {
        let shade = Rgba { r: 0., g: 0., b: 0., a: marks::SHADE * seen };
        let ink = Rgba { a: seen, ..rgb(mark.ink) };
        for shape in mark.shapes(room) {
            match shape {
                Shape::Line(line) => {
                    let line: Vec<_> = line.into_iter().map(on).collect();
                    stroke(&line, thick * marks::HALO, shade, window);
                    stroke(&line, thick, ink, window);
                }
                Shape::Dot(at) => {
                    for (r, ink) in [(1.7, shade), (marks::DOT, ink)] {
                        let r = px(thick * r);
                        let place =
                            Bounds { origin: on(at) - point(r, r), size: size(r * 2., r * 2.) };
                        window.paint_quad(gpui::fill(place, ink).corner_radii(r));
                    }
                }
                Shape::Words(at, high, text) => {
                    words(on(at), high, &text, [shade, ink], window, cx);
                }
            }
        }
    }
}

/// Words with something dark around their letters.
fn words(
    at: Point<Pixels>,
    high: f32,
    text: &str,
    [shade, ink]: [Rgba; 2],
    window: &mut Window,
    cx: &mut App,
) {
    let row = px((high * 1.3).round());
    let at = at - point(px(0.), row / 2.);
    let line = |ink: Rgba, window: &Window| {
        let text = SharedString::from(text.replace(['\r', '\n'], " "));
        let run = [letters(ink, &text)];
        window.text_system().shape_line(text, px(high), &run, None)
    };
    // As if each letter had an edge: the same words all around them.
    let far = high * 0.11;
    let edge = line(Rgba { a: shade.a * 0.36, ..shade }, window);
    for i in 0..8 {
        let (s, c) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
        let _ = edge.paint(at + point(px(c * far), px(s * far)), row, window, cx);
    }
    let _ = line(ink, window).paint(at, row, window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_never_lies_on_what_is_drawn() {
        let room = [52., 8., 1012., 376.];
        let card = [252., 90.];
        // At the right of it, in the middle of its height.
        assert_eq!(stands([500., 100., 600., 200.], card, room), [616., 105.]);
        // No room there: at its left.
        assert_eq!(stands([700., 100., 800., 200.], card, room), [432., 105.]);
        // Neither: under it, or over it.
        assert_eq!(stands([200., 50., 900., 200.], card, room), [424., 216.]);
        assert_eq!(stands([200., 150., 900., 370.], card, room), [424., 44.]);
        // Everything is drawn on: at the lower edge.
        assert_eq!(stands([100., 20., 1000., 370.], card, room), [424., 286.]);
        // Beside something at the very top it stays inside.
        assert_eq!(stands([500., 0., 600., 20.], card, room), [616., 8.]);
        // A pane that is narrower than the card.
        assert_eq!(stands([10., 10., 50., 50.], card, [8., 8., 200., 300.]), [8., 66.]);
    }

    #[test]
    fn a_mark_reaches_to_the_mouse() {
        let mut m = Mark::new(0, Drawn::Box([0.5; 2], [0.; 2]));
        pulled(&mut m, [0.5; 2], [0.3, 0.7], None);
        let Drawn::Box(at, wide) = &m.drawn else { panic!() };
        assert_eq!(at, &[0.3, 0.5]);
        assert!((wide[0] - 0.2).abs() < 1e-9 && (wide[1] - 0.2).abs() < 1e-9);
        // Straight: a square, as it is seen in a picture twice as wide as high.
        pulled(&mut m, [0.5; 2], [0.3, 0.6], Some(2.));
        let Drawn::Box(at, wide) = &m.drawn else { panic!() };
        assert!((wide[0] * 2. - wide[1]).abs() < 1e-9 && (at[0] - 0.3).abs() < 1e-9, "{wide:?}");
        let mut m = Mark::new(0, Drawn::Arrow([0.5; 2], [0.5; 2]));
        pulled(&mut m, [0.5; 2], [0.8, 0.51], Some(2.));
        let Drawn::Arrow(_, tip) = m.drawn else { panic!() };
        assert!((tip[1] - 0.5).abs() < 1e-9 && (tip[0] - 0.8).abs() < 1e-9, "{tip:?}");
        // A stroke does not take the same place twice.
        let mut m = Mark::new(0, Drawn::Pen(vec![[0.5; 2]]));
        for x in [0.5, 0.501, 0.503, 0.504, 0.51] {
            pulled(&mut m, [0.5; 2], [x, 0.5], None);
        }
        assert_eq!(m.drawn, Drawn::Pen(vec![[0.5; 2], [0.503, 0.5], [0.51, 0.5]]));
    }

    #[test]
    fn moments_as_one_speaks_of_them() {
        let at = |at: i64| moment(Rate::USUAL, at);
        assert_eq!([at(0), at(452), at(479), at(1_800)], ["0:00", "0:15", "0:15", "1:00"]);
    }
}
