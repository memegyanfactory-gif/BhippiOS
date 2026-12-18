//! Turns of a chat, pure logic for the chat view:
//!
//! - [`TurnClock`] follows the event stream and remembers when each turn
//!   (keyed by its user message) started and ended, and whether it failed;
//! - [`turn_spans`] cuts the transcript into turns and says which items of a
//!   finished turn fold into its "Worked for 46s" row;
//! - [`dividers`] puts a time line between turns more than five minutes apart;
//! - [`live_status`] is the one line shown while a turn runs ("Editing
//!   main.rs", "Running cargo test", "Waiting for you", …).

use bhippi_protocol::{AgentEvent, ChatStatus, ToolKind};

use crate::transcript::{ApprovalState, ToolCall, ToolState, TranscriptItem};

/// Turns further apart than this get a time divider between them.
pub const DIVIDER_GAP_MS: i64 = 5 * 60 * 1000;

/// When one turn started and ended (Unix ms, when known) and how it went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TurnTiming {
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
    /// An error was reported, or the chat stopped with an error.
    pub failed: bool,
    /// The turn has ended (a final status arrived).
    pub ended: bool,
}

impl TurnTiming {
    /// Whole seconds from start to end, when both are known.
    pub fn seconds(&self) -> Option<u64> {
        let (start, end) = (self.start_ms?, self.end_ms?);
        Some(((end - start).max(0) / 1000) as u64)
    }
}

/// Follows a chat's events and times its turns.
#[derive(Debug, Clone, Default)]
pub struct TurnClock {
    turns: Vec<(String, TurnTiming)>,
    /// The last status said a turn runs: a message now goes into it.
    busy: bool,
}

impl TurnClock {
    /// Applies one event, seen at `at_ms` (Unix ms) when known.
    pub fn apply(&mut self, event: &AgentEvent, at_ms: Option<i64>) {
        match event {
            AgentEvent::UserMessage { message_id, .. } => {
                // The echo of a message already seen keeps its first time;
                // a message sent mid-turn is part of the running turn.
                if self.busy || self.turns.iter().any(|(id, _)| id == message_id) {
                    return;
                }
                let timing = TurnTiming { start_ms: at_ms, ..TurnTiming::default() };
                self.turns.push((message_id.clone(), timing));
            }
            AgentEvent::Status { status } => {
                self.busy = matches!(
                    status,
                    ChatStatus::Running | ChatStatus::Queued | ChatStatus::Waiting
                );
                let Some((_, last)) = self.turns.last_mut() else { return };
                match status {
                    ChatStatus::Running | ChatStatus::Queued | ChatStatus::Waiting => {
                        if last.ended {
                            // A turn the agent started by itself (a sub-chat
                            // report woke it): it runs on under the same message.
                            last.ended = false;
                            last.end_ms = None;
                        }
                        last.start_ms = last.start_ms.or(at_ms);
                    }
                    ChatStatus::Done | ChatStatus::Idle => {
                        if !last.ended {
                            last.ended = true;
                            last.end_ms = at_ms;
                        }
                    }
                    ChatStatus::Error => {
                        last.failed = true;
                        if !last.ended {
                            last.ended = true;
                            last.end_ms = at_ms;
                        }
                    }
                }
            }
            AgentEvent::Error { .. } => {
                if let Some((_, last)) = self.turns.last_mut() {
                    last.failed = true;
                }
            }
            _ => {}
        }
    }

    /// The timing of the turn that `message_id` started.
    pub fn get(&self, message_id: &str) -> Option<&TurnTiming> {
        self.turns.iter().find(|(id, _)| id == message_id).map(|(_, t)| t)
    }

    /// The newest turn's timing.
    pub fn last(&self) -> Option<&TurnTiming> {
        self.turns.last().map(|(_, t)| t)
    }
}

/// One turn: a user message and everything up to the next one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnSpan {
    /// Index of the user message.
    pub user_ix: usize,
    /// One past the turn's last item.
    pub end: usize,
    pub message_id: String,
    /// The last assistant reply with text: stays visible when folded.
    pub answer_ix: Option<usize>,
    /// The turn is over (only the newest turn can still be running).
    pub finished: bool,
    pub failed: bool,
    pub timing: TurnTiming,
    /// Items that fold away when the turn is collapsed.
    pub activity: usize,
}

