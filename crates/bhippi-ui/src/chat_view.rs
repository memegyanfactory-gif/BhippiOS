//! The chat column: header, virtualized transcript and composer.

mod picker;

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bhippi_protocol::{
    AgentEvent, ApprovalDecision, ChatStatus, ExhaustedReason, PermissionMode, PlanItem,
    PlanItemStatus, ToolKind,
};
use gpui::{
    Animation, AnimationExt, AnyElement, App, Context, Div, Entity, EventEmitter, FocusHandle,
    Focusable, FontWeight, HighlightStyle, Hsla, KeyBinding, ListAlignment, ListOffset, ListState,
    MouseButton, Pixels, ScrollHandle, SharedString, Stateful, StyledText, Subscription, Task,
    Transformation, Window, actions, div, font, list, percentage, prelude::*, px, relative,
};

use crate::activity::{self, Span, ToolSummary};
use crate::composer::{ComposerChoice, PickerState, ProviderOption, ProviderStatus};
use crate::icons::{Icon, icon};
use crate::markdown::{
    self, MarkdownStyle, StreamingMarkdown, render_markdown, render_markdown_block,
};
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::{
    BUTTON_H, FONT_UI, PANE_HEADER_H, RADIUS, RADIUS_LG, RADIUS_SM, TEXT_META, TEXT_UI, Theme,
    active_theme, mono_family, mono_font, ui_prefs,
};
use crate::transcript::{
    AccountChange, AccountNotice, Approval, ApprovalState, ErrorNotice, HandoffLink, HandoffReport,
    SubagentGroup, TaskInfo, TaskState, ToolCall, ToolState, Transcript, TranscriptItem,
};

const KEY_CONTEXT: &str = "BhippiChatView";
/// Width of the readable column inside the chat area.
const COLUMN_WIDTH: f32 = 640.;
/// Tool output beyond this many trailing lines is elided in expanded cards.
const TOOL_OUTPUT_LINES: usize = 40;

actions!(bhippi_chat_view, [Stop]);

/// Registers the chat view's key bindings (Escape stops a running agent; the
/// model picker's keys). Call after `text_input::init`.
/// The default key that stops a running agent.
pub const STOP_KEY: &str = "escape";

pub fn init(cx: &mut App) {
    bind_keys(cx, STOP_KEY);
}

/// The chat's keys, with `stop` (GPUI syntax) for Stop; an unreadable
/// `stop` falls back to Esc.
pub fn bind_keys(cx: &mut App, stop: &str) {
    let stop = if gpui::Keystroke::parse(stop).is_ok() { stop } else { STOP_KEY };
    cx.bind_keys([KeyBinding::new(stop, Stop, Some(KEY_CONTEXT))]);
    picker::init(cx);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatViewEvent {
    /// The user sent a message. The view does not add it to the transcript:
    /// the core echoes it back as `AgentEvent::UserMessage`.
    Send(String),
    Approve {
        approval_id: String,
        decision: ApprovalDecision,
    },
    /// The user pressed Stop (or Escape) while the agent was running.
    Interrupt,
    /// The pane's close button was pressed (only shown when the view is closable).
    Close,
    /// The user clicked inside the view; the host may focus its pane.
    Activated,
    /// The user picked a model in the composer's picker (`model: None` is
    /// the CLI's default). The view shows it at once; the host may correct
    /// it with `set_choice`.
    ChooseModel {
        agent_id: String,
        model: Option<String>,
        effort: Option<String>,
    },
    /// The user picked a permission mode from the composer's mode control.
    ChooseMode(PermissionMode),
    /// Install, sign in to, or update this provider.
    OpenProviderSetup {
        agent_id: String,
    },
    /// A handoff card was clicked: show the other chat.
    OpenChat {
        chat_id: String,
    },
    /// The composer's mic was pressed (only when the host turned it on with
    /// [`ChatView::set_mic`]).
    Mic,
    /// A subagent was clicked: show what it did.
    OpenTask {
        task_id: String,
    },
}

/// One row of the transcript list: a whole item, or one markdown block of a
/// live assistant message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Row {
    item: usize,
    block: Option<usize>,
}

