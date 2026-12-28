//! Plan usage limits as the UI shows them: the meter rows of the composer's
//! limits popover and the Usage panel's Plan limits cards, and the words
//! around them ("Resets Sat 4:30 PM", "Updated 2 min ago").
//!
//! The data is [`bhippi_protocol::LimitsSnapshot`]; colours follow
//! [`LimitLevel`]: blue under 60 %, amber to 90 %, red above.

use bhippi_protocol::{LimitLevel, LimitWindow, LimitsSnapshot};
use chrono::{DateTime, TimeZone};
use gpui::{Div, FontWeight, Rgba, SharedString, div, prelude::*, px, relative};

use crate::theme::{SPACE_MD, TEXT_META, TEXT_UI, Theme};

/// The thin progress bar's height.
pub const BAR_H: f32 = 4.;

/// What a chat view knows about its account's plan limits.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChatLimits {
    /// The chat's agent reports plan limits at all.
    pub supported: bool,
    /// The latest reading, once there is one.
    pub snapshot: Option<LimitsSnapshot>,
    /// The account the chat runs on ("Work · w•••@example.com"), when the
    /// agent has more than one: the limits shown are that account's.
    pub account: Option<SharedString>,
    /// The model on this PC the chat uses, when it uses one.
    pub local: Option<LocalModelState>,
}

/// Where a model that runs on this PC stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum LocalPhase {
    /// Not in memory; it is loaded when it is picked or written to.
    #[default]
    Off,
    /// Its files are not on this PC.
    Missing,
    /// Being downloaded; so many MiB are here.
    Downloading(u64),
    Loading,
    Ready,
    Failed(String),
}

/// A model that runs on this PC, as the composer shows it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LocalModelState {
    pub name: SharedString,
    pub phase: LocalPhase,
    /// "Hybrid" or "CPU".
    pub mode: Option<&'static str>,
    /// The context it was started with, in tokens.
    pub context: Option<u64>,
    /// Tokens in its context now, as far as an answer has come: the agent
    /// itself says so only when the answer is complete.
    pub used: Option<u64>,
    /// Tokens a second in the last answer: reading the prompt, writing.
    pub reading: Option<f64>,
    pub writing: Option<f64>,
    /// Graphics memory it took, in MiB.
    pub gpu_mib: Option<u32>,
    /// How big its files are together, in MiB.
    pub size_mib: Option<u64>,
    /// It loads again, smaller: other programs filled the graphics card.
    pub makes_room: bool,
    /// Bhippi runs it itself, so it can be loaded again from the chat.
    /// Another program's model comes back by itself.
    pub ours: bool,
}

/// "34%", or how much is here when the whole is not known.
pub fn download_text(here_mib: u64, size_mib: Option<u64>) -> String {
    match size_mib {
        Some(size) if size > 0 => {
            format!("{:.0}%", (here_mib as f64 / size as f64 * 100.).clamp(0., 100.).floor())
        }
        _ => format!("{:.1} GB so far", here_mib as f64 / 1024.),
    }
}

impl LocalModelState {
    /// A message can go out: it runs, or it is loaded on the way.
    pub fn takes_messages(&self) -> bool {
        matches!(self.phase, LocalPhase::Ready | LocalPhase::Off)
    }

    /// It did not load, and can be told to try again.
    pub fn can_retry(&self) -> bool {
        self.ours && matches!(self.phase, LocalPhase::Failed(_))
    }

