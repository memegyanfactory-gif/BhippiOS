//! Moving many points well (engine plan G4.24): soft selection with a
//! falloff (Maya's soft select, Blender's proportional editing), live
//! symmetry across a plane through the origin, and the point tools that
//! act on a whole choice at once: to a sphere, along the normals, away
//! from the middle, smoothed and shaken. Every operation keeps every id.
//!
//! A soft edit is planned first ([`plan`]): which vertices move, how much
//! of the edit each one gets, and whether it gets the edit as it is or
//! mirrored. The editor draws the same plan while the mouse is held, so
//! what is let go is what the command writes.

use std::collections::HashMap;

use crate::mesh::{Mesh, VertexId};
use crate::ops::{Axis, OpError};
use crate::polys::{V3, add, length, lerp, normalize, scale, sub};

/// How the edit fades from the chosen points to the edge of the radius.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Falloff {
    /// Eases out and in (Blender's Smooth, Maya's default curve).
    #[default]
    Smooth,
    /// Round like a ball: stays strong, then drops at the edge.
    Sphere,
    /// Straight down to nothing.
    Linear,
    /// Drops fast near the choice: a pointed tip.
    Sharp,
    /// The whole edit everywhere inside the radius.
    Constant,
}

impl Falloff {
    pub const ALL: [Falloff; 5] =
        [Falloff::Smooth, Falloff::Sphere, Falloff::Linear, Falloff::Sharp, Falloff::Constant];

    pub fn name(self) -> &'static str {
        match self {
            Falloff::Smooth => "smooth",
            Falloff::Sphere => "sphere",
            Falloff::Linear => "linear",
            Falloff::Sharp => "sharp",
            Falloff::Constant => "constant",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.name().eq_ignore_ascii_case(s))
    }

    /// How much of the edit a point gets at `t` of the radius away (0 at
    /// the choice, 1 at the edge): 1 at 0, 0 from 1 on.
    pub fn weight(self, t: f64) -> f64 {
        if t.is_nan() || t >= 1.0 {
            return 0.0;
        }
        let t = t.max(0.0);
        let s = 1.0 - t;
        match self {
            Falloff::Smooth => s * s * (3.0 - 2.0 * s),
            Falloff::Sphere => (1.0 - t * t).sqrt(),
            Falloff::Linear => s,
            Falloff::Sharp => s * s,
            Falloff::Constant => 1.0,
        }
    }
}

/// How a choice is edited: how far the edit reaches past it, how it
/// fades, and the plane it is mirrored across.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Soft {
    /// 0: only the chosen points.
    pub radius: f64,
    pub falloff: Falloff,
    /// The plane `axis = 0`.
    pub mirror: Option<Axis>,
}

/// Mirror symmetry as written in commands: `none`, `x`, `y` or `z`.
pub fn parse_symmetry(s: &str) -> Option<Option<Axis>> {
    if s.eq_ignore_ascii_case("none") { Some(None) } else { Axis::parse(s).map(Some) }
}

pub fn symmetry_name(mirror: Option<Axis>) -> &'static str {
    mirror.map_or("none", Axis::name)
}

/// `p` seen in the mirror `axis = 0`.
pub fn reflect(mut p: V3, axis: Axis) -> V3 {
    p[axis.index()] = -p[axis.index()];
    p
}

/// Which vertices a soft edit moves and how: each with its share of the
/// edit (above 0, at most 1).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// Get the edit as it is.
    pub direct: Vec<(VertexId, f64)>,
    /// Get the edit seen in the mirror: on the other side of the plane.
    pub mirrored: Vec<(VertexId, f64)>,
    /// On the mirror plane: the middle of the edit and its mirror image,
    /// so a point on the plane stays on it when both sides move apart.
    pub middle: Vec<(VertexId, f64)>,
    pub mirror: Option<Axis>,
}

