//! Faster and slower without another pitch.
//!
//! The sound is cut into short pieces that overlap. Taken closer together or
//! further apart than they were, they give another speed; each is moved by a
//! few thousandths of a second to where it goes on best from the one before
//! ("WSOLA").

use crate::sound::Stereo;

/// How far one piece is from the next, in new samples: a fiftieth of a
/// second. Each is twice as long.
const HOP: usize = 960;
/// How far a piece may move to fit. Both ways together this holds one swing
/// of a tone of 50 Hz.
const MOVE: i64 = 480;
/// First only every so many samples are compared.
const ROUGH: usize = 8;

pub struct Stretch {
    /// How the last piece goes on.
    last: Vec<Stereo>,
    /// New samples, and how many of them were given.
    ready: Vec<Stereo>,
    given: usize,
    /// Rising from 0 to 1 over a hop.
    rise: Vec<f32>,
    around: Vec<Stereo>,
}

impl Default for Stretch {
    fn default() -> Self {
        let part = |i| (i as f32 + 0.5) / HOP as f32 * std::f32::consts::PI;
        Self {
            last: vec![[0.0; 2]; HOP],
            ready: vec![[0.0; 2]; HOP],
            given: HOP,
            rise: (0..HOP).map(|i| 0.5 - 0.5 * part(i).cos()).collect(),
            around: Vec::new(),
        }
    }
}

impl Stretch {
    /// From this old sample on. `read` gives old samples from any place on.
    pub fn begin(&mut self, start: f64, read: &mut dyn FnMut(i64, &mut [Stereo])) {
        self.given = HOP;
        read(start.round() as i64, &mut self.last);
    }

    /// The next new samples. `place` says where in the old ones a new one
    /// belongs, counted from the first of `out`: so the speed may change.
    pub fn next(
        &mut self,
        out: &mut [Stereo],
        place: &mut dyn FnMut(usize) -> f64,
        read: &mut dyn FnMut(i64, &mut [Stereo]),
    ) {
        let mut done = 0;
        while done < out.len() {
            if self.given == HOP {
                // Its middle lies where it belongs, however fast it goes.
                self.piece(place(done + HOP), read);
            }
            let n = (out.len() - done).min(HOP - self.given);
            out[done..][..n].copy_from_slice(&self.ready[self.given..][..n]);
            (done, self.given) = (done + n, self.given + n);
        }
    }

    fn piece(&mut self, middle: f64, read: &mut dyn FnMut(i64, &mut [Stereo])) {
        self.given = 0;
        let first = middle.round() as i64 - HOP as i64;
        let long = HOP * 2 + MOVE as usize * 2;
        self.around.resize(long, [0.0; 2]);
        read(first - MOVE, &mut self.around);
        let at = self.best();
        let (now, next) = self.around[at..].split_at(HOP);
        for (i, out) in self.ready.iter_mut().enumerate() {
            let (up, last) = (self.rise[i], self.last[i]);
            *out = [0, 1].map(|s| last[s] + (now[i][s] - last[s]) * up);
        }
        self.last.copy_from_slice(&next[..HOP]);
    }

