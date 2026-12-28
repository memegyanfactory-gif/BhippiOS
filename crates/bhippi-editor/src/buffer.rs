//! The text and its selections: a rope (LF line breaks only), one or more
//! carets/selections, and every edit as an undoable transaction.
//!
//! Offsets are char indices into the rope. Edits go through [`Buffer::apply`],
//! which takes non-overlapping ranges in the current text, applies them
//! left to right and records them for undo and for the syntax tree.

use std::ops::Range;
use std::time::{Duration, Instant};

use ropey::Rope;

use crate::lang::{Comment, Lang};
use crate::movement;

/// Typing within this long of the previous keystroke undoes together.
const GROUP_WINDOW: Duration = Duration::from_millis(1200);

/// One caret, or a selection from `anchor` to `head` (the caret end).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    pub anchor: usize,
    pub head: usize,
    /// Display column kept across Up/Down moves.
    pub goal: Option<usize>,
}

impl Selection {
    pub fn caret(at: usize) -> Self {
        Self { anchor: at, head: at, goal: None }
    }

    pub fn new(anchor: usize, head: usize) -> Self {
        Self { anchor, head, goal: None }
    }

    pub fn start(&self) -> usize {
        self.anchor.min(self.head)
    }

    pub fn end(&self) -> usize {
        self.anchor.max(self.head)
    }

    pub fn range(&self) -> Range<usize> {
        self.start()..self.end()
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    pub fn reversed(&self) -> bool {
        self.head < self.anchor
    }
}

/// Lines picked for the chat ("Attach as context", "Add comment").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snippet {
    /// 1-based, inclusive.
    pub first_line: usize,
    pub last_line: usize,
    pub text: String,
}

/// One replacement, as applied: `removed` was at `at`, `inserted` replaced it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub at: usize,
    pub removed: String,
    pub inserted: String,
}

/// An edit in bytes and (row, byte column) points, for tree-sitter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteEdit {
    pub start_byte: usize,
    pub old_end_byte: usize,
    pub new_end_byte: usize,
    pub start_point: (usize, usize),
    pub old_end_point: (usize, usize),
    pub new_end_point: (usize, usize),
}

/// What kind of change a transaction was, for grouping undo steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditKind {
    Typing,
    Deleting,
    Other,
}

#[derive(Debug, Clone)]
struct Transaction {
    id: u64,
    edits: Vec<Edit>,
    before: Vec<Selection>,
    after: Vec<Selection>,
    kind: EditKind,
    at: Instant,
}

/// Text, selections and history.
pub struct Buffer {
    rope: Rope,
    selections: Vec<Selection>,
    /// Index of the newest selection (the one the view keeps in sight).
    primary: usize,
    undo: Vec<Transaction>,
    redo: Vec<Transaction>,
    next_id: u64,
    /// The undo step the file on disk matches (0: the loaded text).
    saved_id: u64,
    /// The next edit starts a new undo step.
    break_group: bool,
    version: u64,
    syntax_edits: Vec<ByteEdit>,
    /// Lines touched since last taken, as they are numbered now.
    touched: Option<Range<usize>>,
    pub lang: Lang,
    pub tab_size: usize,
    pub insert_spaces: bool,
    pub read_only: bool,
}

impl Buffer {
    pub fn new(text: &str, lang: Lang) -> Self {
        let (insert_spaces, tab_size) = detect_indent(text);
        Self {
            rope: Rope::from_str(text),
            selections: vec![Selection::caret(0)],
            primary: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            next_id: 1,
            saved_id: 0,
            break_group: false,
            version: 0,
            syntax_edits: Vec::new(),
            touched: None,
            lang,
            tab_size,
            insert_spaces,
            read_only: false,
        }
    }

    pub fn rope(&self) -> &Rope {
        &self.rope
    }

    pub fn text(&self) -> String {
        self.rope.to_string()
    }

    pub fn len(&self) -> usize {
        self.rope.len_chars()
    }

    pub fn is_empty(&self) -> bool {
        self.rope.len_chars() == 0
    }

    pub fn line_count(&self) -> usize {
        self.rope.len_lines()
    }

    /// Bumps on every change to the text.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// The text differs from what was last loaded or saved.
    pub fn is_dirty(&self) -> bool {
        self.undo.last().map_or(0, |t| t.id) != self.saved_id
    }

    /// The text now matches the file on disk.
    pub fn mark_saved(&mut self) {
        self.saved_id = self.undo.last().map_or(0, |t| t.id);
        self.break_group = true;
    }

    /// Replaces the whole text (a reload from disk) as an undoable step,
    /// keeping carets near where they were. The result counts as saved.
    pub fn reload(&mut self, text: &str) {
        if self.rope == text {
            self.mark_saved();
            return;
        }
        let carets: Vec<(usize, usize)> = self
            .selections
            .iter()
            .map(|s| {
                let line = self.rope.char_to_line(s.head);
                (line, s.head - self.rope.line_to_char(line))
            })
            .collect();
        let len = self.len();
        self.break_group = true;
        self.apply(vec![(0..len, text.to_string())], EditKind::Other, |b, _| {
            carets
                .iter()
                .map(|&(line, col)| {
                    let line = line.min(b.rope.len_lines() - 1);
                    let col = col.min(b.line_len(line));
                    Selection::caret(b.rope.line_to_char(line) + col)
                })
                .collect()
        });
        self.mark_saved();
    }

    /// The text has become another one without anybody typing here:
    /// `changes` are ranges of the text as it is, which do not overlap.
    /// Carets stay where they are in what is still there. What could be
    /// undone belonged to the text as it was, so it is forgotten; the result
    /// counts as saved.
    pub fn follow(&mut self, mut changes: Vec<(Range<usize>, String)>) {
        changes.sort_by_key(|(r, _)| r.start);
        let put =
            |s: &Selection| Selection::new(map_pos(s.anchor, &changes), map_pos(s.head, &changes));
        let primary = self.selections.get(self.primary).map(put);
        self.selections = self.selections.iter().map(put).collect();
        for (range, text) in changes.iter().rev() {
            self.replace_raw(range.start, range.end, text);
        }
        self.normalize(primary);
        self.undo.clear();
        self.redo.clear();
        (self.saved_id, self.break_group) = (0, true);
    }

    pub fn take_syntax_edits(&mut self) -> Vec<ByteEdit> {
        std::mem::take(&mut self.syntax_edits)
    }

    /// Lines changed since the last call (for caches keyed by line).
    pub fn take_touched_lines(&mut self) -> Option<Range<usize>> {
        self.touched.take()
    }

    // ------------------------------------------------------------ lines

    /// Chars in `line`, without its line break.
    pub fn line_len(&self, line: usize) -> usize {
        let slice = self.rope.line(line);
        let len = slice.len_chars();
        if len > 0 && slice.char(len - 1) == '\n' { len - 1 } else { len }
    }

    pub fn line_start(&self, line: usize) -> usize {
        self.rope.line_to_char(line)
    }

    pub fn line_end(&self, line: usize) -> usize {
        self.line_start(line) + self.line_len(line)
    }

    /// `line`'s text without its line break.
    pub fn line_text(&self, line: usize) -> String {
        let mut text = self.rope.line(line).to_string();
        if text.ends_with('\n') {
            text.pop();
        }
        text
    }

    pub fn char_to_line(&self, at: usize) -> usize {
        self.rope.char_to_line(at.min(self.len()))
    }

    /// (line, char column) of an offset.
    pub fn line_col(&self, at: usize) -> (usize, usize) {
        let at = at.min(self.len());
        let line = self.rope.char_to_line(at);
        (line, at - self.rope.line_to_char(line))
    }

