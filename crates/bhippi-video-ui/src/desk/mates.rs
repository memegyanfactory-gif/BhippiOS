//! The pointers of the agents that work on this video (`docs/video-plan.md`
//! §13.4). What an agent does is in the file at once. Its pointer shows how a
//! hand would have done it, within a second and a half, and the timeline
//! shows each change when the pointer gets there. Who only rests costs
//! nothing.
//!
//! - [`plan`]: the movements that belong to a step;
//! - [`change`]: what is different at a clip, for the card at the pointer;
//! - [`draw`]: what it looks like;
//! - [`along`]: following one of them.

pub(super) mod along;
mod change;
pub(crate) mod draw;
mod plan;

use std::cell::Cell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};

use bhippi_film::live::{Does, Works};
use bhippi_ui::status::motion;
use bhippi_ui::theme::active_theme;
use bhippi_video::{Id, Place, TrackId, Video, Who};
use gpui::{
    Bounds, Context, DispatchPhase, IntoElement, Pixels, ScrollWheelEvent, SharedString, Task,
    Window, canvas, prelude::*,
};

use super::Desk;
use crate::cut::Act;
use crate::library::Shelf;
use crate::line::Line;
use crate::line::areas::{Area, kinds};
use crate::line::brush::Brush;
use crate::line::cards::{GLIDES, Pace, smooth};
use crate::line::guide::Paces;
use crate::who::{colour, fill};
use along::Along;
use draw::{Card, Look, Tag};
use plan::{Hand, Move, Plan, Spot, plan};

/// Everything of one step is shown within this time, in seconds.
const MOST: f32 = 1.5;
/// A way takes so long, and so much longer for each point; and never less or
/// more than this.
const WAY: [f32; 2] = [0.17, 0.000_62];
const WAYS: [f32; 2] = [0.19, 0.6];
/// So far is a way of which one end is not known, in points.
const SOME: f32 = 300.;
/// It does not go straight: so much to the side, for each point and at most.
const BENDS: [f32; 2] = [0.1, 34.];
/// What it did last is said so much longer, and what it looks at.
const READS: f32 = 1.2;
const THINKS: f32 = 5.;
/// Its name stays so long after that. Then it is only a dot, so that nothing
/// is hidden by somebody who thinks.
const NAMED: f32 = 5.;
/// The card of what was done last stays so long, to be read, and goes in so
/// long.
const STAYS: f32 = 0.8;
const GOES: f32 = 0.12;
/// It comes and goes softly.
const FADES: f32 = 0.3;
/// So long the edge of a clip goes on to have its colour.
const MARKS: f32 = 0.5;
/// A clip that a pointer runs over comes in so long, and one it taps at.
const BORN: f32 = 0.34;
const TAPPED: f32 = 0.26;
/// A pointer that is somewhere else all at once, because another tab was
/// opened, gets there in so long.
const SHIFTS: f32 = 0.3;

fn seconds(n: f32) -> Duration {
    Duration::from_secs_f32(n.max(0.))
}

fn since(then: Instant, now: Instant) -> f32 {
    now.saturating_duration_since(then).as_secs_f32()
}

/// One movement, and when it is.
struct Step {
    what: Move,
    begins: Instant,
    arrives: Instant,
    ends: Instant,
    /// Where it came from, once it is on its way.
    from: Option<[f32; 2]>,
}

/// A clip somebody has in hand.
struct Held {
    clip: Id,
    from: Instant,
    until: Instant,
}

/// What a place belongs to: when that is another one, a pointer glides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Line,
    Tab,
    Short,
    Else,
}

struct Mate {
    who: Who,
    /// The comp it works in. None: the main timeline.
    comp: Option<Id>,
    todo: VecDeque<Step>,
    /// Where it stands when there is nothing to do.
    rests: Spot,
    /// Where it was painted last, in the pane.
    at: Option<[f32; 2]>,
    /// It is only a dot on a tab.
    hidden: bool,
    way: Way,
    shift: Option<([f32; 2], Instant)>,
    says: SharedString,
    /// That is said until then.
    until: Instant,
    since: Instant,
    leaves: Option<Instant>,
    held: Vec<Held>,
    /// What it did last.
    did: Option<Move>,
    /// What it had in hand last, and until when.
    kept: Option<(Card, Instant)>,
    /// The number of the change it shows.
    act: u32,
    tag: Tag,
}

/// Everything the pane knows of them.
#[derive(Default)]
pub(super) struct Mates {
    all: Vec<Mate>,
    pub(super) along: Along,
    acts: u32,
    /// Looks again when something changes by itself.
    wakes: Option<(Instant, Task<()>)>,
    /// The next picture of the screen is asked for already.
    runs: bool,
    /// Where the buttons of the shelves are in the window, in so many
    /// columns, and the tab of the main video.
    pub(super) rail: Rc<Cell<(Bounds<Pixels>, usize)>>,
    pub(super) main_tab: Rc<Cell<Bounds<Pixels>>>,
}