pub struct ChatView {
    transcript: Transcript,
    chat_name: SharedString,
    project_name: SharedString,
    agent_name: SharedString,
    /// Git branch of the chat's worktree, shown in the header.
    branch: Option<SharedString>,
    /// Shows a close button in the header (for split panes).
    closable: bool,
    /// Marks the view as the focused pane with an accent line.
    highlighted: bool,
    /// The header row (title, project, branch). Hosts whose title bar
    /// already names the chat hide it.
    show_header: bool,
    /// A small host (the Orchestrator bubble): a one-line empty state, a
    /// composer without the attach button and the model and mode row.
    compact: bool,
    /// Bottom-left and bottom-right corner radii, so the background follows
    /// a rounded window frame.
    bottom_corners: (Pixels, Pixels),
    /// Top-left and top-right corner radii (inside a rounded surface).
    top_corners: (Pixels, Pixels),
    input: Entity<TextInput>,
    /// The transcript's list rows (see [`Row`]); the list is virtualized
    /// over these, so only rows on screen are laid out.
    list_state: ListState,
    rows: Vec<Row>,
    /// Index of each transcript item's first row.
    item_rows: Vec<usize>,
    /// Assistant messages that streamed in live; they are shown one
    /// markdown block per row, so a long reply growing at the bottom only
    /// lays out the blocks in view.
    split: HashSet<String>,
    /// Scrollbar drag in progress: where on the thumb it was grabbed (0–1).
    scrollbar_drag: Option<f32>,
    /// Keep the newest content in view; cleared when the user scrolls up.
    following: bool,
    user_scrolled: Rc<Cell<bool>>,
    /// Expanded thinking blocks, tool groups and tool cards, by key.
    expanded: HashSet<String>,
    /// Parsed markdown per assistant message; a streaming message re-parses
    /// only its unfinished tail.
    markdown: HashMap<String, StreamingMarkdown>,
    /// When each thinking block started and, once over, how long it took.
    /// Known only for blocks seen live.
    thinking_times: HashMap<String, (Instant, Option<Duration>)>,
    /// When the current turn started running.
    run_started: Option<Instant>,
    /// Redraws once a second while a turn runs, for the elapsed time.
    ticker: Option<Task<()>>,
    /// Providers, the current choice and the open picker's selection.
    picker: PickerState,
    picker_open: bool,
    mode_menu_open: bool,
    /// Highlighted row of the permission-mode menu.
    mode_highlight: usize,
    /// The picker's search box.
    search: Entity<TextInput>,
    picker_scroll: ScrollHandle,
    mode_focus: FocusHandle,
    /// The popover the current mouse-down closed from outside, if any.
    dismissed: Option<(picker::Popup, gpui::Point<gpui::Pixels>)>,
    /// The composer's mic: `None` while the host has no voice for it
    /// ("coming soon"), else whether it is listening.
    mic: Option<bool>,
    /// A view of what a subagent did: no composer.
    read_only: bool,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ChatViewEvent> for ChatView {}

impl Focusable for ChatView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl ChatView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Reply…", cx);
            input
        });
        let search = cx.new(|cx| {
            let mut search = TextInput::new(cx);
            search.set_placeholder("Search models…", cx);
            search.set_max_lines(1, cx);
            search
        });
        let subscriptions = vec![
            cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
                TextInputEvent::Submit(text) => this.send(text, window, cx),
                TextInputEvent::Changed => cx.notify(),
            }),
            cx.subscribe(&search, |this, _, event, cx| {
                if *event == TextInputEvent::Changed {
                    this.search_changed(cx);
                }
            }),
            cx.observe_window_appearance(window, |_, _, cx| cx.notify()),
        ];

        let list_state = ListState::new(0, ListAlignment::Top, px(1000.));
        let user_scrolled = Rc::new(Cell::new(false));
        let flag = user_scrolled.clone();
        list_state.set_scroll_handler(move |_, _, _| flag.set(true));

        Self {
            transcript: Transcript::default(),
            chat_name: SharedString::default(),
            project_name: SharedString::default(),
            agent_name: SharedString::default(),
            branch: None,
            closable: false,
            highlighted: false,
            show_header: true,
            compact: false,
            bottom_corners: (px(0.), px(0.)),
            top_corners: (px(0.), px(0.)),
            input,
            list_state,
            rows: Vec::new(),
            item_rows: Vec::new(),
            split: HashSet::new(),
            scrollbar_drag: None,
            following: true,
            user_scrolled,
            expanded: HashSet::new(),
            markdown: HashMap::new(),
            thinking_times: HashMap::new(),
            run_started: None,
            ticker: None,
            picker: PickerState::default(),
            picker_open: false,
            mode_menu_open: false,
            mode_highlight: 0,
            search,
            picker_scroll: ScrollHandle::new(),
            mode_focus: cx.focus_handle(),
            dismissed: None,
            mic: None,
            read_only: false,
            _subscriptions: subscriptions,
        }
    }

    /// The agent CLIs the composer's model picker offers.
    pub fn set_providers(&mut self, providers: Vec<ProviderOption>, cx: &mut Context<Self>) {
        self.picker.set_providers(providers);
        cx.notify();
    }

    /// The provider, model, effort and permission mode the composer shows.
    /// The model and mode controls appear once this is set.
    pub fn set_choice(&mut self, choice: ComposerChoice, cx: &mut Context<Self>) {
        self.picker.set_choice(choice);
        cx.notify();
    }

    /// The composer's current choice, if set.
    pub fn choice(&self) -> Option<&ComposerChoice> {
        self.picker.choice()
    }

    /// True once a chat has started: other providers are shown disabled
    /// ("Start a new chat to switch providers"); models stay changeable.
    pub fn set_provider_locked(&mut self, locked: bool, cx: &mut Context<Self>) {
        self.picker.set_locked(locked);
        cx.notify();
    }

    pub fn set_header(
        &mut self,
        chat_name: impl Into<SharedString>,
        project_name: impl Into<SharedString>,
        agent_name: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.chat_name = chat_name.into();
        self.project_name = project_name.into();
        self.agent_name = agent_name.into();
        cx.notify();
    }

    /// Shows or hides the header row. A host whose title bar already names
    /// the chat hides it; split panes show it to tell the chats apart.
    pub fn set_header_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.show_header != visible {
            self.show_header = visible;
            cx.notify();
        }
    }

    /// The compact look for a small host (see the field).
    /// Hides the composer (a subagent's steps, which cannot be replied to).
    pub fn set_read_only(&mut self, read_only: bool, cx: &mut Context<Self>) {
        self.read_only = read_only;
        cx.notify();
    }

    pub fn set_compact(&mut self, compact: bool, cx: &mut Context<Self>) {
        if self.compact != compact {
            self.compact = compact;
            cx.notify();
        }
    }

    /// Turns the composer's mic on (`Some(listening)`): pressing it emits
    /// [`ChatViewEvent::Mic`]. `None` shows it as coming soon.
    pub fn set_mic(&mut self, mic: Option<bool>, cx: &mut Context<Self>) {
        if self.mic != mic {
            self.mic = mic;
            cx.notify();
        }
    }

    /// Rounds the view's bottom corners to sit inside a rounded window frame.
    pub fn set_bottom_corners(&mut self, left: Pixels, right: Pixels, cx: &mut Context<Self>) {
        if self.bottom_corners != (left, right) {
            self.bottom_corners = (left, right);
            cx.notify();
        }
    }

    /// Rounds the view's top corners to sit inside the rounded working surface.
    pub fn set_top_corners(&mut self, left: Pixels, right: Pixels, cx: &mut Context<Self>) {
        if self.top_corners != (left, right) {
            self.top_corners = (left, right);
            cx.notify();
        }
    }

    /// Pane chrome for split layouts: a close button and a focus highlight.
    pub fn set_pane_chrome(&mut self, closable: bool, highlighted: bool, cx: &mut Context<Self>) {
        if (self.closable, self.highlighted) != (closable, highlighted) {
            self.closable = closable;
            self.highlighted = highlighted;
            cx.notify();
        }
    }

    pub fn set_branch(&mut self, branch: Option<SharedString>, cx: &mut Context<Self>) {
        if self.branch != branch {
            self.branch = branch;
            cx.notify();
        }
    }

    /// Replaces the transcript, e.g. when switching chats.
    pub fn load(&mut self, events: Vec<AgentEvent>, cx: &mut Context<Self>) {
        self.transcript = Transcript::from_events(&events);
        self.following = true;
        self.expanded.clear();
        self.markdown.clear();
        self.split.clear();
        self.rows.clear();
        self.item_rows.clear();
        self.rebuild_rows(0);
        self.list_state.reset(self.rows.len());
        self.thinking_times.clear();
        self.run_started = None;
        self.sync_ticker(cx);
        cx.notify();
    }

    /// Applies one live event.
    pub fn push(&mut self, event: &AgentEvent, cx: &mut Context<Self>) {
        let mut first = self.track_thinking(event).map(|ix| (ix, 0));
        if let AgentEvent::MessageDelta { message_id, .. } = event {
            self.split.insert(message_id.clone());
        }
        if let Some(changed) = self.transcript.apply(event) {
            // A live message only changes from its unfinished tail on.
            let blocks = self.update_split_markdown(changed).unwrap_or(0);
            // A tool call changes its group's summary line, drawn at the group's start.
            let changed = match activity::group_at(self.transcript.items(), changed) {
                Some(group) => (group.start, 0),
                None => (changed, blocks),
            };
            first = Some(first.map_or(changed, |ended| ended.min(changed)));
        }
        if let Some((item, block)) = first {
            self.remeasure_from(item, block);
        }
        if matches!(event, AgentEvent::UserMessage { .. }) {
            self.following = true;
        }
        if matches!(
            event,
            AgentEvent::Status { .. }
                | AgentEvent::TaskStarted { .. }
                | AgentEvent::TaskEnded { .. }
        ) {
            self.sync_ticker(cx);
        }
        cx.notify();
    }

    /// Times thinking blocks: one starts with its first delta and ends with
    /// the next event of another kind. Returns the index of a block that just
    /// ended, whose line changes from "Thinking…" to "Thought for Ns".
    fn track_thinking(&mut self, event: &AgentEvent) -> Option<usize> {
        match event {
            AgentEvent::ThinkingDelta { message_id, .. } => {
                self.thinking_times.entry(message_id.clone()).or_insert((Instant::now(), None));
                None
            }
            AgentEvent::Usage { .. } => None,
            _ => {
                let mut ended = Vec::new();
                for (id, (start, took)) in &mut self.thinking_times {
                    if took.is_none() {
                        *took = Some(start.elapsed());
                        ended.push(id.clone());
                    }
                }
                if ended.is_empty() {
                    return None;
                }
                self.transcript.items().iter().position(|item| {
                    matches!(item, TranscriptItem::Thinking(b) if ended.contains(&b.message_id))
                })
            }
        }
    }

    /// Starts or stops the once-a-second redraw that moves the elapsed time.
    fn sync_ticker(&mut self, cx: &mut Context<Self>) {
        let turn = matches!(self.transcript.status(), ChatStatus::Running | ChatStatus::Queued);
        // Subagents and background commands show live elapsed times too.
        let tasks = self.transcript.tasks().iter().any(|t| t.state == TaskState::Running);
        if turn || tasks {
            if turn {
                self.run_started.get_or_insert_with(Instant::now);
            } else {
                self.run_started = None;
            }
            if self.ticker.is_none() {
                self.ticker = Some(cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(Duration::from_secs(1)).await;
                        if this.update(cx, |_, cx| cx.notify()).is_err() {
                            break;
                        }
                    }
                }));
            }
        } else {
            self.run_started = None;
            self.ticker = None;
        }
    }

    /// Shows the start of the conversation and stops following new content.
    pub fn scroll_to_top(&mut self, cx: &mut Context<Self>) {
        self.following = false;
        self.list_state.scroll_to(ListOffset { item_ix: 0, offset_in_item: px(0.) });
        cx.notify();
    }

    /// Scrolls the transcript by `distance` (negative is up) and stops
    /// following new content.
    pub fn scroll_by(&mut self, distance: Pixels, cx: &mut Context<Self>) {
        self.following = false;
        self.list_state.scroll_by(distance);
        cx.notify();
    }

    /// Jumps to the newest content and keeps following it.
    pub fn scroll_to_bottom(&mut self, cx: &mut Context<Self>) {
        self.following = true;
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.load(Vec::new(), cx);
    }

    pub fn transcript(&self) -> &Transcript {
        &self.transcript
    }

    pub fn input(&self) -> &Entity<TextInput> {
        &self.input
    }

    pub fn focus_input(&self, window: &mut Window, cx: &App) {
        window.focus(&self.input.focus_handle(cx));
    }

    /// Expands (or collapses) every thinking block, tool group and tool card.
    pub fn set_all_expanded(&mut self, expanded: bool, cx: &mut Context<Self>) {
        self.expanded.clear();
        if expanded {
            let items = self.transcript.items();
            let mut keys: Vec<String> = items.iter().filter_map(expand_key).collect();
            keys.extend(
                activity::tool_groups(items)
                    .into_iter()
                    .filter_map(|group| group_key(items, group.start)),
            );
            self.expanded.extend(keys);
        }
        self.list_state.reset(self.rows.len());
        cx.notify();
    }

    fn send(&mut self, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        let text = text.trim();
        if text.is_empty()
            || matches!(self.transcript.status(), ChatStatus::Running | ChatStatus::Queued)
        {
            return;
        }
        cx.emit(ChatViewEvent::Send(text.to_string()));
        self.input.update(cx, |input, cx| input.clear(cx));
        self.following = true;
        cx.notify();
    }

    fn stop(&mut self, _: &Stop, _: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.transcript.status(), ChatStatus::Running | ChatStatus::Queued) {
            cx.emit(ChatViewEvent::Interrupt);
        } else {
            cx.propagate();
        }
    }

    /// Answers an approval as if its button was clicked: records the decision
    /// and emits `Approve`. Does nothing for unknown or answered approvals.
    pub fn resolve_approval(
        &mut self,
        approval_id: &str,
        decision: ApprovalDecision,
        cx: &mut Context<Self>,
    ) {
        if let Some(ix) = self.transcript.resolve_approval(approval_id, decision) {
            self.remeasure_from(ix, 0);
            cx.emit(ChatViewEvent::Approve { approval_id: approval_id.to_string(), decision });
        }
        cx.notify();
    }

    fn toggle(&mut self, key: &str, ix: usize, cx: &mut Context<Self>) {
        if !self.expanded.remove(key) {
            self.expanded.insert(key.to_string());
        }
        self.remeasure_from(ix, 0);
        cx.notify();
    }

    /// Re-parses a live (split) assistant message at item `ix`. Returns the
    /// first of its blocks that may have changed.
    fn update_split_markdown(&mut self, ix: usize) -> Option<usize> {
        let Some(TranscriptItem::Assistant(message)) = self.transcript.items().get(ix) else {
            return None;
        };
        if !self.split.contains(&message.message_id) {
            return None;
        }
        let parsed = self.markdown.entry(message.message_id.clone()).or_default();
        Some(parsed.update(&message.text, message.done).unwrap_or(parsed.block_count()))
    }

    /// How many list rows item `ix` takes: one per markdown block for a live
    /// assistant message, else one.
    fn row_count(&self, ix: usize) -> usize {
        match self.transcript.items().get(ix) {
            Some(TranscriptItem::Assistant(message))
                if self.split.contains(&message.message_id) =>
            {
                self.markdown.get(&message.message_id).map_or(1, |m| m.block_count().max(1))
            }
            _ => 1,
        }
    }

    /// Rebuilds the rows of items `first..` (rows before them stay).
    fn rebuild_rows(&mut self, first: usize) {
        let first = first.min(self.item_rows.len());
        let start = self.item_rows.get(first).copied().unwrap_or(self.rows.len());
        self.rows.truncate(start);
        self.item_rows.truncate(first);
        for item in first..self.transcript.len() {
            self.item_rows.push(self.rows.len());
            let split = self.is_split(item);
            for block in 0..self.row_count(item) {
                self.rows.push(Row { item, block: split.then_some(block) });
            }
        }
    }

    fn is_split(&self, ix: usize) -> bool {
        matches!(self.transcript.items().get(ix),
            Some(TranscriptItem::Assistant(message)) if self.split.contains(&message.message_id))
    }

    /// Tells the list that everything from item `item`'s block `block` on
    /// changed, without moving the user's scroll position.
    fn remeasure_from(&mut self, item: usize, block: usize) {
        let old_len = self.rows.len();
        let old_item_rows = self.item_rows.len();
        let start = self.item_rows.get(item).copied().unwrap_or(old_len);
        let old_count = if item < old_item_rows {
            self.item_rows.get(item + 1).copied().unwrap_or(old_len) - start
        } else {
            0
        };
        self.rebuild_rows(item);
        let new_len = self.rows.len();
        let first = (start + block.min(old_count)).min(old_len).min(new_len);
        let saved = self.list_state.logical_scroll_top();
        self.list_state.splice(first..old_len, new_len - first);
        if !self.following {
            self.list_state.scroll_to(saved);
        }
    }

    fn is_at_bottom(&self) -> bool {
        let max = self.list_state.max_offset_for_scrollbar().height;
        let current = -self.list_state.scroll_px_offset_for_scrollbar().y;
        current >= max - px(4.)
    }
}

