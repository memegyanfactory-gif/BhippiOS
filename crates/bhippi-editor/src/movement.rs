//! Caret moves over the buffer: graphemes, words (VS Code's rules), smart
//! Home, and the word under a position.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use crate::buffer::Buffer;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    Space,
    Word,
    Punct,
    Newline,
}

fn class(c: char) -> Class {
    if c == '\n' {
        Class::Newline
    } else if c.is_whitespace() {
        Class::Space
    } else if c.is_alphanumeric() || c == '_' {
        Class::Word
    } else {
        Class::Punct
    }
}

/// The start of the grapheme before `at`.
pub fn prev_grapheme(b: &Buffer, at: usize) -> usize {
    if at == 0 {
        return 0;
    }
    let (line, col) = b.line_col(at);
    if col == 0 {
        return at - 1;
    }
    let text = b.line_text(line);
    let byte = char_to_byte(&text, col);
    let prev = text[..byte].grapheme_indices(true).next_back().map_or(0, |(i, _)| i);
    b.line_start(line) + text[..prev].chars().count()
}

/// The end of the grapheme at `at`.
pub fn next_grapheme(b: &Buffer, at: usize) -> usize {
    if at >= b.len() {
        return b.len();
    }
    let (line, col) = b.line_col(at);
    let len = b.line_len(line);
    if col >= len {
        return at + 1;
    }
    let text = b.line_text(line);
    let byte = char_to_byte(&text, col);
    let next = text[byte..].graphemes(true).next().map_or(0, str::len);
    b.line_start(line) + text[..byte + next].chars().count()
}

/// Ctrl+Left: to the start of the previous word (or run of punctuation).
pub fn prev_word_start(b: &Buffer, at: usize) -> usize {
    let mut i = at;
    // A line break counts as one stop.
    if i > 0 && b.char_at(i - 1) == Some('\n') {
        return i - 1;
    }
    while i > 0 && b.char_at(i - 1).map(class) == Some(Class::Space) {
        i -= 1;
    }
    if i > 0 {
        let c = b.char_at(i - 1).map(class);
        if c == Some(Class::Newline) {
            return i;
        }
        while i > 0 && b.char_at(i - 1).map(class) == c {
            i -= 1;
        }
    }
    i
}

/// Ctrl+Right: to the end of the next word (or run of punctuation).
pub fn next_word_end(b: &Buffer, at: usize) -> usize {
    let len = b.len();
    let mut i = at;
    if i < len && b.char_at(i) == Some('\n') {
        return i + 1;
    }
    while i < len && b.char_at(i).map(class) == Some(Class::Space) {
        i += 1;
    }
    if i < len {
        let c = b.char_at(i).map(class);
        if c == Some(Class::Newline) {
            return i;
        }
        while i < len && b.char_at(i).map(class) == c {
            i += 1;
        }
    }
    i
}

/// The word (or punctuation run, or whitespace run) at `at`, for
/// double-click and Ctrl+D. Prefers a word on either side of the caret.
pub fn word_range(b: &Buffer, at: usize) -> Range<usize> {
    let (line, col) = b.line_col(at);
    let text: Vec<char> = b.line_text(line).chars().collect();
    let start_of_line = b.line_start(line);
    if text.is_empty() {
        return at..at;
    }
    let pick = if col < text.len() && class(text[col]) == Class::Word {
        col
    } else if col > 0 && class(text[col - 1]) == Class::Word {
        col - 1
    } else if col < text.len() {
        col
    } else {
        col - 1
    };
    let c = class(text[pick]);
    let mut s = pick;
    while s > 0 && class(text[s - 1]) == c {
        s -= 1;
    }
    let mut e = pick + 1;
    while e < text.len() && class(text[e]) == c {
        e += 1;
    }
    start_of_line + s..start_of_line + e
}

/// Smart Home: to the first non-blank character, or to column 0 when
/// already there.
pub fn smart_home(b: &Buffer, at: usize) -> usize {
    let (line, col) = b.line_col(at);
    let indent = b.indent_of(line).chars().count();
    let start = b.line_start(line);
    if col == indent { start } else { start + indent }
}

fn char_to_byte(text: &str, col: usize) -> usize {
    text.char_indices().nth(col).map_or(text.len(), |(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::Lang;

    #[test]
    fn word_moves() {
        let b = Buffer::new("let foo_bar = x.y();\n  next", Lang::Rust);
        assert_eq!(next_word_end(&b, 0), 3);
        assert_eq!(next_word_end(&b, 3), 11);
        assert_eq!(next_word_end(&b, 11), 13);
        assert_eq!(prev_word_start(&b, 11), 4);
        assert_eq!(prev_word_start(&b, 4), 0);
        // Line breaks are a stop of their own.
        assert_eq!(next_word_end(&b, 20), 21);
        assert_eq!(prev_word_start(&b, 21), 20);
        assert_eq!(prev_word_start(&b, 23), 21);
    }

    #[test]
    fn graphemes() {
        let b = Buffer::new("e\u{301}x\nab", Lang::PlainText);
        assert_eq!(next_grapheme(&b, 0), 2);
        assert_eq!(prev_grapheme(&b, 2), 0);
        assert_eq!(next_grapheme(&b, 3), 4);
        assert_eq!(prev_grapheme(&b, 4), 3);
    }

    #[test]
    fn words_under_caret() {
        let b = Buffer::new("foo.bar  baz", Lang::PlainText);
        assert_eq!(word_range(&b, 1), 0..3);
        assert_eq!(word_range(&b, 3), 0..3);
        assert_eq!(word_range(&b, 4), 4..7);
        assert_eq!(word_range(&b, 8), 7..9);
        assert_eq!(word_range(&b, 12), 9..12);
    }

    #[test]
    fn smart_home_toggles() {
        let b = Buffer::new("    code", Lang::PlainText);
        assert_eq!(smart_home(&b, 6), 4);
        assert_eq!(smart_home(&b, 4), 0);
        assert_eq!(smart_home(&b, 0), 4);
        assert_eq!(smart_home(&b, 2), 4);
    }
}
