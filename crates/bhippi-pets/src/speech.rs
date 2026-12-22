//! What the pet says in words (docs/pets-plan.md, SP2): a rounded,
//! pixel-outlined bubble with up to three wrapped lines, drawn once into an
//! [`Image`] when the pet starts saying it and then only blitted.
//!
//! Text is shaped one glyph per character (no ligatures) and rasterised by
//! `swash` with the engine's embedded Inter.

use std::cell::RefCell;

use swash::FontRef;
use swash::scale::{Render, ScaleContext, Source};
use swash::zeno::Format;

use crate::sprite::Image;

static INTER: &[u8] = include_bytes!("../../bhippi-engine/assets/fonts/Inter-Regular.ttf");

/// The most lines a bubble shows; longer text ends in "…".
pub const MAX_LINES: usize = 3;
const PAPER: u32 = 0xFFF6_F4EE;
const INK: u32 = 0xFF19_1A24;

thread_local! {
    static SCALER: RefCell<ScaleContext> = RefCell::new(ScaleContext::new());
}

fn font() -> Option<FontRef<'static>> {
    FontRef::from_index(INTER, 0)
}

/// How wide `text` is at `px`, in pixels.
pub fn measure(text: &str, px: f32) -> f32 {
    let Some(font) = font() else { return 0. };
    let metrics = font.glyph_metrics(&[]).scale(px);
    let map = font.charmap();
    text.chars().map(|c| metrics.advance_width(map.map(c))).sum()
}

