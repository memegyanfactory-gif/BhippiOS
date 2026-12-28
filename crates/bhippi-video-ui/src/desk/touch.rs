//! Things taken right in the picture (`docs/video-plan.md` §14.3): titles
//! are pulled where they should stand, pictures too, at their corners they
//! get larger or smaller. What is chosen has a box around it.
//!
//! Every place of the mouse becomes the command that would do it. It is
//! tried out while the hand holds it, and is one step when it lets go.

use std::sync::Arc;

use bhippi_film::draw::{Place as Laid, words};
use bhippi_ui::theme::with_alpha;
use bhippi_video::doc::{Num, What};
use bhippi_video::json::number;
use bhippi_video::seen::{Blend, Change, Spot, Words};
use bhippi_video::table::Say;
use bhippi_video::{Clip, Id, Kind, Prop, Video};
use gpui::{
    AnyElement, App, Bounds, BoxShadow, ClickEvent, Context, Corners, CursorStyle, Modifiers,
    MouseDownEvent, MouseMoveEvent, PathBuilder, Pixels, Point, Rgba, Window, canvas, div, fill,
    point, prelude::*, px, quad, rgb, rgba, size, transparent_black,
};

use super::Desk;
use crate::line::hold::name;
use crate::parts::pulling;

/// From here on a press is a pull.
const STARTS: f32 = 3.;
/// So near it goes to an edge or to the middle.
const SNAPS: f32 = 7.;
/// The handles, and how near one has to be to take one.
const HANDLE: f32 = 10.;
const REACH: f32 = 11.;
/// The ring in the middle of a picture whose shape does not fit.
const RING: f32 = 34.;
/// The box around a text leaves so much room, beside it and over it.
const AIR: Spot2 = [7., 3.];
/// The handle that turns it stands so far over its upper edge.
const KNOB: f32 = 22.;
/// So far from the edges of the picture things look well, in parts of it.
const MARGIN: f32 = 0.05;
/// Places are counted in such parts of a point, so that nothing trembles.
const FINE: f32 = 8.;
/// A picture near its own size takes it.
const WHOLE: f64 = 0.03;
/// And one that stands nearly upright, or at half a right angle, does so.
const UPRIGHT: f64 = 3.;

const TITLES: [f64; 2] = [1.5, 60.];
const PICTURES: [f64; 2] = [0.05, 8.];

type Spot2 = [f32; 2];

/// Where something lies in the picture, in points from its upper left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Lies {
    /// Left, top, right, bottom before it is turned.
    at: [f32; 4],
    /// The box around it leaves so much room, beside it and over it.
    air: Spot2,
    /// Turned to the right around this point, in radians.
    turn: f32,
    around: Spot2,
}

impl Lies {
    fn turned(&self, p: Spot2, by: f32) -> Spot2 {
        let (s, c) = by.sin_cos();
        let [x, y] = [p[0] - self.around[0], p[1] - self.around[1]];
        [self.around[0] + x * c - y * s, self.around[1] + x * s + y * c]
    }

    /// The box around it.
    fn outer(&self) -> [f32; 4] {
        let ([l, t, r, b], [x, y]) = (self.at, self.air);
        [l - x, t - y, r + x, b + y]
    }

    /// Left top, right top, right bottom, left bottom.
    fn corners(&self) -> [Spot2; 4] {
        let [l, t, r, b] = self.outer();
        [[l, t], [r, t], [r, b], [l, b]].map(|p| self.turned(p, self.turn))
    }

    fn mid(&self) -> Spot2 {
        let [l, t, r, b] = self.at;
        self.turned([(l + r) / 2., (t + b) / 2.], self.turn)
    }

    fn holds(&self, p: Spot2, slack: f32) -> bool {
        let [x, y] = self.turned(p, -self.turn);
        let [l, t, r, b] = self.outer();
        x >= l - slack && x <= r + slack && y >= t - slack && y <= b + slack
    }

    /// The corner that can be taken from here.
    fn corner(&self, p: Spot2) -> Option<usize> {
        let far = self.corners().map(|c| apart(c, p));
        let near = (0..4).min_by(|a, b| far[*a].total_cmp(&far[*b]))?;
        (far[near] <= REACH).then_some(near)
    }

    /// The handle that turns it, and where that stands on its upper edge.
    /// `inside`: there is no room over it.
    fn knob(&self, inside: bool) -> [Spot2; 2] {
        let [l, t, r, _] = self.outer();
        let off = if inside { KNOB } else { -KNOB };
        [t + off, t].map(|y| self.turned([(l + r) / 2., y], self.turn))
    }

    /// Whether that handle has no room over it, on a ground that goes so far:
    /// left, top, right, bottom.
    fn is_tight(&self, ground: [f32; 4]) -> bool {
        let [[x, y], _] = self.knob(false);
        let [l, t, r, b] = ground;
        !(l + HANDLE..r - HANDLE).contains(&x) || !(t + HANDLE..b - HANDLE).contains(&y)
    }

    /// Nothing of a picture of this size is seen beside it.
    fn covers(&self, [w, h]: Spot2) -> bool {
        [[0., 0.], [w, 0.], [w, h], [0., h]].into_iter().all(|p| self.holds(p, 1.))
    }
}

fn apart(a: Spot2, b: Spot2) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Sort {
    /// How large its letters really are.
    Title(f64),
    /// All subtitles stand at one height: this one, and the usual one.
    Subtitle([f64; 2]),
    /// So much of it is seen, across and down; 1 is all of it.
    Picture(Spot2),
}

