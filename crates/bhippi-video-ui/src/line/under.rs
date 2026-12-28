//! What lies under the mouse, and what a moving clip sticks to.

use std::collections::HashSet;

use bhippi_video::{Clip, Id, Kind, Note, Place, Track, TrackId, Transition};

use super::lanes::Lanes;
use super::rows::{KEYS, RULER, Rows};
use super::span::Span;

/// A transition is never painted narrower.
pub const THIN: f64 = 13.0;
/// Clips and rows smaller than this are plain bars.
pub const BAR: f64 = 9.0;
/// The dots for fades do not go further out than this.
pub const DOT: f64 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Body,
    Start,
    End,
    FadeIn,
    FadeOut,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum Under {
    /// Below the rows.
    #[default]
    Nothing,
    Ruler,
    Note(Id),
    Marker(Id),
    /// Layers folded into one row.
    Fold(Kind),
    /// An empty place on a layer.
    Row(usize),
    Clip {
        track: usize,
        id: Id,
        part: Part,
    },
    /// On a layer that is locked.
    Locked(Id),
    /// Its ends can be pulled.
    Transition {
        track: usize,
        id: Id,
        end: bool,
    },
    /// A keyframe: which row of them, and when, from the start of the clip.
    Key {
        lane: usize,
        at: i64,
    },
    Lane(usize),
}

impl Under {
    pub fn clip(&self) -> Option<&Id> {
        match self {
            Under::Clip { id, .. } | Under::Locked(id) => Some(id),
            _ => None,
        }
    }

    pub fn track(&self) -> Option<usize> {
        match self {
            Under::Row(t) | Under::Clip { track: t, .. } | Under::Transition { track: t, .. } => {
                Some(*t)
            }
            _ => None,
        }
    }
}

/// The timeline as it is shown now.
#[derive(Clone, Copy)]
pub struct Scene<'a> {
    pub place: &'a Place,
    pub rows: &'a Rows,
    pub span: Span,
    pub lanes: Option<&'a Lanes>,
}

/// Where a transition is painted: from, to, and the cut in its middle.
pub struct Over {
    pub from: f64,
    pub to: f64,
    pub cut: f64,
}

impl<'a> Scene<'a> {
    /// Where the clip is seen, from left to right.
    pub fn across(&self, c: &Clip) -> (f64, f64) {
        (self.span.x(c.at as f64), self.span.x(c.end() as f64))
    }

    /// Where a layer is, as long as it is there.
    pub fn slot(&self, layer: TrackId) -> Option<(f32, f32)> {
        self.rows.slot(self.place.tracks.iter().position(|t| t.id == layer)?)
    }

    pub fn over(&self, t: &Transition, cut: i64) -> Over {
        let half = self.span.wide(t.length as f64).max(THIN) / 2.0;
        let cut = self.span.x(cut as f64);
        Over { from: cut - half, to: cut + half, cut }
    }

    /// What is at this point. `open` says whose dots for fades are shown.
    pub fn under(&self, x: f64, y: f32, open: impl Fn(&Id) -> bool) -> Under {
        if y < RULER {
            return self.in_ruler(x, y);
        }
        if let Some(on) = self.in_lanes(x, y) {
            return on;
        }
        let Some(row) = self.rows.at(y, 0.0) else { return Under::Nothing };
        if row.is_folded() {
            return Under::Fold(row.kind);
        }
        let track = row.track;
        let t = &self.place.tracks[track];
        // On the cut itself the ends of the clips are pulled.
        if row.h >= BAR as f32
            && let Some((t, over)) = self.transition(t, x)
            && (x - over.cut).abs() > 4.0
            && !place_is_locked(self.place, track)
        {
            let end = x < over.from + 5.0 || x > over.to - 5.0;
            return Under::Transition { track, id: t.id.clone(), end };
        }
        let Some(c) = self.clip(t, x) else { return Under::Row(track) };
        let id = c.id.clone();
        if t.head.locked {
            return Under::Locked(id);
        }
        let (from, to) = self.across(c);
        let wide = to - from;
        let words = c.is_text();
        let part = if !words && wide > 44.0 && y < row.y + 8.0 && open(&id) {
            let [a, b] = self.dots(c);
            if (x - a).abs() < 7.0 {
                Some(Part::FadeIn)
            } else {
                ((x - b).abs() < 7.0).then_some(Part::FadeOut)
            }
        } else {
            None
        };
        let edge = (wide * 0.22).min(8.0);
        let part = part.unwrap_or(if x < from + edge {
            Part::Start
        } else if x > to - edge {
            Part::End
        } else {
            Part::Body
        });
        Under::Clip { track, id, part }
    }

