//! The raw computer-use actions on Windows: a screenshot of the primary
//! monitor (GDI), mouse and keyboard through `SendInput`, and what is
//! under or in front of them. Nothing here checks the guard rails; the
//! [`crate::Controller`] does that before calling in.
//!
//! `SendInput` limits (Windows' own, documented): input is not delivered
//! to windows of a process with a higher integrity level (elevated /
//! administrator apps) nor to the secure desktop (UAC prompts, Ctrl+Alt+Del,
//! the lock screen); Bhippi refuses those targets before sending anything.

use std::sync::{Mutex, PoisonError};

use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CAPTUREBLT, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HALFTONE, HGDIOBJ, ReleaseDC, SRCCOPY,
    SelectObject, SetStretchBltMode, StretchBlt,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSE_EVENT_FLAGS,
    MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput, VIRTUAL_KEY, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GetAncestor, GetCursorPos, GetForegroundWindow, GetSystemMetrics, SM_CXSCREEN,
    SM_CYSCREEN, WindowFromPoint,
};

use crate::guard::Target;
use crate::win;

/// The primary monitor's size in pixels (its top-left is 0,0).
pub fn primary_size() -> (u32, u32) {
    // SAFETY: plain metric queries.
    let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    (w.max(1) as u32, h.max(1) as u32)
}

/// A screenshot of the primary monitor scaled to `size`, as RGBA.
pub fn capture_primary(size: (u32, u32)) -> Result<Vec<u8>, String> {
    let (sw, sh) = primary_size();
    let (w, h) = (size.0.max(1) as i32, size.1.max(1) as i32);
    // SAFETY: GDI objects created here are released on every path below.
    unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return Err("Could not read the screen.".into());
        }
        let memory = CreateCompatibleDC(Some(screen));
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let dib = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0);
        let result = match dib {
            Ok(dib) if !bits.is_null() => {
                let old = SelectObject(memory, HGDIOBJ(dib.0));
                SetStretchBltMode(memory, HALFTONE);
                let ok = StretchBlt(
                    memory,
                    0,
                    0,
                    w,
                    h,
                    Some(screen),
                    0,
                    0,
                    sw as i32,
                    sh as i32,
                    SRCCOPY | CAPTUREBLT,
                )
                .as_bool();
                let len = (w * h * 4) as usize;
                let mut pixels = std::slice::from_raw_parts(bits.cast::<u8>(), len).to_vec();
                SelectObject(memory, old);
                let _ = DeleteObject(HGDIOBJ(dib.0));
                if ok {
                    for px in pixels.as_chunks_mut::<4>().0 {
                        px.swap(0, 2);
                        px[3] = 255;
                    }
                    Ok(pixels)
                } else {
                    Err("Could not copy the screen (is the desktop locked?).".to_string())
                }
            }
            Ok(dib) => {
                let _ = DeleteObject(HGDIOBJ(dib.0));
                Err("Could not make a screenshot buffer.".into())
            }
            Err(err) => Err(format!("Could not make a screenshot buffer: {}", err.message())),
        };
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        result
    }
}

/// RGBA pixels to PNG bytes.
pub fn encode_png(rgba: Vec<u8>, size: (u32, u32)) -> Result<Vec<u8>, String> {
    let image = image::RgbaImage::from_raw(size.0, size.1, rgba).ok_or("bad screenshot size")?;
    let mut out = std::io::Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

fn root_of(window: HWND) -> Option<HWND> {
    if window.is_invalid() {
        return None;
    }
    // SAFETY: a plain query on a window handle.
    let root = unsafe { GetAncestor(window, GA_ROOT) };
    Some(if root.is_invalid() { window } else { root })
}

/// The foreground window (where keys go).
pub fn foreground() -> Option<isize> {
    // SAFETY: a plain query.
    root_of(unsafe { GetForegroundWindow() }).map(|w| w.0 as isize)
}

/// The top-level window under a screen point (where a click lands).
pub fn window_at(x: i32, y: i32) -> Option<isize> {
    // SAFETY: a plain query.
    root_of(unsafe { WindowFromPoint(POINT { x, y }) }).map(|w| w.0 as isize)
}

/// What the guard rails need to know about a window.
pub fn target(raw: isize) -> Target {
    let window = win::hwnd(raw);
    let pid = win::pid_of(window);
    Target {
        exe: win::exe_of_pid(pid).map(|p| p.to_string_lossy().into_owned()),
        elevated: win::is_elevated(pid),
        title: win::title_of(window),
    }
}

/// Whether the focused control is a password field (UI Automation).
/// `None` when UI Automation cannot tell.
pub fn focused_is_password() -> Option<bool> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};
    let _com = win::ComGuard::init();
    // SAFETY: COM calls on an initialised apartment.
    unsafe {
        let automation: IUIAutomation =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let element = automation.GetFocusedElement().ok()?;
        element.CurrentIsPassword().ok().map(|b| b.as_bool())
    }
}

