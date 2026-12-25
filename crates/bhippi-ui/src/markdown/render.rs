//! Turns parsed markdown blocks into GPUI elements.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Bounds, ClipboardItem, DispatchPhase, Div, Font, FontStyle, FontWeight, Hsla,
    InteractiveText, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement, Pixels, ScrollHandle, SharedString, StrikethroughStyle, StyledText, TextRun,
    TextSystem, UnderlineStyle, Window, canvas, div, fill, point, prelude::*, px, relative, size,
};

use super::page::Piece;
use super::{Block, ColumnAlign, InlineStyle, ListItem, RichText};
use crate::theme::{RADIUS, RADIUS_SM, TEXT_META, Theme};

/// Opens a local file link inside Bhippi (see [`MarkdownStyle::on_local_link`]).
pub type LocalLinkFn = std::rc::Rc<dyn Fn(String, Option<gpui::Point<Pixels>>, &mut App)>;

/// Fonts, sizes and colors for rendered markdown.
#[derive(Clone)]
pub struct MarkdownStyle {
    pub theme: Theme,
    pub font: Font,
    pub mono: Font,
    pub font_size: Pixels,
    pub code_font_size: Pixels,
    /// Line height as a multiple of the font size.
    pub line_height: f32,
    /// Measures table cells, so each column gets the width its content needs.
    pub text_system: Arc<TextSystem>,
    /// The text is still streaming in (tables keep their columns steady).
    pub streaming: bool,
    /// Opens a link to a local file (`notes.md`, `/C:/x/plan.md`,
    /// `file:///…`) inside Bhippi; `None`: such links open with Windows.
    /// Web links always open in the browser.
    pub on_local_link: Option<LocalLinkFn>,
}

impl std::fmt::Debug for MarkdownStyle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MarkdownStyle")
            .field("font", &self.font)
            .field("mono", &self.mono)
            .field("font_size", &self.font_size)
            .field("code_font_size", &self.code_font_size)
            .field("line_height", &self.line_height)
            .finish_non_exhaustive()
    }
}

/// Renders `blocks` as a vertical stack. `id` must be unique in the window;
/// it prefixes the ids of stateful children (code blocks, links).
pub fn render_markdown<'a>(
    id: &str,
    blocks: impl IntoIterator<Item = &'a Block>,
    style: &MarkdownStyle,
) -> Div {
    let ctx = Ctx { root: id, style, color: style.theme.text.into(), weight: style.font.weight };
    container(style).gap(px(BLOCK_GAP)).children(
        blocks.into_iter().enumerate().map(|(ix, block)| ctx.block(&format!("{id}-{ix}"), block)),
    )
}

/// The space between the items of a list.
pub(super) const ITEM_GAP: f32 = 4.;

/// The space between blocks of one message.
pub const BLOCK_GAP: f32 = 12.;

/// Block `ix` of a message on its own, styled exactly as inside
/// [`render_markdown`] (callers add the [`BLOCK_GAP`] above it). Long
/// messages are shown block by block so only the visible blocks are laid out.
pub fn render_markdown_block(id: &str, ix: usize, block: &Block, style: &MarkdownStyle) -> Div {
    let ctx = Ctx { root: id, style, color: style.theme.text.into(), weight: style.font.weight };
    container(style).child(ctx.block(&format!("{id}-{ix}"), block))
}

/// One row of a page: a whole block, or a part of a long one (see
/// [`super::page`]). Parts drawn one under the other look like the block.
pub(super) fn render_piece(
    id: &str,
    piece: &Piece,
    blocks: &[Block],
    style: &MarkdownStyle,
) -> Div {
    let ctx = Ctx { root: id, style, color: style.theme.text.into(), weight: style.font.weight };
    let ix = piece.block();
    let Some(block) = blocks.get(ix) else { return div() };
    let id = format!("{id}-{ix}");
    let part = match (piece, block) {
        (Piece::Item { item, .. }, Block::List { start, items }) => match items.get(*item) {
            Some(it) => ctx.list_item(&id, *start, *item, it, 0).into_any_element(),
            None => div().into_any_element(),
        },
        (Piece::Rows { rows: part, .. }, Block::Table { alignments, header, rows }) => {
            ctx.table(&id, alignments, header, rows, part.clone())
        }
        (Piece::Code { bytes, widest, .. }, Block::CodeBlock { language, code }) => {
            let part = Some((bytes.clone(), &code[widest.clone()]));
            ctx.code_block(&id, language.as_deref(), code, part)
        }
        _ => ctx.block(&id, block),
    };
    container(style).child(part)
}

