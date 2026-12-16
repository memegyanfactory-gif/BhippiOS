//! Vector shapes: a path with a fill and an outline. The same shape is
//! drawn smooth at any size, or with hard edges for pixel pictures, and
//! written as SVG.

use bhippi_geom::CommandError;
use tiny_skia::{
    Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint, Path, PathBuilder,
    PathSegment, Pixmap, Point, Shader, SpreadMode, Stroke, Transform,
};

use crate::args::{error, hex_of};
use crate::pic::{Colour, Pic};

#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub path: Path,
    pub fill: Option<Fill>,
    /// Colour and width.
    pub stroke: Option<(Colour, f32)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fill {
    pub color: Colour,
    /// Fades to this colour, in this direction (degrees, 0 right, 90 down).
    pub to: Option<(Colour, f32)>,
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

impl Shape {
    pub fn draw(&self, to: &mut Pixmap, scale: f32, smooth: bool) {
        let t = Transform::from_scale(scale, scale);
        if let Some(f) = self.fill {
            let shader =
                f.to.and_then(|(c, angle)| {
                    let (a, b) = ends(&self.path, angle);
                    let stops = vec![
                        GradientStop::new(0.0, colour(f.color)),
                        GradientStop::new(1.0, colour(c)),
                    ];
                    LinearGradient::new(a, b, stops, SpreadMode::Pad, Transform::identity())
                })
                .unwrap_or(Shader::SolidColor(colour(f.color)));
            let paint = Paint { shader, anti_alias: smooth, ..Paint::default() };
            to.fill_path(&self.path, &paint, FillRule::Winding, t, None);
        }
        if let Some((c, width)) = self.stroke {
            let paint = Paint {
                shader: Shader::SolidColor(colour(c)),
                anti_alias: smooth,
                ..Paint::default()
            };
            let stroke = Stroke {
                width,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Stroke::default()
            };
            to.stroke_path(&self.path, &paint, &stroke, t, None);
        }
    }

    pub fn changed(&self, t: Transform) -> Option<Shape> {
        Some(Shape { path: self.path.clone().transform(t)?, ..self.clone() })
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
            Some(Fill { color, to: None }) => {
                format!("fill=\"{}\"", paint(color).replace("{}", "fill"))
            }
            Some(Fill { color, to: Some((c, angle)) }) => {
                let (a, b) = ends(&self.path, angle);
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
        out.push_str(&format!("<path d=\"{}\" {fill}", data(&self.path)));
        if let Some((c, w)) = self.stroke {
            out.push_str(&format!(
                " stroke=\"{}\" stroke-width=\"{w}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"",
                paint(c).replace("{}", "stroke")
            ));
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
    let mut out = Pic::new(size[0], size[1]);
    let Some(mut map) = Pixmap::new(size[0] as u32, size[1] as u32) else { return out };
    for s in shapes {
        s.draw(&mut map, scale, smooth);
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

/// A quarter circle's control points lie this share of the radius out.
const ROUND: f32 = 0.552_284_8;

pub fn rounded_box(at: [f32; 2], size: [f32; 2], radius: f32) -> Option<Path> {
    let ([x, y], [w, h]) = (at, size);
    let r = radius.clamp(0.0, w.min(h) / 2.0);
    if r == 0.0 {
        return polygon(&[[x, y], [x + w, y], [x + w, y + h], [x, y + h]], true);
    }
    let k = r * (1.0 - ROUND);
    let mut b = PathBuilder::new();
    b.move_to(x + r, y);
    b.line_to(x + w - r, y);
    b.cubic_to(x + w - k, y, x + w, y + k, x + w, y + r);
    b.line_to(x + w, y + h - r);
    b.cubic_to(x + w, y + h - k, x + w - k, y + h, x + w - r, y + h);
    b.line_to(x + r, y + h);
    b.cubic_to(x + k, y + h, x, y + h - k, x, y + h - r);
    b.line_to(x, y + r);
    b.cubic_to(x, y + k, x + k, y, x + r, y);
    b.close();
    b.finish()
}

pub fn ellipse(c: [f32; 2], r: [f32; 2]) -> Option<Path> {
    let (kx, ky) = (r[0] * ROUND, r[1] * ROUND);
    let mut b = PathBuilder::new();
    b.move_to(c[0] + r[0], c[1]);
    b.cubic_to(c[0] + r[0], c[1] + ky, c[0] + kx, c[1] + r[1], c[0], c[1] + r[1]);
    b.cubic_to(c[0] - kx, c[1] + r[1], c[0] - r[0], c[1] + ky, c[0] - r[0], c[1]);
    b.cubic_to(c[0] - r[0], c[1] - ky, c[0] - kx, c[1] - r[1], c[0], c[1] - r[1]);
    b.cubic_to(c[0] + kx, c[1] - r[1], c[0] + r[0], c[1] - ky, c[0] + r[0], c[1]);
    b.close();
    b.finish()
}

/// The numbers and letters of SVG path data: `M1-2.5.5` is M, 1, -2.5, .5.
fn tokens(d: &str) -> Option<Vec<Result<char, f32>>> {
    let c: Vec<char> = d.chars().collect();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < c.len() {
        if c[i].is_whitespace() || c[i] == ',' {
            i += 1;
            continue;
        }
        if c[i].is_ascii_alphabetic() {
            out.push(Ok(c[i]));
            i += 1;
            continue;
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
            "Use M, L, H, V, C, S, Q, T and Z, such as \"M 2 8 Q 8 0 14 8 Z\".",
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
            'A' => return Err(bad("Arcs (A) are not read; use C, or `ellipse`.".into())),
            _ => return Err(bad(format!("`{c}` is not a path letter."))),
        };
        if up != 'M' && b.is_empty() {
            return Err(bad("A path starts with M.".into()));
        }
        let mut v = [0f32; 6];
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
            _ => {
                b.close();
                at = start;
            }
        }
        last = control;
    }
    b.finish().ok_or_else(|| bad("The path draws nothing.".into()))
}