/// Something in the picture that can be taken.
#[derive(Debug, Clone, PartialEq)]
struct Held {
    clip: Arc<Clip>,
    sort: Sort,
    lies: Lies,
}

impl Held {
    fn is_text(&self) -> bool {
        !matches!(self.sort, Sort::Picture(_))
    }

    fn has_handles(&self) -> bool {
        !matches!(self.sort, Sort::Subtitle(_))
    }

    /// Its shape is another one than the video's: what is in its middle can
    /// be chosen, if it is not too small for that.
    fn has_ring(&self) -> bool {
        let [l, t, r, b] = self.lies.at;
        let large = (r - l).min(b - t) > RING * 3.5;
        large && matches!(self.sort, Sort::Picture(seen) if seen[0].min(seen[1]) < 0.89)
    }
}

/// What a clip looks like from outside at a moment: where it lies in a picture
/// of this size, in points. None: it is everywhere, or nowhere.
fn held(video: &Video, kind: Kind, c: &Arc<Clip>, at: i64, room: Spot2) -> Option<Held> {
    let now = (at - c.at) as f64;
    let size = room.map(|n| (n * FINE).round().max(1.) as u32);
    let of = |sort, lies| Some(Held { clip: c.clone(), sort, lies });
    let picture = |shape: [u32; 2]| {
        let spot = Spot::of(c, now);
        if spot.scale <= 0. {
            return None;
        }
        let p = Laid::new(&spot, shape, video.size, size);
        let [[l, r], [t, b]] = [0, 1].map(|side| p.edges(side).map(|n| n as f32 / FINE));
        let seen = [0, 1].map(|i| (p.part[i + 2] - p.part[i]) as f32);
        let around = p.mid.map(|n| n as f32 / FINE);
        let lies = Lies { at: [l, t, r, b], air: [0.; 2], turn: p.turn as f32, around };
        of(Sort::Picture(seen), lies)
    };
    match &c.what {
        What::Text(_) => {
            let own =
                (kind == Kind::Subtitles).then(|| c.say(Say::Style).unwrap_or(&video.subtitles));
            let words = Words {
                clip: c.clone(),
                now,
                opacity: 1.,
                blend: Blend::Normal,
                change: Change::default(),
                subtitles: own.map(|style| (style.into(), video.subtitles_at)),
            };
            let (f, letters) = words::frame(&words, video.rate.per_second(), size);
            let at = [0, 1, 2, 3].map(|i| f[i] * room[i % 2]);
            if let Some(style) = own {
                let usual = words::usual_height(style, size);
                let stands = [video.subtitles_at.unwrap_or(usual), usual];
                let lies = Lies { at, air: AIR, turn: 0., around: [0.; 2] };
                return of(Sort::Subtitle(stands), lies);
            }
            let v = |p| c.value(p, now) as f32;
            let around = [v(Prop::X) * room[0], v(Prop::Y) * room[1]];
            let turn = v(Prop::Turn).to_radians();
            of(Sort::Title(letters.into()), Lies { at, air: AIR, turn, around })
        }
        What::Source(id) => {
            let source = video.source(id).filter(|s| s.has_picture())?;
            picture(source.facts.picture.unwrap_or(video.size))
        }
        What::Comp(_) | What::Code(_) => picture(video.size),
        What::Layer => None,
    }
}

/// How something is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum How {
    /// It goes somewhere else.
    Place,
    /// By this corner: larger or smaller.
    Size(usize),
    Turn,
    /// Another part of the picture is seen.
    Focus,
}

struct Hand {
    held: Held,
    how: How,
    /// The handle that turns it stands inside.
    inside: bool,
    /// The mouse in the picture when it was taken, and the moment.
    from: Spot2,
    at: i64,
    moved: bool,
    /// The lines it goes along right now.
    lines: [Option<f32>; 2],
    text: String,
}

/// What the mouse asks for.
#[derive(Debug, Clone, PartialEq)]
struct Wish {
    nums: Vec<(Prop, f64)>,
    lines: [Option<f32>; 2],
}

