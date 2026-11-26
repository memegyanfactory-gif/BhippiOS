//! Settings: a sheet over the workspace with a section list on the left.

use bhippi_ui::TextInput;
use bhippi_ui::logos::provider_logo;
use gpui::{
    AnyElement, Context, Entity, FontWeight, ScrollHandle, SharedString, Window, div, img,
    prelude::*, px, rgba,
};

use super::{Shell, glass};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    General,
    Agents,
    Accounts,
    ModelsKeys,
    Chats,
    Permissions,
    Terminal,
    Browser,
    Git,
    McpServers,
    Notifications,
    Keyboard,
    Orchestrator,
    Voice,
    ComputerUse,
    Pet,
    Updates,
    About,
}

impl Section {
    pub const ALL: [Self; 18] = [
        Self::General,
        Self::Agents,
        Self::Accounts,
        Self::ModelsKeys,
        Self::Chats,
        Self::Permissions,
        Self::Terminal,
        Self::Browser,
        Self::Git,
        Self::McpServers,
        Self::Notifications,
        Self::Keyboard,
        Self::Orchestrator,
        Self::Voice,
        Self::ComputerUse,
        Self::Pet,
        Self::Updates,
        Self::About,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Agents => "Agents",
            Self::Accounts => "Accounts",
            Self::ModelsKeys => "Models & Keys",
            Self::Chats => "Chats",
            Self::Permissions => "Permissions",
            Self::Terminal => "Terminal",
            Self::Browser => "Browser",
            Self::Git => "Git",
            Self::McpServers => "MCP servers",
            Self::Notifications => "Notifications",
            Self::Keyboard => "Keyboard",
            Self::Orchestrator => "Orchestrator",
            Self::Voice => "Voice",
            Self::ComputerUse => "Computer use",
            Self::Pet => "Pet",
            Self::Updates => "Updates",
            Self::About => "About",
        }
    }

    /// Words for the settings search: the rows on the page and what people
    /// may call them.
    pub const fn keywords(self) -> &'static str {
        match self {
            Self::General => {
                "theme appearance light dark system text size font send key enter ctrl \
                 launch at sign-in startup projects folder"
            }
            Self::Agents => "claude codex gemini install update sign in version cli models",
            Self::Accounts => "accounts sign-in api key priority auto-switch limits fallback",
            Self::ModelsKeys => {
                "models keys default model effort reasoning new chats api keys claude codex"
            }
            Self::Chats => {
                "workspace worktree shared folder concurrency chats running at once limit \
                 queue auto-archive archive sub-chats subchats nesting depth sidebar project \n                 rail avatars focus"
            }
            Self::Permissions => {
                "default mode auto manual accept edits plan bypass full-auto allow rules \
                 always allowed tools commands project"
            }
            Self::Terminal => {
                "shell pwsh powershell cmd git bash font text size scrollback cursor block bar \
                 underline blink"
            }
            Self::Browser => {
                "homepage clear browsing data cookies cache browser tools agents downloads folder allowed sites permission"
            }
            Self::Git => {
                "worktree location folder branch prefix github sign-in sign in device flow \
                 token personal access token oauth client id pull request"
            }
            Self::McpServers => "mcp servers add remove command url tools",
            Self::Notifications => "notifications toast chat finished approval update ready",
            Self::Keyboard => "keyboard shortcuts keys hotkeys bindings rebind change reset",
            Self::Orchestrator => "orchestrator agent model chats per run double-tap ctrl",
            Self::Voice => "voice mic speech dictation wake word deepgram speak replies",
            Self::ComputerUse => "computer use allow list apps control screenshot",
            Self::Pet => {
                "pet pets companion animal character dog cat dragon pixel roam screen size \n                 personality import sprite"
            }
            Self::Updates => {
                "updates version channel beta token check release notes install on quit"
            }
            Self::About => "about version licenses logs diagnostics export",
        }
    }
}

/// True when every word of `query` appears in `text` (case-insensitive).
pub fn text_matches(query: &str, text: &str) -> bool {
    let text = text.to_lowercase();
    query.split_whitespace().all(|word| text.contains(&word.to_lowercase()))
}

/// The sections a settings search shows: those whose name, keywords or row
/// text match. An empty query shows them all.
pub fn matching_sections(query: &str) -> Vec<Section> {
    if query.trim().is_empty() {
        return Section::ALL.to_vec();
    }
    Section::ALL
        .into_iter()
        .filter(|s| text_matches(query, &format!("{} {}", s.label(), s.keywords())))
        .collect()
}

