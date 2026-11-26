//! The live line under the transcript while a turn runs: what the agent is
//! doing, each with its own small animation, and the elapsed time at the
//! right.
//!
//! - Thinking deeply: the Bhippi mark and a soft purple shimmer sweeping
//!   across the words;
//! - Editing <file>: a pencil that wiggles and a blinking typing cursor;
//! - Running <command>: a terminal glyph and three dots pulsing in turn;
//! - Searching: a magnifier circling;
//! - Reading <file>: a page bobbing as if read line by line;
//! - Waiting for you: an amber dot breathing.
//!
//! It is its own small view: its ticks (≈30 a second, or once a second with
//! Windows' animation effects off, just for the clock) redraw only it and
//! the chat view's light chrome, never the transcript.

use crate::kit::Ellipsis as _;
use std::f32::consts::TAU;
use std::time::{Duration, Instant};

use gpui::{
    Context, FontWeight, HighlightStyle, Hsla, IntoElement, Render, Rgba, SharedString, StyledText,
    Task, Window, div, img, prelude::*, px,
};

use super::turns::{LiveKind, LiveStatus};
use crate::icons::{Icon, icon};
use crate::status;
use crate::theme::{ICON_SM, TEXT_META, TEXT_UI, Theme, active_theme, mix};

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
    epoch: Instant,
    /// Drawn since the last tick (on screen).
    drawn: bool,
    ticker: Option<(bool, Task<()>)>,
}

impl StatusLine {
    pub fn new() -> Self {
        Self {
            live: None,
            started_ms: None,
            tokens: None,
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

    pub fn is_shown(&self) -> bool {
        self.live.is_some()
    }

    /// When the shown turn started (Unix ms).
    pub fn started_ms(&self) -> Option<i64> {
        self.live.as_ref().and(self.started_ms)
    }

    /// Ticks while shown: fast for the animation, or once a second for the clock.
    fn ensure_ticker(&mut self, motion: bool, cx: &mut Context<Self>) {
        if self.ticker.as_ref().is_some_and(|(fast, _)| *fast == motion) {
            return;
        }
        let every = if motion { status::TICK } else { Duration::from_secs(1) };
        let task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(every).await;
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
        self.ticker = Some((motion, task));
    }
}

impl Default for StatusLine {
    fn default() -> Self {
        Self::new()
    }
}

impl Render for StatusLine {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(live) = self.live.clone() else {
            return div().into_any_element();
        };
        let theme = active_theme(window, cx);
        let motion = status::motion(cx);
        self.drawn = true;
        self.ensure_ticker(motion, cx);
        let t = if motion { self.epoch.elapsed().as_secs_f32() } else { 0. };
        let seconds = self
            .started_ms
            .map_or(0, |start| ((bhippi_protocol::now_ms() - start).max(0) / 1000) as u64);

        let text_color = match live.kind {
            LiveKind::Waiting => theme.warn,
            _ => theme.text_muted,
        };
        let text: SharedString = live.text.clone().into();
        let label = if live.kind == LiveKind::Thinking && motion {
            shimmer_text(text, t, &theme).into_any_element()
        } else if live.kind == LiveKind::Thinking {
            div().text_color(theme.thinking).child(text).into_any_element()
        } else {
            div().text_color(text_color).child(text).into_any_element()
        };

        div()
            .id("live-status")
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(LINE_H))
            .w_full()
            .text_size(px(TEXT_UI))
            .child(glyph(live.kind, t, motion, &theme))
            // One line: the words give way (with an ellipsis) to the clock.
            .child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .min_w_0()
                    .overflow_hidden()
                    .font_weight(FontWeight::MEDIUM)
                    .child(div().flex_shrink().min_w_0().ellipsis().child(label))
                    .when(live.kind == LiveKind::Editing, |row| row.child(caret(t, motion, &theme)))
                    .when(matches!(live.kind, LiveKind::Running | LiveKind::Queued), |row| {
                        row.child(dots(t, motion, &theme))
                    }),
            )
            .child(div().flex_none().text_size(px(TEXT_META)).text_color(theme.text_faint).child(
                match self.tokens {
                    Some(tokens) => format!(
                        "{} · {} tokens",
                        super::elapsed_label(seconds),
                        super::compact_number(tokens)
                    ),
                    None => super::elapsed_label(seconds),
                },
            ))
            .into_any_element()
    }
}

