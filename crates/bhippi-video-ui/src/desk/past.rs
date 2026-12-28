//! What was done to the video, as a small tree (`docs/video-plan.md` §14.5):
//! the newest on top, each step in the colour of who did it. A click shows
//! the video as it was then. Nothing is lost by it: what came after stays.
//! One step can be taken back alone, and all that one agent did at once.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use bhippi_ui::chat_view::message_actions::{exact_time, relative_time};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{Ellipsis as _, popover, tooltip};
use bhippi_ui::theme::{
    SPACE_MD, SPACE_SM, TEXT_META, TEXT_UI, Theme, active_theme, mix, with_alpha,
};
use bhippi_video::history::StepId;
use bhippi_video::{History, Who};
use gpui::{
    App, Bounds, Context, Entity, EventEmitter, FontWeight, IntoElement, PathBuilder, Pixels, Rgba,
    ScrollHandle, SharedString, Subscription, Window, canvas, div, point, prelude::*, px, size,
};

use super::mates::along::{face, letters};
use super::{Desk, Open};
use crate::cut::{Cut, CutEvent, now};
use crate::parts::{Side, bar, beside, dim, lifted, tip, tool};
use crate::{who, words};

const WIDE: f32 = 316.;
/// It is never higher than this.
const MOST: f32 = 400.;
const HEAD: f32 = 36.;
const ROW: f32 = 32.;
/// Where the line of this version runs, and from one line to the next.
const FIRST: f32 = 13.;
const LANE: f32 = 11.;
/// More lines beside each other than that lie over each other.
const LANES: usize = 6;
/// So many agents have a mark at the top.
const MARKS: usize = 5;
/// How much of a step is seen while somebody else's stand out.
const FAINT: f32 = 0.32;

pub(super) enum PastEvent {
    Say(SharedString),
}

/// Whether a step counts in the video as it is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Is {
    Past,
    Now,
    /// It comes after the one that is shown.
    Later,
    /// In another version.
    Aside,
}

/// A step in the tree: the newest is the first.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Knot {
    id: StepId,
    is: Is,
    lane: usize,
    /// Its place below: the row of the step before it.
    from: Option<usize>,
}

/// Lays the steps out, given from the oldest to the newest with the one
/// before each. The version that is shown runs straight down.
fn knots(steps: &[(StepId, Option<StepId>)], head: StepId) -> Vec<Knot> {
    let before: HashMap<StepId, Option<StepId>> = steps.iter().copied().collect();
    let mut newest: HashMap<StepId, StepId> = HashMap::new();
    for (id, after) in steps {
        if let Some(after) = after {
            newest.insert(*after, *id);
        }
    }
    let mut main: HashMap<StepId, Is> = HashMap::new();
    let back = |id: &StepId| before.get(id).copied().flatten();
    std::iter::successors(Some(head), back).for_each(|id| _ = main.insert(id, Is::Past));
    let on = |id: &StepId| newest.get(id).copied();
    std::iter::successors(on(&head), on).for_each(|id| _ = main.insert(id, Is::Later));
    main.insert(head, Is::Now);

    let row: HashMap<StepId, usize> =
        steps.iter().rev().enumerate().map(|(i, (id, _))| (*id, i)).collect();
    // Steps after each other beside that line stay on one line of their own.
    let mut runs: Vec<Vec<StepId>> = Vec::new();
    let mut ends: HashMap<StepId, usize> = HashMap::new();
    for (id, after) in steps.iter().filter(|(id, _)| !main.contains_key(id)) {
        let run = after.and_then(|a| ends.remove(&a)).unwrap_or_else(|| {
            runs.push(Vec::new());
            runs.len() - 1
        });
        runs[run].push(*id);
        ends.insert(*id, run);
    }
    // From its newest step down to where it leaves another line.
    let span = |run: &[StepId]| {
        let (first, last) = (run[0], run[run.len() - 1]);
        let from = back(&first).map_or(row[&first], |b| row[&b]);
        (row[&last], from)
    };
    runs.sort_by_key(|r| std::cmp::Reverse(span(r).0));
    let mut taken: [Vec<(usize, usize)>; LANES] = Default::default();
    let mut lane: HashMap<StepId, usize> = HashMap::new();
    for run in &runs {
        let (top, low) = span(run);
        let free = |l: &Vec<(usize, usize)>| l.iter().all(|(a, b)| *a >= low || *b <= top);
        let at = taken.iter().position(free).unwrap_or(LANES - 1);
        taken[at].push((top, low));
        run.iter().for_each(|id| _ = lane.insert(*id, at + 1));
    }
    let knot = |(id, after): &(StepId, Option<StepId>)| Knot {
        id: *id,
        is: main.get(id).copied().unwrap_or(Is::Aside),
        lane: lane.get(id).copied().unwrap_or(0),
        from: after.and_then(|a| row.get(&a).copied()),
    };
    steps.iter().rev().map(knot).collect()
}

