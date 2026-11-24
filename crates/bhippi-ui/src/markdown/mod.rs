//! Markdown: parsing into intermediate blocks (pure, tested) and rendering
//! those blocks to GPUI elements ([`render`]).
//!
//! Parsing copes with any input, including half-streamed markdown such as an
//! unclosed code fence: pulldown-cmark always yields balanced events, and
//! anything this module does not model is degraded to plain text.

mod render;

use std::ops::Range;

use pulldown_cmark::{Alignment, CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

pub use render::{MarkdownStyle, render_markdown};

/// A block-level element.
#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Paragraph(RichText),
    Heading { level: u8, text: RichText },
    CodeBlock { language: Option<String>, code: String },
    List { start: Option<u64>, items: Vec<ListItem> },
    Quote(Vec<Block>),
    Table { alignments: Vec<ColumnAlign>, header: Vec<RichText>, rows: Vec<Vec<RichText>> },
    Rule,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ListItem {
    /// `Some(checked)` for task-list items.
    pub task: Option<bool>,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnAlign {
    Left,
    Center,
    Right,
}

/// Inline text: the plain string plus style spans that cover it exactly.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RichText {
    pub text: String,
    /// Contiguous, non-empty, in order; together they cover all of `text`.
    pub spans: Vec<Span>,
    /// Link targets by byte range of `text`.
    pub links: Vec<Link>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub range: Range<usize>,
    pub style: InlineStyle,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InlineStyle {
    pub bold: bool,
    pub italic: bool,
    pub strikethrough: bool,
    pub code: bool,
    pub link: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub range: Range<usize>,
    pub url: String,
}

impl RichText {
    pub fn plain(text: impl Into<String>) -> Self {
        let mut rich = Self::default();
        rich.push(&text.into(), InlineStyle::default());
        rich
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    fn push(&mut self, text: &str, style: InlineStyle) {
        if text.is_empty() {
            return;
        }
        let start = self.text.len();
        self.text.push_str(text);
        let end = self.text.len();
        match self.spans.last_mut() {
            Some(last) if last.style == style => last.range.end = end,
            _ => self.spans.push(Span { range: start..end, style }),
        }
    }

    /// Drops trailing whitespace (and the spans covering it).
    fn trim_end(&mut self) {
        let len = self.text.trim_end().len();
        self.text.truncate(len);
        self.spans.retain_mut(|span| {
            span.range.end = span.range.end.min(len);
            span.range.start < span.range.end
        });
        self.links.retain_mut(|link| {
            link.range.end = link.range.end.min(len);
            link.range.start < link.range.end
        });
    }
}

/// Parses markdown into blocks.
pub fn parse(source: &str) -> Vec<Block> {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES;
    let mut parser = BlockParser { events: Parser::new_ext(source, options), task_marker: None };
    parser.blocks(&|_| false)
}

struct BlockParser<'a> {
    events: Parser<'a>,
    /// The task-list marker of the list item being parsed.
    task_marker: Option<bool>,
}

impl BlockParser<'_> {
    /// Parses blocks until an end tag matching `until` (consumed) or the end of input.
    fn blocks(&mut self, until: &dyn Fn(&TagEnd) -> bool) -> Vec<Block> {
        let mut blocks = Vec::new();
        // Tight list items carry inline content directly, without a paragraph.
        let mut loose = InlineBuilder::default();

        while let Some(event) = self.events.next() {
            match event {
                Event::End(end) if until(&end) => break,
                Event::Start(Tag::Paragraph) => {
                    loose.flush_into(&mut blocks);
                    let text = self.inlines(&|end| matches!(end, TagEnd::Paragraph));
                    if !text.is_empty() {
                        blocks.push(Block::Paragraph(text));
                    }
                }
                Event::Start(Tag::Heading { level, .. }) => {
                    loose.flush_into(&mut blocks);
                    let text = self.inlines(&|end| matches!(end, TagEnd::Heading(_)));
                    blocks.push(Block::Heading { level: level as u8, text });
                }
                Event::Start(Tag::BlockQuote(_)) => {
                    loose.flush_into(&mut blocks);
                    let inner = self.blocks(&|end| matches!(end, TagEnd::BlockQuote(_)));
                    blocks.push(Block::Quote(inner));
                }
                Event::Start(Tag::CodeBlock(kind)) => {
                    loose.flush_into(&mut blocks);
                    let language = match kind {
                        CodeBlockKind::Fenced(info) => {
                            info.split_whitespace().next().map(str::to_string)
                        }
                        CodeBlockKind::Indented => None,
                    };
                    let mut code = self.raw_text(&|end| matches!(end, TagEnd::CodeBlock));
                    if code.ends_with('\n') {
                        code.pop();
                    }
                    blocks.push(Block::CodeBlock { language, code });
                }
                Event::Start(Tag::HtmlBlock) => {
                    loose.flush_into(&mut blocks);
                    let html = self.raw_text(&|end| matches!(end, TagEnd::HtmlBlock));
                    let html = html.trim_end();
                    if !html.is_empty() {
                        blocks.push(Block::Paragraph(RichText::plain(html)));
                    }
                }
                Event::Start(Tag::List(start)) => {
                    loose.flush_into(&mut blocks);
                    let items = self.list_items();
                    blocks.push(Block::List { start, items });
                }
                Event::Start(Tag::Table(alignments)) => {
                    loose.flush_into(&mut blocks);
                    blocks.push(self.table(&alignments));
                }
                Event::Rule => {
                    loose.flush_into(&mut blocks);
                    blocks.push(Block::Rule);
                }
                Event::TaskListMarker(checked) => self.task_marker = Some(checked),
                Event::Start(tag) if is_inline(&tag) => loose.start(tag),
                Event::End(end) if is_inline_end(&end) => loose.end(end),
                Event::Start(tag) => {
                    // Footnote definitions, definition lists, metadata: keep their content.
                    loose.flush_into(&mut blocks);
                    let end_tag = tag.to_end();
                    blocks.extend(self.blocks(&|end| *end == end_tag));
                }
                Event::End(_) => {}
                other => loose.event(other),
            }
        }
        loose.flush_into(&mut blocks);
        blocks
    }

    fn inlines(&mut self, until: &dyn Fn(&TagEnd) -> bool) -> RichText {
        let mut builder = InlineBuilder::default();
        for event in self.events.by_ref() {
            match event {
                Event::End(end) if until(&end) => break,
                Event::TaskListMarker(checked) => self.task_marker = Some(checked),
                Event::Start(tag) => builder.start(tag),
                Event::End(end) => builder.end(end),
                other => builder.event(other),
            }
        }
        builder.finish()
    }

    fn raw_text(&mut self, until: &dyn Fn(&TagEnd) -> bool) -> String {
        let mut text = String::new();
        for event in self.events.by_ref() {
            match event {
                Event::End(end) if until(&end) => break,
                Event::Text(s) | Event::Code(s) | Event::Html(s) | Event::InlineHtml(s) => {
                    text.push_str(&s)
                }
                Event::SoftBreak | Event::HardBreak => text.push('\n'),
                _ => {}
            }
        }
        text
    }

    fn list_items(&mut self) -> Vec<ListItem> {
        let mut items = Vec::new();
        while let Some(event) = self.events.next() {
            match event {
                Event::Start(Tag::Item) => {
                    let outer_marker = self.task_marker.take();
                    let blocks = self.blocks(&|end| matches!(end, TagEnd::Item));
                    let task = self.task_marker.take();
                    self.task_marker = outer_marker;
                    items.push(ListItem { task, blocks });
                }
                Event::End(TagEnd::List(_)) => break,
                _ => {}
            }
        }
        items
    }

    fn table(&mut self, alignments: &[Alignment]) -> Block {
        let mut header = Vec::new();
        let mut rows = Vec::new();
        let mut row = Vec::new();
        while let Some(event) = self.events.next() {
            match event {
                Event::Start(Tag::TableCell) => {
                    row.push(self.inlines(&|end| matches!(end, TagEnd::TableCell)))
                }
                Event::End(TagEnd::TableHead) => header = std::mem::take(&mut row),
                Event::End(TagEnd::TableRow) => rows.push(std::mem::take(&mut row)),
                Event::End(TagEnd::Table) => break,
                _ => {}
            }
        }
        if !row.is_empty() {
            rows.push(row);
        }
        let alignments = alignments
            .iter()
            .map(|alignment| match alignment {
                Alignment::Center => ColumnAlign::Center,
                Alignment::Right => ColumnAlign::Right,
                Alignment::None | Alignment::Left => ColumnAlign::Left,
            })
            .collect();
        Block::Table { alignments, header, rows }
    }
}

fn is_inline(tag: &Tag) -> bool {
    matches!(
        tag,
        Tag::Emphasis
            | Tag::Strong
            | Tag::Strikethrough
            | Tag::Superscript
            | Tag::Subscript
            | Tag::Link { .. }
            | Tag::Image { .. }
    )
}

fn is_inline_end(end: &TagEnd) -> bool {
    matches!(
        end,
        TagEnd::Emphasis
            | TagEnd::Strong
            | TagEnd::Strikethrough
            | TagEnd::Superscript
            | TagEnd::Subscript
            | TagEnd::Link
            | TagEnd::Image
    )
}

/// Accumulates inline events into [`RichText`] with a style stack.
#[derive(Default)]
struct InlineBuilder {
    text: RichText,
    bold: usize,
    italic: usize,
    strikethrough: usize,
    /// Open links: target and the byte offset where the link text starts.
    links: Vec<(String, usize)>,
}

impl InlineBuilder {
    fn style(&self) -> InlineStyle {
        InlineStyle {
            bold: self.bold > 0,
            italic: self.italic > 0,
            strikethrough: self.strikethrough > 0,
            code: false,
            link: !self.links.is_empty(),
        }
    }

    fn start(&mut self, tag: Tag) {
        match tag {
            Tag::Emphasis => self.italic += 1,
            Tag::Strong => self.bold += 1,
            Tag::Strikethrough => self.strikethrough += 1,
            Tag::Link { dest_url, .. } => {
                self.links.push((dest_url.to_string(), self.text.text.len()))
            }
            // Images render as their alt text, which arrives as text events.
            _ => {}
        }
    }

    fn end(&mut self, end: TagEnd) {
        match end {
            TagEnd::Emphasis => self.italic = self.italic.saturating_sub(1),
            TagEnd::Strong => self.bold = self.bold.saturating_sub(1),
            TagEnd::Strikethrough => self.strikethrough = self.strikethrough.saturating_sub(1),
            TagEnd::Link => {
                if let Some((url, start)) = self.links.pop() {
                    let end = self.text.text.len();
                    if start < end {
                        self.text.links.push(Link { range: start..end, url });
                    }
                }
            }
            _ => {}
        }
    }

    fn event(&mut self, event: Event) {
        let style = self.style();
        match event {
            Event::Text(text) | Event::InlineHtml(text) | Event::Html(text) => {
                self.text.push(&text, style)
            }
            Event::Code(code) | Event::InlineMath(code) | Event::DisplayMath(code) => {
                self.text.push(&code, InlineStyle { code: true, ..style })
            }
            Event::SoftBreak => self.text.push(" ", style),
            Event::HardBreak => self.text.push("\n", style),
            Event::FootnoteReference(label) => self.text.push(&format!("[{label}]"), style),
            _ => {}
        }
    }

    fn finish(mut self) -> RichText {
        // Links left open by truncated input still cover their text.
        while let Some((url, start)) = self.links.pop() {
            let end = self.text.text.len();
            if start < end {
                self.text.links.push(Link { range: start..end, url });
            }
        }
        self.text.links.sort_by_key(|link| link.range.start);
        self.text.trim_end();
        self.text
    }

    fn flush_into(&mut self, blocks: &mut Vec<Block>) {
        if self.text.text.trim().is_empty() {
            self.text = RichText::default();
            return;
        }
        let text = std::mem::take(self).finish();
        blocks.push(Block::Paragraph(text));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paragraph_text(block: &Block) -> &RichText {
        match block {
            Block::Paragraph(text) => text,
            other => panic!("expected a paragraph, got {other:?}"),
        }
    }

    fn styled(text: &RichText, pick: impl Fn(&InlineStyle) -> bool) -> Vec<&str> {
        text.spans
            .iter()
            .filter(|span| pick(&span.style))
            .map(|span| &text.text[span.range.clone()])
            .collect()
    }

    #[test]
    fn empty_input_has_no_blocks() {
        assert!(parse("").is_empty());
        assert!(parse("   \n\n").is_empty());
    }

    #[test]
    fn paragraphs_and_soft_breaks() {
        let blocks = parse("one\ntwo\n\nthree  \nfour");
        assert_eq!(blocks.len(), 2);
        assert_eq!(paragraph_text(&blocks[0]).text, "one two");
        assert_eq!(paragraph_text(&blocks[1]).text, "three\nfour");
    }

    #[test]
    fn inline_styles_become_spans() {
        let blocks = parse("a **bold** _it_ ~~gone~~ `code` ***both***");
        let text = paragraph_text(&blocks[0]);
        assert_eq!(text.text, "a bold it gone code both");
        assert_eq!(styled(text, |s| s.bold), vec!["bold", "both"]);
        assert_eq!(styled(text, |s| s.italic), vec!["it", "both"]);
        assert_eq!(styled(text, |s| s.strikethrough), vec!["gone"]);
        assert_eq!(styled(text, |s| s.code), vec!["code"]);
        // Spans tile the text with no gaps.
        let mut cursor = 0;
        for span in &text.spans {
            assert_eq!(span.range.start, cursor);
            assert!(span.range.end > span.range.start);
            cursor = span.range.end;
        }
        assert_eq!(cursor, text.text.len());
    }

    #[test]
    fn headings_keep_level() {
        let blocks = parse("# Title\n\n### Sub *x*");
        assert_eq!(blocks[0], Block::Heading { level: 1, text: RichText::plain("Title") });
        match &blocks[1] {
            Block::Heading { level, text } => {
                assert_eq!(*level, 3);
                assert_eq!(text.text, "Sub x");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn fenced_code_keeps_language_and_whitespace() {
        let blocks = parse("```rust title=x\nfn main() {\n    let a = 1;\n}\n```\nafter");
        assert_eq!(
            blocks[0],
            Block::CodeBlock {
                language: Some("rust".into()),
                code: "fn main() {\n    let a = 1;\n}".into()
            }
        );
        assert_eq!(paragraph_text(&blocks[1]).text, "after");
    }

    #[test]
    fn unclosed_fence_mid_stream_is_a_code_block() {
        let blocks = parse("Here:\n\n```py\nprint('hi')\nfor x in");
        assert_eq!(blocks.len(), 2);
        assert_eq!(
            blocks[1],
            Block::CodeBlock { language: Some("py".into()), code: "print('hi')\nfor x in".into() }
        );
        // Just the opening fence.
        assert_eq!(parse("```"), vec![Block::CodeBlock { language: None, code: String::new() }]);
    }

    #[test]
    fn indented_code_has_no_language() {
        let blocks = parse("    let x = 1;");
        assert_eq!(blocks, vec![Block::CodeBlock { language: None, code: "let x = 1;".into() }]);
    }

    #[test]
    fn nested_lists() {
        let blocks = parse("- a\n  - b\n  - c\n- d\n\n3. three\n4. four");
        let Block::List { start, items } = &blocks[0] else { panic!("{blocks:?}") };
        assert_eq!(*start, None);
        assert_eq!(items.len(), 2);
        assert_eq!(paragraph_text(&items[0].blocks[0]).text, "a");
        let Block::List { items: inner, .. } = &items[0].blocks[1] else { panic!() };
        assert_eq!(inner.len(), 2);
        assert_eq!(paragraph_text(&inner[1].blocks[0]).text, "c");
        assert_eq!(paragraph_text(&items[1].blocks[0]).text, "d");

        let Block::List { start, items } = &blocks[1] else { panic!() };
        assert_eq!(*start, Some(3));
        assert_eq!(items.len(), 2);
    }

    #[test]
    fn loose_list_items_have_paragraphs() {
        let blocks = parse("- one\n\n  more\n\n- two");
        let Block::List { items, .. } = &blocks[0] else { panic!() };
        assert_eq!(items[0].blocks.len(), 2);
        assert_eq!(paragraph_text(&items[0].blocks[1]).text, "more");
    }

    #[test]
    fn task_lists() {
        let blocks = parse("- [x] done\n- [ ] todo\n  - [x] nested\n- plain");
        let Block::List { items, .. } = &blocks[0] else { panic!() };
        assert_eq!(items[0].task, Some(true));
        assert_eq!(items[1].task, Some(false));
        assert_eq!(items[2].task, None);
        let Block::List { items: inner, .. } = &items[1].blocks[1] else { panic!() };
        assert_eq!(inner[0].task, Some(true));
        assert_eq!(paragraph_text(&items[0].blocks[0]).text, "done");
    }

    #[test]
    fn quotes_rules_and_links() {
        let blocks =
            parse("> quoted **text**\n> > deeper\n\n---\n\nsee [docs](https://x.dev/a) now");
        let Block::Quote(inner) = &blocks[0] else { panic!("{blocks:?}") };
        assert_eq!(paragraph_text(&inner[0]).text, "quoted text");
        assert!(matches!(&inner[1], Block::Quote(_)));
        assert_eq!(blocks[1], Block::Rule);
        let text = paragraph_text(&blocks[2]);
        assert_eq!(text.text, "see docs now");
        assert_eq!(text.links, vec![Link { range: 4..8, url: "https://x.dev/a".into() }]);
        assert_eq!(styled(text, |s| s.link), vec!["docs"]);
    }

    #[test]
    fn tables() {
        let blocks = parse("| a | b |\n|:--|--:|\n| 1 | **2** |\n| 3 |");
        let Block::Table { alignments, header, rows } = &blocks[0] else { panic!("{blocks:?}") };
        assert_eq!(alignments, &[ColumnAlign::Left, ColumnAlign::Right]);
        assert_eq!(header.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0][1].text, "2");
        assert!(rows[0][1].spans[0].style.bold);
    }

    #[test]
    fn html_and_images_degrade_to_text() {
        let blocks = parse("<div>raw</div>\n\n![alt text](img.png) and <b>x</b>");
        assert_eq!(paragraph_text(&blocks[0]).text, "<div>raw</div>");
        assert_eq!(paragraph_text(&blocks[1]).text, "alt text and <b>x</b>");
    }

    #[test]
    fn every_prefix_of_a_document_parses() {
        let doc = "# Plan\n\nSome *text* with `code` and [a link](http://a).\n\n\
                   1. first\n   - nested **bold\n2. second\n\n> quote\n\n\
                   ```rust\nfn x() {}\n```\n\n| h | i |\n|---|---|\n| 1 | 2 |\n\n- [ ] task\n\n---\n";
        // Byte-wise prefixes simulate streaming; skip non-char boundaries.
        for end in (0..=doc.len()).filter(|end| doc.is_char_boundary(*end)) {
            let blocks = parse(&doc[..end]);
            for block in &blocks {
                check_spans(block);
            }
        }
    }

    fn check_spans(block: &Block) {
        let check = |text: &RichText| {
            let covered: usize = text.spans.iter().map(|s| s.range.len()).sum();
            assert_eq!(covered, text.text.len(), "{text:?}");
            for link in &text.links {
                assert!(link.range.end <= text.text.len());
            }
        };
        match block {
            Block::Paragraph(text) | Block::Heading { text, .. } => check(text),
            Block::List { items, .. } => items.iter().flat_map(|i| &i.blocks).for_each(check_spans),
            Block::Quote(blocks) => blocks.iter().for_each(check_spans),
            Block::Table { header, rows, .. } => {
                header.iter().chain(rows.iter().flatten()).for_each(check)
            }
            Block::CodeBlock { .. } | Block::Rule => {}
        }
    }
}
