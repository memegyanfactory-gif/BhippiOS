//! Drawing answers: a picture, or a part of it, at a size every model reads
//! without shrinking it; rulers in its own pixels; marks, labels and sheets.

use bhippi_draw::Pic;
use bhippi_draw::pic::{Blend, Colour};
use bhippi_draw::shape::{self, Fill, Shape};

pub const GROUND: Colour = [23, 24, 28, 255];
pub const RAISED: Colour = [38, 40, 47, 255];
pub const LINE: Colour = [70, 74, 86, 255];
pub const TEXT: Colour = [226, 229, 236, 255];
pub const MUTED: Colour = [150, 156, 170, 255];
pub const YELLOW: Colour = [255, 212, 0, 255];
pub const CYAN: Colour = [0, 205, 255, 255];
pub const RED: Colour = [255, 74, 74, 255];
pub const GREEN: Colour = [72, 220, 120, 255];
pub const VIOLET: Colour = [190, 130, 255, 255];

/// The longest side of a shown picture, when nothing else is asked. Models
/// take pictures of about a million pixels as they are; larger ones are
/// shrunk before the model sees them, and then no position is right.
pub const LONG: f64 = 1000.0;
/// The most anyone may ask for.
pub const LONGEST: f64 = 1568.0;
/// The size of ruler numbers and captions.
const SMALL: f32 = 12.5;
const CAPTION: f32 = 14.0;

pub fn blank(w: usize, h: usize, c: Colour) -> Pic {
    Pic { w, h, px: vec![c; w * h] }
}

/// A box of whole pixels, blended when it is see-through.
pub fn bar(p: &mut Pic, x: i32, y: i32, w: i32, h: i32, c: Colour) {
    for py in y.max(0)..(y + h).min(p.h as i32) {
        for px in x.max(0)..(x + w).min(p.w as i32) {
            let i = py as usize * p.w + px as usize;
            p.px[i] = bhippi_draw::pic::over(p.px[i], c, 1.0, Blend::Normal);
        }
    }
}

pub fn line(p: &mut Pic, points: &[[f32; 2]], closed: bool, width: f32, c: Colour) {
    if let Some(path) = shape::polygon(points, closed) {
        shape::brush(p, &Shape { path, fill: None, stroke: Some((c, width)) });
    }
}

pub fn fill(p: &mut Pic, points: &[[f32; 2]], c: Colour) {
    if let Some(path) = shape::polygon(points, true) {
        shape::brush(p, &Shape { path, fill: Some(Fill::plain(c)), stroke: None });
    }
}

pub fn dot(p: &mut Pic, at: [f32; 2], r: f32, c: Colour) {
    if let Some(path) = shape::ellipse(at, [r; 2]) {
        shape::brush(p, &Shape { path, fill: Some(Fill::plain(c)), stroke: None });
    }
}

pub fn ring(p: &mut Pic, at: [f32; 2], r: f32, width: f32, c: Colour) {
    if let Some(path) = shape::ellipse(at, [r; 2]) {
        shape::brush(p, &Shape { path, fill: None, stroke: Some((c, width)) });
    }
}

/// Text whose letters stand on `at`.
pub fn text(p: &mut Pic, at: [f32; 2], size: f32, words: &str, c: Colour) {
    if let Some(path) = shape::text(at, words, size) {
        shape::brush(p, &Shape { path, fill: Some(Fill::plain(c)), stroke: None });
    }
}

/// A box with round corners and a thin border.
pub fn plate(
    p: &mut Pic,
    at: [f32; 2],
    size: [f32; 2],
    round: f32,
    fill: Colour,
    border: Colour,
    width: f32,
) {
    if let Some(path) = shape::rounded_box(at, size, round) {
        shape::brush(
            p,
            &Shape { path, fill: Some(Fill::plain(fill)), stroke: Some((border, width)) },
        );
    }
}

/// Text on a dark plate, which reads on any picture. `at` is its left middle;
/// it is moved to stay on the picture.
pub fn label(p: &mut Pic, at: [f32; 2], words: &str, c: Colour) {
    let (w, h) = (shape::text_width(words, SMALL) + 10.0, 19.0);
    let x = at[0].min(p.w as f32 - w - 1.0).max(1.0).round();
    let y = (at[1] - h / 2.0).min(p.h as f32 - h - 1.0).max(1.0).round();
    if let Some(path) = shape::rounded_box([x, y], [w, h], 4.0) {
        shape::brush(p, &Shape { path, fill: Some(Fill::plain([16, 17, 20, 225])), stroke: None });
    }
    text(p, [x + 5.0, y + 14.0], SMALL, words, c);
}

