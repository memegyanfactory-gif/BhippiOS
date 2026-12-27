//! Draws a list of letters and plates into a picture just large enough.

use bhippi_video::seen::Blend;
use zeno::{Command, Join, Mask, Stroke, Transform, Vector};

use super::super::lay::{Place, lay};
use super::super::sheet::{Sheet, over};
use super::{Colour, Drawing, Part, Shadow, Stamp, emoji};

/// Words as they were drawn, and where their picture begins.
#[derive(Debug)]
pub struct Ink {
    pub sheet: Sheet,
    pub at: [i32; 2],
}

/// Where a shape covers the picture, and how much.
struct Cover {
    much: Vec<u8>,
    at: [i32; 2],
    size: [u32; 2],
}

enum Piece<'a> {
    Cover(Cover, Colour),
    Emoji(&'a Stamp),
}

pub fn draw(d: &Drawing, size: [u32; 2]) -> Option<Ink> {
    let turn = Transform::rotation(zeno::Angle::from_radians(d.turn));
    let back = Transform::translation(-d.around[0], -d.around[1]);
    let turn = then(&then(&back, &turn), &Transform::translation(d.around[0], d.around[1]));
    let mut pieces = Vec::new();
    let mut all: Option<[i32; 4]> = None;
    let mut wider = |b: [i32; 4]| {
        let a = all.unwrap_or(b);
        all = Some([a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]);
    };
    for p in &d.parts {
        let Some((cover, colour)) = cover(p, &turn) else {
            if let Part::Letter(s) = p {
                wider(emoji::room(s, &turn));
                pieces.push(Piece::Emoji(s));
            }
            continue;
        };
        if cover.size.contains(&0) {
            continue;
        }
        let ([x, y], [w, h]) = (cover.at, cover.size.map(|n| n as i32));
        wider([x, y, x + w, y + h]);
        pieces.push(Piece::Cover(cover, colour));
        if let Part::Letter(s) = p
            && s.edge == 0.0
            && !s.line.letters[s.letter].coloured.is_empty()
        {
            wider(emoji::room(s, &turn));
            pieces.push(Piece::Emoji(s));
        }
    }
    let mut b = all?;
    if let Some(s) = &d.shadow {
        let far = (s.soft * 3.0 + s.down + 2.0).ceil() as i32;
        b = [b[0] - far, b[1] - far, b[2] + far, b[3] + far];
    }
    // Only what can be seen, and a whole number of steps of the shadow.
    let b = [b[0].max(0), b[1].max(0), b[2].min(size[0] as i32), b[3].min(size[1] as i32)];
    if b[2] <= b[0] || b[3] <= b[1] {
        return None;
    }
    let at = [b[0], b[1]];
    let mut sheet = Sheet::new([(b[2] - b[0]) as u32, (b[3] - b[1]) as u32], None);
    if let Some(s) = &d.shadow {
        shade(&mut sheet, at, d, s, &turn);
    }
    for p in pieces {
        match p {
            Piece::Cover(c, colour) => stamp(&mut sheet, at, &c, colour),
            Piece::Emoji(s) => {
                for (picture, place) in emoji::places(s, &d.around, d.turn, at) {
                    let place: Place = place;
                    lay(&mut sheet, &picture, &place, f64::from(s.colour[3]), Blend::Normal);
                }
            }
        }
    }
    Some(Ink { sheet, at })
}

/// None for a letter without an outline.
fn cover(p: &Part, turn: &Transform) -> Option<(Cover, Colour)> {
    match p {
        Part::Letter(s) => {
            let outline = &s.line.letters[s.letter].outline;
            if outline.is_empty() {
                return None;
            }
            Some((mask(outline, s.edge, then(&stands(s), turn)), s.colour))
        }
        Part::Plate { at, round, colour } => Some((mask(&plate(*at, *round), 0.0, *turn), *colour)),
    }
}

/// From a letter's own measure to its place.
fn stands(s: &Stamp) -> Transform {
    Transform::new(s.size, 0.0, 0.0, s.size, s.at[0], s.at[1])
}

/// One after the other. (`Transform::then` of zeno 0.3.3 mixes up the two
/// sides as soon as something is turned.)
fn then(a: &Transform, b: &Transform) -> Transform {
    let on = |x: f32, y: f32| [x * b.xx + y * b.yx, x * b.xy + y * b.yy];
    let ([xx, xy], [yx, yy], [x, y]) = (on(a.xx, a.xy), on(a.yx, a.yy), on(a.x, a.y));
    Transform::new(xx, xy, yx, yy, x + b.x, y + b.y)
}

