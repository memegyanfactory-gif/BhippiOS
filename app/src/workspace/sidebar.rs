//! The labelled column, the open one of the sidebar's two looks: Bhippi's
//! mark (the app menu), Search, Mission Control, New chat (with the agent
//! picker under its chevron), then "Projects": Add project and one row per
//! project (icon tile, name, a badge counting the chats that want the user)
//! with its chats under it (`multi_panel.rs`), its archive and terminals.
//!
//! The chat rows of a project's tree (`bar.rs`) are drawn here too: rounded
//! cards on the group's guide line, sub-chats hanging off their parent as a
//! small commit graph (see [`bhippi_ui::graph`]).

use bhippi_protocol::{Chat, ChatOrigin, ChatStatus};
use bhippi_ui::kit::Ellipsis as _;
use std::time::{Duration, Instant};

use super::reorder::{ProjectDrag, ProjectGhost};
use bhippi_ui::dock_drag::{ChatDrag, DragGhost};

use bhippi_ui::focus;
use bhippi_ui::graph::{self, Fold, RowGraph};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit;
use bhippi_ui::status::{self, Dot};
use bhippi_ui::theme::{
    ICON, ICON_SM, ICON_XS, MENU_ROW_H, PROJECT_TILE, RADIUS, RADIUS_SM, SIDEBAR_ROW_GAP,
    SIDEBAR_ROW_H, SPACE_2XS, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_CAPS, TEXT_HEADING,
    TEXT_META, TEXT_UI, Theme,
};
use bhippi_ui::{TextInput, TextInputEvent};
use gpui::{
    AnyElement, Context, Corner, FontWeight, MouseButton, Rgba, SharedString, Window, anchored,
    canvas, div, point, prelude::*, px,
};

use super::avatar_ui::PopAt;
use super::sidebar_collapsed::{attention_badge, sidebar_mark};
use super::tree::{self, TreeRow};
use super::{OpenMode, Workspace};

/// Height of a chat card's row in a project's tree (the graph's rows).
pub(super) const CHAT_ROW_H: f32 = SIDEBAR_ROW_H;

/// Unselected chat names: secondary, but brighter than meta text.
pub(super) fn sidebar_text(theme: &Theme) -> gpui::Rgba {
    bhippi_ui::theme::mix(theme.text_muted, theme.text, 0.45)
}

impl Workspace {
    /// The labelled column: the rows at the top, then each project with its
    /// chats, archive and terminals under its row. While searching, only the
    /// projects and chats that match. `moving`: the sidebar is between its two
    /// looks and draws Bhippi's mark over both.
    pub(super) fn render_expanded_sidebar(
        &self,
        moving: bool,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let query = self.search_query(cx);
        let query = query.as_deref();
        let selected = self.panel_project_id();
        let mut rows: Vec<AnyElement> = Vec::new();
        for project in &self.projects {
            let matches = query.map(|q| {
                self.chats_matching(&project.id, q).count()
                    + self.archived_matches(&project.id, Some(q)).len()
            });
            if matches == Some(0) {
                continue;
            }
            let is_selected = selected.as_deref() == Some(project.id.as_str());
            rows.push(
                self.render_project_row(project, is_selected, matches, theme, cx)
                    .into_any_element(),
            );
            // "Remove project…" asks right here.
            if self.confirm_remove.as_deref() == Some(project.id.as_str()) {
                let chats = self.chats.iter().filter(|c| c.project_id == project.id).count();
                rows.push(
                    self.render_remove_confirmation(project, chats, theme, cx).into_any_element(),
                );
            }
            rows.extend(self.render_inline_chats(&project.id, query, theme, window, cx));
            // Archives remain reachable even for projects with no active chats.
            rows.extend(self.render_archived(&project.id, query, theme, cx));
            // Its terminals made from its **+** (U15.1).
            if query.is_none() {
                rows.extend(self.render_project_terminals(&project.id, theme, cx));
            }
        }
        let list = if self.projects.is_empty() {
            self.render_sidebar_start(theme, window, cx)
        } else if let Some(query) = query.filter(|_| rows.is_empty()) {
            crate::empty_states::render_with(
                crate::empty_states::EmptyKind::NoResults,
                Some(crate::empty_states::no_results_detail(query)),
                theme,
                cx.listener(|this, _, _, cx| {
                    this.search = None;
                    cx.notify();
                }),
            )
        } else {
            div()
                .id("project-nav")
                .relative()
                .flex()
                .flex_col()
                .size_full()
                .gap(px(SIDEBAR_ROW_GAP))
                .overflow_y_scroll()
                .track_scroll(&self.nav_scroll)
                .px(px(SPACE_MD))
                .pb(px(SPACE_LG))
                .children(rows)
                .into_any_element()
        };

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(self.render_actions(moving, theme, cx))
            .child(div().relative().flex().flex_col().flex_1().min_h_0().child(list))
    }

