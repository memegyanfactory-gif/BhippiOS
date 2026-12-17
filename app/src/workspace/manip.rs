//! The manipulators (as in Maya): move with arrows and plane squares,
//! rotate with three rings, a view ring and a free ball, scale with cubes.
//! They keep their size on screen, turn yellow in use and light up under
//! the pointer. Used by the scene viewport and the model editor.
//!
//! Everything is in world metres and window pixels; nothing here knows
//! about scenes or meshes, so a drag is a pure function of where the
//! pointer went down and where it is.

use gpui::{Bounds, Hsla, PathBuilder, Pixels, Point, Window, hsla, point, px};

pub type V3 = [f32; 3];
pub type V2 = [f32; 2];

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn mul(a: V3, k: f32) -> V3 {
    a.map(|v| v * k)
}
pub fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub fn norm(a: V3) -> V3 {
    let len = dot(a, a).sqrt();
    if len < 1e-9 { [0.; 3] } else { mul(a, 1. / len) }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    Select,
    #[default]
    Move,
    Rotate,
    Scale,
}

/// What of a manipulator is under the pointer or held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Axis(usize),
    /// The square across this axis: the other two change.
    Plane(usize),
    /// Move in the view's plane; scale evenly.
    Centre,
    Ring(usize),
    /// The outer ring: turn as the screen turns.
    View,
    /// Between the rings: turn freely.
    Ball,
}

/// What a drag amounts to, in the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Move(V3),
    Turn { axis: V3, degrees: f32 },
    Scale(V3),
}

/// A camera and the part of the window its picture fills.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lens {
    pub right: V3,
    pub up: V3,
    pub forward: V3,
    pub position: V3,
    /// Metres from top to bottom in a flat view, 0 in perspective.
    pub ortho_height: f32,
    /// Vertical, in degrees.
    pub fov: f32,
    /// x, y, width, height in window pixels.
    pub rect: [f32; 4],
}

impl Lens {
    fn flat(&self) -> bool {
        self.ortho_height > 0.
    }

    /// Half the picture's height at distance 1.
    fn half(&self) -> f32 {
        (self.fov.clamp(1., 170.).to_radians() * 0.5).tan()
    }

    pub fn contains(&self, at: V2) -> bool {
        let [x, y, w, h] = self.rect;
        at[0] >= x && at[1] >= y && at[0] < x + w && at[1] < y + h
    }

    /// Where a point of the world shows; `None` behind the camera.
    pub fn project(&self, p: V3) -> Option<V2> {
        let v = sub(p, self.position);
        let (x, y, z) = (dot(v, self.right), dot(v, self.up), dot(v, self.forward));
        let [left, top, w, h] = self.rect;
        let k = if self.flat() {
            h / self.ortho_height
        } else if z > 1e-3 {
            h / (2. * self.half() * z)
        } else {
            return None;
        };
        Some([left + w / 2. + x * k, top + h / 2. - y * k])
    }

    /// The line of sight through a pixel: a point on it and its direction.
    pub fn ray(&self, at: V2) -> (V3, V3) {
        let [left, top, w, h] = self.rect;
        let (x, y) = (at[0] - left - w / 2., top + h / 2. - at[1]);
        if self.flat() {
            let k = self.ortho_height / h;
            let from = add(self.position, add(mul(self.right, x * k), mul(self.up, y * k)));
            return (from, self.forward);
        }
        let k = 2. * self.half() / h;
        let dir = add(self.forward, add(mul(self.right, x * k), mul(self.up, y * k)));
        (self.position, norm(dir))
    }

    /// Metres one pixel covers at a point.
    pub fn metre(&self, p: V3) -> f32 {
        let h = self.rect[3].max(1.);
        if self.flat() {
            self.ortho_height / h
        } else {
            let z = dot(sub(p, self.position), self.forward).max(1e-3);
            2. * self.half() * z / h
        }
    }

    /// From a point towards the eye.
    pub fn towards(&self, p: V3) -> V3 {
        if self.flat() { mul(self.forward, -1.) } else { norm(sub(self.position, p)) }
    }
}

/// Where a ray meets a plane; `None` when it runs along it or away.
pub fn meet((from, dir): (V3, V3), on: V3, normal: V3) -> Option<V3> {
    let d = dot(dir, normal);
    if d.abs() < 1e-4 {
        return None;
    }
    let t = dot(sub(on, from), normal) / d;
    (t > 0. && t < 1e6).then(|| add(from, mul(dir, t)))
}