impl Plan {
    pub fn len(&self) -> usize {
        self.direct.len() + self.mirrored.len() + self.middle.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Where a point at `p` with `share` of the edit `to` ends up.
    fn put(&self, group: Group, p: V3, share: f64, to: &impl Fn(V3) -> V3) -> V3 {
        match (group, self.mirror) {
            (Group::Mirrored, Some(a)) => {
                let q = reflect(p, a);
                reflect(lerp(q, to(q), share), a)
            }
            (Group::Middle, Some(a)) => {
                let both = scale(add(to(p), reflect(to(reflect(p, a)), a)), 0.5);
                lerp(p, both, share)
            }
            _ => lerp(p, to(p), share),
        }
    }

    /// Runs the edit `to` (a whole move, turn or scale) through the plan.
    /// Nothing changes when a point would end up out of reach.
    pub fn apply(&self, mesh: &mut Mesh, to: impl Fn(V3) -> V3) -> Result<Vec<VertexId>, OpError> {
        let at = |v: VertexId| mesh.position(v).unwrap_or_default().map(f64::from);
        let groups = [
            (Group::Direct, &self.direct),
            (Group::Mirrored, &self.mirrored),
            (Group::Middle, &self.middle),
        ];
        let mut put = Vec::with_capacity(self.len());
        for (group, list) in groups {
            for &(v, share) in list {
                let q = self.put(group, at(v), share, &to).map(|c| c as f32);
                if q.iter().any(|c| !c.is_finite()) {
                    return Err(OpError::new("bad_value", "that would put a point out of reach"));
                }
                put.push((v, q));
            }
        }
        for (v, q) in &put {
            mesh.set_position(*v, *q)?;
        }
        let mut moved: Vec<VertexId> = put.into_iter().map(|(v, _)| v).collect();
        moved.sort_unstable();
        Ok(moved)
    }
}

#[derive(Clone, Copy)]
enum Group {
    Direct,
    Mirrored,
    Middle,
}

fn points_of(mesh: &Mesh, ids: &[VertexId]) -> Result<Vec<VertexId>, OpError> {
    if ids.is_empty() {
        return Err(OpError::new("nothing_selected", "select at least one vertex"));
    }
    if let Some(v) = ids.iter().find(|v| !mesh.has_vertex(**v)) {
        return Err(OpError::new("missing_vertex", format!("there is no vertex {v}")));
    }
    let mut out = ids.to_vec();
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

/// The chosen points in cells of a grid, to find the nearest quickly.
struct Near {
    cell: f64,
    cells: HashMap<[i64; 3], Vec<V3>>,
}

impl Near {
    fn new(points: &[V3], cell: f64) -> Self {
        let mut cells: HashMap<[i64; 3], Vec<V3>> = HashMap::new();
        for p in points {
            cells.entry(Self::key(*p, cell)).or_default().push(*p);
        }
        Self { cell, cells }
    }

    fn key(p: V3, cell: f64) -> [i64; 3] {
        p.map(|c| (c / cell).floor() as i64)
    }

    /// The distance to the nearest chosen point, when it is under a cell.
    fn distance(&self, p: V3) -> Option<f64> {
        let k = Self::key(p, self.cell);
        let mut best: Option<f64> = None;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let Some(list) = self.cells.get(&[k[0] + dx, k[1] + dy, k[2] + dz]) else {
                        continue;
                    };
                    for q in list {
                        let d = length(sub(p, *q));
                        if best.is_none_or(|b| d < b) {
                            best = Some(d);
                        }
                    }
                }
            }
        }
        best.filter(|d| *d <= self.cell)
    }
}

