//! Emojis: small pictures inside a font. Each is drawn once at the size it
//! is needed in.

use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use rustybuzz::ttf_parser::colr::{
    ClipBox, CompositeMode, GradientExtend, GradientStopsIter, Paint as Fill, Painter,
};
use rustybuzz::ttf_parser::{GlyphId, OutlineBuilder, RgbaColor, Transform as Move};
use tiny_skia::{
    BlendMode, Color, FillRule, GradientStop, LinearGradient, Mask, Paint, Path, PathBuilder,
    Pixmap, PixmapPaint, Point, RadialGradient, Shader, SpreadMode, Transform,
};

use super::super::lay::Place;
use super::super::sheet::Sheet;
use super::Stamp;
use super::letters::{Coloured, Font};

/// The room for one, measured from where the letter begins on its line, in
/// letter heights: left, top, width, height.
const ROOM: [f32; 4] = [-0.25, -1.25, 2.0, 1.75];

/// Where on the picture it may paint.
pub fn room(s: &Stamp, turn: &zeno::Transform) -> [i32; 4] {
    let mut all = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for c in &s.line.letters[s.letter].coloured {
        for (x, y) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let at = [ROOM[0] + ROOM[2] * x + c.at[0], ROOM[1] + ROOM[3] * y + c.at[1]];
            let p = zeno::Vector::new(s.at[0] + at[0] * s.size, s.at[1] + at[1] * s.size);
            let p = turn.transform_point(p);
            all = [all[0].min(p.x), all[1].min(p.y), all[2].max(p.x), all[3].max(p.y)];
        }
    }
    [all[0].floor() as i32, all[1].floor() as i32, all[2].ceil() as i32, all[3].ceil() as i32]
}

/// Its pictures, and where they lie on a sheet that begins at `from`.
pub fn places(s: &Stamp, around: &[f32; 2], turn: f32, from: [i32; 2]) -> Vec<(Arc<Sheet>, Place)> {
    let one = |c: &Coloured| {
        let sheet = picture(&c.font, c.glyph, s.size)?;
        let mid = [0, 1].map(|i| s.at[i] + (c.at[i] + ROOM[i] + ROOM[i + 2] / 2.0) * s.size);
        let (sin, cos) = turn.sin_cos();
        let off = [mid[0] - around[0], mid[1] - around[1]];
        let mid = [
            around[0] + off[0] * cos - off[1] * sin - from[0] as f32,
            around[1] + off[0] * sin + off[1] * cos - from[1] as f32,
        ];
        let place = Place {
            mid: mid.map(f64::from),
            half: [ROOM[2], ROOM[3]].map(|n| f64::from(n * s.size / 2.0)),
            part: [0.0, 0.0, 1.0, 1.0],
            cut: [0.0; 4],
            turn: f64::from(turn),
        };
        Some((sheet, place))
    };
    s.line.letters[s.letter].coloured.iter().filter_map(one).collect()
}

struct Kept {
    font: Arc<Font>,
    glyph: u16,
    size: u32,
    sheet: Option<Arc<Sheet>>,
}
static KEPT: LazyLock<Mutex<Vec<Kept>>> = LazyLock::new(Mutex::default);

fn picture(font: &Arc<Font>, glyph: u16, size: f32) -> Option<Arc<Sheet>> {
    let size = (size.ceil() as u32).clamp(8, 1200);
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    let same = |k: &Kept| Arc::ptr_eq(&k.font, font) && k.glyph == glyph && k.size == size;
    if let Some(i) = kept.iter().position(same) {
        let k = kept.remove(i);
        let sheet = k.sheet.clone();
        kept.push(k);
        return sheet;
    }
    let sheet = paint(font, glyph, size).map(Arc::new);
    if kept.len() >= 48 {
        kept.remove(0);
    }
    kept.push(Kept { font: font.clone(), glyph, size, sheet: sheet.clone() });
    sheet
}

