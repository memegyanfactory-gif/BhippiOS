//! A small syntax highlighter for the diff and file viewers: keywords,
//! strings, comments, numbers and a few language-specific marks for Rust,
//! TypeScript/JavaScript, Python, JSON, TOML and Markdown. Line by line, with
//! the state that crosses lines (block comments, triple-quoted strings,
//! fenced code) carried in [`LineState`]. Pure: no GPUI besides colours.

use std::ops::Range;

use gpui::{FontStyle, HighlightStyle, Rgba, rgb};

use crate::theme::Theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Rust,
    Script,
    Python,
    Json,
    Toml,
    Markdown,
}

impl Language {
    /// The language of a file, from its extension.
    pub fn from_path(path: &str) -> Option<Self> {
        let ext = path.rsplit_once('.').map(|(_, ext)| ext.to_ascii_lowercase())?;
        Some(match ext.as_str() {
            "rs" => Self::Rust,
            "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "mts" | "cts" => Self::Script,
            "py" | "pyi" => Self::Python,
            "json" | "jsonc" => Self::Json,
            "toml" => Self::Toml,
            "md" | "markdown" => Self::Markdown,
            _ => return None,
        })
    }

    fn keywords(self) -> &'static [&'static str] {
        match self {
            Self::Rust => &[
                "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else",
                "enum", "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match",
                "mod", "move", "mut", "pub", "ref", "return", "self", "Self", "static", "struct",
                "super", "trait", "true", "type", "unsafe", "use", "where", "while",
            ],
            Self::Script => &[
                "as",
                "async",
                "await",
                "break",
                "case",
                "catch",
                "class",
                "const",
                "continue",
                "default",
                "delete",
                "do",
                "else",
                "enum",
                "export",
                "extends",
                "false",
                "finally",
                "for",
                "from",
                "function",
                "if",
                "implements",
                "import",
                "in",
                "instanceof",
                "interface",
                "let",
                "new",
                "null",
                "of",
                "private",
                "protected",
                "public",
                "readonly",
                "return",
                "static",
                "super",
                "switch",
                "this",
                "throw",
                "true",
                "try",
                "type",
                "typeof",
                "undefined",
                "var",
                "void",
                "while",
                "yield",
            ],
            Self::Python => &[
                "and", "as", "assert", "async", "await", "break", "class", "continue", "def",
                "del", "elif", "else", "except", "False", "finally", "for", "from", "global", "if",
                "import", "in", "is", "lambda", "None", "nonlocal", "not", "or", "pass", "raise",
                "return", "self", "True", "try", "while", "with", "yield",
            ],
            Self::Json | Self::Toml => &["true", "false", "null"],
            Self::Markdown => &[],
        }
    }

    fn line_comment(self) -> Option<&'static str> {
        match self {
            Self::Rust | Self::Script => Some("//"),
            Self::Python | Self::Toml => Some("#"),
            Self::Json | Self::Markdown => None,
        }
    }
}

/// What a highlighted piece of text is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Token {
    Keyword,
    String,
    Comment,
    Number,
    /// Types, JSON and TOML keys, Markdown headings.
    Name,
    /// Attributes and decorators, Markdown code.
    Meta,
}

/// State carried from one line to the next.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LineState {
    #[default]
    Normal,
    /// Inside `/* … */`.
    BlockComment,
    /// Inside a Python `"""` or `'''` string.
    TripleString(char),
    /// Inside a Markdown fenced code block.
    Fence,
}

