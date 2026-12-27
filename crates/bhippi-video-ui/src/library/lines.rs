//! The subtitles as a text: read from top to bottom, written in place. Enter
//! in the middle of a line makes two of it, at its end it goes on to the
//! next one.

use std::collections::HashMap;

use bhippi_ui::text_input::{TextInput, TextInputEvent};
use bhippi_video::json::quote;
use bhippi_video::{Id, Kind, Place};
use gpui::{
    App, Context, Entity, Focusable as _, Font, LineFragment, SharedString, Subscription, Window,
    prelude::*, px,
};

use super::{Library, LibraryEvent};

/// Letters of a line and what it is high, in points.
pub const LETTERS: f32 = 13.;
pub const ROW: f32 = 19.;
/// Over and under the words of a line, together.
pub const AROUND: f32 = 14.;
/// Left of the words: when they are said.
pub const TIME: f32 = 58.;

/// One line of the subtitles.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub id: Id,
    pub at: i64,
    pub end: i64,
    pub text: SharedString,
}

struct Writing {
    id: Id,
    field: Entity<TextInput>,
    _watch: [Subscription; 3],
}

#[derive(Default)]
pub struct Lines {
    pub all: Vec<Line>,
    writes: Option<Writing>,
    /// How many rows a text takes, for a width.
    rows: HashMap<SharedString, usize>,
    wide: f32,
    /// The one that is said where the playhead is.
    lit: Option<usize>,
}

/// All lines of a place in the order they are said.
fn lines(place: &Place) -> Vec<Line> {
    let clips = place.clips().filter(|(t, _)| t.kind == Kind::Subtitles).map(|(_, c)| c);
    let mut all: Vec<Line> = clips
        .map(|c| Line {
            id: c.id.clone(),
            at: c.at,
            end: c.end(),
            text: c.text().unwrap_or("").to_string().into(),
        })
        .collect();
    all.sort_by_key(|l| l.at);
    all
}

/// The line that is said at this moment.
fn at(all: &[Line], moment: i64) -> Option<usize> {
    let i = all.partition_point(|l| l.at <= moment).checked_sub(1)?;
    (moment < all[i].end).then_some(i)
}

