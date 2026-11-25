//! Which monitor Bhippi's window belongs on, in the order GPUI numbers
//! displays (the order `EnumDisplayMonitors` reports them), and moving the
//! borderless full-screen window onto the monitor it now sits on.

use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromPoint, MonitorFromWindow,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
};
use windows::core::BOOL;

/// A monitor's place in GPUI's display list and its full area in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Monitor {
    pub index: usize,
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

fn monitors() -> Vec<HMONITOR> {
    unsafe extern "system" fn collect(
        monitor: HMONITOR,
        _: HDC,
        _: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        // SAFETY: `data` is the `Vec` passed below, alive for the whole call.
        let list = unsafe { &mut *(data.0 as *mut Vec<HMONITOR>) };
        list.push(monitor);
        BOOL(1)
    }
    let mut list: Vec<HMONITOR> = Vec::new();
    // SAFETY: the callback only pushes into `list`, which outlives the call.
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(collect),
            LPARAM(&mut list as *mut Vec<HMONITOR> as isize),
        );
    }
    list
}

fn describe(monitor: HMONITOR) -> Option<Monitor> {
    let index = monitors().iter().position(|m| m.0 == monitor.0)?;
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: `info` is a properly sized MONITORINFO.
    if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        return None;
    }
    let r = info.rcMonitor;
    Some(Monitor {
        index,
        left: r.left,
        top: r.top,
        width: r.right - r.left,
        height: r.bottom - r.top,
    })
}

/// The monitor under the mouse pointer: where the user is looking when Bhippi starts.
pub fn under_cursor() -> Option<Monitor> {
    let mut point = POINT::default();
    // SAFETY: plain Win32 queries with a valid out-pointer.
    let monitor = unsafe {
        GetCursorPos(&mut point).ok()?;
        MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST)
    };
    describe(monitor)
}

/// The monitor most of the window is on.
pub fn of_window(hwnd: isize) -> Option<Monitor> {
    // SAFETY: MonitorFromWindow accepts any handle and falls back to the nearest monitor.
    let monitor = unsafe { MonitorFromWindow(HWND(hwnd as *mut _), MONITOR_DEFAULTTONEAREST) };
    describe(monitor)
}

/// Makes the window cover `monitor` exactly (it moved there, e.g. with Win+Shift+Arrow).
pub fn fill(hwnd: isize, monitor: Monitor) -> bool {
    // SAFETY: SetWindowPos on our own top-level window.
    unsafe {
        SetWindowPos(
            HWND(hwnd as *mut _),
            None,
            monitor.left,
            monitor.top,
            monitor.width,
            monitor.height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
        .is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_monitor_is_listed_once() {
        let list = monitors();
        // A headless CI machine may report none; a desktop reports at least one.
        for (ix, monitor) in list.iter().enumerate() {
            let described = describe(*monitor).expect("monitor info");
            assert_eq!(described.index, ix);
            assert!(described.width > 0 && described.height > 0);
        }
        // No pointer position in a non-interactive session, so only check it when known.
        if let Some(monitor) = under_cursor() {
            assert!(monitor.index < list.len());
        }
    }
}
