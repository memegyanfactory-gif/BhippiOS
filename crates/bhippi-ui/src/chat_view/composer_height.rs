//! The composer's height: it grows with its text up to a share of its pane
//! and then scrolls inside, so the controls row never leaves the pane and
//! the transcript keeps most of it. The same in the Orchestrator bubble.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{App, Context, IntoElement, Styled, canvas};

use super::{ChatView, status_line};

/// The composer never takes more than this share of its pane.
pub const COMPOSER_MAX_SHARE: f32 = 0.4;
/// The whole composer block (queued messages and the box) never takes
/// more than this share of its pane; the queue gives way first.
pub const COMPOSER_BLOCK_MAX_SHARE: f32 = 0.6;
/// Lines of text the composer shows at most, however tall the pane.
pub const COMPOSER_MAX_LINES: usize = 8;
/// The composer's text line (the text input's line height).
const LINE_H: f32 = 22.;
/// What the composer adds around its text: the box's paddings, its controls
/// row and the margin under the box.
const CHROME_H: f32 = 96.;
/// The small host's box (the bubble) is tighter.
const CHROME_H_COMPACT: f32 = 62.;

/// The whole block with one line of text, for a chat not painted yet.
const USUAL_H: f32 = 94.;

/// How many lines of text the composer shows before it scrolls inside, in a
/// pane `pane_h` high (0: not measured yet): the composer stays within
/// [`COMPOSER_MAX_SHARE`] of the pane, and shows at least two lines.
pub fn composer_lines(pane_h: f32, compact: bool) -> usize {
    if pane_h <= 0. {
        return COMPOSER_MAX_LINES;
    }
    let chrome = if compact { CHROME_H_COMPACT } else { CHROME_H };
    let room = pane_h * COMPOSER_MAX_SHARE - chrome;
    ((room / LINE_H).floor().max(0.) as usize).clamp(2, COMPOSER_MAX_LINES)
}

impl ChatView {
    /// Fits the composer's text to the pane as measured at the last paint.
    pub(super) fn fit_composer(&mut self, cx: &mut Context<Self>) {
        let lines = composer_lines(self.pane_h.get(), self.compact);
        if self.input.read(cx).max_lines() != lines {
            self.input.update(cx, |input, cx| input.set_max_lines(lines, cx));
        }
    }

    /// How much of the view's foot its message box takes, with the live line
    /// over it: a note over the chat stays above that. 0 where the foot is
    /// free (the home screen, a chat beside the one in focus).
    pub fn foot_height(&self, cx: &App) -> f32 {
        if self.read_only || self.is_home() || self.composer_hidden(cx) {
            return 0.;
        }
        let block = match self.composer_block_h.get() {
            h if h > 0. => h,
            _ => USUAL_H,
        };
        block + if self.status_line.read(cx).is_shown() { status_line::LINE_H } else { 0. }
    }

    /// Measures the composer block as it is painted (for `foot_height`).
    pub(super) fn measure_composer(&self) -> impl IntoElement + use<> {
        let height = self.composer_block_h.clone();
        canvas(move |bounds, _, _| height.set(f32::from(bounds.size.height)), |_, _, _, _| {})
            .absolute()
            .top_0()
            .left_0()
            .size_full()
    }

    /// Measures the pane's height; a change that moves the composer's cap
    /// draws the view again.
    pub(super) fn measure_pane(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (height, compact, entity) = (self.pane_h.clone(), self.compact, cx.entity_id());
        let width = self.measured_width.clone();
        canvas(
            move |bounds, _, cx| {
                let now = f32::from(bounds.size.height);
                let old = height.replace(now);
                let next = f32::from(bounds.size.width).round();
                if width.replace(next) != next
                    || composer_lines(old, compact) != composer_lines(now, compact)
                {
                    cx.notify(entity);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}

/// The pane's height at the last paint.
pub(super) type PaneHeight = Rc<Cell<f32>>;

#[cfg(test)]
mod tests {
    use super::*;

    /// The composer's own height with `lines` of text.
    fn composer_h(lines: usize, compact: bool) -> f32 {
        lines as f32 * LINE_H + if compact { CHROME_H_COMPACT } else { CHROME_H }
    }

    #[test]
    fn the_composer_stays_within_its_share_of_the_pane() {
        for compact in [false, true] {
            for pane in (200..2000).step_by(7) {
                let pane = pane as f32;
                let lines = composer_lines(pane, compact);
                assert!((2..=COMPOSER_MAX_LINES).contains(&lines));
                // Within the share, except where two lines are the floor.
                if lines > 2 {
                    assert!(
                        composer_h(lines, compact) <= pane * COMPOSER_MAX_SHARE,
                        "{lines} lines in a {pane} px pane"
                    );
                }
                // Even at the floor the transcript keeps part of the pane.
                assert!(composer_h(lines, compact) < pane, "{lines} lines in {pane} px");
            }
        }
    }

    #[test]
    fn tall_panes_get_every_line_and_short_ones_fewer() {
        assert_eq!(composer_lines(0., false), COMPOSER_MAX_LINES, "before the first paint");
        assert_eq!(composer_lines(900., false), COMPOSER_MAX_LINES);
        assert_eq!(composer_lines(688., false), 8);
        assert_eq!(composer_lines(500., false), 4);
        assert_eq!(composer_lines(300., false), 2);
        assert_eq!(composer_lines(120., false), 2);
        // The bubble's panel, whose controls have their own row.
        assert_eq!(composer_lines(420., true), 4);
        assert_eq!(composer_lines(240., true), 2);
    }
}
