//! The launch splash: on a cold start, a card in the middle of where Bhippi
//! will open. A mouse cursor comes in from off the screen and draws it like a
//! selection; it opens, and in it small white lights run round a loop
//! ([`art`]) over a git branch with a dot for every step of the start-up
//! ([`steps`], reported through [`boot`]), which fills up as they finish.
//!
//! It runs on a thread of its own with a window of its own ([`window`]),
//! from the first moments of `main`: before the database is opened and
//! before GPUI exists. So it is up in a fraction of a second, and whatever
//! the start-up is busy with, on whatever thread, it keeps moving and says
//! what is being waited for. It makes the start-up wait for nothing: the app
//! window is made hidden (cloaked by DWM, but drawing), and once it is drawn
//! the loop's holes open onto it and you fly through into the app
//! ([`timeline`]).
//!
//! Everything is drawn live on the CPU ([`card`]) by a few threads
//! ([`team`]); there are no pictures to load and no GPU work is added. Only
//! Windows has the window so far; elsewhere the app opens without a splash.

#[cfg_attr(not(windows), allow(dead_code))]
mod art;
pub mod boot;
#[cfg_attr(not(windows), allow(dead_code))]
mod card;
#[cfg_attr(not(windows), allow(dead_code))]
mod cursor;
#[cfg_attr(not(windows), allow(dead_code))]
mod pace;
#[cfg_attr(not(windows), allow(dead_code))]
mod paint;
#[cfg_attr(not(windows), allow(dead_code))]
mod stage;
pub mod steps;
#[cfg_attr(not(windows), allow(dead_code))]
mod team;
#[cfg_attr(not(windows), allow(dead_code))]
mod text;
#[cfg_attr(not(windows), allow(dead_code))]
mod timeline;
mod win;
#[cfg(windows)]
mod window;

use std::path::{Path, PathBuf};

use gpui::{App, AppContext as _};

use win::DevRect;
pub use win::cloak;

use self::steps::StepId;

/// What the splash must know before the database is open: whether it is
/// turned on and where the app window was. Kept in a small file of its own
/// beside the database.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Place {
    on: bool,
    /// The app window on the screen, in device pixels.
    window: Option<DevRect>,
}

fn place_file(data_dir: &Path) -> PathBuf {
    data_dir.join("splash-place.txt")
}

impl Place {
    /// `"on 100 80 1360 860"`, `"off"`.
    fn parse(text: &str) -> Self {
        let mut parts = text.split_whitespace();
        let on = parts.next() != Some("off");
        let numbers: Vec<i32> = parts.map_while(|p| p.parse().ok()).collect();
        let window = match numbers[..] {
            [x, y, w, h] if w > 0 && h > 0 => Some(DevRect { x, y, w, h }),
            _ => None,
        };
        Self { on, window }
    }

    fn text(self) -> String {
        let on = if self.on { "on" } else { "off" };
        match self.window {
            Some(DevRect { x, y, w, h }) => format!("{on} {x} {y} {w} {h}"),
            None => on.to_string(),
        }
    }
}

/// Remembers, for the next start, whether the splash is on and where the
/// app window `hwnd` is (kept as it was while the window is minimised).
pub fn remember(data_dir: &Path, on: bool, hwnd: Option<isize>) {
    let file = place_file(data_dir);
    let before = std::fs::read_to_string(&file).unwrap_or_default();
    let window = hwnd.and_then(win::visible_rect).or(Place::parse(&before).window);
    let text = Place { on, window }.text();
    if text != before {
        let _ = std::fs::write(file, text);
    }
}

/// An open splash.
pub struct Splash {
    #[cfg(windows)]
    thread: std::thread::JoinHandle<()>,
}

impl Splash {
    /// The start-up failed (its step was reported with [`boot::fail`]):
    /// waits until the message has been up long enough or was clicked away.
    pub fn show_failure(self) {
        #[cfg(windows)]
        let _ = self.thread.join();
    }
}

/// Opens the splash, unless it was turned off (Settings › General › Launch
/// animation). Returns at once; the window comes up from its own thread.
pub fn open(data_dir: &Path) -> Option<Splash> {
    let place = Place::parse(&std::fs::read_to_string(place_file(data_dir)).unwrap_or_default());
    if !place.on {
        return None;
    }
    boot::listen(false);
    start(place.window)
}

#[cfg(windows)]
fn start(around: Option<DevRect>) -> Option<Splash> {
    let spawned = std::thread::Builder::new().name("splash".into()).spawn(move || {
        if let Err(why) = window::run(around) {
            crate::diagnostics::log(&format!("the launch splash could not open: {why}"));
        }
        // Gone, however it went: nobody waits for it any more, and an app
        // window it never let out comes out now.
        let left = boot::snapshot().app;
        boot::end();
        if let Some((hwnd, _)) = left.filter(|_| !boot::was_shown()) {
            win::cloak(hwnd, false);
            boot::shown();
        }
    });
    match spawned {
        Ok(thread) => Some(Splash { thread }),
        Err(_) => {
            boot::end();
            None
        }
    }
}

#[cfg(not(windows))]
fn start(_around: Option<DevRect>) -> Option<Splash> {
    boot::end();
    None
}

/// The smoke run's `splash`: the splash over the (already open) app window,
/// with a start-up played to it, `slow` to see a step being explained.
pub fn demo(hwnd: isize, agents: String, projects: usize, slow: bool, cx: &mut App) {
    boot::listen(true);
    let Some(rect) = win::visible_rect(hwnd) else { return boot::end() };
    if start(Some(rect)).is_none() {
        return;
    }
    cloak(hwnd, true);
    cx.background_spawn(async move {
        let wait = |ms: u64| std::thread::sleep(std::time::Duration::from_millis(ms));
        let quick = [
            (StepId::Data, 60, String::new()),
            (StepId::Sessions, 40, String::new()),
            (StepId::Window, 260, String::new()),
            (StepId::Server, 70, String::new()),
            (StepId::Projects, 120, format!("{projects} loaded")),
        ];
        for (step, ms, note) in quick {
            boot::begin(step);
            wait(if slow && step == StepId::Projects { 6000 } else { ms });
            boot::done(step, &note);
        }
        boot::begin(StepId::Agents);
        boot::begin(StepId::Panels);
        wait(320);
        boot::done(StepId::Agents, &agents);
        wait(120);
        boot::done(StepId::Panels, "");
        if boot::app_ready(hwnd).is_none() {
            cloak(hwnd, false);
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_place_is_read_back_as_written() {
        let at = Some(DevRect { x: -1200, y: 40, w: 1360, h: 860 });
        for place in [
            Place { on: true, window: at },
            Place { on: false, window: at },
            Place { on: true, window: None },
        ] {
            assert_eq!(Place::parse(&place.text()), place);
        }
        // Nothing saved yet, or junk: on, in the middle of the main display.
        for text in ["", "on 1 2 3", "on a b c d", "on 0 0 0 0", "??"] {
            assert_eq!(Place::parse(text), Place { on: true, window: None }, "{text:?}");
        }
    }

    #[test]
    fn turning_it_off_is_remembered_with_the_place() {
        let dir = std::env::temp_dir().join(format!("bhippi-splash-place-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(place_file(&dir), "on 10 20 1360 860").unwrap();
        remember(&dir, false, None);
        assert_eq!(std::fs::read_to_string(place_file(&dir)).unwrap(), "off 10 20 1360 860");
        assert!(open(&dir).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