/// The small picture at the start of the line, moving its own way.
fn glyph(kind: LiveKind, t: f32, motion: bool, theme: &Theme) -> impl IntoElement {
    let wave = |hz: f32| if motion { (t * hz * TAU).sin() } else { 0. };
    let boxed = div().relative().flex().flex_none().items_center().justify_center().size(px(16.));
    match kind {
        LiveKind::Thinking => {
            boxed.child(img(super::chrome::mark_image(theme)).flex_none().size(px(15.)))
        }
        LiveKind::Editing => boxed.child(
            div()
                .relative()
                .left(px(wave(2.) * 1.2))
                .top(px(wave(4.).abs() * -0.8))
                .child(icon(Icon::Pencil).size(px(ICON_SM)).text_color(theme.text_muted)),
        ),
        LiveKind::Running => {
            boxed.child(icon(Icon::Terminal).size(px(ICON_SM)).text_color(theme.text_muted))
        }
        LiveKind::Searching => {
            let (dx, dy) = if motion {
                ((t * 1.2 * TAU).cos() * 1.5, (t * 1.2 * TAU).sin() * 1.5)
            } else {
                (0., 0.)
            };
            boxed.child(
                div()
                    .relative()
                    .left(px(dx))
                    .top(px(dy))
                    .child(icon(Icon::Search).size(px(ICON_SM)).text_color(theme.text_muted)),
            )
        }
        LiveKind::Reading => boxed.child(
            div()
                .relative()
                .top(px(wave(1.4) * 1.2))
                .child(icon(Icon::File).size(px(ICON_SM)).text_color(theme.text_muted)),
        ),
        LiveKind::Waiting => {
            let opacity = if motion { status::pulse(Duration::from_secs_f32(t)) } else { 1. };
            let color: Hsla = theme.warn.into();
            boxed.child(div().size(px(8.)).rounded_full().bg(color.opacity(opacity)))
        }
        LiveKind::Queued => {
            boxed.child(icon(Icon::Loader).size(px(ICON_SM)).text_color(theme.text_faint))
        }
    }
}

/// The words with a brighter band sweeping across them, left to right.
fn shimmer_text(text: SharedString, t: f32, theme: &Theme) -> StyledText {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let n = chars.len() as f32;
    let phase = (t / SHIMMER).fract();
    let centre = phase * (n + 10.) - 5.;
    let base: Rgba = theme.thinking;
    // The band is lighter on the dark theme and deeper on the light one, so
    // it stands out from the words either way.
    let toward = if theme.is_dark() { gpui::rgb(0xffffff) } else { theme.text };
    let bright = mix(theme.thinking, toward, 0.55);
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

/// A thin typing cursor after the file name, blinking softly and nudging
/// sideways as if typing.
fn caret(t: f32, motion: bool, theme: &Theme) -> impl IntoElement {
    let (offset, opacity) = if motion {
        let blink = 0.5 + 0.5 * (t * 1.6 * TAU).cos();
        ((t * 3. * TAU).sin().max(0.) * 2., 0.25 + 0.75 * blink)
    } else {
        (0., 1.)
    };
    let color: Hsla = theme.text_muted.into();
    div()
        .flex_none()
        .ml(px(3. + offset))
        .w(px(1.5))
        .h(px(13.))
        .rounded(px(1.))
        .bg(color.opacity(opacity))
}

/// Three dots pulsing one after another.
fn dots(t: f32, motion: bool, theme: &Theme) -> impl IntoElement {
    let color: Hsla = theme.text_muted.into();
    div().flex().flex_none().items_center().gap(px(3.)).ml(px(6.)).children((0..3).map(move |i| {
        let opacity = if motion {
            let phase = (t / 1.2 - i as f32 * 0.18).rem_euclid(1.);
            0.25 + 0.75 * (phase * TAU).sin().max(0.)
        } else {
            0.7
        };
        div().size(px(4.)).rounded_full().bg(color.opacity(opacity))
    }))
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
