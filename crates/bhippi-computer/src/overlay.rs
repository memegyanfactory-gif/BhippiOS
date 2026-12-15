//! The "Bhippi is using your PC" overlay, in topmost windows of its own
//! (they show over other apps, where Bhippi's own window cannot):
//!
//! - a soft toxic-green glow along the primary monitor's edges, with two
//!   comets travelling round it (four thin click-through layered windows,
//!   one per edge, redrawn about 30 times a second while shown);
//! - a dark status pill at the top with a Stop button (its own layered
//!   window, the only part that takes clicks);
//! - a ripple where each of the agent's clicks lands (a small click-through
//!   window moved there), in black or white to suit the screen under it;
//! - a round white cloud under the pointer ([`crate::cloud`]) and a small
//!   label beside it saying what the agent is doing, light on dark screens
//!   and dark on light ones.
//!
//! All of them are left out of screen captures, so the agent's screenshots
//! do not show them. The look comes from [`crate::glow`].

use std::cell::RefCell;
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateDIBSection, CreateFontW,
    DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CALCRECT, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX,
    DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, DeleteDC, DeleteObject, DrawTextW, FW_MEDIUM,
    FW_NORMAL, FW_SEMIBOLD, GdiFlush, GetDC, GetDeviceCaps, HBITMAP, HDC, HGDIOBJ, LOGPIXELSX,
    OUT_DEFAULT_PRECIS, ReleaseDC, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, HWND_TOPMOST,
    IDC_ARROW, IDC_HAND, KillTimer, LoadCursorW, MA_NOACTIVATE, MSG, PostMessageW, RegisterClassW,
    SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE, SetCursor, SetTimer,
    SetWindowDisplayAffinity, SetWindowPos, ShowWindow, TranslateMessage, ULW_ALPHA,
    UpdateLayeredWindow, WDA_EXCLUDEFROMCAPTURE, WINDOW_EX_STYLE, WM_APP, WM_LBUTTONUP,
    WM_MOUSEACTIVATE, WM_SETCURSOR, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::cloud::{self, Mood};
use crate::draw::{self, Backdrop, Mark, Style, Tone};
use crate::glow;

/// The pill's words.
pub const BANNER: &str = "Bhippi is using your PC";
/// The hint after them.
pub const BANNER_HINT: &str = "Esc \u{d7}2 or move the mouse to stop";

const SHOW: u32 = WM_APP + 1;
const HIDE: u32 = WM_APP + 2;
/// A click landed: wparam x, lparam y (screen pixels).
const RIPPLE: u32 = WM_APP + 3;
const ACTION: u32 = WM_APP + 4;
/// Show the marks waiting in the slot: wparam is how long, in milliseconds.
const DRAW: u32 = WM_APP + 5;
/// Take the marks down.
const CLEAR: u32 = WM_APP + 6;
const TIMER: usize = 1;
/// Checks the marks' time and the Esc key while marks are shown.
const MARKS_TIMER: usize = 2;
const MARKS_MS: u32 = 100;
const FRAME_MS: u32 = 33;

/// The pill, in pixels at 100 % scale.
const PILL_W: f32 = 500.;
const PILL_H: f32 = 40.;
const PILL_TOP: f32 = 14.;
const STOP_W: f32 = 62.;
/// #161618 and the Stop button's #E5484D, as BGR.
const PILL_BG: [u8; 3] = [0x18, 0x16, 0x16];
const STOP_BG: [u8; 3] = [0x4D, 0x48, 0xE5];

/// What the agent's Stop button does (set by the controller).
pub type OnStop = Arc<dyn Fn() + Send + Sync>;

/// The overlay's windows, on their own thread.
pub struct Overlay {
    /// The pill's window: it gets the commands and runs the animation.
    hwnd: isize,
    /// The marks the next [`DRAW`] shows.
    marks: Slot,
}

type Slot = Arc<Mutex<Option<(Vec<Mark>, Backdrop)>>>;

