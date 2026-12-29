//! The splash's own window: a layered, per-pixel-alpha window made, drawn
//! (on the CPU) and pumped by a thread of its own, paced by the compositor's
//! clock. It shares nothing with GPUI, so nothing the app does can hold it
//! up.
//!
//! It is as big as the card and its shadow, until the app is ready: then it
//! covers the app window, the card grows to that size, and the app comes out
//! under it and is seen through the loop. The mouse cursor that draws the
//! card is a tiny window of its own, so it can come from off the screen.

use std::time::Instant;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::{DWM_TIMING_INFO, DwmFlush, DwmGetCompositionTimingInfo};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetMonitorInfoW,
    HBITMAP, HDC, MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
    SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI,
    SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWL_EXSTYLE,
    GetWindowLongPtrW, GetWindowRect, HTCAPTION, IDC_ARROW, LoadCursorW, MSG, PM_REMOVE,
    PeekMessageW, RegisterClassW, SW_SHOWNOACTIVATE, SetWindowLongPtrW, ShowWindow,
    TranslateMessage, ULW_ALPHA, UPDATELAYEREDWINDOWINFO, UpdateLayeredWindowIndirect,
    WINDOW_EX_STYLE, WM_NCHITTEST, WM_NCLBUTTONDOWN, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use super::boot;
use super::card::{Body, Card, SIZE as CARD, Scene};
use super::cursor;
use super::pace::{FrameLog, FrameStat, frame_due, refresh_divisor};
use super::stage::{RADIUS, Stage};
use super::steps::{Look, StepId};
use super::timeline::{self, ASK_AT, AWAY, Course, FAILED_FOR, FLIGHT};
use super::win::{self, DevRect};

/// An app window with more pixels than this is not grown to: the loop opens
/// where the card is.
const MOST: i64 = 9_000_000;
/// The moment the splash is shown at when nothing may move.
const STILL: f32 = 50.;

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // The card can be dragged out of the way like a title bar.
    if msg == WM_NCHITTEST {
        return LRESULT(HTCAPTION as isize);
    }
    // SAFETY: the default handling for this thread's own window.
    unsafe { DefWindowProcW(h, msg, w, l) }
}

/// A 32-bit top-down bitmap selected into a memory DC.
struct Dib {
    dc: HDC,
    bitmap: HBITMAP,
    bits: *mut u8,
    len: usize,
}

impl Dib {
    fn new(w: usize, h: usize) -> Option<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        // SAFETY: a memory DC and a bitmap this struct owns (freed in Drop);
        // `bits` is set by CreateDIBSection to w × h × 4 bytes it owns.
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return None;
            }
            let made = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0);
            let Some(bitmap) = made.ok().filter(|_| !bits.is_null()) else {
                let _ = DeleteDC(dc);
                return None;
            };
            SelectObject(dc, bitmap.into());
            Some(Self { dc, bitmap, bits: bits.cast(), len: w * h * 4 })
        }
    }

    fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: the bitmap's pixels, `len` bytes, alive while self is.
        unsafe { std::slice::from_raw_parts_mut(self.bits, self.len) }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        // SAFETY: frees what `new` made.
        unsafe {
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}

/// Destroys the window however the thread's work ends.
struct Owned(HWND);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: this thread's own window.
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

fn dev_rect(r: RECT) -> DevRect {
    DevRect { x: r.left, y: r.top, w: (r.right - r.left).max(1), h: (r.bottom - r.top).max(1) }
}

/// Where the card goes: the middle of `around` when that is still on a
/// display, else of the main display; that display's scale and its right
/// edge.
fn placement(around: Option<DevRect>) -> (DevRect, f32, i32) {
    // SAFETY: plain queries about the displays, into locals.
    unsafe {
        let middle = around.map(|r| POINT { x: r.x + r.w / 2, y: r.y + r.h / 2 });
        let on = middle.map(|p| MonitorFromPoint(p, MONITOR_DEFAULTTONULL));
        let on = on.filter(|m| !m.is_invalid());
        let monitor =
            on.unwrap_or_else(|| MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY));
        let (mut dpi, mut dpi_y) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
        let scale = (dpi as f32 / 96.).clamp(0.5, 5.);
        let mut info =
            MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(monitor, &mut info);
        let area = around.filter(|_| on.is_some()).unwrap_or_else(|| dev_rect(info.rcWork));
        (area, scale, info.rcMonitor.right)
    }
}