    /// The offset of (line, column), clamped into the text.
    pub fn offset(&self, line: usize, col: usize) -> usize {
        let line = line.min(self.line_count().saturating_sub(1));
        self.line_start(line) + col.min(self.line_len(line))
    }

    pub fn slice(&self, range: Range<usize>) -> String {
        let end = range.end.min(self.len());
        let start = range.start.min(end);
        self.rope.slice(start..end).to_string()
    }

    pub fn char_at(&self, at: usize) -> Option<char> {
        (at < self.len()).then(|| self.rope.char(at))
    }

    /// The leading whitespace of `line`.
    pub fn indent_of(&self, line: usize) -> String {
        self.rope.line(line).chars().take_while(|c| *c == ' ' || *c == '\t').collect()
    }

    /// One level of indentation (a tab or `tab_size` spaces).
    pub fn indent_unit(&self) -> String {
        if self.insert_spaces { " ".repeat(self.tab_size) } else { "\t".into() }
    }

    // ------------------------------------------------------- selections

    pub fn selections(&self) -> &[Selection] {
        &self.selections
    }

    pub fn primary(&self) -> Selection {
        self.selections[self.primary.min(self.selections.len() - 1)]
    }

    pub fn primary_index(&self) -> usize {
        self.primary.min(self.selections.len() - 1)
    }

    /// Sets the selections (sorted and merged; the last one given is primary).
    pub fn set_selections(&mut self, selections: Vec<Selection>) {
        let primary = selections.last().copied();
        self.selections = selections;
        self.normalize(primary);
        self.break_group = true;
    }

    pub fn set_caret(&mut self, at: usize) {
        self.set_selections(vec![Selection::caret(at.min(self.len()))]);
    }

    /// Adds a selection and makes it the primary one.
    pub fn add_selection(&mut self, selection: Selection) {
        let mut all = self.selections.clone();
        all.push(selection);
        self.set_selections(all);
    }

    /// Collapses to the primary selection.
    pub fn single_selection(&mut self) -> bool {
        if self.selections.len() < 2 {
            return false;
        }
        self.selections = vec![self.primary()];
        self.primary = 0;
        true
    }

    /// Sorts, clamps and merges overlapping selections, keeping `primary`.
    fn normalize(&mut self, primary: Option<Selection>) {
        let len = self.len();
        for s in &mut self.selections {
            s.anchor = s.anchor.min(len);
            s.head = s.head.min(len);
        }
        if self.selections.is_empty() {
            self.selections.push(Selection::caret(0));
        }
        let mut order: Vec<Selection> = self.selections.clone();
        order.sort_by_key(|s| (s.start(), s.end()));
        let mut merged: Vec<Selection> = Vec::with_capacity(order.len());
        for s in order {
            if let Some(last) = merged.last_mut() {
                let overlaps = if s.is_empty() && last.is_empty() {
                    s.start() == last.start()
                } else {
                    s.start() < last.end() || (s.start() == last.end() && s.is_empty())
                };
                if overlaps {
                    let start = last.start().min(s.start());
                    let end = last.end().max(s.end());
                    let reversed = last.reversed();
                    *last = if reversed {
                        Selection::new(end, start)
                    } else {
                        Selection::new(start, end)
                    };
                    continue;
                }
            }
            merged.push(s);
        }
        self.primary = primary
            .and_then(|p| merged.iter().position(|s| s.start() <= p.head && p.head <= s.end()))
            .unwrap_or(merged.len() - 1);
        self.selections = merged;
    }

    /// Moves every selection with `f(buffer, selection) -> new head`;
    /// `extend` keeps the anchor (Shift), else carets collapse there.
    pub fn move_selections(
        &mut self,
        extend: bool,
        mut f: impl FnMut(&Buffer, &Selection) -> (usize, Option<usize>),
    ) {
        let primary = self.primary();
        let mut primary_new = None;
        let moved: Vec<Selection> = self
            .selections
            .iter()
            .map(|s| {
                let (head, goal) = f(self, s);
                let new = if extend {
                    Selection { anchor: s.anchor, head, goal }
                } else {
                    Selection { anchor: head, head, goal }
                };
                if *s == primary {
                    primary_new = Some(new);
                }
                new
            })
            .collect();
        self.selections = moved;
        self.normalize(primary_new);
        self.break_group = true;
    }

    /// The selected texts, in order.
    pub fn selected_texts(&self) -> Vec<String> {
        self.selections.iter().map(|s| self.slice(s.range())).collect()
    }

    pub fn has_selection(&self) -> bool {
        self.selections.iter().any(|s| !s.is_empty())
    }

    pub fn select_all(&mut self) {
        self.set_selections(vec![Selection::new(0, self.len())]);
    }

    // ------------------------------------------------------------ edits

    /// Replaces `changes` (non-overlapping ranges in the current text, any
    /// order) and sets the selections with `after(buffer, new_ranges)`,
    /// where `new_ranges[i]` is where change `i`'s text now is.
    pub fn apply(
        &mut self,
        mut changes: Vec<(Range<usize>, String)>,
        kind: EditKind,
        after: impl FnOnce(&Buffer, &[Range<usize>]) -> Vec<Selection>,
    ) {
        if self.read_only {
            return;
        }
        let mut order: Vec<usize> = (0..changes.len()).collect();
        order.sort_by_key(|&i| (changes[i].0.start, changes[i].0.end));
        let before = self.selections.clone();
        let mut edits = Vec::with_capacity(changes.len());
        let mut new_ranges = vec![0..0; changes.len()];
        let mut delta: isize = 0;
        let mut last_end = 0usize;
        for i in order {
            let (range, text) = std::mem::take(&mut changes[i]);
            let start = (range.start.max(last_end) as isize + delta) as usize;
            let end = ((range.end.max(range.start).max(last_end)) as isize + delta) as usize;
            last_end = range.end.max(last_end);
            let removed = self.replace_raw(start, end, &text);
            let inserted_len = text.chars().count();
            new_ranges[i] = start..start + inserted_len;
            delta += inserted_len as isize - (end - start) as isize;
            if removed.is_empty() && text.is_empty() {
                continue;
            }
            edits.push(Edit { at: start, removed, inserted: text });
        }
        let selections = after(self, &new_ranges);
        let primary = selections.last().copied();
        self.selections = selections;
        self.normalize(primary);
        if edits.is_empty() {
            return;
        }
        self.redo.clear();
        let now = Instant::now();
        let after_sel = self.selections.clone();
        let merge = !self.break_group
            && kind != EditKind::Other
            && self.undo.last().is_some_and(|last| {
                last.kind == kind
                    && now.duration_since(last.at) < GROUP_WINDOW
                    && last.after == before
                    && last.id != self.saved_id
                    && !edits.iter().any(|e| e.inserted.contains('\n'))
            });
        if merge {
            let last = self.undo.last_mut().expect("checked");
            last.edits.extend(edits);
            last.after = after_sel;
            last.at = now;
        } else {
            let id = self.next_id;
            self.next_id += 1;
            self.undo.push(Transaction { id, edits, before, after: after_sel, kind, at: now });
        }
        self.break_group = false;
    }

