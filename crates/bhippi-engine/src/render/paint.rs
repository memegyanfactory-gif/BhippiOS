//! Car paint, lacquer and wear in the game's picture (engine plan G3.48b,
//! docs/vehicles/SHADING.md). Only materials that ask for it are drawn with
//! `paint.wgsl`, by pipelines made when the first of them shows; all others
//! are drawn as ever, with `plain.wgsl` in its place.
use std::sync::OnceLock;

use bhippi_formats::{Model, Surface};

use super::studio::Layouts;
use super::views::Bounds;
use super::{COLOR, DEPTH, SAMPLES, SkinVertex, V3, Vertex, math, screen};

/// How a mesh is drawn: moved by its bones, and with tiles that lie by UVs
/// of their own (`bhippi_formats::Material::tiled`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Kind {
    pub skinned: bool,
    pub tiled: bool,
}

impl Kind {
    pub const ALL: [Self; 4] = [
        Self { skinned: false, tiled: false },
        Self { skinned: true, tiled: false },
        Self { skinned: false, tiled: true },
        Self { skinned: true, tiled: true },
    ];

    pub fn number(self) -> usize {
        usize::from(self.skinned) + 2 * usize::from(self.tiled)
    }

    /// The entry point for its vertices.
    pub fn entry(self) -> &'static str {
        ["vs_mesh", "vs_skinned", "vs_tiled", "vs_tiled_skinned"][self.number()]
    }

    /// The buffers those come from: its vertices, their bones, its tiles.
    pub fn buffers(self) -> Vec<Option<wgpu::VertexBufferLayout<'static>>> {
        const MESH: [wgpu::VertexAttribute; 3] =
            wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2];
        const SKIN: [wgpu::VertexAttribute; 2] =
            wgpu::vertex_attr_array![3 => Uint16x4, 4 => Float32x4];
        const TILE: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![5 => Float32x2];
        let from = |size: usize, attributes| {
            let step_mode = wgpu::VertexStepMode::Vertex;
            Some(wgpu::VertexBufferLayout { array_stride: size as u64, step_mode, attributes })
        };
        let mut all = vec![from(size_of::<Vertex>(), &MESH[..])];
        all.extend(self.skinned.then(|| from(size_of::<SkinVertex>(), &SKIN)));
        all.extend(self.tiled.then(|| from(size_of::<[f32; 2]>(), &TILE)));
        all
    }
}

/// The game's shader with what follows it.
pub(super) fn game_source(painted: bool, tiled: bool, more: &str) -> String {
    let paint = if painted { include_str!("paint.wgsl") } else { include_str!("plain.wgsl") };
    let tiles = if tiled { include_str!("tiled.wgsl") } else { include_str!("untiled.wgsl") };
    let game = include_str!("game.wgsl");
    [game, tiles, include_str!("dents.wgsl"), screen::UNCURVE, paint, more].concat()
}

/// The shader of shadows.
pub(super) fn depth_source() -> String {
    [include_str!("depth.wgsl"), include_str!("dents.wgsl")].concat()
}

/// Bits of `ObjectU::worn[2]`, as dents.wgsl has them.
pub(super) const HAS_MAP: u32 = 1;
pub(super) const HAS_DENTS: u32 = 2;
pub(super) const TURNS: u32 = 4;
const HAS_GUIDE: u32 = 8;
pub(super) const IS_COPY: u32 = 16;

/// `ObjectU::lamp[3]`, read by `shining` in paint.wgsl: of what is no lamp,
/// of a lamp of which nothing flashes, and before the round of one that does.
/// Between them lies up to where a signal is lit.
pub(super) const NO_LAMP: f32 = -2.0;
pub(super) const NO_SIGNAL: f32 = -1.0;
pub(super) const ROUND: f32 = 4.0;

/// What a material has beyond a plain one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Finish {
    /// Lacquer and its roughness, flakes and the size of one.
    pub coat: [f32; 4],
    pub surface: Surface,
    wear_uv: f32,
    /// How much of the light the lacquer mirrors head on.
    mirrors: f32,
    /// Its occlusion map says where wear goes first.
    guide: bool,
    /// The paint that `mesh.paint` gives another colour ([`main_paint`]).
    main: bool,
    /// What its colour picture shows of clean paint, if it says so.
    clean: Option<V3>,
}

