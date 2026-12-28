//! Clips as they are painted: their pictures side by side, their waves,
//! names, fades and keyframes. Only what can be seen is looked at, and what
//! is too narrow to show anything is one plain bar, so a layer with
//! thousands of clips costs no more than one with twenty.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use bhippi_film::copy::{Strip, Waves};
use bhippi_film::draw::Grade;
use bhippi_film::ticks::SECOND;
use bhippi_ui::icons::Icon;
use bhippi_video::seen::{Change, Eye};
use bhippi_video::{Clip, Id, Kind, Num, Prop, Say, Track, TrackId, Video, What};
use gpui::{BoxShadow, Corners, RenderImage, Rgba, SharedString};
use gpui::{linear_color_stop, linear_gradient};
use gpui::{pattern_slash, point, px, rgb, rgba};

use super::brush::{Box4, Brush, Fits, Pen};
use super::hold::{Lift, Onto};
use super::rows::{RULER, usual};
use super::shades::{Shades, part};
use super::span::Span;
use super::thumbs::{Films, How, Of, Thumbs, coarse};
use super::under::{BAR, DOT, Scene, THIN};
use crate::strip;

/// What is known of a source: enough to paint it.
#[derive(Clone, Default)]
pub struct Film {
    /// Small pictures, and whether they are the good ones: before the copy is
    /// made there are only a few for the whole film.
    pub strip: Option<(Arc<Strip>, bool)>,
    /// Those few. They stand in until the good ones are made.
    pub look: Option<Arc<Strip>>,
    pub waves: Option<Arc<Waves>>,
    /// How much its wave is raised, see [`strip::lift`].
    pub up: f32,
    /// How wide it is for its height.
    pub shape: Option<f32>,
    /// Its file is not there, or cannot be used.
    pub missing: bool,
    /// How often it was another file.
    pub version: u32,
    pub copying: Option<f32>,
}

/// What a comp's clip says of it.
#[derive(Clone, Default)]
pub struct Inside {
    pub clips: usize,
    pub heard: bool,
    /// Which of its films can be seen by now, as a number: its pictures are
    /// made again when there are more.
    pub films: u64,
}

/// What is chosen.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Picked {
    pub clips: HashSet<Id>,
    pub transition: Option<Id>,
    /// A keyframe of the clip whose keyframes are shown: the row and when.
    pub key: Option<(Arc<str>, i64)>,
}

impl Picked {
    pub fn is_empty(&self) -> bool {
        self.clips.is_empty() && self.transition.is_none() && self.key.is_none()
    }
}

/// When something that has changed is shown, and how long that takes, in
/// seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pace {
    /// This may be to come: an agent's pointer has to get there first.
    pub since: Instant,
    pub lasts: f32,
}

impl Pace {
    /// So far it is, from 0 to 1.
    pub fn part(&self, now: Instant) -> f32 {
        let p = now.saturating_duration_since(self.since).as_secs_f32() / self.lasts;
        let p = p.clamp(0.0, 1.0);
        // What a hand pulls along begins softly, too.
        if self.lasts > GLIDES { smooth(p) } else { 1.0 - (1.0 - p).powi(3) }
    }

    pub fn has_begun(&self, now: Instant) -> bool {
        now >= self.since
    }

    pub fn is_over(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.since).as_secs_f32() >= self.lasts
    }
}

/// Slow, fast, slow.
pub fn smooth(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Where a clip was: when and how long, on which layer, and where that was.
/// No layer: it was on its way between two.
#[derive(Debug, Clone, Copy)]
pub struct Before {
    pub across: [f64; 2],
    pub layer: Option<TrackId>,
    pub slot: (f32, f32),
}

/// A clip on its way from where it was. None: it is new.
#[derive(Debug, Clone, Copy)]
pub struct Glide {
    pub pace: Pace,
    pub from: Option<Before>,
    /// Which change it belongs to: [`Paces::act`](super::guide::Paces).
    pub act: u32,
}

impl Glide {
    /// Where it is painted right now, when it belongs into `to`, and how much
    /// of it is seen. `slot`: where a layer is, as long as it is there.
    pub fn at(
        &self,
        to: Box4,
        now: Instant,
        span: Span,
        slot: impl Fn(TrackId) -> Option<(f32, f32)>,
    ) -> (Box4, f32) {
        let p = self.pace.part(now);
        let [x, y, w, h] = to;
        let Some(was) = self.from else { return ([x, y + (1.0 - p) * 5.0, w, h], p) };
        let mix = |a: f32, b: f32| a + (b - a) * p;
        let (top, high) = was.layer.and_then(slot).unwrap_or(was.slot);
        let [at, long] = was.across;
        let from = [span.x(at) as f32, span.wide(long) as f32];
        ([mix(from[0], x), mix(top, y), mix(from[1], w), mix(high, h)], 1.0)
    }
}

/// How long clips take to where they are now, when nobody says otherwise.
pub const GLIDES: f32 = 0.18;

/// One clip where it is painted.
pub(super) struct Card<'a> {
    pub c: &'a Clip,
    pub kind: Kind,
    pub b: Box4,
    r: f32,
    /// How much of it is seen.
    pub much: f32,
    locked: bool,
    /// Where its name begins and how much room it has.
    name: [f32; 2],
    /// Its name stands over the wave.
    row: bool,
}

struct Bar {
    b: Box4,
    colour: Rgba,
}