/// How each new pixel is made of old ones: the first, and what each weighs.
fn weights(from: f64, long: f64, n: usize, have: usize) -> Vec<(usize, Vec<f32>)> {
    let scale = n as f64 / long;
    let last = have.saturating_sub(1) as f64;
    (0..n)
        .map(|i| {
            let middle = from + (i as f64 + 0.5) / scale;
            if scale >= 3.0 {
                // Large enough to see single pixels: keep them sharp.
                return (middle.floor().clamp(0.0, last) as usize, vec![1.0]);
            }
            let (a, b, share): (f64, f64, Box<dyn Fn(f64) -> f64>) = if scale > 1.0 {
                // Smooth between pixels (Catmull and Rom's cubic).
                let c = middle - 0.5;
                let cubic = move |k: f64| {
                    let d = (k - c).abs();
                    if d < 1.0 {
                        1.5 * d * d * d - 2.5 * d * d + 1.0
                    } else if d < 2.0 {
                        -0.5 * d * d * d + 2.5 * d * d - 4.0 * d + 2.0
                    } else {
                        0.0
                    }
                };
                (c.floor() - 1.0, c.floor() + 2.0, Box::new(cubic))
            } else {
                // The mean of what a new pixel covers.
                let (lo, hi) = (from + i as f64 / scale, from + (i as f64 + 1.0) / scale);
                let part = move |k: f64| ((k + 1.0).min(hi) - k.max(lo)).max(0.0);
                (lo.floor(), (hi - 1e-9).floor(), Box::new(part))
            };
            let first = a.clamp(0.0, last) as usize;
            let mut w = vec![0f32; (b.clamp(0.0, last) as usize) - first + 1];
            let mut k = a;
            while k <= b {
                w[k.clamp(0.0, last) as usize - first] += share(k) as f32;
                k += 1.0;
            }
            let sum: f32 = w.iter().sum();
            w.iter_mut().for_each(|v| *v /= sum);
            (first, w)
        })
        .collect()
}

/// A part of a picture (left, top, width, height) at another size: averaged
/// when smaller, smooth when a little larger, its pixels kept when three
/// times as large or more.
pub fn resized(p: &Pic, [x, y, aw, ah]: [f64; 4], w: usize, h: usize) -> Pic {
    let (across, down) = (weights(x, aw, w, p.w), weights(y, ah, h, p.h));
    let top = down.iter().map(|d| d.0).min().unwrap_or(0);
    let end = down.iter().map(|d| d.0 + d.1.len()).max().unwrap_or(0);
    // Colours count by how solid they are, or empty pixels darken the edges.
    let mut rows = vec![[0f32; 4]; w * (end - top)];
    for (r, row) in rows.chunks_mut(w.max(1)).enumerate() {
        let from = &p.px[(r + top) * p.w..(r + top + 1) * p.w];
        for ((first, ws), out) in across.iter().zip(row) {
            for (k, c) in ws.iter().zip(&from[*first..]) {
                let a = f32::from(c[3]) * k;
                (0..3).for_each(|i| out[i] += f32::from(c[i]) * a);
                out[3] += a;
            }
        }
    }
    let mut out = Pic::new(w, h);
    for (oy, (first, ws)) in down.iter().enumerate() {
        for ox in 0..w {
            let mut sum = [0f32; 4];
            for (i, k) in ws.iter().enumerate() {
                let c = rows[(first - top + i) * w + ox];
                (0..4).for_each(|i| sum[i] += c[i] * k);
            }
            if sum[3] > 0.5 {
                let part = |v: f32| (v / sum[3]).round().clamp(0.0, 255.0) as u8;
                let solid = sum[3].round().clamp(0.0, 255.0) as u8;
                out.px[oy * w + ox] = [part(sum[0]), part(sum[1]), part(sum[2]), solid];
            }
        }
    }
    out
}