fn paint(font: &Font, glyph: u16, size: u32) -> Option<Sheet> {
    let face = font.face()?;
    let px = size as f32;
    let room = [(ROOM[2] * px).ceil() as u32, (ROOM[3] * px).ceil() as u32];
    let id = GlyphId(glyph);
    let mut picture = Pixmap::new(room[0], room[1])?;
    let [left, top] = [-ROOM[0] * px, -ROOM[1] * px];
    if face.is_color_glyph(id) {
        let k = px / face.units_per_em() as f32;
        let mut brush = Brush {
            face: &face,
            layers: vec![(picture, BlendMode::SourceOver)],
            outline: None,
            at: Transform::from_row(k, 0.0, 0.0, -k, left, top),
            before: Vec::new(),
            clips: Vec::new(),
        };
        face.paint_color_glyph(id, 0, RgbaColor::new(0, 0, 0, 255), &mut brush)?;
        picture = brush.layers.swap_remove(0).0;
    } else {
        let image = face.glyph_raster_image(id, size.min(2048) as u16)?;
        let small = image::load_from_memory(image.data).ok()?.to_rgba8();
        let mut from = Pixmap::new(small.width(), small.height())?;
        for (to, p) in from.pixels_mut().iter_mut().zip(small.pixels()) {
            let [r, g, b, a] = p.0;
            *to = tiny_skia::ColorU8::from_rgba(r, g, b, a).premultiply();
        }
        let k = px / f32::from(image.pixels_per_em.max(1));
        let y = top - (f32::from(image.y) + f32::from(image.height)) * k;
        let t = Transform::from_row(k, 0.0, 0.0, k, left + f32::from(image.x) * k, y);
        let paint =
            PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() };
        picture.draw_pixmap(0, 0, from.as_ref(), &paint, t, None);
    }
    let mut sheet = Sheet::new(room, None);
    for (to, p) in sheet.bgra.as_chunks_mut::<4>().0.iter_mut().zip(picture.pixels()) {
        *to = [p.blue(), p.green(), p.red(), p.alpha()];
    }
    Some(sheet)
}

/// Follows what the font says: outlines filled with colours, in layers.
struct Brush<'a> {
    face: &'a rustybuzz::Face<'a>,
    layers: Vec<(Pixmap, BlendMode)>,
    outline: Option<Arc<Path>>,
    at: Transform,
    before: Vec<Transform>,
    clips: Vec<Option<Arc<Path>>>,
}

impl Brush<'_> {
    /// What all outlines leave free, but not the one that is filled now:
    /// its edge would be thinned out twice.
    fn mask(&self, filled: &Arc<Path>, size: [u32; 2]) -> Option<Mask> {
        let mut mask: Option<Mask> = None;
        for c in self.clips.iter().flatten().filter(|c| !Arc::ptr_eq(c, filled)) {
            match &mut mask {
                Some(m) => m.intersect_path(c, FillRule::Winding, true, Transform::identity()),
                None => {
                    let mut m = Mask::new(size[0], size[1])?;
                    m.fill_path(c, FillRule::Winding, true, Transform::identity());
                    mask = Some(m);
                }
            }
        }
        mask
    }
}

impl<'a> Painter<'a> for Brush<'a> {
    fn outline_glyph(&mut self, glyph: GlyphId) {
        let mut pen = Pen(PathBuilder::new());
        self.outline = self
            .face
            .outline_glyph(glyph, &mut pen)
            .and_then(|_| pen.0.finish())
            .and_then(|p| p.transform(self.at))
            .map(Arc::new);
    }

    fn paint(&mut self, fill: Fill<'a>) {
        let Some(path) = self.outline.clone() else { return };
        let Some(shader) = shader(&fill, self.at) else { return };
        let Some(size) = self.layers.last().map(|(p, _)| [p.width(), p.height()]) else { return };
        let mask = self.mask(&path, size);
        let paint = Paint { shader, anti_alias: true, ..Paint::default() };
        if let Some((p, _)) = self.layers.last_mut() {
            p.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), mask.as_ref());
        }
    }

    fn push_clip(&mut self) {
        self.clips.push(self.outline.clone());
    }

    /// Only says how large it is.
    fn push_clip_box(&mut self, _: ClipBox) {
        self.clips.push(None);
    }

    fn pop_clip(&mut self) {
        self.clips.pop();
    }

    fn push_layer(&mut self, mode: CompositeMode) {
        let Some((p, _)) = self.layers.last() else { return };
        if let Some(new) = Pixmap::new(p.width(), p.height()) {
            self.layers.push((new, blend(mode)));
        }
    }

    fn pop_layer(&mut self) {
        if self.layers.len() < 2 {
            return;
        }
        if let (Some((top, mode)), Some((under, _))) = (self.layers.pop(), self.layers.last_mut()) {
            let paint = PixmapPaint { blend_mode: mode, ..Default::default() };
            under.draw_pixmap(0, 0, top.as_ref(), &paint, Transform::identity(), None);
        }
    }

    fn push_transform(&mut self, t: Move) {
        self.before.push(self.at);
        self.at = self.at.pre_concat(Transform::from_row(t.a, t.b, t.c, t.d, t.e, t.f));
    }

    fn pop_transform(&mut self) {
        if let Some(t) = self.before.pop() {
            self.at = t;
        }
    }
}

struct Pen(PathBuilder);