impl Overlay {
    /// Creates the (hidden) overlay windows.
    pub fn start(on_stop: OnStop) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        let marks = Slot::default();
        let slot = marks.clone();
        std::thread::Builder::new()
            .name("bhippi-computer-overlay".into())
            .spawn(move || run(&tx, on_stop, slot))
            .map_err(|e| e.to_string())?;
        let hwnd = rx.recv().map_err(|_| "the overlay thread ended".to_string())??;
        Ok(Self { hwnd, marks })
    }

    /// Draws the marks over the screen for `time` (replacing earlier ones),
    /// in black or white to suit the `backdrop` (a small picture of the
    /// screen as it is now). They take no clicks or focus, stay out of
    /// screenshots, and go at once when the user presses Esc.
    pub fn draw(&self, marks: Vec<Mark>, backdrop: Backdrop, time: Duration) {
        *self.marks.lock().unwrap_or_else(PoisonError::into_inner) = Some((marks, backdrop));
        self.post(DRAW, time.as_millis() as usize, 0);
    }

    /// Takes the drawn marks down.
    pub fn clear_marks(&self) {
        self.post(CLEAR, 0, 0);
    }

    pub fn indicate(&self, action: glow::Action) {
        self.post(ACTION, action as usize, 0);
    }

    pub fn show(&self) {
        self.post(SHOW, 0, 0);
    }

    pub fn hide(&self) {
        self.post(HIDE, 0, 0);
    }

    /// A ripple at the screen point `(x, y)`.
    pub fn ripple(&self, x: i32, y: i32) {
        self.post(RIPPLE, x as usize, y as isize);
    }

    fn post(&self, message: u32, wparam: usize, lparam: isize) {
        // SAFETY: posting to the overlay's own window.
        let _ = unsafe {
            PostMessageW(Some(crate::win::hwnd(self.hwnd)), message, WPARAM(wparam), LPARAM(lparam))
        };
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
        // SAFETY: a memory DC and a DIB this struct owns (freed in Drop);
        // CreateDIBSection points `bits` at w × h × 4 bytes it owns.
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

/// One layered window and its pixels.
struct Layer {
    hwnd: HWND,
    dib: Dib,
    x: i32,
    y: i32,
}

impl Layer {
    fn new(class: PCWSTR, extra: WINDOW_EX_STYLE, x: i32, y: i32, w: i32, h: i32) -> Option<Self> {
        let dib = Dib::new(w.max(1), h.max(1))?;
        // SAFETY: a window of a class this thread registered.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | extra,
                class,
                &HSTRING::from("Bhippi computer use"),
                WS_POPUP,
                x,
                y,
                w,
                h,
                None,
                None,
                GetModuleHandleW(None).ok().map(Into::into),
                None,
            )
        }
        .ok()?;
        // SAFETY: keeps this thread's own window out of screenshots. Debug
        // builds may lift it so the `pointer_badge` example can photograph
        // the badge; release builds always exclude it.
        let visible_in_capture = cfg!(debug_assertions)
            && std::env::var_os("BHIPPI_OVERLAY_VISIBLE_IN_CAPTURE").is_some();
        if !visible_in_capture {
            unsafe {
                let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            }
        }
        Some(Self { hwnd, dib, x, y })
    }

    /// Shows the pixels (premultiplied BGRA) at the layer's place.
    fn present(&mut self) {
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let at = POINT { x: self.x, y: self.y };
        let origin = POINT::default();
        let size = SIZE { cx: self.dib.w, cy: self.dib.h };
        // SAFETY: shows the DIB on this thread's own layered window.
        unsafe {
            let _ = GdiFlush();
            let _ = UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&raw const at),
                Some(&raw const size),
                Some(self.dib.dc),
                Some(&raw const origin),
                COLORREF(0),
                Some(&raw const blend),
                ULW_ALPHA,
            );
        }
    }

    fn show(&self, on: bool) {
        // SAFETY: this thread's own window.
        unsafe {
            if on {
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(HWND_TOPMOST),
                    self.x,
                    self.y,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOSIZE,
                );
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            } else {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }
}

struct State {
    pill: Layer,
    badge: Option<Layer>,
    action: Option<(glow::Action, Instant)>,
    drawn: Option<(glow::Action, Tone)>,
    /// The drawn badge pill's size (the layer also holds its shadow).
    badge_size: (i32, i32),
    scale: f32,
    visible: bool,
    edges: Vec<Layer>,
    ripple: Option<Layer>,
    /// The cloud under the pointer while the agent is in control, so the
    /// person watching sees where it is and what it is doing.
    cloud: Option<Layer>,
    motion: cloud::Motion,
    /// When the last frame was, for the cloud's motion.
    last: Instant,
    /// What is behind the pointer, and where and when that was last read.
    tone: Tone,
    tone_read: Option<((i32, i32), Instant)>,
    /// Where the badge was last put (pointer position), to skip idle moves.
    badge_at: Option<(i32, i32)>,
    /// The latest click: when, and where (screen pixels).
    click: Option<(Instant, i32, i32)>,
    since: Instant,
    screen: (f32, f32),
    /// The Stop button, in the pill's pixels.
    stop: RECT,
    on_stop: OnStop,
    slot: Slot,
    /// The drawn marks' window and when they go.
    marks: Option<(Layer, Instant)>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn run(tx: &mpsc::Sender<Result<isize, String>>, on_stop: OnStop, slot: Slot) {
    let (sw, sh) = crate::control::primary_size();
    let (sw, sh) = (sw as i32, sh as i32);
    // SAFETY: the screen DC, released at once.
    let scale = unsafe {
        let screen = GetDC(None);
        let dpi = GetDeviceCaps(Some(screen), LOGPIXELSX);
        ReleaseDC(None, screen);
        if dpi > 0 { dpi as f32 / 96. } else { 1. }
    };
    // SAFETY: window classes owned by this thread.
    unsafe {
        let instance = GetModuleHandleW(None).ok().map(Into::into);
        for (name, proc) in [
            (w!("BhippiComputerGlow"), glow_proc as unsafe extern "system" fn(_, _, _, _) -> _),
            (w!("BhippiComputerPill"), pill_proc),
        ] {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: instance.unwrap_or_default(),
                lpszClassName: name,
                ..Default::default()
            });
        }
    }
    let glow_class = w!("BhippiComputerGlow");
    let band = (glow::GLOW_PX as f32 * scale).round() as i32;
    let edges: Vec<Layer> = [
        (0, 0, sw, band),
        (0, sh - band, sw, band),
        (0, band, band, sh - 2 * band),
        (sw - band, band, band, sh - 2 * band),
    ]
    .into_iter()
    .filter_map(|(x, y, w, h)| Layer::new(glow_class, WS_EX_TRANSPARENT, x, y, w, h))
    .collect();
    let rsize = ((glow::RIPPLE_MAX_PX + 8.) * 2. * scale).round() as i32;
    let ripple = Layer::new(glow_class, WS_EX_TRANSPARENT, 0, 0, rsize, rsize);
    let csize = (cloud::SIZE * scale).round() as i32;
    let cloud = Layer::new(glow_class, WS_EX_TRANSPARENT, 0, 0, csize, csize);
    let (pw, ph) = ((PILL_W * scale).round() as i32, (PILL_H * scale).round() as i32);
    let Some(mut pill) = Layer::new(
        w!("BhippiComputerPill"),
        WINDOW_EX_STYLE(0),
        (sw - pw) / 2,
        (PILL_TOP * scale).round() as i32,
        pw,
        ph,
    ) else {
        let _ = tx.send(Err("the overlay window could not be made".into()));
        return;
    };
    let (bw, bh) = badge_layer_size(scale);
    let badge = Layer::new(glow_class, WS_EX_TRANSPARENT, 0, 0, bw, bh);
    let stop = draw_pill(&mut pill.dib, scale);
    pill.present();
    let hwnd = pill.hwnd;
    STATE.with_borrow_mut(|s| {
        *s = Some(State {
            pill,
            badge,
            action: None,
            drawn: None,
            badge_size: (0, 0),
            scale,
            visible: false,
            edges,
            ripple,
            cloud,
            motion: cloud::Motion::default(),
            last: Instant::now(),
            tone: Tone::Dark,
            tone_read: None,
            badge_at: None,
            click: None,
            since: Instant::now(),
            screen: (sw as f32, sh as f32),
            stop,
            on_stop,
            slot,
            marks: None,
        });
    });
    let _ = tx.send(Ok(hwnd.0 as isize));
    // SAFETY: this thread's message loop.
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

