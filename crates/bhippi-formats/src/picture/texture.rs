//! Texture containers, our own readers: DDS (legacy and DX10 headers,
//! mips, arrays, cube maps, volumes), KTX 1 and KTX2 (uncompressed, BCn,
//! ETC, ASTC; zstd and zlib supercompression); Basis Universal (`.basis`,
//! and KTX2 holding ETC1S or UASTC) through the `basisu` transcoder.

use std::io::Read as _;

use super::gpu::{self, Texel};
use super::{Info, PictureError, Pixels, Selection, Surface, damaged, unsupported};

fn u32_at(b: &[u8], at: usize) -> Result<u32, PictureError> {
    b.get(at..at + 4)
        .map(|s| u32::from_le_bytes(s.try_into().expect("4")))
        .ok_or_else(|| damaged("the header is cut short"))
}

fn u64_at(b: &[u8], at: usize) -> Result<u64, PictureError> {
    b.get(at..at + 8)
        .map(|s| u64::from_le_bytes(s.try_into().expect("8")))
        .ok_or_else(|| damaged("the header is cut short"))
}

/// Read a mip count; more than 32 levels cannot exist (sides are u32).
fn mip_count(v: u32) -> Result<u32, PictureError> {
    if v > 32 {
        return Err(damaged(format!("it claims {v} mip levels")));
    }
    Ok(v.max(1))
}

fn mip_side(side: u32, mip: u32) -> u32 {
    side.checked_shr(mip).unwrap_or(0).max(1)
}

/// The shared shape of a texture file: what to fill in [`Info`].
struct Layout {
    texel: Texel,
    srgb: bool,
    width: u32,
    height: u32,
    depth: u32,
    mips: u32,
    layers: u32,
    faces: u32,
}

fn texture_info(format: &str, l: &Layout) -> Info {
    let mut info = Info::still(format, l.width, l.height);
    info.codec = Some(l.texel.name());
    info.bit_depth = l.texel.bit_depth();
    info.channels = l.texel.channels().into();
    info.has_alpha = l.texel.has_alpha();
    info.hdr = l.texel.is_hdr();
    info.colour_space = if info.hdr {
        "Linear".into()
    } else if l.srgb {
        "sRGB".into()
    } else {
        "Linear (data)".into()
    };
    info.mips = l.mips.max(1);
    info.layers = l.layers.max(1);
    info.faces = l.faces.max(1);
    info.depth = l.depth.max(1);
    if info.depth > 1 {
        info.notes.push("A volume texture: its first slice is shown".into());
    }
    info
}

fn check_selection(l: &Layout, sel: Selection) -> Result<(), PictureError> {
    if sel.mip >= l.mips.max(1) || sel.layer >= l.layers.max(1) || sel.face >= l.faces.max(1) {
        return Err(damaged("that level is not in the file"));
    }
    Ok(())
}

// --- DDS ---

const DDPF_ALPHAPIXELS: u32 = 0x1;
const DDPF_ALPHA: u32 = 0x2;
const DDPF_FOURCC: u32 = 0x4;
const DDPF_RGB: u32 = 0x40;
const DDPF_LUMINANCE: u32 = 0x2_0000;
const DDPF_BUMPDUDV: u32 = 0x8_0000;
const CAPS2_CUBEMAP: u32 = 0x200;
const CAPS2_VOLUME: u32 = 0x20_0000;

struct Dds {
    layout: Layout,
    /// Where the pixel data starts.
    data: usize,
    /// "DX10" header present.
    dx10: bool,
}

fn fourcc(s: &[u8; 4]) -> u32 {
    u32::from_le_bytes(*s)
}

