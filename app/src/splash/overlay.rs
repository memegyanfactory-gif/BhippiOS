//! The finale's stage: a layered, per-pixel-alpha window the size of the app
//! window, drawn on the CPU (tiny-skia) on a thread of its own.
//!
//! GPUI windows here are opaque, so growing the card used to mean resizing
//! the splash window every frame (a new swap chain size each time) and
//! cutting the push's hole with a window region, all on the UI thread the
//! app window was busy drawing its first frames on. Here nothing resizes:
//! the window is made once at its final size, everything outside the card
//! is truly transparent, the hole is transparent pixels with soft edges, and
//! frames are paced by the compositor's clock ([`DwmFlush`]) with time-based
//! motion, whatever the UI thread is doing.
//!
//! It starts from a capture of the card as it is on screen, so the hand-over
//! from the GPUI card is seamless; the card's text (which tiny-skia cannot
//! draw) fades out of that capture while the artwork carries on underneath.
//!
//! [`DwmFlush`]: https://learn.microsoft.com/windows/win32/api/dwmapi/nf-dwmapi-dwmflush

use gpui::Rgba;

use super::art::{self, Art, Backend, Frame, P, Rect};
use super::pace::{FrameClock, FrameStat, frame_due, refresh_divisor};
use super::timeline::{self, Phases, clamp01, ease_out};
use super::win::DevRect;

/// How the overlay ends the splash.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// The full finale: the card grows into the app window's place and the
    /// camera pushes through the mark onto it.
    Open {
        /// The app window is maximised (square corners).
        maximized: bool,
    },
    /// Windows' animation effects are off: the card fades out over the app.
    Fade,
}

/// Everything the overlay thread needs.
pub struct Start {
    /// The card's client area on screen.
    pub card: DevRect,
    /// The app window's client area on screen: the overlay's place.
    pub main: DevRect,
    pub scale: f32,
    pub kind: Kind,
    /// The artwork as it is on the card (its state carries over).
    pub art: Art,
    /// The artwork's clock when the finale starts.
    pub t0: f32,
    pub app_bg: Rgba,
}

/// What the overlay reports to the UI thread.
#[derive(Debug)]
pub enum Event {
    /// Its first frame is on screen: the GPUI card may go.
    Up,
    /// The card fills the app window's place: the app may come out from
    /// under its cloak (the push opens onto it next).
    Covered,
    /// The finale is over and the overlay is gone.
    Done(Vec<FrameStat>),
    /// It could not start; nothing of it is on screen.
    Failed(String),
}

/// Windows' corner radius for a normal window, in logical pixels.
const WINDOW_CORNER: f32 = 8.;
/// The card window's border colour (as DWM drew it).
const CARD_BORDER: Rgba = art::rgb(0x2e, 0x2e, 0x33);
/// How long the capture of the card's art side takes to hand over to the
/// live drawing, and the info column to fade and slide away.
const ART_HANDOVER: f32 = 0.12;
const INFO_FADE: f32 = 0.38;

/// The rows of a `h`-pixel-high frame each of `bands` threads draws:
/// `(first row, rows)`, covering every row once.
pub fn bands(h: u32, bands: usize) -> Vec<(u32, u32)> {
    let bands = (bands.max(1) as u32).min(h.max(1));
    let each = h.div_ceil(bands);
    (0..bands)
        .map(|i| (i * each, each.min(h.saturating_sub(i * each))))
        .filter(|&(_, rows)| rows > 0)
        .collect()
}

/// The finale's frame `f` seconds in, drawn into `out` (premultiplied BGRA,
/// `w` × `h` device pixels; colours are handed to tiny-skia with red and
/// blue swapped, so its "RGBA" is the bitmap's BGRA). Horizontal bands are
/// drawn in parallel, one per `arts` (copies of the artwork kept in step).
#[allow(clippy::too_many_arguments)]
pub fn draw(
    out: &mut [u8],
    w: u32,
    h: u32,
    start: &Start,
    arts: &mut [Art],
    snapshot: Option<&tiny_skia::Pixmap>,
    f: f32,
    dt: f32,
) {
    let row = w as usize * 4;
    let split = bands(h, arts.len());
    if split.len() <= 1 {
        if let Some(art) = arts.first_mut() {
            draw_band(out, w, h, 0, start, art, snapshot, f, dt);
        }
        return;
    }
    std::thread::scope(|scope| {
        let mut rest = out;
        for (&(y0, rows), art) in split.iter().zip(arts.iter_mut()) {
            let (band, tail) = std::mem::take(&mut rest).split_at_mut(row * rows as usize);
            rest = tail;
            scope.spawn(move || {
                imp::hurry();
                draw_band(band, w, rows, y0, start, art, snapshot, f, dt);
            });
        }
    });
}

