//! The sidebar's two widths. Expanded it is the full column (projects and
//! chats, `sidebar.rs`); collapsed it is a narrow column of icons: New chat,
//! Search, Mission Control and Add project at the top, one avatar per
//! project under them (a dot when one of its chats is working, needs you or
//! is done), and the Bhippi app menu at the bottom. The title bar's sidebar
//! button and Ctrl+B (rebindable) switch between them; the width eases over
//! 180 ms (no motion with Windows' animation effects off) and the choice is
//! remembered.

use std::time::{Duration, Instant};

use bhippi_protocol::ChatStatus;
use bhippi_ui::avatars;
use bhippi_ui::focus;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::status;
use bhippi_ui::theme::Theme;
use gpui::{Context, SharedString, Window, deferred, div, prelude::*, px};

use super::Workspace;
use super::sidebar::{SIDEBAR_WIDTH, bhippi_ui_tooltip};

/// Width of the collapsed sidebar.
pub(super) const COLLAPSED_WIDTH: f32 = 52.;
/// How long the width takes to change.
const ANIMATION: Duration = Duration::from_millis(180);
/// Settings key: the sidebar is collapsed ("on") or expanded.
pub const COLLAPSED_KEY: &str = "sidebar.collapsed";
/// Side of the collapsed sidebar's buttons and avatar tiles.
const BUTTON: f32 = 36.;

/// How open the sidebar is (0 collapsed, 1 expanded) `elapsed` into a
/// change towards `collapsed` that started at openness `from`; eased out.
pub(super) fn openness(from: f32, collapsed: bool, elapsed: Duration) -> f32 {
    let to = if collapsed { 0. } else { 1. };
    let t = (elapsed.as_secs_f32() / ANIMATION.as_secs_f32()).clamp(0., 1.);
    from + (to - from) * bhippi_ui::graph::ease_out(t)
}

/// The sidebar's width at `openness`.
pub(super) fn width_at(openness: f32) -> f32 {
    COLLAPSED_WIDTH + (SIDEBAR_WIDTH - COLLAPSED_WIDTH) * openness.clamp(0., 1.)
}

impl Workspace {
    /// Reads the sidebar settings: collapsed or not, and the focus mode.
    pub(super) fn load_sidebar_prefs(&mut self) {
        self.sidebar_collapsed =
            crate::prefs::get(&self.store, COLLAPSED_KEY).is_some_and(|v| v == "on");
        self.focus_one_project =
            crate::prefs::get(&self.store, super::avatar_ui::FOCUS_KEY).is_none_or(|v| v != "off");
    }

    pub fn is_sidebar_collapsed(&self) -> bool {
        self.sidebar_collapsed
    }

    /// How open the sidebar is now (0 collapsed, 1 expanded).
    fn sidebar_openness(&self, now: Instant) -> f32 {
        match self.sidebar_anim {
            Some((start, from)) => {
                openness(from, self.sidebar_collapsed, now.saturating_duration_since(start))
            }
            None if self.sidebar_collapsed => 0.,
            None => 1.,
        }
    }

    /// The sidebar's width now (it animates between the two widths).
    pub(super) fn sidebar_width(&self) -> f32 {
        width_at(self.sidebar_openness(Instant::now()))
    }

    /// The width is still changing.
    pub(super) fn sidebar_animating(&self, now: Instant) -> bool {
        self.sidebar_anim.is_some_and(|(start, _)| now.saturating_duration_since(start) < ANIMATION)
    }

    /// Collapses or expands the sidebar, animated unless motion is off, and
    /// remembers the choice.
    pub fn set_sidebar_collapsed(&mut self, collapsed: bool, cx: &mut Context<Self>) {
        if collapsed == self.sidebar_collapsed {
            return;
        }
        let now = Instant::now();
        let from = self.sidebar_openness(now);
        self.sidebar_collapsed = collapsed;
        self.sidebar_anim = status::motion(cx).then_some((now, from));
        // Menus belong to one width; they close rather than jump.
        self.app_menu_open = false;
        self.add_menu_open = false;
        self.agent_menu_open = false;
        let _ = crate::prefs::set(&self.store, COLLAPSED_KEY, if collapsed { "on" } else { "off" });
        cx.notify();
    }