/// Esc is held right now.
pub fn esc_down() -> bool {
    // SAFETY: a plain key-state query.
    (unsafe { GetAsyncKeyState(i32::from(VK_ESCAPE.0)) } as u16 & 0x8000) != 0
}

/// A key or mouse button Bhippi pressed and has not let go of yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Held {
    Key(u16),
    Mouse(Button),
}

/// What Bhippi holds down right now (normally nothing between actions; a
/// failed or interrupted send can leave something).
static HELD: Mutex<Vec<Held>> = Mutex::new(Vec::new());

/// Keeps [`HELD`] in step with the inputs Windows took.
fn track(sent: &[INPUT]) {
    let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
    for input in sent {
        let change = if input.r#type == INPUT_KEYBOARD {
            // SAFETY: keyboard inputs are built with the `ki` member.
            let ki = unsafe { input.Anonymous.ki };
            if ki.dwFlags.contains(KEYEVENTF_UNICODE) || ki.wVk.0 == 0 {
                None
            } else {
                Some((Held::Key(ki.wVk.0), !ki.dwFlags.contains(KEYEVENTF_KEYUP)))
            }
        } else if input.r#type == INPUT_MOUSE {
            // SAFETY: mouse inputs are built with the `mi` member.
            let flags = unsafe { input.Anonymous.mi.dwFlags };
            [
                (MOUSEEVENTF_LEFTDOWN, Button::Left, true),
                (MOUSEEVENTF_LEFTUP, Button::Left, false),
                (MOUSEEVENTF_RIGHTDOWN, Button::Right, true),
                (MOUSEEVENTF_RIGHTUP, Button::Right, false),
                (MOUSEEVENTF_MIDDLEDOWN, Button::Middle, true),
                (MOUSEEVENTF_MIDDLEUP, Button::Middle, false),
            ]
            .into_iter()
            .find(|(f, _, _)| flags.contains(*f))
            .map(|(_, b, down)| (Held::Mouse(b), down))
        } else {
            None
        };
        match change {
            Some((what, true)) if !held.contains(&what) => held.push(what),
            Some((what, false)) => held.retain(|h| *h != what),
            _ => {}
        }
    }
}

/// Lets go of every key and button Bhippi still holds (computer use was
/// stopped mid-action). Returns how many it let go of. Keys the user
/// holds are left alone.
pub fn release_held() -> usize {
    let held: Vec<Held> = std::mem::take(&mut *HELD.lock().unwrap_or_else(PoisonError::into_inner));
    let ups: Vec<INPUT> = held
        .iter()
        .map(|h| match *h {
            Held::Key(vk) => {
                let flags = if extended(vk) { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) };
                key(vk, 0, flags | KEYEVENTF_KEYUP)
            }
            Held::Mouse(b) => mouse(button_flags(b).1, 0, 0, 0),
        })
        .collect();
    if !ups.is_empty() {
        // SAFETY: a slice of fully initialised inputs.
        unsafe { SendInput(&ups, std::mem::size_of::<INPUT>() as i32) };
    }
    held.len()
}

/// Where the pointer is now.
pub fn cursor_pos() -> Option<(i32, i32)> {
    let mut point = POINT::default();
    // SAFETY: writes into our POINT.
    unsafe { GetCursorPos(&mut point) }.ok().map(|_| (point.x, point.y))
}

fn send(inputs: &[INPUT]) -> Result<(), String> {
    if inputs.is_empty() {
        return Ok(());
    }
    // SAFETY: a slice of fully initialised inputs.
    let sent = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
    track(&inputs[..(sent as usize).min(inputs.len())]);
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err("Windows blocked the input (an elevated window or the secure desktop is in front)."
            .into())
    }
}

fn mouse(flags: MOUSE_EVENT_FLAGS, dx: i32, dy: i32, data: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data as u32,
                dwFlags: flags,
                time: 0,
                // Marks it as Bhippi's, so the stop watch never mistakes it for the user.
                dwExtraInfo: crate::stop::INJECT_TAG,
            },
        },
    }
}

fn key(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: crate::stop::INJECT_TAG,
            },
        },
    }
}

/// Moves the pointer straight to a point on the primary monitor.
fn jump_to(x: i32, y: i32) -> Result<(), String> {
    let (ax, ay) = crate::guard::to_absolute((x, y), primary_size());
    send(&[mouse(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE, ax, ay, 0)])
}

