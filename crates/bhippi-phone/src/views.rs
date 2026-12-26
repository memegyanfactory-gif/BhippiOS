//! What the phone shows, built from the store and folded with the same
//! [`Transcript`], step labels and summary lines the desktop chat uses, so a
//! chat reads the same on both.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use base64::Engine as _;
use bhippi_protocol::{
    AgentEvent, ApprovalDecision, Chat, ChatStatus, PlanDecision, PlanItemStatus, ToolKind,
};
use bhippi_ui::activity;
use bhippi_ui::steps::{one_line, step_label};
use bhippi_ui::transcript::{
    ApprovalState, PlanReviewState, QuestionState, ToolCall, ToolState, Transcript, TranscriptItem,
};
use serde::Serialize;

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

pub fn clip(text: &str, max: usize) -> String {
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
    /// Its avatar's name; the picture is sent to each phone once.
    pub avatar: String,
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
    pub avatar: String,
    pub path: String,
    pub chats: Vec<ChatRow>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Step {
    pub id: String,
    pub verb: String,
    pub subject: Option<String>,
    pub added: Option<usize>,
    pub removed: Option<usize>,
    pub state: &'static str,
    pub kind: &'static str,
    /// It printed something, sent when the user asks for it.
    pub out: bool,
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
    /// A reply. Its text stays on the PC: the phone gets `blocks`, the
    /// markdown as HTML from the desktop's parser (see [`crate::markdown`]),
    /// filled in by [`crate::live::LiveChat`].
    Assistant {
        id: String,
        #[serde(skip)]
        text: String,
        blocks: Vec<String>,
        done: bool,
    },
    /// A run of steps: the desktop's summary line and, once unfolded on
    /// the phone, each step's label.
    Steps {
        summary: String,
        /// The same line as HTML, styled as the desktop draws it: file names
        /// stand out, added lines green, removed and failed red.
        line: String,
        running: bool,
        failed: usize,
        count: usize,
        #[serde(skip_serializing_if = "Option::is_none")]
        steps: Option<Vec<Step>>,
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
        /// The plan as HTML blocks (see [`crate::markdown`]).
        plan: Vec<String>,
        state: String,
    },
    /// The task card: rows as the desktop words them (the task, or what
    /// is being done while in progress) and "2 of 4 done".
    Plan {
        entries: Vec<PlanEntry>,
        done: String,
    },
    Error {
        text: String,
    },
    Note {
        text: String,
    },
    /// A live widget card (docs/chat-widgets-plan.md). A running timer
    /// counts on from `base_ms` at host time `at_ms`; taps send `widget`.
    Widget {
        id: String,
        revision: i64,
        widget: bhippi_protocol::widgets::Widget,
        base_ms: u64,
        at_ms: u64,
        running: bool,
    },
}

/// What a chat's screen says around its rows.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Head {
    pub id: String,
    pub name: String,
    pub project_id: String,
    pub project: String,
    pub agent_id: String,
    pub agent: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub status: &'static str,
    /// The live activity line ("Running the tests").
    pub activity: Option<String>,
    pub thinking: bool,
    /// There are earlier rows.
    pub more: bool,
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

/// A run of steps' line as HTML, from the desktop's own spans.
fn summary_html(summary: &activity::ToolSummary) -> String {
    let (text, ranges) = summary.layout();
    let mut out = String::new();
    let mut at = 0;
    for (range, span) in ranges {
        out.push_str(&crate::markdown::escaped(&text[at..range.start]));
        let class = match span {
            activity::Span::Text(_) => "",
            activity::Span::File(_) => "file",
            activity::Span::Added(_) => "add",
            activity::Span::Removed(_) | activity::Span::Failed(_) => "del",
        };
        let piece = crate::markdown::escaped(&text[range.clone()]);
        if class.is_empty() {
            out.push_str(&piece);
        } else {
            out.push_str(&format!("<span class=\"{class}\">{piece}</span>"));
        }
        at = range.end;
    }
    out.push_str(&crate::markdown::escaped(&text[at..]));
    out
}

/// The phone's rows from transcript item `from` on, each with the name it
/// keeps. `open`: the runs of steps whose steps are wanted.
pub fn items(transcript: &Transcript, from: usize, open: &HashSet<String>) -> Vec<(String, Item)> {
    let all = transcript.items();
    let mut out = Vec::new();
    let mut ix = from;
    while ix < all.len() {
        if let Some(group) = activity::group_at(all, ix) {
            let mut tools: Vec<_> = all[group.start..group.end]
                .iter()
                .filter_map(|item| match item {
                    TranscriptItem::Tool(tool) if !bhippi_ui::steps::is_task_list_update(tool) => {
                        Some(tool)
                    }
                    _ => None,
                })
                .collect();
            // The tool working at the very end is the live line under the
            // chat (as on the desktop), not a row of its own.
            if group.end == all.len() && tools.last().is_some_and(|t| t.state == ToolState::Running)
            {
                tools.pop();
            }
            if !tools.is_empty() {
                let summary = activity::summarize(tools.iter().copied());
                let key = format!("s:{}", tools[0].tool_call_id);
                let steps = open.contains(&key).then(|| tools.iter().map(|t| step(t)).collect());
                let item = Item::Steps {
                    summary: summary.text(),
                    line: summary_html(&summary),
                    running: summary.running,
                    failed: summary.failed,
                    count: tools.len(),
                    steps,
                };
                out.push((key, item));
            }
            ix = group.end;
            continue;
        }
        let mut push = |key: String, item: Item| out.push((key, item));
        match &all[ix] {
            TranscriptItem::User(m) => push(
                format!("u:{}", m.message_id),
                Item::User {
                    id: m.message_id.clone(),
                    // A quality pass's message is for the agent.
                    text: bhippi_protocol::qp::parse(&m.text)
                        .map_or_else(|| clip(&m.text, MAX_TEXT), |pass| pass.words()),
                    files: m.files.iter().map(|f| bhippi_ui::activity::file_name(f)).collect(),
                },
            ),
            TranscriptItem::Assistant(m) => push(
                format!("m:{}", m.message_id),
                Item::Assistant {
                    id: m.message_id.clone(),
                    text: clip(&bhippi_protocol::spoken::display_text(&m.text), MAX_TEXT),
                    blocks: Vec::new(),
                    done: m.done,
                },
            ),
            TranscriptItem::Approval(a) => push(
                format!("a:{}", a.approval_id),
                Item::Approval {
                    id: a.approval_id.clone(),
                    title: a.title.clone(),
                    detail: a.detail.as_deref().map(|d| clip(d, MAX_OUTPUT)),
                    kind: kind_name(a.kind),
                    state: match a.state {
                        ApprovalState::Pending => "pending".into(),
                        ApprovalState::Decided(d) => decision_name(d).into(),
                        ApprovalState::Resolved => "resolved".into(),
                    },
                },
            ),
            TranscriptItem::Question(q) => push(
                format!("q:{}", q.question_id),
                Item::Question {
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
                            let picked: Vec<String> =
                                answers.iter().flat_map(|a| a.values()).collect();
                            format!("answered: {}", picked.join(", "))
                        }
                        QuestionState::Answered(None) => "skipped".into(),
                        QuestionState::Resolved => "resolved".into(),
                    },
                },
            ),
            TranscriptItem::PlanReview(p) => push(
                format!("r:{}", p.approval_id),
                Item::PlanReview {
                    id: p.approval_id.clone(),
                    plan: crate::markdown::blocks(&clip(&p.plan, MAX_TEXT)),
                    state: match &p.state {
                        PlanReviewState::Pending => "pending".into(),
                        PlanReviewState::Decided(PlanDecision::Approve { .. }) => "approved".into(),
                        PlanReviewState::Decided(PlanDecision::KeepPlanning { .. }) => {
                            "kept planning".into()
                        }
                        PlanReviewState::Resolved => "resolved".into(),
                    },
                },
            ),
            TranscriptItem::Plan(entries) => push(
                format!("x:{ix}"),
                Item::Plan {
                    done: bhippi_ui::chat_view::plan_card::done_label(entries),
                    entries: entries
                        .iter()
                        .map(|e| PlanEntry {
                            text: bhippi_ui::chat_view::plan_card::row_label(e),
                            status: match e.status {
                                PlanItemStatus::Pending => "pending",
                                PlanItemStatus::InProgress => "in_progress",
                                PlanItemStatus::Completed => "completed",
                            },
                        })
                        .collect(),
                },
            ),
            TranscriptItem::Error(e) => {
                push(format!("x:{ix}"), Item::Error { text: clip(&e.message, MAX_OUTPUT) })
            }
            TranscriptItem::Handoff(h) => push(
                format!("x:{ix}"),
                Item::Note {
                    text: match h.direction {
                        bhippi_protocol::HandoffDirection::To => {
                            format!("Handed off to {}", h.chat_name)
                        }
                        bhippi_protocol::HandoffDirection::From => {
                            format!("Continued from {}", h.chat_name)
                        }
                    },
                },
            ),
            TranscriptItem::PeerEditing(p) => push(
                format!("x:{ix}"),
                Item::Note { text: format!("{} is also editing {}", p.chat_name, p.path) },
            ),
            TranscriptItem::HandoffReport(r) => push(
                format!("x:{ix}"),
                Item::Note {
                    text: format!(
                        "{} {}: {}",
                        r.chat_name,
                        if r.ok { "finished" } else { "stopped" },
                        one_line(&r.summary, 160)
                    ),
                },
            ),
            TranscriptItem::Subagents(group) => {
                let names: Vec<String> = group
                    .task_ids
                    .iter()
                    .filter_map(|id| transcript.task(id))
                    .map(|t| one_line(&t.description, 60))
                    .collect();
                let n = group.task_ids.len();
                push(
                    format!("x:{ix}"),
                    Item::Note {
                        text: format!(
                            "{n} subagent{}{}",
                            if n == 1 { "" } else { "s" },
                            if names.is_empty() {
                                String::new()
                            } else {
                                format!(": {}", names.join(" · "))
                            }
                        ),
                    },
                );
            }
            TranscriptItem::AccountChange(_) | TranscriptItem::AccountNotice(_) => push(
                format!("x:{ix}"),
                Item::Note { text: "The chat's account changed (limits).".into() },
            ),
            TranscriptItem::ComputerStopped(stop) => push(
                format!("x:{ix}"),
                Item::Note {
                    text: if stop.allowed {
                        format!("Computer use stopped: {}. Allowed again since.", stop.reason)
                    } else {
                        format!("Computer use stopped: {}.", stop.reason)
                    },
                },
            ),
            TranscriptItem::Harness(notice) => {
                push(format!("x:{ix}"), Item::Note { text: notice.text() })
            }
            TranscriptItem::Landing(check) => {
                let failed: Vec<String> = check
                    .checks
                    .iter()
                    .filter(|c| !c.ok)
                    .map(|c| format!("{}: {}", c.kind.label(), one_line(&c.detail, 80)))
                    .collect();
                let text = if failed.is_empty() {
                    format!("Checked: {} passed.", check.checks.len())
                } else {
                    format!("Check failed. {}", failed.join(" · "))
                };
                push(format!("x:{ix}"), Item::Note { text });
            }
            TranscriptItem::Widget(card) => {
                let (base_ms, running) = match &card.widget {
                    bhippi_protocol::widgets::Widget::Timer(t) => {
                        (t.watch.elapsed_ms(card.at_ms), t.watch.running())
                    }
                    _ => (0, false),
                };
                push(
                    format!("w:{}", card.id),
                    Item::Widget {
                        id: card.id.clone(),
                        revision: card.revision,
                        widget: card.widget.clone(),
                        base_ms,
                        at_ms: card.at_ms,
                        running,
                    },
                );
            }
            TranscriptItem::Tool(_) | TranscriptItem::Thinking(_) => {}
        }
        ix += 1;
    }
    out
}

