//! `TerminalTabs`: the side pane's terminal tabs (shells and raw-CLI programs).

use std::path::{Path, PathBuf};

use bhippi_ui::empty::empty_state;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::{FONT_UI, RADIUS_SM, TAB_H, TEXT_UI, TOOLBAR_H, active_theme};
use gpui::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable, MouseButton,
    SharedString, Subscription, Window, div, prelude::*, px,
};

use crate::shells::ShellSpec;
use crate::terminal::{DEFAULT_SCROLLBACK, ExitStatus, Terminal, TerminalOptions};
use crate::view::{TerminalView, TerminalViewEvent};

/// Identifies a tab for the lifetime of its `TerminalTabs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TabId(pub u64);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalTabsEvent {
    /// A tab's process exited. The tab stays open, showing its output.
    Exited { tab: TabId, status: ExitStatus },
    /// A tab was closed (its process killed if still running).
    Closed(TabId),
    /// The active tab changed.
    Activated(TabId),
    /// Starting a program failed (the message is ready to show).
    SpawnFailed(String),
    /// A tab printed a local URL ("http://localhost:5173/").
    DevServer { tab: TabId, url: String },
    /// A tab printed an agent CLI's sign-in page.
    SignInUrl { tab: TabId, url: String },
}

/// Settings › Terminal.
#[derive(Debug, Clone, PartialEq)]
pub struct TerminalPrefs {
    /// The shell "+" starts; `None` for Windows PowerShell.
    pub shell: Option<ShellSpec>,
    /// Text size in pixels.
    pub font_size: f32,
    /// Lines kept above the screen.
    pub scrollback: usize,
    /// Cursor shape and blink; applies to open tabs too.
    pub cursor: crate::cursor::CursorPrefs,
}

impl TerminalPrefs {
    pub const FONT_SIZE: f32 = 13.;
}

impl Default for TerminalPrefs {
    fn default() -> Self {
        Self {
            shell: None,
            font_size: Self::FONT_SIZE,
            scrollback: DEFAULT_SCROLLBACK,
            cursor: crate::cursor::CursorPrefs::default(),
        }
    }
}

struct Tab {
    cwd: Option<PathBuf>,
    id: TabId,
    /// `None` when the program could not start: the tab shows `failure`.
    view: Option<Entity<TerminalView>>,
    /// Why it could not start, and the command line it tried.
    failure: Option<(String, String)>,
    /// Set for raw-CLI tabs; shells use the title the program sets.
    fixed_title: Option<SharedString>,
    /// What to call the tab before the program sets a title.
    fallback_title: SharedString,
    title: SharedString,
    exit: Option<ExitStatus>,
    /// The newest local URL the tab printed.
    dev_url: Option<String>,
    /// The program a raw-CLI tab runs (`None` for shells).
    program: Option<String>,
    /// The command line it runs, for the message when it cannot start.
    tried: String,
    _subscription: Option<Subscription>,
}

pub struct TerminalTabs {
    tabs: Vec<Tab>,
    active: Option<TabId>,
    next_id: u64,
    /// Where "+" opens a shell: the cwd/env of the last `new_shell`.
    default_cwd: Option<PathBuf>,
    default_env: Vec<(String, String)>,
    prefs: TerminalPrefs,
    /// Why the last tab could not start, shown while no tab is open.
    last_error: Option<String>,
    focus_handle: FocusHandle,
}

impl EventEmitter<TerminalTabsEvent> for TerminalTabs {}

impl Focusable for TerminalTabs {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self.active_view() {
            Some(view) => view.read(cx).focus_handle(cx),
            None => self.focus_handle.clone(),
        }
    }
}

