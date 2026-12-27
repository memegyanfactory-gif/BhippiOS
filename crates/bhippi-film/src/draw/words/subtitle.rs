//! A line of subtitles: one or two rows, or a few large words at a time.

use std::sync::Arc;

use bhippi_video::doc::Clip;
use bhippi_video::table::Say;

use super::letters::{Hand, Line, line};
use super::{Drawing, PACE, Part, Shadow, Stamp, colour, unit};

struct One {
    line: Arc<Line>,
    wide: f32,
    /// Its number in the whole text.
    n: usize,
}

/// `now` counts 30 pictures a second, `pace` makes them from those of the
/// video. `at` is where the lowest row stands, 0 top to 1 bottom.
pub fn drawing(
    c: &Clip,
    now: f64,
    pace: f64,
    style: &str,
    at: Option<f64>,
    [w, h]: [f32; 2],
) -> Drawing {
    let (phone, big) = (w / h < 0.85, style == "big");
    let size = unit([w, h])
        * match (big, phone) {
            (true, true) => 0.108,
            (true, false) => 0.078,
            (false, true) => 0.062,
            (false, false) => 0.049,
        };
    let weight = if big { 800 } else { 700 };
    let hand = Hand { font: None, weight, mono: false, apart: false, thicken: true };
    let text = c.text().unwrap_or_default();
    let mut words = 0;
    let mut paragraphs: Vec<Vec<One>> = Vec::new();
    for l in text.lines() {
        let one = |q: &str| {
            let line = if big { line(&q.to_uppercase(), &hand) } else { line(q, &hand) };
            words += 1;
            One { wide: line.wide * size, line, n: words - 1 }
        };
        paragraphs.push(l.split_whitespace().map(one).collect());
    }
    if words == 0 {
        return Drawing::default();
    }
    let gap = line(" ", &hand).wide * size * if big { 1.05 } else { 1.0 };
    let most = w * if phone { 0.82 } else { 0.66 };
    let long = c.length as f64 * pace / PACE;
    let now = (now / PACE) as f32;
    // When each word is said; without times they are spread evenly.
    let said = |i: usize| match c.words.get(i) {
        Some(word) if c.words.len() == words => word.at as f32,
        _ => (i as f64 / words as f64 * long * 0.9) as f32,
    };
    let mut rows: Vec<Vec<One>> = if big {
        paragraphs.into_iter().flat_map(|p| wrap(p, gap, most, 3)).collect()
    } else {
        paragraphs.into_iter().flat_map(|p| even(p, gap, most)).collect()
    };
    let mut first = true;
    if big {
        // One row at a time, as phones show it.
        let i = rows.iter().rposition(|r| now >= said(r[0].n) - 0.05).unwrap_or(0);
        first = i == 0;
        rows = vec![rows.swap_remove(i)];
    }
    let step = size * 1.28;
    let y = at.map_or_else(|| usual(style, [w, h]), |a| a as f32) * h;
    // Below the middle they grow upwards, above it downwards.
    let top = if y > h / 2.0 { y - (rows.len() - 1) as f32 * step } else { y };
    let much = ((now * 30.0 + 1.0) / 4.0).min((long as f32 - now) * 30.0 / 4.0).clamp(0.0, 1.0);
    let ink = colour(c.say(Say::Colour), [255; 3]);
    let (mut plates, mut edges, mut parts) = (Vec::new(), Vec::new(), Vec::new());
    let mut widest = 0.0f32;
    for (r, row) in rows.iter().enumerate() {
        let wide = width(row, gap);
        widest = widest.max(wide);
        let (mut x, y) = ((w - wide) / 2.0, top + r as f32 * step);
        if style == "plate" {
            let at = [x - size * 0.42, y - size * 0.93, x + wide + size * 0.42, y + size * 0.35];
            plates.push(Part::Plate {
                at,
                round: size * 0.2,
                colour: [0.04, 0.04, 0.047, 0.74 * much],
            });
        }
        for q in row {
            let (from, to) = (said(q.n), if q.n + 1 < words { said(q.n + 1) } else { f32::MAX });
            let (is_now, was) = (now >= from && now < to, now >= from);
            let mut colour = [ink[0], ink[1], ink[2], much];
            let mut grown = 1.0;
            if style == "word" && !was {
                colour[3] *= 0.42;
            }
            if big {
                if is_now {
                    colour = [1.0, 0.831, 0.361, much];
                    grown = 1.0 + 0.10 * (1.0 - (now - from) / 0.16).max(0.0);
                } else if now < from - 0.05 && !first {
                    colour[3] *= 0.55;
                }
            }
            let mid = [x + q.wide / 2.0, y - size * 0.35];
            for (i, l) in q.line.letters.iter().enumerate().filter(|(_, l)| !l.is_empty()) {
                let at = [mid[0] + (x + l.x * size - mid[0]) * grown, mid[1] + size * 0.35 * grown];
                let stamp = |colour, edge| {
                    let line = q.line.clone();
                    Part::Letter(Stamp { line, letter: i, at, size: size * grown, colour, edge })
                };
                if big {
                    edges.push(stamp([0.0, 0.0, 0.0, 0.88 * colour[3]], 0.17));
                }
                parts.push(stamp(colour, 0.0));
            }
            if style == "word" && is_now {
                let far = (now - from) / (to - from).clamp(0.12, 0.5);
                let at = [x, y + size * 0.19, x + q.wide * far.min(1.0), y + size * 0.245];
                parts.push(Part::Plate {
                    at,
                    round: 0.0,
                    colour: [ink[0], ink[1], ink[2], much * 0.95],
                });
            }
            x += q.wide + gap;
        }
    }
    let shadow = Shadow { much: 0.7 * much, soft: size * 0.12, down: size * 0.03 };
    let shadow = (!big && style != "plate").then_some(shadow);
    plates.append(&mut edges);
    plates.append(&mut parts);
    let bottom = top + (rows.len() - 1) as f32 * step + size * 0.38;
    let frame = [(w - widest) / 2.0, top - size, (w + widest) / 2.0, bottom];
    Drawing { parts: plates, shadow, frame, ..Drawing::default() }
}

