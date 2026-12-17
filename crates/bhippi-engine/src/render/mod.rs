//! The game renderer (engine plan G2.15): draws a game's [`World`]
//! offscreen with wgpu and reads the frame back as BGRA bytes for the
//! frame transport (G2.5).
//!
//! 3D: a static sky (gradient with the sun's disc) that also lights the
//! scene softly; metallic-roughness meshes (model files or built-in
//! shapes) lit by one directional sun with three shadow cascades and up
//! to [`MAX_LIGHTS`] point and spot lights; filmic tone mapping; 4×
//! multisampling; opaque first, then transparent back to front.
//! 2D (a `camera-2d` in the scene): sprites and tilemaps in draw order.
//! Both: particles as camera-facing quads, then the HUD on top (panels,
//! images, buttons with hover/pressed, and text from [`crate::text`]).
//!
//! Missing files are reported once each in [`GameRenderer::errors`].

pub mod components;
pub mod math;
pub mod probes;
mod selection;
pub mod shapes;
pub use selection::Selection;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use wgpu::util::DeviceExt as _;

use bhippi_formats::pose as posing;
pub use components::{
    Camera, Environment, EnvironmentMode, Light, LightKind, MeshRenderer, Primitive, Sky, Surface,
    register,
};
use math::{M4, V3};

use crate::files::kinds::UiKind;
use crate::hud::Placed;
use crate::particles;
use crate::text::{GlyphAtlas, TextEngine};
use crate::twod::{Camera2d, Sprite, Tilemap};
use crate::world::{Entity, World};

pub const MAX_LIGHTS: usize = 16;
pub const CASCADES: usize = 3;
/// Each cascade's shadow map, in texels a side.
pub const SHADOW_SIZE: u32 = 2048;
/// Shadows reach this far from the camera (metres).
pub const SHADOW_DISTANCE: f32 = 80.0;
const SAMPLES: u32 = 4;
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
}

/// A baked light grid on the GPU.
struct GpuGrid {
    min: V3,
    size: V3,
    lift: f32,
    /// Stable ids of the lights it holds.
    lights: Vec<u64>,
    group: wgpu::BindGroup,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ObjectU {
    model: M4,
    normal: M4,
    color: [f32; 4],
    material: [f32; 4],
    emissive: [f32; 4],
    /// x: where its bones start in the palette.
    skin: [u32; 4],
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
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
    material: Option<usize>,
}

struct GpuMaterial {
    color: [f32; 4],
    metallic: f32,
    roughness: f32,
    emissive: [f32; 3],
    textured: bool,
    /// Strength of the normal map; 0 without one.
    bump: f32,
    maps: wgpu::BindGroup,
}

/// The bind group of a baked grid: its four volumes.
fn grid_group(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    dims: [u32; 3],
    volumes: &[Vec<[half::f16; 4]>; 4],
) -> wgpu::BindGroup {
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
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("baked light"),
        layout,
        entries: &entries,
    })
}

/// The bind group of a material's maps: colour, metal and roughness,
/// occlusion, normal, glow.
fn maps_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    maps: [wgpu::TextureView; 5],
) -> wgpu::BindGroup {
    let map = |binding, i: usize| wgpu::BindGroupEntry {
        binding,
        resource: wgpu::BindingResource::TextureView(&maps[i]),
    };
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
        ],
    })
}

struct GpuModel {
    /// Its skeleton and clips, when it has any.
    rig: Option<crate::anim::Rig>,
    parts: Vec<Part>,
    materials: Vec<GpuMaterial>,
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
}

