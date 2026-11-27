//! Turns parsed markdown blocks into GPUI elements.

use gpui::{
    AnyElement, App, ClipboardItem, Div, Font, FontStyle, FontWeight, Hsla, InteractiveText,
    IntoElement, ParentElement, Pixels, SharedString, StrikethroughStyle, StyledText, TextRun,
    UnderlineStyle, div, prelude::*, px, relative,
};

use super::{Block, ColumnAlign, InlineStyle, ListItem, RichText};
use crate::theme::{RADIUS, RADIUS_SM, TEXT_META, Theme};

/// Fonts, sizes and colors for rendered markdown.
#[derive(Debug, Clone)]
pub struct MarkdownStyle {
    pub theme: Theme,
    pub font: Font,
    pub mono: Font,
    pub font_size: Pixels,
    pub code_font_size: Pixels,
    /// Line height as a multiple of the font size.
    pub line_height: f32,
}

/// Renders `blocks` as a vertical stack. `id` must be unique in the window;
/// it prefixes the ids of stateful children (code blocks, links).
pub fn render_markdown<'a>(
    id: &str,
    blocks: impl IntoIterator<Item = &'a Block>,
    style: &MarkdownStyle,
) -> Div {
    let ctx = Ctx { style, color: style.theme.text.into(), weight: style.font.weight };
    container(style).gap(px(BLOCK_GAP)).children(
        blocks.into_iter().enumerate().map(|(ix, block)| ctx.block(&format!("{id}-{ix}"), block)),
    )
}

/// The space between blocks of one message.
pub const BLOCK_GAP: f32 = 12.;

/// Block `ix` of a message on its own, styled exactly as inside
/// [`render_markdown`] (callers add the [`BLOCK_GAP`] above it). Long
/// messages are shown block by block so only the visible blocks are laid out.
pub fn render_markdown_block(id: &str, ix: usize, block: &Block, style: &MarkdownStyle) -> Div {
    let ctx = Ctx { style, color: style.theme.text.into(), weight: style.font.weight };
    container(style).child(ctx.block(&format!("{id}-{ix}"), block))
}

fn container(style: &MarkdownStyle) -> Div {
    div()
        .flex()
        .flex_col()
        .w_full()
        .min_w_0()
        .font(style.font.clone())
        .text_size(style.font_size)
        .line_height(relative(style.line_height))
        .text_color(style.theme.text)
}

#[derive(Clone, Copy)]
struct Ctx<'a> {
    style: &'a MarkdownStyle,
    color: Hsla,
    weight: FontWeight,
}

