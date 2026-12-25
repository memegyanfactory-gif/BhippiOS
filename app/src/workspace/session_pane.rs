//! Side pane → Session: an overview of the focused chat in collapsible
//! sections, laid out like Claude's: Environment (this computer, the
//! project and its folder, the branch), Context (how full the context
//! window is, with a small meter), Connectors (MCP servers), Changes (line
//! counts, a link to the Diff pane) and Background tasks (running subagents,
//! background commands and terminals; the list and a subagent's own steps
//! are in [`super::tasks_pane`]).

use bhippi_protocol::ToolKind;
use bhippi_ui::TranscriptItem;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::Ellipsis as _;
use bhippi_ui::theme::{BUTTON_H, RADIUS_SM, TEXT_META, TEXT_UI, Theme, mono_family};
use gpui::{AnyElement, Context, FontWeight, SharedString, Window, div, prelude::*, px, relative};

use super::right_cards::muted;
use super::{PaneTab, Workspace};

/// The overview's sections, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    Environment,
    Context,
    Connectors,
    Changes,
    Tasks,
}

impl Section {
    /// Folded until opened (their heading already says the gist).
    const fn starts_closed(self) -> bool {
        matches!(self, Self::Context | Self::Connectors)
    }

    const fn title(self) -> &'static str {
        match self {
            Self::Environment => "Environment",
            Self::Context => "Context",
            Self::Connectors => "Connectors",
            Self::Changes => "Changes",
            Self::Tasks => "Background tasks",
        }
    }
}

impl Workspace {
    pub(super) fn render_session(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(chat_id) = self.focused_chat_id() else {
            return note("Open a chat to see its session.", theme);
        };
        let Some((chat, project)) = self.chat_and_project(&chat_id) else {
            return note("Open a chat to see its session.", theme);
        };
        if let Some(view) = self.render_session_subview(theme, cx) {
            return view;
        }

        // Environment: where the chat runs.
        let folder = self.focused_dir().unwrap_or_else(|| project.path.clone().into());
        let branch = self.changes.branch.clone().or_else(|| chat.branch.clone());
        let mut env = div().flex().flex_col().gap_1();
        env = env.child(env_row(Icon::Laptop, "This computer".into(), None, theme)).child(env_row(
            Icon::Folder,
            project.name.clone(),
            Some(folder.display().to_string()),
            theme,
        ));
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
                            // Plenty of room: a thin bar in Bhippi's green.
                            theme.accent_green
                        };
                        context_summary = Some(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(format!("{:.0}%", share * 100.))
                                .child(
                                    div()
                                        .w(px(22.))
                                        .h(px(6.))
                                        .rounded_full()
                                        .bg(theme.bg_active)
                                        .child(
                                            div()
                                                .h_full()
                                                .w(relative(share.max(0.08)))
                                                .rounded_full()
                                                .bg(colour),
                                        ),
                                )
                                .into_any_element(),
                        );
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
                            context_body.child(muted("Not reported by this agent.", theme));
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
                    context_body = context_body.child(muted("Nothing yet: send a message.", theme));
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
                        .text_size(px(TEXT_UI))
                        .child(div().text_color(theme.diff_add).child(format!("+{added}")))
                        .child(div().text_color(theme.diff_del).child(format!("−{removed}"))),
                )
                .child(
                    div()
                        .text_size(px(TEXT_UI))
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
                        .h(px(BUTTON_H))
                        .pl_2()
                        .pr_1()
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .border_color(theme.border)
                        .text_size(px(TEXT_META))
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .child("View diff")
                        .child(icon(Icon::ChevronRight).size(px(13.)).text_color(theme.text_muted))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.show_panel(PaneTab::Diff, window, cx);
                        })),
                )
                .into_any_element()
        };

        // Create PR: push the branch and open a pull request on GitHub.
        let changes = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(changes)
            .children(self.render_pull_request(&chat_id, theme, cx));

        // Connectors: Bhippi's own MCP server and the ones added in Settings.
        let extra = crate::prefs::mcp_servers(&self.store);
        let connectors_summary = Some(
            format!("{} {}", extra.len() + 1, if extra.is_empty() { "server" } else { "servers" })
                .into_any_element(),
        );
        let mut connectors = div().flex().flex_col().gap_1().child(env_row(
            Icon::Plug,
            "Bhippi".into(),
            Some("chats, handoffs, browser".into()),
            theme,
        ));
        for server in &extra {
            connectors = connectors.child(env_row(Icon::Plug, server.name.clone(), None, theme));
        }

        // Background tasks.
        let tasks = self.render_task_summary(&chat_id, theme, cx);

        let body = div()
            .id("session-pane")
            .flex()
            .flex_col()
            .size_full()
            .overflow_y_scroll()
            .child(self.section(Section::Environment, None, env, theme, cx))
            .child(self.section(Section::Context, context_summary, context_body, theme, cx))
            .child(self.section(Section::Connectors, connectors_summary, connectors, theme, cx))
            .child(self.section(Section::Changes, None, changes, theme, cx))
            .child(self.section(Section::Tasks, None, tasks, theme, cx));
        super::panels::pane_scroll("session", body, theme, window, cx)
    }

    /// A section with a clickable 13 px heading that folds its body away.
    fn section(
        &self,
        section: Section,
        summary: Option<AnyElement>,
        body: impl IntoElement,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // The set marks sections toggled away from how they start.
        let closed = self.session_closed.contains(&section) != section.starts_closed();
        let chat = self.focused_chat_id().unwrap_or_default();
        let hover = theme.text;
        let id = SharedString::from(format!("section-{}", section.title()));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .min_w_0()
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
                    .min_h(px(22.))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        // Background tasks opens its full list instead of folding.
                        if section == Section::Tasks {
                            this.open_task_list(&chat, cx);
                            return;
                        }
                        if !this.session_closed.remove(&section) {
                            this.session_closed.insert(section);
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_size(px(TEXT_UI))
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
                    .children(summary.map(|s| {
                        div().text_size(px(TEXT_META)).text_color(theme.text_muted).child(s)
                    })),
            )
            .when(!closed, |s| s.child(div().flex().flex_col().min_w_0().pt_2().child(body)))
    }
}

