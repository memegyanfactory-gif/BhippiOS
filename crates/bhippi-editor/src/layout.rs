//! Columns as drawn (tabs expanded to tab stops) and soft wrapping into
//! screen rows. Pure, so the view and the buffer share it.

use std::ops::Range;

use bhippi_ui::code_text::cut_at;
use ropey::{Rope, RopeSlice};

/// The display column of char `col` in `line` (tabs to the next stop).
pub fn display_col(line: &str, col: usize, tab: usize) -> usize {
    let mut x = 0;
    for c in line.chars().take(col) {
        x = advance(x, c, tab);
    }
    x
}

fn advance(x: usize, c: char, tab: usize) -> usize {
    if c == '\t' { x + tab - x % tab.max(1) } else { x + 1 }
}

/// The char index in `line` nearest display column `target`.
pub fn char_for_display_col(line: &str, target: usize, tab: usize) -> usize {
    let mut x = 0;
    for (i, c) in line.chars().enumerate() {
        let next = advance(x, c, tab);
        if target < next {
            // Closer to this char's start or its end?
            return if target - x <= (next - x) / 2 { i } else { i + 1 };
        }
        x = next;
    }
    line.chars().count()
}

/// The line with tabs expanded, and the display byte offset of every char
/// boundary (one more entry than chars).
pub fn expand_tabs(line: &str, tab: usize) -> (String, Vec<usize>) {
    let mut out = String::with_capacity(line.len());
    let mut offsets = Vec::with_capacity(line.len() + 1);
    let mut x = 0;
    for c in line.chars() {
        offsets.push(out.len());
        if c == '\t' {
            let next = advance(x, c, tab);
            out.extend(std::iter::repeat_n(' ', next - x));
            x = next;
        } else {
            out.push(c);
            x += 1;
        }
    }
    offsets.push(out.len());
    (out, offsets)
}

/// Display width of a whole line.
pub fn line_width(line: impl Iterator<Item = char>, tab: usize) -> usize {
    line.filter(|c| *c != '\n').fold(0, |x, c| advance(x, c, tab))
}

/// Where `line` breaks into rows of at most `cols` display columns: the
/// char index each row after the first starts at. Those rows are drawn
/// `hang` columns further right, so that much less fits on them. Breaks after
/// a space or between the parts of a call or a path ([`cut_at`]), else
/// mid-word, and never before the first word. Tabs keep the line's own tab
/// stops, so a row's width is measured from the display column it starts at.
pub fn wrap_breaks(line: &str, tab: usize, cols: usize, hang: usize) -> Vec<usize> {
    let cols = cols.max(NARROWEST);
    // Plain text (most of any file): a char is a byte and a column, so the
    // line is walked as it is, with nothing copied.
    if line.is_ascii() && !line.as_bytes().contains(&b'\t') {
        return wrap_breaks_plain(line.as_bytes(), cols, hang);
    }
    wrap_breaks_any(line, tab, cols, hang)
}

/// Text is never wrapped onto less columns than these.
const NARROWEST: usize = 8;

/// How many columns the rows after a line's first stand further right: as far
/// as the line itself does and `deeper`, but never so far that hardly
/// anything fits on them.
pub fn hang(line: &str, tab: usize, cols: usize, deeper: usize) -> usize {
    let blank = |c: &char| matches!(c, ' ' | '\t');
    let indent = line_width(line.chars().take_while(blank), tab);
    (indent + deeper).min(cols.max(NARROWEST) / 3)
}

/// Where the row that begins at `start` ends, when the char at `i` does not
/// fit on it any more. A space may stand over the edge: nobody sees it.
fn row_end(char_at: impl Fn(usize) -> char, start: usize, indent: usize, i: usize) -> usize {
    if char_at(i) == ' ' {
        return i + 1;
    }
    let from = if start == 0 { indent.min(i) } else { start };
    cut_at((from..i).map(|k| (k + 1, char_at(k))), char_at(i)).unwrap_or(i)
}

/// [`wrap_breaks`] for a line of one-column, one-byte chars.
fn wrap_breaks_plain(line: &[u8], cols: usize, hang: usize) -> Vec<usize> {
    let indent = line.iter().take_while(|b| **b == b' ').count();
    let (mut breaks, mut start, mut room) = (Vec::new(), 0, cols);
    // The first char that does not fit is known: they are all as wide.
    while start + room < line.len() {
        start = row_end(|k| char::from(line[k]), start, indent, start + room);
        room = cols - hang;
        breaks.push(start);
    }
    breaks.retain(|&b| b < line.len());
    breaks
}