fn dxgi_texel(f: u32) -> Option<(Texel, bool)> {
    let t = |t: Texel| Some((t, false));
    let s = |t: Texel| Some((t, true));
    match f {
        1 | 2 => t(Texel::F32 { channels: 4 }),
        5 | 6 => t(Texel::F32 { channels: 3 }),
        9 | 10 => t(Texel::F16 { channels: 4 }),
        11 => t(Texel::U16 { channels: 4 }),
        15 | 16 => t(Texel::F32 { channels: 2 }),
        23 | 24 => t(Texel::masked32(0x3ff, 0xf_fc00, 0x3ff0_0000, 0xc000_0000)),
        26 => t(Texel::R11G11B10F),
        27 | 28 => t(Texel::RGBA8),
        29 => s(Texel::RGBA8),
        33 | 34 => t(Texel::F16 { channels: 2 }),
        35 => t(Texel::U16 { channels: 2 }),
        39 | 41 => t(Texel::F32 { channels: 1 }),
        48 | 49 => t(Texel::RG8),
        53 | 54 => t(Texel::F16 { channels: 1 }),
        56 => t(Texel::U16 { channels: 1 }),
        60 | 61 => t(Texel::R8),
        65 => t(Texel::A8),
        67 => t(Texel::Rgb9E5),
        70 | 71 => t(Texel::Bc1),
        72 => s(Texel::Bc1),
        73 | 74 => t(Texel::Bc2),
        75 => s(Texel::Bc2),
        76 | 77 => t(Texel::Bc3),
        78 => s(Texel::Bc3),
        79 | 80 => t(Texel::Bc4 { signed: false }),
        81 => t(Texel::Bc4 { signed: true }),
        82 | 83 => t(Texel::Bc5 { signed: false }),
        84 => t(Texel::Bc5 { signed: true }),
        85 => t(Texel::masked16(0xf800, 0x07e0, 0x001f, 0)),
        86 => t(Texel::masked16(0x7c00, 0x03e0, 0x001f, 0x8000)),
        87 | 90 => t(Texel::BGRA8),
        91 => s(Texel::BGRA8),
        88 | 92 => t(Texel::BGRX8),
        93 => s(Texel::BGRX8),
        94 | 95 => t(Texel::Bc6h { signed: false }),
        96 => t(Texel::Bc6h { signed: true }),
        97 | 98 => t(Texel::Bc7),
        99 => s(Texel::Bc7),
        115 => t(Texel::masked16(0x0f00, 0x00f0, 0x000f, 0xf000)),
        _ => None,
    }
}

fn dds_header(b: &[u8]) -> Result<Dds, PictureError> {
    let h = 4;
    let flags_pf = u32_at(b, h + 76)?;
    let cc = u32_at(b, h + 80)?;
    let bits = u32_at(b, h + 84)?;
    let masks = [u32_at(b, h + 88)?, u32_at(b, h + 92)?, u32_at(b, h + 96)?, u32_at(b, h + 100)?];
    let height = u32_at(b, h + 8)?;
    let width = u32_at(b, h + 12)?;
    let depth_field = u32_at(b, h + 20)?;
    let mips = mip_count(u32_at(b, h + 24)?)?;
    let caps2 = u32_at(b, h + 108)?;
    let mut layers = 1;
    let mut faces = if caps2 & CAPS2_CUBEMAP != 0 { 6 } else { 1 };
    let mut depth = if caps2 & CAPS2_VOLUME != 0 { depth_field.max(1) } else { 1 };
    let mut data = 128;
    let mut dx10 = false;
    let (texel, srgb) = if flags_pf & DDPF_FOURCC != 0 && cc == fourcc(b"DX10") {
        dx10 = true;
        data = 148;
        let format = u32_at(b, 128)?;
        let dimension = u32_at(b, 132)?;
        let misc = u32_at(b, 136)?;
        layers = u32_at(b, 140)?.max(1);
        if misc & 0x4 != 0 {
            faces = 6;
        }
        if dimension != 4 {
            depth = 1;
        }
        dxgi_texel(format).ok_or_else(|| unsupported(format!("DXGI format {format} in DDS")))?
    } else if flags_pf & DDPF_FOURCC != 0 {
        let t = match &cc.to_le_bytes() {
            b"DXT1" => Texel::Bc1,
            b"DXT2" | b"DXT3" => Texel::Bc2,
            b"DXT4" | b"DXT5" => Texel::Bc3,
            b"ATI1" | b"BC4U" => Texel::Bc4 { signed: false },
            b"BC4S" => Texel::Bc4 { signed: true },
            b"ATI2" | b"BC5U" => Texel::Bc5 { signed: false },
            b"BC5S" => Texel::Bc5 { signed: true },
            b"ETC1" => Texel::Etc1,
            _ => match cc {
                36 => Texel::U16 { channels: 4 },
                111 => Texel::F16 { channels: 1 },
                112 => Texel::F16 { channels: 2 },
                113 => Texel::F16 { channels: 4 },
                114 => Texel::F32 { channels: 1 },
                115 => Texel::F32 { channels: 2 },
                116 => Texel::F32 { channels: 4 },
                _ => {
                    let name = String::from_utf8_lossy(&cc.to_le_bytes()).to_string();
                    return Err(unsupported(format!("DDS compression \u{201c}{name}\u{201d}")));
                }
            },
        };
        (t, false)
    } else if flags_pf & (DDPF_RGB | DDPF_LUMINANCE | DDPF_ALPHA | DDPF_BUMPDUDV) != 0 {
        if !(8..=32).contains(&bits) || bits % 8 != 0 {
            return Err(unsupported(format!("{bits}-bit DDS pixels")));
        }
        let alpha = if flags_pf & (DDPF_ALPHAPIXELS | DDPF_ALPHA) != 0 { masks[3] } else { 0 };
        let luminance = flags_pf & DDPF_LUMINANCE != 0;
        let only_alpha = flags_pf & DDPF_ALPHA != 0 && flags_pf & (DDPF_RGB | DDPF_LUMINANCE) == 0;
        let t = Texel::Masked {
            bytes: (bits / 8) as u8,
            r: if only_alpha { 0 } else { masks[0] },
            g: if luminance || only_alpha { 0 } else { masks[1] },
            b: if luminance || only_alpha { 0 } else { masks[2] },
            a: alpha,
            luminance,
        };
        (t, false)
    } else {
        return Err(unsupported("this DDS pixel format"));
    };
    Ok(Dds {
        layout: Layout { texel, srgb, width, height, depth, mips, layers, faces },
        data,
        dx10,
    })
}