fn far([a, b]: [f32; 2], [c, d]: [f32; 2]) -> f32 {
    (a - c).hypot(b - d)
}

/// Between two points, a little to the side of the straight way.
fn bent(from: [f32; 2], to: [f32; 2], k: f32) -> [f32; 2] {
    let long = far(from, to);
    let straight = [0, 1].map(|i| from[i] + (to[i] - from[i]) * k);
    if long < 1. {
        return to;
    }
    let side = (std::f32::consts::PI * k).sin() * (long * BENDS[0]).min(BENDS[1]);
    let [dx, dy] = [(to[0] - from[0]) / long, (to[1] - from[1]) / long];
    // Upwards, whichever way it goes.
    let up = if dx < 0. { 1. } else { -1. };
    [straight[0] - dy * side * up, straight[1] + dx * side * up]
}

impl Mate {
    fn new(who: Who, now: Instant) -> Self {
        Self {
            who,
            comp: None,
            todo: VecDeque::new(),
            rests: Spot::Picture([0.5; 2]),
            at: None,
            hidden: false,
            way: Way::Else,
            shift: None,
            says: SharedString::default(),
            until: now,
            since: now,
            leaves: None,
            held: Vec::new(),
            did: None,
            kept: None,
            act: 0,
            tag: Tag::default(),
        }
    }

    /// It does this from now on, whatever it was about to do. `places`:
    /// where each movement goes to, and where it ends. Gives when the
    /// timeline shows what changes by it.
    fn begins(
        &mut self,
        plan: Plan,
        places: &[[Option<[f32; 2]>; 2]],
        act: u32,
        now: Instant,
    ) -> Paces {
        self.end(now);
        (self.act, self.comp) = (act, plan.comp);
        let mut here = self.at;
        let mut long = Vec::new();
        for (m, [to, end]) in plan.moves.iter().zip(places) {
            let way = here.zip(*to).map_or(SOME, |(a, b)| far(a, b));
            long.push([(WAY[0] + way * WAY[1]).clamp(WAYS[0], WAYS[1]), m.lasts]);
            here = end.or(*to);
        }
        let k = (MOST / long.iter().flatten().sum::<f32>().max(0.01)).min(1.);
        let mut paces = Paces { act, ..Paces::default() };
        let mut at = now;
        for (what, [way, busy]) in plan.moves.into_iter().zip(long) {
            let (way, busy) = (way * k, busy * k);
            let (begins, arrives) = (at, at + seconds(way));
            at = arrives + seconds(busy);
            let lasts = match what.hand {
                Hand::Pulls => busy.max(GLIDES + 0.01),
                Hand::Sweeps(_) => BORN,
                _ => TAPPED,
            };
            for (id, part) in &what.clips {
                let since = arrives + seconds(busy * part);
                paces.own.insert(id.clone(), Pace { since, lasts });
                let until = (since + seconds(lasts)).max(at);
                self.held.push(Held { clip: id.clone(), from: since, until });
            }
            paces.others.get_or_insert(Pace { since: arrives, lasts });
            self.todo.push_back(Step { what, begins, arrives, ends: at, from: None });
        }
        paces
    }

    /// Everything it still had to do is done.
    fn end(&mut self, now: Instant) {
        if let Some(step) = self.todo.pop_back() {
            self.rests = step.what.end();
            self.did = Some(step.what);
        }
        self.todo.clear();
        for h in &mut self.held {
            (h.from, h.until) = (h.from.min(now), h.until.min(now));
        }
    }

    /// Leaves behind what is over.
    fn go_on(&mut self, now: Instant) {
        while let Some(step) = self.todo.pop_front_if(|step| now >= step.ends) {
            self.rests = step.what.end();
            self.kept = step.what.hand.card(1.).map(|card| (card, step.ends));
            let says = if step.what.hand == Hand::Stands { THINKS } else { READS };
            self.until = step.ends + seconds(says);
            self.did = Some(step.what);
        }
        if let Some(step) = self.todo.front_mut()
            && now >= step.begins
        {
            if self.says != step.what.says {
                self.says = step.what.says.clone().into();
            }
            self.until = step.ends;
        }
        self.held.retain(|h| since(h.until, now) < MARKS);
        self.kept.take_if(|(_, ends)| since(*ends, now) >= STAYS);
        if self.shift.is_some_and(|(_, then)| since(then, now) >= SHIFTS) {
            self.shift = None;
        }
    }

    /// What it had in hand last, and how much of it is seen still.
    fn kept(&self, now: Instant) -> Option<(Card, f32)> {
        let (card, ends) = self.kept.as_ref()?;
        // On its way to the next thing it lets go at once.
        let stays = if self.todo.is_empty() { STAYS - GOES } else { 0. };
        let seen = 1. - (since(*ends, now) - stays) / GOES;
        (seen > 0.).then(|| (card.clone(), seen.min(1.)))
    }

