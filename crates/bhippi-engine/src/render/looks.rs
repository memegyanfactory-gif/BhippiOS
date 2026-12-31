//! Materials of the library (`bhippi_material`) on parts of models: what the
//! component `looks` (`crate::looks`) asks for. The graphics card paints each
//! layer of a material once into a tile, as the library's page does
//! (docs/vehicles/viewer/matgl.js), and `looks.wgsl` lays them on from three
//! sides in their true size. Parts with the same material share its tiles. A
//! scene without that component makes none of this.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bhippi_material::{Library, Onto, ROWS, Tile, Told, photo, told};
use wgpu::util::DeviceExt as _;

use super::gather::{Draw, Group, Scene};
use super::geometry::PartKey;
use super::maker::Maker;
use super::paint::{Finish, IS_COPY};
use super::screen::{UNCURVE, sampler_entry, shine_limit, texture_entry};
use super::views::{Bounds, Eye};
use super::{COLOR, DEPTH, GameRenderer, M4, ObjectU, SAMPLES, SkinVertex, V3, Vertex, math};
use crate::looks::{Laid, pictures_of};

/// What a surface paints into (`bhippi_material::glsl`).
const ROOMS: [wgpu::TextureFormat; 3] = [
    wgpu::TextureFormat::Rgba16Float,
    wgpu::TextureFormat::Rgba32Float,
    wgpu::TextureFormat::Rgba16Float,
];
/// What a tile is kept in: colour and how open it is; slopes, height and
/// roughness; metal, what is there, glow and shine.
const KEPT: [wgpu::TextureFormat; 3] = [
    wgpu::TextureFormat::Rgba8UnormSrgb,
    wgpu::TextureFormat::Rgba16Float,
    wgpu::TextureFormat::Rgba8Unorm,
];
/// Bytes a pixel takes in the one and in the other.
const ROOM_PIXEL: u64 = 32;
const KEPT_PIXEL: u64 = 16;
/// The least and the most pixels a side of a tile has.
const SIDES: [u32; 2] = [512, 2048];
/// Video memory for all the tiles of a scene.
const ROOM: u64 = 384 << 20;
/// A side of the noise that masks are made of, in pixels.
const NOISE: u32 = 1024;
/// How rough a tile is is looked up in a copy with so many pixels a side.
const LEAST: u32 = 16;

/// The shader of parts with such a material; `screen`: of those that look
/// into the picture.
pub(super) fn source(screen: bool) -> String {
    let game = include_str!("game.wgsl");
    let mut all = [game, include_str!("dents.wgsl"), UNCURVE, include_str!("looks.wgsl")].concat();
    if screen {
        all.push_str(include_str!("screen.wgsl"));
        all.push_str(include_str!("looks_screen.wgsl"));
    }
    all
}

fn wgsl(device: &wgpu::Device, label: &str, source: String) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    })
}

fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn groups(
    device: &wgpu::Device,
    label: &str,
    entries: &[wgpu::BindGroupLayoutEntry],
) -> wgpu::BindGroupLayout {
    let label = Some(label);
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label, entries })
}

fn seen(binding: u32, view: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(view) }
}

fn sampled(binding: u32, sampler: &wgpu::Sampler) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::Sampler(sampler) }
}

// ---- painting tiles --------------------------------------------------------

/// Paints tiles. Every surface is a program of its own, made when the first
/// tile of it is painted.
pub(super) struct Painter {
    device: wgpu::Device,
    queue: wgpu::Queue,
    /// Photographs are looked for here first.
    project: PathBuf,
    pub library: &'static Library,
    /// looks_tile.wgsl.
    code: wgpu::ShaderModule,
    /// What a surface is told, without and with a photograph.
    told: wgpu::BindGroupLayout,
    photo: wgpu::BindGroupLayout,
    /// The three pictures that a tile or a smaller copy is made of.
    three: wgpu::BindGroupLayout,
    surfaces: HashMap<String, wgpu::RenderPipeline>,
    finish: wgpu::RenderPipeline,
    smaller: wgpu::RenderPipeline,
    linear: wgpu::Sampler,
}

/// The tiles of all layers of a material, one behind the other.
pub(super) struct Set {
    tiles: Vec<Tile>,
    pub side: u32,
    /// The side that was asked for. The card may not have had room for it.
    asked: u32,
    pub pictures: [wgpu::Texture; 3],
    /// The least roughness of each.
    least: Vec<f32>,
    /// Tells it from every other one.
    stamp: u64,
}

/// A program that paints a whole picture.
fn full(
    device: &wgpu::Device,
    label: &str,
    layout: &wgpu::BindGroupLayout,
    vertex: &wgpu::ShaderModule,
    (module, entry): (&wgpu::ShaderModule, &str),
    formats: &[wgpu::TextureFormat],
) -> wgpu::RenderPipeline {
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    let targets: Vec<_> = formats.iter().map(|f| Some((*f).into())).collect();
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: vertex,
            entry_point: Some("vs_whole"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(entry),
            targets: &targets,
            compilation_options: Default::default(),
        }),
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn draw_whole(
    encoder: &mut wgpu::CommandEncoder,
    label: &str,
    pipeline: &wgpu::RenderPipeline,
    group: &wgpu::BindGroup,
    onto: &[wgpu::TextureView],
) {
    let attach = |view| {
        Some(wgpu::RenderPassColorAttachment {
            view,
            resolve_target: None,
            depth_slice: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })
    };
    let color_attachments: Vec<_> = onto.iter().map(attach).collect();
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &color_attachments,
        ..Default::default()
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, group, &[]);
    pass.draw(0..3, 0..1);
}