/// What is held, and how far it was turned (from the angle where it was
/// taken), for the pie.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    pub part: Part,
    pub from: V2,
    pub degrees: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Manip {
    pub tool: Tool,
    /// The pivot.
    pub at: V3,
    /// Unit axes, as the orientation in use has them.
    pub axes: [V3; 3],
    /// Arrow length in pixels.
    pub size: f32,
    /// A flat game: only X and Y, turning about Z.
    pub flat: bool,
}

/// The arrows' length on screen at first.
pub const SIZE: f32 = 92.;
/// This near to a line takes it.
const NEAR: f32 = 8.;
const PLANE: (f32, f32) = (0.26, 0.46);
const VIEW_RING: f32 = 1.16;
const STEPS: usize = 64;

pub fn axis_colour(axis: usize) -> Hsla {
    [hsla(0.005, 0.82, 0.60, 1.), hsla(0.265, 0.68, 0.48, 1.), hsla(0.605, 0.90, 0.63, 1.)][axis]
}
fn active() -> Hsla {
    hsla(0.145, 1., 0.60, 1.)
}
fn view_colour() -> Hsla {
    hsla(0.52, 0.65, 0.68, 1.)
}

fn to_line(at: V2, a: V2, b: V2) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = dx * dx + dy * dy;
    let t = if len < 1e-6 { 0. } else { ((at[0] - a[0]) * dx + (at[1] - a[1]) * dy) / len };
    let t = t.clamp(0., 1.);
    (at[0] - a[0] - dx * t).hypot(at[1] - a[1] - dy * t)
}

fn inside(at: V2, corners: &[V2]) -> bool {
    let mut sign = 0.;
    for (i, a) in corners.iter().enumerate() {
        let b = corners[(i + 1) % corners.len()];
        let c = (b[0] - a[0]) * (at[1] - a[1]) - (b[1] - a[1]) * (at[0] - a[0]);
        if c * sign < 0. {
            return false;
        }
        if c != 0. {
            sign = c;
        }
    }
    true
}

/// The outline around a set of points.
fn hull(mut p: Vec<V2>) -> Vec<V2> {
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let half = |points: &mut dyn Iterator<Item = V2>| {
        let mut out: Vec<V2> = Vec::new();
        for c in points {
            while out.len() >= 2 {
                let (a, b) = (out[out.len() - 2], out[out.len() - 1]);
                if (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]) > 0. {
                    break;
                }
                out.pop();
            }
            out.push(c);
        }
        out.pop();
        out
    };
    let mut lower = half(&mut p.iter().copied());
    lower.extend(half(&mut p.iter().rev().copied()));
    lower
}

impl Manip {
    /// A pixel of the manipulator in metres.
    fn unit(&self, lens: &Lens) -> f32 {
        lens.metre(self.at)
    }

    /// An axis nearly along the sight cannot be dragged: it is left out.
    fn usable(&self, lens: &Lens, axis: usize) -> bool {
        !(self.flat && axis == 2) && dot(self.axes[axis], lens.towards(self.at)).abs() < 0.985
    }

    fn plane_usable(&self, lens: &Lens, axis: usize) -> bool {
        (!self.flat || axis == 2) && dot(self.axes[axis], lens.towards(self.at)).abs() > 0.17
    }

    fn ring_usable(&self, axis: usize) -> bool {
        !self.flat || axis == 2
    }

    fn tip(&self, lens: &Lens, axis: usize, part: f32) -> Option<V2> {
        lens.project(add(self.at, mul(self.axes[axis], self.size * part * self.unit(lens))))
    }

    fn square(&self, lens: &Lens, axis: usize) -> Option<[V2; 4]> {
        let k = self.size * self.unit(lens);
        let (u, v) = (self.axes[(axis + 1) % 3], self.axes[(axis + 2) % 3]);
        let at = |a: f32, b: f32| lens.project(add(self.at, add(mul(u, a * k), mul(v, b * k))));
        let (a, b) = PLANE;
        Some([at(a, a)?, at(b, a)?, at(b, b)?, at(a, b)?])
    }

    /// Two unit directions across an axis.
    fn across(axis: V3) -> (V3, V3) {
        let other = if axis[1].abs() < 0.9 { [0., 1., 0.] } else { [1., 0., 0.] };
        let u = norm(cross(axis, other));
        (u, cross(axis, u))
    }

