//! How far an export is, and how long it will still take.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// How far an export is, all its files together.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Now {
    /// From 0 to 1.
    pub part: f32,
    /// The same for each of its files.
    #[serde(default)]
    pub each: Vec<f32>,
    /// So many pictures of all files are done, of so many.
    pub picture: u64,
    pub pictures: u64,
    /// Seconds until it is finished, as soon as that can be said.
    pub left: Option<f32>,
}

/// It is not said more often than this.
const OFTEN: Duration = Duration::from_millis(100);
/// How fast it is, is measured over so long. Less than the second says
/// nothing yet; after such a gap it is measured anew: somebody paused it.
const WINDOW: Duration = Duration::from_secs(8);
const LEAST: Duration = Duration::from_millis(700);
const GAP: Duration = Duration::from_secs(3);
/// What comes after the last picture of a file: putting it together, and
/// looking at it once more.
const AFTER: f64 = 0.03;

pub struct Count {
    tell: Box<dyn Fn(Now) + Send + Sync>,
    state: Mutex<State>,
}

struct State {
    files: Vec<File>,
    /// How far it was at which moment.
    was: VecDeque<(Instant, f64)>,
    told: Option<Instant>,
}

/// One file of it.
#[derive(Debug, Clone, Copy, Default)]
struct File {
    /// How much work it is, compared with the others.
    weight: f64,
    pictures: u64,
    done: u64,
    /// For those without pictures.
    part: f64,
    over: bool,
}

impl File {
    fn part(&self) -> f64 {
        if self.over {
            return 1.0;
        }
        let seen = self.done as f64 / self.pictures.max(1) as f64;
        (1.0 - AFTER) * if self.pictures > 0 { seen } else { self.part }
    }
}

impl Count {
    pub fn new(files: usize, tell: impl Fn(Now) + Send + Sync + 'static) -> Self {
        let files = vec![File::default(); files];
        let state = Mutex::new(State { files, was: VecDeque::new(), told: None });
        Self { tell: Box::new(tell), state }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A file begins, or begins again: `done` of its pictures are there from
    /// before.
    pub fn begin(&self, i: usize, weight: f64, pictures: u64, done: u64) {
        let mut s = self.state();
        s.files[i] = File { weight, pictures, done, ..File::default() };
        // That was no work of now.
        s.was.clear();
        self.say(s, true);
    }

    /// One more picture of this file.
    pub fn one(&self, i: usize) {
        let mut s = self.state();
        s.files[i].done += 1;
        self.say(s, false);
    }

    /// How far a file is that has no pictures.
    pub fn part(&self, i: usize, part: f64) {
        let mut s = self.state();
        s.files[i].part = part.clamp(0.0, 1.0);
        self.say(s, false);
    }

    /// This one is over, whether it is good or not.
    pub fn over(&self, i: usize) {
        let mut s = self.state();
        s.files[i].over = true;
        self.say(s, true);
    }

    fn say(&self, mut s: MutexGuard<'_, State>, surely: bool) {
        let now = Instant::now();
        if !surely && s.told.is_some_and(|t| now - t < OFTEN) {
            return;
        }
        s.told = Some(now);
        let all: f64 = s.files.iter().map(|f| f.weight).sum();
        let part = s.files.iter().map(|f| f.weight * f.part()).sum::<f64>() / all.max(1e-9);
        let left = s.left(now, part);
        let sum = |of: fn(&File) -> u64| s.files.iter().map(of).sum::<u64>();
        let (picture, pictures) = (sum(|f| f.done.min(f.pictures)), sum(|f| f.pictures));
        let each = s.files.iter().map(|f| f.part() as f32).collect();
        drop(s);
        (self.tell)(Now { part: part as f32, each, picture, pictures, left });
    }
}

impl State {
    fn left(&mut self, now: Instant, part: f64) -> Option<f32> {
        if self.was.back().is_some_and(|w| now - w.0 > GAP) {
            self.was.clear();
        }
        self.was.push_back((now, part));
        while self.was.len() > 2 && now - self.was[0].0 > WINDOW {
            self.was.pop_front();
        }
        let (begun, before) = self.was[0];
        let (took, made) = (now - begun, part - before);
        let known = took > LEAST && made > 0.0;
        known.then(|| (took.as_secs_f64() * (1.0 - part) / made) as f32)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn it_says_how_far_it_is_and_what_is_left() {
        let last = Arc::new(Mutex::new(Now::default()));
        let to = last.clone();
        let now = || last.lock().unwrap().clone();
        let c = Count::new(2, move |n| *to.lock().unwrap() = n);
        c.begin(0, 3.0, 100, 0);
        c.begin(1, 1.0, 100, 50);
        assert!((now().part - 0.125 * 0.97).abs() < 1e-6, "{:?}", now());
        assert_eq!((now().picture, now().pictures, now().left), (50, 200, None));
        assert!((now().each[1] - 0.485).abs() < 1e-6 && now().each[0] == 0.0, "{:?}", now());
        // As if it had been measured for two seconds.
        c.state().was = VecDeque::from([(Instant::now() - Duration::from_secs(2), 0.12125)]);
        (0..100).for_each(|_| c.one(0));
        c.over(0);
        let left = now().left.unwrap();
        assert!((now().part - 0.87125).abs() < 1e-6 && now().picture == 150);
        assert!((left - 2.0 * 0.12875 / 0.75).abs() < 0.05, "{left}");
        // After a break nobody knows how fast it is.
        c.state().was = VecDeque::from([(Instant::now() - Duration::from_secs(9), 0.1)]);
        c.over(1);
        assert_eq!((now().part, now().left), (1.0, None));
    }
}
