//! A unified diff turned into rows a viewer can draw: each line with its old
//! and new line numbers, and long unchanged runs folded into one
//! "N unmodified lines" row that can be unfolded.

use std::collections::HashSet;
use std::ops::Range;

use bhippi_ui::syntax::{Language, LineState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Context,
    Added,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: LineKind,
    /// Line number in the last commit (none for an added line).
    pub old: Option<u32>,
    /// Line number in the working tree (none for a removed line).
    pub new: Option<u32>,
    pub text: String,
}

/// One file's diff, parsed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileDiff {
    pub lines: Vec<DiffLine>,
    pub added: usize,
    pub removed: usize,
    /// Git reported a binary file: there are no lines to show.
    pub binary: bool,
    /// Columns of the longest line (tabs as four), for sideways scrolling.
    pub widest: usize,
    /// The highest line number on either side, for the number columns.
    pub last_line: u32,
    /// What each line's syntax starts inside of (a block comment, a fenced
    /// block), read once from the whole file: a viewer can then draw any
    /// line without going through the ones above it.
    pub states: Vec<LineState>,
    /// Why there are no lines, when the file is not shown.
    pub note: Option<String>,
}

impl FileDiff {
    /// A wholly new or wholly deleted file: there is no other side to show.
    pub fn one_sided(&self) -> bool {
        !self.lines.is_empty()
            && (self.added == self.lines.len() || self.removed == self.lines.len())
    }

    /// A file git does not know yet, from its content: every line is new.
    pub fn new_file(text: &str) -> Self {
        let lines: Vec<DiffLine> = text
            .lines()
            .zip(1u32..)
            .map(|(line, n)| DiffLine {
                kind: LineKind::Added,
                old: None,
                new: Some(n),
                text: line.trim_end_matches('\r').to_string(),
            })
            .collect();
        let mut diff = Self { added: lines.len(), lines, ..Default::default() };
        diff.measure();
        diff
    }

    fn measure(&mut self) {
        self.widest = self.lines.iter().map(|l| columns(&l.text)).max().unwrap_or(0);
        self.last_line =
            self.lines.iter().filter_map(|l| l.old.max(l.new)).max().unwrap_or_default();
    }

    /// Reads the syntax state each line starts in. The old and the new file
    /// each carry their own: a removed line continues the old one.
    pub fn read_syntax(&mut self, path: &str) {
        let Some(language) = Language::from_path(path) else { return };
        let (mut old, mut new) = (LineState::default(), LineState::default());
        self.states = self
            .lines
            .iter()
            .map(|line| {
                let start = if line.kind == LineKind::Removed { old } else { new };
                let mut end = start;
                bhippi_ui::syntax::highlight_line(&line.text, language, &mut end);
                match line.kind {
                    LineKind::Removed => old = end,
                    LineKind::Added => new = end,
                    LineKind::Context => (old, new) = (end, end),
                }
                start
            })
            .collect();
    }

    pub fn state_at(&self, line: usize) -> LineState {
        self.states.get(line).copied().unwrap_or_default()
    }
}

/// Columns a line takes in the monospace view (tabs as four).
pub fn columns(text: &str) -> usize {
    text.chars().map(|c| if c == '\t' { 4 } else { 1 }).sum()
}

/// What the viewer draws, top to bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    /// `lines[ix]`.
    Line(usize),
    /// `len` unchanged lines starting at `lines[start]`, hidden. `start` also
    /// names the fold, so it stays the same when other folds open.
    Fold { start: usize, len: usize },
}