/// [`wrap_breaks`] for any text (tabs, wide chars).
fn wrap_breaks_any(line: &str, tab: usize, cols: usize, hang: usize) -> Vec<usize> {
    let chars: Vec<char> = line.chars().collect();
    // Display column at every char boundary.
    let mut xs = Vec::with_capacity(chars.len() + 1);
    let mut x = 0;
    for &c in &chars {
        xs.push(x);
        x = advance(x, c, tab);
    }
    xs.push(x);
    let indent = chars.iter().take_while(|c| matches!(c, ' ' | '\t')).count();
    let (mut breaks, mut start, mut room, mut i) = (Vec::new(), 0, cols, 0);
    while i < chars.len() {
        if xs[i + 1] - xs[start] > room && i > start {
            start = row_end(|k| chars[k], start, indent, i);
            room = cols - hang;
            breaks.push(start);
            i = start;
            continue;
        }
        i += 1;
    }
    // A break at the very end would leave an empty row.
    breaks.retain(|&b| b < chars.len());
    breaks
}

/// Rows of every line when soft wrap is on. It is kept while the text
/// changes: an edit costs the lines it touched, another width the lines that
/// do not fit into it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WrapMap {
    cols: usize,
    tab: usize,
    /// Rows after a line's first stand so much deeper than the line.
    deeper: usize,
    lines: Vec<Line>,
    /// First row of each line, plus the total at the end.
    first_row: Vec<usize>,
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Line {
    /// How many columns it takes on one row.
    width: u32,
    /// Only for one that does not fit.
    breaks: Option<Box<Breaks>>,
}

#[derive(Debug, Clone, PartialEq)]
struct Breaks {
    hang: usize,
    /// The chars its rows after the first start at.
    at: Vec<usize>,
}

impl Line {
    fn rows(&self) -> usize {
        1 + self.breaks.as_ref().map_or(0, |b| b.at.len())
    }
}

impl WrapMap {
    pub fn new(rope: &Rope, tab: usize, cols: usize, deeper: usize) -> Self {
        let cols = cols.max(NARROWEST);
        let mut map = Self { cols, tab, deeper, ..Self::default() };
        map.lines = rope.lines().map(|text| map.line(text)).collect();
        map.first_row = Vec::with_capacity(map.lines.len() + 1);
        map.first_row.push(0);
        map.count_from(0);
        map
    }

    /// The same text on rows of another width.
    pub fn set_cols(&mut self, rope: &Rope, cols: usize) {
        let cols = cols.max(NARROWEST);
        if std::mem::replace(&mut self.cols, cols) == cols {
            return;
        }
        let mut from = None;
        for i in 0..self.lines.len() {
            let line = &self.lines[i];
            if line.width as usize <= cols && line.breaks.is_none() {
                continue;
            }
            let rows = line.rows();
            self.lines[i] = self.wrapped(rope.line(i), line.width);
            if from.is_none() && self.lines[i].rows() != rows {
                from = Some(i);
            }
        }
        if let Some(from) = from {
            self.count_from(from);
        }
    }

    /// The text has changed: all that differs from before lies in these
    /// lines of `rope`, the new text.
    pub fn change(&mut self, rope: &Rope, touched: Range<usize>) {
        let (before, now) = (self.lines.len(), rope.len_lines());
        let from = touched.start.min(before).min(now);
        let end = touched.end.clamp(from, now);
        // As many lines as before follow them.
        let old_end = (before + end).saturating_sub(now).clamp(from, before);
        if before - old_end != now - end {
            // It does not fit together: that was not all.
            *self = Self::new(rope, self.tab, self.cols, self.deeper);
            return;
        }
        let new: Vec<Line> = rope.lines_at(from).take(end - from).map(|t| self.line(t)).collect();
        let first = self.first_row[from];
        let mut row = first;
        let starts: Vec<usize> = (new.iter())
            .map(|line| {
                row += line.rows();
                row
            })
            .collect();
        let old = self.first_row[old_end];
        self.lines.splice(from..old_end, new);
        self.first_row.splice(from + 1..old_end + 1, starts);
        if row != old {
            for first in &mut self.first_row[end + 1..] {
                *first = *first - old + row;
            }
        }
    }

    /// One line of the text, with its line break or without.
    fn line(&self, text: RopeSlice) -> Line {
        let chars = text.len_chars();
        let end = usize::from(chars > 0 && text.char(chars - 1) == '\n');
        let width = if text.chunks().any(|c| c.as_bytes().contains(&b'\t')) {
            line_width(text.chars(), self.tab)
        } else {
            chars - end
        };
        self.wrapped(text, width.min(u32::MAX as usize) as u32)
    }

