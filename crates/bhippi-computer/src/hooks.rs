//! Low-level mouse and keyboard hooks while an agent is in control: every
//! input event goes to the session's [`crate::stop::StopDetector`] as a
//! [`RawEvent`] with Windows' "injected" flag and its `dwExtraInfo`. The
//! hooks only watch: every event is passed on unchanged and at once (a slow
//! hook would make Windows drop it).

use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, HC_ACTION, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT,
    PM_NOREMOVE, PeekMessageW, PostThreadMessageW, SetWindowsHookExW, TranslateMessage,
    UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN,
    WM_MBUTTONDOWN, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONDOWN,
    WM_SYSKEYDOWN, WM_SYSKEYUP, WM_XBUTTONDOWN,
};

use crate::stop::{RawEvent, RawKind};

/// `MSLLHOOKSTRUCT.flags`: injected, and injected from a lower integrity level.
const LLMHF_INJECTED: u32 = 0x01;
const LLMHF_LOWER_IL_INJECTED: u32 = 0x02;
/// `KBDLLHOOKSTRUCT.flags`: the same for keys.
const LLKHF_INJECTED: u32 = 0x10;
const LLKHF_LOWER_IL_INJECTED: u32 = 0x02;

/// Where the hook procedures send events (one set of hooks at a time).
static SINK: Mutex<Option<Sender<RawEvent>>> = Mutex::new(None);

fn deliver(event: RawEvent) {
    if let Some(sink) = SINK.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
        let _ = sink.send(event);
    }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && lparam.0 != 0 {
        // SAFETY: for WH_MOUSE_LL with HC_ACTION, lparam points at an MSLLHOOKSTRUCT.
        let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        let (x, y) = (info.pt.x, info.pt.y);
        let kind = match wparam.0 as u32 {
            WM_MOUSEMOVE => Some(RawKind::Move { x, y }),
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN => {
                Some(RawKind::Button { x, y })
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => Some(RawKind::Wheel { x, y }),
            _ => None,
        };
        if let Some(kind) = kind {
            deliver(RawEvent {
                kind,
                injected: info.flags & (LLMHF_INJECTED | LLMHF_LOWER_IL_INJECTED) != 0,
                extra: info.dwExtraInfo,
                at: Instant::now(),
            });
        }
    }
    // SAFETY: passing the event on, as every hook must.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn key_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && lparam.0 != 0 {
        // SAFETY: for WH_KEYBOARD_LL with HC_ACTION, lparam points at a KBDLLHOOKSTRUCT.
        let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let down = match wparam.0 as u32 {
            WM_KEYDOWN | WM_SYSKEYDOWN => Some(true),
            WM_KEYUP | WM_SYSKEYUP => Some(false),
            _ => None,
        };
        if let Some(down) = down {
            deliver(RawEvent {
                kind: RawKind::Key { vk: info.vkCode, down },
                injected: info.flags.0 & (LLKHF_INJECTED | LLKHF_LOWER_IL_INJECTED) != 0,
                extra: info.dwExtraInfo,
                at: Instant::now(),
            });
        }
    }
    // SAFETY: passing the event on.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// The hooks, installed on their own thread with a message loop. Dropping
/// this removes them.
pub struct Hooks {
    thread_id: u32,
    join: Option<JoinHandle<()>>,
}

impl Hooks {
    /// Installs both hooks; events go to `sink` until this is dropped.
    pub fn start(sink: Sender<RawEvent>) -> Result<Self, String> {
        *SINK.lock().unwrap_or_else(PoisonError::into_inner) = Some(sink);
        let (ready, started) = mpsc::channel::<Result<u32, String>>();
        let join = std::thread::Builder::new()
            .name("bhippi-computer-hooks".into())
            .spawn(move || {
                // SAFETY: hooks are installed and removed on this thread,
                // which pumps messages in between as low-level hooks need.
                unsafe {
                    let mut msg = MSG::default();
                    // Makes this thread's message queue, for WM_QUIT.
                    let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                    let module = GetModuleHandleW(None).ok().map(|m| HINSTANCE(m.0));
                    let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), module, 0);
                    let keys = SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_proc), module, 0);
                    let (mouse, keys) = match (mouse, keys) {
                        (Ok(m), Ok(k)) => (m, k),
                        (m, k) => {
                            if let Ok(m) = m {
                                let _ = UnhookWindowsHookEx(m);
                            }
                            if let Ok(k) = k {
                                let _ = UnhookWindowsHookEx(k);
                            }
                            let _ =
                                ready.send(Err("could not watch the mouse and keyboard".into()));
                            return;
                        }
                    };
                    let _ = ready.send(Ok(GetCurrentThreadId()));
                    while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    let _ = UnhookWindowsHookEx(mouse);
                    let _ = UnhookWindowsHookEx(keys);
                }
            })
            .map_err(|e| e.to_string())?;
        match started.recv_timeout(Duration::from_secs(3)) {
            Ok(Ok(thread_id)) => Ok(Self { thread_id, join: Some(join) }),
            Ok(Err(err)) => {
                let _ = join.join();
                *SINK.lock().unwrap_or_else(PoisonError::into_inner) = None;
                Err(err)
            }
            Err(_) => {
                *SINK.lock().unwrap_or_else(PoisonError::into_inner) = None;
                Err("the input hooks did not start".into())
            }
        }
    }
}

impl Drop for Hooks {
    fn drop(&mut self) {
        // SAFETY: a plain message to the hook thread's own queue.
        let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
        *SINK.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}