/// One layer and one of the sizes of a picture.
fn slice(texture: &wgpu::Texture, layer: u32, level: u32) -> wgpu::TextureView {
    texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2),
        base_mip_level: level,
        mip_level_count: Some(1),
        base_array_layer: layer,
        array_layer_count: Some(1),
        ..Default::default()
    })
}

impl Painter {
    pub fn new(
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        linear: &wgpu::Sampler,
        project: &Path,
    ) -> Self {
        use wgpu::{TextureSampleType as Sample, TextureViewDimension::D2};
        let code = wgsl(device, "material tiles", include_str!("looks_tile.wgsl").into());
        let exact =
            |binding| texture_entry(binding, Sample::Float { filterable: false }, D2, false);
        let smooth =
            |binding| texture_entry(binding, Sample::Float { filterable: true }, D2, false);
        let three =
            groups(device, "material tile", &[uniform_entry(0), exact(1), exact(2), exact(3)]);
        let made =
            |entry, formats: &[_]| full(device, entry, &three, &code, (&code, entry), formats);
        Self {
            finish: made("fs_finish", &KEPT),
            smaller: made("fs_smaller", &KEPT),
            told: groups(device, "material surface", &[uniform_entry(0)]),
            photo: groups(
                device,
                "material surface from a photograph",
                &[uniform_entry(0), smooth(1), smooth(2), smooth(3), sampler_entry(4)],
            ),
            three,
            code,
            surfaces: HashMap::new(),
            library: Library::built_in(),
            linear: linear.clone(),
            project: project.to_path_buf(),
            device: device.clone(),
            queue: queue.clone(),
        }
    }

