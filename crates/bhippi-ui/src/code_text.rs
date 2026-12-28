//! Code in a view that is as wide as it happens to be. A line that does not
//! fit goes on below, a little further right than it begins, so nobody ever
//! scrolls sideways to read it. Only the rows on screen are drawn: a long
//! text costs no more than a short one.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, AvailableSpace, Bounds, Element, ElementId, Font, FontId, GlobalElementId, HighlightStyle,
    InspectorElementId, IntoElement, LayoutId, Pixels, SharedString, TextRun, TextStyle, Window,
    WindowTextSystem, point, px, size,
};

/// Rows after a line's first stand so many letters deeper than the line.
const DEEPER: usize = 2;
/// A line is never broken onto less letters than these.
const NARROWEST: f32 = 8.;

/// What one row shows of a text, and how far from the left it begins.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub bytes: Range<usize>,
    pub hang: f32,
}

/// How wide the letters of a font are, and with that where lines break.
#[derive(Clone)]
pub struct Letters {
    system: Arc<WindowTextSystem>,
    font: FontId,
    size: Pixels,
    one: f32,
}

impl Letters {
    /// Of a font whose letters are all as wide as each other.
    pub fn new(font: &Font, size: Pixels, window: &Window) -> Self {
        let system = window.text_system().clone();
        let font = system.resolve_font(font);
        let one = system.advance(font, size, 'm').map_or(f32::from(size) * 0.6, |a| a.width.into());
        Self { system, font, size, one }
    }

    /// The width of a plain letter.
    pub fn one(&self) -> f32 {
        self.one
    }

    fn width(&self, c: char) -> f32 {
        if c.is_ascii() {
            return self.one;
        }
        let own = self.system.advance(self.font, self.size, c);
        // Another font helps out with what this one does not have: signs as
        // wide as they are high, and emojis a little wider than that.
        let em = f32::from(self.size) * if c >= '\u{1f000}' { 1.4 } else { 1. };
        own.map_or(em, |a| a.width.into())
    }

    /// The rows of a text, for a view of this width.
    pub fn rows(&self, text: &str, room: f32) -> Vec<Row> {
        rows(text, room, self.one, |c| self.width(c))
    }

    /// How many rows one line takes.
    pub fn count(&self, line: &str, room: f32) -> usize {
        // Nearly every line fits.
        if line.is_ascii() && line.len() as f32 * self.one <= room {
            return 1;
        }
        self.rows(line, room).len()
    }
}

/// Where a row is best cut. `row` is all of it that fits, each letter with the
/// place behind it, `next` what does not fit any more. After a space; where
/// that would leave half of the row empty between the parts of a call or a
/// path; None when there is neither.
pub fn cut_at(
    row: impl DoubleEndedIterator<Item = (usize, char)> + ExactSizeIterator,
    next: char,
) -> Option<usize> {
    let half = row.len() / 2;
    let (mut sign, mut after) = (None, [next, ' ']);
    for (n, (place, c)) in row.rev().enumerate() {
        if matches!(c, ' ' | '\t') {
            return if n <= half { Some(place) } else { sign.or(Some(place)) };
        }
        if sign.is_none() && parts(c, after) {
            sign = Some(place);
        }
        if sign.is_some() && n > half {
            break;
        }
        after = [c, after[0]];
    }
    sign
}

/// Whether one part ends with `a` and another one begins with what follows.
fn parts(a: char, [b, c]: [char; 2]) -> bool {
    let word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '"' | '\'' | '`' | '$' | '#');
    match (a, b) {
        (',' | ';' | '(' | '[' | '{', _) => !matches!(b, ')' | ']' | '}' | ',' | ';' | '.'),
        // Not in the middle of a number or of three dots.
        (_, '.') => a != '.' && (c.is_alphabetic() || c == '_'),
        _ => {
            matches!(a, ')' | ']' | '}' | ':' | '=' | '&' | '|' | '/' | '\\' | '?' | '>') && word(b)
        }
    }
}

fn rows(text: &str, room: f32, one: f32, width: impl Fn(char) -> f32) -> Vec<Row> {
    let room = room.max(NARROWEST * one);
    let mut rows = Vec::new();
    let mut at = 0;
    for line in text.split('\n') {
        let start = at;
        at += line.len() + 1;
        // Nobody sees the spaces at its end.
        let line = line.trim_end_matches(' ');
        if line.is_ascii() && line.len() as f32 * one <= room {
            rows.push(Row { bytes: start..start + line.len(), hang: 0. });
            continue;
        }
        let indent = line.len() - line.trim_start_matches(' ').len();
        let hang = ((indent + DEEPER) as f32 * one).min(room / 3.);
        // Where the row begins and how far right, and how wide it is so far.
        let (mut row, mut deep, mut wide, mut i) = (0, 0., 0., 0);
        let mut letters: Vec<(usize, char)> = Vec::new();
        while let Some(c) = line[i..].chars().next() {
            let w = width(c);
            let end = i + c.len_utf8();
            // A space behind the last word may stand over the edge.
            if deep + wide + w > room + 0.01 && i > row && c != ' ' {
                let cut = cut_at(letters.drain(..), c).unwrap_or(i);
                rows.push(Row { bytes: start + row..start + cut, hang: deep });
                (row, deep, wide, i) = (cut, hang, 0., cut);
                continue;
            }
            wide += w;
            i = end;
            // It is not cut before its first word.
            if i > indent {
                letters.push((i, c));
            }
        }
        rows.push(Row { bytes: start + row..start + line.len(), hang: deep });
    }
    rows
}

