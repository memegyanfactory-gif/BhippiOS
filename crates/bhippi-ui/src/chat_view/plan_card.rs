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

use std::collections::HashMap;
use std::time::Instant;

use bhippi_protocol::{PlanItem, PlanItemStatus};
use gpui::{
    AnyElement, Context, FontWeight, SharedString, Stateful, div, prelude::*, px, relative,
};

use super::{COLUMN_WIDTH, ChatView, chevron};
use crate::icons::{Icon, icon};
use crate::theme::{RADIUS_LG, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_META, TEXT_UI, Theme};

/// The pinned card is at most about this many rows tall; a longer list
/// scrolls inside it (every task can be reached), kept on the current task.
pub const DOCK_ROWS: usize = 6;

/// A task row's height (one line of 14 px text at 1.45) and the gap
/// between rows, for the scrolling list's height.
const ROW_H: f32 = 20.3;

/// The scrolling list's height: `DOCK_ROWS` rows and half of the next, so
/// a cut row shows there is more.
fn dock_height() -> f32 {
    let gap = SPACE_SM + 1.;
    (DOCK_ROWS as f32 + 0.5) * (ROW_H + gap)
}

/// The row a long list is scrolled to: the task in progress, else the
/// first one not done, else the last.
pub fn focus_row(items: &[PlanItem]) -> Option<usize> {
    items
        .iter()
        .position(|i| i.status == PlanItemStatus::InProgress)
        .or_else(|| items.iter().position(|i| i.status == PlanItemStatus::Pending))
        .or(items.len().checked_sub(1))
}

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

/// What the live card remembers between frames to animate its changes:
/// rows that are new fade and slide in, a task just finished pops its check
/// with a green flash, the bar glides to the new count, and "Plan updated"
/// shows when the agent rewrites the list mid-work. Pure state and maths;
/// the timings come from [`crate::motion`].
#[derive(Debug, Default)]
pub struct PlanMotion {
    /// The list it watches (its place in the transcript).
    ix: Option<usize>,
    seen: Vec<(String, PlanItemStatus)>,
    /// When each new row starts entering.
    entered: HashMap<String, Instant>,
    /// When each task was seen finished.
    completed: HashMap<String, Instant>,
    /// When the agent last rewrote the list (rows added, dropped or reworded).
    replanned: Option<Instant>,
    bar_from: f32,
    bar_to: f32,
    bar_at: Option<Instant>,
}

/// How many lists' animation state a chat keeps (the newest ones).
const PLAN_MOTIONS_KEPT: usize = 4;

/// The animation state of the list at `ix`. Each list has its own, so two
/// live lists in one turn (a message sent mid-turn starts a new one) no
/// longer reset each other every frame and draw their rows invisible.
pub fn plan_motion_for(motions: &mut HashMap<usize, PlanMotion>, ix: usize) -> &mut PlanMotion {
    if !motions.contains_key(&ix)
        && motions.len() >= PLAN_MOTIONS_KEPT
        && let Some(&oldest) = motions.keys().min()
    {
        motions.remove(&oldest);
    }
    motions.entry(ix).or_default()
}

fn done_fraction(items: &[PlanItem]) -> f32 {
    let done = items.iter().filter(|i| i.status == PlanItemStatus::Completed).count();
    if items.is_empty() { 0. } else { done as f32 / items.len() as f32 }
}

impl PlanMotion {
    /// Notes the list as drawn at `now`; changes since the last frame start
    /// their animations. `ix`: which list (another one starts afresh).
    pub fn observe(&mut self, ix: usize, items: &[PlanItem], now: Instant) {
        let fresh = self.ix != Some(ix);
        if fresh {
            *self = Self { ix: Some(ix), ..Self::default() };
        }
        let same = self.seen.len() == items.len()
            && self.seen.iter().zip(items).all(|(s, i)| s.0 == i.content && s.1 == i.status);
        if same {
            return;
        }
        let known = |content: &str| self.seen.iter().find(|s| s.0 == content).map(|s| s.1);
        let mut entered = Vec::new();
        let mut completed = Vec::new();
        for item in items {
            match known(&item.content) {
                None => entered.push(item.content.clone()),
                Some(before)
                    if before != PlanItemStatus::Completed
                        && item.status == PlanItemStatus::Completed =>
                {
                    completed.push(item.content.clone());
                }
                Some(_) => {}
            }
        }
        let dropped = self.seen.iter().any(|s| !items.iter().any(|i| i.content == s.0));
        // The first list is the plan itself, not a change of plan.
        if !fresh && !self.seen.is_empty() && (dropped || !entered.is_empty()) {
            self.replanned = Some(now);
        }
        for (n, content) in entered.into_iter().enumerate() {
            self.entered.insert(content, crate::motion::stagger(now, n));
        }
        for content in completed {
            self.completed.insert(content, now);
        }
        self.bar_from = self.bar(now);
        self.bar_to = done_fraction(items);
        self.bar_at = Some(now);
        self.seen = items.iter().map(|i| (i.content.clone(), i.status)).collect();
        self.entered.retain(|k, _| items.iter().any(|i| i.content == *k));
        self.completed.retain(|k, _| items.iter().any(|i| i.content == *k));
    }

