//! What the phone shows, built from the store and folded with the same
//! [`Transcript`], step labels and summary lines the desktop chat uses, so a
//! chat reads the same on both.

use std::collections::HashMap;

use base64::Engine as _;
use bhippi_protocol::{
    AgentEvent, ApprovalDecision, Chat, ChatStatus, PlanDecision, PlanItemStatus, ToolKind,
};
use bhippi_ui::activity;
use bhippi_ui::steps::{one_line, step_label};
use bhippi_ui::transcript::{
    ApprovalState, PlanReviewState, QuestionState, ToolState, Transcript, TranscriptItem,
};
use serde::Serialize;

/// Most transcript items sent for one chat (newest kept); the phone asks
/// for more when scrolled to the top.
pub const DEFAULT_ITEMS: usize = 120;
/// Longest text of one item, so a huge reply or output cannot stall the phone.
const MAX_TEXT: usize = 24_000;
const MAX_OUTPUT: usize = 1_500;

/// The status names the phone colours its dots by (as the desktop does).
pub fn status_name(status: ChatStatus) -> &'static str {
    match status {
        ChatStatus::Running | ChatStatus::Queued => "running",
        ChatStatus::Waiting => "waiting",
        ChatStatus::Error => "error",
        ChatStatus::Done => "done",
        ChatStatus::Idle => "idle",
    }
}

pub fn chat_name(chat: &Chat) -> String {
    chat.title.clone().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| chat.planet_name.clone())
}

