//! What the mouse does on the timeline.

use std::collections::HashSet;

use bhippi_ui::status::motion;
use bhippi_video::{Clip, Id, Kind, What};
use gpui::{
    App, Context, CursorStyle, DispatchPhase, Entity, Hitbox, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ScrollDelta, ScrollWheelEvent, Window,
};

use super::hold::{Grip, Hold, Lift, Onto, With, linked, names};
use super::paint::Held;
use super::rows::RULER;
use super::under::{Part, Scene, Under, stick};
use super::{Line, LineEvent, Tool, Trial};

/// What the mouse holds.
#[derive(Default)]
pub enum Hand {
    #[default]
    None,
    /// The needle.
    Scrub,
    /// The timeline itself: where it was taken, and what was at its left.
    Pan { x: f32, left: f64 },
    /// A frame around clips, from this moment and height on.
    Frame {
        from: (f64, f32),
        on: bool,
        /// Chosen before; the frame adds to them.
        base: HashSet<Id>,
        more: bool,
    },
    Hold {
        hold: Box<Hold>,
        /// One of several that are chosen was pressed. If nothing is moved,
        /// it is the only one afterwards.
        only: Option<Id>,
    },
    /// The bar beside the layers: where it was taken, and how far they were
    /// scrolled.
    Bar { y: f32, top: f32 },
    /// The strip with the whole video: what of its window, what was seen, and
    /// how many pictures one point stands for.
    Mini { what: Mini, x: f32, from: f64, to: f64, each: f64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mini {
    All,
    Start,
    End,
}

impl Hand {
    /// Anything at all.
    pub fn is_busy(&self) -> bool {
        !matches!(self, Hand::None)
    }

    /// Something of the video that would change.
    pub fn holds(&self) -> bool {
        matches!(self, Hand::Hold { hold, .. } if hold.is_on())
    }
}

/// So close to the edge the timeline moves along, in points.
const EDGE: f32 = 26.0;
const EDGE_ROWS: f32 = 16.0;
/// One notch of a wheel, in points.
const NOTCH: f32 = 100.0;

/// Listens to the mouse over this part of the window until it is painted
/// again.
pub(super) fn hear(view: &Entity<Line>, hitbox: Hitbox, window: &mut Window, cx: &mut App) {
    let (style, busy) = {
        let line = view.read(cx);
        (line.cursor(), line.hand.is_busy())
    };
    if busy {
        window.set_window_cursor_style(style);
    } else {
        window.set_cursor_style(style, &hitbox);
    }
    let (v, h) = (view.clone(), hitbox.clone());
    window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
        if phase.bubble() && h.is_hovered(window) {
            v.update(cx, |line, cx| line.press(e, cx));
        }
    });
    let (v, h) = (view.clone(), hitbox.clone());
    window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
        if phase == DispatchPhase::Capture {
            let over = h.is_hovered(window) && !cx.has_active_drag();
            v.update(cx, |line, cx| line.moved(e, over, cx));
        }
    });
    let v = view.clone();
    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture {
            v.update(cx, |line, cx| line.release(cx));
        }
    });
    let v = view.clone();
    window.on_mouse_event(move |e: &ScrollWheelEvent, phase, window, cx| {
        if phase.bubble() && hitbox.should_handle_scroll(window) {
            v.update(cx, |line, cx| line.wheel(e, cx));
            cx.stop_propagation();
        }
    });
}

/// How far a wheel was turned, to the right and up, in points; and whether
/// it turns in notches, so that what it moves has to glide.
pub(super) fn notches(e: &ScrollWheelEvent) -> (f32, f32, bool) {
    match e.delta {
        // Windows counts three lines for a notch.
        ScrollDelta::Lines(d) => {
            (d.x * NOTCH / 3.0, d.y * NOTCH / 3.0, d.x.abs().max(d.y.abs()) >= 1.8)
        }
        ScrollDelta::Pixels(d) => (d.x.into(), d.y.into(), false),
    }
}

