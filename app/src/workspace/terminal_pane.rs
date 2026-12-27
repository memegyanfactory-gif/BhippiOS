//! Side pane → Terminal: shell tabs in the focused chat's folder, and an
//! agent's own CLI in a tab ("raw CLI" mode) for working without the chat.

use bhippi_core::account_env;
use bhippi_terminal::{Launcher, TerminalTabs, TerminalTabsEvent};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::{RADIUS_SM, TEXT_META, Theme};
use gpui::{AnyElement, Context, Window, div, prelude::*, px};

use super::Workspace;
use super::agents::{cli_command, resume_args};

impl Workspace {
    pub(crate) fn terminal_inventory(
        &self,
        cx: &gpui::App,
    ) -> Vec<bhippi_core::app_nav::TerminalInfo> {
        let Some(tabs) = &self.terminals else { return vec![] };
        let tabs = tabs.read(cx);
        tabs.inventory()
            .map(|(id, cwd, kind, state)| {
                let explicit = self
                    .project_terminals
                    .iter()
                    .find(|(tab, _)| *tab == id)
                    .map(|(_, p)| p.as_str());
                let owner = explicit.or_else(|| {
                    let roots = self
                        .projects
                        .iter()
                        .map(|p| (std::path::Path::new(&p.path), p.id.as_str()));
                    let worktrees = self.chats.iter().filter_map(|c| {
                        Some((self.cwds.get(&c.id)?.as_path(), c.project_id.as_str()))
                    });
                    bhippi_core::app_nav::terminal_owner(cwd?, roots.chain(worktrees))
                });
                let project = owner.and_then(|id| self.projects.iter().find(|p| p.id == id));
                bhippi_core::app_nav::TerminalInfo {
                    id: id.0,
                    project_id: project.map(|p| p.id.clone()),
                    project: project.map(|p| p.name.clone()),
                    selected: tabs.active_tab() == Some(id),
                    kind: kind.to_owned(),
                    state,
                }
            })
            .collect()
    }

    /// The terminal tabs, created the first time the Terminal tab is shown.
    pub(super) fn ensure_terminals(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.terminals.is_some() {
            return;
        }
        self.make_terminals(cx);
        self.new_shell(window, cx);
    }

    /// The Terminal panel's tabs, with no tab yet.
    pub(super) fn make_terminals(&mut self, cx: &mut Context<Self>) {
        let prefs = self.terminal_prefs.clone();
        let tabs = cx.new(|cx| {
            let mut tabs = TerminalTabs::new(cx);
            tabs.set_prefs(prefs, cx);
            tabs
        });
        cx.subscribe(&tabs, |this, _, event: &TerminalTabsEvent, cx| {
            match event {
                // The failed tab says why, inside the terminal: no toast.
                TerminalTabsEvent::SpawnFailed(message) => {
                    crate::diagnostics::log(&format!("terminal: {message}"));
                }
                TerminalTabsEvent::Exited { tab, status } => {
                    this.editor_run_exited(*tab, status.success(), cx);
                }
                _ => {}
            }
            cx.notify();
        })
        .detach();
        let (launch, choose) = (cx.weak_entity(), cx.weak_entity());
        tabs.update(cx, |tabs, _| {
            tabs.on_launch(
                std::rc::Rc::new(move |agent, window, cx| {
                    let _ = launch.update(cx, |this, cx| {
                        this.launch_terminal_agent(agent, window, cx);
                    });
                }),
                std::rc::Rc::new(move |agent, _, cx| {
                    let _ = choose.update(cx, |this, _| {
                        let _ = crate::prefs::set(
                            &this.store,
                            crate::prefs::TERMINAL_LAUNCHER_KEY,
                            agent,
                        );
                    });
                }),
            );
        });
        self.terminals = Some(tabs);
        self.refresh_terminal_launchers(cx);
    }

    /// The switcher offers the installed agents that are on in Settings ›
    /// Providers. Called when either changes, not on every frame.
    pub(super) fn refresh_terminal_launchers(&mut self, cx: &mut Context<Self>) {
        let Some(tabs) = self.terminals.clone() else { return };
        let off = crate::prefs::providers_off(&self.store);
        let launchers = offered(self.terminal_agents(), &off)
            .into_iter()
            .map(|id| Launcher { name: self.agent_name(&id).into(), id })
            .collect();
        let chosen = crate::prefs::get(&self.store, crate::prefs::TERMINAL_LAUNCHER_KEY)
            .filter(|id| !id.is_empty());
        tabs.update(cx, |tabs, cx| tabs.set_launchers(launchers, chosen, cx));
    }

