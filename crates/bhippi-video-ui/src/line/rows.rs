//! The layers as rows: how high each is, and where. A few fill the room
//! there is; many keep a height at which they can be read, and scroll.

use std::collections::{HashMap, HashSet};

use bhippi_video::{Kind, Place};

/// The ruler above the rows.
pub const RULER: f32 = 27.0;
/// Between the ruler and the first row.
const UNDER: f32 = 3.0;
pub const GAP: f32 = 3.0;
/// One row of keyframes.
pub const KEYS: f32 = 20.0;
/// So many rows are squeezed before they scroll.
const FEW: usize = 9;

/// How high a row of this kind likes to be; how high it is at least when
/// there are few, and when there are many.
fn heights(kind: Kind) -> [f32; 3] {
    match kind {
        Kind::Subtitles => [24.0, 12.0, 18.0],
        Kind::Titles => [27.0, 12.0, 19.0],
        Kind::Overlay => [31.0, 14.0, 25.0],
        Kind::Picture => [58.0, 26.0, 42.0],
        Kind::Voice | Kind::Music => [35.0, 13.0, 24.0],
        Kind::Effects => [29.0, 12.0, 20.0],
    }
}

/// How high a layer that is not there yet is shown.
pub fn usual(kind: Kind) -> f32 {
    heights(kind)[2]
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub kind: Kind,
    /// Which layer of the timeline it is; the first of its kind when all of
    /// them are folded into this row.
    pub track: usize,
    /// All that are folded into it. Empty: only the one.
    pub folded: Vec<usize>,
    /// The first of so many of its kind, which could be folded.
    pub leads: usize,
    /// From the top of the timeline, the ruler included.
    pub y: f32,
    pub h: f32,
    /// Room below it, for keyframes.
    pub below: f32,
}

impl Row {
    pub fn is_folded(&self) -> bool {
        !self.folded.is_empty()
    }

    /// Its layers, from top to bottom.
    pub fn tracks(&self) -> impl Iterator<Item = usize> + '_ {
        let one = self.folded.is_empty().then_some(self.track);
        one.into_iter().chain(self.folded.iter().copied())
    }

    /// Where the layer with this number among the folded ones is.
    pub fn slot(&self, i: usize) -> (f32, f32) {
        if self.folded.is_empty() {
            return (self.y, self.h);
        }
        let each = (self.h - 6.0) / self.folded.len() as f32;
        let gap = if each > 3.0 { 1.0 } else { 0.0 };
        (self.y + 3.0 + i as f32 * each, (each - gap).max(1.5))
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h + self.below
    }
}

/// What the rows are made for.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Room {
    /// The height there is, with the ruler.
    pub high: f32,
    /// Kinds that are shown as one row.
    pub folds: HashSet<Kind>,
    /// This layer shows so many rows of keyframes.
    pub keys: Option<(usize, usize)>,
    /// Something is being moved, or somebody works here: empty layers stay
    /// large enough to put something on them.
    pub open: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Rows {
    pub all: Vec<Row>,
    /// So far the rows are scrolled up.
    pub top: f32,
    /// How high they are together, and the room for them.
    full: f32,
    high: f32,
}

impl Rows {
    /// Lays them out anew. They stay scrolled as far as they were.
    pub fn lay(&mut self, place: &Place, room: &Room) {
        let mut many: HashMap<Kind, usize> = HashMap::new();
        for t in &place.tracks {
            *many.entry(t.id.kind).or_default() += 1;
        }
        self.all.clear();
        let mut first: HashMap<Kind, usize> = HashMap::new();
        for (i, t) in place.tracks.iter().enumerate() {
            let (kind, n) = (t.id.kind, many[&t.id.kind]);
            let folds = n > 1 && room.folds.contains(&kind);
            if folds && let Some(row) = first.get(&kind) {
                self.all[*row].folded.push(i);
                continue;
            }
            let leads = if first.contains_key(&kind) || n == 1 { 0 } else { n };
            first.entry(kind).or_insert(self.all.len());
            let keys = room.keys.filter(|(track, _)| !folds && *track == i);
            self.all.push(Row {
                kind,
                track: i,
                folded: if folds { vec![i] } else { Vec::new() },
                leads,
                y: 0.0,
                h: 0.0,
                below: keys.map_or(0.0, |(_, n)| n as f32 * KEYS + 2.0),
            });
        }
        self.high = room.high;
        self.share(place, room);
        self.scroll_to(self.top);
    }

