//! What the harness did by itself to keep a turn going (docs/harness-plan.md
//! H1): retries, a fallback to another agent, a silent turn, a loop, a
//! sign-in that ran out, a turn cut off by a crash. The core records these as
//! [`crate::AgentEvent::Harness`]; the chat shows each as one quiet line or
//! card. The agent never sees them.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum HarnessNotice {
    /// The turn failed for a reason that may pass (server overloaded, 5xx,
    /// network): it is sent again in `delay_secs`. `attempt` counts from 1.
    Retrying { attempt: u32, max: u32, delay_secs: u64, reason: String },
    /// Every account of `from` is used up, so the turn continues on `to`
    /// (the fallback setting). Agent display names.
    FellBack { from: String, to: String },
    /// Every account of `agent` is used up and no fallback is set: shown
    /// once, to say the setting exists.
    FallbackOffer { agent: String },
    /// Nothing came from the agent for `idle_secs` while no known long tool
    /// ran. The chat offers Stop and Resend.
    Stalled { idle_secs: u64 },
    /// The turn ran past the per-turn limit (`limit_secs`) and was stopped.
    TimeLimit { limit_secs: u64 },
    /// The agent repeated itself `count` times (`detail`: the call or the
    /// error); its next message carries a short nudge.
    Loop { detail: String, count: u32 },
    /// The agent's sign-in ran out: the turn stopped cleanly and resumes
    /// once it is signed in again (or with the card's Resume).
    SignInNeeded {
        agent: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account: Option<String>,
    },
    /// The turn was cut off by a crash (of the agent or of Bhippi): the
    /// chat offers to run `message_id` again.
    CutOff {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message_id: Option<String>,
    },
    /// The chat's quality pass ended, or stands still (docs/qp-plan.md):
    /// `pass` of `total` passes, `met` of the benchmark's `checks`.
    QualityPass { end: crate::qp::QpEnd, pass: u32, total: u32, met: u32, checks: u32 },
    /// What becomes of a `/compact` that did not simply happen.
    Compact { state: CompactState },
}

/// See [`HarnessNotice::Compact`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CompactState {
    /// Asked for during a turn: it comes after it.
    Waits,
    /// The conversation is too short to compact.
    TooShort,
    /// The agent's model gave no usable summary; the core hands the next
    /// message a record of the conversation instead.
    NoSummary,
}

impl HarnessNotice {
    /// The line the chat shows for it.
    pub fn text(&self) -> String {
        match self {
            Self::Retrying { attempt, max, delay_secs, reason } => format!(
                "Temporary error ({reason}). Trying again in {delay_secs}s (attempt {attempt} of {max})."
            ),
            Self::FellBack { from, to } => format!(
                "Every {from} account is used up. The turn continues on {to} (Settings › Providers › \
                 Fallback agent)."
            ),
            Self::FallbackOffer { agent } => format!(
                "Every {agent} account is used up. Settings › Providers › Fallback agent can \
                 continue such turns on another agent."
            ),
            Self::Stalled { idle_secs } => format!(
                "No word from the agent for {}. Stop it, or send the request again.",
                span(*idle_secs)
            ),
            Self::TimeLimit { limit_secs } => {
                format!("The turn ran past its {} limit and was stopped.", span(*limit_secs))
            }
            Self::Loop { detail, count } => format!(
                "The agent repeated itself {count} times ({detail}). Its next message asks it to \
                 try another way."
            ),
            Self::SignInNeeded { agent, account } => match account {
                Some(account) => format!(
                    "{agent} needs you to sign in again ({account}). The turn goes on once you do."
                ),
                None => {
                    format!("{agent} needs you to sign in again. The turn goes on once you do.")
                }
            },
            Self::CutOff { .. } => "This turn was cut off before it finished.".to_owned(),
            Self::QualityPass { end, pass, total, met, checks } => {
                end.text(*pass, *total, *met, *checks)
            }
            Self::Compact { state } => match state {
                CompactState::Waits => {
                    "The conversation is compacted when this turn ends. Press Stop to do it now."
                }
                CompactState::TooShort => "There is nothing to compact yet.",
                CompactState::NoSummary => {
                    "The model could not write a usable summary, so Bhippi made one itself."
                }
            }
            .to_owned(),
        }
    }
}

/// "45s", "10 min", "2 h".
fn span(secs: u64) -> String {
    match secs {
        0..120 => format!("{secs}s"),
        120..7200 => format!("{} min", secs / 60),
        _ => format!("{} h", secs / 3600),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_round_trip_and_read_well() {
        let all = [
            HarnessNotice::Retrying { attempt: 1, max: 3, delay_secs: 2, reason: "x".into() },
            HarnessNotice::FellBack { from: "Claude".into(), to: "Codex".into() },
            HarnessNotice::FallbackOffer { agent: "Claude".into() },
            HarnessNotice::Stalled { idle_secs: 600 },
            HarnessNotice::TimeLimit { limit_secs: 7200 },
            HarnessNotice::Loop { detail: "Read a.rs".into(), count: 3 },
            HarnessNotice::SignInNeeded { agent: "Claude".into(), account: None },
            HarnessNotice::CutOff { message_id: Some("m".into()) },
            HarnessNotice::Compact { state: CompactState::NoSummary },
            HarnessNotice::QualityPass {
                end: crate::qp::QpEnd::Finished,
                pass: 3,
                total: 3,
                met: 7,
                checks: 8,
            },
        ];
        for notice in all {
            let json = serde_json::to_string(&notice).unwrap();
            assert_eq!(serde_json::from_str::<HarnessNotice>(&json).unwrap(), notice);
            assert!(!notice.text().is_empty());
        }
        assert!(HarnessNotice::Stalled { idle_secs: 600 }.text().contains("10 min"));
    }
}