unsafe extern "system" fn glow_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: the default handling for this thread's own window.
    unsafe { DefWindowProcW(h, msg, w, l) }
}

unsafe extern "system" fn pill_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        SHOW => {
            STATE.with_borrow_mut(|s| {
                if let Some(s) = s {
                    s.visible = true;
                    s.since = Instant::now();
                    frame(s);
                    for edge in &s.edges {
                        edge.show(true);
                    }
                    s.pill.show(true);
                }
            });
            // SAFETY: a timer on this thread's own window.
            unsafe {
                SetTimer(Some(window), TIMER, FRAME_MS, None);
            }
            LRESULT(0)
        }
        HIDE => {
            // SAFETY: this thread's own window's timer.
            unsafe {
                let _ = KillTimer(Some(window), TIMER);
            }
            STATE.with_borrow_mut(|s| {
                if let Some(s) = s {
                    for edge in &s.edges {
                        edge.show(false);
                    }
                    if let Some(ripple) = &s.ripple {
                        ripple.show(false);
                    }
                    if let Some(cloud) = &s.cloud {
                        cloud.show(false);
                    }
                    s.motion = cloud::Motion::default();
                    s.tone_read = None;
                    s.visible = false;
                    s.action = None;
                    s.drawn = None;
                    if let Some(layer) = &s.badge {
                        layer.show(false);
                    }
                    s.badge_at = None;
                    s.click = None;
                    s.pill.show(false);
                }
            });
            LRESULT(0)
        }
        ACTION => {
            STATE.with_borrow_mut(|state| {
                if let Some(s) = state
                    && s.visible
                    && let Some(action) = glow::Action::ALL.get(wparam.0)
                {
                    s.action = Some((*action, Instant::now()));
                }
            });
            LRESULT(0)
        }
        RIPPLE => {
            STATE.with_borrow_mut(|s| {
                if let Some(s) = s {
                    s.click = Some((Instant::now(), wparam.0 as i32, lparam.0 as i32));
                    s.motion.click();
                }
            });
            LRESULT(0)
        }
        DRAW => {
            let shown = STATE.with_borrow_mut(|s| {
                let Some(s) = s else { return false };
                take_marks_down(s);
                let marks = s.slot.lock().unwrap_or_else(PoisonError::into_inner).take();
                let screen = (s.screen.0 as i32, s.screen.1 as i32);
                if let Some(layer) = marks.and_then(|(m, b)| show_marks(&m, &b, s.scale, screen)) {
                    let until = Instant::now() + Duration::from_millis(wparam.0 as u64);
                    s.marks = Some((layer, until));
                }
                s.marks.is_some()
            });
            // SAFETY: a timer on this thread's own window.
            unsafe {
                if shown {
                    SetTimer(Some(window), MARKS_TIMER, MARKS_MS, None);
                } else {
                    let _ = KillTimer(Some(window), MARKS_TIMER);
                }
            }
            LRESULT(0)
        }
        CLEAR => {
            STATE.with_borrow_mut(|s| {
                if let Some(s) = s {
                    take_marks_down(s);
                }
            });
            // SAFETY: this thread's own window's timer.
            unsafe {
                let _ = KillTimer(Some(window), MARKS_TIMER);
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == MARKS_TIMER => {
            let gone = STATE.with_borrow_mut(|s| {
                let Some(s) = s else { return true };
                // Their time is up, or the user pressed Esc.
                let over = s.marks.as_ref().is_none_or(|(_, until)| Instant::now() >= *until);
                if over || crate::control::esc_down() {
                    take_marks_down(s);
                }
                s.marks.is_none()
            });
            if gone {
                // SAFETY: this thread's own window's timer.
                unsafe {
                    let _ = KillTimer(Some(window), MARKS_TIMER);
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            STATE.with_borrow_mut(|s| {
                if let Some(s) = s {
                    frame(s);
                }
            });
            LRESULT(0)
        }
        // Clicking the pill never takes focus from the app being used.
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            let over = STATE.with_borrow(|s| s.as_ref().is_some_and(|s| over_stop(s, window)));
            // SAFETY: the system's own cursors.
            unsafe {
                let cursor = LoadCursorW(None, if over { IDC_HAND } else { IDC_ARROW });
                SetCursor(cursor.ok());
            }
            LRESULT(1)
        }
        WM_LBUTTONUP => {
            let stop = STATE.with_borrow(|s| {
                s.as_ref().filter(|s| over_stop(s, window)).map(|s| s.on_stop.clone())
            });
            // Called with the state released: stopping hides the overlay.
            if let Some(stop) = stop {
                stop();
            }
            LRESULT(0)
        }
        // SAFETY: the default handling for this thread's own window.
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

/// Hides and destroys the marks' window.
fn take_marks_down(s: &mut State) {
    if let Some((layer, _)) = s.marks.take() {
        layer.show(false);
        // SAFETY: this thread's own window, not used again.
        unsafe {
            let _ = DestroyWindow(layer.hwnd);
        }
    }
}

/// Lays out, paints and shows the marks in a click-through window over the
/// whole screen: the shapes from [`draw::paint`], then the words with the
/// system's text renderer on the cards' solid ground. Drawn once; nothing
/// animates.
fn show_marks(
    marks: &[Mark],
    backdrop: &Backdrop,
    scale: f32,
    screen: (i32, i32),
) -> Option<Layer> {
    let (w, h) = screen;
    let mut layer = Layer::new(w!("BhippiComputerGlow"), WS_EX_TRANSPARENT, 0, 0, w, h)?;
    let dc = layer.dib.dc;
    let styles = [Style::Title, Style::Body, Style::Label];
    // SAFETY: fonts made here are deleted below, after the DC stops using them.
    let fonts = styles.map(|style| unsafe {
        CreateFontW(
            -(style.size() * scale).round() as i32,
            0,
            0,
            0,
            if style.semibold() { FW_SEMIBOLD.0 } else { FW_NORMAL.0 } as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            w!("Segoe UI"),
        )
    });
    let font_of = |style: Style| fonts[styles.iter().position(|s| *s == style).unwrap_or(0)];
    let flags = |style: Style| {
        DT_LEFT
            | DT_NOPREFIX
            | if style.wraps() {
                DT_WORDBREAK
            } else {
                DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS
            }
    };
    let measure = |text: &str, style: Style, max: i32| {
        let mut words: Vec<u16> = text.encode_utf16().collect();
        let mut rect = RECT { left: 0, top: 0, right: max, bottom: 0 };
        // SAFETY: measures with this thread's DC; the font is restored.
        unsafe {
            let old = SelectObject(dc, HGDIOBJ(font_of(style).0));
            // Without the centring flags: they shrink a one-line measure.
            let how = if style.wraps() { DT_WORDBREAK } else { DT_SINGLELINE };
            DrawTextW(dc, &mut words, &mut rect, DT_LEFT | DT_NOPREFIX | how | DT_CALCRECT);
            SelectObject(dc, old);
        }
        (rect.right.min(max), rect.bottom)
    };
    let scene = draw::layout(marks, (w as u32, h as u32), scale, backdrop, &measure);
    let painted = draw::paint(&scene, (w as u32, h as u32));
    layer.dib.bytes().copy_from_slice(&painted);
    // SAFETY: draws the words with this thread's DC; fonts restored and deleted.
    unsafe {
        SetBkMode(dc, TRANSPARENT);
        for run in &scene.texts {
            let mut words: Vec<u16> = run.text.encode_utf16().collect();
            let [r, g, b] = run.colour;
            SetTextColor(dc, COLORREF(u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16));
            let old = SelectObject(dc, HGDIOBJ(font_of(run.style).0));
            let mut rect = RECT {
                left: run.area.x,
                top: run.area.y,
                right: run.area.x + run.area.w,
                bottom: run.area.y + run.area.h,
            };
            DrawTextW(dc, &mut words, &mut rect, flags(run.style));
            SelectObject(dc, old);
        }
        let _ = GdiFlush();
        for font in fonts {
            let _ = DeleteObject(HGDIOBJ(font.0));
        }
    }
    // The text renderer clears alpha where it draws: the words sit on the
    // cards' solid ground, so make those pixels solid again (and undo
    // anything it touched outside a card).
    let bytes = layer.dib.bytes();
    for run in &scene.texts {
        for y in run.area.y.max(0)..(run.area.y + run.area.h).min(h) {
            for x in run.area.x.max(0)..(run.area.x + run.area.w).min(w) {
                let i = ((y * w + x) * 4) as usize;
                if painted[i + 3] == 255 {
                    let ground = [painted[i + 2], painted[i + 1], painted[i]];
                    neutral_text(&mut bytes[i..i + 4], ground, run.colour);
                } else {
                    bytes[i..i + 4].copy_from_slice(&painted[i..i + 4]);
                }
            }
        }
    }
    layer.present();
    layer.show(true);
    Some(layer)
}

/// The pointer is over the Stop button.
fn over_stop(s: &State, window: HWND) -> bool {
    use windows::Win32::Graphics::Gdi::ScreenToClient;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut p = POINT::default();
    // SAFETY: reads the cursor and maps it into this thread's own window.
    unsafe {
        if GetCursorPos(&mut p).is_err() || !ScreenToClient(window, &mut p).as_bool() {
            return false;
        }
    }
    let r = s.stop;
    p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
}

/// One animation frame: the edges' glow and the latest click's ripple.
fn frame(s: &mut State) {
    if !s.visible {
        return;
    }
    let t = s.since.elapsed().as_secs_f32();
    let (sw, sh) = s.screen;
    for edge in &mut s.edges {
        let (ox, oy, w) = (edge.x, edge.y, edge.dib.w);
        for (i, px) in edge.dib.bytes().as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (lx, ly) = ((i as i32 % w) as f32, (i as i32 / w) as f32);
            let (along, d) =
                glow::perimeter_position(ox as f32 + lx + 0.5, oy as f32 + ly + 0.5, sw, sh);
            px.copy_from_slice(&glow::green_bgra(glow::glow_alpha(d, along, t)));
        }
        edge.present();
    }
    let cursor = crate::control::cursor_pos();
    let dt = s.last.elapsed().as_secs_f32();
    s.last = Instant::now();
    // What the agent is doing now (an action that has run a while is a wait).
    let action = s.action.map(|(action, started)| {
        if started.elapsed().as_millis() > 1300 && action != glow::Action::Approval {
            glow::Action::Wait
        } else {
            action
        }
    });
    if let Some(pointer) = cursor {
        read_tone(s, pointer);
    }
    let tone = s.tone;
    if let (Some(badge), Some(pointer), Some(action)) = (&mut s.badge, cursor, action)
        && (s.drawn != Some((action, tone)) || s.badge_at != Some(pointer))
    {
        if s.drawn != Some((action, tone)) {
            s.badge_size = draw_badge(&mut badge.dib, s.scale, action, tone);
        }
        let margin = badge_margin(s.scale);
        let (x, y) = glow::badge_origin(
            pointer,
            s.badge_size,
            (s.screen.0 as i32, s.screen.1 as i32),
            (BADGE_GAP * s.scale) as i32,
            s.pill.y + s.pill.dib.h + 4,
        );
        (badge.x, badge.y) = (x - margin, y - margin);
        badge.present();
        if s.drawn.is_none() {
            badge.show(true);
        }
        s.drawn = Some((action, tone));
        s.badge_at = Some(pointer);
    }
    // The cloud follows the pointer (the agent's, while it is in control).
    if let (Some(layer), Some((px, py))) = (&mut s.cloud, cursor) {
        let (mood, scroll) = mood_of(action);
        s.motion.step(dt, (px as f32 / s.scale, py as f32 / s.scale), mood);
        let size = layer.dib.w;
        cloud::paint(layer.dib.bytes(), size as u32, s.scale, &s.motion.frame(tone, mood, scroll));
        layer.x = px + (cloud::CENTRE.0 * s.scale).round() as i32 - size / 2;
        layer.y = py + (cloud::CENTRE.1 * s.scale).round() as i32 - size / 2;
        layer.present();
        layer.show(true);
    }
    let Some(ripple) = &mut s.ripple else { return };
    let Some((at, cx, cy)) = s.click else { return };
    let rt = at.elapsed().as_secs_f32();
    if glow::ripple(rt).is_none() {
        s.click = None;
        ripple.show(false);
        return;
    }
    let size = ripple.dib.w;
    let half = size as f32 / 2.;
    let scale = size as f32 / ((glow::RIPPLE_MAX_PX + 8.) * 2.);
    for (i, px) in ripple.dib.bytes().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i as i32 % size) as f32 + 0.5 - half, (i as i32 / size) as f32 + 0.5 - half);
        let r = (x * x + y * y).sqrt() / scale;
        px.copy_from_slice(&glow::bgra(tone.ink(), glow::ripple_alpha(r, rt) * 0.8));
    }
    ripple.x = cx - size / 2;
    ripple.y = cy - size / 2;
    ripple.present();
    ripple.show(true);
}

