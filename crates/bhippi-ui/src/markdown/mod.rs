//! Markdown: parsing into intermediate blocks (pure, tested) and rendering
//! those blocks to GPUI elements ([`render`]).
//!
//! Parsing copes with any input, including half-streamed markdown such as an
//! unclosed code fence: pulldown-cmark always yields balanced events, and
//! anything this module does not model is degraded to plain text.

mod page;
pub(crate) mod render;
pub mod select;

use std::ops::Range;

use pulldown_cmark::{Alignment, CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

pub use page::{PageLayout, PageState, markdown_page};
pub use render::{BLOCK_GAP, LocalLinkFn, MarkdownStyle, render_markdown, render_markdown_block};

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
    pub media_titles: Vec<(String, String)>,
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

/// File types named without a folder (`Cargo.toml`, `notes.md`). A bare
/// `a.b` is often code (`cx.notify`), so only these count on their own.
const FILE_EXTENSIONS: &[&str] = &[
    "rs", "toml", "lock", "md", "mdx", "txt", "json", "jsonl", "yaml", "yml", "ini", "cfg", "conf",
    "env", "log", "csv", "tsv", "xml", "html", "htm", "css", "scss", "js", "mjs", "cjs", "ts",
    "tsx", "jsx", "vue", "svelte", "py", "ipynb", "rb", "go", "java", "kt", "swift", "c", "h",
    "cc", "cpp", "hpp", "cs", "php", "lua", "dart", "zig", "sql", "sh", "bash", "ps1", "psm1",
    "bat", "cmd", "wgsl", "glsl", "hlsl", "svg", "png", "jpg", "jpeg", "gif", "webp", "ico", "bmp",
    "mp4", "mov", "webm", "mkv", "avi", "wmv", "mpg", "m4v", "wav", "mp3", "ogg", "opus", "flac",
    "m4a", "aac", "aiff", "pdf", "zip", "glb", "gltf", "obj", "fbx", "stl", "proto", "gradle",
    "plist", "rst", "tex", "patch", "diff", "exe", "dll", "bak",
];

/// Files commonly named without an extension.
const BARE_FILES: &[&str] = &[
    "Makefile",
    "Dockerfile",
    "LICENSE",
    "README",
    "CHANGELOG",
    "Justfile",
    "Procfile",
    ".gitignore",
    ".gitattributes",
    ".editorconfig",
    ".env",
];

/// Whether inline code is just a path to a file or folder: `onuri/corpus.py`,
/// `src\main.rs:14`, `notes.md#L9`, `crates/ui/`. Not code (`a::b`,
/// `cx.notify()`), commands (`/help`, `--release`), versions or URLs.
pub(crate) fn is_code_path(code: &str) -> bool {
    let s = code.trim();
    if s.is_empty()
        || s.len() > 260
        || s != code
        || s.starts_with(['-', '#', '@', '$', '~'])
        || s.contains("::")
        || s.contains("://")
        || s.chars().any(|c| c.is_whitespace() || "()[]{}<>=;,\"'`|*?!&^%+".contains(c))
    {
        return false;
    }
    // Drop a trailing `:line[:col]` or `#L12…`.
    let mut path = s;
    if let Some((file, frag)) = path.rsplit_once("#L")
        && !frag.is_empty()
        && frag.chars().all(|c| c.is_ascii_digit() || matches!(c, 'L' | 'C' | '-' | ':'))
    {
        path = file;
    }
    while let Some((file, tail)) = path.rsplit_once(':')
        && !tail.is_empty()
        && tail.chars().all(|c| c.is_ascii_digit())
    {
        path = file;
    }
    if path.contains([':', '#']) {
        return false;
    }
    // `/Users/me/a.rs` is a path, `/help` a command: a rooted path needs a folder.
    let rooted = path.strip_prefix('/');
    let path = rooted.unwrap_or(path);
    let folder = path.ends_with(['/', '\\']);
    let trimmed = path.trim_end_matches(['/', '\\']);
    let parts: Vec<&str> = trimmed.split(['/', '\\']).collect();
    let nested = parts.len() > 1;
    if rooted.is_some() && !nested {
        return false;
    }
    let valid_part = |p: &&str| {
        !p.is_empty()
            && (*p == "." || *p == ".." || p.chars().any(|c| c.is_alphanumeric()))
            && p.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '@'))
    };
    if !parts.iter().all(valid_part) {
        return false;
    }
    let name = parts.last().copied().unwrap_or_default();
    if BARE_FILES.contains(&name) {
        return true;
    }
    if folder {
        // `crates/ui/` or `docs/`: a trailing separator marks a folder.
        return true;
    }
    let Some((base, ext)) = name.rsplit_once('.') else {
        return false;
    };
    let ext_ok = !ext.is_empty()
        && ext.len() <= 10
        && ext.chars().all(|c| c.is_ascii_alphanumeric())
        && ext.chars().any(|c| c.is_ascii_alphabetic());
    if !ext_ok || base.is_empty() && !nested {
        return false;
    }
    nested || FILE_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str())
}