impl Line {
    pub(super) fn scene(&self) -> Scene<'_> {
        Scene {
            place: self.place(),
            rows: &self.rows,
            span: self.sight.now,
            lanes: self.lanes.as_ref(),
        }
    }

    pub(super) fn under(&self, [x, y]: [f32; 2]) -> Under {
        let open = |id: &Id| self.picked.clips.contains(id) || self.hover.clip() == Some(id);
        self.scene().under(x.into(), y, open)
    }

    /// The moment under the mouse at which something can be seen.
    fn moment(&self, x: f32) -> i64 {
        (self.sight.now.frame(x.into()).round() as i64).clamp(0, self.last_moment())
    }

    /// These clips, and those linked to them if that is wanted.
    pub(super) fn along(&self, id: &Id) -> Vec<Id> {
        let one = std::slice::from_ref(id);
        if self.link { linked(self.place(), one) } else { one.to_vec() }
    }

    fn how(&self) -> With {
        With {
            snap: self.snap && !self.with.secondary(),
            ripple: self.tool == Tool::Ripple || self.with.alt,
            copy: self.with.alt,
            alone: !self.link,
            beat: self.beat,
        }
    }

    fn seek(&self, at: i64, drag: bool, cx: &mut Context<Self>) {
        cx.emit(LineEvent::Seek { at, drag });
    }

    // -------------------------------------------------------------- press

    fn press(&mut self, e: &MouseDownEvent, cx: &mut Context<Self>) {
        let [x, y] = self.local(e.position);
        (self.mouse, self.with) = (Some([x, y]), e.modifiers);
        self.menu = None;
        cx.emit(LineEvent::Touched);
        cx.notify();
        let on = self.under([x, y]);
        match e.button {
            MouseButton::Middle => {
                self.hand = Hand::Pan { x, left: self.sight.now.left };
                return;
            }
            MouseButton::Right => return self.ask(e.position, on, cx),
            MouseButton::Left => {}
            _ => return,
        }
        if e.click_count == 2 && self.twice(&on, e, cx) {
            return;
        }
        let moment = self.sight.now.frame(x.into());
        let hold = |line: &Self, grip: Grip, only: Option<Id>| {
            let hold = Hold::new(grip, line.place(), line.how(), (moment, y));
            Hand::Hold { hold: Box::new(hold), only }
        };
        match on {
            Under::Ruler => {
                cx.emit(LineEvent::Stop);
                self.hand = Hand::Scrub;
                self.seek(self.moment(x), true, cx);
            }
            Under::Note(id) => cx.emit(LineEvent::Note(id)),
            Under::Marker(id) => {
                let at = self.place().markers.iter().find(|m| m.id == id).map(|m| m.at);
                self.seek(at.unwrap_or(0).min(self.last_moment()), false, cx);
                self.hand = hold(self, Grip::Marker(id), None);
            }
            Under::Key { lane, at } => {
                let Some(lanes) = &self.lanes else { return };
                let (clip, name) = (lanes.clip.clone(), lanes.all[lane].name.clone());
                let key = lanes.all[lane].num.list().iter().find(|k| k.at == at).copied();
                self.picked.key = Some((name.clone(), at));
                if let Some(key) = key {
                    self.hand = hold(self, Grip::Key { clip, name, key }, None);
                }
            }
            Under::Lane(lane) => self.new_key(lane, moment, cx),
            Under::Fold(kind) => self.fold(kind, false, cx),
            Under::Locked(_) => cx.emit(LineEvent::Say("This layer is locked".into())),
            Under::Transition { track, id, end } => {
                self.pick_way(id.clone(), cx);
                let ways = &self.place().tracks[track].transitions;
                let between = ways.iter().find(|t| t.id == id).map(|t| t.between.clone());
                if let Some(between) = between.filter(|_| end) {
                    self.hand = hold(self, Grip::Length { between }, None);
                }
            }
            Under::Nothing | Under::Row(_) => {
                let more = e.modifiers.shift;
                let base = if more { self.picked.clips.clone() } else { HashSet::new() };
                let from = (moment, y + self.rows.top);
                self.hand = Hand::Frame { from, on: false, base, more };
            }
            Under::Clip { id, .. } if self.tool == Tool::Blade => self.cut_at(&id, x, cx),
            Under::Clip { id, part, .. } => {
                let along = self.along(&id);
                if e.modifiers.shift && part == Part::Body {
                    return self.pick_too(&id, along, cx);
                }
                let several = self.picked.clips.len() > along.len();
                let one_of = self.picked.clips.contains(&id);
                if !one_of {
                    self.pick(along, false, cx);
                } else if self.lead.as_ref() != Some(&id) || self.picked.transition.is_some() {
                    self.lead = Some(id.clone());
                    self.picked.transition = None;
                    self.look_at_keys();
                    cx.emit(LineEvent::Picked);
                }
                let only = (several && one_of).then(|| id.clone());
                let inside = self.tool == Tool::Slip && self.has_inside(&id);
                let grip = match part {
                    _ if inside => Grip::Inside(id),
                    Part::Start | Part::End => Grip::End { clip: id, start: part == Part::Start },
                    Part::FadeIn | Part::FadeOut => {
                        Grip::Fade { clip: id, start: part == Part::FadeIn }
                    }
                    Part::Body => {
                        let open = |id: &&Id| {
                            let track = self.place().find(id).map(|(t, _)| t);
                            track.is_some_and(|t| !self.place().tracks[t].head.locked)
                        };
                        let all = self.picked.clips.iter().filter(open).cloned().collect();
                        Grip::Clips { all, by: id }
                    }
                };
                self.hand = hold(self, grip, only);
            }
        }
    }

    /// It has a source or a comp of which another part could be shown.
    fn has_inside(&self, id: &str) -> bool {
        let clip = self.place().clip(id);
        clip.is_some_and(|c| matches!(c.what, What::Source(_) | What::Comp(_)))
    }

    /// Pressed with Shift: chosen as well, or not any more.
    fn pick_too(&mut self, id: &Id, along: Vec<Id>, cx: &mut Context<Self>) {
        if self.picked.clips.contains(id) {
            along.iter().for_each(|id| _ = self.picked.clips.remove(id));
            self.lead = self.lead.take().filter(|l| self.picked.clips.contains(l));
            self.lead = self.lead.take().or_else(|| self.picked.clips.iter().next().cloned());
            self.look_at_keys();
            cx.emit(LineEvent::Picked);
        } else {
            self.pick(along, true, cx);
        }
    }

    pub(crate) fn pick_way(&mut self, id: Id, cx: &mut Context<Self>) {
        self.pick(Vec::new(), false, cx);
        self.picked.transition = Some(id);
        cx.emit(LineEvent::Picked);
    }

    /// Pressed twice: into a comp, or to the settings. False: it is a press
    /// like any other.
    fn twice(&mut self, on: &Under, e: &MouseDownEvent, cx: &mut Context<Self>) -> bool {
        let [x, y] = self.local(e.position);
        // The ends of the clips lie under a transition; here it is meant.
        let way = self.scene().way(x.into(), y);
        match way.as_ref().unwrap_or(on) {
            Under::Clip { id, part: Part::Body | Part::Start | Part::End, .. } => {
                if self.tool == Tool::Blade {
                    return false;
                }
                let comp = self.place().clip(id).and_then(|c| c.comp().cloned());
                match comp {
                    Some(comp) => cx.emit(LineEvent::Open { comp, by: id.clone() }),
                    None => cx.emit(LineEvent::Settings),
                }
                true
            }
            Under::Transition { id, .. } => {
                self.pick_way(id.clone(), cx);
                cx.emit(LineEvent::Settings);
                true
            }
            _ => false,
        }
    }

    // --------------------------------------------------------------- move

    fn moved(&mut self, e: &MouseMoveEvent, over: bool, cx: &mut Context<Self>) {
        if self.has_over() {
            // Something from the library hangs on the mouse. It may have been
            // let go anywhere.
            if !cx.has_active_drag() {
                self.away(cx);
            }
            return;
        }
        let at = self.local(e.position);
        self.with = e.modifiers;
        if self.hand.is_busy() {
            self.mouse = Some(at);
            if e.pressed_button.is_none() {
                // Let go of outside the window.
                return self.release(cx);
            }
            self.drag(cx);
            if self.over_edge() != [0.0; 2] {
                cx.notify();
            }
            return;
        }
        if !over {
            if self.mouse.take().is_some() && self.hover != Under::Nothing {
                self.hover = Under::Nothing;
                cx.notify();
            }
            return;
        }
        self.mouse = Some(at);
        let on = self.under(at);
        // The blade goes with the mouse, everything else shows only once
        // what it points at.
        if on != self.hover || (self.tool == Tool::Blade && on.clip().is_some()) {
            self.hover = on;
            cx.notify();
        }
    }

    /// The mouse, or what lies under it, has moved while something is held.
    pub(super) fn drag(&mut self, cx: &mut Context<Self>) {
        let Some([x, y]) = self.mouse else { return };
        match &self.hand {
            Hand::None => {}
            Hand::Scrub => {
                let at = self.moment(x);
                if at != self.needle {
                    self.seek(at, true, cx);
                }
            }
            Hand::Pan { x: from, left } => {
                let now = self.sight.now;
                let by = f64::from(from - x) + (left - now.left) / now.each;
                self.sight.pan(by, false);
                cx.notify();
            }
            Hand::Bar { y: from, top } => {
                let bar = self.rows.thumb(self.bar_room());
                let Some((_, high)) = bar else { return };
                let way = (self.bar_room() - high).max(1.0);
                let top = top + (y - from) / way * self.rows.most();
                self.rise = None;
                self.rows.scroll_to(top);
                cx.notify();
            }
            Hand::Mini { .. } => self.drag_mini(cx),
            Hand::Frame { .. } => self.frame(x, y, cx),
            Hand::Hold { .. } => self.pull(cx),
        }
    }

    /// Everything the frame touches is chosen.
    fn frame(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let (span, top) = (self.sight.now, self.rows.top);
        let Hand::Frame { from, on, base, .. } = &mut self.hand else { return };
        let [x0, y0] = [span.x(from.0) as f32, from.1 - top];
        if !*on && (x - x0).hypot(y - y0) < 4.0 {
            return;
        }
        *on = true;
        let mut clips = base.clone();
        let wide = [x0.min(x).into(), x0.max(x).into()];
        clips.extend(self.scene().within(wide, [y0.min(y), y0.max(y)]).cloned());
        if clips != self.picked.clips {
            self.picked.clips = clips;
            cx.emit(LineEvent::Picked);
        }
        cx.notify();
    }

    /// Tries out what the hand means now.
    pub(super) fn pull(&mut self, cx: &mut Context<Self>) {
        let Some([x, y]) = self.mouse else { return };
        let (with, wide, needle) = (self.how(), self.sight.wide(), self.needle);
        let video = self.video.clone();
        let Some(place) = video.place(self.comp.as_deref()) else { return };
        let scene =
            Scene { place, rows: &self.rows, span: self.sight.now, lanes: self.lanes.as_ref() };
        let Hand::Hold { hold, .. } = &mut self.hand else { return };
        let begun = hold.is_on();
        if !hold.begins(&scene, x.into(), y) {
            return;
        }
        if !begun {
            cx.emit(LineEvent::Stop);
        }
        let mut aim = hold.aim(&scene, (x.into(), y), wide, needle, with);
        let known = self.trial.as_ref().filter(|t| t.aim.text == aim.text);
        let new = if aim.text.is_empty() {
            video.clone()
        } else if let Some(known) = known {
            known.video.clone()
        } else {
            let hands = crate::cut::Hands { open: self.comp.clone(), ..Default::default() };
            match self.cut.read(cx).try_out(&hands, &aim.text) {
                Ok(done) => done.video,
                // It cannot go there: what it was a moment ago is still meant.
                Err(_) => return,
            }
        };
        let Some(after) = new.place(self.comp.as_deref()) else { return };
        // The source may end before what it would stick to.
        if let Grip::End { clip, start } = &hold.grip
            && let Some(c) = after.clip(clip)
        {
            let edge = if *start { c.at } else { c.end() };
            aim.snap = aim.snap.filter(|s| *s == edge);
        }
        let peek = hold.peek(place, after, needle);
        let same = self.trial.as_ref().is_some_and(|t| t.aim == aim);
        if !same {
            // What is moved hangs on the mouse; the picture shows it too.
            cx.emit(LineEvent::Try(Some((new.clone(), peek))));
            self.trial = Some(Trial { video: new, aim });
        }
        cx.notify();
    }

    // -------------------------------------------------------------- let go

    pub(super) fn release(&mut self, cx: &mut Context<Self>) {
        if !self.hand.is_busy() {
            return;
        }
        let trial = self.trial.take();
        let [x, y] = self.mouse.unwrap_or_default();
        match std::mem::take(&mut self.hand) {
            Hand::Scrub => self.seek(self.moment(x), false, cx),
            Hand::Frame { on: false, more, .. } => {
                if !more {
                    self.pick_none(cx);
                }
                self.seek(self.moment(x), false, cx);
            }
            Hand::Frame { .. } => {
                let mut picked: Vec<_> = self
                    .place()
                    .clips()
                    .filter(|(_, c)| self.picked.clips.contains(&c.id))
                    .map(|(_, c)| (c.at, c.id.clone()))
                    .collect();
                picked.sort();
                self.lead = picked.into_iter().next().map(|(_, id)| id);
                self.look_at_keys();
                cx.emit(LineEvent::Picked);
            }
            Hand::Hold { hold, only } => match trial {
                Some(trial) => self.let_go(&hold, &trial, cx),
                None => {
                    // The end of a clip under a transition can be pulled; who
                    // only clicks there means the transition.
                    let way = matches!(hold.grip, Grip::End { .. })
                        .then(|| self.scene().way(x.into(), y));
                    if let Some(Some(Under::Transition { id, .. })) = way {
                        self.pick_way(id, cx);
                    } else if let Some(id) = only {
                        self.pick(self.along(&id), false, cx);
                    }
                }
            },
            _ => {}
        }
        if let Some(at) = self.mouse {
            self.hover = self.under(at);
        }
        cx.notify();
    }

    /// What was tried out last is done.
    fn let_go(&mut self, hold: &Hold, trial: &Trial, cx: &mut Context<Self>) {
        let text = &trial.aim.text;
        if !text.is_empty() {
            // The clips are where they belong already.
            self.still = true;
            let done = self.run(text, None, cx);
            self.still = false;
            let copied = matches!(hold.grip, Grip::Clips { .. }) && text.starts_with("clip_copy");
            if let Some(done) = done {
                if copied {
                    let new = done.said.first().map(|s| s.clips.clone()).unwrap_or_default();
                    self.pick(new, false, cx);
                } else if let Grip::Key { clip, name, .. } = &hold.grip {
                    // The keyframe stays chosen where it is now.
                    let at = self.place().clip(clip).map_or(0, |c| c.at);
                    let to = trial.aim.moved_key().map(|t| t - at);
                    self.picked.key = to.map(|to| (name.clone(), to));
                }
            }
        }
        // The video is the new one by now: that is what is shown.
        cx.emit(LineEvent::Try(None));
    }

    /// Something is in the hand.
    pub fn is_held(&self) -> bool {
        self.hand.is_busy()
    }

    /// Lets go without doing anything. False: nothing was held.
    pub fn give_up(&mut self, cx: &mut Context<Self>) -> bool {
        if self.naming.take().is_some() {
            cx.emit(LineEvent::Touched);
            cx.notify();
            return true;
        }
        let held = self.hand.is_busy();
        if held {
            self.hand = Hand::None;
            if self.trial.take().is_some() {
                cx.emit(LineEvent::Try(None));
            }
            cx.notify();
        }
        held
    }

    // --------------------------------------------------------------- wheel

    fn wheel(&mut self, e: &ScrollWheelEvent, cx: &mut Context<Self>) {
        let [x, y] = self.local(e.position);
        let (dx, dy, notch) = notches(e);
        self.with = e.modifiers;
        if e.modifiers.secondary() || e.modifiers.alt {
            let by = if dy.abs() >= dx.abs() { dy } else { dx };
            let times = f64::from(by * if notch { 0.0028 } else { 0.011 }).exp();
            self.sight.zoom(times, x.into(), notch && motion(cx));
        } else if dy != 0.0
            && dy.abs() >= dx.abs()
            && !e.modifiers.shift
            && self.rows.most() > 0.0
            && y >= RULER
        {
            // Up and down when there are more layers than fit.
            self.scroll(-dy, notch, cx);
        } else {
            let by = if dx.abs() > dy.abs() { dx } else { dy };
            self.sight.pan(f64::from(-by), notch && motion(cx));
        }
        if self.hand.is_busy() {
            self.drag(cx);
        }
        cx.notify();
    }

    /// How far the mouse is over the edge while something is held that goes
    /// along: right, down.
    pub(super) fn over_edge(&self) -> [f32; 2] {
        let Some([x, y]) = self.mouse else { return [0.0; 2] };
        let (across, up) = match &self.hand {
            Hand::Scrub => (true, false),
            Hand::Frame { on, .. } => (*on, *on),
            Hand::Hold { hold, .. } if hold.is_on() => match hold.grip {
                Grip::Clips { .. } => (true, true),
                Grip::End { .. } | Grip::Marker(_) => (true, false),
                _ => (false, false),
            },
            _ => (self.over.is_some(), self.over.is_some()),
        };
        let wide = self.sight.wide() as f32;
        let high = f32::from(self.at.size.height);
        let over = |at: f32, from: f32, to: f32| (at - from).min(0.0) + (at - to).max(0.0);
        let mut dx = if across { over(x, EDGE, wide - EDGE).clamp(-120.0, 120.0) } else { 0.0 };
        // At the start there is nothing before it.
        if dx < 0.0 && self.sight.now.left <= 0.0 {
            dx = 0.0;
        }
        let most = self.rows.most();
        let mut dy = 0.0;
        if up && most > 0.0 {
            dy = over(y, RULER + EDGE_ROWS, high - EDGE_ROWS).clamp(-40.0, 40.0);
            if (dy < 0.0 && self.rows.top <= 0.0) || (dy > 0.0 && self.rows.top >= most) {
                dy = 0.0;
            }
        }
        [dx, dy]
    }

    // ---------------------------------------------------- what it looks like

    fn cursor(&self) -> CursorStyle {
        match &self.hand {
            Hand::Pan { .. } => return CursorStyle::ClosedHand,
            Hand::Scrub => return CursorStyle::ResizeLeftRight,
            Hand::Mini { what: Mini::All, .. } => return CursorStyle::ClosedHand,
            Hand::Mini { .. } => return CursorStyle::ResizeLeftRight,
            Hand::Hold { hold, .. } if hold.is_on() => {
                return match hold.grip {
                    Grip::Clips { .. } => CursorStyle::Arrow,
                    _ => CursorStyle::ResizeLeftRight,
                };
            }
            _ => {}
        }
        match &self.hover {
            Under::Clip { .. } if self.tool == Tool::Blade => CursorStyle::Crosshair,
            Under::Clip { id, .. } if self.tool == Tool::Slip && self.has_inside(id) => {
                CursorStyle::ResizeLeftRight
            }
            Under::Clip { part: Part::Body, .. } => CursorStyle::Arrow,
            Under::Clip { .. } | Under::Ruler | Under::Key { .. } => CursorStyle::ResizeLeftRight,
            Under::Transition { end: true, .. } => CursorStyle::ResizeLeftRight,
            Under::Marker(_) | Under::Note(_) | Under::Fold(_) => CursorStyle::PointingHand,
            Under::Lane(_) => CursorStyle::Crosshair,
            Under::Locked(_) => CursorStyle::OperationNotAllowed,
            Under::Transition { .. } | Under::Row(_) | Under::Nothing => CursorStyle::Arrow,
        }
    }

    /// What is shown over the clips while something is held.
    pub(super) fn held(&self) -> Held {
        let mut out = Held::default();
        if let Hand::Frame { from, on: true, .. } = &self.hand
            && let Some(to) = self.mouse
        {
            let x = self.sight.now.x(from.0) as f32;
            out.frame = Some([[x, from.1 - self.rows.top], to]);
        }
        if self.tool == Tool::Blade
            && !self.hand.is_busy()
            && let (Under::Clip { id, track, .. }, Some([x, _])) = (&self.hover, self.mouse)
            && let Some((y, h)) = self.rows.slot(*track)
        {
            let at = self.cut_moment(id, x);
            out.blade = Some([self.sight.now.x(at as f64) as f32, y, h]);
        }
        self.held_over(&mut out);
        let (Hand::Hold { hold, .. }, Some(trial)) = (&self.hand, &self.trial) else { return out };
        out.snap = trial.aim.snap;
        if let Some(Lift { onto, from, .. }) = &trial.aim.lift {
            match onto {
                Onto::Same => out.onto = Some(*from),
                Onto::Track(t) => out.onto = Some(*t),
                Onto::New { line, kind } => out.new = Some((*line, *kind)),
            }
        }
        let new = trial.video.place(self.comp.as_deref());
        if let (Some(new), Some([x, y])) = (new, self.mouse)
            && let Some(text) = hold.note(self.place(), new, &trial.aim, self.video.rate)
        {
            // Over the row it belongs to, so that the hand does not cover it.
            let row = match &trial.aim.lift {
                Some(Lift { onto: Onto::New { line, .. }, .. }) => Some(line - 12.0),
                Some(_) => out.onto.and_then(|t| self.rows.slot(t)).map(|s| s.0),
                None => match &hold.grip {
                    Grip::End { clip, .. } | Grip::Inside(clip) | Grip::Fade { clip, .. } => {
                        let track = self.place().find(clip).map(|(t, _)| t);
                        track.and_then(|t| self.rows.slot(t)).map(|s| s.0)
                    }
                    Grip::Marker(_) => Some(RULER + 32.0),
                    _ => None,
                },
            };
            out.note = Some((text.into(), [x, row.unwrap_or(y)]));
        }
        out
    }

    // ------------------------------------------------------------ the blade

    /// Where the blade would cut this clip: beside a clip, a marker or the
    /// needle exactly there.
    fn cut_moment(&self, id: &Id, x: f32) -> i64 {
        let span = self.sight.now;
        let at = span.frame(x.into()).round() as i64;
        if !self.how().snap {
            return at;
        }
        let without = HashSet::from([id.clone()]);
        let points = self.scene().points(self.sight.wide(), self.needle, self.beat, &without);
        stick(&points, [at], 5.0 * span.each).map_or(at, |(p, _)| p)
    }

    fn cut_at(&mut self, id: &Id, x: f32, cx: &mut Context<Self>) {
        let at = self.cut_moment(id, x);
        // With Shift only this one, not the voice and its subtitle.
        let all = if self.with.shift { vec![id.clone()] } else { self.along(id) };
        self.split_at(&all, at, cx);
    }

    /// Cuts those of these clips in two that are there at this moment.
    pub(super) fn split_at(&mut self, ids: &[Id], at: i64, cx: &mut Context<Self>) {
        let inside = |c: &Clip| c.at < at && c.end() > at;
        let place = self.place();
        let some = ids.iter().filter(|id| place.clip(id).is_some_and(|c| inside(c)));
        let all: Vec<Id> = some.cloned().collect();
        if !all.is_empty() {
            self.still = true;
            self.run(&format!("clip_split at={at}f clip={}", names(&all)), None, cx);
            self.still = false;
        }
    }

    /// Kinds that are shown as one row, or not any more.
    pub fn fold(&mut self, kind: Kind, on: bool, cx: &mut Context<Self>) {
        if on {
            self.folds.insert(kind);
        } else {
            self.folds.remove(&kind);
        }
        cx.notify();
    }
}