/// Rows `y0..y0 + h` of the frame, into `out`.
#[allow(clippy::too_many_arguments)]
fn draw_band(
    out: &mut [u8],
    w: u32,
    h: u32,
    y0: u32,
    start: &Start,
    art: &mut Art,
    snapshot: Option<&tiny_skia::Pixmap>,
    f: f32,
    dt: f32,
) {
    let Some(mut pixmap) = tiny_skia::PixmapMut::from_bytes(out, w, h) else { return };
    pixmap.fill(tiny_skia::Color::TRANSPARENT);
    let dy = y0 as f32;
    let scale = start.scale;
    // Device to stage (logical, the app window's place at 0,0).
    let to_stage = |r: DevRect| Rect {
        x: (r.x - start.main.x) as f32 / scale,
        y: (r.y - start.main.y) as f32 / scale,
        w: r.w as f32 / scale,
        h: r.h as f32 / scale,
    };
    let card = to_stage(start.card);
    match start.kind {
        Kind::Fade => {
            let alpha = timeline::fade(f);
            if let Some(snap) = snapshot {
                let mut sk = Skia { pixmap: &mut pixmap, scale, dy };
                sk.image(snap, card, card, alpha, WINDOW_CORNER);
            }
        }
        Kind::Open { maximized } => {
            let phases = Phases::at(f);
            let stage = to_stage(start.main);
            let frame = Frame {
                t: start.t0 + f,
                dt,
                phases,
                card,
                stage,
                window: stage,
                app_bg: start.app_bg,
                fade: 1.,
                edges: Some(art::Edges {
                    from: WINDOW_CORNER,
                    to: if maximized { 0. } else { WINDOW_CORNER },
                    border: CARD_BORDER,
                }),
            };
            let mut sk = Skia { pixmap: &mut pixmap, scale, dy };
            art.paint(&frame, &mut sk);
            // The capture of the card at the start: its art side hands over
            // to the live drawing at once, its info column (the text)
            // slides and fades away as it did on the card.
            if let Some(snap) = snapshot {
                let split = card.w * art::SPLIT;
                let column = Rect { w: split, ..card };
                let side = Rect { x: card.x + split, w: card.w - split, ..card };
                let leave = ease_out(clamp01(f / INFO_FADE));
                let info = 1. - leave;
                if info > 0. {
                    let moved = Rect { x: card.x - 14. * leave, ..card };
                    sk.image_part(snap, moved, Rect { x: column.x - 14. * leave, ..column }, info);
                }
                let art_side = 1. - ease_out(clamp01(f / ART_HANDOVER));
                if art_side > 0. {
                    sk.image_part(snap, card, side, art_side);
                }
            }
        }
    }
}

/// The overlay's length for `kind`.
pub fn length(kind: Kind) -> f32 {
    match kind {
        Kind::Open { .. } => timeline::FINALE,
        Kind::Fade => timeline::FADE,
    }
}

// ── tiny-skia backend ───────────────────────────────────────────────────────────────────────────

/// Draws the artwork with tiny-skia, in logical pixels scaled to device ones.
pub struct Skia<'p, 'a> {
    pixmap: &'p mut tiny_skia::PixmapMut<'a>,
    scale: f32,
    /// The band's first row (device pixels).
    dy: f32,
}

/// A colour for the BGRA bitmap (red and blue swapped).
fn colour(c: Rgba) -> tiny_skia::Color {
    tiny_skia::Color::from_rgba(
        c.b.clamp(0., 1.),
        c.g.clamp(0., 1.),
        c.r.clamp(0., 1.),
        c.a.clamp(0., 1.),
    )
    .unwrap_or(tiny_skia::Color::TRANSPARENT)
}

