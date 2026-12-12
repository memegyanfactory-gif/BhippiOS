//! The question card: an agent asks the user one or more questions (Claude
//! Code's AskUserQuestion, Codex's user-input request). Options are rows to
//! pick (round marks for one choice, square ones for several), "Other"
//! opens a text box, and Submit sends the answers. Keys while the card has
//! focus: ↑/↓ move, Space picks, Enter submits (picking the row under the
//! cursor first when its question has no answer yet).

use bhippi_protocol::{Question, QuestionAnswer};
use gpui::{
    AnyElement, Context, Entity, FocusHandle, Focusable, FontWeight, Hsla, KeyDownEvent,
    SharedString, Window, div, prelude::*, px, relative,
};

use super::ChatView;
use crate::icons::{Icon, icon};
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::{
    BUTTON_H, ICON_SM, RADIUS_LG, RADIUS_SM, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_META, TEXT_UI,
    Theme,
};
use crate::transcript::{QuestionCard, QuestionState};

/// The narrowest card that fits Submit, Skip and the keys hint on one line.
const KEYS_HINT_MIN_W: f32 = 440.;

/// One selectable row of the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Option(usize),
    Other,
}

/// What the user has picked so far (pure state, no GPUI).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picks {
    /// Per question, per option.
    pub options: Vec<Vec<bool>>,
    /// Per question: "Other" is picked.
    pub other: Vec<bool>,
    /// The highlighted row (an index into [`Picks::rows`]).
    pub cursor: usize,
    multi: Vec<bool>,
    rows: Vec<(usize, RowKind)>,
}

impl Picks {
    pub fn new(questions: &[Question]) -> Self {
        let mut rows = Vec::new();
        for (q, question) in questions.iter().enumerate() {
            rows.extend((0..question.options.len()).map(|o| (q, RowKind::Option(o))));
            if question.allow_other {
                rows.push((q, RowKind::Other));
            }
        }
        Self {
            options: questions.iter().map(|q| vec![false; q.options.len()]).collect(),
            // A question with no options is answered in its text box.
            other: questions.iter().map(|q| q.options.is_empty() && q.allow_other).collect(),
            cursor: 0,
            multi: questions.iter().map(|q| q.multi_select).collect(),
            rows,
        }
    }

    /// Every row, in order, with its question.
    pub fn rows(&self) -> &[(usize, RowKind)] {
        &self.rows
    }

    pub fn row_ix(&self, q: usize, kind: RowKind) -> Option<usize> {
        self.rows.iter().position(|r| *r == (q, kind))
    }

    pub fn move_cursor(&mut self, delta: isize) {
        if self.rows.is_empty() {
            return;
        }
        let last = self.rows.len() as isize - 1;
        self.cursor = (self.cursor as isize + delta).clamp(0, last) as usize;
    }

    pub fn is_picked(&self, q: usize, kind: RowKind) -> bool {
        match kind {
            RowKind::Option(o) => self.options[q][o],
            RowKind::Other => self.other[q],
        }
    }

    /// Space or a click: one choice replaces the others; with several
    /// allowed it toggles.
    pub fn toggle(&mut self, q: usize, kind: RowKind) {
        if let Some(ix) = self.row_ix(q, kind) {
            self.cursor = ix;
        }
        let picked = self.is_picked(q, kind);
        if !self.multi[q] {
            self.options[q].iter_mut().for_each(|p| *p = false);
            self.other[q] = false;
        }
        match kind {
            RowKind::Option(o) => self.options[q][o] = !picked || !self.multi[q],
            RowKind::Other => self.other[q] = !picked || !self.multi[q],
        }
    }

    /// Whether question `q` has something picked.
    pub fn answered(&self, q: usize) -> bool {
        self.options[q].iter().any(|p| *p) || self.other[q]
    }

