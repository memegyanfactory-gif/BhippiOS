//! The Win32 side of the launch splash: hiding the app window from view
//! while it loads (DWM cloaking keeps it drawing), rounding and lifting the
//! splash window, moving it, and cutting the hole the app shows through.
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

/// How far a window's frame reaches past its client area on each side
/// (left, top, right, bottom), in device pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Insets(pub i32, pub i32, pub i32, pub i32);

impl Insets {
    /// The frame between `window` (its whole rectangle) and `client`.
    pub fn between(window: DevRect, client: DevRect) -> Self {
        Self(
            client.x - window.x,
            client.y - window.y,
            window.x + window.w - client.x - client.w,
            window.y + window.h - client.y - client.h,
        )
    }

    /// The window rectangle whose client area is `client`.
    pub fn around(self, client: DevRect) -> DevRect {
        DevRect {
            x: client.x - self.0,
            y: client.y - self.1,
            w: client.w + self.0 + self.2,
            h: client.h + self.1 + self.3,
        }
    }
}

impl DevRect {
    /// `self` moved and resized `t` of the way to `to`.
    pub fn lerp(self, to: Self, t: f32) -> Self {
        let mix = |a: i32, b: i32| (a as f32 + (b - a) as f32 * t).round() as i32;
        Self {
            x: mix(self.x, to.x),
            y: mix(self.y, to.y),
            w: mix(self.w, to.w),
            h: mix(self.h, to.h),
        }
    }
}

#[cfg(windows)]
mod imp {
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::Graphics::Dwm::{
        DWM_WINDOW_CORNER_PREFERENCE, DWMWA_CLOAK, DWMWA_EXTENDED_FRAME_BOUNDS,
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND, DwmGetWindowAttribute,
        DwmSetWindowAttribute,
    };
    use windows::Win32::Graphics::Gdi::{
        CombineRgn, CreatePolygonRgn, CreateRectRgn, DeleteObject, RGN_DIFF, SetWindowRgn, WINDING,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, HWND_TOPMOST, IsZoomed, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER,
        SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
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
        window_rect(h)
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

    pub fn window_rect(h: isize) -> Option<DevRect> {
        let mut r = RECT::default();
        // SAFETY: reads this app's own window's rectangle into `r`.
        unsafe { GetWindowRect(hwnd(h), &mut r) }.ok()?;
        rect_of(r)
    }

    pub fn place(h: isize, rect: DevRect) {
        // SAFETY: moves and sizes this app's own window; no z-order change, no activation.
        unsafe {
            let _ = SetWindowPos(
                hwnd(h),
                None,
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE,
            );
        }
    }

    /// Draws the window now (GPUI paints on WM_PAINT), so a moved or
    /// resized window shows its new picture at once.
    pub fn redraw_now(h: isize) {
        use windows::Win32::Graphics::Gdi::{RDW_INVALIDATE, RDW_UPDATENOW, RedrawWindow};
        // SAFETY: asks this app's own window to repaint.
        unsafe {
            let _ = RedrawWindow(Some(hwnd(h)), None, None, RDW_INVALIDATE | RDW_UPDATENOW);
        }
    }

    pub fn is_maximized(h: isize) -> bool {
        // SAFETY: reads the state of this app's own window.
        unsafe { IsZoomed(hwnd(h)).as_bool() }
    }

    /// The window's client area (`client`, in window pixels) minus `hole`
    /// (a polygon in window pixels); `None` gives the window back its whole
    /// area. The invisible frame is left out, or Windows would paint it.
    pub fn cut_hole(h: isize, client: DevRect, hole: Option<&[(i32, i32)]>) {
        // SAFETY: GDI regions this function owns until SetWindowRgn takes the
        // combined one (the system frees it then); the hole is deleted here.
        unsafe {
            let Some(hole) = hole.filter(|points| points.len() >= 3) else {
                SetWindowRgn(hwnd(h), None, true);
                return;
            };
            let points: Vec<POINT> = hole.iter().map(|&(x, y)| POINT { x, y }).collect();
            let region =
                CreateRectRgn(client.x, client.y, client.x + client.w, client.y + client.h);
            let cut = CreatePolygonRgn(&points, WINDING);
            CombineRgn(Some(region), Some(region), Some(cut), RGN_DIFF);
            let _ = DeleteObject(cut.into());
            SetWindowRgn(hwnd(h), Some(region), true);
        }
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
    pub fn window_rect(_: isize) -> Option<DevRect> {
        None
    }
    pub fn client_rect(_: isize) -> Option<DevRect> {
        None
    }
    pub fn border_colour(_: isize, _: Option<u32>) {}
    pub fn place(_: isize, _: DevRect) {}
    pub fn redraw_now(_: isize) {}
    pub fn is_maximized(_: isize) -> bool {
        false
    }
    pub fn cut_hole(_: isize, _: DevRect, _: Option<&[(i32, i32)]>) {}
}

pub use imp::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rects_glide_to_their_target() {
        let card = DevRect { x: 500, y: 300, w: 940, h: 560 };
        let main = DevRect { x: 100, y: 50, w: 1360, h: 860 };
        assert_eq!(card.lerp(main, 0.), card);
        assert_eq!(card.lerp(main, 1.), main);
        assert_eq!(card.lerp(main, 0.5), DevRect { x: 300, y: 175, w: 1150, h: 710 });
    }

    #[test]
    fn frames_wrap_client_areas() {
        let window = DevRect { x: 492, y: 300, w: 956, h: 569 };
        let client = DevRect { x: 500, y: 300, w: 940, h: 561 };
        let insets = Insets::between(window, client);
        assert_eq!(insets, Insets(8, 0, 8, 8));
        assert_eq!(insets.around(client), window);
    }
}
