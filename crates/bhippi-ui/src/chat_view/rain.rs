//! The faint character rain behind the chat column: a few soft blocks of
//! monospace characters whose cells change now and then while a brighter
//! band drifts down through them.
//!
//! Cheap on purpose: one small view that paints shaped lines into a canvas,
//! redrawn at most [`FPS`] times a second, only while it is on screen, the
//! window was active in the last [`IDLE_PAUSE`], Windows' animation effects
//! are on and the `chat_background` setting is on. It never makes the
//! transcript lay out again (the transcript is a cached view of its own).

use std::time::{Duration, Instant};

use gpui::{
    App, Bounds, Context, Hsla, IntoElement, Pixels, Render, SharedString, Task, TextRun, Window,
    canvas, div, point, prelude::*, px,
};

use crate::status;
use crate::theme::{active_theme, mono_font, ui_prefs};

/// Redraws per second, at most.
pub const FPS: u64 = 8;
/// The rain stops after the window has been inactive this long.
pub const IDLE_PAUSE: Duration = Duration::from_secs(30);
/// Peak opacity of a character (the brightest cell of the band).
pub const PEAK_ALPHA: f32 = 0.06;
/// Opacity of a character away from the band.
pub const BASE_ALPHA: f32 = 0.035;
const FONT_SIZE: f32 = 11.;
const LINE_H: f32 = 14.;

const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789#$%&*+=<>";

/// One block of characters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RainColumn {
    /// Left edge and top as fractions of the area (0–1).
    pub x: f32,
    pub y: f32,
    /// Size in character cells.
    pub cols: usize,
    pub rows: usize,
    /// How fast the bright band moves down, in rows per second.
    pub speed: f32,
    /// Where the band starts, 0–1 of the way down.
    pub phase: f32,
    pub seed: u64,
}

/// A good 64-bit mix (splitmix64): the same input always gives the same rain.
pub fn mix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

fn unit(x: u64) -> f32 {
    (x >> 40) as f32 / (1u64 << 24) as f32
}

/// `count` blocks for `seed`, spread across the width without overlapping
/// much: each takes one slot of an even split and wanders inside it.
pub fn columns(seed: u64, count: usize) -> Vec<RainColumn> {
    let slot = 1. / count.max(1) as f32;
    (0..count)
        .map(|i| {
            let h = |k: u64| mix64(seed ^ mix64(i as u64 * 31 + k));
            RainColumn {
                x: slot * i as f32 + slot * 0.1 + unit(h(1)) * slot * 0.35,
                y: 0.05 + unit(h(2)) * 0.5,
                cols: 10 + (h(3) % 9) as usize,
                rows: 16 + (h(4) % 20) as usize,
                speed: 1.5 + unit(h(5)) * 2.5,
                phase: unit(h(6)),
                seed: h(7),
            }
        })
        .collect()
}

/// Row `row` of a block at animation tick `tick` (FPS ticks a second).
/// Each cell keeps its character for a while (its own period, 1–4 s) and
/// about a quarter of the cells are blank, so the blocks look loose.
pub fn row_text(column: &RainColumn, row: usize, tick: u64) -> String {
    (0..column.cols)
        .map(|c| {
            let cell = mix64(column.seed ^ ((row as u64) << 20) ^ c as u64);
            let period = FPS + cell % (3 * FPS);
            let epoch = (tick + cell % period) / period;
            let pick = mix64(cell ^ epoch.wrapping_mul(0x2545_F491_4F6C_DD1D));
            if pick.is_multiple_of(4) {
                ' '
            } else {
                ALPHABET[(pick >> 8) as usize % ALPHABET.len()] as char
            }
        })
        .collect()
}

/// Opacity (0–1, before [`PEAK_ALPHA`]) of row `row` at `seconds`: soft
/// fades at the top and bottom of the block, brighter near the band.
pub fn row_alpha(column: &RainColumn, row: usize, seconds: f32) -> f32 {
    let rows = column.rows.max(1) as f32;
    let at = row as f32 + 0.5;
    let edge = (at / 4.).min((rows - at) / 4.).clamp(0., 1.);
    let span = rows + 8.;
    let head = (column.phase * span + seconds * column.speed).rem_euclid(span) - 4.;
    let distance = at - head;
    // A short bright head with a longer tail above it.
    let band = if distance <= 0. && distance > -8. {
        1. + distance / 8.
    } else if distance > 0. && distance < 1.5 {
        1. - distance / 1.5
    } else {
        0.
    };
    let base = BASE_ALPHA / PEAK_ALPHA;
    edge * (base + (1. - base) * band)
}

/// How many blocks fit `width` pixels.
pub fn column_count(width: f32) -> usize {
    ((width / 260.).round() as usize).clamp(2, 6)
}

/// The rain view. The chat view owns one and draws it behind its column.
pub struct Rain {
    seed: u64,
    epoch: Instant,
    /// The window was last seen active at this time.
    active_at: Instant,
    /// Drawn since the last tick (on screen).
    drawn: bool,
    ticker: Option<Task<()>>,
    _activation: gpui::Subscription,
}

