//! The composer's `/` command menu and `@` file picker, drawn above the
//! composer like Claude's: a filterable list (name and one line on what it
//! does), ↑↓ to move, Enter to run or insert, Tab to complete, Esc to close,
//! or the mouse. What they list lives in [`crate::slash`].
//!
//! Bhippi's own commands run here or in the host (`ChatViewEvent::Command`);
//! the agent's commands and skills are sent as the message text.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bhippi_protocol::{AgentCommand, BhippiCommand};
use gpui::{
    AnyElement, App, Context, Corner, FontWeight, ScrollHandle, SharedString, Window, anchored,
    div, point, prelude::*, px,
};

use super::{ChatRequest, ChatView, ChatViewEvent};
use crate::icons::{Icon, icon};
use crate::slash::{
    CommandSource, FileEntry, MenuCommand, ProjectCommand, catalog, expand_project_command, filter,
    mention_query, rank_files, scan_files, scan_project_commands, slash_query, with_videos,
};
use crate::theme::{FONT_UI, RADIUS, RADIUS_SM, TEXT_META, TEXT_UI, Theme};
use crate::videos::Beside;

/// How long a folder scan is reused before the next `@` scans again.
const RESCAN_AFTER: Duration = Duration::from_secs(20);
/// Rows the `@` picker shows at most.
const MAX_FILES: usize = 60;
/// The list's height before it scrolls.
const LIST_MAX_H: f32 = 312.;
const ROW_H: f32 = 30.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MenuKind {
    Slash,
    Mention,
}

/// The menus' state, kept by the chat view.
#[derive(Default)]
pub(super) struct ComposerMenus {
    pub(super) kind: Option<MenuKind>,
    query: String,
    /// Where the `@` being completed starts in the text.
    mention_at: usize,
    highlight: usize,
    scroll: ScrollHandle,
    /// Esc closed the menu on this text: it stays closed until the text changes.
    dismissed: Option<String>,
    /// When a click outside closed it (the `/` button must not reopen it at once).
    closed_at: Option<Instant>,
    files: Arc<Vec<FileEntry>>,
    project_commands: Arc<Vec<ProjectCommand>>,
    /// The folder last scanned, and when.
    scanned: Option<(PathBuf, Instant)>,
    scanning: bool,
    /// Paths mentioned lately, newest first (they lead the picker).
    recent: Vec<String>,
    /// The agent's own commands and skills (from its CLI, via the host).
    pub(super) agent_commands: Vec<AgentCommand>,
}

impl ChatView {
    /// The agent's slash commands and skills, as its CLI last reported them.
    pub fn set_agent_commands(&mut self, commands: Vec<AgentCommand>, cx: &mut Context<Self>) {
        if self.menus.agent_commands != commands {
            self.menus.agent_commands = commands;
            cx.notify();
        }
    }

    /// The `/` menu or `@` picker is open.
    pub fn composer_menu_open(&self) -> bool {
        self.menus.kind.is_some()
    }

    /// Bhippi's commands this composer offers (the Orchestrator bubble's
    /// small one offers fewer).
    fn bhippi_commands(&self) -> Vec<BhippiCommand> {
        BhippiCommand::ALL
            .into_iter()
            .filter(|c| !self.compact || c.in_small_host())
            .filter(|c| self.forks || *c != BhippiCommand::Fork)
            .collect()
    }

    pub(super) fn menu_catalog(&self) -> Vec<MenuCommand> {
        let own = self.bhippi_commands();
        let all = catalog(&own, &self.menus.agent_commands, &self.menus.project_commands);
        if self.beside.is_some() { with_videos(all) } else { all }
    }

    /// Who says which videos this chat stands beside. It is asked while a menu
    /// is drawn that offers something for them.
    pub fn set_videos(&mut self, ask: impl Fn(&App) -> Option<Beside> + 'static) {
        self.videos = Some(Rc::new(ask));
    }

    /// Asks again as long as such a menu is open.
    pub(super) fn look_beside(&mut self, cx: &App) {
        if self.attach_menu_open || self.menus.kind == Some(MenuKind::Slash) {
            self.beside = self.videos.as_ref().and_then(|ask| ask(cx));
        }
    }

    fn slash_rows(&self) -> Vec<MenuCommand> {
        let all = self.menu_catalog();
        filter(&all, &self.menus.query).into_iter().cloned().collect()
    }