fn mask(outline: &[Command], edge: f32, t: Transform) -> Cover {
    let mut m = Mask::new(outline);
    if edge > 0.0 {
        let mut stroke = Stroke::new(edge);
        stroke.join(Join::Round);
        m.style(stroke);
    }
    let (much, p) = m.transform(Some(t)).render();
    Cover { much, at: [p.left, p.top], size: [p.width, p.height] }
}

fn plate([l, t, r, b]: [f32; 4], round: f32) -> Vec<Command> {
    use Command::{Close, CurveTo, LineTo, MoveTo};
    let p = Vector::new;
    let k = round.min((r - l) / 2.0).min((b - t) / 2.0).max(0.0);
    if k == 0.0 {
        return vec![MoveTo(p(l, t)), LineTo(p(r, t)), LineTo(p(r, b)), LineTo(p(l, b)), Close];
    }
    let c = k * 0.447_7;
    vec![
        MoveTo(p(l + k, t)),
        LineTo(p(r - k, t)),
        CurveTo(p(r - c, t), p(r, t + c), p(r, t + k)),
        LineTo(p(r, b - k)),
        CurveTo(p(r, b - c), p(r - c, b), p(r - k, b)),
        LineTo(p(l + k, b)),
        CurveTo(p(l + c, b), p(l, b - c), p(l, b - k)),
        LineTo(p(l, t + k)),
        CurveTo(p(l, t + c), p(l + c, t), p(l + k, t)),
        Close,
    ]
}

/// Calls with the row of the sheet, the row of the cover, where they meet
/// and for how long.
fn rows(
    size: [u32; 2],
    at: [i32; 2],
    c: &Cover,
    mut f: impl FnMut(usize, usize, usize, usize, usize),
) {
    let [w, h] = size.map(|n| n as i32);
    let [x, y] = [c.at[0] - at[0], c.at[1] - at[1]];
    let [cw, ch] = c.size.map(|n| n as i32);
    let (left, right) = (x.max(0), (x + cw).min(w));
    if right <= left {
        return;
    }
    for row in y.max(0)..(y + ch).min(h) {
        let from = ((row - y) * cw + left - x) as usize;
        f(row as usize, from, left as usize, (right - left) as usize, from);
    }
}

fn stamp(sheet: &mut Sheet, at: [i32; 2], c: &Cover, colour: Colour) {
    let [r, g, b] = [0, 1, 2].map(|i| (colour[i].clamp(0.0, 1.0) * 255.0).round() as u8);
    let edge = edges(colour);
    let ink = [b, g, r, 255].repeat(c.size[0] as usize);
    let mut cover = vec![0u16; c.size[0] as usize];
    let wide = sheet.size[0] as usize;
    rows(sheet.size, at, c, |row, from, left, n, _| {
        for (to, m) in cover.iter_mut().zip(&c.much[from..from + n]) {
            *to = edge[usize::from(*m)];
        }
        let to = (row * wide + left) * 4;
        over(&mut sheet.bgra[to..to + n * 4], &ink[..n * 4], &cover[..n], Blend::Normal);
    });
}

/// How much of a colour a half covered pixel gets, up to 256. Light letters
/// get a little more than half and dark ones a little less: so thin lines
/// look as strong as they are, as picture programs do it.
fn edges(colour: Colour) -> [u16; 256] {
    const GAMMA: f32 = 1.0 / 1.45;
    let light = 0.3 * colour[0] + 0.59 * colour[1] + 0.11 * colour[2];
    let mut to = [0; 256];
    for (i, to) in to.iter_mut().enumerate() {
        let m = i as f32 / 255.0;
        let (up, down) = (m.powf(GAMMA), 1.0 - (1.0 - m).powf(GAMMA));
        let m = down + (up - down) * light.clamp(0.0, 1.0);
        *to = (m * colour[3].clamp(0.0, 1.0) * 256.0).round() as u16;
    }
    to
}