    /// Replaces chars `start..end` with `text`; returns what was removed.
    fn replace_raw(&mut self, start: usize, end: usize, text: &str) -> String {
        let rope = &self.rope;
        let start_byte = rope.char_to_byte(start);
        let old_end_byte = rope.char_to_byte(end);
        let start_point = byte_point(rope, start_byte);
        let old_end_point = byte_point(rope, old_end_byte);
        let first_line = rope.char_to_line(start);
        let lines = rope.len_lines();
        let removed = rope.slice(start..end).to_string();
        if end > start {
            self.rope.remove(start..end);
        }
        if !text.is_empty() {
            self.rope.insert(start, text);
        }
        let new_end_byte = start_byte + text.len();
        let new_end_point = byte_point(&self.rope, new_end_byte);
        self.syntax_edits.push(ByteEdit {
            start_byte,
            old_end_byte,
            new_end_byte,
            start_point,
            old_end_point,
            new_end_point,
        });
        let last_line = self.rope.char_to_line(start + text.chars().count());
        self.touched = Some(match self.touched.take() {
            Some(t) => {
                // What was touched further down has moved along.
                let more = self.rope.len_lines() as isize - lines as isize;
                let more = if t.end > first_line { more } else { 0 };
                let end = t.end.saturating_add_signed(more).max(last_line + 1);
                t.start.min(first_line)..end
            }
            None => first_line..last_line + 1,
        });
        self.version += 1;
        removed
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        if self.read_only {
            return false;
        }
        let Some(t) = self.undo.pop() else { return false };
        for edit in t.edits.iter().rev() {
            let end = edit.at + edit.inserted.chars().count();
            self.replace_raw(edit.at, end, &edit.removed);
        }
        self.selections = t.before.clone();
        self.normalize(t.before.last().copied());
        self.redo.push(t);
        self.break_group = true;
        true
    }

    pub fn redo(&mut self) -> bool {
        if self.read_only {
            return false;
        }
        let Some(t) = self.redo.pop() else { return false };
        for edit in &t.edits {
            let end = edit.at + edit.removed.chars().count();
            self.replace_raw(edit.at, end, &edit.inserted);
        }
        self.selections = t.after.clone();
        self.normalize(t.after.last().copied());
        self.undo.push(t);
        self.break_group = true;
        true
    }

    /// Types `text` over every selection (no auto-pairs: see [`Self::type_char`]).
    pub fn insert(&mut self, text: &str) {
        let kind = if text.contains('\n') { EditKind::Other } else { EditKind::Typing };
        let changes = self.selections.iter().map(|s| (s.range(), text.to_string())).collect();
        self.apply(changes, kind, |_, ranges| {
            ranges.iter().map(|r| Selection::caret(r.end)).collect()
        });
    }

    /// Pastes: one line per caret when the counts match, else everywhere.
    pub fn paste(&mut self, text: &str, whole_line: bool) {
        let lines: Vec<&str> = text.split('\n').collect();
        let n = self.selections.len();
        if n > 1 && lines.len() == n {
            let changes = self
                .selections
                .iter()
                .zip(lines)
                .map(|(s, line)| (s.range(), line.to_string()))
                .collect();
            self.apply(changes, EditKind::Other, |_, ranges| {
                ranges.iter().map(|r| Selection::caret(r.end)).collect()
            });
            return;
        }
        if whole_line && !self.has_selection() {
            // A line copied without a selection goes in above the caret's line.
            let carets: Vec<usize> = self.selections.iter().map(|s| s.head).collect();
            let changes: Vec<(Range<usize>, String)> = carets
                .iter()
                .map(|&c| {
                    let start = self.line_start(self.char_to_line(c));
                    (start..start, text.to_string())
                })
                .collect();
            let map = changes.clone();
            self.apply(changes, EditKind::Other, move |_, _| {
                carets.iter().map(|&c| Selection::caret(map_pos(c, &map))).collect()
            });
            return;
        }
        self.insert(text);
    }

    /// Types one character the way an editor does: closes brackets and
    /// quotes, steps over a closer that is already there, and wraps a
    /// selection in a typed pair.
    pub fn type_char(&mut self, c: char) {
        let closer = match c {
            '(' => Some(')'),
            '[' => Some(']'),
            '{' => Some('}'),
            '"' => Some('"'),
            '\'' => Some('\''),
            '`' => Some('`'),
            _ => None,
        };
        let is_closer = matches!(c, ')' | ']' | '}' | '"' | '\'' | '`');
        let all_empty = !self.has_selection();
        // Step over a closer the editor added.
        if is_closer && all_empty && self.selections.iter().all(|s| self.char_at(s.head) == Some(c))
        {
            self.move_selections(false, |_, s| (s.head + 1, None));
            self.break_group = false;
            return;
        }
        if let Some(close) = closer {
            if !all_empty {
                // Wrap each selection.
                let changes: Vec<(Range<usize>, String)> = self
                    .selections
                    .iter()
                    .map(|s| (s.range(), format!("{c}{}{close}", self.slice(s.range()))))
                    .collect();
                self.apply(changes, EditKind::Other, |_, ranges| {
                    ranges.iter().map(|r| Selection::new(r.start + 1, r.end - 1)).collect()
                });
                return;
            }
            let pair_ok = self.selections.iter().all(|s| self.should_pair(c, s.head));
            if pair_ok {
                let changes =
                    self.selections.iter().map(|s| (s.range(), format!("{c}{close}"))).collect();
                self.apply(changes, EditKind::Typing, |_, ranges| {
                    ranges.iter().map(|r| Selection::caret(r.start + 1)).collect()
                });
                return;
            }
        }
        let mut buf = [0u8; 4];
        self.insert(c.encode_utf8(&mut buf));
    }

    /// Whether typing opener `c` at `at` should add its closer.
    fn should_pair(&self, c: char, at: usize) -> bool {
        let next = self.char_at(at);
        let prev = at.checked_sub(1).and_then(|p| self.char_at(p));
        let next_ok = next.is_none_or(|n| n.is_whitespace() || ")]}>,;:".contains(n));
        if matches!(c, '"' | '\'' | '`') {
            // Not after a word character (it's an apostrophe or a suffix).
            let prev_ok = prev.is_none_or(|p| !(p.is_alphanumeric() || p == '_' || p == c));
            if c == '\'' && self.lang == Lang::Rust {
                // Lifetimes: `<'a>`, `&'static`.
                return false;
            }
            return next_ok && prev_ok;
        }
        next_ok
    }

    /// Backspace: deletes the selection, or the char before each caret
    /// (a whole indent step in leading spaces; both halves of an empty pair).
    pub fn backspace(&mut self) {
        let changes: Vec<(Range<usize>, String)> = self
            .selections
            .iter()
            .map(|s| {
                if !s.is_empty() {
                    return (s.range(), String::new());
                }
                let at = s.head;
                if at == 0 {
                    return (0..0, String::new());
                }
                let prev = self.char_at(at - 1);
                let next = self.char_at(at);
                if let (Some(p), Some(n)) = (prev, next)
                    && matches!(
                        (p, n),
                        ('(', ')')
                            | ('[', ']')
                            | ('{', '}')
                            | ('"', '"')
                            | ('\'', '\'')
                            | ('`', '`')
                    )
                {
                    return (at - 1..at + 1, String::new());
                }
                let (line, col) = self.line_col(at);
                if self.insert_spaces && col > 0 {
                    let start = self.line_start(line);
                    let before = self.slice(start..at);
                    if before.chars().all(|c| c == ' ') {
                        let step = (col - 1) % self.tab_size + 1;
                        return (at - step..at, String::new());
                    }
                }
                (movement::prev_grapheme(self, at)..at, String::new())
            })
            .collect();
        self.delete_changes(changes);
    }

    /// Delete: the selection, or the char after each caret.
    pub fn delete_forward(&mut self) {
        let changes: Vec<(Range<usize>, String)> = self
            .selections
            .iter()
            .map(|s| {
                if s.is_empty() {
                    (s.head..movement::next_grapheme(self, s.head), String::new())
                } else {
                    (s.range(), String::new())
                }
            })
            .collect();
        self.delete_changes(changes);
    }

