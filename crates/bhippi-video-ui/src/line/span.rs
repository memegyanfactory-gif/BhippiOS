//! Which part of the time is on the screen, and how large it is. What
//! changes it glides there, except under the hand. Lengths are in points,
//! times in pictures of the video.

/// Room to the left of the first picture.
pub const BEFORE: f64 = 12.0;
/// One picture is never wider than this.
pub const WIDEST: f64 = 28.0;
/// How quickly it glides: most of the way is done after a tenth of a second.
const PACE: f64 = 19.0;
/// A video that is shorter does not fill the width.
const SHORTEST: f64 = 60.0;
/// So many seconds are seen while there is nothing yet.
pub const EMPTY: f64 = 20.0;

/// The picture at the left edge, and how many pictures one point stands for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span {
    pub left: f64,
    pub each: f64,
}

impl Span {
    pub fn x(&self, frame: f64) -> f64 {
        BEFORE + (frame - self.left) / self.each
    }

    pub fn frame(&self, x: f64) -> f64 {
        self.left + (x - BEFORE) * self.each
    }

    /// How wide so many pictures are.
    pub fn wide(&self, frames: f64) -> f64 {
        frames / self.each
    }

    /// The same moment at `x`, but so many times larger.
    fn larger(&self, times: f64, x: f64) -> Self {
        let each = self.each / times;
        Self { left: self.frame(x) - (x - BEFORE) * each, each }
    }

    fn toward(&self, to: &Self, part: f64) -> Self {
        let mix = |a: f64, b: f64| a + (b - a) * part;
        Self { left: mix(self.left, to.left), each: mix(self.each, to.each) }
    }

    /// Nobody would see a difference.
    fn is_at(&self, to: &Self) -> bool {
        (self.each / to.each - 1.0).abs() < 0.0012 && (self.left - to.left).abs() / to.each < 0.4
    }
}

/// What is seen now, and where it is going.
#[derive(Debug, Clone)]
pub struct Sight {
    pub now: Span,
    goal: Option<Span>,
    /// The width there is, and how long the video is.
    wide: f64,
    end: f64,
    /// All of it is to be seen, also when the width or the video change.
    all: bool,
}

impl Default for Sight {
    fn default() -> Self {
        Self { now: Span { left: 0.0, each: 1.0 }, goal: None, wide: 0.0, end: 0.0, all: true }
    }
}

impl Sight {
    /// So much room there is now, and so long is the video. True when what is
    /// seen changed by that, or begins to.
    pub fn room(&mut self, wide: f64, end: f64) -> bool {
        let first = self.wide == 0.0;
        if (self.wide, self.end) == (wide, end) || wide <= 0.0 {
            return false;
        }
        let same_width = self.wide == wide;
        (self.wide, self.end) = (wide, end);
        let before = (self.now, self.goal);
        if self.all {
            self.whole(!first && same_width);
        } else {
            self.now = self.within(self.now);
            self.goal = self.goal.map(|g| self.within(g));
        }
        before != (self.now, self.goal)
    }

    pub fn wide(&self) -> f64 {
        self.wide
    }

    /// Where it is going, or where it is.
    pub fn goal(&self) -> Span {
        self.goal.unwrap_or(self.now)
    }

    /// So many pictures can be seen at once.
    pub fn holds(&self) -> f64 {
        (self.wide - BEFORE * 2.0).max(1.0) * self.now.each
    }

    /// All of the video is meant to be in view.
    pub fn is_whole(&self) -> bool {
        self.all
    }

    /// The most that one point can stand for.
    fn smallest(&self) -> f64 {
        (self.end.max(90.0) / (self.wide * 0.35).max(1.0)).max(1.0 / WIDEST)
    }

    fn within(&self, s: Span) -> Span {
        let each = s.each.clamp(1.0 / WIDEST, self.smallest());
        // At the end a third of the width may stay empty, to put things there.
        let last = self.end - (self.wide - BEFORE) * each * 0.7;
        Span { left: s.left.clamp(0.0, last.max(0.0)), each }
    }

