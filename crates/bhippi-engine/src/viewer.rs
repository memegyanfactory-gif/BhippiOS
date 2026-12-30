//! The 3D file viewer's renderer: draws a [`Model`] offscreen with wgpu,
//! lit by a studio HDRI that is never shown, on a plain background with a
//! soft contact shadow, and reads the frame back as BGRA bytes for the
//! app to paint. 4× multisampling; renders only when asked.
//!
//! Besides the shaded model it draws, when asked: the model posed at a
//! moment of one of its clips (skinned on the CPU), a wireframe, vertex
//! normals, the skeleton, the bounding box, a UV checker in place of the
//! colours, and an axis gizmo in the bottom-left corner. A Z-up toggle
//! turns files authored with Z up the right way.

use bhippi_formats::{Model, pose};
use wgpu::util::DeviceExt as _;

use bhippi_formats::hdri::{self, Equirect};

const SAMPLES: u32 = 4;
const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8UnormSrgb;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// The axis gizmo's square, in pixels (before the window's scale).
pub const GIZMO_SIZE: u32 = 84;
/// How much of the view a freshly framed model's bounding sphere fills.
pub const FRAME_FILL: f32 = 0.75;
/// The key light's shadow map, in texels a side.
const SHADOW_SIZE: u32 = 2048;
/// At most this many normals are drawn (every n-th vertex above it).
const MAX_NORMALS: usize = 200_000;

/// Overlays drawn over (or instead of) the shaded model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Overlays {
    pub wireframe: bool,
    pub normals: bool,
    pub skeleton: bool,
    pub bounds: bool,
    pub uv_checker: bool,
    /// The axis gizmo in the bottom-left corner.
    pub gizmo: bool,
}

/// How to look at the model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub width: u32,
    pub height: u32,
    /// Orbit angles in radians.
    pub yaw: f32,
    pub pitch: f32,
    /// Distance from the target, in model units (metres).
    pub distance: f32,
    pub target: [f32; 3],
    /// Vertical field of view in radians.
    pub fov: f32,
    /// Linear RGB of the background (the pane's colour).
    pub background: [f32; 3],
    /// Show the file's own metallic and roughness (else matte).
    pub true_material: bool,
    pub exposure: f32,
    /// Rotates the lighting around the vertical axis (radians).
    pub light_rotation: f32,
    /// The file was authored with Z up: turn it so Z points up.
    pub z_up: bool,
    /// Pose: a clip of the model and the time in it (seconds); `None`: rest.
    pub pose: Option<(usize, f32)>,
    pub overlays: Overlays,
    /// The window's scale (device pixels per point), for the gizmo's size.
    pub scale: f32,
    /// A transparent background (for pictures to place elsewhere).
    pub transparent: bool,
    /// Only the model: no contact shadow under it (sprites).
    pub bare: bool,
    /// Colours are the surface's direction seen from the camera, as a normal
    /// map for 2D lights: red right, green up, blue towards the viewer.
    pub normals: bool,
}

impl View {
    /// A view that frames `bounds` from a pleasant three-quarter angle.
    pub fn framing(bounds: ([f32; 3], [f32; 3]), width: u32, height: u32) -> Self {
        let mut v = Self {
            width,
            height,
            yaw: 35f32.to_radians(),
            pitch: 20f32.to_radians(),
            distance: 1.0,
            target: [0.0; 3],
            fov: 35f32.to_radians(),
            background: [0.012, 0.012, 0.014],
            true_material: false,
            exposure: 0.7,
            light_rotation: 0.0,
            z_up: false,
            pose: None,
            overlays: Overlays { gizmo: true, ..Overlays::default() },
            scale: 1.0,
            transparent: false,
            bare: false,
            normals: false,
        };
        v.frame(bounds);
        v
    }

    /// Points the camera at `bounds` and backs off until the bounding
    /// sphere fills [`FRAME_FILL`] of the smaller view angle (acceptance
    /// A11: 60–80 %).
    pub fn frame(&mut self, bounds: ([f32; 3], [f32; 3])) {
        let (lo, hi) = bounds;
        self.target = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
        let radius =
            (0..3).map(|i| (hi[i] - lo[i]) / 2.0).map(|r| r * r).sum::<f32>().sqrt().max(1e-4);
        self.distance = radius / (self.half_angle() * FRAME_FILL).sin();
    }

    /// Half of the smaller of the two view angles.
    pub fn half_angle(&self) -> f32 {
        let aspect = self.width.max(1) as f32 / self.height.max(1) as f32;
        let vertical = self.fov / 2.0;
        // Narrow views: the horizontal angle is the smaller one.
        let horizontal = (vertical.tan() * aspect).atan();
        vertical.min(horizontal)
    }

    /// How much of the view the model's bounding sphere fills (its angular
    /// radius over [`Self::half_angle`]).
    pub fn sphere_fill(&self, bounds: ([f32; 3], [f32; 3])) -> f32 {
        let (lo, hi) = bounds;
        let radius = (0..3).map(|i| (hi[i] - lo[i]) / 2.0).map(|r| r * r).sum::<f32>().sqrt();
        (radius / self.distance.max(1e-12)).clamp(0.0, 1.0).asin() / self.half_angle()
    }

    fn eye(&self) -> [f32; 3] {
        let (cp, sp) = (self.pitch.cos(), self.pitch.sin());
        let (cy, sy) = (self.yaw.cos(), self.yaw.sin());
        [
            self.target[0] + self.distance * cp * sy,
            self.target[1] + self.distance * sp,
            self.target[2] + self.distance * cp * cy,
        ]
    }

    /// The model's turn for the up-axis setting.
    pub fn model_matrix(&self) -> M4 {
        if self.z_up {
            // (x, y, z) → (x, z, −y): the file's Z becomes up.
            [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 0.0, -1.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ]
        } else {
            IDENTITY
        }
    }

    /// Where the gizmo's X, Y and Z axis tips land, in points from the
    /// gizmo square's top-left corner (for labels); the square is
    /// [`GIZMO_SIZE`] points wide, at the bottom-left of the view.
    pub fn gizmo_tips(&self) -> [[f32; 2]; 3] {
        let m = mat_mul(&gizmo_proj(), &mat_mul(&self.rotation_only(), &self.model_matrix()));
        let s = GIZMO_SIZE as f32;
        [[1.15, 0.0, 0.0], [0.0, 1.15, 0.0], [0.0, 0.0, 1.15]].map(|p| {
            let c = transform4(&m, [p[0], p[1], p[2], 1.0]);
            [(c[0] * 0.5 + 0.5) * s, (1.0 - (c[1] * 0.5 + 0.5)) * s]
        })
    }