    /// Ctrl+Backspace / Ctrl+Delete.
    pub fn delete_word(&mut self, forward: bool) {
        let changes: Vec<(Range<usize>, String)> = self
            .selections
            .iter()
            .map(|s| {
                if !s.is_empty() {
                    (s.range(), String::new())
                } else if forward {
                    (s.head..movement::next_word_end(self, s.head), String::new())
                } else {
                    (movement::prev_word_start(self, s.head)..s.head, String::new())
                }
            })
            .collect();
        self.delete_changes(changes);
    }

    fn delete_changes(&mut self, changes: Vec<(Range<usize>, String)>) {
        let changes = merge_ranges(changes);
        if changes.iter().all(|(r, _)| r.is_empty()) {
            return;
        }
        self.apply(changes, EditKind::Deleting, |_, ranges| {
            ranges.iter().map(|r| Selection::caret(r.start)).collect()
        });
    }

    /// Enter: a new line that keeps the indent, one step deeper after an
    /// opener, and splits `{|}` into three lines.
    pub fn newline(&mut self) {
        let unit = self.indent_unit();
        let mut carets_after: Vec<usize> = Vec::new();
        let changes: Vec<(Range<usize>, String)> = self
            .selections
            .iter()
            .map(|s| {
                let (line, _) = self.line_col(s.start());
                let indent = self.indent_of(line);
                let start = self.line_start(line);
                let before = self.slice(start..s.start());
                let trimmed = before.trim_end();
                let opener = trimmed.chars().last();
                let deeper = matches!(opener, Some('{' | '(' | '['))
                    || (opener == Some(':') && self.lang.indents_after_colon());
                let next = self.slice(s.end()..self.line_end(self.char_to_line(s.end())));
                let next_trim = next.trim_start();
                let closes = matches!(
                    (opener, next_trim.chars().next()),
                    (Some('{'), Some('}')) | (Some('('), Some(')')) | (Some('['), Some(']'))
                );
                // Whitespace before the caret on a line that is only indent stays put.
                let indent = if before.trim().is_empty() {
                    before.chars().take_while(|c| *c == ' ' || *c == '\t').collect::<String>()
                } else {
                    indent
                };
                // Trailing spaces before the caret and leading ones after go.
                let trailing = before.len() - before.trim_end().len();
                let trailing_chars = before[before.len() - trailing..].chars().count();
                let lead_after = next.chars().take_while(|c| *c == ' ' || *c == '\t').count();
                let range = if before.trim().is_empty() {
                    s.range()
                } else {
                    s.start() - trailing_chars..s.end() + lead_after
                };
                if closes {
                    let inner = format!("{indent}{unit}");
                    let text = format!("\n{inner}\n{indent}");
                    carets_after.push(1 + inner.chars().count());
                    (range, text)
                } else if deeper {
                    let text = format!("\n{indent}{unit}");
                    carets_after.push(text.chars().count());
                    (range, text)
                } else {
                    let text = format!("\n{indent}");
                    carets_after.push(text.chars().count());
                    (range, text)
                }
            })
            .collect();
        self.apply(changes, EditKind::Other, |_, ranges| {
            ranges.iter().zip(&carets_after).map(|(r, c)| Selection::caret(r.start + c)).collect()
        });
    }

    /// Ctrl+Enter / Ctrl+Shift+Enter: a new line below or above, caret on it.
    pub fn open_line(&mut self, above: bool) {
        let lines: Vec<usize> = self.selections.iter().map(|s| self.char_to_line(s.head)).collect();
        let mut seen = std::collections::BTreeSet::new();
        let mut changes = Vec::new();
        let mut lens = Vec::new();
        for line in lines {
            if !seen.insert(line) {
                continue;
            }
            let indent = self.indent_of(line);
            if above {
                let at = self.line_start(line);
                lens.push(indent.chars().count());
                changes.push((at..at, format!("{indent}\n")));
            } else {
                let at = self.line_end(line);
                lens.push(indent.chars().count() + 1);
                changes.push((at..at, format!("\n{indent}")));
            }
        }
        self.apply(changes, EditKind::Other, |_, ranges| {
            ranges.iter().zip(&lens).map(|(r, len)| Selection::caret(r.start + len)).collect()
        });
    }

    /// The lines the selections cover (a selection ending at a line's very
    /// start does not include that line).
    pub fn selected_lines(&self) -> Vec<Range<usize>> {
        let mut out: Vec<Range<usize>> = Vec::new();
        for s in &self.selections {
            let first = self.char_to_line(s.start());
            let mut last = self.char_to_line(s.end());
            if last > first && self.line_start(last) == s.end() {
                last -= 1;
            }
            match out.last_mut() {
                Some(prev) if first <= prev.end => prev.end = prev.end.max(last + 1),
                _ => out.push(first..last + 1),
            }
        }
        out
    }

    /// Tab: indents selected lines, or inserts an indent at each caret.
    pub fn indent(&mut self) {
        let multi_line = self
            .selections
            .iter()
            .any(|s| !s.is_empty() && self.char_to_line(s.start()) != self.char_to_line(s.end()));
        if !multi_line {
            let changes: Vec<(Range<usize>, String)> = self
                .selections
                .iter()
                .map(|s| {
                    let text = if self.insert_spaces {
                        let (_, col) = self.line_col(s.start());
                        let line = self.char_to_line(s.start());
                        let display = crate::layout::display_col(
                            &self.slice(self.line_start(line)..self.line_start(line) + col),
                            col,
                            self.tab_size,
                        );
                        " ".repeat(self.tab_size - display % self.tab_size)
                    } else {
                        "\t".into()
                    };
                    (s.range(), text)
                })
                .collect();
            self.apply(changes, EditKind::Typing, |_, ranges| {
                ranges.iter().map(|r| Selection::caret(r.end)).collect()
            });
            return;
        }
        let unit = self.indent_unit();
        let mut changes = Vec::new();
        for lines in self.selected_lines() {
            for line in lines {
                if self.line_len(line) == 0 {
                    continue;
                }
                let at = self.line_start(line);
                changes.push((at..at, unit.clone()));
            }
        }
        self.apply_line_changes(changes);
    }

    /// Shift+Tab: removes one indent step from each selected line.
    pub fn outdent(&mut self) {
        let mut changes = Vec::new();
        for lines in self.selected_lines() {
            for line in lines {
                let start = self.line_start(line);
                let indent = self.indent_of(line);
                let remove = if indent.starts_with('\t') {
                    1
                } else {
                    indent.chars().take(self.tab_size).take_while(|c| *c == ' ').count()
                };
                if remove > 0 {
                    changes.push((start..start + remove, String::new()));
                }
            }
        }
        self.apply_line_changes(changes);
    }

    /// Applies edits at line starts and moves the selections along.
    fn apply_line_changes(&mut self, changes: Vec<(Range<usize>, String)>) {
        if changes.is_empty() {
            return;
        }
        let old = self.selections.clone();
        let primary = self.primary_index();
        let map = changes.clone();
        self.apply(changes, EditKind::Other, move |_, _| {
            let mut out: Vec<Selection> = old
                .iter()
                .map(|s| Selection {
                    anchor: map_pos(s.anchor, &map),
                    head: map_pos(s.head, &map),
                    goal: None,
                })
                .collect();
            let p = out.remove(primary);
            out.push(p);
            out
        });
    }

