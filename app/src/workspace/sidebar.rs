//! The sidebar's nav column with labels (the Full state): Bhippi's mark
//! (the app menu), Search, Mission Control, New chat (with the agent picker
//! under its chevron), then "Projects": Add project and one row per project
//! (icon tile, name, a badge counting the chats that want the user). A
//! click shows the project in the project panel (`project_panel.rs`).
//!
//! The panel's chat rows are drawn here too: rounded cards on the group's
//! guide line, sub-chats hanging off their parent as a small commit graph
//! (see [`bhippi_ui::graph`]).

use bhippi_protocol::{Chat, ChatOrigin, ChatStatus};
use bhippi_ui::kit::Ellipsis as _;
use std::time::{Duration, Instant};

use bhippi_ui::focus;
use bhippi_ui::graph::{self, Fold, RowGraph};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit;
use bhippi_ui::status::{self, Dot};
use bhippi_ui::theme::{
    ICON, ICON_SM, ICON_XS, PROJECT_TILE, RADIUS, RADIUS_SM, SIDEBAR_NAV_W, SIDEBAR_ROW_GAP,
    SIDEBAR_ROW_H, SPACE_2XS, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_CAPS, TEXT_HEADING,
    TEXT_META, TEXT_UI, Theme,
};
use bhippi_ui::{TextInput, TextInputEvent};
use gpui::{
    AnyElement, Context, Corner, FontWeight, MouseButton, Rgba, SharedString, Window, anchored,
    canvas, deferred, div, point, prelude::*, px,
};

use super::sidebar_collapsed::{Anchor, anchor_probe, attention_badge};
use super::tree::{self, TreeRow};
use super::{OpenMode, Workspace};

/// Height of a chat card's row in the project panel (the graph's rows).
pub(super) const CHAT_ROW_H: f32 = SIDEBAR_ROW_H;

/// Unselected chat names: secondary, but brighter than meta text.
fn sidebar_text(theme: &Theme) -> gpui::Rgba {
    bhippi_ui::theme::mix(theme.text_muted, theme.text, 0.45)
}

impl Workspace {
    /// The nav column with labels. `probes`: it is the layout the connector
    /// starts from (the rail is when it shows more).
    pub(super) fn render_expanded_sidebar(
        &self,
        probes: bool,
        theme: &Theme,
        _window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let query = self.search_query(cx);
        let selected = self.panel_project_id();
        let mut list = div()
            .id("project-nav")
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .gap(px(SIDEBAR_ROW_GAP))
            .overflow_y_scroll()
            .track_scroll(&self.nav_scroll)
            .px(px(SPACE_MD))
            .pb(px(SPACE_LG));
        // Rows shown, in order, and which of them have chats working: two or
        // more working projects are linked by a line drawn behind their tiles.
        let mut shown = 0usize;
        let mut working_rows: Vec<usize> = Vec::new();
        let mut rows: Vec<gpui::AnyElement> = Vec::new();
        for project in &self.projects {
            let matches = query.as_deref().map(|q| {
                self.chats
                    .iter()
                    .filter(|c| c.project_id == project.id)
                    .filter(|c| c.display_name().to_lowercase().contains(q))
                    .count()
            });
            if matches == Some(0) {
                continue;
            }
            let is_selected =
                selected.as_deref() == Some(project.id.as_str()) && self.sidebar_mode.panel_shown();
            if self.project_working(&project.id) > 0 {
                working_rows.push(shown);
            }
            shown += 1;
            rows.push(
                self.render_project_row(
                    project,
                    is_selected,
                    probes && is_selected,
                    matches,
                    theme,
                    cx,
                )
                .into_any_element(),
            );
        }
        let motion = status::motion(cx);
        list = list.children(working_link(&working_rows, motion, theme)).children(rows);
        let list_area = div()
            .relative()
            .flex_1()
            .min_h_0()
            .when(probes, |d| d.child(anchor_probe(&self.connector, Anchor::List)))
            .child(list);

        div()
            .flex()
            .flex_col()
            .flex_none()
            // Fixed width, so the rows do not reflow while the sidebar
            // animates; the frame around it clips what does not fit.
            .w(px(SIDEBAR_NAV_W))
            .h_full()
            .child(self.render_actions(theme, cx))
            .child(list_area)
    }

