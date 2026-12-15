//! A Blender mesh from any version: named attributes (since 5.0 in their own
//! storage, before that in custom data layers), the older arrays of loops
//! and polygons, and the faces of Blender 2.62 and before.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use super::file::Item;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Domain {
    Point = 0,
    Edge = 1,
    Face = 2,
    Corner = 3,
}

#[derive(Debug, Clone, Copy)]
struct Face {
    start: usize,
    len: usize,
    material: usize,
    smooth: bool,
}

/// A mesh as the file has it, before modifiers.
#[derive(Debug, Default)]
pub struct Source {
    pub positions: Vec<[f32; 3]>,
    /// The vertex of each face corner.
    corners: Vec<u32>,
    faces: Vec<Face>,
    /// Per corner.
    uvs: Option<Vec<[f32; 2]>>,
    sharp: HashSet<(u32, u32)>,
    /// Edges sharper than this (radians) split the shading.
    auto_smooth: Option<f32>,
    /// Normals given per corner.
    normals: Option<Vec<[f32; 3]>>,
    /// Vertex groups, when the mesh (not the object) names them.
    pub groups: Vec<String>,
    /// Per vertex: vertex group and weight.
    pub weights: Vec<Vec<(usize, f32)>>,
    pub bad_faces: usize,
    /// Custom normals in Blender's packed form, which are not read.
    pub packed_normals: bool,
    pub more_uvs: bool,
    /// Vertex colours, which are not read.
    pub colours: bool,
}

/// One material's part of a mesh, in the object's own space.
#[derive(Debug, Default)]
pub struct Piece {
    pub material: usize,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    /// The mesh vertex each of these came from.
    pub source: Vec<u32>,
}

fn f32s<const N: usize>(bytes: &[u8]) -> Vec<[f32; N]> {
    let v: Vec<f32> = bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
    v.as_chunks::<N>().0.to_vec()
}

fn i32s(bytes: &[u8]) -> Vec<i32> {
    bytes.as_chunks::<4>().0.iter().map(|b| i32::from_le_bytes(*b)).collect()
}

fn count(mesh: &Item, domain: Domain) -> usize {
    let field = match domain {
        Domain::Point => "totvert",
        Domain::Edge => "totedge",
        Domain::Face => "totpoly",
        Domain::Corner => "totloop",
    };
    usize::try_from(mesh.int(field)).unwrap_or(0)
}

/// An attribute of the storage Blender 5.0 introduced.
struct Stored<'a> {
    name: String,
    kind: i64,
    domain: i64,
    item: Item<'a>,
}

fn stored<'a>(mesh: &Item<'a>) -> Vec<Stored<'a>> {
    let list = mesh.sub("attribute_storage").and_then(|s| s.follow("dna_attributes"));
    list.into_iter()
        .flat_map(|l| l.iter())
        .map(|item| Stored {
            name: item.text("name"),
            kind: item.int("data_type"),
            domain: item.int("domain"),
            item,
        })
        .collect()
}

impl<'a> Stored<'a> {
    /// `n` values of `size` bytes (one value may stand for all).
    fn values(&self, n: usize, size: usize) -> Option<Cow<'a, [u8]>> {
        let bytes = self.item.follow("data")?.first()?.follow("data")?.bytes;
        if self.item.int("storage_type") == 1 {
            // The count is the mesh's own word: no more than it could index.
            let n = (n <= 1 << 28).then_some(n)?;
            return Some(Cow::Owned(bytes.get(..size)?.repeat(n)));
        }
        bytes.get(..n.checked_mul(size)?).map(Cow::Borrowed)
    }
}

fn layers<'a>(mesh: &Item<'a>, domain: Domain) -> Vec<Item<'a>> {
    let field = match domain {
        Domain::Point => "vdata",
        Domain::Edge => "edata",
        Domain::Face => "pdata",
        Domain::Corner => "ldata",
    };
    let Some(data) = mesh.sub(field) else { return Vec::new() };
    let n = usize::try_from(data.int("totlayer")).unwrap_or(0);
    data.follow("layers").into_iter().flat_map(|l| l.iter()).take(n).collect()
}

