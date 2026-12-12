//! The Background tasks panel for every open chat at once: grouped by
//! project (its icon and name) and then by chat, running tasks first, the
//! finished ones folded per chat. With one project there is no project
//! heading; with one chat no chat heading either.

use bhippi_protocol::TaskKind;
use bhippi_ui::icons::Icon;
use bhippi_ui::kit::Ellipsis as _;
use bhippi_ui::theme::{ICON_SM, SPACE_SM, TEXT_META, TEXT_UI, Theme};
use bhippi_ui::transcript::{TaskInfo, TaskState};
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*, px};

use super::Workspace;
use super::tasks_pane::{disclosure_row, hover_box, section_label, small_icon, toggle};

/// One project's chats that have tasks, in the order given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskGroup {
    pub project_id: String,
    pub chats: Vec<String>,
}

/// Groups `(project, chat)` pairs (chats with tasks, in pane order) by
/// project, projects in order of first appearance.
pub fn group_by_project(entries: &[(String, String)]) -> Vec<TaskGroup> {
    let mut groups: Vec<TaskGroup> = Vec::new();
    for (project, chat) in entries {
        match groups.iter_mut().find(|g| &g.project_id == project) {
            Some(group) => {
                if !group.chats.contains(chat) {
                    group.chats.push(chat.clone());
                }
            }
            None => {
                groups.push(TaskGroup { project_id: project.clone(), chats: vec![chat.clone()] })
            }
        }
    }
    groups
}

/// Project headings show only when more than one project has tasks; chat
/// headings when more than one chat does.
pub fn headings(groups: &[TaskGroup]) -> (bool, bool) {
    let chats: usize = groups.iter().map(|g| g.chats.len()).sum();
    (groups.len() > 1, chats > 1)
}

impl Workspace {
    /// A chat's tasks (from its live view), without the ones cleared.
    fn chat_tasks(&self, chat_id: &str, cx: &gpui::App) -> Vec<TaskInfo> {
        self.task_source(chat_id)
            .map(|v| v.read(cx).transcript().tasks().to_vec())
            .unwrap_or_default()
            .into_iter()
            .filter(|t| t.state == TaskState::Running || !self.tasks.cleared.contains(&t.task_id))
            .collect()
    }

    /// The Tasks panel: every open chat's background tasks.
    pub(super) fn render_all_tasks(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let mut entries: Vec<(String, String)> = Vec::new();
        let mut finished_any = false;
        for pane in &self.panes {
            let tasks = self.chat_tasks(&pane.chat_id, cx);
            if tasks.is_empty() {
                continue;
            }
            finished_any |= tasks.iter().any(|t| t.state != TaskState::Running);
            if let Some(chat) = self.chats.iter().find(|c| c.id == pane.chat_id) {
                entries.push((chat.project_id.clone(), chat.id.clone()));
            }
        }
        let groups = group_by_project(&entries);
        // Nothing anywhere: the focused chat's empty state says why.
        if groups.is_empty() {
            let Some(chat_id) = self.focused_chat_id() else {
                return div().into_any_element();
            };
            return self.render_task_list(&chat_id, false, theme, cx);
        }
        let (project_headings, chat_headings) = headings(&groups);

        let clear = finished_any.then(|| {
            hover_box("tasks-all-clear", theme)
                .child(small_icon(Icon::Trash, theme))
                .tooltip(bhippi_ui::kit::tooltip("Clear finished"))
                .on_click(cx.listener(|this, _, _, cx| {
                    let ids: Vec<String> = this
                        .panes
                        .iter()
                        .flat_map(|p| {
                            p.view
                                .read(cx)
                                .transcript()
                                .tasks()
                                .iter()
                                .filter(|t| t.state != TaskState::Running)
                                .map(|t| t.task_id.clone())
                                .collect::<Vec<_>>()
                        })
                        .collect();
                    this.tasks.cleared.extend(ids);
                    cx.notify();
                }))
                .into_any_element()
        });
        let header =
            div().flex().flex_none().justify_end().h(px(30.)).px_2().pt_1().children(clear);

        let now = bhippi_protocol::now_ms();
        let mut body = div().flex().flex_col().gap_3().p_3();
        if let Some(team) =
            self.focused_chat_id().and_then(|id| self.render_chat_team(&id, true, theme, cx))
        {
            body = body.child(team);
        }
        for group in &groups {
            if project_headings {
                body = body.child(self.task_project_heading(&group.project_id, theme));
            }
            for chat_id in &group.chats {
                if chat_headings {
                    let name = self
                        .chats
                        .iter()
                        .find(|c| &c.id == chat_id)
                        .map(|c| c.display_name().to_string())
                        .unwrap_or_default();
                    body = body.child(
                        div()
                            .flex_none()
                            .when(project_headings, |d| d.pl(px(SPACE_SM)))
                            .text_size(px(TEXT_META))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_muted)
                            .ellipsis()
                            .child(name),
                    );
                }
                body = body.child(self.render_chat_tasks(chat_id, now, theme, cx));
            }
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(header)
            .child(div().id("tasks-all-scroll").flex_1().min_h_0().overflow_y_scroll().child(body))
            .into_any_element()
    }

