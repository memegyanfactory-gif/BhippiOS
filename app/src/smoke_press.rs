//! Presses every button: after the smoke run has put a screen up, each
//! thing that listens for the mouse is pressed once, menus and dialogs it
//! opens included, until nothing is left. `tools/press/press.py` starts one
//! run per screen, watches for crashes and hangs, and collects the results.
//!
//! - `BHIPPI_PRESS`: the log, one JSON line per event, kept between runs;
//!   what it says was pressed is not pressed again.
//! - `BHIPPI_PRESS_SECS`: how long to press for (default 90).
//! - `BHIPPI_PRESS_TYPE`: also type and send in whatever a press focused.

use std::collections::{HashMap, HashSet};
use std::io::Write as _;
use std::time::{Duration, Instant};

use gpui::{
    AnyWindowHandle, AppContext as _, AsyncApp, Bounds, Keystroke, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point, ScrollDelta,
    ScrollWheelEvent, TouchPhase, point, px,
};
use serde_json::{Value, json};

/// At most this many alike (rows of one list) are pressed.
const ALIKE: usize = 8;
/// What ends or empties a screen is pressed last.
const LAST: [&str; 14] = [
    "delete", "archive", "remove", "close", "quit", "clear", "reset", "trash", "discard",
    "sign-out", "minimi", "maximi", "stop", "hide",
];

struct Target {
    window: AnyWindowHandle,
    at: Point<Pixels>,
    bounds: Bounds<Pixels>,
    key: String,
    alike: String,
    clicks: bool,
}

struct Log {
    file: std::fs::File,
    done: HashSet<String>,
    alike: HashMap<String, usize>,
    /// Kinds of buttons the right button was tried on.
    right: HashSet<String>,
    /// What was on screen only after another was pressed.
    parent: HashMap<String, String>,
}

impl Log {
    fn open(path: &str) -> std::io::Result<Self> {
        let old = std::fs::read_to_string(path).unwrap_or_default();
        let file = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
        let mut log = Self {
            file,
            done: HashSet::new(),
            alike: HashMap::new(),
            right: HashSet::new(),
            parent: HashMap::new(),
        };
        for v in old.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
            let key = v["key"].as_str().unwrap_or_default().to_string();
            match v["e"].as_str() {
                Some("press") => log.pressed(&key),
                Some("undo") => {
                    log.done.remove(&key);
                }
                Some("right") => {
                    log.right.insert(alike(&key));
                }
                Some("seen") => {
                    log.parent.insert(key, v["by"].as_str().unwrap_or_default().to_string());
                }
                _ => {}
            }
        }
        // Pressed on enough other screens already.
        if let Ok(skip) = std::env::var("BHIPPI_PRESS_SKIP") {
            for line in std::fs::read_to_string(skip).unwrap_or_default().lines() {
                match line.strip_prefix("R ") {
                    Some(key) => log.right.insert(alike(key)),
                    None => log.done.insert(line.to_string()),
                };
            }
        }
        Ok(log)
    }

    fn write(&mut self, v: Value) {
        let _ = writeln!(self.file, "{v}");
    }

    fn pressed(&mut self, key: &str) {
        if self.done.insert(key.to_string()) {
            *self.alike.entry(alike(key)).or_default() += 1;
        }
    }

    fn wanted(&self, t: &Target) -> bool {
        !self.done.contains(&t.key) && self.alike.get(&t.alike).copied().unwrap_or(0) < ALIKE
    }
}

/// A name that is the same in the next run: no entity numbers or ids.
fn stable(name: &str) -> String {
    let name = regex::Regex::new(r"view-\d+").unwrap().replace_all(name, "view");
    let name =
        regex::Regex::new(r"[0-9a-fA-F]{8}[0-9a-fA-F-]{8,}").unwrap().replace_all(&name, "ID");
    let name = regex::Regex::new(r"\d{6,}").unwrap().replace_all(&name, "N");
    name.replace('\\', "/")
}

fn alike(key: &str) -> String {
    let (id, place) = key.rsplit_once('@').unwrap_or((key, ""));
    let id = regex::Regex::new(r"\d+").unwrap().replace_all(id, "#");
    format!("{id}@{place}")
}

fn targets(cx: &mut AsyncApp) -> Vec<Target> {
    let mut out = Vec::new();
    for window in cx.update(|cx| cx.windows()).unwrap_or_default() {
        let Ok(found) = cx.update_window(window, |_, w, _| w.press_targets()) else { continue };
        for (at, bounds, name, clicks, _) in found {
            let key = stable(&name);
            let alike = alike(&key);
            out.push(Target { window, at, bounds, key, alike, clicks });
        }
    }
    // The same id twice on one screen: told apart by their order.
    let mut n = HashMap::<String, usize>::new();
    for t in &mut out {
        let i = n.entry(t.key.clone()).or_default();
        *i += 1;
        if *i > 1 {
            t.key = format!("{}~{i}", t.key);
        }
    }
    out
}

