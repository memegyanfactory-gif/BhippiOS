//! Geometry nodes (engine plan §10.1a N1, task G3.32): primitives,
//! transform, merge, subdivide, displace, scatter on surface, seeded
//! variation and instance on points.

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

use crate::registry::{Inputs, NodeSpec, boolean, choice, data, float, int, seed, vec3};
use crate::rng::{Rng, mix};
use crate::value::{Geometry, Point, Points, SocketType, Value, normalize};

const G: SocketType = SocketType::Geometry;
const P: SocketType = SocketType::Points;
const T: SocketType = SocketType::Texture;

/// The most vertices one `instance` node makes (real copies need real memory).
const MAX_INSTANCED: u64 = 20_000_000;

fn geo_out() -> Vec<crate::registry::SocketSpec> {
    vec![data("geometry", G, "The result")]
}

fn out(g: Geometry) -> Result<Vec<Value>, String> {
    Ok(vec![Value::Geometry(Arc::new(g))])
}

pub(crate) fn register(v: &mut Vec<NodeSpec>) {
    v.push(NodeSpec {
        kind: "plane",
        category: "geometry",
        doc: "A flat square grid on the ground (XZ), facing up, centred on the origin.",
        inputs: vec![
            float("size", 2.0, 0.001, 100_000.0, "Width and depth in metres"),
            int("subdivisions", 1, 1.0, 1024.0, "Cells along each side"),
        ],
        outputs: geo_out(),
        eval: |i| out(plane(i.f("size"), i.i("subdivisions") as u32)),
    });
    v.push(NodeSpec {
        kind: "cube",
        category: "geometry",
        doc: "A box centred on the origin.",
        inputs: vec![vec3("size", [1.0, 1.0, 1.0], "Size along X, Y and Z in metres")],
        outputs: geo_out(),
        eval: |i| out(cube(i.v3("size"))),
    });
    v.push(NodeSpec {
        kind: "uv_sphere",
        category: "geometry",
        doc: "A sphere of rings and segments; its UVs wrap so tiling textures meet at the seam.",
        inputs: vec![
            float("radius", 1.0, 0.0001, 100_000.0, "Radius in metres"),
            int("segments", 16, 3.0, 512.0, "Divisions around"),
            int("rings", 8, 2.0, 256.0, "Divisions from pole to pole"),
        ],
        outputs: geo_out(),
        eval: |i| out(uv_sphere(i.f("radius"), i.i("segments") as u32, i.i("rings") as u32)),
    });
    v.push(NodeSpec {
        kind: "cross_quads",
        category: "geometry",
        doc: "Two upright crossed cards standing on the origin: grass, plants and other foliage.",
        inputs: vec![
            float("width", 0.5, 0.0001, 1000.0, "Card width in metres"),
            float("height", 0.5, 0.0001, 1000.0, "Card height in metres"),
        ],
        outputs: geo_out(),
        eval: |i| out(cross_quads(i.f("width"), i.f("height"))),
    });
    v.push(NodeSpec {
        kind: "transform",
        category: "geometry",
        doc: "Scales, then rotates (X, Y, Z in degrees), then moves geometry.",
        inputs: vec![
            data("geometry", G, "Geometry to move"),
            vec3("translate", [0.0; 3], "Move by, in metres"),
            vec3("rotate", [0.0; 3], "Turn about X, Y, Z, in degrees"),
            vec3("scale", [1.0; 3], "Scale along X, Y, Z"),
        ],
        outputs: geo_out(),
        eval: |i| {
            let mut g = (*i.geometry("geometry")).clone();
            let r = euler(i.v3("rotate"));
            let (s, t) = (i.v3("scale"), i.v3("translate"));
            for p in &mut g.points {
                let q = mat_mul(&r, [p[0] * s[0], p[1] * s[1], p[2] * s[2]]);
                *p = [q[0] + t[0], q[1] + t[1], q[2] + t[2]];
            }
            if s[0] * s[1] * s[2] < 0.0 {
                for f in &mut g.faces {
                    f.reverse();
                }
            }
            out(g)
        },
    });
    v.push(NodeSpec {
        kind: "merge",
        category: "geometry",
        doc: "Puts up to four geometries into one (they stay separate shells).",
        inputs: vec![
            data("a", G, "First"),
            data("b", G, "Second"),
            data("c", G, "Third"),
            data("d", G, "Fourth"),
        ],
        outputs: geo_out(),
        eval: |i| {
            let mut g = Geometry::default();
            for n in ["a", "b", "c", "d"] {
                g.append(&i.geometry(n));
            }
            out(g)
        },
    });
    v.push(NodeSpec {
        kind: "subdivide",
        category: "geometry",
        doc: "Splits every face into quads (each n-gon into n), `levels` times. Flat: the shape does not change, it gains detail for displacement.",
        inputs: vec![
            data("geometry", G, "Geometry to split"),
            int("levels", 1, 0.0, 8.0, "How many times"),
        ],
        outputs: geo_out(),
        eval: |i| {
            let mut g = (*i.geometry("geometry")).clone();
            for _ in 0..i.i("levels") {
                if g.faces.len() > 4_000_000 {
                    return Err("subdividing again would make more than 16 million faces".into());
                }
                g = subdivide(&g);
            }
            out(g)
        },
    });
    v.push(NodeSpec {
        kind: "displace",
        category: "geometry",
        doc: "Moves each point by a height texture read at its UV: (height − midlevel) × strength, along its normal or straight up.",
        inputs: vec![
            data("geometry", G, "Geometry to displace"),
            data("height", T, "Height texture (first channel)"),
            float("strength", 1.0, -100_000.0, 100_000.0, "Metres per unit of height"),
            float("midlevel", 0.5, -100_000.0, 100_000.0, "Height that does not move"),
            choice("direction", &["normal", "up"], "Along each point's normal, or along +Y"),
        ],
        outputs: geo_out(),
        eval: |i| {
            let mut g = (*i.geometry("geometry")).clone();
            if let Some(tex) = i.texture("height") {
                let normals = g.point_normals();
                let up = i.text("direction") == "up";
                let (s, mid) = (i.f("strength"), i.f("midlevel"));
                for (k, p) in g.points.iter_mut().enumerate() {
                    let uv = g.uvs.get(k).copied().unwrap_or([0.0, 0.0]);
                    let d = (tex.value(uv[0], uv[1]) - mid) * s;
                    let n = if up { [0.0, 1.0, 0.0] } else { normals[k] };
                    for a in 0..3 {
                        p[a] += n[a] * d;
                    }
                }
            }
            out(g)
        },
    });
    v.push(NodeSpec {
        kind: "scatter",
        category: "points",
        doc: "Scatters points on a surface: `density` per square metre (at most `max_points`), kept only where the slope, height and mask allow. Every candidate uses the same random numbers whatever the masks, so changing a mask never moves the other points.",
        inputs: vec![
            data("geometry", G, "Surface to scatter on"),
            float("density", 1.0, 0.0, 1_000_000.0, "Points per square metre"),
            int("max_points", 100_000, 0.0, 10_000_000.0, "Upper limit"),
            seed(),
            float("slope_min", 0.0, 0.0, 180.0, "Lowest slope kept, degrees from flat"),
            float("slope_max", 180.0, 0.0, 180.0, "Steepest slope kept, degrees"),
            float("height_min", -100_000.0, -100_000.0, 100_000.0, "Lowest height kept (Y, metres)"),
            float("height_max", 100_000.0, -100_000.0, 100_000.0, "Highest height kept (Y, metres)"),
            data("mask", T, "Keep chance read at the surface UV (white keeps all)"),
            float("scale_min", 1.0, 0.0, 100_000.0, "Smallest instance scale"),
            float("scale_max", 1.0, 0.0, 100_000.0, "Largest instance scale"),
            float("spacing", 0.0, 0.0, 100_000.0, "Least distance between points, metres (0: any)"),
        ],
        outputs: vec![data("points", P, "The scattered points")],
        eval: |i| Ok(vec![Value::Points(Arc::new(scatter(i)))]),
    });
    v.push(NodeSpec {
        kind: "randomize",
        category: "points",
        doc: "Seeded variation per point: scale, turn and a push along the normal. Each point's change depends only on its id and the seed.",
        inputs: vec![
            data("points", P, "Points to vary"),
            seed(),
            float("scale", 0.2, 0.0, 1.0, "Scale varies by up to this share either way"),
            float("rotation", 180.0, 0.0, 180.0, "Turn varies by up to this many degrees either way"),
            float("offset", 0.0, 0.0, 100_000.0, "Push along the normal by up to this many metres either way"),
        ],
        outputs: vec![data("points", P, "The varied points")],
        eval: |i| {
            let seed = i.seed();
            let (js, jr, jo) = (i.f("scale"), i.f("rotation").to_radians(), i.f("offset"));
            let mut pts = (*i.points("points")).clone();
            for p in &mut pts.points {
                let mut r = Rng::new(mix(seed, p.id as u64));
                p.scale *= 1.0 + r.range(-js, js);
                p.rotation += r.range(-jr, jr);
                let o = r.range(-jo, jo);
                for a in 0..3 {
                    p.position[a] += p.normal[a] * o;
                }
            }
            Ok(vec![Value::Points(Arc::new(pts))])
        },
    });
    v.push(NodeSpec {
        kind: "instance",
        category: "geometry",
        doc: "Places a copy of `instance` on every point: scaled, turned about the normal and (with `align`) stood along it. The copies are real geometry.",
        inputs: vec![
            data("points", P, "Where to place copies"),
            data("instance", G, "What to place (its origin goes on the point)"),
            boolean("align", true, "Stand copies along the surface normal"),
        ],
        outputs: geo_out(),
        eval: |i| {
            let (pts, inst) = (i.points("points"), i.geometry("instance"));
            let made = pts.points.len() as u64 * inst.points.len() as u64;
            if made > MAX_INSTANCED {
                return Err(format!(
                    "{} copies of {} vertices make {made} vertices; the limit is {MAX_INSTANCED}. Lower the density or use a simpler instance",
                    pts.points.len(),
                    inst.points.len()
                ));
            }
            out(instance(&pts, &inst, i.b("align")))
        },
    });
}

