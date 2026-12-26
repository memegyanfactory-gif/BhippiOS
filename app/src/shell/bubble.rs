//! The Orchestrator bubble's own window: borderless, always on top, out of
//! the taskbar, so double-tap Ctrl works while Bhippi is minimised or behind
//! other apps. It hangs from the top centre of the screen the pointer is on,
//! like a notch, and stays there. What is in it is drawn by the shell
//! ([`Shell::render_bubble`]); this module makes the window, keeps it on
//! top and cuts it to the notch's shape ([`super::notch`]).
//!
//! The window cannot be see-through (the app renders without
//! DirectComposition, which the browser pane needs), so it is cut to the
//! shape drawn in it with a window region: everything else is not part of
//! the window at all, and clicks there reach whatever is behind.

use std::cell::{Cell, RefCell};

use gpui::{
    App, AppContext as _, Bounds, Context, DisplayId, Entity, IntoElement, ParentElement,
    PathBuilder, Pixels, Render, Styled, Window, WindowBounds, WindowKind, WindowOptions, canvas,
    div, point, px, size,
};

use super::Shell;
use super::notch::{SHOULDER, SLACK, Shape, TOP_INSET};
use super::orchestrator::{PANEL_MAX_HEIGHT, PANEL_WIDTH};

/// The bubble window: the full notch, and room for its spring.
pub const WIDTH: f32 = PANEL_WIDTH + 2. * (SHOULDER + SLACK);
/// Under the tallest chat there is room for the voice card and a notice.
pub const HEIGHT: f32 = TOP_INSET + PANEL_MAX_HEIGHT + 140. + SLACK;

/// The bubble window's root: it draws whatever the shell says.
pub struct BubbleView {
    shell: Entity<Shell>,
}

impl Render for BubbleView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        SHAPE.set(None);
        let content = self.shell.update(cx, |shell, cx| shell.render_bubble(window, cx));
        let Some(content) = content else {
            // Faded out: the window goes.
            self.shell.update(cx, |shell, _| shell.bubble_closed());
            let hwnd = crate::browser::window_hwnd(window);
            APPLIED.with_borrow_mut(|applied| applied.retain(|(h, _)| *h != hwnd));
            cx.defer_in(window, |_, window, _| window.remove_window());
            return div().into_any_element();
        };
        let hwnd = crate::browser::window_hwnd(window);
        div()
            .size_full()
            .child(content)
            // Painted last, once the shape is known.
            .child(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, _| apply_region(hwnd, window.scale_factor()),
                )
                .absolute()
                .size(px(0.)),
            )
            .into_any_element()
    }
}

thread_local! {
    /// The shape drawn this frame.
    static SHAPE: Cell<Option<Shape>> = const { Cell::new(None) };
    /// The region last given to each window, to skip setting it again.
    static APPLIED: RefCell<Vec<(isize, Vec<[i32; 2]>)>> = const { RefCell::new(Vec::new()) };
}

/// The notch's ground. The window is cut to `shape` when this frame is
/// painted.
pub fn ground(shape: Shape, color: gpui::Rgba) -> gpui::Div {
    SHAPE.set(Some(shape));
    if cfg!(windows) {
        // The whole window in one colour where a region cuts it, so the
        // edge never shows the window's empty black.
        return div().absolute().top_0().left_0().size_full().bg(color);
    }
    outlined(shape, 0., PathBuilder::fill, color)
}

/// The notch's edge, over what is in it.
pub fn edge(shape: Shape, color: gpui::Rgba) -> gpui::Div {
    outlined(shape, 0.75, || PathBuilder::stroke(px(1.)), color)
}

fn outlined(
    shape: Shape,
    inset: f32,
    pen: impl Fn() -> PathBuilder + 'static,
    color: gpui::Rgba,
) -> gpui::Div {
    let draw = move |bounds: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
        let mut points = shape
            .outline(WIDTH / 2., inset)
            .into_iter()
            .map(|(x, y)| bounds.origin + point(px(x), px(y)));
        let mut pen = pen();
        if let Some(first) = points.next() {
            pen.move_to(first);
        }
        points.for_each(|p| pen.line_to(p));
        if let Ok(path) = pen.build() {
            window.paint_path(path, color);
        }
    };
    div().absolute().top_0().left_0().size_full().child(canvas(|_, _, _| {}, draw).size_full())
}

