//! Something from the library, or a file from anywhere, that hangs on the
//! mouse over the timeline. Where it would go is tried out like everything
//! else a hand does, so its box is painted where it will really lie.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use bhippi_video::{Id, Kind, Track, TrackId, Transition, Video, What};
use gpui::{App, Context, Modifiers, Pixels, Point, SharedString};

use super::hold::{beside, goes};
use super::paint::{Held, Lies};
use super::rows::{GAP, RULER};
use super::under::{Scene, Under, stick};
use super::{Line, LineEvent};
use crate::cut::Hands;
use crate::thing::{Around, Put, Spot, Thing, cut_near};

/// A transition goes to a cut that is no further away, in points.
const CUT: f64 = 60.0;
/// The mouse holds it a little behind its beginning.
const BEHIND: f64 = 10.0;

/// What hangs on the mouse.
pub(super) struct Over {
    thing: Thing,
    /// Where it is meant to go. None: it cannot go there.
    spot: Option<Spot>,
    /// What it would be like. None: its file was not looked at yet.
    trial: Option<Arc<Video>>,
    seen: Seen,
}

/// How that is shown.
#[derive(Default)]
enum Seen {
    #[default]
    Not,
    /// A box on a layer that is there, or between two of them.
    Lies { track: Option<usize>, line: Option<(f32, Kind)>, from: i64, to: i64, snap: Option<i64> },
    /// The clip it goes onto.
    On(Id),
}

impl Line {
    /// Calls this with everything a thing has to know of the video.
    pub(super) fn around<T>(&self, cx: &App, with: impl FnOnce(&Around) -> T) -> T {
        let cut = self.cut.read(cx);
        with(&Around {
            video: &self.video,
            place: self.place(),
            comp: self.comp.as_ref(),
            needle: self.needle,
            chosen: self.lead.as_ref(),
            facts: &|path| cut.facts(path),
        })
    }

    // ------------------------------------------------------------- a click

    /// Puts it where the needle is. `over`: effects lie over everything.
    pub fn put(&mut self, thing: Thing, over: bool, cx: &mut Context<Self>) {
        self.once_known(thing, cx, move |this, thing, cx| {
            let put = this.around(cx, |a| thing.click(a, over));
            match put {
                Ok(put) => this.put_down(&thing, &put, cx),
                Err(why) => this.say(why, cx),
            }
        });
    }

