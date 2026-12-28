//! Where a film is cut into pieces that are packed by themselves: about every
//! two seconds, and where a clip begins if there is one close by. So after a
//! clip was made shorter the borders behind it are at the same places in the
//! clips as before, and those pieces are still good.

use std::ops::Range;

use bhippi_video::doc::{Kind, Video};

use super::belt::Steps;

/// So long a piece is to be, in seconds, and at least and at most so long
/// when a clip begins there.
const WISH: f64 = 2.0;
const SPAN: [f64; 2] = [1.0, 3.0];

/// The pieces of a film with so many pictures.
pub fn pieces(count: u32, per_second: f64, begins: &[u32]) -> Vec<Range<u32>> {
    let long = |seconds: f64| ((seconds * per_second).round() as u32).max(1);
    let (wish, [least, most]) = (long(WISH), SPAN.map(long));
    let mut all = Vec::new();
    let mut at = 0;
    while at < count {
        let near = begins.iter().filter(|b| (at + least..=at + most).contains(b));
        let near = near.min_by_key(|b| b.abs_diff(at + wish)).copied();
        // What is left is not cut into something tiny.
        let next = if count - at <= most { count } else { near.unwrap_or(at + wish) };
        all.push(at..next);
        at = next;
    }
    all
}

/// The pictures of the film with which another clip begins.
pub fn begins(video: &Video, steps: &Steps, count: u32) -> Vec<u32> {
    let on = |edge: &i64| ((*edge as f64 - steps.from) / steps.step - 1e-6).ceil();
    let all = video.main.edges(Some(Kind::Picture));
    let all = all.iter().map(on).filter(|n| (1.0..f64::from(count)).contains(n));
    let mut all: Vec<u32> = all.map(|n| n as u32).collect();
    all.dedup();
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_begin_where_clips_do() {
        assert!(pieces(0, 30.0, &[]).is_empty());
        // Three seconds are one piece.
        for n in [1, 90] {
            assert_eq!(pieces(n, 30.0, &[]), std::slice::from_ref(&(0..n)));
        }
        assert_eq!(pieces(100, 30.0, &[]), [0..60, 60..100]);
        assert_eq!(pieces(200, 30.0, &[10, 75, 80, 130]), [0..75, 75..130, 130..200]);
        // Slower than one a second there is a picture in each all the same.
        assert_eq!(pieces(7, 1.0, &[]), [0..2, 2..4, 4..7]);
        for (count, begins) in [(10_000, vec![33, 34, 400, 9_999]), (91, vec![90]), (61, vec![1])] {
            let all = pieces(count, 30.0, &begins);
            assert!(all.iter().all(|r| !r.is_empty() && r.len() <= 90));
            assert!(all.windows(2).all(|w| w[0].end == w[1].start));
            assert_eq!((all[0].start, all.last().map(|r| r.end)), (0, Some(count)));
        }
    }

    #[test]
    fn after_a_change_the_borders_are_the_same_again() {
        // Clips of 1 to 5 seconds; the third one loses seven pictures.
        let long = [40, 75, 150, 33, 90, 61, 44, 130, 70, 100];
        let begins = |long: &[u32]| -> Vec<u32> {
            let sum = |n: &u32, at: &mut u32| {
                *at += n;
                *at
            };
            long.iter().scan(0, |at, n| Some(sum(n, at))).collect()
        };
        let mut short = long;
        short[2] -= 7;
        let count = |long: &[u32]| long.iter().sum::<u32>();
        let before = pieces(count(&long), 30.0, &begins(&long));
        let after = pieces(count(&short), 30.0, &begins(&short));
        let same = before.iter().filter(|r| r.start > 7);
        let same = same.filter(|r| after.contains(&(r.start - 7..r.end - 7))).count();
        let first = before.iter().filter(|r| after.contains(r)).count();
        assert!(same + first >= before.len() - 3, "{before:?}\n{after:?}");
    }
}