/// Where the scrollbar's thumb sits, from the list's last layout. Positions
/// count rows (with the share of the top row scrolled past), because a long
/// chat's off-screen rows are never measured.
#[derive(Debug, Clone, Copy, PartialEq)]
struct ScrollbarMetrics {
    /// Top of the track in window coordinates, and its height.
    track_top: f32,
    track: f32,
    thumb_top: f32,
    thumb: f32,
    /// Rows that can be scrolled past (all rows minus the ones in view).
    scrollable: f32,
}

const MIN_THUMB: f32 = 28.;

// The transcript's scrollbar.
impl ChatView {
    fn scrollbar_metrics(&self) -> Option<ScrollbarMetrics> {
        let count = self.rows.len();
        let viewport = self.list_state.viewport_bounds();
        let track = f32::from(viewport.size.height);
        if count == 0 || track <= MIN_THUMB {
            return None;
        }
        let (view_top, view_bottom) = (viewport.top(), viewport.bottom());
        let top = self.list_state.logical_scroll_top();
        let mut visible = 0.;
        let mut first_frac = 0.;
        for ix in top.item_ix..count.min(top.item_ix + 400) {
            let Some(bounds) = self.list_state.bounds_for_item(ix) else { break };
            if bounds.top() >= view_bottom {
                break;
            }
            let height = f32::from(bounds.size.height);
            if height <= 0. {
                continue;
            }
            let shown = f32::from(bounds.bottom().min(view_bottom) - bounds.top().max(view_top));
            visible += (shown / height).clamp(0., 1.);
            if ix == top.item_ix {
                first_frac = (f32::from(top.offset_in_item) / height).clamp(0., 1.);
            }
        }
        let scrollable = count as f32 - visible;
        if visible <= 0. || scrollable <= 0.01 {
            return None;
        }
        let thumb = (track * visible / count as f32).clamp(MIN_THUMB, track);
        let at = ((top.item_ix as f32 + first_frac) / scrollable).clamp(0., 1.);
        Some(ScrollbarMetrics {
            track_top: f32::from(view_top),
            track,
            thumb_top: (track - thumb) * at,
            thumb,
            scrollable,
        })
    }

    fn render_scrollbar(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let metrics = self.scrollbar_metrics()?;
        let dragging = self.scrollbar_drag.is_some();
        let color: Hsla = theme.text_faint.into();
        let entity = cx.entity().downgrade();
        let thumb = div()
            .absolute()
            .top(px(metrics.thumb_top))
            .right(px(2.))
            .w(px(6.))
            .h(px(metrics.thumb))
            .rounded_full()
            .bg(color.opacity(if dragging { 0.75 } else { 0.3 }))
            .group_hover("transcript", move |s| {
                s.bg(color.opacity(if dragging { 0.75 } else { 0.5 }))
            });
        Some(
            div()
                .id("transcript-scrollbar")
                .absolute()
                .top_0()
                .bottom_0()
                .right_0()
                .w(px(12.))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.scrollbar_press(f32::from(event.position.y), cx);
                    }),
                )
                .child(thumb)
                // While dragging, follow the mouse anywhere in the window.
                .when(dragging, |bar| {
                    bar.child(
                        gpui::canvas(
                            |_, _, _| {},
                            move |_, _, window, _| {
                                let moved = entity.clone();
                                window.on_mouse_event(
                                    move |event: &gpui::MouseMoveEvent, phase, _, cx| {
                                        if phase == gpui::DispatchPhase::Bubble {
                                            let y = f32::from(event.position.y);
                                            moved
                                                .update(cx, |this, cx| {
                                                    this.scrollbar_drag_to(y, cx)
                                                })
                                                .ok();
                                        }
                                    },
                                );
                                let released = entity.clone();
                                window.on_mouse_event(
                                    move |_: &gpui::MouseUpEvent, phase, _, cx| {
                                        if phase == gpui::DispatchPhase::Bubble {
                                            released
                                                .update(cx, |this, cx| {
                                                    this.scrollbar_drag = None;
                                                    this.user_scrolled.set(true);
                                                    cx.notify();
                                                })
                                                .ok();
                                        }
                                    },
                                );
                            },
                        )
                        .absolute()
                        .size_0(),
                    )
                })
                .into_any_element(),
        )
    }

    /// A press on the scrollbar: grabs the thumb, or jumps there and grabs it.
    fn scrollbar_press(&mut self, y: f32, cx: &mut Context<Self>) {
        let Some(metrics) = self.scrollbar_metrics() else { return };
        let local = y - metrics.track_top;
        let on_thumb = (metrics.thumb_top..=metrics.thumb_top + metrics.thumb).contains(&local);
        let grab = if on_thumb { local - metrics.thumb_top } else { metrics.thumb / 2. };
        self.scrollbar_drag = Some(grab);
        if !on_thumb {
            self.scrollbar_drag_to(y, cx);
        }
        cx.notify();
    }

    fn scrollbar_drag_to(&mut self, y: f32, cx: &mut Context<Self>) {
        let (Some(grab), Some(metrics)) = (self.scrollbar_drag, self.scrollbar_metrics()) else {
            return;
        };
        let room = (metrics.track - metrics.thumb).max(1.);
        let at = ((y - metrics.track_top - grab) / room).clamp(0., 1.);
        let position = at * metrics.scrollable;
        let item_ix = (position.floor() as usize).min(self.rows.len().saturating_sub(1));
        let height =
            self.list_state.bounds_for_item(item_ix).map_or(0., |b| f32::from(b.size.height));
        let offset_in_item = px(height * (position - item_ix as f32).clamp(0., 1.));
        self.list_state.scroll_to(ListOffset { item_ix, offset_in_item });
        self.following = at >= 0.999;
        cx.notify();
    }
}

fn expand_key(item: &TranscriptItem) -> Option<String> {
    match item {
        TranscriptItem::Thinking(block) => Some(format!("thinking:{}", block.message_id)),
        TranscriptItem::Tool(tool) => Some(format!("tool:{}", tool.tool_call_id)),
        _ => None,
    }
}

/// The key that opens the tool group starting at `start`.
fn group_key(items: &[TranscriptItem], start: usize) -> Option<String> {
    match items.get(start) {
        Some(TranscriptItem::Tool(tool)) => Some(format!("group:{}", tool.tool_call_id)),
        _ => None,
    }
}

