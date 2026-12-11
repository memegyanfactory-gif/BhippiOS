//! The command palette (Ctrl+K) in the app window:
//! fuzzy search over projects, every project's chats, and actions.

use bhippi_ui::TextInput;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::{FONT_UI, RADIUS, TEXT_META, active_theme};
use gpui::{
    AnyElement, Context, Entity, FontWeight, MouseButton, ScrollHandle, SharedString, Window, div,
    prelude::*, px,
};

use super::Shell;
use super::settings::Section;
use crate::fuzzy::{fuzzy_match, rank};
use crate::workspace::PaneTab;

/// The most rows the palette lists.
const MAX_ROWS: usize = 60;
/// Search field (48) + the list's cap (380) + footer (32) + border.
const PALETTE_MAX_HEIGHT: f32 = 462.;

#[derive(Default)]
pub struct PaletteState {
    pub open: bool,
    input: Option<Entity<TextInput>>,
    /// Index into the current rows.
    selected: usize,
    scroll: ScrollHandle,
}

/// What a row does.
#[derive(Debug, Clone, PartialEq)]
pub enum PaletteAction {
    OpenProject(String),
    OpenChat(String),
    NewChat,
    NewProject,
    Settings(Section),
    TogglePane(PaneTab),
    ToggleSidebar,
    SwitchTheme,
    MissionControl,
    Orchestrator,
    OpenBrowser,
    Tour,
    /// The panels back to the clean default (UI fixes U15.6).
    ResetLayout,
}

#[derive(Debug, Clone)]
pub struct PaletteItem {
    pub group: &'static str,
    pub label: String,
    /// Muted text after the label (a chat's project).
    pub detail: Option<String>,
    pub keys: Option<SharedString>,
    pub icon: Icon,
    /// Projects show their avatar instead of the icon.
    pub avatar: Option<bhippi_ui::avatars::Avatar>,
    pub action: PaletteAction,
}

impl PaletteItem {
    fn new(
        group: &'static str,
        label: impl Into<String>,
        icon: Icon,
        action: PaletteAction,
    ) -> Self {
        Self { group, label: label.into(), detail: None, keys: None, icon, avatar: None, action }
    }

    /// The text searched: label, then detail.
    fn haystack(&self) -> String {
        match &self.detail {
            Some(detail) => format!("{} {detail}", self.label),
            None => self.label.clone(),
        }
    }
}

/// The rows for `query`: with no query, actions then recent chats then
/// projects; otherwise everything ranked by [`fuzzy_match`] on the label
/// (and project name for chats).
pub fn filter_items(items: &[PaletteItem], query: &str) -> Vec<PaletteItem> {
    let query = query.trim();
    if query.is_empty() {
        return items.iter().take(MAX_ROWS).cloned().collect();
    }
    let haystacks: Vec<String> = items.iter().map(PaletteItem::haystack).collect();
    let mut ranked = rank(query, haystacks.iter().map(String::as_str));
    // A match on the label alone beats one that needs the project name.
    for (ix, score) in &mut ranked {
        *score = match fuzzy_match(query, &items[*ix].label) {
            Some((label_score, _)) => (*score).max(label_score) + 20,
            None => *score,
        };
    }
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    // Scattered matches far below the best one are noise ("mer" should not
    // list every setting with an m, an e and an r somewhere).
    let floor = match ranked.first() {
        Some((_, best)) if query.chars().count() >= 2 && *best > 0 => best * 3 / 5,
        _ => i32::MIN,
    };
    ranked
        .into_iter()
        .filter(|(_, score)| *score >= floor)
        .take(MAX_ROWS)
        .map(|(ix, _)| items[ix].clone())
        .collect()
}