/// All that is painted, as it is now.
pub struct Board<'a> {
    pub video: &'a Arc<Video>,
    pub scene: Scene<'a>,
    pub shades: Shades,
    pub films: &'a HashMap<Id, Film>,
    pub comps: &'a HashMap<Id, Inside>,
    pub picked: &'a Picked,
    /// The clip under the mouse.
    pub hover: Option<&'a Id>,
    pub glides: &'a HashMap<Id, Glide>,
    /// The cutting tool is taken: clips have no ends to pull.
    pub blade: bool,
    /// Rows of keyframes are shown, so clips do not need theirs.
    pub keys: bool,
    /// Layers somebody works on, each with a faint colour.
    pub tints: Vec<(Kind, Rgba)>,
    pub now: Instant,
    pub memory: &'a mut Memory,
}

/// What is kept from one painting to the next.
#[derive(Default)]
pub struct Memory {
    pub thumbs: Thumbs,
    pub fits: Fits,
    /// Of the video that is shown now.
    pub names: HashMap<Id, SharedString>,
    /// What comps look like at a moment, as a number.
    pub marks: HashMap<(Id, u32), u64>,
    pub eye: Option<Arc<Eye>>,
    pub strips: Option<Arc<Films>>,
}

impl Memory {
    /// Another video is shown.
    pub fn forget(&mut self) {
        self.names.clear();
        self.marks.clear();
        self.eye = None;
    }
}

impl<'a> Board<'a> {
    /// All clips that can be seen, except those that hang on the mouse.
    pub fn clips(&mut self, b: &mut Brush, without: Option<&HashSet<Id>>) {
        let (mut cards, mut bars) = (Vec::new(), Vec::new());
        let place = self.scene.place;
        let solo = place.tracks.iter().any(|t| t.head.solo);
        let (first, last) = (self.scene.span.frame(-4.0), self.scene.span.frame(b.wide().into()));
        for row in self.scene.rows.seen() {
            for (i, track) in row.tracks().enumerate() {
                let (y, h) = row.slot(i);
                if y + h <= RULER || y >= b.high() {
                    continue;
                }
                let t = &place.tracks[track];
                let off = is_off(&t.head, t.id.kind, solo);
                let there = Lane { kind: t.id.kind, locked: t.head.locked, y, h, off };
                let some = t.between(first.floor() as i64, last.ceil() as i64 + 1);
                self.lane(t, some, &there, without, &mut cards, &mut bars, b.wide());
            }
        }
        b.layer(|b| {
            for bar in &bars {
                b.fill(bar.b, bar.colour);
            }
        });
        self.paint(b, &cards, false);
    }

    /// One layer: what is wide enough becomes a card, the rest are bars.
    #[allow(clippy::too_many_arguments)]
    fn lane(
        &self,
        t: &Track,
        clips: &'a [Arc<Clip>],
        lane: &Lane,
        without: Option<&HashSet<Id>>,
        cards: &mut Vec<Card<'a>>,
        bars: &mut Vec<Bar>,
        wide: f32,
    ) {
        let slim = lane.h < BAR as f32;
        let edge = self.shades.of(lane.kind).edge;
        let plain = part(edge, if lane.off { 0.25 } else { 0.72 });
        let (y, h) = if slim { (lane.y, lane.h) } else { (lane.y + 2.0, lane.h - 4.0) };
        let mut open: Option<[f32; 2]> = None;
        let close = |open: &mut Option<[f32; 2]>, bars: &mut Vec<Bar>| {
            if let Some([x, w]) = open.take() {
                let b = [x, y, w.max(1.0), h.max(1.2)];
                bars.push(Bar { b, colour: plain.into() });
            }
        };
        let halves = (!t.transitions.is_empty() && !slim).then(|| self.halves(t));
        for c in clips {
            if without.is_some_and(|w| w.contains(&c.id)) {
                continue;
            }
            let (from, to) = self.scene.across(c);
            let (x, w) = (from as f32, (to - from) as f32);
            if (w >= BAR as f32 && !slim) || self.glides.contains_key(&c.id) && !slim {
                close(&mut open, bars);
                let beside = halves.as_ref().and_then(|h| h.get(&c.id)).copied();
                let card = self.card(c, lane, [x, w], beside.unwrap_or_default());
                if card.b[0] < wide && card.b[0] + card.b[2] > 0.0 {
                    cards.push(card);
                }
                continue;
            }
            if self.picked.clips.contains(&c.id) {
                close(&mut open, bars);
                let b = [x, y, (w - 0.6).max(1.5), h.max(1.2)];
                bars.push(Bar { b, colour: self.shades.chosen });
                continue;
            }
            match &mut open {
                // Those that nearly touch become one.
                Some([bx, bw]) if w < 2.5 && x <= *bx + *bw + 0.7 => *bw = bw.max(x + w - *bx),
                _ => {
                    close(&mut open, bars);
                    open = Some([x, if w >= 2.5 { w - 0.8 } else { w }]);
                }
            }
        }
        close(&mut open, bars);
    }

    /// How far transitions reach into the clips beside them: at the start,
    /// at the end.
    fn halves(&self, t: &Track) -> HashMap<Id, [f32; 2]> {
        let mut out: HashMap<Id, [f32; 2]> = HashMap::new();
        for q in &t.transitions {
            let half = (self.scene.span.wide(q.length as f64).max(THIN) / 2.0) as f32;
            out.entry(q.between[1].clone()).or_default()[0] = half;
            out.entry(q.between[0].clone()).or_default()[1] = half;
        }
        out
    }

