//! The chat a phone has open. Its newest turns are read once (older ones
//! when the phone scrolls up to them); after that every event
//! of the core is folded in here, and the phone is told only what changed
//! on its screen since the last time: pieces of text, single rows, or rows
//! put in and taken out. Nothing is read or sent again as a whole.

use std::collections::{HashMap, HashSet};

use bhippi_core::CoreUpdate;
use bhippi_protocol::AgentEvent;
use bhippi_ui::steps::one_line;
use bhippi_ui::transcript::{Transcript, TranscriptItem};
use serde::Serialize;
use serde_json::{Value, json};

use crate::host::ChatLog;
use crate::markdown::Rendered;
use crate::views::{self, Head, Item};

/// Rows a chat opens with (a few screens), and each "earlier" adds.
pub const FIRST_ROWS: usize = 40;
pub const MORE_ROWS: usize = 60;
/// Messages of the user whose turns are read from the store when a chat
/// opens, and how many more each time the phone scrolls past them. Reading
/// a whole long chat took seconds (219,000 events, 4.6 s) and held the
/// store all that time.
pub const FIRST_TURNS: usize = 15;
pub const MORE_TURNS: usize = 25;
/// Longest output of one step, sent when the user opens it.
const MAX_OUTPUT: usize = 24_000;

/// One row of the chat and the name it keeps while the chat goes on.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Row {
    pub key: String,
    #[serde(flatten)]
    pub item: Item,
}

/// A change to the rows the phone shows.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "o", rename_all = "snake_case")]
pub enum Op {
    /// The row is this now.
    Set { key: String, item: Item },
    /// A reply's blocks from `from` on are these now (the ones before it
    /// stay); `done` when it ended. A streaming reply changes its last few.
    Blocks { key: String, from: usize, blocks: Vec<String>, done: bool },
    /// At row `at`, `del` rows go and `items` come.
    Cut { at: usize, del: usize, items: Vec<Row> },
}

/// What turns `old` into `new`.
pub fn diff(old: &[Row], new: &[Row]) -> Vec<Op> {
    let same = |a: &Row, b: &Row| a.key == b.key;
    let front = old.iter().zip(new).take_while(|(a, b)| same(a, b)).count();
    let back = old[front..]
        .iter()
        .rev()
        .zip(new[front..].iter().rev())
        .take_while(|(a, b)| same(a, b))
        .count();
    let mut ops = Vec::new();
    let kept = old[..front].iter().zip(&new[..front]);
    let kept = kept.chain(old[old.len() - back..].iter().zip(&new[new.len() - back..]));
    for (a, b) in kept.filter(|(a, b)| a.item != b.item) {
        let grown = match (&a.item, &b.item) {
            (
                Item::Assistant { id: was_id, blocks: was, .. },
                Item::Assistant { id, blocks, done, .. },
            ) if was_id == id => {
                let from = was.iter().zip(blocks).take_while(|(x, y)| x == y).count();
                Some(Op::Blocks {
                    key: b.key.clone(),
                    from,
                    blocks: blocks[from..].to_vec(),
                    done: *done,
                })
            }
            _ => None,
        };
        ops.push(grown.unwrap_or_else(|| Op::Set { key: b.key.clone(), item: b.item.clone() }));
    }
    let (del, put) = (old.len() - front - back, &new[front..new.len() - back]);
    if del > 0 || !put.is_empty() {
        ops.push(Op::Cut { at: front, del, items: put.to_vec() });
    }
    ops
}

fn is_step(item: &TranscriptItem) -> bool {
    matches!(item, TranscriptItem::Tool(_) | TranscriptItem::Thinking(_))
}

/// Where the newest `rows` rows before `end` begin: at a message of the
/// user, so no run of steps is cut.
fn start_of(items: &[TranscriptItem], end: usize, rows: usize) -> usize {
    let mut count = 0;
    for ix in (0..end).rev() {
        count += usize::from(!is_step(&items[ix]) || ix + 1 == end || !is_step(&items[ix + 1]));
        if count >= rows && matches!(items[ix], TranscriptItem::User(_)) {
            return ix;
        }
    }
    0
}