impl Hand {
    /// The numbers it has when the mouse is here. `free`: it goes to no line;
    /// `straight`: only across, or only up and down.
    fn wish(&self, p: Spot2, room: Spot2, free: bool, straight: bool) -> Wish {
        let now = (self.at - self.held.clip.at) as f64;
        let was = |prop| self.held.clip.value(prop, now);
        let mut by = [p[0] - self.from[0], p[1] - self.from[1]];
        let none = [None; 2];
        match (self.how, self.held.sort) {
            (How::Place, Sort::Subtitle([stands, usual])) => {
                let mut at = (stands + f64::from(by[1] / room[1])).clamp(0.03, 0.99);
                let near = ((at - usual) as f32 * room[1]).abs() < SNAPS;
                // The line goes along under the words.
                let under = self.held.lies.at[3] + (usual - stands) as f32 * room[1];
                let line = (!free && near).then_some(under);
                if line.is_some() {
                    at = usual;
                }
                Wish { nums: vec![(Prop::Y, tidy(at, 3))], lines: [None, line] }
            }
            (How::Place, _) => {
                if straight {
                    by[usize::from(by[0].abs() >= by[1].abs())] = 0.;
                }
                let lines = if free { none } else { self.snap(&mut by, room) };
                let nums = [Prop::X, Prop::Y].into_iter().enumerate();
                let nums = nums.map(|(i, p)| (p, tidy(was(p) + f64::from(by[i] / room[i]), 4)));
                Wish { nums: nums.collect(), lines }
            }
            (How::Size(_), sort) => {
                let mid = self.held.lies.mid();
                let by = f64::from(apart(p, mid) / apart(self.from, mid).max(8.)).max(0.02);
                let num = match sort {
                    Sort::Title(letters) => {
                        (Prop::Size, tidy((letters * by).clamp(TITLES[0], TITLES[1]), 2))
                    }
                    _ => {
                        let v = (was(Prop::Scale) * by).clamp(PICTURES[0], PICTURES[1]);
                        let v = if !free && (v - 1.).abs() < WHOLE { 1. } else { v };
                        (Prop::Scale, tidy(v, 3))
                    }
                };
                Wish { nums: vec![num], lines: none }
            }
            (How::Turn, _) => {
                let mid = self.held.lies.around;
                let angle = |p: Spot2| (p[1] - mid[1]).atan2(p[0] - mid[0]).to_degrees();
                let by = f64::from(angle(p) - angle(self.from));
                // The short way round.
                let v = was(Prop::Turn) + (by + 540.).rem_euclid(360.) - 180.;
                let near = (v / 45.).round() * 45.;
                let v = match () {
                    _ if straight => (v / 15.).round() * 15.,
                    _ if !free && (v - near).abs() < UPRIGHT => near,
                    _ => v,
                };
                Wish { nums: vec![(Prop::Turn, tidy(v, 1))], lines: none }
            }
            (How::Focus, sort) => {
                let Sort::Picture(seen) = sort else { return Wish { nums: vec![], lines: none } };
                // The picture goes with the mouse, however it is turned.
                let (s, c) = (-self.held.lies.turn).sin_cos();
                let by = [by[0] * c - by[1] * s, by[0] * s + by[1] * c];
                let scale = was(Prop::Scale).max(1e-3);
                let one = |i: usize, prop| {
                    let half = f64::from(seen[i]) / 2.;
                    let far = f64::from(by[i] / room[i]) * f64::from(seen[i]) / scale;
                    let [low, high] = [half.min(0.5), (1. - half).max(0.5)];
                    (prop, tidy((was(prop).clamp(low, high) - far).clamp(low, high), 4))
                };
                let nums = [one(0, Prop::FocusX), one(1, Prop::FocusY)];
                // Where all of it is seen there is nothing to choose.
                let nums = nums.into_iter().zip(seen).filter(|(_, seen)| *seen < 0.999);
                Wish { nums: nums.map(|(n, _)| n).collect(), lines: none }
            }
        }
    }

    /// Goes to the middle, to the edges and to a little beside them.
    fn snap(&self, by: &mut Spot2, room: Spot2) -> [Option<f32>; 2] {
        let lies = &self.held.lies;
        let (mid, text) = (lies.mid(), self.held.is_text());
        [0, 1].map(|i| {
            if by[i] == 0. {
                return None;
            }
            let (from, to) = (lies.at[i], lies.at[i + 2]);
            let edge = room[i] * MARGIN;
            let mut all = vec![(mid[i], room[i] / 2.)];
            if lies.turn == 0. {
                all.extend([(from, edge), (to, room[i] - edge)]);
                if !text {
                    all.extend([(from, 0.), (to, room[i])]);
                }
            }
            let off = |(from, to): &(f32, f32)| to - from - by[i];
            let near = all.iter().min_by(|a, b| off(a).abs().total_cmp(&off(b).abs()))?;
            let far = off(near);
            (far.abs() < SNAPS).then(|| {
                by[i] += far;
                near.1
            })
        })
    }

    /// The command that does it. A number with keyframes gets one here.
    fn command(&self, wish: &Wish) -> String {
        if let (Sort::Subtitle([_, usual]), Some((_, at))) = (self.held.sort, wish.nums.first()) {
            let at = if *at == tidy(usual, 3) { "usual".into() } else { number(*at) };
            return format!("subtitles_style at={at}");
        }
        let c = &self.held.clip;
        let keyed = |p: &Prop| matches!(c.num(*p), Some(Num::Keys(_)));
        let list = |keys: bool| -> String {
            let nums = wish.nums.iter().filter(|(p, _)| keyed(p) == keys);
            nums.map(|(p, v)| format!(" {}={}", p.name(), number(*v))).collect()
        };
        let (still, keys, id) = (list(false), list(true), name(&c.id));
        let mut all = Vec::new();
        if !still.is_empty() {
            all.push(format!("clip_set clip={id}{still}"));
        }
        if !keys.is_empty() {
            all.push(format!("key_set clip={id} at={}f{keys}", self.at));
        }
        all.join("\n")
    }
}

fn tidy(v: f64, digits: i32) -> f64 {
    let k = 10f64.powi(digits);
    (v * k).round() / k
}

/// What the mouse does in the picture.
#[derive(Default)]
pub(super) struct Touch {
    /// Texts can be measured only once their fonts were found.
    pub fonts: bool,
    /// The video as it is tried out now, by whoever does that.
    pub tried: Option<Arc<Video>>,
    /// The ground the picture lies on, seen from its upper left corner: left,
    /// top, right, bottom.
    ground: [f32; 4],
    over: Option<Id>,
    cursor: Option<CursorStyle>,
    hand: Option<Hand>,
    /// This press has chosen or moved something, so it does not play.
    took: bool,
    /// What the last press was on, and where the playhead stood.
    last: Option<(Held, i64)>,
}

impl Touch {
    pub fn cursor(&self) -> Option<CursorStyle> {
        self.cursor
    }

    pub fn is_held(&self) -> bool {
        self.hand.is_some()
    }
}