impl Rain {
    pub fn new(seed: u64, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.active_at = Instant::now();
                cx.notify();
            }
        });
        Self {
            seed,
            epoch: Instant::now(),
            active_at: Instant::now(),
            drawn: false,
            ticker: None,
            _activation: activation,
        }
    }

    /// Whether the rain should draw at all.
    pub fn enabled(cx: &App) -> bool {
        status::motion(cx) && ui_prefs(cx).chat_background
    }

    fn ensure_ticker(&mut self, cx: &mut Context<Self>) {
        if self.ticker.is_some() {
            return;
        }
        self.ticker = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(1000 / FPS)).await;
                let keep = this.update(cx, |this, cx| {
                    let go = this.drawn && this.active_at.elapsed() < IDLE_PAUSE;
                    this.drawn = false;
                    if go {
                        cx.notify();
                    } else {
                        this.ticker = None;
                    }
                    go
                });
                if !matches!(keep, Ok(true)) {
                    break;
                }
            }
        }));
    }
}

impl Render for Rain {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !Self::enabled(cx) {
            self.ticker = None;
            return div().into_any_element();
        }
        if window.is_window_active() {
            self.active_at = Instant::now();
        }
        self.drawn = true;
        self.ensure_ticker(cx);
        let seconds = self.epoch.elapsed().as_secs_f32();
        let tick = (seconds * FPS as f32) as u64;
        let seed = self.seed;
        let color: Hsla = active_theme(window, cx).text.into();
        let font = mono_font(cx);
        canvas(
            |_, _, _| {},
            move |bounds: Bounds<Pixels>, _, window, cx| {
                let width = f32::from(bounds.size.width);
                let height = f32::from(bounds.size.height);
                for column in columns(seed, column_count(width)) {
                    let left = bounds.origin.x + px(column.x * width);
                    let top = f32::from(bounds.origin.y) + column.y * height;
                    for row in 0..column.rows {
                        let y = top + row as f32 * LINE_H;
                        if y + LINE_H > f32::from(bounds.bottom()) {
                            break;
                        }
                        let alpha = row_alpha(&column, row, seconds) * PEAK_ALPHA;
                        if alpha < 0.004 {
                            continue;
                        }
                        let text = SharedString::from(row_text(&column, row, tick));
                        let run = TextRun {
                            len: text.len(),
                            font: font.clone(),
                            color: color.opacity(alpha),
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        let line =
                            window.text_system().shape_line(text, px(FONT_SIZE), &[run], None);
                        let _ = line.paint(point(left, px(y)), px(LINE_H), window, cx);
                    }
                }
            },
        )
        .size_full()
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_seed_gives_the_same_rain() {
        let a = columns(7, 5);
        assert_eq!(a, columns(7, 5));
        assert_ne!(a, columns(8, 5));
        for column in &a {
            assert_eq!(row_text(column, 3, 40), row_text(column, 3, 40));
            assert_eq!(row_text(column, 3, 40).chars().count(), column.cols);
        }
    }

    #[test]
    fn blocks_stay_inside_their_slots() {
        let cols = columns(42, 4);
        for (i, column) in cols.iter().enumerate() {
            let slot = 0.25;
            assert!(column.x >= slot * i as f32 && column.x < slot * (i + 1) as f32);
            assert!((0. ..1.).contains(&column.y));
            assert!((10..=18).contains(&column.cols));
            assert!((16..=35).contains(&column.rows));
        }
    }

    #[test]
    fn cells_change_slowly() {
        let column = columns(3, 1)[0];
        let row = |tick| row_text(&column, 5, tick);
        // From one frame to the next, at most a few cells change.
        let changed = row(100).chars().zip(row(101).chars()).filter(|(a, b)| a != b).count();
        assert!(changed <= 4, "{changed} cells changed in one frame");
        // Over a minute, most of them have.
        let later = row(100 + 60 * FPS);
        let moved = row(100).chars().zip(later.chars()).filter(|(a, b)| a != b).count();
        assert!(moved > column.cols / 3, "{moved}");
    }

    #[test]
    fn rows_fade_at_the_ends_and_stay_faint() {
        let column = RainColumn { x: 0., y: 0., cols: 10, rows: 20, speed: 2., phase: 0., seed: 1 };
        for t in [0., 1.3, 7.9] {
            for row in 0..20 {
                let a = row_alpha(&column, row, t);
                assert!((0. ..=1.).contains(&a), "{a}");
            }
            assert!(row_alpha(&column, 0, t) < 0.2);
        }
        // Somewhere in the block the band lights a row fully.
        let peak = (0..200)
            .map(|i| (0..20).map(|r| row_alpha(&column, r, i as f32 * 0.1)).fold(0., f32::max))
            .fold(0., f32::max);
        assert!(peak > 0.9);
        const { assert!(PEAK_ALPHA <= 0.06 && BASE_ALPHA >= 0.03) };
    }

    #[test]
    fn wider_areas_get_more_blocks() {
        assert_eq!(column_count(300.), 2);
        assert_eq!(column_count(1000.), 4);
        assert_eq!(column_count(4000.), 6);
    }
}
