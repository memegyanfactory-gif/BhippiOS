//! A tiny CPU blitter: premultiplied pixels, nearest-neighbour scaling,
//! mirroring and pixel lines, plus the engine's own little glyphs (Zz,
//! heart, !, sweat drop, dust) shared by every pet.

use crate::sprite::Image;

/// A premultiplied ARGB canvas placed at (`x`, `y`) on screen.
#[derive(Debug, Clone)]
pub struct Canvas {
    pub x: i32,
    pub y: i32,
    pub img: Image,
}

impl Canvas {
    pub fn new(x: i32, y: i32, w: u32, h: u32) -> Self {
        Self { x, y, img: Image::new(w.max(1), h.max(1)) }
    }

    pub fn clear(&mut self) {
        self.img.px.fill(0);
    }

    #[inline]
    fn over(&mut self, x: i32, y: i32, src: u32) {
        if x < 0 || y < 0 || x >= self.img.w as i32 || y >= self.img.h as i32 {
            return;
        }
        let a = src >> 24;
        if a == 0 {
            return;
        }
        let i = (y as u32 * self.img.w + x as u32) as usize;
        if a == 255 {
            self.img.px[i] = src;
            return;
        }
        let dst = self.img.px[i];
        let inv = 255 - a;
        let ch = |shift: u32| {
            let s = (src >> shift) & 255;
            let d = (dst >> shift) & 255;
            (s + (d * inv + 127) / 255).min(255) << shift
        };
        self.img.px[i] = ch(24) | ch(16) | ch(8) | ch(0);
    }

    /// Draws `img` with its top-left at screen (`sx`, `sy`), each pixel
    /// `scale` screen pixels, mirrored when `flip`, at `alpha` (0..1).
    pub fn blit(&mut self, img: &Image, sx: f32, sy: f32, scale: f32, flip: bool, alpha: f32) {
        let scale = scale.max(0.01);
        let (ox, oy) = (sx.round() as i32 - self.x, sy.round() as i32 - self.y);
        let dw = (img.w as f32 * scale).round() as i32;
        let dh = (img.h as f32 * scale).round() as i32;
        let x_from = 0.max(-ox);
        let x_to = dw.min(self.img.w as i32 - ox);
        let y_from = 0.max(-oy);
        let y_to = dh.min(self.img.h as i32 - oy);
        let fade = (alpha.clamp(0., 1.) * 255.).round() as u32;
        for dy in y_from..y_to {
            let iy = ((dy as f32 + 0.5) / scale) as i32;
            for dx in x_from..x_to {
                let mut ix = ((dx as f32 + 0.5) / scale) as i32;
                if flip {
                    ix = img.w as i32 - 1 - ix;
                }
                let mut p = img.get(ix, iy);
                if p >> 24 == 0 {
                    continue;
                }
                if fade < 255 {
                    p = scale_px(p, fade);
                }
                self.over(ox + dx, oy + dy, p);
            }
        }
    }

    /// Draws `img` turned, squashed and scaled about a pivot (nearest
    /// neighbour, so the pixel art stays crisp).
    pub fn blit_xform(&mut self, img: &Image, x: &Xform, alpha: f32) {
        if x.is_plain() {
            let left = x.pivot.0 - x.local.0 * x.scale;
            let top = x.pivot.1 - x.local.1 * x.scale;
            return self.blit(img, left, top, x.scale, x.flip, alpha);
        }
        let (x0, y0, x1, y1) = x.bounds(img.w, img.h);
        let fade = (alpha.clamp(0., 1.) * 255.).round() as u32;
        let (sin, cos) = (-x.angle).sin_cos();
        let (kx, ky) = (1. / (x.scale * x.sx.max(0.05)), 1. / (x.scale * x.sy.max(0.05)));
        let from_x = (x0.floor() as i32).max(self.x);
        let to_x = (x1.ceil() as i32).min(self.x + self.img.w as i32);
        let from_y = (y0.floor() as i32).max(self.y);
        let to_y = (y1.ceil() as i32).min(self.y + self.img.h as i32);
        for sy in from_y..to_y {
            let dy = sy as f32 + 0.5 - x.pivot.1;
            for sx in from_x..to_x {
                let dx = sx as f32 + 0.5 - x.pivot.0;
                let u = (dx * cos - dy * sin) * kx + x.local.0;
                let v = (dx * sin + dy * cos) * ky + x.local.1;
                if u < 0. || v < 0. {
                    continue;
                }
                let (mut ix, iy) = (u as i32, v as i32);
                if ix >= img.w as i32 || iy >= img.h as i32 {
                    continue;
                }
                if x.flip {
                    ix = img.w as i32 - 1 - ix;
                }
                let mut p = img.get(ix, iy);
                if p >> 24 == 0 {
                    continue;
                }
                if fade < 255 {
                    p = scale_px(p, fade);
                }
                self.over(sx - self.x, sy - self.y, p);
            }
        }
    }