/// A place of a picture enlarged: `wide` of its own pixels round its middle.
pub fn closer(p: &Pic, mid: [f64; 2], wide: f64, [w, h]: [usize; 2]) -> Pic {
    let tall = wide * h as f64 / w as f64;
    let from = [mid[0] - wide / 2.0, mid[1] - tall / 2.0];
    let mut out = resized(p, [from[0], from[1], wide, tall], w, h);
    on_checks(&mut out);
    // Beyond its rim there is nothing.
    let k = w as f64 / wide;
    let ends = [0, 1].map(|i| {
        let size = [p.w, p.h][i] as f64;
        [-from[i] * k, (size - from[i]) * k].map(|v| v.round())
    });
    for (i, c) in out.px.iter_mut().enumerate() {
        let at = [(i % w) as f64, (i / w) as f64];
        if (0..2).any(|k| at[k] < ends[k][0] || at[k] >= ends[k][1]) {
            *c = RAISED;
        }
    }
    out
}

/// Pictures one above the other.
pub fn stacked(all: &[&Pic]) -> Pic {
    let wide = all.iter().map(|p| p.w).max().unwrap_or(1);
    let mut out = blank(wide, all.iter().map(|p| p.h).sum(), GROUND);
    let mut y = 0;
    for p in all {
        out.lay(p, [0, y], 1.0, Blend::Normal);
        y += p.h as i32;
    }
    out
}

/// See-through parts on a checkerboard, so they show as empty.
pub fn on_checks(p: &mut Pic) {
    let w = p.w;
    for (i, c) in p.px.iter_mut().enumerate().filter(|(_, c)| c[3] < 255) {
        let v = if ((i % w) / 8 + (i / w) / 8).is_multiple_of(2) { 116 } else { 140 };
        *c = bhippi_draw::pic::over([v, v, v, 255], *c, 1.0, Blend::Normal);
    }
}

/// A part of a picture as it is shown.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// Left, top, width, height in the picture's own pixels.
    pub area: [f64; 4],
    /// Shown pixels for each of its own.
    pub scale: f64,
}

impl View {
    /// As large as `long` allows; without it, as large as is worth looking at.
    pub fn new(size: [usize; 2], area: Option<[f64; 4]>, long: Option<f64>) -> Self {
        let area = area.unwrap_or([0.0, 0.0, size[0] as f64, size[1] as f64]);
        let side = area[2].max(area[3]).max(1.0);
        let mut scale = long.unwrap_or(LONG) / side;
        if long.is_none() {
            scale = scale.min((640.0 / side).max(8.0));
        }
        if scale > 1.5 {
            // Whole steps, so that every pixel is shown equally large.
            scale = scale.floor().max(1.5);
        }
        Self { area, scale }
    }

    pub fn size(&self) -> [usize; 2] {
        [self.area[2], self.area[3]].map(|v| ((v * self.scale).round() as usize).max(1))
    }

    /// Where a point of the picture is shown.
    pub fn put(&self, p: [f64; 2]) -> [f32; 2] {
        [0, 1].map(|k| ((p[k] - self.area[k]) * self.scale) as f32)
    }

    pub fn of(&self, p: &Pic) -> Pic {
        let [w, h] = self.size();
        let mut out = resized(p, self.area, w, h);
        on_checks(&mut out);
        out
    }

    /// In words: which part, and how large.
    pub fn said(&self, whole: [usize; 2]) -> String {
        let [x, y, w, h] = self.area;
        let times = if self.scale >= 1.0 {
            format!("{} times as large", (self.scale * 100.0).round() / 100.0)
        } else {
            format!("at {:.0} % of its size", self.scale * 100.0)
        };
        if [w, h] == whole.map(|v| v as f64) {
            return format!("all {} × {} pixels, {times}", whole[0], whole[1]);
        }
        format!("x {x} to {}, y {y} to {} of {} × {}, {times}", x + w, y + h, whole[0], whole[1])
    }
}

/// The next step that reads well: 1, 2, 5, 10, 20, 25, 50, 100, 200, 250…
pub fn even_step(least: f64) -> f64 {
    let ten = 10f64.powf(least.max(1e-9).log10().floor());
    let good = [1.0, 2.0, 2.5, 5.0].into_iter().filter(|k| *k != 2.5 || ten >= 10.0);
    good.map(|k| k * ten).find(|v| *v >= least - 1e-9).unwrap_or(10.0 * ten)
}

/// Space beside a picture with rulers.
pub const LEFT: usize = 48;
pub const TOP: usize = 26;
const REST: usize = 10;