/// Plans a soft edit of `vertices`. With no radius and no mirror only
/// the chosen points move, each with the whole edit.
pub fn plan(mesh: &Mesh, vertices: &[VertexId], soft: &Soft) -> Result<Plan, OpError> {
    if !(soft.radius >= 0.0 && soft.radius.is_finite()) {
        return Err(OpError::new("bad_value", "the radius must be 0 or more"));
    }
    let ids = points_of(mesh, vertices)?;
    let at = |v: VertexId| mesh.position(v).unwrap_or_default().map(f64::from);
    let chosen: Vec<V3> = ids.iter().map(|v| at(*v)).collect();
    // Points this close count as one: the mirror image of a chosen point.
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for v in mesh.vertices() {
        let p = at(v);
        for k in 0..3 {
            (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k]));
        }
    }
    let tol = (length(sub(hi, lo)) * 1e-5).max(1e-6);
    let near = Near::new(&chosen, soft.radius.max(tol));
    let share = |p: V3, is_chosen: bool| -> f64 {
        if is_chosen {
            return 1.0;
        }
        match near.distance(p) {
            Some(d) if d <= tol => 1.0,
            Some(d) if soft.radius > 0.0 => soft.falloff.weight(d / soft.radius),
            _ => 0.0,
        }
    };
    let mut out = Plan { mirror: soft.mirror, ..Plan::default() };
    let Some(axis) = soft.mirror else {
        for v in mesh.vertices() {
            let w = share(at(v), ids.binary_search(&v).is_ok());
            if w > 0.0 {
                out.direct.push((v, w));
            }
        }
        return Ok(out);
    };
    let k = axis.index();
    // The side the choice is on drives the other.
    let middle: f64 = chosen.iter().map(|p| p[k]).sum::<f64>() / chosen.len() as f64;
    let source = if middle < -tol { -1.0 } else { 1.0 };
    for v in mesh.vertices() {
        let p = at(v);
        let direct = share(p, ids.binary_search(&v).is_ok());
        let mirrored = share(reflect(p, axis), false);
        if direct <= 0.0 && mirrored <= 0.0 {
            continue;
        }
        if p[k].abs() <= tol {
            out.middle.push((v, direct.max(mirrored)));
        } else if (p[k] * source > 0.0 && direct >= mirrored)
            || (p[k] * source < 0.0 && direct > mirrored)
        {
            out.direct.push((v, direct));
        } else {
            out.mirrored.push((v, mirrored));
        }
    }
    Ok(out)
}

/// A soft edit planned and run.
pub fn soft_place(
    mesh: &mut Mesh,
    vertices: &[VertexId],
    soft: &Soft,
    to: impl Fn(V3) -> V3,
) -> Result<Vec<VertexId>, OpError> {
    plan(mesh, vertices, soft)?.apply(mesh, to)
}

// ----- tools for a whole choice -----

fn place(
    mesh: &mut Mesh,
    ids: &[VertexId],
    put: impl Fn(VertexId, V3) -> V3,
) -> Result<Vec<VertexId>, OpError> {
    let moved: Vec<(VertexId, [f32; 3])> = ids
        .iter()
        .map(|v| (*v, put(*v, mesh.position(*v).unwrap_or_default().map(f64::from))))
        .map(|(v, q)| (v, q.map(|c| c as f32)))
        .collect();
    if moved.iter().flat_map(|m| m.1).any(|c| !c.is_finite()) {
        return Err(OpError::new("bad_value", "that would put a point out of reach"));
    }
    for (v, q) in moved {
        mesh.set_position(v, q)?;
    }
    Ok(ids.to_vec())
}

fn centre(mesh: &Mesh, ids: &[VertexId]) -> V3 {
    let sum = ids
        .iter()
        .fold([0.0; 3], |s, v| add(s, mesh.position(*v).unwrap_or_default().map(f64::from)));
    scale(sum, 1.0 / ids.len().max(1) as f64)
}

fn strength_ok(strength: f64) -> Result<(), OpError> {
    if (0.0..=1.0).contains(&strength) {
        Ok(())
    } else {
        Err(OpError::new("bad_value", "strength must be from 0 to 1"))
    }
}

/// Moves the points `strength` of the way onto a ball round their middle
/// whose radius is their mean distance from it.
pub fn to_sphere(
    mesh: &mut Mesh,
    vertices: &[VertexId],
    strength: f64,
) -> Result<Vec<VertexId>, OpError> {
    strength_ok(strength)?;
    let ids = points_of(mesh, vertices)?;
    let c = centre(mesh, &ids);
    let at = |v: VertexId| mesh.position(v).unwrap_or_default().map(f64::from);
    let radius = ids.iter().map(|v| length(sub(at(*v), c))).sum::<f64>() / ids.len() as f64;
    place(mesh, &ids, |_, p| {
        let d = sub(p, c);
        if length(d) < 1e-12 { p } else { lerp(p, add(c, scale(normalize(d), radius)), strength) }
    })
}

/// The way a vertex faces: its faces' normals, each as large as the face.
pub fn vertex_normal(mesh: &Mesh, v: VertexId) -> V3 {
    let mut n = [0.0; 3];
    for h in mesh.outgoing(v) {
        if let Some(f) = mesh.face(h) {
            n = add(n, mesh.face_area_normal(f));
        }
    }
    normalize(n)
}