    /// The points of a ring with whether each faces the eye.
    fn ring(&self, lens: &Lens, axis: usize) -> Vec<(V2, bool)> {
        let k = self.size * self.unit(lens);
        let (u, v) = Self::across(self.axes[axis]);
        let eye = lens.towards(self.at);
        let face_on = dot(self.axes[axis], eye).abs() > 0.97;
        (0..=STEPS)
            .filter_map(|i| {
                let (s, c) = (i as f32 / STEPS as f32 * std::f32::consts::TAU).sin_cos();
                let way = add(mul(u, c), mul(v, s));
                let p = lens.project(add(self.at, mul(way, k)))?;
                Some((p, face_on || dot(way, eye) > -0.02))
            })
            .collect()
    }

    pub fn hit(&self, lens: &Lens, at: V2) -> Option<Part> {
        if !lens.contains(at) {
            return None;
        }
        let middle = lens.project(self.at)?;
        let away = (at[0] - middle[0]).hypot(at[1] - middle[1]);
        if away > self.size * 1.6 {
            return None;
        }
        match self.tool {
            Tool::Select => None,
            Tool::Move | Tool::Scale => {
                if away < 9. {
                    return Some(Part::Centre);
                }
                let mut best: Option<(f32, Part)> = None;
                for axis in 0..3 {
                    if self.plane_usable(lens, axis)
                        && self.square(lens, axis).is_some_and(|q| inside(at, &q))
                    {
                        return Some(Part::Plane(axis));
                    }
                    if self.usable(lens, axis)
                        && let Some(end) = self.tip(lens, axis, 1.04)
                    {
                        let d = to_line(at, middle, end);
                        if d < NEAR && best.is_none_or(|b| d < b.0) {
                            best = Some((d, Part::Axis(axis)));
                        }
                    }
                }
                best.map(|b| b.1)
            }
            Tool::Rotate => {
                let mut best: Option<(f32, Part)> = None;
                for axis in (0..3).filter(|a| self.ring_usable(*a)) {
                    for pair in self.ring(lens, axis).windows(2) {
                        if pair[0].1 && pair[1].1 {
                            let d = to_line(at, pair[0].0, pair[1].0);
                            if d < NEAR && best.is_none_or(|b| d < b.0) {
                                best = Some((d, Part::Ring(axis)));
                            }
                        }
                    }
                }
                if let Some((_, part)) = best {
                    return Some(part);
                }
                if self.flat {
                    return None;
                }
                if (away - self.size * VIEW_RING).abs() < NEAR {
                    return Some(Part::View);
                }
                (away < self.size * 0.96).then_some(Part::Ball)
            }
        }
    }

