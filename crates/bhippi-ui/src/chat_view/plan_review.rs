//! The plan card: Claude finished planning (`ExitPlanMode`) and asks to go
//! ahead. The plan shows as markdown under a "Plan" header with the three
//! choices of Claude's own app: "Yes, and use Auto mode", "Yes, approve
//! edits manually" and "Keep planning" (which opens a box for what to
//! change). Approving also switches the chat's permission mode. Keys while
//! the card has focus: ↑/↓ move, Enter (or 1–3) chooses, Esc goes back to
//! the composer. Once answered the card folds to what was chosen; its
//! header opens the plan again.

use bhippi_protocol::{PermissionMode, PlanDecision};
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, FontWeight, Hsla, KeyDownEvent,
    SharedString, Window, div, font, prelude::*, px, relative,
};

use super::{ChatView, ChatViewEvent};
use crate::icons::{Icon, icon};
use crate::markdown::{MarkdownStyle, render_markdown};
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::{
    FONT_UI, ICON_SM, RADIUS_LG, RADIUS_SM, SPACE_MD, SPACE_SM, TEXT_META, TEXT_UI, Theme,
    mono_font, ui_prefs,
};
use crate::transcript::{PlanReview, PlanReviewState};

/// The card's choices, in order: label and what it means.
pub const CHOICES: [(&str, &str); 3] = [
    ("Yes, and use Auto mode", "Claude goes ahead and decides by itself when to ask"),
    ("Yes, approve edits manually", "Claude goes ahead and asks before each change"),
    ("Keep planning", "Tell Claude what to change in the plan"),
];

/// The choice at row `row`: approving switches to Auto or Manual; keeping
/// planning carries the typed feedback.
pub fn decision(row: usize, feedback: &str) -> Option<PlanDecision> {
    match row {
        0 => Some(PlanDecision::Approve { mode: PermissionMode::Auto }),
        1 => Some(PlanDecision::Approve { mode: PermissionMode::Ask }),
        2 => Some(PlanDecision::KeepPlanning { feedback: feedback.trim().to_string() }),
        _ => None,
    }
}

/// The folded card's line for what was chosen.
pub fn decided_label(decision: &PlanDecision) -> String {
    match decision {
        PlanDecision::Approve { mode: PermissionMode::Ask } => {
            "Approved · edits approved manually".into()
        }
        PlanDecision::Approve { mode } => {
            format!("Approved · {} mode", crate::composer::mode_label(*mode))
        }
        PlanDecision::KeepPlanning { .. } => "Kept planning".into(),
    }
}

/// The live card's state: the highlighted choice, the feedback box and focus.
pub(super) struct PlanUi {
    pub approval_id: String,
    pub cursor: usize,
    /// "Keep planning" was chosen: its box is open for what to change.
    pub feedback_open: bool,
    pub feedback: Entity<TextInput>,
    pub focus: FocusHandle,
    /// Take focus at the next draw (the card just appeared).
    pub focus_next: bool,
    /// Focus the feedback box at the next draw (it just opened).
    pub focus_feedback: bool,
    _subscription: gpui::Subscription,
}

impl PlanUi {
    /// The card or its feedback box has focus.
    pub fn has_focus(&self, window: &Window, cx: &App) -> bool {
        self.focus.is_focused(window) || self.feedback.focus_handle(cx).is_focused(window)
    }
}

impl ChatView {
    /// Keeps the live card in step with the newest plan waiting for a go-ahead.
    pub(super) fn sync_plan_review(&mut self, cx: &mut Context<Self>) {
        let pending = self.transcript.pending_plan_review().map(|r| r.approval_id.clone());
        match (pending, &self.plan_ui) {
            (None, None) => {}
            (None, Some(_)) => self.plan_ui = None,
            (Some(id), Some(ui)) if ui.approval_id == id => {}
            (Some(id), _) => {
                let feedback = cx.new(|cx| {
                    let mut input = TextInput::new(cx);
                    input.set_placeholder("What should change in the plan?", cx);
                    input
                });
                let subscription = cx.subscribe(&feedback, |this, _, event, cx| {
                    if let TextInputEvent::Submit(_) = event {
                        this.choose_plan(2, cx);
                    }
                });
                self.plan_ui = Some(PlanUi {
                    approval_id: id,
                    cursor: 0,
                    feedback_open: false,
                    feedback,
                    focus: cx.focus_handle(),
                    focus_next: true,
                    focus_feedback: false,
                    _subscription: subscription,
                });
            }
        }
    }

    /// Records the user's choice on a plan and tells the host: `DecidePlan`,
    /// and for a go-ahead `ChooseMode` with the chat's new mode (the
    /// composer's mode chip follows). Does nothing for unknown or decided ones.
    pub fn decide_plan(
        &mut self,
        approval_id: &str,
        decision: PlanDecision,
        cx: &mut Context<Self>,
    ) {
        if let Some(ix) = self.transcript.decide_plan(approval_id, decision.clone()) {
            self.remeasure_from(ix, 0);
            cx.emit(ChatViewEvent::DecidePlan {
                approval_id: approval_id.to_string(),
                decision: decision.clone(),
            });
            if let PlanDecision::Approve { mode } = decision {
                self.picker.set_mode(mode);
                cx.emit(ChatViewEvent::ChooseMode(mode));
            }
            self.sync_plan_review(cx);
            self.sync_live(cx);
        }
        cx.notify();
    }

