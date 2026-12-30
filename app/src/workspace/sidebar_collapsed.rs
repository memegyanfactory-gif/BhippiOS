//! The sidebar's frame and its two looks (the owner's two pictures of
//! 2026-12-26):
//!
//! - **Full**: the labelled column (`sidebar.rs`), each project's chats under
//!   its row, with the machine, Settings and version buttons in a row at its
//!   foot;
//! - **Rail**: the floating project bar, drawn here, with the machine and
//!   version buttons stacked at its foot. A project's tree can be pinned
//!   beside it (`bar.rs`).
//!
//! The title bar's sidebar button and Ctrl+B (rebindable) switch between the
//! two and the state is remembered. There is no third look, not even on the
//! way: [`Look`] is all the sidebar can show. The width eases from one to the
//! other, one look fades out before the other fades in, and Bhippi's mark
//! stays lit all along (at once with Windows' animation effects off).
//!
//! Two older looks are gone: the bar beside a list panel (2026-12-10; a saved
//! `rail-panel` opens as the bar) and the project panel beside the labelled
//! column (2026-12-26).

use std::time::{Duration, Instant};

use bhippi_core::app_nav::NavTarget;
use bhippi_protocol::ChatStatus;
use bhippi_ui::avatars;
use bhippi_ui::focus;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit;
use bhippi_ui::status::{self, Dot};
use bhippi_ui::theme::{
    ICON, ICON_BUTTON, ICON_BUTTON_SM, RADIUS, RADIUS_LG, RADIUS_SM, RADIUS_SURFACE, RAIL_TILE,
    SIDEBAR_BOTTOM_H, SIDEBAR_NAV_W, SIDEBAR_RAIL_W, SPACE_2XS, SPACE_LG, SPACE_MD, SPACE_SM,
    SPACE_XS, TEXT_CAPS, TEXT_META, TEXT_UI, Theme,
};
use gpui::{
    AnyElement, Context, Corner, FontWeight, SharedString, Window, anchored, canvas, div, point,
    prelude::*, px,
};

use super::Workspace;
use super::avatar_ui::PopAt;
use super::bar::{TREE_GAP, TREE_W};
use super::tree::ChatGroup;

/// The floating bar's width: a tile and the space round it.
const BAR_W: f32 = RAIL_TILE + 2. * SPACE_SM;
/// How long going from one look to the other takes. The last fifth of it is
/// hardly seen: the movement settles softly.
pub(super) const ANIMATION: Duration = Duration::from_millis(240);
/// How open the labels are when the labelled column has faded out, and when
/// the bar has.
const LABELS_GONE: f32 = 0.4;
const BAR_GONE: f32 = 0.6;
/// Side of Bhippi's mark, the top of both looks.
pub(super) const MARK: f32 = 22.;
/// Where the mark sits from the left, in the bar and in the labelled column
/// (inside its row's border and padding), and from the top in both.
const MARK_X: (f32, f32) = ((SIDEBAR_RAIL_W - MARK) / 2., SPACE_MD + 1. + SPACE_MD + SPACE_2XS);
const MARK_Y: f32 = SPACE_MD + (RAIL_TILE - MARK) / 2.;
/// Settings key: the sidebar's state ("full" or "rail"; the old
/// "rail-panel" reads as "rail").
pub const MODE_KEY: &str = "sidebar.mode";
/// The older key (collapsed "on": the icon column alone), read once when
/// there is no state saved yet.
pub const COLLAPSED_KEY: &str = "sidebar.collapsed";
/// Settings key: the panel lists chats flat ("flat") or by state.
pub const LIST_KEY: &str = "sidebar.list";
/// Settings key: the panel's state filter (a group's key, or empty).
pub const FILTER_KEY: &str = "sidebar.filter";
/// A click on a menu's button right after a click outside closed it.
pub(super) const MENU_REOPEN_GUARD: Duration = Duration::from_millis(300);

/// The sidebar's two looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarMode {
    /// The labelled column, each project's chats under its row.
    Full,
    /// The floating project bar.
    Rail,
}

impl SidebarMode {
    /// The other look, for the sidebar button and Ctrl+B.
    pub const fn next(self) -> Self {
        match self {
            Self::Full => Self::Rail,
            Self::Rail => Self::Full,
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Rail => "rail",
        }
    }

    /// A saved state. "rail-panel" (the icon rail beside the panel, removed
    /// on 2026-12-10) opens as the rail.
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "rail-panel" => Some(Self::Rail),
            _ => [Self::Full, Self::Rail].into_iter().find(|m| m.key() == key),
        }
    }

    /// How open the labels are: 1 the labelled column, 0 the bar.
    pub const fn openness(self) -> f32 {
        match self {
            Self::Full => 1.,
            Self::Rail => 0.,
        }
    }
}

/// How far a movement is after `t` (0–1) of its time: it starts gently,
/// covers most of the way early and settles softly.
fn glide(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    bhippi_ui::graph::ease_out(t * t * (3. - 2. * t))
}

/// `from` eased towards `to`, `elapsed` into the change.
pub(super) fn ease(from: f32, to: f32, elapsed: Duration) -> f32 {
    let t = (elapsed.as_secs_f32() / ANIMATION.as_secs_f32()).clamp(0., 1.);
    from + (to - from) * glide(t)
}

/// What the sidebar looks like with its labels `nav` open. This is all it can
/// show: one of its two looks, or the one fading out and the other fading in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Look {
    /// The whole sidebar's width.
    pub width: f32,
    /// The part of it for the labelled column or the bar; a pinned tree is
    /// beside it.
    pub nav_width: f32,
    /// How clearly the labelled column is drawn (0: not at all).
    pub labels: f32,
    /// How clearly the bar is drawn, and the tree pinned beside it.
    pub bar: f32,
    /// Bhippi's mark, from the left.
    pub mark: f32,
}

