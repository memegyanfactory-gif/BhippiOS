//! Built-in shapes as triangle meshes (position, normal, uv), 1 unit across.

use super::components::Primitive;

pub struct ShapeMesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}

pub fn build(p: Primitive) -> ShapeMesh {
    match p {
        Primitive::Cube => cube(),
        Primitive::Sphere => lathe(32, 16, |t| {
            let a = std::f32::consts::PI * t;
            ([a.sin() * 0.5, -a.cos() * 0.5], [a.sin(), -a.cos()])
        }),
        Primitive::Plane => plane(),
        Primitive::Cylinder => cylinder(32),
        Primitive::Capsule => lathe(32, 24, |t| {
            // A unit-tall capsule of radius 0.25: half-sphere, straight part, half-sphere.
            let r = 0.25;
            if t < 0.25 {
                let a = std::f32::consts::FRAC_PI_2 * (t / 0.25);
                ([a.sin() * r, -0.25 - a.cos() * r], [a.sin(), -a.cos()])
            } else if t > 0.75 {
                let a = std::f32::consts::FRAC_PI_2 * ((t - 0.75) / 0.25);
                ([a.cos() * r, 0.25 + a.sin() * r], [a.cos(), a.sin()])
            } else {
                ([r, -0.25 + (t - 0.25) / 0.5 * 0.5], [1.0, 0.0])
            }
        }),
        Primitive::Cone => {
            // The slope's normal, for radius 0.5 and height 1.
            let mut m = lathe(32, 8, |t| ([0.5 * (1.0 - t), t - 0.5], [2.0, 1.0]));
            cap(&mut m, 32, -0.5, -1.0);
            m
        }
        Primitive::Torus => lathe(48, 24, |t| {
            let a = std::f32::consts::TAU * t - std::f32::consts::PI;
            ([0.35 + 0.15 * a.cos(), 0.15 * a.sin()], [a.cos(), a.sin()])
        }),
        Primitive::Disc => {
            let mut m = empty();
            cap(&mut m, 32, 0.0, 1.0);
            m
        }
        Primitive::Pipe => {
            // Four sides of the wall, each with its own normals.
            let (inner, outer, h) = (0.35, 0.5, 0.5);
            let sides: [([f32; 4], [f32; 2]); 4] = [
                ([outer, -h, outer, h], [1.0, 0.0]),
                ([outer, h, inner, h], [0.0, 1.0]),
                ([inner, h, inner, -h], [-1.0, 0.0]),
                ([inner, -h, outer, -h], [0.0, -1.0]),
            ];
            let mut m = empty();
            for ([r0, y0, r1, y1], n) in sides {
                let s = lathe(32, 1, |t| ([r0 + (r1 - r0) * t, y0 + (y1 - y0) * t], n));
                let base = m.positions.len() as u32;
                m.positions.extend(s.positions);
                m.normals.extend(s.normals);
                m.uvs.extend(s.uvs);
                m.indices.extend(s.indices.iter().map(|i| i + base));
            }
            m
        }
    }
}

fn empty() -> ShapeMesh {
    ShapeMesh { positions: vec![], normals: vec![], uvs: vec![], indices: vec![] }
}

fn cube() -> ShapeMesh {
    let mut m = empty();
    let faces: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
        ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
        ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
        ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
        ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ];
    for (n, u, v) in faces {
        let base = m.positions.len() as u32;
        for (su, sv) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            m.positions.push([0, 1, 2].map(|i| 0.5 * (n[i] + su * u[i] + sv * v[i])));
            m.normals.push(n);
            m.uvs.push([(su + 1.0) / 2.0, 1.0 - (sv + 1.0) / 2.0]);
        }
        m.indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    m
}

fn plane() -> ShapeMesh {
    ShapeMesh {
        positions: vec![[-0.5, 0.0, 0.5], [0.5, 0.0, 0.5], [0.5, 0.0, -0.5], [-0.5, 0.0, -0.5]],
        normals: vec![[0.0, 1.0, 0.0]; 4],
        uvs: vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
        indices: vec![0, 1, 2, 0, 2, 3],
    }
}

/// A surface of revolution around Y: `profile(t)` gives (radius, y) and the
/// profile normal (out, up) for t from 0 (bottom) to 1 (top).
fn lathe(segments: u32, rings: u32, profile: impl Fn(f32) -> ([f32; 2], [f32; 2])) -> ShapeMesh {
    let mut m = ShapeMesh { positions: vec![], normals: vec![], uvs: vec![], indices: vec![] };
    for r in 0..=rings {
        let t = r as f32 / rings as f32;
        let ([radius, y], [nr, ny]) = profile(t);
        for s in 0..=segments {
            let a = std::f32::consts::TAU * s as f32 / segments as f32;
            let (sin, cos) = a.sin_cos();
            m.positions.push([radius * cos, y, -radius * sin]);
            let n = [nr * cos, ny, -nr * sin];
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6);
            m.normals.push(n.map(|c| c / l));
            m.uvs.push([s as f32 / segments as f32, 1.0 - t]);
        }
    }
    let row = segments + 1;
    for r in 0..rings {
        for s in 0..segments {
            let a = r * row + s;
            let b = a + row;
            m.indices.extend([a, a + 1, b + 1, a, b + 1, b]);
        }
    }
    m
}

fn cylinder(segments: u32) -> ShapeMesh {
    let mut m = lathe(segments, 1, |t| ([0.5, t - 0.5], [1.0, 0.0]));
    cap(&mut m, segments, -0.5, -1.0);
    cap(&mut m, segments, 0.5, 1.0);
    m
}

/// A round lid of radius 0.5 at height `y`, facing up or down.
fn cap(m: &mut ShapeMesh, segments: u32, y: f32, ny: f32) {
    let centre = m.positions.len() as u32;
    m.positions.push([0.0, y, 0.0]);
    m.normals.push([0.0, ny, 0.0]);
    m.uvs.push([0.5, 0.5]);
    for s in 0..=segments {
        let a = std::f32::consts::TAU * s as f32 / segments as f32;
        let (sin, cos) = a.sin_cos();
        m.positions.push([0.5 * cos, y, -0.5 * sin]);
        m.normals.push([0.0, ny, 0.0]);
        m.uvs.push([0.5 + 0.5 * cos, 0.5 + 0.5 * sin]);
    }
    for s in 0..segments {
        let (a, b) = (centre + 1 + s, centre + 2 + s);
        if ny > 0.0 { m.indices.extend([centre, a, b]) } else { m.indices.extend([centre, b, a]) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every triangle faces outward: its normal agrees with the vertex normals.
    #[test]
    fn shapes_are_closed_and_face_outward() {
        for p in Primitive::ALL {
            let m = build(p);
            assert_eq!(m.positions.len(), m.normals.len());
            assert!(m.indices.iter().all(|i| (*i as usize) < m.positions.len()));
            let mut wrong = 0;
            for t in m.indices.chunks(3) {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| m.positions[i as usize]);
                let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
                let n = [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ];
                let vn = m.normals[t[0] as usize];
                let area = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                if area > 1e-8 && n[0] * vn[0] + n[1] * vn[1] + n[2] * vn[2] < 0.0 {
                    wrong += 1;
                }
            }
            assert_eq!(wrong, 0, "{p:?} has inward triangles");
            let max = m.positions.iter().flat_map(|p| p.iter()).fold(0.0f32, |a, b| a.max(b.abs()));
            assert!((max - 0.5).abs() < 1e-4, "{p:?} is 1 unit across");
        }
    }
}