/// Moves each point `distance` along its own normal: out (fatten) when
/// positive, in (shrink) when negative.
pub fn push_points(
    mesh: &mut Mesh,
    vertices: &[VertexId],
    distance: f64,
) -> Result<Vec<VertexId>, OpError> {
    let ids = points_of(mesh, vertices)?;
    let normals: HashMap<VertexId, V3> =
        ids.iter().map(|v| (*v, vertex_normal(mesh, *v))).collect();
    place(mesh, &ids, |v, p| add(p, scale(normals[&v], distance)))
}

/// Moves each point `distance` straight away from the choice's middle
/// (towards it when negative). Blender's push/pull.
pub fn pull_points(
    mesh: &mut Mesh,
    vertices: &[VertexId],
    distance: f64,
) -> Result<Vec<VertexId>, OpError> {
    let ids = points_of(mesh, vertices)?;
    let c = centre(mesh, &ids);
    place(mesh, &ids, |_, p| add(p, scale(normalize(sub(p, c)), distance)))
}

/// Evens the points out `repeat` times: each moves `strength` of the way
/// to the middle of its neighbours, all at once each time.
pub fn smooth_points(
    mesh: &mut Mesh,
    vertices: &[VertexId],
    strength: f64,
    repeat: u32,
) -> Result<Vec<VertexId>, OpError> {
    strength_ok(strength)?;
    if !(1..=100).contains(&repeat) {
        return Err(OpError::new("bad_value", "repeat must be from 1 to 100"));
    }
    let ids = points_of(mesh, vertices)?;
    for _ in 0..repeat {
        let before = mesh.clone();
        let at = |v: VertexId| before.position(v).unwrap_or_default().map(f64::from);
        place(mesh, &ids, |v, p| {
            let (mut sum, mut n) = ([0.0; 3], 0.0);
            for h in before.outgoing(v) {
                sum = add(sum, at(before.to(h)));
                n += 1.0;
            }
            if n > 0.0 { lerp(p, scale(sum, 1.0 / n), strength) } else { p }
        })?;
    }
    Ok(ids)
}

/// A number from 0 to 1 that only the seed and the vertex decide.
fn noise(seed: u32, v: VertexId, k: u64) -> f64 {
    // SplitMix64.
    let mut z = (u64::from(seed) << 32 | u64::from(v.0))
        .wrapping_mul(3)
        .wrapping_add(k)
        .wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 53) as f64
}

