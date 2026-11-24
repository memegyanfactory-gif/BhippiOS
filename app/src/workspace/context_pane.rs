//! Side pane → Context: how full the focused chat's context window is, what
//! its last turn cost, which model and account it runs on, and the files it
//! has read and edited.

use bhippi_protocol::ToolKind;
use bhippi_ui::TranscriptItem;
use bhippi_ui::theme::Theme;
use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px, relative};

use super::Workspace;

impl Workspace {
    pub(super) fn render_context(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let Some(chat_id) = self.focused_chat_id() else {
            return note("Open a chat to see its context.", theme);
        };
        let Some((chat, _)) = self.chat_and_project(&chat_id) else {
            return note("Open a chat to see its context.", theme);
        };
        let Some(view) = self.chat_view(&chat_id) else {
            return note("Open a chat to see its context.", theme);
        };
        let transcript = view.read(cx).transcript();

        // Files the agent looked at and changed, newest last, without repeats.
        let (mut read, mut edited) = (Vec::<String>::new(), Vec::<String>::new());
        let mut tools = 0usize;
        for item in transcript.items() {
            if let TranscriptItem::Tool(tool) = item {
                tools += 1;
                let list = match tool.kind {
                    ToolKind::Read => &mut read,
                    ToolKind::Edit => &mut edited,
                    _ => continue,
                };
                let title = tool.title.trim();
                if !title.is_empty() && !list.iter().any(|t| t == title) {
                    list.push(title.to_string());
                }
            }
        }

        let mut pane = div().id("context-pane").flex().flex_col().gap_4().p_4().overflow_y_scroll();

        match transcript.usage() {
            Some(usage) => {
                if let (Some(used), Some(limit)) = (usage.context_used, usage.context_limit)
                    && limit > 0
                {
                    let share = (used as f32 / limit as f32).clamp(0., 1.);
                    let colour = if share > 0.85 {
                        theme.danger
                    } else if share > 0.6 {
                        theme.warn
                    } else {
                        theme.accent
                    };
                    pane = pane.child(section(
                        "Context window",
                        div()
                            .flex()
                            .flex_col()
                            .gap_1p5()
                            .child(
                                div().h(px(8.)).w_full().rounded_full().bg(theme.bg_hover).child(
                                    div().h_full().w(relative(share)).rounded_full().bg(colour),
                                ),
                            )
                            .child(small(
                                format!(
                                    "{} of {} tokens ({:.0}%)",
                                    compact(used),
                                    compact(limit),
                                    share * 100.
                                ),
                                theme,
                            )),
                        theme,
                    ));
                } else {
                    pane = pane.child(section(
                        "Context window",
                        small("Not reported by this agent.".into(), theme),
                        theme,
                    ));
                }
                let mut lines = Vec::new();
                if let Some(input) = usage.input_tokens {
                    lines.push(format!("{} in", compact(input)));
                }
                if let Some(output) = usage.output_tokens {
                    lines.push(format!("{} out", compact(output)));
                }
                if let Some(cache) = usage.cache_tokens {
                    lines.push(format!("{} cached", compact(cache)));
                }
                if let Some(cost) = usage.cost_usd {
                    lines.push(format!("${cost:.2}"));
                }
                if !lines.is_empty() {
                    pane = pane.child(section("Last turn", small(lines.join(" · "), theme), theme));
                }
            }
            None => {
                pane = pane.child(section(
                    "Context window",
                    small("Nothing yet: send a message.".into(), theme),
                    theme,
                ))
            }
        }

        let mut setup = vec![
            format!("Agent: {}", self.agent_name(&chat.agent_id)),
            format!("Model: {}", chat.model.clone().unwrap_or_else(|| "default".into())),
            format!("Mode: {}", chat.mode.as_str().replace('-', " ")),
        ];
        if let Some(effort) = &chat.effort {
            setup.push(format!("Effort: {effort}"));
        }
        if let Some(account) = self.core.chat_account(&chat.id) {
            setup.push(format!("Account: {}", account.account.label));
        }
        if let Some(branch) = &chat.branch {
            setup.push(format!("Worktree branch: {branch}"));
        }
        let mut setup_list = div().flex().flex_col().gap_0p5();
        for line in setup {
            setup_list = setup_list.child(small(line, theme));
        }
        pane = pane.child(section("Setup", setup_list, theme));
        pane = pane.child(section("Tool calls", small(tools.to_string(), theme), theme));

        for (title, files) in [("Edited", edited), ("Read", read)] {
            if files.is_empty() {
                continue;
            }
            let mut list = div().flex().flex_col().gap_0p5();
            for file in files.iter().rev().take(30) {
                list = list.child(
                    div()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(theme.text_muted)
                        .child(file.clone()),
                );
            }
            pane = pane.child(section(title, list, theme));
        }
        pane.into_any_element()
    }
}

fn section(title: &'static str, body: impl IntoElement, theme: &Theme) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_1p5()
        .child(
            div()
                .text_size(px(11.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text_faint)
                .child(title.to_uppercase()),
        )
        .child(body)
}

fn small(text: String, theme: &Theme) -> impl IntoElement {
    div().text_size(px(13.)).text_color(theme.text).child(text)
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
