//! Scripted hands for test runs: steps, split by `;`, that are done in the
//! real window with its demo data, so what a plan asks to be tried by hand
//! can be tried again at any time.
//!
//! - `wait 500` (milliseconds), `wait game` (until what the [`Room`] calls so
//!   is there);
//! - `move x y`, `click x y`, `double x y`, `right x y`, `drag x y x2 y2`,
//!   `wheel x y dy` (window points, up is positive), each with `shift`, `ctrl`
//!   or `alt` after it if held; `press x y` and `release x y` for what
//!   happens in between;
//! - `key ctrl-z` (several split by spaces), `down x`, `up x`;
//! - `state name` prints `SMOKE_STATE name {json}`: what the [`Room`] says;
//! - `shot file.png` saves a picture of the window, and of the program's
//!   other windows as `file-2.png` on (Windows only).

use std::time::{Duration, Instant};

use gpui::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, KeyDownEvent, KeyUpEvent, Keystroke,
    Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput,
    Point, ScrollDelta, ScrollWheelEvent, TouchPhase, Window, point, px,
};

/// What the hands cannot know by themselves.
pub trait Room {
    /// Whether this is there by now. None: there is no such thing.
    fn there(&self, what: &str, cx: &mut AsyncApp) -> Option<bool>;

    /// How things are, as JSON, for `state`.
    fn state(&self, cx: &mut AsyncApp) -> String;
}

/// The window's number at the system; 0 when it has none.
pub fn window_hwnd(window: &Window) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(handle)) => handle.hwnd.get(),
        _ => 0,
    }
}

/// Lays a window behind all others. It goes on drawing there, and pictures of
/// it are taken as before: whoever works on this PC meanwhile is not disturbed.
pub fn behind(window: AnyWindowHandle, cx: &mut App) {
    #[cfg(windows)]
    if let Ok(hwnd) = window.update(cx, |_, window, _| window_hwnd(window)) {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            HWND_BOTTOM, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
        };
        // SAFETY: the window is this process's own, on this thread.
        let _ = unsafe {
            let how = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
            SetWindowPos(HWND(hwnd as _), Some(HWND_BOTTOM), 0, 0, 0, 0, how)
        };
    }
    #[cfg(not(windows))]
    let _ = (window, cx);
}

#[derive(Clone, Debug, PartialEq)]
enum Step {
    Wait(u64),
    WaitFor(String),
    Move(P, Modifiers),
    Click(P, MouseButton, usize, Modifiers),
    Drag(P, P, Modifiers),
    Wheel(P, f32, Modifiers),
    Press(P, Modifiers),
    Release(P, Modifiers),
    Key(Vec<Keystroke>),
    Down(Keystroke),
    Up(Keystroke),
    State(String),
    Shot(String),
}

type P = Point<Pixels>;

fn parse(text: &str) -> Result<Vec<Step>, String> {
    text.split(';').map(str::trim).filter(|s| !s.is_empty()).map(step).collect()
}

fn step(text: &str) -> Result<Step, String> {
    let bad = || format!("bad smoke step: {text}");
    let (verb, rest) = text.split_once(' ').unwrap_or((text, ""));
    let (mut n, mut m) = (Vec::new(), Modifiers::default());
    let count = match verb {
        "move" | "click" | "double" | "right" | "press" | "release" => 2,
        "wheel" => 3,
        "drag" => 4,
        _ => 0,
    };
    for word in rest.split_whitespace().filter(|_| count > 0) {
        match word {
            "shift" => m.shift = true,
            "ctrl" => m.control = true,
            "alt" => m.alt = true,
            _ => n.push(word.parse::<f32>().map_err(|_| bad())?),
        }
    }
    if n.len() != count {
        return Err(bad());
    }
    let at = |i: usize| point(px(n[i]), px(n[i + 1]));
    let key = |k: &str| Keystroke::parse(k).map_err(|_| bad());
    Ok(match verb {
        "wait" if rest.starts_with(|c: char| c.is_ascii_alphabetic()) => Step::WaitFor(rest.into()),
        "wait" => Step::Wait(rest.parse().map_err(|_| bad())?),
        "move" => Step::Move(at(0), m),
        "click" => Step::Click(at(0), MouseButton::Left, 1, m),
        "double" => Step::Click(at(0), MouseButton::Left, 2, m),
        "right" => Step::Click(at(0), MouseButton::Right, 1, m),
        "drag" => Step::Drag(at(0), at(2), m),
        "wheel" => Step::Wheel(at(0), n[2], m),
        "press" => Step::Press(at(0), m),
        "release" => Step::Release(at(0), m),
        "key" => Step::Key(rest.split_whitespace().map(key).collect::<Result<_, _>>()?),
        "down" => Step::Down(key(rest)?),
        "up" => Step::Up(key(rest)?),
        "state" => Step::State(rest.into()),
        "shot" if !rest.is_empty() => Step::Shot(rest.into()),
        _ => return Err(bad()),
    })
}