/// Whether Windows' "Animation effects" are on (Settings › Accessibility ›
/// Visual effects); off means the bubble appears and goes without motion.
pub fn animations_on() -> bool {
    if std::env::var_os("BHIPPI_SMOKE_STILL").is_some() {
        return false;
    }
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{
            SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
        };
        let mut on = windows::core::BOOL(1);
        // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL into `on`.
        let read = unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                Some(std::ptr::from_mut(&mut on).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        };
        read.is_err() || on.as_bool()
    }
    #[cfg(not(windows))]
    true
}

/// The outline in device pixels.
fn region_points(shape: Option<Shape>, scale: f32) -> Vec<[i32; 2]> {
    let Some(shape) = shape else { return Vec::new() };
    let mut points: Vec<[i32; 2]> = shape
        .outline(WIDTH / 2., 0.)
        .into_iter()
        .map(|(x, y)| [(x * scale).round() as i32, (y * scale).round() as i32])
        .collect();
    points.dedup();
    points
}

fn apply_region(hwnd: isize, scale: f32) {
    let points = region_points(SHAPE.get(), scale);
    let changed =
        APPLIED.with_borrow_mut(|applied| match applied.iter_mut().find(|(h, _)| *h == hwnd) {
            Some((_, last)) if *last == points => false,
            Some((_, last)) => {
                *last = points.clone();
                true
            }
            None => {
                applied.push((hwnd, points.clone()));
                true
            }
        });
    if changed {
        set_region(hwnd, &points);
    }
}

#[cfg(windows)]
fn set_region(hwnd: isize, points: &[[i32; 2]]) {
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::Graphics::Gdi::{
        ClientToScreen, CreatePolygonRgn, CreateRectRgn, SetWindowRgn, WINDING,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    let window = HWND(hwnd as *mut _);
    // SAFETY: a GDI region this function owns until SetWindowRgn takes it
    // (the system frees it then). The other calls only read this app's own
    // window.
    unsafe {
        // A window region is measured from the window's corner, the shapes
        // from the client area's (inset by the hidden frame).
        let mut frame = RECT::default();
        let mut client = POINT::default();
        let (dx, dy) = if GetWindowRect(window, &mut frame).is_ok()
            && ClientToScreen(window, &mut client).as_bool()
        {
            (client.x - frame.left, client.y - frame.top)
        } else {
            (0, 0)
        };
        let points: Vec<POINT> =
            points.iter().map(|[x, y]| POINT { x: x + dx, y: y + dy }).collect();
        let region = if points.len() < 3 {
            CreateRectRgn(0, 0, 0, 0)
        } else {
            CreatePolygonRgn(&points, WINDING)
        };
        SetWindowRgn(window, Some(region), true);
    }
}

#[cfg(not(windows))]
fn set_region(_: isize, _: &[[i32; 2]]) {}

/// Keeps the bubble above other apps' windows, and shows none of a new one
/// until its shapes are drawn.
pub fn keep_on_top(window: &Window) {
    let hwnd = crate::browser::window_hwnd(window);
    if !APPLIED.with_borrow(|applied| applied.iter().any(|(h, _)| *h == hwnd)) {
        set_region(hwnd, &[]);
    }
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
        };
        // SAFETY: SetWindowPos on this app's own window, changing only its z-order.
        unsafe {
            let _ = SetWindowPos(
                HWND(hwnd as *mut _),
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

/// Where the bubble window is: the middle of its top edge on screen.
pub fn place_of(window: &Window) -> (f32, f32) {
    // The placement Windows keeps, read back the way it was given when the
    // window opened (`bounds()` is off by the hidden frame).
    let b = match window.window_bounds() {
        WindowBounds::Windowed(b) | WindowBounds::Maximized(b) | WindowBounds::Fullscreen(b) => b,
    };
    (f32::from(b.origin.x) + WIDTH / 2., f32::from(b.origin.y))
}

/// The middle of the top edge of the screen the bubble opens on.
pub fn top_centre(cx: &App) -> (f32, f32) {
    middle_of(screen(cx).1)
}

fn middle_of(area: Bounds<Pixels>) -> (f32, f32) {
    (f32::from(area.origin.x) + f32::from(area.size.width) / 2., f32::from(area.origin.y))
}

/// The screen the user is on: the one with the pointer, else the main one.
fn screen(cx: &App) -> (Option<DisplayId>, Bounds<Pixels>) {
    let displays = cx.displays();
    let under = pointer_screen()
        .and_then(|(x, y)| {
            let same = |a: Pixels, b: f32| (f32::from(a) - b).abs() < 1.;
            displays.iter().find(|d| same(d.bounds().origin.x, x) && same(d.bounds().origin.y, y))
        })
        .cloned();
    match under.or_else(|| cx.primary_display()).or_else(|| displays.first().cloned()) {
        Some(display) => (Some(display.id()), display.bounds()),
        None => (None, Bounds { origin: Default::default(), size: size(px(1920.), px(1080.)) }),
    }
}

/// The top left corner of the screen with the pointer, as GPUI counts it
/// (in pixels of that screen's own scale).
#[cfg(windows)]
fn pointer_screen() -> Option<(f32, f32)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    };
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut at = POINT::default();
    let mut info =
        MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut dpi, mut dpi_y) = (96, 96);
    // SAFETY: each call only writes the plain values it is given.
    unsafe {
        GetCursorPos(&mut at).ok()?;
        let monitor = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &mut info).ok().ok()?;
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y).ok()?;
    }
    let scale = dpi as f32 / 96.;
    Some((info.rcMonitor.left as f32 / scale, info.rcMonitor.top as f32 / scale))
}

