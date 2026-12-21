//! Bhippi's pets: pixel-art companions that walk on Bhippi's panels, react
//! to its chats and can be picked up and dropped.
//!
//! # Sprite format
//!
//! A pet is a folder (built in under `assets/pets/<id>/`, or imported into
//! the data dir's `pets/`) with a `pet.json` and one horizontal PNG strip
//! per animation, pixel art at 1× facing right:
//!
//! ```json
//! { "id": "fox", "name": "Fox", "kind": "animal", "personality": "playful",
//!   "size": [32, 32], "anchor": [16, 31], "facing": "right",
//!   "animations": { "idle": { "file": "idle.png", "frames": 6, "fps": 8, "loop": true,
//!                             "anchor": [16, 31], "motion": "none" } },
//!   "signature": ["pounce"],
//!   "effects": { "fire_breath": { "type": "projectile", "file": "fx_fire_breath.png",
//!       "frames": 4, "fps": 12, "loop": true, "size": [16, 16], "anchor": [8, 8],
//!       "tile": false, "anim": "fire", "at_frame": 3, "origin": [27, 15],
//!       "speed": 90, "range": 60, "count": 3, "gravity": false } } }
//! ```
//!
//! - `personality`: calm, playful, proud, lazy or hyper.
//! - `anchor`: the feet point (pixel) of a frame; an animation may override
//!   it (`[16, 0]` hangs from the top).
//! - `motion` (optional, per animation): `none`, `dash` (fast along the
//!   ground), `leap` (thrown in an arc) or `fly`.
//! - Missing animations fall back (run → walk, sleep → sit → idle, …).
//! - Effects: `type` is `line` (a web line from the pet to a panel corner,
//!   drawn in the strip's colour), `beam` (tiled ahead), `projectile`,
//!   `spawn` (minions walking along the panel), `portal` (`portal_open`,
//!   `portal`, `portal_close` strips; the pet comes out of a second
//!   portal elsewhere), `shake` (the panel under the pet jolts in the
//!   overlay only), `puff` (played once) or `attach` (follows the pet while
//!   its animation plays: jets, scan beams). Without a `type` it is guessed
//!   from the name; without `anim` the effect plays with the animation
//!   whose name it shares a word with (else the first signature move).
//!   `origin` is where it starts in the pet's frame; `speed`/`range` are in
//!   sprite pixels.

pub mod anim;
pub mod behaviour;
pub mod bond;
pub mod carry;
pub mod engine;
pub mod library;
pub mod manifest;
pub mod moves;
#[cfg(windows)]
pub mod overlay;
pub mod physics;
pub mod render;
pub mod speech;
pub mod sprite;
pub mod surface;

pub use bond::Bond;
pub use engine::{ChatState, Engine, LEDGE_PREFIX, PET_MOVE_NAMES, Reaction, Tuning};
pub use library::PetInfo;
pub use manifest::{Manifest, Personality};
pub use sprite::{Image, Pet};
pub use surface::{Layout, Panel, Rect, Side, Wall};

/// Where the pet may go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Roam {
    /// Inside Bhippi's window.
    #[default]
    App,
    /// Every monitor.
    Screen,
}

impl Roam {
    pub fn parse(text: &str) -> Self {
        if text.eq_ignore_ascii_case("screen") { Self::Screen } else { Self::App }
    }
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::App => "app",
            Self::Screen => "screen",
        }
    }
}

/// The user's pet settings.
#[derive(Debug, Clone, PartialEq)]
pub struct PetSettings {
    pub pet: String,
    pub roam: Roam,
    /// 50–200.
    pub size_pct: u32,
    pub reacts: bool,
    /// Overrides the pet's own personality.
    pub personality: Option<Personality>,
}

impl Default for PetSettings {
    fn default() -> Self {
        Self {
            pet: "shiba".into(),
            roam: Roam::App,
            size_pct: 100,
            reacts: true,
            personality: None,
        }
    }
}

/// Screen pixels per sprite pixel: 2 at 100 % size and 96 DPI, whole
/// numbers only so the pixel art stays crisp.
pub fn pixel_scale(dpi_scale: f32, size_pct: u32) -> f32 {
    (2. * dpi_scale.max(0.5) * size_pct.clamp(50, 200) as f32 / 100.).round().max(1.)
}

/// What the app hears from the pet.
#[derive(Debug, Clone, PartialEq)]
pub enum PetEvent {
    /// "Hide pet" from its menu.
    Hide,
    /// "Change pet…" or "Settings…" from its menu.
    OpenSettings,
    /// A click on the pet: the app may answer with what is going on.
    Clicked,
    /// What it learned about the user changed: the app saves it.
    Bond(Bond),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_in_whole_pixels() {
        assert_eq!(pixel_scale(1., 100), 2.);
        assert_eq!(pixel_scale(1., 50), 1.);
        assert_eq!(pixel_scale(1.5, 100), 3.);
        assert_eq!(pixel_scale(1., 200), 4.);
        assert_eq!(pixel_scale(1., 10), 1.);
        assert_eq!(Roam::parse("screen"), Roam::Screen);
        assert_eq!(Roam::parse("x"), Roam::App);
    }
}