fn solid(c: Rgba) -> tiny_skia::Paint<'static> {
    let mut paint = tiny_skia::Paint::default();
    paint.set_color(colour(c));
    paint.anti_alias = true;
    paint
}

/// A rounded rectangle's outline (radius clamped to fit).
fn rounded(r: Rect, radius: f32) -> Option<tiny_skia::Path> {
    let radius = radius.min(r.w / 2.).min(r.h / 2.).max(0.);
    let mut pb = tiny_skia::PathBuilder::new();
    if radius <= 0.01 {
        return tiny_skia::Rect::from_xywh(r.x, r.y, r.w, r.h)
            .map(tiny_skia::PathBuilder::from_rect);
    }
    // A circle's quarter as a cubic.
    let k = radius * 0.552_284_8;
    let (x0, y0, x1, y1) = (r.x, r.y, r.x + r.w, r.y + r.h);
    pb.move_to(x0 + radius, y0);
    pb.line_to(x1 - radius, y0);
    pb.cubic_to(x1 - radius + k, y0, x1, y0 + radius - k, x1, y0 + radius);
    pb.line_to(x1, y1 - radius);
    pb.cubic_to(x1, y1 - radius + k, x1 - radius + k, y1, x1 - radius, y1);
    pb.line_to(x0 + radius, y1);
    pb.cubic_to(x0 + radius - k, y1, x0, y1 - radius + k, x0, y1 - radius);
    pb.line_to(x0, y0 + radius);
    pb.cubic_to(x0, y0 + radius - k, x0 + radius - k, y0, x0 + radius, y0);
    pb.close();
    pb.finish()
}

fn polyline(points: &[P]) -> Option<tiny_skia::Path> {
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(points[0].0, points[0].1);
    for p in &points[1..] {
        pb.line_to(p.0, p.1);
    }
    pb.finish()
}

impl Skia<'_, '_> {
    fn xf(&self) -> tiny_skia::Transform {
        tiny_skia::Transform::from_row(self.scale, 0., 0., self.scale, 0., -self.dy)
    }

    /// The capture `snap` (device pixels of `at`), drawn at `at` with `alpha`,
    /// rounded by `radius`.
    fn image(&mut self, snap: &tiny_skia::Pixmap, at: Rect, clip: Rect, alpha: f32, radius: f32) {
        let Some(path) = rounded(clip, radius) else { return };
        let s = self.scale;
        let shader = tiny_skia::Pattern::new(
            snap.as_ref(),
            tiny_skia::SpreadMode::Pad,
            tiny_skia::FilterQuality::Nearest,
            alpha,
            // Pattern space is the path's (logical) space: one capture pixel
            // per device pixel, starting at the card's corner.
            tiny_skia::Transform::from_row(1. / s, 0., 0., 1. / s, at.x, at.y),
        );
        let paint = tiny_skia::Paint { shader, anti_alias: true, ..Default::default() };
        self.pixmap.fill_path(&path, &paint, tiny_skia::FillRule::Winding, self.xf(), None);
    }

    /// Part (`clip`) of the capture placed at `at`, with the card's rounded
    /// corners where `clip` touches them.
    fn image_part(&mut self, snap: &tiny_skia::Pixmap, at: Rect, clip: Rect, alpha: f32) {
        self.image(snap, at, clip, alpha, WINDOW_CORNER);
    }
}

impl Backend for Skia<'_, '_> {
    fn rect(&mut self, r: Rect, c: Rgba, radius: f32) {
        if radius > 0. {
            if let Some(path) = rounded(r, radius) {
                let xf = self.xf();
                self.pixmap.fill_path(&path, &solid(c), tiny_skia::FillRule::Winding, xf, None);
            }
            return;
        }
        // As a path: tiny-skia's anti-aliased rect filler trips on rects
        // under a pixel wide.
        if let Some(rect) = tiny_skia::Rect::from_xywh(r.x, r.y, r.w, r.h) {
            let path = tiny_skia::PathBuilder::from_rect(rect);
            let xf = self.xf();
            self.pixmap.fill_path(&path, &solid(c), tiny_skia::FillRule::Winding, xf, None);
        }
    }

