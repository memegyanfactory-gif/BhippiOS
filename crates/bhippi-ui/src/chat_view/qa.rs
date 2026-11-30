//! The chat's QA button: quality passes on the user's last request.
//!
//! Each pass is an ordinary user message to the agent (so it works for
//! every agent), starting with a tag, "[QA pass 1 of 2]", that the
//! transcript draws as a compact chip instead of the long prompt. The
//! prompt asks the agent to review what it did for the request, fix concrete
//! problems, re-run the checks and end with a one-line verdict: "No issues
//! found" or "Fixed: …". Passes run one after another when a turn ends and
//! stop early on "No issues found", on an error or a stop, or when the user
//! sends a message of their own. Settings › Projects sets how many passes
//! (1–3, default 2) and whether they run by themselves after a big task
//! (a turn that edited files and took more than two minutes).

use gpui::{AnyElement, Context, Window, div, prelude::*, px};

use super::turns::LiveStatus;
use super::{ChatView, Stop, emit_send};
use crate::icons::{Icon, icon};
use crate::kit::tooltip;
use crate::theme::{RADIUS_SM, SPACE_SM, TEXT_META, TEXT_UI, Theme, ui_prefs};
use crate::transcript::TranscriptItem;

/// The start of every QA message.
pub const TAG: &str = "[QA pass ";
/// The longest request quoted into a QA prompt, in characters. The agent
/// has the whole request in its context already; the quote only points at it.
const REQUEST_MAX: usize = 800;
/// A turn at least this long (that edited files) is a big task.
pub const BIG_TASK_SECS: u64 = 120;
/// Width the QA button takes in the composer row (with its gap).
const BUTTON_W: f32 = 52.;
const STOP_BUTTON_W: f32 = 82.;

/// The message for pass `pass` of `total` on `request`.
pub fn prompt(pass: u32, total: u32, request: &str) -> String {
    let request = request.trim();
    let request: String = if request.chars().count() > REQUEST_MAX {
        let cut: String = request.chars().take(REQUEST_MAX).collect();
        format!("{cut}…")
    } else {
        request.to_string()
    };
    format!(
        "{TAG}{pass} of {total}] Check your work on my last request:\n\
         \"\"\"\n{request}\n\"\"\"\n\
         Find concrete problems (bugs, missing pieces, UI issues, failing builds, tests or \
         checks), fix them and re-run the checks. No new features. End with one line: \
         \"No issues found\" or \"Fixed: <short list>\"."
    )
}

/// The pass and total of a QA message ("[QA pass 2 of 3] …").
pub fn parse(text: &str) -> Option<(u32, u32)> {
    let rest = text.trim_start().strip_prefix(TAG)?;
    let (head, _) = rest.split_once(']')?;
    let (pass, total) = head.split_once(" of ")?;
    Some((pass.trim().parse().ok()?, total.trim().parse().ok()?))
}

/// What a pass's reply concluded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    NoIssues,
    Fixed(String),
    /// No verdict line: the next pass runs.
    Unknown,
}

/// Reads the verdict from the last lines of a reply (markdown marks,
/// quotes and a "Verdict:" lead-in are ignored).
pub fn verdict(reply: &str) -> Verdict {
    for line in reply.lines().rev().map(str::trim).filter(|l| !l.is_empty()).take(3) {
        let line =
            line.trim_matches(|c: char| matches!(c, '*' | '_' | '`' | '"' | '>' | '#' | ' '));
        let line = line.strip_prefix("Verdict:").map_or(line, str::trim);
        let lower = line.to_lowercase();
        if lower.starts_with("no issues found") {
            return Verdict::NoIssues;
        }
        if lower.starts_with("fixed:") {
            return Verdict::Fixed(line["fixed:".len()..].trim().to_string());
        }
    }
    Verdict::Unknown
}

/// How the last QA run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// A pass found nothing (after `pass` passes).
    Clean { pass: u32 },
    /// Every pass ran; the last one still fixed something.
    Finished { passes: u32 },
    /// Stopped, failed, or the user took over.
    Stopped,
}

/// What to do when a turn ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Nothing (no QA running, or it just ended).
    Idle,
    /// Send this message: the next pass.
    Send(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Run {
    pass: u32,
    total: u32,
    request: String,
}

/// The QA passes of one chat.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Qa {
    run: Option<Run>,
    last: Option<Outcome>,
}

impl Qa {
    pub fn running(&self) -> bool {
        self.run.is_some()
    }

    /// "QA pass 2 of 2", while passes run.
    pub fn label(&self) -> Option<String> {
        self.run.as_ref().map(|r| format!("QA pass {} of {}", r.pass, r.total))
    }