/// One glide step.
const GLIDE_STEP: std::time::Duration = std::time::Duration::from_millis(12);

/// How long a glide over `distance` pixels takes: quick for short hops,
/// never long enough to feel slow.
pub fn glide_ms(distance: f32) -> f32 {
    if distance < 4. { 0. } else { (110. + distance * 0.22).min(320.) }
}

/// Ease in and out (smoothstep), `t` in 0–1.
pub fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// Glides the pointer to a point (eased, a few hundred milliseconds at
/// most) so the person watching can follow where the agent goes.
fn glide_to(x: i32, y: i32) -> Result<(), String> {
    let Some((sx, sy)) = cursor_pos() else { return jump_to(x, y) };
    let (dx, dy) = ((x - sx) as f32, (y - sy) as f32);
    let ms = glide_ms((dx * dx + dy * dy).sqrt());
    let steps = (ms / GLIDE_STEP.as_millis() as f32).ceil() as u32;
    for i in 1..steps {
        let e = ease_in_out(i as f32 / steps as f32);
        jump_to(sx + (dx * e).round() as i32, sy + (dy * e).round() as i32)?;
        std::thread::sleep(GLIDE_STEP);
    }
    jump_to(x, y)
}

/// Moves the pointer to a point on the primary monitor (gliding there).
pub fn move_to(x: i32, y: i32) -> Result<(), String> {
    glide_to(x, y)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Button {
    Left,
    Right,
    Middle,
}

impl Button {
    pub fn parse(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "" | "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            "middle" => Some(Self::Middle),
            _ => None,
        }
    }
}

/// Moves to a point and clicks `count` times.
pub fn click(x: i32, y: i32, button: Button, count: u32) -> Result<(), String> {
    let (down, up) = match button {
        Button::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        Button::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        Button::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
    };
    glide_to(x, y)?;
    // A short settle so hover effects and tooltips catch up, then each
    // click with a human gap (well inside the double-click time).
    std::thread::sleep(std::time::Duration::from_millis(40));
    for n in 0..count.clamp(1, 3) {
        if n > 0 {
            std::thread::sleep(std::time::Duration::from_millis(45));
        }
        send(&[mouse(down, 0, 0, 0)])?;
        std::thread::sleep(std::time::Duration::from_millis(15));
        send(&[mouse(up, 0, 0, 0)])?;
    }
    Ok(())
}

/// Scrolls at a point: `dy` notches down (negative: up), `dx` right.
pub fn scroll(x: i32, y: i32, dx: i32, dy: i32) -> Result<(), String> {
    glide_to(x, y)?;
    let mut inputs = Vec::new();
    if dy != 0 {
        inputs.push(mouse(MOUSEEVENTF_WHEEL, 0, 0, -dy.clamp(-50, 50) * 120));
    }
    if dx != 0 {
        inputs.push(mouse(MOUSEEVENTF_HWHEEL, 0, 0, dx.clamp(-50, 50) * 120));
    }
    send(&inputs)
}

/// Types text as Unicode key presses (Enter for line breaks).
pub fn type_text(text: &str) -> Result<(), String> {
    type_text_while(text, &|| true)
}

