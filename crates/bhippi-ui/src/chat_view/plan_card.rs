//! The task list card, like Claude's app: one row per task behind a status
//! mark (a dashed ring while pending, a spinner while in progress, a filled
//! check when done), the current task in the text colour with what the agent
//! says it is doing (`activeForm`), done ones muted, and "1 subagent working"
//! under a row whose subagents still run.
//!
//! While a turn runs its newest list is pinned just above the composer (it
//! folds to one line on a click), so the plan is always in view; the
//! transcript leaves that card out meanwhile. A finished turn shows its list
//! folded to "Tasks · 5 of 5 done ›", opening into the whole card.

use bhippi_protocol::{PlanItem, PlanItemStatus};
use gpui::{
    AnyElement, Context, FontWeight, SharedString, Stateful, div, prelude::*, px, relative,
};

use super::{COLUMN_WIDTH, ChatView, chevron};
use crate::icons::{Icon, icon};
use crate::theme::{RADIUS_LG, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_META, TEXT_UI, Theme};

/// The pinned card shows at most this many rows (a window around the
/// current task); the rest are counted ("2 more done", "3 more").
pub const DOCK_ROWS: usize = 6;

/// "2 of 5 done".
pub fn done_label(items: &[PlanItem]) -> String {
    let done = items.iter().filter(|i| i.status == PlanItemStatus::Completed).count();
    format!("{done} of {} done", items.len())
}

/// What a row says: the `activeForm` while in progress, else the task.
pub fn row_label(item: &PlanItem) -> String {
    match (item.status, item.active_form.as_deref().map(str::trim)) {
        (PlanItemStatus::InProgress, Some(doing)) if !doing.is_empty() => doing.to_string(),
        _ => item.content.clone(),
    }
}

/// "1 subagent working", "3 subagents working".
pub fn subagents_label(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some("1 subagent working".into()),
        n => Some(format!("{n} subagents working")),
    }
}

/// The rows a card `max` rows tall shows: a window that keeps the current
/// task (else the first unfinished one) in view with one done task above
/// it when there is room. Returns the range and how many rows are left out
/// before and after it.
pub fn window(items: &[PlanItem], max: usize) -> (std::ops::Range<usize>, usize, usize) {
    let len = items.len();
    if len <= max || max == 0 {
        return (0..len, 0, 0);
    }
    let focus = items
        .iter()
        .position(|i| i.status == PlanItemStatus::InProgress)
        .or_else(|| items.iter().position(|i| i.status == PlanItemStatus::Pending))
        .unwrap_or(len - 1);
    let start = focus.saturating_sub(1).min(len - max);
    (start..start + max, start, len - start - max)
}

/// A task's 15 px mark: dashed ring (pending), spinner (in progress,
/// turning while `spinning`), filled check (done).
fn mark(status: PlanItemStatus, id: SharedString, spinning: bool, theme: &Theme) -> AnyElement {
    let size = 15.;
    match status {
        PlanItemStatus::Pending => {
            icon(Icon::CircleDashed).size(px(size)).text_color(theme.text_faint).into_any_element()
        }
        PlanItemStatus::InProgress => crate::status::spinner(id, size, theme.text, spinning),
        PlanItemStatus::Completed => div()
            .flex()
            .items_center()
            .justify_center()
            .size(px(size))
            .rounded_full()
            .bg(theme.text_faint)
            .child(icon(Icon::Check).size(px(10.)).text_color(theme.bg))
            .into_any_element(),
    }
}

/// One task row, with its "N subagents working" line under it.
fn task_row(
    item: &PlanItem,
    id: SharedString,
    spinning: bool,
    subagents: usize,
    theme: &Theme,
) -> impl IntoElement {
    let text = div().flex_1().min_w_0().text_size(px(14.)).line_height(relative(1.45));
    let text = match item.status {
        PlanItemStatus::Completed => text.text_color(theme.text_faint),
        PlanItemStatus::InProgress => text.text_color(theme.text).font_weight(FontWeight::MEDIUM),
        PlanItemStatus::Pending => text.text_color(theme.text_muted),
    };
    let row = div()
        .flex()
        .items_start()
        .gap(px(10.))
        .child(div().flex_none().pt(px(3.)).child(mark(item.status, id, spinning, theme)))
        .child(text.child(row_label(item)));
    let below = subagents_label(subagents).map(|label| {
        div()
            .flex()
            .items_center()
            .gap(px(SPACE_SM))
            // Under the text, past the 15 px mark and its gap.
            .pl(px(25.))
            .text_size(px(TEXT_META))
            .text_color(theme.text_faint)
            .child(icon(Icon::Agent).size(px(12.)).text_color(theme.text_faint))
            .child(label)
    });
    div().flex().flex_col().gap(px(2.)).child(row).children(below)
}

/// A muted line for rows a window leaves out.
fn more_line(count: usize, done: bool, theme: &Theme) -> Option<impl IntoElement> {
    (count > 0).then(|| {
        div().pl(px(25.)).text_size(px(TEXT_META)).text_color(theme.text_faint).child(if done {
            format!("{count} more done")
        } else {
            format!("{count} more")
        })
    })
}