    /// Files have to be looked into before a command can name them. What
    /// cannot be used is said, and the rest goes on.
    fn once_known(
        &mut self,
        thing: Thing,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Thing, &mut Context<Self>) + 'static,
    ) {
        let Thing::Files(all) = &thing else { return then(self, thing, cx) };
        let all = all.clone();
        if self.know(&all, cx) {
            return then(self, thing, cx);
        }
        let known = self.cut.update(cx, |cut, cx| cut.know(all.to_vec(), cx));
        cx.spawn(async move |this, cx| {
            let bad = known.await;
            let _ = this.update(cx, |this, cx| {
                let good = |p: &&PathBuf| !bad.iter().any(|(b, _)| b == *p);
                let good: Vec<PathBuf> = all.iter().filter(good).cloned().collect();
                if let Some((path, why)) = bad.first() {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    this.say(format!("{name} cannot be used. {why}"), cx);
                }
                if !good.is_empty() {
                    then(this, Thing::Files(good.into()), cx);
                }
            });
        })
        .detach();
    }

    /// What is known of these files is right. Of others it may be old.
    fn know(&self, all: &[PathBuf], cx: &App) -> bool {
        let cut = self.cut.read(cx);
        all.iter().all(|p| cut.watches(p))
    }

    /// Does it, chooses what is new and shows where it is.
    fn put_down(&mut self, thing: &Thing, put: &Put, cx: &mut Context<Self>) {
        let Some(done) = self.run(&put.text, None, cx) else { return };
        let way = matches!(thing, Thing::Way(_));
        if way {
            let cut = put.look.unwrap_or_default();
            let at = |t: &Track, w: &Transition| {
                t.clips.iter().any(|c| c.id == w.between[0] && c.end() == cut)
            };
            let new = self.place().tracks.iter().find_map(|t| {
                let on = done.video.place(self.comp.as_deref())?.track(t.id)?;
                on.transitions.iter().find(|w| at(on, w)).map(|w| w.id.clone())
            });
            self.pick(Vec::new(), false, cx);
            self.picked.transition = new;
            cx.emit(LineEvent::Picked);
        } else {
            self.pick_new(Some(done), cx);
        }
        if let Some(at) = put.look {
            // From one clip to the next: a moment before, so that playing
            // shows it.
            let before = if way { self.video.rate.frames(0.47) } else { 0 };
            self.show_at(at - before, cx);
        }
    }

    /// The needle goes there, and there is where one can see it.
    pub fn show_at(&mut self, at: i64, cx: &mut Context<Self>) {
        let at = at.clamp(0, self.last_moment());
        cx.emit(LineEvent::Seek { at, drag: false });
        self.sight.show(at as f64, bhippi_ui::status::motion(cx));
        cx.notify();
    }

    // --------------------------------------------------------------- a pull

    /// It is held over the window, at this point. Away from the timeline
    /// nothing of it is shown.
    pub fn over(
        &mut self,
        thing: &Thing,
        at: Point<Pixels>,
        with: Modifiers,
        cx: &mut Context<Self>,
    ) {
        let [x, y] = self.local(at);
        let [w, h] = [self.at.size.width, self.at.size.height].map(f32::from);
        if x <= 0.0 || x >= w || y <= RULER || y >= h {
            return self.away(cx);
        }
        self.mouse = Some([x, y]);
        (self.with, self.hover) = (with, Under::Nothing);
        if self.over.as_ref().is_none_or(|o| o.thing != *thing) {
            let new = Over { thing: thing.clone(), spot: None, trial: None, seen: Seen::Not };
            self.over = Some(new);
            // Looked at while it is still on its way.
            if let Thing::Files(all) = thing
                && !self.know(all, cx)
            {
                let known = self.cut.update(cx, |cut, cx| cut.know(all.to_vec(), cx));
                cx.spawn(async move |this, cx| {
                    known.await;
                    let _ = this.update(cx, |this, cx| this.aim_over(cx));
                })
                .detach();
            }
            // Empty layers get room, and so what lies under the mouse moves.
            self.lay_rows();
        }
        self.aim_over(cx);
    }

    /// Where it would go with the mouse where it is.
    pub(super) fn aim_over(&mut self, cx: &mut Context<Self>) {
        let (Some(over), Some([x, y])) = (self.over.take(), self.mouse) else { return };
        let thing = over.thing;
        let blocked = self.around(cx, |a| thing.why_not(a)).is_some();
        let spot = if blocked { None } else { self.spot(&thing, x.into(), y, cx) };
        if spot == over.spot && over.trial.is_some() {
            self.over = Some(Over { thing, spot, trial: over.trial, seen: over.seen });
            return;
        }
        let tried = spot.as_ref().and_then(|spot| self.try_put(&thing, spot, cx));
        let (seen, trial) = match (&spot, tried) {
            (Some(spot), Some((put, video, new))) => {
                let seen = self.lies(spot, &video, &new);
                // What it does to the picture is shown at once. A file would
                // have to be opened for that, again and again.
                if !matches!(thing, Thing::Files(_)) {
                    cx.emit(LineEvent::Try(Some((video.clone(), put.look))));
                }
                (seen, Some(video))
            }
            (Some(spot), None) => {
                self.forget_try(over.trial.is_some(), cx);
                (self.guess(spot), None)
            }
            _ => {
                self.forget_try(over.trial.is_some(), cx);
                (Seen::Not, None)
            }
        };
        self.over = Some(Over { thing, spot, trial, seen });
        cx.notify();
    }

    fn forget_try(&self, was: bool, cx: &mut Context<Self>) {
        if was {
            cx.emit(LineEvent::Try(None));
        }
    }

    /// Which place the mouse means.
    fn spot(&self, thing: &Thing, x: f64, y: f32, cx: &App) -> Option<Spot> {
        let place = self.place();
        let span = self.sight.now;
        let row = self.rows.at(y, 2.0).filter(|r| !r.is_folded());
        if let Thing::Way(_) = thing {
            // The cut on this layer, or on the main picture.
            let own = row.map(|r| &place.tracks[r.track]).filter(|t| t.id.kind.is_picture());
            let main = place.track(TrackId::PICTURE);
            let near = own.into_iter().chain(main).filter(|t| !t.head.locked);
            let near = near.filter_map(|t| cut_near(t, span.frame(x)));
            let near = near.filter(|(_, at)| (span.x(*at as f64) - x).abs() < CUT);
            return near.map(|(before, _)| Spot::Cut(before)).next();
        }
        let main = place.tracks.iter().position(|t| t.id == TrackId::PICTURE).unwrap_or(0);
        if thing.is_effect() {
            let clip = row.and_then(|r| {
                let t = &place.tracks[r.track];
                let fits = t.id.kind.is_picture() && !t.head.locked;
                t.hit(span.frame(x).floor() as i64).filter(|c| fits && c.what != What::Layer)
            });
            if let Some(clip) = clip {
                return Some(Spot::Clip(clip.id.clone()));
            }
            // It changes what lies under it: under the main picture there is
            // nothing.
            if self.rows.slot(main).is_some_and(|(top, _)| y >= top) {
                return None;
            }
        }
        let (kind, long) = self.around(cx, |a| Some((thing.kind(a)?, thing.long(a))))?;
        let at = self.snapped(span.frame(x - BEHIND).round() as i64, long);
        if let Some((_, i)) = self.rows.between(y, kind, main) {
            let kind = if kind == Kind::Picture { Kind::Overlay } else { kind };
            return Some(Spot::New(kind, beside(place, i), at));
        }
        let layer = row.map(|r| &place.tracks[r.track]).filter(|t| {
            let only = thing.is_effect() && t.id.kind != Kind::Overlay;
            !t.head.locked && goes(kind, t.id.kind) && t.id.kind != Kind::Subtitles && !only
        });
        Some(layer.map_or(Spot::Time(at), |t| Spot::Layer(t.id, at)))
    }

    /// The moment, or one at which its start or its end sticks to something.
    fn snapped(&self, at: i64, long: i64) -> i64 {
        let at = at.max(0);
        if !self.snap || self.with.secondary() {
            return at;
        }
        let scene =
            Scene { place: self.place(), rows: &self.rows, span: self.sight.now, lanes: None };
        let points = scene.points(self.sight.wide(), self.needle, self.beat, &HashSet::new());
        let by = stick(&points, [at, at + long], 9.0 * self.sight.now.each).map_or(0, |s| s.1);
        if at + by >= 0 { at + by } else { at }
    }

    /// What it would be like, and which clips are new. Without room on the
    /// layer that is meant it goes to a free one.
    fn try_put(&self, thing: &Thing, spot: &Spot, cx: &App) -> Option<(Put, Arc<Video>, Vec<Id>)> {
        let hands = Hands { open: self.comp.clone(), ..Hands::default() };
        let one = |spot: &Spot| {
            let put = self.around(cx, |a| thing.land(a, spot)).ok()?;
            let done = self.cut.read(cx).try_out(&hands, &put.text).ok()?;
            let new = done.said.iter().flat_map(|s| s.clips.iter().cloned()).collect();
            Some((put, done.video, new))
        };
        one(spot).or_else(|| match spot {
            Spot::Layer(_, at) => one(&Spot::Time(*at)),
            _ => None,
        })
    }

    /// Where the new clip lies in what was tried out.
    fn lies(&self, spot: &Spot, video: &Video, new: &[Id]) -> Seen {
        match spot {
            Spot::Clip(id) => return Seen::On(id.clone()),
            Spot::Cut(before) => {
                let place = video.place(self.comp.as_deref());
                let found = place.into_iter().flat_map(|p| &p.tracks).find_map(|t| {
                    let way = t.transitions.iter().find(|w| w.between[0] == *before)?;
                    let cut = t.clips.iter().find(|c| c.id == *before)?.end();
                    Some((t.id, cut - way.length / 2, way.length))
                });
                let Some((id, from, long)) = found else { return Seen::Not };
                let track = self.place().tracks.iter().position(|t| t.id == id);
                return Seen::Lies { track, line: None, from, to: from + long, snap: None };
            }
            _ => {}
        }
        let (Some(place), Some(first)) = (video.place(self.comp.as_deref()), new.first()) else {
            return Seen::Not;
        };
        let Some((t, i)) = place.find(first) else { return Seen::Not };
        let (id, from) = (place.tracks[t].id, place.tracks[t].clips[i].at);
        // Several in a row are one box.
        let ends = new.iter().filter_map(|n| place.tracks[t].clips.iter().find(|c| c.id == *n));
        let to = ends.map(|c| c.end()).max().unwrap_or(from);
        let own = self.place();
        let track = own.tracks.iter().position(|q| q.id == id);
        let line = track.is_none().then(|| (self.line_of(t), id.kind));
        let points = [own.edges(None), vec![0, self.needle]].concat();
        let snap = [from, to].into_iter().find(|e| points.contains(e));
        let snap = snap.filter(|_| self.snap && !self.with.secondary());
        Seen::Lies { track, line, from, to, snap }
    }

    /// The line at which a new layer would come in as this one from the top.
    fn line_of(&self, i: usize) -> f32 {
        let last = || self.rows.all.last().map_or(RULER, |r| r.bottom() + GAP / 2.0);
        self.rows.slot(i).map_or_else(last, |(y, _)| y - GAP / 2.0)
    }

    /// Before its file was looked at nobody knows how long it is.
    fn guess(&self, spot: &Spot) -> Seen {
        let long = self.video.rate.frames(4.0);
        match spot {
            Spot::Layer(id, at) => {
                let track = self.place().tracks.iter().position(|t| t.id == *id);
                Seen::Lies { track, line: None, from: *at, to: at + long, snap: None }
            }
            _ => Seen::Not,
        }
    }

    /// The mouse has left the timeline with it, or it was let go elsewhere.
    pub fn away(&mut self, cx: &mut Context<Self>) {
        let Some(over) = self.over.take() else { return };
        self.forget_try(over.trial.is_some(), cx);
        cx.notify();
    }

    pub fn has_over(&self) -> bool {
        self.over.is_some()
    }

    /// Let go here.
    pub fn drop_over(&mut self, cx: &mut Context<Self>) {
        let Some(over) = self.over.take() else { return };
        let was = over.trial.is_some();
        if let Some(why) = self.around(cx, |a| over.thing.why_not(a)) {
            self.say(why, cx);
        } else if let Some(spot) = over.spot {
            self.once_known(over.thing, cx, move |this, thing, cx| {
                match this.try_put(&thing, &spot, cx) {
                    Some((put, ..)) => {
                        // It lies where its box was.
                        this.still = true;
                        this.put_down(&thing, &put, cx);
                        this.still = false;
                    }
                    None => {
                        let put = this.around(cx, |a| thing.land(a, &spot));
                        match put {
                            Ok(put) => this.put_down(&thing, &put, cx),
                            Err(why) => this.say(why, cx),
                        }
                    }
                }
            });
        }
        self.forget_try(was, cx);
        cx.emit(LineEvent::Touched);
        cx.notify();
    }

    /// Its box, for painting.
    pub(super) fn held_over(&self, out: &mut Held) {
        let Some(over) = &self.over else { return };
        match &over.seen {
            Seen::Not => {}
            Seen::On(id) => out.lit = Some(id.clone()),
            Seen::Lies { track, line, from, to, snap } => {
                (out.onto, out.new, out.snap) = (*track, *line, *snap);
                let label: SharedString = over.thing.name(&self.video).into();
                let way = matches!(over.thing, Thing::Way(_));
                out.lies = Some(Lies {
                    track: *track,
                    line: line.map(|l| l.0),
                    from: *from,
                    to: *to,
                    label: if way { SharedString::default() } else { label },
                });
            }
        }
    }
}
