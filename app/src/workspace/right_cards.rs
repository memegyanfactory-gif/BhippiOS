//! The right card column beside the chat, laid out like Nexa's: a fixed
//! column at the right edge of the working surface (not a tiled panel) with
//! separate rounded cards, each with its own header and chevron:
//! Environment (machine, project and folder, branch, model and provider,
//! account; the column's close button), Context (the meter and numbers once
//! the agent reported them) and Changes (line counts, View diff, Create
//! PR). While background tasks run, a fourth compact card counts them and
//! opens the Tasks panel. The top bar's Session toggle brings it back.
//! Which cards are folded is remembered for every project; whether the
//! column shows is saved with each project's panels.

use bhippi_ui::kit::Ellipsis as _;
use std::collections::BTreeSet;
use std::time::Instant;

use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit;
use bhippi_ui::theme::{
    ICON_SM, ICON_XS, RADIUS_LG, RIGHT_COLUMN_W, SMALL_CARD_PAD, SPACE_2XS, SPACE_MD, SPACE_SM,
    SPACE_XS, TEXT_META, TEXT_UI, Theme, mono_family,
};
use bhippi_ui::transcript::TaskState;
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*, px, relative};

use super::session_pane::compact;
use super::sidebar_collapsed::{ANIMATION, ease};
use super::{PaneTab, Workspace};

/// Setting holding the folded cards (keys, comma separated).
const FOLDED_KEY: &str = "right_cards_folded";

/// The column's cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Card {
    Environment,
    Context,
    Changes,
    Tasks,
}

impl Card {
    pub const ALL: [Self; 4] = [Self::Environment, Self::Context, Self::Changes, Self::Tasks];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Environment => "environment",
            Self::Context => "context",
            Self::Changes => "changes",
            Self::Tasks => "tasks",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Environment => "Environment",
            Self::Context => "Context",
            Self::Changes => "Changes",
            Self::Tasks => "Tasks",
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.key() == key)
    }
}

/// Which cards are folded.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Folds(BTreeSet<Card>);

impl Folds {
    pub fn is_folded(&self, card: Card) -> bool {
        self.0.contains(&card)
    }

    pub fn toggle(&mut self, card: Card) {
        if !self.0.remove(&card) {
            self.0.insert(card);
        }
    }

    pub fn encode(&self) -> String {
        self.0.iter().map(|c| c.key()).collect::<Vec<_>>().join(",")
    }

    /// Unknown keys are skipped.
    pub fn decode(text: &str) -> Self {
        Self(text.split(',').filter_map(|k| Card::parse(k.trim())).collect())
    }
}

/// The column shows when it is wanted and a chat is open.
pub fn shown(wanted: bool, has_chat: bool) -> bool {
    wanted && has_chat
}

/// The Tasks card appears only while something runs.
pub fn tasks_card(running: usize) -> Option<String> {
    (running > 0).then(|| format!("Tasks · {running} running"))
}

/// The context meter's share and colour band: under 70 %, under 90 %, above.
pub fn context_share(used: u64, limit: u64) -> Option<(f32, u8)> {
    (limit > 0).then(|| {
        let share = (used as f32 / limit as f32).clamp(0., 1.);
        (
            share,
            if share >= 0.9 {
                2
            } else if share >= 0.7 {
                1
            } else {
                0
            },
        )
    })
}

/// Room the chats and panels keep beside the right column; below it the
/// column steps aside.
const MIN_SURFACE_W: f32 = 560.;

/// The width left for the chats and the right column together beside a sidebar
/// `side` wide: from the surface as `measured` while the sidebar and the right
/// column were `drawn` (their widths then).
fn room_beside(measured: f32, drawn: (f32, f32), side: f32) -> f32 {
    measured + drawn.0 + drawn.1 - side
}

impl Workspace {
    pub(super) fn load_right_cards(&mut self) {
        self.right_folds =
            Folds::decode(&crate::prefs::get(&self.store, FOLDED_KEY).unwrap_or_default());
    }

