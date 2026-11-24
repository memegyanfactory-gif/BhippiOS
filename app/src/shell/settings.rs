//! Settings: a window over the desktop with a section list on the left.

use bhippi_ui::TextInput;
use bhippi_ui::logos::provider_logo;
use gpui::{
    AnyElement, Context, Entity, FontWeight, SharedString, Window, div, img, prelude::*, px, rgba,
};

use super::{Shell, glass};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    General,
    Agents,
    Accounts,
    Desktop,
    About,
}

impl Section {
    pub const ALL: [Self; 5] =
        [Self::General, Self::Agents, Self::Accounts, Self::Desktop, Self::About];

    pub const fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Agents => "Agents",
            Self::Accounts => "Accounts",
            Self::Desktop => "Desktop",
            Self::About => "About",
        }
    }
}

/// Settings window state kept by the shell.
pub struct SettingsState {
    pub section: Section,
    pub city_input: Option<Entity<TextInput>>,
    pub new_account: Option<super::accounts::NewAccount>,
}

impl Default for SettingsState {
    fn default() -> Self {
        Self { section: Section::General, city_input: None, new_account: None }
    }
}

/// One line of the Agents section: id, name, status text, action, model count.
type AgentRow = (String, String, String, Option<String>, Option<String>);

const PANEL: u32 = 0x1d1d21ff;
const ROW: u32 = 0xffffff0d;

impl Shell {
    pub fn open_settings(&mut self, section: Section, cx: &mut Context<Self>) {
        self.settings_open = true;
        self.settings.section = section;
        self.window_open = false;
        self.picker_open = false;
        self.sync_video(cx);
        cx.notify();
    }

    pub fn close_settings(&mut self, cx: &mut Context<Self>) {
        self.settings_open = false;
        self.settings.city_input = None;
        cx.notify();
    }

    pub(super) fn render_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut nav = div()
            .flex()
            .flex_col()
            .gap_0p5()
            .w(px(180.))
            .p_3()
            .border_r_1()
            .border_color(glass::edge());
        for section in Section::ALL {
            let selected = self.settings.section == section;
            nav = nav.child(
                div()
                    .id(SharedString::from(format!("settings-{}", section.label())))
                    .px_3()
                    .py_1p5()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when(selected, |s| s.bg(rgba(0xffffff1a)))
                    .when(!selected, |s| s.text_color(glass::muted()).hover(|s| s.bg(rgba(ROW))))
                    .child(section.label())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings.section = section;
                        this.settings.city_input = None;
                        cx.notify();
                    })),
            );
        }

        let body = match self.settings.section {
            Section::General => self.render_general(cx),
            Section::Agents => self.render_agents(cx),
            Section::Accounts => self.render_accounts(window, cx),
            Section::Desktop => self.render_desktop_settings(window, cx),
            Section::About => self.render_about(),
        };

        let title_bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .h(px(34.))
            .px_3()
            .bg(rgba(0x232326ff))
            .border_b_1()
            .border_color(rgba(0xffffff12))
            .child(
                div()
                    .id("settings-close")
                    .size(px(12.))
                    .rounded_full()
                    .bg(rgba(0xff5f57ff))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.close_settings(cx))),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .justify_center()
                    .text_size(px(12.))
                    .text_color(glass::muted())
                    .child("Settings"),
            )
            .child(div().w(px(12.)));

        div()
            .absolute()
            .top(px(60.))
            .left(px(120.))
            .right(px(120.))
            .bottom(px(100.))
            .flex()
            .flex_col()
            .rounded(px(12.))
            .overflow_hidden()
            .bg(rgba(PANEL))
            .border_1()
            .border_color(glass::edge())
            .shadow_2xl()
            .child(title_bar)
            .child(div().flex().flex_1().min_h_0().child(nav).child(
                div().id("settings-body").flex_1().min_w_0().overflow_y_scroll().p_6().child(body),
            ))
            .into_any_element()
    }

    fn render_general(&self, cx: &mut Context<Self>) -> AnyElement {
        let limit = self.workspace.read(cx).max_running();
        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(heading("General"))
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
            .child(self.render_default_mode(cx))
            .child({
                let key = crate::browser::AGENT_TOOLS_KEY;
                let on = self.setting(key).is_none_or(|v| v != "off");
                setting_row(
                    "Browser tools for agents",
                    "Agents can open, read, click and type in the built-in browser through \
                     Bhippi's MCP server. Applies to agent sessions started after a change.",
                    button("agent-browser-tools", if on { "On" } else { "Off" }).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.save_setting(key, if on { "off" } else { "on" });
                            cx.notify();
                        }),
                    ),
                )
            })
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
                    .rounded(px(7.))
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
                    .rounded(px(7.))
                    .bg(rgba(0x45464fff))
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
                    .bg(rgba(ROW))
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

        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(heading("Agents"))
            .child(note("Bhippi uses the agent CLIs you already have and your own sign-in for each. None is required. Updates are checked every few hours; nothing updates on its own."))
            .child(list)
            .into_any_element()
    }

    fn render_desktop_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let config = self.weather.config();
        let city_field = match &self.settings.city_input {
            Some(input) => div()
                .w(px(240.))
                .px_2()
                .py_1()
                .rounded(px(6.))
                .bg(rgba(0xffffff14))
                .border_1()
                .border_color(glass::edge())
                .child(input.clone())
                .into_any_element(),
            None => div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().text_color(glass::muted()).child(config.city.clone()))
                .child(
                    button("city-edit", "Change")
                        .on_click(cx.listener(|this, _, window, cx| this.edit_city(window, cx))),
                )
                .into_any_element(),
        };
        let _ = window;
        let device = config.use_device_location;
        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(heading("Desktop"))
            .child(setting_row(
                "Wallpaper",
                "Live or still presets, or your own video or image.",
                button("open-wallpapers", "Choose wallpaper…").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.settings_open = false;
                        this.open_wallpaper_picker(cx);
                    },
                )),
            ))
            .child(setting_row(
                "Weather city",
                "Used when your location is off or unavailable.",
                city_field,
            ))
            .child(setting_row(
                "Use my current location",
                "Windows asks for permission the first time.",
                toggle("use-location", device).on_click(cx.listener(move |this, _, _, cx| {
                    this.set_weather(None, Some(!device), cx);
                })),
            ))
            .into_any_element()
    }

    fn render_about(&self) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("About"))
            .child(div().child(concat!("Bhippi OS ", env!("CARGO_PKG_VERSION"))))
            .child(note("Your chats and settings are stored on this PC. Agent sign-ins stay with each agent's own CLI."))
            .when_some(self.assets.clone(), |d, assets| {
                d.child(note(&format!("Wallpapers: {}", assets.join("wallpapers").display())))
            })
            .into_any_element()
    }

    fn edit_city(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.weather.config().city;
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("City, Country", cx);
            input.set_max_lines(1, cx);
            input.set_text(current, cx);
            input
        });
        cx.subscribe_in(&input, window, |this, _, event, _, cx| {
            if let bhippi_ui::TextInputEvent::Submit(city) = event {
                let city = city.trim().to_string();
                if !city.is_empty() {
                    this.set_weather(Some(city), None, cx);
                }
                this.settings.city_input = None;
                cx.notify();
            }
        })
        .detach();
        input.update(cx, |input, _| input.focus(window));
        self.settings.city_input = Some(input);
        cx.notify();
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