    fn rounded_outline(&mut self, r: Rect, radius: f32, width: f32, c: Rgba) {
        let inset = width / 2.;
        let r = Rect { x: r.x + inset, y: r.y + inset, w: r.w - width, h: r.h - width };
        if let Some(path) = rounded(r, radius) {
            let stroke = tiny_skia::Stroke { width, ..Default::default() };
            let xf = self.xf();
            self.pixmap.stroke_path(&path, &solid(c), &stroke, xf, None);
        }
    }

    fn disc(&mut self, c: P, r: f32, colour: Rgba) {
        if let Some(path) = tiny_skia::PathBuilder::from_circle(c.0, c.1, r) {
            let xf = self.xf();
            self.pixmap.fill_path(&path, &solid(colour), tiny_skia::FillRule::Winding, xf, None);
        }
    }

    fn ring(&mut self, c: P, r: f32, width: f32, colour: Rgba, inside: Option<Rgba>) {
        if let Some(inside) = inside {
            self.disc(c, r, inside);
        }
        if let Some(path) = tiny_skia::PathBuilder::from_circle(c.0, c.1, r) {
            let stroke = tiny_skia::Stroke { width, ..Default::default() };
            let xf = self.xf();
            self.pixmap.stroke_path(&path, &solid(colour), &stroke, xf, None);
        }
    }

    fn glow(&mut self, c: P, r: f32, colour: Rgba, blur: f32) {
        // Stacked faint discs, widest first: a soft falloff with solid
        // fills (a radial gradient over a light this size takes tiny-skia's
        // slow pipeline across a million pixels).
        const LAYERS: usize = 5;
        let layer = 1. - (1. - clamp01(colour.a)).powf(1. / LAYERS as f32);
        for i in 0..LAYERS {
            let u = i as f32 / (LAYERS - 1) as f32;
            let radius = r + blur * (1. - u) - blur * 0.4 * u;
            if radius > 0. {
                self.disc(c, radius, Rgba { a: layer, ..colour });
            }
        }
    }

    fn stroke(&mut self, points: &[P], width: f32, colour: Rgba, dash: Option<[f32; 2]>) {
        let Some(path) = polyline(points) else { return };
        let stroke = tiny_skia::Stroke {
            width,
            line_join: tiny_skia::LineJoin::Round,
            dash: dash.and_then(|[on, off]| tiny_skia::StrokeDash::new(vec![on, off], 0.)),
            ..Default::default()
        };
        let xf = self.xf();
        self.pixmap.stroke_path(&path, &solid(colour), &stroke, xf, None);
    }

    fn clear(&mut self, points: &[P], tint: Rgba) {
        let mut pb = tiny_skia::PathBuilder::new();
        pb.move_to(points[0].0, points[0].1);
        for p in &points[1..] {
            pb.line_to(p.0, p.1);
        }
        pb.close();
        let Some(path) = pb.finish() else { return };
        let mut paint = solid(tint);
        paint.blend_mode = tiny_skia::BlendMode::Source;
        let xf = self.xf();
        self.pixmap.fill_path(&path, &paint, tiny_skia::FillRule::Winding, xf, None);
    }

    fn wipe(&mut self, colour: Rgba) {
        self.pixmap.fill(self::colour(colour));
    }
}

// ── the window ──────────────────────────────────────────────────────────────────────────────────

/// Starts the overlay on a thread of its own; it reports on `events`.
pub fn spawn(start: Start, events: async_channel::Sender<Event>) {
    let spawned = std::thread::Builder::new().name("splash-finale".into()).spawn({
        let events = events.clone();
        move || {
            let run = std::panic::AssertUnwindSafe(|| imp::run(start, &events));
            if std::panic::catch_unwind(run).is_err() {
                // Its window went with the thread; the card takes over again.
                let _ = events.try_send(Event::Failed("the finale's thread panicked".into()));
            }
        }
    });
    if let Err(err) = spawned {
        let _ = events.try_send(Event::Failed(format!("no thread: {err}")));
    }
}

/// The time to show for a frame drawn now (see [`FrameClock`]).
fn frame_time(clock: &mut FrameClock, started: std::time::Instant) -> f32 {
    clock.tick(started.elapsed().as_secs_f32())
}