/// The card's size in device pixels inside `area`: 560 × 320 at the
/// display's scale, or smaller to keep 32 px clear round it.
fn card_size(area: DevRect, scale: f32) -> (usize, usize) {
    let (w, h) = (area.w as f32 / scale, area.h as f32 / scale);
    let width = CARD.0.min(w - 64.).min((h - 64.) * CARD.0 / CARD.1).max(320.);
    ((width * scale).round() as usize, (width * CARD.1 / CARD.0 * scale).round() as usize)
}

fn refresh_interval() -> f32 {
    let mut timing = DWM_TIMING_INFO {
        cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32,
        ..Default::default()
    };
    // SAFETY: fills the struct it is given.
    let ok = unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut timing) }.is_ok();
    let rate = timing.rateRefresh;
    if ok && rate.uiNumerator > 0 && rate.uiDenominator > 0 {
        let hz = rate.uiNumerator as f32 / rate.uiDenominator as f32;
        if (20. ..=500.).contains(&hz) {
            return 1. / hz;
        }
    }
    1. / 60.
}

fn wait_for_compositor() {
    // SAFETY: waits for DWM's next composition; no arguments.
    if unsafe { DwmFlush() }.is_err() {
        std::thread::sleep(std::time::Duration::from_millis(16));
    }
}

/// Shows `dib` as the window's content at `alpha`; `to` moves the window to
/// there (and its new size) in the same step.
fn present(hwnd: HWND, dib: &Dib, (w, h): (usize, usize), alpha: f32, to: Option<POINT>) {
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: (alpha.clamp(0., 1.) * 255.).round() as u8,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    let size = SIZE { cx: w as i32, cy: h as i32 };
    let origin = POINT::default();
    let info = UPDATELAYEREDWINDOWINFO {
        cbSize: std::mem::size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
        hdcDst: HDC::default(),
        pptDst: to.as_ref().map_or(std::ptr::null(), std::ptr::from_ref),
        psize: &raw const size,
        hdcSrc: dib.dc,
        pptSrc: &raw const origin,
        crKey: COLORREF(0),
        pblend: &raw const blend,
        dwFlags: ULW_ALPHA,
        prcDirty: std::ptr::null(),
    };
    // SAFETY: shows the bitmap on this thread's own layered window; the
    // structs outlive the call.
    unsafe {
        let _ = UpdateLayeredWindowIndirect(hwnd, &raw const info);
    }
}

/// Handles the window's waiting messages; whether it was clicked.
fn pump() -> bool {
    let mut clicked = false;
    // SAFETY: drains this thread's own message queue.
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            clicked |= msg.message == WM_NCLBUTTONDOWN;
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    clicked
}

/// From the moment the card leaves, clicks go through it to the app.
fn let_clicks_through(hwnd: HWND) {
    // SAFETY: changes a style of this thread's own window.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | WS_EX_TRANSPARENT.0 as isize);
    }
}

/// Makes a layered window (destroyed by [`Owned`]) at `at`, not shown yet.
fn layered(class: PCWSTR, at: DevRect, more: WINDOW_EX_STYLE) -> Result<Owned, String> {
    // SAFETY: registers this module's window class (again is harmless) and
    // makes a window of the calling thread.
    unsafe {
        let instance = GetModuleHandleW(None).unwrap_or_default();
        let kind = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&kind);
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | more,
            class,
            w!("Bhippi OS is starting"),
            WS_POPUP,
            at.x,
            at.y,
            at.w,
            at.h,
            None,
            None,
            Some(instance.into()),
            None,
        )
    }
    .map(Owned)
    .map_err(|err| format!("no window: {err}"))
}

/// Waits until a frame begun at `work` has been up for its time.
fn next_frame(work: Instant, interval: f32, divisor: u32) {
    loop {
        wait_for_compositor();
        if frame_due(work.elapsed().as_secs_f32(), interval, divisor) {
            return;
        }
    }
}

/// The window over the app window while the card grows to it and opens.
struct Over {
    dib: Dib,
    at: DevRect,
    /// The card's corner, and the app window, in this window's pixels.
    card: (f32, f32),
    app: DevRect,
}

