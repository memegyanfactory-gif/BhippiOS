//! The top bar: a few icon buttons over the window's base (the owner's mix,
//! docs/ui-mix-plan.md M3).
//!
//! - left: sidebar · back · forward · appearance ▾ · layout ▾
//! - right: the indicators (phone, mic, update); what the chats are doing
//!   ("2 need you · 5 working", only while true; a click opens Mission
//!   Control); then one raised pill with the tools used every day
//!   (Background tasks · Git changes · Terminal · Mission Control ·
//!   Organize) and "More tools" (Settings, Usage, Editor, Browser, Mobile,
//!   Game, Session, the project folder). A tool from that menu also shows
//!   in the pill while it is open, so it can be closed there, and with a
//!   dot while an agent works there. Then the window buttons.
//!
//! Empty parts of the bar move the window (double-click maximises); every
//! button takes the mouse from that drag area.

use std::time::{Duration, Instant};

use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{self, Segment};
use bhippi_ui::theme::{
    GROUP_GAP, ICON_BUTTON, ICON_BUTTON_GAP, ICON_SM, ORGANIZE_W, RADIUS, RADIUS_LG, SPACE_2XS,
    SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_META, Theme, UiPrefs, WINDOW_BUTTON_W,
};
use gpui::{
    AnyElement, Context, Rgba, SharedString, Window, WindowControlArea, div, prelude::*, px, rgba,
};

use super::{Shell, TITLE_BAR_HEIGHT};
use crate::prefs::{CHAT_TEXT_SIZE_KEY, THEME_KEY, ThemePref};
use crate::workspace::{Arrangement, LayoutPreset, PaneTab};

/// The top bar's drop-down menus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BarMenu {
    /// Theme and chat text size.
    Appearance,
    /// Suggested layouts and chat presets.
    Layout,
    /// The panels' layout and saved panel sets.
    Organize,
    /// The tools that are not in the pill.
    More,
}

/// Width of the top bar's menus.
pub(super) const MENU_W: f32 = 260.;
/// Width of "More tools".
const MORE_W: f32 = 244.;
/// The dot on a panel's button while an agent works there.
const BUSY_DOT: f32 = 6.;

/// The panels behind "More tools": the button's id, icon, panel and name.
const MORE_PANELS: [(&str, Icon, PaneTab, &str); 6] = [
    ("bar-usage", Icon::Gauge, PaneTab::Usage, "Usage"),
    ("bar-editor", Icon::Code, PaneTab::Files, "Editor"),
    ("bar-browser", Icon::Globe, PaneTab::Browser, "Browser"),
    ("bar-mobile", Icon::Devices, PaneTab::Mobile, "Mobile"),
    ("bar-game", Icon::Gamepad, PaneTab::Game, "Game"),
    ("bar-video", Icon::Film, PaneTab::Video, "Video"),
];

impl Shell {
    /// Opens a top-bar menu, or closes it when it is the one open. A click
    /// on its button right after a click outside closed it does not reopen it.
    pub(super) fn toggle_bar_menu(&mut self, menu: BarMenu, cx: &mut Context<Self>) {
        let just_closed =
            self.bar_menu_closed_at.is_some_and(|t| t.elapsed() < Duration::from_millis(250));
        self.bar_menu = if self.bar_menu == Some(menu) || just_closed { None } else { Some(menu) };
        self.bar_menu_closed_at = None;
        cx.notify();
    }

    pub(super) fn close_bar_menu(&mut self, cx: &mut Context<Self>) {
        if self.bar_menu.is_some() {
            self.bar_menu = None;
            self.bar_menu_closed_at = Some(Instant::now());
            cx.notify();
        }
    }

