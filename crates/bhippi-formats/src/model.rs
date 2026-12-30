//! The internal model every reader produces.

use crate::lamps::{Lamp, LampLight};
use crate::motion::{Aim, Belt, Follow, Move, Viewpoint};

/// A decoded image, RGBA 8-bit, sRGB for colour maps.
#[derive(Debug, Clone, PartialEq)]
pub struct Texture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Where a texture's image comes from, before it is decoded.
#[derive(Debug, Clone, PartialEq)]
pub enum TextureSource {
    /// Encoded image bytes (embedded in the file).
    Bytes(Vec<u8>),
    /// Image files to try in order (the first that decodes wins).
    Files(Vec<std::path::PathBuf>),
}

/// A texture slot waiting for its image (see [`Model::decode_textures`]).
#[derive(Debug, Clone, PartialEq)]
pub struct PendingTexture {
    pub slot: usize,
    pub source: TextureSource,
    /// For messages: the name the file gave it.
    pub label: String,
}

/// A metallic-roughness PBR material (glTF's model).
#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    pub name: String,
    /// Linear RGBA.
    pub base_color: [f32; 4],
    pub base_color_texture: Option<usize>,
    /// The UVs times this give the place in the colour picture; the other
    /// maps lie on the plain ones (glTF's KHR_texture_transform on it alone).
    pub base_color_uv: f32,
    pub metallic: f32,
    pub roughness: f32,
    pub emissive: [f32; 3],
    /// Green times roughness, blue times metallic (linear, as in glTF).
    pub metal_rough_texture: Option<usize>,
    /// The UVs times this give the place in it.
    pub metal_rough_uv: f32,
    /// Its red says how much of the lacquer is left (it is glTF's
    /// clearcoatTexture as well; any other one is not read).
    pub coat_in_red: bool,
    /// Red: how much of the sky's light gets there (linear).
    pub occlusion_texture: Option<usize>,
    /// Tangent-space normals, green up (linear).
    pub normal_texture: Option<usize>,
    pub normal_scale: f32,
    /// Times `emissive` (sRGB).
    pub emissive_texture: Option<usize>,
    /// How much light goes through, 0–1 (glTF's KHR_materials_transmission).
    pub transmission: f32,
    /// Index of refraction (glTF's KHR_materials_ior).
    pub ior: f32,
    /// How far each colour of light bleeds through, 0–1, as in skin (glTF's
    /// KHR_materials_diffuse_transmission).
    pub soft: [f32; 3],
    /// How far its shine runs along V, 0–1, as on hair (glTF's
    /// KHR_materials_anisotropy, turned a quarter).
    pub strands: f32,
    /// Where the picture's alpha is below this there is nothing (glTF's
    /// MASK); 0 when it is not cut out.
    pub cutoff: f32,
    /// Lacquer over everything else, 0–1 (glTF's KHR_materials_clearcoat).
    pub clearcoat: f32,
    pub clearcoat_roughness: f32,
    /// How much metal flake lies in the paint, 0–1, and how wide a flake is
    /// in metres (`extras.dynamic`, docs/vehicles/CONTRACT.md).
    pub flakes: f32,
    pub flake_size: f32,
    /// What it is, for the live wear (`extras.dynamic`).
    pub surface: Surface,
    /// The UVs times this give the place in the one wear map of the whole
    /// thing (`extras.dynamic`). A surface with a kind reads its occlusion
    /// map there too.
    pub wear_uv: f32,
    /// Linear: what the colour picture shows of clean paint
    /// (`extras.dynamic`). The rest of it is dirt, streaks and signs, which
    /// stay when it is painted anew.
    pub paint: Option<[f32; 3]>,
    /// What it can do as a lamp (`extras.dynamic`). `emissive` is how it looks
    /// where nothing says which of it is on.
    pub lamp: Option<Lamp>,
    /// Its colour, roughness and relief lie by the mesh's second UVs
    /// (`Mesh::uvs2`): tiles of true size, brick after brick. Its sky light,
    /// its stain and the live wear lie by the first ones.
    pub tiled: bool,
    /// Of a tiled one: its glow lies with the tiles too.
    pub glow_tiled: bool,
    /// What weather left on a tiled one (`extras.dynamic`, sRGB): its colour
    /// times this picture, divided by [`CLEAN_STAIN`].
    pub stain_texture: Option<usize>,
}