impl Desk {
    /// The mouse in the picture, and how large that is.
    pub(super) fn in_picture(&self, at: Point<Pixels>) -> (Spot2, Spot2) {
        let b = self.frame.get();
        let p = at - b.origin;
        ([p.x.into(), p.y.into()], [b.size.width.into(), b.size.height.into()])
    }

    /// Not while it plays, in full screen, or while another moment is looked
    /// at.
    fn can_touch(&self) -> bool {
        let away = self.full || self.draws() || self.player.plays || self.player.peek.is_some();
        !away && self.morph.is_none() && self.player.trouble.is_none()
    }

    /// The video as it is seen now.
    fn shown(&self, cx: &App) -> Arc<Video> {
        self.touch.tried.clone().unwrap_or_else(|| self.cut.read(cx).video().clone())
    }

    /// All that lies in the picture now, from the top down, but for what is
    /// locked or not measured yet.
    fn lying(&self, room: Spot2, cx: &App) -> Vec<(Held, Cover)> {
        let (video, line) = (self.shown(cx), self.line.read(cx));
        let Some(place) = video.place(line.comp().map(|c| &**c)) else { return Vec::new() };
        let mut all = Vec::new();
        for track in &place.tracks {
            if track.id.kind.is_sound() || track.head.hidden || track.head.locked {
                continue;
            }
            let Some(clip) = track.hit(line.needle()) else { continue };
            if clip.is_text() && !self.touch.fonts {
                continue;
            }
            let Some(held) = held(&video, track.id.kind, clip, line.needle(), room) else {
                continue;
            };
            let cover = cover(track.id.kind, &held, room);
            all.push((held, cover));
        }
        all
    }

    /// The one that is chosen, if it is seen now.
    fn chosen(&self, all: &[(Held, Cover)], cx: &App) -> Option<Held> {
        let line = self.line.read(cx);
        let clips = &line.picked().clips;
        let mut all = all.iter().map(|(held, _)| held);
        let lead = line.lead().and_then(|l| all.clone().find(|h| h.clip.id == *l));
        lead.or_else(|| all.find(|h| clips.contains(&h.clip.id))).cloned()
    }

    /// What would be taken here, and how.
    fn to_take(&self, p: Spot2, room: Spot2, cx: &App) -> Option<(Held, How)> {
        let all = self.lying(room, cx);
        let own = self.chosen(&all, cx);
        if let Some(own) = &own {
            if let Some(i) = own.lies.corner(p).filter(|_| own.has_handles()) {
                return Some((own.clone(), How::Size(i)));
            }
            let [knob, _] = own.lies.knob(own.lies.is_tight(self.touch.ground));
            if own.has_handles() && apart(knob, p) <= REACH {
                return Some((own.clone(), How::Turn));
            }
            if own.has_ring() && apart(own.lies.mid(), p) <= RING / 2. {
                return Some((own.clone(), How::Focus));
            }
        }
        // Whatever lies on top of the picture goes before the picture itself.
        let top = all
            .into_iter()
            .take_while(|(_, cover)| *cover != Cover::Hides)
            .filter_map(|(held, cover)| (cover == Cover::Part).then_some(held))
            .find(|h| h.lies.holds(p, 2.));
        top.or(own.filter(|h| h.lies.holds(p, 0.))).map(|h| (h, How::Place))
    }

    pub(super) fn touch_down(&mut self, e: &MouseDownEvent, cx: &mut Context<Self>) {
        self.keys = true;
        self.touch.took = false;
        let last = self.touch.last.take();
        if let Some((held, at)) = last.filter(|_| e.click_count > 1) {
            // The first press may have made it play.
            return self.touched_twice(&held, at, cx);
        }
        if !self.can_touch() {
            return;
        }
        let (p, room) = self.in_picture(e.position);
        let Some((held, how)) = self.to_take(p, room, cx) else { return };
        let id = held.clip.id.clone();
        let chosen = self.line.read(cx).picked().clips.contains(&id);
        // A click on a picture that is chosen plays, as anywhere else.
        self.touch.took = held.is_text() || !chosen || how != How::Place;
        self.touch.last = (how == How::Place).then(|| (held.clone(), self.at(cx)));
        if !chosen {
            self.line.update(cx, |l, cx| l.pick(vec![id], e.modifiers.shift, cx));
        }
        let at = self.at(cx);
        let inside = held.lies.is_tight(self.touch.ground);
        let (moved, lines, text) = (false, [None; 2], String::new());
        self.touch.hand = Some(Hand { held, how, inside, from: p, at, moved, lines, text });
        self.touch.over = None;
        cx.notify();
    }

    /// Words can be written, and one looks into a comp.
    fn touched_twice(&mut self, held: &Held, at: i64, cx: &mut Context<Self>) {
        if held.is_text() {
            self.touch.took = true;
            self.keys = false;
            self.ask_settings(cx);
        } else if let Some(comp) = held.clip.comp().cloned() {
            self.touch.took = true;
            self.play(false, cx);
            self.go_to(at, false, cx);
            self.open_comp(comp, Some(held.clip.id.clone()), cx);
        }
    }

    /// The mouse is over the picture, with nothing in its hand.
    pub(super) fn touch_over(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.touch.hand.is_some() || e.pressed_button.is_some() {
            return;
        }
        let (p, room) = self.in_picture(e.position);
        let there = if self.can_touch() { self.to_take(p, room, cx) } else { None };
        let cursor = there.as_ref().map(|(held, how)| cursor(held, *how));
        let clips = &self.line.read(cx).picked().clips;
        let over = there.map(|(h, _)| h.clip.id.clone()).filter(|id| !clips.contains(id));
        self.under_mouse(over, cursor, cx);
    }

