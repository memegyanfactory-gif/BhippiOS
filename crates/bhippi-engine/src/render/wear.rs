//! Wear maps (engine plan G3.48b): one picture for each entity that marks
//! were made on, painted by the graphics card while the game runs. It is made
//! with the first mark and goes with the entity; things without marks have
//! none and cost nothing.
use std::collections::HashMap;

use super::gather::Draw;
use super::{GameRenderer, Group, Vertex, maps_group};
use crate::wear::{Mark, MarkKind, Marks};
use crate::world::{Entity, World};

/// Its side in texels, and in wear.wgsl.
pub(super) const SIDE: u32 = 1024;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Copies, each half the size of the one before.
const LEVELS: u32 = 7;
/// The mesh is laid out once, then once towards each corner.
const TIMES: u32 = 5;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct MarkU {
    from: [f32; 4],
    to: [f32; 4],
    kind: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct JobU {
    mark: u32,
    turn: f32,
    uv: f32,
    shift: u32,
}

/// The wear map of one entity.
struct Map {
    /// Whose marks are in it (`Marks::run`), and how many of them.
    run: u64,
    painted: u64,
    levels: Vec<wgpu::TextureView>,
    /// What makes each smaller copy.
    smaller: Vec<wgpu::BindGroup>,
    whole: wgpu::TextureView,
    #[cfg(test)]
    texture: wgpu::Texture,
    /// The model it was laid out for, and its materials' maps with this one.
    model: String,
    groups: Vec<Option<wgpu::BindGroup>>,
    /// The last frame that drew it.
    frame: u64,
}

/// How marks go into what is there.
#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    /// Mud and dust add up.
    Add,
    /// The deepest scratch and dent stay.
    Most,
    /// A wash takes a share of mud and dust.
    Less,
}

impl How {
    fn of(kind: MarkKind) -> Self {
        match kind {
            MarkKind::Mud | MarkKind::Dust => How::Add,
            MarkKind::Scratch | MarkKind::Dent => How::Most,
            MarkKind::Wash => How::Less,
        }
    }
}

struct Painter {
    marks_layout: wgpu::BindGroupLayout,
    smaller_layout: wgpu::BindGroupLayout,
    add: wgpu::RenderPipeline,
    most: wgpu::RenderPipeline,
    less: wgpu::RenderPipeline,
    smaller: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    turns: wgpu::TextureView,
}

#[derive(Default)]
pub(super) struct WearMaps {
    maps: HashMap<Entity, Map>,
    /// Made with the first mark.
    painter: Option<Painter>,
}

impl Painter {
    fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("wear"),
            source: wgpu::ShaderSource::Wgsl(include_str!("wear.wgsl").into()),
        });
        let layout = |label, entries: &[wgpu::BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries,
            })
        };
        let list = |binding, visibility| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let marks_layout = layout(
            "marks",
            &[list(0, wgpu::ShaderStages::FRAGMENT), list(1, wgpu::ShaderStages::VERTEX)],
        );
        let smaller_layout = layout(
            "smaller wear map",
            &[
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        );
        let vertex = Some(wgpu::VertexBufferLayout {
            array_stride: size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2],
        });
        let pipeline = |label, layout, vs, fs, how: Option<How>| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(layout)],
                immediate_size: 0,
            });
            use wgpu::{BlendFactor as F, BlendOperation as Op, ColorWrites as W};
            let (blend, write_mask) = match how {
                Some(How::Add) => (Some((F::One, F::One, Op::Add)), W::RED | W::GREEN),
                Some(How::Most) => (Some((F::One, F::One, Op::Max)), W::BLUE | W::ALPHA),
                Some(How::Less) => (Some((F::Zero, F::OneMinusSrc, Op::Add)), W::RED | W::GREEN),
                None => (None, W::ALL),
            };
            let blend = blend.map(|(src_factor, dst_factor, operation)| {
                let color = wgpu::BlendComponent { src_factor, dst_factor, operation };
                // Alpha has no colour to take a share of; it is not written then.
                let alpha = if how == Some(How::Less) { wgpu::BlendComponent::OVER } else { color };
                wgpu::BlendState { color, alpha }
            });
            let mesh = [vertex.clone()];
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    buffers: if how.is_some() { &mesh } else { &[] },
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    targets: &[Some(wgpu::ColorTargetState { format: FORMAT, blend, write_mask })],
                    compilation_options: Default::default(),
                }),
                primitive: Default::default(),
                depth_stencil: how.is_some().then(|| wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth16Unorm,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let mark = |how| pipeline("marks", &marks_layout, "vs_laid", "fs_mark", Some(how));
        let turns = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("marks in turn"),
            size: wgpu::Extent3d { width: SIDE, height: SIDE, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth16Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        Self {
            add: mark(How::Add),
            most: mark(How::Most),
            less: mark(How::Less),
            smaller: pipeline("smaller wear map", &smaller_layout, "vs_whole", "fs_smaller", None),
            marks_layout,
            smaller_layout,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("wear map"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            turns: turns.create_view(&Default::default()),
        }
    }

    fn map(&self, device: &wgpu::Device, run: u64) -> Map {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("wear map"),
            size: wgpu::Extent3d { width: SIDE, height: SIDE, depth_or_array_layers: 1 },
            mip_level_count: LEVELS,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | if cfg!(test) {
                    wgpu::TextureUsages::COPY_SRC
                } else {
                    wgpu::TextureUsages::empty()
                },
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let levels: Vec<wgpu::TextureView> = (0..LEVELS)
            .map(|level| {
                texture.create_view(&wgpu::TextureViewDescriptor {
                    base_mip_level: level,
                    mip_level_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        let smaller = levels[..levels.len() - 1]
            .iter()
            .map(|larger| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("smaller wear map"),
                    layout: &self.smaller_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(larger),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::Sampler(&self.sampler),
                        },
                    ],
                })
            })
            .collect();
        Map {
            run,
            painted: 0,
            levels,
            smaller,
            whole: texture.create_view(&Default::default()),
            #[cfg(test)]
            texture,
            model: String::new(),
            groups: Vec::new(),
            frame: 0,
        }
    }
}