    /// The bar's fill now, 0–1.
    pub fn bar(&self, now: Instant) -> f32 {
        match self.bar_at {
            Some(at) => {
                crate::motion::lerp(self.bar_from, self.bar_to, crate::motion::PROGRESS.at(at, now))
            }
            None => self.bar_to,
        }
    }

    /// How far a row has entered, 0–1 (1 for rows that were always there).
    pub fn enter(&self, content: &str, now: Instant) -> f32 {
        self.entered.get(content).map_or(1., |at| crate::motion::ENTER.at(*at, now))
    }

    /// A finished task's check: its scale (pops past 1 and settles) and how
    /// green it still is, 1 → 0.
    pub fn pop(&self, content: &str, now: Instant) -> (f32, f32) {
        match self.completed.get(content) {
            Some(at) => (
                crate::motion::lerp(0.4, 1., crate::motion::POP.at(*at, now)),
                crate::motion::FLASH.remaining(*at, now),
            ),
            None => (1., 0.),
        }
    }

    /// How visible "Plan updated" is, 0–1.
    pub fn notice(&self, now: Instant) -> f32 {
        self.replanned.map_or(0., |at| crate::motion::notice(now.saturating_duration_since(at)))
    }

    /// Something is still moving: the view asks for another frame.
    pub fn animating(&self, now: Instant) -> bool {
        use crate::motion::{ENTER, FLASH, PROGRESS, dur};
        self.entered.values().any(|at| ENTER.running(*at, now))
            || self.completed.values().any(|at| FLASH.running(*at, now))
            || self.bar_at.is_some_and(|at| PROGRESS.running(at, now))
            || self.replanned.is_some_and(|at| now < at + dur::NOTICE)
    }
}

/// The live card's motion state at this frame.
#[derive(Clone, Copy)]
pub struct Fx<'a> {
    pub motion: &'a PlanMotion,
    pub now: Instant,
}

/// A task's 15 px mark: dashed ring (pending), spinner (in progress,
/// turning while `spinning`), filled check (done; it pops in green when the
/// task was just finished).
fn mark(
    item: &PlanItem,
    id: SharedString,
    spinning: bool,
    fx: Option<Fx>,
    theme: &Theme,
) -> AnyElement {
    let status = item.status;
    let size = 15.;
    match status {
        PlanItemStatus::Pending => {
            icon(Icon::CircleDashed).size(px(size)).text_color(theme.text_faint).into_any_element()
        }
        PlanItemStatus::InProgress => crate::status::spinner(id, size, theme.text, spinning),
        PlanItemStatus::Completed => {
            let (scale, flash) = fx.map_or((1., 0.), |fx| fx.motion.pop(&item.content, fx.now));
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(size))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(size * scale))
                        .rounded_full()
                        .bg(crate::theme::mix(theme.text_faint, theme.accent_green, flash))
                        .child(icon(Icon::Check).size(px(10. * scale)).text_color(theme.bg)),
                )
                .into_any_element()
        }
    }
}

/// One task row, with its "N subagents working" line under it.
fn task_row(
    item: &PlanItem,
    id: SharedString,
    spinning: bool,
    subagents: usize,
    fx: Option<Fx>,
    theme: &Theme,
) -> impl IntoElement {
    let enter = fx.map_or(1., |fx| fx.motion.enter(&item.content, fx.now));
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
        .child(div().flex_none().pt(px(3.)).child(mark(item, id, spinning, fx, theme)))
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
    // A new row fades in and slides into place from the left.
    div()
        .relative()
        .left(px((enter - 1.) * 10.))
        .opacity(enter.clamp(0., 1.))
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(row)
        .children(below)
}

/// The thin bar under the header: how much of the list is done.
fn progress_bar(fill: f32, theme: &Theme) -> gpui::Div {
    let fill = fill.clamp(0., 1.);
    div().w_full().h(px(2.)).rounded_full().bg(theme.border).overflow_hidden().child(
        div().h_full().w(relative(fill)).rounded_full().bg(if fill >= 1. {
            theme.accent_green
        } else {
            theme.text_muted
        }),
    )
}

