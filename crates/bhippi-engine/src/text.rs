//! HUD text (engine plan G2.12): Inter (SIL OFL 1.1, embedded) and the fonts
//! a project brings along ([`crate::hud::Face`]), shaped and rasterised on the CPU with `swash` (MIT/Apache-2.0, the
//! shaper and scaler parley itself uses), glyphs packed into an alpha
//! atlas that the renderer draws as textured quads.
//!
//! [`TextEngine`] implements [`TextMeasure`] from the very same layout it
//! draws, so the HUD's fitted sizes and the pixels always agree.
//! Glyph pen positions are whole pixels and glyphs are not hinted, so the
//! same text gives the same pixels on every machine.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use swash::scale::{Render, ScaleContext, Source};
use swash::shape::ShapeContext;
use swash::zeno::Format;
use swash::{CacheKey, FontRef, NormalizedCoord};

use crate::hud::{Face, PLAIN_WEIGHT, TextMeasure};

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
    /// The font's number in the engine that laid it out.
    pub cut: u16,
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

/// A font at one weight.
struct Cut {
    data: Arc<Vec<u8>>,
    offset: u32,
    /// The font's own number in swash's caches.
    key: CacheKey,
    weight: f32,
    /// The same for metrics.
    coords: Vec<NormalizedCoord>,
}

impl Cut {
    fn of(data: Vec<u8>, weight: u16) -> Option<Self> {
        let font = FontRef::from_index(&data, 0)?;
        let (offset, key, weight) = (font.offset, font.key, f32::from(weight));
        let coords = font.variations().normalized_coords([("wght", weight)]).collect();
        Some(Self { data: Arc::new(data), offset, key, weight, coords })
    }

    fn font(&self) -> FontRef<'_> {
        FontRef { data: &self.data, offset: self.offset, key: self.key }
    }
}

/// Shapes, measures and rasterises text: in Inter, and in the fonts of a
/// project.
pub struct TextEngine {
    project: Option<PathBuf>,
    /// The first is the plain one.
    cuts: RefCell<Vec<Cut>>,
    /// Which cut a font of the project is at a weight.
    known: RefCell<HashMap<(String, u16), u16>>,
    shape: RefCell<ShapeContext>,
    scale: RefCell<ScaleContext>,
    /// Fonts that could not be read, each once.
    errors: RefCell<Vec<String>>,
}

impl Default for TextEngine {
    fn default() -> Self {
        Self::from_font(INTER_REGULAR.to_vec()).expect("the embedded font loads")
    }
}

/// The font files of a family's folder, or the file itself.
fn font_files(path: &Path) -> Vec<PathBuf> {
    let is_font = |p: &PathBuf| {
        p.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("ttf") || e.eq_ignore_ascii_case("otf"))
    };
    if !path.is_dir() {
        return vec![path.to_path_buf()];
    }
    let mut all: Vec<PathBuf> = std::fs::read_dir(path)
        .map(|d| d.flatten().map(|e| e.path()).filter(is_font).collect())
        .unwrap_or_default();
    all.sort();
    all
}

/// Reads a font of the project, from a folder the file nearest to a weight.
fn read_font(project: &Path, font: &str, weight: u16) -> Result<Vec<u8>, String> {
    let safe = Path::new(font).components().all(|c| matches!(c, Component::Normal(_)));
    if !safe || font.is_empty() {
        return Err(format!("the font \"{font}\" is not a path inside the project"));
    }
    let mut best: Option<((bool, u16), Vec<u8>)> = None;
    for file in font_files(&project.join(font)) {
        let Ok(data) = std::fs::read(&file) else { continue };
        let Some(f) = FontRef::from_index(&data, 0) else { continue };
        let own = f.attributes();
        let free = f.variations().any(|v| v.tag() == swash::tag_from_str_lossy("wght"));
        let far = if free { 0 } else { own.weight().0.abs_diff(weight) };
        let rank = (own.style() != swash::Style::Normal, far);
        if best.as_ref().is_none_or(|b| rank < b.0) {
            best = Some((rank, data));
        }
    }
    best.map(|b| b.1).ok_or_else(|| {
        format!("no font at \"{font}\"; font_find with `save` puts one into the project")
    })
}

