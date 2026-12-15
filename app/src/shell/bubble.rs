//! The Orchestrator bubble's own window: borderless, always on top, out of
//! the taskbar, so double-tap Ctrl works while Bhippi is minimised or behind
//! other apps. The pill and panel are drawn by the shell
//! ([`Shell::render_bubble`]); this module makes the window, keeps it on
//! top, shapes it to what is drawn, and remembers where the user put it.
//!
//! The window cannot be see-through (the app renders without
//! DirectComposition, which the browser pane needs), so it is cut to the
//! shapes drawn in it with a window region: everything else is not part of
//! the window at all, and clicks there reach whatever is behind.

use std::cell::RefCell;

use bhippi_core::SharedStore;
use gpui::{
    App, AppContext as _, Bounds, Context, Entity, IntoElement, ParentElement, Pixels, Render,
    Styled, Window, WindowBounds, WindowKind, WindowOptions, canvas, div, point, px, size,
};

use super::Shell;
use super::orchestrator::{PANEL_MAX_HEIGHT, PANEL_WIDTH};

/// Setting: the bubble's place, `"<x> <y>"`: the bottom centre of its
/// window in screen pixels.
pub const BUBBLE_KEY: &str = "orchestrator.bubble";
/// The bubble window: room for the tallest panel, the pill and a notice.
pub const WIDTH: f32 = PANEL_WIDTH;
pub const HEIGHT: f32 = PANEL_MAX_HEIGHT + 90.;
/// Setting: places saved before the bar opened at the top were dropped (once).
const PLACE_KEY: &str = "orchestrator.bubble.top";
/// A new bar's distance from the top of the screen.
const TOP_GAP: f32 = 10.;
/// Half the bar's height: where its middle is from the window's edge.
const BAR_MIDDLE: f32 = 26.;

/// The bubble window's root: it draws whatever the shell says.
pub struct BubbleView {
    shell: Entity<Shell>,
}

impl Render for BubbleView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        SHAPES.with_borrow_mut(Vec::clear);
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
            // Painted last, once every shape has reported where it is.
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
    /// The shapes drawn this frame: bounds in window pixels and corner radius.
    static SHAPES: RefCell<Vec<(Bounds<Pixels>, f32)>> = const { RefCell::new(Vec::new()) };
    /// The region last given to each window, to skip setting it again.
    static APPLIED: RefCell<Vec<(isize, Vec<[i32; 5]>)>> = const { RefCell::new(Vec::new()) };
}