    fn mention_rows(&self) -> Vec<FileEntry> {
        rank_files(&self.menus.files, &self.menus.query, &self.menus.recent, MAX_FILES)
            .into_iter()
            .cloned()
            .collect()
    }

    fn menu_row_count(&self) -> usize {
        match self.menus.kind {
            Some(MenuKind::Slash) => self.slash_rows().len(),
            Some(MenuKind::Mention) => self.mention_rows().len(),
            None => 0,
        }
    }

    /// Opens, filters or closes the menus to match the text and caret.
    pub(super) fn sync_menus(&mut self, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        let draft = self.input.read(cx).draft();
        if let Some(text) = &self.menus.dismissed {
            if *text == draft.text {
                return;
            }
            self.menus.dismissed = None;
        }
        let before = (self.menus.kind, self.menus.query.clone());
        if let Some(query) = slash_query(&draft.text, draft.caret) {
            self.menus.kind = Some(MenuKind::Slash);
            self.menus.query = query.to_owned();
            self.ensure_scan(cx);
        } else if let Some((at, query)) = mention_query(&draft.text, draft.caret) {
            self.menus.kind = Some(MenuKind::Mention);
            self.menus.query = query.to_owned();
            self.menus.mention_at = at;
            self.ensure_scan(cx);
        } else {
            self.menus.kind = None;
        }
        if before != (self.menus.kind, self.menus.query.clone()) {
            self.menus.highlight = 0;
            self.menus.scroll.scroll_to_item(0);
            cx.notify();
        }
    }

    pub(super) fn close_composer_menu(&mut self, cx: &mut Context<Self>) {
        if self.menus.kind.take().is_some() {
            self.menus.dismissed = Some(self.input.read(cx).text().to_string());
            cx.notify();
        }
    }