/// How the cloud shows an action: its mood, and the way it scrolls.
pub fn mood_of(action: Option<glow::Action>) -> (Mood, Option<bool>) {
    use glow::Action as A;
    match action {
        Some(A::Read) => (Mood::Read, None),
        Some(A::Type | A::Key | A::Left | A::Right) => (Mood::Busy, None),
        Some(A::Up) => (Mood::Busy, Some(true)),
        Some(A::Down) => (Mood::Busy, Some(false)),
        Some(A::Wait) => (Mood::Wait, None),
        Some(A::Approval) => (Mood::Ask, None),
        Some(A::Move | A::Click | A::Double | A::Drag) | None => (Mood::Plain, None),
    }
}

/// The next tone for a brightness (0 to 1) behind the pointer. It changes
/// only when the screen is clearly the other way, so it never flickers on
/// a mid-grey.
pub fn next_tone(now: Tone, brightness: f32) -> Tone {
    match now {
        Tone::Dark if brightness > 0.62 => Tone::Light,
        Tone::Light if brightness < 0.45 => Tone::Dark,
        same => same,
    }
}

/// Reads what is behind the pointer (a tiny capture; the overlay's own
/// windows are left out of it), when the pointer has moved or a moment has
/// passed.
fn read_tone(s: &mut State, pointer: (i32, i32)) {
    let due = s.tone_read.is_none_or(|(at, when)| {
        let moved = (at.0 - pointer.0).abs().max((at.1 - pointer.1).abs());
        let waited = when.elapsed().as_millis();
        (moved > 16 && waited > 80) || waited > 500
    });
    if !due {
        return;
    }
    s.tone_read = Some((pointer, Instant::now()));
    let side = (56. * s.scale) as i32;
    let rect = crate::look::Rect {
        x: pointer.0 + (cloud::CENTRE.0 * s.scale) as i32 - side / 2,
        y: pointer.1 + (cloud::CENTRE.1 * s.scale) as i32 - side / 2,
        width: side as u32,
        height: side as u32,
    };
    if let Ok(rgba) = crate::control::capture_rect(rect, (4, 4)) {
        let backdrop = Backdrop::from_rgba(&rgba, (4, 4));
        let all = draw::Area { x: 0, y: 0, w: 4, h: 4 };
        s.tone = next_tone(s.tone, backdrop.brightness(all, (4, 4)));
    }
}

