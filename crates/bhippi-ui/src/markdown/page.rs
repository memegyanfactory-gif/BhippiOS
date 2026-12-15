//! A whole Markdown document as a scrolling page that builds only the
//! blocks on screen.
//!
//! [`render_markdown`](super::render_markdown) lays out every block on every
//! frame, which is right for a chat message and far too slow for a long file:
//! a 2,000-line plan took 400 to 700 ms per frame. Here the blocks are rows
//! of a list, so a frame costs what is in view however long the file is.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Div, IntoElement, ListAlignment, ListOffset, ListState, ParentElement, Styled,
    Window, div, list, px,
};

use super::{BLOCK_GAP, Block, MarkdownStyle, render_markdown_block};
use crate::scrollbar::{Axis, ScrollModel, scrollbar};

/// Pixels laid out above and below the view, so a scroll never shows a gap.
const OVERDRAW: f32 = 600.;

/// The scroll position of one page. Keep it with the document and call
/// [`PageState::set_len`] whenever the blocks change.
#[derive(Clone)]
pub struct PageState {
    list: ListState,
    /// Frames still to draw after a change: the scrollbar is read from the
    /// layout of the frame before, so new blocks need one more frame.
    settle: Rc<Cell<u8>>,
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
        }
    }

    /// The document now has `len` blocks. A changed count starts the
    /// measuring again and keeps the place; the same count keeps everything
    /// (call [`PageState::changed`] when the text itself changed).
    pub fn set_len(&self, len: usize) {
        if self.list.item_count() != len {
            self.changed(len);
        }
    }

    /// The blocks changed: measure them again, staying at the same block.
    pub fn changed(&self, len: usize) {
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

    /// The block at the top of the view.
    pub fn top_block(&self) -> usize {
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
    state.set_len(blocks.len());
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
                state.scroll_to_rows(to / per_row);
                window.refresh();
            },
            &theme,
            window,
            cx,
        )
    });
    let (id, last) = (id.to_string(), blocks.len().saturating_sub(1));
    let rows = list(state.list.clone(), move |ix, _, _| -> AnyElement {
        let Some(block) = blocks.get(ix) else { return div().into_any_element() };
        let column = div()
            .w_full()
            .mx_auto()
            .px(px(layout.pad_x))
            .pt(px(if ix == 0 { layout.pad_y } else { BLOCK_GAP }))
            .pb(px(if ix == last { layout.pad_y } else { 0. }))
            .child(render_markdown_block(&id, ix, block, &style));
        let column = match layout.max_width {
            Some(width) => column.max_w(px(width)),
            None => column,
        };
        div().w_full().child(column).into_any_element()
    })
    .size_full();
    div().relative().flex().flex_1().size_full().min_h_0().min_w_0().child(rows).children(bar)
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
        state.set_len(40);
        state.list.scroll_to(ListOffset { item_ix: 12, offset_in_item: px(0.) });
        state.changed(41);
        assert_eq!(state.top_block(), 12);
        state.changed(5);
        assert_eq!(state.top_block(), 0);
    }
}
