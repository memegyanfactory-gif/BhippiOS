//! The Usage panel's "Turns" section (harness plan H0.2): one card per agent
//! and model over the last 7 days, from the per-turn metrics the store keeps
//! (`Store::refresh_turn_metrics`): how many turns ended well, how long they
//! took, how soon the first output came, tool errors, retries, cache hits
//! and cost. Labels are muted, values clear; each label has a tooltip that
//! says how it is measured.

use bhippi_store::{TurnMetrics, TurnTotals, totals_by_agent};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{self, tooltip};
use bhippi_ui::theme::{
    CARD_PAD, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_CAPS, TEXT_HEADING, TEXT_META, TEXT_UI,
    Theme,
};
use gpui::{AnyElement, FontWeight, div, prelude::*, px};

/// The days the section covers.
pub(super) const TURN_DAYS: i64 = 7;

fn seconds(ms: i64) -> String {
    if ms >= 60_000 {
        format!("{:.1} min", ms as f64 / 60_000.)
    } else {
        format!("{:.1} s", ms as f64 / 1000.)
    }
}

fn percent(v: Option<f64>) -> String {
    v.map_or_else(|| "–".into(), |v| format!("{:.0}%", v * 100.))
}

/// The pairs shown on a card, in order: (icon, label, value, how it is measured).
pub(super) fn pairs(t: &TurnTotals) -> Vec<(Icon, &'static str, String, &'static str)> {
    vec![
        (
            Icon::CircleCheck,
            "Succeeded",
            format!(
                "{} {}",
                percent(t.success_rate()),
                format_args!("({}/{})", t.ok, t.turns - t.interrupted)
            ),
            "Turns that ended without an error; stopped turns are left out",
        ),
        (
            Icon::Loader,
            "Median time",
            t.median_wall_ms.map_or_else(|| "–".into(), seconds),
            "From the message to the end of the turn",
        ),
        (
            Icon::Zap,
            "First output",
            t.median_first_output_ms.map_or_else(|| "–".into(), seconds),
            "Median time to the first stored step (thinking, a tool or a reply)",
        ),
        (
            Icon::AlertTriangle,
            "Tool errors",
            format!("{} of {}", t.tool_errors, t.tool_calls),
            "Tool calls that failed, of all tool calls",
        ),
        (
            Icon::Refresh,
            "Retries",
            t.retries.to_string(),
            "Account switches and resumes inside a turn",
        ),
        (
            Icon::Gauge,
            "Cache hits",
            percent(t.cache_hit_rate()),
            "Prompt tokens served from the cache",
        ),
        (
            Icon::Key,
            "Cost",
            if t.cost_usd > 0. { format!("${:.2}", t.cost_usd) } else { "–".into() },
            "What the CLI reported (Claude Code); others report none",
        ),
        (
            Icon::AlertCircle,
            "Errors / limits",
            format!("{} / {}", t.errors, t.limits),
            "Turns that ended in an error, and turns no account could run",
        ),
    ]
}

/// The section: a title line and the cards (`tab`: only that agent).
pub(super) fn render(turns: &[TurnMetrics], tab: Option<&str>, theme: &Theme) -> AnyElement {
    let shown: Vec<TurnMetrics> =
        turns.iter().filter(|t| tab.is_none_or(|a| a == t.agent_id)).cloned().collect();
    let totals = totals_by_agent(&shown);
    let title = div()
        .flex()
        .items_baseline()
        .gap(px(SPACE_MD))
        .child(div().text_size(px(TEXT_HEADING)).font_weight(FontWeight::SEMIBOLD).child("Turns"))
        .child(div().text_size(px(TEXT_META)).text_color(theme.text_muted).child(format!(
            "Last {TURN_DAYS} days · {} turn{} · per agent and model",
            shown.len(),
            if shown.len() == 1 { "" } else { "s" }
        )));
    let mut cards = div().flex().flex_wrap().gap(px(SPACE_LG));
    if totals.is_empty() {
        cards = cards.child(
            kit::card(theme)
                .flex_1()
                .p(px(CARD_PAD))
                .flex_row()
                .items_center()
                .gap(px(SPACE_SM))
                .child(icon(Icon::Info).size(px(14.)).text_color(theme.text_muted))
                .child(
                    div()
                        .text_size(px(TEXT_UI))
                        .text_color(theme.text_muted)
                        .child("No finished turns in the last 7 days."),
                ),
        );
    }
    for (ix, t) in totals.iter().enumerate() {
        cards = cards.child(card(ix, t, theme));
    }
    div().flex().flex_col().gap(px(SPACE_MD)).child(title).child(cards).into_any_element()
}

fn card(ix: usize, t: &TurnTotals, theme: &Theme) -> AnyElement {
    let header = div()
        .flex()
        .items_center()
        .gap(px(SPACE_SM))
        .pb(px(SPACE_MD))
        .border_b_1()
        .border_color(theme.border)
        .children(bhippi_ui::logos::provider_logo(&t.agent_id).map(super::usage_pane::logo_tile))
        .child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(TEXT_UI))
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(t.agent_id.clone()),
                )
                .child(
                    div()
                        .text_size(px(TEXT_CAPS))
                        .text_color(theme.text_muted)
                        .truncate()
                        .child(t.model.clone().unwrap_or_else(|| "default model".into())),
                ),
        )
        .child(div().flex_1())
        .child(
            div()
                .px(px(SPACE_SM))
                .py(px(2.))
                .rounded_full()
                .bg(theme.bg_active)
                .text_size(px(TEXT_CAPS))
                .text_color(theme.text_muted)
                .child(format!("{} turn{}", t.turns, if t.turns == 1 { "" } else { "s" })),
        );
    let mut grid = div().flex().flex_wrap().pt(px(SPACE_MD)).gap_y(px(SPACE_MD));
    for (n, (glyph, label, value, how)) in pairs(t).into_iter().enumerate() {
        grid = grid.child(
            div()
                .id(("turn-pair", ix * 16 + n))
                .w(relative_half())
                .flex()
                .items_start()
                .gap(px(SPACE_SM))
                .pr(px(SPACE_SM))
                .tooltip(tooltip(how))
                .child(icon(glyph).size(px(13.)).mt(px(2.)).text_color(theme.text_muted))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(SPACE_XS / 2.))
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(TEXT_CAPS))
                                .text_color(theme.text_muted)
                                .truncate()
                                .child(label),
                        )
                        .child(
                            div()
                                .text_size(px(TEXT_UI))
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(value),
                        ),
                ),
        );
    }
    kit::card(theme)
        .flex_1()
        .min_w(px(280.))
        .max_w(px(420.))
        .p(px(CARD_PAD))
        .child(header)
        .child(grid)
        .into_any_element()
}

fn relative_half() -> gpui::DefiniteLength {
    gpui::relative(0.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_card_shows_eight_labelled_values() {
        let t = TurnTotals {
            agent_id: "claude".into(),
            turns: 4,
            ok: 3,
            interrupted: 1,
            median_wall_ms: Some(65_000),
            median_first_output_ms: Some(1_200),
            tool_calls: 10,
            tool_errors: 1,
            input_tokens: 100,
            cache_tokens: 300,
            cost_usd: 0.5,
            ..TurnTotals::default()
        };
        let p = pairs(&t);
        assert_eq!(p.len(), 8);
        assert_eq!(p[0].2, "100% (3/3)");
        assert_eq!(p[1].2, "1.1 min");
        assert_eq!(p[2].2, "1.2 s");
        assert_eq!(p[5].2, "75%");
        assert_eq!(p[6].2, "$0.50");
    }
}
