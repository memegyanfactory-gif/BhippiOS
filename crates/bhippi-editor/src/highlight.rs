//! Syntax colours from tree-sitter: one parser and tree per open file,
//! edited and re-parsed incrementally, and the grammar's highlight query
//! run over just the rows on screen.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::OnceLock;

use ropey::Rope;
use streaming_iterator::StreamingIterator;
use tree_sitter::{InputEdit, Language, Node, Parser, Point, Query, QueryCursor, Tree};

use crate::buffer::ByteEdit;
use crate::lang::Lang;

/// What a span of code is, for its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Hl {
    Keyword,
    Function,
    Type,
    String,
    Number,
    Constant,
    Comment,
    Property,
    Variable,
    Builtin,
    Operator,
    Punctuation,
    Tag,
    Attribute,
    Escape,
    Macro,
    Label,
    Heading,
    Link,
    Emphasis,
}

/// Maps a capture name (`function.method`, `string.special`…) to a colour class.
pub fn class_for_capture(name: &str) -> Option<Hl> {
    let head = name.split('.').next().unwrap_or(name);
    Some(match (head, name) {
        (_, "function.macro") => Hl::Macro,
        (_, "string.escape") | ("escape", _) => Hl::Escape,
        (_, "string.special.key") => Hl::Property,
        (_, "variable.builtin") | (_, "variable.parameter.builtin") => Hl::Builtin,
        (_, "variable.parameter") => Hl::Variable,
        (_, "constant.builtin") | ("boolean", _) => Hl::Constant,
        (_, "punctuation.special") => Hl::Operator,
        (_, "text.title") | (_, "markup.heading") | ("title", _) => Hl::Heading,
        (_, "text.uri") | (_, "text.reference") | (_, "markup.link") | ("uri", _) => Hl::Link,
        (_, "text.literal") | (_, "markup.raw") => Hl::String,
        (_, "text.emphasis") | (_, "text.strong") | ("markup", _) => Hl::Emphasis,
        ("keyword", _) | ("conditional", _) | ("repeat", _) | ("include", _) | ("exception", _) => {
            Hl::Keyword
        }
        ("function", _) | ("method", _) => Hl::Function,
        ("type", _) | ("constructor", _) | ("namespace", _) | ("module", _) => Hl::Type,
        ("string", _) | ("character", _) => Hl::String,
        ("number", _) | ("float", _) => Hl::Number,
        ("constant", _) => Hl::Constant,
        ("comment", _) => Hl::Comment,
        ("property", _) | ("field", _) => Hl::Property,
        ("variable", _) => return None,
        ("operator", _) => Hl::Operator,
        ("punctuation", _) | ("delimiter", _) => Hl::Punctuation,
        ("tag", _) => Hl::Tag,
        ("attribute", _) => Hl::Attribute,
        ("label", _) => Hl::Label,
        ("embedded", _) | ("none", _) | ("spell", _) | ("local", _) => return None,
        _ => return None,
    })
}

struct Config {
    language: Language,
    query: Query,
    /// Colour class of each capture index.
    classes: Vec<Option<Hl>>,
}

fn grammar(lang: Lang) -> Option<(Language, Vec<&'static str>)> {
    Some(match lang {
        Lang::Rust => (tree_sitter_rust::LANGUAGE.into(), vec![tree_sitter_rust::HIGHLIGHTS_QUERY]),
        Lang::JavaScript | Lang::Jsx => (
            tree_sitter_javascript::LANGUAGE.into(),
            vec![
                tree_sitter_javascript::JSX_HIGHLIGHT_QUERY,
                tree_sitter_javascript::HIGHLIGHT_QUERY,
            ],
        ),
        Lang::TypeScript => (
            tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            vec![tree_sitter_typescript::HIGHLIGHTS_QUERY, tree_sitter_javascript::HIGHLIGHT_QUERY],
        ),
        Lang::Tsx => (
            tree_sitter_typescript::LANGUAGE_TSX.into(),
            vec![
                tree_sitter_typescript::HIGHLIGHTS_QUERY,
                tree_sitter_javascript::JSX_HIGHLIGHT_QUERY,
                tree_sitter_javascript::HIGHLIGHT_QUERY,
            ],
        ),
        Lang::Python => {
            (tree_sitter_python::LANGUAGE.into(), vec![tree_sitter_python::HIGHLIGHTS_QUERY])
        }
        Lang::Json => (tree_sitter_json::LANGUAGE.into(), vec![tree_sitter_json::HIGHLIGHTS_QUERY]),
        Lang::Toml => {
            (tree_sitter_toml_ng::LANGUAGE.into(), vec![tree_sitter_toml_ng::HIGHLIGHTS_QUERY])
        }
        Lang::Markdown => {
            (tree_sitter_md::LANGUAGE.into(), vec![tree_sitter_md::HIGHLIGHT_QUERY_BLOCK])
        }
        Lang::Html | Lang::Xml => {
            (tree_sitter_html::LANGUAGE.into(), vec![tree_sitter_html::HIGHLIGHTS_QUERY])
        }
        Lang::Css => (tree_sitter_css::LANGUAGE.into(), vec![tree_sitter_css::HIGHLIGHTS_QUERY]),
        Lang::Bash => (tree_sitter_bash::LANGUAGE.into(), vec![tree_sitter_bash::HIGHLIGHT_QUERY]),
        Lang::Go => (tree_sitter_go::LANGUAGE.into(), vec![tree_sitter_go::HIGHLIGHTS_QUERY]),
        _ => return None,
    })
}

