//! A whole Markdown document as a scrolling page that builds only the
//! blocks on screen.
//!
//! [`render_markdown`](super::render_markdown) lays out every block on every
//! frame, which is right for a chat message and far too slow for a long file:
//! a 2,000-line plan took 400 to 700 ms per frame. Here the blocks are rows
//! of a list, so a frame costs what is in view however long the file is.
//!
//! One block can be as long as a whole file too (a checklist, a table of 300
//! rows, a log in a code block), so those are cut into [`Piece`]s: a list
//! into its items, a table and a code block into runs of rows and lines.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Div, IntoElement, ListAlignment, ListOffset, ListState, ParentElement, Styled,
    Window, div, list, px,
};

use super::render::{ITEM_GAP, render_piece};
use super::{BLOCK_GAP, Block, MarkdownStyle};
use crate::glide::{Glide, glide_list};
use crate::scrollbar::{Axis, ScrollModel, scrollbar};

/// Pixels laid out above and below the view, so a scroll never shows a gap.
const OVERDRAW: f32 = 600.;

/// Table rows and code lines in one piece, and how long the block must be
/// before it is cut at all.
const ROWS_PER_PIECE: usize = 8;
const ROWS_WHOLE: usize = 16;
const LINES_PER_PIECE: usize = 30;
const LINES_WHOLE: usize = 60;

/// One row of the page.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Piece {
    Whole {
        block: usize,
    },
    Item {
        block: usize,
        item: usize,
    },
    Rows {
        block: usize,
        rows: Range<usize>,
    },
    /// Whole lines of the code, by byte range, and the block's longest line.
    Code {
        block: usize,
        bytes: Range<usize>,
        widest: Range<usize>,
    },
}

impl Piece {
    pub(super) fn block(&self) -> usize {
        match self {
            Self::Whole { block }
            | Self::Item { block, .. }
            | Self::Rows { block, .. }
            | Self::Code { block, .. } => *block,
        }
    }

    /// The space above it: none inside a table or a code block.
    fn gap(&self) -> f32 {
        match self {
            Self::Item { item, .. } if *item > 0 => ITEM_GAP,
            Self::Rows { rows, .. } if rows.start > 0 => 0.,
            Self::Code { bytes, .. } if bytes.start > 0 => 0.,
            _ => BLOCK_GAP,
        }
    }
}

/// `blocks` cut into rows, in order and without gaps.
fn pieces(blocks: &[Block]) -> Vec<Piece> {
    let mut out = Vec::with_capacity(blocks.len());
    for (block, content) in blocks.iter().enumerate() {
        match content {
            Block::List { items, .. } if items.len() > 1 => {
                out.extend((0..items.len()).map(|item| Piece::Item { block, item }));
            }
            Block::Table { rows, .. } if rows.len() > ROWS_WHOLE => {
                out.extend((0..rows.len()).step_by(ROWS_PER_PIECE).map(|start| Piece::Rows {
                    block,
                    rows: start..(start + ROWS_PER_PIECE).min(rows.len()),
                }));
            }
            Block::CodeBlock { code, .. } if code.lines().count() > LINES_WHOLE => {
                let (widest, parts) = code_parts(code);
                out.extend(parts.into_iter().map(|bytes| Piece::Code {
                    block,
                    bytes,
                    widest: widest.clone(),
                }));
            }
            _ => out.push(Piece::Whole { block }),
        }
    }
    out
}

/// The longest line of `code` and its runs of [`LINES_PER_PIECE`] lines, as
/// byte ranges.
fn code_parts(code: &str) -> (Range<usize>, Vec<Range<usize>>) {
    let (mut widest, mut widest_len) = (0..0, 0);
    let (mut parts, mut start, mut at) = (Vec::new(), 0, 0);
    for (n, line) in code.split_inclusive('\n').enumerate() {
        let text = line.trim_end_matches(['\r', '\n']);
        let len = text.chars().map(|c| if c == '\t' { 4 } else { 1 }).sum::<usize>();
        if len > widest_len {
            (widest, widest_len) = (at..at + text.len(), len);
        }
        at += line.len();
        if (n + 1) % LINES_PER_PIECE == 0 {
            parts.push(start..at);
            start = at;
        }
    }
    if start < at {
        parts.push(start..at);
    }
    (widest, parts)
}

/// The document a page last drew, and its rows.
#[derive(Default)]
struct Cut {
    blocks: Option<Rc<Vec<Block>>>,
    pieces: Rc<Vec<Piece>>,
}

/// The scroll position of one page. Keep it with the document; the page
/// notices by itself when it is given other blocks.
#[derive(Clone)]
pub struct PageState {
    list: ListState,
    /// Frames still to draw after a change: the scrollbar is read from the
    /// layout of the frame before, so new blocks need one more frame.
    settle: Rc<Cell<u8>>,
    cut: Rc<RefCell<Cut>>,
    glide: Glide,
}

impl Default for PageState {
    fn default() -> Self {
        Self::new()
    }
}