    /// Something of it moves right now.
    fn moves(&self, now: Instant) -> bool {
        !self.todo.is_empty()
            || !self.held.is_empty()
            || self.kept.is_some()
            || self.shift.is_some()
            || self.leaves.is_some()
            || since(self.since, now) < FADES
            || [self.dot(now), self.in_tab(now)].iter().any(|k| (0.001..0.999).contains(k))
            || self.tag.moves(now)
    }

    /// It looks different by itself at this moment.
    fn changes(&self, now: Instant) -> Option<Instant> {
        [self.until, self.until + seconds(NAMED + 0.01)].into_iter().find(|then| *then > now)
    }

    /// So far it is only a dot, from 0 to 1.
    fn dot(&self, now: Instant) -> f32 {
        let rests = if self.todo.is_empty() { since(self.until, now) - NAMED } else { 0. };
        (rests / FADES).clamp(0., 1.)
    }

    /// So much of it is seen, from 0 to 1.
    fn seen(&self, now: Instant) -> f32 {
        let comes = (since(self.since, now) / FADES).min(1.);
        let goes = self.leaves.map_or(1., |then| 1. - since(then, now) / FADES);
        comes * goes.clamp(0., 1.) * (1. - self.in_tab(now))
    }

    /// A tab has a dot of its own for everybody who works in its comp: so far
    /// a pointer that rests there has gone, and does not cover the tools.
    fn in_tab(&self, now: Instant) -> f32 {
        let rests = self.way == Way::Tab && self.todo.is_empty();
        if rests { (since(self.until, now) / FADES).min(1.) } else { 0. }
    }

    fn is_gone(&self, now: Instant) -> bool {
        self.leaves.is_some_and(|then| since(then, now) >= FADES)
    }
}

impl Move {
    /// Where the pointer is when it is over.
    fn end(&self) -> Spot {
        match &self.hand {
            Hand::Sweeps(to) => to.clone(),
            _ => self.to.clone(),
        }
    }
}

impl Mates {
    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    fn of(&mut self, who: &Who, now: Instant) -> &mut Mate {
        let i = self.all.iter().position(|m| m.who.key == who.key).unwrap_or_else(|| {
            self.all.push(Mate::new(who.clone(), now));
            self.all.len() - 1
        });
        let mate = &mut self.all[i];
        // It was on its way out: here it is again.
        if mate.leaves.take().is_some() {
            mate.since = now;
        }
        mate
    }

    /// Those who are not `here` any more go.
    pub fn only(&mut self, here: &[Who], now: Instant) {
        let gone = |m: &&mut Mate| !here.iter().any(|w| w.key == m.who.key);
        for mate in self.all.iter_mut().filter(gone) {
            mate.leaves.get_or_insert(now);
        }
    }

    /// What somebody is said to do right now.
    pub fn says(&self, who: &Who) -> Option<SharedString> {
        let mate = self.all.iter().find(|m| m.who.key == who.key)?;
        (mate.until > Instant::now() && !mate.says.is_empty()).then(|| mate.says.clone())
    }

    /// Those who work in this comp, or on the main timeline.
    pub fn working_in(&self, comp: Option<&Id>) -> impl Iterator<Item = &Who> {
        let there = move |m: &&Mate| m.comp.as_ref() == comp && m.leaves.is_none();
        self.all.iter().filter(there).map(|m| &m.who)
    }
}

/// When and on which layer something of a timeline is.
fn moment(place: &Place, spot: &Spot) -> Option<(f64, Option<TrackId>)> {
    let clip = |id: &Id| {
        let (t, i) = place.find(id)?;
        let track = &place.tracks[t];
        Some((track.id, track.clips[i].at as f64, track.clips[i].length as f64))
    };
    Some(match spot {
        Spot::Clip(id, part) => {
            let (track, at, long) = clip(id)?;
            (at + long * f64::from(*part), Some(track))
        }
        Spot::End { clip: id, last } => {
            let (track, at, long) = clip(id)?;
            (if *last { at + long } else { at }, Some(track))
        }
        Spot::Moment(at, track) => (*at, Some(*track)),
        Spot::Ruler(at) => (*at, None),
        Spot::Layer(track) => (0., Some(*track)),
        _ => return None,
    })
}

impl Desk {
    /// An agent has done this. The timeline does not know it yet.
    pub(super) fn agent_did(&mut self, act: &Act, cx: &mut Context<Self>) {
        let plan = plan(act);
        self.agent_goes(&act.who, plan, &act.now, cx);
    }

    /// An agent looks at the video, or listens to it.
    pub(super) fn agent_does(&mut self, who: &Who, does: &Does, cx: &mut Context<Self>) {
        let video = self.cut.read(cx).video().clone();
        self.agent_goes(who, plan::looks(does, &video), &video, cx);
    }