    /// The program of a surface, written in GLSL.
    fn program(
        &self,
        label: &str,
        source: &str,
        layout: &wgpu::BindGroupLayout,
        formats: &[wgpu::TextureFormat],
    ) -> Result<wgpu::RenderPipeline, String> {
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(label),
            source: wgpu::ShaderSource::Glsl {
                shader: source.into(),
                stage: wgpu::naga::ShaderStage::Fragment,
                defines: &[],
            },
        });
        let made = full(&self.device, label, layout, &self.code, (&module, "main"), formats);
        match pollster::block_on(scope.pop()) {
            Some(e) => Err(format!("{label}: {e}")),
            None => Ok(made),
        }
    }

    fn surface(&mut self, id: &str) -> Result<wgpu::RenderPipeline, String> {
        if let Some(made) = self.surfaces.get(id) {
            return Ok(made.clone());
        }
        let from_photo = self.library.surface(id)?.picture.is_some();
        let layout = if from_photo { &self.photo } else { &self.told };
        let made = self.program(id, &self.library.paint(id)?, layout, &ROOMS)?;
        self.surfaces.insert(id.to_string(), made.clone());
        Ok(made)
    }

    fn texture(
        &self,
        label: &str,
        [side, layers, levels]: [u32; 3],
        format: wgpu::TextureFormat,
    ) -> wgpu::Texture {
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: layers },
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
    }

    fn uniform(&self, numbers: &[f32]) -> wgpu::Buffer {
        self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("material"),
            contents: bytemuck::cast_slice(numbers),
            usage: wgpu::BufferUsages::UNIFORM,
        })
    }

    /// What a surface is told: its settings, its colours, the size that it
    /// was made for and that of a pixel.
    fn tell(&self, tile: &Tile, side: u32) -> Result<wgpu::BindGroup, String> {
        let mut numbers = tile.set.to_vec();
        numbers.extend(tile.colors.as_flattened());
        numbers.extend([tile.own, 1.0 / side as f32, 0.0, 0.0]);
        let buffer = self.uniform(&numbers);
        let from = self.library.surface(&tile.surface)?.picture.as_ref();
        let pictures = from.map(|p| self.photograph(&p.name)).transpose()?;
        let mut entries =
            vec![wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }];
        if let Some(pictures) = &pictures {
            entries.extend((1..).zip(pictures).map(|(binding, view)| seen(binding, view)));
            entries.push(sampled(4, &self.linear));
        }
        Ok(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("material surface"),
            layout: if pictures.is_some() { &self.photo } else { &self.told },
            entries: &entries,
        }))
    }

    /// The three pictures of a photograph: its colours, its shape and how
    /// rough and open it is.
    fn photograph(&self, name: &str) -> Result<[wgpu::TextureView; 3], String> {
        let packed = photo(name);
        let mut views = Vec::with_capacity(3);
        for (i, at) in pictures_of(name).into_iter().enumerate() {
            let own = std::fs::read(self.project.join(&at)).ok().map(Cow::Owned);
            let file = own.or_else(|| packed.as_ref().map(|p| p[i].clone()));
            let file = file.ok_or_else(|| format!("the picture {at} is missing"))?;
            let read = image::load_from_memory(&file).map_err(|e| format!("{at}: {e}"));
            let picture = read?.to_rgba8();
            let (w, h) = picture.dimensions();
            views.push(crate::viewer::upload_mipped(
                &self.device,
                &self.queue,
                w,
                h,
                picture.as_raw(),
                i == 0,
            ));
        }
        <[_; 3]>::try_from(views).map_err(|_| format!("the photograph {name} is not whole"))
    }

    fn three(&self, numbers: [f32; 4], from: [&wgpu::TextureView; 3]) -> wgpu::BindGroup {
        let buffer = self.uniform(&numbers);
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("material tile"),
            layout: &self.three,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                seen(1, from[0]),
                seen(2, from[1]),
                seen(3, from[2]),
            ],
        })
    }

    /// The noise that masks are made of, with its smaller copies.
    fn noise(&self) -> Result<wgpu::TextureView, String> {
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let paint = self.program("material noise", &self.library.noise(), &self.told, &[format])?;
        let one = "fs_smaller_one";
        let smaller =
            full(&self.device, one, &self.three, &self.code, (&self.code, one), &[format]);
        let levels = NOISE.ilog2() + 1;
        let made = self.texture("material noise", [NOISE, 1, levels], format);
        let mut numbers = [0.0; 60];
        numbers[57] = 1.0 / NOISE as f32;
        let buffer = self.uniform(&numbers);
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("material noise"),
            layout: &self.told,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let mut last = slice(&made, 0, 0);
        draw_whole(&mut encoder, "material noise", &paint, &group, std::slice::from_ref(&last));
        for level in 1..levels {
            let next = slice(&made, 0, level);
            let group = self.three([0.0; 4], [&last; 3]);
            draw_whole(
                &mut encoder,
                "material noise",
                &smaller,
                &group,
                std::slice::from_ref(&next),
            );
            last = next;
        }
        self.queue.submit([encoder.finish()]);
        Ok(made.create_view(&Default::default()))
    }

    /// Paints the tiles of a material, `side` pixels wide.
    pub fn paint(&mut self, tiles: &[Tile], side: u32, stamp: u64) -> Result<Set, String> {
        let surfaces: Vec<_> =
            tiles.iter().map(|t| self.surface(&t.surface)).collect::<Result<_, _>>()?;
        let (layers, levels) = (tiles.len() as u32, side.ilog2() + 1);
        let pictures = KEPT.map(|f| self.texture("material tiles", [side, layers, levels], f));
        let rooms = ROOMS.map(|f| self.texture("material room", [side, 1, 1], f));
        let rooms = rooms.each_ref().map(|t| slice(t, 0, 0));
        // A small copy of how rough they are comes back.
        let small = LEAST.min(side);
        let row = 256;
        let back = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("material roughness"),
            size: u64::from(layers * small * row),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        for ((layer, tile), surface) in (0..).zip(tiles).zip(&surfaces) {
            let mut encoder = self.device.create_command_encoder(&Default::default());
            let told = self.tell(tile, side)?;
            draw_whole(&mut encoder, "material surface", surface, &told, &rooms);
            let level = |level| pictures.each_ref().map(|t| slice(t, layer, level));
            let mut last = level(0);
            let numbers = [tile.deep, tile.size, tile.shade, tile.given];
            let group = self.three(numbers, rooms.each_ref());
            draw_whole(&mut encoder, "material tile", &self.finish, &group, &last);
            for n in 1..levels {
                let next = level(n);
                let group = self.three([0.0; 4], last.each_ref());
                draw_whole(&mut encoder, "smaller material tile", &self.smaller, &group, &next);
                last = next;
            }
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &pictures[1],
                    mip_level: (side / small).ilog2(),
                    origin: wgpu::Origin3d { x: 0, y: 0, z: layer },
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &back,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: u64::from(layer * small * row),
                        bytes_per_row: Some(row),
                        rows_per_image: Some(small),
                    },
                },
                wgpu::Extent3d { width: small, height: small, depth_or_array_layers: 1 },
            );
            self.queue.submit([encoder.finish()]);
        }
        back.map_async(wgpu::MapMode::Read, .., |_| {});
        self.device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| e.to_string())?;
        let rough = back.get_mapped_range(..).map_err(|e| e.to_string())?;
        let least = rough.chunks_exact((small * row) as usize).map(|rows| {
            let pixels = |row: &[u8]| {
                let whole = row[..small as usize * 8].as_chunks::<8>().0;
                whole.iter().map(|p| half::f16::from_le_bytes([p[6], p[7]]).to_f32()).collect()
            };
            let mut all: Vec<f32> =
                rows.chunks_exact(row as usize).flat_map(|r| -> Vec<f32> { pixels(r) }).collect();
            all.sort_by(f32::total_cmp);
            all[all.len() / 50]
        });
        let least = least.collect();
        Ok(Set { tiles: tiles.to_vec(), side, asked: side, pictures, least, stamp })
    }
}

/// Bytes the tiles of so many layers take, with all their smaller copies.
fn bytes(side: u32, layers: usize) -> u64 {
    u64::from(side) * u64::from(side) * KEPT_PIXEL * layers as u64 * 4 / 3
}