    /// The smoke run's `topbar` screen: the Terminal panel lit and the
    /// appearance menu open (nothing is saved).
    pub fn demo_topbar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.workspace.update(cx, |w, cx| w.show_panel(PaneTab::Terminal, window, cx));
        self.bar_menu = Some(BarMenu::Appearance);
        cx.notify();
    }

    /// The smoke run's `mix-more` screen: "More tools" open.
    pub fn demo_more_tools(&mut self, cx: &mut Context<Self>) {
        self.bar_menu = Some(BarMenu::More);
        cx.notify();
    }

    /// The smoke run's `organize` screen: the Organize popover open.
    pub fn demo_organize(&mut self, cx: &mut Context<Self>) {
        self.bar_menu = Some(BarMenu::Organize);
        cx.notify();
    }

    /// The smoke run's `primitives` screen: the shared components' gallery
    /// over the workspace.
    pub fn demo_primitives(&mut self, cx: &mut Context<Self>) {
        self.gallery = true;
        cx.notify();
    }

    /// A chat view's home chips and floating button: the appearance menu,
    /// the Terminal panel, the Orchestrator.
    pub(super) fn on_chat_request(
        &mut self,
        request: &bhippi_ui::ChatRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match request {
            bhippi_ui::ChatRequest::Appearance => {
                self.bar_menu = Some(BarMenu::Appearance);
                cx.notify();
            }
            bhippi_ui::ChatRequest::Terminal => {
                self.workspace.update(cx, |w, cx| w.show_panel(PaneTab::Terminal, window, cx));
                self.show_workspace(cx);
            }
            bhippi_ui::ChatRequest::Orchestrator => self.open_orchestrator(cx),
            bhippi_ui::ChatRequest::FindChat => {
                if !self.palette.open {
                    self.toggle_palette(window, cx);
                }
            }
            bhippi_ui::ChatRequest::VoiceSettings => {
                self.open_settings(super::settings::Section::Voice, cx);
            }
            // The workspace handles the rest itself.
            _ => {}
        }
    }

    /// Toggles a panel from the top bar, closing Settings so it is in view.
    fn toggle_panel(&mut self, tab: PaneTab, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.workspace.read(cx).is_panel_open(tab);
        if self.settings_open && shown {
            // The panel is open behind Settings: bring it forward instead.
            self.show_workspace(cx);
            return;
        }
        self.workspace.update(cx, |w, cx| w.toggle_panel(tab, window, cx));
        self.show_workspace(cx);
    }

    pub(super) fn render_top_bar(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let workspace = self.workspace.read(cx);
        let (can_back, can_forward) = (workspace.can_go_back(), workspace.can_go_forward());
        let shown: Vec<PaneTab> =
            PaneTab::ALL.into_iter().filter(|t| workspace.is_panel_open(*t)).collect();
        let project_folder = workspace.focused_project_path();
        let (need, working) = workspace.attention_counts();
        let right_lit = workspace.right_column_visible() && !self.settings_open;
        let settings_open = self.settings_open;
        let lit = move |tab: PaneTab| shown.contains(&tab) && !settings_open;
        let sidebar_keys = crate::shortcuts::display_for(cx, crate::shortcuts::SIDEBAR);
        let mission_keys = crate::shortcuts::display_for(cx, crate::shortcuts::MISSION_CONTROL);
        let group = || div().flex().flex_none().items_center().gap(px(ICON_BUTTON_GAP));

        // Panels that would show what the chat in front works on right now.
        let busy: Vec<PaneTab> =
            PaneTab::ALL.into_iter().filter(|t| workspace.is_worked_at(*t)).collect();
        let panel = |id: &'static str,
                     glyph: Icon,
                     tab: PaneTab,
                     hint: &'static str,
                     cx: &mut Context<Self>| {
            let busy = busy.contains(&tab);
            let hint = match busy {
                true => SharedString::from(format!("{hint}: an agent is working here")),
                false => hint.into(),
            };
            kit::toggle_button(id, glyph, lit(tab), theme)
                .occlude()
                .when(busy, |b| {
                    b.child(
                        div()
                            .absolute()
                            .top(px(SPACE_XS))
                            .right(px(SPACE_XS))
                            .size(px(BUSY_DOT))
                            .rounded_full()
                            .bg(theme.accent_green),
                    )
                })
                .tooltip(kit::tooltip(hint))
                .on_click(
                    cx.listener(move |this, _, window, cx| this.toggle_panel(tab, window, cx)),
                )
        };

        let nav = |id: &'static str, glyph: Icon, enabled: bool, hint: &'static str| {
            kit::icon_button(id, glyph, false, theme)
                .occlude()
                .tooltip(kit::tooltip(hint))
                .when(!enabled, |b| b.opacity(0.4).cursor_default())
        };

        let left = group()
            .child(
                kit::icon_button("bar-sidebar", Icon::PanelLeft, false, theme)
                    .occlude()
                    .tooltip(kit::tooltip(format!("Sidebar ({sidebar_keys})")))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.workspace.update(cx, |w, cx| w.toggle_sidebar(cx));
                    })),
            )
            .child(div().w(px(GROUP_GAP - ICON_BUTTON_GAP)))
            .child(nav("bar-back", Icon::ArrowLeft, can_back, "Back").on_click(cx.listener(
                move |this, _, window, cx| {
                    if can_back {
                        this.workspace.update(cx, |w, cx| w.go_back(window, cx));
                        this.show_workspace(cx);
                    }
                },
            )))
            .child(nav("bar-forward", Icon::ArrowRight, can_forward, "Forward").on_click(
                cx.listener(move |this, _, window, cx| {
                    if can_forward {
                        this.workspace.update(cx, |w, cx| w.go_forward(window, cx));
                        this.show_workspace(cx);
                    }
                }),
            ))
            .child(div().w(px(GROUP_GAP - ICON_BUTTON_GAP)))
            .child(self.render_menu_button(BarMenu::Appearance, theme, window, cx))
            .child(self.render_menu_button(BarMenu::Layout, theme, window, cx));

        let indicators = group()
            .children(self.render_phone_indicator(theme, cx))
            .children(self.render_mic_indicator(theme, cx))
            .children(self.render_update_badge(theme, cx));

        // What the chats are doing, in words: only while something is.
        let count = |n: usize, one: &'static str, many: &'static str, color: Rgba| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(SPACE_SM))
                .child(div().flex_none().size(px(6.)).rounded_full().bg(color))
                .child(
                    div()
                        .text_color(theme.text)
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(n.to_string()),
                )
                .child(div().text_color(theme.text_muted).child(if n == 1 { one } else { many }))
        };
        let hover = theme.bg_hover;
        let status = (need + working > 0).then(|| {
            div()
                .id("bar-status")
                .occlude()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(SPACE_LG))
                .h(px(ICON_BUTTON))
                .px(px(SPACE_MD))
                .rounded(px(RADIUS))
                .text_size(px(TEXT_META))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .tooltip(kit::tooltip(format!("Open Mission Control ({mission_keys})")))
                .when(need > 0, |d| d.child(count(need, "needs you", "need you", theme.warn)))
                .when(working > 0, |d| {
                    d.child(count(working, "working", "working", theme.text_muted))
                })
                .on_click(cx.listener(|this, _, window, cx| {
                    if !this.workspace.read(cx).is_panel_open(PaneTab::Mission) {
                        this.toggle_panel(PaneTab::Mission, window, cx);
                    }
                }))
        });

        // The tools of every day, then whichever of the others is open.
        let mut pill = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(SPACE_2XS))
            .p(px(3.))
            .rounded(px(RADIUS_LG + 1.))
            .bg(theme.bg_raised)
            .border_1()
            .border_color(theme.border)
            .child(panel("bar-tasks", Icon::ListTodo, PaneTab::Tasks, "Background tasks", cx))
            .child(panel("bar-git", Icon::Branch, PaneTab::Diff, "Git changes", cx))
            .child(panel("bar-terminal", Icon::Terminal, PaneTab::Terminal, "Terminal", cx))
            .child(
                kit::toggle_button("bar-mission", Icon::Grid, lit(PaneTab::Mission), theme)
                    .occlude()
                    .tooltip(kit::tooltip(format!("Mission Control ({mission_keys})")))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_panel(PaneTab::Mission, window, cx);
                    })),
            );
        for (id, glyph, tab, hint) in MORE_PANELS {
            if lit(tab) || busy.contains(&tab) {
                pill = pill.child(panel(id, glyph, tab, hint, cx));
            }
        }
        if self.settings_open {
            pill = pill.child(
                kit::toggle_button("bar-settings", Icon::Settings, true, theme)
                    .occlude()
                    .tooltip(kit::tooltip("Close Settings"))
                    .on_click(cx.listener(|this, _, _, cx| this.close_settings(cx))),
            );
        }
        if right_lit {
            pill = pill.child(
                kit::toggle_button("bar-session", Icon::PanelRight, true, theme)
                    .occlude()
                    .tooltip(kit::tooltip("Hide the Session panel"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.workspace.update(cx, |w, cx| w.toggle_right_column(cx));
                    })),
            );
        }
        let pill = pill
            .child(
                div()
                    .flex_none()
                    .w(px(1.))
                    .h(px(ICON_BUTTON - SPACE_LG))
                    .mx(px(3.))
                    .bg(theme.border),
            )
            .child(self.render_menu_button(BarMenu::Organize, theme, window, cx))
            .child(self.render_menu_button(BarMenu::More, theme, window, cx));
        let _ = (project_folder, nav("bar-nav-unused", Icon::Folder, false, ""));

        let maximize_glyph = if window.is_maximized() { Icon::Restore } else { Icon::Maximize };
        div()
            .id("title-bar")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(px(TITLE_BAR_HEIGHT))
            .pl(px(SPACE_MD))
            .bg(theme.bg_sidebar)
            .text_color(theme.text)
            .window_control_area(WindowControlArea::Drag)
            .child(left)
            .child(div().flex_1())
            // The indicators come and go at the far left of the right side,
            // so the buttons after them never move.
            .child(indicators)
            .children(status)
            .child(div().w(px(SPACE_MD)))
            .child(pill)
            .child(div().w(px(SPACE_MD)))
            .child(
                window_control("win-min", Icon::Minimize, false, theme)
                    .window_control_area(WindowControlArea::Min),
            )
            .child(
                window_control("win-max", maximize_glyph, false, theme)
                    .window_control_area(WindowControlArea::Max),
            )
            .child(
                window_control("win-close", Icon::Close, true, theme)
                    .window_control_area(WindowControlArea::Close),
            )
            .into_any_element()
    }

    /// A drop-down button (icon ▾) with its menu under it while open.
    fn render_menu_button(
        &self,
        menu: BarMenu,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = self.bar_menu == Some(menu);
        let (id, glyph, hint) = match menu {
            BarMenu::Appearance => ("bar-appearance", Icon::Palette, "Appearance"),
            BarMenu::Layout => ("bar-layout", Icon::Layout, "Layout"),
            BarMenu::Organize => ("bar-organize", Icon::Tiles, "Organize panels"),
            BarMenu::More => ("bar-more", Icon::Ellipsis, "More tools"),
        };
        let button = if matches!(menu, BarMenu::Organize | BarMenu::More) {
            kit::icon_button(id, glyph, open, theme)
        } else {
            kit::dropdown_button(id, glyph, open, theme)
        };
        let button = button
            .occlude()
            .when(!open, |b| b.tooltip(kit::tooltip(hint)))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_bar_menu(menu, cx)));
        div()
            .relative()
            .flex_none()
            .child(button)
            .when(open, |d| {
                let body = match menu {
                    BarMenu::Appearance => self.render_appearance_menu(theme, cx),
                    BarMenu::Layout => self.render_layout_menu(theme, window, cx),
                    BarMenu::Organize => self.render_organize(theme, cx),
                    BarMenu::More => self.render_more_tools(theme, cx),
                };
                // The two in the pill at the right open leftwards.
                let organize = matches!(menu, BarMenu::Organize | BarMenu::More);
                let width = match menu {
                    BarMenu::Organize => ORGANIZE_W,
                    BarMenu::More => MORE_W,
                    _ => MENU_W,
                };
                d.child(bhippi_ui::layer(
                    div()
                        .absolute()
                        .top(px(ICON_BUTTON + SPACE_SM))
                        .when(organize, |d| d.right_0())
                        .when(!organize, |d| d.left_0())
                        .child(
                            kit::popover(format!("{id}-menu"), theme)
                                .w(px(width))
                                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                    this.close_bar_menu(cx);
                                }))
                                .child(body),
                        ),
                ))
            })
            .into_any_element()
    }

    /// "More tools": the panels that are not in the pill (a tick marks the
    /// open ones), Settings, the Session column and the project's folder.
    fn render_more_tools(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let workspace = self.workspace.read(cx);
        let settings_open = self.settings_open;
        let folder = workspace.focused_project_path();
        let session = workspace.right_column_visible() && !settings_open;
        let by_themselves = crate::prefs::panels_open(&self.store);
        let tick = |on: bool| on.then(|| SharedString::from("Open"));
        let mut rows = div().flex().flex_col().gap(px(SPACE_2XS));
        for (id, glyph, tab, label) in MORE_PANELS {
            let open = workspace.is_panel_open(tab) && !settings_open;
            rows = rows.child(
                kit::menu_row(format!("more-{id}"), Some(glyph), label, tick(open), open, theme)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.close_bar_menu(cx);
                        this.toggle_panel(tab, window, cx);
                    })),
            );
        }
        rows.child(kit::menu_separator(theme))
            .child(
                kit::menu_row(
                    "more-session",
                    Some(Icon::PanelRight),
                    "Session",
                    tick(session),
                    session,
                    theme,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.close_bar_menu(cx);
                    // Shown behind Settings: brought forward instead.
                    let shown = this.workspace.read(cx).right_column_visible();
                    if !(this.settings_open && shown) {
                        this.workspace.update(cx, |w, cx| w.toggle_right_column(cx));
                    }
                    this.show_workspace(cx);
                })),
            )
            .child(
                kit::menu_row(
                    "more-folder",
                    Some(Icon::Folder),
                    "Open the project folder",
                    None,
                    false,
                    theme,
                )
                .when(folder.is_none(), |row| row.opacity(0.4))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.close_bar_menu(cx);
                    if let Some(folder) = &folder {
                        crate::diagnostics::reveal(folder);
                    }
                })),
            )
            .child(kit::menu_separator(theme))
            .child(
                kit::menu_row(
                    "more-by-themselves",
                    Some(Icon::Zap),
                    "Open panels by themselves",
                    Some(if by_themselves { "On" } else { "Off" }.into()),
                    false,
                    theme,
                )
                .tooltip(kit::tooltip("Shows what a chat works on, while it does"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.save_setting(
                        crate::prefs::PANELS_OPEN_KEY,
                        if by_themselves { "off" } else { "on" },
                    );
                    cx.notify();
                })),
            )
            .child(
                kit::menu_row(
                    "more-settings",
                    Some(Icon::Settings),
                    "Settings",
                    tick(settings_open),
                    settings_open,
                    theme,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.close_bar_menu(cx);
                    if this.settings_open {
                        this.close_settings(cx);
                    } else {
                        let section = this.settings.section;
                        this.open_settings(section, cx);
                    }
                })),
            )
            .into_any_element()
    }

    /// Theme (System, Light, Dark) and the chat text size.
    pub(super) fn render_appearance_menu(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current = crate::prefs::theme_pref(&self.store);
        let size = crate::prefs::ui_prefs_from(&self.store).chat_text_size;
        let mut rows = div().flex().flex_col().child(kit::popover_title("Theme", theme));
        for pref in ThemePref::ALL {
            let glyph = match pref {
                ThemePref::System => Icon::Monitor,
                ThemePref::Light => Icon::Sun,
                ThemePref::Dark => Icon::Moon,
                ThemePref::Lagoon | ThemePref::Iris | ThemePref::Custom => Icon::Palette,
            };
            rows = rows.child(
                kit::menu_row(
                    SharedString::from(format!("bar-theme-{}", pref.as_str())),
                    Some(glyph),
                    pref.label(),
                    None,
                    pref == current,
                    theme,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.save_setting(THEME_KEY, pref.as_str());
                    crate::prefs::apply_ui(&this.store, cx);
                    cx.notify();
                })),
            );
        }
        let sizes = UiPrefs::CHAT_TEXT_SIZES;
        let selected = sizes.iter().position(|s| (*s - size).abs() < 0.01).unwrap_or(usize::MAX);
        rows.child(kit::menu_separator(theme))
            .child(kit::popover_title("Chat text size", theme))
            .child(div().px(px(SPACE_SM)).pb(px(SPACE_SM)).child(kit::segmented(
                "bar-chat-size",
                sizes.map(|s| Segment::label(format!("{s}"))),
                selected,
                theme,
                cx.listener(move |this, ix: &usize, _, cx| {
                    if let Some(size) = sizes.get(*ix) {
                        this.save_setting(CHAT_TEXT_SIZE_KEY, &size.to_string());
                        crate::prefs::apply_ui(&this.store, cx);
                        cx.notify();
                    }
                }),
            )))
            .into_any_element()
    }

    /// The suggested layouts (as in Organize), then how many chats to show.
    fn render_layout_menu(
        &self,
        theme: &Theme,
        _window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let workspace = self.workspace.read(cx);
        let arrangement = workspace.current_arrangement();
        let current = workspace.layout_preset();
        let mut rows = div().flex().flex_col().child(kit::popover_title("Layout", theme));
        for choice in Arrangement::ALL {
            rows = rows.child(
                kit::menu_row(
                    SharedString::from(format!("bar-arrange-{}", choice.key())),
                    Some(super::organize::arrangement_icon(choice)),
                    choice.label(),
                    None,
                    choice == arrangement,
                    theme,
                )
                .tooltip(kit::tooltip(choice.detail()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.workspace.update(cx, |w, cx| w.set_arrangement(choice, cx));
                    this.bar_menu = None;
                    this.show_workspace(cx);
                })),
            );
        }
        rows = rows.child(kit::menu_separator(theme)).child(kit::popover_title("Chats", theme));
        for preset in LayoutPreset::ALL {
            rows = rows.child(
                kit::menu_row(
                    SharedString::from(format!("bar-layout-{}", preset.panes())),
                    Some(preset.icon()),
                    preset.label(),
                    None,
                    preset == current,
                    theme,
                )
                .tooltip(kit::tooltip(preset.detail()))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.workspace.update(cx, |w, cx| w.apply_layout(preset, window, cx));
                    this.bar_menu = None;
                    this.show_workspace(cx);
                })),
            );
        }
        rows.into_any_element()
    }
}

/// Minimise / maximise / close, Windows 11 style: 46 px wide, the bar's
/// full height. Windows itself handles them (the caller gives each its
/// control area).
pub(crate) fn window_control(
    id: &'static str,
    glyph: Icon,
    close: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    // Windows' own close-button red, so the button reads as the system's.
    let hover_bg: Rgba = if close { rgba(0xc42b1cff) } else { theme.bg_hover };
    let hover_text: Rgba = if close { rgba(0xffffffff) } else { theme.text };
    div()
        .id(id)
        .group(id)
        .occlude()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(WINDOW_BUTTON_W))
        .h_full()
        .hover(move |s| s.bg(hover_bg))
        .child(
            icon(glyph)
                .size(px(ICON_SM))
                .text_color(theme.text_muted)
                .group_hover(id, move |s| s.text_color(hover_text)),
        )
}