impl TurnSpan {
    pub fn contains(&self, ix: usize) -> bool {
        (self.user_ix..self.end).contains(&ix)
    }

    /// The folded row's text: "Worked for 46s", "Failed after 46s", or
    /// "Worked" / "Failed" when the times are not known. `None` while the
    /// turn runs, or when there is nothing to say (no time, nothing folded,
    /// no failure).
    pub fn summary(&self) -> Option<String> {
        if !self.finished {
            return None;
        }
        let seconds = self.timing.seconds();
        if seconds.is_none() && self.activity == 0 && !self.failed {
            return None;
        }
        Some(match (self.failed, seconds) {
            (false, Some(s)) => format!("Worked for {}", super::elapsed_label(s.max(1))),
            (true, Some(s)) => format!("Failed after {}", super::elapsed_label(s.max(1))),
            (false, None) => "Worked".to_string(),
            (true, None) => "Failed".to_string(),
        })
    }
}

/// Whether item `ix` is work that folds into a finished turn's summary:
/// thinking, tool calls, subagents, answered approvals, errors and replies
/// other than the final one. Handoffs, account changes and the task list
/// stay (the task list folded to "Tasks · 5 of 5 done ›").
pub fn is_activity(items: &[TranscriptItem], ix: usize, answer_ix: Option<usize>) -> bool {
    match items.get(ix) {
        Some(TranscriptItem::Assistant(_)) => Some(ix) != answer_ix,
        Some(
            TranscriptItem::Thinking(_)
            | TranscriptItem::Tool(_)
            | TranscriptItem::Subagents(_)
            | TranscriptItem::Error(_),
        ) => true,
        Some(TranscriptItem::Approval(approval)) => approval.state != ApprovalState::Pending,
        Some(TranscriptItem::Question(card)) => {
            card.state != crate::transcript::QuestionState::Pending
        }
        _ => false,
    }
}

/// Cuts the transcript into turns. `busy`: the chat's newest turn still runs.
pub fn turn_spans(items: &[TranscriptItem], clock: &TurnClock, busy: bool) -> Vec<TurnSpan> {
    let starts: Vec<(usize, &str)> = items
        .iter()
        .enumerate()
        .filter_map(|(ix, item)| match item {
            // A message sent mid-turn belongs to the turn it went into.
            TranscriptItem::User(message) if !message.mid_turn => {
                Some((ix, message.message_id.as_str()))
            }
            _ => None,
        })
        .collect();
    let count = starts.len();
    starts
        .iter()
        .enumerate()
        .map(|(n, (user_ix, message_id))| {
            let end = starts.get(n + 1).map_or(items.len(), |(next, _)| *next);
            let answer_ix = (user_ix + 1..end).rev().find(|&ix| {
                matches!(&items[ix], TranscriptItem::Assistant(m) if !m.text.trim().is_empty())
            });
            let timing = clock.get(message_id).copied().unwrap_or_default();
            let last = n + 1 == count;
            let finished = !last || !busy;
            // The turn ended on an error (nothing answered after it).
            let ended_on_error = (user_ix + 1..end)
                .rev()
                .find(|&ix| is_meaningful(&items[ix]))
                .is_some_and(|ix| matches!(items[ix], TranscriptItem::Error(_)));
            let failed = finished && (timing.failed && answer_ix.is_none() || ended_on_error);
            let activity =
                (user_ix + 1..end).filter(|&ix| is_activity(items, ix, answer_ix)).count();
            TurnSpan {
                user_ix: *user_ix,
                end,
                message_id: (*message_id).to_string(),
                answer_ix,
                finished,
                failed,
                timing,
                activity,
            }
        })
        .collect()
}

/// Whether a finished turn's files row goes after item `ix`: once, after
/// the turn's last item.
pub fn files_after(span: &TurnSpan, ix: usize) -> bool {
    span.finished && span.end == ix + 1
}