impl Render for ChatView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        if self.user_scrolled.take() {
            self.following = self.is_at_bottom();
        }
        // From the last layout, before following moves the scroll position.
        let scrollbar = self.render_scrollbar(&theme, cx);
        if self.following {
            self.list_state
                .scroll_to(ListOffset { item_ix: self.rows.len(), offset_in_item: px(0.) });
        }

        let body = if self.transcript.is_empty() {
            self.render_empty(&theme, cx).into_any_element()
        } else {
            div()
                .id("transcript")
                .group("transcript")
                .relative()
                .flex()
                .flex_col()
                .flex_1()
                .w_full()
                .min_h_0()
                .child(
                    list(
                        self.list_state.clone(),
                        cx.processor(|this, ix: usize, window, cx| {
                            this.render_item(ix, window, cx)
                        }),
                    )
                    .flex_1()
                    .w_full()
                    .min_h_0(),
                )
                .children(scrollbar)
                .into_any_element()
        };
        let (bottom_left, bottom_right) = self.bottom_corners;
        let (top_left, top_right) = self.top_corners;

        div()
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(Self::stop))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.dismissed = None;
                    cx.emit(ChatViewEvent::Activated)
                }),
            )
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .bg(theme.bg)
            .rounded_tl(top_left)
            .rounded_tr(top_right)
            .rounded_bl(bottom_left)
            .rounded_br(bottom_right)
            .text_color(theme.text)
            .font_family(FONT_UI)
            .text_size(px(14.))
            .when(self.show_header, |view| view.child(self.render_header(&theme, window, cx)))
            .child(body)
            .children(self.render_working(&theme))
            .when(!self.read_only, |view| {
                view.children(self.render_provider_notice(&theme, cx))
                    .child(self.render_composer(&theme, window, cx))
            })
    }
}

// Header, empty state, working line and composer.
impl ChatView {
    fn render_header(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let status = self.transcript.status();
        let name =
            if self.chat_name.is_empty() { "New chat".into() } else { self.chat_name.clone() };
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .h(px(PANE_HEADER_H))
            .pl_4()
            .pr_2()
            .border_b_1()
            .border_color(theme.border)
            // The focused split pane: a 2 px accent line along the top.
            .when(self.highlighted, |header| {
                header.child(div().absolute().top_0().left_0().right_0().h(px(2.)).bg(theme.accent))
            })
            .child(
                div()
                    .flex_none()
                    .max_w(px(260.))
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name),
            )
            .when(!self.project_name.is_empty(), |header| {
                header.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(TEXT_UI))
                        .text_color(theme.text_faint)
                        .child(self.project_name.clone()),
                )
            })
            .when_some(self.branch.clone(), |header, branch| {
                header.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap_1()
                        .max_w(px(180.))
                        .text_color(theme.text_faint)
                        .child(icon(Icon::Branch).size(px(13.)).text_color(theme.text_faint))
                        .child(
                            div()
                                .truncate()
                                .font_family(mono_family(cx))
                                .text_size(px(TEXT_META))
                                .child(branch),
                        ),
                )
            })
            .child(div().flex_1())
            .when(status != ChatStatus::Idle, |header| {
                header.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap_1p5()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_muted)
                        .child(crate::status::dot(
                            crate::status::Dot::of(status, false),
                            7.,
                            true,
                            theme,
                            window,
                            cx,
                        ))
                        .child(status.label()),
                )
            })
            .when(!self.agent_name.is_empty(), |header| {
                header.child(
                    div()
                        .flex_none()
                        .max_w(px(200.))
                        .truncate()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_faint)
                        .child(self.agent_name.clone()),
                )
            })
            .when(self.closable, |header| {
                let close = crate::focus::tab_stop(
                    crate::kit::icon_button("close-pane", Icon::Close, false, theme),
                    theme.focus_ring,
                );
                header.child(close.on_click(cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                    cx.emit(ChatViewEvent::Close);
                })))
            })
    }

    fn render_empty(&self, theme: &Theme, cx: &App) -> AnyElement {
        if self.compact {
            return div()
                .flex()
                .flex_1()
                .min_h_0()
                .items_center()
                .justify_center()
                .px_4()
                .text_size(px(TEXT_UI))
                .text_color(theme.text_muted)
                .child("Ask anything, or talk with the mic.")
                .into_any_element();
        }
        let title =
            if self.chat_name.is_empty() { "New chat".into() } else { self.chat_name.clone() };
        let hint = if ui_prefs(cx).ctrl_enter_sends {
            "Send a message to start. Ctrl+Enter sends, Enter adds a line."
        } else {
            "Send a message to start. Enter sends, Shift+Enter adds a line."
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .gap_2()
            .px_6()
            .child(div().text_size(px(24.)).font_weight(FontWeight::MEDIUM).child(title))
            .child(div().text_size(px(14.)).text_color(theme.text_muted).child(hint))
            .into_any_element()
    }

    /// The chat's agent cannot run: not installed, signed out, or broken.
    /// Says so above the composer with the action that fixes it.
    fn render_provider_notice(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let choice = self.picker.choice()?;
        let provider = self.picker.providers().iter().find(|p| p.id == choice.agent_id)?;
        let (message, action) = provider_notice(provider)?;
        let agent_id = provider.id.to_string();
        let hover = theme.bg_hover;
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
                        .max_w(px(COLUMN_WIDTH))
                        .px_4()
                        .py_2p5()
                        .rounded(px(RADIUS_LG))
                        .bg(theme.warn_soft)
                        .border_1()
                        .border_color(theme.border)
                        .text_size(px(TEXT_UI))
                        .child(icon(Icon::Info).size(px(16.)).text_color(theme.warn))
                        .child(div().flex_1().min_w_0().child(message))
                        .child(
                            div()
                                .id("provider-notice-action")
                                .flex_none()
                                .px_3()
                                .py_1()
                                .rounded(px(RADIUS_SM))
                                .bg(theme.bg_raised)
                                .border_1()
                                .border_color(theme.border)
                                .font_weight(FontWeight::MEDIUM)
                                .cursor_pointer()
                                .hover(move |s| s.bg(hover))
                                .child(action)
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.emit(ChatViewEvent::OpenProviderSetup {
                                        agent_id: agent_id.clone(),
                                    });
                                })),
                        ),
                )
                .into_any_element(),
        )
    }

    /// "• • •  6m 17s · 130.1K tokens ›" while a turn runs.
    fn render_working(&self, theme: &Theme) -> Option<impl IntoElement> {
        let text = match self.transcript.status() {
            ChatStatus::Queued => "Queued · waiting for a free slot".to_string(),
            ChatStatus::Running => {
                let seconds = self.run_started.map_or(0, |t| t.elapsed().as_secs());
                let mut parts = vec![elapsed_label(seconds)];
                if let Some(tokens) = self.transcript.usage().and_then(|u| u.total_tokens()) {
                    parts.push(format!("{} tokens", compact_number(tokens)));
                }
                parts.join(" · ")
            }
            _ => return None,
        };
        Some(
            div().flex().flex_none().justify_center().w_full().px_6().pt_1().pb_2().child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .w_full()
                    .max_w(px(COLUMN_WIDTH))
                    .text_size(px(TEXT_UI))
                    .text_color(theme.text_muted)
                    .child(working_dots(theme))
                    .child(text)
                    .child(icon(Icon::ChevronRight).size(px(14.)).text_color(theme.text_faint)),
            ),
        )
    }

    fn render_composer(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let running = matches!(self.transcript.status(), ChatStatus::Running | ChatStatus::Queued);
        let input = self.input.read(cx);
        let has_text = !input.text().trim().is_empty();
        let focused = input.focus_handle(cx).is_focused(window);

        let button = if running {
            send_button("stop", Icon::Stop, theme, true)
                .on_click(cx.listener(|this, _, window, cx| this.stop(&Stop, window, cx)))
        } else if has_text {
            send_button("send", Icon::ArrowUp, theme, true).on_click(cx.listener(
                |this, _, window, cx| {
                    let text = this.input.read(cx).text().to_string();
                    this.send(&text, window, cx);
                },
            ))
        } else {
            send_button("send", Icon::ArrowUp, theme, false)
        };

        let compact = self.compact;
        let controls = if compact { None } else { self.render_chips(theme, cx) };
        let popover = self.render_popover(theme, window, cx);

        div()
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .w_full()
            .when(!compact, |d| d.px_6().pt_1().pb_2())
            .when(compact, |d| d.px_2().pb_2())
            .child(
                div()
                    .id("composer")
                    .relative()
                    .flex()
                    .items_end()
                    .gap_1()
                    .w_full()
                    .max_w(px(COLUMN_WIDTH))
                    .min_h(px(if compact { 44. } else { 52. }))
                    .p(px(if compact { 5. } else { 9. }))
                    .rounded(px(if compact { 12. } else { 14. }))
                    .bg(theme.bg_raised)
                    .border_1()
                    // A visible edge (3:1 against the window) while typing.
                    .border_color(if focused {
                        Hsla::from(theme.text_faint).opacity(0.7)
                    } else {
                        theme.border.into()
                    })
                    .cursor_text()
                    .on_click(cx.listener(|this, _, window, cx| this.focus_input(window, cx)))
                    .when(!compact, |row| {
                        row.child(
                            crate::kit::icon_button("attach", Icon::Plus, false, theme)
                                .size(px(32.))
                                .rounded(px(9.))
                                .tooltip(crate::kit::tooltip("Attach files (coming soon)")),
                        )
                    })
                    .child(div().flex_1().min_w_0().py(px(5.)).px_1().child(self.input.clone()))
                    .child(match self.mic {
                        None => crate::kit::icon_button("dictate", Icon::Mic, false, theme)
                            .size(px(32.))
                            .rounded(px(9.))
                            .tooltip(crate::kit::tooltip("Dictation (coming soon)")),
                        Some(listening) => crate::focus::tab_stop(
                            crate::kit::icon_button(
                                "dictate",
                                if listening { Icon::Stop } else { Icon::Mic },
                                false,
                                theme,
                            ),
                            theme.focus_ring,
                        )
                        .size(px(32.))
                        .rounded(px(9.))
                        .when(listening, |b| b.bg(Hsla::from(theme.danger).opacity(0.25)))
                        .tooltip(crate::kit::tooltip(if listening {
                            "Stop listening and send"
                        } else {
                            "Talk to the Orchestrator"
                        }))
                        .on_click(cx.listener(|_, _, _, cx| {
                            cx.stop_propagation();
                            cx.emit(ChatViewEvent::Mic);
                        })),
                    })
                    .child(button)
                    .children(popover),
            )
            .children(controls)
    }
}

