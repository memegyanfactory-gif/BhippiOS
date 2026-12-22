//! What the pet has learned about its user (docs/pets-plan.md LP3): how
//! often they pat it, whether they pat it after a finished task, whether
//! they play with it, and which petting reactions earn another click.
//! Saved in Bhippi's settings as JSON and given back at start.

use serde::{Deserialize, Serialize};

/// How many petting reactions there are (`Engine::pet_reaction`).
pub const PET_MOVES: usize = 10;

/// Seconds after a finished task in which a pat counts as "for the task".
pub const PAT_AFTER_DONE_SECS: f64 = 30.;

/// Seconds after a petting reaction in which another click means "liked".
pub const LIKED_SECS: f64 = 4.;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bond {
    /// Clicks on the pet.
    pub pats: u32,
    /// Drags, throws and double clicks.
    pub plays: u32,
    /// Finished tasks it celebrated.
    pub dones: u32,
    /// Of those, how many got a pat soon after.
    pub pats_after_done: u32,
    /// How much each petting reaction is liked (1 = neutral).
    pub liked: Vec<f32>,
    /// 0..1: grows with pats and play, fades without them.
    pub affection: f32,
}

impl Default for Bond {
    fn default() -> Self {
        Self {
            pats: 0,
            plays: 0,
            dones: 0,
            pats_after_done: 0,
            liked: vec![1.; PET_MOVES],
            affection: 0.3,
        }
    }
}

impl Bond {
    /// Reads saved JSON; anything broken starts fresh.
    pub fn parse(json: &str) -> Self {
        let mut b: Self = serde_json::from_str(json).unwrap_or_default();
        b.liked.resize(PET_MOVES, 1.);
        for w in &mut b.liked {
            *w = if w.is_finite() { w.clamp(0.2, 4.) } else { 1. };
        }
        b.affection = if b.affection.is_finite() { b.affection.clamp(0., 1.) } else { 0.3 };
        b
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn pat(&mut self) {
        self.pats = self.pats.saturating_add(1);
        self.affection = (self.affection + 0.02).min(1.);
    }

    pub fn play(&mut self) {
        self.plays = self.plays.saturating_add(1);
        self.affection = (self.affection + 0.01).min(1.);
    }

    pub fn done(&mut self) {
        self.dones = self.dones.saturating_add(1);
    }

    pub fn pat_after_done(&mut self) {
        self.pats_after_done = self.pats_after_done.saturating_add(1).min(self.dones);
        self.affection = (self.affection + 0.05).min(1.);
    }

    /// Reaction `i` got another click soon after: show it more.
    pub fn liked(&mut self, i: usize) {
        if let Some(w) = self.liked.get_mut(i) {
            *w = (*w + 0.3).min(4.);
        }
    }

    /// Reaction `i` was let be: drift back towards neutral.
    pub fn shrugged(&mut self, i: usize) {
        if let Some(w) = self.liked.get_mut(i) {
            *w = (*w * 0.95 + 0.05).max(0.2);
        }
    }

    /// Affection fades slowly while nobody pats it (`mins` of being ignored).
    pub fn fade(&mut self, mins: f32) {
        self.affection = (self.affection - 0.002 * mins).max(0.);
    }

    /// The user usually pats it after a task (seen at least 3 tasks).
    pub fn expects_pat(&self) -> bool {
        self.dones >= 3 && self.pats_after_done * 2 >= self.dones
    }

    /// The user never pats it after tasks: keep celebrations short.
    pub fn task_pats_ignored(&self) -> bool {
        self.dones >= 5 && self.pats_after_done * 5 < self.dones
    }

    /// The user plays with it (drags, throws) a fair amount.
    pub fn playful(&self) -> bool {
        self.plays >= 5 && self.plays * 3 >= self.pats.max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_learns_and_survives_a_round_trip() {
        let mut b = Bond::default();
        assert!(!b.expects_pat() && !b.task_pats_ignored() && !b.playful());
        for _ in 0..4 {
            b.done();
            b.pat_after_done();
        }
        assert!(b.expects_pat());
        for _ in 0..6 {
            b.play();
        }
        b.pat();
        assert!(b.playful());
        b.liked(3);
        b.liked(3);
        assert!(b.liked[3] > 1.5);
        b.shrugged(3);
        assert!(b.liked[3] < 1.6);
        let back = Bond::parse(&b.to_json());
        assert_eq!(back, b);
    }

    #[test]
    fn broken_or_odd_saves_are_made_safe() {
        assert_eq!(Bond::parse("not json"), Bond::default());
        let b = Bond::parse(r#"{"liked":[99,-3],"affection":7}"#);
        assert_eq!(b.liked.len(), PET_MOVES);
        assert_eq!(b.liked[0], 4.);
        assert_eq!(b.liked[1], 0.2);
        assert_eq!(b.affection, 1.);
    }

    #[test]
    fn ignored_tasks_are_noticed() {
        let mut b = Bond::default();
        for _ in 0..6 {
            b.done();
        }
        assert!(b.task_pats_ignored());
        assert!(!b.expects_pat());
        b.fade(1000.);
        assert_eq!(b.affection, 0.);
    }
}
