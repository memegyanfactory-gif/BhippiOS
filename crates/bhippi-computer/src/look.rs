//! What the agent sees, as pure functions: the zoom region mapped to the
//! screen, the pointer's place in a screenshot and the marker drawn there,
//! and the "wait until the screen settles" loop over small thumbnails. The
//! [`crate::Controller`] feeds them real captures; tests feed them fakes.

use std::time::Duration;

/// A rectangle of screen pixels (top-left, size).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// The screen rectangle under `region` (`[x0, y0, x1, y1]`, edges in the
/// latest screenshot's pixels, `x0 < x1 <= width`, `y0 < y1 <= height`).
/// The screen's top-left is at `origin`, `screen` pixels across. The error
/// is a message for the agent.
pub fn zoom_rect(
    region: [f64; 4],
    shot: (u32, u32),
    origin: (i32, i32),
    screen: (u32, u32),
) -> Result<Rect, String> {
    let [x0, y0, x1, y1] = region;
    let (w, h) = (shot.0.max(1), shot.1.max(1));
    if region.iter().any(|v| !v.is_finite()) {
        return Err("`region` must be four numbers: [x0, y0, x1, y1] in screenshot pixels.".into());
    }
    if x1 <= x0 || y1 <= y0 {
        return Err(format!(
            "The region [{x0}, {y0}, {x1}, {y1}] is empty: x1 must be more than x0 and y1 more \
             than y0."
        ));
    }
    if x0 < 0. || y0 < 0. || x1 > f64::from(w) || y1 > f64::from(h) {
        return Err(format!(
            "The region [{x0}, {y0}, {x1}, {y1}] is outside the latest screenshot ({w}x{h}): \
             x from 0 to {w}, y from 0 to {h}."
        ));
    }
    let (sw, sh) = (screen.0.max(1), screen.1.max(1));
    let edge = |v: f64, shot: u32, screen: u32, up: bool| {
        let s = v * f64::from(screen) / f64::from(shot);
        let s = if up { s.ceil() } else { s.floor() };
        (s as i64).clamp(0, i64::from(screen)) as u32
    };
    let (left, right) = (edge(x0, w, sw, false), edge(x1, w, sw, true));
    let (top, bottom) = (edge(y0, h, sh, false), edge(y1, h, sh, true));
    Ok(Rect {
        x: origin.0 + left as i32,
        y: origin.1 + top as i32,
        width: (right - left).max(1),
        height: (bottom - top).max(1),
    })
}

/// Where a screen point falls in a screenshot of that screen (screenshot
/// pixels), or `None` when it is off that screen.
pub fn pointer_in_shot(
    cursor: (i32, i32),
    origin: (i32, i32),
    screen: (u32, u32),
    shot: (u32, u32),
) -> Option<(u32, u32)> {
    let (dx, dy) =
        (i64::from(cursor.0) - i64::from(origin.0), i64::from(cursor.1) - i64::from(origin.1));
    let (sw, sh) = (i64::from(screen.0.max(1)), i64::from(screen.1.max(1)));
    if dx < 0 || dy < 0 || dx >= sw || dy >= sh {
        return None;
    }
    let map = |d: i64, s: i64, n: u32| ((d * i64::from(n)) / s).min(i64::from(n.max(1)) - 1) as u32;
    Some((map(dx, sw, shot.0), map(dy, sh, shot.1)))
}

/// Draws the pointer marker into RGBA pixels: a white ring with a dark
/// edge round a red dot, small enough to leave the target readable and
/// clear on light and dark backgrounds.
pub fn draw_pointer(rgba: &mut [u8], size: (u32, u32), at: (u32, u32)) {
    const R: i64 = 7;
    let (w, h) = (i64::from(size.0), i64::from(size.1));
    if rgba.len() < (w * h * 4) as usize {
        return;
    }
    let (cx, cy) = (i64::from(at.0), i64::from(at.1));
    for y in (cy - R - 1).max(0)..=(cy + R + 1).min(h - 1) {
        for x in (cx - R - 1).max(0)..=(cx + R + 1).min(w - 1) {
            let d = (((x - cx).pow(2) + (y - cy).pow(2)) as f64).sqrt();
            let colour = if d <= 1.5 {
                Some([230, 30, 60])
            } else if (5.0..=7.0).contains(&d) {
                Some([255, 255, 255])
            } else if (4.0..5.0).contains(&d) || (7.0..=8.0).contains(&d) {
                Some([20, 20, 20])
            } else {
                None
            };
            if let Some([r, g, b]) = colour {
                let i = ((y * w + x) * 4) as usize;
                rgba[i..i + 4].copy_from_slice(&[r, g, b, 255]);
            }
        }
    }
}

/// Longest edge of the thumbnails compared while waiting for the screen.
pub const THUMB_EDGE: u32 = 160;
/// Time between thumbnails.
pub const SETTLE_STEP: Duration = Duration::from_millis(100);
/// The longest wait for the screen to settle.
pub const SETTLE_MAX: Duration = Duration::from_millis(1500);