impl PageState {
    pub fn new() -> Self {
        Self {
            list: ListState::new(0, ListAlignment::Top, px(OVERDRAW)),
            settle: Rc::new(Cell::new(0)),
            cut: Rc::default(),
            glide: Glide::default(),
        }
    }

    /// The rows of `blocks`, cut again only when they are another document
    /// (or a changed one) than the last time.
    fn rows_of(&self, blocks: &Rc<Vec<Block>>) -> Rc<Vec<Piece>> {
        let mut cut = self.cut.borrow_mut();
        if !cut.blocks.as_ref().is_some_and(|old| Rc::ptr_eq(old, blocks)) {
            cut.pieces = Rc::new(pieces(blocks));
            cut.blocks = Some(blocks.clone());
            self.changed(cut.pieces.len());
        }
        cut.pieces.clone()
    }

    /// The rows changed: measure them again, staying at the same one.
    fn changed(&self, len: usize) {
        let top = self.list.logical_scroll_top();
        self.list.reset(len);
        self.settle.set(2);
        if top.item_ix < len {
            self.list.scroll_to(top);
        }
    }

    /// Scrolls down by `dy` pixels (up when negative).
    pub fn scroll_by(&self, dy: f32) {
        self.list.scroll_by(px(dy));
    }

    pub fn scroll_to_top(&self) {
        self.list.scroll_to(ListOffset { item_ix: 0, offset_in_item: px(0.) });
    }

    /// The row at the top of the view.
    #[cfg(test)]
    fn top_row(&self) -> usize {
        self.list.logical_scroll_top().item_ix
    }

    /// Where the page is, counted in blocks (with the share of the top block
    /// scrolled past): blocks off screen are never measured, so pixels are
    /// not known. `None` before the first layout or when all of it shows.
    fn model(&self) -> Option<ScrollModel> {
        let count = self.list.item_count();
        let viewport = self.list.viewport_bounds();
        if count == 0 || f32::from(viewport.size.height) <= 0. {
            return None;
        }
        let top = self.list.logical_scroll_top();
        let mut heights = Vec::new();
        for ix in top.item_ix..count.min(top.item_ix + 400) {
            let Some(bounds) = self.list.bounds_for_item(ix) else { break };
            if bounds.top() >= viewport.bottom() {
                break;
            }
            let shown = bounds.bottom().min(viewport.bottom()) - bounds.top().max(viewport.top());
            heights.push((f32::from(bounds.size.height), f32::from(shown)));
        }
        rows_model(count, top.item_ix, f32::from(top.offset_in_item), &heights)
    }

    /// Scrolls so `rows` blocks (a fraction allowed) are above the view.
    fn scroll_to_rows(&self, rows: f32) {
        let count = self.list.item_count();
        let item_ix = (rows.max(0.).floor() as usize).min(count.saturating_sub(1));
        let frac = (rows - item_ix as f32).clamp(0., 1.);
        let height = self.list.bounds_for_item(item_ix).map_or(0., |b| f32::from(b.size.height));
        self.list.scroll_to(ListOffset { item_ix, offset_in_item: px(height * frac) });
    }
}

/// The scrollbar's model in blocks: `heights` are the (height, shown part)
/// of the blocks in view from block `top` on, `into_top` the pixels of the
/// top block scrolled past.
fn rows_model(
    count: usize,
    top: usize,
    into_top: f32,
    heights: &[(f32, f32)],
) -> Option<ScrollModel> {
    let visible: f32 = heights
        .iter()
        .filter(|(height, _)| *height > 0.)
        .map(|(height, shown)| (shown / height).clamp(0., 1.))
        .sum();
    let max = count as f32 - visible;
    if visible <= 0. || max <= 0.01 {
        return None;
    }
    let first = heights.first().map_or(0., |(height, _)| {
        if *height > 0. { (into_top / height).clamp(0., 1.) } else { 0. }
    });
    Some(ScrollModel { offset: (top as f32 + first).min(max), max, viewport: visible })
}

/// How the page sits in its pane.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageLayout {
    /// The text column is at most this wide, centred. `None`: the pane's width.
    pub max_width: Option<f32>,
    pub pad_x: f32,
    pub pad_y: f32,
}