/// The shadow of all letters at once. Drawn small, because it is soft.
fn shade(sheet: &mut Sheet, at: [i32; 2], d: &Drawing, s: &Shadow, turn: &Transform) {
    let k = (s.soft / 2.0).clamp(1.0, 8.0).floor();
    let small = sheet.size.map(|n| (n as f32 / k).ceil() as usize + 1);
    let mut sum = vec![0f32; small[0] * small[1]];
    let to = Transform::translation(-at[0] as f32, -at[1] as f32 + s.down);
    let to = then(&to, &Transform::scale(1.0 / k, 1.0 / k));
    for p in &d.parts {
        let Part::Letter(l) = p else { continue };
        let outline = &l.line.letters[l.letter].outline;
        if outline.is_empty() {
            continue;
        }
        let c = mask(outline, l.edge, then(&then(&stands(l), turn), &to));
        let much = l.colour[3] / 255.0;
        rows(small.map(|n| n as u32), [0, 0], &c, |row, from, left, n, _| {
            let sum = &mut sum[row * small[0] + left..][..n];
            for (to, m) in sum.iter_mut().zip(&c.much[from..from + n]) {
                *to += f32::from(*m) * much * (1.0 - *to);
            }
        });
    }
    soften(&mut sum, small, s.soft / k);
    let wide = sheet.size[0] as usize;
    // Between four of the small ones.
    let near = |i: usize, n: usize| {
        let v = ((i as f32 + 0.5) / k - 0.5).max(0.0);
        let a = (v as usize).min(n - 1);
        (a, (a + 1).min(n - 1), v - a as f32)
    };
    let xs: Vec<_> = (0..wide).map(|x| near(x, small[0])).collect();
    for (y, row) in sheet.bgra.chunks_exact_mut(wide * 4).enumerate() {
        let (a, b, f) = near(y, small[1]);
        let (a, b) = (&sum[a * small[0]..][..small[0]], &sum[b * small[0]..][..small[0]]);
        for (p, (l, r, g)) in row.as_chunks_mut::<4>().0.iter_mut().zip(&xs) {
            let (up, down) = (a[*l] + (a[*r] - a[*l]) * g, b[*l] + (b[*r] - b[*l]) * g);
            p[3] = ((up + (down - up) * f) * s.much * 255.0 + 0.5) as u8;
        }
    }
}

/// Three times the mean of the neighbours is as good as a soft lens.
fn soften(v: &mut [f32], [w, h]: [usize; 2], by: f32) {
    // How far each of them reaches, so that all three are as soft as this:
    // so many whole neighbours, and a part of the next one.
    let third = by * by / 3.0;
    let whole = ((third * 12.0 + 1.0).sqrt() / 2.0 - 0.5).max(0.0) as usize;
    let r = whole as f32;
    let have = r * (r + 1.0) * (2.0 * r + 1.0) / 3.0;
    let rest = (third * (2.0 * r + 1.0) - have) / (2.0 * ((r + 1.0).powi(2) - third));
    let rest = rest.clamp(0.0, 1.0);
    let all = 1.0 / (2.0 * (r + rest) + 1.0);
    let mut old = vec![0f32; w.max(h)];
    let mut line = |v: &mut [f32], from: usize, step: usize, n: usize| {
        for (i, o) in old[..n].iter_mut().enumerate() {
            *o = v[from + i * step];
        }
        let at = |i: isize| if i < 0 || i >= n as isize { 0.0 } else { old[i as usize] };
        let r = whole as isize;
        let mut sum: f32 = (-r..=r).map(&at).sum();
        for i in 0..n {
            let c = i as isize;
            v[from + i * step] = (sum + rest * (at(c - r - 1) + at(c + r + 1))) * all;
            sum += at(c + r + 1) - at(c - r);
        }
    };
    for _ in 0..3 {
        (0..h).for_each(|y| line(v, y * w, 1, w));
        (0..w).for_each(|x| line(v, x, w, h));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn softly_and_nothing_is_lost() {
        let mut v = vec![0f32; 41 * 41];
        v[20 * 41 + 20] = 1.0;
        soften(&mut v, [41, 41], 3.0);
        let sum: f32 = v.iter().sum();
        assert!((sum - 1.0).abs() < 1e-3, "{sum}");
        // As wide as it should be.
        let far = |i: usize| ((i % 41) as f32 - 20.0).powi(2);
        let wide = v.iter().enumerate().map(|(i, v)| v * far(i)).sum::<f32>().sqrt();
        assert!((wide - 3.0).abs() < 0.02, "{wide}");
        // The same to all sides.
        assert!((v[20 * 41 + 15] - v[15 * 41 + 20]).abs() < 1e-6);
    }
}
