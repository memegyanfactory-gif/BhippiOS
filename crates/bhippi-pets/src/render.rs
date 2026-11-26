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