/// What a clean place in a `stain_texture` is as linear light: less is dirt,
/// more is bleached.
pub const CLEAN_STAIN: f32 = 0.8;

/// What mud, dust, scratches and dents do to a surface goes by what it is
/// (docs/vehicles/CONTRACT.md).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Surface {
    /// Nothing sticks to it.
    #[default]
    None,
    Paint,
    Metal,
    Plastic,
    Glass,
    Rubber,
}

impl Surface {
    pub const ALL: [Surface; 6] = [
        Surface::None,
        Surface::Paint,
        Surface::Metal,
        Surface::Plastic,
        Surface::Glass,
        Surface::Rubber,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Surface::None => "none",
            Surface::Paint => "paint",
            Surface::Metal => "metal",
            Surface::Plastic => "plastic",
            Surface::Glass => "glass",
            Surface::Rubber => "rubber",
        }
    }
    /// By its name; anything else is no surface.
    pub fn named(name: &str) -> Self {
        Self::ALL.into_iter().find(|s| s.name() == name).unwrap_or_default()
    }
    /// Its number, as shaders and files have it.
    pub fn number(self) -> u8 {
        self as u8
    }
}

impl Material {
    /// Every texture slot it uses.
    pub fn texture_slots(&mut self) -> [&mut Option<usize>; 6] {
        [
            &mut self.base_color_texture,
            &mut self.metal_rough_texture,
            &mut self.occlusion_texture,
            &mut self.normal_texture,
            &mut self.emissive_texture,
            &mut self.stain_texture,
        ]
    }
}

impl Default for Material {
    fn default() -> Self {
        Self {
            name: String::new(),
            base_color: [0.8, 0.8, 0.8, 1.0],
            base_color_texture: None,
            base_color_uv: 1.0,
            metallic: 0.0,
            roughness: 0.6,
            emissive: [0.0; 3],
            metal_rough_texture: None,
            metal_rough_uv: 1.0,
            coat_in_red: false,
            occlusion_texture: None,
            normal_texture: None,
            normal_scale: 1.0,
            emissive_texture: None,
            transmission: 0.0,
            ior: 1.5,
            soft: [0.0; 3],
            strands: 0.0,
            cutoff: 0.0,
            clearcoat: 0.0,
            clearcoat_roughness: 0.0,
            flakes: 0.0,
            flake_size: FLAKE_SIZE,
            surface: Surface::None,
            wear_uv: 1.0,
            paint: None,
            lamp: None,
            tiled: false,
            glow_tiled: false,
            stain_texture: None,
        }
    }
}

/// How wide a flake of metal in car paint is when nothing says so, metres.
pub const FLAKE_SIZE: f32 = 0.000_35;

/// One mesh in world space (node transforms already applied).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mesh {
    pub name: String,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    /// The second ones, where the tiles of a `tiled` material lie; empty
    /// for all others.
    pub uvs2: Vec<[f32; 2]>,
    /// Triangles.
    pub indices: Vec<u32>,
    pub material: Option<usize>,
    /// Set when the mesh moves with bones or animated nodes.
    pub skin: Option<Skin>,
    /// The bone (a node of the file) it hangs on without a skin of its own:
    /// `positions` are where that node puts them at rest.
    pub node: Option<usize>,
    /// Blend shapes (morph targets), applied before skinning.
    pub morphs: Vec<Morph>,
    /// It is an earlier mesh once more: nodes that share one, as the windows
    /// of a house do.
    pub like: Option<Like>,
}

