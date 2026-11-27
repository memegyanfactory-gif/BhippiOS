//! The pet (Settings › Pet): its saved settings, where Bhippi's panels are
//! (measured as they are drawn) and the picker's animated tiles.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

use bhippi_core::SharedStore;
use bhippi_pets::{Personality, PetSettings, Rect, Roam};
use gpui::{IntoElement, RenderImage, Styled, canvas};

pub const SHOW_KEY: &str = "pet.show";
pub const PET_KEY: &str = "pet.id";
pub const ROAM_KEY: &str = "pet.roam";
pub const SIZE_KEY: &str = "pet.size";
pub const REACTS_KEY: &str = "pet.reacts";
pub const PERSONALITY_KEY: &str = "pet.personality";

/// The measured rect of the right card column.
pub const SIDE_KEY: &str = "side";

/// The measured rect of a chat panel.
pub fn chat_key(chat_id: &str) -> String {
    format!("chat:{chat_id}")
}

/// The measured rect of a tool panel (by `PaneTab::key`).
pub fn panel_key(kind: &str) -> String {
    format!("panel:{kind}")
}

/// The sizes Settings › Pet offers, in percent.
pub const SIZES: [u32; 5] = [50, 75, 100, 150, 200];

/// Whether the pet is shown, and how.
pub fn load(store: &SharedStore) -> (bool, PetSettings) {
    use crate::prefs::get;
    let show = get(store, SHOW_KEY).as_deref() == Some("on");
    let defaults = PetSettings::default();
    let settings = PetSettings {
        pet: get(store, PET_KEY).filter(|p| !p.is_empty()).unwrap_or(defaults.pet),
        roam: get(store, ROAM_KEY).map_or(Roam::App, |r| Roam::parse(&r)),
        size_pct: get(store, SIZE_KEY)
            .and_then(|s| s.parse().ok())
            .map_or(100, |s: u32| s.clamp(50, 200)),
        reacts: get(store, REACTS_KEY).as_deref() != Some("off"),
        personality: get(store, PERSONALITY_KEY).and_then(|p| Personality::parse(&p)),
    };
    (show, settings)
}

pub fn save(store: &SharedStore, show: bool, s: &PetSettings) {
    use crate::prefs::set;
    let _ = set(store, SHOW_KEY, if show { "on" } else { "off" });
    let _ = set(store, PET_KEY, &s.pet);
    let _ = set(store, ROAM_KEY, s.roam.as_str());
    let _ = set(store, SIZE_KEY, &s.size_pct.to_string());
    let _ = set(store, REACTS_KEY, if s.reacts { "on" } else { "off" });
    let _ = set(store, PERSONALITY_KEY, s.personality.map_or("", |p| p.as_str()));
}

/// Set while the pet is being started, cleared once it answered. Still set
/// at the next launch means that start never finished.
const STARTING_KEY: &str = "pet.starting";

pub fn mark_starting(store: &SharedStore) {
    let _ = crate::prefs::set(store, STARTING_KEY, "1");
}

pub fn clear_starting(store: &SharedStore) {
    let _ = crate::prefs::set(store, STARTING_KEY, "");
}

pub fn start_was_interrupted(store: &SharedStore) -> bool {
    crate::prefs::get(store, STARTING_KEY).as_deref() == Some("1")
}

thread_local! {
    /// Panels measured while drawing: key → (rect in physical client
    /// pixels, frame it was drawn in).
    static RECTS: RefCell<HashMap<String, (Rect, u64)>> = RefCell::new(HashMap::new());
    static FRAME: Cell<u64> = const { Cell::new(0) };
}

/// A new frame starts (called by the shell before its children draw).
pub fn begin_frame() -> u64 {
    FRAME.with(|f| {
        f.set(f.get() + 1);
        f.get()
    })
}

/// An invisible layer over a panel that records where it is on screen.
/// The parent must be `relative()`.
pub fn track(key: impl Into<String>) -> impl IntoElement {
    let key = key.into();
    canvas(
        move |bounds, window, _| {
            let s = window.scale_factor();
            let rect = Rect::new(
                f32::from(bounds.origin.x) * s,
                f32::from(bounds.origin.y) * s,
                f32::from(bounds.size.width) * s,
                f32::from(bounds.size.height) * s,
            );
            let frame = FRAME.with(Cell::get);
            RECTS.with(|r| r.borrow_mut().insert(key, (rect, frame)));
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Where panel `key` was drawn in the last two frames.
pub fn rect(key: &str) -> Option<Rect> {
    let frame = FRAME.with(Cell::get);
    RECTS.with(|r| r.borrow().get(key).filter(|(_, f)| *f + 1 >= frame).map(|(rect, _)| *rect))
}

/// A pet's idle loop as an animated image for the picker, its pixels
/// enlarged 4× so they stay crisp when shown.
pub fn idle_tile(pet: &bhippi_pets::Pet) -> Option<Arc<RenderImage>> {
    let (frames, fps) = bhippi_pets::library::idle_frames(pet);
    let k = 4;
    let delay = image::Delay::from_numer_denom_ms(1000, fps.round().max(1.) as u32);
    let out: Vec<image::Frame> = frames
        .iter()
        .filter_map(|f| {
            let (w, h) = (f.w * k, f.h * k);
            let rgba = f.to_rgba();
            let mut bgra = vec![0u8; (w * h * 4) as usize];
            for y in 0..h {
                for x in 0..w {
                    let src = (((y / k) * f.w + x / k) * 4) as usize;
                    let dst = ((y * w + x) * 4) as usize;
                    bgra[dst] = rgba[src + 2];
                    bgra[dst + 1] = rgba[src + 1];
                    bgra[dst + 2] = rgba[src];
                    bgra[dst + 3] = rgba[src + 3];
                }
            }
            let buffer = image::RgbaImage::from_raw(w, h, bgra)?;
            Some(image::Frame::from_parts(buffer, 0, 0, delay))
        })
        .collect();
    (!out.is_empty()).then(|| Arc::new(RenderImage::new(out)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip() {
        let store = std::sync::Arc::new(std::sync::Mutex::new(
            bhippi_store::Store::open_in_memory().unwrap(),
        ));
        let (show, s) = load(&store);
        assert!(!show, "off by default");
        assert_eq!(s, PetSettings::default());
        let wanted = PetSettings {
            pet: "fox".into(),
            roam: Roam::Screen,
            size_pct: 150,
            reacts: false,
            personality: Some(Personality::Lazy),
        };
        save(&store, true, &wanted);
        assert_eq!(load(&store), (true, wanted));
    }

    #[test]
    fn tiles_animate_every_builtin_pet() {
        for info in bhippi_pets::library::builtin() {
            let pet = bhippi_pets::library::load(&info.id, None).unwrap();
            let tile = idle_tile(&pet).unwrap();
            assert!(tile.frame_count() >= 1, "{}", info.id);
        }
    }
}