    pub fn last(&self) -> Option<&Outcome> {
        self.last.as_ref()
    }

    /// Starts `total` passes on `request`: returns the first pass's message.
    pub fn start(&mut self, request: &str, total: u32) -> String {
        let total = total.max(1);
        self.run = Some(Run { pass: 1, total, request: request.to_string() });
        prompt(1, total, request)
    }

    /// Pass `pass` of `total` already running (the smoke run's screenshot).
    pub fn demo(request: &str, pass: u32, total: u32) -> Self {
        Self { run: Some(Run { pass, total, request: request.to_string() }), last: None }
    }

    pub fn stop(&mut self) {
        if self.run.take().is_some() {
            self.last = Some(Outcome::Stopped);
        }
    }

    /// A turn ended: `user` is the message that started it, `reply` the
    /// agent's last reply, `ok` false when it failed or was stopped (or
    /// something else was sent meanwhile).
    pub fn turn_ended(&mut self, user: Option<&str>, reply: Option<&str>, ok: bool) -> Step {
        let Some(run) = self.run.as_mut() else { return Step::Idle };
        let ours = user.and_then(parse).is_some_and(|(pass, _)| pass == run.pass);
        if !ok || !ours {
            self.stop();
            return Step::Idle;
        }
        if verdict(reply.unwrap_or_default()) == Verdict::NoIssues {
            self.last = Some(Outcome::Clean { pass: run.pass });
            self.run = None;
            return Step::Idle;
        }
        if run.pass >= run.total {
            self.last = Some(Outcome::Finished { passes: run.total });
            self.run = None;
            return Step::Idle;
        }
        run.pass += 1;
        Step::Send(prompt(run.pass, run.total, &run.request))
    }

    /// The live line with the pass in front: "QA pass 2 of 2 · Editing hook.rs".
    pub fn decorate(&self, mut live: LiveStatus) -> LiveStatus {
        if let Some(label) = self.label() {
            live.text = format!("{label} · {}", live.text);
        }
        live
    }
}

/// The user's last request in `items`: the newest message of their own
/// (not a QA pass), with text.
pub fn last_request(items: &[TranscriptItem]) -> Option<String> {
    items.iter().rev().find_map(|item| match item {
        TranscriptItem::User(m)
            if !m.text.trim().is_empty() && parse(&m.text).is_none() && m.brief_from.is_none() =>
        {
            Some(m.text.clone())
        }
        _ => None,
    })
}

/// The message that started the newest turn and the agent's last reply in it.
pub fn last_turn(items: &[TranscriptItem]) -> (Option<&str>, Option<&str>) {
    let start =
        items.iter().rposition(|item| matches!(item, TranscriptItem::User(m) if !m.mid_turn));
    let Some(start) = start else { return (None, None) };
    let user = match &items[start] {
        TranscriptItem::User(m) => Some(m.text.as_str()),
        _ => None,
    };
    let reply = items[start + 1..].iter().rev().find_map(|item| match item {
        TranscriptItem::Assistant(m) if !m.text.trim().is_empty() => Some(m.text.as_str()),
        _ => None,
    });
    (user, reply)
}

/// Whether the newest turn was a big task: it edited files (and was not a QA pass).
pub fn edited_files(items: &[TranscriptItem]) -> bool {
    let start =
        items.iter().rposition(|item| matches!(item, TranscriptItem::User(m) if !m.mid_turn));
    let Some(start) = start else { return false };
    if matches!(&items[start], TranscriptItem::User(m) if parse(&m.text).is_some()) {
        return false;
    }
    let summary = crate::activity::summarize(items[start..].iter().filter_map(|item| match item {
        TranscriptItem::Tool(tool) => Some(tool),
        _ => None,
    }));
    !summary.edits.is_empty()
}

/// A QA message in the transcript: a small right-aligned chip, "QA pass 1 of 2".
pub fn chip(text: &str, theme: &Theme) -> Option<AnyElement> {
    let (pass, total) = parse(text)?;
    Some(
        div()
            .flex()
            .justify_end()
            .w_full()
            .child(
                div()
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
                    .child(format!("QA pass {pass} of {total}")),
            )
            .into_any_element(),
    )
}

impl ChatView {
    /// Starts the QA passes on the last request (`auto`: after a big task).
    pub(super) fn start_qa(&mut self, cx: &mut Context<Self>) {
        if self.busy() || self.qa.running() {
            return;
        }
        let Some(request) = last_request(self.transcript.items()) else { return };
        let total = u32::from(ui_prefs(cx).qa_passes);
        let message = self.qa.start(&request, total);
        emit_send(message, Vec::new(), cx);
        self.sync_live(cx);
        cx.notify();
    }