impl Look {
    /// `tree`: the width a tree pinned beside the bar takes (0 without one).
    pub(super) fn at(nav: f32, tree: f32) -> Self {
        let nav = nav.clamp(0., 1.);
        let nav_width = SIDEBAR_RAIL_W + (SIDEBAR_NAV_W - SIDEBAR_RAIL_W) * nav;
        Self {
            width: nav_width + tree * (1. - nav),
            nav_width,
            labels: ((nav - LABELS_GONE) / (1. - LABELS_GONE)).max(0.),
            bar: ((BAR_GONE - nav) / BAR_GONE).max(0.),
            mark: MARK_X.0 + (MARK_X.1 - MARK_X.0) * nav,
        }
    }

    /// On its way from one look to the other.
    fn moving(&self) -> bool {
        self.labels < 1. && self.bar < 1.
    }
}

/// Draws the workspace's sidebar when the workspace changed (see
/// [`Workspace::sidebar_element`]).
pub(super) struct SidebarView {
    workspace: gpui::WeakEntity<Workspace>,
    _changed: gpui::Subscription,
}

impl SidebarView {
    fn new(workspace: &gpui::Entity<Workspace>, cx: &mut Context<Self>) -> Self {
        let _changed = cx.observe(workspace, |_, _, cx| cx.notify());
        Self { workspace: workspace.downgrade(), _changed }
    }
}

impl gpui::Render for SidebarView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = bhippi_ui::theme::active_theme(window, cx);
        self.workspace
            .update(cx, |w, cx| w.render_sidebar(&theme, window, cx).into_any_element())
            .unwrap_or_else(|_| gpui::Empty.into_any_element())
    }
}

/// The popovers of the machine button and of a tree's view button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BottomMenu {
    /// "Run agents on".
    Machine,
    /// Which chats a project's tree lists, and how (`bar.rs`).
    Filter,
}

impl Workspace {
    /// Reads the sidebar's saved state, list view and filter.
    pub(super) fn load_sidebar_prefs(&mut self) {
        let saved = crate::prefs::get(&self.store, MODE_KEY);
        self.sidebar_mode = match saved.as_deref().and_then(SidebarMode::from_key) {
            Some(mode) => mode,
            None if crate::prefs::get(&self.store, COLLAPSED_KEY).is_some_and(|v| v == "on") => {
                SidebarMode::Rail
            }
            None => SidebarMode::Full,
        };
        self.panel_flat = crate::prefs::get(&self.store, LIST_KEY).is_some_and(|v| v == "flat");
        self.panel_filter =
            crate::prefs::get(&self.store, FILTER_KEY).as_deref().and_then(ChatGroup::from_key);
    }

    /// How open the labels are now: 0 the bar, 1 the labelled column.
    pub(super) fn sidebar_openness(&self, now: Instant) -> f32 {
        let to = self.sidebar_mode.openness();
        match self.sidebar_anim {
            Some((start, from)) => ease(from, to, now.saturating_duration_since(start)),
            None => to,
        }
    }

    /// The sidebar is on its way from one look to the other.
    pub(super) fn sidebar_animating(&self, now: Instant) -> bool {
        self.sidebar_anim.is_some_and(|(start, _)| now.saturating_duration_since(start) < ANIMATION)
    }

    /// The width a tree pinned beside the bar takes (0 without one).
    fn docked_width(&self) -> f32 {
        if self.docked_project().is_some() { TREE_W + TREE_GAP } else { 0. }
    }

    /// The sidebar's width once it has arrived.
    pub(super) fn sidebar_width_settled(&self) -> f32 {
        Look::at(self.sidebar_mode.openness(), self.docked_width()).width
    }

    /// Changes the sidebar's state, animated unless motion is off, and
    /// remembers it.
    pub fn set_sidebar_mode(&mut self, mode: SidebarMode, cx: &mut Context<Self>) {
        if mode == self.sidebar_mode {
            return;
        }
        let now = Instant::now();
        let from = self.sidebar_openness(now);
        self.sidebar_mode = mode;
        self.sidebar_anim = status::motion(cx).then_some((now, from));
        // Menus belong to one look; they close rather than jump.
        self.app_menu_open = false;
        self.add_menu_open = false;
        self.agent_menu_open = false;
        self.bottom_menu = None;
        self.avatar_picker = None;
        let _ = crate::prefs::set(&self.store, MODE_KEY, mode.key());
        cx.notify();
    }

