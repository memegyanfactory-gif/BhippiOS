//! The chat column: header, virtualized transcript and composer.

mod picker;

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use bhippi_protocol::{
    AgentEvent, ApprovalDecision, ChatStatus, ExhaustedReason, PermissionMode, PlanItem,
    PlanItemStatus, ToolKind,
};
use gpui::{
    AnyElement, App, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, Hsla,
    KeyBinding, ListAlignment, ListOffset, ListState, MouseButton, ScrollHandle, SharedString,
    Stateful, Subscription, Window, actions, div, font, list, prelude::*, px, relative,
};

use crate::composer::{ComposerChoice, PickerState, ProviderOption};
use crate::markdown::{self, Block, MarkdownStyle, render_markdown};
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::{FONT_SERIF, FONT_UI, Theme, active_theme, mono_family, mono_font};
use crate::transcript::{
    AccountChange, AccountNotice, Approval, ApprovalState, ErrorNotice, ToolCall, ToolState,
    Transcript, TranscriptItem,
};

const KEY_CONTEXT: &str = "BhippiChatView";
/// Width of the readable column inside the chat area.
const COLUMN_WIDTH: f32 = 760.;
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
    /// The user picked a permission mode from the composer's mode chip.
    ChooseMode(PermissionMode),
    /// Install, sign in to, or update this provider.
    OpenProviderSetup {
        agent_id: String,
    },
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
    /// Git branch of the chat's worktree, shown as a chip in the header.
    branch: Option<SharedString>,
    /// Shows a close button in the header (for split panes).
    closable: bool,
    /// Marks the view as the focused pane with an accent line.
    highlighted: bool,
    input: Entity<TextInput>,
    list_state: ListState,
    /// Keep the newest content in view; cleared when the user scrolls up.
    following: bool,
    user_scrolled: Rc<Cell<bool>>,
    /// Expanded thinking blocks and tool cards, by item key.
    expanded: HashSet<String>,
    markdown: HashMap<String, CachedMarkdown>,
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
            input.set_placeholder("Reply to the agent…", cx);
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
            input,
            list_state,
            following: true,
            user_scrolled,
            expanded: HashSet::new(),
            markdown: HashMap::new(),
            picker: PickerState::default(),
            picker_open: false,
            mode_menu_open: false,
            mode_highlight: 0,
            search,
            picker_scroll: ScrollHandle::new(),
            mode_focus: cx.focus_handle(),
            dismissed: None,
            _subscriptions: subscriptions,
        }
    }

    /// The agent CLIs the composer's model picker offers.
    pub fn set_providers(&mut self, providers: Vec<ProviderOption>, cx: &mut Context<Self>) {
        self.picker.set_providers(providers);
        cx.notify();
    }

    /// The provider, model, effort and permission mode the composer shows.
    /// The model and mode chips appear once this is set.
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
        cx.notify();
    }

    /// Applies one live event.
    pub fn push(&mut self, event: &AgentEvent, cx: &mut Context<Self>) {
        let old_len = self.transcript.len();
        if let Some(first) = self.transcript.apply(event) {
            self.remeasure(first, old_len);
        }
        if matches!(event, AgentEvent::UserMessage { .. }) {
            self.following = true;
        }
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

    /// Expands (or collapses) every thinking block and tool card.
    pub fn set_all_expanded(&mut self, expanded: bool, cx: &mut Context<Self>) {
        self.expanded.clear();
        if expanded {
            let keys: Vec<String> = self.transcript.items().iter().filter_map(expand_key).collect();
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
            self.render_empty(&theme).into_any_element()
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
            .text_color(theme.text)
            .font_family(FONT_UI)
            .text_size(px(14.))
            .child(self.render_header(&theme, cx))
            .child(body)
            .child(self.render_composer(&theme, window, cx))
    }
}

// Header, empty state and composer.
impl ChatView {
    fn render_header(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let status = self.transcript.status();
        let name =
            if self.chat_name.is_empty() { "New chat".into() } else { self.chat_name.clone() };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .h(px(48.))
            .px_5()
            .border_b_1()
            .border_color(theme.border)
            .when(self.highlighted, |header| header.border_t_2().border_color(theme.accent))
            .child(status_dot(status, theme))
            .child(div().flex_none().font_weight(FontWeight::MEDIUM).child(name))
            .when(!self.project_name.is_empty(), |header| {
                header.child(div().text_color(theme.text_faint).child("·")).child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(13.))
                        .text_color(theme.text_muted)
                        .child(self.project_name.clone()),
                )
            })
            .when_some(self.branch.clone(), |header, branch| {
                header.child(
                    div()
                        .flex_none()
                        .max_w(px(180.))
                        .truncate()
                        .px_1p5()
                        .rounded(px(4.))
                        .bg(theme.bg_hover)
                        .font_family(mono_family(cx))
                        .text_size(px(11.))
                        .text_color(theme.text_muted)
                        .child(branch),
                )
            })
            .child(div().flex_1())
            .when(status != ChatStatus::Idle, |header| {
                header.child(
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .text_color(status_color(status, theme))
                        .child(status.label()),
                )
            })
            .when(!self.agent_name.is_empty(), |header| {
                header.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .h(px(22.))
                        .px_2()
                        .rounded_full()
                        .border_1()
                        .border_color(theme.border)
                        .text_size(px(12.))
                        .text_color(theme.text_muted)
                        .child(self.agent_name.clone()),
                )
            })
            .when(self.closable, |header| {
                let hover_bg = theme.bg_active;
                header.child(
                    div()
                        .id("close-pane")
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(24.))
                        .rounded(px(6.))
                        .text_color(theme.text_muted)
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .child("×")
                        .on_click(cx.listener(|_, _, _, cx| {
                            cx.stop_propagation();
                            cx.emit(ChatViewEvent::Close);
                        })),
                )
            })
    }

    fn render_empty(&self, theme: &Theme) -> impl IntoElement {
        let title =
            if self.chat_name.is_empty() { "New chat".into() } else { self.chat_name.clone() };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .gap_2()
            .px_6()
            .child(div().font_family(FONT_SERIF).text_size(px(26.)).child(title))
            .child(
                div()
                    .text_color(theme.text_muted)
                    .child("Send a message to start. Enter sends, Shift+Enter adds a line."),
            )
    }

    fn render_composer(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let status = self.transcript.status();
        let running = matches!(status, ChatStatus::Running | ChatStatus::Queued);
        let input = self.input.read(cx);
        let has_text = !input.text().trim().is_empty();
        let focused = input.focus_handle(cx).is_focused(window);

        let button = if running {
            action_button("stop", "■", theme.text, theme.bg, true)
                .on_click(cx.listener(|this, _, window, cx| this.stop(&Stop, window, cx)))
        } else if has_text {
            action_button("send", "↑", theme.accent, theme.bg, true).on_click(cx.listener(
                |this, _, window, cx| {
                    let text = this.input.read(cx).text().to_string();
                    this.send(&text, window, cx);
                },
            ))
        } else {
            action_button("send", "↑", theme.bg_hover, theme.text_faint, false)
        };

        let chips = self.render_chips(theme, cx);
        let popover = self.render_popover(theme, window, cx);

        div().flex().flex_none().justify_center().w_full().px_6().pt_2().pb_5().child(
            div()
                .id("composer")
                .relative()
                .flex()
                .flex_col()
                .w_full()
                .max_w(px(COLUMN_WIDTH))
                .rounded(px(14.))
                .bg(theme.bg_raised)
                .border_1()
                .border_color(if focused { theme.text_faint } else { theme.border })
                .shadow_sm()
                .cursor_text()
                .on_click(cx.listener(|this, _, window, cx| this.focus_input(window, cx)))
                .child(div().px_4().pt_3().child(self.input.clone()))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .pl_4()
                        .pr_2()
                        .pt_1()
                        .pb_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(theme.text_faint)
                                .child(self.status_line()),
                        )
                        .children(chips)
                        .child(button),
                )
                .children(popover),
        )
    }

    fn status_line(&self) -> String {
        let mut parts = Vec::new();
        match self.transcript.status() {
            ChatStatus::Queued => parts.push("Queued, waiting for a free slot".to_string()),
            ChatStatus::Running => parts.push("Working…".to_string()),
            ChatStatus::Waiting => parts.push("Waiting for you".to_string()),
            _ => {}
        }
        if let Some(usage) = self.transcript.usage() {
            if let Some(tokens) = usage.total_tokens() {
                parts.push(format!("{} tokens", compact_number(tokens)));
            }
            if let Some(fraction) = usage.context_fraction() {
                parts.push(format!("{:.0}% of context", fraction * 100.));
            } else if let Some(used) = usage.context_used {
                parts.push(format!("{} context", compact_number(used)));
            }
            if let Some(cost) = usage.cost_usd {
                parts.push(format!("${cost:.2}"));
            }
        }
        if parts.is_empty() {
            "Enter to send · Shift+Enter for a new line".to_string()
        } else {
            parts.join(" · ")
        }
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
        let Some(item) = self.transcript.items().get(ix) else {
            return div().into_any_element();
        };
        let content = match item {
            TranscriptItem::User(message) => {
                if message.text.is_empty() {
                    return div().into_any_element();
                }
                user_bubble(&message.text, &theme).into_any_element()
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
                    font: font(FONT_SERIF),
                    mono: mono_font(cx),
                    font_size: px(15.5),
                    code_font_size: px(13.),
                    line_height: 1.6,
                };
                render_markdown(&id, &blocks, &style).into_any_element()
            }
            TranscriptItem::Thinking(block) => {
                let key = format!("thinking:{}", block.message_id);
                let open = self.expanded.contains(&key);
                let active = ix + 1 == len && self.transcript.status() == ChatStatus::Running;
                let text = block.text.clone();
                disclosure(&format!("think-{}", block.message_id), open, &theme)
                    .child(if active { "Thinking…" } else { "Thought process" })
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
                                    .text_size(px(13.5))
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
                let key = format!("tool:{}", tool.tool_call_id);
                let open = self.expanded.contains(&key);
                let mono = mono_font(cx);
                let on_click = cx.listener(move |this, _, _, cx| this.toggle(&key, ix, cx));
                tool_card(tool, open, &theme, &mono, on_click).into_any_element()
            }
            TranscriptItem::Approval(approval) => {
                approval_card(approval, &theme, cx).into_any_element()
            }
            TranscriptItem::Plan(items) => {
                if items.is_empty() {
                    return div().into_any_element();
                }
                plan_card(items, &theme).into_any_element()
            }
            TranscriptItem::Error(error) => error_notice(error, &theme).into_any_element(),
            TranscriptItem::AccountNotice(notice) => {
                account_notice(notice, &theme).into_any_element()
            }
            TranscriptItem::AccountChange(change) => {
                account_change(change, &theme).into_any_element()
            }
        };

        div()
            .flex()
            .justify_center()
            .w_full()
            .px_6()
            .pt(px(if ix == 0 { 28. } else { 16. }))
            .when(ix + 1 == len, |row| row.pb(px(24.)))
            .child(div().w_full().max_w(px(COLUMN_WIDTH)).min_w_0().child(content))
            .into_any_element()
    }
}