    /// Where the dots are that a clip is faded with.
    pub fn dots(&self, c: &Clip) -> [f64; 2] {
        let (from, to) = self.across(c);
        [
            from + self.span.wide(c.fade_in as f64).max(DOT),
            to - self.span.wide(c.fade_out as f64).max(DOT),
        ]
    }

    /// The clip at `x`, or the closest one that nearly is.
    fn clip(&self, t: &'a Track, x: f64) -> Option<&'a Clip> {
        let next = t.after(self.span.frame(x).floor() as i64);
        let near = [next.checked_sub(1), Some(next)].into_iter().flatten();
        let far = |c: &Clip| {
            let (from, to) = self.across(c);
            (from - x).max(x - to).max(0.0)
        };
        near.filter_map(|i| t.clips.get(i))
            .map(|c| (far(c), &**c))
            .filter(|(far, _)| *far <= 3.0)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, c)| c)
    }

    /// The transition at this point, also where the cut is.
    pub fn way(&self, x: f64, y: f32) -> Option<Under> {
        let row = self.rows.at(y, 0.0).filter(|r| !r.is_folded() && y >= RULER)?;
        let track = row.track;
        let (t, _) = self.transition(&self.place.tracks[track], x)?;
        let open = !place_is_locked(self.place, track);
        open.then(|| Under::Transition { track, id: t.id.clone(), end: false })
    }

    fn transition(&self, t: &'a Track, x: f64) -> Option<(&'a Transition, Over)> {
        if t.transitions.is_empty() {
            return None;
        }
        let at = t.after(self.span.frame(x).floor() as i64);
        (at.saturating_sub(2)..=at).find_map(|i| {
            let c = t.clips.get(i)?;
            let on = t.transitions.iter().find(|q| q.between[0] == c.id)?;
            let over = self.over(on, c.end());
            (x >= over.from && x <= over.to).then_some((on, over))
        })
    }

    fn in_ruler(&self, x: f64, y: f32) -> Under {
        let far = |at: i64| (self.span.x(at as f64) - x).abs();
        // Of two in one place it is the one that is not done.
        let notes = self.place.notes.iter().map(|n| (far(self.place.when(n)), n));
        let note = notes.filter(|(far, _)| *far < 8.0);
        let first = |(far, n): &(f64, &std::sync::Arc<Note>)| far + if n.done { 2.0 } else { 0.0 };
        if let Some((_, n)) = note.min_by(|a, b| first(a).total_cmp(&first(b))) {
            return Under::Note(n.id.clone());
        }
        let marks = self.place.markers.iter().filter(|_| y > RULER - 14.0);
        let mark = marks.map(|m| (far(m.at), m)).filter(|(far, _)| *far < 6.0);
        match mark.min_by(|a, b| a.0.total_cmp(&b.0)) {
            Some((_, m)) => Under::Marker(m.id.clone()),
            None => Under::Ruler,
        }
    }

    /// Where the rows of keyframes begin.
    pub fn lanes_from(&self) -> Option<(f32, &'a Lanes)> {
        let lanes = self.lanes?;
        let row = self.rows.all.iter().find(|r| r.track == lanes.track && r.below > 0.0)?;
        Some((row.y + row.h + 1.0, lanes))
    }

    fn in_lanes(&self, x: f64, y: f32) -> Option<Under> {
        let (top, lanes) = self.lanes_from()?;
        let i = ((y - top) / KEYS).floor();
        let lane = i as usize;
        let list = lanes.all.get(lane).filter(|_| i >= 0.0)?.num.list();
        let at = self.place.clip(&lanes.clip)?.at;
        let far = |k: &bhippi_video::Key| (self.span.x((at + k.at) as f64) - x).abs();
        let near = list.iter().min_by(|a, b| far(a).total_cmp(&far(b))).filter(|k| far(k) < 7.0);
        Some(near.map_or(Under::Lane(lane), |k| Under::Key { lane, at: k.at }))
    }

    /// What something that moves sticks to: the start, the needle, markers,
    /// beats, and the ends of the clips that can be seen. In order.
    pub fn points(
        &self,
        wide: f64,
        needle: i64,
        beat: Option<f64>,
        without: &HashSet<Id>,
    ) -> Vec<i64> {
        let from = self.span.frame(-60.0) as i64;
        let to = self.span.frame(wide + 60.0) as i64;
        let mut all = vec![0, needle];
        for row in self.rows.seen().filter(|r| !r.is_folded()) {
            let clips = self.place.tracks[row.track].between(from, to);
            let still = clips.iter().filter(|c| !without.contains(&c.id));
            all.extend(still.flat_map(|c| [c.at, c.end()]));
        }
        all.extend(self.place.markers.iter().map(|m| m.at));
        if let Some(beat) = beat.filter(|b| *b >= 1.0) {
            let first = (from.max(0) as f64 / beat).floor() as i64;
            let on = (first..).map(|n| (n as f64 * beat).round() as i64);
            all.extend(on.take_while(|f| *f <= to));
        }
        all.sort_unstable();
        all.dedup();
        all
    }

    /// The clips a frame drawn over the timeline touches.
    pub fn within(&self, x: [f64; 2], y: [f32; 2]) -> impl Iterator<Item = &'a Id> {
        let (from, to) = (self.span.frame(x[0]), self.span.frame(x[1]));
        let rows = self.rows.all.iter().filter(move |r| r.y < y[1] && r.y + r.h > y[0]);
        let tracks = rows.flat_map(|r| r.tracks()).map(|t| &self.place.tracks[t]);
        let open = tracks.filter(|t| !t.head.locked);
        open.flat_map(move |t| t.between(from.floor() as i64, to.ceil() as i64)).map(|c| &c.id)
    }
}