impl Finish {
    /// None for a plain material: it is drawn as ever. Tiles only lie right
    /// in the pipelines here, so one with them never is.
    pub fn of(m: &bhippi_formats::Material) -> Option<Self> {
        let plain = m.clearcoat <= 0.0 && m.flakes <= 0.0 && m.surface == Surface::None;
        if plain && m.lamp.is_none() && !m.tiled {
            return None;
        }
        let ior = m.ior.max(1.0);
        Some(Self {
            coat: [m.clearcoat, m.clearcoat_roughness, m.flakes, m.flake_size],
            surface: m.surface,
            wear_uv: m.wear_uv,
            mirrors: ((ior - 1.0) / (ior + 1.0)).powi(2),
            guide: m.surface != Surface::None && m.occlusion_texture.is_some(),
            main: false,
            clean: m.paint.filter(|_| m.base_color_texture.is_some()),
        })
    }

    /// Those of all materials of a model.
    pub fn all(model: &Model) -> Vec<Option<Self>> {
        let mut all: Vec<_> = model.materials.iter().map(Self::of).collect();
        for (finish, main) in all.iter_mut().zip(main_paint(model)) {
            finish.iter_mut().for_each(|f| f.main = main);
        }
        all
    }

    /// With this colour on it (linear): the material's own and
    /// `ObjectU::clean`; none when it is not the main paint.
    pub fn repainted(&self, colour: V3) -> Option<(V3, [f32; 4])> {
        let clean = self.clean.map_or([0.0; 4], |[r, g, b]| [r, g, b, 1.0]);
        self.main.then_some((colour, clean))
    }

    /// Its UVs times this are its place in the wear map.
    pub fn wear_uv(&self) -> f32 {
        self.wear_uv
    }

    /// It takes mud, dust and the rest.
    pub fn wears(&self) -> bool {
        self.surface != Surface::None
    }

    /// Lacquer smooth enough to look into the picture for.
    pub fn mirrors_below(&self, limit: f32) -> bool {
        self.coat[0] > 0.0 && self.coat[1] < limit
    }

    /// `ObjectU::worn`. `has` are the bits above.
    pub fn worn(&self, has: u32) -> [f32; 4] {
        let has = has | if self.guide { HAS_GUIDE } else { 0 };
        [self.wear_uv, f32::from(self.surface.number()), has as f32, self.mirrors]
    }
}

/// Which materials are what a vehicle is painted with: of all paint there is
/// the one with the largest area, as often as its colour is there. A second
/// colour, a roof or the mirrors, say, keeps its own.
pub(super) fn main_paint(model: &Model) -> Vec<bool> {
    let paints = |i: usize| model.materials.get(i).is_some_and(|m| m.surface == Surface::Paint);
    let mut area = vec![0.0f32; model.materials.len()];
    for mesh in &model.meshes {
        let Some(i) = mesh.material.filter(|i| paints(*i)) else { continue };
        for t in mesh.indices.as_chunks::<3>().0 {
            let [a, b, c] = t.map(|i| mesh.positions.get(i as usize).copied().unwrap_or_default());
            let over = math::cross(math::sub(b, a), math::sub(c, a));
            area[i] += 0.5 * math::dot(over, over).sqrt();
        }
    }
    let largest =
        (0..area.len()).filter(|i| paints(*i)).max_by(|a, b| area[*a].total_cmp(&area[*b]));
    let colour = |i: usize| {
        let m = &model.materials[i];
        let [r, g, b, _] = m.base_color;
        let clean = m.paint.unwrap_or([1.0; 3]);
        [r * clean[0], g * clean[1], b * clean[2]]
    };
    let own = largest.map(colour);
    let same = |i: usize, own: V3| math::sub(colour(i), own).iter().all(|d| d.abs() < 2e-3);
    (0..area.len()).map(|i| paints(i) && own.is_some_and(|own| same(i, own))).collect()
}