/// Does these steps. False when one could not be done; it says which.
pub async fn run(text: &str, window: AnyWindowHandle, room: &dyn Room, cx: &mut AsyncApp) -> bool {
    let steps = match parse(text) {
        Ok(steps) => steps,
        Err(why) => {
            println!("SMOKE_DO {why}");
            return false;
        }
    };
    let mut hands = Hands { window, room, held: None };
    #[cfg(windows)]
    if let Ok(hwnd) = cx.update_window(window, |_, window, _| window_hwnd(window)) {
        alone(hwnd);
    }
    for step in steps {
        if let Err(why) = hands.act(&step, cx).await {
            println!("SMOKE_DO {step:?}: {why}");
            return false;
        }
    }
    true
}

struct Hands<'a> {
    window: AnyWindowHandle,
    room: &'a dyn Room,
    held: Option<MouseButton>,
}

impl Hands<'_> {
    fn send(&self, input: PlatformInput, cx: &mut AsyncApp) -> Result<(), String> {
        // Not while the window is borrowed: the message is handled at once.
        let (hwnd, scale) = cx
            .update_window(self.window, |_, window, _| (window_hwnd(window), window.scale_factor()))
            .map_err(|e| e.to_string())?;
        post(hwnd, scale, &input)
    }

    async fn pause(&self, ms: u64, cx: &mut AsyncApp) {
        cx.background_executor().timer(Duration::from_millis(ms)).await;
    }

    async fn wait_for(&self, what: &str, cx: &mut AsyncApp) -> Result<(), String> {
        let start = Instant::now();
        while !self.room.there(what, cx).ok_or_else(|| format!("nothing is called {what}"))? {
            if start.elapsed() > Duration::from_secs(120) {
                return Err(format!("no {what} in two minutes: {}", self.room.state(cx)));
            }
            self.pause(100, cx).await;
        }
        self.pause(600, cx).await;
        Ok(())
    }

    async fn go(&self, position: P, modifiers: Modifiers, cx: &mut AsyncApp) -> Result<(), String> {
        let pressed_button = self.held;
        self.send(MouseMoveEvent { position, pressed_button, modifiers }.into_input(), cx)?;
        self.pause(40, cx).await;
        Ok(())
    }

    async fn down(
        &mut self,
        (position, button): (P, MouseButton),
        click_count: usize,
        modifiers: Modifiers,
        cx: &mut AsyncApp,
    ) -> Result<(), String> {
        self.go(position, modifiers, cx).await?;
        self.held = Some(button);
        let e = MouseDownEvent { button, position, modifiers, click_count, first_mouse: false };
        self.send(PlatformInput::MouseDown(e), cx)?;
        self.pause(60, cx).await;
        Ok(())
    }

    async fn lift(
        &mut self,
        position: P,
        click_count: usize,
        modifiers: Modifiers,
        cx: &mut AsyncApp,
    ) -> Result<(), String> {
        let button = self.held.take().unwrap_or(MouseButton::Left);
        let e = MouseUpEvent { button, position, modifiers, click_count };
        self.send(PlatformInput::MouseUp(e), cx)?;
        self.pause(60, cx).await;
        Ok(())
    }

    async fn act(&mut self, step: &Step, cx: &mut AsyncApp) -> Result<(), String> {
        match step {
            Step::Wait(ms) => self.pause(*ms, cx).await,
            Step::WaitFor(what) => self.wait_for(what, cx).await?,
            Step::Move(at, m) => self.go(*at, *m, cx).await?,
            Step::Click(at, button, count, m) => {
                for n in 1..=*count {
                    self.down((*at, *button), n, *m, cx).await?;
                    self.lift(*at, n, *m, cx).await?;
                }
                self.pause(300, cx).await;
            }
            Step::Drag(from, to, m) => {
                self.down((*from, MouseButton::Left), 1, *m, cx).await?;
                // What lies under the pointer is asked of the player.
                self.pause(200, cx).await;
                for i in 1..=12 {
                    let along = |a: Pixels, b: Pixels| a + (b - a) * (i as f32 / 12.);
                    self.go(point(along(from.x, to.x), along(from.y, to.y)), *m, cx).await?;
                }
                self.pause(300, cx).await;
                self.lift(*to, 1, *m, cx).await?;
                self.pause(400, cx).await;
            }
            Step::Wheel(at, by, modifiers) => {
                self.go(*at, *modifiers, cx).await?;
                let delta = ScrollDelta::Lines(point(0., *by));
                let e = ScrollWheelEvent {
                    position: *at,
                    delta,
                    modifiers: *modifiers,
                    touch_phase: TouchPhase::Moved,
                };
                self.send(PlatformInput::ScrollWheel(e), cx)?;
                self.pause(60, cx).await;
            }
            Step::Press(at, m) => self.down((*at, MouseButton::Left), 1, *m, cx).await?,
            Step::Release(at, m) => self.lift(*at, 1, *m, cx).await?,
            Step::Key(keys) => {
                for key in keys {
                    let key = key.clone();
                    cx.update_window(self.window, |_, window, cx| {
                        window.dispatch_keystroke(key, cx);
                    })
                    .map_err(|e| e.to_string())?;
                    self.pause(120, cx).await;
                }
                self.pause(300, cx).await;
            }
            Step::Down(k) => {
                let e = KeyDownEvent { keystroke: k.clone(), is_held: false };
                self.send(PlatformInput::KeyDown(e), cx)?;
            }
            Step::Up(k) => {
                self.send(PlatformInput::KeyUp(KeyUpEvent { keystroke: k.clone() }), cx)?;
            }
            Step::State(name) => println!("SMOKE_STATE {name} {}", self.room.state(cx)),
            Step::Shot(file) => {
                let hwnd = cx
                    .update_window(self.window, |_, window, _| window_hwnd(window))
                    .map_err(|e| e.to_string())?;
                let file = std::path::Path::new(file);
                shot(hwnd, file)?;
                // The program's other windows as `file-2.png` on.
                let others = cx.update(|cx| cx.windows()).unwrap_or_default();
                let others =
                    others.into_iter().filter(|w| w.window_id() != self.window.window_id());
                for (i, w) in others.enumerate() {
                    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
                    let name = file.with_file_name(format!("{stem}-{}.png", i + 2));
                    if let Ok(h) = cx.update_window(w, |_, w, _| window_hwnd(w)) {
                        let _ = shot(h, &name);
                    }
                }
            }
        }
        Ok(())
    }
}

