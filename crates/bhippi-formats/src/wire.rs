//! A compact binary form of a [`Model`], to pass a model read in a worker
//! process back to the app (and to cache it). Little-endian, lengths as
//! u64, floats as raw bits; a magic and version up front. Decoding checks
//! every length against what is left, so a damaged buffer is an error,
//! never a panic or a huge allocation.

use crate::ReadError;
use crate::lamps::{Lamp, LampFunction, LampLight, LampShape, LampSide};
use crate::model::{
    Bone, Clip, Like, Material, Mesh, Model, Morph, MorphChannel, MorphShape, Skin, Stats, Surface,
    Texture, Track, WeightTrack,
};
use crate::motion::{Aim, Belt, Follow, Move, MoveKind, Viewpoint};

const MAGIC: &[u8; 4] = b"BHMD";
const VERSION: u32 = 13;
/// Changes whenever the encoding or what readers produce changes (cache keys use it).
pub const FORMAT_TAG: &str = "bhmd-13-tiles-2026-12-30";

type M4 = [[f32; 4]; 4];

struct W(Vec<u8>);

impl W {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn len(&mut self, n: usize) {
        self.u64(n as u64);
    }
    fn f32(&mut self, v: f32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn str(&mut self, s: &str) {
        self.bytes(s.as_bytes());
    }
    fn bytes(&mut self, b: &[u8]) {
        self.len(b.len());
        self.0.extend_from_slice(b);
    }
    fn opt(&mut self, v: Option<usize>) {
        match v {
            Some(v) => {
                self.u8(1);
                self.u64(v as u64);
            }
            None => self.u8(0),
        }
    }
    fn floats<const N: usize>(&mut self, v: &[[f32; N]]) {
        self.len(v.len());
        self.0.reserve(v.len() * N * 4);
        for a in v {
            for x in a {
                self.f32(*x);
            }
        }
    }
    fn m4s(&mut self, v: &[M4]) {
        self.len(v.len());
        for m in v {
            for c in m {
                for x in c {
                    self.f32(*x);
                }
            }
        }
    }
}

struct R<'a> {
    b: &'a [u8],
    at: usize,
}

fn bad() -> ReadError {
    ReadError("The model data is damaged.".into())
}

/// By its number.
fn one_of<T: Copy>(all: &[T], number: u8) -> Result<T, ReadError> {
    all.get(usize::from(number)).copied().ok_or_else(bad)
}

impl<'a> R<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], ReadError> {
        let end = self.at.checked_add(n).ok_or_else(bad)?;
        let s = self.b.get(self.at..end).ok_or_else(bad)?;
        self.at = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, ReadError> {
        Ok(self.take(1)?[0])
    }
    fn u32(&mut self) -> Result<u32, ReadError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn u64(&mut self) -> Result<u64, ReadError> {
        let b = self.take(8)?;
        Ok(u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
    }
    fn f32(&mut self) -> Result<f32, ReadError> {
        Ok(f32::from_bits(self.u32()?))
    }
    /// A length whose items take at least `unit` bytes each.
    fn len(&mut self, unit: usize) -> Result<usize, ReadError> {
        let n = usize::try_from(self.u64()?).map_err(|_| bad())?;
        if n.saturating_mul(unit.max(1)) > self.b.len() - self.at {
            return Err(bad());
        }
        Ok(n)
    }
    fn usize(&mut self) -> Result<usize, ReadError> {
        usize::try_from(self.u64()?).map_err(|_| bad())
    }
    fn str(&mut self) -> Result<String, ReadError> {
        let n = self.len(1)?;
        Ok(String::from_utf8_lossy(self.take(n)?).into_owned())
    }
    fn bytes(&mut self) -> Result<Vec<u8>, ReadError> {
        let n = self.len(1)?;
        Ok(self.take(n)?.to_vec())
    }
    fn opt(&mut self) -> Result<Option<usize>, ReadError> {
        Ok(match self.u8()? {
            0 => None,
            _ => Some(self.usize()?),
        })
    }
    fn floats<const N: usize>(&mut self) -> Result<Vec<[f32; N]>, ReadError> {
        let n = self.len(N * 4)?;
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            let mut a = [0.0; N];
            for x in &mut a {
                *x = self.f32()?;
            }
            out.push(a);
        }
        Ok(out)
    }
    fn m4s(&mut self) -> Result<Vec<M4>, ReadError> {
        let n = self.len(64)?;
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            let mut m = [[0.0; 4]; 4];
            for c in &mut m {
                for x in c {
                    *x = self.f32()?;
                }
            }
            out.push(m);
        }
        Ok(out)
    }
}

