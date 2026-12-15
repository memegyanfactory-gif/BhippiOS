//! Curves (task G3.6): poly and cubic Bezier curves, and the solids made
//! from them: sweep (a profile along a path, rotation-minimising frames),
//! loft (through rings), revolve (a profile round the Z axis). Caps are
//! filled by [`fill_polygon`]. Every result goes through the kernel, and a
//! closed result is turned so its faces point outwards. Text is in
//! [`crate::text`].

use crate::mesh::Mesh;
pub use crate::polys::fill_polygon;
use crate::polys::{Polys, V3, add, cross, dot, length, lerp, normalize, scale, sub};

/// Why a curve or a solid from it could not be made.
#[derive(Debug, Clone, PartialEq)]
pub struct CurveError {
    pub code: &'static str,
    pub message: String,
}

fn err<T>(code: &'static str, message: impl Into<String>) -> Result<T, CurveError> {
    Err(CurveError { code, message: message.into() })
}

/// One piece of a curve, from the end of the previous one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Segment {
    Line { to: V3 },
    Cubic { c1: V3, c2: V3, to: V3 },
}

impl Segment {
    fn end(&self) -> V3 {
        match *self {
            Segment::Line { to } | Segment::Cubic { to, .. } => to,
        }
    }
}

/// A chain of segments; `closed` joins the end back to the start with a line.
#[derive(Debug, Clone, PartialEq)]
pub struct Curve {
    pub start: V3,
    pub segments: Vec<Segment>,
    pub closed: bool,
}

impl Curve {
    /// A polyline through the points.
    pub fn poly(points: &[V3], closed: bool) -> Self {
        Self {
            start: points.first().copied().unwrap_or([0.0; 3]),
            segments: points.iter().skip(1).map(|&to| Segment::Line { to }).collect(),
            closed,
        }
    }

    fn segment_start(&self, i: usize) -> V3 {
        if i == 0 { self.start } else { self.segments[i - 1].end() }
    }

    /// The point at `t` in `[0, segments]`: the whole part picks the
    /// segment, the fraction the place on it.
    pub fn point(&self, t: f64) -> V3 {
        if self.segments.is_empty() {
            return self.start;
        }
        let i = (t.floor().max(0.0) as usize).min(self.segments.len() - 1);
        let u = (t - i as f64).clamp(0.0, 1.0);
        let p0 = self.segment_start(i);
        match self.segments[i] {
            Segment::Line { to } => lerp(p0, to, u),
            Segment::Cubic { c1, c2, to } => {
                let v = 1.0 - u;
                add(
                    add(scale(p0, v * v * v), scale(c1, 3.0 * v * v * u)),
                    add(scale(c2, 3.0 * v * u * u), scale(to, u * u * u)),
                )
            }
        }
    }

    /// The unit direction at `t`.
    pub fn tangent(&self, t: f64) -> V3 {
        if self.segments.is_empty() {
            return [0.0; 3];
        }
        let i = (t.floor().max(0.0) as usize).min(self.segments.len() - 1);
        let u = (t - i as f64).clamp(0.0, 1.0);
        let p0 = self.segment_start(i);
        let d = match self.segments[i] {
            Segment::Line { to } => sub(to, p0),
            Segment::Cubic { c1, c2, to } => {
                let v = 1.0 - u;
                let d = add(
                    add(scale(sub(c1, p0), 3.0 * v * v), scale(sub(c2, c1), 6.0 * v * u)),
                    scale(sub(to, c2), 3.0 * u * u),
                );
                // At a cusp where a control point sits on its end point.
                if length(d) < 1e-12 { sub(to, p0) } else { d }
            }
        };
        normalize(d)
    }

    /// A polyline: line segments as they are, each cubic cut into `steps`
    /// pieces. A closed curve does not repeat its first point.
    pub fn sample(&self, steps: u32) -> Vec<V3> {
        let steps = steps.max(1);
        let mut out = vec![self.start];
        for (i, s) in self.segments.iter().enumerate() {
            match s {
                Segment::Line { to } => out.push(*to),
                Segment::Cubic { .. } => {
                    for k in 1..=steps {
                        out.push(self.point(i as f64 + k as f64 / steps as f64));
                    }
                }
            }
        }
        if self.closed && out.len() > 1 && length(sub(out[0], out[out.len() - 1])) < 1e-12 {
            out.pop();
        }
        out
    }
}

/// Profiles: closed 2D outlines, counter-clockwise.
pub mod profile {
    use std::f64::consts::TAU;

    pub fn circle(radius: f64, segments: u32) -> Vec<[f64; 2]> {
        (0..segments)
            .map(|i| {
                let t = TAU * i as f64 / segments as f64;
                [radius * t.cos(), radius * t.sin()]
            })
            .collect()
    }