    fn wrapped(&self, text: RopeSlice, width: u32) -> Line {
        if width as usize <= self.cols {
            return Line { width, breaks: None };
        }
        let breaks = |text: &str| {
            let text = text.strip_suffix('\n').unwrap_or(text);
            let hang = hang(text, self.tab, self.cols, self.deeper);
            Breaks { hang, at: wrap_breaks(text, self.tab, self.cols, hang) }
        };
        // A line is nearly always one piece of the rope: read it in place.
        let breaks = match text.as_str() {
            Some(text) => breaks(text),
            None => breaks(&text.to_string()),
        };
        Line { width, breaks: (!breaks.at.is_empty()).then(|| breaks.into()) }
    }

    /// Counts the rows anew from this line on.
    fn count_from(&mut self, line: usize) {
        self.first_row.truncate(line + 1);
        let mut row = self.first_row[line];
        self.first_row.extend(self.lines[line..].iter().map(|line| {
            row += line.rows();
            row
        }));
    }

    pub fn cols(&self) -> usize {
        self.cols
    }

    /// The columns of a tab, and how much deeper wrapped rows stand.
    pub fn style(&self) -> (usize, usize) {
        (self.tab, self.deeper)
    }

    pub fn rows(&self) -> usize {
        (*self.first_row.last().unwrap_or(&1)).max(1)
    }

    pub fn line_row(&self, line: usize) -> usize {
        self.first_row[line.min(self.first_row.len() - 1)]
    }

    /// The line a row belongs to, and which of its rows it is.
    pub fn row_line(&self, row: usize) -> (usize, usize) {
        let row = row.min(self.rows() - 1);
        // The last line that begins at this row or before it.
        let line = self.first_row[..self.lines.len()].partition_point(|&first| first <= row);
        let line = line.saturating_sub(1);
        (line, row - self.first_row[line])
    }

    /// How many columns further right a row of `line` stands.
    pub fn hang(&self, line: usize, seg: usize) -> usize {
        let breaks = self.lines.get(line).and_then(|l| l.breaks.as_ref());
        breaks.filter(|_| seg > 0).map_or(0, |b| b.hang)
    }

    /// `line`'s break points (none when it fits on one row).
    fn breaks_of(&self, line: usize) -> &[usize] {
        let breaks = self.lines.get(line).and_then(|l| l.breaks.as_ref());
        breaks.map_or(&[], |b| &b.at)
    }

    /// The char `line`'s row `seg` starts at. Nothing here copies the
    /// breaks: a line of megabytes has tens of thousands, read every frame.
    fn segment_start(&self, line: usize, seg: usize) -> Option<usize> {
        if seg == 0 { Some(0) } else { self.breaks_of(line).get(seg - 1).copied() }
    }

    /// Which row of `line` holds its char `col`, and the char that row starts
    /// at. A caret right at a break shows at the start of the next row.
    pub fn segment_of(&self, line: usize, col: usize) -> (usize, usize) {
        let seg = self.breaks_of(line).partition_point(|&b| b <= col);
        (seg, self.segment_start(line, seg).unwrap_or(0))
    }

    /// The chars of `line` that a row shows: `seg`'s start up to the next
    /// break, or `line_len` for the last row.
    pub fn segment_range(&self, line: usize, seg: usize, line_len: usize) -> Range<usize> {
        let start = self.segment_start(line, seg).unwrap_or(line_len).min(line_len);
        let end = self.segment_start(line, seg + 1).unwrap_or(line_len).min(line_len);
        start..end.max(start)
    }