    /// A shell in the focused chat's folder.
    pub fn new_shell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dir = self.focused_dir();
        let Some(tabs) = self.terminals.clone() else { return };
        let result =
            tabs.update(cx, |tabs, cx| tabs.new_shell(dir, self.project_shell_env(), window, cx));
        if let Err(err) = result {
            // The tab shows it; the log keeps it.
            crate::diagnostics::log(&format!("terminal: could not start a shell: {err:#}"));
        }
        cx.notify();
    }

    // Use the same cached detection and overrides as Settings. No CLI probes on paint.
    fn terminal_agents(&self) -> impl Iterator<Item = (&str, std::path::PathBuf)> {
        self.agents.iter().filter_map(|agent| {
            cli_command(&agent.id)?;
            let path = bhippi_adapters::locate::program_override(&agent.id)
                .or_else(|| agent.install.as_ref().map(|install| install.path.clone()))?;
            Some((agent.id.as_str(), path))
        })
    }

    pub(super) fn project_shell_env(&self) -> Vec<(String, String)> {
        let dirs = self.terminal_agents().filter_map(|(_, path)| {
            path.parent().filter(|dir| dir.is_absolute()).map(std::path::Path::to_path_buf)
        });
        let path = std::env::var_os("PATH").unwrap_or_default();
        let current: Vec<_> = std::env::split_paths(&path).collect();
        // npm and native CLI installers can add commands after Bhippi started.
        let refreshed = bhippi_adapters::locate::merged_process_path().unwrap_or_default();
        let merged = bhippi_adapters::locate::merge_paths(
            &current,
            std::env::split_paths(&refreshed).filter(|p| p.is_absolute()).chain(dirs),
        );
        if merged == current {
            return Vec::new();
        }
        std::env::join_paths(merged)
            .ok()
            .and_then(|p| p.into_string().ok())
            .map(|path| vec![("PATH".into(), path)])
            .unwrap_or_default()
    }

    fn launch_terminal_agent(&mut self, agent: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.prepare_terminal_agent(agent, false, window, cx);
    }

    fn prepare_terminal_agent(
        &mut self,
        agent: &str,
        resume: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tabs) = self.terminals.clone() else { return };
        let Some(program) = self.agent_cli_program(agent) else { return };
        let dir = if resume {
            self.focused_dir()
        } else {
            tabs.read(cx)
                .active_cwd()
                .map(std::path::Path::to_path_buf)
                .or_else(|| self.focused_dir())
        };
        let project = self
            .projects
            .iter()
            .find(|p| dir.as_deref() == Some(std::path::Path::new(&p.path)))
            .map(|p| p.id.clone());
        let title = self.agent_name(agent);
        let chat_id = self
            .focused_chat_id()
            .filter(|id| self.chats.iter().any(|c| &c.id == id && c.agent_id == agent))
            .unwrap_or_default();
        let checked = self.core.terminal_account(&chat_id, agent);
        let agent = agent.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let account =
                checked.recv().await.unwrap_or_else(|_| Err("Account check stopped.".into()));
            let result = account.and_then(|a| {
                let env = a
                    .as_ref()
                    .map(account_env)
                    .transpose()
                    .map_err(|e| e.to_string())?
                    .unwrap_or_default();
                Ok((a, env))
            });
            this.update_in(cx, |this, window, cx| {
                let (account, env) = match result {
                    Ok(pair) => pair,
                    Err(e) => {
                        this.error = Some(e.into());
                        cx.notify();
                        return;
                    }
                };
                let mut args = Vec::new();
                if resume {
                    let store =
                        this.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    if store
                        .chat_account_id(&chat_id)
                        .is_ok_and(|id| id.as_ref() == account.as_ref().map(|a| &a.id))
                    {
                        args = resume_args(
                            &agent,
                            store.native_session_id(&chat_id).ok().flatten().as_deref(),
                        );
                    }
                }
                let launch = crate::terminal_launch::launch(&program, args, false);
                let tried = launch.command_line();
                let result = tabs.update(cx, |tabs, cx| {
                    let opened =
                        tabs.new_program(title, launch.program, launch.args, dir, env, window, cx);
                    if let Ok(id) = &opened {
                        tabs.set_agent(*id, &agent, cx);
                    }
                    opened
                });
                if let Err(err) = &result {
                    crate::diagnostics::log(&format!("terminal: could not start {tried}: {err:#}"));
                }
                if !resume && let (Ok(id), Some(project)) = (result, project) {
                    this.project_terminals.push((id, project));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The focused chat's agent CLI in its own tab, in the chat's folder and
    /// on the chat's account, from the program path Settings or detection
    /// found; it reopens the chat's own session where the CLI can resume one.
    fn open_agent_cli(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat_id) = self.focused_chat_id() else { return };
        let Some((chat, _)) = self.chat_and_project(&chat_id) else { return };
        let agent_id = chat.agent_id.clone();
        if self.agent_cli_program(&agent_id).is_none() {
            self.error = Some("This agent has no command-line interface to open.".into());
            cx.notify();
            return;
        };
        self.prepare_terminal_agent(&agent_id, true, window, cx);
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
            .filter(|id| cli_command(id).is_some());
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
                    .rounded(px(RADIUS_SM))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.bg_raised)
                    .text_size(px(TEXT_META))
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
                    .rounded(px(RADIUS_SM))
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .tooltip(bhippi_ui::kit::tooltip(format!(
                        "Open focused chat in {} CLI",
                        self.agent_name(&agent)
                    )))
                    .child(icon(Icon::Terminal).size(px(15.)))
                    .on_click(cx.listener(|this, _, window, cx| this.open_agent_cli(window, cx)))
            }))
            .into_any_element()
    }

    /// Shows the Browser pane with `url` in a new tab (the user's own tab, so
    /// no site prompt).
    pub(crate) fn open_in_browser(
        &mut self,
        url: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(web) = self.web.clone() else { return };
        self.show_panel(super::PaneTab::Browser, window, cx);
        web.update(cx, |web, cx| web.new_tab(Some(url), window, cx));
        cx.notify();
    }

    /// Shows the Browser pane with an agent's sign-in page in a tab of its
    /// own, empty browser profile (`profile_dir`): whoever is signed in to
    /// that site in the user's browsers (or in Bhippi's) is not there, so the
    /// page asks who to sign in as. False when the browser is unavailable.
    pub fn open_sign_in_page(
        &mut self,
        url: &str,
        profile_dir: std::path::PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // Showing the pane starts the browser when it has not run yet.
        self.show_panel(super::PaneTab::Browser, window, cx);
        let Some(web) = self.web.clone() else { return false };
        web.update(cx, |web, cx| web.new_tab_in_profile(url, profile_dir, cx));
        cx.notify();
        true
    }

    /// How to dictate to Claude Code, over a terminal running it, until it
    /// is closed once.
    fn render_claude_voice_hint(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .h(px(28.))
            .pl_3()
            .pr_1p5()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.panel)
            .text_size(px(TEXT_META))
            .text_color(theme.text_muted)
            .child(icon(Icon::Mic).size(px(13.)).text_color(theme.text_faint))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child("To dictate, type /voice tap, then tap Space to record and to send."),
            )
            .child(
                bhippi_ui::kit::icon_button_sm("term-voice-hint-close", Icon::Close, theme)
                    .size(px(20.))
                    .tooltip(bhippi_ui::kit::tooltip("Do not show again"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.terminal_voice_hint_dismissed = true;
                        let _ = crate::prefs::set(
                            &this.store,
                            crate::prefs::TERMINAL_VOICE_HINT_KEY,
                            "off",
                        );
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    /// Opens Claude Code's CLI in a terminal tab without a chat (the smoke
    /// run's screenshot of the `/voice tap` hint; it runs `cmd /k` titled
    /// "Claude", so nothing is signed in to and no mic is opened).
    pub fn demo_claude_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tabs) = self.terminals.clone() else { return };
        let dir = self.focused_dir();
        let _ = tabs.update(cx, |tabs, cx| {
            tabs.new_program(
                "Claude",
                "cmd.exe",
                vec!["/k".into(), "title Claude Code".into()],
                dir,
                Vec::new(),
                window,
                cx,
            )
        });
        cx.notify();
    }

    /// Types a command into the active terminal tab (the smoke run's dev-server chip).
    pub fn demo_terminal_command(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(tabs) = self.terminals.clone() else { return };
        if let Some(view) = tabs.read(cx).active_view().cloned() {
            view.update(cx, |view, cx| view.send_text(text, cx));
        }
    }

    pub(super) fn render_terminal(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        match &self.terminals {
            Some(tabs) => {
                // Claude Code's own `/voice` works here: the CLI opens the mic
                // itself, and held keys reach it as repeats (its hold mode
                // watches for repeats, not key-up). Tap mode needs neither.
                let hint = (!self.terminal_voice_hint_dismissed
                    && tabs.read(cx).active_runs_claude())
                .then(|| self.render_claude_voice_hint(theme, cx));
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .children(hint)
                    .child(div().flex_1().min_h_0().child(tabs.clone()))
                    .into_any_element()
            }
            None => super::diff_pane::empty_state(
                bhippi_ui::icons::Icon::Terminal,
                "Starting the terminal…",
                "",
                theme,
            ),
        }
    }
}

/// The agents of `installed` that are not switched off. Two that share one
/// program are one terminal: the first stands for both.
fn offered<'a>(
    installed: impl Iterator<Item = (&'a str, std::path::PathBuf)>,
    off: &[String],
) -> Vec<String> {
    let mut seen = Vec::new();
    installed
        .filter(|(id, _)| !off.iter().any(|o| o == id))
        .filter(|(_, path)| {
            let new = !seen.contains(path);
            seen.push(path.clone());
            new
        })
        .map(|(id, _)| id.to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::offered;

    #[test]
    fn agents_switched_off_are_not_offered() {
        let installed = [
            ("claude", "C:/a/claude.exe"),
            ("grok", "C:/a/grok.exe"),
            ("opencode", "C:/a/opencode.exe"),
            ("open-models", "C:/a/opencode.exe"),
            ("kimi", "C:/a/kimi.exe"),
        ];
        let all = || installed.iter().map(|(id, p)| (*id, std::path::PathBuf::from(p)));
        assert_eq!(offered(all(), &["grok".into(), "kimi".into()]), ["claude", "opencode"]);
        assert_eq!(offered(all(), &["opencode".into()]), ["claude", "grok", "open-models", "kimi"]);
    }
}