fn place_is_locked(place: &Place, track: usize) -> bool {
    place.tracks[track].head.locked
}

/// The point closest to one of these moments, and how far it is from there.
pub fn stick(
    points: &[i64],
    edges: impl IntoIterator<Item = i64>,
    close: f64,
) -> Option<(i64, i64)> {
    let mut best: Option<(i64, i64)> = None;
    for e in edges {
        let i = points.partition_point(|p| *p < e);
        for p in [i.checked_sub(1).and_then(|i| points.get(i)), points.get(i)].into_iter().flatten()
        {
            let by = p - e;
            if (by.abs() as f64) < close && best.is_none_or(|b| by.abs() < b.1.abs()) {
                best = Some((*p, by));
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use bhippi_video::{NoWorld, Rate, Video, run};

    use super::super::rows::Room;
    use super::*;

    fn film(text: &str) -> Arc<Video> {
        let empty = Arc::new(Video::new("Try", [1920, 1080], Rate::USUAL));
        run(&empty, &NoWorld, text).unwrap().video
    }

    fn rows(p: &Place) -> Rows {
        let mut r = Rows::default();
        r.lay(p, &Room { high: 360.0, ..Room::default() });
        r
    }

    fn all() -> Arc<Video> {
        film(
            "title_add Hello at=0 length=60f id=hello\n\
             title_add World at=60f length=60f id=world\n\
             title_add Alone at=300f length=6f id=alone\n\
             marker_add at=100f name=Drop",
        )
    }

    #[test]
    fn everything_is_found_where_it_is_seen() {
        let v = all();
        let rows = rows(&v.main);
        let (t, _) = v.main.find("hello").unwrap();
        let row = rows.of(t).unwrap().0.clone();
        let span = Span { left: 0.0, each: 0.5 };
        let s = Scene { place: &v.main, rows: &rows, span, lanes: None };
        let y = row.y + row.h / 2.0;
        let part = |frame: f64| match s.under(span.x(frame), y, |_| false) {
            Under::Clip { id, part, .. } => Some((id.to_string(), part)),
            _ => None,
        };
        let is = |id: &str, part| Some((id.to_string(), part));
        assert_eq!(part(1.0), is("hello", Part::Start));
        assert_eq!(part(30.0), is("hello", Part::Body));
        assert_eq!(part(58.0), is("hello", Part::End));
        assert_eq!(part(61.0), is("world", Part::Start));
        assert_eq!(part(200.0), None);
        // A little beside a small one still means it.
        assert_eq!(part(299.0), is("alone", Part::Start));
        assert_eq!(part(303.0), is("alone", Part::Body));
        assert_eq!(s.under(span.x(200.0), y, |_| false), Under::Row(t));
        let id = v.main.markers[0].id.clone();
        assert_eq!(s.under(span.x(101.0), 20.0, |_| false), Under::Marker(id));
        assert_eq!(s.under(span.x(101.0), 5.0, |_| false), Under::Ruler);
        assert_eq!(s.under(100.0, 5_000.0, |_| false), Under::Nothing);
    }

    #[test]
    fn it_sticks_to_the_closest() {
        let v = all();
        let rows = rows(&v.main);
        let span = Span { left: 0.0, each: 0.5 };
        let s = Scene { place: &v.main, rows: &rows, span, lanes: None };
        let points = s.points(900.0, 77, None, &HashSet::from(["alone".into()]));
        assert_eq!(points, [0, 60, 77, 100, 120]);
        assert_eq!(stick(&points, [63, 118], 5.0), Some((120, 2)));
        assert_eq!(stick(&points, [90], 5.0), None);
        let beats = s.points(100.0, 0, Some(15.0), &HashSet::new());
        assert!(beats.contains(&45));
    }

    #[test]
    fn a_frame_takes_what_it_touches() {
        let v = all();
        let rows = rows(&v.main);
        let span = Span { left: 0.0, each: 0.5 };
        let s = Scene { place: &v.main, rows: &rows, span, lanes: None };
        let x = [span.x(50.0), span.x(301.0)];
        let mut ids: Vec<_> = s.within(x, [0.0, 900.0]).map(|i| i.to_string()).collect();
        ids.sort();
        assert_eq!(ids, ["alone", "hello", "world"]);
        assert_eq!(s.within(x, [0.0, 5.0]).count(), 0);
    }

    #[test]
    fn keyframes_and_their_rows() {
        let v = film(
            "title_add Hello at=30f length=60f id=hello\n\
             key_set hello at=30f x=0.2\n\
             key_set hello at=60f x=0.8 turn=20",
        );
        let lanes = Lanes::of(&v.main, "hello").unwrap();
        let names: Vec<_> = lanes.all.iter().map(|l| &*l.name).collect();
        assert_eq!(names, ["x", "y", "opacity", "turn"]);
        let mut rows = Rows::default();
        let keys = Some((lanes.track, lanes.all.len()));
        rows.lay(&v.main, &Room { high: 420.0, keys, ..Room::default() });
        let span = Span { left: 0.0, each: 0.5 };
        let s = Scene { place: &v.main, rows: &rows, span, lanes: Some(&lanes) };
        let top = s.lanes_from().unwrap().0;
        let at =
            |frame: f64, lane: f32| s.under(span.x(frame), top + (lane + 0.5) * KEYS, |_| true);
        assert_eq!(at(60.0, 0.0), Under::Key { lane: 0, at: 30 });
        assert_eq!(at(45.0, 0.0), Under::Lane(0));
        assert_eq!(at(60.0, 3.0), Under::Key { lane: 3, at: 30 });
    }
}
