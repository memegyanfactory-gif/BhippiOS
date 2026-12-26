//! QP, the quality pass (docs/qp-plan.md): what the core, the chat view and
//! the demo agent share. How many passes a run may have, how a pass's
//! message starts (and how the QA passes before it did), and what the
//! composer's QP button shows.
//!
//! The engine that runs the passes is `bhippi_core::qp`.

use serde::{Deserialize, Serialize};

/// How many passes a run may have, as the button's menu offers them.
pub const PASSES: [u32; 3] = [3, 6, 12];
/// What a plain click runs unless the user changed it in Settings.
pub const DEFAULT_PASSES: u32 = 3;

/// `n` as one of [`PASSES`]: the next one up (QA had 1 to 3 passes).
pub fn passes(n: u32) -> u32 {
    PASSES.into_iter().find(|p| *p >= n).unwrap_or(PASSES[PASSES.len() - 1])
}

/// How a pass's message starts.
const TAG: &str = "[Quality pass ";
/// How it started until 0.1.42, when the button was called QA.
const OLD_TAG: &str = "[QA pass ";
/// How a fresh reviewer's brief starts.
pub const REVIEW_TAG: &str = "[Fresh review]";
/// The last line of a pass or a review that would change nothing more.
pub const NOTHING_LEFT: &str = "Nothing left to improve";

/// What a pass's message says about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassMessage {
    pub pass: u32,
    pub total: u32,
    /// What it works on ("Detail"); empty for old QA passes.
    pub stage: String,
}

/// What the user reads instead of a pass's message, and on the live line:
/// "Quality pass 2 of 6 · Detail".
pub fn words(pass: u32, total: u32, stage: &str) -> String {
    let words = format!("Quality pass {pass} of {total}");
    if stage.is_empty() { words } else { format!("{words} · {stage}") }
}

impl PassMessage {
    pub fn words(&self) -> String {
        words(self.pass, self.total, &self.stage)
    }
}

/// The first line of a pass's message: `[Quality pass 2 of 6 · Detail]`.
pub fn tag(pass: u32, total: u32, stage: &str) -> String {
    format!("{TAG}{pass} of {total} · {stage}]")
}

/// Reads a pass's message, a new one or one of QA's (`[QA pass 1 of 2] …`).
pub fn parse(text: &str) -> Option<PassMessage> {
    let text = text.trim_start();
    let rest = text.strip_prefix(TAG).or_else(|| text.strip_prefix(OLD_TAG))?;
    let (head, _) = rest.split_once(']')?;
    let (numbers, stage) = head.split_once('·').unwrap_or((head, ""));
    let (pass, total) = numbers.split_once(" of ")?;
    let (pass, total) = (pass.trim().parse().ok()?, total.trim().parse().ok()?);
    (pass >= 1 && pass <= total).then(|| PassMessage { pass, total, stage: stage.trim().into() })
}

/// Why a run stands still.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum QpPause {
    /// The user stopped the pass.
    Stopped,
    /// The agent stopped with an error.
    Failed,
    /// Bhippi was closed.
    Closed,
    /// Switched off while a pass ran: the pass finishes, a click before
    /// that takes it back.
    SwitchedOff,
}

/// What the QP button shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QpState {
    #[default]
    Off,
    /// On: the passes start when the turn that runs (or the first request)
    /// is done.
    Waiting,
    /// On: a pass runs, or the next one is about to.
    Working,
    /// On: a fresh reviewer looks at the result before the next pass.
    Reviewing,
    /// Not on; a click goes on from here.
    Paused(QpPause),
    /// Every pass ran, or (`early`) nothing was left to improve.
    Done { early: bool },
}

impl QpState {
    /// Lit: more happens without the user doing anything.
    pub const fn is_on(self) -> bool {
        matches!(self, Self::Waiting | Self::Working | Self::Reviewing)
    }
}

/// A chat's quality pass as the app shows it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QpView {
    pub state: QpState,
    /// The passes chosen; 0 when off.
    pub total: u32,
    /// The pass it is at, from 1; 0 while waiting.
    pub pass: u32,
    /// What that pass works on.
    pub stage: String,
    /// Checks of the benchmark that are met, and how many it has (0 until
    /// the first pass has written them).
    pub met: u32,
    pub checks: u32,
    /// The fresh reviewer's chat while it looks.
    pub reviewer: Option<String>,
    /// When it came to where it is now (Unix ms; 0 when off).
    pub since: i64,
}

impl QpView {
    pub const fn is_on(&self) -> bool {
        self.state.is_on()
    }

    /// The button's few characters: "3x" while it waits, then "2/3". `None`
    /// when off.
    pub fn count(&self) -> Option<String> {
        match self.state {
            QpState::Off | QpState::Paused(QpPause::SwitchedOff) => None,
            QpState::Waiting => Some(format!("{}x", self.total)),
            _ => Some(format!("{}/{}", self.pass, self.total)),
        }
    }

