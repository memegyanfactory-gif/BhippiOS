//! Mission Control: everything Bhippi has going, and everything that rests,
//! at a glance. At the top the counts, each one a filter; then what wants the
//! user (questions, failures), what works, what finished; then terminals and
//! background tasks; then every project with its resting chats, the ones
//! without a chat too, so nothing has to be running to be found here.

use std::collections::HashSet;

use bhippi_protocol::{Chat, ChatStatus};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{self, Ellipsis as _};
use bhippi_ui::status::Dot;
use bhippi_ui::theme::{RADIUS, RADIUS_SM, TEXT_META, TEXT_UI, Theme};
use bhippi_ui::transcript::TaskState;
use gpui::{AnyElement, Context, FontWeight, Rgba, SharedString, div, prelude::*, px};

use super::sidebar::status_dot;
use super::tasks_pane::{short_elapsed, task_label};
use super::{PaneTab, Workspace};

/// Resting chats a project shows before "Show N more".
const RESTING_SHOWN: usize = 5;
/// The narrowest a chat's card gets.
const CARD_MIN_W: f32 = 270.;
const CARD_GAP: f32 = 12.;
/// Below this width the page's side margins shrink.
const NARROW: f32 = 560.;

/// Where a chat stands, in the order the lanes are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Lane {
    NeedsYou,
    Failed,
    Working,
    Finished,
    Resting,
}

impl Lane {
    const ALL: [Self; 5] =
        [Self::NeedsYou, Self::Failed, Self::Working, Self::Finished, Self::Resting];

    pub fn of(dot: Dot) -> Self {
        match dot {
            Dot::Waiting => Self::NeedsYou,
            Dot::Failed => Self::Failed,
            Dot::Working => Self::Working,
            Dot::Done => Self::Finished,
            Dot::Idle => Self::Resting,
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::NeedsYou => "Needs you",
            Self::Failed => "Failed",
            Self::Working => "Working",
            Self::Finished => "Finished",
            Self::Resting => "Idle",
        }
    }

    const fn hint(self) -> &'static str {
        match self {
            Self::NeedsYou => "Chats with a question or an approval for you",
            Self::Failed => "Chats that stopped with an error",
            Self::Working => "Chats that are working or queued",
            Self::Finished => "Chats that finished since you last looked",
            Self::Resting => "Chats that are not running",
        }
    }

    fn color(self, theme: &Theme) -> Rgba {
        match self {
            Self::NeedsYou => theme.warn,
            Self::Failed => theme.danger,
            Self::Working => theme.text_muted,
            Self::Finished => theme.accent_green,
            Self::Resting => theme.text_faint,
        }
    }
}

/// What the user picked on the page.
#[derive(Debug, Default)]
pub struct MissionState {
    /// Only this lane is shown.
    only: Option<Lane>,
    /// Projects showing all their resting chats.
    opened: HashSet<String>,
}

/// How many cards stand side by side in `width`, and how wide each one is.
fn card_grid(width: f32) -> (usize, f32) {
    let columns = (((width + CARD_GAP) / (CARD_MIN_W + CARD_GAP)).floor() as usize).max(1);
    let card = (width - CARD_GAP * (columns - 1) as f32) / columns as f32;
    // Whole pixels, so rounding never sends the last card to the next row.
    (columns, card.floor().max(1.))
}

impl Workspace {
    fn lane(&self, chat: &Chat) -> Lane {
        Lane::of(self.chat_dot(chat))
    }