impl TextEngine {
    /// An engine for a font file's first face; `None` when it is not a font.
    pub fn from_font(data: Vec<u8>) -> Option<Self> {
        Some(Self {
            project: None,
            cuts: RefCell::new(vec![Cut::of(data, PLAIN_WEIGHT)?]),
            known: RefCell::default(),
            shape: RefCell::new(ShapeContext::new()),
            scale: RefCell::new(ScaleContext::new()),
            errors: RefCell::default(),
        })
    }

    /// The plain font, and those in the project's folder.
    pub fn of_project(project: &Path) -> Self {
        Self { project: Some(project.to_path_buf()), ..Self::default() }
    }

    /// Fonts that could not be read since the last call; the plain one shows
    /// in their place.
    pub fn take_errors(&self) -> Vec<String> {
        std::mem::take(&mut self.errors.borrow_mut())
    }

    /// The number of a font at a weight, read the first time.
    fn cut(&self, face: Face) -> u16 {
        let (Some(font), Some(project)) = (face.font, self.project.as_deref()) else { return 0 };
        let key = (font.to_string(), face.weight);
        if let Some(i) = self.known.borrow().get(&key) {
            return *i;
        }
        let read = read_font(project, font, face.weight).and_then(|data| {
            Cut::of(data, face.weight).ok_or_else(|| format!("\"{font}\" is not a font"))
        });
        let i = match read {
            Ok(cut) => {
                let mut cuts = self.cuts.borrow_mut();
                cuts.push(cut);
                (cuts.len() - 1) as u16
            }
            Err(e) => {
                self.errors.borrow_mut().push(e);
                0
            }
        };
        self.known.borrow_mut().insert(key, i);
        i
    }

    /// Lays out `text` (lines split at `\n`) at `size` pixels per em.
    pub fn lay_out(&self, text: &str, size: f32) -> Laid {
        self.lay_out_in(Face::PLAIN, text, size)
    }

