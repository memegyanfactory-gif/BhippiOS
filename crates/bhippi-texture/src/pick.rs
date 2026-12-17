//! Which vertices, edges and faces are at a place in the Model editor's
//! view, or in a rectangle dragged over it: only what is seen, or all the
//! way through the model.

use crate::view::{Camera, Frame, Geometry, Shape};

/// What a click or a rectangle found, by id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Vertex,
    Edge,
    Face,
}

type P2 = [f32; 2];

/// The part of a line inside a rectangle (left, top, right, bottom), as two
/// places along it from 0 to 1.
pub fn clip(a: P2, b: P2, rect: [f32; 4]) -> Option<(f32, f32)> {
    let (mut from, mut to) = (0.0f32, 1.0f32);
    for k in 0..2 {
        let d = b[k] - a[k];
        let (lo, hi) = (rect[k] - a[k], rect[k + 2] - a[k]);
        if d.abs() < 1e-9 {
            if lo > 0.0 || hi < 0.0 {
                return None;
            }
        } else {
            let (x, y) = (lo / d, hi / d);
            (from, to) = (from.max(x.min(y)), to.min(x.max(y)));
        }
    }
    (from <= to).then_some((from, to))
}

/// Whether a polygon covers any of the rectangle.
fn covers(ring: &[P2], rect: [f32; 4]) -> bool {
    let sides = || (0..ring.len()).map(|i| (ring[i], ring[(i + 1) % ring.len()]));
    if sides().any(|(a, b)| clip(a, b, rect).is_some()) {
        return true;
    }
    // The rectangle may lie wholly inside the polygon.
    let (x, y) = (rect[0], rect[1]);
    let crossings = sides().filter(|(a, b)| {
        (a[1] > y) != (b[1] > y) && x < a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1])
    });
    crossings.count() % 2 == 1
}

/// What the rectangle of pixels touches: vertices in it, edges and faces
/// that cross it. With `seen`, only those not hidden in that picture.
pub fn in_rect(
    g: &Geometry,
    shape: &Shape,
    camera: &Camera,
    rect: [f32; 4],
    kind: Kind,
    seen: Option<&Frame>,
) -> Vec<u32> {
    let at = |v: u32| camera.project(shape.pos[v as usize]);
    let inside =
        |p: &[f32; 3]| p[0] >= rect[0] && p[0] <= rect[2] && p[1] >= rect[1] && p[1] <= rect[3];
    match kind {
        Kind::Vertex => {
            let found =
                |v: &u32| at(*v).is_some_and(|p| inside(&p) && seen.is_none_or(|f| f.sees(p)));
            g.vertices.iter().copied().filter(found).collect()
        }
        Kind::Edge => g
            .edges
            .iter()
            .filter(|e| {
                let (Some(a), Some(b)) = (at(e.a), at(e.b)) else { return false };
                let Some((from, to)) = clip([a[0], a[1]], [b[0], b[1]], rect) else {
                    return false;
                };
                let Some(frame) = seen else { return true };
                let long = (b[0] - a[0]).hypot(b[1] - a[1]) * (to - from);
                let steps = (long / 4.0).clamp(1.0, 64.0) as usize;
                // The ends are corners, which other faces may hide.
                (0..=steps).any(|i| {
                    let t = from + (to - from) * (i as f32 + 0.5) / (steps as f32 + 1.0);
                    frame.sees([0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t))
                })
            })
            .map(|e| e.id)
            .collect(),
        Kind::Face => match seen {
            Some(frame) => frame.faces_in(rect),
            None => {
                let mut ring = Vec::new();
                let mut out = Vec::new();
                for (id, corners) in g.faces() {
                    ring.clear();
                    let mut whole = true;
                    for v in corners {
                        match at(v) {
                            Some(p) => ring.push([p[0], p[1]]),
                            None => whole = false,
                        }
                    }
                    if whole && covers(&ring, rect) {
                        out.push(id);
                    }
                }
                out
            }
        },
    }
}

/// What is at a pixel, at most `reach` pixels away. What is seen comes
/// first, in the picture `seen`; with `through`, what is hidden is found
/// when nothing else is.
pub fn at(
    g: &Geometry,
    shape: &Shape,
    place: P2,
    reach: f32,
    kind: Kind,
    seen: &Frame,
    through: bool,
) -> Option<u32> {
    if kind == Kind::Face {
        return seen.face_at(place[0], place[1]);
    }
    let on = |v: u32| seen.camera.project(shape.pos[v as usize]);
    // Seen before hidden, then the nearest to the pointer, then to the eye.
    let mut best: Option<(bool, f32, f32, u32)> = None;
    let mut offer = |id: u32, p: [f32; 3]| {
        let away = (p[0] - place[0]).hypot(p[1] - place[1]);
        if away > reach || best.is_some_and(|b| !b.0 && away > b.1 + 0.5) {
            return;
        }
        let hidden = !seen.sees(p);
        if hidden && !through {
            return;
        }
        let better = best.is_none_or(|b| {
            (hidden, (away * 2.0).round(), -p[2]) < (b.0, (b.1 * 2.0).round(), -b.2)
        });
        if better {
            best = Some((hidden, away, p[2], id));
        }
    };
    match kind {
        Kind::Vertex => {
            for &v in &g.vertices {
                if let Some(p) = on(v) {
                    offer(v, p);
                }
            }
        }
        _ => {
            for e in &g.edges {
                let (Some(a), Some(b)) = (on(e.a), on(e.b)) else { continue };
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let t = ((place[0] - a[0]) * dx + (place[1] - a[1]) * dy)
                    / (dx * dx + dy * dy).max(1e-6);
                let t = t.clamp(0.0, 1.0);
                offer(e.id, [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t));
            }
        }
    }
    best.map(|b| b.3)
}