    /// The title bar's sidebar button, Ctrl+B and the palette.
    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.set_sidebar_mode(self.sidebar_mode.next(), cx);
    }

    /// The smoke run: the sidebar in a state at once, in memory only (the
    /// saved state is left alone).
    pub fn demo_sidebar_mode(&mut self, mode: SidebarMode, cx: &mut Context<Self>) {
        self.sidebar_mode = mode;
        self.sidebar_anim = None;
        cx.notify();
    }

    /// The smoke run: one press of the sidebar button, without the
    /// animation or saving it.
    pub fn demo_toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.demo_sidebar_mode(self.sidebar_mode.next(), cx);
    }

    /// The smoke run's older names: collapsed is the rail alone.
    pub fn demo_sidebar_collapsed(&mut self, collapsed: bool, cx: &mut Context<Self>) {
        self.demo_sidebar_mode(if collapsed { SidebarMode::Rail } else { SidebarMode::Full }, cx);
    }

    /// The project picked in the sidebar: the chosen one, else the focused
    /// chat's, else the first.
    pub(super) fn panel_project_id(&self) -> Option<String> {
        self.panel_project
            .as_ref()
            .filter(|id| self.projects.iter().any(|p| &p.id == *id))
            .cloned()
            .or_else(|| self.focused_project_id())
            .or_else(|| self.projects.first().map(|p| p.id.clone()))
    }

    /// Picks a project: its row is selected and its chats are listed.
    pub(super) fn show_in_panel(&mut self, project_id: &str, cx: &mut Context<Self>) {
        if self.panel_project_id().as_deref() == Some(project_id) {
            self.panel_project = Some(project_id.to_string());
            return;
        }
        self.panel_project = Some(project_id.to_string());
        self.avatar_picker = None;
        self.refresh_panel_branch(cx);
        cx.notify();
    }

    /// Picks a project (with the bar, its tree opens beside the bar) without
    /// changing the chat on screen: for its menus. A click on its tile or row
    /// is [`Self::pick_project`].
    pub(super) fn select_project(&mut self, project_id: &str, cx: &mut Context<Self>) {
        self.show_in_panel(project_id, cx);
        if self.bar_shown() {
            // The bar stays the bar: the project's tree opens beside it.
            self.rail_tree = Some(project_id.to_string());
            self.rail_tree_closed = None;
        }
        cx.notify();
    }

    /// Reads the picked project's checked-out branch off the UI thread (its
    /// row's tooltip names it).
    pub(super) fn refresh_panel_branch(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.panel_project_id() else { return };
        let Some(path) = self.projects.iter().find(|p| p.id == id).map(|p| p.path.clone()) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let branch = cx
                .background_spawn(async move {
                    bhippi_git::current_branch(std::path::Path::new(&path)).ok().flatten()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.branches.get(&id) != Some(&branch) {
                    this.branches.insert(id, branch);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// How many of a project's chats want the user (waiting, failed, or
    /// finished unseen) and the most pressing of their dots.
    /// How many of the project's chats are working right now.
    pub(super) fn project_working(&self, project_id: &str) -> usize {
        self.chats
            .iter()
            .filter(|c| c.project_id == project_id && self.chat_dot(c) == Dot::Working)
            .count()
    }

    pub(super) fn project_attention(&self, project_id: &str) -> (usize, Option<Dot>) {
        let dots: Vec<Dot> = self
            .chats
            .iter()
            .filter(|c| c.project_id == project_id)
            .map(|c| self.chat_dot(c))
            .filter(|d| matches!(d, Dot::Waiting | Dot::Failed | Dot::Done))
            .collect();
        let rank = |d: &Dot| match d {
            Dot::Waiting => 3,
            Dot::Failed => 2,
            _ => 1,
        };
        (dots.len(), dots.iter().copied().max_by_key(rank))
    }

    /// The shell's update note for the version button.
    pub fn set_update_note(&mut self, note: Option<String>, cx: &mut Context<Self>) {
        let note = note.map(SharedString::from);
        if self.update_note != note {
            self.update_note = note;
            cx.notify();
        }
    }

    /// Opens or closes the app menu (a click on its button right after a
    /// click outside closed it leaves it closed).
    pub(super) fn toggle_app_menu(&mut self, cx: &mut Context<Self>) {
        let just_closed = self.app_menu_closed_at.is_some_and(|t| t.elapsed() < MENU_REOPEN_GUARD);
        self.app_menu_open = !self.app_menu_open && !just_closed;
        cx.notify();
    }

    pub(super) fn toggle_bottom_menu(&mut self, menu: BottomMenu, cx: &mut Context<Self>) {
        let just_closed =
            self.bottom_menu_closed_at.is_some_and(|t| t.elapsed() < MENU_REOPEN_GUARD);
        self.bottom_menu =
            if self.bottom_menu == Some(menu) || just_closed { None } else { Some(menu) };
        cx.notify();
    }

    /// The smoke run: the machine menu, or the first project's tree with its
    /// view menu, open.
    pub fn demo_bottom_menu(&mut self, filter: bool, cx: &mut Context<Self>) {
        if filter {
            self.demo_tree(Some(0), false, cx);
        }
        self.bottom_menu = Some(if filter { BottomMenu::Filter } else { BottomMenu::Machine });
        cx.notify();
    }

    pub(super) fn set_panel_flat(&mut self, flat: bool, cx: &mut Context<Self>) {
        self.panel_flat = flat;
        let _ = crate::prefs::set(&self.store, LIST_KEY, if flat { "flat" } else { "grouped" });
        cx.notify();
    }

    pub(super) fn set_panel_filter(&mut self, filter: Option<ChatGroup>, cx: &mut Context<Self>) {
        self.panel_filter = filter;
        let _ = crate::prefs::set(&self.store, FILTER_KEY, filter.map_or("", ChatGroup::key));
        cx.notify();
    }

    /// The sidebar in the window: a view of its own, kept as it was drawn
    /// until the workspace says that something changed. A chat's spinner or
    /// words on their way draw the workspace again, but not the sidebar.
    pub(super) fn sidebar_element(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let width = Look::at(self.sidebar_openness(Instant::now()), self.docked_width()).width;
        self.panels.side.set(width);
        let workspace = cx.entity();
        let view = self
            .sidebar_view
            .get_or_insert_with(|| cx.new(|cx| SidebarView::new(&workspace, cx)))
            .clone();
        let place = gpui::StyleRefinement::default().flex_none().w(px(width)).h_full();
        gpui::AnyView::from(view).cached(place).into_any_element()
    }

    /// The sidebar: the labelled column, the bar, or (on its way from one to
    /// the other) the one fading out and then the other fading in, clipped to
    /// the width of that moment.
    pub(super) fn render_sidebar(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        bhippi_ui::render_stats::count("sidebar");
        let look = Look::at(self.sidebar_openness(Instant::now()), self.docked_width());
        let moving = look.moving();
        // Each look is laid out at its own full size with its own foot, so
        // nothing in it moves or wraps while the frame round it changes.
        let layer = |id: &'static str, width: f32, shown: f32| {
            div()
                .id(id)
                .absolute()
                .top_0()
                .left_0()
                .flex()
                .flex_col()
                .w(px(width))
                .h_full()
                .when(shown < 1., |d| d.opacity(shown))
        };
        let labelled = (look.labels > 0.).then(|| {
            layer("sidebar-labelled", SIDEBAR_NAV_W, look.labels)
                .child(self.render_expanded_sidebar(moving, theme, window, cx))
                .child(self.render_bottom_bar(false, theme, cx))
        });
        let bar = (look.bar > 0.).then(|| {
            layer("sidebar-bar", SIDEBAR_RAIL_W, look.bar)
                .child(self.render_rail(moving, theme, cx))
                .child(self.render_bottom_bar(true, theme, cx))
        });
        // The bar's tree, pinned: a column beside the bar, as tall as the
        // working surface.
        let docked = (look.bar > 0.)
            .then(|| self.docked_project())
            .flatten()
            .and_then(|id| self.projects.iter().find(|p| p.id == id).cloned());
        let tree_column = docked.map(|project| {
            div()
                .absolute()
                .top_0()
                .bottom(px(bhippi_ui::theme::SURFACE_GAP))
                .left(px(look.nav_width))
                .when(look.bar < 1., |d| d.opacity(look.bar))
                .child(self.render_tree_card(&project, true, theme, window, cx))
        });
        // The mark belongs to both looks, so it stays lit between them.
        let mark = moving.then(|| {
            div().absolute().top(px(MARK_Y)).left(px(look.mark)).child(sidebar_mark(theme))
        });

        div()
            .id("sidebar")
            .relative()
            .flex_none()
            .w(px(look.width))
            .h_full()
            .overflow_hidden()
            // On the window's base: the working surface's own hairline
            // separates it from the chats.
            .bg(theme.bg_sidebar)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w(px(look.nav_width))
                    .h_full()
                    .overflow_hidden()
                    .children(labelled)
                    .children(bar)
                    .children(mark),
            )
            .children(tree_column)
    }

    /// Notes which chats on screen have background tasks running after
    /// their turn ended (a build, subagents): they count as working, so
    /// the project's line, ring and dots keep moving.
    pub(super) fn note_background_work(&mut self, cx: &mut gpui::App) {
        let working: std::collections::HashSet<String> = self
            .panes
            .iter()
            .filter(|pane| pane.view.read(cx).background_working())
            .map(|pane| pane.chat_id.clone())
            .collect();
        if self.background_working != working {
            self.background_working = working;
            // Only the chat said so; the sidebar listens to the workspace.
            if let Some(view) = &self.sidebar_view {
                view.update(cx, |_, cx| cx.notify());
            }
        }
    }

    /// The floating bar (the rail): Bhippi's mark (the app menu) in the
    /// corner, then a raised pill with Search, Mission Control and New chat,
    /// one tile per project with its number of chats, Add project and
    /// Settings. A click on a project opens its tree (`bar.rs`).
    /// `moving`: the mark is drawn over both looks for now, its place is kept.
    fn render_rail(&self, moving: bool, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let busy =
            self.chats.iter().any(|c| matches!(c.status, ChatStatus::Running | ChatStatus::Queued));
        let waiting = self.chats.iter().any(|c| c.status == ChatStatus::Waiting);
        let overview_on = self.is_overview();
        let add_open = self.add_menu_open;
        let mission_keys = crate::shortcuts::display_for(cx, crate::shortcuts::MISSION_CONTROL);
        let pill_bg = theme.bg_raised;

        let logo = div()
            .relative()
            .flex_none()
            .child(
                rail_button_with("rail-logo", self.app_menu_open, theme)
                    .tooltip(kit::tooltip(concat!("Bhippi OS v", env!("CARGO_PKG_VERSION"))))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_app_menu(cx)))
                    .child(sidebar_mark(theme).when(moving, |m| m.invisible())),
            )
            .when(self.app_menu_open, |d| d.child(self.render_app_menu(theme, cx)));
        let search = rail_button("rail-search", Icon::Search, self.search.is_some(), theme)
            .tooltip(kit::tooltip("Search chats"))
            .on_click(cx.listener(|this, _, window, cx| {
                this.set_sidebar_mode(SidebarMode::Full, cx);
                if this.search.is_none() {
                    this.toggle_search(window, cx);
                }
            }));
        // Mission Control: a small dot says something runs (or needs you).
        let overview_dot = (busy || waiting).then(|| {
            div()
                .absolute()
                .top(px(SPACE_SM))
                .right(px(SPACE_SM))
                .size(px(7.))
                .rounded_full()
                .border_1()
                .border_color(pill_bg)
                .bg(if waiting { theme.warn } else { theme.accent_green })
        });
        let overview = rail_button("rail-overview", Icon::Grid, overview_on, theme)
            .relative()
            .tooltip(kit::tooltip(format!("Mission Control ({mission_keys})")))
            .children(overview_dot)
            .on_click(cx.listener(move |this, _, _, cx| this.set_overview(!overview_on, cx)));
        let new_chat = rail_button("rail-new-chat", Icon::Message, false, theme)
            .tooltip(kit::tooltip("New chat"))
            .on_click(cx.listener(|this, _, window, cx| this.new_chat_here(window, cx)));
        let add = div()
            .relative()
            .flex_none()
            .child(
                rail_button("rail-add-project", Icon::Plus, add_open, theme)
                    .when(!add_open, |b| b.tooltip(kit::tooltip("Add project")))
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
                add.child(bhippi_ui::layer(
                    div().absolute().top(px(-SPACE_XS)).left(px(RAIL_TILE + SPACE_LG)).child(
                        div()
                            .id("rail-add-menu")
                            .occlude()
                            .w(px(240.))
                            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                this.add_menu_open = false;
                                this.add_menu_closed_at = Some(Instant::now());
                                cx.notify();
                            }))
                            .child(self.render_add_menu(theme, cx)),
                    ),
                ))
            });
        let settings = rail_button("rail-settings", Icon::Settings, false, theme)
            .tooltip(kit::tooltip("Settings"))
            .on_click(cx.listener(|_, _, _, cx| {
                cx.emit(super::WorkspaceEvent::Navigate(NavTarget::Settings(Some(
                    "General".into(),
                ))));
            }));
        let divider = || div().flex_none().w(px(20.)).h(px(1.)).my(px(SPACE_XS)).bg(theme.border);

        // Lit: the project whose tree shows, else the one the chat in focus
        // belongs to.
        let tree = self.tree_project_id();
        let floating = !self.tree_pinned();
        let selected = tree.clone().or_else(|| self.focused_project_id());
        let mut projects = div()
            .id("rail-projects")
            .relative()
            .flex()
            .flex_col()
            .min_h_0()
            .w_full()
            .items_center()
            .gap(px(SPACE_XS))
            .py(px(SPACE_2XS))
            .overflow_y_scroll()
            .track_scroll(&self.rail_scroll);
        for project in &self.projects {
            let id = project.id.clone();
            let menu_id = project.id.clone();
            let is_selected = selected.as_deref() == Some(project.id.as_str());
            let tree_open = floating && tree.as_deref() == Some(project.id.as_str());
            let avatar = self.project_avatar(&project.id);
            let count = self.project_count(&project.id);
            let hover = theme.bg_hover;
            let tip = match count.chats {
                0 => project.name.clone(),
                1 => format!("{} · 1 chat", project.name),
                n => format!("{} · {n} chats", project.name),
            };
            let tile = div()
                .id(SharedString::from(format!("rail-{}", project.id)))
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(RAIL_TILE))
                .rounded(px(RADIUS_LG))
                .border_1()
                .cursor_pointer()
                .when(is_selected, |t| t.bg(theme.bg_active).border_color(theme.window_border))
                .when(!is_selected, |t| {
                    t.border_color(gpui::transparent_black()).hover(move |s| s.bg(hover))
                })
                // The Orchestrator is on one of this project's chats.
                .when(self.names_project(&project.id), |t| {
                    t.border_color(super::named::named_border(theme))
                })
                .when(!tree_open, |t| t.tooltip(kit::tooltip(tip)))
                .child(avatars::avatar(&avatar, RAIL_TILE - 10.))
                .children(self.count_badge(
                    &project.id,
                    if is_selected { theme.bg_active } else { pill_bg },
                    theme,
                ))
                // The ⋯ menu (right-click) and the icon picker it opens show
                // beside the tile.
                .when(self.project_menu_shown(&project.id, PopAt::Rail), |t| {
                    t.child(self.render_project_menu(project, theme, cx))
                })
                .when(self.avatar_picker_shown(&project.id, PopAt::Rail), |t| {
                    t.child(self.render_icon_picker(project, RAIL_TILE + SPACE_SM, theme, cx))
                })
                // Its tree floats beside it, drawn by `render_floating_tree`.
                .when(tree_open, |t| {
                    let place = self.tree_tile.clone();
                    t.child(
                        canvas(
                            move |bounds, window, _| {
                                if place.replace(Some(bounds.origin)) != Some(bounds.origin) {
                                    window.request_animation_frame();
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                    )
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_rail_tree(&id, cx);
                }))
                .on_mouse_down(
                    gpui::MouseButton::Right,
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.show_in_panel(&menu_id, cx);
                        this.toggle_project_menu(&menu_id, cx);
                    }),
                );
            projects = projects.child(focus::tab_stop(tile, theme.focus_ring));
        }

        let pill = div()
            .id("project-bar")
            .flex()
            .flex_col()
            .items_center()
            .min_h_0()
            .w(px(BAR_W))
            .py(px(SPACE_SM))
            .gap(px(SPACE_2XS))
            .rounded(px(RADIUS_SURFACE + 2.))
            .bg(pill_bg)
            .border_1()
            .border_color(theme.border)
            .child(search)
            .child(overview)
            .child(new_chat)
            .child(divider())
            .child(projects)
            .when(!self.projects.is_empty(), |p| p.child(divider()))
            .child(add)
            .child(settings);

        div()
            .id("sidebar-collapsed")
            .flex()
            .flex_col()
            .items_center()
            .w(px(SIDEBAR_RAIL_W))
            .flex_1()
            .min_h_0()
            .child(div().flex_none().pt(px(SPACE_MD)).child(logo))
            .child(div().flex_1().min_h(px(SPACE_MD)))
            .child(pill)
            .child(div().flex_1().min_h(px(SPACE_MD)))
    }

    /// The buttons at the sidebar's foot: a row under the labelled column, or
    /// (`stacked`) a stack under the bar.
    fn render_bottom_bar(
        &self,
        stacked: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let running = self
            .chats
            .iter()
            .filter(|c| matches!(c.status, ChatStatus::Running | ChatStatus::Queued))
            .count();
        let machine_open = self.bottom_menu == Some(BottomMenu::Machine);
        let machine = div()
            .relative()
            .flex_none()
            .child(
                kit::icon_button("sidebar-machine", Icon::Laptop, machine_open, theme)
                    .relative()
                    .when(!machine_open, |b| b.tooltip(kit::tooltip("This computer")))
                    .when(running > 0, |b| {
                        b.child(
                            div()
                                .absolute()
                                .bottom(px(3.))
                                .right(px(3.))
                                .size(px(6.))
                                .rounded_full()
                                .bg(theme.accent_green),
                        )
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_bottom_menu(BottomMenu::Machine, cx)
                    })),
            )
            .when(machine_open, |d| d.child(self.render_machine_menu(running, theme, cx)));
        let settings = kit::icon_button("sidebar-settings", Icon::Settings, false, theme)
            .tooltip(kit::tooltip("Settings"))
            .on_click(cx.listener(|_, _, _, cx| {
                cx.emit(super::WorkspaceEvent::Navigate(NavTarget::Settings(Some(
                    "General".into(),
                ))));
            }));
        let note = self.update_note.clone();
        let version_text = concat!("v", env!("CARGO_PKG_VERSION"));
        let hover = theme.bg_hover;
        let version = div()
            .id("sidebar-version")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(SPACE_SM))
            .h(px(ICON_BUTTON))
            .min_w(px(ICON_BUTTON))
            .when(!stacked, |b| b.px(px(SPACE_SM)))
            .rounded(px(RADIUS_SM))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .tooltip(kit::tooltip(match &note {
                Some(note) => format!("{note} · Settings › Updates"),
                None => format!("Bhippi OS {version_text} · Check for updates"),
            }))
            .child(
                icon(if note.is_some() { Icon::Refresh } else { Icon::CircleCheck })
                    .size(px(ICON - 2.))
                    .text_color(if note.is_some() { theme.accent_green } else { theme.text_muted }),
            )
            .when(!stacked, |b| {
                b.child(
                    div()
                        .text_size(px(TEXT_META))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_muted)
                        .child(version_text),
                )
            })
            .when(note.is_some(), |b| {
                b.child(
                    div()
                        .absolute()
                        .top(px(3.))
                        .left(px(16.))
                        .size(px(7.))
                        .rounded_full()
                        .border_1()
                        .border_color(theme.bg_sidebar)
                        .bg(theme.accent_green),
                )
            })
            .on_click(cx.listener(|_, _, _, cx| {
                cx.emit(super::WorkspaceEvent::Navigate(NavTarget::Settings(Some(
                    "Updates".into(),
                ))));
            }));
        let bar = div().flex().flex_none().items_center().gap(px(SPACE_2XS));
        if stacked {
            bar.flex_col()
                .w(px(SIDEBAR_RAIL_W))
                .py(px(SPACE_MD))
                .gap(px(SPACE_XS))
                // Settings is in the bar itself.
                .child(machine)
                .child(version)
        } else {
            bar.h(px(SIDEBAR_BOTTOM_H))
                .w_full()
                .px(px(SPACE_MD + SPACE_2XS))
                .child(machine)
                .child(settings)
                .child(version)
        }
    }

    /// Local chat status and separate interactive OpenSSH tabs.
    fn render_machine_menu(
        &self,
        running: usize,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let hover = theme.bg_hover;
        popover_above(
            kit::popover("machine-menu", theme)
                .w(px(240.))
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.bottom_menu = None;
                    this.bottom_menu_closed_at = Some(Instant::now());
                    cx.notify();
                }))
                .child(kit::popover_title("Run agents on", theme))
                .child(
                    div()
                        .id("machine-local")
                        .flex()
                        .items_center()
                        .gap(px(SPACE_MD))
                        .px(px(SPACE_MD))
                        .py(px(SPACE_SM))
                        .rounded(px(RADIUS_SM))
                        .bg(theme.bg_hover)
                        .hover(move |s| s.bg(hover))
                        .child(icon(Icon::Laptop).size(px(ICON)).text_color(theme.text_muted))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(TEXT_UI))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child("Local"),
                                )
                                .child(
                                    div()
                                        .text_size(px(TEXT_META))
                                        .text_color(theme.text_muted)
                                        .child("This computer"),
                                ),
                        )
                        .when(running > 0, |row| {
                            row.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(SPACE_XS))
                                    .text_size(px(TEXT_META))
                                    .text_color(theme.text_muted)
                                    .child(div().size(px(6.)).rounded_full().bg(theme.accent_green))
                                    .child(running.to_string()),
                            )
                        })
                        .child(
                            icon(Icon::Check).size(px(ICON - 2.)).text_color(theme.accent_green),
                        ),
                )
                .child(kit::menu_separator(theme))
                .child(kit::popover_title("Remote terminal", theme))
                .child(div().p(px(SPACE_SM)).rounded(px(RADIUS_SM)).bg(theme.bg).child(self.ssh_target.clone()))
                .child(div().py(px(SPACE_SM)).child(kit::segmented(
                    "ssh-program",
                    ["Shell", "Codex", "Claude"].map(kit::Segment::label),
                    self.ssh_program,
                    theme,
                    cx.listener(|this, ix: &usize, _, cx| {
                        this.ssh_program = *ix;
                        cx.notify();
                    }),
                )))
                .child(kit::menu_row("ssh-connect", Some(Icon::Terminal), "Connect via SSH", None, false, theme)
                    .on_click(cx.listener(|this, _, window, cx| {
                        let input = this.ssh_target.read(cx).text().to_string();
                        this.bottom_menu = None;
                        let Some(args) = ssh_launch(&input, this.ssh_program) else {
                            this.error = Some("Enter an SSH alias or user@host with an optional port from 1 to 65535.".into());
                            cx.notify();
                            return;
                        };
                        if this.terminals.is_none() { this.make_terminals(cx); }
                        this.show_panel(super::PaneTab::Terminal,window,cx);
                        if let Some(tabs) = this.terminals.clone() {
                            let result = tabs.update(cx, |tabs,cx| tabs.new_program("SSH", "ssh", args, None, Vec::new(), window,cx));
                            if result.is_err() { this.error = Some("Could not launch OpenSSH. Check that ssh is installed.".into()); }
                        }
                        cx.notify();
                    })))
                .child(div().p(px(SPACE_SM)).text_size(px(TEXT_META)).text_color(theme.text_muted).child("Agent CLIs must be installed on the host. Chats stay local.")),
        )
    }

    /// Which chats a project's tree lists (all, or one state), and whether it
    /// groups them by state: under the tree's view button (`bar.rs`), whose
    /// box must be `relative()`.
    pub(super) fn render_filter_menu(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let current = self.panel_filter;
        let mut menu = kit::popover("filter-menu", theme)
            .w(px(200.))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.bottom_menu = None;
                this.bottom_menu_closed_at = Some(Instant::now());
                cx.notify();
            }))
            .child(kit::popover_title("Show chats", theme))
            .child(
                kit::menu_row("filter-all", None, "All", None, current.is_none(), theme).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.bottom_menu = None;
                        this.set_panel_filter(None, cx);
                    }),
                ),
            );
        for group in ChatGroup::ALL {
            menu = menu.child(
                kit::menu_row(
                    SharedString::from(format!("filter-{}", group.key())),
                    None,
                    group.label(),
                    None,
                    current == Some(group),
                    theme,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.bottom_menu = None;
                    this.set_panel_filter(Some(group), cx);
                })),
            );
        }
        let flat = self.panel_flat;
        let menu = menu.child(kit::menu_separator(theme)).child(
            kit::menu_row("filter-one-list", None, "As one list", None, flat, theme).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.bottom_menu = None;
                    this.set_panel_flat(!flat, cx);
                }),
            ),
        );
        bhippi_ui::layer(
            anchored()
                .anchor(Corner::TopRight)
                .offset(point(px(ICON_BUTTON_SM), px(ICON_BUTTON_SM + SPACE_XS)))
                .snap_to_window_with_margin(px(SPACE_MD))
                .child(menu),
        )
        .with_priority(2)
    }
}