impl Shell {
    /// Everything the palette can offer right now.
    fn palette_items(&self, cx: &gpui::App) -> Vec<PaletteItem> {
        use PaletteAction as A;
        let workspace = self.workspace.read(cx);
        let mut items = Vec::new();
        let action = |label: &str, icon: Icon, action: A, keys: Option<SharedString>| {
            let mut item = PaletteItem::new("Actions", label, icon, action);
            item.keys = keys;
            item
        };
        let has_project = workspace.focused_project_id().is_some();
        if has_project {
            items.push(action("New chat", Icon::Plus, A::NewChat, None));
        }
        items.push(action("New project", Icon::FolderPlus, A::NewProject, None));
        items.push(action(
            "Mission Control",
            Icon::Grid,
            A::MissionControl,
            Some(crate::shortcuts::display_for(cx, crate::shortcuts::MISSION_CONTROL).into()),
        ));
        items.push(action(
            "Orchestrator",
            Icon::Message,
            A::Orchestrator,
            Some("Ctrl, Ctrl".into()),
        ));
        let theme = crate::prefs::theme_pref(&self.store);
        items.push(action(
            &format!("Switch theme (now {}, next {})", theme.label(), theme.next().label()),
            Icon::Switch,
            A::SwitchTheme,
            None,
        ));
        items.push(action(
            "Change the sidebar (full or rail)",
            Icon::PanelLeft,
            A::ToggleSidebar,
            Some(crate::shortcuts::display_for(cx, crate::shortcuts::SIDEBAR).into()),
        ));
        // Mission Control has its own entry.
        for tab in PaneTab::ALL.into_iter().filter(|t| *t != PaneTab::Mission) {
            items.push(action(
                &format!("Toggle panel: {}", tab.label()),
                tab.icon(),
                A::TogglePane(tab),
                None,
            ));
        }
        items.push(action("Open browser", Icon::Globe, A::OpenBrowser, None));
        items.push(action("Reset layout", Icon::Grid, A::ResetLayout, None));
        items.push(action("Intro tour", Icon::Compass, A::Tour, None));
        for section in Section::ALL {
            let mut item = PaletteItem::new(
                "Settings",
                format!("Settings: {}", section.label()),
                Icon::Gauge,
                A::Settings(section),
            );
            item.detail = Some(section.keywords().to_string());
            items.push(item);
        }

        // Chats from every project, most recently used first.
        let projects = workspace.projects();
        let mut chats: Vec<_> = workspace
            .chats()
            .iter()
            .filter(|c| !c.archived)
            .filter_map(|c| projects.iter().find(|p| p.id == c.project_id).map(|p| (c, p)))
            .collect();
        chats.sort_by_key(|(c, _)| std::cmp::Reverse(c.updated_at));
        for (chat, project) in chats {
            let mut item = PaletteItem::new(
                "Chats",
                chat.display_name().to_string(),
                Icon::Message,
                A::OpenChat(chat.id.clone()),
            );
            item.detail = Some(project.name.clone());
            items.push(item);
        }
        for project in projects {
            let mut item = PaletteItem::new(
                "Projects",
                project.name.clone(),
                Icon::Folder,
                A::OpenProject(project.id.clone()),
            );
            item.detail = Some(project.path.clone());
            item.avatar = Some(workspace.project_avatar(&project.id));
            items.push(item);
        }
        items
    }