/// `text` broken into lines no wider than `max_w` (words longer than a line
/// are cut), at most [`MAX_LINES`], the last ending in "…" when cut short.
pub fn wrap(text: &str, px: f32, max_w: f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    let mut cut = false;
    for word in text.split_whitespace() {
        let candidate = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
        if measure(&candidate, px) <= max_w {
            line = candidate;
            continue;
        }
        if !line.is_empty() {
            lines.push(std::mem::take(&mut line));
        }
        // A word wider than a whole line: cut it.
        let mut part = String::new();
        for c in word.chars() {
            part.push(c);
            if measure(&part, px) > max_w {
                part.pop();
                lines.push(std::mem::take(&mut part));
                part.push(c);
            }
        }
        line = part;
        if lines.len() >= MAX_LINES {
            cut = true;
            break;
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    if lines.len() > MAX_LINES {
        lines.truncate(MAX_LINES);
        cut = true;
    }
    if cut && let Some(last) = lines.last_mut() {
        while !last.is_empty() && measure(&format!("{last}…"), px) > max_w {
            last.pop();
        }
        *last = format!("{}…", last.trim_end());
    }
    lines
}

/// The bubble for `text`: `px` is the text size; `unit` the pet's pixel
/// size, so the outline and the tail match its pixel art. The tail points
/// down from the middle of the bottom edge.
pub fn bubble(text: &str, px: f32, unit: f32) -> Option<Image> {
    let font = font()?;
    let max_w = (px * 16.).round();
    let lines = wrap(text, px, max_w);
    if lines.is_empty() {
        return None;
    }
    let u = unit.round().max(1.) as i32;
    let pad = (px * 0.6).round() as i32;
    let line_h = (px * 1.3).round() as i32;
    let text_w = lines.iter().map(|l| measure(l, px).ceil() as i32).max().unwrap_or(0);
    let tail = 3 * u;
    let w = text_w + 2 * pad + 2 * u;
    let body_h = line_h * lines.len() as i32 + 2 * pad - (line_h - px.round() as i32) / 2;
    let h = body_h + tail + u;
    let mut img = Image::new(w as u32, h as u32);
    let r = 3 * u;
    // The rounded body: ink outline, paper inside.
    for y in 0..body_h {
        for x in 0..w {
            let inside = |x: i32, y: i32, inset: i32| -> bool {
                let (x0, y0, x1, y1) = (inset, inset, w - 1 - inset, body_h - 1 - inset);
                if x < x0 || y < y0 || x > x1 || y > y1 {
                    return false;
                }
                let rr = (r - inset).max(1);
                let cx = x.clamp(x0 + rr, x1 - rr);
                let cy = y.clamp(y0 + rr, y1 - rr);
                (x - cx) * (x - cx) + (y - cy) * (y - cy) <= rr * rr
            };
            if inside(x, y, u) {
                img.set(x as u32, y as u32, PAPER);
            } else if inside(x, y, 0) {
                img.set(x as u32, y as u32, INK);
            }
        }
    }
    // The tail: a stepped triangle under the middle.
    let mid = w / 2;
    for row in 0..tail + u {
        let half = (tail + u - row).max(0) / 2 + u / 2;
        for x in mid - half..=mid + half {
            let y = body_h - u + row;
            if x < 0 || x >= w || y >= h {
                continue;
            }
            let edge = x < mid - half + u || x > mid + half - u || row >= tail;
            img.set(x as u32, y as u32, if edge { INK } else { PAPER });
        }
    }
    // The words.
    SCALER.with(|ctx| {
        let mut ctx = ctx.borrow_mut();
        let mut scaler = ctx.builder(font).size(px).hint(true).build();
        let metrics = font.glyph_metrics(&[]).scale(px);
        let map = font.charmap();
        let ascent = font.metrics(&[]).scale(px).ascent;
        for (i, line) in lines.iter().enumerate() {
            let mut pen = (u + pad) as f32;
            let base = (u + pad) as f32 + ascent + (i as i32 * line_h) as f32 - px * 0.1;
            for c in line.chars() {
                let id = map.map(c);
                if let Some(glyph) =
                    Render::new(&[Source::Outline]).format(Format::Alpha).render(&mut scaler, id)
                {
                    let p = glyph.placement;
                    let gx = pen.round() as i32 + p.left;
                    let gy = base.round() as i32 - p.top;
                    for yy in 0..p.height as i32 {
                        for xx in 0..p.width as i32 {
                            let a = glyph.data[(yy * p.width as i32 + xx) as usize] as u32;
                            let (x, y) = (gx + xx, gy + yy);
                            if a == 0 || x < 0 || y < 0 || x >= w || y >= body_h {
                                continue;
                            }
                            img.set(x as u32, y as u32, mix(PAPER, INK, a));
                        }
                    }
                }
                pen += metrics.advance_width(id);
            }
        }
    });
    Some(img)
}

/// `top` over `bottom` with coverage `a` (0–255), both opaque.
fn mix(bottom: u32, top: u32, a: u32) -> u32 {
    let ch = |shift: u32| {
        let (b, t) = ((bottom >> shift) & 0xFF, (top >> shift) & 0xFF);
        (b * (255 - a) + t * a) / 255
    };
    0xFF00_0000 | ch(16) << 16 | ch(8) << 8 | ch(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_wraps_into_three_lines_ending_in_an_ellipsis() {
        let text = "Mars finished: fixed the login redirect, added a test for it, and \
                    cleaned up three old helpers nobody used any more in the auth module";
        let lines = wrap(text, 13., 200.);
        assert_eq!(lines.len(), MAX_LINES);
        assert!(lines.last().unwrap().ends_with('…'), "{lines:?}");
        assert!(lines.iter().all(|l| measure(l, 13.) <= 200.), "{lines:?}");
        assert_eq!(wrap("Short.", 13., 200.), ["Short."]);
        assert!(wrap("   ", 13., 200.).is_empty());
    }

    #[test]
    fn a_bubble_has_paper_ink_and_a_clear_outside() {
        let img = bubble("Saturn needs you", 13., 3.).unwrap();
        assert!(img.w > 60 && img.h > 20, "{}×{}", img.w, img.h);
        let px: Vec<u32> = img.px.clone();
        assert!(px.contains(&PAPER) && px.contains(&INK));
        assert_eq!(img.get(0, 0) >> 24, 0, "rounded corner is see-through");
        assert!(bubble("", 13., 3.).is_none());
    }
}