trait IntoInput {
    fn into_input(self) -> PlatformInput;
}

impl IntoInput for MouseMoveEvent {
    fn into_input(self) -> PlatformInput {
        PlatformInput::MouseMove(self)
    }
}

#[cfg(windows)]
thread_local! {
    /// While one of our own messages is under way.
    static OURS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// From now on the window hears only our hands: a real mouse that lies over
/// it would take the pointer away between two steps. One that was opened
/// without the focus does as if it had it, and the keyboard stays where the
/// user has it.
#[cfg(windows)]
fn alone(hwnd: isize) {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_ACTIVATE};
    type Answer = unsafe extern "system" fn(isize, u32, usize, isize, usize, usize) -> isize;
    #[link(name = "comctl32")]
    unsafe extern "system" {
        fn SetWindowSubclass(hwnd: isize, f: Answer, id: usize, data: usize) -> i32;
        fn DefSubclassProc(hwnd: isize, message: u32, word: usize, long: isize) -> isize;
    }
    unsafe extern "system" fn only_ours(
        hwnd: isize,
        message: u32,
        word: usize,
        long: isize,
        _: usize,
        _: usize,
    ) -> isize {
        // Mouse moves, buttons and wheels, also on the frame, and the leaving;
        // and keys: somebody may be typing something else on this PC.
        let mouse = matches!(message, 0x00a0..=0x00ad | 0x0200..=0x020e | 0x02a0..=0x02a3);
        let keys = matches!(message, 0x0100..=0x0109);
        if (mouse || keys) && !OURS.get() {
            return 0;
        }
        // SAFETY: what the system gave is handed on as it came.
        unsafe { DefSubclassProc(hwnd, message, word, long) }
    }
    // SAFETY: the window is this process's own, on this thread, and the
    // function lives as long as the program.
    unsafe {
        SetWindowSubclass(hwnd, only_ours, 1, 0);
        SendMessageW(HWND(hwnd as _), WM_ACTIVATE, Some(WPARAM(1)), Some(LPARAM(0)));
    }
}