    /// Ctrl+/: comments or uncomments the selected lines.
    pub fn toggle_comment(&mut self) {
        let comment = self.lang.comment();
        let mut changes = Vec::new();
        for lines in self.selected_lines() {
            let lines: Vec<usize> = lines.collect();
            let text: Vec<String> = lines.iter().map(|&l| self.line_text(l)).collect();
            let non_blank: Vec<usize> =
                (0..lines.len()).filter(|&i| !text[i].trim().is_empty()).collect();
            if non_blank.is_empty() {
                continue;
            }
            match comment {
                Comment::Line(token) => {
                    let all = non_blank.iter().all(|&i| text[i].trim_start().starts_with(token));
                    if all {
                        for &i in &non_blank {
                            let lead = text[i].len() - text[i].trim_start().len();
                            let lead_chars = text[i][..lead].chars().count();
                            let rest = &text[i][lead + token.len()..];
                            let extra = usize::from(rest.starts_with(' '));
                            let at = self.line_start(lines[i]) + lead_chars;
                            changes.push((at..at + token.chars().count() + extra, String::new()));
                        }
                    } else {
                        let min_indent = non_blank
                            .iter()
                            .map(|&i| {
                                text[i].chars().take_while(|c| *c == ' ' || *c == '\t').count()
                            })
                            .min()
                            .unwrap_or(0);
                        for &i in &non_blank {
                            let at = self.line_start(lines[i]) + min_indent;
                            changes.push((at..at, format!("{token} ")));
                        }
                    }
                }
                Comment::Block(open, close) => {
                    let all = non_blank.iter().all(|&i| {
                        let t = text[i].trim();
                        t.starts_with(open) && t.ends_with(close)
                    });
                    for &i in &non_blank {
                        let line = lines[i];
                        let start = self.line_start(line);
                        let t = &text[i];
                        let lead = t.chars().take_while(|c| c.is_whitespace()).count();
                        if all {
                            let body = t.trim();
                            let inner = body[open.len()..body.len() - close.len()].trim();
                            let range = start + lead..start + lead + body.chars().count();
                            changes.push((range, inner.to_string()));
                        } else {
                            let body = t.trim_end();
                            let range = start + lead..start + body.chars().count();
                            changes.push((range, format!("{open} {} {close}", body.trim_start())));
                        }
                    }
                }
            }
        }
        if changes.is_empty() {
            return;
        }
        // Selections keep covering their lines.
        let old = self.selections.clone();
        let primary = self.primary_index();
        let map = changes.clone();
        self.apply(changes, EditKind::Other, move |_, _| {
            let mut out: Vec<Selection> = old
                .iter()
                .map(|s| Selection {
                    anchor: map_pos(s.anchor, &map),
                    head: map_pos(s.head, &map),
                    goal: None,
                })
                .collect();
            let p = out.remove(primary);
            out.push(p);
            out
        });
    }

    /// Alt+Up / Alt+Down: moves the selected lines past their neighbour.
    pub fn move_lines(&mut self, down: bool) {
        let blocks = self.selected_lines();
        let last_line = self.line_count() - 1;
        if (down && blocks.last().is_some_and(|b| b.end > last_line))
            || (!down && blocks.first().is_some_and(|b| b.start == 0))
        {
            return;
        }
        let mut changes = Vec::new();
        let mut shifts: Vec<(Range<usize>, isize)> = Vec::new();
        for block in &blocks {
            let (first, last) = (block.start, block.end - 1);
            let (other, lo, hi) =
                if down { (last + 1, first, last + 1) } else { (first - 1, first - 1, last) };
            let start = self.line_start(lo);
            let end = self.line_end(hi);
            let block_text =
                (first..=last).map(|l| self.line_text(l)).collect::<Vec<_>>().join("\n");
            let other_text = self.line_text(other);
            let text = if down {
                format!("{other_text}\n{block_text}")
            } else {
                format!("{block_text}\n{other_text}")
            };
            let other_len = other_text.chars().count() as isize + 1;
            let block_range = self.line_start(first)..self.line_end(last) + 1;
            shifts.push((block_range, if down { other_len } else { -other_len }));
            changes.push((start..end, text));
        }
        let old = self.selections.clone();
        let primary = self.primary_index();
        self.apply(changes, EditKind::Other, move |_, _| {
            let mut out: Vec<Selection> = old
                .iter()
                .map(|s| {
                    let shift = shifts
                        .iter()
                        .find(|(r, _)| r.contains(&s.head) || (s.head == r.end - 1))
                        .or_else(|| {
                            shifts.iter().find(|(r, _)| r.start <= s.start() && s.start() < r.end)
                        })
                        .map_or(0, |(_, d)| *d);
                    Selection {
                        anchor: (s.anchor as isize + shift).max(0) as usize,
                        head: (s.head as isize + shift).max(0) as usize,
                        goal: s.goal,
                    }
                })
                .collect();
            let p = out.remove(primary);
            out.push(p);
            out
        });
    }

    /// Shift+Alt+Up / Down: duplicates the selected lines above or below.
    pub fn copy_lines(&mut self, down: bool) {
        let blocks = self.selected_lines();
        let mut changes = Vec::new();
        let mut shifts: Vec<(usize, usize)> = Vec::new();
        for block in &blocks {
            let (first, last) = (block.start, block.end - 1);
            let text = (first..=last).map(|l| self.line_text(l)).collect::<Vec<_>>().join("\n");
            let len = text.chars().count() + 1;
            let at = self.line_end(last);
            changes.push((at..at, format!("\n{text}")));
            shifts.push((self.line_start(first), len));
        }
        let old = self.selections.clone();
        let primary = self.primary_index();
        let total_before = |pos: usize, shifts: &[(usize, usize)]| -> usize {
            shifts.iter().filter(|(start, _)| *start < pos).map(|(_, l)| l).sum::<usize>()
        };
        self.apply(changes, EditKind::Other, move |_, _| {
            let mut out: Vec<Selection> = old
                .iter()
                .map(|s| {
                    // Earlier blocks' copies push everything down.
                    let mine = shifts
                        .iter()
                        .rev()
                        .find(|(start, _)| *start <= s.start())
                        .map_or(0, |(_, l)| *l);
                    let base = total_before(s.start(), &shifts) - mine;
                    let shift = base + if down { mine } else { 0 };
                    Selection { anchor: s.anchor + shift, head: s.head + shift, goal: s.goal }
                })
                .collect();
            let p = out.remove(primary);
            out.push(p);
            out
        });
    }

    /// Ctrl+Shift+K: deletes the selected lines.
    pub fn delete_lines(&mut self) {
        let blocks = self.selected_lines();
        let len = self.len();
        let changes: Vec<(Range<usize>, String)> = blocks
            .iter()
            .map(|b| {
                let start = self.line_start(b.start);
                let end = if b.end < self.line_count() { self.line_start(b.end) } else { len };
                // The last line takes the line break before it instead.
                if end == len && start > 0 && b.end >= self.line_count() {
                    (start - 1..end, String::new())
                } else {
                    (start..end, String::new())
                }
            })
            .collect();
        self.apply(changes, EditKind::Other, |b, ranges| {
            ranges
                .iter()
                .map(|r| {
                    let line = b.char_to_line(r.start.min(b.len()));
                    let at = if r.start > 0 && r.start == b.len() {
                        b.line_start(line)
                    } else {
                        r.start
                    };
                    Selection::caret(at + b.indent_of(b.char_to_line(at)).chars().count())
                })
                .collect()
        });
    }

    /// Ctrl+L: selects the caret's whole line (again: one more line).
    pub fn select_line(&mut self) {
        let len = self.len();
        let sels = self
            .selections
            .iter()
            .map(|s| {
                let start = self.line_start(self.char_to_line(s.start()));
                let next = self.char_to_line(s.end()) + 1;
                let end = if next < self.line_count() { self.line_start(next) } else { len };
                Selection::new(start, end)
            })
            .collect();
        self.set_selections(sels);
    }

