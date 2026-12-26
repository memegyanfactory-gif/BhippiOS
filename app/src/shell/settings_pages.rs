//! Settings pages: Projects, Archived chats, Permissions, Terminal, Browser,
//! Git, MCP servers, Notifications, Privacy & Security, Feedback and About,
//! plus the settings search box.

use bhippi_core::delete_chat::{ChatFolder, DeleteChatError, DeletedChat};
use bhippi_terminal::ShellKind;
use bhippi_ui::icons::Icon;
use bhippi_ui::kit::Ellipsis as _;
use bhippi_ui::theme::{CARD_PAD, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_META, TEXT_UI};
use bhippi_ui::{TextInput, TextInputEvent};
use chrono::{Local, TimeZone};
use gpui::{AnyElement, Context, Entity, FontWeight, SharedString, Window, div, prelude::*, px};

use super::settings::{
    Confirm, Field, McpForm, Section, button, choices, danger_button, icon_button, input_box, note,
    note_row, page, plain_section, section, setting_block, setting_row, stepper, toggle,
};
use super::{Shell, glass};
use crate::notify::NotifyKind;
use crate::prefs::{self, WorkspaceModePref};

/// The line shown after a chat was deleted.
fn deleted_text(done: &DeletedChat) -> String {
    let mut text = "Chat deleted.".to_string();
    if done.bytes > 0 {
        let size = bhippi_formats::picture::file_size_text(done.bytes);
        text = format!("Chat deleted with its files: {size} freed.");
    }
    if let Some(first) = done.left.first() {
        text.push_str(&format!(" Some files could not be deleted: {}", first.display()));
    }
    text
}

/// The value under HKCU\…\Run that starts Bhippi at sign-in.
const RUN_VALUE: &str = "BhippiOS";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// Whether Windows starts Bhippi at sign-in.
pub fn launch_at_signin() -> bool {
    #[cfg(windows)]
    {
        windows_registry::CURRENT_USER
            .open(RUN_KEY)
            .and_then(|key| key.get_string(RUN_VALUE))
            .is_ok()
    }
    #[cfg(not(windows))]
    false
}

/// The Run command for `exe`: started at sign-in, Bhippi goes straight to
/// the notification area (no window, no splash).
pub fn run_command(exe: &std::path::Path) -> String {
    format!("\"{}\" {}", exe.display(), crate::instance::BACKGROUND_ARG)
}

/// The Run value an older Bhippi wrote for this very exe (without
/// `--background`), brought up to date; `None` when it is current or
/// belongs to another copy of Bhippi.
pub fn upgraded_run_value(current: &str, exe: &std::path::Path) -> Option<String> {
    let old = format!("\"{}\"", exe.display());
    let plain = exe.display().to_string();
    let value = current.trim();
    (value.eq_ignore_ascii_case(&old) || value.eq_ignore_ascii_case(&plain))
        .then(|| run_command(exe))
}

/// A sign-in start an older version set up for this exe now starts in the
/// notification area too. Other copies' values are left alone.
pub fn refresh_launch_at_signin() {
    #[cfg(windows)]
    {
        let Ok(exe) = std::env::current_exe() else { return };
        let Ok(key) = windows_registry::CURRENT_USER.create(RUN_KEY) else { return };
        let Ok(current) = key.get_string(RUN_VALUE) else { return };
        if let Some(value) = upgraded_run_value(&current, &exe) {
            let _ = key.set_string(RUN_VALUE, value);
        }
    }
}

/// Adds or removes the sign-in start for this exe.
pub fn set_launch_at_signin(on: bool) -> Result<(), String> {
    if bhippi_protocol::hands_tied() {
        return Ok(());
    }
    #[cfg(windows)]
    {
        let key = windows_registry::CURRENT_USER.create(RUN_KEY).map_err(|e| e.message())?;
        if on {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            key.set_string(RUN_VALUE, run_command(&exe)).map_err(|e| e.message())
        } else if key.get_string(RUN_VALUE).is_ok() {
            key.remove_value(RUN_VALUE).map_err(|e| e.message())
        } else {
            Ok(())
        }
    }
    #[cfg(not(windows))]
    {
        let _ = on;
        Err("only on Windows".into())
    }
}

/// Third-party parts Bhippi is built from, with their licenses.
const LICENSES: &[(&str, &str)] = &[
    ("GPUI (Zed Industries)", "Apache-2.0"),
    ("alacritty_terminal", "Apache-2.0"),
    ("portable-pty (WezTerm)", "MIT"),
    ("wry (Tauri)", "Apache-2.0 or MIT"),
    ("webview2-com, windows-rs (Microsoft)", "MIT or Apache-2.0"),
    ("Microsoft Edge WebView2 Runtime", "Microsoft software license (part of Windows)"),
    ("rusqlite and SQLite", "MIT; SQLite is public domain"),
    ("tokio, async-channel", "MIT"),
    ("serde, serde_json", "MIT or Apache-2.0"),
    ("cpal", "Apache-2.0"),
    ("image, zip", "MIT or Apache-2.0; MIT"),
];

/// A path or value shown beside its buttons, cut short when long.
/// The whole value shows on hover.
fn value_text(text: impl Into<SharedString>) -> gpui::Stateful<gpui::Div> {
    let text: SharedString = text.into();
    div()
        .id(SharedString::from(format!("value-{text}")))
        .min_w_0()
        .max_w(px(300.))
        .ellipsis()
        .text_color(glass::muted())
        .tooltip(bhippi_ui::kit::tooltip(text.clone()))
        .child(text)
}

/// Controls side by side.
fn controls() -> gpui::Div {
    div().flex().items_center().min_w_0().gap(px(SPACE_MD))
}