pub(crate) fn rich_line(id: &str, text: &RichText, style: &MarkdownStyle) -> AnyElement {
    Ctx { root: id, style, color: style.theme.text.into(), weight: style.font.weight }
        .rich(id, text)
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
    /// The id of the message; a selection can span its pieces.
    root: &'a str,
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
            Block::CodeBlock { language, code } => {
                self.code_block(id, language.as_deref(), code, None)
            }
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
            Block::Table { alignments, header, rows } => {
                self.table(id, alignments, header, rows, 0..rows.len())
            }
            Block::Rule => div().my(px(4.)).h(px(1.)).bg(self.theme().border).into_any_element(),
        }
    }

    /// A code block, or (`part`) some of its lines with the longest line of
    /// the whole block: every part is as wide as that one, and all of them
    /// scroll sideways together.
    fn code_block(
        &self,
        id: &str,
        language: Option<&str>,
        whole: &str,
        part: Option<(Range<usize>, &str)>,
    ) -> AnyElement {
        let theme = self.theme();
        let untabbed = |text: &str| text.replace('\t', "    ");
        let (first, last) = part
            .as_ref()
            .map_or((true, true), |(bytes, _)| (bytes.start == 0, bytes.end >= whole.len()));
        let code = match &part {
            // The line break between two parts is the break between the rows.
            Some((bytes, _)) if !last => {
                let text = &whole[bytes.clone()];
                untabbed(text.strip_suffix('\n').unwrap_or(text))
            }
            Some((bytes, _)) => untabbed(&whole[bytes.clone()]),
            None => untabbed(whole),
        };
        let code = if code.is_empty() { " ".to_string() } else { code };
        let mut scroller = div()
            .id(SharedString::from(match &part {
                Some((bytes, _)) => format!("{id}-code-{}", bytes.start),
                None => format!("{id}-code"),
            }))
            .flex()
            .flex_col()
            .items_start()
            .overflow_x_scroll()
            .px(px(14.))
            .when(last, |s| s.pb(px(12.)))
            .when(first, |s| s.pt(px(2.)));
        if part.is_some() {
            scroller = scroller.track_scroll(&shared_scroll(id));
        }
        let widest = part.as_ref().map(|(_, line)| untabbed(line));
        // Vertical wheel motion must scroll the transcript, not this block.
        scroller.style().restrict_scroll_to_axis = Some(true);

        div()
            .flex()
            .flex_col()
            .w_full()
            .bg(theme.code_bg)
            .border_l_1()
            .border_r_1()
            .when(first, |s| s.border_t_1().rounded_t(px(RADIUS)))
            .when(last, |s| s.border_b_1().rounded_b(px(RADIUS)))
            .border_color(theme.code_border)
            .overflow_hidden()
            .children(first.then(|| {
                // The language at the left, Copy at the right.
                let copy_text = untabbed(whole).trim_end_matches('\n').to_string();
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
                                crate::outside::copy(
                                    cx,
                                    ClipboardItem::new_string(copy_text.clone()),
                                );
                            }),
                    )
            }))
            .child(
                scroller.child(
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .font(self.style.mono.clone())
                        .text_size(self.style.code_font_size)
                        .line_height(relative(1.5))
                        .text_color(theme.text)
                        // No height: only makes the part as wide as the block.
                        .children(widest.map(|line| div().h(px(0.)).overflow_hidden().child(line)))
                        .child(code),
                ),
            )
            .into_any_element()
    }

    fn list(&self, id: &str, start: Option<u64>, items: &[ListItem], depth: usize) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(ITEM_GAP))
            .children(
                items
                    .iter()
                    .enumerate()
                    .map(|(ix, item)| self.list_item(id, start, ix, item, depth)),
            )
            .into_any_element()
    }

    /// Item `ix` of list `id`: its marker and its blocks.
    fn list_item(
        &self,
        id: &str,
        start: Option<u64>,
        ix: usize,
        item: &ListItem,
        depth: usize,
    ) -> Div {
        let theme = self.theme();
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
                Block::List { start, items } => self.list(&block_id, *start, items, depth + 1),
                other => self.block(&block_id, other),
            }
        });
        div()
            .flex()
            .items_start()
            .child(div().flex().flex_none().justify_end().w(px(22.)).pr(px(8.)).child(marker))
            .child(div().flex().flex_col().gap(px(4.)).flex_1().min_w_0().children(content))
    }

    /// A table laid out like an HTML auto table: each column is as wide as
    /// its longest line (up to [`MAX_COLUMN`], longer cells wrap); when the
    /// columns do not fit they shrink towards their longest word, and past
    /// that the table scrolls sideways (wheel with Shift, a trackpad, or the
    /// bar along its bottom). Cells clip what still does not fit, so text
    /// never runs into a neighbour or past the border.
    ///
    /// The widths are worked out here, from the room the table had at the
    /// last paint, and given to every cell as fixed widths (the same in
    /// every row, so the header lines up with the body): a flex layout
    /// inside the sideways scroller measured row heights at another width
    /// than it drew them, which cut the last rows off.
    fn table(
        &self,
        id: &str,
        alignments: &[ColumnAlign],
        header: &[RichText],
        rows: &[Vec<RichText>],
        part: Range<usize>,
    ) -> AnyElement {
        let theme = self.theme();
        // A long table is drawn in parts: the first has the header, the last
        // the scrollbar, and all share the widths and the scroll position.
        let (first, last) = (part.start == 0, part.end >= rows.len());
        let columns = header.len().max(rows.iter().map(Vec::len).max().unwrap_or(0)).max(1);
        let text_size = self.style.font_size * 0.93;
        let layout = self.table_layout(id, columns, header, rows, text_size);
        let natural: f32 = layout.widths.iter().map(|w| w.max).sum();
        let room = layout.room.unwrap_or(natural);
        let fitted = fit_columns(&layout.widths, room);
        let inner: f32 = fitted.iter().sum();
        let row = |row_id: String, cells: &[RichText], ctx: Ctx, is_header: bool| {
            div()
                .flex()
                .w(px(inner))
                .when(!is_header, |row| row.border_t_1().border_color(theme.border))
                .when(is_header, |row| row.bg(theme.code_bg))
                .children((0..columns).map(|col| {
                    let align = alignments.get(col).copied().unwrap_or(ColumnAlign::Left);
                    let cell = div()
                        .flex_none()
                        .w(px(fitted.get(col).copied().unwrap_or(0.)))
                        .overflow_hidden()
                        .px(px(CELL_PAD_X))
                        .py(px(6.))
                        .when(col > 0, |cell| cell.border_l_1().border_color(theme.border))
                        .when(align == ColumnAlign::Center, |cell| cell.text_center())
                        .when(align == ColumnAlign::Right, |cell| cell.text_right());
                    match cells.get(col) {
                        Some(text) => cell.child(ctx.rich(&format!("{row_id}-{col}"), text)),
                        None => cell,
                    }
                }))
        };
        let header_ctx = Ctx { weight: FontWeight::SEMIBOLD, ..*self };
        let mut scroller = div()
            .id(SharedString::from(format!("{id}-scroll-{}", part.start)))
            .track_scroll(&layout.scroll)
            .overflow_x_scroll()
            .w_full();
        // Vertical wheel motion must scroll the transcript, not this table.
        scroller.style().restrict_scroll_to_axis = Some(true);
        let table = div()
            .relative()
            .w(px(inner.min(room) + 2.))
            .max_w_full()
            .border_l_1()
            .border_r_1()
            .when(first, |s| s.border_t_1().rounded_t(px(RADIUS)))
            .when(last, |s| s.border_b_1().rounded_b(px(RADIUS)))
            .border_color(theme.border)
            .overflow_hidden()
            .text_size(text_size)
            .child(
                scroller.child(
                    div()
                        .flex()
                        .flex_col()
                        .w(px(inner))
                        .when(first && !header.is_empty(), |table| {
                            table.child(row(format!("{id}-h"), header, header_ctx, true))
                        })
                        .children(rows.iter().enumerate().take(part.end).skip(part.start).map(
                            |(ix, cells)| {
                                // The row still being typed shows a half-typed
                                // link as its label: its raw URL, wrapped in a
                                // narrow column, made the row tall for a moment.
                                if self.style.streaming && ix + 1 == rows.len() {
                                    let typed: Vec<RichText> =
                                        cells.iter().map(without_raw_link).collect();
                                    row(format!("{id}-r{ix}"), &typed, *self, false)
                                } else {
                                    row(format!("{id}-r{ix}"), cells, *self, false)
                                }
                            },
                        )),
                ),
            )
            .children(last.then(|| table_scrollbar(id, layout.scroll, theme.text_faint.into())));
        // The width the table may use is noted at paint for the next frame
        // (a change draws the view once more).
        div().relative().w_full().child(room_probe(id)).child(table).into_any_element()
    }

    /// The table's scroll handle and column widths, measured once per
    /// content change. While a table streams in its columns only widen, so
    /// a cell still being typed never makes its neighbours jump back and forth.
    fn table_layout(
        &self,
        id: &str,
        columns: usize,
        header: &[RichText],
        rows: &[Vec<RichText>],
        text_size: Pixels,
    ) -> TableLayout {
        let streaming = self.style.streaming;
        // While a reply streams, its last row is still being typed and may
        // hold raw markdown for a moment: half a link ("[Krea collection](https:/")
        // is far longer than the link it becomes. That row is measured
        // without it, so a column never widens for text that then shrinks.
        let typed: Option<Vec<RichText>> = match rows.last() {
            Some(last) if streaming => Some(last.iter().map(without_raw_link).collect()),
            _ => None,
        };
        let finished = if typed.is_some() { &rows[..rows.len() - 1] } else { rows };
        let len =
            header.iter().chain(rows.iter().flatten()).map(|c| c.text.len() + 1).sum::<usize>()
                + rows.len();
        TABLES.with_borrow_mut(|tables| {
            if tables.len() >= TABLES_KEPT && !tables.contains_key(id) {
                tables.clear();
            }
            let state = tables.entry(id.to_string()).or_default();
            let fresh = match &state.memo {
                Some(memo)
                    if memo.len == len
                        && memo.widths.len() == columns
                        && memo.streaming == streaming =>
                {
                    None
                }
                _ => Some(self.measure_columns(
                    columns,
                    header,
                    finished.iter().map(Vec::as_slice).chain(typed.as_deref()),
                    text_size,
                )),
            };
            if let Some(mut widths) = fresh {
                // Streaming, columns only widen; the finished table is
                // measured exactly once more.
                if let Some(memo) = &state.memo
                    && streaming
                    && memo.widths.len() == columns
                {
                    for (width, old) in widths.iter_mut().zip(&memo.widths) {
                        width.min = width.min.max(old.min);
                        width.max = width.max.max(old.max);
                    }
                }
                state.memo = Some(TableMemo { widths, len, streaming });
            }
            let widths = state.memo.as_ref().map(|m| m.widths.clone()).unwrap_or_default();
            TableLayout {
                scroll: state.scroll.clone(),
                widths,
                room: state.room.or_else(|| LAST_ROOM.get()),
            }
        })
    }

    /// Each column's longest word and longest line, padding included.
    fn measure_columns<'a>(
        &self,
        columns: usize,
        header: &'a [RichText],
        rows: impl Iterator<Item = &'a [RichText]>,
        text_size: Pixels,
    ) -> Vec<ColumnWidth> {
        let mut widths = vec![ColumnWidth::default(); columns];
        let lines = std::iter::once((header, FontWeight::SEMIBOLD))
            .chain(rows.map(|row| (row, self.weight)));
        for (cells, weight) in lines {
            for (width, cell) in widths.iter_mut().zip(cells) {
                let (word, line) = self.text_widths(cell, text_size, weight);
                width.min = width.min.max(word.min(MAX_COLUMN));
                width.max = width.max.max(line.min(MAX_COLUMN));
            }
        }
        // Rounding and glyphs from fallback fonts (emoji) get a little slack.
        let pad = 2. * CELL_PAD_X + 1. + 4.;
        for width in &mut widths {
            width.max = width.max.max(width.min) + pad;
            width.min += pad;
        }
        widths
    }

    /// The widths of `text`'s longest word and of its whole line.
    fn text_widths(&self, text: &RichText, text_size: Pixels, weight: FontWeight) -> (f32, f32) {
        let system = &self.style.text_system;
        let (mut line, mut word, mut longest) = (0f32, 0f32, 0f32);
        for span in &text.spans {
            let InlineStyle { bold, italic, code, .. } = span.style;
            let mut font = if code { self.style.mono.clone() } else { self.style.font.clone() };
            font.weight = if bold { FontWeight::BOLD } else { weight };
            if italic {
                font.style = FontStyle::Italic;
            }
            let font_id = system.resolve_font(&font);
            let Some(part) = text.text.get(span.range.clone()) else { continue };
            for ch in part.chars() {
                let advance = system
                    .advance(font_id, text_size, ch)
                    .map_or(f32::from(text_size) * 0.6, |a| f32::from(a.width));
                line += advance;
                if ch.is_whitespace() {
                    longest = longest.max(word);
                    word = 0.;
                } else {
                    word += advance;
                }
            }
        }
        (longest.max(word), line)
    }

    /// Styled text; links are clickable and open in the browser. The text
    /// can be selected and copied with the mouse (see [`super::select`]).
    fn rich(&self, id: &str, text: &RichText) -> AnyElement {
        let text_id = SharedString::from(format!("{id}-text"));
        let mut runs = self.runs(text);
        if let Some(range) = super::select::range_of(self.root, &text_id, &text.text) {
            runs = highlight(runs, range, self.theme().selection.into());
        }
        let styled = StyledText::new(text.text.clone()).with_runs(runs);
        let layout = styled.layout().clone();
        let content = SharedString::from(text.text.clone());
        let listen_layout = layout.clone();
        let listen_id = text_id.clone();
        let root = SharedString::from(self.root.to_string());
        let listener = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                super::select::listen(root, listen_id, content, listen_layout, bounds, window);
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let wrap = div().relative().min_w_0().cursor_text();
        let menu = self.text_menu(&text_id);
        let menu_root = SharedString::from(self.root.to_string());
        let menu_text = content_for_menu(text);
        let menu_id = text_id.clone();
        let menu_layout = layout.clone();
        let on_local = self.style.on_local_link.clone();
        let files: Vec<_> = text
            .links
            .iter()
            .filter(|link| is_local_link(&link.url))
            .map(|link| (link.range.clone(), link.url.clone()))
            .collect();
        // A right-click on a file link opens the file menu; elsewhere it
        // opens Copy / Select all for the chat text.
        let on_right = move |event: &MouseDownEvent, window: &mut Window, cx: &mut App| {
            let ix = match menu_layout.index_for_position(event.position) {
                Ok(ix) | Err(ix) => ix,
            };
            if let Some(open) = &on_local
                && let Ok(exact) = menu_layout.index_for_position(event.position)
                && let Some((_, url)) = files.iter().find(|(range, _)| range.contains(&exact))
            {
                cx.stop_propagation();
                open(url.clone(), Some(event.position), cx);
                return;
            }
            cx.stop_propagation();
            super::select::open_menu(&menu_root, &menu_id, &menu_text, ix, event.position);
            window.refresh();
        };
        let wrap = wrap.on_mouse_down(MouseButton::Right, on_right).children(menu);
        if text.links.is_empty() {
            return wrap.child(styled).child(listener).into_any_element();
        }
        let ranges = text.links.iter().map(|link| link.range.clone()).collect();
        let urls: Vec<String> = text.links.iter().map(|link| link.url.clone()).collect();
        let local = self.style.on_local_link.clone();
        let interactive =
            InteractiveText::new(text_id, styled).on_click(ranges, move |ix, _, cx: &mut App| {
                // A drag that selected text is not a click on the link.
                if super::select::selected_text().is_some() {
                    return;
                }
                let Some(url) = urls.get(ix) else { return };
                if is_openable(url) {
                    crate::outside::open_url(cx, url);
                } else if is_local_link(url) {
                    match &local {
                        Some(open) => open(url.clone(), None, cx),
                        None => crate::outside::open_url(cx, url),
                    }
                }
            });
        wrap.child(interactive).child(listener).into_any_element()
    }

    /// The Copy / Select all menu of the text piece `id`, when it is open.
    fn text_menu(&self, id: &SharedString) -> Option<AnyElement> {
        let at = super::select::menu_at(id)?;
        let theme = self.theme();
        let root = self.root.to_string();
        let menu = crate::kit::popover("markdown-text-menu", theme)
            .min_w(px(180.))
            .child(
                crate::kit::menu_row(
                    "markdown-text-menu-copy",
                    Some(crate::icons::Icon::Copy),
                    "Copy",
                    Some(copy_keys()),
                    false,
                    theme,
                )
                .on_click(|_, window, cx| {
                    super::select::copy(cx);
                    super::select::close_menu();
                    window.refresh();
                }),
            )
            .child(
                crate::kit::menu_row(
                    "markdown-text-menu-all",
                    Some(crate::icons::Icon::Marquee),
                    "Select all",
                    None,
                    false,
                    theme,
                )
                .on_click(move |_, window, _| {
                    super::select::select_all(&root);
                    super::select::close_menu();
                    window.refresh();
                }),
            )
            // A press on the menu must not reach the text under it: that
            // would drop the selection before Copy runs.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(|_, window, _| {
                super::select::close_menu();
                window.refresh();
            });
        let place = gpui::anchored().position(at).snap_to_window_with_margin(px(8.)).child(menu);
        Some(crate::layer(place).with_priority(2).into_any_element())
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