    /// Why the send button is off while no message can go out.
    pub fn waits_for(&self) -> &'static str {
        match self.phase {
            LocalPhase::Missing => "This model is not on this PC yet",
            LocalPhase::Downloading(_) => "Ready as soon as the model is downloaded",
            LocalPhase::Failed(_) if self.ours => "The model did not load: press Try again",
            LocalPhase::Failed(_) => "This model cannot be used right now",
            _ => "Ready as soon as the model is loaded",
        }
    }

    /// Tokens in the context and its size. `used` and `limit` are the
    /// agent's own reading; before the first one, a chat at work shows what
    /// the model has now (it may be another chat's when this one is quiet).
    pub fn context_reading(
        &self,
        used: Option<u64>,
        limit: Option<u64>,
        working: bool,
    ) -> Option<(u64, u64)> {
        let known = |n: &u64| *n > 0;
        let limit = limit.filter(known).or(self.context.filter(known))?;
        let now = self.used.filter(|_| working);
        Some((used.filter(known).or(now).unwrap_or(0), limit))
    }
}

/// "2.5 tok/s", "71 tok/s".
pub fn speed_text(speed: f64) -> String {
    if speed < 10. { format!("{speed:.1} tok/s") } else { format!("{speed:.0} tok/s") }
}

/// The colour of a meter filled to `pct`.
pub fn level_color(pct: f64, theme: &Theme) -> Rgba {
    match LimitLevel::of(pct) {
        LimitLevel::Normal => theme.accent,
        LimitLevel::Warning => theme.progress,
        LimitLevel::Critical => theme.danger,
    }
}

/// The colour of a percentage read as text (amber and red keep 4.5:1).
pub fn level_text_color(pct: f64, theme: &Theme) -> Rgba {
    match LimitLevel::of(pct) {
        LimitLevel::Normal => theme.text_muted,
        LimitLevel::Warning => theme.warn,
        LimitLevel::Critical => theme.danger,
    }
}

/// "Resets Sat 4:30 PM" in `tz`; "Reset since" once the time passed;
/// "" when unknown.
pub fn reset_text<Tz: TimeZone>(resets_at: Option<i64>, now: i64, tz: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let Some(at) = resets_at else { return String::new() };
    if at <= now {
        return "Reset since".into();
    }
    match DateTime::from_timestamp(at, 0) {
        Some(utc) => format!("Resets {}", utc.with_timezone(tz).format("%a %-I:%M %p")),
        None => String::new(),
    }
}

/// [`reset_text`] in the local time zone.
pub fn reset_text_local(resets_at: Option<i64>, now: i64) -> String {
    reset_text(resets_at, now, &chrono::Local)
}

/// "in 25 min", "in 3 h", "in 2 d" until a reset.
pub fn reset_in(resets_at: i64, now: i64) -> String {
    let secs = (resets_at - now).max(0);
    if secs < 3_600 {
        format!("in {} min", ((secs + 59) / 60).max(1))
    } else if secs < 86_400 {
        format!("in {} h", (secs + 1_800) / 3_600)
    } else {
        format!("in {} d", (secs + 43_200) / 86_400)
    }
}

/// "Updated just now", "Updated 2 min ago", "Updated 3 h ago".
pub fn updated_text(updated_at_ms: i64, now_ms: i64) -> String {
    let secs = (now_ms - updated_at_ms).max(0) / 1000;
    if secs < 60 {
        "Updated just now".into()
    } else if secs < 3_600 {
        format!("Updated {} min ago", secs / 60)
    } else if secs < 86_400 {
        format!("Updated {} h ago", secs / 3_600)
    } else {
        format!("Updated {} d ago", secs / 86_400)
    }
}

/// "102k", "1.2M": a token count in a few characters.
pub fn tokens_short(n: u64) -> String {
    if n >= 1_000_000 {
        let m = n as f64 / 1_000_000.;
        if m >= 10. { format!("{m:.0}M") } else { format!("{m:.1}M").replace(".0M", "M") }
    } else if n >= 1_000 {
        format!("{}k", (n + 500) / 1_000)
    } else {
        n.to_string()
    }
}

/// A window's name in a few characters: "5-hour", "Weekly".
pub fn short_label(label: &str) -> &str {
    let head = label.split(" · ").next().unwrap_or(label);
    head.strip_suffix(" limit").unwrap_or(head)
}