// Transcript rows.
impl ChatView {
    fn render_item(
        &mut self,
        row_ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = active_theme(window, cx);
        let last_row = row_ix + 1 == self.rows.len();
        let running = self.transcript.status() == ChatStatus::Running;
        let Some(Row { item: ix, block }) = self.rows.get(row_ix).copied() else {
            return div().into_any_element();
        };
        let Some(item) = self.transcript.items().get(ix) else {
            return div().into_any_element();
        };
        let mut top = if ix == 0 { 28. } else { 16. };
        let content = match item {
            // One block of a live message.
            TranscriptItem::Assistant(message) if block.is_some() => {
                let block = block.unwrap_or(0);
                if block > 0 {
                    top = markdown::BLOCK_GAP;
                }
                let style = MarkdownStyle {
                    theme,
                    font: font(FONT_UI),
                    mono: mono_font(cx),
                    font_size: px(ui_prefs(cx).chat_text_size),
                    code_font_size: px(ui_prefs(cx).chat_text_size - 2.),
                    line_height: 1.55,
                };
                let id = format!("md-{}", message.message_id);
                match self.markdown.get(&message.message_id).and_then(|m| m.block(block)) {
                    Some(parsed) => {
                        render_markdown_block(&id, block, parsed, &style).into_any_element()
                    }
                    None => return div().into_any_element(),
                }
            }
            TranscriptItem::User(message) => {
                if message.text.is_empty() {
                    return div().into_any_element();
                }
                match &message.brief_from {
                    // A handoff brief: a formatted card, not a bubble.
                    Some(from) => {
                        let key = format!("brief:{}", message.message_id);
                        let parsed = self.markdown.entry(key.clone()).or_default();
                        parsed.update(&message.text, true);
                        let style = MarkdownStyle {
                            theme,
                            font: font(FONT_UI),
                            mono: mono_font(cx),
                            font_size: px(ui_prefs(cx).chat_text_size - 1.),
                            code_font_size: px(ui_prefs(cx).chat_text_size - 3.),
                            line_height: 1.5,
                        };
                        let body = render_markdown(&format!("md-{key}"), parsed.blocks(), &style);
                        brief_card(from, body, &theme).into_any_element()
                    }
                    None => user_bubble(&message.text, &theme, ui_prefs(cx).chat_text_size)
                        .into_any_element(),
                }
            }
            TranscriptItem::Assistant(message) => {
                if message.text.trim().is_empty() {
                    return div().into_any_element();
                }
                let id = format!("md-{}", message.message_id);
                if !self.markdown.contains_key(&message.message_id) {
                    self.markdown.insert(message.message_id.clone(), StreamingMarkdown::default());
                }
                let Some(parsed) = self.markdown.get_mut(&message.message_id) else {
                    return div().into_any_element();
                };
                parsed.update(&message.text, message.done);
                let style = MarkdownStyle {
                    theme,
                    font: font(FONT_UI),
                    mono: mono_font(cx),
                    font_size: px(ui_prefs(cx).chat_text_size),
                    code_font_size: px(ui_prefs(cx).chat_text_size - 2.),
                    line_height: 1.55,
                };
                render_markdown(&id, parsed.blocks(), &style).into_any_element()
            }
            TranscriptItem::Thinking(block) => {
                let key = format!("thinking:{}", block.message_id);
                let open = self.expanded.contains(&key);
                let label = match self.thinking_times.get(&block.message_id) {
                    Some((_, None)) if running => "Thinking…".to_string(),
                    Some((_, Some(took))) => format!("Thought for {}s", took.as_secs().max(1)),
                    _ => "Thinking".to_string(),
                };
                let text = block.text.clone();
                disclosure(&format!("think-{}", block.message_id), &label, open, &theme)
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle(&key, ix, cx)))
                    .map(|header| {
                        let mut column = div().flex().flex_col().child(header);
                        if open {
                            column = column.child(
                                div()
                                    .mt_2()
                                    .pl_3()
                                    .border_l_2()
                                    .border_color(theme.border)
                                    .text_size(px(14.))
                                    .line_height(relative(1.55))
                                    .text_color(theme.text_muted)
                                    .child(text),
                            );
                        }
                        column
                    })
                    .into_any_element()
            }
            TranscriptItem::Tool(tool) => {
                let items = self.transcript.items();
                let group = activity::group_at(items, ix)
                    .unwrap_or(activity::ToolGroup { start: ix, end: ix + 1 });
                let group_key = group_key(items, group.start).unwrap_or_default();
                let group_open = self.expanded.contains(&group_key);
                let card_key = format!("tool:{}", tool.tool_call_id);
                let card_open = self.expanded.contains(&card_key);
                let mono = mono_font(cx);
                let card = group_open.then(|| {
                    let on_click =
                        cx.listener(move |this, _, _, cx| this.toggle(&card_key, ix, cx));
                    tool_card(tool, card_open, &theme, &mono, on_click)
                });
                if ix == group.start {
                    let summary = activity::summarize(
                        items[group.start..group.end].iter().filter_map(|item| match item {
                            TranscriptItem::Tool(tool) => Some(tool),
                            _ => None,
                        }),
                    );
                    let line = tool_line(&summary, &group_key, group_open, &theme).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.toggle(&group_key, ix, cx);
                        }),
                    );
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(line)
                        .children(card)
                        .into_any_element()
                } else {
                    let Some(card) = card else {
                        return div().into_any_element();
                    };
                    top = 6.;
                    card.into_any_element()
                }
            }
            TranscriptItem::Approval(approval) => {
                approval_card(approval, &theme, cx).into_any_element()
            }
            TranscriptItem::Plan(items) => {
                if items.is_empty() {
                    return div().into_any_element();
                }
                plan_card(items, running, &theme).into_any_element()
            }
            TranscriptItem::Error(error) => error_notice(error, &theme).into_any_element(),
            TranscriptItem::AccountNotice(notice) => {
                account_notice(notice, &theme).into_any_element()
            }
            TranscriptItem::AccountChange(change) => {
                account_change(change, &theme).into_any_element()
            }
            TranscriptItem::Handoff(link) => {
                let chat_id = link.chat_id.clone();
                handoff_card(link, ix, &theme)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(ChatViewEvent::OpenChat { chat_id: chat_id.clone() });
                    }))
                    .into_any_element()
            }
            TranscriptItem::HandoffReport(report) => {
                let chat_id = report.chat_id.clone();
                report_card(report, ix, &theme)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(ChatViewEvent::OpenChat { chat_id: chat_id.clone() });
                    }))
                    .into_any_element()
            }
            TranscriptItem::Subagents(group) => self.render_subagents(group, ix, &theme, cx),
        };

        div()
            .flex()
            .justify_center()
            .w_full()
            .px_6()
            .pt(px(top))
            .when(last_row, |row| row.pb(px(24.)))
            .child(div().w_full().max_w(px(COLUMN_WIDTH)).min_w_0().child(content))
            .into_any_element()
    }
}