    /// Gives each row its height.
    fn share(&mut self, place: &Place, room: &Room) {
        let rows = &mut self.all;
        let gaps = GAP * rows.len().saturating_sub(1) as f32;
        let below: f32 = rows.iter().map(|r| r.below).sum();
        let left = room.high - RULER - UNDER - gaps - below;
        let few = rows.len() <= FEW;
        let likes: f32 = rows.iter().map(|r| heights(r.kind)[0]).sum();
        // Where it is tight, layers with nothing on them step back.
        let some = || place.tracks.iter().map(|t| t.clips.len()).sum::<usize>() > 8;
        let tight = !room.open && left / likes < 0.86 && some();
        let wish: Vec<(f32, f32)> = rows
            .iter()
            .map(|r| {
                let [likes, least_few, least] = heights(r.kind);
                if r.is_folded() {
                    return ((18.0 + r.folded.len() as f32).clamp(24.0, 46.0), 22.0);
                }
                if tight && place.tracks[r.track].clips.is_empty() {
                    return (12.0, 9.0);
                }
                let more = if tight && r.kind != Kind::Picture { 5.0 } else { 0.0 };
                (likes + more, if few { least_few } else { least })
            })
            .collect();
        let high = |k: f32, (likes, least): (f32, f32)| (likes * k).round().max(least);
        let sum = |k: f32| wish.iter().map(|w| high(k, *w)).sum::<f32>();
        let mut k = 2.2;
        if sum(k) > left {
            let (mut low, mut top) = (0.3, 2.2);
            for _ in 0..12 {
                let middle = (low + top) / 2.0;
                if sum(middle) > left { top = middle } else { low = middle }
            }
            k = low;
        }
        for (r, w) in rows.iter_mut().zip(&wish) {
            r.h = high(k, *w);
        }
        self.full = rows.iter().map(|r| r.h + r.below).sum::<f32>() + gaps;
        if self.full > room.high - RULER - UNDER {
            // A little room under the last one.
            self.full += 8.0;
        }
    }

    /// The furthest they can be scrolled up; 0 when all of them fit.
    pub fn most(&self) -> f32 {
        (self.full - (self.high - RULER - UNDER)).max(0.0)
    }

    /// True when it moved them.
    pub fn scroll_to(&mut self, top: f32) -> bool {
        let was = (self.top, self.all.first().map(|r| r.y));
        self.top = top.clamp(0.0, self.most());
        let mut y = RULER + UNDER - self.top;
        for r in &mut self.all {
            r.y = y;
            y += r.h + r.below + GAP;
        }
        was != (self.top, self.all.first().map(|r| r.y))
    }

    /// Where they have to be scrolled so that this row is seen.
    pub fn top_for(&self, row: usize) -> f32 {
        let Some(r) = self.all.get(row) else { return self.top };
        if r.y < RULER + UNDER {
            self.top + r.y - RULER - 9.0
        } else if r.y + r.h > self.high {
            self.top + r.y + r.h - self.high + 9.0
        } else {
            self.top
        }
    }

    /// The part that is seen, for the bar beside them: where it begins and
    /// how high it is, of a bar this high.
    pub fn thumb(&self, bar: f32) -> Option<(f32, f32)> {
        let most = self.most();
        if most <= 0.0 {
            return None;
        }
        let high = (bar * (self.high - RULER) / self.full).clamp(26.0, bar.max(26.0));
        Some(((bar - high) * self.top / most, high))
    }

    pub fn seen(&self) -> impl Iterator<Item = &Row> {
        self.all.iter().filter(|r| r.bottom() > RULER && r.y < self.high)
    }

