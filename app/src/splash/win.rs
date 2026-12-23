//! The Win32 side of the launch splash: hiding the app window from view
//! while it loads (DWM cloaking keeps it drawing) and finding where it is.
//! The splash's own window is in `window.rs`.
//! Every function here only touches Bhippi's own windows; elsewhere they do
//! nothing.

/// A rectangle in device pixels on the virtual screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DevRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[cfg(windows)]
mod imp {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Dwm::{
        DWMWA_CLOAK, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute, DwmSetWindowAttribute,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsIconic};

    use super::DevRect;

    fn hwnd(h: isize) -> HWND {
        HWND(h as *mut _)
    }

    /// The calling thread runs a little ahead of the start-up's own busy
    /// threads: it works in short bursts and somebody is watching.
    pub fn hurry() {
        use windows::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
        };
        // SAFETY: changes only the calling thread's priority.
        unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
        }
    }

    pub fn cloak(h: isize, on: bool) {
        let value = windows::core::BOOL::from(on);
        // SAFETY: sets a DWM attribute on this app's own window from a BOOL
        // that lives for the call.
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd(h),
                DWMWA_CLOAK,
                std::ptr::from_ref(&value).cast(),
                std::mem::size_of_val(&value) as u32,
            );
        }
        if !on {
            ensure_shown(h);
        }
    }

    /// The app window must end up on screen when the splash hands over: a
    /// window minimised (or hidden to the notification area) while it waited
    /// behind the splash is restored and shown. Asked for, not waited for:
    /// the splash's thread calls this, and the app's may be busy.
    fn ensure_shown(h: isize) {
        use windows::Win32::UI::WindowsAndMessaging::{
            IsIconic, IsWindowVisible, SW_RESTORE, SW_SHOW, ShowWindowAsync,
        };
        // SAFETY: plain state queries and show calls on the app's own window.
        unsafe {
            let window = hwnd(h);
            if IsIconic(window).as_bool() {
                let _ = ShowWindowAsync(window, SW_RESTORE);
            } else if !IsWindowVisible(window).as_bool() {
                let _ = ShowWindowAsync(window, SW_SHOW);
            }
        }
    }

    fn rect_of(r: RECT) -> Option<DevRect> {
        let rect = DevRect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top };
        (rect.w > 0 && rect.h > 0).then_some(rect)
    }

    /// The part of the window one sees (without the invisible resize borders).
    /// `None` while it is minimised.
    pub fn visible_rect(h: isize) -> Option<DevRect> {
        // SAFETY: a plain state query on this app's own window.
        if unsafe { IsIconic(hwnd(h)) }.as_bool() {
            return None;
        }
        let mut r = RECT::default();
        // SAFETY: reads a RECT-sized DWM attribute of this app's own window into `r`.
        let dwm = unsafe {
            DwmGetWindowAttribute(
                hwnd(h),
                DWMWA_EXTENDED_FRAME_BOUNDS,
                std::ptr::from_mut(&mut r).cast(),
                std::mem::size_of::<RECT>() as u32,
            )
        };
        if dwm.is_ok()
            && let Some(rect) = rect_of(r)
        {
            return Some(rect);
        }
        let mut r = RECT::default();
        // SAFETY: reads this app's own window's rectangle into `r`.
        unsafe { GetWindowRect(hwnd(h), &mut r) }.ok()?;
        rect_of(r)
    }
}

#[cfg(not(windows))]
mod imp {
    use super::DevRect;
    pub fn hurry() {}
    pub fn cloak(_: isize, _: bool) {}
    pub fn visible_rect(_: isize) -> Option<DevRect> {
        None
    }
}

pub use imp::*;
