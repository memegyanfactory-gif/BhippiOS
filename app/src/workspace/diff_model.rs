//! A unified diff turned into rows a viewer can draw: each line with its old
//! and new line numbers, and long unchanged runs folded into one
//! "N unmodified lines" row that can be unfolded.

use std::collections::HashSet;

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
}
