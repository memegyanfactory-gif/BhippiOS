//! Side pane → Session: an overview of the focused chat in collapsible
//! sections: Environment (agent, model, mode, folder, branch), Context (how
//! full the context window is), Changes (line counts, a link to the Diff
//! pane) and Background tasks (the terminals and the agent's turn).

use bhippi_protocol::{ChatStatus, PermissionMode, ToolKind};
use bhippi_ui::TranscriptItem;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::{Theme, mono_family};
use gpui::{AnyElement, Context, FontWeight, SharedString, Window, div, prelude::*, px, relative};

use super::{PaneTab, Workspace};

/// The overview's sections, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    Environment,
    Context,
    Changes,
    Tasks,
}

impl Section {
    const fn title(self) -> &'static str {
        match self {
            Self::Environment => "Environment",
            Self::Context => "Context",
            Self::Changes => "Changes",
            Self::Tasks => "Background tasks",
        }
    }
}

impl Workspace {
    pub(super) fn render_session(
        &self,
        theme: &Theme,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(chat_id) = self.focused_chat_id() else {
            return note("Open a chat to see its session.", theme);
        };
        let Some((chat, project)) = self.chat_and_project(&chat_id) else {
            return note("Open a chat to see its session.", theme);
        };

        // Environment.
        let mut agent = self.agent_name(&chat.agent_id);
        if let Some(account) = self.core.chat_account(&chat.id) {
            agent = format!("{agent} · {}", account.account.label);
        }
        let model = chat
            .model
            .as_ref()
            .map(|id| {
                self.extras
                    .get(&chat.agent_id)
                    .and_then(|e| e.models.as_ref())
                    .and_then(|m| m.as_ref().ok())
                    .and_then(|models| models.iter().find(|m| &m.id == id))
                    .map_or_else(|| id.clone(), |m| m.display_name.clone())
            })
            .unwrap_or_else(|| "Default model".into());
        let model = match &chat.effort {
            Some(effort) => format!("{model} · {}", capitalise(effort)),
            None => model,
        };
        let folder = self.focused_dir().unwrap_or_else(|| project.path.clone().into());
        let parent = folder.parent().map(|p| p.display().to_string()).unwrap_or_default();
        let branch = self.changes.branch.clone().or_else(|| chat.branch.clone());
        let mut env = div().flex().flex_col().gap_1();
        env = env
            .child(env_row(Icon::Message, agent, None, theme))
            .child(env_row(Icon::Gauge, model, None, theme))
            .child(env_row(Icon::CircleCheck, mode_label(chat.mode).to_string(), None, theme))
            .child(env_row(Icon::Folder, project.name.clone(), Some(parent), theme));
        if let Some(branch) = branch {
            env = env.child(env_row(Icon::Branch, branch, None, theme));
        }

        // Context.
        let (mut context_summary, mut context_body) = (None, div().flex().flex_col().gap_1p5());
        let transcript = self.chat_view(&chat_id).map(|v| v.read(cx).transcript());
        let mut tools = 0usize;
        let mut edited = 0usize;
        if let Some(transcript) = transcript {
            let mut seen = std::collections::HashSet::new();
            for item in transcript.items() {
                if let TranscriptItem::Tool(tool) = item {
                    tools += 1;
                    if tool.kind == ToolKind::Edit && seen.insert(tool.title.clone()) {
                        edited += 1;
                    }
                }
            }
            match transcript.usage() {
                Some(usage) => {
                    if let (Some(used), Some(limit)) = (usage.context_used, usage.context_limit)
                        && limit > 0
                    {
                        let share = (used as f32 / limit as f32).clamp(0., 1.);
                        let colour = if share >= 0.9 {
                            theme.danger
                        } else if share >= 0.7 {
                            theme.progress
                        } else {
                            theme.accent
                        };
                        context_summary = Some(format!("{:.0}%", share * 100.));
                        context_body = context_body
                            .child(
                                div().h(px(4.)).w_full().rounded_full().bg(theme.bg_active).child(
                                    div().h_full().w(relative(share)).rounded_full().bg(colour),
                                ),
                            )
                            .child(muted(
                                format!("{} of {} tokens", compact(used), compact(limit)),
                                theme,
                            ));
                    } else {
                        context_body =
                            context_body.child(muted("Not reported by this agent.".into(), theme));
                    }
                    let mut last = Vec::new();
                    if let Some(input) = usage.input_tokens {
                        last.push(format!("{} in", compact(input)));
                    }
                    if let Some(output) = usage.output_tokens {
                        last.push(format!("{} out", compact(output)));
                    }
                    if let Some(cache) = usage.cache_tokens {
                        last.push(format!("{} cached", compact(cache)));
                    }
                    if let Some(cost) = usage.cost_usd {
                        last.push(format!("${cost:.2}"));
                    }
                    if !last.is_empty() {
                        context_body = context_body
                            .child(muted(format!("Last turn: {}", last.join(" · ")), theme));
                    }
                }
                None => {
                    context_body =
                        context_body.child(muted("Nothing yet: send a message.".into(), theme));
                }
            }
        }
        context_body = context_body.child(muted(
            format!("{tools} tool call{} · {edited} file{} edited", plural(tools), plural(edited)),
            theme,
        ));

        // Changes.
        let files = self.changes.files().len();
        let (added, removed) = self.changes.totals();
        let changes = if files == 0 {
            let text = match &self.changes.list {
                Some(Err(message)) => message.clone(),
                None if self.changes.loading => "Looking for changes…".into(),
                _ => "No changes yet.".into(),
            };
            muted(text, theme).into_any_element()
        } else {
            let hover = theme.bg_hover;
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(icon(Icon::Diff).size(px(15.)).text_color(theme.text_muted))
                .child(
                    div()
                        .flex()
                        .gap_1p5()
                        .font_family(mono_family(cx))
                        .text_size(px(13.))
                        .child(div().text_color(theme.diff_add).child(format!("+{added}")))
                        .child(div().text_color(theme.diff_del).child(format!("−{removed}"))),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(theme.text_muted)
                        .child(format!("{files} file{}", plural(files))),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .id("session-view-diff")
                        .flex()
                        .items_center()
                        .gap_0p5()
                        .h(px(26.))
                        .pl_2()
                        .pr_1()
                        .rounded(px(6.))
                        .border_1()
                        .border_color(theme.border)
                        .text_size(px(12.))
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .child("View diff")
                        .child(icon(Icon::ChevronRight).size(px(13.)).text_color(theme.text_muted))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.show_side_tab(PaneTab::Diff, window, cx);
                        })),
                )
                .into_any_element()
        };

        // Background tasks: the agent's turn and every terminal.
        let mut tasks = div().flex().flex_col().gap_0p5();
        let (mut finished, mut failed, mut running) = (0usize, 0usize, 0usize);
        if chat.status == ChatStatus::Running {
            running += 1;
            tasks = tasks.child(task_row(
                "task-agent".into(),
                Icon::Loader,
                format!("{} turn", self.agent_name(&chat.agent_id)),
                "running",
                None,
                theme,
            ));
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
                        tasks = tasks.child(task_row(
                            SharedString::from(format!("task-term-{}", id.0)),
                            Icon::Terminal,
                            title,
                            "running",
                            Some(Box::new(move |window, cx| {
                                terminals.update(cx, |t, cx| t.close(id, window, cx));
                            })),
                            theme,
                        ));
                    }
                    Some(status) if status.success() => finished += 1,
                    Some(_) => failed += 1,
                }
            }
        }
        if running == 0 {
            tasks = tasks.child(muted("Nothing running.".into(), theme));
        }
        if finished + failed > 0 {
            tasks = tasks.child(
                div()
                    .flex()
                    .gap_1()
                    .pt_1()
                    .text_size(px(12.))
                    .text_color(theme.text_muted)
                    .child(format!("{finished} finished"))
                    .when(failed > 0, |d| {
                        d.child("·")
                            .child(div().text_color(theme.danger).child(format!("{failed} failed")))
                    }),
            );
        }

        div()
            .id("session-pane")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(self.section(Section::Environment, None, env, theme, cx))
            .child(self.section(Section::Context, context_summary, context_body, theme, cx))
            .child(self.section(Section::Changes, None, changes, theme, cx))
            .child(self.section(Section::Tasks, None, tasks, theme, cx))
            .into_any_element()
    }

    /// A section with a clickable 13 px heading that folds its body away.
    fn section(
        &self,
        section: Section,
        summary: Option<String>,
        body: impl IntoElement,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let closed = self.session_closed.contains(&section);
        let hover = theme.text;
        let id = SharedString::from(format!("section-{}", section.title()));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .px_4()
            .pt_3()
            .pb(px(if closed { 12. } else { 14. }))
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .id(id.clone())
                    .group(id.clone())
                    .flex()
                    .items_center()
                    .gap_1()
                    .h(px(22.))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.session_closed.remove(&section) {
                            this.session_closed.insert(section);
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text_muted)
                            .group_hover(id.clone(), move |s| s.text_color(hover))
                            .child(section.title()),
                    )
                    .child(
                        icon(if closed { Icon::ChevronRight } else { Icon::ChevronDown })
                            .size(px(13.))
                            .text_color(theme.text_faint),
                    )
                    .child(div().flex_1())
                    .children(
                        summary.map(|s| {
                            div().text_size(px(12.)).text_color(theme.text_muted).child(s)
                        }),
                    ),
            )
            .when(!closed, |s| s.child(div().flex().flex_col().pt_2().child(body)))
    }
}