/// How near a mark comes to a box: does it touch it?
fn touches(m: &Mark, [lo, hi]: super::views::Bounds) -> bool {
    // A splash throws drops this far.
    let reach = m.radius * if m.kind == MarkKind::Mud { 2.4 } else { 1.7 };
    (0..3)
        .all(|i| m.from[i].min(m.to[i]) - reach <= hi[i] && m.from[i].max(m.to[i]) + reach >= lo[i])
}

impl GameRenderer {
    /// Brings the wear maps of the scene's worn models up to date. `worn`:
    /// each entity with marks and its model.
    pub(super) fn paint_marks(&mut self, world: &World, worn: Vec<(Entity, String)>) {
        let mut encoder = None;
        for (e, model) in worn {
            let Some(marks) = world.get::<Marks>(e) else { continue };
            let painter = self.wear.painter.get_or_insert_with(|| Painter::new(&self.device));
            let map = self
                .wear
                .maps
                .entry(e)
                .and_modify(|m| {
                    if m.run != marks.run {
                        *m = painter.map(&self.device, marks.run);
                    }
                })
                .or_insert_with(|| painter.map(&self.device, marks.run));
            map.frame = self.frames;
            let Some(Some(gpu)) = self.models.get(&model) else { continue };
            if map.model != model {
                map.groups = gpu
                    .materials
                    .iter()
                    .map(|m| {
                        let views = m.views.as_ref()?;
                        let detail = self.maker.detail();
                        Some(maps_group(
                            &self.device,
                            &self.maps_layout,
                            &self.linear,
                            views,
                            [&map.whole, detail],
                        ))
                    })
                    .collect();
                // Laid out for another model: all of it anew.
                map.painted = 0;
                map.model = model;
            }
            let fresh = map.painted == 0;
            let new: Vec<(u64, Mark)> = marks.since(map.painted).map(|(n, m)| (n, *m)).collect();
            map.painted = marks.count;
            if new.is_empty() {
                continue;
            }
            let encoder = encoder
                .get_or_insert_with(|| self.device.create_command_encoder(&Default::default()));
            paint(&self.device, encoder, painter, map, gpu, &new, fresh);
        }
        if let Some(encoder) = encoder {
            self.queue.submit([encoder.finish()]);
        }
        self.wear.maps.retain(|_, m| m.frame == self.frames);
    }

    /// The maps a mesh is drawn with: its material's, with its entity's wear
    /// map when it has one.
    pub(super) fn maps_of(&self, d: &Draw, g: &Group) -> &wgpu::BindGroup {
        let own = || {
            let groups = &self.wear.maps.get(&d.entity).filter(|_| d.marked)?.groups;
            groups.get(g.material?)?.as_ref()
        };
        own().unwrap_or_else(|| {
            let model = g.model.as_ref().and_then(|f| self.models.get(&**f)?.as_ref());
            let material = model.zip(g.material).and_then(|(m, i)| m.materials.get(i));
            material.map_or(&self.no_maps, |m| &m.maps)
        })
    }
}

