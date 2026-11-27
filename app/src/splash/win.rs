//! The Win32 side of the launch splash: hiding the app window from view
//! while it loads (DWM cloaking keeps it drawing), and rounding, outlining
//! and lifting the splash window. The finale's own window is [`super::overlay`].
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
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::Graphics::Dwm::{
        DWM_WINDOW_CORNER_PREFERENCE, DWMWA_CLOAK, DWMWA_EXTENDED_FRAME_BOUNDS,
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND, DwmGetWindowAttribute,
        DwmSetWindowAttribute,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, HWND_TOPMOST, IsZoomed, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
    };

    use super::DevRect;

    fn hwnd(h: isize) -> HWND {
        HWND(h as *mut _)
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
    /// behind the splash is restored and shown.
    fn ensure_shown(h: isize) {
        use windows::Win32::UI::WindowsAndMessaging::{
            IsIconic, IsWindowVisible, SW_RESTORE, SW_SHOW, ShowWindow,
        };
        // SAFETY: plain state queries and show calls on the app's own window.
        unsafe {
            let window = hwnd(h);
            if IsIconic(window).as_bool() {
                let _ = ShowWindow(window, SW_RESTORE);
            } else if !IsWindowVisible(window).as_bool() {
                let _ = ShowWindow(window, SW_SHOW);
            }
        }
    }

    pub fn round_corners(h: isize, on: bool) {
        let value: DWM_WINDOW_CORNER_PREFERENCE = if on { DWMWCP_ROUND } else { DWMWCP_DONOTROUND };
        // SAFETY: as above, for the corner preference.
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd(h),
                DWMWA_WINDOW_CORNER_PREFERENCE,
                std::ptr::from_ref(&value).cast(),
                std::mem::size_of_val(&value) as u32,
            );
        }
    }

    pub fn topmost(h: isize) {
        // SAFETY: changes only the z-order of this app's own window.
        unsafe {
            let _ = SetWindowPos(
                hwnd(h),
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    fn rect_of(r: RECT) -> Option<DevRect> {
        let rect = DevRect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top };
        (rect.w > 0 && rect.h > 0).then_some(rect)
    }

    /// The part of the window one sees (without the invisible resize borders).
    pub fn visible_rect(h: isize) -> Option<DevRect> {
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

    /// The client area (what GPUI draws) on the screen.
    pub fn client_rect(h: isize) -> Option<DevRect> {
        use windows::Win32::Graphics::Gdi::ClientToScreen;
        use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
        let mut r = RECT::default();
        let mut origin = POINT::default();
        // SAFETY: reads this app's own window's client rectangle and its screen position.
        unsafe {
            GetClientRect(hwnd(h), &mut r).ok()?;
            if !ClientToScreen(hwnd(h), &mut origin).as_bool() {
                return None;
            }
        }
        let rect = DevRect { x: origin.x, y: origin.y, w: r.right - r.left, h: r.bottom - r.top };
        (rect.w > 0 && rect.h > 0).then_some(rect)
    }

    /// The thin line Windows 11 draws round the window, in `rgb`
    /// (`None`: no line).
    pub fn border_colour(h: isize, rgb: Option<u32>) {
        use windows::Win32::Graphics::Dwm::DWMWA_BORDER_COLOR;
        // A COLORREF is 0x00BBGGRR; DWMWA_COLOR_NONE is 0xFFFFFFFE.
        let value: u32 =
            rgb.map_or(0xFFFF_FFFE, |c| ((c & 0xff) << 16) | (c & 0xff00) | ((c >> 16) & 0xff));
        // SAFETY: sets a DWM attribute on this app's own window from a u32
        // that lives for the call.
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd(h),
                DWMWA_BORDER_COLOR,
                std::ptr::from_ref(&value).cast(),
                std::mem::size_of::<u32>() as u32,
            );
        }
    }

    pub fn is_maximized(h: isize) -> bool {
        // SAFETY: reads the state of this app's own window.
        unsafe { IsZoomed(hwnd(h)).as_bool() }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::DevRect;
    pub fn cloak(_: isize, _: bool) {}
    pub fn round_corners(_: isize, _: bool) {}
    pub fn topmost(_: isize) {}
    pub fn visible_rect(_: isize) -> Option<DevRect> {
        None
    }
    pub fn client_rect(_: isize) -> Option<DevRect> {
        None
    }
    pub fn border_colour(_: isize, _: Option<u32>) {}
    pub fn is_maximized(_: isize) -> bool {
        false
    }
}

pub use imp::*;