fn attribute<'a>(
    mesh: &Item<'a>,
    domain: Domain,
    name: &str,
    size: usize,
) -> Option<Cow<'a, [u8]>> {
    let n = count(mesh, domain);
    let of_domain = |a: &&Stored| a.name == name && a.domain == domain as i64;
    if let Some(found) = stored(mesh).iter().find(of_domain) {
        return found.values(n, size);
    }
    let layer = layers(mesh, domain).into_iter().find(|l| l.text("name") == name)?;
    layer.follow("data")?.bytes.get(..n.checked_mul(size)?).map(Cow::Borrowed)
}

/// Custom data layer types.
const CD_DEFORM: i64 = 2;
const CD_LOOP_UV: i64 = 16;
const CD_CUSTOM_NORMAL: i64 = 41;
const CD_FLOAT2: i64 = 49;

/// UVs per corner, of the map renders use; and whether there are others.
fn uvs(mesh: &Item) -> (Option<Vec<[f32; 2]>>, bool) {
    const FLOAT2: i64 = 6;
    let n = count(mesh, Domain::Corner);
    let stored = stored(mesh);
    let maps: Vec<_> =
        stored.iter().filter(|a| a.kind == FLOAT2 && a.domain == Domain::Corner as i64).collect();
    if let Some(first) = maps.first() {
        let chosen = ["default_uv_map_attribute", "active_uv_map_attribute"]
            .iter()
            .map(|field| mesh.text(field))
            .find_map(|want| maps.iter().find(|a| a.name == want))
            .unwrap_or(first);
        return (chosen.values(n, 8).map(|b| f32s(&b)), maps.len() > 1);
    }
    let layers = layers(mesh, Domain::Corner);
    for ty in [CD_FLOAT2, CD_LOOP_UV] {
        let maps: Vec<_> = layers.iter().filter(|l| l.int("type") == ty).collect();
        let Some(first) = maps.first() else { continue };
        let chosen = maps.get(first.int("active_rnd").max(0) as usize).unwrap_or(first);
        let values = chosen.follow("data").and_then(|items| {
            if ty == CD_FLOAT2 {
                return Some(f32s(items.bytes.get(..n.checked_mul(8)?)?));
            }
            Some(items.iter().take(n).filter_map(|i| i.f32s("uv")).collect())
        });
        return (values, maps.len() > 1);
    }
    let old = mesh.follow("mloopuv");
    (old.map(|items| items.iter().take(n).filter_map(|i| i.f32s("uv")).collect()), false)
}

fn has_colours(mesh: &Item) -> bool {
    // Stored attributes: bytes or floats; layers: loop bytes, bytes, floats.
    stored(mesh).iter().any(|a| matches!(a.kind, 9 | 10))
        || [Domain::Point, Domain::Corner]
            .iter()
            .flat_map(|d| layers(mesh, *d))
            .any(|l| matches!(l.int("type"), 17 | 47))
        || mesh.pointer("mloopcol") != 0
}

