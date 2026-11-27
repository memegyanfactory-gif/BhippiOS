//! Types text into whatever app has the keyboard focus, as Unicode key
//! presses (SendInput). Windows does not deliver these to elevated
//! (administrator) windows; those stay manual.

use crate::VoiceError;

/// The key presses for `text`: each UTF-16 unit down and up, and Enter for
/// a line break.
#[cfg(windows)]
fn inputs(text: &str) -> Vec<windows::Win32::UI::Input::KeyboardAndMouse::INPUT> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP,
        KEYEVENTF_UNICODE, VIRTUAL_KEY, VK_RETURN,
    };
    let key = |vk: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    };
    let mut out = Vec::with_capacity(text.len() * 2);
    for unit in text.replace("\r\n", "\n").encode_utf16() {
        if unit == u16::from(b'\n') {
            out.push(key(VK_RETURN, 0, KEYBD_EVENT_FLAGS(0)));
            out.push(key(VK_RETURN, 0, KEYEVENTF_KEYUP));
        } else {
            out.push(key(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE));
            out.push(key(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
        }
    }
    out
}

/// Types `text` into the focused window.
#[cfg(windows)]
pub fn type_text(text: &str) -> Result<(), VoiceError> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{INPUT, SendInput};
    let inputs = inputs(text);
    for chunk in inputs.chunks(64) {
        // SAFETY: a slice of fully initialised keyboard inputs.
        let sent = unsafe { SendInput(chunk, std::mem::size_of::<INPUT>() as i32) };
        if sent as usize != chunk.len() {
            return Err(VoiceError::Unavailable("Windows blocked typing into that window.".into()));
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn type_text(_: &str) -> Result<(), VoiceError> {
    Err(VoiceError::Unavailable("Typing needs Windows.".into()))
}

/// Whether the window in front belongs to Bhippi itself (then dictation
/// goes into its own composer instead of being typed).
#[cfg(windows)]
pub fn bhippi_in_front() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    // SAFETY: plain queries about the foreground window.
    unsafe {
        let window = GetForegroundWindow();
        if window.is_invalid() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(window, Some(&mut pid));
        pid == std::process::id()
    }
}

#[cfg(not(windows))]
pub fn bhippi_in_front() -> bool {
    false
}

#[cfg(all(test, windows))]
mod tests {
    use windows::Win32::UI::Input::KeyboardAndMouse::{KEYEVENTF_KEYUP, VK_RETURN};

    #[test]
    fn each_character_is_a_unicode_press_and_release() {
        // Builds the inputs only; nothing is sent.
        let inputs = super::inputs("hé\n😀");
        // h, é: 2 each; Enter: 2; the emoji is two UTF-16 units: 4.
        assert_eq!(inputs.len(), 10);
        // SAFETY: reading the keyboard variant of inputs built as keyboard inputs.
        let keys: Vec<_> = inputs.iter().map(|i| unsafe { i.Anonymous.ki }).collect();
        assert_eq!(keys[0].wScan, u16::from(b'h'));
        assert_eq!(keys[2].wScan, 'é' as u16);
        assert_eq!(keys[4].wVk, VK_RETURN);
        assert_eq!(keys[5].dwFlags, KEYEVENTF_KEYUP);
        assert_eq!(keys[6].wScan, 0xD83D);
    }
}