    /// The answers, given the typed "Other" texts (one per question).
    pub fn answers(&self, questions: &[Question], typed: &[String]) -> Vec<QuestionAnswer> {
        questions
            .iter()
            .enumerate()
            .map(|(q, question)| QuestionAnswer {
                selected: question
                    .options
                    .iter()
                    .zip(&self.options[q])
                    .filter(|(_, picked)| **picked)
                    .map(|(o, _)| o.label.clone())
                    .collect(),
                other: self.other[q]
                    .then(|| typed.get(q).map(|t| t.trim().to_string()))
                    .flatten()
                    .filter(|t| !t.is_empty()),
            })
            .collect()
    }
}

/// The live card's state: what is picked, the "Other" boxes and the focus.
pub(super) struct QuestionUi {
    pub question_id: String,
    pub questions: Vec<Question>,
    pub picks: Picks,
    pub other: Vec<Option<Entity<TextInput>>>,
    pub focus: FocusHandle,
    /// Take focus at the next draw (the card just appeared).
    pub focus_next: bool,
    _subscriptions: Vec<gpui::Subscription>,
}

impl ChatView {
    /// Keeps the live card in step with the newest pending question.
    pub(super) fn sync_question(&mut self, cx: &mut Context<Self>) {
        let pending = self.transcript.pending_question().cloned();
        match (pending, &self.question_ui) {
            (None, None) => {}
            (None, Some(_)) => self.question_ui = None,
            (Some(card), Some(ui)) if ui.question_id == card.question_id => {}
            (Some(card), _) => {
                let mut subscriptions = Vec::new();
                let other = card
                    .questions
                    .iter()
                    .map(|question| {
                        question.allow_other.then(|| {
                            let input = cx.new(|cx| {
                                let mut input = TextInput::new(cx);
                                input.set_placeholder(
                                    if question.options.is_empty() {
                                        "Type your answer…"
                                    } else {
                                        "Your own answer…"
                                    },
                                    cx,
                                );
                                input
                            });
                            subscriptions.push(cx.subscribe(&input, |this, _, event, cx| {
                                if let TextInputEvent::Submit(_) = event {
                                    this.submit_question(cx);
                                }
                            }));
                            input
                        })
                    })
                    .collect();
                self.question_ui = Some(QuestionUi {
                    question_id: card.question_id.clone(),
                    picks: Picks::new(&card.questions),
                    questions: card.questions,
                    other,
                    focus: cx.focus_handle(),
                    focus_next: true,
                    _subscriptions: subscriptions,
                });
            }
        }
    }

    /// Sends the picked answers (Submit, Enter).
    pub(super) fn submit_question(&mut self, cx: &mut Context<Self>) {
        let Some(ui) = &self.question_ui else { return };
        let typed: Vec<String> = ui
            .other
            .iter()
            .map(|input| input.as_ref().map(|i| i.read(cx).text().to_string()).unwrap_or_default())
            .collect();
        let answers = ui.picks.answers(&ui.questions, &typed);
        if answers.iter().all(QuestionAnswer::is_empty) {
            return;
        }
        let id = ui.question_id.clone();
        self.answer_question(&id, Some(answers), cx);
    }

    /// Answers a question as if the card was used: records it and emits
    /// `Answer` (`None`: skipped). Does nothing for unknown or answered ones.
    pub fn answer_question(
        &mut self,
        question_id: &str,
        answers: Option<Vec<QuestionAnswer>>,
        cx: &mut Context<Self>,
    ) {
        if let Some(ix) = self.transcript.answer_question(question_id, answers.clone()) {
            self.remeasure_from(ix, 0);
            let reply = if question_id.starts_with("codex-async:") {
                answers.as_deref().and_then(|answers| {
                    let lines: Vec<_> = answers
                        .iter()
                        .enumerate()
                        .filter(|(_, a)| !a.is_empty())
                        .map(|(i, a)| format!("{}. {}", i + 1, a.values().join(", ")))
                        .collect();
                    (!lines.is_empty())
                        .then(|| format!("Answers to your questions:\n{}", lines.join("\n")))
                })
            } else {
                None
            };
            cx.emit(super::ChatViewEvent::Answer { question_id: question_id.to_string(), answers });
            if let Some(text) = reply {
                cx.emit(super::ChatViewEvent::SendNow { text, files: Vec::new(), now: true });
            }
            self.sync_question(cx);
            self.sync_live(cx);
        }
        cx.notify();
    }