impl RichText {
    pub fn plain(text: impl Into<String>) -> Self {
        let mut rich = Self::default();
        rich.push(&text.into(), InlineStyle::default());
        rich
    }

    /// Bare links in prose and inline code, never in fenced code. Split style
    /// runs at byte boundaries so selection and link hit testing stay aligned.
    pub(crate) fn detect_links(&mut self) {
        use std::sync::LazyLock;
        static URL: LazyLock<regex::Regex> = LazyLock::new(|| {
            regex::Regex::new(
            r#"(?i)(?:["'](?:[a-z]:[\\/]|file:|\\\\)[^"'\r\n]+["']|(?:https?://|file:/+|[a-z]:[\\/]|\\\\|\.{1,2}[\\/])[^\s<>"']+)"#
        ).expect("link pattern")
        });
        let mut found = Vec::new();
        for m in URL.find_iter(&self.text) {
            if m.start() > 0 && self.text[..m.start()].ends_with(char::is_alphanumeric) {
                continue;
            }
            let mut url = m
                .as_str()
                .trim_matches(['"', '\''])
                .trim_end_matches(['.', ',', ';', '!', '?', ']', '}']);
            while url.ends_with(')') && url.matches(')').count() > url.matches('(').count() {
                url = &url[..url.len() - 1];
            }
            let start = m.start() + m.as_str().find(url).unwrap_or_default();
            if (url.as_bytes().get(1) == Some(&b':')
                || ["./", "../", ".\\", "..\\", "\\\\"].iter().any(|p| url.starts_with(p))
                || url.get(..5).is_some_and(|s| s.eq_ignore_ascii_case("file:")))
                && let Some(span) =
                    self.spans.iter().find(|s| s.style.code && s.range.start == start)
            {
                url = &self.text[span.range.clone()];
            }
            let end = start + url.len();
            if found.last().is_some_and(|l: &Link| l.range.end > start) {
                continue;
            }
            if self.links.iter().any(|l| l.range.start < end && l.range.end > start) {
                continue;
            }
            found.push(Link { range: start..end, url: url.into() });
        }
        // Inline code that is a whole project path (`src/main.rs:14`,
        // `docs/PLAN.md`, `Cargo.toml`): agents name files this way.
        for span in self.spans.iter().filter(|s| s.style.code && !s.style.link) {
            let r = span.range.clone();
            let taken = |l: &Link| l.range.start < r.end && l.range.end > r.start;
            if found.iter().any(taken) || self.links.iter().any(taken) {
                continue;
            }
            if is_code_path(&self.text[r.clone()]) {
                found.push(Link { range: r.clone(), url: self.text[r].to_string() });
            }
        }
        found.sort_by_key(|l| l.range.start);
        if found.is_empty() {
            return;
        }
        let mut links = found.iter().peekable();
        for span in std::mem::take(&mut self.spans) {
            let mut pos = span.range.start;
            while pos < span.range.end {
                while links.peek().is_some_and(|l| l.range.end <= pos) {
                    links.next();
                }
                let mut style = span.style;
                let mut end = span.range.end;
                if let Some(l) = links.peek() {
                    if pos < l.range.start {
                        end = end.min(l.range.start)
                    } else {
                        style.link = true;
                        end = end.min(l.range.end)
                    }
                }
                self.spans.push(Span { range: pos..end, style });
                pos = end;
            }
        }
        self.links.extend(found);
        self.links.sort_by_key(|l| l.range.start);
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

/// A message's parsed markdown, kept while it streams in. Blocks before the
/// last point where the text after cannot change them (a blank line outside
/// a code fence, followed by a plain line) are parsed once; only the tail
/// after that point is parsed again as text arrives. A finished message is
/// parsed once more as a whole, so the result always matches [`parse`].
#[derive(Debug, Default)]
pub struct StreamingMarkdown {
    /// Length of the source the blocks were made from.
    len: usize,
    done: bool,
    parsed: bool,
    /// Byte offset where the stable part ends and the tail begins.
    stable_end: usize,
    stable: Vec<Block>,
    tail: Vec<Block>,
}

impl StreamingMarkdown {
    /// Brings the blocks up to date with `source`, which must extend the
    /// previous source while `done` is false (streamed text only grows).
    /// Returns the index of the first block that may have changed, or `None`
    /// when nothing did; blocks before it are exactly as they were.
    pub fn update(&mut self, source: &str, done: bool) -> Option<usize> {
        if self.parsed && self.len == source.len() && self.done == done {
            return None;
        }
        let grew = self.parsed
            && !self.done
            && !done
            && source.len() > self.len
            && source.is_char_boundary(self.stable_end);
        let first_changed = if grew { self.stable.len() } else { 0 };
        if !grew {
            self.stable_end = 0;
            self.stable.clear();
        }
        if done {
            self.stable = parse(source);
            self.stable_end = source.len();
            self.tail.clear();
        } else {
            let split = stable_split(source, self.stable_end);
            if split > self.stable_end {
                self.stable.extend(parse(&source[self.stable_end..split]));
                self.stable_end = split;
            }
            self.tail = parse(&source[self.stable_end..]);
        }
        self.len = source.len();
        self.done = done;
        self.parsed = true;
        Some(first_changed)
    }

    /// Every block, in order.
    pub fn blocks(&self) -> impl Iterator<Item = &Block> {
        self.stable.iter().chain(&self.tail)
    }

    pub fn block_count(&self) -> usize {
        self.stable.len() + self.tail.len()
    }

    pub fn block(&self, ix: usize) -> Option<&Block> {
        match ix.checked_sub(self.stable.len()) {
            None => self.stable.get(ix),
            Some(tail_ix) => self.tail.get(tail_ix),
        }
    }

    /// How many bytes of the source are parsed for good (for tests).
    pub fn stable_len(&self) -> usize {
        self.stable_end
    }

    /// How many leading blocks are parsed for good: later text no longer
    /// changes them (all of them once the message is done).
    pub fn stable_count(&self) -> usize {
        self.stable.len()
    }
}

/// The last offset at or after `from` (a line start outside any code fence)
/// where `source` can be cut without changing how the part before it
/// parses: the start of a plain, unindented line that follows a blank line,
/// outside a fenced code block. Returns `from` when there is none.
fn stable_split(source: &str, from: usize) -> usize {
    let mut best = from;
    let mut fence: Option<(char, usize)> = None;
    let mut previous_blank = false;
    let mut offset = from;
    for line in source[from..].split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        // The last line may still be growing; never cut at or after it.
        if !line.ends_with('\n') {
            break;
        }
        let text = line.trim_end_matches(['\n', '\r']);
        let trimmed = text.trim_start_matches(' ');
        let indent = text.len() - trimmed.len();
        let marker = trimmed.chars().next().filter(|c| *c == '`' || *c == '~');
        if let Some(ch) = marker.filter(|_| indent <= 3) {
            let run = trimmed.chars().take_while(|c| *c == ch).count();
            match fence {
                None if run >= 3 => {
                    fence = Some((ch, run));
                    previous_blank = false;
                    continue;
                }
                Some((open, len))
                    if open == ch && run >= len && trimmed[run..].trim().is_empty() =>
                {
                    fence = None;
                    previous_blank = false;
                    continue;
                }
                _ => {}
            }
        }
        if fence.is_some() {
            continue;
        }
        let blank = text.trim().is_empty();
        if previous_blank && !blank && indent == 0 && starts_plain(trimmed) {
            best = start;
        }
        previous_blank = blank;
    }
    best
}

/// A line that starts a new paragraph or heading, not something that could
/// continue the block above it (a list item, quote, table row or indent).
fn starts_plain(line: &str) -> bool {
    let Some(first) = line.chars().next() else { return false };
    if matches!(first, '-' | '*' | '+' | '>' | '|' | '\t' | ' ' | '[' | '<') {
        return false;
    }
    if first.is_ascii_digit() {
        let digits = line.chars().take_while(char::is_ascii_digit).count();
        if matches!(line[digits..].chars().next(), Some('.' | ')')) {
            return false;
        }
    }
    true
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
            Tag::Image { dest_url, title, .. } | Tag::Link { dest_url, title, .. } => {
                if !title.is_empty() {
                    self.text.media_titles.push((dest_url.to_string(), title.to_string()));
                }
                self.links.push((dest_url.to_string(), self.text.text.len()))
            }
            _ => {}
        }
    }

    fn end(&mut self, end: TagEnd) {
        match end {
            TagEnd::Emphasis => self.italic = self.italic.saturating_sub(1),
            TagEnd::Strong => self.bold = self.bold.saturating_sub(1),
            TagEnd::Strikethrough => self.strikethrough = self.strikethrough.saturating_sub(1),
            TagEnd::Link | TagEnd::Image => {
                if matches!(end, TagEnd::Image)
                    && let Some((url, start)) = self.links.last()
                    && *start == self.text.text.len()
                {
                    self.text.push(url.rsplit(['/', '\\']).next().unwrap_or("Image"), self.style());
                }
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
        self.text.detect_links();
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

    const STREAMED: &str = "Intro with **bold** and `code`.\n\n## Heading\n\nA paragraph \
        that runs on.\n\n- one\n- two\n\n  still two\n\nAfter the list.\n\n1. first\n\n2. \
        second\n\nPlain again.\n\n```rust\nfn main() {\n\n    let x = 1;\n}\n```\n\n> quoted\n\
        > more\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\nThe end, with a [link](https://x.y).\n";

    #[test]
    fn streaming_matches_a_full_parse_at_every_step() {
        let mut streaming = StreamingMarkdown::default();
        let mut end = 0;
        while end < STREAMED.len() {
            end = (end + 7).min(STREAMED.len());
            while !STREAMED.is_char_boundary(end) {
                end += 1;
            }
            let prefix = &STREAMED[..end];
            let before: Vec<Block> = streaming.blocks().cloned().collect();
            let first = streaming.update(prefix, false).expect("the text grew");
            let blocks: Vec<Block> = streaming.blocks().cloned().collect();
            assert_eq!(blocks, parse(prefix), "after {end} bytes: {prefix:?}");
            // Blocks before the reported index are untouched.
            assert!(first <= before.len());
            assert_eq!(blocks[..first], before[..first]);
            assert_eq!(streaming.block_count(), blocks.len());
            assert_eq!(streaming.block(blocks.len().saturating_sub(1)), blocks.last());
        }
        assert_eq!(streaming.update(STREAMED, false), None);
        // Most of the text was parsed once and kept, not re-parsed per chunk.
        assert!(streaming.stable_len() > STREAMED.len() / 2, "{}", streaming.stable_len());
        streaming.update(STREAMED, true);
        assert_eq!(streaming.blocks().cloned().collect::<Vec<_>>(), parse(STREAMED));
    }

    #[test]
    fn stable_split_skips_fences_and_list_continuations() {
        let text = "a\n\n```\nx\n\ny\n```\n\n- item\n\n2. two\n\nfinal line\n";
        let split = stable_split(text, 0);
        assert_eq!(&text[split..], "final line\n");
        // Inside an open fence nothing after the fence start is stable.
        let open = "a\n\n```\nx\n\ny\n";
        assert_eq!(&open[stable_split(open, 0)..], open);
        // The last, unfinished line is never a split point.
        assert_eq!(stable_split("a\n\nb", 0), 0);
    }

    #[test]
    fn streaming_restarts_when_the_text_is_replaced() {
        let mut streaming = StreamingMarkdown::default();
        streaming.update("First para.\n\nSecond para.\n\nThird", false);
        streaming.update("Short", false);
        assert_eq!(streaming.blocks().cloned().collect::<Vec<_>>(), parse("Short"));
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
    fn query_and_code_path_survive_link_detection() {
        let blocks = parse(r"See `C:\My Folder\clip.mov` and https://example.org/x?q=1&v=2.");
        let t = paragraph_text(&blocks[0]);
        assert_eq!(t.links[0].url, r"C:\My Folder\clip.mov");
        assert_eq!(t.links[1].url, "https://example.org/x?q=1&v=2");
    }

    #[test]
    fn inline_code_project_paths_become_file_links() {
        let blocks = parse(
            "`onuri/corpus_v3.py`, plus new `onuri/romanize.py` and `tests/test_romanize.py`; \
             a dated entry in `docs/onuri/DECISIONS.md`, `Cargo.toml`, `src/main.rs:14`, \
             `notes.md#L9`, `crates/bhippi-ui/` but not `cx.notify()` or `0.1.39`.",
        );
        let t = paragraph_text(&blocks[0]);
        assert_eq!(
            t.links.iter().map(|l| l.url.as_str()).collect::<Vec<_>>(),
            [
                "onuri/corpus_v3.py",
                "onuri/romanize.py",
                "tests/test_romanize.py",
                "docs/onuri/DECISIONS.md",
                "Cargo.toml",
                "src/main.rs:14",
                "notes.md#L9",
                "crates/bhippi-ui/",
            ]
        );
        for link in &t.links {
            assert_eq!(&t.text[link.range.clone()], link.url);
        }
        check_spans(&blocks[0]);
    }

    #[test]
    fn code_that_is_not_a_path_stays_plain() {
        use super::is_code_path;
        for path in [
            "a/b.rs",
            r"src\lib.rs",
            "README.md",
            ".github/workflows/ci.yml",
            "../x/y.ts:3:7",
            "/Users/me/app/main.swift",
            "Makefile",
            "docs/",
            "results/phase2/corpus-plan.md",
        ] {
            assert!(is_code_path(path), "{path}");
        }
        for code in [
            "cx.notify()",
            "std::path::Path",
            "/help",
            "--release",
            "0.1.39",
            "v0.1.39",
            "self.links",
            "example.com",
            "a = b/c.d",
            "@types/node",
            "km/h",
            "https://x.org/a.md",
            "$HOME/x.rs",
            "and/or",
            "",
        ] {
            assert!(!is_code_path(code), "{code}");
        }
    }

    #[test]
    fn mixed_links_keep_code_paths_and_click_ranges() {
        let blocks = parse(
            "See `./My Files/demo.rs#L9C2`, [site](https://example.org) and `file:///C:/More Files/a.md`.",
        );
        let t = paragraph_text(&blocks[0]);
        assert_eq!(
            t.links.iter().map(|l| l.url.as_str()).collect::<Vec<_>>(),
            ["./My Files/demo.rs#L9C2", "https://example.org", "file:///C:/More Files/a.md"]
        );
        assert_eq!(&t.text[t.links[1].range.clone()], "site");
        check_spans(&blocks[0]);
    }

    #[test]
    fn chat_addresses_and_media() {
        let blocks = parse(
            r#"See "C:\My Files\sample.mp4", https://example.org/a(b). ![](photo.png "large") and [folder](file:///C:/Demo)"#,
        );
        let t = paragraph_text(&blocks[0]);
        assert_eq!(
            t.links.iter().map(|l| l.url.as_str()).collect::<Vec<_>>(),
            [r"C:\My Files\sample.mp4", "https://example.org/a(b)", "photo.png", "file:///C:/Demo"]
        );
        assert_eq!(t.media_titles[0].1, "large");
        check_spans(&blocks[0]);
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