    /// Ctrl+D: selects the word under the caret, then adds the next
    /// occurrence of the selected text as another selection.
    pub fn add_next_occurrence(&mut self) -> bool {
        let primary = self.primary();
        if primary.is_empty() {
            let word = movement::word_range(self, primary.head);
            if word.is_empty() {
                return false;
            }
            let mut sels = self.selections.clone();
            let ix = self.primary_index();
            sels[ix] = Selection::new(word.start, word.end);
            let p = sels.remove(ix);
            sels.push(p);
            self.set_selections(sels);
            return true;
        }
        let needle = self.slice(primary.range());
        if needle.is_empty() {
            return false;
        }
        let text = self.text();
        let start_char = self.selections.iter().map(Selection::end).max().unwrap_or(0);
        let start_byte = self.rope.char_to_byte(start_char);
        let found = text[start_byte..]
            .match_indices(&needle)
            .map(|(i, _)| i + start_byte)
            .chain(text[..start_byte].match_indices(&needle).map(|(i, _)| i))
            .map(|b| self.rope.byte_to_char(b))
            .find(|&c| !self.selections.iter().any(|s| s.start() == c));
        match found {
            Some(at) => {
                self.add_selection(Selection::new(at, at + needle.chars().count()));
                true
            }
            None => false,
        }
    }

    /// Ctrl+Alt+Up / Down: a caret on the line above or below each one.
    pub fn add_caret_vertically(&mut self, down: bool) {
        let tab = self.tab_size;
        let mut sels = self.selections.clone();
        let extra: Vec<Selection> = self
            .selections
            .iter()
            .filter_map(|s| {
                let (line, col) = self.line_col(s.head);
                let target = if down { line + 1 } else { line.checked_sub(1)? };
                if target >= self.line_count() {
                    return None;
                }
                let text = self.line_text(line);
                let goal = s.goal.unwrap_or_else(|| crate::layout::display_col(&text, col, tab));
                let target_text = self.line_text(target);
                let col = crate::layout::char_for_display_col(&target_text, goal, tab);
                Some(Selection { anchor: 0, head: 0, goal: Some(goal) }).map(|_| {
                    let at = self.line_start(target) + col;
                    Selection { anchor: at, head: at, goal: Some(goal) }
                })
            })
            .collect();
        let newest = if down { extra.last().copied() } else { extra.first().copied() };
        sels.extend(extra);
        if let Some(n) = newest {
            sels.retain(|s| *s != n);
            sels.push(n);
        }
        self.set_selections(sels);
    }

    /// The text to copy: the selections, or whole lines when nothing is
    /// selected (`true` then).
    pub fn copy_text(&self) -> (String, bool) {
        if self.has_selection() {
            let parts: Vec<String> = self
                .selections
                .iter()
                .filter(|s| !s.is_empty())
                .map(|s| self.slice(s.range()))
                .collect();
            return (parts.join("\n"), false);
        }
        let mut lines = Vec::new();
        let mut last = None;
        for s in &self.selections {
            let line = self.char_to_line(s.head);
            if last != Some(line) {
                lines.push(format!("{}\n", self.line_text(line)));
                last = Some(line);
            }
        }
        (lines.concat(), true)
    }

    /// The primary selection's lines and text, or the caret's whole line.
    /// A selection ending at the start of a line does not count that line.
    pub fn snippet(&self) -> Snippet {
        let s = self.primary();
        if s.is_empty() {
            let line = self.char_to_line(s.head);
            return Snippet {
                first_line: line + 1,
                last_line: line + 1,
                text: self.line_text(line),
            };
        }
        let first = self.char_to_line(s.start());
        let mut last = self.char_to_line(s.end());
        if last > first && self.line_start(last) == s.end() {
            last -= 1;
        }
        Snippet { first_line: first + 1, last_line: last + 1, text: self.slice(s.range()) }
    }

    /// Ctrl+X: cuts the selections, or whole lines when nothing is selected.
    pub fn cut(&mut self) -> (String, bool) {
        let (text, whole) = self.copy_text();
        if whole {
            self.delete_lines();
        } else {
            let changes = self.selections.iter().map(|s| (s.range(), String::new())).collect();
            self.apply(changes, EditKind::Other, |_, ranges| {
                ranges.iter().map(|r| Selection::caret(r.start)).collect()
            });
        }
        (text, whole)
    }

    /// The bracket matching the one at or just before the primary caret,
    /// as (this bracket, its partner).
    pub fn matching_bracket(&self) -> Option<(usize, usize)> {
        let at = self.primary().head;
        let candidates = [Some(at), at.checked_sub(1)];
        for pos in candidates.into_iter().flatten() {
            let Some(c) = self.char_at(pos) else { continue };
            let (open, close, forward) = match c {
                '(' => ('(', ')', true),
                '[' => ('[', ']', true),
                '{' => ('{', '}', true),
                ')' => ('(', ')', false),
                ']' => ('[', ']', false),
                '}' => ('{', '}', false),
                _ => continue,
            };
            // Bounded scan so huge files stay fast.
            const LIMIT: usize = 200_000;
            let mut depth = 0i32;
            if forward {
                for (i, ch) in self.rope.chars_at(pos).enumerate().take(LIMIT) {
                    if ch == open {
                        depth += 1;
                    } else if ch == close {
                        depth -= 1;
                        if depth == 0 {
                            return Some((pos, pos + i));
                        }
                    }
                }
            } else {
                let mut chars = self.rope.chars_at(pos + 1);
                let mut i = pos + 1;
                for _ in 0..LIMIT {
                    let Some(ch) = chars.prev() else { break };
                    i -= 1;
                    if ch == close {
                        depth += 1;
                    } else if ch == open {
                        depth -= 1;
                        if depth == 0 {
                            return Some((pos, i));
                        }
                    }
                }
            }
        }
        None
    }

    /// Replaces each range (from a search) with its text, as one undo step.
    pub fn replace_ranges(&mut self, changes: Vec<(Range<usize>, String)>) {
        if changes.is_empty() {
            return;
        }
        self.break_group = true;
        self.apply(changes, EditKind::Other, |_, ranges| {
            vec![Selection::caret(ranges.last().map_or(0, |r| r.end))]
        });
    }
}

/// Where `pos` ends up after `changes` (original coordinates, sorted or
/// not). A position at an insertion point moves past the insertion.
pub fn map_pos(pos: usize, changes: &[(Range<usize>, String)]) -> usize {
    let mut delta: isize = 0;
    for (range, text) in changes {
        let len = text.chars().count() as isize;
        if range.is_empty() {
            if range.start <= pos {
                delta += len;
            }
        } else if range.end <= pos {
            delta += len - range.len() as isize;
        } else if range.start < pos {
            // Inside a replaced range: the end of the replacement, or its
            // start when the range was deleted.
            delta += (range.start as isize + len) - pos as isize;
        }
    }
    (pos as isize + delta).max(0) as usize
}

/// Merges overlapping deletion ranges.
fn merge_ranges(mut changes: Vec<(Range<usize>, String)>) -> Vec<(Range<usize>, String)> {
    changes.sort_by_key(|(r, _)| r.start);
    let mut out: Vec<(Range<usize>, String)> = Vec::new();
    for (r, t) in changes {
        if let Some((last, _)) = out.last_mut()
            && r.start <= last.end
        {
            last.end = last.end.max(r.end);
            continue;
        }
        out.push((r, t));
    }
    out
}

fn byte_point(rope: &Rope, byte: usize) -> (usize, usize) {
    let line = rope.byte_to_line(byte);
    (line, byte - rope.line_to_byte(line))
}