impl Over {
    /// Over the app window `app` and the card at `card`; `None` when it
    /// cannot be made.
    fn new(app: isize, card: DevRect) -> Option<Self> {
        let app = win::visible_rect(app).unwrap_or(card);
        let (x, y) = (app.x.min(card.x), app.y.min(card.y));
        let right = (app.x + app.w).max(card.x + card.w);
        let foot = (app.y + app.h).max(card.y + card.h);
        let at = DevRect { x, y, w: right - x, h: foot - y };
        // Too much to draw: only over the card itself.
        let (at, app) =
            if i64::from(at.w) * i64::from(at.h) > MOST { (card, card) } else { (at, app) };
        Some(Self {
            dib: Dib::new(at.w as usize, at.h as usize)?,
            at,
            card: ((card.x - at.x) as f32, (card.y - at.y) as f32),
            app: DevRect { x: app.x - at.x, y: app.y - at.y, ..app },
        })
    }

    fn body(&self, f: f32, radius: f32) -> Body {
        let a = self.app;
        // Windows rounds a window's corners by 8 at 100 %.
        let radius = radius * timeline::mix(1., 8. / RADIUS, timeline::grown(f));
        Body { card: self.card, app: (a.x as f32, a.y as f32, a.w as f32, a.h as f32), radius }
    }
}

/// The cursor's window.
struct Pointer {
    window: Owned,
    dib: Dib,
    side: usize,
    tip: i32,
}

impl Pointer {
    fn new(scale: f32) -> Option<Self> {
        let (side, tip, picture) = cursor::picture(scale);
        let mut dib = Dib::new(side, side)?;
        dib.bytes().copy_from_slice(&picture);
        let at = DevRect { x: -32000, y: -32000, w: side as i32, h: side as i32 };
        let window = layered(w!("BhippiSplashPointer"), at, WS_EX_TRANSPARENT).ok()?;
        Some(Self { window, dib, side, tip })
    }

    /// Puts its tip at `x`, `y` on the screen.
    fn go(&self, x: f32, y: f32) {
        let to = POINT { x: x.round() as i32 - self.tip, y: y.round() as i32 - self.tip };
        present(self.window.0, &self.dib, (self.side, self.side), 1., Some(to));
    }
}