/// Bhippi's mark at the top of the sidebar, the same in both looks.
pub(super) fn sidebar_mark(theme: &Theme) -> gpui::Img {
    gpui::img(crate::shell::art::mark_for(theme)).flex_none().size(px(MARK))
}

/// A popover opening upwards from the top-left of its parent (which must
/// be `relative()`).
fn popover_above(content: impl IntoElement) -> impl IntoElement {
    div().absolute().top_0().left_0().child(
        bhippi_ui::layer(
            anchored()
                .anchor(Corner::BottomLeft)
                .offset(point(px(0.), px(-SPACE_SM)))
                .snap_to_window_with_margin(px(SPACE_MD))
                .child(content),
        )
        .with_priority(2),
    )
}

/// The colour of a group's dot and label in the panel.
pub(super) fn group_color(group: ChatGroup, theme: &Theme) -> gpui::Rgba {
    match group {
        ChatGroup::Active => theme.accent_green,
        ChatGroup::NeedsYou => theme.warn,
        ChatGroup::Done => theme.text_muted,
        ChatGroup::Idle => theme.text_faint,
    }
}

/// The small count on a project's tile: how many chats want the user, in
/// the colour of the most pressing.
pub(super) fn attention_badge(count: usize, dot: Option<Dot>, theme: &Theme) -> Option<AnyElement> {
    let color = dot.and_then(|d| d.color(theme))?;
    (count > 0).then(|| {
        div()
            .absolute()
            .top(px(-SPACE_XS))
            .right(px(-SPACE_XS))
            .flex()
            .items_center()
            .justify_center()
            .h(px(15.))
            .min_w(px(15.))
            .px(px(3.))
            .rounded_full()
            .border_2()
            .border_color(theme.bg_sidebar)
            .bg(color)
            .text_size(px(TEXT_CAPS - 1.))
            .font_weight(FontWeight::BOLD)
            .text_color(theme.bg_sidebar)
            .child(count.min(99).to_string())
            .into_any_element()
    })
}