#[cfg(windows)]
mod imp {
    use std::time::Instant;

    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
    use windows::Win32::Graphics::Dwm::{DWM_TIMING_INFO, DwmFlush, DwmGetCompositionTimingInfo};
    use windows::Win32::Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, BitBlt,
        CAPTUREBLT, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
        GetDC, HBITMAP, HDC, ROP_CODE, ReleaseDC, SRCCOPY, SelectObject,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, MSG, PM_REMOVE,
        PeekMessageW, RegisterClassW, SW_SHOWNOACTIVATE, ShowWindow, TranslateMessage, ULW_ALPHA,
        UpdateLayeredWindow, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };
    use windows::core::w;

    use super::{
        Event, FrameClock, FrameStat, Kind, Start, draw, frame_due, frame_time, length,
        refresh_divisor,
    };
    use crate::splash::win::DevRect;

    unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        // SAFETY: the default handling for this thread's own window.
        unsafe { DefWindowProcW(h, msg, w, l) }
    }

    /// A 32-bit top-down DIB section selected into a memory DC.
    struct Dib {
        dc: HDC,
        bitmap: HBITMAP,
        bits: *mut u8,
        w: i32,
        h: i32,
    }

    impl Dib {
        fn new(screen: HDC, w: i32, h: i32) -> Option<Self> {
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
            // `bits` is set by CreateDIBSection to w × h × 4 bytes it owns.
            unsafe {
                let dc = CreateCompatibleDC(Some(screen));
                if dc.is_invalid() {
                    return None;
                }
                let Ok(bitmap) =
                    CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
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

    /// The screen's pixels in `rect` (the card as it is now), opaque.
    fn capture(screen: HDC, rect: DevRect) -> Option<tiny_skia::Pixmap> {
        let mut dib = Dib::new(screen, rect.w, rect.h)?;
        // SAFETY: copies from the screen DC into the DIB this function owns.
        unsafe {
            BitBlt(
                dib.dc,
                0,
                0,
                rect.w,
                rect.h,
                Some(screen),
                rect.x,
                rect.y,
                ROP_CODE(SRCCOPY.0 | CAPTUREBLT.0),
            )
            .ok()?;
        }
        let mut data = dib.bytes().to_vec();
        for px in data.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        tiny_skia::Pixmap::from_vec(
            data,
            tiny_skia::IntSize::from_wh(rect.w as u32, rect.h as u32)?,
        )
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

    /// Runs this thread ahead of the app's start-up work, so a busy start
    /// cannot make the finale miss frames.
    pub fn hurry() {
        use windows::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
        };
        // SAFETY: changes only the calling thread's own priority.
        unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
        }
    }

    fn wait_for_compositor() {
        // SAFETY: waits for DWM's next composition; no arguments.
        if unsafe { DwmFlush() }.is_err() {
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
    }

    pub fn run(start: Start, events: &async_channel::Sender<Event>) {
        hurry();
        let failed = |why: &str| {
            let _ = events.try_send(Event::Failed(why.into()));
        };
        let place = match start.kind {
            Kind::Open { .. } => start.main,
            Kind::Fade => start.card,
        };
        let start = Start { main: place, ..start };
        // SAFETY: the screen DC, released below.
        let screen = unsafe { GetDC(None) };
        if screen.is_invalid() {
            return failed("no screen DC");
        }
        // The card's last frame has reached the screen before it is captured.
        wait_for_compositor();
        wait_for_compositor();
        let snapshot = capture(screen, start.card);
        let Some(mut dib) = Dib::new(screen, place.w, place.h) else {
            // SAFETY: releases the DC taken above.
            unsafe { ReleaseDC(None, screen) };
            return failed("no bitmap");
        };
        // SAFETY: registers this thread's window class (again is harmless)
        // and makes the overlay window, destroyed below.
        let hwnd = unsafe {
            let instance = GetModuleHandleW(None).unwrap_or_default();
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: instance.into(),
                lpszClassName: w!("BhippiSplashFinale"),
                ..Default::default()
            };
            RegisterClassW(&class);
            CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT,
                w!("BhippiSplashFinale"),
                w!("Bhippi OS"),
                WS_POPUP,
                place.x,
                place.y,
                place.w,
                place.h,
                None,
                None,
                Some(instance.into()),
                None,
            )
        };
        let Ok(hwnd) = hwnd else {
            drop(dib);
            // SAFETY: releases the DC taken above.
            unsafe { ReleaseDC(None, screen) };
            return failed("no window");
        };

        // A copy of the artwork per band of the frame, drawn in parallel.
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 4);
        let mut arts: Vec<_> = (0..threads).map(|_| start.art.clone()).collect();
        let total = length(start.kind);
        let interval = refresh_interval();
        let divisor = refresh_divisor(interval);
        let mut clock = FrameClock::new(interval);
        let mut stats = Vec::with_capacity(256);
        let mut started: Option<Instant> = None;
        let mut last = 0.;
        let mut last_wall = Instant::now();
        let mut covered = false;
        let (w, h) = (place.w as u32, place.h as u32);
        loop {
            let work = Instant::now();
            // Real time between frames, for the log (the motion uses `f`).
            let wall = (work - last_wall).as_secs_f32();
            last_wall = work;
            let f = started.map_or(0., |s| frame_time(&mut clock, s));
            let dt = f - last;
            draw(dib.bytes(), w, h, &start, &mut arts, snapshot.as_ref(), f.min(total), dt);
            let drawn = Instant::now();
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let at = POINT { x: place.x, y: place.y };
            let origin = POINT::default();
            let size = SIZE { cx: place.w, cy: place.h };
            // SAFETY: shows the DIB on this thread's own layered window.
            unsafe {
                let _ = UpdateLayeredWindow(
                    hwnd,
                    Some(screen),
                    Some(&raw const at),
                    Some(&raw const size),
                    Some(dib.dc),
                    Some(&raw const origin),
                    COLORREF(0),
                    Some(&raw const blend),
                    ULW_ALPHA,
                );
            }
            let work_ms = (drawn - work).as_secs_f32() * 1000.;
            let sys_ms = drawn.elapsed().as_secs_f32() * 1000.;
            if started.is_none() {
                // SAFETY: shows this thread's own window without activating it.
                unsafe {
                    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                }
                wait_for_compositor();
                started = Some(Instant::now());
                let _ = events.try_send(Event::Up);
                if start.kind == Kind::Fade {
                    covered = true;
                    let _ = events.try_send(Event::Covered);
                }
            } else {
                stats.push(FrameStat { at: f, dt: wall, finale: f.max(1e-3), work_ms, sys_ms });
            }
            last = f;
            if !covered && super::timeline::Phases::at(f).covered() {
                covered = true;
                let _ = events.try_send(Event::Covered);
            }
            // SAFETY: drains this thread's own message queue.
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            if f >= total {
                break;
            }
            // The next frame on the next due composition (see `frame_due`),
            // counted from the composition this one started after.
            loop {
                wait_for_compositor();
                if frame_due(work.elapsed().as_secs_f32(), interval, divisor) {
                    break;
                }
            }
        }
        // SAFETY: destroys this thread's own window and releases the DC.
        unsafe {
            let _ = DestroyWindow(hwnd);
            drop(dib);
            ReleaseDC(None, screen);
        }
        let _ = events.try_send(Event::Done(stats));
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{Event, Start};
    pub fn hurry() {}
    pub fn run(_: Start, events: &async_channel::Sender<Event>) {
        let _ = events.try_send(Event::Failed("not on Windows".into()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(kind: Kind) -> Start {
        Start {
            card: DevRect { x: 310, y: 250, w: 940, h: 560 },
            main: DevRect { x: 100, y: 100, w: 1360, h: 860 },
            scale: 1.,
            kind,
            art: Art::new(5),
            t0: 3.,
            app_bg: art::rgb(0x1f, 0x1f, 0x1f),
        }
    }

    fn alpha_at(buf: &[u8], w: u32, x: u32, y: u32) -> u8 {
        buf[((y * w + x) * 4 + 3) as usize]
    }

    #[test]
    fn the_stage_is_see_through_round_the_card_then_covers_then_opens() {
        let s = start(Kind::Open { maximized: false });
        let (w, h) = (1360u32, 860u32);
        let mut buf = vec![0u8; (w * h * 4) as usize];
        // Three bands, as the overlay draws them.
        let mut arts = vec![s.art.clone(), s.art.clone(), s.art.clone()];
        // At the start only the card (at 210,150 on the stage) is drawn.
        draw(&mut buf, w, h, &s, &mut arts, None, 0., 0.);
        assert_eq!(alpha_at(&buf, w, 20, 20), 0);
        assert_eq!(alpha_at(&buf, w, 600, 400), 255);
        // Grown: the whole stage is the card's ground.
        let covered = timeline::GATHER + timeline::SETTLE - 0.01;
        draw(&mut buf, w, h, &s, &mut arts, None, covered, 0.016);
        assert_eq!(alpha_at(&buf, w, 20, 20), 255);
        // At the end the hole has opened over everything.
        draw(&mut buf, w, h, &s, &mut arts, None, timeline::FINALE, 0.016);
        for (x, y) in [(2, 2), (680, 430), (1350, 850)] {
            assert!(alpha_at(&buf, w, x, y) < 8, "{x},{y}");
        }
    }

    #[test]
    fn the_plain_fade_lasts_its_third_of_a_second() {
        assert_eq!(length(Kind::Fade), timeline::FADE);
        assert_eq!(length(Kind::Open { maximized: true }), timeline::FINALE);
        let s = start(Kind::Fade);
        let (w, h) = (940u32, 560u32);
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let snap = tiny_skia::Pixmap::new(w, h).map(|mut p| {
            p.fill(tiny_skia::Color::BLACK);
            p
        });
        let mut arts = vec![s.art.clone()];
        let s = Start { main: s.card, ..s };
        draw(&mut buf, w, h, &s, &mut arts, snap.as_ref(), 0., 0.);
        assert_eq!(alpha_at(&buf, w, 470, 280), 255);
        draw(&mut buf, w, h, &s, &mut arts, snap.as_ref(), timeline::FADE, 0.);
        assert_eq!(alpha_at(&buf, w, 470, 280), 0);
    }

    #[test]
    fn bands_cover_every_row_once() {
        for (h, n) in [(1080, 4), (1081, 4), (3, 4), (860, 1), (10, 3)] {
            let split = bands(h, n);
            assert!(split.len() <= n);
            let mut next = 0;
            for (y0, rows) in split {
                assert_eq!(y0, next);
                next += rows;
            }
            assert_eq!(next, h, "{h} in {n}");
        }
    }

    #[test]
    fn colours_are_handed_over_as_bgra() {
        let c = colour(art::rgb(0xff, 0x00, 0x00));
        assert_eq!((c.red(), c.blue()), (0., 1.));
    }

    #[test]
    fn rounded_rects_keep_their_corners_clear() {
        assert!(rounded(Rect { x: 0., y: 0., w: 10., h: 10. }, 3.).is_some());
        assert!(rounded(Rect { x: 0., y: 0., w: 10., h: 10. }, 0.).is_some());
    }

    /// Writes the idle artwork (no text) to `target/eu-shot/ascent-*.ppm`
    /// for a look: `cargo test -p bhippi ascent_pictures -- --ignored`.
    #[test]
    #[ignore = "writes pictures for a visual check"]
    fn ascent_pictures() {
        use super::super::art::{Art, Frame, Rect};
        let card = Rect { x: 0., y: 0., w: 940., h: 560. };
        let scale = 2.;
        let (w, h) = ((card.w * scale) as u32, (card.h * scale) as u32);
        for (name, t) in [("a", 1.2_f32), ("b", 2.2), ("c", 3.4), ("d", 5.0)] {
            let mut art = Art::new(7);
            let mut pixmap = tiny_skia::Pixmap::new(w, h).unwrap();
            let frame = Frame {
                t,
                dt: 0.016,
                phases: Phases::IDLE,
                card,
                stage: card,
                window: card,
                app_bg: gpui::rgb(0x1f1f1f),
                fade: 1.,
                edges: None,
            };
            {
                let mut view = pixmap.as_mut();
                let mut sk = Skia { pixmap: &mut view, scale, dy: 0. };
                art.paint(&frame, &mut sk);
            }
            let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
            for px in pixmap.data().chunks(4) {
                out.extend_from_slice(&[px[2], px[1], px[0]]);
            }
            std::fs::create_dir_all("../target/eu-shot").unwrap();
            std::fs::write(format!("../target/eu-shot/ascent-{name}.ppm"), out).unwrap();
        }
    }
}