    fn pick(&mut self, q: usize, kind: RowKind, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ui) = self.question_ui.as_mut() else { return };
        ui.picks.toggle(q, kind);
        if kind == RowKind::Other
            && ui.picks.is_picked(q, kind)
            && let Some(Some(input)) = ui.other.get(q)
        {
            window.focus(&input.focus_handle(cx));
        } else {
            window.focus(&ui.focus);
        }
        self.remeasure_question();
        cx.notify();
    }

    fn remeasure_question(&mut self) {
        let Some(ui) = &self.question_ui else { return };
        let ix = self.transcript.items().iter().position(|item| {
            matches!(item, crate::transcript::TranscriptItem::Question(c) if c.question_id == ui.question_id)
        });
        if let Some(ix) = ix {
            self.remeasure_from(ix, 0);
        }
    }

    fn on_question_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ui) = self.question_ui.as_mut() else { return };
        // Keys typed in an "Other" box are the box's.
        if !ui.focus.is_focused(window) {
            return;
        }
        let row = ui.picks.rows().get(ui.picks.cursor).copied();
        match event.keystroke.key.as_str() {
            "up" => ui.picks.move_cursor(-1),
            "down" => ui.picks.move_cursor(1),
            "space" => {
                if let Some((q, kind)) = row {
                    self.pick(q, kind, window, cx);
                }
            }
            "enter" => {
                let unanswered = row.filter(|(q, _)| !ui.picks.answered(*q));
                if let Some((q, kind)) = unanswered {
                    self.pick(q, kind, window, cx);
                    if kind == RowKind::Other {
                        cx.stop_propagation();
                        return;
                    }
                }
                self.submit_question(cx);
            }
            _ => return,
        }
        cx.stop_propagation();
        self.remeasure_question();
        cx.notify();
    }

    /// The card for a transcript item: live while it waits for the user,
    /// else a summary of the answers.
    pub(super) fn render_question(
        &mut self,
        card: &QuestionCard,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let live = card.state == QuestionState::Pending
            && self.question_ui.as_ref().is_some_and(|ui| ui.question_id == card.question_id);
        let accent: Hsla = theme.accent_green.into();
        let mut frame = div()
            .flex()
            .flex_col()
            .gap(px(SPACE_MD))
            .w_full()
            .p_3()
            .rounded(px(RADIUS_LG))
            .border_1()
            .border_color(if live { accent.opacity(0.45) } else { theme.border.into() })
            .bg(theme.bg_raised)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(icon(Icon::Message).size(px(ICON_SM)).text_color(if live {
                        theme.accent_green
                    } else {
                        theme.text_faint
                    }))
                    .child(
                        div()
                            .text_size(px(TEXT_META))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_muted)
                            .child(if card.questions.len() > 1 {
                                format!("{} questions for you", card.questions.len())
                            } else {
                                "A question for you".to_string()
                            }),
                    ),
            );
        if !live {
            let answers = match &card.state {
                QuestionState::Answered(Some(answers)) => Some(answers.clone()),
                _ => None,
            };
            for (q, question) in card.questions.iter().enumerate() {
                let answer = answers
                    .as_ref()
                    .and_then(|a| a.get(q))
                    .map(QuestionAnswer::joined)
                    .filter(|a| !a.is_empty());
                frame = frame.child(
                    div()
                        .flex()
                        .flex_col()
                        .w_full()
                        .min_w_0()
                        .gap(px(2.))
                        .child(question_title(question, theme))
                        .child(
                            div()
                                .w_full()
                                .min_w_0()
                                .text_size(px(TEXT_UI))
                                .text_color(if answer.is_some() {
                                    theme.text
                                } else {
                                    theme.text_faint
                                })
                                .child(answer.unwrap_or_else(|| "No answer".into())),
                        ),
                );
            }
            let status = match &card.state {
                QuestionState::Answered(Some(_)) => "Answered",
                QuestionState::Answered(None) => "Skipped",
                _ => "The agent moved on",
            };
            return frame
                .child(div().text_size(px(TEXT_META)).text_color(theme.text_faint).child(status))
                .into_any_element();
        }

        // The keys hint sits beside the buttons only where the card has
        // room for it on their line (unknown width: the full card).
        let card_w = (self.transcript_w - 2. * self.side_pad()).min(super::COLUMN_WIDTH);
        let keys_hint = self.transcript_w <= 0. || card_w >= KEYS_HINT_MIN_W;
        let Some(ui) = self.question_ui.as_mut() else { return div().into_any_element() };
        if std::mem::take(&mut ui.focus_next) {
            let focus = ui.focus.clone();
            window.defer(cx, move |window, _| window.focus(&focus));
        }
        let focused = ui.focus.is_focused(window);
        let cursor_row = ui.picks.rows().get(ui.picks.cursor).copied();
        let mut body = div().flex().flex_col().w_full().min_w_0().gap(px(SPACE_MD));
        for (q, question) in ui.questions.iter().enumerate() {
            let mut section = div()
                .flex()
                .flex_col()
                .w_full()
                .min_w_0()
                .gap(px(SPACE_XS))
                .child(question_title(question, theme))
                .when(question.multi_select, |s| {
                    s.child(
                        div()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_faint)
                            .child("Pick any that apply"),
                    )
                });
            let mut kinds: Vec<RowKind> =
                (0..question.options.len()).map(RowKind::Option).collect();
            if question.allow_other && !question.options.is_empty() {
                kinds.push(RowKind::Other);
            }
            for kind in kinds {
                let (label, description) = match kind {
                    RowKind::Option(o) => {
                        (question.options[o].label.clone(), question.options[o].description.clone())
                    }
                    RowKind::Other => ("Other".to_string(), "Type your own answer".to_string()),
                };
                let picked = ui.picks.is_picked(q, kind);
                let under_cursor = focused && cursor_row == Some((q, kind));
                let row_id = SharedString::from(format!(
                    "q-{}-{q}-{}",
                    ui.question_id,
                    match kind {
                        RowKind::Option(o) => o.to_string(),
                        RowKind::Other => "other".into(),
                    }
                ));
                let hover = theme.bg_hover;
                section = section.child(
                    div()
                        .id(row_id)
                        .flex()
                        .items_start()
                        .gap(px(SPACE_MD))
                        .px(px(SPACE_SM))
                        .py(px(SPACE_SM))
                        .rounded(px(RADIUS_SM))
                        .cursor_pointer()
                        .when(under_cursor, |r| r.bg(theme.bg_hover))
                        .hover(move |s| s.bg(hover))
                        .child(mark(question.multi_select, picked, theme))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .gap(px(1.))
                                .child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .text_size(px(TEXT_UI))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.text)
                                        .child(label),
                                )
                                .when(!description.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .w_full()
                                            .min_w_0()
                                            .text_size(px(TEXT_META))
                                            .line_height(relative(1.4))
                                            .text_color(theme.text_muted)
                                            .child(description),
                                    )
                                }),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.pick(q, kind, window, cx);
                        })),
                );
            }
            // The "Other" box: shown once "Other" is picked, or always when
            // only free text is asked for.
            if ui.picks.is_picked(q, RowKind::Other)
                && let Some(Some(input)) = ui.other.get(q)
            {
                section = section.child(
                    div()
                        .ml(px(if question.options.is_empty() { 0. } else { 26. }))
                        .px(px(SPACE_SM))
                        .py(px(6.))
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.bg)
                        .text_size(px(TEXT_UI))
                        .child(input.clone()),
                );
            }
            body = body.child(section);
        }
        let ready = (0..ui.questions.len()).any(|q| ui.picks.answered(q));
        let question_id = ui.question_id.clone();
        let buttons = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                super::pill_button(
                    format!("question-submit-{question_id}"),
                    "Submit",
                    if ready { theme.text } else { theme.bg_hover },
                    if ready { theme.bg } else { theme.text_faint },
                    None,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.submit_question(cx);
                })),
            )
            .child(
                super::pill_button(
                    format!("question-skip-{question_id}"),
                    "Skip",
                    theme.bg_raised,
                    theme.text_muted,
                    Some(theme.border),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.answer_question(&question_id, None, cx);
                })),
            )
            .when(keys_hint, |row| {
                row.child(div().flex_1()).child(
                    div()
                        .flex_none()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_faint)
                        .child("↑↓ move · Space pick · Enter submit"),
                )
            });
        let focus = ui.focus.clone();
        frame
            .child(body)
            .child(buttons)
            .id(SharedString::from(format!("question-{}", card.question_id)))
            .track_focus(&focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.on_question_key(event, window, cx)
            }))
            .on_click(cx.listener(move |_, _, window, _| window.focus(&focus)))
            .min_h(px(BUTTON_H))
            .into_any_element()
    }
}