impl Shell {
    /// The search box above the page list, made on first use.
    pub(super) fn ensure_settings_search(&mut self, cx: &mut Context<Self>) -> Entity<TextInput> {
        if let Some(search) = &self.settings.search {
            return search.clone();
        }
        let search = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Search settings", cx);
            input.set_max_lines(1, cx);
            input
        });
        cx.subscribe(&search, |this, _, event, cx| {
            if matches!(event, TextInputEvent::Changed) {
                this.settings.scroll.set_offset(gpui::Point::default());
                cx.notify();
            }
        })
        .detach();
        self.settings.search = Some(search.clone());
        search
    }

    /// The smoke run's settings search with `query` typed.
    pub fn demo_settings_search(&mut self, query: &str, cx: &mut Context<Self>) {
        let search = self.ensure_settings_search(cx);
        let query = query.to_string();
        search.update(cx, |input, cx| input.set_text(query, cx));
        cx.notify();
    }

    /// The smoke run: Settings › Archived chats with the first archived
    /// chat's "Delete forever?" open (nothing is deleted).
    pub fn demo_archived_delete_confirm(&mut self, cx: &mut Context<Self>) {
        let first = self
            .store
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .archived_chats()
            .ok()
            .and_then(|chats| chats.into_iter().next());
        if let Some(chat) = first {
            self.ask_delete_chat(&chat.id, cx);
        }
    }

    /// The smoke run's Settings › Permissions with its question open.
    pub fn demo_settings_confirm(&mut self) {
        self.settings.confirm = Some(Confirm::AllowBypass);
    }

    /// Opens a text field of a settings page for editing.
    fn edit_field(&mut self, field: Field, window: &mut Window, cx: &mut Context<Self>) {
        let (current, placeholder) = match field {
            Field::Homepage => (prefs::homepage(&self.store).unwrap_or_default(), "https://…"),
            Field::BranchPrefix => (bhippi_core::branch_prefix(&self.store), "none, e.g. team/"),
        };
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder(placeholder, cx);
            input.set_max_lines(1, cx);
            input.set_text(current, cx);
            input
        });
        cx.subscribe_in(&input, window, move |this, _, event, _, cx| {
            if let TextInputEvent::Submit(text) = event {
                this.save_field(field, text.trim(), cx);
                this.settings.edit = None;
                cx.notify();
            }
        })
        .detach();
        input.update(cx, |input, _| input.focus(window));
        self.settings.edit = Some((field, input));
        cx.notify();
    }

    fn save_field(&mut self, field: Field, text: &str, cx: &mut Context<Self>) {
        match field {
            Field::Homepage => {
                let homepage = if text.is_empty() {
                    None
                } else {
                    match self.web.as_ref().map(|web| web.host.resolve(text)) {
                        Some(Err(why)) => {
                            self.settings.notice =
                                Some((Section::Browser, format!("Not saved: {why}")));
                            return;
                        }
                        Some(Ok(url)) => Some(url),
                        None => Some(text.to_string()),
                    }
                };
                self.save_setting(prefs::BROWSER_HOMEPAGE_KEY, homepage.as_deref().unwrap_or(""));
                if let Some(web) = &self.web {
                    web.host.set_homepage(homepage);
                }
            }
            Field::BranchPrefix => {
                let prefix = bhippi_core::normalize_branch_prefix(text);
                self.save_setting(bhippi_core::BRANCH_PREFIX_KEY, &prefix);
            }
        }
        cx.notify();
    }

    /// A field's value with a Change button, or its input while editing.
    fn field_control(
        &self,
        field: Field,
        shown: String,
        id: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match &self.settings.edit {
            Some((editing, input)) if *editing == field => {
                input_box(input.clone(), 280.).into_any_element()
            }
            _ => controls()
                .child(value_text(shown))
                .child(button(id, "Change").on_click(
                    cx.listener(move |this, _, window, cx| this.edit_field(field, window, cx)),
                ))
                .into_any_element(),
        }
    }

    pub(super) fn render_projects_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let mode = prefs::workspace_mode(&self.store);
        let limit = self.workspace.read(cx).max_running();
        let focus = self.workspace.read(cx).focus_one_project();
        let mode_detail = match mode {
            WorkspaceModePref::Auto => {
                "The first chat in a project works in its folder; later chats in a git project \
                 get their own worktree, so two agents never edit the same files."
            }
            WorkspaceModePref::Shared => {
                "Every chat works in the project folder. Agents may edit the same files."
            }
            WorkspaceModePref::Worktree => {
                "Every chat in a git project gets its own worktree and branch, even the first."
            }
        };
        page(Section::Projects, None)
            .children(self.page_notice(Section::Projects))
            .child(section(
                "Projects",
                [setting_row(
                    "Projects folder",
                    "New projects are created here.",
                    controls().child(value_text(self.projects_root.display().to_string())).child(
                        icon_button("projects-root", Icon::Folder, "Change…")
                            .on_click(cx.listener(|this, _, _, cx| this.pick_projects_root(cx))),
                    ),
                )],
            ))
            .child(section(
                "Chats",
                [
                    setting_row(
                        "Default workspace",
                        mode_detail,
                        choices(
                            "ws-mode",
                            WorkspaceModePref::ALL.map(|m| (m, m.label().to_string())),
                            mode,
                            cx,
                            |this, m, _| this.save_setting(prefs::WORKSPACE_MODE_KEY, m.as_str()),
                        ),
                    ),
                    self.render_plan_setting(cx),
                    self.render_qa_passes_setting(cx),
                    self.render_auto_qa_setting(cx),
                    setting_row(
                        "Chats running at once",
                        "Messages beyond this wait as Queued and start in order.",
                        stepper(
                            "limit",
                            limit.to_string(),
                            28.,
                            cx.listener(move |this, _, _, cx| {
                                let n = limit.saturating_sub(1).max(1);
                                this.workspace.update(cx, |w, _| w.set_max_running(n));
                                cx.notify();
                            }),
                            cx.listener(move |this, _, _, cx| {
                                let n = (limit + 1).min(16);
                                this.workspace.update(cx, |w, _| w.set_max_running(n));
                                cx.notify();
                            }),
                        ),
                    ),
                ],
            ))
            .child(section(
                "Sidebar",
                [setting_row(
                    "Focus one project",
                    "On: the project panel shows only the active project's chats; the other \
                     projects stay as their rows beside it. Off: the panel lists every project \
                     with its chats, the active one first.",
                    toggle("focus-one-project", focus).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.workspace.update(cx, |w, cx| w.set_focus_one_project(!focus, cx));
                            cx.notify();
                        },
                    )),
                )],
            ))
            .child(self.render_subchat_settings(cx))
            .into_any_element()
    }

    /// Settings › Projects › Chats › "Agents plan multi-step work as a task list".
    fn render_plan_setting(&self, cx: &mut Context<Self>) -> AnyElement {
        let on = prefs::get(&self.store, prefs::PLAN_TASKS_KEY).as_deref() != Some("off");
        setting_row(
            "Agents plan multi-step work as a task list",
            "Like Claude Code: for anything with more than one step the agent first writes a \
             task list and keeps it up to date, shown live above the composer. Applies to chats \
             started or restarted after the change.",
            toggle("plan-tasks", on).on_click(cx.listener(move |this, _, _, cx| {
                this.save_setting(prefs::PLAN_TASKS_KEY, if on { "off" } else { "on" });
                cx.notify();
            })),
        )
    }

    /// Settings › Projects › Chats › QA passes (1–3).
    fn render_qa_passes_setting(&self, cx: &mut Context<Self>) -> AnyElement {
        let passes = bhippi_ui::theme::ui_prefs(cx).qa_passes;
        let save = |n: u8| {
            move |this: &mut Shell,
                  _: &gpui::ClickEvent,
                  _: &mut Window,
                  cx: &mut Context<Shell>| {
                this.save_setting(prefs::QA_PASSES_KEY, &n.to_string());
                prefs::apply_ui(&this.store, cx);
                cx.notify();
            }
        };
        setting_row(
            "QA passes",
            "How many quality passes the chat's QA button runs on your last request. Each pass \
             reviews the work, fixes what it finds and re-runs the checks; they stop early when \
             a pass finds nothing.",
            stepper(
                "qa-passes",
                passes.to_string(),
                28.,
                cx.listener(save(passes.saturating_sub(1).max(1))),
                cx.listener(save((passes + 1).min(bhippi_ui::theme::UiPrefs::QA_PASSES_MAX))),
            ),
        )
    }

    /// Settings › Projects › Chats › "Run QA passes automatically after big tasks".
    fn render_auto_qa_setting(&self, cx: &mut Context<Self>) -> AnyElement {
        let on = bhippi_ui::theme::ui_prefs(cx).auto_qa;
        setting_row(
            "Run QA passes automatically after big tasks",
            "After a turn that edited files and took more than two minutes, the QA passes run \
             by themselves.",
            toggle("auto-qa", on).on_click(cx.listener(move |this, _, _, cx| {
                this.save_setting(prefs::AUTO_QA_KEY, if on { "off" } else { "on" });
                prefs::apply_ui(&this.store, cx);
                cx.notify();
            })),
        )
    }

    /// Settings › Projects › Sub-chats (on/off, how many, how deep).
    fn render_subchat_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        use bhippi_core::subchats::SubChatSettings;
        let settings = SubChatSettings::load(
            &self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        let save = |change: fn(&mut SubChatSettings, usize), value: usize| {
            move |this: &mut Shell, cx: &mut Context<Shell>| {
                let store = this.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                let mut settings = SubChatSettings::load(&store);
                change(&mut settings, value);
                let saved = settings.save(&store);
                drop(store);
                if let Err(err) = saved {
                    this.error = Some(format!("Could not save: {err}").into());
                }
                cx.notify();
            }
        };
        let enabled = settings.enabled;
        let team = settings.team;
        section(
            "Sub-chats",
            [
                setting_row(
                    "Let chats start sub-chats",
                    "Agents may split their work into sub-chats in the same project \
                     (subchat_spawn); they show under their chat in the sidebar and report back. \
                     Off: only you can start one (a chat's ⋯ menu or /subchat).",
                    toggle("subchats-enabled", enabled).on_click(cx.listener(
                        move |this, _, _, cx| {
                            save(|s, v| s.enabled = v == 1, usize::from(!enabled))(this, cx);
                        },
                    )),
                ),
                setting_row(
                    "Sub-chats per chat",
                    "How many sub-chats may work at once. Finished chats free their slots.",
                    choices(
                        "subchats-max",
                        [1usize, 2, 3, 4, 6, 8].map(|n| (n, n.to_string())),
                        settings.max_children,
                        cx,
                        move |this, n, cx| save(|s, v| s.max_children = v, n)(this, cx),
                    ),
                ),
                setting_row(
                    "Nesting depth",
                    "1: only top-level chats start sub-chats. 2: a sub-chat may start its own.",
                    choices(
                        "subchats-depth",
                        [1usize, 2, 3].map(|n| (n, n.to_string())),
                        settings.max_depth,
                        cx,
                        move |this, n, cx| save(|s, v| s.max_depth = v, n)(this, cx),
                    ),
                ),
                setting_row(
                    "Team runs",
                    "Agents may hand Bhippi a task list (subchat_team). Bhippi runs it on \
                     sub-chats, at most five at once, in dependency order, one writer per \
                     file, and waits for a check before a task counts as done.",
                    toggle("subchats-team", team).on_click(cx.listener(move |this, _, _, cx| {
                        save(|s, v| s.team = v == 1, usize::from(!team))(this, cx);
                    })),
                ),
            ],
        )
    }

    /// Settings › Archived chats: auto-archive, and the chats put away.
    pub(super) fn render_archived_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let days = prefs::auto_archive_days(&self.store);
        let archived = self
            .store
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .archived_chats()
            .unwrap_or_default();
        let projects: Vec<(String, String)> = self
            .workspace
            .read(cx)
            .projects()
            .iter()
            .map(|p| (p.id.clone(), p.name.clone()))
            .collect();
        let project_name = |id: &str| {
            projects.iter().find(|(pid, _)| pid == id).map(|(_, n)| n.clone()).unwrap_or_default()
        };
        const SHOWN: usize = 50;
        let mut list = div().flex().flex_col();
        if archived.is_empty() {
            list = list.child(note("No archived chats."));
        }
        for (ix, chat) in archived.iter().take(SHOWN).enumerate() {
            let when = Local
                .timestamp_millis_opt(chat.updated_at)
                .single()
                .map(|t| t.format("%-d %b %Y").to_string())
                .unwrap_or_default();
            let row = div()
                .flex()
                .flex_col()
                .gap(px(SPACE_SM))
                .py(px(SPACE_MD))
                .when(ix > 0, |r| r.border_t_1().border_color(glass::edge()));
            list = list.child(
                row.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(SPACE_LG))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .ellipsis()
                                .child(chat.display_name().to_string()),
                        )
                        .child(
                            div()
                                .max_w(px(220.))
                                .truncate()
                                .text_size(px(TEXT_META))
                                .text_color(glass::muted())
                                .child(project_name(&chat.project_id)),
                        )
                        .child(
                            div()
                                .w(px(96.))
                                .flex()
                                .justify_end()
                                .text_size(px(TEXT_META))
                                .text_color(glass::faint())
                                .child(when),
                        )
                        .child(self.archived_row_actions(&chat.id, cx)),
                )
                .children(self.delete_chat_detail(&chat.id)),
            );
        }
        if archived.len() > SHOWN {
            list = list.child(
                div()
                    .pt(px(SPACE_MD))
                    .child(note(format!("And {} older.", archived.len() - SHOWN))),
            );
        }
        let count = archived.len();
        page(Section::ArchivedChats, None)
            .children(self.page_notice(Section::ArchivedChats))
            .child(section(
                "Auto-archive",
                [setting_row(
                    "Auto-archive",
                    "Archive chats untouched for this long (pinned, running and waiting chats are \
                     kept). Checked at start and every few hours; archived chats keep their \
                     history.",
                    controls()
                        .child(choices(
                            "archive-days",
                            prefs::AUTO_ARCHIVE_CHOICES.map(|d| {
                                (d, if d == 0 { "Never".to_string() } else { format!("{d} days") })
                            }),
                            days,
                            cx,
                            |this, d, _| this.save_setting(prefs::AUTO_ARCHIVE_KEY, &d.to_string()),
                        ))
                        .when(days > 0, |row| {
                            row.child(button("archive-now", "Archive now").on_click(cx.listener(
                                |this, _, window, cx| {
                                    let n = this
                                        .workspace
                                        .update(cx, |w, cx| w.auto_archive(window, cx));
                                    let text = match n {
                                        0 => "No chats were old enough to archive.".to_string(),
                                        1 => "Archived 1 chat.".to_string(),
                                        n => format!("Archived {n} chats."),
                                    };
                                    this.settings.notice = Some((Section::ArchivedChats, text));
                                    cx.notify();
                                },
                            )))
                        }),
                )],
            ))
            .child(section(
                format!("Archived chats · {count}"),
                [setting_block(
                    "Archived chats",
                    "Newest first. Their history and worktrees are kept. Open or Restore puts a chat \
                     back in its project's list; Delete removes it, its history and its files on \
                     this PC for good.",
                    list,
                )],
            ))
            .into_any_element()
    }

    /// Asks "Delete forever?" for this chat and looks at its folder meanwhile.
    pub(super) fn ask_delete_chat(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        self.settings.confirm = Some(Confirm::DeleteChat(chat_id.to_string()));
        self.settings.chat_folder = None;
        let look = self.workspace.update(cx, |w, cx| w.look_at_chat_folder(chat_id, cx));
        let id = chat_id.to_string();
        cx.spawn(async move |this, cx| {
            let folder = look.await;
            this.update(cx, |this, cx| {
                if this.settings.confirm == Some(Confirm::DeleteChat(id.clone())) {
                    this.settings.chat_folder = Some((id, folder));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn asked_folder(&self, chat_id: &str) -> Option<&ChatFolder> {
        self.settings.chat_folder.as_ref().filter(|(id, _)| id == chat_id).map(|(_, f)| f)
    }

    /// Under a chat being asked about: what goes with it and what stays.
    fn delete_chat_detail(&self, chat_id: &str) -> Option<AnyElement> {
        if self.settings.confirm != Some(Confirm::DeleteChat(chat_id.to_string())) {
            return None;
        }
        let folder = self.asked_folder(chat_id);
        let danger = matches!(folder, Some(ChatFolder::Goes { unsaved: true, .. }));
        let text = match folder {
            None => "Looking at its folder…".to_string(),
            Some(ChatFolder::None) => {
                "Its messages, checkpoints, agent session and pasted images are deleted."
                    .to_string()
            }
            Some(ChatFolder::Goes { path, unsaved: false }) => format!(
                "Its folder is deleted too, with the build files in it: {}. Its commits stay in \
                 your repository.",
                path.display()
            ),
            Some(ChatFolder::Goes { path, unsaved: true }) => format!(
                "Its folder has changes that were never committed. They will be lost: {}",
                path.display()
            ),
            Some(ChatFolder::Stays { path }) => format!(
                "Its folder stays, because you made it or another chat works in it: {}",
                path.display()
            ),
        };
        Some(
            div()
                .text_size(px(TEXT_META))
                .text_color(if danger { glass::danger() } else { glass::muted() })
                .child(text)
                .into_any_element(),
        )
    }

    fn delete_archived_chat(
        &mut self,
        chat_id: &str,
        discard: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.settings.deleting.insert(chat_id.to_string()) {
            return;
        }
        self.settings.confirm = None;
        self.settings.notice = None;
        let work =
            self.workspace.update(cx, |w, cx| w.delete_chat_forever(chat_id, discard, window, cx));
        let id = chat_id.to_string();
        cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |this, cx| {
                this.settings.deleting.remove(&id);
                let text = match result {
                    Ok(done) => deleted_text(&done),
                    Err(DeleteChatError::Unsaved(path)) => {
                        this.settings.confirm = Some(Confirm::DeleteChat(id.clone()));
                        this.settings.chat_folder =
                            Some((id, ChatFolder::Goes { path, unsaved: true }));
                        cx.notify();
                        return;
                    }
                    Err(err) => format!(
                        "The chat was kept: {err}. Close programs and terminals that use the \
                         folder, then try again."
                    ),
                };
                this.settings.notice = Some((Section::ArchivedChats, text));
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Open, Restore and Delete for one archived chat; Delete asks first.
    fn archived_row_actions(&self, chat_id: &str, cx: &mut Context<Self>) -> AnyElement {
        if self.settings.deleting.contains(chat_id) {
            return controls()
                .flex_none()
                .child(
                    div()
                        .text_size(px(TEXT_META))
                        .text_color(glass::muted())
                        .child("Deleting with its files…"),
                )
                .into_any_element();
        }
        let asking =
            self.settings.confirm.as_ref() == Some(&Confirm::DeleteChat(chat_id.to_string()));
        if asking {
            let id = chat_id.to_string();
            let unsaved =
                matches!(self.asked_folder(chat_id), Some(ChatFolder::Goes { unsaved: true, .. }));
            return controls()
                .flex_none()
                .child(
                    div()
                        .text_size(px(TEXT_META))
                        .text_color(glass::muted())
                        .child("Delete forever?"),
                )
                .child(
                    danger_button(
                        SharedString::from(format!("archived-delete-yes-{id}")),
                        if unsaved { "Delete anyway" } else { "Delete" },
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.delete_archived_chat(&id, unsaved, window, cx);
                    })),
                )
                .child(
                    button(SharedString::from(format!("archived-delete-no-{chat_id}")), "Cancel")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.settings.confirm = None;
                            cx.notify();
                        })),
                )
                .into_any_element();
        }
        let (open_id, restore_id, delete_id) =
            (chat_id.to_string(), chat_id.to_string(), chat_id.to_string());
        controls()
            .flex_none()
            .child(button(SharedString::from(format!("archived-open-{chat_id}")), "Open").on_click(
                cx.listener(move |this, _, window, cx| {
                    let done = this
                        .workspace
                        .update(cx, |w, cx| w.restore_chat(&open_id, true, window, cx));
                    if done {
                        this.close_settings(cx);
                    } else {
                        this.settings.notice =
                            Some((Section::ArchivedChats, "Could not open the chat.".into()));
                        cx.notify();
                    }
                }),
            ))
            .child(
                button(SharedString::from(format!("archived-restore-{chat_id}")), "Restore")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let done = this
                            .workspace
                            .update(cx, |w, cx| w.restore_chat(&restore_id, false, window, cx));
                        let text = if done {
                            "Restored: the chat is back in its project's list.".to_string()
                        } else {
                            "Could not restore the chat.".to_string()
                        };
                        this.settings.notice = Some((Section::ArchivedChats, text));
                        cx.notify();
                    })),
            )
            .child(
                icon_button(
                    SharedString::from(format!("archived-delete-{chat_id}")),
                    Icon::Trash,
                    "Delete",
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.ask_delete_chat(&delete_id, cx);
                })),
            )
            .into_any_element()
    }

    pub(super) fn render_permissions_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let allowed = prefs::bypass_allowed(&self.store);
        let asking = self.settings.confirm == Some(Confirm::AllowBypass);
        let confirm = asking.then(|| {
            div()
                .flex()
                .flex_col()
                .gap(px(SPACE_MD))
                .px(px(CARD_PAD))
                .py(px(SPACE_LG))
                .rounded(px(bhippi_ui::theme::RADIUS_LG))
                .bg(glass::tint(glass::danger(), 0.12))
                .border_1()
                .border_color(glass::tint(glass::danger(), 0.4))
                .child(div().font_weight(FontWeight::SEMIBOLD).child("Turn on Bypass permissions?"))
                .child(note(
                    "Agents in Bypass mode run commands and change or delete files without \
                     asking, including outside the project. Use it only in folders that are \
                     backed up or that you can afford to lose.",
                ))
                .child(
                    controls()
                        .child(danger_button("bypass-yes", "Turn on").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.save_setting(prefs::BYPASS_ALLOWED_KEY, "on");
                                this.settings.confirm = None;
                                cx.notify();
                            },
                        )))
                        .child(button("bypass-no", "Cancel").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.settings.confirm = None;
                                cx.notify();
                            },
                        ))),
                )
        });
        page(Section::Permissions, None)
            .children(confirm)
            .child(section(
                "Modes",
                [
                    self.render_default_mode(cx),
                    setting_row(
                        "Allow Bypass permissions",
                        "Off: the Bypass mode asks for confirmation before any chat can use it. \
                         On: chats can switch to it from the mode menu.",
                        toggle("allow-bypass", allowed).on_click(cx.listener(
                            move |this, _, _, cx| {
                                if allowed {
                                    this.save_setting(prefs::BYPASS_ALLOWED_KEY, "off");
                                    // New chats no longer start in Bypass.
                                    let workspace = this.workspace.clone();
                                    workspace.update(cx, |w, _| {
                                        if w.default_mode()
                                            == bhippi_protocol::PermissionMode::FullAuto
                                        {
                                            w.set_default_mode(
                                                bhippi_protocol::PermissionMode::Auto,
                                            );
                                        }
                                    });
                                } else {
                                    this.settings.confirm = Some(Confirm::AllowBypass);
                                }
                                cx.notify();
                            },
                        )),
                    ),
                ],
            ))
            .child(plain_section([setting_row(
                "Allow rules",
                "Tools and commands a project's chats may use without asking.",
                icon_button("permissions-open-rules", Icon::ListTodo, "Open Rules").on_click(
                    cx.listener(|this, _, _, cx| this.select_section(Section::Rules, cx)),
                ),
            )]))
            .into_any_element()
    }

    /// Re-reads Settings › Terminal and hands it to the terminal tabs.
    pub(super) fn apply_terminal_prefs(&mut self, cx: &mut Context<Self>) {
        let prefs = prefs::terminal_prefs(&self.store, &self.settings.shells);
        if let Some((_, tabs)) = &self.settings.provider_terminal {
            tabs.update(cx, |tabs, cx| tabs.set_prefs(prefs.clone(), cx));
        }
        self.workspace.update(cx, |w, cx| w.set_terminal_prefs(prefs, cx));
    }

    /// Settings › 3D & engine: the load limit (80 % unless changed) and the
    /// viewer's frame cap (engine plan G1.14).
    pub(super) fn render_engine_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let limit = prefs::engine_load_limit();
        let cap = prefs::engine_frame_cap();
        let memory = match (
            crate::import_worker::physical_memory(),
            crate::import_worker::budget_for(limit),
        ) {
            (Some(total), Some(budget)) => format!(
                "Reading a 3D file may use up to {:.1} GB of this PC's {:.1} GB. A file that needs \
                 more stops with a message; Bhippi keeps running.",
                budget as f64 / f64::from(1u32 << 30),
                total as f64 / f64::from(1u32 << 30)
            ),
            _ => "The share of this PC's memory, processor and graphics card the 3D viewer and \
                  the engine may use."
                .to_string(),
        };
        page(Section::Engine, None)
            .child(section(
                "Load limit",
                [setting_row(
                    "Load limit",
                    memory,
                    choices(
                        "engine-load",
                        prefs::ENGINE_LOAD_LIMIT_CHOICES.map(|p| (p, format!("{p} %"))),
                        limit,
                        cx,
                        |this, p, _| {
                            this.save_setting(prefs::ENGINE_LOAD_LIMIT_KEY, &p.to_string());
                            prefs::load_engine_prefs(&this.store);
                        },
                    ),
                )],
            ))
            .child(section(
                "3D viewer",
                [setting_row(
                    "Frame cap",
                    "Frames a second while the model moves or plays. It draws nothing at all \
                     while still.",
                    choices(
                        "engine-fps",
                        prefs::ENGINE_FRAME_CAP_CHOICES.map(|f| (f, format!("{f} fps"))),
                        cap,
                        cx,
                        |this, f, _| {
                            this.save_setting(prefs::ENGINE_FRAME_CAP_KEY, &f.to_string());
                            prefs::load_engine_prefs(&this.store);
                        },
                    ),
                )],
            ))
            .child(section(
                "Games",
                [setting_row(
                    "QA level",
                    "What runs when an agent ends a game phase. Gate only: the engine's checks. \
                     Standard: the agent also checks every requirement. Thorough: a second, \
                     read-only reviewer must sign off too. Strict: you also see each round of \
                     pictures and say when it is good; only then can the game be exported.",
                    choices(
                        "game-qa",
                        prefs::GAME_QA_LEVEL_CHOICES.map(|l| {
                            (
                                l,
                                match l {
                                    0 => "Gate only".to_string(),
                                    1 => "Standard".to_string(),
                                    2 => "Thorough".to_string(),
                                    _ => "Strict".to_string(),
                                },
                            )
                        }),
                        prefs::game_qa_level(),
                        cx,
                        |this, l, _| {
                            this.save_setting(prefs::GAME_QA_LEVEL_KEY, &l.to_string());
                            prefs::load_engine_prefs(&this.store);
                        },
                    ),
                )],
            ))
            .into_any_element()
    }

    pub(super) fn render_terminal_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = prefs::terminal_prefs(&self.store, &self.settings.shells);
        let installed: Vec<_> =
            self.settings.shells.iter().map(|s| (s.kind, s.kind.label().to_string())).collect();
        let missing: Vec<&str> = ShellKind::ALL
            .into_iter()
            .filter(|k| !self.settings.shells.iter().any(|s| s.kind == *k))
            .map(ShellKind::label)
            .collect();
        let shell_control = match current.shell.as_ref() {
            Some(shell) => choices("shell", installed, shell.kind, cx, |this, kind, cx| {
                this.save_setting(prefs::TERMINAL_SHELL_KEY, kind.id());
                this.apply_terminal_prefs(cx);
            })
            .into_any_element(),
            None => div()
                .text_color(glass::danger())
                .child("No shell found. Install PowerShell 7 or Git for Windows.")
                .into_any_element(),
        };
        let shell_detail = if missing.is_empty() {
            "What the Terminal panel's + starts. Open tabs keep their shell.".to_string()
        } else {
            format!(
                "What the Terminal panel's + starts. Open tabs keep their shell. Not found on \
                 this PC: {}.",
                missing.join(", ")
            )
        };
        page(Section::Terminal, None)
            .child(section("Shell", [setting_row("Shell", shell_detail, shell_control)]))
            .child(section(
                "Text and cursor",
                [
                    setting_row(
                        "Text size",
                        "In points; applies to open tabs at once.",
                        choices(
                            "term-font",
                            prefs::TERMINAL_FONT_CHOICES.map(|s| (s as u32, format!("{s}"))),
                            current.font_size as u32,
                            cx,
                            |this, size, cx| {
                                this.save_setting(prefs::TERMINAL_FONT_KEY, &size.to_string());
                                this.apply_terminal_prefs(cx);
                            },
                        ),
                    ),
                    setting_row(
                        "Cursor",
                        "Its shape in every tab, open ones too. Programs such as vim may still \
                         change it while they run.",
                        choices(
                            "term-cursor",
                            bhippi_terminal::CursorShapePref::ALL
                                .map(|s| (s, s.label().to_string())),
                            current.cursor.shape,
                            cx,
                            |this, shape, cx| {
                                this.save_setting(prefs::TERMINAL_CURSOR_KEY, shape.as_str());
                                this.apply_terminal_prefs(cx);
                            },
                        ),
                    ),
                    setting_row(
                        "Blinking cursor",
                        "The cursor blinks while the terminal has focus.",
                        toggle("term-cursor-blink", current.cursor.blink).on_click(cx.listener(
                            move |this, _, _, cx| {
                                let on = prefs::terminal_prefs(&this.store, &this.settings.shells)
                                    .cursor
                                    .blink;
                                this.save_setting(
                                    prefs::TERMINAL_BLINK_KEY,
                                    if on { "off" } else { "on" },
                                );
                                this.apply_terminal_prefs(cx);
                                cx.notify();
                            },
                        )),
                    ),
                    setting_row(
                        "Scrollback",
                        "Lines kept above the screen in new tabs.",
                        choices(
                            "scrollback",
                            prefs::SCROLLBACK_CHOICES.map(|n| (n, format!("{n}"))),
                            current.scrollback,
                            cx,
                            |this, n, cx| {
                                this.save_setting(prefs::TERMINAL_SCROLLBACK_KEY, &n.to_string());
                                this.apply_terminal_prefs(cx);
                            },
                        ),
                    ),
                ],
            ))
            .into_any_element()
    }

    /// Settings › Mobile: what of Android is installed, and the switches.
    /// Installing happens in the Mobile pane's own setup.
    pub(super) fn render_mobile_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        use bhippi_mobile::toolchain::size_text;
        let mobile = crate::mobile::shared(&self.store);
        mobile.setup_ask();
        let view = mobile.setup_view();
        let real = self.setting(prefs::MOBILE_ENGINE_KEY).as_deref() != Some("test");
        let tools_on = self.setting(prefs::MOBILE_AGENT_TOOLS_KEY).as_deref() != Some("off");
        let missing = view.missing();
        let state = if missing.is_empty() {
            "Everything is installed.".to_string()
        } else {
            let names: Vec<&str> = missing.iter().map(|item| item.label()).collect();
            let size = view.download.map(|b| format!(" ({} to download)", size_text(b)));
            format!("Missing: {}{}.", names.join(", "), size.unwrap_or_default())
        };
        let fast = match &view.fast {
            Some(Ok(said)) => format!("Fast emulation is ready. {said}"),
            Some(Err(why)) => format!(
                "Fast emulation is off: {why} Turn on \"Windows Hypervisor Platform\" in Windows Features; it needs an administrator and a restart."
            ),
            None => "Fast emulation is checked once the emulator is installed.".to_string(),
        };
        page(Section::Mobile, None)
            .children(self.page_notice(Section::Mobile))
            .child(section(
                "Android on this PC",
                [
                    note_row(format!(
                        "{state} To install or update, open the Mobile pane (the phone button in the top bar) and press its setup button."
                    )),
                    note_row(fast),
                    setting_row(
                        "Android folder",
                        "The one folder the Android tools, the phone's storage and Java are kept in. Nothing is installed anywhere else.",
                        controls().child(value_text(view.home.display().to_string())),
                    ),
                ],
            ))
            .child(section(
                "Mobile pane",
                [
                    setting_row(
                        "Real Android in the Mobile pane",
                        "On: Android models run as a real Android phone, started hidden on this PC. Off: a drawn test screen. iPhones and iPads are always a layout preview; they cannot run on Windows.",
                        toggle("mobile-engine", real).on_click(cx.listener(move |this, _, _, cx| {
                            let value = if real { "test" } else { "android" };
                            this.save_setting(prefs::MOBILE_ENGINE_KEY, value);
                            crate::mobile::shared(&this.store).lock().set_real(!real, false);
                            cx.notify();
                        })),
                    ),
                    setting_row(
                        "Phone tools for agents",
                        "Chats can look at the phone, tap and type on it, install and run apps and read logs. The first action in a chat asks you. Chats get the tools once the Mobile pane has been opened; a change here applies to a chat's next session.",
                        toggle("mobile-agent-tools", tools_on).on_click(cx.listener(
                            move |this, _, _, cx| {
                                let value = if tools_on { "off" } else { "on" };
                                this.save_setting(prefs::MOBILE_AGENT_TOOLS_KEY, value);
                                cx.notify();
                            },
                        )),
                    ),
                ],
            ))
            .into_any_element()
    }

    pub(super) fn render_browser_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let homepage = prefs::homepage(&self.store).unwrap_or_else(|| "Blank page".into());
        let key = crate::browser::AGENT_TOOLS_KEY;
        let tools_on = self.setting(key).is_none_or(|v| v != "off");
        let has_browser = self.web.is_some();
        let custom_downloads = prefs::get(&self.store, prefs::BROWSER_DOWNLOADS_DIR_KEY)
            .is_some_and(|v| !v.is_empty());
        page(Section::Browser, None)
            .children(self.page_notice(Section::Browser))
            .when(!has_browser, |page| {
                page.child(super::settings::notice_strip(
                    "The built-in browser is off on this PC (WebView2 could not start), so \
                     these settings have no effect until it starts.",
                ))
            })
            .child(section(
                "Browsing",
                [
                    setting_row(
                        "Homepage",
                        "What a new tab you open shows. Agents' tabs always start blank. Empty \
                         for a blank page.",
                        self.field_control(Field::Homepage, homepage, "homepage-edit", cx),
                    ),
                    setting_row(
                        "Downloads folder",
                        "Every download asks first (Save or Cancel) and is saved here. Agents \
                         can never accept a download.",
                        controls()
                            .child(value_text(
                                prefs::downloads_dir(&self.store).display().to_string(),
                            ))
                            .child(icon_button("downloads-dir", Icon::Folder, "Change…").on_click(
                                cx.listener(|this, _, _, cx| this.pick_downloads_dir(cx)),
                            ))
                            .when(custom_downloads, |row| {
                                row.child(button("downloads-dir-reset", "Reset").on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.save_setting(prefs::BROWSER_DOWNLOADS_DIR_KEY, "");
                                        if let Some(web) = &this.web {
                                            web.host.set_downloads_dir(prefs::downloads_dir(
                                                &this.store,
                                            ));
                                        }
                                        cx.notify();
                                    }),
                                ))
                            }),
                    ),
                ],
            ))
            .child(section(
                "Agents in the browser",
                [
                    setting_row(
                        "Browser tools for agents",
                        "Agents can open, read, click and type in the built-in browser through \
                         Bhippi's MCP server. Applies from the agent's next tool call.",
                        toggle("agent-browser-tools", tools_on).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.save_setting(key, if tools_on { "off" } else { "on" });
                                cx.notify();
                            },
                        )),
                    ),
                    self.render_allowed_sites(cx),
                ],
            ))
            .child(plain_section([setting_row(
                "Cookies and history",
                "Clearing the browser's data is under Privacy & Security.",
                icon_button("browser-open-privacy", Icon::Lock, "Privacy & Security").on_click(
                    cx.listener(|this, _, _, cx| this.select_section(Section::Privacy, cx)),
                ),
            )]))
            .into_any_element()
    }

    /// Settings › Browser › Allowed sites: sites every agent may use without
    /// asking ("Always allow" adds them), each with Remove.
    fn render_allowed_sites(&self, cx: &mut Context<Self>) -> AnyElement {
        let sites = match &self.web {
            Some(web) => web.host.sites().always(),
            None => prefs::allowed_sites(&self.store),
        };
        let mut list = div().flex().flex_col().gap(px(SPACE_XS)).min_w(px(240.));
        if sites.is_empty() {
            list = list.child(note("None yet"));
        }
        for (ix, site) in sites.into_iter().enumerate() {
            let remove_site = site.clone();
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(SPACE_LG))
                    .child(div().child(site))
                    .child(button(format!("allowed-site-remove-{ix}"), "Remove").on_click(
                        cx.listener(move |this, _, _, cx| {
                            let left = match &this.web {
                                Some(web) => web.host.sites().remove(&remove_site),
                                None => {
                                    let mut all = prefs::allowed_sites(&this.store);
                                    all.retain(|s| *s != remove_site);
                                    all
                                }
                            };
                            prefs::save_allowed_sites(&this.store, &left);
                            cx.notify();
                        }),
                    )),
            );
        }
        setting_row(
            "Allowed sites",
            "Agents ask before they open or use a new site (Allow once, Always allow or Deny). \
             Sites you always allowed are listed here. Your own browsing never asks.",
            list,
        )
    }

    fn pick_downloads_dir(&mut self, cx: &mut Context<Self>) {
        let picked = bhippi_ui::outside::prompt_for_paths(
            cx,
            gpui::PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some("Save downloads here".into()),
            },
        );
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            this.update(cx, |this, cx| {
                this.save_setting(prefs::BROWSER_DOWNLOADS_DIR_KEY, &path.to_string_lossy());
                if let Some(web) = &this.web {
                    web.host.set_downloads_dir(path);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn render_git_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let root = self.workspace.read(cx).worktrees_root().display().to_string();
        let custom =
            prefs::get(&self.store, prefs::WORKTREES_ROOT_KEY).is_some_and(|v| !v.is_empty());
        let prefix = bhippi_core::branch_prefix(&self.store);
        let shown_prefix = if prefix.is_empty() { "(none)".to_string() } else { prefix.clone() };
        page(Section::Git, None)
            .child(section(
                "Worktrees and branches",
                [
                    setting_row(
                        "Worktree location",
                        "Where chats that get their own worktree keep it. Applies to new \
                         worktrees; existing ones stay where they are.",
                        controls()
                            .child(value_text(root))
                            .child(icon_button("worktree-root", Icon::Folder, "Change…").on_click(
                                cx.listener(|this, _, _, cx| this.pick_worktrees_root(cx)),
                            ))
                            .when(custom, |row| {
                                row.child(button("worktree-root-reset", "Reset").on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.workspace
                                            .update(cx, |w, _| w.set_worktrees_root(None));
                                        cx.notify();
                                    }),
                                ))
                            }),
                    ),
                    setting_row(
                        "Branch prefix",
                        "Each chat\u{2019}s branch is named for its work once the agent has understood it, \
                         e.g. fix/login-redirect. A prefix goes in front: team/fix/login-redirect.",
                        self.field_control(
                            Field::BranchPrefix,
                            shown_prefix,
                            "branch-prefix-edit",
                            cx,
                        ),
                    ),
                ],
            ))
            .child(self.render_github(cx))
            .into_any_element()
    }

    fn pick_worktrees_root(&mut self, cx: &mut Context<Self>) {
        let picked = bhippi_ui::outside::prompt_for_paths(
            cx,
            gpui::PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some("Keep chat worktrees here".into()),
            },
        );
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            this.update(cx, |this, cx| {
                this.workspace.update(cx, |w, _| w.set_worktrees_root(Some(path)));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn open_mcp_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let make = |placeholder: &'static str, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut input = TextInput::new(cx);
                input.set_placeholder(placeholder, cx);
                input.set_max_lines(1, cx);
                input
            })
        };
        let name = make("name, e.g. files", cx);
        let target = make("npx -y @scope/server …  or  https://…/mcp", cx);
        for input in [&name, &target] {
            cx.subscribe(input, |this, _, event, cx| {
                if let TextInputEvent::Submit(_) = event {
                    this.add_mcp_server(cx);
                }
            })
            .detach();
        }
        name.update(cx, |input, _| input.focus(window));
        self.settings.mcp_form = Some(McpForm { name, target, error: None });
        cx.notify();
    }

    fn add_mcp_server(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &self.settings.mcp_form else { return };
        let name = form.name.read(cx).text().to_string();
        let target = form.target.read(cx).text().to_string();
        let mut servers = prefs::mcp_servers(&self.store);
        match prefs::parse_mcp_server(&name, &target, &servers) {
            Ok(server) => {
                servers.push(server);
                match prefs::save_mcp_servers(&self.store, &servers) {
                    Ok(()) => self.settings.mcp_form = None,
                    Err(err) => {
                        if let Some(form) = &mut self.settings.mcp_form {
                            form.error = Some(format!("Could not save: {err}"));
                        }
                    }
                }
            }
            Err(err) => {
                if let Some(form) = &mut self.settings.mcp_form {
                    form.error = Some(err);
                }
            }
        }
        cx.notify();
    }

    pub(super) fn render_mcp_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let servers = prefs::mcp_servers(&self.store);
        let server_row = |name: String, target: String, tag: &'static str| {
            div()
                .flex()
                .items_center()
                .gap(px(SPACE_LG))
                .px(px(CARD_PAD))
                .py(px(SPACE_LG))
                .child(super::settings::row_icon(Icon::Plug))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
                        .child(
                            div()
                                .text_size(px(TEXT_META))
                                .text_color(glass::muted())
                                .truncate()
                                .child(target),
                        ),
                )
                .child(div().text_size(px(TEXT_META)).text_color(glass::faint()).child(tag))
        };
        let mut rows = vec![
            server_row(
                "bhippi".into(),
                "Bhippi's own tools: chats, handoff, browser (and computer use for the \
                 Orchestrator)"
                    .into(),
                "built in",
            )
            .into_any_element(),
        ];
        for (ix, server) in servers.iter().enumerate() {
            let name = server.name.clone();
            let kind = if server.url.is_empty() { "command" } else { "HTTP" };
            rows.push(
                server_row(server.name.clone(), server.target(), kind)
                    .child(
                        button(SharedString::from(format!("mcp-remove-{ix}")), "Remove").on_click(
                            cx.listener(move |this, _, _, cx| {
                                let mut servers = prefs::mcp_servers(&this.store);
                                servers.retain(|s| s.name != name);
                                if let Err(err) = prefs::save_mcp_servers(&this.store, &servers) {
                                    this.error = Some(format!("Could not save: {err}").into());
                                }
                                cx.notify();
                            }),
                        ),
                    )
                    .into_any_element(),
            );
        }
        let form = match &self.settings.mcp_form {
            Some(form) => div()
                .flex()
                .flex_col()
                .gap(px(SPACE_MD))
                .child(
                    controls()
                        .child(input_box(form.name.clone(), 180.))
                        .child(div().flex_1().child(input_box(form.target.clone(), 420.))),
                )
                .when_some(form.error.clone(), |col, err| {
                    col.child(div().text_size(px(TEXT_META)).text_color(glass::danger()).child(err))
                })
                .child(
                    controls()
                        .child(
                            icon_button("mcp-add-save", Icon::Plus, "Add server")
                                .on_click(cx.listener(|this, _, _, cx| this.add_mcp_server(cx))),
                        )
                        .child(button("mcp-add-cancel", "Cancel").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.settings.mcp_form = None;
                                cx.notify();
                            },
                        ))),
                )
                .into_any_element(),
            None => {
                div()
                    .flex()
                    .child(icon_button("mcp-add", Icon::Plus, "Add server…").on_click(
                        cx.listener(|this, _, window, cx| this.open_mcp_form(window, cx)),
                    ))
                    .into_any_element()
            }
        };
        page(Section::McpServers, None)
            .child(section(
                "Servers",
                std::iter::once(note_row(
                    "Servers here are given to every agent that supports MCP (Claude, Codex and \
                     the ACP agents), next to Bhippi's own. A command is started by the agent; a \
                     URL is reached over HTTP. Applies to chats started or resumed after a \
                     change. Remove one to stop giving it to new sessions.",
                ))
                .chain(rows),
            ))
            .child(plain_section([setting_block(
                "Add a server",
                "A name (letters, digits, - and _), then a command line or an http(s) URL.",
                form,
            )]))
            .into_any_element()
    }

    pub(super) fn render_notification_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut rows = Vec::new();
        for (ix, kind) in NotifyKind::ALL.into_iter().enumerate() {
            let on = crate::notify::enabled(&self.store, kind);
            let id: &'static str = ["notify-done", "notify-approval", "notify-update"][ix];
            rows.push(setting_row(
                kind.label(),
                kind.detail(),
                toggle(id, on).on_click(cx.listener(move |this, _, _, cx| {
                    this.save_setting(kind.key(), if on { "off" } else { "on" });
                    cx.notify();
                })),
            ));
        }
        page(Section::Notifications, None)
            .child(section(
                "When to notify",
                std::iter::once(note_row(
                    "Windows notifications, shown only when you are not already looking at that \
                     chat: Bhippi is in the background, the window is closed, or the chat is not \
                     on screen.",
                ))
                .chain(rows),
            ))
            .child(plain_section([setting_row(
                "Try it",
                "Shows a sample notification now.",
                icon_button("notify-test", Icon::Bell, "Send a test notification").on_click(
                    cx.listener(|_, _, _, _| {
                        crate::notify::show_toast(
                            "Bhippi OS".into(),
                            "Notifications are working.".into(),
                            None,
                        );
                    }),
                ),
            )]))
            .into_any_element()
    }

    /// Settings › Privacy & Security: where Bhippi keeps things, its logs,
    /// and clearing the built-in browser's data.
    pub(super) fn render_privacy_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let asking = self.settings.confirm == Some(Confirm::ClearBrowsingData);
        let has_browser = self.web.is_some();
        let clear_control = if asking {
            controls()
                .child(danger_button("clear-data-yes", "Clear everything").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.settings.confirm = None;
                        // The browser may take seconds: the window does not wait.
                        let host = this.web.as_ref().map(|web| web.host.clone());
                        let work = cx.background_executor().spawn(async move {
                            match host {
                                Some(host) => host.clear_browsing_data(),
                                None => Err("The browser is not running.".into()),
                            }
                        });
                        this.settings.notice =
                            Some((Section::Privacy, "Clearing browsing data\u{2026}".into()));
                        cx.notify();
                        cx.spawn(async move |this, cx| {
                            let text = match work.await {
                                Ok(()) => "Browsing data cleared. Sites will ask you to sign in \
                                           again."
                                    .to_string(),
                                Err(err) => format!("Could not clear browsing data: {err}"),
                            };
                            let _ = this.update(cx, |this, cx| {
                                this.settings.notice = Some((Section::Privacy, text));
                                cx.notify();
                            });
                        })
                        .detach();
                    },
                )))
                .child(button("clear-data-no", "Cancel").on_click(cx.listener(|this, _, _, cx| {
                    this.settings.confirm = None;
                    cx.notify();
                })))
                .into_any_element()
        } else {
            icon_button("clear-data", Icon::Trash, "Clear…")
                .when(!has_browser, |b| b.opacity(0.5))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if has_browser {
                        this.settings.confirm = Some(Confirm::ClearBrowsingData);
                    } else {
                        this.settings.notice =
                            Some((Section::Privacy, "The browser is not running.".into()));
                    }
                    cx.notify();
                }))
                .into_any_element()
        };
        let data = crate::diagnostics::data_dir();
        let data_text = data
            .as_ref()
            .map_or_else(|| "Not known in this run".to_string(), |d| d.display().to_string());
        page(Section::Privacy, None)
            .children(self.page_notice(Section::Privacy))
            .child(section(
                "On this PC",
                [
                    setting_row(
                        "Data folder",
                        "Projects, chats, settings and the browser profile are stored here. Agent \
                         sign-ins stay with each agent's own CLI; keys and tokens are in Windows \
                         Credential Manager (Secrets).",
                        controls().child(value_text(data_text)).when_some(data, |row, dir| {
                            row.child(
                                icon_button("privacy-data", Icon::Folder, "Open")
                                    .on_click(move |_, _, _| crate::diagnostics::reveal(&dir)),
                            )
                        }),
                    ),
                    setting_row(
                        "Logs",
                        "Bhippi's log file. Tokens and keys are never written to it.",
                        icon_button("privacy-logs", Icon::Folder, "Open logs folder").on_click(
                            cx.listener(|this, _, _, cx| this.open_logs(Section::Privacy, cx)),
                        ),
                    ),
                    setting_row(
                        "Network",
                        "Bhippi contacts GitHub for its own updates and the services you turn on \
                         (Deepgram, GitHub sign-in). At start and every 6 hours it asks the npm \
                         registry (registry.npmjs.org) for the latest version of each installed \
                         agent CLI published there; only the package name is sent. Agents talk to their \
                         own providers. Nothing else is sent, and there is no usage tracking.",
                        div(),
                    ),
                ],
            ))
            .child(section(
                "Built-in browser",
                [setting_row(
                    "Clear browsing data",
                    "Deletes cookies, cache, history and site data of Bhippi's browser, which \
                     signs you out of sites. Your own Chrome or Edge is not touched.",
                    clear_control,
                )],
            ))
            .into_any_element()
    }

    fn open_logs(&mut self, section: Section, cx: &mut Context<Self>) {
        match crate::diagnostics::logs_dir() {
            Some(dir) => crate::diagnostics::reveal(&dir),
            None => {
                self.settings.notice = Some((section, "The logs folder is not available.".into()))
            }
        }
        cx.notify();
    }

    /// Settings › Feedback: diagnostics to paste into a report, all local.
    pub(super) fn render_feedback(&self, cx: &mut Context<Self>) -> AnyElement {
        page(Section::Feedback, None)
            .children(self.page_notice(Section::Feedback))
            .child(section(
                "Report a problem",
                [
                    note_row(
                        "Bhippi sends nothing by itself. Copy what it knows about this PC and \
                         paste it into your message, or save it as a zip to attach. Tokens, keys \
                         and passwords are removed; chats and the browser profile are not \
                         included.",
                    ),
                    setting_row(
                        "Copy diagnostics",
                        "The version, agents, settings and counts of projects and chats, as text \
                         on the clipboard.",
                        icon_button("feedback-copy", Icon::File, "Copy")
                            .on_click(cx.listener(|this, _, _, cx| this.copy_diagnostics(cx))),
                    ),
                    setting_row(
                        "Save diagnostics",
                        "The same, plus the logs, in a zip in your Downloads folder.",
                        icon_button("export-diagnostics", Icon::Upload, "Save zip…")
                            .on_click(cx.listener(|this, _, _, cx| this.export_diagnostics(cx))),
                    ),
                    setting_row(
                        "Logs folder",
                        "Bhippi's log file, for when something goes wrong.",
                        icon_button("open-logs", Icon::Folder, "Open logs folder").on_click(
                            cx.listener(|this, _, _, cx| this.open_logs(Section::Feedback, cx)),
                        ),
                    ),
                ],
            ))
            .into_any_element()
    }

    /// Diagnostics as text on the clipboard (redacted, nothing sent).
    fn copy_diagnostics(&mut self, cx: &mut Context<Self>) {
        let report = self.diagnostics_report(cx);
        let settings: String = report
            .settings
            .iter()
            .map(|(k, v)| format!("{k} = {}\n", crate::diagnostics::redact_setting(k, v)))
            .collect();
        let text = crate::diagnostics::redact(&format!(
            "{}\n[agents]\n{}\n[stats]\n{}\n[settings]\n{settings}",
            report.about, report.agents, report.stats
        ));
        bhippi_ui::outside::copy(cx, gpui::ClipboardItem::new_string(text));
        self.settings.notice =
            Some((Section::Feedback, "Diagnostics copied. Paste them into your message.".into()));
        cx.notify();
    }

    pub(super) fn render_about(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let mut licenses = div().flex().flex_col();
        for (ix, (name, license)) in LICENSES.iter().enumerate() {
            licenses = licenses.child(
                div()
                    .flex()
                    .justify_between()
                    .gap(px(SPACE_LG))
                    .py(px(SPACE_XS + 2.))
                    .when(ix > 0, |r| r.border_t_1().border_color(glass::edge()))
                    .text_size(px(TEXT_UI))
                    .child(*name)
                    .child(div().text_color(glass::muted()).child(*license)),
            );
        }
        let version = div()
            .flex()
            .items_center()
            .gap(px(SPACE_LG))
            .child(gpui::img(super::art::app_icon_large()).flex_none().size(px(40.)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("Bhippi OS"))
                    .child(note(concat!("Version ", env!("CARGO_PKG_VERSION")))),
            );
        let updates = self.render_update_rows(cx);
        page(Section::About, None)
            .children(self.page_notice(Section::About))
            .child(section(
                "Bhippi OS",
                [setting_row(
                    "Version",
                    "Your chats and settings are stored on this PC. Agent sign-ins stay with \
                     each agent's own CLI.",
                    version,
                )],
            ))
            .child(updates)
            .child(section(
                "Getting started",
                [setting_row(
                    "Intro tour",
                    "Six short steps round the app: projects, chats, tools, Mission Control \
                     and Settings.",
                    bhippi_ui::kit::outline_button(
                        "about-tour",
                        Some(bhippi_ui::icons::Icon::Compass),
                        "Take the tour",
                        &glass::theme(),
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.open_tour(None, window, cx))),
                )],
            ))
            .child(section(
                "Licenses",
                [setting_block("Licenses", "Open-source parts Bhippi is built from.", licenses)],
            ))
            .into_any_element()
    }

    /// Writes the diagnostics zip to Downloads (else the data folder) and
    /// shows it in Explorer.
    fn export_diagnostics(&mut self, cx: &mut Context<Self>) {
        let report = self.diagnostics_report(cx);
        let dir = std::env::var_os("USERPROFILE")
            .map(|home| std::path::PathBuf::from(home).join("Downloads"))
            .filter(|d| d.is_dir())
            .or_else(|| crate::diagnostics::logs_dir().and_then(|l| l.parent().map(Into::into)))
            .unwrap_or_else(std::env::temp_dir);
        // The logs may be long and the disk slow: the window does not wait.
        let work = cx.background_executor().spawn(async move {
            match crate::diagnostics::export(&report, &dir) {
                Ok(path) => {
                    crate::diagnostics::reveal(&path);
                    format!("Saved {}", path.display())
                }
                Err(err) => format!("Could not export diagnostics: {err}"),
            }
        });
        self.settings.notice = Some((Section::Feedback, "Saving diagnostics\u{2026}".into()));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let text = work.await;
            let _ = this.update(cx, |this, cx| {
                this.settings.notice = Some((Section::Feedback, text));
                cx.notify();
            });
        })
        .detach();
    }

    fn diagnostics_report(&self, cx: &gpui::App) -> crate::diagnostics::Report {
        let workspace = self.workspace.read(cx);
        let about = format!(
            "Bhippi OS {}\nOS: {} {}\nExe: {}\nWebView2 browser: {}\nMCP server: {}\n",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default(),
            if self.web.is_some() { "running" } else { "off" },
            if self.mcp.is_some() { "running" } else { "off" },
        );
        let settings = self
            .store
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .list_settings()
            .unwrap_or_default();
        let agents: String = workspace
            .agents()
            .iter()
            .map(|a| match &a.install {
                Some(i) => format!(
                    "{}: {} (signed in: {})\n",
                    a.id,
                    i.version.clone().unwrap_or_else(|| "installed".into()),
                    i.logged_in.map_or("unknown".to_string(), |l| l.to_string())
                ),
                None => format!("{}: not installed\n", a.id),
            })
            .collect();
        let mut counts = std::collections::BTreeMap::<&str, usize>::new();
        for chat in workspace.chats() {
            *counts.entry(chat.status.as_str()).or_default() += 1;
        }
        let stats = format!(
            "projects: {}\nchats: {}\nby status: {counts:?}\nrunning at once: {}\n",
            workspace.projects().len(),
            workspace.chats().len(),
            workspace.max_running(),
        );
        crate::diagnostics::Report { about, settings, agents, stats }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn the_sign_in_start_goes_to_the_notification_area() {
        let exe = Path::new(r"C:\Users\me\AppData\Local\Programs\BhippiOS\bhippi.exe");
        assert_eq!(
            run_command(exe),
            r#""C:\Users\me\AppData\Local\Programs\BhippiOS\bhippi.exe" --background"#
        );
        // An older value for this exe is brought up to date…
        let old = r#""C:\Users\me\AppData\Local\Programs\BhippiOS\bhippi.exe""#;
        assert_eq!(upgraded_run_value(old, exe), Some(run_command(exe)));
        assert_eq!(upgraded_run_value(&old.to_lowercase(), exe), Some(run_command(exe)));
        // …a current one, or another copy's, is left alone.
        assert_eq!(upgraded_run_value(&run_command(exe), exe), None);
        assert_eq!(upgraded_run_value(r#""D:\dev\bhippi.exe""#, exe), None);
    }
}