    /// Whether `seg` is `line`'s last row.
    pub fn is_last_segment(&self, line: usize, seg: usize) -> bool {
        seg >= self.breaks_of(line).len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_expand_to_stops() {
        assert_eq!(display_col("\tab", 1, 4), 4);
        assert_eq!(display_col("a\tb", 2, 4), 4);
        assert_eq!(display_col("ab\t", 3, 2), 4);
        let (text, offsets) = expand_tabs("a\tb", 4);
        assert_eq!(text, "a   b");
        assert_eq!(offsets, vec![0, 1, 4, 5]);
        assert_eq!(char_for_display_col("a\tb", 3, 4), 2);
        assert_eq!(char_for_display_col("a\tb", 2, 4), 1);
        assert_eq!(char_for_display_col("abc", 10, 4), 3);
        let (text, offsets) = expand_tabs("é", 4);
        assert_eq!((text.as_str(), offsets), ("é", vec![0, 2]));
    }

    #[test]
    fn wraps_at_spaces() {
        let line = "aaaa bbbb cccc";
        assert_eq!(wrap_breaks(line, 4, 10, 0), vec![10]);
        assert_eq!(wrap_breaks("abcdefghijklmnopqrst", 4, 8, 0), vec![8, 16]);
        assert!(wrap_breaks("short", 4, 10, 0).is_empty());
        // Less fits on the rows that stand further right.
        assert_eq!(wrap_breaks("abcdefghijklmnopqrst", 4, 8, 2), vec![8, 14]);
        assert_eq!(wrap_breaks("äbcdefghijklmnopqrst", 4, 8, 2), vec![8, 14]);
        // Never right behind the indent, and rather between parts than in a
        // word. A space at the edge needs no row.
        let call = "        words.entry(word.text()).or_insert(0);";
        assert_eq!(wrap_breaks(call, 4, 34, 10), vec![32]);
        assert_eq!(wrap_breaks("aaaaaaaa bbb", 4, 8, 0), vec![9]);
        assert!(wrap_breaks("aaaaaaaa ", 4, 8, 0).is_empty());
    }

    #[test]
    fn wrapped_rows_stand_as_deep_as_their_line() {
        assert_eq!(hang("    let x = 1;", 4, 60, 0), 4);
        assert_eq!(hang("\t  let x = 1;", 4, 60, 2), 8);
        assert_eq!(hang("prose", 4, 60, 0), 0);
        assert_eq!(hang(&" ".repeat(50), 4, 60, 4), 20, "most of the width stays for the text");
        let rope = Rope::from_str("    aaaa bbbb cccc dddd eeee\nx");
        let map = WrapMap::new(&rope, 4, 14, 0);
        // "    aaaa bbbb " | "cccc dddd " | "eeee"
        assert_eq!(map.rows(), 4);
        assert_eq!([0, 1, 2].map(|seg| map.hang(0, seg)), [0, 4, 4]);
        assert_eq!(map.segment_range(0, 1, 28), 14..24);
        assert_eq!(map.hang(1, 0), 0);
    }

    #[test]
    fn wrap_map_rows() {
        let rope = Rope::from_str("short\naaaa bbbb cccc dddd eeee\nx");
        let map = WrapMap::new(&rope, 4, 10, 0);
        assert_eq!(map.rows(), 1 + 3 + 1);
        assert_eq!(map.row_line(0), (0, 0));
        assert_eq!(map.row_line(2), (1, 1));
        assert_eq!(map.row_line(4), (2, 0));
        assert_eq!(map.breaks_of(1), [10, 20]);
        assert_eq!(map.line_row(2), 4);
        let empty = WrapMap::new(&Rope::from_str(""), 4, 10, 0);
        assert_eq!((empty.rows(), empty.row_line(0)), (1, (0, 0)));
    }

    #[test]
    fn tabs_keep_line_stops_when_wrapping() {
        // "\tab" is 6 wide with tab 4; every row is at most 6 wide.
        let line = "\tab\tcd\tef";
        for b in wrap_breaks(line, 4, 8, 0) {
            assert!(b > 0 && b < line.chars().count());
        }
        let map = WrapMap::new(&Rope::from_str("\t\t\t\tx\n"), 4, 8, 0);
        assert!(map.rows() > 2, "tabs alone overflow the width");
    }

    #[test]
    fn rows_of_positions() {
        let rope = Rope::from_str("short\naaaa bbbb cccc dddd eeee\nx");
        let map = WrapMap::new(&rope, 4, 10, 0);
        assert_eq!(map.segment_of(1, 0), (0, 0));
        assert_eq!(map.segment_of(1, 9), (0, 0));
        assert_eq!(map.segment_of(1, 10), (1, 10));
        assert_eq!(map.segment_of(1, 24), (2, 20));
        assert_eq!(map.segment_range(1, 1, 24), 10..20);
        assert_eq!(map.segment_range(1, 2, 24), 20..24);
        assert!(map.is_last_segment(1, 2));
        assert!(!map.is_last_segment(1, 0));
        assert_eq!(map.row_line(99), (2, 0));
    }

    /// A small fixed generator.
    fn numbers() -> impl FnMut() -> u64 {
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        }
    }

    /// Words of 1 to 14 letters and runs of spaces.
    fn words(next: &mut impl FnMut() -> u64, most: u64) -> String {
        let mut line = " ".repeat((next() % 9) as usize);
        for _ in 0..next() % most {
            for _ in 0..1 + next() % 14 {
                line.push((b'a' + (next() % 26) as u8) as char);
            }
            for _ in 0..next() % 3 {
                line.push(' ');
            }
        }
        line
    }