/// Parses git's unified diff of one file. Header lines before the first hunk
/// are skipped; "\ No newline at end of file" markers are dropped.
pub fn parse_unified(text: &str) -> FileDiff {
    let mut diff = FileDiff::default();
    let (mut old, mut new) = (0u32, 0u32);
    let mut in_hunk = false;
    for line in text.lines() {
        if let Some(header) = line.strip_prefix("@@") {
            if let Some((o, n)) = hunk_starts(header) {
                (old, new) = (o, n);
                in_hunk = true;
            }
            continue;
        }
        if !in_hunk {
            if line.starts_with("Binary files ") || line.starts_with("GIT binary patch") {
                diff.binary = true;
            }
            continue;
        }
        let (kind, rest) = match line.as_bytes().first() {
            Some(b'+') => (LineKind::Added, &line[1..]),
            Some(b'-') => (LineKind::Removed, &line[1..]),
            Some(b' ') => (LineKind::Context, &line[1..]),
            Some(b'\\') => continue,
            // An empty context line can lose its leading space in transit.
            None => (LineKind::Context, ""),
            // Anything else ends the hunk (e.g. a following file's header).
            Some(_) => {
                in_hunk = false;
                continue;
            }
        };
        let text = rest.trim_end_matches('\r').to_string();
        match kind {
            LineKind::Added => {
                new += 1;
                diff.added += 1;
                diff.lines.push(DiffLine { kind, old: None, new: Some(new), text });
            }
            LineKind::Removed => {
                old += 1;
                diff.removed += 1;
                diff.lines.push(DiffLine { kind, old: Some(old), new: None, text });
            }
            LineKind::Context => {
                old += 1;
                new += 1;
                diff.lines.push(DiffLine { kind, old: Some(old), new: Some(new), text });
            }
        }
    }
    diff.measure();
    diff
}

/// `" -12,5 +14,7 @@ fn x"` → the line before each side's first line, so
/// the caller's `+= 1` lands on the first one.
fn hunk_starts(header: &str) -> Option<(u32, u32)> {
    let mut parts = header.split_whitespace();
    let old = parts.next()?.strip_prefix('-')?;
    let new = parts.next()?.strip_prefix('+')?;
    let start = |s: &str| s.split(',').next()?.parse::<u32>().ok();
    Some((start(old)?.saturating_sub(1), start(new)?.saturating_sub(1)))
}

/// The rows to draw: unchanged runs keep `context` lines next to each change
/// and fold the rest, unless the fold is in `expanded` (by its start) or
/// would hide fewer than `min_fold` lines.
pub fn fold_rows(
    lines: &[DiffLine],
    context: usize,
    min_fold: usize,
    expanded: &HashSet<usize>,
) -> Vec<Row> {
    let mut rows = Vec::with_capacity(lines.len().min(4096));
    let mut ix = 0;
    while ix < lines.len() {
        if lines[ix].kind != LineKind::Context {
            rows.push(Row::Line(ix));
            ix += 1;
            continue;
        }
        let start = ix;
        while ix < lines.len() && lines[ix].kind == LineKind::Context {
            ix += 1;
        }
        let end = ix;
        // Keep context after the change before this run and before the next one.
        let keep_head = if start == 0 { 0 } else { context };
        let keep_tail = if end == lines.len() { 0 } else { context };
        let hidden_start = start + keep_head;
        let hidden_end = end.saturating_sub(keep_tail).max(hidden_start);
        let hidden = hidden_end - hidden_start;
        if hidden < min_fold.max(1) || expanded.contains(&hidden_start) {
            rows.extend((start..end).map(Row::Line));
            continue;
        }
        rows.extend((start..hidden_start).map(Row::Line));
        rows.push(Row::Fold { start: hidden_start, len: hidden });
        rows.extend((hidden_end..end).map(Row::Line));
    }
    rows
}

/// One row of the side-by-side view: the old file on the left, the new
/// file on the right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitRow {
    /// `lines[left]` (removed or unchanged) beside `lines[right]` (added or
    /// unchanged); an unchanged line is on both sides. A side is empty where
    /// one side of a change has more lines than the other.
    Pair {
        left: Option<usize>,
        right: Option<usize>,
    },
    Fold {
        start: usize,
        len: usize,
    },
}