/// Where a mesh stands that is an earlier one of the model once more.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Like {
    /// Its place in the model's meshes; that one is like no other.
    pub mesh: usize,
    /// What takes the points of that mesh to those of this one.
    pub place: [[f32; 4]; 4],
}

/// A blend shape of one mesh: its offsets, driven by one of the model's
/// [`MorphChannel`]s. Offsets are in the space posing starts from: the
/// skin's bind space when the mesh has a skin, else that of `positions`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Morph {
    /// The model's channel whose weight drives it.
    pub channel: usize,
    /// One shape, or several in-between shapes (FBX), sorted by `at`.
    pub shapes: Vec<MorphShape>,
}

/// Offsets for some of a mesh's vertices, reached in full at weight `at`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MorphShape {
    /// The weight at which the shape counts fully (1.0 for a single shape).
    pub at: f32,
    /// The vertices it moves, with an offset each.
    pub indices: Vec<u32>,
    pub positions: Vec<[f32; 3]>,
    /// Normal offsets, one per index; empty when the file has none.
    pub normals: Vec<[f32; 3]>,
}

/// A named blend-shape weight (FBX blend-shape channel, glTF morph target
/// of a node), shared by every mesh piece it drives.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MorphChannel {
    pub name: String,
    /// The weight at rest (0 to 1, may go beyond).
    pub weight: f32,
}

/// One channel's weight over time, interpolated linearly.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WeightTrack {
    pub channel: usize,
    pub times: Vec<f32>,
    pub weights: Vec<f32>,
}

type M4 = [[f32; 4]; 4];

/// A joint, or a node that animation moves.
#[derive(Debug, Clone, PartialEq)]
pub struct Bone {
    pub name: String,
    pub parent: Option<usize>,
    /// The bone's transform at rest: relative to its parent when
    /// `inherit`, else in the file's world space.
    pub rest: M4,
    /// Multiplied by the parent's world transform (glTF). FBX bones carry
    /// world transforms already (its inherit rules are applied by the reader).
    pub inherit: bool,
    /// A skeleton joint (counted in the details), not just an animated node.
    pub joint: bool,
}

/// How a mesh follows its bones: vertices in bind space and up to four
/// weighted bones each. Posed: `Σ w · root · world(bone) · inverse_bind · v`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Skin {
    /// Model bone of each skin joint.
    pub bones: Vec<usize>,
    /// Per skin joint.
    pub inverse_bind: Vec<M4>,
    /// Per vertex: skin joint numbers and their weights (summing to 1).
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
    pub bind_positions: Vec<[f32; 3]>,
    /// Empty: normals are recomputed from the posed shape.
    pub bind_normals: Vec<[f32; 3]>,
    /// Per vertex, how much dual-quaternion skinning counts (0 linear,
    /// 1 dual quaternion, between: blended). Empty: all linear.
    pub dual_quaternion: Vec<f32>,
    /// A real skin (weights over joints); false for a mesh that only
    /// follows its animated node.
    pub skinned: bool,
}

/// One bone's keys: translation, rotation (quaternion x, y, z, w) and
/// scale at each time, interpolated linearly.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Track {
    pub bone: usize,
    pub times: Vec<f32>,
    pub translation: Vec<[f32; 3]>,
    pub rotation: Vec<[f32; 4]>,
    pub scale: Vec<[f32; 3]>,
    /// Whole transforms per key, used instead of the three above when a
    /// bone's transform has shear (a rotated child of a non-uniformly
    /// scaled parent); interpolated entry by entry. Usually empty.
    pub matrices: Vec<M4>,
}

/// An animation of the file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Clip {
    pub name: String,
    /// Seconds.
    pub duration: f32,
    pub tracks: Vec<Track>,
    /// Blend-shape weights it animates.
    pub weights: Vec<WeightTrack>,
}

