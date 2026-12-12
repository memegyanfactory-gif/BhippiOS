//! The top bar: groups of icon buttons over the window's base.
//!
//! - left: sidebar · back · forward · appearance ▾ · layout ▾
//! - right, in three groups parted by hairlines: the indicators (phone,
//!   mic, update); the panel toggles, lit while open (Settings · Usage ·
//!   Editor · Tasks · Browser); then Organize · Mission Control · Terminal ·
//!   Files · Git · Session (the right card column), and the window buttons.
//!
//! Empty parts of the bar move the window (double-click maximises); every
//! button takes the mouse from that drag area.

use std::time::{Duration, Instant};

use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{self, Segment};
use bhippi_ui::theme::{
    GROUP_GAP, ICON_BUTTON, ICON_BUTTON_GAP, ICON_SM, ORGANIZE_W, SPACE_MD, SPACE_SM, Theme,
    UiPrefs, WINDOW_BUTTON_W,
};
use gpui::{
    AnyElement, Context, Rgba, SharedString, Window, WindowControlArea, deferred, div, prelude::*,
    px, rgba,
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
}

/// Width of the top bar's menus.
pub(super) const MENU_W: f32 = 260.;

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
        let right_lit = workspace.right_column_visible() && !self.settings_open;
        let settings_open = self.settings_open;
        let lit = move |tab: PaneTab| shown.contains(&tab) && !settings_open;
        let sidebar_keys = crate::shortcuts::display_for(cx, crate::shortcuts::SIDEBAR);
        let mission_keys = crate::shortcuts::display_for(cx, crate::shortcuts::MISSION_CONTROL);
        let group = || div().flex().flex_none().items_center().gap(px(ICON_BUTTON_GAP));

        let panel = |id: &'static str,
                     glyph: Icon,
                     tab: PaneTab,
                     hint: &'static str,
                     cx: &mut Context<Self>| {
            kit::toggle_button(id, glyph, lit(tab), theme)
                .occlude()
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

        let tools = group()
            .child(
                kit::toggle_button("bar-settings", Icon::Settings, self.settings_open, theme)
                    .occlude()
                    .tooltip(kit::tooltip("Settings"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.settings_open {
                            this.close_settings(cx);
                        } else {
                            let section = this.settings.section;
                            this.open_settings(section, cx);
                        }
                    })),
            )
            .child(panel("bar-usage", Icon::Gauge, PaneTab::Usage, "Usage", cx))
            .child(panel("bar-editor", Icon::Code, PaneTab::Files, "Editor", cx))
            .child(panel("bar-tasks", Icon::ListTodo, PaneTab::Tasks, "Background tasks", cx))
            .child(panel("bar-browser", Icon::Globe, PaneTab::Browser, "Browser", cx))
            .child(panel("bar-mobile", Icon::Devices, PaneTab::Mobile, "Mobile", cx))
            .child(panel("bar-game", Icon::Gamepad, PaneTab::Game, "Game", cx));

        let has_folder = project_folder.is_some();
        let indicators = group()
            .children(self.render_phone_indicator(theme, cx))
            .children(self.render_mic_indicator(theme, cx))
            .children(self.render_update_badge(theme, cx));
        let right = group()
            .child(self.render_menu_button(BarMenu::Organize, theme, window, cx))
            .child(
                kit::toggle_button("bar-mission", Icon::Grid, lit(PaneTab::Mission), theme)
                    .occlude()
                    .tooltip(kit::tooltip(format!("Mission Control ({mission_keys})")))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_panel(PaneTab::Mission, window, cx);
                    })),
            )
            .child(panel("bar-terminal", Icon::Terminal, PaneTab::Terminal, "Terminal", cx))
            .child(nav("bar-files", Icon::Folder, has_folder, "Open the project folder").on_click(
                move |_, _, _| {
                    if let Some(folder) = &project_folder {
                        crate::diagnostics::reveal(folder);
                    }
                },
            ))
            .child(panel("bar-git", Icon::Branch, PaneTab::Diff, "Git changes", cx))
            // The right card column beside the chat (not a tiled panel).
            .child(
                kit::toggle_button("bar-session", Icon::PanelRight, right_lit, theme)
                    .occlude()
                    .tooltip(kit::tooltip("Session"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        // Shown behind Settings: brought forward instead.
                        let shown = this.workspace.read(cx).right_column_visible();
                        if !(this.settings_open && shown) {
                            this.workspace.update(cx, |w, cx| w.toggle_right_column(cx));
                        }
                        this.show_workspace(cx);
                    })),
            );

        let maximize_glyph = if window.is_maximized() { Icon::Restore } else { Icon::Maximize };
        // A hairline with even space round it, between the right-hand groups.
        let divider = || {
            div()
                .flex_none()
                .w(px(1.))
                .h(px(ICON_BUTTON - SPACE_MD))
                .mx(px(SPACE_MD))
                .bg(theme.border)
        };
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
            .child(div().w(px(GROUP_GAP)))
            .child(tools)
            .child(divider())
            .child(right)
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
        };
        let button = if menu == BarMenu::Organize {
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
                };
                let organize = menu == BarMenu::Organize;
                d.child(deferred(
                    div()
                        .absolute()
                        .top(px(ICON_BUTTON + SPACE_SM))
                        .when(organize, |d| d.right_0())
                        .when(!organize, |d| d.left_0())
                        .child(
                            kit::popover(format!("{id}-menu"), theme)
                                .w(px(if organize { ORGANIZE_W } else { MENU_W }))
                                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                    this.close_bar_menu(cx);
                                }))
                                .child(body),
                        ),
                ))
            })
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
