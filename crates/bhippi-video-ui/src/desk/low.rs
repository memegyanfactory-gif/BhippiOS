//! How high the timeline is, and when it goes away: by its button, or by
//! itself in a pane so low that the picture would get no room. What somebody
//! does by hand wins.

use std::time::Instant;

use bhippi_ui::motion::ease_out_cubic;

/// It never gets lower than this.
const LEAST: f32 = 190.;
/// The picture and the bar under it keep so much.
const OTHERS: f32 = 200.;
/// So long it slides in or out, in seconds.
const SLIDES: f32 = 0.26;

#[derive(Default)]
pub(super) struct Low {
    /// How high somebody made it.
    set: Option<f32>,
    /// Somebody has shown or hidden it.
    by_hand: Option<bool>,
    /// There is no room for it by itself.
    tight: bool,
    /// As it was when it was laid out last.
    shown: Option<bool>,
    /// It slides from this part of its height, since then.
    slide: Option<(f32, Instant)>,
    /// While its edge is pulled: where the mouse was, and how high it was.
    pub pull: Option<[f32; 2]>,
}

/// How it lies in the pane.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Laid {
    pub high: f32,
    /// So much of it is seen, from 0 to 1.
    pub part: f32,
    /// It is on its way.
    pub moves: bool,
}

/// How high it is as long as nobody pulls its edge.
fn usual(pane: f32) -> f32 {
    (pane * 0.44).round().clamp(230., 372.)
}

/// A little play between the two, so that nothing flickers while a window is
/// pulled.
fn is_tight(was: bool, [w, h]: [f32; 2]) -> bool {
    let [least_w, least_h] = if was { [336., 492.] } else { [320., 466.] };
    w < least_w || h < least_h
}

impl Low {
    pub fn is_shown(&self) -> bool {
        self.by_hand.unwrap_or(!self.tight)
    }

    /// It is away because there is no room, not because somebody wanted it.
    pub fn is_by_itself(&self) -> bool {
        self.by_hand.is_none()
    }

    /// By hand. What it does by itself anyway needs no remembering.
    pub fn show(&mut self, on: bool) {
        self.by_hand = Some(on).filter(|on| *on == self.tight);
    }

    /// Something happens in it that is to be seen.
    pub fn need(&mut self) {
        if !self.is_shown() {
            self.show(true);
        }
    }

    /// Its edge is pulled to here. `pane`: how high the pane is.
    pub fn pulled(&mut self, y: f32, pane: f32) {
        if let Some([from, high]) = self.pull {
            self.set = Some(clamp(high + from - y, pane));
        }
    }

    /// As high as it is by itself.
    pub fn even(&mut self) {
        self.set = None;
    }

    /// What is kept from one start of the app to the next.
    pub fn kept(&self) -> (Option<f32>, Option<bool>) {
        (self.set, self.by_hand)
    }

    pub fn keep(&mut self, (set, by_hand): (Option<f32>, Option<bool>)) {
        (self.set, self.by_hand) = (set, by_hand);
    }

    fn part(&mut self) -> f32 {
        let goal = if self.shown == Some(true) { 1. } else { 0. };
        let Some((from, since)) = self.slide else { return goal };
        let t = since.elapsed().as_secs_f32() / SLIDES;
        if t >= 1. {
            self.slide = None;
            return goal;
        }
        from + (goal - from) * ease_out_cubic(t)
    }

    /// Lays it out in a pane of this size.
    pub fn lay(&mut self, pane: [f32; 2], motion: bool) -> Laid {
        self.tight = is_tight(self.tight, pane);
        let on = self.is_shown();
        if self.shown != Some(on) {
            let from = self.part();
            self.slide = (motion && self.shown.is_some()).then(|| (from, Instant::now()));
            self.shown = Some(on);
        }
        let high = self.set.map_or_else(|| usual(pane[1]), |set| clamp(set, pane[1]));
        Laid { high, part: self.part(), moves: self.slide.is_some() }
    }
}

fn clamp(high: f32, pane: f32) -> f32 {
    high.clamp(LEAST, (pane - OTHERS).max(LEAST))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(low: &mut Low, pane: [f32; 2]) -> f32 {
        low.lay(pane, false).part
    }

    #[test]
    fn it_goes_away_by_itself_when_there_is_no_room() {
        let mut low = Low::default();
        assert_eq!(part(&mut low, [800., 700.]), 1.);
        assert_eq!(part(&mut low, [800., 465.]), 0.);
        assert!(low.is_by_itself());
        // It comes back only when there is a little more.
        assert_eq!(part(&mut low, [800., 480.]), 0.);
        assert_eq!(part(&mut low, [800., 492.]), 1.);
        assert_eq!(part(&mut low, [310., 900.]), 0.);
    }

    #[test]
    fn what_somebody_wants_wins() {
        let mut low = Low::default();
        low.lay([800., 700.], false);
        low.show(false);
        assert_eq!(part(&mut low, [800., 700.]), 0.);
        assert!(!low.is_by_itself());
        // Shown again it is as it would be by itself.
        low.show(true);
        assert!(low.is_by_itself());
        assert_eq!(part(&mut low, [800., 400.]), 0.);
        low.need();
        assert_eq!(part(&mut low, [800., 400.]), 1.);
        assert_eq!(low.kept(), (None, Some(true)));
    }

    #[test]
    fn its_height_leaves_room_for_the_picture() {
        let mut low = Low::default();
        assert_eq!(low.lay([800., 700.], false).high, 308.);
        assert_eq!(low.lay([800., 400.], false).high, 230.);
        assert_eq!(low.lay([800., 2_000.], false).high, 372.);
        low.pull = Some([500., 308.]);
        low.pulled(400., 700.);
        assert_eq!(low.lay([800., 700.], false).high, 408.);
        low.pulled(0., 700.);
        assert_eq!(low.lay([800., 700.], false).high, 500.);
        low.pulled(900., 700.);
        assert_eq!(low.lay([800., 700.], false).high, LEAST);
        low.even();
        assert_eq!(low.lay([800., 700.], false).high, 308.);
    }

    #[test]
    fn it_slides_only_when_things_may_move() {
        let mut low = Low::default();
        // The first time it is simply there.
        assert_eq!(low.lay([800., 700.], true), Laid { high: 308., part: 1., moves: false });
        low.show(false);
        let laid = low.lay([800., 700.], true);
        assert!(laid.moves && laid.part > 0.9, "{laid:?}");
        low.slide = Some((1., Instant::now() - std::time::Duration::from_secs(1)));
        assert_eq!(low.lay([800., 700.], true), Laid { high: 308., part: 0., moves: false });
        low.show(true);
        assert_eq!(low.lay([800., 700.], false), Laid { high: 308., part: 1., moves: false });
    }
}