/// The sides of tiles that fit into `room` together: of those with so many
/// layers the ones that take the most get smaller first.
pub(super) fn fitting(mut wants: Vec<(u32, usize)>, room: u64) -> Vec<u32> {
    let size = |w: &(u32, usize)| bytes(w.0, w.1);
    while wants.iter().map(size).sum::<u64>() > room {
        let large = wants.iter_mut().filter(|w| w.0 > SIDES[0]).max_by_key(|w| size(w));
        let Some(largest) = large else { break };
        largest.0 /= 2;
    }
    wants.into_iter().map(|w| w.0).collect()
}

/// How many pixels a side of a tile needs that is `size` metres wide where a
/// metre takes so many pixels.
pub(super) fn side_for(size: f32, pixels: f32) -> u32 {
    let wide = (size * pixels).clamp(1.0, SIDES[1] as f32);
    (wide.ceil() as u32).next_power_of_two().clamp(SIDES[0], SIDES[1])
}

// ---- what is on the parts of a scene ----------------------------------------

/// A material as something asked for it.
struct Known {
    told: Told,
    buffer: wgpu::Buffer,
    /// How many pixels a metre of it takes where it is nearest.
    pixels: f32,
    /// The side its tiles should have for that.
    side: u32,
}

impl Known {
    /// The side its tiles need where a metre takes so many pixels.
    fn side_for(&self, pixels: f32) -> u32 {
        let sides = self.told.tiles.iter().map(|t| side_for(t.size, pixels));
        sides.max().unwrap_or(SIDES[0])
    }
}

/// How many pixels a metre takes at the nearest place of something round `at`.
fn pixels((at, radius): (V3, f32), (eye, height): (&Eye, u32)) -> f32 {
    let off = math::sub(eye.pos, at);
    let far = math::dot(off, off).sqrt();
    let nearest = math::add(at, math::scale(off, radius.min(far) / far.max(1e-6)));
    1.0 / eye.pixel_at(nearest, height).max(1e-6)
}

/// The model's material whose map tells edges and hollows.
type Guide = Option<(Arc<str>, usize)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Kind {
    skinned: bool,
    /// Its grain goes along each piece of it.
    pieced: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Way {
    Solid,
    Holes,
    Mirror,
    Glass,
}

/// How a part with a material of the library is drawn.
pub(super) struct With<'a> {
    pub pipeline: &'a wgpu::RenderPipeline,
    pub group: &'a wgpu::BindGroup,
    pub frames: Option<&'a wgpu::Buffer>,
}

pub(super) struct Layers {
    painter: Painter,
    /// Group 2 of looks.wgsl.
    layout: wgpu::BindGroupLayout,
    noise: Option<wgpu::TextureView>,
    nothing: wgpu::TextureView,
    white: wgpu::TextureView,
    /// By what was said of it; none for what cannot be drawn.
    known: BTreeMap<Arc<str>, Option<Known>>,
    sets: Vec<Set>,
    /// What could not be painted. It is tried again when something new is
    /// asked for: its pictures may have come since.
    refused: Vec<Vec<Tile>>,
    /// What `Draw::look` counts, and where each of them is there.
    shown: Vec<(Arc<str>, Guide)>,
    /// The parts that asked, each with the ball round it.
    asked: Vec<(Arc<str>, (V3, f32))>,
    numbers: HashMap<(Arc<str>, Guide), u32>,
    /// With the stamp of the tiles in it.
    bound: HashMap<(Arc<str>, Guide), (u64, wgpu::BindGroup)>,
    code: [Option<wgpu::ShaderModule>; 2],
    pipelines: HashMap<(Kind, Way), wgpu::RenderPipeline>,
    frames: HashMap<PartKey, Option<wgpu::Buffer>>,
    stamps: u64,
    /// Some tiles are still smaller than they should be.
    pub grows: bool,
    wrong: Vec<String>,
}

fn key_of(laid: &Laid) -> String {
    // A map of `serde_json` has its keys in order.
    format!("{} {}", laid.look, serde_json::Value::Object(laid.set.clone()))
}

/// What the library has under that name, with what is changed in it.
fn read(library: &Library, project: &Path, laid: &Laid) -> Result<Told, String> {
    let m = crate::looks::material(library, project, &laid.look)?.changed(library, &laid.set)?;
    let told = told(library, &m, Onto::Any);
    if told.tiles.is_empty() { Err("no layer of it is on".into()) } else { Ok(told) }
}

impl Layers {
    pub fn new(maker: &Maker, project: &Path) -> Self {
        use wgpu::{TextureSampleType as Sample, TextureViewDimension as Dimension};
        let (device, queue) = (&maker.device, &maker.queue);
        let map = |binding, dimension| {
            texture_entry(binding, Sample::Float { filterable: true }, dimension, false)
        };
        // Those that `moved` in game.wgsl reads for dents.
        let also_moves = |entry| {
            let visibility = wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT;
            wgpu::BindGroupLayoutEntry { visibility, ..entry }
        };
        let layout = groups(
            device,
            "material",
            &[
                also_moves(sampler_entry(1)),
                map(3, Dimension::D2),
                also_moves(map(6, Dimension::D2)),
                uniform_entry(10),
                map(11, Dimension::D2Array),
                map(12, Dimension::D2Array),
                map(13, Dimension::D2Array),
                sampler_entry(14),
                map(15, Dimension::D2),
            ],
        );
        Self {
            painter: Painter::new((device, queue), &maker.linear, project),
            layout,
            noise: None,
            nothing: maker.nothing.clone(),
            white: crate::viewer::upload_mipped(device, queue, 1, 1, &[255; 4], false),
            known: BTreeMap::new(),
            sets: Vec::new(),
            refused: Vec::new(),
            shown: Vec::new(),
            asked: Vec::new(),
            numbers: HashMap::new(),
            bound: HashMap::new(),
            code: [None, None],
            pipelines: HashMap::new(),
            frames: HashMap::new(),
            stamps: 0,
            grows: false,
            wrong: Vec::new(),
        }
    }