/// The item to rebuild rows from when rows change from item `first` on.
///
/// Rows are rebuilt from where something changed; the rows before stay. A
/// finished turn can grow without a new message or a status change (Claude
/// Code goes on by itself after a background task ends): its end and reply
/// move, so the rows drawn at its old end (the "N files changed" card, the
/// footer) and its folding are out of date. That turn is rebuilt from its
/// message, or each new reply would add another copy of the same card.
/// `old` are the spans the rows were built with, `new` the current ones.
pub fn rebuild_start(old: &[TurnSpan], new: &[TurnSpan], first: usize) -> usize {
    let Some(prev) = first.checked_sub(1) else { return first };
    let at = new.partition_point(|span| span.user_ix <= prev);
    let Some(span) = at.checked_sub(1).map(|ix| &new[ix]).filter(|s| s.contains(prev)) else {
        return first;
    };
    let Some(was) = old.iter().find(|s| s.user_ix == span.user_ix) else { return first };
    let moved = was.end != span.end
        || was.answer_ix != span.answer_ix
        || was.activity != span.activity
        || was.finished != span.finished;
    if was.finished && moved { first.min(span.user_ix) } else { first }
}

/// Items that say something (an empty reply or plan does not).
fn is_meaningful(item: &TranscriptItem) -> bool {
    match item {
        TranscriptItem::Assistant(m) => !m.text.trim().is_empty(),
        TranscriptItem::Plan(items) => !items.is_empty(),
        _ => true,
    }
}

/// For each turn, the time to show on a divider above it: the first turn
/// with a known time, and every turn starting more than [`DIVIDER_GAP_MS`]
/// after the one before it ended (or started).
pub fn dividers(spans: &[TurnSpan]) -> Vec<Option<i64>> {
    let mut previous: Option<i64> = None;
    let mut shown_any = false;
    spans
        .iter()
        .map(|span| {
            let start = span.timing.start_ms;
            let divider = match (start, previous) {
                (Some(start), Some(prev)) if start - prev > DIVIDER_GAP_MS => Some(start),
                (Some(start), None) if !shown_any => Some(start),
                _ => None,
            };
            shown_any |= divider.is_some();
            if let Some(at) = span.timing.end_ms.or(start) {
                previous = Some(at);
            }
            divider
        })
        .collect()
}

/// How long each thinking block of stored events took (ms, by message id):
/// from its first delta to the next event of another kind, as the live view
/// times it. Blocks without known times are left out.
pub fn thinking_spans(events: &[(AgentEvent, Option<i64>)]) -> Vec<(String, u64)> {
    let mut open: Vec<(String, i64)> = Vec::new();
    let mut done = Vec::new();
    for (event, at) in events {
        match event {
            AgentEvent::ThinkingDelta { message_id, .. } => {
                if let Some(at) = at
                    && !open.iter().any(|(id, _)| id == message_id)
                    && !done.iter().any(|(id, _): &(String, u64)| id == message_id)
                {
                    open.push((message_id.clone(), *at));
                }
            }
            AgentEvent::Usage { .. }
            | AgentEvent::UsageLimits { .. }
            | AgentEvent::Activity { .. }
            | AgentEvent::ThinkingProgress { .. }
            | AgentEvent::MessageRead { .. } => {}
            _ => {
                if let Some(at) = at {
                    for (id, start) in open.drain(..) {
                        done.push((id, (at - start).max(0) as u64));
                    }
                }
            }
        }
    }
    done
}

/// "21:43": the wall-clock time of `ms` (Unix ms) in a zone `offset_secs`
/// east of UTC.
pub fn clock_label(ms: i64, offset_secs: i64) -> String {
    let secs = ms.div_euclid(1000) + offset_secs;
    let day = secs.rem_euclid(86_400);
    format!("{:02}:{:02}", day / 3600, day % 3600 / 60)
}

/// What the live line is showing; each has its own small animation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveKind {
    Screen,
    Keyboard,
    Thinking,
    Editing,
    Running,
    Searching,
    Reading,
    Waiting,
    Queued,
}

/// The live line while a turn runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveStatus {
    pub kind: LiveKind,
    pub text: String,
}

impl LiveStatus {
    fn new(kind: LiveKind, text: impl Into<String>) -> Self {
        Self { kind, text: text.into() }
    }
}

