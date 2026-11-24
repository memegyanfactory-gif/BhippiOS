use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChatStatus {
    #[default]
    Idle,
    /// A message was sent but the turn is waiting for a free slot (too many chats running).
    Queued,
    Running,
    /// Blocked on the user: an approval or a question.
    Waiting,
    Error,
    Done,
}

impl ChatStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Waiting => "waiting",
            Self::Error => "error",
            Self::Done => "done",
        }
    }

    /// Unknown values read back from storage fall back to `Idle`.
    pub fn parse(s: &str) -> Self {
        match s {
            "queued" => Self::Queued,
            "running" => Self::Running,
            "waiting" => Self::Waiting,
            "error" => Self::Error,
            "done" => Self::Done,
            _ => Self::Idle,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Queued => "Queued",
            Self::Running => "Running",
            Self::Waiting => "Waiting for you",
            Self::Error => "Error",
            Self::Done => "Done",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ToolKind {
    Bash,
    Edit,
    Read,
    Search,
    Web,
    Mcp,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionMode {
    #[default]
    Ask,
    AutoEdit,
    Plan,
    FullAuto,
}

impl PermissionMode {
    pub const ALL: [Self; 4] = [Self::Ask, Self::AutoEdit, Self::Plan, Self::FullAuto];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::AutoEdit => "auto-edit",
            Self::Plan => "plan",
            Self::FullAuto => "full-auto",
        }
    }

    /// Unknown values read back from storage fall back to `Ask`, the safest mode.
    pub fn parse(s: &str) -> Self {
        Self::ALL.into_iter().find(|m| m.as_str() == s).unwrap_or_default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ApprovalDecision {
    AllowOnce,
    AllowAlways,
    Deny,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlanItemStatus {
    Pending,
    InProgress,
    Completed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanItem {
    pub content: String,
    pub status: PlanItemStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FileChange {
    Created,
    Modified,
    Deleted,
}

/// Why an account can no longer serve a chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExhaustedReason {
    UsageLimit,
    RateLimit,
    Quota,
    AuthExpired,
}

/// The normalized event stream every adapter emits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "kebab-case")]
pub enum AgentEvent {
    /// What the user sent. Written by the core, never by an adapter.
    UserMessage {
        message_id: String,
        text: String,
    },
    /// The CLI's session is up. Carries its own session id when it reports one,
    /// which is what a later resume needs.
    SessionReady {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        native_session_id: Option<String>,
    },
    MessageDelta {
        message_id: String,
        text: String,
    },
    MessageDone {
        message_id: String,
        text: String,
    },
    ThinkingDelta {
        message_id: String,
        text: String,
    },
    ToolStart {
        tool_call_id: String,
        kind: ToolKind,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        input: Option<String>,
    },
    ToolUpdate {
        tool_call_id: String,
        /// The tool's whole output so far. It replaces what was shown before; it is not an increment.
        output: String,
    },
    ToolEnd {
        tool_call_id: String,
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output: Option<String>,
    },
    ApprovalRequest {
        approval_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool_call_id: Option<String>,
        kind: ToolKind,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    PlanUpdate {
        items: Vec<PlanItem>,
    },
    FileChanged {
        path: String,
        change: FileChange,
    },
    /// Every field is optional: adapters report only what their CLI reports.
    Usage {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        input_tokens: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output_tokens: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cache_tokens: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cost_usd: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        context_used: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        context_limit: Option<u64>,
    },
    Status {
        status: ChatStatus,
    },
    AccountExhausted {
        reason: ExhaustedReason,
        /// Unix seconds, when the CLI reports a reset time.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resets_at: Option<i64>,
    },
    Error {
        message: String,
        #[serde(default)]
        fatal: bool,
    },
}

impl AgentEvent {
    /// The tag stored in the `events.type` column.
    pub const fn type_name(&self) -> &'static str {
        match self {
            Self::UserMessage { .. } => "user-message",
            Self::SessionReady { .. } => "session-ready",
            Self::MessageDelta { .. } => "message-delta",
            Self::MessageDone { .. } => "message-done",
            Self::ThinkingDelta { .. } => "thinking-delta",
            Self::ToolStart { .. } => "tool-start",
            Self::ToolUpdate { .. } => "tool-update",
            Self::ToolEnd { .. } => "tool-end",
            Self::ApprovalRequest { .. } => "approval-request",
            Self::PlanUpdate { .. } => "plan-update",
            Self::FileChanged { .. } => "file-changed",
            Self::Usage { .. } => "usage",
            Self::Status { .. } => "status",
            Self::AccountExhausted { .. } => "account-exhausted",
            Self::Error { .. } => "error",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn type_name_matches_the_serialized_tag() {
        let events = [
            AgentEvent::MessageDelta { message_id: "m".into(), text: "hi".into() },
            AgentEvent::ToolStart {
                tool_call_id: "t".into(),
                kind: ToolKind::Bash,
                title: "ls".into(),
                input: None,
            },
            AgentEvent::Status { status: ChatStatus::Waiting },
            AgentEvent::AccountExhausted {
                reason: ExhaustedReason::UsageLimit,
                resets_at: Some(1),
            },
            AgentEvent::Error { message: "x".into(), fatal: false },
        ];
        for event in events {
            let json = serde_json::to_value(&event).unwrap();
            assert_eq!(json["t"], event.type_name());
            let back: AgentEvent = serde_json::from_value(json).unwrap();
            assert_eq!(back, event);
        }
    }

    #[test]
    fn permission_mode_round_trips_and_falls_back_to_ask() {
        for mode in PermissionMode::ALL {
            assert_eq!(PermissionMode::parse(mode.as_str()), mode);
        }
        assert_eq!(PermissionMode::parse("yolo"), PermissionMode::Ask);
    }

    #[test]
    fn chat_status_round_trips_through_storage_strings() {
        for status in [
            ChatStatus::Idle,
            ChatStatus::Queued,
            ChatStatus::Running,
            ChatStatus::Waiting,
            ChatStatus::Error,
            ChatStatus::Done,
        ] {
            assert_eq!(ChatStatus::parse(status.as_str()), status);
        }
        assert_eq!(ChatStatus::parse("something-new"), ChatStatus::Idle);
    }
}
