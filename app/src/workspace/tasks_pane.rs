//! Side pane → Session, below the overview: the Background tasks list (a
//! card per running subagent or command with its steps, then the finished
//! ones), a subagent's own steps (its messages and grouped tool calls, like
//! a chat) and a Bhippi terminal's live output. Each has a back arrow to
//! the overview.

use bhippi_ui::kit::Ellipsis as _;
use std::time::Duration;

use bhippi_protocol::{ChatStatus, TaskKind};
use bhippi_terminal::TabId;
use bhippi_ui::chat_view::{elapsed_label, task_color};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::{RADIUS, RADIUS_SM, TEXT_META, TEXT_UI, TOOLBAR_H, Theme, mono_font};
use bhippi_ui::transcript::{TaskInfo, TaskState, ToolState, TranscriptItem};
use bhippi_ui::{ChatView, ChatViewEvent};
use gpui::{
    AnyElement, AppContext as _, Context, Entity, FontWeight, SharedString, Task, Window, div,
    prelude::*, px,
};

use super::{PaneTab, Workspace};

/// Steps a running card lists before "Show more".
const STEPS_SHOWN: usize = 10;

/// What the Session pane shows.
#[derive(Default)]
pub(super) enum SessionView {
    #[default]
    Overview,
    /// Background tasks of the chat, running then finished.
    Tasks { chat_id: String },
    /// One subagent's own steps, in a read-only chat view.
    Task { chat_id: String, task_id: String, view: Entity<ChatView>, loaded: usize },
    /// A Bhippi terminal's live output.
    Terminal(TabId),
}

/// The Session pane's state besides the overview's.
#[derive(Default)]
pub(super) struct TasksState {
    pub view: SessionView,
    /// Opened disclosures in the task list, by key.
    pub open: std::collections::HashSet<String>,
    /// Finished tasks the trash button cleared from the list (this session).
    pub cleared: std::collections::HashSet<String>,
    /// Redraws once a second while something runs (elapsed times, new steps).
    pub ticker: Option<Task<()>>,
    /// The last part of each opened background command's output file, by
    /// path, read again only when the file changed.
    pub outputs: std::cell::RefCell<std::collections::HashMap<String, OutputTail>>,
}

/// A background command's output file as last read.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct OutputTail {
    len: u64,
    modified: Option<std::time::SystemTime>,
    text: String,
}

/// How much of an output file's end the list shows.
const OUTPUT_TAIL_BYTES: u64 = 16 * 1024;

/// How a finished task ended, as its row shows it: an icon and a short label
/// ("Done", "Failed · exit 1", "Stopped", "Unknown"); `None` while it runs.
pub(super) fn end_badge(state: TaskState, summary: Option<&str>) -> Option<(Icon, String)> {
    let code = summary.and_then(bhippi_protocol::background::exit_code);
    let glyph = match state {
        TaskState::Running => return None,
        TaskState::Completed => Icon::CircleCheck,
        TaskState::Failed => Icon::AlertCircle,
        TaskState::Stopped => Icon::Stop,
        TaskState::Unknown => Icon::CircleDashed,
    };
    let label = match (state, code) {
        (TaskState::Failed, Some(code)) => format!("Failed · exit {code}"),
        (TaskState::Completed, Some(code)) if code != 0 => format!("Done · exit {code}"),
        _ => state.label().to_string(),
    };
    Some((glyph, label))
}

/// The badge's tooltip: the agent's own words when it gave some.
pub(super) fn end_note(state: TaskState, summary: Option<&str>) -> String {
    if let Some(summary) = summary.map(str::trim).filter(|s| !s.is_empty()) {
        return summary.to_string();
    }
    match state {
        TaskState::Running => "Running",
        TaskState::Completed => "Finished",
        TaskState::Failed => "Failed",
        TaskState::Stopped => "Stopped",
        TaskState::Unknown => "Its session ended before it reported back",
    }
    .to_string()
}

/// The text of an output file's last `bytes` (`cut`: the read started past
/// the file's beginning, so the first, partial line is dropped).
fn tail_text(bytes: &[u8], cut: bool) -> String {
    let text = String::from_utf8_lossy(bytes);
    let text = if cut { text.split_once('\n').map_or("", |(_, rest)| rest) } else { &text };
    text.trim_end().to_string()
}