pub(super) fn dds_info(b: &[u8]) -> Result<Info, PictureError> {
    let dds = dds_header(b)?;
    let mut info = texture_info("DDS", &dds.layout);
    if dds.dx10 {
        info.format = "DDS (DX10)".into();
    }
    // Every image must be in the file, or it is damaged.
    let l = &dds.layout;
    let need = dds_offset(l, l.layers.max(1), 0, 0)?;
    if dds.data + need > b.len() {
        return Err(damaged(format!(
            "it ends too soon ({} of {} bytes)",
            b.len(),
            dds.data + need
        )));
    }
    Ok(info)
}

/// Bytes of one mip level of one image (all its depth slices), saturating
/// so a damaged header's sizes give "cut short", never an overflow.
fn level_bytes(l: &Layout, m: u32, row_align: u32) -> usize {
    l.texel
        .image_size(mip_side(l.width, m), mip_side(l.height, m), row_align)
        .saturating_mul(mip_side(l.depth, m) as usize)
}

/// Bytes before (layer, face, mip): DDS stores layer → face → mip chain.
fn dds_offset(l: &Layout, layer: u32, face: u32, mip: u32) -> Result<usize, PictureError> {
    let chain = (0..l.mips).fold(0usize, |sum, m| sum.saturating_add(level_bytes(l, m, 1)));
    let before_mip = (0..mip).fold(0usize, |sum, m| sum.saturating_add(level_bytes(l, m, 1)));
    let faces = l.faces.max(1) as usize;
    (layer as usize)
        .checked_mul(faces)
        .and_then(|v| v.checked_add(face as usize))
        .and_then(|v| v.checked_mul(chain))
        .and_then(|v| v.checked_add(before_mip))
        .ok_or_else(|| damaged("its sizes overflow"))
}

pub(super) fn dds_decode(b: &[u8], sel: Selection) -> Result<Surface, PictureError> {
    let dds = dds_header(b)?;
    let l = &dds.layout;
    check_selection(l, sel)?;
    let at = dds.data + dds_offset(l, sel.layer, sel.face, sel.mip)?;
    let data = b.get(at..).ok_or_else(|| damaged("it ends too soon"))?;
    gpu::decode(l.texel, data, mip_side(l.width, sel.mip), mip_side(l.height, sel.mip), 1)
}

// --- KTX 1 ---