    /// Reads the chat's folder (files for `@`, `.claude/commands` for `/`)
    /// off the UI thread, unless a recent scan of it is still fresh.
    fn ensure_scan(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.folder.clone() else { return };
        let fresh = self
            .menus
            .scanned
            .as_ref()
            .is_some_and(|(dir, at)| *dir == folder && at.elapsed() < RESCAN_AFTER);
        if fresh || self.menus.scanning {
            return;
        }
        self.menus.scanning = true;
        let task = cx.background_executor().spawn({
            let folder = folder.clone();
            async move { (scan_files(&folder), scan_project_commands(&folder)) }
        });
        cx.spawn(async move |this, cx| {
            let (files, commands) = task.await;
            this.update(cx, |this, cx| {
                this.menus.scanning = false;
                this.menus.files = Arc::new(files);
                this.menus.project_commands = Arc::new(commands);
                this.menus.scanned = Some((folder, Instant::now()));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The composer's `/` button: opens the menu (a `/` in an empty
    /// composer), or closes it.
    pub(super) fn toggle_slash_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let just_closed = self.menus.closed_at.is_some_and(|at| at.elapsed().as_millis() < 250);
        if self.menus.kind == Some(MenuKind::Slash) || just_closed {
            self.close_composer_menu(cx);
            self.focus_input(window, cx);
            return;
        }
        let text = self.input.read(cx).text().to_string();
        let text = if text.starts_with('/') { text } else { format!("/{}", text.trim_start()) };
        self.menus.dismissed = None;
        self.input.update(cx, |input, cx| {
            input.set_draft(
                crate::dictation::Draft::new(&text, text.find(' ').unwrap_or(text.len())),
                cx,
            )
        });
        self.focus_input(window, cx);
    }

    // ----- keys (bound in `bind_late_keys`; passed on when no menu is open) -----

    pub(super) fn composer_menu_up(
        &mut self,
        _: &super::ComposerMenuUp,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_highlight(-1, cx);
    }

    pub(super) fn composer_menu_down(
        &mut self,
        _: &super::ComposerMenuDown,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_highlight(1, cx);
    }

    fn move_highlight(&mut self, step: isize, cx: &mut Context<Self>) {
        let count = self.menu_row_count();
        if self.menus.kind.is_none() || count == 0 {
            cx.propagate();
            return;
        }
        let next = (self.menus.highlight as isize + step).rem_euclid(count as isize) as usize;
        self.menus.highlight = next;
        self.menus.scroll.scroll_to_item(self.list_child(next));
        cx.notify();
    }

    /// The list child of row `ix` (section titles are children too).
    fn list_child(&self, ix: usize) -> usize {
        if self.menus.kind != Some(MenuKind::Slash) || !self.menus.query.trim().is_empty() {
            return ix;
        }
        let rows = self.slash_rows();
        let titles = sections(&rows).into_iter().filter(|(start, _)| *start <= ix).count();
        ix + titles
    }

    pub(super) fn composer_menu_accept(
        &mut self,
        _: &super::ComposerMenuAccept,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.accept_highlighted(true, window, cx) {
            cx.propagate();
        }
    }

    pub(super) fn composer_menu_complete(
        &mut self,
        _: &super::ComposerMenuComplete,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.accept_highlighted(false, window, cx) {
            cx.propagate();
        }
    }

    pub(super) fn composer_menu_close(
        &mut self,
        _: &super::ComposerMenuClose,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.menus.kind.is_some() {
            self.close_composer_menu(cx);
        } else {
            cx.propagate();
        }
    }

    /// Enter (`run`) or Tab on the highlighted row; false when no menu is open.
    fn accept_highlighted(
        &mut self,
        run: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match self.menus.kind {
            Some(MenuKind::Slash) => {
                let rows = self.slash_rows();
                let Some(row) = rows.get(self.menus.highlight.min(rows.len().saturating_sub(1)))
                else {
                    // Nothing matches: Enter sends the text as typed.
                    self.menus.kind = None;
                    return false;
                };
                self.accept_command(row.clone(), run, window, cx);
                true
            }
            Some(MenuKind::Mention) => {
                let rows = self.mention_rows();
                let Some(entry) = rows.get(self.menus.highlight.min(rows.len().saturating_sub(1)))
                else {
                    self.menus.kind = None;
                    return false;
                };
                self.accept_mention(entry.clone(), !run, cx);
                true
            }
            None => false,
        }
    }

    /// Runs the command (Enter, a click), or fills `/name ` in (Tab, or a
    /// command whose argument is required and not typed yet).
    fn accept_command(
        &mut self,
        command: MenuCommand,
        run: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self.input.read(cx).text().to_string();
        let args =
            bhippi_protocol::parse_slash(&text).map(|(_, a)| a.to_owned()).unwrap_or_default();
        if run && (!command.needs_argument() || !args.is_empty()) {
            self.run_menu_command(&command, &args, window, cx);
            return;
        }
        let filled = format!("/{} {args}", command.name);
        self.menus.kind = None;
        self.menus.dismissed = Some(filled.clone());
        self.input.update(cx, |input, cx| input.set_text(filled, cx));
        cx.notify();
    }

    /// Puts `@path ` in place of the `@query` being typed; Tab on a folder
    /// goes into it instead (the picker shows what it holds).
    fn accept_mention(&mut self, entry: FileEntry, drill: bool, cx: &mut Context<Self>) {
        let draft = self.input.read(cx).draft();
        let start = self.menus.mention_at.min(draft.text.len());
        let end = draft.caret.clamp(start, draft.text.len());
        let (insert, keep_open) = if drill && entry.dir {
            (format!("@{}", entry.path), true)
        } else {
            (format!("{} ", bhippi_protocol::mention_token(&entry.path)), false)
        };
        let text = format!("{}{insert}{}", &draft.text[..start], &draft.text[end..]);
        let caret = start + insert.len();
        if !keep_open {
            self.menus.recent.retain(|p| *p != entry.path);
            self.menus.recent.insert(0, entry.path.clone());
            self.menus.recent.truncate(12);
        }
        self.input.update(cx, |input, cx| {
            input.set_draft(crate::dictation::Draft::new(&text, caret), cx)
        });
        if !keep_open {
            self.menus.kind = None;
            self.menus.dismissed = Some(text);
        }
        cx.notify();
    }

    /// Runs a menu command with `args`, clearing the composer.
    pub(super) fn run_menu_command(
        &mut self,
        command: &MenuCommand,
        args: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menus.kind = None;
        self.menus.dismissed = None;
        match &command.source {
            CommandSource::Bhippi(c) => self.run_bhippi_command(*c, args, window, cx),
            CommandSource::Agent | CommandSource::Skill => {
                let text = format!("/{} {args}", command.name).trim_end().to_string();
                self.send_composed(&text, window, cx);
            }
            CommandSource::Project(body) => {
                let text = expand_project_command(body, args);
                self.send_composed(&text, window, cx);
            }
            CommandSource::Video(ask) => {
                let name = self.beside.as_ref().and_then(|b| b.name.as_deref());
                match ask.words(name, args) {
                    Some(text) => self.send_composed(&text, window, cx),
                    None => {
                        self.input.update(cx, |input, cx| input.clear(cx));
                        cx.emit(ChatViewEvent::Request(ChatRequest::VideoExport));
                    }
                }
            }
        }
    }

    /// One of Bhippi's own commands: a picker or menu here, or the host's
    /// work (`ChatViewEvent::Command`).
    pub(super) fn run_bhippi_command(
        &mut self,
        command: BhippiCommand,
        args: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.input.update(cx, |input, cx| input.clear(cx));
        self.menus.kind = None;
        let args = args.trim().to_string();
        match command {
            BhippiCommand::Model => {
                self.open_model_picker(window, cx);
                if !args.is_empty() {
                    self.search.update(cx, |search, cx| search.set_text(args, cx));
                    self.search_changed(cx);
                }
            }
            BhippiCommand::Mode => self.open_mode_menu(window, cx),
            BhippiCommand::Rewind => self.open_last_rewind(cx),
            BhippiCommand::Fork => {
                if let Some((_, message_id)) = self.last_user_message() {
                    cx.emit(ChatViewEvent::Fork { message_id });
                }
            }
            BhippiCommand::Usage => {
                let agent_id = self.picker.choice().map(|c| c.agent_id.to_string());
                cx.emit(ChatViewEvent::Request(ChatRequest::OpenUsage { agent_id }));
            }
            BhippiCommand::Rename if !args.is_empty() => cx.emit(ChatViewEvent::Rename(args)),
            BhippiCommand::Rename => self.start_rename(window, cx),
            BhippiCommand::Qp => self.qp_command(&args, cx),
            // The host opens their dialogs for these texts.
            BhippiCommand::Handoff => cx.emit(ChatViewEvent::Send("/handoff".into())),
            BhippiCommand::Subchat => cx.emit(ChatViewEvent::Send(format!("/subchat {args}"))),
            BhippiCommand::Help => {
                // The whole menu, with the keys in its footer.
                self.input.update(cx, |input, cx| {
                    input.set_draft(crate::dictation::Draft::new("/", 1), cx)
                });
                self.focus_input(window, cx);
            }
            BhippiCommand::Clear
            | BhippiCommand::Compact
            | BhippiCommand::Export
            | BhippiCommand::AddDir
            | BhippiCommand::Resume => cx.emit(ChatViewEvent::Command { command, args }),
        }
        cx.notify();
    }

    /// A message typed as `/name args` that names one of Bhippi's commands
    /// (or a project command the agent does not run itself): run it.
    /// False when the text is for the agent.
    pub(super) fn run_typed_command(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((name, args)) = bhippi_protocol::parse_slash(text) else { return false };
        let catalog = self.menu_catalog();
        let Some(command) = catalog
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(name) || c.aliases.iter().any(|a| a == name))
        else {
            return false;
        };
        if matches!(command.source, CommandSource::Agent | CommandSource::Skill) {
            return false;
        }
        let command = command.clone();
        let args = args.to_owned();
        self.run_menu_command(&command, &args, window, cx);
        true
    }

    /// The files and folders `@` mentions in `text` name (absolute), for the
    /// message's file list; remembered as recent.
    pub(super) fn mentioned(&mut self, text: &str) -> Vec<PathBuf> {
        let Some(folder) = self.folder.clone() else { return Vec::new() };
        let found = crate::slash::mentioned_files(text, &folder);
        for path in found.iter().rev() {
            if let Ok(rel) = path.strip_prefix(&folder) {
                let mut rel = rel.to_string_lossy().replace('\\', "/");
                if path.is_dir() {
                    rel.push('/');
                }
                self.menus.recent.retain(|p| *p != rel);
                self.menus.recent.insert(0, rel);
            }
        }
        self.menus.recent.truncate(12);
        found
    }

    /// Smoke screenshots: the `/` menu (Claude Code's commands and two
    /// skills, a project command) or the `@` picker on made-up files.
    pub(super) fn demo_menus(&mut self, mention: bool, cx: &mut Context<Self>) {
        let mut commands = bhippi_protocol::claude_fallback_commands();
        for (name, description) in [
            ("docx", "Create, read and edit Word documents"),
            ("pdf", "Read, merge, split and fill PDF files"),
        ] {
            commands.push(AgentCommand { skill: true, ..AgentCommand::new(name, description) });
        }
        self.menus.agent_commands = commands;
        self.menus.project_commands = Arc::new(vec![crate::slash::parse_project_command(
            "release",
            "---\ndescription: Build, sign and publish a release\nargument-hint: <version>\n---\nRelease $1.",
        )]);
        let entry = |p: &str| FileEntry { path: p.to_owned(), dir: p.ends_with('/') };
        let files = [
            "app/",
            "app/src/",
            "app/src/shell/",
            "app/src/shell/settings.rs",
            "app/src/shell/settings_pages.rs",
            "app/src/shell/settings_memory.rs",
            "app/src/shell/settings_extra.rs",
            "crates/",
            "crates/bhippi-ui/",
            "crates/bhippi-ui/src/settings_row.rs",
            "docs/",
            "docs/settings-plan.md",
            "README.md",
        ];
        self.menus.files = Arc::new(files.into_iter().map(entry).collect());
        let folder = self.folder.clone().unwrap_or_else(|| PathBuf::from("demo-app"));
        self.folder = Some(folder.clone());
        // Fresh for the whole run: the made-up files stay.
        self.menus.scanned = Some((folder, Instant::now()));
        self.menus.recent = vec!["app/src/shell/settings_pages.rs".into()];
        let text = if mention { "Group the rows in @sett" } else { "/" };
        let caret = text.len();
        self.input
            .update(cx, |input, cx| input.set_draft(crate::dictation::Draft::new(text, caret), cx));
        self.sync_menus(cx);
        cx.notify();
    }
}

/// Where each section of the unfiltered `/` menu starts, and its title.
fn sections(rows: &[MenuCommand]) -> Vec<(usize, &'static str)> {
    let mut out = Vec::new();
    let mut last: Option<&'static str> = None;
    for (ix, row) in rows.iter().enumerate() {
        let title = match row.source {
            CommandSource::Bhippi(_) => "Bhippi",
            CommandSource::Agent => "Agent",
            CommandSource::Skill => "Skills",
            CommandSource::Project(_) => "Project commands",
            CommandSource::Video(_) => "Video",
        };
        if last != Some(title) {
            out.push((ix, title));
            last = Some(title);
        }
    }
    out
}

fn command_icon(source: &CommandSource) -> Icon {
    match source {
        CommandSource::Video(ask) => match ask.name {
            "shape" => Icon::Ratio,
            "looks" => Icon::Palette,
            "subtitles" => Icon::Subtitles,
            "check-video" => Icon::ShieldCheck,
            crate::videos::EXPORT => Icon::Upload,
            _ => Icon::Film,
        },
        CommandSource::Bhippi(c) => match c {
            BhippiCommand::Clear => Icon::Refresh,
            BhippiCommand::Compact => Icon::FoldVertical,
            BhippiCommand::Model => Icon::Brain,
            BhippiCommand::Mode => Icon::Shield,
            BhippiCommand::Rewind => Icon::Rewind,
            BhippiCommand::Fork => Icon::Fork,
            BhippiCommand::Export => Icon::FileText,
            BhippiCommand::AddDir => Icon::FolderPlus,
            BhippiCommand::Usage => Icon::Gauge,
            BhippiCommand::Rename => Icon::Pencil,
            BhippiCommand::Resume => Icon::List,
            BhippiCommand::Qp => Icon::CircleCheck,
            BhippiCommand::Handoff => Icon::Switch,
            BhippiCommand::Subchat => Icon::Branch,
            BhippiCommand::Help => Icon::Info,
        },
        CommandSource::Agent => Icon::Slash,
        CommandSource::Skill => Icon::Zap,
        CommandSource::Project(_) => Icon::FileCode,
    }
}

// Drawing.
impl ChatView {
    /// The open menu, anchored above the composer at its width.
    pub(super) fn render_composer_menu(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let kind = self.menus.kind?;
        let width = self.composer_w.get().clamp(300., 760.);
        let body = match kind {
            MenuKind::Slash => self.render_slash_list(theme, cx),
            MenuKind::Mention => self.render_mention_list(theme, cx),
        };
        let footer = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(14.))
            .px(px(12.))
            .h(px(28.))
            .border_t_1()
            .border_color(theme.border)
            .text_size(px(TEXT_META))
            .text_color(theme.text_faint)
            .child(key_hint("↑↓", "navigate", theme))
            .child(key_hint("Enter", if kind == MenuKind::Slash { "run" } else { "insert" }, theme))
            .child(key_hint(
                "Tab",
                if kind == MenuKind::Slash { "complete" } else { "open folder" },
                theme,
            ))
            .child(key_hint("Esc", "close", theme))
            .child(div().flex_1())
            .child(if kind == MenuKind::Slash { "@ to mention a file" } else { "/ for commands" });
        let menu = div()
            .id("composer-menu")
            .occlude()
            .cursor_default()
            .flex()
            .flex_col()
            .w(px(width))
            .rounded(px(RADIUS + 2.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .shadow_lg()
            .overflow_hidden()
            .font_family(FONT_UI)
            .text_size(px(TEXT_UI))
            .text_color(theme.text)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                if this.menus.kind.take().is_some() {
                    this.menus.closed_at = Some(Instant::now());
                    this.menus.dismissed = Some(this.input.read(cx).text().to_string());
                    cx.notify();
                }
            }))
            .child(body)
            .child(footer);
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_0()
                .child(
                    crate::layer(
                        anchored()
                            .anchor(Corner::BottomLeft)
                            .offset(point(px(0.), px(-6.)))
                            .snap_to_window_with_margin(px(8.))
                            .child(menu),
                    )
                    .with_priority(2),
                )
                .into_any_element(),
        )
    }

