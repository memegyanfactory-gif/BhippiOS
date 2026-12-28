//! Keeps the way to the speakers filled a little ahead, at any speed,
//! backwards and over and over. The speakers are open only while something is
//! played, and for a while after it: then playing begins at once.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::run::Run;
#[cfg(test)]
use super::speaker::Line;
use super::speaker::{PER, PIECE, Piece, Row, Shared, Speaker, row};
use crate::copy::Tape;
use crate::sound::Stereo;
use crate::sound::stretch::Stretch;
use crate::ticks;

/// So many hundredths of a second are ready. Less would stutter on a busy
/// computer; it costs nothing, as a new turn does not wait for them.
const AHEAD: usize = 9;
/// To wake speakers takes a tenth of a second or more. So they get silence for
/// so long after something was played, or somebody chose another moment.
const AWAKE: Duration = Duration::from_secs(10);
/// Closed after nobody needed them for so long.
const LONG: Duration = Duration::from_secs(300);
/// The pictures wait no longer than this for speakers that wake up.
const PATIENCE: Duration = Duration::from_millis(400);

/// The sound of a film, from any place on.
pub trait Sounds: Send {
    /// 48,000 samples a second; quiet where there is none.
    fn read(&mut self, from: i64, out: &mut [Stereo]);
    /// Does now what would make the first reading slow.
    fn prepare(&mut self) {}
}

impl Sounds for Tape {
    fn read(&mut self, from: i64, out: &mut [Stereo]) {
        Tape::read(self, from, out);
    }
}

pub enum Tell {
    /// Another film. None: it has no sound.
    Source(Option<Box<dyn Sounds>>),
    /// The same sound from a better place.
    Better(Box<dyn Sounds>),
    Go(u64, Run),
    Stop,
    /// Something may be played soon.
    Wake,
}

/// Where the sound goes.
pub enum Speakers {
    Real,
    /// A test takes the samples itself.
    #[cfg(test)]
    Test(Arc<std::sync::Mutex<Option<Line>>>),
}

pub struct Feeder {
    tell: Option<Sender<Tell>>,
    thread: Option<JoinHandle<()>>,
}

impl Feeder {
    pub fn new(shared: Arc<Shared>, speakers: Speakers) -> Self {
        let (tell, told) = channel();
        let work = move || {
            let stretch = Stretch::default();
            Feed { shared, speakers, stretch, open: None, sounds: None, go: None }.work(&told);
        };
        let thread = std::thread::Builder::new().name("sound".into()).spawn(work).ok();
        Self { tell: Some(tell), thread }
    }

    pub fn tell(&self, t: Tell) {
        self.tell.as_ref().map(|s| s.send(t));
    }
}

impl Drop for Feeder {
    fn drop(&mut self) {
        self.tell = None;
        self.thread.take().map(JoinHandle::join);
    }
}

/// Speakers and the way to them.
struct Open {
    speaker: Option<Speaker>,
    row: Row,
    plays: bool,
    /// They were told to play when they had asked for samples so often, and
    /// it is not known yet whether they do.
    wakes: Option<u64>,
}

struct Go {
    turn: u64,
    run: Run,
    /// The run's time of the first piece, and how many there were since.
    from: i64,
    made: u64,
    /// The clock goes by itself: nothing to hear, or nowhere.
    free: bool,
    begun: Instant,
    /// The clock goes by itself until the speakers are awake.
    alone: bool,
}

struct Feed {
    shared: Arc<Shared>,
    speakers: Speakers,
    stretch: Stretch,
    open: Option<Open>,
    sounds: Option<Box<dyn Sounds>>,
    go: Option<Go>,
}