/// The badge, in pixels at 100 % scale: height, widest pill, gap from the
/// pointer tip (clear of the cloud), and the room round it for its shadow.
const BADGE_H: f32 = 26.;
const BADGE_MAX_W: f32 = 196.;
const BADGE_GAP: f32 = 36.;
const BADGE_SHADOW: f32 = 10.;
/// The dot while an approval is waited for (RGB).
const BADGE_AMBER: [u8; 3] = [0xF5, 0xB8, 0x3D];

fn badge_margin(scale: f32) -> i32 {
    (BADGE_SHADOW * scale).round() as i32
}

/// The badge layer: the widest pill plus its margin on every side.
fn badge_layer_size(scale: f32) -> (i32, i32) {
    let m = badge_margin(scale);
    ((BADGE_MAX_W * scale).round() as i32 + 2 * m, (BADGE_H * scale).round() as i32 + 2 * m)
}

/// Takes the colour out of ClearType's letter edges: the three channels'
/// coverage is averaged, which keeps its sharper shapes but leaves only
/// `ink` over `ground`. `px` is BGRA and ends up opaque.
fn neutral_text(px: &mut [u8], ground: [u8; 3], ink: [u8; 3]) {
    let mut sum = 0.;
    for c in 0..3 {
        let (from, to) = (f32::from(ground[c]), f32::from(ink[c]));
        if (to - from).abs() >= 1. {
            sum += ((f32::from(px[2 - c]) - from) / (to - from)).clamp(0., 1.);
        }
    }
    let k = sum / 3.;
    for c in 0..3 {
        let (from, to) = (f32::from(ground[c]), f32::from(ink[c]));
        px[2 - c] = (from + (to - from) * k).round() as u8;
    }
    px[3] = 255;
}