    fn agent_goes(&mut self, who: &Who, plan: Plan, video: &Video, cx: &mut Context<Self>) {
        let now = Instant::now();
        let Some(last) = plan.moves.last() else { return };
        if !self.shown || !motion(cx) {
            // Nobody sees how it gets there.
            let last = last.clone();
            let mate = self.mates.of(who, now);
            mate.end(now);
            (mate.comp, mate.rests, mate.says) = (plan.comp, last.end(), last.says.clone().into());
            (mate.did, mate.until) = (Some(last), now + seconds(THINKS));
            // Once the timeline knows it.
            self.mates.along.due = self.mates.along.who() == Some(&who.key);
            self.show_areas(cx);
            return cx.notify();
        }
        self.go_into(who, plan.comp.as_ref(), cx);
        let place = |spot: &Spot| {
            let there = self.where_is(plan.comp.as_ref(), spot, video, now, cx);
            there.map(|(_, at)| at)
        };
        let places: Vec<_> = plan.moves.iter().map(|m| [place(&m.to), place(&m.end())]).collect();
        let shown = self.shows_timeline(cx) && self.line.read(cx).comp() == plan.comp.as_ref();
        self.mates.acts += 1;
        let number = self.mates.acts;
        let mate = self.mates.of(who, now);
        let before = (!mate.todo.is_empty()).then_some(mate.act);
        let paces = mate.begins(plan, &places, number, now);
        self.line.update(cx, |line, cx| {
            if let Some(before) = before {
                line.hurry(before, cx);
            }
            if shown {
                line.set_paces(paces);
            }
        });
        self.show_areas(cx);
        cx.notify();
    }

    /// The layers somebody works on get their colour.
    pub(super) fn show_areas(&mut self, cx: &mut Context<Self>) {
        let of = |who: &Who| self.mates.all.iter().find(|m| m.who.key == who.key);
        let area = |w: &Works| Area {
            who: w.who.clone(),
            comp: of(&w.who).and_then(|m| m.comp.clone()),
            kinds: kinds(&w.on),
        };
        let areas = self.cut.read(cx).works().iter().map(area).collect();
        self.line.update(cx, |line, cx| line.set_areas(areas, cx));
    }

    /// The timeline itself is seen, not the thin line or the text.
    fn shows_timeline(&self, cx: &gpui::App) -> bool {
        self.low.is_shown() && !self.full && !self.text.read(cx).is_open()
    }

    /// Where a pointer has to be for this, in the pane. None: nowhere right
    /// now.
    fn where_is(
        &self,
        comp: Option<&Id>,
        spot: &Spot,
        video: &Video,
        now: Instant,
        cx: &gpui::App,
    ) -> Option<(Way, [f32; 2])> {
        let pane = self.at.get();
        let from = |b: Bounds<Pixels>, x: f32, y: f32| {
            [f32::from(b.left() - pane.left()) + x, f32::from(b.top() - pane.top()) + y]
        };
        let part = |b: Bounds<Pixels>, x: f32, y: f32| {
            from(b, f32::from(b.size.width) * x, f32::from(b.size.height) * y)
        };
        let picture = self.frame.get();
        let own = match spot {
            Spot::Shelf(shelf) => Some(self.shelf_at(*shelf).map_or_else(
                || part(picture, 0.04, 0.5),
                |at| from(Bounds::new(at, Default::default()), 0., 0.),
            )),
            Spot::Picture([x, y]) => Some(part(picture, *x, *y)),
            Spot::Corner => Some(part(picture, 0.93, 0.1)),
            _ => None,
        };
        if let Some(at) = own {
            return Some((Way::Else, at));
        }
        if self.text.read(cx).is_open() {
            return None;
        }
        let line = self.line.read(cx);
        let place = video.place(comp.map(|c| &**c));
        let when = place.and_then(|p| moment(p, spot));
        if !self.low.is_shown() {
            let last = line.last_moment().max(1) as f32;
            let at = when.filter(|_| line.comp() == comp).map_or(0., |(at, _)| at as f32 / last);
            return Some((Way::Short, part(self.short.at(), at.clamp(0., 1.), 0.5)));
        }
        if line.comp() != comp {
            return Some(self.comp_at(comp, now, cx));
        }
        let field = line.field();
        let [w, h] = [field.size.width, field.size.height].map(f32::from);
        let middle = |layer: Option<TrackId>| match layer {
            Some(layer) => {
                let [y, h] = line.layer_now(layer);
                y + h * 0.55
            }
            None => 12.,
        };
        let [x, y] = match (spot, when) {
            (Spot::Layer(layer), _) => {
                [28. - Line::NAMES, line.layer_now(*layer)[0] + line.layer_now(*layer)[1] * 0.5]
            }
            (Spot::Clip(id, part), _) if line.clip_now(id, now).is_some() => {
                let [x, y, w, h] = line.clip_now(id, now)?;
                let edge = 6_f32.min(w / 2.);
                [x + (w * part).clamp(edge, w - edge), y + h * 0.55]
            }
            (Spot::End { clip, last }, _) if line.clip_now(clip, now).is_some() => {
                let [x, y, w, h] = line.clip_now(clip, now)?;
                [if *last { x + w - 1. } else { x + 1. }, y + h * 0.5]
            }
            (_, Some((at, layer))) => [line.x_of(at), middle(layer)],
            _ => [24., middle(Some(TrackId::PICTURE))],
        };
        let least = if matches!(spot, Spot::Layer(_)) { 10. - Line::NAMES } else { 3. };
        let (x, y) = (x.clamp(least, (w - 12.).max(least)), y.clamp(6., (h - 10.).max(6.)));
        Some((Way::Line, from(field, x, y)))
    }

