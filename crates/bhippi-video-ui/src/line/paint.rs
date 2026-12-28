//! Everything of the timeline that is not a clip: the layers' ground, the
//! ruler, transitions, rows of keyframes, and what is shown while something
//! is held.

use std::collections::HashMap;

use bhippi_video::{Id, Kind, Num, What};
use gpui::{SharedString, linear_color_stop, linear_gradient, rgb, rgba};

use super::brush::{Brush, Fits, Pen};
use super::cards::Board;
use super::rows::{KEYS, RULER};
use super::ruler;
use super::shades::part;
use super::under::{BAR, Under};

/// What belongs to the time itself.
#[derive(Default)]
pub struct Times {
    /// How long it is.
    pub end: i64,
    /// Pictures from one beat to the next.
    pub beat: Option<f64>,
    /// Only this part is played or made.
    pub range: Option<[i64; 2]>,
    /// The part of a comp that is used outside.
    pub used: Option<[i64; 2]>,
    /// Which note is open.
    pub note: Option<Id>,
}

/// What hangs on the hand.
#[derive(Default)]
pub struct Held {
    /// The layer something would fall on.
    pub onto: Option<usize>,
    /// Between two rows: a layer of this kind comes here.
    pub new: Option<(f32, Kind)>,
    /// It sticks here.
    pub snap: Option<i64>,
    /// A frame around clips, from one corner to the other.
    pub frame: Option<[[f32; 2]; 2]>,
    /// What is said: its middle, and the height it belongs to.
    pub note: Option<(SharedString, [f32; 2])>,
    /// Where the blade would cut: x, y, height.
    pub blade: Option<[f32; 3]>,
    /// Something that does not lie there yet.
    pub lies: Option<Lies>,
    /// The clip something would go onto.
    pub lit: Option<Id>,
}

/// The box of something that is brought here.
pub struct Lies {
    /// On this layer, or on a new one at this line.
    pub track: Option<usize>,
    pub line: Option<f32>,
    pub from: i64,
    pub to: i64,
    pub label: SharedString,
}

/// So far beats have to stand apart to be shown.
const BEATS: f64 = 3.0;

