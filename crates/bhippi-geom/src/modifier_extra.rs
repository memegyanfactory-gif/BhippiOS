//! The modifiers added with the editor's stack (G4.26): wireframe frames,
//! screw, displace and shrinkwrap. Each builds [`Polys`] that the stack
//! turns into a mesh through the kernel, so every result is checked.

use std::collections::HashMap;

use super::{ModifierError, err};
use crate::mesh::Mesh;
use crate::ops::Axis;
use crate::polys::{Polys, V3, add, cross, dot, length, normalize, scale, sub};

// ----- wireframe -----

/// Every face replaced by a ring of quads: its outline, and inside it the
/// outline moved in so that each bar is `width` wide. The holes are left
/// open; the stack then gives the rings their depth.
pub(super) fn frames(p: &Polys, width: f64) -> Result<Polys, ModifierError> {
    if !(width.is_finite() && width > 0.0) {
        return Err(err("bad_value", "thickness must be above 0"));
    }
    let mut out = Polys { points: p.points.clone(), faces: Vec::new() };
    for f in &p.faces {
        let n = f.len();
        let c = p.centroid(f);
        let inner: Vec<u32> = (0..n)
            .map(|i| {
                let at = p.p(f[i]);
                let e0 = normalize(sub(p.p(f[(i + n - 1) % n]), at));
                let e1 = normalize(sub(p.p(f[(i + 1) % n]), at));
                let mid = add(e0, e1);
                // Along the corner's bisector, far enough that the bars on
                // both sides are `width` wide; never past the middle.
                let to_c = sub(c, at);
                let (dir, reach) = if length(mid) < 1e-9 {
                    (normalize(to_c), width)
                } else {
                    let b = normalize(mid);
                    let sin = length(cross(e0, b)).max(1e-6);
                    let b = if dot(b, to_c) < 0.0 { scale(b, -1.0) } else { b };
                    (b, width / sin)
                };
                let reach = reach.min(0.9 * length(to_c));
                out.add_point(add(at, scale(dir, reach)))
            })
            .collect();
        for i in 0..n {
            let j = (i + 1) % n;
            out.faces.push(vec![f[i], f[j], inner[j], inner[i]]);
        }
    }
    Ok(out)
}

// ----- screw -----

fn turn(q: V3, axis: Axis, angle: f64, rise: f64) -> V3 {
    let k = axis.index();
    let (u, v) = ((k + 1) % 3, (k + 2) % 3);
    let (s, c) = angle.sin_cos();
    let mut out = q;
    out[u] = q[u] * c - q[v] * s;
    out[v] = q[u] * s + q[v] * c;
    out[k] += rise;
    out
}

/// The profile's border swept round the axis; its faces close both ends,
/// unless a whole flat turn joins the sweep onto itself.
pub(super) fn screw(
    p: &Polys,
    axis: Axis,
    degrees: f64,
    steps: u32,
    height: f64,
) -> Result<Polys, ModifierError> {
    if !(degrees.is_finite() && degrees != 0.0 && degrees.abs() <= 3600.0) {
        return Err(err("bad_value", "degrees must be other than 0 and at most 3600 either way"));
    }
    if !(1..=1024).contains(&steps) {
        return Err(err("bad_value", "steps must be 1 to 1024"));
    }
    if !height.is_finite() {
        return Err(err("bad_value", "height must be a number"));
    }
    let whole = (degrees.abs() - 360.0).abs() < 1e-9 && height == 0.0;
    if degrees.abs() > 360.0 + 1e-9 && height == 0.0 {
        return Err(err("bad_value", "more than one turn needs a height, or it runs into itself"));
    }
    if whole && steps < 3 {
        return Err(err("bad_value", "a whole turn needs at least 3 steps"));
    }
    let directed = p.directed_edges();
    let mut border: Vec<(u32, u32)> =
        directed.keys().copied().filter(|&(a, b)| !directed.contains_key(&(b, a))).collect();
    border.sort_unstable();
    if border.is_empty() {
        return Err(err("no_border", "screw sweeps an open profile; this mesh has no border"));
    }
    let k = axis.index();
    let on_axis = |q: V3| {
        let (u, v) = ((k + 1) % 3, (k + 2) % 3);
        q[u].hypot(q[v]) < 1e-9 && height == 0.0
    };
    let rings = if whole { steps } else { steps + 1 };
    let np = p.points.len() as u32;
    let mut out = Polys::new();
    for r in 0..rings {
        let t = f64::from(r) / f64::from(steps);
        for &q in &p.points {
            out.add_point(turn(q, axis, degrees.to_radians() * t, height * t));
        }
    }
    // A point on the axis stays one point.
    let at = |i: u32, r: u32| {
        let r = if whole { r % steps } else { r };
        if on_axis(p.p(i)) { i } else { r * np + i }
    };
    for r in 0..steps {
        for &(a, b) in &border {
            let mut f = vec![at(a, r), at(b, r), at(b, r + 1), at(a, r + 1)];
            f.dedup();
            while f.len() > 1 && f.first() == f.last() {
                f.pop();
            }
            if f.len() >= 3 {
                out.faces.push(f);
            }
        }
    }
    if !whole {
        for f in &p.faces {
            out.faces.push(f.iter().rev().map(|&i| at(i, 0)).collect());
            out.faces.push(f.iter().map(|&i| at(i, steps)).collect());
        }
    }
    out.drop_unused();
    if out.volume() < 0.0 {
        out.flip();
    }
    Ok(out)
}

