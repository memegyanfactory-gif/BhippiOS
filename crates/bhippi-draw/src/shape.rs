//! Vector shapes: a path with a fill and an outline. The same shape is
//! drawn smooth at any size, or with hard edges for pixel pictures, and
//! written as SVG.
//!
//! Curves are cut into short straight lines before they are filled
//! ([`flat`]): the fill below rounds a curve by up to a pixel, which made
//! circles lopsided (media tools plan §1.6).

use bhippi_geom::CommandError;
use std::collections::BTreeMap;
use std::sync::Mutex;

use bhippi_geom::text::Font;
use std::borrow::Cow;
use std::sync::Arc;

use tiny_skia::{
    BlendMode, Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint, Path,
    PathBuilder, PathSegment, Pixmap, Point, Shader, SpreadMode, Stroke, Transform,
};

use crate::args::{error, hex_of};
use crate::pen;
use crate::pic::{Colour, Pic};

#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub path: Path,
    pub fill: Option<Fill>,
    /// Colour and width.
    pub stroke: Option<(Colour, f32)>,
    /// The widths of a pen line from its start to its end, in widths of the
    /// stroke.
    pub pen: Option<Arc<[f32]>>,
    /// Seen only on what is painted under it in its layer.
    pub inside: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fill {
    pub color: Colour,
    /// Fades to this colour, in this direction (degrees, 0 right, 90 down).
    pub to: Option<(Colour, f32)>,
    /// Where the fade starts and ends, once the shape was turned or moved:
    /// the shading goes along with it.
    pub ends: Option<[[f32; 2]; 2]>,
}

impl Fill {
    pub fn plain(color: Colour) -> Self {
        Self { color, to: None, ends: None }
    }

    pub(crate) fn ends(&self, path: &Path) -> Option<(Point, Point)> {
        let (_, angle) = self.to?;
        let p = |v: [f32; 2]| Point::from_xy(v[0], v[1]);
        Some(self.ends.map_or_else(|| ends(path, angle), |[a, b]| (p(a), p(b))))
    }
}

fn colour(c: Colour) -> Color {
    Color::from_rgba8(c[0], c[1], c[2], c[3])
}

/// The ends of a fade across a box.
fn ends(path: &Path, angle: f32) -> (Point, Point) {
    let b = path.bounds();
    let (s, c) = angle.to_radians().sin_cos();
    let (mx, my) = ((b.left() + b.right()) / 2.0, (b.top() + b.bottom()) / 2.0);
    let half = (b.width() * c.abs() + b.height() * s.abs()) / 2.0;
    (Point::from_xy(mx - c * half, my - s * half), Point::from_xy(mx + c * half, my + s * half))
}

/// The furthest a straight piece may lie from its curve, in pixels.
const FLAT: f32 = 0.01;

/// The path with every curve as straight pieces, at most [`FLAT`] pixels off
/// when it is drawn at `scale`.
pub fn flat(path: &Path, scale: f32) -> Path {
    let pieces = |bend: f32| ((bend * scale / FLAT).sqrt().ceil() as usize).clamp(1, 512);
    let mix =
        |a: Point, b: Point, t: f32| Point::from_xy(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
    // How far the middle point stands off the line between the others.
    let off = |a: Point, b: Point, c: Point| (a.x - 2.0 * b.x + c.x).hypot(a.y - 2.0 * b.y + c.y);
    let (mut b, mut at, mut start) = (PathBuilder::new(), Point::zero(), Point::zero());
    for s in path.segments() {
        match s {
            PathSegment::MoveTo(p) => {
                b.move_to(p.x, p.y);
                (at, start) = (p, p);
            }
            PathSegment::LineTo(p) => {
                b.line_to(p.x, p.y);
                at = p;
            }
            PathSegment::QuadTo(q, p) => {
                let n = pieces(off(at, q, p) / 4.0);
                for i in 1..n {
                    let t = i as f32 / n as f32;
                    let on = mix(mix(at, q, t), mix(q, p, t), t);
                    b.line_to(on.x, on.y);
                }
                b.line_to(p.x, p.y);
                at = p;
            }
            PathSegment::CubicTo(q, r, p) => {
                let n = pieces(off(at, q, r).max(off(q, r, p)) * 0.75);
                for i in 1..n {
                    let t = i as f32 / n as f32;
                    let (u, v, w) = (mix(at, q, t), mix(q, r, t), mix(r, p, t));
                    let on = mix(mix(u, v, t), mix(v, w, t), t);
                    b.line_to(on.x, on.y);
                }
                b.line_to(p.x, p.y);
                at = p;
            }
            PathSegment::Close => {
                b.close();
                at = start;
            }
        }
    }
    b.finish().unwrap_or_else(|| path.clone())
}

/// A path as rows of points, each with whether it comes back to its start.
pub fn rows(path: &Path) -> Vec<(Vec<[f32; 2]>, bool)> {
    rows_at(path, 1.0)
}

/// The same, as fine as it needs to be when it is drawn at `scale`.
pub fn rows_at(path: &Path, scale: f32) -> Vec<(Vec<[f32; 2]>, bool)> {
    let mut out: Vec<(Vec<[f32; 2]>, bool)> = Vec::new();
    for s in flat(path, scale).segments() {
        match s {
            PathSegment::MoveTo(p) => out.push((vec![[p.x, p.y]], false)),
            PathSegment::Close => out.iter_mut().last().into_iter().for_each(|r| r.1 = true),
            PathSegment::LineTo(p) | PathSegment::QuadTo(_, p) | PathSegment::CubicTo(_, _, p) => {
                out.iter_mut().last().into_iter().for_each(|r| r.0.push([p.x, p.y]));
            }
        }
    }
    out.retain(|r| r.0.len() > 1);
    out
}

/// The band a line of this width covers, as a shape; round ends and corners.
pub fn band(path: &Path, width: f32, scale: f32) -> Option<Path> {
    // The stroker is asked for more detail than it needs, for the same
    // reason as [`flat`].
    path.stroke(&round(width), scale.max(0.01) * 8.0).map(|p| flat(&p, scale))
}

fn round(width: f32) -> Stroke {
    Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() }
}