    /// The change from dragging `part` from one pixel to another. `step`
    /// rounds it: metres, degrees or parts.
    pub fn drag(&self, lens: &Lens, part: Part, from: V2, to: V2, step: Option<f32>) -> Change {
        let round = |v: f32| step.filter(|s| *s > 0.).map_or(v, |s| (v / s).round() * s);
        let moved = [to[0] - from[0], to[1] - from[1]];
        match (self.tool, part) {
            (Tool::Scale, Part::Axis(axis)) => {
                let mut by = [1.; 3];
                let way = self.screen_way(lens, axis);
                by[axis] =
                    round(1. + (moved[0] * way[0] + moved[1] * way[1]) / self.size).max(0.01);
                Change::Scale(by)
            }
            (Tool::Scale, part) => {
                let k = round(((moved[0] - moved[1]) * 0.0085).exp()).max(0.01);
                let mut by = [k; 3];
                if let Part::Plane(axis) = part {
                    by[axis] = 1.;
                }
                Change::Scale(by)
            }
            (_, Part::Axis(axis)) => {
                let a = self.axes[axis];
                // Across the plane through the axis that faces the eye most.
                let eye = lens.towards(self.at);
                let normal = norm(sub(eye, mul(a, dot(eye, a))));
                let along =
                    |at| meet(lens.ray(at), self.at, normal).map(|p| dot(sub(p, self.at), a));
                let d = match (along(from), along(to)) {
                    (Some(x), Some(y)) => y - x,
                    _ => {
                        let way = self.screen_way(lens, axis);
                        (moved[0] * way[0] + moved[1] * way[1]) * self.unit(lens)
                    }
                };
                Change::Move(mul(a, round(d)))
            }
            (_, Part::Plane(axis)) => {
                let n = self.axes[axis];
                let on = |at| meet(lens.ray(at), self.at, n);
                let (Some(a), Some(b)) = (on(from), on(to)) else { return Change::Move([0.; 3]) };
                let d = sub(b, a);
                let mut out = [0.; 3];
                for k in [(axis + 1) % 3, (axis + 2) % 3] {
                    out = add(out, mul(self.axes[k], round(dot(d, self.axes[k]))));
                }
                Change::Move(out)
            }
            (_, Part::Centre) => {
                let k = self.unit(lens);
                let d = add(mul(lens.right, moved[0] * k), mul(lens.up, -moved[1] * k));
                let mut out = [0.; 3];
                for a in self.axes {
                    out = add(out, mul(a, round(dot(d, a))));
                }
                Change::Move(if step.is_some() { out } else { d })
            }
            (_, Part::Ring(axis)) => {
                let axis = self.axes[axis];
                Change::Turn { axis, degrees: round(self.turned(lens, axis, from, to)) }
            }
            (_, Part::View) => {
                let degrees = round(self.on_screen(lens, from, to));
                Change::Turn { axis: lens.towards(self.at), degrees }
            }
            (_, Part::Ball) => {
                // A full width of the ball is half a turn.
                let axis = add(mul(lens.right, moved[1]), mul(lens.up, moved[0]));
                let far = moved[0].hypot(moved[1]);
                Change::Turn { axis: norm(axis), degrees: round(far / self.size * 90.) }
            }
        }
    }

    /// The direction of an axis on screen.
    fn screen_way(&self, lens: &Lens, axis: usize) -> V2 {
        match (lens.project(self.at), self.tip(lens, axis, 1.)) {
            (Some(a), Some(b)) => {
                let d = [b[0] - a[0], b[1] - a[1]];
                let len = d[0].hypot(d[1]).max(1e-3);
                [d[0] / len, d[1] / len]
            }
            _ => [1., 0.],
        }
    }

    /// Degrees counter-clockwise on screen around the pivot.
    fn on_screen(&self, lens: &Lens, from: V2, to: V2) -> f32 {
        let Some(c) = lens.project(self.at) else { return 0. };
        let angle = |p: V2| (c[1] - p[1]).atan2(p[0] - c[0]);
        wrap((angle(to) - angle(from)).to_degrees())
    }

    /// Degrees about an axis, following the pointer round its ring. A ring
    /// seen from its edge follows the stroke along it instead.
    fn turned(&self, lens: &Lens, axis: V3, from: V2, to: V2) -> f32 {
        if dot(axis, lens.towards(self.at)).abs() > 0.22 {
            let (u, v) = Self::across(axis);
            let angle = |at: V2| {
                let d = sub(meet(lens.ray(at), self.at, axis)?, self.at);
                Some(dot(d, v).atan2(dot(d, u)))
            };
            if let (Some(a), Some(b)) = (angle(from), angle(to)) {
                return wrap((b - a).to_degrees());
            }
        }
        // The near side of the ring moves this way on screen.
        let way = norm(cross(axis, lens.towards(self.at)));
        let (x, y) = (dot(way, lens.right), -dot(way, lens.up));
        ((to[0] - from[0]) * x + (to[1] - from[1]) * y) / self.size * 57.296
    }

    // -------------------------------------------------------------- looks

    /// Draws it. `clip` is the view's part of the window.
    pub fn paint(
        &self,
        lens: &Lens,
        hover: Option<Part>,
        held: Option<Held>,
        clip: Bounds<Pixels>,
        window: &mut Window,
    ) {
        if self.tool == Tool::Select {
            return;
        }
        let Some(middle) = lens.project(self.at) else { return };
        window.with_content_mask(Some(gpui::ContentMask { bounds: clip }), |window| {
            let look = |part: Part, colour: Hsla| -> (Hsla, f32) {
                match held {
                    Some(h) if h.part == part => (active(), 3.),
                    Some(_) => (colour.opacity(0.32), 1.5),
                    None if hover == Some(part) => (active(), 3.),
                    None => (colour, 2.2),
                }
            };
            match self.tool {
                Tool::Select => {}
                Tool::Move | Tool::Scale => self.paint_axes(lens, middle, &look, window),
                Tool::Rotate => self.paint_rings(lens, middle, &look, held, window),
            }
        });
    }

