//! What you can do with a sent message and a finished reply, as in Claude's
//! own app: hovering a message shows a row under it with when it was sent
//! ("2 minutes ago", the exact time on hover), Fork, Rewind (restore the
//! conversation, the code, or both, after a confirm that says what changes),
//! Edit (inline; Enter resends from there) and Copy. A finished turn's reply
//! gets Copy (markdown), Retry and its time, plus notices such as
//! "Interrupted" or "Conversation compacted".
//!
//! Also here: the scroll-to-bottom button, "Show more" for long messages,
//! jumping between turns and the find bar (Ctrl+F).
//!
//! The view only asks; the host does the work (the core rewinds and forks,
//! the checkpoints preview and undo) and reports back through
//! [`ChatView::set_code_preview`] and [`ChatView::rewind_done`].

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use bhippi_protocol::{AgentEvent, ChatStatus};
use gpui::{
    AnyElement, ClipboardItem, Context, Corner, Entity, Focusable, FontWeight, ListOffset,
    MouseButton, SharedString, Subscription, Task, Window, anchored, div, point, prelude::*, px,
    relative,
};

use super::{ChatView, ChatViewEvent, TranscriptItem, ui_prefs};
use crate::dialog;
use crate::icons::{Icon, icon};
use crate::kit::tooltip;
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::{RADIUS, RADIUS_SM, TEXT_META, TEXT_UI, Theme};
use crate::transcript::UserMessage;

/// A user message longer than this many lines shows that many, with "Show more".
pub const COLLAPSE_LINES: usize = 12;
/// …or longer than this many characters.
const COLLAPSE_CHARS: usize = 1400;
/// How long "Copied" shows.
const COPIED_FOR: Duration = Duration::from_millis(1500);
/// Two Esc presses this close together open the rewind menu.
const DOUBLE_ESC: Duration = Duration::from_millis(600);
/// How often relative times ("2 minutes ago") are redrawn.
const TIME_REFRESH: Duration = Duration::from_secs(30);

/// Which part of the chat a rewind takes back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RewindChoice {
    Conversation,
    Code,
    Both,
}

impl RewindChoice {
    pub fn code(self) -> bool {
        matches!(self, Self::Code | Self::Both)
    }

    pub fn conversation(self) -> bool {
        matches!(self, Self::Conversation | Self::Both)
    }

    fn title(self) -> &'static str {
        match self {
            Self::Conversation => "Restore the conversation?",
            Self::Code => "Restore the code?",
            Self::Both => "Restore the conversation and code?",
        }
    }
}

/// What a code restore does to one file (the host's checkpoint preview).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeEffect {
    /// Goes back to its earlier content.
    Revert,
    /// Created since: deleted.
    Delete,
    /// Deleted since: brought back.
    Recreate,
}

/// One file a code restore changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeChange {
    pub path: String,
    pub effect: CodeEffect,
    pub added: Option<u64>,
    pub removed: Option<u64>,
}

/// The host's code preview for the confirm dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodePreview {
    Loading,
    Ready(Vec<CodeChange>),
    Failed(String),
}

/// What a finished rewind did, from the host.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RewindReport {
    /// The message's text and files, to put back into the composer.
    pub prefill: Option<(String, Vec<PathBuf>)>,
    /// A code restore's undo handle and how many files it changed.
    pub undo: Option<(String, usize)>,
}

/// A notice under a finished turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnNotice {
    Interrupted,
    Compacted,
    /// `/clear`: the agent starts fresh after this turn.
    Cleared,
}

struct Confirm {
    message_id: String,
    choice: RewindChoice,
    /// User messages that go (this one and every later one).
    removed: usize,
    preview: Option<CodePreview>,
}

struct Editing {
    message_id: String,
    input: Entity<TextInput>,
    files: Vec<String>,
    _subscription: Subscription,
}

struct Find {
    input: Entity<TextInput>,
    /// Transcript items that match, in order.
    matches: Vec<usize>,
    current: usize,
    _subscription: Subscription,
}

/// The chat view's state for message actions.
#[derive(Default)]
pub struct MessageActions {
    /// When each user message was sent (Unix ms).
    sent_at: HashMap<String, i64>,
    /// When each turn ended (Unix ms), by its message id.
    ended_at: HashMap<String, i64>,
    /// When each assistant reply was written (Unix ms), by the reply's id:
    /// a reply's footer shows its own time, not its turn's (an agent that
    /// keeps working on its own writes many replies in one turn).
    reply_at: HashMap<String, i64>,
    /// Notices under turns, by the turn's message id.
    notices: HashMap<String, Vec<TurnNotice>>,
    /// The message id of the turn events now belong to.
    turn: Option<String>,
    busy: bool,
    /// What was copied last ("u:<id>" / "a:<id>") and when.
    copied: Option<(String, Instant)>,
    /// The message whose rewind menu is open.
    menu: Option<String>,
    confirm: Option<Confirm>,
    editing: Option<Editing>,
    find: Option<Find>,
    /// Something arrived while scrolled up.
    unseen: bool,
    last_esc: Option<Instant>,
    /// The last code restore, for its Undo notice.
    undo: Option<(String, usize)>,
    /// Code checkpoints are taken (the host says so): Restore code is offered.
    code: bool,
    /// The last rewind failed: why.
    failure: Option<String>,
    ticker: Option<Task<()>>,
    /// Turns hovered for their footer (by message id).
    hovered: HashSet<String>,
    /// A message whose row always shows (smoke screenshots).
    demo_pin: Option<String>,
    /// The confirm shows made-up files (smoke): the host's answer is ignored.
    demo_preview: bool,
}

impl MessageActions {
    /// Follows one event (at `at_ms`, when known).
    fn observe(&mut self, event: &AgentEvent, at_ms: Option<i64>) {
        match event {
            AgentEvent::UserMessage { message_id, .. } => {
                if let Some(at) = at_ms {
                    self.sent_at.entry(message_id.clone()).or_insert(at);
                }
                if !self.busy {
                    self.turn = Some(message_id.clone());
                }
            }
            AgentEvent::Status { status } => {
                let busy = matches!(
                    status,
                    ChatStatus::Running | ChatStatus::Queued | ChatStatus::Waiting
                );
                if self.busy
                    && !busy
                    && let (Some(turn), Some(at)) = (&self.turn, at_ms)
                {
                    self.ended_at.insert(turn.clone(), at);
                }
                self.busy = busy;
            }
            AgentEvent::MessageDelta { message_id, .. } => {
                if let Some(at) = at_ms {
                    self.reply_at.entry(message_id.clone()).or_insert(at);
                }
            }
            AgentEvent::MessageDone { message_id, .. } => {
                if let Some(at) = at_ms {
                    self.reply_at.insert(message_id.clone(), at);
                }
            }
            AgentEvent::TurnInterrupted => self.notice(TurnNotice::Interrupted),
            AgentEvent::Compacted { .. } => self.notice(TurnNotice::Compacted),
            AgentEvent::ConversationCleared { .. } => self.notice(TurnNotice::Cleared),
            _ => {}
        }
    }