    /// Before the parts of a scene ask for theirs.
    pub fn begin(&mut self) {
        self.shown.clear();
        self.asked.clear();
        self.numbers.clear();
        self.known.values_mut().flatten().for_each(|k| k.pixels = 0.0);
    }

    /// The number of a material on a part, for `Draw::look`: none when there
    /// is no such one. The part is round `at`, and `guide` has its map.
    pub fn ask(
        &mut self,
        laid: &Laid,
        guide: Guide,
        round: (V3, f32),
        eye: (&Eye, u32),
    ) -> Option<u32> {
        let key: Arc<str> = key_of(laid).into();
        let painter = &self.painter;
        let known = self.known.entry(key.clone()).or_insert_with(|| {
            self.refused.clear();
            let told = read(painter.library, &painter.project, laid);
            let told = told.map_err(|e| self.wrong.push(format!("looks: {}: {e}", laid.look)));
            let told = told.ok()?;
            let mut numbers = told.table.as_flattened().to_vec();
            numbers.extend(told.glass.unwrap_or_default().as_flattened());
            numbers.extend([told.tiles.len() as f32, f32::from(u8::from(told.cut)), 0.0, 0.0]);
            Some(Known { buffer: painter.uniform(&numbers), told, pixels: 0.0, side: 0 })
        });
        let known = known.as_mut()?;
        known.pixels = known.pixels.max(pixels(round, eye));
        self.asked.push((key.clone(), round));
        let entry = self.numbers.entry((key.clone(), guide.clone()));
        Some(*entry.or_insert_with(|| {
            self.shown.push((key, guide));
            self.shown.len() as u32 - 1
        }))
    }

    /// Whether some tiles are still smaller than they should be, or the eye
    /// has come so near to one that it needs larger ones.
    pub fn outgrown(&self, eye: (&Eye, u32)) -> bool {
        let small = |(key, round): &(Arc<str>, (V3, f32))| {
            let known = self.known.get(key).and_then(Option::as_ref);
            known.is_some_and(|k| k.side_for(pixels(*round, eye)) > k.side)
        };
        self.grows || self.asked.iter().any(small)
    }

    /// Paints what is missing. `patient`: all of it now; else what is not
    /// there at all, small, and one other.
    fn paint(&mut self, patient: bool) {
        // What nothing asked for goes; what cannot be drawn is remembered.
        self.known.retain(|_, k| k.as_ref().is_none_or(|k| k.pixels > 0.0));
        let mut wants: Vec<(&[Tile], u32)> = Vec::new();
        for k in self.known.values_mut().flatten() {
            k.side = k.side_for(k.pixels);
            let k = &*k;
            match wants.iter_mut().find(|w| w.0 == k.told.tiles) {
                Some(same) => same.1 = same.1.max(k.side),
                None => wants.push((&k.told.tiles, k.side)),
            }
        }
        self.sets.retain(|s| wants.iter().any(|w| w.0 == s.tiles));
        // Tiles stay as large as they were while there is room.
        let was = |tiles: &[Tile]| self.sets.iter().find(|s| s.tiles == tiles);
        let sizes =
            wants.iter().map(|(t, side)| (was(t).map_or(*side, |s| s.side.max(*side)), t.len()));
        let sides = fitting(sizes.collect(), ROOM);
        let wants: Vec<(Vec<Tile>, u32)> =
            wants.iter().zip(sides).map(|(w, side)| (w.0.to_vec(), side)).collect();
        self.grows = false;
        let mut one = false;
        for (tiles, side) in wants {
            let at = self.sets.iter().position(|s| s.tiles == tiles);
            let old = at.map(|i| &self.sets[i]);
            let good = old.is_some_and(|s| s.side == side || (s.asked == side && s.side < side));
            if good || self.refused.contains(&tiles) {
                continue;
            }
            let mut now = side;
            if !patient {
                if old.is_none() {
                    now = SIDES[0];
                    self.grows |= side > now;
                } else if std::mem::replace(&mut one, true) {
                    self.grows = true;
                    continue;
                }
            }
            // As much as the card has room for, with what it takes to paint.
            let room = crate::viewer::video_room() / 2;
            let takes = |side: u32| {
                bytes(side, tiles.len()) + u64::from(side) * u64::from(side) * ROOM_PIXEL
            };
            let asked = now;
            while now > SIDES[0] && takes(now) > room {
                now /= 2;
            }
            // The old ones make room first.
            if let Some(i) = at {
                self.sets.swap_remove(i);
            }
            self.stamps += 1;
            match self.painter.paint(&tiles, now, self.stamps) {
                Ok(set) => self.sets.push(Set { asked, ..set }),
                Err(e) => {
                    self.wrong.push(format!("looks: {e}"));
                    self.refused.push(tiles);
                }
            }
        }
    }

