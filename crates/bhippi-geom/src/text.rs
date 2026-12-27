//! Text as a solid (task G3.6): the outlines of a TrueType font, read here
//! (tables `head`, `maxp`, `hhea`, `hmtx`, `cmap`, `loca`, `glyf`), filled
//! with their holes and given a depth. Letters that overlap become one
//! solid. The font's bytes come from the caller; a damaged font is refused
//! or gives odd outlines, never a panic.
//!
//! Not here: fonts with PostScript outlines (`CFF`), kerning and the shaping
//! scripts such as Arabic need; letters are set by their own widths.

use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::Vec2;
use manifold_rust::manifold::Manifold;
use manifold_rust::types::Error;

use crate::boolean::from_manifold;
use crate::curve::CurveError;
use crate::mesh::Mesh;

/// A glyph holds at most this many points, parts included.
const MAX_POINTS: usize = 100_000;
/// Text holds at most this many letters.
const MAX_LETTERS: usize = 10_000;

fn err(code: &'static str, message: impl Into<String>) -> CurveError {
    CurveError { code, message: message.into() }
}

/// How the text is made.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextStyle {
    /// The font's em in metres (capital letters are about 0.7 of it).
    pub size: f64,
    /// How thick the letters are: from z = 0 up to this.
    pub depth: f64,
    /// Straight pieces each curve of an outline is cut into.
    pub curve_steps: u32,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self { size: 1.0, depth: 0.1, curve_steps: 6 }
    }
}

/// A point of a glyph's outline, in font units, and whether it lies on the
/// curve or pulls at it.
#[derive(Clone, Copy)]
struct Point {
    x: f64,
    y: f64,
    on: bool,
}

/// A TrueType font in memory.
pub struct Font<'a> {
    data: &'a [u8],
    glyf: usize,
    loca: usize,
    hmtx: usize,
    /// The character map's table and its format (4 or 12).
    cmap: (usize, u16),
    long_loca: bool,
    glyphs: u16,
    widths: u16,
    units: f64,
    line: f64,
}