/// Draws a shape with soft edges on a picture; the colour `none` rubs out.
pub fn brush(p: &mut Pic, shape: &Shape) {
    let one = |fill, stroke| Shape { fill, stroke, inside: false, ..shape.clone() };
    let ink = [0, 0, 0, 255];
    let fill = shape.fill.map(|f| {
        let rubs = f.color[3] == 0 && f.to.is_none_or(|(c, _)| c[3] == 0);
        (one(Some(if rubs { Fill::plain(ink) } else { f }), None), rubs)
    });
    let line = shape.stroke.map(|(c, w)| {
        let rubs = c[3] == 0;
        (one(None, Some((if rubs { ink } else { c }, w))), rubs)
    });
    for (one, rubs) in [fill, line].into_iter().flatten() {
        let [l, t, r, b] = one.reach(1.0);
        let at = [l.floor().max(0.0) as i32, t.floor().max(0.0) as i32];
        let end = [r.ceil().min(p.w as f32) as i32, b.ceil().min(p.h as f32) as i32];
        if end[0] <= at[0] || end[1] <= at[1] {
            continue;
        }
        let size = [(end[0] - at[0]) as usize, (end[1] - at[1]) as usize];
        let drawn = draw_on([&one].into_iter(), at, size, 1.0, true);
        if !rubs {
            let lay = if shape.inside { Pic::lay_inside } else { Pic::lay };
            lay(p, &drawn, at, 1.0, crate::pic::Blend::Normal);
            continue;
        }
        for (i, d) in drawn.px.iter().enumerate().filter(|(_, d)| d[3] > 0) {
            let (x, y) = (at[0] + (i % size[0]) as i32, at[1] + (i / size[0]) as i32);
            if let Some([r, g, b, a]) = p.get(x, y) {
                let left = (u32::from(a) * u32::from(255 - d[3]) + 127) / 255;
                p.set(x, y, if left == 0 { [0; 4] } else { [r, g, b, left as u8] });
            }
        }
    }
}

/// The pixels of a line one pixel wide along a path, on a picture of this
/// size: each touches the next, and none is there only to make a corner.
pub fn thin(path: &Path, size: [usize; 2]) -> Vec<[i32; 2]> {
    let (mut out, mut run) = (Vec::new(), Vec::<[i32; 2]>::new());
    let mut end = |run: &mut Vec<[i32; 2]>| {
        let mut i = 1;
        while i + 1 < run.len() {
            let ([a, b], [c, d]) = (run[i - 1], run[i + 1]);
            if (a - c).abs() == 1 && (b - d).abs() == 1 {
                run.remove(i);
            }
            i += 1;
        }
        out.append(run);
    };
    let (mut at, mut start) = (Point::zero(), Point::zero());
    for s in flat(path, 1.0).segments() {
        let to = match s {
            PathSegment::MoveTo(p) => {
                end(&mut run);
                (at, start) = (p, p);
                continue;
            }
            PathSegment::LineTo(p) => p,
            _ => start,
        };
        if let Some([p, q]) = clipped(at, to, size) {
            let n = ((q.x - p.x).abs().max((q.y - p.y).abs()) * 4.0).ceil().max(1.0) as usize;
            for i in 0..=n {
                let t = i as f32 / n as f32;
                let cell = [p.x + (q.x - p.x) * t, p.y + (q.y - p.y) * t].map(|v| v.floor() as i32);
                match run.last() {
                    Some(l) if *l == cell => {}
                    // It left the picture and came back elsewhere.
                    Some(l) if (l[0] - cell[0]).abs() > 1 || (l[1] - cell[1]).abs() > 1 => {
                        end(&mut run);
                        run.push(cell);
                    }
                    _ => run.push(cell),
                }
            }
        }
        at = to;
    }
    end(&mut run);
    out
}

