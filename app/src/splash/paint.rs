//! Shapes for the splash, drawn on the CPU into premultiplied BGRA: soft
//! edged boxes, discs and rings, and lights (dots, streaks and edges) that
//! add up where they lie on each other.

use super::team;
use super::text::Canvas;
use super::timeline::clamp01;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// A small square round `from`.
    Dot,
    /// A line with round ends.
    Streak,
    /// A piece of a longer line: its ends are cut, so pieces do not add up
    /// where they meet.
    Edge,
    /// The same, fading out to its sides.
    Glow,
}

/// White light on the picture, in its pixels.
#[derive(Debug, Clone, Copy)]
pub struct Light {
    pub from: (f32, f32),
    pub to: (f32, f32),
    /// Half as wide as it is.
    pub half: f32,
    pub strength: f32,
    pub kind: Kind,
}

/// A part of the picture: left, top, right, foot.
pub type Clip = (f32, f32, f32, f32);

fn add(px: &mut [u8; 4], v: f32) {
    let v = (clamp01(v) * 255.) as u8;
    *px = px.map(|c| c.saturating_add(v));
}

/// Lays `rgb` at `a` over a pixel, its transparency included.
pub fn over(px: &mut [u8; 4], rgb: [u8; 3], a: f32) {
    let a = clamp01(a);
    for (c, v) in [rgb[2], rgb[1], rgb[0], 255].into_iter().enumerate() {
        px[c] = (px[c] as f32 * (1. - a) + v as f32 * a).round() as u8;
    }
}

/// How much of pixel `at` lies between `from` and `to`.
fn cover(at: usize, from: f32, to: f32) -> f32 {
    ((at as f32 + 1.).min(to) - (at as f32).max(from)).clamp(0., 1.)
}

impl Light {
    /// Its share of the lines from `first` on in `band`.
    fn draw(&self, band: &mut [u8], w: usize, first: usize, clip: Clip) {
        let rows = band.len() / (w * 4);
        let reach = self.half + 0.5;
        let ((x0, y0), (x1, y1)) = (self.from, self.to);
        let left = (x0.min(x1) - reach).max(clip.0);
        let right = (x0.max(x1) + reach).min(clip.2).min(w as f32);
        let top = (y0.min(y1) - reach).max(clip.1).max(first as f32);
        let foot = (y0.max(y1) + reach).min(clip.3).min((first + rows) as f32);
        if left >= right || top >= foot || left < 0. {
            return;
        }
        let (dx, dy) = (x1 - x0, y1 - y0);
        let long = dx.hypot(dy);
        let dot = self.kind == Kind::Dot || long < 0.05;
        let (ux, uy) = if dot { (1., 0.) } else { (dx / long, dy / long) };
        // A line thinner than a pixel is fainter, not thinner.
        let strength = self.strength * if dot { 1. } else { (2. * self.half).min(1.) };
        for y in top as usize..(foot.ceil() as usize).min(first + rows) {
            let line = &mut band[(y - first) * w * 4..(y - first + 1) * w * 4];
            let line = line.as_chunks_mut::<4>().0;
            let ry = y as f32 + 0.5 - y0;
            let (mut a, mut b) = (left, right);
            if !dot && uy.abs() > 0.05 {
                let (middle, wide) = (x0 + ry * ux / uy, (reach + 0.5) / uy.abs());
                (a, b) = (a.max(middle - wide), b.min(middle + wide));
            }
            if a >= b {
                continue;
            }
            let end = (b.ceil() as usize).min(w);
            for (x, px) in line[..end].iter_mut().enumerate().skip(a as usize) {
                if dot {
                    let much = cover(x, x0 - self.half, x0 + self.half)
                        * cover(y, y0 - self.half, y0 + self.half);
                    add(px, much * strength);
                    continue;
                }
                let rx = x as f32 + 0.5 - x0;
                let along = rx * ux + ry * uy;
                let aside = (rx * uy - ry * ux).abs();
                let inside = (0. ..long).contains(&along);
                let much = match self.kind {
                    Kind::Edge if inside => clamp01(self.half + 0.5 - aside),
                    Kind::Glow if inside => clamp01(1. - aside / self.half).powi(2),
                    Kind::Edge | Kind::Glow => 0.,
                    _ => {
                        let past = along - along.clamp(0., long);
                        clamp01(self.half + 0.5 - aside.hypot(past))
                    }
                };
                add(px, much * strength);
            }
        }
    }
}

/// Adds the lights to the picture inside `clip`, side by side.
pub fn lights(canvas: &mut Canvas, lights: &[Light], clip: Clip) {
    let w = canvas.w;
    team::bands(canvas.buf, w * 4, 24, |first, band| {
        for light in lights {
            light.draw(band, w, first, clip);
        }
    });
}