// ----- displace -----

/// A whole number spread over 32 bits (a SplitMix-style finaliser).
fn mix(mut h: u64) -> u64 {
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    h = h.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    h ^ (h >> 33)
}

/// The value at a lattice corner, from -1 to 1.
fn corner(x: i64, y: i64, z: i64, seed: u32) -> f64 {
    let h = mix((x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (y as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f)
        ^ (z as u64).wrapping_mul(0x1656_67b1_9e37_79f9)
        ^ u64::from(seed).wrapping_mul(0x27d4_eb2f_1656_67c5));
    (h >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
}

/// Smooth value noise from -1 to 1: lattice values blended with a curve
/// that has no kink at the lattice.
pub fn noise(q: V3, seed: u32) -> f64 {
    let cell = q.map(f64::floor);
    let f = [0, 1, 2].map(|k| q[k] - cell[k]);
    let s = f.map(|t| t * t * t * (t * (t * 6.0 - 15.0) + 10.0));
    let c = cell.map(|v| v as i64);
    let mut out = 0.0;
    for dz in 0..2 {
        for dy in 0..2 {
            for dx in 0..2 {
                let w = [(dx, 0), (dy, 1), (dz, 2)]
                    .iter()
                    .map(|&(d, k)| if d == 1 { s[k] } else { 1.0 - s[k] })
                    .product::<f64>();
                out += w * corner(c[0] + dx, c[1] + dy, c[2] + dz, seed);
            }
        }
    }
    out
}

/// Each point's normal: the faces round it, weighed by area.
fn point_normals(p: &Polys) -> Vec<V3> {
    let mut n = vec![[0.0; 3]; p.points.len()];
    for f in &p.faces {
        let fnrm = p.face_normal(f);
        for &i in f {
            n[i as usize] = add(n[i as usize], fnrm);
        }
    }
    n.into_iter().map(normalize).collect()
}

pub(super) fn displace(
    p: &Polys,
    strength: f64,
    size: f64,
    seed: u32,
) -> Result<Polys, ModifierError> {
    if !strength.is_finite() {
        return Err(err("bad_value", "strength must be a number"));
    }
    if !(size.is_finite() && size > 0.0) {
        return Err(err("bad_value", "size must be above 0"));
    }
    let normals = point_normals(p);
    let mut out = p.clone();
    for (q, n) in out.points.iter_mut().zip(&normals) {
        let d = strength * noise(scale(*q, 1.0 / size), seed);
        *q = add(*q, scale(*n, d));
    }
    Ok(out)
}

// ----- shrinkwrap -----

/// The nearest point of a triangle to `q` (Ericson, Real-Time Collision
/// Detection, 5.1.5).
fn nearest_on_triangle(q: V3, a: V3, b: V3, c: V3) -> V3 {
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(q, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = sub(q, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return add(a, scale(ab, d1 / (d1 - d3)));
    }
    let cp = sub(q, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return add(a, scale(ac, d2 / (d2 - d6)));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return add(b, scale(sub(c, b), (d4 - d3) / ((d4 - d3) + (d5 - d6))));
    }
    let denom = 1.0 / (va + vb + vc);
    add(a, add(scale(ab, vb * denom), scale(ac, vc * denom)))
}

/// Triangles sorted into cubes of a grid, so the nearest is found by
/// looking in growing shells of cubes instead of at every triangle.
struct Grid {
    tris: Vec<[V3; 3]>,
    normals: Vec<V3>,
    lo: V3,
    cell: f64,
    dims: [i64; 3],
    cells: HashMap<[i64; 3], Vec<u32>>,
}

impl Grid {
    fn new(target: &Mesh) -> Self {
        let (p, _) = Polys::from_mesh(target);
        let mut tris = Vec::new();
        let mut normals = Vec::new();
        for f in &p.faces {
            let n = normalize(p.face_normal(f));
            for t in crate::polys::triangles(&p.points, f) {
                tris.push(t.map(|i| p.p(i)));
                normals.push(n);
            }
        }
        let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
        for q in tris.iter().flatten() {
            for k in 0..3 {
                lo[k] = lo[k].min(q[k]);
                hi[k] = hi[k].max(q[k]);
            }
        }
        let span = length(sub(hi, lo)).max(1e-6);
        let cell = span / (tris.len() as f64).cbrt().clamp(1.0, 64.0);
        let key = |q: V3| [0, 1, 2].map(|k| ((q[k] - lo[k]) / cell).floor() as i64);
        let dims = key(hi).map(|d| d + 1);
        let mut cells: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
        for (i, t) in tris.iter().enumerate() {
            let a = key([0, 1, 2].map(|k| t[0][k].min(t[1][k]).min(t[2][k])));
            let b = key([0, 1, 2].map(|k| t[0][k].max(t[1][k]).max(t[2][k])));
            for x in a[0]..=b[0] {
                for y in a[1]..=b[1] {
                    for z in a[2]..=b[2] {
                        cells.entry([x, y, z]).or_default().push(i as u32);
                    }
                }
            }
        }
        Self { tris, normals, lo, cell, dims, cells }
    }

    /// The nearest surface point and its triangle's normal.
    fn nearest(&self, q: V3) -> (V3, V3) {
        let at = [0, 1, 2].map(|k| ((q[k] - self.lo[k]) / self.cell).floor() as i64);
        // How far the query is outside the grid, in cells.
        let outside =
            (0..3).map(|k| (-at[k]).max(at[k] - (self.dims[k] - 1)).max(0)).max().unwrap_or(0);
        let reach = self.dims.iter().copied().max().unwrap_or(1) + outside;
        let mut best: Option<(f64, V3, V3)> = None;
        for r in 0..=reach {
            // Every cell on the shell `r` cubes from the query's cube.
            for x in at[0] - r..=at[0] + r {
                for y in at[1] - r..=at[1] + r {
                    for z in at[2] - r..=at[2] + r {
                        let shell = (x - at[0]).abs().max((y - at[1]).abs()).max((z - at[2]).abs());
                        if shell != r {
                            continue;
                        }
                        for &t in self.cells.get(&[x, y, z]).into_iter().flatten() {
                            let [a, b, c] = self.tris[t as usize];
                            let n = nearest_on_triangle(q, a, b, c);
                            let d = length(sub(q, n));
                            if best.is_none_or(|(bd, _, _)| d < bd) {
                                best = Some((d, n, self.normals[t as usize]));
                            }
                        }
                    }
                }
            }
            // Everything in later shells is at least `r` cells away.
            if let Some((d, n, nrm)) = best
                && d <= r as f64 * self.cell
            {
                return (n, nrm);
            }
        }
        best.map(|(_, n, nrm)| (n, nrm)).unwrap_or((q, [0.0; 3]))
    }
}

pub(super) fn shrinkwrap(p: &Polys, target: &Mesh, offset: f64) -> Result<Polys, ModifierError> {
    if !offset.is_finite() {
        return Err(err("bad_value", "offset must be a number"));
    }
    if target.face_count() == 0 {
        return Err(err("empty_object", "the object to wrap onto has no faces"));
    }
    let grid = Grid::new(target);
    let mut out = p.clone();
    for q in &mut out.points {
        let (n, nrm) = grid.nearest(*q);
        *q = add(n, scale(nrm, offset));
    }
    Ok(out)
}