/// The question's header chip, then its text. The text is a block of the
/// card's full width, so a long question wraps inside the card (as a flex
/// item beside the chip it kept its one-line width and ran past the edge).
fn question_title(question: &Question, theme: &Theme) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .items_start()
        .w_full()
        .min_w_0()
        .gap(px(SPACE_XS))
        .when(!question.header.is_empty(), |d| {
            d.child(
                div()
                    .max_w_full()
                    .px(px(6.))
                    .rounded(px(4.))
                    .bg(theme.bg_hover)
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child(question.header.clone()),
            )
        })
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_size(px(TEXT_UI + 1.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text)
                .child(question.question.clone()),
        )
}

/// A round (one choice) or square (several) mark, filled green when picked.
fn mark(multi: bool, picked: bool, theme: &Theme) -> impl IntoElement {
    let size = 16.;
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .mt(px(1.))
        .size(px(size))
        .when(multi, |d| d.rounded(px(4.)))
        .when(!multi, |d| d.rounded_full())
        .border_1()
        .border_color(if picked { theme.accent_green } else { theme.text_faint })
        .when(picked && multi, |d| {
            d.bg(theme.accent_green).child(icon(Icon::Check).size(px(11.)).text_color(theme.bg))
        })
        .when(picked && !multi, |d| {
            d.child(div().size(px(8.)).rounded_full().bg(theme.accent_green))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bhippi_protocol::QuestionOption;

    fn question(multi: bool, other: bool, options: &[&str]) -> Question {
        Question {
            id: "q".into(),
            header: String::new(),
            question: "?".into(),
            options: options
                .iter()
                .map(|l| QuestionOption { label: (*l).into(), description: String::new() })
                .collect(),
            multi_select: multi,
            allow_other: other,
        }
    }

    #[test]
    fn one_choice_replaces_the_other_and_several_toggle() {
        let qs = [question(false, true, &["A", "B"]), question(true, false, &["X", "Y"])];
        let mut picks = Picks::new(&qs);
        assert_eq!(picks.rows().len(), 5);
        picks.toggle(0, RowKind::Option(0));
        picks.toggle(0, RowKind::Option(1));
        picks.toggle(1, RowKind::Option(0));
        picks.toggle(1, RowKind::Option(1));
        picks.toggle(1, RowKind::Option(0));
        let answers = picks.answers(&qs, &[String::new(), String::new()]);
        assert_eq!(answers[0].selected, ["B"]);
        assert_eq!(answers[1].selected, ["Y"]);
        assert_eq!(picks.cursor, 3);

        picks.toggle(0, RowKind::Other);
        let answers = picks.answers(&qs, &[" mine ".into(), String::new()]);
        assert!(answers[0].selected.is_empty());
        assert_eq!(answers[0].other.as_deref(), Some("mine"));
    }

    #[test]
    fn the_cursor_stays_on_the_rows() {
        let qs = [question(false, false, &["A", "B"])];
        let mut picks = Picks::new(&qs);
        picks.move_cursor(-1);
        assert_eq!(picks.cursor, 0);
        picks.move_cursor(5);
        assert_eq!(picks.cursor, 1);
        assert!(!picks.answered(0));
    }

    #[test]
    fn a_free_text_question_starts_on_its_box() {
        let qs = [question(false, true, &[])];
        let picks = Picks::new(&qs);
        assert!(picks.answered(0));
        assert_eq!(picks.answers(&qs, &["  ".into()]), [QuestionAnswer::default()]);
    }
}
