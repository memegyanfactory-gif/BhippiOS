//! `TerminalTabs`: the side pane's terminal tabs (shells and raw-CLI programs).

use std::path::{Path, PathBuf};
use std::rc::Rc;

use bhippi_ui::empty::empty_state;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit;
use bhippi_ui::theme::{FONT_UI, RADIUS_SM, TAB_H, TEXT_UI, TOOLBAR_H, Theme, active_theme};
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable,
    MouseButton, ScrollHandle, SharedString, Subscription, Window, div, prelude::*, px,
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

/// A program the switcher offers besides the shell: an agent's own CLI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launcher {
    /// The agent's id; its mark stands for it.
    pub id: String,
    pub name: SharedString,
}

/// Starts a [`Launcher`]'s program.
pub type OnLaunch = Rc<dyn Fn(&str, &mut Window, &mut App)>;
/// Hears what "+" starts from now on: a launcher's id, or "" for a shell.
pub type OnChoose = Rc<dyn Fn(&str, &mut Window, &mut App)>;

struct Tab {
    /// The agent whose CLI runs here.
    agent: Option<String>,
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
    /// What the switcher offers besides a shell.
    launchers: Vec<Launcher>,
    /// What "+" starts; `None` for a shell.
    chosen: Option<String>,
    on_launch: Option<OnLaunch>,
    on_choose: Option<OnChoose>,
    menu_open: bool,
    /// When a press outside the menu closed it.
    menu_closed: Option<std::time::Instant>,
    /// The tabs scroll sideways when they do not all fit.
    strip_scroll: ScrollHandle,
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
            launchers: Vec::new(),
            chosen: None,
            on_launch: None,
            on_choose: None,
            menu_open: false,
            menu_closed: None,
            strip_scroll: ScrollHandle::new(),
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

    /// What the switcher starts and who hears of a new choice.
    pub fn on_launch(&mut self, launch: OnLaunch, choose: OnChoose) {
        self.on_launch = Some(launch);
        self.on_choose = Some(choose);
    }

    /// The programs the switcher offers besides a shell, and which of them
    /// "+" starts. One that is no longer offered gives way to the shell.
    pub fn set_launchers(
        &mut self,
        launchers: Vec<Launcher>,
        chosen: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let chosen = chosen.filter(|id| launchers.iter().any(|l| l.id == *id));
        if self.launchers != launchers || self.chosen != chosen {
            self.launchers = launchers;
            self.chosen = chosen;
            cx.notify();
        }
    }

    pub fn launchers(&self) -> &[Launcher] {
        &self.launchers
    }

    /// What "+" starts; `None` for a shell.
    pub fn chosen(&self) -> Option<&str> {
        self.chosen.as_deref()
    }

    /// Opens or closes the switcher's menu.
    pub fn set_menu_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.menu_open = open;
        cx.notify();
    }

    /// Marks `id` as the CLI of `agent`: its tab shows the agent's mark.
    pub fn set_agent(&mut self, id: TabId, agent: &str, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) {
            tab.agent = Some(agent.to_string());
            cx.notify();
        }
    }

    /// Starts a shell (`None`) or a launcher's program.
    fn start(&mut self, launcher: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        self.menu_open = false;
        match (launcher, self.on_launch.clone()) {
            // After this update: starting it updates these tabs.
            (Some(id), Some(launch)) => {
                let id = id.to_string();
                window.defer(cx, move |window, cx| launch(&id, window, cx));
            }
            _ => self.new_default_shell(window, cx),
        }
        cx.notify();
    }

    /// The menu's choice: it starts, and "+" starts it from now on.
    fn choose(&mut self, launcher: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if self.chosen != launcher
            && let Some(choose) = self.on_choose.clone()
        {
            let id = launcher.clone().unwrap_or_default();
            window.defer(cx, move |window, cx| choose(&id, window, cx));
        }
        self.start(launcher.as_deref(), window, cx);
        self.chosen = launcher;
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
            agent: None,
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
        if let Some(ix) = self.tabs.iter().position(|tab| tab.id == id) {
            self.strip_scroll.scroll_to_item(ix);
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
            let dot = tab.dot(&theme);
            let group: SharedString = format!("terminal-tab-{}", id.0).into();
            div()
                .id(("terminal-tab", id.0))
                .group(group.clone())
                .flex()
                .flex_none()
                .items_center()
                .gap_1p5()
                .h(px(TAB_H))
                .max_w(px(180.))
                .pl_2()
                .pr_1()
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(gpui::transparent_black())
                .when(is_active, |this| {
                    this.bg(theme.bg_active)
                        .border_color(theme.window_border)
                        .text_color(theme.text)
                })
                .tooltip(kit::tooltip(tab.title.clone()))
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
                .child(tab.mark(&theme))
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .when(tab.exit.is_some(), |this| this.text_color(theme.text_faint))
                        .child(tab.title.clone()),
                )
                // Its state, and in the same place the button that closes it.
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .size(px(18.))
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .group_hover(group.clone(), |s| s.opacity(0.))
                                .child(div().size(px(6.)).rounded_full().bg(dot)),
                        )
                        .child(
                            div()
                                .id(("terminal-tab-close", id.0))
                                .tooltip(kit::tooltip("Close terminal"))
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(4.))
                                .opacity(0.)
                                .group_hover(group, |s| s.opacity(1.))
                                .hover(|style| style.bg(theme.bg_hover))
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    cx.stop_propagation();
                                    this.close(id, window, cx);
                                }))
                                .child(
                                    icon(Icon::Close).size(px(12.)).text_color(theme.text_faint),
                                ),
                        ),
                )
        });

        let strip = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1p5()
            .h(px(TOOLBAR_H))
            .px_1p5()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.panel)
            .font_family(FONT_UI)
            .text_size(px(TEXT_UI))
            .child(
                div()
                    .id("terminal-tabs")
                    .flex()
                    .items_center()
                    .gap_1()
                    .min_w_0()
                    .overflow_x_scroll()
                    .track_scroll(&self.strip_scroll)
                    .children(tabs),
            )
            .child(self.render_switcher(&theme, cx));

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