fn gl_texel(internal: u32, format: u32, kind: u32) -> Option<(Texel, bool)> {
    let t = |t: Texel| Some((t, false));
    let s = |t: Texel| Some((t, true));
    const ASTC: [(u8, u8); 14] = [
        (4, 4),
        (5, 4),
        (5, 5),
        (6, 5),
        (6, 6),
        (8, 5),
        (8, 6),
        (8, 8),
        (10, 5),
        (10, 6),
        (10, 8),
        (10, 10),
        (12, 10),
        (12, 12),
    ];
    match internal {
        0x83f0 | 0x83f1 => t(Texel::Bc1),
        0x8c4c | 0x8c4d => s(Texel::Bc1),
        0x83f2 => t(Texel::Bc2),
        0x8c4e => s(Texel::Bc2),
        0x83f3 => t(Texel::Bc3),
        0x8c4f => s(Texel::Bc3),
        0x8dbb => t(Texel::Bc4 { signed: false }),
        0x8dbc => t(Texel::Bc4 { signed: true }),
        0x8dbd => t(Texel::Bc5 { signed: false }),
        0x8dbe => t(Texel::Bc5 { signed: true }),
        0x8e8c => t(Texel::Bc7),
        0x8e8d => s(Texel::Bc7),
        0x8e8e => t(Texel::Bc6h { signed: true }),
        0x8e8f => t(Texel::Bc6h { signed: false }),
        0x8d64 => t(Texel::Etc1),
        0x9274 => t(Texel::Etc2Rgb),
        0x9275 => s(Texel::Etc2Rgb),
        0x9276 => t(Texel::Etc2Rgba1),
        0x9277 => s(Texel::Etc2Rgba1),
        0x9278 => t(Texel::Etc2Rgba8),
        0x9279 => s(Texel::Etc2Rgba8),
        0x9270 => t(Texel::EacR11 { signed: false }),
        0x9271 => t(Texel::EacR11 { signed: true }),
        0x9272 => t(Texel::EacRg11 { signed: false }),
        0x9273 => t(Texel::EacRg11 { signed: true }),
        0x93b0..=0x93bd => {
            let (w, h) = ASTC[(internal - 0x93b0) as usize];
            t(Texel::Astc { w, h })
        }
        0x93d0..=0x93dd => {
            let (w, h) = ASTC[(internal - 0x93d0) as usize];
            s(Texel::Astc { w, h })
        }
        0x8058 => t(Texel::RGBA8),
        0x8c43 => s(Texel::RGBA8),
        0x8051 => t(Texel::RGB8),
        0x8c41 => s(Texel::RGB8),
        0x8229 => t(Texel::R8),
        0x822b => t(Texel::RG8),
        0x805b => t(Texel::U16 { channels: 4 }),
        0x822a => t(Texel::U16 { channels: 1 }),
        0x822c => t(Texel::U16 { channels: 2 }),
        0x881a => t(Texel::F16 { channels: 4 }),
        0x881b => t(Texel::F16 { channels: 3 }),
        0x822d => t(Texel::F16 { channels: 1 }),
        0x822f => t(Texel::F16 { channels: 2 }),
        0x8814 => t(Texel::F32 { channels: 4 }),
        0x8815 => t(Texel::F32 { channels: 3 }),
        0x822e => t(Texel::F32 { channels: 1 }),
        0x8230 => t(Texel::F32 { channels: 2 }),
        0x8c3a => t(Texel::R11G11B10F),
        0x8c3d => t(Texel::Rgb9E5),
        0x8d62 => t(Texel::masked16(0xf800, 0x07e0, 0x001f, 0)),
        _ => {
            // Unsized: by format and type.
            match (format, kind) {
                (0x1908, 0x1401) => t(Texel::RGBA8),
                (0x80e1, 0x1401) => t(Texel::BGRA8),
                (0x1907, 0x1401) => t(Texel::RGB8),
                (0x80e0, 0x1401) => t(Texel::BGR8),
                (0x1909 | 0x1903, 0x1401) => t(Texel::L8),
                (0x190a, 0x1401) => t(Texel::LA8),
                (0x1906, 0x1401) => t(Texel::A8),
                (0x8227, 0x1401) => t(Texel::RG8),
                (0x1907, 0x8363) => t(Texel::masked16(0xf800, 0x07e0, 0x001f, 0)),
                (0x1908, 0x8033) => t(Texel::masked16(0xf000, 0x0f00, 0x00f0, 0x000f)),
                (0x1908, 0x8034) => t(Texel::masked16(0xf800, 0x07c0, 0x003e, 0x0001)),
                (0x1908, 0x140b) => t(Texel::F16 { channels: 4 }),
                (0x1907, 0x140b) => t(Texel::F16 { channels: 3 }),
                (0x1908, 0x1406) => t(Texel::F32 { channels: 4 }),
                (0x1907, 0x1406) => t(Texel::F32 { channels: 3 }),
                _ => None,
            }
        }
    }
}

struct Ktx1 {
    layout: Layout,
    /// Offset of the first level's imageSize field.
    levels: usize,
}

fn ktx1_header(b: &[u8]) -> Result<Ktx1, PictureError> {
    if u32_at(b, 12)? != 0x0403_0201 {
        return Err(unsupported("big-endian KTX files"));
    }
    let gl_type = u32_at(b, 16)?;
    let gl_format = u32_at(b, 24)?;
    let internal = u32_at(b, 28)?;
    let width = u32_at(b, 36)?;
    let height = u32_at(b, 40)?.max(1);
    let depth = u32_at(b, 44)?.max(1);
    let layers = u32_at(b, 48)?.max(1);
    let faces = u32_at(b, 52)?.max(1);
    let mips = mip_count(u32_at(b, 56)?)?;
    let kvd = u32_at(b, 60)? as usize;
    let (texel, srgb) = gl_texel(internal, gl_format, gl_type)
        .ok_or_else(|| unsupported(format!("KTX GL format 0x{internal:04x}")))?;
    Ok(Ktx1 {
        layout: Layout { texel, srgb, width, height, depth, mips, layers, faces },
        levels: 64 + kvd,
    })
}

