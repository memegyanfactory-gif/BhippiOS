//! Where it plays. The needle lies over the timeline and is painted by
//! itself: while a video plays nothing else of the timeline is painted again.

use gpui::{
    AnyView, App, ContentMask, Entity, IntoElement, StyleRefinement, Window, canvas, div,
    prelude::*,
};

use super::Line;
use super::brush::Brush;
use super::rows::RULER;
use super::shades::{Shades, part};
use bhippi_ui::theme::active_theme;

/// The timeline with its needle.
pub fn timeline(line: &Entity<Line>) -> impl IntoElement {
    let view = line.clone();
    let over = canvas(|_, _, _| {}, move |_, _, window, cx| paint(&view, window, cx));
    div()
        .size_full()
        .relative()
        .child(AnyView::from(line.clone()).cached(StyleRefinement::default().size_full()))
        .child(over.absolute().inset_0())
}

fn paint(view: &Entity<Line>, window: &mut Window, cx: &mut App) {
    let shades = Shades::new(&active_theme(window, cx));
    let line = view.read(cx);
    if line.end() == 0 {
        return;
    }
    let (at, mini) = (line.at, line.mini);
    let needle = line.fine;
    let span = line.sight.now;
    let x = span.x(needle) as f32;
    let small = (needle / line.total()) as f32 * f32::from(mini.size.width);
    let colour = if line.plays { shades.needle_runs } else { shades.needle };
    let wide = f32::from(at.size.width);
    let seen = |[from, to]: &[i64; 2]| {
        let [from, to] = [*from, *to].map(|n| (span.x(n as f64) as f32).clamp(0.0, wide));
        (to > from).then_some([from, to])
    };
    let ready: Vec<[f32; 2]> = line.ready.iter().filter_map(seen).collect();
    window.with_content_mask(Some(ContentMask { bounds: mini }), |window| {
        let mut b = Brush::new(mini, window, cx);
        b.layer(|b| b.round([small - 0.5, 2.0, 1.0, b.high() - 4.0], 0.5, part(colour, 0.75)));
    });
    // What is ready to be played: a thin line under the numbers.
    if !ready.is_empty() {
        let mut b = Brush::new(at, window, cx);
        b.layer(|b| {
            for [from, to] in ready {
                b.fill([from, RULER - 2.0, to - from, 1.0], part(shades.needle_runs, 0.45));
            }
        });
    }
    // The flag is seen over the edge a little, so that it can be taken there.
    if x < -6.0 || x > wide + 6.0 {
        return;
    }
    let mut b = Brush::new(at, window, cx);
    b.layer(|b| {
        b.round([x - 0.75, 14.0, 1.5, b.high() - 14.0], 0.75, colour);
        b.shapes(colour, |s| {
            let (l, r, top) = (x - 6.0, x + 6.0, 5.0);
            s.go([l + 1.5, top]);
            s.line([r - 1.5, top]);
            s.curve([r, top + 1.5], [r, top]);
            s.line([r, top + 7.8]);
            s.line([x, top + 13.0]);
            s.line([l, top + 7.8]);
            s.line([l, top + 1.5]);
            s.curve([l + 1.5, top], [l, top]);
            s.close();
        });
    });
}