/// The live line while no turn runs but background tasks still do
/// (`running`: each one's id, description and start in Unix ms, in start
/// order): the newest one's words ("Building the app"), how many more run,
/// the earliest start for the clock, and the task a click opens.
pub fn tasks_live<'a>(
    running: impl IntoIterator<Item = (&'a str, &'a str, Option<i64>)>,
) -> Option<(LiveStatus, Option<i64>, String)> {
    let running: Vec<_> = running.into_iter().collect();
    let (id, description, _) = *running.last()?;
    let words = match description.trim() {
        "" => "Working in the background",
        words => words,
    };
    let text = match running.len() - 1 {
        0 => format!("{words} · in the background"),
        more => format!("{words} · +{more} more in the background"),
    };
    let started = running.iter().filter_map(|(_, _, at)| *at).min();
    Some((LiveStatus::new(LiveKind::Running, text), started, id.to_string()))
}

/// The live line for a chat with these items and status; `None` when no
/// turn runs.
pub fn live_status(items: &[TranscriptItem], status: ChatStatus) -> Option<LiveStatus> {
    match status {
        ChatStatus::Queued => {
            return Some(LiveStatus::new(
                LiveKind::Queued,
                "Queued · other chats use every slot (Settings › Projects › Chats running at once)",
            ));
        }
        ChatStatus::Waiting => return Some(LiveStatus::new(LiveKind::Waiting, "Waiting for you")),
        ChatStatus::Running => {}
        _ => return None,
    }
    let pending = items.iter().rev().take(8).any(|item| match item {
        TranscriptItem::Approval(a) => a.state == ApprovalState::Pending,
        TranscriptItem::Question(q) => q.state == crate::transcript::QuestionState::Pending,
        TranscriptItem::PlanReview(r) => r.state == crate::transcript::PlanReviewState::Pending,
        _ => false,
    });
    if pending {
        return Some(LiveStatus::new(LiveKind::Waiting, "Waiting for you"));
    }
    // The newest running tool says what is happening; else the agent thinks.
    let running = items.iter().rev().take_while(|item| !matches!(item, TranscriptItem::User(_)));
    for item in running {
        if let TranscriptItem::Tool(tool) = item
            && tool.state == ToolState::Running
        {
            return Some(tool_status(tool));
        }
    }
    Some(LiveStatus::new(LiveKind::Thinking, "Thinking deeply"))
}

/// The live line with what the agent itself says it is doing ("Pinging
/// localhost 8 times", Claude's `task_summary`) in place of the step's
/// label, and "Thinking · 207 tokens" while it thinks. Waiting and queued
/// lines stay as they are.
pub fn with_agent_words(
    live: LiveStatus,
    activity: Option<&str>,
    thinking_tokens: Option<u64>,
) -> LiveStatus {
    match live.kind {
        LiveKind::Waiting | LiveKind::Queued => live,
        _ => match (activity.map(str::trim).filter(|a| !a.is_empty()), live.kind) {
            (Some(words), LiveKind::Thinking) => LiveStatus::new(LiveKind::Running, words),
            (Some(words), kind) => LiveStatus::new(kind, words),
            (None, LiveKind::Thinking) => match thinking_tokens {
                Some(tokens) if tokens > 0 => LiveStatus::new(
                    LiveKind::Thinking,
                    format!("Thinking · {} tokens", super::compact_number(tokens)),
                ),
                _ => live,
            },
            (None, _) => live,
        },
    }
}

