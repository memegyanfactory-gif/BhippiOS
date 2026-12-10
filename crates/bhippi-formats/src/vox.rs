//! MagicaVoxel `.vox`: models of coloured voxels (SIZE + XYZI chunks), the
//! palette (RGBA), and the scene graph (nTRN transforms with translation
//! and rotation, nGRP groups, nSHP shapes). Each voxel face that touches
//! empty space becomes a quad, coloured from the palette; one voxel is
//! 10 cm, and the file's Z-up turns into the viewer's Y-up.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::ReadError;
use crate::model::{self, Material, Mesh, Model};

/// Size of one voxel in metres.
const VOXEL: f32 = 0.1;

fn err(m: &str) -> ReadError {
    ReadError(format!("Not a valid VOX file: {m}"))
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], ReadError> {
        let end = self.at.checked_add(n).ok_or_else(|| err("truncated"))?;
        let s = self.b.get(self.at..end).ok_or_else(|| err("truncated"))?;
        self.at = end;
        Ok(s)
    }
    fn i32(&mut self) -> Result<i32, ReadError> {
        let b = self.take(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn string(&mut self) -> Result<String, ReadError> {
        let n = usize::try_from(self.i32()?).map_err(|_| err("bad string"))?;
        Ok(String::from_utf8_lossy(self.take(n)?).into_owned())
    }
    fn dict(&mut self) -> Result<HashMap<String, String>, ReadError> {
        let n = self.i32()?.max(0);
        let mut out = HashMap::new();
        for _ in 0..n {
            let k = self.string()?;
            let v = self.string()?;
            out.insert(k, v);
        }
        Ok(out)
    }
}

/// A model placed in the scene: model number, translation, rotation.
type Placement = (usize, [i32; 3], [[i32; 3]; 3]);

struct VoxModel {
    size: [i32; 3],
    voxels: Vec<([i32; 3], u8)>,
}

enum Node {
    Transform { child: i32, translation: [i32; 3], rotation: [[i32; 3]; 3] },
    Group { children: Vec<i32> },
    Shape { models: Vec<i32> },
}

/// MagicaVoxel's packed rotation: a signed permutation matrix (rows).
fn rotation(byte: u8) -> [[i32; 3]; 3] {
    let r0 = (byte & 3) as usize;
    let r1 = ((byte >> 2) & 3) as usize;
    let r2 = 3 - r0 - r1;
    let mut m = [[0; 3]; 3];
    if r0 > 2 || r1 > 2 || r0 == r1 || r2 > 2 {
        return [[1, 0, 0], [0, 1, 0], [0, 0, 1]];
    }
    m[0][r0] = if byte & 16 != 0 { -1 } else { 1 };
    m[1][r1] = if byte & 32 != 0 { -1 } else { 1 };
    m[2][r2] = if byte & 64 != 0 { -1 } else { 1 };
    m
}

pub fn read(path: &Path) -> Result<Model, ReadError> {
    let bytes = std::fs::read(path).map_err(|e| ReadError(e.to_string()))?;
    let mut r = Reader { b: &bytes, at: 0 };
    if r.take(4)? != b"VOX " {
        return Err(err("missing the VOX header"));
    }
    let _version = r.i32()?;
    let mut models: Vec<VoxModel> = Vec::new();
    let mut size = [0; 3];
    let mut palette: Option<Vec<[u8; 4]>> = None;
    let mut nodes: HashMap<i32, Node> = HashMap::new();
    // Chunks are read flat: MAIN's children follow its header directly.
    while r.at + 12 <= bytes.len() {
        let id: [u8; 4] = r.take(4)?.try_into().map_err(|_| err("truncated"))?;
        let content = usize::try_from(r.i32()?).map_err(|_| err("bad chunk size"))?;
        let _children = r.i32()?;
        let start = r.at;
        let end = start
            .checked_add(content)
            .filter(|e| *e <= bytes.len())
            .ok_or_else(|| err("truncated chunk"))?;
        let mut c = Reader { b: &bytes[..end], at: start };
        match &id {
            b"MAIN" => {}
            b"SIZE" => size = [c.i32()?, c.i32()?, c.i32()?],
            b"XYZI" => {
                let n = usize::try_from(c.i32()?).map_err(|_| err("bad voxel count"))?;
                let data = c.take(n.checked_mul(4).ok_or_else(|| err("bad voxel count"))?)?;
                let voxels = data
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|v| ([i32::from(v[0]), i32::from(v[1]), i32::from(v[2])], v[3]))
                    .collect();
                models.push(VoxModel { size, voxels });
            }
            b"RGBA" => {
                let data = c.take(1024)?;
                palette = Some(data.as_chunks::<4>().0.to_vec());
            }
            b"nTRN" => {
                let node = c.i32()?;
                let _attrs = c.dict()?;
                let child = c.i32()?;
                let _reserved = c.i32()?;
                let _layer = c.i32()?;
                let frames = c.i32()?.max(0);
                let mut translation = [0; 3];
                let mut rot = [[1, 0, 0], [0, 1, 0], [0, 0, 1]];
                for f in 0..frames {
                    let d = c.dict()?;
                    if f == 0 {
                        if let Some(t) = d.get("_t") {
                            let v: Vec<i32> =
                                t.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                            if v.len() == 3 {
                                translation = [v[0], v[1], v[2]];
                            }
                        }
                        if let Some(b) = d.get("_r").and_then(|x| x.parse::<u8>().ok()) {
                            rot = rotation(b);
                        }
                    }
                }
                nodes.insert(node, Node::Transform { child, translation, rotation: rot });
            }
            b"nGRP" => {
                let node = c.i32()?;
                let _attrs = c.dict()?;
                let n = c.i32()?.max(0);
                let mut children = Vec::new();
                for _ in 0..n {
                    children.push(c.i32()?);
                }
                nodes.insert(node, Node::Group { children });
            }
            b"nSHP" => {
                let node = c.i32()?;
                let _attrs = c.dict()?;
                let n = c.i32()?.max(0);
                let mut ms = Vec::new();
                for _ in 0..n {
                    ms.push(c.i32()?);
                    let _model_attrs = c.dict()?;
                }
                nodes.insert(node, Node::Shape { models: ms });
            }
            _ => {}
        }
        // MAIN's own content is empty; its children are the next chunks.
        r.at = end;
    }
    if models.is_empty() {
        return Err(err("it holds no voxel models"));
    }
    let mut out = Model::default();
    let palette = palette.unwrap_or_else(|| {
        out.warnings.push("the file has no palette; colours are approximate".into());
        (0..256u32)
            .map(|i| {
                let h = (i * 37 % 256) as f32 / 256.0 * 6.0;
                let x = (1.0 - (h % 2.0 - 1.0).abs()) * 255.0;
                let (r, g, b) = match h as u32 {
                    0 => (255.0, x, 0.0),
                    1 => (x, 255.0, 0.0),
                    2 => (0.0, 255.0, x),
                    3 => (0.0, x, 255.0),
                    4 => (x, 0.0, 255.0),
                    _ => (255.0, 0.0, x),
                };
                [r as u8, g as u8, b as u8, 255]
            })
            .collect()
    });
    // Placements: walk the scene graph from node 0; without one, each model
    // once at the origin.
    let mut placements: Vec<Placement> = Vec::new();
    if nodes.contains_key(&0) {
        walk(&nodes, 0, [0; 3], [[1, 0, 0], [0, 1, 0], [0, 0, 1]], 0, &mut placements);
    } else {
        placements
            .extend((0..models.len()).map(|i| (i, [0; 3], [[1, 0, 0], [0, 1, 0], [0, 0, 1]])));
    }
    let mut material_of: HashMap<u8, usize> = HashMap::new();
    for (mi, translation, rot) in placements {
        let Some(vm) = models.get(mi) else { continue };
        mesh_model(vm, translation, rot, &palette, &mut material_of, &mut out);
    }
    out.source_faces = out.meshes.iter().map(|m| m.indices.len() / 6).sum();
    out.source_quads = out.source_faces;
    Ok(out)
}