    pub fn rect(width: f64, height: f64) -> Vec<[f64; 2]> {
        let (w, h) = (width / 2.0, height / 2.0);
        vec![[-w, -h], [w, -h], [w, h], [-w, h]]
    }
}

fn finish(mut p: Polys, closed: bool) -> Result<Mesh, CurveError> {
    if closed && p.volume() < 0.0 {
        p.flip();
    }
    p.to_mesh().map_err(|e| CurveError { code: e.code(), message: e.to_string() })
}

/// Rings of the same size joined in order; `caps` fills the first and last
/// ring, `wrap` joins the last ring back to the first (a ring of rings).
fn join_rings(rings: &[Vec<V3>], caps: bool, wrap: bool) -> Result<Mesh, CurveError> {
    let Some(first) = rings.first() else {
        return err("too_few_rings", "Give at least two rings.");
    };
    let n = first.len();
    if n < 3 || rings.len() < 2 {
        return err("too_few_rings", "Give at least two rings of at least 3 points.");
    }
    if rings.iter().any(|r| r.len() != n) {
        return err("ring_sizes_differ", "Every ring needs the same number of points.");
    }
    let mut p = Polys::new();
    for r in rings {
        for &q in r {
            p.add_point(q);
        }
    }
    let at = |r: usize, j: usize| (r * n + j % n) as u32;
    let count = if wrap { rings.len() } else { rings.len() - 1 };
    for r in 0..count {
        let r1 = (r + 1) % rings.len();
        for j in 0..n {
            p.faces.push(vec![at(r, j), at(r, j + 1), at(r1, j + 1), at(r1, j)]);
        }
    }
    if caps && !wrap {
        let last = rings.len() - 1;
        let start: Vec<u32> = (0..n).rev().map(|j| at(0, j)).collect();
        let end: Vec<u32> = (0..n).map(|j| at(last, j)).collect();
        let (a, b) = (fill_polygon(&p.points, &start), fill_polygon(&p.points, &end));
        p.faces.extend(a);
        p.faces.extend(b);
    }
    finish(p, caps || wrap)
}

/// A solid through rings of points (each the same count, in matching
/// order).
pub fn loft(rings: &[Vec<V3>], caps: bool) -> Result<Mesh, CurveError> {
    join_rings(rings, caps, false)
}

/// How far a ring is stretched at most across a sharp bend.
const MITRE_LIMIT: f64 = 4.0;

