//! Primitives (task G3.3, acceptance C7). Each is centred on the origin,
//! Z up, faces counter-clockwise seen from outside. Face counts:
//!
//! | Primitive | Faces | Closed |
//! |---|---|---|
//! | plane | 1 | no |
//! | grid `x`×`y` | x·y | no |
//! | cube | 6 | yes |
//! | sphere `segments`, `rings` | segments·rings (2·segments triangles at the poles) | yes |
//! | cylinder `segments` | segments + 2 | yes |
//! | cone `segments` | segments + 1 | yes |
//! | torus `major`, `minor` | major·minor | yes |

use std::f64::consts::TAU;

use crate::mesh::{KernelError, Mesh};
use crate::polys::Polys;

/// The most faces one primitive may have.
pub const MAX_FACES: usize = 10_000_000;

/// A primitive and its parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Primitive {
    Plane { size: f64 },
    Grid { size: f64, x: u32, y: u32 },
    Cube { size: f64 },
    Sphere { radius: f64, segments: u32, rings: u32 },
    Cylinder { radius: f64, depth: f64, segments: u32 },
    Cone { radius: f64, depth: f64, segments: u32 },
    Torus { major_radius: f64, minor_radius: f64, major: u32, minor: u32 },
}

/// Why a primitive could not be made.
#[derive(Debug, Clone, PartialEq)]
pub struct PrimitiveError {
    pub code: &'static str,
    pub message: String,
}

impl Primitive {
    /// How many faces it will have.
    pub fn face_count(&self) -> usize {
        match *self {
            Primitive::Plane { .. } => 1,
            Primitive::Grid { x, y, .. } => x as usize * y as usize,
            Primitive::Cube { .. } => 6,
            Primitive::Sphere { segments, rings, .. } => segments as usize * rings as usize,
            Primitive::Cylinder { segments, .. } => segments as usize + 2,
            Primitive::Cone { segments, .. } => segments as usize + 1,
            Primitive::Torus { major, minor, .. } => major as usize * minor as usize,
        }
    }

    /// Whether it encloses a volume.
    pub fn closed(&self) -> bool {
        !matches!(self, Primitive::Plane { .. } | Primitive::Grid { .. })
    }

    fn check(&self) -> Result<(), PrimitiveError> {
        let bad = |m: &str| Err(PrimitiveError { code: "bad_primitive", message: m.to_string() });
        let pos = |v: f64| v.is_finite() && v > 0.0;
        match *self {
            Primitive::Plane { size } | Primitive::Cube { size } if !pos(size) => {
                bad("size must be above 0")
            }
            Primitive::Grid { size, x, y } if !pos(size) || x == 0 || y == 0 => {
                bad("size must be above 0 and x, y at least 1")
            }
            Primitive::Sphere { radius, segments, rings }
                if !pos(radius) || segments < 3 || rings < 2 =>
            {
                bad("radius above 0, at least 3 segments and 2 rings")
            }
            Primitive::Cylinder { radius, depth, segments }
            | Primitive::Cone { radius, depth, segments }
                if !pos(radius) || !pos(depth) || segments < 3 =>
            {
                bad("radius and depth above 0, at least 3 segments")
            }
            Primitive::Torus { major_radius, minor_radius, major, minor }
                if !pos(major_radius)
                    || !pos(minor_radius)
                    || minor_radius >= major_radius
                    || major < 3
                    || minor < 3 =>
            {
                bad("0 < minor_radius < major_radius, at least 3 major and minor segments")
            }
            _ => Ok(()),
        }
    }

