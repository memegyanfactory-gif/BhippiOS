//! Being petted, and learning from it (docs/pets-plan.md LP2–LP4).
//!
//! A click picks one of [`PET_MOVES`] reactions, weighted by what the user
//! has liked before and never the same twice running. Quick clicks build a
//! streak: the third makes it overjoyed, the seventh dizzy. Everything the
//! user does with it updates its [`Bond`], which the app saves.

use super::*;
use crate::bond::{Bond, LIKED_SECS, PAT_AFTER_DONE_SECS, PET_MOVES};

/// Clicks closer than this together are one streak.
const STREAK_GAP: f64 = 1.2;
/// A streak this long: overjoyed.
const OVERJOYED_AT: usize = 3;
/// A streak this long: dizzy.
const DIZZY_AT: usize = 7;

/// The petting reactions' names (for tests and the plan).
pub const PET_MOVE_NAMES: [&str; PET_MOVES] = [
    "purr",
    "hop-heart",
    "backflip",
    "twirl",
    "double-hop",
    "shy",
    "zoomies",
    "surprised",
    "three-hearts",
    "show-off",
];

impl Engine {
    /// What it has learned about the user.
    pub fn bond(&self) -> &Bond {
        &self.bond
    }

    /// The saved bond, given back at start.
    pub fn set_bond(&mut self, bond: Bond) {
        self.bond = bond;
        self.bond_dirty = false;
    }

    /// The bond, when it changed since last asked (for saving).
    pub fn take_bond(&mut self) -> Option<Bond> {
        std::mem::take(&mut self.bond_dirty).then(|| self.bond.clone())
    }

