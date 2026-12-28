//! Folds the [`AgentEvent`] stream into the items a chat view renders.
//!
//! Pure data: no GPUI. Any event order is accepted without panicking, and the
//! fold is deterministic, so replaying stored history always gives the same
//! transcript. Deltas are not persisted, which is why a `MessageDone` with no
//! prior deltas creates its message.

use std::collections::HashMap;

use bhippi_protocol::{
    AgentEvent, ApprovalDecision, ChatStatus, ExhaustedReason, HandoffDirection, PlanDecision,
    PlanItem, PlanItemStatus, Question, QuestionAnswer, TaskKind, TaskStatus, ToolKind,
};

/// One renderable row of the transcript.
#[derive(Debug, Clone, PartialEq)]
pub enum TranscriptItem {
    User(UserMessage),
    Assistant(AssistantMessage),
    Thinking(ThinkingBlock),
    Tool(ToolCall),
    Approval(Approval),
    /// Questions the agent asked the user (options, "Other", Submit).
    Question(QuestionCard),
    /// The agent's finished plan, waiting for a go-ahead (Claude Code's
    /// `ExitPlanMode`), or folded to what the user chose.
    PlanReview(PlanReview),
    /// A snapshot of the agent's plan; updated in place within one turn.
    Plan(Vec<PlanItem>),
    Error(ErrorNotice),
    AccountNotice(AccountNotice),
    /// The core moved the chat to another account, or is waiting for one.
    AccountChange(AccountChange),
    /// A link to the chat this one handed work to, or continues from.
    Handoff(HandoffLink),
    /// "Venus finished: …": the chat this one handed work to finished its first turn.
    HandoffReport(HandoffReport),
    /// The subagents a turn started ("2 subagents working"), by task id;
    /// their state is in [`Transcript::task`].
    Subagents(SubagentGroup),
    /// "Venus is also editing src/app.rs": another chat in the same folder
    /// edited a file this chat edited in its current turn.
    PeerEditing(PeerEditing),
    /// "Stopped: you moved the mouse": the user took the PC back from this
    /// chat's computer use (with Allow again).
    ComputerStopped(ComputerStop),
    /// Something the harness did by itself (a retry, a fallback, a silent
    /// turn, a loop, a sign-in or a crash; docs/harness-plan.md H1).
    Harness(bhippi_protocol::HarnessNotice),
    /// What Bhippi checked of a turn's claims by code (harness plan H2): a
    /// small pass/fail pill that opens into one row per check.
    Landing(Landing),
    /// A live widget (docs/chat-widgets-plan.md): a timer, table or
    /// checklist, placed where it was made and updated in place.
    Widget(WidgetCard),
}

/// A live widget's newest state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WidgetCard {
    pub id: String,
    pub revision: i64,
    pub widget: bhippi_protocol::widgets::Widget,
    /// Host time of this state (ms since the Unix epoch).
    pub at_ms: u64,
}

/// A turn's landing check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Landing {
    pub ok: bool,
    pub checks: Vec<bhippi_protocol::LandingItem>,
}

/// One "Stopped: …" notice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComputerStop {
    /// Why, e.g. "you moved the mouse".
    pub reason: String,
    /// The user has allowed computer use again since: the notice says so
    /// and has no button.
    pub allowed: bool,
}

/// Another chat in the same folder edits the same file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerEditing {
    pub chat_id: String,
    pub chat_name: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentGroup {
    pub task_ids: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskState {
    Running,
    Completed,
    Failed,
    Stopped,
    /// Its session ended before it reported back: how it ended is not known.
    Unknown,
}

impl TaskState {
    /// The short word for how a finished task ended ("Done", "Failed",
    /// "Stopped", "Unknown"); "Running" while it runs.
    pub fn label(self) -> &'static str {
        match self {
            Self::Running => "Running",
            Self::Completed => "Done",
            Self::Failed => "Failed",
            Self::Stopped => "Stopped",
            Self::Unknown => "Unknown",
        }
    }
}

/// A subagent or background command, with everything it did.
#[derive(Debug, Clone, PartialEq)]
pub struct TaskInfo {
    pub task_id: String,
    pub kind: TaskKind,
    pub description: String,
    pub subagent_type: Option<String>,
    pub model: Option<String>,
    /// Unix milliseconds.
    pub started_at_ms: Option<i64>,
    pub stoppable: bool,
    pub state: TaskState,
    pub duration_ms: Option<u64>,
    pub summary: Option<String>,
    /// The subagent's own transcript (its messages and tool calls).
    pub steps: Box<Transcript>,
    /// Its events in order, with a `Status` at its start and end, so a view
    /// can load them like a chat's.
    pub events: Vec<AgentEvent>,
    /// When each of its tool calls started and ended (Unix ms), by id.
    pub step_times: HashMap<String, (i64, Option<i64>)>,
}

impl TaskInfo {
    /// How long it ran, or has been running at `now_ms`.
    pub fn elapsed_ms(&self, now_ms: i64) -> Option<u64> {
        self.duration_ms.or_else(|| {
            self.started_at_ms
                .filter(|_| self.state == TaskState::Running)
                .map(|start| (now_ms - start).max(0) as u64)
        })
    }

    /// Files it edited and the lines it added and removed (when known).
    pub fn changes(&self) -> (usize, usize, usize) {
        let summary =
            crate::activity::summarize(self.steps.items().iter().filter_map(|item| match item {
                TranscriptItem::Tool(tool) => Some(tool),
                _ => None,
            }));
        let added = summary.edits.iter().filter_map(|e| e.counts).map(|c| c.0).sum();
        let removed = summary.edits.iter().filter_map(|e| e.counts).map(|c| c.1).sum();
        (summary.edits.len(), added, removed)
    }

    /// How long one of its tool calls took (or has been running at `now_ms`).
    pub fn step_ms(&self, tool_call_id: &str, now_ms: i64) -> Option<u64> {
        let (start, end) = self.step_times.get(tool_call_id)?;
        Some((end.unwrap_or(now_ms) - start).max(0) as u64)
    }
}

/// The report a handoff's source chat gets back, or a sub-chat's result
/// card in its parent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandoffReport {
    /// Empty for a sub-chat's report.
    pub handoff_id: String,
    pub chat_id: String,
    pub chat_name: String,
    /// The first lines of its reply.
    pub summary: String,
    pub ok: bool,
    /// From a sub-chat of this chat, not a handoff.
    pub subchat: bool,
}