    #[expect(clippy::type_complexity, reason = "said once, and the comment says what it is")]
    /// Makes the groups of what is shown. `map` has the map of a guide.
    fn bind(&mut self, map: &dyn Fn(&(Arc<str>, usize)) -> Option<wgpu::TextureView>) {
        if self.noise.is_none() {
            match self.painter.noise() {
                Ok(noise) => self.noise = Some(noise),
                Err(e) => self.wrong.push(format!("looks: {e}")),
            }
        }
        let Some(noise) = &self.noise else { return };
        let numbers = &self.numbers;
        self.bound.retain(|k, _| numbers.contains_key(k));
        for shown in &self.shown {
            let Some(Some(known)) = self.known.get(&shown.0) else { continue };
            let Some(set) = self.sets.iter().find(|s| s.tiles == known.told.tiles) else {
                self.bound.remove(shown);
                continue;
            };
            if self.bound.get(shown).is_some_and(|b| b.0 == set.stamp) {
                continue;
            }
            let map = shown.1.as_ref().and_then(map);
            let views = set.pictures.each_ref().map(|t| {
                t.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2Array),
                    ..Default::default()
                })
            });
            let sampler = &self.painter.linear;
            let uniform =
                wgpu::BindGroupEntry { binding: 10, resource: known.buffer.as_entire_binding() };
            let group = self.painter.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("material"),
                layout: &self.layout,
                entries: &[
                    sampled(1, sampler),
                    seen(3, map.as_ref().unwrap_or(&self.white)),
                    seen(6, &self.nothing),
                    uniform,
                    seen(11, &views[0]),
                    seen(12, &views[1]),
                    seen(13, &views[2]),
                    sampled(14, sampler),
                    seen(15, noise),
                ],
            });
            self.bound.insert(shown.clone(), (set.stamp, group));
        }
    }

    fn known(&self, look: u32) -> Option<&Known> {
        self.known.get(&self.shown.get(look as usize)?.0)?.as_ref()
    }

    /// The least roughness of what mirrors in a material: its layers, but for
    /// brushed ones, and the lacquer over them.
    fn least(&self, known: &Known) -> f32 {
        let Some(set) = self.sets.iter().find(|s| s.tiles == known.told.tiles) else { return 1.0 };
        let mut least = 1.0f32;
        for (row, own) in known.told.table.as_chunks::<ROWS>().0.iter().zip(&set.least) {
            if row[8][3] <= 0.05 {
                least = least.min((own * row[2][1] + row[2][0]).clamp(0.02, 1.0));
            }
            if row[6][1] > 0.01 {
                least = least.min(row[6][2]);
            }
        }
        least
    }

    fn kind(&self, d: &Draw, key: &PartKey) -> Kind {
        let grain = d.look.and_then(|l| self.known(l)).is_some_and(|k| k.told.grain);
        let pieced = grain && matches!(self.frames.get(key), Some(Some(_)));
        Kind { skinned: d.skinned, pieced }
    }

    fn way(&self, d: &Draw, into: bool) -> Way {
        let holes = || d.look.and_then(|l| self.known(l)).is_some_and(|k| k.told.cut);
        match into {
            true if d.glass => Way::Glass,
            true => Way::Mirror,
            false if holes() => Way::Holes,
            false => Way::Solid,
        }
    }

    /// How one of them is drawn; `into`: with the picture of the rest.
    pub fn with(&self, d: &Draw, g: &Group, into: bool) -> Option<With<'_>> {
        let key = key(g);
        let kind = self.kind(d, &key);
        Some(With {
            pipeline: self.pipelines.get(&(kind, self.way(d, into)))?,
            group: &self.bound.get(self.shown.get(d.look? as usize)?)?.1,
            frames: self.frames.get(&key).and_then(Option::as_ref).filter(|_| kind.pieced),
        })
    }

    /// Makes a pipeline, once. `sets` are the groups that all meshes have:
    /// the frame, the objects, and the light with or without the picture.
    fn ready(&mut self, kind: Kind, way: Way, sets: [&wgpu::BindGroupLayout; 3]) {
        if self.pipelines.contains_key(&(kind, way)) {
            return;
        }
        const MESH: [wgpu::VertexAttribute; 3] =
            wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2];
        const SKIN: [wgpu::VertexAttribute; 2] =
            wgpu::vertex_attr_array![3 => Uint16x4, 4 => Float32x4];
        const PIECE: [wgpu::VertexAttribute; 2] =
            wgpu::vertex_attr_array![5 => Float32x3, 6 => Float32x4];
        let device = &self.painter.device;
        let into = matches!(way, Way::Mirror | Way::Glass);
        let code = self.code[usize::from(into)]
            .get_or_insert_with(|| wgsl(device, "material", source(into)));
        let from = |size: usize, attributes| {
            let step_mode = wgpu::VertexStepMode::Vertex;
            Some(wgpu::VertexBufferLayout { array_stride: size as u64, step_mode, attributes })
        };
        let mut buffers = vec![from(size_of::<Vertex>(), &MESH[..])];
        buffers.extend(kind.skinned.then(|| from(size_of::<SkinVertex>(), &SKIN)));
        buffers.extend(kind.pieced.then(|| from(size_of::<Framed>(), &PIECE)));
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("material"),
            bind_group_layouts: &[Some(sets[0]), Some(sets[1]), Some(&self.layout), Some(sets[2])],
            immediate_size: 0,
        });
        let entries = ["vs_look", "vs_look_skinned", "vs_look_pieced", "vs_look_pieced_skinned"];
        let made = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("material"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: code,
                entry_point: Some(
                    entries[usize::from(kind.skinned) + 2 * usize::from(kind.pieced)],
                ),
                buffers: &buffers,
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: code,
                entry_point: Some(match way {
                    Way::Solid | Way::Holes => "fs_look",
                    Way::Mirror => "fs_look_mirror",
                    Way::Glass => "fs_look_glass",
                }),
                targets: &[Some(wgpu::ColorTargetState {
                    format: COLOR,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                cull_mode: matches!(way, Way::Solid | Way::Mirror).then_some(wgpu::Face::Back),
                ..Default::default()
            },
            // What mirrors is there already (`Pair` in render/screen.rs).
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(way != Way::Mirror),
                depth_compare: Some(if way == Way::Mirror {
                    wgpu::CompareFunction::LessEqual
                } else {
                    wgpu::CompareFunction::Less
                }),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
            multiview_mask: None,
            cache: None,
        });
        self.pipelines.insert((kind, way), made);
    }
}