/// `text` in the font around it, without tabs.
pub fn code_text(text: impl Into<SharedString>) -> CodeText {
    CodeText { text: text.into(), marks: Vec::new() }
}

pub struct CodeText {
    text: SharedString,
    marks: Vec<(Range<usize>, HighlightStyle)>,
}

impl CodeText {
    /// How parts of it look, in the order they stand in, by their bytes.
    pub fn with_highlights(mut self, marks: Vec<(Range<usize>, HighlightStyle)>) -> Self {
        self.marks = marks;
        self
    }
}

/// How the parts of a row look.
fn runs(
    style: &TextStyle,
    marks: &[(Range<usize>, HighlightStyle)],
    row: &Range<usize>,
) -> Vec<TextRun> {
    let (mut runs, mut at) = (Vec::new(), row.start);
    let first = marks.partition_point(|(r, _)| r.end <= row.start);
    for (range, look) in marks[first..].iter().take_while(|(r, _)| r.start < row.end) {
        let (from, to) = (range.start.max(at), range.end.min(row.end));
        if from > at {
            runs.push(style.to_run(from - at));
        }
        if to > from {
            runs.push(style.clone().highlight(*look).to_run(to - from));
            at = to;
        }
    }
    if at < row.end {
        runs.push(style.to_run(row.end - at));
    }
    runs
}

/// How the parts of one row look, by the bytes of that row.
pub fn cut(
    marks: &[(Range<usize>, HighlightStyle)],
    row: &Range<usize>,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let first = marks.partition_point(|(r, _)| r.end <= row.start);
    let seen = marks[first..].iter().take_while(|(r, _)| r.start < row.end);
    let inside =
        |r: &Range<usize>| r.start.max(row.start) - row.start..r.end.min(row.end) - row.start;
    seen.map(|(r, look)| (inside(r), *look)).filter(|(r, _)| !r.is_empty()).collect()
}

/// The rows, for the width they were asked for last.
#[derive(Default)]
pub struct Laid {
    width: Option<f32>,
    rows: Vec<Row>,
}

