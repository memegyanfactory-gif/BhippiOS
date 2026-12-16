//! Texture export presets (engine plan §10.3, task G3.12): which files a
//! material becomes for each target, which channel goes in which colour
//! component, and the bit depth.
//!
//! | Preset | Files (`{n}` = name) |
//! |---|---|
//! | Bhippi | `{n}_base_color` RGBA8 (A = opacity) · `{n}_normal` RGB16 OpenGL · `{n}_orm` RGB8 (R ao, G roughness, B metallic) · `{n}_height` L16 · `{n}_emissive` RGB8 |
//! | Unreal | `T_{n}_BC` RGB8 · `T_{n}_N` RGB8 DirectX (green flipped) · `T_{n}_ORM` RGB8 (R ao, G roughness, B metallic) |
//! | Unity | `{n}_BaseMap` RGBA8 (A = opacity) · `{n}_Normal` RGB8 OpenGL · `{n}_MetallicSmoothness` RGBA8 (R metallic, A = 1 − roughness) · `{n}_Occlusion` L8 · `{n}_Height` L16 |
//! | Godot | `{n}_albedo` RGBA8 · `{n}_normal` RGB8 OpenGL · `{n}_orm` RGB8 · `{n}_emission` RGB8 · `{n}_height` L16 |
//! | glTF | `{n}_baseColor` RGBA8 · `{n}_metallicRoughness` RGB8 (R ao for `occlusionTexture`, G roughness, B metallic) · `{n}_normal` RGB8 OpenGL · `{n}_emissive` RGB8 |
//!
//! Each preset can be written as any [`FileKind`]:
//!
//! | Kind | Holds |
//! |---|---|
//! | PNG | the bit depth of the table |
//! | TGA | 8 bits always (the format has no 16) |
//! | EXR | 32-bit floats; base colour and emissive as linear light, the rest as it is |
//! | KTX2 | the bit depth of the table, uncompressed, with every mip level; RGB and L maps are widened to RGBA (grey repeated) when 8-bit |

use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};

use crate::layers::{Channel, TextureSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportPreset {
    Bhippi,
    Unreal,
    Unity,
    Godot,
    Gltf,
}

impl ExportPreset {
    pub const ALL: [ExportPreset; 5] = [
        ExportPreset::Bhippi,
        ExportPreset::Unreal,
        ExportPreset::Unity,
        ExportPreset::Godot,
        ExportPreset::Gltf,
    ];
    pub fn name(self) -> &'static str {
        match self {
            ExportPreset::Bhippi => "bhippi",
            ExportPreset::Unreal => "unreal",
            ExportPreset::Unity => "unity",
            ExportPreset::Godot => "godot",
            ExportPreset::Gltf => "gltf",
        }
    }
}

/// The file format maps are written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Png,
    Tga,
    Exr,
    Ktx2,
}

impl FileKind {
    pub const ALL: [FileKind; 4] = [FileKind::Png, FileKind::Tga, FileKind::Exr, FileKind::Ktx2];
    pub fn extension(self) -> &'static str {
        match self {
            FileKind::Png => "png",
            FileKind::Tga => "tga",
            FileKind::Exr => "exr",
            FileKind::Ktx2 => "ktx2",
        }
    }
}

/// What one colour component of an output file holds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Source {
    /// Component `i` of a channel.
    Channel(Channel, usize),
    /// `1 −` component `i` of a channel (smoothness, DirectX green).
    Inverted(Channel, usize),
    Constant(f32),
}

/// One output file.
#[derive(Debug, Clone, PartialEq)]
pub struct MapSpec {
    /// `{n}` is replaced by the material name.
    pub pattern: &'static str,
    /// 1 = grey, 3 = RGB, 4 = RGBA.
    pub components: Vec<Source>,
    pub bits: u8,
}

fn rgb(c: Channel) -> Vec<Source> {
    vec![Source::Channel(c, 0), Source::Channel(c, 1), Source::Channel(c, 2)]
}
fn rgba(c: Channel, a: Source) -> Vec<Source> {
    let mut v = rgb(c);
    v.push(a);
    v
}
fn orm() -> Vec<Source> {
    vec![
        Source::Channel(Channel::Ao, 0),
        Source::Channel(Channel::Roughness, 0),
        Source::Channel(Channel::Metallic, 0),
    ]
}
fn spec(pattern: &'static str, components: Vec<Source>, bits: u8) -> MapSpec {
    MapSpec { pattern, components, bits }
}

