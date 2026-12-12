//! The agent marker's window (plan SW15): a click-through, non-activating
//! layered popup owned by the app's window, so it sits above the tab's
//! native WebView2 window without touching the page. Flat look: a Bhippi-green
//! ring round the element and a green gradient pill with white words.
//! Lives on the browser thread (the engine owns it).

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, ClientToScreen, CreateCompatibleDC, CreateDIBSection,
    CreateFontW, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CALCRECT, DT_LEFT, DT_SINGLELINE, DT_VCENTER,
    DeleteDC, DeleteObject, DrawTextW, FW_SEMIBOLD, GdiFlush, HBITMAP, HDC, HFONT, HGDIOBJ,
    OUT_DEFAULT_PRECIS, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, KillTimer, RegisterClassW, SW_HIDE,
    SW_SHOWNOACTIVATE, SetTimer, ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::w;

use crate::mark::{MarkLayout, PageMark, layout};
use crate::{PhysRect, TabId};

/// The timer that hides the marker when its hold ends.
pub(crate) const HIDE_TIMER: usize = 0xB41;

const GREEN: [u8; 3] = [0x3B, 0xE4, 0x7A];
const PILL_LEFT: [u8; 3] = [0x14, 0x90, 0x4A];
const PILL_RIGHT: [u8; 3] = [0x0B, 0x66, 0x34];

pub(crate) struct Marker {
    hwnd: HWND,
    /// The tab and mark shown (or waiting for its tab to be shown).
    current: Option<(TabId, PageMark)>,
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: default handling for the marker's own window.
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

impl Marker {
    pub(crate) fn new(owner: isize) -> Option<Self> {
        // SAFETY: a window class and a popup window this thread owns.
        unsafe {
            let instance = GetModuleHandleW(None).ok()?;
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: instance.into(),
                lpszClassName: w!("BhippiBrowserMarker"),
                ..Default::default()
            };
            RegisterClassW(&class);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("BhippiBrowserMarker"),
                w!("Bhippi agent marker"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                Some(HWND(owner as *mut _)),
                None,
                Some(instance.into()),
                None,
            )
            .ok()?;
            Some(Self { hwnd, current: None })
        }
    }

    pub(crate) fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Shows `mark` on `tab` (drawn now if that tab is the shown one), or
    /// clears it.
    pub(crate) fn set(
        &mut self,
        owner: isize,
        shown: Option<(TabId, PhysRect)>,
        tab: TabId,
        mark: Option<PageMark>,
    ) {
        match mark {
            Some(mark) => {
                // SAFETY: a timer on the marker's own window.
                unsafe {
                    SetTimer(Some(self.hwnd), HIDE_TIMER, mark.hold_ms.max(200), None);
                }
                self.current = Some((tab, mark));
                self.redraw(owner, shown);
            }
            None => {
                if self.current.as_ref().is_some_and(|(t, _)| *t == tab) {
                    self.clear();
                }
            }
        }
    }