/// The action badge beside the pointer: a rounded pill in the tone that
/// shows on the screen behind it (a light pill with dark words on dark
/// screens, a dark pill with white words on light ones), a hairline border,
/// a small status dot and a soft 6 % shadow. Only local phrases are used.
/// Returns the pill's size (it sits `badge_margin` in).
fn draw_badge(dib: &mut Dib, scale: f32, action: glow::Action, tone: Tone) -> (i32, i32) {
    let label = action.phrase();
    let (card, hairline) = tone.card();
    let words = tone.words().0;
    let m = badge_margin(scale) as f32;
    let h = (BADGE_H * scale).round();
    let (pad_l, dot, gap, pad_r) = (10. * scale, 6. * scale, 7. * scale, 12. * scale);
    let mut text: Vec<u16> = label.encode_utf16().collect();
    // SAFETY: the overlay thread owns this DC. Restore its font before deletion.
    let w = unsafe {
        let dc = dib.dc;
        let font = CreateFontW(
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
        let old = SelectObject(dc, HGDIOBJ(font.0));
        let mut measure = RECT::default();
        DrawTextW(dc, &mut text, &mut measure, DT_CALCRECT | DT_SINGLELINE);
        let max_w = BADGE_MAX_W * scale;
        let text_w = (measure.right as f32).min(max_w - pad_l - dot - gap - pad_r);
        let w = (pad_l + dot + gap + text_w + pad_r).round();
        // The pill's colour first, opaque, so the words are drawn onto it.
        for px in dib.bytes().as_chunks_mut::<4>().0 {
            *px = [card[2], card[1], card[0], 255];
        }
        SetBkMode(dc, TRANSPARENT);
        let left = (m + pad_l + dot + gap) as i32;
        let mut rect = RECT {
            left,
            top: m as i32,
            right: left + text_w.ceil() as i32 + 1,
            bottom: (m + h) as i32,
        };
        let flags = DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS;
        let [r, g, b] = words;
        SetTextColor(dc, COLORREF(u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16));
        DrawTextW(dc, &mut text, &mut rect, flags);
        SelectObject(dc, old);
        let _ = DeleteObject(HGDIOBJ(font.0));
        let _ = GdiFlush();
        for px in dib.bytes().as_chunks_mut::<4>().0 {
            neutral_text(px, card, words);
        }
        w
    };
    let (l, t, r, b) = (m, m, m + w, m + h);
    let radius = h / 2.;
    let (dot_x, dot_y) = (m + pad_l + dot / 2., m + h / 2.);
    let dot_colour = if action == glow::Action::Approval { BADGE_AMBER } else { words };
    let line = scale.round().max(1.);
    let dw = dib.w;
    for (i, px) in dib.bytes().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i as i32 % dw) as f32 + 0.5, (i as i32 / dw) as f32 + 0.5);
        let d = rounded_distance(x, y, l, t, r, b, radius);
        let a = (0.5 - d).clamp(0., 1.);
        // The soft shadow, a little below the pill.
        let below = rounded_distance(x, y - 3. * scale, l, t, r, b, radius);
        let shade = (0.5 - below / (12. * scale)).clamp(0., 1.) * cloud::SHADOW * (1. - a);
        if a <= 0. {
            *px = [0, 0, 0, (shade * 255.).round() as u8];
            continue;
        }
        let mut c = [f32::from(px[2]), f32::from(px[1]), f32::from(px[0])];
        let mix = |c: &mut [f32; 3], to: [u8; 3], k: f32| {
            for (v, t) in c.iter_mut().zip(to) {
                *v += (f32::from(t) - *v) * k.clamp(0., 1.);
            }
        };
        // The hairline border just inside the edge, and the status dot.
        mix(&mut c, hairline, d + line + 0.5);
        let dd = ((x - dot_x).powi(2) + (y - dot_y).powi(2)).sqrt();
        mix(&mut c, dot_colour, dot / 2. + 0.5 - dd);
        *px = [
            (c[2] * a).round() as u8,
            (c[1] * a).round() as u8,
            (c[0] * a).round() as u8,
            (255. * a + shade * 255.).round().min(255.) as u8,
        ];
    }
    (w as i32, h as i32)
}