impl ChatView {
    /// "2 subagents working ›" and, under it, one row per subagent on a
    /// rail of status dots (amber running, green done, red failed).
    fn render_subagents(
        &self,
        group: &SubagentGroup,
        ix: usize,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tasks: Vec<&TaskInfo> =
            group.task_ids.iter().filter_map(|id| self.transcript.task(id)).collect();
        if tasks.is_empty() {
            return div().into_any_element();
        }
        let now = bhippi_protocol::now_ms();
        let running = tasks.iter().filter(|t| t.state == TaskState::Running).count();
        let failed = tasks.iter().filter(|t| t.state == TaskState::Failed).count();
        let noun = if tasks.len() == 1 { "subagent" } else { "subagents" };
        let label = if running > 0 {
            format!("{running} {} working", if running == 1 { "subagent" } else { "subagents" })
        } else {
            format!("{} {noun} finished", tasks.len())
        };
        let hidden_key = format!("subagents-hidden:{}", group.task_ids[0]);
        let hidden = self.expanded.contains(&hidden_key);
        let (accent, tint) = (theme.accent, gpui::Rgba { a: 0.14, ..theme.accent });
        let header_id = SharedString::from(format!("subagents-{}", group.task_ids[0]));
        let header = div()
            .id(header_id.clone())
            .group(header_id.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .px(px(6.))
            .py(px(1.))
            .ml(px(-6.))
            .rounded(px(RADIUS_SM))
            .text_size(px(14.))
            .text_color(theme.text_muted)
            .cursor_pointer()
            .hover(move |s| s.bg(tint).text_color(accent))
            .child(label)
            .when(failed > 0 && running == 0, |h| {
                h.child(div().text_color(theme.danger).child(format!("· {failed} failed")))
            })
            .child(
                chevron(!hidden, theme.text_faint)
                    .group_hover(header_id, move |s| s.text_color(accent)),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.toggle(&hidden_key, ix, cx)));

        let last = tasks.len() - 1;
        let rail_color = gpui::Rgba { a: 0.45, ..theme.text_faint };
        let rows = tasks.iter().enumerate().map(|(i, task)| {
            let color = task_color(task.state, theme);
            let (files, added, removed) = task.changes();
            let elapsed = task.elapsed_ms(now).map(|ms| elapsed_label(ms / 1000));
            let task_id = task.task_id.clone();
            let hover = theme.bg_hover;
            let rail = div()
                .relative()
                .flex()
                .flex_none()
                .justify_center()
                .items_center()
                .w(px(12.))
                .h_full()
                .when(i > 0, |r| {
                    r.child(div().absolute().top_0().h(px(12.)).w(px(1.)).bg(rail_color))
                })
                .when(i < last, |r| {
                    r.child(div().absolute().bottom_0().h(px(12.)).w(px(1.)).bg(rail_color))
                })
                .child(div().size(px(8.)).rounded_full().bg(color));
            div()
                .id(SharedString::from(format!("subagent-{}", task.task_id)))
                .flex()
                .items_center()
                .gap_2()
                .h(px(32.))
                .px_2()
                .ml(px(-8.))
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .child(rail)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(14.))
                        .text_color(theme.text)
                        .child(task.description.clone()),
                )
                .when(files > 0, |row| {
                    row.child(
                        div()
                            .flex()
                            .flex_none()
                            .gap_1()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_muted)
                            .child(format!("{files} {}", if files == 1 { "file" } else { "files" }))
                            .when(added > 0, |d| {
                                d.child(div().text_color(theme.diff_add).child(format!("+{added}")))
                            })
                            .when(removed > 0, |d| {
                                d.child(
                                    div().text_color(theme.diff_del).child(format!("−{removed}")),
                                )
                            }),
                    )
                })
                .children(elapsed.map(|e| {
                    div().flex_none().text_size(px(TEXT_META)).text_color(theme.text_faint).child(e)
                }))
                .child(icon(Icon::ChevronRight).size(px(14.)).text_color(theme.text_faint))
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(ChatViewEvent::OpenTask { task_id: task_id.clone() });
                }))
        });
        div()
            .flex()
            .flex_col()
            .gap_1()
            // In a row, so the hover pill is only as wide as its text.
            .child(div().flex().child(header))
            .when(!hidden, |col| col.child(div().flex().flex_col().children(rows)))
            .into_any_element()
    }
}

/// Amber while it runs, green when done, red when it failed, grey when stopped.
pub fn task_color(state: TaskState, theme: &Theme) -> gpui::Rgba {
    match state {
        TaskState::Running => theme.progress,
        TaskState::Completed => theme.success,
        TaskState::Failed => theme.danger,
        TaskState::Stopped => theme.text_faint,
    }
}

/// What the notice above the composer says for a provider that cannot run,
/// and its button; `None` when it is ready.
pub fn provider_notice(provider: &ProviderOption) -> Option<(String, &'static str)> {
    let name = &provider.name;
    match &provider.status {
        ProviderStatus::Ready => None,
        ProviderStatus::NotInstalled { .. } => {
            Some((format!("{name} is not installed on this PC."), "Install"))
        }
        ProviderStatus::SignedOut => {
            Some((format!("You are signed out of {name}. Sign in to send messages."), "Sign in"))
        }
        ProviderStatus::Error(err) => Some((format!("{name} cannot start: {err}"), "Set up")),
    }
}

fn user_bubble(text: &str, theme: &Theme, size: f32) -> impl IntoElement {
    div().flex().justify_end().w_full().child(
        div()
            .max_w(relative(0.7))
            .px_4()
            .py(px(10.))
            .rounded(px(12.))
            .bg(theme.user_bubble)
            .text_size(px(size))
            .line_height(relative(1.55))
            .child(text.to_string()),
    )
}

/// A muted clickable line ending in a chevron, used by thinking blocks.
fn disclosure(id: &str, label: &str, open: bool, theme: &Theme) -> Stateful<Div> {
    let hover = theme.text;
    let group = SharedString::from(id.to_string());
    div()
        .id(group.clone())
        .group(group.clone())
        .flex()
        .items_center()
        .gap_1()
        .text_size(px(14.))
        .text_color(theme.text_muted)
        .cursor_pointer()
        .hover(move |style| style.text_color(hover))
        .child(label.to_string())
        .child(chevron(open, theme.text_faint).group_hover(group, move |s| s.text_color(hover)))
}

fn chevron(open: bool, color: gpui::Rgba) -> gpui::Svg {
    icon(if open { Icon::ChevronDown } else { Icon::ChevronRight }).size(px(14.)).text_color(color)
}

/// "Ran 3 commands, edited **tests.rs** +3 −1 ›": one line for a group of tool calls.
fn tool_line(summary: &ToolSummary, id: &str, open: bool, theme: &Theme) -> Stateful<Div> {
    let (text, ranges) = summary.layout();
    let highlights: Vec<_> = ranges
        .into_iter()
        .filter_map(|(range, span)| {
            let (color, weight) = match span {
                Span::Text(_) => return None,
                Span::File(_) => (theme.text, Some(FontWeight::MEDIUM)),
                Span::Added(_) => (theme.diff_add, None),
                Span::Removed(_) => (theme.diff_del, None),
                Span::Failed(_) => (theme.danger, None),
            };
            Some((
                range,
                HighlightStyle {
                    color: Some(color.into()),
                    font_weight: weight,
                    ..HighlightStyle::default()
                },
            ))
        })
        .collect();
    let hover = theme.text;
    let group = SharedString::from(format!("tools-{id}"));
    div()
        .id(group.clone())
        .group(group.clone())
        .flex()
        .items_center()
        .gap_1()
        .min_w_0()
        .text_size(px(14.))
        .line_height(relative(1.55))
        .text_color(theme.text_muted)
        .cursor_pointer()
        .hover(move |style| style.text_color(hover))
        .when(summary.running, |line| line.child(spinner(id, theme.text_muted, true)))
        .child(div().min_w_0().truncate().child(StyledText::new(text).with_highlights(highlights)))
        .child(chevron(open, theme.text_faint).group_hover(group, move |s| s.text_color(hover)))
}

/// A tool card; clicking the header calls `on_click` (which toggles it open).
fn tool_card(
    tool: &ToolCall,
    open: bool,
    theme: &Theme,
    mono: &gpui::Font,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    let theme = *theme;
    let title = if tool.title.is_empty() {
        format!("{} call", kind_label(tool.kind))
    } else {
        tool.title.clone()
    };
    let state: AnyElement = match tool.state {
        ToolState::Running => {
            spinner(&tool.tool_call_id, theme.text_muted, true).into_any_element()
        }
        ToolState::Ok => {
            icon(Icon::Check).size(px(14.)).text_color(theme.success).into_any_element()
        }
        ToolState::Failed => div()
            .flex_none()
            .text_size(px(TEXT_META))
            .text_color(theme.danger)
            .child("Failed")
            .into_any_element(),
    };
    let hover = theme.bg_hover;
    let header = div()
        .id(SharedString::from(format!("tool-{}", tool.tool_call_id)))
        .flex()
        .items_center()
        .gap_2()
        .h(px(36.))
        .px_3()
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .on_click(on_click)
        .child(icon(kind_icon(tool.kind)).size(px(14.)).text_color(theme.text_faint))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(TEXT_UI))
                .when(tool.kind == ToolKind::Bash, |title| {
                    title.font(mono.clone()).text_size(px(TEXT_META))
                })
                .child(title),
        )
        .child(state)
        .child(chevron(open, theme.text_faint));

    let mut card = div()
        .flex()
        .flex_col()
        .w_full()
        .rounded(px(RADIUS_LG))
        .border_1()
        .border_color(theme.border)
        .bg(theme.panel)
        .overflow_hidden()
        .child(header);
    if open {
        let mut body =
            div().flex().flex_col().gap_2().px_3().py_2p5().border_t_1().border_color(theme.border);
        if let Some(input) = tool.input.as_ref().filter(|input| !input.is_empty()) {
            body =
                body.child(section_label("Input", &theme)).child(mono_block(input, mono, &theme));
        }
        let (output, elided) = tail_lines(&tool.output, TOOL_OUTPUT_LINES);
        body = body.child(section_label("Output", &theme));
        if elided > 0 {
            body = body.child(
                div()
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_faint)
                    .child(format!("… {elided} earlier lines")),
            );
        }
        body = body.child(if output.is_empty() {
            div().text_size(px(TEXT_META)).text_color(theme.text_faint).child(
                if tool.state == ToolState::Running {
                    "Waiting for output…"
                } else {
                    "No output"
                },
            )
        } else {
            mono_block(output, mono, &theme)
        });
        card = card.child(body);
    }
    card
}

