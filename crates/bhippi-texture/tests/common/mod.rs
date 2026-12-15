//! Test shapes.
#![allow(dead_code)]

use bhippi_geom::Mesh;

/// Points and faces.
pub type Shape = (Vec<[f32; 3]>, Vec<Vec<u32>>);

/// Axis-aligned box from `lo` to `hi`, faces wound outward.
pub fn cuboid(lo: [f32; 3], hi: [f32; 3]) -> Shape {
    let p =
        |x: usize, y: usize, z: usize| [[lo[0], hi[0]][x], [lo[1], hi[1]][y], [lo[2], hi[2]][z]];
    let pts = vec![
        p(0, 0, 0),
        p(1, 0, 0),
        p(1, 1, 0),
        p(0, 1, 0),
        p(0, 0, 1),
        p(1, 0, 1),
        p(1, 1, 1),
        p(0, 1, 1),
    ];
    let faces = vec![
        vec![0, 3, 2, 1],
        vec![4, 5, 6, 7],
        vec![0, 1, 5, 4],
        vec![2, 3, 7, 6],
        vec![1, 2, 6, 5],
        vec![0, 4, 7, 3],
    ];
    (pts, faces)
}

pub fn cube() -> Mesh {
    let (p, f) = cuboid([-0.5; 3], [0.5; 3]);
    Mesh::build(&p, &f).unwrap()
}

/// Several shells in one mesh.
pub fn merge(parts: &[Shape]) -> Mesh {
    let (mut pts, mut faces) = (Vec::new(), Vec::new());
    for (p, f) in parts {
        let base = pts.len() as u32;
        pts.extend_from_slice(p);
        faces.extend(f.iter().map(|face| face.iter().map(|i| i + base).collect::<Vec<_>>()));
    }
    Mesh::build(&pts, &faces).unwrap()
}

/// A grid of `n × n` quads over `[−s, s]²` in the XY plane at height
/// `z(x, y)`, facing +Z.
pub fn grid_pts(n: u32, s: f32, z: impl Fn(f32, f32) -> f32) -> Shape {
    let mut pts = Vec::new();
    for j in 0..=n {
        for i in 0..=n {
            let x = -s + 2.0 * s * i as f32 / n as f32;
            let y = -s + 2.0 * s * j as f32 / n as f32;
            pts.push([x, y, z(x, y)]);
        }
    }
    let mut faces = Vec::new();
    for j in 0..n {
        for i in 0..n {
            let a = j * (n + 1) + i;
            faces.push(vec![a, a + 1, a + n + 2, a + n + 1]);
        }
    }
    (pts, faces)
}

pub fn grid(n: u32, s: f32, z: impl Fn(f32, f32) -> f32) -> Mesh {
    let (p, f) = grid_pts(n, s, z);
    Mesh::build(&p, &f).unwrap()
}

/// A latitude/longitude sphere: `seg` around, `rings` from pole to pole.
pub fn sphere_pts(seg: u32, rings: u32, r: f32, c: [f32; 3]) -> Shape {
    use std::f32::consts::PI;
    let mut pts = vec![[c[0], c[1] + r, c[2]]];
    for k in 1..rings {
        let th = PI * k as f32 / rings as f32;
        for i in 0..seg {
            let ph = 2.0 * PI * i as f32 / seg as f32;
            pts.push([
                c[0] + r * th.sin() * ph.cos(),
                c[1] + r * th.cos(),
                c[2] - r * th.sin() * ph.sin(),
            ]);
        }
    }
    pts.push([c[0], c[1] - r, c[2]]);
    let bottom = pts.len() as u32 - 1;
    let ring = |k: u32, i: u32| 1 + (k - 1) * seg + i % seg;
    let mut faces = Vec::new();
    for i in 0..seg {
        faces.push(vec![0, ring(1, i), ring(1, i + 1)]);
    }
    for k in 1..rings - 1 {
        for i in 0..seg {
            faces.push(vec![ring(k, i), ring(k + 1, i), ring(k + 1, i + 1), ring(k, i + 1)]);
        }
    }
    for i in 0..seg {
        faces.push(vec![ring(rings - 1, i), bottom, ring(rings - 1, i + 1)]);
    }
    (pts, faces)
}

pub fn sphere(seg: u32, rings: u32) -> Mesh {
    let (p, f) = sphere_pts(seg, rings, 1.0, [0.0; 3]);
    Mesh::build(&p, &f).unwrap()
}

/// A torus around Y.
pub fn torus(seg: u32, tube: u32, big: f32, small: f32) -> Mesh {
    use std::f32::consts::TAU;
    let mut pts = Vec::new();
    for i in 0..seg {
        let a = TAU * i as f32 / seg as f32;
        for j in 0..tube {
            let b = TAU * j as f32 / tube as f32;
            let r = big + small * b.cos();
            pts.push([r * a.cos(), small * b.sin(), -r * a.sin()]);
        }
    }
    let id = |i: u32, j: u32| (i % seg) * tube + j % tube;
    let mut faces = Vec::new();
    for i in 0..seg {
        for j in 0..tube {
            faces.push(vec![id(i, j), id(i + 1, j), id(i + 1, j + 1), id(i, j + 1)]);
        }
    }
    Mesh::build(&pts, &faces).unwrap()
}

/// A test prop with flat faces, hard edges, a cavity, thin parts and a round
/// part: a crate with a smaller block on it, a thin fin and a ball.
pub fn prop() -> Mesh {
    merge(&[
        cuboid([-0.6, 0.0, -0.6], [0.6, 0.7, 0.6]),
        cuboid([-0.55, 0.7, -0.5], [-0.05, 1.05, 0.5]),
        cuboid([0.05, 0.7, -0.5], [0.55, 1.0, -0.42]),
        sphere_pts(40, 20, 0.26, [0.28, 0.955, 0.12]),
    ])
}

/// Compares with `tests/golden/<name>.png`: mean difference at most `mean`,
/// and at most 1 texel in 200 further off than 0.08. `BHIPPI_BLESS=1` writes
/// the file instead (look at it before committing it).
pub fn golden(name: &str, img: &bhippi_texture::Image, mean: f32) {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/golden/{name}.png"));
    if std::env::var_os("BHIPPI_BLESS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        bhippi_texture::export::write_png(img, &path).unwrap();
        return;
    }
    let file = std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut reader = png::Decoder::new(std::io::BufReader::new(file)).read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!((info.width, info.height), (img.width, img.height), "{name}");
    let n = img.channels as usize;
    let (mut sum, mut far) = (0.0f64, 0usize);
    for (t, texel) in img.data.chunks(n).enumerate() {
        let worst = (0..n)
            .map(|c| (texel[c].clamp(0.0, 1.0) - buf[t * n + c] as f32 / 255.0).abs())
            .fold(0.0f32, f32::max);
        sum += worst as f64;
        far += usize::from(worst > 0.08);
    }
    let got = sum / img.texels() as f64;
    assert!(got <= mean as f64, "{name}: mean difference {got}");
    assert!(far * 200 <= img.texels(), "{name}: {far} texels differ clearly");
}