// ----- primitives -----

pub fn plane(size: f32, n: u32) -> Geometry {
    let n = n.max(1);
    let mut g = Geometry::default();
    for z in 0..=n {
        for x in 0..=n {
            let (u, v) = (x as f32 / n as f32, z as f32 / n as f32);
            g.points.push([(u - 0.5) * size, 0.0, (v - 0.5) * size]);
            g.uvs.push([u, v]);
        }
    }
    let row = n + 1;
    for z in 0..n {
        for x in 0..n {
            let a = z * row + x;
            g.faces.push(vec![a, a + row, a + row + 1, a + 1]);
        }
    }
    g
}

pub fn cube(s: [f32; 3]) -> Geometry {
    let h = [s[0] / 2.0, s[1] / 2.0, s[2] / 2.0];
    let mut g = Geometry::default();
    for k in 0..8u32 {
        let x = if matches!(k, 1 | 2 | 5 | 6) { h[0] } else { -h[0] };
        let y = if matches!(k, 2 | 3 | 6 | 7) { h[1] } else { -h[1] };
        let z = if k >= 4 { h[2] } else { -h[2] };
        g.points.push([x, y, z]);
        g.uvs.push([(x / s[0].max(1e-9)) + 0.5, (z / s[2].max(1e-9)) + 0.5]);
    }
    g.faces = vec![
        vec![0, 1, 5, 4],
        vec![3, 7, 6, 2],
        vec![0, 3, 2, 1],
        vec![4, 5, 6, 7],
        vec![0, 4, 7, 3],
        vec![1, 2, 6, 5],
    ];
    g
}