/// The part of a line on a picture of this size, and a little round it.
fn clipped(a: Point, b: Point, size: [usize; 2]) -> Option<[Point; 2]> {
    let (mut from, mut to) = (0f32, 1f32);
    for (p, d, far) in [(a.x, b.x - a.x, size[0]), (a.y, b.y - a.y, size[1])] {
        let (lo, hi) = (-2.0, far as f32 + 2.0);
        if d == 0.0 {
            if p < lo || p > hi {
                return None;
            }
            continue;
        }
        let (t0, t1) = ((lo - p) / d, (hi - p) / d);
        (from, to) = (from.max(t0.min(t1)), to.min(t0.max(t1)));
    }
    let at = |t: f32| Point::from_xy(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
    (from <= to).then(|| [at(from), at(to)])
}

/// The pixels whose middle lies inside a path, for a picture of `w` by `h`
/// pixels with its top left corner at `at`. An edge that runs through the
/// middle of a pixel takes it, on both sides alike, except where it is
/// upright: a box of 3 pixels stays 3 pixels wide.
pub fn inside(path: &Path, at: [i32; 2], [w, h]: [usize; 2]) -> Vec<bool> {
    let mut out = vec![false; w * h];
    let mut edges: Vec<([f64; 2], [f64; 2])> = Vec::new();
    let to = |p: Point| [f64::from(p.x) - f64::from(at[0]), f64::from(p.y) - f64::from(at[1])];
    let (mut on, mut start) = ([0.0; 2], [0.0; 2]);
    let mut join = |a: [f64; 2], b: [f64; 2]| {
        if a[1] != b[1] {
            edges.push((a, b));
        }
    };
    for s in flat(path, 1.0).segments() {
        match s {
            PathSegment::MoveTo(p) => {
                join(on, start);
                (on, start) = (to(p), to(p));
            }
            PathSegment::LineTo(p) => {
                join(on, to(p));
                on = to(p);
            }
            _ => {
                join(on, start);
                on = start;
            }
        }
    }
    join(on, start);
    // Where the edges cross the middle line of each row.
    let mut rows: Vec<Vec<(f64, i32, bool)>> = vec![Vec::new(); h];
    for (a, b) in &edges {
        let (top, low, way) = if a[1] < b[1] { (a, b, 1) } else { (b, a, -1) };
        let first = (top[1] - 0.5).ceil().max(0.0) as usize;
        let last = ((low[1] - 0.5).ceil().max(0.0) as usize).min(h);
        for (y, row) in rows.iter_mut().enumerate().take(last).skip(first) {
            let t = (y as f64 + 0.5 - top[1]) / (low[1] - top[1]);
            row.push((top[0] + (low[0] - top[0]) * t, way, a[0] == b[0]));
        }
    }
    const TIE: f64 = 1e-3;
    for (y, mut row) in rows.into_iter().enumerate() {
        row.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut turns, mut from) = (0, 0.0);
        for (x, way, upright) in row {
            if turns == 0 {
                from = x;
            }
            turns += way;
            if turns == 0 {
                let reach = if upright { -TIE } else { TIE };
                let first = (from - 0.5 - TIE).ceil().max(0.0) as usize;
                let last = (x - 0.5 + reach).floor();
                if last >= first as f64 {
                    out[y * w + first.min(w)..y * w + (last as usize + 1).clamp(first.min(w), w)]
                        .fill(true);
                }
            }
        }
    }
    out
}

impl Shape {
    pub fn new(path: Path, fill: Option<Fill>, stroke: Option<(Colour, f32)>) -> Self {
        Self { path, fill, stroke, pen: None, inside: false }
    }

    /// The widths of its pen line, in pixels.
    pub fn widths(&self) -> Option<Vec<f32>> {
        let (_, width) = self.stroke?;
        self.pen.as_ref().map(|p| p.iter().map(|w| w * width).collect())
    }

    /// The widest place of its line.
    pub fn widest(&self) -> f32 {
        let all = self.widths();
        let one = self.stroke.map_or(0.0, |(_, w)| w);
        all.map_or(one, |w| w.into_iter().fold(0.0, f32::max))
    }

    /// The path to be filled where its line changes its width.
    fn inked(&self, scale: f32) -> Option<Path> {
        pen::ink(&self.path, &self.widths()?, scale)
    }