pub(super) fn heading(text: &'static str) -> impl IntoElement {
    div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child(text)
}

pub(super) fn note(text: &str) -> impl IntoElement {
    div().text_size(px(13.)).text_color(glass::muted()).child(text.to_string())
}

pub(super) fn setting_row(
    title: &'static str,
    detail: &'static str,
    control: impl IntoElement,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap_4()
        .px_4()
        .py_3()
        .rounded(px(8.))
        .bg(rgba(ROW))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .child(div().font_weight(FontWeight::MEDIUM).child(title))
                .child(div().text_size(px(12.)).text_color(glass::muted()).child(detail)),
        )
        .child(control)
}

pub(super) fn button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id.into())
        .px_3()
        .py_1()
        .rounded(px(6.))
        .bg(rgba(0xffffff14))
        .border_1()
        .border_color(glass::edge())
        .text_size(px(13.))
        .cursor_pointer()
        .hover(|s| s.bg(rgba(0xffffff24)))
        .child(label.into())
}

pub(super) fn toggle(id: &'static str, on: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .w(px(38.))
        .h(px(22.))
        .p(px(2.))
        .rounded_full()
        .cursor_pointer()
        .bg(if on { rgba(0x34c759ff) } else { rgba(0xffffff26) })
        .flex()
        .when(on, |d| d.justify_end())
        .child(div().size(px(18.)).rounded_full().bg(rgba(0xffffffff)))
}

impl Shell {
    /// "Default mode for new chats": the five permission modes as buttons.
    fn render_default_mode(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.workspace.read(cx).default_mode();
        let mut choices = div().flex().gap_1();
        for (mode, label, _) in bhippi_ui::composer::MODES {
            choices = choices.child(
                button(SharedString::from(format!("default-mode-{}", mode.as_str())), label)
                    .when(mode == current, |b| b.bg(rgba(0xffffff33)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.workspace.update(cx, |w, _| w.set_default_mode(mode));
                        cx.notify();
                    })),
            );
        }
        let detail = if current == bhippi_protocol::PermissionMode::FullAuto {
            "Bypass permissions: agents run commands and change or delete files without asking."
        } else {
            "Each chat can still change its own mode under the composer."
        };
        setting_row("Default mode for new chats", detail, choices)
    }
}