/// Reads the end of a background command's output file (read only, and
/// only a path the CLI named as its `.output` file).
fn read_tail(path: &std::path::Path, len: u64) -> Option<String> {
    use std::io::{Read as _, Seek as _, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let start = len.saturating_sub(OUTPUT_TAIL_BYTES);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    file.take(OUTPUT_TAIL_BYTES).read_to_end(&mut bytes).ok()?;
    Some(tail_text(&bytes, start > 0))
}

/// "Opus 5.5" from "claude-opus-5-5" (dates and the vendor dropped);
/// other ids as they are.
pub(super) fn model_label(id: &str) -> String {
    let Some(rest) = id.strip_prefix("claude-") else { return id.to_string() };
    let mut name = String::new();
    let mut version = Vec::new();
    for part in rest.split('-') {
        if part.len() >= 8 && part.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        if part.chars().all(|c| c.is_ascii_digit()) {
            version.push(part);
        } else if name.is_empty() {
            let mut chars = part.chars();
            name =
                chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default();
        }
    }
    if version.is_empty() { name } else { format!("{name} {}", version.join(".")) }
}

/// "43m", "6s", "2h": the overview's short elapsed time.
pub(super) fn short_elapsed(ms: u64) -> String {
    let s = ms / 1000;
    match s {
        0..60 => format!("{s}s"),
        60..3600 => format!("{}m", s / 60),
        _ => format!("{}h", s / 3600),
    }
}

impl Workspace {
    /// The live view holding a chat's tasks: its pane, or the view another
    /// window showed it in (the Orchestrator bubble).
    pub(super) fn task_source(&self, chat_id: &str) -> Option<&Entity<ChatView>> {
        self.chat_view(chat_id).or_else(|| {
            self.external_task_view.as_ref().filter(|(id, _)| id == chat_id).map(|(_, v)| v)
        })
    }

    /// A subagent row clicked in a chat shown outside the panes (the
    /// Orchestrator bubble): its steps open in this window's Session pane.
    pub fn open_external_task(
        &mut self,
        chat_id: &str,
        task_id: &str,
        view: Entity<ChatView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.external_task_view = Some((chat_id.to_string(), view));
        self.open_task(chat_id, task_id, window, cx);
    }

    /// Shows a subagent's steps in the Session pane.
    pub(super) fn open_task(
        &mut self,
        chat_id: &str,
        task_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let events = self
            .task_source(chat_id)
            .and_then(|v| v.read(cx).transcript().task(task_id).map(|t| t.events.clone()))
            .unwrap_or_default();
        let view = cx.new(|cx| {
            let mut view = ChatView::new(window, cx);
            view.set_header_visible(false, cx);
            view.set_read_only(true, cx);
            view.load(events.clone(), cx);
            view
        });
        // A nested subagent inside this one opens the same way.
        let chat = chat_id.to_string();
        cx.subscribe_in(&view, window, move |this, _, event, window, cx| {
            if let ChatViewEvent::OpenTask { task_id } = event {
                this.open_nested_task(&chat, task_id, window, cx);
            }
        })
        .detach();
        self.tasks.view = SessionView::Task {
            chat_id: chat_id.to_string(),
            task_id: task_id.to_string(),
            view,
            loaded: events.len(),
        };
        self.show_panel(PaneTab::Session, window, cx);
        self.sync_tasks_ticker(cx);
        cx.notify();
    }

    /// A subagent started by a subagent: its events live in its parent's.
    fn open_nested_task(
        &mut self,
        chat_id: &str,
        task_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let SessionView::Task { task_id: parent, .. } = &self.tasks.view else { return };
        let parent = parent.clone();
        let events = self.task_source(chat_id).and_then(|v| {
            let transcript = v.read(cx).transcript();
            let parent = transcript.task(&parent)?;
            parent.steps.task(task_id).map(|t| t.events.clone())
        });
        let Some(events) = events else { return };
        let view = cx.new(|cx| {
            let mut view = ChatView::new(window, cx);
            view.set_header_visible(false, cx);
            view.set_read_only(true, cx);
            view.load(events.clone(), cx);
            view
        });
        // Not followed live (the parent's view is), but complete when opened.
        self.tasks.view = SessionView::Task {
            chat_id: chat_id.to_string(),
            task_id: task_id.to_string(),
            view,
            loaded: usize::MAX,
        };
        cx.notify();
    }

    pub(super) fn open_task_list(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        self.tasks.view = SessionView::Tasks { chat_id: chat_id.to_string() };
        self.sync_tasks_ticker(cx);
        cx.notify();
    }

    fn open_terminal_output(&mut self, id: TabId, cx: &mut Context<Self>) {
        self.tasks.view = SessionView::Terminal(id);
        self.sync_tasks_ticker(cx);
        cx.notify();
    }

    fn session_back(&mut self, cx: &mut Context<Self>) {
        self.tasks.view = match &self.tasks.view {
            SessionView::Task { chat_id, .. } => SessionView::Tasks { chat_id: chat_id.clone() },
            _ => SessionView::Overview,
        };
        cx.notify();
    }

    /// Feeds the open subagent view the steps that arrived since, and keeps
    /// the once-a-second redraw going while anything runs.
    pub(super) fn sync_session_view(&mut self, cx: &mut Context<Self>) {
        if let SessionView::Task { chat_id, task_id, view, loaded } = &mut self.tasks.view
            && *loaded != usize::MAX
        {
            let events = self.panes.iter().find(|p| &p.chat_id == chat_id).and_then(|p| {
                let transcript = p.view.read(cx).transcript();
                transcript.task(task_id).map(|t| t.events[(*loaded).min(t.events.len())..].to_vec())
            });
            if let Some(events) = events.filter(|e| !e.is_empty()) {
                *loaded += events.len();
                view.update(cx, |view, cx| {
                    for event in &events {
                        view.push(event, cx);
                    }
                });
            }
        }
        self.sync_tasks_ticker(cx);
    }

    fn sync_tasks_ticker(&mut self, cx: &mut Context<Self>) {
        let shown = self.is_panel_open(PaneTab::Session) || self.is_panel_open(PaneTab::Tasks);
        // Any open chat's: the Tasks panel lists them all.
        let running = self.panes.iter().any(|p| {
            p.view.read(cx).transcript().tasks().iter().any(|t| t.state == TaskState::Running)
        }) || matches!(self.tasks.view, SessionView::Terminal(_));
        if shown && running {
            if self.tasks.ticker.is_none() {
                self.tasks.ticker = Some(cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(Duration::from_secs(1)).await;
                        if this.update(cx, |_, cx| cx.notify()).is_err() {
                            break;
                        }
                    }
                }));
            }
        } else {
            self.tasks.ticker = None;
        }
    }

    /// The Session pane when it is not on the overview; `None` for the overview.
    pub(super) fn render_session_subview(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        match &self.tasks.view {
            SessionView::Overview => None,
            SessionView::Tasks { chat_id } => Some(self.render_task_list(chat_id, true, theme, cx)),
            SessionView::Task { chat_id, task_id, view, .. } => {
                Some(self.render_task_detail(chat_id, task_id, view, theme, cx))
            }
            SessionView::Terminal(id) => Some(self.render_terminal_output(*id, theme, cx)),
        }
    }

    /// The row above a sub-view: ← title … actions ×.
    fn subview_header(
        &self,
        title: impl IntoElement,
        actions: Option<AnyElement>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .h(px(TOOLBAR_H))
            .px_2()
            .border_b_1()
            .border_color(theme.border)
            .child(
                small_button("session-back", Icon::ArrowLeft, theme)
                    .on_click(cx.listener(|this, _, _, cx| this.session_back(cx))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ellipsis()
                    .text_size(px(TEXT_UI))
                    .font_weight(FontWeight::MEDIUM)
                    .child(title),
            )
            .children(actions)
            .child(small_button("session-sub-close", Icon::Close, theme).on_click(cx.listener(
                |this, _, _, cx| {
                    this.tasks.view = SessionView::Overview;
                    cx.notify();
                },
            )))
            .into_any_element()
    }

    /// The Background tasks list; `in_session`: inside the Session panel,
    /// under a back/close row (the Tasks panel has its own header).
    pub(super) fn render_task_list(
        &self,
        chat_id: &str,
        in_session: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tasks: Vec<TaskInfo> = self
            .task_source(chat_id)
            .map(|v| v.read(cx).transcript().tasks().to_vec())
            .unwrap_or_default();
        let now = bhippi_protocol::now_ms();
        let running: Vec<&TaskInfo> =
            tasks.iter().filter(|t| t.state == TaskState::Running).collect();
        let finished: Vec<&TaskInfo> = tasks
            .iter()
            .filter(|t| t.state != TaskState::Running && !self.tasks.cleared.contains(&t.task_id))
            .collect();
        let failed = finished.iter().filter(|t| t.state == TaskState::Failed).count();

        let clear = div().id("tasks-clear").child(small_icon(Icon::Trash, theme)).on_click(
            cx.listener(move |this, _, _, cx| {
                let ids: Vec<String> = this
                    .focused_chat_id()
                    .and_then(|id| this.task_source(&id).cloned())
                    .map(|v| {
                        v.read(cx)
                            .transcript()
                            .tasks()
                            .iter()
                            .filter(|t| t.state != TaskState::Running)
                            .map(|t| t.task_id.clone())
                            .collect()
                    })
                    .unwrap_or_default();
                this.tasks.cleared.extend(ids);
                cx.notify();
            }),
        );
        // Only when there is something finished to clear.
        let clear = (!finished.is_empty()).then(|| {
            hover_box("tasks-clear-box", theme)
                .child(clear)
                .tooltip(bhippi_ui::kit::tooltip("Clear finished"))
                .into_any_element()
        });
        let header = if in_session {
            self.subview_header("Background tasks", clear, theme, cx)
        } else {
            div()
                .flex()
                .flex_none()
                .justify_end()
                .h(px(30.))
                .px_2()
                .pt_1()
                .children(clear)
                .into_any_element()
        };

        let team = self.render_chat_team(chat_id, true, theme, cx);
        if running.is_empty() && finished.is_empty() {
            if let Some(team) = team {
                return div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(header)
                    .child(
                        div()
                            .id("tasks-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .child(div().p_3().child(team)),
                    )
                    .into_any_element();
            }
            // ACP agents never report tasks: say so rather than "nothing".
            let detail = self.chats.iter().find(|c| c.id == chat_id).and_then(|chat| {
                crate::empty_states::tasks_detail(&chat.agent_id, &self.agent_name(&chat.agent_id))
            });
            return div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(header)
                .child(crate::empty_states::render_with(
                    crate::empty_states::EmptyKind::NoTasks,
                    detail,
                    theme,
                    cx.listener(|this, _, window, cx| {
                        this.show_panel(super::PaneTab::Terminal, window, cx);
                    }),
                ))
                .into_any_element();
        }
        let mut body = div().flex().flex_col().gap_3().p_3().children(team);
        body = body.child(section_label("Running", running.len(), theme));
        if running.is_empty() {
            body = body.child(
                div()
                    .text_size(px(TEXT_UI))
                    .text_color(theme.text_muted)
                    .child("No running tasks."),
            );
        }
        for task in &running {
            body = body.child(if task.kind == TaskKind::Command {
                self.render_command_task(chat_id, task, now, true, theme, cx)
            } else {
                self.render_task_card(chat_id, task, now, theme, cx)
            });
        }
        // Finished, folded until opened.
        let finished_key = "finished".to_string();
        let finished_open = self.tasks.open.contains(&finished_key);
        body = body.child(
            disclosure_row("tasks-finished", finished_open, theme)
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .text_size(px(TEXT_UI))
                        .text_color(theme.text_muted)
                        .child("Finished")
                        .child(div().text_color(theme.text_faint).child(finished.len().to_string()))
                        .when(failed > 0, |d| {
                            d.child("·").child(
                                div().text_color(theme.danger).child(format!("{failed} failed")),
                            )
                        }),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    toggle(&mut this.tasks.open, "finished");
                    cx.notify();
                })),
        );
        if finished_open {
            let mut list = div().flex().flex_col().pl_3();
            for task in finished.iter().rev() {
                list = list.child(if task.kind == TaskKind::Command {
                    self.render_command_task(chat_id, task, now, false, theme, cx)
                } else {
                    self.task_row(chat_id, task, now, theme, cx)
                });
            }
            body = body.child(list);
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(header)
            .child(div().id("tasks-scroll").flex_1().min_h_0().overflow_y_scroll().child(body))
            .into_any_element()
    }

    /// A running task: its name (opens it), elapsed time and stop button,
    /// then its steps folded under "N tasks".
    pub(super) fn render_task_card(
        &self,
        chat_id: &str,
        task: &TaskInfo,
        now: i64,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = task.task_id.clone();
        let elapsed = task.elapsed_ms(now).map(|ms| elapsed_label(ms / 1000)).unwrap_or_default();
        let open_id = id.clone();
        let open_chat = chat_id.to_string();
        let stop = task.stoppable.then(|| {
            let (chat, task_id) = (chat_id.to_string(), id.clone());
            hover_box(SharedString::from(format!("task-stop-{id}")), theme)
                .bg(theme.bg_hover)
                .child(div().size(px(8.)).rounded(px(1.5)).bg(theme.text))
                .tooltip(bhippi_ui::kit::tooltip("Stop"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.core.stop_task(&chat, &task_id);
                    cx.notify();
                }))
        });
        let top = div()
            .flex()
            .items_center()
            .gap_2()
            .min_h(px(40.))
            .px_3()
            .child(div().size(px(8.)).flex_none().rounded_full().bg(task_color(task.state, theme)))
            .child(
                div()
                    .id(SharedString::from(format!("task-open-{id}")))
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_1()
                    .cursor_pointer()
                    .text_size(px(TEXT_UI))
                    // The name takes the row's free width (`flex_1`): a name
                    // sized by its own text kept a narrow, cut-off width
                    // after the panel was made wider again.
                    .child(div().flex_1().min_w_0().ellipsis().child(task_label(&task.description)))
                    .child(
                        icon(Icon::ChevronRight)
                            .flex_none()
                            .size(px(13.))
                            .text_color(theme.text_faint),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if task_kind_is_agent(this, &open_chat, &open_id, cx) {
                            this.open_task(&open_chat, &open_id, window, cx);
                        }
                    })),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child(elapsed),
            )
            .children(stop);

        let steps = steps_of(task);
        let mut card = div()
            .flex()
            .flex_col()
            .rounded(px(RADIUS))
            .bg(theme.bg_raised)
            .border_1()
            .border_color(theme.border)
            .child(top);
        if !steps.is_empty() {
            let key = format!("steps:{id}");
            let open = self.tasks.open.contains(&key);
            let toggle_key = key.clone();
            card = card.child(div().h(px(1.)).bg(theme.border)).child(
                div()
                    .px_2()
                    .py_1()
                    .child(
                        disclosure_row(SharedString::from(format!("task-steps-{id}")), open, theme)
                            .child(div().text_size(px(TEXT_UI)).text_color(theme.text_muted).child(
                                format!(
                                    "{} {}",
                                    steps.len(),
                                    if steps.len() == 1 { "task" } else { "tasks" }
                                ),
                            ))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                toggle(&mut this.tasks.open, &toggle_key);
                                cx.notify();
                            })),
                    )
                    .when(open, |d| {
                        d.child(self.render_steps(chat_id, task, &steps, now, theme, cx))
                    }),
            );
        }
        card.into_any_element()
    }

    /// A task's steps by state (running, finished, failed), newest first.
    fn render_steps(
        &self,
        chat_id: &str,
        task: &TaskInfo,
        steps: &[Step],
        now: i64,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut col = div().flex().flex_col().pl_3();
        for (label, state) in [
            ("running", StepState::Running),
            ("finished", StepState::Done),
            ("failed", StepState::Failed),
        ] {
            let group: Vec<&Step> = steps.iter().filter(|s| s.state == state).rev().collect();
            if group.is_empty() {
                continue;
            }
            let key = format!("group:{}:{label}", task.task_id);
            // Groups start open; the key marks a closed one.
            let open = !self.tasks.open.contains(&key);
            let toggle_key = key.clone();
            col = col.child(
                disclosure_row(SharedString::from(key.clone()), open, theme)
                    .child(
                        div()
                            .text_size(px(TEXT_UI))
                            .text_color(if state == StepState::Failed {
                                theme.danger
                            } else {
                                theme.text_muted
                            })
                            .child(format!("{} {label}", group.len())),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        toggle(&mut this.tasks.open, &toggle_key);
                        cx.notify();
                    })),
            );
            if !open {
                continue;
            }
            let more_key = format!("more:{key}");
            let all = self.tasks.open.contains(&more_key);
            let shown = if all { group.len() } else { group.len().min(STEPS_SHOWN) };
            let mut list = div().flex().flex_col().pl_3();
            for step in &group[..shown] {
                list = list.child(self.step_row(chat_id, task, step, now, theme, cx));
            }
            if group.len() > STEPS_SHOWN {
                let more = more_key.clone();
                list = list.child(
                    div()
                        .id(SharedString::from(more_key))
                        .pl(px(20.))
                        .py_1()
                        .text_size(px(TEXT_UI))
                        .text_color(theme.text_muted)
                        .cursor_pointer()
                        .hover(|s| s.text_color(theme.text))
                        .child(if all { "Show less" } else { "Show more" })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            toggle(&mut this.tasks.open, &more);
                            cx.notify();
                        })),
                );
            }
            col = col.child(list);
        }
        col.into_any_element()
    }

    fn step_row(
        &self,
        chat_id: &str,
        task: &TaskInfo,
        step: &Step,
        now: i64,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let duration = step
            .nested_ms
            .or_else(|| task.step_ms(&step.id, now))
            .map(|ms| elapsed_label(ms / 1000))
            .unwrap_or_default();
        let hover = theme.bg_hover;
        let time =
            div().flex_none().text_size(px(TEXT_META)).text_color(theme.text_muted).child(duration);
        if step.nested {
            // A subagent inside the task: no chevron, "›" after its name.
            let (chat, id) = (chat_id.to_string(), step.id.clone());
            let parent = task.task_id.clone();
            return div()
                .id(SharedString::from(format!("step-{}", step.id)))
                .flex()
                .items_center()
                .gap_1()
                .min_h(px(32.))
                .pl(px(20.))
                .pr_2()
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .text_size(px(TEXT_UI))
                .child(div().flex_1().min_w_0().ellipsis().child(step.label.clone()))
                .child(
                    icon(Icon::ChevronRight).flex_none().size(px(13.)).text_color(theme.text_faint),
                )
                .child(time)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_task(&chat, &parent, window, cx);
                    this.open_nested_task(&chat, &id, window, cx);
                }))
                .into_any_element();
        }
        let key = format!("step:{}", step.id);
        let open = self.tasks.open.contains(&key);
        let toggle_key = key.clone();
        let mono = mono_font(cx);
        let detail = open.then(|| {
            let (output, cut) = if step.state == StepState::Running {
                tail(&step.output, 10)
            } else {
                (step.output.as_str(), false)
            };
            div()
                .flex()
                .flex_col()
                .gap_2()
                .ml(px(20.))
                .mr_2()
                .mb_2()
                .font(mono.clone())
                .text_size(px(TEXT_META))
                .text_color(theme.text_muted)
                .child(div().child(format!("$ {}", step.command)))
                .when(!step.output.is_empty(), |d| {
                    d.child(div().h(px(1.)).bg(theme.border)).child(
                        div()
                            .id(SharedString::from(format!("step-out-{}", step.id)))
                            .max_h(px(10. * 18.))
                            .overflow_y_scroll()
                            .when(cut, |d| d.child("…"))
                            .child(output.to_string()),
                    )
                })
        });
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .id(SharedString::from(format!("step-{}", step.id)))
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .min_h(px(32.))
                    .px_1()
                    .rounded(px(RADIUS_SM))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .text_size(px(TEXT_UI))
                    .child(
                        icon(if open { Icon::ChevronDown } else { Icon::ChevronRight })
                            .size(px(13.))
                            .text_color(theme.text_faint),
                    )
                    .child(div().flex_1().min_w_0().ellipsis().child(step.label.clone()))
                    .child(time)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        toggle(&mut this.tasks.open, &toggle_key);
                        cx.notify();
                    })),
            )
            .children(detail)
            .into_any_element()
    }

    /// A finished task in the list: status dot, name, time, ›.
    pub(super) fn task_row(
        &self,
        chat_id: &str,
        task: &TaskInfo,
        now: i64,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (chat, id) = (chat_id.to_string(), task.task_id.clone());
        let agent = task.kind == TaskKind::Agent;
        let hover = theme.bg_hover;
        div()
            .id(SharedString::from(format!("task-row-{}", task.task_id)))
            .flex()
            .items_center()
            .gap_2()
            .min_h(px(32.))
            .px_1()
            .rounded(px(RADIUS_SM))
            .when(agent, |r| r.cursor_pointer().hover(move |s| s.bg(hover)))
            .text_size(px(TEXT_UI))
            .child(div().size(px(8.)).flex_none().rounded_full().bg(task_color(task.state, theme)))
            .child(div().flex_1().min_w_0().ellipsis().child(task_label(&task.description)))
            .children(task.elapsed_ms(now).map(|ms| {
                div()
                    .flex_none()
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child(elapsed_label(ms / 1000))
            }))
            .children(end_badge_element(task, theme))
            .when(agent, |r| {
                r.child(icon(Icon::ChevronRight).size(px(13.)).text_color(theme.text_faint))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_task(&chat, &id, window, cx)
                    }))
            })
            .into_any_element()
    }

    /// A background command as one row: dot, a one-line label (Claude's
    /// description, else the command's first line), elapsed time and, while
    /// it runs, a stop button. A click opens the full command (with Copy)
    /// and its output under it; another click folds it again.
    pub(super) fn render_command_task(
        &self,
        chat_id: &str,
        task: &TaskInfo,
        now: i64,
        running: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = task.task_id.clone();
        let key = command_key(&id);
        let open = self.tasks.open.contains(&key);
        let hover = theme.bg_hover;
        let stop = (running && task.stoppable).then(|| {
            let (chat, task_id) = (chat_id.to_string(), id.clone());
            stop_square(SharedString::from(format!("cmd-stop-{id}")), theme).on_click(cx.listener(
                move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.core.stop_task(&chat, &task_id);
                    cx.notify();
                },
            ))
        });
        let row = div()
            .id(SharedString::from(format!("cmd-row-{id}")))
            .flex()
            .items_center()
            .gap_2()
            .min_h(px(32.))
            .px_1()
            .rounded(px(RADIUS_SM))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .text_size(px(TEXT_UI))
            .child(
                icon(if open { Icon::ChevronDown } else { Icon::ChevronRight })
                    .size(px(13.))
                    .text_color(theme.text_faint),
            )
            .child(div().size(px(8.)).flex_none().rounded_full().bg(task_color(task.state, theme)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ellipsis()
                    .child(task_label(&command_title(&task.description))),
            )
            .children(task.elapsed_ms(now).map(|ms| {
                div()
                    .flex_none()
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child(elapsed_label(ms / 1000))
            }))
            .children(end_badge_element(task, theme))
            .children(stop)
            .on_click(cx.listener(move |this, _, _, cx| {
                toggle(&mut this.tasks.open, &key);
                cx.notify();
            }));
        let detail = open.then(|| {
            let shown = self.command_of(chat_id, task, cx);
            let (command, output) = (shown.command, shown.output);
            let mono = mono_font(cx);
            let copy = command.clone();
            let facts = command_facts(task, shown.output_file.as_deref(), now, theme);
            let block = |id: String, text: String| {
                div()
                    .id(SharedString::from(id))
                    .max_h(px(COMMAND_MAX_H))
                    .overflow_y_scroll()
                    .px_2()
                    .py_1p5()
                    .rounded(px(RADIUS_SM))
                    .bg(theme.code_bg)
                    .font(mono.clone())
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child(text)
            };
            let no_output = output.trim().is_empty();
            div()
                .flex()
                .flex_col()
                .gap_1p5()
                .ml(px(20.))
                .mr_1()
                .mb_2()
                .child(facts)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_faint)
                        .child(div().flex_1().child("Command"))
                        .child(
                            hover_box(SharedString::from(format!("cmd-copy-{id}")), theme)
                                .size(px(22.))
                                .child(icon(Icon::Copy).size(px(13.)).text_color(theme.text_muted))
                                .tooltip(bhippi_ui::kit::tooltip("Copy command"))
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    bhippi_ui::outside::copy(
                                        cx,
                                        gpui::ClipboardItem::new_string(copy.clone()),
                                    );
                                }),
                        ),
                )
                .child(block(format!("cmd-text-{id}"), command))
                .child(
                    div()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_faint)
                        .child(if shown.from_file { "Output (end of file)" } else { "Output" }),
                )
                .child(if no_output {
                    div()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_muted)
                        .child(if task.state == TaskState::Running {
                            "No output yet."
                        } else {
                            "No output."
                        })
                        .into_any_element()
                } else {
                    block(format!("cmd-out-{id}"), output.trim_end().to_string()).into_any_element()
                })
        });
        div().flex().flex_col().child(row).children(detail).into_any_element()
    }

    /// A background command's full text and output: from its tool call in
    /// the chat (the task id is the call's id), else the task's own text.
    /// When the call named the file its output goes to (Claude Code's
    /// background commands), the output is that file's end.
    fn command_of(&self, chat_id: &str, task: &TaskInfo, cx: &gpui::App) -> CommandShown {
        let call = self.task_source(chat_id).and_then(|v| {
            v.read(cx).transcript().items().iter().find_map(|item| match item {
                TranscriptItem::Tool(tool)
                    if tool.tool_call_id == task.task_id
                        || task.task_id.strip_prefix("cmd-")
                            == Some(tool.tool_call_id.as_str()) =>
                {
                    Some(tool.clone())
                }
                _ => None,
            })
        });
        let command = call
            .as_ref()
            .and_then(|t| command_text(t.input.as_deref()))
            .unwrap_or_else(|| task.description.clone());
        let mut output = call.map(|t| t.output).unwrap_or_default();
        let output_file = bhippi_protocol::background::output_file(&output);
        let tail = output_file.as_deref().and_then(|path| self.output_tail(path));
        let from_file = tail.is_some();
        if let Some(tail) = tail {
            output = tail;
        } else if let Some(summary) = &task.summary
            && !output.contains(summary.as_str())
        {
            if !output.is_empty() {
                output.push('\n');
            }
            output.push_str(summary);
        }
        CommandShown { command, output, output_file, from_file }
    }

    /// The end of a background command's output file, read again only
    /// when its size or time changed; `None` when it cannot be read (gone
    /// with its session's temp folder, say).
    fn output_tail(&self, path: &str) -> Option<String> {
        let meta = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
        let (len, modified) = (meta.len(), meta.modified().ok());
        let mut cache = self.tasks.outputs.borrow_mut();
        if let Some(kept) = cache.get(path)
            && kept.len == len
            && kept.modified == modified
        {
            return Some(kept.text.clone());
        }
        let text = read_tail(std::path::Path::new(path), len)?;
        cache.insert(path.to_string(), OutputTail { len, modified, text: text.clone() });
        Some(text)
    }

    fn render_task_detail(
        &self,
        chat_id: &str,
        task_id: &str,
        view: &Entity<ChatView>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let task = self.task_source(chat_id).and_then(|v| {
            let transcript = v.read(cx).transcript();
            transcript
                .task(task_id)
                .cloned()
                .or_else(|| transcript.tasks().iter().find_map(|t| t.steps.task(task_id).cloned()))
        });
        let Some(task) = task else {
            return super::diff_pane::empty_state(Icon::Agent, "Subagent not found", "", theme);
        };
        let (files, added, removed) = task.changes();
        let now = bhippi_protocol::now_ms();
        let title = div()
            .flex()
            .items_center()
            .gap_2()
            .min_w_0()
            .child(div().size(px(8.)).flex_none().rounded_full().bg(task_color(task.state, theme)))
            .child(div().min_w_0().ellipsis().child(task_label(&task.description)));
        let header = self.subview_header(title, None, theme, cx);
        let meta = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap_x_2()
            .px_4()
            .pt_2()
            .text_size(px(TEXT_META))
            .text_color(theme.text_muted)
            .children(task.model.as_deref().map(|m| format!("Model {}", model_label(m))))
            .children(task.subagent_type.clone())
            .when(files > 0, |d| {
                d.child(format!("{files} {}", if files == 1 { "file" } else { "files" }))
                    .when(added > 0, |d| {
                        d.child(div().text_color(theme.diff_add).child(format!("+{added}")))
                    })
                    .when(removed > 0, |d| {
                        d.child(div().text_color(theme.diff_del).child(format!("−{removed}")))
                    })
            })
            .children(task.elapsed_ms(now).map(|ms| elapsed_label(ms / 1000)))
            .children(task.summary.clone());
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(header)
            .child(meta)
            .child(div().flex().flex_col().flex_1().min_h_0().child(view.clone()))
            .into_any_element()
    }

    fn render_terminal_output(
        &self,
        id: TabId,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (title, text, running) = match &self.terminals {
            Some(tabs) => {
                let tabs = tabs.read(cx);
                let title =
                    tabs.title(id).map(|t| t.to_string()).unwrap_or_else(|| "Terminal".into());
                let text =
                    tabs.view(id).map(|v| v.read(cx).terminal().screen_text()).unwrap_or_default();
                (title, text, tabs.exit_status(id).is_none())
            }
            None => ("Terminal".into(), String::new(), false),
        };
        let header = self.subview_header(title, None, theme, cx);
        let text = text.trim_end().to_string();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(header)
            .child(
                div()
                    .id("terminal-output")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_3()
                    .font(mono_font(cx))
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child(if text.is_empty() { "No output yet.".to_string() } else { text })
                    .when(!running, |d| {
                        d.child(div().pt_2().text_color(theme.text_faint).child("Exited."))
                    }),
            )
            .into_any_element()
    }

    /// The overview's Background tasks: running ones (click to open), then
    /// "N finished · M failed" (opens the list).
    pub(super) fn render_task_summary(
        &self,
        chat_id: &str,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tasks: Vec<TaskInfo> = self
            .task_source(chat_id)
            .map(|v| v.read(cx).transcript().tasks().to_vec())
            .unwrap_or_default();
        let now = bhippi_protocol::now_ms();
        let mut col = div().flex().flex_col().gap_0p5();
        let (mut finished, mut failed, mut running) = (0usize, 0usize, 0usize);
        for task in &tasks {
            match task.state {
                TaskState::Running => {
                    running += 1;
                    let (chat, id) = (chat_id.to_string(), task.task_id.clone());
                    let agent = task.kind == TaskKind::Agent;
                    let stop = task.stoppable.then(|| {
                        let (chat, id) = (chat.clone(), id.clone());
                        stop_square(SharedString::from(format!("ov-stop-{id}")), theme).on_click(
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.core.stop_task(&chat, &id);
                            }),
                        )
                    });
                    col = col.child(
                        summary_row(
                            SharedString::from(format!("ov-task-{}", task.task_id)),
                            if agent { Icon::Agent } else { Icon::Terminal },
                            task_label(&task.description),
                            task.elapsed_ms(now).map(short_elapsed),
                            theme,
                        )
                        .children(stop)
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                if agent {
                                    this.open_task(&chat, &id, window, cx);
                                } else {
                                    // The list, with this command opened.
                                    this.tasks.open.insert(command_key(&id));
                                    this.open_task_list(&chat, cx);
                                }
                            },
                        )),
                    );
                }
                TaskState::Failed => failed += 1,
                _ => finished += 1,
            }
        }
        if let Some(terminals) = &self.terminals {
            let tabs = terminals.read(cx);
            for id in tabs.tab_ids() {
                let title =
                    tabs.title(id).map(|t| t.to_string()).unwrap_or_else(|| "Terminal".into());
                match tabs.exit_status(id) {
                    None => {
                        running += 1;
                        let terminals = terminals.clone();
                        col = col.child(
                            summary_row(
                                SharedString::from(format!("ov-term-{}", id.0)),
                                Icon::Terminal,
                                title,
                                None,
                                theme,
                            )
                            .child(
                                stop_square(
                                    SharedString::from(format!("ov-term-stop-{}", id.0)),
                                    theme,
                                )
                                .on_click(move |_, window, cx| {
                                    cx.stop_propagation();
                                    terminals.update(cx, |t, cx| t.close(id, window, cx));
                                }),
                            )
                            .on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.open_terminal_output(id, cx)
                                }),
                            ),
                        );
                    }
                    Some(status) if status.success() => finished += 1,
                    Some(_) => failed += 1,
                }
            }
        }
        if let Some(team) = self.render_chat_team(chat_id, false, theme, cx) {
            col = col.child(team);
        } else if running == 0 && finished + failed == 0 {
            col = col.child(
                div().text_size(px(TEXT_UI)).text_color(theme.text_muted).child("Nothing running."),
            );
        }
        if finished + failed > 0 {
            let chat = chat_id.to_string();
            col = col.child(
                summary_row(
                    "ov-finished",
                    Icon::Agent,
                    format!("{} finished", finished + failed),
                    None,
                    theme,
                )
                .when(failed > 0, |r| {
                    r.child(
                        div()
                            .flex_none()
                            .text_size(px(TEXT_META))
                            .text_color(theme.danger)
                            .child(format!("{failed} failed")),
                    )
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.tasks.open.insert("finished".into());
                    this.open_task_list(&chat, cx);
                })),
            );
        }
        col.into_any_element()
    }

    /// Direct sub-chats only. Handoffs also have a parent but are independent sessions.
    pub(super) fn render_chat_team(
        &self,
        chat_id: &str,
        full: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let parent = self.chats.iter().find(|c| c.id == chat_id)?;
        let members: Vec<_> = self
            .chats
            .iter()
            .filter(|c| {
                !c.archived
                    && c.project_id == parent.project_id
                    && c.parent_chat_id.as_deref() == Some(chat_id)
                    && c.origin.is_subchat()
            })
            .collect();
        if members.is_empty() {
            return None;
        }

        // Start folded in the overview and expanded in the full task list.
        let key = format!("team-{full}-{chat_id}");
        let expanded = full != self.tasks.open.contains(&key);
        let busy = |status: ChatStatus| {
            matches!(status, ChatStatus::Running | ChatStatus::Waiting | ChatStatus::Queued)
        };
        let busy_ids: Vec<String> =
            members.iter().filter(|c| busy(c.status)).map(|c| c.id.clone()).collect();

        // Counts on the header line: a coloured dot and the number, so they
        // fit a narrow panel; the state's name is in the tooltip (and on
        // each member's row).
        let mut counts = div().flex().flex_none().items_center().gap_2p5();
        for status in [
            ChatStatus::Running,
            ChatStatus::Waiting,
            ChatStatus::Idle,
            ChatStatus::Queued,
            ChatStatus::Done,
            ChatStatus::Error,
        ] {
            let count = members.iter().filter(|c| c.status == status).count();
            if count == 0 {
                continue;
            }
            counts = counts.child(
                div()
                    .id(SharedString::from(format!("team-count-{chat_id}-{}", status.as_str())))
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_size(px(TEXT_META))
                    .child(div().size(px(6.)).rounded_full().bg(team_state_color(status, theme)))
                    .child(div().text_color(theme.text).child(count.to_string()))
                    .tooltip(bhippi_ui::kit::tooltip(format!("{count} {}", status.as_str()))),
            );
        }

        let mut header = disclosure_row(key.clone(), expanded, theme)
            .child(small_icon(Icon::Agent, theme))
            .text_size(px(TEXT_UI))
            .child("Team")
            .child(div().text_color(theme.text_muted).child(members.len().to_string()))
            .child(div().flex_1())
            .child(counts)
            .tooltip(bhippi_ui::kit::tooltip(if expanded { "Hide team" } else { "Show team" }))
            .on_click(cx.listener(move |this, _, _, cx| {
                toggle(&mut this.tasks.open, &key);
                cx.notify();
            }));
        // Pinned global Stop: ends every working member's turn.
        if !busy_ids.is_empty() {
            let ids = busy_ids.clone();
            header = header.child(
                stop_button(SharedString::from(format!("team-stop-all-{chat_id}")), theme)
                    .tooltip(bhippi_ui::kit::tooltip(format!(
                        "Stop the team ({} working)",
                        ids.len()
                    )))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        for id in &ids {
                            this.core.interrupt(id);
                        }
                        cx.notify();
                    })),
            );
        }
        let mut card = div()
            .flex()
            .flex_col()
            .flex_none()
            .min_w_0()
            .p_1()
            .bg(theme.bg_raised)
            .border_1()
            .border_color(theme.border)
            .rounded(px(RADIUS))
            .child(header);
        if expanded {
            // Grouped by workstream (the member's team role).
            let role_of = |member: &bhippi_protocol::Chat| {
                if member.origin == bhippi_protocol::ChatOrigin::SubChat {
                    self.hub().team_role(&member.id).unwrap_or("Helper")
                } else {
                    "Manual sub-chat"
                }
            };
            let mut groups: Vec<(&'static str, Vec<&bhippi_protocol::Chat>)> = Vec::new();
            for member in &members {
                let role = role_of(member);
                match groups.iter_mut().find(|(r, _)| *r == role) {
                    Some((_, list)) => list.push(member),
                    None => groups.push((role, vec![member])),
                }
            }
            groups.sort_by_key(|(role, _)| *role);
            // One workstream needs no heading: each row names its role.
            let headings = groups.len() > 1;
            let mut list = div().flex().flex_col();
            for (role, group) in groups {
                if headings {
                    list = list.child(
                        div()
                            .px_1()
                            .pt_1()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_faint)
                            .child(format!("{role} · {}", group.len())),
                    );
                }
                for member in group {
                    list = list.child(self.render_team_member(member, role, !headings, theme, cx));
                }
            }
            card = card.child(list);
        }
        Some(card.into_any_element())
    }

    /// One team member on one line: its two letters, name, what it is
    /// doing now (from its live tool calls; else its agent, after its role
    /// when `show_role`), its state, and the Follow and Stop icon buttons.
    fn render_team_member(
        &self,
        member: &bhippi_protocol::Chat,
        role: &'static str,
        show_role: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = member.id.clone();
        let name = member.display_name().to_string();
        let agent = self.agent_name(&member.agent_id);
        let working =
            matches!(member.status, ChatStatus::Running | ChatStatus::Waiting | ChatStatus::Queued);
        let doing = self
            .surface_work
            .iter()
            .rev()
            .find(|(chat, ..)| *chat == member.id)
            .map(|(_, _, tab, label, _)| format!("{label} · {}", pane_name(*tab)));
        // The group heading names the role; the row says what it does now.
        let detail = doing.clone().unwrap_or_else(|| {
            if show_role { format!("{role} · {agent}") } else { agent.to_string() }
        });
        let state_color = team_state_color(member.status, theme);
        let green = gpui::rgba(0x3be47aff);
        let badge = div()
            .flex_none()
            .size(px(20.))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(9.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(bhippi_core::presence::badge(&member.planet_name));
        let badge = if working {
            badge
                .bg(gpui::linear_gradient(
                    90.,
                    gpui::linear_color_stop(gpui::rgba(0x14904aff), 0.),
                    gpui::linear_color_stop(gpui::rgba(0x0b6634ff), 1.),
                ))
                .text_color(gpui::rgba(0xffffffff))
        } else {
            badge.border_1().border_color(theme.border).text_color(theme.text_muted)
        };
        let open_id = id.clone();
        let mut row = div()
            .id(SharedString::from(format!("team-member-{id}")))
            .flex()
            .items_center()
            .gap_2()
            .min_w_0()
            .h(px(28.))
            .px_1()
            .rounded(px(RADIUS_SM))
            .hover(|s| s.bg(theme.bg_hover))
            .child(badge)
            .child(
                div()
                    .flex_none()
                    .max_w(px(140.))
                    .ellipsis()
                    .text_size(px(TEXT_UI))
                    .text_color(theme.text)
                    .child(name.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ellipsis()
                    .text_size(px(TEXT_META))
                    .text_color(if doing.is_some() { green } else { theme.text_muted })
                    .child(detail),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_size(px(TEXT_META))
                    .text_color(state_color)
                    .child(div().size(px(6.)).rounded_full().bg(state_color))
                    .child(member.status.as_str()),
            )
            .child(
                bhippi_ui::kit::icon_button_sm(
                    SharedString::from(format!("team-open-{id}")),
                    Icon::Eye,
                    theme,
                )
                .tooltip(bhippi_ui::kit::tooltip(format!("Follow {name}: open its chat")))
                .on_click(cx.listener(
                    move |this, event: &gpui::ClickEvent, window, cx| {
                        cx.stop_propagation();
                        let mode = this.click_mode(event.modifiers().control);
                        this.tasks.view = SessionView::Overview;
                        this.open_chat(&open_id, mode, window, cx);
                        cx.notify();
                    },
                )),
            );
        if working {
            let stop_id = id.clone();
            row = row.child(
                stop_button(SharedString::from(format!("team-stop-{id}")), theme)
                    .tooltip(bhippi_ui::kit::tooltip(format!("Stop {name}'s turn")))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.core.interrupt(&stop_id);
                        cx.notify();
                    })),
            );
        } else {
            // Keeps the Follow buttons in one column.
            row = row.child(div().flex_none().size(px(24.)));
        }
        row.tooltip(bhippi_ui::kit::tooltip(format!(
            "{name} · {role} · {agent} · {}",
            member.status.as_str()
        )))
        .into_any_element()
    }
}