/// What the viewer's details strip shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stats {
    pub meshes: usize,
    pub triangles: usize,
    pub vertices: usize,
    pub materials: usize,
    pub textures: usize,
    pub bones: usize,
    pub clips: usize,
    /// Faces as the file has them (before triangulation), and how many
    /// of them are quads; for formats that only store triangles, faces
    /// equals triangles and quads is 0.
    pub faces: usize,
    pub quads: usize,
    /// Blend-shape channels.
    pub blend_shapes: usize,
    pub file_bytes: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    pub meshes: Vec<Mesh>,
    pub materials: Vec<Material>,
    pub textures: Vec<Texture>,
    /// Joints and animated nodes.
    pub bones: Vec<Bone>,
    pub clips: Vec<Clip>,
    /// Blend-shape weights the meshes' morphs follow.
    pub morph_channels: Vec<MorphChannel>,
    /// Where light leaves its lamps (`extras.dynamic` of a node).
    pub lights: Vec<LampLight>,
    /// Which of its parts can move, and the places to look from
    /// (`extras.dynamic` as well).
    pub moves: Vec<Move>,
    /// Which parts point at others, and which go by others.
    pub aims: Vec<Aim>,
    pub follows: Vec<Follow>,
    /// Links that run round, such as a tank's tracks.
    pub belts: Vec<Belt>,
    pub views: Vec<Viewpoint>,
    /// Applied after posing: the reader's axis and unit conversion (bones
    /// and bind vertices stay in the file's own space).
    pub root: M4,
    /// Joints the file declares (for the details), when the reader knows
    /// more than it could turn into `bones`.
    pub joint_count: usize,
    /// Faces and quads as the file has them, when the reader knows (0: not known).
    pub source_faces: usize,
    pub source_quads: usize,
    /// Textures whose images are not decoded yet (their slots hold a 1×1
    /// placeholder): see [`Model::decode_textures`].
    pub pending_textures: Vec<PendingTexture>,
    /// Things the reader skipped or guessed, in words.
    pub warnings: Vec<String>,
    pub stats: Stats,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            meshes: Vec::new(),
            materials: Vec::new(),
            textures: Vec::new(),
            bones: Vec::new(),
            clips: Vec::new(),
            morph_channels: Vec::new(),
            lights: Vec::new(),
            moves: Vec::new(),
            aims: Vec::new(),
            follows: Vec::new(),
            belts: Vec::new(),
            views: Vec::new(),
            root: IDENTITY,
            joint_count: 0,
            source_faces: 0,
            source_quads: 0,
            pending_textures: Vec::new(),
            warnings: Vec::new(),
            stats: Stats::default(),
        }
    }
}

impl Model {
    /// A light stand-in to show while a big model finishes loading: every
    /// n-th triangle (at most `max_triangles` in all) with only the
    /// vertices they use; no skins, animation or textures.
    pub fn preview(&self, max_triangles: usize) -> Model {
        let total: usize = self.meshes.iter().map(|m| m.indices.len() / 3).sum();
        let step = total.div_ceil(max_triangles.max(1)).max(1);
        let mut out = Model {
            materials: self
                .materials
                .iter()
                .map(|m| {
                    let mut plain = m.clone();
                    plain.texture_slots().into_iter().for_each(|s| *s = None);
                    plain
                })
                .collect(),
            warnings: self.warnings.clone(),
            stats: self.stats.clone(),
            joint_count: self.joint_count,
            source_faces: self.source_faces,
            source_quads: self.source_quads,
            ..Model::default()
        };
        for m in &self.meshes {
            let mut remap = std::collections::HashMap::new();
            let mut mesh =
                Mesh { name: m.name.clone(), material: m.material, ..Default::default() };
            for t in m.indices.as_chunks::<3>().0.iter().step_by(step) {
                for &v in t {
                    let i = *remap.entry(v).or_insert_with(|| {
                        let v = v as usize;
                        mesh.positions.push(m.positions[v]);
                        if let Some(n) = m.normals.get(v) {
                            mesh.normals.push(*n);
                        }
                        (mesh.positions.len() - 1) as u32
                    });
                    mesh.indices.push(i);
                }
            }
            if mesh.normals.len() != mesh.positions.len() {
                mesh.normals.clear();
            }
            if !mesh.indices.is_empty() {
                out.meshes.push(mesh);
            }
        }
        out
    }