/// Where (layer, face) of `mip` starts in a KTX 1 file.
fn ktx1_offset(k: &Ktx1, b: &[u8], sel: Selection) -> Result<usize, PictureError> {
    let l = &k.layout;
    let mut at = k.levels;
    for mip in 0..=sel.mip {
        let size = u32_at(b, at)? as usize;
        at += 4;
        let one = level_bytes(l, mip, 4);
        // Cube faces of a non-array cube map are each padded to 4 bytes.
        let one = if l.faces == 6 && l.layers == 1 { one.saturating_add(3) / 4 * 4 } else { one };
        if mip == sel.mip {
            let index = sel.layer as usize * l.faces as usize + sel.face as usize;
            return Ok(at.saturating_add(index.saturating_mul(one)));
        }
        let level = if l.faces == 6 && l.layers == 1 { size.saturating_mul(6) } else { size };
        at = at.saturating_add(level.saturating_add(3) / 4 * 4);
    }
    unreachable!("the loop returns at the chosen level")
}

pub(super) fn ktx1_info(b: &[u8]) -> Result<Info, PictureError> {
    let k = ktx1_header(b)?;
    let info = texture_info("KTX", &k.layout);
    // The last image must be in the file.
    let l = &k.layout;
    let last = Selection { part: 0, layer: l.layers - 1, face: l.faces - 1, mip: l.mips - 1 };
    let at = ktx1_offset(&k, b, last)?;
    let (w, h) = (mip_side(l.width, last.mip), mip_side(l.height, last.mip));
    if at + l.texel.image_size(w, h, 4) > b.len() {
        return Err(damaged("it ends too soon"));
    }
    Ok(info)
}

pub(super) fn ktx1_decode(b: &[u8], sel: Selection) -> Result<Surface, PictureError> {
    let k = ktx1_header(b)?;
    let l = &k.layout;
    check_selection(l, sel)?;
    let at = ktx1_offset(&k, b, sel)?;
    let data = b.get(at..).ok_or_else(|| damaged("it ends too soon"))?;
    gpu::decode(l.texel, data, mip_side(l.width, sel.mip), mip_side(l.height, sel.mip), 4)
}

// --- KTX2 ---

