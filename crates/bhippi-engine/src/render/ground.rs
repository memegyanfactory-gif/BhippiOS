//! Draws the ground and the water of a world from a file (engine plan G3.54):
//! heights as one mesh with rings around it out to the horizon, and on it what
//! covers each place, blended in the shader (`ground.wgsl`).

use wgpu::util::DeviceExt as _;

use super::math::{self, V3};
use super::{COLOR, DEPTH, GameRenderer, SAMPLES, paint};
use crate::land::surfaces::{METRES, RAGGED, SIDE, SURFACES};
use crate::land::{Ground, KINDS, Land};

/// Of rain, in the box around the eye.
const DROPS: u32 = 97 * 64;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LandU {
    size: [f32; 2],
    step: f32,
    cell: f32,
    count: [f32; 2],
    cells: [f32; 2],
    water: [f32; 4],
    kinds: [[f32; 4]; KINDS.len()],
}

/// What all grounds are drawn with.
pub(super) struct Grounds {
    layout: wgpu::BindGroupLayout,
    ground: wgpu::RenderPipeline,
    /// Made when there is water: it looks into the picture (`Screens`).
    water: Option<wgpu::RenderPipeline>,
    rain: wgpu::RenderPipeline,
    colour: wgpu::TextureView,
    relief: wgpu::TextureView,
    sampler: wgpu::Sampler,
}

/// One world's ground.
pub(super) struct GroundMesh {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
    uniform: wgpu::Buffer,
    group: wgpu::BindGroup,
    values: LandU,
}

impl Grounds {
    fn new(r: &GameRenderer) -> Self {
        let device = &r.device;
        let texture = |binding, sample_type, view_dimension| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type, view_dimension, multisampled: false },
            count: None,
        };
        let (flat, rows) = (wgpu::TextureViewDimension::D2, wgpu::TextureViewDimension::D2Array);
        let smooth = wgpu::TextureSampleType::Float { filterable: true };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ground"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture(1, wgpu::TextureSampleType::Float { filterable: false }, flat),
                texture(2, wgpu::TextureSampleType::Uint, flat),
                texture(3, smooth, rows),
                texture(4, smooth, rows),
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ground"),
            source: wgpu::ShaderSource::Wgsl(
                paint::game_source(false, false, include_str!("ground.wgsl")).into(),
            ),
        });
        let vertex = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<[V3; 2]>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3],
        };
        let falling = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rain"),
            source: wgpu::ShaderSource::Wgsl(
                paint::game_source(false, false, include_str!("rain.wgsl")).into(),
            ),
        });
        let sheets = |texels: &[[u8; 4]], colour| sheets(device, &r.queue, texels, colour);
        Self {
            ground: pipeline(
                device,
                &shader,
                ["vs_ground", "fs_ground"],
                &[&r.frame_layout, &r.object_layout, &layout, &r.grid_layout],
                &[Some(vertex)],
                None,
            ),
            water: None,
            rain: pipeline(
                device,
                &falling,
                ["vs_rain", "fs_rain"],
                &[&r.frame_layout],
                &[],
                Some(wgpu::BlendState::ALPHA_BLENDING),
            ),
            layout,
            colour: sheets(&SURFACES.colour, true),
            relief: sheets(&SURFACES.relief, false),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("ground"),
                address_mode_u: wgpu::AddressMode::Repeat,
                address_mode_v: wgpu::AddressMode::Repeat,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                anisotropy_clamp: 8,
                ..Default::default()
            }),
        }
    }
}

/// How one of them is drawn. What is blended hides nothing behind it.
fn pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    [vs, fs]: [&str; 2],
    groups: &[&wgpu::BindGroupLayout],
    buffers: &[Option<wgpu::VertexBufferLayout<'_>>],
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    let groups: Vec<_> = groups.iter().copied().map(Some).collect();
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(fs),
        bind_group_layouts: &groups,
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(fs),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(vs),
            buffers,
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(fs),
            targets: &[Some(wgpu::ColorTargetState {
                format: COLOR,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            cull_mode: (!buffers.is_empty()).then_some(wgpu::Face::Back),
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(blend.is_none()),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
        multiview_mask: None,
        cache: None,
    })
}

/// Pictures of one size as the layers of one texture, with all their smaller
/// sizes.
fn sheets(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texels: &[[u8; 4]],
    colour: bool,
) -> wgpu::TextureView {
    let mut data: Vec<u8> = Vec::with_capacity(texels.len() * 6);
    let layers = texels.as_chunks::<{ SIDE * SIDE }>().0.iter();
    let count = layers.len() as u32;
    let mut levels = 0;
    for layer in layers {
        let (mut n, mut level) = (SIDE, layer.to_vec());
        levels = 0;
        loop {
            data.extend_from_slice(bytemuck::cast_slice(&level));
            levels += 1;
            if n == 1 {
                break;
            }
            let half = n / 2;
            let next = |i: usize| -> [u8; 4] {
                let (x, y) = (i % half * 2, i / half * 2);
                let four =
                    [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(a, b)| level[(y + b) * n + x + a]);
                std::array::from_fn(|k| {
                    (four.iter().map(|p| u32::from(p[k])).sum::<u32>().div_ceil(4)) as u8
                })
            };
            level = (0..half * half).map(next).collect();
            n = half;
        }
    }
    let format =
        if colour { wgpu::TextureFormat::Rgba8UnormSrgb } else { wgpu::TextureFormat::Rgba8Unorm };
    let side = SIDE as u32;
    device
        .create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("ground surfaces"),
                size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: count },
                mip_level_count: levels,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &data,
        )
        .create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        })
}