/// The highlighted ranges of one line (byte ranges, in order, not overlapping).
pub fn highlight_line(
    line: &str,
    lang: Language,
    state: &mut LineState,
) -> Vec<(Range<usize>, Token)> {
    if lang == Language::Markdown {
        return markdown_line(line, state);
    }
    let bytes = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    // Continue a construct from the previous line.
    match *state {
        LineState::BlockComment => match line.find("*/") {
            Some(end) => {
                out.push((0..end + 2, Token::Comment));
                i = end + 2;
                *state = LineState::Normal;
            }
            None => return vec![(0..line.len(), Token::Comment)],
        },
        LineState::TripleString(q) => {
            let close = [q as u8; 3];
            match find_bytes(bytes, &close, 0) {
                Some(end) => {
                    out.push((0..end + 3, Token::String));
                    i = end + 3;
                    *state = LineState::Normal;
                }
                None => return vec![(0..line.len(), Token::String)],
            }
        }
        LineState::Normal | LineState::Fence => {}
    }
    // TOML section headers: the whole `[table]` line.
    if lang == Language::Toml && line.trim_start().starts_with('[') {
        let start = line.len() - line.trim_start().len();
        let end = line.rfind(']').map_or(line.len(), |e| e + 1);
        out.push((start..end, Token::Name));
        i = end;
    }
    while i < bytes.len() {
        let rest = &line[i..];
        let c = bytes[i];
        if let Some(marker) = lang.line_comment()
            && rest.starts_with(marker)
        {
            out.push((i..line.len(), Token::Comment));
            break;
        }
        if matches!(lang, Language::Rust | Language::Script) && rest.starts_with("/*") {
            match line[i + 2..].find("*/") {
                Some(end) => {
                    let end = i + 2 + end + 2;
                    out.push((i..end, Token::Comment));
                    i = end;
                    continue;
                }
                None => {
                    out.push((i..line.len(), Token::Comment));
                    *state = LineState::BlockComment;
                    break;
                }
            }
        }
        if lang == Language::Python && (rest.starts_with("\"\"\"") || rest.starts_with("'''")) {
            let q = c;
            match find_bytes(bytes, &[q; 3], i + 3) {
                Some(end) => {
                    out.push((i..end + 3, Token::String));
                    i = end + 3;
                    continue;
                }
                None => {
                    out.push((i..line.len(), Token::String));
                    *state = LineState::TripleString(q as char);
                    break;
                }
            }
        }
        let quotes: &[u8] = match lang {
            Language::Rust | Language::Json => b"\"",
            Language::Script => b"\"'`",
            Language::Python | Language::Toml => b"\"'",
            Language::Markdown => b"",
        };
        // A Rust lifetime or char literal: 'a' is a string, 'a alone is not.
        let rust_char = lang == Language::Rust && c == b'\'';
        if quotes.contains(&c) || rust_char {
            let end = string_end(bytes, i);
            if rust_char && ((end - i > 4 && bytes[i + 1] != b'\\') || end > bytes.len()) {
                i += 1;
                continue;
            }
            let end = end.min(bytes.len());
            // A JSON string followed by `:` is a key.
            let is_key = lang == Language::Json && line[end..].trim_start().starts_with(':');
            out.push((i..end, if is_key { Token::Name } else { Token::String }));
            i = end;
            continue;
        }
        if c.is_ascii_digit() && (i == 0 || !is_word(bytes[i - 1])) {
            let end = i + rest
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || *b == b'.' || *b == b'_')
                .count();
            out.push((i..end, Token::Number));
            i = end;
            continue;
        }
        if (c == b'#' && lang == Language::Rust && rest.starts_with("#["))
            || (c == b'@' && matches!(lang, Language::Python | Language::Script))
        {
            let end = if c == b'#' {
                rest.find(']').map_or(line.len(), |e| i + e + 1)
            } else {
                i + 1 + rest[1..].bytes().take_while(|b| is_word(*b) || *b == b'.').count()
            };
            out.push((i..end, Token::Meta));
            i = end;
            continue;
        }
        if is_word(c) && (i == 0 || !is_word(bytes[i - 1])) {
            let len = rest.bytes().take_while(|b| is_word(*b)).count();
            let word = &rest[..len];
            let end = i + len;
            // TOML keys, and capitalised names (types) in Rust and scripts.
            let toml_key = lang == Language::Toml
                && line[..i].trim().is_empty()
                && line[end..].trim_start().starts_with('=');
            let type_name = matches!(lang, Language::Rust | Language::Script)
                && word.starts_with(|ch: char| ch.is_ascii_uppercase());
            if lang.keywords().contains(&word) {
                out.push((i..end, Token::Keyword));
            } else if toml_key || type_name {
                out.push((i..end, Token::Name));
            }
            i = end;
            continue;
        }
        i += line[i..].chars().next().map_or(1, char::len_utf8);
    }
    out
}