impl Workspace {
    /// Changes › Create PR: the button, or its progress, link or error.
    pub(super) fn render_pull_request(
        &self,
        chat_id: &str,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        use super::pull_request::PrState;
        // Only chats in a git folder on some branch.
        self.changes.branch.as_ref()?;
        let hover = theme.bg_hover;
        let id = chat_id.to_string();
        let button = |label: &'static str| {
            div()
                .id("session-create-pr")
                .flex()
                .items_center()
                .gap_1()
                .h(px(BUTTON_H))
                .px_2()
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(theme.border)
                .text_size(px(TEXT_META))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .child(icon(Icon::Branch).size(px(13.)).text_color(theme.text_muted))
                .child(label)
        };
        let row = match self.pull_request(chat_id) {
            None => div()
                .flex()
                .child(button("Create PR").on_click(
                    cx.listener(move |this, _, _, cx| this.create_pull_request(&id, cx)),
                )),
            Some(PrState::Working) => {
                div().flex().child(muted("Pushing the branch and opening a pull request…", theme))
            }
            Some(PrState::Opened { url, number, existed, note }) => {
                let link = url.clone();
                let label = if *existed {
                    format!("Pull request #{number} was already open")
                } else {
                    format!("Pull request #{number} opened")
                };
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .id("session-pr-link")
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_size(px(TEXT_UI))
                            .text_color(theme.link)
                            .cursor_pointer()
                            .hover(|s| s.underline())
                            .child(label)
                            .child(icon(Icon::ExternalLink).size(px(13.)))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                bhippi_ui::outside::open_url(cx, &link)
                            })),
                    )
                    .child(
                        div()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_faint)
                            .truncate()
                            .child(url.clone()),
                    )
                    .children(note.clone().map(|n| muted(n, theme)))
            }
            Some(PrState::Failed(message)) => div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().text_size(px(TEXT_UI)).text_color(theme.danger).child(message.clone()))
                .child(div().flex().gap_2().child(button("Try again").on_click(cx.listener({
                    let id = id.clone();
                    move |this, _, _, cx| {
                        this.dismiss_pull_request(&id, cx);
                        this.create_pull_request(&id, cx);
                    }
                })))),
        };
        Some(row.into_any_element())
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
        .min_h(px(26.))
        .w_full()
        .overflow_hidden()
        .text_size(px(TEXT_UI))
        .child(icon(glyph).size(px(15.)).text_color(theme.text_muted))
        .child(
            div()
                .id(gpui::SharedString::from(format!("env-{value}")))
                .flex_none()
                .max_w(px(170.))
                .ellipsis()
                .tooltip(bhippi_ui::kit::tooltip(value.clone()))
                .child(value),
        )
        .children(secondary.filter(|s| !s.is_empty()).map(|s| {
            div()
                .id(gpui::SharedString::from(format!("env-more-{s}")))
                .flex_1()
                .min_w_0()
                .ellipsis()
                .text_color(theme.text_faint)
                .tooltip(bhippi_ui::kit::tooltip(s.clone()))
                .child(format!("· {s}"))
        }))
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

fn note(text: &'static str, theme: &Theme) -> AnyElement {
    super::diff_pane::empty_state(Icon::Message, "No chat open", text, theme)
}

pub(super) fn compact(n: u64) -> String {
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
        assert_eq!(plural(1), "");
        assert_eq!(plural(2), "s");
    }
}