    /// One project in the nav column: its tile (with the attention badge),
    /// its name, and while searching how many of its chats match.
    fn render_project_row(
        &self,
        project: &bhippi_protocol::Project,
        selected: bool,
        probe: bool,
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
        self.hover_fade(row, key, !selected, theme, cx)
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
                    .when(working > 0, |tile| {
                        tile.tooltip(kit::tooltip(if working == 1 {
                            "1 chat working".to_string()
                        } else {
                            format!("{working} chats working")
                        }))
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ellipsis()
                    .text_size(px(TEXT_UI))
                    .font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                    .text_color(if selected { theme.text } else { sidebar_text(theme) })
                    .child(project.name.clone()),
            )
            .children(matches.map(|n| kit::count_pill(n, None, theme)))
            .child(
                kit::icon_button_sm(format!("project-more-{}", project.id), Icon::Ellipsis, theme)
                    .invisible()
                    .group_hover(group, |s| s.visible())
                    .tooltip(kit::tooltip("More"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.select_project(&more_id, cx);
                        this.toggle_project_menu(&more_id, cx);
                    })),
            )
            .when(probe, |r| r.child(anchor_probe(&self.connector, Anchor::Tile)))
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
                self.create_chat(&project_id, OpenMode::Replace, window, cx);
            }
            None => self.prompt_add_project(window, cx),
        }
        cx.notify();
    }

    /// The top of the nav column: the mark, Search, Mission Control, New
    /// chat, then the "Projects" heading and Add project.
    fn render_actions(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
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
            .child(gpui::img(crate::shell::art::mark_for(theme)).flex_none().size(px(22.)))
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

    /// Which agent new chats use.
    fn render_agent_menu(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let mut menu = kit::popover("agent-menu", theme)
            .shadow_none()
            .child(kit::popover_title("New chats use", theme));
        // Agents switched off for chats (Settings › Providers) are not
        // offered, except the current choice.
        let off = crate::prefs::providers_off(&self.store);
        for agent in
            self.agents.iter().filter(|a| a.id == self.default_agent || !off.contains(&a.id))
        {
            let installed = agent.install.is_some();
            let selected = agent.id == self.default_agent;
            let id = agent.id.clone();
            let note = match &agent.install {
                Some(install) => install.version.clone().unwrap_or_default(),
                None => "not installed".to_string(),
            };
            let row = kit::menu_row(
                format!("agent-{}", agent.id),
                None,
                agent.display_name.clone(),
                (!note.is_empty()).then(|| SharedString::from(note)),
                selected,
                theme,
            );
            menu = menu.child(if installed {
                row.on_click(cx.listener(move |this, _, _, cx| {
                    this.set_default_agent(&id);
                    this.agent_menu_open = false;
                    cx.notify();
                }))
            } else {
                row.cursor_default().text_color(theme.text_faint)
            });
        }
        menu
    }

    /// The confirmation under the panel's header before a project is removed.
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
                "Remove this project and its {chat_count} chat{plural} from Bhippi? Files on disk are not touched."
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
        let card = self
            .hover_fade(card, row_id, !active, theme, cx)
            // Click shows the chat; Ctrl+click opens it beside the others.
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                let mode =
                    if event.modifiers().control { OpenMode::Split } else { OpenMode::Replace };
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
            .children(guide_mark(&chat.id, dot == Dot::Working, active, motion, theme))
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
        let archived = chat.archived;
        let remove_worktree = super::worktree_ui::can_remove_worktree(chat).then(|| {
            item(format!("remove-worktree-{}", chat.id), Icon::Trash, "Remove worktree…").on_click(
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.open_remove_worktree(&worktree_id, cx);
                }),
            )
        });
        deferred(
            anchored().anchor(Corner::TopRight).offset(point(px(20.), px(24.))).child(
                kit::popover("chat-menu", theme)
                    .w(px(180.))
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.chat_menu = None;
                        cx.notify();
                    }))
                    // An archived chat (listed under "Archived with worktrees") only
                    // offers removing its worktree.
                    .when(!archived, |menu| {
                        menu.child(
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
                    .children(remove_worktree),
            ),
        )
        .with_priority(2)
    }

    /// The menu under Bhippi's mark (Settings, Updates, Keyboard shortcuts,
    /// About, Quit). Its parent must be `relative()`.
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
            deferred(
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
                        .child(
                            item("app-quit", Icon::Close, "Quit Bhippi", "Ctrl+Q")
                                .on_click(cx.listener(|_, _, _, cx| cx.quit())),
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

/// Where the project panel's guide line runs, from a chat row's left edge.
const GUIDE_X: f32 = SPACE_XS - 1. - (SPACE_LG - SPACE_2XS);
/// The selected chat's mark on the guide line, and a working chat's dash.
const GUIDE_MARK_H: f32 = 18.;
const GUIDE_DASH_H: f32 = 10.;

/// A soft green ring around a project's tile while any of its chats work,
/// breathing on the shared ~30 fps ticker (still with motion off).
fn working_ring(working: usize, motion: bool, theme: &Theme) -> Option<gpui::AnyElement> {
    (working > 0).then(|| {
        let breath = if motion {
            let phase = status::loop_phase(Duration::from_millis(1600));
            0.45 + 0.55 * (0.5 - 0.5 * (phase * std::f32::consts::TAU).cos())
        } else {
            1.
        };
        let pad = 3.;
        div()
            .absolute()
            .top(px(-pad))
            .left(px(-pad))
            .size(px(PROJECT_TILE + pad * 2.))
            .rounded(px(RADIUS + pad))
            .border_2()
            .border_color(theme.accent_green)
            .opacity(breath)
            .when(motion, |ring| ring.child(status::redraw_on_tick()))
            .into_any_element()
    })
}

/// Two or more working projects in the list: a thin green line linking their
/// tiles (behind the rows), with a bright pulse running along it, so it reads
/// as projects working together. `rows`: indices of the working rows among
/// the rows shown, in order.
fn working_link(rows: &[usize], motion: bool, theme: &Theme) -> Option<gpui::AnyElement> {
    let (&first, &last) = (rows.first()?, rows.last()?);
    if rows.len() < 2 {
        return None;
    }
    let pitch = SIDEBAR_ROW_H + SIDEBAR_ROW_GAP;
    let center = |row: usize| row as f32 * pitch + SIDEBAR_ROW_H / 2.;
    // The tile's centre: the list's side padding, the row's padding and border.
    let x = SPACE_MD + SPACE_XS + 1. + PROJECT_TILE / 2. - 1.;
    let (top, bottom) = (center(first), center(last));
    let green = theme.accent_green;
    let mut link = div()
        .absolute()
        .left(px(x))
        .top(px(top))
        .w(px(2.))
        .h(px(bottom - top))
        .child(div().absolute().inset_0().rounded(px(1.)).bg(green).opacity(0.35));
    if motion {
        let span = bottom - top;
        let dash = 14f32.min(span);
        let phase = status::loop_phase(Duration::from_millis(1800));
        let fade = (phase * std::f32::consts::PI).sin();
        link = link
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(phase * (span - dash)))
                    .w(px(2.))
                    .h(px(dash))
                    .rounded(px(1.))
                    .bg(green)
                    .opacity(0.4 + 0.6 * fade),
            )
            .child(status::redraw_on_tick());
    }
    Some(link.into_any_element())
}