/// Rulers along the top and the left of a shown picture, in its own pixels,
/// and lines every `grid` of them.
pub fn with_rulers(shown: &Pic, view: &View, grid: Option<f64>) -> Pic {
    let mut pic = shown.clone();
    if let Some(step) = grid.filter(|g| *g * view.scale >= 3.0) {
        for (k, long) in [pic.w, pic.h].into_iter().enumerate() {
            let mut at = (view.area[k] / step).ceil() * step;
            loop {
                let x = ((at - view.area[k]) * view.scale).round();
                if x >= long as f64 {
                    break;
                }
                // Dark beside light, so it shows on any picture.
                for (d, c) in [(0, [255, 255, 255, 120]), (1, [0, 0, 0, 120])] {
                    let (x, w, h) = (x as i32 + d, pic.w as i32, pic.h as i32);
                    if k == 0 { bar(&mut pic, x, 0, 1, h, c) } else { bar(&mut pic, 0, x, w, 1, c) }
                }
                at += step;
            }
        }
    }
    let mut out = blank(pic.w + LEFT + REST, pic.h + TOP + REST, GROUND);
    out.lay(&pic, [LEFT as i32, TOP as i32], 1.0, Blend::Normal);
    let step = even_step((62.0 / view.scale).max(1.0)).round().max(1.0);
    let small = [10.0, 5.0, 2.0].map(|k| step / k);
    let small = small.into_iter().find(|s| s.fract() == 0.0 && s * view.scale >= 5.0);
    for (k, long) in [pic.w, pic.h].into_iter().enumerate() {
        let tick = |out: &mut Pic, x: i32, tall: i32, c: Colour| {
            if k == 0 {
                bar(out, LEFT as i32 + x, TOP as i32 - tall, 1, tall, c);
            } else {
                bar(out, LEFT as i32 - tall, TOP as i32 + x, tall, 1, c);
            }
        };
        let places = |step: f64| {
            let first = (view.area[k] / step).ceil() as i64;
            let last = ((view.area[k] + view.area[k + 2]) / step).floor() as i64;
            (first..=last).map(move |i| i as f64 * step)
        };
        let shown =
            |v: f64| (((v - view.area[k]) * view.scale).round() as i32).min(long as i32 - 1);
        for v in small.into_iter().flat_map(places) {
            tick(&mut out, shown(v), 3, LINE);
        }
        for v in places(step) {
            let (x, words) = (shown(v), format!("{v}"));
            tick(&mut out, x, 6, MUTED);
            let wide = shape::text_width(&words, SMALL);
            let at = if k == 0 {
                let x = (LEFT as f32 + x as f32 - wide / 2.0).min(out.w as f32 - wide - 2.0);
                [x.max(2.0), TOP as f32 - 9.0]
            } else {
                [LEFT as f32 - 9.0 - wide, (TOP as f32 + x as f32 + 4.5).max(TOP as f32 + 9.0)]
            };
            text(&mut out, at, SMALL, &words, TEXT);
        }
    }
    out
}

/// What a row of pictures [`beside`] each other takes in addition.
pub const BESIDE_WIDE: usize = LEFT + REST + 2 * GAP;
pub const BESIDE_TALL: usize = TOP + REST;
const GAP: usize = 8;

/// The same part of a picture shown in several ways, side by side: a ruler
/// above each and one on the left for all.
pub fn beside(shown: &[Pic], view: &View, grid: Option<f64>) -> Pic {
    let tall = shown.iter().map(|p| p.h).max().unwrap_or(0) + BESIDE_TALL;
    let wide: usize = shown.iter().map(|p| p.w + GAP).sum::<usize>() - GAP;
    let mut out = blank(wide + LEFT + REST, tall, GROUND);
    let mut x = 0;
    for (n, p) in shown.iter().enumerate() {
        let one = with_rulers(p, view, grid);
        // Only the first keeps what stands on its left.
        let off = if n == 0 { 0 } else { LEFT };
        let part = one.cut(off as i32, 0, one.w - off, one.h);
        out.lay(&part, [(x + off) as i32, 0], 1.0, Blend::Normal);
        x += p.w + GAP;
    }
    out
}

/// Pictures in rows, each with its name above it.
pub fn sheet(tiles: &[(String, Pic)], columns: usize) -> Pic {
    let columns = columns.clamp(1, tiles.len().max(1));
    let (gap, head) = (12, 24);
    let cell_w = tiles.iter().map(|t| t.1.w).max().unwrap_or(1);
    let rows: Vec<usize> = tiles
        .chunks(columns)
        .map(|r| r.iter().map(|t| t.1.h).max().unwrap_or(1) + head + gap)
        .collect();
    let mut out = blank((cell_w + gap) * columns + gap, rows.iter().sum::<usize>() + gap, GROUND);
    let mut y = gap;
    for (r, row) in tiles.chunks(columns).enumerate() {
        for (c, (name, pic)) in row.iter().enumerate() {
            let x = gap + c * (cell_w + gap);
            let name = fitting(name, cell_w as f32, CAPTION);
            text(&mut out, [x as f32, y as f32 + 15.0], CAPTION, &name, TEXT);
            out.lay(pic, [x as i32, (y + head) as i32], 1.0, Blend::Normal);
        }
        y += rows[r];
    }
    out
}