    /// The title bar's sidebar button, Ctrl+B and the palette.
    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.set_sidebar_collapsed(!self.sidebar_collapsed, cx);
    }

    /// The smoke run: the sidebar collapsed or expanded at once, in memory
    /// only (the saved choice is left alone).
    pub fn demo_sidebar_collapsed(&mut self, collapsed: bool, cx: &mut Context<Self>) {
        self.sidebar_collapsed = collapsed;
        self.sidebar_anim = None;
        cx.notify();
    }

    /// A project avatar in the collapsed sidebar: the sidebar expands
    /// showing that project with its chats and sub-chats.
    fn open_project_from_collapsed(&mut self, project_id: &str, cx: &mut Context<Self>) {
        self.set_sidebar_collapsed(false, cx);
        self.focus_project(project_id, cx);
    }

    /// Opens or closes the app menu (a click on its button right after a
    /// click outside closed it leaves it closed).
    pub(super) fn toggle_app_menu(&mut self, cx: &mut Context<Self>) {
        let just_closed = self.app_menu_closed_at.is_some_and(|t| t.elapsed() < MENU_REOPEN_GUARD);
        self.app_menu_open = !self.app_menu_open && !just_closed;
        cx.notify();
    }

    /// The sidebar's frame: the expanded column, the collapsed one, or both
    /// cross-fading while the width animates.
    pub(super) fn render_sidebar(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let open = self.sidebar_openness(Instant::now());
        let expanded = (open > 0.).then(|| {
            div()
                .h_full()
                .when(open < 1., |d| d.opacity(open))
                .child(self.render_expanded_sidebar(theme, window, cx))
        });
        let collapsed = (open < 1.).then(|| {
            div()
                .absolute()
                .top_0()
                .left_0()
                .h_full()
                .when(open > 0., |d| d.opacity(1. - open))
                .child(self.render_collapsed_sidebar(theme, window, cx))
        });
        div()
            .id("sidebar")
            .relative()
            .flex()
            .flex_none()
            .w(px(width_at(open)))
            .h_full()
            .overflow_hidden()
            .bg(theme.bg_sidebar)
            .rounded_bl(px(self.frame_radius))
            .border_r_1()
            .border_color(theme.border)
            .children(expanded)
            .children(collapsed)
    }

    /// The narrow column: actions, project avatars, the app menu.
    fn render_collapsed_sidebar(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let busy =
            self.chats.iter().any(|c| matches!(c.status, ChatStatus::Running | ChatStatus::Queued));
        let waiting = self.chats.iter().any(|c| c.status == ChatStatus::Waiting);
        let overview_on = self.overview;
        let add_open = self.add_menu_open;
        let mission_keys = crate::shortcuts::display_for(cx, crate::shortcuts::MISSION_CONTROL);

        let new_chat = rail_button("rail-new-chat", Icon::Plus, false, theme)
            .tooltip(bhippi_ui_tooltip("New chat", theme))
            .on_click(cx.listener(|this, _, window, cx| this.new_chat_here(window, cx)));
        let search = rail_button("rail-search", Icon::Search, false, theme)
            .tooltip(bhippi_ui_tooltip("Search chats", theme))
            .on_click(cx.listener(|this, _, window, cx| {
                this.set_sidebar_collapsed(false, cx);
                if this.search.is_none() {
                    this.toggle_search(window, cx);
                }
            }));
        // Mission Control: a small dot says something runs (or needs you).
        let overview_dot = (busy || waiting).then(|| {
            div()
                .absolute()
                .top(px(6.))
                .right(px(6.))
                .size(px(7.))
                .rounded_full()
                .border_1()
                .border_color(theme.bg_sidebar)
                .bg(if waiting { theme.warn } else { theme.accent })
        });
        let overview = rail_button("rail-overview", Icon::Grid, overview_on, theme)
            .relative()
            .tooltip(bhippi_ui_tooltip(format!("Mission Control ({mission_keys})"), theme))
            .children(overview_dot)
            .on_click(cx.listener(move |this, _, _, cx| this.set_overview(!overview_on, cx)));
        let add = div()
            .relative()
            .child(
                rail_button("rail-add-project", Icon::FolderPlus, add_open, theme)
                    .when(!add_open, |b| b.tooltip(bhippi_ui_tooltip("Add project", theme)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let just_closed = this
                            .add_menu_closed_at
                            .is_some_and(|t| t.elapsed() < MENU_REOPEN_GUARD);
                        this.add_menu_open = !this.add_menu_open && !just_closed;
                        cx.notify();
                    })),
            )
            .when(add_open, |add| {
                // Beside the button, over the chats.
                add.child(deferred(
                    div().absolute().top(px(-4.)).left(px(BUTTON + 8.)).child(
                        div()
                            .id("rail-add-menu")
                            .occlude()
                            .w(px(240.))
                            .rounded(px(8.))
                            .shadow_lg()
                            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                this.add_menu_open = false;
                                this.add_menu_closed_at = Some(Instant::now());
                                cx.notify();
                            }))
                            .child(self.render_add_menu(theme, cx)),
                    ),
                ))
            });

        let actions = div()
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .pt_2()
            .child(new_chat)
            .child(search)
            .child(overview)
            .child(add);

        // One avatar per project; the focused chat's project is marked.
        let focused = self.focused_project_id();
        let mut projects = div()
            .id("rail-projects")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .w_full()
            .items_center()
            .gap(px(6.))
            .pt(px(4.))
            .pb_3()
            .overflow_y_scroll();
        for project in &self.projects {
            let id = project.id.clone();
            let selected = focused.as_deref() == Some(project.id.as_str()) && !self.overview;
            let avatar = self.project_avatar(&project.id);
            let badge = self.project_dot(&project.id).map(|dot| {
                div()
                    .absolute()
                    .right(px(1.))
                    .bottom(px(1.))
                    .p(px(2.))
                    .rounded_full()
                    .bg(theme.bg_sidebar)
                    .child(status::dot(dot, 8., false, theme, window, cx))
            });
            let hover = theme.bg_hover;
            let tile = div()
                .id(SharedString::from(format!("rail-{}", project.id)))
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(BUTTON))
                .rounded(px(10.))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .tooltip(bhippi_ui_tooltip(project.name.clone(), theme))
                // The focused chat's project: a short green bar at the edge,
                // like a branch tip.
                .when(selected, |tile| {
                    tile.child(
                        div()
                            .absolute()
                            .left(px(-6.))
                            .top(px(BUTTON / 2. - 8.))
                            .w(px(3.))
                            .h(px(16.))
                            .rounded_full()
                            .bg(theme.accent_green),
                    )
                })
                .child(avatars::avatar(&avatar, 26.))
                .children(badge)
                .on_click(
                    cx.listener(move |this, _, _, cx| this.open_project_from_collapsed(&id, cx)),
                );
            projects = projects.child(focus::tab_stop(tile, theme.focus_ring));
        }

        // The app menu (Settings, Updates, Keyboard shortcuts, About, Quit).
        let menu_open = self.app_menu_open;
        let hover_bg = theme.bg_hover;
        let app_menu = div()
            .id("rail-app-menu-button")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w_full()
            .h(px(52.))
            .border_t_1()
            .border_color(theme.border)
            .cursor_pointer()
            .tooltip(bhippi_ui_tooltip(concat!("Bhippi OS v", env!("CARGO_PKG_VERSION")), theme))
            .when(menu_open, |row| row.bg(theme.bg_active))
            .when(!menu_open, |row| row.hover(move |s| s.bg(hover_bg)))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_app_menu(cx)))
            .when(menu_open, |row| row.child(self.render_app_menu(theme, cx)))
            .child(gpui::img(crate::shell::art::app_icon()).flex_none().size(px(26.)));

        div()
            .id("sidebar-collapsed")
            .flex()
            .flex_col()
            .items_center()
            .w(px(COLLAPSED_WIDTH - 1.))
            .h_full()
            .child(actions)
            .when(!self.projects.is_empty(), |col| {
                col.child(div().flex_none().w(px(24.)).h(px(1.)).my(px(8.)).bg(theme.border))
            })
            .child(projects)
            .child(app_menu)
    }
}