pub struct LiveChat {
    pub id: String,
    log: ChatLog,
    transcript: Transcript,
    /// The newest update of the app folded in (see [`crate::server`]).
    tap: u64,
    /// The first transcript item the phone shows.
    start: usize,
    /// The user's messages read from the store (see [`FIRST_TURNS`]).
    turns: usize,
    sent: Vec<Row>,
    sent_head: Option<Head>,
    /// Step groups the user unfolded.
    open: HashSet<String>,
    changed: bool,
    /// Its log has to be read again (a rewind, a lost update).
    stale: bool,
    /// Replies' markdown as HTML by message, written again only where it
    /// changed.
    rendered: HashMap<String, Rendered>,
}

impl LiveChat {
    /// `partial`: the reply being written right now and its text so far
    /// (the log gets it only when it is done).
    pub fn new(
        id: &str,
        mut log: ChatLog,
        partial: Option<(String, String)>,
        tap: u64,
        rows: usize,
        turns: usize,
    ) -> Self {
        let mut transcript = Transcript::from_events(&std::mem::take(&mut log.events));
        if let Some((message_id, text)) = partial {
            transcript.apply(&AgentEvent::MessageDelta { message_id, text });
        }
        let start = start_of(transcript.items(), transcript.len(), rows);
        Self {
            id: id.to_string(),
            log,
            transcript,
            tap,
            start,
            turns,
            sent: Vec::new(),
            sent_head: None,
            open: HashSet::new(),
            changed: true,
            stale: false,
            rendered: HashMap::new(),
        }
    }

    /// Reads it again keeping what the user sees and unfolded.
    pub fn reload(&mut self, log: ChatLog, partial: Option<(String, String)>, tap: u64) {
        let shown = self.sent.len().max(FIRST_ROWS);
        let mut fresh = Self::new(&self.id, log, partial, tap, shown, self.turns);
        std::mem::swap(&mut fresh.sent, &mut self.sent);
        fresh.sent_head = self.sent_head.take();
        std::mem::swap(&mut fresh.open, &mut self.open);
        std::mem::swap(&mut fresh.rendered, &mut self.rendered);
        *self = fresh;
    }

    /// How many of the user's messages to read when it is read again.
    pub fn turns(&self) -> usize {
        self.turns
    }

    /// Showing a page of earlier rows needs more of the store read first:
    /// what was read would run out before a whole page.
    pub fn needs_earlier(&self) -> bool {
        self.log.earlier && start_of(self.transcript.items(), self.start, MORE_ROWS) == 0
    }

    /// Reads it again with `more` messages of the user further back.
    pub fn read_further(&mut self, more: usize) {
        self.turns += more;
    }

    pub fn is_stale(&self) -> bool {
        self.stale
    }

    pub fn is_changed(&self) -> bool {
        self.changed || self.stale
    }

    /// Its name, agent, model or status may be another now.
    pub fn touch(&mut self, head: ChatLog) {
        self.log = ChatLog { seq: self.log.seq, earlier: self.log.earlier, ..head };
        self.changed = true;
    }

    /// Folds one update in (`tap`: its number among the app's updates).
    pub fn on_update(&mut self, update: &CoreUpdate, tap: u64) {
        if tap <= self.tap {
            return;
        }
        self.tap = tap;
        if let Some(seq) = update.seq {
            if seq <= self.log.seq {
                return;
            }
            // One was lost on the way: the log has it.
            self.stale |= seq != self.log.seq + 1;
            self.log.seq = seq;
        }
        match &update.event {
            AgentEvent::ConversationRewound { .. } | AgentEvent::ConversationCleared { .. } => {
                self.stale = true;
            }
            AgentEvent::ThinkingDelta { .. }
            | AgentEvent::ThinkingProgress { .. }
            | AgentEvent::UsageLimits { .. } => return,
            AgentEvent::Status { status } => self.log.chat.status = *status,
            _ => {}
        }
        self.transcript.apply(&update.event);
        self.changed = true;
    }