/// Draw the top control and return the Stop hit rectangle.
fn draw_pill(dib: &mut Dib, scale: f32) -> RECT {
    let (w, h) = (dib.w, dib.h);
    let (wf, hf) = (w as f32, h as f32);
    let pad = 5. * scale;
    let stop = RECT {
        left: (wf - pad - STOP_W * scale) as i32,
        top: pad as i32,
        right: (wf - pad) as i32,
        bottom: (hf - pad) as i32,
    };
    let dot = (18. * scale, hf / 2., 4. * scale);
    for (i, px) in dib.bytes().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i as i32 % w) as f32 + 0.5, (i as i32 / w) as f32 + 0.5);
        let in_stop = rounded_coverage(
            x,
            y,
            stop.left as f32,
            stop.top as f32,
            stop.right as f32,
            stop.bottom as f32,
            (stop.bottom - stop.top) as f32 / 2.,
        );
        let in_dot =
            (dot.2 + 0.5 - ((x - dot.0).powi(2) + (y - dot.1).powi(2)).sqrt()).clamp(0., 1.);
        let (gb, gg, gr) = (glow::GREEN.2, glow::GREEN.1, glow::GREEN.0);
        let mix = |a: u8, b: u8, k: f32| (f32::from(a) * (1. - k) + f32::from(b) * k) as u8;
        let mut c = PILL_BG;
        c = [
            mix(c[0], STOP_BG[0], in_stop),
            mix(c[1], STOP_BG[1], in_stop),
            mix(c[2], STOP_BG[2], in_stop),
        ];
        c = [mix(c[0], gb, in_dot), mix(c[1], gg, in_dot), mix(c[2], gr, in_dot)];
        px.copy_from_slice(&[c[0], c[1], c[2], 255]);
    }
    // SAFETY: GDI text into the DIB this function draws; the font is freed.
    unsafe {
        let dc = dib.dc;
        SetBkMode(dc, TRANSPARENT);
        let font = |size: f32, weight: u32| {
            CreateFontW(
                -(size * scale).round() as i32,
                0,
                0,
                0,
                weight as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                0,
                w!("Segoe UI"),
            )
        };
        let bold = font(14., FW_SEMIBOLD.0);
        let light = font(13., FW_MEDIUM.0);
        let old = SelectObject(dc, HGDIOBJ(bold.0));
        let mut text: Vec<u16> = BANNER.encode_utf16().collect();
        let mut rect = RECT { left: (32. * scale) as i32, top: 0, right: stop.left - 8, bottom: h };
        let mut measure = rect;
        DrawTextW(dc, &mut text, &mut measure, DT_LEFT | DT_SINGLELINE | DT_CALCRECT);
        SetTextColor(dc, COLORREF(0x00F7F5F5));
        DrawTextW(dc, &mut text, &mut rect, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        SelectObject(dc, HGDIOBJ(light.0));
        SetTextColor(dc, COLORREF(0x00918C8C));
        let mut hint: Vec<u16> = format!("\u{b7}  {BANNER_HINT}").encode_utf16().collect();
        let mut rect = RECT { left: measure.right + (8. * scale) as i32, ..rect };
        DrawTextW(dc, &mut hint, &mut rect, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        SelectObject(dc, HGDIOBJ(bold.0));
        SetTextColor(dc, COLORREF(0x00FFFFFF));
        let mut label: Vec<u16> = "Stop".encode_utf16().collect();
        let mut button = stop;
        DrawTextW(dc, &mut label, &mut button, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        SelectObject(dc, old);
        let _ = DeleteObject(HGDIOBJ(bold.0));
        let _ = DeleteObject(HGDIOBJ(light.0));
        let _ = GdiFlush();
    }
    // The capsule's shape as alpha (GDI leaves alpha alone or clears it),
    // premultiplied.
    for (i, px) in dib.bytes().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i as i32 % w) as f32 + 0.5, (i as i32 / w) as f32 + 0.5);
        let a = rounded_coverage(x, y, 0., 0., wf, hf, hf / 2.);
        for c in &mut px[..3] {
            *c = (f32::from(*c) * a).round() as u8;
        }
        px[3] = (a * 255.).round() as u8;
    }
    stop
}