    /// A project's heading: its icon and name.
    fn task_project_heading(&self, project_id: &str, theme: &Theme) -> AnyElement {
        let name = self.projects.iter().find(|p| p.id == project_id).map(|p| p.name.clone());
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(SPACE_SM))
            .mt(px(SPACE_SM))
            .child(bhippi_ui::avatars::avatar(&self.project_avatar(project_id), ICON_SM + SPACE_SM))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ellipsis()
                    .text_size(px(TEXT_UI))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .child(name.unwrap_or_default()),
            )
            .into_any_element()
    }

    /// One chat's running tasks, then its finished ones folded.
    fn render_chat_tasks(
        &self,
        chat_id: &str,
        now: i64,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tasks = self.chat_tasks(chat_id, cx);
        let running: Vec<&TaskInfo> =
            tasks.iter().filter(|t| t.state == TaskState::Running).collect();
        let finished: Vec<&TaskInfo> =
            tasks.iter().filter(|t| t.state != TaskState::Running).collect();
        let failed = finished.iter().filter(|t| t.state == TaskState::Failed).count();
        let mut out = div().flex().flex_col().gap_2();
        if !running.is_empty() {
            out = out.child(section_label("Running", running.len(), theme));
        }
        for task in &running {
            out = out.child(if task.kind == TaskKind::Command {
                self.render_command_task(chat_id, task, now, true, theme, cx)
            } else {
                self.render_task_card(chat_id, task, now, theme, cx)
            });
        }
        if finished.is_empty() {
            return out.into_any_element();
        }
        let key = format!("finished:{chat_id}");
        let open = self.tasks.open.contains(&key);
        let toggle_key = key.clone();
        out = out.child(
            disclosure_row(SharedString::from(format!("tasks-finished-{chat_id}")), open, theme)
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
                    toggle(&mut this.tasks.open, &toggle_key);
                    cx.notify();
                })),
        );
        if open {
            let mut list = div().flex().flex_col().pl_3();
            for task in finished.iter().rev() {
                list = list.child(if task.kind == TaskKind::Command {
                    self.render_command_task(chat_id, task, now, false, theme, cx)
                } else {
                    self.task_row(chat_id, task, now, theme, cx)
                });
            }
            out = out.child(list);
        }
        out.into_any_element()
    }

    /// The smoke run's `tasks-all`: Multi-chat with made-up subagents in
    /// the focused chat and the Tasks panel open.
    pub fn demo_tasks_all(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        self.apply_layout(super::LayoutPreset::Multi, window, cx);
        self.demo_subagents("tasks", window, cx);
        self.show_panel(super::PaneTab::Tasks, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(p: &str, c: &str) -> (String, String) {
        (p.to_string(), c.to_string())
    }

    #[test]
    fn task_grouping_by_project_then_chat() {
        let groups = group_by_project(&[e("p1", "a"), e("p2", "b"), e("p1", "c"), e("p1", "a")]);
        assert_eq!(groups.len(), 2);
        assert_eq!(
            groups[0],
            TaskGroup { project_id: "p1".into(), chats: vec!["a".into(), "c".into()] }
        );
        assert_eq!(groups[1].chats, vec!["b".to_string()]);
        assert_eq!(headings(&groups), (true, true));
    }

    #[test]
    fn task_grouping_hides_headings_for_one_project() {
        let one = group_by_project(&[e("p", "a"), e("p", "b")]);
        assert_eq!(headings(&one), (false, true));
        let single = group_by_project(&[e("p", "a")]);
        assert_eq!(headings(&single), (false, false));
        assert!(group_by_project(&[]).is_empty());
    }
}
