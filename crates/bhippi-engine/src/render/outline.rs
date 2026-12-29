//! The line around what is selected, drawn by the GPU while the camera or an
//! object moves: only the selected meshes are drawn again, only where they
//! are, and no IDs are read back. The still picture's line comes from its
//! IDs (`Selection::compose`) and looks the same.
use super::gather::{Draw, Group};
use super::views::Eye;
use super::{COLOR, DEPTH, GameRenderer, SAMPLES, SkinVertex, Targets, Vertex, math};

const MASK: wgpu::TextureFormat = wgpu::TextureFormat::Rg8Unorm;

/// Added to the game's shader: which of the two a seen pixel is.
const SEEN: &str = "
@fragment
fn fs_seen(in: MeshOut) -> @location(0) vec4<f32> {
    let object = objects[in.id & OBJECT];
    var alpha = object.color.a;
    if object.material.z > 0.0 {
        alpha *= textureSample(base_tex, base_sampler, in.uv * object.material.z).a;
    }
    if alpha < 0.004 { discard; }
    return select(vec4<f32>(0.0, 1.0, 0.0, 1.0), vec4<f32>(1.0, 0.0, 0.0, 1.0), in.id >> 29u == 1u);
}
";

pub(super) struct Outliner {
    still: wgpu::RenderPipeline,
    skinned: wgpu::RenderPipeline,
    line: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    lead: wgpu::Buffer,
}

/// Where the selected meshes are seen, for a picture of one size.
pub(super) struct Mask {
    msaa: wgpu::TextureView,
    seen: wgpu::TextureView,
    group: wgpu::BindGroup,
}

impl Outliner {
    pub fn new(device: &wgpu::Device, mesh: &wgpu::PipelineLayout) -> Self {
        let shader = |label, src: String| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(src.into()),
            })
        };
        let seen = shader("selected", super::paint::game_source(false, SEEN));
        let line = shader("outline", include_str!("outline.wgsl").into());
        let vertex = |array_stride, attributes| {
            let step_mode = wgpu::VertexStepMode::Vertex;
            Some(wgpu::VertexBufferLayout { array_stride, step_mode, attributes })
        };
        let mesh_attributes =
            wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2];
        let skin_attributes = wgpu::vertex_attr_array![3 => Uint16x4, 4 => Float32x4];
        let own = vertex(size_of::<Vertex>() as u64, &mesh_attributes);
        let bones = vertex(size_of::<SkinVertex>() as u64, &skin_attributes);
        let pipeline = |vs: &str, buffers: &[Option<wgpu::VertexBufferLayout>]| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("selected"),
                layout: Some(mesh),
                vertex: wgpu::VertexState {
                    module: &seen,
                    entry_point: Some(vs),
                    buffers,
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &seen,
                    entry_point: Some("fs_seen"),
                    targets: &[Some(MASK.into())],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    cull_mode: Some(wgpu::Face::Back),
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    // The same surface again: never behind itself.
                    bias: wgpu::DepthBiasState { constant: -4, slope_scale: -0.5, clamp: 0.0 },
                }),
                multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
                multiview_mask: None,
                cache: None,
            })
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("outline"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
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
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let line_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("outline"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let line = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("outline"),
            layout: Some(&line_layout),
            vertex: wgpu::VertexState {
                module: &line,
                entry_point: Some("vs_whole"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &line,
                entry_point: Some("fs_outline"),
                targets: &[Some(COLOR.into())],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        Self {
            still: pipeline("vs_mesh", std::slice::from_ref(&own)),
            skinned: pipeline("vs_skinned", &[own.clone(), bones]),
            line,
            layout,
            lead: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("outline"),
                size: 16,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
        }
    }

    pub fn mask(&self, device: &wgpu::Device, (width, height): (u32, u32)) -> Mask {
        let make = |sample_count, usage| {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("selected"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count,
                dimension: wgpu::TextureDimension::D2,
                format: MASK,
                usage: usage | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            texture.create_view(&Default::default())
        };
        let seen = make(1, wgpu::TextureUsages::TEXTURE_BINDING);
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("outline"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.lead.as_entire_binding() },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&seen),
                },
            ],
        });
        Mask { msaa: make(SAMPLES, wgpu::TextureUsages::empty()), seen, group }
    }
}