/// Makes `element` part of the bubble window's shape, with corners of
/// `radius` (`f32::INFINITY` for a capsule). Under it lies a square of its
/// own colour `bg`, so its anti-aliased corners and the window region's
/// stepped ones only ever show that colour, never the window's empty black.
pub fn shape(element: impl IntoElement, radius: f32, bg: gpui::Rgba) -> gpui::Div {
    div()
        .relative()
        .flex_none()
        .child(div().absolute().top_0().left_0().size_full().bg(bg))
        .child(element)
        .child(
            canvas(
                move |bounds, _, _| SHAPES.with_borrow_mut(|s| s.push((bounds, radius))),
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
}

/// Whether Windows' "Animation effects" are on (Settings › Accessibility ›
/// Visual effects); off means the bubble appears and goes without motion.
pub fn animations_on() -> bool {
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

/// Rounded rectangles (left, top, right, bottom, corner diameter) in device pixels.
fn region_rects(shapes: &[(Bounds<Pixels>, f32)], scale: f32) -> Vec<[i32; 5]> {
    shapes
        .iter()
        .map(|(b, radius)| {
            let (x, y) = (f32::from(b.origin.x), f32::from(b.origin.y));
            let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
            let radius = radius.min(w.min(h) / 2.);
            let px = |v: f32| (v * scale).round() as i32;
            [px(x), px(y), px(x + w), px(y + h), px(radius * 2.)]
        })
        .filter(|r| r[2] > r[0] && r[3] > r[1])
        .collect()
}

fn apply_region(hwnd: isize, scale: f32) {
    let rects = SHAPES.with_borrow(|s| region_rects(s, scale));
    let changed =
        APPLIED.with_borrow_mut(|applied| match applied.iter_mut().find(|(h, _)| *h == hwnd) {
            Some((_, last)) if *last == rects => false,
            Some((_, last)) => {
                *last = rects.clone();
                true
            }
            None => {
                applied.push((hwnd, rects.clone()));
                true
            }
        });
    if changed {
        set_region(hwnd, &rects);
    }
}

#[cfg(windows)]
fn set_region(hwnd: isize, rects: &[[i32; 5]]) {
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::Graphics::Gdi::{
        ClientToScreen, CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, RGN_OR,
        SetWindowRgn,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    let window = HWND(hwnd as *mut _);
    // SAFETY: GDI regions this function owns until SetWindowRgn takes the
    // combined one (the system frees it then); the parts are deleted here.
    // The other calls only read this app's own window.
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
        let region = CreateRectRgn(0, 0, 0, 0);
        for [l, t, r, b, d] in rects {
            // The right and bottom edges are left out, as the shape's pixels end there.
            let part = CreateRoundRectRgn(l + dx, t + dy, r + dx, b + dy, *d, *d);
            CombineRgn(Some(region), Some(region), Some(part), RGN_OR);
            let _ = DeleteObject(part.into());
        }
        SetWindowRgn(window, Some(region), true);
    }
}

#[cfg(not(windows))]
fn set_region(_: isize, _: &[[i32; 5]]) {}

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

/// Where the bubble window is: its bottom centre on screen.
pub fn anchor_of(window: &Window) -> (f32, f32) {
    // The placement Windows keeps, read back the way it was given when the
    // window opened (`bounds()` is off by the hidden frame), so a saved
    // place reopens exactly there instead of creeping.
    let b = match window.window_bounds() {
        WindowBounds::Windowed(b) | WindowBounds::Maximized(b) | WindowBounds::Fullscreen(b) => b,
    };
    (f32::from(b.origin.x) + WIDTH / 2., f32::from(b.origin.y) + HEIGHT)
}

/// The saved place, if any, and whether the card goes down from the bar.
pub fn saved_anchor(store: &SharedStore) -> Option<((f32, f32), bool)> {
    parse_place(&crate::prefs::get(store, BUBBLE_KEY)?)
}

pub fn save_anchor(store: &SharedStore, anchor: (f32, f32), down: bool) {
    let locked = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let _ = locked.set_setting(BUBBLE_KEY, &anchor_text(anchor, down));
}

/// Once: forgets the place an older version saved, so the bar opens at the
/// top centre (OS5). Later drags are kept as before.
pub fn forget_old_place(store: &SharedStore) {
    if crate::prefs::get(store, PLACE_KEY).is_some() {
        return;
    }
    let locked = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let _ = locked.set_setting(BUBBLE_KEY, "");
    let _ = locked.set_setting(PLACE_KEY, "1");
}

/// Which way the card goes, from where the bar is: down in the upper part
/// of its screen, up in the lower part. `down` is how it went so far. When
/// it turns, the window moves so that the bar itself stays where it is.
fn settle(anchor: (f32, f32), down: bool, area: Bounds<Pixels>) -> ((f32, f32), bool) {
    let bar = if down { anchor.1 - HEIGHT + BAR_MIDDLE } else { anchor.1 - BAR_MIDDLE };
    // Near the middle it keeps its way, so it does not flip back and forth.
    let share = (bar - f32::from(area.origin.y)) / f32::from(area.size.height);
    match down {
        true if share > 0.6 => ((anchor.0, bar + BAR_MIDDLE), false),
        false if share < 0.4 => ((anchor.0, bar - BAR_MIDDLE + HEIGHT), true),
        _ => (anchor, down),
    }
}

/// The place as saved: `"<x> <y>"`, with ` down` when the card goes down.
fn anchor_text((x, y): (f32, f32), down: bool) -> String {
    format!("{} {}{}", x.round(), y.round(), if down { " down" } else { "" })
}

fn parse_place(text: &str) -> Option<((f32, f32), bool)> {
    match text.strip_suffix(" down") {
        Some(rest) => Some((parse_anchor(rest)?, true)),
        None => Some((parse_anchor(text)?, false)),
    }
}

fn parse_anchor(text: &str) -> Option<(f32, f32)> {
    let mut parts = text.split_whitespace().map(str::parse::<f32>);
    let (Some(Ok(x)), Some(Ok(y)), None) = (parts.next(), parts.next(), parts.next()) else {
        return None;
    };
    (x.is_finite() && y.is_finite()).then_some((x, y))
}

/// The window's top-left for `anchor`, kept wholly inside `area` (the
/// display it is on).
fn origin_within(anchor: (f32, f32), area: Bounds<Pixels>) -> (f32, f32) {
    let (left, top) = (f32::from(area.origin.x), f32::from(area.origin.y));
    let right = left + f32::from(area.size.width);
    let bottom = top + f32::from(area.size.height);
    let x = (anchor.0 - WIDTH / 2.).min(right - WIDTH).max(left);
    let y = (anchor.1 - HEIGHT).min(bottom - HEIGHT).max(top);
    (x, y)
}

/// Where the bubble window opens: at its saved place on the display that
/// holds it (pulled back on screen if it hangs off), else at the top
/// centre of the primary display. Also whether the card goes down.
fn bounds_for(anchor: Option<(f32, f32)>, down: bool, cx: &App) -> (Bounds<Pixels>, bool) {
    let displays = cx.displays();
    let primary = cx.primary_display().or_else(|| displays.first().cloned());
    let placed = anchor.and_then(|(x, y)| {
        // A point on the bar.
        let bar = if down { y - HEIGHT + BAR_MIDDLE } else { y - BAR_MIDDLE };
        let probe = point(px(x), px(bar));
        let display = displays.iter().find(|d| d.bounds().contains(&probe))?;
        let (anchor, down) = settle((x, y), down, display.bounds());
        Some((anchor, down, display.bounds()))
    });
    let (anchor, down, area) = match (placed, primary) {
        (Some(placed), _) => placed,
        (None, Some(primary)) => {
            let area = primary.bounds();
            let centre = f32::from(area.origin.x) + f32::from(area.size.width) / 2.;
            ((centre, f32::from(area.origin.y) + TOP_GAP + HEIGHT), true, area)
        }
        (None, None) => {
            let area = Bounds { origin: point(px(0.), px(0.)), size: size(px(1920.), px(1080.)) };
            ((960., TOP_GAP + HEIGHT), true, area)
        }
    };
    let (x, y) = origin_within(anchor, area);
    (Bounds { origin: point(px(x), px(y)), size: size(px(WIDTH), px(HEIGHT)) }, down)
}

/// Opens the bubble window for `shell` (after the current update, so the
/// shell can be borrowed to fill it).
pub fn open(shell: Entity<Shell>, cx: &mut App) {
    cx.defer(move |cx| {
        let (anchor, down) = {
            let o = &shell.read(cx).orchestrator;
            (o.anchor, o.grows_down)
        };
        let (bounds, down) = bounds_for(anchor, down, cx);
        shell.update(cx, |shell, _| shell.orchestrator.grows_down = down);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            focus: true,
            show: true,
            kind: WindowKind::PopUp,
            is_movable: true,
            is_resizable: false,
            is_minimizable: false,
            app_id: Some("BhippiOS".into()),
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
    fn anchors_round_trip_and_reject_junk() {
        assert_eq!(parse_anchor("812 1001"), Some((812., 1001.)));
        assert_eq!(parse_anchor("-1500 300"), Some((-1500., 300.)));
        for bad in ["", "1", "a b", "1 2 3", "NaN 4"] {
            assert_eq!(parse_anchor(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_card_goes_to_where_there_is_room_and_the_bar_stays_put() {
        let screen = area(0., 0., 1920., 1080.);
        let bar = |(_, y): (f32, f32), down| {
            if down { y - HEIGHT + BAR_MIDDLE } else { y - BAR_MIDDLE }
        };
        // At the top it goes down; dragged low it turns, and back again.
        let top = (960., TOP_GAP + HEIGHT);
        assert_eq!(settle(top, true, screen), (top, true));
        let low = (960., 900. + HEIGHT - BAR_MIDDLE);
        let (turned, down) = settle(low, true, screen);
        assert!(!down);
        assert_eq!(bar(turned, false), bar(low, true));
        assert_eq!(settle(turned, false, screen), (turned, false));
        let (back, down) = settle((960., 200.), false, screen);
        assert!(down && bar(back, true) == 200. - BAR_MIDDLE);
        // Saved with its direction; places from before mean "up".
        assert_eq!(parse_place(&anchor_text((812., 540.), true)), Some(((812., 540.), true)));
        assert_eq!(parse_place("812 1001"), Some(((812., 1001.), false)));
        assert_eq!(parse_place(""), None);
    }

    #[test]
    fn the_bubble_stays_on_its_display() {
        let screen = area(0., 0., 1920., 1080.);
        // Fits: the window's bottom centre is the anchor.
        assert_eq!(origin_within((960., 1000.), screen), (960. - WIDTH / 2., 1000. - HEIGHT));
        // Off the left and top edges: pulled back in.
        assert_eq!(origin_within((10., 50.), screen), (0., 0.));
        // Off the right and bottom edges.
        assert_eq!(origin_within((1915., 1300.), screen), (1920. - WIDTH, 1080. - HEIGHT));
        // A second monitor to the left keeps its own coordinates.
        let left = area(-1920., 0., 1920., 1080.);
        assert_eq!(origin_within((-960., 900.), left), (-960. - WIDTH / 2., 900. - HEIGHT));
    }

    #[test]
    fn shapes_become_device_pixel_regions() {
        let shapes = [(area(10., 20., 100., 40.), f32::INFINITY), (area(0., 0., 50., 50.), 8.)];
        assert_eq!(region_rects(&shapes, 1.5), vec![[15, 30, 165, 90, 60], [0, 0, 75, 75, 24]]);
        // Empty shapes are left out.
        assert!(region_rects(&[(area(5., 5., 0., 10.), 4.)], 1.).is_empty());
    }
}
