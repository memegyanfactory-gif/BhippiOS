//! The sidebar's frame and its two states, laid out like Nexa's:
//!
//! - **Full**: the nav column with labels (`sidebar.rs`) beside the project
//!   panel (`project_panel.rs`); in Multi-chat each project's working chats
//!   sit under its row instead and the panel takes no width;
//! - **Rail**: the nav column shrinks to icons (the rail, drawn here), the
//!   panel is hidden and the bottom bar's buttons stack at the foot of the
//!   rail.
//!
//! The title bar's sidebar button and Ctrl+B (rebindable) switch between
//! the two; the panel's « goes to the rail and the rail's » back to Full.
//! (A third state, the rail beside the panel, was removed on 2026-12-10; a
//! saved `rail-panel` opens as the rail.) The widths ease over 180 ms (no
//! motion with Windows' animation effects off) and the state is remembered.
//!
//! In Full, a thin connector with rounded corners joins the selected
//! project's row to the panel's header card; it draws itself in when the
//! selection changes. Its ends are wherever the row and the card were laid
//! out this frame (probes inside them note their bounds), so it follows
//! scrolling. At rest it is still; only while a chat of the project works
//! does a light run along it (and only then is the window redrawn for it).
//!
//! The bottom bar: the machine button ("Run agents on" → This computer),
//! Settings, the version (with the update badge; opens Settings › Updates)
//! and, while the panel shows, the list-view toggle and the state filter.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use bhippi_core::app_nav::NavTarget;
use bhippi_protocol::ChatStatus;
use bhippi_ui::avatars;
use bhippi_ui::focus;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit;
use bhippi_ui::status::{self, Dot};
use bhippi_ui::theme::{
    ICON, ICON_BUTTON, RADIUS, RADIUS_LG, RADIUS_SM, RADIUS_SURFACE, RAIL_TILE, SIDEBAR_BOTTOM_H,
    SIDEBAR_NAV_W, SIDEBAR_PANEL_W, SIDEBAR_RAIL_W, SPACE_2XS, SPACE_LG, SPACE_MD, SPACE_SM,
    SPACE_XS, TEXT_CAPS, TEXT_META, TEXT_UI, Theme,
};
use gpui::{
    AnyElement, Bounds, Context, Corner, FontWeight, Pixels, SharedString, Window, anchored,
    canvas, deferred, div, point, prelude::*, px,
};

use super::Workspace;
use super::avatar_ui::PopAt;
use super::tree::ChatGroup;

/// The floating bar's width: a tile and the space round it.
const BAR_W: f32 = RAIL_TILE + 2. * SPACE_SM;
/// How long the widths take to change.
const ANIMATION: Duration = Duration::from_millis(180);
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

/// The sidebar's two states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarMode {
    /// The nav column with labels, and the project panel.
    Full,
    /// The icon rail alone.
    Rail,
}

impl SidebarMode {
    /// The other state, for the sidebar button and Ctrl+B.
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

    /// How open the nav column's labels and the project panel are (0–1).
    pub const fn openness(self) -> (f32, f32) {
        match self {
            Self::Full => (1., 1.),
            Self::Rail => (0., 0.),
        }
    }

    pub const fn panel_shown(self) -> bool {
        matches!(self, Self::Full)
    }
}

/// `from` eased towards `to`, `elapsed` into the change.
pub(super) fn ease(from: f32, to: f32, elapsed: Duration) -> f32 {
    let t = (elapsed.as_secs_f32() / ANIMATION.as_secs_f32()).clamp(0., 1.);
    from + (to - from) * bhippi_ui::graph::ease_out(t)
}

/// The nav column's width when its labels are `nav` open.
pub(super) fn nav_width(nav: f32) -> f32 {
    SIDEBAR_RAIL_W + (SIDEBAR_NAV_W - SIDEBAR_RAIL_W) * nav.clamp(0., 1.)
}

/// The whole sidebar's width.
pub(super) fn width_at(nav: f32, panel: f32) -> f32 {
    nav_width(nav) + SIDEBAR_PANEL_W * panel.clamp(0., 1.)
}

