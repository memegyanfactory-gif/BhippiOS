//! Who draws the pictures of a video that is played: the graphics card, where
//! there is one, and the processor as long as the card is not ready, where it
//! fails, and while something else keeps it so busy that the processor is
//! faster.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use bhippi_video::doc::Video;
use bhippi_video::seen::Seen;

use crate::draw::card::{self, Back, Easel};
use crate::draw::{Painter, Sheet};
use crate::stock::{Stock, View};

/// Seconds. A card that takes no longer than this draws, and nobody asks
/// whether the processor would be faster.
const QUICK: f64 = 0.02;
/// So many of the last pictures say how fast somebody is.
const SOME: usize = 8;
/// After so many pictures the other one shows what it can do, then after
/// twice as many each time, up to the second number.
const AGAIN: [u32; 2] = [30, 480];
/// When so many came since then, the one it was to show was given up.
const LOST: u32 = 60;

/// The graphics card, for all who draw for one player.
#[derive(Default)]
pub struct Cards {
    easel: OnceLock<Arc<Easel>>,
    failed: AtomicBool,
}

impl Cards {
    /// Gets it ready. That takes a moment, so a thread of its own does it. In
    /// tests only those have it that ask for it.
    pub fn open(&self) {
        if !cfg!(test)
            && let Some(easel) = Easel::shared()
        {
            let _ = self.easel.set(easel);
        }
    }

    #[cfg(all(test, windows))]
    pub fn put(&self, easel: Arc<Easel>) {
        let _ = self.easel.set(easel);
    }

    pub fn get(&self) -> Option<&Arc<Easel>> {
        self.easel.get().filter(|_| !self.failed.load(Ordering::Relaxed))
    }
}

/// Which of the two draws. The card does, unless something else keeps it so
/// busy that the processor is faster.
#[derive(Default)]
pub struct Ways {
    /// The processor draws at the moment.
    plain: bool,
    /// How long the last ones took whoever draws.
    took: VecDeque<f64>,
    /// The other one draws a single picture to show how fast it is.
    tries: bool,
    /// So many pictures came since the last time it did, or began to.
    since: u32,
    /// So many are to come between two times.
    wait: u32,
}

impl Ways {
    /// Whether the card draws the next one.
    pub fn card(&mut self) -> bool {
        self.since += 1;
        self.tries &= self.since < LOST;
        // Now and then something is in the way for a moment, such as a file
        // that is opened. Only when even the quickest one was slow is it more
        // than that.
        let slow = quickest(&self.took).is_some_and(|t| t > QUICK);
        if !self.tries && (slow || self.plain) && self.since >= self.wait.max(AGAIN[0]) {
            (self.tries, self.since) = (true, 0);
            return self.plain;
        }
        !self.plain
    }

    /// A picture with a quarter of the pixels takes so many times less. For
    /// the card that makes nearly no difference: most of it is reading.
    pub fn smaller(&self) -> f64 {
        if self.plain || self.took.is_empty() { 3.0 } else { 1.2 }
    }

    pub fn took(&mut self, card: bool, seconds: f64) {
        if card != self.plain {
            return noted(&mut self.took, seconds);
        }
        // The other one: it was to show what it can do, or is only through
        // with what it began before.
        if !std::mem::take(&mut self.tries) {
            return;
        }
        self.since = 0;
        // To and fro between two that are alike helps nobody.
        if quickest(&self.took).is_some_and(|t| seconds < t * 0.7) {
            *self = Self { plain: !card, ..Self::default() };
        } else {
            self.wait = (self.wait.max(AGAIN[0]) * 2).min(AGAIN[1]);
        }
    }
}

/// How long the quickest of the last few took. None: too few so far.
pub fn quickest(all: &VecDeque<f64>) -> Option<f64> {
    all.iter().copied().min_by(f64::total_cmp).filter(|_| all.len() >= SOME)
}

/// How long one takes when nothing is in its way: a quarter of the last few
/// took no longer.
pub fn usual(all: &VecDeque<f64>) -> Option<f64> {
    let mut all: Vec<f64> = all.iter().copied().collect();
    all.sort_by(f64::total_cmp);
    all.get(all.len() / 4).copied()
}

/// Only the last ones count.
pub fn noted(all: &mut VecDeque<f64>, seconds: f64) {
    all.push_back(seconds);
    if all.len() > 8 {
        all.pop_front();
    }
}

/// One thread that draws, with both ways to do it.
#[derive(Default)]
pub struct Hand {
    plain: Painter,
    card: Option<card::Painter>,
}

impl Hand {
    /// Draws what is seen, by the card if it is `there`. Says too whether it
    /// was.
    pub fn draw(
        &mut self,
        there: Option<&Cards>,
        stock: &Stock,
        (video, seen, size): (&Video, &Seen, [u32; 2]),
        view: &mut View,
    ) -> (Sheet, bool) {
        if let Some((cards, easel)) = there.and_then(|c| Some((c, c.get()?))) {
            stock.on(easel);
            let painter = self.card.get_or_insert_with(|| card::Painter::new(easel.clone()));
            if let Ok(sheet) = painter.draw(video, seen, size, view).and_then(Back::sheet) {
                return (sheet, true);
            }
            // It does not come back. Nobody has to know: the processor draws
            // the very same.
            cards.failed.store(true, Ordering::Relaxed);
        }
        self.card = None;
        (self.plain.draw(video, seen, size, view), false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lets both draw with these costs, and counts how often each did.
    fn draws(ways: &mut Ways, costs: [f64; 2], many: usize) -> [usize; 2] {
        let mut all = [0; 2];
        for _ in 0..many {
            let card = usize::from(ways.card());
            all[card] += 1;
            ways.took(card == 1, costs[card]);
        }
        all
    }

    #[test]
    fn the_faster_one_draws() {
        // A card that is fast enough is never doubted.
        assert_eq!(draws(&mut Ways::default(), [0.001, 0.015], 1_000), [0, 1_000]);
        // One that is busy is, and the processor takes over within a second.
        let mut ways = Ways::default();
        let [plain, card] = draws(&mut ways, [0.03, 0.2], 1_000);
        assert!(plain > 960 && card < 40, "{plain} and {card}");
        // As soon as it is free again it is the one who draws.
        let [plain, card] = draws(&mut ways, [0.03, 0.004], 2_000);
        assert!(plain <= 480 && card > 1_500, "{plain} and {card}");
        // The other way round the processor is tried now and then.
        let [plain, card] = draws(&mut Ways::default(), [0.4, 0.05], 1_000);
        assert!(plain <= 6 && card > 990, "{plain} and {card}");
    }

    #[test]
    fn a_moment_that_is_slow_changes_nothing() {
        let mut ways = Ways::default();
        // Files are opened: most of the pictures wait for that.
        for i in 0..1_000 {
            assert!(ways.card());
            ways.took(true, if i % 6 == 0 { 0.004 } else { 0.1 });
        }
        // A picture that was given up is not waited for.
        let mut ways = Ways::default();
        draws(&mut ways, [0.4, 0.05], 29);
        assert!(!ways.card(), "the processor shows what it can do");
        let all = (0..200).filter(|_| !ways.card()).count();
        assert!((2..=6).contains(&all), "{all}");
    }
}