    /// The column is on screen now (a file's side view takes its place).
    pub fn right_column_visible(&self) -> bool {
        shown(self.panels.right, self.focused_chat_id().is_some())
            && (!self.panels.right_squeezed.get() || self.panels.right_forced.get())
            && !self.file_view_open()
    }

    /// Which rounded corners of the working surface a panel at `rect`
    /// touches (top-left, top-right, bottom-right, bottom-left); with the
    /// column shown, the right ones belong to it.
    pub(super) fn surface_corners(&self, rect: super::panel_layout::Rect) -> [bool; 4] {
        let [tl, tr, br, bl] = rect.corners();
        let right = !self.right_column_visible() && !self.file_view_open();
        [tl, tr && right, br && right, bl]
    }

    /// Once a frame, before anything is arranged: how wide the chats and
    /// tools will be when the sidebar has arrived where it is going. They are
    /// arranged for that width, so on the way they never pass through a
    /// layout that neither of the sidebar's looks has.
    ///
    /// It also steps the right column aside while the window leaves the chats
    /// and tools less than `MIN_SURFACE_W` beside it (a narrow window, a wide
    /// sidebar), and brings it back once there is room.
    ///
    /// Reads the surface as last laid out, with what stood beside it then.
    pub(super) fn settle_surface(&mut self, now: Instant, cx: &gpui::App) {
        let (surface_w, h) = self.panels.surface_size();
        if surface_w <= 0. {
            // Nothing is laid out yet: the column is simply there or not.
            self.panels.right_open = self.right_column_visible();
            return;
        }
        // One panel over the whole window has neither of them beside it.
        let filled = self.filled().is_some();
        let side = if filled { 0. } else { self.sidebar_width_settled() };
        let drawn = (self.panels.side.get(), self.panels.right_w.get());
        let beside = room_beside(surface_w, drawn, side);
        if !filled {
            let squeezed = beside - RIGHT_COLUMN_W < MIN_SURFACE_W;
            if !squeezed {
                self.panels.right_forced.set(false);
            }
            self.panels.right_squeezed.set(squeezed);
        }
        let right = !filled && self.right_column_visible();
        let replaced = filled || self.file_view_open();
        if right != self.panels.right_open {
            // It slides like the sidebar, and with it; what stands in its
            // place comes and goes at once.
            let from = self.right_openness(now);
            let slides = bhippi_ui::status::motion(cx) && !replaced && !self.panels.right_replaced;
            self.panels.right_open = right;
            self.panels.right_anim = slides.then_some((now, from));
        }
        self.panels.right_replaced = replaced;
        if filled {
            self.panels.side.set(0.);
            self.panels.right_w.set(0.);
        }
        let settled = beside - if right { RIGHT_COLUMN_W } else { 0. };
        // While they move the measured widths are whole pixels and their sum
        // trembles by one: the chats do not.
        let last = self.panels.settled.0;
        let moving = self.sidebar_animating(now) || self.right_animating(now);
        let trembles = moving && (settled - last).abs() < 2.;
        self.panels.settled = (if trembles { last } else { settled }, h);
    }

    /// How much of the right column shows, 0–1.
    fn right_openness(&self, now: Instant) -> f32 {
        let to = if self.panels.right_open { 1. } else { 0. };
        match self.panels.right_anim {
            Some((start, from)) => ease(from, to, now.saturating_duration_since(start)),
            None => to,
        }
    }

    /// The right column is sliding in or out.
    pub(super) fn right_animating(&self, now: Instant) -> bool {
        let start = self.panels.right_anim.map(|(start, _)| start);
        start.is_some_and(|start| now.saturating_duration_since(start) < ANIMATION)
    }

    /// The top bar's Session toggle: shows or hides the column.
    pub fn toggle_right_column(&mut self, cx: &mut Context<Self>) {
        self.set_right_column(!self.right_column_visible(), cx);
    }

    pub fn set_right_column(&mut self, on: bool, cx: &mut Context<Self>) {
        self.panels.right = on;
        // Asked for while the window is too narrow: shown anyway, until the
        // window has room again.
        self.panels.right_forced.set(on && self.panels.right_squeezed.get());
        // The column comes back in place of a file's side view.
        if on && self.file_view_open() {
            self.close_file_view(cx);
        }
        if on {
            self.refresh_changes(cx);
        }
        cx.notify();
    }