thread_local! {
    /// The search while a page draws: rows that do not match are left out.
    static ROW_QUERY: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Whether a row with this title and detail shows under the current search.
pub(super) fn row_visible(title: &str, detail: &str) -> bool {
    ROW_QUERY.with(|q| {
        q.borrow().as_deref().is_none_or(|query| text_matches(query, &format!("{title} {detail}")))
    })
}

/// Which text field of a settings page is being edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Homepage,
    BranchPrefix,
}

/// Settings › MCP servers' "Add server" form.
pub struct McpForm {
    pub name: Entity<TextInput>,
    pub target: Entity<TextInput>,
    pub error: Option<String>,
}

/// Settings window state kept by the shell.
pub struct SettingsState {
    pub section: Section,
    pub new_account: Option<super::accounts::NewAccount>,
    /// The section body's scroll position.
    pub scroll: ScrollHandle,
    pub nav_scroll: ScrollHandle,
    /// The search box above the section list.
    pub search: Option<Entity<TextInput>>,
    /// A text field being edited, with its input.
    pub edit: Option<(Field, Entity<TextInput>)>,
    pub mcp_form: Option<McpForm>,
    /// Shells found on this PC (Settings › Terminal).
    pub shells: Vec<bhippi_terminal::ShellSpec>,
    /// A question waiting for an answer on the page.
    pub confirm: Option<Confirm>,
    /// A one-line result ("Browsing data cleared", "Saved to …").
    pub notice: Option<(Section, String)>,
    /// Settings › Keyboard waits for new keys for this shortcut.
    pub recording: Option<&'static str>,
    /// What happened to the last shortcut change (or why it was refused).
    pub shortcut_notice: Option<String>,
    /// Settings › Permissions: the allow rule being typed, by project.
    pub rule_input: Option<(String, Entity<TextInput>)>,
    pub rule_error: Option<(String, String)>,
    /// Settings › Git › GitHub.
    pub github: super::settings_extra::GitHubUi,
}

/// Questions settings pages ask before acting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confirm {
    AllowBypass,
    ClearBrowsingData,
}

impl Default for SettingsState {
    fn default() -> Self {
        Self {
            section: Section::General,
            new_account: None,
            scroll: ScrollHandle::new(),
            nav_scroll: ScrollHandle::new(),
            search: None,
            edit: None,
            mcp_form: None,
            shells: Vec::new(),
            confirm: None,
            notice: None,
            recording: None,
            shortcut_notice: None,
            rule_input: None,
            rule_error: None,
            github: super::settings_extra::GitHubUi::default(),
        }
    }
}

/// One line of the Agents section: id, name, status text, action, model count.
type AgentRow = (String, String, String, Option<String>, Option<String>);

/// The settings sheet's distance from the window's edges.
const SHEET_MARGIN: f32 = 24.;

impl Shell {
    pub fn open_settings(&mut self, section: Section, cx: &mut Context<Self>) {
        self.settings_open = true;
        self.settings.section = section;
        self.settings.confirm = None;
        self.settings.notice = None;
        self.settings.scroll.set_offset(gpui::Point::default());
        if section == Section::Updates {
            self.saw_update_settings();
        }
        if section == Section::ComputerUse {
            self.refresh_open_apps();
        }
        self.palette.open = false;
        cx.notify();
    }

    pub fn close_settings(&mut self, cx: &mut Context<Self>) {
        self.settings_open = false;
        self.settings.edit = None;
        self.settings.mcp_form = None;
        self.settings.confirm = None;
        self.settings.recording = None;
        self.settings.rule_input = None;
        self.settings.github.pat_input = None;
        self.settings.github.client_input = None;
        self.voice.key_input = None;
        self.close_update_inputs();
        cx.notify();
    }

