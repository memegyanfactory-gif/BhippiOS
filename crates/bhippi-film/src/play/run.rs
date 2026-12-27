//! One go, from pressing play to stopping.
//!
//! Its time only goes one way: where a part is played over and over, it runs
//! on while the film begins again. So "later" and "earlier" stay clear for
//! everybody who prepares something.

/// Shorter than a twentieth of a second is not played over and over.
const LEAST: i64 = crate::ticks::SECOND / 20;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Run {
    /// Where in the film it begins; its own time begins there as well.
    pub start: i64,
    /// So many times as fast as it was filmed; backwards below 0.
    pub speed: f64,
    /// Over and over: from here to there.
    round: Option<[i64; 2]>,
    /// The end of the film.
    pub end: i64,
}

/// A stretch of the run in which its time and the film's go side by side.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Side {
    /// Added to the run's time it is the film's.
    pub shift: i64,
    pub from: i64,
    pub to: i64,
}

impl Run {
    pub fn new(start: i64, speed: f64, round: Option<[i64; 2]>, end: i64) -> Self {
        // Begun behind that part, it only goes on to the end.
        let ahead = |[a, b]: &[i64; 2]| if speed > 0.0 { start < *b } else { start >= *a };
        let round = round.map(|[a, b]| [a.max(0), b.min(end)]);
        Self { start, speed, round: round.filter(|r| r[1] - r[0] >= LEAST && ahead(r)), end }
    }

    pub fn side(&self, run: i64) -> Side {
        let plain = Side { shift: 0, from: i64::MIN, to: i64::MAX };
        let Some([a, b]) = self.round else { return plain };
        if self.speed > 0.0 && run < b {
            return Side { to: b, ..plain };
        }
        if self.speed < 0.0 && run >= a {
            return Side { from: a, ..plain };
        }
        let before = (run - a).div_euclid(b - a) * (b - a);
        Side { shift: -before, from: a + before, to: b + before }
    }

    /// Where in the film that is.
    pub fn film(&self, run: i64) -> i64 {
        run + self.side(run).shift
    }

    /// Whether it is over then.
    pub fn over(&self, run: i64) -> bool {
        self.round.is_none() && if self.speed < 0.0 { run <= 0 } else { run >= self.end }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ticks::SECOND as S;

    #[test]
    fn over_and_over() {
        let run = Run::new(S, 1.0, Some([2 * S, 4 * S]), 10 * S);
        let film: Vec<i64> = (1..10).map(|s| run.film(s * S) / S).collect();
        assert_eq!(film, [1, 2, 3, 2, 3, 2, 3, 2, 3]);
        assert_eq!(run.side(5 * S), Side { shift: -2 * S, from: 4 * S, to: 6 * S });
        assert_eq!(run.side(0).to, 4 * S);
        assert!(!run.over(1000 * S));
        // Backwards from inside of it, and into it from behind.
        for start in [3 * S, 6 * S] {
            let run = Run::new(start, -1.0, Some([2 * S, 4 * S]), 10 * S);
            let film: Vec<i64> = (-2..=3).rev().map(|s| run.film(s * S) / S).collect();
            assert_eq!(film, [3, 2, 3, 2, 3, 2]);
        }
    }

    #[test]
    fn to_the_end() {
        for round in [None, Some([2 * S, 4 * S]), Some([S, S + 1])] {
            let run = Run::new(5 * S, 1.0, round, 10 * S);
            assert_eq!(
                (run.film(9 * S), run.over(10 * S - 1), run.over(10 * S)),
                (9 * S, false, true)
            );
        }
        let run = Run::new(S, -2.0, Some([2 * S, 4 * S]), 10 * S);
        assert_eq!((run.over(1), run.over(0)), (false, true));
    }
}