    fn notice(&mut self, notice: TurnNotice) {
        if let Some(turn) = &self.turn {
            let notices = self.notices.entry(turn.clone()).or_default();
            if !notices.contains(&notice) {
                notices.push(notice);
            }
        }
    }

    fn reset(&mut self) {
        let code = self.code;
        let ticker = self.ticker.take();
        *self = Self { code, ticker, ..Self::default() };
    }

    fn copied(&self, key: &str) -> bool {
        self.copied.as_ref().is_some_and(|(k, at)| k == key && at.elapsed() < COPIED_FOR)
    }

    /// When the chat last did something (Unix ms): the newest message sent
    /// or turn ended.
    pub(super) fn last_at(&self) -> Option<i64> {
        self.sent_at.values().chain(self.ended_at.values()).copied().max()
    }
}

/// "just now", "2 minutes ago", "3 hours ago", "yesterday", "4 days ago",
/// then the date ("12 Nov" this year, else "12 Nov 2025").
pub fn relative_time(then_ms: i64, now_ms: i64, offset_secs: i64) -> String {
    let secs = (now_ms - then_ms).max(0) / 1000;
    let plural = |n: i64, unit: &str| {
        if n == 1 { format!("1 {unit} ago") } else { format!("{n} {unit}s ago") }
    };
    if secs < 45 {
        return "just now".to_string();
    }
    if secs < 3600 {
        return plural((secs + 30) / 60, "minute").replace("60 minutes ago", "1 hour ago");
    }
    if secs < 86_400 {
        return plural(secs / 3600, "hour");
    }
    let day = |ms: i64| (ms.div_euclid(1000) + offset_secs).div_euclid(86_400);
    let days = day(now_ms) - day(then_ms);
    if days <= 1 {
        return "yesterday".to_string();
    }
    if days < 7 {
        return format!("{days} days ago");
    }
    let date = local(then_ms, offset_secs);
    let now = local(now_ms, offset_secs);
    if date.format("%Y").to_string() == now.format("%Y").to_string() {
        date.format("%-d %b").to_string()
    } else {
        date.format("%-d %b %Y").to_string()
    }
}

/// The exact local time: "Fri 28 Nov 2026, 21:43".
pub fn exact_time(ms: i64, offset_secs: i64) -> String {
    local(ms, offset_secs).format("%a %-d %b %Y, %H:%M").to_string()
}

fn local(ms: i64, offset_secs: i64) -> chrono::NaiveDateTime {
    chrono::DateTime::from_timestamp_millis(ms + offset_secs * 1000).unwrap_or_default().naive_utc()
}

/// The first lines of a long message, and whether it was cut.
pub fn collapsed(text: &str) -> (String, bool) {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() <= COLLAPSE_LINES && text.chars().count() <= COLLAPSE_CHARS {
        return (text.to_string(), false);
    }
    let mut shown = lines[..lines.len().min(COLLAPSE_LINES)].join("\n");
    if shown.chars().count() > COLLAPSE_CHARS {
        shown = shown.chars().take(COLLAPSE_CHARS).collect();
    }
    (format!("{}…", shown.trim_end()), true)
}

/// Transcript items whose text contains `query` (any case), in order.
pub fn find_matches(items: &[TranscriptItem], query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    items
        .iter()
        .enumerate()
        .filter(|(_, item)| match item {
            TranscriptItem::User(m) => m.text.to_lowercase().contains(&query),
            TranscriptItem::Assistant(m) => m.text.to_lowercase().contains(&query),
            _ => false,
        })
        .map(|(ix, _)| ix)
        .collect()
}

fn now_ms() -> i64 {
    bhippi_protocol::now_ms()
}

impl ChatView {
    // ----- host API -----

    /// Whether code checkpoints are taken, so Restore code can be offered.
    pub fn set_code_checkpoints(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.actions.code != on {
            self.actions.code = on;
            cx.notify();
        }
    }

    /// The host's answer to [`ChatViewEvent::PreviewCode`].
    pub fn set_code_preview(
        &mut self,
        message_id: &str,
        preview: Result<Vec<CodeChange>, String>,
        cx: &mut Context<Self>,
    ) {
        if self.actions.demo_preview {
            return;
        }
        if let Some(confirm) = self.actions.confirm.as_mut()
            && confirm.message_id == message_id
        {
            confirm.preview = Some(match preview {
                Ok(changes) => CodePreview::Ready(changes),
                Err(err) => CodePreview::Failed(err),
            });
            cx.notify();
        }
    }