impl OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.0.quad_to(a, b, x, y);
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.0.cubic_to(a, b, c, d, x, y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

fn shader(fill: &Fill<'_>, at: Transform) -> Option<Shader<'static>> {
    let p = Point::from_xy;
    match fill {
        Fill::Solid(c) => Some(Shader::SolidColor(colour(*c))),
        Fill::LinearGradient(g) => {
            // The third point turns the stripes: they run along the line to it.
            let (dx, dy) = (g.x1 - g.x0, g.y1 - g.y0);
            let (nx, ny) = (g.y2 - g.y0, g.x0 - g.x2);
            let long = nx * nx + ny * ny;
            let far = if long > 0.0 { (dx * nx + dy * ny) / long } else { 0.0 };
            let (ex, ey) = if long > 0.0 { (nx * far, ny * far) } else { (dx, dy) };
            let (stops, from, to) = stops(g.stops(0, &[]), |t| t);
            let on = |t: f32| p(g.x0 + ex * t, g.y0 + ey * t);
            LinearGradient::new(on(from), on(to), stops, spread(g.extend), at)
        }
        Fill::RadialGradient(g) => {
            // Ours always begins with a point, theirs may begin with a ring.
            let r = |t: f32| g.r0 + (g.r1 - g.r0) * t;
            let ring = (g.r0.max(0.0) / g.r1.max(1e-3)).min(0.99);
            let (stops, from, to) = stops(g.stops(0, &[]), |t| ring + (1.0 - ring) * t);
            let last = r(to);
            if last <= 0.0 {
                return None;
            }
            let on = |t: f32| p(g.x0 + (g.x1 - g.x0) * t, g.y0 + (g.y1 - g.y0) * t);
            RadialGradient::new(on(from), on(to), last, stops, spread(g.extend), at)
        }
        Fill::SweepGradient(g) => {
            let all: Vec<_> = g.stops(0, &[]).collect();
            all.get(all.len() / 2).map(|s| Shader::SolidColor(colour(s.color)))
        }
    }
}

fn colour(c: RgbaColor) -> Color {
    Color::from_rgba8(c.red, c.green, c.blue, c.alpha)
}

/// The stops from 0 to 1, put where `place` says, and where the first and
/// the last of them really are.
fn stops(
    all: GradientStopsIter<'_, '_>,
    place: impl Fn(f32) -> f32,
) -> (Vec<GradientStop>, f32, f32) {
    let mut all: Vec<_> = all.collect();
    all.sort_by(|a, b| a.stop_offset.total_cmp(&b.stop_offset));
    let from = all.first().map_or(0.0, |s| s.stop_offset);
    let to = all.last().map_or(1.0, |s| s.stop_offset).max(from + 1e-4);
    let one = |t: f32| place((t - from) / (to - from));
    (all.iter().map(|s| GradientStop::new(one(s.stop_offset), colour(s.color))).collect(), from, to)
}

fn spread(e: GradientExtend) -> SpreadMode {
    match e {
        GradientExtend::Pad => SpreadMode::Pad,
        GradientExtend::Repeat => SpreadMode::Repeat,
        GradientExtend::Reflect => SpreadMode::Reflect,
    }
}

fn blend(m: CompositeMode) -> BlendMode {
    match m {
        CompositeMode::Clear => BlendMode::Clear,
        CompositeMode::Source => BlendMode::Source,
        CompositeMode::Destination => BlendMode::Destination,
        CompositeMode::SourceOver => BlendMode::SourceOver,
        CompositeMode::DestinationOver => BlendMode::DestinationOver,
        CompositeMode::SourceIn => BlendMode::SourceIn,
        CompositeMode::DestinationIn => BlendMode::DestinationIn,
        CompositeMode::SourceOut => BlendMode::SourceOut,
        CompositeMode::DestinationOut => BlendMode::DestinationOut,
        CompositeMode::SourceAtop => BlendMode::SourceAtop,
        CompositeMode::DestinationAtop => BlendMode::DestinationAtop,
        CompositeMode::Xor => BlendMode::Xor,
        CompositeMode::Plus => BlendMode::Plus,
        CompositeMode::Screen => BlendMode::Screen,
        CompositeMode::Overlay => BlendMode::Overlay,
        CompositeMode::Darken => BlendMode::Darken,
        CompositeMode::Lighten => BlendMode::Lighten,
        CompositeMode::ColorDodge => BlendMode::ColorDodge,
        CompositeMode::ColorBurn => BlendMode::ColorBurn,
        CompositeMode::HardLight => BlendMode::HardLight,
        CompositeMode::SoftLight => BlendMode::SoftLight,
        CompositeMode::Difference => BlendMode::Difference,
        CompositeMode::Exclusion => BlendMode::Exclusion,
        CompositeMode::Multiply => BlendMode::Multiply,
        CompositeMode::Hue => BlendMode::Hue,
        CompositeMode::Saturation => BlendMode::Saturation,
        CompositeMode::Color => BlendMode::Color,
        CompositeMode::Luminosity => BlendMode::Luminosity,
    }
}
