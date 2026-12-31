//! Makes what a model needs on the GPU. It has all it takes for that by
//! itself, so other threads can do it while pictures are drawn.

use std::borrow::Cow;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, Weak};

use wgpu::util::DeviceExt as _;

use super::views;
use super::{
    GpuMaterial, GpuModel, Moving, Part, SkinVertex, Tiles, around, glare, lamps, maps_group,
    paint, screen, vertex_buffer,
};
use crate::moves;

/// A picture the GPU has. Models made with the same one share it: a wall's
/// tiles lie in the files of many houses.
pub(super) struct Picture {
    view: wgpu::TextureView,
    /// How smooth the smoothest parts are, where it says how rough.
    gloss: f32,
    /// Video memory it takes, with its smaller copies.
    pub bytes: u64,
}

/// What tells pictures apart: their file, whether they are colours, and how
/// large they may be.
type Key = ([u64; 2], bool, u32);

/// The largest side of a model's pictures where it stands among hundreds of
/// others.
pub(super) const AMONG_MANY: u32 = 1024;

/// A picture no larger than this: each point the middle of those it stands for.
pub(super) fn within(t: &bhippi_formats::Texture, most: u32) -> (u32, u32, Cow<'_, [u8]>) {
    let (mut w, mut h) = (t.width.max(1), t.height.max(1));
    let mut rgba = Cow::Borrowed(&t.rgba[..]);
    while w.max(h) > most && w.min(h) > 1 {
        let line = w as usize * 4;
        let (half_w, half_h) = (w as usize / 2, h as usize / 2);
        let mut half = Vec::with_capacity(half_w * half_h * 4);
        for rows in rgba.chunks_exact(line * 2).take(half_h) {
            let (above, below) = rows.split_at(line);
            for (a, b) in above.as_chunks::<8>().0.iter().zip(below.as_chunks::<8>().0) {
                half.extend((0..4).map(|c| {
                    let sum = [a[c], a[c + 4], b[c], b[c + 4]].map(u16::from).iter().sum::<u16>();
                    ((sum + 2) / 4) as u8
                }));
            }
        }
        (w, h, rgba) = (half_w as u32, half_h as u32, Cow::Owned(half));
    }
    (w, h, rgba)
}

fn key(file: &[u8], colour: bool, most: u32) -> Key {
    let half = |k: u8| {
        let mut all = DefaultHasher::new();
        (k, file).hash(&mut all);
        all.finish()
    };
    ([half(0), half(1)], colour, most)
}

pub(super) struct Maker {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    /// A material's maps and their sampler.
    pub maps_layout: wgpu::BindGroupLayout,
    pub linear: wgpu::Sampler,
    /// In the place of wear maps and the detail picture where there are none.
    pub nothing: wgpu::TextureView,
    /// Made with the first material that wears.
    detail: OnceLock<wgpu::TextureView>,
    pictures: Mutex<HashMap<Key, Weak<Picture>>>,
}

