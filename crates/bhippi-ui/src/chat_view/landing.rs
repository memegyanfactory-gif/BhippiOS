//! The landing check on a turn (harness plan H2): a small pill under the
//! turn, green check "Checked · 3 passed" or amber "Check failed · 1 of 3",
//! that opens into a card with one label / value row per check (Files,
//! Build, Plan boxes, Claims). The follow-up Bhippi sends after a failed
//! check shows as a compact chip, like a quality pass, not its long prompt.

use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px, relative};

use super::ChatView;
use crate::icons::{Icon, icon};
use crate::kit::tooltip;
use crate::theme::{RADIUS, SPACE_SM, TEXT_META, Theme};
use crate::transcript::Landing;

/// The start of the follow-up message (as `bhippi_core::landing::FOLLOW_UP_TAG`).
pub const FOLLOW_UP_TAG: &str = "[Landing check]";

/// The pill's words: (title, how many).
pub fn summary(landing: &Landing) -> (String, String) {
    let total = landing.checks.len();
    let failed = landing.checks.iter().filter(|c| !c.ok).count();
    if failed == 0 {
        ("Checked".into(), format!("{total} passed"))
    } else {
        ("Check failed".into(), format!("{failed} of {total}"))
    }
}

/// The follow-up's chip, when `text` is one.
pub fn follow_up_chip(text: &str, theme: &Theme) -> Option<AnyElement> {
    if !text.trim_start().starts_with(FOLLOW_UP_TAG) {
        return None;
    }
    Some(
        div()
            .flex()
            .justify_end()
            .w_full()
            .child(
                div()
                    .id("landing-follow-up")
                    .flex()
                    .items_center()
                    .gap(px(SPACE_SM))
                    .h(px(26.))
                    .px(px(10.))
                    .rounded_full()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.bg_raised)
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child(icon(Icon::ShieldCheck).size(px(13.)).text_color(theme.text_muted))
                    .child("Asked to fix what the check found")
                    .tooltip(tooltip("Bhippi sent this once, after a failed landing check")),
            )
            .into_any_element(),
    )
}

impl ChatView {
    /// The pill, and under it the card with every check while open.
    pub(super) fn render_landing(
        &self,
        landing: &Landing,
        ix: usize,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = format!("landing-{ix}");
        let open = self.expanded.contains(&key);
        let (title, count) = summary(landing);
        let (glyph, tint) = if landing.ok {
            (Icon::CircleCheck, theme.success)
        } else {
            (Icon::AlertTriangle, theme.warn)
        };
        let pill = div()
            .id(("landing-pill", ix))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .h(px(26.))
            .px(px(10.))
            .rounded_full()
            .border_1()
            .border_color(theme.border)
            .bg(if open { theme.bg_hover } else { theme.bg_raised })
            .hover(|s| s.bg(theme.bg_hover))
            .cursor_pointer()
            .text_size(px(TEXT_META))
            .child(icon(glyph).size(px(13.)).text_color(tint))
            .child(div().font_weight(FontWeight::MEDIUM).text_color(theme.text).child(title))
            .child(div().w(px(1.)).h(px(12.)).bg(theme.border))
            .child(div().text_color(theme.text_muted).child(count))
            .child(
                icon(if open { Icon::ChevronUp } else { Icon::ChevronDown })
                    .size(px(12.))
                    .text_color(theme.text_faint),
            )
            .tooltip(tooltip(if open {
                "Hide the landing check"
            } else {
                "What Bhippi checked of this turn's claims, by code"
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.expanded.remove(&key) {
                    this.expanded.insert(key.clone());
                }
                cx.notify();
            }));
        let mut column =
            div().flex().flex_col().items_start().gap(px(SPACE_SM)).w_full().child(pill);
        if open {
            column = column.child(card(landing, theme));
        }
        column.into_any_element()
    }
}

/// One row per check: a muted label, a pass or fail mark, the detail.
fn card(landing: &Landing, theme: &Theme) -> impl IntoElement {
    let mut card = div()
        .flex()
        .flex_col()
        .w_full()
        .rounded(px(RADIUS))
        .border_1()
        .border_color(theme.border)
        .bg(theme.bg_raised);
    for (i, check) in landing.checks.iter().enumerate() {
        let (glyph, tint) =
            if check.ok { (Icon::Check, theme.success) } else { (Icon::AlertTriangle, theme.warn) };
        let row = div()
            .flex()
            .items_start()
            .gap(px(10.))
            .px(px(12.))
            .py(px(8.))
            .when(i > 0, |r| r.border_t_1().border_color(theme.border))
            .text_size(px(TEXT_META))
            .line_height(relative(1.45))
            .child(
                div().flex_none().w(px(78.)).text_color(theme.text_muted).child(check.kind.label()),
            )
            .child(div().flex_none().pt(px(2.)).child(icon(glyph).size(px(12.)).text_color(tint)))
            .child(div().flex_1().min_w_0().text_color(theme.text).child(check.detail.clone()));
        card = card.child(row);
    }
    card
}

#[cfg(test)]
mod tests {
    use bhippi_protocol::{LandingItem, LandingKind};

    use super::*;

    fn item(kind: LandingKind, ok: bool) -> LandingItem {
        LandingItem { kind, ok, detail: String::new() }
    }

    #[test]
    fn the_pill_counts_what_failed() {
        let passed = Landing { ok: true, checks: vec![item(LandingKind::Files, true)] };
        assert_eq!(summary(&passed), ("Checked".into(), "1 passed".into()));
        let failed = Landing {
            ok: false,
            checks: vec![
                item(LandingKind::Files, true),
                item(LandingKind::Plan, false),
                item(LandingKind::Claims, true),
            ],
        };
        assert_eq!(summary(&failed), ("Check failed".into(), "1 of 3".into()));
    }

    #[test]
    fn only_the_follow_up_is_a_chip() {
        let theme = Theme::dark();
        assert!(follow_up_chip("[Landing check] Bhippi checked …", &theme).is_some());
        assert!(follow_up_chip("please check the landing page", &theme).is_none());
    }
}