/// A small Stop button: a red square, apart from the neutral Follow button.
fn stop_button(id: SharedString, theme: &Theme) -> gpui::Stateful<gpui::Div> {
    let hover = theme.danger_soft;
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(24.))
        .rounded(px(RADIUS_SM))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(icon(Icon::Square).size(px(12.)).text_color(theme.danger))
}

/// A team member's state colour: green working, amber waiting on the user,
/// red failed, muted otherwise.
fn team_state_color(status: ChatStatus, theme: &Theme) -> gpui::Rgba {
    match status {
        ChatStatus::Running => theme.accent_green,
        ChatStatus::Waiting => theme.warn,
        ChatStatus::Error => theme.danger,
        _ => theme.text_muted,
    }
}

/// The pane a tool call shows in, by name.
fn pane_name(tab: PaneTab) -> &'static str {
    match tab {
        PaneTab::Files => "Files",
        PaneTab::Browser => "Browser",
        PaneTab::Terminal => "Terminal",
        PaneTab::Mobile => "Mobile",
        PaneTab::Game => "Game",
        PaneTab::Diff => "Diff",
        _ => "Bhippi",
    }
}

impl Workspace {
    /// The smoke run's subagents: made-up events shown in the focused chat's
    /// view only (no agent runs them): three subagents (one still working,
    /// one done with edits, one failed) and a background command. `show`
    /// then opens the task list (`"tasks"`) or the first subagent's steps
    /// (`"detail"`).
    pub fn demo_subagents(&mut self, show: &str, window: &mut Window, cx: &mut Context<Self>) {
        use bhippi_protocol::{AgentEvent, TaskStatus, ToolKind};
        let Some(chat_id) = self.focused_chat_id() else { return };
        let Some(view) = self.chat_view(&chat_id).cloned() else { return };
        let now = bhippi_protocol::now_ms();
        let started = |id: &str, kind, description: &str, ago_s: i64| AgentEvent::TaskStarted {
            task_id: id.into(),
            kind,
            description: description.into(),
            subagent_type: Some("general-purpose".into()),
            model: Some("claude-opus-5-5".into()),
            started_at_ms: Some(now - ago_s * 1000),
            stoppable: true,
        };
        let step = |task: &str, event: AgentEvent, at_s: i64| AgentEvent::TaskEvent {
            task_id: task.into(),
            event: Box::new(event),
            at_ms: Some(now - at_s * 1000),
        };
        let bash = |id: &str, command: &str| AgentEvent::ToolStart {
            tool_call_id: id.into(),
            kind: ToolKind::Bash,
            title: command.into(),
            input: Some(serde_json::json!({ "command": command }).to_string()),
        };
        let end = |id: &str, ok: bool, output: &str| AgentEvent::ToolEnd {
            tool_call_id: id.into(),
            ok,
            output: Some(output.into()),
        };
        let edit = |id: &str, path: &str, old: &str, new: &str| AgentEvent::ToolStart {
            tool_call_id: id.into(),
            kind: ToolKind::Edit,
            title: format!("Edit {path}"),
            input: Some(
                serde_json::json!({ "file_path": path, "old_string": old, "new_string": new })
                    .to_string(),
            ),
        };
        let say = |id: &str, text: &str| AgentEvent::MessageDone {
            message_id: id.into(),
            text: text.into(),
        };
        let mut events = vec![
            started(
                "demo-a",
                bhippi_protocol::TaskKind::Agent,
                "Voice engines, Whisper, panel audit",
                2807,
            ),
            started(
                "demo-b",
                bhippi_protocol::TaskKind::Agent,
                "Panel consistency audit edits",
                800,
            ),
            started(
                "demo-c",
                bhippi_protocol::TaskKind::Agent,
                "Check the installer signature",
                600,
            ),
            started("demo-bg", bhippi_protocol::TaskKind::Command, "Run the dev server", 120),
            // A long script Claude gave no description: the adapter names the
            // task by the whole command, which the list cuts to one line.
            started("demo-py", bhippi_protocol::TaskKind::Command, DEMO_SCRIPT, 45),
            bash("demo-py", DEMO_SCRIPT),
            AgentEvent::ToolUpdate {
                tool_call_id: "demo-py".into(),
                output: "scanned 412 files\nwrote report.csv (37 rows)".into(),
            },
            step(
                "demo-a",
                say("a1", "Start the LLVM install in the background while I explore."),
                2790,
            ),
        ];
        for i in 0..14 {
            let id = format!("a-cmd-{i}");
            events.push(step(
                "demo-a",
                bash(
                    &id,
                    &format!("cargo check -p bhippi-voice --features local-whisper # pass {i}"),
                ),
                2700 - i * 120,
            ));
            events.push(step(
                "demo-a",
                end(
                    &id,
                    i != 5,
                    "    Checking bhippi-voice v0.1.0\n    Finished `dev` profile in 3.2s",
                ),
                2690 - i * 120,
            ));
        }
        events.extend([
            step("demo-a", say("a2", "Now stt.rs: resolution logic and create."), 900),
            step(
                "demo-a",
                edit("a-e1", "crates/bhippi-voice/src/stt.rs", "a\nb", "a\nb\nc\nd\ne"),
                880,
            ),
            step("demo-a", end("a-e1", true, ""), 870),
            step("demo-a", edit("a-e2", "crates/bhippi-voice/src/whisper.rs", "", "x\ny\nz"), 860),
            step("demo-a", end("a-e2", true, ""), 850),
            step("demo-a", bash("a-live", "cargo test -p bhippi-voice --no-fail-fast"), 40),
            step(
                "demo-a",
                AgentEvent::ToolUpdate {
                    tool_call_id: "a-live".into(),
                    output: (1..=24)
                        .map(|n| format!("test case_{n} ... ok"))
                        .collect::<Vec<_>>()
                        .join("\n"),
                },
                5,
            ),
            step("demo-b", say("b1", "Auditing the panes against the theme tokens."), 790),
            step("demo-b", edit("b-e1", "app/src/browser.rs", "a\nb\nc\nd", "a\nb"), 500),
            step("demo-b", end("b-e1", true, ""), 490),
            AgentEvent::TaskEnded {
                task_id: "demo-b".into(),
                status: TaskStatus::Completed,
                duration_ms: Some(800_000),
                summary: None,
            },
            step("demo-c", bash("c-1", "signtool verify /pa dist\\BhippiSetup.exe"), 590),
            step("demo-c", end("c-1", false, "SignTool Error: No signature found."), 585),
            AgentEvent::TaskEnded {
                task_id: "demo-c".into(),
                status: TaskStatus::Failed,
                duration_ms: Some(15_000),
                summary: Some("No signature on the installer.".into()),
            },
        ]);
        if show == "ended" {
            events.extend(demo_ended_commands(now));
        }
        view.update(cx, |view, cx| {
            for event in &events {
                view.push(event, cx);
            }
            view.scroll_to_bottom(cx);
        });
        match show {
            "tasks" => {
                self.show_panel(PaneTab::Session, window, cx);
                self.tasks.open.insert("steps:demo-a".into());
                self.tasks.open.insert("finished".into());
                self.tasks.open.insert("step:a-live".into());
                self.open_task_list(&chat_id, cx);
            }
            "detail" => self.open_task(&chat_id, "demo-a", window, cx),
            // Finished background commands, each saying how it ended, the
            // build opened (its facts and the end of its output file).
            "ended" => {
                self.show_panel(PaneTab::Session, window, cx);
                self.tasks.open.insert("finished".into());
                self.tasks.open.insert(command_key("demo-build"));
                self.open_task_list(&chat_id, cx);
            }
            // The list with the long script opened (full command, Copy, output).
            "commands" => {
                self.show_panel(PaneTab::Session, window, cx);
                self.tasks.open.insert(command_key("demo-py"));
                self.open_task_list(&chat_id, cx);
            }
            _ => self.show_panel(PaneTab::Session, window, cx),
        }
        cx.notify();
    }
}