/// Pairs the unified rows for side by side: each run of removed lines sits
/// beside the run of added lines that follows it, line by line.
pub fn split_rows(lines: &[DiffLine], rows: &[Row]) -> Vec<SplitRow> {
    let mut out = Vec::with_capacity(rows.len());
    let (mut removed, mut added) = (Vec::new(), Vec::new());
    let flush = |out: &mut Vec<SplitRow>, removed: &mut Vec<usize>, added: &mut Vec<usize>| {
        for i in 0..removed.len().max(added.len()) {
            out.push(SplitRow::Pair {
                left: removed.get(i).copied(),
                right: added.get(i).copied(),
            });
        }
        removed.clear();
        added.clear();
    };
    for row in rows {
        match *row {
            Row::Line(ix) => match lines[ix].kind {
                LineKind::Removed => {
                    // A removal after additions starts a new change.
                    if !added.is_empty() {
                        flush(&mut out, &mut removed, &mut added);
                    }
                    removed.push(ix);
                }
                LineKind::Added => added.push(ix),
                LineKind::Context => {
                    flush(&mut out, &mut removed, &mut added);
                    out.push(SplitRow::Pair { left: Some(ix), right: Some(ix) });
                }
            },
            Row::Fold { start, len } => {
                flush(&mut out, &mut removed, &mut added);
                out.push(SplitRow::Fold { start, len });
            }
        }
    }
    flush(&mut out, &mut removed, &mut added);
    out
}

/// One file's rows as they are shown now, with where each one starts. Made
/// once and kept until the diff, its folds or the view change.
#[derive(Debug, Clone, PartialEq)]
pub struct FileRows {
    pub rows: Vec<SplitRow>,
    /// Top of each row in px from the first one, then the height of all.
    pub tops: Vec<f32>,
    /// What it was made for.
    pub key: RowsKey,
}

/// How a file is shown: different values need different rows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RowsKey {
    pub split: bool,
    /// Folds of this file the user opened.
    pub unfolded: usize,
    /// The columns a wrapped line has, or `None` when lines do not wrap.
    pub wrap: Option<usize>,
}

impl FileRows {
    /// Lays `rows` out. Side by side pairs the two files; else each line is
    /// a row of its own (`left` only).
    pub fn new(diff: &FileDiff, rows: &[Row], key: RowsKey, row_h: f32, fold_h: f32) -> Self {
        let rows = if key.split && !diff.one_sided() {
            split_rows(&diff.lines, rows)
        } else {
            rows.iter()
                .map(|row| match *row {
                    Row::Line(ix) => SplitRow::Pair { left: Some(ix), right: None },
                    Row::Fold { start, len } => SplitRow::Fold { start, len },
                })
                .collect()
        };
        let line_h = |ix: Option<usize>| match (ix, key.wrap) {
            (Some(ix), Some(wrap)) => wrapped_lines(&diff.lines[ix].text, wrap) as f32 * row_h,
            _ => row_h,
        };
        let mut tops = Vec::with_capacity(rows.len() + 1);
        let mut y = 0.;
        for row in &rows {
            tops.push(y);
            y += match *row {
                SplitRow::Pair { left, right } => line_h(left).max(line_h(right)),
                SplitRow::Fold { .. } => fold_h,
            };
        }
        tops.push(y);
        Self { rows, tops, key }
    }

    pub fn height(&self) -> f32 {
        self.tops.last().copied().unwrap_or(0.)
    }

    /// The rows touching the band `from..to` (px from the first row).
    pub fn visible(&self, from: f32, to: f32) -> Range<usize> {
        let count = self.rows.len();
        let first = self.tops[1..].partition_point(|bottom| *bottom <= from);
        let end = self.tops[..count].partition_point(|top| *top < to);
        first.min(count)..end.max(first.min(count))
    }

    /// Where `line`'s row starts, when it is shown.
    pub fn top_of(&self, line: usize) -> Option<f32> {
        let at = self.rows.iter().position(|row| {
            matches!(*row, SplitRow::Pair { left, right }
                if left == Some(line) || right == Some(line))
        })?;
        Some(self.tops[at])
    }
}

/// How many rows a line takes when it wraps at `width` columns, breaking
/// between words like the text system does.
pub fn wrapped_lines(text: &str, width: usize) -> usize {
    let width = width.max(1);
    if columns(text) <= width {
        return 1;
    }
    let (mut rows, mut used, mut word) = (1usize, 0usize, 0usize);
    for c in text.chars() {
        let w = if c == '\t' { 4 } else { 1 };
        used += w;
        word = if c == ' ' || c == '\t' { 0 } else { word + w };
        if used > width {
            rows += 1;
            // The word that did not fit goes down whole, unless it is
            // longer than a row.
            used = if word < width && word > 0 { word } else { w };
            word = word.min(used);
        }
    }
    rows
}

