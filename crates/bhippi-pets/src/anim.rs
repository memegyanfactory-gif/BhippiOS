//! Plays an animation: which frame shows after how long, looping or once,
//! and which frames were entered on each step (effects fire on frames).

#[derive(Debug, Clone, PartialEq)]
pub struct Player {
    pub name: String,
    pub frames: u32,
    pub fps: f32,
    pub looping: bool,
    /// Seconds since it started.
    pub t: f32,
    pub frame: u32,
    /// Whole loops played.
    pub loops: u32,
    /// A one-shot animation reached its end (it holds the last frame).
    pub done: bool,
    /// Plays faster (above 1) or slower.
    pub rate: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimEvent {
    /// This frame started showing.
    Frame(u32),
    /// A looping animation went round once more.
    Looped,
    /// A one-shot animation ended.
    Finished,
}

impl Player {
    pub fn new(name: &str, frames: u32, fps: f32, looping: bool) -> Self {
        Self {
            name: name.to_string(),
            frames: frames.max(1),
            fps: if fps > 0. { fps } else { 8. },
            looping,
            t: 0.,
            frame: 0,
            loops: 0,
            done: false,
            rate: 1.,
        }
    }

    /// Seconds one pass takes.
    pub fn duration(&self) -> f32 {
        self.frames as f32 / self.fps
    }

    /// Seconds until the shown frame changes (`None` when it never will).
    pub fn until_next_frame(&self) -> Option<f32> {
        if self.done || (self.frames == 1 && !self.looping) {
            return None;
        }
        if self.frames == 1 {
            return None;
        }
        let step = 1. / self.fps;
        let next = (self.t / step).floor() + 1.;
        Some((next * step - self.t).max(0.001))
    }

    /// Moves time on by `dt` seconds (scaled by `speed`) and lists what happened.
    pub fn advance(&mut self, dt: f32) -> Vec<AnimEvent> {
        let mut events = Vec::new();
        if self.done || dt <= 0. {
            return events;
        }
        let before = (self.t * self.fps).floor() as u64;
        self.t += dt * self.rate.clamp(0.1, 4.);
        let after = (self.t * self.fps).floor() as u64;
        for step in before + 1..=after {
            if self.looping {
                let frame = (step % self.frames as u64) as u32;
                if frame == 0 {
                    self.loops += 1;
                    events.push(AnimEvent::Looped);
                }
                events.push(AnimEvent::Frame(frame));
                self.frame = frame;
            } else if step >= self.frames as u64 {
                self.frame = self.frames - 1;
                self.done = true;
                events.push(AnimEvent::Finished);
                break;
            } else {
                self.frame = step as u32;
                events.push(AnimEvent::Frame(self.frame));
            }
        }
        // Long stalls: no need to report every skipped loop.
        events.truncate(64);
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_follow_fps() {
        let mut p = Player::new("walk", 4, 10., true);
        assert_eq!(p.frame, 0);
        assert_eq!(p.advance(0.05), []);
        assert_eq!(p.advance(0.06), [AnimEvent::Frame(1)]);
        assert_eq!(p.advance(0.2), [AnimEvent::Frame(2), AnimEvent::Frame(3)]);
        assert_eq!(p.advance(0.1), [AnimEvent::Looped, AnimEvent::Frame(0)]);
        assert_eq!(p.loops, 1);
        assert!(!p.done);
    }

    #[test]
    fn one_shots_finish_and_hold() {
        let mut p = Player::new("jump", 3, 10., false);
        let events = p.advance(1.0);
        assert_eq!(events, [AnimEvent::Frame(1), AnimEvent::Frame(2), AnimEvent::Finished]);
        assert!(p.done);
        assert_eq!(p.frame, 2);
        assert_eq!(p.advance(1.0), []);
        assert_eq!(p.until_next_frame(), None);
        assert!((Player::new("x", 4, 8., false).duration() - 0.5).abs() < 1e-6);
    }

    #[test]
    fn next_frame_time() {
        let mut p = Player::new("idle", 4, 4., true);
        assert!((p.until_next_frame().unwrap() - 0.25).abs() < 1e-4);
        p.advance(0.2);
        assert!((p.until_next_frame().unwrap() - 0.05).abs() < 1e-4);
        assert_eq!(Player::new("still", 1, 4., true).until_next_frame(), None);
    }
}