    pub(super) fn card(
        &self,
        c: &'a Clip,
        lane: &Lane,
        [x, w]: [f32; 2],
        beside: [f32; 2],
    ) -> Card<'a> {
        let kind = lane.kind;
        let mut b = [x, lane.y, w, lane.h];
        let mut much = if lane.off { 0.35 } else { 1.0 };
        if let Some(glide) = self.glides.get(&c.id) {
            let slot = |layer| self.scene.slot(layer);
            let (now, seen) = glide.at(b, self.now, self.scene.span, slot);
            (b, much) = (now, much * seen);
        }
        // A thin gap to the next one.
        b[2] = (b[2] - 1.0).max(2.0);
        let [x, _, w, h] = b;
        let from = (x + beside[0]).max(0.0) + 7.0;
        let room = x + w - from - 6.0 - beside[1];
        Card {
            c,
            kind,
            b,
            r: (h * 0.28).min(w / 2.0).min(7.0),
            much,
            locked: lane.locked,
            name: [from, room],
            row: kind.is_sound() && h >= 23.0 && room > 30.0,
        }
    }

    /// Clips that were removed a moment ago, and how far they are gone.
    pub fn ghosts(&mut self, b: &mut Brush, all: &[(&'a Clip, usize, f32)]) {
        let mut cards = Vec::new();
        for (c, track, p) in all {
            let Some((y, h)) = self.scene.rows.slot(*track) else { continue };
            let kind = self.scene.place.tracks[*track].id.kind;
            let lane = Lane { kind, locked: false, y, h, off: false };
            let (from, to) = self.scene.across(c);
            let mut card = self.card(c, &lane, [from as f32, (to - from) as f32], [0.0; 2]);
            let [x, y, w, h] = card.b;
            card.b = [x + w * 0.03 * p, y + 2.0 * p, w * (1.0 - 0.06 * p), h - 4.0 * p];
            card.much = (1.0 - p).max(0.0);
            if h > 5.0 && x < b.wide() && x + w > 0.0 {
                cards.push(card);
            }
        }
        self.paint(b, &cards, true);
    }

    /// Clips that hang on the mouse: where they would fall.
    pub fn lift(&mut self, b: &mut Brush, lift: &Lift) {
        let by = lift.by as f64;
        let (first, last) = (self.scene.span.frame(-4.0), self.scene.span.frame(b.wide().into()));
        let mut all = Vec::new();
        for (track, t) in self.scene.place.tracks.iter().enumerate() {
            let onto = if track == lift.from { &lift.onto } else { &Onto::Same };
            let slot = match onto {
                Onto::Same => self.scene.rows.slot(track),
                Onto::Track(t) => self.scene.rows.slot(*t),
                Onto::New { line, kind } => {
                    let h = usual(*kind);
                    Some((line - h / 2.0, h))
                }
            };
            let Some((y, h)) = slot else { continue };
            let some = t.between((first - by).floor() as i64, (last - by).ceil() as i64 + 1);
            let some = some.iter().filter(|c| lift.ids.contains(&c.id));
            all.extend(some.map(|c| (&**c, track, y, h, by)));
        }
        self.lifted(b, &all);
    }

    /// The same for clips one by one: which, of which layer, how high and
    /// how far away.
    fn lifted(&mut self, b: &mut Brush, all: &[(&'a Clip, usize, f32, f32, f64)]) {
        let solo = self.scene.place.tracks.iter().any(|t| t.head.solo);
        let mut cards = Vec::new();
        for (c, track, y, h, by) in all {
            let t = &self.scene.place.tracks[*track];
            let (kind, off) = (t.id.kind, is_off(&t.head, t.id.kind, solo));
            let lane = Lane { kind, locked: t.head.locked, y: *y, h: *h, off };
            let (from, to) = self.scene.across(c);
            let by = self.scene.span.wide(*by) as f32;
            let mut card = self.card(c, &lane, [from as f32 + by, (to - from) as f32], [0.0; 2]);
            card.much *= 0.94;
            if card.b[0] < b.wide() && card.b[0] + card.b[2] > 0.0 {
                cards.push(card);
            }
        }
        let shadow = [BoxShadow {
            color: rgba(0x000000b0).into(),
            offset: point(px(0.), px(5.)),
            blur_radius: px(16.),
            spread_radius: px(0.),
        }];
        b.layer(|b| {
            for card in cards.iter().take(60) {
                let place = b.place(card.b);
                b.window.paint_shadows(place, Corners::all(px(card.r)), &shadow);
            }
        });
        self.paint(b, &cards, true);
    }

    /// Layer by layer: grounds, pictures, what lies on them, names, what one
    /// can take hold of.
    pub(super) fn paint(&mut self, b: &mut Brush, cards: &[Card<'a>], lifted: bool) {
        if cards.is_empty() {
            return;
        }
        b.layer(|b| cards.iter().for_each(|c| faint(b, c, |b| self.ground(b, c))));
        b.layer(|b| cards.iter().for_each(|c| faint(b, c, |b| self.pictures(b, c))));
        b.layer(|b| cards.iter().for_each(|c| faint(b, c, |b| self.inner(b, c))));
        b.layer(|b| cards.iter().for_each(|c| faint(b, c, |b| self.names(b, c))));
        b.layer(|b| cards.iter().for_each(|c| faint(b, c, |b| self.grips(b, c, lifted))));
    }

    fn ground(&self, b: &mut Brush, card: &Card) {
        let shade = self.shades.of(card.kind);
        match card.c.what {
            What::Layer => {
                b.round(card.b, card.r, self.shades.layer);
                let lines = pattern_slash(self.shades.veil(0.05).into(), 3.0, 8.0);
                b.round(card.b, card.r, lines);
            }
            What::Code(_) => b.round(card.b, card.r, self.shades.code),
            _ => b.round(card.b, card.r, shade.fill),
        }
        if self.is_missing(card) {
            b.round(card.b, card.r, pattern_slash(part(self.shades.missing, 0.22), 2.5, 7.0));
        }
    }

    /// Its film cannot be shown or heard.
    fn is_missing(&self, card: &Card) -> bool {
        self.film_of(card).is_some_and(|f| f.missing)
    }

    // ------------------------------------------------------- its pictures

    fn pictures(&mut self, b: &mut Brush, card: &Card) {
        if self.is_missing(card) {
            return;
        }
        let empty = part(self.shades.of(card.kind).edge, 0.10);
        let there = self.shots(b, card, &mut |b, tile, image| match image {
            Some(image) => tile.paint(b, card, image),
            None => tile.empty(b, card, empty),
        });
        if !there {
            // There is no picture yet, or never.
            b.round(card.b, card.r, part(self.shades.of(card.kind).edge, 0.08));
        }
    }

    /// Gives each of a clip's small pictures that can be seen to `put`, with
    /// what there is of it by now. False: it should have some and has none.
    pub(super) fn shots(&mut self, b: &mut Brush, card: &Card, put: Put) -> bool {
        match &card.c.what {
            What::Source(id) if card.kind.is_picture() => self.film(b, card, id, put),
            What::Comp(id) if card.kind.is_picture() => self.comp(b, card, id, put),
            _ => true,
        }
    }

    fn film(&mut self, b: &mut Brush, card: &Card, id: &Id, put: Put) -> bool {
        let films = self.films;
        let Some(film) = films.get(id) else { return true };
        let Some((strip, good)) = &film.strip else { return false };
        let per_second = self.video.rate.per_second();
        // A better copy comes after the first look, and another file after
        // both of them. Until there are pictures of the newest, those before
        // stand in.
        let of = Of::Film(id.clone(), film.version * 2 + u32::from(*good));
        let before = film.version.checked_sub(1).map(|v| Of::Film(id.clone(), v * 2 + 1));
        let c = card.c;
        let moves = [Prop::Light, Prop::Contrast, Prop::Saturation, Prop::Warmth, Prop::Tint]
            .into_iter()
            .chain([Prop::Amount])
            .any(|p| c.num(p).is_some_and(Num::moves));
        let grade = |l: f64| Grade::of(&Change::plain(c, l));
        let still = grade(0.0);
        let mark = still.mark();
        let shape = film.shape.unwrap_or(16.0 / 9.0);
        let high = card.b[3] * b.scale();
        let look = film.look.as_ref().filter(|_| *good);
        let first = look.map(|l| (l, Of::Film(id.clone(), film.version * 2)));
        for tile in tiles(c, card.b, shape, self.scene.span.each, b.wide()) {
            let at = (tile.source.max(0.0) / per_second * SECOND as f64) as i64;
            // Two of them stand for a second.
            let covers = if *good { tile.covers / per_second * 2.0 } else { 1.0 };
            let i = coarse(strip.shown(at), covers);
            let (grade, look) = if moves {
                let g = grade(tile.at);
                (g, g.mark())
            } else {
                (still, mark)
            };
            let how = || How::Film { strip: strip.clone(), grade };
            let thumbs = &mut self.memory.thumbs;
            let image = thumbs.get(&of, i as u32, look, high, how).or_else(|| {
                let (look, of) = first.as_ref()?;
                thumbs.close(of, look.shown(at) as u32)
            });
            let image = image.or_else(|| thumbs.close(before.as_ref()?, (at * 2 / SECOND) as u32));
            put(b, tile, image);
        }
        true
    }

    fn comp(&mut self, b: &mut Brush, card: &Card, id: &Id, put: Put) -> bool {
        let video = self.video;
        let Some(comp) = video.comp(id) else { return false };
        let eye = self.memory.eye.get_or_insert_with(|| Arc::new(Eye::new(video.clone()))).clone();
        let films = self.films;
        let strips = self.memory.strips.get_or_insert_with(|| {
            let strips = films.iter().filter_map(|(id, f)| Some((id.clone(), f.strip.clone()?.0)));
            Arc::new(strips.collect())
        });
        let strips = strips.clone();
        let made = self.comps.get(id).map_or(0, |c| c.films);
        let of = Of::Comp(id.clone());
        let shape = video.size[0] as f32 / video.size[1].max(1) as f32;
        let last = (comp.place.end() - 1).max(0) as f64;
        let high = card.b[3] * b.scale();
        // Half a second from one to the next, or more from far away.
        let each = (video.rate.per_second() / 2.0).max(1.0);
        for tile in tiles(card.c, card.b, shape, self.scene.span.each, b.wide()) {
            let i = coarse((tile.source.clamp(0.0, last) / each) as usize, tile.covers / each);
            let at = (i as f64 * each).round() as u32;
            let seen = || eye.seen(Some(id), f64::from(at), &()).mark();
            let mark = *self.memory.marks.entry((id.clone(), at)).or_insert_with(seen) ^ made;
            let how = || How::Comp { eye: eye.clone(), films: strips.clone() };
            let image = self.memory.thumbs.get(&of, at, mark, high, how);
            put(b, tile, image);
        }
        true
    }

    // --------------------------------------------------- what lies on them

    fn inner(&self, b: &mut Brush, card: &Card) {
        let [x, y, w, h] = card.b;
        let shade = self.shades.of(card.kind);
        if card.kind.is_picture() {
            if card.c.comp().is_some() && h >= 22.0 {
                self.stack(b, card);
            }
            if h > 26.0
                && card.name[1] > 24.0
                && !matches!(card.c.what, What::Layer | What::Code(_))
                && !self.is_missing(card)
            {
                let dark =
                    |a: u32| linear_color_stop(rgba(a), if a & 0xff > 0 { 0.0 } else { 1.0 });
                let from_top = linear_gradient(180.0, dark(0x0000009e), dark(0x00000000));
                b.corners([x, y, w, 24.0f32.min(h)], [card.r, card.r, 0.0, 0.0], from_top);
            }
            if let Some(part) = self.film_of(card).and_then(|f| f.copying) {
                // How far its copy is.
                let wide = ((w - 8.0) * part).max(2.0);
                b.round([x + 4.0, y + h - 4.0, wide, 2.0], 1.0, self.shades.new);
            }
        } else if card.kind.is_sound() {
            self.wave(b, card);
        } else {
            let r = card.r.min(2.5);
            b.corners([x, y, 2.5, h], [r, 0.0, 0.0, r], part(shade.edge, 0.9));
        }
        self.fades(b, card);
    }

    fn film_of(&self, card: &Card) -> Option<&'a Film> {
        self.films.get(card.c.source()?)
    }

    /// The lower edge of a comp is a small stack: there is more inside.
    fn stack(&self, b: &mut Brush, card: &Card) {
        let [x, y, w, h] = card.b;
        let (ground, sheet) =
            if self.shades.dark { (0x232325, 0xc9c9d2) } else { (0xd2d2d6, 0x55555c) };
        let r = card.r.min(5.5);
        b.corners([x, y + h - 5.5, w, 5.5], [0.0, 0.0, r, r], rgb(ground));
        let line = |b: &mut Brush, by: f32, top: f32, high: f32, much: f32| {
            let wide = (w - by * 2.0).max(2.0);
            b.round([x + by, y + h - top, wide, high], high / 2.0, part(rgb(sheet), much));
        };
        line(b, 5.0, 4.4, 1.4, 0.62);
        line(b, 10.0, 2.0, 1.2, 0.30);
    }

    fn wave(&self, b: &mut Brush, card: &Card) {
        let [x, y, w, h] = card.b;
        let (y, h) = if card.row { (y + 12.0, h - 12.0) } else { (y, h) };
        let (from, to) = (x.max(-1.0), (x + w).min(b.wide() + 1.0));
        let (middle, tall) = (y + h * 0.54, h * 0.76);
        let much = if !card.row && card.name[1] > 30.0 { 0.5 } else { 1.0 };
        let colour = part(self.shades.of(card.kind).wave, much);
        let film = self.film_of(card);
        let Some((film, waves)) = film.and_then(|f| Some((f, f.waves.as_ref()?))) else {
            return b.fill([from, middle - 0.5, to - from, 1.0], colour);
        };
        let c = card.c;
        let per_second = self.video.rate.per_second();
        let ticks = |source: f64| source / per_second * SECOND as f64;
        let still = c.num(Prop::Volume).is_none_or(|n| !n.moves());
        let loud = |l: f64| c.value(Prop::Volume, l).clamp(0.0, 1.25) as f32;
        let usual = loud(0.0);
        let each = self.scene.span.each;
        // Neighbours of the same height are one box.
        let mut open: Option<[f32; 2]> = None;
        let put = |b: &mut Brush, open: &mut Option<[f32; 2]>, until: f32| {
            if let Some([left, high]) = open.take() {
                b.fill([left, middle - high / 2.0, until - left, high], colour);
            }
        };
        let mut q = from.floor();
        while q < to {
            let l = f64::from((q - x).max(0.0)) * each;
            let (a, z) = (ticks(c.source_at(l)), ticks(c.source_at(l + each)));
            let volume = if still { usual } else { loud(l) };
            let high = strip::tall(waves, film.up, a.min(z), (z - a).abs()) * volume * tall;
            let high = (high.max(1.0) * 2.0).round() / 2.0;
            if open.is_none_or(|o| o[1] != high) {
                put(b, &mut open, q.max(x));
                open = Some([q.max(x), high]);
            }
            q += 1.0;
        }
        put(b, &mut open, to);
    }

    /// Dark curves where a clip comes or goes.
    fn fades(&self, b: &mut Brush, card: &Card) {
        let c = card.c;
        let [x, y, w, h] = card.b;
        let long = |n: i64| (self.scene.span.wide(n as f64) as f32).min(w);
        let (a, z) = (long(c.fade_in), long(c.fade_out));
        if (a < 2.0 && z < 2.0) || h < 12.0 {
            return;
        }
        let r = card.r;
        b.shapes(self.shades.fade(card.kind.is_sound()), |s| {
            // `way`: to the right or to the left of an edge.
            for (long, edge, way) in [(a, x, 1.0), (z, x + w, -1.0)] {
                if long < 2.0 {
                    continue;
                }
                let r = r.min(long);
                s.go([edge + r * way, y]);
                s.line([edge + long * way, y]);
                s.curve([edge, y + h - r * 0.5], [edge + long * 0.45 * way, y + h * 0.35]);
                s.line([edge, y + r]);
                s.curve([edge + r * way, y], [edge, y]);
                s.close();
            }
        });
    }

    // -------------------------------------------------------------- names

    /// What there is room for of its name, and where it stands.
    pub(super) fn word(&mut self, b: &Brush, card: &Card) -> Option<Word> {
        let [_, y, _, h] = card.b;
        let [lx, room] = card.name;
        if h < 12.0 || room <= 16.0 {
            return None;
        }
        let c = card.c;
        let video = self.video;
        let name = self.memory.names.entry(c.id.clone());
        let name = name.or_insert_with(|| video.label(c).replace('\n', " ").into()).clone();
        let small = (card.row && h < 34.0) || h < 17.0;
        let pen = if small { Pen::Small } else { Pen::Name };
        let picture = card.kind.is_picture();
        let film = self.film_of(card);
        let sign = match &c.what {
            _ if film.is_some_and(|f| f.missing) => Some(Icon::AlertTriangle),
            What::Comp(_) => Some(Icon::Comp),
            What::Code(_) => Some(Icon::Code),
            What::Layer => Some(Icon::Layers),
            _ => None,
        };
        let beside = if sign.is_some() && room > 46.0 { SIGN } else { 0.0 };
        let (text, wide) = b.fit(&mut self.memory.fits, &name, pen, room - beside);
        // Too narrow for a word: its sign alone says what it is.
        let title = card.kind == Kind::Titles && c.is_text();
        let (sign, beside) = match text.is_empty() {
            true => (Some(sign.or(title.then_some(Icon::Type))?), SIGN),
            false => (sign.filter(|_| beside > 0.0), beside),
        };
        let ly = if picture && h > 26.0 {
            y + 11.0
        } else if card.row {
            y + 8.5
        } else {
            y + h / 2.0
        };
        // Nothing dark lies under these names.
        let plain = matches!(c.what, What::Layer | What::Code(_))
            || picture && film.is_some_and(|f| f.missing);
        let ink =
            if plain && !self.shades.dark { rgb(0x2b3036) } else { self.shades.of(card.kind).text };
        Some(Word { text, pen, sign, at: [lx + beside, ly], wide, ink })
    }

    fn names(&mut self, b: &mut Brush, card: &Card) {
        let Some(word) = self.word(b, card) else { return };
        let Word { text, pen, sign, at: [lx, ly], wide, ink } = word;
        if let Some(sign) = sign {
            let ink = if self.is_missing(card) { self.shades.missing } else { ink };
            b.icon(sign, [lx - SIGN, ly - 6.5], 13.0, ink);
        }
        b.words(&text, pen, [lx, ly], ink);
        let ([x, _, w, h], c) = (card.b, card.c);
        if !card.kind.is_picture() || h <= 26.0 || matches!(c.what, What::Layer) {
            return;
        }
        // What else there is to know of it, as long as there is room.
        let right = x + w;
        let mut at = lx + wide + 8.0;
        if let Some(inside) = c.comp().and_then(|k| self.comps.get(k)) {
            let text = SharedString::from(match inside.clips {
                1 => "1 clip".to_string(),
                n => format!("{n} clips"),
            });
            let wide = b.width(&text, Pen::Small);
            if at + wide < right - 10.0 {
                b.words(&text, Pen::Small, [at, ly], part(ink, 0.6));
                at += wide + 8.0;
            }
            if inside.heard && at < right - 20.0 {
                b.icon(Icon::VolumeUp, [at, ly - 6.5], 13.0, part(ink, 0.65));
                at += 19.0;
            }
        }
        let own = c.effects.iter().any(|e| e.kind.starts_with("own:") && !e.off);
        if own && at < right - 18.0 {
            b.icon(Icon::Code, [at - 1.0, ly - 6.5], 13.0, ink);
            at += 19.0;
        }
        if self.is_changed(c) && at < right - 12.0 {
            b.dot(at + 1.0, ly, 2.2, part(ink, 0.7));
            at += 9.0;
        }
        let speed = c.value(Prop::Speed, 0.0);
        let keyed = c.num(Prop::Speed).is_some_and(Num::moves);
        if ((speed - 1.0).abs() > 1e-6 || keyed || c.reverse) && at < right - 34.0 {
            let back = if c.reverse { "−" } else { "" };
            let text = if keyed { "varies".into() } else { format!("{back}{:.0}%", speed * 100.0) };
            b.words(&text.into(), Pen::Small, [at, ly], part(ink, 0.75));
        }
    }

    /// It has effects, or colours of its own.
    fn is_changed(&self, c: &Clip) -> bool {
        c.effects.iter().any(|e| !e.off)
            || c.say(Say::Look).is_some()
            || !Change::plain(c, 0.0).is_nothing()
    }

    // ------------------------------------------- what one can take hold of

    fn grips(&self, b: &mut Brush, card: &Card, lifted: bool) {
        let [x, y, w, h] = card.b;
        let c = card.c;
        let chosen = self.picked.clips.contains(&c.id);
        let hover = !lifted && self.hover == Some(&c.id);
        if hover && !chosen {
            b.round(card.b, card.r, self.shades.veil(0.06));
        }
        if !self.keys && !card.kind.is_sound() && h > 26.0 {
            self.keyframes(b, card);
        }
        let held = (hover || chosen) && w > 16.0 && !self.blade && !card.locked;
        if held && !lifted {
            let ink = if chosen { rgba(0xffffffff) } else { rgba(0xffffffa8) };
            let tall = (h * 0.5).min(16.0);
            for gx in [x + 2.5, x + w - 5.0] {
                b.round([gx, y + h / 2.0 - tall / 2.0, 2.5, tall], 1.2, ink);
            }
            if !c.is_text() && w > 44.0 {
                let far = |n: i64| (self.scene.span.wide(n as f64).max(DOT)) as f32;
                for dx in [x + far(c.fade_in), x + w - far(c.fade_out)] {
                    let dot = [dx - 3.9, y - 2.4, 7.8, 7.8];
                    b.framed(dot, 3.9, rgb(0xffffff), 0.8, rgba(0x00000088));
                }
            }
        }
        if chosen {
            b.ring(card.b, card.r, 1.5, self.shades.chosen);
        }
        if card.locked {
            let lines = pattern_slash(self.shades.veil(0.10).into(), 1.0, 7.0);
            b.round(card.b, card.r, lines);
        }
    }

    fn keyframes(&self, b: &mut Brush, card: &Card) {
        let nums = card.c.nums.iter().map(|(_, n)| n);
        let nums = nums.chain(card.c.effects.iter().flat_map(|e| e.nums.iter().map(|(_, n)| n)));
        let mut all: Vec<i64> = nums.flat_map(|n| n.list()).map(|k| k.at).collect();
        if all.is_empty() {
            return;
        }
        all.sort_unstable();
        all.dedup();
        let [x, y, w, h] = card.b;
        b.shapes(rgba(0xffffffc8), |s| {
            let mut last = f32::MIN;
            for at in all {
                let kx = x + self.scene.span.wide(at as f64) as f32;
                let kx = kx.clamp(x + 5.0, x + w - 5.0);
                if kx - last > 2.0 && kx > -6.0 {
                    s.diamond(kx, y + h - 7.0, 3.2);
                    last = kx;
                }
            }
        });
    }
}

/// The sign before a name takes so much room.
const SIGN: f32 = 17.0;

/// The name on a clip.
pub(super) struct Word {
    text: SharedString,
    pen: Pen,
    sign: Option<Icon>,
    /// From where on it stands, and the middle of the line.
    at: [f32; 2],
    wide: f32,
    pub ink: Rgba,
}

impl Word {
    /// Its letters are around here.
    pub fn holds(&self, x: f32, y: f32) -> bool {
        let [from, mid] = self.at;
        (from..from + self.wide).contains(&x) && (y - mid).abs() < 4.5
    }
}

/// A layer where it is painted.
pub(super) struct Lane {
    pub kind: Kind,
    pub locked: bool,
    pub y: f32,
    pub h: f32,
    pub off: bool,
}

/// Where the small pictures of a clip go, one by one.
type Put<'p> = &'p mut dyn FnMut(&mut Brush, Tile, Option<Arc<RenderImage>>);

/// Nobody sees or hears it.
pub fn is_off(head: &bhippi_video::doc::Head, kind: Kind, solo: bool) -> bool {
    if kind.is_sound() { head.muted || (solo && !head.solo) } else { head.hidden }
}

fn faint(b: &mut Brush, card: &Card, paint: impl FnOnce(&mut Brush)) {
    if card.much >= 0.999 { paint(b) } else { b.faint(card.much, paint) }
}

/// One of the pictures side by side on a clip.
pub(super) struct Tile {
    /// Where all of it would be, from the left, and how wide.
    pub x: f32,
    pub wide: f32,
    /// The moment of the clip in its middle, and the one of its source.
    at: f64,
    source: f64,
    /// So much of the source it stands for.
    covers: f64,
}

/// The tiles of a clip that can be seen. They are fixed to the source: when
/// a clip gets a new start they stay where they are.
fn tiles(
    c: &Clip,
    [x, _, w, h]: Box4,
    shape: f32,
    each: f64,
    room: f32,
) -> impl Iterator<Item = Tile> {
    let wide = (h * shape.clamp(0.1, 1.9)).max(24.0);
    let steady = c.num(Prop::Speed).is_none_or(|n| !n.moves());
    let speed = c.value(Prop::Speed, 0.0).max(0.01);
    // Pictures of the source for one point.
    let dense = each * speed;
    let covers = f64::from(wide) * dense;
    let (left, right) = (x.max(0.0), (x + w).min(room));
    let back = steady && c.reverse;
    // Where the first picture of the source would be.
    let start = match (steady, back) {
        (true, false) => f64::from(x) - c.from / dense,
        (true, true) => f64::from(x) + (c.from + c.travel(c.length as f64)) / dense,
        _ => f64::from(x),
    };
    let wide_64 = f64::from(wide);
    let first = if back {
        ((start - f64::from(right)) / wide_64).floor()
    } else {
        ((f64::from(left) - start) / wide_64).floor()
    };
    let last = if back {
        ((start - f64::from(left)) / wide_64).ceil()
    } else {
        ((f64::from(right) - start) / wide_64).ceil()
    };
    let (first, last) = (first as i64, if right > left { last as i64 } else { first as i64 });
    let from = f64::from(x);
    (first..last).map(move |i| {
        let place =
            if back { start - (i + 1) as f64 * wide_64 } else { start + i as f64 * wide_64 };
        let at = (place + wide_64 / 2.0 - from) * each;
        let source = if steady {
            (i as f64 + 0.5) * covers
        } else {
            c.source_at(at.clamp(0.0, c.length as f64))
        };
        Tile { x: place as f32, wide, at, source, covers }
    })
}

impl Tile {
    /// What of it lies on the clip, and how round it is there.
    fn seen(&self, card: &Card) -> Option<(Box4, [f32; 2])> {
        let [x, y, w, h] = card.b;
        let from = self.x.max(x);
        // A little over the next one, so that no line is left between them.
        let to = (self.x + self.wide + 0.6).min(x + w);
        if to <= from {
            return None;
        }
        let round = |at_edge: bool| if at_edge { card.r.min(to - from) } else { 0.0 };
        let corners = [round(from - x < 0.5), round(x + w - to < 0.5)];
        Some(([from, y, to - from, h], corners))
    }

    fn paint(&self, b: &mut Brush, card: &Card, image: Arc<RenderImage>) {
        let Some((place, corners)) = self.seen(card) else { return };
        let some = self.part(card, &image, place);
        b.picture(place, corners, image, some);
    }

    /// Which part of its picture is seen in this box, in its own pixels.
    pub fn part(&self, card: &Card, image: &RenderImage, [x, y, w, h]: Box4) -> Box4 {
        let size = image.size(0);
        let [iw, ih] = [size.width.0 as f32, size.height.0 as f32];
        let (own, tile) = (iw / ih, self.wide / card.b[3].max(1.0));
        // As much of it as fits, from the middle.
        let [sw, sh] = if own > tile { [ih * tile, ih] } else { [iw, iw / tile] };
        let [sx, sy] = [(iw - sw) / 2.0, (ih - sh) / 2.0];
        let (k, down) = (sw / self.wide, sh / card.b[3].max(1.0));
        [sx + (x - self.x) * k, sy + (y - card.b[1]) * down, w.min(self.wide) * k, h * down]
    }

    fn empty(&self, b: &mut Brush, card: &Card, colour: gpui::Hsla) {
        if let Some((mut place, _)) = self.seen(card) {
            place[2] -= 0.6;
            b.round(place, card.r.min(3.0), colour);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bhippi_video::What;

    fn clip(from: f64, length: i64) -> Clip {
        let mut c = Clip::new("a".into(), What::Source("lake".into()), 100, length);
        c.from = from;
        c
    }

    /// Everything from the left to the right edge is covered, once.
    fn covers(c: &Clip, b: Box4, each: f64) -> Vec<Tile> {
        let mut all: Vec<Tile> = tiles(c, b, 1.78, each, 1_000.0).collect();
        all.sort_by(|a, b| a.x.total_cmp(&b.x));
        assert!(all[0].x <= b[0].max(0.0) + 0.01, "{}", all[0].x);
        let last = &all[all.len() - 1];
        assert!(last.x + last.wide >= (b[0] + b[2]).min(1_000.0) - 0.01);
        assert!(all.windows(2).all(|p| (p[0].x + p[0].wide - p[1].x).abs() < 0.01));
        assert!(last.x < 1_000.0 && all[0].x + all[0].wide > 0.0);
        all
    }

    #[test]
    fn pictures_stay_when_a_clip_gets_another_start() {
        let each = 0.5;
        let a = covers(&clip(30.0, 300), [200.0, 0.0, 600.0, 50.0], each);
        // Forty pictures taken off its start: it begins 80 points later.
        let b = covers(&clip(70.0, 260), [280.0, 0.0, 520.0, 50.0], each);
        for t in &b {
            assert!(
                a.iter().any(|o| (o.x - t.x).abs() < 0.01 && (o.source - t.source).abs() < 1e-6)
            );
        }
        // And each shows what is there: the middle of what it covers.
        let c = clip(30.0, 300);
        for t in &a {
            assert!((c.source_at(t.at) - t.source).abs() < 1e-3, "{} {}", t.at, t.source);
        }
    }

    #[test]
    fn backwards_they_run_the_other_way() {
        let mut c = clip(30.0, 300);
        c.reverse = true;
        let all = covers(&c, [-50.0, 0.0, 600.0, 50.0], 0.5);
        assert!(all.windows(2).all(|p| p[0].source > p[1].source));
        for t in all.iter().filter(|t| t.at >= 0.0 && t.at < 300.0) {
            // One picture more or less: they are counted from the other side.
            assert!((c.source_at(t.at) - t.source).abs() <= 1.0 + 1e-3);
        }
    }

    #[test]
    fn far_out_of_view_nothing_is_done() {
        let c = clip(0.0, 1_000_000);
        assert!(tiles(&c, [-9e5, 0.0, 1e6, 50.0], 1.78, 1.0, 1_000.0).count() < 14);
        assert_eq!(tiles(&c, [1_200.0, 0.0, 1e6, 50.0], 1.78, 1.0, 1_000.0).count(), 0);
        assert_eq!(tiles(&c, [-900.0, 0.0, 800.0, 50.0], 1.78, 1.0, 1_000.0).count(), 0);
    }
}