/// `runs` with the selected `range` drawn on a `color` background.
fn highlight(runs: Vec<TextRun>, range: Range<usize>, color: Hsla) -> Vec<TextRun> {
    let mut out = Vec::with_capacity(runs.len() + 2);
    let mut at = 0;
    for run in runs {
        let (start, end) = (at, at + run.len);
        at = end;
        // The parts of this run before, inside and after the selection.
        let cuts = [start, range.start.clamp(start, end), range.end.clamp(start, end), end];
        for (i, pair) in cuts.windows(2).enumerate() {
            let len = pair[1] - pair[0];
            if len == 0 {
                continue;
            }
            let mut part = TextRun { len, ..run.clone() };
            if i == 1 {
                part.background_color = Some(color);
            }
            out.push(part);
        }
    }
    out
}

/// The widest a column grows for its longest line; longer cells wrap.
const MAX_COLUMN: f32 = 420.;
/// A table cell's padding left and right.
const CELL_PAD_X: f32 = 10.;
/// Tables whose widths and scroll position are remembered (all of them are
/// let go when there are more).
const TABLES_KEPT: usize = 256;

/// A column's width at its longest word (`min`) and its longest line (`max`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct ColumnWidth {
    min: f32,
    max: f32,
}

struct TableMemo {
    widths: Vec<ColumnWidth>,
    /// The size of the content the widths were measured from.
    len: usize,
    /// Measured while the reply streamed.
    streaming: bool,
}