fn key(g: &Group) -> PartKey {
    PartKey { model: g.model.as_ref().map(|m| m.to_string()), primitive: g.primitive, part: g.part }
}

/// Where a thing with this box stands: how high its lowest place is, and how
/// tall it is.
pub(super) fn stands([lo, hi]: Bounds, m: &M4) -> [f32; 2] {
    let half = math::scale(math::sub(hi, lo), 0.5);
    let middle = math::point(m, math::add(lo, half))[1];
    let up = (0..3).map(|i| m[i][1].abs() * half[i]).sum::<f32>();
    [middle - up, 2.0 * up]
}

/// Tells `looks.wgsl` of a part with a material of the library on it: where
/// its thing stands, whether its map knows edges, and how thick it is.
pub(super) fn tell(
    object: &mut ObjectU,
    [foot, tall]: [f32; 2],
    finish: Option<Finish>,
    copy: bool,
    thick: u32,
) {
    object.clean = [foot, tall, 0.0, 0.0];
    object.worn = finish.map_or([0.0; 4], |f| f.worn(0));
    object.worn[2] += if copy { IS_COPY as f32 } else { 0.0 };
    object.skin[3] = thick;
}

impl GameRenderer {
    /// Paints and makes what a newly gathered scene needs for the materials
    /// on its parts, and finds which of them mirror or let light through.
    pub(super) fn ready_looks(&mut self, scene: &mut Scene, atmosphere: bool) {
        let Some(mut layers) = self.layers.take() else { return };
        layers.paint(self.patient);
        layers.bind(&|(file, i)| {
            let model = self.models.get(&**file)?.as_ref()?;
            model.materials.get(*i)?.shut.clone()
        });
        let limit = shine_limit(atmosphere);
        let mut pieces: HashSet<PartKey> = HashSet::new();
        for d in &mut scene.draws {
            let Some(known) = d.look.and_then(|l| layers.known(l)) else { continue };
            d.glass = known.told.glass.is_some();
            d.shiny = !d.glass && !known.told.cut && layers.least(known) < limit;
            if known.told.grain {
                pieces.insert(key(&scene.groups[d.group]));
            }
        }
        pieces.retain(|k| !layers.frames.contains_key(k));
        self.fetch(&pieces);
        for k in pieces {
            let numbers = self.part(&k).and_then(|p| p.numbers.as_ref());
            let made = numbers.map(|n| {
                self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("pieces of a mesh"),
                    contents: bytemuck::cast_slice(&framed(&n.positions, &n.indices, k.part)),
                    usage: wgpu::BufferUsages::VERTEX,
                })
            });
            layers.frames.insert(k, made);
        }
        let mut needed: HashSet<(Kind, Way)> = HashSet::new();
        for d in scene.draws.iter().filter(|d| d.look.is_some()) {
            let kind = layers.kind(d, &key(&scene.groups[d.group]));
            needed.extend((!d.glass).then(|| (kind, layers.way(d, false))));
            needed.extend((d.glass || d.shiny).then(|| (kind, layers.way(d, true))));
        }
        for (kind, way) in needed {
            let into = matches!(way, Way::Mirror | Way::Glass);
            let light =
                if into { self.need_screens().layout().clone() } else { self.grid_layout.clone() };
            layers.ready(kind, way, [&self.frame_layout, &self.object_layout, &light]);
        }
        for line in std::mem::take(&mut layers.wrong) {
            self.report(line);
        }
        self.layers = Some(layers);
    }
}

// ---- grain along each piece --------------------------------------------------

/// Where a vertex lies in its piece, whose longest side is x, and what turns
/// the model's ways to those of the piece.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct Framed {
    pub piece: [f32; 3],
    pub lean: [f32; 4],
}

