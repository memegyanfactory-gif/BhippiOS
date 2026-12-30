//! Shiny surfaces and glass in the game's picture. They look into a copy of
//! the picture without them: it is taken once everything solid is drawn, then
//! they are drawn over it. A scene with neither makes none of this, and its
//! picture is drawn in one pass as ever.
use std::collections::HashSet;

use super::gather::Scene;
use super::{
    COLOR, DEPTH, GameRenderer, GpuGrid, M4, MeshRenderer, SAMPLES, SkinVertex, Targets, Vertex,
    math, stages::Stages,
};
use crate::render::views::{Bounds, Eye};
use crate::world::World;

const LIGHT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// Blurred copies, each half the size of the one before.
const LEVELS: u32 = 7;

/// Undoes the filmic curve of `developed` in game.wgsl.
pub(super) const UNCURVE: &str = "
fn uncurve(shown: vec3<f32>) -> vec3<f32> {
    let y = clamp(shown, vec3<f32>(0.0), vec3<f32>(1.0));
    let a = 2.51 - 2.43 * y;
    let b = 0.59 * y - 0.03;
    return (b + sqrt(b * b + 0.56 * a * y)) / (2.0 * a);
}
";

/// The roughest surface that mirrors the picture; rougher ones keep the broad
/// shine of `indirect` in game.wgsl. Outdoors (with an atmosphere) surfaces
/// reflect the sky anyway, so more of them do. `shine_limit` in screen.wgsl.
fn shine_limit(atmosphere: bool) -> f32 {
    if atmosphere { 0.5 } else { 0.24 }
}

/// What glass needs, in the last two numbers of `ObjectU::skin`: how clear it
/// is and how it bends light as two half floats, and how thick it is in
/// metres, its least extent however it stands. Both are 0 for the rest.
pub(super) fn glass(transmission: f32, ior: f32, [lo, hi]: Bounds, m: &M4) -> [u32; 2] {
    if transmission <= 0.0 {
        return [0; 2];
    }
    let half = |v: f32| u32::from(half::f16::from_f32(v).to_bits());
    let thick = (0..3)
        .map(|i| {
            let axis = [m[i][0], m[i][1], m[i][2]];
            (hi[i] - lo[i]) * math::dot(axis, axis).sqrt()
        })
        .fold(f32::MAX, f32::min);
    [half(transmission) | half(ior) << 16, thick.to_bits()]
}

/// The meshes of a scene that need the picture, by object.
#[derive(Default)]
pub(super) struct Special {
    pub shiny: HashSet<u32>,
    pub glass: HashSet<u32>,
}

struct Pair {
    mirror: wgpu::RenderPipeline,
    glass: wgpu::RenderPipeline,
}

pub(super) struct Screens {
    /// For still meshes and for those that bones bend.
    pairs: [Pair; 2],
    /// The same for painted and worn ones, each once there is one.
    painted: [Option<Pair>; 2],
    /// The groups its pipelines are made for.
    mesh_layout: wgpu::PipelineLayout,
    copy: wgpu::RenderPipeline,
    smaller: wgpu::RenderPipeline,
    copy_layout: wgpu::BindGroupLayout,
    smaller_layout: wgpu::BindGroupLayout,
    /// The baked light with the copied picture.
    group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    lens: wgpu::Buffer,
}

/// The copied picture, for a target of one size.
pub(super) struct Screen {
    whole: wgpu::TextureView,
    levels: Vec<wgpu::TextureView>,
    copy: wgpu::BindGroup,
    smaller: Vec<wgpu::BindGroup>,
}

fn texture_entry(
    binding: u32,
    sample_type: wgpu::TextureSampleType,
    view_dimension: wgpu::TextureViewDimension,
    multisampled: bool,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture { sample_type, view_dimension, multisampled },
        count: None,
    }
}

fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

impl Pair {
    fn new(
        device: &wgpu::Device,
        layout: &wgpu::PipelineLayout,
        surfaces: &wgpu::ShaderModule,
        skinned: bool,
    ) -> Self {
        let vertex = |array_stride, attributes| {
            let step_mode = wgpu::VertexStepMode::Vertex;
            Some(wgpu::VertexBufferLayout { array_stride, step_mode, attributes })
        };
        let mesh_attributes =
            wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2];
        let skin_attributes = wgpu::vertex_attr_array![3 => Uint16x4, 4 => Float32x4];
        let both = [
            vertex(size_of::<Vertex>() as u64, &mesh_attributes),
            vertex(size_of::<SkinVertex>() as u64, &skin_attributes),
        ];
        let surface = |glass: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(if glass { "glass" } else { "shiny surfaces" }),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: surfaces,
                    entry_point: Some(if skinned { "vs_skinned" } else { "vs_mesh" }),
                    buffers: if skinned { &both } else { &both[..1] },
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: surfaces,
                    entry_point: Some(if glass { "fs_glass" } else { "fs_mirror" }),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: COLOR,
                        blend: glass.then_some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    // Sheets of glass have two sides.
                    cull_mode: (!glass).then_some(wgpu::Face::Back),
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    // The nearest side of a glass thing shows, whichever of
                    // its triangles come first. The others are there already.
                    depth_write_enabled: Some(glass),
                    depth_compare: Some(if glass {
                        wgpu::CompareFunction::Less
                    } else {
                        wgpu::CompareFunction::LessEqual
                    }),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
                multiview_mask: None,
                cache: None,
            })
        };
        Pair { mirror: surface(false), glass: surface(true) }
    }
}