/// The ground as points with the way they face, and triangles. Around it lie
/// three rings that go on as its edge does, so that it has no end in sight.
fn mesh(g: &Ground) -> (Vec<[V3; 2]>, Vec<u32>) {
    let line = |size: f32, n: usize| -> Vec<f32> {
        let half = size * 0.5;
        let far = [half + 5000.0, half + 1200.0, half + 250.0];
        let own = (0..n).map(|i| (i as f32 * g.step - half).min(half));
        let after = far.iter().rev().copied();
        far.iter().map(|v| -v).chain(own).chain(after).collect()
    };
    let (xs, zs) = (line(g.size[0], g.count[0]), line(g.size[1], g.count[1]));
    let height = |i: usize, k: usize| {
        let on = |i: usize, n: usize| i.saturating_sub(3).min(n - 1);
        g.heights[on(k, g.count[1]) * g.count[0] + on(i, g.count[0])]
    };
    let mut points = Vec::with_capacity(xs.len() * zs.len());
    for k in 0..zs.len() {
        for i in 0..xs.len() {
            let (a, b) = (i.saturating_sub(1), (i + 1).min(xs.len() - 1));
            let (c, d) = (k.saturating_sub(1), (k + 1).min(zs.len() - 1));
            let dx = (height(b, k) - height(a, k)) / (xs[b] - xs[a]);
            let dz = (height(i, d) - height(i, c)) / (zs[d] - zs[c]);
            points.push([[xs[i], height(i, k), zs[k]], math::normalize([-dx, 1.0, -dz])]);
        }
    }
    let row = xs.len() as u32;
    let mut triangles = Vec::with_capacity((xs.len() - 1) * (zs.len() - 1) * 6);
    for k in 0..zs.len() as u32 - 1 {
        for i in 0..row - 1 {
            // Cut from its north-west corner to its south-east one.
            let [nw, ne, sw, se] =
                [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(a, b)| (k + b) * row + i + a);
            triangles.extend([nw, sw, se, nw, se, ne]);
        }
    }
    (points, triangles)
}

impl GroundMesh {
    pub(super) fn has_water(&self) -> bool {
        self.values.water[1] > 0.0
    }

    fn new(r: &GameRenderer, with: &Grounds, land: &Land) -> Self {
        let device = &r.device;
        let g = &land.ground;
        let (points, triangles) = mesh(g);
        let buffer = |label, contents: &[u8], usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage,
            })
        };
        let picture = |[w, h]: [usize; 2], format, texels: &[u8]| {
            let size =
                wgpu::Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 };
            device
                .create_texture_with_data(
                    &r.queue,
                    &wgpu::TextureDescriptor {
                        label: Some("ground"),
                        size,
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                        texture_binding_view_dimension: None,
                    },
                    wgpu::util::TextureDataOrder::LayerMajor,
                    texels,
                )
                .create_view(&Default::default())
        };
        let count = |[a, b]: [usize; 2]| [a as f32, b as f32];
        let values = LandU {
            size: g.size,
            step: g.step,
            cell: g.cell,
            count: count(g.count),
            cells: count(g.cells),
            water: [
                land.water.unwrap_or(-1e6),
                f32::from(u8::from(land.water.is_some())),
                0.0,
                0.0,
            ],
            kinds: std::array::from_fn(|k| {
                let cut = matches!(KINDS[k], "none" | "paving" | "concrete" | "asphalt");
                // Slabs and furrows keep their way.
                let turns = !cut && KINDS[k] != "field" || KINDS[k] == "asphalt";
                [METRES[k], RAGGED[k], f32::from(u8::from(turns)), f32::from(u8::from(!cut))]
            }),
        };
        let uniform = buffer(
            "ground",
            bytemuck::bytes_of(&values),
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        );
        let heights =
            picture(g.count, wgpu::TextureFormat::R32Float, bytemuck::cast_slice(&g.heights));
        let cover = picture(g.cells, wgpu::TextureFormat::Rgba8Uint, g.cover.as_flattened());
        let view = |binding, view| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(view),
        };
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ground"),
            layout: &with.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                view(1, &heights),
                view(2, &cover),
                view(3, &with.colour),
                view(4, &with.relief),
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&with.sampler),
                },
            ],
        });
        Self {
            vertices: buffer(
                "ground points",
                bytemuck::cast_slice(&points),
                wgpu::BufferUsages::VERTEX,
            ),
            indices: buffer(
                "ground triangles",
                bytemuck::cast_slice(&triangles),
                wgpu::BufferUsages::INDEX,
            ),
            count: triangles.len() as u32,
            uniform,
            group,
            values,
        }
    }
}