    fn render_slash_list(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.slash_rows();
        if rows.is_empty() {
            let query = self.menus.query.clone();
            return empty_line(
                format!("No command matches “/{query}”. Enter sends it as typed."),
                theme,
            );
        }
        let agent_name = self.agent_name.clone();
        let grouped = self.menus.query.trim().is_empty();
        let titles = if grouped { sections(&rows) } else { Vec::new() };
        let highlight = self.menus.highlight.min(rows.len() - 1);
        let mut children: Vec<AnyElement> = Vec::new();
        for (ix, row) in rows.into_iter().enumerate() {
            if let Some((_, title)) = titles.iter().find(|(start, _)| *start == ix) {
                let title: SharedString = if *title == "Agent" && !agent_name.is_empty() {
                    agent_name.clone()
                } else {
                    (*title).into()
                };
                children.push(section_title(title, ix > 0, theme));
            }
            children.push(self.command_row(ix, row, ix == highlight, !grouped, theme, cx));
        }
        div()
            .id("slash-list")
            .flex()
            .flex_col()
            .max_h(px(LIST_MAX_H))
            .p(px(4.))
            .overflow_y_scroll()
            .track_scroll(&self.menus.scroll)
            .children(children)
            .into_any_element()
    }

    fn command_row(
        &self,
        ix: usize,
        command: MenuCommand,
        highlighted: bool,
        show_tag: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tag = match &command.source {
            CommandSource::Bhippi(_) => show_tag.then_some("Bhippi"),
            CommandSource::Agent => None,
            CommandSource::Skill => Some("Skill"),
            CommandSource::Project(_) => Some("Project"),
            CommandSource::Video(_) => show_tag.then_some("Video"),
        };
        let glyph = command_icon(&command.source);
        let name = format!("/{}", command.name);
        let hint = command.hint.clone();
        let description = command.description.clone();
        let hover = theme.bg_hover;
        div()
            .id(("slash-row", ix))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .h(px(ROW_H))
            .px(px(8.))
            .rounded(px(RADIUS_SM))
            .cursor_pointer()
            .when(highlighted, |r| r.bg(hover))
            .child(icon(glyph).flex_none().size(px(14.)).text_color(if highlighted {
                theme.text
            } else {
                theme.text_faint
            }))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.))
                    .min_w(px(132.))
                    .max_w(px(260.))
                    .overflow_hidden()
                    .child(div().flex_none().font_weight(FontWeight::MEDIUM).child(name))
                    .when_some(hint, |d, hint| {
                        d.child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(TEXT_META))
                                .text_color(theme.text_faint)
                                .child(hint),
                        )
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child(description),
            )
            .when_some(tag, |r, tag| {
                r.child(
                    div()
                        .flex_none()
                        .px(px(6.))
                        .py(px(1.))
                        .rounded(px(4.))
                        .border_1()
                        .border_color(theme.border)
                        .text_size(px(10.5))
                        .text_color(theme.text_faint)
                        .child(tag),
                )
            })
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                if this.menus.highlight != ix {
                    this.menus.highlight = ix;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.menus.highlight = ix;
                this.accept_command(command.clone(), true, window, cx);
                this.focus_input(window, cx);
            }))
            .into_any_element()
    }

    fn render_mention_list(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let folder_name = self
            .folder
            .as_ref()
            .and_then(|f| f.file_name())
            .map(|n| n.to_string_lossy().into_owned());
        let Some(folder_name) = folder_name else {
            return empty_line("This chat has no folder to mention files from.".into(), theme);
        };
        let rows = self.mention_rows();
        let title =
            section_title(format!("Files and folders in {folder_name}").into(), false, theme);
        if rows.is_empty() {
            let text = if self.menus.scanning || self.menus.scanned.is_none() {
                "Reading the folder…".to_string()
            } else {
                format!("Nothing matches “{}”", self.menus.query)
            };
            return div()
                .flex()
                .flex_col()
                .p(px(4.))
                .child(title)
                .child(empty_line(text, theme))
                .into_any_element();
        }
        let highlight = self.menus.highlight.min(rows.len() - 1);
        let hover = theme.bg_hover;
        let list = rows.into_iter().enumerate().map(|(ix, entry)| {
            let highlighted = ix == highlight;
            let name = entry.name().to_string();
            let parent = entry.parent().to_string();
            let glyph = if entry.dir { Icon::Folder } else { Icon::File };
            div()
                .id(("mention-row", ix))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(10.))
                .h(px(ROW_H))
                .px(px(8.))
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .when(highlighted, |r| r.bg(hover))
                .child(icon(glyph).flex_none().size(px(14.)).text_color(if entry.dir {
                    theme.text_muted
                } else {
                    theme.text_faint
                }))
                .child(div().flex_none().max_w(px(320.)).truncate().child(name))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_faint)
                        .child(parent),
                )
                .on_mouse_move(cx.listener(move |this, _, _, cx| {
                    if this.menus.highlight != ix {
                        this.menus.highlight = ix;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.accept_mention(entry.clone(), false, cx);
                    this.focus_input(window, cx);
                }))
        });
        div()
            .id("mention-list")
            .flex()
            .flex_col()
            .max_h(px(LIST_MAX_H))
            .p(px(4.))
            .overflow_y_scroll()
            .track_scroll(&self.menus.scroll)
            .child(title)
            .children(list)
            .into_any_element()
    }
}