/// The chat header's chip: the account's first two windows
/// ("5-hour 3% · Weekly 79%"); `None` without windows.
pub fn chip_text(snapshot: &LimitsSnapshot, now: i64) -> Option<String> {
    let parts: Vec<String> = snapshot
        .windows
        .iter()
        .take(2)
        .map(|w| format!("{} {}%", short_label(&w.label), w.shown_pct(now)))
        .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// The ring's tooltip: "Weekly · all models 79% · resets Sat 4:30 PM".
pub fn ring_hint(window: &LimitWindow, now: i64) -> String {
    let reset = reset_text_local(window.resets_at, now);
    let mut hint = format!("{} {}% used", window.label, window.shown_pct(now));
    if !reset.is_empty() {
        hint.push_str(&format!(" · {}", reset.replacen("Resets", "resets", 1)));
    }
    hint
}

/// A thin bar filled to `pct` (0–100) in `color`.
pub fn bar(pct: f64, color: Rgba, theme: &Theme) -> Div {
    let fill = (pct / 100.).clamp(0., 1.) as f32;
    div()
        .w_full()
        .h(px(BAR_H))
        .rounded_full()
        .bg(theme.bg_active)
        .overflow_hidden()
        .child(div().h_full().w(relative(fill)).rounded_full().bg(color))
}

/// One meter: "label · Resets … · N%" over a thin bar.
pub fn meter_row(
    label: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    pct: f64,
    shown: u8,
    theme: &Theme,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(SPACE_MD - 2.))
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(SPACE_MD))
                .text_size(px(TEXT_UI))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_color(theme.text)
                        .child(label.into()),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_faint)
                        .child(detail.into()),
                )
                .child(
                    div()
                        .flex_none()
                        .min_w(px(34.))
                        .flex()
                        .justify_end()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(level_text_color(pct, theme))
                        .child(format!("{shown}%")),
                ),
        )
        .child(bar(pct, level_color(pct, theme), theme))
}

/// A limit window's meter at `now`.
pub fn window_row(window: &LimitWindow, now: i64, theme: &Theme) -> Div {
    let pct = window.used_at(now);
    meter_row(
        window.label.clone(),
        reset_text_local(window.resets_at, now),
        pct,
        window.shown_pct(now),
        theme,
    )
}

#[cfg(test)]
mod tests {
    use chrono::FixedOffset;

    use super::*;

    /// 2026-11-27 (a Friday) 12:00:00 UTC.
    const NOW: i64 = 1_795_780_800;

    #[test]
    fn reset_times_are_local() {
        let utc = FixedOffset::east_opt(0).unwrap();
        let ist = FixedOffset::east_opt(5 * 3600 + 1800).unwrap();
        let pst = FixedOffset::west_opt(8 * 3600).unwrap();
        // The captured Claude reading, in India: what Claude's own popover showed.
        assert_eq!(reset_text(Some(1_795_805_400), NOW, &ist), "Resets Sat 12:20 AM");
        assert_eq!(reset_text(Some(1_795_863_600), NOW, &ist), "Resets Sat 4:30 PM");
        assert_eq!(reset_text(Some(1_795_805_400), NOW, &utc), "Resets Fri 6:50 PM");
        // Saturday 2026-11-28 18:50 UTC.
        let at = NOW + 30 * 3600 + 50 * 60;
        assert_eq!(reset_text(Some(at), NOW, &utc), "Resets Sat 6:50 PM");
        assert_eq!(reset_text(Some(at), NOW, &ist), "Resets Sun 12:20 AM");
        assert_eq!(reset_text(Some(at), NOW, &pst), "Resets Sat 10:50 AM");
        assert_eq!(reset_text(Some(NOW - 1), NOW, &utc), "Reset since");
        assert_eq!(reset_text(None, NOW, &utc), "");
    }

