//! Sidebar: New / Search / Mission Control, projects with their chats, the
//! agent picker (under New's chevron) and the version row. Chats with
//! sub-chats show as a small commit graph (see [`bhippi_ui::graph`]); the
//! project rail (avatars) sits at the far left when it is on.

use bhippi_protocol::{Chat, ChatOrigin, ChatStatus, Project};
use std::time::Instant;

use bhippi_ui::focus;
use bhippi_ui::graph::{self, Fold, RowGraph};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::status::{self, Dot};
use bhippi_ui::theme::{RADIUS, RADIUS_SM, Theme};
use bhippi_ui::{TextInput, TextInputEvent};
use gpui::{
    AnyElement, Context, Corner, FontWeight, MouseButton, Rgba, SharedString, Window, anchored,
    canvas, deferred, div, point, prelude::*, px,
};

use super::tree::{self, TreeRow};
use super::{OpenMode, Workspace};

/// Width of the sidebar's own column (projects and chats).
pub(super) const SIDEBAR_WIDTH: f32 = 288.;
/// Height of a chat row in the sidebar.
const CHAT_ROW_H: f32 = 32.;

/// Unselected chat names: secondary, but brighter than meta text.
fn sidebar_text(theme: &Theme) -> gpui::Rgba {
    bhippi_ui::theme::mix(theme.text_muted, theme.text, 0.45)
}

impl Workspace {
    /// The whole sidebar's width: the column, plus the rail when it is on.
    pub(super) fn sidebar_width(&self) -> f32 {
        if self.rail { SIDEBAR_WIDTH + super::avatar_ui::RAIL_W } else { SIDEBAR_WIDTH }
    }

    pub(super) fn render_sidebar(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let query = self.search_query(cx);
        let mut nav = div()
            .id("project-nav")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.nav_scroll)
            .px_2()
            .pb_3();

