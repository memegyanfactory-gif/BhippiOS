//! Side pane → Terminal: shell tabs in the focused chat's folder, and an
//! agent's own CLI in a tab ("raw CLI" mode) for working without the chat.

use bhippi_core::account_env;
use bhippi_terminal::{TerminalTabs, TerminalTabsEvent};
use bhippi_ui::theme::Theme;
use gpui::{AnyElement, Context, Window, div, prelude::*, px};

use super::Workspace;

/// The command that starts an agent's interactive CLI.
fn agent_command(agent_id: &str) -> Option<&'static str> {
    Some(match agent_id {
        "claude" => "claude",
        "codex" => "codex",
        "opencode" => "opencode",
        "antigravity" => "agy",
        "grok" => "grok",
        "kimi" => "kimi",
        "gemini" => "gemini",
        _ => return None,
    })
}

impl Workspace {
    /// The terminal tabs, created the first time the Terminal tab is shown.
    pub(super) fn ensure_terminals(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.terminals.is_some() {
            return;
        }
        let tabs = cx.new(TerminalTabs::new);
        cx.subscribe(&tabs, |this, _, event: &TerminalTabsEvent, cx| {
            if let TerminalTabsEvent::SpawnFailed(message) = event {
                this.error = Some(format!("Could not start the terminal: {message}").into());
            }
            cx.notify();
        })
        .detach();
        self.terminals = Some(tabs);
        self.new_shell(window, cx);
    }

    /// A shell in the focused chat's folder.
    pub fn new_shell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dir = self.focused_dir();
        let Some(tabs) = self.terminals.clone() else { return };
        let result = tabs.update(cx, |tabs, cx| tabs.new_shell(dir, Vec::new(), window, cx));
        if let Err(err) = result {
            self.error = Some(format!("Could not start a shell: {err}").into());
        }
        cx.notify();
    }

    /// The focused chat's agent CLI in its own tab, in the chat's folder and
    /// on the chat's account.
    fn open_agent_cli(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat_id) = self.focused_chat_id() else { return };
        let Some((chat, _)) = self.chat_and_project(&chat_id) else { return };
        let Some(program) = agent_command(&chat.agent_id) else {
            self.error = Some("This agent has no command-line interface to open.".into());
            cx.notify();
            return;
        };
        let title = self.agent_name(&chat.agent_id);
        let env = self
            .core
            .chat_account(&chat_id)
            .and_then(|status| account_env(&status.account).ok())
            .unwrap_or_default();
        let dir = self.focused_dir();
        let Some(tabs) = self.terminals.clone() else { return };
        let result = tabs.update(cx, |tabs, cx| {
            tabs.new_program(title, program, Vec::new(), dir, env, window, cx)
        });
        if let Err(err) = result {
            self.error = Some(format!("Could not start {program}: {err}").into());
        }
        cx.notify();
    }

    pub(super) fn render_terminal(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let agent = self
            .focused_chat_id()
            .and_then(|id| self.chat_and_project(&id).map(|(c, _)| c.agent_id.clone()))
            .filter(|id| agent_command(id).is_some());
        let hover = theme.bg_hover;
        let action = |id: &'static str, label: String| {
            div()
                .id(id)
                .px_2()
                .py_0p5()
                .rounded(px(5.))
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .child(label)
        };
        let mut bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(theme.border)
            .child(
                action("term-shell", "+ Shell".into())
                    .on_click(cx.listener(|this, _, window, cx| this.new_shell(window, cx))),
            );
        if let Some(agent) = agent {
            bar = bar.child(
                action("term-agent", format!("Open {} CLI", self.agent_name(&agent)))
                    .on_click(cx.listener(|this, _, window, cx| this.open_agent_cli(window, cx))),
            );
        }
        let body = match &self.terminals {
            Some(tabs) => div().flex_1().min_h_0().child(tabs.clone()).into_any_element(),
            None => div()
                .p_4()
                .text_size(px(13.))
                .text_color(theme.text_muted)
                .child("Starting…")
                .into_any_element(),
        };
        div().flex().flex_col().flex_1().min_h_0().child(bar).child(body).into_any_element()
    }
}
