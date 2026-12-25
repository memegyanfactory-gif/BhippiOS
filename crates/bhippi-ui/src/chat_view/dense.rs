//! What a small tile and the shared message box need from a chat (the
//! owner's mix, `docs/ui-mix-plan.md` M2.3 and M2.4).
//!
//! With more chats on screen than fit as conversations, the host draws each
//! chat as a small tile of its own (name, the last thing said, how it
//! stands) and shows one message box under the grid: this view, drawn as
//! its composer alone, for the chat in focus. A chat that waits for an
//! answer hands the host the question and its choices, so the tile can
//! carry the buttons.

use bhippi_protocol::{ApprovalDecision, ChatStatus, Question, QuestionAnswer};
use gpui::{AnyElement, Context, SharedString, Window, div, prelude::*, px};

use super::{ChatView, ChatViewEvent, FONT_UI, KEY_CONTEXT};
use crate::theme::Theme;

/// The pane height the shared message box is fitted to: it has no pane of
/// its own to take a share of.
const SHARED_BOX_PANE_H: f32 = 520.;

/// Most choices a tile shows as buttons; a question with more is answered
/// in the chat itself.
pub const TILE_CHOICES_MAX: usize = 4;

/// One answer a tile can give.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TileChoice {
    /// Allow or deny what the agent asked to do.
    Approve { approval_id: String, decision: ApprovalDecision },
    /// Pick one option of the agent's question.
    Pick { question_id: String, label: String },
}

impl TileChoice {
    /// The button's words.
    pub fn label(&self) -> SharedString {
        match self {
            Self::Approve { decision: ApprovalDecision::Deny, .. } => "Deny".into(),
            Self::Approve { decision: ApprovalDecision::AllowAlways, .. } => "Always allow".into(),
            Self::Approve { .. } => "Allow".into(),
            Self::Pick { label, .. } => label.clone().into(),
        }
    }

    /// This choice says no.
    pub fn is_deny(&self) -> bool {
        matches!(self, Self::Approve { decision: ApprovalDecision::Deny, .. })
    }
}

/// What a chat is waiting for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileAsk {
    /// The question, one line.
    pub words: SharedString,
    /// The answers a tile can give. Empty: it takes more than a button
    /// (several questions, typing, a plan to read), so the chat is opened.
    pub choices: Vec<TileChoice>,
}

/// How a chat stands, for its tile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileState {
    pub status: ChatStatus,
    /// Nothing was ever said in the chat.
    pub empty: bool,
    /// When the chat last did something ("5 minutes ago").
    pub when: Option<SharedString>,
    pub ask: Option<TileAsk>,
}

/// The options of a question a tile can answer with one click: a single
/// question with one pick out of a few options. Anything else is `None`.
pub fn one_click_options(questions: &[Question]) -> Option<Vec<String>> {
    let [question] = questions else { return None };
    let fits = !question.multi_select
        && !question.options.is_empty()
        && question.options.len() <= TILE_CHOICES_MAX;
    fits.then(|| question.options.iter().map(|o| o.label.clone()).collect())
}

/// The answers a small tile offers to a request: none to one it cannot show
/// in full, which is read and answered in the opened chat.
fn tile_answers(title: &str) -> &'static [ApprovalDecision] {
    let title = title.trim();
    if title.lines().count() > 1 || title.chars().count() > 100 {
        &[]
    } else {
        &[ApprovalDecision::AllowOnce, ApprovalDecision::Deny]
    }
}

/// A question's text on one line.
fn one_line(text: &str) -> SharedString {
    text.split_whitespace().collect::<Vec<_>>().join(" ").into()
}

impl ChatView {
    /// How the chat stands, for a small tile.
    pub fn tile_state(&self) -> TileState {
        TileState {
            status: self.transcript.status(),
            empty: self.transcript.is_empty(),
            when: self.actions.last_at().map(|at| {
                super::message_actions::relative_time(
                    at,
                    bhippi_protocol::now_ms(),
                    self.utc_offset,
                )
                .into()
            }),
            ask: self.tile_ask(),
        }
    }