    /// Draws it, `scale` times its size, on a picture whose top left corner
    /// is the pixel `at` of the whole one.
    pub fn draw(&self, to: &mut Pixmap, at: [i32; 2], scale: f32, smooth: bool) {
        let t = Transform::from_row(scale, 0.0, 0.0, scale, -at[0] as f32, -at[1] as f32);
        let blend_mode = if self.inside { BlendMode::SourceAtop } else { BlendMode::SourceOver };
        if let Some(f) = self.fill {
            let shader =
                f.to.and_then(|(c, _)| {
                    let (a, b) = f.ends(&self.path)?;
                    let stops = vec![
                        GradientStop::new(0.0, colour(f.color)),
                        GradientStop::new(1.0, colour(c)),
                    ];
                    LinearGradient::new(a, b, stops, SpreadMode::Pad, Transform::identity())
                })
                .unwrap_or(Shader::SolidColor(colour(f.color)));
            let paint = Paint { shader, anti_alias: smooth, blend_mode, ..Paint::default() };
            to.fill_path(&flat(&self.path, scale), &paint, FillRule::Winding, t, None);
        }
        if let Some((c, width)) = self.stroke {
            let paint = Paint {
                shader: Shader::SolidColor(colour(c)),
                anti_alias: smooth,
                blend_mode,
                ..Paint::default()
            };
            let thick = || (width * scale > 1.0).then(|| band(&self.path, width, scale)).flatten();
            // A line thinner than a pixel is drawn as a paler one.
            match if self.pen.is_some() { self.inked(scale) } else { thick() } {
                Some(b) => to.fill_path(&b, &paint, FillRule::Winding, t, None),
                None => to.stroke_path(&flat(&self.path, scale), &paint, &round(width), t, None),
            }
        }
    }

    /// The shape moved, turned, scaled or mirrored, with its line and fade.
    pub fn changed(&self, t: Transform) -> Option<Shape> {
        let mut fill = self.fill;
        if let Some(f) = &mut fill
            && let Some((a, b)) = f.ends(&self.path)
        {
            let put = |p: Point| [t.sx * p.x + t.kx * p.y + t.tx, t.ky * p.x + t.sy * p.y + t.ty];
            f.ends = Some([put(a), put(b)]);
        }
        let times = (t.sx * t.sy - t.kx * t.ky).abs().sqrt();
        let times = if (times - 1.0).abs() < 1e-4 { 1.0 } else { times };
        let stroke = self.stroke.map(|(c, w)| (c, w * times));
        Some(Shape { path: self.path.clone().transform(t)?, fill, stroke, ..self.clone() })
    }

    /// The pixels it can touch when drawn at `scale`: left, top, right, bottom.
    pub fn reach(&self, scale: f32) -> [f32; 4] {
        let b = self.path.bounds();
        let more = self.widest() / 2.0 * scale + 2.0;
        [
            b.left() * scale - more,
            b.top() * scale - more,
            b.right() * scale + more,
            b.bottom() * scale + more,
        ]
    }

    pub fn recolour(&mut self, from: Colour, to: Colour) {
        let swap = |c: &mut Colour| {
            if *c == from {
                *c = to;
            }
        };
        if let Some(f) = &mut self.fill {
            swap(&mut f.color);
            if let Some((c, _)) = &mut f.to {
                swap(c);
            }
        }
        if let Some((c, _)) = &mut self.stroke {
            swap(c);
        }
    }

    /// The shape as SVG; `id` names its gradient.
    pub fn svg(&self, id: &str) -> String {
        let paint = |c: Colour| {
            format!(
                "{}\" {{}}-opacity=\"{:.3}",
                hex_of([c[0], c[1], c[2], 255]),
                f32::from(c[3]) / 255.0
            )
        };
        let mut out = String::new();
        let fill = match self.fill {
            None => "fill=\"none\"".to_string(),
            Some(Fill { color, to: None, .. }) => {
                format!("fill=\"{}\"", paint(color).replace("{}", "fill"))
            }
            Some(fade @ Fill { color, to: Some((c, angle)), .. }) => {
                let (a, b) = fade.ends(&self.path).unwrap_or_else(|| ends(&self.path, angle));
                let stop = |at: u8, c: Colour| {
                    format!(
                        "<stop offset=\"{at}\" stop-color=\"{}\" stop-opacity=\"{:.3}\"/>",
                        hex_of([c[0], c[1], c[2], 255]),
                        f32::from(c[3]) / 255.0
                    )
                };
                out.push_str(&format!(
                    "<linearGradient id=\"{id}\" gradientUnits=\"userSpaceOnUse\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\">{}{}</linearGradient>",
                    a.x, a.y, b.x, b.y, stop(0, color), stop(1, c)
                ));
                format!("fill=\"url(#{id})\"")
            }
        };
        let line = self.inked(4.0).map_or(Cow::Borrowed(&self.path), Cow::Owned);
        let pen = matches!(line, Cow::Owned(_));
        if self.fill.is_some() || !pen {
            out.push_str(&format!("<path d=\"{}\" {fill}", data(&self.path)));
        }
        match self.stroke {
            // What a pen line covers is an inside of its own.
            Some((c, _)) if pen => {
                if self.fill.is_some() {
                    out.push_str("/>\n");
                }
                let ink = paint(c).replace("{}", "fill");
                out.push_str(&format!("<path d=\"{}\" fill=\"{ink}\"", data(&line)));
            }
            Some((c, w)) => out.push_str(&format!(
                " stroke=\"{}\" stroke-width=\"{w}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"",
                paint(c).replace("{}", "stroke")
            )),
            None => {}
        }
        out.push_str("/>\n");
        out
    }
}