impl GameRenderer {
    /// The ground of a world, ready to be drawn.
    pub(super) fn new_ground(&mut self, land: &Land) -> GroundMesh {
        if self.grounds.is_none() {
            self.grounds = Some(Grounds::new(self));
        }
        let with = self.grounds.as_ref().expect("made above");
        GroundMesh::new(self, with, land)
    }

    /// Draws it over what is there already; the frame's group and the objects
    /// are set.
    pub(super) fn draw_ground(&self, pass: &mut wgpu::RenderPass<'_>, g: &GroundMesh) {
        let Some(with) = &self.grounds else { return };
        pass.set_bind_group(2, &g.group, &[]);
        pass.set_pipeline(&with.ground);
        pass.set_vertex_buffer(0, g.vertices.slice(..));
        pass.set_index_buffer(g.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..g.count, 0, 0..1);
    }

    /// Makes what water is drawn with, once.
    pub(super) fn ready_water(&mut self) {
        let layout = self.need_screens().layout().clone();
        let Some(with) = self.grounds.as_mut().filter(|g| g.water.is_none()) else { return };
        let source =
            [include_str!("screen.wgsl"), include_str!("ground.wgsl"), include_str!("water.wgsl")];
        let shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("water"),
            source: wgpu::ShaderSource::Wgsl(
                paint::game_source(false, false, &source.concat()).into(),
            ),
        });
        with.water = Some(pipeline(
            &self.device,
            &shader,
            ["vs_water", "fs_water"],
            &[&self.frame_layout, &self.object_layout, &with.layout, &layout],
            &[],
            None,
        ));
    }

    /// Draws the water; the frame's group, the objects and the picture of
    /// what is solid are set.
    pub(super) fn draw_water(&self, pass: &mut wgpu::RenderPass<'_>, g: &GroundMesh) {
        let Some(with) = self.grounds.as_ref().and_then(|w| w.water.as_ref()) else { return };
        pass.set_bind_group(2, &g.group, &[]);
        pass.set_pipeline(with);
        pass.draw(0..16 * 16 * 6, 0..1);
    }

    /// Draws the rain that falls before all else; the frame's group is set.
    pub(super) fn draw_rain(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some(with) = &self.grounds else { return };
        pass.set_pipeline(&with.rain);
        pass.draw(0..DROPS * 6, 0..1);
    }

    /// Sets the time its waves are at, and the rain.
    pub(super) fn ground_time(&self, g: &mut GroundMesh, seconds: f32, rain: f32) {
        // Waves come back to where they were after a while.
        let now = [seconds.rem_euclid(3600.0), rain];
        if [g.values.water[2], g.values.water[3]] != now {
            [g.values.water[2], g.values.water[3]] = now;
            self.queue.write_buffer(&g.uniform, 0, bytemuck::bytes_of(&g.values));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ground_faces_up_and_goes_on_beyond_its_edge() {
        let text = r#"{"size":[40,20],"ground":{"step":10,
            "heights":[0,0,0,0,0, 0,0,4,0,0, 0,0,0,0,0]}}"#;
        let land = Land::read(text).unwrap();
        let (points, triangles) = mesh(&land.ground);
        assert_eq!(points.len(), 11 * 9);
        for t in triangles.as_chunks::<3>().0 {
            let [a, b, c] = t.map(|i| points[i as usize][0]);
            let n = math::cross(math::sub(b, a), math::sub(c, a));
            assert!(n[1] > 0.0);
        }
        let at = |x: f32, z: f32| points.iter().find(|p| p[0][0] == x && p[0][2] == z).unwrap();
        assert_eq!(at(0.0, 0.0)[0][1], 4.0);
        assert!(at(10.0, 0.0)[1][0] > 0.1, "it leans away from the hill");
        assert_eq!(at(5020.0, 5010.0)[0][1], 0.0);
    }
}