fn edge(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

impl Source {
    /// `version`: of the Blender that wrote the file (405 for 4.5).
    pub fn read(mesh: &Item, version: u32) -> Option<Self> {
        let points = count(mesh, Domain::Point);
        if points == 0 {
            return Some(Self::default());
        }
        let positions: Vec<[f32; 3]> = match attribute(mesh, Domain::Point, "position", 12) {
            Some(bytes) => f32s(&bytes),
            None => {
                let verts = mesh.follow("mvert")?;
                verts.iter().take(points).filter_map(|v| v.f32s("co")).collect()
            }
        };
        if positions.len() != points {
            return None;
        }
        let mut out = Self { positions, ..Self::default() };
        out.read_faces(mesh);
        out.read_edges(mesh, version);
        let corners = out.corners.len();
        if out.uvs.is_none() {
            let (uvs, more) = uvs(mesh);
            out.uvs = uvs.filter(|v| v.len() == corners && corners > 0);
            out.more_uvs = more;
        }
        out.normals = attribute(mesh, Domain::Corner, "custom_normal", 12)
            .map(|b| f32s(&b))
            .filter(|n| n.len() == corners);
        out.packed_normals = out.normals.is_none()
            && (attribute(mesh, Domain::Corner, "custom_normal", 4).is_some()
                || layers(mesh, Domain::Corner)
                    .iter()
                    .any(|l| l.int("type") == CD_CUSTOM_NORMAL && l.pointer("data") != 0));
        out.colours = has_colours(mesh);
        out.read_weights(mesh);
        Some(out)
    }

    fn read_faces(&mut self, mesh: &Item) {
        let faces = count(mesh, Domain::Face);
        let materials = attribute(mesh, Domain::Face, "material_index", 4).map(|b| i32s(&b));
        let sharp = attribute(mesh, Domain::Face, "sharp_face", 1);
        let material = |i: usize| materials.as_ref().map(|m| m[i].max(0) as usize);
        let mut list: Vec<Face> = Vec::new();
        let offsets = mesh.follow("poly_offset_indices").map(|o| o.i32s()).unwrap_or_default();
        if offsets.len() > faces && faces > 0 {
            list.extend(offsets.windows(2).take(faces).enumerate().map(|(i, w)| Face {
                start: w[0].max(0) as usize,
                len: w[1].saturating_sub(w[0]).max(0) as usize,
                material: material(i).unwrap_or(0),
                smooth: sharp.as_ref().is_none_or(|s| s[i] == 0),
            }));
        } else if let Some(polys) = mesh.follow("mpoly") {
            list.extend(polys.iter().take(faces).enumerate().map(|(i, p)| Face {
                start: p.int("loopstart").max(0) as usize,
                len: p.int("totloop").max(0) as usize,
                material: material(i).unwrap_or(p.int("mat_nr").max(0) as usize),
                smooth: p.int("flag") & 1 != 0,
            }));
        } else {
            return self.read_old_faces(mesh);
        }
        self.corners = match attribute(mesh, Domain::Corner, ".corner_vert", 4) {
            Some(bytes) => i32s(&bytes).iter().map(|v| *v as u32).collect(),
            None => mesh
                .follow("mloop")
                .into_iter()
                .flat_map(|l| l.iter())
                .take(count(mesh, Domain::Corner))
                .map(|l| l.int("v") as u32)
                .collect(),
        };
        self.keep_good(list);
    }

    /// Blender 2.62 and before: faces of three or four vertices.
    fn read_old_faces(&mut self, mesh: &Item) {
        let n = usize::try_from(mesh.int("totface")).unwrap_or(0);
        let uv = mesh.follow("mtface").filter(|u| u.len() >= n);
        let mut uvs = Vec::new();
        let mut list = Vec::new();
        for (i, f) in mesh.follow("mface").into_iter().flat_map(|l| l.iter()).take(n).enumerate() {
            let v: [u32; 4] = ["v1", "v2", "v3", "v4"].map(|k| f.int(k) as u32);
            // Vertex 0 never comes last in a quad: 0 there means a triangle.
            let len = if v[3] == 0 { 3 } else { 4 };
            list.push(Face {
                start: self.corners.len(),
                len,
                material: f.int("mat_nr").max(0) as usize,
                smooth: f.int("flag") & 1 != 0,
            });
            self.corners.extend_from_slice(&v[..len]);
            let of_face = uv.and_then(|u| u.get(i)?.f32s::<8>("uv")).unwrap_or_default();
            uvs.extend_from_slice(&of_face.as_chunks::<2>().0[..len]);
        }
        self.uvs = uv.map(|_| uvs);
        self.keep_good(list);
    }

    fn keep_good(&mut self, list: Vec<Face>) {
        let points = self.positions.len() as u32;
        let good = |f: &&Face| {
            let corners = f.start.checked_add(f.len).and_then(|e| self.corners.get(f.start..e));
            f.len >= 3 && corners.is_some_and(|c| c.iter().all(|v| *v < points))
        };
        self.faces = list.iter().filter(good).copied().collect();
        self.bad_faces = list.len() - self.faces.len();
    }

    fn read_edges(&mut self, mesh: &Item, version: u32) {
        const AUTO_SMOOTH: i64 = 1 << 5;
        const SHARP: i64 = 1 << 9;
        // Until 4.0, sharp edges counted only with "auto smooth" on.
        if version < 401 {
            if mesh.int("flag") & AUTO_SMOOTH == 0 {
                return;
            }
            let angle = mesh.f32("smoothresh").unwrap_or(std::f32::consts::PI);
            // Long ago this was a whole number of degrees.
            self.auto_smooth = Some(if angle > 3.2 { angle.to_radians() } else { angle });
        }
        let n = count(mesh, Domain::Edge);
        let old = mesh.follow("medge");
        for e in old.into_iter().flat_map(|e| e.iter()).take(n) {
            if e.int("flag") & SHARP != 0 {
                self.sharp.insert(edge(e.int("v1") as u32, e.int("v2") as u32));
            }
        }
        if let Some(sharp) = attribute(mesh, Domain::Edge, "sharp_edge", 1)
            && let Some(pairs) = attribute(mesh, Domain::Edge, ".edge_verts", 8)
        {
            let pairs = i32s(&pairs);
            let sharp = pairs.as_chunks::<2>().0.iter().zip(sharp.iter()).filter(|p| *p.1 != 0);
            self.sharp.extend(sharp.map(|(p, _)| edge(p[0] as u32, p[1] as u32)));
        }
    }

    fn read_weights(&mut self, mesh: &Item) {
        self.groups = mesh.list("vertex_group_names").iter().map(|g| g.text("name")).collect();
        let layer = layers(mesh, Domain::Point).into_iter().find(|l| l.int("type") == CD_DEFORM);
        let verts = layer.and_then(|l| l.follow("data")).or_else(|| mesh.follow("dvert"));
        let Some(verts) = verts else { return };
        let of_vertex = |v: Item| {
            let n = usize::try_from(v.int("totweight")).unwrap_or(0);
            let list = v.follow("dw");
            list.into_iter()
                .flat_map(|l| l.iter())
                .take(n)
                .filter_map(|w| Some((usize::try_from(w.int("def_nr")).ok()?, w.f32("weight")?)))
                .collect()
        };
        self.weights = verts.iter().take(self.positions.len()).map(of_vertex).collect();
        self.weights.resize(self.positions.len(), Vec::new());
    }

    /// Faces, and how many have four corners.
    pub fn face_count(&self) -> (usize, usize) {
        (self.faces.len(), self.faces.iter().filter(|f| f.len == 4).count())
    }

    fn face_points(&self, f: &Face) -> Vec<[f32; 3]> {
        self.corners[f.start..f.start + f.len].iter().map(|v| self.positions[*v as usize]).collect()
    }

    /// A normal per corner: flat faces keep their own; corners of smooth
    /// faces around a vertex share one, up to sharp edges and flat faces.
    fn corner_normals(&self) -> Vec<[f32; 3]> {
        if let Some(given) = &self.normals {
            return given.iter().map(|n| unit(*n)).collect();
        }
        let flat: Vec<[f32; 3]> =
            self.faces.iter().map(|f| face_normal(&self.face_points(f))).collect();
        let mut groups = Groups((0..self.corners.len() as u32).collect());
        // Edge → the first face on it, and that face's corners at its ends.
        let mut edges: HashMap<(u32, u32), (usize, u32, u32)> = HashMap::new();
        let limit = self.auto_smooth.map_or(-2.0, f32::cos);
        for (i, f) in self.faces.iter().enumerate() {
            for k in 0..f.len {
                let (a, b) = (f.start + k, f.start + (k + 1) % f.len);
                let key = edge(self.corners[a], self.corners[b]);
                let turned = self.corners[a] != key.0;
                let (low, high) = if turned { (b as u32, a as u32) } else { (a as u32, b as u32) };
                let Some(&(other, other_low, other_high)) = edges.get(&key) else {
                    edges.insert(key, (i, low, high));
                    continue;
                };
                let cos: f32 = (0..3).map(|c| flat[i][c] * flat[other][c]).sum();
                let both_smooth = f.smooth && self.faces[other].smooth;
                if both_smooth && cos >= limit && !self.sharp.contains(&key) {
                    groups.join(low, other_low);
                    groups.join(high, other_high);
                }
            }
        }
        // Faces count by their angle at the vertex.
        let mut sums = vec![[0.0f32; 3]; self.corners.len()];
        for (f, n) in self.faces.iter().zip(&flat) {
            let p = self.face_points(f);
            for k in 0..f.len {
                let angle = corner_angle(p[(k + f.len - 1) % f.len], p[k], p[(k + 1) % f.len]);
                let sum = &mut sums[groups.root((f.start + k) as u32) as usize];
                (0..3).for_each(|c| sum[c] += n[c] * angle);
            }
        }
        let mut out = vec![[0.0f32; 3]; self.corners.len()];
        for (f, n) in self.faces.iter().zip(&flat) {
            for c in f.start..f.start + f.len {
                let sum = sums[groups.root(c as u32) as usize];
                out[c] = if f.smooth && sum != [0.0; 3] { unit(sum) } else { *n };
            }
        }
        out
    }

    /// Triangles per material, vertices split where normal or UV differ.
    pub fn pieces(&self) -> Vec<Piece> {
        type Key = (u32, [u32; 3], [u32; 2]);
        let normals = self.corner_normals();
        let mut pieces: Vec<(Piece, HashMap<Key, u32>)> = Vec::new();
        let mut of_material: HashMap<usize, usize> = HashMap::new();
        for f in &self.faces {
            let at = *of_material.entry(f.material).or_insert_with(|| {
                let piece = Piece { material: f.material, ..Piece::default() };
                pieces.push((piece, HashMap::new()));
                pieces.len() - 1
            });
            let (piece, seen) = &mut pieces[at];
            let mut ids = Vec::with_capacity(f.len);
            for c in f.start..f.start + f.len {
                let (v, n) = (self.corners[c], normals[c]);
                let uv = self.uvs.as_ref().map_or([0.0; 2], |u| u[c]);
                let key = (v, n.map(f32::to_bits), uv.map(f32::to_bits));
                let id = *seen.entry(key).or_insert_with(|| {
                    piece.positions.push(self.positions[v as usize]);
                    piece.normals.push(n);
                    if self.uvs.is_some() {
                        piece.uvs.push([uv[0], 1.0 - uv[1]]);
                    }
                    piece.source.push(v);
                    (piece.positions.len() - 1) as u32
                });
                ids.push(id);
            }
            for t in triangulate(&self.face_points(f)) {
                piece.indices.extend(t.map(|i| ids[i]));
            }
        }
        pieces.into_iter().map(|p| p.0).collect()
    }
}

/// Corners that share a normal (a union-find).
struct Groups(Vec<u32>);

impl Groups {
    fn root(&mut self, mut i: u32) -> u32 {
        while self.0[i as usize] != i {
            self.0[i as usize] = self.0[self.0[i as usize] as usize];
            i = self.0[i as usize];
        }
        i
    }

    fn join(&mut self, a: u32, b: u32) {
        let (a, b) = (self.root(a), self.root(b));
        self.0[a as usize] = b;
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn unit(v: [f32; 3]) -> [f32; 3] {
    let len = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if len > 1e-20 && len.is_finite() { v.map(|x| x / len) } else { [0.0, 0.0, 1.0] }
}

/// Newell's normal: right for any polygon, flat or not.
fn face_normal(p: &[[f32; 3]]) -> [f32; 3] {
    let mut n = [0.0f32; 3];
    // Around the first point, so far-away faces keep their precision.
    for i in 0..p.len() {
        let (a, b) = (sub(p[i], p[0]), sub(p[(i + 1) % p.len()], p[0]));
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    unit(n)
}

fn corner_angle(before: [f32; 3], at: [f32; 3], after: [f32; 3]) -> f32 {
    let (a, b) = (unit(sub(before, at)), unit(sub(after, at)));
    let dot: f32 = (0..3).map(|i| a[i] * b[i]).sum();
    dot.clamp(-1.0, 1.0).acos()
}

/// A polygon's triangles (corner numbers), by cutting off ears, so hollow
/// polygons come out right. Convex ones become a fan.
pub fn triangulate(p: &[[f32; 3]]) -> Vec<[usize; 3]> {
    let n = p.len();
    if n <= 3 {
        return if n == 3 { vec![[0, 1, 2]] } else { Vec::new() };
    }
    let normal = face_normal(p);
    // Seen along the axis the polygon faces most.
    let axis = (0..3).max_by(|a, b| normal[*a].abs().total_cmp(&normal[*b].abs())).unwrap_or(2);
    let (x, y) = ((axis + 1) % 3, (axis + 2) % 3);
    let flat: Vec<[f32; 2]> = p
        .iter()
        .map(|q| {
            let d = sub(*q, p[0]);
            if normal[axis] < 0.0 { [d[y], d[x]] } else { [d[x], d[y]] }
        })
        .collect();
    let area = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let mut left: Vec<usize> = (0..n).collect();
    let mut out = Vec::with_capacity(n - 2);
    while left.len() > 3 {
        let m = left.len();
        let ear = (1..=m).map(|k| k % m).find(|&k| {
            let (a, b, c) = (flat[left[(k + m - 1) % m]], flat[left[k]], flat[left[(k + 1) % m]]);
            // It bends outwards, and no other corner lies in it.
            area(a, b, c) > 0.0
                && left.iter().map(|i| flat[*i]).all(|q| {
                    q == a
                        || q == b
                        || q == c
                        || area(a, b, q) < 0.0
                        || area(b, c, q) < 0.0
                        || area(c, a, q) < 0.0
                })
        });
        // Crossing or squashed polygons: any corner will do.
        let k = ear.unwrap_or(1);
        out.push([left[(k + m - 1) % m], left[k], left[(k + 1) % m]]);
        left.remove(k);
    }
    out.push([left[0], left[1], left[2]]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(p: &[[f32; 3]], t: &[[usize; 3]]) -> f32 {
        t.iter()
            .map(|t| {
                let (a, b) = (sub(p[t[1]], p[t[0]]), sub(p[t[2]], p[t[0]]));
                (a[0] * b[1] - a[1] * b[0]) / 2.0
            })
            .inspect(|a| assert!(*a >= 0.0, "a triangle is turned over"))
            .sum()
    }

    #[test]
    fn hollow_polygons_are_cut_without_overlap() {
        // An L, an arrow (its first corner is the hollow one), and a comb.
        let l =
            [[0., 0., 0.], [2., 0., 0.], [2., 1., 0.], [1., 1., 0.], [1., 2., 0.], [0., 2., 0.]];
        assert_eq!(area(&l, &triangulate(&l)), 3.0);
        let arrow = [[0., 0., 0.], [-1., -1., 0.], [2., 0., 0.], [-1., 1., 0.]];
        assert_eq!(area(&arrow, &triangulate(&arrow)), 2.0);
        let mut comb = vec![[0., 0., 0.], [9., 0., 0.]];
        for i in (0..9).rev() {
            comb.push([i as f32 + 0.75, 3.0, 0.0]);
            comb.push([i as f32 + 0.5, 1.0, 0.0]);
        }
        let shoelace: f32 = (0..comb.len())
            .map(|i| {
                let (a, b) = (comb[i], comb[(i + 1) % comb.len()]);
                (a[0] * b[1] - b[0] * a[1]) / 2.0
            })
            .sum();
        let t = triangulate(&comb);
        assert_eq!(t.len(), comb.len() - 2);
        assert!((area(&comb, &t) - shoelace).abs() < 1e-3);
    }

    /// Two faces meeting at a right angle.
    fn fold(smooth: bool) -> Source {
        let face = |start| Face { start, len: 4, material: start / 4, smooth };
        Source {
            positions: vec![
                [0., 0., 0.],
                [1., 0., 0.],
                [1., 1., 0.],
                [0., 1., 0.],
                [1., 0., -1.],
                [1., 1., -1.],
            ],
            corners: vec![0, 1, 2, 3, 1, 4, 5, 2],
            faces: vec![face(0), face(4)],
            ..Source::default()
        }
    }

    #[test]
    fn shading_splits_at_flat_faces_sharp_edges_and_steep_angles() {
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let at_fold = |s: &Source| s.corner_normals()[1];
        assert_eq!(at_fold(&fold(false)), [0.0, 0.0, 1.0]);
        let n = at_fold(&fold(true));
        assert!((n[0] - half).abs() < 1e-5 && (n[2] - half).abs() < 1e-5, "{n:?}");
        let sharp = Source { sharp: HashSet::from([(1, 2)]), ..fold(true) };
        assert_eq!(at_fold(&sharp), [0.0, 0.0, 1.0]);
        let steep = |degrees: f32| Source { auto_smooth: Some(degrees.to_radians()), ..fold(true) };
        assert_eq!(at_fold(&steep(60.0)), [0.0, 0.0, 1.0]);
        assert_eq!(at_fold(&steep(100.0)), n);
        // One piece per material, the shared edge in both.
        let pieces = fold(true).pieces();
        assert_eq!(pieces.iter().map(|p| p.material).collect::<Vec<_>>(), [0, 1]);
        assert!(pieces.iter().all(|p| p.positions.len() == 4 && p.indices.len() == 6));
    }
}