/// A path as SVG path data.
fn data(p: &Path) -> String {
    let mut out = String::new();
    for s in p.segments() {
        out.push_str(&match s {
            PathSegment::MoveTo(a) => format!("M{} {}", a.x, a.y),
            PathSegment::LineTo(a) => format!("L{} {}", a.x, a.y),
            PathSegment::QuadTo(a, b) => format!("Q{} {} {} {}", a.x, a.y, b.x, b.y),
            PathSegment::CubicTo(a, b, c) => {
                format!("C{} {} {} {} {} {}", a.x, a.y, b.x, b.y, c.x, c.y)
            }
            PathSegment::Close => "Z".into(),
        });
    }
    out
}

/// Draws shapes one over the other; `size` is the picture's size in pixels.
pub fn draw_all<'a>(
    shapes: impl Iterator<Item = &'a Shape>,
    size: [usize; 2],
    scale: f32,
    smooth: bool,
) -> Pic {
    draw_on(shapes, [0; 2], size, scale, smooth)
}

/// The same for a part of the picture, with its top left corner at `at`.
pub fn draw_on<'a>(
    shapes: impl Iterator<Item = &'a Shape>,
    at: [i32; 2],
    size: [usize; 2],
    scale: f32,
    smooth: bool,
) -> Pic {
    let mut out = Pic::new(size[0], size[1]);
    let Some(mut map) = Pixmap::new(size[0] as u32, size[1] as u32) else { return out };
    for s in shapes {
        s.draw(&mut map, at, scale, smooth);
    }
    for (o, p) in out.px.iter_mut().zip(map.pixels()) {
        let c = p.demultiply();
        *o = [c.red(), c.green(), c.blue(), c.alpha()];
    }
    out
}

pub fn polygon(points: &[[f32; 2]], closed: bool) -> Option<Path> {
    let mut b = PathBuilder::new();
    for (i, p) in points.iter().enumerate() {
        if i == 0 { b.move_to(p[0], p[1]) } else { b.line_to(p[0], p[1]) }
    }
    if closed {
        b.close();
    }
    b.finish()
}

/// Goes along an ellipse from the angle `a` for `sweep` more, both in
/// degrees (0 right, 90 down): pieces of at most 45°, each less than 0.00001
/// of the radius off.
fn along(b: &mut PathBuilder, c: [f32; 2], r: [f32; 2], tilt: f32, a: f32, sweep: f32) {
    let n = (sweep.abs() / 45.0 - 1e-4).ceil().max(1.0);
    let step = f64::from(sweep / n).to_radians();
    let out = 4.0 / 3.0 * (step / 4.0).tan();
    let (ts, tc) = f64::from(tilt).to_radians().sin_cos();
    let at = |x: f64, y: f64| {
        let (x, y) = (x * f64::from(r[0]), y * f64::from(r[1]));
        [(f64::from(c[0]) + x * tc - y * ts) as f32, (f64::from(c[1]) + x * ts + y * tc) as f32]
    };
    for i in 0..n as usize {
        let (s0, c0) = (f64::from(a).to_radians() + step * i as f64).sin_cos();
        let (s1, c1) = (f64::from(a).to_radians() + step * (i + 1) as f64).sin_cos();
        let (p, q) = (at(c0 - out * s0, s0 + out * c0), at(c1 + out * s1, s1 - out * c1));
        let to = at(c1, s1);
        b.cubic_to(p[0], p[1], q[0], q[1], to[0], to[1]);
    }
}

pub fn rounded_box(at: [f32; 2], size: [f32; 2], radius: f32) -> Option<Path> {
    let ([x, y], [w, h]) = (at, size);
    let r = radius.clamp(0.0, w.min(h) / 2.0);
    if r == 0.0 {
        return polygon(&[[x, y], [x + w, y], [x + w, y + h], [x, y + h]], true);
    }
    let mut b = PathBuilder::new();
    b.move_to(x + r, y);
    b.line_to(x + w - r, y);
    along(&mut b, [x + w - r, y + r], [r; 2], 0.0, -90.0, 90.0);
    b.line_to(x + w, y + h - r);
    along(&mut b, [x + w - r, y + h - r], [r; 2], 0.0, 0.0, 90.0);
    b.line_to(x + r, y + h);
    along(&mut b, [x + r, y + h - r], [r; 2], 0.0, 90.0, 90.0);
    b.line_to(x, y + r);
    along(&mut b, [x + r, y + r], [r; 2], 0.0, 180.0, 90.0);
    b.close();
    b.finish()
}