    /// A thin anti-aliasing-free line one screen pixel wide, `color`
    /// (premultiplied) at `alpha`.
    pub fn thin_line(&mut self, a: (f32, f32), b: (f32, f32), color: u32, alpha: f32) {
        let fade = (alpha.clamp(0., 1.) * 255.).round() as u32;
        if fade == 0 {
            return;
        }
        let c = if fade < 255 { scale_px(color, fade) } else { color };
        let steps = (b.0 - a.0).abs().max((b.1 - a.1).abs()).ceil().max(1.) as i32;
        let mut last = (i32::MIN, i32::MIN);
        for i in 0..=steps {
            let f = i as f32 / steps as f32;
            let p =
                ((a.0 + (b.0 - a.0) * f).floor() as i32, (a.1 + (b.1 - a.1) * f).floor() as i32);
            if p != last {
                self.over(p.0 - self.x, p.1 - self.y, c);
                last = p;
            }
        }
    }

    /// A square-dotted line of `thick`-sized pixels from `a` to `b` (screen).
    pub fn line(&mut self, a: (f32, f32), b: (f32, f32), color: u32, thick: f32) {
        let t = thick.max(1.).round() as i32;
        let steps = ((b.0 - a.0).abs().max((b.1 - a.1).abs()) / t as f32).ceil().max(1.) as i32;
        for i in 0..=steps {
            let f = i as f32 / steps as f32;
            // Snap to the pet's pixel grid so the line stays chunky.
            let x = ((a.0 + (b.0 - a.0) * f) / t as f32).floor() as i32 * t;
            let y = ((a.1 + (b.1 - a.1) * f) / t as f32).floor() as i32 * t;
            for dy in 0..t {
                for dx in 0..t {
                    self.over(x + dx - self.x, y + dy - self.y, color);
                }
            }
        }
    }

    /// Whether the pixel at screen (`x`, `y`) is drawn.
    pub fn opaque_at(&self, x: i32, y: i32) -> bool {
        self.img.get(x - self.x, y - self.y) >> 24 != 0
    }
}

/// How a sprite is placed: its point `local` (image pixels, as drawn, i.e.
/// after mirroring) goes to screen point `pivot`, and it is scaled by
/// `scale` × (`sx`, `sy`) and turned by `angle` (radians, clockwise) round it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Xform {
    pub pivot: (f32, f32),
    pub local: (f32, f32),
    pub scale: f32,
    pub sx: f32,
    pub sy: f32,
    pub angle: f32,
    pub flip: bool,
}

impl Xform {
    /// No turn and no squash: a plain blit.
    pub fn is_plain(&self) -> bool {
        self.angle.abs() < 1e-3 && (self.sx - 1.).abs() < 1e-3 && (self.sy - 1.).abs() < 1e-3
    }

    /// Image point (`u`, `v`) on screen.
    pub fn apply(&self, u: f32, v: f32) -> (f32, f32) {
        let dx = (u - self.local.0) * self.scale * self.sx;
        let dy = (v - self.local.1) * self.scale * self.sy;
        let (s, c) = self.angle.sin_cos();
        (self.pivot.0 + dx * c - dy * s, self.pivot.1 + dx * s + dy * c)
    }