pub fn uv_sphere(r: f32, seg: u32, rings: u32) -> Geometry {
    let (seg, rings) = (seg.max(3), rings.max(2));
    let mut g = Geometry::default();
    g.points.push([0.0, r, 0.0]);
    g.uvs.push([0.5, 0.0]);
    for i in 1..rings {
        let th = PI * i as f32 / rings as f32;
        for j in 0..seg {
            let ph = TAU * j as f32 / seg as f32;
            g.points.push([r * th.sin() * ph.cos(), r * th.cos(), r * th.sin() * ph.sin()]);
            g.uvs.push([j as f32 / seg as f32, i as f32 / rings as f32]);
        }
    }
    let bottom = g.points.len() as u32;
    g.points.push([0.0, -r, 0.0]);
    g.uvs.push([0.5, 1.0]);
    let at = |i: u32, j: u32| 1 + (i - 1) * seg + j % seg;
    for j in 0..seg {
        g.faces.push(vec![0, at(1, j + 1), at(1, j)]);
    }
    for i in 1..rings - 1 {
        for j in 0..seg {
            g.faces.push(vec![at(i, j), at(i, j + 1), at(i + 1, j + 1), at(i + 1, j)]);
        }
    }
    for j in 0..seg {
        g.faces.push(vec![at(rings - 1, j), at(rings - 1, j + 1), bottom]);
    }
    g
}