    /// The camera's rotation alone (looking at the origin from its direction).
    fn rotation_only(&self) -> M4 {
        let e = self.eye();
        let d = [e[0] - self.target[0], e[1] - self.target[1], e[2] - self.target[2]];
        let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-20);
        look_at([d[0] / l * 3.0, d[1] / l * 3.0, d[2] / l * 3.0], [0.0; 3], [0.0, 1.0, 0.0])
    }
}

/// A rendered frame: BGRA, sRGB, `width × height`, rows tight.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

struct GpuMesh {
    /// The model mesh it draws (part of), and which of its vertices (in
    /// order) when the mesh had to be split for the GPU's buffer limit.
    source: usize,
    map: Option<Vec<u32>>,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
    material: usize,
}

struct Targets {
    size: (u32, u32),
    msaa: wgpu::TextureView,
    depth: wgpu::TextureView,
    resolve: wgpu::Texture,
    readback: wgpu::Buffer,
    row: u32,
}

/// A batch of coloured lines and its uniform.
struct Lines {
    buffer: Option<wgpu::Buffer>,
    count: u32,
    uniform: wgpu::Buffer,
    group: wgpu::BindGroup,
}

pub struct Viewer {
    /// Test runs: one GPU device at a time (see [`crate::gpu_turn`]).
    _gpu_turn: crate::gpu_turn::GpuTurn,
    device: wgpu::Device,
    queue: wgpu::Queue,
    adapter_name: String,
    main: wgpu::RenderPipeline,
    shadow: wgpu::RenderPipeline,
    /// The key light's shadow map and the depth pass that fills it.
    shadow_map: wgpu::TextureView,
    shadow_sampler: wgpu::Sampler,
    shadow_pass: wgpu::RenderPipeline,
    shadow_uniform: Lines,
    main_cut: wgpu::RenderPipeline,
    shadow_cut: wgpu::RenderPipeline,
    /// Which materials are cut out by their picture.
    cut: Vec<bool>,
    lines_depth: wgpu::RenderPipeline,
    lines_top: wgpu::RenderPipeline,
    frame_buf: wgpu::Buffer,
    frame_layout: wgpu::BindGroupLayout,
    material_layout: wgpu::BindGroupLayout,
    frame_group: Option<wgpu::BindGroup>,
    env_lod: f32,
    sh: [[f32; 3]; 9],
    sampler: wgpu::Sampler,
    meshes: Vec<GpuMesh>,
    materials: Vec<wgpu::BindGroup>,
    targets: Option<Targets>,
    /// The model as read (for posing and overlays).
    model: Option<Model>,
    /// Posed positions and normals of the meshes a pose moves (None: the
    /// mesh as read).
    posed: Vec<Option<pose::Posed>>,
    /// The last bounds asked for: (pose, Z-up) and the answer.
    bounds_cache: std::cell::Cell<Option<BoundsCache>>,
    /// Bone world transforms of the current pose.
    bone_worlds: Vec<M4>,
    /// The pose the vertex buffers hold.
    applied_pose: Option<Option<(usize, f32)>>,
    /// Overlays the line buffers were built for, and the pose.
    built_lines: Option<(Overlays, Option<(usize, f32)>)>,
    scene_lines: Lines,
    top_lines: Lines,
    gizmo_lines: Lines,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    pos: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
    /// Where its tiles lie: the same, but for `Material::tiled`.
    tile: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LineVertex {
    pos: [f32; 3],
    color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FrameUniform {
    view_proj: [[f32; 4]; 4],
    model: [[f32; 4]; 4],
    camera: [f32; 4],
    sh: [[f32; 4]; 9],
    params: [f32; 4],
    shadow: [f32; 4],
    flags: [f32; 4],
    /// The key light's view-projection, for its shadow map.
    light_view_proj: [[f32; 4]; 4],
    /// xyz: towards the key light, w: how much its shadow darkens.
    key: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LineUniform {
    view_proj: [[f32; 4]; 4],
    model: [[f32; 4]; 4],
    /// x: pull towards the camera (to sit on surfaces), in clip depth units.
    params: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct MaterialUniform {
    base_color: [f32; 4],
    params: [f32; 4],
    emissive: [f32; 4],
    soft: [f32; 4],
    maps: [f32; 4],
}

impl Viewer {
    /// Opens the GPU (the real one, else Windows' software renderer).
    pub fn new() -> Result<Self, String> {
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
        let adapter_name = adapter.get_info().name;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            // The adapter's own limits: big buffers for big models.
            required_limits: adapter.limits(),
            ..Default::default()
        }))
        .map_err(|e| format!("The graphics device could not start: {e}"))?;
        // A GPU error is logged, never a crash of the app.
        device.on_uncaptured_error(std::sync::Arc::new(|e: wgpu::Error| {
            eprintln!("3D viewer graphics error: {e}");
        }));
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("viewer"),
            source: wgpu::ShaderSource::Wgsl(include_str!("viewer.wgsl").into()),
        });
        let uniform = |binding, vis| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: vis,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let sampler_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let frame_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("frame"),
            entries: &[
                uniform(0, wgpu::ShaderStages::VERTEX_FRAGMENT),
                texture(1),
                sampler_entry(2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });
        let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("material"),
            entries: &[
                uniform(0, wgpu::ShaderStages::FRAGMENT),
                texture(1),
                sampler_entry(2),
                texture(3),
                texture(4),
                texture(5),
                texture(6),
                texture(7),
            ],
        });
        let line_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("lines"),
            entries: &[uniform(0, wgpu::ShaderStages::VERTEX)],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&frame_layout), Some(&material_layout)],
            immediate_size: 0,
        });
        let shadow_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&frame_layout)],
            immediate_size: 0,
        });
        let lines_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&line_layout)],
            immediate_size: 0,
        });
        let depth = |write, compare| {
            Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(write),
                depth_compare: Some(compare),
                stencil: Default::default(),
                bias: Default::default(),
            })
        };
        let multisample = wgpu::MultisampleState { count: SAMPLES, ..Default::default() };
        let surface = |fs| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("viewer"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32x2],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(fs),
                targets: &[Some(COLOR.into())],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: depth(true, wgpu::CompareFunction::LessEqual),
            multisample,
            multiview_mask: None,
            cache: None,
        })
        };
        let (main, main_cut) = (surface("fs_main"), surface("fs_cut"));
        let blend_target = [Some(wgpu::ColorTargetState {
            format: COLOR,
            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
        })];
        let shadow = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("contact shadow"),
            layout: Some(&shadow_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_shadow"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_shadow"),
                targets: &blend_target,
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: depth(false, wgpu::CompareFunction::LessEqual),
            multisample,
            multiview_mask: None,
            cache: None,
        });
        let line_pipeline = |label, compare| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&lines_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_line"),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<LineVertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4],
                    })],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_line"),
                    targets: &blend_target,
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::LineList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: depth(false, compare),
                multisample,
                multiview_mask: None,
                cache: None,
            })
        };
        let lines_depth = line_pipeline("lines on surfaces", wgpu::CompareFunction::LessEqual);
        let lines_top = line_pipeline("lines on top", wgpu::CompareFunction::Always);
        let frame_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame"),
            size: std::mem::size_of::<FrameUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let make_lines = || {
            let uniform = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("lines"),
                size: std::mem::size_of::<LineUniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("lines"),
                layout: &line_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                }],
            });
            Lines { buffer: None, count: 0, uniform, group }
        };
        let (scene_lines, top_lines, gizmo_lines) = (make_lines(), make_lines(), make_lines());
        let shadow_uniform = make_lines();
        // The key light's shadow map: depth only, drawn before each frame.
        let shadow_map = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("key light shadow"),
                size: wgpu::Extent3d {
                    width: SHADOW_SIZE,
                    height: SHADOW_SIZE,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
            .create_view(&Default::default());
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let depth_only = |layout: &wgpu::PipelineLayout, vs, fs: Option<&str>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("key light depth"),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some(vs),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32x2],
                })],
                compilation_options: Default::default(),
            },
            fragment: fs.map(|fs| wgpu::FragmentState {
                module: &shader,
                entry_point: Some(fs),
                targets: &[],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: wgpu::DepthBiasState { constant: 2, slope_scale: 2.0, clamp: 0.0 },
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        })
        };
        let cut_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&line_layout), Some(&material_layout)],
            immediate_size: 0,
        });
        let shadow_pass = depth_only(&lines_layout, "vs_depth", None);
        let shadow_cut = depth_only(&cut_layout, "vs_depth_cut", Some("fs_depth_cut"));
        let mut viewer = Self {
            _gpu_turn: gpu_turn,
            device,
            queue,
            adapter_name,
            main,
            main_cut,
            cut: Vec::new(),
            shadow,
            shadow_map,
            shadow_sampler,
            shadow_pass,
            shadow_cut,
            shadow_uniform,
            lines_depth,
            lines_top,
            frame_buf,
            frame_layout,
            material_layout,
            frame_group: None,
            env_lod: 0.0,
            sh: [[0.0; 3]; 9],
            sampler,
            meshes: Vec::new(),
            materials: Vec::new(),
            targets: None,
            model: None,
            posed: Vec::new(),
            bounds_cache: std::cell::Cell::new(None),
            bone_worlds: Vec::new(),
            applied_pose: None,
            built_lines: None,
            scene_lines,
            top_lines,
            gizmo_lines,
        };
        // The gizmo's three axes never change.
        let axes = [
            ([1.0, 0.0, 0.0], [0.93, 0.32, 0.32, 1.0]),
            ([0.0, 1.0, 0.0], [0.45, 0.85, 0.35, 1.0]),
            ([0.0, 0.0, 1.0], [0.35, 0.55, 0.98, 1.0]),
        ];
        let gizmo: Vec<LineVertex> = axes
            .iter()
            .flat_map(|(d, c)| {
                [LineVertex { pos: [0.0; 3], color: *c }, LineVertex { pos: *d, color: *c }]
            })
            .collect();
        viewer.gizmo_lines.buffer = Some(viewer.line_buffer(&gizmo));
        viewer.gizmo_lines.count = gizmo.len() as u32;
        Ok(viewer)
    }

    pub fn adapter_name(&self) -> &str {
        &self.adapter_name
    }

    fn line_buffer(&self, lines: &[LineVertex]) -> wgpu::Buffer {
        self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("lines"),
            contents: bytemuck::cast_slice(lines),
            usage: wgpu::BufferUsages::VERTEX,
        })
    }

    /// Sets the lighting environment (a baked HDRI).
    pub fn set_environment(&mut self, env: &Equirect) {
        self.sh = env.irradiance_sh();
        // Mip chain: each level half the size and blurred a little more,
        // standing in for rougher reflections.
        let mut levels = vec![env.clone()];
        while levels.last().is_some_and(|l| l.width > 8) {
            let prev = levels.last().expect("non-empty");
            levels.push(prev.resized(prev.width / 2, prev.height / 2).blurred(1));
        }
        self.env_lod = (levels.len() - 1) as f32;
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("environment"),
            size: wgpu::Extent3d {
                width: env.width as u32,
                height: env.height as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: levels.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        for (mip, level) in levels.iter().enumerate() {
            let data: Vec<u16> = level
                .rgb
                .iter()
                .flat_map(|p| [f16_bits(p[0]), f16_bits(p[1]), f16_bits(p[2]), f16_bits(1.0)])
                .collect();
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: mip as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                bytemuck::cast_slice(&data),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(level.width as u32 * 8),
                    rows_per_image: Some(level.height as u32),
                },
                wgpu::Extent3d {
                    width: level.width as u32,
                    height: level.height as u32,
                    depth_or_array_layers: 1,
                },
            );
        }
        let view = tex.create_view(&Default::default());
        self.frame_group = Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("frame"),
            layout: &self.frame_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.frame_buf.as_entire_binding() },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&self.shadow_map),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&self.shadow_sampler),
                },
            ],
        }));
    }

    /// The key light: the environment's strongest direction (its first
    /// spherical-harmonic band) turned with the light rotation, and how
    /// directional the light is (0 even, 1 a single sun).
    fn key_light(&self, rotation: f32) -> ([f32; 3], f32) {
        let lum = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        // Band 1 holds y, z, x in that order.
        let d = [lum(self.sh[3]), lum(self.sh[1]), lum(self.sh[2])];
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        let l0 = lum(self.sh[0]).max(1e-6);
        if len < 1e-6 {
            return ([0.0, 1.0, 0.0], 0.0);
        }
        let d = [d[0] / len, d[1] / len, d[2] / len];
        let (s, c) = rotation.sin_cos();
        let dir = [c * d[0] - s * d[2], d[1], s * d[0] + c * d[2]];
        // A single direction projects to band 1 at 1.73× band 0.
        (dir, (len / (1.732 * l0)).clamp(0.0, 1.0))
    }

    /// Uploads a model (replacing the one shown).
    pub fn set_model(&mut self, model: &Model) {
        let tex_sampler = self.device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        // Colours are sRGB, the other maps linear: a picture used as both
        // is uploaded as both.
        let mut uploaded: std::collections::HashMap<(usize, bool), wgpu::TextureView> =
            Default::default();
        for m in &model.materials {
            for (slot, colour) in [
                (m.base_color_texture, true),
                (m.emissive_texture, true),
                (m.metal_rough_texture, false),
                (m.occlusion_texture, false),
                (m.normal_texture, false),
                (m.stain_texture, true),
            ] {
                if let Some(i) = slot
                    && let Some(t) = model.textures.get(i)
                {
                    uploaded
                        .entry((i, colour))
                        .or_insert_with(|| self.upload_texture(t.width, t.height, &t.rgba, colour));
                }
            }
        }
        let white = self.upload_texture(1, 1, &[255, 255, 255, 255], false);
        let mut materials: Vec<bhippi_formats::Material> = model.materials.clone();
        // Meshes without a material: a neutral matte clay.
        materials.push(bhippi_formats::Material {
            base_color: [0.42, 0.42, 0.44, 1.0],
            ..bhippi_formats::Material::default()
        });
        self.cut =
            materials.iter().map(|m| m.cutoff > 0.0 && m.base_color_texture.is_some()).collect();
        self.materials = materials
            .iter()
            .map(|m| {
                let map = |slot: Option<usize>, colour| {
                    let found = slot.and_then(|i| uploaded.get(&(i, colour)));
                    wgpu::BindingResource::TextureView(found.unwrap_or(&white))
                };
                let tex = m.base_color_texture.and_then(|i| uploaded.get(&(i, true)));
                let bump = m.normal_texture.filter(|i| uploaded.contains_key(&(*i, false)));
                let uniform = MaterialUniform {
                    base_color: m.base_color,
                    params: [
                        m.metallic,
                        m.roughness,
                        tex.map_or(0.0, |_| m.base_color_uv),
                        bump.map_or(0.0, |_| m.normal_scale),
                    ],
                    emissive: [m.emissive[0], m.emissive[1], m.emissive[2], m.strands],
                    soft: [m.soft[0], m.soft[1], m.soft[2], m.cutoff],
                    maps: [
                        m.metal_rough_uv,
                        f32::from(u8::from(m.glow_tiled)),
                        m.stain_texture.map_or(1.0, |_| 1.0 / bhippi_formats::CLEAN_STAIN),
                        0.0,
                    ],
                };
                let buf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("material"),
                    contents: bytemuck::bytes_of(&uniform),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
                self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("material"),
                    layout: &self.material_layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(tex.unwrap_or(&white)),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Sampler(&tex_sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: map(m.metal_rough_texture, false),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: map(m.occlusion_texture, false),
                        },
                        wgpu::BindGroupEntry { binding: 5, resource: map(m.normal_texture, false) },
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: map(m.emissive_texture, true),
                        },
                        wgpu::BindGroupEntry { binding: 7, resource: map(m.stain_texture, true) },
                    ],
                })
            })
            .collect();
        let fallback = self.materials.len() - 1;
        // Meshes bigger than the GPU's largest buffer are drawn in parts.
        let max_bytes = self.device.limits().max_buffer_size.max(1 << 20);
        let max_vertices = (max_bytes / std::mem::size_of::<Vertex>() as u64) as usize;
        let max_indices = (max_bytes / 4) as usize;
        let mut meshes = Vec::new();
        for (source, m) in model.meshes.iter().enumerate() {
            let material = m.material.unwrap_or(fallback).min(fallback);
            let vertices = vertices_of(m, &m.positions, &m.normals);
            for (map, indices) in split(m, max_vertices, max_indices) {
                let local: Vec<Vertex> = match &map {
                    Some(map) => map.iter().map(|&v| vertices[v as usize]).collect(),
                    None => vertices.clone(),
                };
                meshes.push(GpuMesh {
                    source,
                    vertices: self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("vertices"),
                        contents: bytemuck::cast_slice(&local),
                        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    }),
                    indices: self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("indices"),
                        contents: bytemuck::cast_slice(&indices),
                        usage: wgpu::BufferUsages::INDEX,
                    }),
                    count: indices.len() as u32,
                    material,
                    map,
                });
            }
        }
        self.meshes = meshes;
        self.posed = vec![None; model.meshes.len()];
        self.bounds_cache.set(None);
        self.bone_worlds = pose::bone_worlds(model, None, 0.0);
        // All but its pictures: the card has those, and they are most of it.
        self.model = Some(Model {
            meshes: model.meshes.clone(),
            materials: model.materials.clone(),
            bones: model.bones.clone(),
            clips: model.clips.clone(),
            morph_channels: model.morph_channels.clone(),
            lights: model.lights.clone(),
            moves: model.moves.clone(),
            aims: model.aims.clone(),
            follows: model.follows.clone(),
            belts: model.belts.clone(),
            views: model.views.clone(),
            root: model.root,
            joint_count: model.joint_count,
            source_faces: model.source_faces,
            source_quads: model.source_quads,
            stats: model.stats.clone(),
            ..Model::default()
        });
        // Blend shapes with a weight at rest are applied on the first draw.
        let rest_shapes = model.morph_channels.iter().any(|c| c.weight != 0.0);
        self.applied_pose = (!rest_shapes).then_some(None);
        self.built_lines = None;
    }

    /// Bounds of the model as shown (posed, turned for the up axis).
    pub fn bounds(&self, view: &View) -> Option<([f32; 3], [f32; 3])> {
        let key = (self.applied_pose.flatten(), view.z_up);
        if let Some((k, b)) = self.bounds_cache.get()
            && k == key
        {
            return b;
        }
        let b = self.compute_bounds(view);
        self.bounds_cache.set(Some((key, b)));
        b
    }

    /// Positions and normals of mesh i as shown.
    fn shown(&self, i: usize) -> (&[[f32; 3]], &[[f32; 3]]) {
        match (
            self.posed.get(i).and_then(Option::as_ref),
            self.model.as_ref().and_then(|m| m.meshes.get(i)),
        ) {
            (Some((p, n)), _) => (p, n),
            (None, Some(m)) => (&m.positions, &m.normals),
            _ => (&[], &[]),
        }
    }

    fn compute_bounds(&self, view: &View) -> Option<([f32; 3], [f32; 3])> {
        let m = view.model_matrix();
        let count = self.posed.len();
        let mut it = (0..count)
            .flat_map(|i| self.shown(i).0.iter())
            .filter(|p| p.iter().all(|c| c.is_finite()))
            .map(|p| transform_point(&m, *p));
        let first = it.next()?;
        Some(it.fold((first, first), |(lo, hi), p| {
            (
                [lo[0].min(p[0]), lo[1].min(p[1]), lo[2].min(p[2])],
                [hi[0].max(p[0]), hi[1].max(p[1]), hi[2].max(p[2])],
            )
        }))
    }

    /// Poses the model for `pose` (re-skinning only what moves).
    fn apply_pose(&mut self, pose_at: Option<(usize, f32)>) {
        if self.applied_pose == Some(pose_at) {
            return;
        }
        let Some(model) = &self.model else { return };
        let clip = pose_at.and_then(|(c, _)| model.clips.get(c));
        let time = pose_at.map_or(0.0, |(_, t)| t);
        self.bone_worlds = pose::bone_worlds(model, clip, time);
        let weights = pose::channel_weights(model, clip, time);
        for (i, mesh) in model.meshes.iter().enumerate() {
            // Skins move only in a clip; blend shapes also at rest.
            let shaped =
                mesh.morphs.iter().any(|m| weights.get(m.channel).is_some_and(|&w| w != 0.0));
            let posed = (clip.is_some() || shaped)
                .then(|| pose::pose_mesh(mesh, &self.bone_worlds, &weights))
                .flatten();
            // Meshes that stay as read are not rewritten.
            if posed.is_none() && self.posed[i].is_none() {
                continue;
            }
            let vertices = match &posed {
                Some((p, n)) => vertices_of(mesh, p, n),
                None => vertices_of(mesh, &mesh.positions, &mesh.normals),
            };
            for gpu in self.meshes.iter().filter(|g| g.source == i) {
                match &gpu.map {
                    None => {
                        self.queue.write_buffer(&gpu.vertices, 0, bytemuck::cast_slice(&vertices))
                    }
                    Some(map) => {
                        let part: Vec<Vertex> = map.iter().map(|&v| vertices[v as usize]).collect();
                        self.queue.write_buffer(&gpu.vertices, 0, bytemuck::cast_slice(&part));
                    }
                }
            }
            self.posed[i] = posed;
        }
        self.applied_pose = Some(pose_at);
    }

    /// Rebuilds the overlay lines when the overlays or the pose changed.
    fn build_lines(&mut self, view: &View) {
        let key = (view.overlays, view.pose);
        if self.built_lines == Some(key) {
            return;
        }
        let o = view.overlays;
        let size = self
            .bounds(&View { z_up: false, ..*view })
            .map(|(lo, hi)| (0..3).map(|i| hi[i] - lo[i]).fold(0.0f32, f32::max))
            .unwrap_or(1.0)
            .max(1e-6);
        let mut surface = Vec::new();
        let mut top = Vec::new();
        if let Some(model) = &self.model {
            if o.wireframe {
                let c = [0.92, 0.93, 0.95, 0.55];
                for (i, mesh) in model.meshes.iter().enumerate() {
                    let p = self.shown(i).0;
                    let mut seen = std::collections::HashSet::new();
                    for t in mesh.indices.as_chunks::<3>().0 {
                        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                            let key = if a < b { (a, b) } else { (b, a) };
                            if seen.insert(key)
                                && let (Some(pa), Some(pb)) = (p.get(a as usize), p.get(b as usize))
                            {
                                surface.push(LineVertex { pos: *pa, color: c });
                                surface.push(LineVertex { pos: *pb, color: c });
                            }
                        }
                    }
                }
            }
            if o.normals {
                let c = [0.35, 0.65, 1.0, 0.9];
                let total: usize = (0..self.posed.len()).map(|i| self.shown(i).0.len()).sum();
                let step = total.div_ceil(MAX_NORMALS).max(1);
                let len = size * 0.02;
                for i in 0..self.posed.len() {
                    let (p, n) = self.shown(i);
                    for (pos, nrm) in p.iter().zip(n).step_by(step) {
                        let tip =
                            [pos[0] + nrm[0] * len, pos[1] + nrm[1] * len, pos[2] + nrm[2] * len];
                        surface.push(LineVertex { pos: *pos, color: c });
                        surface.push(LineVertex { pos: tip, color: c });
                    }
                }
            }
            if o.skeleton {
                let c = [1.0, 0.62, 0.2, 1.0];
                let pos = |w: &M4| [w[3][0], w[3][1], w[3][2]];
                let any_joint = model.bones.iter().any(|b| b.joint);
                for (i, bone) in model.bones.iter().enumerate() {
                    if any_joint && !bone.joint {
                        continue;
                    }
                    if let Some(parent) = bone.parent
                        && (!any_joint || model.bones[parent].joint)
                        && let (Some(a), Some(b)) =
                            (self.bone_worlds.get(parent), self.bone_worlds.get(i))
                    {
                        top.push(LineVertex { pos: pos(a), color: c });
                        top.push(LineVertex { pos: pos(b), color: c });
                    }
                }
            }
        }
        if o.bounds
            && let Some((lo, hi)) = self.bounds(&View { z_up: false, ..*view })
        {
            let c = [0.55, 1.0, 0.35, 0.9];
            let corner = |i: usize| {
                [
                    if i & 1 == 0 { lo[0] } else { hi[0] },
                    if i & 2 == 0 { lo[1] } else { hi[1] },
                    if i & 4 == 0 { lo[2] } else { hi[2] },
                ]
            };
            for (a, b) in [
                (0, 1),
                (2, 3),
                (4, 5),
                (6, 7),
                (0, 2),
                (1, 3),
                (4, 6),
                (5, 7),
                (0, 4),
                (1, 5),
                (2, 6),
                (3, 7),
            ] {
                top.push(LineVertex { pos: corner(a), color: c });
                top.push(LineVertex { pos: corner(b), color: c });
            }
        }
        self.scene_lines.count = surface.len() as u32;
        self.scene_lines.buffer = (!surface.is_empty()).then(|| self.line_buffer(&surface));
        self.top_lines.count = top.len() as u32;
        self.top_lines.buffer = (!top.is_empty()).then(|| self.line_buffer(&top));
        self.built_lines = Some(key);
    }

    fn upload_texture(
        &self,
        width: u32,
        height: u32,
        rgba: &[u8],
        colour: bool,
    ) -> wgpu::TextureView {
        upload_mipped(&self.device, &self.queue, width, height, rgba, colour)
    }

    fn targets(&mut self, w: u32, h: u32) -> &Targets {
        if self.targets.as_ref().is_none_or(|t| t.size != (w, h)) {
            let make = |samples, format, usage| {
                self.device.create_texture(&wgpu::TextureDescriptor {
                    label: None,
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
                label: Some("readback"),
                size: u64::from(row) * u64::from(h),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            self.targets = Some(Targets {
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

    /// Renders one frame.
    pub fn render(&mut self, view: &View) -> Result<Frame, String> {
        let (w, h) = (view.width.clamp(1, 8192), view.height.clamp(1, 8192));
        let Some(frame_group) = self.frame_group.clone() else {
            return Err("No lighting environment set".into());
        };
        self.apply_pose(view.pose);
        self.build_lines(view);
        let model_m = view.model_matrix();
        let eye = view.eye();
        let proj =
            perspective(view.fov, w as f32 / h as f32, view.distance * 0.01, view.distance * 100.0);
        let view_m = look_at(eye, view.target, [0.0, 1.0, 0.0]);
        let view_proj = mat_mul(&proj, &view_m);
        let mut sh = [[0.0f32; 4]; 9];
        for (dst, src) in sh.iter_mut().zip(self.sh.iter()) {
            *dst = [src[0], src[1], src[2], 0.0];
        }
        // The key light's shadow map covers the model's bounding sphere.
        let shown = self.bounds(view);
        let (key_dir, key_strength) = self.key_light(view.light_rotation);
        let light_view_proj = match shown {
            Some((lo, hi)) => {
                let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
                let r = (0..3)
                    .map(|i| (hi[i] - lo[i]) / 2.0)
                    .map(|x| x * x)
                    .sum::<f32>()
                    .sqrt()
                    .max(1e-4);
                let eye = [
                    c[0] + key_dir[0] * r * 2.0,
                    c[1] + key_dir[1] * r * 2.0,
                    c[2] + key_dir[2] * r * 2.0,
                ];
                let up = if key_dir[1].abs() > 0.95 { [0.0, 0.0, 1.0] } else { [0.0, 1.0, 0.0] };
                let (n, f) = (r * 0.5, r * 3.5);
                let ortho = [
                    [1.0 / r, 0.0, 0.0, 0.0],
                    [0.0, 1.0 / r, 0.0, 0.0],
                    [0.0, 0.0, -1.0 / (f - n), 0.0],
                    [0.0, 0.0, -n / (f - n), 1.0],
                ];
                mat_mul(&ortho, &look_at(eye, c, up))
            }
            None => IDENTITY,
        };
        // The contact shadow sits just under the model as shown.
        let shadow = match shown {
            Some((lo, hi)) => {
                let r = ((hi[0] - lo[0]).powi(2) + (hi[2] - lo[2]).powi(2)).sqrt() * 0.6;
                let lift = (hi[1] - lo[1]).max(r) * 0.001;
                [(lo[0] + hi[0]) / 2.0, lo[1] - lift, (lo[2] + hi[2]) / 2.0, r.max(1e-4)]
            }
            None => [0.0; 4],
        };
        let uniform = FrameUniform {
            view_proj,
            model: model_m,
            camera: [eye[0], eye[1], eye[2], 1.0],
            sh,
            params: [
                view.exposure,
                view.light_rotation,
                if view.true_material { 0.0 } else { 1.0 },
                self.env_lod,
            ],
            shadow,
            flags: [
                if view.overlays.uv_checker { 1.0 } else { 0.0 },
                if view.normals { 1.0 } else { 0.0 },
                0.0,
                0.0,
            ],
            light_view_proj,
            key: [key_dir[0], key_dir[1], key_dir[2], 0.55 * key_strength],
        };
        self.queue.write_buffer(
            &self.shadow_uniform.uniform,
            0,
            bytemuck::bytes_of(&LineUniform {
                view_proj: light_view_proj,
                model: model_m,
                params: [0.0; 4],
            }),
        );
        self.queue.write_buffer(&self.frame_buf, 0, bytemuck::bytes_of(&uniform));
        let lines_uniform =
            |pull: f32| LineUniform { view_proj, model: model_m, params: [pull, 0.0, 0.0, 0.0] };
        self.queue.write_buffer(
            &self.scene_lines.uniform,
            0,
            bytemuck::bytes_of(&lines_uniform(2e-4)),
        );
        self.queue.write_buffer(
            &self.top_lines.uniform,
            0,
            bytemuck::bytes_of(&lines_uniform(0.0)),
        );
        let gizmo = LineUniform {
            view_proj: mat_mul(&gizmo_proj(), &view.rotation_only()),
            model: model_m,
            params: [0.0; 4],
        };
        self.queue.write_buffer(&self.gizmo_lines.uniform, 0, bytemuck::bytes_of(&gizmo));
        let bg = view.background;
        self.targets(w, h);
        let t = self.targets.as_ref().expect("made above");
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("key light depth"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_map,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.shadow_uniform.group, &[]);
            for m in &self.meshes {
                if self.cut[m.material] {
                    pass.set_pipeline(&self.shadow_cut);
                    pass.set_bind_group(1, &self.materials[m.material], &[]);
                } else {
                    pass.set_pipeline(&self.shadow_pass);
                }
                pass.set_vertex_buffer(0, m.vertices.slice(..));
                pass.set_index_buffer(m.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..m.count, 0, 0..1);
            }
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("viewer"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.msaa,
                    depth_slice: None,
                    resolve_target: Some(&t.resolve.create_view(&Default::default())),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: f64::from(bg[0]),
                            g: f64::from(bg[1]),
                            b: f64::from(bg[2]),
                            a: if view.transparent { 0.0 } else { 1.0 },
                        }),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &frame_group, &[]);
            for m in &self.meshes {
                let cut = self.cut[m.material];
                pass.set_pipeline(if cut { &self.main_cut } else { &self.main });
                pass.set_bind_group(1, &self.materials[m.material], &[]);
                pass.set_vertex_buffer(0, m.vertices.slice(..));
                pass.set_index_buffer(m.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..m.count, 0, 0..1);
            }
            if shadow[3] > 0.0 && !view.bare {
                pass.set_pipeline(&self.shadow);
                pass.draw(0..6, 0..1);
            }
            for (lines, pipeline) in
                [(&self.scene_lines, &self.lines_depth), (&self.top_lines, &self.lines_top)]
            {
                if let Some(buffer) = &lines.buffer {
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(0, &lines.group, &[]);
                    pass.set_vertex_buffer(0, buffer.slice(..));
                    pass.draw(0..lines.count, 0..1);
                }
            }
            if view.overlays.gizmo
                && let Some(buffer) = &self.gizmo_lines.buffer
            {
                let side = (GIZMO_SIZE as f32 * view.scale.max(0.5)).min(w as f32).min(h as f32);
                pass.set_viewport(0.0, h as f32 - side, side, side, 0.0, 1.0);
                pass.set_pipeline(&self.lines_top);
                pass.set_bind_group(0, &self.gizmo_lines.group, &[]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..self.gizmo_lines.count, 0..1);
            }
        }
        encoder.copy_texture_to_buffer(
            t.resolve.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &t.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(t.row),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit([encoder.finish()]);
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
        Ok(Frame { width: w, height: h, bgra })
    }
}

/// A mesh's index list, split into parts whose vertex and index buffers fit
/// the GPU's limits: (the source vertices of the part, its own indices).
/// One part with no map when the mesh fits whole.
fn split(
    m: &bhippi_formats::Mesh,
    max_vertices: usize,
    max_indices: usize,
) -> Vec<(Option<Vec<u32>>, Vec<u32>)> {
    if m.positions.len() <= max_vertices && m.indices.len() <= max_indices {
        return vec![(None, m.indices.clone())];
    }
    let mut parts = Vec::new();
    let mut local: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
    let (mut map, mut indices) = (Vec::new(), Vec::new());
    for t in m.indices.as_chunks::<3>().0 {
        if map.len() + 3 > max_vertices || indices.len() + 3 > max_indices {
            parts.push((Some(std::mem::take(&mut map)), std::mem::take(&mut indices)));
            local.clear();
        }
        for &v in t {
            let i = *local.entry(v).or_insert_with(|| {
                map.push(v);
                (map.len() - 1) as u32
            });
            indices.push(i);
        }
    }
    if !indices.is_empty() {
        parts.push((Some(map), indices));
    }
    parts
}

fn vertices_of(
    m: &bhippi_formats::Mesh,
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
) -> Vec<Vertex> {
    (0..positions.len())
        .map(|i| Vertex {
            pos: positions[i],
            normal: normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0]),
            uv: m.uvs.get(i).copied().unwrap_or([0.0, 0.0]),
            tile: m.uvs2.get(i).or(m.uvs.get(i)).copied().unwrap_or([0.0, 0.0]),
        })
        .collect()
}

/// Textures with fewer pixels than this are made without asking for room.
const LARGE_TEXTURE: u64 = 512 * 512;

/// Video memory this process may still take under the load limit.
pub(crate) fn video_room() -> u64 {
    let limit = std::env::var(crate::control::LOAD_LIMIT_ENV)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(bhippi_governor::limit);
    bhippi_governor::meter::video_memory().map_or(u64::MAX, |v| v.room(limit))
}

/// The largest levels to leave out so that the rest takes at most a quarter
/// of `room` (others follow); the smallest level always stays.
fn levels_to_skip(sizes: impl Iterator<Item = u64>, room: u64) -> usize {
    let sizes: Vec<u64> = sizes.collect();
    (0..sizes.len())
        .find(|&k| sizes[k..].iter().sum::<u64>() <= room / 4)
        .unwrap_or(sizes.len().saturating_sub(1))
}

/// A texture with its chain of half-size copies; `colour` is sRGB.
pub(crate) fn upload_mipped(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    width: u32,
    height: u32,
    rgba: &[u8],
    colour: bool,
) -> wgpu::TextureView {
    // CPU mip chain (box filter) so distant textures do not shimmer.
    let mut levels: Vec<(u32, u32, Vec<u8>)> = vec![(width, height, rgba.to_vec())];
    while let Some((w, h, data)) = levels.last().filter(|(w, h, _)| *w > 1 || *h > 1) {
        let (nw, nh) = ((*w / 2).max(1), (*h / 2).max(1));
        let row = |y: u32| &data[(y.min(h - 1) * w * 4) as usize..][..(w * 4) as usize];
        let mut next = vec![0u8; (nw * nh * 4) as usize];
        for (y, out) in (0..).zip(next.chunks_exact_mut((nw * 4) as usize)) {
            let (a, b) = (row(y * 2), row(y * 2 + 1));
            let mean = |[p, q, r, s]: [u8; 4]| {
                ((u32::from(p) + u32::from(q) + u32::from(r) + u32::from(s)) / 4) as u8
            };
            if *w > 1 {
                let from = a.as_chunks::<8>().0.iter().zip(b.as_chunks::<8>().0);
                for (out, (a, b)) in out.as_chunks_mut::<4>().0.iter_mut().zip(from) {
                    *out = std::array::from_fn(|c| mean([a[c], a[c + 4], b[c], b[c + 4]]));
                }
            } else {
                out.iter_mut()
                    .zip(a.iter().zip(b))
                    .for_each(|(o, (a, b))| *o = mean([*a, *a, *b, *b]));
            }
        }
        levels.push((nw, nh, next));
    }
    // A full graphics card gets a smaller picture, not a failed one (§5.6).
    let room = if width as u64 * height as u64 >= LARGE_TEXTURE { video_room() } else { u64::MAX };
    let skip = levels_to_skip(levels.iter().map(|l| l.2.len() as u64), room);
    levels.drain(..skip);
    let (width, height) = (levels[0].0, levels[0].1);
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("material map"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: levels.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: if colour {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        },
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    for (mip, (w, h, data)) in levels.iter().enumerate() {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: mip as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(*h),
            },
            wgpu::Extent3d { width: *w, height: *h, depth_or_array_layers: 1 },
        );
    }
    tex.create_view(&Default::default())
}

/// The baked HDRI for a built-in name, from the app's assets.
pub fn built_in_environment(name: &str) -> Result<Equirect, String> {
    let bytes: &[u8] = match name {
        "studio_small_09" => include_bytes!("../../../assets/hdri/studio_small_09.bhdr"),
        "ferndale_studio_11" => include_bytes!("../../../assets/hdri/ferndale_studio_11.bhdr"),
        "historic_cloister_passage" => {
            include_bytes!("../../../assets/hdri/historic_cloister_passage.bhdr")
        }
        other => return Err(format!("No built-in lighting named {other}")),
    };
    hdri::decode_baked(bytes)
}

fn f16_bits(v: f32) -> u16 {
    // Round-to-nearest conversion of a finite, non-negative-or-small value.
    let bits = v.clamp(-65504.0, 65504.0).to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32 - 127 + 15;
    let mant = bits & 0x7f_ffff;
    if exp <= 0 {
        if exp < -10 {
            return sign;
        }
        let m = (mant | 0x80_0000) >> (1 - exp);
        return sign | ((m + 0x1000) >> 13) as u16;
    }
    if exp >= 31 {
        return sign | 0x7c00;
    }
    let half = sign | ((exp as u16) << 10) | (mant >> 13) as u16;
    // Round.
    if mant & 0x1000 != 0 { half + 1 } else { half }
}

pub type M4 = [[f32; 4]; 4];
/// (pose, Z-up) and the bounds for them.
type BoundsCache = ((Option<(usize, f32)>, bool), Option<([f32; 3], [f32; 3])>);

const IDENTITY: M4 =
    [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

fn mat_mul(a: &M4, b: &M4) -> M4 {
    let mut out = [[0.0; 4]; 4];
    for c in 0..4 {
        for r in 0..4 {
            out[c][r] = (0..4).map(|k| a[k][r] * b[c][k]).sum();
        }
    }
    out
}

fn transform4(m: &M4, v: [f32; 4]) -> [f32; 4] {
    let mut out = [0.0; 4];
    for (r, o) in out.iter_mut().enumerate() {
        *o = (0..4).map(|k| m[k][r] * v[k]).sum();
    }
    out
}

fn transform_point(m: &M4, p: [f32; 3]) -> [f32; 3] {
    let v = transform4(m, [p[0], p[1], p[2], 1.0]);
    [v[0], v[1], v[2]]
}

/// The gizmo's projection: orthographic, the unit axes filling its square.
fn gizmo_proj() -> M4 {
    let s = 1.0 / 1.45;
    // Depth 0..1 for z in camera space −6..0 (the camera sits 3 units away).
    [[s, 0.0, 0.0, 0.0], [0.0, s, 0.0, 0.0], [0.0, 0.0, -1.0 / 6.0, 0.0], [0.0, 0.0, 0.0, 1.0]]
}

/// Right-handed perspective, depth 0..1.
fn perspective(fov: f32, aspect: f32, near: f32, far: f32) -> M4 {
    let f = 1.0 / (fov / 2.0).tan();
    [
        [f / aspect, 0.0, 0.0, 0.0],
        [0.0, f, 0.0, 0.0],
        [0.0, 0.0, far / (near - far), -1.0],
        [0.0, 0.0, near * far / (near - far), 0.0],
    ]
}

fn look_at(eye: [f32; 3], target: [f32; 3], up: [f32; 3]) -> M4 {
    let sub = |a: [f32; 3], b: [f32; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let norm = |v: [f32; 3]| {
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-20);
        [v[0] / l, v[1] / l, v[2] / l]
    };
    let cross = |a: [f32; 3], b: [f32; 3]| {
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    };
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let f = norm(sub(target, eye));
    let s = norm(cross(f, up));
    let u = cross(s, f);
    [
        [s[0], u[0], -f[0], 0.0],
        [s[1], u[1], -f[1], 0.0],
        [s[2], u[2], -f[2], 0.0],
        [-dot(s, eye), -dot(u, eye), dot(f, eye), 1.0],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shader_parses_and_validates() {
        let src = include_str!("viewer.wgsl");
        let module = match wgpu::naga::front::wgsl::parse_str(src) {
            Ok(m) => m,
            Err(e) => panic!("{}", e.emit_to_string(src)),
        };
        let mut v = wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::empty(),
        );
        if let Err(e) = v.validate(&module) {
            panic!("{}", e.emit_to_string(src));
        }
    }

    #[test]
    fn half_floats_encode_common_values() {
        assert_eq!(f16_bits(1.0), 0x3c00);
        assert_eq!(f16_bits(0.0), 0);
        assert_eq!(f16_bits(2.0), 0x4000);
        assert_eq!(f16_bits(1.0e9), 0x7bff, "clamped to the largest finite half");
    }

    #[test]
    fn framing_fills_sixty_to_eighty_percent_of_the_view() {
        for (w, h) in [(800, 600), (300, 900), (1920, 400)] {
            let b = ([-1.0, 0.0, -2.0], [3.0, 2.0, 1.0]);
            let fill = View::framing(b, w, h).sphere_fill(b);
            assert!((0.6..=0.8).contains(&fill), "{w}x{h}: {fill}");
        }
    }

    #[test]
    fn framing_puts_the_model_in_view() {
        let v = View::framing(([-1.0, 0.0, -1.0], [1.0, 2.0, 1.0]), 800, 600);
        assert_eq!(v.target, [0.0, 1.0, 0.0]);
        assert!(v.distance > 1.7 && v.distance < 10.0, "{}", v.distance);
    }

    #[test]
    fn z_up_turns_the_file_z_axis_upwards() {
        let v = View { z_up: true, ..View::framing(([0.0; 3], [1.0; 3]), 10, 10) };
        assert_eq!(transform_point(&v.model_matrix(), [0.0, 0.0, 1.0]), [0.0, 1.0, 0.0]);
    }

    #[test]
    fn gizmo_y_tip_points_up_on_screen() {
        let v = View::framing(([0.0; 3], [1.0; 3]), 10, 10);
        let tips = v.gizmo_tips();
        let centre = GIZMO_SIZE as f32 / 2.0;
        assert!(tips[1][1] < centre, "Y is drawn above the centre: {tips:?}");
    }
}

#[cfg(test)]
mod video_memory_tests {
    use super::levels_to_skip;

    #[test]
    fn a_texture_shrinks_until_it_fits() {
        // A 4096² texture with its mip levels.
        let sizes = || (0..13u32).rev().map(|k| 4u64 << (2 * k));
        assert_eq!(levels_to_skip(sizes(), u64::MAX), 0);
        assert_eq!(levels_to_skip(sizes(), 400 << 20), 0);
        assert_eq!(levels_to_skip(sizes(), 100 << 20), 1);
        assert_eq!(levels_to_skip(sizes(), 0), 12, "one level always stays");
    }
}