/// The compiled highlight query for a language (built once, then shared).
fn config(lang: Lang) -> Option<&'static Config> {
    static CONFIGS: OnceLock<std::sync::Mutex<HashMap<Lang, Option<&'static Config>>>> =
        OnceLock::new();
    let map = CONFIGS.get_or_init(Default::default);
    let mut map = map.lock().ok()?;
    if let Some(found) = map.get(&lang) {
        return *found;
    }
    let built = grammar(lang).and_then(|(language, queries)| {
        // Inherited queries (TypeScript on JavaScript) may name nodes the
        // grammar lacks: try the full set, then fewer.
        (1..=queries.len()).rev().find_map(|n| {
            let source = queries[..n].join("\n");
            let query = Query::new(&language, &source).ok()?;
            let classes = query.capture_names().iter().map(|n| class_for_capture(n)).collect();
            Some(&*Box::leak(Box::new(Config { language: language.clone(), query, classes })))
        })
    });
    map.insert(lang, built);
    built
}

/// One file's parser and tree.
/// Parses the whole of `rope` from nothing. It takes about a second for
/// every 6 MB, so big files do it on a background thread.
pub fn parse_rope(lang: Lang, rope: &Rope) -> Option<Tree> {
    let mut syntax = Syntax::new(lang);
    syntax.reparse(rope);
    syntax.tree
}

pub struct Syntax {
    lang: Lang,
    parser: Option<Parser>,
    tree: Option<Tree>,
    /// Edits applied to the tree since the last parse.
    stale: bool,
    /// The first parse of a big file runs on another thread: until its
    /// tree arrives nothing is parsed here (the text shows uncoloured).
    waiting: bool,
}

impl Syntax {
    pub fn new(lang: Lang) -> Self {
        let parser = config(lang).and_then(|c| {
            let mut parser = Parser::new();
            parser.set_language(&c.language).ok()?;
            Some(parser)
        });
        Self { lang, parser, tree: None, stale: true, waiting: false }
    }

    pub fn lang(&self) -> Lang {
        self.lang
    }

    /// Whether this language has colours at all.
    pub fn supported(&self) -> bool {
        self.parser.is_some()
    }

    /// Applies buffer edits to the tree (call before re-parsing).
    pub fn edit(&mut self, edits: &[ByteEdit]) {
        if edits.is_empty() {
            return;
        }
        self.stale = true;
        let Some(tree) = self.tree.as_mut() else { return };
        for e in edits {
            tree.edit(&InputEdit {
                start_byte: e.start_byte,
                old_end_byte: e.old_end_byte,
                new_end_byte: e.new_end_byte,
                start_position: point(e.start_point),
                old_end_position: point(e.old_end_point),
                new_end_position: point(e.new_end_point),
            });
        }
    }

    /// Throws the tree away (the whole text was replaced).
    pub fn reset(&mut self) {
        self.tree = None;
        self.stale = true;
    }

    /// The tree is being made elsewhere ([`parse_rope`]): [`Syntax::reparse`]
    /// does nothing until [`Syntax::finish`].
    pub fn wait(&mut self) {
        self.tree = None;
        self.stale = true;
        self.waiting = true;
    }

    /// The tree parsed elsewhere, for the text as it is now.
    pub fn finish(&mut self, tree: Option<Tree>) {
        self.stale = tree.is_none();
        self.tree = tree;
        self.waiting = false;
    }

    pub fn is_waiting(&self) -> bool {
        self.waiting
    }

    /// Re-parses after edits, reusing the old tree.
    pub fn reparse(&mut self, rope: &Rope) {
        if !self.stale || self.waiting {
            return;
        }
        let Some(parser) = self.parser.as_mut() else { return };
        let mut read = |byte: usize, _: Point| -> &[u8] {
            if byte >= rope.len_bytes() {
                return &[];
            }
            let (chunk, start, _, _) = rope.chunk_at_byte(byte);
            &chunk.as_bytes()[byte - start..]
        };
        self.tree = parser.parse_with_options(&mut read, self.tree.as_ref(), None);
        self.stale = false;
    }