/// What is written about a step.
struct Said {
    row: usize,
    label: SharedString,
    /// The comp it was done in, if what it changed is still there.
    comp: Option<SharedString>,
    who: Who,
    time: i64,
}

fn said(row: usize, id: StepId, history: &History) -> Option<Said> {
    let step = history.step(id)?;
    let video = history.video();
    let comp = step.clips.iter().find_map(|c| video.clip(c)).and_then(|(comp, _)| comp);
    let comp = comp.and_then(|c| video.comp(c)).map(|c| c.name.clone().into());
    let label = if step.after.is_none() { "Start".into() } else { step.label.clone().into() };
    Some(Said { row, label, comp, who: step.who.clone(), time: step.time })
}

pub(super) struct Past {
    cut: Entity<Cut>,
    scroll: ScrollHandle,
    knots: Rc<[Knot]>,
    /// What can still be taken back.
    counts: HashSet<StepId>,
    /// The agents who did some of it, and how many steps each.
    others: Vec<(Who, usize)>,
    /// Whose steps stand out.
    only: Option<Arc<str>>,
    /// The step that is shown has to be in view.
    reveal: bool,
    _watch: Subscription,
}

impl EventEmitter<PastEvent> for Past {}

impl Past {
    pub fn new(cut: Entity<Cut>, cx: &mut Context<Self>) -> Self {
        let watch = cx.subscribe(&cut, |this, _, e: &CutEvent, cx| {
            if matches!(e, CutEvent::Changed { .. } | CutEvent::Open) {
                this.lay(cx);
                cx.notify();
            }
        });
        let mut this = Self {
            cut,
            scroll: ScrollHandle::new(),
            knots: Rc::new([]),
            counts: HashSet::new(),
            others: Vec::new(),
            only: None,
            reveal: true,
            _watch: watch,
        };
        this.lay(cx);
        this
    }

    fn lay(&mut self, cx: &App) {
        let Some(history) = self.cut.read(cx).history() else { return };
        let steps: Vec<_> = history.steps().map(|s| (s.id, s.after)).collect();
        self.knots = knots(&steps, history.head()).into();
        self.counts.clear();
        self.others.clear();
        for step in history.that_count() {
            self.counts.insert(step.id);
            match self.others.iter_mut().find(|(who, _)| who.key == step.who.key) {
                Some((_, steps)) => *steps += 1,
                None if who::is_agent(&step.who) => self.others.push((step.who.clone(), 1)),
                None => {}
            }
        }
        self.only.take_if(|key| !self.others.iter().any(|(who, _)| who.key == *key));
    }

    /// Whether it steps back while somebody's steps stand out.
    fn is_faint(&self, id: StepId, who: &Who) -> bool {
        self.only.as_ref().is_some_and(|key| who.key != *key || !self.counts.contains(&id))
    }

    fn row_now(&self) -> usize {
        self.knots.iter().position(|k| k.is == Is::Now).unwrap_or(0)
    }

    /// To the step above or below on the line that is shown.
    pub fn walk(&mut self, up: bool, cx: &mut Context<Self>) {
        let now = self.row_now();
        let there = if up {
            self.knots.iter().rposition(|k| k.is == Is::Later)
        } else {
            self.knots.get(now).and_then(|k| k.from)
        };
        if let Some(knot) = there.and_then(|i| self.knots.get(i)) {
            let id = knot.id;
            self.reveal = true;
            self.go(id, cx);
        }
    }

