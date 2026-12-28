//! Where things are on the timeline right now, also while they are on their
//! way, for whoever paints over it; and when a change is shown. A pointer
//! that does something takes a moment to get there: the file has the change
//! at once, the timeline shows it when the pointer is where it happens
//! (`docs/video-plan.md` §13.4).

use std::collections::HashMap;
use std::time::Instant;

use bhippi_ui::status::motion;
use bhippi_video::{Id, Kind, TrackId};
use gpui::{Bounds, Context, Pixels};

use super::brush::Box4;
use super::cards::Pace;
use super::rows::{RULER, usual};
use super::{HEADS, Line};

/// When each clip of the next change is shown.
#[derive(Debug, Clone, Default)]
pub struct Paces {
    /// The number of this change, to know later what belongs to it.
    pub act: u32,
    pub own: HashMap<Id, Pace>,
    /// Those that only move along.
    pub others: Option<Pace>,
}

impl Paces {
    pub fn of(&self, id: &Id) -> Option<Pace> {
        self.own.get(id).copied().or(self.others)
    }
}

/// Everything is in points of the painted part: it begins right of the names
/// of the layers, with the ruler on top.
impl Line {
    /// The change that comes now is shown like this.
    pub(crate) fn set_paces(&mut self, paces: Paces) {
        self.paces = paces;
    }

    /// What is still to come of this change is shown now: whoever did it
    /// does something else already.
    pub(crate) fn hurry(&mut self, act: u32, cx: &mut Context<Self>) {
        let now = Instant::now();
        let soon = |since: &mut Instant| *since = (*since).min(now);
        let glides = self.glides.values_mut().filter(|g| g.act == act);
        glides.for_each(|g| soon(&mut g.pace.since));
        let ghosts = self.ghosts.iter_mut().filter(|g| g.act == act);
        ghosts.for_each(|g| soon(&mut g.pace.since));
        self.falls.iter_mut().filter(|f| f.act == act).for_each(|f| soon(&mut f.since));
        cx.notify();
    }

    /// The painted part in the window.
    pub(crate) fn field(&self) -> Bounds<Pixels> {
        self.at
    }

    /// Where this moment is.
    pub(crate) fn x_of(&self, at: f64) -> f32 {
        self.sight.now.x(at) as f32
    }

    /// Where a clip is painted right now.
    pub(crate) fn clip_now(&self, id: &str, now: Instant) -> Option<Box4> {
        let place = self.place();
        let (t, i) = place.find(id)?;
        let c = &place.tracks[t].clips[i];
        let (y, h) = self.rows.slot(t)?;
        let (from, to) = (self.x_of(c.at as f64), self.x_of(c.end() as f64));
        let to = [from, y, to - from, h];
        let Some(glide) = self.glides.get(id) else { return Some(to) };
        Some(glide.at(to, now, self.sight.now, |layer| self.slot_of(layer)).0)
    }

    fn slot_of(&self, layer: TrackId) -> Option<(f32, f32)> {
        self.rows.slot(self.place().tracks.iter().position(|t| t.id == layer)?)
    }

    /// Where a layer is, from the top, and how high: one that is not there
    /// yet is where it would come.
    pub(crate) fn layer_now(&self, layer: TrackId) -> [f32; 2] {
        if let Some((y, h)) = self.slot_of(layer) {
            return [y, h];
        }
        let order = |k: Kind| Kind::ALL.iter().position(|o| *o == k);
        let tracks = &self.place().tracks;
        let next = tracks.iter().position(|t| order(t.id.kind) >= order(layer.kind));
        let high = usual(layer.kind);
        match next.and_then(|i| self.rows.slot(i)) {
            Some((y, _)) => [y, high],
            None => [self.rows.all.last().map_or(RULER, |r| r.bottom()), high],
        }
    }

    /// This moment comes into view, and this layer.
    pub(crate) fn bring(&mut self, at: i64, layer: Option<TrackId>, cx: &mut Context<Self>) {
        self.sight.show(at as f64, motion(cx));
        let track = layer.and_then(|l| self.place().tracks.iter().position(|t| t.id == l));
        if let Some(i) = track {
            self.show_row(i, cx);
        }
        cx.notify();
    }

    /// How far left of the painted part the names of the layers begin.
    pub(crate) const NAMES: f32 = HEADS;
}