/// Paint in another colour (`new`, linear) where the colour picture has
/// `seen`: `coloured` in paint.wgsl.
pub(super) fn anew(new: V3, seen: V3, clean: V3, on: Option<f32>) -> V3 {
    let ease = |from: f32, to: f32, v: f32| {
        let t = ((v - from) / (to - from)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let was = clean.map(|v| v.max(0.002));
    let least = (0..3).map(|c| seen[c] / was[c]).fold(f32::MAX, f32::min);
    let shows = least.min(on.map_or(1.2, |on| 1.15 * (1.0 - on)));
    let rest: V3 = std::array::from_fn(|c| (seen[c] - shows * was[c]).max(0.0));
    let (under, over) = match on {
        Some(on) => (1.0, ease(0.0, 0.3, on)),
        None => {
            let hides = (math::dot(rest, [0.3, 0.6, 0.1]) * 6.0).clamp(0.0, 1.0);
            (1.0 - hides * ease(1.2, 2.5, least), 1.0)
        }
    };
    std::array::from_fn(|c| new[c] * shows * under + rest[c] * over)
}

/// `ObjectU::core`: the core dents push towards, and the levels of wear
/// (mud, dust, scratches, water). A box as far inside `bounds` everywhere as
/// its least side goes: for a car a flat sheet, half as high as it is.
pub(super) fn core([lo, hi]: Bounds, levels: [f32; 4]) -> [u32; 4] {
    let half: [f32; 3] = std::array::from_fn(|i| (hi[i] - lo[i]) * 0.5);
    let least = half.into_iter().fold(f32::MAX, f32::min);
    let bits = |v: f32| u32::from(half::f16::from_f32(v).to_bits());
    let pair = |a: f32, b: f32| bits(a) | bits(b) << 16;
    let middle: [f32; 3] = std::array::from_fn(|i| (hi[i] + lo[i]) * 0.5);
    let reach = half.map(|v| v - least);
    [
        pair(middle[0], middle[1]),
        pair(middle[2], reach[0]),
        pair(reach[1], reach[2]),
        u32::from_le_bytes(levels.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)),
    ]
}

/// The pipelines for painted and worn meshes.
pub(super) struct PaintPipelines {
    pub mesh: wgpu::RenderPipeline,
    pub blend: wgpu::RenderPipeline,
    pub cut: wgpu::RenderPipeline,
    /// The shadow of one with dents.
    pub dented: wgpu::RenderPipeline,
}

/// For each kind of mesh, made when the first of it shows.
#[derive(Default)]
pub(super) struct Painted([Option<PaintPipelines>; 4]);

impl Painted {
    pub fn ready(&mut self, device: &wgpu::Device, layouts: &Layouts, kind: Kind) {
        self.0[kind.number()].get_or_insert_with(|| PaintPipelines::new(device, layouts, kind));
    }

    pub fn of(&self, kind: Kind) -> Option<&PaintPipelines> {
        self.0[kind.number()].as_ref()
    }
}

impl PaintPipelines {
    fn new(device: &wgpu::Device, layouts: &Layouts, kind: Kind) -> Self {
        let shader = |label, src: String| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(src.into()),
            })
        };
        let game = shader("painted", game_source(true, kind.tiled, ""));
        let depth = shader("dented depth", depth_source());
        let buffers = kind.buffers();
        // Dents lie by the first UVs, as all wear does.
        let untiled = Kind { tiled: false, ..kind };
        let picture = |fs: &str, cull_mode, write, blend| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("painted mesh"),
                layout: Some(&layouts.mesh),
                vertex: wgpu::VertexState {
                    module: &game,
                    entry_point: Some(kind.entry()),
                    buffers: &buffers,
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &game,
                    entry_point: Some(fs),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: COLOR,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState { cull_mode, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(write),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
                multiview_mask: None,
                cache: None,
            })
        };
        Self {
            mesh: picture("fs_mesh", Some(wgpu::Face::Back), true, None),
            blend: picture("fs_mesh", None, false, Some(wgpu::BlendState::ALPHA_BLENDING)),
            cut: picture("fs_cut", None, true, None),
            dented: device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("dented shadow"),
                layout: Some(&layouts.cut),
                vertex: wgpu::VertexState {
                    module: &depth,
                    entry_point: Some(if kind.skinned { "vs_dented_skinned" } else { "vs_dented" }),
                    buffers: &untiled.buffers(),
                    compilation_options: Default::default(),
                },
                fragment: None,
                primitive: Default::default(),
                depth_stencil: Some(super::shadow_depth()),
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            }),
        }
    }
}