/// `blocks` as a scrolling page with a scrollbar, filling its parent. `id`
/// must be unique in the window.
pub fn markdown_page(
    id: &str,
    state: &PageState,
    blocks: Rc<Vec<Block>>,
    style: MarkdownStyle,
    layout: PageLayout,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let pieces = state.rows_of(&blocks);
    let theme = style.theme;
    // The bar works in pixels, the page in blocks: one block counts as the
    // share of the view an average block in view takes.
    let rows = state.model();
    let view = f32::from(state.list.viewport_bounds().size.height);
    let per_row = rows.map_or(1., |m| (view / m.viewport).max(1.));
    let model = rows.map(|m| ScrollModel {
        offset: m.offset * per_row,
        max: m.max * per_row,
        viewport: view,
    });
    // Just changed: the blocks are measured while this frame is laid out,
    // so the bar can only be right on the next one.
    let left = state.settle.get();
    if left > 0 {
        state.settle.set(left - 1);
        window.request_animation_frame();
    }
    let bar = model.and_then(|model| {
        let state = state.clone();
        scrollbar(
            gpui::SharedString::from(format!("{id}-vbar")),
            Axis::Vertical,
            model,
            move |to, window, _| {
                state.glide.stop();
                state.scroll_to_rows(to / per_row);
                window.refresh();
            },
            &theme,
            window,
            cx,
        )
    });
    let (id, last) = (id.to_string(), pieces.len().saturating_sub(1));
    let rows = list(state.list.clone(), move |ix, _, _| -> AnyElement {
        let Some(piece) = pieces.get(ix) else { return div().into_any_element() };
        let column = div()
            .w_full()
            .mx_auto()
            .px(px(layout.pad_x))
            .pt(px(if ix == 0 { layout.pad_y } else { piece.gap() }))
            .pb(px(if ix == last { layout.pad_y } else { 0. }))
            .child(render_piece(&id, piece, &blocks, &style));
        let column = match layout.max_width {
            Some(width) => column.max_w(px(width)),
            None => column,
        };
        div().w_full().child(column).into_any_element()
    })
    .size_full();
    div()
        .relative()
        .flex()
        .flex_1()
        .size_full()
        .min_h_0()
        .min_w_0()
        // Wheel notches glide instead of jumping.
        .child(glide_list(&state.list, &state.glide, || {}))
        .child(rows)
        .children(bar)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_counts_blocks_and_the_share_of_the_top_one() {
        // 100 blocks; block 10 is half scrolled past, then two whole ones
        // and half of a fourth are in view.
        let model = rows_model(100, 10, 50., &[(100., 50.), (40., 40.), (60., 60.), (80., 40.)])
            .expect("a long page scrolls");
        assert!((model.viewport - 3.).abs() < 1e-4, "{model:?}");
        assert!((model.max - 97.).abs() < 1e-4, "{model:?}");
        assert!((model.offset - 10.5).abs() < 1e-4, "{model:?}");
    }

    #[test]
    fn no_bar_when_every_block_shows_or_nothing_is_laid_out() {
        assert_eq!(rows_model(3, 0, 0., &[(10., 10.), (10., 10.), (10., 10.)]), None);
        assert_eq!(rows_model(50, 0, 0., &[]), None);
        assert_eq!(rows_model(0, 0, 0., &[]), None);
    }

    #[test]
    fn the_end_of_the_page_is_the_end_of_the_track() {
        // The last three blocks fill the view: the offset is the maximum.
        let model = rows_model(20, 17, 0., &[(50., 50.), (50., 50.), (50., 50.)]).expect("scrolls");
        assert!((model.offset - model.max).abs() < 1e-4, "{model:?}");
    }

    #[test]
    fn a_changed_document_keeps_its_place_when_the_block_still_exists() {
        let state = PageState::new();
        state.changed(40);
        state.list.scroll_to(ListOffset { item_ix: 12, offset_in_item: px(0.) });
        state.changed(41);
        assert_eq!(state.top_row(), 12);
        state.changed(5);
        assert_eq!(state.top_row(), 0);
    }

    #[test]
    fn long_blocks_are_cut_into_rows_that_cover_them_exactly() {
        let code: String = (0..100).map(|n| format!("line {n}\n")).collect();
        let table: String = (0..50).map(|n| format!("| {n} | x |\n")).collect();
        let text = format!(
            "Intro\n\n- a\n- b\n- c\n\n```\n{code}a much longer last line\n```\n\n\
             | h | i |\n|---|---|\n{table}"
        );
        let blocks = super::super::parse(&text);
        let cut = pieces(&blocks);
        assert_eq!(cut[0], Piece::Whole { block: 0 });
        assert_eq!(cut.iter().filter(|p| matches!(p, Piece::Item { .. })).count(), 3);
        let Block::CodeBlock { code, .. } = &blocks[2] else { panic!("{:?}", blocks[2]) };
        let (mut joined, mut rows) = (String::new(), 0);
        for piece in &cut {
            match piece {
                Piece::Code { bytes, widest, .. } => {
                    assert_eq!(&code[widest.clone()], "a much longer last line");
                    joined.push_str(&code[bytes.clone()]);
                }
                Piece::Rows { rows: part, .. } => {
                    assert_eq!(part.start, rows);
                    rows = part.end;
                }
                _ => {}
            }
        }
        assert_eq!(&joined, code);
        assert_eq!(rows, 50);
    }

    #[test]
    fn short_blocks_stay_whole_and_the_same_document_is_cut_once() {
        let blocks = Rc::new(super::super::parse("# T\n\n- one\n\n```\na\nb\n```"));
        let state = PageState::new();
        let first = state.rows_of(&blocks);
        assert!(first.iter().all(|p| matches!(p, Piece::Whole { .. })), "{first:?}");
        assert!(Rc::ptr_eq(&first, &state.rows_of(&blocks)));
    }
}