    fn toggle_card(&mut self, card: Card, cx: &mut Context<Self>) {
        self.right_folds.toggle(card);
        crate::prefs::set(&self.store, FOLDED_KEY, &self.right_folds.encode()).ok();
        cx.notify();
    }

    /// The column, when it shows.
    pub(super) fn render_right_column(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let open = self.right_openness(Instant::now());
        self.panels.right_w.set(0.);
        if open <= 0. {
            return None;
        }
        let chat_id = self.focused_chat_id()?;
        let (chat, project) = self.chat_and_project(&chat_id)?;
        self.panels.right_w.set(RIGHT_COLUMN_W * open);

        // Environment.
        let folder = self.focused_dir().unwrap_or_else(|| project.path.clone().into());
        let branch = self.changes.branch.clone().or_else(|| chat.branch.clone());
        let local = self.local_facts_of(&chat.id).map(|m| m.name.to_string());
        let model = local.or_else(|| chat.model.clone()).unwrap_or_else(|| "Default model".into());
        let account = self
            .core
            .running_account(&chat.id)
            .or_else(|| self.core.next_account(&chat.id, &chat.agent_id))
            .map_or_else(
                || {
                    if self.core.accounts(&chat.agent_id).is_empty() {
                        "System sign-in".to_string()
                    } else {
                        "Unavailable".to_string()
                    }
                },
                |a| a.shown_name(),
            );
        let mut env = div()
            .flex()
            .flex_col()
            .gap(px(SPACE_XS))
            .child(row(Icon::Laptop, "This computer".into(), None, theme))
            .child(row(
                Icon::Folder,
                project.name.clone(),
                Some(folder.display().to_string()),
                theme,
            ));
        if let Some(branch) = branch {
            env = env.child(row(Icon::Branch, branch, None, theme));
        }
        env = env
            .child(row_with(
                bhippi_ui::chat_view::chat_mark(&chat.agent_id, Some(&model), ICON_SM, theme),
                model,
                Some(self.agent_name(&chat.agent_id)),
                theme,
            ))
            .child(row(Icon::Plug, account, None, theme))
            .children(self.render_user_worktree_rows(&chat.id, &project.id, theme, cx));

        // Context.
        let transcript = self.chat_view(&chat_id).map(|v| v.read(cx).transcript());
        let usage = transcript.and_then(|t| t.usage());
        // A window size but no reading: the conversation was just compacted
        // (or the chat moved to a new session) and the old reading is gone.
        let awaiting = usage.is_some_and(|u| u.context_used.is_none() && u.context_limit.is_some());
        let reading = usage
            .and_then(|u| Some((u.context_used?, u.context_limit?)))
            .or_else(|| self.chat_view(&chat_id)?.read(cx).local_context())
            .and_then(|(used, limit)| context_share(used, limit).map(|s| (used, limit, s)));
        // Background tasks, only while some run.
        let running = transcript
            .map_or(0, |t| t.tasks().iter().filter(|t| t.state == TaskState::Running).count());
        let context = match reading {
            Some((used, limit, (share, band))) => {
                let colour = match band {
                    2 => theme.danger,
                    1 => theme.progress,
                    _ => theme.accent_green,
                };
                div()
                    .flex()
                    .flex_col()
                    .gap(px(SPACE_SM))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .text_size(px(TEXT_UI))
                            .child(div().flex_1().child(format!("{:.0}% used", share * 100.)))
                            .child(
                                div()
                                    .text_size(px(TEXT_META))
                                    .text_color(theme.text_muted)
                                    .child(format!("{} / {}", compact(used), compact(limit))),
                            ),
                    )
                    .child(
                        div()
                            .h(px(SPACE_XS))
                            .w_full()
                            .rounded_full()
                            .bg(theme.bg_active)
                            .child(div().h_full().w(relative(share)).rounded_full().bg(colour)),
                    )
                    .into_any_element()
            }
            None if awaiting => muted("New reading after the next reply.", theme),
            None => muted("No context reading yet.", theme),
        };