// ---- the detail picture ---------------------------------------------------

/// Its side in texels, for half a metre. `TILE_TEXELS` in paint.wgsl.
pub(super) const DETAIL: usize = 512;

/// Where wear goes first within a hand's breadth: red mud clumps, green fine
/// grain, blue scratches, alpha drops. One picture for all things, made by
/// code; it tiles. For red the share of the picture above any value is one
/// less that value, so that "as muddy as 0.3" covers three tenths.
pub(super) fn detail() -> &'static [u8] {
    static MADE: OnceLock<Vec<u8>> = OnceLock::new();
    MADE.get_or_init(|| {
        let mut random = Random(0x2545_f491_4f6c_dd1d);
        let mut clumps = vec![0.0; DETAIL * DETAIL];
        for (cells, much) in [(7, 0.55), (15, 0.3), (31, 0.16), (64, 0.08), (128, 0.05)] {
            add_noise(&mut clumps, cells, much, &mut random);
        }
        // Lumps: round where they are thickest.
        for (cells, much) in [(11, 0.8), (26, 0.42), (60, 0.18)] {
            add_lumps(&mut clumps, cells, much, &mut random);
        }
        spread_evenly(&mut clumps);

        let mut grain = vec![0.0; DETAIL * DETAIL];
        for (cells, much) in [(20, 0.25), (71, 0.4), (170, 0.45), (256, 0.4)] {
            add_noise(&mut grain, cells, much, &mut random);
        }
        spread_evenly(&mut grain);

        let (scratches, drops) = (scratches(&mut random), drops(&mut random));
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        (0..DETAIL * DETAIL)
            .flat_map(|i| [clumps[i], grain[i], scratches[i], drops[i]].map(byte))
            .collect()
    })
}

struct Random(u64);

impl Random {
    /// 0 to 1.
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }

    fn between(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.next()
    }
}

/// Smooth noise with so many cells a side, from -`much` to `much`.
fn add_noise(to: &mut [f32], cells: usize, much: f32, random: &mut Random) {
    add_streaks(to, [cells; 2], much, random);
}

/// The same with cells longer one way: so many across and down.
fn add_streaks(to: &mut [f32], [wide, high]: [usize; 2], much: f32, random: &mut Random) {
    let grid: Vec<f32> = (0..wide * high).map(|_| random.between(-much, much)).collect();
    // Which cells a texel lies between, and where.
    let steps = |cells: usize| -> Vec<(usize, usize, f32)> {
        let step = |i: usize| {
            let at = (i as f32 + 0.5) * cells as f32 / DETAIL as f32;
            let t = at.fract();
            (at as usize % cells, (at as usize + 1) % cells, t * t * (3.0 - 2.0 * t))
        };
        (0..DETAIL).map(step).collect()
    };
    let (columns, rows) = (steps(wide), steps(high));
    for (row, &(y0, y1, ty)) in to.as_chunks_mut::<DETAIL>().0.iter_mut().zip(&rows) {
        for (v, &(x0, x1, tx)) in row.iter_mut().zip(&columns) {
            let across = |y: usize| {
                let (a, b) = (grid[y * wide + x0], grid[y * wide + x1]);
                a + (b - a) * tx
            };
            let (a, b) = (across(y0), across(y1));
            *v += a + (b - a) * ty;
        }
    }
}

/// Round lumps, one in each cell, as high as `much` in the middle.
fn add_lumps(to: &mut [f32], cells: usize, much: f32, random: &mut Random) {
    let middles: Vec<[f32; 3]> = (0..cells * cells)
        .map(|_| [random.between(0.1, 0.9), random.between(0.1, 0.9), random.between(0.45, 1.0)])
        .collect();
    let size = cells as f32 / DETAIL as f32;
    for (i, v) in to.iter_mut().enumerate() {
        let at = [(i % DETAIL) as f32 * size, (i / DETAIL) as f32 * size];
        let [cx, cy] = at.map(|v| v as usize);
        let mut most = 0.0f32;
        for (dx, dy) in (0..9).map(|k| (k % 3, k / 3)) {
            let (x, y) = (cx + dx + cells - 1, cy + dy + cells - 1);
            let [mx, my, high] = middles[y % cells * cells + x % cells];
            let gap = [(cx + dx) as f32 - 1.0 + mx - at[0], (cy + dy) as f32 - 1.0 + my - at[1]];
            let far = (gap[0] * gap[0] + gap[1] * gap[1]) / (high * high);
            most = most.max(high * (1.0 - far));
        }
        *v += much * most.max(0.0);
    }
}

