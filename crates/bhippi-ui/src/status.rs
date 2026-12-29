//! Status dots, one look everywhere (sidebar, Mission Control, pane
//! headers, the Orchestrator bubble):
//!
//! - working: a neutral dot breathing softly (opacity, 1.2 s), like Claude's;
//! - waiting for you: amber; done (finished, not yet looked at): toxic green;
//! - failed: red; idle: a hollow ring where a node is needed, else nothing.
//!
//! The breathing is cheap: instead of asking for a frame at the display's
//! rate, a shared ticker wakes only the views that drew a working dot in
//! their last frame, about 30 times a second, and stops by itself when none
//! is on screen. With Windows' animation effects off the dot stays solid.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use bhippi_protocol::ChatStatus;
use gpui::{
    AnyElement, App, EntityId, Global, IntoElement, ParentElement, Rgba, Styled, Window, div, px,
};

use crate::theme::Theme;

/// A loader icon `size` px square that turns only while `spinning`.
/// It turns on the shared ~30 fps ticker ([`TICK`]), not at the display's
/// rate: a looping animation asking for every frame redraws the whole window
/// about 144 times a second for as long as a chat runs.
pub fn spinner(
    id: impl Into<gpui::SharedString>,
    size: f32,
    color: Rgba,
    spinning: bool,
) -> AnyElement {
    use gpui::{Transformation, percentage};
    let _ = id.into();
    let base = crate::icons::icon(crate::icons::Icon::Loader).size(px(size)).text_color(color);
    if !spinning {
        return base.into_any_element();
    }
    let turn = loop_phase(Duration::from_millis(900));
    div()
        .relative()
        .flex_none()
        .child(base.with_transformation(Transformation::rotate(percentage(turn))))
        .child(redraw_on_tick())
        .into_any_element()
}

/// Where a looping animation of `period` stands now, 0..1, on one clock shared
/// by every looping animation (so spinners turn in step). Pair the element
/// with [`redraw_on_tick`] so its view is drawn again on the next tick.
pub fn loop_phase(period: Duration) -> f32 {
    static CLOCK: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let elapsed = CLOCK.get_or_init(Instant::now).elapsed().as_secs_f32();
    (elapsed / period.as_secs_f32().max(0.001)).fract()
}

/// An invisible element that has its view drawn again on the next tick of
/// the shared ticker (~30 fps), for looping animations built with
/// [`loop_phase`]. It costs nothing once it is no longer on screen.
pub fn redraw_on_tick() -> AnyElement {
    gpui::canvas(
        |_, window, cx| {
            if motion(cx) {
                wake_on_tick(window, cx);
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_0()
    .into_any_element()
}

/// What a chat's dot says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Dot {
    /// Running or queued: the breathing neutral dot.
    Working,
    /// Waiting for the user (an approval or a question).
    Waiting,
    /// Finished a turn the user has not looked at yet.
    Done,
    /// Stopped with an error.
    Failed,
    /// Nothing to report: a hollow ring (graph nodes), or no dot.
    Idle,
}

impl Dot {
    /// The dot for a chat's status. `unseen`: its last turn finished while
    /// the user was looking elsewhere.
    pub fn of(status: ChatStatus, unseen: bool) -> Self {
        match status {
            ChatStatus::Running | ChatStatus::Queued => Self::Working,
            ChatStatus::Waiting => Self::Waiting,
            ChatStatus::Error => Self::Failed,
            ChatStatus::Done => Self::Done,
            ChatStatus::Idle if unseen => Self::Done,
            ChatStatus::Idle => Self::Idle,
        }
    }

    /// Its colour; `None` for idle (drawn as a ring in [`graph_line`]).
    ///
    /// [`graph_line`]: Theme::graph_line
    pub fn color(self, theme: &Theme) -> Option<Rgba> {
        match self {
            // Neutral, like Claude's working indicator, so the green stays rare.
            Self::Working => Some(theme.text_muted),
            Self::Waiting => Some(theme.warn),
            Self::Done => Some(theme.accent_green),
            Self::Failed => Some(theme.danger),
            Self::Idle => None,
        }
    }

    /// "Working", "Needs you", … for tooltips and screen text.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Working => "Working",
            Self::Waiting => "Needs you",
            Self::Done => "Done",
            Self::Failed => "Failed",
            Self::Idle => "Idle",
        }
    }
}

/// One breath of a working dot.
pub const PULSE: Duration = Duration::from_millis(1200);
/// How often the ticker wakes views showing a working dot (~30 fps: a slow
/// opacity breath looks the same as at the display's rate).
pub const TICK: Duration = Duration::from_millis(33);
/// The same while the user is in another program: the marks still move, at a
/// third of the work.
pub const TICK_BEHIND: Duration = Duration::from_millis(100);

/// The time to the next tick: `active` when a window that shows a moving
/// mark is the one in use.
fn tick(active: bool) -> Duration {
    if active { TICK } else { TICK_BEHIND }
}

/// A working dot's opacity `t` into the animation: a smooth breath between
/// 0.3 and 1 (raised cosine, so it eases at both ends and never jumps).
pub fn pulse(t: Duration) -> f32 {
    let phase = (t.as_secs_f32() / PULSE.as_secs_f32()).fract();
    let wave = 0.5 - 0.5 * (phase * std::f32::consts::TAU).cos();
    0.3 + 0.7 * wave
}