/// The card's frame.
fn frame(theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .w_full()
        .rounded(px(RADIUS_LG))
        .border_1()
        .border_color(theme.border)
        .bg(theme.panel)
}

/// The header: list icon · "Tasks" · "2 of 5 done" · chevron.
fn header(items: &[PlanItem], open: bool, theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(SPACE_MD))
        .child(icon(Icon::ListTodo).flex_none().size(px(14.)).text_color(theme.text_faint))
        .child(
            div()
                .flex_1()
                .text_size(px(TEXT_UI))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child("Tasks"),
        )
        .child(
            div()
                .flex_none()
                .text_size(px(TEXT_META))
                .text_color(theme.text_faint)
                .child(done_label(items)),
        )
        .child(chevron(open, theme.text_faint))
}

/// The whole card: header and every row (`max` rows at most).
pub fn card(
    items: &[PlanItem],
    key: &str,
    spinning: bool,
    open: bool,
    max: usize,
    subagents: &dyn Fn(&str) -> usize,
    theme: &Theme,
) -> gpui::Div {
    let (range, before, after) = window(items, max);
    frame(theme)
        .gap(px(SPACE_SM + 1.))
        .px(px(14.))
        .py(px(SPACE_LG))
        .child(header(items, open, theme).pb(px(SPACE_XS)))
        .children(more_line(before, true, theme))
        .children(items[range.clone()].iter().zip(range).map(|(item, row)| {
            let count =
                if item.status == PlanItemStatus::Completed { 0 } else { subagents(&item.content) };
            task_row(
                item,
                SharedString::from(format!("task-spin-{key}-{row}")),
                spinning,
                count,
                theme,
            )
        }))
        .children(more_line(after, false, theme))
}

/// A finished turn's list folded to one line: "Tasks · 5 of 5 done ›".
fn folded_line(items: &[PlanItem], theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(SPACE_MD))
        .text_size(px(TEXT_UI))
        .text_color(theme.text_muted)
        .child(icon(Icon::ListTodo).flex_none().size(px(14.)).text_color(theme.text_faint))
        .child(format!("Tasks · {}", done_label(items)))
        .child(icon(Icon::ChevronRight).size(px(12.)).text_color(theme.text_faint))
}

/// The pinned card folded: the current task with its spinner, the count
/// and a chevron to open it again.
fn folded_dock(items: &[PlanItem], spinning: bool, theme: &Theme) -> gpui::Div {
    let current = items.iter().find(|i| i.status == PlanItemStatus::InProgress);
    let (lead, label) = match current {
        Some(item) => {
            (crate::status::spinner("task-dock-spin", 14., theme.text, spinning), row_label(item))
        }
        None => (
            icon(Icon::ListTodo).size(px(14.)).text_color(theme.text_faint).into_any_element(),
            "Tasks".to_string(),
        ),
    };
    frame(theme).px(px(14.)).py(px(SPACE_MD + 1.)).child(
        div()
            .flex()
            .items_center()
            .gap(px(SPACE_MD))
            .child(div().flex_none().child(lead))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(TEXT_UI))
                    .text_color(theme.text)
                    .child(label),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_faint)
                    .child(done_label(items)),
            )
            .child(icon(Icon::ChevronUp).size(px(12.)).text_color(theme.text_faint)),
    )
}

impl ChatView {
    /// The task list pinned above the composer: the newest list of the
    /// running turn (not in the small Orchestrator host).
    pub(super) fn pinned_plan_ix(&self) -> Option<usize> {
        if self.compact || !self.busy() {
            return None;
        }
        let ix = self.transcript.plan_ix()?;
        let span = self.spans.last().filter(|span| !span.finished)?;
        let shown = matches!(self.transcript.items().get(ix),
            Some(crate::transcript::TranscriptItem::Plan(items)) if !items.is_empty());
        (span.contains(ix) && shown).then_some(ix)
    }

    /// A task list in the transcript: the whole card while its turn runs
    /// (the small host, which pins nothing), else folded until opened.
    pub(super) fn render_plan_item(
        &mut self,
        items: &[PlanItem],
        ix: usize,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let live = self.busy() && self.spans.last().is_some_and(|s| !s.finished && s.contains(ix));
        let key = format!("plan:{ix}");
        let spinning = live && crate::status::motion(cx);
        let transcript = &self.transcript;
        let subagents =
            |content: &str| if live { transcript.subagents_working_on(content) } else { 0 };
        if live {
            return card(items, &ix.to_string(), spinning, true, usize::MAX, &subagents, theme)
                .into_any_element();
        }
        let open = self.expanded.contains(&key);
        let body: Stateful<gpui::Div> = if open {
            card(items, &ix.to_string(), false, true, usize::MAX, &subagents, theme)
                .id(SharedString::from(format!("plan-card-{ix}")))
                .cursor_pointer()
        } else {
            folded_line(items, theme)
                .id(SharedString::from(format!("plan-card-{ix}")))
                .cursor_pointer()
                .hover(|s| s.opacity(0.85))
        };
        body.on_click(cx.listener(move |this, _, _, cx| this.toggle(&key, ix, cx)))
            .into_any_element()
    }