fn vk_texel(f: u32) -> Option<(Texel, bool)> {
    let t = |t: Texel| Some((t, false));
    let s = |t: Texel| Some((t, true));
    const ASTC: [(u8, u8); 14] = [
        (4, 4),
        (5, 4),
        (5, 5),
        (6, 5),
        (6, 6),
        (8, 5),
        (8, 6),
        (8, 8),
        (10, 5),
        (10, 6),
        (10, 8),
        (10, 10),
        (12, 10),
        (12, 12),
    ];
    match f {
        2 => t(Texel::masked16(0xf000, 0x0f00, 0x00f0, 0x000f)),
        3 => t(Texel::masked16(0x00f0, 0x0f00, 0xf000, 0x000f)),
        4 => t(Texel::masked16(0xf800, 0x07e0, 0x001f, 0)),
        5 => t(Texel::masked16(0x001f, 0x07e0, 0xf800, 0)),
        6 => t(Texel::masked16(0xf800, 0x07c0, 0x003e, 0x0001)),
        7 => t(Texel::masked16(0x003e, 0x07c0, 0xf800, 0x0001)),
        8 => t(Texel::masked16(0x7c00, 0x03e0, 0x001f, 0x8000)),
        9 => t(Texel::R8),
        15 => s(Texel::R8),
        16 => t(Texel::RG8),
        22 => s(Texel::RG8),
        23 => t(Texel::RGB8),
        29 => s(Texel::RGB8),
        30 => t(Texel::BGR8),
        36 => s(Texel::BGR8),
        37 => t(Texel::RGBA8),
        43 => s(Texel::RGBA8),
        44 => t(Texel::BGRA8),
        50 => s(Texel::BGRA8),
        58 => t(Texel::masked32(0x3ff0_0000, 0xf_fc00, 0x3ff, 0xc000_0000)),
        64 => t(Texel::masked32(0x3ff, 0xf_fc00, 0x3ff0_0000, 0xc000_0000)),
        70 => t(Texel::U16 { channels: 1 }),
        76 => t(Texel::F16 { channels: 1 }),
        77 => t(Texel::U16 { channels: 2 }),
        83 => t(Texel::F16 { channels: 2 }),
        84 => t(Texel::U16 { channels: 3 }),
        90 => t(Texel::F16 { channels: 3 }),
        91 => t(Texel::U16 { channels: 4 }),
        97 => t(Texel::F16 { channels: 4 }),
        100 => t(Texel::F32 { channels: 1 }),
        103 => t(Texel::F32 { channels: 2 }),
        106 => t(Texel::F32 { channels: 3 }),
        109 => t(Texel::F32 { channels: 4 }),
        122 => t(Texel::R11G11B10F),
        123 => t(Texel::Rgb9E5),
        131 | 133 => t(Texel::Bc1),
        132 | 134 => s(Texel::Bc1),
        135 => t(Texel::Bc2),
        136 => s(Texel::Bc2),
        137 => t(Texel::Bc3),
        138 => s(Texel::Bc3),
        139 => t(Texel::Bc4 { signed: false }),
        140 => t(Texel::Bc4 { signed: true }),
        141 => t(Texel::Bc5 { signed: false }),
        142 => t(Texel::Bc5 { signed: true }),
        143 => t(Texel::Bc6h { signed: false }),
        144 => t(Texel::Bc6h { signed: true }),
        145 => t(Texel::Bc7),
        146 => s(Texel::Bc7),
        147 => t(Texel::Etc2Rgb),
        148 => s(Texel::Etc2Rgb),
        149 => t(Texel::Etc2Rgba1),
        150 => s(Texel::Etc2Rgba1),
        151 => t(Texel::Etc2Rgba8),
        152 => s(Texel::Etc2Rgba8),
        153 => t(Texel::EacR11 { signed: false }),
        154 => t(Texel::EacR11 { signed: true }),
        155 => t(Texel::EacRg11 { signed: false }),
        156 => t(Texel::EacRg11 { signed: true }),
        157..=184 => {
            let (w, h) = ASTC[((f - 157) / 2) as usize];
            if (f - 157).is_multiple_of(2) {
                t(Texel::Astc { w, h })
            } else {
                s(Texel::Astc { w, h })
            }
        }
        _ => None,
    }
}

struct Ktx2 {
    vk_format: u32,
    width: u32,
    height: u32,
    depth: u32,
    layers: u32,
    faces: u32,
    mips: u32,
    scheme: u32,
    /// (offset, length, uncompressed length) per mip.
    levels: Vec<(u64, u64, u64)>,
}

fn ktx2_header(b: &[u8]) -> Result<Ktx2, PictureError> {
    let mips = mip_count(u32_at(b, 40)?)?;
    let mut levels = Vec::new();
    for m in 0..mips as usize {
        let at = 80 + m * 24;
        let level = (u64_at(b, at)?, u64_at(b, at + 8)?, u64_at(b, at + 16)?);
        if level.0.checked_add(level.1).is_none_or(|end| end > b.len() as u64) {
            return Err(damaged("a mip level lies past the end of the file"));
        }
        levels.push(level);
    }
    Ok(Ktx2 {
        vk_format: u32_at(b, 12)?,
        width: u32_at(b, 20)?,
        height: u32_at(b, 24)?.max(1),
        depth: u32_at(b, 28)?.max(1),
        layers: u32_at(b, 32)?.max(1),
        faces: u32_at(b, 36)?.max(1),
        mips,
        scheme: u32_at(b, 44)?,
        levels,
    })
}

fn scheme_name(s: u32) -> Option<&'static str> {
    match s {
        1 => Some("BasisLZ"),
        2 => Some("Zstandard"),
        3 => Some("zlib"),
        _ => None,
    }
}

pub(super) fn ktx2_info(b: &[u8]) -> Result<Info, PictureError> {
    let k = ktx2_header(b)?;
    if k.vk_format == 0 {
        let mut info = basis_info(b)?;
        info.format = "KTX2".into();
        return Ok(info);
    }
    let (texel, srgb) = vk_texel(k.vk_format)
        .ok_or_else(|| unsupported(format!("KTX2 Vulkan format {}", k.vk_format)))?;
    let l = Layout {
        texel,
        srgb,
        width: k.width,
        height: k.height,
        depth: k.depth,
        mips: k.mips,
        layers: k.layers,
        faces: k.faces,
    };
    let mut info = texture_info("KTX2", &l);
    if let Some(name) = scheme_name(k.scheme) {
        info.codec = Some(format!("{} + {name}", texel.name()));
    }
    Ok(info)
}

