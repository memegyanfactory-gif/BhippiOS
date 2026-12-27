//! A title: it comes in, stands, and goes.

use std::sync::Arc;

use bhippi_video::doc::Clip;
use bhippi_video::table::{Prop, Say};

use super::letters::{Hand, Line, line};
use super::{Colour, Drawing, Part, Shadow, Stamp, colour, out, part, unit};

/// How a style writes when nothing else is said.
struct Style {
    weight: f64,
    spacing: f64,
    mono: bool,
}

fn style(id: &str) -> Style {
    let (weight, spacing, mono) = match id {
        "rise" => (700.0, 0.03, false),
        "track" => (300.0, 0.26, false),
        "type" => (600.0, 0.0, true),
        "lower" => (700.0, 0.0, false),
        "pop" => (800.0, -0.01, false),
        "still" => (600.0, 0.0, false),
        _ => (400.0, 0.01, false),
    };
    Style { weight, spacing, mono }
}

/// Between two lines, in letter heights.
const LINE: f32 = 1.12;

pub fn drawing(c: &Clip, now: f64, pace: f64, [w, h]: [f32; 2]) -> Drawing {
    let num = |p: Prop| c.value(p, now) as f32;
    let id = c.say(Say::Style).unwrap_or("fade");
    let style = style(id);
    let or = |v: f32, usual: f64| if v == 0.0 { usual as f32 } else { v };
    let (asked, spacing) = (num(Prop::Weight), or(num(Prop::Spacing), style.spacing));
    let weight = or(asked, style.weight).round().clamp(100.0, 900.0) as u16;
    let side = match c.say(Say::Align) {
        Some("left") => 0.0,
        Some("right") => 1.0,
        None if id == "lower" => 0.0,
        _ => 0.5,
    };
    let font = c.say(Say::Font).map(Arc::from);
    let hand = Hand {
        // Impact has no bold, and needs none unless somebody asks for it.
        thicken: font.is_none() || asked != 0.0,
        font,
        weight,
        mono: style.mono,
        apart: spacing != 0.0 || style.mono,
    };
    let lines: Vec<Arc<Line>> =
        c.text().unwrap_or_default().split('\n').map(|l| line(l.trim_end(), &hand)).collect();
    let wide = |l: &Line| l.wide + room(l, spacing) * l.letters.len().saturating_sub(1) as f32;
    let widest = lines.iter().map(|l| wide(l)).fold(0.0, f32::max);
    // What does not fit is written smaller.
    let most = w * if side == 0.5 { 0.88 } else { 0.86 };
    let mut size = num(Prop::Size) / 100.0 * unit([w, h]);
    size = size.min(most / widest.max(1e-3));
    let widest = widest * size;

    let t = (now * pace) as f32;
    let left = ((c.length as f64 - now) * pace) as f32;
    let still = id == "still";
    let away = if still { 1.0 } else { (left / 12.0).clamp(0.0, 1.0) };
    let ink = colour(c.say(Say::Colour), [255; 3]);
    let at = [num(Prop::X) * w, num(Prop::Y) * h];
    let high = lines.len() as f32 * size * LINE;
    let mut parts = Vec::new();
    let mut n = 0;
    if id == "lower" {
        parts.push(bar(c, at, size, high, t, away));
    }
    for (row, l) in lines.iter().enumerate() {
        let room = room(l, spacing);
        let x = at[0] - wide(l) * size * side;
        let base =
            at[1] + (row as f32 - (lines.len() - 1) as f32 / 2.0) * size * LINE + size * 0.35;
        let mid = (l.letters.len() as f32 - 1.0) / 2.0;
        for (i, letter) in l.letters.iter().enumerate() {
            let k = (n + letter.n) as f32;
            let off = i as f32 - mid;
            let m = moved(id, t, k, off, size);
            let x = x + (letter.x + room * i as f32) * size + m.at[0];
            let y = base + m.at[1] - if id == "rise" { (1.0 - away) * size * 0.12 } else { 0.0 };
            let much = m.much * away;
            if much > 0.003 && !letter.is_empty() {
                // It grows around its own middle.
                let by = (1.0 - m.size) * size;
                let at = [x + letter.wide / 2.0 * by, y - 0.33 * by];
                parts.push(stamp(l, i, at, size * m.size, with(ink, much)));
            }
            let typed = t / 1.7;
            let last = lines.iter().map(|l| l.letters.len()).sum::<usize>() as f32 - 1.0;
            if id == "type" && k == typed.floor().min(last) && (t / 8.0) as i64 % 2 == 0 {
                let x = x + (letter.wide + 0.04) * size;
                let at = [x, base - size * 0.68, x + size * 0.07, base + size * 0.14];
                parts.push(Part::Plate { at, round: 0.0, colour: with(ink, away) });
            }
        }
        n += l.letters.len();
    }
    let mut frame = [at[0] - widest * side, at[1] - high / 2.0, at[0] + widest * (1.0 - side), 0.0];
    frame[3] = at[1] + high / 2.0;
    if let Some(sub) = c.say(Say::Sub) {
        // Under large letters it is smaller beside them, so it stays calm.
        let part = 0.042 * unit([w, h]) / size.max(1e-3);
        let small = size * if id == "lower" { 0.52 } else { part.clamp(0.2, 0.32) };
        frame[3] +=
            below(&mut parts, sub, &hand, id, [at[0], frame[3]], small, side, t, with(ink, away));
    }
    if id == "lower" {
        frame[0] -= size * 0.42;
    }
    let shadow = Some(Shadow { much: 0.42, soft: size * 0.08, down: size * 0.025 });
    let turn = num(Prop::Turn).to_radians();
    Drawing { parts, shadow, frame, turn, around: at }
}

