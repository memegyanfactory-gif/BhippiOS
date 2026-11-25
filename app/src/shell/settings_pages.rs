//! Settings pages: Chats, Permissions, Terminal, Browser, Git, MCP servers,
//! Notifications, Keyboard and About, plus the settings search box.

use bhippi_terminal::ShellKind;
use bhippi_ui::{TextInput, TextInputEvent};
use gpui::{AnyElement, Context, Entity, FontWeight, SharedString, Window, div, prelude::*, px};

use super::settings::{
    Confirm, Field, McpForm, Section, button, choices, heading, note, setting_block, setting_row,
    toggle,
};
use super::{Shell, glass};
use crate::notify::NotifyKind;
use crate::prefs::{self, WorkspaceModePref};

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

/// Adds or removes the sign-in start for this exe.
pub fn set_launch_at_signin(on: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        let key = windows_registry::CURRENT_USER.create(RUN_KEY).map_err(|e| e.message())?;
        if on {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            key.set_string(RUN_VALUE, format!("\"{}\"", exe.display())).map_err(|e| e.message())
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

fn input_box(input: Entity<TextInput>, width: f32) -> impl IntoElement {
    div()
        .w(px(width))
        .px_2()
        .py_1()
        .rounded(px(6.))
        .bg(glass::control())
        .border_1()
        .border_color(glass::edge())
        .child(input)
}

impl Shell {
    /// The search box above the section list, made on first use.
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

    /// The smoke run's Settings › Permissions with its question open.
    pub fn demo_settings_confirm(&mut self) {
        self.settings.confirm = Some(Confirm::AllowBypass);
    }

    /// Opens a text field of a settings page for editing.
    fn edit_field(&mut self, field: Field, window: &mut Window, cx: &mut Context<Self>) {
        let (current, placeholder) = match field {
            Field::Homepage => (prefs::homepage(&self.store).unwrap_or_default(), "https://…"),
            Field::BranchPrefix => (bhippi_core::branch_prefix(&self.store), "bhippi/"),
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
            _ => div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().max_w(px(280.)).text_color(glass::muted()).child(shown))
                .child(button(id, "Change").on_click(
                    cx.listener(move |this, _, window, cx| this.edit_field(field, window, cx)),
                ))
                .into_any_element(),
        }
    }

    /// A line under a page's heading with the result of the last action.
    fn page_notice(&self, section: Section) -> Option<impl IntoElement> {
        let (at, text) = self.settings.notice.as_ref()?;
        (*at == section).then(|| {
            div()
                .px_3()
                .py_2()
                .rounded(px(8.))
                .bg(glass::tint(glass::accent(), 0.15))
                .text_size(px(13.))
                .child(text.clone())
        })
    }

    pub(super) fn render_chats_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let mode = prefs::workspace_mode(&self.store);
        let limit = self.workspace.read(cx).max_running();
        let days = prefs::auto_archive_days(&self.store);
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
        super::settings::page()
            .child(heading("Chats"))
            .children(self.page_notice(Section::Chats))
            .child(setting_row(
                "Default workspace",
                mode_detail,
                choices(
                    "ws-mode",
                    WorkspaceModePref::ALL.map(|m| (m, m.label().to_string())),
                    mode,
                    cx,
                    |this, m, _| this.save_setting(prefs::WORKSPACE_MODE_KEY, m.as_str()),
                ),
            ))
            .child(setting_row(
                "Chats running at once",
                "Messages beyond this wait as Queued and start in order.",
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(button("limit-down", "−").on_click(cx.listener(
                        move |this, _, _, cx| {
                            let n = limit.saturating_sub(1).max(1);
                            this.workspace.update(cx, |w, _| w.set_max_running(n));
                            cx.notify();
                        },
                    )))
                    .child(
                        div()
                            .w(px(28.))
                            .flex()
                            .justify_center()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(limit.to_string()),
                    )
                    .child(button("limit-up", "+").on_click(cx.listener(move |this, _, _, cx| {
                        let n = (limit + 1).min(16);
                        this.workspace.update(cx, |w, _| w.set_max_running(n));
                        cx.notify();
                    }))),
            ))
            .child(setting_row(
                "Auto-archive",
                "Archive chats untouched for this long (pinned, running and waiting chats are \
                 kept). Checked at start and every few hours; archived chats keep their history.",
                div()
                    .flex()
                    .items_center()
                    .gap_2()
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
                                let n =
                                    this.workspace.update(cx, |w, cx| w.auto_archive(window, cx));
                                let text = match n {
                                    0 => "No chats were old enough to archive.".to_string(),
                                    1 => "Archived 1 chat.".to_string(),
                                    n => format!("Archived {n} chats."),
                                };
                                this.settings.notice = Some((Section::Chats, text));
                                cx.notify();
                            },
                        )))
                    }),
            ))
            .child(self.render_subchat_settings(cx))
            .into_any_element()
    }

    /// Settings › Chats: sub-chats (on/off, how many, how deep) and the
    /// sidebar's project rail.
    fn render_subchat_settings(&self, cx: &mut Context<Self>) -> impl IntoElement {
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
        let (rail, focus) = {
            let workspace = self.workspace.read(cx);
            (workspace.rail_on(), workspace.rail_focus_on())
        };
        let enabled = settings.enabled;
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(heading("Sub-chats"))
            .child(setting_row(
                "Let chats start sub-chats",
                "Agents may split their work into sub-chats in the same project (subchat_spawn);                  they show under their chat in the sidebar and report back. Off: only you can                  start one (a chat's ⋯ menu or /subchat).",
                toggle("subchats-enabled", enabled).on_click(cx.listener(move |this, _, _, cx| {
                    save(|s, v| s.enabled = v == 1, usize::from(!enabled))(this, cx);
                })),
            ))
            .child(setting_row(
                "Sub-chats per chat",
                "How many sub-chats one chat may have open at once.",
                choices(
                    "subchats-max",
                    [1usize, 2, 3, 4, 6, 8].map(|n| (n, n.to_string())),
                    settings.max_children,
                    cx,
                    move |this, n, cx| save(|s, v| s.max_children = v, n)(this, cx),
                ),
            ))
            .child(setting_row(
                "Nesting depth",
                "1: only top-level chats start sub-chats. 2: a sub-chat may start its own.",
                choices(
                    "subchats-depth",
                    [1usize, 2, 3].map(|n| (n, n.to_string())),
                    settings.max_depth,
                    cx,
                    move |this, n, cx| save(|s, v| s.max_depth = v, n)(this, cx),
                ),
            ))
            .child(heading("Sidebar"))
            .child(setting_row(
                "Project rail",
                "A thin strip of project avatars at the sidebar's left edge; click one to jump to                  that project and its chats.",
                toggle("project-rail", rail).on_click(cx.listener(move |this, _, _, cx| {
                    this.workspace.update(cx, |w, cx| w.set_rail(!rail, cx));
                    cx.notify();
                })),
            ))
            .child(setting_row(
                "Focus one project",
                "A rail click folds the other projects away.",
                toggle("project-rail-focus", focus).on_click(cx.listener(move |this, _, _, cx| {
                    this.workspace.update(cx, |w, cx| w.set_rail_focus(!focus, cx));
                    cx.notify();
                })),
            ))
    }

    pub(super) fn render_permissions_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let allowed = prefs::bypass_allowed(&self.store);
        let asking = self.settings.confirm == Some(Confirm::AllowBypass);
        let confirm = asking.then(|| {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .px_4()
                .py_3()
                .rounded(px(8.))
                .bg(glass::tint(glass::danger(), 0.15))
                .border_1()
                .border_color(glass::tint(glass::danger(), 0.4))
                .child(div().font_weight(FontWeight::SEMIBOLD).child("Turn on Bypass permissions?"))
                .child(note(
                    "Agents in Bypass mode run commands and change or delete files without \
                     asking, including outside the project. Use it only in folders that are \
                     backed up or that you can afford to lose.",
                ))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(button("bypass-yes", "Turn on").bg(glass::danger()).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.save_setting(prefs::BYPASS_ALLOWED_KEY, "on");
                                this.settings.confirm = None;
                                cx.notify();
                            }),
                        ))
                        .child(button("bypass-no", "Cancel").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.settings.confirm = None;
                                cx.notify();
                            },
                        ))),
                )
        });
        super::settings::page()
            .child(heading("Permissions"))
            .child(self.render_default_mode(cx))
            .child(setting_row(
                "Allow Bypass permissions",
                "Off: the Bypass mode asks for confirmation before any chat can use it. On: \
                 chats can switch to it from the mode menu.",
                toggle("allow-bypass", allowed).on_click(cx.listener(move |this, _, _, cx| {
                    if allowed {
                        this.save_setting(prefs::BYPASS_ALLOWED_KEY, "off");
                        // New chats no longer start in Bypass.
                        let workspace = this.workspace.clone();
                        workspace.update(cx, |w, _| {
                            if w.default_mode() == bhippi_protocol::PermissionMode::FullAuto {
                                w.set_default_mode(bhippi_protocol::PermissionMode::Auto);
                            }
                        });
                    } else {
                        this.settings.confirm = Some(Confirm::AllowBypass);
                    }
                    cx.notify();
                })),
            ))
            .children(confirm)
            .child(note(
                "Per-project allow rules are not available yet: each agent's own \"always \
                 allow\" answers still apply inside its chats.",
            ))
            .into_any_element()
    }

    /// Re-reads Settings › Terminal and hands it to the terminal tabs.
    pub(super) fn apply_terminal_prefs(&mut self, cx: &mut Context<Self>) {
        let prefs = prefs::terminal_prefs(&self.store, &self.settings.shells);
        self.workspace.update(cx, |w, cx| w.set_terminal_prefs(prefs, cx));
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
        super::settings::page()
            .child(heading("Terminal"))
            .child(setting_row(
                "Shell",
                "What the Terminal pane's + starts. Open tabs keep their shell.",
                shell_control,
            ))
            .when(!missing.is_empty() && super::settings::row_visible("Shell", ""), |page| {
                page.child(note(&format!("Not found on this PC: {}.", missing.join(", "))))
            })
            .child(setting_row(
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
            ))
            .child(setting_row(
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
            ))
            .into_any_element()
    }

    pub(super) fn render_browser_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let homepage = prefs::homepage(&self.store).unwrap_or_else(|| "Blank page".into());
        let key = crate::browser::AGENT_TOOLS_KEY;
        let tools_on = self.setting(key).is_none_or(|v| v != "off");
        let asking = self.settings.confirm == Some(Confirm::ClearBrowsingData);
        let has_browser = self.web.is_some();
        let clear_control = if asking {
            div()
                .flex()
                .gap_2()
                .child(button("clear-data-yes", "Clear everything").bg(glass::danger()).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.settings.confirm = None;
                        let result = match &this.web {
                            Some(web) => web.host.clear_browsing_data(),
                            None => Err("The browser is not running.".into()),
                        };
                        let text = match result {
                            Ok(()) => "Browsing data cleared. Sites will ask you to sign in again."
                                .to_string(),
                            Err(err) => format!("Could not clear browsing data: {err}"),
                        };
                        this.settings.notice = Some((Section::Browser, text));
                        cx.notify();
                    }),
                ))
                .child(button("clear-data-no", "Cancel").on_click(cx.listener(|this, _, _, cx| {
                    this.settings.confirm = None;
                    cx.notify();
                })))
                .into_any_element()
        } else {
            button("clear-data", "Clear…")
                .when(!has_browser, |b| b.opacity(0.5))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if has_browser {
                        this.settings.confirm = Some(Confirm::ClearBrowsingData);
                    }
                    cx.notify();
                }))
                .into_any_element()
        };
        super::settings::page()
            .child(heading("Browser"))
            .children(self.page_notice(Section::Browser))
            .when(!has_browser, |page| {
                page.child(note(
                    "The built-in browser is off on this PC (WebView2 could not start), so \
                     these settings have no effect until it starts.",
                ))
            })
            .child(setting_row(
                "Homepage",
                "What a new tab you open shows. Agents' tabs always start blank. Empty for a blank page.",
                self.field_control(Field::Homepage, homepage, "homepage-edit", cx),
            ))
            .child(setting_row(
                "Browser tools for agents",
                "Agents can open, read, click and type in the built-in browser through \
                 Bhippi's MCP server. Applies from the agent's next tool call.",
                toggle("agent-browser-tools", tools_on).on_click(cx.listener(move |this, _, _, cx| {
                    this.save_setting(key, if tools_on { "off" } else { "on" });
                    cx.notify();
                })),
            ))
            .child(setting_row(
                "Clear browsing data",
                "Deletes cookies, cache, history and site data of Bhippi's browser, which signs \
                 you out of sites. Your own Chrome or Edge is not touched.",
                clear_control,
            ))
            .child(setting_row(
                "Downloads folder",
                "Every download asks first (Save or Cancel) and is saved here. Agents can never \
                 accept a download.",
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .max_w(px(300.))
                            .text_color(glass::muted())
                            .child(prefs::downloads_dir(&self.store).display().to_string()),
                    )
                    .child(
                        button("downloads-dir", "Change…")
                            .on_click(cx.listener(|this, _, _, cx| this.pick_downloads_dir(cx))),
                    )
                    .when(
                        prefs::get(&self.store, prefs::BROWSER_DOWNLOADS_DIR_KEY)
                            .is_some_and(|v| !v.is_empty()),
                        |row| {
                            row.child(button("downloads-dir-reset", "Reset").on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.save_setting(prefs::BROWSER_DOWNLOADS_DIR_KEY, "");
                                    if let Some(web) = &this.web {
                                        web.host.set_downloads_dir(prefs::downloads_dir(&this.store));
                                    }
                                    cx.notify();
                                }),
                            ))
                        },
                    ),
            ))
            .child(self.render_allowed_sites(cx))
            .into_any_element()
    }

    /// Settings › Browser › Allowed sites: sites every agent may use without
    /// asking ("Always allow" adds them), each with Remove.
    fn render_allowed_sites(&self, cx: &mut Context<Self>) -> AnyElement {
        let sites = match &self.web {
            Some(web) => web.host.sites().always(),
            None => prefs::allowed_sites(&self.store),
        };
        let mut list = div().flex().flex_col().gap_1().min_w(px(240.));
        if sites.is_empty() {
            list = list.child(div().text_color(glass::muted()).child("None yet"));
        }
        for (ix, site) in sites.into_iter().enumerate() {
            let remove_site = site.clone();
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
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
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Save downloads here".into()),
        });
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
        super::settings::page()
            .child(heading("Git"))
            .child(setting_row(
                "Worktree location",
                "Where chats that get their own worktree keep it. Applies to new worktrees; \
                 existing ones stay where they are.",
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().max_w(px(300.)).text_color(glass::muted()).child(root))
                    .child(
                        button("worktree-root", "Change…")
                            .on_click(cx.listener(|this, _, _, cx| this.pick_worktrees_root(cx))),
                    )
                    .when(custom, |row| {
                        row.child(button("worktree-root-reset", "Reset").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.workspace.update(cx, |w, _| w.set_worktrees_root(None));
                                cx.notify();
                            },
                        )))
                    }),
            ))
            .child(setting_row(
                "Branch prefix",
                "Branches made for chats are named <prefix><planet>, e.g. bhippi/mars.",
                self.field_control(Field::BranchPrefix, shown_prefix, "branch-prefix-edit", cx),
            ))
            .child(note(
                "GitHub sign-in (to open pull requests from Bhippi) is not available yet; git \
                 uses your own credentials for push and pull.",
            ))
            .into_any_element()
    }

    fn pick_worktrees_root(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Keep chat worktrees here".into()),
        });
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
        let row = |name: String, target: String, tag: &'static str| {
            div()
                .flex()
                .items_center()
                .gap_3()
                .px_3()
                .py_2()
                .rounded(px(8.))
                .bg(glass::row())
                .border_1()
                .border_color(glass::edge())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(div().font_weight(FontWeight::MEDIUM).child(name))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(glass::muted())
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(target),
                        ),
                )
                .child(div().text_size(px(12.)).text_color(glass::faint()).child(tag))
        };
        let mut list = div().flex().flex_col().gap_1().child(row(
            "bhippi".into(),
            "Bhippi's own tools: chats, handoff, browser (and computer use for the Orchestrator)"
                .into(),
            "built in",
        ));
        for (ix, server) in servers.iter().enumerate() {
            let name = server.name.clone();
            let kind = if server.url.is_empty() { "command" } else { "HTTP" };
            list = list.child(row(server.name.clone(), server.target(), kind).child(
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
            ));
        }
        let form = match &self.settings.mcp_form {
            Some(form) => div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(input_box(form.name.clone(), 160.))
                        .child(div().flex_1().child(input_box(form.target.clone(), 380.))),
                )
                .when_some(form.error.clone(), |col, err| {
                    col.child(div().text_size(px(12.)).text_color(glass::danger()).child(err))
                })
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            button("mcp-add-save", "Add server")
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
                    .child(button("mcp-add", "Add server…").on_click(
                        cx.listener(|this, _, window, cx| this.open_mcp_form(window, cx)),
                    ))
                    .into_any_element()
            }
        };
        super::settings::page()
            .child(heading("MCP servers"))
            .child(note(
                "Servers here are given to every agent that supports MCP (Claude, Codex and \
                 the ACP agents), next to Bhippi's own. A command is started by the agent; a \
                 URL is reached over HTTP. Applies to chats started or resumed after a change.",
            ))
            .child(setting_block("Servers", "Remove one to stop giving it to new sessions.", list))
            .child(setting_block(
                "Add a server",
                "A name (letters, digits, - and _), then a command line or an http(s) URL.",
                form,
            ))
            .into_any_element()
    }

    pub(super) fn render_notification_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut page = super::settings::page().child(heading("Notifications")).child(note(
            "Windows notifications, shown only when you are not already looking at that \
                 chat: Bhippi is in the background, the projects window is closed, or the chat \
                 is not on screen.",
        ));
        for (ix, kind) in NotifyKind::ALL.into_iter().enumerate() {
            let on = crate::notify::enabled(&self.store, kind);
            let id: &'static str = ["notify-done", "notify-approval", "notify-update"][ix];
            page = page.child(setting_row(
                kind.label(),
                kind.detail(),
                toggle(id, on).on_click(cx.listener(move |this, _, _, cx| {
                    this.save_setting(kind.key(), if on { "off" } else { "on" });
                    cx.notify();
                })),
            ));
        }
        page.child(setting_row(
            "Try it",
            "Shows a sample notification now.",
            button("notify-test", "Send a test notification").on_click(cx.listener(
                |_, _, _, _| {
                    crate::notify::show_toast(
                        "Bhippi OS".into(),
                        "Notifications are working.".into(),
                    );
                },
            )),
        ))
        .into_any_element()
    }

    pub(super) fn render_keyboard_settings(&self) -> AnyElement {
        use crate::shortcuts::{SHORTCUTS, Scope};
        let mut page = super::settings::page().child(heading("Keyboard")).child(note(
            "Shortcuts cannot be changed yet. Ctrl+K opens the command palette from anywhere.",
        ));
        for scope in [
            Scope::Everywhere,
            Scope::ProjectWindow,
            Scope::Chat,
            Scope::Terminal,
            Scope::Orchestrator,
        ] {
            let mut list = div().flex().flex_col();
            let mut any = false;
            for (keys, what, _) in SHORTCUTS.iter().filter(|(_, _, s)| *s == scope) {
                if !super::settings::row_visible(keys, what) {
                    continue;
                }
                any = true;
                list = list.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_4()
                        .py_1p5()
                        .border_b_1()
                        .border_color(glass::edge())
                        .child(div().text_size(px(13.)).child(*what))
                        .child(
                            div()
                                .flex_none()
                                .px_2()
                                .py_0p5()
                                .rounded(px(6.))
                                .bg(glass::control())
                                .border_1()
                                .border_color(glass::edge())
                                .text_size(px(12.))
                                .child(*keys),
                        ),
                );
            }
            if any {
                page = page.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .px_4()
                        .py_3()
                        .rounded(px(8.))
                        .bg(glass::edge())
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(glass::muted())
                                .child(scope.label()),
                        )
                        .child(list),
                );
            }
        }
        page.into_any_element()
    }

    pub(super) fn render_about(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut licenses = div().flex().flex_col();
        for (name, license) in LICENSES {
            licenses = licenses.child(
                div()
                    .flex()
                    .justify_between()
                    .gap_4()
                    .py_1()
                    .border_b_1()
                    .border_color(glass::edge())
                    .text_size(px(13.))
                    .child(*name)
                    .child(div().text_color(glass::muted()).child(*license)),
            );
        }
        super::settings::page()
            .child(heading("About"))
            .children(self.page_notice(Section::About))
            .child(div().child(concat!("Bhippi OS ", env!("CARGO_PKG_VERSION"))))
            .child(note(
                "Your chats and settings are stored on this PC. Agent sign-ins stay with each \
                 agent's own CLI.",
            ))
            .child(setting_row(
                "Logs",
                "Bhippi's log file, for when something goes wrong.",
                button("open-logs", "Open logs folder").on_click(cx.listener(|this, _, _, cx| {
                    match crate::diagnostics::logs_dir() {
                        Some(dir) => crate::diagnostics::reveal(&dir),
                        None => {
                            this.settings.notice =
                                Some((Section::About, "The logs folder is not available.".into()))
                        }
                    }
                    cx.notify();
                })),
            ))
            .child(setting_row(
                "Export diagnostics",
                "A zip with the version, settings, agents and logs, for a bug report. Tokens, \
                 keys and passwords are removed; chats and the browser profile are not included.",
                button("export-diagnostics", "Export…")
                    .on_click(cx.listener(|this, _, _, cx| this.export_diagnostics(cx))),
            ))
            .child(setting_block("Licenses", "Open-source parts Bhippi is built from.", licenses))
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
        let text = match crate::diagnostics::export(&report, &dir) {
            Ok(path) => {
                crate::diagnostics::reveal(&path);
                format!("Saved {}", path.display())
            }
            Err(err) => format!("Could not export diagnostics: {err}"),
        };
        self.settings.notice = Some((Section::About, text));
        cx.notify();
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