    fn go(&mut self, id: StepId, cx: &mut Context<Self>) {
        let done = self.cut.update(cx, |c, cx| c.go(id, &Who::you(), cx));
        if let Err(why) = done {
            cx.emit(PastEvent::Say(why.message.into()));
        }
        cx.notify();
    }

    /// Takes back these steps and nothing else. That is a step of its own, so
    /// it can be taken back as well.
    fn take_back(&mut self, steps: &[StepId], cx: &mut Context<Self>) {
        let done = self.cut.update(cx, |c, cx| c.undo_steps(steps, &Who::you(), cx));
        let said = match done {
            Ok(Some(moved)) => format!("Undone: {}", moved.label),
            Ok(None) => "Nothing of it is left".into(),
            Err(why) => why.message,
        };
        self.reveal = true;
        cx.emit(PastEvent::Say(said.into()));
        cx.notify();
    }

    /// All that this one did and that still counts.
    fn take_back_all(&mut self, key: &str, cx: &mut Context<Self>) {
        let history = self.cut.read(cx).history();
        let steps: Vec<StepId> =
            history.map(|h| h.steps_of(key).map(|s| s.id).collect()).unwrap_or_default();
        self.take_back(&steps, cx);
    }

    // ------------------------------------------------------------- drawing

    /// The agents, to see what each of them did, and how many steps there
    /// are.
    fn by_whom(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let all: Vec<Who> = self.others.iter().map(|(who, _)| who.clone()).collect();
        let marks = self.others.iter().take(MARKS).enumerate().map(|(i, (who, steps))| {
            let on = self.only.as_ref() == Some(&who.key);
            let (ink, hover) = (who::colour(who, theme), mix(theme.popover, theme.text, 0.22));
            let key = who.key.clone();
            div()
                .id(("video-history-by", i))
                .size(px(24.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .border_2()
                .border_color(if on { ink } else { with_alpha(ink, 0.) })
                .when(!on, |d| d.hover(move |s| s.border_color(hover)))
                .cursor_pointer()
                .child(face(who, letters(who, &all), 18., theme))
                .tooltip(tooltip(format!("What {} did: {}", who.name, count(*steps))))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.only = (!on).then(|| key.clone());
                    cx.notify();
                }))
        });
        let marks: Vec<_> = marks.collect();
        let only = self.only.as_ref().and_then(|k| self.others.iter().find(|(w, _)| w.key == *k));
        let steps = only.map_or(self.knots.len().saturating_sub(1), |(_, steps)| *steps);
        let back = only.map(|(who, _)| {
            let key = who.key.clone();
            tool("video-history-take-back", Icon::Undo, false, theme)
                .tooltip(tooltip(format!("Take back all that {} did", who.name)))
                .on_click(cx.listener(move |this, _, _, cx| this.take_back_all(&key, cx)))
        });
        div()
            .flex()
            .items_center()
            .gap(px(SPACE_SM))
            .child(div().flex().items_center().children(marks))
            .child(div().text_size(px(TEXT_META)).text_color(theme.text_faint).child(count(steps)))
            .children(back)
    }

    fn row(
        &self,
        said: Said,
        left: f32,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let knot = &self.knots[said.row];
        let (id, is) = (knot.id, knot.is);
        let faint = matches!(is, Is::Later | Is::Aside);
        let (hover, held) = (lifted(theme, 0.05), lifted(theme, 0.1));
        let comp = said.comp.map(|name| {
            div()
                .flex_none()
                .max_w(px(96.))
                .flex()
                .items_center()
                .gap(px(4.))
                .text_size(px(11.5))
                .text_color(theme.text_faint)
                .child(icon(Icon::Comp).flex_none().size(px(11.)).text_color(theme.text_faint))
                .child(div().min_w_0().ellipsis().child(name))
        });
        let group = SharedString::from(format!("video-step-{id}"));
        let back = self.counts.contains(&id).then(|| {
            let button = tool(format!("video-step-back-{id}"), Icon::Undo, false, theme)
                .tooltip(tooltip("Take back only this step"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.take_back(&[id], cx);
                }));
            div()
                .absolute()
                .right(px(4.))
                .top_0()
                .bottom_0()
                .flex()
                .items_center()
                .invisible()
                .group_hover(group.clone(), |s| s.visible())
                .child(button)
        });
        let hides = back.is_some();
        let offset = words::local();
        let exact = exact_time(said.time, offset);
        let last: SharedString = if who::is_agent(&said.who) {
            said.who.name.to_string().into()
        } else {
            since(said.time, now(), offset).into()
        };
        div()
            .id(("video-step", u64::from(id)))
            .group(group.clone())
            .absolute()
            .top(px(said.row as f32 * ROW))
            .left_0()
            .right_0()
            .h(px(ROW))
            .pl(px(left))
            .pr(px(SPACE_MD))
            .flex()
            .items_center()
            .gap(px(SPACE_MD))
            .rounded(px(8.))
            .cursor_pointer()
            .text_size(px(12.5))
            .when(is == Is::Now, |d| d.bg(held))
            .when(is != Is::Now, |d| d.hover(move |s| s.bg(hover)))
            .when(self.is_faint(id, &said.who), |d| d.opacity(FAINT))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ellipsis()
                    .text_color(if faint { theme.text_faint } else { theme.text })
                    .when(is == Is::Now, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .child(said.label),
            )
            .children(comp)
            .child(
                div()
                    .flex_none()
                    .text_size(px(11.5))
                    .text_color(theme.text_faint)
                    .when(faint, |d| d.opacity(0.7))
                    .when(hides, |d| d.group_hover(group, |s| s.invisible()))
                    .child(last),
            )
            .children(back)
            .tooltip(tooltip(format!("{}, {exact}", said.who.name)))
            .on_click(cx.listener(move |this, _, _, cx| this.go(id, cx)))
    }

    /// The lines from step to step, and a dot for each.
    fn graph(&self, inks: Vec<(usize, Rgba)>, theme: &Theme) -> gpui::Canvas<()> {
        let knots = self.knots.clone();
        let ground = theme.popover;
        let line = |much: f32| mix(theme.popover, theme.text, much);
        let (main, later, aside) = (line(0.26), line(0.16), line(0.18));
        canvas(
            |_, _, _| (),
            move |b: Bounds<Pixels>, (), window, _| {
                let mask = window.content_mask().bounds;
                let at = |i: usize, lane: usize| {
                    b.origin + point(px(FIRST + lane as f32 * LANE), px((i as f32 + 0.5) * ROW))
                };
                let seen = |i: usize, to: usize| {
                    at(to, 0).y > mask.top() - px(ROW) && at(i, 0).y < mask.bottom() + px(ROW)
                };
                for (i, k) in knots.iter().enumerate() {
                    let Some(to) = k.from.filter(|to| seen(i, *to)) else { continue };
                    let ink = match k.is {
                        Is::Past | Is::Now => main,
                        Is::Later => later,
                        Is::Aside => aside,
                    };
                    let (top, low) = (at(i, k.lane), at(to, knots[to].lane));
                    let mut path = PathBuilder::stroke(px(1.6));
                    path.move_to(top);
                    if top.x == low.x {
                        path.line_to(low);
                    } else {
                        let from = point(top.x, low.y - px(20.));
                        path.line_to(from);
                        let (a, b) = (point(top.x, low.y - px(5.)), point(low.x, low.y - px(15.)));
                        path.cubic_bezier_to(low, a, b);
                    }
                    if let Ok(path) = path.build() {
                        window.paint_path(path, ink);
                    }
                }
                // Over all lines.
                for (i, ink) in &inks {
                    let knot = &knots[*i];
                    let c = at(*i, knot.lane);
                    let dot = |r: f32| Bounds {
                        origin: c - point(px(r), px(r)),
                        size: size(px(r * 2.), px(r * 2.)),
                    };
                    window.paint_layer(dot(8.), |window| match knot.is {
                        Is::Now => {
                            window.paint_quad(gpui::fill(dot(6.75), *ink).corner_radii(px(6.75)));
                            window.paint_quad(gpui::fill(dot(4.25), ground).corner_radii(px(4.25)));
                        }
                        is => {
                            let ink = if is == Is::Past { *ink } else { mix(ground, *ink, 0.42) };
                            window.paint_quad(gpui::fill(dot(3.8), ink).corner_radii(px(3.8)));
                        }
                    });
                }
            },
        )
    }
}

