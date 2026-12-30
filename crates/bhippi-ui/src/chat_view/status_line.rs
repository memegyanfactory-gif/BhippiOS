//! The live line under the transcript while a turn runs, the way Claude's
//! app shows it: a compact animated action icon, what the agent is doing right now (the
//! current step's own words: "Finding newest log file", "Editing hook.rs",
//! "Thinking deeply") with a soft shimmer sweeping across them, a chevron
//! that opens the running steps, and the turn's elapsed time at the right.
//! Waiting for you shows an amber dot breathing instead of the action icon.
//!
//! It is its own small view: its ticks (≈30 a second, or once a second with
//! Windows' animation effects off, just for the clock) redraw only it and
//! the chat view's light chrome, never the transcript.

use crate::kit::Ellipsis as _;
use std::time::{Duration, Instant};

use gpui::{
    Context, FontWeight, HighlightStyle, Hsla, IntoElement, Render, Rgba, SharedString, StyledText,
    Task, Window, div, prelude::*, px,
};

use super::turns::{LiveKind, LiveStatus};
use crate::icons::{Icon, icon};
use crate::status;
use crate::theme::{ICON_SM, TEXT_META, Theme, active_theme, mix};

/// Height of the line.
pub const LINE_H: f32 = 28.;
/// One shimmer sweep across the words.
const SHIMMER: f32 = 1.8;

pub struct StatusLine {
    live: Option<LiveStatus>,
    /// When the turn started (Unix ms).
    started_ms: Option<i64>,
    /// Tokens the turn has used so far, when reported.
    tokens: Option<u64>,
    /// A click opens the running steps: a chevron follows the words.
    expandable: bool,
    epoch: Instant,
    /// Drawn since the last tick (on screen).
    drawn: bool,
    ticker: Option<Task<()>>,
}

impl StatusLine {
    pub fn new() -> Self {
        Self {
            live: None,
            started_ms: None,
            tokens: None,
            expandable: false,
            epoch: Instant::now(),
            drawn: false,
            ticker: None,
        }
    }

    /// What to show; `None` hides the line.
    pub fn set(
        &mut self,
        live: Option<LiveStatus>,
        started_ms: Option<i64>,
        tokens: Option<u64>,
        cx: &mut Context<Self>,
    ) {
        if self.live != live || self.started_ms != started_ms || self.tokens != tokens {
            self.live = live;
            self.started_ms = started_ms;
            self.tokens = tokens;
            if self.live.is_none() {
                self.ticker = None;
            }
            cx.notify();
        }
    }

    /// Whether a click opens the running steps (draws the chevron).
    pub fn set_expandable(&mut self, expandable: bool, cx: &mut Context<Self>) {
        if self.expandable != expandable {
            self.expandable = expandable;
            cx.notify();
        }
    }

    pub fn is_shown(&self) -> bool {
        self.live.is_some()
    }

    /// When the shown turn started (Unix ms).
    pub fn started_ms(&self) -> Option<i64> {
        self.live.as_ref().and(self.started_ms)
    }

    /// Without motion the seconds still count: one tick a second while shown.
    fn ensure_ticker(&mut self, cx: &mut Context<Self>) {
        if self.ticker.is_some() {
            return;
        }
        let task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let keep = this.update(cx, |this, cx| {
                    let go = this.drawn && this.live.is_some();
                    this.drawn = false;
                    if go {
                        cx.notify();
                    } else {
                        this.ticker = None;
                    }
                    go
                });
                if !matches!(keep, Ok(true)) {
                    break;
                }
            }
        });
        self.ticker = Some(task);
    }
}

impl Default for StatusLine {
    fn default() -> Self {
        Self::new()
    }
}

impl Render for StatusLine {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::render_stats::count("status_line");
        let Some(live) = self.live.clone() else {
            return div().into_any_element();
        };
        let theme = active_theme(window, cx);
        let motion = status::motion(cx);
        self.drawn = true;
        if motion {
            // On the clock all moving marks share: a clock for each chat drew
            // the window again for each of them, 30 times a second.
            self.ticker = None;
            status::wake_on_tick(window, cx);
        } else {
            self.ensure_ticker(cx);
        }
        let t = if motion { self.epoch.elapsed().as_secs_f32() } else { 0. };
        let seconds = self
            .started_ms
            .map_or(0, |start| ((bhippi_protocol::now_ms() - start).max(0) / 1000) as u64);

        let text: SharedString = live.text.clone().into();
        let base = match live.kind {
            LiveKind::Waiting => theme.warn,
            LiveKind::Thinking => theme.thinking,
            _ => theme.text_muted,
        };
        let label = if motion && !matches!(live.kind, LiveKind::Waiting | LiveKind::Queued) {
            shimmer_text(text, t, base, &theme).into_any_element()
        } else {
            div().text_color(base).child(text).into_any_element()
        };
        let hover = theme.text;

        div()
            .id("live-status")
            .group("live-status")
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(LINE_H))
            .w_full()
            .text_size(px(14.))
            .child(glyph(live.kind, t, motion, &theme))
            // One line: the words give way (with an ellipsis) to the clock;
            // the chevron stays right after them.
            .child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .gap(px(4.))
                    .min_w_0()
                    .overflow_hidden()
                    .child(div().flex_shrink().min_w_0().ellipsis().child(label))
                    .when(self.expandable, |row| {
                        row.child(
                            icon(Icon::ChevronRight)
                                .flex_none()
                                .size(px(ICON_SM))
                                .text_color(theme.text_faint)
                                .group_hover("live-status", move |s| s.text_color(hover)),
                        )
                    }),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(TEXT_META))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(theme.text_faint)
                    .child(match self.tokens {
                        Some(tokens) => format!(
                            "{} · {} tokens",
                            super::elapsed_label(seconds),
                            super::compact_number(tokens)
                        ),
                        None => super::elapsed_label(seconds),
                    }),
            )
            .into_any_element()
    }
}

