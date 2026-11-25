//! Where the window was: its normal (restored) size and position and
//! whether it was maximised, saved when Bhippi quits and used for the next
//! start. The smoke and benchmark runs neither read nor save it.

use bhippi_core::SharedStore;
use gpui::{App, Bounds, DisplayId, Pixels, WindowBounds, point, px, size};

/// Setting: `"<windowed|maximized> <x> <y> <width> <height>"` in logical pixels.
pub const WINDOW_KEY: &str = "window.bounds";
/// A new window's size, centred on the primary display.
pub const DEFAULT_SIZE: (f32, f32) = (1360., 860.);
/// The smallest the window may be made.
pub const MIN_SIZE: (f32, f32) = (900., 560.);

/// The smoke run's window size: [`DEFAULT_SIZE`], or `BHIPPI_SMOKE_SIZE`
/// (e.g. `1280x688`, what a 1920×1080 display at 150% leaves) to check
/// layouts at higher display scales; never below [`MIN_SIZE`].
pub fn smoke_size() -> (f32, f32) {
    std::env::var("BHIPPI_SMOKE_SIZE")
        .ok()
        .and_then(|v| {
            let (w, h) = v.split_once('x')?;
            Some((w.trim().parse::<f32>().ok()?, h.trim().parse::<f32>().ok()?))
        })
        .map_or(DEFAULT_SIZE, |(w, h)| (w.max(MIN_SIZE.0), h.max(MIN_SIZE.1)))
}

/// The setting's text for `bounds` (full screen is saved as its restore size).
pub fn format_bounds(bounds: &WindowBounds) -> String {
    let (kind, b) = match bounds {
        WindowBounds::Maximized(b) => ("maximized", b),
        WindowBounds::Windowed(b) | WindowBounds::Fullscreen(b) => ("windowed", b),
    };
    format!(
        "{kind} {} {} {} {}",
        f32::from(b.origin.x).round(),
        f32::from(b.origin.y).round(),
        f32::from(b.size.width).round(),
        f32::from(b.size.height).round()
    )
}

/// Reads [`format_bounds`]' text; `None` when it is not that, or the size is
/// smaller than [`MIN_SIZE`].
pub fn parse_bounds(text: &str) -> Option<WindowBounds> {
    let mut parts = text.split_whitespace();
    let kind = parts.next()?;
    let numbers: Vec<f32> = parts.map(|p| p.parse().ok()).collect::<Option<_>>()?;
    let [x, y, w, h] = numbers[..] else { return None };
    if !(x.is_finite() && y.is_finite()) || w < MIN_SIZE.0 || h < MIN_SIZE.1 {
        return None;
    }
    let bounds = Bounds { origin: point(px(x), px(y)), size: size(px(w), px(h)) };
    match kind {
        "windowed" => Some(WindowBounds::Windowed(bounds)),
        "maximized" => Some(WindowBounds::Maximized(bounds)),
        _ => None,
    }
}

/// The display whose area holds the centre of `bounds`.
fn display_for(bounds: &Bounds<Pixels>, cx: &App) -> Option<DisplayId> {
    let centre = bounds.center();
    cx.displays().into_iter().find(|d| d.bounds().contains(&centre)).map(|d| d.id())
}

/// Where to open the window: the saved place when it is still on a
/// display, else [`DEFAULT_SIZE`] centred on the primary one.
pub fn initial(store: &SharedStore, cx: &App) -> (WindowBounds, Option<DisplayId>) {
    let saved = crate::prefs::get(store, WINDOW_KEY).and_then(|text| parse_bounds(&text));
    if let Some(bounds) = saved {
        let restore = match &bounds {
            WindowBounds::Windowed(b)
            | WindowBounds::Maximized(b)
            | WindowBounds::Fullscreen(b) => *b,
        };
        if let Some(display) = display_for(&restore, cx) {
            return (bounds, Some(display));
        }
    }
    let centred = Bounds::centered(None, size(px(DEFAULT_SIZE.0), px(DEFAULT_SIZE.1)), cx);
    (WindowBounds::Windowed(centred), None)
}

/// Saves where the window is now.
pub fn save(store: &SharedStore, bounds: &WindowBounds) {
    let locked = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Err(err) = locked.set_setting(WINDOW_KEY, &format_bounds(bounds)) {
        crate::diagnostics::log(&format!("could not save the window's place: {err}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds { origin: point(px(x), px(y)), size: size(px(w), px(h)) }
    }

    #[test]
    fn round_trips_windowed_and_maximized() {
        let windowed = WindowBounds::Windowed(rect(120., -8., 1400., 900.));
        assert_eq!(format_bounds(&windowed), "windowed 120 -8 1400 900");
        assert_eq!(parse_bounds(&format_bounds(&windowed)), Some(windowed));
        let maximized = WindowBounds::Maximized(rect(1920., 40., 1200., 800.));
        assert_eq!(parse_bounds(&format_bounds(&maximized)), Some(maximized));
        // Full screen comes back as a normal window of its restore size.
        let full = WindowBounds::Fullscreen(rect(0., 0., 1000., 700.));
        assert_eq!(
            parse_bounds(&format_bounds(&full)),
            Some(WindowBounds::Windowed(rect(0., 0., 1000., 700.)))
        );
    }

    #[test]
    fn rejects_junk_and_tiny_windows() {
        for bad in ["", "windowed", "windowed 1 2 3", "zoomed 0 0 1200 800", "windowed a b c d"] {
            assert_eq!(parse_bounds(bad), None, "{bad:?}");
        }
        assert_eq!(parse_bounds("windowed 0 0 300 200"), None);
        assert_eq!(parse_bounds("windowed 0 0 1200 800 9"), None);
    }
}