/// The rings of a profile carried along a path. Frames are rotation-
/// minimising (double reflection, Wang et al. 2008), so the profile does not
/// twist; at a bend the ring is stretched across it (a mitre), so the sides
/// keep their thickness. On a closed path the twist left after one round is
/// spread over all of it.
fn sweep_rings(
    profile: &[[f64; 2]],
    path: &[V3],
    closed: bool,
) -> Result<Vec<Vec<V3>>, CurveError> {
    if path.iter().flatten().chain(profile.iter().flatten()).any(|c| !c.is_finite()) {
        return err("bad_value", "Every coordinate must be a finite number.");
    }
    let mut pts: Vec<V3> = Vec::with_capacity(path.len());
    for &q in path {
        if pts.last().is_none_or(|l| length(sub(q, *l)) > 1e-12) {
            pts.push(q);
        }
    }
    if closed && pts.len() > 1 && length(sub(pts[0], pts[pts.len() - 1])) <= 1e-12 {
        pts.pop();
    }
    let n = pts.len();
    if n < if closed { 3 } else { 2 } {
        return err("path_too_short", "A path needs at least two different points (three closed).");
    }
    // Directions into and out of each point.
    let dirs: Vec<(V3, V3)> = (0..n)
        .map(|i| {
            let out = normalize(sub(pts[(i + 1) % n], pts[i]));
            let into = normalize(sub(pts[i], pts[(i + n - 1) % n]));
            match (closed, i) {
                (false, 0) => (out, out),
                (false, i) if i == n - 1 => (into, into),
                _ => (into, out),
            }
        })
        .collect();
    let tangents: Vec<V3> = dirs.iter().map(|(a, b)| normalize(add(*a, *b))).collect();
    if let Some(i) = (0..n).find(|&i| dot(tangents[i], dirs[i].1) < 1e-3) {
        return err("path_folds_back", format!("The path turns straight back at point {i}."));
    }
    let step = |i: usize, j: usize, r: V3| {
        let v1 = sub(pts[j], pts[i]);
        let c1 = dot(v1, v1);
        let rl = sub(r, scale(v1, 2.0 * dot(v1, r) / c1));
        let tl = sub(tangents[i], scale(v1, 2.0 * dot(v1, tangents[i]) / c1));
        let v2 = sub(tangents[j], tl);
        let c2 = dot(v2, v2);
        if c2 > 1e-24 { sub(rl, scale(v2, 2.0 * dot(v2, rl) / c2)) } else { rl }
    };
    let helper = if tangents[0][2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let mut side = vec![normalize(cross(helper, tangents[0]))];
    for i in 1..n {
        side.push(step(i - 1, i, side[i - 1]));
    }
    let twist = if closed {
        let back = step(n - 1, 0, side[n - 1]);
        dot(cross(back, side[0]), tangents[0]).atan2(dot(back, side[0]))
    } else {
        0.0
    };
    Ok((0..n)
        .map(|i| {
            let (t, r) = (tangents[i], side[i]);
            let s = cross(t, r);
            let (sin, cos) = (twist * i as f64 / n as f64).sin_cos();
            let (r, s) = (add(scale(r, cos), scale(s, sin)), add(scale(s, cos), scale(r, -sin)));
            let bend = normalize(sub(dirs[i].1, dirs[i].0));
            let stretch = (1.0 / dot(t, dirs[i].1)).min(MITRE_LIMIT) - 1.0;
            profile
                .iter()
                .map(|q| {
                    let o = add(scale(r, q[0]), scale(s, q[1]));
                    add(pts[i], add(o, scale(bend, dot(o, bend) * stretch)))
                })
                .collect()
        })
        .collect())
}

/// The profile (closed, 2D) carried along an open path.
pub fn sweep(profile: &[[f64; 2]], path: &[V3], caps: bool) -> Result<Mesh, CurveError> {
    join_rings(&sweep_rings(profile, path, false)?, caps, false)
}

/// The profile carried along a closed path, back to where it starts.
pub fn sweep_closed(profile: &[[f64; 2]], path: &[V3]) -> Result<Mesh, CurveError> {
    join_rings(&sweep_rings(profile, path, true)?, false, true)
}

/// The profile `(radius, z)` turned round the Z axis by `angle` radians in
/// `segments` steps. Points with radius 0 lie on the axis and are shared.
/// A full turn of a profile whose ends lie on the axis (or of a `closed`
/// profile) is closed; a part turn gets caps when the profile is closed or
/// both its ends lie on the axis.
pub fn revolve(
    profile: &[[f64; 2]],
    angle: f64,
    segments: u32,
    closed: bool,
) -> Result<Mesh, CurveError> {
    let n = profile.len();
    if n < 2 || segments < 3 {
        return err("bad_revolve", "Give at least 2 profile points and 3 segments.");
    }
    if !(angle.is_finite() && angle != 0.0 && angle.abs() <= std::f64::consts::TAU + 1e-9)
        || profile.iter().flatten().any(|c| !c.is_finite())
    {
        return err("bad_revolve", "The angle must be a part of one turn, and not 0.");
    }
    if profile.iter().any(|q| q[0] < -1e-12) {
        return err("bad_revolve", "Profile radii must not be negative.");
    }
    let full = (angle.abs() - std::f64::consts::TAU).abs() < 1e-9;
    let cols = if full { segments } else { segments + 1 };
    let on_axis = |i: usize| profile[i][0].abs() < 1e-12;
    let mut p = Polys::new();
    let mut index = vec![vec![0u32; cols as usize]; n];
    for (i, q) in profile.iter().enumerate() {
        if on_axis(i) {
            let id = p.add_point([0.0, 0.0, q[1]]);
            index[i].iter_mut().for_each(|x| *x = id);
            continue;
        }
        for k in 0..cols {
            let a = angle * k as f64 / segments as f64;
            index[i][k as usize] = p.add_point([q[0] * a.cos(), q[0] * a.sin(), q[1]]);
        }
    }
    let edges = if closed { n } else { n - 1 };
    for i in 0..edges {
        let i1 = (i + 1) % n;
        for k in 0..segments as usize {
            let k1 = (k + 1) % cols as usize;
            let mut f = vec![index[i][k], index[i][k1], index[i1][k1], index[i1][k]];
            f.dedup();
            if f.first() == f.last() {
                f.pop();
            }
            if f.len() >= 3 {
                p.faces.push(f);
            }
        }
    }
    let ends_on_axis = on_axis(0) && on_axis(n - 1);
    let solid = closed || ends_on_axis;
    if !full && solid {
        let outline = |k: usize| {
            let mut o: Vec<u32> = (0..n).map(|i| index[i][k]).collect();
            o.dedup();
            if o.first() == o.last() {
                o.pop();
            }
            o
        };
        let start = outline(0);
        let mut end = outline(segments as usize);
        end.reverse();
        let (a, b) = (fill_polygon(&p.points, &start), fill_polygon(&p.points, &end));
        p.faces.extend(a);
        p.faces.extend(b);
    }
    finish(p, solid)
}