pub struct GameRenderer {
    pub selection: Option<Selection>,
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
    object_layout: wgpu::BindGroupLayout,
    dynamic_layout_vertex: wgpu::BindGroupLayout,
    objects: Dynamic,
    cascade_views: Dynamic,
    quad_views: Dynamic,
    tex_layout: wgpu::BindGroupLayout,
    /// A material's five maps and their sampler.
    maps_layout: wgpu::BindGroupLayout,
    /// White everywhere: surfaces of one value.
    no_maps: wgpu::BindGroup,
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
    grids: HashMap<String, Option<GpuGrid>>,
    project: PathBuf,
    targets: Option<Targets>,
    /// HUD text: the font, its glyph atlas and the atlas on the GPU.
    text: TextEngine,
    atlas: GlyphAtlas,
    atlas_group: Option<wgpu::BindGroup>,
    /// Problems (missing or unreadable files), each once.
    pub errors: Vec<String>,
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

/// The bind group of a buffer read with dynamic offsets, with a second
/// buffer beside it when the layout has one.
fn dynamic_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    buffer: &wgpu::Buffer,
    size: u64,
    extra: Option<&wgpu::Buffer>,
) -> wgpu::BindGroup {
    let one = wgpu::BindGroupEntry {
        binding: 0,
        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
            buffer,
            offset: 0,
            size: wgpu::BufferSize::new(size),
        }),
    };
    let beside =
        extra.map(|b| wgpu::BindGroupEntry { binding: 1, resource: b.as_entire_binding() });
    let entries: Vec<_> = std::iter::once(one).chain(beside).collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("game dynamic"),
        layout,
        entries: &entries,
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
        usage: wgpu::BufferUsages::VERTEX,
    })
}

fn round_up(n: u64, to: u64) -> u64 {
    n.div_ceil(to) * to
}