/// Shakes each point by up to `amount` along each axis; the same seed
/// gives the same shake.
pub fn randomize_points(
    mesh: &mut Mesh,
    vertices: &[VertexId],
    amount: f64,
    seed: u32,
) -> Result<Vec<VertexId>, OpError> {
    if amount.is_nan() || amount < 0.0 {
        return Err(OpError::new("bad_value", "amount must be 0 or more"));
    }
    let ids = points_of(mesh, vertices)?;
    place(mesh, &ids, |v, p| {
        let shake = [0, 1, 2].map(|k| (noise(seed, v, k) * 2.0 - 1.0) * amount);
        add(p, shake)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flat grid of `n` × `n` squares, one metre each, on z = 0, from -n/2.
    fn grid(n: u32) -> Mesh {
        let half = n as f32 / 2.0;
        let mut points = Vec::new();
        for y in 0..=n {
            for x in 0..=n {
                points.push([x as f32 - half, y as f32 - half, 0.0]);
            }
        }
        let i = |x: u32, y: u32| y * (n + 1) + x;
        let mut faces = Vec::new();
        for y in 0..n {
            for x in 0..n {
                faces.push(vec![i(x, y), i(x + 1, y), i(x + 1, y + 1), i(x, y + 1)]);
            }
        }
        Mesh::build(&points, &faces).unwrap()
    }

    fn at(m: &Mesh, v: u32) -> [f32; 3] {
        m.position(VertexId(v)).unwrap()
    }

    #[test]
    fn falloffs_have_known_values() {
        for f in Falloff::ALL {
            assert_eq!(f.weight(0.0), 1.0, "{f:?}");
            assert_eq!(f.weight(1.0), 0.0, "{f:?}");
            assert_eq!(f.weight(2.0), 0.0, "{f:?}");
            assert_eq!(Falloff::parse(f.name()), Some(f));
        }
        let half = |f: Falloff| f.weight(0.5);
        assert!((half(Falloff::Smooth) - 0.5).abs() < 1e-12);
        assert!((half(Falloff::Sphere) - 0.75f64.sqrt()).abs() < 1e-12);
        assert!((half(Falloff::Linear) - 0.5).abs() < 1e-12);
        assert!((half(Falloff::Sharp) - 0.25).abs() < 1e-12);
        assert_eq!(half(Falloff::Constant), 1.0);
    }

    #[test]
    fn a_soft_move_fades_with_distance() {
        // The middle point of a 4 × 4 grid is vertex 12, at the origin.
        let mut m = grid(4);
        let soft = Soft { radius: 2.0, falloff: Falloff::Linear, mirror: None };
        soft_place(&mut m, &[VertexId(12)], &soft, |p| add(p, [0.0, 0.0, 1.0])).unwrap();
        assert_eq!(at(&m, 12)[2], 1.0);
        // One metre away: half; two away: nothing.
        assert!((at(&m, 13)[2] - 0.5).abs() < 1e-6);
        assert_eq!(at(&m, 14)[2], 0.0);
        // Diagonal, √2 away: 1 - √2 / 2.
        assert!((at(&m, 18)[2] - (1.0 - 2f32.sqrt() / 2.0)).abs() < 1e-6);
    }

    #[test]
    fn with_no_radius_only_the_choice_moves() {
        let mut m = grid(2);
        let moved =
            soft_place(&mut m, &[VertexId(0)], &Soft::default(), |p| add(p, [0.0, 0.0, 2.0]))
                .unwrap();
        assert_eq!(moved, vec![VertexId(0)]);
        assert_eq!(at(&m, 0), [-1.0, -1.0, 2.0]);
        assert_eq!(at(&m, 1), [0.0, -1.0, 0.0]);
    }

    #[test]
    fn symmetry_moves_the_mirror_image_mirrored() {
        // Vertex 13 is at x = 1, y = 0; its mirror across x is vertex 11.
        let mut m = grid(4);
        let soft = Soft { radius: 0.0, falloff: Falloff::Smooth, mirror: Some(Axis::X) };
        soft_place(&mut m, &[VertexId(13)], &soft, |p| add(p, [0.25, 0.0, 1.0])).unwrap();
        assert_eq!(at(&m, 13), [1.25, 0.0, 1.0]);
        assert_eq!(at(&m, 11), [-1.25, 0.0, 1.0]);
        assert_eq!(at(&m, 12), [0.0, 0.0, 0.0]);
    }

    #[test]
    fn a_point_on_the_mirror_plane_stays_on_it() {
        let mut m = grid(4);
        let soft = Soft { radius: 0.0, falloff: Falloff::Smooth, mirror: Some(Axis::X) };
        soft_place(&mut m, &[VertexId(12)], &soft, |p| add(p, [0.5, 0.0, 1.0])).unwrap();
        assert_eq!(at(&m, 12), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn both_sides_chosen_still_move_as_mirrors() {
        let mut m = grid(4);
        let soft = Soft { radius: 0.0, falloff: Falloff::Smooth, mirror: Some(Axis::X) };
        soft_place(&mut m, &[VertexId(11), VertexId(13)], &soft, |p| add(p, [0.5, 0.0, 0.0]))
            .unwrap();
        // The choice's middle is on the plane: the + side leads.
        assert_eq!(at(&m, 13), [1.5, 0.0, 0.0]);
        assert_eq!(at(&m, 11), [-1.5, 0.0, 0.0]);
    }

    #[test]
    fn to_sphere_puts_a_square_on_a_circle() {
        let mut m = grid(2);
        let ring = [0, 1, 2, 5, 8, 7, 6, 3].map(VertexId);
        to_sphere(&mut m, &ring, 1.0).unwrap();
        let r: Vec<f32> = ring
            .iter()
            .map(|v| {
                let p = m.position(*v).unwrap();
                (p[0] * p[0] + p[1] * p[1]).sqrt()
            })
            .collect();
        let want = (4.0 + 4.0 * 2f32.sqrt()) / 8.0;
        assert!(r.iter().all(|d| (d - want).abs() < 1e-5), "{r:?}");
    }

    #[test]
    fn push_follows_the_normals_and_pull_the_middle() {
        let mut m = grid(2);
        push_points(&mut m, &[VertexId(4)], 0.5).unwrap();
        assert_eq!(at(&m, 4), [0.0, 0.0, 0.5]);
        let mut m = grid(2);
        pull_points(&mut m, &[VertexId(3), VertexId(5)], 0.25).unwrap();
        assert_eq!(at(&m, 3), [-1.25, 0.0, 0.0]);
        assert_eq!(at(&m, 5), [1.25, 0.0, 0.0]);
    }

    #[test]
    fn smoothing_evens_a_spike() {
        let mut m = grid(2);
        m.set_position(VertexId(4), [0.0, 0.0, 1.0]).unwrap();
        smooth_points(&mut m, &[VertexId(4)], 1.0, 1).unwrap();
        assert_eq!(at(&m, 4), [0.0, 0.0, 0.0]);
        assert!(smooth_points(&mut m, &[VertexId(4)], 1.0, 0).is_err());
    }

    #[test]
    fn randomize_is_bounded_and_repeatable() {
        let mut a = grid(3);
        let mut b = grid(3);
        let all: Vec<VertexId> = a.vertices().collect();
        randomize_points(&mut a, &all, 0.1, 7).unwrap();
        randomize_points(&mut b, &all, 0.1, 7).unwrap();
        let rest = grid(3);
        for v in &all {
            assert_eq!(a.position(*v), b.position(*v));
            let (p, q) = (a.position(*v).unwrap(), rest.position(*v).unwrap());
            assert!((0..3).all(|k| (p[k] - q[k]).abs() <= 0.1 + 1e-6));
        }
        assert_ne!(a.position(all[0]), rest.position(all[0]));
    }

    #[test]
    fn refused_edits_change_nothing() {
        let m = grid(2);
        let mut n = m.clone();
        assert_eq!(
            soft_place(&mut n, &[], &Soft::default(), |p| p).unwrap_err().code,
            "nothing_selected"
        );
        assert_eq!(
            soft_place(&mut n, &[VertexId(99)], &Soft::default(), |p| p).unwrap_err().code,
            "missing_vertex"
        );
        let bad = Soft { radius: -1.0, ..Soft::default() };
        assert_eq!(soft_place(&mut n, &[VertexId(0)], &bad, |p| p).unwrap_err().code, "bad_value");
        assert_eq!(to_sphere(&mut n, &[VertexId(0)], 2.0).unwrap_err().code, "bad_value");
        assert_eq!(n.to_text(), m.to_text());
    }

    /// Random soundness: any soft edit keeps every id and the mesh valid,
    /// moves no point outside the radius (plus its mirror), and a move by
    /// nothing changes nothing.
    #[test]
    fn random_soft_edits_are_sound() {
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        for round in 0..60 {
            let m = grid(6);
            let n = m.vertex_count() as f64;
            let pick: Vec<VertexId> =
                (0..1 + (next() * 4.0) as usize).map(|_| VertexId((next() * n) as u32)).collect();
            let soft = Soft {
                radius: next() * 3.0,
                falloff: Falloff::ALL[round % 5],
                mirror: [None, Some(Axis::X), Some(Axis::Y)][round % 3],
            };
            let by = [next() - 0.5, next() - 0.5, next() - 0.5];
            let mut e = m.clone();
            let moved = soft_place(&mut e, &pick, &soft, |p| add(p, by)).unwrap();
            assert!(e.validate().is_empty(), "round {round}");
            assert_eq!(e.vertex_count(), m.vertex_count());
            let chosen: Vec<V3> =
                pick.iter().map(|v| m.position(*v).unwrap().map(f64::from)).collect();
            for v in m.vertices() {
                let p = m.position(v).unwrap().map(f64::from);
                let reach =
                    |q: V3| chosen.iter().map(|c| length(sub(q, *c))).fold(f64::MAX, f64::min);
                let mut d = reach(p);
                if let Some(a) = soft.mirror {
                    d = d.min(reach(reflect(p, a)));
                }
                if d > soft.radius + 1e-4 {
                    assert_eq!(e.position(v), m.position(v), "round {round}: {v} moved");
                    assert!(!moved.contains(&v));
                }
            }
            let mut still = m.clone();
            soft_place(&mut still, &pick, &soft, |p| p).unwrap();
            assert_eq!(still.to_text(), m.to_text());
        }
    }
}