fn user_bubble(text: &str, theme: &Theme) -> impl IntoElement {
    div().flex().justify_end().w_full().child(
        div()
            .max_w(relative(0.82))
            .px_4()
            .py(px(10.))
            .rounded(px(16.))
            .bg(theme.user_bubble)
            .text_size(px(14.5))
            .line_height(relative(1.55))
            .child(text.to_string()),
    )
}

/// A clickable row with a chevron, used by thinking blocks.
fn disclosure(id: &str, open: bool, theme: &Theme) -> Stateful<Div> {
    let hover = theme.text;
    div()
        .id(SharedString::from(id.to_string()))
        .flex()
        .items_center()
        .gap_1p5()
        .text_size(px(13.5))
        .text_color(theme.text_muted)
        .cursor_pointer()
        .hover(move |style| style.text_color(hover))
        .child(chevron(open))
}

fn chevron(open: bool) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(14.))
        .text_size(px(13.))
        .child(if open { "▾" } else { "▸" })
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
    {
        let title = if tool.title.is_empty() {
            format!("{} call", kind_label(tool.kind))
        } else {
            tool.title.clone()
        };
        let (state_text, state_color): (&str, Hsla) = match tool.state {
            ToolState::Running => ("Running…", theme.accent.into()),
            ToolState::Ok => ("✓", theme.success.into()),
            ToolState::Failed => ("✕ Failed", theme.danger.into()),
        };
        let hover = theme.bg_hover;
        let header = div()
            .id(SharedString::from(format!("tool-{}", tool.tool_call_id)))
            .flex()
            .items_center()
            .gap_2()
            .h(px(38.))
            .px_3()
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .on_click(on_click)
            .child(kind_badge(tool.kind, &theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(13.5))
                    .when(tool.kind == ToolKind::Bash, |title| {
                        title.font(mono.clone()).text_size(px(12.5))
                    })
                    .child(title),
            )
            .child(div().flex_none().text_size(px(12.)).text_color(state_color).child(state_text))
            .child(div().text_color(theme.text_faint).child(chevron(open)));

        let mut card = div()
            .flex()
            .flex_col()
            .w_full()
            .rounded(px(10.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.bg_raised)
            .overflow_hidden()
            .child(header);
        if open {
            let mut body = div()
                .flex()
                .flex_col()
                .gap_2()
                .px_3()
                .py_2p5()
                .border_t_1()
                .border_color(theme.border);
            if let Some(input) = tool.input.as_ref().filter(|input| !input.is_empty()) {
                body = body
                    .child(section_label("Input", &theme))
                    .child(mono_block(input, mono, &theme));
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

fn plan_card(items: &[PlanItem], theme: &Theme) -> impl IntoElement {
    let completed = items.iter().filter(|item| item.status == PlanItemStatus::Completed).count();
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .w_full()
        .px_4()
        .py_3()
        .rounded(px(10.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.bg_raised)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .pb_1()
                .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child("Plan"))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme.text_faint)
                        .child(format!("{completed} of {} done", items.len())),
                ),
        )
        .children(items.iter().map(|item| {
            let text = div().flex_1().min_w_0().text_size(px(13.5)).line_height(relative(1.45));
            let text = match item.status {
                PlanItemStatus::Completed => text.text_color(theme.text_muted).line_through(),
                PlanItemStatus::InProgress => text.font_weight(FontWeight::MEDIUM),
                PlanItemStatus::Pending => text,
            };
            div()
                .flex()
                .items_start()
                .gap_2()
                .child(plan_check(item.status, theme))
                .child(text.child(item.content.clone()))
        }))
}

fn plan_check(status: PlanItemStatus, theme: &Theme) -> impl IntoElement {
    let check = div()
        .mt(px(2.5))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(15.))
        .rounded_full()
        .border_1()
        .text_size(px(9.))
        .line_height(px(15.));
    match status {
        PlanItemStatus::Completed => {
            check.bg(theme.accent).border_color(theme.accent).text_color(theme.bg).child("✓")
        }
        PlanItemStatus::InProgress => check
            .border_color(theme.accent)
            .child(div().size(px(7.)).rounded_full().bg(theme.accent)),
        PlanItemStatus::Pending => check.border_color(theme.text_faint),
    }
}