/// Makes every value as frequent as any other, from 0 to 1, in the same order.
fn spread_evenly(values: &mut [f32]) {
    let mut order: Vec<u32> = (0..values.len() as u32).collect();
    order.sort_unstable_by(|a, b| values[*a as usize].total_cmp(&values[*b as usize]));
    let most = (values.len() - 1) as f32;
    for (rank, i) in order.into_iter().enumerate() {
        values[i as usize] = rank as f32 / most;
    }
}

/// Puts the higher of what is there and `value` around a place, round the
/// edges of the picture. `value` is given how far off in texels.
fn dab(to: &mut [f32], at: [f32; 2], reach: f32, value: impl Fn(f32, f32) -> f32) {
    let side = DETAIL as i32;
    let around = |v: f32| (v - reach).floor() as i32..=(v + reach).ceil() as i32;
    for y in around(at[1]) {
        for x in around(at[0]) {
            let i = (y.rem_euclid(side) * side + x.rem_euclid(side)) as usize;
            to[i] = to[i].max(value(x as f32 - at[0], y as f32 - at[1]));
        }
    }
}

/// Fine lines most of which run along the thing, and small chips. A value
/// says how soon a place is scratched: 1 with the first touch.
fn scratches(random: &mut Random) -> Vec<f32> {
    let mut out = vec![0.0; DETAIL * DETAIL];
    // Rubbed all over, last of all.
    add_streaks(&mut out, [18, 256], 0.12, random);
    add_streaks(&mut out, [60, 170], 0.06, random);
    out.iter_mut().for_each(|v| *v += 0.18);
    for i in 0..1150 {
        let turn = random.between(-1.0, 1.0);
        let other = i % 5 == 0;
        let mut angle = turn * if other { std::f32::consts::FRAC_PI_2 } else { 0.2 };
        // Few long deep ones, many short light ones.
        let depth = random.next();
        let most = if other { 45.0 } else { 190.0 };
        let long = 6.0 + most * random.next().powi(3) + 40.0 * depth * depth;
        let wide = random.between(0.4, 0.75) + 0.45 * depth * depth;
        let mut at = [random.between(0.0, 512.0), random.between(0.0, 512.0)];
        let value = 0.3 + 0.7 * depth;
        let steps = (long * 2.0) as usize;
        // None is quite straight.
        let bend = random.between(-0.35, 0.35) / steps as f32;
        for k in 0..=steps {
            let t = k as f32 / steps as f32;
            angle += bend;
            at = [at[0] + angle.cos() * 0.5, at[1] + angle.sin() * 0.5];
            let ends = (4.0 * t * (1.0 - t)).sqrt().min(0.75) / 0.75;
            dab(&mut out, at, 2.0, |x, y| {
                value * ends * (wide + 0.5 - (x * x + y * y).sqrt()).clamp(0.0, 1.0)
            });
        }
    }
    for _ in 0..260 {
        let size = 0.8 + 3.0 * random.next().powi(4);
        let value = random.between(0.4, 1.0);
        let at = [random.between(0.0, 512.0), random.between(0.0, 512.0)];
        let long = random.between(0.6, 1.0);
        dab(&mut out, at, size + 1.0, |x, y| {
            value * (size + 0.5 - (x * x + y * y / (long * long)).sqrt()).clamp(0.0, 1.0)
        });
    }
    out
}