    /// The points and faces.
    pub fn polys(&self) -> Result<Polys, PrimitiveError> {
        self.check()?;
        if self.face_count() > MAX_FACES {
            return Err(PrimitiveError {
                code: "too_many_faces",
                message: format!("{} faces, over the limit of {MAX_FACES}", self.face_count()),
            });
        }
        let mut p = Polys::new();
        match *self {
            Primitive::Plane { size } => {
                let h = size / 2.0;
                for (x, y) in [(-h, -h), (h, -h), (h, h), (-h, h)] {
                    p.add_point([x, y, 0.0]);
                }
                p.faces.push(vec![0, 1, 2, 3]);
            }
            Primitive::Grid { size, x, y } => {
                let h = size / 2.0;
                for j in 0..=y {
                    for i in 0..=x {
                        p.add_point([
                            -h + size * i as f64 / x as f64,
                            -h + size * j as f64 / y as f64,
                            0.0,
                        ]);
                    }
                }
                let at = |i: u32, j: u32| j * (x + 1) + i;
                for j in 0..y {
                    for i in 0..x {
                        p.faces.push(vec![at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]);
                    }
                }
            }
            Primitive::Cube { size } => {
                let h = size / 2.0;
                for i in 0..8u32 {
                    let c = |bit: u32| if i & bit != 0 { h } else { -h };
                    p.add_point([c(1), c(2), c(4)]);
                }
                // Bits: x=1, y=2, z=4.
                p.faces = vec![
                    vec![0, 2, 3, 1], // -z
                    vec![4, 5, 7, 6], // +z
                    vec![0, 1, 5, 4], // -y
                    vec![2, 6, 7, 3], // +y
                    vec![0, 4, 6, 2], // -x
                    vec![1, 3, 7, 5], // +x
                ];
            }
            Primitive::Sphere { radius, segments, rings } => {
                let bottom = p.add_point([0.0, 0.0, -radius]);
                for r in 1..rings {
                    let phi = std::f64::consts::PI * r as f64 / rings as f64;
                    let (z, rr) = (-radius * phi.cos(), radius * phi.sin());
                    for s in 0..segments {
                        let t = TAU * s as f64 / segments as f64;
                        p.add_point([rr * t.cos(), rr * t.sin(), z]);
                    }
                }
                let top = p.add_point([0.0, 0.0, radius]);
                let at = |r: u32, s: u32| 1 + (r - 1) * segments + s % segments;
                for s in 0..segments {
                    p.faces.push(vec![bottom, at(1, s + 1), at(1, s)]);
                }
                for r in 1..rings - 1 {
                    for s in 0..segments {
                        p.faces.push(vec![at(r, s), at(r, s + 1), at(r + 1, s + 1), at(r + 1, s)]);
                    }
                }
                for s in 0..segments {
                    p.faces.push(vec![top, at(rings - 1, s), at(rings - 1, s + 1)]);
                }
            }
            Primitive::Cylinder { radius, depth, segments } => {
                let h = depth / 2.0;
                for z in [-h, h] {
                    for s in 0..segments {
                        let t = TAU * s as f64 / segments as f64;
                        p.add_point([radius * t.cos(), radius * t.sin(), z]);
                    }
                }
                let n = segments;
                for s in 0..n {
                    let s1 = (s + 1) % n;
                    p.faces.push(vec![s, s1, n + s1, n + s]);
                }
                p.faces.push((0..n).rev().collect());
                p.faces.push((n..2 * n).collect());
            }
            Primitive::Cone { radius, depth, segments } => {
                let h = depth / 2.0;
                for s in 0..segments {
                    let t = TAU * s as f64 / segments as f64;
                    p.add_point([radius * t.cos(), radius * t.sin(), -h]);
                }
                let apex = p.add_point([0.0, 0.0, h]);
                for s in 0..segments {
                    p.faces.push(vec![s, (s + 1) % segments, apex]);
                }
                p.faces.push((0..segments).rev().collect());
            }
            Primitive::Torus { major_radius, minor_radius, major, minor } => {
                for i in 0..major {
                    let u = TAU * i as f64 / major as f64;
                    for j in 0..minor {
                        let v = TAU * j as f64 / minor as f64;
                        let r = major_radius + minor_radius * v.cos();
                        p.add_point([r * u.cos(), r * u.sin(), minor_radius * v.sin()]);
                    }
                }
                let at = |i: u32, j: u32| (i % major) * minor + j % minor;
                for i in 0..major {
                    for j in 0..minor {
                        p.faces.push(vec![at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]);
                    }
                }
            }
        }
        Ok(p)
    }

    /// The mesh.
    pub fn mesh(&self) -> Result<Mesh, PrimitiveError> {
        self.polys()?
            .to_mesh()
            .map_err(|e: KernelError| PrimitiveError { code: e.code(), message: e.to_string() })
    }
}