    /// Only the meshes `keep` says yes to. One that looked like a mesh that
    /// went stands for itself then.
    pub fn keep_meshes(&mut self, keep: impl Fn(&Mesh) -> bool) {
        let mut left = 0;
        let place: Vec<Option<usize>> = (self.meshes.iter())
            .map(|m| {
                let stays = keep(m);
                left += usize::from(stays);
                stays.then(|| left - 1)
            })
            .collect();
        let mut stays = place.iter();
        self.meshes.retain(|_| stays.next().is_some_and(Option::is_some));
        for mesh in &mut self.meshes {
            let new = |l: Like| Some(Like { mesh: *place.get(l.mesh)?.as_ref()?, ..l });
            mesh.like = mesh.like.and_then(new);
        }
    }

    /// Adds a texture slot to be decoded later; returns the slot.
    pub fn pending_texture(&mut self, source: TextureSource, label: impl Into<String>) -> usize {
        let slot = self.textures.len();
        self.textures.push(Texture { width: 1, height: 1, rgba: vec![200, 200, 200, 255] });
        self.pending_textures.push(PendingTexture { slot, source, label: label.into() });
        slot
    }

    /// Decodes every pending texture (several at a time). One that cannot
    /// be decoded leaves its materials untextured, with a warning.
    pub fn decode_textures(&mut self) {
        let pending = std::mem::take(&mut self.pending_textures);
        if pending.is_empty() {
            return;
        }
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8);
        let next = std::sync::atomic::AtomicUsize::new(0);
        let results: Vec<std::sync::Mutex<Option<Result<Texture, String>>>> =
            pending.iter().map(|_| std::sync::Mutex::new(None)).collect();
        std::thread::scope(|s| {
            for _ in 0..threads.min(pending.len()) {
                s.spawn(|| {
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(p) = pending.get(i) else { break };
                        let r = decode_source(&p.source);
                        if let Ok(mut slot) = results[i].lock() {
                            *slot = Some(r);
                        }
                    }
                });
            }
        });
        for (p, r) in pending.iter().zip(results) {
            match r.into_inner().ok().flatten() {
                Some(Ok(t)) => self.textures[p.slot] = t,
                Some(Err(e)) => {
                    self.warnings.push(format!("texture {}: {e}", p.label));
                    for m in &mut self.materials {
                        for s in m.texture_slots() {
                            if *s == Some(p.slot) {
                                *s = None;
                            }
                        }
                    }
                }
                None => {}
            }
        }
    }

    /// The axis-aligned bounds of every vertex: `(min, max)`, or `None` for
    /// an empty model.
    pub fn bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        // Vertices with infinite or NaN coordinates (damaged files) are left out.
        let mut it = self
            .meshes
            .iter()
            .flat_map(|m| m.positions.iter())
            .filter(|p| p.iter().all(|c| c.is_finite()));
        let first = *it.next()?;
        Some(it.fold((first, first), |(lo, hi), p| {
            (
                [lo[0].min(p[0]), lo[1].min(p[1]), lo[2].min(p[2])],
                [hi[0].max(p[0]), hi[1].max(p[1]), hi[2].max(p[2])],
            )
        }))
    }

    /// Whether any material uses a texture (the viewer's matte rule).
    pub fn is_textured(&self) -> bool {
        self.materials.iter().any(|m| m.base_color_texture.is_some())
    }

    /// Fills missing normals, drops bad triangles and computes the stats.
    pub(crate) fn finish(&mut self, file_bytes: u64) {
        for mesh in &mut self.meshes {
            let n = mesh.positions.len() as u32;
            let before = mesh.indices.len();
            let tris: Vec<u32> = mesh
                .indices
                .as_chunks::<3>()
                .0
                .iter()
                .filter(|t| t.iter().all(|&i| i < n))
                .flatten()
                .copied()
                .collect();
            if tris.len() != before {
                self.warnings.push(format!("{}: skipped faces with bad vertex numbers", mesh.name));
            }
            mesh.indices = tris;
            if mesh.normals.len() != mesh.positions.len() {
                mesh.normals = smooth_normals(&mesh.positions, &mesh.indices);
            }
            for uvs in [&mut mesh.uvs, &mut mesh.uvs2] {
                if uvs.len() != mesh.positions.len() {
                    uvs.clear();
                }
            }
            if mesh.material.is_some_and(|m| m >= self.materials.len()) {
                mesh.material = None;
            }
            // A skin that does not fit its mesh is dropped (the mesh stays, at rest).
            let bones = self.bones.len();
            if let Some(skin) = &mesh.skin {
                let n = mesh.positions.len();
                let fits = skin.joints.len() == n
                    && skin.weights.len() == n
                    && skin.bind_positions.len() == n
                    && (skin.bind_normals.is_empty() || skin.bind_normals.len() == n)
                    && (skin.dual_quaternion.is_empty() || skin.dual_quaternion.len() == n)
                    && skin.bones.len() == skin.inverse_bind.len()
                    && skin.bones.iter().all(|&b| b < bones)
                    && skin.joints.iter().flatten().all(|&j| usize::from(j) < skin.bones.len());
                if !fits {
                    self.warnings.push(format!(
                        "{}: its skin did not fit the mesh; shown at rest",
                        mesh.name
                    ));
                    mesh.skin = None;
                }
            }
            // Blend shapes: a known channel, offsets that fit the vertices.
            let channels = self.morph_channels.len();
            let n = mesh.positions.len() as u32;
            let before = mesh.morphs.len();
            for morph in &mut mesh.morphs {
                morph.shapes.retain(|s| {
                    s.at.is_finite()
                        && s.positions.len() == s.indices.len()
                        && (s.normals.is_empty() || s.normals.len() == s.indices.len())
                        && s.indices.iter().all(|&i| i < n)
                });
                morph.shapes.sort_by(|a, b| a.at.total_cmp(&b.at));
            }
            mesh.morphs.retain(|m| m.channel < channels && !m.shapes.is_empty());
            if mesh.morphs.len() != before {
                self.warnings.push(format!("{}: skipped blend shapes that did not fit", mesh.name));
            }
        }
        // Bones form a tree; animation keys name real bones and line up.
        let n = self.bones.len();
        for (i, bone) in self.bones.iter_mut().enumerate() {
            if bone.parent.is_some_and(|p| p >= i) {
                // Readers list parents first; anything else would loop.
                bone.parent = None;
            }
        }
        for clip in &mut self.clips {
            clip.tracks.retain(|t| {
                t.bone < n
                    && !t.times.is_empty()
                    && t.translation.len() == t.times.len()
                    && t.rotation.len() == t.times.len()
                    && t.scale.len() == t.times.len()
                    && (t.matrices.is_empty() || t.matrices.len() == t.times.len())
            });
            let channels = self.morph_channels.len();
            clip.weights.retain(|t| {
                t.channel < channels && !t.times.is_empty() && t.weights.len() == t.times.len()
            });
            if !clip.duration.is_finite() || clip.duration < 0.0 {
                clip.duration = 0.0;
            }
        }
        self.keep_meshes(|m| !m.indices.is_empty());
        for material in &mut self.materials {
            let count = self.textures.len();
            for slot in material.texture_slots() {
                if slot.is_some_and(|t| t >= count) {
                    *slot = None;
                }
            }
        }
        let triangles: usize = self.meshes.iter().map(|m| m.indices.len() / 3).sum();
        self.stats = Stats {
            meshes: self.meshes.len(),
            triangles,
            vertices: self.meshes.iter().map(|m| m.positions.len()).sum(),
            materials: self.materials.len(),
            textures: self.textures.len(),
            bones: self.joint_count.max(self.bones.iter().filter(|b| b.joint).count()),
            clips: self.clips.len(),
            faces: if self.source_faces > 0 { self.source_faces } else { triangles },
            quads: self.source_quads,
            blend_shapes: self.morph_channels.len(),
            file_bytes,
        };
    }
}