    /// Where the timeline of a comp can be opened: its tab, or the clip that
    /// shows it.
    fn comp_at(&self, comp: Option<&Id>, now: Instant, cx: &gpui::App) -> (Way, [f32; 2]) {
        let pane = self.at.get();
        let line = self.line.read(cx);
        let in_pane = |b: Bounds<Pixels>, x: f32, y: f32| {
            [f32::from(b.left() - pane.left()) + x, f32::from(b.top() - pane.top()) + y]
        };
        if let Some(tab) = self.tab_at(comp, cx) {
            let high = f32::from(tab.size.height);
            return (Way::Tab, in_pane(tab, 14., high * 0.62));
        }
        let field = line.field();
        let shows = |c: &bhippi_video::Clip| c.comp().is_some_and(|c| Some(c) == comp);
        let clip = line.place().clips().find(|(_, c)| shows(c)).map(|(_, c)| c.id.clone());
        let at = clip.and_then(|id| line.clip_now(&id, now)).map(|[x, y, w, h]| {
            let most = f32::from(field.size.width) - 12.;
            [(x + w * 0.3).clamp(3., most.max(3.)), y + h * 0.55]
        });
        let [x, y] = at.unwrap_or([8., 12.]);
        (Way::Line, in_pane(field, x, y))
    }

    // ---------------------------------------------------------- every frame

    /// Before the pane is drawn: what is over is left behind. True: something
    /// moves.
    pub(super) fn mates_go_on(&mut self, cx: &mut Context<Self>) -> bool {
        if self.mates.is_empty() && !self.mates.along.moves() {
            return false;
        }
        let now = Instant::now();
        let follows = self.mates.along.who().cloned();
        let mut steps = Vec::new();
        for mate in &mut self.mates.all {
            let mine = follows.as_ref() == Some(&mate.who.key);
            if let Some(step) = mate.todo.iter().find(|s| now < s.ends).filter(|_| mine) {
                steps.push((mate.act, step.what.clone(), now >= step.arrives));
            }
            mate.go_on(now);
        }
        for (act, what, there) in steps {
            self.show_step(act, &what, there, cx);
        }
        if std::mem::take(&mut self.mates.along.due) {
            self.go_to_mate(cx);
        }
        self.needle_goes(now, cx);
        self.mates.all.retain(|m| !m.is_gone(now));
        self.mates.runs = self.mates.all.iter().any(|m| m.moves(now)) || self.mates.along.moves();
        if !self.mates.runs {
            self.wake_mates(now, cx);
        }
        self.mates.runs
    }