/// The files a preset writes.
pub fn maps(preset: ExportPreset) -> Vec<MapSpec> {
    use Channel::*;
    let opacity = Source::Channel(Opacity, 0);
    let normal_dx =
        vec![Source::Channel(Normal, 0), Source::Inverted(Normal, 1), Source::Channel(Normal, 2)];
    match preset {
        ExportPreset::Bhippi => vec![
            spec("{n}_base_color", rgba(BaseColor, opacity), 8),
            spec("{n}_normal", rgb(Normal), 16),
            spec("{n}_orm", orm(), 8),
            spec("{n}_height", vec![Source::Channel(Height, 0)], 16),
            spec("{n}_emissive", rgb(Emissive), 8),
        ],
        ExportPreset::Unreal => vec![
            spec("T_{n}_BC", rgb(BaseColor), 8),
            spec("T_{n}_N", normal_dx, 8),
            spec("T_{n}_ORM", orm(), 8),
        ],
        ExportPreset::Unity => vec![
            spec("{n}_BaseMap", rgba(BaseColor, opacity), 8),
            spec("{n}_Normal", rgb(Normal), 8),
            spec(
                "{n}_MetallicSmoothness",
                vec![
                    Source::Channel(Metallic, 0),
                    Source::Constant(0.0),
                    Source::Constant(0.0),
                    Source::Inverted(Roughness, 0),
                ],
                8,
            ),
            spec("{n}_Occlusion", vec![Source::Channel(Ao, 0)], 8),
            spec("{n}_Height", vec![Source::Channel(Height, 0)], 16),
        ],
        ExportPreset::Godot => vec![
            spec("{n}_albedo", rgba(BaseColor, opacity), 8),
            spec("{n}_normal", rgb(Normal), 8),
            spec("{n}_orm", orm(), 8),
            spec("{n}_emission", rgb(Emissive), 8),
            spec("{n}_height", vec![Source::Channel(Height, 0)], 16),
        ],
        ExportPreset::Gltf => vec![
            spec("{n}_baseColor", rgba(BaseColor, opacity), 8),
            spec("{n}_metallicRoughness", orm(), 8),
            spec("{n}_normal", rgb(Normal), 8),
            spec("{n}_emissive", rgb(Emissive), 8),
        ],
    }
}

/// Why export failed.
#[derive(Debug)]
pub enum ExportError {
    Io(std::io::Error),
    Png(png::EncodingError),
    Exr(String),
    BadName(String),
}
impl std::fmt::Display for ExportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExportError::Io(e) => write!(f, "io_error: {e}"),
            ExportError::Png(e) => write!(f, "png_error: {e}"),
            ExportError::Exr(e) => write!(f, "exr_error: {e}"),
            ExportError::BadName(n) => {
                write!(f, "bad_name: {n:?} must be letters, digits, '-' or '_'")
            }
        }
    }
}
impl std::error::Error for ExportError {}
impl From<std::io::Error> for ExportError {
    fn from(e: std::io::Error) -> Self {
        ExportError::Io(e)
    }
}
impl From<png::EncodingError> for ExportError {
    fn from(e: png::EncodingError) -> Self {
        ExportError::Png(e)
    }
}

/// The value of one source at one texel.
fn value(set: &TextureSet, s: Source, x: u32, y: u32) -> f32 {
    match s {
        Source::Channel(c, i) => set.get(c).get(x, y).get(i).copied().unwrap_or(0.0),
        Source::Inverted(c, i) => 1.0 - set.get(c).get(x, y).get(i).copied().unwrap_or(0.0),
        Source::Constant(v) => v,
    }
    .clamp(0.0, 1.0)
}

/// Writes `set` as the preset's PNG files into `dir`; returns their paths.
pub fn export(
    set: &TextureSet,
    preset: ExportPreset,
    dir: &Path,
    name: &str,
) -> Result<Vec<PathBuf>, ExportError> {
    export_as(set, preset, FileKind::Png, dir, name)
}

/// The same in the file format asked for.
pub fn export_as(
    set: &TextureSet,
    preset: ExportPreset,
    kind: FileKind,
    dir: &Path,
    name: &str,
) -> Result<Vec<PathBuf>, ExportError> {
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err(ExportError::BadName(name.into()));
    }
    std::fs::create_dir_all(dir)?;
    let mut written = Vec::new();
    for m in maps(preset) {
        let file = format!("{}.{}", m.pattern.replace("{n}", name), kind.extension());
        let path = dir.join(file);
        match kind {
            FileKind::Png => save_png(set, &m, &path)?,
            FileKind::Tga => std::fs::write(&path, tga(set, &m))?,
            FileKind::Exr => save_exr(set, &m, &path)?,
            FileKind::Ktx2 => std::fs::write(&path, ktx2(set, &m))?,
        }
        written.push(path);
    }
    Ok(written)
}

/// Every value of a map, row by row.
fn values(set: &TextureSet, m: &MapSpec) -> Vec<f32> {
    let res = set.resolution;
    let mut out = Vec::with_capacity((res * res) as usize * m.components.len());
    for y in 0..res {
        for x in 0..res {
            out.extend(m.components.iter().map(|&s| value(set, s, x, y)));
        }
    }
    out
}