impl IntoElement for CodeText {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for CodeText {
    type RequestLayoutState = Rc<RefCell<Laid>>;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let style = window.text_style();
        let rem = window.rem_size();
        let line = style.line_height_in_pixels(rem);
        let letters = Letters::new(&style.font(), style.font_size.to_pixels(rem), window);
        let laid = Rc::new(RefCell::new(Laid::default()));
        let (text, kept) = (self.text.clone(), laid.clone());
        let id = window.request_measured_layout(Default::default(), move |known, room, _, _| {
            let width = known.width.or(match room.width {
                AvailableSpace::Definite(width) => Some(width),
                AvailableSpace::MinContent => Some(px(NARROWEST * letters.one())),
                AvailableSpace::MaxContent => None,
            });
            let width = width.map_or(f32::MAX, f32::from);
            let mut laid = kept.borrow_mut();
            if laid.width != Some(width) {
                *laid = Laid { width: Some(width), rows: letters.rows(&text, width) };
            }
            let wide = || {
                let of = |r: &Row| {
                    let text = &text[r.bytes.clone()];
                    r.hang + text.chars().map(|c| letters.width(c)).sum::<f32>()
                };
                px(laid.rows.iter().map(of).fold(0., f32::max).min(width).ceil())
            };
            size(known.width.unwrap_or_else(wide), line * laid.rows.len() as f32)
        });
        (id, laid)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        laid: &mut Self::RequestLayoutState,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let style = window.text_style();
        let rem = window.rem_size();
        let (line, font_size) = (style.line_height_in_pixels(rem), style.font_size.to_pixels(rem));
        let laid = laid.borrow();
        let rows = &laid.rows;
        let seen = window.content_mask().bounds;
        let row_at = |y: Pixels| ((y - bounds.top()) / line).max(0.) as usize;
        let last = (row_at(seen.bottom()) + 1).min(rows.len());
        let first = row_at(seen.top()).min(last);
        for (i, row) in rows.iter().enumerate().take(last).skip(first) {
            let text = &self.text[row.bytes.clone()];
            if text.trim().is_empty() && self.marks.is_empty() {
                continue;
            }
            let runs = runs(&style, &self.marks, &row.bytes);
            let text = SharedString::from(text.to_string());
            let shaped = window.text_system().shape_line(text, font_size, &runs, None);
            let at = point(bounds.left() + px(row.hang), bounds.top() + line * i as f32);
            let _ = shaped.paint_background(at, line, window, cx);
            let _ = shaped.paint(at, line, window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every letter is one wide.
    fn on(text: &str, room: usize) -> Vec<(String, usize)> {
        rows(text, room as f32, 1., |_| 1.)
            .into_iter()
            .map(|r| (text[r.bytes].to_string(), r.hang as usize))
            .collect()
    }

    fn row(text: &str, hang: usize) -> (String, usize) {
        (text.to_string(), hang)
    }

    #[test]
    fn a_long_line_goes_on_below() {
        assert_eq!(on("short\n\nlast", 10), [row("short", 0), row("", 0), row("last", 0)]);
        // After the last space that fits, and two letters deeper.
        assert_eq!(on("aaaa bbbb cccc", 10), [row("aaaa bbbb ", 0), row("cccc", 2)]);
        // Less fits on the rows that stand deeper.
        assert_eq!(
            on("abcdefghijklmnopqrs", 9),
            [row("abcdefghi", 0), row("jklmnop", 2), row("qrs", 2)]
        );
        // As deep as the line and a little more, but most is for the text.
        assert_eq!(on("    let x = 1 + 2;", 15), [row("    let x = 1 + ", 0), row("2;", 5)]);
        assert_eq!(
            on(&format!("{}abc def", " ".repeat(12)), 15),
            [row(&format!("{}abc ", " ".repeat(12)), 0), row("def", 5)]
        );
        // Letters of more than one byte, and a space at the very end.
        assert_eq!(on("äöüäöü ñandú", 9), [row("äöüäöü ", 0), row("ñandú", 2)]);
        assert_eq!(on("abcdefgh  ", 8), [row("abcdefgh", 0)]);
        // A word that would fit on the first row and not on the next ones.
        assert_eq!(on("a bbbbbbbbb c", 10), [row("a ", 0), row("bbbbbbbb", 2), row("b c", 2)]);
    }

    #[test]
    fn code_is_cut_between_its_parts() {
        // Never right behind the indent, and before a dot of a call.
        assert_eq!(
            on("        words.entry(word.text()).or_insert(0);", 34),
            [row("        words.entry(word.text())", 0), row(".or_insert(0);", 10)]
        );
        assert_eq!(
            on("a_long_call(first,second,third)", 20),
            [row("a_long_call(first,", 0), row("second,third)", 2)]
        );
        assert_eq!(
            on("crates/bhippi-ui/src/code.rs", 24),
            [row("crates/bhippi-ui/src/", 0), row("code.rs", 2)]
        );
        // A space close by is better, one far away is not.
        assert_eq!(
            on("one two(three,four five", 21),
            [row("one two(three,four ", 0), row("five", 2)]
        );
        assert_eq!(
            on("x = call(some_thing,other_thing)", 24),
            [row("x = call(some_thing,", 0), row("other_thing)", 2)]
        );
        // Numbers and signs of two letters stay whole.
        assert_eq!(on("0123456789012.345678", 14), [row("0123456789012.", 0), row("345678", 2)]);
        assert_eq!(
            on("std::collections::Map", 17),
            [row("std::", 0), row("collections::", 2), row("Map", 2)]
        );
    }

    #[test]
    fn the_rows_hold_all_of_the_text() {
        let text = "fn main() {\n    let first = call(one, two, three);\n\n}\n".repeat(20);
        for room in [1, 8, 13, 20, 41, 200] {
            let mut at = 0;
            for row in rows(&text, room as f32, 1., |_| 1.) {
                // Only line breaks are left out.
                assert!(row.bytes.start == at || text.as_bytes()[at] == b'\n', "{row:?} at {at}");
                let shown = text[row.bytes.clone()].trim_end().len() as f32;
                assert!(shown + row.hang <= (room as f32).max(8.));
                at = row.bytes.end;
            }
            assert_eq!(at, text.len());
        }
    }

    #[test]
    fn colours_are_cut_at_the_rows() {
        let style = TextStyle::default();
        let red = HighlightStyle { color: Some(gpui::red()), ..Default::default() };
        let marks = [(2..5, red), (8..12, red)];
        let of = |row: Range<usize>| {
            runs(&style, &marks, &row)
                .iter()
                .map(|r| (r.len, r.color == gpui::red()))
                .collect::<Vec<_>>()
        };
        assert_eq!(of(0..4), [(2, false), (2, true)]);
        assert_eq!(of(4..10), [(1, true), (3, false), (2, true)]);
        assert_eq!(of(5..8), [(3, false)]);
        assert_eq!(of(10..14), [(2, true), (2, false)]);
        assert!(of(6..6).is_empty());
        let bytes = |row| cut(&marks, &row).into_iter().map(|(r, _)| r).collect::<Vec<_>>();
        assert_eq!(bytes(4..10), [0..1, 4..6]);
        assert!(bytes(5..8).is_empty());
    }
}