        // Changes.
        let files = self.changes.files().len();
        let (added, removed) = self.changes.totals();
        let changes = if files == 0 {
            let text: SharedString = match &self.changes.list {
                None if self.changes.loading => "Looking for changes…".into(),
                _ => "No changes yet.".into(),
            };
            muted(text, theme)
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(SPACE_MD))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(SPACE_SM))
                        .text_size(px(TEXT_UI))
                        .child(
                            div()
                                .font_family(mono_family(cx))
                                .text_color(theme.diff_add)
                                .child(format!("+{added}")),
                        )
                        .child(
                            div()
                                .font_family(mono_family(cx))
                                .text_color(theme.diff_del)
                                .child(format!("−{removed}")),
                        )
                        .child(
                            div().text_color(theme.text_muted).child(format!(
                                "{files} file{}",
                                if files == 1 { "" } else { "s" }
                            )),
                        ),
                )
                .child(
                    div().flex().child(
                        kit::outline_button(
                            "right-view-diff",
                            Some(Icon::Diff),
                            "View diff",
                            theme,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.show_panel(PaneTab::Diff, window, cx);
                        })),
                    ),
                )
                .children(self.render_pull_request(&chat_id, theme, cx))
                .into_any_element()
        };

        let close = kit::icon_button_sm("right-column-close", Icon::Close, theme)
            .tooltip(kit::tooltip("Hide (the top bar's Session button brings it back)"))
            .on_click(cx.listener(|this, _, _, cx| this.set_right_column(false, cx)));
        let mut column = div()
            .id("right-column")
            .flex()
            .flex_col()
            .flex_none()
            .w(px(RIGHT_COLUMN_W))
            .h_full()
            .gap(px(SPACE_MD))
            .p(px(SPACE_MD))
            .border_l_1()
            .border_color(theme.border)
            .overflow_y_scroll()
            .child(self.card(Card::Environment, Some(close.into_any_element()), env, theme, cx))
            .child(self.card(Card::Context, None, context, theme, cx))
            .child(self.card(Card::Changes, None, changes, theme, cx));
        if let Some(title) = tasks_card(running) {
            let hover = theme.bg_hover;
            column = column.child(
                kit::card(theme).child(
                    div()
                        .id("right-tasks")
                        .flex()
                        .items_center()
                        .gap(px(SPACE_SM))
                        .px(px(SMALL_CARD_PAD))
                        .py(px(SPACE_MD))
                        .rounded(px(RADIUS_LG))
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .text_size(px(TEXT_UI))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(icon(Icon::Loader).size(px(ICON_SM)).text_color(theme.accent_green))
                        .child(div().flex_1().child(title))
                        .child(
                            icon(Icon::ChevronRight).size(px(ICON_XS)).text_color(theme.text_faint),
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.show_panel(PaneTab::Tasks, window, cx);
                        })),
                ),
            );
        }
        // Where the pet can walk (Settings › Pet). Outside the scrolling
        // column, so it measures the column, not its content.
        let column = div()
            .relative()
            .flex()
            .flex_none()
            .h_full()
            .child(column)
            .child(crate::pets::track(crate::pets::SIDE_KEY));
        if open >= 1. {
            return Some(column.into_any_element());
        }
        // On its way in or out it keeps its full width, so no line of a card
        // breaks anew: the window's edge uncovers it.
        Some(
            div()
                .relative()
                .flex_none()
                .h_full()
                .w(px(RIGHT_COLUMN_W * open))
                .overflow_hidden()
                .child(column.absolute().top_0().left_0().opacity(open))
                .into_any_element(),
        )
    }

    /// A card: its header (title and chevron; `action` at the right) and,
    /// unless folded, its body.
    fn card(
        &self,
        card: Card,
        action: Option<AnyElement>,
        body: impl IntoElement,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let folded = self.right_folds.is_folded(card);
        let id = SharedString::from(format!("right-card-{}", card.key()));
        let hover = theme.text;
        kit::card(theme)
            .flex_none()
            .px(px(SMALL_CARD_PAD))
            .pt(px(SPACE_MD))
            .pb(px(if folded { SPACE_MD } else { SMALL_CARD_PAD }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .min_h(px(24.))
                    .child(
                        div()
                            .id(id.clone())
                            .group(id.clone())
                            .flex()
                            .items_center()
                            .gap(px(SPACE_XS))
                            .cursor_pointer()
                            .text_size(px(TEXT_UI))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(card.title())
                            .child(
                                icon(if folded { Icon::ChevronRight } else { Icon::ChevronDown })
                                    .size(px(ICON_XS))
                                    .text_color(theme.text_faint)
                                    .group_hover(id, move |s| s.text_color(hover)),
                            )
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.toggle_card(card, cx)),
                            ),
                    )
                    .child(div().flex_1())
                    .children(action),
            )
            .when(!folded, |c| c.child(div().pt(px(SPACE_SM)).child(body)))
    }
}