impl Feed {
    fn work(mut self, told: &Receiver<Tell>) {
        loop {
            let next = match (&self.go, &self.open) {
                (Some(g), _) if !g.free => told.recv_timeout(Duration::from_millis(8)),
                // To wake them takes a moment, so they stay awake for a while.
                (None, Some(o)) if o.plays => told.recv_timeout(AWAKE),
                (_, Some(_)) => told.recv_timeout(LONG),
                _ => told.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match next {
                Ok(t) => self.told(t),
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) if self.go.as_ref().is_none_or(|g| g.free) => {
                    self.rest();
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
            // All that was told by now, before any work is done for it.
            while let Ok(t) = told.try_recv() {
                self.told(t);
            }
            self.fill();
        }
    }

    /// Nothing to play: first it only stops, later it lets go of them.
    fn rest(&mut self) {
        match &mut self.open {
            Some(o) if o.plays => {
                o.plays = false;
                o.speaker.as_ref().inspect(|s| s.play(false));
            }
            _ => self.open = None,
        }
    }

    fn told(&mut self, t: Tell) {
        match t {
            Tell::Source(s) => {
                (self.sounds, self.go) = (s, None);
                // Both are slow to open and may be needed soon.
                if let Some(s) = &mut self.sounds {
                    s.prepare();
                    self.ready();
                }
            }
            Tell::Better(s) => {
                self.sounds = Some(s);
                // It had none so far: it joins in where the clock is.
                if let Some(g) = &self.go
                    && g.free
                {
                    let (turn, run) = (g.turn, g.run);
                    self.begin(turn, run, self.shared.clock.now());
                }
            }
            Tell::Go(turn, run) => self.begin(turn, run, run.start),
            Tell::Stop => self.go = None,
            Tell::Wake => {
                if self.sounds.is_some() {
                    self.ready();
                }
            }
        }
    }

    fn begin(&mut self, turn: u64, run: Run, from: i64) {
        let free = self.sounds.is_none() || !self.ready();
        if free {
            self.shared.clock.free(turn, run.speed);
        }
        let begun = Instant::now();
        self.go = Some(Go { turn, run, from, made: 0, free, begun, alone: false });
    }

    /// Whether the speakers ask for samples by now. Some take seconds until
    /// they do. The pictures do not wait for that long: they go on alone, and
    /// the sound joins in where they are.
    fn awake(&mut self) -> bool {
        let (Some(o), Some(g)) = (&mut self.open, &mut self.go) else { return true };
        let Some(calls) = o.wakes.filter(|_| !g.free) else { return true };
        let clock = &self.shared.clock;
        if self.shared.calls() == calls {
            if !g.alone && g.begun.elapsed() > PATIENCE {
                clock.free(g.turn, g.run.speed);
                g.alone = true;
            }
            return false;
        }
        o.wakes = None;
        if g.alone {
            // What is made now is heard a moment later.
            let later = ticks::of(30, 1_000) as f64 * g.run.speed;
            let (turn, run, from) = (g.turn, g.run, clock.now() + later as i64);
            self.begin(turn, run, from);
        }
        true
    }

    /// Whether there are speakers. They do not play yet.
    fn open(&mut self) -> bool {
        if self.open.as_ref().is_some_and(|o| o.speaker.as_ref().is_some_and(Speaker::lost)) {
            self.open = None;
        }
        if self.open.is_none() {
            let (row, line) = row(&self.shared);
            let speaker = match &self.speakers {
                Speakers::Real => match Speaker::open(line) {
                    Ok(s) => Some(s),
                    Err(_) => return false,
                },
                #[cfg(test)]
                Speakers::Test(to) => {
                    *to.lock().unwrap() = Some(line);
                    None
                }
            };
            self.open = Some(Open { speaker, row, plays: false, wakes: None });
        }
        true
    }

    /// Whether they play now.
    fn ready(&mut self) -> bool {
        if !self.open() {
            return false;
        }
        if let Some(o) = &mut self.open
            && !o.plays
        {
            o.plays = true;
            if let Some(s) = &o.speaker {
                o.wakes = Some(self.shared.calls());
                s.play(true);
            }
        }
        true
    }

    fn fill(&mut self) {
        let lost = |o: &Option<Open>| {
            o.as_ref().and_then(|o| o.speaker.as_ref()).is_some_and(Speaker::lost)
        };
        if let Some(g) = &self.go
            && !g.free
            && lost(&self.open)
        {
            // Unplugged: on with the others, from where it was.
            let (turn, run) = (g.turn, g.run);
            self.begin(turn, run, self.shared.clock.now());
        }
        if !self.awake() {
            return;
        }
        let (Some(g), Some(o), Some(s)) = (&mut self.go, &mut self.open, &mut self.sounds) else {
            return;
        };
        // What waits of an earlier turn is skipped: it does not count.
        let ready = |row: &Row, made: u64| (row.waiting() as u64).min(made) >= AHEAD as u64;
        while !g.free && !ready(&o.row, g.made) && !o.row.full() {
            let (speed, from) = (g.run.speed, g.from.div_euclid(PER));
            let mut read = |at: i64, out: &mut [Stereo]| heard(&g.run, &mut **s, from, at, out);
            let mut samples = o.row.samples();
            let past = g.made as i64 * PIECE as i64;
            if speed.abs() == 1.0 {
                read(past, &mut samples);
            } else {
                if g.made == 0 {
                    self.stretch.begin(0.0, &mut read);
                }
                let place = &mut |i: usize| (past + i as i64) as f64 * speed.abs();
                self.stretch.next(&mut samples, place, &mut read);
            }
            let at = g.from + (past as f64 * PER as f64 * speed) as i64;
            o.row.push(Piece { turn: g.turn, at, speed, samples });
            g.made += 1;
        }
    }
}

/// The samples as they are heard one after the other, `at` counted from
/// where the run began: backwards when it runs backwards, and from the front
/// again where a part begins again.
fn heard(run: &Run, s: &mut dyn Sounds, from: i64, at: i64, out: &mut [Stereo]) {
    let mut done = 0;
    while done < out.len() {
        let gone = at + done as i64;
        let left = (out.len() - done) as i64;
        // Which sample of the run, and how many lie side by side with it.
        let (first, n) = if run.speed > 0.0 {
            let i = from + gone;
            let to = run.side(i * PER).to;
            let more = if to == i64::MAX { left } else { (to - i * PER + PER - 1) / PER };
            (i, more.clamp(1, left))
        } else {
            let i = from - 1 - gone;
            let begin = run.side(i * PER).from;
            let more = if begin == i64::MIN { left } else { (i * PER - begin) / PER + 1 };
            let n = more.clamp(1, left);
            (i - n + 1, n)
        };
        let part = &mut out[done..][..n as usize];
        let shift = run.side(if run.speed > 0.0 { first } else { first + n - 1 } * PER).shift;
        s.read((first * PER + shift).div_euclid(PER), part);
        if run.speed < 0.0 {
            part.reverse();
        }
        done += n as usize;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ticks::SECOND as S;

    /// Every sample says which one it is.
    struct Count;

    impl Sounds for Count {
        fn read(&mut self, from: i64, out: &mut [Stereo]) {
            for (i, s) in out.iter_mut().enumerate() {
                *s = [(from + i as i64) as f32; 2];
            }
        }
    }

    fn some(run: &Run, at: i64, n: usize) -> Vec<i64> {
        let mut out = vec![[0.0; 2]; n];
        heard(run, &mut Count, run.start / PER, at, &mut out);
        out.iter().map(|s| s[0] as i64).collect()
    }

    #[test]
    fn the_right_samples_in_the_right_order() {
        let run = Run::new(1_000 * PER, 1.0, None, 100 * S);
        assert_eq!(some(&run, 0, 3), [1_000, 1_001, 1_002]);
        assert_eq!(some(&run, -2, 3), [998, 999, 1_000]);
        let run = Run::new(1_000 * PER, -1.0, None, 100 * S);
        assert_eq!(some(&run, 0, 3), [999, 998, 997]);
        assert_eq!(some(&run, 500, 2), [499, 498]);

        // Over and over: from 1,000 to 5,000.
        let round = Some([1_000 * PER, 5_000 * PER]);
        let run = Run::new(4_998 * PER, 1.0, round, 100 * S);
        assert_eq!(some(&run, 0, 4), [4_998, 4_999, 1_000, 1_001]);
        assert_eq!(some(&run, 4_001, 3), [4_999, 1_000, 1_001]);
        let all = some(&run, 0, 9_000);
        assert!(all.windows(2).all(|w| w[1] == w[0] + 1 || (w[0], w[1]) == (4_999, 1_000)));
        let run = Run::new(1_002 * PER, -1.0, round, 100 * S);
        assert_eq!(some(&run, 0, 4), [1_001, 1_000, 4_999, 4_998]);
        let all = some(&run, 0, 9_000);
        assert!(all.windows(2).all(|w| w[1] == w[0] - 1 || (w[0], w[1]) == (1_000, 4_999)));
    }
}