    /// The same in a font of the project.
    pub fn lay_out_in(&self, face: Face, text: &str, size: f32) -> Laid {
        let size = size.max(1.0);
        let number = self.cut(face);
        let cuts = self.cuts.borrow();
        let cut = &cuts[number as usize];
        let font = cut.font();
        // Ascent and line height in whole pixels.
        let m = font.metrics(&cut.coords).scale(size);
        let ascent = m.ascent.ceil() as i32;
        let line_h = (m.ascent + m.descent + m.leading).ceil().max(1.0) as i32;
        let mut glyphs = Vec::new();
        let mut widest = 0.0f32;
        let lines: Vec<&str> = text.split('\n').collect();
        let mut ctx = self.shape.borrow_mut();
        for (row, line) in lines.iter().enumerate() {
            let line = line.trim_end_matches('\r');
            let baseline = row as i32 * line_h + ascent;
            let mut pen = 0.0f32;
            let mut shaper =
                ctx.builder(font).size(size).variations([("wght", cut.weight)]).build();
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
        let size = [widest.ceil(), (lines.len() as i32 * line_h) as f32];
        Laid { size, cut: number, glyphs }
    }

    /// The coverage image of `glyph` at `size`; `None` for empty glyphs (spaces).
    pub fn rasterise(&self, glyph: u16, size: f32) -> Option<GlyphBitmap> {
        self.rasterise_in(0, glyph, size)
    }

    fn rasterise_in(&self, cut: u16, glyph: u16, size: f32) -> Option<GlyphBitmap> {
        let cuts = self.cuts.borrow();
        let cut = cuts.get(cut as usize)?;
        let mut ctx = self.scale.borrow_mut();
        let mut scaler = ctx
            .builder(cut.font())
            .size(size.max(1.0))
            .hint(false)
            .variations([("wght", cut.weight)])
            .build();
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
    fn measure_in(&self, face: Face, text: &str, font_size: f32) -> [f32; 2] {
        self.lay_out_in(face, text, font_size).size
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
    /// (font, glyph, size in 1/64 px) → its place, or `None` for empty glyphs.
    entries: HashMap<(u16, u16, u32), Option<AtlasGlyph>>,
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
        cut: u16,
        glyph: u16,
        size: f32,
    ) -> Result<Option<AtlasGlyph>, ()> {
        let key = (cut, glyph, (size * 64.0).round() as u32);
        if let Some(found) = self.entries.get(&key) {
            return Ok(*found);
        }
        let Some(bmp) = engine.rasterise_in(cut, glyph, size) else {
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
    fn a_font_of_the_project_is_used_and_a_wrong_one_is_told_once() {
        let dir = tempfile::tempdir().unwrap();
        let family = dir.path().join("assets/fonts/apex");
        std::fs::create_dir_all(&family).unwrap();
        // Drawn by scripts/font-maker.
        let apex = include_bytes!("../tests/fonts/bhippi-apex-bold.ttf");
        std::fs::write(family.join("apex-bold.ttf"), apex).unwrap();
        let t = TextEngine::of_project(dir.path());
        let face = |font| Face { font: Some(font), weight: 400 };
        let width = |face: Face, s: &str| t.measure_in(face, s, 40.0)[0];
        let folder = face("assets/fonts/apex");
        assert_ne!(width(folder, "SPEED"), width(Face::PLAIN, "SPEED"));
        assert_eq!(width(folder, "iM"), width(face("assets/fonts/apex/apex-bold.ttf"), "iM"));
        assert_eq!(t.take_errors(), Vec::<String>::new());
        // The same letter in both fonts has two places in the atlas.
        let mut atlas = GlyphAtlas::new(256);
        for f in [Face::PLAIN, folder] {
            let laid = t.lay_out_in(f, "M", 24.0);
            atlas.get(&t, laid.cut, laid.glyphs[0].glyph, 24.0).unwrap();
        }
        assert_eq!(atlas.len(), 2);
        // Not there, or outside the project: the plain font, told once.
        for wrong in ["assets/fonts/none", "../secret.ttf"] {
            assert_eq!(width(face(wrong), "iM"), width(Face::PLAIN, "iM"));
            assert_eq!(width(face(wrong), "iM"), width(Face::PLAIN, "iM"));
            assert_eq!(t.take_errors().len(), 1, "{wrong}");
        }
    }

    #[test]
    fn the_atlas_packs_each_glyph_once_and_reports_full() {
        let t = TextEngine::default();
        let mut atlas = GlyphAtlas::new(128);
        assert!(atlas.take_dirty());
        let laid = t.lay_out("Hi H", 24.0);
        let h = atlas.get(&t, 0, laid.glyphs[0].glyph, 24.0).unwrap().unwrap();
        assert!(atlas.take_dirty(), "a new glyph changes the atlas");
        let i = atlas.get(&t, 0, laid.glyphs[1].glyph, 24.0).unwrap().unwrap();
        assert_eq!(atlas.get(&t, 0, laid.glyphs[2].glyph, 24.0).unwrap(), None, "space");
        atlas.take_dirty();
        assert_eq!(atlas.get(&t, 0, laid.glyphs[3].glyph, 24.0).unwrap(), Some(h), "cached");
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
        let full = many.glyphs.iter().any(|g| small.get(&t, 0, g.glyph, 30.0).is_err());
        assert!(full, "26 big letters do not fit in 64×64");
        small.clear();
        assert!(small.is_empty());
        assert!(small.get(&t, 0, many.glyphs[0].glyph, 30.0).is_ok());
    }
}