impl Tab {
    /// Running, exited cleanly, or failed.
    fn dot(&self, theme: &Theme) -> gpui::Rgba {
        match self.exit {
            _ if self.failure.is_some() => theme.danger,
            None => theme.success,
            Some(status) if status.success() => theme.text_faint,
            Some(_) => theme.danger,
        }
    }

    /// The agent's mark, or a shell's.
    fn mark(&self, theme: &Theme) -> AnyElement {
        launcher_mark(self.agent.as_deref(), theme)
    }
}

fn launcher_mark(agent: Option<&str>, theme: &Theme) -> AnyElement {
    match agent {
        Some(agent) => div()
            .flex_none()
            .child(bhippi_ui::chat_view::provider_mark(agent, 14., theme))
            .into_any_element(),
        None => icon(Icon::Terminal)
            .flex_none()
            .size(px(14.))
            .text_color(theme.text_muted)
            .into_any_element(),
    }
}

impl TerminalTabs {
    fn shell_name(&self) -> &'static str {
        self.prefs.shell.as_ref().map_or("PowerShell", |s| s.title())
    }

    /// One small pill: "+" with the mark of what it starts, and an arrow
    /// that lists the shell, the agents in use and the open terminals.
    fn render_switcher(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let hover = theme.bg_active;
        let chosen =
            self.chosen.as_ref().and_then(|id| self.launchers.iter().find(|l| l.id == *id));
        let name = chosen.map_or_else(|| self.shell_name().into(), |l| l.name.clone());
        let half = |id: &'static str| {
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .h(px(24.))
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
        };
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(theme.border)
            .bg(theme.bg_raised)
            .child(
                half("terminal-new-tab")
                    .gap_1()
                    .px_1p5()
                    .tooltip(kit::tooltip(format!("New {name} terminal")))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        let chosen = this.chosen.clone();
                        this.start(chosen.as_deref(), window, cx);
                    }))
                    .child(icon(Icon::Plus).size(px(14.)).text_color(theme.text_muted))
                    .child(launcher_mark(chosen.map(|l| l.id.as_str()), theme)),
            )
            .child(div().flex_none().w(px(1.)).h(px(14.)).bg(theme.border))
            .child(
                half("terminal-switcher")
                    .w(px(20.))
                    .when(!self.menu_open, |b| b.tooltip(kit::tooltip("Choose or switch terminal")))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        // The press that began this click may have closed it.
                        let closed = this.menu_closed.take();
                        let just = closed.is_some_and(|t| t.elapsed().as_millis() < 400);
                        this.set_menu_open(!this.menu_open && !just, cx);
                    }))
                    .child(icon(Icon::ChevronDown).size(px(12.)).text_color(theme.text_muted)),
            )
            .when(self.menu_open, |d| {
                d.child(bhippi_ui::layer(
                    div().absolute().top(px(30.)).left_0().child(
                        gpui::anchored()
                            .snap_to_window_with_margin(px(8.))
                            .child(self.render_menu(theme, cx)),
                    ),
                ))
            })
            .into_any_element()
    }

    fn render_menu(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let row = |id: String, mark: AnyElement, name: SharedString| {
            let hover = theme.bg_hover;
            div()
                .id(SharedString::from(id))
                .flex()
                .items_center()
                .gap_2()
                .h(px(28.))
                .px_2()
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .child(mark)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(name),
                )
        };
        let tick = || icon(Icon::Check).flex_none().size(px(14.)).text_color(theme.accent_green);
        let mut menu = kit::popover("terminal-menu", theme)
            .w(px(220.))
            .max_h(px(420.))
            .overflow_y_scroll()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.menu_closed = Some(std::time::Instant::now());
                this.set_menu_open(false, cx);
            }))
            .child(kit::popover_title("New terminal", theme))
            .child(
                row(
                    "terminal-start-shell".into(),
                    launcher_mark(None, theme),
                    self.shell_name().into(),
                )
                .when(self.chosen.is_none(), |r| r.child(tick()))
                .on_click(cx.listener(|this, _, window, cx| this.choose(None, window, cx))),
            );
        for launcher in &self.launchers {
            let id = launcher.id.clone();
            menu = menu.child(
                row(
                    format!("terminal-start-{id}"),
                    launcher_mark(Some(&id), theme),
                    launcher.name.clone(),
                )
                .when(self.chosen.as_ref() == Some(&id), |r| r.child(tick()))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.choose(Some(id.clone()), window, cx);
                })),
            );
        }
        if self.tabs.len() > 1 {
            menu = menu
                .child(kit::menu_separator(theme))
                .child(kit::popover_title("Open terminals", theme));
            for tab in &self.tabs {
                let id = tab.id;
                menu = menu.child(
                    row(format!("terminal-go-{}", id.0), tab.mark(theme), tab.title.clone())
                        .child(if self.active == Some(id) {
                            tick().into_any_element()
                        } else {
                            div()
                                .flex_none()
                                .size(px(6.))
                                .mx(px(4.))
                                .rounded_full()
                                .bg(tab.dot(theme))
                                .into_any_element()
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.menu_open = false;
                            this.activate(id, window, cx);
                        })),
                );
            }
        }
        menu.into_any_element()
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
