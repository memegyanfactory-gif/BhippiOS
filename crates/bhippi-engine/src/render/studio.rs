//! What only the editor draws: studio-lit and see-through surfaces, edges,
//! the grid, and marks where lights, cameras and empties stand. Its
//! pipelines are made when first needed; a playing game never pays for them.
use std::collections::HashMap;

use super::paint::{Kind, game_source};
use super::views::Eye;
use super::{COLOR, DEPTH, LightKind, M4, QuadVertex, SAMPLES, V3, math};
use math::{add, scale};

/// The flag of an edge in the ID picture.
pub(super) const EDGE: u32 = 1 << 31;

/// The flag of a mark in the ID picture.
pub(super) const MARK: u32 = 1 << 30;

/// Surfaces and edges, for still or for bent meshes.
pub(super) struct Surfaces {
    pub solid: wgpu::RenderPipeline,
    pub textured: wgpu::RenderPipeline,
    pub textured_blend: wgpu::RenderPipeline,
    pub xray: wgpu::RenderPipeline,
    /// Hidden by what is before it.
    pub edges: wgpu::RenderPipeline,
    /// Seen through everything.
    pub edges_through: wgpu::RenderPipeline,
    pub edges_pick: wgpu::RenderPipeline,
}

pub(super) struct Studio {
    pub still: Surfaces,
    pub skinned: Surfaces,
    /// With their pictures, whole and see-through, for still and for skinned
    /// ones whose tiles lie by UVs of their own; once there are any.
    tiled: Option<[[wgpu::RenderPipeline; 2]; 2]>,
    pub backdrop: wgpu::RenderPipeline,
    pub grid_behind: wgpu::RenderPipeline,
    pub grid: wgpu::RenderPipeline,
    pub marks: wgpu::RenderPipeline,
}

/// The layouts the game's own pipelines use.
pub(super) struct Layouts {
    pub mesh: wgpu::PipelineLayout,
    pub sky: wgpu::PipelineLayout,
    pub quad: wgpu::PipelineLayout,
    /// Shadows of meshes whose maps count.
    pub cut: wgpu::PipelineLayout,
}

fn shader(device: &wgpu::Device, label: &str, src: String) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(src.into()),
    })
}

/// What a pipeline here draws from.
struct Make<'a> {
    device: &'a wgpu::Device,
    layout: &'a wgpu::PipelineLayout,
    module: &'a wgpu::ShaderModule,
    vs: &'a str,
    buffers: &'a [Option<wgpu::VertexBufferLayout<'a>>],
}