fn send(window: AnyWindowHandle, input: PlatformInput, cx: &mut AsyncApp) -> bool {
    cx.update_window(window, |_, w, cx| {
        w.dispatch_event(input, cx);
    })
    .is_ok()
}

async fn pause(ms: u64, cx: &mut AsyncApp) {
    cx.background_executor().timer(Duration::from_millis(ms)).await;
}

async fn click(t: &Target, button: MouseButton, cx: &mut AsyncApp) {
    let (position, modifiers) = (t.at, Modifiers::default());
    let down = MouseDownEvent { button, position, modifiers, click_count: 1, first_mouse: false };
    let up = MouseUpEvent { button, position, modifiers, click_count: 1 };
    send(t.window, PlatformInput::MouseDown(down), cx);
    pause(30, cx).await;
    send(t.window, PlatformInput::MouseUp(up), cx);
}

async fn hover(window: AnyWindowHandle, position: Point<Pixels>, cx: &mut AsyncApp) {
    let e = MouseMoveEvent { position, pressed_button: None, modifiers: Modifiers::default() };
    send(window, PlatformInput::MouseMove(e), cx);
    pause(50, cx).await;
}

fn hwnd(window: AnyWindowHandle, cx: &mut AsyncApp) -> Option<isize> {
    cx.update_window(window, |_, w, _| crate::browser::window_hwnd(w)).ok()
}

/// How many pixels differ clearly.
fn changed(a: &(u32, u32, Vec<u8>), b: &(u32, u32, Vec<u8>)) -> usize {
    if (a.0, a.1) != (b.0, b.1) {
        return usize::MAX;
    }
    let far = |p: &[u8], q: &[u8]| (0..3).any(|i| p[i].abs_diff(q[i]) > 12);
    a.2.chunks_exact(4).zip(b.2.chunks_exact(4)).filter(|(p, q)| far(p, q)).count()
}

/// Keeps the test windows off the user's screen and out of their typing.
#[cfg(windows)]
fn stay_away(windows: &[isize]) {
    use std::sync::atomic::{AtomicIsize, Ordering};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, IsIconic, IsWindowVisible, SW_SHOWNOACTIVATE, SetForegroundWindow,
        ShowWindow,
    };
    static THEIRS: AtomicIsize = AtomicIsize::new(0);
    for h in windows {
        crate::splash::cloak(*h, true);
        // SAFETY: this process's own open windows.
        unsafe {
            if IsIconic(HWND(*h as _)).as_bool() || !IsWindowVisible(HWND(*h as _)).as_bool() {
                let _ = ShowWindow(HWND(*h as _), SW_SHOWNOACTIVATE);
            }
        }
    }
    // SAFETY: only asks for and sets the window in front.
    unsafe {
        let front = GetForegroundWindow().0 as isize;
        if !windows.contains(&front) {
            THEIRS.store(front, Ordering::Relaxed);
        } else if THEIRS.load(Ordering::Relaxed) != 0 {
            let _ = SetForegroundWindow(HWND(THEIRS.load(Ordering::Relaxed) as _));
        }
    }
}

#[cfg(not(windows))]
fn stay_away(_: &[isize]) {}

fn away(cx: &mut AsyncApp) {
    let all = cx.update(|cx| cx.windows()).unwrap_or_default();
    let all: Vec<isize> = all.into_iter().filter_map(|w| hwnd(w, cx)).collect();
    stay_away(&all);
}