    /// Nothing moves: it is drawn again when something changes by itself.
    fn wake_mates(&mut self, now: Instant, cx: &mut Context<Self>) {
        let next = self.mates.all.iter().filter_map(|m| m.changes(now)).min();
        if self.mates.wakes.as_ref().map(|w| w.0) == next {
            return;
        }
        self.mates.wakes = next.map(|then| {
            let wait = then.saturating_duration_since(now) + Duration::from_millis(5);
            let task = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |this, cx| {
                    this.mates.wakes = None;
                    cx.notify();
                });
            });
            (then, task)
        });
    }

    /// The pointers, over everything else of the pane. The mouse does not
    /// notice them.
    pub(super) fn mates_layer(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if self.mates.is_empty() {
            return None;
        }
        let view = cx.entity();
        let paint = move |b: Bounds<Pixels>, _: (), window: &mut Window, cx: &mut gpui::App| {
            view.update(cx, |this, cx| this.paint_mates(b, window, cx));
            // The wheel is a touch as well, wherever it is turned.
            let view = view.clone();
            window.on_mouse_event(move |e: &ScrollWheelEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && b.contains(&e.position) {
                    view.update(cx, |this, cx| this.touched(cx));
                }
            });
        };
        Some(canvas(|_, _, _| {}, paint).absolute().inset_0())
    }

    fn paint_mates(&mut self, b: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let now = Instant::now();
        let theme = active_theme(window, cx);
        let still = !motion(cx);
        let mut all = std::mem::take(&mut self.mates.all);
        let video = self.cut.read(cx).video().clone();
        let mut looks = Vec::new();
        let mut edges = Vec::new();
        let line = self.shows_timeline(cx).then(|| self.line.read(cx));
        for mate in &mut all {
            let ink = colour(&mate.who, &theme);
            for h in mate.held.iter().filter(|h| now >= h.from) {
                let same = line.filter(|l| l.comp() == mate.comp.as_ref());
                if let Some(at) = same.and_then(|l| l.clip_now(&h.clip, now)) {
                    edges.push((at, ink, 1. - (since(h.until, now) / MARKS).min(1.)));
                }
            }
            let comp = mate.comp.clone();
            let place = |spot: &Spot| self.where_is(comp.as_ref(), spot, &video, now, cx);
            let Some(pose) = mate.pose(place, now, still) else { continue };
            if mate.in_tab(now) >= 1. {
                mate.hidden = true;
                continue;
            }
            mate.hidden = false;
            looks.push(Look {
                tip: pose.tip,
                dot: if still { 0. } else { mate.dot(now) },
                ink: fill(&mate.who, &theme),
                name: mate.who.name.to_string().into(),
                says: mate.says.clone(),
                says_it: now < mate.until && !mate.says.is_empty(),
                seen: mate.seen(now),
                held: pose.held,
                rings: pose.rings,
                card: pose.card,
                up: mate.way == Way::Short,
                still,
            });
        }
        let field = line.map(|l| l.field());
        if let Some(field) = field.filter(|_| !edges.is_empty()) {
            let mut brush = Brush::new(field, window, cx);
            draw::edges(&mut brush, &edges);
        }
        let mut brush = Brush::new(b, window, cx);
        let painted = all.iter_mut().filter(|m| m.at.is_some() && !m.hidden);
        let mut both: Vec<_> = looks.iter().zip(painted).collect();
        // Who does something is in front of who rests.
        both.sort_by_key(|(look, _)| look.says_it);
        for (look, mate) in both {
            draw::pointer(&mut brush, look, &mut mate.tag, &theme, now);
        }
        self.mates.all = all;
        // Something began to move only now that it was painted.
        if !self.mates.runs && self.mates.all.iter().any(|m| m.moves(now)) {
            self.mates.runs = true;
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
    }

    /// Where the button of a shelf is in the window, its middle.
    fn shelf_at(&self, shelf: Shelf) -> Option<gpui::Point<Pixels>> {
        let (b, cols) = self.mates.rail.get();
        super::sides::shelf_in(b, cols, shelf)
    }
}

/// How a pointer is painted right now.
struct Pose {
    tip: [f32; 2],
    /// So far it is pressed, from 0 to 1.
    held: f32,
    /// A ring that goes out from where it was pressed.
    rings: Option<f32>,
    card: Option<(Card, f32)>,
}

impl Mate {
    /// Where it is and what it does. Remembers where that was. None: it has
    /// no place right now.
    fn pose(
        &mut self,
        place: impl Fn(&Spot) -> Option<(Way, [f32; 2])>,
        now: Instant,
        still: bool,
    ) -> Option<Pose> {
        let step = self.todo.front().filter(|s| now >= s.begins);
        let spot = step.map_or(&self.rests, |s| &s.what.to);
        let Some((way, to)) = place(spot) else {
            (self.at, self.shift) = (None, None);
            return None;
        };
        let mut pose = Pose { tip: to, held: 0., rings: None, card: self.kept(now) };
        let Some(step) = self.todo.front_mut().filter(|s| now >= s.begins) else {
            if way != self.way && !still {
                self.shift = self.at.map(|at| (at, now));
            }
            if let Some((from, then)) = self.shift {
                pose.tip = bent(from, to, smooth((since(then, now) / SHIFTS).min(1.)));
            }
            (self.way, self.at) = (way, Some(pose.tip));
            return Some(pose);
        };
        self.shift = None;
        // Somebody who was not there yet comes from a little further off.
        let from = *step.from.get_or_insert(self.at.unwrap_or([to[0] + 90., to[1] + 60.]));
        if now < step.arrives {
            let long = step.arrives.duration_since(step.begins).as_secs_f32();
            let k = since(step.begins, now) / long.max(0.01);
            pose.tip = bent(from, to, smooth(k.clamp(0., 1.)));
            if let Hand::Drops { name, kind } = &step.what.hand {
                pose.card = Some((Card::Brings(name.clone().into(), *kind), (k * 4.).min(1.)));
            }
        } else {
            let long = step.ends.duration_since(step.arrives).as_secs_f32().max(0.01);
            let gone = since(step.arrives, now);
            let k = (gone / long).clamp(0., 1.);
            pose.busy(&step.what.hand, k, gone, long);
            if let Hand::Sweeps(end) = &step.what.hand
                && let Some((_, end)) = place(end)
            {
                pose.tip = [0, 1].map(|i| to[i] + (end[i] - to[i]) * k);
            }
        }
        (self.way, self.at) = (way, Some(pose.tip));
        Some(pose)
    }
}

