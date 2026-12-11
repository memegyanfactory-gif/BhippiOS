//! HUD text (engine plan G2.12): one font (Inter, SIL OFL 1.1, embedded),
//! shaped and rasterised on the CPU with `swash` (MIT/Apache-2.0, the
//! shaper and scaler parley itself uses), glyphs packed into an alpha
//! atlas that the renderer draws as textured quads.
//!
//! [`TextEngine`] implements [`TextMeasure`] from the very same layout it
//! draws, so the HUD's fitted sizes and the pixels always agree.
//! Glyph pen positions are whole pixels and glyphs are not hinted, so the
//! same text gives the same pixels on every machine.

use std::cell::RefCell;
use std::collections::HashMap;

use swash::FontRef;
use swash::scale::{Render, ScaleContext, Source};
use swash::shape::ShapeContext;
use swash::zeno::Format;

use crate::hud::TextMeasure;

/// Inter Regular (rsms/inter, SIL Open Font License 1.1; the licence is
/// `assets/fonts/Inter-LICENSE.txt` beside it).
pub static INTER_REGULAR: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");

/// One glyph of laid-out text, relative to the text box's top-left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaidGlyph {
    pub glyph: u16,
    /// Pen position on the baseline, whole pixels.
    pub x: i32,
    pub baseline: i32,
}

/// Text laid out at one size: its box and its glyphs.
#[derive(Clone, Debug, PartialEq)]
pub struct Laid {
    /// Width and height in pixels (whole numbers).
    pub size: [f32; 2],
    pub glyphs: Vec<LaidGlyph>,
}

/// A glyph's coverage image: `alpha` is `width × height`, placed `left`
/// right of the pen and `top` above the baseline.
#[derive(Clone, Debug, PartialEq)]
pub struct GlyphBitmap {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub alpha: Vec<u8>,
}

/// Shapes, measures and rasterises text in one font.
pub struct TextEngine {
    data: Vec<u8>,
    shape: RefCell<ShapeContext>,
    scale: RefCell<ScaleContext>,
}

impl Default for TextEngine {
    fn default() -> Self {
        Self::from_font(INTER_REGULAR.to_vec()).expect("the embedded font loads")
    }
}

impl TextEngine {
    /// An engine for a font file's first face; `None` when it is not a font.
    pub fn from_font(data: Vec<u8>) -> Option<Self> {
        FontRef::from_index(&data, 0)?;
        Some(Self {
            data,
            shape: RefCell::new(ShapeContext::new()),
            scale: RefCell::new(ScaleContext::new()),
        })
    }

    fn font(&self) -> FontRef<'_> {
        FontRef::from_index(&self.data, 0).expect("checked in from_font")
    }

    /// (ascent, line height) in whole pixels at `size`.
    fn line_metrics(&self, size: f32) -> (i32, i32) {
        let m = self.font().metrics(&[]).scale(size);
        let ascent = m.ascent.ceil() as i32;
        let height = (m.ascent + m.descent + m.leading).ceil().max(1.0) as i32;
        (ascent, height)
    }

    /// Lays out `text` (lines split at `\n`) at `size` pixels per em.
    pub fn lay_out(&self, text: &str, size: f32) -> Laid {
        let size = size.max(1.0);
        let (ascent, line_h) = self.line_metrics(size);
        let font = self.font();
        let mut glyphs = Vec::new();
        let mut widest = 0.0f32;
        let lines: Vec<&str> = text.split('\n').collect();
        let mut ctx = self.shape.borrow_mut();
        for (row, line) in lines.iter().enumerate() {
            let line = line.trim_end_matches('\r');
            let baseline = row as i32 * line_h + ascent;
            let mut pen = 0.0f32;
            let mut shaper = ctx.builder(font).size(size).build();
            shaper.add_str(line);
            shaper.shape_with(|cluster| {
                for g in cluster.glyphs {
                    glyphs.push(LaidGlyph {
                        glyph: g.id,
                        x: (pen + g.x).round() as i32,
                        baseline: baseline - g.y.round() as i32,
                    });
                    pen += g.advance;
                }
            });
            widest = widest.max(pen);
        }
        Laid { size: [widest.ceil(), (lines.len() as i32 * line_h) as f32], glyphs }
    }

    /// The coverage image of `glyph` at `size`; `None` for empty glyphs (spaces).
    pub fn rasterise(&self, glyph: u16, size: f32) -> Option<GlyphBitmap> {
        let mut ctx = self.scale.borrow_mut();
        let mut scaler = ctx.builder(self.font()).size(size.max(1.0)).hint(false).build();
        let image =
            Render::new(&[Source::Outline]).format(Format::Alpha).render(&mut scaler, glyph)?;
        let p = image.placement;
        (p.width > 0 && p.height > 0).then_some(GlyphBitmap {
            left: p.left,
            top: p.top,
            width: p.width,
            height: p.height,
            alpha: image.data,
        })
    }
}

