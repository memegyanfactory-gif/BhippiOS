//! A line written in a font, as a picture of how much ink each pixel has.

use rustybuzz::ttf_parser::{GlyphId, OutlineBuilder, Tag};
use rustybuzz::{Face, UnicodeBuffer};
use tiny_skia::{FillRule, Mask, Path, PathBuilder, Transform};

struct Ink {
    path: PathBuilder,
    at: [f32; 2],
    k: f32,
}

impl Ink {
    fn on(&self, x: f32, y: f32) -> (f32, f32) {
        (self.at[0] + x * self.k, self.at[1] - y * self.k)
    }
}

impl OutlineBuilder for Ink {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.on(x, y);
        self.path.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.on(x, y);
        self.path.line_to(x, y);
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        let ((a, b), (x, y)) = (self.on(a, b), self.on(x, y));
        self.path.quad_to(a, b, x, y);
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        let ((a, b), (c, d), (x, y)) = (self.on(a, b), self.on(c, d), self.on(x, y));
        self.path.cubic_to(a, b, c, d, x, y);
    }
    fn close(&mut self) {
        self.path.close();
    }
}

/// How much ink each pixel has.
pub struct Written {
    pub w: usize,
    pub h: usize,
    pub ink: Vec<u8>,
    /// Letters the font does not have.
    pub missing: usize,
}

/// Writes one line into a box, as large as it fits, resting on the left and
/// in the middle of the height. `None` when the file is no font.
pub fn line(font: &[u8], weight: u16, words: &str, [w, h]: [usize; 2]) -> Option<Written> {
    let mut face = Face::from_slice(font, 0)?;
    face.set_variation(Tag::from_bytes(b"wght"), f32::from(weight));
    let mut buffer = UnicodeBuffer::new();
    buffer.push_str(words);
    let shaped = rustybuzz::shape(&face, &[], buffer);
    let em = face.units_per_em() as f32;
    let mut ink = Ink { path: PathBuilder::new(), at: [0.0, 0.0], k: 1.0 / em };
    let mut missing = 0;
    for (g, p) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
        missing += usize::from(g.glyph_id == 0);
        let pen = ink.at;
        ink.at = [pen[0] + p.x_offset as f32 / em, pen[1] - p.y_offset as f32 / em];
        face.outline_glyph(GlyphId(g.glyph_id as u16), &mut ink);
        ink.at = [pen[0] + p.x_advance as f32 / em, pen[1]];
    }
    let mut mask = Mask::new(w as u32, h as u32)?;
    let path: Option<Path> = ink.path.finish();
    if let Some(path) = path {
        let b = path.bounds();
        // Never larger than two thirds of the height: one short word in a
        // small font would look larger than a long one.
        let size = (w as f32 / b.width().max(0.01))
            .min(h as f32 / b.height().max(0.01))
            .min(h as f32 * 0.66);
        let put = Transform::from_row(
            size,
            0.0,
            0.0,
            size,
            -b.left() * size,
            h as f32 / 2.0 - (b.top() + b.bottom()) / 2.0 * size,
        );
        mask.fill_path(&path, FillRule::Winding, true, put);
    }
    Some(Written { w, h, ink: mask.data().to_vec(), missing })
}