/// Every piece of a mesh that hangs together gets a frame of its own: grain
/// runs along its longest side and starts elsewhere on each (`FRAMES` in
/// docs/vehicles/viewer/matlook.js). `nth` is the mesh's own number.
pub(super) fn framed(positions: &[V3], indices: &[u32], nth: usize) -> Vec<Framed> {
    type D3 = [f64; 3];
    fn top(up: &mut [usize], mut i: usize) -> usize {
        while up[i] != i {
            up[i] = up[up[i]];
            i = up[i];
        }
        i
    }
    let dot = |a: D3, b: D3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let cross = |a: D3, b: D3| {
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    };
    let unit = |v: D3| {
        let long = dot(v, v).sqrt();
        if long > 0.0 { v.map(|x| x / long) } else { v }
    };
    // Vertices at one place belong together, and those of a triangle.
    let mut up: Vec<usize> = (0..positions.len()).collect();
    let mut seats: HashMap<[i32; 3], usize> = HashMap::new();
    for (i, p) in positions.iter().enumerate() {
        let first = *seats.entry(p.map(|v| (v * 5000.0).round() as i32)).or_insert(i);
        let (a, b) = (top(&mut up, i), top(&mut up, first));
        up[a] = b;
    }
    for t in indices.as_chunks::<3>().0 {
        let t = t.map(|i| i as usize);
        if t.iter().all(|i| *i < positions.len()) {
            let a = top(&mut up, t[0]);
            for i in [t[1], t[2]] {
                let b = top(&mut up, i);
                up[b] = a;
            }
        }
    }
    let mut numbers: HashMap<usize, usize> = HashMap::new();
    let of: Vec<usize> = (0..positions.len())
        .map(|i| {
            let count = numbers.len();
            *numbers.entry(top(&mut up, i)).or_insert(count)
        })
        .collect();
    let at = |i: usize| positions[i].map(f64::from);
    let mut middles = vec![([0.0; 3], 0.0f64); numbers.len()];
    for (i, n) in of.iter().enumerate() {
        let m = &mut middles[*n];
        m.0 = std::array::from_fn(|k| m.0[k] + at(i)[k]);
        m.1 += 1.0;
    }
    let middles: Vec<D3> = middles.into_iter().map(|(sum, n)| sum.map(|v| v / n)).collect();
    let mut spread = vec![[[0.0f64; 3]; 3]; numbers.len()];
    for (i, n) in of.iter().enumerate() {
        let d: D3 = std::array::from_fn(|k| at(i)[k] - middles[*n][k]);
        for (row, a) in spread[*n].iter_mut().zip(d) {
            for (cell, b) in row.iter_mut().zip(d) {
                *cell += a * b;
            }
        }
    }
    let frames: Vec<([D3; 3], [f32; 4], D3)> = spread
        .iter()
        .enumerate()
        .map(|(n, m)| {
            // The way it is longest.
            let wide = [m[0][0], m[1][1], m[2][2]];
            let most = (0..3).rev().max_by(|a, b| wide[*a].total_cmp(&wide[*b])).unwrap_or(0);
            let mut x: D3 = std::array::from_fn(|k| f64::from(u8::from(k == most)));
            for _ in 0..24 {
                let y = m.map(|row| dot(row, x));
                x = if dot(y, y) > 0.0 { unit(y) } else { x };
            }
            let big = wide.into_iter().fold(0.0, f64::max);
            let least = wide.into_iter().fold(f64::MAX, f64::min);
            let sheet = wide.iter().sum::<f64>() - big - least > big * 0.72;
            // As long as wide has no long way, and nearly straight is straight.
            let near = x.iter().position(|v| v.abs() > 0.975);
            if let Some(k) = if sheet { Some(0) } else { near } {
                x = std::array::from_fn(|i| f64::from(u8::from(i == k)));
            }
            let upwards = if x[1].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
            let z = unit(cross(x, upwards));
            let rows = [x, cross(z, x), z];
            let k = (nth * 31 + n) as f64;
            let start = [0.7548777, 0.5698403, 0.3819660].map(|s| (k * s).fract() * 7.0);
            (rows, turning(rows), start)
        })
        .collect();
    of.iter()
        .enumerate()
        .map(|(i, n)| {
            let (rows, lean, start) = &frames[*n];
            let d: D3 = std::array::from_fn(|k| at(i)[k] - middles[*n][k]);
            let piece = std::array::from_fn(|k| (dot(rows[k], d) + start[k]) as f32);
            Framed { piece, lean: *lean }
        })
        .collect()
}

/// The quaternion of a turn whose rows are these.
fn turning(m: [[f64; 3]; 3]) -> [f32; 4] {
    let trace = m[0][0] + m[1][1] + m[2][2];
    let q = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        [(m[2][1] - m[1][2]) / s, (m[0][2] - m[2][0]) / s, (m[1][0] - m[0][1]) / s, s / 4.0]
    } else {
        let i = (0..3).max_by(|a, b| m[*a][*a].total_cmp(&m[*b][*b])).unwrap_or(0);
        let (j, k) = ((i + 1) % 3, (i + 2) % 3);
        let s = (1.0 + m[i][i] - m[j][j] - m[k][k]).max(0.0).sqrt() * 2.0;
        let mut q = [0.0; 4];
        q[i] = s / 4.0;
        q[j] = (m[i][j] + m[j][i]) / s;
        q[k] = (m[i][k] + m[k][i]) / s;
        q[3] = (m[k][j] - m[j][k]) / s;
        q
    };
    q.map(|v| v as f32)
}