/// "Handed off to Venus" / "Continued from Mercury".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandoffLink {
    pub handoff_id: String,
    pub direction: HandoffDirection,
    pub chat_id: String,
    pub chat_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuestionState {
    Pending,
    /// Answered (`None`: skipped), from this UI or the stored log.
    Answered(Option<Vec<QuestionAnswer>>),
    /// Later events show the agent moved on; the answer is not known here.
    Resolved,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanReviewState {
    Pending,
    /// The user chose, from this UI or the stored log.
    Decided(PlanDecision),
    /// Later events show the agent moved on; the choice is not known here.
    Resolved,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanReview {
    pub approval_id: String,
    pub tool_call_id: Option<String>,
    /// The plan, in markdown.
    pub plan: String,
    pub state: PlanReviewState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestionCard {
    pub question_id: String,
    pub tool_call_id: Option<String>,
    pub questions: Vec<Question>,
    pub state: QuestionState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserMessage {
    pub message_id: String,
    pub text: String,
    /// Attached files (absolute paths), shown as chips under the text.
    pub files: Vec<String>,
    /// The message is a handoff brief from this chat (shown as a brief card,
    /// not a bubble): the first message after a "Continued from" link.
    pub brief_from: Option<String>,
    /// Sent while a turn ran: it went into that turn (the agent reads it
    /// at its next step) rather than starting a turn of its own.
    pub mid_turn: bool,
    /// The agent said it took this mid-turn message in (`MessageRead`).
    pub read: bool,
}

/// The agent's own one-line summary of a finished turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnNote {
    pub detail: String,
    /// What the user has to do, when anything.
    pub needs_action: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssistantMessage {
    pub message_id: String,
    pub text: String,
    /// `MessageDone` arrived; the text is final.
    pub done: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThinkingBlock {
    pub message_id: String,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolState {
    Running,
    Ok,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCall {
    pub tool_call_id: String,
    pub kind: ToolKind,
    /// Empty when the call was only seen through an update or end event.
    pub title: String,
    pub input: Option<String>,
    pub output: String,
    pub state: ToolState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalState {
    Pending,
    /// The user answered from this UI.
    Decided(ApprovalDecision),
    /// Later events show the agent moved on; the answer is not known here.
    Resolved,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Approval {
    pub approval_id: String,
    pub tool_call_id: Option<String>,
    pub kind: ToolKind,
    pub title: String,
    pub detail: Option<String>,
    pub state: ApprovalState,
    /// The project allow rule that answered it (Settings › Permissions).
    pub rule: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorNotice {
    pub message: String,
    pub fatal: bool,
}

/// What happened to the chat's account, written by the core.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountChange {
    Switched {
        from: String,
        to: String,
        reason: ExhaustedReason,
        resets_at: Option<i64>,
    },
    /// Every account is used up; with a reset time the chat resumes by itself then.
    NoneAvailable {
        resets_at: Option<i64>,
    },
    Resumed {
        account: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccountNotice {
    pub reason: ExhaustedReason,
    /// Unix seconds.
    pub resets_at: Option<i64>,
}

/// Latest known usage. Each field keeps its last reported value, since
/// adapters only report what their CLI reports.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Usage {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub cache_tokens: Option<u64>,
    pub cost_usd: Option<f64>,
    pub context_used: Option<u64>,
    pub context_limit: Option<u64>,
}

impl Usage {
    /// Input plus output tokens, when either is known.
    pub fn total_tokens(&self) -> Option<u64> {
        match (self.input_tokens, self.output_tokens) {
            (None, None) => None,
            (input, output) => Some(input.unwrap_or(0).saturating_add(output.unwrap_or(0))),
        }
    }

    /// Fraction of the context window in use, in `0.0..=1.0`.
    pub fn context_fraction(&self) -> Option<f64> {
        let used = self.context_used?;
        let limit = self.context_limit.filter(|limit| *limit > 0)?;
        Some((used as f64 / limit as f64).clamp(0.0, 1.0))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Key {
    User(String),
    Assistant(String),
    Thinking(String),
    Tool(String),
    Approval(String),
    Question(String),
    PlanReview(String),
    /// A subagent group, by its first task's id.
    Subagents(String),
    Widget(String),
}

/// The folded state of one chat.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Transcript {
    items: Vec<TranscriptItem>,
    status: ChatStatus,
    usage: Option<Usage>,
    /// The agent's own id of the session the latest events came from.
    native_session: Option<String>,
    plan: Vec<PlanItem>,
    index: HashMap<Key, usize>,
    last_user_ix: Option<usize>,
    // Earlier turns cannot be interrupted by a later turn's Send now.
    delivery_start: usize,
    plan_ix: Option<usize>,
    /// A "Continued from" link was just added: the next user message is its brief.
    brief_from_next: Option<String>,
    tasks: Vec<TaskInfo>,
    /// What the agent says it is doing right now (live; cleared at turn end).
    activity: Option<String>,
    /// Thinking tokens so far in the current step (live).
    thinking_tokens: Option<u64>,
    /// The agent's summary of each finished turn, by the turn's message id.
    turn_notes: HashMap<String, TurnNote>,
    task_index: HashMap<String, usize>,
    /// Each subagent's group, by the group's first task id.
    task_group: HashMap<String, String>,
    /// The task-list row (its `content`) that was in progress when each
    /// subagent started, by task id: the card says "1 subagent working"
    /// under that row.
    task_plan_row: HashMap<String, String>,
    /// Files each tool call created, changed or deleted (`FileChanged`
    /// follows its tool's end), by tool call id; the file cards read them.
    file_changes: HashMap<String, Vec<(String, bhippi_protocol::FileChange)>>,
    /// The tool call that ended last, which a `FileChanged` belongs to.
    last_tool_end: Option<String>,
}

impl Transcript {
    pub fn from_events<'a>(events: impl IntoIterator<Item = &'a AgentEvent>) -> Self {
        let mut transcript = Self::default();
        for event in events {
            transcript.apply(event);
        }
        transcript
    }

    pub fn items(&self) -> &[TranscriptItem] {
        &self.items
    }

    /// The files tool call `tool_call_id` reported changing, in order.
    pub fn file_changes(&self, tool_call_id: &str) -> &[(String, bhippi_protocol::FileChange)] {
        self.file_changes.get(tool_call_id).map_or(&[], Vec::as_slice)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub(crate) fn in_current_turn(&self, ix: usize) -> bool {
        ix >= self.delivery_start
    }

    pub fn status(&self) -> ChatStatus {
        self.status
    }

    pub fn usage(&self) -> Option<&Usage> {
        self.usage.as_ref()
    }

    /// The most recent plan, empty when the agent has not reported one.
    /// What the agent says it is doing right now ("Pinging localhost 8
    /// times"), while a turn runs.
    pub fn activity(&self) -> Option<&str> {
        self.activity.as_deref()
    }

    /// Thinking tokens so far in the current step, while it thinks.
    pub fn thinking_tokens(&self) -> Option<u64> {
        self.thinking_tokens
    }

    /// The agent's summary of the turn started by `message_id`.
    pub fn turn_note(&self, message_id: &str) -> Option<&TurnNote> {
        self.turn_notes.get(message_id)
    }

    pub fn plan(&self) -> &[PlanItem] {
        &self.plan
    }

    /// Subagents and background commands, in start order.
    pub fn tasks(&self) -> &[TaskInfo] {
        &self.tasks
    }

    pub fn task(&self, task_id: &str) -> Option<&TaskInfo> {
        self.task_index.get(task_id).and_then(|&ix| self.tasks.get(ix))
    }

    /// The task, created as a running subagent when its start was not seen.
    fn task_or_placeholder(&mut self, task_id: &str) -> usize {
        if let Some(&ix) = self.task_index.get(task_id) {
            return ix;
        }
        self.add_task(TaskInfo {
            task_id: task_id.to_string(),
            kind: TaskKind::Agent,
            description: "Subagent".into(),
            subagent_type: None,
            model: None,
            started_at_ms: None,
            stoppable: false,
            state: TaskState::Running,
            duration_ms: None,
            summary: None,
            steps: Box::default(),
            events: vec![AgentEvent::Status { status: ChatStatus::Running }],
            step_times: HashMap::new(),
        })
    }

    fn add_task(&mut self, mut task: TaskInfo) -> usize {
        task.steps.apply(&AgentEvent::Status { status: ChatStatus::Running });
        let ix = self.tasks.len();
        self.task_index.insert(task.task_id.clone(), ix);
        let id = task.task_id.clone();
        let agent = task.kind == TaskKind::Agent;
        self.tasks.push(task);
        if agent
            && self.plan_in_this_turn()
            && let Some(row) = self.plan.iter().find(|i| i.status == PlanItemStatus::InProgress)
        {
            self.task_plan_row.insert(id.clone(), row.content.clone());
        }
        if agent {
            // Subagents of one turn share a group.
            let open = self.items.iter().enumerate().rev().find_map(|(ix, item)| match item {
                TranscriptItem::Subagents(group) => Some((ix, group.task_ids[0].clone())),
                _ => None,
            });
            match open.filter(|(ix, _)| self.last_user_ix.is_none_or(|user| *ix > user)) {
                Some((group_ix, first)) => {
                    if let Some(TranscriptItem::Subagents(group)) = self.items.get_mut(group_ix) {
                        group.task_ids.push(id.clone());
                    }
                    self.task_group.insert(id, first);
                }
                None => {
                    self.push(
                        Some(Key::Subagents(id.clone())),
                        TranscriptItem::Subagents(SubagentGroup { task_ids: vec![id.clone()] }),
                    );
                    self.task_group.insert(id.clone(), id);
                }
            }
        }
        ix
    }

    /// The item index of a task's subagent group.
    fn group_ix(&self, task_id: &str) -> Option<usize> {
        self.task_group.get(task_id).and_then(|first| self.find(&Key::Subagents(first.clone())))
    }

    fn task_event(&mut self, event: &AgentEvent) -> Option<usize> {
        match event {
            AgentEvent::TaskStarted {
                task_id,
                kind,
                description,
                subagent_type,
                model,
                started_at_ms,
                stoppable,
            } => {
                if let Some(&ix) = self.task_index.get(task_id) {
                    let task = &mut self.tasks[ix];
                    task.kind = *kind;
                    if !description.is_empty() {
                        task.description.clone_from(description);
                    }
                    merge(&mut task.subagent_type, subagent_type.clone());
                    merge(&mut task.model, model.clone());
                    merge(&mut task.started_at_ms, *started_at_ms);
                    task.stoppable = *stoppable && task.state == TaskState::Running;
                } else {
                    self.add_task(TaskInfo {
                        task_id: task_id.clone(),
                        kind: *kind,
                        description: description.clone(),
                        subagent_type: subagent_type.clone(),
                        model: model.clone(),
                        started_at_ms: *started_at_ms,
                        stoppable: *stoppable,
                        state: TaskState::Running,
                        duration_ms: None,
                        summary: None,
                        steps: Box::default(),
                        events: vec![AgentEvent::Status { status: ChatStatus::Running }],
                        step_times: HashMap::new(),
                    });
                }
                self.group_ix(task_id)
            }
            AgentEvent::TaskEvent { task_id, event, at_ms } => {
                let ix = self.task_or_placeholder(task_id);
                let task = &mut self.tasks[ix];
                if let Some(at) = at_ms {
                    match event.as_ref() {
                        AgentEvent::ToolStart { tool_call_id, .. } => {
                            task.step_times.entry(tool_call_id.clone()).or_insert((*at, None));
                        }
                        AgentEvent::ToolEnd { tool_call_id, .. } => {
                            let entry =
                                task.step_times.entry(tool_call_id.clone()).or_insert((*at, None));
                            entry.1 = Some(*at);
                        }
                        _ => {}
                    }
                }
                task.events.push(event.as_ref().clone());
                task.steps.apply(event);
                self.group_ix(task_id)
            }
            AgentEvent::TaskEnded { task_id, status, duration_ms, summary } => {
                let ix = self.task_or_placeholder(task_id);
                let task = &mut self.tasks[ix];
                task.state = match status {
                    TaskStatus::Completed => TaskState::Completed,
                    TaskStatus::Failed => TaskState::Failed,
                    TaskStatus::Stopped => TaskState::Stopped,
                    TaskStatus::Unknown => TaskState::Unknown,
                };
                task.stoppable = false;
                merge(&mut task.duration_ms, *duration_ms);
                // How long a lost task ran is not known (only when Bhippi
                // stopped hearing of it): no made-up time.
                if task.duration_ms.is_none()
                    && *status != TaskStatus::Unknown
                    && let Some(start) = task.started_at_ms
                {
                    task.duration_ms = Some((bhippi_protocol::now_ms() - start).max(0) as u64);
                }
                merge(&mut task.summary, summary.clone());
                let end = AgentEvent::Status { status: ChatStatus::Idle };
                task.steps.apply(&end);
                task.events.push(end);
                self.group_ix(task_id)
            }
            _ => None,
        }
    }

    /// The most recent approval still waiting for the user.
    pub fn pending_approval(&self) -> Option<&Approval> {
        self.items.iter().rev().find_map(|item| match item {
            TranscriptItem::Approval(approval) if approval.state == ApprovalState::Pending => {
                Some(approval)
            }
            _ => None,
        })
    }

    /// The most recent question still waiting for the user.
    pub fn pending_question(&self) -> Option<&QuestionCard> {
        self.items.iter().rev().find_map(|item| match item {
            TranscriptItem::Question(card) if card.state == QuestionState::Pending => Some(card),
            _ => None,
        })
    }

    /// The most recent plan still waiting for a go-ahead.
    pub fn pending_plan_review(&self) -> Option<&PlanReview> {
        self.items.iter().rev().find_map(|item| match item {
            TranscriptItem::PlanReview(review) if review.state == PlanReviewState::Pending => {
                Some(review)
            }
            _ => None,
        })
    }

    /// Records the user's choice on a pending plan. Returns the changed
    /// item's index, or `None` when the id is unknown or already decided.
    pub fn decide_plan(&mut self, approval_id: &str, decision: PlanDecision) -> Option<usize> {
        let ix = self.find(&Key::PlanReview(approval_id.to_string()))?;
        match self.items.get_mut(ix) {
            Some(TranscriptItem::PlanReview(review))
                if review.state == PlanReviewState::Pending =>
            {
                review.state = PlanReviewState::Decided(decision);
                Some(ix)
            }
            _ => None,
        }
    }

    /// What the agent says it is doing on the current turn's task list
    /// ("Running the tests": the in-progress task's `activeForm`), when
    /// the list is this turn's and the task has one.
    pub fn active_task(&self) -> Option<&str> {
        let plan_ix = self.plan_ix?;
        let later_turn = self.items[plan_ix..]
            .iter()
            .any(|item| matches!(item, TranscriptItem::User(m) if !m.mid_turn));
        if later_turn {
            return None;
        }
        self.plan
            .iter()
            .find(|item| item.status == PlanItemStatus::InProgress)
            .and_then(|item| item.active_form.as_deref())
            .map(str::trim)
            .filter(|text| !text.is_empty())
    }

    /// Records the user's answer to a pending question (`None`: skipped).
    /// Returns the changed item's index, or `None` when the id is unknown
    /// or already answered.
    pub fn answer_question(
        &mut self,
        question_id: &str,
        answers: Option<Vec<QuestionAnswer>>,
    ) -> Option<usize> {
        let ix = self.find(&Key::Question(question_id.to_string()))?;
        match self.items.get_mut(ix) {
            Some(TranscriptItem::Question(card)) if card.state == QuestionState::Pending => {
                card.state = QuestionState::Answered(answers);
                Some(ix)
            }
            _ => None,
        }
    }

    /// Records the user's answer to a pending approval. Returns the index of
    /// the changed item, or `None` when the id is unknown or already resolved.
    pub fn resolve_approval(
        &mut self,
        approval_id: &str,
        decision: ApprovalDecision,
    ) -> Option<usize> {
        let ix = self.find(&Key::Approval(approval_id.to_string()))?;
        match self.items.get_mut(ix) {
            Some(TranscriptItem::Approval(approval))
                if approval.state == ApprovalState::Pending =>
            {
                approval.state = ApprovalState::Decided(decision);
                Some(ix)
            }
            _ => None,
        }
    }

    /// Folds one event in. Returns the lowest item index that changed or was
    /// inserted (items after it may have changed too), or `None` when no item
    /// changed (status and usage updates, for instance).
    pub fn apply(&mut self, event: &AgentEvent) -> Option<usize> {
        match event {
            AgentEvent::UserMessage { message_id, text, files } => {
                self.user_message(message_id, text, files)
            }
            AgentEvent::SessionReady { native_session_id } => {
                // A new session (another account or provider took the chat
                // over, or the old one could not be resumed) starts with an
                // empty context window of its own size: the last session's
                // reading is not this one's. Tokens and cost stay the chat's.
                if let Some(id) = native_session_id {
                    let fresh = self.native_session.as_ref().is_some_and(|old| old != id);
                    if fresh && let Some(usage) = &mut self.usage {
                        usage.context_used = None;
                        usage.context_limit = None;
                    }
                    self.native_session = Some(id.clone());
                }
                None
            }
            AgentEvent::FileChanged { path, change } => {
                // Its tool call's row draws the file card: that row changed.
                let tool = self.last_tool_end.clone()?;
                let changes = self.file_changes.entry(tool.clone()).or_default();
                if !changes.iter().any(|(p, c)| p == path && c == change) {
                    changes.push((path.clone(), *change));
                }
                self.find(&Key::Tool(tool))
            }
            // Rewinds are applied before folding (`visible_events`); the
            // notices show under their turn (`message_actions`).
            AgentEvent::ConversationRewound { .. }
            | AgentEvent::TurnInterrupted
            | AgentEvent::ConversationCleared { .. }
            | AgentEvent::CommandsAvailable { .. } => None,
            // The window was compacted: the last reading is far too high
            // now. The next reply brings the new one.
            AgentEvent::Compacted { .. } => {
                if let Some(usage) = &mut self.usage {
                    usage.context_used = None;
                }
                None
            }
            AgentEvent::MessageDelta { message_id, text } => self.message_delta(message_id, text),
            AgentEvent::MessageDone { message_id, text } => self.message_done(message_id, text),
            AgentEvent::ThinkingDelta { message_id, text } => self.thinking_delta(message_id, text),
            AgentEvent::ToolStart { tool_call_id, kind, title, input } => {
                self.tool_start(tool_call_id, *kind, title, input.as_deref())
            }
            AgentEvent::ToolUpdate { tool_call_id, output } => {
                // `output` is the whole output so far, not an increment.
                let existed = self.find(&Key::Tool(tool_call_id.clone())).is_some();
                let ix = self.tool_or_placeholder(tool_call_id);
                let mut changed = !existed;
                if let Some(TranscriptItem::Tool(tool)) = self.items.get_mut(ix)
                    && tool.output != *output
                {
                    tool.output.clone_from(output);
                    changed = true;
                }
                min_ix(changed.then_some(ix), self.resolve_approvals_for_tool(tool_call_id))
            }
            AgentEvent::ToolEnd { tool_call_id, ok, output } => {
                self.last_tool_end = Some(tool_call_id.clone());
                let ix = self.tool_or_placeholder(tool_call_id);
                if let Some(TranscriptItem::Tool(tool)) = self.items.get_mut(ix) {
                    tool.state = if *ok { ToolState::Ok } else { ToolState::Failed };
                    if let Some(output) = output.as_ref().filter(|output| !output.is_empty()) {
                        tool.output.clone_from(output);
                    }
                }
                min_ix(Some(ix), self.resolve_approvals_for_tool(tool_call_id))
            }
            AgentEvent::ApprovalRequest { approval_id, tool_call_id, kind, title, detail } => {
                let key = Key::Approval(approval_id.clone());
                if let Some(ix) = self.find(&key) {
                    if let Some(TranscriptItem::Approval(approval)) = self.items.get_mut(ix) {
                        approval.tool_call_id.clone_from(tool_call_id);
                        approval.kind = *kind;
                        approval.title.clone_from(title);
                        approval.detail.clone_from(detail);
                    }
                    Some(ix)
                } else {
                    Some(self.push(
                        Some(key),
                        TranscriptItem::Approval(Approval {
                            approval_id: approval_id.clone(),
                            tool_call_id: tool_call_id.clone(),
                            kind: *kind,
                            title: title.clone(),
                            detail: detail.clone(),
                            state: ApprovalState::Pending,
                            rule: None,
                        }),
                    ))
                }
            }
            AgentEvent::Question { question_id, tool_call_id, questions } => {
                let key = Key::Question(question_id.clone());
                if let Some(ix) = self.find(&key) {
                    if let Some(TranscriptItem::Question(card)) = self.items.get_mut(ix) {
                        card.tool_call_id.clone_from(tool_call_id);
                        card.questions.clone_from(questions);
                    }
                    Some(ix)
                } else {
                    Some(self.push(
                        Some(key),
                        TranscriptItem::Question(QuestionCard {
                            question_id: question_id.clone(),
                            tool_call_id: tool_call_id.clone(),
                            questions: questions.clone(),
                            state: QuestionState::Pending,
                        }),
                    ))
                }
            }
            AgentEvent::PlanApproval { approval_id, tool_call_id, plan } => {
                let key = Key::PlanReview(approval_id.clone());
                if let Some(ix) = self.find(&key) {
                    if let Some(TranscriptItem::PlanReview(review)) = self.items.get_mut(ix) {
                        review.tool_call_id.clone_from(tool_call_id);
                        review.plan.clone_from(plan);
                    }
                    Some(ix)
                } else {
                    Some(self.push(
                        Some(key),
                        TranscriptItem::PlanReview(PlanReview {
                            approval_id: approval_id.clone(),
                            tool_call_id: tool_call_id.clone(),
                            plan: plan.clone(),
                            state: PlanReviewState::Pending,
                        }),
                    ))
                }
            }
            AgentEvent::PlanDecided { approval_id, decision } => {
                let ix = self.find(&Key::PlanReview(approval_id.clone()))?;
                if let Some(TranscriptItem::PlanReview(review)) = self.items.get_mut(ix) {
                    review.state = PlanReviewState::Decided(decision.clone());
                }
                Some(ix)
            }
            AgentEvent::QuestionAnswered { question_id, answers } => {
                let ix = self.find(&Key::Question(question_id.clone()))?;
                if let Some(TranscriptItem::Question(card)) = self.items.get_mut(ix) {
                    card.state = QuestionState::Answered(answers.clone());
                }
                Some(ix)
            }
            AgentEvent::ApprovalAutoAllowed { approval_id, rule } => {
                let ix = self.find(&Key::Approval(approval_id.clone()))?;
                if let Some(TranscriptItem::Approval(approval)) = self.items.get_mut(ix) {
                    approval.state = ApprovalState::Decided(ApprovalDecision::AllowOnce);
                    approval.rule = Some(rule.clone());
                }
                Some(ix)
            }
            AgentEvent::PlanUpdate { items } => self.plan_update(items),
            AgentEvent::Usage {
                input_tokens,
                output_tokens,
                cache_tokens,
                cost_usd,
                context_used,
                context_limit,
            } => {
                let usage = self.usage.get_or_insert_with(Usage::default);
                merge(&mut usage.input_tokens, *input_tokens);
                merge(&mut usage.output_tokens, *output_tokens);
                merge(&mut usage.cache_tokens, *cache_tokens);
                merge(&mut usage.cost_usd, *cost_usd);
                merge(&mut usage.context_used, *context_used);
                merge(&mut usage.context_limit, *context_limit);
                None
            }
            AgentEvent::Activity { text } => {
                self.activity = text.clone();
                None
            }
            AgentEvent::ThinkingProgress { tokens } => {
                self.thinking_tokens = Some(*tokens);
                None
            }
            AgentEvent::TurnSummary { detail, needs_action } => {
                // The turn's first message (not one sent mid-turn).
                let owner = self.items.iter().rev().find_map(|item| match item {
                    TranscriptItem::User(m) if !m.mid_turn => Some(m.message_id.clone()),
                    _ => None,
                });
                let owner = owner?;
                self.turn_notes.insert(
                    owner.clone(),
                    TurnNote { detail: detail.clone(), needs_action: needs_action.clone() },
                );
                self.find(&Key::User(owner))
            }
            AgentEvent::MessageRead { message_id } => {
                let ix = self.find(&Key::User(message_id.clone()))?;
                match self.items.get_mut(ix) {
                    Some(TranscriptItem::User(m)) if !m.read => {
                        m.read = true;
                        Some(ix)
                    }
                    _ => None,
                }
            }
            AgentEvent::Status { status } => {
                self.status = *status;
                if !matches!(status, ChatStatus::Running | ChatStatus::Waiting | ChatStatus::Queued)
                {
                    self.delivery_start = self.items.len();
                    self.activity = None;
                    self.thinking_tokens = None;
                }
                match status {
                    ChatStatus::Waiting | ChatStatus::Queued => None,
                    ChatStatus::Idle
                    | ChatStatus::Running
                    | ChatStatus::Done
                    | ChatStatus::Error => self.resolve_pending_where(|_| true),
                }
            }
            // Shown by the composer's ring, not in the transcript.
            AgentEvent::UsageLimits { .. } => None,
            AgentEvent::AccountExhausted { reason, resets_at } => Some(self.push(
                None,
                TranscriptItem::AccountNotice(AccountNotice {
                    reason: *reason,
                    resets_at: *resets_at,
                }),
            )),
            AgentEvent::AccountSwitched { from, to, reason, resets_at } => Some(self.push(
                None,
                TranscriptItem::AccountChange(AccountChange::Switched {
                    from: from.clone(),
                    to: to.clone(),
                    reason: *reason,
                    resets_at: *resets_at,
                }),
            )),
            AgentEvent::NoAccountAvailable { resets_at } => Some(self.push(
                None,
                TranscriptItem::AccountChange(AccountChange::NoneAvailable {
                    resets_at: *resets_at,
                }),
            )),
            AgentEvent::AccountResumed { account } => Some(self.push(
                None,
                TranscriptItem::AccountChange(AccountChange::Resumed { account: account.clone() }),
            )),
            AgentEvent::Handoff { handoff_id, direction, chat_id, chat_name } => {
                if *direction == HandoffDirection::From {
                    self.brief_from_next = Some(chat_name.clone());
                }
                Some(self.push(
                    None,
                    TranscriptItem::Handoff(HandoffLink {
                        handoff_id: handoff_id.clone(),
                        direction: *direction,
                        chat_id: chat_id.clone(),
                        chat_name: chat_name.clone(),
                    }),
                ))
            }
            AgentEvent::HandoffReport { handoff_id, chat_id, chat_name, summary, ok } => {
                Some(self.push(
                    None,
                    TranscriptItem::HandoffReport(HandoffReport {
                        handoff_id: handoff_id.clone(),
                        chat_id: chat_id.clone(),
                        chat_name: chat_name.clone(),
                        summary: summary.clone(),
                        ok: *ok,
                        subchat: false,
                    }),
                ))
            }
            AgentEvent::SubChatReport { chat_id, chat_name, summary, ok } => Some(self.push(
                None,
                TranscriptItem::HandoffReport(HandoffReport {
                    handoff_id: String::new(),
                    chat_id: chat_id.clone(),
                    chat_name: chat_name.clone(),
                    summary: summary.clone(),
                    ok: *ok,
                    subchat: true,
                }),
            )),
            AgentEvent::Widget { widget_id, revision, widget, at_ms } => {
                let card = WidgetCard {
                    id: widget_id.clone(),
                    revision: *revision,
                    widget: widget.clone(),
                    at_ms: *at_ms,
                };
                let key = Key::Widget(widget_id.clone());
                match self.find(&key) {
                    Some(ix) => match self.items.get_mut(ix) {
                        // An older state arriving late changes nothing.
                        Some(TranscriptItem::Widget(old)) if old.revision > *revision => None,
                        Some(item) => {
                            *item = TranscriptItem::Widget(card);
                            Some(ix)
                        }
                        None => None,
                    },
                    None => Some(self.push(Some(key), TranscriptItem::Widget(card))),
                }
            }
            AgentEvent::LandingCheck { ok, checks } => {
                Some(self.push(
                    None,
                    TranscriptItem::Landing(Landing { ok: *ok, checks: checks.clone() }),
                ))
            }
            AgentEvent::PeerEditing { chat_id, chat_name, path } => Some(self.push(
                None,
                TranscriptItem::PeerEditing(PeerEditing {
                    chat_id: chat_id.clone(),
                    chat_name: chat_name.clone(),
                    path: path.clone(),
                }),
            )),
            AgentEvent::TaskStarted { .. }
            | AgentEvent::TaskEvent { .. }
            | AgentEvent::TaskEnded { .. } => self.task_event(event),
            AgentEvent::Error { message, fatal } => Some(self.push(
                None,
                TranscriptItem::Error(ErrorNotice { message: message.clone(), fatal: *fatal }),
            )),
            AgentEvent::Harness { notice } => {
                Some(self.push(None, TranscriptItem::Harness(notice.clone())))
            }
            AgentEvent::ComputerStopped { reason } => Some(self.push(
                None,
                TranscriptItem::ComputerStopped(ComputerStop {
                    reason: reason.clone(),
                    allowed: false,
                }),
            )),
            // Allowed again: every stop notice so far is settled.
            AgentEvent::ComputerAllowed => {
                let mut first = None;
                for (ix, item) in self.items.iter_mut().enumerate() {
                    if let TranscriptItem::ComputerStopped(stop) = item
                        && !stop.allowed
                    {
                        stop.allowed = true;
                        first.get_or_insert(ix);
                    }
                }
                first
            }
        }
    }

    fn user_message(&mut self, message_id: &str, text: &str, files: &[String]) -> Option<usize> {
        let key = Key::User(message_id.to_string());
        if let Some(ix) = self.find(&key) {
            if let Some(TranscriptItem::User(message)) = self.items.get_mut(ix) {
                message.text = text.to_string();
                message.files = files.to_vec();
            }
            return Some(ix);
        }
        let item = TranscriptItem::User(UserMessage {
            message_id: message_id.to_string(),
            text: text.to_string(),
            files: files.to_vec(),
            brief_from: self.brief_from_next.take(),
            mid_turn: matches!(
                self.status,
                ChatStatus::Running | ChatStatus::Waiting | ChatStatus::Queued
            ),
            read: false,
        });
        let ix = self.push(Some(key), item);
        self.last_user_ix = Some(ix);
        Some(ix)
    }

    fn message_delta(&mut self, message_id: &str, text: &str) -> Option<usize> {
        if text.is_empty() {
            return None;
        }
        let key = Key::Assistant(message_id.to_string());
        if let Some(ix) = self.find(&key) {
            return match self.items.get_mut(ix) {
                // A delta after Done would duplicate text the final message already has.
                Some(TranscriptItem::Assistant(message)) if !message.done => {
                    message.text.push_str(text);
                    Some(ix)
                }
                _ => None,
            };
        }
        let item = TranscriptItem::Assistant(AssistantMessage {
            message_id: message_id.to_string(),
            text: text.to_string(),
            done: false,
        });
        Some(self.push(Some(key), item))
    }

    fn message_done(&mut self, message_id: &str, text: &str) -> Option<usize> {
        let key = Key::Assistant(message_id.to_string());
        if let Some(ix) = self.find(&key) {
            if let Some(TranscriptItem::Assistant(message)) = self.items.get_mut(ix) {
                if message.done && message.text == text {
                    return None;
                }
                message.text = text.to_string();
                message.done = true;
            }
            return Some(ix);
        }
        let item = TranscriptItem::Assistant(AssistantMessage {
            message_id: message_id.to_string(),
            text: text.to_string(),
            done: true,
        });
        Some(self.push(Some(key), item))
    }

    fn thinking_delta(&mut self, message_id: &str, text: &str) -> Option<usize> {
        if text.is_empty() {
            return None;
        }
        let key = Key::Thinking(message_id.to_string());
        if let Some(ix) = self.find(&key) {
            if let Some(TranscriptItem::Thinking(block)) = self.items.get_mut(ix) {
                block.text.push_str(text);
            }
            return Some(ix);
        }
        let item = TranscriptItem::Thinking(ThinkingBlock {
            message_id: message_id.to_string(),
            text: text.to_string(),
        });
        // Thinking belongs before the text it led to, even if it arrives late.
        if let Some(message_ix) = self.find(&Key::Assistant(message_id.to_string())) {
            self.items.insert(message_ix, item);
            self.reindex();
            return Some(message_ix);
        }
        Some(self.push(Some(key), item))
    }

    fn tool_start(
        &mut self,
        tool_call_id: &str,
        kind: ToolKind,
        title: &str,
        input: Option<&str>,
    ) -> Option<usize> {
        let key = Key::Tool(tool_call_id.to_string());
        if let Some(ix) = self.find(&key) {
            if let Some(TranscriptItem::Tool(tool)) = self.items.get_mut(ix) {
                tool.kind = kind;
                tool.title = title.to_string();
                if input.is_some() {
                    tool.input = input.map(str::to_string);
                }
            }
            return Some(ix);
        }
        let item = TranscriptItem::Tool(ToolCall {
            tool_call_id: tool_call_id.to_string(),
            kind,
            title: title.to_string(),
            input: input.map(str::to_string),
            output: String::new(),
            state: ToolState::Running,
        });
        Some(self.push(Some(key), item))
    }

    /// The tool card for `tool_call_id`, created as a placeholder when its
    /// start was never seen.
    fn tool_or_placeholder(&mut self, tool_call_id: &str) -> usize {
        let key = Key::Tool(tool_call_id.to_string());
        if let Some(ix) = self.find(&key) {
            return ix;
        }
        let item = TranscriptItem::Tool(ToolCall {
            tool_call_id: tool_call_id.to_string(),
            kind: ToolKind::Other,
            title: String::new(),
            input: None,
            output: String::new(),
            state: ToolState::Running,
        });
        self.push(Some(key), item)
    }

    /// The newest task-list card belongs to the current turn.
    fn plan_in_this_turn(&self) -> bool {
        match (self.plan_ix, self.last_user_ix) {
            (Some(plan_ix), Some(user_ix)) => plan_ix > user_ix,
            (Some(_), None) => true,
            (None, _) => false,
        }
    }

    /// Item index of the newest task-list card, if any.
    pub fn plan_ix(&self) -> Option<usize> {
        self.plan_ix
    }

    /// How many subagents that started while the task-list row `content`
    /// was in progress still run.
    pub fn subagents_working_on(&self, content: &str) -> usize {
        self.task_plan_row
            .iter()
            .filter(|(id, row)| {
                row.as_str() == content
                    && self.task(id).is_some_and(|t| t.state == TaskState::Running)
            })
            .count()
    }

    fn plan_update(&mut self, items: &[PlanItem]) -> Option<usize> {
        self.plan = items.to_vec();
        let in_this_turn = self.plan_in_this_turn();
        match self.plan_ix {
            Some(ix) if in_this_turn => {
                if let Some(TranscriptItem::Plan(plan)) = self.items.get_mut(ix) {
                    if plan.as_slice() == items {
                        return None;
                    }
                    *plan = items.to_vec();
                }
                Some(ix)
            }
            _ if items.is_empty() => None,
            _ => {
                let ix = self.push(None, TranscriptItem::Plan(items.to_vec()));
                self.plan_ix = Some(ix);
                Some(ix)
            }
        }
    }

    fn resolve_approvals_for_tool(&mut self, tool_call_id: &str) -> Option<usize> {
        self.resolve_where(
            |approval| approval.tool_call_id.as_deref() == Some(tool_call_id),
            |card| card.tool_call_id.as_deref() == Some(tool_call_id),
            |plan_tool| plan_tool == Some(tool_call_id),
        )
    }

    /// Marks pending approvals that match, and every pending question and
    /// plan, as resolved (the agent moved on).
    fn resolve_pending_where(&mut self, matches: impl Fn(&Approval) -> bool) -> Option<usize> {
        // Non-blocking questions remain answerable when the agent moves on.
        self.resolve_where(matches, |q| !q.question_id.starts_with("codex-async:"), |_| true)
    }

    fn resolve_where(
        &mut self,
        approvals: impl Fn(&Approval) -> bool,
        questions: impl Fn(&QuestionCard) -> bool,
        plans: impl Fn(Option<&str>) -> bool,
    ) -> Option<usize> {
        let mut lowest = None;
        for (ix, item) in self.items.iter_mut().enumerate() {
            match item {
                TranscriptItem::Approval(approval)
                    if approval.state == ApprovalState::Pending && approvals(approval) =>
                {
                    approval.state = ApprovalState::Resolved;
                    lowest = min_ix(lowest, Some(ix));
                }
                TranscriptItem::Question(card)
                    if card.state == QuestionState::Pending && questions(card) =>
                {
                    card.state = QuestionState::Resolved;
                    lowest = min_ix(lowest, Some(ix));
                }
                TranscriptItem::PlanReview(review)
                    if review.state == PlanReviewState::Pending
                        && plans(review.tool_call_id.as_deref()) =>
                {
                    review.state = PlanReviewState::Resolved;
                    lowest = min_ix(lowest, Some(ix));
                }
                _ => {}
            }
        }
        lowest
    }

    fn find(&self, key: &Key) -> Option<usize> {
        self.index.get(key).copied()
    }

    fn push(&mut self, key: Option<Key>, item: TranscriptItem) -> usize {
        let ix = self.items.len();
        self.items.push(item);
        if let Some(key) = key {
            self.index.insert(key, ix);
        }
        ix
    }

    /// Rebuilds the lookup tables after an insertion shifted indices.
    fn reindex(&mut self) {
        self.index.clear();
        self.last_user_ix = None;
        self.plan_ix = None;
        for (ix, item) in self.items.iter().enumerate() {
            let key = match item {
                TranscriptItem::User(message) => {
                    self.last_user_ix = Some(ix);
                    Key::User(message.message_id.clone())
                }
                TranscriptItem::Assistant(message) => Key::Assistant(message.message_id.clone()),
                TranscriptItem::Thinking(block) => Key::Thinking(block.message_id.clone()),
                TranscriptItem::Tool(tool) => Key::Tool(tool.tool_call_id.clone()),
                TranscriptItem::Approval(approval) => Key::Approval(approval.approval_id.clone()),
                TranscriptItem::Question(card) => Key::Question(card.question_id.clone()),
                TranscriptItem::PlanReview(review) => Key::PlanReview(review.approval_id.clone()),
                TranscriptItem::Subagents(group) => Key::Subagents(group.task_ids[0].clone()),
                TranscriptItem::Widget(card) => Key::Widget(card.id.clone()),
                TranscriptItem::Plan(_) => {
                    self.plan_ix = Some(ix);
                    continue;
                }
                TranscriptItem::Error(_)
                | TranscriptItem::AccountNotice(_)
                | TranscriptItem::AccountChange(_)
                | TranscriptItem::Handoff(_)
                | TranscriptItem::HandoffReport(_)
                | TranscriptItem::PeerEditing(_)
                | TranscriptItem::ComputerStopped(_)
                | TranscriptItem::Harness(_)
                | TranscriptItem::Landing(_) => continue,
            };
            self.index.insert(key, ix);
        }
    }
}

fn merge<T>(slot: &mut Option<T>, value: Option<T>) {
    if value.is_some() {
        *slot = value;
    }
}

fn min_ix(a: Option<usize>, b: Option<usize>) -> Option<usize> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, None) => a,
        (None, b) => b,
    }
}

#[cfg(test)]
mod tests {
    use bhippi_protocol::PlanItemStatus;

    use super::*;

    fn user(id: &str, text: &str) -> AgentEvent {
        AgentEvent::UserMessage { message_id: id.into(), text: text.into(), files: Vec::new() }
    }
    fn delta(id: &str, text: &str) -> AgentEvent {
        AgentEvent::MessageDelta { message_id: id.into(), text: text.into() }
    }
    fn done(id: &str, text: &str) -> AgentEvent {
        AgentEvent::MessageDone { message_id: id.into(), text: text.into() }
    }
    fn thinking(id: &str, text: &str) -> AgentEvent {
        AgentEvent::ThinkingDelta { message_id: id.into(), text: text.into() }
    }
    #[test]
    fn a_widget_card_stays_where_it_was_made_and_updates_in_place() {
        use bhippi_protocol::widgets::{Widget, WidgetCommand};
        let at = |revision: i64, widget: &Widget| AgentEvent::Widget {
            widget_id: "timer".into(),
            revision,
            widget: widget.clone(),
            at_ms: 0,
        };
        let mut timer = Widget::timer("Swim");
        let created = timer.clone();
        timer.apply(&WidgetCommand::Start, 10).unwrap();
        let mut t = Transcript::default();
        t.apply(&AgentEvent::UserMessage {
            message_id: "u1".into(),
            text: "start a timer".into(),
            files: vec![],
        });
        t.apply(&at(1, &created));
        t.apply(&AgentEvent::UserMessage {
            message_id: "u2".into(),
            text: "pause my timer".into(),
            files: vec![],
        });
        t.apply(&at(2, &timer));
        // A late, older state changes nothing.
        t.apply(&at(1, &created));
        let cards: Vec<(usize, i64)> = t
            .items()
            .iter()
            .enumerate()
            .filter_map(|(ix, item)| match item {
                TranscriptItem::Widget(card) => Some((ix, card.revision)),
                _ => None,
            })
            .collect();
        assert_eq!(cards, [(1, 2)], "one card, where it was made, newest state");
    }

    fn tool_start(id: &str, title: &str) -> AgentEvent {
        AgentEvent::ToolStart {
            tool_call_id: id.into(),
            kind: ToolKind::Bash,
            title: title.into(),
            input: Some("ls -la".into()),
        }
    }
    fn tool_update(id: &str, output: &str) -> AgentEvent {
        AgentEvent::ToolUpdate { tool_call_id: id.into(), output: output.into() }
    }
    fn tool_end(id: &str, ok: bool, output: Option<&str>) -> AgentEvent {
        AgentEvent::ToolEnd { tool_call_id: id.into(), ok, output: output.map(Into::into) }
    }
    fn approval(id: &str, tool: Option<&str>) -> AgentEvent {
        AgentEvent::ApprovalRequest {
            approval_id: id.into(),
            tool_call_id: tool.map(Into::into),
            kind: ToolKind::Edit,
            title: "Edit main.rs".into(),
            detail: None,
        }
    }
    fn status(status: ChatStatus) -> AgentEvent {
        AgentEvent::Status { status }
    }
    fn plan(items: &[(&str, PlanItemStatus)]) -> AgentEvent {
        AgentEvent::PlanUpdate {
            items: items
                .iter()
                .map(|(content, status)| PlanItem {
                    content: (*content).into(),
                    status: *status,
                    active_form: None,
                })
                .collect(),
        }
    }

    fn assistant_texts(transcript: &Transcript) -> Vec<(&str, &str, bool)> {
        transcript
            .items()
            .iter()
            .filter_map(|item| match item {
                TranscriptItem::Assistant(m) => {
                    Some((m.message_id.as_str(), m.text.as_str(), m.done))
                }
                _ => None,
            })
            .collect()
    }

    fn approval_state(transcript: &Transcript, id: &str) -> Option<ApprovalState> {
        transcript.items().iter().find_map(|item| match item {
            TranscriptItem::Approval(a) if a.approval_id == id => Some(a.state),
            _ => None,
        })
    }

    fn tool<'a>(transcript: &'a Transcript, id: &str) -> Option<&'a ToolCall> {
        transcript.items().iter().find_map(|item| match item {
            TranscriptItem::Tool(t) if t.tool_call_id == id => Some(t),
            _ => None,
        })
    }

    #[test]
    fn async_question_survives_turn_end_until_answered() {
        let id = "codex-async:42".to_owned();
        let mut t = Transcript::from_events(&[
            AgentEvent::Question { question_id: id.clone(), tool_call_id: None, questions: vec![] },
            AgentEvent::Status { status: ChatStatus::Idle },
        ]);
        assert!(t.pending_question().is_some());
        t.apply(&AgentEvent::QuestionAnswered { question_id: id, answers: None });
        assert!(t.pending_question().is_none());
    }

    #[test]
    fn empty_transcript_has_defaults() {
        let transcript = Transcript::default();
        assert!(transcript.is_empty());
        assert_eq!(transcript.status(), ChatStatus::Idle);
        assert!(transcript.usage().is_none());
        assert!(transcript.plan().is_empty());
        assert!(transcript.pending_approval().is_none());
    }

    #[test]
    fn a_message_sent_while_a_turn_runs_belongs_to_it() {
        let t = Transcript::from_events(&[
            user("u1", "fix it"),
            AgentEvent::Status { status: ChatStatus::Running },
            user("u2", "also the docs"),
            AgentEvent::Status { status: ChatStatus::Idle },
            user("u3", "thanks"),
        ]);
        let mid: Vec<bool> = t
            .items()
            .iter()
            .filter_map(|i| match i {
                TranscriptItem::User(m) => Some(m.mid_turn),
                _ => None,
            })
            .collect();
        assert_eq!(mid, vec![false, true, false]);
    }

    #[test]
    fn a_new_turn_cannot_revive_old_send_now_buttons() {
        let t = Transcript::from_events(&[
            user("u1", "first"),
            status(ChatStatus::Running),
            user("u2", "old follow-up"),
            status(ChatStatus::Idle),
            user("u3", "new"),
            status(ChatStatus::Running),
            user("u4", "new follow-up"),
        ]);
        assert!(!t.in_current_turn(1));
        assert!(t.in_current_turn(3));
    }

    #[test]
    fn live_activity_read_marks_and_turn_notes() {
        let mut t = Transcript::from_events(&[
            user("u1", "ping"),
            AgentEvent::Status { status: ChatStatus::Running },
            AgentEvent::Activity { text: Some("Pinging localhost 8 times".into()) },
            AgentEvent::ThinkingProgress { tokens: 207 },
            user("u2", "and count them"),
        ]);
        assert_eq!(t.activity(), Some("Pinging localhost 8 times"));
        assert_eq!(t.thinking_tokens(), Some(207));
        assert!(t.apply(&AgentEvent::MessageRead { message_id: "u2".into() }).is_some());
        assert!(matches!(&t.items()[1], TranscriptItem::User(m) if m.mid_turn && m.read));
        t.apply(&AgentEvent::TurnSummary { detail: "8/8 received".into(), needs_action: None });
        assert_eq!(t.turn_note("u1").map(|n| n.detail.as_str()), Some("8/8 received"));
        t.apply(&AgentEvent::Status { status: ChatStatus::Idle });
        assert_eq!(t.activity(), None);
        assert_eq!(t.thinking_tokens(), None);
    }

    #[test]
    fn deltas_accumulate_into_one_message() {
        let t = Transcript::from_events(&[user("u1", "hi"), delta("m1", "Hel"), delta("m1", "lo")]);
        assert_eq!(t.len(), 2);
        assert_eq!(
            t.items()[0],
            TranscriptItem::User(UserMessage {
                message_id: "u1".into(),
                text: "hi".into(),
                files: Vec::new(),
                brief_from: None,
                mid_turn: false,
                read: false,
            })
        );
        assert_eq!(assistant_texts(&t), vec![("m1", "Hello", false)]);
    }

    #[test]
    fn done_replaces_streamed_text() {
        let t = Transcript::from_events(&[delta("m1", "draft"), done("m1", "final")]);
        assert_eq!(assistant_texts(&t), vec![("m1", "final", true)]);
    }

    #[test]
    fn live_deltas_then_done_equal_loading_done_alone() {
        let live = Transcript::from_events(&[
            user("u1", "q"),
            status(ChatStatus::Running),
            thinking("m1", "hmm"),
            delta("m1", "a"),
            delta("m1", "b"),
            done("m1", "ab"),
            status(ChatStatus::Done),
        ]);
        let history = Transcript::from_events(&[
            user("u1", "q"),
            status(ChatStatus::Running),
            thinking("m1", "hmm"),
            done("m1", "ab"),
            status(ChatStatus::Done),
        ]);
        assert_eq!(live.items(), history.items());
        assert_eq!(live, history);
    }

    #[test]
    fn replaying_history_twice_is_identical() {
        let history = vec![
            user("u1", "fix it"),
            status(ChatStatus::Running),
            done("m1", "On it."),
            tool_start("t1", "cargo test"),
            tool_end("t1", true, Some("ok")),
            approval("a1", Some("t2")),
            status(ChatStatus::Waiting),
            plan(&[("one", PlanItemStatus::Completed)]),
            AgentEvent::Error { message: "boom".into(), fatal: false },
            status(ChatStatus::Done),
        ];
        let first = Transcript::from_events(&history);
        let second = Transcript::from_events(&history);
        assert_eq!(first, second);

        let mut stepwise = Transcript::default();
        for event in &history {
            stepwise.apply(event);
        }
        assert_eq!(first, stepwise);
    }

    #[test]
    fn interleaved_messages_stay_separate() {
        let t = Transcript::from_events(&[
            delta("a", "1"),
            delta("b", "x"),
            delta("a", "2"),
            delta("b", "y"),
            done("b", "xy!"),
            delta("a", "3"),
        ]);
        assert_eq!(assistant_texts(&t), vec![("a", "123", false), ("b", "xy!", true)]);
    }

    #[test]
    fn empty_deltas_create_nothing() {
        let mut t = Transcript::default();
        assert_eq!(t.apply(&delta("m1", "")), None);
        assert_eq!(t.apply(&thinking("m1", "")), None);
        assert!(t.is_empty());
        t.apply(&delta("m1", "x"));
        assert_eq!(t.apply(&delta("m1", "")), None);
        assert_eq!(assistant_texts(&t), vec![("m1", "x", false)]);
    }

    #[test]
    fn duplicate_done_keeps_one_message() {
        let mut t = Transcript::from_events(&[done("m1", "hello")]);
        assert_eq!(t.apply(&done("m1", "hello")), None);
        assert_eq!(t.apply(&done("m1", "hello again")), Some(0));
        assert_eq!(assistant_texts(&t), vec![("m1", "hello again", true)]);
    }

    #[test]
    fn delta_after_done_is_ignored() {
        let mut t = Transcript::from_events(&[done("m1", "final")]);
        assert_eq!(t.apply(&delta("m1", " extra")), None);
        assert_eq!(assistant_texts(&t), vec![("m1", "final", true)]);
    }

    #[test]
    fn thinking_comes_before_its_message_even_when_late() {
        let early =
            Transcript::from_events(&[thinking("m1", "a"), thinking("m1", "b"), delta("m1", "x")]);
        assert!(matches!(&early.items()[0], TranscriptItem::Thinking(b) if b.text == "ab"));
        assert!(matches!(&early.items()[1], TranscriptItem::Assistant(_)));

        let mut late = Transcript::from_events(&[user("u", "q"), delta("m1", "x")]);
        assert_eq!(late.apply(&thinking("m1", "why")), Some(1));
        assert!(matches!(&late.items()[1], TranscriptItem::Thinking(b) if b.text == "why"));
        assert!(matches!(&late.items()[2], TranscriptItem::Assistant(_)));
        // Lookups still work after the insertion shifted indices.
        late.apply(&delta("m1", "y"));
        late.apply(&thinking("m1", "!"));
        assert_eq!(assistant_texts(&late), vec![("m1", "xy", false)]);
        assert!(matches!(&late.items()[1], TranscriptItem::Thinking(b) if b.text == "why!"));
        assert_eq!(late.len(), 3);
    }

    #[test]
    fn tool_lifecycle() {
        // Each update carries the whole output so far and replaces the previous one.
        let mut t = Transcript::from_events(&[
            tool_start("t1", "List files"),
            tool_update("t1", "a\n"),
            tool_update("t1", "a\nb\n"),
        ]);
        let call = tool(&t, "t1").expect("tool card");
        assert_eq!(call.state, ToolState::Running);
        assert_eq!(call.output, "a\nb\n");
        assert_eq!(call.input.as_deref(), Some("ls -la"));
        assert_eq!(t.apply(&tool_update("t1", "a\nb\n")), None, "unchanged output");
        assert_eq!(t.apply(&tool_update("t1", "")), Some(0));
        assert_eq!(tool(&t, "t1").map(|c| c.output.as_str()), Some(""));

        let t = Transcript::from_events(&[
            tool_start("t1", "List files"),
            tool_update("t1", "partial"),
            tool_end("t1", false, Some("exit 1")),
        ]);
        let call = tool(&t, "t1").expect("tool card");
        assert_eq!(call.state, ToolState::Failed);
        assert_eq!(call.output, "exit 1");

        let t = Transcript::from_events(&[
            tool_start("t1", "x"),
            tool_update("t1", "kept"),
            tool_end("t1", true, None),
        ]);
        assert_eq!(
            tool(&t, "t1").map(|c| (c.state, c.output.as_str())),
            Some((ToolState::Ok, "kept"))
        );
    }

    #[test]
    fn tool_end_or_update_without_start_is_tolerated() {
        let t = Transcript::from_events(&[tool_end("ghost", true, Some("done"))]);
        let call = tool(&t, "ghost").expect("placeholder card");
        assert_eq!(call.state, ToolState::Ok);
        assert_eq!(call.kind, ToolKind::Other);
        assert!(call.title.is_empty());

        let t = Transcript::from_events(&[
            tool_update("ghost", "out"),
            tool_start("ghost", "late title"),
        ]);
        assert_eq!(t.len(), 1);
        let call = tool(&t, "ghost").expect("card");
        assert_eq!(call.title, "late title");
        assert_eq!(call.output, "out");
    }

    #[test]
    fn approval_resolves_on_tool_events() {
        let mut t = Transcript::from_events(&[approval("a1", Some("t1"))]);
        assert_eq!(t.pending_approval().map(|a| a.approval_id.as_str()), Some("a1"));
        t.apply(&tool_update("other", "x"));
        assert_eq!(approval_state(&t, "a1"), Some(ApprovalState::Pending));
        t.apply(&tool_end("t1", true, None));
        assert_eq!(approval_state(&t, "a1"), Some(ApprovalState::Resolved));
        assert!(t.pending_approval().is_none());
    }

    #[test]
    fn approval_resolves_on_later_status_but_not_waiting() {
        let mut t = Transcript::from_events(&[approval("a1", None), status(ChatStatus::Waiting)]);
        assert_eq!(approval_state(&t, "a1"), Some(ApprovalState::Pending));
        assert_eq!(t.apply(&status(ChatStatus::Running)), Some(0));
        assert_eq!(approval_state(&t, "a1"), Some(ApprovalState::Resolved));
        assert_eq!(t.status(), ChatStatus::Running);

        for end in [ChatStatus::Idle, ChatStatus::Done, ChatStatus::Error] {
            let t = Transcript::from_events(&[approval("a1", None), status(end)]);
            assert_eq!(approval_state(&t, "a1"), Some(ApprovalState::Resolved));
        }
    }

    #[test]
    fn approval_resolves_from_the_ui() {
        let mut t = Transcript::from_events(&[approval("a1", None)]);
        assert_eq!(t.resolve_approval("nope", ApprovalDecision::Deny), None);
        assert_eq!(t.resolve_approval("a1", ApprovalDecision::AllowAlways), Some(0));
        assert_eq!(
            approval_state(&t, "a1"),
            Some(ApprovalState::Decided(ApprovalDecision::AllowAlways))
        );
        // A later status does not overwrite the recorded decision.
        t.apply(&status(ChatStatus::Running));
        assert_eq!(
            approval_state(&t, "a1"),
            Some(ApprovalState::Decided(ApprovalDecision::AllowAlways))
        );
        assert_eq!(t.resolve_approval("a1", ApprovalDecision::Deny), None);
    }

    #[test]
    fn approval_answered_by_a_rule_names_it() {
        let t = Transcript::from_events(&[
            approval("a1", None),
            AgentEvent::ApprovalAutoAllowed { approval_id: "a1".into(), rule: "Bash(ls)".into() },
            status(ChatStatus::Running),
        ]);
        assert_eq!(
            approval_state(&t, "a1"),
            Some(ApprovalState::Decided(ApprovalDecision::AllowOnce))
        );
        let rule = t.items().iter().find_map(|item| match item {
            TranscriptItem::Approval(a) => a.rule.clone(),
            _ => None,
        });
        assert_eq!(rule.as_deref(), Some("Bash(ls)"));
        // An unknown approval changes nothing.
        let mut t = Transcript::default();
        assert_eq!(
            t.apply(&AgentEvent::ApprovalAutoAllowed {
                approval_id: "x".into(),
                rule: "Read".into()
            }),
            None
        );
    }

    #[test]
    fn plan_updates_in_place_within_a_turn() {
        let mut t = Transcript::from_events(&[
            user("u1", "go"),
            plan(&[("a", PlanItemStatus::InProgress), ("b", PlanItemStatus::Pending)]),
            done("m1", "working"),
            plan(&[("a", PlanItemStatus::Completed), ("b", PlanItemStatus::InProgress)]),
        ]);
        assert_eq!(t.len(), 3);
        assert!(
            matches!(&t.items()[1], TranscriptItem::Plan(items) if items[0].status == PlanItemStatus::Completed)
        );
        assert_eq!(t.plan().len(), 2);

        t.apply(&user("u2", "more"));
        t.apply(&plan(&[("c", PlanItemStatus::Pending)]));
        assert_eq!(t.len(), 5);
        assert!(matches!(&t.items()[4], TranscriptItem::Plan(items) if items[0].content == "c"));
        assert_eq!(t.plan()[0].content, "c");
    }

    #[test]
    fn a_plan_waits_for_a_go_ahead_then_folds_to_the_choice() {
        let ask = AgentEvent::PlanApproval {
            approval_id: "p1".into(),
            tool_call_id: Some("t-exit".into()),
            plan: "# Plan".into(),
        };
        let mut t = Transcript::from_events(&[
            user("u1", "plan it"),
            AgentEvent::Status { status: ChatStatus::Running },
            ask.clone(),
            AgentEvent::Status { status: ChatStatus::Waiting },
        ]);
        assert_eq!(t.pending_plan_review().map(|r| r.plan.as_str()), Some("# Plan"));
        let decision = PlanDecision::Approve { mode: bhippi_protocol::PermissionMode::Auto };
        assert!(t.decide_plan("p1", decision.clone()).is_some());
        assert!(t.decide_plan("p1", decision.clone()).is_none(), "decided once");
        assert!(t.pending_plan_review().is_none());
        assert!(matches!(
            &t.items()[1],
            TranscriptItem::PlanReview(r) if r.state == PlanReviewState::Decided(decision.clone())
        ));

        // From the stored log; an unanswered one is resolved once the turn ends.
        let t = Transcript::from_events(&[
            user("u1", "plan it"),
            ask.clone(),
            AgentEvent::PlanDecided {
                approval_id: "p1".into(),
                decision: PlanDecision::KeepPlanning { feedback: "smaller".into() },
            },
        ]);
        assert!(matches!(
            &t.items()[1],
            TranscriptItem::PlanReview(r) if matches!(r.state, PlanReviewState::Decided(PlanDecision::KeepPlanning { .. }))
        ));
        let t = Transcript::from_events(&[
            user("u1", "plan it"),
            ask,
            AgentEvent::Status { status: ChatStatus::Idle },
        ]);
        assert!(
            matches!(&t.items()[1], TranscriptItem::PlanReview(r) if r.state == PlanReviewState::Resolved)
        );
    }

    #[test]
    fn the_active_task_says_what_the_agent_is_doing() {
        let mut t = Transcript::from_events(&[user("u1", "go")]);
        assert_eq!(t.active_task(), None);
        t.apply(&AgentEvent::PlanUpdate {
            items: vec![
                PlanItem {
                    content: "Read".into(),
                    status: PlanItemStatus::Completed,
                    active_form: Some("Reading".into()),
                },
                PlanItem {
                    content: "Run the tests".into(),
                    status: PlanItemStatus::InProgress,
                    active_form: Some("Running the tests".into()),
                },
            ],
        });
        assert_eq!(t.active_task(), Some("Running the tests"));
        t.apply(&AgentEvent::PlanUpdate {
            items: vec![PlanItem {
                content: "Ship it".into(),
                status: PlanItemStatus::InProgress,
                active_form: Some("Shipping it".into()),
            }],
        });
        assert_eq!(t.active_task(), Some("Shipping it"));
        // A later turn without a list of its own: last turn's task is not news.
        t.apply(&user("u2", "next"));
        assert_eq!(t.active_task(), None);
    }

    #[test]
    fn a_new_session_does_not_show_the_last_ones_context() {
        let ready = |id: &str| AgentEvent::SessionReady { native_session_id: Some(id.into()) };
        let usage = |context_used| AgentEvent::Usage {
            input_tokens: Some(100),
            output_tokens: Some(20),
            cache_tokens: None,
            cost_usd: None,
            context_used,
            context_limit: context_used.map(|_| 200_000),
        };
        let mut t = Transcript::from_events(&[ready("a"), usage(Some(100_000))]);
        assert_eq!(t.usage().unwrap().context_fraction(), Some(0.5));
        // The same session again (resumed after a restart): the reading stays.
        t.apply(&ready("a"));
        assert_eq!(t.usage().unwrap().context_fraction(), Some(0.5));
        // Another account's session: no reading yet, the chat's tokens kept.
        t.apply(&ready("b"));
        assert_eq!(t.usage().unwrap().context_fraction(), None);
        assert_eq!(t.usage().unwrap().context_used, None);
        assert_eq!(t.usage().unwrap().total_tokens(), Some(120));
        // Its own first reading shows.
        t.apply(&usage(Some(20_000)));
        assert_eq!(t.usage().unwrap().context_fraction(), Some(0.1));
    }

    #[test]
    fn usage_merges_reported_fields() {
        let t = Transcript::from_events(&[
            AgentEvent::Usage {
                input_tokens: Some(100),
                output_tokens: Some(20),
                cache_tokens: None,
                cost_usd: None,
                context_used: Some(5_000),
                context_limit: Some(200_000),
            },
            AgentEvent::Usage {
                input_tokens: Some(150),
                output_tokens: None,
                cache_tokens: None,
                cost_usd: Some(0.01),
                context_used: None,
                context_limit: None,
            },
        ]);
        let usage = t.usage().copied().expect("usage");
        assert_eq!(usage.input_tokens, Some(150));
        assert_eq!(usage.output_tokens, Some(20));
        assert_eq!(usage.total_tokens(), Some(170));
        assert_eq!(usage.cost_usd, Some(0.01));
        assert_eq!(usage.context_fraction(), Some(0.025));
        assert_eq!(
            Usage { context_used: Some(1), context_limit: Some(0), ..Usage::default() }
                .context_fraction(),
            None
        );
    }

    #[test]
    fn notices_are_items() {
        let t = Transcript::from_events(&[
            AgentEvent::Error { message: "bad".into(), fatal: true },
            AgentEvent::AccountExhausted { reason: ExhaustedReason::RateLimit, resets_at: Some(9) },
            AgentEvent::SessionReady { native_session_id: None },
            AgentEvent::FileChanged {
                path: "x".into(),
                change: bhippi_protocol::FileChange::Created,
            },
        ]);
        assert_eq!(t.len(), 2);
        assert_eq!(
            t.items()[0],
            TranscriptItem::Error(ErrorNotice { message: "bad".into(), fatal: true })
        );
        assert_eq!(
            t.items()[1],
            TranscriptItem::AccountNotice(AccountNotice {
                reason: ExhaustedReason::RateLimit,
                resets_at: Some(9)
            })
        );
    }

    #[test]
    fn sign_in_needed_shows_notice_then_fatal_error() {
        let t = Transcript::from_events(&[
            user("u1", "hi"),
            AgentEvent::SessionReady { native_session_id: Some("s".into()) },
            status(ChatStatus::Running),
            AgentEvent::AccountExhausted { reason: ExhaustedReason::AuthExpired, resets_at: None },
            AgentEvent::Error { message: "sign in again".into(), fatal: true },
            status(ChatStatus::Error),
        ]);
        assert_eq!(t.len(), 3);
        assert!(matches!(
            t.items()[1],
            TranscriptItem::AccountNotice(AccountNotice {
                reason: ExhaustedReason::AuthExpired,
                resets_at: None
            })
        ));
        assert!(matches!(&t.items()[2], TranscriptItem::Error(e) if e.fatal));
        assert_eq!(t.status(), ChatStatus::Error);
    }

    #[test]
    fn apply_reports_the_lowest_changed_index() {
        let mut t = Transcript::default();
        assert_eq!(t.apply(&user("u", "q")), Some(0));
        assert_eq!(t.apply(&status(ChatStatus::Running)), None);
        assert_eq!(t.apply(&approval("a1", None)), Some(1));
        assert_eq!(t.apply(&delta("m", "x")), Some(2));
        assert_eq!(t.apply(&delta("m", "y")), Some(2));
        assert_eq!(t.apply(&status(ChatStatus::Done)), Some(1));
    }

    #[test]
    fn arbitrary_orders_do_not_panic() {
        let events = vec![
            tool_end("t", false, None),
            done("m", ""),
            delta("m", "late"),
            thinking("m", "x"),
            approval("a", Some("t")),
            approval("a", None),
            status(ChatStatus::Error),
            plan(&[]),
            user("u", ""),
            user("u", "edited"),
            plan(&[]),
            tool_start("t", "again"),
            tool_update("t", "more"),
        ];
        // Every prefix and every rotation folds without panicking.
        for start in 0..events.len() {
            let rotated: Vec<_> = events[start..].iter().chain(&events[..start]).cloned().collect();
            let mut t = Transcript::default();
            for event in &rotated {
                t.apply(event);
            }
            assert_eq!(t, Transcript::from_events(&rotated));
        }
    }

    #[test]
    fn account_changes_become_notices() {
        let events = [
            AgentEvent::AccountSwitched {
                from: "Personal".into(),
                to: "Work".into(),
                reason: ExhaustedReason::UsageLimit,
                resets_at: Some(5),
            },
            AgentEvent::NoAccountAvailable { resets_at: None },
            AgentEvent::AccountResumed { account: "Work".into() },
        ];
        let t = Transcript::from_events(&events);
        assert_eq!(t.items().len(), 3);
        assert!(matches!(
            &t.items()[0],
            TranscriptItem::AccountChange(AccountChange::Switched { to, .. }) if to == "Work"
        ));
        assert!(matches!(
            t.items()[1],
            TranscriptItem::AccountChange(AccountChange::NoneAvailable { resets_at: None })
        ));
        assert!(matches!(
            &t.items()[2],
            TranscriptItem::AccountChange(AccountChange::Resumed { account }) if account == "Work"
        ));
    }

    #[test]
    fn handoffs_become_link_cards_that_survive_reindexing() {
        let link = |direction| AgentEvent::Handoff {
            handoff_id: "h1".into(),
            direction,
            chat_id: "c2".into(),
            chat_name: "Venus".into(),
        };
        let events = [
            link(HandoffDirection::From),
            AgentEvent::UserMessage {
                message_id: "u1".into(),
                text: "brief".into(),
                files: Vec::new(),
            },
            AgentEvent::MessageDone { message_id: "m1".into(), text: "ok".into() },
            link(HandoffDirection::To),
        ];
        let t = Transcript::from_events(&events);
        assert_eq!(t.items().len(), 4);
        assert!(matches!(
            &t.items()[0],
            TranscriptItem::Handoff(HandoffLink { direction: HandoffDirection::From, chat_name, .. })
                if chat_name == "Venus"
        ));
        assert!(matches!(
            &t.items()[3],
            TranscriptItem::Handoff(HandoffLink { direction: HandoffDirection::To, chat_id, .. })
                if chat_id == "c2"
        ));
    }

    #[test]
    fn the_message_after_continued_from_is_the_brief() {
        let user = |id: &str, text: &str| AgentEvent::UserMessage {
            message_id: id.into(),
            text: text.into(),
            files: Vec::new(),
        };
        let events = [
            user("u0", "earlier"),
            AgentEvent::Handoff {
                handoff_id: "h1".into(),
                direction: HandoffDirection::From,
                chat_id: "c1".into(),
                chat_name: "Sun".into(),
            },
            user("u1", "# Handoff from Sun"),
            user("u2", "thanks"),
            // Replaying the same message keeps its mark.
            user("u1", "# Handoff from Sun"),
        ];
        let t = Transcript::from_events(&events);
        let briefs: Vec<Option<&str>> = t
            .items()
            .iter()
            .filter_map(|i| match i {
                TranscriptItem::User(m) => Some(m.brief_from.as_deref()),
                _ => None,
            })
            .collect();
        assert_eq!(briefs, [None, Some("Sun"), None]);
    }

    #[test]
    fn a_sub_chat_report_becomes_a_sub_chat_card() {
        let t = Transcript::from_events(&[AgentEvent::SubChatReport {
            chat_id: "c3".into(),
            chat_name: "Mars".into(),
            summary: "Tests pass.".into(),
            ok: false,
        }]);
        assert!(matches!(
            &t.items()[0],
            TranscriptItem::HandoffReport(r) if r.subchat && !r.ok && r.chat_id == "c3" && r.handoff_id.is_empty()
        ));
    }

    #[test]
    fn a_report_becomes_its_own_card() {
        let t = Transcript::from_events(&[AgentEvent::HandoffReport {
            handoff_id: "h1".into(),
            chat_id: "c2".into(),
            chat_name: "Venus".into(),
            summary: "Added the page.".into(),
            ok: true,
        }]);
        assert!(matches!(
            &t.items()[0],
            TranscriptItem::HandoffReport(r) if r.chat_name == "Venus" && r.ok && r.summary == "Added the page." && !r.subchat
        ));
    }
}

#[cfg(test)]
mod task_tests {
    use super::*;

    fn started(id: &str, kind: TaskKind) -> AgentEvent {
        AgentEvent::TaskStarted {
            task_id: id.into(),
            kind,
            description: format!("Task {id}"),
            subagent_type: None,
            model: None,
            started_at_ms: Some(1_000),
            stoppable: false,
        }
    }

    fn step(id: &str, event: AgentEvent, at: i64) -> AgentEvent {
        AgentEvent::TaskEvent { task_id: id.into(), event: Box::new(event), at_ms: Some(at) }
    }

    #[test]
    fn subagents_of_a_turn_share_one_group_with_their_own_steps() {
        let edit = AgentEvent::ToolStart {
            tool_call_id: "e1".into(),
            kind: ToolKind::Edit,
            title: "Edit src/a.rs".into(),
            input: Some(r#"{"old_string":"a","new_string":"b\nc"}"#.into()),
        };
        let events = vec![
            AgentEvent::UserMessage {
                message_id: "u".into(),
                text: "go".into(),
                files: Vec::new(),
            },
            started("a", TaskKind::Agent),
            started("b", TaskKind::Agent),
            started("bg", TaskKind::Command),
            step("a", edit, 2_000),
            step(
                "a",
                AgentEvent::ToolEnd { tool_call_id: "e1".into(), ok: true, output: None },
                5_000,
            ),
            step(
                "a",
                AgentEvent::MessageDone { message_id: "m".into(), text: "Done.".into() },
                6_000,
            ),
            AgentEvent::TaskEnded {
                task_id: "a".into(),
                status: TaskStatus::Completed,
                duration_ms: Some(9_000),
                summary: None,
            },
            AgentEvent::TaskEnded {
                task_id: "b".into(),
                status: TaskStatus::Failed,
                duration_ms: None,
                summary: None,
            },
        ];
        let t = Transcript::from_events(&events);
        let groups: Vec<_> = t
            .items()
            .iter()
            .filter_map(|i| match i {
                TranscriptItem::Subagents(g) => Some(g.task_ids.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            groups,
            vec![vec!["a".to_string(), "b".to_string()]],
            "commands are not in the group"
        );
        assert_eq!(t.tasks().len(), 3);
        let a = t.task("a").unwrap();
        assert_eq!(a.state, TaskState::Completed);
        assert_eq!(a.steps.items().len(), 2);
        assert_eq!(a.step_ms("e1", 0), Some(3_000));
        assert_eq!(a.changes(), (1, 2, 1));
        assert_eq!(a.steps.status(), ChatStatus::Idle);
        assert_eq!(a.events.first(), Some(&AgentEvent::Status { status: ChatStatus::Running }));
        assert_eq!(t.task("b").unwrap().state, TaskState::Failed);
        let bg = t.task("bg").unwrap();
        assert_eq!(bg.state, TaskState::Running);
        assert_eq!(bg.elapsed_ms(4_000), Some(3_000));

        // A later turn starts a new group.
        let mut t = t;
        t.apply(&AgentEvent::UserMessage {
            message_id: "u2".into(),
            text: "again".into(),
            files: Vec::new(),
        });
        t.apply(&started("c", TaskKind::Agent));
        let count = t.items().iter().filter(|i| matches!(i, TranscriptItem::Subagents(_))).count();
        assert_eq!(count, 2);
    }

    #[test]
    fn a_lost_task_stops_running_without_a_made_up_time() {
        let mut t = Transcript::from_events(&[started("ship", TaskKind::Command)]);
        assert_eq!(t.task("ship").unwrap().state, TaskState::Running);
        t.apply(&AgentEvent::TaskEnded {
            task_id: "ship".into(),
            status: TaskStatus::Unknown,
            duration_ms: None,
            summary: Some("Its session ended before it reported back.".into()),
        });
        let ship = t.task("ship").unwrap();
        assert_eq!(ship.state, TaskState::Unknown);
        assert_eq!(ship.state.label(), "Unknown");
        // No timer: neither still counting nor a guessed duration.
        assert_eq!(ship.elapsed_ms(10_000_000), None);
        assert!(!ship.stoppable);
        // A real end keeps its time.
        t.apply(&started("build", TaskKind::Command));
        t.apply(&AgentEvent::TaskEnded {
            task_id: "build".into(),
            status: TaskStatus::Completed,
            duration_ms: Some(511_000),
            summary: Some("Background command \"Build\" completed (exit code 0)".into()),
        });
        let build = t.task("build").unwrap();
        assert_eq!((build.state.label(), build.elapsed_ms(0)), ("Done", Some(511_000)));
    }

    #[test]
    fn compacting_drops_the_old_context_reading() {
        let usage = |used: Option<u64>| AgentEvent::Usage {
            input_tokens: None,
            output_tokens: None,
            cache_tokens: None,
            cost_usd: None,
            context_used: used,
            context_limit: Some(1_000_000),
        };
        let mut t = Transcript::from_events(&[usage(Some(633_947))]);
        t.apply(&AgentEvent::Compacted { trigger: Some("manual".into()) });
        // The compaction's own usage report has no reading.
        t.apply(&usage(None));
        let u = t.usage().unwrap();
        assert_eq!((u.context_used, u.context_limit), (None, Some(1_000_000)));
        t.apply(&usage(Some(57_876)));
        assert_eq!(t.usage().unwrap().context_used, Some(57_876));
    }

    #[test]
    fn a_restart_updates_and_an_unseen_task_gets_a_placeholder() {
        let mut t = Transcript::default();
        t.apply(&started("a", TaskKind::Agent));
        t.apply(&AgentEvent::TaskStarted {
            task_id: "a".into(),
            kind: TaskKind::Agent,
            description: String::new(),
            subagent_type: None,
            model: Some("claude-opus-5-5".into()),
            started_at_ms: None,
            stoppable: true,
        });
        let a = t.task("a").unwrap();
        assert_eq!(
            (a.description.as_str(), a.model.as_deref(), a.stoppable),
            ("Task a", Some("claude-opus-5-5"), true)
        );
        t.apply(&step(
            "ghost",
            AgentEvent::MessageDone { message_id: "m".into(), text: "hi".into() },
            1,
        ));
        assert_eq!(t.task("ghost").unwrap().description, "Subagent");
        assert_eq!(t.tasks().len(), 2);
    }

    /// Allow again settles every "Stopped: …" notice so far (their button
    /// goes); a stop after it is a new, open notice.
    #[test]
    fn allowing_computer_use_again_settles_the_stop_notices() {
        let stop = |why: &str| AgentEvent::ComputerStopped { reason: why.into() };
        let open = |t: &Transcript| -> Vec<bool> {
            t.items()
                .iter()
                .filter_map(|item| match item {
                    TranscriptItem::ComputerStopped(s) => Some(!s.allowed),
                    _ => None,
                })
                .collect()
        };
        let mut t =
            Transcript::from_events(&[stop("you moved the mouse"), stop("you pressed Stop")]);
        assert_eq!(open(&t), [true, true]);
        assert!(t.apply(&AgentEvent::ComputerAllowed).is_some());
        assert_eq!(open(&t), [false, false]);
        // Nothing left to settle: nothing changes.
        assert_eq!(t.apply(&AgentEvent::ComputerAllowed), None);
        t.apply(&stop("you moved the mouse"));
        assert_eq!(open(&t), [false, false, true]);
        // The same after a restart, from the stored events.
        let stored = Transcript::from_events(&[
            stop("you moved the mouse"),
            AgentEvent::ComputerAllowed,
            stop("you moved the mouse"),
        ]);
        assert_eq!(open(&stored), [false, true]);
    }
}