/// Paints `new` marks into a map and makes its smaller copies.
fn paint(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    with: &Painter,
    map: &Map,
    model: &super::GpuModel,
    new: &[(u64, Mark)],
    fresh: bool,
) {
    use wgpu::util::DeviceExt as _;
    let marks: Vec<MarkU> = new
        .iter()
        .map(|(n, m)| {
            let ([x, y, z], [tx, ty, tz]) = (m.from, m.to);
            let kind = match m.kind {
                MarkKind::Mud => 0,
                MarkKind::Dust => 1,
                MarkKind::Scratch => 2,
                MarkKind::Dent => 3,
                MarkKind::Wash => 4,
            };
            MarkU {
                from: [x, y, z, m.radius],
                to: [tx, ty, tz, m.strength],
                kind: [kind, *n as u32, 0, 0],
            }
        })
        .collect();
    // Marks in a row that go in alike are drawn at once: first laid out as
    // they are, then aside for the edges.
    let mut jobs: Vec<JobU> = Vec::new();
    let mut draws: Vec<(How, usize, std::ops::Range<u32>)> = Vec::new();
    let mut start = 0;
    while start < new.len() {
        let how = How::of(new[start].1.kind);
        let end = start + new[start..].iter().take_while(|(_, m)| How::of(m.kind) == how).count();
        for aside in [false, true] {
            // A copy shows what is on the mesh it is like.
            for (i, part) in model.parts.iter().enumerate().filter(|(_, p)| p.copy.is_none()) {
                let finish = part.material.and_then(|m| model.materials.get(m)?.finish);
                let Some(finish) = finish.filter(|f| f.wears()) else { continue };
                let first = jobs.len() as u32;
                for (k, (_, m)) in new.iter().enumerate().take(end).skip(start) {
                    if !touches(m, part.bounds) {
                        continue;
                    }
                    let turn = 1.0 - (k + 1) as f32 / (new.len() + 1) as f32;
                    let job = |shift| JobU { mark: k as u32, turn, uv: finish.wear_uv(), shift };
                    jobs.extend(if aside { 1..TIMES } else { 0..1 }.map(job));
                }
                let last = jobs.len() as u32;
                if last > first {
                    draws.push((how, i, first..last));
                }
            }
        }
        start = end;
    }
    let list = |label, contents: &[u8]| {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents,
            usage: wgpu::BufferUsages::STORAGE,
        })
    };
    let nothing = [JobU { mark: 0, turn: 1.0, uv: 0.0, shift: 0 }];
    let marks = list("marks", bytemuck::cast_slice(&marks));
    let jobs = list(
        "marks on meshes",
        bytemuck::cast_slice(if jobs.is_empty() { &nothing } else { &jobs }),
    );
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("marks"),
        layout: &with.marks_layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: marks.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: jobs.as_entire_binding() },
        ],
    });
    let onto = |view, load| wgpu::RenderPassColorAttachment {
        view,
        resolve_target: None,
        depth_slice: None,
        ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
    };
    {
        let clear = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("marks"),
            color_attachments: &[Some(onto(
                &map.levels[0],
                if fresh { clear } else { wgpu::LoadOp::Load },
            ))],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &with.turns,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_bind_group(0, &group, &[]);
        for (how, part, row) in draws {
            let part = &model.parts[part];
            pass.set_pipeline(match how {
                How::Add => &with.add,
                How::Most => &with.most,
                How::Less => &with.less,
            });
            pass.set_vertex_buffer(0, part.vertices.slice(..));
            pass.set_index_buffer(part.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..part.count, 0, row);
        }
    }
    for (view, larger) in map.levels[1..].iter().zip(&map.smaller) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("smaller wear map"),
            color_attachments: &[Some(onto(view, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)))],
            ..Default::default()
        });
        pass.set_pipeline(&with.smaller);
        pass.set_bind_group(0, larger, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
impl GameRenderer {
    /// An entity's wear map as it is on the graphics card: RGBA, `SIDE` a side.
    pub(super) fn wear_map(&self, e: Entity) -> Option<Vec<[u8; 4]>> {
        let map = self.wear.maps.get(&e)?;
        let row = SIDE * 4;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("wear map"),
            size: u64::from(row) * u64::from(SIDE),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            map.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(SIDE),
                },
            },
            wgpu::Extent3d { width: SIDE, height: SIDE, depth_or_array_layers: 1 },
        );
        self.queue.submit([encoder.finish()]);
        buffer.map_async(wgpu::MapMode::Read, .., |_| {});
        self.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let bytes = buffer.get_mapped_range(..).ok()?.to_vec();
        Some(bytes.as_chunks::<4>().0.to_vec())
    }
}