    /// One project in the labelled column: its tile (with the attention
    /// badge), its name, and while searching how many of its chats match. Its
    /// buttons (**+** and ⋯) show, and take their room, under the pointer.
    fn render_project_row(
        &self,
        project: &bhippi_protocol::Project,
        selected: bool,
        matches: Option<usize>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let key = SharedString::from(format!("nav-project-{}", project.id));
        let avatar = self.project_avatar(&project.id);
        let (count, dot) = self.project_attention(&project.id);
        let working = self.project_working(&project.id);
        let motion = status::motion(cx);
        let (select_id, menu_id, more_id) =
            (project.id.clone(), project.id.clone(), project.id.clone());
        let icon_id = project.id.clone();
        let picker_open = self.avatar_picker_shown(&project.id, PopAt::Row);
        let menu_open = self.project_menu_shown(&project.id, PopAt::Row);
        let buttons = menu_open
            || self.hover_fx.is_hovered(&key)
            || self.new_menu.as_deref() == Some(project.id.as_str());
        let branch = self.branches.get(&project.id).and_then(Option::as_deref);
        let tip = match branch {
            Some(branch) => format!("{}  ·  {branch}", project.path),
            None => project.path.clone(),
        };
        let group = key.clone();
        let row = div()
            .id(key.clone())
            .group(group.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(SPACE_MD + SPACE_2XS))
            .h(px(SIDEBAR_ROW_H))
            .pl(px(SPACE_XS))
            .pr(px(SPACE_XS))
            .rounded(px(RADIUS))
            .border_1()
            .cursor_pointer()
            .when(selected, |r| {
                r.bg(theme.bg_active)
                    .border_color(theme.window_border)
                    .child(kit::selection_marker(SIDEBAR_ROW_H, theme))
            })
            .when(!selected, |r| r.border_color(gpui::transparent_black()));
        let row = focus::tab_stop(row, theme.focus_ring);
        let drag =
            ProjectDrag { project_id: project.id.clone(), label: project.name.clone().into() };
        let (drop_id, ghost_theme, ring) = (project.id.clone(), *theme, theme.focus_ring);
        self.hover_fade(row, key, !selected, theme, cx)
            // Drag onto another project to reorder (saved).
            .on_drag(drag, move |drag, _, _, cx| {
                cx.new(|_| ProjectGhost::new(drag.label.clone(), &ghost_theme))
            })
            .drag_over::<ProjectDrag>(move |s, _, _, _| s.border_color(ring))
            .on_drop(cx.listener(move |this, drag: &ProjectDrag, _, cx| {
                this.reorder_project(&drag.project_id, &drop_id, cx);
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.pick_project(&select_id, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.select_project(&menu_id, cx);
                    this.toggle_project_menu(&menu_id, cx);
                }),
            )
            .child(
                div()
                    .id(SharedString::from(format!("nav-tile-{}", project.id)))
                    .relative()
                    .flex_none()
                    .children(working_ring(working, motion, theme))
                    .child(bhippi_ui::avatars::avatar(&avatar, PROJECT_TILE))
                    .children(attention_badge(count, dot, theme))
                    .tooltip(kit::tooltip(match working {
                        0 => "Change icon".to_string(),
                        1 => "1 chat working · click to change icon".to_string(),
                        n => format!("{n} chats working · click to change icon"),
                    }))
                    // Clicking the icon opens the icon picker beside it
                    // (pick an icon or upload an image).
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.toggle_avatar_picker(&icon_id, PopAt::Row, cx);
                    }))
                    .when(picker_open, |tile| {
                        tile.child(self.render_icon_picker(
                            project,
                            PROJECT_TILE + SPACE_SM,
                            theme,
                            cx,
                        ))
                    }),
            )
            .child(
                div()
                    .id(SharedString::from(format!("nav-name-{}", project.id)))
                    .flex_1()
                    .min_w_0()
                    .ellipsis()
                    .text_size(px(TEXT_UI))
                    .font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                    .text_color(if selected { theme.text } else { sidebar_text(theme) })
                    .tooltip(kit::tooltip(tip))
                    .child(project.name.clone()),
            )
            .children(matches.map(|n| kit::count_pill(n, None, theme)))
            .when(buttons, |row| {
                // New chat or New terminal in this project (U15.1).
                row.child(self.render_new_button(&project.id, group, theme, cx)).child(
                    div()
                        .relative()
                        .flex_none()
                        .child(
                            kit::icon_button_sm(
                                format!("project-more-{}", project.id),
                                Icon::Ellipsis,
                                theme,
                            )
                            .when(menu_open, |b| b.bg(theme.bg_active))
                            .when(!menu_open, |b| b.tooltip(kit::tooltip("More")))
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.select_project(&more_id, cx);
                                    this.toggle_project_menu(&more_id, cx);
                                },
                            )),
                        )
                        .when(menu_open, |more| {
                            more.child(self.render_project_menu(project, theme, cx))
                        }),
                )
            })
    }

    /// Remembers chats that just appeared; new sub-chats draw their branch in.
    pub(super) fn note_new_chats(&mut self, now: Instant) {
        let ids: std::collections::HashSet<String> =
            self.chats.iter().map(|c| c.id.clone()).collect();
        if let Some(known) = &self.known_chats {
            for chat in &self.chats {
                if chat.origin.is_subchat() && !known.contains(&chat.id) {
                    self.born.insert(chat.id.clone(), now);
                }
            }
        }
        self.born.retain(|_, t| now.saturating_duration_since(*t) < graph::DRAW_IN * 4);
        self.known_chats = Some(ids);
    }

    /// A turn ended: unless the user was looking at the chat, its dot goes
    /// green until it is opened.
    pub(super) fn note_turn_end(&mut self, chat_id: &str, before: ChatStatus, after: ChatStatus) {
        let was_working =
            matches!(before, ChatStatus::Running | ChatStatus::Queued | ChatStatus::Waiting);
        let finished = matches!(after, ChatStatus::Idle | ChatStatus::Done);
        let watched = self.is_chat_visible(chat_id);
        if was_working && finished && !watched {
            self.unseen.insert(chat_id.to_string());
        } else if matches!(after, ChatStatus::Running | ChatStatus::Queued) {
            self.unseen.remove(chat_id);
        }
    }

    /// Something in the graph is moving (a branch drawing in, a fold).
    pub(super) fn graph_animating(&self, now: Instant, cx: &gpui::App) -> bool {
        status::motion(cx)
            && (self.born.values().any(|t| now.saturating_duration_since(*t) < graph::DRAW_IN)
                || self.folds.values().any(|f| f.is_animating(now)))
    }

    /// Folds a parent's sub-chats away or back.
    fn toggle_fold(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        let now = Instant::now();
        let motion = status::motion(cx);
        let fold = self.folds.entry(chat_id.to_string()).or_insert_with(|| Fold::new(true, now));
        let open = !fold.open;
        if motion {
            fold.set(open, now);
        } else {
            *fold = Fold::new(open, now);
        }
        cx.notify();
    }

    /// The smoke run: fold `planet`'s sub-chats away.
    pub fn demo_fold(&mut self, planet: &str, cx: &mut Context<Self>) {
        if let Some(id) = self.chats.iter().find(|c| c.planet_name == planet).map(|c| c.id.clone())
        {
            self.folds.insert(id, Fold::new(false, Instant::now()));
        }
        cx.notify();
    }

    /// The lowercase search text, when the search box is open and not empty.
    pub(super) fn search_query(&self, cx: &gpui::App) -> Option<String> {
        let text = self.search.as_ref()?.read(cx).text().trim().to_lowercase();
        (!text.is_empty()).then_some(text)
    }

    /// Opens (or closes) the chat-title filter in the nav column.
    pub(super) fn toggle_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search.take().is_some() {
            cx.notify();
            return;
        }
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Search chats", cx);
            input.set_max_lines(1, cx);
            input
        });
        cx.subscribe(&input, |_, _, event: &TextInputEvent, cx| {
            if *event == TextInputEvent::Changed {
                cx.notify();
            }
        })
        .detach();
        input.update(cx, |input, _| input.focus(window));
        self.search = Some(input);
        cx.notify();
    }

    /// A new chat in the panel's project (or the focused chat's, or the first).
    pub fn new_chat_here(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.panel_project_id() {
            Some(project_id) => {
                self.create_chat(&project_id, self.click_mode(false), window, cx);
            }
            None => self.prompt_add_project(window, cx),
        }
        cx.notify();
    }

    /// The top of the nav column: the mark, Search, Mission Control, New
    /// chat, then the "Projects" heading and Add project.
    /// (`moving`: the mark is drawn over both looks for now, its place is kept.)
    fn render_actions(
        &self,
        moving: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let busy = self
            .chats
            .iter()
            .filter(|c| matches!(c.status, ChatStatus::Running | ChatStatus::Queued))
            .count();
        let waiting = self.chats.iter().filter(|c| c.status == ChatStatus::Waiting).count();
        let overview_on = self.is_overview();
        let menu_open = self.app_menu_open;

        let logo_row = action_box("nav-logo", menu_open, theme)
            .tooltip(kit::tooltip(concat!("Bhippi OS v", env!("CARGO_PKG_VERSION"))))
            .child(sidebar_mark(theme).when(moving, |m| m.invisible()))
            .child(
                div()
                    .flex_1()
                    .text_size(px(TEXT_HEADING))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .child("Bhippi OS"),
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_app_menu(cx)));
        let logo = div()
            .relative()
            .child(logo_row)
            .when(menu_open, |d| d.child(self.render_app_menu(theme, cx)));

        let search_row = match &self.search {
            Some(input) => div()
                .flex()
                .items_center()
                .gap(px(SPACE_MD + SPACE_2XS))
                .h(px(SIDEBAR_ROW_H))
                .px(px(SPACE_MD + SPACE_2XS))
                .rounded(px(RADIUS))
                .bg(theme.bg_hover)
                .child(icon(Icon::Search).size(px(ICON)).text_color(theme.text_muted))
                .child(div().flex_1().min_w_0().text_size(px(TEXT_UI)).child(input.clone()))
                .child(
                    kit::icon_button_sm("close-search", Icon::Close, theme).size(px(22.)).on_click(
                        cx.listener(|this, _, window, cx| this.toggle_search(window, cx)),
                    ),
                )
                .into_any_element(),
            None => {
                let row = action_row("search", Icon::Search, "Search", false, theme);
                self.hover_fade(row, "search", true, theme, cx)
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_search(window, cx)))
                    .into_any_element()
            }
        };

        let overview_row =
            action_row("overview", Icon::Grid, "Mission Control", overview_on, theme);
        let overview_row = self
            .hover_fade(overview_row, "overview", !overview_on, theme, cx)
            .when(busy > 0, |s| s.child(kit::count_pill(busy, Some(theme.accent_green), theme)))
            .when(waiting > 0, |s| s.child(kit::count_pill(waiting, Some(theme.warn), theme)))
            .on_click(cx.listener(move |this, _, _, cx| this.set_overview(!overview_on, cx)));

        // Icon-only: the agent's logo and a chevron, so "New chat" keeps
        // its whole label; the name is in the tooltip.
        let agent_tip = format!("Agent for new chats: {}", self.agent_name(&self.default_agent));
        let agent_toggle = div()
            .id("agent-picker")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(SPACE_2XS))
            .h(px(24.))
            .pl(px(SPACE_XS))
            .pr(px(SPACE_2XS))
            .rounded(px(RADIUS_SM))
            .text_color(theme.text_faint)
            .cursor_pointer()
            .hover(|s| s.bg(theme.bg_active))
            .when(self.agent_menu_open, |s| s.bg(theme.bg_active))
            .tooltip(kit::tooltip(agent_tip))
            .child(bhippi_ui::chat_view::provider_mark(&self.default_agent, ICON, theme))
            .child(
                icon(if self.agent_menu_open { Icon::ChevronUp } else { Icon::ChevronDown })
                    .size(px(ICON_XS))
                    .text_color(theme.text_faint),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.agent_menu_open = !this.agent_menu_open;
                cx.notify();
            }));
        let new_row = action_row("new-chat", Icon::Message, "New chat", false, theme);
        let new_row = self
            .hover_fade(new_row, "new-chat", true, theme, cx)
            .child(agent_toggle)
            .on_click(cx.listener(|this, _, window, cx| this.new_chat_here(window, cx)));

        let add_open = self.add_menu_open;
        let add_row = action_row("add-project", Icon::Plus, "Add project", add_open, theme);
        let add_row = self
            .hover_fade(add_row, "add-project", !add_open, theme, cx)
            .child(
                icon(if add_open { Icon::ChevronUp } else { Icon::ChevronDown })
                    .size(px(ICON_XS))
                    .text_color(theme.text_faint),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.add_menu_open = !this.add_menu_open;
                cx.notify();
            }));

        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(SIDEBAR_ROW_GAP))
            .px(px(SPACE_MD))
            .pt(px(SPACE_MD))
            .pb(px(SIDEBAR_ROW_GAP))
            .child(logo)
            .child(search_row)
            .child(overview_row)
            .child(new_row)
            .when(self.agent_menu_open, |col| col.child(self.render_agent_menu(theme, cx)))
            .child(div().flex_none().h(px(1.)).mx(px(SPACE_MD)).my(px(SPACE_SM)).bg(theme.border))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(28.))
                    .px(px(SPACE_MD + SPACE_2XS))
                    .text_size(px(TEXT_UI))
                    .text_color(theme.text_muted)
                    .child("Projects"),
            )
            .child(add_row)
            .when(add_open, |col| col.child(self.render_add_menu(theme, cx)))
    }

    /// The smoke run's hovered chat row (as if the pointer rested on it).
    pub fn demo_sidebar_hover(&mut self, planet: &str, cx: &mut Context<Self>) {
        if let Some(chat) = self.chats.iter().find(|c| c.planet_name == planet) {
            let key = SharedString::from(format!("chat-row-{}", chat.id));
            let long_ago = Instant::now() - Duration::from_secs(1);
            self.hover_fx.set(key, true, long_ago);
        }
        cx.notify();
    }

    /// The smoke run: the labelled column while searching for a chat, asking
    /// before it removes the first project, or with a chat's menu open.
    pub fn demo_labelled(&mut self, show: &str, window: &mut Window, cx: &mut Context<Self>) {
        let first = self.projects.first().map(|p| p.id.clone());
        match show {
            "sidebar-search" => {
                self.toggle_search(window, cx);
                if let Some(search) = &self.search {
                    search.update(cx, |input, cx| input.set_text("ea", cx));
                }
            }
            "sidebar-remove" => self.confirm_remove = first,
            _ => self.chat_menu = self.focused_chat_id(),
        }
        cx.notify();
    }

    /// The smoke run: the Add project menu (`add`) or the Bhippi OS menu, open.
    pub fn demo_sidebar_menu(&mut self, add: bool, cx: &mut Context<Self>) {
        if add {
            self.add_menu_open = true;
        } else {
            self.app_menu_open = true;
        }
        cx.notify();
    }

    /// Under Add project: an existing folder, or a new one in the Projects folder.
    pub(super) fn render_add_menu(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let item = |id: &'static str, glyph: Icon, label: &'static str, detail: &'static str| {
            kit::menu_row(
                id,
                Some(glyph),
                label,
                (!detail.is_empty()).then(|| SharedString::from(detail)),
                false,
                theme,
            )
        };
        kit::popover("add-menu", theme)
            .shadow_none()
            .child(item("add-open-folder", Icon::Folder, "Open folder…", "existing").on_click(
                cx.listener(|this, _, window, cx| {
                    this.add_menu_open = false;
                    this.prompt_add_project(window, cx);
                }),
            ))
            .child(
                item("add-new-project", Icon::Plus, "New project…", "in Projects folder").on_click(
                    cx.listener(|this, _, _, cx| {
                        this.add_menu_open = false;
                        cx.emit(super::WorkspaceEvent::NewProject);
                        cx.notify();
                    }),
                ),
            )
    }

    /// Which agent new chats use: a logo each in one strip, the chosen one
    /// raised; its name and version are in the tooltip.
    fn render_agent_menu(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        // Agents switched off for chats (Settings › Providers) are not
        // offered, except the current choice.
        let off = crate::prefs::providers_off(&self.store);
        let agents: Vec<_> = self
            .agents
            .iter()
            .filter(|a| a.id == self.default_agent || !off.contains(&a.id))
            .collect();
        let in_a_row = logos_in_a_row(agents.len());
        let rows = agents.chunks(in_a_row).map(|row| {
            let free = in_a_row - row.len();
            div()
                .flex()
                .gap(px(SPACE_2XS))
                .children(row.iter().map(|agent| self.agent_tile(agent, theme, cx)))
                // As wide as a tile, whose border counts.
                .children((0..free).map(|_| div().flex_1().px(px(1.))))
        });
        div()
            .id("agent-menu")
            .occlude()
            .flex()
            .flex_col()
            .gap(px(SPACE_2XS))
            .p(px(SPACE_2XS))
            .rounded(px(RADIUS))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .children(rows)
    }

    /// One agent of the strip. One that is not installed is dimmed and opens
    /// its page in Settings.
    fn agent_tile(
        &self,
        agent: &bhippi_core::AgentInfo,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let chosen = agent.id == self.default_agent;
        let installed = agent.install.is_some();
        let version = agent.install.as_ref().and_then(|i| version_number(i.version.as_deref()?));
        let tip = agent_tip(&agent.display_name, version, installed, chosen);
        let id = agent.id.clone();
        let hover_bg = theme.bg_hover;
        let tile = div().id(SharedString::from(format!("agent-{}", agent.id)));
        focus::tab_stop(tile, theme.focus_ring)
            .flex()
            .flex_1()
            .items_center()
            .justify_center()
            .h(px(MENU_ROW_H))
            .rounded(px(RADIUS_SM))
            .cursor_pointer()
            .when(chosen, |d| d.bg(theme.bg_active).border_color(theme.window_border))
            .when(!chosen, |d| d.hover(move |s| s.bg(hover_bg)))
            .tooltip(kit::tooltip(tip))
            .child(
                div()
                    .when(!installed, |d| d.opacity(0.35))
                    .child(bhippi_ui::chat_view::provider_mark(&agent.id, AGENT_LOGO, theme)),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if installed {
                    this.set_default_agent(&id);
                } else {
                    this.agent_menu_open = false;
                    cx.emit(super::WorkspaceEvent::OpenProviderPage(id.clone()));
                }
                cx.notify();
            }))
    }

    /// The question before a project is removed, under its row or its tree's
    /// header.
    pub(super) fn render_remove_confirmation(
        &self,
        project: &bhippi_protocol::Project,
        chat_count: usize,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let project_id = project.id.clone();
        let plural = if chat_count == 1 { "" } else { "s" };

        kit::card(theme)
            .mt(px(SPACE_MD))
            .p(px(SPACE_MD))
            .text_size(px(TEXT_META))
            .child(div().text_color(theme.text_muted).child(format!(
                "Take this project and its {chat_count} chat{plural} off the list? Nothing is deleted: add the folder again and they all come back."
            )))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(SPACE_SM))
                    .mt(px(SPACE_MD))
                    .child(
                        small_button(format!("cancel-remove-{}", project.id), "Cancel", theme.text, theme)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.confirm_remove = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        small_button(
                            format!("confirm-remove-{}", project.id),
                            "Remove",
                            theme.danger,
                            theme,
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.remove_project(&project_id, window, cx);
                            cx.notify();
                        })),
                    ),
            )
    }

    /// Rows of whole chat trees as cards on the graph; folded parents keep
    /// their sub-chats out of sight.
    pub(super) fn render_tree_rows(
        &self,
        rows: &[TreeRow<'_>],
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let now = Instant::now();
        let rows = tree::visible(rows, |id| {
            self.folds.get(id).is_none_or(|f| f.open || f.is_animating(now))
        });
        let depths: Vec<usize> = rows.iter().map(|r| r.depth).collect();
        let graphs = graph::layout(&depths);
        let live = tree::live_trees(&rows, |c| self.chat_dot(c));
        let ctx = TreeCtx { rows: &rows, graphs: &graphs, live: &live, now };
        self.tree_range(&ctx, 0, rows.len(), theme, window, cx).0
    }

    /// Rows `start..end` (whole subtrees), with each parent's sub-chats in
    /// a box that folds by height. Returns the elements and their height.
    fn tree_range(
        &self,
        ctx: &TreeCtx<'_, '_>,
        start: usize,
        end: usize,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> (Vec<AnyElement>, f32) {
        let mut out = Vec::new();
        let mut height = 0.;
        let mut i = start;
        while i < end {
            let row = ctx.rows[i];
            let mut next = i + 1;
            while next < end && ctx.rows[next].depth > row.depth {
                next += 1;
            }
            out.push(self.render_chat_row(ctx, i, theme, window, cx).into_any_element());
            height += CHAT_ROW_H;
            if next > i + 1 {
                let (kids, natural) = self.tree_range(ctx, i + 1, next, theme, window, cx);
                let open = self.folds.get(&row.chat.id).map_or(1., |f| f.value(ctx.now));
                let shown = natural * open;
                out.push(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .h(px(shown))
                        .overflow_hidden()
                        .when(open < 1., |d| d.opacity(0.35 + 0.65 * open))
                        .children(kids)
                        .into_any_element(),
                );
                height += shown;
            }
            i = next;
        }
        (out, height)
    }

    /// One chat: a rounded card with its title and state (dot, a spinner
    /// while working, a warning when it failed); sub-chats hang off their
    /// parent's rail to the card's left.
    fn render_chat_row(
        &self,
        ctx: &TreeCtx<'_, '_>,
        ix: usize,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let row = ctx.rows[ix];
        let chat = row.chat;
        let row_graph: RowGraph = ctx.graphs[ix].clone();
        let (open, focused) = self.open_chats();
        let on_screen = open.contains(&chat.id);
        let active = focused.as_deref() == Some(chat.id.as_str()) && !self.mission_focused();
        let menu_open = self.chat_menu.as_deref() == Some(chat.id.as_str());
        let group: SharedString = format!("chat-{}", chat.id).into();
        let id_for_select = chat.id.clone();
        let id_for_menu = chat.id.clone();
        let id_for_context = chat.id.clone();
        let id_for_fold = chat.id.clone();
        let dot = self.chat_dot(chat);
        let in_tree = row.depth > 0 || row.children > 0;
        let motion = status::motion(cx);
        // A new sub-chat's branch draws itself in; its dot follows.
        let grow = graph::draw_in(self.born.get(&chat.id).copied(), ctx.now, motion);
        let line =
            if ctx.live[ix] { Rgba { a: 0.85, ..theme.accent_green } } else { theme.graph_line };
        let folded = row.children > 0 && self.folds.get(&chat.id).is_some_and(|f| !f.open);

        let more = div()
            .relative()
            .flex_none()
            .child(
                kit::icon_button_sm(format!("chat-more-{}", chat.id), Icon::Ellipsis, theme)
                    .size(px(20.))
                    .when(!menu_open, |b| b.invisible().group_hover(group.clone(), |s| s.visible()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.chat_menu = if this.chat_menu.as_deref() == Some(id_for_menu.as_str())
                        {
                            None
                        } else {
                            Some(id_for_menu.clone())
                        };
                        cx.notify();
                    })),
            )
            .when(menu_open, |more| more.child(self.render_chat_menu(chat, theme, cx)));

        // A parent's fold toggle: a chevron, with the count while folded.
        let fold_toggle = (row.children > 0).then(|| {
            let hover = theme.bg_active;
            div()
                .id(SharedString::from(format!("fold-{}", chat.id)))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(SPACE_2XS))
                .h(px(20.))
                .px(px(SPACE_XS))
                .rounded(px(RADIUS_SM))
                .text_size(px(TEXT_CAPS))
                .text_color(theme.text_faint)
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .tooltip(kit::tooltip(if folded { "Show sub-chats" } else { "Hide sub-chats" }))
                .when(folded, |d| d.child(format!("{}", row.descendants)))
                .child(
                    icon(if folded { Icon::ChevronRight } else { Icon::ChevronDown })
                        .size(px(ICON_XS))
                        .text_color(theme.text_faint),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_fold(&id_for_fold, cx);
                }))
        });

        let lines = (row_graph.branch || row_graph.rail_down || !row_graph.through.is_empty())
            .then(|| {
                canvas(
                    |_, _, _| {},
                    move |bounds, (), window, _| {
                        graph::paint_row(&row_graph, bounds, line, |_| line, grow, window);
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full()
            });
        let dot_size = 2. * graph::DOT_R;
        let node = in_tree.then(|| {
            div()
                .absolute()
                .left(px(graph::lane_x(row.depth) - graph::DOT_R))
                .top(px(CHAT_ROW_H / 2. - graph::DOT_R))
                .when(grow < 1., |d| d.opacity(((grow - 0.6) / 0.4).clamp(0., 1.)))
                .child(status::dot(dot, dot_size, true, theme, window, cx))
        });
        // The card starts just past the row's own node.
        let card_left = if in_tree { graph::gutter(row.depth) - SPACE_XS } else { 0. };

        // The state at the card's right: a dot, plus a spinner while it
        // works or a warning when it failed.
        let state = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(SPACE_SM))
            .when(dot != Dot::Idle, |d| d.child(kit::status_dot(dot, theme, window, cx)))
            .when(dot == Dot::Working, |d| d.child(spinner(&chat.id, theme.text_muted, motion)))
            .when(dot == Dot::Failed, |d| {
                d.child(icon(Icon::AlertTriangle).size(px(ICON_SM - 1.)).text_color(theme.danger))
            });

        let row_id = SharedString::from(format!("chat-row-{}", chat.id));
        let card = div()
            .id(row_id.clone())
            .group(group.clone())
            .relative()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(SPACE_SM))
            .h(px(CHAT_ROW_H - 2.))
            .ml(px(card_left))
            .pl(px(SPACE_MD + SPACE_2XS))
            .pr(px(SPACE_SM))
            .rounded(px(RADIUS))
            .border_1()
            .cursor_pointer()
            .text_size(px(TEXT_UI))
            // Only the selected chat has a fill at rest; chats open in other
            // panes get brighter text instead.
            .when(active, |s| s.bg(theme.bg_active).border_color(theme.window_border))
            .when(!active, |s| s.border_color(gpui::transparent_black()));
        let card = focus::tab_stop(card, theme.focus_ring);
        let drag = ChatDrag::new(chat.id.clone(), chat.display_name().to_string(), false);
        let (drop_id, ghost_theme, ring) = (chat.id.clone(), *theme, theme.focus_ring);
        let card = self
            .hover_fade(card, row_id, !active, theme, cx)
            // Drag onto a pane to dock it there, or onto another chat of
            // the project to reorder (saved).
            .on_drag(drag, move |drag, _, _, cx| {
                cx.new(|_| DragGhost::new(drag.label.clone(), &ghost_theme))
            })
            .drag_over::<ChatDrag>(move |s, _, _, _| s.border_color(ring))
            .on_drop(cx.listener(move |this, drag: &ChatDrag, _, cx| {
                this.reorder_chat(drag.chat_id.as_ref(), &drop_id, cx);
            }))
            // Click shows the chat; Ctrl+click (or Multi-chat) opens it
            // beside the others.
            // Right-click: the chat's menu.
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.chat_menu = Some(id_for_context.clone());
                    cx.notify();
                }),
            )
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                let mode = this.click_mode(event.modifiers().control);
                this.chat_menu = None;
                this.open_chat(&id_for_select, mode, window, cx);
                cx.notify();
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ellipsis()
                    .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                    .text_color(if active || on_screen { theme.text } else { sidebar_text(theme) })
                    .child(chat.display_name().to_string()),
            )
            // Chats the Orchestrator started say so.
            .when(chat.origin == ChatOrigin::Orchestrator, |row| {
                row.child(
                    div()
                        .id(SharedString::from(format!("from-orchestrator-{}", chat.id)))
                        .flex_none()
                        .tooltip(kit::tooltip("Started by the Orchestrator"))
                        .child(icon(Icon::Agent).size(px(ICON_XS)).text_color(theme.text_faint)),
                )
            })
            .children(fold_toggle)
            .child(more)
            .child(state);

        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(px(CHAT_ROW_H))
            .children(guide_mark(dot == Dot::Working, active, motion, theme))
            .children(lines)
            .children(node)
            .child(card)
    }

    /// The "⋯" menu of a chat row.
    pub(super) fn render_chat_menu(
        &self,
        chat: &Chat,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let item = |id: String, glyph: Icon, label: &'static str| {
            kit::menu_row(id, Some(glyph), label, None, false, theme)
        };
        let (split_id, archive_id, handoff_id, worktree_id, sub_id) =
            (chat.id.clone(), chat.id.clone(), chat.id.clone(), chat.id.clone(), chat.id.clone());
        let delete_id = chat.id.clone();
        // For good, with its history and files; the dialog asks first.
        let delete = item(format!("delete-chat-{}", chat.id), Icon::Trash, "Delete…").on_click(
            cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.open_delete_chat(&delete_id, cx);
            }),
        );
        let archived = chat.archived;
        // Stop: only while the chat works or waits for an answer.
        let (stop_id, rename_id) = (chat.id.clone(), chat.id.clone());
        let stop =
            matches!(chat.status, ChatStatus::Running | ChatStatus::Queued | ChatStatus::Waiting)
                .then(|| {
                    item(format!("stop-chat-{}", chat.id), Icon::Stop, "Stop").on_click(
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.chat_menu = None;
                            this.core.interrupt(&stop_id);
                            cx.notify();
                        }),
                    )
                });
        // Rename: the chat comes forward with its name ready to type over.
        let rename = item(format!("rename-chat-{}", chat.id), Icon::Pencil, "Rename").on_click(
            cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.chat_menu = None;
                this.open_chat(&rename_id, this.click_mode(false), window, cx);
                if let Some(view) = this.chat_view(&rename_id).cloned() {
                    view.update(cx, |view, cx| view.begin_rename(window, cx));
                }
                cx.notify();
            }),
        );
        // Keep on top: first in its project, and never archived by itself.
        let (pin_id, pinned) = (chat.id.clone(), chat.pinned);
        let pin = kit::menu_row(
            format!("pin-chat-{}", chat.id),
            Some(Icon::ArrowUp),
            "Keep on top",
            pinned.then(|| SharedString::from("On")),
            pinned,
            theme,
        )
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.chat_menu = None;
            if this.with_store(|store| store.set_chat_pinned(&pin_id, !pinned)).is_some() {
                this.reload(window, cx);
            }
            cx.notify();
        }));
        // Switch provider: the chat comes forward with its model picker open.
        let switch_id = chat.id.clone();
        let switch = item(format!("switch-chat-{}", chat.id), Icon::Switch, "Switch provider…")
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.chat_menu = None;
                this.open_chat(&switch_id, this.click_mode(false), window, cx);
                if let Some(view) = this.chat_view(&switch_id).cloned() {
                    view.update(cx, |view, cx| view.open_model_picker(window, cx));
                }
                cx.notify();
            }));
        let remove_worktree = super::worktree_ui::can_remove_worktree(chat).then(|| {
            item(format!("remove-worktree-{}", chat.id), Icon::Trash, "Remove worktree…").on_click(
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.open_remove_worktree(&worktree_id, cx);
                }),
            )
        });
        bhippi_ui::layer(
            anchored().anchor(Corner::TopRight).offset(point(px(20.), px(24.))).child(
                kit::popover("chat-menu", theme)
                    .w(px(180.))
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.chat_menu = None;
                        cx.notify();
                    }))
                    // An archived chat (listed under "Archived") only
                    // offers removing its worktree and deleting it.
                    .when(!archived, |menu| {
                        menu.children(stop)
                            .child(rename)
                            .child(pin)
                            .child(switch)
                            .child(kit::menu_separator(theme))
                            .child(
                                item(format!("split-{}", chat.id), Icon::Columns, "Open beside")
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.chat_menu = None;
                                        this.open_chat(&split_id, OpenMode::Split, window, cx);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                item(format!("subchat-{}", chat.id), Icon::Branch, "New sub-chat…")
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.open_subchat(&sub_id, "", window, cx);
                                    })),
                            )
                            .child(
                                item(format!("handoff-{}", chat.id), Icon::Switch, "Hand off…")
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.open_handoff(&handoff_id, window, cx);
                                    })),
                            )
                            .child(
                                item(format!("archive-{}", chat.id), Icon::Archive, "Archive")
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        // The row's own click handler must not also open the chat being archived.
                                        cx.stop_propagation();
                                        this.chat_menu = None;
                                        this.archive_chat(&archive_id, window, cx);
                                        cx.notify();
                                    })),
                            )
                    })
                    .when(!archived || remove_worktree.is_some(), |menu| {
                        menu.children(remove_worktree).child(kit::menu_separator(theme))
                    })
                    .child(delete),
            ),
        )
        .with_priority(2)
    }

    /// The menu under Bhippi's mark (Settings, Updates, Keyboard shortcuts,
    /// About, Reset layout, Quit). Its parent must be `relative()`.
    pub(super) fn render_app_menu(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        use bhippi_core::app_nav::NavTarget;
        let item = |id: &'static str, glyph: Icon, label: &'static str, keys: &'static str| {
            kit::menu_row(
                id,
                Some(glyph),
                label,
                (!keys.is_empty()).then(|| SharedString::from(keys)),
                false,
                theme,
            )
        };
        let settings = |id: &'static str, glyph: Icon, label: &'static str, keys, page: &str| {
            let page = page.to_string();
            item(id, glyph, label, keys).on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.app_menu_open = false;
                let target = NavTarget::Settings(Some(page.clone()));
                cx.emit(super::WorkspaceEvent::Navigate(target));
                cx.notify();
            }))
        };
        div().absolute().top(px(SIDEBAR_ROW_H + SPACE_XS)).left_0().child(
            bhippi_ui::layer(
                anchored().snap_to_window_with_margin(px(SPACE_MD)).child(
                    kit::popover("app-menu", theme)
                        .w(px(240.))
                        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                            this.app_menu_open = false;
                            this.app_menu_closed_at = Some(Instant::now());
                            cx.notify();
                        }))
                        .child(settings(
                            "app-settings",
                            Icon::Settings,
                            "Settings…",
                            "Ctrl+,",
                            "General",
                        ))
                        .child(settings("app-updates", Icon::Refresh, "Updates", "", "Updates"))
                        .child(settings(
                            "app-keyboard",
                            Icon::List,
                            "Keyboard shortcuts",
                            "",
                            "Keyboard",
                        ))
                        .child(settings("app-about", Icon::Info, "About Bhippi OS", "", "About"))
                        .child(kit::menu_separator(theme))
                        .child(item("app-reset-layout", Icon::Grid, "Reset layout", "").on_click(
                            cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.app_menu_open = false;
                                this.reset_layout(window, cx);
                            }),
                        ))
                        .child(
                            item("app-quit", Icon::Close, "Quit Bhippi", "Ctrl+Q")
                                .on_click(cx.listener(|_, _, _, cx| crate::shell::keys::quit(cx))),
                        ),
                ),
            )
            .with_priority(2),
        )
    }
}