/// A search hit: a byte range in the shown text of `lines[line]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    pub line: usize,
    pub range: std::ops::Range<usize>,
}

/// Case-insensitive, non-overlapping hits of `query` in `text`, as byte ranges.
pub fn find_in(text: &str, query: &str) -> Vec<std::ops::Range<usize>> {
    let needle: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    if needle.is_empty() {
        return Vec::new();
    }
    let hay: Vec<(usize, char)> =
        text.char_indices().flat_map(|(at, c)| c.to_lowercase().map(move |l| (at, l))).collect();
    let mut hits = Vec::new();
    let mut i = 0;
    while i + needle.len() <= hay.len() {
        if hay[i..i + needle.len()].iter().map(|(_, c)| *c).eq(needle.iter().copied()) {
            let start = hay[i].0;
            let last = hay[i + needle.len() - 1].0;
            let end = last + text[last..].chars().next().map_or(0, char::len_utf8);
            hits.push(start..end);
            i += needle.len();
        } else {
            i += 1;
        }
    }
    hits
}

/// Every hit of `query` in the diff's lines, top to bottom. `shown` turns a
/// line's text into what the viewer draws (tabs expanded), so ranges fit it.
pub fn find_matches(lines: &[DiffLine], query: &str, shown: impl Fn(&str) -> String) -> Vec<Match> {
    if query.trim().is_empty() {
        return Vec::new();
    }
    lines
        .iter()
        .enumerate()
        .flat_map(|(line, l)| {
            find_in(&shown(&l.text), query).into_iter().map(move |range| Match { line, range })
        })
        .collect()
}

/// The fold (by its start) hiding `line`, if any.
pub fn fold_hiding(rows: &[Row], line: usize) -> Option<usize> {
    rows.iter().find_map(|row| match *row {
        Row::Fold { start, len } if (start..start + len).contains(&line) => Some(start),
        _ => None,
    })
}