    /// The hold ended.
    pub(crate) fn clear(&mut self) {
        self.current = None;
        // SAFETY: the marker's own window and timer.
        unsafe {
            let _ = KillTimer(Some(self.hwnd), HIDE_TIMER);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    /// Re-places the marker after the tab moved, resized or was hidden.
    pub(crate) fn redraw(&mut self, owner: isize, shown: Option<(TabId, PhysRect)>) {
        let Some((tab, mark)) = &self.current else { return };
        let view = match shown {
            Some((id, rect)) if id == *tab => rect,
            _ => {
                // SAFETY: hiding the marker's own window.
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
                return;
            }
        };
        let scale = mark.dpr.clamp(1., 4.) as f32;
        let Some(font) = Font::new(scale) else { return };
        let label: Vec<u16> = mark.label.encode_utf16().collect();
        let text_w = font.measure(&label);
        let (pad_l, dot, gap, pad_r) = (10. * scale, 6. * scale, 7. * scale, 12. * scale);
        let pill_h = (24. * scale).round() as i32;
        let pill_w = (pad_l + dot + gap + text_w as f32 + pad_r).round() as i32;
        let Some(l) = layout(view, mark, (pill_w, pill_h)) else {
            // SAFETY: hiding the marker's own window.
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            return;
        };
        let (w, h) = (l.window.2 - l.window.0, l.window.3 - l.window.1);
        let Some(mut dib) = Dib::new(w, h) else { return };
        draw(&mut dib, &l, &font, &label, scale, (pad_l, dot, gap));
        let mut at = POINT { x: l.window.0, y: l.window.1 };
        // SAFETY: the app's window (to map its client point) and the
        // marker's own layered window and pixels.
        unsafe {
            let _ = ClientToScreen(HWND(owner as *mut _), &mut at);
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let size = SIZE { cx: w, cy: h };
            let src = POINT::default();
            let _ = UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&at),
                Some(&size),
                Some(dib.dc),
                Some(&src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
    }
}

impl Drop for Marker {
    fn drop(&mut self) {
        // SAFETY: the marker's own window.
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// The ring and the pill, premultiplied BGRA.
fn draw(
    dib: &mut Dib,
    l: &MarkLayout,
    font: &Font,
    label: &[u16],
    scale: f32,
    pill: (f32, f32, f32),
) {
    let (pad_l, dot, gap) = pill;
    let (pl, pt, pr, pb) = (l.pill.0 as f32, l.pill.1 as f32, l.pill.2 as f32, l.pill.3 as f32);
    let pill_r = (pb - pt) / 2.;
    // The pill's gradient first, opaque, so the words are drawn onto it.
    let w = dib.w;
    for (i, px) in dib.bytes().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i as i32 % w) as f32 + 0.5, (i as i32 / w) as f32 + 0.5);
        if x >= pl && x < pr && y >= pt && y < pb {
            let k = ((x - pl) / (pr - pl)).clamp(0., 1.);
            let c: [u8; 3] = std::array::from_fn(|j| {
                (f32::from(PILL_LEFT[j]) + (f32::from(PILL_RIGHT[j]) - f32::from(PILL_LEFT[j])) * k)
                    .round() as u8
            });
            px.copy_from_slice(&[c[2], c[1], c[0], 255]);
        } else {
            px.copy_from_slice(&[0, 0, 0, 0]);
        }
    }
    // SAFETY: GDI text into this DIB with a font this function selects back.
    unsafe {
        let old = SelectObject(dib.dc, HGDIOBJ(font.handle.0));
        SetBkMode(dib.dc, TRANSPARENT);
        SetTextColor(dib.dc, COLORREF(0x00FF_FFFF));
        let mut text = label.to_vec();
        let mut rect = RECT {
            left: (pl + pad_l + dot + gap) as i32,
            top: l.pill.1,
            right: l.pill.2,
            bottom: l.pill.3,
        };
        DrawTextW(dib.dc, &mut text, &mut rect, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        SelectObject(dib.dc, old);
        let _ = GdiFlush();
    }
    let ring = (l.ring.0 as f32, l.ring.1 as f32, l.ring.2 as f32, l.ring.3 as f32);
    let ring_r = 6. * scale;
    let stroke = 2. * scale.min(1.5);
    let (dot_x, dot_y) = (pl + pad_l + dot / 2., (pt + pb) / 2.);
    for (i, px) in dib.bytes().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i as i32 % w) as f32 + 0.5, (i as i32 / w) as f32 + 0.5);
        let in_pill = coverage(x, y, (pl, pt, pr, pb), pill_r);
        if in_pill > 0. {
            let mut c = [f32::from(px[2]), f32::from(px[1]), f32::from(px[0])];
            let d = ((x - dot_x).powi(2) + (y - dot_y).powi(2)).sqrt();
            let core = (dot / 2. + 0.5 - d).clamp(0., 1.);
            for v in &mut c {
                *v += (255. - *v) * core;
            }
            px.copy_from_slice(&[
                (c[2] * in_pill).round() as u8,
                (c[1] * in_pill).round() as u8,
                (c[0] * in_pill).round() as u8,
                (255. * in_pill).round() as u8,
            ]);
            continue;
        }
        // The ring: a flat green stroke and a faint green tint inside.
        let outer = coverage(x, y, ring, ring_r);
        let inner = coverage(
            x,
            y,
            (ring.0 + stroke, ring.1 + stroke, ring.2 - stroke, ring.3 - stroke),
            (ring_r - stroke).max(0.),
        );
        let line = (outer - inner).clamp(0., 1.);
        let a = line + inner * 0.10;
        // Everything else (including the pill's cut corners) is clear.
        px.copy_from_slice(&[
            (f32::from(GREEN[2]) * a).round() as u8,
            (f32::from(GREEN[1]) * a).round() as u8,
            (f32::from(GREEN[0]) * a).round() as u8,
            (255. * a).round() as u8,
        ]);
    }
}