    fn go(&mut self, to: Span, soft: bool) {
        let to = self.within(to);
        self.goal = None;
        if !soft || self.now.is_at(&to) {
            self.now = to;
        } else {
            self.goal = Some(to);
        }
    }

    /// Shows this part, from one moment to another.
    pub fn part(&mut self, from: f64, to: f64, soft: bool) {
        self.all = false;
        let each = (to - from).max(1.0) / (self.wide - BEFORE * 2.0).max(1.0);
        self.go(Span { left: from, each }, soft);
    }

    /// So much one point stands for when all of it is seen.
    fn fitting(&self) -> f64 {
        self.end.max(SHORTEST) / (self.wide - BEFORE * 2.0 - 6.0).max(50.0)
    }

    /// Shows all of the video.
    pub fn whole(&mut self, soft: bool) {
        self.all = true;
        self.go(Span { left: 0.0, each: self.fitting() }, soft);
    }

    /// Larger or smaller; what is at `x` stays there.
    pub fn zoom(&mut self, times: f64, x: f64, soft: bool) {
        let from = if soft { self.goal() } else { self.now };
        let bounds = (1.0 / WIDEST, self.smallest());
        // Not further than it goes, or the moment under the mouse would slip.
        let each = (from.each / times).clamp(bounds.0, bounds.1);
        let still = Span { left: self.now.frame(x) - (x - BEFORE) * from.each, each: from.each };
        self.all = false;
        self.go(still.larger(from.each / each, x), soft);
    }

    /// How large it is, from 0 (all of it, or further away) to 1 (single
    /// pictures).
    pub fn size(&self) -> f64 {
        let (large, small) = (1.0 / WIDEST, self.fitting());
        ((small / self.goal().each).ln() / (small / large).ln().max(1e-9)).clamp(0.0, 1.0)
    }

    pub fn set_size(&mut self, size: f64, x: f64) {
        if size <= 0.0 {
            return self.whole(false);
        }
        let (large, small) = (1.0 / WIDEST, self.fitting());
        let each = small * (large / small).powf(size.clamp(0.0, 1.0));
        self.zoom(self.now.each / each, x, false);
    }

    /// Later by so many points.
    pub fn pan(&mut self, by: f64, soft: bool) {
        if by == 0.0 {
            return;
        }
        self.all = false;
        if soft {
            let goal = self.goal();
            self.go(Span { left: goal.left + by * goal.each, ..goal }, true);
        } else {
            let by = by * self.now.each;
            self.now = self.within(Span { left: self.now.left + by, ..self.now });
            self.goal = self.goal.map(|g| self.within(Span { left: g.left + by, ..g }));
        }
    }

    /// This moment comes into view, if it is not.
    pub fn show(&mut self, frame: f64, soft: bool) {
        if self.wide == 0.0 {
            // Nobody has seen it yet: all of it will be.
            return;
        }
        let goal = self.goal();
        let x = goal.x(frame);
        if x < 8.0 || x > self.wide - 24.0 {
            let whole = self.all;
            self.go(Span { left: frame - self.wide * 0.3 * goal.each, ..goal }, soft);
            self.all = whole && self.goal() == goal;
        }
    }

    /// While it plays: once the needle comes to the right edge, the next part
    /// is shown.
    pub fn follow(&mut self, frame: f64) {
        let x = self.now.x(frame);
        if x > self.wide * 0.9 && self.end / self.now.each > self.wide {
            if self.goal.is_none() {
                let left = frame - self.wide * 0.1 * self.now.each;
                self.go(Span { left, ..self.now }, true);
            }
        } else if x < 0.0 {
            self.show(frame, true);
        }
    }

    /// One picture of the screen further, `after` seconds. False: it stands.
    pub fn glide(&mut self, after: f64) -> bool {
        let Some(goal) = self.goal else { return false };
        self.now = self.now.toward(&goal, 1.0 - (-after * PACE).exp());
        if self.now.is_at(&goal) {
            (self.now, self.goal) = (goal, None);
        }
        true
    }