/// Gives the window the message the system would send for this input.
#[cfg(windows)]
fn post(hwnd: isize, scale: f32, input: &PlatformInput) -> Result<(), String> {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        SendMessageW, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN,
        WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_RBUTTONUP,
    };
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetKeyboardState(keys: *mut u8) -> i32;
        fn SetKeyboardState(keys: *const u8) -> i32;
        fn ClientToScreen(hwnd: isize, at: *mut [i32; 2]) -> i32;
    }
    const SHIFT: usize = 0x10;
    const CTRL: usize = 0x11;
    const ALT: usize = 0x12;

    let at = |p: &P| {
        let part = |v: Pixels| (f32::from(v) * scale).round() as i16 as u16 as isize;
        LPARAM(part(p.x) | (part(p.y) << 16))
    };
    let held = |b: Option<MouseButton>| match b {
        Some(MouseButton::Left) => 1,
        Some(MouseButton::Right) => 2,
        Some(MouseButton::Middle) => 16,
        _ => 0,
    };
    let key = |k: &Keystroke| match k.key.as_str() {
        "space" => Ok(0x20),
        c if c.len() == 1 && c.as_bytes()[0].is_ascii_alphanumeric() => {
            Ok(usize::from(c.as_bytes()[0].to_ascii_uppercase()))
        }
        other => Err(format!("`{other}` cannot be held; use a letter, a digit or space")),
    };
    let (message, word, long, mods) = match input {
        PlatformInput::MouseMove(e) => {
            (WM_MOUSEMOVE, held(e.pressed_button), at(&e.position), e.modifiers)
        }
        PlatformInput::MouseDown(e) => {
            let m = match e.button {
                MouseButton::Right => WM_RBUTTONDOWN,
                MouseButton::Middle => WM_MBUTTONDOWN,
                _ => WM_LBUTTONDOWN,
            };
            (m, held(Some(e.button)), at(&e.position), e.modifiers)
        }
        PlatformInput::MouseUp(e) => {
            let m = match e.button {
                MouseButton::Right => WM_RBUTTONUP,
                MouseButton::Middle => WM_MBUTTONUP,
                _ => WM_LBUTTONUP,
            };
            (m, 0, at(&e.position), e.modifiers)
        }
        PlatformInput::ScrollWheel(e) => {
            // The wheel's place is told from the corner of the screen.
            let mut place = [e.position.x, e.position.y].map(|v| (f32::from(v) * scale) as i32);
            // SAFETY: two numbers are read and written.
            unsafe { ClientToScreen(hwnd, &mut place) };
            let ScrollDelta::Lines(lines) = e.delta else { return Err("only lines".into()) };
            let turn = (lines.y * 120.).round() as i16 as u16 as usize;
            let part = |v: i32| v as i16 as u16 as isize;
            (
                WM_MOUSEWHEEL,
                turn << 16,
                LPARAM(part(place[0]) | (part(place[1]) << 16)),
                e.modifiers,
            )
        }
        PlatformInput::KeyDown(e) => {
            (WM_KEYDOWN, key(&e.keystroke)?, LPARAM(1), e.keystroke.modifiers)
        }
        PlatformInput::KeyUp(e) => {
            (WM_KEYUP, key(&e.keystroke)?, LPARAM(0xC000_0001), e.keystroke.modifiers)
        }
        _ => return Err("this input is not sent".into()),
    };
    // SAFETY: the window is this process's own and open, on this thread; the
    // buffers hold the 256 keys the calls read and write.
    unsafe {
        let mut before = [0u8; 256];
        GetKeyboardState(before.as_mut_ptr());
        let mut keys = before;
        for (k, on) in [(SHIFT, mods.shift), (CTRL, mods.control), (ALT, mods.alt)] {
            keys[k] = if on { 0x80 } else { 0 };
        }
        SetKeyboardState(keys.as_ptr());
        OURS.set(true);
        SendMessageW(HWND(hwnd as _), message, Some(WPARAM(word)), Some(long));
        OURS.set(false);
        SetKeyboardState(before.as_ptr());
    }
    Ok(())
}

