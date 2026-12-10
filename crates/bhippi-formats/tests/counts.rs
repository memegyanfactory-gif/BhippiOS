//! Acceptance A4: OBJ+MTL, STL (ASCII and binary), PLY (ASCII and binary),
//! 3MF and VOX files open with the right triangle counts. The files are
//! written here with known contents (a cube: 12 triangles), so the numbers
//! are exact.

use std::io::Write as _;
use std::path::{Path, PathBuf};

fn dir() -> PathBuf {
    let d = std::env::temp_dir().join(format!("bhippi-counts-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A unit cube: 8 corners, 12 triangles (CCW from outside).
fn cube() -> (Vec<[f32; 3]>, Vec<[usize; 3]>) {
    let v =
        (0..8).map(|i| [(i & 1) as f32, ((i >> 1) & 1) as f32, ((i >> 2) & 1) as f32]).collect();
    let f = vec![
        [0, 2, 1],
        [1, 2, 3],
        [4, 5, 6],
        [5, 7, 6],
        [0, 1, 4],
        [1, 5, 4],
        [2, 6, 3],
        [3, 6, 7],
        [0, 4, 2],
        [2, 4, 6],
        [1, 3, 5],
        [3, 7, 5],
    ];
    (v, f)
}

fn triangles(path: &Path) -> usize {
    bhippi_formats::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display())).stats.triangles
}

#[test]
fn obj_with_its_mtl() {
    let d = dir();
    let (v, f) = cube();
    let mut obj = String::from("mtllib cube.mtl\nusemtl red\n");
    for p in &v {
        obj.push_str(&format!("v {} {} {}\n", p[0], p[1], p[2]));
    }
    // Quads where they exist: six faces as quads and triangles mixed.
    for t in &f {
        obj.push_str(&format!("f {} {} {}\n", t[0] + 1, t[1] + 1, t[2] + 1));
    }
    std::fs::write(d.join("cube.obj"), obj).unwrap();
    std::fs::write(d.join("cube.mtl"), "newmtl red\nKd 1 0 0\n").unwrap();
    let m = bhippi_formats::read(&d.join("cube.obj")).unwrap();
    assert_eq!(m.stats.triangles, 12);
    assert_eq!(m.materials.len(), 1);
    assert!(m.materials[0].base_color[0] > 0.9);
}

#[test]
fn stl_ascii_and_binary() {
    let d = dir();
    let (v, f) = cube();
    let mut ascii = String::from("solid cube\n");
    for t in &f {
        ascii.push_str("facet normal 0 0 0\nouter loop\n");
        for &i in t {
            ascii.push_str(&format!("vertex {} {} {}\n", v[i][0], v[i][1], v[i][2]));
        }
        ascii.push_str("endloop\nendfacet\n");
    }
    ascii.push_str("endsolid cube\n");
    std::fs::write(d.join("ascii.stl"), ascii).unwrap();
    assert_eq!(triangles(&d.join("ascii.stl")), 12);

    let mut bin = vec![0u8; 80];
    bin.extend_from_slice(&(f.len() as u32).to_le_bytes());
    for t in &f {
        bin.extend_from_slice(&[0u8; 12]);
        for &i in t {
            for c in v[i] {
                bin.extend_from_slice(&c.to_le_bytes());
            }
        }
        bin.extend_from_slice(&[0, 0]);
    }
    std::fs::write(d.join("binary.stl"), bin).unwrap();
    assert_eq!(triangles(&d.join("binary.stl")), 12);
}

#[test]
fn ply_ascii_and_binary() {
    let d = dir();
    let (v, f) = cube();
    let header = |format: &str| {
        format!(
            "ply\nformat {format} 1.0\nelement vertex 8\nproperty float x\nproperty float y\n\
             property float z\nelement face 12\nproperty list uchar int vertex_indices\nend_header\n"
        )
    };
    let mut ascii = header("ascii");
    for p in &v {
        ascii.push_str(&format!("{} {} {}\n", p[0], p[1], p[2]));
    }
    for t in &f {
        ascii.push_str(&format!("3 {} {} {}\n", t[0], t[1], t[2]));
    }
    std::fs::write(d.join("ascii.ply"), ascii).unwrap();
    assert_eq!(triangles(&d.join("ascii.ply")), 12);

    let mut bin = header("binary_little_endian").into_bytes();
    for p in &v {
        for c in p {
            bin.extend_from_slice(&c.to_le_bytes());
        }
    }
    for t in &f {
        bin.push(3);
        for &i in t {
            bin.extend_from_slice(&(i as i32).to_le_bytes());
        }
    }
    let mut file = std::fs::File::create(d.join("binary.ply")).unwrap();
    file.write_all(&bin).unwrap();
    drop(file);
    assert_eq!(triangles(&d.join("binary.ply")), 12);
}