    pub(super) fn render_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let search = self.ensure_settings_search(cx);
        let query = search.read(cx).text().trim().to_string();
        let shown = matching_sections(&query);
        // The page on screen is always one the search shows.
        let current = if shown.contains(&self.settings.section) {
            self.settings.section
        } else {
            shown.first().copied().unwrap_or(self.settings.section)
        };
        let mut nav = div()
            .id("settings-nav")
            .flex()
            .flex_col()
            .gap_0p5()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.settings.nav_scroll)
            .px_3()
            .pb_3();
        let update_dot = self.update_badge().is_some();
        if shown.is_empty() {
            nav = nav.child(
                div()
                    .px_3()
                    .py_2()
                    .text_size(px(12.))
                    .text_color(glass::muted())
                    .child(format!("No settings match \"{query}\".")),
            );
        }
        for section in shown.iter().copied() {
            let selected = current == section;
            let item = div().id(SharedString::from(format!("settings-{}", section.label())));
            // Like the sidebar's rows: 34 px, 8 px corners, the active fill.
            nav = nav.child(
                bhippi_ui::focus::tab_stop(item, glass::focus_ring())
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .h(px(34.))
                    .px(px(10.))
                    .rounded(px(8.))
                    .text_size(px(14.))
                    .cursor_pointer()
                    .when(selected, |s| s.bg(glass::selected()))
                    .when(!selected, |s| {
                        s.text_color(glass::muted()).hover(|s| s.bg(glass::control()))
                    })
                    .child(section.label())
                    .when(section == Section::Updates && update_dot, |item| {
                        item.child(div().size(px(7.)).rounded_full().bg(glass::accent()))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings.section = section;
                        this.settings.scroll.set_offset(gpui::Point::default());
                        this.settings.edit = None;
                        this.settings.confirm = None;
                        this.settings.notice = None;
                        if section == Section::Updates {
                            this.saw_update_settings();
                        }
                        if section == Section::ComputerUse {
                            this.refresh_open_apps();
                        }
                        cx.notify();
                    })),
            );
        }

        // The search field looks like the sidebar's open Search row.
        let nav = div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(220.))
            .bg(glass::well())
            .border_r_1()
            .border_color(glass::edge())
            .child(
                div().px_2().pt_4().pb_2().child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .h(px(34.))
                        .px(px(10.))
                        .rounded(px(8.))
                        .bg(glass::control())
                        .text_size(px(14.))
                        .child(
                            bhippi_ui::icons::icon(bhippi_ui::icons::Icon::Search)
                                .text_color(glass::muted()),
                        )
                        .child(div().flex_1().min_w_0().child(search.clone())),
                ),
            )
            .child(nav);

        // Rows that do not match the search are left out, unless the
        // section's own name matched.
        if current == Section::Git && self.settings.github.token_saved.is_none() {
            self.refresh_github();
        }
        if current != Section::Keyboard {
            self.settings.recording = None;
        }
        let filter_rows = !query.is_empty() && !text_matches(&query, current.label());
        ROW_QUERY.with(|q| *q.borrow_mut() = filter_rows.then(|| query.clone()));
        let body = match current {
            Section::General => self.render_general(cx),
            Section::Agents => self.render_agents(cx),
            Section::Accounts => self.render_accounts(window, cx),
            Section::ModelsKeys => self.render_models_settings(cx),
            Section::Chats => self.render_chats_settings(cx),
            Section::Permissions => self.render_permissions_settings(cx),
            Section::Terminal => self.render_terminal_settings(cx),
            Section::Browser => self.render_browser_settings(cx),
            Section::Git => self.render_git_settings(cx),
            Section::McpServers => self.render_mcp_settings(cx),
            Section::Notifications => self.render_notification_settings(cx),
            Section::Keyboard => self.render_keyboard_settings(cx),
            Section::Orchestrator => self.render_orchestrator_settings(cx),
            Section::Voice => self.render_voice_settings(window, cx),
            Section::ComputerUse => self.render_computer_settings(cx),
            Section::Pet => self.render_pet_settings(cx),
            Section::Updates => self.render_update_settings(cx),
            Section::About => self.render_about(cx),
        };
        ROW_QUERY.with(|q| *q.borrow_mut() = None);

        // The same height as the window's title bar.
        let title_bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .h(px(44.))
            .pl_4()
            .pr_2()
            .border_b_1()
            .border_color(glass::edge())
            .child(
                div()
                    .flex_1()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Settings"),
            )
            .child(div().text_size(px(12.)).text_color(glass::faint()).child("Esc to close"))
            .child(
                bhippi_ui::focus::tab_stop(div().id("settings-close"), glass::focus_ring())
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(32.))
                    .h(px(28.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(glass::control()))
                    .child(
                        bhippi_ui::icons::icon(bhippi_ui::icons::Icon::Close)
                            .text_color(glass::muted()),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.close_settings(cx))),
            );

        // A sheet over the workspace with equal margins on every side, on a
        // dimmed backdrop; a click on the backdrop closes it.
        div()
            .id("settings-backdrop")
            .occlude()
            .size_full()
            .flex()
            .justify_center()
            .p(px(SHEET_MARGIN))
            .bg(rgba(0x0000004d))
            .on_click(cx.listener(|this, _, _, cx| this.close_settings(cx)))
            .child(
                div()
                    .id("settings")
                    .flex()
                    .flex_col()
                    .w_full()
                    .max_w(px(1040.))
                    .h_full()
                    .rounded(px(8.))
                    .overflow_hidden()
                    .bg(glass::surface())
                    .border_1()
                    .border_color(glass::edge())
                    .shadow_lg()
                    .text_size(px(14.))
                    .text_color(glass::text())
                    // Clicks inside stay inside.
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(title_bar)
                    .child(
                        div().flex().flex_1().min_h_0().child(nav).child(
                            div()
                                .id("settings-body")
                                .flex_1()
                                .min_w_0()
                                .overflow_y_scroll()
                                .track_scroll(&self.settings.scroll)
                                .px_6()
                                .pt_4()
                                .pb_6()
                                .child(div().max_w(px(760.)).child(body)),
                        ),
                    ),
            )
            .into_any_element()
    }

    fn render_general(&self, cx: &mut Context<Self>) -> AnyElement {
        use crate::prefs::{CHAT_TEXT_SIZE_KEY, SEND_KEY_KEY, THEME_KEY, ThemePref};
        let theme = crate::prefs::theme_pref(&self.store);
        let ui = crate::prefs::ui_prefs_from(&self.store);
        let launch = super::settings_pages::launch_at_signin();
        page()
            .child(heading("General"))
            .child(setting_row(
                "Theme",
                "The window, chats, panes and dialogs.",
                choices(
                    "theme",
                    ThemePref::ALL.map(|t| (t, t.label().to_string())),
                    theme,
                    cx,
                    |this, t, cx| {
                        this.save_setting(THEME_KEY, t.as_str());
                        crate::prefs::apply_ui(&this.store, cx);
                    },
                ),
            ))
            .child(setting_row(
                "Chat text size",
                "Agent replies and your messages, in points.",
                choices(
                    "chat-size",
                    bhippi_ui::theme::UiPrefs::CHAT_TEXT_SIZES.map(|s| (s as u32, format!("{s}"))),
                    ui.chat_text_size as u32,
                    cx,
                    |this, size, cx| {
                        this.save_setting(CHAT_TEXT_SIZE_KEY, &size.to_string());
                        crate::prefs::apply_ui(&this.store, cx);
                    },
                ),
            ))
            .child(setting_row(
                "Send with",
                "Enter sends and Shift+Enter adds a line, or Ctrl+Enter sends and Enter adds a line.",
                choices(
                    "send-key",
                    [(false, "Enter".to_string()), (true, "Ctrl+Enter".to_string())],
                    ui.ctrl_enter_sends,
                    cx,
                    |this, ctrl, cx| {
                        this.save_setting(SEND_KEY_KEY, if ctrl { "ctrl-enter" } else { "enter" });
                        crate::prefs::apply_ui(&this.store, cx);
                    },
                ),
            ))
            .child(setting_row(
                "Launch at sign-in",
                "Start Bhippi when you sign in to Windows.",
                toggle("launch-at-signin", launch).on_click(cx.listener(move |this, _, _, cx| {
                    if let Err(err) = super::settings_pages::set_launch_at_signin(!launch) {
                        this.error = Some(format!("Could not change sign-in start: {err}").into());
                    }
                    cx.notify();
                })),
            ))
            .child(setting_row(
                "Projects folder",
                "New projects are created here.",
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_color(glass::muted())
                            .child(self.projects_root.display().to_string()),
                    )
                    .child(
                        button("projects-root", "Change…")
                            .on_click(cx.listener(|this, _, _, cx| this.pick_projects_root(cx))),
                    ),
            ))
            .into_any_element()
    }

    fn render_agents(&self, cx: &mut Context<Self>) -> AnyElement {
        let workspace = self.workspace.read(cx);
        let rows: Vec<AgentRow> = workspace
            .agents()
            .iter()
            .filter(|a| a.id != crate::workspace::DEMO_AGENT)
            .map(|a| {
                let extras = workspace.agent_extras(&a.id);
                let (status, action) = match &a.install {
                    None => ("Not installed".to_string(), Some("Install".to_string())),
                    Some(install) => {
                        let version = install.version.clone().unwrap_or_else(|| "installed".into());
                        match extras {
                            Some(e) if e.updating => (format!("{version} · updating…"), None),
                            Some(e) => match e.update_available() {
                                Some(latest) => (
                                    format!("{version} · {latest} available"),
                                    Some("Update".into()),
                                ),
                                None if install.logged_in == Some(false) => {
                                    (format!("{version} · signed out"), Some("Sign in".into()))
                                }
                                None => (version, None),
                            },
                            None => (version, None),
                        }
                    }
                };
                let models = extras
                    .and_then(|e| e.models.as_ref())
                    .and_then(|m| m.as_ref().ok())
                    .map(|m| format!("{} models", m.len()));
                (a.id.clone(), a.display_name.clone(), status, action, models)
            })
            .collect();

        let mut list = div().flex().flex_col().gap_1();
        for (id, name, status, action, models) in rows {
            let mark = match provider_logo(&name) {
                Some(logo) => div()
                    .size(px(28.))
                    .rounded(px(6.))
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when_some(logo.tile, |d, c| d.bg(c))
                    .child(img(logo.image.clone()).size(px(if logo.tile.is_some() {
                        18.
                    } else {
                        28.
                    })))
                    .into_any_element(),
                None => div()
                    .size(px(28.))
                    .rounded(px(6.))
                    .bg(glass::control_hover())
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .child(name.chars().next().unwrap_or('?').to_string())
                    .into_any_element(),
            };
            list = list.child(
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
                    .child(mark)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .child(div().font_weight(FontWeight::MEDIUM).child(name))
                            .child(div().text_size(px(12.)).text_color(glass::muted()).child(
                                match models {
                                    Some(m) => format!("{status} · {m}"),
                                    None => status,
                                },
                            )),
                    )
                    .when_some(action, |row, label| {
                        let agent = id.clone();
                        row.child(
                            button(SharedString::from(format!("agent-action-{id}")), label)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let agent = agent.clone();
                                    this.workspace
                                        .update(cx, |w, cx| w.open_provider_setup(&agent, cx));
                                    cx.notify();
                                })),
                        )
                    }),
            );
        }

        page()
            .child(heading("Agents"))
            .child(note("Bhippi uses the agent CLIs you already have and your own sign-in for each. None is required. Updates are checked every few hours; nothing updates on its own."))
            .child(list)
            .into_any_element()
    }

    fn pick_projects_root(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Create new projects here".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            this.update(cx, |this, cx| this.save_projects_root(path, cx)).ok();
        })
        .detach();
    }
}