fn approval_card(
    approval: &Approval,
    theme: &Theme,
    cx: &mut Context<ChatView>,
) -> impl IntoElement {
    let mono = mono_font(cx);
    let warn: Hsla = theme.warn.into();
    let mut card = div()
        .flex()
        .flex_col()
        .gap_2()
        .w_full()
        .p_3()
        .rounded(px(RADIUS_LG))
        .border_1()
        .border_color(warn.opacity(0.45))
        .bg(theme.warn_soft)
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .text_size(px(TEXT_META))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.warn)
                        .child("Permission needed"),
                )
                .child(kind_badge(approval.kind, theme)),
        )
        .child(div().font_weight(FontWeight::MEDIUM).child(approval.title.clone()));
    if let Some(detail) = approval.detail.as_ref().filter(|detail| !detail.is_empty()) {
        let (detail, elided) = tail_lines(detail, 24);
        card = card.child(mono_block(detail, &mono, theme)).when(elided > 0, |card| {
            card.child(
                div()
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_faint)
                    .child(format!("{elided} more lines not shown")),
            )
        });
    }
    match approval.state {
        ApprovalState::Pending => {
            let choices = [
                ("allow-once", "Allow once", ApprovalDecision::AllowOnce),
                ("allow-always", "Always allow", ApprovalDecision::AllowAlways),
                ("deny", "Deny", ApprovalDecision::Deny),
            ];
            let mut buttons = div().flex().flex_wrap().gap_2().pt_1();
            for (ix, (id, label, decision)) in choices.into_iter().enumerate() {
                let approval_id = approval.approval_id.clone();
                let button = if ix == 0 {
                    pill_button(format!("{id}-{approval_id}"), label, theme.text, theme.bg, None)
                } else {
                    let text =
                        if decision == ApprovalDecision::Deny { theme.danger } else { theme.text };
                    pill_button(
                        format!("{id}-{approval_id}"),
                        label,
                        theme.bg_raised,
                        text,
                        Some(theme.border),
                    )
                };
                buttons = buttons.child(button.on_click(cx.listener(move |this, _, _, cx| {
                    this.resolve_approval(&approval_id, decision, cx)
                })));
            }
            card.child(buttons)
        }
        ApprovalState::Decided(ApprovalDecision::AllowOnce) if approval.rule.is_some() => {
            let rule = approval.rule.clone().unwrap_or_default();
            card.child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .text_size(px(TEXT_META))
                    .child(div().text_color(theme.success).child("Allowed by rule"))
                    .child(
                        div()
                            .px_1p5()
                            .rounded(px(4.))
                            .bg(theme.bg_hover)
                            .font_family(mono.family.clone())
                            .text_color(theme.text)
                            .child(rule),
                    )
                    .child(div().text_color(theme.text_faint).child("· Settings › Permissions")),
            )
        }
        state => {
            let (label, color) = match state {
                ApprovalState::Decided(ApprovalDecision::AllowOnce) => {
                    ("Allowed once", theme.success)
                }
                ApprovalState::Decided(ApprovalDecision::AllowAlways) => {
                    ("Always allowed", theme.success)
                }
                ApprovalState::Decided(ApprovalDecision::Deny) => ("Denied", theme.danger),
                _ => ("Answered", theme.text_muted),
            };
            card.child(div().text_size(px(TEXT_META)).text_color(color).child(label))
        }
    }
}

/// The task list: a bordered card of circle checkboxes.
fn plan_card(items: &[PlanItem], running: bool, theme: &Theme) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .w_full()
        .px(px(14.))
        .py(px(12.))
        .rounded(px(RADIUS_LG))
        .border_1()
        .border_color(theme.border)
        .children(items.iter().enumerate().map(|(ix, item)| {
            let text = div().flex_1().min_w_0().text_size(px(14.)).line_height(relative(1.45));
            let text = match item.status {
                PlanItemStatus::Completed => text.text_color(theme.text_faint).line_through(),
                PlanItemStatus::InProgress => text.font_weight(FontWeight::MEDIUM),
                PlanItemStatus::Pending => text.text_color(theme.text_muted),
            };
            let check = match item.status {
                PlanItemStatus::Completed => {
                    icon(Icon::CircleCheck).text_color(theme.text_muted).into_any_element()
                }
                PlanItemStatus::InProgress => {
                    spinner(&format!("plan-{ix}"), theme.progress, running).into_any_element()
                }
                PlanItemStatus::Pending => {
                    icon(Icon::Circle).text_color(theme.text_faint).into_any_element()
                }
            };
            div()
                .flex()
                .items_start()
                .gap(px(10.))
                .child(div().flex_none().pt(px(2.)).child(check))
                .child(text.child(item.content.clone()))
        }))
}

/// A 16 px spinner; it turns only while `spinning` (animation costs frames).
pub(super) fn spinner(id: &str, color: gpui::Rgba, spinning: bool) -> AnyElement {
    let base = icon(Icon::Loader).text_color(color);
    if !spinning {
        return base.into_any_element();
    }
    base.with_animation(
        SharedString::from(format!("spin-{id}")),
        Animation::new(Duration::from_millis(900)).repeat(),
        |svg, delta| svg.with_transformation(Transformation::rotate(percentage(delta))),
    )
    .into_any_element()
}

/// Three small dots pulsing one after another.
fn working_dots(theme: &Theme) -> impl IntoElement {
    let color = theme.progress;
    div().flex().flex_none().items_center().gap(px(3.)).children((0..3usize).map(move |ix| {
        div().size(px(5.)).rounded_full().bg(color).with_animation(
            ("working-dot", ix),
            Animation::new(Duration::from_millis(1200)).repeat(),
            move |dot, t| {
                let phase = (t - ix as f32 * 0.18).rem_euclid(1.);
                let lift = (phase * std::f32::consts::TAU).sin().max(0.);
                dot.opacity(0.3 + 0.7 * lift)
            },
        )
    }))
}

fn error_notice(error: &ErrorNotice, theme: &Theme) -> impl IntoElement {
    let message =
        if error.fatal { format!("Fatal: {}", error.message) } else { error.message.clone() };
    notice(Icon::AlertCircle, message, theme.danger, theme.danger_soft)
}

fn account_notice(notice_data: &AccountNotice, theme: &Theme) -> impl IntoElement {
    let reason = match notice_data.reason {
        ExhaustedReason::UsageLimit => "Usage limit reached",
        ExhaustedReason::RateLimit => "Rate limited",
        ExhaustedReason::Quota => "Quota exhausted",
        ExhaustedReason::AuthExpired => "Sign-in expired",
    };
    let message = match notice_data.resets_at {
        Some(resets_at) => format!("{reason} on this account. {}.", resets_in(resets_at)),
        None => format!("{reason} on this account."),
    };
    notice(Icon::Info, message, theme.warn, theme.warn_soft)
}

fn reason_text(reason: ExhaustedReason) -> &'static str {
    match reason {
        ExhaustedReason::UsageLimit => "usage limit",
        ExhaustedReason::RateLimit => "rate limit",
        ExhaustedReason::Quota => "quota",
        ExhaustedReason::AuthExpired => "sign-in expired",
    }
}

fn account_change(change: &AccountChange, theme: &Theme) -> impl IntoElement {
    match change {
        AccountChange::Switched { from, to, reason, resets_at } => {
            let when = resets_at
                .map(|t| format!(" {from}: {}.", lowercase_first(&resets_in(t))))
                .unwrap_or_default();
            let message = format!(
                "Switched from {from} to {to} ({}). The conversation continues on {to}.{when}",
                reason_text(*reason)
            );
            notice(Icon::Switch, message, theme.accent, theme.bg_hover)
        }
        AccountChange::NoneAvailable { resets_at: Some(t) } => notice(
            Icon::Info,
            format!(
                "Every account is at its limit. This chat waits and continues by itself ({}).",
                lowercase_first(&resets_in(*t))
            ),
            theme.warn,
            theme.warn_soft,
        ),
        AccountChange::NoneAvailable { resets_at: None } => notice(
            Icon::AlertCircle,
            "No account can run this chat. Sign in again, or enable or add an account in Settings."
                .to_string(),
            theme.danger,
            theme.danger_soft,
        ),
        AccountChange::Resumed { account } => notice(
            Icon::CircleCheck,
            format!("Continuing on {account}."),
            theme.success,
            theme.bg_hover,
        ),
    }
}

/// "Handed off to Venus ›" / "Continued from Mercury ›": a bordered card
/// that opens the other chat.
fn handoff_card(link: &HandoffLink, ix: usize, theme: &Theme) -> gpui::Stateful<gpui::Div> {
    let (lead, detail) = match link.direction {
        bhippi_protocol::HandoffDirection::To => {
            ("Handed off to", "It continues this work from the brief. Open it")
        }
        bhippi_protocol::HandoffDirection::From => {
            ("Continued from", "The brief below was written from that chat. Open it")
        }
    };
    let hover = theme.bg_hover;
    div()
        .id(SharedString::from(format!("handoff-{ix}")))
        .flex()
        .items_center()
        .gap_3()
        .w_full()
        .px_3()
        .py(px(10.))
        .rounded(px(RADIUS_LG))
        .border_1()
        .border_color(theme.border)
        .bg(theme.bg_raised)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(28.))
                .rounded(px(RADIUS))
                .bg(theme.bg_active)
                .child(icon(Icon::Switch).text_color(theme.accent)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .text_size(px(14.))
                        .child(div().text_color(theme.text_muted).child(lead))
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child(link.chat_name.clone()),
                        ),
                )
                .child(div().text_size(px(TEXT_META)).text_color(theme.text_faint).child(detail)),
        )
        .child(icon(Icon::ChevronRight).text_color(theme.text_faint))
}