fn markdown_line(line: &str, state: &mut LineState) -> Vec<(Range<usize>, Token)> {
    let trimmed = line.trim_start();
    if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
        *state = if *state == LineState::Fence { LineState::Normal } else { LineState::Fence };
        return vec![(0..line.len(), Token::Meta)];
    }
    if *state == LineState::Fence {
        return vec![(0..line.len(), Token::String)];
    }
    if trimmed.starts_with('#') {
        return vec![(0..line.len(), Token::Name)];
    }
    let mut out = Vec::new();
    let mut search = 0;
    while let Some(start) = line[search..].find('`').map(|s| s + search) {
        let Some(end) = line[start + 1..].find('`').map(|e| start + 1 + e + 1) else { break };
        out.push((start..end, Token::Meta));
        search = end;
    }
    if let Some(marker) = ["- ", "* ", "> "].iter().find(|m| trimmed.starts_with(**m)) {
        let start = line.len() - trimmed.len();
        out.insert(0, (start..start + marker.len() - 1, Token::Keyword));
    }
    out
}

/// End (exclusive) of the string starting at `start`, past the closing
/// quote; `bytes.len() + 1` when it does not close on this line.
fn string_end(bytes: &[u8], start: usize) -> usize {
    let quote = bytes[start];
    let mut i = start + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b if b == quote => return i + 1,
            _ => i += 1,
        }
    }
    bytes.len() + 1
}