    /// A rewind finished: the message goes back into the composer (when the
    /// conversation was restored) and a code restore offers Undo.
    pub fn rewind_done(
        &mut self,
        result: Result<RewindReport, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(report) => {
                self.actions.failure = None;
                self.actions.undo = report.undo;
                if let Some((text, files)) = report.prefill {
                    self.input.update(cx, |input, cx| input.set_text(text, cx));
                    self.attachments = files;
                    self.focus_input(window, cx);
                }
            }
            Err(err) => self.actions.failure = Some(err),
        }
        cx.notify();
    }

    /// Opens the rewind menu of the newest message (Esc Esc).
    pub fn open_last_rewind(&mut self, cx: &mut Context<Self>) {
        if let Some((_, id)) = self.last_user_message() {
            self.actions.menu = Some(id);
            self.following = true;
            cx.notify();
        }
    }

    /// Starts editing the newest message (Up in an empty composer).
    pub fn edit_last(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.busy() {
            return false;
        }
        let Some((ix, _)) = self.last_user_message() else { return false };
        let Some(TranscriptItem::User(message)) = self.transcript.items().get(ix).cloned() else {
            return false;
        };
        self.start_editing(ix, &message, window, cx);
        true
    }

    pub(super) fn last_user_message(&self) -> Option<(usize, String)> {
        self.transcript.items().iter().enumerate().rev().find_map(|(ix, item)| match item {
            TranscriptItem::User(m)
                if m.brief_from.is_none()
                    && !m.text.is_empty()
                    && !self.earlier.is_past(&m.message_id) =>
            {
                Some((ix, m.message_id.clone()))
            }
            _ => None,
        })
    }

    // ----- following events -----

    /// Called for every event the view applies (loaded or live).
    pub(super) fn observe_actions(
        &mut self,
        event: &AgentEvent,
        at_ms: Option<i64>,
        cx: &mut Context<Self>,
    ) {
        self.actions.observe(event, at_ms);
        let new_content = matches!(
            event,
            AgentEvent::UserMessage { .. }
                | AgentEvent::MessageDone { .. }
                | AgentEvent::ToolStart { .. }
        );
        if new_content && !self.following && at_ms.is_some() {
            self.actions.unseen = true;
        }
        if self.actions.ticker.is_none() && !self.actions.sent_at.is_empty() {
            self.actions.ticker = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(TIME_REFRESH).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            }));
        }
    }

    pub(super) fn reset_actions(&mut self) {
        self.actions.reset();
    }

    /// Esc: closes what message actions have open. True when it did
    /// something; a second Esc on an empty composer opens the rewind menu.
    pub(super) fn actions_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.actions.confirm.take().is_some() || self.actions.menu.take().is_some() {
            cx.notify();
            return true;
        }
        if self.actions.editing.take().is_some() {
            self.remeasure_from(0, 0);
            self.focus_input(window, cx);
            cx.notify();
            return true;
        }
        if self.actions.find.take().is_some() {
            self.focus_input(window, cx);
            cx.notify();
            return true;
        }
        if self.busy() || !self.input.read(cx).text().is_empty() {
            return false;
        }
        let now = Instant::now();
        if self.actions.last_esc.is_some_and(|at| now.duration_since(at) < DOUBLE_ESC) {
            self.actions.last_esc = None;
            self.open_last_rewind(cx);
            return true;
        }
        self.actions.last_esc = Some(now);
        false
    }

    // ----- user messages -----

    /// A user message: its bubble (or the edit box), files, the waiting
    /// note and, on hover, its action row.
    pub(super) fn render_user_message(
        &mut self,
        ix: usize,
        message: &UserMessage,
        waiting: bool,
        agent: &str,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let size = ui_prefs(cx).chat_text_size;
        let group: SharedString = format!("user-msg-{ix}").into();
        let editing = self
            .actions
            .editing
            .as_ref()
            .filter(|e| e.message_id == message.message_id)
            .map(|e| e.input.clone());
        let is_editing = editing.is_some();
        let body = match editing {
            Some(input) => self.render_editor(input, theme, cx),
            None => {
                let more_key = format!("more:{}", message.message_id);
                let open = self.expanded.contains(&more_key);
                let (text, cut) = collapsed(&message.text);
                let shown = if open { message.text.clone() } else { text };
                div()
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap(px(4.))
                    .w_full()
                    .when(!message.text.is_empty(), |d| {
                        let mut text = crate::markdown::RichText::plain(shown);
                        text.detect_links();
                        let style = super::MarkdownStyle {
                            theme: *theme,
                            font: gpui::font(super::FONT_UI),
                            mono: super::mono_font(cx),
                            font_size: px(size),
                            code_font_size: px(size),
                            line_height: 1.55,
                            text_system: cx.text_system().clone(),
                            streaming: false,
                            on_local_link: Some(Self::local_link_opener(cx)),
                        };
                        d.child(bubble(
                            crate::markdown::render::rich_line(
                                &format!("user-{ix}"),
                                &text,
                                &style,
                            ),
                            theme,
                            size,
                            self.is_narrow(),
                        ))
                    })
                    .when(cut, |d| {
                        let hover = theme.text;
                        d.child(
                            div()
                                .id(SharedString::from(format!("more-{ix}")))
                                .text_size(px(TEXT_META))
                                .text_color(theme.text_muted)
                                .cursor_pointer()
                                .hover(move |s| s.text_color(hover))
                                .child(if open { "Show less" } else { "Show more" })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.toggle(&more_key, ix, cx);
                                })),
                        )
                    })
                    .into_any_element()
            }
        };
        // Waiting for an account or a free slot, not for a step to end.
        let held = self.transcript.status() == ChatStatus::Queued;
        let row =
            (!waiting && !is_editing).then(|| self.user_action_row(ix, message, &group, theme, cx));
        div()
            .id(SharedString::from(format!("user-{ix}")))
            .group(group.clone())
            .flex()
            .flex_col()
            .gap(px(6.))
            .w_full()
            .child(body)
            .children(self.sent_media(ix, &message.text, &message.files, theme, cx))
            .children(
                self.sent_files(
                    ix,
                    &message
                        .files
                        .iter()
                        .filter(|p| !super::media::previewable(p))
                        .cloned()
                        .collect::<Vec<_>>(),
                    theme,
                    cx,
                ),
            )
            .when(waiting && held, |d| {
                // Nothing runs that could be broken into: no "Send now".
                d.child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(6.))
                        .items_center()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_faint)
                        .child(icon(Icon::Pause).size(px(12.)).text_color(theme.text_faint))
                        .child(format!("Waiting · goes to {agent} as soon as it can start")),
                )
            })
            .when(waiting && !held, |d| {
                let hover = theme.bg_hover;
                d.child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(6.))
                        .items_center()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_faint)
                        .child(icon(Icon::Loader).size(px(12.)).text_color(theme.text_faint))
                        .child(format!("Sent · {agent} will read this next"))
                        // Like Claude's "send now": break into the running step;
                        // the agent reads this right away, then carries on.
                        .child(
                            div()
                                .id(SharedString::from(format!("send-now-{ix}")))
                                .px(px(8.))
                                .py(px(2.))
                                .rounded_full()
                                .border_1()
                                .border_color(theme.border)
                                .text_color(theme.text)
                                .cursor_pointer()
                                .hover(move |s| s.bg(hover))
                                .tooltip(crate::kit::tooltip(
                                    "Stop the current step: the agent reads this now",
                                ))
                                .child("Send now")
                                .on_click(cx.listener(|_, _, _, cx| {
                                    cx.stop_propagation();
                                    cx.emit(ChatViewEvent::Interrupt);
                                    cx.notify();
                                })),
                        ),
                )
            })
            .children(row)
            .into_any_element()
    }

    /// "2 minutes ago · Fork · Rewind · Edit · Copy", right-aligned.
    fn user_action_row(
        &mut self,
        ix: usize,
        message: &UserMessage,
        group: &SharedString,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = message.message_id.clone();
        let busy = self.busy();
        // Before a `/clear`: the agent no longer has it, so it can be read
        // and copied, not rewound to.
        let past = self.earlier.is_past(&id);
        let menu_open = self.actions.menu.as_deref() == Some(id.as_str());
        let copy_key = format!("u:{id}");
        let copied = self.actions.copied(&copy_key);
        let pinned = menu_open || copied || self.actions.demo_pin.as_deref() == Some(id.as_str());
        let sent = self.actions.sent_at.get(&id).copied();
        let offset = self.utc_offset;
        let time = sent.map(|at| {
            div()
                .id(SharedString::from(format!("sent-{ix}")))
                .px(px(4.))
                .text_size(px(TEXT_META))
                .text_color(theme.text_faint)
                .child(relative_time(at, now_ms(), offset))
                .tooltip(tooltip(exact_time(at, offset)))
        });
        let stop_first = "Stop the turn first";

        let fork = self.forks.then(|| {
            let id = id.clone();
            action_button(format!("fork-{ix}"), Icon::Fork, !busy, theme)
                .tooltip(tooltip(if busy { stop_first } else { "Fork into a new chat" }))
                .when(!busy, |b| {
                    b.on_click(cx.listener(move |this, _, _, cx| {
                        this.actions.menu = None;
                        cx.emit(ChatViewEvent::Fork { message_id: id.clone() });
                        cx.notify();
                    }))
                })
        });
        let rewind = {
            let id = id.clone();
            action_button(format!("rewind-{ix}"), Icon::Rewind, !busy, theme)
                .when(menu_open, |b| b.bg(theme.bg_active))
                .tooltip(tooltip(if busy { stop_first } else { "Rewind to before this message" }))
                .when(!busy, |b| {
                    b.on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.actions.menu = if this.actions.menu.as_deref() == Some(&id) {
                                None
                            } else {
                                Some(id.clone())
                            };
                            cx.notify();
                        }),
                    )
                })
        };
        let edit = {
            let message = message.clone();
            action_button(format!("edit-{ix}"), Icon::Pencil, !busy, theme)
                .tooltip(tooltip(if busy { stop_first } else { "Edit" }))
                .when(!busy, |b| {
                    b.on_click(cx.listener(move |this, _, window, cx| {
                        this.start_editing(ix, &message, window, cx);
                    }))
                })
        };
        let copy = {
            let text = message.text.clone();
            action_button(
                format!("copy-{ix}"),
                if copied { Icon::Check } else { Icon::Copy },
                true,
                theme,
            )
            .tooltip(tooltip(if copied { "Copied" } else { "Copy" }))
            .on_click(cx.listener(move |this, _, _, cx| {
                crate::outside::copy(cx, ClipboardItem::new_string(text.clone()));
                this.copied_now(copy_key.clone(), cx);
            }))
        };
        let menu = menu_open.then(|| self.rewind_menu(ix, message, theme, cx));
        div()
            .flex()
            .justify_end()
            .items_center()
            .gap(px(2.))
            .h(px(26.))
            .when(!pinned, |row| row.opacity(0.).group_hover(group.clone(), |s| s.opacity(1.)))
            .children(time)
            .when(!past, |row| {
                row.children(fork).child(div().relative().child(rewind).children(menu)).child(edit)
            })
            .child(copy)
            .into_any_element()
    }

    fn copied_now(&mut self, key: String, cx: &mut Context<Self>) {
        self.actions.copied = Some((key, Instant::now()));
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    /// Restore conversation / code / both, under the Rewind button.
    fn rewind_menu(
        &mut self,
        ix: usize,
        message: &UserMessage,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Messages sent mid-turn have no checkpoint of their own (as in Claude).
        let code_ok = self.actions.code && !message.mid_turn;
        let code_why = if !self.actions.code {
            "Code checkpoints are off"
        } else {
            "Sent while the agent worked: no checkpoint of its own"
        };
        let close = cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| {
            this.actions.menu = None;
            cx.notify();
        });
        let item = |choice: RewindChoice,
                    glyph: Icon,
                    label: &'static str,
                    hint: &'static str,
                    enabled: bool| {
            let id = message.message_id.clone();
            let hover = theme.bg_hover;
            div()
                .id(SharedString::from(format!("rewind-{ix}-{label}")))
                .flex()
                .items_start()
                .gap(px(10.))
                .px(px(10.))
                .py(px(7.))
                .rounded(px(RADIUS_SM))
                .when(enabled, |row| row.cursor_pointer().hover(move |s| s.bg(hover)))
                .when(!enabled, |row| row.opacity(0.45))
                .child(icon(glyph).mt(px(2.)).size(px(15.)).text_color(theme.text_muted))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(1.))
                        .child(div().text_size(px(TEXT_UI)).text_color(theme.text).child(label))
                        .child(
                            div()
                                .text_size(px(TEXT_META))
                                .text_color(theme.text_faint)
                                .child(if enabled { hint } else { code_why }),
                        ),
                )
                .when(enabled, |row| {
                    row.on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.open_confirm(&id, choice, cx);
                    }))
                })
        };
        let menu = crate::kit::popover(SharedString::from(format!("rewind-menu-{ix}")), theme)
            .w(px(360.))
            .on_mouse_down_out(close)
            .child(item(
                RewindChoice::Conversation,
                Icon::Message,
                "Restore conversation",
                "Forget this message and everything after it; files stay",
                true,
            ))
            .child(item(
                RewindChoice::Code,
                Icon::FileCode,
                "Restore code",
                "Put the files back as they were before this message",
                code_ok,
            ))
            .child(item(
                RewindChoice::Both,
                Icon::Rewind,
                "Restore both",
                "The conversation and the files, to before this message",
                code_ok,
            ));
        div()
            .absolute()
            .right_0()
            .bottom_0()
            .size_0()
            .child(
                crate::layer(
                    anchored()
                        .anchor(Corner::TopRight)
                        .offset(point(px(0.), px(6.)))
                        .snap_to_window_with_margin(px(8.))
                        .child(menu),
                )
                .with_priority(2),
            )
            .into_any_element()
    }

    fn open_confirm(&mut self, message_id: &str, choice: RewindChoice, cx: &mut Context<Self>) {
        let items = self.transcript.items();
        let start = items
            .iter()
            .position(|i| matches!(i, TranscriptItem::User(m) if m.message_id == message_id))
            .unwrap_or(items.len());
        let removed =
            items[start..].iter().filter(|i| matches!(i, TranscriptItem::User(_))).count();
        self.actions.menu = None;
        self.actions.confirm = Some(Confirm {
            message_id: message_id.to_string(),
            choice,
            removed,
            preview: choice.code().then_some(CodePreview::Loading),
        });
        if choice.code() {
            cx.emit(ChatViewEvent::PreviewCode { message_id: message_id.to_string() });
        }
        cx.notify();
    }

    fn start_editing(
        &mut self,
        ix: usize,
        message: &UserMessage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_text(message.text.clone(), cx);
            input.set_max_lines(COLLAPSE_LINES, cx);
            input
        });
        let message_id = message.message_id.clone();
        let subscription = cx.subscribe_in(&input, window, {
            let message_id = message_id.clone();
            move |this, _, event, window, cx| {
                if let TextInputEvent::Submit(text) = event {
                    this.finish_editing(&message_id, text.clone(), window, cx);
                }
            }
        });
        window.focus(&input.focus_handle(cx));
        self.actions.menu = None;
        self.actions.editing = Some(Editing {
            message_id,
            input,
            files: message.files.clone(),
            _subscription: subscription,
        });
        self.remeasure_from(ix, 0);
        cx.notify();
    }

    /// Enter in the edit box: resend from this message with the new text.
    fn finish_editing(
        &mut self,
        message_id: &str,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editing) = self.actions.editing.take().filter(|e| e.message_id == message_id)
        else {
            return;
        };
        self.remeasure_from(0, 0);
        self.focus_input(window, cx);
        if text.trim().is_empty() || self.busy() {
            cx.notify();
            return;
        }
        self.following = true;
        cx.emit(ChatViewEvent::Resend {
            message_id: message_id.to_string(),
            text,
            files: editing.files.iter().map(PathBuf::from).collect(),
        });
        cx.notify();
    }

    fn render_editor(
        &self,
        input: Entity<TextInput>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cancel = dialog::button("edit-cancel", "Cancel", dialog::ButtonKind::Secondary, theme)
            .on_click(cx.listener(|this, _, window, cx| {
                this.actions.editing = None;
                this.remeasure_from(0, 0);
                this.focus_input(window, cx);
                cx.notify();
            }));
        let send = dialog::button("edit-send", "Send", dialog::ButtonKind::Primary, theme)
            .on_click(cx.listener(|this, _, window, cx| {
                let Some(editing) = this.actions.editing.as_ref() else { return };
                let (id, text) =
                    (editing.message_id.clone(), editing.input.read(cx).text().to_string());
                this.finish_editing(&id, text, window, cx);
            }));
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .w_full()
            .p(px(12.))
            .rounded(px(18.))
            .bg(theme.user_bubble)
            .border_1()
            .border_color(theme.focus_ring)
            .text_size(px(ui_prefs(cx).chat_text_size))
            .child(input)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_faint)
                            .child("Sending rewinds the conversation to here · Esc cancels"),
                    )
                    .child(cancel)
                    .child(send),
            )
            .into_any_element()
    }

    // ----- finished turns -----

    /// Under a finished turn's reply: its time, Copy and (newest turn) Retry,
    /// and notices like "Interrupted".
    pub(super) fn render_turn_footer(
        &mut self,
        span_ix: usize,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let span = self.spans.get(span_ix)?.clone();
        let items = self.transcript.items();
        let user = match items.get(span.user_ix) {
            Some(TranscriptItem::User(m)) => m.clone(),
            _ => return None,
        };
        let reply: Vec<String> = (span.user_ix + 1..span.end)
            .filter_map(|ix| match items.get(ix) {
                Some(TranscriptItem::Assistant(m)) if !m.text.trim().is_empty() => {
                    Some(m.text.clone())
                }
                _ => None,
            })
            .collect();
        let notices = self.actions.notices.get(&span.message_id).cloned().unwrap_or_default();
        let newest = span_ix + 1 == self.spans.len();
        let key: SharedString = format!("turn-foot-{span_ix}").into();
        let copy_key = format!("a:{}", span.message_id);
        let copied = self.actions.copied(&copy_key);
        let shown = newest || copied || self.actions.hovered.contains(&span.message_id);
        let offset = self.utc_offset;
        // The time of the reply this footer sits under, else the turn's end.
        let reply_time = span.answer_ix.and_then(|ix| match items.get(ix) {
            Some(TranscriptItem::Assistant(m)) => self.actions.reply_at.get(&m.message_id).copied(),
            _ => None,
        });
        let ended = reply_time
            .or_else(|| self.actions.ended_at.get(&span.message_id).copied())
            .or(span.timing.end_ms);

        let mut actions = div().flex().items_center().gap(px(2.));
        if !reply.is_empty() {
            let text = reply.join("\n\n");
            actions = actions.child(
                action_button(
                    format!("acopy-{span_ix}"),
                    if copied { Icon::Check } else { Icon::Copy },
                    true,
                    theme,
                )
                .tooltip(tooltip(if copied { "Copied" } else { "Copy as markdown" }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    crate::outside::copy(cx, ClipboardItem::new_string(text.clone()));
                    this.copied_now(copy_key.clone(), cx);
                })),
            );
        }
        if newest
            && !self.busy()
            && !self.qp.at_work()
            && user.brief_from.is_none()
            && !user.text.is_empty()
            && !self.earlier.is_past(&user.message_id)
        {
            let (id, text, files) =
                (user.message_id.clone(), user.text.clone(), user.files.clone());
            actions = actions.child(
                action_button(format!("retry-{span_ix}"), Icon::Refresh, true, theme)
                    .tooltip(tooltip("Retry: answer this message again"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.following = true;
                        cx.emit(ChatViewEvent::Resend {
                            message_id: id.clone(),
                            text: text.clone(),
                            files: files.iter().map(PathBuf::from).collect(),
                        });
                        cx.notify();
                    })),
            );
        }
        if let Some(at) = ended {
            actions = actions.child(
                div()
                    .id(SharedString::from(format!("ended-{span_ix}")))
                    .px(px(4.))
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_faint)
                    .child(relative_time(at, now_ms(), offset))
                    .tooltip(tooltip(exact_time(at, offset))),
            );
        }
        let message_id = span.message_id.clone();
        Some(
            div()
                .id(key)
                .flex()
                .flex_col()
                .gap(px(4.))
                .w_full()
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    let changed = if *hovered {
                        this.actions.hovered.insert(message_id.clone())
                    } else {
                        this.actions.hovered.remove(&message_id)
                    };
                    if changed {
                        cx.notify();
                    }
                }))
                .children(notices.iter().map(|notice| {
                    let (glyph, text) = match notice {
                        TurnNotice::Interrupted => (Icon::Stop, "Interrupted"),
                        TurnNotice::Compacted => (Icon::FoldVertical, "Conversation compacted"),
                        TurnNotice::Cleared => (
                            Icon::Refresh,
                            "Conversation cleared · the agent starts fresh from here",
                        ),
                    };
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_faint)
                        .child(icon(glyph).size(px(12.)).text_color(theme.text_faint))
                        .child(text)
                }))
                .child(
                    div()
                        .h(px(26.))
                        .flex()
                        .items_center()
                        .when(!shown, |d| d.opacity(0.))
                        .child(actions),
                )
                .into_any_element(),
        )
    }

    /// Which turn gets a footer row after item `ix` (its reply, else its
    /// message), as an index into `spans`.
    pub(super) fn footer_after(&self, ix: usize) -> Option<usize> {
        let span_ix = self.span_at(ix)?;
        let span = &self.spans[span_ix];
        if !span.finished {
            return None;
        }
        let anchor = span.answer_ix.unwrap_or(span.user_ix);
        (anchor == ix).then_some(span_ix)
    }

    // ----- overlays -----

    /// The confirm dialog for a rewind, saying what will change.
    pub(super) fn render_rewind_confirm(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let confirm = self.actions.confirm.as_ref()?;
        let choice = confirm.choice;
        let mut card = dialog::card("rewind-confirm", 460., theme).child(dialog::icon_title(
            Icon::Rewind,
            choice.title(),
            theme,
        ));
        if choice.conversation() {
            let n = confirm.removed;
            let messages = if n == 1 {
                "This message".to_string()
            } else {
                format!("This message and the {} after it", n - 1)
            };
            let files = if choice.code() { "" } else { " Files stay as they are." };
            card = card.child(dialog::body(
                format!("{messages} will leave the chat and the agent's memory.{files} The message goes back into the composer so you can send it again or change it."),
                theme,
            ));
        }
        let mut can_restore = true;
        if choice.code() {
            match &confirm.preview {
                None | Some(CodePreview::Loading) => {
                    can_restore = false;
                    card = card.child(dialog::body("Checking which files change…", theme));
                }
                Some(CodePreview::Failed(err)) => {
                    can_restore = false;
                    card =
                        card.child(dialog::body(format!("Can't restore the code: {err}"), theme));
                }
                Some(CodePreview::Ready(changes)) if changes.is_empty() => {
                    can_restore = choice.conversation();
                    card = card.child(dialog::body("No files changed since this message.", theme));
                }
                Some(CodePreview::Ready(changes)) => {
                    // The steps of a video lie beside it and go with it.
                    let steps = |c: &&CodeChange| !c.path.ends_with(".history.jsonl");
                    let shown: Vec<CodeChange> = changes.iter().filter(steps).cloned().collect();
                    let changes = if shown.is_empty() { changes } else { &shown };
                    card = card
                        .child(dialog::body(
                            format!(
                                "{} will change. Your current files are saved first: you can undo this right after.",
                                if changes.len() == 1 { "1 file".to_string() } else { format!("{} files", changes.len()) }
                            ),
                            theme,
                        ))
                        .child(file_list(changes, theme));
                }
            }
        }
        let cancel =
            dialog::button("rewind-cancel", "Cancel", dialog::ButtonKind::Secondary, theme)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.actions.confirm = None;
                    cx.notify();
                }));
        let restore =
            dialog::button("rewind-restore", "Restore", dialog::ButtonKind::Primary, theme)
                .when(!can_restore, |b| b.opacity(0.45).cursor_default())
                .when(can_restore, |b| {
                    b.on_click(cx.listener(move |this, _, _, cx| {
                        let Some(confirm) = this.actions.confirm.take() else { return };
                        let mut choice = confirm.choice;
                        // Nothing to restore in the files: just the conversation.
                        if matches!(&confirm.preview, Some(CodePreview::Ready(c)) if c.is_empty()) {
                            choice = RewindChoice::Conversation;
                        }
                        cx.emit(ChatViewEvent::Rewind { message_id: confirm.message_id, choice });
                        cx.notify();
                    }))
                });
        Some(
            dialog::backdrop()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.actions.confirm = None;
                        cx.notify();
                    }),
                )
                .child(card.child(dialog::buttons().child(cancel).child(restore)))
                .into_any_element(),
        )
    }

    /// Above the composer after a code restore ("Restored 3 files · Undo"),
    /// or when a rewind failed.
    pub(super) fn render_actions_notice(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (text, undo) = match (&self.actions.failure, &self.actions.undo) {
            (Some(err), _) => (err.clone(), None),
            (None, Some((undo_ref, files))) => (
                if *files == 1 {
                    "Restored 1 file".to_string()
                } else {
                    format!("Restored {files} files")
                },
                Some(undo_ref.clone()),
            ),
            (None, None) => return None,
        };
        let close = action_button("actions-notice-close", Icon::Close, true, theme)
            .tooltip(tooltip("Dismiss"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.actions.undo = None;
                this.actions.failure = None;
                cx.notify();
            }));
        let undo = undo.map(|undo_ref| {
            dialog::button("actions-undo", "Undo", dialog::ButtonKind::Secondary, theme).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.actions.undo = None;
                    cx.emit(ChatViewEvent::UndoRestore { undo_ref: undo_ref.clone() });
                    cx.notify();
                }),
            )
        });
        Some(
            div()
                .flex()
                .flex_none()
                .justify_center()
                .w_full()
                .px_6()
                .pb_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .w_full()
                        .max_w(px(super::COLUMN_WIDTH))
                        .px_4()
                        .py_2()
                        .rounded(px(RADIUS))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.border)
                        .text_size(px(TEXT_UI))
                        .child(icon(Icon::Rewind).size(px(15.)).text_color(theme.text_muted))
                        .child(div().flex_1().child(text))
                        .children(undo)
                        .child(close),
                )
                .into_any_element(),
        )
    }

    /// The round "↓" (or "New messages") button when scrolled up.
    pub(super) fn render_jump_button(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.following || self.rows.is_empty() || self.is_at_bottom() {
            return None;
        }
        let unseen = self.actions.unseen;
        let hover = theme.bg_hover;
        let button = div()
            .id("jump-to-bottom")
            .flex()
            .items_center()
            .gap(px(6.))
            .h(px(32.))
            .when(unseen, |b| b.px(px(12.)))
            .when(!unseen, |b| b.w(px(32.)).justify_center())
            .rounded(px(16.))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .shadow_md()
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .text_size(px(TEXT_META))
            .text_color(theme.text)
            .when(unseen, |b| b.child("New messages"))
            .child(icon(Icon::ArrowDown).size(px(15.)).text_color(theme.text_muted))
            .tooltip(tooltip("Scroll to the bottom"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.actions.unseen = false;
                this.scroll_to_bottom(cx);
            }));
        Some(
            div()
                .absolute()
                .bottom(px(12.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(button)
                .into_any_element(),
        )
    }

    /// Marks what arrived as seen once the view follows the bottom again.
    pub(super) fn sync_unseen(&mut self) {
        if self.following {
            self.actions.unseen = false;
        }
    }

    // ----- turns and find -----

    /// Scrolls to the previous (`-1`) or next (`1`) turn's message.
    pub(super) fn jump_turn(&mut self, step: isize, cx: &mut Context<Self>) {
        if self.spans.is_empty() {
            return;
        }
        let top_row = self.list_state.logical_scroll_top().item_ix;
        let top_item = self.rows.get(top_row).map_or(usize::MAX, |r| r.item);
        let current = self.span_at(top_item).unwrap_or(self.spans.len() - 1);
        let at_start = self.item_rows.get(self.spans[current].user_ix).copied() == Some(top_row);
        let target = match step {
            s if s < 0 && at_start => current.checked_sub(1),
            s if s < 0 => Some(current),
            _ => (current + 1 < self.spans.len()).then_some(current + 1),
        };
        let Some(target) = target else {
            if step > 0 {
                self.scroll_to_bottom(cx);
            }
            return;
        };
        self.scroll_to_item(self.spans[target].user_ix, cx);
    }

    fn scroll_to_item(&mut self, ix: usize, cx: &mut Context<Self>) {
        let row = self.item_rows.get(ix).copied().unwrap_or(0);
        self.following = false;
        self.list_state.scroll_to(ListOffset { item_ix: row, offset_in_item: px(0.) });
        cx.notify();
    }

    /// Ctrl+F: the find bar (focus it when open).
    pub(super) fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(find) = &self.actions.find {
            window.focus(&find.input.focus_handle(cx));
            return;
        }
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Find in chat", cx);
            input.set_max_lines(1, cx);
            input
        });
        let subscription =
            cx.subscribe_in(&input, window, |this, input, event, _, cx| match event {
                TextInputEvent::Changed => {
                    let query = input.read(cx).text().to_string();
                    let matches = find_matches(this.transcript.items(), &query);
                    if let Some(find) = this.actions.find.as_mut() {
                        find.matches = matches;
                        find.current = 0;
                    }
                    if let Some(&first) = this.actions.find.as_ref().and_then(|f| f.matches.first())
                    {
                        this.scroll_to_item(first, cx);
                    }
                    cx.notify();
                }
                TextInputEvent::Submit(_) => this.find_step(1, cx),
                _ => {}
            });
        window.focus(&input.focus_handle(cx));
        self.actions.find =
            Some(Find { input, matches: Vec::new(), current: 0, _subscription: subscription });
        cx.notify();
    }

    fn find_step(&mut self, step: isize, cx: &mut Context<Self>) {
        let Some(find) = self.actions.find.as_mut() else { return };
        if find.matches.is_empty() {
            return;
        }
        let n = find.matches.len() as isize;
        find.current = ((find.current as isize + step).rem_euclid(n)) as usize;
        let ix = find.matches[find.current];
        self.scroll_to_item(ix, cx);
    }

    /// The find bar, top right of the transcript.
    pub(super) fn render_find_bar(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let find = self.actions.find.as_ref()?;
        let has_query = !find.input.read(cx).text().trim().is_empty();
        let count = if !has_query {
            String::new()
        } else if find.matches.is_empty() {
            "No results".to_string()
        } else {
            format!("{} of {}", find.current + 1, find.matches.len())
        };
        Some(
            div()
                .absolute()
                .top(px(10.))
                .right(px(18.))
                .child(
                    div()
                        .id("find-bar")
                        .occlude()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .w(px(340.))
                        .pl(px(10.))
                        .pr(px(4.))
                        .py(px(4.))
                        .rounded(px(RADIUS))
                        .bg(theme.popover)
                        .border_1()
                        .border_color(theme.border)
                        .shadow_md()
                        .child(icon(Icon::Search).size(px(14.)).text_color(theme.text_faint))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(TEXT_UI))
                                .child(find.input.clone()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .px(px(4.))
                                .text_size(px(TEXT_META))
                                .text_color(theme.text_faint)
                                .child(count),
                        )
                        .child(
                            action_button("find-prev", Icon::ChevronUp, true, theme)
                                .tooltip(tooltip("Previous"))
                                .on_click(cx.listener(|this, _, _, cx| this.find_step(-1, cx))),
                        )
                        .child(
                            action_button("find-next", Icon::ChevronDown, true, theme)
                                .tooltip(tooltip("Next (Enter)"))
                                .on_click(cx.listener(|this, _, _, cx| this.find_step(1, cx))),
                        )
                        .child(
                            action_button("find-close", Icon::Close, true, theme)
                                .tooltip(tooltip("Close (Esc)"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.actions.find = None;
                                    this.focus_input(window, cx);
                                    cx.notify();
                                })),
                        ),
                )
                .into_any_element(),
        )
    }

    /// The found item to mark, if any.
    pub(super) fn find_current(&self) -> Option<usize> {
        let find = self.actions.find.as_ref()?;
        find.matches.get(find.current).copied()
    }

    // ----- smoke demos -----

    /// Pins the action row of the newest message open (smoke screenshots).
    pub(super) fn demo_actions(
        &mut self,
        demo: ActionsDemo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.actions.code = true;
        let Some((ix, id)) = self.last_user_message() else { return };
        match demo {
            ActionsDemo::Hover => self.actions.demo_pin = Some(id),
            ActionsDemo::RewindMenu => self.actions.menu = Some(id),
            ActionsDemo::Confirm => {
                self.open_confirm(&id, RewindChoice::Both, cx);
                self.set_code_preview(
                    &id,
                    Ok(vec![
                        CodeChange {
                            path: "src/hooks/session.rs".into(),
                            effect: CodeEffect::Revert,
                            added: Some(42),
                            removed: Some(7),
                        },
                        CodeChange {
                            path: "src/hooks/retry.rs".into(),
                            effect: CodeEffect::Delete,
                            added: Some(88),
                            removed: Some(0),
                        },
                        CodeChange {
                            path: "docs/hooks.md".into(),
                            effect: CodeEffect::Recreate,
                            added: Some(0),
                            removed: Some(12),
                        },
                    ]),
                    cx,
                );
                self.actions.demo_preview = true;
            }
            ActionsDemo::Edit => {
                if let Some(TranscriptItem::User(message)) =
                    self.transcript.items().get(ix).cloned()
                {
                    self.start_editing(ix, &message, window, cx);
                }
            }
            ActionsDemo::Assistant => {
                if let Some(span) = self.spans.last() {
                    let key = format!("a:{}", span.message_id);
                    self.actions.copied = Some((key, Instant::now() + Duration::from_secs(3600)));
                }
            }
        }
        cx.notify();
    }
}