    /// Row `row` chosen (Enter, a click, a digit). "Keep planning" first
    /// opens its box; chosen again (or Enter in the box) it sends.
    fn choose_plan(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(ui) = self.plan_ui.as_mut() else { return };
        ui.cursor = row;
        if row == 2 && !ui.feedback_open {
            ui.feedback_open = true;
            ui.focus_feedback = true;
            self.remeasure_plan();
            cx.notify();
            return;
        }
        let feedback = ui.feedback.read(cx).text().to_string();
        let id = ui.approval_id.clone();
        if let Some(decision) = decision(row, &feedback) {
            self.decide_plan(&id, decision, cx);
            self.focus_input_next = true;
        }
    }

    fn remeasure_plan(&mut self) {
        let Some(ui) = &self.plan_ui else { return };
        let ix = self.transcript.items().iter().position(|item| {
            matches!(item, crate::transcript::TranscriptItem::PlanReview(r) if r.approval_id == ui.approval_id)
        });
        if let Some(ix) = ix {
            self.remeasure_from(ix, 0);
        }
    }

    fn on_plan_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ui) = self.plan_ui.as_mut() else { return };
        // Keys typed in the feedback box are the box's.
        if !ui.focus.is_focused(window) {
            return;
        }
        match event.keystroke.key.as_str() {
            "up" => ui.cursor = ui.cursor.saturating_sub(1),
            "down" => ui.cursor = (ui.cursor + 1).min(CHOICES.len() - 1),
            "enter" => {
                let row = ui.cursor;
                cx.stop_propagation();
                self.choose_plan(row, cx);
                return;
            }
            key @ ("1" | "2" | "3") => {
                let row = key.parse::<usize>().unwrap_or(1) - 1;
                cx.stop_propagation();
                self.choose_plan(row, cx);
                return;
            }
            _ => return,
        }
        cx.stop_propagation();
        self.remeasure_plan();
        cx.notify();
    }

    /// The card for a transcript item: live while it waits for the user,
    /// else folded to what was chosen (the header opens the plan again).
    pub(super) fn render_plan_review(
        &mut self,
        review: &PlanReview,
        ix: usize,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let live = review.state == PlanReviewState::Pending
            && self.plan_ui.as_ref().is_some_and(|ui| ui.approval_id == review.approval_id);
        let key = format!("planreview:{}", review.approval_id);
        let open = live || self.expanded.contains(&key);
        let accent: Hsla = theme.accent_green.into();

        // Focus moves into the card when it appears, into the box when
        // "Keep planning" opened it (back to the composer once answered).
        if let Some(ui) = self.plan_ui.as_mut().filter(|_| live) {
            let target = if std::mem::take(&mut ui.focus_feedback) {
                Some(ui.feedback.focus_handle(cx))
            } else if std::mem::take(&mut ui.focus_next) {
                Some(ui.focus.clone())
            } else {
                None
            };
            if let Some(target) = target {
                window.defer(cx, move |window, _| window.focus(&target));
            }
        }

        let status = match &review.state {
            PlanReviewState::Pending => None,
            PlanReviewState::Decided(decision) => Some(decided_label(decision)),
            PlanReviewState::Resolved => Some("The agent moved on".to_string()),
        };
        let header = div()
            .id(SharedString::from(format!("plan-head-{}", review.approval_id)))
            .flex()
            .items_center()
            .gap_2()
            .child(icon(Icon::ListTodo).flex_none().size(px(ICON_SM)).text_color(if live {
                theme.accent_green
            } else {
                theme.text_faint
            }))
            .child(
                div()
                    .flex_1()
                    .text_size(px(TEXT_UI))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .child("Plan"),
            )
            .when_some(status, |h, status| {
                h.child(
                    div()
                        .flex_none()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_muted)
                        .child(status),
                )
                .child(
                    icon(if open { Icon::ChevronUp } else { Icon::ChevronDown })
                        .flex_none()
                        .size(px(12.))
                        .text_color(theme.text_faint),
                )
            })
            .when(!live, |h| {
                let key = key.clone();
                h.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle(&key, ix, cx);
                }))
            });

        let mut frame = div()
            .flex()
            .flex_col()
            .gap(px(SPACE_MD))
            .w_full()
            .px(px(14.))
            .py(px(12.))
            .rounded(px(RADIUS_LG))
            .border_1()
            .border_color(if live { accent.opacity(0.45) } else { theme.border.into() })
            .bg(theme.panel)
            .child(header);

        if open {
            frame = frame.child(self.plan_body(review, theme, cx));
        }
        if let PlanReviewState::Decided(PlanDecision::KeepPlanning { feedback }) = &review.state
            && !feedback.is_empty()
        {
            frame = frame.child(
                div()
                    .text_size(px(TEXT_UI))
                    .text_color(theme.text_muted)
                    .child(format!("You said: {feedback}")),
            );
        }
        if !live {
            return frame.into_any_element();
        }

        let Some(ui) = self.plan_ui.as_ref() else { return frame.into_any_element() };
        let focused = ui.focus.is_focused(window);
        let mut rows = div().flex().flex_col().gap(px(2.)).child(
            div()
                .pb(px(4.))
                .text_size(px(TEXT_UI + 1.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text)
                .child("Go ahead with this plan?"),
        );
        for (row, (label, description)) in CHOICES.iter().enumerate() {
            let under_cursor = row == ui.cursor && (focused || ui.feedback_open && row == 2);
            let hover = theme.bg_hover;
            rows = rows.child(
                div()
                    .id(SharedString::from(format!("plan-{}-{row}", ui.approval_id)))
                    .flex()
                    .items_start()
                    .gap(px(SPACE_MD))
                    .px(px(SPACE_SM))
                    .py(px(SPACE_SM))
                    .rounded(px(RADIUS_SM))
                    .cursor_pointer()
                    .when(under_cursor, |r| r.bg(theme.bg_hover))
                    .hover(move |s| s.bg(hover))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .mt(px(1.))
                            .size(px(18.))
                            .rounded(px(4.))
                            .bg(if under_cursor { theme.text } else { theme.bg_hover })
                            .text_size(px(TEXT_META))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if under_cursor { theme.bg } else { theme.text_muted })
                            .child((row + 1).to_string()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(1.))
                            .child(
                                div()
                                    .text_size(px(TEXT_UI))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text)
                                    .child(*label),
                            )
                            .child(
                                div()
                                    .text_size(px(TEXT_META))
                                    .line_height(relative(1.4))
                                    .text_color(theme.text_muted)
                                    .child(*description),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.choose_plan(row, cx);
                    })),
            );
        }
        if ui.feedback_open {
            rows = rows.child(
                div()
                    .ml(px(30.))
                    .mt(px(4.))
                    .px(px(SPACE_SM))
                    .py(px(6.))
                    .rounded(px(RADIUS_SM))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.bg)
                    .text_size(px(TEXT_UI))
                    .child(ui.feedback.clone()),
            );
        }
        let hint = if ui.feedback_open {
            "Enter sends · Esc back to the composer"
        } else {
            "↑↓ move · Enter or 1–3 choose · Esc back"
        };
        let focus = ui.focus.clone();
        frame
            .child(rows)
            .child(div().text_size(px(TEXT_META)).text_color(theme.text_faint).child(hint))
            .id(SharedString::from(format!("plan-review-{}", review.approval_id)))
            .track_focus(&focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.on_plan_key(event, window, cx)
            }))
            .on_click(cx.listener(move |_, _, window, _| window.focus(&focus)))
            .into_any_element()
    }

    /// The plan itself, as markdown in an inset panel.
    fn plan_body(
        &mut self,
        review: &PlanReview,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if review.plan.trim().is_empty() {
            return div()
                .text_size(px(TEXT_UI))
                .text_color(theme.text_muted)
                .child("Claude is ready to leave plan mode.")
                .into_any_element();
        }
        let key = format!("plan:{}", review.approval_id);
        let parsed = self.markdown.entry(key.clone()).or_default();
        parsed.update(&review.plan, true);
        let size = ui_prefs(cx).chat_text_size;
        let style = MarkdownStyle {
            theme: *theme,
            font: font(FONT_UI),
            mono: mono_font(cx),
            font_size: px(size - 1.),
            code_font_size: px(size - 3.),
            line_height: 1.5,
            text_system: cx.text_system().clone(),
            streaming: false,
            on_local_link: None,
        };
        div()
            .px(px(14.))
            .py(px(10.))
            .rounded(px(RADIUS_SM))
            .bg(theme.bg)
            .border_1()
            .border_color(theme.border)
            .child(render_markdown(
                &format!("md-{}-{key}", cx.entity_id()),
                parsed.blocks(),
                &style,
            ))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_map_to_decisions() {
        assert_eq!(decision(0, ""), Some(PlanDecision::Approve { mode: PermissionMode::Auto }));
        assert_eq!(decision(1, "x"), Some(PlanDecision::Approve { mode: PermissionMode::Ask }));
        assert_eq!(
            decision(2, "  split step 2 "),
            Some(PlanDecision::KeepPlanning { feedback: "split step 2".into() })
        );
        assert_eq!(decision(3, ""), None);
    }

    #[test]
    fn the_folded_card_says_what_was_chosen() {
        assert_eq!(
            decided_label(&PlanDecision::Approve { mode: PermissionMode::Auto }),
            "Approved · Auto mode"
        );
        assert_eq!(
            decided_label(&PlanDecision::Approve { mode: PermissionMode::Ask }),
            "Approved · edits approved manually"
        );
        assert_eq!(
            decided_label(&PlanDecision::KeepPlanning { feedback: String::new() }),
            "Kept planning"
        );
    }
}