pub fn ellipse(c: [f32; 2], r: [f32; 2]) -> Option<Path> {
    let mut b = PathBuilder::new();
    b.move_to(c[0] + r[0], c[1]);
    along(&mut b, c, r, 0.0, 0.0, 360.0);
    b.close();
    b.finish()
}

/// A part of a circle from one angle to the other (degrees, 0 right, 90
/// down). `pie` closes it through the middle.
pub fn arc(c: [f32; 2], r: f32, start: f32, end: f32, pie: bool) -> Option<Path> {
    if (end - start).abs() >= 360.0 {
        return ellipse(c, [r; 2]);
    }
    let (s, k) = start.to_radians().sin_cos();
    let mut b = PathBuilder::new();
    if pie {
        b.move_to(c[0], c[1]);
        b.line_to(c[0] + r * k, c[1] + r * s);
    } else {
        b.move_to(c[0] + r * k, c[1] + r * s);
    }
    along(&mut b, c, [r; 2], 0.0, start, end - start);
    if pie {
        b.close();
    }
    b.finish()
}

/// A smooth curve through every point. Points of a circle give that circle;
/// beside a short piece a long one stays calm instead of swinging out.
pub fn curve(points: &[[f32; 2]], closed: bool) -> Option<Path> {
    let mut p: Vec<[f32; 2]> = points.to_vec();
    p.dedup();
    if closed && p.len() > 1 && p.first() == p.last() {
        p.pop();
    }
    let n = p.len();
    if n < 3 {
        return polygon(&p, false);
    }
    // The pieces between the points: how long, and which way.
    let count = if closed { n } else { n - 1 };
    let pieces: Vec<(f32, [f32; 2])> = (0..count)
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % n]);
            let long = (b[0] - a[0]).hypot(b[1] - a[1]);
            (long, [(b[0] - a[0]) / long, (b[1] - a[1]) / long])
        })
        .collect();
    let unit = |v: [f32; 2]| {
        let long = v[0].hypot(v[1]);
        // Where the line turns straight back it has a corner.
        if long < 1e-3 { [0.0; 2] } else { [v[0] / long, v[1] / long] }
    };
    // The way the curve goes at each point: between its two pieces.
    let mut way = vec![[0f32; 2]; n];
    for i in 0..n {
        if closed || (1..n - 1).contains(&i) {
            let ((_, a), (_, b)) = (pieces[(i + count - 1) % count], pieces[i]);
            way[i] = unit([a[0] + b[0], a[1] + b[1]]);
        }
    }
    if !closed {
        // The first and the last piece are arcs: as steep at both ends.
        let mirrored = |c: [f32; 2], t: [f32; 2]| {
            let k = 2.0 * (c[0] * t[0] + c[1] * t[1]);
            [k * c[0] - t[0], k * c[1] - t[1]]
        };
        way[0] = mirrored(pieces[0].1, way[1]);
        way[n - 1] = mirrored(pieces[n - 2].1, way[n - 2]);
    }
    // How far a control point lies from its point: right for an arc, less
    // beside a much shorter piece.
    let reach = |i: usize, t: [f32; 2], beside: Option<f32>| {
        let (long, c) = pieces[i];
        let cos = (c[0] * t[0] + c[1] * t[1]).clamp(0.0, 1.0);
        let calm = beside.map_or(1.0, |o| 2.0 * o.sqrt() / (o.sqrt() + long.sqrt())).min(1.0);
        long / 3.0 * calm * 2.0 / (1.0 + cos)
    };
    let mut b = PathBuilder::new();
    b.move_to(p[0][0], p[0][1]);
    for i in 0..count {
        let k = (i + 1) % n;
        let before = (closed || i > 0).then(|| pieces[(i + count - 1) % count].0);
        let after = (closed || i + 1 < count).then(|| pieces[(i + 1) % count].0);
        let (r, q) = (reach(i, way[i], before), reach(i, way[k], after));
        b.cubic_to(
            p[i][0] + way[i][0] * r,
            p[i][1] + way[i][1] * r,
            p[k][0] - way[k][0] * q,
            p[k][1] - way[k][1] * q,
            p[k][0],
            p[k][1],
        );
    }
    if closed {
        b.close();
    }
    b.finish()
}

/// A shape with equal sides, or a star when `inner` is given: `n` points on
/// a circle, the first at `angle` (degrees, -90 is up).
pub fn star(c: [f32; 2], r: f32, inner: Option<f32>, n: usize, angle: f32) -> Option<Path> {
    let on = |r: f32, a: f32| {
        let (s, k) = a.to_radians().sin_cos();
        [c[0] + r * k, c[1] + r * s]
    };
    let step = 360.0 / n as f32;
    let points: Vec<[f32; 2]> = (0..n)
        .flat_map(|i| {
            let a = angle + step * i as f32;
            [Some(on(r, a)), inner.map(|r| on(r, a + step / 2.0))].into_iter().flatten()
        })
        .collect();
    polygon(&points, true)
}