/// Letters that hold on to each other stay together.
fn room(l: &Line, spacing: f32) -> f32 {
    if l.joined { 0.0 } else { spacing }
}

fn with(c: [f32; 3], much: f32) -> Colour {
    [c[0], c[1], c[2], much]
}

fn stamp(l: &Arc<Line>, letter: usize, at: [f32; 2], size: f32, colour: Colour) -> Part {
    Part::Letter(Stamp { line: l.clone(), letter, at, size, colour, edge: 0.0 })
}

struct Moved {
    much: f32,
    at: [f32; 2],
    size: f32,
}

/// Where letter `k` is on its way in. `off`: how far from the middle of its
/// line, in letters.
fn moved(id: &str, t: f32, k: f32, off: f32, size: f32) -> Moved {
    let mut m = Moved { much: 1.0, at: [0.0; 2], size: 1.0 };
    let soon = |t: f32| if t >= 1.0 { 1.0 } else { 1.0 - (-10.0 * t).exp2() };
    match id {
        "still" => {}
        "rise" => {
            let from = k * 1.5;
            m.much = part(t, from, from + 7.0);
            m.at[1] = (1.0 - soon(part(t, from, from + 16.0))) * size * 0.55;
        }
        "track" => {
            m.much = part(t, off.abs() * 1.2, off.abs() * 1.2 + 16.0);
            // They come together, and then drift apart very slowly.
            let far = 0.30 * (1.0 - soon(part(t, 0.0, 46.0))) + 0.000_35 * (t - 20.0).max(0.0);
            m.at[0] = off * size * far;
        }
        "type" => m.much = f32::from(t >= k * 1.7),
        "pop" => {
            let q = part(t, k * 1.2, k * 1.2 + 11.0) - 1.0;
            let too_far = (1.0 + 2.2 * q.powi(3) + 1.2 * q * q).max(0.0);
            m.size = if q <= -1.0 { 0.01 } else { too_far.max(0.01) };
            m.much = f32::from(t >= k * 1.2);
        }
        "lower" => {
            let from = 4.0 + k * 0.5;
            m.much = part(t, from, from + 7.0);
            m.at[0] = -(1.0 - out(part(t, from, from + 12.0))) * size * 0.35;
        }
        _ => m.much = (t / 12.0).clamp(0.0, 1.0),
    }
    m
}

/// The line in colour beside a name.
fn bar(c: &Clip, at: [f32; 2], size: f32, high: f32, t: f32, away: f32) -> Part {
    let p = out(part(t, 0.0, 12.0));
    let more = if c.say(Say::Sub).is_some() { size * 0.62 } else { 0.0 };
    let long = (high + more) * 1.02;
    let x = at[0] - size * 0.42;
    let top = at[1] - high / 2.0 + (1.0 - p) * long / 2.0;
    let ink = colour(c.say(Say::Accent), [0xff, 0xb4, 0x5e]);
    Part::Plate {
        at: [x, top, x + size * 0.085, top + long * p],
        round: 0.0,
        colour: with(ink, p * away),
    }
}

/// The second, smaller line. Says how much room it takes.
#[allow(clippy::too_many_arguments)]
fn below(
    parts: &mut Vec<Part>,
    text: &str,
    hand: &Hand,
    id: &str,
    from: [f32; 2],
    size: f32,
    side: f32,
    t: f32,
    ink: Colour,
) -> f32 {
    let lower = id == "lower";
    let spacing = if lower { 0.0 } else { 0.06 };
    let l = line(text, &Hand { weight: 400, mono: false, apart: true, ..hand.clone() });
    let room = room(&l, spacing);
    let wide = l.wide + room * l.letters.len().saturating_sub(1) as f32;
    let p = match id {
        "still" => 1.0,
        "lower" => out(part(t, 10.0, 24.0)),
        _ => out(part(t, 34.0, 58.0)),
    };
    let x = from[0] - wide * size * side;
    let y = from[1] + size * if lower { 0.86 } else { 1.35 } + (1.0 - p) * size * 0.5;
    let colour = [ink[0], ink[1], ink[2], ink[3] * p * 0.9];
    for (i, letter) in l.letters.iter().enumerate().filter(|(_, l)| !l.is_empty()) {
        if colour[3] > 0.003 {
            parts.push(stamp(&l, i, [x + (letter.x + room * i as f32) * size, y], size, colour));
        }
    }
    size * if lower { 1.15 } else { 1.75 }
}