#[derive(Default)]
struct TableState {
    scroll: ScrollHandle,
    memo: Option<TableMemo>,
    /// Where on the scrollbar's thumb a drag grabbed it.
    drag: Option<f32>,
    /// The width the table could use at the last paint (inside its border).
    room: Option<f32>,
}

/// What [`Ctx::table`] needs from the remembered state.
struct TableLayout {
    scroll: ScrollHandle,
    widths: Vec<ColumnWidth>,
    room: Option<f32>,
}

/// A cell still being typed, without a link's raw tail: "[label](https://exa"
/// is measured as "label" (what it becomes once its `)` arrives).
fn without_raw_link(cell: &RichText) -> RichText {
    let Some(tail) = cell.text.find("](") else { return cell.clone() };
    let head = &cell.text[..tail];
    let text = match head.rfind('[') {
        Some(open) => format!("{}{}", &head[..open], &head[open + 1..]),
        None => head.to_string(),
    };
    let spans = if text.is_empty() {
        Vec::new()
    } else {
        vec![super::Span { range: 0..text.len(), style: InlineStyle::default() }]
    };
    RichText { text, spans, ..Default::default() }
}

/// Each column's width in `room`: its longest line when all fit; else
/// every column gives up the same share of its slack (longest line minus
/// longest word), down to its longest word (past that the table scrolls).
fn fit_columns(widths: &[ColumnWidth], room: f32) -> Vec<f32> {
    let natural: f32 = widths.iter().map(|w| w.max).sum();
    let least: f32 = widths.iter().map(|w| w.min).sum();
    if room >= natural {
        return widths.iter().map(|w| w.max).collect();
    }
    if room <= least || natural - least < 0.5 {
        return widths.iter().map(|w| w.min).collect();
    }
    let share = (room - least) / (natural - least);
    widths.iter().map(|w| (w.min + (w.max - w.min) * share).floor()).collect()
}