/// `icon  value  secondary`, one line.
fn env_row(
    glyph: Icon,
    value: String,
    secondary: Option<String>,
    theme: &Theme,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap_2p5()
        .h(px(26.))
        .w_full()
        .overflow_hidden()
        .text_size(px(13.))
        .child(icon(glyph).size(px(15.)).text_color(theme.text_muted))
        .child(div().flex_none().max_w(px(170.)).truncate().child(value))
        .children(secondary.filter(|s| !s.is_empty()).map(|s| {
            div().min_w_0().truncate().text_color(theme.text_faint).child(format!("· {s}"))
        }))
}

type OnStop = Box<dyn Fn(&mut Window, &mut gpui::App)>;

fn task_row(
    id: SharedString,
    glyph: Icon,
    title: String,
    status: &'static str,
    on_stop: Option<OnStop>,
    theme: &Theme,
) -> impl IntoElement {
    let hover = theme.bg_hover;
    div()
        .flex()
        .items_center()
        .gap_2p5()
        .h(px(28.))
        .text_size(px(13.))
        .child(icon(glyph).size(px(15.)).text_color(theme.text_muted))
        .child(div().flex_1().min_w_0().truncate().child(title))
        .child(div().flex_none().text_size(px(12.)).text_color(theme.text_faint).child(status))
        .children(on_stop.map(|stop| {
            div()
                .id(id)
                .flex()
                .items_center()
                .justify_center()
                .size(px(22.))
                .rounded(px(5.))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .child(div().size(px(8.)).rounded(px(1.5)).bg(theme.text_muted))
                .on_click(move |_, window, cx| stop(window, cx))
        }))
}

fn mode_label(mode: PermissionMode) -> &'static str {
    match mode {
        PermissionMode::Auto => "Auto mode",
        PermissionMode::Ask => "Manual approvals",
        PermissionMode::AutoEdit => "Accept edits",
        PermissionMode::Plan => "Plan mode",
        PermissionMode::FullAuto => "Bypass permissions",
    }
}

fn capitalise(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

fn muted(text: String, theme: &Theme) -> impl IntoElement {
    div().text_size(px(13.)).text_color(theme.text_muted).child(text)
}

fn note(text: &'static str, theme: &Theme) -> AnyElement {
    div().p_4().text_size(px(13.)).text_color(theme.text_muted).child(text).into_any_element()
}

fn compact(n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => format!("{:.1}k", n as f64 / 1e3),
        _ => format!("{:.2}M", n as f64 / 1e6),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_text_helpers() {
        assert_eq!(compact(950), "950");
        assert_eq!(compact(12_345), "12.3k");
        assert_eq!(compact(2_500_000), "2.50M");
        assert_eq!(capitalise("medium"), "Medium");
        assert_eq!(capitalise(""), "");
        assert_eq!(plural(1), "");
        assert_eq!(plural(2), "s");
    }
}