/// The accent on the guide line beside a chat: a dash running down it
/// while the chat works, a short bar for the selected one.
fn guide_mark(
    chat_id: &str,
    working: bool,
    active: bool,
    motion: bool,
    theme: &Theme,
) -> Option<gpui::AnyElement> {
    let green = theme.accent_green;
    let mark = |h: f32| {
        div().absolute().left(px(GUIDE_X - 0.5)).w(px(2.)).h(px(h)).rounded(px(1.)).bg(green)
    };
    if working {
        let travel = CHAT_ROW_H - GUIDE_DASH_H;
        let dash = mark(GUIDE_DASH_H).top(px(travel / 2.));
        return Some(if motion {
            // Down the row, fading in and out at the ends, on the shared
            // ~30 fps ticker (not every display frame: see status::spinner).
            let _ = chat_id;
            let delta = status::loop_phase(Duration::from_millis(1400));
            let fade = (delta * std::f32::consts::PI).sin();
            div()
                .child(mark(GUIDE_DASH_H).top(px(delta * travel)).opacity(0.35 + 0.65 * fade))
                .child(status::redraw_on_tick())
                .into_any_element()
        } else {
            dash.into_any_element()
        });
    }
    active.then(|| mark(GUIDE_MARK_H).top(px((CHAT_ROW_H - GUIDE_MARK_H) / 2.)).into_any_element())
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