impl Desk {
    /// The button in the header, with the list under it while it is open.
    pub(super) fn past_button(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.open == Some(Open::Past);
        let none = self.cut.read(cx).history().is_none();
        let button = dim(tool("video-history", Icon::Branch, open, theme), none)
            .tooltip(tooltip(tip("History: every step, and back to any of them", "")))
            .on_click(cx.listener(|this, _, _, cx| {
                this.keys = true;
                this.toggle(Open::Past, cx);
                if this.open == Some(Open::Past) {
                    this.open_past(cx);
                }
            }));
        let card = self.past.as_ref().filter(|_| open).map(|(past, _)| {
            let card = popover("video-history-card", theme)
                .child(past.clone())
                .on_mouse_down_out(cx.listener(|this, _, _, cx| this.press_beside(cx)));
            beside(Side::Under, card)
        });
        div().relative().flex_none().child(button).children(card)
    }

    fn open_past(&mut self, cx: &mut Context<Self>) {
        let past = cx.new(|cx| Past::new(self.cut.clone(), cx));
        let watch = cx.subscribe(&past, |this, _, PastEvent::Say(text), cx| {
            this.say(text.clone(), cx);
        });
        self.past = Some((past, watch));
    }

    /// Up and down go along the list while it is open.
    pub(super) fn walk_past(&mut self, up: bool, cx: &mut Context<Self>) -> bool {
        let open = self.past.as_ref().filter(|_| self.open == Some(Open::Past));
        let Some((past, _)) = open else { return false };
        past.clone().update(cx, |past, cx| past.walk(up, cx));
        true
    }
}