pub async fn run(cx: &mut AsyncApp) {
    let Ok(path) = std::env::var("BHIPPI_PRESS") else { return };
    let mut log = match Log::open(&path) {
        Ok(log) => log,
        Err(e) => return println!("PRESS no log: {e}"),
    };
    let secs = std::env::var("BHIPPI_PRESS_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(90);
    let types = std::env::var_os("BHIPPI_PRESS_TYPE").is_some();
    let until = Instant::now() + Duration::from_secs(secs);
    away(cx);
    pause(1200, cx).await;

    let mut before: HashSet<String> = targets(cx).into_iter().map(|t| t.key).collect();
    let mut fresh: HashSet<String> = HashSet::new();
    let mut again = HashMap::<String, usize>::new();
    let (mut empty, mut presses) = (0, 0usize);
    log.write(json!({"e": "start", "targets": before.len()}));
    while Instant::now() < until {
        let now = targets(cx);
        // Newest first (the menu that just opened), what closes things last.
        let rank = |t: &&Target| {
            let id = t.key.to_lowercase();
            let id = id.split('@').next().unwrap_or_default();
            let last = LAST.iter().any(|w| id.contains(w));
            (!fresh.contains(&t.key), last)
        };
        let mut pick = now.iter().filter(|t| log.wanted(t)).min_by_key(rank);
        let mut replay = false;
        if pick.is_none() {
            // What leads to something not pressed yet, from an earlier press.
            let waiting: HashSet<&String> = log
                .parent
                .iter()
                .filter(|(k, _)| {
                    !log.done.contains(*k) && log.alike.get(&alike(k)).copied().unwrap_or(0) < ALIKE
                })
                .map(|(_, by)| by)
                .collect();
            pick = now
                .iter()
                .filter(|t| waiting.contains(&t.key) && again.get(&t.key).copied().unwrap_or(0) < 6)
                .min_by_key(|t| again.get(&t.key).copied().unwrap_or(0));
            replay = pick.is_some();
        }
        let Some(t) = pick else {
            // Nothing left here: out of any menu, then further down.
            empty += 1;
            if empty > 7 {
                break;
            }
            for window in cx.update(|cx| cx.windows()).unwrap_or_default() {
                if empty == 1 {
                    let _ = cx.update_window(window, |_, w, cx| {
                        w.dispatch_keystroke(Keystroke::parse("escape").unwrap(), cx);
                    });
                    continue;
                }
                let Ok(size) = cx.update_window(window, |_, w, _| w.viewport_size()) else {
                    continue;
                };
                for (x, y) in
                    [(0.1, 0.5), (0.35, 0.5), (0.6, 0.3), (0.6, 0.7), (0.9, 0.3), (0.9, 0.7)]
                {
                    let position = point(size.width * x, size.height * y);
                    hover(window, position, cx).await;
                    let e = ScrollWheelEvent {
                        position,
                        delta: ScrollDelta::Pixels(point(px(0.), px(-420.))),
                        modifiers: Modifiers::default(),
                        touch_phase: TouchPhase::Moved,
                    };
                    send(window, PlatformInput::ScrollWheel(e), cx);
                }
            }
            pause(250, cx).await;
            continue;
        };
        if !replay {
            empty = 0;
        }
        presses += 1;
        let b = t.bounds;
        log.write(
            json!({"e": if replay { "again" } else { "press" }, "key": t.key, "clicks": t.clicks,
            "at": [f32::from(t.at.x), f32::from(t.at.y)],
            "size": [f32::from(b.size.width), f32::from(b.size.height)]}),
        );
        *again.entry(t.key.clone()).or_default() += 1;
        log.pressed(&t.key);
        hover(t.window, t.at, cx).await;
        let h = hwnd(t.window, cx);
        let first =
            (!replay).then(|| h.and_then(|h| crate::smoke_drive::picture(h).ok())).flatten();
        // First the other button: menus hang on it (one crashed the app).
        if !replay && log.right.insert(t.alike.clone()) {
            log.write(json!({"e": "right", "key": t.key}));
            click(t, MouseButton::Right, cx).await;
            pause(160, cx).await;
            let now: HashSet<String> = targets(cx).into_iter().map(|t| t.key).collect();
            fresh = now.difference(&before).cloned().collect();
            if !fresh.is_empty() {
                // What it opened goes first; this one gets its press later.
                log.done.remove(&t.key);
                log.write(json!({"e": "undo", "key": t.key}));
                for key in &fresh {
                    if !log.done.contains(key) && !log.parent.contains_key(key) {
                        log.parent.insert(key.clone(), t.key.clone());
                        log.write(json!({"e": "seen", "key": key, "by": t.key}));
                    }
                }
                before = now;
                continue;
            }
        }
        let start = Instant::now();
        click(t, MouseButton::Left, cx).await;
        let took = start.elapsed().as_millis().saturating_sub(30);
        pause(if replay { 220 } else { 160 }, cx).await;
        away(cx);
        if types && !replay {
            for k in ["a", "space", "b", "enter"] {
                let _ = cx.update_window(t.window, |_, w, cx| {
                    w.dispatch_keystroke(Keystroke::parse(k).unwrap(), cx);
                });
            }
            pause(120, cx).await;
        }
        let after = targets(cx);
        let keys: HashSet<String> = after.iter().map(|t| t.key.clone()).collect();
        if !replay {
            let same = keys == before;
            let mut moved = None;
            if same && t.clicks {
                // A slower answer gets a moment more.
                pause(250, cx).await;
                let second = h.and_then(|h| crate::smoke_drive::picture(h).ok());
                moved = first.as_ref().zip(second.as_ref()).map(|(a, b)| changed(a, b));
            }
            log.write(json!({"e": "did", "key": t.key, "ms": took, "same": same, "moved": moved}));
        }
        fresh = keys.difference(&before).cloned().collect();
        for key in &fresh {
            if !log.done.contains(key) && !log.parent.contains_key(key) {
                log.parent.insert(key.clone(), t.key.clone());
                log.write(json!({"e": "seen", "key": key, "by": t.key}));
            }
        }
        before = keys;
    }
    let left = targets(cx).iter().filter(|t| log.wanted(t)).count();
    log.write(json!({"e": "end", "presses": presses, "left": left}));
}