/// Notes the width its parent gives the table. When it changed since the
/// last paint, the view drawing it renders once more with the new width.
fn room_probe(id: &str) -> impl IntoElement {
    let id = id.to_string();
    canvas(
        move |bounds, window, _| {
            // Inside the table's 1 px border on each side.
            let room = (f32::from(bounds.size.width) - 2.).max(0.);
            let changed = TABLES.with_borrow_mut(|tables| {
                let Some(table) = tables.get_mut(&id) else { return false };
                let changed = table.room.is_none_or(|old| (old - room).abs() > 0.5);
                table.room = Some(room);
                LAST_ROOM.set(Some(room));
                changed
            });
            if changed {
                window.request_animation_frame();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

thread_local! {
    /// Per table id: its scroll position and measured columns.
    static TABLES: RefCell<HashMap<String, TableState>> = RefCell::new(HashMap::new());
    /// The room the last table had: the first guess for a new one (the
    /// next paint corrects it).
    static LAST_ROOM: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
}

/// The sideways scroll position shared by the parts of long block `id`.
fn shared_scroll(id: &str) -> ScrollHandle {
    TABLES.with_borrow_mut(|tables| {
        if tables.len() >= TABLES_KEPT && !tables.contains_key(id) {
            tables.clear();
        }
        tables.entry(id.to_string()).or_default().scroll.clone()
    })
}

/// Height of the zone along a table's bottom that grabs its scrollbar.
const BAR_ZONE: f32 = 10.;

/// A thin bar along the bottom of a table that scrolls sideways, drawn
/// only while the table is wider than its space. Drag it to scroll.
fn table_scrollbar(id: &str, scroll: ScrollHandle, color: Hsla) -> impl IntoElement {
    let id = id.to_string();
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let Some(bar) = BarGeometry::new(bounds, &scroll) else { return };
            window.paint_quad(fill(bar.thumb_bounds(), color.opacity(0.45)).corner_radii(px(2.)));
            let zone = Bounds::from_corners(
                point(bounds.left(), bounds.bottom() - px(BAR_ZONE)),
                bounds.bottom_right(),
            );
            let (down_id, down_scroll) = (id.clone(), scroll.clone());
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble
                    || event.button != MouseButton::Left
                    || !zone.contains(&event.position)
                {
                    return;
                }
                let x = f32::from(event.position.x);
                let on_thumb = (bar.thumb_x..=bar.thumb_x + bar.thumb).contains(&x);
                let grab = if on_thumb { x - bar.thumb_x } else { bar.thumb / 2. };
                set_drag(&down_id, Some(grab));
                bar.scroll_to(&down_scroll, x - grab);
                cx.stop_propagation();
                window.refresh();
            });
            let (move_id, move_scroll) = (id.clone(), scroll.clone());
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, _| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let Some(grab) = drag_of(&move_id) else { return };
                if event.pressed_button != Some(MouseButton::Left) {
                    set_drag(&move_id, None);
                    return;
                }
                bar.scroll_to(&move_scroll, f32::from(event.position.x) - grab);
                window.refresh();
            });
            let up_id = id.clone();
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, _| {
                if phase == DispatchPhase::Bubble {
                    set_drag(&up_id, None);
                }
            });
        },
    )
    .absolute()
    .left_0()
    .right_0()
    .bottom_0()
    .h(px(BAR_ZONE))
}

