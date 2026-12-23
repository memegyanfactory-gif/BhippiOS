//! The model picker's account rows and usage rings (the owner's mix,
//! docs/ui-mix-plan.md M5).
//!
//! An agent with several accounts shows one mark in the rail; its accounts
//! are small rows over the model list (name, and what each limit window has
//! left). A model whose provider reports a limit of its own ("Weekly ·
//! Opus") carries a ring. Nothing is drawn for a limit nobody reported.

use bhippi_protocol::{LimitWindow, LimitsSnapshot};
use gpui::{Context, Div, FontWeight, Stateful, div, prelude::*, px, svg};

use super::ChatView;
use crate::composer::ProviderOption;
use crate::icons::{Icon, icon};
use crate::kit::tooltip;
use crate::theme::{RADIUS_SM, TEXT_META, Theme};

/// Height of one account row.
const ACCOUNT_ROW_H: f32 = 26.;
/// Account rows shown before the strip scrolls.
const ACCOUNT_ROWS_MAX: f32 = 3.;

/// The limit window that is this model's own: the one whose label names the
/// model's family ("Weekly · Opus" for "Opus 5.5"). `None` when the provider
/// reported no such window.
pub fn model_window<'a>(usage: &'a LimitsSnapshot, model_name: &str) -> Option<&'a LimitWindow> {
    let family = model_name
        .split(|c: char| !c.is_alphabetic())
        .find(|word| word.len() >= 4 && !word.eq_ignore_ascii_case("default"))?
        .to_lowercase();
    usage.windows.iter().find(|w| {
        w.label.to_lowercase().split(|c: char| !c.is_alphabetic()).any(|word| word == family)
    })
}

/// What an account has left, per window: "5-hour 62% left · Weekly 20% left".
pub fn left_text(usage: &LimitsSnapshot, now: i64) -> Option<String> {
    let parts: Vec<String> = usage
        .windows
        .iter()
        .take(2)
        .map(|w| {
            let left = 100u8.saturating_sub(w.shown_pct(now));
            format!("{} {left}% left", crate::limits::short_label(&w.label))
        })
        .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// A small ring filled to what `window` has used, in its level's colour.
pub fn usage_ring(window: &LimitWindow, now: i64, size: f32, theme: &Theme) -> Div {
    let pct = window.used_at(now);
    div()
        .relative()
        .flex_none()
        .size(px(size))
        .child(
            svg()
                .path(crate::icons::ring_track_path())
                .absolute()
                .size(px(size))
                .text_color(theme.bg_active),
        )
        .child(
            svg()
                .path(crate::icons::ring_path(bhippi_protocol::percent_floor(pct)))
                .absolute()
                .size(px(size))
                .text_color(crate::limits::level_color(pct, theme)),
        )
}

impl ChatView {
    /// "Account" beside the picker's header: opens the form for another
    /// account. A provider that keeps one sign-in says so instead.
    pub(super) fn add_account_button(
        &self,
        provider: &ProviderOption,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (agent_id, name) = (provider.id.clone(), provider.name.clone());
        let hover = theme.bg_hover;
        if self.account_add(&provider.id).is_none() {
            return div()
                .id("picker-one-account")
                .flex()
                .flex_none()
                .items_center()
                .gap(px(4.))
                .px(px(8.))
                .py(px(4.))
                .tooltip(tooltip(format!(
                    "{} keeps a single sign-in, so a second account cannot be added here",
                    provider.name
                )))
                .child(icon(Icon::Shield).size(px(12.)).text_color(theme.text_faint))
                .child("One account");
        }
        div()
            .id("picker-add-account")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .px(px(8.))
            .py(px(4.))
            .rounded(px(RADIUS_SM))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .tooltip(tooltip(format!("Add another {} account", provider.name)))
            .child(icon(Icon::Plus).size(px(12.)).text_color(theme.text_muted))
            .child("Account")
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.open_new_account(agent_id.clone(), name.clone(), window, cx);
            }))
    }

    /// The accounts of the agent whose tab is open, as small rows; `None`
    /// when it has a single account.
    pub(super) fn render_account_rows(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let providers = self.picker.providers();
        let tab = self.picker.tab();
        let agent = &providers.get(tab)?.id;
        let tiles: Vec<(usize, &ProviderOption)> = providers
            .iter()
            .enumerate()
            .filter(|(_, p)| p.id == *agent && p.account.is_some())
            .collect();
        if tiles.len() < 2 {
            return None;
        }
        let now = bhippi_protocol::now_ms() / 1000;
        let hover = theme.bg_hover;
        let shown = (tiles.len() as f32).min(ACCOUNT_ROWS_MAX);
        let rows = tiles.into_iter().map(|(ix, tile)| {
            let account = tile.account.as_ref().expect("filtered above");
            let selected = ix == tab;
            let ready = tile.status.is_ready();
            let usage = tile.usage.as_ref().map(|u| &u.0);
            let fullest = usage.and_then(|u| u.most_used(now));
            let left = if ready {
                usage.and_then(|u| left_text(u, now))
            } else {
                Some("Signed out".to_string())
            };
            div()
                .id(("picker-account", ix))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .h(px(ACCOUNT_ROW_H))
                .px(px(8.))
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .when(selected, |row| row.bg(theme.bg_active))
                .when(!selected, |row| row.hover(move |s| s.bg(hover)))
                .when(!ready, |row| row.opacity(0.6))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(16.))
                        .rounded_full()
                        .bg(if selected { theme.bg_hover } else { theme.bg_active })
                        .text_size(px(9.))
                        .text_color(theme.text_muted)
                        .child(account.badge.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(if selected { theme.text } else { theme.text_muted })
                        .when(selected, |label| label.font_weight(FontWeight::MEDIUM))
                        .child(account.label.clone()),
                )
                .children(
                    left.map(|left| div().flex_none().text_color(theme.text_faint).child(left)),
                )
                .children(fullest.map(|window| usage_ring(window, now, 16., theme)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.picker.select_tab(ix);
                    this.apply_picker_action(crate::composer::PickerAction::None, window, cx);
                }))
        });
        Some(
            div()
                .id("picker-accounts")
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(2.))
                .max_h(px(shown * (ACCOUNT_ROW_H + 2.)))
                .mx_1p5()
                .mb_1()
                .overflow_y_scroll()
                .text_size(px(TEXT_META))
                .children(rows),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(label: &str, used: f64) -> LimitWindow {
        LimitWindow { kind: String::new(), label: label.into(), used_pct: used, resets_at: None }
    }

    fn usage() -> LimitsSnapshot {
        LimitsSnapshot {
            agent_id: "claude".into(),
            plan: None,
            windows: vec![
                window("5-hour limit", 38.),
                window("Weekly · all models", 80.),
                window("Weekly · Opus", 91.),
            ],
            updated_at_ms: 0,
        }
    }

    #[test]
    fn a_model_ring_needs_a_window_of_its_own() {
        let usage = usage();
        assert_eq!(
            model_window(&usage, "Opus 5.5").map(|w| w.label.as_str()),
            Some("Weekly · Opus")
        );
        // No window names Sonnet, and "models" is not a model.
        assert!(model_window(&usage, "Sonnet 5.5").is_none());
        assert!(model_window(&usage, "Default (recommended)").is_none());
        assert!(model_window(&usage, "o3").is_none());
    }

    #[test]
    fn what_is_left_per_window() {
        assert_eq!(left_text(&usage(), 0).as_deref(), Some("5-hour 62% left · Weekly 20% left"));
        let none = LimitsSnapshot { windows: Vec::new(), ..usage() };
        assert_eq!(left_text(&none, 0), None);
    }
}