/// The model as bytes.
pub fn encode(m: &Model) -> Vec<u8> {
    let mut w = W(Vec::new());
    w.0.extend_from_slice(MAGIC);
    w.u32(VERSION);
    w.len(m.meshes.len());
    for mesh in &m.meshes {
        w.str(&mesh.name);
        w.floats(&mesh.positions);
        w.floats(&mesh.normals);
        w.floats(&mesh.uvs);
        w.floats(&mesh.uvs2);
        w.len(mesh.indices.len());
        for i in &mesh.indices {
            w.u32(*i);
        }
        w.opt(mesh.material);
        w.opt(mesh.node);
        w.opt(mesh.like.map(|l| l.mesh));
        w.floats(mesh.like.as_ref().map_or(&[], |l| &l.place[..]));
        match &mesh.skin {
            None => w.u8(0),
            Some(s) => {
                w.u8(1);
                w.len(s.bones.len());
                for b in &s.bones {
                    w.u64(*b as u64);
                }
                w.m4s(&s.inverse_bind);
                w.len(s.joints.len());
                for j in &s.joints {
                    for x in j {
                        w.0.extend_from_slice(&x.to_le_bytes());
                    }
                }
                w.floats(&s.weights);
                w.floats(&s.bind_positions);
                w.floats(&s.bind_normals);
                w.len(s.dual_quaternion.len());
                for d in &s.dual_quaternion {
                    w.f32(*d);
                }
                w.u8(u8::from(s.skinned));
            }
        }
        w.len(mesh.morphs.len());
        for morph in &mesh.morphs {
            w.u64(morph.channel as u64);
            w.len(morph.shapes.len());
            for shape in &morph.shapes {
                w.f32(shape.at);
                w.len(shape.indices.len());
                for i in &shape.indices {
                    w.u32(*i);
                }
                w.floats(&shape.positions);
                w.floats(&shape.normals);
            }
        }
    }
    w.len(m.materials.len());
    for mat in &m.materials {
        w.str(&mat.name);
        w.floats(&[mat.base_color]);
        w.opt(mat.base_color_texture);
        w.f32(mat.base_color_uv);
        w.f32(mat.metallic);
        w.f32(mat.roughness);
        w.floats(&[mat.emissive]);
        w.opt(mat.metal_rough_texture);
        w.opt(mat.occlusion_texture);
        w.opt(mat.normal_texture);
        w.f32(mat.normal_scale);
        w.opt(mat.emissive_texture);
        w.f32(mat.transmission);
        w.f32(mat.ior);
        w.floats(&[mat.soft]);
        w.floats(&[[mat.strands]]);
        w.f32(mat.cutoff);
        w.f32(mat.clearcoat);
        w.f32(mat.clearcoat_roughness);
        w.f32(mat.flakes);
        w.f32(mat.flake_size);
        w.u8(mat.surface.number());
        w.f32(mat.wear_uv);
        w.f32(mat.metal_rough_uv);
        w.u8(u8::from(mat.coat_in_red));
        w.floats(mat.paint.as_slice());
        w.u8(u8::from(mat.lamp.is_some()));
        if let Some(l) = &mat.lamp {
            w.u8(l.side as u8);
            for f in LampFunction::ALL {
                w.floats(l.gives(f).as_slice());
            }
        }
        w.u8(u8::from(mat.tiled) | u8::from(mat.glow_tiled) << 1);
        w.opt(mat.stain_texture);
    }
    w.len(m.textures.len());
    for t in &m.textures {
        w.u32(t.width);
        w.u32(t.height);
        w.bytes(&t.rgba);
    }
    w.len(m.bones.len());
    for b in &m.bones {
        w.str(&b.name);
        w.opt(b.parent);
        w.m4s(&[b.rest]);
        w.u8(u8::from(b.inherit));
        w.u8(u8::from(b.joint));
    }
    w.len(m.clips.len());
    for c in &m.clips {
        w.str(&c.name);
        w.f32(c.duration);
        w.len(c.tracks.len());
        for t in &c.tracks {
            w.u64(t.bone as u64);
            w.len(t.times.len());
            for x in &t.times {
                w.f32(*x);
            }
            w.floats(&t.translation);
            w.floats(&t.rotation);
            w.floats(&t.scale);
            w.m4s(&t.matrices);
        }
        w.len(c.weights.len());
        for t in &c.weights {
            w.u64(t.channel as u64);
            w.len(t.times.len());
            for (x, y) in t.times.iter().zip(&t.weights) {
                w.f32(*x);
                w.f32(*y);
            }
        }
    }
    w.len(m.morph_channels.len());
    for c in &m.morph_channels {
        w.str(&c.name);
        w.f32(c.weight);
    }
    w.len(m.lights.len());
    for l in &m.lights {
        w.u8(l.shape as u8);
        w.u8(l.function as u8);
        w.floats(&l.points);
        w.f32(l.radius);
        w.floats(&[l.dir]);
        w.opt(l.node);
    }
    w.len(m.moves.len());
    for p in &m.moves {
        w.u64(p.node as u64);
        w.u8(p.kind as u8);
        w.floats(&[p.axis]);
        w.floats(&[p.range]);
        w.str(&p.name);
        w.opt(p.belt.map(|b| b.0));
        w.f32(p.belt.map_or(0.0, |b| b.1));
    }
    w.len(m.aims.len());
    for a in &m.aims {
        w.u64(a.node as u64);
        w.u64(a.to as u64);
        w.floats(&[a.at]);
    }
    w.len(m.follows.len());
    for f in &m.follows {
        w.u64(f.node as u64);
        w.u64(f.lead as u64);
        w.floats(&f.table);
    }
    w.len(m.belts.len());
    for b in &m.belts {
        w.u64(b.node as u64);
        w.len(b.links.len());
        b.links.iter().for_each(|k| w.u64(*k as u64));
        w.f32(b.length);
        w.floats(&b.path);
    }
    w.len(m.views.len());
    for v in &m.views {
        w.str(&v.name);
        w.floats(&[v.at, v.to]);
        w.u64(v.node as u64);
    }
    w.m4s(&[m.root]);
    w.u64(m.joint_count as u64);
    w.u64(m.source_faces as u64);
    w.u64(m.source_quads as u64);
    w.len(m.warnings.len());
    for s in &m.warnings {
        w.str(s);
    }
    let s = &m.stats;
    for v in [
        s.meshes,
        s.triangles,
        s.vertices,
        s.materials,
        s.textures,
        s.bones,
        s.clips,
        s.faces,
        s.quads,
        s.blend_shapes,
    ] {
        w.u64(v as u64);
    }
    w.u64(s.file_bytes);
    w.0
}