/// A square button of the rail; `selected` gets the lit fill. Reachable
/// with Tab.
pub(super) fn rail_button(
    id: &'static str,
    glyph: Icon,
    selected: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let hover_text = theme.text;
    rail_button_with(id, selected, theme).child(
        icon(glyph)
            .size(px(ICON))
            .text_color(if selected { theme.text } else { theme.text_muted })
            .group_hover(id, move |s| s.text_color(hover_text)),
    )
}

/// The rail button's box, for callers that bring their own content.
fn rail_button_with(id: &'static str, selected: bool, theme: &Theme) -> gpui::Stateful<gpui::Div> {
    let hover_bg = theme.bg_hover;
    let button = div()
        .id(id)
        .group(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(RAIL_TILE))
        .rounded(px(RADIUS))
        .border_1()
        .cursor_pointer()
        .when(selected, |b| b.bg(theme.bg_active).border_color(theme.window_border))
        .when(!selected, |b| {
            b.border_color(gpui::transparent_black()).hover(move |s| s.bg(hover_bg))
        });
    focus::tab_stop(button, theme.focus_ring)
}

fn ssh_launch(input: &str, choice: usize) -> Option<Vec<String>> {
    let mut args = ssh_args(input)?;
    let program = match choice {
        0 => return Some(args),
        1 => "codex",
        2 => "claude",
        _ => return None,
    };
    args.insert(0, "-t".into());
    args.push(program.into());
    Some(args)
}

