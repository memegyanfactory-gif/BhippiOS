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
        let prefs = self.terminal_prefs.clone();
        let tabs = cx.new(|cx| {
            let mut tabs = TerminalTabs::new(cx);
            tabs.set_prefs(prefs, cx);
            tabs
        });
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
            let message = tabs.read(cx).last_error().map(str::to_string);
            self.error =
                Some(message.unwrap_or_else(|| format!("Could not start a shell: {err}")).into());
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

    /// The Terminal pane's header button: the agent's CLI in a new tab (the
    /// terminal's own tab strip has "+" for a shell).
    pub(super) fn terminal_header_actions(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let agent = self
            .focused_chat_id()
            .and_then(|id| self.chat_and_project(&id).map(|(c, _)| c.agent_id.clone()))
            .filter(|id| agent_command(id).is_some());
        let hover = theme.bg_active;
        // A dev server the active tab started: offer it in the browser.
        let dev_url = self
            .terminals
            .as_ref()
            .and_then(|tabs| tabs.read(cx).active_dev_url().map(str::to_string))
            .filter(|_| self.web.is_some());
        div()
            .flex()
            .items_center()
            .gap(px(2.))
            .children(dev_url.map(|url| {
                let label = format!("Open {} in browser", bhippi_terminal::short_url(&url));
                div()
                    .id("term-dev-server")
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .h(px(24.))
                    .max_w(px(260.))
                    .px_2()
                    .mr_1()
                    .rounded(px(12.))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.bg_raised)
                    .text_size(px(12.))
                    .text_color(theme.text)
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .child(
                        bhippi_ui::icons::icon(bhippi_ui::icons::Icon::Globe)
                            .size(px(12.))
                            .text_color(theme.accent),
                    )
                    .child(div().min_w_0().truncate().child(label))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_in_browser(&url, window, cx);
                    }))
            }))
            .children(agent.map(|agent| {
                div()
                    .id("term-agent")
                    .flex()
                    .items_center()
                    .h(px(24.))
                    .px_2()
                    .rounded(px(6.))
                    .text_size(px(12.))
                    .text_color(theme.text_muted)
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .child(format!("{} CLI", self.agent_name(&agent)))
                    .on_click(cx.listener(|this, _, window, cx| this.open_agent_cli(window, cx)))
            }))
            .into_any_element()
    }

    /// Shows the Browser pane with `url` in a new tab (the user's own tab, so
    /// no site prompt).
    pub(super) fn open_in_browser(
        &mut self,
        url: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(web) = self.web.clone() else { return };
        self.show_side_tab(super::PaneTab::Browser, window, cx);
        web.update(cx, |web, cx| web.new_tab(Some(url), window, cx));
        cx.notify();
    }

    /// Types a command into the active terminal tab (the smoke run's dev-server chip).
    pub fn demo_terminal_command(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(tabs) = self.terminals.clone() else { return };
        if let Some(view) = tabs.read(cx).active_view().cloned() {
            view.update(cx, |view, cx| view.send_text(text, cx));
        }
    }

    pub(super) fn render_terminal(&self, theme: &Theme) -> AnyElement {
        match &self.terminals {
            Some(tabs) => div().flex_1().min_h_0().child(tabs.clone()).into_any_element(),
            None => div()
                .p_4()
                .text_size(px(13.))
                .text_color(theme.text_muted)
                .child("Starting…")
                .into_any_element(),
        }
    }
}