pub fn cross_quads(w: f32, h: f32) -> Geometry {
    let w = w / 2.0;
    Geometry {
        points: vec![
            [-w, 0.0, 0.0],
            [w, 0.0, 0.0],
            [w, h, 0.0],
            [-w, h, 0.0],
            [0.0, 0.0, w],
            [0.0, 0.0, -w],
            [0.0, h, -w],
            [0.0, h, w],
        ],
        uvs: [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]].repeat(2),
        faces: vec![vec![0, 1, 2, 3], vec![4, 5, 6, 7]],
    }
}

// ----- operations -----

pub fn subdivide(g: &Geometry) -> Geometry {
    let mut o = Geometry { points: g.points.clone(), uvs: g.uvs.clone(), faces: Vec::new() };
    let has_uv = g.uvs.len() == g.points.len();
    let mut mids: HashMap<(u32, u32), u32> = HashMap::new();
    let mut mid = |o: &mut Geometry, a: u32, b: u32| -> u32 {
        let key = (a.min(b), a.max(b));
        *mids.entry(key).or_insert_with(|| {
            let (p, q) = (o.points[a as usize], o.points[b as usize]);
            o.points.push(lerp3(p, q, 0.5));
            if has_uv {
                let (s, t) = (o.uvs[a as usize], o.uvs[b as usize]);
                o.uvs.push([(s[0] + t[0]) / 2.0, (s[1] + t[1]) / 2.0]);
            }
            o.points.len() as u32 - 1
        })
    };
    for f in &g.faces {
        let n = f.len();
        let mut c = [0.0f32; 3];
        let mut cu = [0.0f32; 2];
        for &i in f {
            for a in 0..3 {
                c[a] += g.points[i as usize][a] / n as f32;
            }
            if has_uv {
                cu[0] += g.uvs[i as usize][0] / n as f32;
                cu[1] += g.uvs[i as usize][1] / n as f32;
            }
        }
        let ci = o.points.len() as u32;
        o.points.push(c);
        if has_uv {
            o.uvs.push(cu);
        }
        let m: Vec<u32> = (0..n).map(|k| mid(&mut o, f[k], f[(k + 1) % n])).collect();
        for k in 0..n {
            o.faces.push(vec![f[k], m[k], ci, m[(k + n - 1) % n]]);
        }
    }
    o
}