    fn rows(&mut self) -> Vec<Row> {
        let mut seen: HashMap<String, usize> = HashMap::new();
        let rendered = &mut self.rendered;
        views::items(&self.transcript, self.start, &self.open)
            .into_iter()
            .map(|(mut key, mut item)| {
                if let Item::Assistant { id, text, blocks, done } = &mut item {
                    *blocks = rendered.entry(id.clone()).or_default().update(text, *done).to_vec();
                }
                let n = seen.entry(key.clone()).or_default();
                *n += 1;
                if *n > 1 {
                    key = format!("{key}~{n}");
                }
                Row { key, item }
            })
            .collect()
    }

    fn head(&self) -> Head {
        let log = &self.log;
        let chat = &log.chat;
        use bhippi_ui::chat_view::turns;
        let live = turns::live_status(self.transcript.items(), chat.status).map(|line| {
            turns::with_agent_words(
                line,
                self.transcript.activity(),
                self.transcript.thinking_tokens(),
            )
        });
        Head {
            id: chat.id.clone(),
            name: views::chat_name(chat),
            project_id: chat.project_id.clone(),
            project: log.project.clone(),
            agent_id: chat.agent_id.clone(),
            agent: log.agent.clone(),
            model: chat.model.clone(),
            effort: chat.effort.clone(),
            status: views::status_name(chat.status),
            thinking: live.as_ref().is_some_and(|l| matches!(l.kind, turns::LiveKind::Thinking)),
            activity: live.map(|l| one_line(&l.text, 140)),
            more: self.start > 0 || self.log.earlier,
            orchestrator: log.orchestrator,
        }
    }

    /// The whole chat as the phone shows it first.
    pub fn whole(&mut self) -> Value {
        (self.sent, self.changed) = (self.rows(), false);
        let head = self.sent_head.insert(self.head());
        let mut chat = json!(head);
        chat["items"] = json!(self.sent);
        json!({"t":"chat","chat":chat})
    }

    /// What changed since the last message, if anything did.
    pub fn patch(&mut self) -> Option<Value> {
        self.changed = false;
        let (rows, head) = (self.rows(), self.head());
        let ops = diff(&self.sent, &rows);
        self.sent = rows;
        let head = (self.sent_head.as_ref() != Some(&head)).then(|| {
            self.sent_head = Some(head.clone());
            head
        });
        if ops.is_empty() && head.is_none() {
            return None;
        }
        let mut msg = json!({"t":"patch","chat":self.id});
        if !ops.is_empty() {
            msg["ops"] = json!(ops);
        }
        if let Some(head) = head {
            msg["head"] = json!(head);
        }
        Some(msg)
    }

    /// Its head as a patch, sent when the phone asked and nothing changed,
    /// so it knows its ask was heard.
    pub fn head_patch(&mut self) -> Value {
        let head = self.sent_head.insert(self.head());
        json!({"t":"patch","chat":self.id,"head":head})
    }

    /// Shows earlier rows.
    pub fn older(&mut self) {
        self.start = start_of(self.transcript.items(), self.start, MORE_ROWS);
        self.changed = true;
    }

    /// The user unfolded or folded a run of steps.
    pub fn unfold(&mut self, key: &str, on: bool) {
        if on && self.sent.iter().any(|r| r.key == key) {
            self.open.insert(key.to_string());
        } else {
            self.open.remove(key);
        }
        self.changed = true;
    }