/// How much of the pixel centred at `(x, y)` a rounded rectangle covers.
fn coverage(x: f32, y: f32, (l, t, r, b): (f32, f32, f32, f32), radius: f32) -> f32 {
    if r <= l || b <= t {
        return 0.;
    }
    let radius = radius.min((r - l) / 2.).min((b - t) / 2.);
    let cx = x.clamp(l + radius, r - radius);
    let cy = y.clamp(t + radius, b - radius);
    let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
    (radius + 0.5 - d).clamp(0., 1.)
}

struct Font {
    handle: HFONT,
    dc: HDC,
}

impl Font {
    fn new(scale: f32) -> Option<Self> {
        // SAFETY: a font and a memory DC this struct frees.
        unsafe {
            let handle = CreateFontW(
                -(12.5 * scale).round() as i32,
                0,
                0,
                0,
                FW_SEMIBOLD.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                0,
                w!("Segoe UI"),
            );
            if handle.is_invalid() {
                return None;
            }
            let dc = CreateCompatibleDC(None);
            Some(Self { handle, dc })
        }
    }

    fn measure(&self, text: &[u16]) -> i32 {
        let mut rect = RECT::default();
        let mut text = text.to_vec();
        // SAFETY: measuring with this font in this struct's own DC.
        unsafe {
            let old = SelectObject(self.dc, HGDIOBJ(self.handle.0));
            DrawTextW(self.dc, &mut text, &mut rect, DT_CALCRECT | DT_SINGLELINE);
            SelectObject(self.dc, old);
        }
        rect.right
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        // SAFETY: frees what `new` made.
        unsafe {
            let _ = DeleteObject(HGDIOBJ(self.handle.0));
            let _ = DeleteDC(self.dc);
        }
    }
}

/// A 32-bit top-down DIB selected into a memory DC.
struct Dib {
    dc: HDC,
    bitmap: HBITMAP,
    bits: *mut u8,
    w: i32,
    h: i32,
}

impl Dib {
    fn new(w: i32, h: i32) -> Option<Self> {
        if w <= 0 || h <= 0 || w > 8192 || h > 8192 {
            return None;
        }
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
        let mut bits = std::ptr::null_mut();
        // SAFETY: a memory DC and DIB this struct owns (freed in Drop).
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return None;
            }
            let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            else {
                let _ = DeleteDC(dc);
                return None;
            };
            if bits.is_null() {
                let _ = DeleteObject(bitmap.into());
                let _ = DeleteDC(dc);
                return None;
            }
            SelectObject(dc, bitmap.into());
            Some(Self { dc, bitmap, bits: bits.cast(), w, h })
        }
    }

    fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: the DIB's pixels, w × h × 4 bytes, alive while self is.
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.w * self.h * 4) as usize) }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        // SAFETY: frees what `new` made.
        unsafe {
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}