/// What one row of the chat graph needs from the whole tree.
struct TreeCtx<'r, 'c> {
    rows: &'r [TreeRow<'c>],
    graphs: &'r [RowGraph],
    /// Whether each row's tree has a chat working (its lines go green).
    live: &'r [bool],
    now: Instant,
}

/// The dot for `dot` everywhere outside the graph (idle as a hollow ring).
pub(super) fn status_dot(
    dot: Dot,
    theme: &Theme,
    window: &Window,
    cx: &mut gpui::App,
) -> AnyElement {
    status::dot(dot, 7., true, theme, window, cx)
}

/// A small spinner; it turns only while `spinning` (animation costs frames).
fn spinner(id: &str, color: Rgba, spinning: bool) -> AnyElement {
    bhippi_ui::status::spinner(format!("sidebar-spin-{id}"), ICON_SM - 2., color, spinning)
}

/// The box of a nav row: 36 px, 8 px corners, the lit fill when `selected`.
fn action_box(id: &'static str, selected: bool, theme: &Theme) -> gpui::Stateful<gpui::Div> {
    let row = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(SPACE_MD + SPACE_2XS))
        .h(px(SIDEBAR_ROW_H))
        .px(px(SPACE_MD + SPACE_2XS))
        .rounded(px(RADIUS))
        .border_1()
        .text_size(px(TEXT_UI))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .when(selected, |s| s.bg(theme.bg_active).border_color(theme.window_border))
        .when(!selected, |s| s.border_color(gpui::transparent_black()));
    focus::tab_stop(row, theme.focus_ring)
}