/// Where the connector's two ends were laid out this frame, in window
/// coordinates, and the nav list's visible area (a row scrolled out of it
/// gets no line).
#[derive(Default)]
pub struct ConnectorAnchors {
    pub tile: Cell<Option<Bounds<Pixels>>>,
    pub header: Cell<Option<Bounds<Pixels>>>,
    pub list: Cell<Option<Bounds<Pixels>>>,
}

impl ConnectorAnchors {
    fn clear(&self) {
        self.tile.set(None);
        self.header.set(None);
        self.list.set(None);
    }
}

/// Which end a probe notes.
#[derive(Debug, Clone, Copy)]
pub(super) enum Anchor {
    Tile,
    Header,
    List,
}

/// An invisible layer filling its parent (which must be `relative()`) that
/// notes the parent's bounds for the connector.
pub(super) fn anchor_probe(anchors: &Rc<ConnectorAnchors>, which: Anchor) -> impl IntoElement {
    let anchors = anchors.clone();
    canvas(
        move |bounds, _, _| {
            let cell = match which {
                Anchor::Tile => &anchors.tile,
                Anchor::Header => &anchors.header,
                Anchor::List => &anchors.list,
            };
            cell.set(Some(bounds));
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The bottom bar's popovers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BottomMenu {
    /// "Run agents on".
    Machine,
    /// Which chats the panel shows.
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
        self.focus_project = crate::prefs::focus_one_project(&self.store);
        self.panel_filter =
            crate::prefs::get(&self.store, FILTER_KEY).as_deref().and_then(ChatGroup::from_key);
    }

    /// How open the nav column's labels and the project panel are now.
    pub(super) fn sidebar_openness(&self, now: Instant) -> (f32, f32) {
        let (nav, panel) = self.sidebar_mode.openness();
        match self.sidebar_anim {
            Some((start, nav_from, panel_from)) => {
                let elapsed = now.saturating_duration_since(start);
                (ease(nav_from, nav, elapsed), ease(panel_from, panel, elapsed))
            }
            None => (nav, panel),
        }
    }

    /// The widths are still changing.
    pub(super) fn sidebar_animating(&self, now: Instant) -> bool {
        self.sidebar_anim
            .is_some_and(|(start, _, _)| now.saturating_duration_since(start) < ANIMATION)
    }

    /// The connector is still drawing itself in.
    pub(super) fn connector_animating(&self, now: Instant, cx: &gpui::App) -> bool {
        status::motion(cx)
            && self.connector_since.is_some_and(|t| {
                now.saturating_duration_since(t) < kit::CONNECTOR_DRAW_IN + ANIMATION
            })
    }

    /// Changes the sidebar's state, animated unless motion is off, and
    /// remembers it.
    pub fn set_sidebar_mode(&mut self, mode: SidebarMode, cx: &mut Context<Self>) {
        if mode == self.sidebar_mode {
            return;
        }
        let now = Instant::now();
        let (nav, panel) = self.sidebar_openness(now);
        let panel_returns = !self.sidebar_mode.panel_shown() && mode.panel_shown();
        self.sidebar_mode = mode;
        self.sidebar_anim = status::motion(cx).then_some((now, nav, panel));
        if panel_returns {
            self.connector_since = Some(now);
        }
        // Menus belong to one layout; they close rather than jump.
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
        self.connector_since = None;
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

    /// The project the panel shows: the chosen one, else the focused chat's,
    /// else the first.
    pub(super) fn panel_project_id(&self) -> Option<String> {
        self.panel_project
            .as_ref()
            .filter(|id| self.projects.iter().any(|p| &p.id == *id))
            .cloned()
            .or_else(|| self.focused_project_id())
            .or_else(|| self.projects.first().map(|p| p.id.clone()))
    }

    /// Shows the project in the panel (the connector draws itself to it).
    pub(super) fn show_in_panel(&mut self, project_id: &str, cx: &mut Context<Self>) {
        if self.panel_project_id().as_deref() == Some(project_id) {
            self.panel_project = Some(project_id.to_string());
            return;
        }
        self.panel_project = Some(project_id.to_string());
        self.connector_since = status::motion(cx).then(Instant::now);
        self.avatar_picker = None;
        self.refresh_panel_branch(cx);
        cx.notify();
    }

    /// Shows a project in the panel (with the bar, as its tree beside the
    /// bar) without changing the chat on screen: for its menus. A click
    /// on its tile or row is [`Self::pick_project`].
    pub(super) fn select_project(&mut self, project_id: &str, cx: &mut Context<Self>) {
        self.show_in_panel(project_id, cx);
        if !self.sidebar_mode.panel_shown() {
            // The bar stays the bar: the project's tree opens beside it.
            self.rail_tree = Some(project_id.to_string());
            self.rail_tree_closed = None;
        }
        cx.notify();
    }

    /// Reads the panel project's checked-out branch off the UI thread.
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

    fn toggle_bottom_menu(&mut self, menu: BottomMenu, cx: &mut Context<Self>) {
        let just_closed =
            self.bottom_menu_closed_at.is_some_and(|t| t.elapsed() < MENU_REOPEN_GUARD);
        self.bottom_menu =
            if self.bottom_menu == Some(menu) || just_closed { None } else { Some(menu) };
        cx.notify();
    }

    /// The smoke run: a bottom-bar popover open.
    pub fn demo_bottom_menu(&mut self, filter: bool, cx: &mut Context<Self>) {
        self.bottom_menu = Some(if filter { BottomMenu::Filter } else { BottomMenu::Machine });
        cx.notify();
    }

    /// Settings › Projects › Focus one project.
    pub fn focus_one_project(&self) -> bool {
        self.focus_project
    }

    pub fn set_focus_one_project(&mut self, on: bool, cx: &mut Context<Self>) {
        self.focus_project = on;
        let _ = crate::prefs::set(
            &self.store,
            crate::prefs::FOCUS_PROJECT_KEY,
            if on { "on" } else { "off" },
        );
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

    /// The sidebar: the nav column (labels and rail cross-fading while it
    /// animates), the project panel, the bottom bar and the connector.
    pub(super) fn render_sidebar(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        bhippi_ui::render_stats::count("sidebar");
        let (nav, panel) = self.sidebar_openness(Instant::now());
        // Multi-chat beside the labelled nav column: the working chats sit
        // under each project's row, so no panel takes width.
        let panel = if self.multi_inline(cx) { 0. } else { panel };
        self.connector.clear();
        // The connector's tile end is on whichever nav layout shows most.
        let labels_lead = nav >= 0.5;
        let full =
            (nav > 0.).then(|| {
                div()
                    .h_full()
                    .when(nav < 1., |d| d.opacity(nav))
                    .child(self.render_expanded_sidebar(labels_lead, theme, window, cx))
            });
        let rail = (nav < 1.).then(|| {
            div()
                .absolute()
                .top_0()
                .left_0()
                .h_full()
                .when(nav > 0., |d| d.opacity(1. - nav))
                .child(self.render_rail(!labels_lead, theme, window, cx))
        });
        let nav_column = div()
            .relative()
            .flex_none()
            .w(px(nav_width(nav)))
            .h_full()
            .overflow_hidden()
            .children(full)
            .children(rail);
        let panel_column = (panel > 0.).then(|| {
            div().flex_none().w(px(SIDEBAR_PANEL_W * panel)).h_full().overflow_hidden().child(
                div()
                    .h_full()
                    .when(panel < 1., |d| d.opacity(panel))
                    .child(self.render_project_panel(theme, window, cx)),
            )
        });
        let stacked = nav < 0.5 && panel < 0.5;
        // The bar's tree, pinned: a column beside the bar, as tall as the
        // working surface.
        let docked = (nav == 0. && panel == 0. && self.tree_pinned())
            .then(|| self.tree_project_id())
            .flatten()
            .and_then(|id| self.projects.iter().find(|p| p.id == id).cloned());
        let docked_w =
            if docked.is_some() { super::bar::TREE_W + super::bar::TREE_GAP } else { 0. };
        let tree_column = docked.map(|project| {
            div()
                .absolute()
                .top_0()
                .bottom(px(bhippi_ui::theme::SURFACE_GAP))
                .left(px(SIDEBAR_RAIL_W))
                .child(self.render_tree_card(&project, true, theme, window, cx))
        });

        div()
            .id("sidebar")
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(width_at(nav, panel) + docked_w))
            .h_full()
            .overflow_hidden()
            // On the window's base: the working surface's own hairline
            // separates it from the chats.
            .bg(theme.bg_sidebar)
            .child(div().flex().flex_1().min_h_0().child(nav_column).children(panel_column))
            .child(self.render_bottom_bar(stacked, panel > 0.5, theme, cx))
            .when(panel > 0., |d| d.child(self.render_connector(panel, theme, cx)))
            .children(tree_column)
    }

    /// Whether a chat of the panel's project is working.
    pub(super) fn panel_project_live(&self) -> bool {
        self.panel_project_id().is_some_and(|id| {
            self.chats.iter().any(|c| {
                c.project_id == id
                    && (matches!(c.status, ChatStatus::Running | ChatStatus::Queued)
                        || self.background_working.contains(&c.id))
            })
        })
    }

    /// Notes which chats on screen have background tasks running after
    /// their turn ended (a build, subagents): they count as working, so
    /// the project's line, ring and dots keep moving.
    pub(super) fn note_background_work(&mut self, cx: &gpui::App) {
        let working: std::collections::HashSet<String> = self
            .panes
            .iter()
            .filter(|pane| pane.view.read(cx).background_working())
            .map(|pane| pane.chat_id.clone())
            .collect();
        self.background_working = working;
    }

    /// The connector is drawn: Full, with the project panel taking width
    /// (not Multi-chat's inline lists).
    pub(super) fn connector_shown(&self, cx: &gpui::App) -> bool {
        self.sidebar_mode.panel_shown() && !self.multi_inline(cx)
    }

    /// Keeps the connector's light moving: ≈30 frames a second while its
    /// glow travels (a chat of the panel's project is working). At rest the
    /// line is still, so nothing is redrawn for it; neither while it is not
    /// drawn (the rail, Multi-chat's inline lists) or Windows' animations
    /// are off.
    pub(super) fn ensure_connector_tick(&mut self, cx: &mut Context<Self>) {
        let want = (status::motion(cx) && self.connector_shown(cx) && self.panel_project_live())
            .then_some(GLOW_TICK);
        if self.connector_tick.as_ref().map(|(every, _)| *every) == want {
            return;
        }
        self.connector_tick = want.map(|every| {
            let task = cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(every).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            });
            (every, task)
        });
    }

    /// The line from the selected project's row to the panel's header card,
    /// in the accent green: drawn in when shown, then still; while a chat of
    /// the project works, dots flow along it into the project.
    fn render_connector(&self, panel: f32, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let anchors = self.connector.clone();
        let now = Instant::now();
        let motion = status::motion(cx);
        let progress = kit::connector_progress(self.connector_since, now, motion);
        let live = self.panel_project_live();
        let t = if motion { now.saturating_duration_since(epoch()).as_secs_f32() } else { 0. };
        let (alpha, _) = connector_light(live, motion, t);
        let base = theme.accent_green;
        // While a chat of the project works, the solid line steps back and a
        // stream of dots flows along it into the project.
        let marching = live && motion;
        let line_alpha = if marching { 0.28 } else { alpha };
        let color = gpui::Rgba { a: base.a * panel * line_alpha, ..base };
        let glow_color = gpui::Rgba { a: base.a * panel, ..base };
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let (Some(tile), Some(header)) = (anchors.tile.get(), anchors.header.get()) else {
                    return;
                };
                let y = f32::from(tile.center().y);
                if let Some(list) = anchors.list.get()
                    && (y < f32::from(list.top()) || y > f32::from(list.bottom()))
                {
                    return;
                }
                let from = (f32::from(tile.right()), y);
                let to = (f32::from(header.left()), f32::from(header.center().y));
                if to.0 - from.0 < 6. {
                    return;
                }
                let mid = (from.0 + to.0) / 2.;
                let points = kit::bracket_points(from, mid, to, kit::CONNECTOR_RADIUS);
                kit::paint_connector(&points, progress, color.into(), window);
                if marching && progress >= 1. {
                    kit::paint_connector_streaks(&points, t, glow_color.into(), window);
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element()
    }

    /// The floating bar (the rail): Bhippi's mark (the app menu) in the
    /// corner, then a raised pill with Search, Mission Control and New chat,
    /// one tile per project with its number of chats, Add project and
    /// Settings. A click on a project opens its tree (`bar.rs`).
    fn render_rail(
        &self,
        probes: bool,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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
                    .child(gpui::img(crate::shell::art::mark_for(theme)).flex_none().size(px(22.))),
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
                add.child(deferred(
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
            .track_scroll(&self.rail_scroll)
            .when(probes, |d| d.child(anchor_probe(&self.connector, Anchor::List)));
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
                .when(is_selected && probes, |t| {
                    t.child(anchor_probe(&self.connector, Anchor::Tile))
                })
                // The ⋯ menu (right-click) and the icon picker it opens show
                // beside the tile.
                .when(self.project_menu_shown(&project.id, PopAt::Rail, cx), |t| {
                    t.child(self.render_project_menu(project, theme, cx))
                })
                .when(self.avatar_picker_shown(&project.id, PopAt::Rail), |t| {
                    t.child(self.render_icon_picker(project, RAIL_TILE + SPACE_SM, theme, cx))
                })
                // The project's tree, floating beside the bar.
                .when(tree_open, |t| {
                    t.child(
                        div()
                            .absolute()
                            .top(px(-SPACE_LG))
                            .left(px(RAIL_TILE + SPACE_SM + super::bar::TREE_GAP))
                            .child(
                                deferred(
                                    anchored().snap_to_window_with_margin(px(SPACE_LG)).child(
                                        self.render_tree_card(project, false, theme, window, cx),
                                    ),
                                )
                                .with_priority(1),
                            ),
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
            .h_full()
            .child(div().flex_none().pt(px(SPACE_MD)).child(logo))
            .child(div().flex_1().min_h(px(SPACE_MD)))
            .child(pill)
            .child(div().flex_1().min_h(px(SPACE_MD)))
    }

    /// The bottom bar: one row under the nav column and panel, or (rail
    /// only) a stack at the foot of the rail.
    fn render_bottom_bar(
        &self,
        stacked: bool,
        panel_shown: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let running = self
            .chats
            .iter()
            .filter(|c| matches!(c.status, ChatStatus::Running | ChatStatus::Queued))
            .count();
        let machine_open = self.bottom_menu == Some(BottomMenu::Machine);
        let filter_open = self.bottom_menu == Some(BottomMenu::Filter);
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
        let flat = self.panel_flat;
        let view_toggle = kit::icon_button(
            "sidebar-list-view",
            if flat { Icon::List } else { Icon::ListTodo },
            false,
            theme,
        )
        .tooltip(kit::tooltip(if flat { "Group chats by state" } else { "Show chats as one list" }))
        .on_click(cx.listener(move |this, _, _, cx| this.set_panel_flat(!flat, cx)));
        let filtered = self.panel_filter.is_some();
        let filter = div()
            .relative()
            .flex_none()
            .child(
                kit::icon_button("sidebar-filter", Icon::Filter, filter_open || filtered, theme)
                    .when(!filter_open, |b| {
                        b.tooltip(kit::tooltip(match self.panel_filter {
                            Some(group) => format!("Showing {}", group.label()),
                            None => "Filter chats".to_string(),
                        }))
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_bottom_menu(BottomMenu::Filter, cx)
                    })),
            )
            .when(filter_open, |d| d.child(self.render_filter_menu(theme, cx)));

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
                .child(div().flex_1())
                .when(panel_shown, |b| b.child(view_toggle).child(filter))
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

    /// Which chats the panel shows: all, or one state.
    fn render_filter_menu(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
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
        popover_above(menu)
    }
}

/// A popover opening upwards from the top-left of its parent (which must
/// be `relative()`).
fn popover_above(content: impl IntoElement) -> impl IntoElement {
    div().absolute().top_0().left_0().child(
        deferred(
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

/// The connector's redraw rate while its glow travels.
const GLOW_TICK: std::time::Duration = std::time::Duration::from_millis(33);
/// One glow cycle: it travels for `GLOW_TRAVEL`, then rests.
const GLOW_CYCLE: f32 = 3.5;
const GLOW_TRAVEL: f32 = 1.2;
/// The glow's length, as a share of the line.
const GLOW_LEN: f32 = 0.22;
/// The line's opacity at rest (still: no breathing, so no redraws).
const REST_ALPHA: f32 = 0.65;

/// When the connector's light started (shared, so it never jumps).
fn epoch() -> Instant {
    static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *EPOCH.get_or_init(Instant::now)
}

/// The connector's opacity and, while the glow travels, how far along the
/// line its head is (0–1 plus its length, so it leaves at the end), `t`
/// seconds into the light. At rest it is the same at every `t`.
pub(super) fn connector_light(live: bool, motion: bool, t: f32) -> (f32, Option<f32>) {
    if !live {
        return (REST_ALPHA, None);
    }
    if !motion {
        return (0.9, None);
    }
    let phase = t.rem_euclid(GLOW_CYCLE);
    let head = (phase < GLOW_TRAVEL).then(|| phase / GLOW_TRAVEL * (1. + GLOW_LEN));
    (0.85, head)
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
    fn the_connector_glows_while_working_and_is_still_at_rest() {
        // Still with Windows' animations off.
        assert_eq!(connector_light(true, false, 1.), (0.9, None));
        assert_eq!(connector_light(false, false, 1.).1, None);
        // Working: the glow runs from the tile end, then rests.
        assert_eq!(connector_light(true, true, 0.).1, Some(0.));
        let mid = connector_light(true, true, GLOW_TRAVEL / 2.).1.unwrap();
        assert!(mid > 0.4 && mid < 0.8);
        assert_eq!(connector_light(true, true, GLOW_TRAVEL + 0.5).1, None);
        assert_eq!(connector_light(true, true, GLOW_CYCLE).1, Some(0.));
        // At rest: the same at every moment (nothing to redraw), never gone.
        for t in [0., 1.5, 3., 6., 100.] {
            assert_eq!(connector_light(false, true, t), (REST_ALPHA, None));
        }
    }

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
        assert!(!SidebarMode::Rail.panel_shown() && SidebarMode::Full.panel_shown());
    }

    #[test]
    fn a_saved_rail_beside_the_panel_opens_as_the_rail() {
        assert_eq!(SidebarMode::from_key("rail-panel"), Some(SidebarMode::Rail));
        assert_eq!(SidebarMode::from_key("rail"), Some(SidebarMode::Rail));
        assert_eq!(SidebarMode::from_key("full"), Some(SidebarMode::Full));
    }

    #[test]
    fn the_widths_ease_between_the_states() {
        let (nav, panel) = SidebarMode::Full.openness();
        assert_eq!(width_at(nav, panel), SIDEBAR_NAV_W + SIDEBAR_PANEL_W);
        let (nav, panel) = SidebarMode::Rail.openness();
        assert_eq!(width_at(nav, panel), SIDEBAR_RAIL_W);
        assert_eq!(ease(1., 0., Duration::ZERO), 1.);
        assert_eq!(ease(1., 0., ANIMATION), 0.);
        assert_eq!(ease(1., 0., ANIMATION * 3), 0.);
        // Ease-out: more than half the way at half the time.
        let half = ease(0., 1., ANIMATION / 2);
        assert!(half > 0.75 && half < 1., "{half}");
        // A change reversed halfway starts from where the width was.
        assert_eq!(ease(0.4, 1., Duration::ZERO), 0.4);
        assert!((ease(0.4, 1., ANIMATION) - 1.).abs() < 1e-6);
    }
}