    /// The row at this height, or one so close to it.
    pub fn at(&self, y: f32, close: f32) -> Option<&Row> {
        if y < RULER {
            return None;
        }
        self.all.iter().find(|r| y >= r.y - close && y < r.y + r.h + close)
    }

    /// The row a layer is in, and which one of those folded into it.
    pub fn of(&self, track: usize) -> Option<(&Row, usize)> {
        self.all.iter().find_map(|r| r.tracks().position(|t| t == track).map(|i| (r, i)))
    }

    /// Where a layer is, from the top.
    pub fn slot(&self, track: usize) -> Option<(f32, f32)> {
        self.of(track).map(|(r, i)| r.slot(i))
    }

    /// Between two rows: what is let go here gets a layer of its own. Gives
    /// the line it is at, and which layer it would become.
    pub fn between(&self, y: f32, kind: Kind, main: usize) -> Option<(f32, usize)> {
        let (first, last) = (self.all.first()?, self.all.last()?);
        let mut best: Option<(f32, f32, usize)> = None;
        for r in self.seen() {
            let close = (r.h * 0.24).min(6.0) + GAP / 2.0;
            let under = r.tracks().max().unwrap_or(r.track) + 1;
            for (line, at) in [(r.y - GAP / 2.0, r.track), (r.bottom() + GAP / 2.0, under)] {
                let far = (y - line).abs();
                if far < close && best.is_none_or(|b| far < b.0) {
                    best = Some((far, line, at));
                }
            }
        }
        let above = || (y < first.y && y > RULER - 14.0).then_some((first.y - GAP / 2.0, 0));
        let below = || {
            let end = last.tracks().max().unwrap_or(last.track) + 1;
            (y > last.bottom()).then_some((last.bottom() + GAP / 2.0, end))
        };
        let (line, at) = best.map(|b| (b.1, b.2)).or_else(above).or_else(below)?;
        // Sound stays below the main picture, everything else above it.
        let fits = if kind.is_sound() { at > main } else { at <= main };
        fits.then_some((line, at))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use bhippi_video::{Clip, Track, TrackId, What};

    use super::*;

    fn place(list: &[(Kind, u32, usize)]) -> Place {
        let mut p = Place::default();
        for (kind, no, clips) in list {
            let mut t = Track::new(TrackId { kind: *kind, no: *no });
            for i in 0..*clips {
                let id = format!("{}{no}-{i}", kind.word());
                let at = i as i64 * 30;
                t.clips.push(Arc::new(Clip::new(id.into(), What::Text("a".into()), at, 25)));
            }
            p.tracks.push(Arc::new(t));
        }
        p
    }

    fn usual() -> Place {
        place(&Kind::ALL.map(|k| (k, 1, 3)))
    }

    fn laid(p: &Place, high: f32) -> Rows {
        let mut r = Rows::default();
        r.lay(p, &Room { high, ..Room::default() });
        r
    }

    #[test]
    fn a_few_fill_the_room() {
        for high in [230.0, 290.0, 334.0, 480.0, 560.0] {
            let r = laid(&usual(), high);
            assert_eq!(r.most(), 0.0, "{high}");
            let last = r.all.last().unwrap();
            assert!(last.bottom() <= high && last.bottom() > high - 22.0, "{high}: {last:?}");
            for pair in r.all.windows(2) {
                assert_eq!(pair[0].bottom() + GAP, pair[1].y);
            }
            let tallest = r.all.iter().max_by(|a, b| a.h.total_cmp(&b.h)).unwrap();
            assert_eq!(tallest.kind, Kind::Picture);
        }
        // Much room: rows do not grow without end.
        assert!(laid(&usual(), 2_000.0).all[3].h < 130.0);
        // Hardly any: still something of each.
        assert!(laid(&usual(), 150.0).all.iter().all(|r| r.h >= 12.0));
    }

    #[test]
    fn many_scroll_and_stay_readable() {
        let list: Vec<_> = (1..=30).map(|n| (Kind::Titles, n, 2)).collect();
        let mut p = place(&list);
        p.tracks.push(Arc::new(Track::new(TrackId::PICTURE)));
        let mut r = laid(&p, 334.0);
        assert!(r.most() > 200.0);
        assert!(r.all.iter().take(30).all(|r| r.h >= 19.0));
        assert_eq!(r.all[0].leads, 30);
        assert!(r.scroll_to(1e9));
        assert!(!r.scroll_to(1e9));
        let last = r.all.last().unwrap().clone();
        assert!(last.bottom() <= 334.0 && last.bottom() > 300.0);
        assert!(r.seen().count() < 16);
        assert_eq!(r.top_for(30), r.top);
        let top = r.top_for(0);
        r.scroll_to(top);
        assert!(r.all[0].y >= RULER);
        let (at, high) = r.thumb(300.0).unwrap();
        assert!(at < 1.0 && (26.0..200.0).contains(&high));
        // One row for all of them.
        let folds = HashSet::from([Kind::Titles]);
        r.lay(&p, &Room { high: 334.0, folds, ..Room::default() });
        assert_eq!((r.all.len(), r.most()), (2, 0.0));
        assert_eq!(r.all[0].tracks().count(), 30);
        let (y, h) = r.slot(29).unwrap();
        assert!(h >= 1.5 && y > r.all[0].y && y < r.all[0].bottom());
    }

    #[test]
    fn what_is_under_a_point() {
        let p = usual();
        let r = laid(&p, 334.0);
        assert!(r.at(10.0, 0.0).is_none());
        for (i, row) in r.all.iter().enumerate() {
            assert_eq!(r.at(row.y + row.h / 2.0, 0.0).unwrap().track, i);
        }
        let main = 3;
        // Between subtitles and titles a title gets a layer of its own.
        let line = r.all[1].y - GAP / 2.0;
        assert_eq!(r.between(line, Kind::Titles, main), Some((line, 1)));
        assert_eq!(r.between(line, Kind::Music, main), None);
        let line = r.all[4].y - GAP / 2.0;
        assert_eq!(r.between(line, Kind::Voice, main), Some((line, 4)));
        assert_eq!(r.between(line, Kind::Titles, main), None);
        assert_eq!(r.between(r.all[4].y + r.all[4].h / 2.0, Kind::Voice, main), None);
        let end = r.all[6].bottom();
        assert_eq!(r.between(end + 30.0, Kind::Effects, main).map(|b| b.1), Some(7));
    }

    #[test]
    fn keyframes_get_room_below_their_layer() {
        let mut r = Rows::default();
        let room = Room { high: 400.0, keys: Some((3, 4)), ..Room::default() };
        r.lay(&usual(), &room);
        assert_eq!(r.all[3].below, 4.0 * KEYS + 2.0);
        assert_eq!(r.all[4].y, r.all[3].bottom() + GAP);
        assert_eq!(r.most(), 0.0);
    }

    #[test]
    fn empty_layers_step_back_where_it_is_tight() {
        let mut list: Vec<_> = Kind::ALL.iter().map(|k| (*k, 1, 4)).collect();
        list[1].2 = 0;
        let p = place(&list);
        let tight = laid(&p, 230.0);
        assert!(tight.all[1].h <= 12.0 && tight.all[0].h > tight.all[1].h);
        let mut r = Rows::default();
        r.lay(&p, &Room { high: 230.0, open: true, ..Room::default() });
        assert!(r.all[1].h > tight.all[1].h);
    }

    #[test]
    fn thousands_of_layers_are_laid_out_at_once() {
        let list: Vec<_> = (1..=4_000).map(|n| (Kind::Overlay, n, 5)).collect();
        let p = place(&list);
        let begun = std::time::Instant::now();
        let mut r = laid(&p, 334.0);
        for i in 0..100 {
            r.scroll_to(i as f32 * 900.0);
            assert!(r.seen().count() < 16);
        }
        let took = begun.elapsed();
        assert!(took.as_millis() < 120, "{took:?}");
    }
}