/// `icon  value · secondary`, one line.
fn row(glyph: Icon, value: String, secondary: Option<String>, theme: &Theme) -> impl IntoElement {
    let mark = icon(glyph).size(px(ICON_SM)).flex_none().text_color(theme.text_muted);
    row_with(mark.into_any_element(), value, secondary, theme)
}

/// The same with a mark of its own.
fn row_with(
    mark: AnyElement,
    value: String,
    secondary: Option<String>,
    theme: &Theme,
) -> impl IntoElement {
    // Cut values (a long branch or folder) show whole on hover.
    let full = match secondary.as_deref() {
        Some(s) if !s.is_empty() => format!("{value} · {s}"),
        _ => value.clone(),
    };
    div()
        .id(gpui::SharedString::from(format!("card-row-{full}")))
        .tooltip(bhippi_ui::kit::tooltip(full))
        .flex()
        .items_center()
        .gap(px(SPACE_MD))
        .min_h(px(24.))
        .w_full()
        .overflow_hidden()
        .text_size(px(TEXT_UI))
        .child(mark)
        .child(div().flex_none().max_w(px(150.)).ellipsis().child(value))
        .children(secondary.filter(|s| !s.is_empty()).map(|s| {
            div()
                .flex_1()
                .min_w_0()
                .ellipsis()
                .text_size(px(TEXT_META))
                .text_color(theme.text_muted)
                .child(format!("· {s}"))
        }))
        .child(div().w(px(SPACE_2XS)))
}

/// A muted line of text (the cards' and the Session panel's "No … yet").
pub(super) fn muted(text: impl Into<SharedString>, theme: &Theme) -> AnyElement {
    div().text_size(px(TEXT_UI)).text_color(theme.text_muted).child(text.into()).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_toggle_and_round_trip() {
        let mut folds = Folds::default();
        assert!(!folds.is_folded(Card::Context));
        folds.toggle(Card::Context);
        folds.toggle(Card::Changes);
        assert!(folds.is_folded(Card::Context));
        assert_eq!(folds.encode(), "context,changes");
        assert_eq!(Folds::decode(&folds.encode()), folds);
        folds.toggle(Card::Context);
        assert_eq!(folds.encode(), "changes");
        assert_eq!(Folds::decode("nope, changes ,"), folds);
        assert_eq!(Folds::decode(""), Folds::default());
        for card in Card::ALL {
            assert_eq!(Card::parse(card.key()), Some(card));
        }
    }

    #[test]
    fn column_shows_with_a_chat_and_tasks_only_while_running() {
        assert!(shown(true, true));
        assert!(!shown(true, false));
        assert!(!shown(false, true));
        assert_eq!(tasks_card(0), None);
        assert_eq!(tasks_card(2).as_deref(), Some("Tasks · 2 running"));
    }

    #[test]
    fn context_meter_bands() {
        assert_eq!(context_share(50, 100), Some((0.5, 0)));
        assert_eq!(context_share(75, 100), Some((0.75, 1)));
        assert_eq!(context_share(95, 100).map(|s| s.1), Some(2));
        assert_eq!(context_share(500, 100), Some((1., 2)));
        assert_eq!(context_share(5, 0), None);
    }
}