/// Which message-action state a smoke screenshot shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionsDemo {
    /// The newest message's hover row.
    Hover,
    RewindMenu,
    /// The rewind confirm with a code preview.
    Confirm,
    /// The newest message in its edit box.
    Edit,
    /// The finished reply's actions (Copy, Retry, time).
    Assistant,
}

/// A 26 px square icon button for action rows.
fn action_button(
    id: impl Into<SharedString>,
    glyph: Icon,
    enabled: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let (hover, color) = (theme.bg_hover, theme.text_muted);
    div()
        .id(id.into())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(26.))
        .rounded(px(RADIUS_SM))
        .when(enabled, |b| b.cursor_pointer().hover(move |s| s.bg(hover)))
        .when(!enabled, |b| b.opacity(0.4))
        .child(icon(glyph).size(px(15.)).text_color(color))
}

/// The user's bubble (as in the transcript), right-aligned.
/// `narrow`: a narrow transcript, where the bubble may take more of the width.
fn bubble(text: AnyElement, theme: &Theme, size: f32, narrow: bool) -> impl IntoElement {
    div().flex().justify_end().w_full().child(
        div()
            .max_w(relative(if narrow { 0.9 } else { 0.7 }))
            .px_4()
            .py(px(10.))
            .rounded(px(18.))
            .bg(theme.user_bubble)
            .text_size(px(size))
            .line_height(relative(1.55))
            .child(text),
    )
}