/// Two thumbnails (RGBA, same size) show the same screen: at most one
/// pixel in 500 differs by more than a little (a blinking caret or a
/// ticking clock does not count as change).
pub fn thumbs_match(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let pixels = a.len() / 4;
    let changed = a
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.as_chunks::<4>().0.iter())
        .filter(|(p, q)| p.iter().zip(q.iter()).take(3).any(|(x, y)| x.abs_diff(*y) > 16))
        .count();
    changed <= (pixels / 500).max(1)
}

/// How waiting for the screen ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Settled {
    /// Two thumbnails in a row matched, after this many captures.
    Still(u32),
    /// Still changing when the time ran out.
    TimedOut,
    /// The run was stopped while waiting.
    Stopped,
    /// The screen could not be read.
    NoCapture,
}

/// Captures a thumbnail, then one every `step`, until two in a row match
/// or `max` has passed. Ends at once when `go_on` says no. `sleep` waits
/// one step (the real one also watches `go_on`).
pub fn settle(
    mut capture: impl FnMut() -> Option<Vec<u8>>,
    go_on: &dyn Fn() -> bool,
    mut sleep: impl FnMut(Duration),
    step: Duration,
    max: Duration,
) -> Settled {
    if !go_on() {
        return Settled::Stopped;
    }
    let Some(mut previous) = capture() else { return Settled::NoCapture };
    let steps = (max.as_millis() / step.as_millis().max(1)).max(1) as u32;
    for n in 1..=steps {
        sleep(step);
        if !go_on() {
            return Settled::Stopped;
        }
        let Some(next) = capture() else { return Settled::NoCapture };
        if thumbs_match(&previous, &next) {
            return Settled::Still(n + 1);
        }
        previous = next;
    }
    Settled::TimedOut
}

