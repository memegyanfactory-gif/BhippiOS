//! A reply's markdown for the phone, parsed by the desktop's own parser
//! ([`bhippi_ui::markdown`]) and written as HTML the web app only inserts:
//! the same lists, tables, task boxes, code and links as the desktop, from
//! one parser. Every block is one element, so a streaming reply changes only
//! its last few. All text is escaped; only web and mail links become links.

use std::fmt::Write;

use bhippi_ui::markdown::{Block, ColumnAlign, ListItem, RichText, StreamingMarkdown};

/// A reply's blocks as HTML, kept while it streams in.
#[derive(Default)]
pub struct Rendered {
    stream: StreamingMarkdown,
    html: Vec<String>,
}

impl Rendered {
    /// Brings the blocks up to date with `text`; only blocks that changed
    /// are written again.
    pub fn update(&mut self, text: &str, done: bool) -> &[String] {
        if let Some(first) = self.stream.update(text, done) {
            self.html.truncate(first);
            self.html.extend(self.stream.blocks().skip(first).map(block));
        }
        self.html.truncate(self.stream.block_count());
        &self.html
    }
}

/// Markdown written as HTML blocks at once (a plan, a whole message).
pub fn blocks(text: &str) -> Vec<String> {
    bhippi_ui::markdown::parse(text).iter().map(block).collect()
}

/// One block as one element.
pub fn block(block: &Block) -> String {
    let mut out = String::new();
    write_block(&mut out, block, 0);
    out
}

fn write_block(out: &mut String, block: &Block, depth: usize) {
    match block {
        Block::Paragraph(text) => {
            out.push_str("<p>");
            rich(out, text);
            out.push_str("</p>");
        }
        Block::Heading { level, text } => {
            let level = (*level).clamp(1, 4);
            let _ = write!(out, "<h{level}>");
            rich(out, text);
            let _ = write!(out, "</h{level}>");
        }
        Block::CodeBlock { language, code } => {
            let code = code.replace('\t', "    ");
            let code = code.strip_suffix('\n').unwrap_or(&code);
            out.push_str("<div class=\"code\"><div class=\"code-head\"><span>");
            escape(out, language.as_deref().filter(|l| !l.is_empty()).unwrap_or("text"));
            out.push_str("</span><button class=\"copy\" aria-label=\"Copy the code\">Copy</button></div><pre><code>");
            escape(out, code);
            out.push_str("</code></pre></div>");
        }
        Block::List { start, items } => list(out, *start, items, depth),
        Block::Quote(blocks) => {
            out.push_str("<blockquote>");
            for b in blocks {
                write_block(out, b, depth);
            }
            out.push_str("</blockquote>");
        }
        Block::Table { alignments, header, rows } => {
            let columns = header.len().max(rows.iter().map(Vec::len).max().unwrap_or(0)).max(1);
            let align = |col: usize| match alignments.get(col) {
                Some(ColumnAlign::Center) => " class=\"c\"",
                Some(ColumnAlign::Right) => " class=\"r\"",
                _ => "",
            };
            out.push_str("<div class=\"table\"><table>");
            if !header.is_empty() {
                out.push_str("<thead><tr>");
                for col in 0..columns {
                    let _ = write!(out, "<th{}>", align(col));
                    if let Some(text) = header.get(col) {
                        rich(out, text);
                    }
                    out.push_str("</th>");
                }
                out.push_str("</tr></thead>");
            }
            out.push_str("<tbody>");
            for row in rows {
                out.push_str("<tr>");
                for col in 0..columns {
                    let _ = write!(out, "<td{}>", align(col));
                    if let Some(text) = row.get(col) {
                        rich(out, text);
                    }
                    out.push_str("</td>");
                }
                out.push_str("</tr>");
            }
            out.push_str("</tbody></table></div>");
        }
        Block::Rule => out.push_str("<hr>"),
    }
}

/// A list as the desktop draws it: a marker column (task box, number from
/// the list's start, or a bullet by depth) and the item's blocks.
fn list(out: &mut String, start: Option<u64>, items: &[ListItem], depth: usize) {
    out.push_str("<ul class=\"md-list\">");
    for (ix, item) in items.iter().enumerate() {
        out.push_str("<li><span class=\"mark\">");
        match (item.task, start) {
            (Some(checked), _) => {
                out.push_str(if checked {
                    "<span class=\"task done\" role=\"img\" aria-label=\"Done\">✓</span>"
                } else {
                    "<span class=\"task\" role=\"img\" aria-label=\"Not done\"></span>"
                });
            }
            (None, Some(start)) => {
                let _ = write!(out, "{}.", start.saturating_add(ix as u64));
            }
            (None, None) => out.push_str(match depth {
                0 => "•",
                1 => "◦",
                _ => "▪",
            }),
        }
        out.push_str("</span><div class=\"item\">");
        for b in &item.blocks {
            match b {
                Block::List { start, items } => list(out, *start, items, depth + 1),
                other => write_block(out, other, depth),
            }
        }
        out.push_str("</div></li>");
    }
    out.push_str("</ul>");
}

