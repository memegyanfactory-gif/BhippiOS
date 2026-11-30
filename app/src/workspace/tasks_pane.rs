//! Side pane → Session, below the overview: the Background tasks list (a
//! card per running subagent or command with its steps, then the finished
//! ones), a subagent's own steps (its messages and grouped tool calls, like
//! a chat) and a Bhippi terminal's live output. Each has a back arrow to
//! the overview.

use bhippi_ui::kit::Ellipsis as _;
use std::time::Duration;

use bhippi_protocol::TaskKind;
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

        if running.is_empty() && finished.is_empty() {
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
        let mut body = div().flex().flex_col().gap_3().p_3();
        body = body.child(section_label("Running", running.len(), theme));
        if running.is_empty() {
            body = body.child(
                div().text_size(px(TEXT_UI)).text_color(theme.text_muted).child("Nothing running."),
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
                    .child(div().min_w_0().ellipsis().child(task_label(&task.description)))
                    .child(icon(Icon::ChevronRight).size(px(13.)).text_color(theme.text_faint))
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
                .child(div().min_w_0().ellipsis().child(step.label.clone()))
                .child(icon(Icon::ChevronRight).size(px(13.)).text_color(theme.text_faint))
                .child(div().flex_1())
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
            .child(div().flex_1().min_w_0().ellipsis().child(task_label(&task.description)))
            .children(task.elapsed_ms(now).map(|ms| {
                div()
                    .flex_none()
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child(elapsed_label(ms / 1000))
            }))
            .children(stop)
            .on_click(cx.listener(move |this, _, _, cx| {
                toggle(&mut this.tasks.open, &key);
                cx.notify();
            }));
        let detail = open.then(|| {
            let (command, output) = self.command_of(chat_id, task, cx);
            let mono = mono_font(cx);
            let copy = command.clone();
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
            div()
                .flex()
                .flex_col()
                .gap_1p5()
                .ml(px(20.))
                .mr_1()
                .mb_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_faint)
                        .child(div().flex_1().child("Command"))
                        .child(
                            div()
                                .id(SharedString::from(format!("cmd-copy-{id}")))
                                .flex()
                                .items_center()
                                .gap_1()
                                .px_1p5()
                                .h(px(22.))
                                .rounded(px(RADIUS_SM))
                                .cursor_pointer()
                                .hover(move |s| s.bg(hover))
                                .text_color(theme.text_muted)
                                .child("Copy")
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                        copy.clone(),
                                    ));
                                }),
                        ),
                )
                .child(block(format!("cmd-text-{id}"), command))
                .when(!output.trim().is_empty(), |d| {
                    d.child(
                        div().text_size(px(TEXT_META)).text_color(theme.text_faint).child("Output"),
                    )
                    .child(block(format!("cmd-out-{id}"), output.trim_end().to_string()))
                })
        });
        div().flex().flex_col().child(row).children(detail).into_any_element()
    }

    /// A background command's full text and output: from its tool call in
    /// the chat (the task id is the call's id), else the task's own text.
    fn command_of(&self, chat_id: &str, task: &TaskInfo, cx: &gpui::App) -> (String, String) {
        let call = self.task_source(chat_id).and_then(|v| {
            v.read(cx).transcript().items().iter().find_map(|item| match item {
                TranscriptItem::Tool(tool) if tool.tool_call_id == task.task_id => {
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
        if let Some(summary) = &task.summary
            && !output.contains(summary.as_str())
        {
            if !output.is_empty() {
                output.push('\n');
            }
            output.push_str(summary);
        }
        (command, output)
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
        if running == 0 && finished + failed == 0 {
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

/// The smoke run's long background script (a heredoc, as Claude writes them).
const DEMO_SCRIPT: &str = "python - <<'EOF'\nimport csv, os, sys\nfrom pathlib import Path\n\nroot = Path('crates')\nrows = []\nfor path in root.rglob('*.rs'):\n    text = path.read_text(encoding='utf-8')\n    rows.append((str(path), text.count('\\n'), text.count('unwrap(')))\n\nrows.sort(key=lambda r: -r[2])\nwith open('report.csv', 'w', newline='') as f:\n    w = csv.writer(f)\n    w.writerow(['file', 'lines', 'unwraps'])\n    w.writerows(rows)\nprint(f'scanned {len(rows)} files')\nprint(f'wrote report.csv ({sum(1 for r in rows if r[2])} rows)')\nEOF";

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
    let value: serde_json::Value = serde_json::from_str(input?).ok()?;
    value.get("command").and_then(|c| c.as_str()).map(str::to_string)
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