#[test]
fn native_badge_suits_the_screen_behind_it() {
    for scale in [1., 1.25, 1.5, 1.75, 2.] {
        let (lw, lh) = badge_layer_size(scale);
        let mut dib = Dib::new(lw, lh).unwrap();
        for tone in [Tone::Dark, Tone::Light] {
            let (card, _) = tone.card();
            let words = tone.words().0;
            let mut widths = Vec::new();
            for action in glow::Action::ALL {
                let (w, h) = draw_badge(&mut dib, scale, action, tone);
                let m = badge_margin(scale);
                assert!(w <= (BADGE_MAX_W * scale).round() as i32 && w + 2 * m <= lw);
                assert_eq!(h, (BADGE_H * scale).round() as i32);
                widths.push(w);
                let pixels = dib.bytes().as_chunks::<4>().0;
                assert_eq!(pixels[0][3], 0, "the corner is clear");
                let row = |y: i32| &pixels[(y * lw) as usize..((y + 1) * lw) as usize];
                // Opaque pixels are straight colour (BGRA premultiplied with a = 255).
                let mid = row(m + h / 2);
                let is = |p: &[u8; 4], c: [u8; 3]| *p == [c[2], c[1], c[0], 255];
                let plain = mid.iter().filter(|p| is(p, card)).count();
                assert!(plain > (12. * scale) as usize, "the card: {plain} of {w}");
                let dot = if action == glow::Action::Approval { BADGE_AMBER } else { words };
                assert!(mid.iter().filter(|p| is(p, dot)).count() >= 3, "{tone:?}: the dot");
                assert!(mid.iter().filter(|p| is(p, words)).count() >= 3, "{tone:?}: the words");
                // Black or white only: no colour but the amber approval dot.
                let grey = |p: &[u8; 4]| p[0].abs_diff(p[1]) <= 12 && p[1].abs_diff(p[2]) <= 12;
                let coloured = pixels.iter().filter(|p| p[3] == 255 && !grey(p)).count();
                if action == glow::Action::Approval {
                    assert!(coloured > 0 && coloured < (40. * scale * scale) as usize);
                } else {
                    assert_eq!(coloured, 0, "{tone:?}: no tint round the letters");
                }
                // A soft shadow under the pill, never more than 6 %.
                let under = row(m + h + (3. * scale) as i32)[(m + w / 2) as usize];
                assert!(under[3] > 0 && under[3] <= 16 && under[0] == 0, "{under:?}");
                // Valid premultiplied colour everywhere, soft edges included.
                assert!(pixels.iter().all(|p| p[..3].iter().all(|c| *c <= p[3])));
            }
            let short = widths[glow::Action::Wait as usize];
            let long = widths[glow::Action::Double as usize];
            assert!(short < long, "the pill fits its words");
        }
    }
}

#[test]
fn the_cloud_shows_each_action_and_its_tone_does_not_flicker() {
    use glow::Action as A;
    assert_eq!(mood_of(Some(A::Read)), (Mood::Read, None));
    assert_eq!(mood_of(Some(A::Type)), (Mood::Busy, None));
    assert_eq!(mood_of(Some(A::Up)), (Mood::Busy, Some(true)));
    assert_eq!(mood_of(Some(A::Down)), (Mood::Busy, Some(false)));
    assert_eq!(mood_of(Some(A::Approval)), (Mood::Ask, None));
    assert_eq!(mood_of(Some(A::Wait)), (Mood::Wait, None));
    assert_eq!(mood_of(Some(A::Click)), (Mood::Plain, None));
    assert_eq!(mood_of(None), (Mood::Plain, None));
    // Clearly light or dark changes it; a mid-grey keeps what it was.
    assert_eq!(next_tone(Tone::Dark, 0.9), Tone::Light);
    assert_eq!(next_tone(Tone::Light, 0.1), Tone::Dark);
    for grey in [0.47, 0.5, 0.55, 0.6] {
        assert_eq!(next_tone(Tone::Dark, grey), Tone::Dark);
        assert_eq!(next_tone(Tone::Light, grey), Tone::Light);
    }
}

/// Signed distance from the pixel centred at `(x, y)` to a rounded
/// rectangle's edge (negative inside).
fn rounded_distance(x: f32, y: f32, l: f32, t: f32, r: f32, b: f32, radius: f32) -> f32 {
    let cx = x.clamp(l + radius, r - radius);
    let cy = y.clamp(t + radius, b - radius);
    ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - radius
}

/// How much of the pixel centred at `(x, y)` a rounded rectangle covers
/// (a one-pixel soft edge).
fn rounded_coverage(x: f32, y: f32, l: f32, t: f32, r: f32, b: f32, radius: f32) -> f32 {
    let cx = x.clamp(l + radius, r - radius);
    let cy = y.clamp(t + radius, b - radius);
    let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
    (radius + 0.5 - d).clamp(0., 1.)
}