/// Drops of water as small domes, some of them running down. The higher one
/// is, the less water it takes to show.
fn drops(random: &mut Random) -> Vec<f32> {
    let mut out = vec![0.0; DETAIL * DETAIL];
    for i in 0..1700 {
        let at = [random.between(0.0, 512.0), random.between(0.0, 512.0)];
        let size = 1.6 + 7.0 * random.next().powi(4) + 2.0 * random.next();
        let high = random.between(0.3, 1.0);
        // Down is +y: a drop with a tail above it.
        let tail = if i % 9 == 0 { random.between(3.0, 9.0) } else { 1.0 };
        dab(&mut out, at, size * tail, |x, y| {
            let y = if y < 0.0 { y / tail } else { y };
            let slim = if y < 0.0 && tail > 1.0 { 1.6 } else { 1.0 };
            let far = (x * x * slim * slim + y * y) / (size * size);
            high * (1.0 - far).max(0.0).sqrt()
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(c: usize) -> Vec<f32> {
        detail().as_chunks::<4>().0.iter().map(|t| f32::from(t[c]) / 255.0).collect()
    }

    #[test]
    fn the_detail_picture_tiles() {
        let at = |v: &[f32], x: usize, y: usize| v[y * DETAIL + x];
        for c in 0..4 {
            let v = channel(c);
            // How much neighbours differ on average: across the seam no more
            // than elsewhere.
            let across = |x: usize| {
                let next = (x + 1) % DETAIL;
                (0..DETAIL).map(|y| (at(&v, x, y) - at(&v, next, y)).abs()).sum::<f32>()
            };
            let down = |y: usize| {
                let next = (y + 1) % DETAIL;
                (0..DETAIL).map(|x| (at(&v, x, y) - at(&v, x, next)).abs()).sum::<f32>()
            };
            let inside = |f: &dyn Fn(usize) -> f32| (0..DETAIL - 1).map(f).fold(0.0f32, f32::max);
            for (seam, most) in
                [(across(DETAIL - 1), inside(&across)), (down(DETAIL - 1), inside(&down))]
            {
                assert!(seam <= most * 1.05, "channel {c}: {seam} at the seam, {most} inside");
            }
        }
    }

    #[test]
    fn a_level_of_mud_covers_that_share() {
        let (clumps, scratches, drops) = (channel(0), channel(2), channel(3));
        let above =
            |v: &[f32], from: f32| v.iter().filter(|x| **x > from).count() as f32 / v.len() as f32;
        for much in [0.1, 0.5, 0.9] {
            assert!((above(&clumps, 1.0 - much) - much).abs() < 0.01);
        }
        // The first drops are few, and even a wet car is not all drops.
        assert!((0.002..0.05).contains(&above(&drops, 0.85)), "{}", above(&drops, 0.85));
        assert!((0.15..0.6).contains(&above(&drops, 0.28)), "{}", above(&drops, 0.28));
        // `scratched` in paint.wgsl says the same without the picture.
        for deep in [0.0f32, 0.15, 0.3, 0.5, 0.65, 0.8, 1.0] {
            let t = ((deep - 0.64) / 0.32).clamp(0.0, 1.0);
            let said = 0.36 * deep + 0.64 * t * t * (3.0 - 2.0 * t);
            let there = above(&scratches, 1.0 - deep);
            assert!((said - there).abs() < 0.08, "{deep}: {there} of it, not {said}");
        }
    }

    #[test]
    fn dents_push_towards_a_core_inside() {
        let car = [[-1.0, 0.0, -2.5], [1.0, 1.5, 2.5]];
        let [a, b, c, levels] = core(car, [0.0, 1.0, 0.5, 2.0]);
        let half = |v: u32| half::f16::from_bits(v as u16).to_f32();
        assert_eq!([half(a), half(a >> 16), half(b)], [0.0, 0.75, 0.0], "its middle");
        assert_eq!([half(b >> 16), half(c), half(c >> 16)], [0.25, 0.0, 1.75], "how far it goes");
        assert_eq!(levels.to_le_bytes(), [0, 255, 128, 255]);
    }

    #[test]
    fn plain_materials_have_no_finish() {
        let plain = bhippi_formats::Material::default();
        assert_eq!(Finish::of(&plain), None);
        let glass = bhippi_formats::Material { surface: Surface::Glass, ..Default::default() };
        let finish = Finish::of(&glass).unwrap();
        assert!(finish.wears() && !finish.mirrors_below(0.5));
        let coated = bhippi_formats::Material { clearcoat: 1.0, ior: 1.5, ..Default::default() };
        let finish = Finish::of(&coated).unwrap();
        assert!(!finish.wears() && finish.mirrors_below(0.24));
        assert!((finish.worn(HAS_MAP)[3] - 0.04).abs() < 1e-6);
    }
}
