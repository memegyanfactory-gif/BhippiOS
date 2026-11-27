//! Columns as drawn (tabs expanded to tab stops) and soft wrapping into
//! screen rows. Pure, so the view and the buffer share it.

use std::collections::HashMap;
use std::ops::Range;

use ropey::Rope;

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
/// char index each row after the first starts at. Breaks after the last
/// space that fits, else mid-word. Tabs keep the line's own tab stops, so
/// a row's width is measured from the display column it starts at.
pub fn wrap_breaks(line: &str, tab: usize, cols: usize) -> Vec<usize> {
    let cols = cols.max(8);
    let chars: Vec<char> = line.chars().collect();
    // Display column at every char boundary.
    let mut xs = Vec::with_capacity(chars.len() + 1);
    let mut x = 0;
    for &c in &chars {
        xs.push(x);
        x = advance(x, c, tab);
    }
    xs.push(x);
    let mut breaks = Vec::new();
    let mut row_start = 0;
    let mut last_space: Option<usize> = None;
    let mut i = 0;
    while i < chars.len() {
        if xs[i + 1] - xs[row_start] > cols && i > row_start {
            let at = match last_space {
                Some(s) if s > row_start => s,
                _ => i,
            };
            breaks.push(at);
            row_start = at;
            last_space = None;
            i = at;
            continue;
        }
        if chars[i] == ' ' || chars[i] == '\t' {
            last_space = Some(i + 1);
        }
        i += 1;
    }
    // A break at the very end would leave an empty row.
    breaks.retain(|&b| b < chars.len());
    breaks
}

/// Rows of every line when soft wrap is on.
#[derive(Debug, Clone, Default)]
pub struct WrapMap {
    pub cols: usize,
    pub tab: usize,
    /// First row of each line, plus the total at the end.
    first_row: Vec<usize>,
    /// Break points of the lines that wrap.
    breaks: HashMap<usize, Vec<usize>>,
}

impl WrapMap {
    pub fn new(rope: &Rope, tab: usize, cols: usize) -> Self {
        let cols = cols.max(8);
        let lines = rope.len_lines();
        let mut first_row = Vec::with_capacity(lines + 1);
        let mut breaks = HashMap::new();
        let mut row = 0;
        for line in 0..lines {
            first_row.push(row);
            let slice = rope.line(line);
            // Cheap check first: most lines fit even with every tab at full width.
            if slice.len_chars() * tab.max(1) <= cols
                || (slice.len_chars() <= cols && !slice.chars().any(|c| c == '\t'))
            {
                row += 1;
                continue;
            }
            let text: String = slice.chars().filter(|c| *c != '\n').collect();
            let b = wrap_breaks(&text, tab, cols);
            row += 1 + b.len();
            if !b.is_empty() {
                breaks.insert(line, b);
            }
        }
        first_row.push(row);
        Self { cols, tab, first_row, breaks }
    }

    pub fn rows(&self) -> usize {
        (*self.first_row.last().unwrap_or(&1)).max(1)
    }

    pub fn line_row(&self, line: usize) -> usize {
        self.first_row[line.min(self.first_row.len() - 1)]
    }

    /// The line a row belongs to, and which of its rows it is.
    pub fn row_line(&self, row: usize) -> (usize, usize) {
        let lines = self.first_row.len() - 1;
        if lines == 0 {
            return (0, 0);
        }
        let row = row.min(self.rows() - 1);
        let line = match self.first_row[..lines].binary_search(&row) {
            Ok(l) => {
                // Several entries can't share a row, but stay safe.
                l
            }
            Err(l) => l.saturating_sub(1),
        };
        (line, row - self.first_row[line])
    }

    /// Char starts of `line`'s rows (always starts with 0).
    pub fn segments(&self, line: usize) -> Vec<usize> {
        let mut out = vec![0];
        if let Some(b) = self.breaks.get(&line) {
            out.extend(b);
        }
        out
    }

    /// The row holding char `col` of `line`, and the char its row starts at.
    /// A caret right at a break shows at the start of the next row.
    pub fn row_of(&self, line: usize, col: usize) -> (usize, usize) {
        let segments = self.segments(line);
        let seg = segments.iter().rposition(|&s| s <= col).unwrap_or(0);
        (self.line_row(line) + seg, segments[seg])
    }

    /// The chars of `line` that a row shows: `seg`'s start up to the next
    /// break, or `line_len` for the last row.
    pub fn segment_range(&self, line: usize, seg: usize, line_len: usize) -> Range<usize> {
        let segments = self.segments(line);
        let start = segments.get(seg).copied().unwrap_or(line_len).min(line_len);
        let end = segments.get(seg + 1).copied().unwrap_or(line_len).min(line_len);
        start..end.max(start)
    }

    /// Whether `seg` is `line`'s last row.
    pub fn is_last_segment(&self, line: usize, seg: usize) -> bool {
        seg + 1 >= self.segments(line).len()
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
        assert_eq!(wrap_breaks(line, 4, 10), vec![10]);
        assert_eq!(wrap_breaks("abcdefghijklmnopqrst", 4, 8), vec![8, 16]);
        assert!(wrap_breaks("short", 4, 10).is_empty());
    }

    #[test]
    fn wrap_map_rows() {
        let rope = Rope::from_str("short\naaaa bbbb cccc dddd eeee\nx");
        let map = WrapMap::new(&rope, 4, 10);
        assert_eq!(map.rows(), 1 + 3 + 1);
        assert_eq!(map.row_line(0), (0, 0));
        assert_eq!(map.row_line(2), (1, 1));
        assert_eq!(map.row_line(4), (2, 0));
        assert_eq!(map.segments(1), vec![0, 10, 20]);
        assert_eq!(map.line_row(2), 4);
    }

    #[test]
    fn tabs_keep_line_stops_when_wrapping() {
        // "	ab" is 6 wide with tab 4; every row is at most 6 wide.
        let line = "	ab	cd	ef";
        for b in wrap_breaks(line, 4, 8) {
            assert!(b > 0 && b < line.chars().count());
        }
        let rope = Rope::from_str(
            "				x
",
        );
        let map = WrapMap::new(&rope, 4, 8);
        assert!(map.rows() > 2, "tabs alone overflow the width");
    }

    #[test]
    fn rows_of_positions() {
        let rope = Rope::from_str(
            "short
aaaa bbbb cccc dddd eeee
x",
        );
        let map = WrapMap::new(&rope, 4, 10);
        assert_eq!(map.row_of(1, 0), (1, 0));
        assert_eq!(map.row_of(1, 9), (1, 0));
        assert_eq!(map.row_of(1, 10), (2, 10));
        assert_eq!(map.row_of(1, 24), (3, 20));
        assert_eq!(map.segment_range(1, 1, 24), 10..20);
        assert_eq!(map.segment_range(1, 2, 24), 20..24);
        assert!(map.is_last_segment(1, 2));
        assert!(!map.is_last_segment(1, 0));
        assert_eq!(map.row_line(99), (2, 0));
    }
}