// One spacing scale for every settings page: pages are a column with
// `PAGE_GAP` between their parts, rows are cards with `ROW_PAD_X` x
// `ROW_PAD_Y` padding and 8 px corners, controls are 28 px tall.

/// Between a page's heading, notes and rows.
pub(super) const PAGE_GAP: f32 = 12.;
const ROW_PAD_X: f32 = 16.;
const ROW_PAD_Y: f32 = 12.;
/// Height of buttons and segmented controls.
const CONTROL_H: f32 = 28.;

/// A settings page: its heading, notes and rows, `PAGE_GAP` apart.
pub(super) fn page() -> gpui::Div {
    div().flex().flex_col().gap(px(PAGE_GAP))
}

/// A page's title, 20 px semibold like the welcome title, with room under it.
pub(super) fn heading(text: &'static str) -> impl IntoElement {
    div().pb_1().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child(text)
}

pub(super) fn note(text: &str) -> impl IntoElement {
    div().text_size(px(13.)).text_color(glass::muted()).child(text.to_string())
}

/// The card every row sits on.
pub(super) fn row_card() -> gpui::Div {
    div()
        .px(px(ROW_PAD_X))
        .py(px(ROW_PAD_Y))
        .rounded(px(8.))
        .bg(glass::row())
        .border_1()
        .border_color(glass::edge())
}