fn clip(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ProjectSummary {
    pub id: String,
    pub name: String,
    /// A `data:` URL of the project's avatar, when it has artwork.
    pub avatar: Option<String>,
    pub running: usize,
    pub waiting: usize,
    pub chats: usize,
    /// Unix milliseconds of its newest chat activity.
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Home {
    pub pc: String,
    pub projects: Vec<ProjectSummary>,
    pub running: usize,
    pub waiting: usize,
    /// The Orchestrator's current run, when there is one.
    pub orchestrator: Option<ChatRow>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ChatRow {
    pub id: String,
    pub name: String,
    pub agent: String,
    pub model: Option<String>,
    pub status: &'static str,
    /// Sub-chats are indented under their parent.
    pub depth: usize,
    pub branch: Option<String>,
    /// What it is doing now, or its last reply's first line.
    pub line: Option<String>,
    pub updated_at: i64,
    pub pinned: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ProjectView {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
    pub path: String,
    pub chats: Vec<ChatRow>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Step {
    pub verb: String,
    pub subject: Option<String>,
    pub added: Option<usize>,
    pub removed: Option<usize>,
    pub state: &'static str,
    pub kind: &'static str,
    pub output: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct QuestionView {
    pub id: String,
    pub header: String,
    pub question: String,
    pub options: Vec<OptionView>,
    pub multi: bool,
    pub other: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct OptionView {
    pub label: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PlanEntry {
    pub text: String,
    pub status: &'static str,
}

/// One row of a chat on the phone.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "k", rename_all = "snake_case")]
pub enum Item {
    User {
        id: String,
        text: String,
        files: Vec<String>,
    },
    Assistant {
        id: String,
        text: String,
        done: bool,
    },
    /// A run of steps: the desktop's summary line and each step's label.
    Steps {
        summary: String,
        running: bool,
        failed: usize,
        steps: Vec<Step>,
    },
    Approval {
        id: String,
        title: String,
        detail: Option<String>,
        kind: &'static str,
        state: String,
    },
    Question {
        id: String,
        questions: Vec<QuestionView>,
        state: String,
    },
    PlanReview {
        id: String,
        plan: String,
        state: String,
    },
    Plan {
        entries: Vec<PlanEntry>,
    },
    Error {
        text: String,
    },
    Note {
        text: String,
    },
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ChatView {
    pub id: String,
    pub name: String,
    pub project_id: String,
    pub project: String,
    pub agent: String,
    pub model: Option<String>,
    pub status: &'static str,
    /// The live activity line ("Running the tests").
    pub activity: Option<String>,
    pub items: Vec<Item>,
    /// Older items were left out.
    pub more: bool,
    /// Approvals, questions or plans waiting for an answer.
    pub pending: usize,
    pub orchestrator: bool,
}

fn kind_name(kind: ToolKind) -> &'static str {
    match kind {
        ToolKind::Bash => "bash",
        ToolKind::Edit => "edit",
        ToolKind::Read => "read",
        ToolKind::Search => "search",
        ToolKind::Web => "web",
        ToolKind::Mcp => "mcp",
        ToolKind::Other => "other",
    }
}

fn decision_name(d: ApprovalDecision) -> &'static str {
    match d {
        ApprovalDecision::AllowOnce => "allowed",
        ApprovalDecision::AllowAlways => "allowed always",
        ApprovalDecision::Deny => "denied",
    }
}

/// Folds a chat's events into the phone's items.
pub fn items(transcript: &Transcript) -> Vec<Item> {
    let all = transcript.items();
    let mut out = Vec::new();
    let mut ix = 0;
    while ix < all.len() {
        if let Some(group) = activity::group_at(all, ix) {
            let tools: Vec<_> = all[group.start..group.end]
                .iter()
                .filter_map(|item| match item {
                    TranscriptItem::Tool(tool) if !bhippi_ui::steps::is_task_list_update(tool) => {
                        Some(tool)
                    }
                    _ => None,
                })
                .collect();
            if !tools.is_empty() {
                let summary = activity::summarize(tools.iter().copied());
                let steps = tools
                    .iter()
                    .map(|tool| {
                        let label = step_label(tool);
                        let output = tool.output.trim();
                        Step {
                            verb: label.verb,
                            subject: label.subject,
                            added: label.counts.map(|c| c.0),
                            removed: label.counts.map(|c| c.1),
                            state: match tool.state {
                                ToolState::Running => "running",
                                ToolState::Ok => "ok",
                                ToolState::Failed => "failed",
                            },
                            kind: kind_name(tool.kind),
                            output: (!output.is_empty()).then(|| clip(output, MAX_OUTPUT)),
                        }
                    })
                    .collect();
                out.push(Item::Steps {
                    summary: summary.text(),
                    running: summary.running,
                    failed: summary.failed,
                    steps,
                });
            }
            ix = group.end;
            continue;
        }
        match &all[ix] {
            TranscriptItem::User(m) => out.push(Item::User {
                id: m.message_id.clone(),
                text: clip(&m.text, MAX_TEXT),
                files: m.files.iter().map(|f| bhippi_ui::activity::file_name(f)).collect(),
            }),
            TranscriptItem::Assistant(m) => out.push(Item::Assistant {
                id: m.message_id.clone(),
                text: clip(&bhippi_protocol::spoken::display_text(&m.text), MAX_TEXT),
                done: m.done,
            }),
            TranscriptItem::Approval(a) => out.push(Item::Approval {
                id: a.approval_id.clone(),
                title: a.title.clone(),
                detail: a.detail.as_deref().map(|d| clip(d, MAX_OUTPUT)),
                kind: kind_name(a.kind),
                state: match a.state {
                    ApprovalState::Pending => "pending".into(),
                    ApprovalState::Decided(d) => decision_name(d).into(),
                    ApprovalState::Resolved => "resolved".into(),
                },
            }),
            TranscriptItem::Question(q) => out.push(Item::Question {
                id: q.question_id.clone(),
                questions: q
                    .questions
                    .iter()
                    .map(|q| QuestionView {
                        id: q.id.clone(),
                        header: q.header.clone(),
                        question: q.question.clone(),
                        options: q
                            .options
                            .iter()
                            .map(|o| OptionView {
                                label: o.label.clone(),
                                description: o.description.clone(),
                            })
                            .collect(),
                        multi: q.multi_select,
                        other: q.allow_other,
                    })
                    .collect(),
                state: match &q.state {
                    QuestionState::Pending => "pending".into(),
                    QuestionState::Answered(Some(answers)) => {
                        let picked: Vec<String> = answers.iter().flat_map(|a| a.values()).collect();
                        format!("answered: {}", picked.join(", "))
                    }
                    QuestionState::Answered(None) => "skipped".into(),
                    QuestionState::Resolved => "resolved".into(),
                },
            }),
            TranscriptItem::PlanReview(p) => out.push(Item::PlanReview {
                id: p.approval_id.clone(),
                plan: clip(&p.plan, MAX_TEXT),
                state: match &p.state {
                    PlanReviewState::Pending => "pending".into(),
                    PlanReviewState::Decided(PlanDecision::Approve { .. }) => "approved".into(),
                    PlanReviewState::Decided(PlanDecision::KeepPlanning { .. }) => {
                        "kept planning".into()
                    }
                    PlanReviewState::Resolved => "resolved".into(),
                },
            }),
            TranscriptItem::Plan(entries) => out.push(Item::Plan {
                entries: entries
                    .iter()
                    .map(|e| PlanEntry {
                        text: e.content.clone(),
                        status: match e.status {
                            PlanItemStatus::Pending => "pending",
                            PlanItemStatus::InProgress => "in_progress",
                            PlanItemStatus::Completed => "completed",
                        },
                    })
                    .collect(),
            }),
            TranscriptItem::Error(e) => {
                out.push(Item::Error { text: clip(&e.message, MAX_OUTPUT) })
            }
            TranscriptItem::Handoff(h) => out.push(Item::Note {
                text: match h.direction {
                    bhippi_protocol::HandoffDirection::To => {
                        format!("Handed off to {}", h.chat_name)
                    }
                    bhippi_protocol::HandoffDirection::From => {
                        format!("Continued from {}", h.chat_name)
                    }
                },
            }),
            TranscriptItem::PeerEditing(p) => {
                out.push(Item::Note { text: format!("{} is also editing {}", p.chat_name, p.path) })
            }
            TranscriptItem::HandoffReport(r) => out.push(Item::Note {
                text: format!(
                    "{} {}: {}",
                    r.chat_name,
                    if r.ok { "finished" } else { "stopped" },
                    one_line(&r.summary, 160)
                ),
            }),
            TranscriptItem::Subagents(group) => {
                let names: Vec<String> = group
                    .task_ids
                    .iter()
                    .filter_map(|id| transcript.task(id))
                    .map(|t| one_line(&t.description, 60))
                    .collect();
                let n = group.task_ids.len();
                out.push(Item::Note {
                    text: format!(
                        "{n} subagent{}{}",
                        if n == 1 { "" } else { "s" },
                        if names.is_empty() {
                            String::new()
                        } else {
                            format!(": {}", names.join(" · "))
                        }
                    ),
                });
            }
            TranscriptItem::AccountChange(_) | TranscriptItem::AccountNotice(_) => {
                out.push(Item::Note { text: "The chat's account changed (limits).".into() })
            }
            TranscriptItem::ComputerStopped(stop) => out.push(Item::Note {
                text: if stop.allowed {
                    format!("Computer use stopped: {}. Allowed again since.", stop.reason)
                } else {
                    format!("Computer use stopped: {}.", stop.reason)
                },
            }),
            TranscriptItem::Tool(_) | TranscriptItem::Thinking(_) => {}
        }
        ix += 1;
    }
    out
}

fn pending_count(items: &[Item]) -> usize {
    items
        .iter()
        .filter(|i| match i {
            Item::Approval { state, .. }
            | Item::Question { state, .. }
            | Item::PlanReview { state, .. } => state == "pending",
            _ => false,
        })
        .count()
}

/// A chat's phone view from its stored events. `limit`: newest items kept.
pub fn chat_view(
    chat: &Chat,
    project_name: &str,
    agent_name: &str,
    events: &[AgentEvent],
    limit: usize,
    orchestrator: bool,
) -> ChatView {
    let transcript = Transcript::from_events(events);
    let mut all = items(&transcript);
    let pending = pending_count(&all);
    let more = all.len() > limit;
    if more {
        all.drain(..all.len() - limit);
    }
    ChatView {
        id: chat.id.clone(),
        name: chat_name(chat),
        project_id: chat.project_id.clone(),
        project: project_name.to_string(),
        agent: agent_name.to_string(),
        model: chat.model.clone(),
        status: status_name(chat.status),
        activity: transcript.activity().map(|a| one_line(a, 140)),
        items: all,
        more,
        pending,
        orchestrator,
    }
}

/// What a chat row says: the live activity while it works, else the first
/// line of its last reply.
pub fn row_line(chat: &Chat, events: &[AgentEvent]) -> Option<String> {
    if matches!(chat.status, ChatStatus::Running | ChatStatus::Queued) {
        let transcript = Transcript::from_events(events);
        if let Some(activity) = transcript.activity() {
            return Some(one_line(activity, 100));
        }
        if let Some(TranscriptItem::Tool(tool)) =
            transcript.items().iter().rev().find(|i| matches!(i, TranscriptItem::Tool(_)))
        {
            return Some(one_line(&bhippi_ui::steps::running_text(tool), 100));
        }
        return Some(if chat.status == ChatStatus::Queued {
            "Queued".into()
        } else {
            "Working…".into()
        });
    }
    if chat.status == ChatStatus::Waiting {
        return Some("Waiting for you".into());
    }
    events.iter().rev().find_map(|e| match e {
        AgentEvent::MessageDone { text, .. } if !text.trim().is_empty() => {
            let shown = bhippi_protocol::spoken::without_tags(text);
            let first = shown.lines().find(|l| !l.trim().is_empty()).unwrap_or_default();
            // A row is plain text: no markdown marks.
            let plain: String = first.replace("**", "").replace('`', "");
            Some(one_line(plain.trim_start_matches(['#', '>', '-', ' ']), 100))
        }
        _ => None,
    })
}

/// A chat row; `events` only needed for its line.
pub fn chat_row(chat: &Chat, agent_name: &str, depth: usize, events: &[AgentEvent]) -> ChatRow {
    ChatRow {
        id: chat.id.clone(),
        name: chat_name(chat),
        agent: agent_name.to_string(),
        model: chat.model.clone(),
        status: status_name(chat.status),
        depth,
        branch: chat.branch.clone(),
        line: row_line(chat, events),
        updated_at: chat.updated_at,
        pinned: chat.pinned,
    }
}

/// Chats in tree order: parents (pinned first, newest first) each followed
/// by their sub-chats, with depths.
pub fn tree_order(chats: &[Chat]) -> Vec<(usize, &Chat)> {
    let ids: std::collections::HashSet<&str> = chats.iter().map(|c| c.id.as_str()).collect();
    let mut children: HashMap<&str, Vec<&Chat>> = HashMap::new();
    let mut roots = Vec::new();
    for chat in chats {
        match chat.parent_chat_id.as_deref() {
            Some(parent)
                if ids.contains(parent)
                    && matches!(
                        chat.origin,
                        bhippi_protocol::ChatOrigin::SubChat
                            | bhippi_protocol::ChatOrigin::SubChatUser
                    ) =>
            {
                children.entry(parent).or_default().push(chat)
            }
            _ => roots.push(chat),
        }
    }
    let order = |list: &mut Vec<&Chat>| {
        list.sort_by_key(|c| (std::cmp::Reverse(c.pinned), std::cmp::Reverse(c.updated_at)))
    };
    order(&mut roots);
    let mut out = Vec::new();
    fn walk<'a>(
        chat: &'a Chat,
        depth: usize,
        children: &mut HashMap<&str, Vec<&'a Chat>>,
        out: &mut Vec<(usize, &'a Chat)>,
    ) {
        out.push((depth, chat));
        if let Some(mut kids) = children.remove(chat.id.as_str()) {
            kids.sort_by_key(|c| c.created_at);
            for kid in kids {
                walk(kid, depth + 1, children, out);
            }
        }
    }
    for root in roots {
        walk(root, 0, &mut children, &mut out);
    }
    out
}

/// The avatar of a project as a `data:` URL.
pub fn avatar_url(saved: Option<&str>, project_path: &str) -> Option<String> {
    use bhippi_ui::avatars::{Avatar, builtin_svg, pixel_svg};
    let b64 = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
    match Avatar::resolve(saved, project_path) {
        Avatar::Pixel(n) => {
            pixel_svg(n).map(|svg| format!("data:image/svg+xml;base64,{}", b64(svg)))
        }
        Avatar::Builtin(n) => {
            builtin_svg(n).map(|svg| format!("data:image/svg+xml;base64,{}", b64(svg)))
        }
        Avatar::File(path) => {
            let bytes = std::fs::read(path).ok().filter(|b| b.len() < 256 * 1024)?;
            Some(format!("data:image/png;base64,{}", b64(&bytes)))
        }
    }
}

#[cfg(test)]
mod tests {
    use bhippi_protocol::{ChatOrigin, PermissionMode, WorkspaceMode};

    use super::*;

    fn chat(id: &str, parent: Option<&str>, origin: ChatOrigin, updated: i64) -> Chat {
        Chat {
            id: id.into(),
            project_id: "p".into(),
            planet_name: format!("Planet {id}"),
            title: None,
            agent_id: "echo".into(),
            model: None,
            effort: None,
            mode: PermissionMode::Ask,
            status: ChatStatus::Idle,
            workspace: WorkspaceMode::Shared,
            branch: None,
            pinned: false,
            archived: false,
            created_at: updated,
            updated_at: updated,
            parent_chat_id: parent.map(str::to_string),
            origin,
        }
    }

    #[test]
    fn subchats_hang_under_their_parent() {
        let chats = vec![
            chat("a", None, ChatOrigin::User, 1),
            chat("b", None, ChatOrigin::User, 5),
            chat("a1", Some("a"), ChatOrigin::SubChat, 2),
            chat("a1x", Some("a1"), ChatOrigin::SubChat, 3),
            chat("h", Some("b"), ChatOrigin::Handoff, 4),
        ];
        let order: Vec<(usize, &str)> =
            tree_order(&chats).into_iter().map(|(d, c)| (d, c.id.as_str())).collect();
        assert_eq!(order, vec![(0, "b"), (0, "h"), (0, "a"), (1, "a1"), (2, "a1x")]);
    }

    #[test]
    fn steps_use_the_desktop_labels_and_summary() {
        let events = vec![
            AgentEvent::UserMessage {
                message_id: "u".into(),
                text: "fix it".into(),
                files: vec![],
            },
            AgentEvent::ToolStart {
                tool_call_id: "t1".into(),
                kind: ToolKind::Read,
                title: "src/main.rs".into(),
                input: None,
            },
            AgentEvent::ToolEnd { tool_call_id: "t1".into(), ok: true, output: None },
            AgentEvent::ToolStart {
                tool_call_id: "t2".into(),
                kind: ToolKind::Bash,
                title: "cargo test".into(),
                input: None,
            },
            AgentEvent::MessageDone {
                message_id: "m".into(),
                text: "<say>Done.</say>All fixed.".into(),
            },
            AgentEvent::Status { status: ChatStatus::Running },
        ];
        let mut c = chat("a", None, ChatOrigin::User, 1);
        c.status = ChatStatus::Running;
        let view = chat_view(&c, "Shop", "Echo", &events, DEFAULT_ITEMS, false);
        assert_eq!(view.status, "running");
        assert!(matches!(&view.items[0], Item::User { text, .. } if text == "fix it"));
        let Item::Steps { summary, steps, running, .. } = &view.items[1] else {
            panic!("a step group: {:?}", view.items);
        };
        assert!(*running);
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].state, "ok");
        assert_eq!(steps[1].state, "running");
        assert!(
            summary.to_lowercase().contains("main.rs") || summary.contains("Read"),
            "{summary}"
        );
        let Item::Assistant { text, .. } = &view.items[2] else { panic!() };
        assert!(
            text.contains("> Done.") && text.contains("All fixed."),
            "the spoken line is a caption: {text}"
        );
        // The row line while running.
        assert!(row_line(&c, &events).is_some());
    }

    #[test]
    fn long_chats_send_their_newest_items() {
        let events: Vec<AgentEvent> = (0..10)
            .map(|n| AgentEvent::UserMessage {
                message_id: format!("u{n}"),
                text: format!("m{n}"),
                files: vec![],
            })
            .collect();
        let view = chat_view(&chat("a", None, ChatOrigin::User, 1), "P", "E", &events, 3, false);
        assert!(view.more);
        assert_eq!(view.items.len(), 3);
        assert!(matches!(&view.items[2], Item::User { text, .. } if text == "m9"));
    }

    #[test]
    fn avatars_become_data_urls() {
        let url = avatar_url(Some("builtin:3"), "D:/x").unwrap();
        assert!(url.starts_with("data:image/svg+xml;base64,"));
        assert!(avatar_url(None, "D:/y").is_some());
    }
}