impl Make<'_> {
    fn pipeline(
        &self,
        fs: &str,
        lines: bool,
        cull_mode: Option<wgpu::Face>,
        write: bool,
        depth: wgpu::CompareFunction,
        blend: bool,
    ) -> wgpu::RenderPipeline {
        let from = self;
        let pick = fs == "fs_edge_pick";
        let topology = if lines {
            wgpu::PrimitiveTopology::LineList
        } else {
            wgpu::PrimitiveTopology::TriangleList
        };
        from.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(fs),
            layout: Some(from.layout),
            vertex: wgpu::VertexState {
                module: from.module,
                entry_point: Some(from.vs),
                buffers: from.buffers,
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: from.module,
                entry_point: Some(fs),
                targets: &[Some(wgpu::ColorTargetState {
                    format: if pick { wgpu::TextureFormat::R32Uint } else { COLOR },
                    blend: blend.then_some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { cull_mode, topology, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(write),
                depth_compare: Some(depth),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: if pick { 1 } else { SAMPLES },
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        })
    }

    /// Its pictures in the studio's light, whole and see-through.
    fn textured(&self) -> [wgpu::RenderPipeline; 2] {
        use wgpu::CompareFunction::Less;
        let back = Some(wgpu::Face::Back);
        [
            self.pipeline("fs_textured", false, back, true, Less, false),
            self.pipeline("fs_textured", false, None, false, Less, true),
        ]
    }
}

impl Studio {
    pub fn new(device: &wgpu::Device, layouts: &Layouts) -> Self {
        let source = game_source(false, false, include_str!("studio.wgsl"));
        let studio = shader(device, "studio", source);
        let quad = shader(device, "studio marks", include_str!("quad.wgsl").into());
        let quad_attributes =
            wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x4];
        let quads = [Some(wgpu::VertexBufferLayout {
            array_stride: size_of::<QuadVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &quad_attributes,
        })];
        use wgpu::CompareFunction::{Always, Less, LessEqual};
        let back = Some(wgpu::Face::Back);
        let surfaces = |kind: Kind, vs_edge| {
            let (vs, buffers) = (kind.entry(), &kind.buffers()[..]);
            let from = Make { device, layout: &layouts.mesh, module: &studio, vs, buffers };
            let edge = Make { vs: vs_edge, ..from };
            let [textured, textured_blend] = from.textured();
            Surfaces {
                solid: from.pipeline("fs_solid", false, back, true, Less, false),
                textured,
                textured_blend,
                xray: from.pipeline("fs_xray", false, back, false, Always, true),
                edges: edge.pipeline("fs_edge", true, None, false, LessEqual, true),
                edges_through: edge.pipeline("fs_edge", true, None, false, Always, true),
                edges_pick: edge.pipeline("fs_edge_pick", true, None, false, Always, false),
            }
        };
        let sky = &layouts.sky;
        let whole = Make { device, layout: sky, module: &studio, vs: "vs_sky", buffers: &[] };
        let marks =
            Make { layout: &layouts.quad, module: &quad, vs: "vs_quad", buffers: &quads, ..whole };
        Self {
            still: surfaces(Kind::ALL[0], "vs_edge"),
            skinned: surfaces(Kind::ALL[1], "vs_edge_skinned"),
            tiled: None,
            backdrop: whole.pipeline("fs_backdrop", false, None, false, Always, false),
            grid_behind: whole.pipeline("fs_grid", false, None, false, Always, true),
            grid: whole.pipeline("fs_grid", false, None, false, LessEqual, true),
            marks: marks.pipeline("fs_quad", true, None, false, Always, true),
        }
    }

    /// Makes what meshes with tiles need, once.
    pub fn ready_tiled(&mut self, device: &wgpu::Device, layouts: &Layouts) {
        self.tiled.get_or_insert_with(|| {
            let source = game_source(false, true, include_str!("studio.wgsl"));
            let module = shader(device, "studio tiles", source);
            [Kind::ALL[2], Kind::ALL[3]].map(|kind| {
                let (vs, buffers) = (kind.entry(), &kind.buffers()[..]);
                Make { device, layout: &layouts.mesh, module: &module, vs, buffers }.textured()
            })
        });
    }

    /// Those pipelines, whole and see-through.
    pub fn tiled(&self, skinned: bool) -> Option<[&wgpu::RenderPipeline; 2]> {
        self.tiled.as_ref().map(|all| all[usize::from(skinned)].each_ref())
    }
}

/// The edges of a triangle mesh as a line list, each once. A vertex split
/// for its normal or uv counts as one, and the diagonal across a flat
/// four-sided face is left out, as modelling programs show it.
pub(super) fn edges(positions: &[V3], indices: &[u32]) -> Vec<u32> {
    let triangles = indices.as_chunks::<3>().0;
    if triangles.len() > 400_000 {
        // Too many to sort out; at this density nobody sees a double line.
        return triangles.iter().flat_map(|&[a, b, c]| [a, b, b, c, c, a]).collect();
    }
    let size = positions.iter().flatten().fold(0.0f32, |a, v| a.max(v.abs())).max(1e-9);
    // Seams differ by rounding.
    let mut same: HashMap<[i32; 3], u32> = HashMap::with_capacity(positions.len());
    let first: Vec<u32> = positions
        .iter()
        .enumerate()
        .map(|(i, p)| *same.entry(p.map(|v| (v / size * 2e5).round() as i32)).or_insert(i as u32))
        .collect();
    struct Edge {
        ends: [u32; 2],
        normal: V3,
        longest: bool,
        hidden: bool,
    }
    let mut at: HashMap<(u32, u32), usize> = HashMap::with_capacity(triangles.len() * 2);
    let mut found: Vec<Edge> = Vec::with_capacity(triangles.len() * 2);
    for t in triangles {
        let Some(p) = t.iter().map(|i| positions.get(*i as usize)).collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        let sides = [0, 1, 2].map(|i| math::sub(*p[(i + 1) % 3], *p[i]));
        let long = sides.map(|s| math::dot(s, s));
        let normal = math::cross(sides[0], sides[1]);
        let area = math::dot(normal, normal).sqrt();
        let normal = if area > 0.0 { scale(normal, 1.0 / area) } else { [0.0; 3] };
        for i in 0..3 {
            let ends = [t[i], t[(i + 1) % 3]];
            let [a, b] = ends.map(|v| first[v as usize]);
            if a == b {
                continue;
            }
            let longest = (0..3).all(|k| k == i || long[i] > long[k] * 1.0001);
            match at.entry((a.min(b), a.max(b))) {
                std::collections::hash_map::Entry::Vacant(v) => {
                    v.insert(found.len());
                    found.push(Edge { ends, normal, longest, hidden: false });
                }
                std::collections::hash_map::Entry::Occupied(o) => {
                    let e = &mut found[*o.get()];
                    let flat = math::dot(e.normal, normal) > 0.99995;
                    e.hidden = flat && e.longest && longest;
                }
            }
        }
    }
    found.iter().filter(|e| !e.hidden).flat_map(|e| e.ends).collect()
}

/// Something in the scene that has no surface to show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Mark {
    Light(LightKind),
    Camera { half: f32 },
    Empty,
}