        if self.projects.is_empty() {
            let hover = theme.bg_hover;
            let button = |id: &'static str, glyph: Icon, label: &'static str| {
                div()
                    .id(id)
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_1p5()
                    .rounded(px(6.))
                    .bg(theme.bg_raised)
                    .border_1()
                    .border_color(theme.border)
                    .text_size(px(13.))
                    .text_color(theme.text)
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .child(icon(glyph).size(px(15.)).text_color(theme.text_muted))
                    .child(label)
            };
            nav = nav.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .mx_1()
                    .mt_4()
                    .p_3()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child("No projects yet"),
                    )
                    .child(div().text_size(px(12.)).text_color(theme.text_muted).child(
                        "A project is a folder the agents work in. Add one you already have, \
                         or start a new one in your Projects folder.",
                    ))
                    .child(button("empty-add-project", Icon::Folder, "Open folder…").on_click(
                        cx.listener(|this, _, window, cx| this.prompt_add_project(window, cx)),
                    ))
                    .child(button("empty-new-project", Icon::Plus, "New project…").on_click(
                        cx.listener(|_, _, _, cx| cx.emit(super::WorkspaceEvent::NewProject)),
                    )),
            );
        }
        for (ix, project) in self.projects.iter().enumerate() {
            nav = nav.children(self.render_project(
                project,
                ix == 0,
                query.as_deref(),
                theme,
                window,
                cx,
            ));
        }

        let column = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(self.render_actions(theme, cx))
            .child(nav)
            .child(self.render_account_row(theme, cx));
        div()
            .flex()
            .flex_none()
            .w(px(self.sidebar_width()))
            .h_full()
            .bg(theme.bg_sidebar)
            .rounded_bl(px(self.frame_radius))
            .border_r_1()
            .border_color(theme.border)
            .when(self.rail && !self.projects.is_empty(), |bar| {
                bar.child(self.render_rail(theme, window, cx))
            })
            .child(column)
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
        let watched = !self.overview && self.panes.iter().any(|p| p.chat_id == chat_id);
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
    fn search_query(&self, cx: &gpui::App) -> Option<String> {
        let text = self.search.as_ref()?.read(cx).text().trim().to_lowercase();
        (!text.is_empty()).then_some(text)
    }

    /// Opens (or closes) the chat-title filter above the projects.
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

    /// A new chat in the focused chat's project (or the first project).
    pub fn new_chat_here(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let project = self
            .focused_chat_id()
            .and_then(|id| self.chats.iter().find(|c| c.id == id).map(|c| c.project_id.clone()))
            .or_else(|| self.projects.first().map(|p| p.id.clone()));
        match project {
            Some(project_id) => {
                self.create_chat(&project_id, OpenMode::Replace, window, cx);
            }
            None => self.prompt_add_project(window, cx),
        }
        cx.notify();
    }

    fn render_actions(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self
            .chats
            .iter()
            .filter(|c| matches!(c.status, ChatStatus::Running | ChatStatus::Queued))
            .count();
        let waiting = self.chats.iter().filter(|c| c.status == ChatStatus::Waiting).count();
        let overview_on = self.overview;

        let agent_toggle = div()
            .id("agent-picker")
            .group("agent-picker")
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .h(px(26.))
            .pl_2()
            .pr_1()
            .rounded(px(6.))
            .text_size(px(12.))
            .text_color(theme.text_faint)
            .cursor_pointer()
            .hover(|s| s.bg(theme.bg_active))
            .child(div().max_w(px(120.)).truncate().child(self.agent_name(&self.default_agent)))
            .child(
                icon(if self.agent_menu_open { Icon::ChevronUp } else { Icon::ChevronDown })
                    .size(px(14.))
                    .text_color(theme.text_faint),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.agent_menu_open = !this.agent_menu_open;
                cx.notify();
            }));

        let new_row = action_row("new-chat", Icon::Plus, "New", false, theme);
        let new_row = self
            .hover_fade(new_row, "new-chat", true, theme, cx)
            .child(div().flex_1())
            .child(agent_toggle)
            .on_click(cx.listener(|this, _, window, cx| this.new_chat_here(window, cx)));

        let search_row =
            match &self.search {
                Some(input) => div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(34.))
                    .px(px(10.))
                    .rounded(px(8.))
                    .bg(theme.bg_hover)
                    .child(icon(Icon::Search).text_color(theme.text_muted))
                    .child(div().flex_1().min_w_0().text_size(px(14.)).child(input.clone()))
                    .child(icon_button("close-search", Icon::Close, theme).size(px(22.)).on_click(
                        cx.listener(|this, _, window, cx| this.toggle_search(window, cx)),
                    ))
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
            .child(div().flex_1())
            .when(busy > 0, |s| {
                s.child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme.accent)
                        .child(format!("{busy} running")),
                )
            })
            .when(waiting > 0, |s| {
                s.child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme.warn)
                        .child(format!("{waiting} need you")),
                )
            })
            .on_click(cx.listener(move |this, _, _, cx| this.set_overview(!overview_on, cx)));

        let add_open = self.add_menu_open;
        let add_row = action_row("add-project", Icon::FolderPlus, "Add project", add_open, theme);
        let add_row = self
            .hover_fade(add_row, "add-project", !add_open, theme, cx)
            .child(div().flex_1())
            .child(
                icon(if add_open { Icon::ChevronUp } else { Icon::ChevronDown })
                    .size(px(14.))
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
            .px_2()
            .pt_2()
            .child(new_row)
            .when(self.agent_menu_open, |col| col.child(self.render_agent_menu(theme, cx)))
            .child(search_row)
            .child(overview_row)
            .child(add_row)
            .when(add_open, |col| col.child(self.render_add_menu(theme, cx)))
    }

    /// The smoke run: the Add project menu (`add`) or the Bhippi OS menu, open.
    /// The smoke run's hovered chat row (as if the pointer rested on it).
    pub fn demo_sidebar_hover(&mut self, planet: &str, cx: &mut Context<Self>) {
        if let Some(chat) = self.chats.iter().find(|c| c.planet_name == planet) {
            let key = SharedString::from(format!("chat-row-{}", chat.id));
            let long_ago = Instant::now() - std::time::Duration::from_secs(1);
            self.hover_fx.set(key, true, long_ago);
        }
        cx.notify();
    }

    pub fn demo_sidebar_menu(&mut self, add: bool, cx: &mut Context<Self>) {
        if add {
            self.add_menu_open = true;
        } else {
            self.app_menu_open = true;
        }
        cx.notify();
    }

    /// Under Add project: an existing folder, or a new one in the Projects folder.
    fn render_add_menu(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let item = |id: &'static str, glyph: Icon, label: &'static str, detail: &'static str| {
            menu_item(id, glyph, label, detail, theme)
        };
        div()
            .mx_1()
            .my_1()
            .p_1()
            .rounded(px(8.))
            .bg(theme.bg_raised)
            .border_1()
            .border_color(theme.border)
            .text_size(px(13.))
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
        let hover_bg = theme.bg_hover;
        let mut menu = div()
            .mx_1()
            .my_1()
            .p_1()
            .rounded(px(8.))
            .bg(theme.bg_raised)
            .border_1()
            .border_color(theme.border)
            .text_size(px(13.))
            .child(
                div()
                    .px_2()
                    .pt_1()
                    .pb_1()
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text_faint)
                    .child("New chats use"),
            );
        for agent in &self.agents {
            let installed = agent.install.is_some();
            let selected = agent.id == self.default_agent;
            let id = agent.id.clone();
            let note = match &agent.install {
                Some(install) => install.version.clone().unwrap_or_default(),
                None => "not installed".to_string(),
            };
            menu = menu.child(
                div()
                    .id(SharedString::from(format!("agent-{}", agent.id)))
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(30.))
                    .px_2()
                    .rounded(px(6.))
                    .when(selected, |s| s.bg(theme.bg_active))
                    .when(installed, |s| {
                        s.cursor_pointer().hover(move |s| s.bg(hover_bg)).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.set_default_agent(&id);
                                cx.notify();
                            },
                        ))
                    })
                    .when(!installed, |s| s.text_color(theme.text_faint))
                    .child(div().w(px(14.)).flex_none().when(selected, |s| {
                        s.child(icon(Icon::Check).size(px(14.)).text_color(theme.accent))
                    }))
                    .child(div().flex_1().min_w_0().truncate().child(agent.display_name.clone()))
                    .child(
                        div()
                            .flex_none()
                            .max_w(px(96.))
                            .truncate()
                            .text_size(px(12.))
                            .text_color(theme.text_faint)
                            .child(note),
                    ),
            );
        }
        menu
    }

    fn render_project(
        &self,
        project: &Project,
        first: bool,
        query: Option<&str>,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let chats: Vec<&Chat> = self
            .chats
            .iter()
            .filter(|c| c.project_id == project.id)
            .filter(|c| query.is_none_or(|q| c.display_name().to_lowercase().contains(q)))
            .collect();
        if query.is_some() && chats.is_empty() {
            return None;
        }
        let collapsed = query.is_none() && self.collapsed.contains(&project.id);
        let group: SharedString = format!("project-{}", project.id).into();
        let id_for_new = project.id.clone();
        let id_for_remove = project.id.clone();
        let id_for_toggle = project.id.clone();
        let hover_text = theme.text;

        let header = div()
            .id(SharedString::from(format!("project-head-{}", project.id)))
            .group(group.clone())
            .flex()
            .items_center()
            .gap_1()
            .h(px(28.))
            .pl(px(10.))
            .pr_1()
            .rounded(px(6.))
            .cursor_pointer();
        let id_for_menu = project.id.clone();
        let id_for_right_click = project.id.clone();
        let menu_open = self.project_menu.as_deref() == Some(project.id.as_str());
        let avatar = self.project_avatar(&project.id);
        let header = focus::tab_stop(header, theme.focus_ring)
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.collapsed.remove(&id_for_toggle) {
                    this.collapsed.insert(id_for_toggle.clone());
                }
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_project_menu(&id_for_right_click, cx);
                }),
            )
            .child(div().flex_none().mr(px(6.)).child(bhippi_ui::avatars::avatar(&avatar, 18.)))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_1()
                    .text_size(px(13.))
                    .text_color(theme.text_muted)
                    .group_hover(group.clone(), move |s| s.text_color(hover_text))
                    .child(div().min_w_0().truncate().child(project.name.clone()))
                    .child(
                        icon(if collapsed { Icon::ChevronRight } else { Icon::ChevronDown })
                            .size(px(14.))
                            .text_color(theme.text_faint),
                    ),
            )
            .child(
                icon_button(format!("filter-{}", project.id), Icon::Filter, theme)
                    .invisible()
                    .group_hover(group.clone(), |s| s.visible())
                    .tooltip(bhippi_ui_tooltip("Filter chats", theme))
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        if this.search.is_none() {
                            this.toggle_search(window, cx);
                        }
                    })),
            )
            .child(
                icon_button(format!("remove-{}", project.id), Icon::Close, theme)
                    .invisible()
                    .group_hover(group.clone(), |s| s.visible())
                    .tooltip(bhippi_ui_tooltip("Remove project", theme))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.confirm_remove = Some(id_for_remove.clone());
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .relative()
                    .flex_none()
                    .child(
                        icon_button(format!("project-more-{}", project.id), Icon::Ellipsis, theme)
                            .when(!menu_open, |b| {
                                b.invisible().group_hover(group.clone(), |s| s.visible())
                            })
                            .tooltip(bhippi_ui_tooltip("More", theme))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.toggle_project_menu(&id_for_menu, cx);
                            })),
                    )
                    .when(menu_open, |more| {
                        more.child(self.render_project_menu(project, theme, cx))
                    }),
            )
            .child(
                icon_button(format!("new-chat-{}", project.id), Icon::Plus, theme)
                    .invisible()
                    .group_hover(group, |s| s.visible())
                    .tooltip(bhippi_ui_tooltip("New chat (Ctrl+click: beside)", theme))
                    .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                        cx.stop_propagation();
                        let mode = if event.modifiers().control {
                            OpenMode::Split
                        } else {
                            OpenMode::Replace
                        };
                        this.create_chat(&id_for_new, mode, window, cx);
                        cx.notify();
                    })),
            );

        let mut section = div().mt(px(if first { 16. } else { 20. })).child(header);

        if self.confirm_remove.as_deref() == Some(project.id.as_str()) {
            section =
                section.child(self.render_remove_confirmation(project, chats.len(), theme, cx));
        }
        if collapsed {
            return Some(section);
        }
        if chats.is_empty() {
            section = section.child(
                div()
                    .h(px(30.))
                    .flex()
                    .items_center()
                    .px(px(10.))
                    .text_size(px(13.))
                    .text_color(theme.text_faint)
                    .child("No chats yet"),
            );
        }
        section =
            section.children(self.render_chat_tree(&chats, query.is_some(), theme, window, cx));
        section = section.children(self.render_archived_worktrees(&project.id, theme, cx));
        Some(section)
    }

    fn render_remove_confirmation(
        &self,
        project: &Project,
        chat_count: usize,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let project_id = project.id.clone();
        let plural = if chat_count == 1 { "" } else { "s" };

        div()
            .mx_1()
            .my_1()
            .p_2()
            .rounded(px(8.))
            .bg(theme.bg_raised)
            .border_1()
            .border_color(theme.border)
            .text_size(px(12.))
            .child(div().text_color(theme.text_muted).child(format!(
                "Remove this project and its {chat_count} chat{plural} from Bhippi? Files on disk are not touched."
            )))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_1p5()
                    .mt_2()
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

    /// A project's chats as a graph: parents, then their sub-chats on
    /// branches; folded parents keep their sub-chats out of sight.
    fn render_chat_tree(
        &self,
        chats: &[&Chat],
        searching: bool,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let now = Instant::now();
        // While searching, matches show flat (their parents may not match).
        let rows: Vec<TreeRow<'_>> = if searching {
            chats
                .iter()
                .map(|c| TreeRow { chat: c, depth: 0, children: 0, descendants: 0 })
                .collect()
        } else {
            tree::tree_rows(chats)
        };
        let rows = tree::visible(&rows, |id| {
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
        let active = focused.as_deref() == Some(chat.id.as_str()) && !self.overview;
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
                icon_button(format!("chat-more-{}", chat.id), Icon::Ellipsis, theme)
                    .size(px(24.))
                    .when(!active && !menu_open, |b| {
                        b.invisible().group_hover(group.clone(), |s| s.visible())
                    })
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
                .gap(px(2.))
                .h(px(20.))
                .px(px(4.))
                .rounded(px(RADIUS_SM))
                .text_size(px(11.))
                .text_color(theme.text_faint)
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .tooltip(bhippi_ui_tooltip(
                    if folded { "Show sub-chats" } else { "Hide sub-chats" },
                    theme,
                ))
                .when(folded, |d| d.child(format!("{}", row.descendants)))
                .child(
                    icon(if folded { Icon::ChevronRight } else { Icon::ChevronDown })
                        .size(px(12.))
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
        let node = div()
            .absolute()
            .left(px(graph::lane_x(row.depth) - graph::DOT_R))
            .top(px(CHAT_ROW_H / 2. - graph::DOT_R))
            .when(grow < 1., |d| d.opacity(((grow - 0.6) / 0.4).clamp(0., 1.)))
            .child(status::dot(dot, dot_size, in_tree, theme, window, cx));

        let row_id = SharedString::from(format!("chat-row-{}", chat.id));
        let row_el = div()
            .id(row_id.clone())
            .group(group.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .h(px(CHAT_ROW_H))
            .pl(px(graph::gutter(row.depth)))
            .pr_1()
            .rounded(px(RADIUS))
            .cursor_pointer()
            .text_size(px(14.))
            // No fill at rest: only the selected chat has one. Chats open in
            // other panes get brighter text instead.
            .when(active, |s| s.bg(theme.bg_active));
        let row_el = focus::tab_stop(row_el, theme.focus_ring);
        self.hover_fade(row_el, row_id, !active, theme, cx)
            // Click shows the chat; Ctrl+click opens it beside the others.
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                let mode =
                    if event.modifiers().control { OpenMode::Split } else { OpenMode::Replace };
                this.chat_menu = None;
                this.open_chat(&id_for_select, mode, window, cx);
                cx.notify();
            }))
            .children(lines)
            .child(node)
            // The selected chat: a short green tick at the edge, like a branch tip.
            .when(active, |row| {
                row.child(
                    div()
                        .absolute()
                        .left(px(1.))
                        .top(px(CHAT_ROW_H / 2. - 7.))
                        .w(px(2.))
                        .h(px(14.))
                        .rounded_full()
                        .bg(theme.accent_green),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(if active || on_screen { theme.text } else { sidebar_text(theme) })
                    .child(chat.display_name().to_string()),
            )
            // Chats the Orchestrator started say so.
            .when(chat.origin == ChatOrigin::Orchestrator, |row| {
                row.child(
                    div()
                        .id(SharedString::from(format!("from-orchestrator-{}", chat.id)))
                        .flex_none()
                        .px(px(5.))
                        .py(px(1.))
                        .rounded(px(RADIUS_SM))
                        .bg(theme.bg_hover)
                        .border_1()
                        .border_color(theme.border)
                        .text_size(px(11.))
                        .text_color(theme.text_faint)
                        .child("from Orchestrator"),
                )
            })
            .children(fold_toggle)
            .child(more)
    }

    /// The "⋯" menu of a chat row.
    pub(super) fn render_chat_menu(
        &self,
        chat: &Chat,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let item =
            |id: String, glyph: Icon, label: &'static str| menu_item(id, glyph, label, "", theme);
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
            anchored().anchor(Corner::TopRight).offset(point(px(24.), px(26.))).child(
                div()
                    .id("chat-menu")
                    .occlude()
                    .w(px(180.))
                    .p_1()
                    .rounded(px(8.))
                    .bg(theme.bg_raised)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_lg()
                    .text_size(px(13.))
                    .text_color(theme.text)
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

    /// The bottom row: Bhippi's mark, name and version. A click opens the
    /// app menu above it (Settings, Updates, Keyboard shortcuts, About, Quit).
    fn render_account_row(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.app_menu_open;
        let hover_bg = theme.bg_hover;
        div()
            .id("app-menu-button")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .h(px(52.))
            .px(px(14.))
            .border_t_1()
            .border_color(theme.border)
            .cursor_pointer()
            .when(open, |row| row.bg(theme.bg_active))
            .when(!open, |row| row.hover(move |s| s.bg(hover_bg)))
            .on_click(cx.listener(|this, _, _, cx| {
                let just_closed = this
                    .app_menu_closed_at
                    .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(300));
                this.app_menu_open = !this.app_menu_open && !just_closed;
                cx.notify();
            }))
            .when(open, |row| row.child(self.render_app_menu(theme, cx)))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(26.))
                    .rounded_full()
                    .bg(theme.bg_active)
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("B"),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_baseline()
                    .gap_1()
                    .text_size(px(13.))
                    .child(div().flex_none().child("Bhippi OS"))
                    .child(
                        div()
                            .truncate()
                            .text_color(theme.text_faint)
                            .child(concat!("· v", env!("CARGO_PKG_VERSION"))),
                    ),
            )
            .child(
                icon(if open { Icon::ChevronUp } else { Icon::ChevronDown })
                    .size(px(14.))
                    .text_color(theme.text_faint),
            )
    }

    /// The menu above the Bhippi OS row.
    fn render_app_menu(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        use bhippi_core::app_nav::NavTarget;
        let item = |id: &'static str, glyph: Icon, label: &'static str, keys: &'static str| {
            menu_item(id, glyph, label, keys, theme)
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
        deferred(
            // Just above the 52 px row, lined up with the sidebar's rows.
            div().absolute().bottom(px(56.)).left(px(8.)).child(
                div()
                    .id("app-menu")
                    .occlude()
                    .w(px(240.))
                    .p_1()
                    .rounded(px(8.))
                    .bg(theme.bg_raised)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_lg()
                    .text_size(px(13.))
                    .text_color(theme.text)
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.app_menu_open = false;
                        this.app_menu_closed_at = Some(Instant::now());
                        cx.notify();
                    }))
                    .child(settings("app-settings", Icon::Gauge, "Settings…", "Ctrl+,", "General"))
                    .child(settings("app-updates", Icon::Refresh, "Updates", "", "Updates"))
                    .child(settings(
                        "app-keyboard",
                        Icon::List,
                        "Keyboard shortcuts",
                        "",
                        "Keyboard",
                    ))
                    .child(settings("app-about", Icon::Info, "About Bhippi OS", "", "About"))
                    .child(div().h(px(1.)).mx_2().my_1().bg(theme.border))
                    .child(
                        item("app-quit", Icon::Close, "Quit Bhippi", "Ctrl+Q")
                            .on_click(cx.listener(|_, _, _, cx| cx.quit())),
                    ),
            ),
        )
        .with_priority(2)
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