/// The bytes of one KTX2 mip level, unpacked. `expected` is what the header
/// says the level holds; the file's own uncompressed length is never used
/// to size memory (a damaged one could ask for any amount), and unpacking
/// stops just past `expected`, so a broken or hostile stream cannot grow
/// without bound.
fn supercompressed(k: &Ktx2, b: &[u8], mip: u32, expected: usize) -> Result<Vec<u8>, PictureError> {
    let (at, len, _) = k.levels[mip as usize];
    // ktx2_header checked the range lies inside the file.
    let raw = &b[at as usize..(at + len) as usize];
    let limit = expected as u64 + 1;
    let mut out = Vec::with_capacity(expected.min(raw.len().saturating_mul(64)));
    match k.scheme {
        0 => out.extend_from_slice(raw),
        2 => {
            let d = ruzstd::decoding::StreamingDecoder::new(raw).map_err(damaged)?;
            d.take(limit).read_to_end(&mut out).map_err(damaged)?;
        }
        3 => {
            flate2::read::ZlibDecoder::new(raw)
                .take(limit)
                .read_to_end(&mut out)
                .map_err(damaged)?;
        }
        s => return Err(unsupported(format!("KTX2 supercompression {s}"))),
    }
    if out.len() < expected {
        return Err(damaged(format!(
            "mip level {mip} is cut short ({} of {expected} bytes)",
            out.len()
        )));
    }
    Ok(out)
}

pub(super) fn ktx2_decode(b: &[u8], sel: Selection) -> Result<Surface, PictureError> {
    let k = ktx2_header(b)?;
    if k.vk_format == 0 {
        return basis_decode(b, sel);
    }
    let (texel, srgb) = vk_texel(k.vk_format)
        .ok_or_else(|| unsupported(format!("KTX2 Vulkan format {}", k.vk_format)))?;
    let l = Layout {
        texel,
        srgb,
        width: k.width,
        height: k.height,
        depth: k.depth,
        mips: k.mips,
        layers: k.layers,
        faces: k.faces,
    };
    check_selection(&l, sel)?;
    let (w, h) = (mip_side(l.width, sel.mip), mip_side(l.height, sel.mip));
    let one = texel
        .image_size(w, h, 1)
        .checked_mul(mip_side(l.depth, sel.mip) as usize)
        .ok_or_else(|| damaged("its size in the header is impossible"))?;
    let expected = one
        .checked_mul(l.layers.max(1) as usize)
        .and_then(|v| v.checked_mul(l.faces.max(1) as usize))
        .filter(|v| *v as u64 <= 1 << 34)
        .ok_or_else(|| damaged("its size in the header is impossible"))?;
    let level = supercompressed(&k, b, sel.mip, expected)?;
    let at = (sel.layer as usize * l.faces as usize + sel.face as usize) * one;
    let data = level.get(at..).ok_or_else(|| damaged("a mip level is cut short"))?;
    gpu::decode(texel, data, w, h, 1)
}

// --- Basis Universal (.basis, and KTX2 with ETC1S or UASTC) ---

fn basis_error(e: basisu::Error) -> PictureError {
    match e {
        basisu::Error::InvalidData => damaged("the Basis data is not valid"),
        other => unsupported(format!("this Basis texture ({other:?})")),
    }
}

fn source_name(s: basisu::SourceFormat) -> String {
    use basisu::SourceFormat as S;
    match s {
        S::Etc1s => "ETC1S (Basis Universal)".into(),
        S::UastcLdr => "UASTC (Basis Universal)".into(),
        S::UastcHdr4x4 => "UASTC HDR 4\u{00d7}4 (Basis Universal)".into(),
        S::UastcHdr6x6 => "UASTC HDR 6\u{00d7}6 (Basis Universal)".into(),
        S::AstcHdr6x6 => "ASTC HDR 6\u{00d7}6 (Basis Universal)".into(),
        S::AstcLdr(b) => {
            let (w, h) = b.dims();
            format!("ASTC {w}\u{00d7}{h} (Basis Universal)")
        }
        S::XuastcLdr(b) => {
            let (w, h) = b.dims();
            format!("XUASTC {w}\u{00d7}{h} (Basis Universal)")
        }
        other => format!("{other:?} (Basis Universal)"),
    }
}

fn basis_hdr(s: basisu::SourceFormat) -> bool {
    matches!(
        s,
        basisu::SourceFormat::UastcHdr4x4
            | basisu::SourceFormat::UastcHdr6x6
            | basisu::SourceFormat::AstcHdr6x6
    )
}