/// Like [`type_text`], checking `go_on` between short bursts: typing ends
/// within a few characters once it says no (computer use was stopped).
pub fn type_text_while(text: &str, go_on: &dyn Fn() -> bool) -> Result<(), String> {
    let mut inputs = Vec::with_capacity(text.len() * 2);
    for unit in text.replace("\r\n", "\n").encode_utf16() {
        if unit == u16::from(b'\n') {
            inputs.push(key(0x0D, 0, KEYBD_EVENT_FLAGS(0)));
            inputs.push(key(0x0D, 0, KEYEVENTF_KEYUP));
        } else {
            inputs.push(key(0, unit, KEYEVENTF_UNICODE));
            inputs.push(key(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
        }
    }
    for chunk in inputs.chunks(16) {
        if !go_on() {
            return Err("Stopped by the user.".into());
        }
        send(chunk)?;
    }
    Ok(())
}

/// Keys that need the extended flag (arrows, navigation, right-hand keys).
fn extended(vk: u16) -> bool {
    matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0x5B | 0x5C | 0x5D)
}

/// Moves the pointer by `dx`, `dy` pixels from where it is (the phone's
/// trackpad). Windows' pointer speed and acceleration apply.
pub fn move_by(dx: i32, dy: i32) -> Result<(), String> {
    if dx == 0 && dy == 0 {
        return Ok(());
    }
    send(&[mouse(MOUSEEVENTF_MOVE, dx, dy, 0)])
}

fn button_flags(button: Button) -> (MOUSE_EVENT_FLAGS, MOUSE_EVENT_FLAGS) {
    match button {
        Button::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        Button::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        Button::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
    }
}

/// Presses (`down`) or releases a button where the pointer is.
pub fn button_at_pointer(button: Button, down: bool) -> Result<(), String> {
    let (press, release) = button_flags(button);
    send(&[mouse(if down { press } else { release }, 0, 0, 0)])
}

/// Clicks `count` times where the pointer is.
pub fn click_at_pointer(button: Button, count: u32) -> Result<(), String> {
    let (down, up) = button_flags(button);
    let mut inputs = Vec::new();
    for _ in 0..count.clamp(1, 3) {
        inputs.push(mouse(down, 0, 0, 0));
        inputs.push(mouse(up, 0, 0, 0));
    }
    send(&inputs)
}

/// Turns the wheel where the pointer is, in wheel units (120 is one notch;
/// smaller values scroll smoothly where apps support it). Positive `dy`
/// scrolls down, positive `dx` right.
pub fn wheel_at_pointer(dx: i32, dy: i32) -> Result<(), String> {
    let mut inputs = Vec::new();
    if dy != 0 {
        inputs.push(mouse(MOUSEEVENTF_WHEEL, 0, 0, -dy.clamp(-2400, 2400)));
    }
    if dx != 0 {
        inputs.push(mouse(MOUSEEVENTF_HWHEEL, 0, 0, dx.clamp(-2400, 2400)));
    }
    send(&inputs)
}

/// Presses or releases one virtual key (a modifier held from the phone).
pub fn key_state(vk: u16, down: bool) -> Result<(), String> {
    let mut flags = if extended(vk) { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) };
    if !down {
        flags |= KEYEVENTF_KEYUP;
    }
    send(&[key(vk, 0, flags)])
}

/// Whether simulated input can reach the user's desktop now: false on the
/// lock screen, UAC prompts and Ctrl+Alt+Del (the secure desktop), where
/// the input desktop is not "Default" or cannot be opened at all.
pub fn input_desktop_is_default() -> bool {
    use windows::Win32::System::StationsAndDesktops::{
        CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS, GetUserObjectInformationW,
        OpenInputDesktop, UOI_NAME,
    };
    // SAFETY: the desktop handle is closed below; the buffer and its size are ours.
    unsafe {
        let Ok(desktop) = OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS)
        else {
            return false;
        };
        let mut name = [0u16; 64];
        let mut needed = 0u32;
        let ok = GetUserObjectInformationW(
            windows::Win32::Foundation::HANDLE(desktop.0),
            UOI_NAME,
            Some(name.as_mut_ptr().cast()),
            (name.len() * 2) as u32,
            Some(&mut needed),
        )
        .is_ok();
        let _ = CloseDesktop(desktop);
        if !ok {
            return false;
        }
        let len = name.iter().position(|c| *c == 0).unwrap_or(name.len());
        String::from_utf16_lossy(&name[..len]).eq_ignore_ascii_case("default")
    }
}

/// Presses each combo: keys down in order, up in reverse.
pub fn press(combos: &[crate::keys::Combo]) -> Result<(), String> {
    press_while(combos, &|| true)
}

/// Like [`press`], checking `go_on` before each combo.
pub fn press_while(combos: &[crate::keys::Combo], go_on: &dyn Fn() -> bool) -> Result<(), String> {
    for combo in combos {
        if !go_on() {
            return Err("Stopped by the user.".into());
        }
        let flag =
            |vk: u16| if extended(vk) { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) };
        let mut inputs: Vec<INPUT> = combo.keys.iter().map(|vk| key(*vk, 0, flag(*vk))).collect();
        inputs.extend(combo.keys.iter().rev().map(|vk| key(*vk, 0, flag(*vk) | KEYEVENTF_KEYUP)));
        send(&inputs)?;
    }
    Ok(())
}

#[cfg(test)]
mod glide_tests {
    use super::{ease_in_out, glide_ms};

    #[test]
    fn glides_are_short_and_eased() {
        assert_eq!(glide_ms(2.), 0., "tiny hops jump");
        assert!(glide_ms(100.) > 100. && glide_ms(100.) < 160.);
        assert_eq!(glide_ms(5000.), 320., "never longer than a third of a second");
        assert_eq!(ease_in_out(0.), 0.);
        assert_eq!(ease_in_out(1.), 1.);
        assert!((ease_in_out(0.5) - 0.5).abs() < 1e-6);
        assert!(ease_in_out(0.1) < 0.1, "starts slow");
    }
}