    pub(super) fn touch_left(&mut self, cx: &mut Context<Self>) {
        if self.touch.hand.is_none() {
            self.under_mouse(None, None, cx);
        }
    }

    fn under_mouse(
        &mut self,
        over: Option<Id>,
        cursor: Option<CursorStyle>,
        cx: &mut Context<Self>,
    ) {
        if (&self.touch.over, self.touch.cursor) != (&over, cursor) {
            (self.touch.over, self.touch.cursor) = (over, cursor);
            cx.notify();
        }
    }

    pub(super) fn touch_click(&mut self, _: &ClickEvent, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.touch.took) && !self.draws() {
            self.keys = true;
            self.play(!self.player.plays, cx);
        }
    }

    fn touch_pull(&mut self, at: Point<Pixels>, keys: Modifiers, cx: &mut Context<Self>) {
        let (p, room) = self.in_picture(at);
        let Some(hand) = &mut self.touch.hand else { return };
        if !hand.moved && apart(p, hand.from) < STARTS {
            return;
        }
        hand.moved = true;
        let wish = hand.wish(p, room, keys.secondary(), keys.shift);
        let text = hand.command(&wish);
        hand.lines = wish.lines;
        if text == hand.text || text.is_empty() {
            return cx.notify();
        }
        hand.text = text.clone();
        let hands = self.line.read(cx).hands();
        let done = self.cut.read(cx).try_out(&hands, &text);
        match done {
            Ok(done) => {
                self.settings.update(cx, |s, cx| s.see(Some(done.video.clone()), cx));
                self.try_out(Some(&(done.video, None)), cx);
            }
            Err(why) => {
                self.touch_give_up(cx);
                self.say(why.message, cx);
            }
        }
        cx.notify();
    }

    fn touch_done(&mut self, cx: &mut Context<Self>) {
        let Some(hand) = self.touch.hand.take() else { return };
        cx.notify();
        if !hand.moved || hand.text.is_empty() {
            return;
        }
        self.touch.took = true;
        self.settings.update(cx, |s, cx| s.see(None, cx));
        let done = self.line.update(cx, |l, cx| l.run_still(&hand.text, cx));
        self.try_out(None, cx);
        if done.is_some() && matches!(hand.held.sort, Sort::Subtitle(_)) {
            self.say("All subtitles stand there now", cx);
        }
    }

    /// Everything is as it was. False: nothing was held.
    pub(super) fn touch_give_up(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(hand) = self.touch.hand.take() else { return false };
        self.touch.took = true;
        if hand.moved {
            self.settings.update(cx, |s, cx| s.see(None, cx));
            self.try_out(None, cx);
        }
        cx.notify();
        true
    }

    /// What is seen over the picture, which lies here on its ground: left,
    /// top, how wide, how high. And how large the ground is.
    pub(super) fn touch_layer(
        &mut self,
        [left, top, w, h]: [f32; 4],
        ground: Spot2,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        self.touch.ground = [-left, -top, ground[0] - left, ground[1] - top];
        if !self.can_touch() {
            return Vec::new();
        }
        let all = self.lying([w, h], cx);
        let own = self.chosen(&all, cx);
        let over = self.touch.over.as_ref();
        let over = over.and_then(|id| all.iter().map(|(h, _)| h).find(|h| h.clip.id == *id));
        let lines = self.touch.hand.as_ref().map_or([None; 2], |h| h.lines);
        let mut layer = Vec::new();
        let ring = own.as_ref().filter(|h| h.has_ring()).map(|h| h.lies.mid());
        let own = own.iter().map(|h| {
            let inside = match &self.touch.hand {
                Some(hand) => hand.inside,
                None => h.lies.is_tight(self.touch.ground),
            };
            Shape { lies: h.lies, chosen: true, knob: h.has_handles().then_some(inside) }
        });
        let over = over.map(|h| Shape { lies: h.lies, chosen: false, knob: None });
        let boxes: Vec<Shape> = own.chain(over).collect();
        let turns = self.touch.hand.as_ref().filter(|h| h.how == How::Turn && h.moved);
        let turns = turns.zip(boxes.first()).map(|(hand, b)| {
            // Beyond the handle, so that it hides nothing of the thing itself.
            let [knob, edge] = b.lies.knob(hand.inside);
            let at = [0, 1].map(|i| knob[i] + (knob[i] - edge[i]) / KNOB * [30., 20.][i]);
            let v = f64::from(b.lies.turn).to_degrees();
            let text = format!("{}\u{b0}", number(tidy(v, 1)).replace('-', "\u{2212}"));
            ([at[0], at[1] - 9.], text)
        });
        if !boxes.is_empty() || lines != [None; 2] {
            let frame = self.frame.clone();
            let paint = move |_: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
                paint(frame.get(), &boxes, lines, ring, window);
            };
            layer.push(canvas(|_, _, _| (), paint).absolute().inset_0().into_any_element());
        }
        let ring = ring.map(|[x, y]| ([x, y + RING / 2. + 4.], "Always in view".to_string()));
        for ([x, y], text) in ring.into_iter().chain(turns) {
            let text = div()
                .px(px(7.))
                .py(px(2.))
                .rounded(px(6.))
                .bg(rgba(0x000000aa))
                .text_size(px(11.))
                .text_color(rgb(0xffffff))
                .child(text);
            let row = div()
                .absolute()
                .left(px(left + x - 80.))
                .top(px(top + y))
                .w(px(160.))
                .flex()
                .justify_center()
                .child(text);
            layer.push(row.into_any_element());
        }
        if self.touch.hand.is_some() {
            let (view, done) = (cx.entity(), cx.entity());
            let moved = move |at, window: &mut Window, cx: &mut App| {
                let keys = window.modifiers();
                view.update(cx, |this, cx| this.touch_pull(at, keys, cx));
            };
            let pull = pulling(moved, move |_, cx| {
                done.update(cx, |this, cx| this.touch_done(cx));
            });
            layer.push(pull.into_any_element());
        }
        layer
    }
}