fn drag_of(id: &str) -> Option<f32> {
    TABLES.with_borrow(|tables| tables.get(id).and_then(|t| t.drag))
}

fn set_drag(id: &str, drag: Option<f32>) {
    TABLES.with_borrow_mut(|tables| {
        if let Some(table) = tables.get_mut(id) {
            table.drag = drag;
        }
    });
}

/// Where a table's scrollbar thumb sits, in window pixels.
#[derive(Debug, Clone, Copy)]
struct BarGeometry {
    track_left: f32,
    room: f32,
    thumb: f32,
    thumb_x: f32,
    bottom: f32,
    max: f32,
}

impl BarGeometry {
    fn new(bounds: Bounds<Pixels>, scroll: &ScrollHandle) -> Option<Self> {
        let max = f32::from(scroll.max_offset().width);
        if max <= 0.5 {
            return None;
        }
        let track = f32::from(bounds.size.width) - 4.;
        let view = f32::from(scroll.bounds().size.width).max(1.);
        let thumb = (track * view / (view + max)).clamp(24_f32.min(track), track);
        let room = (track - thumb).max(1.);
        let at = (-f32::from(scroll.offset().x) / max).clamp(0., 1.);
        let track_left = f32::from(bounds.left()) + 2.;
        Some(Self {
            track_left,
            room,
            thumb,
            thumb_x: track_left + room * at,
            bottom: f32::from(bounds.bottom()),
            max,
        })
    }