#[cfg(not(windows))]
fn post(_: isize, _: f32, _: &PlatformInput) -> Result<(), String> {
    Err("the scripted hands only work on Windows".into())
}

/// The window's own picture, also when others lie over it.
#[cfg(windows)]
pub fn picture(hwnd: isize) -> Result<(u32, u32, Vec<u8>), String> {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleBitmap, CreateCompatibleDC,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SelectObject,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

    // Its home in the `windows` crate is a feature nothing else here needs.
    #[link(name = "user32")]
    unsafe extern "system" {
        fn PrintWindow(hwnd: *mut core::ffi::c_void, dc: *mut core::ffi::c_void, flags: u32)
        -> i32;
    }
    /// The client area, with what the graphics card drew.
    const CLIENT_WITH_CONTENT: u32 = 1 | 2;

    let window = HWND(hwnd as _);
    let mut r = RECT::default();
    // SAFETY: the window is this process's own and open; every handle made
    // here is let go of here, and the buffer holds the size asked for.
    let (w, h, mut bytes) = unsafe {
        GetClientRect(window, &mut r).map_err(|e| e.to_string())?;
        let (w, h) = (r.right.max(1), r.bottom.max(1));
        let screen = GetDC(Some(window));
        let dc = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, w, h);
        let before = SelectObject(dc, bitmap.into());
        let drawn = PrintWindow(window.0, dc.0, CLIENT_WITH_CONTENT);
        SelectObject(dc, before);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bytes = vec![0u8; w as usize * h as usize * 4];
        let into = Some(bytes.as_mut_ptr().cast());
        let lines = GetDIBits(dc, bitmap, 0, h as u32, into, &mut info, DIB_RGB_COLORS);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        ReleaseDC(Some(window), screen);
        if drawn == 0 || lines == 0 {
            return Err("the window gave no picture".into());
        }
        (w as u32, h as u32, bytes)
    };
    for p in bytes.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
        p[3] = 255;
    }
    Ok((w, h, bytes))
}

#[cfg(not(windows))]
pub fn picture(_: isize) -> Result<(u32, u32, Vec<u8>), String> {
    Err("pictures of the window are only taken on Windows".into())
}

pub fn shot(hwnd: isize, file: &std::path::Path) -> Result<(), String> {
    let (w, h, bytes) = picture(hwnd)?;
    image::save_buffer(file, &bytes, w, h, image::ColorType::Rgba8).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_read_plainly_and_bad_ones_are_named() {
        let at = |x: f32, y: f32| point(px(x), px(y));
        let shift = Modifiers { shift: true, ..Default::default() };
        let got = parse("wait game; click 10 20 shift;double 1 2; drag 1 2 3 4; wait 50;").unwrap();
        assert_eq!(
            got,
            [
                Step::WaitFor("game".into()),
                Step::Click(at(10., 20.), MouseButton::Left, 1, shift),
                Step::Click(at(1., 2.), MouseButton::Left, 2, Modifiers::default()),
                Step::Drag(at(1., 2.), at(3., 4.), Modifiers::default()),
                Step::Wait(50),
            ]
        );
        assert_eq!(
            parse("wheel 5 6 -2").unwrap(),
            [Step::Wheel(at(5., 6.), -2., Modifiers::default())]
        );
        assert!(matches!(&parse("key tab ctrl-z").unwrap()[0], Step::Key(k) if k.len() == 2));
        for bad in ["drag 1 2", "click a b", "fly 1 2", "wait 5s", "shot"] {
            assert!(parse(bad).unwrap_err().contains(bad), "{bad}");
        }
    }
}