fn part(canvas: &mut Canvas, clip: Clip, much: impl Fn(f32, f32) -> f32, rgb: [u8; 3]) {
    let (w, h) = (canvas.w, canvas.h);
    let (left, top) = (clip.0.max(0.) as usize, clip.1.max(0.) as usize);
    let right = (clip.2.max(0.).ceil() as usize).min(w);
    let foot = (clip.3.max(0.).ceil() as usize).min(h);
    for y in top..foot {
        for x in left..right {
            let a = much(x as f32 + 0.5, y as f32 + 0.5);
            if a > 0. {
                let at = (y * w + x) * 4;
                if let Some(px) = canvas.buf[at..].first_chunk_mut::<4>() {
                    over(px, rgb, a);
                }
            }
        }
    }
}

/// A box with round corners.
pub fn slab(canvas: &mut Canvas, (x, y, w, h): Clip, radius: f32, rgb: [u8; 3], a: f32) {
    let (cx, cy) = (x + w / 2., y + h / 2.);
    let much = |px: f32, py: f32| {
        let (dx, dy) = ((px - cx).abs() - w / 2. + radius, (py - cy).abs() - h / 2. + radius);
        let away = dx.max(0.).hypot(dy.max(0.)) + dx.max(dy).min(0.) - radius;
        clamp01(0.5 - away) * a
    };
    part(canvas, (x - 1., y - 1., x + w + 1., y + h + 1.), much, rgb);
}

/// A full circle.
pub fn disc(canvas: &mut Canvas, (x, y): (f32, f32), r: f32, rgb: [u8; 3], a: f32) {
    let much = |px: f32, py: f32| clamp01(r + 0.5 - (px - x).hypot(py - y)) * a;
    let reach = r + 1.;
    part(canvas, (x - reach, y - reach, x + reach, y + reach), much, rgb);
}

/// A circle's line, `wide` wide.
pub fn ring(canvas: &mut Canvas, (x, y): (f32, f32), r: f32, wide: f32, rgb: [u8; 3], a: f32) {
    let much = |px: f32, py: f32| {
        let away = ((px - x).hypot(py - y) - r).abs();
        clamp01(wide / 2. + 0.5 - away) * wide.min(1.) * a
    };
    let reach = r + wide + 1.;
    part(canvas, (x - reach, y - reach, x + reach, y + reach), much, rgb);
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Clip = (0., 0., 60., 50.);

    fn lit(light: Light) -> Vec<u8> {
        let mut buf = vec![0u8; 60 * 50 * 4];
        lights(&mut Canvas { buf: &mut buf, w: 60, h: 50 }, &[light], ALL);
        buf
    }

    fn light(from: (f32, f32), to: (f32, f32), kind: Kind) -> Light {
        Light { from, to, half: 1., strength: 1., kind }
    }

    #[test]
    fn a_streak_has_its_length_whichever_way_it_goes() {
        let ways = [(30., 0.), (0., 30.), (21.2, 21.2), (-21.2, 21.2), (29.9, 1.5)];
        for (dx, dy) in ways {
            let from = (if dx < 0. { 40. } else { 10.3 }, 10.4);
            let buf = lit(light(from, (from.0 + dx, from.1 + dy), Kind::Streak));
            let sum: f32 = buf.iter().step_by(4).map(|&v| v as f32 / 255.).sum();
            assert!((sum - 63.).abs() < 5., "{dx} {dy}: {sum}");
        }
    }

    #[test]
    fn pieces_of_an_edge_do_not_add_up_where_they_meet() {
        let mut buf = vec![0u8; 60 * 50 * 4];
        let mut half = light((5., 20.5), (30., 20.5), Kind::Edge);
        half.strength = 0.5;
        let next = Light { from: (30., 20.5), to: (55., 20.5), ..half };
        lights(&mut Canvas { buf: &mut buf, w: 60, h: 50 }, &[half, next], ALL);
        assert!(buf.iter().all(|&v| v <= 128));
        assert!(buf[(20 * 60 + 30) * 4] > 120);
    }

    #[test]
    fn nothing_is_drawn_outside_the_clip_or_the_picture() {
        let mut buf = vec![0u8; 60 * 50 * 4];
        let mut canvas = Canvas { buf: &mut buf, w: 60, h: 50 };
        let far = [
            light((-50., -50.), (200., 170.), Kind::Streak),
            light((59.8, 49.8), (59.8, 49.8), Kind::Dot),
        ];
        lights(&mut canvas, &far, (10., 10., 50., 40.));
        disc(&mut canvas, (-3., 60.), 8., [255; 3], 0.);
        ring(&mut canvas, (0., 0.), 5., 1., [255; 3], 0.);
        for (i, px) in buf.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i % 60, i / 60);
            if !(10..50).contains(&x) || !(10..40).contains(&y) {
                assert_eq!(*px, [0; 4], "{x} {y}");
            }
        }
    }
}