/// Area-weighted vertex normals.
pub fn smooth_normals(positions: &[[f32; 3]], indices: &[u32]) -> Vec<[f32; 3]> {
    let mut normals = vec![[0.0f32; 3]; positions.len()];
    for t in indices.as_chunks::<3>().0.iter() {
        let (a, b, c) =
            (positions[t[0] as usize], positions[t[1] as usize], positions[t[2] as usize]);
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        for &i in t {
            let m = &mut normals[i as usize];
            m[0] += n[0];
            m[1] += n[1];
            m[2] += n[2];
        }
    }
    for n in &mut normals {
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        *n = if len > 1e-12 { [n[0] / len, n[1] / len, n[2] / len] } else { [0.0, 1.0, 0.0] };
    }
    normals
}

/// sRGB 0–255 to linear 0–1.
pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// A 4×4 column-major matrix times a point.
pub fn transform_point(m: &[[f32; 4]; 4], p: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * p[0] + m[1][0] * p[1] + m[2][0] * p[2] + m[3][0],
        m[0][1] * p[0] + m[1][1] * p[1] + m[2][1] * p[2] + m[3][1],
        m[0][2] * p[0] + m[1][2] * p[1] + m[2][2] * p[2] + m[3][2],
    ]
}

/// A 4×4 column-major matrix times a direction (normalised; no translation).
/// `m`'s linear part applied to an offset (not normalised).
pub fn transform_vector(m: &[[f32; 4]; 4], d: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * d[0] + m[1][0] * d[1] + m[2][0] * d[2],
        m[0][1] * d[0] + m[1][1] * d[1] + m[2][1] * d[2],
        m[0][2] * d[0] + m[1][2] * d[1] + m[2][2] * d[2],
    ]
}