impl Board<'_> {
    /// The ground of all layers.
    pub fn grounds(&self, b: &mut Brush, times: &Times, held: &Held) {
        let (wide, high) = (b.wide(), b.high());
        let top = RULER + 3.0;
        let steps = self.steps(wide);
        b.layer(|b| {
            for row in self.scene.rows.seen() {
                let on = held.onto.is_some_and(|t| row.tracks().any(|r| r == t));
                let much = if on { 0.055 } else { 0.021 };
                b.round([0.0, row.y, wide + 20.0, row.h], 7.0, self.shades.veil(much));
                for (_, tint) in self.tints.iter().filter(|(kind, _)| *kind == row.kind) {
                    b.round([0.0, row.y, wide + 20.0, row.h], 7.0, *tint);
                }
            }
            let line = self.shades.veil(0.022);
            for (x, _) in &steps {
                b.fill([x.round(), top, 1.0, high], line);
            }
            for x in self.beats(times, wide) {
                b.fill([x.0 - 0.5, top, 1.0, high], part(self.shades.beat, 0.13));
            }
            let end = self.scene.span.x(times.end as f64) as f32;
            if times.end > 0 && end < wide {
                let much = if self.shades.dark { 0x33 } else { 0x0d };
                b.fill([end.max(0.0), top, wide - end.max(0.0), high], rgba(much));
            }
        });
    }

    /// Where the numbers of the ruler stand, and what they say.
    fn steps(&self, wide: f32) -> Vec<(f32, i64)> {
        let step = self.step();
        let span = self.scene.span;
        let first = (span.frame(-70.0) / step.each).floor().max(0.0) as i64;
        let x = |i: i64| span.x(i as f64 * step.each) as f32;
        (first..).map(|i| (x(i), i)).take_while(|(x, _)| *x < wide).collect()
    }

    fn step(&self) -> ruler::Step {
        ruler::step(self.video.rate, self.scene.span.wide(1.0))
    }

    /// Beats that can be seen, and whether each begins a bar.
    fn beats(&self, times: &Times, wide: f32) -> Vec<(f32, bool)> {
        let Some(beat) = times.beat.filter(|b| self.scene.span.wide(*b) > BEATS) else {
            return Vec::new();
        };
        let span = self.scene.span;
        let first = (span.frame(0.0) / beat).ceil().max(0.0) as i64;
        let last = (span.frame(wide.into()).min(times.end as f64) / beat).floor() as i64;
        (first..=last).map(|i| (span.x(i as f64 * beat) as f32, i % 4 == 0)).collect()
    }

    /// A layer over everything changes what lies under it: how far that
    /// reaches is shown for those that are chosen or under the mouse.
    pub fn reaches(&self, b: &mut Brush) {
        let scene = &self.scene;
        let low = scene.rows.all.iter().filter(|r| r.kind == Kind::Picture).map(|r| r.y + r.h);
        let Some(low) = low.reduce(f32::max) else { return };
        let some = self.picked.clips.iter().chain(self.hover).take(40);
        let clips = some.filter_map(|id| scene.place.find(id));
        b.layer(|b| {
            for (track, i) in clips {
                let t = &scene.place.tracks[track];
                let c = &t.clips[i];
                let row = scene.rows.of(track).filter(|(r, _)| !r.is_folded());
                let (What::Layer, false, Some((row, _))) = (&c.what, t.head.hidden, row) else {
                    continue;
                };
                let (from, to) = scene.across(c);
                let (x, w, y) = (from as f32, (to - from) as f32, row.y + row.h);
                if low <= y {
                    continue;
                }
                let v = |much| linear_color_stop(self.shades.veil(much), 1.0 - much / 0.07);
                b.fill([x, y, w, low - y], linear_gradient(180.0, v(0.07), v(0.0)));
                let mut at = y + 2.0;
                while at < low - 2.0 {
                    for x in [x, x + w - 1.0] {
                        b.fill([x, at, 1.0, 3.0], self.shades.veil(0.55));
                    }
                    at += 6.0;
                }
            }
        });
    }

    /// Transitions sit on the cut.
    pub fn transitions(&self, b: &mut Brush, hover: &Under) {
        let mut all = Vec::new();
        for row in self.scene.rows.seen().filter(|r| !r.is_folded() && r.h >= BAR as f32) {
            let t = &self.scene.place.tracks[row.track];
            if t.transitions.is_empty() {
                continue;
            }
            let at: HashMap<&Id, i64> = t.clips.iter().map(|c| (&c.id, c.end())).collect();
            for q in &t.transitions {
                let Some(cut) = at.get(&q.between[0]) else { continue };
                let over = self.scene.over(q, *cut);
                let (x, w) = (over.from as f32, (over.to - over.from) as f32);
                if x < b.wide() && x + w > 0.0 {
                    let much = if t.head.hidden { 0.35 } else { 1.0 };
                    let new = self.glides.get(&q.id).map_or(1.0, |g| g.pace.part(self.now));
                    all.push((&q.id, [x, row.y + 1.0, w, row.h - 2.0], much * new));
                }
            }
        }
        if all.is_empty() {
            return;
        }
        b.layer(|b| {
            for (_, [x, y, w, h], much) in &all {
                b.round([*x, *y, *w, *h], 5.0, part(rgba(0x14141699), *much));
                // Half of the one, half of the other.
                b.shapes(part(rgba(0xffffff33), *much), |s| {
                    s.go([x + 2.0, y + h - 1.0]);
                    s.line([x + w - 2.0, y + 1.0]);
                    s.line([x + w - 1.0, y + 3.0]);
                    s.line([x + w - 1.0, y + h - 3.0]);
                    s.line([x + w - 3.0, y + h - 1.0]);
                    s.close();
                });
            }
        });
        b.layer(|b| {
            for (id, box4, much) in &all {
                let on = self.picked.transition.as_ref() == Some(*id);
                let near = matches!(hover, Under::Transition { id: h, .. } if h == *id);
                let (thick, colour) = match (on, near) {
                    (true, _) => (1.6, rgba(0xffffffff)),
                    (_, true) => (1.0, rgba(0xffffffb0)),
                    _ => (1.0, rgba(0xffffff66)),
                };
                b.ring(*box4, 5.0, thick, part(colour, *much));
            }
        });
    }

    /// The rows of keyframes of one clip, under its layer.
    pub fn lanes(&self, b: &mut Brush) {
        let scene = &self.scene;
        let Some((top, lanes)) = scene.lanes_from() else { return };
        let Some(c) = scene.place.clip(&lanes.clip) else { return };
        let (from, to) = scene.across(c);
        let (x, w) = (from as f32, (to - from) as f32);
        // Where the clip is further out than the screen nothing is lost.
        let left = x.max(-20.0);
        let right = (x + w).min(b.wide() + 20.0);
        b.layer(|b| {
            for (i, lane) in lanes.all.iter().enumerate() {
                let y = top + i as f32 * KEYS;
                b.round([left, y + 1.0, right - left, KEYS - 2.0], 4.0, self.shades.veil(0.035));
                self.curve(b, &lane.num, (c.at, y + KEYS / 2.0));
            }
        });
        b.layer(|b| {
            for (i, lane) in lanes.all.iter().enumerate() {
                let middle = top + (i as f32 + 0.5) * KEYS;
                for k in lane.num.list() {
                    let kx = scene.span.x((c.at + k.at) as f64) as f32;
                    if !(-10.0..=b.wide() + 10.0).contains(&kx) {
                        continue;
                    }
                    let on = self.picked.key.as_ref();
                    let on = on.is_some_and(|(n, at)| *n == lane.name && *at == k.at);
                    let colour = if on { self.shades.chosen } else { self.shades.key };
                    b.shapes(colour, |s| s.diamond(kx, middle, if on { 6.4 } else { 5.6 }));
                }
            }
        });
    }

    /// How a value goes from one keyframe to the next.
    fn curve(&self, b: &mut Brush, num: &Num, (at, middle): (i64, f32)) {
        let list = num.list();
        let (Some(first), Some(last)) = (list.first(), list.last()) else { return };
        let (mut low, mut high) = (f64::MAX, f64::MIN);
        for k in list {
            (low, high) = (low.min(k.value), high.max(k.value));
        }
        if list.len() < 2 || last.at == first.at {
            return;
        }
        let points: Vec<[f32; 2]> = (0..=60)
            .map(|q| {
                let l = first.at as f64 + (last.at - first.at) as f64 * f64::from(q) / 60.0;
                let up = if high > low { (num.at(l) - low) / (high - low) } else { 0.5 };
                [self.scene.span.x(at as f64 + l) as f32, middle + 5.0 - up as f32 * 10.0]
            })
            .collect();
        b.line(1.4, part(self.shades.key, 0.53), &points);
    }

    /// What is shown over the clips while something is held.
    pub fn held(&self, b: &mut Brush, held: &Held) {
        let (wide, high) = (b.wide(), b.high());
        if let Some([x, y, h]) = held.blade {
            b.layer(|b| b.fill([x - 0.75, y - 2.0, 1.5, h + 4.0], self.shades.needle));
        }
        self.brought(b, held);
        if let Some((line, kind)) = held.new {
            let y = line.round();
            b.layer(|b| {
                b.fill([0.0, y - 1.0, wide, 2.0], self.shades.new);
                let text = format!("New layer: {}", kind.label().to_lowercase()).into();
                let w = b.width(&text, Pen::Note) + 14.0;
                let at = (y - 9.0).clamp(RULER + 2.0, (high - 20.0).max(RULER + 2.0));
                b.round([6.0, at, w, 18.0], 6.0, self.shades.new);
                let ink = if self.shades.dark { 0x0c1a11 } else { 0xffffff };
                b.words(&text, Pen::Note, [13.0, at + 9.0], rgb(ink));
            });
        }
        if let Some([[x0, y0], [x1, y1]]) = held.frame {
            let (x, y) = (x0.min(x1), y0.min(y1));
            let box4 = [x, y, (x1 - x0).abs(), (y1 - y0).abs()];
            b.layer(|b| {
                b.framed(box4, 2.0, self.shades.veil(0.07), 1.0, self.shades.veil(0.5));
            });
        }
    }

    /// The box of what is brought here, or the clip it goes onto.
    fn brought(&self, b: &mut Brush, held: &Held) {
        let scene = &self.scene;
        if let Some(id) = &held.lit
            && let Some((track, i)) = scene.place.find(id)
            && let Some((y, h)) = scene.rows.slot(track)
        {
            let (from, to) = scene.across(&scene.place.tracks[track].clips[i]);
            let (x, w) = (from as f32, (to - from) as f32);
            b.layer(|b| {
                let ground = rgba(0xffffff2e);
                b.framed([x, y, w, h], 6.0, ground, 2.0, self.shades.chosen);
            });
        }
        let Some(lies) = &held.lies else { return };
        const THIN: f32 = 18.0;
        let slot = lies.track.and_then(|t| scene.rows.slot(t));
        let over = lies.line.map(|l| (l - THIN / 2.0, THIN));
        let Some((y, h)) = slot.or(over) else { return };
        let (from, to) = (scene.span.x(lies.from as f64), scene.span.x(lies.to as f64));
        // Where it is further out than the screen nothing is lost.
        let x = from.max(-20.0) as f32;
        let w = (to.min(f64::from(b.wide()) + 20.0) as f32 - x).max(4.0);
        b.layer(|b| {
            b.framed([x, y, w, h], 6.0, self.shades.veil(0.13), 1.5, self.shades.chosen);
        });
        if h >= 15.0 {
            b.layer(|b| {
                let room = (w - 14.0).max(0.0);
                let (text, _) = b.fit(&mut Fits::default(), &lies.label, Pen::Name, room);
                if !text.is_empty() {
                    b.words(&text, Pen::Name, [x + 8.0, y + h / 2.0], self.shades.chosen);
                }
            });
        }
    }

    pub fn ruler(&self, b: &mut Brush, times: &Times, hover: &Under) {
        let (wide, high, shades) = (b.wide(), b.high(), &self.shades);
        let span = self.scene.span;
        let step = self.step();
        let at = |frame: f64| span.x(frame) as f32;
        let steps = self.steps(wide);
        b.layer(|b| {
            if let Some([from, to]) = times.range {
                let (x, to) = (at(from as f64), at(to as f64));
                b.round([x, 2.0, (to - x).max(2.0), RULER - 5.0], 5.0, shades.veil(0.08));
                for x in [x, to - 2.0] {
                    b.fill([x, 3.0, 2.0, RULER - 7.0], shades.number);
                }
            }
            for (x, i) in &steps {
                let x = x.round();
                b.fill([x, 4.0, 1.0, 12.0], shades.tick);
                let from = *i as f64 * step.each;
                for p in 1..step.parts {
                    let more = f64::from(p) * step.each / f64::from(step.parts);
                    b.fill([at(from + more).round(), 13.0, 1.0, 3.0], shades.tick_small);
                }
                let colour =
                    if from > times.end as f64 { shades.number_after } else { shades.number };
                let text = ruler::label(self.video.rate, step, *i).into();
                // Never half a number: the last one needs its room.
                if x + 5.5 + b.width(&text, Pen::Small) <= wide {
                    b.words(&text, Pen::Small, [x + 5.5, 9.0], colour);
                }
            }
            for (x, bar) in self.beats(times, wide) {
                let (r, much) = if bar { (2.0, 0.95) } else { (1.4, 0.45) };
                b.dot(x, RULER - 4.0, r, part(shades.beat, much));
            }
            if let Some([from, to]) = times.used {
                let x = at(from as f64);
                let w = (at(to as f64) - x).max(2.0);
                b.round([x, RULER - 2.5, w, 1.6], 0.8, shades.veil(0.30));
            }
        });
        b.layer(|b| {
            for m in &self.scene.place.markers {
                let x = at(m.at as f64);
                if !(-120.0..=wide + 10.0).contains(&x) {
                    continue;
                }
                let colour = m.colour.as_deref().and_then(colour).unwrap_or(shades.marker);
                b.shapes(colour, |s| {
                    s.go([x - 4.0, RULER - 11.0]);
                    s.line([x + 4.0, RULER - 11.0]);
                    s.line([x + 4.0, RULER - 4.0]);
                    s.line([x, RULER]);
                    s.line([x - 4.0, RULER - 4.0]);
                    s.close();
                });
                b.fill([x - 0.5, RULER, 1.0, high], part(colour, 0.16));
                let near = matches!(hover, Under::Marker(id) if *id == m.id);
                if !m.name.is_empty() && (near || span.wide(1.0) > 0.9) {
                    let text = SharedString::from(m.name.clone());
                    let w = b.width(&text, Pen::Small);
                    // On its own ground, so that it is read over a number.
                    b.round([x + 6.0, RULER - 13.0, w + 6.0, 13.0], 3.0, shades.under_name);
                    b.words(&text, Pen::Small, [x + 9.0, RULER - 6.5], shades.marker_text);
                }
            }
            for n in &self.scene.place.notes {
                let x = at(self.scene.place.when(n) as f64);
                if !(-10.0..=wide + 10.0).contains(&x) {
                    continue;
                }
                let y = RULER - 6.0;
                let open = times.note.as_ref() == Some(&n.id);
                let colour = if n.done { rgb(0x3a3a3a) } else { shades.note };
                if !n.done {
                    b.fill([x - 0.5, RULER, 1.0, high], part(colour, 0.16));
                }
                b.dot(x, y, if open { 6.4 } else { 5.4 }, colour);
                let (ink, way): (u32, &[[f32; 2]]) = if n.done {
                    (0xd9d9d9, &[[-2.4, 0.2], [-0.7, 2.0], [2.6, -1.9]])
                } else {
                    (0x141414, &[[-2.0, 2.0], [2.0, -2.0]])
                };
                let way: Vec<_> = way.iter().map(|[dx, dy]| [x + dx, y + dy]).collect();
                b.line(1.6, rgb(ink), &way);
            }
        });
    }

    /// The line something sticks to, and what is said beside the mouse.
    pub fn said(&self, b: &mut Brush, held: &Held) {
        let (wide, high) = (b.wide(), b.high());
        if let Some(at) = held.snap {
            let x = self.scene.span.x(at as f64) as f32;
            b.layer(|b| b.fill([x - 0.5, 24.0, 1.0, high], self.shades.snap));
        }
        if let Some((text, [x, y])) = &held.note {
            let w = b.width(text, Pen::Note) + 16.0;
            let x = (x - w / 2.0).clamp(4.0, (wide - w - 4.0).max(4.0));
            let y = (y - 30.0).max(RULER + 2.0);
            b.layer(|b| {
                b.round([x, y, w, 21.0], 7.0, rgba(0x0d0d0dee));
                b.words(text, Pen::Note, [x + 8.0, y + 10.5], rgb(0xffffff));
            });
        }
    }
}

/// `#e0a458`, or a plain word.
fn colour(text: &str) -> Option<gpui::Rgba> {
    let hex = text.strip_prefix('#').filter(|h| h.len() == 6)?;
    u32::from_str_radix(hex, 16).ok().map(rgb)
}