fn error_notice(error: &ErrorNotice, theme: &Theme) -> impl IntoElement {
    let message =
        if error.fatal { format!("Fatal: {}", error.message) } else { error.message.clone() };
    notice("!", message, theme.danger, theme.danger_soft)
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
    notice("i", message, theme.warn, theme.warn_soft)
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
            notice("⇄", message, theme.accent, theme.bg_hover)
        }
        AccountChange::NoneAvailable { resets_at: Some(t) } => notice(
            "i",
            format!(
                "Every account is at its limit. This chat waits and continues by itself ({}).",
                lowercase_first(&resets_in(*t))
            ),
            theme.warn,
            theme.warn_soft,
        ),
        AccountChange::NoneAvailable { resets_at: None } => notice(
            "!",
            "No account can run this chat. Sign in again, or enable or add an account in Settings."
                .to_string(),
            theme.danger,
            theme.danger_soft,
        ),
        AccountChange::Resumed { account } => {
            notice("✓", format!("Continuing on {account}."), theme.success, theme.bg_hover)
        }
    }
}

fn notice(
    glyph: &'static str,
    message: String,
    color: gpui::Rgba,
    tint: gpui::Rgba,
) -> impl IntoElement {
    div()
        .flex()
        .items_start()
        .gap_2()
        .w_full()
        .px_3()
        .py_2()
        .rounded(px(8.))
        .bg(tint)
        .text_size(px(13.5))
        .line_height(relative(1.5))
        .text_color(color)
        .child(
            div()
                .mt(px(2.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(16.))
                .rounded_full()
                .border_1()
                .border_color(color)
                .text_size(px(10.))
                .line_height(px(16.))
                .font_weight(FontWeight::BOLD)
                .child(glyph),
        )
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

fn action_button(
    id: &'static str,
    glyph: &'static str,
    bg: gpui::Rgba,
    text: gpui::Rgba,
    enabled: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(32.))
        .rounded(px(9.))
        .bg(bg)
        .text_color(text)
        .text_size(px(15.))
        .font_weight(FontWeight::BOLD)
        .when(enabled, |button| button.cursor_pointer().hover(|style| style.opacity(0.88)))
        .child(glyph)
}

fn status_dot(status: ChatStatus, theme: &Theme) -> impl IntoElement {
    div().flex_none().size(px(8.)).rounded_full().bg(status_color(status, theme))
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
        1_000..1_000_000 => format!("{:.1}k", n as f64 / 1_000.),
        _ => format!("{:.1}M", n as f64 / 1_000_000.),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tail_lines_keeps_the_end() {
        assert_eq!(tail_lines("a\nb\nc\n", 5), ("a\nb\nc", 0));
        assert_eq!(tail_lines("a\nb\nc\nd", 2), ("c\nd", 2));
        assert_eq!(tail_lines("", 2), ("", 0));
    }

    #[test]
    fn compact_numbers() {
        assert_eq!(compact_number(999), "999");
        assert_eq!(compact_number(12_400), "12.4k");
        assert_eq!(compact_number(2_500_000), "2.5M");
    }
}