    /// What a step printed.
    pub fn output(&self, step: &str) -> Option<String> {
        self.transcript.items().iter().rev().find_map(|item| match item {
            TranscriptItem::Tool(tool) if tool.tool_call_id == step => {
                Some(views::clip(tool.output.trim(), MAX_OUTPUT))
            }
            _ => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use bhippi_protocol::{ChatStatus, ToolKind};

    use super::*;

    fn note(key: &str, text: &str) -> Row {
        Row { key: key.into(), item: Item::Note { text: text.into() } }
    }

    fn says(key: &str, text: &str, done: bool) -> Row {
        let blocks = crate::markdown::blocks(text);
        Row {
            key: key.into(),
            item: Item::Assistant { id: key.into(), text: text.into(), blocks, done },
        }
    }

    /// Does to `rows` what the web app does with the ops.
    fn play(rows: &mut Vec<Row>, ops: &[Op]) {
        for op in ops {
            match op {
                Op::Set { key, item } => {
                    rows.iter_mut().find(|r| r.key == *key).unwrap().item = item.clone();
                }
                Op::Blocks { key, from, blocks: more, done: end } => {
                    let row = rows.iter_mut().find(|r| r.key == *key).unwrap();
                    let Item::Assistant { blocks, done, .. } = &mut row.item else { panic!() };
                    blocks.truncate(*from);
                    blocks.extend(more.iter().cloned());
                    *done = *end;
                }
                Op::Cut { at, del, items } => {
                    rows.splice(at..&(at + del), items.iter().cloned());
                }
            }
        }
    }

    #[test]
    fn changes_are_small_and_lead_to_the_same_rows() {
        let before = vec![note("a", "1"), says("m", "Hel", false), note("b", "2"), note("c", "3")];
        let after = vec![
            note("a", "1"),
            says("m", "Hello", true),
            note("x", "new"),
            note("b", "changed"),
            note("c", "3"),
        ];
        let ops = diff(&before, &after);
        assert_eq!(ops.len(), 3, "{ops:?}");
        assert!(matches!(&ops[0], Op::Blocks { from: 0, done: true, .. }), "{:?}", ops[0]);
        let mut rows = before.clone();
        play(&mut rows, &ops);
        // What reaches the phone (a reply's text stays on the PC).
        assert_eq!(serde_json::to_value(&rows).unwrap(), serde_json::to_value(&after).unwrap());
        assert!(diff(&after, &after).is_empty());
        for (a, b) in [(&before, &vec![]), (&vec![], &before), (&after, &before)] {
            let mut rows = a.clone();
            play(&mut rows, &diff(a, b));
            assert_eq!(serde_json::to_value(&rows).unwrap(), serde_json::to_value(b).unwrap());
        }
    }

    fn log(events: Vec<AgentEvent>, seq: i64) -> ChatLog {
        ChatLog {
            chat: views::tests::chat("c", None, bhippi_protocol::ChatOrigin::User, 1),
            project: "P".into(),
            agent: "Echo".into(),
            orchestrator: false,
            events,
            seq,
            earlier: false,
        }
    }

    fn user(n: usize) -> AgentEvent {
        AgentEvent::UserMessage { message_id: format!("u{n}"), text: "hi".into(), files: vec![] }
    }

    fn update(event: AgentEvent, seq: Option<i64>) -> CoreUpdate {
        CoreUpdate { chat_id: "c".into(), event, seq }
    }

    fn start(id: &str) -> AgentEvent {
        AgentEvent::ToolStart {
            tool_call_id: id.into(),
            kind: ToolKind::Bash,
            title: "cargo test".into(),
            input: None,
        }
    }

    #[test]
    fn streamed_text_goes_out_as_pieces_and_once() {
        let mut live =
            LiveChat::new("c", log(vec![user(1)], 1), Some(("m".into(), "One".into())), 5, 40, 15);
        let whole = live.whole();
        assert_eq!(whole["chat"]["items"][1]["blocks"], json!(["<p>One</p>"]));
        assert!(whole["chat"]["items"][1].get("text").is_none(), "the text stays on the PC");
        let delta = |text: &str| {
            update(AgentEvent::MessageDelta { message_id: "m".into(), text: text.into() }, None)
        };
        // Already in the text the chat opened with.
        live.on_update(&delta("One"), 5);
        assert!(!live.is_changed());
        live.on_update(&delta(" two"), 6);
        live.on_update(&delta(" three"), 7);
        let patch = live.patch().unwrap();
        assert_eq!(
            patch["ops"],
            json!([{"o":"blocks","key":"m:m","from":0,"blocks":["<p>One two three</p>"],"done":false}])
        );
        assert!(patch.get("head").is_none());
        assert!(live.patch().is_none(), "nothing new, nothing sent");
        live.on_update(
            &update(
                AgentEvent::MessageDone { message_id: "m".into(), text: "One two three.".into() },
                Some(2),
            ),
            8,
        );
        assert_eq!(
            live.patch().unwrap()["ops"],
            json!([{"o":"blocks","key":"m:m","from":0,"blocks":["<p>One two three.</p>"],"done":true}])
        );
        assert!(!live.is_stale());
    }

    #[test]
    fn outputs_and_steps_travel_only_when_opened() {
        let secret = "line of output\n".repeat(400);
        let events = vec![
            user(1),
            start("t1"),
            AgentEvent::ToolEnd { tool_call_id: "t1".into(), ok: true, output: Some(secret) },
        ];
        let mut live = LiveChat::new("c", log(events, 3), None, 0, 40, 15);
        let whole = live.whole();
        assert!(!whole.to_string().contains("line of output"));
        let row = &whole["chat"]["items"][1];
        assert_eq!((row["k"].as_str(), row["count"].as_u64()), (Some("steps"), Some(1)));
        assert!(row["steps"].is_null());
        live.unfold(row["key"].as_str().unwrap(), true);
        let patch = live.patch().unwrap();
        let step = &patch["ops"][0]["item"]["steps"][0];
        assert_eq!((step["id"].as_str(), step["out"].as_bool()), (Some("t1"), Some(true)));
        assert!(!patch.to_string().contains("line of output"));
        assert!(live.output("t1").unwrap().starts_with("line of output"));
        assert!(live.output("nope").is_none());
    }

    #[test]
    fn a_lost_update_or_a_rewind_reads_the_log_again() {
        let mut live = LiveChat::new("c", log(vec![user(1)], 1), None, 0, 40, 15);
        live.whole();
        live.on_update(&update(user(2), Some(2)), 1);
        assert!(!live.is_stale());
        live.on_update(&update(user(4), Some(4)), 2);
        assert!(live.is_stale());
        live.reload(log((1..5).map(user).collect(), 4), None, 2);
        assert!(!live.is_stale());
        let patch = live.patch().unwrap();
        assert_eq!(patch["ops"][0]["items"].as_array().unwrap().len(), 3);
        live.on_update(&update(AgentEvent::ConversationCleared { erased: false }, Some(5)), 3);
        assert!(live.is_stale());
    }

    #[test]
    fn a_long_chat_opens_at_its_end_and_goes_back_in_parts() {
        let mut events = Vec::new();
        for n in 0..100 {
            events.extend([user(n), start(&format!("t{n}"))]);
        }
        let mut live = LiveChat::new("c", log(events, 200), None, 0, 40, 15);
        let whole = live.whole();
        let items = whole["chat"]["items"].as_array().unwrap();
        // The tool still running at the end is the live line, not a row.
        assert_eq!(items.len(), 39);
        assert_eq!(items[0]["k"], "user");
        assert_eq!(whole["chat"]["more"], true);
        live.older();
        let patch = live.patch().unwrap();
        assert_eq!(
            (patch["ops"][0]["at"].as_u64(), patch["ops"][0]["del"].as_u64()),
            (Some(0), Some(0))
        );
        assert_eq!(patch["ops"][0]["items"].as_array().unwrap().len(), 60);
        for _ in 0..5 {
            live.older();
        }
        assert_eq!(live.patch().unwrap()["head"]["more"], false);
        live.on_update(&update(AgentEvent::Status { status: ChatStatus::Running }, Some(201)), 1);
        assert_eq!(live.patch().unwrap()["head"]["status"], "running");
    }
}
