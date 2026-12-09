//! The 3D file viewer's renderer: draws a [`Model`] offscreen with wgpu,
//! lit by a studio HDRI that is never shown, on a plain background with a
//! soft contact shadow, and reads the frame back as BGRA bytes for the
//! app to paint. 4× multisampling; renders only when asked.

use bhippi_formats::Model;
use wgpu::util::DeviceExt as _;

use bhippi_formats::hdri::{self, Equirect};

const SAMPLES: u32 = 4;
const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8UnormSrgb;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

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
}

impl View {
    /// A view that frames `bounds` from a pleasant three-quarter angle.
    pub fn framing(bounds: ([f32; 3], [f32; 3]), width: u32, height: u32) -> Self {
        let (lo, hi) = bounds;
        let target = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
        let radius =
            (0..3).map(|i| (hi[i] - lo[i]) / 2.0).map(|r| r * r).sum::<f32>().sqrt().max(1e-4);
        let fov = 35f32.to_radians();
        // Fit the bounding sphere into the smaller of the two view angles,
        // filling about 70 % of it.
        let aspect = width.max(1) as f32 / height.max(1) as f32;
        let half = (fov / 2.0).min((fov / 2.0).tan().atan2(1.0 / aspect.min(1.0)));
        // The bounding sphere is loose for most models, so frame a little inside it.
        let distance = radius / half.sin() * 0.78;
        Self {
            width,
            height,
            yaw: 35f32.to_radians(),
            pitch: 20f32.to_radians(),
            distance,
            target,
            fov,
            background: [0.012, 0.012, 0.014],
            true_material: false,
            exposure: 0.7,
            light_rotation: 0.0,
        }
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
}

/// A rendered frame: BGRA, sRGB, `width × height`, rows tight.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

struct GpuMesh {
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

pub struct Viewer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    adapter_name: String,
    main: wgpu::RenderPipeline,
    shadow: wgpu::RenderPipeline,
    frame_buf: wgpu::Buffer,
    frame_layout: wgpu::BindGroupLayout,
    material_layout: wgpu::BindGroupLayout,
    frame_group: Option<wgpu::BindGroup>,
    env_lod: f32,
    sh: [[f32; 3]; 9],
    sampler: wgpu::Sampler,
    meshes: Vec<GpuMesh>,
    materials: Vec<wgpu::BindGroup>,
    shadow_disc: [f32; 4],
    targets: Option<Targets>,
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
struct FrameUniform {
    view_proj: [[f32; 4]; 4],
    camera: [f32; 4],
    sh: [[f32; 4]; 9],
    params: [f32; 4],
    shadow: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct MaterialUniform {
    base_color: [f32; 4],
    params: [f32; 4],
}

impl Viewer {
    /// Opens the GPU (the real one, else Windows' software renderer).
    pub fn new() -> Result<Self, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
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
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .map_err(|e| format!("The graphics device could not start: {e}"))?;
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
            ],
        });
        let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("material"),
            entries: &[uniform(0, wgpu::ShaderStages::FRAGMENT), texture(1), sampler_entry(2)],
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
        let depth = |write| {
            Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(write),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            })
        };
        let multisample = wgpu::MultisampleState { count: SAMPLES, ..Default::default() };
        let main = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("viewer"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(COLOR.into())],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: depth(true),
            multisample,
            multiview_mask: None,
            cache: None,
        });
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
                targets: &[Some(wgpu::ColorTargetState {
                    format: COLOR,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: depth(false),
            multisample,
            multiview_mask: None,
            cache: None,
        });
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
        Ok(Self {
            device,
            queue,
            adapter_name,
            main,
            shadow,
            frame_buf,
            frame_layout,
            material_layout,
            frame_group: None,
            env_lod: 0.0,
            sh: [[0.0; 3]; 9],
            sampler,
            meshes: Vec::new(),
            materials: Vec::new(),
            shadow_disc: [0.0; 4],
            targets: None,
        })
    }

    pub fn adapter_name(&self) -> &str {
        &self.adapter_name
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
            ],
        }));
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
        let textures: Vec<wgpu::TextureView> = model
            .textures
            .iter()
            .map(|t| self.upload_texture(t.width, t.height, &t.rgba))
            .collect();
        let white = self.upload_texture(1, 1, &[255, 255, 255, 255]);
        let mut materials: Vec<bhippi_formats::Material> = model.materials.clone();
        // Meshes without a material: a neutral matte clay.
        materials.push(bhippi_formats::Material {
            base_color: [0.42, 0.42, 0.44, 1.0],
            ..bhippi_formats::Material::default()
        });
        self.materials = materials
            .iter()
            .map(|m| {
                let tex = m.base_color_texture.and_then(|i| textures.get(i));
                let uniform = MaterialUniform {
                    base_color: m.base_color,
                    params: [m.metallic, m.roughness, if tex.is_some() { 1.0 } else { 0.0 }, 0.0],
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
                    ],
                })
            })
            .collect();
        let fallback = self.materials.len() - 1;
        self.meshes = model
            .meshes
            .iter()
            .map(|m| {
                let vertices: Vec<Vertex> = (0..m.positions.len())
                    .map(|i| Vertex {
                        pos: m.positions[i],
                        normal: m.normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0]),
                        uv: m.uvs.get(i).copied().unwrap_or([0.0, 0.0]),
                    })
                    .collect();
                GpuMesh {
                    vertices: self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("vertices"),
                        contents: bytemuck::cast_slice(&vertices),
                        usage: wgpu::BufferUsages::VERTEX,
                    }),
                    indices: self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("indices"),
                        contents: bytemuck::cast_slice(&m.indices),
                        usage: wgpu::BufferUsages::INDEX,
                    }),
                    count: m.indices.len() as u32,
                    material: m.material.unwrap_or(fallback).min(fallback),
                }
            })
            .collect();
        // The contact shadow sits just under the model's lowest point.
        self.shadow_disc = match model.bounds() {
            Some((lo, hi)) => {
                let r = ((hi[0] - lo[0]).powi(2) + (hi[2] - lo[2]).powi(2)).sqrt() * 0.6;
                let lift = (hi[1] - lo[1]).max(r) * 0.001;
                [(lo[0] + hi[0]) / 2.0, lo[1] - lift, (lo[2] + hi[2]) / 2.0, r.max(1e-4)]
            }
            None => [0.0; 4],
        };
    }

    fn upload_texture(&self, width: u32, height: u32, rgba: &[u8]) -> wgpu::TextureView {
        // CPU mip chain (box filter) so distant textures do not shimmer.
        let mut levels: Vec<(u32, u32, Vec<u8>)> = vec![(width, height, rgba.to_vec())];
        while let Some((w, h, data)) = levels.last().filter(|(w, h, _)| *w > 1 || *h > 1) {
            let (nw, nh) = ((*w / 2).max(1), (*h / 2).max(1));
            let mut next = vec![0u8; (nw * nh * 4) as usize];
            for y in 0..nh {
                for x in 0..nw {
                    for c in 0..4 {
                        let mut sum = 0u32;
                        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                            let sx = (x * 2 + dx).min(w - 1);
                            let sy = (y * 2 + dy).min(h - 1);
                            sum += u32::from(data[((sy * w + sx) * 4 + c) as usize]);
                        }
                        next[((y * nw + x) * 4 + c) as usize] = (sum / 4) as u8;
                    }
                }
            }
            levels.push((nw, nh, next));
        }
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("base colour"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: levels.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        for (mip, (w, h, data)) in levels.iter().enumerate() {
            self.queue.write_texture(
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
        let eye = view.eye();
        let proj =
            perspective(view.fov, w as f32 / h as f32, view.distance * 0.01, view.distance * 100.0);
        let view_m = look_at(eye, view.target, [0.0, 1.0, 0.0]);
        let mut sh = [[0.0f32; 4]; 9];
        for (dst, src) in sh.iter_mut().zip(self.sh.iter()) {
            *dst = [src[0], src[1], src[2], 0.0];
        }
        let uniform = FrameUniform {
            view_proj: mat_mul(&proj, &view_m),
            camera: [eye[0], eye[1], eye[2], 1.0],
            sh,
            params: [
                view.exposure,
                view.light_rotation,
                if view.true_material { 0.0 } else { 1.0 },
                self.env_lod,
            ],
            shadow: self.shadow_disc,
        };
        self.queue.write_buffer(&self.frame_buf, 0, bytemuck::bytes_of(&uniform));
        let bg = view.background;
        self.targets(w, h);
        let t = self.targets.as_ref().expect("made above");
        let mut encoder = self.device.create_command_encoder(&Default::default());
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
                            a: 1.0,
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
            pass.set_pipeline(&self.main);
            for m in &self.meshes {
                pass.set_bind_group(1, &self.materials[m.material], &[]);
                pass.set_vertex_buffer(0, m.vertices.slice(..));
                pass.set_index_buffer(m.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..m.count, 0, 0..1);
            }
            if self.shadow_disc[3] > 0.0 {
                pass.set_pipeline(&self.shadow);
                pass.draw(0..6, 0..1);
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

type M4 = [[f32; 4]; 4];

fn mat_mul(a: &M4, b: &M4) -> M4 {
    let mut out = [[0.0; 4]; 4];
    for c in 0..4 {
        for r in 0..4 {
            out[c][r] = (0..4).map(|k| a[k][r] * b[c][k]).sum();
        }
    }
    out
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
    fn half_floats_encode_common_values() {
        assert_eq!(f16_bits(1.0), 0x3c00);
        assert_eq!(f16_bits(0.0), 0);
        assert_eq!(f16_bits(2.0), 0x4000);
        assert_eq!(f16_bits(1.0e9), 0x7bff, "clamped to the largest finite half");
    }

    #[test]
    fn framing_puts_the_model_in_view() {
        let v = View::framing(([-1.0, 0.0, -1.0], [1.0, 2.0, 1.0]), 800, 600);
        assert_eq!(v.target, [0.0, 1.0, 0.0]);
        assert!(v.distance > 1.7 && v.distance < 10.0, "{}", v.distance);
    }
}