/// Where they stand when nobody has said so.
pub fn usual(style: &str, [w, h]: [f32; 2]) -> f32 {
    match (style == "big", w / h < 0.85) {
        (true, true) => 0.72,
        (true, false) => 0.84,
        _ => 0.885,
    }
}

fn width(row: &[One], gap: f32) -> f32 {
    row.iter().map(|q| q.wide).sum::<f32>() + gap * row.len().saturating_sub(1) as f32
}

/// Rows that are at most so wide and have at most so many words.
fn wrap(words: Vec<One>, gap: f32, most: f32, count: usize) -> Vec<Vec<One>> {
    let mut rows: Vec<Vec<One>> = Vec::new();
    for q in words {
        match rows.last_mut() {
            Some(r) if r.len() < count && width(r, gap) + gap + q.wide <= most => r.push(q),
            _ => rows.push(vec![q]),
        }
    }
    rows
}

/// As many rows as are needed, all of about the same width: no single word
/// in the last one.
fn even(words: Vec<One>, gap: f32, most: f32) -> Vec<Vec<One>> {
    let rows = |most: f32| {
        let (mut n, mut x) = (0, f32::MAX);
        for q in &words {
            if x + gap + q.wide <= most {
                x += gap + q.wide;
            } else {
                (n, x) = (n + 1, q.wide);
            }
        }
        n
    };
    let need = rows(most);
    let (mut low, mut high) = (most / need.max(1) as f32 / 2.0, most);
    for _ in 0..12 {
        let mid = (low + high) / 2.0;
        if rows(mid) <= need { high = mid } else { low = mid }
    }
    wrap(words, gap, if need > 1 { high } else { most }, usize::MAX)
}
