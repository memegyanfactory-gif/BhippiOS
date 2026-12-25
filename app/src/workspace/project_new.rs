//! A project's **+** (UI fixes U15.1): a small menu, New chat or New
//! terminal, made inside that project. A terminal made here is a shell tab
//! of the Terminal panel that starts in the project's folder and belongs to
//! the project: it is listed under the project's row in the sidebar (its
//! name, a terminal icon, and whether it still runs), and a click on it
//! brings its tab forward. Closing the menu (Esc, a click outside) makes
//! nothing.

use std::path::PathBuf;
use std::time::Instant;

use bhippi_terminal::TabId;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit;
use bhippi_ui::kit::Ellipsis as _;
use bhippi_ui::theme::{
    ICON_XS, PROJECT_TILE, RADIUS, SIDEBAR_ROW_H, SPACE_2XS, SPACE_LG, SPACE_MD, SPACE_SM,
    SPACE_XS, TEXT_META, TEXT_UI, Theme,
};
use gpui::{
    AnyElement, Context, Corner, FontWeight, KeyDownEvent, SharedString, Window, anchored, div,
    point, prelude::*, px,
};

use super::sidebar_collapsed::MENU_REOPEN_GUARD;
use super::{PaneTab, Workspace};

/// What the **+** menu offers, in order (room for more later).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewItem {
    Chat,
    Terminal,
}

impl NewItem {
    pub const ALL: [Self; 2] = [Self::Chat, Self::Terminal];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Chat => "New chat",
            Self::Terminal => "New terminal",
        }
    }

    pub const fn icon(self) -> Icon {
        match self {
            Self::Chat => Icon::Message,
            Self::Terminal => Icon::Terminal,
        }
    }

    const fn key(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Terminal => "terminal",
        }
    }
}

/// The terminals of `project` still open (`live`), oldest first, from the
/// list of every project terminal made.
pub fn project_tabs(made: &[(TabId, String)], project: &str, live: &[TabId]) -> Vec<TabId> {
    made.iter().filter(|(id, p)| p == project && live.contains(id)).map(|(id, _)| *id).collect()
}

/// Where a project's terminal starts: its folder.
pub fn terminal_dir(project_path: &str) -> PathBuf {
    PathBuf::from(project_path)
}

impl Workspace {
    /// Opens or closes a project's **+** menu.
    pub(super) fn toggle_new_menu(
        &mut self,
        project_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let just_closed = self.new_menu_closed_at.is_some_and(|t| t.elapsed() < MENU_REOPEN_GUARD);
        self.new_menu = if self.new_menu.as_deref() == Some(project_id) || just_closed {
            None
        } else {
            Some(project_id.to_string())
        };
        if self.new_menu.is_some() {
            // Esc closes it; Tab walks its rows.
            window.focus(&self.new_menu_focus);
        }
        cx.notify();
    }

    fn close_new_menu(&mut self, cx: &mut Context<Self>) {
        if self.new_menu.take().is_some() {
            self.new_menu_closed_at = Some(Instant::now());
            cx.notify();
        }
    }

    /// Makes `item` inside the project.
    fn make_new(
        &mut self,
        project_id: &str,
        item: NewItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.new_menu = None;
        match item {
            NewItem::Chat => {
                self.create_chat(project_id, self.click_mode(false), window, cx);
            }
            NewItem::Terminal => {
                self.new_project_terminal(project_id, window, cx);
            }
        }
        cx.notify();
    }

    /// A shell in the project's folder, in the Terminal panel (opened if
    /// needed), listed under the project.
    pub fn new_project_terminal(
        &mut self,
        project_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<TabId> {
        let path = self.projects.iter().find(|p| p.id == project_id).map(|p| p.path.clone())?;
        // The panel's tabs without the default shell in the focused chat's
        // folder: this one is the shell wanted.
        if self.terminals.is_none() {
            self.make_terminals(cx);
        }
        let tabs = self.terminals.clone()?;
        let made = tabs.update(cx, |tabs, cx| {
            tabs.new_shell(Some(terminal_dir(&path)), self.project_shell_env(), window, cx)
        });
        let id = match made {
            Ok(id) => id,
            Err(err) => {
                crate::diagnostics::log(&format!("terminal: could not start a shell: {err:#}"));
                self.error = Some(format!("The terminal could not start: {err:#}").into());
                cx.notify();
                return None;
            }
        };
        self.project_terminals.push((id, project_id.to_string()));
        self.show_panel(PaneTab::Terminal, window, cx);
        Some(id)
    }

    /// The project's terminals still open.
    pub(super) fn terminals_of(&self, project_id: &str, cx: &gpui::App) -> Vec<TabId> {
        let Some(tabs) = &self.terminals else { return Vec::new() };
        let live = tabs.read(cx).tab_ids();
        project_tabs(&self.project_terminals, project_id, &live)
    }

    /// Brings a project terminal's tab forward in the Terminal panel.
    fn show_terminal(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tabs) = self.terminals.clone() {
            tabs.update(cx, |tabs, cx| tabs.activate(id, window, cx));
        }
        self.show_panel(PaneTab::Terminal, window, cx);
    }