impl TerminalTabs {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            tabs: Vec::new(),
            active: None,
            next_id: 1,
            default_cwd: None,
            default_env: Vec::new(),
            prefs: TerminalPrefs::default(),
            last_error: None,
            focus_handle: cx.focus_handle(),
        }
    }

    /// Applies Settings › Terminal: new tabs use the shell and scrollback;
    /// the font size applies to open tabs too.
    pub fn set_prefs(&mut self, prefs: TerminalPrefs, cx: &mut Context<Self>) {
        let size = px(prefs.font_size);
        let cursor = prefs.cursor;
        for view in self.tabs.iter().filter_map(|tab| tab.view.as_ref()) {
            view.update(cx, |view, cx| {
                view.set_font_size(size, cx);
                view.set_cursor(cursor, cx);
            });
        }
        self.prefs = prefs;
        cx.notify();
    }

    pub fn prefs(&self) -> &TerminalPrefs {
        &self.prefs
    }

    /// Why the last tab could not start, until one starts.
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// Sets where the "+" button opens shells.
    pub fn set_default_cwd(&mut self, cwd: Option<PathBuf>, env: Vec<(String, String)>) {
        self.default_cwd = cwd;
        self.default_env = env;
    }

    /// Opens a PowerShell tab in `cwd` with extra `env`, activates and focuses it.
    pub fn new_shell(
        &mut self,
        cwd: Option<PathBuf>,
        env: Vec<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<TabId> {
        self.default_cwd = cwd.clone();
        self.default_env = env.clone();
        let (options, title) = match &self.prefs.shell {
            Some(spec) => (
                TerminalOptions::program(
                    spec.program.to_string_lossy(),
                    spec.args.clone(),
                    cwd,
                    env,
                ),
                spec.title(),
            ),
            None => (TerminalOptions::shell(cwd, env), "PowerShell"),
        };
        self.open(options, None, title.into(), true, window, cx)
    }

    /// Opens `program args…` (e.g. an agent's own CLI) in a tab titled `title`.
    #[allow(clippy::too_many_arguments)] // Mirrors `new_shell` plus the program fields.
    pub fn new_program(
        &mut self,
        title: impl Into<SharedString>,
        program: impl Into<String>,
        args: Vec<String>,
        cwd: Option<PathBuf>,
        env: Vec<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<TabId> {
        let title = title.into();
        let options = TerminalOptions::program(program, args, cwd, env);
        self.open(options, Some(title.clone()), title, true, window, cx)
    }

    /// As [`Self::new_program`], but the keyboard stays where it is and so
    /// does the selected tab, unless there is none.
    #[allow(clippy::too_many_arguments)] // The same fields as `new_program`.
    pub fn new_program_behind(
        &mut self,
        title: impl Into<SharedString>,
        program: impl Into<String>,
        args: Vec<String>,
        cwd: Option<PathBuf>,
        env: Vec<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<TabId> {
        let title = title.into();
        let options = TerminalOptions::program(program, args, cwd, env);
        self.open(options, Some(title.clone()), title, false, window, cx)
    }

    fn open(
        &mut self,
        options: TerminalOptions,
        fixed_title: Option<SharedString>,
        fallback_title: SharedString,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<TabId> {
        let options = TerminalOptions {
            scrollback: self.prefs.scrollback,
            cursor: self.prefs.cursor,
            ..options
        };
        let cwd = options.cwd.clone();
        let program = options.program.clone();
        let tried = match &program {
            Some(program) => command_line(program, &options.args),
            None => {
                let mut args = vec!["-NoLogo".to_string()];
                args.extend(options.args.iter().cloned());
                command_line(crate::terminal::DEFAULT_SHELL, &args)
            }
        };
        // Started off this thread (Windows can be slow to make a console and
        // a process): the tab is there at once, and one that cannot start
        // turns into its error (`StartFailed`).
        let terminal = Terminal::start(options);
        self.last_error = None;
        let size = px(self.prefs.font_size);
        let view = cx.new(|cx| {
            let mut view = TerminalView::new(terminal, window, cx);
            view.set_font_size(size, cx);
            view
        });
        let id = TabId(self.next_id);
        self.next_id += 1;
        let subscription = cx.subscribe(&view, move |this, _, event, cx| {
            this.on_view_event(id, event, cx);
        });
        self.tabs.push(Tab {
            cwd,
            id,
            view: Some(view),
            failure: None,
            title: fixed_title.clone().unwrap_or_else(|| fallback_title.clone()),
            fixed_title,
            fallback_title,
            exit: None,
            dev_url: None,
            program: program.clone(),
            tried,
            _subscription: Some(subscription),
        });
        if focus {
            self.activate(id, window, cx);
        } else {
            if self.active.is_none() {
                self.active = Some(id);
                cx.emit(TerminalTabsEvent::Activated(id));
            }
            cx.notify();
        }
        Ok(id)
    }

    fn on_view_event(&mut self, id: TabId, event: &TerminalViewEvent, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) else { return };
        match event {
            TerminalViewEvent::TitleChanged(title) => {
                if tab.fixed_title.is_none() {
                    tab.title = title
                        .as_deref()
                        .and_then(display_title)
                        .map(SharedString::from)
                        .unwrap_or_else(|| tab.fallback_title.clone());
                }
            }
            TerminalViewEvent::Exited(status) => {
                tab.exit = Some(*status);
                cx.emit(TerminalTabsEvent::Exited { tab: id, status: *status });
            }
            // The tab says what failed and what was run, so the error stays
            // where the user looks (no toast over the app).
            TerminalViewEvent::StartFailed => {
                let err = tab
                    .view
                    .as_ref()
                    .and_then(|view| view.read(cx).terminal().take_start_error())
                    .unwrap_or_else(|| anyhow::anyhow!("the program could not start"));
                let message = spawn_error(&tab.fallback_title, tab.program.as_deref(), &err);
                tab.failure = Some((message.clone(), tab.tried.clone()));
                tab.view = None;
                tab._subscription = None;
                tab.exit = Some(ExitStatus { code: None });
                self.last_error = Some(message.clone());
                cx.emit(TerminalTabsEvent::SpawnFailed(message));
            }
            TerminalViewEvent::Bell => {}
            TerminalViewEvent::DevServer(url) => {
                tab.dev_url = Some(url.clone());
                cx.emit(TerminalTabsEvent::DevServer { tab: id, url: url.clone() });
            }
            TerminalViewEvent::SignInUrl(url) => {
                cx.emit(TerminalTabsEvent::SignInUrl { tab: id, url: url.clone() });
            }
        }
        cx.notify();
    }

    /// Makes `id` the visible tab and focuses it.
    pub fn activate(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.iter().find(|tab| tab.id == id) else { return };
        match &tab.view {
            Some(view) => view.read(cx).focus(window),
            None => self.focus_handle.focus(window),
        }
        if self.active != Some(id) {
            self.active = Some(id);
            cx.emit(TerminalTabsEvent::Activated(id));
        }
        cx.notify();
    }

    /// Focuses the active tab's terminal.
    pub fn focus_active(&self, window: &mut Window, cx: &App) {
        if let Some(view) = self.active_view() {
            view.read(cx).focus(window);
        }
    }

    /// Closes `id`, killing its process if it still runs.
    pub fn close(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else { return };
        // Dropping the view drops the `Terminal`, which kills the process.
        self.tabs.remove(index);
        cx.emit(TerminalTabsEvent::Closed(id));
        if self.active == Some(id) {
            self.active = None;
            let next = self.tabs.get(index.min(self.tabs.len().saturating_sub(1)));
            if let Some(next) = next.map(|tab| tab.id) {
                self.activate(next, window, cx);
            }
        }
        cx.notify();
    }

    pub fn active_tab(&self) -> Option<TabId> {
        self.active
    }

    /// Only launch metadata. Shell-controlled titles and arguments stay local.
    pub fn inventory(&self) -> impl Iterator<Item = (TabId, Option<&Path>, &str, String)> {
        self.tabs.iter().map(|tab| {
            let state = if tab.failure.is_some() {
                "start failed".into()
            } else if let Some(exit) = tab.exit {
                exit.code.map_or_else(|| "exited".into(), |code| format!("exited ({code})"))
            } else {
                "open".into()
            };
            (
                tab.id,
                tab.cwd.as_deref(),
                tab.fixed_title.as_ref().map_or("shell", SharedString::as_str),
                state,
            )
        })
    }

    /// A shell for typing into, not one program that ends.
    pub fn is_shell(&self, id: TabId) -> bool {
        self.tabs.iter().any(|tab| tab.id == id && tab.fixed_title.is_none())
    }

    pub fn tab_ids(&self) -> Vec<TabId> {
        self.tabs.iter().map(|tab| tab.id).collect()
    }

    pub fn len(&self) -> usize {
        self.tabs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    pub fn view(&self, id: TabId) -> Option<&Entity<TerminalView>> {
        self.tabs.iter().find(|tab| tab.id == id).and_then(|tab| tab.view.as_ref())
    }

    /// Why `id` could not start and the command line it tried, for a tab
    /// whose program did not start.
    pub fn failure(&self, id: TabId) -> Option<(&str, &str)> {
        let tab = self.tabs.iter().find(|tab| tab.id == id)?;
        tab.failure.as_ref().map(|(message, tried)| (message.as_str(), tried.as_str()))
    }

    pub fn active_view(&self) -> Option<&Entity<TerminalView>> {
        self.active.and_then(|id| self.view(id))
    }

    pub fn title(&self, id: TabId) -> Option<SharedString> {
        self.tabs.iter().find(|tab| tab.id == id).map(|tab| tab.title.clone())
    }

    /// The newest local URL the active tab printed, if it still runs.
    /// The visible tab is running Claude Code: a `claude` raw-CLI tab, or a
    /// shell whose title Claude set.
    pub fn active_runs_claude(&self) -> bool {
        self.tabs.iter().find(|tab| Some(tab.id) == self.active).is_some_and(|tab| {
            tab.exit.is_none() && runs_claude(tab.program.as_deref(), &tab.title)
        })
    }

    pub fn active_dev_url(&self) -> Option<&str> {
        let tab = self.tabs.iter().find(|tab| Some(tab.id) == self.active)?;
        if tab.exit.is_some() {
            return None;
        }
        tab.dev_url.as_deref()
    }

    /// `None` while running, else how it ended.
    pub fn exit_status(&self, id: TabId) -> Option<ExitStatus> {
        self.tabs.iter().find(|tab| tab.id == id).and_then(|tab| tab.exit)
    }

    /// Starting directory of the selected tab, independent of the last shell opened.
    pub fn active_cwd(&self) -> Option<&Path> {
        let id = self.active?;
        self.tabs.iter().find(|tab| tab.id == id)?.cwd.as_deref()
    }

    fn new_default_shell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (cwd, env) = (
            self.active_cwd().map(Path::to_path_buf).or_else(|| self.default_cwd.clone()),
            self.default_env.clone(),
        );
        if let Err(err) = self.new_shell(cwd, env, window, cx) {
            cx.emit(TerminalTabsEvent::SpawnFailed(format!("{err:#}")));
        }
    }
}

/// A short message for a program that would not start: a missing file is
/// named plainly; anything else gives the first line of the error.
pub fn spawn_error(name: &str, program: Option<&str>, err: &anyhow::Error) -> String {
    if let Some(program) = program {
        let path = Path::new(program);
        if path.is_absolute() && !path.exists() {
            return format!("{name} is not installed here: {program} was not found.");
        }
    }
    // The whole chain ("could not start x: %1 is not a valid Win32
    // application"), first line only.
    let message = format!("{err:#}");
    let first = message.lines().next().unwrap_or_default();
    format!("Could not start {name}: {first}")
}

/// `program args…` as one line the user can read or paste into a console:
/// anything with spaces or quotes is quoted.
pub fn command_line(program: &str, args: &[String]) -> String {
    let quote = |part: &str| {
        if part.is_empty() || part.contains([' ', '\t', '"']) {
            format!("\"{}\"", part.replace('"', "\\\""))
        } else {
            part.to_string()
        }
    };
    std::iter::once(quote(program))
        .chain(args.iter().map(|a| quote(a)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A short tab title from what a program set: shells often set their full
/// executable path, which becomes its file stem ("powershell").
pub fn display_title(title: &str) -> Option<String> {
    let title = title.trim();
    if title.is_empty() {
        return None;
    }
    let has_drive = title.as_bytes().get(1) == Some(&b':');
    let looks_like_path = title.contains('\\') && (has_drive || !title.contains(' '));
    if looks_like_path {
        let stem = Path::new(title).file_stem()?.to_string_lossy().to_string();
        return match stem.to_ascii_lowercase().as_str() {
            "powershell" => Some("PowerShell".into()),
            "pwsh" => Some("PowerShell 7".into()),
            "cmd" => Some("Command Prompt".into()),
            _ => Some(stem),
        };
    }
    Some(title.chars().take(60).collect())
}

impl Render for TerminalTabs {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        let active = self.active;
        let tabs = self.tabs.iter().map(|tab| {
            let id = tab.id;
            let is_active = active == Some(id);
            // Running, exited cleanly, or failed.
            let dot = match tab.exit {
                _ if tab.failure.is_some() => theme.danger,
                None => theme.success,
                Some(status) if status.success() => theme.text_faint,
                Some(_) => theme.danger,
            };
            div()
                .id(("terminal-tab", id.0))
                .flex()
                .flex_none()
                .items_center()
                .gap_1p5()
                .h(px(TAB_H))
                .max_w(px(200.))
                .pl_2p5()
                .pr_1()
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(gpui::transparent_black())
                .when(is_active, |this| {
                    this.bg(theme.bg_active)
                        .border_color(theme.window_border)
                        .text_color(theme.text)
                })
                .tooltip(bhippi_ui::kit::tooltip(tab.title.clone()))
                .when(!is_active, |this| {
                    this.text_color(theme.text_muted).hover(|style| style.bg(theme.bg_hover))
                })
                .cursor_pointer()
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.activate(id, window, cx);
                }))
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(move |this, _, window, cx| this.close(id, window, cx)),
                )
                .child(div().flex_none().size(px(7.)).rounded_full().bg(dot))
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .when(tab.exit.is_some(), |this| this.text_color(theme.text_faint))
                        .child(tab.title.clone()),
                )
                .child(
                    div()
                        .id(("terminal-tab-close", id.0))
                        .tooltip(bhippi_ui::kit::tooltip("Close terminal"))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(18.))
                        .rounded(px(4.))
                        .hover(|style| style.bg(theme.bg_hover))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            cx.stop_propagation();
                            this.close(id, window, cx);
                        }))
                        .child(icon(Icon::Close).size(px(12.)).text_color(theme.text_faint)),
                )
        });

        let strip = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .h(px(TOOLBAR_H))
            .px_1p5()
            .border_b_1()
            .border_color(theme.border)
            .font_family(FONT_UI)
            .text_size(px(TEXT_UI))
            .children(tabs)
            .child(
                div()
                    .id("terminal-new-tab")
                    .tooltip(bhippi_ui::kit::tooltip("New shell in this project"))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(24.))
                    .rounded(px(RADIUS_SM))
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.bg_active))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.new_default_shell(window, cx);
                    }))
                    .child(icon(Icon::Plus).size(px(15.)).text_color(theme.text_muted)),
            );

        let failure = self.active.and_then(|id| self.failure(id));
        let body = match (self.active_view(), failure) {
            (_, Some((message, tried))) => {
                div().flex_1().min_h_0().flex().bg(theme.code_bg).font_family(FONT_UI).child(
                    empty_state(
                        Icon::AlertCircle,
                        "This tab could not start",
                        &format!("{message}\nCommand: {tried}"),
                        &theme,
                    ),
                )
            }
            (Some(view), None) => div().flex_1().min_h_0().child(view.clone()),
            (None, None) => {
                div().flex_1().min_h_0().flex().bg(theme.code_bg).font_family(FONT_UI).child(
                    match &self.last_error {
                        Some(err) => empty_state(
                            Icon::AlertCircle,
                            "The terminal could not start",
                            &format!(
                                "{err} Press + to try again, or pick another shell in Settings › \
                             Terminal."
                            ),
                            &theme,
                        ),
                        None => empty_state(
                            Icon::Terminal,
                            "No terminals open",
                            &format!(
                                "Press + to start {}.",
                                self.prefs.shell.as_ref().map_or("PowerShell", |s| s.title())
                            ),
                            &theme,
                        ),
                    },
                )
            }
        };

        div().track_focus(&self.focus_handle).size_full().flex().flex_col().child(strip).child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::{command_line, display_title, spawn_error};

    #[test]
    fn command_lines_quote_what_needs_it() {
        assert_eq!(
            command_line(r"C:\Program Files\Claude\claude.exe", &["auth".into(), "login".into()]),
            r#""C:\Program Files\Claude\claude.exe" auth login"#
        );
        assert_eq!(command_line("cmd.exe", &["/k".into(), "".into()]), r#"cmd.exe /k """#);
    }

    #[test]
    fn spawn_errors_name_a_missing_shell() {
        let err = anyhow::anyhow!("CreateProcessW failed\nmore detail");
        assert_eq!(
            spawn_error("Git Bash", Some(r"C:\Nowhere\bash.exe"), &err),
            r"Git Bash is not installed here: C:\Nowhere\bash.exe was not found."
        );
        assert_eq!(
            spawn_error("PowerShell", None, &err),
            "Could not start PowerShell: CreateProcessW failed"
        );
    }

    #[test]
    fn titles_from_paths_are_shortened() {
        assert_eq!(
            display_title(r"C:\WINDOWS\System32\WindowsPowerShell\v1.0\powershell.exe").as_deref(),
            Some("PowerShell")
        );
        assert_eq!(
            display_title(r"C:\Program Files\PowerShell\7\pwsh.exe").as_deref(),
            Some("PowerShell 7")
        );
        assert_eq!(display_title(r"C:\tools\vim.exe").as_deref(), Some("vim"));
        assert_eq!(display_title("Administrator: build").as_deref(), Some("Administrator: build"));
        assert_eq!(display_title("   "), None);
        assert_eq!(display_title("✳ Claude Code").as_deref(), Some("✳ Claude Code"));
    }
}

/// `program` is Claude Code's CLI, or a shell's `title` says Claude runs in it.
pub fn runs_claude(program: Option<&str>, title: &str) -> bool {
    let stem = program.map(|p| {
        let name = p.rsplit(['/', '\\']).next().unwrap_or(p);
        name.split('.').next().unwrap_or(name).to_ascii_lowercase()
    });
    stem.as_deref() == Some("claude") || title.to_ascii_lowercase().contains("claude")
}

#[cfg(test)]
mod claude_tests {
    use super::runs_claude;

    #[test]
    fn claude_is_found_by_program_or_title() {
        assert!(runs_claude(Some("claude"), "Claude"));
        assert!(runs_claude(Some(r"C:\Users\me\.local\bin\claude.exe"), "x"));
        assert!(runs_claude(None, "\u{2733} Claude Code"));
        assert!(!runs_claude(Some("codex"), "Codex"));
        assert!(!runs_claude(None, "PowerShell"));
    }
}