impl Screens {
    fn new(
        device: &wgpu::Device,
        frame: &wgpu::BindGroupLayout,
        objects: &wgpu::BindGroupLayout,
        maps: &wgpu::BindGroupLayout,
    ) -> Self {
        use wgpu::{TextureSampleType as Sample, TextureViewDimension as Dimension};
        let shader = |label, src: String| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(src.into()),
            })
        };
        let capture = shader("picture copy", [UNCURVE, include_str!("capture.wgsl")].concat());

        let bindings = |label, entries: &[wgpu::BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries,
            })
        };
        let exact = Sample::Float { filterable: false };
        let smooth = Sample::Float { filterable: true };
        let copy_layout = bindings(
            "picture copy",
            &[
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
                texture_entry(1, exact, Dimension::D2, false),
                texture_entry(2, Sample::Depth, Dimension::D2, true),
            ],
        );
        let smaller_layout = bindings(
            "smaller picture",
            &[texture_entry(3, smooth, Dimension::D2, false), sampler_entry(4)],
        );
        let group_layout = bindings(
            "baked light and picture",
            &[
                texture_entry(0, exact, Dimension::D3, false),
                texture_entry(1, exact, Dimension::D3, false),
                texture_entry(2, exact, Dimension::D3, false),
                texture_entry(3, exact, Dimension::D3, false),
                texture_entry(4, smooth, Dimension::D2, false),
                sampler_entry(5),
            ],
        );

        let whole = |label, layout: &wgpu::BindGroupLayout, fs: &str| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(layout)],
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &capture,
                    entry_point: Some("vs_whole"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &capture,
                    entry_point: Some(fs),
                    targets: &[Some(LIGHT.into())],
                    compilation_options: Default::default(),
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };

        let mesh_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shiny surfaces"),
            bind_group_layouts: &[Some(frame), Some(objects), Some(maps), Some(&group_layout)],
            immediate_size: 0,
        });
        Self {
            pairs: {
                let plain = Self::surfaces(device, false);
                [false, true].map(|skinned| Pair::new(device, &mesh_layout, &plain, skinned))
            },
            painted: Default::default(),
            mesh_layout,
            copy: whole("picture copy", &copy_layout, "fs_copy"),
            smaller: whole("smaller picture", &smaller_layout, "fs_smaller"),
            copy_layout,
            smaller_layout,
            group_layout,
            // Its edge goes on beside the picture.
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("picture copy"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            }),
            lens: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("picture copy"),
                size: 16,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
        }
    }

    /// The shader that looks into the picture. `painted`: with paint.wgsl.
    fn surfaces(device: &wgpu::Device, painted: bool) -> wgpu::ShaderModule {
        device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shiny surfaces"),
            source: wgpu::ShaderSource::Wgsl(
                super::paint::game_source(painted, include_str!("screen.wgsl")).into(),
            ),
        })
    }

    pub fn pipeline(&self, skinned: bool, glass: bool, painted: bool) -> &wgpu::RenderPipeline {
        let i = usize::from(skinned);
        let pair = self.painted[i].as_ref().filter(|_| painted).unwrap_or(&self.pairs[i]);
        if glass { &pair.glass } else { &pair.mirror }
    }

    fn screen(&self, device: &wgpu::Device, t: &Targets) -> Screen {
        let (width, height) = t.size;
        let count = LEVELS.min(width.max(height).ilog2() + 1);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("picture copy"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: count,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: LIGHT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let levels: Vec<wgpu::TextureView> = (0..count)
            .map(|level| {
                texture.create_view(&wgpu::TextureViewDescriptor {
                    base_mip_level: level,
                    mip_level_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        let picture = t.resolve.create_view(&Default::default());
        let copy = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("picture copy"),
            layout: &self.copy_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.lens.as_entire_binding() },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&picture),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&t.depth),
                },
            ],
        });
        let smaller = levels[..levels.len() - 1]
            .iter()
            .map(|larger| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("smaller picture"),
                    layout: &self.smaller_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(larger),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::Sampler(&self.sampler),
                        },
                    ],
                })
            })
            .collect();
        Screen { whole: texture.create_view(&Default::default()), levels, copy, smaller }
    }

    /// Copies what is drawn so far and makes the smaller copies.
    pub fn capture(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        screen: &Screen,
        stages: &mut Stages,
    ) {
        let groups = std::iter::once(&screen.copy).chain(&screen.smaller);
        for (level, (view, group)) in screen.levels.iter().zip(groups).enumerate() {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("picture copy"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                timestamp_writes: if level == 0 { stages.pass("picture copy") } else { None },
                ..Default::default()
            });
            pass.set_pipeline(if level == 0 { &self.copy } else { &self.smaller });
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    /// The baked light with the copied picture, as screen.wgsl reads them.
    pub fn group(
        &self,
        device: &wgpu::Device,
        grid: &[wgpu::TextureView; 4],
        screen: &Screen,
    ) -> wgpu::BindGroup {
        let view = |binding: u32, v| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(v),
        };
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("baked light and picture"),
            layout: &self.group_layout,
            entries: &[
                view(0, &grid[0]),
                view(1, &grid[1]),
                view(2, &grid[2]),
                view(3, &grid[3]),
                view(4, &screen.whole),
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }
}