    #[test]
    fn relative_and_updated_words() {
        assert_eq!(reset_in(NOW + 90, NOW), "in 2 min");
        assert_eq!(reset_in(NOW + 2 * 3600 + 10, NOW), "in 2 h");
        assert_eq!(reset_in(NOW + 3 * 86_400, NOW), "in 3 d");
        let now_ms = NOW * 1000;
        assert_eq!(updated_text(now_ms - 5_000, now_ms), "Updated just now");
        assert_eq!(updated_text(now_ms - 125_000, now_ms), "Updated 2 min ago");
        assert_eq!(updated_text(now_ms - 3 * 3_600_000, now_ms), "Updated 3 h ago");
        assert_eq!(updated_text(now_ms - 50 * 3_600_000, now_ms), "Updated 2 d ago");
        assert_eq!(updated_text(now_ms + 1_000, now_ms), "Updated just now");
    }

    #[test]
    fn colours_follow_the_level() {
        let theme = Theme::dark();
        assert_eq!(level_color(3., &theme), theme.accent);
        assert_eq!(level_color(79., &theme), theme.progress);
        assert_eq!(level_color(95., &theme), theme.danger);
        assert_eq!(level_text_color(3., &theme), theme.text_muted);
        assert_eq!(level_text_color(79., &theme), theme.warn);
    }

    #[test]
    fn short_token_counts() {
        assert_eq!(tokens_short(950), "950");
        assert_eq!(tokens_short(102_400), "102k");
        assert_eq!(tokens_short(200_000), "200k");
        assert_eq!(tokens_short(1_000_000), "1M");
        assert_eq!(tokens_short(1_250_000), "1.2M");
        assert_eq!(tokens_short(12_000_000), "12M");
    }

    #[test]
    fn header_chip_lists_the_first_two_windows() {
        let w = |label: &str, pct: f64| LimitWindow {
            kind: label.into(),
            label: label.into(),
            used_pct: pct,
            resets_at: None,
        };
        let snap = LimitsSnapshot {
            agent_id: "claude".into(),
            plan: None,
            windows: vec![
                w("5-hour limit", 3.),
                w("Weekly · all models", 79.),
                w("Weekly · Opus", 10.),
            ],
            updated_at_ms: 0,
        };
        assert_eq!(chip_text(&snap, NOW).as_deref(), Some("5-hour 3% · Weekly 79%"));
        assert_eq!(chip_text(&LimitsSnapshot { windows: Vec::new(), ..snap }, NOW), None);
        assert_eq!(short_label("Weekly limit · GPT-5.5"), "Weekly");
    }

    #[test]
    fn a_first_answer_shows_the_context_as_it_fills() {
        let model =
            LocalModelState { context: Some(64_000), used: Some(9_000), ..Default::default() };
        assert_eq!(model.context_reading(None, None, true), Some((9_000, 64_000)));
        assert_eq!(model.context_reading(None, None, false), Some((0, 64_000)), "a quiet chat");
        let agent = model.context_reading(Some(12_000), Some(60_000), true);
        assert_eq!(agent, Some((12_000, 60_000)), "the agent's own reading");
        assert_eq!(LocalModelState::default().context_reading(Some(5), None, true), None);
    }

    #[test]
    fn only_bhippis_own_failed_model_is_tried_again() {
        let model = |phase, ours| LocalModelState { phase, ours, ..Default::default() };
        let failed = || LocalPhase::Failed("no".into());
        assert!(model(failed(), true).can_retry());
        assert!(!model(failed(), false).can_retry());
        assert!(!model(LocalPhase::Loading, true).can_retry());
        assert_ne!(
            model(failed(), true).waits_for(),
            model(LocalPhase::Loading, true).waits_for(),
            "nothing is loading"
        );
    }

    #[test]
    fn ring_hint_names_the_window() {
        let w = LimitWindow {
            kind: "seven_day".into(),
            label: "Weekly · all models".into(),
            used_pct: 79.,
            resets_at: None,
        };
        assert_eq!(ring_hint(&w, NOW), "Weekly · all models 79% used");
    }
}
