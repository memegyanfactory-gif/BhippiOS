//! The glare around a lamp one looks into. A picture can be no brighter than
//! white, so it is this that tells a brake lamp from a tail lamp and shows
//! where a beam points.
//!
//! It is added when all else is drawn and reads from the depths how much of
//! each lamp is to be seen: it fades as the lamp goes behind something, and
//! nothing cuts a piece out of it.
use std::f32::consts::PI;

use bhippi_formats::{LampFunction, LampLight, LampShape, LampSide, Model};

use super::lamps::{Lit, lit, part, thrown, tint};
use super::{COLOR, DEPTH, GameRenderer, M4, SAMPLES, V3, math};
use crate::lamps::{Lamps, Shown};
use crate::world::World;

/// How much of a lamp's light a lens spreads around it, in the sun and at
/// night, when it is wide open.
const SPREAD: [f32; 2] = [0.12, 0.2];
/// Where less than this is left of it a glare ends.
const LEAST: f32 = 0.003;
/// Half the width of a pixel, about, one metre away: a lamp too far off to
/// be seen still shows as a point.
const FINE: f32 = 0.0008;
/// More of them would cost time and show nothing new.
const MOST: usize = 4000;

/// A lamp one can look into, in the model's coordinates.
pub(super) struct Flare {
    function: LampFunction,
    side: LampSide,
    /// One place, or the line it runs along from the inside out.
    points: Vec<V3>,
    /// The way it looks, and the way it throws its light.
    dir: V3,
    thrown: V3,
    /// To be seen from every side: emergency and position lights.
    around: bool,
    node: Option<usize>,
    /// What it gives when it is on.
    light: V3,
    radius: f32,
    /// Of an emergency light: its place in the round; of an indicator: how
    /// far along the signal it is.
    place: f32,
}

/// One of them in the picture. `Glare` in glare.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct Glare {
    at: V3,
    /// Half its width, in metres.
    half: f32,
    /// In its middle.
    pub(super) light: V3,
    /// How far from there half of it is left.
    radius: f32,
}

/// The lamps of a model one can look into.
pub(super) fn flares(model: &Model) -> Vec<Flare> {
    let shine = model.lights.iter().filter(|l| l.function != LampFunction::Engine);
    let flare = |l: &LampLight| {
        let on = part(model, l)?;
        let bar = bar(&model.meshes[on.mesh].positions, l);
        let (mut points, radius) = bar.unwrap_or_else(|| (l.points.clone(), l.radius));
        if points[points.len() - 1][0].abs() < points[0][0].abs() {
            points.reverse();
        }
        Some(Flare {
            function: l.function,
            side: if points[0][0] >= 0.0 { LampSide::Left } else { LampSide::Right },
            points,
            dir: l.dir,
            thrown: thrown(l.function, l.dir, l.points[0][0]),
            around: l.function == LampFunction::Flash
                || l.function == LampFunction::Day && l.shape == LampShape::Spot,
            node: on.node,
            light: on.light,
            // A larger lamp of the same use is no stronger, only less bright.
            radius: radius.clamp(0.001, 0.04),
            place: on.place,
        })
    };
    shine.filter_map(flare).collect()
}

/// A file gives a large lamp by its middle and half its width, whatever its
/// form. The ends of one that is a bar, such as a third brake lamp, and half
/// its height.
pub(super) fn bar(lamps: &[V3], l: &LampLight) -> Option<(Vec<V3>, f32)> {
    let [at] = l.points[..] else { return None };
    if l.radius < 0.03 {
        return None;
    }
    let its = lamps.iter().map(|p| math::sub(*p, at)).filter(|p| length(*p) < 1.5 * l.radius);
    let its: Vec<V3> = its.collect();
    let corner = its.iter().copied().max_by(|a, b| length(*a).total_cmp(&length(*b)))?;
    // To the middle of all that lies on that side.
    let that = its.iter().filter(|p| math::dot(**p, corner) > 0.0);
    let way = math::normalize(that.fold([0.0; 3], |sum, p| math::add(sum, *p)));
    // How far its corners are along that line and beside it.
    let (mut half, mut high) = (0.0f32, 0.0f32);
    for p in its {
        let along = math::dot(p, way);
        half = half.max(along.abs());
        high = high.max(length(math::sub(p, math::scale(way, along))));
    }
    let ends = [-1.0, 1.0].map(|s| math::add(at, math::scale(way, s * (half - high))));
    (high < 0.35 * half).then(|| (ends.to_vec(), high))
}