pub(super) fn basis_info(b: &[u8]) -> Result<Info, PictureError> {
    let t = basisu::Transcoder::new(b).map_err(basis_error)?;
    let (w, h) = t.base_dimensions();
    let mut info = Info::still("Basis Universal", w, h);
    let source = t.source_format();
    info.codec = Some(source_name(source));
    info.hdr = basis_hdr(source);
    info.has_alpha = t.has_alpha();
    info.channels = if info.has_alpha { "RGBA" } else { "RGB" }.into();
    info.bit_depth =
        if info.hdr { "16-bit half float (compressed)" } else { "8-bit (compressed)" }.into();
    info.colour_space = if info.hdr { "Linear" } else { "sRGB" }.into();
    info.mips = t.level_count().max(1);
    info.layers = t.layer_count().max(1);
    info.faces = t.face_count().max(1);
    if t.is_video() {
        info.frames = info.layers;
        info.layers = 1;
        info.notes.push("A Basis video: its first frame is shown".into());
    }
    Ok(info)
}

pub(super) fn basis_decode(b: &[u8], sel: Selection) -> Result<Surface, PictureError> {
    let t = basisu::Transcoder::new(b).map_err(basis_error)?;
    let hdr = basis_hdr(t.source_format());
    let target = if hdr { basisu::TargetFormat::RgbaHalf } else { basisu::TargetFormat::Rgba32 };
    let flags = basisu::DecodeFlags::NONE;
    let out = if t.is_video() {
        let mut state = basisu::VideoState::default();
        t.transcode_video_frame(&mut state, sel.mip, 0, target, flags).map_err(basis_error)?
    } else {
        t.transcode_image(sel.mip, sel.layer, sel.face, target, flags).map_err(basis_error)?
    };
    let info = t.image_level_info(sel.mip).map_err(basis_error)?;
    let (w, h) = (info.width, info.height);
    let n = (w * h) as usize;
    let pixels = if hdr {
        if out.len() < n * 8 {
            return Err(damaged("the Basis data is cut short"));
        }
        Pixels::RgbaF32(
            out.as_chunks::<2>()
                .0
                .iter()
                .take(n * 4)
                .map(|c| half::f16::from_le_bytes([c[0], c[1]]).to_f32())
                .collect(),
        )
    } else {
        if out.len() < n * 4 {
            return Err(damaged("the Basis data is cut short"));
        }
        Pixels::Rgba8(out[..n * 4].to_vec())
    };
    Ok(Surface { width: w, height: h, pixels })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A DDS header (legacy, no DX10) for `w × h` with a FourCC.
    fn dds(w: u32, h: u32, mips: u32, cc: &[u8; 4], caps2: u32) -> Vec<u8> {
        let mut b = vec![0u8; 128];
        b[..4].copy_from_slice(b"DDS ");
        let put =
            |b: &mut Vec<u8>, at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        put(&mut b, 4, 124);
        put(&mut b, 12, h);
        put(&mut b, 16, w);
        put(&mut b, 28, mips);
        put(&mut b, 80, DDPF_FOURCC);
        b[84..88].copy_from_slice(cc);
        put(&mut b, 112, caps2);
        b
    }

    #[test]
    fn dds_mips_and_faces_are_found() {
        // 8×8 BC1 with 4 mips: 32 + 8 + 8 + 8 bytes per face; a cube map.
        let mut b = dds(8, 8, 4, b"DXT1", CAPS2_CUBEMAP);
        let chain = 32 + 8 + 8 + 8;
        b.resize(128 + 6 * chain, 0);
        let info = dds_info(&b).unwrap();
        assert_eq!((info.mips, info.faces), (4, 6));
        assert_eq!(info.codec.as_deref(), Some("BC1 (DXT1)"));
        let s = dds_decode(&b, Selection { face: 5, mip: 3, ..Default::default() }).unwrap();
        assert_eq!((s.width, s.height), (1, 1));
        // Cut short: damaged.
        b.truncate(128 + 5 * chain);
        assert!(matches!(dds_info(&b), Err(PictureError::Damaged(_))));
    }

    #[test]
    fn vk_and_gl_formats_map() {
        assert_eq!(vk_texel(146), Some((Texel::Bc7, true)));
        assert_eq!(vk_texel(158), Some((Texel::Astc { w: 4, h: 4 }, true)));
        assert_eq!(vk_texel(184), Some((Texel::Astc { w: 12, h: 12 }, true)));
        assert_eq!(gl_texel(0x93bd, 0, 0), Some((Texel::Astc { w: 12, h: 12 }, false)));
        assert_eq!(dxgi_texel(98), Some((Texel::Bc7, false)));
    }
}