/// A nav row: icon and label (callers add trailing marks). Reachable with Tab.
fn action_row(
    id: &'static str,
    glyph: Icon,
    label: &'static str,
    selected: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    action_box(id, selected, theme)
        .text_color(if selected { theme.text } else { sidebar_text(theme) })
        .child(icon(glyph).size(px(ICON)).text_color(theme.text_muted))
        .child(div().flex_1().min_w_0().ellipsis().child(label))
}

impl Workspace {
    /// Gives `row` a hover background that fades in and out (unless it is
    /// already highlighted).
    pub(super) fn hover_fade(
        &self,
        row: gpui::Stateful<gpui::Div>,
        key: impl Into<SharedString>,
        enabled: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let key: SharedString = key.into();
        let tint = self.hover_fx.tint(&key, theme.bg_hover, Instant::now());
        // The hover is tracked even while the row has its own fill (selected),
        // so a pointer that left meanwhile does not leave a stale highlight.
        row.when(enabled && tint.a > 0., |row| row.bg(tint)).on_hover(cx.listener(
            move |this, hovered: &bool, _, cx| {
                this.hover_fx.set(key.clone(), *hovered, Instant::now());
                cx.notify();
            },
        ))
    }
}

/// A provider's logo in the strip under New chat.
const AGENT_LOGO: f32 = 18.;
/// The most logos the open sidebar shows beside each other.
const LOGOS_IN_A_ROW: usize = 5;