/// The brief a handoff started this chat with: a bordered card with a
/// "Handoff brief" header and the brief as formatted markdown.
fn brief_card(from: &str, body: impl IntoElement, theme: &Theme) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .w_full()
        .rounded(px(RADIUS_LG))
        .border_1()
        .border_color(theme.border)
        .bg(theme.bg_raised)
        .overflow_hidden()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py(px(8.))
                .border_b_1()
                .border_color(theme.border)
                .child(icon(Icon::File).size(px(14.)).text_color(theme.accent))
                .child(
                    div()
                        .text_size(px(TEXT_UI))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child("Handoff brief"),
                )
                .child(
                    div()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_faint)
                        .child(format!("from {from} · the work continues here")),
                ),
        )
        .child(div().px_4().py_3().min_w_0().child(body))
}

/// "Venus finished: …" in a handoff's source chat; opens the other chat.
fn report_card(report: &HandoffReport, ix: usize, theme: &Theme) -> gpui::Stateful<gpui::Div> {
    // A sub-chat's card carries the graph's green: it finished a branch.
    let (glyph, color) = match (report.ok, report.subchat) {
        (true, true) => (Icon::CircleCheck, theme.accent_green),
        (true, false) => (Icon::CircleCheck, theme.success),
        (false, _) => (Icon::AlertCircle, theme.danger),
    };
    let who = if report.subchat {
        format!("Sub-chat {}", report.chat_name)
    } else {
        report.chat_name.clone()
    };
    let title =
        if report.ok { format!("{who} finished") } else { format!("{who} stopped with an error") };
    let summary = report.summary.trim().to_string();
    let hover = theme.bg_hover;
    div()
        .id(SharedString::from(format!("handoff-report-{ix}")))
        .flex()
        .items_start()
        .gap_3()
        .w_full()
        .px_3()
        .py(px(10.))
        .rounded(px(RADIUS_LG))
        .border_1()
        .border_color(theme.border)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(28.))
                .rounded(px(RADIUS))
                .bg(theme.bg_active)
                .child(icon(glyph).text_color(color)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child(title),
                )
                .when(!summary.is_empty(), |col| {
                    col.child(
                        div()
                            .text_size(px(TEXT_UI))
                            .line_height(relative(1.45))
                            .text_color(theme.text_muted)
                            .child(summary),
                    )
                })
                .child(
                    div()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_faint)
                        .child(format!("Report from the handoff · Open {}", report.chat_name)),
                ),
        )
        .child(icon(Icon::ChevronRight).text_color(theme.text_faint))
}

fn notice(glyph: Icon, message: String, color: gpui::Rgba, tint: gpui::Rgba) -> impl IntoElement {
    div()
        .flex()
        .items_start()
        .gap_2()
        .w_full()
        .px_3()
        .py_2()
        .rounded(px(RADIUS))
        .bg(tint)
        .text_size(px(14.))
        .line_height(relative(1.5))
        .text_color(color)
        .child(div().flex_none().pt(px(2.5)).child(icon(glyph).text_color(color)))
        .child(div().flex_1().min_w_0().child(message))
}

fn lowercase_first(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_lowercase().chain(chars).collect()).unwrap_or_default()
}

fn resets_in(resets_at: i64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0);
    let minutes = (resets_at - now).max(0) / 60;
    match minutes {
        0 => "Resets in under a minute".to_string(),
        1..60 => format!("Resets in {minutes}m"),
        _ => format!("Resets in {}h {}m", minutes / 60, minutes % 60),
    }
}

fn section_label(label: &'static str, theme: &Theme) -> impl IntoElement {
    div()
        .text_size(px(TEXT_META))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.text_faint)
        .child(label)
}

fn mono_block(text: &str, mono: &gpui::Font, theme: &Theme) -> Div {
    div()
        .w_full()
        .px_2p5()
        .py_2()
        .rounded(px(RADIUS_SM))
        .bg(theme.code_bg)
        .font(mono.clone())
        .text_size(px(TEXT_META))
        .line_height(relative(1.5))
        .text_color(theme.text)
        .child(text.trim_end().replace('\t', "    "))
}

fn kind_label(kind: ToolKind) -> &'static str {
    match kind {
        ToolKind::Bash => "Bash",
        ToolKind::Edit => "Edit",
        ToolKind::Read => "Read",
        ToolKind::Search => "Search",
        ToolKind::Web => "Web",
        ToolKind::Mcp => "MCP",
        ToolKind::Other => "Tool",
    }
}

fn kind_icon(kind: ToolKind) -> Icon {
    match kind {
        ToolKind::Bash => Icon::Terminal,
        ToolKind::Edit => Icon::Diff,
        ToolKind::Read => Icon::File,
        ToolKind::Search => Icon::Search,
        ToolKind::Web => Icon::Globe,
        ToolKind::Mcp | ToolKind::Other => Icon::Grid,
    }
}

fn kind_badge(kind: ToolKind, theme: &Theme) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(20.))
        .px(px(7.))
        .rounded(px(RADIUS_SM))
        .bg(theme.bg_hover)
        .text_size(px(TEXT_META))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.text_muted)
        .child(kind_label(kind))
}

fn pill_button(
    id: String,
    label: &'static str,
    bg: gpui::Rgba,
    text: gpui::Rgba,
    border: Option<gpui::Rgba>,
) -> Stateful<Div> {
    div()
        .id(SharedString::from(id))
        .flex()
        .items_center()
        .h(px(BUTTON_H))
        .px_3()
        .rounded(px(RADIUS_SM))
        .bg(bg)
        .text_color(text)
        .text_size(px(TEXT_UI))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .when_some(border, |button, border| button.border_1().border_color(border))
        .hover(|style| style.opacity(0.85))
        .child(label)
}

/// The composer's send arrow or stop square.
fn send_button(id: &'static str, glyph: Icon, theme: &Theme, enabled: bool) -> Stateful<Div> {
    let (bg, fg) =
        if enabled { (theme.text, theme.bg) } else { (theme.bg_active, theme.text_faint) };
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(32.))
        .rounded(px(9.))
        .bg(bg)
        // A hairline that lights up in Bhippi's green on hover: one of the
        // few places the accent shows.
        .border_1()
        .border_color(bg)
        .when(enabled, |button| {
            let ring = theme.accent_green;
            crate::focus::tab_stop(button, theme.focus_ring)
                .cursor_pointer()
                .hover(move |style| style.opacity(0.92).border_color(ring))
        })
        .child(icon(glyph).text_color(fg))
}

/// The last `max` lines of `text`, and how many lines were dropped.
fn tail_lines(text: &str, max: usize) -> (&str, usize) {
    let text = text.trim_end_matches('\n');
    let total = text.lines().count();
    if total <= max {
        return (text, 0);
    }
    let skip = total - max;
    let start = text.match_indices('\n').nth(skip - 1).map_or(0, |(ix, _)| ix + 1);
    (&text[start..], skip)
}

fn compact_number(n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => format!("{:.1}K", n as f64 / 1_000.),
        _ => format!("{:.1}M", n as f64 / 1_000_000.),
    }
}

/// "17s", "6m 17s", "1h 02m".
pub fn elapsed_label(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{}m {}s", seconds / 60, seconds % 60),
        _ => format!("{}h {:02}m", seconds / 3600, seconds % 3600 / 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_notices_offer_the_fix() {
        let provider = |status| ProviderOption {
            id: "codex".into(),
            name: "Codex".into(),
            status,
            update: None,
            models: Vec::new(),
        };
        assert_eq!(provider_notice(&provider(ProviderStatus::Ready)), None);
        let (text, action) = provider_notice(&provider(ProviderStatus::SignedOut)).unwrap();
        assert!(text.contains("signed out of Codex"), "{text}");
        assert_eq!(action, "Sign in");
        let missing = ProviderStatus::NotInstalled { install_page: "https://x".into() };
        assert_eq!(provider_notice(&provider(missing)).map(|n| n.1), Some("Install"));
    }

    #[test]
    fn tail_lines_keeps_the_end() {
        assert_eq!(tail_lines("a\nb\nc\n", 5), ("a\nb\nc", 0));
        assert_eq!(tail_lines("a\nb\nc\nd", 2), ("c\nd", 2));
        assert_eq!(tail_lines("", 2), ("", 0));
    }

    #[test]
    fn compact_numbers() {
        assert_eq!(compact_number(999), "999");
        assert_eq!(compact_number(12_400), "12.4K");
        assert_eq!(compact_number(130_100), "130.1K");
        assert_eq!(compact_number(2_500_000), "2.5M");
    }

    #[test]
    fn elapsed_labels() {
        assert_eq!(elapsed_label(0), "0s");
        assert_eq!(elapsed_label(377), "6m 17s");
        assert_eq!(elapsed_label(3720), "1h 02m");
    }
}