fn to8(v: f32) -> u8 {
    (v * 255.0).round() as u8
}
fn to16(v: f32) -> u16 {
    (v * 65535.0).round() as u16
}

/// Is component `i` of the map display-encoded colour?
fn is_colour(m: &MapSpec, i: usize) -> bool {
    matches!(m.components[i], Source::Channel(Channel::BaseColor | Channel::Emissive, _))
}

fn save_png(set: &TextureSet, m: &MapSpec, path: &Path) -> Result<(), ExportError> {
    encode_png(set, m, BufWriter::new(File::create(path)?))
}

/// One map as a PNG file, for formats that keep their textures inside.
pub fn png_bytes(set: &TextureSet, m: &MapSpec) -> Result<Vec<u8>, ExportError> {
    let mut out = Vec::new();
    encode_png(set, m, &mut out)?;
    Ok(out)
}

fn encode_png(set: &TextureSet, m: &MapSpec, to: impl std::io::Write) -> Result<(), ExportError> {
    let mut enc = png::Encoder::new(to, set.resolution, set.resolution);
    enc.set_color(match m.components.len() {
        1 => png::ColorType::Grayscale,
        3 => png::ColorType::Rgb,
        _ => png::ColorType::Rgba,
    });
    let v = values(set, m);
    let bytes: Vec<u8> = if m.bits == 16 {
        enc.set_depth(png::BitDepth::Sixteen);
        v.iter().flat_map(|&v| to16(v).to_be_bytes()).collect()
    } else {
        enc.set_depth(png::BitDepth::Eight);
        v.iter().map(|&v| to8(v)).collect()
    };
    let mut w = enc.write_header()?;
    w.write_image_data(&bytes)?;
    w.finish()?;
    Ok(())
}

/// An uncompressed Truevision TGA, top row first.
fn tga(set: &TextureSet, m: &MapSpec) -> Vec<u8> {
    let n = m.components.len();
    let size = (set.resolution as u16).to_le_bytes();
    let mut out = vec![0u8; 18];
    // An image ID: without one the file starts with the same four bytes as a
    // Windows cursor, and readers that go by content open it as that.
    const ID: &[u8] = b"Bhippi OS";
    out[0] = ID.len() as u8;
    out[2] = if n == 1 { 3 } else { 2 };
    out[12..14].copy_from_slice(&size);
    out[14..16].copy_from_slice(&size);
    out[16] = 8 * n as u8;
    // Top-left origin; the low bits count alpha bits.
    out[17] = 0x20 | if n == 4 { 8 } else { 0 };
    out.extend(ID);
    for t in values(set, m).chunks(n) {
        match t {
            [r, g, b, rest @ ..] => {
                out.extend([to8(*b), to8(*g), to8(*r)]);
                out.extend(rest.iter().map(|&a| to8(a)));
            }
            grey => out.extend(grey.iter().map(|&v| to8(v))),
        }
    }
    out
}

fn save_exr(set: &TextureSet, m: &MapSpec, path: &Path) -> Result<(), ExportError> {
    use exr::prelude::{
        AnyChannel, AnyChannels, Encoding, FlatSamples, Image, Layer, LayerAttributes,
        WritableImage,
    };
    let n = m.components.len();
    let v = values(set, m);
    let names: &[&str] = if n == 1 { &["Y"] } else { &["R", "G", "B", "A"][..n] };
    let channels = names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let linear = is_colour(m, i);
            let samples = v
                .iter()
                .skip(i)
                .step_by(n)
                .map(|&v| if linear { crate::preview::to_linear(v) } else { v })
                .collect();
            AnyChannel::new(*name, FlatSamples::F32(samples))
        })
        .collect();
    let res = set.resolution as usize;
    let layer = Layer::new(
        (res, res),
        LayerAttributes::default(),
        Encoding::SMALL_LOSSLESS,
        AnyChannels::sort(channels),
    );
    Image::from_layer(layer).write().to_file(path).map_err(|e| ExportError::Exr(e.to_string()))
}