/// The part of a picture (x, y, width, height) that holds these meshes and
/// the line around them; none when they are all beside it.
fn part(eye: &Eye, (w, h): (u32, u32), draws: &[&Draw]) -> Option<[u32; 4]> {
    let (mut low, mut high) = ([f32::MAX; 2], [f32::MIN; 2]);
    for d in draws {
        let Some((at, r)) = d.round else { return Some([0, 0, w, h]) };
        let reach = [at.map(|v| v - r), at.map(|v| v + r)];
        for corner in super::views::corners(reach) {
            // Partly behind the camera: anywhere.
            let Some(on) = eye.on(corner) else { return Some([0, 0, w, h]) };
            let px = [(on[0] * 0.5 + 0.5) * w as f32, (0.5 - on[1] * 0.5) * h as f32];
            for i in 0..2 {
                low[i] = low[i].min(px[i]);
                high[i] = high[i].max(px[i]);
            }
        }
    }
    let [x, y] = low.map(|v| (v - 3.0).max(0.0) as u32);
    let [right, below] = [(high[0], w), (high[1], h)]
        .map(|(v, most)| ((v + 3.0).ceil().clamp(0.0, most as f32)) as u32);
    (right > x && below > y).then(|| [x, y, right - x, below - y])
}

impl GameRenderer {
    /// Makes what the outline needs for a target, once.
    pub(super) fn ready_outline(&mut self, target: usize, lead: [f32; 3]) {
        let outliner =
            self.outliner.get_or_insert_with(|| Outliner::new(&self.device, &self.layouts.mesh));
        let t = &mut self.targets[target];
        if t.mask.is_none() {
            t.mask = Some(outliner.mask(&self.device, t.size));
        }
        let [r, g, b] = lead.map(math::linear);
        self.queue.write_buffer(&outliner.lead, 0, bytemuck::cast_slice(&[r, g, b, 1.0]));
    }

    /// Draws the line around the selected `rows` over the finished picture.
    pub(super) fn draw_outline(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        t: &Targets,
        eye: &Eye,
        (draws, groups): (&[Draw], &[Group]),
        rows: &[std::ops::Range<u32>],
    ) {
        let (Some(with), Some(mask)) = (&self.outliner, &t.mask) else { return };
        let all: Vec<&Draw> =
            rows.iter().flat_map(|r| &draws[r.start as usize..r.end as usize]).collect();
        let Some([x, y, w, h]) = part(eye, t.size, &all) else { return };
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("selected"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &mask.msaa,
                    resolve_target: Some(&mask.seen),
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_scissor_rect(x, y, w, h);
            pass.set_bind_group(0, &self.frame_group, &[]);
            pass.set_bind_group(1, &self.objects_group, &[]);
            pass.set_bind_group(3, &self.no_grid, &[]);
            for row in rows {
                let d = &draws[row.start as usize];
                let g = &groups[d.group];
                let Some(part) = self.part_of(g.model.as_deref(), g.primitive, g.part) else {
                    continue;
                };
                pass.set_pipeline(if d.skinned { &with.skinned } else { &with.still });
                pass.set_bind_group(2, self.maps_of(d, g), &[]);
                self.bind_vertices(&mut pass, part, d.skinned, d.morphed);
                pass.draw_indexed(0..part.count, 0, row.clone());
            }
        }
        let picture = t.resolve.create_view(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("outline"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &picture,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_scissor_rect(x, y, w, h);
        pass.set_pipeline(&with.line);
        pass.set_bind_group(0, &mask.group, &[]);
        pass.draw(0..3, 0..1);
    }
}