    /// The last petting reaction played, by name.
    pub fn last_pet_move(&self) -> Option<&'static str> {
        self.last_pet_move.map(|(i, _)| PET_MOVE_NAMES[i])
    }

    /// A click, as it happens (the reaction itself may wait for a landing).
    pub(super) fn note_click(&mut self) {
        let now = self.time;
        if self.clicks.back().is_some_and(|&t| now - t > STREAK_GAP) {
            self.clicks.clear();
        }
        self.clicks.push_back(now);
        if self.clicks.len() > 16 {
            self.clicks.pop_front();
        }
        // Another click soon after a reaction: the user liked it.
        if let Some((i, at)) = self.last_pet_move
            && now - at < LIKED_SECS
            && self.clicks.len() < OVERJOYED_AT
        {
            self.bond.liked(i);
        }
        self.bond.pat();
        if self.last_done_at.is_some_and(|t| now - t < PAT_AFTER_DONE_SECS) {
            self.bond.pat_after_done();
            self.last_done_at = None;
            self.pat_for_task = true;
        }
        self.last_touch = now;
        self.bond_dirty = true;
    }

    /// Dragged, thrown or double-clicked: play.
    pub(super) fn note_play(&mut self) {
        self.bond.play();
        self.last_touch = self.time;
        self.bond_dirty = true;
    }

    /// A finished task it celebrates.
    pub(super) fn note_done(&mut self) {
        self.bond.done();
        self.last_done_at = Some(self.time);
        self.bond_dirty = true;
    }

    /// Affection fades a little for each minute nobody touches it.
    pub(super) fn fade_bond(&mut self) {
        if self.time - self.last_touch >= 60. {
            self.last_touch = self.time;
            self.bond.fade(1.);
        }
    }

    /// Plans the reaction to being petted.
    pub(super) fn petted(&mut self) {
        let streak = self.clicks.len();
        if std::mem::take(&mut self.pat_for_task) {
            return self.proud();
        }
        if streak >= DIZZY_AT {
            self.clicks.clear();
            return self.dizzy();
        }
        if streak == OVERJOYED_AT {
            return self.overjoyed();
        }
        // The last one was let be: show it a little less.
        if let Some((i, at)) = self.last_pet_move
            && self.time - at >= LIKED_SECS
        {
            self.bond.shrugged(i);
        }
        let i = self.pick_pet_move();
        self.last_pet_move = Some((i, self.time));
        self.pet_move(i);
    }

    /// A weighted pick of the reactions, never the last one again.
    fn pick_pet_move(&mut self) -> usize {
        let last = self.last_pet_move.map(|(i, _)| i);
        let weights: Vec<f32> = (0..PET_MOVES)
            .map(|i| if Some(i) == last { 0. } else { self.bond.liked[i].max(0.05) })
            .collect();
        let total: f32 = weights.iter().sum();
        let mut roll = self.rng.f() * total;
        for (i, w) in weights.iter().enumerate() {
            if roll < *w {
                return i;
            }
            roll -= w;
        }
        (last.unwrap_or(0) + 1) % PET_MOVES
    }

    fn pet_move(&mut self, i: usize) {
        let (w, h) = (self.width(), self.height());
        let x = self.body.pos.x;
        let toward = self.cursor.map_or(x + if self.facing_right { 1. } else { -1. }, |c| c.x);
        let away = x - (toward - x).signum() * w;
        let ahead = if self.facing_right { 1. } else { -1. };
        let p = &mut self.plan;
        match i {
            // Purr: sits and looks up at the hand, hearts either side.
            0 => {
                p.push_back(Step::Bubble(Glyph::Heart));
                p.push_back(Step::Sit { secs: 1.4, watch: Some(toward) });
                p.push_back(Step::Bubble(Glyph::Heart));
            }
            1 => {
                p.push_back(Step::Bubble(Glyph::Heart));
                p.push_back(Step::Hop);
                p.push_back(Step::Perform { anim: "happy".into(), loops: 1 });
            }
            // A backflip where it stands.
            2 => {
                p.push_back(Step::Bubble(Glyph::Sparkle));
                p.push_back(Step::Leap {
                    dx: 0.,
                    apex: h * 1.1,
                    anim: None,
                    spin: -ahead * TAU,
                    land: None,
                    arc: false,
                });
            }
            // A twirl a little ahead.
            3 => {
                p.push_back(Step::Leap {
                    dx: ahead * w * 0.6,
                    apex: h * 0.5,
                    anim: None,
                    spin: ahead * TAU,
                    land: None,
                    arc: false,
                });
                p.push_back(Step::Bubble(Glyph::Heart));
            }
            4 => {
                p.push_back(Step::Hop);
                p.push_back(Step::Hop);
                p.push_back(Step::Bubble(Glyph::Sparkle));
            }
            // Shy: looks away, sweats, then peeks back with a heart.
            5 => {
                p.push_back(Step::Face(away));
                p.push_back(Step::Bubble(Glyph::Sweat));
                p.push_back(Step::Idle { secs: 0.8 });
                p.push_back(Step::Face(toward));
                p.push_back(Step::Bubble(Glyph::Heart));
            }
            // Zoomies: a dash out and back.
            6 => {
                p.push_back(Step::Bubble(Glyph::Exclaim));
                p.push_back(Step::Walk { x: x + ahead * w * 3., run: true });
                p.push_back(Step::Walk { x: x - ahead * w, run: true });
                p.push_back(Step::Face(toward));
            }
            7 => {
                p.push_back(Step::Bubble(Glyph::Exclaim));
                p.push_back(Step::Perform { anim: "alert".into(), loops: 1 });
                p.push_back(Step::Hop);
            }
            8 => {
                for _ in 0..3 {
                    p.push_back(Step::Bubble(Glyph::Heart));
                    p.push_back(Step::Idle { secs: 0.35 });
                }
                p.push_back(Step::Perform { anim: "happy".into(), loops: 1 });
            }
            _ => {
                p.push_back(Step::Bubble(Glyph::Sparkle));
                if self.pet.manifest.signature.is_empty() {
                    self.plan.push_back(Step::Perform { anim: "happy".into(), loops: 2 });
                } else {
                    self.plan.push_back(Step::Signature);
                }
            }
        }
    }

    /// Three quick pats: sparkles, a flip and hearts.
    fn overjoyed(&mut self) {
        let h = self.height();
        let ahead = if self.facing_right { 1. } else { -1. };
        self.plan.push_back(Step::Bubble(Glyph::Sparkle));
        self.plan.push_back(Step::Leap {
            dx: 0.,
            apex: h * 1.4,
            anim: None,
            spin: -ahead * TAU,
            land: None,
            arc: false,
        });
        self.plan.push_back(Step::Bubble(Glyph::Heart));
        self.plan.push_back(Step::Hop);
        self.plan.push_back(Step::Bubble(Glyph::Heart));
    }

    /// Far too many pats: it gets dizzy and sits it out.
    fn dizzy(&mut self) {
        self.plan.push_back(Step::Bubble(Glyph::Sweat));
        self.plan.push_back(Step::Perform { anim: "sad".into(), loops: 1 });
        self.plan.push_back(Step::Bubble(Glyph::Dots));
        self.plan.push_back(Step::Sit { secs: 2., watch: None });
    }

    /// Patted for a finished task: a proud check and a happy hop.
    fn proud(&mut self) {
        self.plan.push_back(Step::Bubble(Glyph::Check));
        self.plan.push_back(Step::Hop);
        self.plan.push_back(Step::Bubble(Glyph::Heart));
        self.plan.push_back(Step::Perform { anim: "happy".into(), loops: 2 });
    }

    /// The celebration for a finished task, shaped by what the user does
    /// after one: short when they never pat, waiting for a pat when they do.
    pub(super) fn celebrate(&mut self) {
        self.note_done();
        self.plan.push_back(Step::Bubble(Glyph::Check));
        if self.bond.task_pats_ignored() {
            self.plan.push_back(Step::Hop);
            return;
        }
        self.plan.push_back(Step::Hop);
        self.plan.push_back(Step::Bubble(Glyph::Sparkle));
        self.plan.push_back(Step::Hop);
        self.plan.push_back(Step::Bubble(Glyph::Heart));
        if let Some(anim) = self.reaction_anim("done") {
            self.plan.push_back(Step::Perform { anim, loops: 2 });
        } else if self.rng.chance(0.4) && !self.pet.manifest.signature.is_empty() {
            self.plan.push_back(Step::Signature);
        } else {
            self.plan.push_back(Step::Perform { anim: "happy".into(), loops: 2 });
        }
        if self.bond.expects_pat() {
            // It knows a pat usually comes: it waits for one, looking up.
            let watch = self.cursor.map(|c| c.x);
            self.plan.push_back(Step::Bubble(Glyph::Heart));
            self.plan.push_back(Step::Sit { secs: 6., watch });
        }
    }

    /// Idle and fond of the user: now and then a heart while it watches.
    pub(super) fn fond_moment(&mut self) -> bool {
        if self.bond.affection < 0.7 || !self.rng.chance(0.15) {
            return false;
        }
        let watch = self.cursor.map(|c| c.x);
        self.plan.push_back(Step::Bubble(Glyph::Heart));
        self.plan.push_back(Step::Sit { secs: 2., watch });
        self.next_step();
        true
    }

    /// How likely an idle moment becomes a hop along the chat's messages.
    pub(super) fn tour_chance(&self) -> f32 {
        if self.bond.playful() { LEDGE_TOUR_CHANCE * 1.5 } else { LEDGE_TOUR_CHANCE }
    }
}