    pub(super) fn render_overview(
        &self,
        theme: &Theme,
        window: &gpui::Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut width = self.tool_width(PaneTab::Mission);
        if width < 1. {
            // In a window of its own.
            width = f32::from(window.viewport_size().width);
        }
        let margin = if width < NARROW { 14. } else { 28. };
        // Less the pane's edge and the gap to its neighbour.
        let inner = (width - 2. * margin - 7.).max(200.);
        let only = self.mission.only;

        // Newest first within each lane.
        let mut chats: Vec<(&Chat, Lane)> = self.chats.iter().map(|c| (c, self.lane(c))).collect();
        chats.sort_by_key(|(c, lane)| (*lane, std::cmp::Reverse(c.updated_at)));

        let mut page = div()
            .id("mission-control")
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .px(px(margin))
            .py(px(if width < NARROW { 14. } else { 22. }))
            .gap(px(20.))
            .child(self.mission_header(&chats, theme, cx));

        if self.projects.is_empty() {
            return page
                .child(crate::empty_states::render(
                    crate::empty_states::EmptyKind::NoMission,
                    theme,
                    cx.listener(|this, _, window, cx| this.new_chat_here(window, cx)),
                ))
                .into_any_element();
        }

        let (_, card_w) = card_grid(inner);
        for lane in [Lane::NeedsYou, Lane::Failed, Lane::Working, Lane::Finished] {
            let mine: Vec<&Chat> =
                chats.iter().filter(|(_, l)| *l == lane).map(|(c, _)| *c).collect();
            if mine.is_empty() || only.is_some_and(|o| o != lane) {
                continue;
            }
            let mut grid = div().flex().flex_wrap().gap(px(CARD_GAP));
            for chat in &mine {
                grid = grid.child(self.mission_card(chat, lane, card_w, theme, window, cx));
            }
            page =
                page.child(section(lane.label(), mine.len(), lane.color(theme), theme).child(grid));
        }
        if only.is_none_or(|o| o == Lane::Working) {
            page = page.children(self.mission_background(theme, cx));
        }
        if only.is_none_or(|o| o == Lane::Resting) {
            page = page.child(self.mission_projects(&chats, inner, theme, window, cx));
        }
        // A filter whose last chat has just moved on.
        if let Some(lane) = only
            && lane != Lane::Resting
            && !chats.iter().any(|(_, l)| *l == lane)
        {
            page = page.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(TEXT_UI))
                    .text_color(theme.text_muted)
                    .child(icon(Icon::CircleCheck).size(px(16.)).text_color(theme.text_faint))
                    .child(match lane {
                        Lane::NeedsYou => "Nothing needs you right now.",
                        Lane::Failed => "No chat has failed.",
                        Lane::Working => "No chat is working right now.",
                        _ => "Nothing new has finished.",
                    }),
            );
        }
        page.into_any_element()
    }

    /// The counts (each one a filter) and New chat.
    fn mission_header(
        &self,
        chats: &[(&Chat, Lane)],
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let only = self.mission.only;
        let pick = |id: SharedString, on: bool, count: usize, label: &'static str| {
            let hover = theme.bg_hover;
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .gap_1p5()
                .h(px(28.))
                .px_2()
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .text_size(px(TEXT_UI))
                .text_color(if on { theme.text } else { theme.text_muted })
                .when(on, |d| d.bg(theme.bg_active))
                .when(!on, |d| d.hover(move |s| s.bg(hover)))
                .child(label)
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if count == 0 { theme.text_faint } else { theme.text })
                        .child(count.to_string()),
                )
        };
        let mut filters = div()
            .flex()
            .min_w_0()
            .flex_wrap()
            .items_center()
            .gap(px(2.))
            .p(px(3.))
            .rounded(px(RADIUS))
            .border_1()
            .border_color(theme.border)
            .bg(theme.bg_raised)
            .child(pick("mission-all".into(), only.is_none(), chats.len(), "All").on_click(
                cx.listener(|this, _, _, cx| {
                    this.mission.only = None;
                    cx.notify();
                }),
            ))
            .child(div().flex_none().w(px(1.)).h(px(16.)).mx_1().bg(theme.border));
        for lane in Lane::ALL {
            let count = chats.iter().filter(|(_, l)| *l == lane).count();
            let on = only == Some(lane);
            filters = filters.child(
                pick(format!("mission-only-{}", lane.label()).into(), on, count, lane.label())
                    .tooltip(kit::tooltip(lane.hint()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.mission.only = (!on).then_some(lane);
                        cx.notify();
                    })),
            );
        }
        // The pane's own head says "Mission Control".
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .child(filters)
            .child(div().flex_1())
            .child(
                kit::icon_button("mission-new-chat", Icon::Plus, false, theme)
                    .tooltip(kit::tooltip("New chat"))
                    .on_click(cx.listener(|this, _, window, cx| this.new_chat_here(window, cx))),
            )
            .into_any_element()
    }

    /// A busy chat: its name, where it works, what it does now.
    fn mission_card(
        &self,
        chat: &Chat,
        lane: Lane,
        width: f32,
        theme: &Theme,
        window: &gpui::Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let project = self.project_name(&chat.project_id);
        let line = self.last_line(&chat.id).unwrap_or_else(|| match chat.status {
            ChatStatus::Queued => "Waiting for a free place to run".into(),
            _ => "Nothing said yet".into(),
        });
        let (id, stop_id) = (chat.id.clone(), chat.id.clone());
        let dot = self.chat_dot(chat);
        let turn = matches!(chat.status, ChatStatus::Running | ChatStatus::Queued);
        let state = match (lane, chat.status) {
            (Lane::Working, ChatStatus::Queued) => "Queued",
            (Lane::Working, ChatStatus::Running) => "Working",
            (Lane::Working, _) => "In the background",
            _ => lane.label(),
        };
        let tasks = self.running_tasks(&chat.id, cx);
        let hover_border = theme.text_faint;
        // Sub-chats name their parent.
        let parent = chat
            .parent_chat_id
            .as_deref()
            .filter(|_| chat.origin.is_subchat())
            .and_then(|p| self.chats.iter().find(|c| c.id == p))
            .map(|p| p.display_name().to_string());
        div()
            .id(SharedString::from(format!("card-{}", chat.id)))
            .flex()
            .flex_col()
            .flex_none()
            .gap_2()
            .w(px(width))
            .p_3()
            .rounded(px(RADIUS))
            .bg(theme.bg_raised)
            .border_1()
            .border_color(if lane == Lane::NeedsYou { theme.warn } else { theme.border })
            .cursor_pointer()
            .hover(move |s| s.border_color(hover_border))
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                let mode = this.click_mode(event.modifiers().control);
                this.open_chat(&id, mode, window, cx);
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(22.))
                    .child(status_dot(dot, theme, window, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .ellipsis()
                            .text_size(px(TEXT_UI))
                            .font_weight(FontWeight::MEDIUM)
                            .child(chat.display_name().to_string()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(TEXT_META))
                            .text_color(lane.color(theme))
                            .child(state),
                    )
                    .when(turn, |d| {
                        d.child(
                            kit::icon_button_sm(
                                format!("mission-stop-{}", chat.id),
                                Icon::Stop,
                                theme,
                            )
                            .tooltip(kit::tooltip("Stop"))
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.core.interrupt(&stop_id);
                                    cx.notify();
                                },
                            )),
                        )
                    }),
            )
            .child(
                div()
                    .text_ellipsis()
                    .line_clamp(2)
                    .h(px(40.))
                    .overflow_hidden()
                    .text_size(px(TEXT_UI))
                    .line_height(px(20.))
                    .text_color(theme.text)
                    .child(line),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .h(px(18.))
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child(div().flex_none().child(bhippi_ui::avatars::avatar(
                        &self.project_avatar(&chat.project_id),
                        16.,
                    )))
                    .child(div().min_w_0().ellipsis().child(match parent {
                        Some(parent) => format!("{project} · under {parent}"),
                        None => project,
                    }))
                    .child(div().flex_1())
                    .when(tasks > 0, |d| {
                        d.child(fact(
                            Icon::ListTodo,
                            if tasks == 1 { "1 task".into() } else { format!("{tasks} tasks") },
                            theme,
                        ))
                    })
                    .child(div().flex_none().child(bhippi_ui::chat_view::provider_mark(
                        &chat.agent_id,
                        14.,
                        theme,
                    )))
                    .child(
                        div().flex_none().text_color(theme.text_faint).child(age(chat.updated_at)),
                    ),
            )
            .into_any_element()
    }

    /// Terminals (running or ended) and running background tasks.
    fn mission_background(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let mut rows: Vec<AnyElement> = Vec::new();
        let now = bhippi_protocol::now_ms();
        for chat in &self.chats {
            let Some(view) = self.task_source(&chat.id) else { continue };
            let running: Vec<(String, String, Option<u64>)> = view
                .read(cx)
                .transcript()
                .tasks()
                .iter()
                .filter(|t| t.state == TaskState::Running)
                .map(|t| (t.task_id.clone(), task_label(&t.description), t.elapsed_ms(now)))
                .collect();
            for (task_id, label, elapsed) in running {
                let (chat_id, open_id) = (chat.id.clone(), task_id.clone());
                rows.push(
                    line_row(format!("mission-task-{task_id}"), theme)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_task(&chat_id, &open_id, window, cx);
                        }))
                        .child(icon(Icon::ListTodo).size(px(14.)).text_color(theme.text_muted))
                        .child(row_title(label, &format!("in {}", chat.display_name()), theme))
                        .child(row_time(elapsed.map(short_elapsed).unwrap_or_default(), theme))
                        .into_any_element(),
                );
            }
        }
        let terminals = self.terminal_inventory(cx);
        for terminal in terminals {
            let id = bhippi_terminal::TabId(terminal.id);
            let tabs = self.terminals.as_ref()?;
            let title =
                tabs.read(cx).title(id).map_or_else(|| terminal.kind.clone(), |t| t.to_string());
            let open = terminal.state == "open";
            rows.push(
                line_row(format!("mission-terminal-{}", terminal.id), theme)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.show_panel(PaneTab::Terminal, window, cx);
                        if let Some(tabs) = this.terminals.clone() {
                            tabs.update(cx, |tabs, cx| tabs.activate(id, window, cx));
                        }
                    }))
                    .child(icon(Icon::Terminal).size(px(14.)).text_color(theme.text_muted))
                    .child(row_title(
                        title,
                        &terminal.project.map(|p| format!("in {p}")).unwrap_or_default(),
                        theme,
                    ))
                    .child(row_time(
                        if open { "Open".into() } else { capital(&terminal.state) },
                        theme,
                    ))
                    .into_any_element(),
            );
        }
        if rows.is_empty() {
            return None;
        }
        Some(
            section("Terminals and background tasks", rows.len(), theme.text_muted, theme)
                .child(list_card(theme).children(rows))
                .into_any_element(),
        )
    }

    /// Every project with the chats that rest, newest first.
    fn mission_projects(
        &self,
        chats: &[(&Chat, Lane)],
        width: f32,
        theme: &Theme,
        window: &gpui::Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut out = section("Projects", self.projects.len(), theme.text_muted, theme);
        for project in &self.projects {
            let mine: Vec<&(&Chat, Lane)> =
                chats.iter().filter(|(c, _)| c.project_id == project.id).collect();
            let resting: Vec<&Chat> =
                mine.iter().filter(|(_, l)| *l == Lane::Resting).map(|(c, _)| *c).collect();
            let busy = mine.len() - resting.len();
            let archived = self.archived.iter().filter(|c| c.project_id == project.id).count();
            let new_in = project.id.clone();
            let mut facts: Vec<String> = Vec::new();
            if busy > 0 {
                facts.push(format!("{busy} active"));
            }
            facts.push(format!("{} idle", resting.len()));
            if archived > 0 {
                facts.push(format!("{archived} archived"));
            }
            let mut card =
                list_card(theme).child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .h(px(38.))
                        .pl_3()
                        .pr_1p5()
                        .child(div().flex_none().child(bhippi_ui::avatars::avatar(
                            &self.project_avatar(&project.id),
                            20.,
                        )))
                        .child(
                            row_title(
                                project.name.clone(),
                                if width < NARROW { "" } else { &project.path },
                                theme,
                            )
                            .font_weight(FontWeight::MEDIUM),
                        )
                        .child(row_time(facts.join(" · "), theme))
                        .child(
                            kit::icon_button_sm(
                                format!("mission-new-{}", project.id),
                                Icon::Plus,
                                theme,
                            )
                            .tooltip(kit::tooltip("New chat in this project"))
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    let mode = this.click_mode(false);
                                    this.create_chat(&new_in, mode, window, cx);
                                    cx.notify();
                                },
                            )),
                        ),
                );
            if mine.is_empty() {
                card = card.child(
                    div()
                        .flex()
                        .items_center()
                        .h(px(34.))
                        .px_3()
                        .border_t_1()
                        .border_color(theme.border)
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_faint)
                        .child("No chats yet"),
                );
            }
            let opened = self.mission.opened.contains(&project.id);
            let shown = if opened { resting.len() } else { RESTING_SHOWN };
            for chat in resting.iter().take(shown) {
                card = card.child(self.mission_row(chat, width, theme, window, cx));
            }
            if resting.len() > RESTING_SHOWN {
                let key = project.id.clone();
                card = card.child(
                    line_row(format!("mission-more-{}", project.id), theme)
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_muted)
                        .child(
                            icon(if opened { Icon::ChevronUp } else { Icon::ChevronDown })
                                .size(px(14.))
                                .text_color(theme.text_faint),
                        )
                        .child(if opened {
                            "Show fewer".to_string()
                        } else {
                            format!("Show {} more", resting.len() - RESTING_SHOWN)
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            super::tasks_pane::toggle(&mut this.mission.opened, &key);
                            cx.notify();
                        })),
                );
            }
            out = out.child(card);
        }
        out.into_any_element()
    }

    /// A chat that rests: one line.
    fn mission_row(
        &self,
        chat: &Chat,
        width: f32,
        theme: &Theme,
        window: &gpui::Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = chat.id.clone();
        let line = self.last_line(&chat.id).unwrap_or_default();
        line_row(format!("mission-chat-{}", chat.id), theme)
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                let mode = this.click_mode(event.modifiers().control);
                this.open_chat(&id, mode, window, cx);
                cx.notify();
            }))
            .child(status_dot(self.chat_dot(chat), theme, window, cx))
            // A fixed share for the name, so what was said lines up below
            // each other.
            .child(
                div()
                    .flex_none()
                    .w(px((width * 0.32).clamp(110., 260.)))
                    .ellipsis()
                    .child(chat.display_name().to_string()),
            )
            .child(row_note(line, theme))
            .child(div().flex_none().child(bhippi_ui::chat_view::provider_mark(
                &chat.agent_id,
                14.,
                theme,
            )))
            .child(row_time(age(chat.updated_at), theme))
            .into_any_element()
    }

    fn project_name(&self, id: &str) -> String {
        self.projects.iter().find(|p| p.id == id).map(|p| p.name.clone()).unwrap_or_default()
    }

    fn last_line(&self, chat_id: &str) -> Option<String> {
        self.activity.get(chat_id).and_then(|a| a.last_line.clone())
    }

    fn running_tasks(&self, chat_id: &str, cx: &gpui::App) -> usize {
        self.task_source(chat_id).map_or(0, |view| {
            let tasks = view.read(cx).transcript().tasks();
            tasks.iter().filter(|t| t.state == TaskState::Running).count()
        })
    }
}