/// The smoke run's finished background commands, shaped like the owner's
/// 2026-12-11 chat: a build that completed (its output file written to the
/// temp folder, as Claude Code does), a failed test run, a stopped dev
/// server, and a ship whose session ended before it reported back.
fn demo_ended_commands(now: i64) -> Vec<bhippi_protocol::AgentEvent> {
    use bhippi_protocol::{AgentEvent, TaskKind, TaskStatus, ToolKind};
    let file = std::env::temp_dir().join("bhippi-smoke-tasks").join("b9rk2x7qa.output");
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).ok();
    }
    let log: String = [
        "   Compiling ui-settings v9.0.72",
        "   Compiling mangavox v9.0.72",
        "    Finished `release` profile [optimized] target(s) in 6m 02s",
        "Made the installer: dist\\MangaVox-Setup-9.0.72.exe",
        "Made the update zip: dist\\MangaVox-9.0.72.zip",
        "ship exit True",
    ]
    .join("\n");
    std::fs::write(&file, log).ok();
    let mut events = Vec::new();
    let mut command = |id: &str, description: &str, cmd: &str, ago_s: i64, output: String| {
        events.push(AgentEvent::TaskStarted {
            task_id: id.into(),
            kind: TaskKind::Command,
            description: description.into(),
            subagent_type: None,
            model: None,
            started_at_ms: Some(now - ago_s * 1000),
            stoppable: true,
        });
        events.push(AgentEvent::ToolStart {
            tool_call_id: id.into(),
            kind: ToolKind::Bash,
            title: cmd.into(),
            input: Some(
                serde_json::json!({ "command": cmd, "description": description, "run_in_background": true })
                    .to_string(),
            ),
        });
        events.push(AgentEvent::ToolEnd {
            tool_call_id: id.into(),
            ok: true,
            output: Some(output),
        });
    };
    let started = |native: &str, path: &str| {
        format!(
            "Command running in background with ID: {native}. Output is being written to: {path}. You will be notified when it completes."
        )
    };
    command(
        "demo-ship",
        "Push to main, build the release and install it",
        "powershell.exe -NoProfile -File scripts/ship.ps1 > ship.log 2>&1; echo \"ship exit $?\"",
        4140,
        started("b3en1lqit", "C:\\gone\\tasks\\b3en1lqit.output"),
    );
    command(
        "demo-build",
        "Build 9.0.72 without installing (app stays open)",
        "powershell.exe -NoProfile -File scripts/ship.ps1 -NoInstall > build.log 2>&1",
        700,
        started("b9rk2x7qa", &file.to_string_lossy()),
    );
    command("demo-test", "Run the workspace tests", "cargo test --workspace", 300, String::new());
    command(
        "demo-dev",
        "Start the dev server on port 5180",
        "npm run dev -- --port 5180",
        900,
        String::new(),
    );
    events.extend([
        AgentEvent::TaskEnded {
            task_id: "demo-ship".into(),
            status: TaskStatus::Unknown,
            duration_ms: None,
            summary: Some("Its session ended before it reported back.".into()),
        },
        AgentEvent::TaskEnded {
            task_id: "demo-build".into(),
            status: TaskStatus::Completed,
            duration_ms: Some(682_000),
            summary: Some(
                "Background command \"Build 9.0.72 without installing (app stays open)\" completed (exit code 0)".into(),
            ),
        },
        AgentEvent::TaskEnded {
            task_id: "demo-test".into(),
            status: TaskStatus::Failed,
            duration_ms: Some(95_000),
            summary: Some("Background command \"Run the workspace tests\" failed with exit code 101".into()),
        },
        AgentEvent::TaskEnded {
            task_id: "demo-dev".into(),
            status: TaskStatus::Stopped,
            duration_ms: Some(600_000),
            summary: Some(
                "Background command \"Start the dev server on port 5180\" was stopped after reaching its background time limit".into(),
            ),
        },
    ]);
    events
}

