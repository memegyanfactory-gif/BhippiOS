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
/// What the pet learned about the user (`bhippi_pets::Bond` as JSON).
pub const BOND_KEY: &str = "pet.bond";

/// The measured rect of the right card column.
pub const SIDE_KEY: &str = "side";
/// The measured rect of the Settings sheet.
pub const SETTINGS_KEY: &str = "settings";

/// The measured rect of a chat panel.
pub fn chat_key(chat_id: &str) -> String {
    format!("chat:{chat_id}")
}

/// The measured rect of a tool panel (by `PaneTab::key`).
pub fn panel_key(kind: &str) -> String {
    format!("panel:{kind}")
}

/// The most ledges one chat gives the pet.
const MAX_LEDGES: usize = 10;

/// What a chat view marked (messages, cards, the composer) as ledges for
/// the pet, kept to the part inside the chat's panel (pets plan SP4).
pub fn ledges(
    chat_id: &str,
    panel: Rect,
    marks: Vec<(String, bhippi_ui::pet_marks::Mark)>,
) -> Vec<bhippi_pets::Panel> {
    marks
        .into_iter()
        .filter_map(|(what, [x, y, w, h])| {
            let r = Rect::new(x.round(), y.round(), w.round(), h.round()).intersect(&panel)?;
            // Its top edge must be inside the panel, not cut off above.
            (r.y > panel.y + 2. && r.w >= 24.).then(|| bhippi_pets::Panel {
                key: format!("{}{chat_id}:{what}", bhippi_pets::LEDGE_PREFIX),
                rect: r,
                chat: None,
                focused: false,
            })
        })
        .take(MAX_LEDGES)
        .collect()
}

fn one_line(text: &str, max: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= max {
        return line;
    }
    let cut: String = line.chars().take(max.saturating_sub(1)).collect();
    format!("{}…", cut.trim_end())
}

/// What the pet says when the workspace has news (pets plan SP3). `title`
/// is "Chat · Project".
pub fn news_line(kind: crate::notify::NotifyKind, title: &str, body: &str) -> String {
    use crate::notify::NotifyKind;
    let name = title.split(" · ").next().unwrap_or(title);
    match kind {
        NotifyKind::Approval => format!("{name} needs you!"),
        NotifyKind::UpdateReady => "A new Bhippi is ready to install.".into(),
        NotifyKind::ChatDone if body.starts_with(name) => one_line(body, 110),
        NotifyKind::ChatDone => format!("{name} is done: {}", one_line(body, 100)),
    }
}