/// Lays `marks` over a line's syntax `base` styles: the result is sorted and
/// non-overlapping, as text highlighting needs; inside a mark the style is
/// `mark(base style there)`.
pub fn overlay<T: Clone>(
    base: &[(std::ops::Range<usize>, T)],
    marks: &[std::ops::Range<usize>],
    mark: impl Fn(Option<&T>) -> T,
) -> Vec<(std::ops::Range<usize>, T)> {
    if marks.is_empty() {
        return base.to_vec();
    }
    let mut cuts: Vec<usize> = base
        .iter()
        .flat_map(|(r, _)| [r.start, r.end])
        .chain(marks.iter().flat_map(|r| [r.start, r.end]))
        .collect();
    cuts.sort_unstable();
    cuts.dedup();
    let mut out: Vec<(std::ops::Range<usize>, T)> = Vec::new();
    for pair in cuts.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let style = base.iter().find(|(r, _)| r.start <= a && b <= r.end).map(|(_, s)| s);
        let marked = marks.iter().any(|r| r.start <= a && b <= r.end);
        match (marked, style) {
            (true, style) => out.push((a..b, mark(style))),
            (false, Some(style)) => out.push((a..b, style.clone())),
            (false, None) => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIFF: &str = "diff --git a/a.txt b/a.txt
index 1111111..2222222 100644
--- a/a.txt
+++ b/a.txt
@@ -1,4 +1,5 @@
 one
-two
+TWO
+three
 four
\\ No newline at end of file
";

    #[test]
    fn parses_lines_with_both_numbers() {
        let diff = parse_unified(DIFF);
        assert_eq!((diff.added, diff.removed, diff.binary), (2, 1, false));
        let numbers: Vec<_> = diff.lines.iter().map(|l| (l.kind, l.old, l.new)).collect();
        assert_eq!(
            numbers,
            [
                (LineKind::Context, Some(1), Some(1)),
                (LineKind::Removed, Some(2), None),
                (LineKind::Added, None, Some(2)),
                (LineKind::Added, None, Some(3)),
                (LineKind::Context, Some(3), Some(4)),
            ]
        );
        assert_eq!(diff.lines[2].text, "TWO");
    }

    #[test]
    fn later_hunks_start_at_their_header() {
        let diff = parse_unified("@@ -10,2 +12,2 @@ fn x\n a\n-b\n+c\n@@ -40 +42 @@\n-z\n");
        assert_eq!(diff.lines[0].old, Some(10));
        assert_eq!(diff.lines[0].new, Some(12));
        assert_eq!(diff.lines[3].old, Some(40));
        assert_eq!(diff.removed, 2);
    }

    #[test]
    fn new_and_binary_files() {
        let new = parse_unified("--- /dev/null\n+++ b/n.txt\n@@ -0,0 +1,2 @@\n+a\n+b\n");
        assert_eq!((new.added, new.lines[0].new, new.lines[1].new), (2, Some(1), Some(2)));
        let binary =
            parse_unified("diff --git a/x.png b/x.png\nBinary files a/x.png and b/x.png differ\n");
        assert!(binary.binary && binary.lines.is_empty());
        assert_eq!(parse_unified(""), FileDiff::default());
        assert!(new.one_sided());
    }

    fn lines(kinds: &str) -> Vec<DiffLine> {
        kinds
            .chars()
            .map(|c| DiffLine {
                kind: match c {
                    '+' => LineKind::Added,
                    '-' => LineKind::Removed,
                    _ => LineKind::Context,
                },
                old: None,
                new: None,
                text: String::new(),
            })
            .collect()
    }

    #[test]
    fn folds_long_unchanged_runs_but_keeps_context() {
        // 10 unchanged, a change, 10 unchanged, a change, 10 unchanged.
        let l = lines("..........+..........-..........");
        let rows = fold_rows(&l, 3, 3, &HashSet::new());
        assert_eq!(rows[0], Row::Fold { start: 0, len: 7 });
        assert_eq!(&rows[1..5], &[Row::Line(7), Row::Line(8), Row::Line(9), Row::Line(10)]);
        // Between the changes: 3 after, 4 hidden, 3 before.
        assert_eq!(rows[8], Row::Fold { start: 14, len: 4 });
        assert_eq!(*rows.last().unwrap(), Row::Fold { start: 25, len: 7 });
        let shown = rows.iter().filter(|r| matches!(r, Row::Line(_))).count();
        assert_eq!(shown, l.len() - 7 - 4 - 7);
    }

    #[test]
    fn short_runs_and_opened_folds_show_every_line() {
        let l = lines("....+....");
        assert!(fold_rows(&l, 3, 3, &HashSet::new()).iter().all(|r| matches!(r, Row::Line(_))));
        let l = lines("..........+");
        let open = HashSet::from([0]);
        assert_eq!(fold_rows(&l, 3, 3, &open).len(), l.len());
        // Only-unchanged (e.g. a mode change) folds entirely.
        assert_eq!(
            fold_rows(&lines("......"), 3, 3, &HashSet::new()),
            [Row::Fold { start: 0, len: 6 }]
        );
        assert!(fold_rows(&[], 3, 3, &HashSet::new()).is_empty());
    }

    #[test]
    fn side_by_side_pairs_changes_line_by_line() {
        // one, -two, -three, +TWO, four, +five, -six
        let l = lines(".--+.+-");
        let rows = fold_rows(&l, 3, 3, &HashSet::new());
        let pair = |left: Option<usize>, right: Option<usize>| SplitRow::Pair { left, right };
        assert_eq!(
            split_rows(&l, &rows),
            [
                pair(Some(0), Some(0)),
                pair(Some(1), Some(3)),
                pair(Some(2), None),
                pair(Some(4), Some(4)),
                pair(None, Some(5)),
                pair(Some(6), None),
            ]
        );
        // Folds stay folds, and each side's lines keep their order.
        let l = lines("..........-+");
        let rows = fold_rows(&l, 3, 3, &HashSet::new());
        let split = split_rows(&l, &rows);
        assert_eq!(split[0], SplitRow::Fold { start: 0, len: 7 });
        assert_eq!(*split.last().unwrap(), pair(Some(10), Some(11)));
        assert!(split_rows(&[], &[]).is_empty());
    }

    #[test]
    fn search_finds_every_hit_ignoring_case() {
        assert_eq!(find_in("Foo foo FOO", "foo"), [0..3, 4..7, 8..11]);
        assert_eq!(find_in("aaaa", "aa"), [0..2, 2..4]);
        assert_eq!(find_in("Grüße, GRÜSSE", "grü"), [0..4, 9..13]);
        assert!(find_in("abc", "").is_empty());
        assert!(find_in("abc", "abcd").is_empty());
        let mut l = lines(".+-");
        l[0].text = "let x = 1;".into();
        l[1].text = "\tlet y = X;".into();
        l[2].text = "nothing".into();
        let hits = find_matches(&l, "x", |t| t.replace('\t', "    "));
        assert_eq!(hits, [Match { line: 0, range: 4..5 }, Match { line: 1, range: 12..13 }]);
        assert!(find_matches(&l, "  ", |t| t.to_string()).is_empty());
    }

    #[test]
    fn offsets_and_folds_for_jumping_to_a_hit() {
        let l = lines("..........+..........");
        let rows = fold_rows(&l, 3, 3, &HashSet::new());
        // Fold (26 px) then lines 7, 8, 9 (20 px each) before line 10.
        let diff = FileDiff { lines: l.clone(), added: 1, ..Default::default() };
        let key = |split| RowsKey { split, unfolded: 0, wrap: None };
        let laid = FileRows::new(&diff, &rows, key(false), 20., 26.);
        assert_eq!(laid.top_of(10), Some(26. + 60.));
        assert_eq!(laid.top_of(2), None);
        assert_eq!(fold_hiding(&rows, 2), Some(0));
        assert_eq!(fold_hiding(&rows, 8), None);
        let split = FileRows::new(&diff, &rows, key(true), 20., 26.);
        assert_eq!(split.top_of(10), Some(86.));
        assert_eq!(split.top_of(12), Some(126.));
        assert_eq!(split.height(), 26. + 7. * 20. + 26.);
        // A band of the screen takes the rows that touch it, and no others.
        assert_eq!(split.visible(-100., 26.), 0..1);
        assert_eq!(split.visible(30., 70.), 1..4);
        assert_eq!(split.visible(-100., 1e6), 0..split.rows.len());
        assert!(split.visible(1e6, 2e6).is_empty());
    }

    #[test]
    fn a_new_file_has_one_side_only() {
        let diff = FileDiff::new_file("a\r\n\tb");
        assert_eq!((diff.added, diff.widest, diff.last_line), (2, 5, 2));
        assert!(diff.one_sided());
        let rows = fold_rows(&diff.lines, 3, 3, &HashSet::new());
        let key = RowsKey { split: true, unfolded: 0, wrap: None };
        let laid = FileRows::new(&diff, &rows, key, 20., 26.);
        assert_eq!(laid.rows[0], SplitRow::Pair { left: Some(0), right: None });
        assert!(!FileDiff::default().one_sided());
        assert!(!parse_unified(DIFF).one_sided());
    }

    #[test]
    fn wrapped_lines_break_between_words() {
        assert_eq!(wrapped_lines("short", 10), 1);
        assert_eq!(wrapped_lines("aaaa bbbb cccc", 10), 2);
        assert_eq!(wrapped_lines("aaaa bbbbbbbb cc", 10), 3);
        // A word longer than a row is cut.
        assert_eq!(wrapped_lines(&"x".repeat(25), 10), 3);
    }

    #[test]
    fn marks_lay_over_syntax_colours() {
        // Syntax: 0..3 keyword (k), 4..7 string (s). Mark 2..5.
        let base = vec![(0..3, "k".to_string()), (4..7, "s".to_string())];
        let out = overlay(&base, std::slice::from_ref(&(2..5)), |b| {
            format!("M{}", b.map_or("", |s| s.as_str()))
        });
        assert_eq!(
            out,
            [
                (0..2, "k".to_string()),
                (2..3, "Mk".to_string()),
                (3..4, "M".to_string()),
                (4..5, "Ms".to_string()),
                (5..7, "s".to_string()),
            ]
        );
        assert_eq!(overlay(&base, &[], |_| String::new()), base);
        let plain: Vec<(std::ops::Range<usize>, u8)> = Vec::new();
        assert_eq!(overlay(&plain, std::slice::from_ref(&(1..2)), |_| 9), [(1..2, 9)]);
    }
}