fn find_bytes(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    haystack.get(from..)?.windows(needle.len()).position(|w| w == needle).map(|p| p + from)
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Colours for each token on the given theme (GitHub's palettes, which keep
/// 4.5:1 on the code backgrounds).
pub fn style(token: Token, theme: &Theme) -> HighlightStyle {
    let dark = theme.bg.r < 0.5;
    let color: Rgba = match (token, dark) {
        (Token::Keyword, true) => rgb(0xff7b72),
        (Token::Keyword, false) => rgb(0xcf222e),
        (Token::String, true) => rgb(0xa5d6ff),
        (Token::String, false) => rgb(0x0a3069),
        (Token::Comment, true) => rgb(0x8b949e),
        (Token::Comment, false) => rgb(0x57606a),
        (Token::Number, true) => rgb(0x79c0ff),
        (Token::Number, false) => rgb(0x0550ae),
        (Token::Name, true) => rgb(0xd2a8ff),
        (Token::Name, false) => rgb(0x8250df),
        (Token::Meta, true) => rgb(0xffa657),
        (Token::Meta, false) => rgb(0x953800),
    };
    HighlightStyle {
        color: Some(color.into()),
        font_style: (token == Token::Comment).then_some(FontStyle::Italic),
        ..HighlightStyle::default()
    }
}

/// The highlights of `line` ready for `StyledText::with_highlights`.
pub fn highlights(
    line: &str,
    lang: Option<Language>,
    state: &mut LineState,
    theme: &Theme,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let Some(lang) = lang else { return Vec::new() };
    highlight_line(line, lang, state)
        .into_iter()
        .map(|(range, token)| (range, style(token, theme)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(line: &str, lang: Language) -> Vec<(&str, Token)> {
        let mut state = LineState::Normal;
        highlight_line(line, lang, &mut state)
            .into_iter()
            .map(|(range, token)| (&line[range], token))
            .collect()
    }

    #[test]
    fn languages_come_from_extensions() {
        assert_eq!(Language::from_path("src/main.rs"), Some(Language::Rust));
        assert_eq!(Language::from_path("App.TSX"), Some(Language::Script));
        assert_eq!(Language::from_path("a/b.py"), Some(Language::Python));
        assert_eq!(Language::from_path("Cargo.toml"), Some(Language::Toml));
        assert_eq!(Language::from_path("README.md"), Some(Language::Markdown));
        assert_eq!(Language::from_path("data.json"), Some(Language::Json));
        assert_eq!(Language::from_path("notes.txt"), None);
        assert_eq!(Language::from_path("Makefile"), None);
    }

    #[test]
    fn rust_keywords_strings_comments_and_numbers() {
        assert_eq!(
            tokens(r#"pub fn main() { let s = "a \"b\""; // done"#, Language::Rust),
            [
                ("pub", Token::Keyword),
                ("fn", Token::Keyword),
                ("let", Token::Keyword),
                (r#""a \"b\"""#, Token::String),
                ("// done", Token::Comment),
            ]
        );
        assert_eq!(
            tokens("#[derive(Debug)] struct Point(u32, 42);", Language::Rust),
            [
                ("#[derive(Debug)]", Token::Meta),
                ("struct", Token::Keyword),
                ("Point", Token::Name),
                ("42", Token::Number),
            ]
        );
        // A lifetime is not a string; a char literal is.
        let lifetimes = tokens("fn f<'a>(c: char) { 'x' }", Language::Rust);
        assert_eq!(lifetimes, [("fn", Token::Keyword), ("'x'", Token::String)]);
        // Identifiers with digits are not numbers.
        assert!(tokens("let x2 = v8;", Language::Rust).iter().all(|(_, t)| *t != Token::Number));
    }

    #[test]
    fn block_comments_and_triple_strings_cross_lines() {
        let mut state = LineState::Normal;
        let first = highlight_line("let a = 1; /* start", Language::Rust, &mut state);
        assert_eq!(state, LineState::BlockComment);
        assert_eq!(first.last().map(|(_, t)| *t), Some(Token::Comment));
        let middle = highlight_line("still comment", Language::Rust, &mut state);
        assert_eq!(middle, [(0..13, Token::Comment)]);
        let end = highlight_line("end */ let b", Language::Rust, &mut state);
        assert_eq!(state, LineState::Normal);
        assert_eq!(end, [(0..6, Token::Comment), (7..10, Token::Keyword)]);

        let mut state = LineState::Normal;
        highlight_line("doc = \"\"\"Hello", Language::Python, &mut state);
        assert_eq!(state, LineState::TripleString('"'));
        let close = highlight_line("world\"\"\" if x:", Language::Python, &mut state);
        assert_eq!(close[0], (0..8, Token::String));
        assert_eq!(close[1].1, Token::Keyword);
    }

    #[test]
    fn json_keys_toml_tables_and_markdown() {
        assert_eq!(
            tokens(r#"  "name": "bhippi", "n": 3, "ok": true"#, Language::Json),
            [
                (r#""name""#, Token::Name),
                (r#""bhippi""#, Token::String),
                (r#""n""#, Token::Name),
                ("3", Token::Number),
                (r#""ok""#, Token::Name),
                ("true", Token::Keyword),
            ]
        );
        assert_eq!(
            tokens("[workspace.dependencies]", Language::Toml),
            [("[workspace.dependencies]", Token::Name)]
        );
        assert_eq!(
            tokens(r#"gpui = "0.2.2" # pinned"#, Language::Toml),
            [("gpui", Token::Name), (r#""0.2.2""#, Token::String), ("# pinned", Token::Comment)]
        );
        let mut state = LineState::Normal;
        assert_eq!(
            highlight_line("## Title", Language::Markdown, &mut state),
            [(0..8, Token::Name)]
        );
        assert_eq!(
            tokens("- use `cargo` now", Language::Markdown),
            [("-", Token::Keyword), ("`cargo`", Token::Meta)]
        );
        highlight_line("```rust", Language::Markdown, &mut state);
        assert_eq!(state, LineState::Fence);
        assert_eq!(
            highlight_line("fn x() {}", Language::Markdown, &mut state),
            [(0..9, Token::String)]
        );
        highlight_line("```", Language::Markdown, &mut state);
        assert_eq!(state, LineState::Normal);
    }

    #[test]
    fn script_quotes_and_comments() {
        assert_eq!(
            tokens("const s = `x ${y}`; // hi", Language::Script),
            [("const", Token::Keyword), ("`x ${y}`", Token::String), ("// hi", Token::Comment)]
        );
        assert_eq!(
            tokens("@decorator def f(): pass", Language::Python)[0],
            ("@decorator", Token::Meta)
        );
    }

    #[test]
    fn unicode_text_is_skipped_safely() {
        let line = "let é = \"ü\"; // ✓";
        let mut state = LineState::Normal;
        for (range, _) in highlight_line(line, Language::Rust, &mut state) {
            assert!(line.is_char_boundary(range.start) && line.is_char_boundary(range.end));
        }
    }

    #[test]
    fn syntax_colours_are_readable() {
        for theme in [Theme::light(), Theme::dark()] {
            for token in [
                Token::Keyword,
                Token::String,
                Token::Comment,
                Token::Number,
                Token::Name,
                Token::Meta,
            ] {
                let color: Rgba = style(token, &theme).color.expect("colour").into();
                let ratio = crate::theme::contrast(color, theme.code_bg)
                    .min(crate::theme::contrast(color, theme.panel));
                assert!(ratio >= 4.5, "{token:?}: {ratio:.2}:1");
            }
        }
    }
}