/// The smoke run's long background script (a heredoc, as Claude writes them).
const DEMO_SCRIPT: &str = "python - <<'EOF'\nimport csv, os, sys\nfrom pathlib import Path\n\nroot = Path('crates')\nrows = []\nfor path in root.rglob('*.rs'):\n    text = path.read_text(encoding='utf-8')\n    rows.append((str(path), text.count('\\n'), text.count('unwrap(')))\n\nrows.sort(key=lambda r: -r[2])\nwith open('report.csv', 'w', newline='') as f:\n    w = csv.writer(f)\n    w.writerow(['file', 'lines', 'unwraps'])\n    w.writerows(rows)\nprint(f'scanned {len(rows)} files')\nprint(f'wrote report.csv ({sum(1 for r in rows if r[2])} rows)')\nEOF";

/// What an opened background command shows.
struct CommandShown {
    command: String,
    output: String,
    /// The file the CLI writes its output to, when it named one.
    output_file: Option<String>,
    /// `output` is that file's end.
    from_file: bool,
}

/// A finished task's end, right of its time: the state's icon and short
/// label in its colour, the agent's words on hover.
fn end_badge_element(task: &TaskInfo, theme: &Theme) -> Option<AnyElement> {
    let (glyph, label) = end_badge(task.state, task.summary.as_deref())?;
    let colour = task_color(task.state, theme);
    let text = if task.state == TaskState::Failed { theme.danger } else { theme.text_muted };
    Some(
        div()
            .id(SharedString::from(format!("task-end-{}", task.task_id)))
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .px_1p5()
            .h(px(20.))
            .rounded_full()
            .border_1()
            .border_color(theme.border)
            .text_size(px(TEXT_META))
            .text_color(text)
            .child(icon(glyph).size(px(12.)).text_color(colour))
            .child(label)
            .tooltip(bhippi_ui::kit::tooltip(end_note(task.state, task.summary.as_deref())))
            .into_any_element(),
    )
}

