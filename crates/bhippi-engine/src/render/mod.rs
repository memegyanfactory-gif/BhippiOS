//! The game renderer (engine plan G2.15): draws a game's [`World`]
//! offscreen with wgpu and reads the frame back as BGRA bytes for the
//! frame transport (G2.5).
//!
//! 3D: a static sky (gradient with the sun's disc) that also lights the
//! scene softly; metallic-roughness meshes (model files or built-in
//! shapes) lit by one directional sun with three shadow cascades and up
//! to [`MAX_LIGHTS`] point and spot lights; filmic tone mapping; 4×
//! multisampling; opaque first, then transparent back to front. Shiny
//! surfaces and glass look into the picture of the rest (`screen`).
//! 2D (a `camera-2d` in the scene): sprites and tilemaps in draw order.
//! Both: particles as camera-facing quads, then the HUD on top (panels,
//! images, buttons with hover/pressed, and text from [`crate::text`]).
//!
//! Missing files are reported once each in [`GameRenderer::errors`].

pub mod components;
mod editor;
pub mod film;
mod gather;
mod geometry;
mod glare;
mod lamps;
pub mod math;
mod outline;
mod paint;
pub mod probes;
mod screen;
mod selection;
pub mod shapes;
mod stages;
mod studio;
pub mod views;
mod wear;
use gather::{Draw, Group, Scene};
use lamps::Source;
pub use selection::{Selection, Shot};

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use wgpu::util::DeviceExt as _;

use bhippi_formats::pose as posing;
pub use components::{
    Camera, Environment, EnvironmentMode, Light, LightKind, MeshRenderer, Primitive, Sky, Surface,
    register,
};
use math::{M4, V3};
use studio::{Layouts, Mark, Studio};
use views::Eye;

use crate::control::{Shading, ViewKind, ViewState};
use crate::files::kinds::UiKind;
use crate::hud::Placed;
use crate::moves;
use crate::particles;
use crate::text::{GlyphAtlas, TextEngine};
use crate::twod::{Camera2d, Sprite, Tilemap};
use crate::world::{Entity, World};

pub const MAX_LIGHTS: usize = 16;
pub const CASCADES: usize = 3;
/// The bits of a number in the draw order that say how edges are coloured.
const CLASS: u32 = 29;
/// Each cascade's shadow map, in texels a side.
pub const SHADOW_SIZE: u32 = 2048;
/// Shadows reach this far from the camera (metres).
pub const SHADOW_DISTANCE: f32 = 80.0;
const SAMPLES: u32 = 4;
/// The widest penumbra in texels of a sun without a `size` of its own, as the
/// agreed pictures (tests/golden) have it.
const PLAIN_PENUMBRA: f32 = 4.5;
/// And of one whose size is given.
const WIDE_PENUMBRA: f32 = 24.0;
/// How far a side of a bulb's shadow cube sees, in degrees: past the corner,
/// so that soft edges run on from side to side.
const CUBE_SIDE: f32 = 96.0;
/// The HUD glyph atlas, in texels a side.
const ATLAS_SIZE: u32 = 1024;
const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8UnormSrgb;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// A rendered frame: BGRA, sRGB, `width × height`, rows tight.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuLight {
    pos_range: [f32; 4],
    color: [f32; 4],
    dir_outer: [f32; 4],
    inner: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FrameU {
    view_proj: M4,
    inv_view_proj: M4,
    view: M4,
    camera_pos: [f32; 4],
    sun_dir: [f32; 4],
    sun_color: [f32; 4],
    sky_top: [f32; 4],
    sky_horizon: [f32; 4],
    sky_ground: [f32; 4],
    splits: [f32; 4],
    cascades: [M4; CASCADES],
    light_count: [u32; 4],
    lights: [GpuLight; MAX_LIGHTS],
    /// rgb linear, w 1 when the sky is shown instead.
    background: [f32; 4],
    /// The baked grid's corner; w 0 live, 1 baked, 2 none.
    grid_min: [f32; 4],
    /// Its size; w how far off a surface its light is read.
    grid_size: [f32; 4],
    /// For the editor's shading: 1 in a flat view, how much nearer edges
    /// are there, the axis the grid stands across.
    studio: [f32; 4],
    sun_texels: [f32; 4],
    spot_views: [M4; MAX_LIGHTS],
}

/// How one picture is drawn.
struct Look<'a> {
    size: (u32, u32),
    eye: Eye,
    state: ViewState,
    /// With what only the editor shows.
    editor: bool,
    /// IDs under the pixels are asked for (the editor).
    pick: bool,
    /// The picture itself; without it only IDs and depths.
    colour: bool,
    depth: bool,
    hide: &'a HashSet<Entity>,
    /// The scene is as it was for the last picture.
    keep: bool,
    /// Draw the outline of what is selected into the picture, for those
    /// without IDs.
    outline: Option<[f32; 3]>,
    /// What is selected; true for the lead's.
    chosen: &'a HashMap<crate::world::StableId, bool>,
}

/// A baked light grid on the GPU.
struct GpuGrid {
    min: V3,
    size: V3,
    lift: f32,
    /// Stable ids of the lights it holds.
    lights: Vec<u64>,
    group: wgpu::BindGroup,
    views: [wgpu::TextureView; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ObjectU {
    model: M4,
    normal: M4,
    color: [f32; 4],
    material: [f32; 4],
    emissive: [f32; 4],
    /// Where its bones start in the palette, its number in the ID picture,
    /// and for glass what `screen::glass` makes.
    skin: [u32; 4],
    /// How far each colour of light bleeds through.
    soft: [f32; 4],
    /// Lacquer, flakes and wear (`paint`); all zero for plain surfaces.
    coat: [f32; 4],
    worn: [f32; 4],
    core: [u32; 4],
    /// The light of what flashes in it, and what `paint::ROUND` tells of.
    lamp: [f32; 4],
    /// How often its picture of metal and roughness is laid down, and
    /// whether the red of that is what is left of the lacquer.
    maps: [f32; 4],
    /// Clean paint in its colour picture, and 1 when it is painted anew.
    clean: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    pos: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct QuadVertex {
    pos: [f32; 3],
    uv: [f32; 2],
    color: [f32; 4],
}

/// Which of its part's bones move a vertex, and how much.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SkinVertex {
    joints: [u16; 4],
    weights: [f32; 4],
}

/// The moving side of a part.
struct Moving {
    /// Its mesh as read: blend shapes are added to it, its skin says which
    /// bones move it.
    mesh: bhippi_formats::Mesh,
    /// The vertices where bones move them from, and the bones of each.
    skinned: Option<(wgpu::Buffer, wgpu::Buffer)>,
}

/// A part of one entity with blend shapes showing.
struct Morphed {
    weights: Vec<f32>,
    vertices: wgpu::Buffer,
    /// The last frame that drew it.
    frame: u64,
}

struct Part {
    moving: Option<Box<Moving>>,
    /// The bone it hangs on without a skin.
    node: Option<usize>,
    /// It is (part of) a wheel, by its name in the file.
    wheel: bool,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
    material: Option<usize>,
    /// Around its vertices.
    bounds: views::Bounds,
    /// Its vertices and triangles, once something asked for them.
    numbers: Option<geometry::Numbers>,
    /// Its edges as lines, and how many indices, once a view showed them.
    edges: Option<(wgpu::Buffer, u32)>,
    /// Where its tiles lie, when its material's do by UVs of their own.
    tiles: Option<Tiles>,
    /// It is an earlier part of the model once more: which, and what takes
    /// the points of that one to its own. The buffers are that one's.
    copy: Option<(usize, M4)>,
}

/// The second UVs of a part.
#[derive(Clone)]
struct Tiles {
    uvs: wgpu::Buffer,
    /// Its vertices with these in place of the first ones, for shadows and
    /// picking, which only read what a picture cuts out.
    cut: Option<wgpu::Buffer>,
}

impl Part {
    /// Its vertices are on bones.
    fn hangs(&self) -> bool {
        self.moving.as_ref().is_some_and(|m| m.skinned.is_some())
    }

    /// The same once more for `mesh`, whose points are this one's through
    /// `place`; this is the part `at`.
    fn again(&self, at: usize, place: M4, mesh: &bhippi_formats::Mesh) -> Self {
        Self {
            moving: None,
            node: None,
            wheel: false,
            vertices: self.vertices.clone(),
            indices: self.indices.clone(),
            count: self.count,
            material: mesh.material,
            bounds: around(&mesh.positions),
            numbers: None,
            edges: None,
            tiles: self.tiles.clone(),
            copy: Some((at, place)),
        }
    }
}

fn around(positions: &[V3]) -> views::Bounds {
    positions.iter().fold(None, |b, p| views::join(b, [*p, *p])).unwrap_or_default()
}

struct GpuMaterial {
    color: [f32; 4],
    metallic: f32,
    roughness: f32,
    emissive: [f32; 3],
    /// How often its colour picture is laid down; 0 without one.
    tiles: f32,
    /// `ObjectU::maps`.
    rough: [f32; 4],
    /// Strength of the normal map; 0 without one.
    bump: f32,
    /// How smooth its smoothest parts are.
    gloss: f32,
    transmission: f32,
    ior: f32,
    soft: [f32; 3],
    /// How far its shine runs along V, as on hair.
    strands: f32,
    cutoff: f32,
    /// A map says where it is metal and how rough.
    mapped: bool,
    maps: wgpu::BindGroup,
    /// Lacquer, flakes and what wears it; none for a plain material.
    finish: Option<paint::Finish>,
    /// What it can do as a lamp.
    lamp: Option<bhippi_formats::Lamp>,
    /// The maps themselves, for a material that wears: an entity's wear map
    /// goes with them.
    views: Option<[wgpu::TextureView; 6]>,
}

/// The bind group of a baked grid: its four volumes, and those on their own.
fn grid_group(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    dims: [u32; 3],
    volumes: &[Vec<[half::f16; 4]>; 4],
) -> (wgpu::BindGroup, [wgpu::TextureView; 4]) {
    let size = wgpu::Extent3d { width: dims[0], height: dims[1], depth_or_array_layers: dims[2] };
    let views = volumes.each_ref().map(|texels| {
        let bytes: Vec<u8> = texels.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
        let texture = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("baked light"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D3,
                format: wgpu::TextureFormat::Rgba16Float,
                texture_binding_view_dimension: None,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &bytes,
        );
        texture.create_view(&wgpu::TextureViewDescriptor::default())
    });
    let entries: Vec<wgpu::BindGroupEntry> = (0..4u32)
        .zip(&views)
        .map(|(binding, v)| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(v),
        })
        .collect();
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("baked light"),
        layout,
        entries: &entries,
    });
    (group, views)
}

/// The bind group of a material's maps: colour, metal and roughness,
/// occlusion, normal, glow, stain; then the wear map and the detail picture.
fn maps_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    maps: &[wgpu::TextureView; 6],
    [wear, detail]: [&wgpu::TextureView; 2],
) -> wgpu::BindGroup {
    let entry = |binding, view| wgpu::BindGroupEntry {
        binding,
        resource: wgpu::BindingResource::TextureView(view),
    };
    let map = |binding, i: usize| entry(binding, &maps[i]);
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("material maps"),
        layout,
        entries: &[
            map(0, 0),
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
            map(2, 1),
            map(3, 2),
            map(4, 3),
            map(5, 4),
            entry(6, wear),
            entry(7, detail),
            map(8, 5),
        ],
    })
}

