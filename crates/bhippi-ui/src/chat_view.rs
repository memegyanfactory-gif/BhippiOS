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
use crate::markdown::{self, Block, MarkdownStyle, render_markdown};
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::{FONT_UI, Theme, active_theme, mono_family, mono_font, ui_prefs};
use crate::transcript::{
    AccountChange, AccountNotice, Approval, ApprovalState, ErrorNotice, HandoffLink, ToolCall,
    ToolState, Transcript, TranscriptItem,
};

const KEY_CONTEXT: &str = "BhippiChatView";
/// Width of the readable column inside the chat area.
const COLUMN_WIDTH: f32 = 640.;
/// Tool output beyond this many trailing lines is elided in expanded cards.
const TOOL_OUTPUT_LINES: usize = 40;

actions!(bhippi_chat_view, [Stop]);

/// Registers the chat view's key bindings (Escape stops a running agent; the
/// model picker's keys). Call after `text_input::init`.
pub fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", Stop, Some(KEY_CONTEXT))]);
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
}

struct CachedMarkdown {
    source: String,
    blocks: Rc<[Block]>,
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
    /// Bottom-left and bottom-right corner radii, so the background follows
    /// a rounded window frame.
    bottom_corners: (Pixels, Pixels),
    input: Entity<TextInput>,
    list_state: ListState,
    /// Keep the newest content in view; cleared when the user scrolls up.
    following: bool,
    user_scrolled: Rc<Cell<bool>>,
    /// Expanded thinking blocks, tool groups and tool cards, by key.
    expanded: HashSet<String>,
    markdown: HashMap<String, CachedMarkdown>,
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
            bottom_corners: (px(0.), px(0.)),
            input,
            list_state,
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
        self.list_state.reset(self.transcript.len());
        self.following = true;
        self.expanded.clear();
        self.markdown.clear();
        self.thinking_times.clear();
        self.run_started = None;
        self.sync_ticker(cx);
        cx.notify();
    }

    /// Applies one live event.
    pub fn push(&mut self, event: &AgentEvent, cx: &mut Context<Self>) {
        let old_len = self.transcript.len();
        let mut first = self.track_thinking(event);
        if let Some(changed) = self.transcript.apply(event) {
            // A tool call changes its group's summary line, drawn at the group's start.
            let changed = activity::group_at(self.transcript.items(), changed)
                .map_or(changed, |group| group.start);
            first = Some(first.map_or(changed, |ended| ended.min(changed)));
        }
        if let Some(first) = first {
            self.remeasure(first, old_len);
        }
        if matches!(event, AgentEvent::UserMessage { .. }) {
            self.following = true;
        }
        if matches!(event, AgentEvent::Status { .. }) {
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
        if matches!(self.transcript.status(), ChatStatus::Running | ChatStatus::Queued) {
            self.run_started.get_or_insert_with(Instant::now);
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
        self.list_state.reset(self.transcript.len());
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
        let old_len = self.transcript.len();
        if let Some(ix) = self.transcript.resolve_approval(approval_id, decision) {
            self.remeasure(ix, old_len);
            cx.emit(ChatViewEvent::Approve { approval_id: approval_id.to_string(), decision });
        }
        cx.notify();
    }

    fn toggle(&mut self, key: &str, ix: usize, cx: &mut Context<Self>) {
        if !self.expanded.remove(key) {
            self.expanded.insert(key.to_string());
        }
        self.remeasure(ix, self.transcript.len());
        cx.notify();
    }

    /// Tells the list that items from `first` on changed, given the old count,
    /// without moving the user's scroll position.
    fn remeasure(&mut self, first: usize, old_len: usize) {
        let new_len = self.transcript.len();
        let first = first.min(old_len);
        let saved = self.list_state.logical_scroll_top();
        self.list_state.splice(first..old_len, new_len.saturating_sub(first));
        if !self.following {
            self.list_state.scroll_to(saved);
        }
    }

    fn is_at_bottom(&self) -> bool {
        let max = self.list_state.max_offset_for_scrollbar().height;
        let current = -self.list_state.scroll_px_offset_for_scrollbar().y;
        current >= max - px(4.)
    }

    fn markdown_blocks(&mut self, key: &str, source: &str) -> Rc<[Block]> {
        if let Some(cached) = self.markdown.get(key)
            && cached.source == source
        {
            return cached.blocks.clone();
        }
        let blocks: Rc<[Block]> = markdown::parse(source).into();
        self.markdown.insert(
            key.to_string(),
            CachedMarkdown { source: source.to_string(), blocks: blocks.clone() },
        );
        blocks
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
        if self.following {
            self.list_state
                .scroll_to(ListOffset { item_ix: self.transcript.len(), offset_in_item: px(0.) });
        }

        let body = if self.transcript.is_empty() {
            self.render_empty(&theme, cx).into_any_element()
        } else {
            list(
                self.list_state.clone(),
                cx.processor(|this, ix: usize, window, cx| this.render_item(ix, window, cx)),
            )
            .flex_1()
            .w_full()
            .min_h_0()
            .into_any_element()
        };
        let (bottom_left, bottom_right) = self.bottom_corners;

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
            .rounded_bl(bottom_left)
            .rounded_br(bottom_right)
            .text_color(theme.text)
            .font_family(FONT_UI)
            .text_size(px(14.))
            .when(self.show_header, |view| view.child(self.render_header(&theme, cx)))
            .child(body)
            .children(self.render_working(&theme))
            .children(self.render_provider_notice(&theme, cx))
            .child(self.render_composer(&theme, window, cx))
    }
}

// Header, empty state, working line and composer.
impl ChatView {
    fn render_header(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let status = self.transcript.status();
        let name =
            if self.chat_name.is_empty() { "New chat".into() } else { self.chat_name.clone() };
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .h(px(44.))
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
                        .text_size(px(13.))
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
                                .text_size(px(12.))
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
                        .text_size(px(12.))
                        .text_color(theme.text_muted)
                        .child(status_dot(status, theme))
                        .child(status.label()),
                )
            })
            .when(!self.agent_name.is_empty(), |header| {
                header.child(
                    div()
                        .flex_none()
                        .max_w(px(200.))
                        .truncate()
                        .text_size(px(12.))
                        .text_color(theme.text_faint)
                        .child(self.agent_name.clone()),
                )
            })
            .when(self.closable, |header| {
                header.child(icon_button("close-pane", Icon::Close, theme).on_click(cx.listener(
                    |_, _, _, cx| {
                        cx.stop_propagation();
                        cx.emit(ChatViewEvent::Close);
                    },
                )))
            })
    }

    fn render_empty(&self, theme: &Theme, cx: &App) -> impl IntoElement {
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
                        .rounded(px(10.))
                        .bg(theme.warn_soft)
                        .border_1()
                        .border_color(theme.border)
                        .text_size(px(13.))
                        .child(icon(Icon::Info).size(px(16.)).text_color(theme.warn))
                        .child(div().flex_1().min_w_0().child(message))
                        .child(
                            div()
                                .id("provider-notice-action")
                                .flex_none()
                                .px_3()
                                .py_1()
                                .rounded(px(6.))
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
                    .text_size(px(13.))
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

        let controls = self.render_chips(theme, cx);
        let popover = self.render_popover(theme, window, cx);

        div()
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .w_full()
            .px_6()
            .pt_1()
            .pb_2()
            .child(
                div()
                    .id("composer")
                    .relative()
                    .flex()
                    .items_end()
                    .gap_1()
                    .w_full()
                    .max_w(px(COLUMN_WIDTH))
                    .min_h(px(52.))
                    .p(px(9.))
                    .rounded(px(14.))
                    .bg(theme.bg_raised)
                    .border_1()
                    .border_color(if focused { theme.bg_active } else { theme.border })
                    .cursor_text()
                    .on_click(cx.listener(|this, _, window, cx| this.focus_input(window, cx)))
                    .child(
                        icon_button("attach", Icon::Plus, theme)
                            .size(px(32.))
                            .rounded(px(9.))
                            .tooltip(picker::tooltip("Attach files (coming soon)")),
                    )
                    .child(div().flex_1().min_w_0().py(px(5.)).px_1().child(self.input.clone()))
                    .child(match self.mic {
                        None => icon_button("dictate", Icon::Mic, theme)
                            .size(px(32.))
                            .rounded(px(9.))
                            .tooltip(picker::tooltip("Dictation (coming soon)")),
                        Some(listening) => icon_button(
                            "dictate",
                            if listening { Icon::Stop } else { Icon::Mic },
                            theme,
                        )
                        .size(px(32.))
                        .rounded(px(9.))
                        .when(listening, |b| b.bg(gpui::rgba(0xf0606040)))
                        .tooltip(picker::tooltip(if listening {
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
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = active_theme(window, cx);
        let len = self.transcript.len();
        let running = self.transcript.status() == ChatStatus::Running;
        let Some(item) = self.transcript.items().get(ix) else {
            return div().into_any_element();
        };
        let mut top = if ix == 0 { 28. } else { 16. };
        let content = match item {
            TranscriptItem::User(message) => {
                if message.text.is_empty() {
                    return div().into_any_element();
                }
                user_bubble(&message.text, &theme, ui_prefs(cx).chat_text_size).into_any_element()
            }
            TranscriptItem::Assistant(message) => {
                if message.text.trim().is_empty() {
                    return div().into_any_element();
                }
                let id = format!("md-{}", message.message_id);
                let (key, text) = (message.message_id.clone(), message.text.clone());
                let blocks = self.markdown_blocks(&key, &text);
                let style = MarkdownStyle {
                    theme,
                    font: font(FONT_UI),
                    mono: mono_font(cx),
                    font_size: px(ui_prefs(cx).chat_text_size),
                    code_font_size: px(ui_prefs(cx).chat_text_size - 2.),
                    line_height: 1.55,
                };
                render_markdown(&id, &blocks, &style).into_any_element()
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
        };

        div()
            .flex()
            .justify_center()
            .w_full()
            .px_6()
            .pt(px(top))
            .when(ix + 1 == len, |row| row.pb(px(24.)))
            .child(div().w_full().max_w(px(COLUMN_WIDTH)).min_w_0().child(content))
            .into_any_element()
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
            .text_size(px(12.))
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
                .text_size(px(13.))
                .when(tool.kind == ToolKind::Bash, |title| {
                    title.font(mono.clone()).text_size(px(12.5))
                })
                .child(title),
        )
        .child(state)
        .child(chevron(open, theme.text_faint));

    let mut card = div()
        .flex()
        .flex_col()
        .w_full()
        .rounded(px(10.))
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
                    .text_size(px(12.))
                    .text_color(theme.text_faint)
                    .child(format!("… {elided} earlier lines")),
            );
        }
        body = body.child(if output.is_empty() {
            div().text_size(px(12.5)).text_color(theme.text_faint).child(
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
        .rounded(px(10.))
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
                        .text_size(px(12.))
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
                    .text_size(px(12.))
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
            card.child(div().text_size(px(12.5)).text_color(color).child(label))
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
        .rounded(px(10.))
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
            ("Handed off to", "A new chat continues this work with the brief. Open it")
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
        .rounded(px(10.))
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
                .rounded(px(8.))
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
                .child(div().text_size(px(12.)).text_color(theme.text_faint).child(detail)),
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
        .rounded(px(8.))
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
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.text_faint)
        .child(label)
}

fn mono_block(text: &str, mono: &gpui::Font, theme: &Theme) -> Div {
    div()
        .w_full()
        .px_2p5()
        .py_2()
        .rounded(px(6.))
        .bg(theme.code_bg)
        .font(mono.clone())
        .text_size(px(12.5))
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
        .rounded(px(5.))
        .bg(theme.bg_hover)
        .text_size(px(11.))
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
        .h(px(30.))
        .px_3()
        .rounded(px(8.))
        .bg(bg)
        .text_color(text)
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .when_some(border, |button, border| button.border_1().border_color(border))
        .hover(|style| style.opacity(0.85))
        .child(label)
}

/// A square icon button with a hover background.
fn icon_button(id: &'static str, glyph: Icon, theme: &Theme) -> Stateful<Div> {
    let (hover_bg, hover_text) = (theme.bg_hover, theme.text);
    div()
        .id(id)
        .group(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(28.))
        .rounded(px(6.))
        .cursor_pointer()
        .hover(move |style| style.bg(hover_bg))
        .child(
            icon(glyph)
                .text_color(theme.text_muted)
                .group_hover(id, move |style| style.text_color(hover_text)),
        )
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
        .when(enabled, |button| button.cursor_pointer().hover(|style| style.opacity(0.88)))
        .child(icon(glyph).text_color(fg))
}

fn status_dot(status: ChatStatus, theme: &Theme) -> impl IntoElement {
    div().flex_none().size(px(7.)).rounded_full().bg(status_color(status, theme))
}

fn status_color(status: ChatStatus, theme: &Theme) -> gpui::Rgba {
    match status {
        ChatStatus::Idle => theme.text_faint,
        ChatStatus::Queued => theme.text_muted,
        ChatStatus::Running => theme.accent,
        ChatStatus::Waiting => theme.warn,
        ChatStatus::Error => theme.danger,
        ChatStatus::Done => theme.success,
    }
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
fn elapsed_label(seconds: u64) -> String {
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