fn u8_at(d: &[u8], at: usize) -> Option<u8> {
    d.get(at).copied()
}
fn u16_at(d: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(d.get(at..at.checked_add(2)?)?.try_into().ok()?))
}
fn i16_at(d: &[u8], at: usize) -> Option<i16> {
    u16_at(d, at).map(|v| v as i16)
}
fn u32_at(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(d.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

impl<'a> Font<'a> {
    pub fn parse(data: &'a [u8]) -> Result<Self, CurveError> {
        match data.get(..4) {
            Some([0, 1, 0, 0] | b"true" | b"ttcf") => {}
            Some(b"OTTO") => {
                return Err(err(
                    "font_not_supported",
                    "This font has PostScript outlines; use a TrueType (.ttf) font.",
                ));
            }
            _ => return Err(err("bad_font", "This is not a TrueType font.")),
        }
        Self::read(data).ok_or_else(|| err("bad_font", "The font is cut off or damaged."))
    }

    fn read(data: &'a [u8]) -> Option<Self> {
        // A collection: its first font.
        let start = if data.starts_with(b"ttcf") { u32_at(data, 12)? as usize } else { 0 };
        let count = u16_at(data, start + 4)? as usize;
        let table = |tag: &[u8; 4]| {
            (0..count)
                .map(|i| start + 12 + i * 16)
                .find(|&at| data.get(at..at + 4).is_some_and(|t| t == tag))
                .and_then(|at| u32_at(data, at + 8))
                .map(|o| o as usize)
        };
        let (head, hhea, cmap) = (table(b"head")?, table(b"hhea")?, table(b"cmap")?);
        let units = f64::from(u16_at(data, head + 18)?);
        if units == 0.0 {
            return None;
        }
        // The fullest Unicode map: format 12 before format 4.
        let mut best: Option<(usize, u16)> = None;
        for i in 0..u16_at(data, cmap + 2)? as usize {
            let record = cmap + 4 + i * 8;
            let platform = u16_at(data, record)?;
            let encoding = u16_at(data, record + 2)?;
            let at = cmap + u32_at(data, record + 4)? as usize;
            let unicode = platform == 0 || (platform == 3 && matches!(encoding, 1 | 10));
            let Some(format) = u16_at(data, at) else { continue };
            if unicode && matches!(format, 4 | 12) && best.is_none_or(|(_, f)| format > f) {
                best = Some((at, format));
            }
        }
        let metric = |o: usize| i16_at(data, hhea + o).map(f64::from);
        Some(Self {
            data,
            glyf: table(b"glyf")?,
            loca: table(b"loca")?,
            hmtx: table(b"hmtx")?,
            cmap: best?,
            long_loca: i16_at(data, head + 50)? != 0,
            glyphs: u16_at(data, table(b"maxp")? + 4)?,
            widths: u16_at(data, hhea + 34)?,
            units,
            // Above the baseline, less below it, and the gap.
            line: metric(4)? - metric(6)? + metric(8)?,
        })
    }

    /// The glyph of a character (`None` when the font has none).
    fn glyph(&self, c: char) -> Option<u16> {
        let (d, (at, format), c) = (self.data, self.cmap, c as u32);
        let glyph = if format == 12 {
            let mut found = None;
            for i in 0..u32_at(d, at + 12)? as usize {
                let group = at + 16 + i * 12;
                let (first, last) = (u32_at(d, group)?, u32_at(d, group + 4)?);
                if first <= c && c <= last {
                    found = u32_at(d, group + 8)?.checked_add(c - first);
                    break;
                }
            }
            found?
        } else {
            let c = u16::try_from(c).ok()?;
            let seg = u16_at(d, at + 6)? as usize; // Twice the count of segments.
            let i =
                (0..seg / 2).find(|i| u16_at(d, at + 14 + i * 2).is_none_or(|last| last >= c))?;
            let first = u16_at(d, at + 16 + seg + i * 2)?;
            let delta = u16_at(d, at + 16 + seg * 2 + i * 2)?;
            let range_at = at + 16 + seg * 3 + i * 2;
            let range = u16_at(d, range_at)? as usize;
            if c < first {
                return None;
            }
            u32::from(if range == 0 {
                c.wrapping_add(delta)
            } else {
                match u16_at(d, range_at + range + (c - first) as usize * 2)? {
                    0 => 0,
                    g => g.wrapping_add(delta),
                }
            })
        };
        u16::try_from(glyph).ok().filter(|g| *g != 0 && *g < self.glyphs)
    }

    fn width(&self, glyph: u16) -> Option<f64> {
        let i = glyph.min(self.widths.checked_sub(1)?) as usize;
        u16_at(self.data, self.hmtx + i * 4).map(f64::from)
    }

    /// The outlines of a glyph, in font units. `left` counts the points
    /// that may still be read, so parts that name each other end.
    fn outlines(&self, glyph: u16, depth: u32, left: &mut usize) -> Option<Vec<Vec<Point>>> {
        let d = self.data;
        if glyph >= self.glyphs || depth > 6 {
            return None;
        }
        let place = |g: usize| {
            if self.long_loca {
                u32_at(d, self.loca + g * 4).map(|v| v as usize)
            } else {
                u16_at(d, self.loca + g * 2).map(|v| v as usize * 2)
            }
        };
        let (from, to) = (place(glyph as usize)?, place(glyph as usize + 1)?);
        if to <= from {
            return Some(Vec::new()); // A space.
        }
        let at = self.glyf + from;
        let contours = i16_at(d, at)?;
        if contours < 0 {
            return self.parts(at + 10, depth, left);
        }
        let contours = contours as usize;
        let ends: Vec<usize> = (0..contours)
            .map(|i| u16_at(d, at + 10 + i * 2).map(usize::from))
            .collect::<Option<_>>()?;
        let count = ends.last().map_or(0, |e| e + 1);
        *left = left.checked_sub(count)?;
        let hints = at + 10 + contours * 2;
        let mut at = hints + 2 + u16_at(d, hints)? as usize;
        let mut flags = Vec::with_capacity(count);
        while flags.len() < count {
            let flag = u8_at(d, at)?;
            at += 1;
            let mut times = 1;
            if flag & 8 != 0 {
                times += u8_at(d, at)? as usize;
                at += 1;
            }
            flags.extend(std::iter::repeat_n(flag, times.min(count - flags.len())));
        }
        // Each coordinate is a step from the last: one byte with its sign in
        // the flags, two bytes, or none when it stays the same.
        let mut axis = |short: u8, same: u8| -> Option<Vec<f64>> {
            let mut v = 0i32;
            let mut out = Vec::with_capacity(count);
            for f in &flags {
                if f & short != 0 {
                    let step = i32::from(u8_at(d, at)?);
                    at += 1;
                    v += if f & same != 0 { step } else { -step };
                } else if f & same == 0 {
                    v += i32::from(i16_at(d, at)?);
                    at += 2;
                }
                out.push(f64::from(v));
            }
            Some(out)
        };
        let xs = axis(2, 16)?;
        let ys = axis(4, 32)?;
        let mut first = 0;
        let mut out = Vec::with_capacity(contours);
        for end in ends {
            let range = first..end + 1;
            let (x, y, flag) = (xs.get(range.clone())?, ys.get(range.clone())?, flags.get(range)?);
            let contour = x.iter().zip(y).zip(flag);
            let contour = contour.map(|((x, y), f)| Point { x: *x, y: *y, on: f & 1 != 0 });
            out.push(contour.collect());
            first = end + 1;
        }
        Some(out)
    }

    /// A glyph made of other glyphs, each moved and scaled.
    fn parts(&self, mut at: usize, depth: u32, left: &mut usize) -> Option<Vec<Vec<Point>>> {
        let d = self.data;
        let mut out = Vec::new();
        loop {
            *left = left.checked_sub(1)?;
            let flags = u16_at(d, at)?;
            let glyph = u16_at(d, at + 2)?;
            at += 4;
            let (dx, dy);
            if flags & 1 != 0 {
                (dx, dy) = (i16_at(d, at)?, i16_at(d, at + 2)?);
                at += 4;
            } else {
                (dx, dy) = (i16::from(u8_at(d, at)? as i8), i16::from(u8_at(d, at + 1)? as i8));
                at += 2;
            }
            if flags & 2 == 0 {
                return None; // Placed by matching points: not read.
            }
            let mut number = || {
                let v = i16_at(d, at).map(|v| f64::from(v) / 16384.0);
                at += 2;
                v
            };
            let m = if flags & 8 != 0 {
                let s = number()?;
                [s, 0.0, 0.0, s]
            } else if flags & 0x40 != 0 {
                [number()?, 0.0, 0.0, number()?]
            } else if flags & 0x80 != 0 {
                [number()?, number()?, number()?, number()?]
            } else {
                [1.0, 0.0, 0.0, 1.0]
            };
            for mut contour in self.outlines(glyph, depth + 1, left)? {
                for p in &mut contour {
                    (p.x, p.y) = (
                        p.x * m[0] + p.y * m[2] + f64::from(dx),
                        p.x * m[1] + p.y * m[3] + f64::from(dy),
                    );
                }
                if m[0] * m[3] - m[1] * m[2] < 0.0 {
                    contour.reverse(); // Mirrored: filled parts stay filled.
                }
                out.push(contour);
            }
            if flags & 0x20 == 0 {
                return Some(out);
            }
        }
    }

    /// A letter flat, for a font size of 1: its closed outlines as straight
    /// pieces (y up from the baseline, holes the other way round) and how far
    /// right the next letter starts. `None` when the font has none.
    pub fn letter(&self, c: char, steps: u32) -> Option<(Vec<Vec<[f64; 2]>>, f64)> {
        let glyph = self.glyph(c)?;
        let outlines = self.outlines(glyph, 0, &mut MAX_POINTS.clone())?;
        let flat = |c: Vec<Point>| {
            flatten(&c, steps.clamp(1, 64)).into_iter().map(|p| p.map(|v| v / self.units)).collect()
        };
        Some((outlines.into_iter().map(flat).collect(), self.width(glyph)? / self.units))
    }

    /// The text's outlines in font units, the first line's baseline at
    /// y = 0: filled parts counter-clockwise, holes clockwise.
    fn layout(&self, text: &str, steps: u32) -> Result<Vec<Vec<Vec2>>, CurveError> {
        if text.chars().count() > MAX_LETTERS {
            return Err(err("text_too_long", format!("At most {MAX_LETTERS} letters.")));
        }
        let damaged = |c: char| err("bad_font", format!("The font's `{c}` cannot be read."));
        let (mut x, mut y) = (0.0, 0.0);
        let mut out = Vec::new();
        for c in text.chars() {
            if c == '\n' {
                (x, y) = (0.0, y - self.line);
                continue;
            }
            if c == '\r' {
                continue;
            }
            let glyph = self
                .glyph(c)
                .ok_or_else(|| err("missing_letter", format!("The font has no `{c}`.")))?;
            let outlines =
                self.outlines(glyph, 0, &mut MAX_POINTS.clone()).ok_or_else(|| damaged(c))?;
            for contour in outlines {
                let mut line = flatten(&contour, steps);
                line.reverse();
                if line.len() >= 3 {
                    out.push(line.into_iter().map(|p| Vec2::new(p[0] + x, p[1] + y)).collect());
                }
            }
            x += self.width(glyph).ok_or_else(|| damaged(c))?;
        }
        Ok(out)
    }
}

/// An outline of lines and quadratic curves as straight pieces. Between two
/// pulling points lies a point on the curve that the font leaves out.
fn flatten(contour: &[Point], steps: u32) -> Vec<[f64; 2]> {
    let n = contour.len();
    let mut full = Vec::with_capacity(n * 2);
    for (i, &p) in contour.iter().enumerate() {
        full.push(p);
        let next = contour[(i + 1) % n];
        if !p.on && !next.on {
            full.push(Point { x: (p.x + next.x) / 2.0, y: (p.y + next.y) / 2.0, on: true });
        }
    }
    let Some(start) = full.iter().position(|p| p.on) else { return Vec::new() };
    full.rotate_left(start);
    let m = full.len();
    let mut out = Vec::new();
    for i in 0..m {
        let p = full[i];
        if p.on {
            out.push([p.x, p.y]);
            continue;
        }
        let (a, b) = (full[i - 1], full[(i + 1) % m]);
        for k in 1..steps {
            let t = f64::from(k) / f64::from(steps);
            let s = 1.0 - t;
            out.push([
                a.x * s * s + p.x * 2.0 * s * t + b.x * t * t,
                a.y * s * s + p.y * 2.0 * s * t + b.y * t * t,
            ]);
        }
    }
    out
}

/// The text as a closed solid: it reads along X with Y up, the first
/// line's baseline at y = 0, from z = 0 to the style's depth. Letters are
/// separate parts unless they overlap.
pub fn text_mesh(font: &Font, text: &str, style: &TextStyle) -> Result<Mesh, CurveError> {
    let positive = |v: f64| v.is_finite() && v > 0.0;
    if !positive(style.size) || !positive(style.depth) || !(1..=64).contains(&style.curve_steps) {
        return Err(err("bad_value", "Size and depth must be above 0, curve_steps 1 to 64."));
    }
    // Filling works on a fixed grid, so it is done in font units.
    let filled = CrossSection::new(font.layout(text, style.curve_steps)?).to_polygons();
    if filled.is_empty() {
        return Err(err("nothing_to_draw", "The text has no visible letters."));
    }
    let scale = style.size / font.units;
    let solid = Manifold::extrude(&filled, style.depth / scale, 0, 0.0, Vec2::new(1.0, 1.0));
    if solid.status() != Error::NoError {
        return Err(err("text_failed", format!("The outlines gave {:?}.", solid.status())));
    }
    from_manifold(&solid, scale).map_err(|e| err(e.code(), e.to_string()))
}
