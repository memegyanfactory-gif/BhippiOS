//! Where everything lies on a shelf. Its rows are known by their height, so
//! only those in view are ever drawn, however much there is.

use std::ops::Range;

/// Between two tiles beside each other, and between two rows of them.
pub const BESIDE: f32 = 8.;
pub const UNDER: f32 = 10.;
/// The name under a tile.
pub const NAME: f32 = 22.;
/// Over the name of a group, and under it. The first one has nothing above.
const OVER_GROUP: f32 = 14.;
const GROUP: f32 = 24.;
const HINT: f32 = 17.;
/// It has a little room above.
pub const SWITCH: f32 = 31.;
pub const SOUND: f32 = 58.;

/// What is in one row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    /// The name of a group: its place among them.
    Group(usize),
    /// A few words, for reading.
    Hint(usize),
    /// Effects go onto the clip, or lie over everything.
    Switch,
    /// One or two tiles: from this one on.
    Tiles(Range<usize>),
    /// Something with a wave.
    Sound(usize),
    /// A line of subtitles.
    Line(usize),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub top: f32,
    pub high: f32,
    pub what: What,
}

#[derive(Debug, Default)]
pub struct Rows {
    pub all: Vec<Row>,
    pub high: f32,
}

impl Rows {
    fn add(&mut self, high: f32, below: f32, what: What) {
        self.all.push(Row { top: self.high, high, what });
        self.high += high + below;
    }

    pub fn group(&mut self, i: usize) {
        if !self.all.is_empty() {
            self.high += OVER_GROUP;
        }
        self.add(GROUP, 0., What::Group(i));
    }

    /// `lines`: how many it takes.
    pub fn hint(&mut self, i: usize, lines: usize) {
        self.add(lines as f32 * HINT + 4., 0., What::Hint(i));
    }

    pub fn switch(&mut self) {
        self.add(SWITCH, 0., What::Switch);
    }

    /// Two in a row, in a shelf so wide.
    pub fn tiles(&mut self, all: Range<usize>, wide: f32) {
        let high = picture(wide)[1] + NAME;
        let end = all.end;
        for from in all.step_by(2) {
            let last = from + 2 >= end;
            let below = if last { 0. } else { UNDER };
            self.add(high, below, What::Tiles(from..(from + 2).min(end)));
        }
    }

    pub fn sounds(&mut self, all: Range<usize>) {
        for i in all {
            self.add(SOUND, 0., What::Sound(i));
        }
    }

    pub fn line(&mut self, i: usize, high: f32) {
        self.add(high, 0., What::Line(i));
    }

    /// The rows between these two heights.
    pub fn seen(&self, top: f32, bottom: f32) -> Range<usize> {
        let from = self.all.partition_point(|r| r.top + r.high <= top);
        let to = self.all.partition_point(|r| r.top < bottom);
        from..to.max(from)
    }
}

/// How large the picture of a tile is, in a shelf so wide.
pub fn picture(wide: f32) -> [f32; 2] {
    let w = ((wide - BESIDE) / 2.).max(20.).floor();
    [w, (w * 9. / 16.).round()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_lies_under_each_other() {
        let mut rows = Rows::default();
        rows.group(0);
        rows.tiles(0..5, 244.);
        rows.group(1);
        rows.sounds(0..2);
        let tops: Vec<f32> = rows.all.iter().map(|r| r.top).collect();
        // 118 wide, 66 high, and its name.
        assert_eq!(tops, [0., 24., 122., 220., 322., 346., 404.]);
        assert_eq!(rows.high, 462.);
        assert_eq!(rows.all[3].what, What::Tiles(4..5));
        let end = |r: &Row| r.top + r.high;
        assert!(rows.all.windows(2).all(|r| end(&r[0]) <= r[1].top));
    }

    #[test]
    fn only_what_is_in_view_is_seen() {
        let mut rows = Rows::default();
        rows.sounds(0..1_000);
        assert_eq!(rows.seen(0., 100.), 0..2);
        assert_eq!(rows.seen(58., 116.), 1..2);
        assert_eq!(rows.seen(57_942., 60_000.), 999..1_000);
        assert_eq!(rows.seen(60_000., 61_000.), 1_000..1_000);
        assert_eq!(Rows::default().seen(0., 100.), 0..0);
    }
}