/// One row of any sidebar menu (a chat's ⋯, Add project, the Bhippi OS
/// menu): 30 px, icon in the muted colour, label, and keys or a note in the
/// faint colour on the right.
pub(super) fn menu_item(
    id: impl Into<SharedString>,
    glyph: Icon,
    label: &'static str,
    keys: &'static str,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let hover_bg = theme.bg_hover;
    div()
        .id(id.into())
        .flex()
        .items_center()
        .gap_2()
        .h(px(30.))
        .px_2()
        .rounded(px(6.))
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .child(icon(glyph).text_color(theme.text_muted))
        .child(div().flex_1().child(label))
        .when(!keys.is_empty(), |row| {
            row.child(div().text_size(px(12.)).text_color(theme.text_faint).child(keys))
        })
}

/// A 34 px sidebar action: icon and label, no box. Reachable with Tab.
fn action_row(
    id: &'static str,
    glyph: Icon,
    label: &'static str,
    selected: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let row = div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(10.))
        .h(px(34.))
        .px(px(10.))
        .rounded(px(8.))
        .text_size(px(14.))
        .cursor_pointer()
        .when(selected, |s| s.bg(theme.bg_active))
        .child(icon(glyph).text_color(theme.text_muted))
        .child(label);
    focus::tab_stop(row, theme.focus_ring)
}