/// The app's own font (Inter, OFL), for text in pictures.
pub static INTER: &[u8] = include_bytes!("../../bhippi-engine/assets/fonts/Inter-Regular.ttf");

type Letter = (Vec<Vec<[f32; 2]>>, f32);

/// The outlines of a letter for a size of 1, y down from the baseline, and
/// its width. Letters the font has not are an empty box.
fn letter(c: char) -> Letter {
    static KEPT: Mutex<BTreeMap<char, Letter>> = Mutex::new(BTreeMap::new());
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(l) = kept.get(&c) {
        return l.clone();
    }
    let read = |c| Font::parse(INTER).ok().and_then(|f| f.letter(c, 6));
    let down = |line: Vec<[f64; 2]>| line.into_iter().map(|[x, y]| [x as f32, -y as f32]).collect();
    let l = read(c).or_else(|| read('\u{25a1}')).map_or((Vec::new(), 0.5), |(lines, wide)| {
        (lines.into_iter().map(down).collect(), wide as f32)
    });
    if kept.len() < 2000 {
        kept.insert(c, l.clone());
    }
    l
}

/// How wide a line of text is.
pub fn text_width(text: &str, size: f32) -> f32 {
    text.chars().map(|c| letter(c).1).sum::<f32>() * size
}

/// Text as a shape: `at` is the start of its baseline. New lines go below.
pub fn text(at: [f32; 2], text: &str, size: f32) -> Option<Path> {
    let mut b = PathBuilder::new();
    for (row, line) in text.lines().enumerate() {
        let (mut x, y) = (at[0], at[1] + row as f32 * size * 1.25);
        for c in line.chars() {
            let (outlines, wide) = letter(c);
            for o in outlines.iter().filter(|o| o.len() > 2) {
                for (i, p) in o.iter().enumerate() {
                    let (px, py) = (x + p[0] * size, y + p[1] * size);
                    if i == 0 { b.move_to(px, py) } else { b.line_to(px, py) }
                }
                b.close();
            }
            x += wide * size;
        }
    }
    b.finish()
}

/// An SVG arc from one point to another (SVG 1.1, implementation notes F.6).
fn svg_arc(b: &mut PathBuilder, from: [f32; 2], v: [f32; 7], to: [f32; 2]) {
    let (mut rx, mut ry) = (f64::from(v[0].abs()), f64::from(v[1].abs()));
    if rx < 1e-6 || ry < 1e-6 || from == to {
        return b.line_to(to[0], to[1]);
    }
    let (s, c) = f64::from(v[2]).to_radians().sin_cos();
    let half = |k: usize| (f64::from(from[k]) - f64::from(to[k])) / 2.0;
    let (x, y) = (c * half(0) + s * half(1), c * half(1) - s * half(0));
    let long = (x / rx).powi(2) + (y / ry).powi(2);
    if long > 1.0 {
        (rx, ry) = (rx * long.sqrt(), ry * long.sqrt());
    }
    let (a, d) = ((rx * ry).powi(2), (rx * y).powi(2) + (ry * x).powi(2));
    let k = ((a - d) / d).max(0.0).sqrt() * if (v[3] != 0.0) == (v[4] != 0.0) { -1.0 } else { 1.0 };
    let (cx, cy) = (k * rx * y / ry, -k * ry * x / rx);
    let mid = |k: usize| (f64::from(from[k]) + f64::from(to[k])) / 2.0;
    let middle = [(c * cx - s * cy + mid(0)) as f32, (s * cx + c * cy + mid(1)) as f32];
    let start = ((y - cy) / ry).atan2((x - cx) / rx).to_degrees();
    let mut sweep = ((-y - cy) / ry).atan2((-x - cx) / rx).to_degrees() - start;
    if v[4] != 0.0 && sweep < 0.0 {
        sweep += 360.0;
    } else if v[4] == 0.0 && sweep > 0.0 {
        sweep -= 360.0;
    }
    along(b, middle, [rx as f32, ry as f32], v[2], start as f32, sweep as f32);
}