impl TextMeasure for TextEngine {
    fn measure(&self, text: &str, font_size: f32) -> [f32; 2] {
        self.lay_out(text, font_size).size
    }
}

/// Where a glyph sits in the atlas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AtlasGlyph {
    /// Pixel rectangle in the atlas: x, y, width, height.
    pub rect: [u32; 4],
    /// The bitmap's offset from the pen: left, top (up from the baseline).
    pub offset: [i32; 2],
}

/// Glyphs packed on shelves into one square alpha atlas.
pub struct GlyphAtlas {
    size: u32,
    alpha: Vec<u8>,
    /// (glyph, size in 1/64 px) → its place, or `None` for empty glyphs.
    entries: HashMap<(u16, u32), Option<AtlasGlyph>>,
    shelf_x: u32,
    shelf_y: u32,
    shelf_h: u32,
    /// Changed since the last [`GlyphAtlas::take_dirty`].
    dirty: bool,
}

/// Space left around each glyph so sampling never bleeds into a neighbour.
const PAD: u32 = 1;

impl GlyphAtlas {
    pub fn new(size: u32) -> Self {
        Self {
            size,
            alpha: vec![0; (size * size) as usize],
            entries: HashMap::new(),
            shelf_x: PAD,
            shelf_y: PAD,
            shelf_h: 0,
            dirty: true,
        }
    }

    pub fn size(&self) -> u32 {
        self.size
    }

    /// Glyphs held (empty ones included).
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Forgets every glyph (when the atlas is full).
    pub fn clear(&mut self) {
        *self = Self::new(self.size);
    }

    /// The glyph's place, rasterising and packing it the first time.
    /// `Ok(None)` for an empty glyph; `Err(())` when the atlas is full.
    #[allow(clippy::result_unit_err)]
    pub fn get(
        &mut self,
        engine: &TextEngine,
        glyph: u16,
        size: f32,
    ) -> Result<Option<AtlasGlyph>, ()> {
        let key = (glyph, (size * 64.0).round() as u32);
        if let Some(found) = self.entries.get(&key) {
            return Ok(*found);
        }
        let Some(bmp) = engine.rasterise(glyph, size) else {
            self.entries.insert(key, None);
            return Ok(None);
        };
        if bmp.width + 2 * PAD > self.size || bmp.height + 2 * PAD > self.size {
            return Err(());
        }
        if self.shelf_x + bmp.width + PAD > self.size {
            self.shelf_y += self.shelf_h + PAD;
            self.shelf_x = PAD;
            self.shelf_h = 0;
        }
        if self.shelf_y + bmp.height + PAD > self.size {
            return Err(());
        }
        let (x0, y0) = (self.shelf_x, self.shelf_y);
        for row in 0..bmp.height {
            let src = (row * bmp.width) as usize;
            let dst = ((y0 + row) * self.size + x0) as usize;
            self.alpha[dst..dst + bmp.width as usize]
                .copy_from_slice(&bmp.alpha[src..src + bmp.width as usize]);
        }
        self.shelf_x += bmp.width + PAD;
        self.shelf_h = self.shelf_h.max(bmp.height);
        self.dirty = true;
        let placed =
            AtlasGlyph { rect: [x0, y0, bmp.width, bmp.height], offset: [bmp.left, bmp.top] };
        self.entries.insert(key, Some(placed));
        Ok(Some(placed))
    }

    /// Coverage at (x, y).
    pub fn alpha_at(&self, x: u32, y: u32) -> u8 {
        self.alpha[(y * self.size + x) as usize]
    }

    /// The atlas as RGBA (white, alpha = coverage), for upload.
    pub fn rgba(&self) -> Vec<u8> {
        self.alpha.iter().flat_map(|a| [255, 255, 255, *a]).collect()
    }