/// An opened command's facts as label / value pairs: how it ended (or that
/// it runs), how long, and where its output goes.
fn command_facts(
    task: &TaskInfo,
    output_file: Option<&str>,
    now: i64,
    theme: &Theme,
) -> AnyElement {
    let pair = |label: &'static str, value: AnyElement| {
        div()
            .flex()
            .items_center()
            .gap_2()
            .min_h(px(22.))
            .child(
                div()
                    .w(px(72.))
                    .flex_none()
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child(label),
            )
            .child(div().flex_1().min_w_0().text_size(px(TEXT_META)).child(value))
    };
    let status = match end_badge(task.state, task.summary.as_deref()) {
        Some((glyph, label)) => (glyph, label),
        None => (Icon::Loader, "Running".to_string()),
    };
    let status = div()
        .id(SharedString::from(format!("cmd-status-{}", task.task_id)))
        .flex()
        .items_center()
        .gap_1()
        .child(icon(status.0).size(px(12.)).text_color(task_color(task.state, theme)))
        .child(div().min_w_0().ellipsis().child(status.1))
        .tooltip(bhippi_ui::kit::tooltip(end_note(task.state, task.summary.as_deref())))
        .into_any_element();
    let time = match task.elapsed_ms(now) {
        Some(ms) => elapsed_label(ms / 1000),
        None => "Not known".to_string(),
    };
    let mut facts = div()
        .flex()
        .flex_col()
        .px_2()
        .py_1()
        .rounded(px(RADIUS_SM))
        .bg(theme.bg_raised)
        .border_1()
        .border_color(theme.border)
        .child(pair("Status", status))
        .child(pair(
            if task.state == TaskState::Running { "Running for" } else { "Took" },
            div().text_color(theme.text).child(time).into_any_element(),
        ));
    if let Some(path) = output_file {
        let name = std::path::Path::new(path)
            .file_name()
            .map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned());
        facts = facts.child(pair(
            "Output file",
            div()
                .id(SharedString::from(format!("cmd-file-{}", task.task_id)))
                .min_w_0()
                .ellipsis()
                .text_color(theme.text)
                .child(name)
                .tooltip(bhippi_ui::kit::tooltip(path.to_string()))
                .into_any_element(),
        ));
    }
    facts.into_any_element()
}