/// Words cut to a width, with … at the end when something is missing.
pub fn fitting(words: &str, wide: f32, size: f32) -> String {
    if shape::text_width(words, size) <= wide {
        return words.into();
    }
    let mut out = String::new();
    for c in words.chars() {
        if shape::text_width(&out, size) + size > wide {
            break;
        }
        out.push(c);
    }
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_read_well() {
        let of = [0.9, 1.0, 1.3, 3.0, 7.0, 11.0, 23.0, 60.0, 260.0].map(even_step);
        assert_eq!(of, [1.0, 1.0, 2.0, 5.0, 10.0, 20.0, 25.0, 100.0, 500.0]);
    }

    /// A mark at a place of the picture is shown at that place of the rulers,
    /// at every size.
    #[test]
    fn what_is_shown_lies_where_the_rulers_say() {
        let mut p = blank(800, 600, [90, 90, 90, 255]);
        dot(&mut p, [500.0, 300.0], 12.0, [255, 0, 0, 255]);
        for (area, long) in [
            (None, None),
            (None, Some(300.0)),
            (Some([450.0, 250.0, 100.0, 100.0]), None),
            (Some([401.0, 203.0, 333.0, 250.0]), Some(777.0)),
        ] {
            let v = View::new([800, 600], area, long);
            let shown = v.of(&p);
            let (mut sum, mut at) = (0.0, [0.0; 2]);
            for (i, c) in shown.px.iter().enumerate() {
                let red = f64::from(c[0].saturating_sub(c[1]));
                sum += red;
                at[0] += red * ((i % shown.w) as f64 + 0.5);
                at[1] += red * ((i / shown.w) as f64 + 0.5);
            }
            let at = at.map(|a| a / sum);
            let want = v.put([500.0, 300.0]);
            let off = (at[0] - f64::from(want[0])).hypot(at[1] - f64::from(want[1]));
            assert!(off / v.scale < 0.1, "{area:?} {long:?}: {at:?} {want:?}");
            let ruled = with_rulers(&shown, &v, Some(50.0));
            assert_eq!((ruled.w, ruled.h), (shown.w + LEFT + REST, shown.h + TOP + REST));
        }
    }

    #[test]
    fn a_place_is_shown_closer_with_ground_beyond_the_rim() {
        let mut p = blank(40, 30, [10, 20, 30, 255]);
        p.px[5 * 40 + 2] = [250, 0, 0, 255];
        let near = closer(&p, [2.5, 5.5], 10.0, [100, 80]);
        assert_eq!([near.w, near.h], [100, 80]);
        assert!(near.px[40 * 100 + 50][0] > 200, "the place is in the middle");
        assert_eq!(near.px[40 * 100 + 4], RAISED, "left of the picture there is nothing");
        let both = stacked(&[&near, &p]);
        assert_eq!(both.w, 100);
        assert!(both.h >= 110);
    }

    #[test]
    fn small_pictures_grow_in_whole_steps() {
        assert_eq!(View::new([32, 32], None, None).scale, 20.0);
        assert_eq!(View::new([1664, 928], None, None).size(), [1000, 558]);
        assert_eq!(View::new([400, 100], None, None).scale, 2.0);
        let one = blank(4, 4, [255, 0, 0, 255]);
        assert_eq!(resized(&one, [0.0, 0.0, 4.0, 4.0], 2, 2).px, [[255, 0, 0, 255]; 4]);
    }

    /// Empty pixels do not darken what lies beside them.
    #[test]
    fn edges_keep_their_colour() {
        let mut p = Pic::new(8, 8);
        (0..32).for_each(|i| p.px[i] = [250, 200, 40, 255]);
        for size in [3, 5, 13] {
            let r = resized(&p, [0.0, 0.0, 8.0, 8.0], size, size);
            for c in r.px.iter().filter(|c| c[3] > 0) {
                assert!(c[0] > 245 && c[1].abs_diff(200) < 6 && c[2].abs_diff(40) < 6, "{c:?}");
            }
        }
    }
}