/// A heading with its count, over what it heads.
fn section(label: &'static str, count: usize, mark: Rgba, theme: &Theme) -> gpui::Div {
    div().flex().flex_col().flex_none().gap(px(10.)).child(
        div()
            .flex()
            .items_center()
            .gap_2()
            .text_size(px(TEXT_UI))
            .font_weight(FontWeight::SEMIBOLD)
            .child(div().flex_none().w(px(3.)).h(px(14.)).rounded_full().bg(mark))
            .child(label)
            .child(
                div()
                    .font_weight(FontWeight::NORMAL)
                    .text_color(theme.text_faint)
                    .child(count.to_string()),
            ),
    )
}

/// The raised box rows stand in.
fn list_card(theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .w_full()
        .overflow_hidden()
        .rounded(px(RADIUS))
        .border_1()
        .border_color(theme.border)
        .bg(theme.bg_raised)
}

fn line_row(id: String, theme: &Theme) -> gpui::Stateful<gpui::Div> {
    let hover = theme.bg_hover;
    div()
        .id(SharedString::from(id))
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .h(px(34.))
        .px_3()
        .border_t_1()
        .border_color(theme.border)
        .text_size(px(TEXT_UI))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
}

/// What a row is about and, muted after it, where that is: one text, so a
/// long one is cut at its end and the name is the last to go.
fn row_title(name: String, note: &str, theme: &Theme) -> gpui::Div {
    let start = name.len();
    let text = if note.is_empty() { name } else { format!("{name}   {note}") };
    let muted = gpui::HighlightStyle {
        color: Some(theme.text_faint.into()),
        font_weight: Some(FontWeight::NORMAL),
        ..Default::default()
    };
    let end = text.len();
    let marks = (end > start).then_some((start..end, muted));
    div()
        .flex_1()
        .min_w_0()
        .ellipsis()
        .text_size(px(TEXT_UI))
        .child(gpui::StyledText::new(text).with_highlights(marks))
}

