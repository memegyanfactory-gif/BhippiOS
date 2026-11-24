//! Cursor movement over plain text. Offsets are UTF-8 byte indices and every
//! function returns a char boundary, whatever offset it is given.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation as _;

/// Rounds `offset` down to a char boundary within `text`.
pub fn clamp(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

pub fn prev_grapheme(text: &str, offset: usize) -> usize {
    let offset = clamp(text, offset);
    text[..offset].grapheme_indices(true).next_back().map_or(0, |(ix, _)| ix)
}

pub fn next_grapheme(text: &str, offset: usize) -> usize {
    let offset = clamp(text, offset);
    text[offset..].graphemes(true).next().map_or(text.len(), |g| offset + g.len())
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum CharClass {
    Space,
    Word,
    Punct,
}

fn class(c: char) -> CharClass {
    if c.is_whitespace() {
        CharClass::Space
    } else if c.is_alphanumeric() || c == '_' {
        CharClass::Word
    } else {
        CharClass::Punct
    }
}

/// Start of the word before `offset`, skipping whitespace first.
pub fn prev_word(text: &str, offset: usize) -> usize {
    let offset = clamp(text, offset);
    let mut chars = text[..offset].char_indices().rev().peekable();
    let mut pos = offset;
    while let Some(&(ix, c)) = chars.peek() {
        if class(c) != CharClass::Space {
            break;
        }
        pos = ix;
        chars.next();
    }
    if let Some(&(_, first)) = chars.peek() {
        let kind = class(first);
        while let Some(&(ix, c)) = chars.peek() {
            if class(c) != kind {
                break;
            }
            pos = ix;
            chars.next();
        }
    }
    pos
}

/// End of the word after `offset`, skipping whitespace first.
pub fn next_word(text: &str, offset: usize) -> usize {
    let offset = clamp(text, offset);
    let mut chars = text[offset..].char_indices().peekable();
    let mut pos = offset;
    while let Some(&(ix, c)) = chars.peek() {
        if class(c) != CharClass::Space {
            break;
        }
        pos = offset + ix + c.len_utf8();
        chars.next();
    }
    if let Some(&(_, first)) = chars.peek() {
        let kind = class(first);
        while let Some(&(ix, c)) = chars.peek() {
            if class(c) != kind {
                break;
            }
            pos = offset + ix + c.len_utf8();
            chars.next();
        }
    }
    pos
}

/// The run of same-class characters around `offset` (for double-click).
pub fn word_range(text: &str, offset: usize) -> Range<usize> {
    let offset = clamp(text, offset);
    let Some(c) = text[offset..].chars().next().or_else(|| text[..offset].chars().next_back())
    else {
        return offset..offset;
    };
    let kind = class(c);
    let start = text[..offset]
        .char_indices()
        .rev()
        .take_while(|(_, c)| class(*c) == kind)
        .last()
        .map_or(offset, |(ix, _)| ix);
    let end = text[offset..]
        .char_indices()
        .take_while(|(_, c)| class(*c) == kind)
        .last()
        .map_or(offset, |(ix, c)| offset + ix + c.len_utf8());
    start..end
}

/// Start of the logical line containing `offset`.
pub fn line_start(text: &str, offset: usize) -> usize {
    let offset = clamp(text, offset);
    text[..offset].rfind('\n').map_or(0, |ix| ix + 1)
}

/// End of the logical line containing `offset` (before its newline).
pub fn line_end(text: &str, offset: usize) -> usize {
    let offset = clamp(text, offset);
    text[offset..].find('\n').map_or(text.len(), |ix| offset + ix)
}

pub fn offset_to_utf16(text: &str, offset: usize) -> usize {
    text[..clamp(text, offset)].encode_utf16().count()
}

pub fn offset_from_utf16(text: &str, offset_utf16: usize) -> usize {
    let mut utf16 = 0;
    for (ix, c) in text.char_indices() {
        if utf16 >= offset_utf16 {
            return ix;
        }
        utf16 += c.len_utf16();
    }
    text.len()
}

/// Line endings as typed or pasted on Windows become `\n`.
pub fn normalize_newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graphemes_step_over_clusters() {
        let text = "a👍🏽b";
        assert_eq!(next_grapheme(text, 0), 1);
        assert_eq!(next_grapheme(text, 1), 1 + "👍🏽".len());
        assert_eq!(prev_grapheme(text, text.len() - 1), 1);
        assert_eq!(prev_grapheme(text, 0), 0);
        assert_eq!(next_grapheme(text, text.len()), text.len());
        // Mid-char offsets are clamped rather than panicking.
        assert_eq!(next_grapheme(text, 2), 1 + "👍🏽".len());
        assert_eq!(prev_grapheme(text, 99), 1 + "👍🏽".len());
    }

    #[test]
    fn word_motion() {
        let text = "let foo_bar = baz(1);";
        assert_eq!(next_word(text, 0), 3);
        assert_eq!(next_word(text, 3), 11);
        assert_eq!(next_word(text, 11), 13);
        assert_eq!(prev_word(text, 11), 4);
        assert_eq!(prev_word(text, 4), 0);
        assert_eq!(prev_word(text, text.len()), text.len() - 2);
        assert_eq!(prev_word(text, 0), 0);
        assert_eq!(next_word(text, text.len()), text.len());
        assert_eq!(next_word("  héllo wörld", 0), "  héllo".len());
    }

    #[test]
    fn word_range_for_double_click() {
        let text = "one two, three";
        assert_eq!(word_range(text, 5), 4..7);
        assert_eq!(word_range(text, 4), 4..7);
        assert_eq!(word_range(text, 7), 7..8);
        assert_eq!(word_range(text, text.len()), 9..14);
        assert_eq!(word_range("", 0), 0..0);
    }

    #[test]
    fn lines() {
        let text = "ab\ncde\n\nf";
        assert_eq!(line_start(text, 0), 0);
        assert_eq!(line_start(text, 4), 3);
        assert_eq!(line_end(text, 4), 6);
        assert_eq!(line_start(text, 7), 7);
        assert_eq!(line_end(text, 7), 7);
        assert_eq!(line_end(text, 8), text.len());
        assert_eq!(line_start(text, text.len()), 8);
    }

    #[test]
    fn utf16_round_trip() {
        let text = "a😀é\nb";
        for (ix, _) in text.char_indices().chain([(text.len(), ' ')]) {
            assert_eq!(offset_from_utf16(text, offset_to_utf16(text, ix)), ix);
        }
        assert_eq!(offset_to_utf16(text, 1 + 4), 3);
        assert_eq!(offset_from_utf16(text, 999), text.len());
    }

    #[test]
    fn newlines_are_normalized() {
        assert_eq!(normalize_newlines("a\r\nb\rc\n"), "a\nb\nc\n");
    }
}