/// An uncompressed KTX 2.0 file with a full mip chain. GPUs have no
/// three-component 8-bit formats, so 8-bit RGB and grey become RGBA8.
fn ktx2(set: &TextureSet, m: &MapSpec) -> Vec<u8> {
    let n = m.components.len();
    let srgb = is_colour(m, 0);
    let wide = m.bits == 16;
    // VkFormat: R8G8B8A8_UNORM 37, _SRGB 43; R16_UNORM 70, R16G16B16A16_UNORM 91.
    let (format, comps): (u32, usize) = match (wide, srgb, n) {
        (false, true, _) => (43, 4),
        (false, false, _) => (37, 4),
        (true, _, 1) => (70, 1),
        (true, _, _) => (91, 4),
    };
    let light = |c: usize, v: f32| if srgb && c < 3 { crate::preview::to_linear(v) } else { v };
    let dark = |c: usize, v: f32| if srgb && c < 3 { crate::preview::to_display(v) } else { v };

    // Level 0 as `comps` values a texel, in linear light for averaging.
    let mut level: Vec<f32> = values(set, m)
        .chunks(n)
        .flat_map(|t| (0..comps).map(move |c| if c == 3 && n < 4 { 1.0 } else { t[c.min(n - 1)] }))
        .enumerate()
        .map(|(i, v)| light(i % comps, v))
        .collect();
    let mut side = set.resolution as usize;
    let unit = matches!(m.components[0], Source::Channel(Channel::Normal, _));
    let mut levels: Vec<Vec<u8>> = Vec::new();
    loop {
        levels.push(if wide {
            level.iter().flat_map(|&v| to16(v).to_le_bytes()).collect()
        } else {
            level.iter().enumerate().map(|(i, &v)| to8(dark(i % comps, v))).collect()
        });
        if side <= 1 {
            break;
        }
        let half = side / 2;
        let mut next = Vec::with_capacity(half * half * comps);
        for y in 0..half {
            for x in 0..half {
                let at = |dx: usize, dy: usize, c: usize| {
                    level[((y * 2 + dy) * side + x * 2 + dx) * comps + c]
                };
                let mut t: Vec<f32> = (0..comps)
                    .map(|c| (at(0, 0, c) + at(1, 0, c) + at(0, 1, c) + at(1, 1, c)) * 0.25)
                    .collect();
                if unit {
                    let v = crate::math::normalize([0, 1, 2].map(|k| t[k] * 2.0 - 1.0));
                    for k in 0..3 {
                        t[k] = v[k] * 0.5 + 0.5;
                    }
                }
                next.extend(t);
            }
        }
        (level, side) = (next, half);
    }

    // Data format descriptor: one basic block, one sample per component.
    let bits = if wide { 16u32 } else { 8 };
    let block = 24 + 16 * comps as u32;
    let mut dfd = Vec::new();
    for w in [
        block + 4,
        0,
        2 | (block << 16),
        // RGBSDA, BT.709 primaries, transfer linear 1 or sRGB 2, straight alpha.
        1 | (1 << 8) | (if srgb { 2 } else { 1 } << 16),
        0,
        comps as u32 * bits / 8,
        0,
    ] {
        dfd.extend(w.to_le_bytes());
    }
    for c in 0..comps as u32 {
        // Alpha is channel 15, and stays linear in an sRGB format.
        let channel = if c == 3 { 15 | if srgb { 16 } else { 0 } } else { c };
        for w in [(c * bits) | ((bits - 1) << 16) | (channel << 24), 0, 0, (1 << bits) - 1] {
            dfd.extend(w.to_le_bytes());
        }
    }

    let mut out = vec![0xAB, 0x4B, 0x54, 0x58, 0x20, 0x32, 0x30, 0xBB, 0x0D, 0x0A, 0x1A, 0x0A];
    let res = set.resolution;
    let dfd_at = 80 + 24 * levels.len() as u32;
    let header = [format, bits / 8, res, res, 0, 0, 1, levels.len() as u32, 0];
    for w in header.into_iter().chain([dfd_at, dfd.len() as u32, 0, 0, 0, 0, 0, 0]) {
        out.extend(w.to_le_bytes());
    }
    // Smallest level first in the file, each on an 8-byte boundary.
    let mut at = (dfd_at as usize + dfd.len()).next_multiple_of(8);
    let mut places = vec![0usize; levels.len()];
    for (i, l) in levels.iter().enumerate().rev() {
        places[i] = at;
        at = (at + l.len()).next_multiple_of(8);
    }
    for (l, p) in levels.iter().zip(&places) {
        for v in [*p as u64, l.len() as u64, l.len() as u64] {
            out.extend(v.to_le_bytes());
        }
    }
    out.extend(dfd);
    for (l, p) in levels.iter().zip(&places).rev() {
        out.resize(*p, 0);
        out.extend(l);
    }
    out
}

/// Writes an image as it is to an 8-bit PNG (1, 3 or 4 channels).
pub fn write_png(img: &crate::image::Image, path: &Path) -> Result<(), ExportError> {
    let bytes: Vec<u8> =
        img.data.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8).collect();
    let mut enc = png::Encoder::new(BufWriter::new(File::create(path)?), img.width, img.height);
    enc.set_color(match img.channels {
        1 => png::ColorType::Grayscale,
        3 => png::ColorType::Rgb,
        _ => png::ColorType::Rgba,
    });
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header()?;
    w.write_image_data(&bytes)?;
    w.finish()?;
    Ok(())
}
