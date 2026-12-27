//! Something that comes in and goes away again, softly.

use std::time::Instant;

use bhippi_ui::motion::ease_out_cubic;

/// Whether it is there, and how far it has come.
#[derive(Default)]
pub(crate) struct Comes {
    /// As it was asked last.
    on: Option<bool>,
    /// It is on its way from this part of it, since then.
    slide: Option<(f32, Instant)>,
}

impl Comes {
    /// So much of it is seen now, from 0 to 1. It takes `long` seconds. The
    /// first time it is simply there, or not.
    pub fn part(&mut self, on: bool, long: f32, motion: bool) -> f32 {
        if self.on != Some(on) {
            let from = self.now(long);
            self.slide = (motion && self.on.is_some()).then(|| (from, Instant::now()));
            self.on = Some(on);
        }
        self.now(long)
    }

    fn now(&mut self, long: f32) -> f32 {
        let goal = if self.on == Some(true) { 1. } else { 0. };
        let Some((from, since)) = self.slide else { return goal };
        let t = since.elapsed().as_secs_f32() / long;
        if t >= 1. {
            self.slide = None;
            return goal;
        }
        from + (goal - from) * ease_out_cubic(t)
    }

    /// It is on its way.
    pub fn moves(&self) -> bool {
        self.slide.is_some()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn it_slides_only_when_things_may_move() {
        let mut c = Comes::default();
        assert_eq!((c.part(true, 0.2, true), c.moves()), (1., false));
        let part = c.part(false, 0.2, true);
        assert!(part > 0.9 && c.moves(), "{part}");
        c.slide = Some((1., Instant::now() - Duration::from_secs(1)));
        assert_eq!((c.part(false, 0.2, true), c.moves()), (0., false));
        assert_eq!((c.part(true, 0.2, false), c.moves()), (1., false));
    }

    #[test]
    fn it_turns_round_where_it_is() {
        let mut c = Comes::default();
        c.part(false, 0.2, true);
        c.part(true, 0.2, true);
        c.slide = Some((0., Instant::now() - Duration::from_millis(60)));
        let half = c.part(true, 0.2, true);
        assert!((0.5..0.8).contains(&half), "{half}");
        let back = c.part(false, 0.2, true);
        assert!((back - half).abs() < 0.1, "{half} {back}");
    }
}