/// The working mark: three commits on a branch, a light travelling along
/// them (each node swells and brightens as it passes). Still, with motion
/// off: the three nodes on their line.
fn branch_mark(t: f32, motion: bool, lit: Rgba, theme: &Theme) -> gpui::Div {
    use crate::motion;
    const W: f32 = 24.;
    const H: f32 = 16.;
    const NODES: usize = 3;
    let phase = t / motion::dur::WORKING.as_secs_f32();
    let rest: Hsla = theme.text_faint.into();
    let mut mark = div().relative().flex_none().w(px(W)).h(px(H)).child(
        // The branch the nodes sit on.
        div()
            .absolute()
            .left(px(3.))
            .top(px(H / 2. - 0.5))
            .w(px(W - 6.))
            .h(px(1.))
            .bg(rest.opacity(0.45)),
    );
    for i in 0..NODES {
        let strength = if motion { motion::travel(phase, i, NODES) } else { 0. };
        let size = motion::lerp(4., 7., strength);
        let centre = 3.5 + i as f32 * ((W - 7.) / (NODES - 1) as f32);
        mark = mark.child(
            div()
                .absolute()
                .left(px(centre - size / 2.))
                .top(px(H / 2. - size / 2.))
                .size(px(size))
                .rounded_full()
                .bg(mix(theme.text_faint, lit, strength)),
        );
    }
    mark
}

fn glyph(kind: LiveKind, t: f32, motion: bool, theme: &Theme) -> impl IntoElement {
    let boxed = div().relative().flex().flex_none().items_center().justify_center().size(px(16.));
    match kind {
        LiveKind::Waiting => {
            let opacity = if motion { status::pulse(Duration::from_secs_f32(t)) } else { 1. };
            let color: Hsla = theme.warn.into();
            boxed.child(div().size(px(8.)).rounded_full().bg(color.opacity(opacity)))
        }
        LiveKind::Queued => {
            boxed.child(icon(Icon::Loader).size(px(ICON_SM)).text_color(theme.text_faint))
        }
        LiveKind::Running => branch_mark(t, motion, theme.accent_green, theme),
        LiveKind::Thinking => {
            let ink: Hsla = theme.thinking.into();
            boxed.gap(px(2.)).children((0..3).map(|i| {
                let wave =
                    if motion { (t * 4.8 - i as f32 * 0.95).sin().max(0.).powi(2) } else { 1. };
                div().size(px(3.)).rounded_full().bg(ink.opacity(0.45 + 0.55 * wave))
            }))
        }
        action => {
            let phase = if motion { t * 4. } else { 0. };
            let (symbol, x, y) = match action {
                LiveKind::Searching => (Icon::Search, phase.sin(), (phase * 2.).sin() * 0.6),
                LiveKind::Editing => (Icon::Pencil, phase.sin(), (phase * 3.).sin() * 0.65),
                LiveKind::Screen => (Icon::Monitor, 0., 0.),
                LiveKind::Keyboard => (Icon::Keyboard, 0., (phase * 2.).sin().max(0.)),
                _ => (Icon::FileText, 0., phase.sin()),
            };
            boxed.child(
                div()
                    .absolute()
                    .left(px(1. + x))
                    .top(px(1. + y))
                    .flex()
                    .child(icon(symbol).size(px(14.)).text_color(theme.accent_green)),
            )
        }
    }
}

/// The words in `base` with a brighter band sweeping across them, left to right.
fn shimmer_text(text: SharedString, t: f32, base: Rgba, theme: &Theme) -> StyledText {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let n = chars.len() as f32;
    let phase = (t / SHIMMER).fract();
    let centre = phase * (n + 10.) - 5.;
    // The band is lighter on the dark theme and deeper on the light one, so
    // it stands out from the words either way.
    let toward = if theme.is_dark() { gpui::rgb(0xffffff) } else { theme.text };
    let bright = mix(base, toward, 0.55);
    let highlights = chars
        .iter()
        .enumerate()
        .map(|(i, (start, c))| {
            let strength = shimmer_strength(i as f32, centre);
            let color = mix(base, bright, strength);
            (
                *start..*start + c.len_utf8(),
                HighlightStyle { color: Some(color.into()), ..HighlightStyle::default() },
            )
        })
        .collect::<Vec<_>>();
    StyledText::new(text).with_highlights(highlights)
}

/// How bright character `i` is with the band's centre at `centre` (0–1).
pub fn shimmer_strength(i: f32, centre: f32) -> f32 {
    let distance = (i - centre).abs() / 3.5;
    if distance >= 1. { 0. } else { 0.5 + 0.5 * (distance * std::f32::consts::PI).cos() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shimmer_band_is_soft_and_local() {
        assert!((shimmer_strength(10., 10.) - 1.).abs() < 1e-6);
        assert!(shimmer_strength(11., 10.) > shimmer_strength(12., 10.));
        assert_eq!(shimmer_strength(14., 10.), 0.);
        assert_eq!(shimmer_strength(0., 10.), 0.);
    }
}