    /// Stops the passes (and the running pass).
    pub(super) fn stop_qa(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.qa.stop();
        if self.busy() {
            self.stop(&Stop, window, cx);
        }
        self.sync_live(cx);
        cx.notify();
    }

    /// A turn ended: the next pass goes out, or (Settings › Projects) the
    /// passes start by themselves after a big task.
    pub(super) fn qa_turn_ended(&mut self, ok: bool, sent_queued: bool, cx: &mut Context<Self>) {
        if self.qa.running() {
            let (user, reply) = last_turn(self.transcript.items());
            let step = self.qa.turn_ended(user, reply, ok && !sent_queued);
            if let Step::Send(message) = step {
                emit_send(message, Vec::new(), cx);
            }
            return;
        }
        let long = self.clock.last().and_then(|t| t.seconds()).is_some_and(|s| s >= BIG_TASK_SECS);
        if ok
            && !sent_queued
            && !self.compact
            && !self.read_only
            && ui_prefs(cx).auto_qa
            && long
            && edited_files(self.transcript.items())
        {
            self.start_qa(cx);
        }
    }

    /// Room the QA button takes in the composer row.
    pub(super) fn qa_button_width(&self) -> f32 {
        if !self.shows_qa_button() {
            0.
        } else if self.qa.running() {
            STOP_BUTTON_W
        } else {
            BUTTON_W
        }
    }

    fn shows_qa_button(&self) -> bool {
        // In a composer too narrow for it the button would push mic and
        // send past the box's edge: it goes (its Stop stays while it runs).
        let fits = self.qa.running() || super::chrome::qa_fits(self.composer_w.get(), BUTTON_W);
        fits && !self.compact
            && !self.read_only
            && !self.is_home()
            && last_request(self.transcript.items()).is_some()
    }