fn ssh_args(input: &str) -> Option<Vec<String>> {
    let raw = input.trim();
    let (user, addr) = raw.split_once('@').map_or((None, raw), |(u, a)| (Some(u), a));
    let valid = |v: &str| {
        !v.is_empty()
            && !v.starts_with('-')
            && v.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    };
    if user.is_some_and(|u| !valid(u)) {
        return None;
    }
    let (host, port) = if let Some(rest) = addr.strip_prefix('[') {
        let (ip, suffix) = rest.split_once(']')?;
        ip.parse::<std::net::Ipv6Addr>().ok()?;
        (ip, if suffix.is_empty() { None } else { Some(suffix.strip_prefix(':')?) })
    } else if addr.parse::<std::net::Ipv6Addr>().is_ok() {
        (addr, None)
    } else {
        let (h, p) = addr.split_once(':').map_or((addr, None), |(h, p)| (h, Some(p)));
        if !valid(h) {
            return None;
        }
        (h, p)
    };
    let mut args = Vec::new();
    if let Some(p) = port {
        let p = p.parse::<std::num::NonZeroU16>().ok()?;
        args.extend(["-p".into(), p.to_string()]);
    }
    args.push(user.map_or_else(|| host.to_owned(), |u| format!("{u}@{host}")));
    Some(args)
}