/// `1 step`, `12 steps`.
fn count(steps: usize) -> String {
    if steps == 1 { "1 step".into() } else { format!("{steps} steps") }
}

/// How long ago, in as few letters as possible.
fn since(then: i64, now: i64, offset: i64) -> String {
    let minutes = (now - then).max(0) / 60_000;
    match minutes {
        _ if now - then < 50_000 => "now".into(),
        0..60 => format!("{} min", minutes.max(1)),
        60..1_440 => format!("{} h", minutes / 60),
        _ => relative_time(then, now, offset),
    }
}

impl Render for Past {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        let rows = self.knots.len();
        let most = (f32::from(window.viewport_size().height) - 110.).clamp(120., MOST);
        let high = (rows as f32 * ROW).min(most - HEAD);
        if std::mem::take(&mut self.reveal) {
            let at = self.row_now() as f32 * ROW;
            let top = -f32::from(self.scroll.offset().y);
            // Not moved as long as it is in view.
            if at < top || at + ROW > top + high {
                let to = (at - (high - ROW) / 2.).clamp(0., (rows as f32 * ROW - high).max(0.));
                self.scroll.set_offset(point(px(0.), px(-to)));
            }
        }
        let top = -f32::from(self.scroll.offset().y);
        let first = ((top / ROW) as usize).min(rows);
        let seen = first..(((top + high) / ROW).ceil() as usize + 1).min(rows);
        let lanes = self.knots.iter().map(|k| k.lane).max().unwrap_or(0);
        let left = 26. + lanes as f32 * LANE;

