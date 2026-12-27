//! Which moment of a film is heard now. Pictures follow it.
//!
//! The sound card runs at its own pace, a little off from the computer's.
//! So the clock is set by the sound card, each time it takes samples: "this
//! one will be heard then". In between it goes on by itself.

use std::sync::atomic::{AtomicI64, AtomicU64, Ordering, fence};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use crate::ticks;

/// Where time comes from: the computer, or a test that turns it by hand.
#[derive(Debug, Clone)]
pub struct Time {
    start: Instant,
    hand: Option<Arc<AtomicI64>>,
}

impl Time {
    pub fn real() -> Self {
        Self { start: Instant::now(), hand: None }
    }

    #[cfg(test)]
    pub fn by_hand() -> (Self, Arc<AtomicI64>) {
        let hand = Arc::new(AtomicI64::new(0));
        (Self { start: Instant::now(), hand: Some(hand.clone()) }, hand)
    }

    /// In [`ticks`], since it was made.
    pub fn now(&self) -> i64 {
        match &self.hand {
            Some(h) => h.load(Ordering::SeqCst),
            None => ticks::of(self.start.elapsed().as_nanos() as i64, 1_000_000_000),
        }
    }

    pub fn is_real(&self) -> bool {
        self.hand.is_none()
    }
}

#[derive(Debug, Clone, Copy)]
struct Mark {
    /// Whose it is: marks of an earlier turn count no more.
    turn: u64,
    /// This moment...
    at: i64,
    /// ...is heard then.
    when: i64,
    /// So many times as fast as it was filmed. 0 stands.
    speed: f64,
    /// Between these it stays, whatever time it is: what was not given to
    /// the sound card cannot be heard yet.
    from: i64,
    to: i64,
    /// Whether anything was heard in this turn.
    heard: bool,
}

impl Mark {
    /// The moment that is heard at this time.
    fn at(&self, time: i64) -> i64 {
        if self.speed == 0.0 {
            return self.at;
        }
        let gone = ((time - self.when) as f64 * self.speed).round();
        (self.at + gone as i64).clamp(self.from.min(self.to), self.from.max(self.to))
    }
}

/// The newest mark. Whoever reads it never holds up the one who writes: the
/// sound card must not wait for a picture.
#[derive(Debug, Default)]
struct Board {
    /// Odd while it is being written.
    count: AtomicU64,
    all: [AtomicU64; 7],
    pen: Mutex<()>,
}

impl Board {
    fn read(&self) -> Mark {
        loop {
            let before = self.count.load(Ordering::Acquire);
            let n: [u64; 7] = std::array::from_fn(|i| self.all[i].load(Ordering::Relaxed));
            fence(Ordering::Acquire);
            if before.is_multiple_of(2) && self.count.load(Ordering::Relaxed) == before {
                let [turn, at, when, speed, from, to, heard] = n;
                return Mark {
                    turn,
                    at: at as i64,
                    when: when as i64,
                    speed: f64::from_bits(speed),
                    from: from as i64,
                    to: to as i64,
                    heard: heard == 1,
                };
            }
            std::hint::spin_loop();
        }
    }

    /// Only for the one who holds the pen.
    fn write(&self, m: Mark) {
        let all = [
            m.turn,
            m.at as u64,
            m.when as u64,
            m.speed.to_bits(),
            m.from as u64,
            m.to as u64,
            u64::from(m.heard),
        ];
        let count = self.count.load(Ordering::Relaxed);
        self.count.store(count + 1, Ordering::Relaxed);
        fence(Ordering::Release);
        self.all.iter().zip(all).for_each(|(to, n)| to.store(n, Ordering::Relaxed));
        self.count.store(count + 2, Ordering::Release);
    }

    /// Puts another one there, made from the one that is.
    fn change(&self, to: impl FnOnce(Mark) -> Option<Mark>) {
        let _pen = self.pen.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(m) = to(self.read()) {
            self.write(m);
        }
    }
}

#[derive(Debug)]
pub struct Clock {
    pub time: Time,
    mark: Board,
}

impl Clock {
    pub fn new(time: Time) -> Self {
        Self { time, mark: Board::default() }
    }

    /// The moment that is heard now.
    pub fn now(&self) -> i64 {
        self.mark.read().at(self.time.now())
    }

    /// Stands here until somebody marks a sound of this turn.
    pub fn stand(&self, turn: u64, at: i64) {
        let mark = Mark { turn, at, when: 0, speed: 0.0, from: at, to: at, heard: false };
        self.mark.change(|_| Some(mark));
    }