    /// Coloured byte spans (absolute, sorted, non-overlapping) within
    /// `bytes`. The innermost capture wins; for the same node, the first.
    pub fn highlights(&self, rope: &Rope, bytes: Range<usize>) -> Vec<(Range<usize>, Hl)> {
        let (Some(tree), Some(config)) = (self.tree.as_ref(), config(self.lang)) else {
            return Vec::new();
        };
        let len = bytes.len();
        if len == 0 {
            return Vec::new();
        }
        // Per byte: the class and the size of the node that set it.
        let mut owner: Vec<(Option<Hl>, usize)> = vec![(None, usize::MAX); len];
        let mut cursor = QueryCursor::new();
        cursor.set_byte_range(bytes.clone());
        let provider = |node: Node| {
            let r = node.byte_range();
            let end = r.end.min(rope.len_bytes());
            let start = r.start.min(end);
            rope.byte_slice(start..end).chunks().map(str::as_bytes)
        };
        let mut captures = cursor.captures(&config.query, tree.root_node(), provider);
        while let Some((m, ix)) = captures.next() {
            let capture = m.captures[*ix];
            let Some(class) = config.classes[capture.index as usize] else { continue };
            let r = capture.node.byte_range();
            let size = r.len();
            let start = r.start.max(bytes.start) - bytes.start;
            let end = r.end.min(bytes.end).saturating_sub(bytes.start);
            for slot in owner.iter_mut().take(end).skip(start) {
                if size < slot.1 {
                    *slot = (Some(class), size);
                }
            }
        }
        let mut spans: Vec<(Range<usize>, Hl)> = Vec::new();
        for (i, (class, _)) in owner.iter().enumerate() {
            let Some(class) = class else { continue };
            let at = bytes.start + i;
            match spans.last_mut() {
                Some((r, c)) if *c == *class && r.end == at => r.end = at + 1,
                _ => spans.push((at..at + 1, *class)),
            }
        }
        spans
    }
}

fn point((row, column): (usize, usize)) -> Point {
    Point { row, column }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_grammar_has_a_query() {
        for lang in [
            Lang::Rust,
            Lang::JavaScript,
            Lang::TypeScript,
            Lang::Tsx,
            Lang::Python,
            Lang::Json,
            Lang::Toml,
            Lang::Markdown,
            Lang::Html,
            Lang::Css,
            Lang::Bash,
            Lang::Go,
        ] {
            let c = config(lang).unwrap_or_else(|| panic!("{lang:?} has no highlight query"));
            assert!(c.classes.iter().any(Option::is_some), "{lang:?} maps no captures");
        }
        assert!(config(Lang::PlainText).is_none());
    }

    fn classes(lang: Lang, text: &str) -> Vec<(String, Hl)> {
        let rope = Rope::from_str(text);
        let mut s = Syntax::new(lang);
        s.reparse(&rope);
        s.highlights(&rope, 0..rope.len_bytes())
            .into_iter()
            .map(|(r, c)| (text[r].to_string(), c))
            .collect()
    }

    #[test]
    fn rust_colours() {
        let spans = classes(Lang::Rust, "fn main() { let s = \"hi\"; // note\n}");
        assert!(spans.contains(&("fn".into(), Hl::Keyword)));
        assert!(spans.contains(&("main".into(), Hl::Function)));
        assert!(spans.contains(&("\"hi\"".into(), Hl::String)));
        assert!(spans.iter().any(|(t, c)| t.starts_with("// note") && *c == Hl::Comment));
    }

    #[test]
    fn incremental_edits_reparse() {
        use crate::buffer::Buffer;
        let mut b = Buffer::new("let x = 1;", Lang::Rust);
        let mut s = Syntax::new(Lang::Rust);
        s.reparse(b.rope());
        b.take_syntax_edits();
        b.set_caret(b.len());
        b.insert("\nlet y = \"two\";");
        s.edit(&b.take_syntax_edits());
        s.reparse(b.rope());
        let text = b.text();
        let spans = s.highlights(b.rope(), 0..b.rope().len_bytes());
        assert!(spans.iter().any(|(r, c)| &text[r.clone()] == "\"two\"" && *c == Hl::String));
        // Only part of the file.
        let start = text.find("let y").unwrap();
        let part = s.highlights(b.rope(), start..text.len());
        assert!(part.iter().all(|(r, _)| r.start >= start));
    }

    #[test]
    fn names_in_json_are_no_texts() {
        let spans = classes(Lang::Json, r#"{ "id": "lake", "at": 12, "sound": true }"#);
        for (text, class) in [
            ("\"id\"", Hl::Property),
            ("\"lake\"", Hl::String),
            ("12", Hl::Number),
            ("true", Hl::Constant),
        ] {
            assert!(spans.contains(&(text.into(), class)), "{text}: {spans:?}");
        }
    }

    #[test]
    fn python_and_typescript() {
        let py = classes(Lang::Python, "def f(x):\n    return 'a'  # c\n");
        assert!(py.contains(&("def".into(), Hl::Keyword)));
        assert!(py.contains(&("'a'".into(), Hl::String)));
        let ts = classes(Lang::TypeScript, "const n: number = 5;\ninterface A { b: string }");
        assert!(ts.contains(&("const".into(), Hl::Keyword)));
        assert!(ts.contains(&("5".into(), Hl::Number)));
    }
}