    /// Screen point (`x`, `y`) in image pixels.
    pub fn invert(&self, x: f32, y: f32) -> (f32, f32) {
        let (dx, dy) = (x - self.pivot.0, y - self.pivot.1);
        let (s, c) = (-self.angle).sin_cos();
        let u = (dx * c - dy * s) / (self.scale * self.sx.max(0.05)) + self.local.0;
        let v = (dx * s + dy * c) / (self.scale * self.sy.max(0.05)) + self.local.1;
        (u, v)
    }

    /// The screen box a `w`×`h` image covers: left, top, right, bottom.
    pub fn bounds(&self, w: u32, h: u32) -> (f32, f32, f32, f32) {
        let mut b = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for (u, v) in [(0., 0.), (w as f32, 0.), (0., h as f32), (w as f32, h as f32)] {
            let (x, y) = self.apply(u, v);
            b = (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y));
        }
        b
    }
}

fn scale_px(p: u32, f: u32) -> u32 {
    let ch = |shift: u32| (((p >> shift) & 255) * f / 255) << shift;
    ch(24) | ch(16) | ch(8) | ch(0)
}

/// The engine's own small pictures, drawn over any pet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Z,
    Heart,
    Exclaim,
    Sweat,
    Dust,
    Sparkle,
    Arrow,
    /// Thinking: three dots.
    Dots,
    /// A task done: a check mark.
    Check,
}

const OUTLINE: u32 = 0xFF19_1A24;

fn grid(rows: &[&str]) -> Image {
    let h = rows.len() as u32;
    let w = rows.iter().map(|r| r.len()).max().unwrap_or(0) as u32;
    let mut img = Image::new(w, h);
    for (y, row) in rows.iter().enumerate() {
        for (x, ch) in row.chars().enumerate() {
            let c = match ch {
                'k' => OUTLINE,
                'w' => 0xFFF6_F4EE,
                'r' => 0xFFEC_4141,
                'm' => 0xFFFF_7BB8,
                'y' => 0xFFFF_D43E,
                'b' => 0xFF3E_8DFF,
                'c' => 0xFF68_D8FF,
                'g' => 0xFFB9_C0CC,
                'l' => 0xFF86_DE58,
                _ => 0,
            };
            img.px[y * w as usize + x] = c;
        }
    }
    img
}