/// How much light the sun and the sky give level ground.
fn ground_light(world: &World, sky: &Sky, env: &Environment) -> f32 {
    let bright = |c: [f32; 3]| math::dot(c, [0.2126, 0.7152, 0.0722]);
    let suns = world.query::<Light>().filter(|(_, l)| l.kind == LightKind::Directional);
    let sun = suns.min_by_key(|(e, _)| world.stable_id(*e)).map_or(0.0, |(e, l)| {
        let m = world.world_matrix(e);
        let up = math::normalize([m[2][0], m[2][1], m[2][2]])[1];
        bright(l.color) * l.intensity * up.max(0.0)
    });
    let overhead = |k: usize| 0.5 * (math::linear(sky.horizon[k]) + math::linear(sky.top[k]));
    match env.mode {
        EnvironmentMode::None => sun,
        _ => sun + bright([0, 1, 2].map(overhead)) * sky.ambient,
    }
}

/// How shadows are drawn: a little behind what casts them.
fn shadow_depth() -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: DEPTH,
        depth_write_enabled: Some(true),
        depth_compare: Some(wgpu::CompareFunction::Less),
        stencil: Default::default(),
        bias: wgpu::DepthBiasState { constant: 2, slope_scale: 1.5, clamp: 0.0 },
    }
}

struct GpuModel {
    /// Its skeleton and clips, when it has any.
    rig: Option<crate::anim::Rig>,
    parts: Vec<Part>,
    materials: Vec<GpuMaterial>,
    /// Around all its parts.
    bounds: views::Bounds,
    /// The lights its lamps can throw.
    rays: Vec<lamps::Ray>,
    /// The lamps one can look into.
    flares: Vec<glare::Flare>,
}

impl GpuModel {
    /// How each of its nodes has left its place (`anim::moved`).
    fn moved(&self, world: &World, e: Entity) -> Vec<Option<M4>> {
        let moved = |rig| crate::anim::moved(rig, &moves::shifts(world, e, rig));
        self.rig.as_ref().map_or_else(Vec::new, moved)
    }
}

struct Image {
    group: wgpu::BindGroup,
    size: [u32; 2],
}

struct PickTarget {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    depth: wgpu::TextureView,
    depth_texture: wgpu::Texture,
    depth_buffer: wgpu::Buffer,
    buffer: wgpu::Buffer,
}

struct Targets {
    pick: Option<PickTarget>,
    /// For the outline the GPU draws.
    mask: Option<outline::Mask>,
    /// For shiny surfaces and glass.
    screen: Option<screen::Screen>,
    /// Its picture and depths can be read by them.
    readable: bool,
    size: (u32, u32),
    msaa: wgpu::TextureView,
    depth: wgpu::TextureView,
    resolve: wgpu::Texture,
    readback: wgpu::Buffer,
    row: u32,
}

/// A growable uniform buffer read with dynamic offsets.
struct Dynamic {
    buffer: wgpu::Buffer,
    group: wgpu::BindGroup,
    stride: u64,
    capacity: u64,
    size: u64,
}

/// The pipelines that draw meshes, one set for still ones and one for
/// those that bones bend.
struct MeshPipelines {
    mesh: wgpu::RenderPipeline,
    blend: wgpu::RenderPipeline,
    pick: wgpu::RenderPipeline,
    pick_blend: wgpu::RenderPipeline,
    depth: wgpu::RenderPipeline,
    /// What a picture cuts out, seen from both sides, and its shadow.
    cut: wgpu::RenderPipeline,
    cut_depth: wgpu::RenderPipeline,
}

pub struct GameRenderer {
    pub selection: Option<Selection>,
    /// Test runs: one GPU device at a time (see [`crate::gpu_turn`]).
    _gpu_turn: crate::gpu_turn::GpuTurn,
    still: MeshPipelines,
    skinned: MeshPipelines,
    /// Every moving part's bone matrices, one after the other.
    palette: wgpu::Buffer,
    morphed: HashMap<(Entity, usize), Morphed>,
    frames: u64,
    pick_quad: wgpu::RenderPipeline,
    device: wgpu::Device,
    queue: wgpu::Queue,
    frame_buf: wgpu::Buffer,
    frame_group: wgpu::BindGroup,
    frame_layout: wgpu::BindGroupLayout,
    object_layout: wgpu::BindGroupLayout,
    dynamic_layout_vertex: wgpu::BindGroupLayout,
    /// What every mesh drawn needs. Those alike and next to each other in
    /// `order` are drawn as one.
    objects: wgpu::Buffer,
    /// Which of them are drawn, one after the other, for this camera.
    order: wgpu::Buffer,
    objects_group: wgpu::BindGroup,
    /// What the last picture was made of. Holds while only cameras and the
    /// selection change.
    scene: Option<Scene>,
    /// Its shiny and its glass meshes.
    special: screen::Special,
    cascade_views: Dynamic,
    quad_views: Dynamic,
    tex_layout: wgpu::BindGroupLayout,
    /// A material's five maps and their sampler.
    maps_layout: wgpu::BindGroupLayout,
    /// White everywhere: surfaces of one value.
    no_maps: wgpu::BindGroup,
    /// In the place of wear maps and the detail picture where there are none.
    nothing: wgpu::TextureView,
    /// Made with the first material that wears, and with the first that is
    /// drawn with lacquer, flakes or wear.
    detail: Option<wgpu::TextureView>,
    painted: paint::Painted,
    wear: wear::WearMaps,
    linear: wgpu::Sampler,
    pixel: wgpu::Sampler,
    sky: wgpu::RenderPipeline,
    quad_blend: wgpu::RenderPipeline,
    quad_add: wgpu::RenderPipeline,
    quad_overlay: wgpu::RenderPipeline,
    shadow_layers: Vec<wgpu::TextureView>,
    white: wgpu::BindGroup,
    dot: wgpu::BindGroup,
    shapes: HashMap<Primitive, GpuModel>,
    models: HashMap<String, Option<GpuModel>>,
    images: HashMap<String, Option<Image>>,
    grid_layout: wgpu::BindGroupLayout,
    /// Stands in where no light is baked.
    no_grid: wgpu::BindGroup,
    no_grid_views: [wgpu::TextureView; 4],
    grids: HashMap<String, Option<GpuGrid>>,
    project: PathBuf,
    /// For the last few picture sizes: the editor's views differ by a pixel.
    targets: Vec<Targets>,
    layouts: Layouts,
    studio: Option<Studio>,
    outliner: Option<outline::Outliner>,
    glarer: Option<glare::Glares>,
    /// Made when the first shiny or glass mesh shows.
    screens: Option<screen::Screens>,
    /// HUD text: the font, its glyph atlas and the atlas on the GPU.
    text: TextEngine,
    atlas: GlyphAtlas,
    atlas_group: Option<wgpu::BindGroup>,
    /// Problems (missing or unreadable files), each once.
    pub errors: Vec<String>,
    /// Where the time goes, when someone asks.
    pub stages: stages::Stages,
}

/// Room for `count` bone matrices.
fn palette_buffer(device: &wgpu::Device, count: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("game bones"),
        size: (count * std::mem::size_of::<M4>()) as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// Room for `count` meshes to draw.
fn objects_buffer(device: &wgpu::Device, count: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("game objects"),
        size: (count * std::mem::size_of::<ObjectU>()) as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// Room for `count` numbers of meshes to draw.
fn order_buffer(device: &wgpu::Device, count: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("game draw order"),
        size: (count * 4) as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn objects_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    objects: &wgpu::Buffer,
    palette: &wgpu::Buffer,
    order: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("game objects"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: objects.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: palette.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 2, resource: order.as_entire_binding() },
        ],
    })
}

/// The bind group of a buffer read with dynamic offsets.
fn dynamic_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    buffer: &wgpu::Buffer,
    size: u64,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("game dynamic"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer,
                offset: 0,
                size: wgpu::BufferSize::new(size),
            }),
        }],
    })
}

fn vertex_buffer(
    device: &wgpu::Device,
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    uvs: &[[f32; 2]],
) -> wgpu::Buffer {
    let vertices: Vec<Vertex> = (0..positions.len())
        .map(|i| Vertex {
            pos: positions[i],
            normal: normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0]),
            uv: uvs.get(i).copied().unwrap_or([0.0, 0.0]),
        })
        .collect();
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("game vertices"),
        contents: bytemuck::cast_slice(&vertices),
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_SRC,
    })
}

/// The middle and radius of a ball around a box of a mesh that stands as `m`.
fn round([lo, hi]: views::Bounds, m: &M4) -> (V3, f32) {
    let half = math::scale(math::sub(hi, lo), 0.5);
    let long = |c: [f32; 4]| math::dot([c[0], c[1], c[2]], [c[0], c[1], c[2]]).sqrt();
    // The furthest corner, wherever the axes point.
    let radius = (0..3).map(|i| long(m[i]) * half[i]).sum::<f32>();
    (math::point(m, math::add(lo, half)), radius * 1.001)
}

fn round_up(n: u64, to: u64) -> u64 {
    n.div_ceil(to) * to
}