/// The numbers and letters of SVG path data: `M1-2.5.5` is M, 1, -2.5, .5.
fn tokens(d: &str) -> Option<Vec<Result<char, f32>>> {
    let c: Vec<char> = d.chars().collect();
    let (mut out, mut i) = (Vec::new(), 0);
    // Numbers since the last A: its fourth and fifth are flags, which may
    // stand without a space (`a1 1 0 01 2 2`).
    let mut arc: Option<usize> = None;
    while i < c.len() {
        if c[i].is_whitespace() || c[i] == ',' {
            i += 1;
            continue;
        }
        if c[i].is_ascii_alphabetic() {
            out.push(Ok(c[i]));
            arc = matches!(c[i], 'A' | 'a').then_some(0);
            i += 1;
            continue;
        }
        if let Some(n) = &mut arc {
            *n += 1;
            if matches!(*n % 7, 4 | 5) && matches!(c[i], '0' | '1') {
                out.push(Err(if c[i] == '1' { 1.0 } else { 0.0 }));
                i += 1;
                continue;
            }
        }
        let (start, mut dot, mut power) = (i, false, false);
        while i < c.len() {
            match c[i] {
                '0'..='9' => {}
                '.' if !dot && !power => dot = true,
                'e' | 'E' if !power => power = true,
                '-' | '+' if i == start || matches!(c[i - 1], 'e' | 'E') => {}
                _ => break,
            }
            i += 1;
        }
        let n: f32 = c[start..i].iter().collect::<String>().parse().ok()?;
        if !n.is_finite() || n.abs() > 100_000.0 {
            return None;
        }
        out.push(Err(n));
    }
    Some(out)
}

/// SVG path data as a path.
pub fn parse(d: &str, place: &str) -> Result<Path, CommandError> {
    let bad = |m: String| {
        error(
            "bad_path",
            place,
            m,
            "Use M, L, H, V, C, S, Q, T, A and Z, such as \"M 2 8 Q 8 0 14 8 Z\".",
        )
    };
    let all = tokens(d).ok_or_else(|| bad("A number in the path cannot be read.".into()))?;
    let mut b = PathBuilder::new();
    let (mut i, mut letter) = (0, None);
    let (mut at, mut start) = ([0f32; 2], [0f32; 2]);
    // The last control point, for S and T.
    let mut last: Option<(char, [f32; 2])> = None;
    while i < all.len() {
        match all[i] {
            Ok(c) => {
                letter = Some(c);
                i += 1;
            }
            // Numbers after Z belong to nothing.
            Err(_) if matches!(letter, None | Some('Z' | 'z')) => {
                return Err(bad("Numbers stand where a letter must be.".into()));
            }
            Err(_) => {}
        }
        let c = letter.unwrap_or('M');
        let up = c.to_ascii_uppercase();
        let n = match up {
            'M' | 'L' | 'T' => 2,
            'H' | 'V' => 1,
            'C' => 6,
            'S' | 'Q' => 4,
            'Z' => 0,
            'A' => 7,
            _ => return Err(bad(format!("`{c}` is not a path letter."))),
        };
        if up != 'M' && b.is_empty() {
            return Err(bad("A path starts with M.".into()));
        }
        let mut v = [0f32; 7];
        for (k, slot) in v.iter_mut().enumerate().take(n) {
            match all.get(i + k) {
                Some(Err(x)) => *slot = *x,
                _ => return Err(bad(format!("`{c}` needs {n} numbers."))),
            }
        }
        i += n;
        let base = if c.is_ascii_lowercase() { at } else { [0.0; 2] };
        let p = |k: usize| [v[k] + base[0], v[k + 1] + base[1]];
        let mirrored = |kinds: [char; 2], last: Option<(char, [f32; 2])>| match last {
            Some((k, q)) if kinds.contains(&k) => [2.0 * at[0] - q[0], 2.0 * at[1] - q[1]],
            _ => at,
        };
        let mut control = None;
        match up {
            'M' => {
                at = p(0);
                start = at;
                b.move_to(at[0], at[1]);
                // More pairs after M are lines.
                letter = Some(if c == 'M' { 'L' } else { 'l' });
            }
            'L' | 'H' | 'V' => {
                at = match up {
                    'H' => [v[0] + base[0], at[1]],
                    'V' => [at[0], v[0] + base[1]],
                    _ => p(0),
                };
                b.line_to(at[0], at[1]);
            }
            'C' | 'S' => {
                let (q1, q2, to) = if up == 'C' {
                    (p(0), p(2), p(4))
                } else {
                    (mirrored(['C', 'S'], last), p(0), p(2))
                };
                b.cubic_to(q1[0], q1[1], q2[0], q2[1], to[0], to[1]);
                control = Some((up, q2));
                at = to;
            }
            'Q' | 'T' => {
                let (q, to) =
                    if up == 'Q' { (p(0), p(2)) } else { (mirrored(['Q', 'T'], last), p(0)) };
                b.quad_to(q[0], q[1], to[0], to[1]);
                control = Some((up, q));
                at = to;
            }
            'A' => {
                let to = p(5);
                svg_arc(&mut b, at, v, to);
                at = to;
            }
            _ => {
                b.close();
                at = start;
            }
        }
        last = control;
    }
    b.finish().ok_or_else(|| bad("The path draws nothing.".into()))
}
