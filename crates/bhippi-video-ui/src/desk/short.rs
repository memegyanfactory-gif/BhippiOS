//! When the timeline is away a thin line stays, so that moving through the
//! video always works: one piece for every shot, the played part is white.

use std::cell::Cell;
use std::rc::Rc;

use bhippi_ui::theme::{Theme, mix};
use bhippi_video::TrackId;
use gpui::{
    BorderStyle, Bounds, Context, CursorStyle, DispatchPhase, HitboxBehavior, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Rgba, canvas, point,
    prelude::*, px, quad, rgb, size,
};

use super::Desk;

/// Odd, so that lines of three and five points lie on whole ones.
pub(super) const HIGH: f32 = 19.;
/// Beside the line.
const SIDE: f32 = 7.;
/// With more shots than this it is one piece.
const MANY: usize = 80;

#[derive(Default)]
pub(super) struct Short {
    /// Where the line is in the window.
    at: Rc<Cell<Bounds<Pixels>>>,
    /// Where the mouse is over it.
    over: Option<Pixels>,
    held: bool,
}

impl Short {
    pub fn is_held(&self) -> bool {
        self.held
    }

    pub fn at(&self) -> Bounds<Pixels> {
        self.at.get()
    }
}

/// The pieces of the line, from 0 to 1.
fn pieces(cuts: impl Iterator<Item = i64>, end: i64) -> Vec<[f32; 2]> {
    let end = end.max(1);
    let mut cuts: Vec<i64> = cuts.filter(|c| *c > 0 && *c < end).collect();
    if cuts.len() >= MANY {
        cuts.clear();
    }
    cuts.extend([0, end]);
    cuts.sort_unstable();
    cuts.dedup();
    let part = |c: i64| (c as f64 / end as f64) as f32;
    cuts.windows(2).map(|w| [part(w[0]), part(w[1])]).collect()
}

impl Desk {
    fn short_to(&mut self, x: Pixels, drag: bool, cx: &mut Context<Self>) {
        let b = self.short.at.get();
        let part = f64::from(f32::from(x - b.left()) / f32::from(b.size.width).max(1.));
        let last = self.line.read(cx).last_moment();
        self.go_to((part.clamp(0.0, 1.0) * last as f64).round() as i64, drag, cx);
    }

    pub(super) fn short_line(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let line = self.line.read(cx);
        let (end, last) = (line.end(), line.last_moment().max(1) as f32);
        let place = line.place();
        let cuts = place.track(TrackId::PICTURE).into_iter().flat_map(|t| &t.clips).map(|c| c.at);
        let pieces = pieces(cuts, end);
        let marks: Vec<f32> = place.markers.iter().map(|m| m.at as f32 / last).collect();
        let now = self.player.peek.unwrap_or_else(|| line.needle()) as f32 / last;
        let (over, held) = (self.short.over, self.short.held);
        let (cell, view) = (self.short.at.clone(), cx.entity());
        let white = if theme.is_dark() { rgb(0xf2f2f2) } else { theme.text };
        let rest = mix(theme.bg, theme.text, if theme.is_dark() { 0.2 } else { 0.18 });
        let near = mix(theme.bg, theme.text, 0.36);
        let amber = if theme.is_dark() { rgb(0xd7a35b) } else { rgb(0xb07a2c) };
        canvas(
            move |b, window, _| {
                let from = b.origin + point(px(SIDE), px(0.));
                let inner = Bounds {
                    origin: from,
                    size: size(b.size.width - px(SIDE * 2.), b.size.height),
                };
                cell.set(inner);
                (inner, window.insert_hitbox(b, HitboxBehavior::Normal))
            },
            move |_, (b, hitbox), window, _| {
                let (left, wide) = (f32::from(b.left()), f32::from(b.size.width));
                let middle = f32::from(b.top() + b.size.height / 2.);
                let bright = over.is_some() || held;
                let thick = if bright { 5. } else { 3. };
                let mut round = |x: f32, y: f32, w: f32, h: f32, ink: Rgba| {
                    if w >= 0.5 {
                        let place =
                            Bounds { origin: point(px(x), px(y)), size: size(px(w), px(h)) };
                        let r = px((w.min(h)) / 2.);
                        window.paint_quad(quad(place, r, ink, px(0.), ink, BorderStyle::default()));
                    }
                };
                let played = now.clamp(0., 1.) * wide;
                let mouse = over.map(|x| f32::from(x) - left);
                for [a, z] in &pieces {
                    let from = a * wide + if *a > 0. { 1. } else { 0. };
                    let to = z * wide - if *z < 1. { 1. } else { 0. };
                    let mut bar = |to: f32, ink: Rgba| {
                        round(left + from, middle - thick / 2., to - from, thick, ink);
                    };
                    bar(to, rest);
                    if let Some(x) = mouse.filter(|x| *x > from) {
                        bar(to.min(x), near);
                    }
                    if played > from {
                        bar(to.min(played), white);
                    }
                }
                for m in &marks {
                    round((left + m * wide).round() - 2., middle - 7.5, 4., 4., amber);
                }
                let knob = if bright { 5.5 } else { 4.5 };
                round(left + played - knob, middle - knob, knob * 2., knob * 2., white);
                window.set_cursor_style(CursorStyle::PointingHand, &hitbox);

                let own = view.clone();
                let on = hitbox.clone();
                window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                    if phase.bubble() && e.button == MouseButton::Left && on.is_hovered(window) {
                        own.update(cx, |this, cx| {
                            this.play(false, cx);
                            (this.short.held, this.keys) = (true, true);
                            this.short_to(e.position.x, true, cx);
                        });
                        cx.stop_propagation();
                    }
                });
                let own = view.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let there = hitbox.is_hovered(window).then_some(e.position.x);
                    if there.is_none() && over.is_none() && !held {
                        return;
                    }
                    own.update(cx, |this, cx| {
                        if this.short.held && e.dragging() {
                            this.short_to(e.position.x, true, cx);
                        }
                        if this.short.over != there {
                            this.short.over = there;
                            cx.notify();
                        }
                    });
                });
                if held {
                    window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture {
                            view.update(cx, |this, cx| {
                                this.short.held = false;
                                this.short_to(e.position.x, false, cx);
                            });
                        }
                    });
                }
            },
        )
        .size_full()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_piece_for_every_shot() {
        assert_eq!(pieces([0, 30, 60].into_iter(), 120), [[0.0, 0.25], [0.25, 0.5], [0.5, 1.0]]);
        assert_eq!(pieces([0, 0, 120, 200].into_iter(), 120), [[0.0, 1.0]]);
        assert_eq!(pieces([].into_iter(), 0), [[0.0, 1.0]]);
        // So many that they could not be told apart.
        assert_eq!(pieces(0..500, 500).len(), 1);
    }
}