    fn paint_axes(
        &self,
        lens: &Lens,
        middle: V2,
        look: &dyn Fn(Part, Hsla) -> (Hsla, f32),
        window: &mut Window,
    ) {
        for axis in 0..3 {
            if self.plane_usable(lens, axis)
                && let Some(q) = self.square(lens, axis)
            {
                let (c, _) = look(Part::Plane(axis), axis_colour(axis));
                fill(&q, c.opacity(c.a * 0.38), window);
                let mut edge = q.to_vec();
                edge.push(q[0]);
                stroke(&edge, 1.2, c, window);
            }
        }
        // The farthest first, so that the nearer arrow covers it.
        let eye = lens.towards(self.at);
        let mut order = [0, 1, 2];
        order.sort_by(|a, b| dot(self.axes[*a], eye).total_cmp(&dot(self.axes[*b], eye)));
        let unit = self.unit(lens);
        for axis in order.into_iter().filter(|a| self.usable(lens, *a)) {
            let (c, width) = look(Part::Axis(axis), axis_colour(axis));
            let a = self.axes[axis];
            let (u, v) = Self::across(a);
            let place = |along: f32, x: f32, y: f32| {
                let p = add(mul(a, along), add(mul(u, x), mul(v, y)));
                lens.project(add(self.at, mul(p, unit)))
            };
            let neck = if self.tool == Tool::Move { self.size - 20. } else { self.size - 6. };
            if let Some(end) = place(neck, 0., 0.) {
                stroke(&[middle, end], width, c, window);
            }
            if self.tool == Tool::Move {
                let round: Vec<V2> = (0..14)
                    .filter_map(|i| {
                        let (s, o) = (i as f32 / 14. * std::f32::consts::TAU).sin_cos();
                        place(neck, o * 6.5, s * 6.5)
                    })
                    .collect();
                let Some(tip) = place(self.size, 0., 0.) else { continue };
                let mut all = round.clone();
                all.push(tip);
                fill(&hull(all), c, window);
                // The flat end of the cone, when it faces the eye.
                if dot(a, eye) < 0. {
                    fill(&round, darker(c), window);
                }
            } else {
                let r = 5.5;
                let faces = [(a, u, v), (u, v, a), (v, a, u)];
                for (n, (n_, s, t)) in faces.into_iter().enumerate() {
                    let side = if dot(n_, eye) >= 0. { r } else { -r };
                    let from = add(mul(a, self.size), mul(n_, side));
                    let q: Vec<V2> = [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)]
                        .into_iter()
                        .filter_map(|(x, y)| {
                            let p = add(from, add(mul(s, x * r), mul(t, y * r)));
                            lens.project(add(self.at, mul(p, unit)))
                        })
                        .collect();
                    let shade = if n == 0 { c } else { mix(c, n) };
                    fill(&q, shade, window);
                }
            }
        }
        let (c, _) = look(Part::Centre, view_colour());
        let r = 6.;
        let [x, y] = middle;
        let q = [[x - r, y - r], [x + r, y - r], [x + r, y + r], [x - r, y + r]];
        fill(&q, c.opacity(c.a * if self.tool == Tool::Scale { 0.9 } else { 0.25 }), window);
        stroke(&[q[0], q[1], q[2], q[3], q[0]], 1.6, c, window);
    }

    fn paint_rings(
        &self,
        lens: &Lens,
        middle: V2,
        look: &dyn Fn(Part, Hsla) -> (Hsla, f32),
        held: Option<Held>,
        window: &mut Window,
    ) {
        let circle = |r: f32| -> Vec<V2> {
            (0..=STEPS)
                .map(|i| {
                    let (s, c) = (i as f32 / STEPS as f32 * std::f32::consts::TAU).sin_cos();
                    [middle[0] + c * r, middle[1] + s * r]
                })
                .collect()
        };
        if !self.flat {
            let (c, _) = look(Part::Ball, view_colour());
            let lit = c == active();
            fill(&circle(self.size)[..STEPS], c.opacity(if lit { 0.16 } else { 0.07 }), window);
        }
        if let Some(h) = held {
            self.paint_pie(lens, middle, h, window);
        }
        // Hidden halves first, so that no front line is crossed by them.
        for front in [false, true] {
            for axis in (0..3).filter(|a| self.ring_usable(*a)) {
                let (c, width) = look(Part::Ring(axis), axis_colour(axis));
                let ring = self.ring(lens, axis);
                let mut run: Vec<V2> = Vec::new();
                for (i, (p, near)) in ring.iter().enumerate() {
                    if *near == front {
                        run.push(*p);
                    }
                    if (*near != front || i + 1 == ring.len()) && !run.is_empty() {
                        if front {
                            stroke(&run, width, c, window);
                        } else {
                            thin(&run, 1., c.opacity(c.a * 0.22), window);
                        }
                        run.clear();
                    }
                }
            }
        }
        if !self.flat {
            let (c, width) = look(Part::View, view_colour());
            stroke(&circle(self.size * VIEW_RING), width * 0.75, c, window);
        }
    }

    /// The angle turned so far, as a filled slice.
    fn paint_pie(&self, lens: &Lens, middle: V2, held: Held, window: &mut Window) {
        let turn = held.degrees.clamp(-360., 360.).to_radians();
        if turn.abs() < 1e-3 {
            return;
        }
        let steps = ((turn.abs() / 0.08) as usize).clamp(2, 90);
        let mut slice = vec![middle];
        match held.part {
            Part::Ring(axis) => {
                let axis = self.axes[axis];
                let (u, v) = Self::across(axis);
                let start = meet(lens.ray(held.from), self.at, axis)
                    .map(|p| sub(p, self.at))
                    .map_or(0., |d| dot(d, v).atan2(dot(d, u)));
                let k = self.size * self.unit(lens);
                for i in 0..=steps {
                    let (s, c) = (start + turn * i as f32 / steps as f32).sin_cos();
                    let p = add(self.at, mul(add(mul(u, c), mul(v, s)), k));
                    slice.extend(lens.project(p));
                }
            }
            Part::View => {
                let start = (middle[1] - held.from[1]).atan2(held.from[0] - middle[0]);
                let r = self.size * VIEW_RING;
                for i in 0..=steps {
                    let (s, c) = (start + turn * i as f32 / steps as f32).sin_cos();
                    slice.push([middle[0] + c * r, middle[1] - s * r]);
                }
            }
            _ => return,
        }
        // In pieces: a slice wider than half a turn is not convex.
        for pair in slice[1..].windows(2) {
            fill(&[middle, pair[0], pair[1]], active().opacity(0.26), window);
        }
        let (first, last) = (slice[1], slice[slice.len() - 1]);
        thin(&[middle, first], 1.2, active(), window);
        thin(&[middle, last], 1.2, active(), window);
    }
}