/// Waits `time` in short steps, checking `go_on` before each; false when
/// it said no (the wait ended early). `sleep` waits one step.
pub fn wait_while(
    time: Duration,
    go_on: &dyn Fn() -> bool,
    mut sleep: impl FnMut(Duration),
) -> bool {
    const STEP: Duration = Duration::from_millis(20);
    let mut left = time;
    loop {
        if !go_on() {
            return false;
        }
        if left.is_zero() {
            return true;
        }
        let step = left.min(STEP);
        sleep(step);
        left -= step;
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn zoom_regions_map_to_the_screen() {
        let shot = (1568, 882);
        let screen = (3840, 2160);
        // The whole screenshot is the whole screen.
        assert_eq!(
            zoom_rect([0., 0., 1568., 882.], shot, (0, 0), screen),
            Ok(Rect { x: 0, y: 0, width: 3840, height: 2160 })
        );
        // A quarter in the middle, edges rounded outwards.
        let r = zoom_rect([392., 220.5, 1176., 661.5], shot, (0, 0), screen).unwrap();
        assert_eq!((r.x, r.y), (960, 540));
        assert_eq!((r.width, r.height), (1920, 1080));
        // A small one keeps its own size at full resolution (scale 2.45).
        let r = zoom_rect([100., 50., 200., 90.], shot, (0, 0), screen).unwrap();
        assert_eq!((r.x, r.y, r.width, r.height), (244, 122, 246, 99));
        // Another monitor's origin is added.
        let r = zoom_rect([0., 0., 10., 10.], (100, 100), (-1920, 0), (100, 100)).unwrap();
        assert_eq!((r.x, r.y, r.width, r.height), (-1920, 0, 10, 10));
    }

    #[test]
    fn empty_and_outside_zoom_regions_are_refused() {
        let shot = (1568, 882);
        let screen = (1920, 1080);
        let err = zoom_rect([10., 10., 10., 50.], shot, (0, 0), screen).unwrap_err();
        assert!(err.contains("empty"), "{err}");
        assert!(zoom_rect([50., 10., 10., 50.], shot, (0, 0), screen).is_err());
        let err = zoom_rect([0., 0., 1569., 100.], shot, (0, 0), screen).unwrap_err();
        assert!(err.contains("1568x882"), "names the screenshot's size: {err}");
        assert!(zoom_rect([-1., 0., 10., 10.], shot, (0, 0), screen).is_err());
        assert!(zoom_rect([0., 0., 10., 883.], shot, (0, 0), screen).is_err());
        assert!(zoom_rect([0., f64::NAN, 10., 10.], shot, (0, 0), screen).is_err());
    }

    #[test]
    fn the_pointer_is_placed_and_drawn() {
        let screen = (3840, 2160);
        let shot = (1568, 882);
        assert_eq!(pointer_in_shot((0, 0), (0, 0), screen, shot), Some((0, 0)));
        assert_eq!(pointer_in_shot((1920, 1080), (0, 0), screen, shot), Some((784, 441)));
        assert_eq!(pointer_in_shot((3839, 2159), (0, 0), screen, shot), Some((1567, 881)));
        assert_eq!(pointer_in_shot((3840, 10), (0, 0), screen, shot), None, "another monitor");
        assert_eq!(pointer_in_shot((-5, 10), (0, 0), screen, shot), None);
        let size = (40, 30);
        let mut rgba = vec![0u8; 40 * 30 * 4];
        draw_pointer(&mut rgba, size, (20, 15));
        let at = |x: usize, y: usize| &rgba[(y * 40 + x) * 4..(y * 40 + x) * 4 + 4];
        assert_eq!(at(20, 15), [230, 30, 60, 255], "red centre");
        assert_eq!(at(26, 15), [255, 255, 255, 255], "white ring");
        assert_eq!(at(20, 15 - 3), [0, 0, 0, 0], "clear between dot and ring");
        assert_eq!(at(0, 0), [0, 0, 0, 0], "nothing far away");
        // At a corner it is clipped, not out of bounds.
        draw_pointer(&mut rgba, size, (0, 0));
        draw_pointer(&mut rgba, size, (39, 29));
        draw_pointer(&mut rgba[..10], size, (5, 5));
    }

    #[test]
    fn thumbnails_match_within_a_small_tolerance() {
        let a = vec![100u8; 100 * 4 * 10];
        let mut b = a.clone();
        assert!(thumbs_match(&a, &b));
        b[0] = 110; // within the per-channel tolerance
        assert!(thumbs_match(&a, &b));
        b[4] = 200; // one pixel really changed (a caret)
        assert!(thumbs_match(&a, &b));
        for px in 0..10 {
            b[px * 4 + 1] = 0;
        }
        assert!(!thumbs_match(&a, &b), "ten pixels changed");
        assert!(!thumbs_match(&a, &a[..8]), "different sizes");
    }

    /// A fake screen: thumbnails from a list (the last one repeats).
    fn frames(list: Vec<u8>) -> impl FnMut() -> Option<Vec<u8>> {
        let mut i = 0;
        move || {
            let v = list[i.min(list.len() - 1)];
            i += 1;
            Some(vec![v; 64])
        }
    }

    #[test]
    fn the_settle_loop_waits_for_two_matching_thumbnails() {
        let slept = Cell::new(0u32);
        let sleep = |_| slept.set(slept.get() + 1);
        let on = || true;
        // Changes twice, then holds still.
        let got = settle(frames(vec![0, 50, 100, 100]), &on, sleep, SETTLE_STEP, SETTLE_MAX);
        assert_eq!(got, Settled::Still(4));
        assert_eq!(slept.get(), 3);
        // Already still: one step.
        slept.set(0);
        let got =
            settle(frames(vec![7]), &on, |_| slept.set(slept.get() + 1), SETTLE_STEP, SETTLE_MAX);
        assert_eq!((got, slept.get()), (Settled::Still(2), 1));
        // Never still: gives up after 1.5 s of steps.
        let mut n = 0u8;
        let moving = || {
            n = n.wrapping_add(40);
            Some(vec![n; 64])
        };
        slept.set(0);
        let got = settle(moving, &on, |_| slept.set(slept.get() + 1), SETTLE_STEP, SETTLE_MAX);
        assert_eq!((got, slept.get()), (Settled::TimedOut, 15));
        // No screen.
        assert_eq!(settle(|| None, &on, |_| {}, SETTLE_STEP, SETTLE_MAX), Settled::NoCapture);
    }

    #[test]
    fn the_settle_loop_ends_at_once_on_a_stop() {
        let captures = Cell::new(0u32);
        let capture = || {
            captures.set(captures.get() + 1);
            Some(vec![captures.get() as u8 * 40; 64])
        };
        // Stopped before it starts: nothing is captured.
        assert_eq!(settle(capture, &|| false, |_| {}, SETTLE_STEP, SETTLE_MAX), Settled::Stopped);
        assert_eq!(captures.get(), 0);
        // Stopped during the second wait: no capture after it.
        let slept = Cell::new(0u32);
        let go_on = || slept.get() < 2;
        let got = settle(capture, &go_on, |_| slept.set(slept.get() + 1), SETTLE_STEP, SETTLE_MAX);
        assert_eq!(got, Settled::Stopped);
        assert_eq!(captures.get(), 2);
    }

    #[test]
    fn a_wait_ends_on_time_or_at_once_on_a_stop() {
        let slept = Cell::new(Duration::ZERO);
        let sleep = |d| slept.set(slept.get() + d);
        assert!(wait_while(Duration::from_millis(250), &|| true, sleep));
        assert_eq!(slept.get(), Duration::from_millis(250), "the whole time, no more");
        // Stopped before it starts: no sleep at all.
        slept.set(Duration::ZERO);
        assert!(!wait_while(Duration::from_secs(10), &|| false, sleep));
        assert_eq!(slept.get(), Duration::ZERO);
        // Stopped after 60 ms of a 10 s wait: it ends within one step.
        slept.set(Duration::ZERO);
        let go_on = || slept.get() < Duration::from_millis(60);
        assert!(!wait_while(Duration::from_secs(10), &go_on, sleep));
        assert_eq!(slept.get(), Duration::from_millis(60));
        assert!(wait_while(Duration::ZERO, &|| true, |_| panic!("nothing to wait for")));
    }
}