/// How much of the picture something covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cover {
    /// A part: a click there means this.
    Part,
    /// All, but one sees through it: a click means what lies under it.
    Through,
    /// All, and nothing is seen under it.
    Hides,
}

fn cover(kind: Kind, held: &Held, room: Spot2) -> Cover {
    if held.is_text() || !held.lies.covers(room) {
        return Cover::Part;
    }
    let c = &held.clip;
    let normal = c.say(Say::Blend).is_none_or(|b| b == "normal");
    // A comp over the picture mostly has no ground of its own.
    let open = c.comp().is_some() && kind != Kind::Picture;
    if normal && !open && c.value(Prop::Opacity, 0.) > 0.999 {
        Cover::Hides
    } else {
        Cover::Through
    }
}

fn cursor(held: &Held, how: How) -> CursorStyle {
    match how {
        How::Place if matches!(held.sort, Sort::Subtitle(_)) => CursorStyle::ResizeUpDown,
        How::Place | How::Focus => CursorStyle::OpenHand,
        How::Turn => CursorStyle::PointingHand,
        How::Size(i) => {
            let (corner, mid) = (held.lies.corners()[i], held.lies.mid());
            if (corner[0] - mid[0]) * (corner[1] - mid[1]) > 0. {
                CursorStyle::ResizeUpLeftDownRight
            } else {
                CursorStyle::ResizeUpRightDownLeft
            }
        }
    }
}

/// What is painted of something.
struct Shape {
    lies: Lies,
    /// Otherwise it only lies under the mouse.
    chosen: bool,
    /// It has handles; the one that turns it stands inside, or over it.
    knob: Option<bool>,
}

fn paint(
    frame: Bounds<Pixels>,
    boxes: &[Shape],
    lines: [Option<f32>; 2],
    ring: Option<Spot2>,
    window: &mut Window,
) {
    let white = rgb(0xffffff);
    let on = |p: Spot2| frame.origin + point(px(p[0]), px(p[1]));
    let whole = window.bounds().size;
    let all = Bounds { origin: Point::default(), size: whole };
    window.paint_layer(all, |window| {
        let [w, h] = [frame.size.width, frame.size.height];
        let ink = with_alpha(white, 0.55);
        for (i, at) in lines.iter().enumerate().filter_map(|(i, l)| Some((i, (*l)?))) {
            let at = px(at.round().min(f32::from(if i == 0 { w } else { h }) - 1.));
            let line = if i == 0 {
                Bounds { origin: frame.origin + point(at, px(0.)), size: size(px(1.), h) }
            } else {
                Bounds { origin: frame.origin + point(px(0.), at), size: size(w, px(1.)) }
            };
            window.paint_quad(fill(line, ink));
        }
        for shape in boxes {
            let ink = if shape.chosen { white } else { with_alpha(white, 0.6) };
            outline(&shape.lies, on, ink, window);
            if let Some(inside) = shape.knob {
                let [knob, edge] = shape.lies.knob(inside).map(on);
                for (wide, ink) in [(3., rgba(0x00000050)), (1.5, white)] {
                    let mut path = PathBuilder::stroke(px(wide));
                    path.move_to(knob);
                    path.line_to(edge);
                    if let Ok(path) = path.build() {
                        window.paint_path(path, ink);
                    }
                }
            }
        }
    });
    window.paint_layer(all, |window| {
        let dot = |c: Spot2, r: f32| Bounds {
            origin: on(c) - point(px(r), px(r)),
            size: size(px(r * 2.), px(r * 2.)),
        };
        for (lies, inside) in boxes.iter().filter_map(|b| Some((&b.lies, b.knob?))) {
            let [knob, _] = lies.knob(inside);
            for at in lies.corners().into_iter().chain([knob]) {
                let place = dot(at, HANDLE / 2.);
                let shadow = BoxShadow {
                    color: rgba(0x00000088).into(),
                    offset: point(px(0.), px(1.)),
                    blur_radius: px(4.),
                    spread_radius: px(0.),
                };
                let round = Corners::all(px(HANDLE / 2.));
                window.paint_shadows(place, round, &[shadow]);
                window.paint_quad(fill(place, white).corner_radii(px(HANDLE / 2.)));
            }
        }
        if let Some(mid) = ring {
            let circle = |r: f32, wide: f32, ink: Rgba, window: &mut Window| {
                let place = dot(mid, r);
                let line =
                    quad(place, px(r), transparent_black(), px(wide), ink, Default::default());
                window.paint_quad(line);
            };
            circle(RING / 2. + 1., 1., rgba(0x00000066), window);
            circle(RING / 2. - 1.5, 1., rgba(0x00000044), window);
            circle(RING / 2., 1.5, white, window);
            window.paint_quad(fill(dot(mid, 2.), white).corner_radii(px(2.)));
        }
    });
}