fn step(tool: &ToolCall) -> Step {
    let label = step_label(tool);
    Step {
        id: tool.tool_call_id.clone(),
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
        out: !tool.output.trim().is_empty(),
    }
}

/// A list's line for a step that just started ("Running the tests").
pub fn working_line(id: &str, kind: ToolKind, title: &str, input: Option<&str>) -> String {
    let call = ToolCall {
        tool_call_id: id.into(),
        kind,
        title: title.into(),
        input: input.map(str::to_string),
        output: String::new(),
        state: ToolState::Running,
    };
    one_line(&bhippi_ui::steps::running_text(&call), 100)
}

/// "#rrggbb", or "#rrggbbaa" when it is not solid, from parts of 0 to 1.
pub fn hex(r: f32, g: f32, b: f32, a: f32) -> String {
    let byte = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    let solid = format!("#{:02x}{:02x}{:02x}", byte(r), byte(g), byte(b));
    if a >= 0.999 { solid } else { format!("{solid}{:02x}", byte(a)) }
}

/// The desktop's colours as the web app's variables.
pub fn theme_vars(t: &bhippi_ui::theme::Theme) -> serde_json::Value {
    let mut vars = serde_json::Map::new();
    vars.insert("dark".into(), t.is_dark().into());
    for (name, c) in [
        ("bg", t.bg),
        ("side", t.bg_sidebar),
        ("surface", t.bg_raised),
        ("hover", t.bg_hover),
        ("active", t.bg_active),
        ("edge", t.border),
        ("edge-2", t.window_border),
        ("text", t.text),
        ("muted", t.text_muted),
        ("faint", t.text_faint),
        ("accent", t.accent),
        ("green", t.accent_green),
        ("amber", t.progress),
        ("warn", t.warn),
        ("red", t.danger),
        ("red-soft", t.danger_soft),
        ("popover", t.popover),
        ("bubble", t.user_bubble),
        ("code", t.code_bg),
        ("code-edge", t.code_border),
        ("link", t.link),
        ("add", t.diff_add),
        ("del", t.diff_del),
    ] {
        vars.insert(name.into(), hex(c.r, c.g, c.b, c.a).into());
    }
    vars.into()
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

/// A chat row; `line` is [`row_line`]'s.
pub fn chat_row(chat: &Chat, agent_name: &str, depth: usize, line: Option<String>) -> ChatRow {
    ChatRow {
        id: chat.id.clone(),
        name: chat_name(chat),
        agent: agent_name.to_string(),
        model: chat.model.clone(),
        status: status_name(chat.status),
        depth,
        branch: chat.branch.clone(),
        line,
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

/// The side of a photo avatar on the phone, in pixels.
const AVATAR_SIDE: u32 = 120;

/// A project's avatar, by a short name that changes when the picture does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AvatarRef {
    Pixel(u8),
    Builtin(u8),
    File(PathBuf, u64),
}

impl AvatarRef {
    pub fn of(saved: Option<&str>, project_path: &str) -> Self {
        use std::hash::{DefaultHasher, Hash, Hasher};

        use bhippi_ui::avatars::Avatar;
        match Avatar::resolve(saved, project_path) {
            Avatar::Pixel(n) => Self::Pixel(n),
            Avatar::Builtin(n) => Self::Builtin(n),
            Avatar::File(path) => {
                let mut hash = DefaultHasher::new();
                path.hash(&mut hash);
                if let Ok(meta) = std::fs::metadata(&path) {
                    (meta.len(), meta.modified().ok()).hash(&mut hash);
                }
                Self::File(path, hash.finish())
            }
        }
    }

    pub fn name(&self) -> String {
        match self {
            Self::Pixel(n) => format!("p{n}"),
            Self::Builtin(n) => format!("b{n}"),
            Self::File(_, hash) => format!("f{hash:016x}"),
        }
    }

    /// The picture as a `data:` URL (a photo made small).
    pub fn url(&self) -> Option<String> {
        use bhippi_ui::avatars::{builtin_svg, pixel_svg};
        let b64 = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
        let svg = |svg: &[u8]| format!("data:image/svg+xml;base64,{}", b64(svg));
        match self {
            Self::Pixel(n) => pixel_svg(*n).map(svg),
            Self::Builtin(n) => builtin_svg(*n).map(svg),
            Self::File(path, _) => {
                let photo = image::open(path).ok()?.thumbnail(AVATAR_SIDE, AVATAR_SIDE);
                let mut png = std::io::Cursor::new(Vec::new());
                photo.write_to(&mut png, image::ImageFormat::Png).ok()?;
                Some(format!("data:image/png;base64,{}", b64(png.get_ref())))
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use bhippi_protocol::{ChatOrigin, PermissionMode, WorkspaceMode};

    use super::*;

    pub fn chat(id: &str, parent: Option<&str>, origin: ChatOrigin, updated: i64) -> Chat {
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
        let transcript = Transcript::from_events(&events);
        let rows = items(&transcript, 0, &HashSet::new());
        assert!(matches!(&rows[0].1, Item::User { text, .. } if text == "fix it"));
        assert!(matches!(&rows[1].1, Item::Steps { steps: None, count: 2, .. }), "folded");
        let rows = items(&transcript, 0, &HashSet::from(["s:t1".to_string()]));
        let Item::Steps { summary, steps: Some(steps), running, .. } = &rows[1].1 else {
            panic!("a step group: {rows:?}");
        };
        assert!(*running);
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].state, "ok");
        assert_eq!(steps[1].state, "running");
        assert!(
            summary.to_lowercase().contains("main.rs") || summary.contains("Read"),
            "{summary}"
        );
        let Item::Assistant { text, .. } = &rows[2].1 else { panic!() };
        assert!(
            text.contains("> Done.") && text.contains("All fixed."),
            "the spoken line is a caption: {text}"
        );
        // The row line while running.
        assert!(row_line(&c, &events).is_some());
    }

    #[test]
    fn avatars_become_data_urls() {
        let avatar = AvatarRef::of(Some("builtin:3"), "D:/x");
        assert_eq!(avatar.name(), "b3");
        assert!(avatar.url().unwrap().starts_with("data:image/svg+xml;base64,"));
        assert!(AvatarRef::of(None, "D:/y").url().is_some());
    }

    #[test]
    fn the_phone_wears_the_desktops_colours() {
        let vars = theme_vars(&bhippi_ui::theme::Theme::dark());
        assert_eq!(vars["bg"], "#1f1f1f");
        assert_eq!(vars["accent"], "#3b82f6");
        assert_eq!(vars["dark"], true);
        assert_eq!(theme_vars(&bhippi_ui::theme::Theme::light())["dark"], false);
    }
}