/// Tabs or spaces, and the indent width, by looking at the file's lines.
pub fn detect_indent(text: &str) -> (bool, usize) {
    let mut tabs = 0;
    let mut spaces = 0;
    let mut widths = [0usize; 9];
    let mut prev = 0usize;
    for line in text.lines().take(2000) {
        if line.trim().is_empty() {
            continue;
        }
        if line.starts_with('\t') {
            tabs += 1;
            continue;
        }
        let n = line.chars().take_while(|c| *c == ' ').count();
        if n > 0 {
            spaces += 1;
        }
        let diff = n.abs_diff(prev);
        if (2..=8).contains(&diff) {
            widths[diff] += 1;
        }
        prev = n;
    }
    if tabs > spaces {
        return (false, 4);
    }
    let width = [2usize, 4, 8, 3].into_iter().max_by_key(|w| (widths[*w], *w == 4)).unwrap_or(4);
    let width = if widths[width] == 0 { 4 } else { width };
    (true, width)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buf(text: &str) -> Buffer {
        // `|` marks the caret(s); `[..]` a selection.
        let mut plain = String::new();
        let mut sels = Vec::new();
        let mut anchor = None;
        for c in text.chars() {
            let at = plain.chars().count();
            match c {
                '|' => sels.push(Selection::caret(at)),
                '«' => anchor = Some(at),
                '»' => sels.push(Selection::new(anchor.take().unwrap(), at)),
                _ => plain.push(c),
            }
        }
        let mut b = Buffer::new(&plain, Lang::Rust);
        b.insert_spaces = true;
        b.tab_size = 4;
        if !sels.is_empty() {
            b.set_selections(sels);
        }
        b
    }

    fn show(b: &Buffer) -> String {
        let text: Vec<char> = b.text().chars().collect();
        let mut out = String::new();
        for (i, c) in text.iter().enumerate().chain(std::iter::once((text.len(), &'\0'))) {
            for s in b.selections() {
                if s.is_empty() && s.head == i {
                    out.push('|');
                } else if !s.is_empty() && s.start() == i {
                    out.push('«');
                }
                if !s.is_empty() && s.end() == i {
                    out.push('»');
                }
            }
            if *c != '\0' {
                out.push(*c);
            }
        }
        out
    }

    #[test]
    fn typing_and_undo_groups() {
        let mut b = buf("|");
        for c in "hello".chars() {
            b.type_char(c);
        }
        assert_eq!(show(&b), "hello|");
        assert!(b.is_dirty());
        b.undo();
        assert_eq!(show(&b), "|");
        assert!(!b.is_dirty());
        b.redo();
        assert_eq!(show(&b), "hello|");
        // Moving the caret breaks the group.
        b.set_caret(0);
        b.type_char('X');
        b.undo();
        assert_eq!(b.text(), "hello");
    }

    #[test]
    fn save_marks_clean_and_starts_a_new_group() {
        let mut b = buf("|");
        b.type_char('a');
        b.mark_saved();
        assert!(!b.is_dirty());
        b.type_char('b');
        assert!(b.is_dirty());
        b.undo();
        assert_eq!(b.text(), "a");
        assert!(!b.is_dirty());
    }

    #[test]
    fn a_text_that_somebody_else_changed() {
        let mut b = buf("one\ntwo\nth|ree\nfour\nfi«ve»\n");
        b.type_char('X');
        assert!(b.is_dirty() && b.can_undo());
        // Lines before, in and after what is seen: the carets stay with theirs.
        let line = |b: &Buffer, n: usize| b.line_start(n)..b.line_start(n + 1);
        let changes = vec![
            (line(&b, 3), String::new()),
            (line(&b, 0), "ONE\nand more\n".to_string()),
            (b.len()..b.len(), "six\n".to_string()),
        ];
        b.follow(changes);
        assert_eq!(show(&b), "ONE\nand more\ntwo\nthX|ree\nfiX|\nsix\n");
        assert!(!b.is_dirty() && !b.can_undo() && !b.can_redo());
        // What is typed next is a step of its own.
        b.set_caret(0);
        b.type_char('Y');
        assert!(b.is_dirty());
        b.undo();
        assert!(b.text().starts_with("ONE\n") && !b.is_dirty());
    }

    #[test]
    fn insert_and_delete_utf8() {
        let mut b = buf("héllo| wörld");
        b.backspace();
        assert_eq!(show(&b), "héll| wörld");
        b.insert("😀");
        assert_eq!(show(&b), "héll😀| wörld");
        b.backspace();
        b.delete_forward();
        assert_eq!(show(&b), "héll|wörld");
        b.delete_word(true);
        assert_eq!(show(&b), "héll|");
        b.delete_word(false);
        assert_eq!(show(&b), "|");
    }

    #[test]
    fn multi_cursor_typing_and_undo() {
        let mut b = buf("a|\nb|\nc|");
        b.type_char('!');
        assert_eq!(show(&b), "a!|\nb!|\nc!|");
        b.backspace();
        assert_eq!(show(&b), "a|\nb|\nc|");
        b.undo();
        assert_eq!(show(&b), "a!|\nb!|\nc!|");
        b.undo();
        assert_eq!(show(&b), "a|\nb|\nc|");
    }

    #[test]
    fn ctrl_d_adds_next_occurrences() {
        let mut b = buf("fo|o bar foo baz foo");
        assert!(b.add_next_occurrence());
        assert_eq!(show(&b), "«foo» bar foo baz foo");
        b.add_next_occurrence();
        b.add_next_occurrence();
        assert_eq!(b.selections().len(), 3);
        b.insert("x");
        assert_eq!(b.text(), "x bar x baz x");
        // Wraps around and stops when everything is selected.
        let mut b = buf("ab ab «ab»");
        b.add_next_occurrence();
        b.add_next_occurrence();
        assert_eq!(b.selections().len(), 3);
        assert!(!b.add_next_occurrence());
    }

    #[test]
    fn auto_pairs_and_skip_over() {
        let mut b = buf("|");
        b.type_char('(');
        assert_eq!(show(&b), "(|)");
        b.type_char('x');
        b.type_char(')');
        assert_eq!(show(&b), "(x)|");
        let mut b = buf("«word»");
        b.type_char('"');
        assert_eq!(show(&b), "\"«word»\"");
        // No pair before a word, or for an apostrophe.
        let mut b = buf("|abc");
        b.type_char('(');
        assert_eq!(show(&b), "(|abc");
        let mut b = buf("don|");
        b.type_char('\'');
        assert_eq!(show(&b), "don'|");
        // Backspace in an empty pair removes both.
        let mut b = buf("[|]");
        b.backspace();
        assert_eq!(show(&b), "|");
    }

    #[test]
    fn enter_keeps_and_adds_indent() {
        let mut b = buf("    let x = 1;|");
        b.newline();
        assert_eq!(show(&b), "    let x = 1;\n    |");
        let mut b = buf("fn main() {|}");
        b.newline();
        assert_eq!(show(&b), "fn main() {\n    |\n}");
        let mut b = buf("  call(|");
        b.newline();
        assert_eq!(show(&b), "  call(\n      |");
        let mut b = Buffer::new("if x:", Lang::Python);
        b.set_caret(5);
        b.newline();
        assert_eq!(b.text(), "if x:\n    ");
        // A colon does not indent Rust.
        let mut b = buf("label:|");
        b.newline();
        assert_eq!(show(&b), "label:\n|");
    }

    #[test]
    fn tab_and_shift_tab() {
        let mut b = buf("ab|");
        b.indent();
        assert_eq!(show(&b), "ab  |");
        let mut b = buf("«a\nb»\n\nc");
        b.indent();
        assert_eq!(b.text(), "    a\n    b\n\nc");
        b.outdent();
        assert_eq!(b.text(), "a\nb\n\nc");
        let mut b = buf("\t\tx|");
        b.outdent();
        assert_eq!(b.text(), "\tx");
        // Backspace in leading spaces removes a whole step.
        let mut b = buf("        |x");
        b.backspace();
        assert_eq!(show(&b), "    |x");
    }

    #[test]
    fn comments_toggle() {
        let mut b = buf("«    a\n    b»");
        b.toggle_comment();
        assert_eq!(b.text(), "    // a\n    // b");
        b.toggle_comment();
        assert_eq!(b.text(), "    a\n    b");
        let mut b = Buffer::new("x = 1", Lang::Python);
        b.toggle_comment();
        assert_eq!(b.text(), "# x = 1");
        let mut b = Buffer::new("<p>hi</p>", Lang::Html);
        b.toggle_comment();
        assert_eq!(b.text(), "<!-- <p>hi</p> -->");
        b.toggle_comment();
        assert_eq!(b.text(), "<p>hi</p>");
    }

    #[test]
    fn move_and_copy_lines() {
        let mut b = buf("one\ntw|o\nthree");
        b.move_lines(false);
        assert_eq!(show(&b), "tw|o\none\nthree");
        b.move_lines(false);
        assert_eq!(b.text(), "two\none\nthree");
        b.move_lines(true);
        b.move_lines(true);
        assert_eq!(show(&b), "one\nthree\ntw|o");
        b.move_lines(true);
        assert_eq!(b.text(), "one\nthree\ntwo");
        let mut b = buf("a|\nb");
        b.copy_lines(true);
        assert_eq!(show(&b), "a\na|\nb");
        let mut b = buf("a|\nb");
        b.copy_lines(false);
        assert_eq!(show(&b), "a|\na\nb");
    }

    #[test]
    fn line_copy_cut_and_paste() {
        let mut b = buf("one\ntw|o\nthree");
        let (text, whole) = b.copy_text();
        assert_eq!((text.as_str(), whole), ("two\n", true));
        let (text, whole) = b.cut();
        assert!(whole);
        assert_eq!(b.text(), "one\nthree");
        b.set_caret(1);
        b.paste(&text, whole);
        assert_eq!(show(&b), "two\no|ne\nthree");
        // One line per caret.
        let mut b = buf("a|\nb|");
        b.paste("1\n2", false);
        assert_eq!(b.text(), "a1\nb2");
    }

    #[test]
    fn brackets_match() {
        let b = buf("fn x() {| let y = (1); }");
        let (a, partner) = b.matching_bracket().unwrap();
        assert_eq!((a, partner), (7, 22));
        let b = buf("(a[b]c)|");
        assert_eq!(b.matching_bracket(), Some((6, 0)));
    }

    #[test]
    fn reload_keeps_carets_and_is_clean() {
        let mut b = buf("abc\nde|f");
        b.reload("abc\ndefg\nh");
        assert!(!b.is_dirty());
        assert_eq!(b.primary().head, 6);
        b.undo();
        assert_eq!(b.text(), "abc\ndef");
    }

    #[test]
    fn syntax_edits_are_in_bytes() {
        let mut b = buf("é|");
        b.take_syntax_edits();
        b.insert("ab");
        let edits = b.take_syntax_edits();
        assert_eq!(edits[0].start_byte, 2);
        assert_eq!(edits[0].new_end_byte, 4);
        assert_eq!(edits[0].new_end_point, (0, 4));
    }

    #[test]
    fn indent_detection() {
        assert_eq!(detect_indent("a\n  b\n    c\n  d\n"), (true, 2));
        assert_eq!(detect_indent("a\n\tb\n\t\tc\n"), (false, 4));
        assert_eq!(detect_indent("fn x() {\n    y\n}\n"), (true, 4));
        assert_eq!(detect_indent(""), (true, 4));
    }

    #[test]
    fn delete_lines_and_open_line() {
        let mut b = buf("a\nb|\nc");
        b.delete_lines();
        assert_eq!(b.text(), "a\nc");
        let mut b = buf("a\nb|");
        b.delete_lines();
        assert_eq!(b.text(), "a");
        let mut b = buf("  a|b");
        b.open_line(false);
        assert_eq!(show(&b), "  ab\n  |");
        let mut b = buf("  a|b");
        b.open_line(true);
        assert_eq!(show(&b), "  |\n  ab");
    }

    #[test]
    fn backspace_and_delete_after_typing() {
        // The user's report: typed text must delete again.
        let mut b = buf("fn main() {}|");
        for c in " abc".chars() {
            b.type_char(c);
        }
        assert_eq!(show(&b), "fn main() {} abc|");
        b.backspace();
        b.backspace();
        assert_eq!(show(&b), "fn main() {} a|");
        b.set_caret(3);
        b.delete_forward();
        assert_eq!(show(&b), "fn |ain() {} a");
        // Ctrl+Backspace / Ctrl+Delete take a word.
        b.delete_word(true);
        assert_eq!(show(&b), "fn |() {} a");
        b.delete_word(false);
        assert_eq!(show(&b), "|() {} a");
        // At the ends nothing happens (and nothing is recorded).
        b.backspace();
        assert_eq!(show(&b), "|() {} a");
        let mut end = buf("ab|");
        end.delete_forward();
        assert_eq!(show(&end), "ab|");
    }

    #[test]
    fn selections_delete_with_any_key() {
        for key in 0..4 {
            let mut b = buf("one «two» three");
            match key {
                0 => b.backspace(),
                1 => b.delete_forward(),
                2 => b.delete_word(false),
                _ => b.delete_word(true),
            }
            assert_eq!(show(&b), "one | three", "key {key}");
        }
        // Several selections at once, and Cut.
        let mut b = buf("«a»b«c»d");
        b.backspace();
        assert_eq!(show(&b), "|b|d");
        let mut b = buf("x «yz» w");
        let (text, whole) = b.cut();
        assert_eq!((text.as_str(), whole), ("yz", false));
        assert_eq!(show(&b), "x | w");
        b.undo();
        assert_eq!(b.text(), "x yz w");
    }

    #[test]
    fn deletes_group_into_one_undo_step() {
        let mut b = buf("hello|");
        for _ in 0..3 {
            b.backspace();
        }
        assert_eq!(b.text(), "he");
        b.undo();
        assert_eq!(show(&b), "hello|");
        b.redo();
        assert_eq!(b.text(), "he");
        // Typing after deleting is a new step.
        b.type_char('y');
        b.undo();
        assert_eq!(b.text(), "he");
        assert!(b.can_redo());
    }

    #[test]
    fn snippets_are_the_selection_or_the_line() {
        let b = buf("a\nb|c\nd");
        assert_eq!(b.snippet(), Snippet { first_line: 2, last_line: 2, text: "bc".into() });
        let b = buf("a\n«bc\nd»e");
        assert_eq!(b.snippet(), Snippet { first_line: 2, last_line: 3, text: "bc\nd".into() });
        // Whole lines selected (ending at the next line's start).
        let b = buf("a\n«bc\n»d");
        assert_eq!(b.snippet(), Snippet { first_line: 2, last_line: 2, text: "bc\n".into() });
    }

    #[test]
    fn carets_above_and_below() {
        let mut b = buf("abc\nab|c\nabc");
        b.add_caret_vertically(true);
        b.add_caret_vertically(false);
        assert_eq!(show(&b), "ab|c\nab|c\nab|c");
    }
}