fn row_text(title: &'static str, detail: &'static str) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap_0p5()
        .child(div().font_weight(FontWeight::MEDIUM).child(title))
        .child(div().text_size(px(12.)).text_color(glass::muted()).child(detail))
}

pub(super) fn setting_row(
    title: &'static str,
    detail: &'static str,
    control: impl IntoElement,
) -> AnyElement {
    if !row_visible(title, detail) {
        return div().into_any_element();
    }
    row_card()
        .flex()
        .items_center()
        .gap_4()
        .child(row_text(title, detail).flex_1().min_w_0())
        .child(div().flex_none().child(control))
        .into_any_element()
}

/// A row for content wider than a control (lists, forms): title and detail
/// above, the content below.
pub(super) fn setting_block(
    title: &'static str,
    detail: &'static str,
    content: impl IntoElement,
) -> AnyElement {
    if !row_visible(title, detail) {
        return div().into_any_element();
    }
    row_card()
        .flex()
        .flex_col()
        .gap_3()
        .child(row_text(title, detail))
        .child(content)
        .into_any_element()
}

/// One pill-shaped segmented control: the options in a quiet well, the
/// current one on a raised fill.
pub(super) fn choices<T: Copy + PartialEq + 'static>(
    id: &'static str,
    options: impl IntoIterator<Item = (T, String)>,
    current: T,
    cx: &mut Context<Shell>,
    on_pick: impl Fn(&mut Shell, T, &mut Context<Shell>) + Clone + 'static,
) -> impl IntoElement {
    let mut row = div()
        .flex()
        .items_center()
        .gap(px(2.))
        .p(px(2.))
        .rounded_full()
        .bg(glass::well())
        .border_1()
        .border_color(glass::edge());
    for (ix, (value, label)) in options.into_iter().enumerate() {
        let on_pick = on_pick.clone();
        let chosen = value == current;
        let item = div().id(SharedString::from(format!("{id}-{ix}")));
        row = row.child(
            bhippi_ui::focus::tab_stop(item, glass::focus_ring())
                .flex()
                .items_center()
                .h(px(CONTROL_H - 6.))
                .px(px(12.))
                .rounded_full()
                .text_size(px(13.))
                .cursor_pointer()
                .when(chosen, |b| b.bg(glass::selected()).text_color(glass::text()))
                .when(!chosen, |b| {
                    b.text_color(glass::muted()).hover(|s| s.text_color(glass::text()))
                })
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    on_pick(this, value, cx);
                    cx.notify();
                })),
        );
    }
    row
}