/// "Plan updated": shown for a moment when the agent rewrites the list.
fn replanned_tag(opacity: f32, theme: &Theme) -> Option<gpui::Div> {
    (opacity > 0.01).then(|| {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(5.))
            .opacity(opacity)
            .text_size(px(TEXT_META))
            .text_color(theme.text_muted)
            .child(div().size(px(5.)).rounded_full().bg(theme.accent_green))
            .child("Plan updated")
    })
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
fn header(items: &[PlanItem], open: bool, fx: Option<Fx>, theme: &Theme) -> gpui::Div {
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
        .children(fx.and_then(|fx| replanned_tag(fx.motion.notice(fx.now), theme)))
        .child(
            div()
                .flex_none()
                .text_size(px(TEXT_META))
                .text_color(theme.text_faint)
                .child(done_label(items)),
        )
        .child(chevron(open, theme.text_faint))
}

/// The whole card: header and every row (`max` rows at most). With
/// `scroll`, every row instead, in a list that scrolls once it is taller
/// than [`DOCK_ROWS`] rows.
#[allow(clippy::too_many_arguments)]
pub fn card(
    items: &[PlanItem],
    key: &str,
    spinning: bool,
    open: bool,
    max: usize,
    subagents: &dyn Fn(&str) -> usize,
    fx: Option<Fx>,
    scroll: Option<&gpui::ScrollHandle>,
    theme: &Theme,
) -> gpui::Div {
    let fill = fx.map_or_else(|| done_fraction(items), |fx| fx.motion.bar(fx.now));
    if let Some(scroll) = scroll {
        let rows = items.iter().enumerate().map(|(row, item)| {
            let count =
                if item.status == PlanItemStatus::Completed { 0 } else { subagents(&item.content) };
            task_row(
                item,
                SharedString::from(format!("task-spin-{key}-{row}")),
                spinning,
                count,
                fx,
                theme,
            )
        });
        return frame(theme)
            .gap(px(SPACE_SM + 1.))
            .px(px(14.))
            .py(px(SPACE_LG))
            .child(header(items, open, fx, theme))
            .child(div().pb(px(SPACE_XS)).child(progress_bar(fill, theme)))
            .children(
                fx.filter(|fx| fx.motion.animating(fx.now))
                    .map(|_| crate::status::redraw_on_tick()),
            )
            .child(
                div()
                    .id(SharedString::from(format!("task-rows-{key}")))
                    .flex()
                    .flex_col()
                    .gap(px(SPACE_SM + 1.))
                    .max_h(px(dock_height()))
                    .overflow_y_scroll()
                    .track_scroll(scroll)
                    .children(rows),
            );
    }
    let (range, before, after) = window(items, max);
    frame(theme)
        .gap(px(SPACE_SM + 1.))
        .px(px(14.))
        .py(px(SPACE_LG))
        .child(header(items, open, fx, theme))
        .child(div().pb(px(SPACE_XS)).child(progress_bar(fill, theme)))
        // Frames for as long as something in the card moves.
        .children(
            fx.filter(|fx| fx.motion.animating(fx.now)).map(|_| crate::status::redraw_on_tick()),
        )
        .children(more_line(before, true, theme))
        .children(items[range.clone()].iter().zip(range).map(|(item, row)| {
            let count =
                if item.status == PlanItemStatus::Completed { 0 } else { subagents(&item.content) };
            task_row(
                item,
                SharedString::from(format!("task-spin-{key}-{row}")),
                spinning,
                count,
                fx,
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
fn folded_dock(items: &[PlanItem], spinning: bool, fx: Option<Fx>, theme: &Theme) -> gpui::Div {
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
            .children(fx.and_then(|fx| replanned_tag(fx.motion.notice(fx.now), theme)))
            .children(
                fx.filter(|fx| fx.motion.animating(fx.now))
                    .map(|_| crate::status::redraw_on_tick()),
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
            let now = Instant::now();
            let mut motions = self.plan_motion.borrow_mut();
            let motion = plan_motion_for(&mut motions, ix);
            motion.observe(ix, items, now);
            let fx = spinning.then_some(Fx { motion: &*motion, now });
            return card(
                items,
                &ix.to_string(),
                spinning,
                true,
                usize::MAX,
                &subagents,
                fx,
                None,
                theme,
            )
            .into_any_element();
        }
        let open = self.expanded.contains(&key);
        let body: Stateful<gpui::Div> = if open {
            card(items, &ix.to_string(), false, true, usize::MAX, &subagents, None, None, theme)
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
        let now = Instant::now();
        let mut motions = self.plan_motion.borrow_mut();
        let motion = plan_motion_for(&mut motions, ix);
        motion.observe(ix, items, now);
        let fx = spinning.then_some(Fx { motion: &*motion, now });
        // A long list scrolls inside the card; it follows the current task
        // whenever that changes (the user's own scrolling is left alone).
        let focus = focus_row(items);
        if self.plan_dock_focus.replace(focus) != focus
            && let Some(row) = focus
        {
            self.plan_dock_scroll.scroll_to_item(row);
        }
        let body = if folded {
            folded_dock(items, spinning, fx, theme)
        } else {
            card(
                items,
                "dock",
                spinning,
                true,
                DOCK_ROWS,
                &subagents,
                fx,
                Some(&self.plan_dock_scroll),
                theme,
            )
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

    /// Two live lists drawn in the same frames each keep their own state:
    /// their rows finish entering (they used to reset each other forever).
    #[test]
    fn two_live_lists_do_not_reset_each_other() {
        let t0 = Instant::now();
        let mut motions = HashMap::new();
        let a = vec![item("a", PlanItemStatus::InProgress)];
        let b = vec![item("b", PlanItemStatus::Pending)];
        for frame in 0..10u32 {
            let now = t0 + std::time::Duration::from_secs(u64::from(frame));
            plan_motion_for(&mut motions, 3).observe(3, &a, now);
            plan_motion_for(&mut motions, 9).observe(9, &b, now);
        }
        let later = t0 + std::time::Duration::from_secs(10);
        assert_eq!(plan_motion_for(&mut motions, 3).enter("a", later), 1.);
        assert_eq!(plan_motion_for(&mut motions, 9).enter("b", later), 1.);
        assert!(!plan_motion_for(&mut motions, 9).animating(later));
        for ix in 20..30 {
            plan_motion_for(&mut motions, ix);
        }
        assert!(motions.len() <= PLAN_MOTIONS_KEPT);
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
    fn a_long_list_scrolls_to_the_current_task() {
        let items = [
            item("a", PlanItemStatus::Completed),
            item("b", PlanItemStatus::Completed),
            item("c", PlanItemStatus::InProgress),
            item("d", PlanItemStatus::Pending),
        ];
        assert_eq!(focus_row(&items), Some(2));
        // Nothing in progress: the first task still to do.
        let waiting = [item("a", PlanItemStatus::Completed), item("b", PlanItemStatus::Pending)];
        assert_eq!(focus_row(&waiting), Some(1));
        // All done: the last one. No tasks: nothing.
        assert_eq!(focus_row(&[item("a", PlanItemStatus::Completed)]), Some(0));
        assert_eq!(focus_row(&[]), None);
        // The list is tall enough for its rows and shows a cut one.
        assert!(dock_height() > DOCK_ROWS as f32 * ROW_H);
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

    #[test]
    fn the_live_card_animates_what_changed() {
        use std::time::Duration;
        let t0 = Instant::now();
        let mut m = PlanMotion::default();
        let mut items =
            vec![item("a", PlanItemStatus::InProgress), item("b", PlanItemStatus::Pending)];
        // The first list: rows enter one after another; no "Plan updated".
        m.observe(7, &items, t0);
        assert_eq!(m.enter("a", t0), 0.);
        assert!(m.enter("b", t0 + crate::motion::dur::STAGGER / 2) == 0.);
        assert_eq!(m.notice(t0 + Duration::from_millis(500)), 0.);
        assert!(m.animating(t0));
        let t1 = t0 + Duration::from_secs(5);
        assert_eq!(m.enter("a", t1), 1.);
        assert!(!m.animating(t1));

        // A task is finished: its check pops, the bar glides from 0 to 1/2.
        items[0].status = PlanItemStatus::Completed;
        items[1].status = PlanItemStatus::InProgress;
        m.observe(7, &items, t1);
        let (scale, flash) = m.pop("a", t1);
        assert!(scale < 0.5 && flash > 0.99);
        assert_eq!(m.bar(t1), 0.);
        let t2 = t1 + Duration::from_secs(5);
        assert_eq!(m.pop("a", t2), (1., 0.));
        assert!((m.bar(t2) - 0.5).abs() < 1e-3);
        assert_eq!(m.notice(t1 + Duration::from_millis(500)), 0.);

        // The agent re-plans: a new step appears and says so.
        items.push(item("c", PlanItemStatus::Pending));
        m.observe(7, &items, t2);
        assert!(m.notice(t2 + Duration::from_millis(600)) > 0.9);
        assert_eq!(m.enter("c", t2), 0.);
        assert_eq!(m.enter("b", t2), 1.);
        // The same list drawn again changes nothing.
        let t3 = t2 + Duration::from_secs(10);
        m.observe(7, &items, t3);
        assert!(!m.animating(t3));

        // Another turn's list starts afresh, without "Plan updated".
        m.observe(9, &[item("x", PlanItemStatus::Pending)], t3);
        assert_eq!(m.notice(t3 + Duration::from_millis(600)), 0.);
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