/// A box, with something dark around it: it is seen on light pictures too.
fn outline(lies: &Lies, on: impl Fn(Spot2) -> Point<Pixels>, ink: Rgba, window: &mut Window) {
    let dark = rgba(0x00000050);
    if lies.turn == 0. {
        let [l, t, r, b] = lies.outer();
        // On whole pixels all four lines look the same.
        let scale = window.scale_factor();
        let whole = |p: Point<Pixels>| p.map(|n| px((f32::from(n) * scale).round() / scale));
        let place = Bounds::from_corners(whole(on([l, t])), whole(on([r, b])));
        let line = |place: Bounds<Pixels>, round: f32, wide: f32, ink: Rgba| {
            quad(place, px(round), transparent_black(), px(wide), ink, Default::default())
        };
        window.paint_quad(line(place.dilate(px(1.)), 4., 1., dark));
        window.paint_quad(line(place, 3., 1.5, ink));
        return;
    }
    for (wide, ink) in [(3.5, dark), (1.5, ink)] {
        let mut path = PathBuilder::stroke(px(wide));
        path.add_polygon(&lies.corners().map(&on), true);
        if let Ok(path) = path.build() {
            window.paint_path(path, ink);
        }
    }
}

#[cfg(test)]
mod tests {
    use bhippi_video::{Facts, NoWorld, Rate, World, run};

    use super::*;

    const ROOM: Spot2 = [960., 540.];

    /// Every film in it is twice as wide as high.
    struct Wide;

    impl World for Wide {
        fn file(&self, path: &str) -> Result<(String, Facts), String> {
            let facts =
                Facts { seconds: Some(20.), picture: Some([2000, 1000]), ..Facts::default() };
            Ok((path.into(), facts))
        }
    }

    fn video(size: [u32; 2], text: &str) -> Arc<Video> {
        run(&Arc::new(Video::new("Try", size, Rate::USUAL)), &Wide, text).unwrap().video
    }

    fn find(v: &Video, id: &str, at: i64, room: Spot2) -> Held {
        let (t, c) = v.main.find(id).unwrap();
        let track = &v.main.tracks[t];
        held(v, track.id.kind, &track.clips[c], at, room).unwrap()
    }

    fn hand(held: Held, how: How, from: Spot2) -> Hand {
        let at = held.clip.at + 30;
        let (lines, text) = ([None; 2], String::new());
        Hand { held, how, inside: false, from, at, moved: true, lines, text }
    }

    /// Takes a clip, pulls it, and lets go.
    fn pull(v: &Arc<Video>, id: &str, how: How, from: Spot2, to: Spot2) -> (String, Arc<Video>) {
        let at = v.main.clip(id).unwrap().at + 30;
        let hand = hand(find(v, id, at, ROOM), how, from);
        let text = hand.command(&hand.wish(to, ROOM, false, false));
        let done = run(v, &NoWorld, &text).unwrap();
        (text, done.video)
    }

    #[test]
    fn a_turned_box_is_held_where_it_is_seen() {
        let at = [100., 100., 300., 200.];
        let flat = Lies { at, air: [0.; 2], turn: 0., around: [200., 150.] };
        assert!(flat.holds([110., 190.], 0.) && !flat.holds([110., 210.], 0.));
        assert_eq!((flat.corner([296., 204.]), flat.corner([200., 150.])), (Some(2), None));
        assert!(!flat.covers([400., 300.]));
        let up = Lies { turn: std::f32::consts::FRAC_PI_2, ..flat };
        // Now it is 100 wide and 200 high around the same middle.
        assert!(up.holds([200., 240.], 0.) && !up.holds([110., 150.], 0.));
        let [a, ..] = up.corners();
        assert!(apart(a, [250., 50.]) < 0.01, "{a:?}");
    }

    #[test]
    fn a_picture_lies_where_it_is_drawn() {
        let v = video(
            [1920, 1080],
            "source_add file=a.mp4\nclip_add source=a at=0 length=4s id=main\n\
             clip_add source=a at=0 length=4s scale=0.5 x=0.2 track=overlay id=small fit=whole\n\
             clip_add source=a at=0 length=4s track=\"overlay 2\" id=full fit=fill",
        );
        let full = find(&v, "full", 10, ROOM);
        assert_eq!(cover(Kind::Overlay, &full, ROOM), Cover::Hides);
        // Its sides are cut off, so there is something to choose.
        let Sort::Picture(seen) = full.sort else { panic!() };
        assert!((seen[0] - 0.8889).abs() < 0.001 && seen[1] == 1. && full.has_ring());
        let small = find(&v, "small", 10, ROOM);
        let [l, t, r, b] = small.lies.at;
        assert!((r - l - 480.).abs() < 0.3 && (b - t - 240.).abs() < 0.3, "{l} {t} {r} {b}");
        assert!((small.lies.mid()[0] - (480. + 192.)).abs() < 0.3);
        assert!(!small.has_ring());
        assert_eq!(cover(Kind::Overlay, &small, ROOM), Cover::Part);
    }