/// The files a code restore changes, as in a diff summary.
fn file_list(changes: &[CodeChange], theme: &Theme) -> impl IntoElement {
    const SHOWN: usize = 8;
    let rows = changes.iter().take(SHOWN).map(|change| {
        let (label, color) = match change.effect {
            CodeEffect::Revert => (None, theme.text_muted),
            CodeEffect::Delete => (Some("will be deleted"), theme.danger),
            CodeEffect::Recreate => (Some("will come back"), theme.success),
        };
        let counts = match (change.added, change.removed) {
            (Some(a), Some(r)) => Some(format!("+{a} −{r}")),
            _ => Some("binary".to_string()),
        };
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(22.))
            .text_size(px(TEXT_META))
            .child(icon(Icon::File).size(px(13.)).text_color(theme.text_faint))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_color(theme.text)
                    .child(change.path.clone()),
            )
            .children(label.map(|l| div().text_color(color).child(l)))
            .children(counts.map(|c| div().text_color(theme.text_faint).child(c)))
    });
    let more = changes.len().saturating_sub(SHOWN);
    div()
        .flex()
        .flex_col()
        .px(px(10.))
        .py(px(6.))
        .rounded(px(RADIUS_SM))
        .bg(theme.bg)
        .border_1()
        .border_color(theme.border)
        .children(rows)
        .when(more > 0, |d| {
            d.child(
                div()
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_faint)
                    .font_weight(FontWeight::MEDIUM)
                    .child(format!("and {more} more")),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: i64 = 60_000;

    #[test]
    fn relative_times_read_like_claudes() {
        let now = 1_795_000_000_000;
        assert_eq!(relative_time(now - 10_000, now, 0), "just now");
        assert_eq!(relative_time(now, now - 5_000, 0), "just now");
        assert_eq!(relative_time(now - MIN, now, 0), "1 minute ago");
        assert_eq!(relative_time(now - 2 * MIN, now, 0), "2 minutes ago");
        assert_eq!(relative_time(now - 59 * MIN - 50_000, now, 0), "1 hour ago");
        assert_eq!(relative_time(now - 3 * 60 * MIN, now, 0), "3 hours ago");
        assert_eq!(relative_time(now - 26 * 60 * MIN, now, 0), "yesterday");
        assert_eq!(relative_time(now - 4 * 24 * 60 * MIN, now, 0), "4 days ago");
        assert!(
            relative_time(now - 40 * 24 * 60 * MIN, now, 0).chars().any(|c| c.is_ascii_digit())
        );
    }

    #[test]
    fn exact_times_name_the_day() {
        // 2026-11-28 21:43 UTC is a Saturday.
        let ms = chrono::NaiveDate::from_ymd_opt(2026, 11, 28)
            .unwrap()
            .and_hms_opt(21, 43, 0)
            .unwrap()
            .and_utc()
            .timestamp_millis();
        assert_eq!(exact_time(ms, 0), "Sat 28 Nov 2026, 21:43");
        assert_eq!(exact_time(ms, 3600), "Sat 28 Nov 2026, 22:43");
    }

    #[test]
    fn long_messages_collapse() {
        assert_eq!(collapsed("short"), ("short".to_string(), false));
        let long: String = (1..=20).map(|n| format!("line {n}\n")).collect();
        let (shown, cut) = collapsed(&long);
        assert!(cut);
        assert_eq!(shown.lines().count(), COLLAPSE_LINES);
        assert!(shown.ends_with('…'));
        let wide = "x".repeat(2000);
        assert!(collapsed(&wide).1);
    }

    #[test]
    fn find_matches_user_and_reply_text() {
        let t = crate::transcript::Transcript::from_events(&[
            AgentEvent::UserMessage {
                message_id: "u".into(),
                text: "Fix the Login".into(),
                files: vec![],
            },
            AgentEvent::MessageDone { message_id: "a".into(), text: "login fixed".into() },
            AgentEvent::MessageDone { message_id: "b".into(), text: "other".into() },
        ]);
        assert_eq!(find_matches(t.items(), "LOGIN"), vec![0, 1]);
        assert!(find_matches(t.items(), "  ").is_empty());
    }

    #[test]
    fn notices_attach_to_the_turn_they_happen_in() {
        let mut actions = MessageActions::default();
        let user = |id: &str| AgentEvent::UserMessage {
            message_id: id.into(),
            text: id.into(),
            files: vec![],
        };
        let status = |status| AgentEvent::Status { status };
        actions.observe(&user("u1"), Some(1));
        actions.observe(&status(ChatStatus::Running), Some(2));
        // Sent mid-turn: still u1's turn.
        actions.observe(&user("mid"), Some(3));
        actions.observe(&AgentEvent::TurnInterrupted, Some(4));
        actions.observe(&status(ChatStatus::Idle), Some(5));
        actions.observe(&user("u2"), Some(6));
        actions.observe(&AgentEvent::Compacted { trigger: None }, Some(7));
        assert_eq!(actions.notices.get("u1"), Some(&vec![TurnNotice::Interrupted]));
        assert_eq!(actions.notices.get("u2"), Some(&vec![TurnNotice::Compacted]));
        assert_eq!(actions.ended_at.get("u1"), Some(&5));
        // Each reply keeps the time it was written (the last part of it).
        actions.observe(
            &AgentEvent::MessageDelta { message_id: "a1".into(), text: "x".into() },
            Some(10),
        );
        actions.observe(
            &AgentEvent::MessageDone { message_id: "a1".into(), text: "x".into() },
            Some(12),
        );
        actions.observe(
            &AgentEvent::MessageDelta { message_id: "a2".into(), text: "y".into() },
            Some(40),
        );
        assert_eq!(actions.reply_at.get("a1"), Some(&12));
        assert_eq!(actions.reply_at.get("a2"), Some(&40));
        assert_eq!(actions.sent_at.get("mid"), Some(&3));
    }
}