#[test]
fn ssh_destinations_are_single_arguments() {
    assert_eq!(ssh_args("dev@[::1]:2022").unwrap(), ["-p", "2022", "dev@::1"]);
    assert_eq!(ssh_launch("dev@office:22", 1).unwrap(), ["-t", "-p", "22", "dev@office", "codex"]);
    assert_eq!(ssh_launch("office", 2).unwrap(), ["-t", "office", "claude"]);
    assert!(ssh_launch("office", 3).is_none());
    assert_eq!(ssh_args("office").unwrap(), ["office"]);
    for bad in ["", "-V", "user@-v", "a:0", "a:65536", "a b", "x@y@z"] {
        assert!(ssh_args(bad).is_none());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_toggle_goes_between_two_states_and_round_trips() {
        let mut mode = SidebarMode::Full;
        let mut seen = Vec::new();
        for _ in 0..2 {
            seen.push(mode);
            assert_eq!(SidebarMode::from_key(mode.key()), Some(mode));
            mode = mode.next();
        }
        assert_eq!(mode, SidebarMode::Full);
        assert_eq!(seen, [SidebarMode::Full, SidebarMode::Rail]);
        assert_eq!(SidebarMode::from_key("wide"), None);
    }

    #[test]
    fn a_saved_rail_beside_the_panel_opens_as_the_rail() {
        assert_eq!(SidebarMode::from_key("rail-panel"), Some(SidebarMode::Rail));
        assert_eq!(SidebarMode::from_key("rail"), Some(SidebarMode::Rail));
        assert_eq!(SidebarMode::from_key("full"), Some(SidebarMode::Full));
    }

    #[test]
    fn the_widths_ease_between_the_states() {
        assert_eq!(Look::at(SidebarMode::Full.openness(), 0.).width, SIDEBAR_NAV_W);
        assert_eq!(Look::at(SidebarMode::Rail.openness(), 0.).width, SIDEBAR_RAIL_W);
        assert_eq!(Look::at(SidebarMode::Rail.openness(), 304.).width, SIDEBAR_RAIL_W + 304.);
        assert_eq!(ease(1., 0., Duration::ZERO), 1.);
        assert_eq!(ease(1., 0., ANIMATION), 0.);
        assert_eq!(ease(1., 0., ANIMATION * 3), 0.);
        // Most of the way at half the time.
        let half = ease(0., 1., ANIMATION / 2);
        assert!(half > 0.75 && half < 1., "{half}");
        // A change reversed halfway starts from where the width was.
        assert_eq!(ease(0.4, 1., Duration::ZERO), 0.4);
        assert!((ease(0.4, 1., ANIMATION) - 1.).abs() < 1e-6);
    }

    /// The looks a press of the button goes through, one for every
    /// millisecond, `from` one state `to` the other.
    fn movement(from: SidebarMode, to: SidebarMode, tree: f32) -> Vec<Look> {
        (0..=ANIMATION.as_millis() as u64 + 40)
            .map(|ms| ease(from.openness(), to.openness(), Duration::from_millis(ms)))
            .map(|nav| Look::at(nav, tree))
            .collect()
    }

    /// The owner's rule of 2026-12-26: only the two looks, and nothing else
    /// for even one frame on the way.
    #[test]
    fn there_is_no_third_look_on_the_way() {
        use SidebarMode::{Full, Rail};
        for tree in [0., TREE_W + TREE_GAP] {
            for (from, to) in [(Full, Rail), (Rail, Full)] {
                let looks = movement(from, to, tree);
                let (first, last) = (looks[0], looks[looks.len() - 1]);
                assert_eq!(first, Look::at(from.openness(), tree), "it starts from the old look");
                assert_eq!(last, Look::at(to.openness(), tree), "and ends as the new one");
                for look in [first, last] {
                    // At rest exactly one of the two is there, fully.
                    assert_eq!(look.labels + look.bar, 1.);
                    assert!(look.labels == 0. || look.bar == 0.);
                    assert!(!look.moving());
                }
                let grows = last.width > first.width;
                for pair in looks.windows(2) {
                    let step = pair[1].width - pair[0].width;
                    // (Rounding of these numbers is far below a pixel.)
                    assert!(if grows { step > -0.01 } else { step < 0.01 }, "it never turns back");
                    // Never wide enough for anything beside the two looks.
                    let (low, high) = (first.width.min(last.width), first.width.max(last.width));
                    assert!(pair[1].width >= low - 0.01 && pair[1].width <= high + 0.01);
                    // One is as good as gone before the other shows.
                    assert!(pair[1].labels.min(pair[1].bar) < 0.2, "{:?}", pair[1]);
                }
            }
        }
    }

    #[test]
    fn the_movement_is_smooth_from_frame_to_frame() {
        let looks = movement(SidebarMode::Full, SidebarMode::Rail, 0.);
        let way = SIDEBAR_NAV_W - SIDEBAR_RAIL_W;
        // At 60 pictures a second no step is a jump, and it starts gently.
        let steps: Vec<f32> = looks
            .iter()
            .step_by(16)
            .map(|l| l.width)
            .collect::<Vec<_>>()
            .windows(2)
            .map(|w| (w[0] - w[1]).abs())
            .collect();
        assert!(steps.iter().all(|s| *s < way * 0.2), "{steps:?}");
        assert!(steps[0] < way * 0.06, "{steps:?}");
        assert!(steps[steps.len() - 3] < 1.5, "it settles softly: {steps:?}");
        // The mark is always lit: it slides these two pixels and no more.
        assert!((MARK_X.0 - MARK_X.1).abs() <= 2.);
        assert!(looks.windows(2).all(|w| (w[0].mark - w[1].mark).abs() < 0.1));
    }

    #[test]
    fn a_press_half_way_turns_round_from_where_it_is() {
        // Closing, pressed again after 60 ms.
        let nav = ease(1., 0., Duration::from_millis(60));
        assert!(nav > 0. && nav < 1.);
        let back = ease(nav, 1., Duration::ZERO);
        assert_eq!(Look::at(back, 0.), Look::at(nav, 0.));
        assert_eq!(ease(nav, 1., ANIMATION), 1.);
    }
}