        let history = self.cut.read(cx).history();
        let told: Vec<Said> = history
            .map(|h| seen.filter_map(|i| said(i, self.knots[i].id, h)).collect())
            .unwrap_or_default();
        // A dot at the edge of the list belongs to a row that is half seen.
        let ink = |s: &Said| {
            let ink = who::colour(&s.who, &theme);
            let faint = self.is_faint(self.knots[s.row].id, &s.who);
            (s.row, if faint { mix(theme.popover, ink, FAINT) } else { ink })
        };
        let inks = told.iter().map(ink).collect();
        let told: Vec<_> =
            told.into_iter().map(|s| self.row(s, left, &theme, cx).into_any_element()).collect();
        div()
            .w(px(WIDE))
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .h(px(HEAD))
                    .px(px(SPACE_MD))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(TEXT_UI))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text)
                            .child("History"),
                    )
                    .child(self.by_whom(&theme, cx)),
            )
            .child(
                div()
                    .relative()
                    .h(px(high))
                    .child(
                        div()
                            .id("video-steps")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .pr(px(SPACE_SM))
                            .child(
                                div()
                                    .relative()
                                    .w_full()
                                    .h(px(rows as f32 * ROW))
                                    .children(told)
                                    .child(self.graph(inks, &theme).absolute().inset_0()),
                            ),
                    )
                    .child(bar("video-steps-bar", &self.scroll)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn laid(steps: &[(StepId, Option<StepId>)], head: StepId) -> Vec<(StepId, Is, usize)> {
        knots(steps, head).into_iter().map(|k| (k.id, k.is, k.lane)).collect()
    }

    #[test]
    fn one_version_runs_straight_down() {
        let steps = [(0, None), (1, Some(0)), (2, Some(1))];
        let all = laid(&steps, 2);
        assert_eq!(all, [(2, Is::Now, 0), (1, Is::Past, 0), (0, Is::Past, 0)]);
        // Gone back: what comes after is still on the same line.
        let all = laid(&steps, 0);
        assert_eq!(all, [(2, Is::Later, 0), (1, Is::Later, 0), (0, Is::Now, 0)]);
        assert_eq!(knots(&steps, 2)[0].from, Some(1));
    }

    #[test]
    fn another_version_has_a_line_of_its_own() {
        // From 1 on it was done twice: first 2 and 3, then 4 and 5.
        let steps =
            [(0, None), (1, Some(0)), (2, Some(1)), (3, Some(2)), (4, Some(1)), (5, Some(4))];
        let all = laid(&steps, 5);
        assert_eq!(all[..2], [(5, Is::Now, 0), (4, Is::Past, 0)]);
        assert_eq!(all[2..4], [(3, Is::Aside, 1), (2, Is::Aside, 1)]);
        assert_eq!(knots(&steps, 5)[3].from, Some(4));
        // In the first version the second one is beside it.
        let all = laid(&steps, 3);
        assert_eq!(all[..2], [(5, Is::Aside, 1), (4, Is::Aside, 1)]);
        assert_eq!(all[2..4], [(3, Is::Now, 0), (2, Is::Past, 0)]);
        // Before both of them the newer one goes on.
        let all = laid(&steps, 1);
        assert_eq!((all[0].1, all[1].1, all[2].1), (Is::Later, Is::Later, Is::Aside));
    }

    #[test]
    fn lines_beside_each_other_never_cross() {
        // Two that go on at the same time, and one that begins after both.
        let steps = [
            (0, None),
            (1, Some(0)),
            (2, Some(0)),
            (3, Some(1)),
            (4, Some(2)),
            (5, Some(0)),
            (6, Some(5)),
            (7, Some(5)),
        ];
        let all = knots(&steps, 7);
        let lane = |id: StepId| all.iter().find(|k| k.id == id).unwrap().lane;
        assert_eq!((lane(7), lane(5), lane(0)), (0, 0, 0));
        assert_ne!(lane(3), lane(4));
        assert_eq!((lane(1), lane(2)), (lane(3), lane(4)));
        // There is room again on the first of them.
        assert_eq!(lane(6), 1);
    }

    #[test]
    fn thousands_of_steps_are_laid_out_at_once() {
        // Again and again somebody goes back ten steps and does it again.
        let mut steps = vec![(0, None)];
        for i in 1..20_000u32 {
            let after = if i % 10 == 0 { i.saturating_sub(10) } else { i - 1 };
            steps.push((i, Some(after)));
        }
        let since = std::time::Instant::now();
        let all = knots(&steps, 19_999);
        assert!(since.elapsed().as_millis() < 900, "{:?}", since.elapsed());
        assert_eq!(all.len(), 20_000);
        assert!(all.iter().all(|k| k.lane <= LANES));
    }

    #[test]
    fn how_long_ago_it_was() {
        let ago = |s: i64| since(0, s * 1_000, 0);
        assert_eq!([ago(0), ago(49), ago(50), ago(130)], ["now", "now", "1 min", "2 min"]);
        assert_eq!([ago(3_600), ago(80_000)], ["1 h", "22 h"]);
        assert_eq!(ago(200_000), "2 days ago");
        // A clock that was put back.
        assert_eq!(ago(-5), "now");
    }
}