    /// How far it is, 0 to 1: the passes that are behind it.
    pub fn progress(&self) -> f32 {
        let behind = match self.state {
            QpState::Off | QpState::Waiting => 0,
            QpState::Done { .. } => return 1.,
            _ => self.pass.saturating_sub(1),
        };
        behind as f32 / self.total.max(1) as f32
    }
}

/// How a run ended or why it stands still, for its line in the chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum QpEnd {
    /// Every pass ran.
    Finished,
    /// The benchmark was met before the last pass.
    Met,
    /// The agent stopped with an error.
    Failed,
    /// Bhippi was closed.
    Closed,
}

impl QpEnd {
    /// The line the chat shows. `pass`: the last one that ran, or the one
    /// it stands at.
    pub fn text(self, pass: u32, total: u32, met: u32, checks: u32) -> String {
        let checked = match (met, checks) {
            (_, 0) => String::new(),
            (m, c) if m == c => format!(", all {c} checks met"),
            (m, c) => format!(", {m} of {c} checks met"),
        };
        match self {
            Self::Finished => format!("Quality pass finished: {pass} of {total} passes{checked}."),
            Self::Met => format!(
                "Quality pass finished after pass {pass} of {total}{checked}: nothing worth \
                 changing was left."
            ),
            Self::Failed => format!(
                "Quality pass paused at pass {pass} of {total}: the agent stopped with an error. \
                 Click QP to go on."
            ),
            Self::Closed => format!(
                "Quality pass paused at pass {pass} of {total} when Bhippi closed. Click QP to go \
                 on."
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pass_message_reads_back_with_its_stage() {
        let text = format!("{}\nGoal: a chair", tag(2, 6, "Eyes and hair"));
        assert!(text.starts_with("[Quality pass 2 of 6 · Eyes and hair]"), "{text}");
        assert_eq!(
            parse(&text),
            Some(PassMessage { pass: 2, total: 6, stage: "Eyes and hair".into() })
        );
    }

    #[test]
    fn old_qa_passes_still_read() {
        let old = "[QA pass 1 of 2] Check your last request again.";
        assert_eq!(parse(old), Some(PassMessage { pass: 1, total: 2, stage: String::new() }));
        for other in ["please add a QA pass", "[QA pass x of 2] hi", "[QA pass 3 of 2] hi", ""] {
            assert_eq!(parse(other), None, "{other}");
        }
    }

    #[test]
    fn only_three_six_and_twelve_are_offered() {
        // QA's settings were 1 to 3.
        for (from, to) in [(0, 3), (1, 3), (2, 3), (3, 3), (4, 6), (6, 6), (7, 12), (99, 12)] {
            assert_eq!(passes(from), to);
        }
    }

    #[test]
    fn the_button_counts_and_fills() {
        let view = |state, pass| QpView { state, total: 3, pass, ..Default::default() };
        assert_eq!(QpView::default().count(), None);
        assert_eq!(view(QpState::Waiting, 0).count().as_deref(), Some("3x"));
        assert_eq!(view(QpState::Working, 2).count().as_deref(), Some("2/3"));
        assert_eq!(view(QpState::Paused(QpPause::Failed), 2).count().as_deref(), Some("2/3"));
        assert_eq!(view(QpState::Paused(QpPause::SwitchedOff), 2).count(), None);
        assert_eq!(view(QpState::Waiting, 0).progress(), 0.);
        assert!((view(QpState::Working, 2).progress() - 1. / 3.).abs() < 1e-6);
        assert_eq!(view(QpState::Done { early: true }, 2).progress(), 1.);
        for on in [QpState::Waiting, QpState::Working, QpState::Reviewing] {
            assert!(on.is_on());
        }
        for off in [QpState::Off, QpState::Paused(QpPause::Stopped), QpState::Done { early: false }]
        {
            assert!(!off.is_on());
        }
    }

    #[test]
    fn the_line_in_the_chat_says_what_was_reached() {
        assert_eq!(
            QpEnd::Finished.text(3, 3, 7, 8),
            "Quality pass finished: 3 of 3 passes, 7 of 8 checks met."
        );
        assert_eq!(QpEnd::Finished.text(3, 3, 0, 0), "Quality pass finished: 3 of 3 passes.");
        assert!(QpEnd::Met.text(4, 12, 8, 8).contains("after pass 4 of 12, all 8 checks met"));
        assert!(QpEnd::Failed.text(2, 6, 1, 8).contains("Click QP to go on"));
        assert!(QpEnd::Closed.text(2, 6, 1, 8).contains("Bhippi closed"));
    }
}