/// A click on a menu's button right after a click outside closed it.
const MENU_REOPEN_GUARD: Duration = Duration::from_millis(300);

/// A square icon button of the collapsed sidebar; `selected` gets the
/// active fill. Reachable with Tab.
fn rail_button(
    id: &'static str,
    glyph: Icon,
    selected: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let hover_bg = theme.bg_hover;
    let hover_text = theme.text;
    let button = div()
        .id(id)
        .group(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(BUTTON))
        .rounded(px(8.))
        .cursor_pointer()
        .when(selected, |b| b.bg(theme.bg_active))
        .when(!selected, |b| b.hover(move |s| s.bg(hover_bg)))
        .child(
            icon(glyph)
                .size(px(16.))
                .text_color(if selected { theme.text } else { theme.text_muted })
                .group_hover(id, move |s| s.text_color(hover_text)),
        );
    focus::tab_stop(button, theme.focus_ring)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_width_eases_between_the_two_sizes() {
        assert_eq!(width_at(0.), COLLAPSED_WIDTH);
        assert_eq!(width_at(1.), SIDEBAR_WIDTH);
        // Collapsing from fully open: starts open, ends collapsed.
        assert_eq!(openness(1., true, Duration::ZERO), 1.);
        assert_eq!(openness(1., true, ANIMATION), 0.);
        assert_eq!(openness(1., true, ANIMATION * 3), 0.);
        // Ease-out: more than half the way at half the time.
        let half = openness(0., false, ANIMATION / 2);
        assert!(half > 0.75 && half < 1., "{half}");
        // A change reversed halfway starts from where the width was.
        assert_eq!(openness(0.4, false, Duration::ZERO), 0.4);
        assert!((openness(0.4, false, ANIMATION) - 1.).abs() < 1e-6);
    }
}
