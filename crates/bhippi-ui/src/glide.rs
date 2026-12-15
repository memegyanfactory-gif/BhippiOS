//! Wheel scrolling that glides: a mouse wheel notch moves the view at once
//! and eases out over the next few frames, instead of jumping by the whole
//! notch. Used by the chat, the Markdown page and the code editor.
//!
//! Nothing runs while nothing moves: frames are asked for only until the
//! distance left is used up. Trackpads already send fine steps, so those go
//! straight through.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    App, DispatchPhase, EntityId, HitboxBehavior, IntoElement, ListOffset, ListState, ScrollDelta,
    ScrollWheelEvent, Styled, Window, canvas, px,
};

/// A wheel notch travels this much further than GPUI's own 60 px (three
/// lines of 20 px), about what a web browser does.
const NOTCH_SCALE: f32 = 1.6;
/// How fast the rest of a notch is used up: 95 % is gone after three of these.
const EASE_MS: f32 = 42.;
/// The time the first step stands for, so the view answers within the event.
const FIRST_MS: f32 = 12.;
/// Less than this is finished in one go.
const DONE_PX: f32 = 0.75;
/// The most one step may travel. It stays inside the part of a list measured
/// ahead (its overdraw), past which positions are not known.
const MAX_STEP: f32 = 480.;
/// Wheel distance kept at most, so a wild spin does not run on for seconds.
const MAX_LEFT: f32 = 6000.;
/// Steps in a row that could not move before the glide gives up (the end).
const MAX_STALLS: u8 = 2;

#[derive(Default)]
struct Motion {
    left: f32,
    last: Option<Instant>,
    /// A frame callback is waiting.
    running: bool,
    stalls: u8,
    /// Where the list was before the wheel event being handled.
    before: Option<ListOffset>,
}

impl Motion {
    fn push(&mut self, distance: f32) {
        // Turning round answers at once: the old direction is dropped.
        if self.left * distance < 0. {
            self.left = 0.;
        }
        self.left = (self.left + distance).clamp(-MAX_LEFT, MAX_LEFT);
        self.stalls = 0;
    }

    /// The share of what is left to travel in `ms`.
    fn take(&mut self, ms: f32) -> f32 {
        let step = if self.left.abs() <= DONE_PX {
            self.left
        } else {
            let eased = self.left.abs() * (1. - (-ms / EASE_MS).exp());
            // At least a pixel's fraction, so the tail does not crawl.
            eased.clamp(DONE_PX, MAX_STEP).copysign(self.left)
        };
        self.left -= step;
        step
    }
}

/// Moves the view by some pixels; false when it could not.
type Step = Rc<dyn Fn(f32, &mut Window, &mut App) -> bool>;

/// One view's wheel motion. Keep it with the view; clones share it.
#[derive(Clone, Default)]
pub struct Glide(Rc<RefCell<Motion>>);

/// The pixels a wheel event asks for when it should glide (down is
/// positive): whole notches of a mouse wheel, not a trackpad's fine steps,
/// nor sideways scrolling. `line` is the height of one wheel line.
pub fn notch_distance(event: &ScrollWheelEvent, line: f32) -> Option<f32> {
    match event.delta {
        ScrollDelta::Lines(lines) if lines.y.abs() >= 1. && !event.modifiers.shift => {
            Some(-lines.y * line * NOTCH_SCALE)
        }
        _ => None,
    }
}

impl Glide {
    /// Stops where it is (the user grabbed the scrollbar, or a jump).
    pub fn stop(&self) {
        self.0.borrow_mut().left = 0.;
    }

    /// Adds `distance` and moves the first step now. `step` moves the view
    /// by the pixels given and says whether it could; it runs again on each
    /// frame until the distance is used up.
    pub fn push(
        &self,
        distance: f32,
        window: &mut Window,
        cx: &mut App,
        step: impl Fn(f32, &mut Window, &mut App) -> bool + 'static,
    ) {
        let first = {
            let mut motion = self.0.borrow_mut();
            motion.push(distance);
            if motion.running {
                // Already moving: the next frame takes it from here.
                return;
            }
            motion.running = true;
            motion.last = Some(Instant::now());
            motion.take(FIRST_MS)
        };
        step(first, window, cx);
        self.clone().next(Rc::new(step), window);
    }