/// Elsewhere it is the main screen's. [unverified: no Mac here]
#[cfg(not(windows))]
fn pointer_screen() -> Option<(f32, f32)> {
    None
}

/// The window on a screen: its top edge on the screen's, in the middle.
fn bounds_on(area: Bounds<Pixels>) -> Bounds<Pixels> {
    let (x, y) = middle_of(area);
    Bounds { origin: point(px(x - WIDTH / 2.), px(y)), size: size(px(WIDTH), px(HEIGHT)) }
}

/// Opens the bubble window for `shell` (after the current update, so the
/// shell can be borrowed to fill it).
pub fn open(shell: Entity<Shell>, cx: &mut App) {
    cx.defer(move |cx| {
        let (display_id, area) = screen(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds_on(area))),
            display_id,
            titlebar: None,
            focus: true,
            show: true,
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            app_id: Some("BhippiOS".into()),
            window_background: if cfg!(windows) {
                gpui::WindowBackgroundAppearance::Opaque
            } else {
                gpui::WindowBackgroundAppearance::Transparent
            },
            ..Default::default()
        };
        let filler = shell.clone();
        let opened = cx.open_window(options, move |window, cx| {
            window.set_window_title("Bhippi Orchestrator");
            filler.update(cx, |shell, cx| shell.attach_bubble(window, cx));
            cx.new(|_| BubbleView { shell: filler.clone() })
        });
        if let Err(err) = opened {
            shell.update(cx, |shell, cx| {
                shell.orchestrator.open = false;
                shell.error = Some(format!("The Orchestrator could not open: {err:#}").into());
                cx.notify();
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds { origin: point(px(x), px(y)), size: size(px(w), px(h)) }
    }

    #[test]
    fn it_hangs_from_the_middle_of_its_screen() {
        let b = bounds_on(area(0., 0., 1920., 1080.));
        assert_eq!((f32::from(b.center().x), f32::from(b.origin.y)), (960., 0.));
        // A second screen to the left, a little lower.
        let b = bounds_on(area(-2560., 120., 2560., 1440.));
        assert_eq!((f32::from(b.center().x), f32::from(b.origin.y)), (-1280., 120.));
    }

    #[test]
    fn the_region_is_the_outline_in_device_pixels() {
        let shape = Shape { width: 400., height: 100., radius: 24., shoulder: 12., content: 1. };
        let points = region_points(Some(shape), 1.5);
        let middle = WIDTH / 2. * 1.5;
        assert_eq!(points[0], [(middle - 318.).round() as i32, 0]);
        assert_eq!(points.iter().map(|p| p[1]).max(), Some(150));
        assert!(points.iter().all(|p| p[0] >= 0 && p[0] as f32 <= WIDTH * 1.5));
        assert!(region_points(None, 1.).is_empty());
    }
}