/// When a line is said, all of them written the same way: `0:13.6`.
pub fn said_at(seconds: f64) -> String {
    let tenths = (seconds.max(0.0) * 10.0 + 0.001) as u64;
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

/// What Enter does to a line: the commands, and whether there are two now.
fn entered(id: &Id, old: &str, new: &str, cursor: usize) -> (String, bool) {
    let new = new.trim_end();
    let mut text = String::new();
    if new.trim() != old.trim() {
        text.push_str(&format!("clip_set {id} text="));
        quote(&mut text, new.trim());
    }
    let (left, right) = new.split_at(new.floor_char_boundary(cursor.min(new.len())));
    let two = !left.trim().is_empty() && !right.trim().is_empty();
    if two {
        let right = right.split_whitespace().collect::<Vec<_>>().join(" ");
        text.push_str(if text.is_empty() { "" } else { "\n" });
        text.push_str(&format!("subtitle_split {id} before="));
        quote(&mut text, &right);
    }
    (text, two)
}

impl Library {
    pub(super) fn read_lines(&mut self, cx: &Context<Self>) {
        let line = self.line.read(cx);
        let l = &mut self.lines;
        l.all = lines(line.place());
        l.lit = at(&l.all, line.needle());
        if l.writes.as_ref().is_some_and(|w| !l.all.iter().any(|a| a.id == w.id)) {
            l.writes = None;
        }
    }

    /// The playhead moved on.
    pub(super) fn light_line(&mut self, moment: i64, cx: &mut Context<Self>) {
        let lit = at(&self.lines.all, moment);
        if self.lines.lit != lit {
            self.lines.lit = lit;
            cx.notify();
        }
    }

    pub(super) fn is_lit(&self, i: usize) -> bool {
        self.lines.lit == Some(i)
    }

    /// How high the line is, when its words have so much room.
    pub(super) fn line_high(
        &mut self,
        i: usize,
        wide: f32,
        font: &Font,
        window: &Window,
        cx: &App,
    ) -> f32 {
        let l = &mut self.lines;
        if l.wide != wide {
            l.wide = wide;
            l.rows.clear();
        }
        let line = &l.all[i];
        let writes = l.writes.as_ref().filter(|w| w.id == line.id);
        let text = match writes {
            Some(w) => SharedString::from(w.field.read(cx).text().to_string()),
            None => line.text.clone(),
        };
        let count = || {
            let mut wraps = window.text_system().line_wrapper(font.clone(), px(LETTERS));
            let rows = |hard: &str| {
                let part = [LineFragment::Text { text: hard }];
                wraps.wrap_line(&part, px(wide)).count() + 1
            };
            text.split('\n').map(rows).sum::<usize>().max(1)
        };
        let rows = match l.rows.get(&text) {
            Some(rows) => *rows,
            None => {
                let rows = count();
                l.rows.insert(text, rows);
                rows
            }
        };
        rows as f32 * ROW + AROUND
    }

    // -------------------------------------------------------- writing one

    pub(super) fn writes(&self, id: &Id) -> Option<&Entity<TextInput>> {
        self.lines.writes.as_ref().filter(|w| w.id == *id).map(|w| &w.field)
    }

    /// This line can be written in now.
    pub(super) fn write(&mut self, id: &Id, window: &mut Window, cx: &mut Context<Self>) {
        if self.writes(id).is_some() {
            return;
        }
        self.written(cx);
        let Some(line) = self.lines.all.iter().find(|l| l.id == *id) else { return };
        let (text, at) = (line.text.to_string(), line.at);
        let field = cx.new(|cx| {
            let mut field = TextInput::new(cx);
            field.set_max_lines(12, cx);
            field.set_letters(LETTERS, ROW);
            field.set_text(text, cx);
            field
        });
        let handle = field.focus_handle(cx);
        let done = cx.subscribe_in(&field, window, |this, _, e: &TextInputEvent, window, cx| {
            match e {
                TextInputEvent::Submit(_) => this.enter(window, cx),
                // It may need another row.
                TextInputEvent::Changed => this.anew(cx),
                TextInputEvent::PasteImage { .. } => {}
            }
        });
        let left = cx.on_blur(&handle, window, |this, _, cx| this.written(cx));
        let moved = cx.observe(&field, |_, _, cx| cx.notify());
        window.focus(&handle);
        self.lines.writes = Some(Writing { id: id.clone(), field, _watch: [done, left, moved] });
        // The picture shows where it is said.
        self.line.update(cx, |line, cx| line.show_at(at, cx));
        cx.notify();
    }

    /// Enter: here begins another line, or this one is done.
    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(w) = self.lines.writes.take() else { return };
        let (new, cursor) = {
            let field = w.field.read(cx);
            (field.text().to_string(), field.cursor())
        };
        let Some(i) = self.lines.all.iter().position(|l| l.id == w.id) else { return };
        let (text, two) = entered(&w.id, &self.lines.all[i].text, &new, cursor);
        if !text.is_empty() {
            self.line.update(cx, |line, cx| line.run(&text, None, cx));
            self.read_lines(cx);
        }
        // On to the next one, or into the second half.
        let next = self.lines.all.get(i + 1).map(|l| l.id.clone());
        match next {
            Some(next) => self.write(&next, window, cx),
            None => cx.emit(LibraryEvent::Keys),
        }
        if two && let Some(field) = self.lines.writes.as_ref().map(|w| w.field.clone()) {
            field.update(cx, |field, cx| field.scroll_to_start(cx));
        }
        self.anew(cx);
    }

    /// Another line where the playhead is, or after the one that is there.
    pub(super) fn new_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.written(cx);
        let l = &self.lines;
        let at = l.lit.map_or(self.at, |i| l.all[i].end);
        let next = l.all.iter().map(|l| l.at).find(|n| *n >= at);
        let second = self.video.rate.frames(1.0);
        let long = next.map_or(second * 2, |n| (n - at).min(second * 2));
        if long < second / 2 {
            return cx.emit(LibraryEvent::Say("There is no room for another line here".into()));
        }
        let text = format!("subtitle_add text=\"New line\" at={at}f length={long}f");
        let done = self.line.update(cx, |line, cx| line.run(&text, None, cx));
        let new = done.and_then(|d| d.said.first()?.clips.first().cloned());
        self.read_lines(cx);
        if let Some(id) = new {
            self.write(&id, window, cx);
            if let Some(field) = self.writes(&id).cloned() {
                field.update(cx, |field, cx| field.pick_all(cx));
            }
        }
        self.anew(cx);
    }

    /// What was written goes into the video. A line without a word goes.
    pub(crate) fn written(&mut self, cx: &mut Context<Self>) {
        let Some(w) = self.lines.writes.take() else { return };
        cx.notify();
        let new = w.field.read(cx).text().trim().to_string();
        let old = self.lines.all.iter().find(|l| l.id == w.id);
        if old.is_none_or(|l| l.text.as_ref() == new) {
            return self.anew(cx);
        }
        let mut text = format!("clip_remove {}", w.id);
        if !new.is_empty() {
            text = format!("clip_set {} text=", w.id);
            quote(&mut text, &new);
        }
        self.line.update(cx, |line, cx| line.run(&text, None, cx));
    }

    /// Escape: it stays as it was.
    pub(super) fn give_up_writing(&mut self, cx: &mut Context<Self>) -> bool {
        let some = self.lines.writes.take().is_some();
        if some {
            self.anew(cx);
        }
        some
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(at: i64, end: i64, text: &'static str) -> Line {
        Line { id: format!("l{at}").as_str().into(), at, end, text: text.into() }
    }

    #[test]
    fn the_line_that_is_said_is_found() {
        let all = [line(10, 20, "one"), line(20, 30, "two"), line(50, 60, "three")];
        assert_eq!(at(&all, 5), None);
        assert_eq!(at(&all, 10), Some(0));
        assert_eq!(at(&all, 20), Some(1));
        assert_eq!(at(&all, 30), None);
        assert_eq!(at(&all, 59), Some(2));
        assert_eq!(at(&[], 0), None);
    }

    #[test]
    fn times_are_all_written_the_same_way() {
        let all = [0.0, 13.6, 14.8667, 59.99, 61.0, 605.25].map(said_at);
        assert_eq!(all, ["0:00.0", "0:13.6", "0:14.8", "0:59.9", "1:01.0", "10:05.2"]);
    }

    #[test]
    fn enter_makes_two_lines_of_one() {
        let id: Id = "su".into();
        let old = "You reach it at dusk";
        let two = entered(&id, old, old, 13);
        assert_eq!(two, ("subtitle_split su before=\"at dusk\"".into(), true));
        // At the end, or at the start, nothing is split.
        assert_eq!(entered(&id, old, old, old.len()), (String::new(), false));
        assert_eq!(entered(&id, old, old, 0), (String::new(), false));
        // Written and split in one step.
        let new = "You get there at dusk";
        let text =
            "clip_set su text=\"You get there at dusk\"\nsubtitle_split su before=\"at dusk\"";
        assert_eq!(entered(&id, old, new, 14), (text.into(), true));
        // Never inside of a letter.
        let (text, two) = entered(&id, "über dem See", "über dem See", 1);
        assert!(!two && text.is_empty());
    }
}