    /// Where in `around` the piece looks most like how the last one goes on.
    fn best(&self) -> usize {
        let one = |s: &Stereo| s[0] + s[1];
        let last: Vec<f32> = self.last.iter().map(one).collect();
        let around: Vec<f32> = self.around.iter().map(one).collect();
        let most = MOVE as usize * 2;
        // Alike whatever the loudness: two that only differ in it are the same.
        let like = |a: &[f32], b: &[f32]| {
            let (mut both, mut own) = ([0f32; 8], [0f32; 8]);
            for (a, b) in a.as_chunks::<8>().0.iter().zip(b.as_chunks::<8>().0) {
                for k in 0..8 {
                    both[k] += a[k] * b[k];
                    own[k] += b[k] * b[k];
                }
            }
            both.iter().sum::<f32>() / (own.iter().sum::<f32>() + 1e-6).sqrt()
        };
        // The middle first: where it does not matter it stays in time.
        let middle = MOVE as usize;
        let pick = |all: &mut dyn Iterator<Item = usize>, like: &dyn Fn(usize) -> f32| {
            let mut best = (middle, f32::MIN);
            for i in all {
                let l = like(i);
                let nearer = i.abs_diff(middle) < best.0.abs_diff(middle);
                if l > best.1 + 1e-5 || (l > best.1 - 1e-5 && nearer) {
                    best = (i, l);
                }
            }
            best.0
        };
        let few = |all: &[f32]| -> Vec<f32> {
            all.as_chunks::<ROUGH>().0.iter().map(|c| c.iter().sum::<f32>()).collect()
        };
        let (last_few, around_few) = (few(&last), few(&around));
        let rough = pick(&mut (0..=most).step_by(ROUGH), &|i| {
            like(&last_few, &around_few[i / ROUGH..][..last_few.len()])
        });
        let near = rough.saturating_sub(ROUGH)..=(rough + ROUGH).min(most);
        pick(&mut near.into_iter(), &|i| like(&last, &around[i..][..HOP]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(speed: f64, seconds: f64, old: &dyn Fn(i64) -> f32) -> Vec<f32> {
        let mut read = |from: i64, out: &mut [Stereo]| {
            for (i, s) in out.iter_mut().enumerate() {
                *s = [old(from + i as i64); 2];
            }
        };
        let mut s = Stretch::default();
        s.begin(0.0, &mut read);
        let mut gone = 0;
        let mut all = vec![[0.0; 2]; (seconds * 48_000.0) as usize];
        // Asked for in pieces of any length.
        for (i, part) in all.chunks_mut(701).enumerate() {
            let n = part.len();
            let (a, b) = part.split_at_mut((i * 37) % n);
            for part in [a, b] {
                s.next(part, &mut |i| (gone + i) as f64 * speed, &mut read);
                gone += part.len();
            }
        }
        all.iter().map(|s| s[0]).collect()
    }

    fn tone(hz: f64) -> impl Fn(i64) -> f32 {
        move |i| ((i as f64 / 48_000.0 * hz * std::f64::consts::TAU).sin() * 0.5) as f32
    }

    /// How often it goes up through zero, a second.
    fn pitch(s: &[f32]) -> f64 {
        let s = &s[4_800..];
        s.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count() as f64 / s.len() as f64
            * 48_000.0
    }

    #[test]
    fn at_its_own_speed_nothing_changes() {
        let old = |i: i64| (((i * 7919) % 1000) as f32 / 1000.0 - 0.5) * 0.8;
        for (i, s) in play(1.0, 1.0, &old).iter().enumerate() {
            assert!((s - old(i as i64)).abs() < 1e-5, "{i}: {s}");
        }
    }

    #[test]
    fn faster_and_slower_sound_the_same() {
        for speed in [0.25, 0.5, 0.75, 1.25, 1.5, 2.0, 3.0, 4.0] {
            for hz in [70.0, 220.0, 1_000.0, 3_000.0] {
                let all = play(speed, 2.0, &tone(hz));
                let got = pitch(&all);
                assert!((got / hz - 1.0).abs() < 0.02, "{speed} times: {hz} Hz became {got}");
                // No holes and no knocks: it stays as loud, and smooth.
                let step = (hz / 48_000.0 * std::f64::consts::TAU * 0.5) as f32;
                let most = all.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
                assert!(most < step * 1.35 + 0.001, "{speed} times {hz} Hz: a step of {most}");
                for part in all[4_800..].as_chunks::<2_400>().0 {
                    let loud = (part.iter().map(|s| s * s).sum::<f32>() / 2_400.0).sqrt();
                    assert!((loud - 0.3536).abs() < 0.05, "{speed} times {hz} Hz: {loud}");
                }
            }
        }
    }

    /// Something that happens after ten seconds is heard after ten divided by
    /// the speed.
    #[test]
    fn it_stays_in_time() {
        for speed in [0.5, 0.8, 1.0, 1.7, 2.0, 4.0] {
            // Faster than twice something as short can be left out.
            let long = if speed > 2.0 { 3_000 } else { 40 };
            let knock = |i: i64| if (i - 144_000).abs() < long { 0.9 } else { 0.0 };
            let all = play(speed, 3.0 / speed + 0.5, &knock);
            let sum: f64 = all.iter().map(|s| f64::from(s.abs())).sum();
            let middle: f64 =
                all.iter().enumerate().map(|(i, s)| i as f64 * f64::from(s.abs())).sum();
            let off = middle / sum - 144_000.0 / speed;
            assert!(off.abs() < 600.0, "{speed}: {off} samples off");
        }
    }
}