fn task_kind_is_agent(this: &Workspace, chat_id: &str, task_id: &str, cx: &gpui::App) -> bool {
    this.task_source(chat_id)
        .and_then(|v| v.read(cx).transcript().task(task_id).map(|t| t.kind == TaskKind::Agent))
        .unwrap_or(false)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StepState {
    Running,
    Done,
    Failed,
}

/// One step of a task: a tool call, or a subagent it started.
#[derive(Debug, Clone)]
struct Step {
    id: String,
    label: String,
    /// The full command (or input) shown when opened.
    command: String,
    output: String,
    state: StepState,
    nested: bool,
    nested_ms: Option<u64>,
}

fn steps_of(task: &TaskInfo) -> Vec<Step> {
    let now = bhippi_protocol::now_ms();
    let mut steps = Vec::new();
    for item in task.steps.items() {
        match item {
            TranscriptItem::Tool(tool) => {
                let command =
                    command_text(tool.input.as_deref()).unwrap_or_else(|| tool.title.clone());
                steps.push(Step {
                    id: tool.tool_call_id.clone(),
                    label: one_line(if tool.title.is_empty() { &command } else { &tool.title }),
                    command,
                    output: tool.output.clone(),
                    state: match tool.state {
                        ToolState::Running => StepState::Running,
                        ToolState::Ok => StepState::Done,
                        ToolState::Failed => StepState::Failed,
                    },
                    nested: false,
                    nested_ms: None,
                });
            }
            TranscriptItem::Subagents(group) => {
                for id in &group.task_ids {
                    if let Some(sub) = task.steps.task(id) {
                        steps.push(Step {
                            id: id.clone(),
                            label: sub.description.clone(),
                            command: String::new(),
                            output: String::new(),
                            state: match sub.state {
                                TaskState::Running => StepState::Running,
                                TaskState::Failed => StepState::Failed,
                                _ => StepState::Done,
                            },
                            nested: true,
                            nested_ms: sub.elapsed_ms(now),
                        });
                    }
                }
            }
            _ => {}
        }
    }
    steps
}

/// The `command` of a shell tool's JSON input.
fn command_text(input: Option<&str>) -> Option<String> {
    let raw = input?;
    let Ok(value) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Some(raw.to_owned());
    };
    match value.get("command")? {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Array(a) => {
            Some(a.iter().filter_map(|s| s.as_str()).collect::<Vec<_>>().join(" "))
        }
        _ => None,
    }
}