    pub fn glides(&self) -> bool {
        self.goal.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sight(wide: f64, end: f64) -> Sight {
        let mut s = Sight::default();
        s.room(wide, end);
        s
    }

    fn rest(s: &mut Sight) -> usize {
        (0..600).take_while(|_| s.glide(1.0 / 144.0)).count()
    }

    #[test]
    fn all_of_it_is_seen_at_first_and_stays_seen() {
        let mut s = sight(900.0, 1080.0);
        assert_eq!(s.now.left, 0.0);
        let x = s.now.x(1080.0);
        assert!((860.0..=890.0).contains(&x), "{x}");
        // A wider panel: at once, no gliding.
        assert!(s.room(1200.0, 1080.0));
        assert!(!s.glides() && s.now.x(1080.0) > 1160.0);
        // A longer video glides.
        assert!(s.room(1200.0, 2000.0));
        assert!(s.glides());
        rest(&mut s);
        assert!((1160.0..=1190.0).contains(&s.now.x(2000.0)));
        // Once somebody has looked closer, it stays as it is.
        s.zoom(4.0, 600.0, false);
        let was = s.now;
        assert!(!s.room(1100.0, 2100.0));
        assert_eq!(s.now, was);
    }

    #[test]
    fn what_is_under_the_mouse_stays_there() {
        for soft in [false, true] {
            for x in [12.0, 300.0, 880.0] {
                let mut s = sight(900.0, 5000.0);
                s.zoom(3.0, 450.0, false);
                let moment = s.now.frame(x);
                for times in [1.4, 1.4, 1.4, 0.8, 2.0] {
                    s.zoom(times, x, soft);
                    for _ in 0..3 {
                        s.glide(1.0 / 60.0);
                        assert!((s.now.frame(x) - moment).abs() < 1e-6, "{soft} {x}");
                    }
                }
                rest(&mut s);
                assert!((s.now.frame(x) - moment).abs() < 0.5 * s.now.each);
            }
        }
    }

    #[test]
    fn it_ends_where_there_is_something_to_see() {
        let mut s = sight(900.0, 5000.0);
        s.zoom(1000.0, 450.0, false);
        assert!((s.now.each - 1.0 / WIDEST).abs() < 1e-12);
        s.pan(-1e9, false);
        assert_eq!(s.now.left, 0.0);
        s.pan(1e9, false);
        let x = s.now.x(5000.0);
        assert!(x > 300.0 && x < 900.0, "the end is in view: {x}");
        s.zoom(1e-9, 450.0, false);
        assert!(s.now.wide(5000.0) > 300.0, "it stays large enough to be seen");
        assert_eq!(s.now.left, 0.0);
    }

    #[test]
    fn a_glide_is_quick_and_comes_to_rest() {
        let mut s = sight(900.0, 5000.0);
        s.zoom(6.0, 450.0, true);
        let steps = rest(&mut s);
        assert!((20..90).contains(&steps), "{steps} pictures at 144 a second");
        assert!(!s.glides());
        assert_eq!(s.now, s.goal());
    }

    #[test]
    fn the_needle_is_followed() {
        let mut s = sight(900.0, 9000.0);
        s.zoom(10.0, 12.0, false);
        for frame in 0..9000 {
            s.follow(f64::from(frame));
            s.glide(1.0 / 60.0);
            let x = s.now.x(f64::from(frame));
            assert!((-1.0..=900.0).contains(&x), "{frame}: {x}");
        }
        s.show(10.0, false);
        assert!(s.now.x(10.0) >= 8.0);
    }

    #[test]
    fn the_slider_goes_from_all_to_single_pictures() {
        let mut s = sight(900.0, 9000.0);
        assert!(s.size() < 0.35);
        for size in [0.0, 0.3, 0.8, 1.0] {
            s.set_size(size, 450.0);
            assert!((s.size() - size).abs() < 1e-6, "{size}: {}", s.size());
        }
        assert!((s.now.each - 1.0 / WIDEST).abs() < 1e-9);
    }
}