/// The live line for a running tool: its step label in the present tense
/// ("Reading hook.rs", "Finding newest log file").
fn tool_status(tool: &ToolCall) -> LiveStatus {
    if tool.kind == ToolKind::Mcp {
        let name = tool
            .title
            .strip_prefix("mcp__bhippi__")
            .or_else(|| tool.title.strip_prefix("bhippi: "))
            .unwrap_or(&tool.title);
        let action = match name {
            "computer_screenshot" | "computer_zoom" | "computer_ui" => {
                Some((LiveKind::Screen, "Reading the screen"))
            }
            "computer_drag" => Some((LiveKind::Screen, "Dragging")),
            "computer_wait" => Some((LiveKind::Screen, "Waiting for the screen")),
            "computer_draw" => Some((LiveKind::Screen, "Drawing on the screen")),
            "computer_clear" => Some((LiveKind::Screen, "Clearing the drawing")),
            "computer_batch" => Some((LiveKind::Screen, "Using the computer")),
            "computer_move" => Some((LiveKind::Screen, "Moving the pointer")),
            "computer_click" => Some((LiveKind::Screen, "Clicking")),
            "computer_scroll" => Some((LiveKind::Screen, "Scrolling")),
            "computer_type" => Some((LiveKind::Keyboard, "Typing text")),
            "computer_key" => Some((LiveKind::Keyboard, "Pressing keys")),
            _ => None,
        };
        if let Some((kind, label)) = action {
            return LiveStatus::new(kind, label);
        }
    }
    let kind = match tool.kind {
        ToolKind::Edit => LiveKind::Editing,
        ToolKind::Read => LiveKind::Reading,
        ToolKind::Search | ToolKind::Web => LiveKind::Searching,
        ToolKind::Bash | ToolKind::Mcp | ToolKind::Other => LiveKind::Running,
    };
    LiveStatus::new(kind, crate::steps::running_text(tool))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcript::Transcript;

    fn user(id: &str) -> AgentEvent {
        AgentEvent::UserMessage {
            message_id: id.into(),
            text: format!("hi {id}"),
            files: Vec::new(),
        }
    }
    fn status(status: ChatStatus) -> AgentEvent {
        AgentEvent::Status { status }
    }
    fn reply(id: &str, text: &str) -> AgentEvent {
        AgentEvent::MessageDone { message_id: id.into(), text: text.into() }
    }
    fn tool(id: &str, kind: ToolKind, title: &str) -> AgentEvent {
        AgentEvent::ToolStart { tool_call_id: id.into(), kind, title: title.into(), input: None }
    }
    fn tool_end(id: &str) -> AgentEvent {
        AgentEvent::ToolEnd { tool_call_id: id.into(), ok: true, output: None }
    }

    fn clocked(events: &[(AgentEvent, i64)]) -> (Transcript, TurnClock) {
        let mut clock = TurnClock::default();
        for (event, at) in events {
            clock.apply(event, Some(*at));
        }
        (Transcript::from_events(events.iter().map(|(e, _)| e)), clock)
    }

    #[test]
    fn finished_turns_say_how_long_they_worked() {
        let (transcript, clock) = clocked(&[
            (user("u1"), 1_000),
            (status(ChatStatus::Running), 1_100),
            (tool("t1", ToolKind::Bash, "cargo test"), 2_000),
            (tool_end("t1"), 3_000),
            (reply("a1", "All green."), 40_000),
            (status(ChatStatus::Done), 47_000),
        ]);
        let spans = turn_spans(transcript.items(), &clock, false);
        assert_eq!(spans.len(), 1);
        let span = &spans[0];
        assert!(span.finished && !span.failed);
        assert_eq!(span.activity, 1, "the tool call folds; the answer stays");
        assert_eq!(span.answer_ix, Some(2));
        assert_eq!(span.summary().as_deref(), Some("Worked for 46s"));
        assert!(is_activity(transcript.items(), 1, span.answer_ix));
        assert!(!is_activity(transcript.items(), 2, span.answer_ix));
    }

    /// The items after which a files row is drawn, laid out as `ChatView`
    /// does: rows from item `from` on are redone, earlier rows stay.
    fn lay_files(rows: &mut Vec<usize>, spans: &[TurnSpan], from: usize, len: usize) {
        rows.retain(|&ix| ix < from);
        for ix in from..len {
            if spans.iter().any(|span| span.contains(ix) && files_after(span, ix)) {
                rows.push(ix);
            }
        }
    }

    /// U16: a finished turn that goes on by itself (no new message, no
    /// status change) showed its "N files changed" card again after every
    /// new reply. Its rows are now redone, so the card shows once.
    #[test]
    fn a_turn_that_goes_on_by_itself_shows_its_files_once() {
        let edit = AgentEvent::ToolStart {
            tool_call_id: "e".into(),
            kind: ToolKind::Edit,
            title: "Edit a.rs".into(),
            input: Some(r#"{"file_path":"a.rs","old_string":"x","new_string":"y"}"#.into()),
        };
        let mut events = vec![
            user("u1"),
            status(ChatStatus::Running),
            edit,
            tool_end("e"),
            reply("a1", "Changed a.rs."),
            status(ChatStatus::Done),
        ];
        let clock = TurnClock::default();
        let spans_of = |events: &[AgentEvent]| {
            let transcript = Transcript::from_events(events);
            (turn_spans(transcript.items(), &clock, false), transcript.len())
        };
        let (mut spans, len) = spans_of(&events);
        let mut before_fix = Vec::new();
        let mut fixed = Vec::new();
        lay_files(&mut before_fix, &spans, 0, len);
        lay_files(&mut fixed, &spans, 0, len);
        assert_eq!(fixed, [len - 1]);

        // Claude goes on after a background task: replies, nothing else.
        for (n, text) in
            ["The watch is re-armed.", "Still waiting.", "Done waiting."].into_iter().enumerate()
        {
            events.push(reply(&format!("more{n}"), text));
            let (new, new_len) = spans_of(&events);
            // Only the new item changed.
            let first = new_len - 1;
            lay_files(&mut before_fix, &new, first, new_len);
            lay_files(&mut fixed, &new, rebuild_start(&spans, &new, first), new_len);
            spans = new;
        }
        assert_eq!(before_fix.len(), 4, "the old way: the same card four times");
        assert_eq!(fixed, [spans[0].end - 1], "once, after the turn's last item");

        // Nothing grew: rows are redone from where they changed.
        assert_eq!(rebuild_start(&spans, &spans, 3), 3);
        // A turn still running places nothing at its end yet.
        let running = turn_spans(Transcript::from_events(&events).items(), &clock, true);
        let more = [&events[..], &[reply("live", "x")]].concat();
        let after = turn_spans(Transcript::from_events(&more).items(), &clock, true);
        assert_eq!(rebuild_start(&running, &after, after[0].end - 1), after[0].end - 1);
    }

    #[test]
    fn failed_turns_say_failed_after() {
        let (transcript, clock) = clocked(&[
            (user("u1"), 0),
            (status(ChatStatus::Running), 0),
            (AgentEvent::Error { message: "Disconnected".into(), fatal: true }, 45_000),
            (status(ChatStatus::Error), 46_500),
        ]);
        let spans = turn_spans(transcript.items(), &clock, false);
        assert!(spans[0].failed);
        assert_eq!(spans[0].summary().as_deref(), Some("Failed after 46s"));
    }

    #[test]
    fn the_running_turn_does_not_fold() {
        let (transcript, clock) =
            clocked(&[(user("u1"), 0), (status(ChatStatus::Running), 0), (reply("a", "x"), 1)]);
        let spans = turn_spans(transcript.items(), &clock, true);
        assert!(!spans[0].finished);
        assert_eq!(spans[0].summary(), None);
        // Older turns are finished even while the newest runs.
        let (transcript, clock) = clocked(&[
            (user("u1"), 0),
            (reply("a", "x"), 1),
            (user("u2"), 2),
            (status(ChatStatus::Running), 2),
        ]);
        let spans = turn_spans(transcript.items(), &clock, true);
        assert!(spans[0].finished && !spans[1].finished);
    }

    #[test]
    fn history_without_times_still_folds() {
        let events = [
            user("u1"),
            tool("t1", ToolKind::Read, "src/main.rs"),
            tool_end("t1"),
            reply("a", "Done"),
        ];
        let transcript = Transcript::from_events(&events);
        let mut clock = TurnClock::default();
        events.iter().for_each(|e| clock.apply(e, None));
        let spans = turn_spans(transcript.items(), &clock, false);
        assert_eq!(spans[0].summary().as_deref(), Some("Worked"));
        // Nothing folded, no time, no failure: no row at all.
        let transcript = Transcript::from_events(&[user("u1"), reply("a", "Hi")]);
        let spans = turn_spans(transcript.items(), &TurnClock::default(), false);
        assert_eq!(spans[0].summary(), None);
    }

    #[test]
    fn a_message_sent_mid_turn_stays_in_its_turn() {
        let (transcript, clock) = clocked(&[
            (user("u1"), 0),
            (status(ChatStatus::Running), 0),
            (tool("t1", ToolKind::Bash, "cargo test"), 1_000),
            (user("u2"), 2_000),
            (tool_end("t1"), 3_000),
            (reply("a", "Done, docs too."), 9_000),
            (status(ChatStatus::Done), 10_000),
        ]);
        let spans = turn_spans(transcript.items(), &clock, false);
        assert_eq!(spans.len(), 1, "one turn");
        assert_eq!(spans[0].summary().as_deref(), Some("Worked for 10s"));
        assert!(clock.get("u2").is_none());
    }

    #[test]
    fn dividers_mark_the_first_turn_and_long_gaps() {
        let span = |start: Option<i64>, end: Option<i64>| TurnSpan {
            user_ix: 0,
            end: 0,
            message_id: String::new(),
            answer_ix: None,
            finished: true,
            failed: false,
            timing: TurnTiming { start_ms: start, end_ms: end, failed: false, ended: true },
            activity: 0,
        };
        let min = 60_000;
        let spans = [
            span(Some(0), Some(min)),
            // Two minutes after the last ended: no divider.
            span(Some(3 * min), Some(4 * min)),
            // Ten minutes later: a divider.
            span(Some(14 * min), None),
            span(None, None),
            span(Some(30 * min), None),
        ];
        assert_eq!(dividers(&spans), vec![Some(0), None, Some(14 * min), None, Some(30 * min)]);
        // Unknown times before the first known one: the first known gets it.
        assert_eq!(dividers(&[span(None, None), span(Some(5), None)]), vec![None, Some(5)]);
    }

    #[test]
    fn stored_times_time_thinking() {
        let think =
            |id: &str| AgentEvent::ThinkingDelta { message_id: id.into(), text: "…".into() };
        let events = vec![
            (user("u"), Some(0)),
            (think("t1"), Some(1_000)),
            (think("t1"), Some(2_000)),
            (
                AgentEvent::Usage {
                    input_tokens: None,
                    output_tokens: None,
                    cache_tokens: None,
                    cost_usd: None,
                    context_used: None,
                    context_limit: None,
                },
                Some(3_000),
            ),
            (reply("a", "x"), Some(13_500)),
            (think("t2"), None),
            (reply("b", "y"), Some(20_000)),
        ];
        assert_eq!(thinking_spans(&events), vec![("t1".to_string(), 12_500)]);
    }

    #[test]
    fn clock_labels() {
        assert_eq!(clock_label(0, 0), "00:00");
        // 21:43 UTC, and in a zone 5:30 east.
        let ms = (21 * 3600 + 43 * 60) * 1000 + 999;
        assert_eq!(clock_label(ms, 0), "21:43");
        assert_eq!(clock_label(ms, 5 * 3600 + 1800), "03:13");
        assert_eq!(clock_label(ms, -22 * 3600), "23:43");
    }

    #[test]
    fn background_tasks_keep_the_live_line_after_the_turn() {
        assert_eq!(tasks_live([]), None);
        let (live, started, open) = tasks_live([("t1", "Building the app", Some(50))]).unwrap();
        assert_eq!(live.kind, LiveKind::Running);
        assert_eq!(live.text, "Building the app · in the background");
        assert_eq!((started, open.as_str()), (Some(50), "t1"));
        // Several: the newest one's words, the earliest start.
        let (live, started, open) = tasks_live([
            ("t1", "Building", Some(50)),
            ("t2", " ", None),
            ("t3", "Tests", Some(90)),
        ])
        .unwrap();
        assert_eq!(live.text, "Tests · +2 more in the background");
        assert_eq!((started, open.as_str()), (Some(50), "t3"));
        assert_eq!(
            tasks_live([("t", "", None)]).unwrap().0.text,
            "Working in the background · in the background"
        );
    }

    #[test]
    fn computer_activity_describes_the_action() {
        for (name, kind, label) in [
            ("bhippi: computer_screenshot", LiveKind::Screen, "Reading the screen"),
            ("mcp__bhippi__computer_type", LiveKind::Keyboard, "Typing text"),
            ("mcp__bhippi__computer_ui", LiveKind::Screen, "Reading the screen"),
            ("mcp__bhippi__computer_batch", LiveKind::Screen, "Using the computer"),
            ("bhippi: computer_drag", LiveKind::Screen, "Dragging"),
            ("bhippi: computer_draw", LiveKind::Screen, "Drawing on the screen"),
        ] {
            let t = Transcript::from_events(&[user("u"), tool("m", ToolKind::Mcp, name)]);
            let status = live_status(t.items(), ChatStatus::Running).unwrap();
            assert_eq!((status.kind, status.text.as_str()), (kind, label));
        }
    }

    #[test]
    fn live_status_follows_the_newest_tool() {
        let live = |events: &[AgentEvent], status: ChatStatus| {
            let t = Transcript::from_events(events);
            live_status(t.items(), status)
        };
        assert_eq!(live(&[user("u")], ChatStatus::Idle), None);
        let thinking = live(&[user("u")], ChatStatus::Running).unwrap();
        assert_eq!(
            (thinking.kind, thinking.text.as_str()),
            (LiveKind::Thinking, "Thinking deeply")
        );

        let editing =
            live(&[user("u"), tool("t", ToolKind::Edit, "src/app/main.rs")], ChatStatus::Running)
                .unwrap();
        assert_eq!((editing.kind, editing.text.as_str()), (LiveKind::Editing, "Editing main.rs"));

        let running = live(
            &[user("u"), tool("t", ToolKind::Bash, "cargo test --workspace")],
            ChatStatus::Running,
        )
        .unwrap();
        assert_eq!(running.text, "Running cargo test --workspace");
        assert_eq!(running.kind, LiveKind::Running);

        let reading =
            live(&[user("u"), tool("t", ToolKind::Read, "README.md")], ChatStatus::Running)
                .unwrap();
        assert_eq!(reading.text, "Reading README.md");
        let search = live(&[user("u"), tool("t", ToolKind::Search, "foo")], ChatStatus::Running);
        assert_eq!(search.unwrap().kind, LiveKind::Searching);

        // A finished tool no longer counts.
        let after =
            live(&[user("u"), tool("t", ToolKind::Bash, "ls"), tool_end("t")], ChatStatus::Running);
        assert_eq!(after.unwrap().kind, LiveKind::Thinking);

        let waiting = live(&[user("u")], ChatStatus::Waiting).unwrap();
        assert_eq!((waiting.kind, waiting.text.as_str()), (LiveKind::Waiting, "Waiting for you"));
        assert_eq!(live(&[user("u")], ChatStatus::Queued).unwrap().kind, LiveKind::Queued);
    }

    #[test]
    fn the_agents_own_words_lead() {
        let running = LiveStatus::new(LiveKind::Running, "Running ping -n 8 localhost");
        let live = with_agent_words(running.clone(), Some("Pinging localhost 8 times"), None);
        assert_eq!(live.text, "Pinging localhost 8 times");
        assert_eq!(with_agent_words(running.clone(), None, None), running);
        let thinking = LiveStatus::new(LiveKind::Thinking, "Thinking deeply");
        assert_eq!(
            with_agent_words(thinking.clone(), None, Some(207)).text,
            "Thinking · 207 tokens"
        );
        let waiting = LiveStatus::new(LiveKind::Waiting, "Waiting for you");
        assert_eq!(with_agent_words(waiting.clone(), Some("x"), Some(5)), waiting);
    }

    #[test]
    fn long_commands_are_cut() {
        let long = "x".repeat(100);
        let tool = ToolCall {
            tool_call_id: "t".into(),
            kind: ToolKind::Bash,
            title: format!("{long}\nsecond line"),
            input: None,
            output: String::new(),
            state: ToolState::Running,
        };
        let status = tool_status(&tool);
        assert_eq!(status.text.chars().count(), "Running ".len() + crate::steps::MAX_SUBJECT);
        assert!(status.text.ends_with('…'));
    }
}