fn section_title(text: SharedString, gap: bool, theme: &Theme) -> AnyElement {
    div()
        .flex_none()
        .px(px(8.))
        .when(gap, |d| d.mt(px(6.)))
        .pt(px(4.))
        .pb(px(3.))
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.text_faint)
        .child(text)
        .into_any_element()
}

fn empty_line(text: String, theme: &Theme) -> AnyElement {
    div()
        .px(px(12.))
        .py(px(10.))
        .text_size(px(TEXT_META))
        .text_color(theme.text_muted)
        .child(text)
        .into_any_element()
}

fn key_hint(key: &'static str, what: &'static str, theme: &Theme) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(5.))
        .child(
            div()
                .px(px(4.))
                .rounded(px(3.))
                .bg(theme.bg_hover)
                .text_color(theme.text_muted)
                .child(key),
        )
        .child(what)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_start_where_the_source_changes() {
        let commands = catalog(
            &[BhippiCommand::Clear, BhippiCommand::Compact],
            &[
                AgentCommand::new("context", "x"),
                AgentCommand { skill: true, ..AgentCommand::new("docx", "y") },
            ],
            &[crate::slash::parse_project_command("deploy", "Deploy")],
        );
        assert_eq!(
            sections(&commands),
            vec![(0, "Bhippi"), (2, "Agent"), (3, "Skills"), (4, "Project commands")]
        );
        // Where videos are made there is a group for them, and a command of
        // the project with one of its names stays.
        let own = crate::slash::parse_project_command("looks", "Our looks");
        let all = with_videos(catalog(&[BhippiCommand::Clear], &[], &[own]));
        assert_eq!(sections(&all), vec![(0, "Video"), (5, "Bhippi"), (6, "Project commands")]);
        assert_eq!(filter(&all, "vid")[0].name, "check-video");
    }
}