impl GameRenderer {
    /// Finds the shiny and the glass meshes of a newly gathered scene.
    pub(super) fn find_special(&mut self, world: &World, scene: &Scene, atmosphere: bool) {
        self.special.shiny.clear();
        self.special.glass.clear();
        let limit = shine_limit(atmosphere);
        for d in &scene.draws {
            let g = &scene.groups[d.group];
            let (roughness, metallic, transmission, finish) = if g.primitive.is_some() {
                let Some(mesh) = world.get::<MeshRenderer>(d.entity) else { continue };
                let s = &mesh.surface;
                (s.roughness, s.metallic, s.transmission, None)
            } else {
                let model = g.model.as_ref().and_then(|f| self.models.get(f)?.as_ref());
                let material = model.zip(g.material).and_then(|(m, i)| m.materials.get(i));
                let Some(m) = material else { continue };
                (m.gloss, if m.mapped { 0.0 } else { m.metallic }, m.transmission, m.finish)
            };
            // Metal lets no light through.
            if transmission > 0.0 && metallic < 1.0 {
                self.special.glass.insert(d.object);
            } else if !d.blend
                && (roughness < limit || finish.is_some_and(|f| f.mirrors_below(limit)))
            {
                self.special.shiny.insert(d.object);
            }
        }
    }

    /// Makes what shiny surfaces and glass need for a target, once.
    pub(super) fn ready_screen(&mut self, target: usize, eye: &Eye) {
        let screens = self.screens.get_or_insert_with(|| {
            Screens::new(&self.device, &self.frame_layout, &self.object_layout, &self.maps_layout)
        });
        for skinned in [false, true] {
            let pair = &mut screens.painted[usize::from(skinned)];
            if self.painted.of(skinned).is_some() && pair.is_none() {
                let surfaces = Screens::surfaces(&self.device, true);
                *pair = Some(Pair::new(&self.device, &screens.mesh_layout, &surfaces, skinned));
            }
        }
        if self.targets[target].screen.is_none() {
            let screen = screens.screen(&self.device, &self.targets[target]);
            self.targets[target].screen = Some(screen);
        }
        let lens = [eye.near, eye.far, if eye.flat { 1.0 } else { 0.0 }, 0.0];
        self.queue.write_buffer(&screens.lens, 0, bytemuck::cast_slice(&lens));
    }

    /// Group 3 for shiny surfaces and glass.
    pub(super) fn screen_group(
        &self,
        t: &Targets,
        grid: Option<&GpuGrid>,
    ) -> Option<wgpu::BindGroup> {
        let (screens, screen) = (self.screens.as_ref()?, t.screen.as_ref()?);
        let views = grid.map_or(&self.no_grid_views, |g| &g.views);
        Some(screens.group(&self.device, views, screen))
    }
}

/// The roughness a fiftieth of a material's surface stays under: a map can
/// hold a polished patch in a matt whole.
pub(super) fn gloss(roughness: f32, map: Option<&[u8]>) -> f32 {
    let Some(texels) = map else { return roughness };
    let mut count = [0usize; 256];
    for t in texels.as_chunks::<4>().0 {
        count[t[1] as usize] += 1;
    }
    let part = texels.len() / 4 / 50;
    let mut sum = 0;
    let least = count.iter().position(|n| {
        sum += n;
        sum > part
    });
    roughness * (least.unwrap_or(255) as f32 / 255.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_polished_patch_makes_a_material_glossy() {
        assert_eq!(gloss(0.3, None), 0.3);
        let map = |polished: usize| -> Vec<u8> {
            (0..1000).flat_map(|i| [0, if i < polished { 0 } else { 255 }, 0, 255]).collect()
        };
        assert_eq!(gloss(0.8, Some(&map(0))), 0.8);
        assert_eq!(gloss(0.8, Some(&map(5))), 0.8, "a few texels do not count");
        assert_eq!(gloss(0.8, Some(&map(100))), 0.0);
    }

    #[test]
    fn glass_fits_in_two_numbers() {
        let mut m = math::IDENTITY;
        (m[0][0], m[1][1], m[2][2]) = (3.0, 2.0, 0.25);
        let unit = [[-0.5; 3], [0.5; 3]];
        let [pair, thick] = glass(1.0, 1.5, unit, &m);
        let half = |bits: u32| half::f16::from_bits(bits as u16).to_f32();
        assert_eq!((half(pair), half(pair >> 16), f32::from_bits(thick)), (1.0, 1.5, 0.25));
        assert_eq!(glass(0.0, 1.5, unit, &m), [0; 2]);
    }
}