fn command_title(raw: &str) -> String {
    if raw.trim_start().starts_with("@'") || raw.trim_start().starts_with("@\"") {
        return if raw.contains("write_text(") || raw.contains("Set-Content") {
            "Update project files"
        } else if raw.contains("python") {
            "Run Python script"
        } else {
            "Run PowerShell script"
        }
        .into();
    }
    let script = raw
        .split([';', '\n'])
        .map(str::trim)
        .find(|s| {
            !s.is_empty()
                && !["$env:", "export ", "cd ", "Set-Location "].iter().any(|p| s.starts_with(p))
        })
        .unwrap_or(raw);
    let args: Vec<_> = script
        .split_whitespace()
        .take_while(|s| !s.contains('>') && *s != "&&" && *s != "|")
        .collect();
    match args.as_slice() {
        ["cargo", op, ..] => {
            let action = match *op {
                "test" => "Test",
                "build" => "Build",
                "clippy" => "Lint",
                "check" => "Check",
                "fmt" => "Format",
                "run" => "Run",
                _ => return script.to_owned(),
            };
            let names = args
                .windows(2)
                .filter(|a| matches!(a[0], "-p" | "--package"))
                .map(|a| a[1])
                .collect::<Vec<_>>();
            let scope = if names.is_empty() {
                if args.contains(&"--workspace") { "workspace" } else { "project" }.to_owned()
            } else {
                names.join(", ")
            };
            format!("{action} {scope}")
        }
        ["npm" | "pnpm" | "yarn", "run", name, ..] => format!("Run {name}"),
        ["git", op, ..] => format!("Git {op}"),
        ["python" | "python3" | "node", file, ..] if !file.starts_with('-') => {
            format!("Run {file}")
        }
        ["ffmpeg", ..] => format!("Process media - {}", args.last().unwrap_or(&"")),
        ["rg" | "Select-String", ..] => args
            .iter()
            .skip(1)
            .find(|s| !s.starts_with('-'))
            .map(|s| format!("Find {}", s.trim_matches(['\'', '"'])))
            .unwrap_or_else(|| "Search files".into()),
        ["Add-Content" | "Set-Content", file, ..] => format!("Update {file}"),
        ["(Get-Content", file, ..] => format!("Read {}", file.trim_end_matches(')')),
        ["Get-ChildItem", ..] => "List files".into(),
        ["Get-Content" | "cat", file, ..] => format!("Read {file}"),
        _ => script.to_owned(),
    }
}

#[cfg(test)]
#[test]
fn shell_task_names_and_details() {
    assert_eq!(
        command_title(
            "$env:CARGO_BUILD_JOBS=3; cargo test -p bhippi-adapters -p bhippi-mcp --lib *> target/log"
        ),
        "Test bhippi-adapters, bhippi-mcp"
    );
    assert_eq!(command_text(Some("cargo test")).as_deref(), Some("cargo test"));
    assert_eq!(command_title("Make four clips"), "Make four clips");
}

/// The longest a task's one-line label gets before "…".
const LABEL_CHARS: usize = 80;
/// The tallest an opened command or its output gets before it scrolls.
const COMMAND_MAX_H: f32 = 180.;

/// The task list's key for an opened background command.
fn command_key(task_id: &str) -> String {
    format!("cmd:{task_id}")
}

/// A task's label on one line: its first non-empty line, cut at
/// [`LABEL_CHARS`] with "…" (and "…" when more lines follow).
pub(super) fn task_label(description: &str) -> String {
    let mut lines = description.lines().map(str::trim).filter(|l| !l.is_empty());
    let Some(first) = lines.next() else { return "Background task".into() };
    let first = one_line(first);
    let more = lines.next().is_some();
    if first.chars().count() > LABEL_CHARS {
        let cut: String = first.chars().take(LABEL_CHARS - 1).collect();
        format!("{}…", cut.trim_end())
    } else if more {
        format!("{first} …")
    } else {
        first
    }
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The last `n` lines, and whether any were cut.
fn tail(text: &str, n: usize) -> (&str, bool) {
    let text = text.trim_end_matches('\n');
    let starts: Vec<usize> =
        std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1)).collect();
    if starts.len() <= n { (text, false) } else { (&text[starts[starts.len() - n]..], true) }
}

pub(super) fn toggle(set: &mut std::collections::HashSet<String>, key: &str) {
    if !set.remove(key) {
        set.insert(key.to_string());
    }
}

pub(super) fn section_label(label: &'static str, count: usize, theme: &Theme) -> impl IntoElement {
    div()
        .flex()
        .gap_1()
        .text_size(px(TEXT_UI))
        .text_color(theme.text_muted)
        .child(label)
        .child(div().text_color(theme.text_faint).child(count.to_string()))
}

pub(super) fn disclosure_row(
    id: impl Into<SharedString>,
    open: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let hover = theme.bg_hover;
    div()
        .id(id.into())
        .flex()
        .items_center()
        .gap_1p5()
        .min_h(px(28.))
        .px_1()
        .rounded(px(RADIUS_SM))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(
            icon(if open { Icon::ChevronDown } else { Icon::ChevronRight })
                .size(px(13.))
                .text_color(theme.text_faint),
        )
}

pub(super) fn small_icon(glyph: Icon, theme: &Theme) -> impl IntoElement {
    icon(glyph).size(px(15.)).text_color(theme.text_muted)
}

pub(super) fn hover_box(id: impl Into<SharedString>, theme: &Theme) -> gpui::Stateful<gpui::Div> {
    let hover = theme.bg_active;
    div()
        .id(id.into())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(24.))
        .rounded(px(RADIUS_SM))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
}

fn small_button(id: &'static str, glyph: Icon, theme: &Theme) -> gpui::Stateful<gpui::Div> {
    hover_box(id, theme).child(small_icon(glyph, theme))
}

fn stop_square(id: SharedString, theme: &Theme) -> gpui::Stateful<gpui::Div> {
    hover_box(id, theme)
        .size(px(22.))
        .child(div().size(px(8.)).rounded(px(1.5)).bg(theme.text))
        .tooltip(bhippi_ui::kit::tooltip("Stop"))
}

/// `icon  title  time`, a clickable row of the overview's Background tasks.
fn summary_row(
    id: impl Into<SharedString>,
    glyph: Icon,
    title: String,
    time: Option<String>,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let hover = theme.bg_hover;
    div()
        .id(id.into())
        .flex()
        .items_center()
        .gap_2p5()
        .min_h(px(30.))
        .px_1()
        .mx(px(-4.))
        .rounded(px(RADIUS_SM))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .text_size(px(TEXT_UI))
        .child(icon(glyph).size(px(15.)).text_color(theme.text_muted))
        .child(div().flex_1().min_w_0().ellipsis().child(title))
        .children(time.map(|t| {
            div().flex_none().text_size(px(TEXT_META)).text_color(theme.text_muted).child(t)
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finished_tasks_say_how_they_ended() {
        let badge = |state, summary: Option<&str>| end_badge(state, summary).map(|(_, l)| l);
        assert_eq!(badge(TaskState::Running, None), None);
        assert_eq!(
            badge(
                TaskState::Completed,
                Some("Background command \"Build\" completed (exit code 0)")
            )
            .as_deref(),
            Some("Done")
        );
        assert_eq!(
            badge(TaskState::Failed, Some("Background command \"x\" failed with exit code 101"))
                .as_deref(),
            Some("Failed · exit 101")
        );
        assert_eq!(badge(TaskState::Failed, None).as_deref(), Some("Failed"));
        assert_eq!(badge(TaskState::Stopped, None).as_deref(), Some("Stopped"));
        assert_eq!(badge(TaskState::Unknown, None).as_deref(), Some("Unknown"));
        assert!(matches!(end_badge(TaskState::Unknown, None), Some((Icon::CircleDashed, _))));
        // The tooltip: the agent's words, else what is known.
        assert_eq!(end_note(TaskState::Stopped, Some(" Stopped by you ")), "Stopped by you");
        assert_eq!(end_note(TaskState::Unknown, None), "Its session ended before it reported back");
    }

    #[test]
    fn an_output_file_shows_its_end() {
        assert_eq!(tail_text(b"one\ntwo\n", false), "one\ntwo");
        // Read from the middle: the partial first line goes.
        assert_eq!(tail_text(b"ne\ntwo\nthree\n", true), "two\nthree");
        assert_eq!(tail_text(b"no newline at all", true), "");
        let dir = std::env::temp_dir().join(format!("bhippi-tail-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("b3en1lqit.output");
        let long: String = (0..4000).map(|n| format!("line {n}\n")).collect();
        std::fs::write(&path, format!("{long}ship exit 0\n")).unwrap();
        let len = std::fs::metadata(&path).unwrap().len();
        let text = read_tail(&path, len).unwrap();
        assert!(text.ends_with("ship exit 0"));
        assert!(text.starts_with("line "), "starts at a whole line: {:?}", &text[..20]);
        assert!(text.len() as u64 <= OUTPUT_TAIL_BYTES);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn model_labels() {
        assert_eq!(model_label("claude-opus-5-5"), "Opus 5.5");
        assert_eq!(model_label("claude-sonnet-4-5-20250929"), "Sonnet 4.5");
        assert_eq!(model_label("claude-haiku-4"), "Haiku 4");
        assert_eq!(model_label("gpt-5"), "gpt-5");
    }

    #[test]
    fn short_times_and_tails() {
        assert_eq!(short_elapsed(6_400), "6s");
        assert_eq!(short_elapsed(43 * 60_000), "43m");
        assert_eq!(short_elapsed(2 * 3_600_000), "2h");
        assert_eq!(tail("a\nb\nc\n", 2), ("b\nc", true));
        assert_eq!(tail("a\nb", 5), ("a\nb", false));
        assert_eq!(command_text(Some(r#"{"command":"ls -la"}"#)).as_deref(), Some("ls -la"));
        assert_eq!(one_line("a\n  b"), "a b");
    }

    #[test]
    fn task_labels_are_one_short_line() {
        assert_eq!(task_label("Run the dev server"), "Run the dev server");
        assert_eq!(
            task_label("\n  python - <<'EOF'\nimport sys\nprint(1)\nEOF\n"),
            "python - <<'EOF' …"
        );
        let long = "x".repeat(200);
        let label = task_label(&long);
        assert_eq!(label.chars().count(), LABEL_CHARS);
        assert!(label.ends_with('…'));
        assert_eq!(task_label("  \n "), "Background task");
        assert_eq!(command_key("t1"), "cmd:t1");
    }
}