/// A plain button: a quiet fill and hairline, 28 px tall.
pub(super) fn button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
) -> gpui::Stateful<gpui::Div> {
    bhippi_ui::focus::tab_stop(div().id(id.into()), glass::focus_ring())
        .flex()
        .items_center()
        .justify_center()
        .h(px(CONTROL_H))
        .px_3()
        .rounded(px(6.))
        .bg(glass::control())
        .border_1()
        .border_color(glass::edge())
        .text_size(px(13.))
        .cursor_pointer()
        .hover(|s| s.bg(glass::control_hover()))
        .child(label.into())
}

pub(super) fn toggle(id: &'static str, on: bool) -> gpui::Stateful<gpui::Div> {
    bhippi_ui::focus::tab_stop(div().id(id), glass::focus_ring())
        .w(px(36.))
        .h(px(20.))
        // 1 px padding inside the focus border keeps the knob at 16 px.
        .p(px(1.))
        .rounded_full()
        .cursor_pointer()
        .bg(if on { glass::accent() } else { glass::control_hover() })
        .flex()
        .when(on, |d| d.justify_end())
        .child(div().size(px(16.)).m(px(1.)).rounded_full().bg(rgba(0xffffffff)))
}

impl Shell {
    /// Settings › Orchestrator: its agent and model, the spawn limit, the
    /// cost budget per run, and double-tap Ctrl (in Bhippi or everywhere).
    fn render_orchestrator_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        use bhippi_core::orchestrator::{MAX_BUDGET_CENTS, OrchestratorSettings, usd};
        let settings = OrchestratorSettings::load(
            &self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        let workspace = self.workspace.read(cx);
        let save = |change: Box<dyn Fn(&mut OrchestratorSettings)>| {
            move |this: &mut Shell,
                  _: &gpui::ClickEvent,
                  window: &mut Window,
                  cx: &mut Context<Shell>| {
                let store = this.store.clone();
                let store = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                let mut settings = OrchestratorSettings::load(&store);
                change(&mut settings);
                let saved = settings.save(&store);
                drop(store);
                if let Err(err) = saved {
                    this.error = Some(format!("Could not save: {err}").into());
                }
                this.sync_orchestrator_settings();
                this.sync_ctrl_hook(window, cx);
                cx.notify();
            }
        };

        let mut agents = div().flex().flex_wrap().justify_end().gap_1().max_w(px(420.));
        for agent in
            workspace.agents().iter().filter(|a| a.install.is_some() || a.id == settings.agent)
        {
            let id = agent.id.clone();
            agents = agents.child(
                button(
                    SharedString::from(format!("orch-agent-{}", agent.id)),
                    agent.display_name.clone(),
                )
                .when(agent.id == settings.agent, |b| b.bg(glass::selected()))
                .on_click(cx.listener(save(Box::new(move |s| {
                    s.agent = id.clone();
                    s.model = None;
                })))),
            );
        }
        let mut models = div().flex().flex_wrap().justify_end().gap_1().max_w(px(420.)).child(
            button("orch-model-default", "Default")
                .when(settings.model.is_none(), |b| b.bg(glass::selected()))
                .on_click(cx.listener(save(Box::new(|s| s.model = None)))),
        );
        if let Some(Ok(list)) =
            workspace.agent_extras(&settings.agent).and_then(|e| e.models.as_ref())
        {
            for model in list.iter().filter(|m| !m.is_default).take(8) {
                let id = model.id.clone();
                models = models.child(
                    button(
                        SharedString::from(format!("orch-model-{}", model.id)),
                        bhippi_ui::composer::model_label(model),
                    )
                    .when(settings.model.as_deref() == Some(model.id.as_str()), |b| {
                        b.bg(glass::selected())
                    })
                    .on_click(cx.listener(save(Box::new(move |s| s.model = Some(id.clone()))))),
                );
            }
        }
        let limit = settings.max_children;
        let double = settings.double_ctrl;
        let everywhere = settings.double_ctrl_everywhere;
        let budget = settings.budget_cents;
        // $1 steps up to $20, then $5 steps; down to 0 (no limit).
        let budget_step = |cents: u32, up: bool| -> u32 {
            let step = if cents > 2_000 || (up && cents == 2_000) { 500 } else { 100 };
            if up {
                (cents / 100 * 100 + step).min(MAX_BUDGET_CENTS)
            } else {
                cents.saturating_sub(if cents.is_multiple_of(100) { step } else { cents % 100 })
            }
        };
        let budget_label =
            if budget == 0 { "No limit".to_string() } else { usd(f64::from(budget) / 100.) };
        let scope = |id: &'static str, label: &'static str, on: bool, value: bool| {
            button(id, label)
                .when(on, |b| b.bg(glass::selected()))
                .on_click(cx.listener(save(Box::new(move |s| s.double_ctrl_everywhere = value))))
        };
        let hook_note = match (&self.orchestrator.hook_error, everywhere && double) {
            (Some(err), _) => Some(err.clone()),
            (None, true) if !self.orchestrator.hook_allowed => {
                Some("Not in this session (the smoke run never installs the hook).".to_string())
            }
            _ => None,
        };

        page()
            .child(heading("Orchestrator"))
            .child(note(
                "One lead agent above every project. Double-tap Ctrl to talk to it: a small \
                 bubble opens on top of whatever you are doing, even with Bhippi minimised. Drag \
                 it anywhere and it comes back there. It can create and open projects and start, \
                 check on and hand off chats with any agent. It works in its own folder, not in \
                 your projects.",
            ))
            .child(setting_row(
                "Agent",
                "The lead agent for new Orchestrator runs (Claude by default).",
                agents,
            ))
            .child(setting_row("Model", "The CLI's default model, or a pick.", models))
            .child(setting_row(
                "Chats per run",
                "The most chats one Orchestrator run may start. Each shows in its project's sidebar.",
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(button("orch-limit-down", "−").on_click(cx.listener(save(Box::new(
                        |s| s.max_children = s.max_children.saturating_sub(1).max(1),
                    )))))
                    .child(
                        div()
                            .w(px(28.))
                            .flex()
                            .justify_center()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(limit.to_string()),
                    )
                    .child(button("orch-limit-up", "+").on_click(cx.listener(save(Box::new(
                        |s| s.max_children = (s.max_children + 1).min(50),
                    ))))),
            ))
            .child(setting_row(
                "Budget per run",
                "What the chats one Orchestrator run starts may cost in total, from their usage \
                 reports. When it is reached, the run can no longer start or message chats until \
                 you raise it or start a new run.",
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(button("orch-budget-down", "−").on_click(cx.listener(save(Box::new(
                        move |s| s.budget_cents = budget_step(s.budget_cents, false),
                    )))))
                    .child(
                        div()
                            .min_w(px(72.))
                            .flex()
                            .justify_center()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(budget_label),
                    )
                    .child(button("orch-budget-up", "+").on_click(cx.listener(save(Box::new(
                        move |s| s.budget_cents = budget_step(s.budget_cents, true),
                    ))))),
            ))
            .child(setting_row(
                "Double-tap Ctrl",
                "Two quick taps of Ctrl open or close the Orchestrator.",
                toggle("orch-double-ctrl", double)
                    .on_click(cx.listener(save(Box::new(|s| s.double_ctrl = !s.double_ctrl)))),
            ))
            .child(setting_row(
                "Where",
                "Everywhere (the default) also works while another app is in front or Bhippi is \
                 minimised; the bubble opens on top and Bhippi's window stays where it is. It \
                 needs a keyboard hook, which sees every key press; \
                 Bhippi only checks whether Ctrl went down or up alone, and never records or \
                 stores any key.",
                div()
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .gap_1()
                            .when(!double, |row| row.opacity(0.5))
                            .child(scope("orch-ctrl-app", "In Bhippi only", !everywhere, false))
                            .child(scope("orch-ctrl-everywhere", "Everywhere", everywhere, true)),
                    )
                    .children(hook_note.map(|text| {
                        div().text_size(px(12.)).text_color(glass::muted()).child(text)
                    })),
            ))
            .into_any_element()
    }

    /// "Default mode for new chats": the five permission modes as buttons.
    pub(super) fn render_default_mode(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.workspace.read(cx).default_mode();
        let options =
            bhippi_ui::composer::MODES.iter().map(|(mode, label, _)| (*mode, label.to_string()));
        let choices = choices("default-mode", options, current, cx, |this, mode, cx| {
            let bypass = mode == bhippi_protocol::PermissionMode::FullAuto;
            if bypass && !crate::prefs::bypass_allowed(&this.store) {
                this.settings.confirm = Some(Confirm::AllowBypass);
            } else {
                this.workspace.update(cx, |w, _| w.set_default_mode(mode));
            }
            cx.notify();
        });
        let detail = if current == bhippi_protocol::PermissionMode::FullAuto {
            "Bypass permissions: agents run commands and change or delete files without asking."
        } else {
            "Each chat can still change its own mode under the composer."
        };
        // Wrapped so the pill hugs its options instead of filling the row.
        setting_block("Default mode for new chats", detail, div().flex().child(choices))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_navigate_knows_every_settings_page() {
        for section in Section::ALL {
            let name = bhippi_core::app_nav::settings_section(section.label());
            assert_eq!(name, Some(section.label()), "{section:?}");
        }
        assert_eq!(bhippi_core::app_nav::SETTINGS_SECTIONS.len(), Section::ALL.len());
    }

    #[test]
    fn every_word_must_match() {
        assert!(text_matches("branch git", "Git: worktree location, branch prefix"));
        assert!(text_matches("  ", "anything"));
        assert!(!text_matches("branch svn", "Git: branch prefix"));
        assert!(text_matches("SCROLL", "Scrollback"));
    }

    #[test]
    fn search_narrows_the_sections() {
        assert_eq!(matching_sections("").len(), Section::ALL.len());
        assert_eq!(matching_sections("scrollback"), [Section::Terminal]);
        assert_eq!(matching_sections("homepage"), [Section::Browser]);
        assert_eq!(matching_sections("mcp"), [Section::McpServers]);
        assert!(matching_sections("bypass").contains(&Section::Permissions));
        assert!(matching_sections("zzzz").is_empty());
        // Section names match too.
        assert_eq!(matching_sections("keyboard"), [Section::Keyboard]);
    }

    #[test]
    fn rows_hide_while_a_search_is_active() {
        ROW_QUERY.with(|q| *q.borrow_mut() = Some("scroll".into()));
        assert!(row_visible("Scrollback", "Lines kept above the screen"));
        assert!(!row_visible("Text size", "In points"));
        ROW_QUERY.with(|q| *q.borrow_mut() = None);
        assert!(row_visible("Text size", "In points"));
    }
}