/// Inline text: its spans in order, each with its styles and link.
fn rich(out: &mut String, text: &RichText) {
    for span in &text.spans {
        let Some(part) = text.text.get(span.range.clone()) else { continue };
        let style = span.style;
        let url = style
            .link
            .then(|| text.links.iter().find(|l| l.range.contains(&span.range.start)))
            .flatten()
            .map(|l| l.url.as_str());
        let mut close = Vec::new();
        match url {
            Some(url) if is_web(url) => {
                out.push_str("<a href=\"");
                escape(out, url);
                out.push_str("\" target=\"_blank\" rel=\"noopener noreferrer\">");
                close.push("</a>");
            }
            // A file on the PC: looks like the desktop's link, opens nothing.
            Some(_) => {
                out.push_str("<span class=\"link\">");
                close.push("</span>");
            }
            None => {}
        }
        for (on, open, end) in [
            (style.bold, "<strong>", "</strong>"),
            (style.italic, "<em>", "</em>"),
            (style.strikethrough, "<s>", "</s>"),
            (style.code, "<code>", "</code>"),
        ] {
            if on {
                out.push_str(open);
                close.push(end);
            }
        }
        escape(out, part);
        for end in close.iter().rev() {
            out.push_str(end);
        }
    }
}

fn is_web(url: &str) -> bool {
    let lower = url.trim_start().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("mailto:")
}

/// `text` safe to put in HTML.
pub fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    escape(&mut out, text);
    out
}

fn escape(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_keep_their_numbers_nesting_and_task_boxes() {
        let html = blocks("3. one\n\n4. two\n   - inner\n     - deeper\n\n- [x] done\n- [ ] open");
        assert_eq!(html.len(), 2, "{html:?}");
        assert!(html[0].contains(">3.<") && html[0].contains(">4.<"), "{}", html[0]);
        assert!(html[0].contains("◦") && html[0].contains("▪"), "{}", html[0]);
        assert!(html[1].contains("task done") && html[1].contains("aria-label=\"Not done\""));
        assert!(!html[1].contains("[x]"));
    }

    #[test]
    fn tables_code_quotes_and_rules_are_real_elements() {
        let html = blocks(
            "| A | B |\n|:--|--:|\n| `x` | 2 |\n\n```rust\nlet a = 1;\n```\n\n> said\n\n---",
        );
        assert!(html[0].starts_with("<div class=\"table\"><table>"), "{}", html[0]);
        assert!(html[0].contains("<th class=\"r\">B</th>") && html[0].contains("<code>x</code>"));
        assert!(html[1].contains("<span>rust</span>") && html[1].contains("let a = 1;"));
        assert_eq!(html[2], "<blockquote><p>said</p></blockquote>");
        assert_eq!(html[3], "<hr>");
    }

    #[test]
    fn text_is_escaped_and_only_web_links_link() {
        let html = blocks(
            "Hi <script>x</script> ~~old~~ **b** [web](https://a.b/?q=1&r=2) [bad](javascript:alert(1)) `src/main.rs:3`",
        );
        let p = &html[0];
        assert!(!p.contains("<script>") && p.contains("&lt;script&gt;"), "{p}");
        assert!(p.contains("<s>old</s>") && p.contains("<strong>b</strong>"), "{p}");
        assert!(p.contains("href=\"https://a.b/?q=1&amp;r=2\""), "{p}");
        assert!(!p.contains("javascript:"), "{p}");
        assert!(p.contains("<span class=\"link\"><code>src/main.rs:3</code></span>"), "{p}");
    }

    #[test]
    fn a_streaming_reply_writes_again_only_what_changed() {
        let mut r = Rendered::default();
        assert_eq!(r.update("One.\n\nTw", false).len(), 2);
        let first = r.update("One.\n\nTw", false)[0].clone();
        let now = r.update("One.\n\nTwo and more\n\n- a", false).to_vec();
        assert_eq!(now[0], first);
        assert_eq!(now.len(), 3);
        assert_eq!(r.update("One.\n\nTwo and more\n\n- a", true).len(), 3);
    }
}