fn scatter(i: &Inputs) -> Points {
    let g = i.geometry("geometry");
    let mut tris: Vec<[u32; 3]> = Vec::new();
    for f in &g.faces {
        for k in 1..f.len().saturating_sub(1) {
            tris.push([f[0], f[k], f[k + 1]]);
        }
    }
    let mut cum = Vec::with_capacity(tris.len());
    let mut total = 0.0f64;
    for t in &tris {
        let [a, b, c] = t.map(|k| g.points[k as usize]);
        total += 0.5 * len3(cross(sub(b, a), sub(c, a))) as f64;
        cum.push(total);
    }
    let count =
        ((total * i.f("density") as f64).round() as i64).clamp(0, i.i("max_points")) as usize;
    if tris.is_empty() || total <= 0.0 {
        return Points::default();
    }
    let has_uv = g.uvs.len() == g.points.len();
    let mask = i.texture("mask");
    let (smin, smax) = (i.f("slope_min"), i.f("slope_max"));
    let (hmin, hmax) = (i.f("height_min"), i.f("height_max"));
    let (kmin, kmax) = (i.f("scale_min"), i.f("scale_max"));
    let spacing = i.f("spacing");
    let mut grid: HashMap<(i32, i32, i32), Vec<[f32; 3]>> = HashMap::new();
    let mut rng = Rng::new(i.seed());
    let mut pts = Points::default();
    for k in 0..count {
        // Always draw the same numbers per candidate.
        let (pick, r1, r2, keep, rot, sc) = (rng.f(), rng.f(), rng.f(), rng.f(), rng.f(), rng.f());
        let target = pick as f64 * total;
        let ti = cum.partition_point(|&c| c < target).min(tris.len() - 1);
        let [a, b, c] = tris[ti];
        let s = r1.sqrt();
        let (wa, wb, wc) = (1.0 - s, s * (1.0 - r2), s * r2);
        let [pa, pb, pc] = [a, b, c].map(|k| g.points[k as usize]);
        let pos = [0, 1, 2].map(|x| pa[x] * wa + pb[x] * wb + pc[x] * wc);
        let n = normalize(cross(sub(pb, pa), sub(pc, pa)));
        let slope = n[1].clamp(-1.0, 1.0).acos().to_degrees();
        if slope < smin || slope > smax || pos[1] < hmin || pos[1] > hmax {
            continue;
        }
        if let Some(m) = &mask {
            let uv = if has_uv {
                let [ua, ub, uc] = [a, b, c].map(|k| g.uvs[k as usize]);
                [ua[0] * wa + ub[0] * wb + uc[0] * wc, ua[1] * wa + ub[1] * wb + uc[1] * wc]
            } else {
                [0.0, 0.0]
            };
            if keep >= m.value(uv[0], uv[1]) {
                continue;
            }
        }
        if spacing > 0.0 {
            let cell = |p: [f32; 3]| {
                (
                    (p[0] / spacing).floor() as i32,
                    (p[1] / spacing).floor() as i32,
                    (p[2] / spacing).floor() as i32,
                )
            };
            let (cx, cy, cz) = cell(pos);
            let mut near = false;
            'look: for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        for q in grid.get(&(cx + dx, cy + dy, cz + dz)).into_iter().flatten() {
                            if len3(sub(*q, pos)) < spacing {
                                near = true;
                                break 'look;
                            }
                        }
                    }
                }
            }
            if near {
                continue;
            }
            grid.entry((cx, cy, cz)).or_default().push(pos);
        }
        pts.points.push(Point {
            position: pos,
            normal: n,
            scale: kmin + (kmax - kmin) * sc,
            rotation: rot * TAU,
            id: k as u32,
        });
    }
    pts
}

pub fn instance(pts: &Points, inst: &Geometry, align: bool) -> Geometry {
    let mut g = Geometry::default();
    for p in &pts.points {
        let yaw = rot_y(p.rotation);
        let tilt = if align { align_up(p.normal) } else { IDENTITY };
        let m = mat_mat(&tilt, &yaw);
        let base = g.points.len() as u32;
        for q in &inst.points {
            let r = mat_mul(&m, [q[0] * p.scale, q[1] * p.scale, q[2] * p.scale]);
            g.points.push([r[0] + p.position[0], r[1] + p.position[1], r[2] + p.position[2]]);
        }
        g.uvs.extend_from_slice(&inst.uvs);
        g.faces.extend(inst.faces.iter().map(|f| f.iter().map(|i| i + base).collect::<Vec<_>>()));
    }
    g
}