/// A model from [`encode`]'s bytes.
pub fn decode(bytes: &[u8]) -> Result<Model, ReadError> {
    let mut r = R { b: bytes, at: 0 };
    if r.take(4)? != MAGIC || r.u32()? != VERSION {
        return Err(bad());
    }
    let mut m = Model::default();
    let meshes = r.len(8)?;
    for _ in 0..meshes {
        let name = r.str()?;
        let positions = r.floats::<3>()?;
        let normals = r.floats::<3>()?;
        let uvs = r.floats::<2>()?;
        let uvs2 = r.floats::<2>()?;
        let n = r.len(4)?;
        let mut indices = Vec::with_capacity(n);
        for _ in 0..n {
            indices.push(r.u32()?);
        }
        let material = r.opt()?;
        let node = r.opt()?;
        let of = r.opt()?;
        let place = r.floats::<4>()?;
        let like = match of {
            Some(mesh) => Some(Like { mesh, place: place.try_into().map_err(|_| bad())? }),
            None => None,
        };
        let skin = match r.u8()? {
            0 => None,
            _ => {
                let nb = r.len(8)?;
                let mut bones = Vec::with_capacity(nb);
                for _ in 0..nb {
                    bones.push(r.usize()?);
                }
                let inverse_bind = r.m4s()?;
                let nj = r.len(8)?;
                let mut joints = Vec::with_capacity(nj);
                for _ in 0..nj {
                    let b = r.take(8)?;
                    joints.push([
                        u16::from_le_bytes([b[0], b[1]]),
                        u16::from_le_bytes([b[2], b[3]]),
                        u16::from_le_bytes([b[4], b[5]]),
                        u16::from_le_bytes([b[6], b[7]]),
                    ]);
                }
                let weights = r.floats::<4>()?;
                let bind_positions = r.floats::<3>()?;
                let bind_normals = r.floats::<3>()?;
                let nd = r.len(4)?;
                let mut dual_quaternion = Vec::with_capacity(nd);
                for _ in 0..nd {
                    dual_quaternion.push(r.f32()?);
                }
                let skinned = r.u8()? != 0;
                Some(Skin {
                    bones,
                    inverse_bind,
                    joints,
                    weights,
                    bind_positions,
                    bind_normals,
                    dual_quaternion,
                    skinned,
                })
            }
        };
        let nm = r.len(16)?;
        let mut morphs = Vec::with_capacity(nm);
        for _ in 0..nm {
            let channel = r.usize()?;
            let ns = r.len(12)?;
            let mut shapes = Vec::with_capacity(ns);
            for _ in 0..ns {
                let at = r.f32()?;
                let ni = r.len(4)?;
                let mut idx = Vec::with_capacity(ni);
                for _ in 0..ni {
                    idx.push(r.u32()?);
                }
                let positions = r.floats::<3>()?;
                let normals = r.floats::<3>()?;
                shapes.push(MorphShape { at, indices: idx, positions, normals });
            }
            morphs.push(Morph { channel, shapes });
        }
        m.meshes.push(Mesh {
            name,
            positions,
            normals,
            uvs,
            uvs2,
            indices,
            material,
            skin,
            node,
            morphs,
            like,
        });
    }
    let materials = r.len(8)?;
    for _ in 0..materials {
        let name = r.str()?;
        let base_color = *r.floats::<4>()?.first().ok_or_else(bad)?;
        let base_color_texture = r.opt()?;
        let base_color_uv = r.f32()?;
        let metallic = r.f32()?;
        let roughness = r.f32()?;
        let emissive = *r.floats::<3>()?.first().ok_or_else(bad)?;
        let mut mat = Material {
            name,
            base_color,
            base_color_texture,
            base_color_uv,
            metallic,
            roughness,
            emissive,
            metal_rough_texture: r.opt()?,
            occlusion_texture: r.opt()?,
            normal_texture: r.opt()?,
            normal_scale: r.f32()?,
            emissive_texture: r.opt()?,
            transmission: r.f32()?,
            ior: r.f32()?,
            soft: *r.floats::<3>()?.first().ok_or_else(bad)?,
            strands: r.floats::<1>()?.first().ok_or_else(bad)?[0],
            cutoff: r.f32()?,
            clearcoat: r.f32()?,
            clearcoat_roughness: r.f32()?,
            flakes: r.f32()?,
            flake_size: r.f32()?,
            surface: one_of(&Surface::ALL, r.u8()?)?,
            wear_uv: r.f32()?,
            metal_rough_uv: r.f32()?,
            coat_in_red: r.u8()? != 0,
            paint: r.floats::<3>()?.first().copied(),
            lamp: match r.u8()? {
                0 => None,
                _ => {
                    let mut lamp = Lamp::new(one_of(&LampSide::ALL, r.u8()?)?);
                    for f in LampFunction::ALL {
                        if let Some(light) = r.floats::<3>()?.first() {
                            lamp = lamp.with(f, *light);
                        }
                    }
                    Some(lamp)
                }
            },
            ..Material::default()
        };
        let tiled = r.u8()?;
        (mat.tiled, mat.glow_tiled) = (tiled & 1 != 0, tiled & 2 != 0);
        mat.stain_texture = r.opt()?;
        m.materials.push(mat);
    }
    let textures = r.len(16)?;
    for _ in 0..textures {
        let width = r.u32()?;
        let height = r.u32()?;
        let rgba = r.bytes()?;
        if rgba.len() as u64 != u64::from(width) * u64::from(height) * 4 {
            return Err(bad());
        }
        m.textures.push(Texture { width, height, rgba });
    }
    let bones = r.len(8)?;
    for _ in 0..bones {
        let name = r.str()?;
        let parent = r.opt()?;
        let rest = *r.m4s()?.first().ok_or_else(bad)?;
        let inherit = r.u8()? != 0;
        let joint = r.u8()? != 0;
        m.bones.push(Bone { name, parent, rest, inherit, joint });
    }
    let clips = r.len(8)?;
    for _ in 0..clips {
        let name = r.str()?;
        let duration = r.f32()?;
        let nt = r.len(8)?;
        let mut tracks = Vec::with_capacity(nt);
        for _ in 0..nt {
            let bone = r.usize()?;
            let n = r.len(4)?;
            let mut times = Vec::with_capacity(n);
            for _ in 0..n {
                times.push(r.f32()?);
            }
            let translation = r.floats::<3>()?;
            let rotation = r.floats::<4>()?;
            let scale = r.floats::<3>()?;
            let matrices = r.m4s()?;
            tracks.push(Track { bone, times, translation, rotation, scale, matrices });
        }
        let nw = r.len(16)?;
        let mut weights = Vec::with_capacity(nw);
        for _ in 0..nw {
            let channel = r.usize()?;
            let n = r.len(8)?;
            let (mut times, mut values) = (Vec::with_capacity(n), Vec::with_capacity(n));
            for _ in 0..n {
                times.push(r.f32()?);
                values.push(r.f32()?);
            }
            weights.push(WeightTrack { channel, times, weights: values });
        }
        m.clips.push(Clip { name, duration, tracks, weights });
    }
    let nc = r.len(12)?;
    for _ in 0..nc {
        let name = r.str()?;
        let weight = r.f32()?;
        m.morph_channels.push(MorphChannel { name, weight });
    }
    let nl = r.len(16)?;
    for _ in 0..nl {
        m.lights.push(LampLight {
            shape: one_of(&LampShape::ALL, r.u8()?)?,
            function: one_of(&LampFunction::ALL, r.u8()?)?,
            points: r.floats::<3>()?,
            radius: r.f32()?,
            dir: *r.floats::<3>()?.first().ok_or_else(bad)?,
            node: r.opt()?,
        });
    }
    let np = r.len(16)?;
    for _ in 0..np {
        m.moves.push(Move {
            node: r.usize()?,
            kind: one_of(&MoveKind::ALL, r.u8()?)?,
            axis: *r.floats::<3>()?.first().ok_or_else(bad)?,
            range: *r.floats::<2>()?.first().ok_or_else(bad)?,
            name: r.str()?,
            belt: match (r.opt()?, r.f32()?) {
                (Some(bone), around) => Some((bone, around)),
                _ => None,
            },
        });
    }
    let na = r.len(16)?;
    for _ in 0..na {
        let (node, to) = (r.usize()?, r.usize()?);
        m.aims.push(Aim { node, to, at: *r.floats::<3>()?.first().ok_or_else(bad)? });
    }
    let nf = r.len(16)?;
    for _ in 0..nf {
        m.follows.push(Follow { node: r.usize()?, lead: r.usize()?, table: r.floats::<2>()? });
    }
    let nb = r.len(16)?;
    for _ in 0..nb {
        let (node, n) = (r.usize()?, r.len(8)?);
        let links = (0..n).map(|_| r.usize()).collect::<Result<_, _>>()?;
        m.belts.push(Belt { node, links, length: r.f32()?, path: r.floats::<3>()? });
    }
    let nv = r.len(16)?;
    for _ in 0..nv {
        let (name, places, node) = (r.str()?, r.floats::<3>()?, r.usize()?);
        let [at, to] = places[..] else { return Err(bad()) };
        m.views.push(Viewpoint { name, at, to, node });
    }
    m.root = *r.m4s()?.first().ok_or_else(bad)?;
    m.joint_count = r.usize()?;
    m.source_faces = r.usize()?;
    m.source_quads = r.usize()?;
    let nw = r.len(8)?;
    for _ in 0..nw {
        m.warnings.push(r.str()?);
    }
    let mut v = [0usize; 10];
    for x in &mut v {
        *x = r.usize()?;
    }
    m.stats = Stats {
        meshes: v[0],
        triangles: v[1],
        vertices: v[2],
        materials: v[3],
        textures: v[4],
        bones: v[5],
        clips: v[6],
        faces: v[7],
        quads: v[8],
        blend_shapes: v[9],
        file_bytes: r.u64()?,
    };
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_survives_the_round_trip() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/corpus/ufbx/data/blender_293_barbarian_7400_binary.fbx");
        let model = if path.exists() {
            crate::read(&path).expect("read")
        } else {
            Model {
                meshes: vec![Mesh {
                    name: "m".into(),
                    positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                    indices: vec![0, 1, 2],
                    ..Default::default()
                }],
                ..Default::default()
            }
        };
        let mut model = model;
        model.meshes[0].node = Some(3);
        let mut again = model.meshes[0].clone();
        again.uvs2 = vec![[0.5, 2.0]; again.positions.len()];
        let mut place = crate::model::IDENTITY;
        place[3] = [1.0, 2.0, 3.0, 1.0];
        again.like = Some(Like { mesh: 0, place });
        model.meshes.push(again);
        let tiled = Material { tiled: true, stain_texture: Some(0), ..Material::default() };
        model.materials.push(tiled);
        let bytes = encode(&model);
        assert_eq!(decode(&bytes).expect("decode"), model);
        // Damage anywhere is an error, never a panic.
        for cut in [0, 3, 10, bytes.len() / 2, bytes.len() - 1] {
            assert!(decode(&bytes[..cut]).is_err(), "cut at {cut}");
        }
    }
}