impl Workspace {
    /// Gives `row` a hover background that fades in and out (unless it is
    /// already highlighted).
    fn hover_fade(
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

/// A small square icon button (24 px) with a hover background.
pub(super) fn icon_button(
    id: impl Into<SharedString>,
    glyph: Icon,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let id = id.into();
    let hover_bg = theme.bg_active;
    let hover_text = theme.text;
    div()
        .id(id.clone())
        .group(id.clone())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(24.))
        .rounded(px(6.))
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .child(
            icon(glyph)
                .size(px(15.))
                .text_color(theme.text_muted)
                .group_hover(id, move |s| s.text_color(hover_text)),
        )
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
        .px_2()
        .rounded(px(6.))
        .border_1()
        .border_color(theme.border)
        .text_color(color)
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .child(label)
}

/// A one-line tooltip in the app's theme.
pub(super) fn bhippi_ui_tooltip(
    text: impl Into<SharedString>,
    theme: &Theme,
) -> impl Fn(&mut Window, &mut gpui::App) -> gpui::AnyView + 'static {
    let theme = *theme;
    let text: SharedString = text.into();
    move |_, cx| cx.new(|_| Tooltip { text: text.clone(), theme }).into()
}

struct Tooltip {
    text: SharedString,
    theme: Theme,
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded(px(6.))
            .border_1()
            .border_color(self.theme.border)
            .bg(self.theme.bg_raised)
            .shadow_md()
            .font_family(bhippi_ui::theme::FONT_UI)
            .text_size(px(12.))
            .text_color(self.theme.text)
            .child(self.text.clone())
    }
}