    /// Opens the palette, or closes it when open (Ctrl+K again).
    pub fn toggle_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.open {
            self.close_palette(window, cx);
            return;
        }
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Search projects, chats and actions…", cx);
            input.set_max_lines(1, cx);
            input
        });
        cx.subscribe(&input, |this, _, event, cx| {
            if let bhippi_ui::TextInputEvent::Changed = event {
                this.palette.selected = 0;
                this.palette.scroll.set_offset(gpui::Point::default());
                cx.notify();
            }
        })
        .detach();
        input.update(cx, |input, _| input.focus(window));
        self.palette = PaletteState { open: true, input: Some(input), ..Default::default() };
        cx.notify();
    }

    pub fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.palette.open = false;
        self.palette.input = None;
        // Give the keyboard back to the chat on screen.
        if !self.settings_open {
            let ws = self.workspace.read(cx);
            if let Some(view) = ws.open_chats().1.and_then(|id| ws.chat_view(&id).cloned()) {
                view.update(cx, |v, cx| v.focus_input(window, cx));
            }
        }
        cx.notify();
    }

    /// The smoke run's palette, with `query` typed.
    pub fn demo_palette(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.palette.open {
            self.toggle_palette(window, cx);
        }
        if let Some(input) = &self.palette.input {
            let query = query.to_string();
            input.update(cx, |input, cx| input.set_text(query, cx));
        }
        cx.notify();
    }

    fn palette_query(&self, cx: &gpui::App) -> String {
        self.palette.input.as_ref().map(|i| i.read(cx).text().to_string()).unwrap_or_default()
    }

    fn palette_rows(&self, cx: &gpui::App) -> Vec<PaletteItem> {
        filter_items(&self.palette_items(cx), &self.palette_query(cx))
    }

    /// Up/Down/Enter/Esc while the palette is open. True when handled.
    pub(super) fn palette_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.palette.open {
            return false;
        }
        let count = self.palette_rows(cx).len();
        match key {
            "escape" => self.close_palette(window, cx),
            "down" if count > 0 => {
                self.palette.selected = (self.palette.selected + 1) % count;
                self.scroll_palette_to_selected(cx);
            }
            "up" if count > 0 => {
                self.palette.selected = (self.palette.selected + count - 1) % count;
                self.scroll_palette_to_selected(cx);
            }
            "enter" => {
                if let Some(item) = self.palette_rows(cx).get(self.palette.selected).cloned() {
                    self.run_palette_action(item.action, window, cx);
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    /// Keeps the selected row in view (group headings are list children too).
    fn scroll_palette_to_selected(&self, cx: &gpui::App) {
        let rows = self.palette_rows(cx);
        let groups = self.palette_query(cx).trim().is_empty();
        let mut child = 0;
        let mut last = "";
        for (ix, row) in rows.iter().enumerate() {
            if groups && row.group != last {
                last = row.group;
                child += 1;
            }
            if ix == self.palette.selected {
                break;
            }
            child += 1;
        }
        self.palette.scroll.scroll_to_item(child);
    }

    pub(super) fn run_palette_action(
        &mut self,
        action: PaletteAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use PaletteAction as A;
        self.close_palette(window, cx);
        match action {
            A::OpenProject(id) => self.open_project(&id, window, cx),
            A::OpenChat(id) => {
                self.workspace
                    .update(cx, |w, cx| w.open_chat(&id, w.click_mode(false), window, cx));
                self.show_workspace(cx);
            }
            A::NewChat => {
                let project = self.workspace.read(cx).focused_project_id();
                if let Some(project) = project {
                    self.workspace.update(cx, |w, cx| {
                        w.create_chat(&project, w.click_mode(false), window, cx);
                    });
                    self.show_workspace(cx);
                }
            }
            A::NewProject => self.start_new_project(window, cx),
            A::Settings(section) => self.open_settings(section, cx),
            A::TogglePane(tab) => {
                self.workspace.update(cx, |w, cx| w.toggle_panel(tab, window, cx));
                self.show_workspace(cx);
            }
            A::ToggleSidebar => {
                self.workspace.update(cx, |w, cx| w.toggle_sidebar(cx));
                self.show_workspace(cx);
            }
            A::ResetLayout => {
                self.workspace.update(cx, |w, cx| w.reset_layout(window, cx));
                self.show_workspace(cx);
            }
            A::SwitchTheme => {
                let next = crate::prefs::theme_pref(&self.store).next();
                self.save_setting(crate::prefs::THEME_KEY, next.as_str());
                crate::prefs::apply_ui(&self.store, cx);
            }
            A::MissionControl => self.open_mission_control(cx),
            A::Orchestrator => self.open_orchestrator(cx),
            A::OpenBrowser => {
                self.workspace.update(cx, |w, cx| w.show_panel(PaneTab::Browser, window, cx));
                self.show_workspace(cx);
            }
            A::Tour => self.open_tour(None, window, cx),
        }
        cx.notify();
    }

    pub(super) fn render_palette(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.palette.open {
            return None;
        }
        let theme = active_theme(window, cx);
        let rows = self.palette_rows(cx);
        let query = self.palette_query(cx);
        let selected = self.palette.selected.min(rows.len().saturating_sub(1));
        let show_groups = query.trim().is_empty();

        let mut list = div()
            .id("palette-list")
            .flex()
            .flex_col()
            .max_h(px(380.))
            .overflow_y_scroll()
            .track_scroll(&self.palette.scroll)
            .px_1p5()
            .pb_1p5();
        let mut last_group = "";
        for (ix, item) in rows.iter().enumerate() {
            if show_groups && item.group != last_group {
                last_group = item.group;
                list = list.child(
                    div()
                        .px_2p5()
                        .pt_2()
                        .pb_1()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_faint)
                        .child(item.group),
                );
            }
            let is_selected = ix == selected;
            let action = item.action.clone();
            let matched = fuzzy_match(&query, &item.label).map(|(_, m)| m).unwrap_or_default();
            list = list.child(
                div()
                    .id(("palette-row", ix))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2p5()
                    .h(px(34.))
                    .px_2p5()
                    .rounded(px(RADIUS))
                    .cursor_pointer()
                    .when(is_selected, |row| row.bg(theme.bg_active))
                    .when(!is_selected, |row| row.hover(|s| s.bg(theme.bg_hover)))
                    .on_mouse_move(cx.listener(move |this, _, _, cx| {
                        if this.palette.selected != ix {
                            this.palette.selected = ix;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.run_palette_action(action.clone(), window, cx);
                    }))
                    .child(match &item.avatar {
                        Some(avatar) => bhippi_ui::avatars::avatar(avatar, 18.),
                        None => icon(item.icon)
                            .size(px(16.))
                            .text_color(theme.text_muted)
                            .into_any_element(),
                    })
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap_2()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(highlighted(&item.label, &matched, theme.text, theme.accent))
                            .when_some(
                                item.detail.clone().filter(|_| item.group != "Settings"),
                                |row, detail| {
                                    row.child(
                                        div()
                                            .min_w_0()
                                            .text_ellipsis()
                                            .overflow_hidden()
                                            .text_size(px(TEXT_META))
                                            .text_color(theme.text_faint)
                                            .child(detail),
                                    )
                                },
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_faint)
                            .child(match (item.keys.clone(), show_groups) {
                                (Some(keys), _) => keys.to_string(),
                                (None, false) => item.group.trim_end_matches('s').to_string(),
                                (None, true) => String::new(),
                            }),
                    ),
            );
        }
        if rows.is_empty() {
            list = list.child(crate::empty_states::render_with(
                crate::empty_states::EmptyKind::NoResults,
                Some(crate::empty_states::no_results_detail(&query)),
                &theme,
                cx.listener(|this, _, window, cx| {
                    if let Some(input) = this.palette.input.clone() {
                        input.update(cx, |input, cx| {
                            input.set_text(String::new(), cx);
                            input.focus(window);
                        });
                    }
                    cx.notify();
                }),
            ));
        }

        let input = self.palette.input.clone()?;
        let footer = div()
            .flex()
            .items_center()
            .gap_4()
            .h(px(32.))
            .px_3()
            .border_t_1()
            .border_color(theme.border)
            .text_size(px(TEXT_META))
            .text_color(theme.text_faint)
            .child("↑↓ to move")
            .child("Enter to open")
            .child("Esc to close");
        Some(
            div()
                .absolute()
                .inset_0()
                // A column whose main axis is the height: the panel takes its
                // content's height (capped by the list) instead of stretching.
                .flex()
                .flex_col()
                .items_center()
                .justify_start()
                .pt(px(110.))
                .bg(gpui::rgba(0x0000001f))
                // Over the title bar too: a click there closes the palette.
                .occlude()
                .font_family(FONT_UI)
                .text_color(theme.text)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| this.close_palette(window, cx)),
                )
                .child(
                    div()
                        .id("palette")
                        .w(px(620.))
                        .flex_none()
                        .max_h(px(PALETTE_MAX_HEIGHT))
                        .flex()
                        .flex_col()
                        .rounded(px(RADIUS))
                        .overflow_hidden()
                        .bg(theme.popover)
                        .border_1()
                        .border_color(theme.border)
                        .shadow_2xl()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        // Tab and Shift+Tab move through the rows, like the arrows.
                        .on_action(cx.listener(|this, _: &bhippi_ui::focus::FocusNext, w, cx| {
                            this.palette_key("down", w, cx);
                            cx.notify();
                        }))
                        .on_action(cx.listener(|this, _: &bhippi_ui::focus::FocusPrev, w, cx| {
                            this.palette_key("up", w, cx);
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2p5()
                                .h(px(48.))
                                .px_4()
                                .border_b_1()
                                .border_color(theme.border)
                                .child(
                                    icon(Icon::Search).size(px(16.)).text_color(theme.text_muted),
                                )
                                .child(div().flex_1().min_w_0().child(input)),
                        )
                        .child(div().relative().child(list).children(
                            bhippi_ui::scrollbar::for_handle(
                                "palette-bar",
                                bhippi_ui::scrollbar::Axis::Vertical,
                                &self.palette.scroll,
                                &theme,
                                window,
                                cx,
                            ),
                        ))
                        .child(footer),
                )
                .into_any_element(),
        )
    }
}

/// The label with the matched characters in the accent colour and medium weight.
fn highlighted(
    label: &str,
    matched: &[usize],
    text: gpui::Rgba,
    accent: gpui::Rgba,
) -> impl IntoElement {
    use gpui::{HighlightStyle, StyledText};
    let mut ranges = Vec::new();
    for (ci, (bi, ch)) in label.char_indices().enumerate() {
        if matched.contains(&ci) {
            let style = HighlightStyle {
                color: Some(accent.into()),
                font_weight: Some(FontWeight::SEMIBOLD),
                ..Default::default()
            };
            ranges.push((bi..bi + ch.len_utf8(), style));
        }
    }
    div()
        .flex_none()
        .text_size(px(14.))
        .text_color(text)
        .child(StyledText::new(SharedString::from(label.to_string())).with_highlights(ranges))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(group: &'static str, label: &str, detail: Option<&str>) -> PaletteItem {
        let mut item = PaletteItem::new(group, label, Icon::Message, PaletteAction::NewChat);
        item.detail = detail.map(str::to_string);
        item
    }

    #[test]
    fn empty_query_keeps_the_given_order() {
        let items = [item("Actions", "New chat", None), item("Chats", "Mars", Some("Shop"))];
        let rows = filter_items(&items, "  ");
        assert_eq!(rows.iter().map(|r| r.label.as_str()).collect::<Vec<_>>(), ["New chat", "Mars"]);
    }

    #[test]
    fn chats_are_found_by_project_name_too() {
        let items = [
            item("Chats", "Mars", Some("Invoice Tracker")),
            item("Chats", "Venus", Some("Website")),
            item("Projects", "Invoice Tracker", Some(r"D:\Projects\Invoice Tracker")),
        ];
        let rows = filter_items(&items, "invoice");
        let labels: Vec<&str> = rows.iter().map(|r| r.label.as_str()).collect();
        // The project itself (label match) first, then its chat.
        assert_eq!(labels, ["Invoice Tracker", "Mars"]);
    }

    #[test]
    fn weak_scattered_matches_are_dropped() {
        let items = [
            item("Chats", "Mercury", Some("Demo Project")),
            item("Settings", "Settings: MCP servers", None),
            item("Chats", "Mars", Some("Demo Project")),
        ];
        let rows = filter_items(&items, "mer");
        assert_eq!(rows.iter().map(|r| r.label.as_str()).collect::<Vec<_>>(), ["Mercury"]);
    }

    #[test]
    fn label_matches_rank_above_detail_matches() {
        let items = [
            item("Chats", "Sun", Some("Terminal app")),
            item("Actions", "Toggle pane: Terminal", None),
        ];
        let rows = filter_items(&items, "terminal");
        assert_eq!(rows[0].label, "Toggle pane: Terminal");
    }
}