// ----- small maths -----

type Mat = [[f32; 3]; 3];
const IDENTITY: Mat = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn len3(a: [f32; 3]) -> f32 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}
fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}
fn mat_mul(m: &Mat, v: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|r| m[r][0] * v[0] + m[r][1] * v[1] + m[r][2] * v[2])
}
fn mat_mat(a: &Mat, b: &Mat) -> Mat {
    let mut o = [[0.0; 3]; 3];
    for r in 0..3 {
        for c in 0..3 {
            o[r][c] = (0..3).map(|k| a[r][k] * b[k][c]).sum();
        }
    }
    o
}
fn rot_x(a: f32) -> Mat {
    let (s, c) = a.sin_cos();
    [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]]
}
fn rot_y(a: f32) -> Mat {
    let (s, c) = a.sin_cos();
    [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]]
}
fn rot_z(a: f32) -> Mat {
    let (s, c) = a.sin_cos();
    [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]]
}
fn euler(deg: [f32; 3]) -> Mat {
    let [x, y, z] = deg.map(f32::to_radians);
    mat_mat(&rot_z(z), &mat_mat(&rot_y(y), &rot_x(x)))
}
/// The rotation that turns +Y onto `n` (Rodrigues).
fn align_up(n: [f32; 3]) -> Mat {
    let n = normalize(n);
    if n == [0.0; 3] {
        return IDENTITY;
    }
    let c = n[1];
    if c < -0.9999 {
        return rot_x(PI);
    }
    let axis = [n[2], 0.0, -n[0]];
    let k = 1.0 / (1.0 + c);
    let [x, y, z] = axis;
    [
        [c + x * x * k, x * y * k - z, x * z * k + y],
        [y * x * k + z, c + y * y * k, y * z * k - x],
        [z * x * k - y, z * y * k + x, c + z * z * k],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sound(g: &Geometry) {
        let m = g.to_mesh().unwrap();
        assert!(m.validate().is_empty(), "{:?}", m.validate());
    }

    #[test]
    fn primitives_are_sound_meshes_facing_out() {
        let p = plane(2.0, 3);
        sound(&p);
        assert_eq!(p.faces.len(), 9);
        assert!(p.point_normals().iter().all(|n| n[1] > 0.99));
        let c = cube([1.0, 2.0, 3.0]);
        sound(&c);
        assert!(c.to_mesh().unwrap().is_closed());
        let s = uv_sphere(1.0, 12, 6);
        sound(&s);
        assert!(s.to_mesh().unwrap().is_closed());
        for (p, n) in s.points.iter().zip(s.point_normals()) {
            assert!(p[0] * n[0] + p[1] * n[1] + p[2] * n[2] > 0.5, "normals point out");
        }
        sound(&cross_quads(1.0, 1.0));
    }

    #[test]
    fn subdivide_splits_every_ngon_into_quads_and_stays_sound() {
        let c = subdivide(&cube([1.0; 3]));
        sound(&c);
        assert_eq!(c.faces.len(), 24);
        assert_eq!(c.points.len(), 8 + 12 + 6);
        let s = subdivide(&uv_sphere(1.0, 5, 3));
        sound(&s);
    }

    #[test]
    fn align_turns_up_onto_the_normal() {
        for n in [[0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.3, 0.8, -0.5], [0.0, -1.0, 0.0]] {
            let n = normalize(n);
            let r = mat_mul(&align_up(n), [0.0, 1.0, 0.0]);
            assert!(len3(sub(r, n)) < 1e-4, "{n:?} -> {r:?}");
        }
    }
}