fn walk(
    nodes: &HashMap<i32, Node>,
    id: i32,
    t: [i32; 3],
    r: [[i32; 3]; 3],
    depth: usize,
    out: &mut Vec<Placement>,
) {
    if depth > 64 {
        return;
    }
    match nodes.get(&id) {
        Some(Node::Transform { child, translation, rotation }) => {
            // world = parent ∘ this: t' = t + R·translation, R' = R·rotation.
            let moved = mul_v(&r, *translation);
            let t2 = [t[0] + moved[0], t[1] + moved[1], t[2] + moved[2]];
            walk(nodes, *child, t2, mul_m(&r, rotation), depth + 1, out);
        }
        Some(Node::Group { children }) => {
            for c in children {
                walk(nodes, *c, t, r, depth + 1, out);
            }
        }
        Some(Node::Shape { models }) => {
            for m in models {
                if let Ok(m) = usize::try_from(*m) {
                    out.push((m, t, r));
                }
            }
        }
        None => {}
    }
}

fn mul_v(m: &[[i32; 3]; 3], v: [i32; 3]) -> [i32; 3] {
    [0, 1, 2].map(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2])
}

fn mul_m(a: &[[i32; 3]; 3], b: &[[i32; 3]; 3]) -> [[i32; 3]; 3] {
    let mut out = [[0; 3]; 3];
    for (i, row) in out.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().enumerate() {
            *cell = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    out
}

/// The six faces of a unit cube: direction and its four corners (CCW
/// seen from outside), in voxel units from the voxel's minimum corner.
const FACES: [([i32; 3], [[f32; 3]; 4]); 6] = [
    ([1, 0, 0], [[1., 0., 0.], [1., 1., 0.], [1., 1., 1.], [1., 0., 1.]]),
    ([-1, 0, 0], [[0., 0., 0.], [0., 0., 1.], [0., 1., 1.], [0., 1., 0.]]),
    ([0, 1, 0], [[0., 1., 0.], [0., 1., 1.], [1., 1., 1.], [1., 1., 0.]]),
    ([0, -1, 0], [[0., 0., 0.], [1., 0., 0.], [1., 0., 1.], [0., 0., 1.]]),
    ([0, 0, 1], [[0., 0., 1.], [1., 0., 1.], [1., 1., 1.], [0., 1., 1.]]),
    ([0, 0, -1], [[0., 0., 0.], [0., 1., 0.], [1., 1., 0.], [1., 0., 0.]]),
];

fn mesh_model(
    vm: &VoxModel,
    translation: [i32; 3],
    rot: [[i32; 3]; 3],
    palette: &[[u8; 4]],
    material_of: &mut HashMap<u8, usize>,
    out: &mut Model,
) {
    let filled: HashSet<[i32; 3]> = vm.voxels.iter().map(|v| v.0).collect();
    // MagicaVoxel places a model by its centre (rounded down).
    let pivot = [vm.size[0] / 2, vm.size[1] / 2, vm.size[2] / 2].map(|p| p as f32);
    let rf = rot.map(|row| row.map(|x| x as f32));
    // Z-up voxels to the viewer's Y-up, in metres.
    let to_world = |p: [f32; 3]| {
        let q = [0, 1, 2].map(|i| rf[i][0] * p[0] + rf[i][1] * p[1] + rf[i][2] * p[2]);
        let w = [
            q[0] + translation[0] as f32,
            q[1] + translation[1] as f32,
            q[2] + translation[2] as f32,
        ];
        [w[0] * VOXEL, w[2] * VOXEL, -w[1] * VOXEL]
    };
    let mut by_colour: HashMap<u8, Mesh> = HashMap::new();
    for &(p, colour) in &vm.voxels {
        if colour == 0 {
            continue;
        }
        for (dir, corners) in &FACES {
            if filled.contains(&[p[0] + dir[0], p[1] + dir[1], p[2] + dir[2]]) {
                continue;
            }
            let material = *material_of.entry(colour).or_insert_with(|| {
                let c =
                    palette.get(usize::from(colour) - 1).copied().unwrap_or([200, 200, 200, 255]);
                let lin = |b: u8| model::srgb_to_linear(f32::from(b) / 255.0);
                out.materials.push(Material {
                    name: format!("Colour {colour}"),
                    base_color: [lin(c[0]), lin(c[1]), lin(c[2]), f32::from(c[3]) / 255.0],
                    roughness: 0.9,
                    ..Default::default()
                });
                out.materials.len() - 1
            });
            let mesh = by_colour.entry(colour).or_insert_with(|| Mesh {
                name: format!("Voxels {colour}"),
                material: Some(material),
                ..Default::default()
            });
            let base = mesh.positions.len() as u32;
            let n = to_world([dir[0] as f32, dir[1] as f32, dir[2] as f32]);
            let nl = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-12);
            for c in corners {
                let local = [
                    p[0] as f32 + c[0] - pivot[0],
                    p[1] as f32 + c[1] - pivot[1],
                    p[2] as f32 + c[2] - pivot[2],
                ];
                mesh.positions.push(to_world(local));
                mesh.normals.push([n[0] / nl, n[1] / nl, n[2] / nl]);
            }
            // A rotation with a mirror (det −1) flips the winding.
            let det = rot[0][0] * (rot[1][1] * rot[2][2] - rot[1][2] * rot[2][1])
                - rot[0][1] * (rot[1][0] * rot[2][2] - rot[1][2] * rot[2][0])
                + rot[0][2] * (rot[1][0] * rot[2][1] - rot[1][1] * rot[2][0]);
            if det < 0 {
                mesh.indices.extend_from_slice(&[
                    base,
                    base + 2,
                    base + 1,
                    base,
                    base + 3,
                    base + 2,
                ]);
            } else {
                mesh.indices.extend_from_slice(&[
                    base,
                    base + 1,
                    base + 2,
                    base,
                    base + 2,
                    base + 3,
                ]);
            }
        }
    }
    let mut meshes: Vec<(u8, Mesh)> = by_colour.into_iter().collect();
    meshes.sort_by_key(|m| m.0);
    out.meshes.extend(meshes.into_iter().map(|m| m.1));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(id: &[u8; 4], content: &[u8], children: &[u8]) -> Vec<u8> {
        let mut v = id.to_vec();
        v.extend_from_slice(&(content.len() as i32).to_le_bytes());
        v.extend_from_slice(&(children.len() as i32).to_le_bytes());
        v.extend_from_slice(content);
        v.extend_from_slice(children);
        v
    }

    /// A 2×1×1 bar of two voxels: 10 exposed faces (the touching ones hidden).
    pub(crate) fn sample(path: &Path) {
        let mut size = Vec::new();
        for v in [2i32, 1, 1] {
            size.extend_from_slice(&v.to_le_bytes());
        }
        let mut xyzi = 2i32.to_le_bytes().to_vec();
        xyzi.extend_from_slice(&[0, 0, 0, 1, 1, 0, 0, 2]);
        let mut rgba = vec![0u8; 1024];
        rgba[..8].copy_from_slice(&[255, 0, 0, 255, 0, 0, 255, 255]);
        let children =
            [chunk(b"SIZE", &size, &[]), chunk(b"XYZI", &xyzi, &[]), chunk(b"RGBA", &rgba, &[])]
                .concat();
        let mut file = b"VOX ".to_vec();
        file.extend_from_slice(&150i32.to_le_bytes());
        file.extend_from_slice(&chunk(b"MAIN", &[], &children));
        std::fs::write(path, file).unwrap();
    }

    #[test]
    fn two_voxels_make_ten_quads_in_two_colours() {
        let path = std::env::temp_dir().join(format!("bhippi-vox-{}.vox", std::process::id()));
        sample(&path);
        let m = crate::read(&path).unwrap();
        std::fs::remove_file(&path).ok();
        assert_eq!(m.stats.quads, 10);
        assert_eq!(m.stats.triangles, 20);
        assert_eq!(m.materials.len(), 2);
        let (lo, hi) = m.bounds().unwrap();
        assert!((hi[0] - lo[0] - 0.2).abs() < 1e-6, "{lo:?} {hi:?}");
    }

    #[test]
    fn rotation_bytes_unpack() {
        assert_eq!(rotation(4), [[1, 0, 0], [0, 1, 0], [0, 0, 1]]);
        assert_eq!(rotation(4 | 16), [[-1, 0, 0], [0, 1, 0], [0, 0, 1]]);
    }
}