/// Makes the splash and plays it until the app is out from behind it.
pub fn run(around: Option<DevRect>) -> Result<(), String> {
    win::hurry();
    // SAFETY: changes only this thread: it counts in real pixels.
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let motion = crate::shell::bubble::animations_on();
    let (area, scale, screen_end) = placement(around);
    let (card_w, card_h) = card_size(area, scale);
    let mut card = Card::new(card_w, card_h);
    let stage = Stage::new(card_w, card_h, scale);
    let mut dib = Dib::new(stage.w, stage.h).ok_or("no bitmap")?;
    let (stage_w, stage_h) = (stage.w as i32, stage.h as i32);
    let at = DevRect {
        x: area.x + (area.w - stage_w) / 2,
        y: area.y + (area.h - stage_h) / 2,
        w: stage_w,
        h: stage_h,
    };
    let hwnd = layered(w!("BhippiSplash"), at, WINDOW_EX_STYLE::default())?;

    let interval = refresh_interval();
    let divisor = refresh_divisor(interval);
    let mut log = FrameLog::from_env();
    // The splash's clock starts when its first frame shows.
    let mut born: Option<(Instant, f32)> = None;
    let mut failed_at: Option<f32> = None;
    let mut over_at: Option<f32> = None;
    let mut fly_from: Option<f32> = None;
    let mut over: Option<Over> = None;
    let mut out = false;
    let mut last = Instant::now();
    let mut course = Course::default();
    let mut pointer = if motion { Pointer::new(scale) } else { None };
    let unit = card_w as f32 / CARD.0;
    let corner = (at.x + stage.margin as i32, at.y + stage.margin as i32);
    loop {
        let work = Instant::now();
        let clicked = pump();
        let state = boot::snapshot();
        let now = boot::now();
        let since = born.map_or(0., |(at, _)| at.elapsed().as_secs_f32());
        let t = if motion { since } else { STILL };
        let dt = (work - last).as_secs_f32();
        let ready = state.app.is_some();
        // Gone without its ending: the splash was turned off, or the app
        // window was shown without it.
        if !out && (state.over || boot::was_shown()) {
            over_at.get_or_insert(since);
        }

        let mut steps = state.steps;
        if ready {
            steps.leave(StepId::Agents);
        }
        let looks = steps.looks(now);
        course.follow(t, looks.map(|look| ready || look == Look::Done), !motion);
        // The app's readiness on this clock (it may beat the first frame).
        let started = born.map_or(now, |(_, at)| at);
        if let (Some((_, at)), Some(told)) = (state.app, course.finished())
            && over_at.is_none()
        {
            fly_from.get_or_insert(if motion {
                timeline::flight_from((at - started).max(0.), told)
            } else {
                since
            });
        }
        let passed = fly_from.map_or(-1., |from| since - from);
        let f = (passed / FLIGHT).clamp(0., 1.);

        if passed > 0. && motion && over.is_none() && over_at.is_none() {
            // From here on the window lies over the app window, and clicks
            // go through it.
            let_clicks_through(hwnd.0);
            let mut place = RECT::default();
            // SAFETY: reads this thread's own window's rectangle (the card
            // may have been dragged).
            let known = unsafe { GetWindowRect(hwnd.0, &mut place) }.is_ok();
            let (place, m) = (if known { dev_rect(place) } else { at }, stage.margin as i32);
            let from =
                DevRect { x: place.x + m, y: place.y + m, w: card_w as i32, h: card_h as i32 };
            over = state.app.and_then(|(app, _)| Over::new(app, from));
        }
        let (status, holding) = (steps.status(now, ready), steps.holding(now));
        let scene = Scene {
            t,
            still: !motion,
            course: &course,
            line: StepId::told(course.lit().len()),
            status: &status,
            holding: holding.as_deref(),
            version: env!("CARGO_PKG_VERSION"),
        };
        let mut alpha = 1.;
        let drawn;
        if let Some(over) = &mut over {
            let body = over.body(f, RADIUS * scale);
            let size = (over.at.w as usize, over.at.h as usize);
            card.fly(over.dib.bytes(), size.0, f, &body, &scene);
            drawn = work.elapsed().as_secs_f32();
            present(hwnd.0, &over.dib, size, 1., Some(POINT { x: over.at.x, y: over.at.y }));
        } else {
            let leaving = over_at.map_or(passed, |from| since - from);
            alpha = timeline::fade(leaving, motion);
            card.draw(dib.bytes(), &stage, &scene);
            drawn = work.elapsed().as_secs_f32();
            present(hwnd.0, &dib, (stage.w, stage.h), alpha, None);
        }
        if let Some(arrow) = &pointer {
            let end = (screen_end - corner.0) as f32 / unit;
            let (x, y) = timeline::cursor(t, CARD, end);
            arrow.go(corner.0 as f32 + x * unit, corner.1 as f32 + y * unit);
            if t > AWAY || over_at.is_some() {
                pointer = None;
            }
        }
        let took = work.elapsed().as_secs_f32();
        let sys_ms = (took - drawn) * 1000.;
        if born.is_none() {
            // SAFETY: shows this thread's own window without activating it.
            unsafe {
                let _ = ShowWindow(hwnd.0, SW_SHOWNOACTIVATE);
            }
            if let Some(arrow) = &pointer {
                // SAFETY: the same for the cursor's window, above the card.
                unsafe {
                    let _ = ShowWindow(arrow.window.0, SW_SHOWNOACTIVATE);
                }
            }
            born = Some((Instant::now(), boot::now()));
        } else {
            if let Some(log) = &mut log {
                let work_ms = took * 1000.;
                log.push(FrameStat { at: now, dt, finale: passed, work_ms, sys_ms });
            }
        }
        last = work;

        // The app comes out once the card covers its window.
        if let Some((app, _)) = state.app
            && !out
            && over_at.is_none()
            && passed >= 0.
            && (f >= ASK_AT || over.is_none())
        {
            out = true;
            let_clicks_through(hwnd.0);
            win::cloak(app, false);
            boot::shown();
        }
        if alpha <= 0. || f >= 1. || (out && !motion) {
            break;
        }
        if looks.contains(&Look::Failed) {
            let from = *failed_at.get_or_insert(since);
            if clicked || since - from > FAILED_FOR {
                break;
            }
        }
        next_frame(work, interval, divisor);
    }
    if let Some(log) = &log {
        log.write();
    }
    Ok(())
}