impl Maker {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        maps_layout: &wgpu::BindGroupLayout,
        linear: &wgpu::Sampler,
        nothing: &wgpu::TextureView,
    ) -> Self {
        Self {
            device: device.clone(),
            queue: queue.clone(),
            maps_layout: maps_layout.clone(),
            linear: linear.clone(),
            nothing: nothing.clone(),
            detail: OnceLock::new(),
            pictures: Mutex::default(),
        }
    }

    /// The fine scratches and flakes of all that wears.
    pub fn detail(&self) -> &wgpu::TextureView {
        self.detail.get_or_init(|| {
            let side = paint::DETAIL as u32;
            let texels = paint::detail();
            crate::viewer::upload_mipped(&self.device, &self.queue, side, side, texels, false)
        })
    }

    /// Reads a model's file and hands it to the GPU, with pictures no larger
    /// than `most`.
    pub fn model(&self, path: &Path, most: u32) -> Result<GpuModel, String> {
        let mut m = bhippi_formats::read_parts(path).map_err(|e| e.to_string())?;
        let pictures = self.pictures(&mut m, most);
        let white = crate::viewer::upload_mipped(&self.device, &self.queue, 1, 1, &[255; 4], false);
        // Colours are sRGB, the other maps linear.
        let view = |slot: Option<usize>, colour| {
            let found = slot.and_then(|i| pictures.get(&(i, colour)));
            found.map_or_else(|| white.clone(), |p| p.view.clone())
        };
        let gloss = |slot: Option<usize>| Some(pictures.get(&(slot?, false))?.gloss);
        let finishes = paint::Finish::all(&m);
        let detail = finishes.iter().flatten().next().map(|_| self.detail());
        let mut material = |(mat, finish): (&bhippi_formats::Material, _)| {
            let views = [
                view(mat.base_color_texture, true),
                view(mat.metal_rough_texture, false),
                view(mat.occlusion_texture, false),
                view(mat.normal_texture, false),
                view(mat.emissive_texture, true),
                view(mat.stain_texture, true),
            ];
            let finish: Option<paint::Finish> = finish;
            let detail = detail.filter(|_| finish.is_some());
            GpuMaterial {
                name: mat.name.clone(),
                shut: mat.occlusion_texture.map(|_| views[2].clone()),
                color: mat.base_color,
                metallic: mat.metallic,
                roughness: mat.roughness,
                emissive: mat.emissive,
                tiles: mat.base_color_texture.map_or(0.0, |_| mat.base_color_uv),
                rough: [
                    mat.metal_rough_uv,
                    f32::from(u8::from(mat.coat_in_red)),
                    f32::from(u8::from(mat.glow_tiled)),
                    mat.stain_texture.map_or(1.0, |_| 1.0 / bhippi_formats::CLEAN_STAIN),
                ],
                bump: mat.normal_texture.map_or(0.0, |_| mat.normal_scale),
                transmission: mat.transmission,
                ior: mat.ior,
                soft: mat.soft,
                strands: mat.strands,
                cutoff: mat.base_color_texture.map_or(0.0, |_| mat.cutoff),
                mapped: mat.metal_rough_texture.is_some(),
                gloss: mat.roughness * gloss(mat.metal_rough_texture).unwrap_or(1.0),
                maps: maps_group(
                    &self.device,
                    &self.maps_layout,
                    &self.linear,
                    &views,
                    [&self.nothing, detail.unwrap_or(&self.nothing)],
                ),
                finish,
                lamp: mat.lamp,
                window: super::pieces::window(&mat.name),
                views: finish.is_some_and(|f| f.wears()).then_some(views),
            }
        };
        let materials = m.materials.iter().zip(finishes).map(&mut material).collect();
        let still = m.bones.is_empty() && m.morph_channels.is_empty();
        let rig = (!still).then(|| crate::anim::Rig::of(&m));
        let drawn = m.meshes.iter().filter(|mesh| !mesh.indices.is_empty());
        let bounds = drawn
            .flat_map(|mesh| &mesh.positions)
            .fold(None, |b, p| views::join(b, [*p, *p]))
            .unwrap_or_default();
        // It looks at the lamps' meshes, which go to the parts.
        let (rays, flares) = (lamps::rays(&m, bounds), glare::flares(&m));
        let rooms = lamps::rooms(&m);
        let mut parts: Vec<Part> = Vec::with_capacity(m.meshes.len());
        // Which part each mesh became.
        let mut became: Vec<Option<usize>> = Vec::with_capacity(m.meshes.len());
        for mesh in std::mem::take(&mut m.meshes) {
            if mesh.indices.is_empty() {
                became.push(None);
                continue;
            }
            let like = mesh.like.and_then(|l| Some((*became.get(l.mesh)?, l.place)));
            became.push(Some(parts.len()));
            let mut part = if let Some((Some(first), place)) = like {
                parts[first].again(first, place, &mesh)
            } else {
                let mut part = self.new_part(
                    &mesh.positions,
                    &mesh.normals,
                    &mesh.uvs,
                    &mesh.indices,
                    mesh.material,
                );
                let of = mesh.material.and_then(|i| m.materials.get(i));
                part.tiles =
                    of.filter(|mat| mat.tiled).and_then(|mat| self.tiles(&mesh, mat.cutoff > 0.0));
                part
            };
            part.node = mesh.node;
            let on = mesh.node.zip(rig.as_ref()).map(|(n, rig)| rig.chain(n));
            // What goes round has no side that lies up for dust.
            let first = mesh.skin.as_ref().and_then(|s| s.bones.first());
            let runs = first.is_some_and(|bone| m.belts.iter().any(|b| b.links.contains(bone)));
            part.wheel = runs || on.is_some_and(|mut c| c.any(|b| moves::is_wheel(&b.name)));
            part.moving = self.moving(mesh);
            parts.push(part);
        }
        let far = bhippi_formats::far::is_far(path);
        let pictures = pictures.into_values().collect();
        Ok(GpuModel { rig, far, parts, materials, bounds, rays, flares, rooms, pictures })
    }

    /// The pictures of a model, by their number and whether they are used as
    /// colours: those the GPU has already, and the others made now.
    fn pictures(
        &self,
        m: &mut bhippi_formats::Model,
        most: u32,
    ) -> HashMap<(usize, bool), Arc<Picture>> {
        use bhippi_formats::TextureSource::Bytes;
        let mut used: Vec<(usize, bool)> = (m.materials.iter())
            .flat_map(|m| {
                [
                    (m.base_color_texture, true),
                    (m.metal_rough_texture, false),
                    (m.occlusion_texture, false),
                    (m.normal_texture, false),
                    (m.emissive_texture, true),
                    (m.stain_texture, true),
                ]
            })
            .filter_map(|(slot, colour)| Some((slot?, colour)))
            .collect();
        used.sort_unstable();
        used.dedup();
        let mut keys: HashMap<(usize, bool), Key> = HashMap::new();
        for p in &m.pending_textures {
            if let Bytes(file) = &p.source {
                keys.extend(
                    used.iter().filter(|u| u.0 == p.slot).map(|u| (*u, key(file, u.1, most))),
                );
            }
        }
        let mut all: HashMap<(usize, bool), Arc<Picture>> = HashMap::new();
        if let Ok(mut known) = self.pictures.lock() {
            known.retain(|_, p| p.strong_count() > 0);
            all.extend(keys.iter().filter_map(|(u, k)| Some((*u, known.get(k)?.upgrade()?))));
        }
        // Only the others have to be read.
        m.pending_textures.retain(|p| {
            let mut of = used.iter().filter(|u| u.0 == p.slot).peekable();
            of.peek().is_some() && of.any(|u| !all.contains_key(u))
        });
        // A damaged picture must not take the thread with it.
        let read = std::panic::AssertUnwindSafe(|| m.decode_textures());
        let _ = std::panic::catch_unwind(read);
        for u in used {
            // One that could not be read is no longer in its material.
            let Some(t) = m.textures.get(u.0).filter(|_| !all.contains_key(&u)) else { continue };
            let (w, h, rgba) = within(t, most);
            let picture = Arc::new(Picture {
                view: crate::viewer::upload_mipped(&self.device, &self.queue, w, h, &rgba, u.1),
                gloss: if u.1 { 1.0 } else { screen::gloss(1.0, Some(&rgba)) },
                bytes: u64::from(w) * u64::from(h) * 16 / 3,
            });
            if let (Some(key), Ok(mut known)) = (keys.get(&u), self.pictures.lock()) {
                known.insert(*key, Arc::downgrade(&picture));
            }
            all.insert(u, picture);
        }
        all
    }

    pub fn new_part(
        &self,
        positions: &[[f32; 3]],
        normals: &[[f32; 3]],
        uvs: &[[f32; 2]],
        indices: &[u32],
        material: Option<usize>,
    ) -> Part {
        let vertices = vertex_buffer(&self.device, positions, normals, uvs);
        let indices_buf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("game indices"),
            contents: bytemuck::cast_slice(indices),
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_SRC,
        });
        let bounds = around(positions);
        let count = indices.len() as u32;
        Part {
            moving: None,
            node: None,
            wheel: false,
            vertices,
            indices: indices_buf,
            count,
            material,
            bounds,
            numbers: None,
            edges: None,
            tiles: None,
            copy: None,
        }
    }

    /// Where the tiles of a mesh lie; none when they lie as all else does.
    /// `cut`: its picture cuts it out.
    fn tiles(&self, mesh: &bhippi_formats::Mesh, cut: bool) -> Option<Tiles> {
        let uvs = Some(&mesh.uvs2).filter(|u| !u.is_empty() && u.len() == mesh.positions.len())?;
        Some(Tiles {
            uvs: self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("game tiles"),
                contents: bytemuck::cast_slice(uvs),
                usage: wgpu::BufferUsages::VERTEX,
            }),
            cut: cut.then(|| vertex_buffer(&self.device, &mesh.positions, &mesh.normals, uvs)),
        })
    }

    /// What lets a mesh of a moving model move: its skin and blend shapes.
    fn moving(&self, mesh: bhippi_formats::Mesh) -> Option<Box<Moving>> {
        if mesh.skin.is_none() && mesh.morphs.is_empty() {
            return None;
        }
        let skinned = mesh.skin.as_ref().map(|skin| {
            let smooth;
            let normals = if skin.bind_normals.len() == skin.bind_positions.len() {
                &skin.bind_normals
            } else {
                smooth = bhippi_formats::smooth_normals(&skin.bind_positions, &mesh.indices);
                &smooth
            };
            let bones: Vec<SkinVertex> = skin
                .joints
                .iter()
                .zip(&skin.weights)
                .map(|(joints, w)| {
                    let total: f32 = w.iter().sum();
                    if total > 0.0 {
                        SkinVertex { joints: *joints, weights: w.map(|w| w / total) }
                    } else {
                        // No weights: it goes with the first bone, as in the viewer.
                        SkinVertex { joints: [0; 4], weights: [1.0, 0.0, 0.0, 0.0] }
                    }
                })
                .collect();
            (
                vertex_buffer(&self.device, &skin.bind_positions, normals, &mesh.uvs),
                self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("game skin"),
                    contents: bytemuck::cast_slice(&bones),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
            )
        });
        Some(Box::new(Moving { mesh, skinned }))
    }
}