    /// True once after any change (the renderer re-uploads then).
    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measuring_grows_with_text_and_size_and_counts_lines() {
        let t = TextEngine::default();
        let [w1, h1] = t.measure("Score", 16.0);
        let [w2, h2] = t.measure("Score: 120", 16.0);
        assert!(w1 > 20.0 && w2 > w1, "{w1} {w2}");
        assert_eq!(h1, h2);
        assert!((16.0..=24.0).contains(&h1), "one line at 16 px: {h1}");
        let [w3, h3] = t.measure("Score", 32.0);
        assert!((w3 - 2.0 * w1).abs() <= 2.0, "twice the size, twice as wide: {w1} {w3}");
        assert!(h3 >= 2.0 * h1 - 2.0);
        let [w4, h4] = t.measure("Score\nScore: 120", 16.0);
        assert_eq!(w4, w2, "the widest line");
        assert_eq!(h4, 2.0 * h1);
        assert_eq!(t.measure("", 16.0)[0], 0.0);
    }

    #[test]
    fn layout_and_measure_agree_and_glyphs_advance() {
        let t = TextEngine::default();
        let laid = t.lay_out("AV ii", 20.0);
        assert_eq!(laid.size, t.measure("AV ii", 20.0));
        assert_eq!(laid.glyphs.len(), 5, "one glyph per letter and the space");
        let xs: Vec<i32> = laid.glyphs.iter().map(|g| g.x).collect();
        assert!(xs.windows(2).all(|w| w[1] > w[0]), "pens move right: {xs:?}");
        assert!(laid.glyphs.iter().all(|g| g.baseline == laid.glyphs[0].baseline));
        let two = t.lay_out("a\nb", 20.0);
        assert!(two.glyphs[1].baseline > two.glyphs[0].baseline, "second line lower");
        assert_eq!(two.glyphs[1].x, 0, "lines start at the left edge");
    }

    #[test]
    fn glyphs_rasterise_and_spaces_are_empty() {
        let t = TextEngine::default();
        let laid = t.lay_out("H ", 32.0);
        let h = t.rasterise(laid.glyphs[0].glyph, 32.0).expect("H has ink");
        assert!((15..=30).contains(&h.width) && (20..=26).contains(&h.height), "{h:?}");
        assert!(h.top > 20, "H stands on the baseline: top {}", h.top);
        assert_eq!(h.alpha.len(), (h.width * h.height) as usize);
        // The H's left stem is solid ink.
        let mid = h.height / 2;
        let solid = (0..h.width).filter(|x| h.alpha[(mid * h.width + x) as usize] > 250).count();
        assert!(solid >= 6, "solid stems and bar: {solid}");
        assert!(t.rasterise(laid.glyphs[1].glyph, 32.0).is_none(), "a space has no ink");
        // Same input, same pixels.
        assert_eq!(t.rasterise(laid.glyphs[0].glyph, 32.0).unwrap(), h);
    }

    #[test]
    fn the_atlas_packs_each_glyph_once_and_reports_full() {
        let t = TextEngine::default();
        let mut atlas = GlyphAtlas::new(128);
        assert!(atlas.take_dirty());
        let laid = t.lay_out("Hi H", 24.0);
        let h = atlas.get(&t, laid.glyphs[0].glyph, 24.0).unwrap().unwrap();
        assert!(atlas.take_dirty(), "a new glyph changes the atlas");
        let i = atlas.get(&t, laid.glyphs[1].glyph, 24.0).unwrap().unwrap();
        assert_eq!(atlas.get(&t, laid.glyphs[2].glyph, 24.0).unwrap(), None, "space");
        atlas.take_dirty();
        assert_eq!(atlas.get(&t, laid.glyphs[3].glyph, 24.0).unwrap(), Some(h), "cached");
        assert!(!atlas.take_dirty(), "a cached glyph changes nothing");
        assert_eq!(atlas.len(), 3);
        // No overlap, and the pixels are the glyph's own.
        let [hx, hy, hw, hh] = h.rect;
        let [ix, iy, _, _] = i.rect;
        assert!(ix >= hx + hw || iy >= hy + hh);
        let bmp = t.rasterise(laid.glyphs[0].glyph, 24.0).unwrap();
        for y in 0..hh {
            for x in 0..hw {
                assert_eq!(atlas.alpha_at(hx + x, hy + y), bmp.alpha[(y * hw + x) as usize]);
            }
        }
        // Fill a small atlas until it says it is full, then clear it.
        let mut small = GlyphAtlas::new(64);
        let many = t.lay_out("ABCDEFGHIJKLMNOPQRSTUVWXYZ", 30.0);
        let full = many.glyphs.iter().any(|g| small.get(&t, g.glyph, 30.0).is_err());
        assert!(full, "26 big letters do not fit in 64×64");
        small.clear();
        assert!(small.is_empty());
        assert!(small.get(&t, many.glyphs[0].glyph, 30.0).is_ok());
    }
}