/// The shared clock that breathes every working dot in step.
struct Pulse {
    epoch: Instant,
    /// Views that drew a working dot since the last tick.
    views: HashSet<EntityId>,
    /// One of them is in the window in use.
    active: bool,
    running: bool,
    /// Windows' "Animation effects" (Settings › Accessibility); off: solid dots.
    motion: bool,
}

impl Global for Pulse {}

impl Default for Pulse {
    fn default() -> Self {
        Self {
            epoch: Instant::now(),
            views: HashSet::new(),
            active: true,
            running: false,
            motion: true,
        }
    }
}

/// Turns the breathing (and other status motion) on or off, following
/// Windows' animation setting.
pub fn set_motion(on: bool, cx: &mut App) {
    cx.default_global::<Pulse>().motion = on;
}

/// Whether status motion is on.
pub fn motion(cx: &App) -> bool {
    cx.try_global::<Pulse>().is_none_or(|p| p.motion)
}

/// The current view will be drawn again on the next tick (while it keeps
/// drawing working dots). Starts the ticker when it was idle.
pub(crate) fn wake_on_tick(window: &Window, cx: &mut App) {
    let view = window.current_view();
    let pulse = cx.default_global::<Pulse>();
    pulse.views.insert(view);
    pulse.active |= window.is_window_active();
    if pulse.running {
        return;
    }
    pulse.running = true;
    cx.spawn(async move |cx| {
        loop {
            let Ok(active) =
                cx.update(|cx| std::mem::take(&mut cx.default_global::<Pulse>().active))
            else {
                return;
            };
            cx.background_executor().timer(tick(active)).await;
            let views = cx.update(|cx| {
                let pulse = cx.default_global::<Pulse>();
                let views: Vec<EntityId> = pulse.views.drain().collect();
                if views.is_empty() {
                    pulse.running = false;
                }
                views
            });
            let Ok(views) = views else { return };
            if views.is_empty() {
                return;
            }
            // Only these views (and the views around them) draw again.
            let _ = cx.update(|cx| views.into_iter().for_each(|view| cx.notify(view)));
        }
    })
    .detach();
}

/// A working dot's opacity now, registering the view for the next tick.
pub fn working_opacity(window: &Window, cx: &mut App) -> f32 {
    if !motion(cx) {
        return 1.;
    }
    wake_on_tick(window, cx);
    let epoch = cx.default_global::<Pulse>().epoch;
    pulse(epoch.elapsed())
}

/// A status dot of `size` pixels. Idle draws a hollow ring when `ring`,
/// else an empty space of the same size (rows keep their alignment).
pub fn dot(
    state: Dot,
    size: f32,
    ring: bool,
    theme: &Theme,
    window: &Window,
    cx: &mut App,
) -> AnyElement {
    let base = div().flex_none().size(px(size)).rounded_full();
    match state.color(theme) {
        Some(color) if state == Dot::Working => {
            let opacity = working_opacity(window, cx);
            base.bg(color).opacity(opacity).into_any_element()
        }
        Some(color) => base.bg(color).into_any_element(),
        None if ring => base.border_1().border_color(theme.graph_line).into_any_element(),
        None => base.into_any_element(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_move_slower_behind_another_program() {
        assert_eq!(tick(true), TICK);
        assert!(tick(false) >= TICK * 3);
        // Still a breath, not a blink.
        assert!(tick(false) * 8 < PULSE);
    }

    #[test]
    fn statuses_map_to_dots_and_colours() {
        let theme = Theme::dark();
        let cases = [
            (ChatStatus::Running, false, Dot::Working, Some(theme.text_muted)),
            (ChatStatus::Queued, true, Dot::Working, Some(theme.text_muted)),
            (ChatStatus::Waiting, false, Dot::Waiting, Some(theme.warn)),
            (ChatStatus::Error, false, Dot::Failed, Some(theme.danger)),
            (ChatStatus::Done, false, Dot::Done, Some(theme.accent_green)),
            (ChatStatus::Idle, true, Dot::Done, Some(theme.accent_green)),
            (ChatStatus::Idle, false, Dot::Idle, None),
        ];
        for (status, unseen, dot, color) in cases {
            assert_eq!(Dot::of(status, unseen), dot, "{status:?}");
            assert_eq!(dot.color(&theme), color, "{dot:?}");
        }
        // The green is the theme's own accent, not the diff colour.
        assert_ne!(Dot::Done.color(&theme), Some(theme.success));
        assert_eq!(Dot::Waiting.label(), "Needs you");
    }

    #[test]
    fn the_pulse_breathes_smoothly_between_its_bounds() {
        let at = |ms: u64| pulse(Duration::from_millis(ms));
        assert!((at(0) - 0.3).abs() < 1e-4);
        assert!((at(600) - 1.).abs() < 1e-4, "brightest half-way");
        assert!((at(1200) - 0.3).abs() < 1e-3, "one breath per 1.2 s");
        // No jumps between ticks.
        let mut previous = at(0);
        for ms in (33..2400).step_by(33) {
            let now = at(ms);
            assert!((0.3..=1.0001).contains(&now));
            assert!((now - previous).abs() < 0.1, "jump at {ms} ms");
            previous = now;
        }
    }
}