    /// The composer's QA button (right side, before the model chip): runs
    /// the passes; Stop while they run; dimmed while a normal turn runs.
    pub(super) fn render_qa_button(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.shows_qa_button() {
            return None;
        }
        let hover_bg = theme.bg_hover;
        let base = div()
            .id("qa-button")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(5.))
            .h(px(26.))
            .px(px(8.))
            .rounded(px(RADIUS_SM))
            .text_size(px(TEXT_UI));
        let running = self.qa.running();
        if running {
            let label = self.qa.label().unwrap_or_default();
            return Some(
                crate::focus::tab_stop(base, theme.focus_ring)
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover_bg))
                    .text_color(theme.text)
                    .child(icon(Icon::Stop).size(px(11.)).text_color(theme.danger))
                    .child("Stop QA")
                    .tooltip(tooltip(format!("{label} · Stop the quality passes")))
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.stop_qa(window, cx);
                    }))
                    .into_any_element(),
            );
        }
        let passes = ui_prefs(cx).qa_passes;
        if self.busy() {
            return Some(
                base.opacity(0.45)
                    .text_color(theme.text_muted)
                    .child(icon(Icon::ShieldCheck).size(px(14.)).text_color(theme.text_muted))
                    .child("QA")
                    .tooltip(tooltip(
                        "Run quality passes on the last request · when this turn ends",
                    ))
                    .into_any_element(),
            );
        }
        let tip = match self.qa.last() {
            Some(Outcome::Clean { pass }) => format!(
                "Run quality passes on the last request ({passes}) · last run: no issues found \
                 in pass {pass}"
            ),
            Some(Outcome::Finished { passes: ran }) => format!(
                "Run quality passes on the last request ({passes}) · last run: {ran} passes, \
                 still fixing"
            ),
            _ => format!("Run quality passes on the last request ({passes})"),
        };
        Some(
            crate::focus::tab_stop(base, theme.focus_ring)
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .text_color(theme.text_muted)
                .child(icon(Icon::ShieldCheck).size(px(14.)).text_color(theme.text_muted))
                .child("QA")
                .tooltip(tooltip(tip))
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.start_qa(cx);
                }))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcript::{AssistantMessage, UserMessage};

    #[test]
    fn prompts_carry_their_tag_and_the_request() {
        let text = prompt(2, 3, "  Add a dark mode toggle  ");
        assert!(text.starts_with("[QA pass 2 of 3] "));
        assert!(text.contains("\"\"\"\nAdd a dark mode toggle\n\"\"\""));
        assert!(text.contains("\"No issues found\"") && text.contains("\"Fixed: "));
        assert_eq!(parse(&text), Some((2, 3)));
        assert_eq!(parse("[QA pass x of 2]"), None);
        assert_eq!(parse("please QA this"), None);
        // The fake agent answers "No issues found" when the request says
        // "clean": the prompt's own words must not.
        assert!(!text.contains("clean"));
        let long = prompt(1, 1, &"a".repeat(5000));
        assert!(long.contains(&format!("{}…", "a".repeat(REQUEST_MAX))));
    }

    #[test]
    fn verdicts_are_read_from_the_last_lines() {
        assert_eq!(verdict("Checked.\n\nNo issues found"), Verdict::NoIssues);
        assert_eq!(verdict("Checked.\n\n**No issues found.**\n"), Verdict::NoIssues);
        assert_eq!(verdict("x\nVerdict: no issues found"), Verdict::NoIssues);
        assert_eq!(
            verdict("Done.\nFixed: the empty state, a typo"),
            Verdict::Fixed("the empty state, a typo".into())
        );
        assert_eq!(verdict("I looked around."), Verdict::Unknown);
        assert_eq!(verdict(""), Verdict::Unknown);
    }

    #[test]
    fn passes_run_in_order_and_stop_early_on_no_issues() {
        let mut qa = Qa::default();
        let first = qa.start("build it", 3);
        assert_eq!(qa.label().as_deref(), Some("QA pass 1 of 3"));
        let Step::Send(second) = qa.turn_ended(Some(&first), Some("Fixed: a bug"), true) else {
            panic!("a second pass");
        };
        assert_eq!(parse(&second), Some((2, 3)));
        assert_eq!(
            qa.turn_ended(Some(&second), Some("All good.\nNo issues found"), true),
            Step::Idle
        );
        assert!(!qa.running());
        assert_eq!(qa.last(), Some(&Outcome::Clean { pass: 2 }));
    }

    #[test]
    fn every_pass_runs_when_each_finds_something() {
        let mut qa = Qa::default();
        let first = qa.start("build it", 2);
        let Step::Send(second) = qa.turn_ended(Some(&first), Some("Fixed: x"), true) else {
            panic!("a second pass");
        };
        assert_eq!(qa.turn_ended(Some(&second), Some("Fixed: y"), true), Step::Idle);
        assert_eq!(qa.last(), Some(&Outcome::Finished { passes: 2 }));
        // A reply without a verdict still moves on to the next pass.
        let first = qa.start("build it", 2);
        assert!(matches!(qa.turn_ended(Some(&first), Some("Looked."), true), Step::Send(_)));
    }

    #[test]
    fn a_failure_a_stop_or_a_message_of_the_users_ends_the_run() {
        let mut qa = Qa::default();
        let first = qa.start("build it", 2);
        assert_eq!(qa.turn_ended(Some(&first), Some("Fixed: x"), false), Step::Idle);
        assert_eq!(qa.last(), Some(&Outcome::Stopped));
        qa.start("build it", 2);
        assert_eq!(qa.turn_ended(Some("something else"), Some("ok"), true), Step::Idle);
        assert!(!qa.running());
        qa.start("build it", 2);
        qa.stop();
        assert!(!qa.running());
        assert_eq!(qa.turn_ended(Some("x"), None, true), Step::Idle);
    }

    fn user(id: &str, text: &str) -> TranscriptItem {
        TranscriptItem::User(UserMessage {
            message_id: id.into(),
            text: text.into(),
            files: vec![],
            brief_from: None,
            mid_turn: false,
            read: false,
        })
    }

    fn reply(id: &str, text: &str) -> TranscriptItem {
        TranscriptItem::Assistant(AssistantMessage {
            message_id: id.into(),
            text: text.into(),
            done: true,
        })
    }

    #[test]
    fn the_request_is_the_users_own_last_message() {
        let qa_text = prompt(1, 2, "add search");
        let items = vec![
            user("u1", "add search"),
            reply("a1", "Added."),
            user("u2", &qa_text),
            reply("a2", "Fixed: focus"),
        ];
        assert_eq!(last_request(&items).as_deref(), Some("add search"));
        assert_eq!(last_turn(&items), (Some(qa_text.as_str()), Some("Fixed: focus")));
        assert!(!edited_files(&items), "a QA pass is not a big task");
        assert_eq!(last_request(&[]), None);
    }

    #[test]
    fn decorate_puts_the_pass_in_front() {
        let mut qa = Qa::default();
        let live =
            LiveStatus { kind: super::super::turns::LiveKind::Thinking, text: "Thinking".into() };
        assert_eq!(qa.decorate(live.clone()).text, "Thinking");
        qa.start("x", 2);
        assert_eq!(qa.decorate(live).text, "QA pass 1 of 2 · Thinking");
    }
}