fn wrap(mut degrees: f32) -> f32 {
    while degrees > 180. {
        degrees -= 360.;
    }
    while degrees < -180. {
        degrees += 360.;
    }
    degrees
}

fn darker(c: Hsla) -> Hsla {
    hsla(c.h, c.s, c.l * 0.62, c.a)
}

fn mix(c: Hsla, n: usize) -> Hsla {
    hsla(c.h, c.s, c.l * [1., 0.82, 0.64][n.min(2)], c.a)
}

fn at(p: V2) -> Point<Pixels> {
    point(px(p[0]), px(p[1]))
}

fn fill(corners: &[V2], colour: Hsla, window: &mut Window) {
    let Some((first, rest)) = corners.split_first() else { return };
    let mut path = PathBuilder::fill();
    path.move_to(at(*first));
    for p in rest {
        path.line_to(at(*p));
    }
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, colour);
    }
}

fn thin(points: &[V2], width: f32, colour: Hsla, window: &mut Window) {
    let Some((first, rest)) = points.split_first() else { return };
    if rest.is_empty() {
        return;
    }
    let mut path = PathBuilder::stroke(px(width));
    path.move_to(at(*first));
    for p in rest {
        path.line_to(at(*p));
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, colour);
    }
}

/// A line that also shows on a bright picture: a soft dark edge under it.
fn stroke(points: &[V2], width: f32, colour: Hsla, window: &mut Window) {
    thin(points, width + 2., hsla(0., 0., 0., 0.28 * colour.a), window);
    thin(points, width, colour, window);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Looks along -Z from 10 m, 1 m = 60 px at the pivot.
    fn lens() -> Lens {
        Lens {
            right: [1., 0., 0.],
            up: [0., 1., 0.],
            forward: [0., 0., -1.],
            position: [0., 0., 10.],
            ortho_height: 0.,
            fov: 2. * (0.5f32).atan().to_degrees(),
            rect: [100., 50., 800., 600.],
        }
    }

    fn manip(tool: Tool) -> Manip {
        let axes = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
        Manip { tool, at: [0.; 3], axes, size: 90., flat: false }
    }

    fn near(a: V3, b: V3) -> bool {
        dot(sub(a, b), sub(a, b)).sqrt() < 1e-2
    }

    #[test]
    fn a_point_projects_and_its_ray_comes_back() {
        for flat in [0., 10.] {
            let l = Lens { ortho_height: flat, ..lens() };
            let p = [2., -1., 0.];
            let at = l.project(p).unwrap();
            assert!((at[0] - 620.).abs() < 0.1 && (at[1] - 410.).abs() < 0.1, "{at:?}");
            assert!(near(meet(l.ray(at), [0.; 3], [0., 0., 1.]).unwrap(), p));
        }
        assert_eq!(lens().project([0., 0., 20.]), None, "behind the camera");
    }

    #[test]
    fn each_tool_has_its_own_parts() {
        let l = lens();
        let m = manip(Tool::Move);
        assert_eq!(m.hit(&l, [500., 350.]), Some(Part::Centre));
        assert_eq!(m.hit(&l, [570., 352.]), Some(Part::Axis(0)));
        assert_eq!(m.hit(&l, [500., 280.]), Some(Part::Axis(1)));
        // Z runs into the eye: it cannot be taken; its square can.
        assert_eq!(m.hit(&l, [532., 318.]), Some(Part::Plane(2)));
        assert_eq!(m.hit(&l, [700., 350.]), None);
        assert_eq!(manip(Tool::Select).hit(&l, [500., 350.]), None);
        let r = manip(Tool::Rotate);
        assert_eq!(r.hit(&l, [563., 287.]), Some(Part::Ring(2)));
        assert_eq!(r.hit(&l, [500. + 90. * VIEW_RING + 2., 350.]), Some(Part::View));
        assert_eq!(r.hit(&l, [530., 330.]), Some(Part::Ball));
    }

    #[test]
    fn a_drag_follows_the_pointer() {
        let l = lens();
        let m = manip(Tool::Move);
        let by = |part, to, step| m.drag(&l, part, [500., 350.], to, step);
        let Change::Move(v) = by(Part::Axis(0), [620., 300.], None) else { panic!() };
        assert!(near(v, [2., 0., 0.]), "{v:?}");
        let Change::Move(v) = by(Part::Axis(0), [617., 300.], Some(0.5)) else { panic!() };
        assert!(near(v, [2., 0., 0.]), "{v:?}");
        let Change::Move(v) = by(Part::Plane(2), [560., 290.], None) else { panic!() };
        assert!(near(v, [1., 1., 0.]), "{v:?}");
        let Change::Move(v) = by(Part::Centre, [440., 350.], None) else { panic!() };
        assert!(near(v, [-1., 0., 0.]), "{v:?}");
    }

    #[test]
    fn turning_and_scaling() {
        let l = lens();
        let r = manip(Tool::Rotate);
        let quarter = |part| r.drag(&l, part, [590., 350.], [500., 260.], None);
        for part in [Part::Ring(2), Part::View] {
            let Change::Turn { axis, degrees } = quarter(part) else { panic!() };
            assert!(near(axis, [0., 0., 1.]) && (degrees - 90.).abs() < 0.1, "{axis:?} {degrees}");
        }
        // The edge of the Y ring: to the right turns the near side right.
        let Change::Turn { degrees, .. } =
            r.drag(&l, Part::Ring(1), [500., 350.], [590., 350.], None)
        else {
            panic!()
        };
        assert!((degrees - 57.3).abs() < 0.1, "{degrees}");
        let s = manip(Tool::Scale);
        assert_eq!(
            s.drag(&l, Part::Axis(1), [500., 260.], [500., 170.], Some(0.1)),
            Change::Scale([1., 2., 1.])
        );
        let Change::Scale(v) = s.drag(&l, Part::Plane(1), [500., 350.], [600., 350.], None) else {
            panic!()
        };
        assert!(v[1] == 1. && v[0] > 2. && v[0] == v[2]);
    }
}