    #[test]
    fn a_title_is_pulled_to_the_middle() {
        let v = video([1920, 1080], "title_add HELLO at=0 length=4s x=0.3 y=0.4 id=t");
        let was = find(&v, "t", 30, ROOM);
        let mid = was.lies.mid();
        // Nearly to the middle, across and down.
        let to = [480. - mid[0] + 104., 270. - mid[1] + 97.];
        let (text, now) = pull(&v, "t", How::Place, [100., 100.], to);
        let mid = find(&now, "t", 30, ROOM).lies.mid();
        assert!((mid[0] - 480.).abs() < 0.2 && (mid[1] - 270.).abs() < 0.2, "{mid:?} {text}");
        // Held freely it stays where the mouse is.
        let hand = hand(was, How::Place, [100., 100.]);
        let free = hand.wish(to, ROOM, true, false);
        assert_eq!(free.lines, [None; 2]);
        assert!((free.nums[0].1 - (0.3 + f64::from(to[0] - 100.) / 960.)).abs() < 1e-3);
        // Straight on: only one of the two changes.
        let straight = hand.wish([300., 130.], ROOM, true, true);
        assert_eq!(straight.nums[1], (Prop::Y, 0.4));
        assert!(straight.nums[0].1 > 0.5);
    }

    #[test]
    fn a_corner_makes_it_larger() {
        let v = video([1920, 1080], "title_add HELLO at=0 length=4s size=8 id=t");
        let was = find(&v, "t", 30, ROOM);
        let (mid, corner) = (was.lies.mid(), was.lies.corners()[2]);
        let twice = [0, 1].map(|i| mid[i] + (corner[i] - mid[i]) * 2.);
        let (text, now) = pull(&v, "t", How::Size(2), corner, twice);
        assert_eq!(text, "clip_set clip=t size=16");
        let wide = |h: &Held| h.lies.at[2] - h.lies.at[0];
        assert!((wide(&find(&now, "t", 30, ROOM)) / wide(&was) - 2.).abs() < 0.01);
    }

    #[test]
    fn a_handle_over_it_turns_it() {
        let v = video([1920, 1080], "title_add HELLO at=0 length=4s x=0.5 y=0.5 turn=10 id=t");
        let was = find(&v, "t", 30, ROOM);
        let [knob, edge] = was.lies.knob(false);
        assert!((apart(knob, edge) - KNOB).abs() < 0.01 && knob[0] > 480.);
        // A quarter to the right around its middle.
        let to = [480. - (knob[1] - 270.), 270. + (knob[0] - 480.)];
        let hand = hand(was, How::Turn, knob);
        assert_eq!(hand.wish(to, ROOM, true, false).nums, [(Prop::Turn, 100.)]);
        // Nearly upright is upright, and in steps when it goes straight.
        assert_eq!(hand.wish([482., 100.], ROOM, false, false).nums[0].1, 0.);
        assert_eq!(hand.wish(to, ROOM, false, true).nums[0].1, 105.);
        // Where there is no room over it the handle stands inside.
        assert!(!hand.held.lies.is_tight([-40., -40., 1000., 580.]));
        assert!(hand.held.lies.is_tight([-40., 240., 1000., 580.]));
    }

    #[test]
    fn what_was_written_smaller_gets_smaller_at_once() {
        let long = "title_add \"A very long title that goes on and on until it ends\" size=20";
        let v = video([1920, 1080], &format!("{long} at=0 length=4s id=t"));
        let was = find(&v, "t", 30, ROOM);
        let (mid, corner) = (was.lies.mid(), was.lies.corners()[1]);
        let to = [0, 1].map(|i| mid[i] + (corner[i] - mid[i]) * 0.9);
        let (_, now) = pull(&v, "t", How::Size(1), corner, to);
        let wide = |h: &Held| h.lies.at[2] - h.lies.at[0];
        assert!((wide(&find(&now, "t", 30, ROOM)) / wide(&was) - 0.9).abs() < 0.01);
    }

    #[test]
    fn what_has_keyframes_gets_one_here() {
        let v = video(
            [1920, 1080],
            "source_add file=a.mp4\nclip_add source=a at=1s length=4s id=c scale=[1, 1.2]",
        );
        let (text, _) = pull(&v, "c", How::Size(0), [0., 0.], [-96., -54.]);
        assert!(text.starts_with("key_set clip=c at=60f scale="), "{text}");
        let (text, now) = pull(&v, "c", How::Place, [0., 0.], [100., 0.]);
        assert!(text.starts_with("clip_set clip=c x="), "{text}");
        assert!(now.main.clip("c").unwrap().value(Prop::X, 0.) > 0.09);
    }

    #[test]
    fn another_part_of_a_wide_picture_is_seen() {
        let v = video([1080, 1080], "source_add file=a.mp4\nclip_add source=a at=0 length=4s id=c");
        let room = [500., 500.];
        let was = find(&v, "c", 30, room);
        assert_eq!(was.sort, Sort::Picture([0.5, 1.]));
        let hand = hand(was, How::Focus, [250., 250.]);
        // Pulled to the right, what is left of it comes into view.
        let wish = hand.wish([350., 300.], room, false, false);
        assert_eq!(wish.nums, [(Prop::FocusX, 0.4)]);
        // Not further than its edge.
        assert_eq!(hand.wish([900., 250.], room, false, false).nums, [(Prop::FocusX, 0.25)]);
    }

    #[test]
    fn subtitles_go_up_and_down_together() {
        let v = video([1920, 1080], "subtitle_add text=\"Hello there\" at=0 length=2s id=s");
        let was = find(&v, "s", 10, ROOM);
        assert_eq!(was.sort, Sort::Subtitle([0.885; 2]));
        let (text, now) = pull(&v, "s", How::Place, [480., 470.], [700., 200.]);
        assert_eq!(text, "subtitles_style at=0.385");
        assert_eq!(now.subtitles_at, Some(0.385));
        // Back near its usual place it goes there.
        let (text, now) = pull(&now, "s", How::Place, [480., 200.], [480., 473.]);
        assert_eq!((text.as_str(), now.subtitles_at), ("subtitles_style at=usual", None));
    }
}