pub fn transform_dir(m: &[[f32; 4]; 4], d: [f32; 3]) -> [f32; 3] {
    let v = [
        m[0][0] * d[0] + m[1][0] * d[1] + m[2][0] * d[2],
        m[0][1] * d[0] + m[1][1] * d[1] + m[2][1] * d[2],
        m[0][2] * d[0] + m[1][2] * d[1] + m[2][2] * d[2],
    ];
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len > 1e-12 { [v[0] / len, v[1] / len, v[2] / len] } else { [0.0, 1.0, 0.0] }
}

/// Column-major product `a × b`.
pub fn mul(a: &[[f32; 4]; 4], b: &[[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut out = [[0.0; 4]; 4];
    for (c, col) in out.iter_mut().enumerate() {
        for (r, cell) in col.iter_mut().enumerate() {
            *cell = (0..4).map(|k| a[k][r] * b[c][k]).sum();
        }
    }
    out
}

/// What undoes `m`, which may turn, stretch, lean and move; none when it
/// presses things flat.
pub fn inverse(m: &[[f32; 4]; 4]) -> Option<[[f32; 4]; 4]> {
    let v = |c: usize| [m[c][0], m[c][1], m[c][2]].map(f64::from);
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    };
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let rows = [cross(v(1), v(2)), cross(v(2), v(0)), cross(v(0), v(1))];
    let size = dot(v(0), rows[0]);
    let most = (0..3).map(|c| dot(v(c), v(c))).fold(0.0, f64::max);
    if size.abs() <= most.powf(1.5) * 1e-12 {
        return None;
    }
    let rows = rows.map(|r| r.map(|x| x / size));
    let mut out = IDENTITY;
    for (r, row) in rows.iter().enumerate() {
        for (c, x) in row.iter().enumerate() {
            out[c][r] = *x as f32;
        }
        out[3][r] = -dot(*row, v(3)) as f32;
    }
    Some(out)
}

pub const IDENTITY: [[f32; 4]; 4] =
    [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

/// Decodes one texture source to RGBA, with the same picture readers as
/// the Files viewer (UI fixes U14.5): PNG and JPEG, and DDS, KTX2 (Basis
/// Universal included), EXR and the rest.
fn decode_source(source: &TextureSource) -> Result<Texture, String> {
    let (width, height, rgba) = match source {
        TextureSource::Bytes(b) => {
            crate::picture::decode_rgba8(b.clone(), "").map_err(|e| e.to_string())?
        }
        TextureSource::Files(files) => {
            let mut last = "no file".to_string();
            let mut found = None;
            for f in files {
                let ext = f.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                match std::fs::read(f)
                    .map_err(|e| e.to_string())
                    .and_then(|b| crate::picture::decode_rgba8(b, &ext).map_err(|e| e.to_string()))
                {
                    Ok(img) => {
                        found = Some(img);
                        break;
                    }
                    Err(e) => last = format!("{}: {e}", f.display()),
                }
            }
            found.ok_or(last)?
        }
    };
    Ok(Texture { width, height, rgba })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finish_fills_normals_drops_bad_faces_and_counts() {
        let mut model = Model {
            meshes: vec![Mesh {
                name: "m".into(),
                positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                indices: vec![0, 1, 2, 0, 1, 9],
                ..Default::default()
            }],
            ..Default::default()
        };
        model.finish(10);
        assert_eq!(model.stats.triangles, 1);
        assert_eq!(model.meshes[0].normals[0], [0.0, 0.0, 1.0]);
        assert_eq!(model.warnings.len(), 1);
        assert_eq!(model.bounds(), Some(([0.0, 0.0, 0.0], [1.0, 1.0, 0.0])));
    }

    #[test]
    fn meshes_that_go_leave_the_others_their_likeness() {
        let mesh = |name: &str, like: Option<usize>| Mesh {
            name: name.into(),
            like: like.map(|mesh| Like { mesh, place: IDENTITY }),
            ..Mesh::default()
        };
        let meshes =
            vec![mesh("a", None), mesh("b", None), mesh("b2", Some(1)), mesh("a2", Some(0))];
        let mut model = Model { meshes, ..Model::default() };
        model.keep_meshes(|m| m.name != "a");
        let left: Vec<_> = model.meshes.iter().map(|m| m.like.map(|l| l.mesh)).collect();
        assert_eq!(left, [None, Some(0), None]);
    }

    #[test]
    fn matrices_compose() {
        let t = [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [5.0, 0.0, 0.0, 1.0],
        ];
        assert_eq!(transform_point(&mul(&t, &IDENTITY), [1.0, 2.0, 3.0]), [6.0, 2.0, 3.0]);
        let leaning = [
            [0.0, 2.0, 0.0, 0.0],
            [-3.0, 0.0, 0.5, 0.0],
            [0.1, 0.0, 1.0, 0.0],
            [4.0, 5.0, 6.0, 1.0],
        ];
        let back = mul(&inverse(&leaning).unwrap(), &leaning);
        for (a, b) in back.as_flattened().iter().zip(IDENTITY.as_flattened()) {
            assert!((a - b).abs() < 1e-5, "{back:?}");
        }
        assert_eq!(inverse(&[[0.0; 4]; 4]), None);
    }
}