impl Flare {
    /// What one sees of it from `eye`, when it is on: `m` is where its part
    /// stands, `spread` how much of its light goes beside it.
    fn glares(&self, shown: &Shown, m: &M4, eye: V3, spread: f32, out: &mut Vec<Glare>) {
        use LampFunction::{Beam, Flash, High, Turn};
        // How bright, and how much of a strip.
        let (much, front) = match self.function {
            Flash => (f32::from(u8::from(shown.flashes(self.place) == Some(true))), 1.0),
            // One lamp of several in a row waits until the signal is there.
            Turn if self.points.len() == 1 => match shown.runs(self.side) {
                (much, front) if front >= self.place => (much, 1.0),
                _ => (0.0, 0.0),
            },
            Turn => shown.runs(self.side),
            f => (shown.much(f, self.side), 1.0),
        };
        let most = self.light.into_iter().fold(0.0, f32::max) * much;
        if most <= 0.0 {
            return;
        }
        let line: Vec<V3> = self.points.iter().map(|p| math::point(m, *p)).collect();
        let to = math::sub(eye, line[line.len() / 2]);
        let far = length(to).max(1e-3);
        // How much a way of the model's points at the eye.
        let faces = |way: V3| {
            let way = math::sub(math::point(m, way), math::point(m, [0.0; 3]));
            (math::dot(math::normalize(way), to) / far).max(0.0)
        };
        // Seen from its side a lamp fades. A beam dazzles who stands in it,
        // the dipped one much less.
        let wide = (faces(self.dir) / 0.35).min(1.0).powi(2);
        let seen = match self.function {
            _ if self.around => 1.0,
            Beam => 0.3 * wide + 3.0 * faces(self.thrown).powi(60),
            High => 0.3 * wide + 30.0 * faces(self.thrown).powi(60),
            _ => wide,
        };
        // A strip is as many lamps in a row as run into one another.
        let long: Vec<f32> = line.windows(2).map(|w| length(math::sub(w[1], w[0]))).collect();
        let all: f32 = long.iter().sum();
        let n = (all / (2.0 * self.radius.max(far * FINE))).ceil().clamp(1.0, 64.0);
        let piece = all / n;
        let shines =
            if all > 0.0 { 2.0 * self.radius * piece } else { PI * self.radius * self.radius };
        let own = self.radius.max(piece / 1.5);
        let radius = own.max(far * FINE);
        let bright = spread * most * seen * shines / (PI * own * radius);
        if bright <= LEAST {
            return;
        }
        let half = (radius * (bright / LEAST).sqrt()).min(0.5 + 0.05 * far).max(radius);
        let light = tint(self.light).map(|c| c * bright);
        for k in 0..n as usize {
            let t = (k as f32 + 0.5) / n;
            if t > front {
                break;
            }
            out.push(Glare { at: along(&line, &long, t * all), half, light, radius });
        }
    }
}

fn length(v: V3) -> f32 {
    math::dot(v, v).sqrt()
}

/// The place so many metres along a line whose pieces are `long`.
fn along(line: &[V3], long: &[f32], mut way: f32) -> V3 {
    for (ends, l) in line.windows(2).zip(long) {
        if way <= *l && *l > 0.0 {
            return math::add(ends[0], math::scale(math::sub(ends[1], ends[0]), way / l));
        }
        way -= l;
    }
    line[line.len() - 1]
}

impl GameRenderer {
    /// The glare of all lamps that shine towards the camera, the nearest
    /// vehicles first. `dark` is what `lamps::darkness` gives.
    pub(super) fn glares(&mut self, world: &World, eye: V3, ahead: V3, dark: f32) -> Vec<Glare> {
        let mut out = Vec::new();
        if world.query::<Lamps>().next().is_none() {
            return out;
        }
        for Lit { e, m, shown, file } in lit(world, eye) {
            if shown.glare <= 0.0 {
                continue;
            }
            let shown = shown.in_light(dark);
            let spread = shown.glare * (SPREAD[0] + (SPREAD[1] - SPREAD[0]) * dark);
            // A street full of cars is never read whole while it is drawn.
            let Some(file) = self.lamps_of(&file) else { continue };
            let Some(Some(model)) = self.models.get(&*file) else { continue };
            let moved = model.moved(world, e);
            for flare in &model.flares {
                let by = flare.node.and_then(|n| *moved.get(n)?);
                let m = by.map_or(m, |by| math::mul(&m, &by));
                // Behind the camera.
                if math::dot(math::sub(math::point(&m, flare.points[0]), eye), ahead) < -2.0 {
                    continue;
                }
                flare.glares(&shown, &m, eye, spread, &mut out);
            }
            if out.len() >= MOST {
                break;
            }
        }
        out
    }
}

/// What draws them.
pub(super) struct Glares {
    pub pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
}

impl Glares {
    /// `view` is the layout of the camera's matrix.
    pub fn new(device: &wgpu::Device, view: &wgpu::BindGroupLayout) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glare"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Depth,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: true,
                },
                count: None,
            }],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("glare"),
            source: wgpu::ShaderSource::Wgsl(include_str!("glare.wgsl").into()),
        });
        let layouts = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("glare"),
            bind_group_layouts: &[Some(view), Some(&layout)],
            immediate_size: 0,
        });
        let add = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("glare"),
            layout: Some(&layouts),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_glare"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<Glare>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_glare"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: COLOR,
                    blend: Some(wgpu::BlendState { color: add, alpha: add }),
                    write_mask: wgpu::ColorWrites::COLOR,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
            multiview_mask: None,
            cache: None,
        });
        Self { pipeline, layout }
    }

    /// The depths of a picture, to read.
    pub fn depths(&self, device: &wgpu::Device, depth: &wgpu::TextureView) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glare"),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(depth),
            }],
        })
    }
}