    /// Goes on by itself from where it is: there is nothing to hear.
    pub fn free(&self, turn: u64, speed: f64) {
        let now = self.time.now();
        let to = if speed < 0.0 { i64::MIN } else { i64::MAX };
        self.mark.change(|m| {
            let mark = Mark { at: m.at(now), when: now, speed, to, heard: true, ..m };
            (m.turn == turn).then_some(mark)
        });
    }

    /// The sound card got samples: the first is `at` and heard `when`, they
    /// reach until `to`. It never goes back for that: when they come later
    /// than was thought, it stands until then. Never waits, as the sound card
    /// would not either: when somebody else sets the clock at this moment,
    /// theirs counts.
    pub fn sound(&self, turn: u64, at: i64, when: i64, speed: f64, to: i64) {
        if let Ok(_pen) = self.mark.pen.try_lock() {
            let m = self.mark.read();
            if m.turn == turn {
                let from = m.at(self.time.now());
                self.mark.write(Mark { at, when, speed, from, to, heard: true, turn });
            }
        }
    }

    /// Whether it runs in this turn.
    pub fn heard(&self, turn: u64) -> bool {
        let m = self.mark.read();
        m.turn == turn && m.heard
    }

    /// How long until it says `at`, in ticks of real time. None: not by
    /// itself.
    pub fn until(&self, at: i64) -> Option<i64> {
        let m = self.mark.read();
        let long = |now: i64| ((at - now) as f64 / m.speed).round() as i64;
        (m.speed != 0.0).then(|| long(m.at(self.time.now())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: i64 = ticks::SECOND;

    /// Whatever is read was written like that, never half of one and half of
    /// the next.
    #[test]
    fn a_mark_is_read_whole() {
        let board = Board::default();
        let of = |n: i64| Mark {
            turn: n as u64,
            at: n,
            when: -n,
            speed: n as f64,
            from: n * 3,
            to: n * 5,
            heard: n % 2 == 1,
        };
        board.write(of(1));
        std::thread::scope(|s| {
            s.spawn(|| (1..200_000).for_each(|n| board.change(|_| Some(of(n)))));
            for _ in 0..2 {
                s.spawn(|| {
                    let mut last = 0;
                    while last < 199_999 {
                        let m = board.read();
                        assert_eq!(format!("{m:?}"), format!("{:?}", of(m.at)));
                        assert!(m.at >= last);
                        last = m.at;
                    }
                });
            }
        });
    }

    #[test]
    fn it_follows_what_is_heard() {
        let (time, hand) = Time::by_hand();
        let clock = Clock::new(time);
        clock.stand(1, 5 * S);
        hand.store(S, Ordering::SeqCst);
        assert_eq!((clock.now(), clock.until(6 * S)), (5 * S, None));
        // Half a second of sound, heard a tenth of a second from now.
        clock.sound(1, 5 * S, S + S / 10, 1.0, 5 * S + S / 2);
        assert_eq!(clock.now(), 5 * S, "not heard yet");
        hand.store(S + S / 5, Ordering::SeqCst);
        assert_eq!(clock.now(), 5 * S + S / 10);
        // The next piece is in the sound card long before it is heard.
        clock.sound(1, 5 * S + S / 2, S + S / 10 + S / 2, 1.0, 6 * S);
        assert_eq!(clock.now(), 5 * S + S / 10, "still the piece before");
        // That one comes later than was thought: it waits, but never goes back.
        hand.store(S + S * 7 / 10, Ordering::SeqCst);
        assert_eq!(clock.now(), 5 * S + S * 6 / 10);
        clock.sound(1, 5 * S + S / 2, S + S * 7 / 10, 1.0, 6 * S);
        assert_eq!(clock.now(), 5 * S + S * 6 / 10);
        hand.store(S + S * 9 / 10, Ordering::SeqCst);
        assert_eq!(clock.now(), 5 * S + S * 7 / 10);
        // Nothing more came: it waits at the end of what there was.
        hand.store(9 * S, Ordering::SeqCst);
        assert_eq!(clock.now(), 6 * S);
        // Somebody else's sound does not turn it.
        clock.stand(2, S);
        clock.sound(1, 7 * S, 9 * S, 1.0, 8 * S);
        assert_eq!((clock.now(), clock.heard(2)), (S, false));
        clock.free(2, -2.0);
        hand.store(9 * S + S / 4, Ordering::SeqCst);
        assert_eq!((clock.now(), clock.until(0)), (S / 2, Some(S / 4)));
        // The speakers are pulled out in the middle: it goes on from there.
        clock.stand(3, 0);
        clock.sound(3, 0, 9 * S, 1.0, S);
        clock.free(3, 1.0);
        assert_eq!(clock.now(), S / 4);
        hand.store(12 * S, Ordering::SeqCst);
        assert_eq!(clock.now(), 3 * S);
    }
}