    #[test]
    fn plain_lines_wrap_the_same_on_the_fast_path() {
        let mut next = numbers();
        for _ in 0..400 {
            let line = words(&mut next, 40);
            let cols = 8 + (next() % 30) as usize;
            let hang = (next() % 5) as usize;
            assert_eq!(
                wrap_breaks_plain(line.as_bytes(), cols, hang),
                wrap_breaks_any(&line, 4, cols, hang),
                "{line:?} at {cols} columns"
            );
        }
    }

    #[test]
    fn rows_of_a_line_with_many_breaks_are_found_without_copying_them() {
        let text = "ab ".repeat(4000);
        let map = WrapMap::new(&Rope::from_str(&text), 4, 9, 0);
        let breaks = map.breaks_of(0).to_vec();
        assert!(breaks.len() > 1000);
        for seg in 0..=breaks.len() {
            let start = if seg == 0 { 0 } else { breaks[seg - 1] };
            let end = breaks.get(seg).copied().unwrap_or(text.len());
            assert_eq!(map.segment_range(0, seg, text.len()), start..end);
            assert_eq!(map.segment_of(0, start), (seg, start));
            assert_eq!(map.segment_of(0, end - 1), (seg, start));
            assert_eq!(map.is_last_segment(0, seg), seg == breaks.len());
        }
    }

    /// What is kept through edits and other widths is what a new look at the
    /// whole text gives.
    #[test]
    fn it_follows_edits_and_widths() {
        let mut next = numbers();
        let mut text = (0..60).map(|_| words(&mut next, 20) + "\n").collect::<String>();
        text.push_str("\tthe\tlast one, of tabs and ümläuts and words\tto wrap");
        let mut buffer = crate::Buffer::new(&text, crate::Lang::PlainText);
        let mut cols = 24;
        let mut map = WrapMap::new(buffer.rope(), 4, cols, 2);
        buffer.take_touched_lines();
        for turn in 0..600 {
            for _ in 0..1 + next() % 3 {
                let len = buffer.len();
                let from = (next() as usize) % (len + 1);
                let to = (from + (next() % 90) as usize).min(len);
                let to = if next().is_multiple_of(3) { to } else { from };
                let put = match next() % 4 {
                    0 => String::new(),
                    1 => words(&mut next, 9),
                    2 => format!("{}\n{}\n", words(&mut next, 9), words(&mut next, 30)),
                    _ => "\n".to_string(),
                };
                buffer.replace_ranges(vec![(from..to, put)]);
            }
            if next().is_multiple_of(4) {
                buffer.undo();
            }
            if let Some(touched) = buffer.take_touched_lines() {
                map.change(buffer.rope(), touched);
            }
            if next().is_multiple_of(5) {
                cols = 8 + (next() % 60) as usize;
                map.set_cols(buffer.rope(), cols);
            }
            assert_eq!(map, WrapMap::new(buffer.rope(), 4, cols, 2), "after turn {turn}");
        }
    }

    /// `cargo test --release -p bhippi-editor -- --ignored --nocapture how_long`
    #[test]
    #[ignore = "measures"]
    fn how_long_wrapping_takes() {
        let mut next = numbers();
        let code: String = (0..100_000).map(|_| words(&mut next, 14) + "\n").collect();
        let clip = "      { \"id\": \"c_lake\", \"source\": \"lake\", \"at\": 0, \"len\": 144, \"scale\": \
                    1.05, \"keys\": { \"opacity\": [[0, 0.0], [12, 1.0]] }, \"effects\": [] },\n";
        for (name, text) in [("100,000 lines of code", code), ("9,000 clips", clip.repeat(9_000))] {
            let mut buffer = crate::Buffer::new(&text, crate::Lang::Json);
            let took = |what: &str, begun: std::time::Instant| {
                println!("measured {name}: {what} {:.3} ms", begun.elapsed().as_secs_f64() * 1e3);
            };
            let begun = std::time::Instant::now();
            let mut map = WrapMap::new(buffer.rope(), 4, 80, 2);
            took("all of it", begun);
            let begun = std::time::Instant::now();
            for cols in 60..80 {
                map.set_cols(buffer.rope(), cols);
            }
            took("20 widths", begun);
            let at = buffer.line_start(buffer.line_count() / 2);
            let begun = std::time::Instant::now();
            for _ in 0..100 {
                buffer.replace_ranges(vec![(at..at, "a\n".into())]);
                let touched = buffer.take_touched_lines().unwrap();
                map.change(buffer.rope(), touched);
            }
            took("100 letters typed", begun);
        }
    }
}