    fn thumb_bounds(&self) -> Bounds<Pixels> {
        Bounds::new(point(px(self.thumb_x), px(self.bottom - 6.)), size(px(self.thumb), px(4.)))
    }

    /// Scrolls so the thumb's left edge is at window x `left`.
    fn scroll_to(&self, scroll: &ScrollHandle, left: f32) {
        let at = ((left - self.track_left) / self.room).clamp(0., 1.);
        let y = scroll.offset().y;
        scroll.set_offset(point(px(-at * self.max), y));
    }
}

fn is_openable(url: &str) -> bool {
    ["https://", "http://", "mailto:"]
        .iter()
        .any(|scheme| url.get(..scheme.len()).is_some_and(|p| p.eq_ignore_ascii_case(scheme)))
}

/// A link to a file on this PC: `file:` URLs and plain paths (`notes.md`,
/// `src/main.rs:14`, `/C:/x`, `C:\x`); not web links, `#anchors` or other
/// schemes (`vscode:`, `ftp:`).
pub fn is_local_link(url: &str) -> bool {
    let url = url.trim();
    if url.is_empty() || url.starts_with('#') || is_openable(url) {
        return false;
    }
    if url.to_ascii_lowercase().starts_with("file:") {
        return true;
    }
    // "C:\x" / "C:/x" have a colon too: a scheme is letters then ':' then not a slash or drive.
    let b = url.as_bytes();
    let drive = b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':';
    // A scheme (`vscode:`, `ftp:`): letters, then ':' not followed by a digit (`a.rs:14`).
    let scheme = url.find(':').is_some_and(|at| {
        !drive
            && url[..at]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-' || c == '.')
            && !url[at + 1..].chars().next().is_some_and(|c| c.is_ascii_digit())
    });
    !scheme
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

/// The text of a piece, shared cheaply with its handlers.
fn content_for_menu(text: &RichText) -> SharedString {
    SharedString::from(text.text.clone())
}

/// The copy shortcut as this platform writes it.
fn copy_keys() -> SharedString {
    if cfg!(target_os = "macos") { "Cmd+C".into() } else { "Ctrl+C".into() }
}

#[cfg(test)]
mod tests {
    use super::{ColumnWidth, fit_columns, without_raw_link};
    use crate::markdown::RichText;

    #[test]
    fn a_half_typed_link_is_measured_as_its_label() {
        let typed = RichText { text: "[Krea collection](https://exa".into(), ..Default::default() };
        assert_eq!(without_raw_link(&typed).text, "Krea collection");
        let plain = RichText { text: "Civitai".into(), ..Default::default() };
        assert_eq!(without_raw_link(&plain), plain);
    }

    fn cols() -> Vec<ColumnWidth> {
        vec![
            ColumnWidth { min: 60., max: 120. },
            ColumnWidth { min: 300., max: 300. },
            ColumnWidth { min: 80., max: 280. },
        ]
    }

    #[test]
    fn columns_keep_their_longest_line_when_they_fit() {
        assert_eq!(fit_columns(&cols(), 1000.), vec![120., 300., 280.]);
    }

    #[test]
    fn columns_share_the_shortfall_by_their_slack() {
        // 700 natural, 440 least: 130 of 260 slack is left, half of each.
        assert_eq!(fit_columns(&cols(), 570.), vec![90., 300., 180.]);
    }

    #[test]
    fn columns_stop_at_their_longest_word_and_the_table_scrolls() {
        let fitted = fit_columns(&cols(), 200.);
        assert_eq!(fitted, vec![60., 300., 80.]);
        assert!(fitted.iter().sum::<f32>() > 200.);
    }
}

#[cfg(test)]
mod local_link_tests {
    use super::is_local_link;

    #[test]
    fn local_files_are_told_from_web_links() {
        for local in [
            "youtube_improvement_plan.md",
            "docs/plan.md",
            "src/main.rs:14",
            "/C:/Users/aayus/.gemini/plan.md",
            "C:/Users/aayus/plan.md",
            "C:\\Users\\aayus\\plan.md",
            "file:///C:/Users/aayus/plan.md",
            "FILE:///C:/x.md",
            "../notes.md",
        ] {
            assert!(is_local_link(local), "{local}");
        }
        for other in
            ["https://x.dev", "http://x", "mailto:a@b.c", "#top", "vscode:open", "ftp://x", ""]
        {
            assert!(!is_local_link(other), "{other}");
        }
    }
}
