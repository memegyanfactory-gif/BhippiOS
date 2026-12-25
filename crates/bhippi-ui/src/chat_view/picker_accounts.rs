//! The model picker's account rows and usage rings (the owner's mix,
//! docs/ui-mix-plan.md M5).
//!
//! An agent with several accounts shows one mark in the rail; its accounts
//! are round marks over the model list, each in a ring of what it has used
//! (names and numbers on hover). A model whose provider reports a limit of its own ("Weekly ·
//! Opus") carries a ring. Nothing is drawn for a limit nobody reported.

use bhippi_protocol::{LimitWindow, LimitsSnapshot};
use gpui::{Context, Div, FontWeight, div, prelude::*, px, svg};

use super::ChatView;
use crate::icons::Icon;
use crate::kit::{icon_button, tooltip};
use crate::theme::{TEXT_META, Theme};

/// Side of one account's round mark.
const ACCOUNT: f32 = 28.;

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

/// The letter each account wears: the first of its name, or its number
/// where two would wear the same.
pub fn account_marks(accounts: &[(&str, &str)]) -> Vec<String> {
    let letter = |label: &str| {
        let first = label.chars().find(|c| c.is_alphanumeric());
        first.map(|c| c.to_uppercase().to_string()).unwrap_or_default()
    };
    let letters: Vec<String> = accounts.iter().map(|(label, _)| letter(label)).collect();
    accounts
        .iter()
        .zip(&letters)
        .map(|((_, number), own)| {
            let alone = !own.is_empty() && letters.iter().filter(|l| *l == own).count() == 1;
            if alone { own.clone() } else { (*number).to_string() }
        })
        .collect()
}

impl ChatView {
    /// The open agent's accounts as round marks, each in a ring filled to
    /// what it has used, and "+" for another. Names and numbers are in the
    /// tooltips. `None` when there is nothing to pick or add.
    pub(super) fn render_accounts(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<Div> {
        let providers = self.picker.providers();
        let tab = self.picker.tab();
        let agent = providers.get(tab)?;
        let tiles: Vec<_> = providers
            .iter()
            .enumerate()
            .filter(|(_, p)| p.id == agent.id)
            .filter_map(|(ix, p)| p.account.as_ref().map(|account| (ix, p, account)))
            .collect();
        let adds = agent.status.is_ready() && self.account_add(&agent.id).is_some();
        if tiles.is_empty() && !adds {
            return None;
        }
        let names: Vec<(&str, &str)> =
            tiles.iter().map(|(_, _, a)| (a.label.as_ref(), a.badge.as_ref())).collect();
        let marks = account_marks(&names);
        let now = bhippi_protocol::now_ms() / 1000;
        let hover = theme.bg_hover;
        let rings = tiles.into_iter().zip(marks).map(|((ix, tile, account), mark)| {
            let selected = ix == tab;
            let ready = tile.status.is_ready();
            let usage = tile.usage.as_ref().map(|u| &u.0);
            let fullest = usage.and_then(|u| u.most_used(now)).filter(|_| ready);
            let state = match usage.and_then(|u| left_text(u, now)) {
                _ if !ready => "signed out".to_string(),
                Some(left) => left,
                None => "limits not known yet".to_string(),
            };
            div()
                .id(("picker-account", ix))
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(ACCOUNT))
                .rounded_full()
                .cursor_pointer()
                .when(selected, |mark| mark.bg(theme.bg_active))
                .when(!selected, |mark| mark.hover(move |s| s.bg(hover)))
                .when(!ready, |mark| mark.opacity(0.5))
                .children(fullest.map(|window| {
                    div().absolute().inset_0().child(usage_ring(window, now, ACCOUNT, theme))
                }))
                .child(
                    div()
                        .text_size(px(TEXT_META))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if selected { theme.text } else { theme.text_faint })
                        .child(mark),
                )
                // The one in use has a dot, as the lit buttons of the top bar.
                .when(selected, |mark| {
                    mark.child(
                        div()
                            .absolute()
                            .right(px(-1.))
                            .bottom(px(-1.))
                            .size(px(9.))
                            .rounded_full()
                            .border_2()
                            .border_color(theme.popover)
                            .bg(theme.accent_green),
                    )
                })
                .tooltip(tooltip(format!("{} \u{b7} {state}", account.label)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.picker.select_tab(ix);
                    this.apply_picker_action(crate::composer::PickerAction::None, window, cx);
                }))
        });
        let (agent_id, name) = (agent.id.clone(), agent.name.clone());
        let add = adds.then(|| {
            icon_button("picker-add-account", Icon::Plus, false, theme)
                .rounded_full()
                .tooltip(tooltip(format!("Add another {name} account")))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.open_new_account(agent_id.clone(), name.clone(), window, cx);
                }))
        });
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.))
                .children(rings)
                .children(add)
                .child(div().w(px(1.)).h(px(18.)).mx(px(2.)).bg(theme.border)),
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
    fn accounts_wear_letters_that_tell_them_apart() {
        let marks = account_marks(&[("Work · w@x", "1"), ("home", "2"), ("wide", "3"), ("·", "4")]);
        assert_eq!(marks, ["1", "H", "3", "4"]);
    }

    #[test]
    fn what_is_left_per_window() {
        assert_eq!(left_text(&usage(), 0).as_deref(), Some("5-hour 62% left · Weekly 20% left"));
        let none = LimitsSnapshot { windows: Vec::new(), ..usage() };
        assert_eq!(left_text(&none, 0), None);
    }
}