    fn next(self, step: Step, window: &mut Window) {
        window.on_next_frame(move |window, cx| {
            let distance = {
                let mut motion = self.0.borrow_mut();
                let now = Instant::now();
                let ms = motion
                    .last
                    .map_or(16., |last| (now - last).as_secs_f32() * 1000.)
                    .clamp(1., 50.);
                motion.last = Some(now);
                motion.take(ms)
            };
            let moved = distance != 0. && step(distance, window, cx);
            let go_on = {
                let mut motion = self.0.borrow_mut();
                motion.stalls = if moved { 0 } else { motion.stalls + 1 };
                if motion.left == 0. || motion.stalls >= MAX_STALLS {
                    motion.left = 0.;
                    motion.running = false;
                }
                motion.running
            };
            if go_on {
                self.next(step, window);
            }
        });
    }
}

/// Moves `state` by `distance`, never past what is measured. False when it
/// could not move.
fn move_list(state: &ListState, distance: f32) -> bool {
    let at = -f32::from(state.scroll_px_offset_for_scrollbar().y);
    let max = f32::from(state.max_offset_for_scrollbar().height);
    let to = (at + distance).clamp(0., max.max(0.));
    if (to - at).abs() < 0.01 {
        return false;
    }
    state.scroll_by(px(to - at));
    true
}

/// Makes the wheel glide on the list drawn with `state`. Put it in the same
/// (relative) parent **before** the list: its handler then runs after the
/// list's own, takes the jump back and plays it as a glide. `moved` runs on
/// every step.
pub fn glide_list(
    state: &ListState,
    glide: &Glide,
    moved: impl Fn() + Clone + 'static,
) -> impl IntoElement {
    let (state, glide) = (state.clone(), glide.clone());
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hitbox, window, _| {
            let view: EntityId = window.current_view();
            window.on_mouse_event(move |event: &ScrollWheelEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    glide.0.borrow_mut().before = Some(state.logical_scroll_top());
                    return;
                }
                let Some(before) = glide.0.borrow_mut().before.take() else { return };
                let Some(distance) = notch_distance(event, 20.) else { return };
                if !hitbox.should_handle_scroll(window) {
                    return;
                }
                // The list moved by the whole notch: back, then glide there.
                state.scroll_to(before);
                let (state, moved) = (state.clone(), moved.clone());
                glide.push(distance, window, cx, move |by, _, cx| {
                    let could = move_list(&state, by);
                    if could {
                        moved();
                        cx.notify(view);
                    }
                    could
                });
            });
        },
    )
    .absolute()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notch_is_travelled_exactly_and_ends_soon() {
        let mut motion = Motion::default();
        motion.push(96.);
        let (mut sum, mut frames) = (motion.take(FIRST_MS), 0);
        assert!(sum > 15., "the first step shows at once: {sum}");
        while motion.left != 0. {
            let step = motion.take(16.7);
            assert!(step > 0.);
            sum += step;
            frames += 1;
            assert!(frames < 30, "the tail crawls");
        }
        assert!((sum - 96.).abs() < 0.01, "{sum}");
    }

    #[test]
    fn the_speed_does_not_depend_on_the_frame_rate() {
        let travelled = |ms: f32, frames: usize| {
            let mut motion = Motion::default();
            motion.push(400.);
            (0..frames).map(|_| motion.take(ms)).sum::<f32>()
        };
        // 100 ms at 60 and at 120 frames a second.
        assert!((travelled(16.667, 6) - travelled(8.333, 12)).abs() < 1.);
    }

    #[test]
    fn turning_round_drops_the_old_direction_and_steps_stay_measured() {
        let mut motion = Motion::default();
        motion.push(5000.);
        assert!(motion.take(50.) <= MAX_STEP);
        motion.push(-60.);
        assert_eq!(motion.left, -60.);
        motion.push(-1e9);
        assert_eq!(motion.left, -MAX_LEFT);
    }
}