    /// The running turn's task list, just above the composer (and the live
    /// line), in the readable column.
    pub(super) fn render_pinned_plan(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let ix = self.pinned_plan_ix()?;
        let crate::transcript::TranscriptItem::Plan(items) = self.transcript.items().get(ix)?
        else {
            return None;
        };
        let spinning = crate::status::motion(cx);
        let folded = self.plan_dock_folded;
        let transcript = &self.transcript;
        let subagents = |content: &str| transcript.subagents_working_on(content);
        let body = if folded {
            folded_dock(items, spinning, theme)
        } else {
            card(items, "dock", spinning, true, DOCK_ROWS, &subagents, theme)
        };
        Some(
            div()
                .flex()
                .flex_none()
                .justify_center()
                .w_full()
                .px_6()
                .pb(px(SPACE_SM))
                .child(
                    body.id("plan-dock")
                        .max_w(px(COLUMN_WIDTH))
                        .cursor_pointer()
                        .tooltip(crate::kit::tooltip(if folded {
                            "Show the task list"
                        } else {
                            "Fold the task list"
                        }))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.plan_dock_folded = !this.plan_dock_folded;
                            cx.notify();
                        })),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use bhippi_protocol::{AgentEvent, ChatStatus, TaskKind};

    use super::*;
    use crate::transcript::Transcript;

    fn item(content: &str, status: PlanItemStatus) -> PlanItem {
        PlanItem { content: content.into(), status, active_form: Some(format!("Doing {content}")) }
    }

    #[test]
    fn labels_follow_the_reference() {
        let items = [
            item("a", PlanItemStatus::Completed),
            item("b", PlanItemStatus::InProgress),
            item("c", PlanItemStatus::Pending),
        ];
        assert_eq!(done_label(&items), "1 of 3 done");
        assert_eq!(row_label(&items[1]), "Doing b");
        assert_eq!(row_label(&items[2]), "c");
        assert_eq!(subagents_label(0), None);
        assert_eq!(subagents_label(1).as_deref(), Some("1 subagent working"));
        assert_eq!(subagents_label(3).as_deref(), Some("3 subagents working"));
    }

    #[test]
    fn the_window_keeps_the_current_task_in_view() {
        let mut items: Vec<_> =
            (0..10).map(|n| item(&n.to_string(), PlanItemStatus::Pending)).collect();
        assert_eq!(window(&items, 6), (0..6, 0, 4));
        for i in &mut items[..7] {
            i.status = PlanItemStatus::Completed;
        }
        items[7].status = PlanItemStatus::InProgress;
        assert_eq!(window(&items, 6), (4..10, 4, 0));
        items[7].status = PlanItemStatus::Completed;
        items[8].status = PlanItemStatus::Completed;
        items[9].status = PlanItemStatus::Completed;
        assert_eq!(window(&items, 6), (4..10, 4, 0));
        assert_eq!(window(&items[..3], 6), (0..3, 0, 0));
        // A focus in the middle: one done row above it.
        let mut items: Vec<_> =
            (0..10).map(|n| item(&n.to_string(), PlanItemStatus::Pending)).collect();
        items[0].status = PlanItemStatus::Completed;
        items[1].status = PlanItemStatus::Completed;
        items[2].status = PlanItemStatus::Completed;
        items[3].status = PlanItemStatus::InProgress;
        assert_eq!(window(&items, 6), (2..8, 2, 2));
    }

    fn started(task_id: &str, kind: TaskKind) -> AgentEvent {
        AgentEvent::TaskStarted {
            task_id: task_id.into(),
            kind,
            description: "Find the callers".into(),
            subagent_type: None,
            model: None,
            started_at_ms: None,
            stoppable: false,
        }
    }

    #[test]
    fn subagents_count_under_the_task_in_progress_when_they_started() {
        let plan = |second: PlanItemStatus| AgentEvent::PlanUpdate {
            items: vec![
                item("a", PlanItemStatus::Completed),
                item("b", second),
                item("c", PlanItemStatus::Pending),
            ],
        };
        let mut t = Transcript::from_events(&[
            AgentEvent::UserMessage { message_id: "u1".into(), text: "go".into(), files: vec![] },
            AgentEvent::Status { status: ChatStatus::Running },
            plan(PlanItemStatus::InProgress),
            started("s1", TaskKind::Agent),
            started("s2", TaskKind::Agent),
            started("cmd", TaskKind::Command),
        ]);
        assert_eq!(t.subagents_working_on("b"), 2);
        assert_eq!(t.subagents_working_on("a"), 0);
        t.apply(&AgentEvent::TaskEnded {
            task_id: "s1".into(),
            status: bhippi_protocol::TaskStatus::Completed,
            duration_ms: Some(10),
            summary: None,
        });
        assert_eq!(t.subagents_working_on("b"), 1);
        // A subagent started with no task in progress belongs to no row.
        t.apply(&plan(PlanItemStatus::Completed));
        t.apply(&started("s3", TaskKind::Agent));
        assert_eq!(t.subagents_working_on("b"), 1);
        assert_eq!(t.subagents_working_on("c"), 0);
    }
}