/// A mark as lines, always about as large on the picture: `px` is a pixel
/// in metres there.
pub(super) fn mark(kind: Mark, m: &M4, eye: &Eye, px: f32, color: [f32; 4]) -> Vec<QuadVertex> {
    let centre = [m[3][0], m[3][1], m[3][2]];
    let axis = |i: usize| math::normalize([m[i][0], m[i][1], m[i][2]]);
    let (x, y, ahead) = (axis(0), axis(1), scale(axis(2), -1.0));
    let mut out = Vec::new();
    let mut line = |a: V3, b: V3| {
        for p in [a, b] {
            out.push(QuadVertex { pos: add(centre, scale(p, px)), uv: [0.5; 2], color });
        }
    };
    let ring = |u: V3, v: V3, r: f32, mid: V3, line: &mut dyn FnMut(V3, V3)| {
        let at = |i: usize| {
            let (s, c) = (std::f32::consts::TAU * i as f32 / 20.0).sin_cos();
            add(mid, add(scale(u, c * r), scale(v, s * r)))
        };
        (0..20).for_each(|i| line(at(i), at(i + 1)));
    };
    let on = |a: f32, r: f32| add(scale(eye.right, a.cos() * r), scale(eye.up, a.sin() * r));
    match kind {
        Mark::Empty => {
            for a in [x, y, ahead] {
                line(scale(a, -11.0), scale(a, 11.0));
            }
        }
        Mark::Light(LightKind::Spot) => {
            ring(x, y, 9.0, scale(ahead, 22.0), &mut line);
            for (a, b) in [(x, 9.0), (x, -9.0), (y, 9.0), (y, -9.0)] {
                line([0.0; 3], add(scale(ahead, 22.0), scale(a, b)));
            }
        }
        Mark::Light(kind) => {
            ring(eye.right, eye.up, 5.0, [0.0; 3], &mut line);
            for i in 0..8 {
                let a = std::f32::consts::TAU * i as f32 / 8.0;
                line(on(a, 8.0), on(a, 13.0));
            }
            if kind == LightKind::Directional {
                let tip = scale(ahead, 44.0);
                line(scale(ahead, 14.0), tip);
                for a in [x, y] {
                    for s in [3.5, -3.5] {
                        line(tip, add(scale(ahead, 36.0), scale(a, s)));
                    }
                }
            }
        }
        Mark::Camera { half } => {
            let deep = 24.0;
            let h = (half * deep).clamp(5.0, 14.0);
            let corner = |sx: f32, sy: f32| {
                add(scale(ahead, deep), add(scale(x, sx * h * 1.5), scale(y, sy * h)))
            };
            let four = [corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)];
            for i in 0..4 {
                line([0.0; 3], four[i]);
                line(four[i], four[(i + 1) % 4]);
            }
            let top = add(scale(ahead, deep), scale(y, h * 1.7));
            line(corner(-0.4, 1.15), top);
            line(top, corner(0.4, 1.15));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::{Primitive, shapes};

    #[test]
    fn edges_leave_out_diagonals_and_doubles() {
        let count = |p| {
            let m = shapes::build(p);
            super::edges(&m.positions, &m.indices).len() / 2
        };
        assert_eq!(count(Primitive::Cube), 12);
        assert_eq!(count(Primitive::Plane), 4);
        // 32 around at each end, 32 up, and the lids' 32 spokes each.
        assert_eq!(count(Primitive::Cylinder), 5 * 32);
        // A tube: four rings of 32 and 32 edges on each of its four sides.
        assert_eq!(count(Primitive::Pipe), 8 * 32);
    }
}