    /// The project's **+** button and, when open, its menu (for the end of
    /// the project's row, shown on hover like ⋯).
    pub(super) fn render_new_button(
        &self,
        project_id: &str,
        group: SharedString,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = self.new_menu.as_deref() == Some(project_id);
        let id = project_id.to_string();
        let button = kit::icon_button_sm(format!("project-new-{project_id}"), Icon::Plus, theme)
            .when(open, |b| b.bg(theme.bg_active))
            .when(!open, |b| {
                b.invisible().group_hover(group, |s| s.visible()).tooltip(kit::tooltip("New…"))
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.toggle_new_menu(&id, window, cx);
            }));
        div()
            .relative()
            .flex_none()
            .child(button)
            .when(open, |d| d.child(self.render_new_menu(project_id, theme, cx)))
            .into_any_element()
    }

    /// New chat / New terminal, under the **+**.
    fn render_new_menu(
        &self,
        project_id: &str,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut menu = kit::popover("project-new-menu", theme)
            .w(px(200.))
            .track_focus(&self.new_menu_focus)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_new_menu(cx)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.close_new_menu(cx);
                }
            }));
        for item in NewItem::ALL {
            let id = project_id.to_string();
            let row = kit::menu_row(
                format!("project-new-{}-{project_id}", item.key()),
                Some(item.icon()),
                item.label(),
                None,
                false,
                theme,
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.make_new(&id, item, window, cx);
            }));
            menu = menu.child(bhippi_ui::focus::tab_stop(row, theme.focus_ring));
        }
        bhippi_ui::layer(
            anchored().anchor(Corner::TopRight).offset(point(px(28.), px(28.))).child(menu),
        )
        .with_priority(2)
        .into_any_element()
    }

    /// The project's terminals as rows under its row: icon, name, and a
    /// dot (green while it runs).
    pub(super) fn render_project_terminals(
        &self,
        project_id: &str,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let indent = SPACE_XS + 1. + PROJECT_TILE + SPACE_MD + SPACE_2XS - SPACE_MD;
        self.terminal_rows(project_id, indent, theme, cx)
    }

    /// The project's terminals in the project panel: a "Terminals" heading
    /// and a row each, under its chats.
    pub(super) fn render_panel_terminals(
        &self,
        project_id: &str,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let rows = self.terminal_rows(project_id, 0., theme, cx)?;
        let count = self.terminals_of(project_id, cx).len();
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .mt(px(SPACE_LG))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(SPACE_SM))
                        .h(px(22.))
                        .px(px(SPACE_XS))
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_muted)
                        .child(icon(Icon::Terminal).size(px(ICON_XS)))
                        .child("Terminals")
                        .child(kit::count_pill(count, None, theme)),
                )
                .child(rows)
                .into_any_element(),
        )
    }

    /// A row per terminal of the project (icon, name, running dot), `indent`
    /// px from the left; a click shows it in the Terminal panel.
    fn terminal_rows(
        &self,
        project_id: &str,
        indent: f32,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let ids = self.terminals_of(project_id, cx);
        if ids.is_empty() {
            return None;
        }
        let tabs = self.terminals.as_ref()?.read(cx);
        let hover = theme.bg_hover;
        let mut rows = div().flex().flex_col().flex_none().pl(px(indent));
        for id in ids {
            let title = tabs.title(id).unwrap_or_else(|| "Terminal".into());
            let running = tabs.exit_status(id).is_none();
            rows = rows.child(
                div()
                    .id(SharedString::from(format!("project-terminal-{}", id.0)))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(SPACE_SM))
                    .h(px(SIDEBAR_ROW_H - 6.))
                    .px(px(SPACE_MD))
                    .rounded(px(RADIUS))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .tooltip(kit::tooltip(if running {
                        "Terminal: running (show it)"
                    } else {
                        "Terminal: stopped (show it)"
                    }))
                    .child(icon(Icon::Terminal).size(px(ICON_XS + 2.)).text_color(theme.text_muted))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .ellipsis()
                            .text_size(px(TEXT_UI))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text_muted)
                            .child(title),
                    )
                    .child(div().flex_none().size(px(6.)).rounded_full().bg(if running {
                        theme.accent_green
                    } else {
                        theme.text_faint
                    }))
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.show_terminal(id, window, cx)),
                    ),
            );
        }
        Some(rows.into_any_element())
    }

    /// The smoke run: the first project's **+** menu open.
    pub fn demo_new_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_sidebar_mode(super::SidebarMode::Full, cx);
        if let Some(id) = self.projects.first().map(|p| p.id.clone()) {
            self.new_menu = None;
            self.new_menu_closed_at = None;
            self.toggle_new_menu(&id, window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_terminal_starts_in_its_folder_and_is_listed_under_it() {
        assert_eq!(terminal_dir(r"D:\Projects\Demo"), PathBuf::from(r"D:\Projects\Demo"));
        let made = vec![
            (TabId(1), "demo".to_string()),
            (TabId(2), "other".to_string()),
            (TabId(3), "demo".to_string()),
        ];
        // Tab 3 was closed in the panel: it leaves the list.
        assert_eq!(project_tabs(&made, "demo", &[TabId(1), TabId(2)]), vec![TabId(1)]);
        assert_eq!(project_tabs(&made, "demo", &[TabId(3), TabId(1)]), vec![TabId(1), TabId(3)]);
        assert!(project_tabs(&made, "none", &[TabId(1)]).is_empty());
    }

    #[test]
    fn the_new_menu_offers_a_chat_and_a_terminal() {
        let labels: Vec<&str> = NewItem::ALL.iter().map(|i| i.label()).collect();
        assert_eq!(labels, ["New chat", "New terminal"]);
        assert_eq!(NewItem::Terminal.icon(), Icon::Terminal);
    }
}