impl Glyph {
    pub fn image(self) -> Image {
        match self {
            Self::Z => grid(&["kkkkk", "kwwwk", "kkwkk", "kwkkk", "kwwwk", "kkkkk"]),
            Self::Heart => {
                grid(&[".kk.kk.", "kmmkrrk", "kmrrrrk", "krrrrrk", ".krrrk.", "..krk..", "...k..."])
            }
            Self::Exclaim => grid(&["kkk", "kyk", "kyk", "kyk", "kkk", "kyk", "kkk"]),
            Self::Sweat => grid(&["..k..", ".kck.", "kccck", "kcwck", ".kkk."]),
            Self::Dust => grid(&[".kk.", "kggk", "kggk", ".kk."]),
            Self::Sparkle => grid(&["..k..", ".kyk.", "kyyyk", ".kyk.", "..k.."]),
            Self::Arrow => grid(&["..k..", ".kyk.", "kyyyk", "kkykk", "..k..", "..k.."]),
            Self::Dots => grid(&["kkk.kkk.kkk", "kwk.kwk.kwk", "kkk.kkk.kkk"]),
            Self::Check => {
                grid(&["......kk", ".....kgk", "kk..kgk.", "kgkkgk..", ".kggk...", "..kk...."])
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blits_scaled_and_mirrored() {
        let mut img = Image::new(2, 1);
        img.px = vec![0xFFFF0000, 0xFF00FF00];
        let mut c = Canvas::new(10, 10, 8, 4);
        c.blit(&img, 10., 10., 2., false, 1.);
        assert_eq!(c.img.get(0, 0), 0xFFFF0000);
        assert_eq!(c.img.get(1, 1), 0xFFFF0000);
        assert_eq!(c.img.get(2, 0), 0xFF00FF00);
        assert_eq!(c.img.get(4, 0), 0);
        c.clear();
        c.blit(&img, 10., 10., 2., true, 1.);
        assert_eq!(c.img.get(0, 0), 0xFF00FF00);
        assert!(c.opaque_at(13, 11) && !c.opaque_at(14, 11));
        // Off the canvas: clipped, no panic.
        c.blit(&img, -100., 5., 3., false, 1.);
        c.blit(&img, 16., 12., 3., false, 0.5);
        assert_eq!(c.img.get(6, 2) >> 24, 128);
    }

    #[test]
    fn turns_and_squashes_about_a_pivot() {
        let mut img = Image::new(2, 1);
        img.px = vec![0xFFFF0000, 0xFF00FF00];
        let x = Xform {
            pivot: (10., 10.),
            local: (0., 0.),
            scale: 2.,
            sx: 1.,
            sy: 1.,
            angle: std::f32::consts::FRAC_PI_2,
            flip: false,
        };
        // A quarter turn clockwise: the strip now runs down from the pivot, to its left.
        let (l, t, r, b) = x.bounds(2, 1);
        assert!((l - 8.).abs() < 1e-4 && (t - 10.).abs() < 1e-4);
        assert!((r - 10.).abs() < 1e-4 && (b - 14.).abs() < 1e-4);
        let (u, v) = x.invert(9.5, 13.5);
        let back = x.apply(u, v);
        assert!((back.0 - 9.5).abs() < 1e-4 && (back.1 - 13.5).abs() < 1e-4);
        let mut c = Canvas::new(0, 0, 20, 20);
        c.blit_xform(&img, &x, 1.);
        assert_eq!(c.img.get(9, 10), 0xFFFF0000);
        assert_eq!(c.img.get(9, 13), 0xFF00FF00);
        assert_eq!(c.img.get(10, 10), 0);
        // Plain transforms are plain blits.
        let plain = Xform { angle: 0., ..x };
        assert!(plain.is_plain());
        c.clear();
        c.blit_xform(&img, &plain, 1.);
        assert_eq!(c.img.get(10, 10), 0xFFFF0000);
        assert_eq!(c.img.get(12, 11), 0xFF00FF00);
        // A squash makes it shorter round the pivot.
        let squashed = Xform { angle: 0., sx: 1.5, sy: 0.5, local: (1., 1.), ..x };
        let (l, t, r, b) = squashed.bounds(2, 1);
        assert_eq!((l, t, r, b), (7., 9., 13., 10.));
        c.thin_line((0., 0.), (5., 0.), 0xFFFFFFFF, 0.5);
        assert_eq!(c.img.get(3, 0) >> 24, 128);
    }

    #[test]
    fn blends_translucent_pixels() {
        let mut c = Canvas::new(0, 0, 1, 1);
        c.img.px[0] = 0xFF0000FF;
        let mut half = Image::new(1, 1);
        half.px[0] = 0x80800000; // premultiplied half red
        c.blit(&half, 0., 0., 1., false, 1.);
        let p = c.img.px[0];
        assert_eq!(p >> 24, 255);
        assert!((p >> 16) & 255 >= 127 && (p & 255) < 130);
    }

    #[test]
    fn lines_and_glyphs() {
        let mut c = Canvas::new(0, 0, 20, 20);
        c.line((0., 0.), (19., 19.), 0xFFFFFFFF, 2.);
        assert!(c.opaque_at(0, 0) && c.opaque_at(10, 10) && !c.opaque_at(19, 0));
        for g in [
            Glyph::Z,
            Glyph::Heart,
            Glyph::Exclaim,
            Glyph::Sweat,
            Glyph::Dust,
            Glyph::Sparkle,
            Glyph::Arrow,
        ] {
            assert!(!g.image().is_blank());
        }
    }
}