/// All logos in one row while they fit, else in rows of about the same length.
fn logos_in_a_row(agents: usize) -> usize {
    agents.div_ceil(agents.div_ceil(LOGOS_IN_A_ROW).max(1)).max(1)
}

/// The number in what an agent's CLI says of itself: "2.1.358 (Claude Code)",
/// "codex-cli 0.180.0", "opencode v2.6.7".
fn version_number(said: &str) -> Option<&str> {
    said.split_whitespace()
        .map(|word| word.trim_start_matches('v'))
        .find(|word| word.starts_with(|c: char| c.is_ascii_digit()) && word.contains('.'))
}

/// What a logo of the strip says under the pointer.
fn agent_tip(name: &str, version: Option<&str>, installed: bool, chosen: bool) -> String {
    let version = version.map(|v| format!(" · {v}")).unwrap_or_default();
    match (installed, chosen) {
        (true, true) => format!("New chats use {name}{version}"),
        (true, false) => format!("Use {name} for new chats{version}"),
        (false, _) => format!("{name} is not installed · open its settings"),
    }
}

/// Where the tree's guide line runs, from a chat row's left edge.
const GUIDE_X: f32 = SPACE_XS - 1. - (SPACE_LG - SPACE_2XS);
/// The selected chat's mark on the guide line.
const GUIDE_MARK_H: f32 = 18.;

