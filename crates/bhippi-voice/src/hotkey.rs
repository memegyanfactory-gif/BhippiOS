//! Ctrl+Shift+Space from any app: a system hotkey (RegisterHotKey), which
//! only ever sees that one key combination, on its own thread.

use crate::VoiceError;

/// The shortcut, for labels.
pub const LABEL: &str = "Ctrl+Shift+Space";

/// A registered hotkey; dropping it unregisters it.
pub struct Hotkey {
    #[cfg(windows)]
    thread_id: u32,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Hotkey {
    /// Registers Ctrl+Shift+Space; `on_press` runs on the hotkey thread.
    #[cfg(windows)]
    pub fn register(mut on_press: impl FnMut() + Send + 'static) -> Result<Self, VoiceError> {
        use windows::Win32::System::Threading::GetCurrentThreadId;
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, UnregisterHotKey, VK_SPACE,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, WM_HOTKEY, WM_USER,
        };

        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("bhippi-hotkey".into())
            .spawn(move || {
                // SAFETY: Win32 calls on this thread's own message queue.
                unsafe {
                    let mut msg = MSG::default();
                    // Creates the message queue before anyone posts to it.
                    let _ = PeekMessageW(&mut msg, None, WM_USER, WM_USER, PM_NOREMOVE);
                    let id = GetCurrentThreadId();
                    let registered = RegisterHotKey(
                        None,
                        1,
                        MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
                        u32::from(VK_SPACE.0),
                    );
                    let ok = registered.is_ok();
                    let _ = ready_tx.send((id, ok));
                    if !ok {
                        return;
                    }
                    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                        if msg.message == WM_HOTKEY {
                            on_press();
                        }
                    }
                    let _ = UnregisterHotKey(None, 1);
                }
            })
            .map_err(|e| VoiceError::Unavailable(e.to_string()))?;
        match ready_rx.recv() {
            Ok((thread_id, true)) => Ok(Self { thread_id, thread: Some(thread) }),
            _ => {
                let _ = thread.join();
                Err(VoiceError::Unavailable(format!("{LABEL} is already used by another app.")))
            }
        }
    }

    #[cfg(not(windows))]
    pub fn register(_: impl FnMut() + Send + 'static) -> Result<Self, VoiceError> {
        Err(VoiceError::Unavailable("Shortcuts need Windows.".into()))
    }
}

impl Drop for Hotkey {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            use windows::Win32::Foundation::{LPARAM, WPARAM};
            use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT};
            // SAFETY: posting WM_QUIT to the hotkey thread's queue.
            let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