    /// What the chat waits for, if anything.
    fn tile_ask(&self) -> Option<TileAsk> {
        if let Some(approval) = self.transcript.pending_approval() {
            let id = &approval.approval_id;
            let words = format!("{} {}", super::approval_question(approval.kind), approval.title);
            return Some(TileAsk {
                words: one_line(&words),
                choices: tile_answers(&approval.title)
                    .iter()
                    .copied()
                    .map(|decision| TileChoice::Approve { approval_id: id.clone(), decision })
                    .collect(),
            });
        }
        if let Some(card) = self.transcript.pending_question() {
            let words = match card.questions.as_slice() {
                [question] => one_line(&question.question),
                questions => format!("{} questions", questions.len()).into(),
            };
            let choices = one_click_options(&card.questions)
                .unwrap_or_default()
                .into_iter()
                .map(|label| TileChoice::Pick { question_id: card.question_id.clone(), label })
                .collect();
            return Some(TileAsk { words, choices });
        }
        self.transcript
            .pending_plan_review()
            .map(|_| TileAsk { words: "A plan is ready to read".into(), choices: Vec::new() })
    }

    /// Gives the answer a tile's button stands for, as if the card in the
    /// chat was used.
    pub fn answer_from_tile(&mut self, choice: &TileChoice, cx: &mut Context<Self>) {
        match choice {
            TileChoice::Approve { approval_id, decision } => {
                self.resolve_approval(approval_id, *decision, cx)
            }
            TileChoice::Pick { question_id, label } => {
                let answer = QuestionAnswer { selected: vec![label.clone()], other: None };
                self.answer_question(question_id, Some(vec![answer]), cx)
            }
        }
    }

    /// The host draws this chat as a small tile of its own and shows only
    /// its message box (under the grid).
    pub fn set_compose_only(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.compose_only != on {
            self.compose_only = on;
            cx.notify();
        }
    }

    /// The view as its message box alone, as wide as it is given and as
    /// high as its text.
    pub(super) fn render_compose_only(
        &mut self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // No pane to take a share of: the box is fitted to a fixed height.
        self.pane_h.set(SHARED_BOX_PANE_H);
        self.fit_composer(cx);
        if std::mem::take(&mut self.focus_input_next) {
            self.focus_input(window, cx);
        }
        div()
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(Self::stop))
            .on_action(cx.listener(Self::queue_message))
            .on_action(cx.listener(Self::send_now_message))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.dismissed = None;
                    cx.emit(ChatViewEvent::Activated)
                }),
            )
            .relative()
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .text_color(theme.text)
            .font_family(FONT_UI)
            .text_size(px(14.))
            .child(self.render_composer(theme, window, cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tile_never_allows_what_it_cannot_show() {
        assert_eq!(tile_answers("cargo test\n").len(), 2);
        assert!(tile_answers("cargo test\ndel /s *").is_empty());
        assert!(tile_answers(&format!("cargo test {}", "x".repeat(100))).is_empty());
    }
    use bhippi_protocol::QuestionOption;

    fn question(options: usize, multi_select: bool) -> Question {
        Question {
            id: "q".into(),
            header: String::new(),
            question: "Which one?".into(),
            options: (0..options)
                .map(|i| QuestionOption {
                    label: format!("Option {i}"),
                    description: String::new(),
                })
                .collect(),
            multi_select,
            allow_other: false,
        }
    }

    #[test]
    fn a_tile_answers_only_what_one_click_can_answer() {
        assert_eq!(
            one_click_options(&[question(2, false)]),
            Some(vec!["Option 0".to_string(), "Option 1".to_string()])
        );
        // Typing only, too many options, several picks or several questions:
        // the chat is opened instead.
        assert_eq!(one_click_options(&[question(0, false)]), None);
        assert_eq!(one_click_options(&[question(TILE_CHOICES_MAX + 1, false)]), None);
        assert_eq!(one_click_options(&[question(2, true)]), None);
        assert_eq!(one_click_options(&[question(2, false), question(2, false)]), None);
        assert_eq!(one_click_options(&[]), None);
    }

    #[test]
    fn a_choice_says_what_it_does() {
        let allow =
            TileChoice::Approve { approval_id: "a".into(), decision: ApprovalDecision::AllowOnce };
        let deny =
            TileChoice::Approve { approval_id: "a".into(), decision: ApprovalDecision::Deny };
        let pick = TileChoice::Pick { question_id: "q".into(), label: "chrono".into() };
        assert_eq!(allow.label().as_ref(), "Allow");
        assert_eq!(deny.label().as_ref(), "Deny");
        assert_eq!(pick.label().as_ref(), "chrono");
        assert!(deny.is_deny() && !allow.is_deny() && !pick.is_deny());
    }

    #[test]
    fn a_question_is_shown_on_one_line() {
        assert_eq!(one_line("Run\n  this   command?").as_ref(), "Run this command?");
    }
}