/// A soft aurora round a project's tile while any of its chats work
/// (`aurora.rs`; still with motion off).
fn working_ring(working: usize, motion: bool, theme: &Theme) -> Option<gpui::AnyElement> {
    (working > 0).then(|| super::aurora::aurora_ring(PROJECT_TILE, RADIUS, motion, theme))
}

/// The accent on the guide line beside a chat: a soft aurora flowing down
/// it while the chat works, a short bar for the selected one.
fn guide_mark(
    working: bool,
    active: bool,
    motion: bool,
    theme: &Theme,
) -> Option<gpui::AnyElement> {
    if working {
        return Some(super::aurora::aurora_v(GUIDE_X + 0.5, 0., CHAT_ROW_H, 3., motion, theme));
    }
    let green = theme.accent_green;
    active.then(|| {
        div()
            .absolute()
            .left(px(GUIDE_X - 0.5))
            .w(px(2.))
            .h(px(GUIDE_MARK_H))
            .rounded(px(1.))
            .bg(green)
            .top(px((CHAT_ROW_H - GUIDE_MARK_H) / 2.))
            .into_any_element()
    })
}

fn small_button(
    id: impl Into<SharedString>,
    label: &'static str,
    color: Rgba,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let hover_bg = theme.bg_hover;
    div()
        .id(id.into())
        .flex()
        .items_center()
        .h(px(24.))
        .px(px(SPACE_MD))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(theme.border)
        .text_color(color)
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .child(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_logos_share_their_rows_evenly() {
        let rows = [0, 1, 4, 5, 6, 7, 10, 11].map(logos_in_a_row);
        assert_eq!(rows, [1, 1, 4, 5, 3, 4, 5, 4]);
    }

    #[test]
    fn a_logos_tooltip_says_the_name_and_only_the_number_of_the_version() {
        for (said, number) in [
            ("2.1.358 (Claude Code)", Some("2.1.358")),
            ("codex-cli 0.180.0", Some("0.180.0")),
            ("opencode v2.6.7", Some("2.6.7")),
            ("1.6.4", Some("1.6.4")),
            ("unknown", None),
        ] {
            assert_eq!(version_number(said), number, "{said}");
        }
        let tip = |version, installed, chosen| agent_tip("Codex", version, installed, chosen);
        assert_eq!(tip(Some("0.180.0"), true, true), "New chats use Codex · 0.180.0");
        assert_eq!(tip(Some("0.180.0"), true, false), "Use Codex for new chats · 0.180.0");
        assert_eq!(tip(None, true, false), "Use Codex for new chats");
        assert_eq!(tip(None, false, false), "Codex is not installed · open its settings");
    }
}