/// The muted middle of a row: it takes the room that is left.
fn row_note(text: String, theme: &Theme) -> gpui::Div {
    div()
        .flex_1()
        .min_w_0()
        .ellipsis()
        .text_size(px(TEXT_META))
        .text_color(theme.text_muted)
        .child(text)
}

fn row_time(text: String, theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .justify_end()
        .min_w(px(34.))
        .text_size(px(TEXT_META))
        .text_color(theme.text_faint)
        .child(text)
}

fn fact(glyph: Icon, text: String, theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_1()
        .child(icon(glyph).size(px(12.)).text_color(theme.text_faint))
        .child(text)
}

/// "5m", "3h", "2d": how long ago something was.
fn age(at_ms: i64) -> String {
    let ms = (bhippi_protocol::now_ms() - at_ms).max(0) as u64;
    match ms / 86_400_000 {
        0 if ms < 60_000 => "now".into(),
        0 => short_elapsed(ms),
        days => format!("{days}d"),
    }
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_of_chat_has_a_lane() {
        let lanes = [Dot::Waiting, Dot::Failed, Dot::Working, Dot::Done, Dot::Idle].map(Lane::of);
        assert_eq!(lanes, Lane::ALL);
        // What wants the user comes first, what rests last.
        assert!(Lane::NeedsYou < Lane::Working && Lane::Working < Lane::Resting);
    }

    #[test]
    fn cards_fill_the_width() {
        assert_eq!(card_grid(300.), (1, 300.));
        assert_eq!(card_grid(100.), (1, 100.));
        let (columns, card) = card_grid(900.);
        assert_eq!(columns, 3);
        assert!(card * 3. + CARD_GAP * 2. <= 900. && card >= CARD_MIN_W);
    }

    #[test]
    fn ages_are_short() {
        let now = bhippi_protocol::now_ms();
        assert_eq!(age(now), "now");
        assert_eq!(age(now - 5 * 60_000), "5m");
        assert_eq!(age(now - 3 * 3_600_000), "3h");
        assert_eq!(age(now - 50 * 3_600_000), "2d");
        assert_eq!(capital("exited (1)"), "Exited (1)");
    }
}
