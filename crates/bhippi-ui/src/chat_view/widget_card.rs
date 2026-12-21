//! Live widget cards in the chat (docs/chat-widgets-plan.md): a timer with
//! Start / Pause, Lap and Reset; a table sorted by clicking a column and
//! edited by clicking a cell; a checklist ticked by clicking a row.
//!
//! A button does not change the card itself: it asks the host
//! ([`ChatViewEvent::Widget`]), which applies the change once for every
//! client and writes it into the chat's log; the card redraws from that.
//! A running timer redraws every 100 ms only while it is on screen.

use std::time::Duration;

use bhippi_protocol::widgets::{self, Checklist, Table, Timer, Widget, WidgetCommand};
use gpui::{
    AnyElement, Context, Entity, Focusable, FontWeight, SharedString, Subscription, Window, div,
    prelude::*, px, relative,
};

use super::{ChatView, ChatViewEvent};
use crate::icons::{Icon, icon};
use crate::kit::{icon_button, icon_button_sm, tooltip};
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::{
    FONT_MONO, ICON_SM, RADIUS, RADIUS_LG, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_CAPS,
    TEXT_META, TEXT_UI, Theme,
};
use crate::transcript::WidgetCard;

/// How often a running timer redraws while on screen.
const TICK: Duration = Duration::from_millis(100);
/// The most laps a card lists (the newest); the AI reads them all.
const LAPS_SHOWN: usize = 8;

/// What a cell or "add" box being typed into will become.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum EditTarget {
    Cell { row: u32, column: usize },
    NewRow,
    NewItem,
}