impl Pose {
    /// What the hand does there: so far it is, since so long, in so long.
    fn busy(&mut self, hand: &Hand, k: f32, gone: f32, long: f32) {
        if *hand == Hand::Stands {
            return;
        }
        self.rings = (gone < draw::RINGS).then_some(gone / draw::RINGS);
        // It comes up again a little before it goes on.
        let up = ((long - gone) / 0.07).clamp(0., 1.);
        self.held = (gone / 0.05).min(1.) * up;
        self.card = match hand {
            // It lets go of what it brought.
            Hand::Drops { name, kind } => {
                let card = Card::Brings(name.clone().into(), *kind);
                Some((card, (1. - gone / GOES).clamp(0., 1.)))
            }
            // A card is there quickly.
            _ => hand.card(k).map(|card| (card, (gone / 0.09).min(1.))),
        };
    }
}

impl Hand {
    /// What is seen at the pointer when it is so far.
    fn card(&self, k: f32) -> Option<Card> {
        Some(match self {
            Self::Turns(n) => {
                let k = smooth((k / 0.8).min(1.));
                Card::Knob { name: n.name.into(), value: n.write(k).into(), part: n.part(k) }
            }
            Self::Types(text) => {
                let all = text.chars().count();
                let some = (all as f32 * (k / 0.85).min(1.)).ceil() as usize;
                Card::Words(draw::last_words(text, some).into())
            }
            Self::Chooses { what, now } => {
                let now = if k > 0.35 { now.clone() } else { String::new() };
                Card::Choice { what: what.clone().into(), now: now.into() }
            }
            Self::Stands | Self::Taps | Self::Drops { .. } | Self::Pulls | Self::Sweeps(_) => {
                return None;
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(to: Spot, hand: Hand, lasts: f32, clips: &[(&str, f32)]) -> Move {
        let clips = clips.iter().map(|(id, part)| (Id::from(*id), *part)).collect();
        Move { to, hand, lasts, says: "doing it".into(), clips, seen: None }
    }

    fn mate(now: Instant) -> Mate {
        Mate::new(Who::new("chat-1/2", "Venus"), now)
    }

    fn ms(from: Instant, to: Instant) -> i64 {
        to.saturating_duration_since(from).as_millis() as i64
    }

    #[test]
    fn a_change_is_shown_when_the_pointer_is_there() {
        let now = Instant::now();
        let mut m = mate(now);
        m.at = Some([0., 0.]);
        let trim = step(Spot::Clip("a".into(), 0.), Hand::Pulls, 0.4, &[("a", 0.)]);
        let plan = Plan { comp: None, moves: vec![trim] };
        let paces = m.begins(plan, &[[Some([300., 400.]); 2]], 7, now);
        // Half a thousand points are half a second.
        let there = ms(now, m.todo[0].arrives);
        assert!((470..=490).contains(&there), "{there}");
        let pace = paces.own["a"];
        assert_eq!((ms(now, pace.since), paces.act), (there, 7));
        assert!((pace.lasts - 0.4).abs() < 1e-3);
        // What moves along does it just the same.
        assert_eq!(paces.others, Some(pace));
    }

    #[test]
    fn many_movements_are_faster_not_longer() {
        let now = Instant::now();
        let mut m = mate(now);
        let one = |id: &str| step(Spot::Clip(id.into(), 0.), Hand::Taps, 0.4, &[(id, 0.)]);
        let plan = Plan { comp: None, moves: vec![one("a"), one("b"), one("c")] };
        let paces = m.begins(plan, &[[None; 2]; 3], 1, now);
        let end = ms(now, m.todo[2].ends);
        assert!((1_480..=1_501).contains(&end), "{end}");
        let since = |id: &str| paces.own[id].since;
        assert!(since("a") < since("b") && since("b") < since("c"));
        // The rest goes with the first one.
        assert_eq!(paces.others.unwrap().since, since("a"));
    }

    #[test]
    fn a_sweep_brings_one_after_the_other() {
        let now = Instant::now();
        let mut m = mate(now);
        let layer = TrackId::PICTURE;
        let sweep = Hand::Sweeps(Spot::Moment(900., layer));
        let clips = [("a", 0.), ("b", 0.5), ("c", 1.)];
        let plan =
            Plan { comp: None, moves: vec![step(Spot::Moment(0., layer), sweep, 1., &clips)] };
        let paces = m.begins(plan, &[[Some([0., 0.]), Some([900., 0.])]], 1, now);
        let [a, b, c] = ["a", "b", "c"].map(|id| ms(now, paces.own[id].since));
        assert!((495..=505).contains(&(b - a)) && (995..=1_005).contains(&(c - a)), "{a} {b} {c}");
        // It ends at the other end.
        m.go_on(now + seconds(3.));
        assert_eq!((m.todo.len(), m.rests.clone()), (0, Spot::Moment(900., layer)));
    }

    #[test]
    fn something_new_does_not_wait_for_what_was() {
        let now = Instant::now();
        let mut m = mate(now);
        let plan = |id: &str| Plan {
            comp: None,
            moves: vec![step(Spot::Clip(id.into(), 0.), Hand::Taps, 0.2, &[(id, 0.)])],
        };
        m.begins(plan("a"), &[[None; 2]], 1, now);
        let later = now + Duration::from_millis(50);
        m.begins(plan("b"), &[[None; 2]], 2, later);
        assert_eq!((m.todo.len(), m.act), (1, 2));
        assert!(m.todo[0].begins == later);
        // The first clip is not marked for something still to come.
        assert!(m.held[0].until <= later && m.held[1].from > later);
    }

    #[test]
    fn it_rests_and_costs_nothing() {
        let now = Instant::now();
        let mut m = mate(now);
        let plan = Plan {
            comp: None,
            moves: vec![step(Spot::Clip("a".into(), 0.5), Hand::Taps, 0.2, &[("a", 0.)])],
        };
        m.begins(plan, &[[None; 2]], 1, now);
        let place = |_: &Spot| Some((Way::Line, [200., 100.]));
        m.go_on(now);
        assert!(m.moves(now));
        // It comes from somewhere, and gets there.
        let first = m.pose(place, now, false).unwrap().tip;
        assert!(far(first, [200., 100.]) > 50., "{first:?}");
        let end = m.todo[0].arrives + Duration::from_millis(60);
        m.go_on(end);
        let pose = m.pose(place, end, false).unwrap();
        assert_eq!((pose.tip, pose.held), ([200., 100.], 1.));
        assert!(pose.rings.is_some());
        let later = now + seconds(2.9);
        m.go_on(later);
        assert!(!m.moves(later) && m.says == "doing it" && m.dot(later) == 0.);
        // What it did is not said any more some time later, and then it is
        // only a dot. In between nothing is done at all.
        let first = m.changes(now + seconds(1.)).unwrap();
        let second = m.changes(first).unwrap();
        assert!(ms(first, second) == 5_010 && !m.moves(first + seconds(1.)));
        assert!(m.moves(second) && m.changes(second).is_none());
        assert!(m.dot(second + seconds(FADES)) == 1. && !m.moves(second + seconds(FADES)));
    }

    #[test]
    fn what_was_set_can_be_read() {
        let now = Instant::now();
        let mut m = mate(now);
        let hand = |text: &str| Hand::Types(text.into());
        let one = |text: &str| step(Spot::Clip("a".into(), 0.), hand(text), 0.4, &[]);
        let plan = Plan { comp: None, moves: vec![one("ONE"), one("TWO")] };
        m.begins(plan, &[[None; 2]; 2], 1, now);
        let place = |_: &Spot| Some((Way::Line, [200., 100.]));
        let mut card = |at: Instant| {
            m.go_on(at);
            m.pose(place, at, false).unwrap().card
        };
        let words = |text: &str| Card::Words(text.to_string().into());
        // Half of the first one, and all of it for a moment on its way on.
        let first = now + seconds(0.355);
        let half = card(first + seconds(0.17));
        assert_eq!(half, Some((words("ON"), 1.)));
        let Some((all, seen)) = card(first + seconds(0.45)) else { panic!("it is gone") };
        assert!(all == words("ONE") && (0.3..0.9).contains(&seen), "{seen}");
        assert_eq!(card(first + seconds(0.6)), None);
        // The last one stays until somebody could read it.
        let end = now + seconds(1.51);
        assert_eq!(card(end + seconds(0.5)), Some((words("TWO"), 1.)));
        assert_eq!(card(end + seconds(0.81)), None);
        assert!(!m.moves(end + seconds(0.9)));
    }

    #[test]
    fn another_tab_is_no_jump() {
        let now = Instant::now();
        let mut m = mate(now);
        m.since = now - seconds(9.);
        m.pose(|_| Some((Way::Line, [200., 100.])), now, false);
        m.shift = None;
        let pose = m.pose(|_| Some((Way::Tab, [40., 10.])), now, false).unwrap();
        assert!(far(pose.tip, [200., 100.]) < 1., "{:?}", pose.tip);
        assert!(m.moves(now));
        let later = now + seconds(0.31);
        m.go_on(later);
        assert_eq!(m.pose(|_| Some((Way::Tab, [40., 10.])), later, false).unwrap().tip, [40., 10.]);
        // On a tab it is only the tab's own dot soon after.
        m.until = later;
        assert_eq!((m.in_tab(later), m.moves(later + seconds(0.1))), (0., true));
        assert_eq!((m.seen(later + seconds(0.31)), m.moves(later + seconds(0.31))), (0., false));
        // While the text is open it has no place, and no way back from there.
        assert!(m.pose(|_| None, later, false).is_none() && m.at.is_none());
    }

    #[test]
    fn a_way_is_bent_a_little() {
        let (from, to) = ([0., 0.], [200., 0.]);
        assert_eq!((bent(from, to, 0.), bent(from, to, 1.)[0]), (from, 200.));
        let half = bent(from, to, 0.5);
        assert!((half[0] - 100.).abs() < 1e-3 && (half[1] + 20.).abs() < 1e-3, "{half:?}");
        // The other way it is bent upwards, too.
        assert!(bent(to, from, 0.5)[1] < -19.);
        assert!(bent([0., 0.], [900., 0.], 0.5)[1] > -34.1);
    }
}