impl Ctx<'_> {
    fn theme(&self) -> &Theme {
        &self.style.theme
    }

    fn block(&self, id: &str, block: &Block) -> AnyElement {
        match block {
            Block::Paragraph(text) => div().child(self.rich(id, text)).into_any_element(),
            Block::Heading { level, text } => {
                let (scale, top) = match level {
                    1 => (1.4, 6.),
                    2 => (1.22, 4.),
                    3 => (1.08, 2.),
                    _ => (1.0, 0.),
                };
                let heading = Ctx { weight: FontWeight::SEMIBOLD, ..*self };
                div()
                    .pt(px(top))
                    .text_size(self.style.font_size * scale)
                    .line_height(relative(1.3))
                    .child(heading.rich(id, text))
                    .into_any_element()
            }
            Block::CodeBlock { language, code } => self.code_block(id, language.as_deref(), code),
            Block::List { start, items } => self.list(id, *start, items, 0),
            Block::Quote(blocks) => {
                let quoted = Ctx { color: self.theme().text_muted.into(), ..*self };
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .pl(px(14.))
                    .border_l(px(3.))
                    .border_color(self.theme().border)
                    .children(
                        blocks
                            .iter()
                            .enumerate()
                            .map(|(ix, block)| quoted.block(&format!("{id}-{ix}"), block)),
                    )
                    .into_any_element()
            }
            Block::Table { alignments, header, rows } => self.table(id, alignments, header, rows),
            Block::Rule => div().my(px(4.)).h(px(1.)).bg(self.theme().border).into_any_element(),
        }
    }

    fn code_block(&self, id: &str, language: Option<&str>, code: &str) -> AnyElement {
        let theme = self.theme();
        let code = code.replace('\t', "    ");
        let code = if code.is_empty() { " ".to_string() } else { code };
        let mut scroller = div()
            .id(SharedString::from(format!("{id}-code")))
            .flex()
            .flex_col()
            .items_start()
            .overflow_x_scroll()
            .px(px(14.))
            .pb(px(12.))
            .pt(px(2.));
        // Vertical wheel motion must scroll the transcript, not this block.
        scroller.style().restrict_scroll_to_axis = Some(true);

        div()
            .flex()
            .flex_col()
            .w_full()
            .rounded(px(RADIUS))
            .bg(theme.code_bg)
            .border_1()
            .border_color(theme.code_border)
            .overflow_hidden()
            .child({
                // The language at the left, Copy at the right.
                let copy_text = code.trim_end_matches('\n').to_string();
                let (faint, hover_text, hover_bg) = (theme.text_faint, theme.text, theme.bg_hover);
                div()
                    .flex()
                    .items_center()
                    .pl(px(14.))
                    .pr(px(6.))
                    .pt(px(4.))
                    .font(self.style.font.clone())
                    .text_size(px(TEXT_META))
                    .line_height(relative(1.4))
                    .text_color(theme.text_faint)
                    .child(
                        div()
                            .flex_1()
                            .child(SharedString::from(language.unwrap_or("text").to_string())),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("{id}-copy")))
                            .flex_none()
                            .px(px(8.))
                            .py(px(2.))
                            .rounded(px(RADIUS_SM))
                            .text_color(faint)
                            .cursor_pointer()
                            .hover(move |s| s.text_color(hover_text).bg(hover_bg))
                            .child("Copy")
                            .on_click(move |_, _, cx: &mut App| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copy_text.clone()));
                            }),
                    )
            })
            .child(
                scroller.child(
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .font(self.style.mono.clone())
                        .text_size(self.style.code_font_size)
                        .line_height(relative(1.5))
                        .text_color(theme.text)
                        .child(code),
                ),
            )
            .into_any_element()
    }

    fn list(&self, id: &str, start: Option<u64>, items: &[ListItem], depth: usize) -> AnyElement {
        let theme = self.theme();
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .children(items.iter().enumerate().map(|(ix, item)| {
                let item_id = format!("{id}-{ix}");
                let marker = match (item.task, start) {
                    (Some(checked), _) => task_box(checked, theme).into_any_element(),
                    (None, Some(start)) => div()
                        .text_color(theme.text_muted)
                        .child(format!("{}.", start.saturating_add(ix as u64)))
                        .into_any_element(),
                    (None, None) => div()
                        .text_color(theme.text_muted)
                        .child(match depth {
                            0 => "•",
                            1 => "◦",
                            _ => "▪",
                        })
                        .into_any_element(),
                };
                let content = item.blocks.iter().enumerate().map(|(block_ix, block)| {
                    let block_id = format!("{item_id}-{block_ix}");
                    match block {
                        Block::List { start, items } => {
                            self.list(&block_id, *start, items, depth + 1)
                        }
                        other => self.block(&block_id, other),
                    }
                });
                div()
                    .flex()
                    .items_start()
                    .child(
                        div().flex().flex_none().justify_end().w(px(22.)).pr(px(8.)).child(marker),
                    )
                    .child(div().flex().flex_col().gap(px(4.)).flex_1().min_w_0().children(content))
            }))
            .into_any_element()
    }

    fn table(
        &self,
        id: &str,
        alignments: &[ColumnAlign],
        header: &[RichText],
        rows: &[Vec<RichText>],
    ) -> AnyElement {
        let theme = self.theme();
        let columns = header.len().max(rows.iter().map(Vec::len).max().unwrap_or(0)).max(1);
        let row = |row_id: String, cells: &[RichText], ctx: Ctx, is_header: bool| {
            div()
                .flex()
                .w_full()
                .when(!is_header, |row| row.border_t_1().border_color(theme.border))
                .when(is_header, |row| row.bg(theme.code_bg))
                .children((0..columns).map(|col| {
                    let align = alignments.get(col).copied().unwrap_or(ColumnAlign::Left);
                    let cell = div()
                        .flex()
                        .flex_1()
                        .flex_basis(px(0.))
                        .min_w_0()
                        .px(px(10.))
                        .py(px(6.))
                        .when(col > 0, |cell| cell.border_l_1().border_color(theme.border))
                        .when(align == ColumnAlign::Center, |cell| cell.justify_center())
                        .when(align == ColumnAlign::Right, |cell| cell.justify_end());
                    match cells.get(col) {
                        Some(text) => cell.child(ctx.rich(&format!("{row_id}-{col}"), text)),
                        None => cell,
                    }
                }))
        };
        let header_ctx = Ctx { weight: FontWeight::SEMIBOLD, ..*self };
        div()
            .flex()
            .flex_col()
            .w_full()
            .rounded(px(RADIUS))
            .border_1()
            .border_color(theme.border)
            .overflow_hidden()
            .text_size(self.style.font_size * 0.93)
            .when(!header.is_empty(), |table| {
                table.child(row(format!("{id}-h"), header, header_ctx, true))
            })
            .children(
                rows.iter()
                    .enumerate()
                    .map(|(ix, cells)| row(format!("{id}-r{ix}"), cells, *self, false)),
            )
            .into_any_element()
    }

    /// Styled text; links are clickable and open in the browser.
    fn rich(&self, id: &str, text: &RichText) -> AnyElement {
        let runs = self.runs(text);
        let styled = StyledText::new(text.text.clone()).with_runs(runs);
        if text.links.is_empty() {
            return styled.into_any_element();
        }
        let ranges = text.links.iter().map(|link| link.range.clone()).collect();
        let urls: Vec<String> = text.links.iter().map(|link| link.url.clone()).collect();
        InteractiveText::new(SharedString::from(format!("{id}-text")), styled)
            .on_click(ranges, move |ix, _, cx: &mut App| {
                if let Some(url) = urls.get(ix).filter(|url| is_openable(url)) {
                    cx.open_url(url);
                }
            })
            .into_any_element()
    }

    fn runs(&self, text: &RichText) -> Vec<TextRun> {
        let theme = self.theme();
        text.spans
            .iter()
            .map(|span| {
                let InlineStyle { bold, italic, strikethrough, code, link } = span.style;
                let mut font = if code { self.style.mono.clone() } else { self.style.font.clone() };
                font.weight = if bold { FontWeight::BOLD } else { self.weight };
                if italic {
                    font.style = FontStyle::Italic;
                }
                let color: Hsla = if link { theme.link.into() } else { self.color };
                TextRun {
                    len: span.range.len(),
                    font,
                    color,
                    background_color: code.then(|| theme.code_bg.into()),
                    underline: link.then_some(UnderlineStyle {
                        thickness: px(1.),
                        color: Some(color.opacity(0.5)),
                        wavy: false,
                    }),
                    strikethrough: strikethrough
                        .then_some(StrikethroughStyle { thickness: px(1.), color: Some(color) }),
                }
            })
            .collect()
    }
}

fn is_openable(url: &str) -> bool {
    ["https://", "http://", "mailto:"].iter().any(|scheme| url.starts_with(scheme))
}

fn task_box(checked: bool, theme: &Theme) -> impl IntoElement {
    div()
        .mt(px(4.))
        .flex()
        .items_center()
        .justify_center()
        .size(px(14.))
        .rounded(px(4.))
        .border_1()
        .text_size(px(10.))
        .line_height(px(14.))
        .when(checked, |b| b.bg(theme.accent).border_color(theme.accent).text_color(theme.bg))
        .when(!checked, |b| b.border_color(theme.text_faint))
        .when(checked, |b| b.child("✓"))
}