impl GameRenderer {
    /// A renderer for the project at `project` (files are relative to it).
    pub fn new(project: &Path) -> Result<Self, String> {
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
        let game = shader("game", include_str!("game.wgsl"));
        let depth_shader = shader("game depth", include_str!("depth.wgsl"));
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
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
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
            let both = [uniform, bones];
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries: if with_bones { &both } else { &both[..1] },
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
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            };
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("material maps"),
                entries: &[map(0), sampler, map(2), map(3), map(4), map(5)],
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
                depth_or_array_layers: CASCADES as u32,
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
        let shadow_layers = (0..CASCADES as u32)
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
        let no_maps = {
            let white = crate::viewer::upload_mipped(&device, &queue, 1, 1, &[255; 4], false);
            maps_group(&device, &maps_layout, &linear, std::array::from_fn(|_| white.clone()))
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
        let no_grid = grid_group(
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
            |vs: &'static str, vs_depth: &str, buffers: &[Option<wgpu::VertexBufferLayout>]| {
                let back = Some(wgpu::Face::Back);
                let solid = depth_state(true, wgpu::CompareFunction::Less);
                let pass = |label, fs, cull, depth, blend| {
                    pipeline(label, &mesh_layout, &game, vs, fs, buffers, cull, depth, blend)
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
                    pick_blend: pass("editor mesh IDs", "fs_pick", None, solid, None),
                    depth: device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                        label: Some("game cascades"),
                        layout: Some(&depth_layout),
                        vertex: wgpu::VertexState {
                            module: &depth_shader,
                            entry_point: Some(vs_depth),
                            buffers,
                            compilation_options: Default::default(),
                        },
                        fragment: None,
                        primitive: wgpu::PrimitiveState::default(),
                        depth_stencil: Some(wgpu::DepthStencilState {
                            format: DEPTH,
                            depth_write_enabled: Some(true),
                            depth_compare: Some(wgpu::CompareFunction::Less),
                            stencil: Default::default(),
                            bias: wgpu::DepthBiasState {
                                constant: 2,
                                slope_scale: 2.0,
                                clamp: 0.0,
                            },
                        }),
                        multisample: Default::default(),
                        multiview_mask: None,
                        cache: None,
                    }),
                }
            };
        let still = mesh_pipelines("vs_mesh", "vs_depth", &[Some(vertex_layout.clone())]);
        let skin_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<SkinVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![3 => Uint16x4, 4 => Float32x4],
        };
        let skinned = mesh_pipelines(
            "vs_skinned",
            "vs_depth_skinned",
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

        let make_dynamic = |label,
                            layout: &wgpu::BindGroupLayout,
                            size: u64,
                            capacity: u64,
                            extra: Option<&wgpu::Buffer>| {
            let stride = round_up(size, align);
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: stride * capacity,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let group = dynamic_group(&device, layout, &buffer, size, extra);
            Dynamic { buffer, group, stride, capacity, size }
        };
        let objects = make_dynamic(
            "game objects",
            &object_layout,
            std::mem::size_of::<ObjectU>() as u64,
            256,
            Some(&palette),
        );
        let cascade_views =
            make_dynamic("game cascade views", &dynamic_layout_vertex, 64, CASCADES as u64, None);
        let quad_views = make_dynamic("game quad views", &dynamic_layout_vertex, 64, 2, None);

        let mut r = Self {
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
            object_layout,
            dynamic_layout_vertex,
            objects,
            cascade_views,
            quad_views,
            tex_layout,
            maps_layout,
            no_maps,
            linear,
            pixel,
            sky,
            grid_layout,
            no_grid,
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
            targets: None,
            text: TextEngine::default(),
            atlas: GlyphAtlas::new(ATLAS_SIZE),
            atlas_group: None,
            errors: Vec::new(),
        };
        for p in [
            Primitive::Cube,
            Primitive::Sphere,
            Primitive::Plane,
            Primitive::Cylinder,
            Primitive::Capsule,
        ] {
            let s = shapes::build(p);
            let part = r.part(&s.positions, &s.normals, &s.uvs, &s.indices, None);
            r.shapes.insert(p, GpuModel { rig: None, parts: vec![part], materials: vec![] });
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

    fn part(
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
            usage: wgpu::BufferUsages::INDEX,
        });
        let count = indices.len() as u32;
        Part { moving: None, vertices, indices: indices_buf, count, material }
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
            Ok(g) => Some(GpuGrid {
                min: g.head.origin,
                size: g.head.size,
                lift: g.lift(),
                group: grid_group(
                    &self.device,
                    &self.queue,
                    &self.grid_layout,
                    g.head.dims,
                    &g.volumes(),
                ),
                lights: g.head.lights,
            }),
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
                let materials = m
                    .materials
                    .iter()
                    .map(|mat| GpuMaterial {
                        color: mat.base_color,
                        metallic: mat.metallic,
                        roughness: mat.roughness,
                        emissive: mat.emissive,
                        textured: mat.base_color_texture.is_some(),
                        bump: mat.normal_texture.map_or(0.0, |_| mat.normal_scale),
                        maps: maps_group(
                            &self.device,
                            &self.maps_layout,
                            &self.linear,
                            [
                                view(&self.device, &self.queue, mat.base_color_texture, true),
                                view(&self.device, &self.queue, mat.metal_rough_texture, false),
                                view(&self.device, &self.queue, mat.occlusion_texture, false),
                                view(&self.device, &self.queue, mat.normal_texture, false),
                                view(&self.device, &self.queue, mat.emissive_texture, true),
                            ],
                        ),
                    })
                    .collect();
                let still = m.bones.is_empty() && m.morph_channels.is_empty();
                let rig = (!still).then(|| crate::anim::Rig::of(&m));
                let parts = std::mem::take(&mut m.meshes)
                    .into_iter()
                    .filter(|mesh| !mesh.indices.is_empty())
                    .map(|mesh| {
                        let mut part = self.part(
                            &mesh.positions,
                            &mesh.normals,
                            &mesh.uvs,
                            &mesh.indices,
                            mesh.material,
                        );
                        part.moving = self.moving(mesh);
                        part
                    })
                    .collect();
                Some(GpuModel { rig, parts, materials })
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

    fn targets(&mut self, w: u32, h: u32) -> &Targets {
        if self
            .targets
            .as_ref()
            .is_none_or(|t| t.size != (w, h) || t.pick.is_some() != self.selection.is_some())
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
            let depth = make(SAMPLES, DEPTH, wgpu::TextureUsages::RENDER_ATTACHMENT);
            let resolve = make(
                1,
                COLOR,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            );
            let row = (w * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
                * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
            let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("game readback"),
                size: u64::from(row) * u64::from(h),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let pick = self.selection.as_ref().map(|_| {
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
            self.targets = Some(Targets {
                pick,
                size: (w, h),
                msaa: msaa.create_view(&Default::default()),
                depth: depth.create_view(&Default::default()),
                resolve,
                readback,
                row,
            });
        }
        self.targets.as_ref().expect("just made")
    }

    /// Writes `items` into a dynamic buffer, growing it when needed.
    fn upload(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        d: &mut Dynamic,
        items: &[&[u8]],
        extra: Option<&wgpu::Buffer>,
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
            d.group = dynamic_group(device, layout, &d.buffer, d.size, extra);
            d.capacity = capacity;
        }
        let mut bytes = vec![0u8; (d.stride * needed.max(1)) as usize];
        for (i, item) in items.iter().enumerate() {
            let at = i * d.stride as usize;
            bytes[at..at + item.len()].copy_from_slice(item);
        }
        queue.write_buffer(&d.buffer, 0, &bytes);
    }

    /// Draws `world` at `width × height` with its particles and HUD.
    pub fn render(
        &mut self,
        world: &World,
        particles: &[particles::Sprite],
        hud: &[Placed],
        width: u32,
        height: u32,
    ) -> Result<Frame, String> {
        let (w, h) = (width.max(1), height.max(1));
        let aspect = w as f32 / h as f32;
        let two_d = world.query::<Camera2d>().next().map(|(e, c)| (e, c.clone()));

        // ---- camera ----
        let (view, proj, cam_pos, near, far, fov) = if let Some((e, cam)) = &two_d {
            let m = world.world_matrix(*e);
            let (hh, hw) = (cam.view_height / 2.0, cam.view_height / 2.0 * aspect);
            let view = math::look_to([m[3][0], m[3][1], 100.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]);
            (
                view,
                math::ortho(-hw, hw, -hh, hh, 0.0, 200.0),
                [m[3][0], m[3][1], 100.0],
                0.0,
                200.0,
                0.0,
            )
        } else {
            let found =
                world.query::<Camera>().next().map(|(e, c)| (world.world_matrix(e), c.clone()));
            let (m, cam) = found.unwrap_or_else(|| {
                let m = math::invert(&math::look_to(
                    [0.0, 2.0, 6.0],
                    math::sub([0.0, 0.0, 0.0], [0.0, 2.0, 6.0]),
                    [0.0, 1.0, 0.0],
                ));
                (m, Camera::default())
            });
            let eye = [m[3][0], m[3][1], m[3][2]];
            let forward = math::normalize([-m[2][0], -m[2][1], -m[2][2]]);
            let up = math::normalize([m[1][0], m[1][1], m[1][2]]);
            let view = math::look_to(eye, forward, up);
            let fov = cam.fov.to_radians();
            (view, math::perspective(fov, aspect, cam.near, cam.far), eye, cam.near, cam.far, fov)
        };
        let proj = self.selection.as_ref().map_or(proj, |s| math::mul(&s.projection(), &proj));
        let view_proj = math::mul(&proj, &view);
        let picking = self.selection.is_some();
        let mut pick_ids = Vec::new();
        let mut register = |e| {
            if picking {
                pick_ids.push(world.stable_id(e));
            }
            pick_ids.len() as u32
        };

        // ---- lights ----
        let sky = world.query::<Sky>().next().map(|(_, s)| s.clone()).unwrap_or_default();
        let env = world.query::<Environment>().next().map(|(_, e)| e.clone()).unwrap_or_default();
        let baked = env.baked.clone().filter(|_| env.mode == EnvironmentMode::Baked);
        if let Some(file) = &baked {
            self.load_grid(file);
        }
        let grid = baked.as_ref().and_then(|f| self.grids.get(f)?.as_ref());
        let mut sun: Option<(V3, [f32; 3], bool)> = None;
        let mut lights = [GpuLight::zeroed(); MAX_LIGHTS];
        let mut count = 0usize;
        if two_d.is_none() {
            let mut found: Vec<(Entity, Light)> =
                world.query::<Light>().map(|(e, l)| (e, l.clone())).collect();
            found.sort_by_key(|(e, _)| world.stable_id(*e));
            for (e, l) in found {
                // Lamps in the baked light are not drawn twice.
                let id = world.stable_id(e).map(|i| i.0);
                if l.kind != LightKind::Directional
                    && !l.live
                    && grid.is_some_and(|g| id.is_some_and(|i| g.lights.contains(&i)))
                {
                    continue;
                }
                let m = world.world_matrix(e);
                let pos = [m[3][0], m[3][1], m[3][2]];
                let fwd = math::normalize([-m[2][0], -m[2][1], -m[2][2]]);
                let rgb = l.color.map(|c| c * l.intensity);
                match l.kind {
                    LightKind::Directional if sun.is_none() => {
                        sun = Some((math::scale(fwd, -1.0), rgb, l.shadows))
                    }
                    LightKind::Directional => {}
                    _ if count < MAX_LIGHTS => {
                        lights[count] = GpuLight {
                            pos_range: [pos[0], pos[1], pos[2], l.range],
                            color: [
                                rgb[0],
                                rgb[1],
                                rgb[2],
                                if l.kind == LightKind::Spot { 1.0 } else { 0.0 },
                            ],
                            dir_outer: [fwd[0], fwd[1], fwd[2], l.outer_angle.to_radians().cos()],
                            inner: [l.inner_angle.to_radians().cos(), 0.0, 0.0, 0.0],
                        };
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
        let mut splits = [f32::MAX; 4];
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
        let frame = FrameU {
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
                if env.show_sky && env.atmosphere && env.mode == EnvironmentMode::Live {
                    env.haze_distance
                } else {
                    0.0
                },
            ],
            splits,
            cascades,
            light_count: [count as u32, 0, 0, 0],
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
        };
        self.queue.write_buffer(&self.frame_buf, 0, bytemuck::bytes_of(&frame));

        // ---- meshes ----
        struct Draw {
            pick: u32,
            model: Option<String>,
            primitive: Option<Primitive>,
            part: usize,
            object: u32,
            /// The model's material, for its maps.
            material: Option<usize>,
            blend: bool,
            shadow: bool,
            depth: f32,
            /// Bent by its bones.
            skinned: bool,
            /// Blend shapes show: the entity's own copy of the part.
            morphed: Option<(Entity, usize)>,
        }
        let mut object_data: Vec<ObjectU> = Vec::new();
        let mut draws: Vec<Draw> = Vec::new();
        let mut bones: Vec<M4> = Vec::new();
        self.frames += 1;
        if two_d.is_none() {
            let mut meshes: Vec<(Entity, MeshRenderer)> =
                world.query::<MeshRenderer>().map(|(e, m)| (e, m.clone())).collect();
            meshes.sort_by_key(|(e, _)| world.stable_id(*e));
            for (e, mr) in meshes {
                if !mr.visible {
                    continue;
                }
                let world_m = world.world_matrix(e);
                let depth = -math::point(&view, [world_m[3][0], world_m[3][1], world_m[3][2]])[2];
                if let Some(file) = mr.model.clone() {
                    self.load_model(&file);
                    let Some(Some(model)) = self.models.get(&file) else { continue };
                    // The meshes stand in metres already (`Model::root` is
                    // only for posing bones).
                    let m = world_m;
                    let normal = math::transpose(&math::invert(&m));
                    // Without an animation a model stands as its file shows it.
                    let pose = world
                        .get::<crate::anim::Animation>(e)
                        .zip(model.rig.as_ref())
                        .map(|(a, rig)| crate::anim::pose(rig, Some(a)));
                    for (i, part) in model.parts.iter().enumerate() {
                        let moving = pose.as_ref().zip(part.moving.as_deref());
                        let skin = moving.and_then(|(p, m)| Some((p, m.mesh.skin.as_ref()?)));
                        let first = bones.len() as u32;
                        if let Some((p, skin)) = skin {
                            bones.extend(skin.bones.iter().zip(&skin.inverse_bind).map(
                                |(&b, bind)| {
                                    let at = p.bones.get(b).unwrap_or(&math::IDENTITY);
                                    math::mul(at, bind)
                                },
                            ));
                        }
                        let morphed = moving.is_some_and(|(p, m)| {
                            let known = self.morphed.get_mut(&(e, i));
                            if let Some(known) = known.filter(|k| k.weights == p.shapes) {
                                known.frame = self.frames;
                                return true;
                            }
                            let Some((at, mut normals)) = posing::morph_mesh(&m.mesh, &p.shapes)
                            else {
                                return false;
                            };
                            if normals.len() != at.len() {
                                normals = bhippi_formats::smooth_normals(&at, &m.mesh.indices);
                            }
                            let copy = Morphed {
                                weights: p.shapes.clone(),
                                vertices: vertex_buffer(&self.device, &at, &normals, &m.mesh.uvs),
                                frame: self.frames,
                            };
                            self.morphed.insert((e, i), copy);
                            true
                        });
                        let mat = part.material.and_then(|i| model.materials.get(i));
                        let mut color = mat.map_or([0.8, 0.8, 0.8, 1.0], |m| m.color);
                        if let Some(t) = mr.tint {
                            let t = math::linear4(t);
                            color = [
                                color[0] * t[0],
                                color[1] * t[1],
                                color[2] * t[2],
                                color[3] * t[3],
                            ];
                        }
                        let textured = mat.is_some_and(|m| m.textured);
                        object_data.push(ObjectU {
                            model: m,
                            normal,
                            color,
                            material: [
                                mat.map_or(0.0, |m| m.metallic),
                                mat.map_or(0.6, |m| m.roughness),
                                if textured { 1.0 } else { 0.0 },
                                mat.map_or(0.0, |m| m.bump),
                            ],
                            emissive: mat.map_or([0.0; 4], |m| {
                                [m.emissive[0], m.emissive[1], m.emissive[2], 0.0]
                            }),
                            skin: [first, 0, 0, 0],
                        });
                        draws.push(Draw {
                            pick: register(e),
                            model: Some(file.clone()),
                            primitive: None,
                            part: i,
                            object: object_data.len() as u32 - 1,
                            material: part.material,
                            blend: color[3] < 0.999,
                            shadow: mr.cast_shadows,
                            depth,
                            skinned: skin.is_some(),
                            morphed: morphed.then_some((e, i)),
                        });
                    }
                } else if let Some(p) = mr.primitive {
                    let s = &mr.surface;
                    let color = math::linear4(s.color);
                    object_data.push(ObjectU {
                        model: world_m,
                        normal: math::transpose(&math::invert(&world_m)),
                        color,
                        material: [s.metallic, s.roughness, 0.0, 0.0],
                        emissive: [
                            s.emissive[0],
                            s.emissive[1],
                            s.emissive[2],
                            if mr.ground_grid && p == Primitive::Plane { 1. } else { 0. },
                        ],
                        skin: [0; 4],
                    });
                    draws.push(Draw {
                        pick: register(e),
                        model: None,
                        primitive: Some(p),
                        part: 0,
                        object: object_data.len() as u32 - 1,
                        material: None,
                        blend: color[3] < 0.999,
                        shadow: mr.cast_shadows,
                        depth,
                        skinned: false,
                        morphed: None,
                    });
                }
            }
        }
        self.morphed.retain(|_, m| m.frame == self.frames);
        if !bones.is_empty() {
            let size = std::mem::size_of_val(bones.as_slice()) as u64;
            if size > self.palette.size() {
                self.palette = palette_buffer(&self.device, bones.len().next_power_of_two());
                let o = &mut self.objects;
                let palette = Some(&self.palette);
                o.group =
                    dynamic_group(&self.device, &self.object_layout, &o.buffer, o.size, palette);
            }
            self.queue.write_buffer(&self.palette, 0, bytemuck::cast_slice(&bones));
        }
        // Opaque front to back, then transparent back to front.
        draws.sort_by(|a, b| {
            a.blend.cmp(&b.blend).then(if a.blend {
                b.depth.total_cmp(&a.depth)
            } else {
                a.depth.total_cmp(&b.depth)
            })
        });
        let object_bytes: Vec<&[u8]> = object_data.iter().map(bytemuck::bytes_of).collect();
        Self::upload(
            &self.device,
            &self.queue,
            &self.object_layout,
            &mut self.objects,
            &object_bytes,
            Some(&self.palette),
        );
        let cascade_bytes: Vec<&[u8]> = cascades.iter().map(bytemuck::bytes_of).collect();
        Self::upload(
            &self.device,
            &self.queue,
            &self.dynamic_layout_vertex,
            &mut self.cascade_views,
            &cascade_bytes,
            None,
        );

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
                    quad_ids.push(register(e));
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
                    quad_ids.push(register(e));
                }
                let first = quads.len() as u32;
                push_quad(&mut quads, c, s.uv(), math::linear4(s.tint));
                batches.push((first, 6, Tex::Image(s.image.clone()), Kind::Overlay));
            }
        }
        // Particles face the camera.
        let (right, up) =
            ([view[0][0], view[1][0], view[2][0]], [view[0][1], view[1][1], view[2][1]]);
        for additive in [false, true] {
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
            None,
        );
        let _ = hud_first;

        // ---- passes ----
        let clear = two_d.as_ref().map(|(_, c)| {
            let l = math::linear4(c.clear_color);
            wgpu::Color { r: l[0] as f64, g: l[1] as f64, b: l[2] as f64, a: 1.0 }
        });
        self.targets(w, h);
        let mut encoder = self.device.create_command_encoder(&Default::default());
        if shadows {
            for c in 0..CASCADES {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("sun cascade"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.shadow_layers[c],
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    ..Default::default()
                });
                pass.set_bind_group(
                    0,
                    &self.cascade_views.group,
                    &[(c as u64 * self.cascade_views.stride) as u32],
                );
                for d in draws.iter().filter(|d| d.shadow && !d.blend) {
                    let Some(part) = self.part_of(d.model.as_deref(), d.primitive, d.part) else {
                        continue;
                    };
                    pass.set_pipeline(&self.pipelines(d.skinned).depth);
                    pass.set_bind_group(
                        1,
                        &self.objects.group,
                        &[(u64::from(d.object) * self.objects.stride) as u32],
                    );
                    self.bind_vertices(&mut pass, part, d.skinned, d.morphed);
                    pass.draw_indexed(0..part.count, 0, 0..1);
                }
            }
        }
        let t = self.targets.as_ref().expect("made above");
        for pick in std::iter::once(None).chain(t.pick.as_ref().map(Some)) {
            let resolve = t.resolve.create_view(&Default::default());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("game frame"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: pick.map_or(&t.msaa, |p| &p.view),
                    resolve_target: pick.is_none().then_some(&resolve),
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(if pick.is_some() {
                            wgpu::Color::TRANSPARENT
                        } else {
                            clear.unwrap_or(wgpu::Color::BLACK)
                        }),
                        store: if pick.is_some() {
                            wgpu::StoreOp::Store
                        } else {
                            wgpu::StoreOp::Discard
                        },
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: pick.map_or(&t.depth, |p| &p.depth),
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: if pick.is_some() {
                            wgpu::StoreOp::Store
                        } else {
                            wgpu::StoreOp::Discard
                        },
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            if two_d.is_none() {
                if pick.is_none() {
                    pass.set_pipeline(&self.sky);
                    pass.set_bind_group(0, &self.frame_group, &[]);
                    pass.draw(0..3, 0..1);
                }
                let grid = baked.as_ref().and_then(|f| self.grids.get(f)?.as_ref());
                let grid_group = grid.map_or(&self.no_grid, |g| &g.group);
                for d in &draws {
                    let Some(part) = self.part_of(d.model.as_deref(), d.primitive, d.part) else {
                        continue;
                    };
                    let with = self.pipelines(d.skinned);
                    pass.set_pipeline(match (pick.is_some(), d.blend) {
                        (true, true) => &with.pick_blend,
                        (true, false) => &with.pick,
                        (false, true) => &with.blend,
                        (false, false) => &with.mesh,
                    });
                    pass.set_bind_group(0, &self.frame_group, &[]);
                    pass.set_bind_group(
                        1,
                        &self.objects.group,
                        &[(u64::from(d.object) * self.objects.stride) as u32],
                    );
                    let maps = d.material.and_then(|i| {
                        d.model
                            .as_ref()
                            .and_then(|f| self.models.get(f))
                            .and_then(|m| m.as_ref())
                            .and_then(|m| m.materials.get(i))
                    });
                    pass.set_bind_group(2, maps.map_or(&self.no_maps, |m| &m.maps), &[]);
                    pass.set_bind_group(3, grid_group, &[]);
                    self.bind_vertices(&mut pass, part, d.skinned, d.morphed);
                    let id = if pick.is_some() { d.pick } else { 0 };
                    pass.draw_indexed(0..part.count, 0, id..id + 1);
                }
            }
            if let Some(vb) = &quad_vb {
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
            }
        }
        let want_depth = self.selection.as_ref().is_some_and(|s| s.want_depth);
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
        copy(&t.resolve, &t.readback);
        if let Some(p) = &t.pick {
            copy(&p.texture, &p.buffer);
            if want_depth {
                copy(&p.depth_texture, &p.depth_buffer);
            }
        }
        self.queue.submit([encoder.finish()]);
        if let Some(p) = &t.pick {
            p.buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
            if want_depth {
                p.depth_buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
            }
        }
        let slice = t.readback.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        self.device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| e.to_string())?;
        let mut bgra = Vec::with_capacity((w * h * 4) as usize);
        {
            let data = slice.get_mapped_range().map_err(|e| e.to_string())?;
            for row in 0..h as usize {
                let start = row * t.row as usize;
                bgra.extend_from_slice(&data[start..start + w as usize * 4]);
            }
        }
        t.readback.unmap();
        if let (Some(p), Some(selection)) = (&t.pick, &mut self.selection) {
            selection.view_proj = view_proj;
            selection.width = w;
            selection.ids = pick_ids;
            selection.pixels.clear();
            {
                let data = p.buffer.slice(..).get_mapped_range().map_err(|e| e.to_string())?;
                for row in data.chunks_exact(t.row as usize) {
                    selection
                        .pixels
                        .extend_from_slice(bytemuck::cast_slice(&row[..w as usize * 4]));
                }
            }
            p.buffer.unmap();
            selection.depths.clear();
            if want_depth {
                {
                    let data =
                        p.depth_buffer.slice(..).get_mapped_range().map_err(|e| e.to_string())?;
                    for row in data.chunks_exact(t.row as usize) {
                        let row: &[f32] = bytemuck::cast_slice(&row[..w as usize * 4]);
                        selection.depths.extend_from_slice(row);
                    }
                }
                p.depth_buffer.unmap();
            }
            selection.outline(&mut bgra);
        }
        Ok(Frame { width: w, height: h, bgra })
    }

    fn pipelines(&self, skinned: bool) -> &MeshPipelines {
        if skinned { &self.skinned } else { &self.still }
    }

    /// A part's vertices as they are drawn: its own, those its bones move,
    /// or the entity's copy with its blend shapes.
    fn bind_vertices(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        part: &Part,
        skinned: bool,
        morphed: Option<(Entity, usize)>,
    ) {
        let mut vertices = &part.vertices;
        let bound = part.moving.as_ref().and_then(|m| m.skinned.as_ref()).filter(|_| skinned);
        if let Some((bind, bones)) = bound {
            vertices = bind;
            pass.set_vertex_buffer(1, bones.slice(..));
        }
        if let Some(m) = morphed.and_then(|key| self.morphed.get(&key)) {
            vertices = &m.vertices;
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