/// A box open on a widget for typing.
pub(super) struct WidgetEdit {
    pub widget_id: String,
    pub target: EditTarget,
    pub input: Entity<TextInput>,
    _subscription: Subscription,
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl ChatView {
    pub(super) fn render_widget(
        &mut self,
        card: &WidgetCard,
        ix: usize,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (glyph, kind) = match &card.widget {
            Widget::Timer(_) => (Icon::Timer, "Timer"),
            Widget::Table(_) => (Icon::Grid, "Table"),
            Widget::Checklist(_) => (Icon::ListTodo, "Checklist"),
        };
        let title = match card.widget.title() {
            "" => kind.to_string(),
            title => title.to_string(),
        };
        let (status, body) = match &card.widget {
            Widget::Timer(timer) => self.timer_body(card, timer, ix, theme, cx),
            Widget::Table(table) => self.table_body(card, table, ix, theme, window, cx),
            Widget::Checklist(list) => self.checklist_body(card, list, ix, theme, window, cx),
        };
        let error = self.widget_errors.get(&card.id).cloned();
        div()
            .id(("widget", ix))
            .w_full()
            .flex()
            .flex_col()
            .rounded(px(RADIUS_LG))
            .border_1()
            .border_color(theme.border)
            .bg(theme.bg_raised)
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_MD))
                    .px(px(SPACE_LG))
                    .py(px(SPACE_MD))
                    .border_b_1()
                    .border_color(theme.border)
                    .child(icon(glyph).size(px(ICON_SM)).text_color(theme.accent))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(TEXT_UI))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text)
                            .child(title),
                    )
                    .child(status),
            )
            .child(body)
            .when_some(error, |el, error| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(SPACE_SM))
                        .px(px(SPACE_LG))
                        .py(px(SPACE_SM))
                        .bg(theme.danger_soft)
                        .text_size(px(TEXT_META))
                        .text_color(theme.danger)
                        .child(icon(Icon::AlertCircle).size(px(ICON_SM)).text_color(theme.danger))
                        .child(error),
                )
            })
            .into_any_element()
    }

    /// Asks the host to apply `command` to widget `id` at `revision`.
    fn widget_command(
        &mut self,
        card: &WidgetCard,
        command: WidgetCommand,
        cx: &mut Context<Self>,
    ) {
        self.widget_errors.remove(&card.id);
        cx.emit(ChatViewEvent::Widget {
            widget_id: card.id.clone(),
            revision: card.revision,
            command,
        });
        cx.notify();
    }

    /// The host could not apply a card's change: the card says why.
    pub fn set_widget_error(&mut self, widget_id: &str, error: String, cx: &mut Context<Self>) {
        self.widget_errors.insert(widget_id.to_string(), error);
        cx.notify();
    }

    fn schedule_widget_tick(&mut self, cx: &mut Context<Self>) {
        if self.widget_tick.is_some() {
            return;
        }
        self.widget_tick = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TICK).await;
            let _ = this.update(cx, |view, cx| {
                view.widget_tick = None;
                cx.notify();
            });
        }));
    }

    fn timer_body(
        &mut self,
        card: &WidgetCard,
        timer: &Timer,
        ix: usize,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> (AnyElement, AnyElement) {
        let watch = &timer.watch;
        let running = watch.running();
        if running {
            self.schedule_widget_tick(cx);
        }
        let elapsed = watch.elapsed_ms(now_ms());
        let state = if running {
            "Running"
        } else if elapsed > 0 {
            "Paused"
        } else {
            "Ready"
        };
        let status = div()
            .flex()
            .items_center()
            .gap(px(SPACE_XS))
            .text_size(px(TEXT_META))
            .text_color(if running { theme.success } else { theme.text_muted })
            .child(div().size(px(6.)).rounded_full().bg(if running {
                theme.success
            } else {
                theme.text_faint
            }))
            .child(state)
            .into_any_element();

        let button = |id: &str, glyph: Icon, tip: &'static str, on: bool| {
            icon_button(SharedString::from(format!("widget-{ix}-{id}")), glyph, false, theme)
                .tooltip(tooltip(tip))
                .when(!on, |b| b.opacity(0.4))
        };
        let start = {
            let card = card.clone();
            let (glyph, tip, command) = if running {
                (Icon::Pause, "Pause", WidgetCommand::Stop)
            } else {
                (Icon::Play, "Start", WidgetCommand::Start)
            };
            button("start", glyph, tip, true).on_click(cx.listener(move |view, _, _, cx| {
                view.widget_command(&card, command.clone(), cx);
            }))
        };
        let lap = {
            let card = card.clone();
            button("lap", Icon::Flag, "Lap", running).on_click(cx.listener(
                move |view, _, _, cx| {
                    if matches!(&card.widget, Widget::Timer(t) if t.watch.running()) {
                        view.widget_command(&card, WidgetCommand::Lap, cx);
                    }
                },
            ))
        };
        let reset = {
            let card = card.clone();
            button("reset", Icon::Refresh, "Reset", elapsed > 0).on_click(cx.listener(
                move |view, _, _, cx| view.widget_command(&card, WidgetCommand::Reset, cx),
            ))
        };
        let controls = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .p(px(2.))
            .rounded(px(RADIUS))
            .border_1()
            .border_color(theme.border)
            .bg(theme.bg)
            .child(start)
            .child(lap)
            .child(div().w(px(1.)).h(px(16.)).mx(px(2.)).bg(theme.border))
            .child(reset);

        let mut body =
            div().flex().flex_col().gap(px(SPACE_MD)).px(px(SPACE_LG)).py(px(SPACE_LG)).child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(SPACE_LG))
                    .child(
                        div()
                            .font_family(FONT_MONO)
                            .text_size(px(32.))
                            .line_height(relative(1.1))
                            .text_color(theme.text)
                            .child(widgets::clock(elapsed)),
                    )
                    .child(controls),
            );
        let laps = watch.laps();
        if !laps.is_empty() {
            let mut list =
                div().flex().flex_col().pt(px(SPACE_SM)).border_t_1().border_color(theme.border);
            for (n, lap) in laps.iter().enumerate().rev().take(LAPS_SHOWN) {
                list = list.child(pair(
                    format!("Lap {}", n + 1),
                    widgets::clock(lap.duration_ms),
                    lap.excluded,
                    theme,
                ));
            }
            if let Some(avg) = watch.average_ms() {
                list = list.child(pair(
                    "Average".into(),
                    widgets::clock(avg.round() as u64),
                    false,
                    theme,
                ));
            }
            body = body.child(list);
        }
        (status, body.into_any_element())
    }

    fn table_body(
        &mut self,
        card: &WidgetCard,
        table: &Table,
        ix: usize,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (AnyElement, AnyElement) {
        let status = meta(format!("{} rows", table.rows.len()), theme);
        let mut grid = div().flex().flex_col().text_size(px(TEXT_UI));
        // Header: click a column to sort by it; again to reverse.
        let mut head = div().flex().bg(theme.bg).border_b_1().border_color(theme.border);
        for (c, name) in table.columns.iter().enumerate() {
            let sorted = table.sort.filter(|(col, _)| *col == c).map(|(_, desc)| desc);
            let card = card.clone();
            head = head.child(
                div()
                    .id(SharedString::from(format!("widget-{ix}-col-{c}")))
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_XS))
                    .px(px(SPACE_LG))
                    .py(px(SPACE_SM))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.bg_hover))
                    .text_size(px(TEXT_CAPS))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if sorted.is_some() { theme.text } else { theme.text_muted })
                    .tooltip(tooltip("Sort by this column"))
                    .child(div().truncate().child(name.clone()))
                    .when_some(sorted, |el, desc| {
                        el.child(
                            icon(if desc { Icon::ChevronDown } else { Icon::ChevronUp })
                                .size(px(12.))
                                .text_color(theme.accent),
                        )
                    })
                    .on_click(cx.listener(move |view, _, _, cx| {
                        let descending = sorted == Some(false);
                        view.widget_command(
                            &card,
                            WidgetCommand::Sort { column: c, descending },
                            cx,
                        );
                    })),
            );
        }
        head = head.child(div().w(px(32.)));
        grid = grid.child(head);
        for row in &table.rows {
            let mut line = div()
                .id(SharedString::from(format!("widget-{ix}-row-{}", row.id)))
                .group("widget-row")
                .flex()
                .items_center()
                .border_b_1()
                .border_color(theme.border)
                .hover(|s| s.bg(theme.bg_hover));
            for (c, value) in row.cells.iter().enumerate() {
                let target = EditTarget::Cell { row: row.id, column: c };
                let cell = if let Some(input) = self.edit_input(&card.id, &target) {
                    div()
                        .id(SharedString::from(format!("widget-{ix}-cell-{}-{c}", row.id)))
                        .flex_1()
                        .min_w_0()
                        .px(px(SPACE_MD))
                        .py(px(2.))
                        .child(input)
                } else {
                    let (card, value) = (card.clone(), value.clone());
                    div()
                        .id(SharedString::from(format!("widget-{ix}-cell-{}-{c}", row.id)))
                        .flex_1()
                        .min_w_0()
                        .px(px(SPACE_LG))
                        .py(px(SPACE_SM))
                        .cursor_text()
                        .text_color(theme.text)
                        .child(div().truncate().child(if value.is_empty() {
                            " ".into()
                        } else {
                            value.clone()
                        }))
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.open_widget_edit(&card, target.clone(), &value, window, cx);
                        }))
                };
                line = line.child(cell);
            }
            let card = card.clone();
            let id = row.id;
            line = line.child(
                div()
                    .w(px(32.))
                    .flex()
                    .justify_center()
                    .invisible()
                    .group_hover("widget-row", |s| s.visible())
                    .child(
                        icon_button_sm(
                            SharedString::from(format!("widget-{ix}-del-{id}")),
                            Icon::Trash,
                            theme,
                        )
                        .tooltip(tooltip("Delete row"))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.widget_command(&card, WidgetCommand::DeleteRow { row: id }, cx);
                        })),
                    ),
            );
            grid = grid.child(line);
        }
        let footer = self.add_footer(card, EditTarget::NewRow, "Add row", ix, theme, window, cx);
        (status, grid.child(footer).into_any_element())
    }

    fn checklist_body(
        &mut self,
        card: &WidgetCard,
        list: &Checklist,
        ix: usize,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (AnyElement, AnyElement) {
        let done = list.done_count();
        let total = list.items.len();
        let status = meta(format!("{done} of {total}"), theme);
        let share = if total == 0 { 0. } else { done as f32 / total as f32 };
        let mut body = div().flex().flex_col().child(
            div()
                .h(px(2.))
                .w_full()
                .bg(theme.bg)
                .child(div().h_full().w(relative(share)).bg(theme.success)),
        );
        for item in &list.items {
            let card = card.clone();
            let (id, done) = (item.id, item.done);
            body = body.child(
                div()
                    .id(SharedString::from(format!("widget-{ix}-item-{id}")))
                    .group("widget-item")
                    .flex()
                    .items_center()
                    .gap(px(SPACE_MD))
                    .px(px(SPACE_LG))
                    .py(px(SPACE_SM))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.bg_hover))
                    .text_size(px(TEXT_UI))
                    .child(
                        icon(if done { Icon::CircleCheck } else { Icon::Circle })
                            .size(px(16.))
                            .text_color(if done { theme.success } else { theme.text_faint }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(if done { theme.text_muted } else { theme.text })
                            .when(done, |el| el.line_through())
                            .child(item.text.clone()),
                    )
                    .tooltip(tooltip(if done { "Mark not done" } else { "Mark done" }))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.widget_command(
                            &card,
                            WidgetCommand::SetDone { item: id, done: !done },
                            cx,
                        );
                    })),
            );
        }
        let footer = self.add_footer(card, EditTarget::NewItem, "Add item", ix, theme, window, cx);
        (status, body.child(footer).into_any_element())
    }

    /// The "+ Add …" line under a table or checklist, or its open box.
    #[allow(clippy::too_many_arguments)]
    fn add_footer(
        &mut self,
        card: &WidgetCard,
        target: EditTarget,
        label: &'static str,
        ix: usize,
        theme: &Theme,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(input) = self.edit_input(&card.id, &target) {
            return div().px(px(SPACE_LG)).py(px(SPACE_SM)).child(input).into_any_element();
        }
        let card = card.clone();
        div()
            .id(SharedString::from(format!("widget-{ix}-add")))
            .flex()
            .items_center()
            .gap(px(SPACE_SM))
            .px(px(SPACE_LG))
            .py(px(SPACE_SM))
            .cursor_pointer()
            .text_size(px(TEXT_META))
            .text_color(theme.text_muted)
            .hover(|s| s.bg(theme.bg_hover).text_color(theme.text))
            .child(icon(Icon::Plus).size(px(ICON_SM)).text_color(theme.text_muted))
            .child(label)
            .on_click(cx.listener(move |view, _, window, cx| {
                view.open_widget_edit(&card, target.clone(), "", window, cx);
            }))
            .into_any_element()
    }

    fn edit_input(&self, widget_id: &str, target: &EditTarget) -> Option<AnyElement> {
        let edit = self.widget_edit.as_ref()?;
        (edit.widget_id == widget_id && edit.target == *target)
            .then(|| div().w_full().child(edit.input.clone()).into_any_element())
    }

    /// Opens a box on a cell (or the add line); Enter applies it.
    fn open_widget_edit(
        &mut self,
        card: &WidgetCard,
        target: EditTarget,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let placeholder = match target {
            EditTarget::NewRow => "Values, separated by commas",
            EditTarget::NewItem => "New item",
            EditTarget::Cell { .. } => "",
        };
        let text = text.to_string();
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_max_lines(1, cx);
            input.set_compact(true);
            input.set_placeholder(placeholder, cx);
            input.set_text(text, cx);
            input
        });
        let widget_id = card.id.clone();
        let (card, edit_target) = (card.clone(), target.clone());
        let subscription = cx.subscribe(&input, move |view, _, event, cx| {
            if let TextInputEvent::Submit(text) = event {
                let command = match &edit_target {
                    EditTarget::Cell { row, column } => {
                        WidgetCommand::EditCell { row: *row, column: *column, value: text.clone() }
                    }
                    EditTarget::NewRow => WidgetCommand::AddRow {
                        cells: text.split(',').map(|c| c.trim().to_string()).collect(),
                    },
                    EditTarget::NewItem => WidgetCommand::AddItem { text: text.clone() },
                };
                view.widget_edit = None;
                if !text.trim().is_empty() || matches!(edit_target, EditTarget::Cell { .. }) {
                    view.widget_command(&card, command, cx);
                }
                cx.notify();
            }
        });
        window.focus(&input.focus_handle(cx));
        self.widget_edit =
            Some(WidgetEdit { widget_id, target, input, _subscription: subscription });
        cx.notify();
    }
}

/// A muted label and a clear value on one line.
fn pair(label: String, value: String, struck: bool, theme: &Theme) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .py(px(3.))
        .text_size(px(TEXT_META))
        .child(div().text_color(theme.text_muted).child(label))
        .child(
            div()
                .font_family(FONT_MONO)
                .text_color(if struck { theme.text_faint } else { theme.text })
                .when(struck, |el| el.line_through())
                .child(value),
        )
}

fn meta(text: String, theme: &Theme) -> AnyElement {
    div().text_size(px(TEXT_META)).text_color(theme.text_muted).child(text).into_any_element()
}