impl GameRenderer {
    /// A renderer for the project at `project` (files are relative to it).
    pub fn new(project: &Path) -> Result<Self, String> {
        let gpu_turn = crate::gpu_turn::take();
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .or_else(|_| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                force_fallback_adapter: true,
                ..Default::default()
            }))
        })
        .map_err(|e| format!("No graphics adapter: {e}"))?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: adapter.limits(),
            // For the benches only.
            required_features: adapter.features() & wgpu::Features::TIMESTAMP_QUERY,
            ..Default::default()
        }))
        .map_err(|e| format!("The graphics device could not start: {e}"))?;
        device.on_uncaptured_error(std::sync::Arc::new(|e: wgpu::Error| {
            eprintln!("game renderer graphics error: {e}");
        }));
        let align = u64::from(device.limits().min_uniform_buffer_offset_alignment);
        let shader = |label, src: &str| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(src.into()),
            })
        };
        let game = shader("game", &paint::game_source(false, false, ""));
        let depth_shader = shader("game depth", &paint::depth_source());
        let quad = shader("game quads", include_str!("quad.wgsl"));

        let vf = wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT;
        let frame_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("game frame"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: vf,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });
        let dynamic_layout = |label, visibility, with_bones: bool| {
            let uniform = wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility,
                ty: wgpu::BindingType::Buffer {
                    // Objects with their bones are read by number.
                    ty: if with_bones {
                        wgpu::BufferBindingType::Storage { read_only: true }
                    } else {
                        wgpu::BufferBindingType::Uniform
                    },
                    has_dynamic_offset: !with_bones,
                    min_binding_size: None,
                },
                count: None,
            };
            let bones = wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            };
            let order = wgpu::BindGroupLayoutEntry { binding: 2, ..bones };
            let all = [uniform, bones, order];
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries: if with_bones { &all } else { &all[..1] },
            })
        };
        let object_layout = dynamic_layout("game object", vf, true);
        let dynamic_layout_vertex = dynamic_layout("game view", wgpu::ShaderStages::VERTEX, false);
        let maps_layout = {
            let map = |binding| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            };
            let sampler = wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: vf,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            };
            // Dents in the wear map move vertices.
            let wear = wgpu::BindGroupLayoutEntry { visibility: vf, ..map(6) };
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("material maps"),
                entries: &[map(0), sampler, map(2), map(3), map(4), map(5), wear, map(7), map(8)],
            })
        };
        let tex_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("game texture"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let frame_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("game frame"),
            size: std::mem::size_of::<FrameU>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shadow = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sun cascades"),
            size: wgpu::Extent3d {
                width: SHADOW_SIZE,
                height: SHADOW_SIZE,
                depth_or_array_layers: CASCADES as u32 + 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let shadow_array = shadow.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let shadow_layers = (0..=CASCADES as u32)
            .map(|i| {
                shadow.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2),
                    base_array_layer: i,
                    array_layer_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        let compare = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow compare"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let frame_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("game frame"),
            layout: &frame_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: frame_buf.as_entire_binding() },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&shadow_array),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&compare),
                },
            ],
        });
        let linear = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("game linear"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        let nothing = crate::viewer::upload_mipped(&device, &queue, 1, 1, &[0; 4], false);
        let no_maps = {
            let white = crate::viewer::upload_mipped(&device, &queue, 1, 1, &[255; 4], false);
            let maps = std::array::from_fn(|_| white.clone());
            maps_group(&device, &maps_layout, &linear, &maps, [&nothing; 2])
        };
        // Pixel art stays crisp: nearest filtering for sprites and tiles.
        let pixel = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("game pixel"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });

        let grid_layout = {
            let volume = |binding| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D3,
                    multisampled: false,
                },
                count: None,
            };
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("baked light"),
                entries: &[volume(0), volume(1), volume(2), volume(3)],
            })
        };
        let (no_grid, no_grid_views) = grid_group(
            &device,
            &queue,
            &grid_layout,
            [1; 3],
            &std::array::from_fn(|_| vec![[half::f16::ZERO; 4]]),
        );
        let mesh_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("game mesh"),
            bind_group_layouts: &[
                Some(&frame_layout),
                Some(&object_layout),
                Some(&maps_layout),
                Some(&grid_layout),
            ],
            immediate_size: 0,
        });
        let sky_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("game sky"),
            bind_group_layouts: &[Some(&frame_layout)],
            immediate_size: 0,
        });
        let depth_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("game depth"),
            bind_group_layouts: &[Some(&dynamic_layout_vertex), Some(&object_layout)],
            immediate_size: 0,
        });
        let cut_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("game cut-out depth"),
            bind_group_layouts: &[
                Some(&dynamic_layout_vertex),
                Some(&object_layout),
                Some(&maps_layout),
            ],
            immediate_size: 0,
        });
        let quad_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("game quads"),
            bind_group_layouts: &[Some(&dynamic_layout_vertex), Some(&tex_layout)],
            immediate_size: 0,
        });
        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2],
        };
        let quad_vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<QuadVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x4],
        };
        let msaa = wgpu::MultisampleState { count: SAMPLES, ..Default::default() };
        let depth_state = |write: bool, compare| wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(write),
            depth_compare: Some(compare),
            stencil: Default::default(),
            bias: Default::default(),
        };
        let color = |blend| {
            Some(wgpu::ColorTargetState {
                format: COLOR,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })
        };
        let pipeline = |label,
                        layout: &wgpu::PipelineLayout,
                        module: &wgpu::ShaderModule,
                        vs,
                        fs,
                        buffers: &[Option<wgpu::VertexBufferLayout>],
                        cull,
                        depth: wgpu::DepthStencilState,
                        blend: Option<wgpu::BlendState>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some(vs),
                    buffers,
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some(fs),
                    targets: &[if fs == "fs_pick" {
                        Some(wgpu::ColorTargetState {
                            format: wgpu::TextureFormat::R32Uint,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })
                    } else {
                        color(blend)
                    }],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState { cull_mode: cull, ..Default::default() },
                depth_stencil: Some(depth),
                multisample: if fs == "fs_pick" { Default::default() } else { msaa },
                multiview_mask: None,
                cache: None,
            })
        };
        let sky = pipeline(
            "game sky",
            &sky_layout,
            &game,
            "vs_sky",
            "fs_sky",
            &[],
            None,
            depth_state(false, wgpu::CompareFunction::Always),
            None,
        );
        let mesh_pipelines =
            |vs: &'static str,
             vs_depth: &str,
             vs_cut: &str,
             buffers: &[Option<wgpu::VertexBufferLayout>]| {
                let back = Some(wgpu::Face::Back);
                let solid = depth_state(true, wgpu::CompareFunction::Less);
                let pass = |label, fs, cull, depth, blend| {
                    pipeline(label, &mesh_layout, &game, vs, fs, buffers, cull, depth, blend)
                };
                let shadow = |layout: &wgpu::PipelineLayout, vs: &str, fs: Option<&str>| {
                    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                        label: Some("game cascades"),
                        layout: Some(layout),
                        vertex: wgpu::VertexState {
                            module: &depth_shader,
                            entry_point: Some(vs),
                            buffers,
                            compilation_options: Default::default(),
                        },
                        fragment: fs.map(|fs| wgpu::FragmentState {
                            module: &depth_shader,
                            entry_point: Some(fs),
                            targets: &[],
                            compilation_options: Default::default(),
                        }),
                        primitive: wgpu::PrimitiveState::default(),
                        depth_stencil: Some(shadow_depth()),
                        multisample: Default::default(),
                        multiview_mask: None,
                        cache: None,
                    })
                };
                MeshPipelines {
                    mesh: pass("game mesh", "fs_mesh", back, solid.clone(), None),
                    blend: pass(
                        "game mesh transparent",
                        "fs_mesh",
                        None,
                        depth_state(false, wgpu::CompareFunction::Less),
                        Some(wgpu::BlendState::ALPHA_BLENDING),
                    ),
                    pick: pass("editor mesh IDs", "fs_pick", back, solid.clone(), None),
                    pick_blend: pass("editor mesh IDs", "fs_pick", None, solid.clone(), None),
                    cut: pass("game mesh cut out", "fs_cut", None, solid, None),
                    depth: shadow(&depth_layout, vs_depth, None),
                    cut_depth: shadow(&cut_layout, vs_cut, Some("fs_cut")),
                }
            };
        let still = mesh_pipelines("vs_mesh", "vs_depth", "vs_cut", &[Some(vertex_layout.clone())]);
        let skin_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<SkinVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![3 => Uint16x4, 4 => Float32x4],
        };
        let skinned = mesh_pipelines(
            "vs_skinned",
            "vs_depth_skinned",
            "vs_cut_skinned",
            &[Some(vertex_layout.clone()), Some(skin_layout)],
        );
        let pick_quad = pipeline(
            "editor sprite IDs",
            &quad_layout,
            &quad,
            "vs_quad",
            "fs_pick",
            &[Some(quad_vertex_layout.clone())],
            None,
            depth_state(false, wgpu::CompareFunction::Always),
            None,
        );
        let additive = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::OVER,
        };
        let quads = |label, depth, blend| {
            pipeline(
                label,
                &quad_layout,
                &quad,
                "vs_quad",
                "fs_quad",
                &[Some(quad_vertex_layout.clone())],
                None,
                depth,
                Some(blend),
            )
        };
        let quad_blend = quads(
            "game quads",
            depth_state(false, wgpu::CompareFunction::LessEqual),
            wgpu::BlendState::ALPHA_BLENDING,
        );
        let quad_add = quads(
            "game quads additive",
            depth_state(false, wgpu::CompareFunction::LessEqual),
            additive,
        );
        let quad_overlay = quads(
            "game overlay",
            depth_state(false, wgpu::CompareFunction::Always),
            wgpu::BlendState::ALPHA_BLENDING,
        );
        let palette = palette_buffer(&device, 64);

        let make_dynamic = |label, layout: &wgpu::BindGroupLayout, size: u64, capacity: u64| {
            let stride = round_up(size, align);
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: stride * capacity,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let group = dynamic_group(&device, layout, &buffer, size);
            Dynamic { buffer, group, stride, capacity, size }
        };
        let objects = objects_buffer(&device, 256);
        let order = order_buffer(&device, 256);
        let objects_group = objects_group(&device, &object_layout, &objects, &palette, &order);
        let cascade_views =
            make_dynamic("game cascade views", &dynamic_layout_vertex, 64, CASCADES as u64);
        let quad_views = make_dynamic("game quad views", &dynamic_layout_vertex, 64, 2);

        let mut r = Self {
            _gpu_turn: gpu_turn,
            white: Self::texture_group(&device, &queue, &tex_layout, &linear, 1, 1, &[255; 4]),
            dot: {
                // A soft round dot for particles.
                let n = 64u32;
                let mut px = Vec::with_capacity((n * n * 4) as usize);
                for y in 0..n {
                    for x in 0..n {
                        let d = (((x as f32 + 0.5) / n as f32 - 0.5).powi(2)
                            + ((y as f32 + 0.5) / n as f32 - 0.5).powi(2))
                        .sqrt()
                            * 2.0;
                        let a = (1.0 - d).clamp(0.0, 1.0).powf(1.5);
                        px.extend_from_slice(&[255, 255, 255, (a * 255.0) as u8]);
                    }
                }
                Self::texture_group(&device, &queue, &tex_layout, &linear, n, n, &px)
            },
            device,
            queue,
            frame_buf,
            frame_group,
            frame_layout,
            object_layout,
            dynamic_layout_vertex,
            objects,
            order,
            objects_group,
            scene: None,
            special: Default::default(),
            cascade_views,
            quad_views,
            tex_layout,
            maps_layout,
            no_maps,
            nothing,
            detail: None,
            painted: Default::default(),
            wear: Default::default(),
            linear,
            pixel,
            sky,
            grid_layout,
            no_grid,
            no_grid_views,
            grids: HashMap::new(),
            still,
            skinned,
            palette,
            morphed: HashMap::new(),
            frames: 0,
            pick_quad,
            selection: None,
            quad_blend,
            quad_add,
            quad_overlay,
            shadow_layers,
            shapes: HashMap::new(),
            models: HashMap::new(),
            images: HashMap::new(),
            project: project.to_path_buf(),
            targets: Vec::new(),
            layouts: Layouts {
                mesh: mesh_layout,
                sky: sky_layout,
                quad: quad_layout,
                cut: cut_layout,
            },
            studio: None,
            outliner: None,
            glarer: None,
            screens: None,
            text: TextEngine::default(),
            atlas: GlyphAtlas::new(ATLAS_SIZE),
            atlas_group: None,
            stages: Default::default(),
            errors: Vec::new(),
        };
        for p in Primitive::ALL {
            let s = shapes::build(p);
            let part = r.new_part(&s.positions, &s.normals, &s.uvs, &s.indices, None);
            let bounds = part.bounds;
            let (parts, rays) = (vec![part], Vec::new());
            let flares = Vec::new();
            let model = GpuModel { rig: None, parts, materials: vec![], bounds, rays, flares };
            r.shapes.insert(p, model);
        }
        Ok(r)
    }

    fn texture_group(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        w: u32,
        h: u32,
        rgba: &[u8],
    ) -> wgpu::BindGroup {
        let tex = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("game texture"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            rgba,
        );
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("game texture"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(
                        &tex.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        })
    }

    fn new_part(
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

    fn report(&mut self, line: String) {
        if !self.errors.contains(&line) {
            self.errors.push(line);
        }
    }

    fn load_grid(&mut self, file: &str) {
        if self.grids.contains_key(file) {
            return;
        }
        let grid = match probes::LightGrid::read(&self.project.join(file)) {
            Ok(g) => {
                let (group, views) = grid_group(
                    &self.device,
                    &self.queue,
                    &self.grid_layout,
                    g.head.dims,
                    &g.volumes(),
                );
                Some(GpuGrid {
                    min: g.head.origin,
                    size: g.head.size,
                    lift: g.lift(),
                    group,
                    views,
                    lights: g.head.lights,
                })
            }
            Err(e) => {
                self.report(format!("baked light {file}: {e} The sky lights the scene instead."));
                None
            }
        };
        self.grids.insert(file.to_string(), grid);
    }

    fn load_model(&mut self, file: &str) {
        if self.models.contains_key(file) {
            return;
        }
        let path = self.project.join(file);
        let model = match bhippi_formats::read(&path) {
            Ok(mut m) => {
                m.decode_textures();
                // Colours are sRGB, the other maps linear.
                let mut views: HashMap<(usize, bool), wgpu::TextureView> = HashMap::new();
                let white =
                    crate::viewer::upload_mipped(&self.device, &self.queue, 1, 1, &[255; 4], false);
                let mut view = |device: &wgpu::Device, queue: &wgpu::Queue, slot, colour| {
                    let found = Option::and_then(slot, |i: usize| Some((i, m.textures.get(i)?)));
                    match found {
                        Some((i, t)) => views
                            .entry((i, colour))
                            .or_insert_with(|| {
                                let (w, h) = (t.width.max(1), t.height.max(1));
                                crate::viewer::upload_mipped(device, queue, w, h, &t.rgba, colour)
                            })
                            .clone(),
                        None => white.clone(),
                    }
                };
                let finishes = paint::Finish::all(&m);
                if self.detail.is_none() && finishes.iter().flatten().next().is_some() {
                    let side = paint::DETAIL as u32;
                    self.detail = Some(crate::viewer::upload_mipped(
                        &self.device,
                        &self.queue,
                        side,
                        side,
                        paint::detail(),
                        false,
                    ));
                }
                let mut material = |(mat, finish): (&bhippi_formats::Material, _)| {
                    let views = [
                        view(&self.device, &self.queue, mat.base_color_texture, true),
                        view(&self.device, &self.queue, mat.metal_rough_texture, false),
                        view(&self.device, &self.queue, mat.occlusion_texture, false),
                        view(&self.device, &self.queue, mat.normal_texture, false),
                        view(&self.device, &self.queue, mat.emissive_texture, true),
                        view(&self.device, &self.queue, mat.stain_texture, true),
                    ];
                    let finish: Option<paint::Finish> = finish;
                    let detail = self.detail.as_ref().filter(|_| finish.is_some());
                    GpuMaterial {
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
                        gloss: screen::gloss(
                            mat.roughness,
                            mat.metal_rough_texture
                                .and_then(|i| m.textures.get(i))
                                .map(|t| t.rgba.as_slice()),
                        ),
                        maps: maps_group(
                            &self.device,
                            &self.maps_layout,
                            &self.linear,
                            &views,
                            [&self.nothing, detail.unwrap_or(&self.nothing)],
                        ),
                        finish,
                        lamp: mat.lamp,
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
                        part.tiles = of
                            .filter(|mat| mat.tiled)
                            .and_then(|mat| self.tiles(&mesh, mat.cutoff > 0.0));
                        part
                    };
                    part.node = mesh.node;
                    let on = mesh.node.zip(rig.as_ref()).map(|(n, rig)| rig.chain(n));
                    // What goes round has no side that lies up for dust.
                    let first = mesh.skin.as_ref().and_then(|s| s.bones.first());
                    let runs =
                        first.is_some_and(|bone| m.belts.iter().any(|b| b.links.contains(bone)));
                    part.wheel =
                        runs || on.is_some_and(|mut c| c.any(|b| moves::is_wheel(&b.name)));
                    part.moving = self.moving(mesh);
                    parts.push(part);
                }
                Some(GpuModel { rig, parts, materials, bounds, rays, flares })
            }
            Err(e) => {
                self.report(format!("model {file}: {e}"));
                None
            }
        };
        self.models.insert(file.to_string(), model);
    }

    fn load_image(&mut self, file: &str) -> Option<[u32; 2]> {
        if !self.images.contains_key(file) {
            let path = self.project.join(file);
            let img = match image::open(&path) {
                Ok(i) => {
                    let rgba = i.to_rgba8();
                    let (w, h) = rgba.dimensions();
                    Some(Image {
                        group: Self::texture_group(
                            &self.device,
                            &self.queue,
                            &self.tex_layout,
                            &self.pixel,
                            w.max(1),
                            h.max(1),
                            rgba.as_raw(),
                        ),
                        size: [w, h],
                    })
                }
                Err(e) => {
                    self.report(format!("image {file}: {e}"));
                    None
                }
            };
            self.images.insert(file.to_string(), img);
        }
        self.images.get(file).and_then(|i| i.as_ref().map(|i| i.size))
    }

    /// The place in `targets` of those for this size. `readable`: shiny
    /// surfaces and glass look into them; graphics cards draw a little faster
    /// into those nothing reads.
    fn target(&mut self, w: u32, h: u32, picking: bool, readable: bool) -> usize {
        let found =
            self.targets.iter().position(|t| t.size == (w, h) && t.pick.is_some() == picking);
        if let Some(i) = found {
            if self.targets[i].readable || !readable {
                return i;
            }
            self.targets.remove(i);
        }
        let read = if readable {
            wgpu::TextureUsages::TEXTURE_BINDING
        } else {
            wgpu::TextureUsages::empty()
        };
        // Views of one layout have at most four sizes; older ones go.
        if self.targets.len() >= if picking { 4 } else { 1 } {
            self.targets.remove(0);
        }
        {
            let make = |samples, format, usage| {
                self.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("game target"),
                    size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
            };
            let msaa = make(SAMPLES, COLOR, wgpu::TextureUsages::RENDER_ATTACHMENT);
            let depth = make(SAMPLES, DEPTH, wgpu::TextureUsages::RENDER_ATTACHMENT | read);
            let resolve = make(
                1,
                COLOR,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC | read,
            );
            let row = (w * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
                * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
            let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("game readback"),
                size: u64::from(row) * u64::from(h),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let pick = picking.then(|| {
                let texture = make(
                    1,
                    wgpu::TextureFormat::R32Uint,
                    wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                );
                let depth = make(
                    1,
                    DEPTH,
                    wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                );
                PickTarget {
                    view: texture.create_view(&Default::default()),
                    texture,
                    depth: depth.create_view(&Default::default()),
                    depth_texture: depth,
                    depth_buffer: self.device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("editor depth readback"),
                        size: u64::from(row) * u64::from(h),
                        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                        mapped_at_creation: false,
                    }),
                    buffer: self.device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("editor ID readback"),
                        size: u64::from(row) * u64::from(h),
                        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                        mapped_at_creation: false,
                    }),
                }
            });
            self.targets.push(Targets {
                pick,
                mask: None,
                screen: None,
                readable,
                size: (w, h),
                msaa: msaa.create_view(&Default::default()),
                depth: depth.create_view(&Default::default()),
                resolve,
                readback,
                row,
            });
        }
        self.targets.len() - 1
    }

    /// Writes `items` into a dynamic buffer, growing it when needed.
    fn upload(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        d: &mut Dynamic,
        items: &[&[u8]],
    ) {
        let needed = items.len() as u64;
        if needed > d.capacity {
            let capacity = needed.next_power_of_two();
            d.buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("game dynamic"),
                size: d.stride * capacity,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            d.group = dynamic_group(device, layout, &d.buffer, d.size);
            d.capacity = capacity;
        }
        let mut bytes = vec![0u8; (d.stride * needed.max(1)) as usize];
        for (i, item) in items.iter().enumerate() {
            let at = i * d.stride as usize;
            bytes[at..at + item.len()].copy_from_slice(item);
        }
        queue.write_buffer(&d.buffer, 0, &bytes);
    }

    /// Draws `world` at `width × height` with its particles and HUD: the
    /// game's own picture, or the editor's views when there is a selection.
    pub fn render(
        &mut self,
        world: &World,
        particles: &[particles::Sprite],
        hud: &[Placed],
        width: u32,
        height: u32,
    ) -> Result<Frame, String> {
        let (width, height) = (width.max(1), height.max(1));
        let mut bgra = vec![0; width as usize * height as usize * 4];
        self.render_into(world, particles, hud, (width, height), &mut bgra)?;
        Ok(Frame { width, height, bgra })
    }

    /// `render`, into `out`: exactly `width × height × 4` bytes. No picture
    /// is ever made twice in memory.
    pub fn render_into(
        &mut self,
        world: &World,
        particles: &[particles::Sprite],
        hud: &[Placed],
        (w, h): (u32, u32),
        out: &mut [u8],
    ) -> Result<(), String> {
        if w == 0 || h == 0 || out.len() != w as usize * h as usize * 4 {
            return Err("The picture does not fit where it should go.".into());
        }
        if let Some(mut s) = self.selection.take() {
            let drawn = self.render_views(&mut s, world, particles, hud, (w, h), out);
            self.selection = Some(s);
            return drawn;
        }
        let aspect = w as f32 / h as f32;
        let (none, nothing) = (HashSet::new(), HashMap::new());
        let look = Look {
            size: (w, h),
            eye: self.game_eye(world, aspect).0,
            state: ViewState::default(),
            editor: false,
            pick: false,
            colour: true,
            depth: false,
            hide: &none,
            keep: false,
            outline: None,
            chosen: &nothing,
        };
        self.shoot(world, particles, hud, &look, Shot::default(), Some(out))?;
        Ok(())
    }

    /// The game's own camera: its place, and the lens when it has one.
    fn game_eye(&self, world: &World, aspect: f32) -> (Eye, M4, Camera) {
        if let Some((e, cam)) = world.query::<Camera2d>().next() {
            let m = world.world_matrix(e);
            return (Eye::sprites(&m, cam.view_height, aspect), m, Camera::default());
        }
        let found = world.query::<Camera>().next().map(|(e, c)| (world.world_matrix(e), c.clone()));
        let (m, cam) = found.unwrap_or_else(|| {
            let m = math::invert(&math::look_to(
                [0.0, 2.0, 6.0],
                math::sub([0.0, 0.0, 0.0], [0.0, 2.0, 6.0]),
                [0.0, 1.0, 0.0],
            ));
            (m, Camera::default())
        });
        (Eye::perspective(&m, &cam, aspect), m, cam)
    }

    /// Draws one picture of the world.
    fn shoot(
        &mut self,
        world: &World,
        particles: &[particles::Sprite],
        hud: &[Placed],
        look: &Look,
        // The view's last picture: its memory is used again.
        mut shot: Shot,
        // Where the picture goes instead of into the shot.
        out: Option<&mut [u8]>,
    ) -> Result<Shot, String> {
        self.stages.start();
        let (w, h) = look.size;
        let aspect = w as f32 / h as f32;
        let two_d = world.query::<Camera2d>().next().map(|(e, c)| (e, c.clone()));
        let shading = look.state.shading;
        // The game's lights, or the editor's studio.
        let lit = shading == Shading::Lit;
        let flat = look.eye.flat && two_d.is_none();

        // ---- camera ----
        let Eye { near, far, fov, .. } = look.eye;
        let (view, proj) = (look.eye.view(), look.eye.proj());
        // Flat views look from very far away.
        let cam_pos = if flat {
            math::sub(look.eye.pos, math::scale(look.eye.forward, 10_000.0))
        } else {
            look.eye.pos
        };
        let view_proj = math::mul(&proj, &view);
        let picking = look.pick;
        // Remembers an entity and gives its number in the ID picture.
        fn register(
            ids: &mut Vec<Option<crate::world::StableId>>,
            world: &World,
            e: Entity,
            picking: bool,
        ) -> u32 {
            if picking {
                ids.push(world.stable_id(e));
            }
            ids.len() as u32
        }

        // ---- lights ----
        let sky = world.query::<Sky>().next().map(|(_, s)| s.clone()).unwrap_or_default();
        let env = world.query::<Environment>().next().map(|(_, e)| e.clone()).unwrap_or_default();
        let atmosphere = env.show_sky && env.atmosphere && env.mode == EnvironmentMode::Live;
        let dark =
            if two_d.is_none() { lamps::darkness(ground_light(world, &sky, &env)) } else { 0.0 };
        let thrown = if two_d.is_none() && lit {
            // A flat view has nothing behind it.
            let ahead = if flat { [0.0; 3] } else { look.eye.forward };
            self.lamp_light(world, look.eye.pos, ahead, dark)
        } else {
            Vec::new()
        };
        let baked = env.baked.clone().filter(|_| env.mode == EnvironmentMode::Baked);
        if let Some(file) = &baked {
            self.load_grid(file);
        }
        let grid = baked.as_ref().and_then(|f| self.grids.get(f)?.as_ref());
        let mut sun: Option<(V3, [f32; 3], bool)> = None;
        let mut sun_slope = 0.;
        let mut sun_widest = PLAIN_PENUMBRA;
        let mut lights = [GpuLight::zeroed(); MAX_LIGHTS];
        let mut spot_views = [math::IDENTITY; MAX_LIGHTS];
        let mut spot_count = 0usize;
        let mut count = 0usize;
        if two_d.is_none() && lit {
            let mut own: Vec<(Entity, &Light)> = world.query::<Light>().collect();
            own.sort_by_key(|(e, _)| world.stable_id(*e));
            let mut found: Vec<Source> = own
                .into_iter()
                .map(|(e, l)| {
                    let (m, id) = (world.world_matrix(e), world.stable_id(e).map(|i| i.0));
                    Source {
                        light: l.clone(),
                        at: [m[3][0], m[3][1], m[3][2]],
                        ahead: math::normalize([-m[2][0], -m[2][1], -m[2][2]]),
                        kind: if l.kind == LightKind::Spot { lamps::SPOT } else { lamps::POINT },
                        baked: l.kind != LightKind::Directional
                            && !l.live
                            && grid.is_some_and(|g| id.is_some_and(|i| g.lights.contains(&i))),
                    }
                })
                .collect();
            // What vehicles throw goes where the scene leaves room.
            let own = |s: &&Source| s.light.kind != LightKind::Directional && !s.baked;
            let room = MAX_LIGHTS.saturating_sub(found.iter().filter(own).count());
            found.extend(thrown.into_iter().take(room).filter(|s| s.light.intensity > 0.0));
            let casts = |l: &Light| l.shadows && !flat && look.colour && l.range > 0.;
            // The spots still to come keep their place in the atlas.
            let mut spots_left =
                found.iter().filter(|s| s.light.kind == LightKind::Spot && casts(&s.light)).count();
            for Source { light: l, at: pos, ahead: fwd, kind, baked } in found {
                let shadowed = casts(&l);
                if l.kind == LightKind::Spot && shadowed {
                    spots_left -= 1;
                }
                // Lamps in the baked light are not drawn twice.
                if baked {
                    continue;
                }
                let rgb = l.color.map(|c| c * l.intensity);
                match l.kind {
                    LightKind::Directional if sun.is_none() => {
                        sun_slope = l.radius();
                        if l.size.is_some() {
                            sun_widest = WIDE_PENUMBRA;
                        }
                        sun = Some((math::scale(fwd, -1.0), rgb, l.shadows && !flat && look.colour))
                    }
                    LightKind::Directional => {}
                    _ if count < MAX_LIGHTS => {
                        lights[count] = GpuLight {
                            pos_range: [pos[0], pos[1], pos[2], l.range],
                            color: [rgb[0], rgb[1], rgb[2], kind],
                            dir_outer: [fwd[0], fwd[1], fwd[2], l.outer_angle.to_radians().cos()],
                            inner: [l.inner_angle.to_radians().cos(), 0.0, 0.0, l.radius()],
                        };
                        // A bulb's shadow takes six views, so it is only drawn
                        // for one whose size is given, while there is room.
                        let bulb = l.kind == LightKind::Point
                            && shadowed
                            && l.size.is_some()
                            && spot_count + 6 + spots_left <= MAX_LIGHTS;
                        if bulb {
                            let near = (l.range * 0.005).min(0.02);
                            let side = CUBE_SIDE.to_radians();
                            let proj = math::perspective(side, 1., near, l.range);
                            lights[count].inner =
                                [0., (spot_count + 1) as f32, 2. * (side * 0.5).tan(), l.radius()];
                            for (axis, way) in
                                [(0, 1.), (0, -1.), (1, 1.), (1, -1.), (2, 1.), (2, -1.)]
                            {
                                let mut dir = [0.; 3];
                                dir[axis] = way;
                                let view = math::look_to(pos, dir, [0., 1., 0.]);
                                spot_views[spot_count] = math::mul(&proj, &view);
                                spot_count += 1;
                            }
                        }
                        if l.kind == LightKind::Spot && shadowed {
                            let angle = l.outer_angle.to_radians();
                            let proj = math::perspective(
                                2. * angle,
                                1.,
                                (l.range * 0.005).min(0.02),
                                l.range,
                            );
                            spot_views[spot_count] =
                                math::mul(&proj, &math::look_to(pos, fwd, [0., 1., 0.]));
                            lights[count].inner[1] = (spot_count + 1) as f32;
                            lights[count].inner[2] = 2. * angle.tan();
                            lights[count].inner[3] = l.radius();
                            spot_count += 1;
                        }
                        count += 1;
                    }
                    _ => {}
                }
            }
        }

        // ---- cascades ----
        let shadows = sun.is_some_and(|s| s.2);
        let reach = far.min(SHADOW_DISTANCE).max(near + 0.1);
        let split = |i: usize| {
            let t = i as f32 / CASCADES as f32;
            let log = near.max(0.05) * (reach / near.max(0.05)).powf(t);
            let uni = near + (reach - near) * t;
            0.7 * log + 0.3 * uni
        };
        let mut cascades = [math::IDENTITY; CASCADES];
        let mut sun_texels = [0.; 4];
        sun_texels[3] = sun_slope;
        let mut splits = [f32::MAX; 4];
        splits[3] = sun_widest;
        if let Some((l, _, true)) = sun {
            let inv_view = math::invert(&view);
            for (c, out) in cascades.iter_mut().enumerate() {
                let (d0, d1) = (split(c), split(c + 1));
                splits[c] = d1;
                let (ty, tx) = ((fov / 2.0).tan(), (fov / 2.0).tan() * aspect);
                let mut corners = Vec::with_capacity(8);
                for d in [d0, d1] {
                    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                        corners.push(math::point(&inv_view, [sx * tx * d, sy * ty * d, -d]));
                    }
                }
                let centre =
                    math::scale(corners.iter().fold([0.0; 3], |a, p| math::add(a, *p)), 1.0 / 8.0);
                let radius = corners
                    .iter()
                    .map(|p| math::dot(math::sub(*p, centre), math::sub(*p, centre)).sqrt())
                    .fold(0.0f32, f32::max)
                    .ceil();
                // Snap the centre to whole texels so shadows do not shimmer as the camera moves.
                let rot = math::look_to([0.0; 3], math::scale(l, -1.0), [0.0, 1.0, 0.0]);
                let texel = 2.0 * radius / SHADOW_SIZE as f32;
                sun_texels[c] = texel;
                let mut c_ls = math::point(&rot, centre);
                c_ls[0] = (c_ls[0] / texel).floor() * texel;
                c_ls[1] = (c_ls[1] / texel).floor() * texel;
                let centre = math::point(&math::invert(&rot), c_ls);
                let back = radius + 100.0;
                let eye = math::add(centre, math::scale(l, back));
                let lv = math::look_to(eye, math::scale(l, -1.0), [0.0, 1.0, 0.0]);
                *out = math::mul(
                    &math::ortho(-radius, radius, -radius, radius, 0.0, back + radius),
                    &lv,
                );
            }
        }

        let srgb = |c: [f32; 3]| [math::linear(c[0]), math::linear(c[1]), math::linear(c[2])];
        let (top, hor, gnd) = (srgb(sky.top), srgb(sky.horizon), srgb(sky.ground));
        // One additional depth layer shared by all shadow-casting lamps.
        let tiles = match spot_count {
            0 | 1 => 1u32,
            2..=4 => 2,
            _ => 4,
        };
        let frame = FrameU {
            sun_texels,
            spot_views,
            view_proj,
            inv_view_proj: math::invert(&view_proj),
            view,
            camera_pos: [cam_pos[0], cam_pos[1], cam_pos[2], 1.0],
            sun_dir: sun.map_or([0.0, 1.0, 0.0, 0.0], |(d, _, _)| [d[0], d[1], d[2], 1.0]),
            sun_color: sun
                .map_or([0.0; 4], |(_, c, s)| [c[0], c[1], c[2], if s { 1.0 } else { 0.0 }]),
            sky_top: [top[0], top[1], top[2], sky.ambient],
            sky_horizon: [hor[0], hor[1], hor[2], if sky.sun_disc { 1.0 } else { 0.0 }],
            sky_ground: [
                gnd[0],
                gnd[1],
                gnd[2],
                if atmosphere && !flat { env.haze_distance } else { 0.0 },
            ],
            splits,
            cascades,
            light_count: [count as u32, tiles, 0, 0],
            lights,
            background: {
                let b = srgb(env.background);
                [b[0], b[1], b[2], if env.show_sky { 1.0 } else { 0.0 }]
            },
            grid_min: match (grid, env.mode) {
                (Some(g), _) => [g.min[0], g.min[1], g.min[2], 1.0],
                (None, EnvironmentMode::None) => [0.0, 0.0, 0.0, 2.0],
                (None, _) => [0.0; 4],
            },
            grid_size: grid.map_or([1.0; 4], |g| [g.size[0], g.size[1], g.size[2], g.lift]),
            studio: [
                if flat { 1.0 } else { 0.0 },
                if flat { look.eye.half * 0.006 / (far - near) } else { 0.0 },
                match look.eye.kind {
                    ViewKind::Side => 0.0,
                    ViewKind::Front => 2.0,
                    ViewKind::Persp | ViewKind::Top => 1.0,
                },
                0.0,
            ],
        };
        self.queue.write_buffer(&self.frame_buf, 0, bytemuck::bytes_of(&frame));

        // ---- meshes ----
        // Only the camera moved: what there is to draw is known.
        let known = self.scene.take().filter(|_| look.keep);
        let scene = match known {
            Some(scene) => scene,
            None => {
                let scene = self.gather(world, two_d.is_some(), dark);
                self.find_special(world, &scene, atmosphere);
                scene
            }
        };
        let groups = &scene.groups;
        let mut pick_ids = if picking { scene.ids.clone() } else { Vec::new() };
        let mut draws: Vec<Draw> = Vec::with_capacity(scene.draws.len());
        for d in scene.draws.iter().filter(|d| !look.hide.contains(&d.entity)) {
            // Glass is drawn over what is behind it, and lets light by.
            let blend = d.blend || (lit && self.special.glass.contains(&d.object));
            draws.push(Draw { depth: -math::point(&view, d.at)[2], blend, ..*d });
        }
        self.stages.mark("walk");
        // What lies beside the picture is not drawn; nor, in the editor's own
        // shading, what is smaller than a pixel.
        let sides = math::sides(&view_proj);
        for d in &mut draws {
            let Some((at, radius)) = d.round else { continue };
            d.seen = sides.iter().all(|s| math::dot([s[0], s[1], s[2]], at) + s[3] > -radius)
                && (lit || radius > look.eye.pixel(at, h) * 0.4);
        }
        // How far away the nearest of each group is.
        let mut nearest = vec![f32::MAX; groups.len()];
        for d in draws.iter().filter(|d| d.seen) {
            nearest[d.group] = nearest[d.group].min(d.depth);
        }
        // Opaque first, alike ones together and the nearest of those first;
        // then transparent back to front.
        draws.sort_by(|a, b| {
            a.blend.cmp(&b.blend).then_with(|| {
                if a.blend {
                    return b.depth.total_cmp(&a.depth);
                }
                let near = nearest[a.group].total_cmp(&nearest[b.group]);
                near.then(a.group.cmp(&b.group))
                    .then(b.seen.cmp(&a.seen))
                    .then(a.depth.total_cmp(&b.depth))
            })
        });
        // Those that look into the picture, in the order drawn.
        let among = |objects: &HashSet<u32>| -> Vec<bool> {
            draws.iter().map(|d| lit && objects.contains(&d.object)).collect()
        };
        let (glass, shiny) = (among(&self.special.glass), among(&self.special.shiny));
        let split =
            look.colour && (0..draws.len()).any(|i| draws[i].seen && (glass[i] || shiny[i]));
        let plain = match shading {
            Shading::Wire => 0,
            Shading::Xray => 4,
            _ => 3,
        };
        // Each one's number, and how its edges are coloured.
        let class = |d: &Draw| {
            let id = scene.ids.get(d.object as usize).copied().flatten();
            match id.and_then(|id| look.chosen.get(&id)) {
                Some(true) => 1,
                Some(false) => 2,
                None => plain,
            }
        };
        let order: Vec<u32> = draws.iter().map(|d| d.object | class(d) << CLASS).collect();
        self.stages.mark("cull and sort");
        if std::mem::size_of_val(order.as_slice()) as u64 > self.order.size() {
            self.order = order_buffer(&self.device, order.len().next_power_of_two());
            self.bind_objects();
        }
        if !order.is_empty() {
            self.queue.write_buffer(&self.order, 0, bytemuck::cast_slice(&order));
        }
        // Meshes in a row that are drawn at once: those `wanted`, with up to
        // `gap` others of their kind among them.
        let rows = |wanted: &dyn Fn(usize) -> bool, gap: usize| -> Vec<std::ops::Range<u32>> {
            let mut out: Vec<std::ops::Range<u32>> = Vec::new();
            for i in (0..draws.len()).filter(|i| wanted(*i)) {
                let d = &draws[i];
                if let Some(row) = out.last_mut() {
                    let first = &draws[row.start as usize];
                    let like = first.group == d.group
                        && first.blend == d.blend
                        && first.skinned == d.skinned
                        && glass[row.start as usize] == glass[i]
                        && first.morphed.is_none()
                        && d.morphed.is_none()
                        // An entity's own wear map goes with its mesh only.
                        && !(first.marked || d.marked);
                    let between = i - row.end as usize;
                    // Not over one that has its own shape or casts no shadow.
                    let same = || {
                        draws[row.end as usize..i].iter().all(|b| {
                            b.morphed.is_none()
                                && b.shadow == d.shadow
                                && b.skinned == d.skinned
                                && !b.dented
                        })
                    };
                    if like && between <= gap && same() {
                        row.end = i as u32 + 1;
                        continue;
                    }
                }
                out.push(i as u32..i as u32 + 1);
            }
            out
        };
        let cascade_bytes: Vec<&[u8]> =
            cascades.iter().chain(&spot_views[..spot_count]).map(bytemuck::bytes_of).collect();
        Self::upload(
            &self.device,
            &self.queue,
            &self.dynamic_layout_vertex,
            &mut self.cascade_views,
            &cascade_bytes,
        );

        self.stages.mark("upload");
        // ---- what only the editor shows ----
        let studio_on = !lit || look.state.wire_over || look.state.grid || flat;
        let wires = look.editor
            && two_d.is_none()
            && (look.state.wire_over || matches!(shading, Shading::Wire | Shading::Xray));
        if look.editor && studio_on && two_d.is_none() && self.studio.is_none() {
            self.studio = Some(Studio::new(&self.device, &self.layouts));
        }
        if look.editor
            && shading == Shading::Textured
            && draws.iter().any(|d| d.tiled)
            && let Some(studio) = &mut self.studio
        {
            studio.ready_tiled(&self.device, &self.layouts);
        }
        if wires {
            // A copy shows the edges of what it is like.
            let own = groups.iter().filter(|g| {
                let part = self.part_of(g.model.as_deref(), g.primitive, g.part);
                part.is_some_and(|p| p.copy.is_none())
            });
            let shown = own.map(|g| geometry::PartKey {
                model: g.model.clone(),
                primitive: g.primitive,
                part: g.part,
            });
            let shown = shown.collect();
            self.make_edges(&shown);
        }
        // ---- quads ----
        let mut quads: Vec<QuadVertex> = Vec::new();
        // (first vertex, count, texture: None = white, Some(""), dot, or an image), pipeline kind.
        #[derive(Clone, Copy, PartialEq)]
        enum Kind {
            Blend,
            Add,
            Overlay,
        }
        enum Tex {
            White,
            Dot,
            Image(String),
            Glyphs,
        }
        let mut batches: Vec<(u32, u32, Tex, Kind)> = Vec::new();
        let push_quad =
            |quads: &mut Vec<QuadVertex>, corners: [V3; 4], uv: [f32; 4], color: [f32; 4]| {
                let [u, v, uw, vh] = uv;
                let uvs = [[u, v + vh], [u + uw, v + vh], [u + uw, v], [u, v]];
                for i in [0, 1, 2, 0, 2, 3] {
                    quads.push(QuadVertex { pos: corners[i], uv: uvs[i], color });
                }
            };
        let mut quad_ids = Vec::new();
        if two_d.is_some() {
            // Tilemaps under sprites, then sprites by draw order.
            let maps: Vec<(Entity, Tilemap)> =
                world.query::<Tilemap>().map(|(e, t)| (e, t.clone())).collect();
            for (e, tm) in maps {
                if self.load_image(&tm.tileset).is_none() {
                    continue;
                }
                let m = world.world_matrix(e);
                if picking {
                    quad_ids.push(register(&mut pick_ids, world, e, picking));
                }
                let first = quads.len() as u32;
                let s = tm.tile_size;
                for ([x, y], uv) in tm.draw_list() {
                    let c = [[x, y - s, 0.0], [x + s, y - s, 0.0], [x + s, y, 0.0], [x, y, 0.0]]
                        .map(|p| math::point(&m, p));
                    push_quad(&mut quads, c, uv, [1.0; 4]);
                }
                batches.push((
                    first,
                    quads.len() as u32 - first,
                    Tex::Image(tm.tileset.clone()),
                    Kind::Overlay,
                ));
            }
            let mut sprites: Vec<(Entity, Sprite)> =
                world.query::<Sprite>().map(|(e, s)| (e, s.clone())).collect();
            sprites.sort_by_key(|(e, s)| (s.order, world.stable_id(*e)));
            for (e, s) in sprites {
                let Some(px) = self.load_image(&s.image) else { continue };
                let [sw, sh] = s.world_size(px);
                let (x0, y0) = (-s.pivot[0] * sw, -s.pivot[1] * sh);
                let m = world.world_matrix(e);
                let c = [
                    [x0, y0, 0.0],
                    [x0 + sw, y0, 0.0],
                    [x0 + sw, y0 + sh, 0.0],
                    [x0, y0 + sh, 0.0],
                ]
                .map(|p| math::point(&m, p));
                if picking {
                    quad_ids.push(register(&mut pick_ids, world, e, picking));
                }
                let first = quads.len() as u32;
                push_quad(&mut quads, c, s.uv(), math::linear4(s.tint));
                batches.push((first, 6, Tex::Image(s.image.clone()), Kind::Overlay));
            }
        }
        // Particles face the camera.
        let (right, up) =
            ([view[0][0], view[1][0], view[2][0]], [view[0][1], view[1][1], view[2][1]]);
        let effects =
            two_d.is_some() || (!flat && matches!(shading, Shading::Lit | Shading::Textured));
        for additive in [false, true].into_iter().filter(|_| effects) {
            let first = quads.len() as u32;
            for p in particles.iter().filter(|p| p.additive == additive) {
                let (r, u) = (math::scale(right, p.size / 2.0), math::scale(up, p.size / 2.0));
                let c = [
                    math::sub(math::sub(p.position, r), u),
                    math::sub(math::add(p.position, r), u),
                    math::add(math::add(p.position, r), u),
                    math::add(math::sub(p.position, r), u),
                ];
                push_quad(&mut quads, c, [0.0, 0.0, 1.0, 1.0], math::linear4(p.color));
            }
            let n = quads.len() as u32 - first;
            if n > 0 {
                batches.push((first, n, Tex::Dot, if additive { Kind::Add } else { Kind::Blend }));
            }
        }
        // The HUD, in screen points (one point per pixel here).
        let hud_first = quads.len() as u32;
        let mut hud_batches = Vec::new();
        // Every glyph the HUD needs goes into the atlas first; when it is
        // full, start it again with only this frame's glyphs.
        let laid: Vec<Option<crate::text::Laid>> = hud
            .iter()
            .map(|p| match (p.kind, p.text.as_deref()) {
                (UiKind::Text | UiKind::Button, Some(t)) if !t.is_empty() => {
                    Some(self.text.lay_out(t, p.font_size))
                }
                _ => None,
            })
            .collect();
        for attempt in 0..2 {
            let mut full = false;
            for (p, l) in hud.iter().zip(&laid) {
                for g in l.iter().flat_map(|l| &l.glyphs) {
                    full |= self.atlas.get(&self.text, g.glyph, p.font_size).is_err();
                }
            }
            if !full || attempt == 1 {
                break;
            }
            self.atlas.clear();
        }
        if self.atlas.take_dirty() || self.atlas_group.is_none() {
            self.atlas_group = Some(Self::texture_group(
                &self.device,
                &self.queue,
                &self.tex_layout,
                &self.pixel,
                self.atlas.size(),
                self.atlas.size(),
                &self.atlas.rgba(),
            ));
        }
        for (p, laid) in hud.iter().zip(&laid) {
            let [x, y, pw, ph] = p.rect;
            let mut color = math::linear4(p.color);
            if p.kind == UiKind::Button {
                let lift = if p.pressed {
                    -0.05
                } else if p.hovered {
                    0.06
                } else {
                    0.0
                };
                color = [color[0] + lift, color[1] + lift, color[2] + lift, color[3]]
                    .map(|c| c.clamp(0.0, 1.0));
            }
            let tex = match (&p.kind, &p.image) {
                (UiKind::Image, Some(img)) if self.load_image(img).is_some() => {
                    Tex::Image(img.clone())
                }
                (UiKind::Text, _) => Tex::Glyphs,
                _ => Tex::White,
            };
            if !matches!(tex, Tex::Glyphs) && !(color[3] <= 0.0 && matches!(tex, Tex::White)) {
                let first = quads.len() as u32;
                push_quad(
                    &mut quads,
                    [[x, y + ph, 0.0], [x + pw, y + ph, 0.0], [x + pw, y, 0.0], [x, y, 0.0]],
                    [0.0, 0.0, 1.0, 1.0],
                    color,
                );
                hud_batches.push((first, 6, tex, Kind::Overlay));
            }
            // Text: a text widget's own colour from its top-left; a
            // button's label centred, light or dark against its fill.
            let Some(laid) = laid else { continue };
            let (ox, oy, ink) = if p.kind == UiKind::Button {
                let lum = 0.2126 * p.color[0] + 0.7152 * p.color[1] + 0.0722 * p.color[2];
                let ink = if lum > 0.6 { [0.06, 0.06, 0.07, 1.0] } else { [1.0; 4] };
                (
                    (x + (pw - laid.size[0]) / 2.0).round(),
                    (y + (ph - laid.size[1]) / 2.0).round(),
                    math::linear4(ink),
                )
            } else {
                (x.round(), y.round(), math::linear4(p.color))
            };
            let first = quads.len() as u32;
            let inv = 1.0 / self.atlas.size() as f32;
            for g in &laid.glyphs {
                let Ok(Some(a)) = self.atlas.get(&self.text, g.glyph, p.font_size) else {
                    continue;
                };
                let [ax, ay, aw, ah] = a.rect.map(|v| v as f32);
                let gx = ox + (g.x + a.offset[0]) as f32;
                let gy = oy + (g.baseline - a.offset[1]) as f32;
                push_quad(
                    &mut quads,
                    [
                        [gx, gy + ah, 0.0],
                        [gx + aw, gy + ah, 0.0],
                        [gx + aw, gy, 0.0],
                        [gx, gy, 0.0],
                    ],
                    [ax * inv, ay * inv, aw * inv, ah * inv],
                    ink,
                );
            }
            let n = quads.len() as u32 - first;
            if n > 0 {
                hud_batches.push((first, n, Tex::Glyphs, Kind::Overlay));
            }
        }
        // Where things without a surface stand.
        let mark_first = quads.len() as u32;
        let mut mark_squares: Vec<(u32, u32)> = Vec::new();
        if look.editor && two_d.is_none() && look.state.grid {
            let marks: Vec<(Entity, Mark)> = world
                .entities()
                .filter(|e| !look.hide.contains(e) && world.get::<MeshRenderer>(*e).is_none())
                .filter_map(|e| {
                    if let Some(l) = world.get::<Light>(e) {
                        return Some((e, Mark::Light(l.kind)));
                    }
                    if let Some(c) = world.get::<Camera>(e) {
                        return Some((e, Mark::Camera { half: (c.fov.to_radians() / 2.0).tan() }));
                    }
                    let bare = world.children(e).is_empty()
                        && world.get::<crate::world::Transform>(e).is_some();
                    bare.then_some((e, Mark::Empty))
                })
                .collect();
            let mut squares = Vec::new();
            for (e, kind) in marks {
                let m = world.world_matrix(e);
                let at = [m[3][0], m[3][1], m[3][2]];
                if look.eye.on(at).is_none_or(|p| p.iter().any(|v| v.abs() > 1.2)) {
                    continue;
                }
                let px = look.eye.pixel(at, h);
                let chosen = world.stable_id(e).and_then(|id| look.chosen.get(&id));
                let color = match (chosen, kind) {
                    (Some(true), _) => [0.26, 1.0, 0.64, 1.0],
                    (Some(false), _) => [1.0; 4],
                    (None, Mark::Light(_)) => [1.0, 0.80, 0.36, 1.0],
                    (None, Mark::Camera { .. }) => [0.55, 0.78, 1.0, 1.0],
                    (None, Mark::Empty) => [0.72, 0.74, 0.78, 1.0],
                };
                quads.extend(studio::mark(kind, &m, &look.eye, px, math::linear4(color)));
                let (r, u) =
                    (math::scale(look.eye.right, 10.0 * px), math::scale(look.eye.up, 10.0 * px));
                let c = [
                    math::sub(math::sub(at, r), u),
                    math::sub(math::add(at, r), u),
                    math::add(math::add(at, r), u),
                    math::add(math::sub(at, r), u),
                ];
                squares.push((register(&mut pick_ids, world, e, picking), c));
            }
            let lines = quads.len() as u32;
            for (i, (id, c)) in squares.into_iter().enumerate() {
                push_quad(&mut quads, c, [0.0, 0.0, 1.0, 1.0], [1.0; 4]);
                mark_squares.push((lines + i as u32 * 6, id));
            }
        }
        let mark_lines = mark_first..quads.len() as u32 - 6 * mark_squares.len() as u32;
        let quad_vb = (!quads.is_empty()).then(|| {
            self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("game quads"),
                contents: bytemuck::cast_slice(&quads),
                usage: wgpu::BufferUsages::VERTEX,
            })
        });
        let world_quads = math::mul(&proj, &view);
        let screen = math::ortho(0.0, w as f32, h as f32, 0.0, -1.0, 1.0);
        Self::upload(
            &self.device,
            &self.queue,
            &self.dynamic_layout_vertex,
            &mut self.quad_views,
            &[bytemuck::bytes_of(&world_quads), bytemuck::bytes_of(&screen)],
        );
        let _ = hud_first;

        // ---- passes ----
        let clear = two_d.as_ref().map(|(_, c)| {
            let l = math::linear4(c.clear_color);
            wgpu::Color { r: l[0] as f64, g: l[1] as f64, b: l[2] as f64, a: 1.0 }
        });
        let glares = if look.colour && effects && lit && two_d.is_none() {
            self.glares(world, look.eye.pos, look.eye.forward, dark)
        } else {
            Vec::new()
        };
        let shines = !glares.is_empty();
        let glare_vb = shines.then(|| {
            self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("glare"),
                contents: bytemuck::cast_slice(&glares),
                usage: wgpu::BufferUsages::VERTEX,
            })
        });
        if shines && self.glarer.is_none() {
            self.glarer = Some(glare::Glares::new(&self.device, &self.dynamic_layout_vertex));
        }
        self.stages.mark("quads");
        let target = self.target(w, h, look.editor, split || shines);
        if split {
            self.ready_screen(target, &look.eye);
        }
        self.stages.ready(&self.device, &self.queue);
        let outline = look.outline.filter(|_| {
            look.colour && two_d.is_none() && shading != Shading::Wire && !look.chosen.is_empty()
        });
        if let Some(lead) = outline {
            self.ready_outline(target, lead);
        }
        let mut encoder = self.device.create_command_encoder(&Default::default());
        if shadows || spot_count > 0 {
            for layer in 0..=CASCADES {
                let spot = layer == CASCADES;
                if (spot && spot_count == 0) || (!spot && !shadows) {
                    continue;
                }
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some(if spot { "spot atlas" } else { "sun cascade" }),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.shadow_layers[layer],
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: self.stages.pass("shadows"),
                    ..Default::default()
                });
                let views = if spot { &spot_views[..spot_count] } else { &cascades[layer..=layer] };
                for (tile, matrix) in views.iter().enumerate() {
                    if spot {
                        let side = SHADOW_SIZE / tiles;
                        let x = tile as u32 % tiles * side;
                        let y = tile as u32 / tiles * side;
                        pass.set_viewport(x as f32, y as f32, side as f32, side as f32, 0., 1.);
                        pass.set_scissor_rect(x, y, side, side);
                    }
                    let c = layer + tile;
                    pass.set_bind_group(
                        0,
                        &self.cascade_views.group,
                        &[(c as u64 * self.cascade_views.stride) as u32],
                    );
                    let sides = math::sides(matrix);
                    let near = |d: &Draw| {
                        d.round.is_none_or(|(at, radius)| {
                            sides.iter().all(|s| math::dot([s[0], s[1], s[2]], at) + s[3] > -radius)
                        })
                    };
                    let cast = |i: usize| draws[i].shadow && !draws[i].blend && near(&draws[i]);
                    pass.set_bind_group(1, &self.objects_group, &[]);
                    for row in rows(&cast, 6) {
                        let d = &draws[row.start as usize];
                        let g = &groups[d.group];
                        let Some(part) = self.part_of(g.model.as_deref(), g.primitive, g.part)
                        else {
                            continue;
                        };
                        let with = self.pipelines(d.skinned);
                        let still = paint::Kind { skinned: d.skinned, tiled: d.tiled };
                        let dented = self.painted.of(still).filter(|_| d.dented);
                        if d.cut {
                            pass.set_pipeline(&with.cut_depth);
                            pass.set_bind_group(2, self.maps_of(d, g), &[]);
                        } else if let Some(p) = dented {
                            pass.set_pipeline(&p.dented);
                            pass.set_bind_group(2, self.maps_of(d, g), &[]);
                        } else {
                            pass.set_pipeline(&with.depth);
                        }
                        self.bind_vertices(&mut pass, part, d, false);
                        pass.draw_indexed(0..part.count, 0, row);
                    }
                }
            }
        }
        let t = &self.targets[target];
        let ids = t.pick.as_ref().filter(|_| picking);
        let studio = self.studio.as_ref();
        // The picture in one go, or what is solid first and then, over it,
        // what looks into that. Glare reads the depths of all of it, so it
        // comes after, and what is over the picture after that.
        #[derive(Clone, Copy, PartialEq)]
        enum Go {
            Whole,
            Under,
            Over,
            Shine,
        }
        let goes: &[Go] = match (look.colour, split, shines) {
            (false, ..) => &[],
            (true, false, false) => &[Go::Whole],
            (true, false, true) => &[Go::Whole, Go::Shine],
            (true, true, false) => &[Go::Under, Go::Over],
            (true, true, true) => &[Go::Under, Go::Over, Go::Shine],
        };
        let last = goes.last().copied();
        let colour = goes.iter().map(|go| (None, *go));
        for (pick, go) in colour.chain(ids.map(|p| (Some(p), Go::Whole))) {
            let ends = pick.is_some() || Some(go) == last;
            let mut into_picture = None;
            if go == Go::Over
                && let (Some(with), Some(screen)) = (&self.screens, &t.screen)
            {
                with.capture(&mut encoder, screen, &mut self.stages);
                let grid = baked.as_ref().and_then(|f| self.grids.get(f)?.as_ref());
                into_picture = self.screen_group(t, grid).map(|group| (with, group));
            }
            let resolve = t.resolve.create_view(&Default::default());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("game frame"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: pick.map_or(&t.msaa, |p| &p.view),
                    resolve_target: (pick.is_none() && (ends || go == Go::Under))
                        .then_some(&resolve),
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: if matches!(go, Go::Over | Go::Shine) {
                            wgpu::LoadOp::Load
                        } else {
                            wgpu::LoadOp::Clear(if pick.is_some() {
                                wgpu::Color::TRANSPARENT
                            } else {
                                clear.unwrap_or(wgpu::Color::BLACK)
                            })
                        },
                        store: if pick.is_some() || !ends {
                            wgpu::StoreOp::Store
                        } else {
                            wgpu::StoreOp::Discard
                        },
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: pick.map_or(&t.depth, |p| &p.depth),
                    // Without any it is only read.
                    depth_ops: (go != Go::Shine).then_some(wgpu::Operations {
                        load: if go == Go::Over {
                            wgpu::LoadOp::Load
                        } else {
                            wgpu::LoadOp::Clear(1.0)
                        },
                        store: if pick.is_some() || outline.is_some() || !ends {
                            wgpu::StoreOp::Store
                        } else {
                            wgpu::StoreOp::Discard
                        },
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: self.stages.pass(match (pick.is_some(), go) {
                    (true, _) => "ids",
                    (_, Go::Over) => "shiny and glass",
                    (_, Go::Shine) => "glare",
                    _ => "picture",
                }),
                ..Default::default()
            });
            if let (Go::Shine, Some(with), Some(vb)) = (go, &self.glarer, &glare_vb) {
                let depths = with.depths(&self.device, &t.depth);
                pass.set_pipeline(&with.pipeline);
                pass.set_bind_group(0, &self.quad_views.group, &[0]);
                pass.set_bind_group(1, &depths, &[]);
                pass.set_vertex_buffer(0, vb.slice(..));
                pass.draw(0..6, 0..glares.len() as u32);
            } else if two_d.is_none() {
                let whole = |pass: &mut wgpu::RenderPass<'_>, pipeline: &wgpu::RenderPipeline| {
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(0, &self.frame_group, &[]);
                    pass.draw(0..3, 0..1);
                };
                // Without depths the grid can only lie behind.
                let behind = flat || matches!(shading, Shading::Wire | Shading::Xray);
                let mut ground = studio.filter(|_| pick.is_none() && look.state.grid);
                if go == Go::Over && behind {
                    ground = None;
                }
                if pick.is_none() && go != Go::Over {
                    whole(
                        &mut pass,
                        match studio {
                            Some(s) if !lit || flat => &s.backdrop,
                            _ => &self.sky,
                        },
                    );
                    if behind && let Some(s) = ground.take() {
                        whole(&mut pass, &s.grid_behind);
                    }
                }
                let grid = baked.as_ref().and_then(|f| self.grids.get(f)?.as_ref());
                let grid_group = grid.map_or(&self.no_grid, |g| &g.group);
                if go == Go::Under {
                    ground = None;
                }
                let surfaces = pick.is_some() || shading != Shading::Wire;
                // Groups 0 and 3 are the same for every mesh; the rest is set
                // when it changes.
                pass.set_bind_group(0, &self.frame_group, &[]);
                pass.set_bind_group(1, &self.objects_group, &[]);
                pass.set_bind_group(3, grid_group, &[]);
                let (mut piped, mut mapped) = (None, None);
                // Group 3 is the one with the picture in it.
                let mut looking = false;
                let wanted = |i: usize| {
                    surfaces
                        && draws[i].seen
                        && match go {
                            Go::Whole => true,
                            Go::Under => !draws[i].blend,
                            Go::Over => draws[i].blend || shiny[i],
                            Go::Shine => false,
                        }
                };
                for row in rows(&wanted, 0) {
                    let d = &draws[row.start as usize];
                    let g = &groups[d.group];
                    if d.blend
                        && let Some(s) = ground.take()
                    {
                        whole(&mut pass, &s.grid);
                        piped = None;
                    }
                    let Some(part) = self.part_of(g.model.as_deref(), g.primitive, g.part) else {
                        continue;
                    };
                    let with = self.pipelines(d.skinned);
                    let shaded = studio.map(|s| if d.skinned { &s.skinned } else { &s.still });
                    let kind = paint::Kind { skinned: d.skinned, tiled: d.tiled };
                    let coated = self.painted.of(kind).filter(|_| d.painted);
                    let tiled = studio.filter(|_| d.tiled).and_then(|s| s.tiled(d.skinned));
                    let first = row.start as usize;
                    let looks_in = glass[first] || !(d.blend || d.cut);
                    let into = into_picture.as_ref().filter(|_| looks_in);
                    if into.is_some() != looking {
                        looking = into.is_some();
                        pass.set_bind_group(3, into.map_or(grid_group, |(_, group)| group), &[]);
                    }
                    // And whether it reads where the tiles lie.
                    let (pipeline, by_tiles): (&wgpu::RenderPipeline, bool) =
                        match (pick.is_some(), shaded, shading) {
                            (true, ..) if d.blend || d.cut => (&with.pick_blend, false),
                            (true, ..) => (&with.pick, false),
                            (_, Some(s), Shading::Solid) => (&s.solid, false),
                            (_, Some(s), Shading::Xray) => (&s.xray, false),
                            (_, Some(s), Shading::Textured) => {
                                let [whole, blend] =
                                    tiled.unwrap_or([&s.textured, &s.textured_blend]);
                                (if d.blend { blend } else { whole }, tiled.is_some())
                            }
                            _ if let Some(p) = coated => {
                                let with = if d.blend {
                                    &p.blend
                                } else if d.cut {
                                    &p.cut
                                } else {
                                    &p.mesh
                                };
                                (with, d.tiled)
                            }
                            _ if d.blend => (&with.blend, false),
                            _ if d.cut => (&with.cut, false),
                            _ => (&with.mesh, false),
                        };
                    let (pipeline, by_tiles) = into.map_or((pipeline, by_tiles), |(with, _)| {
                        (with.pipeline(kind, glass[first], d.painted), d.painted && d.tiled)
                    });
                    if piped.replace(pipeline) != Some(pipeline) {
                        pass.set_pipeline(pipeline);
                    }
                    let maps = self.maps_of(d, g);
                    if mapped.replace(maps) != Some(maps) {
                        pass.set_bind_group(2, maps, &[]);
                    }
                    self.bind_vertices(&mut pass, part, d, by_tiles);
                    pass.draw_indexed(0..part.count, 0, row);
                }
                if let Some(s) = ground.take() {
                    whole(&mut pass, &s.grid);
                }
                let edges =
                    wires && go != Go::Under && (pick.is_none() || shading == Shading::Wire);
                if looking && edges {
                    pass.set_bind_group(3, grid_group, &[]);
                }
                let through = matches!(shading, Shading::Wire | Shading::Xray);
                if edges {
                    pass.set_bind_group(2, &self.no_maps, &[]);
                }
                for chosen in [false, true].into_iter().filter(|_| edges) {
                    let wanted =
                        |i: usize| draws[i].seen && matches!(order[i] >> CLASS, 1 | 2) == chosen;
                    for row in rows(&wanted, 0) {
                        let d = &draws[row.start as usize];
                        let g = &groups[d.group];
                        let part = self.part_of(g.model.as_deref(), g.primitive, g.part);
                        let lines = part.and_then(|p| Some((p, p.edges.as_ref()?)));
                        let (Some((part, (lines, count))), Some(s)) = (lines, studio) else {
                            continue;
                        };
                        let with = if d.skinned { &s.skinned } else { &s.still };
                        pass.set_pipeline(match pick {
                            Some(_) => &with.edges_pick,
                            None if through => &with.edges_through,
                            None => &with.edges,
                        });
                        self.bind_vertices(&mut pass, part, d, false);
                        pass.set_index_buffer(lines.slice(..), wgpu::IndexFormat::Uint32);
                        pass.draw_indexed(0..*count, 0, row);
                    }
                }
            }
            if let Some(vb) = quad_vb.as_ref().filter(|_| ends) {
                pass.set_vertex_buffer(0, vb.slice(..));
                let group = |tex: &Tex| -> &wgpu::BindGroup {
                    match tex {
                        Tex::White => &self.white,
                        Tex::Dot => &self.dot,
                        Tex::Glyphs => self.atlas_group.as_ref().unwrap_or(&self.white),
                        Tex::Image(f) => self
                            .images
                            .get(f)
                            .and_then(|i| i.as_ref())
                            .map_or(&self.white, |i| &i.group),
                    }
                };
                for (view_slot, list) in [(0u64, &batches), (1, &hud_batches)] {
                    pass.set_bind_group(
                        0,
                        &self.quad_views.group,
                        &[(view_slot * self.quad_views.stride) as u32],
                    );
                    for (index, (first, n, tex, kind)) in list.iter().enumerate() {
                        if pick.is_some() {
                            if view_slot != 0 {
                                break;
                            }
                            let Some(&id) = quad_ids.get(index) else {
                                break;
                            };
                            pass.set_pipeline(&self.pick_quad);
                            pass.set_bind_group(1, group(tex), &[]);
                            pass.draw(*first..*first + *n, id..id + 1);
                            continue;
                        }
                        pass.set_pipeline(match kind {
                            Kind::Blend => &self.quad_blend,
                            Kind::Add => &self.quad_add,
                            Kind::Overlay => &self.quad_overlay,
                        });
                        pass.set_bind_group(1, group(tex), &[]);
                        pass.draw(*first..*first + *n, 0..1);
                    }
                }
                if let Some(s) = studio.filter(|_| !mark_squares.is_empty()) {
                    pass.set_bind_group(0, &self.quad_views.group, &[0]);
                    pass.set_bind_group(1, &self.white, &[]);
                    if pick.is_none() {
                        pass.set_pipeline(&s.marks);
                        pass.draw(mark_lines.clone(), 0..1);
                    } else {
                        pass.set_pipeline(&self.pick_quad);
                        for (first, id) in &mark_squares {
                            let id = *id | studio::MARK;
                            pass.draw(*first..*first + 6, id..id + 1);
                        }
                    }
                }
            }
        }
        if outline.is_some() {
            let marked = |i: usize| draws[i].seen && matches!(order[i] >> CLASS, 1 | 2);
            let rows = rows(&marked, 0);
            if !rows.is_empty() {
                self.draw_outline(&mut encoder, t, &look.eye, (&draws, groups), &rows);
            }
        }
        let want_depth = look.depth;
        let mut copy = |texture: &wgpu::Texture, buffer: &wgpu::Buffer| {
            encoder.copy_texture_to_buffer(
                texture.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(t.row),
                        rows_per_image: Some(h),
                    },
                },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            )
        };
        if look.colour {
            copy(&t.resolve, &t.readback);
        }
        if let Some(p) = ids {
            copy(&p.texture, &p.buffer);
            if want_depth {
                copy(&p.depth_texture, &p.depth_buffer);
            }
        }
        self.stages.resolve(&mut encoder);
        self.stages.mark("record");
        self.queue.submit([encoder.finish()]);
        self.stages.mark("submit");
        if let Some(p) = ids {
            p.buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
            if want_depth {
                p.depth_buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
            }
        }
        if look.colour {
            t.readback.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        }
        self.device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| e.to_string())?;
        self.stages.mark("wait for the GPU");
        self.stages.read(&self.device);
        self.stages.start();
        // The rows without what fills them up.
        let rows = |buffer: &wgpu::Buffer, out: &mut [u8]| -> Result<(), String> {
            {
                let data = buffer.slice(..).get_mapped_range().map_err(|e| e.to_string())?;
                let wide = w as usize * 4;
                for (to, from) in out.chunks_exact_mut(wide).zip(data.chunks_exact(t.row as usize))
                {
                    to.copy_from_slice(&from[..wide]);
                }
            }
            buffer.unmap();
            Ok(())
        };
        let count = w as usize * h as usize;
        if look.colour {
            match out {
                Some(out) => {
                    shot.bgra.clear();
                    rows(&t.readback, out)?;
                }
                None => {
                    shot.bgra.resize(count * 4, 0);
                    rows(&t.readback, &mut shot.bgra)?;
                }
            }
        }
        match ids {
            Some(p) => {
                shot.pixels.resize(count, 0);
                rows(&p.buffer, bytemuck::cast_slice_mut(&mut shot.pixels))?;
            }
            None => shot.pixels.clear(),
        }
        match ids.filter(|_| want_depth) {
            Some(p) => {
                shot.depths.resize(count, 0.0);
                rows(&p.depth_buffer, bytemuck::cast_slice_mut(&mut shot.depths))?;
            }
            None => shot.depths.clear(),
        }
        (shot.key, shot.eye, shot.width, shot.height) = (None, look.eye, w, h);
        shot.wires = shading == Shading::Wire;
        shot.ids = pick_ids;
        self.scene = Some(scene);
        self.stages.mark("copy out");
        Ok(shot)
    }

    fn pipelines(&self, skinned: bool) -> &MeshPipelines {
        if skinned { &self.skinned } else { &self.still }
    }

    /// A part's vertices as they are drawn: its own, those its bones move,
    /// or the entity's copy with its blend shapes. `tiled`: and where its
    /// tiles lie.
    fn bind_vertices(&self, pass: &mut wgpu::RenderPass<'_>, part: &Part, d: &Draw, tiled: bool) {
        let cut = part.tiles.as_ref().filter(|_| !tiled).and_then(|t| t.cut.as_ref());
        let mut vertices = cut.unwrap_or(&part.vertices);
        let bound = part.moving.as_ref().and_then(|m| m.skinned.as_ref()).filter(|_| d.skinned);
        if let Some((bind, bones)) = bound {
            vertices = bind;
            pass.set_vertex_buffer(1, bones.slice(..));
        }
        if let Some(m) = d.morphed.and_then(|key| self.morphed.get(&key)) {
            vertices = &m.vertices;
        }
        if let Some(t) = part.tiles.as_ref().filter(|_| tiled) {
            pass.set_vertex_buffer(1 + u32::from(d.skinned), t.uvs.slice(..));
        }
        pass.set_vertex_buffer(0, vertices.slice(..));
        pass.set_index_buffer(part.indices.slice(..), wgpu::IndexFormat::Uint32);
    }

    fn part_of(
        &self,
        model: Option<&str>,
        primitive: Option<Primitive>,
        part: usize,
    ) -> Option<&Part> {
        match (model, primitive) {
            (Some(f), _) => self.models.get(f)?.as_ref()?.parts.get(part),
            (None, Some(p)) => self.shapes.get(&p)?.parts.get(part),
            _ => None,
        }
    }
}

use bytemuck::Zeroable as _;

#[cfg(test)]
mod tests;
