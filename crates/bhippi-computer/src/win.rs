//! Small Windows helpers shared by the apps and computer-use code: COM on
//! the current thread, wide strings, processes and top-level windows.

use std::path::PathBuf;

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, RECT};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    WS_EX_TOOLWINDOW,
};
use windows::core::BOOL;

use crate::TopWindowInfo;

/// COM on this thread for as long as it lives (left alone if the thread
/// already had it in another mode).
pub struct ComGuard(bool);

impl ComGuard {
    pub fn init() -> Self {
        // SAFETY: plain COM initialisation; undone in Drop only when it took.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self(hr.is_ok())
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: balances the successful CoInitializeEx above.
            unsafe { CoUninitialize() };
        }
    }
}

/// A NUL-terminated (or full) UTF-16 buffer to a String.
pub fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// Expands `%VAR%`s.
pub fn expand_env(text: &str) -> String {
    use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
    use windows::core::HSTRING;
    if !text.contains('%') {
        return text.to_string();
    }
    let mut buf = vec![0u16; 2048];
    // SAFETY: an owned output buffer of the given length.
    let n = unsafe { ExpandEnvironmentStringsW(&HSTRING::from(text), Some(&mut buf)) };
    if n == 0 || n as usize > buf.len() { text.to_string() } else { from_wide(&buf) }
}

pub fn hwnd(raw: isize) -> HWND {
    HWND(raw as *mut _)
}

struct Process(HANDLE);

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: a handle this struct opened.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn open(pid: u32) -> Option<Process> {
    // SAFETY: the least access right; failure (other user, protected) is fine.
    unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok().map(Process)
}

/// The exe path of a process, when this user may read it.
pub fn exe_of_pid(pid: u32) -> Option<PathBuf> {
    let process = open(pid)?;
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: the buffer and its length.
    unsafe {
        QueryFullProcessImageNameW(
            process.0,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
    }
    .ok()?;
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
}

/// Whether a process runs elevated; `None` when it cannot be checked
/// (which is itself a sign it runs as administrator or another user).
pub fn is_elevated(pid: u32) -> Option<bool> {
    use windows::Win32::Security::{
        GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
    };
    use windows::Win32::System::Threading::OpenProcessToken;
    let process = open(pid)?;
    let mut token = HANDLE::default();
    // SAFETY: querying our own handle; the token is closed below.
    unsafe { OpenProcessToken(process.0, TOKEN_QUERY, &mut token) }.ok()?;
    let token = Process(token);
    let mut elevation = TOKEN_ELEVATION::default();
    let mut len = 0u32;
    // SAFETY: the struct and its exact size.
    unsafe {
        GetTokenInformation(
            token.0,
            TokenElevation,
            Some(std::ptr::from_mut(&mut elevation).cast()),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        )
    }
    .ok()?;
    Some(elevation.TokenIsElevated != 0)
}

pub fn pid_of(window: HWND) -> u32 {
    let mut pid = 0u32;
    // SAFETY: an out-pointer to a local.
    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    pid
}

pub fn title_of(window: HWND) -> String {
    // SAFETY: a buffer sized from the reported length.
    unsafe {
        let len = GetWindowTextLengthW(window).max(0) as usize;
        if len == 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len + 1];
        let n = GetWindowTextW(window, &mut buf).max(0) as usize;
        String::from_utf16_lossy(&buf[..n.min(len)])
    }
}

/// Whether DWM hides the window (suspended Store apps, other desktops).
fn cloaked(window: HWND) -> bool {
    use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
    let mut value = 0u32;
    // SAFETY: a u32 out-value of the attribute's size.
    unsafe {
        DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED,
            std::ptr::from_mut(&mut value).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    }
    .is_ok()
        && value != 0
}

/// Visible, titled, unowned, non-tool, uncloaked top-level windows, front to back.
pub fn top_windows() -> Vec<TopWindowInfo> {
    unsafe extern "system" fn each(window: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the Vec passed to EnumWindows below, alive for the call.
        let out = unsafe { &mut *(data.0 as *mut Vec<isize>) };
        out.push(window.0 as isize);
        BOOL(1)
    }
    let mut raw: Vec<isize> = Vec::new();
    // SAFETY: the callback only pushes into `raw`, which outlives the call.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(std::ptr::from_mut(&mut raw) as isize)) };
    raw.into_iter()
        .filter_map(|h| {
            let window = hwnd(h);
            // SAFETY: plain queries on a window handle that may have just closed.
            let shown = unsafe { IsWindowVisible(window).as_bool() };
            let owned = unsafe { GetWindow(window, GW_OWNER) }.is_ok_and(|o| !o.is_invalid());
            let ex = unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) } as u32;
            if !shown || owned || ex & WS_EX_TOOLWINDOW.0 != 0 || cloaked(window) {
                return None;
            }
            let title = title_of(window);
            if title.is_empty() {
                return None;
            }
            let pid = pid_of(window);
            Some(TopWindowInfo { hwnd: h, pid, exe: exe_of_pid(pid), title })
        })
        .collect()
}

pub fn window_rect(window: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    // SAFETY: an out-pointer to a local.
    unsafe { GetWindowRect(window, &mut rect) }.ok().map(|_| rect)
}