/// What the pet says when clicked: who is working, who needs the user.
pub fn summary(chats: &[(String, bhippi_protocol::ChatStatus)]) -> String {
    use bhippi_protocol::ChatStatus as S;
    let names = |want: &[S]| -> Vec<&str> {
        chats.iter().filter(|(_, s)| want.contains(s)).map(|(n, _)| n.as_str()).collect()
    };
    let list = |n: &[&str]| match n {
        [] => String::new(),
        [one] => (*one).to_string(),
        [a, b] => format!("{a} and {b}"),
        [a, b, rest @ ..] => format!("{a}, {b} and {} more", rest.len()),
    };
    let (working, waiting, failed) =
        (names(&[S::Running, S::Queued]), names(&[S::Waiting]), names(&[S::Error]));
    let mut parts = Vec::new();
    if !waiting.is_empty() {
        let verb = if waiting.len() == 1 { "needs" } else { "need" };
        parts.push(format!("{} {verb} you.", list(&waiting)));
    }
    if !working.is_empty() {
        let verb = if working.len() == 1 { "is" } else { "are" };
        parts.push(format!("{} {verb} working.", list(&working)));
    }
    if !failed.is_empty() {
        parts.push(format!("{} hit an error.", list(&failed)));
    }
    if parts.is_empty() {
        return match chats.len() {
            0 => "No chats yet. Start one and I'll keep an eye on it!".into(),
            1 => "All quiet: 1 chat resting.".into(),
            n => format!("All quiet: {n} chats resting."),
        };
    }
    parts.join(" ")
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

/// What the pet learned about the user, as saved.
pub fn load_bond(store: &SharedStore) -> bhippi_pets::Bond {
    crate::prefs::get(store, BOND_KEY).map(|j| bhippi_pets::Bond::parse(&j)).unwrap_or_default()
}

pub fn save_bond(store: &SharedStore, bond: &bhippi_pets::Bond) {
    let _ = crate::prefs::set(store, BOND_KEY, &bond.to_json());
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
    /// The frame the workspace last drew itself in. It is a cached view:
    /// while it is not drawn again its panels keep their last rects.
    static WORKSPACE_FRAME: Cell<u64> = const { Cell::new(0) };
    /// What was measured in the last frame that finished painting.
    static PAINTED: RefCell<Vec<(String, [i32; 4])>> = const { RefCell::new(Vec::new()) };
}

/// Called after everything painted: whether this frame's measured panels
/// differ from the last frame's (a panel moved, appeared or went away).
/// The pet reads them while the next frame renders, so a change asks for
/// one more frame; when nothing moves this is false and costs nothing.
pub fn layout_moved(extra: &[(String, [f32; 4])]) -> bool {
    let round = |r: [f32; 4]| r.map(|v| v.round() as i32);
    let mut now: Vec<(String, [i32; 4])> = RECTS.with(|r| {
        r.borrow()
            .iter()
            .filter(|(k, (_, f))| fresh(k, *f))
            .map(|(k, (rect, _))| (k.clone(), round([rect.x, rect.y, rect.w, rect.h])))
            .collect()
    });
    now.extend(extra.iter().map(|(k, r)| (k.clone(), round(*r))));
    now.sort();
    PAINTED.with(|p| {
        let mut p = p.borrow_mut();
        let moved = *p != now;
        *p = now;
        moved
    })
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
    RECTS.with(|r| r.borrow().get(key).filter(|(_, f)| fresh(key, *f)).map(|(rect, _)| *rect))
}

/// The workspace is drawing itself this frame (not replayed from cache).
pub fn workspace_drawn() {
    WORKSPACE_FRAME.with(|w| w.set(FRAME.with(Cell::get)));
}

/// Whether a rect measured in frame `f` still holds: Settings is drawn by
/// the shell every frame it shows; the workspace's panels hold until the
/// workspace draws again, which drops the ones it no longer has.
fn fresh(key: &str, f: u64) -> bool {
    let frame = FRAME.with(Cell::get);
    if key == SETTINGS_KEY { f + 1 >= frame } else { f >= WORKSPACE_FRAME.with(Cell::get) }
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

    fn measured(key: &str, x: f32) {
        let frame = FRAME.with(Cell::get);
        RECTS.with(|r| r.borrow_mut().insert(key.into(), (Rect::new(x, 0., 100., 100.), frame)));
    }

    /// The pet hears about every layout change, and nothing when nothing
    /// moved, even while the workspace is replayed from its cache.
    #[test]
    fn layout_changes_reach_the_pet_and_cached_panels_hold() {
        // Two chats side by side.
        begin_frame();
        workspace_drawn();
        measured("chat:a", 0.);
        measured("chat:b", 500.);
        assert!(layout_moved(&[]));
        // Shell-only frames (the workspace cached): same layout, no extra frame.
        for _ in 0..3 {
            begin_frame();
            assert!(rect("chat:a").is_some() && rect("chat:b").is_some());
            assert!(!layout_moved(&[]));
        }
        // Chat b made full size: the workspace draws only chat a, wider.
        begin_frame();
        workspace_drawn();
        RECTS.with(|r| r.borrow_mut().get_mut("chat:a").unwrap().0.w = 1000.);
        measured("chat:a", 0.);
        assert!(layout_moved(&[]), "a change asks for one more frame");
        begin_frame();
        assert!(rect("chat:b").is_none(), "the hidden chat is gone");
        assert_eq!(rect("chat:a").map(|r| r.w), Some(100.));
        assert!(!layout_moved(&[]));
        // Settings opens: drawn by the shell each frame, gone when closed.
        measured(SETTINGS_KEY, 0.);
        assert!(layout_moved(&[]));
        begin_frame();
        assert!(rect(SETTINGS_KEY).is_some());
        begin_frame();
        assert!(rect(SETTINGS_KEY).is_none());
        // A message mark moving (a scroll) counts too.
        let row = |y: f32| vec![("1:row0".to_string(), [0., y, 10., 10.])];
        assert!(layout_moved(&row(10.)));
        assert!(!layout_moved(&row(10.)));
        assert!(layout_moved(&row(30.)));
    }

    #[test]
    fn the_bond_is_saved_and_read_back() {
        let store = std::sync::Arc::new(std::sync::Mutex::new(
            bhippi_store::Store::open_in_memory().unwrap(),
        ));
        assert_eq!(load_bond(&store), bhippi_pets::Bond::default());
        let mut bond = bhippi_pets::Bond::default();
        bond.pat();
        bond.liked(2);
        save_bond(&store, &bond);
        assert_eq!(load_bond(&store), bond);
    }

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
    fn the_pet_sums_up_the_chats_and_reports_news() {
        use bhippi_protocol::ChatStatus as S;
        let chats = [
            ("Mars".to_string(), S::Running),
            ("Venus".to_string(), S::Running),
            ("Saturn".to_string(), S::Waiting),
            ("Earth".to_string(), S::Idle),
        ];
        assert_eq!(summary(&chats), "Saturn needs you. Mars and Venus are working.");
        assert_eq!(summary(&chats[3..]), "All quiet: 1 chat resting.");
        assert!(summary(&[]).starts_with("No chats yet"));
        use crate::notify::NotifyKind as K;
        assert_eq!(news_line(K::Approval, "Saturn · Shop", ""), "Saturn needs you!");
        assert_eq!(
            news_line(K::ChatDone, "Mars · Shop", "Fixed the login redirect."),
            "Mars is done: Fixed the login redirect."
        );
        assert_eq!(
            news_line(K::ChatDone, "Mars · Shop", "Mars stopped with an error."),
            "Mars stopped with an error."
        );
    }

    #[test]
    fn ledges_stay_inside_their_chat_panel() {
        let panel = Rect::new(100., 100., 400., 600.);
        let marks = vec![
            ("row1".to_string(), [110., 50., 300., 80.]), // its top is cut off above
            ("row2".to_string(), [110., 200., 300., 60.]),
            ("composer".to_string(), [110., 640., 380., 90.]), // runs past the bottom
        ];
        let ledges = ledges("c1", panel, marks);
        let keys: Vec<&str> = ledges.iter().map(|l| l.key.as_str()).collect();
        assert_eq!(keys, ["ledge:c1:row2", "ledge:c1:composer"]);
        assert_eq!(ledges[1].rect.bottom(), 700.);
        assert!(ledges.iter().all(|l| l.chat.is_none()));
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
